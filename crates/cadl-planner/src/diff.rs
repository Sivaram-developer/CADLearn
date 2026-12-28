//! Bijective deterministic geometric equivalence verifier (`diff`).
//!
//! Compares pure-Rust [`SimEntity`] output against the target [`GeometrySceneDto`] within
//! scale-relative tolerances to prove whether a candidate plan reproduces target geometry.

use std::collections::BTreeMap;

use cadl_analysis::{
    EntityGeometryDetailDto, EntitySummaryDto, GeometrySceneDto, Point2Dto, VertexBulgeDto,
};
use cadl_reconstruct::EpistemicTag;

use crate::dto::{PlanValidationReportDto, PlannedOpDto};
use crate::sim2d::SimEntity;

/// Projects a parsed [`GeometrySceneDto`] into [`SimEntity`] records for bijective locus
/// validation against a target scene (e.g., reopened AutoCAD output DXFs).
#[must_use]
pub fn scene_to_sim_entities(scene: &GeometrySceneDto) -> Vec<SimEntity> {
    let mut out = Vec::new();
    for (idx, e) in scene.entities.iter().enumerate() {
        match e.entity_type.as_str() {
            "LINE" => {
                if let (Some(start), Some(end)) = (e.start, e.end) {
                    out.push(SimEntity::Line {
                        op_index: idx,
                        layer: e.layer.clone(),
                        start,
                        end,
                    });
                }
            }
            "CIRCLE" => {
                if let (Some(center), Some(radius)) = (e.center, e.radius) {
                    out.push(SimEntity::Circle {
                        op_index: idx,
                        layer: e.layer.clone(),
                        center,
                        radius,
                    });
                }
            }
            "ARC" => {
                if let (Some(center), Some(radius)) = (e.center, e.radius) {
                    let (start_deg, end_deg) = match &e.detail {
                        Some(EntityGeometryDetailDto::ArcAngles {
                            start_deg, end_deg, ..
                        }) => (*start_deg, *end_deg),
                        _ => (0.0, 0.0),
                    };
                    out.push(SimEntity::Arc {
                        op_index: idx,
                        layer: e.layer.clone(),
                        center,
                        radius,
                        start_deg,
                        end_deg,
                    });
                }
            }
            "LWPOLYLINE" | "POLYLINE" => {
                if let Some(EntityGeometryDetailDto::Polyline {
                    vertices, closed, ..
                }) = &e.detail
                {
                    out.push(SimEntity::Polyline {
                        op_index: idx,
                        layer: e.layer.clone(),
                        vertices: vertices.clone(),
                        closed: *closed,
                    });
                }
            }
            "INSERT" => {
                if let (Some(block_name), Some(position)) = (&e.block_name, e.center) {
                    out.push(SimEntity::Insert {
                        op_index: idx,
                        layer: e.layer.clone(),
                        block_name: block_name.clone(),
                        position,
                    });
                }
            }
            "HATCH" => {
                let pattern_name = match &e.detail {
                    Some(EntityGeometryDetailDto::HatchLoops { pattern_name, .. }) => {
                        Some(pattern_name.clone())
                    }
                    _ => None,
                };
                let anchor = e
                    .bbox_2d
                    .map(|b| Point2Dto {
                        x: (b.min_x + b.max_x) * 0.5,
                        y: (b.min_y + b.max_y) * 0.5,
                    })
                    .unwrap_or(Point2Dto { x: 0.0, y: 0.0 });
                out.push(SimEntity::Hatch {
                    op_index: idx,
                    layer: e.layer.clone(),
                    pattern_name,
                    anchor,
                });
            }
            "DIMENSION" => {
                let (fp, sp, meas) = match &e.detail {
                    Some(EntityGeometryDetailDto::DimensionAnchors {
                        first_point,
                        second_point,
                        measurement,
                        ..
                    }) => (Some(*first_point), Some(*second_point), *measurement),
                    _ => (e.start, e.end, None),
                };
                out.push(SimEntity::Dimension {
                    op_index: idx,
                    layer: e.layer.clone(),
                    first_point: fp,
                    second_point: sp,
                    measurement: meas,
                });
            }
            "TEXT" | "MTEXT" => {
                if let (Some(position), Some(value)) = (e.start.or(e.center), &e.text_value) {
                    out.push(SimEntity::Text {
                        op_index: idx,
                        layer: e.layer.clone(),
                        position,
                        value: value.clone(),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// Validates `simulated` entities 1-to-1 against `scene.entities` within `tolerance`.
#[must_use]
pub fn validate_plan_against_scene(
    scene: &GeometrySceneDto,
    steps: &[PlannedOpDto],
    simulated: &[SimEntity],
    tolerance: f64,
) -> PlanValidationReportDto {
    let mut target_matched = vec![false; scene.entities.len()];
    let mut sim_matched = vec![false; simulated.len()];
    let mut sim_buckets: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (si, sim) in simulated.iter().enumerate() {
        sim_buckets
            .entry((sim_bucket_type(sim), sim.layer()))
            .or_default()
            .push(si);
    }

    for (ti, target) in scene.entities.iter().enumerate() {
        let Some(indices) = sim_buckets.get(&(
            target_bucket_type(&target.entity_type),
            target.layer.as_str(),
        )) else {
            continue;
        };
        for &si in indices {
            if sim_matched[si] {
                continue;
            }
            if entities_match(target, &simulated[si], tolerance) {
                target_matched[ti] = true;
                sim_matched[si] = true;
                break;
            }
        }
    }

    let missing_target_indices: Vec<usize> = target_matched
        .iter()
        .enumerate()
        .filter_map(|(i, &ok)| (!ok).then_some(i))
        .collect();
    let extra_simulated_count = sim_matched.iter().filter(|&&ok| !ok).count();
    let matched_entity_count = target_matched.iter().filter(|&&ok| ok).count();
    let unverified_fallback_count = steps
        .iter()
        .filter(|s| s.epistemic == EpistemicTag::UnverifiedSyntheticFallback)
        .count();
    let exact_match = missing_target_indices.is_empty() && extra_simulated_count == 0;

    let mut details = Vec::new();
    if exact_match {
        details.push(format!(
            "Matched {matched_entity_count}/{} target entities 1-to-1 within tolerance {tolerance:.6}.",
            scene.entities.len()
        ));
    } else {
        details.push(format!(
            "Partial match: {matched_entity_count}/{} target entities matched, {} missing, {} extra simulated.",
            scene.entities.len(),
            missing_target_indices.len(),
            extra_simulated_count
        ));
    }
    if unverified_fallback_count > 0 {
        details.push(format!(
            "{unverified_fallback_count} step(s) tagged unverified_synthetic_fallback."
        ));
    }

    PlanValidationReportDto {
        exact_match,
        matched_entity_count,
        target_entity_count: scene.entities.len(),
        missing_target_indices,
        extra_simulated_count,
        unverified_fallback_count,
        tolerance_used: tolerance,
        details,
    }
}

fn entities_match(target: &EntitySummaryDto, sim: &SimEntity, tol: f64) -> bool {
    if target.layer != sim.layer() {
        return false;
    }
    match sim {
        SimEntity::Line { start, end, .. } => {
            target.entity_type == "LINE"
                && match (target.start, target.end) {
                    (Some(ts), Some(te)) => {
                        (pt_close(ts, *start, tol) && pt_close(te, *end, tol))
                            || (pt_close(ts, *end, tol) && pt_close(te, *start, tol))
                    }
                    _ => false,
                }
        }
        SimEntity::Circle { center, radius, .. } => {
            target.entity_type == "CIRCLE"
                && target.center.is_some_and(|c| pt_close(c, *center, tol))
                && target.radius.is_some_and(|r| (r - *radius).abs() <= tol)
        }
        SimEntity::Arc {
            center,
            radius,
            start_deg,
            end_deg,
            ..
        } => {
            if target.entity_type != "ARC" {
                return false;
            }
            let geom_ok = target.center.is_some_and(|c| pt_close(c, *center, tol))
                && target.radius.is_some_and(|r| (r - *radius).abs() <= tol);
            if !geom_ok {
                return false;
            }
            match &target.detail {
                Some(EntityGeometryDetailDto::ArcAngles {
                    start_deg: ts,
                    end_deg: te,
                    ..
                }) => angle_close(*ts, *start_deg, 0.25) && angle_close(*te, *end_deg, 0.25),
                _ => false,
            }
        }
        SimEntity::Polyline {
            vertices, closed, ..
        } => {
            if !matches!(target.entity_type.as_str(), "LWPOLYLINE" | "POLYLINE") {
                return false;
            }
            let Some(EntityGeometryDetailDto::Polyline {
                vertices: t_verts,
                closed: t_closed,
                ..
            }) = &target.detail
            else {
                return false;
            };
            if *t_closed != *closed || t_verts.len() != vertices.len() {
                return false;
            }
            if *closed {
                closed_polylines_match(t_verts, vertices, tol)
            } else {
                open_polylines_match(t_verts, vertices, tol)
            }
        }
        SimEntity::Insert {
            block_name,
            position,
            ..
        } => {
            target.entity_type == "INSERT"
                && target.block_name.as_deref() == Some(block_name.as_str())
                && target.center.is_some_and(|c| pt_close(c, *position, tol))
        }
        SimEntity::Hatch {
            pattern_name,
            anchor,
            ..
        } => {
            if target.entity_type != "HATCH" {
                return false;
            }
            let pat_ok = match &target.detail {
                Some(EntityGeometryDetailDto::HatchLoops {
                    pattern_name: tp, ..
                }) => pattern_name.as_deref() == Some(tp.as_str()),
                _ => false,
            };
            let anch_ok = target.bbox_2d.is_some_and(|b| {
                let cx = (b.min_x + b.max_x) * 0.5;
                let cy = (b.min_y + b.max_y) * 0.5;
                pt_close(Point2Dto { x: cx, y: cy }, *anchor, tol.max(1e-3))
            });
            pat_ok && anch_ok
        }
        SimEntity::Dimension {
            first_point,
            second_point,
            measurement,
            ..
        } => {
            if target.entity_type != "DIMENSION" {
                return false;
            }
            match &target.detail {
                Some(EntityGeometryDetailDto::DimensionAnchors {
                    first_point: tf,
                    second_point: ts,
                    measurement: tm,
                    ..
                }) => {
                    let fp_ok = first_point.is_some_and(|b| pt_close(*tf, b, tol));
                    let sp_ok = second_point.is_some_and(|b| pt_close(*ts, b, tol));
                    let m_ok = match (tm, measurement) {
                        (Some(a), Some(b)) => (a - b).abs() <= tol,
                        (None, None) => true,
                        _ => false,
                    };
                    fp_ok && sp_ok && m_ok
                }
                _ => false,
            }
        }
        SimEntity::Text {
            position, value, ..
        } => {
            matches!(target.entity_type.as_str(), "TEXT" | "MTEXT")
                && target.text_value.as_deref() == Some(value.as_str())
                && target
                    .start
                    .or(target.center)
                    .is_some_and(|p| pt_close(p, *position, tol))
        }
    }
}

fn target_bucket_type(entity_type: &str) -> &str {
    match entity_type {
        "LWPOLYLINE" | "POLYLINE" => "LWPOLYLINE",
        "TEXT" | "MTEXT" => "TEXT",
        other => other,
    }
}

fn sim_bucket_type(sim: &SimEntity) -> &'static str {
    match sim {
        SimEntity::Line { .. } => "LINE",
        SimEntity::Circle { .. } => "CIRCLE",
        SimEntity::Arc { .. } => "ARC",
        SimEntity::Polyline { .. } => "LWPOLYLINE",
        SimEntity::Insert { .. } => "INSERT",
        SimEntity::Hatch { .. } => "HATCH",
        SimEntity::Dimension { .. } => "DIMENSION",
        SimEntity::Text { .. } => "TEXT",
    }
}

fn open_polylines_match(a: &[VertexBulgeDto], b: &[VertexBulgeDto], tol: f64) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let fwd = a.iter().zip(b.iter()).all(|(u, v)| {
        pt_close(
            Point2Dto { x: u.x, y: u.y },
            Point2Dto { x: v.x, y: v.y },
            tol,
        )
    }) && (0..n.saturating_sub(1)).all(|i| (a[i].bulge - b[i].bulge).abs() <= 1e-3);
    if fwd {
        return true;
    }
    a.iter().zip(b.iter().rev()).all(|(u, v)| {
        pt_close(
            Point2Dto { x: u.x, y: u.y },
            Point2Dto { x: v.x, y: v.y },
            tol,
        )
    }) && (0..n.saturating_sub(1)).all(|i| (a[i].bulge + b[n - 2 - i].bulge).abs() <= 1e-3)
}

fn closed_polylines_match(a: &[VertexBulgeDto], b: &[VertexBulgeDto], tol: f64) -> bool {
    let n = a.len();
    for shift in 0..n {
        let same_dir = (0..n).all(|i| {
            let u = a[i];
            let v = b[(i + shift) % n];
            pt_close(
                Point2Dto { x: u.x, y: u.y },
                Point2Dto { x: v.x, y: v.y },
                tol,
            ) && (u.bulge - v.bulge).abs() <= 1e-3
        });
        if same_dir {
            return true;
        }
        let rev_dir = (0..n).all(|i| {
            let u = a[i];
            let v = b[(shift + n - i) % n];
            let prev_v = b[(shift + n - i + n - 1) % n];
            pt_close(
                Point2Dto { x: u.x, y: u.y },
                Point2Dto { x: v.x, y: v.y },
                tol,
            ) && (u.bulge + prev_v.bulge).abs() <= 1e-3
        });
        if rev_dir {
            return true;
        }
    }
    false
}

fn pt_close(a: Point2Dto, b: Point2Dto, tol: f64) -> bool {
    (a.x - b.x).abs() <= tol && (a.y - b.y).abs() <= tol
}

fn angle_close(a: f64, b: f64, tol_deg: f64) -> bool {
    let diff = (a - b).rem_euclid(360.0);
    diff <= tol_deg || (360.0 - diff) <= tol_deg
}
