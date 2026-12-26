//! Versioned public JSON contract DTOs for `cadl-log-parser`.
//!
//! Parser state-machine internals are never exposed in these serialisable contracts.

use cadl_ingest::{DetectedEncoding, LineEndingStyle};
use serde::{Deserialize, Serialize};

use crate::commands::CommandCategory;
use crate::input::ParsedInput;
use crate::{CommandOutcome, DiagnosticSeverity, EvidenceStatus, RecordKind};

/// Stable schema identifier for serialized parsed command-log transcripts.
pub const PARSER_SCHEMA_ID: &str = "cadl.log_parser.transcript";
/// Semantic version of [`ParsedLogDto`].
pub const PARSER_SCHEMA_VERSION: &str = "1.2.0";

fn default_cad_family() -> String {
    "autocad".to_owned()
}

/// Per-version verification status separating tested releases from broader target compatibility.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationStatusDto {
    /// Releases backed by passing golden captures (e.g. `["AutoCAD 2027 (R26.0)"]`).
    #[serde(default)]
    pub tested_versions: Vec<String>,
    /// Broader target releases not yet backed by real captures (e.g. `["AutoCAD 2024–2026"]`).
    #[serde(default)]
    pub untested_target_versions: Vec<String>,
    /// Fixture IDs backing `tested_versions`.
    #[serde(default)]
    pub fixture_ids: Vec<String>,
    /// Capture environment notes (GUI vs headless console, OS, locale).
    #[serde(default)]
    pub capture_notes: String,
}

impl VerificationStatusDto {
    /// Baseline verification metadata for the privacy-scrubbed AutoCAD 2027 `s01`–`s05` captures.
    #[must_use]
    pub fn autocad_2027_baseline() -> Self {
        Self {
            tested_versions: vec!["AutoCAD 2027 (R26.0, Windows, English)".to_owned()],
            untested_target_versions: vec![
                "AutoCAD 2024".to_owned(),
                "AutoCAD 2025".to_owned(),
                "AutoCAD 2026".to_owned(),
            ],
            fixture_ids: vec![
                "s01_autocad2027_2d_plate".to_owned(),
                "s02_modify_undo_recovery".to_owned(),
                "s03_layers_hatch_dims".to_owned(),
                "s04_blocks_and_gui_gaps".to_owned(),
                "s05_edge_cases_multiline".to_owned(),
            ],
            capture_notes: "Calibrated on s01/s04 desktop GUI (acad.exe) and s02/s03/s05 accoreconsole.exe captures; AutoCAD 2024–2026 captures pending.".to_owned(),
        }
    }

    /// Returns an explicitly unverified status (safe default for legacy JSON or new parsers).
    #[must_use]
    pub fn unverified() -> Self {
        Self::default()
    }

    /// Returns `true` when at least one release has passing golden capture evidence.
    #[must_use]
    pub fn is_verified(&self) -> bool {
        !self.tested_versions.is_empty()
    }
}

/// Versioned JSON output emitted by `cadl-log-parser`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedLogDto {
    /// Contract schema identifier (`cadl.log_parser.transcript`).
    pub schema: String,
    /// Contract schema version (`1.2.0`).
    pub schema_version: String,
    /// CAD family identifier produced by the [`crate::CommandLogParser`] adapter (e.g. `"autocad"`).
    #[serde(default = "default_cad_family")]
    pub cad_family: String,
    /// Per-version verification status separating tested captures from target compatibility claims.
    #[serde(default)]
    pub verification: VerificationStatusDto,
    /// Legacy alias retained for `1.0.0`/`1.1.0` consumers; `true` iff `verification.is_verified()`.
    pub autocad_2027_verified: bool,
    /// Explicit assumptions relied on by this parser version.
    pub format_assumptions: Vec<String>,
    /// Source log provenance metadata when parsed from an ingested log.
    pub source: Option<SourceLogDto>,
    /// Lossless, ordered line-by-line record stream.
    pub records: Vec<LogRecordDto>,
    /// Conservatively grouped command invocations spanning one or more source lines.
    pub command_blocks: Vec<CommandBlockDto>,
    /// Parser diagnostics highlighting unknown commands, ambiguities, or truncations.
    pub diagnostics: Vec<ParserDiagnosticDto>,
}

/// Source provenance copied from `cadl-ingest` metadata (omits raw bytes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceLogDto {
    /// Original source path or label.
    pub source_path: String,
    /// Base file name.
    pub file_name: String,
    /// Original byte length.
    pub byte_len: u64,
    /// Lowercase hex SHA-256 digest of the exact original bytes.
    pub sha256: String,
    /// Detected source encoding.
    pub encoding: Option<DetectedEncoding>,
    /// Detected source line-ending style.
    pub line_ending: Option<LineEndingStyle>,
    /// Total source line count.
    pub line_count: Option<usize>,
}

/// One parsed source line with exact raw text and traceability metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogRecordDto {
    /// 0-based record index matching the ordered source lines.
    pub record_index: usize,
    /// 1-based start line number in the original log.
    pub line_start: usize,
    /// 1-based inclusive end line number in the original log.
    pub line_end: usize,
    /// Original line content verbatim (without its line terminator).
    pub raw_text: String,
    /// Original line terminator (`"\r\n"`, `"\n"`, `"\r"`, or `""` at EOF without newline).
    pub line_ending: String,
    /// Deterministic record classification.
    pub kind: RecordKind,
    /// Epistemic confidence level for this classification.
    pub evidence: EvidenceStatus,
    /// Optional raw command token when the line starts a command.
    pub raw_command: Option<String>,
    /// Optional normalised canonical command name when applicable.
    pub normalized_command: Option<String>,
    /// Whether an alias was expanded to obtain `normalized_command`.
    pub alias_applied: bool,
    /// Whether the command exists in the active [`crate::CommandRegistry`].
    pub command_known: Option<bool>,
    /// Prompt text portion when `kind` is `Prompt`.
    pub prompt_text: Option<String>,
    /// Bracketed option keywords extracted from `prompt_text`.
    pub prompt_options: Vec<String>,
    /// Parsed inline or standalone input payload, when present.
    pub parsed_input: Option<ParsedInput>,
    /// Index of the owning command block in `command_blocks`, when reliably associated.
    pub command_block_index: Option<usize>,
    /// Human-readable reason when classification is `Uncertain` or `Inferred`.
    pub uncertainty_note: Option<String>,
}

/// One parsed input linked to its exact source line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputEntryDto {
    /// 1-based source line number containing this input.
    pub line_number: usize,
    /// Owning record index in `records`.
    pub record_index: usize,
    /// Whether input appeared inline after a prompt colon or on its own line.
    pub inline: bool,
    /// Structured input value preserving raw text.
    pub input: ParsedInput,
}

/// Conservative grouping of a command invocation and its subsequent prompt/response records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandBlockDto {
    /// 0-based command block index in sequence order.
    pub block_index: usize,
    /// 1-based starting line number.
    pub line_start: usize,
    /// 1-based inclusive ending line number.
    pub line_end: usize,
    /// Original command token verbatim (none for empty repeat marker).
    pub raw_command: Option<String>,
    /// Normalised command name (or referenced prior command for inferred repeat).
    pub normalized_command: Option<String>,
    /// Functional command category.
    pub command_category: CommandCategory,
    /// Whether an alias was expanded.
    pub alias_applied: bool,
    /// Whether the command exists in the active registry.
    pub command_known: bool,
    /// Whether this block represents an inferred repeat of the preceding command (empty Enter).
    pub is_repeat: bool,
    /// Outcome deduced strictly from available log lines.
    pub outcome: CommandOutcome,
    /// Epistemic confidence level for this block's boundary and identity.
    pub evidence: EvidenceStatus,
    /// Exact indices into `records` belonging to this block (in order).
    pub record_indices: Vec<usize>,
    /// Ordered inputs associated with this command block.
    pub inputs: Vec<InputEntryDto>,
    /// Non-destructive filter marker (record is never deleted from `records` or `command_blocks`).
    pub filtered: bool,
    /// Reason this block was marked `filtered`, when applicable.
    pub filter_reason: Option<String>,
}

/// Diagnostic note produced while parsing the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParserDiagnosticDto {
    /// Severity level.
    pub severity: DiagnosticSeverity,
    /// Stable diagnostic code.
    pub code: String,
    /// 1-based source line number where the condition occurred, when applicable.
    pub line_number: Option<usize>,
    /// Human-readable explanation.
    pub message: String,
}
