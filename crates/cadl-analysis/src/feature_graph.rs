//! Deterministic 2D Relational & Constraint Feature Graph Extractor.
//!
//! Produces [`FeatureGraphDto`] (`cadl.analysis.feature_graph` `1.0.0`) from a
//! [`GeometrySceneDto`] using scale-relative tolerances derived from the drawing
//! bounding diagonal. Runs purely in Rust with zero AI, network, or CAD SDK dependencies.
//!
//! Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use serde::{Deserialize, Serialize};

use crate::{EntityGeometryDetailDto, EntitySummaryDto, GeometrySceneDto, Point2Dto};

/// Stable schema identifier for serialized feature graphs.
pub const FEATURE_GRAPH_SCHEMA_ID: &str = "cadl.analysis.feature_graph";
/// Semantic version of [`FeatureGraphDto`].
pub const FEATURE_GRAPH_SCHEMA_VERSION: &str = "1.0.0";

const MAX_PATTERN_ENTITIES: usize = 100;
const MAX_SYMMETRY_LINE_CAP: usize = 40;
const MAX_SYMMETRY_CIRCLE_PAIRS: usize = MAX_SYMMETRY_LINE_CAP * (MAX_SYMMETRY_LINE_CAP - 1) / 2;

/// Configurable deterministic tolerances and complexity bounds for [`FeatureGraphExtractor`].
#[derive(Debug, Clone, PartialEq)]
pub struct FeatureGraphOptions {
    /// Relative linear tolerance multiplied by the drawing bounding-box diagonal.
    pub linear_rel_tol: f64,
    /// Minimum absolute linear tolerance floor when the drawing diagonal is very small.
    pub linear_abs_floor: f64,
    /// Angular tolerance in degrees for tangency, collinearity, parallelism, and symmetry checks.
    pub angle_tol_deg: f64,
    /// Maximum number of line/arc segments allowed for pairwise `O(n^2)` relation checks.
    pub max_pairwise_segments: usize,
    /// Maximum number of anchor entities allowed for candidate symmetry axis enumeration.
    pub max_symmetry_entities: usize,
}

impl Default for FeatureGraphOptions {
    fn default() -> Self {
        Self {
            linear_rel_tol: 1e-6,
            linear_abs_floor: 1e-9,
            angle_tol_deg: 0.1,
            max_pairwise_segments: 500,
            max_symmetry_entities: 200,
        }
    }
}

/// Non-fatal diagnostic emitted when a heuristic limit skips an expensive check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureGraphDiagnosticDto {
    /// Stable diagnostic code.
    pub code: String,
    /// Human-readable diagnostic note.
    pub message: String,
}

/// Deterministic geometric relation linking entities in `GeometrySceneDto.entities`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "relation", rename_all = "snake_case")]
pub enum GeometricRelationDto {
    /// Two distinct entities share a coincident endpoint within tolerance.
    EndpointCoincident {
        /// First entity index in `GeometrySceneDto.entities`.
        a: usize,
        /// Second entity index in `GeometrySceneDto.entities`.
        b: usize,
        /// Shared coincident point.
        point: Point2Dto,
    },
    /// Circular arc smoothly joining two non-parallel straight segments (classic `FILLET`).
    TangentFilletCandidate {
        /// Entity index owning the fillet arc (equals `parent_a`/`parent_b` inside a polyline).
        arc_entity: usize,
        /// First parent line entity index.
        parent_a: usize,
        /// Second parent line entity index.
        parent_b: usize,
        /// Fillet arc radius in drawing units.
        radius: f64,
        /// Restored sharp corner where the two parent lines intersect.
        virtual_corner: Point2Dto,
        /// `true` when all three segments originate from the same `LWPOLYLINE`/`POLYLINE`.
        same_entity_polyline: bool,
    },
    /// Short bevel segment cutting across a corner formed by two non-parallel lines (`CHAMFER`).
    ChamferCandidate {
        /// Entity index owning the bevel segment.
        bevel_entity: usize,
        /// First parent line entity index.
        parent_a: usize,
        /// Second parent line entity index.
        parent_b: usize,
        /// Setback distance along `parent_a` from the virtual sharp corner.
        dist_a: f64,
        /// Setback distance along `parent_b` from the virtual sharp corner.
        dist_b: f64,
        /// Restored sharp corner where the two parent lines intersect.
        virtual_corner: Point2Dto,
        /// `true` when all three segments originate from the same polyline.
        same_entity_polyline: bool,
    },
    /// Two collinear non-overlapping line segments split across an intersecting boundary (`TRIM`).
    CollinearTrimSplit {
        /// First collinear entity index.
        segment_a: usize,
        /// Second collinear entity index.
        segment_b: usize,
        /// Gap width between the facing endpoints.
        gap_distance: f64,
        /// Candidate cutting entity indices intersecting the gap endpoints.
        cutting_candidates: Vec<usize>,
    },
    /// Two parallel line segments with positive projected overlap (candidate `OFFSET`).
    ParallelOffset {
        /// First entity index.
        a: usize,
        /// Second entity index.
        b: usize,
        /// Perpendicular separation distance in drawing units.
        distance: f64,
        /// Projected overlap divided by the shorter segment's length (`0.0..=1.0`).
        overlap_ratio: f64,
    },
    /// Two or more circular entities sharing a center point within tolerance.
    Concentric {
        /// Sorted entity indices belonging to the concentric group.
        entities: Vec<usize>,
        /// Shared center point.
        center: Point2Dto,
    },
    /// Bilateral reflection symmetry axis pairing geometric entities deterministically.
    BilateralSymmetry {
        /// Reference point on the reflection axis.
        axis_origin: Point2Dto,
        /// Axis orientation in degrees `[0, 180)`.
        axis_angle_deg: f64,
        /// Canonical sorted list of paired entity indices `(i, j)` with `i < j`.
        pairs: Vec<(usize, usize)>,
        /// Number of entities that map onto themselves across the axis.
        self_symmetric_count: usize,
    },
    /// Equal-radius circular entities arranged at constant angular spacing (`ARRAYPOLAR`).
    PolarRepetition {
        /// Pitch-circle center point.
        center: Point2Dto,
        /// Number of repeated entities in the pattern.
        count: usize,
        /// Constant angular step between neighbors in degrees.
        step_deg: f64,
        /// Distance from `center` to each member center.
        pitch_radius: f64,
        /// `true` when members wrap evenly around a full 360-degree ring.
        full_circle: bool,
        /// Sorted member entity indices.
        entities: Vec<usize>,
    },
    /// Equal-radius circles or identical block inserts aligned at constant spacing (`ARRAYRECT`).
    LinearArrayGroup {
        /// Pattern axis direction in degrees `[0, 180)`.
        direction_deg: f64,
        /// Constant center-to-center spacing along the pattern axis.
        step_distance: f64,
        /// Number of repeated members.
        count: usize,
        /// Ordered member entity indices along the axis.
        entities: Vec<usize>,
    },
    /// Cluster of straight segments sharing a non-cardinal orthogonal frame (rotated `UCS`).
    RotatedFrameCluster {
        /// Local minimum-corner origin in the rotated frame.
        origin: Point2Dto,
        /// Dominant local frame rotation angle in degrees `(0, 90)`.
        angle_deg: f64,
        /// Sorted entity indices contributing to this rotated frame.
        members: Vec<usize>,
    },
}

impl GeometricRelationDto {
    /// Returns the stable `snake_case` relation kind name.
    #[must_use]
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::EndpointCoincident { .. } => "endpoint_coincident",
            Self::TangentFilletCandidate { .. } => "tangent_fillet_candidate",
            Self::ChamferCandidate { .. } => "chamfer_candidate",
            Self::CollinearTrimSplit { .. } => "collinear_trim_split",
            Self::ParallelOffset { .. } => "parallel_offset",
            Self::Concentric { .. } => "concentric",
            Self::BilateralSymmetry { .. } => "bilateral_symmetry",
            Self::PolarRepetition { .. } => "polar_repetition",
            Self::LinearArrayGroup { .. } => "linear_array_group",
            Self::RotatedFrameCluster { .. } => "rotated_frame_cluster",
        }
    }
}

/// Versioned output emitted by [`FeatureGraphExtractor`] (`cadl.analysis.feature_graph` `1.0.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureGraphDto {
    /// Schema identifier (`cadl.analysis.feature_graph`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Bounding-box diagonal of the analyzed scene in drawing units (for scale normalization).
    pub drawing_diag: f64,
    /// Scale-relative linear tolerance actually used during extraction.
    pub linear_tolerance: f64,
    /// Angular tolerance in degrees used during extraction.
    pub angle_tolerance_deg: f64,
    /// Number of entities in the source `GeometrySceneDto`.
    pub entity_count: usize,
    /// Deterministically sorted relation counts keyed by `relation` kind name.
    pub relation_counts: BTreeMap<String, usize>,
    /// Extracted relational edges in canonical deterministic order.
    pub relations: Vec<GeometricRelationDto>,
    /// Non-fatal diagnostics (e.g., when a complexity cap skipped an `O(n^2)` pass).
    pub diagnostics: Vec<FeatureGraphDiagnosticDto>,
}

impl FeatureGraphDto {
    /// Serializes this feature graph into pretty-printed deterministic JSON.
    pub fn to_json_pretty(&self) -> Result<String, crate::AnalysisError> {
        serde_json::to_string_pretty(self).map_err(|err| crate::AnalysisError::InvalidSceneJson {
            message: err.to_string(),
        })
    }
}

/// Stateless deterministic extractor producing [`FeatureGraphDto`] from a [`GeometrySceneDto`].
#[derive(Debug, Clone, Default)]
pub struct FeatureGraphExtractor {
    options: FeatureGraphOptions,
}

impl FeatureGraphExtractor {
    /// Creates an extractor with the given tolerance and cap options.
    #[must_use]
    pub fn new(options: FeatureGraphOptions) -> Self {
        Self { options }
    }

    /// Extracts relational geometric features deterministically from `scene`.
    #[must_use]
    pub fn extract(&self, scene: &GeometrySceneDto) -> FeatureGraphDto {
        let diag = compute_drawing_diag(scene);
        let linear_tol = (self.options.linear_rel_tol * diag).max(self.options.linear_abs_floor);
        let angle_tol_rad = self.options.angle_tol_deg.to_radians();

        let (lines, arcs, circles, inserts) = collect_primitives(&scene.entities, linear_tol);
        let mut relations = Vec::new();
        let mut diagnostics = Vec::new();

        // 1. Concentric circles & arcs (fast clustering).
        detect_concentric(&arcs, &circles, linear_tol, &mut relations);

        // 2. Polar & linear repetitions (equal-radius circles + matching block inserts).
        detect_polar_repetitions(
            &circles,
            &arcs,
            linear_tol,
            angle_tol_rad,
            &mut relations,
            &mut diagnostics,
        );
        detect_linear_arrays(
            &circles,
            &inserts,
            linear_tol,
            angle_tol_rad,
            &mut relations,
            &mut diagnostics,
        );

        // 3. Pairwise line/arc relations (guarded by complexity bound).
        if lines.len() + arcs.len() <= self.options.max_pairwise_segments {
            detect_endpoint_coincidences(&lines, &arcs, linear_tol, &mut relations);
            detect_fillets(&lines, &arcs, linear_tol, angle_tol_rad, &mut relations);
            detect_chamfers(&lines, linear_tol, angle_tol_rad, &mut relations);
            detect_collinear_trim_splits(
                &lines,
                &arcs,
                &circles,
                linear_tol,
                angle_tol_rad,
                &mut relations,
            );
            detect_parallel_offsets(&lines, linear_tol, angle_tol_rad, &mut relations);
        } else {
            diagnostics.push(FeatureGraphDiagnosticDto {
                code: "PAIRWISE_SEGMENT_CAP_EXCEEDED".to_owned(),
                message: format!(
                    "Skipped O(n^2) segment relation passes: {} segments exceed cap {}.",
                    lines.len() + arcs.len(),
                    self.options.max_pairwise_segments
                ),
            });
        }

        // 4. Rotated non-cardinal local UCS frame clusters.
        detect_rotated_frame_clusters(
            &lines,
            linear_tol,
            self.options.angle_tol_deg,
            &mut relations,
        );

        // 5. Bilateral reflection symmetry axes (rotation- & translation-invariant).
        let drawable_count = scene
            .entities
            .iter()
            .filter(|e| {
                matches!(
                    e.entity_type.as_str(),
                    "LINE" | "CIRCLE" | "ARC" | "LWPOLYLINE" | "POLYLINE"
                )
            })
            .count();
        if drawable_count <= self.options.max_symmetry_entities {
            detect_bilateral_symmetry(
                &scene.entities,
                &lines,
                &circles,
                &arcs,
                linear_tol,
                angle_tol_rad,
                &mut relations,
            );
        } else {
            diagnostics.push(FeatureGraphDiagnosticDto {
                code: "SYMMETRY_ENTITY_CAP_EXCEEDED".to_owned(),
                message: format!(
                    "Skipped bilateral symmetry scan: {drawable_count} drawable entities exceed cap {}.",
                    self.options.max_symmetry_entities
                ),
            });
        }

        let mut relation_counts: BTreeMap<String, usize> = BTreeMap::new();
        for rel in &relations {
            *relation_counts
                .entry(rel.kind_name().to_owned())
                .or_insert(0) += 1;
        }

        FeatureGraphDto {
            schema: FEATURE_GRAPH_SCHEMA_ID.to_owned(),
            schema_version: FEATURE_GRAPH_SCHEMA_VERSION.to_owned(),
            drawing_diag: diag,
            linear_tolerance: linear_tol,
            angle_tolerance_deg: self.options.angle_tol_deg,
            entity_count: scene.entities.len(),
            relation_counts,
            relations,
            diagnostics,
        }
    }
}

// ---------------------------------------------------------------------------
// Internal normalized geometric primitives
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct LinePrim {
    entity_index: usize,
    from_polyline: bool,
    a: Point2Dto,
    b: Point2Dto,
    dir: (f64, f64),
    len: f64,
}

#[derive(Debug, Clone, Copy)]
struct ArcPrim {
    entity_index: usize,
    from_polyline: bool,
    center: Point2Dto,
    radius: f64,
    start: Point2Dto,
    end: Point2Dto,
    start_rad: f64,
    sweep_rad: f64, // positive CCW in (0, TAU]
}

#[derive(Debug, Clone, Copy)]
struct CirclePrim {
    entity_index: usize,
    center: Point2Dto,
    radius: f64,
}

#[derive(Debug, Clone)]
struct InsertPrim {
    entity_index: usize,
    block_name: String,
    point: Point2Dto,
}

fn is_drawable_geometry(entity: &EntitySummaryDto) -> bool {
    matches!(
        entity.entity_type.as_str(),
        "LINE" | "ARC" | "CIRCLE" | "LWPOLYLINE" | "POLYLINE"
    )
}

/// Computes the 2D bounding-box diagonal of finite entities in `scene` (`0.0` if empty).
#[must_use]
pub fn compute_drawing_diag(scene: &GeometrySceneDto) -> f64 {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut include = |p: Point2Dto| {
        if p.is_finite() {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
    };

    for entity in &scene.entities {
        if let Some(bb) = entity.bbox_2d {
            include(Point2Dto {
                x: bb.min_x,
                y: bb.min_y,
            });
            include(Point2Dto {
                x: bb.max_x,
                y: bb.max_y,
            });
        } else {
            for pt in [entity.center, entity.start, entity.end]
                .into_iter()
                .flatten()
            {
                include(pt);
            }
        }
    }

    if min_x.is_finite() && max_x.is_finite() && min_y.is_finite() && max_y.is_finite() {
        (max_x - min_x).hypot(max_y - min_y)
    } else {
        0.0
    }
}

fn dist(a: Point2Dto, b: Point2Dto) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

fn dot(u: (f64, f64), v: (f64, f64)) -> f64 {
    u.0 * v.0 + u.1 * v.1
}

fn cross(u: (f64, f64), v: (f64, f64)) -> f64 {
    u.0 * v.1 - u.1 * v.0
}

fn wrap_tau(rad: f64) -> f64 {
    let r = rad.rem_euclid(TAU);
    if r >= TAU { 0.0 } else { r }
}

fn wrap_pi_deg(deg: f64) -> f64 {
    let mut r = deg.rem_euclid(180.0);
    if r >= 180.0 - 1e-9 {
        r = 0.0;
    }
    r
}

fn make_line(
    entity_index: usize,
    from_polyline: bool,
    a: Point2Dto,
    b: Point2Dto,
    min_len: f64,
) -> Option<LinePrim> {
    if !a.is_finite() || !b.is_finite() {
        return None;
    }
    let len = dist(a, b);
    if len <= min_len {
        return None;
    }
    Some(LinePrim {
        entity_index,
        from_polyline,
        a,
        b,
        dir: ((b.x - a.x) / len, (b.y - a.y) / len),
        len,
    })
}

fn bulge_to_arc(
    entity_index: usize,
    p: Point2Dto,
    q: Point2Dto,
    bulge: f64,
    min_len: f64,
) -> Option<ArcPrim> {
    let chord = dist(p, q);
    if !bulge.is_finite() || bulge.abs() <= 1e-12 || chord <= min_len {
        return None;
    }
    let dx = q.x - p.x;
    let dy = q.y - p.y;
    let mx = 0.5 * (p.x + q.x);
    let my = 0.5 * (p.y + q.y);
    let nx = -dy / chord;
    let ny = dx / chord;
    let k = chord * (1.0 - bulge * bulge) / (4.0 * bulge);
    let center = Point2Dto {
        x: mx + k * nx,
        y: my + k * ny,
    };
    let radius = 0.25 * chord * (bulge.abs() + 1.0 / bulge.abs());
    if !center.is_finite() || !radius.is_finite() || radius <= min_len {
        return None;
    }
    let signed_sweep = 4.0 * bulge.atan();
    // Normalize to CCW positive sweep from start -> end.
    let (start, end, start_rad, sweep_rad) = if signed_sweep >= 0.0 {
        let s = (p.y - center.y).atan2(p.x - center.x);
        (p, q, wrap_tau(s), signed_sweep)
    } else {
        let s = (q.y - center.y).atan2(q.x - center.x);
        (q, p, wrap_tau(s), -signed_sweep)
    };
    Some(ArcPrim {
        entity_index,
        from_polyline: true,
        center,
        radius,
        start,
        end,
        start_rad,
        sweep_rad,
    })
}

fn collect_primitives(
    entities: &[EntitySummaryDto],
    min_len: f64,
) -> (
    Vec<LinePrim>,
    Vec<ArcPrim>,
    Vec<CirclePrim>,
    Vec<InsertPrim>,
) {
    let mut lines = Vec::new();
    let mut arcs = Vec::new();
    let mut circles = Vec::new();
    let mut inserts = Vec::new();

    for (idx, entity) in entities.iter().enumerate() {
        match entity.entity_type.as_str() {
            "LINE" => {
                if let (Some(a), Some(b)) = (entity.start, entity.end)
                    && let Some(seg) = make_line(idx, false, a, b, min_len)
                {
                    lines.push(seg);
                }
            }
            "CIRCLE" => {
                if let (Some(center), Some(radius)) = (entity.center, entity.radius)
                    && center.is_finite()
                    && radius.is_finite()
                    && radius > min_len
                {
                    circles.push(CirclePrim {
                        entity_index: idx,
                        center,
                        radius,
                    });
                }
            }
            "ARC" => {
                if let (Some(center), Some(radius)) = (entity.center, entity.radius)
                    && center.is_finite()
                    && radius.is_finite()
                    && radius > min_len
                {
                    if let Some(EntityGeometryDetailDto::ArcAngles {
                        start_deg, end_deg, ..
                    }) = &entity.detail
                    {
                        let s = start_deg.to_radians();
                        let e = end_deg.to_radians();
                        let sweep = wrap_tau(e - s);
                        if sweep > 1e-9 {
                            let start = Point2Dto {
                                x: center.x + radius * s.cos(),
                                y: center.y + radius * s.sin(),
                            };
                            let end = Point2Dto {
                                x: center.x + radius * e.cos(),
                                y: center.y + radius * e.sin(),
                            };
                            arcs.push(ArcPrim {
                                entity_index: idx,
                                from_polyline: false,
                                center,
                                radius,
                                start,
                                end,
                                start_rad: wrap_tau(s),
                                sweep_rad: sweep,
                            });
                        }
                    } else if let (Some(start), Some(end)) = (entity.start, entity.end) {
                        let s = (start.y - center.y).atan2(start.x - center.x);
                        let e = (end.y - center.y).atan2(end.x - center.x);
                        let sweep = wrap_tau(e - s);
                        if sweep > 1e-9 {
                            arcs.push(ArcPrim {
                                entity_index: idx,
                                from_polyline: false,
                                center,
                                radius,
                                start,
                                end,
                                start_rad: wrap_tau(s),
                                sweep_rad: sweep,
                            });
                        }
                    }
                }
            }
            "LWPOLYLINE" | "POLYLINE" => {
                if let Some(EntityGeometryDetailDto::Polyline {
                    vertices, closed, ..
                }) = &entity.detail
                    && vertices.len() >= 2
                {
                    let count = if *closed {
                        vertices.len()
                    } else {
                        vertices.len() - 1
                    };
                    for i in 0..count {
                        let v0 = vertices[i];
                        let v1 = vertices[(i + 1) % vertices.len()];
                        let p = Point2Dto { x: v0.x, y: v0.y };
                        let q = Point2Dto { x: v1.x, y: v1.y };
                        if v0.bulge.abs() > 1e-12 {
                            if let Some(arc) = bulge_to_arc(idx, p, q, v0.bulge, min_len) {
                                arcs.push(arc);
                            }
                        } else if let Some(seg) = make_line(idx, true, p, q, min_len) {
                            lines.push(seg);
                        }
                    }
                }
            }
            "INSERT" => {
                if let (Some(block_name), Some(point)) = (&entity.block_name, entity.center)
                    && point.is_finite()
                {
                    inserts.push(InsertPrim {
                        entity_index: idx,
                        block_name: block_name.clone(),
                        point,
                    });
                }
            }
            _ => {}
        }
    }

    (lines, arcs, circles, inserts)
}

fn intersect_lines(l1: &LinePrim, l2: &LinePrim, min_sin: f64) -> Option<Point2Dto> {
    let denom = cross(l1.dir, l2.dir);
    if denom.abs() <= min_sin {
        return None;
    }
    let diff = (l2.a.x - l1.a.x, l2.a.y - l1.a.y);
    let t = cross(diff, l2.dir) / denom;
    let pt = Point2Dto {
        x: l1.a.x + t * l1.dir.0,
        y: l1.a.y + t * l1.dir.1,
    };
    pt.is_finite().then_some(pt)
}

fn is_tangent_at_arc_end(line: &LinePrim, arc: &ArcPrim, join: Point2Dto, sin_tol: f64) -> bool {
    let rvec = (join.x - arc.center.x, join.y - arc.center.y);
    let rlen = rvec.0.hypot(rvec.1);
    if rlen <= 0.0 {
        return false;
    }
    let radial = (rvec.0 / rlen, rvec.1 / rlen);
    dot(line.dir, radial).abs() <= sin_tol
}

fn point_on_arc(arc: &ArcPrim, p: Point2Dto, tol: f64) -> bool {
    if (dist(arc.center, p) - arc.radius).abs() > tol {
        return false;
    }
    let ang = wrap_tau((p.y - arc.center.y).atan2(p.x - arc.center.x));
    wrap_tau(ang - arc.start_rad) <= arc.sweep_rad + (tol / arc.radius.max(tol))
}

fn point_on_line(line: &LinePrim, p: Point2Dto, tol: f64) -> bool {
    let v = (p.x - line.a.x, p.y - line.a.y);
    let proj = dot(v, line.dir);
    if proj < -tol || proj > line.len + tol {
        return false;
    }
    cross(v, line.dir).abs() <= tol
}

fn point_on_circle(c: &CirclePrim, p: Point2Dto, tol: f64) -> bool {
    (dist(c.center, p) - c.radius).abs() <= tol
}

// ---------------------------------------------------------------------------
// Relation detectors
// ---------------------------------------------------------------------------

fn detect_concentric(
    arcs: &[ArcPrim],
    circles: &[CirclePrim],
    tol: f64,
    out: &mut Vec<GeometricRelationDto>,
) {
    let mut items: Vec<(usize, Point2Dto)> = Vec::with_capacity(circles.len() + arcs.len());
    for c in circles {
        items.push((c.entity_index, c.center));
    }
    for a in arcs {
        if !a.from_polyline {
            items.push((a.entity_index, a.center));
        }
    }
    items.sort_by_key(|(idx, _)| *idx);

    let mut used = vec![false; items.len()];
    for i in 0..items.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let anchor = items[i].1;
        let mut group = BTreeSet::new();
        group.insert(items[i].0);
        let mut sum_x = anchor.x;
        let mut sum_y = anchor.y;
        let mut count = 1usize;

        for j in (i + 1)..items.len() {
            if !used[j] && dist(anchor, items[j].1) <= tol {
                used[j] = true;
                group.insert(items[j].0);
                sum_x += items[j].1.x;
                sum_y += items[j].1.y;
                count += 1;
            }
        }
        if group.len() >= 2 {
            out.push(GeometricRelationDto::Concentric {
                entities: group.into_iter().collect(),
                center: Point2Dto {
                    x: sum_x / count as f64,
                    y: sum_y / count as f64,
                },
            });
        }
    }
}

/// Computes the circumcenter and radius of three non-collinear 2D points by translating `b`
/// and `c` relative to `a` before squaring to preserve precision at large world coordinates.
#[must_use]
pub fn circumcircle_stable(a: Point2Dto, b: Point2Dto, c: Point2Dto) -> Option<(Point2Dto, f64)> {
    if !a.is_finite() || !b.is_finite() || !c.is_finite() {
        return None;
    }
    let bx = b.x - a.x;
    let by = b.y - a.y;
    let cx = c.x - a.x;
    let cy = c.y - a.y;
    let d = 2.0 * (bx * cy - by * cx);
    let scale = bx.hypot(by).max(cx.hypot(cy));
    if !d.is_finite() || scale <= 0.0 || d.abs() <= 1e-12 * scale * scale {
        return None;
    }
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let ux = (cy * b2 - by * c2) / d;
    let uy = (bx * c2 - cx * b2) / d;
    let center = Point2Dto {
        x: a.x + ux,
        y: a.y + uy,
    };
    let radius = ux.hypot(uy);
    (center.is_finite() && radius.is_finite() && radius > 0.0).then_some((center, radius))
}

fn detect_polar_repetitions(
    circles: &[CirclePrim],
    arcs: &[ArcPrim],
    tol: f64,
    angle_tol_rad: f64,
    out: &mut Vec<GeometricRelationDto>,
    diagnostics: &mut Vec<FeatureGraphDiagnosticDto>,
) {
    if circles.len() < 3 {
        return;
    }
    if circles.len() > MAX_PATTERN_ENTITIES {
        diagnostics.push(FeatureGraphDiagnosticDto {
            code: "POLAR_PATTERN_CAP_EXCEEDED".to_owned(),
            message: format!(
                "Skipped polar repetition scan: {} circles exceed cap {MAX_PATTERN_ENTITIES}.",
                circles.len()
            ),
        });
        return;
    }
    let mut candidate_centers: Vec<Point2Dto> = Vec::new();
    for c in circles {
        candidate_centers.push(c.center);
    }
    for a in arcs {
        if !a.from_polyline {
            candidate_centers.push(a.center);
        }
    }
    // Also propose circumcenters of first equal-radius triples (handles bolt rings with no center hole).
    let mut by_radius = group_circles_by_radius(circles, tol);
    for group in &by_radius {
        if group.len() >= 3
            && let Some((cc, _)) = circumcircle_stable(
                circles[group[0]].center,
                circles[group[1]].center,
                circles[group[2]].center,
            )
        {
            candidate_centers.push(cc);
        }
    }

    // Deduplicate candidate centers deterministically.
    let mut unique_centers: Vec<Point2Dto> = Vec::new();
    for cc in candidate_centers {
        if !unique_centers.iter().any(|u| dist(*u, cc) <= tol * 2.0) {
            unique_centers.push(cc);
        }
    }

    let mut emitted: BTreeSet<Vec<usize>> = BTreeSet::new();
    let step_tol_deg = (angle_tol_rad * 2.0).to_degrees().max(0.25);

    for group in by_radius.drain(..) {
        if group.len() < 3 {
            continue;
        }
        for &center in &unique_centers {
            let mut ring_buckets: Vec<(f64, Vec<usize>)> = Vec::new();
            for &ci in &group {
                let c = circles[ci];
                let r_pitch = dist(center, c.center);
                if r_pitch <= tol * 2.0 {
                    continue;
                }
                if let Some((_, members)) = ring_buckets
                    .iter_mut()
                    .find(|(rp, _)| (*rp - r_pitch).abs() <= tol * 2.0)
                {
                    members.push(ci);
                } else {
                    ring_buckets.push((r_pitch, vec![ci]));
                }
            }

            for (r_pitch, members) in ring_buckets {
                if members.len() < 3 {
                    continue;
                }
                let mut angled: Vec<(f64, usize)> = members
                    .iter()
                    .map(|&ci| {
                        let p = circles[ci].center;
                        let deg = (p.y - center.y).atan2(p.x - center.x).to_degrees();
                        (deg.rem_euclid(360.0), circles[ci].entity_index)
                    })
                    .collect();
                angled.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

                let gaps: Vec<f64> = (0..angled.len() - 1)
                    .map(|k| angled[k + 1].0 - angled[k].0)
                    .collect();
                let wrap_gap = (angled[0].0 + 360.0) - angled[angled.len() - 1].0;
                let step0 = gaps[0];
                if step0 <= step_tol_deg {
                    continue;
                }
                let inner_uniform = gaps.iter().all(|g| (*g - step0).abs() <= step_tol_deg);
                if !inner_uniform {
                    continue;
                }
                let full_circle = (wrap_gap - step0).abs() <= step_tol_deg;
                let mut entities: Vec<usize> = angled.iter().map(|(_, idx)| *idx).collect();
                entities.sort_unstable();
                if emitted.insert(entities.clone()) {
                    let count = entities.len();
                    let avg_step = if full_circle {
                        360.0 / count as f64
                    } else {
                        gaps.iter().sum::<f64>() / gaps.len() as f64
                    };
                    out.push(GeometricRelationDto::PolarRepetition {
                        center,
                        count,
                        step_deg: avg_step,
                        pitch_radius: r_pitch,
                        full_circle,
                        entities,
                    });
                }
            }
        }
    }
}

fn group_circles_by_radius(circles: &[CirclePrim], tol: f64) -> Vec<Vec<usize>> {
    let mut groups: Vec<(f64, Vec<usize>)> = Vec::new();
    for (idx, c) in circles.iter().enumerate() {
        if let Some((_, members)) = groups
            .iter_mut()
            .find(|(r, _)| (*r - c.radius).abs() <= tol)
        {
            members.push(idx);
        } else {
            groups.push((c.radius, vec![idx]));
        }
    }
    groups.into_iter().map(|(_, m)| m).collect()
}

fn detect_linear_arrays(
    circles: &[CirclePrim],
    inserts: &[InsertPrim],
    tol: f64,
    angle_tol_rad: f64,
    out: &mut Vec<GeometricRelationDto>,
    diagnostics: &mut Vec<FeatureGraphDiagnosticDto>,
) {
    let mut emitted: BTreeSet<Vec<usize>> = BTreeSet::new();
    if circles.len() > MAX_PATTERN_ENTITIES {
        diagnostics.push(FeatureGraphDiagnosticDto {
            code: "LINEAR_ARRAY_CAP_EXCEEDED".to_owned(),
            message: format!(
                "Skipped circle linear-array scan: {} circles exceed cap {MAX_PATTERN_ENTITIES}.",
                circles.len()
            ),
        });
    } else {
        for group in group_circles_by_radius(circles, tol) {
            if group.len() < 3 {
                continue;
            }
            let pts: Vec<(usize, Point2Dto)> = group
                .iter()
                .map(|&i| (circles[i].entity_index, circles[i].center))
                .collect();
            find_collinear_equal_spaced(&pts, tol, angle_tol_rad, &mut emitted, out);
        }
    }

    let mut by_block: BTreeMap<&str, Vec<(usize, Point2Dto)>> = BTreeMap::new();
    for ins in inserts {
        by_block
            .entry(ins.block_name.as_str())
            .or_default()
            .push((ins.entity_index, ins.point));
    }
    for (block_name, pts) in by_block {
        if pts.len() > MAX_PATTERN_ENTITIES {
            diagnostics.push(FeatureGraphDiagnosticDto {
                code: "LINEAR_ARRAY_CAP_EXCEEDED".to_owned(),
                message: format!(
                    "Skipped linear-array scan for block '{block_name}': {} inserts exceed cap {MAX_PATTERN_ENTITIES}.",
                    pts.len()
                ),
            });
            continue;
        }
        if pts.len() >= 3 {
            find_collinear_equal_spaced(&pts, tol, angle_tol_rad, &mut emitted, out);
        }
    }
}

fn find_collinear_equal_spaced(
    pts: &[(usize, Point2Dto)],
    tol: f64,
    angle_tol_rad: f64,
    emitted: &mut BTreeSet<Vec<usize>>,
    out: &mut Vec<GeometricRelationDto>,
) {
    if pts.len() < 3 {
        return;
    }
    let ang_step = angle_tol_rad.to_degrees().max(1e-3);
    let ang_bins = (180.0 / ang_step).round().max(1.0) as i64;
    let off_step = (tol * 2.0).max(1e-9);
    let mut lines_checked: BTreeSet<(i64, i64)> = BTreeSet::new();
    for i in 0..pts.len() {
        for j in (i + 1)..pts.len() {
            let len = dist(pts[i].1, pts[j].1);
            if len <= tol * 2.0 {
                continue;
            }
            let mut dir = (
                (pts[j].1.x - pts[i].1.x) / len,
                (pts[j].1.y - pts[i].1.y) / len,
            );
            if dir.0 < -1e-12 || (dir.0.abs() <= 1e-12 && dir.1 < 0.0) {
                dir = (-dir.0, -dir.1);
            }
            let anchor = pts[i].1;
            let mut ang_key =
                (wrap_pi_deg(dir.1.atan2(dir.0).to_degrees()) / ang_step).round() as i64;
            let mut off = cross((anchor.x, anchor.y), dir);
            if ang_key >= ang_bins {
                ang_key = 0;
                off = -off;
            }
            let off_key = (off / off_step).round() as i64;
            if !lines_checked.insert((ang_key, off_key)) {
                continue;
            }

            let mut on_line: Vec<(f64, usize)> = pts
                .iter()
                .filter_map(|&(eidx, p)| {
                    let v = (p.x - anchor.x, p.y - anchor.y);
                    (cross(v, dir).abs() <= tol * 2.0).then_some((dot(v, dir), eidx))
                })
                .collect();
            if on_line.len() < 3 {
                continue;
            }
            on_line.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let step0 = on_line[1].0 - on_line[0].0;
            if step0 <= tol * 2.0 {
                continue;
            }
            let uniform = on_line
                .windows(2)
                .all(|w| ((w[1].0 - w[0].0) - step0).abs() <= tol * 2.0);
            if !uniform {
                continue;
            }
            let mut key: Vec<usize> = on_line.iter().map(|(_, idx)| *idx).collect();
            key.sort_unstable();
            if emitted.insert(key) {
                let entities: Vec<usize> = on_line.iter().map(|(_, idx)| *idx).collect();
                let direction_deg = wrap_pi_deg(dir.1.atan2(dir.0).to_degrees());
                let avg_step =
                    (on_line[on_line.len() - 1].0 - on_line[0].0) / (on_line.len() - 1) as f64;
                out.push(GeometricRelationDto::LinearArrayGroup {
                    direction_deg,
                    step_distance: avg_step,
                    count: entities.len(),
                    entities,
                });
            }
        }
    }
}

fn detect_endpoint_coincidences(
    lines: &[LinePrim],
    arcs: &[ArcPrim],
    tol: f64,
    out: &mut Vec<GeometricRelationDto>,
) {
    let mut endpoints: Vec<(usize, Point2Dto)> = Vec::with_capacity((lines.len() + arcs.len()) * 2);
    for l in lines {
        endpoints.push((l.entity_index, l.a));
        endpoints.push((l.entity_index, l.b));
    }
    for a in arcs {
        endpoints.push((a.entity_index, a.start));
        endpoints.push((a.entity_index, a.end));
    }

    let mut seen: BTreeSet<(usize, usize, i64, i64)> = BTreeSet::new();
    let quant = (tol * 2.0).max(1e-9);
    for i in 0..endpoints.len() {
        for j in (i + 1)..endpoints.len() {
            let (ea, pa) = endpoints[i];
            let (eb, pb) = endpoints[j];
            if ea == eb {
                continue;
            }
            if dist(pa, pb) <= tol {
                let (lo, hi) = if ea < eb { (ea, eb) } else { (eb, ea) };
                let mid = Point2Dto {
                    x: 0.5 * (pa.x + pb.x),
                    y: 0.5 * (pa.y + pb.y),
                };
                let qx = (mid.x / quant).round() as i64;
                let qy = (mid.y / quant).round() as i64;
                if seen.insert((lo, hi, qx, qy)) {
                    out.push(GeometricRelationDto::EndpointCoincident {
                        a: lo,
                        b: hi,
                        point: mid,
                    });
                }
            }
        }
    }
}

fn detect_fillets(
    lines: &[LinePrim],
    arcs: &[ArcPrim],
    tol: f64,
    angle_tol_rad: f64,
    out: &mut Vec<GeometricRelationDto>,
) {
    let sin_tol = angle_tol_rad.sin().max(1e-5);
    let min_corner_sin = 5.0_f64.to_radians().sin();
    let min_sweep = 5.0_f64.to_radians();
    let max_sweep = 179.0_f64.to_radians();

    for arc in arcs {
        if arc.sweep_rad < min_sweep || arc.sweep_rad > max_sweep {
            continue;
        }
        let mut start_parents = Vec::new();
        let mut end_parents = Vec::new();
        for (li, line) in lines.iter().enumerate() {
            if (dist(line.a, arc.start) <= tol || dist(line.b, arc.start) <= tol)
                && is_tangent_at_arc_end(line, arc, arc.start, sin_tol)
            {
                start_parents.push(li);
            }
            if (dist(line.a, arc.end) <= tol || dist(line.b, arc.end) <= tol)
                && is_tangent_at_arc_end(line, arc, arc.end, sin_tol)
            {
                end_parents.push(li);
            }
        }
        for &li1 in &start_parents {
            for &li2 in &end_parents {
                if li1 == li2 {
                    continue;
                }
                let l1 = &lines[li1];
                let l2 = &lines[li2];
                let Some(corner) = intersect_lines(l1, l2, min_corner_sin) else {
                    continue;
                };
                if dist(corner, arc.start) > arc.radius * 20.0
                    || dist(corner, arc.end) > arc.radius * 20.0
                {
                    continue;
                }
                let (pa, pb) = if l1.entity_index <= l2.entity_index {
                    (l1.entity_index, l2.entity_index)
                } else {
                    (l2.entity_index, l1.entity_index)
                };
                let same_entity_polyline = arc.from_polyline
                    && l1.from_polyline
                    && l2.from_polyline
                    && pa == arc.entity_index
                    && pb == arc.entity_index;
                out.push(GeometricRelationDto::TangentFilletCandidate {
                    arc_entity: arc.entity_index,
                    parent_a: pa,
                    parent_b: pb,
                    radius: arc.radius,
                    virtual_corner: corner,
                    same_entity_polyline,
                });
            }
        }
    }
}

fn line_other_end(line: &LinePrim, touching: Point2Dto, tol: f64) -> Point2Dto {
    if dist(line.a, touching) <= tol {
        line.b
    } else {
        line.a
    }
}

fn detect_chamfers(
    lines: &[LinePrim],
    tol: f64,
    _angle_tol_rad: f64,
    out: &mut Vec<GeometricRelationDto>,
) {
    let min_corner_sin = 5.0_f64.to_radians().sin();
    for (bi, bevel) in lines.iter().enumerate() {
        let mut a_parents = Vec::new();
        let mut b_parents = Vec::new();
        for (li, line) in lines.iter().enumerate() {
            if li == bi || line.len <= bevel.len * 0.5 {
                continue;
            }
            if cross(line.dir, bevel.dir).abs() <= min_corner_sin {
                continue;
            }
            if dist(line.a, bevel.a) <= tol || dist(line.b, bevel.a) <= tol {
                a_parents.push(li);
            }
            if dist(line.a, bevel.b) <= tol || dist(line.b, bevel.b) <= tol {
                b_parents.push(li);
            }
        }
        for &li1 in &a_parents {
            for &li2 in &b_parents {
                if li1 == li2 {
                    continue;
                }
                let l1 = &lines[li1];
                let l2 = &lines[li2];
                let Some(corner) = intersect_lines(l1, l2, min_corner_sin) else {
                    continue;
                };
                // Confirm the bevel cuts off the corner outward from both parent segments.
                let o1 = line_other_end(l1, bevel.a, tol);
                let o2 = line_other_end(l2, bevel.b, tol);
                let d1_out = dot(
                    (bevel.a.x - o1.x, bevel.a.y - o1.y),
                    (corner.x - bevel.a.x, corner.y - bevel.a.y),
                );
                let d2_out = dot(
                    (bevel.b.x - o2.x, bevel.b.y - o2.y),
                    (corner.x - bevel.b.x, corner.y - bevel.b.y),
                );
                if d1_out <= 0.0 || d2_out <= 0.0 {
                    continue;
                }
                let dist_a = dist(bevel.a, corner);
                let dist_b = dist(bevel.b, corner);
                let max_parent = l1.len.max(l2.len);
                if dist_a <= tol
                    || dist_b <= tol
                    || dist_a > max_parent * 2.0
                    || dist_b > max_parent * 2.0
                {
                    continue;
                }
                // Classic chamfer setback is modest relative to parent sides (avoid calling normal trapezoids chamfers).
                if dist_a > l1.len * 1.5 || dist_b > l2.len * 1.5 {
                    continue;
                }
                let (pa, pb) = if l1.entity_index <= l2.entity_index {
                    (l1.entity_index, l2.entity_index)
                } else {
                    (l2.entity_index, l1.entity_index)
                };
                let same_entity_polyline = bevel.from_polyline
                    && l1.from_polyline
                    && l2.from_polyline
                    && pa == bevel.entity_index
                    && pb == bevel.entity_index;
                out.push(GeometricRelationDto::ChamferCandidate {
                    bevel_entity: bevel.entity_index,
                    parent_a: pa,
                    parent_b: pb,
                    dist_a,
                    dist_b,
                    virtual_corner: corner,
                    same_entity_polyline,
                });
            }
        }
    }
}

fn detect_collinear_trim_splits(
    lines: &[LinePrim],
    arcs: &[ArcPrim],
    circles: &[CirclePrim],
    tol: f64,
    angle_tol_rad: f64,
    out: &mut Vec<GeometricRelationDto>,
) {
    let sin_tol = angle_tol_rad.sin().max(1e-5);
    for i in 0..lines.len() {
        for j in (i + 1)..lines.len() {
            let l1 = &lines[i];
            let l2 = &lines[j];
            if l1.entity_index == l2.entity_index {
                continue;
            }
            if cross(l1.dir, l2.dir).abs() > sin_tol {
                continue;
            }
            let perp = cross((l2.a.x - l1.a.x, l2.a.y - l1.a.y), l1.dir).abs();
            if perp > tol {
                continue;
            }
            // Project both segments onto l1's frame.
            let p2a = dot((l2.a.x - l1.a.x, l2.a.y - l1.a.y), l1.dir);
            let p2b = dot((l2.b.x - l1.a.x, l2.b.y - l1.a.y), l1.dir);
            let (l2_lo, l2_hi, pt2_lo, pt2_hi) = if p2a <= p2b {
                (p2a, p2b, l2.a, l2.b)
            } else {
                (p2b, p2a, l2.b, l2.a)
            };
            let (gap_distance, g1, g2) = if l2_lo > l1.len + tol {
                (l2_lo - l1.len, l1.b, pt2_lo)
            } else if l2_hi < -tol {
                (-l2_hi, pt2_hi, l1.a)
            } else {
                continue;
            };

            let mut cutters = BTreeSet::new();
            for (k, other) in lines.iter().enumerate() {
                if k == i || k == j {
                    continue;
                }
                if cross(other.dir, l1.dir).abs() > sin_tol
                    && (point_on_line(other, g1, tol) || point_on_line(other, g2, tol))
                {
                    cutters.insert(other.entity_index);
                }
            }
            for arc in arcs {
                if point_on_arc(arc, g1, tol) || point_on_arc(arc, g2, tol) {
                    cutters.insert(arc.entity_index);
                }
            }
            for circle in circles {
                if point_on_circle(circle, g1, tol) || point_on_circle(circle, g2, tol) {
                    cutters.insert(circle.entity_index);
                }
            }
            if !cutters.is_empty() {
                let (ea, eb) = if l1.entity_index <= l2.entity_index {
                    (l1.entity_index, l2.entity_index)
                } else {
                    (l2.entity_index, l1.entity_index)
                };
                out.push(GeometricRelationDto::CollinearTrimSplit {
                    segment_a: ea,
                    segment_b: eb,
                    gap_distance,
                    cutting_candidates: cutters.into_iter().collect(),
                });
            }
        }
    }
}

fn detect_parallel_offsets(
    lines: &[LinePrim],
    tol: f64,
    angle_tol_rad: f64,
    out: &mut Vec<GeometricRelationDto>,
) {
    let sin_tol = angle_tol_rad.sin().max(1e-5);
    let mut emitted: BTreeSet<(usize, usize)> = BTreeSet::new();
    for i in 0..lines.len() {
        for j in (i + 1)..lines.len() {
            let l1 = &lines[i];
            let l2 = &lines[j];
            if l1.entity_index == l2.entity_index {
                continue;
            }
            if cross(l1.dir, l2.dir).abs() > sin_tol {
                continue;
            }
            let perp = cross((l2.a.x - l1.a.x, l2.a.y - l1.a.y), l1.dir).abs();
            if perp <= tol {
                continue;
            }
            let p2a = dot((l2.a.x - l1.a.x, l2.a.y - l1.a.y), l1.dir);
            let p2b = dot((l2.b.x - l1.a.x, l2.b.y - l1.a.y), l1.dir);
            let overlap = l1.len.min(p2a.max(p2b)) - 0.0_f64.max(p2a.min(p2b));
            if overlap <= tol {
                continue;
            }
            let overlap_ratio = (overlap / l1.len.min(l2.len)).clamp(0.0, 1.0);
            if overlap_ratio < 0.25 {
                continue;
            }
            let (ea, eb) = if l1.entity_index <= l2.entity_index {
                (l1.entity_index, l2.entity_index)
            } else {
                (l2.entity_index, l1.entity_index)
            };
            if emitted.insert((ea, eb)) {
                out.push(GeometricRelationDto::ParallelOffset {
                    a: ea,
                    b: eb,
                    distance: perp,
                    overlap_ratio,
                });
            }
        }
    }
}

fn detect_rotated_frame_clusters(
    lines: &[LinePrim],
    _tol: f64,
    angle_tol_deg: f64,
    out: &mut Vec<GeometricRelationDto>,
) {
    let cardinal_margin = angle_tol_deg.max(0.5);
    let total_len: f64 = lines.iter().map(|l| l.len).sum();
    if total_len <= 0.0 {
        return;
    }

    // Group segments by orientation modulo 90 degrees in (0, 90).
    let mut bins: Vec<(f64, BTreeSet<usize>, f64)> = Vec::new();
    for line in lines {
        let mut theta = line.dir.1.atan2(line.dir.0).to_degrees().rem_euclid(90.0);
        if theta <= cardinal_margin || theta >= 90.0 - cardinal_margin {
            continue;
        }
        if let Some((_, members, len_sum)) = bins
            .iter_mut()
            .find(|(b_deg, _, _)| (*b_deg - theta).abs() <= cardinal_margin)
        {
            members.insert(line.entity_index);
            *len_sum += line.len;
        } else {
            if theta >= 90.0 {
                theta -= 90.0;
            }
            let mut set = BTreeSet::new();
            set.insert(line.entity_index);
            bins.push((theta, set, line.len));
        }
    }

    bins.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (angle_deg, members, len_sum) in bins {
        if members.len() < 2 && len_sum < 0.1 * total_len {
            continue;
        }
        let rad = angle_deg.to_radians();
        let (sin_t, cos_t) = rad.sin_cos();
        let mut min_u = f64::INFINITY;
        let mut min_v = f64::INFINITY;
        for line in lines {
            if members.contains(&line.entity_index) {
                for p in [line.a, line.b] {
                    let u = p.x * cos_t + p.y * sin_t;
                    let v = -p.x * sin_t + p.y * cos_t;
                    min_u = min_u.min(u);
                    min_v = min_v.min(v);
                }
            }
        }
        let origin = Point2Dto {
            x: min_u * cos_t - min_v * sin_t,
            y: min_u * sin_t + min_v * cos_t,
        };
        if origin.is_finite() {
            out.push(GeometricRelationDto::RotatedFrameCluster {
                origin,
                angle_deg,
                members: members.into_iter().collect(),
            });
        }
    }
}

fn reflect_point(p: Point2Dto, origin: Point2Dto, axis_dir: (f64, f64)) -> Point2Dto {
    let v = (p.x - origin.x, p.y - origin.y);
    let proj = dot(v, axis_dir);
    let foot_x = origin.x + proj * axis_dir.0;
    let foot_y = origin.y + proj * axis_dir.1;
    Point2Dto {
        x: 2.0 * foot_x - p.x,
        y: 2.0 * foot_y - p.y,
    }
}

fn entities_match_reflected(
    a: &EntitySummaryDto,
    b: &EntitySummaryDto,
    origin: Point2Dto,
    axis_dir: (f64, f64),
    tol: f64,
) -> bool {
    if a.entity_type != b.entity_type {
        return false;
    }
    match a.entity_type.as_str() {
        "LINE" => match (a.start, a.end, b.start, b.end) {
            (Some(sa), Some(ea), Some(sb), Some(eb)) => {
                let rsa = reflect_point(sa, origin, axis_dir);
                let rea = reflect_point(ea, origin, axis_dir);
                (dist(rsa, sb) <= tol && dist(rea, eb) <= tol)
                    || (dist(rsa, eb) <= tol && dist(rea, sb) <= tol)
            }
            _ => false,
        },
        "CIRCLE" => match (a.center, a.radius, b.center, b.radius) {
            (Some(ca), Some(ra), Some(cb), Some(rb)) => {
                let rca = reflect_point(ca, origin, axis_dir);
                dist(rca, cb) <= tol && (ra - rb).abs() <= tol
            }
            _ => false,
        },
        "ARC" => match (
            a.center, a.radius, a.start, a.end, b.center, b.radius, b.start, b.end,
        ) {
            (Some(ca), Some(ra), Some(sa), Some(ea), Some(cb), Some(rb), Some(sb), Some(eb)) => {
                let rca = reflect_point(ca, origin, axis_dir);
                let rsa = reflect_point(sa, origin, axis_dir);
                let rea = reflect_point(ea, origin, axis_dir);
                dist(rca, cb) <= tol
                    && (ra - rb).abs() <= tol
                    && ((dist(rsa, sb) <= tol && dist(rea, eb) <= tol)
                        || (dist(rsa, eb) <= tol && dist(rea, sb) <= tol))
            }
            _ => false,
        },
        "LWPOLYLINE" | "POLYLINE" => match (&a.detail, &b.detail) {
            (
                Some(EntityGeometryDetailDto::Polyline {
                    vertices: va,
                    closed: ca,
                    ..
                }),
                Some(EntityGeometryDetailDto::Polyline {
                    vertices: vb,
                    closed: cb,
                    ..
                }),
            ) if ca == cb && va.len() == vb.len() && !va.is_empty() => {
                let n = va.len();
                let rpts: Vec<Point2Dto> = va
                    .iter()
                    .map(|v| reflect_point(Point2Dto { x: v.x, y: v.y }, origin, axis_dir))
                    .collect();
                // Check forward or reversed cyclic match under reflection (bulge negates under reflection).
                let bulge_tol = 1e-4;
                let check_dir = |shift: usize, reversed: bool| {
                    let pts_ok = (0..n).all(|k| {
                        let bi = if reversed {
                            (shift + n - k) % n
                        } else {
                            (shift + k) % n
                        };
                        let rp = rpts[k];
                        let bp = Point2Dto {
                            x: vb[bi].x,
                            y: vb[bi].y,
                        };
                        dist(rp, bp) <= tol
                    });
                    if !pts_ok {
                        return false;
                    }
                    let seg_count = if *ca { n } else { n - 1 };
                    (0..seg_count).all(|k| {
                        if reversed {
                            let bi = (shift + n - k - 1) % n;
                            (va[k].bulge - vb[bi].bulge).abs() <= bulge_tol
                        } else {
                            let bi = (shift + k) % n;
                            (va[k].bulge + vb[bi].bulge).abs() <= bulge_tol
                        }
                    })
                };
                if *ca {
                    (0..n).any(|s| check_dir(s, false) || check_dir(s, true))
                } else {
                    check_dir(0, false) || check_dir(n - 1, true)
                }
            }
            _ => false,
        },
        _ => false,
    }
}

fn detect_bilateral_symmetry(
    entities: &[EntitySummaryDto],
    lines: &[LinePrim],
    circles: &[CirclePrim],
    arcs: &[ArcPrim],
    tol: f64,
    angle_tol_rad: f64,
    out: &mut Vec<GeometricRelationDto>,
) {
    let drawable: Vec<usize> = entities
        .iter()
        .enumerate()
        .filter(|(_, e)| is_drawable_geometry(e))
        .map(|(i, _)| i)
        .collect();
    if drawable.len() < 2 {
        return;
    }

    let mut axes: Vec<(Point2Dto, f64)> = Vec::new();
    // 1. Perpendicular bisectors of equal-radius circles (capped to match line_cap).
    let mut circle_pairs = 0usize;
    'circle_axes: for group in group_circles_by_radius(circles, tol) {
        let circle_cap = group.len().min(MAX_SYMMETRY_LINE_CAP);
        for i in 0..circle_cap {
            for j in (i + 1)..circle_cap {
                if circle_pairs >= MAX_SYMMETRY_CIRCLE_PAIRS {
                    break 'circle_axes;
                }
                circle_pairs += 1;
                let p = circles[group[i]].center;
                let q = circles[group[j]].center;
                let d = dist(p, q);
                if d > tol * 2.0 {
                    let mid = Point2Dto {
                        x: 0.5 * (p.x + q.x),
                        y: 0.5 * (p.y + q.y),
                    };
                    let normal_ang = (q.y - p.y).atan2(q.x - p.x) + FRAC_PI_2;
                    axes.push((mid, normal_ang.rem_euclid(PI)));
                }
            }
        }
    }
    // 2. Perpendicular bisectors of matching-length lines (caps at 40 lines for speed).
    let line_cap = lines.len().min(MAX_SYMMETRY_LINE_CAP);
    for i in 0..line_cap {
        for j in (i + 1)..line_cap {
            if (lines[i].len - lines[j].len).abs() <= tol * 2.0 {
                let mi = Point2Dto {
                    x: 0.5 * (lines[i].a.x + lines[i].b.x),
                    y: 0.5 * (lines[i].a.y + lines[i].b.y),
                };
                let mj = Point2Dto {
                    x: 0.5 * (lines[j].a.x + lines[j].b.x),
                    y: 0.5 * (lines[j].a.y + lines[j].b.y),
                };
                if dist(mi, mj) > tol * 2.0 {
                    let mid = Point2Dto {
                        x: 0.5 * (mi.x + mj.x),
                        y: 0.5 * (mi.y + mj.y),
                    };
                    let ang = ((mj.y - mi.y).atan2(mj.x - mi.x) + FRAC_PI_2).rem_euclid(PI);
                    axes.push((mid, ang));
                }
            }
        }
    }
    // 3. Centroid axes at cardinal + dominant line orientations.
    let mut cx = 0.0;
    let mut cy = 0.0;
    let mut n = 0usize;
    for &idx in &drawable {
        let e = &entities[idx];
        let pt = e.center.or(e.bbox_2d.map(|bb| Point2Dto {
            x: 0.5 * (bb.min_x + bb.max_x),
            y: 0.5 * (bb.min_y + bb.max_y),
        }));
        if let Some(p) = pt {
            cx += p.x;
            cy += p.y;
            n += 1;
        }
    }
    if n > 0 {
        let centroid = Point2Dto {
            x: cx / n as f64,
            y: cy / n as f64,
        };
        axes.push((centroid, 0.0));
        axes.push((centroid, FRAC_PI_2));
        for a in arcs {
            if !a.from_polyline {
                let ang = (a.start_rad + 0.5 * a.sweep_rad).rem_euclid(PI);
                axes.push((centroid, ang));
            }
        }
    }

    // Canonical deduplication of candidate axes via quantized BTreeSet keys.
    let ang_tol = angle_tol_rad.max(0.002);
    let ang_bins = (PI / ang_tol).round().max(1.0) as i64;
    let off_step = (tol * 4.0).max(1e-9);
    let mut seen_axes: BTreeSet<(i64, i64)> = BTreeSet::new();
    let mut unique_axes: Vec<(Point2Dto, f64)> = Vec::new();
    for (orig, ang) in axes {
        let norm_ang = if ang >= PI - 1e-6 { 0.0 } else { ang };
        let dir = (norm_ang.cos(), norm_ang.sin());
        let mut ang_key = (norm_ang / ang_tol).round() as i64;
        let mut off = cross((orig.x, orig.y), dir);
        if ang_key >= ang_bins {
            ang_key = 0;
            off = -off;
        }
        let off_key = (off / off_step).round() as i64;
        if seen_axes.insert((ang_key, off_key)) {
            unique_axes.push((orig, norm_ang));
        }
    }

    let mut seen_pair_sets: BTreeSet<Vec<(usize, usize)>> = BTreeSet::new();
    let mut found: Vec<GeometricRelationDto> = Vec::new();
    for (origin, axis_rad) in unique_axes {
        let axis_dir = (axis_rad.cos(), axis_rad.sin());
        let mut matched = vec![false; drawable.len()];
        let mut pairs = Vec::new();
        let mut self_sym = 0usize;

        for p_i in 0..drawable.len() {
            if matched[p_i] {
                continue;
            }
            let ei = drawable[p_i];
            if entities_match_reflected(&entities[ei], &entities[ei], origin, axis_dir, tol) {
                matched[p_i] = true;
                self_sym += 1;
                continue;
            }
            for p_j in (p_i + 1)..drawable.len() {
                if matched[p_j] {
                    continue;
                }
                let ej = drawable[p_j];
                if entities_match_reflected(&entities[ei], &entities[ej], origin, axis_dir, tol) {
                    matched[p_i] = true;
                    matched[p_j] = true;
                    pairs.push(if ei < ej { (ei, ej) } else { (ej, ei) });
                    break;
                }
            }
        }
        pairs.sort_unstable();
        if pairs.is_empty() {
            continue;
        }
        let coverage = (pairs.len() * 2 + self_sym) as f64 / drawable.len() as f64;
        if ((pairs.len() >= 2 && coverage >= 0.5) || coverage >= 0.99)
            && seen_pair_sets.insert(pairs.clone())
        {
            found.push(GeometricRelationDto::BilateralSymmetry {
                axis_origin: origin,
                axis_angle_deg: wrap_pi_deg(axis_rad.to_degrees()),
                pairs,
                self_symmetric_count: self_sym,
            });
        }
    }

    found.sort_by(|a, b| match (a, b) {
        (
            GeometricRelationDto::BilateralSymmetry {
                pairs: pa,
                axis_angle_deg: aa,
                ..
            },
            GeometricRelationDto::BilateralSymmetry {
                pairs: pb,
                axis_angle_deg: ab,
                ..
            },
        ) => pb.len().cmp(&pa.len()).then(aa.total_cmp(ab)),
        _ => std::cmp::Ordering::Equal,
    });
    out.extend(found);
}
