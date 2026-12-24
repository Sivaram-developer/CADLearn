//! Typed ingestion errors and stable error-code mapping.

use std::fmt;

use crate::FileKind;
use crate::dto::{ERROR_SCHEMA_ID, ERROR_SCHEMA_VERSION, ErrorBodyDto, ErrorEnvelopeDto};

/// Error returned when an asset or drawing session cannot be ingested cleanly.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IngestError {
    /// The supplied session identifier is empty or contains only whitespace.
    InvalidSessionId,
    /// The requested file does not exist.
    FileNotFound {
        /// Original supplied path.
        path: String,
    },
    /// The supplied path exists but is not a regular file.
    NotAFile {
        /// Original supplied path.
        path: String,
    },
    /// Reading file metadata or contents failed.
    ReadFailed {
        /// Original supplied path.
        path: String,
        /// OS or I/O diagnostic text.
        reason: String,
    },
    /// File extension does not match the expected asset kind.
    UnsupportedExtension {
        /// Original supplied path or label.
        path: String,
        /// Observed extension without leading dot, if any.
        extension: Option<String>,
        /// Asset kind being ingested.
        expected_kind: FileKind,
    },
    /// File contains zero bytes and `allow_empty_files` is `false`.
    EmptyFile {
        /// Original supplied path or label.
        path: String,
        /// Asset kind being ingested.
        kind: FileKind,
    },
    /// File exceeds the configured size limit.
    FileTooLarge {
        /// Original supplied path or label.
        path: String,
        /// Observed byte length.
        size: u64,
        /// Configured byte limit.
        limit: u64,
    },
    /// File encoding is invalid or unsupported under the active options.
    UnsupportedEncoding {
        /// Original supplied path or label.
        path: String,
        /// Specific reason.
        detail: &'static str,
    },
    /// DXF input failed container-level ASCII sanity validation.
    NotAsciiDxf {
        /// Original supplied path or label.
        path: String,
        /// Specific reason.
        detail: &'static str,
    },
    /// Session supplied neither a command log nor a DXF drawing.
    EmptySession {
        /// Session identifier.
        session_id: String,
    },
    /// Session is missing a required log or DXF when `require_complete_pair` is enabled.
    IncompleteSession {
        /// Session identifier.
        session_id: String,
        /// Whether a command log was supplied.
        has_log: bool,
        /// Whether a DXF drawing was supplied.
        has_dxf: bool,
    },
}

impl IngestError {
    /// Stable machine-readable error code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidSessionId => "INVALID_SESSION_ID",
            Self::FileNotFound { .. } => "FILE_NOT_FOUND",
            Self::NotAFile { .. } => "NOT_A_FILE",
            Self::ReadFailed { .. } => "READ_FAILED",
            Self::UnsupportedExtension { .. } => "UNSUPPORTED_EXTENSION",
            Self::EmptyFile { .. } => "EMPTY_FILE",
            Self::FileTooLarge { .. } => "FILE_TOO_LARGE",
            Self::UnsupportedEncoding { .. } => "UNSUPPORTED_ENCODING",
            Self::NotAsciiDxf { .. } => "NOT_ASCII_DXF",
            Self::EmptySession { .. } => "EMPTY_SESSION",
            Self::IncompleteSession { .. } => "INCOMPLETE_SESSION",
        }
    }

    /// Converts this error into a versioned JSON error envelope DTO.
    #[must_use]
    pub fn to_error_envelope(&self) -> ErrorEnvelopeDto {
        ErrorEnvelopeDto {
            schema: ERROR_SCHEMA_ID.to_owned(),
            schema_version: ERROR_SCHEMA_VERSION.to_owned(),
            error: ErrorBodyDto {
                code: self.code().to_owned(),
                message: self.to_string(),
            },
        }
    }
}

impl fmt::Display for IngestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSessionId => f.write_str("session_id must not be empty or whitespace"),
            Self::FileNotFound { path } => write!(f, "file not found: {path}"),
            Self::NotAFile { path } => write!(f, "path is not a regular file: {path}"),
            Self::ReadFailed { path, reason } => write!(f, "failed to read {path}: {reason}"),
            Self::UnsupportedExtension {
                path,
                extension,
                expected_kind,
            } => match extension {
                Some(ext) => write!(
                    f,
                    "unsupported extension '.{ext}' for {expected_kind:?}: {path}"
                ),
                None => write!(f, "missing file extension for {expected_kind:?}: {path}"),
            },
            Self::EmptyFile { path, kind } => write!(f, "empty {kind:?} file: {path}"),
            Self::FileTooLarge { path, size, limit } => {
                write!(f, "file {path} is {size} bytes; limit is {limit} bytes")
            }
            Self::UnsupportedEncoding { path, detail } => {
                write!(f, "unsupported encoding in {path}: {detail}")
            }
            Self::NotAsciiDxf { path, detail } => {
                write!(f, "input is not a supported ASCII DXF ({path}): {detail}")
            }
            Self::EmptySession { session_id } => {
                write!(
                    f,
                    "session '{session_id}' contains neither a command log nor a DXF drawing"
                )
            }
            Self::IncompleteSession {
                session_id,
                has_log,
                has_dxf,
            } => write!(
                f,
                "session '{session_id}' is incomplete (has_log={has_log}, has_dxf={has_dxf})"
            ),
        }
    }
}

impl std::error::Error for IngestError {}
