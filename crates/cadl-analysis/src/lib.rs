//! CADL Layer 3: Backend-agnostic DXF geometric analysis contract.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Define the versioned [`GeometrySceneDto`] contract (`cadl.analysis.geometry_scene` `1.1.0`,
//!   backward-compatible with `1.0.0` JSON).
//! - Define the [`DxfAnalyzer`] trait boundary so any DXF reader backend (such as CivKit)
//!   can plug in cleanly without changing `cadl-ingest`, `cadl-log-parser`, `cadl-reconstruct`,
//!   or `cadl-docgen`.
//! - Provide [`CivKitDxfAnalyzer`] backed by the vendored Apache-2.0 CivKit DXF reader crates
//!   and [`NullDxfAnalyzer`] when running in `.LOG`-only mode.
//! - Provide deterministic [`FeatureGraphExtractor`] (`cadl.analysis.feature_graph` `1.0.0`)
//!   and [`DefectDetector`] (`cadl.analysis.defects` `1.0.0`), plus handle-based scene diffing.
//!
//! # Boundaries
//! - Upstream: Layer 1 (`cadl-ingest`).
//! - Downstream: Layer 4 (`cadl-reconstruct`) and Layer 6 (`cadl-docgen`).
//! - Purely deterministic; zero AutoCAD runtime, AI/LLM, MCP, or network dependencies.

mod bbox;
mod civkit;
pub mod defects;
pub mod diff;
pub mod dto;
pub mod feature_graph;

use std::fmt;

use cadl_ingest::IngestedDxf;

pub use civkit::CivKitDxfAnalyzer;
pub use defects::{
    DEFECTS_SCHEMA_ID, DEFECTS_SCHEMA_VERSION, DefectDetector, DefectDetectorOptions,
    DefectSeverity, DrawingDefectDto, DrawingDefectsDto,
};
pub use diff::{DiffEntityEntryDto, SceneDiffDto, diff_dxf_scenes};
pub use dto::{
    AnalysisDiagnosticDto, AnalysisDiagnosticSeverity, BBox2Dto, BlockSummaryDto,
    EntityGeometryDetailDto, EntitySummaryDto, GEOMETRY_SCENE_SCHEMA_ID,
    GEOMETRY_SCENE_SCHEMA_VERSION, GeometrySceneDto, HatchBoundaryDto, HatchBoundaryEdgeDto,
    HatchEdgeDto, HatchLoopDto, HatchLoopKindDto, HatchPathDto, LayerSummaryDto, Point2Dto,
    Point3Dto, PolylineVertexDto, SourceDxfDto, UnitsStatusDto, ValueOrigin, VertexBulgeDto,
};
pub use feature_graph::{
    FEATURE_GRAPH_SCHEMA_ID, FEATURE_GRAPH_SCHEMA_VERSION, FeatureGraphDiagnosticDto,
    FeatureGraphDto, FeatureGraphExtractor, FeatureGraphOptions, GeometricRelationDto,
    circumcircle_stable, compute_drawing_diag,
};

/// Errors produced while analyzing a DXF file or validating a serialized geometry scene.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalysisError {
    /// No DXF reader backend is currently configured.
    BackendNotConfigured {
        /// Explanation for the caller.
        message: String,
    },
    /// Serialized scene JSON was malformed.
    InvalidSceneJson {
        /// Parser error message.
        message: String,
    },
    /// Scene JSON declared a different schema identifier than `cadl.analysis.geometry_scene`.
    SchemaMismatch {
        /// Expected schema ID.
        expected: String,
        /// Observed schema ID.
        found: String,
    },
    /// Scene contained a non-finite (`NaN`/`Infinity`) or invalid bounding-box coordinate.
    NonFiniteGeometry {
        /// Detail identifying the offending field.
        detail: String,
    },
    /// Underlying DXF backend failed to parse the drawing.
    BackendFailure {
        /// Backend name.
        backend: String,
        /// Failure explanation.
        message: String,
    },
}

impl AnalysisError {
    /// Stable machine-readable error code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::BackendNotConfigured { .. } => "DXF_BACKEND_NOT_CONFIGURED",
            Self::InvalidSceneJson { .. } => "INVALID_SCENE_JSON",
            Self::SchemaMismatch { .. } => "SCENE_SCHEMA_MISMATCH",
            Self::NonFiniteGeometry { .. } => "NON_FINITE_GEOMETRY",
            Self::BackendFailure { .. } => "DXF_BACKEND_FAILURE",
        }
    }
}

impl fmt::Display for AnalysisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BackendNotConfigured { message } => write!(f, "{message}"),
            Self::InvalidSceneJson { message } => {
                write!(f, "invalid geometry scene JSON: {message}")
            }
            Self::SchemaMismatch { expected, found } => {
                write!(
                    f,
                    "geometry scene schema mismatch: expected '{expected}', found '{found}'"
                )
            }
            Self::NonFiniteGeometry { detail } => {
                write!(f, "non-finite or invalid geometry: {detail}")
            }
            Self::BackendFailure { backend, message } => {
                write!(f, "DXF backend '{backend}' failed: {message}")
            }
        }
    }
}

impl std::error::Error for AnalysisError {}

/// Plug-in trait implemented by DXF reader backends (e.g. CivKit).
pub trait DxfAnalyzer {
    /// Short identifier for this DXF backend.
    fn backend_name(&self) -> &'static str;

    /// Parses and summarizes an ingested ASCII `.DXF` into a validated [`GeometrySceneDto`].
    fn analyze(&self, dxf: &IngestedDxf) -> Result<GeometrySceneDto, AnalysisError>;
}

/// Default placeholder analyzer used when no DXF reader backend is attached.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullDxfAnalyzer;

impl DxfAnalyzer for NullDxfAnalyzer {
    fn backend_name(&self) -> &'static str {
        "none"
    }

    fn analyze(&self, _dxf: &IngestedDxf) -> Result<GeometrySceneDto, AnalysisError> {
        Err(AnalysisError::BackendNotConfigured {
            message: "No DXF analyzer backend is configured in this build; run in .LOG-only mode or supply a precomputed GeometryScene JSON until a DXF backend is plugged in.".to_owned(),
        })
    }
}

/// Builds a [`SourceDxfDto`] provenance summary directly from an [`IngestedDxf`].
#[must_use]
pub fn source_from_ingested(dxf: &IngestedDxf) -> SourceDxfDto {
    let m = dxf.metadata();
    SourceDxfDto {
        source_path: m.source_path.clone(),
        file_name: m.file_name.clone(),
        byte_len: m.byte_len,
        sha256: m.sha256.clone(),
    }
}
