//! CADL AutoCAD Bridge: isolated headless `accoreconsole.exe` supervisor, atomic NTFS job
//! receipts, CLR compatibility guards, and read-only live observation session reader.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Strict Mode Separation
//! - **Live Observation (`live`):** Read-only consumer of `events.jsonl` and session manifests
//!   recorded by `Cadl.Autocad.Live`. Never spawns AutoCAD, steals focus, or mutates drawings.
//! - **Headless Core Console (`supervisor`, `job_dir`, `clr`):** Operates solely on disposable
//!   working copies inside isolated per-job directories with atomic `ready -> claimed -> receipt`
//!   transitions and strict `.runtimeconfig.json` CLR verification (`net8.0` vs `net10.0`).

pub mod clr;
pub mod job_dir;
pub mod live;
pub mod protocol;
pub mod supervisor;

use std::fmt;

use cadl_trace::HostClrTarget;

pub use clr::{
    assert_clr_compatible, detect_clr_from_runtimeconfig, parse_runtimeconfig_clr,
    resolve_host_runtimeconfig_path, sibling_runtimeconfig_path,
};
pub use job_dir::{JobDirectory, assert_not_locked_by_autocad, write_synced_bytes};
pub use live::{LiveSessionReader, LoadedLiveSession, SESSION_MANIFEST_FILE};
pub use protocol::{
    BRIDGE_JOB_SCHEMA_ID, BRIDGE_JOB_SCHEMA_VERSION, BRIDGE_QUALIFICATION_SCHEMA_ID,
    BRIDGE_QUALIFICATION_SCHEMA_VERSION, BRIDGE_RECEIPT_SCHEMA_ID, BRIDGE_RECEIPT_SCHEMA_VERSION,
    BridgeErrorDetailDto, HeadlessJobDto, HeadlessOperation, JobReceiptDto, PlanCommandStepDto,
    ReceiptStatus, RuntimeQualificationDto, is_valid_sha256, validate_safe_segment,
};
pub use supervisor::{
    AccoreSupervisor, JobExecutor, ProcessAccoreExecutor, RunJobRequest, generate_bootstrap_script,
    try_generate_bootstrap_script,
};

/// Errors returned by `cadl-bridge` qualification, IPC transitions, supervision, or live reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    /// Filesystem I/O failure.
    Io {
        /// Path label.
        path: String,
        /// Error detail.
        message: String,
    },
    /// Invalid JSON payload.
    InvalidJson {
        /// Path label.
        path: String,
        /// Error detail.
        message: String,
    },
    /// Serialization error.
    Serialization {
        /// Error detail.
        message: String,
    },
    /// Schema identifier mismatch.
    SchemaMismatch {
        /// Expected schema ID.
        expected: String,
        /// Found schema ID.
        found: String,
    },
    /// Invalid or unsafe field value.
    InvalidField {
        /// Error detail.
        detail: String,
    },
    /// Host executable and worker assembly CLR mismatch or unknown CLR.
    ClrMismatch {
        /// Host CLR target.
        host: HostClrTarget,
        /// Worker assembly CLR target.
        worker: HostClrTarget,
        /// Explanation.
        detail: String,
    },
    /// Source drawing has an active AutoCAD lock file (`.dwl` / `.dwl2`).
    DrawingLockedOrOpen {
        /// Source drawing path.
        path: String,
        /// Detected lock file path.
        lock_file: String,
    },
    /// Refused to reuse an existing per-job directory.
    JobDirectoryExists {
        /// Directory path.
        path: String,
    },
    /// Atomic transition lock was contended.
    TransitionContended {
        /// Lock path.
        path: String,
        /// OS error message.
        message: String,
    },
    /// Illegal lifecycle transition.
    InvalidTransition {
        /// Explanation.
        detail: String,
    },
    /// Job was already claimed by a worker.
    AlreadyClaimed {
        /// Job directory.
        job_dir: String,
    },
    /// Job was already cancelled before claiming.
    AlreadyCancelled {
        /// Job directory.
        job_dir: String,
    },
    /// Receipt appeared or disappeared without `job.claimed.json`.
    MissingClaim {
        /// Job directory.
        job_dir: String,
    },
    /// Execution returned without a terminal receipt file.
    MissingReceipt {
        /// Job directory.
        job_dir: String,
    },
    /// SHA-256 verification failed.
    HashMismatch {
        /// Artifact or field label.
        label: String,
        /// Expected digest.
        expected: String,
        /// Actual digest.
        actual: String,
    },
    /// Child `accoreconsole.exe` exceeded wall-clock timeout and was terminated.
    Timeout {
        /// Job ID.
        job_id: String,
        /// Timeout in seconds.
        timeout_secs: u64,
    },
    /// Child process exited non-zero.
    ProcessFailed {
        /// Optional exit code.
        exit_code: Option<i32>,
        /// Diagnostic message.
        message: String,
    },
    /// Upstream `cadl-trace` validation or replay failure.
    Trace {
        /// Error text.
        message: String,
    },
}

impl BridgeError {
    /// Stable machine-readable error code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io { .. } => "BRIDGE_IO_ERROR",
            Self::InvalidJson { .. } => "BRIDGE_INVALID_JSON",
            Self::Serialization { .. } => "BRIDGE_SERIALIZATION_ERROR",
            Self::SchemaMismatch { .. } => "BRIDGE_SCHEMA_MISMATCH",
            Self::InvalidField { .. } => "BRIDGE_INVALID_FIELD",
            Self::ClrMismatch { .. } => "BRIDGE_CLR_MISMATCH",
            Self::DrawingLockedOrOpen { .. } => "BRIDGE_DRAWING_LOCKED",
            Self::JobDirectoryExists { .. } => "BRIDGE_JOB_DIR_EXISTS",
            Self::TransitionContended { .. } => "BRIDGE_TRANSITION_CONTENDED",
            Self::InvalidTransition { .. } => "BRIDGE_INVALID_TRANSITION",
            Self::AlreadyClaimed { .. } => "BRIDGE_ALREADY_CLAIMED",
            Self::AlreadyCancelled { .. } => "BRIDGE_ALREADY_CANCELLED",
            Self::MissingClaim { .. } => "BRIDGE_MISSING_CLAIM",
            Self::MissingReceipt { .. } => "BRIDGE_MISSING_RECEIPT",
            Self::HashMismatch { .. } => "BRIDGE_HASH_MISMATCH",
            Self::Timeout { .. } => "BRIDGE_TIMEOUT",
            Self::ProcessFailed { .. } => "BRIDGE_PROCESS_FAILED",
            Self::Trace { .. } => "BRIDGE_TRACE_ERROR",
        }
    }
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "bridge I/O error at '{path}': {message}"),
            Self::InvalidJson { path, message } => {
                write!(f, "invalid JSON at '{path}': {message}")
            }
            Self::Serialization { message } => write!(f, "serialization error: {message}"),
            Self::SchemaMismatch { expected, found } => {
                write!(
                    f,
                    "bridge schema mismatch: expected '{expected}', found '{found}'"
                )
            }
            Self::InvalidField { detail } => write!(f, "invalid bridge field: {detail}"),
            Self::ClrMismatch {
                host,
                worker,
                detail,
            } => write!(
                f,
                "CLR compatibility mismatch (host={host:?}, worker={worker:?}): {detail}"
            ),
            Self::DrawingLockedOrOpen { path, lock_file } => write!(
                f,
                "refusing to open locked drawing '{path}' (detected '{lock_file}')"
            ),
            Self::JobDirectoryExists { path } => {
                write!(f, "refusing to reuse existing job directory '{path}'")
            }
            Self::TransitionContended { path, message } => {
                write!(f, "atomic transition lock contended at '{path}': {message}")
            }
            Self::InvalidTransition { detail } => write!(f, "invalid job transition: {detail}"),
            Self::AlreadyClaimed { job_dir } => {
                write!(f, "job already claimed in '{job_dir}'")
            }
            Self::AlreadyCancelled { job_dir } => {
                write!(f, "job already cancelled in '{job_dir}'")
            }
            Self::MissingClaim { job_dir } => {
                write!(f, "missing job.claimed.json in '{job_dir}'")
            }
            Self::MissingReceipt { job_dir } => {
                write!(f, "missing terminal receipt in '{job_dir}'")
            }
            Self::HashMismatch {
                label,
                expected,
                actual,
            } => write!(
                f,
                "SHA-256 mismatch for '{label}': expected {expected}, actual {actual}"
            ),
            Self::Timeout {
                job_id,
                timeout_secs,
            } => write!(f, "headless job '{job_id}' timed out after {timeout_secs}s"),
            Self::ProcessFailed { exit_code, message } => {
                write!(f, "process failed (code={exit_code:?}): {message}")
            }
            Self::Trace { message } => write!(f, "trace error: {message}"),
        }
    }
}

impl std::error::Error for BridgeError {}
