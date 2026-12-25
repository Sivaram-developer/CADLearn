//! Conservative correlation between reconstructed command steps and an optional `GeometrySceneDto`.

use cadl_analysis::{BBox2Dto, EntitySummaryDto, GeometrySceneDto, Point2Dto};
use cadl_log_parser::CoordinateInput;

use crate::dto::{
    EpistemicTag, GapItemDto, GeometryMatchDto, ReconstructedStepDto, StepLifecycle, TypedOperation,
};

const MATCH_TOLERANCE: f64 = 1e-6;
const DERIVED_TOLERANCE: f64 = 1e-4;

/// Conservatively correlates active steps with entities in `scene`, recording explicit gaps for
/// unmatched DXF entities (possible GUI-only edits) and unmatched draw steps (possible later erasures).
pub(crate) fn correlate_with_scene(
    steps: &mut [ReconstructedStepDto],
    scene: &GeometrySceneDto,
    gaps: &mut Vec<GapItemDto>,
) {
    let mut matched_entities = vec![false; scene.entities.len()];
    let mut last_closed_entity_area: Option<f64> = None;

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
                    if let Some((idx, entity)) =
                        find_matching_circle(&scene.entities, &matched_entities, tc, tr)
                    {
                        matched_entities[idx] = true;
                        last_closed_entity_area = entity.area;
                        step.geometry_matches.push(GeometryMatchDto {
                            entity_index: idx,
                            entity_handle: entity.handle.clone(),
                            entity_type: entity.entity_type.clone(),
                            layer: entity.layer.clone(),
                            confidence: EpistemicTag::EstablishedGeometry,
                            match_reason: format!(
                                "Matched DXF CIRCLE center ({:.4}, {:.4}) and radius {:.4} within tolerance",
                                tc.x, tc.y, tr
                            ),
                        });
                    } else {
                        gaps.push(GapItemDto {
                            code: "LOG_STEP_WITHOUT_DXF_MATCH".to_owned(),
                            epistemic: EpistemicTag::Unknown,
                            message: format!(
                                "Active CIRCLE step '{}' (lines {}..={}) had no matching CIRCLE in the final DXF (may have been erased, trimmed, moved, or converted).",
                                step.step_id, step.line_start, step.line_end
                            ),
                            line_start: Some(step.line_start),
                            line_end: Some(step.line_end),
                            entity_handle: None,
                        });
                    }
                }
            }
            TypedOperation::Line { points, closed } if points.len() >= 2 => {
                let mut resolved = resolve_point_chain(points);
                if *closed && resolved.len() >= 3 {
                    resolved.push(resolved[0]);
                }
                let mut matched_any = false;
                for seg in resolved.windows(2) {
                    let (a, b) = (seg[0], seg[1]);
                    if let Some((idx, entity)) =
                        find_matching_line(&scene.entities, &matched_entities, a, b)
                    {
                        matched_entities[idx] = true;
                        matched_any = true;
                        step.geometry_matches.push(GeometryMatchDto {
                            entity_index: idx,
                            entity_handle: entity.handle.clone(),
                            entity_type: entity.entity_type.clone(),
                            layer: entity.layer.clone(),
                            confidence: EpistemicTag::EstablishedGeometry,
                            match_reason: format!(
                                "Matched DXF LINE endpoints ({:.4}, {:.4}) <-> ({:.4}, {:.4})",
                                a.x, a.y, b.x, b.y
                            ),
                        });
                    }
                }
                if !matched_any && !resolved.is_empty() {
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
            TypedOperation::Pline {
                points,
                closed,
                arc_mode_used,
                ..
            } if points.len() >= 2 => {
                let resolved = resolve_point_chain(points);
                if let Some((idx, entity, confidence, reason)) = find_matching_pline(
                    &scene.entities,
                    &matched_entities,
                    &resolved,
                    *closed,
                    *arc_mode_used,
                ) {
                    matched_entities[idx] = true;
                    if *closed {
                        last_closed_entity_area = entity.area;
                    }
                    step.geometry_matches.push(GeometryMatchDto {
                        entity_index: idx,
                        entity_handle: entity.handle.clone(),
                        entity_type: entity.entity_type.clone(),
                        layer: entity.layer.clone(),
                        confidence,
                        match_reason: reason,
                    });
                } else if !resolved.is_empty() {
                    gaps.push(GapItemDto {
                        code: "LOG_STEP_WITHOUT_DXF_MATCH".to_owned(),
                        epistemic: EpistemicTag::Unknown,
                        message: format!(
                            "Active PLINE step '{}' (lines {}..={}) did not match any unmodified polyline in the final DXF.",
                            step.step_id, step.line_start, step.line_end
                        ),
                        line_start: Some(step.line_start),
                        line_end: Some(step.line_end),
                        entity_handle: None,
                    });
                }
            }
            TypedOperation::Arc { points, .. } if points.len() == 3 => {
                let resolved = resolve_point_chain(points);
                if resolved.len() == 3
                    && let Some((center, radius)) =
                        circumcircle(resolved[0], resolved[1], resolved[2])
                {
                    if let Some((idx, entity)) = find_matching_arc(
                        &scene.entities,
                        &matched_entities,
                        center,
                        radius,
                        resolved[0],
                        resolved[2],
                    ) {
                        matched_entities[idx] = true;
                        step.geometry_matches.push(GeometryMatchDto {
                            entity_index: idx,
                            entity_handle: entity.handle.clone(),
                            entity_type: entity.entity_type.clone(),
                            layer: entity.layer.clone(),
                            confidence: EpistemicTag::EstablishedGeometry,
                            match_reason: format!(
                                "Matched DXF ARC center ({:.4}, {:.4}), radius {:.4}, and endpoints",
                                center.x, center.y, radius
                            ),
                        });
                    } else {
                        gaps.push(GapItemDto {
                            code: "LOG_STEP_WITHOUT_DXF_MATCH".to_owned(),
                            epistemic: EpistemicTag::Unknown,
                            message: format!(
                                "Active ARC step '{}' (lines {}..={}) had no matching ARC in the final DXF.",
                                step.step_id, step.line_start, step.line_end
                            ),
                            line_start: Some(step.line_start),
                            line_end: Some(step.line_end),
                            entity_handle: None,
                        });
                    }
                }
            }
            TypedOperation::Hatch { .. } => {
                if let Some((idx, entity, reason)) =
                    find_matching_hatch(&scene.entities, &matched_entities, last_closed_entity_area)
                {
                    matched_entities[idx] = true;
                    step.geometry_matches.push(GeometryMatchDto {
                        entity_index: idx,
                        entity_handle: entity.handle.clone(),
                        entity_type: entity.entity_type.clone(),
                        layer: entity.layer.clone(),
                        confidence: EpistemicTag::Inferred,
                        match_reason: reason,
                    });
                }
            }
            TypedOperation::Dimension {
                points,
                text_override,
                measured_text,
                ..
            } => {
                let target_len = measured_text
                    .as_deref()
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .or_else(|| {
                        let resolved = resolve_point_chain(points);
                        (resolved.len() >= 2).then(|| segment_len(resolved[0], resolved[1]))
                    });
                if let Some((idx, entity, reason)) = find_matching_dimension(
                    &scene.entities,
                    &matched_entities,
                    target_len,
                    text_override.as_deref(),
                ) {
                    matched_entities[idx] = true;
                    step.geometry_matches.push(GeometryMatchDto {
                        entity_index: idx,
                        entity_handle: entity.handle.clone(),
                        entity_type: entity.entity_type.clone(),
                        layer: entity.layer.clone(),
                        confidence: EpistemicTag::EstablishedGeometry,
                        match_reason: reason,
                    });
                }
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
                    "Final DXF entity #{} ({} on layer '{}') was not matched to a logged draw command (may originate from GUI/mouse picks, a modification command, or pre-existing drawing geometry).",
                    idx, entity.entity_type, entity.layer
                ),
                line_start: None,
                line_end: None,
                entity_handle: entity.handle.clone(),
            });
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

fn circumcircle(p1: Point2Dto, p2: Point2Dto, p3: Point2Dto) -> Option<(Point2Dto, f64)> {
    let d = 2.0 * (p1.x * (p2.y - p3.y) + p2.x * (p3.y - p1.y) + p3.x * (p1.y - p2.y));
    if d.abs() <= 1e-12 {
        return None;
    }
    let p1_sq = p1.x * p1.x + p1.y * p1.y;
    let p2_sq = p2.x * p2.x + p2.y * p2.y;
    let p3_sq = p3.x * p3.x + p3.y * p3.y;
    let cx = (p1_sq * (p2.y - p3.y) + p2_sq * (p3.y - p1.y) + p3_sq * (p1.y - p2.y)) / d;
    let cy = (p1_sq * (p3.x - p2.x) + p2_sq * (p1.x - p3.x) + p3_sq * (p2.x - p1.x)) / d;
    let center = Point2Dto { x: cx, y: cy };
    let radius = segment_len(center, p1);
    (center.is_finite() && radius.is_finite()).then_some((center, radius))
}

// shortcut: linear scan is O(steps * entities); index by entity_type or spatial grid when correlating >10k-entity DXFs.
fn find_matching_circle<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    center: Point2Dto,
    radius: f64,
) -> Option<(usize, &'a EntitySummaryDto)> {
    entities.iter().enumerate().find(|(idx, e)| {
        !matched[*idx]
            && e.entity_type == "CIRCLE"
            && e.center.is_some_and(|c| points_close(c, center))
            && e.radius.is_some_and(|r| approx_eq(r, radius))
    })
}

fn find_matching_line<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    a: Point2Dto,
    b: Point2Dto,
) -> Option<(usize, &'a EntitySummaryDto)> {
    entities.iter().enumerate().find(|(idx, e)| {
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
}

fn find_matching_pline<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    pts: &[Point2Dto],
    closed: bool,
    arc_mode_used: bool,
) -> Option<(usize, &'a EntitySummaryDto, EpistemicTag, String)> {
    let hull = points_bbox(pts)?;
    let mut chord_len: f64 = pts.windows(2).map(|w| segment_len(w[0], w[1])).sum();
    if closed && pts.len() >= 3 {
        chord_len += segment_len(*pts.last()?, pts[0]);
    }

    if !arc_mode_used {
        let (idx, entity) = entities.iter().enumerate().find(|(idx, e)| {
            !matched[*idx]
                && (e.entity_type == "LWPOLYLINE" || e.entity_type == "POLYLINE")
                && e.bbox_2d.is_some_and(|b| bbox_close(b, hull))
                && e.length.is_some_and(|l| approx_derived(l, chord_len))
        })?;
        return Some((
            idx,
            entity,
            EpistemicTag::EstablishedGeometry,
            format!(
                "Matched DXF {} bbox and length ({:.4}) within tolerance",
                entity.entity_type, chord_len
            ),
        ));
    }

    // Arc-mode polyline: DXF bbox encloses all logged vertices and curve length >= chord sum.
    let candidates: Vec<(usize, &'a EntitySummaryDto)> = entities
        .iter()
        .enumerate()
        .filter(|(idx, e)| {
            !matched[*idx]
                && (e.entity_type == "LWPOLYLINE" || e.entity_type == "POLYLINE")
                && e.bbox_2d.is_some_and(|b| bbox_encloses(b, hull))
                && e.length.is_some_and(|l| l + DERIVED_TOLERANCE >= chord_len)
        })
        .collect();
    if candidates.len() == 1 {
        let (idx, entity) = candidates[0];
        return Some((
            idx,
            entity,
            EpistemicTag::Inferred,
            format!(
                "Matched DXF {} enclosing logged arc-mode vertices (length {:.4} >= chord sum {:.4})",
                entity.entity_type,
                entity.length.unwrap_or(0.0),
                chord_len
            ),
        ));
    }
    None
}

fn find_matching_arc<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    center: Point2Dto,
    radius: f64,
    p_start: Point2Dto,
    p_end: Point2Dto,
) -> Option<(usize, &'a EntitySummaryDto)> {
    entities.iter().enumerate().find(|(idx, e)| {
        !matched[*idx]
            && e.entity_type == "ARC"
            && e.center.is_some_and(|c| points_close_derived(c, center))
            && e.radius.is_some_and(|r| approx_derived(r, radius))
            && match (e.start, e.end) {
                (Some(s), Some(t)) => {
                    (points_close_derived(s, p_start) && points_close_derived(t, p_end))
                        || (points_close_derived(s, p_end) && points_close_derived(t, p_start))
                }
                _ => true,
            }
    })
}

fn find_matching_hatch<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    boundary_area: Option<f64>,
) -> Option<(usize, &'a EntitySummaryDto, String)> {
    if let Some(area) = boundary_area
        && let Some((idx, entity)) = entities.iter().enumerate().find(|(idx, e)| {
            !matched[*idx]
                && e.entity_type == "HATCH"
                && e.area.is_some_and(|a| (a - area).abs() <= 1e-3)
        })
    {
        return Some((
            idx,
            entity,
            format!("Matched DXF HATCH area ({area:.4}) to preceding closed boundary"),
        ));
    }
    None
}

fn find_matching_dimension<'a>(
    entities: &'a [EntitySummaryDto],
    matched: &[bool],
    target_len: Option<f64>,
    text_override: Option<&str>,
) -> Option<(usize, &'a EntitySummaryDto, String)> {
    let target = target_len?;
    let (idx, entity) = entities.iter().enumerate().find(|(idx, e)| {
        !matched[*idx]
            && e.entity_type == "DIMENSION"
            && e.length.is_some_and(|l| approx_derived(l, target))
            && text_override
                .is_none_or(|ov| e.text_value.as_deref().is_some_and(|tv| tv.trim() == ov))
    })?;
    Some((
        idx,
        entity,
        format!("Matched DXF DIMENSION measurement ({target:.4}) within tolerance"),
    ))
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
