//! Versioned IPC job, receipt, and runtime qualification contracts for `cadl-bridge`.

use cadl_trace::HostClrTarget;
use serde::{Deserialize, Serialize};

pub use cadl_ingest::is_valid_sha256;

/// Stable schema identifier for headless job requests.
pub const BRIDGE_JOB_SCHEMA_ID: &str = "cadl.bridge.job";
/// Semantic version of [`HeadlessJobDto`].
pub const BRIDGE_JOB_SCHEMA_VERSION: &str = "1.0.0";

/// Stable schema identifier for headless job receipts.
pub const BRIDGE_RECEIPT_SCHEMA_ID: &str = "cadl.bridge.receipt";
/// Semantic version of [`JobReceiptDto`].
pub const BRIDGE_RECEIPT_SCHEMA_VERSION: &str = "1.0.0";

/// Stable schema identifier for runtime CLR qualification reports.
pub const BRIDGE_QUALIFICATION_SCHEMA_ID: &str = "cadl.bridge.qualification";
/// Semantic version of [`RuntimeQualificationDto`].
pub const BRIDGE_QUALIFICATION_SCHEMA_VERSION: &str = "1.0.0";

/// Operation executed by `Cadl.Autocad.Core` inside an isolated `accoreconsole.exe` host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadlessOperation {
    /// Extract canonical `GeometrySceneDto` JSON from the working copy without modifying it.
    ExtractScene,
    /// Export the working copy to ASCII DXF (`AC1032`, 16-decimal precision).
    ConvertDwgToDxf,
    /// Execute explicit command steps on the disposable copy and record entity deltas + final scene.
    ExecutePlanSteps,
}

/// One deterministic command step submitted to `ExecutePlanSteps`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanCommandStepDto {
    /// Stable step correlation ID (e.g. `"step-001"`).
    pub step_id: String,
    /// Global canonical AutoCAD command name (e.g. `"_LINE"`, `"_CIRCLE"`).
    pub global_command: String,
    /// Ordered verbatim input tokens submitted to the command prompt.
    pub inputs: Vec<String>,
}

/// Versioned job envelope staged atomically as `job.ready.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadlessJobDto {
    /// Schema identifier (`cadl.bridge.job`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Unique single-segment job correlation ID (no path separators).
    pub job_id: String,
    /// Requested isolated operation.
    pub operation: HeadlessOperation,
    /// Verified CLR target expected from both `accoreconsole.exe` and `Cadl.Autocad.Core.dll`.
    pub expected_host_clr: HostClrTarget,
    /// Absolute path to the qualified `Cadl.Autocad.Core.dll` assembly.
    pub worker_dll_path: String,
    /// Expected lowercase hex SHA-256 of `Cadl.Autocad.Core.dll`.
    pub worker_dll_sha256: String,
    /// Filename of the disposable working copy inside the job directory.
    pub working_copy_file: String,
    /// Lowercase hex SHA-256 of the source drawing verified after copying.
    pub input_drawing_sha256: String,
    /// Single-segment filename expected for the primary output artifact.
    pub output_file_name: String,
    /// Wall-clock timeout in seconds enforced by the Rust supervisor.
    pub timeout_secs: u64,
    /// Optional command sequence for `ExecutePlanSteps`.
    #[serde(default)]
    pub steps: Vec<PlanCommandStepDto>,
}

impl HeadlessJobDto {
    /// Validates identifiers, single-segment filenames, SHA-256 fields, and CLR target.
    pub fn validate(&self) -> Result<(), crate::BridgeError> {
        if self.schema != BRIDGE_JOB_SCHEMA_ID {
            return Err(crate::BridgeError::SchemaMismatch {
                expected: BRIDGE_JOB_SCHEMA_ID.to_owned(),
                found: self.schema.clone(),
            });
        }
        if !self.schema_version.starts_with("1.") {
            return Err(crate::BridgeError::InvalidField {
                detail: format!("unsupported job schema_version '{}'", self.schema_version),
            });
        }
        validate_safe_segment(&self.job_id, "job_id")?;
        validate_safe_segment(&self.working_copy_file, "working_copy_file")?;
        validate_safe_segment(&self.output_file_name, "output_file_name")?;
        validate_worker_dll_path(&self.worker_dll_path)?;
        if !is_valid_sha256(&self.worker_dll_sha256) {
            return Err(crate::BridgeError::InvalidField {
                detail: format!("invalid worker_dll_sha256 '{}'", self.worker_dll_sha256),
            });
        }
        if !is_valid_sha256(&self.input_drawing_sha256) {
            return Err(crate::BridgeError::InvalidField {
                detail: format!(
                    "invalid input_drawing_sha256 '{}'",
                    self.input_drawing_sha256
                ),
            });
        }
        if self.expected_host_clr == HostClrTarget::Unknown {
            return Err(crate::BridgeError::InvalidField {
                detail: "expected_host_clr must be explicitly verified (not unknown)".to_owned(),
            });
        }
        if self.timeout_secs == 0 {
            return Err(crate::BridgeError::InvalidField {
                detail: "timeout_secs must be >= 1".to_owned(),
            });
        }
        Ok(())
    }
}

/// Terminal status recorded in a headless job receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptStatus {
    /// Execution completed and output artifact passed integrity checks.
    Done,
    /// Execution failed cleanly with structured error details.
    Failed,
    /// Job was atomically cancelled before any worker claimed it.
    Cancelled,
}

/// Structured error payload embedded in `receipt.failed.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeErrorDetailDto {
    /// Stable machine-readable error code.
    pub code: String,
    /// Human-readable error message.
    pub message: String,
}

/// Versioned terminal receipt atomically written as `receipt.done.json` or `receipt.failed.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobReceiptDto {
    /// Schema identifier (`cadl.bridge.receipt`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Job correlation ID matching [`HeadlessJobDto::job_id`].
    pub job_id: String,
    /// Terminal execution status.
    pub status: ReceiptStatus,
    /// Host CLR actually running inside `accoreconsole.exe`.
    pub host_clr: HostClrTarget,
    /// AutoCAD host version string reported by the worker.
    pub autocad_version: String,
    /// Lowercase hex SHA-256 of the loaded `Cadl.Autocad.Core.dll` assembly.
    pub worker_dll_sha256: String,
    /// Lowercase hex SHA-256 of the input working copy opened by the worker.
    pub input_drawing_sha256: String,
    /// Value of AutoCAD `DBMOD` at completion (`0` means unmodified for read-only jobs).
    pub dbmod: i32,
    /// Primary output filename relative to job directory, when produced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_file_name: Option<String>,
    /// Lowercase hex SHA-256 of the output artifact, when produced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_sha256: Option<String>,
    /// Optional relative JSONL step-delta trace filename (`ExecutePlanSteps`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_deltas_file: Option<String>,
    /// Non-fatal diagnostics captured during job execution.
    #[serde(default)]
    pub diagnostics: Vec<String>,
    /// Failure details when `status == ReceiptStatus::Failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<BridgeErrorDetailDto>,
}

impl JobReceiptDto {
    /// Validates receipt schema headers and required hash formats.
    pub fn validate(&self) -> Result<(), crate::BridgeError> {
        if self.schema != BRIDGE_RECEIPT_SCHEMA_ID {
            return Err(crate::BridgeError::SchemaMismatch {
                expected: BRIDGE_RECEIPT_SCHEMA_ID.to_owned(),
                found: self.schema.clone(),
            });
        }
        if !self.schema_version.starts_with("1.") {
            return Err(crate::BridgeError::InvalidField {
                detail: format!(
                    "unsupported receipt schema_version '{}'",
                    self.schema_version
                ),
            });
        }
        validate_safe_segment(&self.job_id, "job_id")?;
        if let Some(name) = &self.output_file_name {
            validate_safe_segment(name, "output_file_name")?;
        }
        if let Some(name) = &self.step_deltas_file {
            validate_safe_segment(name, "step_deltas_file")?;
        }
        if !is_valid_sha256(&self.worker_dll_sha256) {
            return Err(crate::BridgeError::InvalidField {
                detail: format!(
                    "invalid receipt worker_dll_sha256 '{}'",
                    self.worker_dll_sha256
                ),
            });
        }
        if !is_valid_sha256(&self.input_drawing_sha256) {
            return Err(crate::BridgeError::InvalidField {
                detail: format!(
                    "invalid receipt input_drawing_sha256 '{}'",
                    self.input_drawing_sha256
                ),
            });
        }
        if let Some(out_sha) = &self.output_sha256
            && !is_valid_sha256(out_sha)
        {
            return Err(crate::BridgeError::InvalidField {
                detail: format!("invalid receipt output_sha256 '{out_sha}'"),
            });
        }
        Ok(())
    }
}

/// Result of qualifying an `accoreconsole.exe` host against a `Cadl.Autocad.Core.dll` build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeQualificationDto {
    /// Schema identifier (`cadl.bridge.qualification`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Path to `accoreconsole.exe`.
    pub accore_executable: String,
    /// Verified host CLR target of `accoreconsole.exe`.
    pub host_clr: HostClrTarget,
    /// Path to `Cadl.Autocad.Core.dll`.
    pub worker_dll_path: String,
    /// Verified CLR target declared by the worker assembly's `.runtimeconfig.json`.
    pub worker_clr: HostClrTarget,
    /// Lowercase hex SHA-256 of `Cadl.Autocad.Core.dll`.
    pub worker_dll_sha256: String,
    /// `true` only when executable, DLL, matching CLR major versions, and hashes all passed.
    pub qualified: bool,
    /// Explanation when `qualified == false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Validates that `segment` is a safe single relative filename/identifier without traversal
/// or Windows/NTFS-illegal characters or reserved device stems.
pub fn validate_safe_segment(segment: &str, field: &str) -> Result<(), crate::BridgeError> {
    let stem = segment.split('.').next().unwrap_or("");
    let is_reserved_device = matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    let has_illegal_char = segment.chars().any(|c| {
        c.is_control() || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
    });
    let valid = !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.ends_with('.')
        && !has_illegal_char
        && !is_reserved_device
        && segment.trim() == segment;
    if !valid {
        return Err(crate::BridgeError::InvalidField {
            detail: format!("unsafe or empty single-segment {field} '{segment}'"),
        });
    }
    Ok(())
}

/// Validates that `worker_dll_path` is non-empty and free of control characters.
pub(crate) fn validate_worker_dll_path(path: &str) -> Result<(), crate::BridgeError> {
    if path.trim().is_empty() || path.chars().any(char::is_control) {
        return Err(crate::BridgeError::InvalidField {
            detail: "worker_dll_path must be non-empty and contain no control characters"
                .to_owned(),
        });
    }
    Ok(())
}
