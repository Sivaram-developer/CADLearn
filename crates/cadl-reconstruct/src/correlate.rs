//! Conservative, ambiguity-preserving correlation between reconstructed command steps and an
//! optional `GeometrySceneDto`.
//!
//! Every correlation rule collects *all* matching DXF candidates rather than stopping at the first
//! hit. When more than one candidate satisfies the evidence criteria, no entity is claimed; the
//! step is marked [`StepMatchStatus::Ambiguous`], candidates are preserved for inspection, and an
//! `AMBIGUOUS_GEOMETRY_MATCH` gap is emitted.

use cadl_analysis::{
    BBox2Dto, EntityGeometryDetailDto, EntitySummaryDto, GeometrySceneDto, Point2Dto,
    circumcircle_stable,
};
use cadl_log_parser::CoordinateInput;

use crate::dto::{
    EpistemicTag, GapItemDto, GeometryCandidateDto, GeometryMatchDto, MatchConfidence,
    ReconstructedStepDto, StepLifecycle, StepMatchStatus, TypedOperation,
};

const MATCH_TOLERANCE: f64 = 1e-6;
const DERIVED_TOLERANCE: f64 = 1e-4;

struct CandidateHit<'a> {
    idx: usize,
    entity: &'a EntitySummaryDto,
    legacy_epistemic: EpistemicTag,
    confidence: MatchConfidence,
    reason: String,
    criteria: Vec<String>,
}

/// Conservatively correlates active steps with entities in `scene`, recording explicit gaps for
/// ambiguous matches, unmatched DXF entities, unmatched draw steps, and unverified edits.
pub(crate) fn correlate_with_scene(
    steps: &mut [ReconstructedStepDto],
    scene: &GeometrySceneDto,
    gaps: &mut Vec<GapItemDto>,
) {
    let mut matched_entities = vec![false; scene.entities.len()];
    let mut closed_boundaries: Vec<(Option<String>, Option<f64>)> = Vec::new();

    for step in steps.iter_mut() {
        if step.lifecycle != StepLifecycle::Active {
            continue;
        }
        match &step.operation {
            TypedOperation::Circle {
                center: Some(center_param),
                radius,
                diameter,
                ..
            } => {
                let target_center = match &center_param.value {
                    CoordinateInput::AbsoluteCartesian { x, y, .. } => {
                        Some(Point2Dto { x: *x, y: *y })
                    }
                    _ => None,
                };
                let target_radius = radius
                    .as_ref()
                    .map(|r| r.value)
                    .or_else(|| diameter.as_ref().map(|d| d.value * 0.5));

                if let (Some(tc), Some(tr)) = (target_center, target_radius) {
                    let hits = find_circle_candidates(&scene.entities, &matched_entities, tc, tr);
                    if let Some(entity) =
                        apply_unique_match(step, hits, &mut matched_entities, gaps, "CIRCLE", true)
                    {
                        closed_boundaries.push((entity.handle.clone(), entity.area));
                    }
                } else {
                    step.match_status = StepMatchStatus::Unverified;
                    step.match_explanation = Some(
                        "CIRCLE parameters could not be resolved to an absolute center and radius."
                            .to_owned(),
                    );
                }
            }
            TypedOperation::Line { points, closed } if points.len() >= 2 => {
                let mut resolved = resolve_point_chain(points);
                if resolved.len() < 2 {
                    step.match_status = StepMatchStatus::Unverified;
                    step.match_explanation = Some(
                        "LINE points could not be resolved to absolute coordinates (relative/polar input without an anchor)."
                            .to_owned(),
                    );
                    continue;
                }
                if *closed && resolved.len() >= 3 {
                    resolved.push(resolved[0]);
                }
                let total_segs = resolved.len().saturating_sub(1);
                let mut matched_segs = 0usize;
                let mut ambiguous_segs = 0usize;

                for seg in resolved.windows(2) {
                    let (a, b) = (seg[0], seg[1]);
                    let hits = find_line_candidates(&scene.entities, &matched_entities, a, b);
                    match hits.len() {
                        0 => {}
                        1 => {
                            let hit = &hits[0];
                            matched_entities[hit.idx] = true;
                            matched_segs += 1;
                            step.geometry_matches.push(to_match_dto(hit));
                        }
                        n => {
                            ambiguous_segs += 1;
                            push_candidates_and_gap(step, &hits, gaps, "LINE segment");
                            step.notes.push(format!(
                                "Segment ({:.4}, {:.4}) <-> ({:.4}, {:.4}) matched {n} indistinguishable DXF LINE candidates; none claimed.",
                                a.x, a.y, b.x, b.y
                            ));
                        }
                    }
                }

                if total_segs > 0 {
                    if matched_segs == total_segs && ambiguous_segs == 0 {
                        step.match_status = StepMatchStatus::Confirmed;
                        step.match_explanation = Some(format!(
                            "Matched all {matched_segs}/{total_segs} logged LINE segments unambiguously."
                        ));
                    } else if matched_segs == 0 && ambiguous_segs > 0 {
                        step.match_status = StepMatchStatus::Ambiguous;
                        step.match_explanation = Some(format!(
                            "{ambiguous_segs}/{total_segs} LINE segments matched multiple DXF candidates; no link forced."
                        ));
                    } else if matched_segs > 0 {
                        step.match_status = StepMatchStatus::PartiallyMatched;
                        step.match_explanation = Some(format!(
                            "Matched {matched_segs}/{total_segs} LINE segments ({ambiguous_segs} ambiguous; remainder may be trimmed, filleted, joined, or erased)."
                        ));
                        gaps.push(GapItemDto {
                            code: "PARTIAL_DXF_MATCH".to_owned(),
                            epistemic: EpistemicTag::Unknown,
                            message: format!(
                                "Active LINE step '{}' (lines {}..={}) matched only {matched_segs} of {total_segs} segments in the final DXF.",
                                step.step_id, step.line_start, step.line_end
                            ),
                            line_start: Some(step.line_start),
                            line_end: Some(step.line_end),
                            entity_handle: None,
                        });
                    } else {
                        step.match_status = StepMatchStatus::Unmatched;
                        step.match_explanation = Some(
                            "No unmodified DXF LINE segment matched the logged point chain."
                                .to_owned(),
                        );
                        gaps.push(GapItemDto {
                            code: "LOG_STEP_WITHOUT_DXF_MATCH".to_owned(),
                            epistemic: EpistemicTag::Unknown,
                            message: format!(
                                "Active LINE step '{}' (lines {}..={}) did not match any unmodified LINE segment in the final DXF (may have been trimmed, filleted, joined, or erased).",
                                step.step_id, step.line_start, step.line_end
                            ),
                            line_start: Some(step.line_start),
                            line_end: Some(step.line_end),
                            entity_handle: None,
                        });
                    }
                }
            }
            TypedOperation::Pline {
                points,
                closed,
                arc_mode_used,
                ..
            } if points.len() >= 2 => {
                let resolved = resolve_point_chain(points);
                let is_closed = *closed;
                if resolved.len() < 2 {
                    step.match_status = StepMatchStatus::Unverified;
                    step.match_explanation = Some(
                        "PLINE points could not be resolved to absolute coordinates (relative/polar input without an anchor)."
                            .to_owned(),
                    );
                    continue;
                }
                let hits = find_pline_candidates(
                    &scene.entities,
                    &matched_entities,
                    &resolved,
                    is_closed,
                    *arc_mode_used,
                );
                if let Some(entity) =
                    apply_unique_match(step, hits, &mut matched_entities, gaps, "PLINE", true)
                    && is_closed
                {
                    closed_boundaries.push((entity.handle.clone(), entity.area));
                }
            }
            TypedOperation::Rectang {
                first_corner: Some(p1),
                second_corner: Some(p2),
                ..
            } => {
                let pts = resolve_point_chain(&[p1.clone(), p2.clone()]);
                if pts.len() == 2 {
                    let hull = BBox2Dto {
                        min_x: pts[0].x.min(pts[1].x),
                        min_y: pts[0].y.min(pts[1].y),
                        max_x: pts[0].x.max(pts[1].x),
                        max_y: pts[0].y.max(pts[1].y),
                    };
                    let perim = 2.0 * ((hull.max_x - hull.min_x) + (hull.max_y - hull.min_y));
                    let hits =
                        find_rect_candidates(&scene.entities, &matched_entities, hull, perim);
                    if let Some(entity) = apply_unique_match(
                        step,
                        hits,
                        &mut matched_entities,
                        gaps,
                        "RECTANG",
                        false,
                    ) {
                        closed_boundaries.push((entity.handle.clone(), entity.area));
                    }
                } else {
                    step.match_status = StepMatchStatus::Unverified;
                    step.match_explanation = Some(
                        "RECTANG corners could not be resolved to absolute coordinates (relative/polar input without an anchor)."
                            .to_owned(),
                    );
                }
            }
            TypedOperation::Arc { points, .. } if points.len() == 3 => {
                let resolved = resolve_point_chain(points);
                if resolved.len() == 3
                    && let Some((center, radius)) =
                        circumcircle_stable(resolved[0], resolved[1], resolved[2])
                {
                    let hits = find_arc_candidates(
                        &scene.entities,
                        &matched_entities,
                        center,
                        radius,
                        resolved[0],
                        resolved[1],
                        resolved[2],
                    );
                    let _ =
                        apply_unique_match(step, hits, &mut matched_entities, gaps, "ARC", true);
                } else {
                    step.match_status = StepMatchStatus::Unverified;
                    step.match_explanation = Some(
                        "ARC points could not be resolved to a unique non-collinear circle (relative/polar without anchor or collinear points)."
                            .to_owned(),
                    );
                }
            }
            TypedOperation::Hatch {
                pattern,
                scale,
                angle_deg,
                ..
            } => {
                let hits = find_hatch_candidates(
                    &scene.entities,
                    &matched_entities,
                    pattern.as_deref(),
                    scale.as_ref().map(|s| s.value),
                    angle_deg.as_ref().map(|a| a.value),
                    &closed_boundaries,
                );
                let _ = apply_unique_match(step, hits, &mut matched_entities, gaps, "HATCH", false);
            }
            TypedOperation::Dimension {
                points,
                text_override,
                measured_text,
                ..
            } => {
                let resolved = resolve_point_chain(points);
                let target_len = measured_text
                    .as_deref()
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .or_else(|| {
                        (resolved.len() >= 2).then(|| segment_len(resolved[0], resolved[1]))
                    });
                let ext_pts = (resolved.len() >= 2).then_some((resolved[0], resolved[1]));
                let hits = find_dimension_candidates(
                    &scene.entities,
                    &matched_entities,
                    ext_pts,
                    target_len,
                    text_override.as_deref(),
                );
                let _ =
                    apply_unique_match(step, hits, &mut matched_entities, gaps, "DIMENSION", false);
            }
            TypedOperation::Text {
                command,
                insertion_point,
                text_value,
            } => {
                let target_pt = insertion_point.as_ref().and_then(|p| match &p.value {
                    CoordinateInput::AbsoluteCartesian { x, y, .. } => {
                        Some(Point2Dto { x: *x, y: *y })
                    }
                    _ => None,
                });
                let hits: Vec<CandidateHit<'_>> = scene
                    .entities
                    .iter()
                    .enumerate()
                    .filter(|(idx, e)| {
                        !matched_entities[*idx]
                            && (e.entity_type == "TEXT" || e.entity_type == "MTEXT")
                            && target_pt.is_some_and(|p| {
                                e.start.is_some_and(|s| points_close_derived(s, p))
                            })
                            && text_value.as_deref().is_none_or(|tv| {
                                e.text_value
                                    .as_deref()
                                    .is_some_and(|ev| ev.trim() == tv.trim())
                            })
                    })
                    .map(|(idx, entity)| CandidateHit {
                        idx,
                        entity,
                        legacy_epistemic: EpistemicTag::EstablishedGeometry,
                        confidence: MatchConfidence::High,
                        reason: format!("Matched DXF {command} insertion point and text content"),
                        criteria: vec![
                            format!("entity_type={}", entity.entity_type),
                            "insertion_point<=1e-4".to_owned(),
                            "text_value_eq".to_owned(),
                        ],
                    })
                    .collect();
                let cmd_label = command.clone();
                let _ =
                    apply_unique_match(step, hits, &mut matched_entities, gaps, &cmd_label, false);
            }
            TypedOperation::Insert {
                block_name: Some(name),
                insertion_point: Some(pt),
                ..
            } => {
                if let CoordinateInput::AbsoluteCartesian { x, y, .. } = &pt.value {
                    let target_pt = Point2Dto { x: *x, y: *y };
                    let hits: Vec<CandidateHit<'_>> = scene
                        .entities
                        .iter()
                        .enumerate()
                        .filter(|(idx, e)| {
                            !matched_entities[*idx]
                                && e.entity_type == "INSERT"
                                && e.block_name
                                    .as_deref()
                                    .is_some_and(|bn| bn.eq_ignore_ascii_case(name))
                                && e.center.is_some_and(|c| points_close_derived(c, target_pt))
                        })
                        .map(|(idx, entity)| CandidateHit {
                            idx,
                            entity,
                            legacy_epistemic: EpistemicTag::EstablishedGeometry,
                            confidence: MatchConfidence::High,
                            reason: format!(
                                "Matched DXF INSERT block '{name}' at ({x:.2}, {y:.2})"
                            ),
                            criteria: vec![
                                "entity_type=INSERT".to_owned(),
                                format!("block_name={name}"),
                                "insertion_point<=1e-4".to_owned(),
                            ],
                        })
                        .collect();
                    let _ = apply_unique_match(
                        step,
                        hits,
                        &mut matched_entities,
                        gaps,
                        "INSERT",
                        false,
                    );
                } else {
                    step.match_status = StepMatchStatus::Unverified;
                    step.match_explanation = Some(
                        "INSERT insertion point could not be resolved to absolute Cartesian coordinates."
                            .to_owned(),
                    );
                }
            }
            TypedOperation::Offset { .. }
            | TypedOperation::Trim { .. }
            | TypedOperation::Extend { .. }
            | TypedOperation::Fillet { .. }
            | TypedOperation::Chamfer { .. }
            | TypedOperation::Copy { .. }
            | TypedOperation::Move { .. }
            | TypedOperation::Mirror { .. }
            | TypedOperation::Rotate { .. }
            | TypedOperation::Erase { .. } => {
                let cmd_name = step
                    .normalized_command
                    .as_deref()
                    .or(step.raw_command.as_deref())
                    .unwrap_or("MODIFY");
                step.match_status = StepMatchStatus::Unverified;
                step.match_explanation = Some(format!(
                    "{cmd_name} omits selection-set entity handles in standard command logs; before/after geometry cannot be verified from final DXF alone."
                ));
            }
            TypedOperation::Circle { .. }
            | TypedOperation::Line { .. }
            | TypedOperation::Pline { .. }
            | TypedOperation::Rectang { .. }
            | TypedOperation::Arc { .. }
            | TypedOperation::Insert { .. } => {
                step.match_status = StepMatchStatus::Unverified;
                step.match_explanation = Some(
                    "Insufficient logged coordinates or dimensions to match against final DXF."
                        .to_owned(),
                );
            }
            _ => {}
        }
    }

    for (idx, entity) in scene.entities.iter().enumerate() {
        if !matched_entities[idx] {
            gaps.push(GapItemDto {
                code: "DXF_ENTITY_WITHOUT_LOG_MATCH".to_owned(),
                epistemic: EpistemicTag::Unknown,
                message: format!(
                    "Final DXF entity #{} ({} on layer '{}') was not matched to a logged draw command (may originate from GUI/mouse picks, a modification command, an ambiguous candidate set, or pre-existing drawing geometry).",
                    idx, entity.entity_type, entity.layer
                ),
                line_start: None,
                line_end: None,
                entity_handle: entity.handle.clone(),
            });
        }
    }
}

fn to_match_dto(hit: &CandidateHit<'_>) -> GeometryMatchDto {
    GeometryMatchDto {
        entity_index: hit.idx,
        entity_handle: hit.entity.handle.clone(),
        entity_type: hit.entity.entity_type.clone(),
        layer: hit.entity.layer.clone(),
        confidence: hit.legacy_epistemic,
        match_confidence: hit.confidence,
        criteria: hit.criteria.clone(),
        match_reason: hit.reason.clone(),
    }
}

fn push_candidates_and_gap(
    step: &mut ReconstructedStepDto,
    hits: &[CandidateHit<'_>],
    gaps: &mut Vec<GapItemDto>,
    label: &str,
) {
    let mut handles = Vec::new();
    for hit in hits {
        handles.push(
            hit.entity
                .handle
                .clone()
                .unwrap_or_else(|| format!("#{}", hit.idx)),
        );
        step.candidate_matches.push(GeometryCandidateDto {
            entity_index: hit.idx,
            entity_handle: hit.entity.handle.clone(),
            entity_type: hit.entity.entity_type.clone(),
            layer: hit.entity.layer.clone(),
            score_criteria: hit.criteria.clone(),
        });
    }
    gaps.push(GapItemDto {
        code: "AMBIGUOUS_GEOMETRY_MATCH".to_owned(),
        epistemic: EpistemicTag::Unknown,
        message: format!(
            "Step '{}' ({label}, lines {}..={}) matched {} indistinguishable DXF entities [{}]; no match was forced.",
            step.step_id,
            step.line_start,
            step.line_end,
            hits.len(),
            handles.join(", ")
        ),
        line_start: Some(step.line_start),
        line_end: Some(step.line_end),
        entity_handle: None,
    });
}

fn apply_unique_match<'a>(
    step: &mut ReconstructedStepDto,
    hits: Vec<CandidateHit<'a>>,
    matched_entities: &mut [bool],
    gaps: &mut Vec<GapItemDto>,
    label: &str,
    emit_unmatched_gap: bool,
) -> Option<&'a EntitySummaryDto> {
    match hits.len() {
        0 => {
            step.match_status = StepMatchStatus::Unmatched;
            step.match_explanation = Some(format!(
                "No unmodified DXF entity matched this {label} step."
            ));
            if emit_unmatched_gap {
                gaps.push(GapItemDto {
                    code: "LOG_STEP_WITHOUT_DXF_MATCH".to_owned(),
                    epistemic: EpistemicTag::Unknown,
                    message: format!(
                        "Active {label} step '{}' (lines {}..={}) had no matching entity in the final DXF (may have been erased, trimmed, moved, or converted).",
                        step.step_id, step.line_start, step.line_end
                    ),
                    line_start: Some(step.line_start),
                    line_end: Some(step.line_end),
                    entity_handle: None,
                });
            }
            None
        }
        1 => {
            let hit = &hits[0];
            matched_entities[hit.idx] = true;
            step.match_status = StepMatchStatus::Confirmed;
            step.match_explanation = Some(format!(
                "Unique candidate matched ({:?} confidence): {}",
                hit.confidence, hit.reason
            ));
            step.geometry_matches.push(to_match_dto(hit));
            Some(hit.entity)
        }
        n => {
            step.match_status = StepMatchStatus::Ambiguous;
            step.match_explanation = Some(format!(
                "{n} indistinguishable DXF candidates satisfied the {label} criteria; preserved candidates without forcing a match."
            ));
            push_candidates_and_gap(step, &hits, gaps, label);
            None
        }
    }
}

fn approx_eq(a: f64, b: f64) -> bool {
    (a - b).abs() <= MATCH_TOLERANCE
}

fn approx_derived(a: f64, b: f64) -> bool {
    (a - b).abs() <= DERIVED_TOLERANCE
}

fn points_close(a: Point2Dto, b: Point2Dto) -> bool {
    approx_eq(a.x, b.x) && approx_eq(a.y, b.y)
}

fn points_close_derived(a: Point2Dto, b: Point2Dto) -> bool {
    approx_derived(a.x, b.x) && approx_derived(a.y, b.y)
}

fn segment_len(a: Point2Dto, b: Point2Dto) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

fn points_bbox(pts: &[Point2Dto]) -> Option<BBox2Dto> {
    let first = *pts.first()?;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (first.x, first.y, first.x, first.y);
    for p in &pts[1..] {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    Some(BBox2Dto {
        min_x,
        min_y,
        max_x,
        max_y,
    })
}

fn bbox_close(a: BBox2Dto, b: BBox2Dto) -> bool {
    approx_derived(a.min_x, b.min_x)
        && approx_derived(a.min_y, b.min_y)
        && approx_derived(a.max_x, b.max_x)
        && approx_derived(a.max_y, b.max_y)
}

fn bbox_encloses(outer: BBox2Dto, inner: BBox2Dto) -> bool {
    outer.min_x <= inner.min_x + DERIVED_TOLERANCE
        && outer.min_y <= inner.min_y + DERIVED_TOLERANCE
        && outer.max_x >= inner.max_x - DERIVED_TOLERANCE
        && outer.max_y >= inner.max_y - DERIVED_TOLERANCE
}

// shortcut: linear scan is O(steps * entities); index by entity_type or spatial grid when correlating >10k-entity DXFs.
fn find_circle_candidates<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    center: Point2Dto,
    radius: f64,
) -> Vec<CandidateHit<'a>> {
    entities
        .iter()
        .enumerate()
        .filter(|(idx, e)| {
            !matched[*idx]
                && e.entity_type == "CIRCLE"
                && e.center.is_some_and(|c| points_close(c, center))
                && e.radius.is_some_and(|r| approx_eq(r, radius))
        })
        .map(|(idx, entity)| CandidateHit {
            idx,
            entity,
            legacy_epistemic: EpistemicTag::EstablishedGeometry,
            confidence: MatchConfidence::High,
            reason: format!(
                "Matched DXF CIRCLE center ({:.4}, {:.4}) and radius {:.4} within tolerance",
                center.x, center.y, radius
            ),
            criteria: vec![
                "entity_type=CIRCLE".to_owned(),
                "center<=1e-6".to_owned(),
                "radius<=1e-6".to_owned(),
            ],
        })
        .collect()
}

fn find_line_candidates<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    a: Point2Dto,
    b: Point2Dto,
) -> Vec<CandidateHit<'a>> {
    entities
        .iter()
        .enumerate()
        .filter(|(idx, e)| {
            !matched[*idx]
                && e.entity_type == "LINE"
                && match (e.start, e.end) {
                    (Some(s), Some(t)) => {
                        (points_close(s, a) && points_close(t, b))
                            || (points_close(s, b) && points_close(t, a))
                    }
                    _ => false,
                }
        })
        .map(|(idx, entity)| CandidateHit {
            idx,
            entity,
            legacy_epistemic: EpistemicTag::EstablishedGeometry,
            confidence: MatchConfidence::High,
            reason: format!(
                "Matched DXF LINE endpoints ({:.4}, {:.4}) <-> ({:.4}, {:.4})",
                a.x, a.y, b.x, b.y
            ),
            criteria: vec!["entity_type=LINE".to_owned(), "endpoints<=1e-6".to_owned()],
        })
        .collect()
}

fn find_pline_candidates<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    pts: &[Point2Dto],
    closed: bool,
    arc_mode_used: bool,
) -> Vec<CandidateHit<'a>> {
    let Some(hull) = points_bbox(pts) else {
        return Vec::new();
    };
    let mut chord_len: f64 = pts.windows(2).map(|w| segment_len(w[0], w[1])).sum();
    if closed
        && pts.len() >= 3
        && let Some(last) = pts.last()
    {
        chord_len += segment_len(*last, pts[0]);
    }

    if !arc_mode_used {
        return entities
            .iter()
            .enumerate()
            .filter(|(idx, e)| {
                !matched[*idx]
                    && (e.entity_type == "LWPOLYLINE" || e.entity_type == "POLYLINE")
                    && e.bbox_2d.is_some_and(|b| bbox_close(b, hull))
                    && e.length.is_some_and(|l| approx_derived(l, chord_len))
            })
            .map(|(idx, entity)| CandidateHit {
                idx,
                entity,
                legacy_epistemic: EpistemicTag::EstablishedGeometry,
                confidence: MatchConfidence::High,
                reason: format!(
                    "Matched DXF {} bbox and length ({:.4}) within tolerance",
                    entity.entity_type, chord_len
                ),
                criteria: vec![
                    format!("entity_type={}", entity.entity_type),
                    "bbox<=1e-4".to_owned(),
                    "length<=1e-4".to_owned(),
                ],
            })
            .collect();
    }

    entities
        .iter()
        .enumerate()
        .filter(|(idx, e)| {
            !matched[*idx]
                && (e.entity_type == "LWPOLYLINE" || e.entity_type == "POLYLINE")
                && e.bbox_2d.is_some_and(|b| bbox_encloses(b, hull))
                && e.length.is_some_and(|l| l + DERIVED_TOLERANCE >= chord_len)
        })
        .map(|(idx, entity)| CandidateHit {
            idx,
            entity,
            legacy_epistemic: EpistemicTag::Inferred,
            confidence: MatchConfidence::Medium,
            reason: format!(
                "Matched DXF {} enclosing logged arc-mode vertices (length {:.4} >= chord sum {:.4})",
                entity.entity_type,
                entity.length.unwrap_or(0.0),
                chord_len
            ),
            criteria: vec![
                format!("entity_type={}", entity.entity_type),
                "bbox_encloses_vertices".to_owned(),
                "length>=chord_sum".to_owned(),
            ],
        })
        .collect()
}

fn angle_in_arc_ccw_sweep(
    entity: &EntitySummaryDto,
    center: Point2Dto,
    radius: f64,
    p_mid: Point2Dto,
) -> bool {
    let (start_rad, end_rad) = match &entity.detail {
        Some(EntityGeometryDetailDto::ArcAngles {
            start_deg, end_deg, ..
        }) => (start_deg.to_radians(), end_deg.to_radians()),
        _ => {
            let (Some(s), Some(t)) = (entity.start, entity.end) else {
                return false;
            };
            (
                (s.y - center.y).atan2(s.x - center.x),
                (t.y - center.y).atan2(t.x - center.x),
            )
        }
    };
    let sweep = (end_rad - start_rad).rem_euclid(std::f64::consts::TAU);
    let mid_rad = (p_mid.y - center.y).atan2(p_mid.x - center.x);
    let rel = (mid_rad - start_rad).rem_euclid(std::f64::consts::TAU);
    let ang_tol = (DERIVED_TOLERANCE / radius.max(DERIVED_TOLERANCE)).max(1e-6);
    rel <= sweep + ang_tol || rel >= std::f64::consts::TAU - ang_tol
}

fn find_arc_candidates<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    center: Point2Dto,
    radius: f64,
    p_start: Point2Dto,
    p_mid: Point2Dto,
    p_end: Point2Dto,
) -> Vec<CandidateHit<'a>> {
    entities
        .iter()
        .enumerate()
        .filter(|(idx, e)| {
            !matched[*idx]
                && e.entity_type == "ARC"
                && e.center.is_some_and(|c| points_close_derived(c, center))
                && e.radius.is_some_and(|r| approx_derived(r, radius))
                && match (e.start, e.end) {
                    (Some(s), Some(t)) => {
                        (points_close_derived(s, p_start) && points_close_derived(t, p_end))
                            || (points_close_derived(s, p_end) && points_close_derived(t, p_start))
                    }
                    _ => false,
                }
                && angle_in_arc_ccw_sweep(e, center, radius, p_mid)
        })
        .map(|(idx, entity)| CandidateHit {
            idx,
            entity,
            legacy_epistemic: EpistemicTag::EstablishedGeometry,
            confidence: MatchConfidence::High,
            reason: format!(
                "Matched DXF ARC center ({:.4}, {:.4}), radius {:.4}, endpoints, and sweep direction",
                center.x, center.y, radius
            ),
            criteria: vec![
                "entity_type=ARC".to_owned(),
                "center<=1e-4".to_owned(),
                "radius<=1e-4".to_owned(),
                "endpoints<=1e-4".to_owned(),
                "mid_angle_in_sweep".to_owned(),
            ],
        })
        .collect()
}

fn find_rect_candidates<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    hull: BBox2Dto,
    perim: f64,
) -> Vec<CandidateHit<'a>> {
    entities
        .iter()
        .enumerate()
        .filter(|(idx, e)| {
            !matched[*idx]
                && (e.entity_type == "LWPOLYLINE" || e.entity_type == "POLYLINE")
                && e.closed == Some(true)
                && e.bbox_2d.is_some_and(|b| bbox_close(b, hull))
                && e.length.is_some_and(|l| approx_derived(l, perim))
        })
        .map(|(idx, entity)| CandidateHit {
            idx,
            entity,
            legacy_epistemic: EpistemicTag::EstablishedGeometry,
            confidence: MatchConfidence::High,
            reason: format!(
                "Matched DXF {} bbox ({:.2}, {:.2})..({:.2}, {:.2}) and perimeter {:.2}",
                entity.entity_type, hull.min_x, hull.min_y, hull.max_x, hull.max_y, perim
            ),
            criteria: vec![
                format!("entity_type={}", entity.entity_type),
                "closed=true".to_owned(),
                "bbox<=1e-4".to_owned(),
                "perimeter<=1e-4".to_owned(),
            ],
        })
        .collect()
}

fn find_hatch_candidates<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    pattern: Option<&str>,
    scale: Option<f64>,
    angle_deg: Option<f64>,
    closed_boundaries: &[(Option<String>, Option<f64>)],
) -> Vec<CandidateHit<'a>> {
    let pattern_ok = |e: &EntitySummaryDto| {
        pattern.is_none_or(|p| {
            e.hatch_pattern
                .as_deref()
                .is_some_and(|ep| ep.eq_ignore_ascii_case(p))
        })
    };
    let scale_ok = |e: &EntitySummaryDto| {
        scale.is_none_or(|s| e.hatch_scale.is_none_or(|es| (es - s).abs() <= 1e-4))
    };
    let angle_ok = |e: &EntitySummaryDto| {
        angle_deg.is_none_or(|a| e.hatch_angle_deg.is_none_or(|ea| (ea - a).abs() <= 1e-3))
    };

    // Tier 1: exact DXF associative source boundary handle match (group 330).
    for (bh_opt, _) in closed_boundaries.iter().rev() {
        let Some(bh) = bh_opt.as_deref() else {
            continue;
        };
        let hits: Vec<CandidateHit<'a>> = entities
            .iter()
            .enumerate()
            .filter(|(idx, e)| {
                !matched[*idx]
                    && e.entity_type == "HATCH"
                    && pattern_ok(e)
                    && scale_ok(e)
                    && angle_ok(e)
                    && e.hatch_paths.as_deref().is_some_and(|paths| {
                        paths
                            .iter()
                            .any(|p| p.source_handles.iter().any(|h| h == bh))
                    })
            })
            .map(|(idx, entity)| CandidateHit {
                idx,
                entity,
                legacy_epistemic: EpistemicTag::EstablishedGeometry,
                confidence: MatchConfidence::High,
                reason: format!("Matched DXF HATCH associative source handle '{bh}'"),
                criteria: vec![
                    "entity_type=HATCH".to_owned(),
                    format!("source_handle={bh}"),
                ],
            })
            .collect();
        if !hits.is_empty() {
            return hits;
        }
    }

    // Tier 2: fallback by pattern/scale/angle + area against recent closed loop.
    for (_, area_opt) in closed_boundaries.iter().rev() {
        let Some(area) = area_opt else {
            continue;
        };
        let hits: Vec<CandidateHit<'a>> = entities
            .iter()
            .enumerate()
            .filter(|(idx, e)| {
                !matched[*idx]
                    && e.entity_type == "HATCH"
                    && pattern_ok(e)
                    && scale_ok(e)
                    && angle_ok(e)
                    && e.area.is_some_and(|a| (a - area).abs() <= 1e-3)
            })
            .map(|(idx, entity)| CandidateHit {
                idx,
                entity,
                legacy_epistemic: EpistemicTag::Inferred,
                confidence: MatchConfidence::Medium,
                reason: format!("Matched DXF HATCH area ({area:.4}) to prior closed boundary"),
                criteria: vec!["entity_type=HATCH".to_owned(), "area<=1e-3".to_owned()],
            })
            .collect();
        if !hits.is_empty() {
            return hits;
        }
    }
    Vec::new()
}

fn find_dimension_candidates<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    ext_pts: Option<(Point2Dto, Point2Dto)>,
    target_len: Option<f64>,
    text_override: Option<&str>,
) -> Vec<CandidateHit<'a>> {
    let text_ok = |e: &EntitySummaryDto| {
        text_override.is_none_or(|ov| e.text_value.as_deref().is_some_and(|tv| tv.trim() == ov))
    };

    // Tier 1: exact extension-point match.
    if let Some((a, b)) = ext_pts {
        let hits: Vec<CandidateHit<'a>> = entities
            .iter()
            .enumerate()
            .filter(|(idx, e)| {
                !matched[*idx]
                    && e.entity_type == "DIMENSION"
                    && text_ok(e)
                    && match (e.start, e.end) {
                        (Some(s), Some(t)) => {
                            (points_close_derived(s, a) && points_close_derived(t, b))
                                || (points_close_derived(s, b) && points_close_derived(t, a))
                        }
                        _ => false,
                    }
            })
            .map(|(idx, entity)| CandidateHit {
                idx,
                entity,
                legacy_epistemic: EpistemicTag::EstablishedGeometry,
                confidence: MatchConfidence::High,
                reason: format!(
                    "Matched DXF DIMENSION extension points ({:.2}, {:.2}) <-> ({:.2}, {:.2})",
                    a.x, a.y, b.x, b.y
                ),
                criteria: vec![
                    "entity_type=DIMENSION".to_owned(),
                    "extension_points<=1e-4".to_owned(),
                ],
            })
            .collect();
        if !hits.is_empty() {
            return hits;
        }
    }

    // Tier 2: fallback measurement match.
    let Some(target) = target_len else {
        return Vec::new();
    };
    entities
        .iter()
        .enumerate()
        .filter(|(idx, e)| {
            !matched[*idx]
                && e.entity_type == "DIMENSION"
                && text_ok(e)
                && e.length.is_some_and(|l| approx_derived(l, target))
        })
        .map(|(idx, entity)| CandidateHit {
            idx,
            entity,
            legacy_epistemic: EpistemicTag::Inferred,
            confidence: MatchConfidence::Medium,
            reason: format!("Matched DXF DIMENSION measurement ({target:.4})"),
            criteria: vec![
                "entity_type=DIMENSION".to_owned(),
                "measurement<=1e-4".to_owned(),
            ],
        })
        .collect()
}

fn resolve_point_chain(points: &[crate::dto::CoordParamDto]) -> Vec<Point2Dto> {
    let mut out = Vec::new();
    let mut current: Option<Point2Dto> = None;

    for p in points {
        let next = match &p.value {
            CoordinateInput::AbsoluteCartesian { x, y, .. } => Some(Point2Dto { x: *x, y: *y }),
            CoordinateInput::RelativeCartesian { dx, dy, .. } => current.map(|c| Point2Dto {
                x: c.x + dx,
                y: c.y + dy,
            }),
            CoordinateInput::AbsolutePolar {
                distance,
                angle_deg,
            } => {
                let rad = angle_deg.to_radians();
                Some(Point2Dto {
                    x: distance * rad.cos(),
                    y: distance * rad.sin(),
                })
            }
            CoordinateInput::RelativePolar {
                distance,
                angle_deg,
            } => current.map(|c| {
                let rad = angle_deg.to_radians();
                Point2Dto {
                    x: c.x + distance * rad.cos(),
                    y: c.y + distance * rad.sin(),
                }
            }),
        };
        if let Some(pt) = next {
            current = Some(pt);
            out.push(pt);
        } else {
            break;
        }
    }
    out
}
