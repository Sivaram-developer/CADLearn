//! Conservative correlation between reconstructed command steps and an optional `GeometrySceneDto`.

use cadl_analysis::{EntitySummaryDto, GeometrySceneDto, Point2Dto};
use cadl_log_parser::CoordinateInput;

use crate::dto::{
    EpistemicTag, GapItemDto, GeometryMatchDto, ReconstructedStepDto, StepLifecycle, TypedOperation,
};

const MATCH_TOLERANCE: f64 = 1e-6;

/// Conservatively correlates active steps with entities in `scene`, recording explicit gaps for
/// unmatched DXF entities (possible GUI-only edits) and unmatched draw steps (possible later erasures).
pub(crate) fn correlate_with_scene(
    steps: &mut [ReconstructedStepDto],
    scene: &GeometrySceneDto,
    gaps: &mut Vec<GapItemDto>,
) {
    let mut matched_entities = vec![false; scene.entities.len()];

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

fn points_close(a: Point2Dto, b: Point2Dto) -> bool {
    approx_eq(a.x, b.x) && approx_eq(a.y, b.y)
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
