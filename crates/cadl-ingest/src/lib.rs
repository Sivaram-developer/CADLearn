//! CADL Layer 1: Command-log and session asset ingestion.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Accept AutoCAD command logs (`.LOG` from `LOGFILEON`), ASCII `.DXF` files, and optional
//!   screenshots or metadata files.
//! - Validate file existence, type, extension, readability, size limits, and supported encoding.
//! - Preserve exact original bytes (never stripping BOMs or normalising line endings).
//! - Compute SHA-256 provenance digests and associate corresponding files with one session.
//! - Report missing, empty, malformed, binary, or unsupported inputs explicitly.
//!
//! # Non-Responsibilities
//! This layer does **not** parse AutoCAD commands, interpret drawing intent, invent missing
//! commands, reconstruct operations, modify DXF geometry, or filter command-log content.
//!
//! # Status
//! Phase 1B verified against five privacy-scrubbed genuine AutoCAD 2027 (`R26.0`, English, Windows)
//! `LOGFILEON` + ASCII `DXFOUT` (`AC1032`) captures (`s01`–`s05`). AutoCAD 2024–2026 captures remain
//! pending in `tests/fixtures/sessions/manifest.json`.

pub mod dto;
mod encoding;
mod error;
mod sha256;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use dto::{
    DiagnosticDto, ERROR_SCHEMA_ID, ERROR_SCHEMA_VERSION, ErrorBodyDto, ErrorEnvelopeDto,
    FileMetadataDto, INGEST_SCHEMA_ID, INGEST_SCHEMA_VERSION, SessionManifestDto,
};
pub use encoding::{DetectedEncoding, LineEndingStyle};
pub use error::IngestError;
pub use sha256::{
    Sha256, copy_and_sha256, is_valid_sha256, read_bytes_limited, read_to_string_limited,
    sha256_file, sha256_hex, write_atomic,
};

/// Default maximum `.LOG` input size: 64 MiB.
pub const DEFAULT_MAX_LOG_BYTES: u64 = 64 * 1024 * 1024;

/// Canonical uppercase AutoCAD navigation/housekeeping commands excluded from drafting counts.
pub const CAD_HOUSEKEEPING_COMMANDS: &[&str] = &[
    "ZOOM", "PAN", "REDRAW", "REGEN", "REGENALL", "SAVE", "QSAVE", "SAVEAS", "DXFOUT",
];

/// Normalizes an AutoCAD command token by trimming whitespace, stripping leading
/// `_`, `.`, `-`, and `'` prefixes, and converting to ASCII uppercase.
#[must_use]
pub fn normalize_cad_command(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(['_', '.', '-', '\''])
        .to_ascii_uppercase()
}

/// Returns `true` if the normalized uppercase command is pure navigation/housekeeping.
#[must_use]
pub fn is_housekeeping_command(cmd: &str) -> bool {
    CAD_HOUSEKEEPING_COMMANDS.contains(&cmd)
}
/// Default maximum `.DXF` input size: 256 MiB.
pub const DEFAULT_MAX_DXF_BYTES: u64 = 256 * 1024 * 1024;
/// Default maximum auxiliary asset (screenshot/metadata) size: 64 MiB.
pub const DEFAULT_MAX_ASSET_BYTES: u64 = 64 * 1024 * 1024;

/// Standard disclosure attached to every ingested session manifest.
pub const LOG_LIMITATIONS_NOTICE: &str = "AutoCAD LOGFILEON command logs capture command-line text history only and may omit mouse picks, graphical selection handles, GUI dialog choices, undo history, and timestamps. Log contents alone do not establish complete drawing intent.";

/// Role of an ingested asset within a drawing session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// AutoCAD command-history log (`.log`).
    CommandLog,
    /// ASCII DXF drawing (`.dxf`).
    DxfDrawing,
    /// Optional screenshot image.
    Screenshot,
    /// Optional session metadata sidecar file.
    Metadata,
}

/// Severity of a non-fatal ingestion diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    /// Informational note.
    Info,
    /// Condition requiring attention downstream or during review.
    Warning,
}

/// Non-fatal diagnostic emitted during ingestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestDiagnostic {
    /// Severity level.
    pub severity: DiagnosticSeverity,
    /// Stable diagnostic code.
    pub code: &'static str,
    /// Fixed human-readable message.
    pub message: &'static str,
    /// Associated source path, if any.
    pub path: Option<String>,
}

/// Completeness of the LOG + DXF pair associated with a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionCompleteness {
    /// Both a command log and an ASCII DXF drawing were ingested.
    CompletePair,
    /// Only a command log was supplied.
    LogOnly,
    /// Only a DXF drawing was supplied.
    DxfOnly,
    /// Neither a command log nor a DXF drawing was supplied.
    Empty,
}

/// Configurable validation limits and encoding policies for ingestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestOptions {
    /// Maximum accepted command-log size in bytes.
    pub max_log_bytes: u64,
    /// Maximum accepted DXF file size in bytes.
    pub max_dxf_bytes: u64,
    /// Maximum accepted auxiliary asset size in bytes.
    pub max_asset_bytes: u64,
    /// Allow zero-byte `.LOG` or `.DXF` files (produces a warning instead of an error).
    pub allow_empty_files: bool,
    /// Explicitly permit Windows-1252 decoding for non-UTF-8 `.LOG` files.
    /// Defaults to `false` so encodings are never guessed silently.
    pub allow_windows_1252_log: bool,
    /// When `true`, reject sessions missing either the `.LOG` or the `.DXF`.
    pub require_complete_pair: bool,
}

impl Default for IngestOptions {
    fn default() -> Self {
        Self {
            max_log_bytes: DEFAULT_MAX_LOG_BYTES,
            max_dxf_bytes: DEFAULT_MAX_DXF_BYTES,
            max_asset_bytes: DEFAULT_MAX_ASSET_BYTES,
            allow_empty_files: false,
            allow_windows_1252_log: false,
            require_complete_pair: false,
        }
    }
}

/// Provenance and format metadata captured for an ingested file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMetadata {
    /// Role of this asset.
    pub kind: FileKind,
    /// Original source path or caller-provided label.
    pub source_path: String,
    /// Base file name derived from `source_path`.
    pub file_name: String,
    /// Original file extension without leading dot, when present.
    pub extension: Option<String>,
    /// Exact original byte length.
    pub byte_len: u64,
    /// Lowercase hex SHA-256 digest of the exact original bytes.
    pub sha256: String,
    /// Detected encoding (text assets only).
    pub encoding: Option<DetectedEncoding>,
    /// Whether a BOM prefix was observed in the raw bytes.
    pub has_bom: bool,
    /// Detected line-ending style (text assets only).
    pub line_ending: Option<LineEndingStyle>,
    /// Line count without altering line endings (text assets only).
    pub line_count: Option<usize>,
}

impl FileMetadata {
    /// Projects metadata into its versioned serialisable DTO.
    #[must_use]
    pub fn to_dto(&self) -> FileMetadataDto {
        FileMetadataDto {
            kind: self.kind,
            source_path: self.source_path.clone(),
            file_name: self.file_name.clone(),
            extension: self.extension.clone(),
            byte_len: self.byte_len,
            sha256: self.sha256.clone(),
            encoding: self.encoding,
            has_bom: self.has_bom,
            line_ending: self.line_ending,
            line_count: self.line_count,
        }
    }
}

/// Ingested AutoCAD command log preserving exact original bytes and decoded text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestedLog {
    metadata: FileMetadata,
    raw_bytes: Vec<u8>,
    decoded_text: String,
    diagnostics: Vec<IngestDiagnostic>,
}

impl IngestedLog {
    /// File provenance and encoding metadata.
    #[must_use]
    pub fn metadata(&self) -> &FileMetadata {
        &self.metadata
    }

    /// Exact original bytes, unmodified (BOM and line endings retained).
    #[must_use]
    pub fn raw_bytes(&self) -> &[u8] {
        &self.raw_bytes
    }

    /// Decoded UTF-8 text view preserving original line terminators verbatim.
    #[must_use]
    pub fn decoded_text(&self) -> &str {
        &self.decoded_text
    }

    /// Non-fatal diagnostics produced while ingesting this log.
    #[must_use]
    pub fn diagnostics(&self) -> &[IngestDiagnostic] {
        &self.diagnostics
    }
}

/// Ingested ASCII DXF drawing preserving exact original bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestedDxf {
    metadata: FileMetadata,
    raw_bytes: Vec<u8>,
    diagnostics: Vec<IngestDiagnostic>,
}

impl IngestedDxf {
    /// File provenance and encoding metadata.
    #[must_use]
    pub fn metadata(&self) -> &FileMetadata {
        &self.metadata
    }

    /// Exact original bytes, unmodified (BOM, legacy code-page bytes, and line endings retained).
    #[must_use]
    pub fn raw_bytes(&self) -> &[u8] {
        &self.raw_bytes
    }

    /// Non-fatal diagnostics produced while ingesting this DXF.
    #[must_use]
    pub fn diagnostics(&self) -> &[IngestDiagnostic] {
        &self.diagnostics
    }
}

/// Ingested optional auxiliary asset (screenshot or metadata sidecar), retaining raw bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetReference {
    metadata: FileMetadata,
    raw_bytes: Vec<u8>,
}

impl AssetReference {
    /// File provenance metadata.
    #[must_use]
    pub fn metadata(&self) -> &FileMetadata {
        &self.metadata
    }

    /// Exact original bytes of the asset.
    #[must_use]
    pub fn raw_bytes(&self) -> &[u8] {
        &self.raw_bytes
    }
}

/// Request describing all files belonging to a single drawing session.
#[derive(Debug, Clone, Default)]
pub struct SessionRequest {
    /// Logical session identifier.
    pub session_id: String,
    /// Optional path to the AutoCAD `.LOG` file.
    pub log_path: Option<PathBuf>,
    /// Optional path to the ASCII `.DXF` file.
    pub dxf_path: Option<PathBuf>,
    /// Optional screenshot paths (`.png`, `.jpg`, `.jpeg`, `.bmp`, `.webp`).
    pub screenshot_paths: Vec<PathBuf>,
    /// Optional metadata sidecar paths (`.json`, `.txt`, `.md`).
    pub metadata_paths: Vec<PathBuf>,
}

/// Associated drawing session produced by Layer 1 ingestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingSession {
    session_id: String,
    command_log: Option<IngestedLog>,
    dxf_drawing: Option<IngestedDxf>,
    screenshots: Vec<AssetReference>,
    metadata_files: Vec<AssetReference>,
    completeness: SessionCompleteness,
    diagnostics: Vec<IngestDiagnostic>,
}

impl DrawingSession {
    /// Session identifier.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Ingested command log, if present.
    #[must_use]
    pub fn command_log(&self) -> Option<&IngestedLog> {
        self.command_log.as_ref()
    }

    /// Ingested ASCII DXF drawing, if present.
    #[must_use]
    pub fn dxf_drawing(&self) -> Option<&IngestedDxf> {
        self.dxf_drawing.as_ref()
    }

    /// Optional ingested screenshots.
    #[must_use]
    pub fn screenshots(&self) -> &[AssetReference] {
        &self.screenshots
    }

    /// Optional ingested metadata sidecar files.
    #[must_use]
    pub fn metadata_files(&self) -> &[AssetReference] {
        &self.metadata_files
    }

    /// Completeness status of the LOG + DXF pair.
    #[must_use]
    pub fn completeness(&self) -> SessionCompleteness {
        self.completeness
    }

    /// Combined non-fatal diagnostics for the session and all ingested assets.
    #[must_use]
    pub fn diagnostics(&self) -> &[IngestDiagnostic] {
        &self.diagnostics
    }

    /// Projects this session into the versioned JSON manifest contract DTO.
    #[must_use]
    pub fn to_manifest_dto(&self) -> SessionManifestDto {
        SessionManifestDto {
            schema: INGEST_SCHEMA_ID.to_owned(),
            schema_version: INGEST_SCHEMA_VERSION.to_owned(),
            session_id: self.session_id.clone(),
            completeness: self.completeness,
            command_log: self.command_log.as_ref().map(|l| l.metadata.to_dto()),
            dxf_drawing: self.dxf_drawing.as_ref().map(|d| d.metadata.to_dto()),
            screenshots: self
                .screenshots
                .iter()
                .map(|s| s.metadata.to_dto())
                .collect(),
            metadata_files: self
                .metadata_files
                .iter()
                .map(|m| m.metadata.to_dto())
                .collect(),
            diagnostics: self
                .diagnostics
                .iter()
                .map(|d| DiagnosticDto {
                    severity: d.severity,
                    code: d.code.to_owned(),
                    message: d.message.to_owned(),
                    path: d.path.clone(),
                })
                .collect(),
            log_limitations_notice: LOG_LIMITATIONS_NOTICE.to_owned(),
        }
    }

    /// Serialises the session manifest (metadata only, no raw bytes) as pretty JSON.
    ///
    /// # Errors
    /// Returns [`serde_json::Error`] only if serialization fails.
    pub fn to_manifest_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&self.to_manifest_dto())
    }
}

/// Ingests an AutoCAD `.LOG` file from disk while preserving its original bytes verbatim.
///
/// # Errors
/// Returns [`IngestError`] if the file is missing, unreadable, wrong extension, empty (unless
/// allowed), oversized, or encoded in an unsupported format.
pub fn ingest_log_file(
    path: impl AsRef<Path>,
    options: &IngestOptions,
) -> Result<IngestedLog, IngestError> {
    let path = path.as_ref();
    let label = path.to_string_lossy().into_owned();
    let (bytes, file_name, extension) =
        read_validated_file(path, FileKind::CommandLog, options.max_log_bytes)?;
    ingest_log_bytes_validated(&label, file_name, extension, bytes, options)
}

/// Ingests command-log bytes associated with `source_label`, preserving raw bytes verbatim.
///
/// # Errors
/// Returns [`IngestError`] on unsupported extension, emptiness (unless allowed), size overflow,
/// or unsupported/invalid encoding.
pub fn ingest_log_bytes(
    source_label: &str,
    raw_bytes: Vec<u8>,
    options: &IngestOptions,
) -> Result<IngestedLog, IngestError> {
    let (file_name, extension) = split_name_ext(source_label);
    check_extension(source_label, extension.as_deref(), FileKind::CommandLog)?;
    ingest_log_bytes_validated(source_label, file_name, extension, raw_bytes, options)
}

fn ingest_log_bytes_validated(
    source_label: &str,
    file_name: String,
    extension: Option<String>,
    raw_bytes: Vec<u8>,
    options: &IngestOptions,
) -> Result<IngestedLog, IngestError> {
    let byte_len = raw_bytes.len() as u64;
    if byte_len > options.max_log_bytes {
        return Err(IngestError::FileTooLarge {
            path: source_label.to_owned(),
            size: byte_len,
            limit: options.max_log_bytes,
        });
    }
    let mut diagnostics = Vec::new();
    if raw_bytes.is_empty() {
        if !options.allow_empty_files {
            return Err(IngestError::EmptyFile {
                path: source_label.to_owned(),
                kind: FileKind::CommandLog,
            });
        }
        diagnostics.push(IngestDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "EMPTY_LOG_FILE",
            message: "Command log is empty; no commands can be parsed from it.",
            path: Some(source_label.to_owned()),
        });
    }
    let decoded = encoding::decode_log_bytes(&raw_bytes, options.allow_windows_1252_log).map_err(
        |detail| IngestError::UnsupportedEncoding {
            path: source_label.to_owned(),
            detail,
        },
    )?;
    if decoded.encoding == DetectedEncoding::Windows1252 {
        diagnostics.push(IngestDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "LOG_DECODED_WINDOWS_1252",
            message: "Command log contained non-UTF-8 bytes and was decoded using explicitly permitted Windows-1252; raw bytes remain preserved.",
            path: Some(source_label.to_owned()),
        });
    }
    if decoded.encoding == DetectedEncoding::Utf16LeBom
        || decoded.encoding == DetectedEncoding::Utf16BeBom
    {
        diagnostics.push(IngestDiagnostic {
            severity: DiagnosticSeverity::Info,
            code: "LOG_UTF16_DECODED",
            message: "Command log was decoded from UTF-16 with BOM; original raw bytes remain preserved.",
            path: Some(source_label.to_owned()),
        });
    }
    if decoded.line_ending == LineEndingStyle::Mixed {
        diagnostics.push(IngestDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "MIXED_LINE_ENDINGS",
            message: "Input file contains mixed line-ending styles; original endings are preserved.",
            path: Some(source_label.to_owned()),
        });
    }
    let metadata = FileMetadata {
        kind: FileKind::CommandLog,
        source_path: source_label.to_owned(),
        file_name,
        extension,
        byte_len,
        sha256: sha256::sha256_hex(&raw_bytes),
        encoding: Some(decoded.encoding),
        has_bom: decoded.has_bom,
        line_ending: Some(decoded.line_ending),
        line_count: Some(decoded.line_count),
    };
    Ok(IngestedLog {
        metadata,
        raw_bytes,
        decoded_text: decoded.text,
        diagnostics,
    })
}

/// Ingests an ASCII `.DXF` file from disk while preserving its original bytes verbatim.
///
/// Container-level checks reject binary DXF, NUL bytes, and non-integer leading lines. Full DXF
/// structural parsing and geometry validation remain the responsibility of Layer 3.
///
/// # Errors
/// Returns [`IngestError`] on missing/unreadable file, invalid extension, emptiness (unless
/// allowed), size overflow, or non-ASCII/binary input.
pub fn ingest_dxf_file(
    path: impl AsRef<Path>,
    options: &IngestOptions,
) -> Result<IngestedDxf, IngestError> {
    let path = path.as_ref();
    let label = path.to_string_lossy().into_owned();
    let (bytes, file_name, extension) =
        read_validated_file(path, FileKind::DxfDrawing, options.max_dxf_bytes)?;
    ingest_dxf_bytes_validated(&label, file_name, extension, bytes, options)
}

/// Ingests ASCII DXF bytes associated with `source_label`, preserving raw bytes verbatim.
///
/// # Errors
/// Returns [`IngestError`] on unsupported extension, emptiness (unless allowed), size overflow,
/// or binary/non-ASCII DXF input.
pub fn ingest_dxf_bytes(
    source_label: &str,
    raw_bytes: Vec<u8>,
    options: &IngestOptions,
) -> Result<IngestedDxf, IngestError> {
    let (file_name, extension) = split_name_ext(source_label);
    check_extension(source_label, extension.as_deref(), FileKind::DxfDrawing)?;
    ingest_dxf_bytes_validated(source_label, file_name, extension, raw_bytes, options)
}

fn ingest_dxf_bytes_validated(
    source_label: &str,
    file_name: String,
    extension: Option<String>,
    raw_bytes: Vec<u8>,
    options: &IngestOptions,
) -> Result<IngestedDxf, IngestError> {
    let byte_len = raw_bytes.len() as u64;
    if byte_len > options.max_dxf_bytes {
        return Err(IngestError::FileTooLarge {
            path: source_label.to_owned(),
            size: byte_len,
            limit: options.max_dxf_bytes,
        });
    }
    let mut diagnostics = Vec::new();
    if raw_bytes.is_empty() {
        if !options.allow_empty_files {
            return Err(IngestError::EmptyFile {
                path: source_label.to_owned(),
                kind: FileKind::DxfDrawing,
            });
        }
        diagnostics.push(IngestDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "EMPTY_DXF_FILE",
            message: "DXF file is empty; no geometry can be extracted from it.",
            path: Some(source_label.to_owned()),
        });
    }
    let (enc, has_bom, line_ending, line_count) =
        encoding::inspect_ascii_dxf(&raw_bytes).map_err(|detail| IngestError::NotAsciiDxf {
            path: source_label.to_owned(),
            detail,
        })?;
    if enc == DetectedEncoding::LegacySingleByteDxf {
        diagnostics.push(IngestDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "DXF_NON_UTF8_BYTES",
            message: "DXF contains non-UTF-8 single-byte data; raw bytes are preserved for Layer 3 $DWGCODEPAGE decoding.",
            path: Some(source_label.to_owned()),
        });
    }
    if line_ending == LineEndingStyle::Mixed {
        diagnostics.push(IngestDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "MIXED_LINE_ENDINGS",
            message: "Input file contains mixed line-ending styles; original endings are preserved.",
            path: Some(source_label.to_owned()),
        });
    }
    let metadata = FileMetadata {
        kind: FileKind::DxfDrawing,
        source_path: source_label.to_owned(),
        file_name,
        extension,
        byte_len,
        sha256: sha256::sha256_hex(&raw_bytes),
        encoding: Some(enc),
        has_bom,
        line_ending: Some(line_ending),
        line_count: Some(line_count),
    };
    Ok(IngestedDxf {
        metadata,
        raw_bytes,
        diagnostics,
    })
}

/// Associates a `.LOG` file and/or an ASCII `.DXF` file into one drawing session.
///
/// # Errors
/// Returns [`IngestError`] if `session_id` is blank, neither input is given, a supplied file
/// fails validation, or `options.require_complete_pair` rejects an incomplete pair.
pub fn ingest_session(
    session_id: &str,
    log_path: Option<&Path>,
    dxf_path: Option<&Path>,
    options: &IngestOptions,
) -> Result<DrawingSession, IngestError> {
    let request = SessionRequest {
        session_id: session_id.to_owned(),
        log_path: log_path.map(Path::to_path_buf),
        dxf_path: dxf_path.map(Path::to_path_buf),
        screenshot_paths: Vec::new(),
        metadata_paths: Vec::new(),
    };
    ingest_session_with_assets(&request, options)
}

/// Associates a command log, ASCII DXF drawing, and optional screenshots/metadata sidecars into
/// a single drawing session with SHA-256 provenance.
///
/// # Errors
/// Returns [`IngestError`] if any required check fails.
pub fn ingest_session_with_assets(
    request: &SessionRequest,
    options: &IngestOptions,
) -> Result<DrawingSession, IngestError> {
    if request.session_id.trim().is_empty() {
        return Err(IngestError::InvalidSessionId);
    }
    if request.log_path.is_none() && request.dxf_path.is_none() {
        return Err(IngestError::EmptySession {
            session_id: request.session_id.clone(),
        });
    }

    let command_log = match request.log_path.as_deref() {
        Some(path) => Some(ingest_log_file(path, options)?),
        None => None,
    };
    let dxf_drawing = match request.dxf_path.as_deref() {
        Some(path) => Some(ingest_dxf_file(path, options)?),
        None => None,
    };

    let mut screenshots = Vec::with_capacity(request.screenshot_paths.len());
    for path in &request.screenshot_paths {
        screenshots.push(ingest_asset_file(
            path,
            FileKind::Screenshot,
            options.max_asset_bytes,
            options.allow_empty_files,
        )?);
    }

    let mut metadata_files = Vec::with_capacity(request.metadata_paths.len());
    for path in &request.metadata_paths {
        metadata_files.push(ingest_asset_file(
            path,
            FileKind::Metadata,
            options.max_asset_bytes,
            options.allow_empty_files,
        )?);
    }

    let completeness = match (&command_log, &dxf_drawing) {
        (Some(_), Some(_)) => SessionCompleteness::CompletePair,
        (Some(_), None) => SessionCompleteness::LogOnly,
        (None, Some(_)) => SessionCompleteness::DxfOnly,
        (None, None) => SessionCompleteness::Empty,
    };

    if options.require_complete_pair && completeness != SessionCompleteness::CompletePair {
        return Err(IngestError::IncompleteSession {
            session_id: request.session_id.clone(),
            has_log: command_log.is_some(),
            has_dxf: dxf_drawing.is_some(),
        });
    }

    let mut diagnostics = Vec::new();
    if let Some(log) = &command_log {
        diagnostics.extend(log.diagnostics.iter().cloned());
    }
    if let Some(dxf) = &dxf_drawing {
        diagnostics.extend(dxf.diagnostics.iter().cloned());
    }
    match completeness {
        SessionCompleteness::LogOnly => diagnostics.push(IngestDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "INCOMPLETE_SESSION_NO_DXF",
            message: "Session has a command log without an associated DXF drawing; geometry cannot be cross-checked.",
            path: None,
        }),
        SessionCompleteness::DxfOnly => diagnostics.push(IngestDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "INCOMPLETE_SESSION_NO_LOG",
            message: "Session has a DXF drawing without an associated command log; original commands are unavailable.",
            path: None,
        }),
        SessionCompleteness::CompletePair | SessionCompleteness::Empty => {}
    }

    Ok(DrawingSession {
        session_id: request.session_id.clone(),
        command_log,
        dxf_drawing,
        screenshots,
        metadata_files,
        completeness,
        diagnostics,
    })
}

fn ingest_asset_file(
    path: &Path,
    kind: FileKind,
    max_bytes: u64,
    allow_empty: bool,
) -> Result<AssetReference, IngestError> {
    let label = path.to_string_lossy().into_owned();
    let (raw_bytes, file_name, extension) = read_validated_file(path, kind, max_bytes)?;
    if raw_bytes.is_empty() && !allow_empty {
        return Err(IngestError::EmptyFile { path: label, kind });
    }
    let metadata = FileMetadata {
        kind,
        source_path: label,
        file_name,
        extension,
        byte_len: raw_bytes.len() as u64,
        sha256: sha256::sha256_hex(&raw_bytes),
        encoding: None,
        has_bom: false,
        line_ending: None,
        line_count: None,
    };
    Ok(AssetReference {
        metadata,
        raw_bytes,
    })
}

fn read_validated_file(
    path: &Path,
    expected_kind: FileKind,
    max_bytes: u64,
) -> Result<(Vec<u8>, String, Option<String>), IngestError> {
    let label = path.to_string_lossy().into_owned();
    let (file_name, ext) = split_name_ext(&label);
    check_extension(&label, ext.as_deref(), expected_kind)?;
    let path_meta = fs::metadata(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            IngestError::FileNotFound {
                path: label.clone(),
            }
        } else {
            IngestError::ReadFailed {
                path: label.clone(),
                reason: err.to_string(),
            }
        }
    })?;
    if !path_meta.is_file() {
        return Err(IngestError::NotAFile { path: label });
    }
    let file = fs::File::open(path).map_err(|err| IngestError::ReadFailed {
        path: label.clone(),
        reason: err.to_string(),
    })?;
    let meta = file.metadata().map_err(|err| IngestError::ReadFailed {
        path: label.clone(),
        reason: err.to_string(),
    })?;
    if !meta.is_file() {
        return Err(IngestError::NotAFile { path: label });
    }
    if meta.len() > max_bytes {
        return Err(IngestError::FileTooLarge {
            path: label,
            size: meta.len(),
            limit: max_bytes,
        });
    }
    // Cap read on the open handle so growing files cannot bypass max_bytes.
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|err| IngestError::ReadFailed {
            path: label.clone(),
            reason: err.to_string(),
        })?;
    if buf.len() as u64 > max_bytes {
        return Err(IngestError::FileTooLarge {
            path: label,
            size: buf.len() as u64,
            limit: max_bytes,
        });
    }
    Ok((buf, file_name, ext))
}

fn split_name_ext(label: &str) -> (String, Option<String>) {
    let path = Path::new(label);
    let file_name = path
        .file_name()
        .map_or_else(|| label.to_owned(), |n| n.to_string_lossy().into_owned());
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .filter(|e| !e.is_empty());
    (file_name, extension)
}

fn check_extension(
    label: &str,
    extension: Option<&str>,
    expected_kind: FileKind,
) -> Result<(), IngestError> {
    let allowed: &[&str] = match expected_kind {
        FileKind::CommandLog => &["log"],
        FileKind::DxfDrawing => &["dxf"],
        FileKind::Screenshot => &["png", "jpg", "jpeg", "bmp", "webp"],
        FileKind::Metadata => &["json", "txt", "md"],
    };
    let ok = extension.is_some_and(|ext| allowed.iter().any(|a| ext.eq_ignore_ascii_case(a)));
    if ok {
        Ok(())
    } else {
        Err(IngestError::UnsupportedExtension {
            path: label.to_owned(),
            extension: extension.map(ToOwned::to_owned),
            expected_kind,
        })
    }
}
