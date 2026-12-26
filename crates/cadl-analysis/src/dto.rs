//! Versioned public JSON contract DTOs for `cadl-analysis`.
//!
//! These types are intentionally backend-agnostic so any DXF reader backend (such as CivKit)
//! can populate [`GeometrySceneDto`] without leaking reader internals into downstream crates.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::AnalysisError;

/// Stable schema identifier for serialized geometry scenes.
pub const GEOMETRY_SCENE_SCHEMA_ID: &str = "cadl.analysis.geometry_scene";
/// Semantic version of [`GeometrySceneDto`] (backward-compatible with `1.0.0` JSON).
pub const GEOMETRY_SCENE_SCHEMA_VERSION: &str = "1.1.0";

/// Provenance tag distinguishing directly stored DXF fields from derived values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueOrigin {
    /// Stored directly in the DXF file.
    DxfStored,
    /// Computed deterministically from stored DXF geometry.
    DerivedFromDxf,
    /// Unavailable because required DXF fields were absent or non-finite.
    Unavailable,
}

/// Severity level for geometry analysis diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisDiagnosticSeverity {
    /// Informational observation.
    Info,
    /// Limitation, unit conflict, or malformed DXF detail requiring caution.
    Warning,
}

/// Non-fatal diagnostic emitted during DXF analysis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisDiagnosticDto {
    /// Severity level.
    pub severity: AnalysisDiagnosticSeverity,
    /// Stable diagnostic code.
    pub code: String,
    /// Human-readable diagnostic message.
    pub message: String,
}

/// Source provenance copied from `cadl-ingest` metadata (omits raw bytes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDxfDto {
    /// Original source path or label.
    pub source_path: String,
    /// Base file name.
    pub file_name: String,
    /// Original byte length.
    pub byte_len: u64,
    /// Lowercase hex SHA-256 digest of the exact original bytes.
    pub sha256: String,
}

/// Explicit drawing unit status — units are never assumed when absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum UnitsStatusDto {
    /// Units explicitly declared in DXF header (`$INSUNITS`).
    Known {
        /// DXF `$INSUNITS` integer code.
        insunits_code: i32,
        /// Human-readable unit name (e.g. `"millimeters"`, `"meters"`, `"inches"`).
        unit_name: String,
    },
    /// Units were not stated in the DXF header (e.g. R12 or `$INSUNITS = 0`).
    Unknown {
        /// Explanation for why units are unknown.
        reason: String,
    },
    /// Conflicting unit indicators detected (e.g. `$INSUNITS` vs `$MEASUREMENT`).
    Conflicting {
        /// DXF `$INSUNITS` code.
        insunits_code: i32,
        /// DXF `$MEASUREMENT` code.
        measurement_code: i32,
        /// Human-readable conflict note.
        note: String,
    },
}

/// Finite 2D point in drawing units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2Dto {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
}

impl Point2Dto {
    /// Returns `true` when both coordinates are finite.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// Finite 2D axis-aligned bounding box in drawing units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BBox2Dto {
    /// Minimum X coordinate.
    pub min_x: f64,
    /// Minimum Y coordinate.
    pub min_y: f64,
    /// Maximum X coordinate.
    pub max_x: f64,
    /// Maximum Y coordinate.
    pub max_y: f64,
}

impl BBox2Dto {
    /// Returns `true` when all four bounds are finite and ordered (`min <= max`).
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.min_x.is_finite()
            && self.min_y.is_finite()
            && self.max_x.is_finite()
            && self.max_y.is_finite()
            && self.min_x <= self.max_x
            && self.min_y <= self.max_y
    }
}

/// Finite 3D point or vector in drawing units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point3Dto {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
    /// Z coordinate.
    pub z: f64,
}

impl Point3Dto {
    /// Returns `true` when all three coordinates are finite.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

/// 2D polyline vertex preserving optional bulge curvature (`tan(included_angle / 4)`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PolylineVertexDto {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
    /// Bulge factor for the segment starting at this vertex (`0.0` = straight line).
    #[serde(default)]
    pub bulge: f64,
}

impl PolylineVertexDto {
    /// Returns `true` when `x`, `y`, and `bulge` are all finite.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.bulge.is_finite()
    }
}

/// One line or circular arc edge inside a flat DXF `HATCH` boundary path (`hatch_paths`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HatchBoundaryEdgeDto {
    /// Straight segment from `start` to `end`.
    Line {
        /// Segment start point.
        start: Point2Dto,
        /// Segment end point.
        end: Point2Dto,
    },
    /// Circular arc edge matching DXF group codes.
    Arc {
        /// Arc center point.
        center: Point2Dto,
        /// Arc radius.
        radius: f64,
        /// Start angle in degrees.
        start_deg: f64,
        /// End angle in degrees.
        end_deg: f64,
        /// `true` when counter-clockwise (group 73).
        counter_clockwise: bool,
    },
}

/// Boundary geometry of one flat DXF `HATCH` path (`hatch_paths`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HatchBoundaryDto {
    /// Polyline boundary loop with optional bulge segments.
    Polyline {
        /// Ordered vertices.
        vertices: Vec<PolylineVertexDto>,
        /// Whether the loop closes back to its first vertex.
        closed: bool,
    },
    /// Edge-list boundary loop (`LINE` and `ARC` edges).
    Edges {
        /// Ordered boundary edges.
        edges: Vec<HatchBoundaryEdgeDto>,
    },
}

/// Single `HATCH` boundary path plus optional DXF associative source boundary handles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HatchPathDto {
    /// Supported boundary loop geometry.
    pub boundary: HatchBoundaryDto,
    /// Uppercase hex entity handles referenced by DXF group `330` (associative hatch links).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_handles: Vec<String>,
}

/// One 2D polyline vertex with optional arc bulge (`tan(sweep / 4)`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VertexBulgeDto {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
    /// Bulge of the segment starting at this vertex (`0.0` for straight segments).
    pub bulge: f64,
}

impl VertexBulgeDto {
    /// Returns `true` when coordinates and bulge are finite.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.bulge.is_finite()
    }
}

/// One edge inside a non-polyline `HATCH` boundary loop (`EntityGeometryDetailDto::HatchLoops`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "edge_kind", rename_all = "snake_case")]
pub enum HatchEdgeDto {
    /// Straight line segment edge.
    Line {
        /// Edge start point.
        start: Point2Dto,
        /// Edge end point.
        end: Point2Dto,
    },
    /// Circular arc edge.
    Arc {
        /// Arc center point.
        center: Point2Dto,
        /// Arc radius.
        radius: f64,
        /// Start angle in degrees.
        start_deg: f64,
        /// End angle in degrees.
        end_deg: f64,
        /// Whether the arc runs counter-clockwise.
        counter_clockwise: bool,
    },
}

impl HatchEdgeDto {
    fn validate_finite(&self) -> Result<(), AnalysisError> {
        match self {
            Self::Line { start, end } => {
                if !start.is_finite() || !end.is_finite() {
                    return Err(AnalysisError::NonFiniteGeometry {
                        detail: "non-finite HATCH line edge".to_owned(),
                    });
                }
            }
            Self::Arc {
                center,
                radius,
                start_deg,
                end_deg,
                ..
            } => {
                if !center.is_finite()
                    || !radius.is_finite()
                    || !start_deg.is_finite()
                    || !end_deg.is_finite()
                {
                    return Err(AnalysisError::NonFiniteGeometry {
                        detail: "non-finite HATCH arc edge".to_owned(),
                    });
                }
            }
        }
        Ok(())
    }
}

/// Geometry representation of one `HATCH` boundary loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "loop_kind", rename_all = "snake_case")]
pub enum HatchLoopKindDto {
    /// Polyline boundary loop (with optional bulges).
    Polyline {
        /// Vertices in order.
        vertices: Vec<VertexBulgeDto>,
        /// Whether the loop closes back to vertex 0.
        closed: bool,
    },
    /// Sequence of explicit line and circular arc edges.
    Edges {
        /// Edges in boundary order.
        edges: Vec<HatchEdgeDto>,
    },
    /// Unsupported edge type recorded without fabrication.
    NotSupported {
        /// Name of the unsupported edge type.
        edge_kind: String,
    },
}

/// One `HATCH` boundary path including optional associative source entity handles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HatchLoopDto {
    /// Raw DXF path type flags (group 92).
    pub flags: i32,
    /// Boundary loop geometry.
    pub kind: HatchLoopKindDto,
    /// Associative source boundary handles (group 330, uppercase hex), if stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_handles: Option<Vec<String>>,
}

/// Rich, additive entity-specific geometry payload introduced in `geometry_scene` `1.1.0`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "detail_kind", rename_all = "snake_case")]
pub enum EntityGeometryDetailDto {
    /// Vertex-level data for `LWPOLYLINE` and legacy 2D `POLYLINE`.
    Polyline {
        /// Ordered vertices with segment bulges.
        vertices: Vec<VertexBulgeDto>,
        /// Whether the last vertex closes back to the first vertex.
        closed: bool,
        /// OCS elevation (`z`).
        elevation: f64,
        /// DXF source (`"lwpolyline"` or `"polyline"`).
        source: String,
    },
    /// Exact angular sweep data for circular `ARC`.
    ArcAngles {
        /// Start angle in degrees (CCW from +X in OCS).
        start_deg: f64,
        /// End angle in degrees (CCW from +X in OCS).
        end_deg: f64,
        /// Whether the DXF arc runs counter-clockwise (always `true` for standard `ARC`).
        ccw: bool,
    },
    /// Stored parameters for `ELLIPSE`.
    EllipseParams {
        /// Major-axis vector relative to center.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        major_axis: Option<Point3Dto>,
        /// Minor-to-major axis ratio.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ratio: Option<f64>,
        /// Start parameter in radians.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_param: Option<f64>,
        /// End parameter in radians.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_param: Option<f64>,
    },
    /// Stored control/fit points for `SPLINE` (NURBS curve evaluation not performed).
    SplineParams {
        /// Raw DXF spline flags (group 70).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flags: Option<i32>,
        /// Spline degree (group 71).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        degree: Option<i32>,
        /// Control points in file order.
        control_points: Vec<Point3Dto>,
        /// Fit points in file order.
        fit_points: Vec<Point3Dto>,
    },
    /// Definition anchors and measurement metadata for `DIMENSION`.
    DimensionAnchors {
        /// Dimension type (low 3 bits of group 70).
        dim_type: u8,
        /// Dimension-line definition point (group 10/20/30).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        def_point: Option<Point3Dto>,
        /// Middle point of dimension text (group 11/21/31).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text_midpoint: Option<Point3Dto>,
        /// First extension definition point (group 13/23).
        first_point: Point2Dto,
        /// Second extension definition point (group 14/24).
        second_point: Point2Dto,
        /// Third definition point (group 15/25/35), if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        third_point: Option<Point3Dto>,
        /// Fourth definition point (group 16/26/36), if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fourth_point: Option<Point3Dto>,
        /// Dimension angle in degrees (group 50), if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation_deg: Option<f64>,
        /// Stored DXF measurement (group 42), if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        measurement: Option<f64>,
        /// Raw dimension text override (group 1), if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text_override: Option<String>,
        /// Dimension style name (group 3), if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dim_style: Option<String>,
    },
    /// Pattern metadata and boundary loops for `HATCH`.
    HatchLoops {
        /// Pattern name (group 2).
        pattern_name: String,
        /// Whether this hatch is a solid fill.
        solid: bool,
        /// Associativity flag (group 71), if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        associative: Option<bool>,
        /// Pattern scale (group 41), if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern_scale: Option<f64>,
        /// Pattern angle in degrees (group 52), if present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern_angle_deg: Option<f64>,
        /// Boundary loops in file order.
        loops: Vec<HatchLoopDto>,
    },
    /// Styling parameters for single-line `TEXT`.
    TextParams {
        /// Text height.
        height: f64,
        /// Rotation angle in degrees.
        rotation_deg: f64,
    },
    /// Styling parameters for multi-line `MTEXT`.
    MtextParams {
        /// Nominal text height (group 40).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f64>,
        /// Reference rectangle width (group 41).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reference_width: Option<f64>,
        /// Attachment point (group 71, 1..=9).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attachment_point: Option<i32>,
        /// Raw rotation value (group 50; preserved raw as writers vary radians vs degrees).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation_raw: Option<f64>,
    },
    /// Transform and array metadata for `INSERT` / `MINSERT`.
    InsertParams {
        /// Scale factors `(sx, sy, sz)`.
        scale: Point3Dto,
        /// Rotation angle in degrees.
        rotation_deg: f64,
        /// Array columns (1 for plain `INSERT`).
        columns: u32,
        /// Array rows (1 for plain `INSERT`).
        rows: u32,
        /// Column spacing.
        column_spacing: f64,
        /// Row spacing.
        row_spacing: f64,
    },
}

impl EntityGeometryDetailDto {
    /// Validates that every numeric field inside this detail variant is finite.
    pub fn validate_finite(&self, entity_type: &str) -> Result<(), AnalysisError> {
        let non_finite = |field: &str| AnalysisError::NonFiniteGeometry {
            detail: format!("non-finite detail.{field} on entity {entity_type}"),
        };
        match self {
            Self::Polyline {
                vertices,
                elevation,
                ..
            } => {
                if !elevation.is_finite() {
                    return Err(non_finite("elevation"));
                }
                if vertices.iter().any(|v| !v.is_finite()) {
                    return Err(non_finite("vertices"));
                }
            }
            Self::ArcAngles {
                start_deg, end_deg, ..
            } => {
                if !start_deg.is_finite() || !end_deg.is_finite() {
                    return Err(non_finite("arc_angles"));
                }
            }
            Self::EllipseParams {
                major_axis,
                ratio,
                start_param,
                end_param,
            } => {
                if major_axis.is_some_and(|p| !p.is_finite()) {
                    return Err(non_finite("major_axis"));
                }
                for (name, val) in [
                    ("ratio", *ratio),
                    ("start_param", *start_param),
                    ("end_param", *end_param),
                ] {
                    if val.is_some_and(|v| !v.is_finite()) {
                        return Err(non_finite(name));
                    }
                }
            }
            Self::SplineParams {
                control_points,
                fit_points,
                ..
            } => {
                if control_points.iter().any(|p| !p.is_finite())
                    || fit_points.iter().any(|p| !p.is_finite())
                {
                    return Err(non_finite("spline_points"));
                }
            }
            Self::DimensionAnchors {
                def_point,
                text_midpoint,
                first_point,
                second_point,
                third_point,
                fourth_point,
                rotation_deg,
                measurement,
                ..
            } => {
                if !first_point.is_finite() || !second_point.is_finite() {
                    return Err(non_finite("dimension_points"));
                }
                for (name, pt) in [
                    ("def_point", *def_point),
                    ("text_midpoint", *text_midpoint),
                    ("third_point", *third_point),
                    ("fourth_point", *fourth_point),
                ] {
                    if pt.is_some_and(|p| !p.is_finite()) {
                        return Err(non_finite(name));
                    }
                }
                for (name, val) in [
                    ("rotation_deg", *rotation_deg),
                    ("measurement", *measurement),
                ] {
                    if val.is_some_and(|v| !v.is_finite()) {
                        return Err(non_finite(name));
                    }
                }
            }
            Self::HatchLoops {
                pattern_scale,
                pattern_angle_deg,
                loops,
                ..
            } => {
                if pattern_scale.is_some_and(|v| !v.is_finite())
                    || pattern_angle_deg.is_some_and(|v| !v.is_finite())
                {
                    return Err(non_finite("hatch_pattern"));
                }
                for lp in loops {
                    match &lp.kind {
                        HatchLoopKindDto::Polyline { vertices, .. } => {
                            if vertices.iter().any(|v| !v.is_finite()) {
                                return Err(non_finite("hatch_vertices"));
                            }
                        }
                        HatchLoopKindDto::Edges { edges } => {
                            for e in edges {
                                e.validate_finite()?;
                            }
                        }
                        HatchLoopKindDto::NotSupported { .. } => {}
                    }
                }
            }
            Self::TextParams {
                height,
                rotation_deg,
            } => {
                if !height.is_finite() || !rotation_deg.is_finite() {
                    return Err(non_finite("text_params"));
                }
            }
            Self::MtextParams {
                height,
                reference_width,
                rotation_raw,
                ..
            } => {
                for (name, val) in [
                    ("height", *height),
                    ("reference_width", *reference_width),
                    ("rotation_raw", *rotation_raw),
                ] {
                    if val.is_some_and(|v| !v.is_finite()) {
                        return Err(non_finite(name));
                    }
                }
            }
            Self::InsertParams {
                scale,
                rotation_deg,
                column_spacing,
                row_spacing,
                ..
            } => {
                if !scale.is_finite()
                    || !rotation_deg.is_finite()
                    || !column_spacing.is_finite()
                    || !row_spacing.is_finite()
                {
                    return Err(non_finite("insert_params"));
                }
            }
        }
        Ok(())
    }
}

/// Layer summary preserved from the DXF `LAYER` table and entity membership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerSummaryDto {
    /// Layer name.
    pub name: String,
    /// Count of modelspace entities on this layer.
    pub entity_count: usize,
    /// Whether the layer is marked off, if known.
    pub off: Option<bool>,
    /// Whether the layer is marked frozen, if known.
    pub frozen: Option<bool>,
    /// Raw ACI color code (`62`), if stored.
    pub color_raw: Option<i32>,
    /// Default layer linetype name (`6`), if stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linetype: Option<String>,
    /// Default layer lineweight (`370`), if stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineweight: Option<i32>,
}

/// Backend-agnostic summary of one parsed DXF entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntitySummaryDto {
    /// Exact DXF entity handle (uppercase hex), or `None` if absent (never fabricated).
    pub handle: Option<String>,
    /// Canonical uppercase DXF entity type (e.g. `"LINE"`, `"CIRCLE"`, `"LWPOLYLINE"`).
    pub entity_type: String,
    /// Layer name assigned to this entity.
    pub layer: String,
    /// Provenance of numeric geometry fields on this record.
    pub origin: ValueOrigin,
    /// Optional tight 2D bounding box when finite and supported.
    pub bbox_2d: Option<BBox2Dto>,
    /// Optional center point (`CIRCLE`, `ARC`, `ELLIPSE`, `INSERT`).
    pub center: Option<Point2Dto>,
    /// Optional start point (`LINE`, open `LWPOLYLINE`, `ARC`).
    pub start: Option<Point2Dto>,
    /// Optional end point (`LINE`, open `LWPOLYLINE`, `ARC`).
    pub end: Option<Point2Dto>,
    /// Optional radius (`CIRCLE`, `ARC`).
    pub radius: Option<f64>,
    /// Optional derived length or perimeter in drawing units.
    pub length: Option<f64>,
    /// Optional derived closed area in squared drawing units.
    pub area: Option<f64>,
    /// Optional raw text payload (`TEXT`, `MTEXT`, `DIMENSION` override).
    pub text_value: Option<String>,
    /// Optional referenced block name (`INSERT`).
    pub block_name: Option<String>,
    /// Whether a polyline entity is explicitly closed (`LWPOLYLINE`/`POLYLINE`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
    /// Ordered vertices with bulge factors (`LWPOLYLINE`/`POLYLINE`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertices: Option<Vec<PolylineVertexDto>>,
    /// Hatch pattern name (`HATCH`, DXF group 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch_pattern: Option<String>,
    /// Hatch pattern scale (`HATCH`, DXF group 41).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch_scale: Option<f64>,
    /// Hatch pattern angle in degrees (`HATCH`, DXF group 52).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch_angle_deg: Option<f64>,
    /// Whether a `HATCH` entity is a solid fill (`true`) or patterned (`false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch_solid: Option<bool>,
    /// Supported boundary loops and associative handles (`HATCH`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch_paths: Option<Vec<HatchPathDto>>,
    /// Normalized dimension kind (`linear`, `aligned`, `angular`, `diameter`, `radius`, `ordinate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimension_type: Option<String>,
    /// Optional explicit entity ACI color override (group 62).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_aci: Option<i16>,
    /// Optional explicit 24-bit RGB true color override (group 420).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_color: Option<u32>,
    /// Optional explicit entity linetype override (group 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linetype: Option<String>,
    /// Optional explicit entity lineweight override (group 370).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineweight: Option<i32>,
    /// Optional non-default extrusion normal (omitted when equal to default `(0, 0, 1)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrusion: Option<Point3Dto>,
    /// Optional rich entity-specific geometry payload (`1.1.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<EntityGeometryDetailDto>,
}

impl EntitySummaryDto {
    /// Validates that every present numeric coordinate, measurement, or detail field is finite.
    pub fn validate_finite(&self) -> Result<(), AnalysisError> {
        if let Some(bbox) = self.bbox_2d
            && !bbox.is_valid()
        {
            return Err(AnalysisError::NonFiniteGeometry {
                detail: format!("invalid bbox_2d on entity {}", self.entity_type),
            });
        }
        for (label, pt) in [
            ("center", self.center),
            ("start", self.start),
            ("end", self.end),
        ] {
            if let Some(p) = pt
                && !p.is_finite()
            {
                return Err(AnalysisError::NonFiniteGeometry {
                    detail: format!("non-finite {label} on entity {}", self.entity_type),
                });
            }
        }
        for (label, val) in [
            ("radius", self.radius),
            ("length", self.length),
            ("area", self.area),
            ("hatch_scale", self.hatch_scale),
            ("hatch_angle_deg", self.hatch_angle_deg),
        ] {
            if let Some(v) = val
                && !v.is_finite()
            {
                return Err(AnalysisError::NonFiniteGeometry {
                    detail: format!("non-finite {label} on entity {}", self.entity_type),
                });
            }
        }
        if let Some(verts) = &self.vertices {
            for v in verts {
                if !v.is_finite() {
                    return Err(AnalysisError::NonFiniteGeometry {
                        detail: format!("non-finite vertex on entity {}", self.entity_type),
                    });
                }
            }
        }
        if let Some(paths) = &self.hatch_paths {
            for path in paths {
                match &path.boundary {
                    HatchBoundaryDto::Polyline { vertices, .. } => {
                        for v in vertices {
                            if !v.is_finite() {
                                return Err(AnalysisError::NonFiniteGeometry {
                                    detail: format!(
                                        "non-finite hatch vertex on entity {}",
                                        self.entity_type
                                    ),
                                });
                            }
                        }
                    }
                    HatchBoundaryDto::Edges { edges } => {
                        for edge in edges {
                            let ok = match *edge {
                                HatchBoundaryEdgeDto::Line { start, end } => {
                                    start.is_finite() && end.is_finite()
                                }
                                HatchBoundaryEdgeDto::Arc {
                                    center,
                                    radius,
                                    start_deg,
                                    end_deg,
                                    ..
                                } => {
                                    center.is_finite()
                                        && radius.is_finite()
                                        && radius >= 0.0
                                        && start_deg.is_finite()
                                        && end_deg.is_finite()
                                }
                            };
                            if !ok {
                                return Err(AnalysisError::NonFiniteGeometry {
                                    detail: format!(
                                        "non-finite hatch edge on entity {}",
                                        self.entity_type
                                    ),
                                });
                            }
                        }
                    }
                }
            }
        }
        if let Some(ext) = self.extrusion
            && !ext.is_finite()
        {
            return Err(AnalysisError::NonFiniteGeometry {
                detail: format!("non-finite extrusion on entity {}", self.entity_type),
            });
        }
        if let Some(detail) = &self.detail {
            detail.validate_finite(&self.entity_type)?;
        }
        Ok(())
    }
}

/// Summary of a block definition and its insert usage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockSummaryDto {
    /// Block definition name.
    pub name: String,
    /// Entity count inside the block definition.
    pub entity_count: usize,
    /// Number of `INSERT` references to this block.
    pub insert_count: usize,
}

/// Versioned, backend-agnostic geometric summary of a parsed ASCII `.DXF` drawing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometrySceneDto {
    /// Contract schema identifier (`cadl.analysis.geometry_scene`).
    pub schema: String,
    /// Contract schema version (`1.1.0`; backward-compatible with `1.0.0` JSON).
    pub schema_version: String,
    /// Identifier of the backend that produced this scene (e.g. `"civkit"`, `"synthetic"`).
    pub backend: String,
    /// Source DXF provenance when analyzed from an ingested file.
    pub source: Option<SourceDxfDto>,
    /// Optional DXF `$ACADVER` header version (e.g. `"AC1032"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acadver: Option<String>,
    /// Optional DXF `$DIMLFAC` linear dimension scale factor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimlfac: Option<f64>,
    /// Explicit unit status (never assumed).
    pub units: UnitsStatusDto,
    /// Deterministic list of layers.
    pub layers: Vec<LayerSummaryDto>,
    /// Deterministic list of parsed entity summaries.
    pub entities: Vec<EntitySummaryDto>,
    /// Deterministic list of block summaries.
    pub blocks: Vec<BlockSummaryDto>,
    /// Counts of DXF entity types encountered but not interpreted by the backend.
    pub unsupported_entities: BTreeMap<String, usize>,
    /// Non-fatal diagnostics recorded during analysis.
    pub diagnostics: Vec<AnalysisDiagnosticDto>,
}

impl GeometrySceneDto {
    /// Creates a minimal empty [`GeometrySceneDto`] with explicit unknown units.
    #[must_use]
    pub fn empty(backend: impl Into<String>, source: Option<SourceDxfDto>) -> Self {
        Self {
            schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
            schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
            backend: backend.into(),
            source,
            acadver: None,
            dimlfac: None,
            units: UnitsStatusDto::Unknown {
                reason: "Units not stated in DXF header".to_owned(),
            },
            layers: Vec::new(),
            entities: Vec::new(),
            blocks: Vec::new(),
            unsupported_entities: BTreeMap::new(),
            diagnostics: Vec::new(),
        }
    }

    /// Validates schema header and ensures all numeric geometry fields are finite.
    pub fn validate(&self) -> Result<(), AnalysisError> {
        if self.schema != GEOMETRY_SCENE_SCHEMA_ID {
            return Err(AnalysisError::SchemaMismatch {
                expected: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
                found: self.schema.clone(),
            });
        }
        if let Some(dimlfac) = self.dimlfac
            && !dimlfac.is_finite()
        {
            return Err(AnalysisError::NonFiniteGeometry {
                detail: "non-finite header dimlfac".to_owned(),
            });
        }
        for entity in &self.entities {
            entity.validate_finite()?;
        }
        Ok(())
    }

    /// Deserializes and validates a [`GeometrySceneDto`] from JSON text.
    pub fn from_json_str(json: &str) -> Result<Self, AnalysisError> {
        let scene: Self =
            serde_json::from_str(json).map_err(|err| AnalysisError::InvalidSceneJson {
                message: err.to_string(),
            })?;
        scene.validate()?;
        Ok(scene)
    }

    /// Serializes this scene into pretty-printed deterministic JSON.
    pub fn to_json_pretty(&self) -> Result<String, AnalysisError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|err| AnalysisError::InvalidSceneJson {
            message: err.to_string(),
        })
    }
}
