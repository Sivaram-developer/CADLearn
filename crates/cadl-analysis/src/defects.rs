//! Deterministic 2D Drawing Defect Detector (`cadl.analysis.defects` `1.0.0`).
//!
//! Identifies geometric, drafting-precision, annotation-override, and layer-discipline
//! defects in parsed [`GeometrySceneDto`] drawings without fabricating missing facts
//! or invoking AI/external services.
//!
//! Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::{
    EntityGeometryDetailDto, EntitySummaryDto, GeometrySceneDto, Point2Dto, UnitsStatusDto,
};

/// Stable schema identifier for serialized drawing defect reports.
pub const DEFECTS_SCHEMA_ID: &str = "cadl.analysis.defects";
/// Semantic version of [`DrawingDefectsDto`].
pub const DEFECTS_SCHEMA_VERSION: &str = "1.0.0";

/// Severity assigned to a detected drawing defect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefectSeverity {
    /// Advisory drafting hygiene or unspecified metadata observation.
    Info,
    /// Probable geometry or precision mistake affecting clean modeling/hatching.
    Warning,
    /// Direct factual contradiction (e.g., overridden dimension text contradicting geometry).
    Error,
}

/// Configurable deterministic thresholds for [`DefectDetector`].
#[derive(Debug, Clone, PartialEq)]
pub struct DefectDetectorOptions {
    /// Relative tolerance for zero-length and duplicate-entity checks (× drawing diagonal).
    pub dup_rel_tol: f64,
    /// Absolute floor for zero-length and duplicate checks.
    pub zero_abs_floor: f64,
    /// Relative maximum gap considered an accidental open-contour micro-gap (× drawing diagonal).
    pub micro_gap_rel_tol: f64,
    /// Optional explicit absolute micro-gap threshold (overrides `micro_gap_rel_tol` when set).
    pub micro_gap_abs_override: Option<f64>,
    /// Minimum angular deviation (deg) flagged as a near-ortho drift.
    pub near_ortho_min_deg: f64,
    /// Maximum angular deviation (deg) flagged as a near-ortho drift.
    pub near_ortho_max_deg: f64,
    /// Maximum tangency error (deg) flagged as a non-tangent fillet kink.
    pub kink_max_deg: f64,
    /// Relative tolerance for comparing dimension text override vs geometric measurement.
    pub dim_override_rel_tol: f64,
    /// Maximum number of open endpoints checked pairwise for micro-gaps.
    pub max_pairwise_checks: usize,
}

impl Default for DefectDetectorOptions {
    fn default() -> Self {
        Self {
            dup_rel_tol: 1e-6,
            zero_abs_floor: 1e-9,
            micro_gap_rel_tol: 0.002,
            micro_gap_abs_override: None,
            near_ortho_min_deg: 0.05,
            near_ortho_max_deg: 1.5,
            kink_max_deg: 5.0,
            dim_override_rel_tol: 1e-3,
            max_pairwise_checks: 500,
        }
    }
}

/// One deterministic defect record in `cadl.analysis.defects` (`1.0.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawingDefectDto {
    /// Stable uppercase defect code.
    pub code: String,
    /// Severity level (`info`, `warning`, `error`).
    pub severity: DefectSeverity,
    /// Epistemic provenance label (`"established_geometry"` or `"inferred"`).
    pub epistemic: String,
    /// 0-based indices into `GeometrySceneDto.entities`.
    pub entity_indices: Vec<usize>,
    /// Exact DXF entity handles corresponding to `entity_indices` (when present).
    pub entity_handles: Vec<String>,
    /// Representative 2D location of the defect in drawing units, when localized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Point2Dto>,
    /// Measured numeric quantity demonstrating the defect, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_value: Option<f64>,
    /// Expected numeric quantity for comparison, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_value: Option<f64>,
    /// Concise human-readable explanation citing factual values.
    pub message: String,
}

/// Versioned output emitted by [`DefectDetector`] (`cadl.analysis.defects` `1.0.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawingDefectsDto {
    /// Schema identifier (`cadl.analysis.defects`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Bounding-box diagonal of the analyzed scene in drawing units.
    pub drawing_diag: f64,
    /// Deterministically sorted defect counts keyed by defect code.
    pub defect_counts: BTreeMap<String, usize>,
    /// Ordered list of detected defects.
    pub defects: Vec<DrawingDefectDto>,
}

impl DrawingDefectsDto {
    /// Serializes this defect report into pretty-printed deterministic JSON.
    pub fn to_json_pretty(&self) -> Result<String, crate::AnalysisError> {
        serde_json::to_string_pretty(self).map_err(|err| crate::AnalysisError::InvalidSceneJson {
            message: err.to_string(),
        })
    }
}

/// Stateless deterministic drawing defect detector over [`GeometrySceneDto`].
#[derive(Debug, Clone, Default)]
pub struct DefectDetector {
    options: DefectDetectorOptions,
}

impl DefectDetector {
    /// Creates a defect detector with the given threshold configuration.
    #[must_use]
    pub fn new(options: DefectDetectorOptions) -> Self {
        Self { options }
    }

    /// Scans `scene` deterministically for geometric, annotation, unit, and layer defects.
    #[must_use]
    pub fn detect(&self, scene: &GeometrySceneDto) -> DrawingDefectsDto {
        let diag = crate::compute_drawing_diag(scene);
        let zero_tol = (self.options.dup_rel_tol * diag).max(self.options.zero_abs_floor);
        let micro_gap_max = self
            .options
            .micro_gap_abs_override
            .unwrap_or_else(|| (self.options.micro_gap_rel_tol * diag).max(zero_tol * 10.0));

        let mut defects = Vec::new();

        check_units(scene, &mut defects);
        check_zero_length(&scene.entities, zero_tol, &mut defects);
        check_duplicates(&scene.entities, zero_tol, &mut defects);
        check_micro_gaps(
            &scene.entities,
            zero_tol,
            micro_gap_max,
            self.options.max_pairwise_checks,
            &mut defects,
        );
        check_non_tangent_kinks(
            &scene.entities,
            zero_tol,
            self.options.near_ortho_min_deg.max(0.1),
            self.options.kink_max_deg,
            &mut defects,
        );
        check_near_ortho_drift(
            &scene.entities,
            zero_tol,
            self.options.near_ortho_min_deg,
            self.options.near_ortho_max_deg,
            &mut defects,
        );
        check_dimension_overrides(
            &scene.entities,
            scene.dimlfac,
            self.options.dim_override_rel_tol,
            &mut defects,
        );
        check_layer_discipline(scene, &mut defects);

        let mut defect_counts: BTreeMap<String, usize> = BTreeMap::new();
        for d in &defects {
            *defect_counts.entry(d.code.clone()).or_insert(0) += 1;
        }

        DrawingDefectsDto {
            schema: DEFECTS_SCHEMA_ID.to_owned(),
            schema_version: DEFECTS_SCHEMA_VERSION.to_owned(),
            drawing_diag: diag,
            defect_counts,
            defects,
        }
    }
}

fn dist(a: Point2Dto, b: Point2Dto) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

fn handles_for(entities: &[EntitySummaryDto], indices: &[usize]) -> Vec<String> {
    indices
        .iter()
        .filter_map(|&i| entities.get(i).and_then(|e| e.handle.clone()))
        .collect()
}

fn bucket_coord(val: f64, cell: f64) -> i64 {
    (val / cell).round() as i64
}

fn check_units(scene: &GeometrySceneDto, out: &mut Vec<DrawingDefectDto>) {
    match &scene.units {
        UnitsStatusDto::Conflicting { note, .. } => {
            out.push(DrawingDefectDto {
                code: "UNITS_HEADER_CONFLICT".to_owned(),
                severity: DefectSeverity::Warning,
                epistemic: "established_geometry".to_owned(),
                entity_indices: Vec::new(),
                entity_handles: Vec::new(),
                location: None,
                measured_value: None,
                expected_value: None,
                message: note.clone(),
            });
        }
        UnitsStatusDto::Unknown { reason } => {
            out.push(DrawingDefectDto {
                code: "UNITS_UNSPECIFIED".to_owned(),
                severity: DefectSeverity::Info,
                epistemic: "established_geometry".to_owned(),
                entity_indices: Vec::new(),
                entity_handles: Vec::new(),
                location: None,
                measured_value: None,
                expected_value: None,
                message: reason.clone(),
            });
        }
        UnitsStatusDto::Known { .. } => {}
    }
}

fn check_zero_length(
    entities: &[EntitySummaryDto],
    zero_tol: f64,
    out: &mut Vec<DrawingDefectDto>,
) {
    for (idx, e) in entities.iter().enumerate() {
        match e.entity_type.as_str() {
            "LINE" => {
                if let (Some(a), Some(b)) = (e.start, e.end) {
                    let len = dist(a, b);
                    if len <= zero_tol {
                        out.push(DrawingDefectDto {
                            code: "ZERO_LENGTH_ENTITY".to_owned(),
                            severity: DefectSeverity::Warning,
                            epistemic: "established_geometry".to_owned(),
                            entity_indices: vec![idx],
                            entity_handles: handles_for(entities, &[idx]),
                            location: Some(a),
                            measured_value: Some(len),
                            expected_value: None,
                            message: format!(
                                "LINE entity #{idx} on layer '{}' has degenerate length {len:.6e}.",
                                e.layer
                            ),
                        });
                    }
                }
            }
            "CIRCLE" | "ARC" => {
                if let Some(r) = e.radius
                    && r <= zero_tol
                {
                    out.push(DrawingDefectDto {
                        code: "ZERO_LENGTH_ENTITY".to_owned(),
                        severity: DefectSeverity::Warning,
                        epistemic: "established_geometry".to_owned(),
                        entity_indices: vec![idx],
                        entity_handles: handles_for(entities, &[idx]),
                        location: e.center,
                        measured_value: Some(r),
                        expected_value: None,
                        message: format!(
                            "{} entity #{idx} on layer '{}' has degenerate radius {r:.6e}.",
                            e.entity_type, e.layer
                        ),
                    });
                }
            }
            "LWPOLYLINE" | "POLYLINE" => {
                if let Some(len) = e.length
                    && len <= zero_tol
                {
                    out.push(DrawingDefectDto {
                        code: "ZERO_LENGTH_ENTITY".to_owned(),
                        severity: DefectSeverity::Warning,
                        epistemic: "established_geometry".to_owned(),
                        entity_indices: vec![idx],
                        entity_handles: handles_for(entities, &[idx]),
                        location: e.start,
                        measured_value: Some(len),
                        expected_value: None,
                        message: format!(
                            "{} entity #{idx} on layer '{}' has degenerate total length {len:.6e}.",
                            e.entity_type, e.layer
                        ),
                    });
                }
            }
            _ => {}
        }
    }
}

fn check_duplicates(entities: &[EntitySummaryDto], tol: f64, out: &mut Vec<DrawingDefectDto>) {
    let cell = (tol * 2.0).max(1e-9);
    // Bucket by (entity_type, layer, qx, qy) using midpoint (LINE) or center (CIRCLE/ARC).
    let mut buckets: BTreeMap<(&str, &str, i64, i64), Vec<usize>> = BTreeMap::new();
    let mut keys: Vec<Option<(&str, &str, i64, i64)>> = Vec::with_capacity(entities.len());

    for (idx, e) in entities.iter().enumerate() {
        let anchor = match e.entity_type.as_str() {
            "LINE" => match (e.start, e.end) {
                (Some(s), Some(t)) => Some(Point2Dto {
                    x: 0.5 * (s.x + t.x),
                    y: 0.5 * (s.y + t.y),
                }),
                _ => None,
            },
            "CIRCLE" | "ARC" => e.center,
            _ => None,
        };
        if let Some(pt) = anchor.filter(|p| p.is_finite()) {
            let key = (
                e.entity_type.as_str(),
                e.layer.as_str(),
                bucket_coord(pt.x, cell),
                bucket_coord(pt.y, cell),
            );
            buckets.entry(key).or_default().push(idx);
            keys.push(Some(key));
        } else {
            keys.push(None);
        }
    }

    for (i, key_opt) in keys.iter().enumerate() {
        let Some((etype, layer, qx, qy)) = *key_opt else {
            continue;
        };
        let a = &entities[i];
        let mut candidates = Vec::new();
        for dx in -1..=1 {
            let Some(nx) = qx.checked_add(dx) else {
                continue;
            };
            for dy in -1..=1 {
                let Some(ny) = qy.checked_add(dy) else {
                    continue;
                };
                if let Some(list) = buckets.get(&(etype, layer, nx, ny)) {
                    for &j in list {
                        if j > i {
                            candidates.push(j);
                        }
                    }
                }
            }
        }
        candidates.sort_unstable();

        for j in candidates {
            let b = &entities[j];
            let (is_dup, loc) = match a.entity_type.as_str() {
                "LINE" => match (a.start, a.end, b.start, b.end) {
                    (Some(sa), Some(ea), Some(sb), Some(eb)) => {
                        let same = (dist(sa, sb) <= tol && dist(ea, eb) <= tol)
                            || (dist(sa, eb) <= tol && dist(ea, sb) <= tol);
                        (same, Some(sa))
                    }
                    _ => (false, None),
                },
                "CIRCLE" => match (a.center, a.radius, b.center, b.radius) {
                    (Some(ca), Some(ra), Some(cb), Some(rb)) => {
                        (dist(ca, cb) <= tol && (ra - rb).abs() <= tol, Some(ca))
                    }
                    _ => (false, None),
                },
                "ARC" => match (
                    a.center, a.radius, a.start, a.end, b.center, b.radius, b.start, b.end,
                ) {
                    (
                        Some(ca),
                        Some(ra),
                        Some(sa),
                        Some(ea),
                        Some(cb),
                        Some(rb),
                        Some(sb),
                        Some(eb),
                    ) => (
                        dist(ca, cb) <= tol
                            && (ra - rb).abs() <= tol
                            && dist(sa, sb) <= tol
                            && dist(ea, eb) <= tol,
                        Some(ca),
                    ),
                    _ => (false, None),
                },
                _ => (false, None),
            };
            if is_dup {
                out.push(DrawingDefectDto {
                    code: "DUPLICATE_OVERLAPPING_ENTITY".to_owned(),
                    severity: DefectSeverity::Warning,
                    epistemic: "established_geometry".to_owned(),
                    entity_indices: vec![i, j],
                    entity_handles: handles_for(entities, &[i, j]),
                    location: loc,
                    measured_value: None,
                    expected_value: None,
                    message: format!(
                        "Duplicate overlapping {} entities #{i} and #{j} on layer '{}'.",
                        a.entity_type, a.layer
                    ),
                });
            }
        }
    }
}

fn check_micro_gaps(
    entities: &[EntitySummaryDto],
    zero_tol: f64,
    micro_gap_max: f64,
    max_checks: usize,
    out: &mut Vec<DrawingDefectDto>,
) {
    let mut endpoints: Vec<(usize, Point2Dto)> = Vec::new();
    for (idx, e) in entities.iter().enumerate() {
        match e.entity_type.as_str() {
            "LINE" | "ARC" => {
                if let (Some(a), Some(b)) = (e.start, e.end) {
                    endpoints.push((idx, a));
                    endpoints.push((idx, b));
                }
            }
            "LWPOLYLINE" | "POLYLINE" => {
                let closed = matches!(
                    &e.detail,
                    Some(EntityGeometryDetailDto::Polyline { closed: true, .. })
                );
                if !closed && let (Some(a), Some(b)) = (e.start, e.end) {
                    endpoints.push((idx, a));
                    endpoints.push((idx, b));
                }
            }
            _ => {}
        }
    }
    if endpoints.len() > max_checks {
        return;
    }

    // Track endpoints already cleanly connected within zero_tol so valid corners are never flagged.
    let mut connected = vec![false; endpoints.len()];
    for i in 0..endpoints.len() {
        for j in (i + 1)..endpoints.len() {
            if endpoints[i].0 != endpoints[j].0 && dist(endpoints[i].1, endpoints[j].1) <= zero_tol
            {
                connected[i] = true;
                connected[j] = true;
            }
        }
    }

    for i in 0..endpoints.len() {
        if connected[i] {
            continue;
        }
        for j in (i + 1)..endpoints.len() {
            if connected[j] {
                continue;
            }
            let d = dist(endpoints[i].1, endpoints[j].1);
            if d > zero_tol && d <= micro_gap_max {
                let (ea, eb) = (endpoints[i].0, endpoints[j].0);
                let loc = Point2Dto {
                    x: 0.5 * (endpoints[i].1.x + endpoints[j].1.x),
                    y: 0.5 * (endpoints[i].1.y + endpoints[j].1.y),
                };
                let indices = if ea == eb { vec![ea] } else { vec![ea, eb] };
                out.push(DrawingDefectDto {
                    code: "OPEN_CONTOUR_MICRO_GAP".to_owned(),
                    severity: DefectSeverity::Warning,
                    epistemic: "established_geometry".to_owned(),
                    entity_handles: handles_for(entities, &indices),
                    entity_indices: indices,
                    location: Some(loc),
                    measured_value: Some(d),
                    expected_value: Some(0.0),
                    message: format!(
                        "Open-contour micro-gap of {d:.6} between entity #{ea} and #{eb} (may break HATCH/BOUNDARY)."
                    ),
                });
            }
        }
    }
}

fn check_non_tangent_kinks(
    entities: &[EntitySummaryDto],
    tol: f64,
    min_deg: f64,
    max_deg: f64,
    out: &mut Vec<DrawingDefectDto>,
) {
    type LineBucketEntry = (usize, Point2Dto, (f64, f64));
    let cell = (tol * 2.0).max(1e-9);
    // Bucket LINE endpoints spatially so kink checks scale linearly with entity count.
    let mut line_buckets: BTreeMap<(i64, i64), Vec<LineBucketEntry>> = BTreeMap::new();
    for (li, line) in entities.iter().enumerate() {
        if line.entity_type != "LINE" {
            continue;
        }
        let (Some(ls), Some(le)) = (line.start, line.end) else {
            continue;
        };
        let len = dist(ls, le);
        if len <= tol {
            continue;
        }
        let ldir = ((le.x - ls.x) / len, (le.y - ls.y) / len);
        for ep in [ls, le] {
            if ep.is_finite() {
                line_buckets
                    .entry((bucket_coord(ep.x, cell), bucket_coord(ep.y, cell)))
                    .or_default()
                    .push((li, ep, ldir));
            }
        }
    }

    for (ai, arc) in entities.iter().enumerate() {
        if arc.entity_type != "ARC" {
            continue;
        }
        let (Some(center), Some(radius), Some(a_start), Some(a_end)) =
            (arc.center, arc.radius, arc.start, arc.end)
        else {
            continue;
        };
        if radius <= tol {
            continue;
        }
        for join in [a_start, a_end] {
            if !join.is_finite() {
                continue;
            }
            let rvec = (join.x - center.x, join.y - center.y);
            let rlen = rvec.0.hypot(rvec.1);
            if rlen <= tol {
                continue;
            }
            let radial = (rvec.0 / rlen, rvec.1 / rlen);
            let qx = bucket_coord(join.x, cell);
            let qy = bucket_coord(join.y, cell);
            let mut hits: Vec<(usize, (f64, f64))> = Vec::new();
            for dx in -1..=1 {
                let Some(nx) = qx.checked_add(dx) else {
                    continue;
                };
                for dy in -1..=1 {
                    let Some(ny) = qy.checked_add(dy) else {
                        continue;
                    };
                    if let Some(list) = line_buckets.get(&(nx, ny)) {
                        for &(li, ep, ldir) in list {
                            if dist(ep, join) <= tol {
                                hits.push((li, ldir));
                            }
                        }
                    }
                }
            }
            hits.sort_by_key(|(li, _)| *li);
            let mut seen_line = BTreeSet::new();
            for (li, ldir) in hits {
                if !seen_line.insert(li) {
                    continue;
                }
                let dot_abs = (ldir.0 * radial.0 + ldir.1 * radial.1)
                    .abs()
                    .clamp(0.0, 1.0);
                // Tangency error = |90 deg - angle(line, radial)| = asin(|line . radial|).
                let err_deg = dot_abs.asin().to_degrees();
                if err_deg > min_deg && err_deg <= max_deg {
                    out.push(DrawingDefectDto {
                        code: "NON_TANGENT_FILLET_KINK".to_owned(),
                        severity: DefectSeverity::Warning,
                        epistemic: "inferred".to_owned(),
                        entity_indices: vec![ai, li],
                        entity_handles: handles_for(entities, &[ai, li]),
                        location: Some(join),
                        measured_value: Some(err_deg),
                        expected_value: Some(0.0),
                        message: format!(
                            "ARC #{ai} and LINE #{li} meet with tangency error {err_deg:.3} deg (expected tangent join)."
                        ),
                    });
                }
            }
        }
    }
}

fn check_near_ortho_drift(
    entities: &[EntitySummaryDto],
    zero_tol: f64,
    min_deg: f64,
    max_deg: f64,
    out: &mut Vec<DrawingDefectDto>,
) {
    for (idx, e) in entities.iter().enumerate() {
        if e.entity_type != "LINE" {
            continue;
        }
        let (Some(a), Some(b)) = (e.start, e.end) else {
            continue;
        };
        let len = dist(a, b);
        if len <= zero_tol {
            continue;
        }
        let ang_deg = (b.y - a.y).atan2(b.x - a.x).rem_euclid(TAU).to_degrees();
        let rem90 = ang_deg.rem_euclid(90.0);
        let drift = rem90.min(90.0 - rem90);
        if drift > min_deg && drift <= max_deg {
            let nearest = ((ang_deg / 90.0).round() * 90.0).rem_euclid(360.0);
            out.push(DrawingDefectDto {
                code: "NEAR_ORTHO_DRIFT".to_owned(),
                severity: DefectSeverity::Warning,
                epistemic: "inferred".to_owned(),
                entity_indices: vec![idx],
                entity_handles: handles_for(entities, &[idx]),
                location: Some(Point2Dto {
                    x: 0.5 * (a.x + b.x),
                    y: 0.5 * (a.y + b.y),
                }),
                measured_value: Some(ang_deg),
                expected_value: Some(nearest),
                message: format!(
                    "LINE #{idx} angle {ang_deg:.3} deg drifts {drift:.3} deg from cardinal axis {nearest:.0} deg (possible missed ORTHO/snap)."
                ),
            });
        }
    }
}

fn check_dimension_overrides(
    entities: &[EntitySummaryDto],
    dimlfac: Option<f64>,
    rel_tol: f64,
    out: &mut Vec<DrawingDefectDto>,
) {
    let lfac = dimlfac.unwrap_or(1.0);
    for (idx, e) in entities.iter().enumerate() {
        if e.entity_type != "DIMENSION" {
            continue;
        }
        let (Some(meas), Some(raw_override)) = (e.length, e.text_value.as_deref()) else {
            continue;
        };
        let trimmed = raw_override.trim();
        if trimmed.is_empty() || trimmed == "<>" || trimmed.contains("<>") {
            continue;
        }
        let Ok(override_val) = trimmed.parse::<f64>() else {
            continue;
        };
        if !override_val.is_finite() {
            continue;
        }
        let expected = meas * lfac;
        let tol = (expected.abs() * rel_tol).max(1e-6);
        if (override_val - expected).abs() > tol {
            out.push(DrawingDefectDto {
                code: "DIMENSION_OVERRIDE_MISMATCH".to_owned(),
                severity: DefectSeverity::Error,
                epistemic: "established_geometry".to_owned(),
                entity_indices: vec![idx],
                entity_handles: handles_for(entities, &[idx]),
                location: e.start,
                measured_value: Some(override_val),
                expected_value: Some(expected),
                message: format!(
                    "DIMENSION #{idx} text override '{trimmed}' contradicts true geometric measurement {expected:.6}."
                ),
            });
        }
    }
}

fn check_layer_discipline(scene: &GeometrySceneDto, out: &mut Vec<DrawingDefectDto>) {
    let has_dim_layer = scene.layers.iter().any(|l| {
        let u = l.name.to_ascii_uppercase();
        u != "0" && (u.contains("DIM") || u.contains("ANNO") || u.contains("TEXT"))
    });
    let has_hatch_layer = scene.layers.iter().any(|l| {
        let u = l.name.to_ascii_uppercase();
        u != "0" && u.contains("HATCH")
    });

    for (idx, e) in scene.entities.iter().enumerate() {
        if e.layer != "0" {
            continue;
        }
        if (e.entity_type == "DIMENSION" && has_dim_layer)
            || (e.entity_type == "HATCH" && has_hatch_layer)
        {
            out.push(DrawingDefectDto {
                code: "LAYER_DISCIPLINE_ANOMALY".to_owned(),
                severity: DefectSeverity::Info,
                epistemic: "inferred".to_owned(),
                entity_indices: vec![idx],
                entity_handles: handles_for(&scene.entities, &[idx]),
                location: e.center.or(e.start),
                measured_value: None,
                expected_value: None,
                message: format!(
                    "{} entity #{idx} sits on layer '0' even though a dedicated discipline layer exists.",
                    e.entity_type
                ),
            });
        }
    }
}
