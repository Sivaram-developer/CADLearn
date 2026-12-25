//! Versioned public JSON contract DTOs for `cadl-analysis`.
//!
//! These types are intentionally backend-agnostic so any DXF reader backend (such as CivKit)
//! can populate [`GeometrySceneDto`] without leaking reader internals into downstream crates.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::AnalysisError;

/// Stable schema identifier for serialized geometry scenes.
pub const GEOMETRY_SCENE_SCHEMA_ID: &str = "cadl.analysis.geometry_scene";
/// Semantic version of [`GeometrySceneDto`].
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

/// One line or circular arc edge inside a DXF `HATCH` boundary path.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HatchEdgeDto {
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

/// Boundary geometry of one DXF `HATCH` path.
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
        edges: Vec<HatchEdgeDto>,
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
}

impl EntitySummaryDto {
    /// Validates that every present numeric coordinate or measurement is finite.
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
                                HatchEdgeDto::Line { start, end } => {
                                    start.is_finite() && end.is_finite()
                                }
                                HatchEdgeDto::Arc {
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
    /// Contract schema version (`1.0.0`).
    pub schema_version: String,
    /// Identifier of the backend that produced this scene (e.g. `"civkit"`, `"synthetic"`).
    pub backend: String,
    /// Source DXF provenance when analyzed from an ingested file.
    pub source: Option<SourceDxfDto>,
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
