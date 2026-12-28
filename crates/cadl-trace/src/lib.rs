//! CADL Live AutoCAD Interaction Trace Contracts, Append-Only JSONL I/O & Delta Replay.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Define versioned contracts for live observation manifests (`cadl.trace.manifest` `1.0.0`)
//!   and append-only event records (`cadl.trace.event` `1.0.0`).
//! - Enforce strict monotonic `seq` ordering, consistent `session_id` correlation, handle
//!   consistency, and finite coordinates across all events.
//! - Deterministically replay entity and system-variable deltas forward to any `seq`,
//!   verifying periodic `SceneKeyframe` SHA-256 checksums.
//!
//! # Boundaries
//! - Pure Rust, `#![forbid(unsafe_code)]`, zero AutoCAD SDK, AI/LLM, or MCP dependencies.
//! - Performs **no** motif mining, correction-pattern learning, or planning (deferred to Slice C+).

pub mod dto;
pub mod io;
pub mod replay;

use std::fmt;

pub use dto::{
    CanonicalEntityRecordDto, CommandPhase, EntityDeltaDto, HostClrTarget, PromptInteractionKind,
    RecordingStatus, SelectionMethod, SysVarValueDto, TRACE_EVENT_SCHEMA_ID,
    TRACE_EVENT_SCHEMA_VERSION, TRACE_MANIFEST_SCHEMA_ID, TRACE_MANIFEST_SCHEMA_VERSION,
    TraceEventEnvelopeDto, TraceEventPayloadDto, TraceSessionManifestDto, UcsFrameDto,
};
pub use io::{
    append_event, parse_trace_jsonl, read_manifest, read_trace_jsonl, read_trace_jsonl_from,
    read_trace_jsonl_from_offset,
};
pub use replay::{KeyframeCheckDto, OpenCommandDto, TraceTimeline, compute_state_sha256};

/// Errors emitted while validating, reading, appending, or replaying trace streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceError {
    /// Filesystem I/O failure.
    Io {
        /// Offending path label.
        path: String,
        /// Error detail.
        message: String,
    },
    /// Invalid JSON syntax or payload shape.
    InvalidJson {
        /// 1-based line number.
        line: usize,
        /// Parser error text.
        message: String,
    },
    /// JSON serialization failure.
    Serialization {
        /// Serializer error text.
        message: String,
    },
    /// Unexpected schema identifier.
    SchemaMismatch {
        /// Expected schema ID.
        expected: String,
        /// Observed schema ID.
        found: String,
    },
    /// Unsupported schema major version.
    UnsupportedVersion {
        /// Observed version string.
        version: String,
    },
    /// Missing or inconsistent required field.
    InvalidField {
        /// Detail message.
        detail: String,
    },
    /// Non-finite (`NaN`/`Infinity`) floating-point coordinate or scalar.
    NonFiniteValue {
        /// Detail message.
        detail: String,
    },
    /// Event `session_id` did not match the session correlation ID.
    SessionMismatch {
        /// Expected session ID.
        expected: String,
        /// Observed session ID.
        found: String,
        /// Sequence number where mismatch occurred.
        seq: u64,
    },
    /// Event `seq` had a gap, duplicate, or out-of-order regression.
    SequenceGapOrRegression {
        /// Expected next monotonic sequence number.
        expected: u64,
        /// Observed sequence number.
        found: u64,
        /// 1-based JSONL line number.
        line: usize,
    },
    /// Delta `before`-snapshot or handle presence contradicted replayed state.
    StateMismatch {
        /// Sequence number where mismatch occurred.
        seq: u64,
        /// Detail message.
        detail: String,
    },
}

impl TraceError {
    /// Stable machine-readable error code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io { .. } => "TRACE_IO_ERROR",
            Self::InvalidJson { .. } => "TRACE_INVALID_JSON",
            Self::Serialization { .. } => "TRACE_SERIALIZATION_ERROR",
            Self::SchemaMismatch { .. } => "TRACE_SCHEMA_MISMATCH",
            Self::UnsupportedVersion { .. } => "TRACE_UNSUPPORTED_VERSION",
            Self::InvalidField { .. } => "TRACE_INVALID_FIELD",
            Self::NonFiniteValue { .. } => "TRACE_NON_FINITE_VALUE",
            Self::SessionMismatch { .. } => "TRACE_SESSION_MISMATCH",
            Self::SequenceGapOrRegression { .. } => "TRACE_SEQUENCE_ERROR",
            Self::StateMismatch { .. } => "TRACE_STATE_MISMATCH",
        }
    }
}

impl fmt::Display for TraceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "trace I/O error at '{path}': {message}"),
            Self::InvalidJson { line, message } => {
                write!(f, "invalid trace JSON at line {line}: {message}")
            }
            Self::Serialization { message } => write!(f, "trace serialization error: {message}"),
            Self::SchemaMismatch { expected, found } => {
                write!(
                    f,
                    "trace schema mismatch: expected '{expected}', found '{found}'"
                )
            }
            Self::UnsupportedVersion { version } => {
                write!(f, "unsupported trace schema version '{version}'")
            }
            Self::InvalidField { detail } => write!(f, "invalid trace field: {detail}"),
            Self::NonFiniteValue { detail } => write!(f, "non-finite trace value: {detail}"),
            Self::SessionMismatch {
                expected,
                found,
                seq,
            } => write!(
                f,
                "trace session mismatch at seq {seq}: expected '{expected}', found '{found}'"
            ),
            Self::SequenceGapOrRegression {
                expected,
                found,
                line,
            } => write!(
                f,
                "trace sequence error at line {line}: expected seq {expected}, found {found}"
            ),
            Self::StateMismatch { seq, detail } => {
                write!(f, "trace replay state mismatch at seq {seq}: {detail}")
            }
        }
    }
}

impl std::error::Error for TraceError {}

/// Deterministic command summary extracted from a live trace event stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TraceCommandSummary {
    /// Map of normalized uppercase command name -> `Ended` count.
    pub command_counts: std::collections::BTreeMap<String, usize>,
    /// Count of `CommandPhase::Cancelled` events.
    pub cancelled_count: usize,
    /// Count of `U`, `UNDO`, or `OOPS` completions.
    pub undo_count: usize,
}

/// Summarizes active command counts, cancellations, and undo completions from trace events.
#[must_use]
pub fn summarize_trace_commands(events: &[TraceEventEnvelopeDto]) -> TraceCommandSummary {
    let mut summary = TraceCommandSummary::default();
    for ev in events {
        if let TraceEventPayloadDto::CommandLifecycle {
            phase, global_name, ..
        } = &ev.payload
        {
            match phase {
                CommandPhase::Ended => {
                    let cmd = cadl_ingest::normalize_cad_command(global_name);
                    if matches!(cmd.as_str(), "U" | "UNDO" | "OOPS") {
                        summary.undo_count += 1;
                    } else if !cadl_ingest::is_housekeeping_command(&cmd) {
                        *summary.command_counts.entry(cmd).or_insert(0) += 1;
                    }
                }
                CommandPhase::Cancelled => summary.cancelled_count += 1,
                CommandPhase::WillStart | CommandPhase::Failed => {}
            }
        }
    }
    summary
}
