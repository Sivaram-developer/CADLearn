//! Deterministic checkpoint DXF diffing by entity handle for before-and-after inspection.
//!
//! Compares two [`GeometrySceneDto`] snapshots (e.g. user-supplied `before.dxf` and `after.dxf`)
//! without synthesizing intermediate geometry.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::dto::{
    BBox2Dto, EntityGeometryDetailDto, EntitySummaryDto, GeometrySceneDto, HatchBoundaryDto,
    HatchBoundaryEdgeDto, HatchEdgeDto, HatchLoopDto, HatchLoopKindDto, HatchPathDto, Point2Dto,
    Point3Dto, PolylineVertexDto,
};

const DIFF_TOL: f64 = 1e-6;

/// Stable summary of a single entity change between two DXF checkpoint snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffEntityEntryDto {
    /// DXF entity handle (uppercase hex).
    pub handle: String,
    /// Canonical entity type (e.g. `"LINE"`, `"CIRCLE"`).
    pub entity_type: String,
    /// Layer name in the relevant snapshot.
    pub layer: String,
    /// Brief factual change summary when modified.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_fields: Vec<String>,
}

/// Result of comparing two DXF checkpoints deterministically by entity handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneDiffDto {
    /// Entities present only in `after`.
    pub added: Vec<DiffEntityEntryDto>,
    /// Entities present only in `before`.
    pub removed: Vec<DiffEntityEntryDto>,
    /// Entities sharing a handle whose layer or geometric summary changed.
    pub modified: Vec<DiffEntityEntryDto>,
    /// Count of handle-matched entities whose summarized fields are unchanged.
    pub unchanged_count: usize,
    /// Entities in `before` lacking a handle (cannot be diffed reliably by handle).
    pub unkeyed_before_count: usize,
    /// Entities in `after` lacking a handle (cannot be diffed reliably by handle).
    pub unkeyed_after_count: usize,
    /// Warnings emitted when snapshots contain duplicate entity handles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Computes a deterministic handle-based diff between two [`GeometrySceneDto`] snapshots.
#[must_use]
pub fn diff_dxf_scenes(before: &GeometrySceneDto, after: &GeometrySceneDto) -> SceneDiffDto {
    let mut before_map: BTreeMap<String, Vec<&EntitySummaryDto>> = BTreeMap::new();
    let mut after_map: BTreeMap<String, Vec<&EntitySummaryDto>> = BTreeMap::new();
    let mut unkeyed_before_count = 0usize;
    let mut unkeyed_after_count = 0usize;

    for e in &before.entities {
        if let Some(h) = &e.handle {
            before_map.entry(h.clone()).or_default().push(e);
        } else {
            unkeyed_before_count += 1;
        }
    }
    for e in &after.entities {
        if let Some(h) = &e.handle {
            after_map.entry(h.clone()).or_default().push(e);
        } else {
            unkeyed_after_count += 1;
        }
    }

    let mut warnings = Vec::new();
    for (h, list) in &before_map {
        if list.len() > 1 {
            warnings.push(format!(
                "Duplicate handle '{h}' appeared {} times in 'before' snapshot; comparing occurrences in order.",
                list.len()
            ));
        }
    }
    for (h, list) in &after_map {
        if list.len() > 1 {
            warnings.push(format!(
                "Duplicate handle '{h}' appeared {} times in 'after' snapshot; comparing occurrences in order.",
                list.len()
            ));
        }
    }

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut modified = Vec::new();
    let mut unchanged_count = 0usize;

    for (h, b_list) in &before_map {
        match after_map.get(h) {
            None => {
                for b in b_list {
                    removed.push(DiffEntityEntryDto {
                        handle: h.clone(),
                        entity_type: b.entity_type.clone(),
                        layer: b.layer.clone(),
                        changed_fields: Vec::new(),
                    });
                }
            }
            Some(a_list) => {
                let paired = b_list.len().min(a_list.len());
                for idx in 0..paired {
                    let changed_fields = changed_summary_fields(b_list[idx], a_list[idx]);
                    if changed_fields.is_empty() {
                        unchanged_count += 1;
                    } else {
                        modified.push(DiffEntityEntryDto {
                            handle: h.clone(),
                            entity_type: a_list[idx].entity_type.clone(),
                            layer: a_list[idx].layer.clone(),
                            changed_fields,
                        });
                    }
                }
                for b in &b_list[paired..] {
                    removed.push(DiffEntityEntryDto {
                        handle: h.clone(),
                        entity_type: b.entity_type.clone(),
                        layer: b.layer.clone(),
                        changed_fields: Vec::new(),
                    });
                }
                for a in &a_list[paired..] {
                    added.push(DiffEntityEntryDto {
                        handle: h.clone(),
                        entity_type: a.entity_type.clone(),
                        layer: a.layer.clone(),
                        changed_fields: Vec::new(),
                    });
                }
            }
        }
    }

    for (h, a_list) in &after_map {
        if !before_map.contains_key(h) {
            for a in a_list {
                added.push(DiffEntityEntryDto {
                    handle: h.clone(),
                    entity_type: a.entity_type.clone(),
                    layer: a.layer.clone(),
                    changed_fields: Vec::new(),
                });
            }
        }
    }

    SceneDiffDto {
        added,
        removed,
        modified,
        unchanged_count,
        unkeyed_before_count,
        unkeyed_after_count,
        warnings,
    }
}

fn f64_diff(a: f64, b: f64) -> bool {
    !(a.is_finite() && b.is_finite()) || (a - b).abs() > DIFF_TOL
}

fn opt_f64_diff(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => f64_diff(x, y),
        _ => true,
    }
}

fn pt2_diff(a: Point2Dto, b: Point2Dto) -> bool {
    f64_diff(a.x, b.x) || f64_diff(a.y, b.y)
}

fn opt_pt_diff(a: Option<Point2Dto>, b: Option<Point2Dto>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(p), Some(q)) => pt2_diff(p, q),
        _ => true,
    }
}

fn pt3_diff(a: Point3Dto, b: Point3Dto) -> bool {
    f64_diff(a.x, b.x) || f64_diff(a.y, b.y) || f64_diff(a.z, b.z)
}

fn opt_pt3_diff(a: Option<Point3Dto>, b: Option<Point3Dto>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(p), Some(q)) => pt3_diff(p, q),
        _ => true,
    }
}

fn opt_bbox_diff(a: Option<BBox2Dto>, b: Option<BBox2Dto>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => {
            f64_diff(x.min_x, y.min_x)
                || f64_diff(x.min_y, y.min_y)
                || f64_diff(x.max_x, y.max_x)
                || f64_diff(x.max_y, y.max_y)
        }
        _ => true,
    }
}

fn verts_diff(a: &[PolylineVertexDto], b: &[PolylineVertexDto]) -> bool {
    a.len() != b.len()
        || a.iter()
            .zip(b)
            .any(|(u, v)| f64_diff(u.x, v.x) || f64_diff(u.y, v.y) || f64_diff(u.bulge, v.bulge))
}

fn opt_verts_diff(a: Option<&[PolylineVertexDto]>, b: Option<&[PolylineVertexDto]>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => verts_diff(x, y),
        _ => true,
    }
}

fn hatch_boundary_edge_diff(a: &HatchBoundaryEdgeDto, b: &HatchBoundaryEdgeDto) -> bool {
    match (a, b) {
        (
            HatchBoundaryEdgeDto::Line { start: s1, end: e1 },
            HatchBoundaryEdgeDto::Line { start: s2, end: e2 },
        ) => pt2_diff(*s1, *s2) || pt2_diff(*e1, *e2),
        (
            HatchBoundaryEdgeDto::Arc {
                center: c1,
                radius: r1,
                start_deg: s1,
                end_deg: e1,
                counter_clockwise: ccw1,
            },
            HatchBoundaryEdgeDto::Arc {
                center: c2,
                radius: r2,
                start_deg: s2,
                end_deg: e2,
                counter_clockwise: ccw2,
            },
        ) => {
            pt2_diff(*c1, *c2)
                || f64_diff(*r1, *r2)
                || f64_diff(*s1, *s2)
                || f64_diff(*e1, *e2)
                || ccw1 != ccw2
        }
        _ => true,
    }
}

fn hatch_path_diff(a: &HatchPathDto, b: &HatchPathDto) -> bool {
    if a.source_handles != b.source_handles {
        return true;
    }
    match (&a.boundary, &b.boundary) {
        (
            HatchBoundaryDto::Polyline {
                vertices: v1,
                closed: c1,
            },
            HatchBoundaryDto::Polyline {
                vertices: v2,
                closed: c2,
            },
        ) => c1 != c2 || verts_diff(v1, v2),
        (HatchBoundaryDto::Edges { edges: e1 }, HatchBoundaryDto::Edges { edges: e2 }) => {
            e1.len() != e2.len()
                || e1
                    .iter()
                    .zip(e2)
                    .any(|(x, y)| hatch_boundary_edge_diff(x, y))
        }
        _ => true,
    }
}

fn opt_hatch_paths_diff(a: Option<&[HatchPathDto]>, b: Option<&[HatchPathDto]>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => {
            x.len() != y.len() || x.iter().zip(y).any(|(u, v)| hatch_path_diff(u, v))
        }
        _ => true,
    }
}

fn hatch_edge_diff(a: &HatchEdgeDto, b: &HatchEdgeDto) -> bool {
    match (a, b) {
        (HatchEdgeDto::Line { start: s1, end: e1 }, HatchEdgeDto::Line { start: s2, end: e2 }) => {
            pt2_diff(*s1, *s2) || pt2_diff(*e1, *e2)
        }
        (
            HatchEdgeDto::Arc {
                center: c1,
                radius: r1,
                start_deg: s1,
                end_deg: e1,
                counter_clockwise: ccw1,
            },
            HatchEdgeDto::Arc {
                center: c2,
                radius: r2,
                start_deg: s2,
                end_deg: e2,
                counter_clockwise: ccw2,
            },
        ) => {
            pt2_diff(*c1, *c2)
                || f64_diff(*r1, *r2)
                || f64_diff(*s1, *s2)
                || f64_diff(*e1, *e2)
                || ccw1 != ccw2
        }
        _ => true,
    }
}

fn hatch_loop_diff(a: &HatchLoopDto, b: &HatchLoopDto) -> bool {
    if a.flags != b.flags || a.source_handles != b.source_handles {
        return true;
    }
    match (&a.kind, &b.kind) {
        (
            HatchLoopKindDto::Polyline {
                vertices: v1,
                closed: c1,
            },
            HatchLoopKindDto::Polyline {
                vertices: v2,
                closed: c2,
            },
        ) => c1 != c2 || verts_diff(v1, v2),
        (HatchLoopKindDto::Edges { edges: e1 }, HatchLoopKindDto::Edges { edges: e2 }) => {
            e1.len() != e2.len() || e1.iter().zip(e2).any(|(x, y)| hatch_edge_diff(x, y))
        }
        (
            HatchLoopKindDto::NotSupported { edge_kind: k1 },
            HatchLoopKindDto::NotSupported { edge_kind: k2 },
        ) => k1 != k2,
        _ => true,
    }
}

fn pt3_slice_diff(a: &[Point3Dto], b: &[Point3Dto]) -> bool {
    a.len() != b.len() || a.iter().zip(b).any(|(u, v)| pt3_diff(*u, *v))
}

fn opt_detail_diff(
    a: Option<&EntityGeometryDetailDto>,
    b: Option<&EntityGeometryDetailDto>,
) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => match (x, y) {
            (
                EntityGeometryDetailDto::Polyline {
                    vertices: v1,
                    closed: c1,
                    elevation: e1,
                    source: s1,
                },
                EntityGeometryDetailDto::Polyline {
                    vertices: v2,
                    closed: c2,
                    elevation: e2,
                    source: s2,
                },
            ) => c1 != c2 || s1 != s2 || f64_diff(*e1, *e2) || verts_diff(v1, v2),
            (
                EntityGeometryDetailDto::ArcAngles {
                    start_deg: s1,
                    end_deg: e1,
                    ccw: c1,
                },
                EntityGeometryDetailDto::ArcAngles {
                    start_deg: s2,
                    end_deg: e2,
                    ccw: c2,
                },
            ) => c1 != c2 || f64_diff(*s1, *s2) || f64_diff(*e1, *e2),
            (
                EntityGeometryDetailDto::EllipseParams {
                    major_axis: m1,
                    ratio: r1,
                    start_param: sp1,
                    end_param: ep1,
                },
                EntityGeometryDetailDto::EllipseParams {
                    major_axis: m2,
                    ratio: r2,
                    start_param: sp2,
                    end_param: ep2,
                },
            ) => {
                opt_pt3_diff(*m1, *m2)
                    || opt_f64_diff(*r1, *r2)
                    || opt_f64_diff(*sp1, *sp2)
                    || opt_f64_diff(*ep1, *ep2)
            }
            (
                EntityGeometryDetailDto::SplineParams {
                    flags: f1,
                    degree: d1,
                    control_points: cp1,
                    fit_points: fp1,
                },
                EntityGeometryDetailDto::SplineParams {
                    flags: f2,
                    degree: d2,
                    control_points: cp2,
                    fit_points: fp2,
                },
            ) => f1 != f2 || d1 != d2 || pt3_slice_diff(cp1, cp2) || pt3_slice_diff(fp1, fp2),
            (
                EntityGeometryDetailDto::DimensionAnchors {
                    dim_type: dt1,
                    def_point: dp1,
                    text_midpoint: tm1,
                    first_point: fp1,
                    second_point: sp1,
                    third_point: tp1,
                    fourth_point: f4p1,
                    rotation_deg: r1,
                    measurement: m1,
                    text_override: to1,
                    dim_style: ds1,
                },
                EntityGeometryDetailDto::DimensionAnchors {
                    dim_type: dt2,
                    def_point: dp2,
                    text_midpoint: tm2,
                    first_point: fp2,
                    second_point: sp2,
                    third_point: tp2,
                    fourth_point: f4p2,
                    rotation_deg: r2,
                    measurement: m2,
                    text_override: to2,
                    dim_style: ds2,
                },
            ) => {
                dt1 != dt2
                    || opt_pt3_diff(*dp1, *dp2)
                    || opt_pt3_diff(*tm1, *tm2)
                    || pt2_diff(*fp1, *fp2)
                    || pt2_diff(*sp1, *sp2)
                    || opt_pt3_diff(*tp1, *tp2)
                    || opt_pt3_diff(*f4p1, *f4p2)
                    || opt_f64_diff(*r1, *r2)
                    || opt_f64_diff(*m1, *m2)
                    || to1 != to2
                    || ds1 != ds2
            }
            (
                EntityGeometryDetailDto::HatchLoops {
                    pattern_name: p1,
                    solid: so1,
                    associative: a1,
                    pattern_scale: sc1,
                    pattern_angle_deg: ang1,
                    loops: l1,
                },
                EntityGeometryDetailDto::HatchLoops {
                    pattern_name: p2,
                    solid: so2,
                    associative: a2,
                    pattern_scale: sc2,
                    pattern_angle_deg: ang2,
                    loops: l2,
                },
            ) => {
                p1 != p2
                    || so1 != so2
                    || a1 != a2
                    || opt_f64_diff(*sc1, *sc2)
                    || opt_f64_diff(*ang1, *ang2)
                    || l1.len() != l2.len()
                    || l1.iter().zip(l2).any(|(u, v)| hatch_loop_diff(u, v))
            }
            (
                EntityGeometryDetailDto::TextParams {
                    height: h1,
                    rotation_deg: r1,
                },
                EntityGeometryDetailDto::TextParams {
                    height: h2,
                    rotation_deg: r2,
                },
            ) => f64_diff(*h1, *h2) || f64_diff(*r1, *r2),
            (
                EntityGeometryDetailDto::MtextParams {
                    height: h1,
                    reference_width: rw1,
                    attachment_point: ap1,
                    rotation_raw: rr1,
                },
                EntityGeometryDetailDto::MtextParams {
                    height: h2,
                    reference_width: rw2,
                    attachment_point: ap2,
                    rotation_raw: rr2,
                },
            ) => {
                opt_f64_diff(*h1, *h2)
                    || opt_f64_diff(*rw1, *rw2)
                    || ap1 != ap2
                    || opt_f64_diff(*rr1, *rr2)
            }
            (
                EntityGeometryDetailDto::InsertParams {
                    scale: s1,
                    rotation_deg: r1,
                    columns: c1,
                    rows: ro1,
                    column_spacing: cs1,
                    row_spacing: rs1,
                },
                EntityGeometryDetailDto::InsertParams {
                    scale: s2,
                    rotation_deg: r2,
                    columns: c2,
                    rows: ro2,
                    column_spacing: cs2,
                    row_spacing: rs2,
                },
            ) => {
                pt3_diff(*s1, *s2)
                    || f64_diff(*r1, *r2)
                    || c1 != c2
                    || ro1 != ro2
                    || f64_diff(*cs1, *cs2)
                    || f64_diff(*rs1, *rs2)
            }
            _ => true,
        },
        _ => true,
    }
}

fn changed_summary_fields(before: &EntitySummaryDto, after: &EntitySummaryDto) -> Vec<String> {
    let mut fields = Vec::new();
    if before.entity_type != after.entity_type {
        fields.push("entity_type".to_owned());
    }
    if before.layer != after.layer {
        fields.push("layer".to_owned());
    }
    if opt_bbox_diff(before.bbox_2d, after.bbox_2d) {
        fields.push("bbox_2d".to_owned());
    }
    if opt_pt_diff(before.center, after.center) {
        fields.push("center".to_owned());
    }
    if opt_pt_diff(before.start, after.start) {
        fields.push("start".to_owned());
    }
    if opt_pt_diff(before.end, after.end) {
        fields.push("end".to_owned());
    }
    if opt_f64_diff(before.radius, after.radius) {
        fields.push("radius".to_owned());
    }
    if opt_f64_diff(before.length, after.length) {
        fields.push("length".to_owned());
    }
    if opt_f64_diff(before.area, after.area) {
        fields.push("area".to_owned());
    }
    if before.closed != after.closed {
        fields.push("closed".to_owned());
    }
    if opt_verts_diff(before.vertices.as_deref(), after.vertices.as_deref()) {
        fields.push("vertices".to_owned());
    }
    if before.text_value != after.text_value {
        fields.push("text_value".to_owned());
    }
    if before.block_name != after.block_name {
        fields.push("block_name".to_owned());
    }
    if before.hatch_pattern != after.hatch_pattern {
        fields.push("hatch_pattern".to_owned());
    }
    if opt_f64_diff(before.hatch_scale, after.hatch_scale) {
        fields.push("hatch_scale".to_owned());
    }
    if opt_f64_diff(before.hatch_angle_deg, after.hatch_angle_deg) {
        fields.push("hatch_angle_deg".to_owned());
    }
    if before.hatch_solid != after.hatch_solid {
        fields.push("hatch_solid".to_owned());
    }
    if opt_hatch_paths_diff(before.hatch_paths.as_deref(), after.hatch_paths.as_deref()) {
        fields.push("hatch_paths".to_owned());
    }
    if before.dimension_type != after.dimension_type {
        fields.push("dimension_type".to_owned());
    }
    if before.color_aci != after.color_aci {
        fields.push("color_aci".to_owned());
    }
    if before.true_color != after.true_color {
        fields.push("true_color".to_owned());
    }
    if before.linetype != after.linetype {
        fields.push("linetype".to_owned());
    }
    if before.lineweight != after.lineweight {
        fields.push("lineweight".to_owned());
    }
    if opt_pt3_diff(before.extrusion, after.extrusion) {
        fields.push("extrusion".to_owned());
    }
    if opt_detail_diff(before.detail.as_ref(), after.detail.as_ref()) {
        fields.push("detail".to_owned());
    }
    fields
}
