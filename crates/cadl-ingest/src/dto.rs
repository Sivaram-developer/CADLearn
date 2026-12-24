//! Versioned public JSON contract DTOs for `cadl-ingest`.
//!
//! Internal in-memory wrappers holding raw byte buffers are intentionally kept separate from these
//! serialisable contract types.

use serde::{Deserialize, Serialize};

use crate::encoding::{DetectedEncoding, LineEndingStyle};
use crate::{DiagnosticSeverity, FileKind, SessionCompleteness};

/// Stable schema identifier for serialized session ingestion manifests.
pub const INGEST_SCHEMA_ID: &str = "cadl.ingest.session";
/// Semantic version of [`SessionManifestDto`].
pub const INGEST_SCHEMA_VERSION: &str = "1.0.0";

/// Stable schema identifier for serialized ingestion error envelopes.
pub const ERROR_SCHEMA_ID: &str = "cadl.ingest.error";
/// Semantic version of [`ErrorEnvelopeDto`].
pub const ERROR_SCHEMA_VERSION: &str = "1.0.0";

/// Versioned JSON manifest describing an ingested drawing session and its source provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionManifestDto {
    /// Contract schema identifier (`cadl.ingest.session`).
    pub schema: String,
    /// Contract schema version (`1.0.0`).
    pub schema_version: String,
    /// Logical identifier associating the ingested files.
    pub session_id: String,
    /// Completeness status of the LOG + DXF pair.
    pub completeness: SessionCompleteness,
    /// Command-log metadata when present (raw bytes omitted from manifest).
    pub command_log: Option<FileMetadataDto>,
    /// DXF drawing metadata when present (raw bytes omitted from manifest).
    pub dxf_drawing: Option<FileMetadataDto>,
    /// Optional screenshot asset metadata entries.
    pub screenshots: Vec<FileMetadataDto>,
    /// Optional auxiliary metadata asset entries.
    pub metadata_files: Vec<FileMetadataDto>,
    /// Non-fatal diagnostics recorded during ingestion.
    pub diagnostics: Vec<DiagnosticDto>,
    /// Explicit reminder of known AutoCAD command-log limitations.
    pub log_limitations_notice: String,
}

/// Serialisable file provenance and encoding metadata (excludes raw file contents).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMetadataDto {
    /// Asset role within the drawing session.
    pub kind: FileKind,
    /// Original source path or caller-supplied label.
    pub source_path: String,
    /// Base file name extracted from `source_path`.
    pub file_name: String,
    /// Original file extension without leading dot, when present.
    pub extension: Option<String>,
    /// Exact original byte length.
    pub byte_len: u64,
    /// Lowercase hex SHA-256 digest of the exact original bytes.
    pub sha256: String,
    /// Detected encoding (or `None` for non-text binary assets such as screenshots).
    pub encoding: Option<DetectedEncoding>,
    /// Whether a byte-order mark was present in the raw bytes.
    pub has_bom: bool,
    /// Detected line-ending style (or `None` for non-text assets).
    pub line_ending: Option<LineEndingStyle>,
    /// Number of text lines counted without altering line endings (or `None` for non-text assets).
    pub line_count: Option<usize>,
}

/// Non-fatal ingestion diagnostic entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticDto {
    /// Severity level.
    pub severity: DiagnosticSeverity,
    /// Stable diagnostic code.
    pub code: String,
    /// Fixed human-readable message.
    pub message: String,
    /// Associated source path, if applicable.
    pub path: Option<String>,
}

/// Versioned JSON error envelope for failed ingestion operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorEnvelopeDto {
    /// Error schema identifier (`cadl.ingest.error`).
    pub schema: String,
    /// Error schema version (`1.0.0`).
    pub schema_version: String,
    /// Error body.
    pub error: ErrorBodyDto,
}

/// Inner payload of [`ErrorEnvelopeDto`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBodyDto {
    /// Stable machine-readable error code.
    pub code: String,
    /// Human-readable error message.
    pub message: String,
}
