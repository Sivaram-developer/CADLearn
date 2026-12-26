//! CADL Layer 2: Deterministic AutoCAD command-log parsing and normalisation.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Consume ingested `.LOG` content from `cadl-ingest` (or raw `&str` for testing) without
//!   discarding or altering original source text.
//! - Classify lines conservatively into commands, inferred repeats, prompts, responses,
//!   cancellations, status/error echoes, blank lines, headers, and ambiguous lines.
//! - Normalise recognised command aliases (and leading `_`/`.`/`-` prefixes) via an extensible
//!   [`CommandRegistry`] while preserving exact raw command tokens.
//! - Parse multiline commands, inline/next-line inputs, coordinates, and finite numeric values.
//! - Attach 1-based line references, verbatim raw text, and explicit [`EvidenceStatus`] tags to
//!   every record and command block.
//!
//! # Verification Status
//! Calibrated and verified against five privacy-scrubbed genuine Autodesk AutoCAD 2027 (`R26.0`,
//! English, Windows) `LOGFILEON` captures (`s01`–`s05`: GUI `acad.exe` and `accoreconsole.exe`).
//! AutoCAD 2024–2026 remain untested target releases (`pending_capture` in
//! `tests/fixtures/sessions/manifest.json`).
//!
//! # Non-Responsibilities
//! This layer does **not** parse DXF geometry, correlate commands to entities, infer design
//! intent, reconstruct missing operations, or invoke AI models.

mod commands;
pub mod dto;
mod input;

use std::collections::BTreeSet;

use cadl_ingest::IngestedLog;
use serde::{Deserialize, Serialize};

pub use commands::{CommandCategory, CommandDef, CommandRegistry, CommandResolution};
pub use dto::{
    CommandBlockDto, InputEntryDto, LogRecordDto, PARSER_SCHEMA_ID, PARSER_SCHEMA_VERSION,
    ParsedLogDto, ParserDiagnosticDto, SourceLogDto, VerificationStatusDto,
};
pub use input::{CoordinateInput, ParsedInput};

/// CAD-neutral command-log parser adapter boundary mirroring `cadl_analysis::DxfAnalyzer`.
///
/// New CAD applications (e.g. BricsCAD, ZWCAD, FreeCAD) implement this trait and emit the
/// common [`ParsedLogDto`] contract so `cadl-reconstruct` and `cadl-docgen` need no redesign.
pub trait CommandLogParser {
    /// Stable identifier for this parser adapter (e.g. `"autocad-logfileon"`).
    fn parser_id(&self) -> &'static str;

    /// Target CAD application family (e.g. `"autocad"`).
    fn cad_family(&self) -> &'static str;

    /// Parses an ingested command log into a deterministic [`ParsedLogDto`].
    fn parse(&self, log: &IngestedLog, options: &ParserOptions) -> ParsedLogDto;
}

/// Default Autodesk AutoCAD `LOGFILEON` (Windows, English) parser adapter.
#[derive(Debug, Default, Clone, Copy)]
pub struct AutoCadLogParser;

impl CommandLogParser for AutoCadLogParser {
    fn parser_id(&self) -> &'static str {
        "autocad-logfileon"
    }

    fn cad_family(&self) -> &'static str {
        "autocad"
    }

    fn parse(&self, log: &IngestedLog, options: &ParserOptions) -> ParsedLogDto {
        parse_ingested_log(log, options).into_dto()
    }
}

/// Explicit format assumptions published inside every [`ParsedLogDto`].
pub const FORMAT_ASSUMPTIONS: &[&str] = &[
    "Calibrated and verified against five genuine Autodesk AutoCAD 2027 (R26.0, English, Windows) LOGFILEON captures ('s01'–'s05', GUI acad.exe and accoreconsole.exe). AutoCAD 2024–2026 captures are pending.",
    "Assumes English AutoCAD command-line prompts without non-English localisation or custom acad.pgp alias overrides.",
    "Empty 'Command:' lines followed by an echoed command name (AutoCAD 2027 repeat format) are observed repeats; empty 'Command:' lines followed directly by prompts are inferred repeats.",
    "Standard LOGFILEON transcripts lack timestamps, mouse picks, selection-set entity handles, and many GUI dialog inputs; absent evidence is preserved as uncertainty.",
];

/// Severity level for parser diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    /// Informational observation.
    Info,
    /// Ambiguity, unknown command, or truncation requiring downstream caution.
    Warning,
}

/// Classification of a single raw line in an AutoCAD command log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    /// Empty or whitespace-only line (preserved verbatim).
    Blank,
    /// Log session banner or startup/loading notice.
    BannerOrHeader,
    /// Line invoking a command via an explicit `Command:` prefix.
    CommandInvocation,
    /// Empty `Command:` line inferred to repeat the preceding command.
    CommandRepeat,
    /// AutoCAD prompt line (optionally carrying an inline user response after `:`).
    Prompt,
    /// Standalone user response line associated with the immediately preceding prompt.
    Response,
    /// Explicit cancellation echo (e.g. `*Cancel*`).
    Cancellation,
    /// Non-error informational status line echoed by AutoCAD.
    StatusMessage,
    /// Recognised command-line error echo (e.g. `Unknown command "..."`).
    ErrorMessage,
    /// Line that cannot be classified reliably from available text evidence.
    Ambiguous,
}

/// Epistemic status distinguishing observed syntax from rule-based inference or uncertainty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    /// Directly evidenced by explicit syntax present in the raw log text.
    Observed,
    /// Derived deterministically via convention/heuristic (e.g. alias mapping or prompt pairing).
    Inferred,
    /// Ambiguous, unknown, incomplete, or truncated; requires human or geometry confirmation.
    Uncertain,
}

/// Outcome of a grouped command block based strictly on log evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandOutcome {
    /// Command reached a clean boundary (next command, idle `Command:`, or expected exit).
    CompletedOrEnded,
    /// Command was cancelled explicitly (e.g. `*Cancel*`).
    Cancelled,
    /// An error echo was recorded during the command.
    ErrorReported,
    /// Log ended before the active command or prompt completed.
    Truncated,
    /// Outcome cannot be determined reliably from the log.
    Uncertain,
}

/// Non-destructive configurable filter rules for command blocks.
///
/// Filtered commands are **never** removed from `records` or `command_blocks`; they are tagged
/// with `filtered: true` and `filter_reason` so source provenance remains intact.
#[derive(Debug, Clone, Default)]
pub struct FilterConfig {
    /// Canonical uppercase command names to mark as filtered (when not overridden by `include`).
    pub exclude_commands: BTreeSet<String>,
    /// Canonical uppercase command names explicitly kept unfiltered even if in `exclude_commands`.
    pub include_commands: BTreeSet<String>,
}

impl FilterConfig {
    /// Leaves every command unfiltered.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Typical non-instructional navigation and housekeeping commands.
    #[must_use]
    pub fn default_navigation_and_system() -> Self {
        let mut exclude = BTreeSet::new();
        for name in [
            "ZOOM",
            "PAN",
            "REGEN",
            "REGENALL",
            "REDRAW",
            "VIEW",
            "SAVE",
            "QSAVE",
            "SAVEAS",
            "LOGFILEON",
            "LOGFILEOFF",
            "LOGFILENAME",
            "SCRIPT",
        ] {
            exclude.insert(name.to_owned());
        }
        Self {
            exclude_commands: exclude,
            include_commands: BTreeSet::new(),
        }
    }

    fn filter_reason(&self, normalized_command: Option<&str>) -> Option<String> {
        let cmd = normalized_command?;
        if self.include_commands.contains(cmd) {
            return None;
        }
        if self.exclude_commands.contains(cmd) {
            return Some("configured_filter_rule".to_owned());
        }
        None
    }
}

/// Configuration for [`parse_command_log`] and [`parse_ingested_log`].
#[derive(Debug, Clone, Default)]
pub struct ParserOptions {
    /// Extensible command and alias registry.
    pub registry: CommandRegistry,
    /// Non-destructive command filter rules.
    pub filter: FilterConfig,
}

/// Parsed representation of a command log retaining lossless line-by-line provenance.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedLog {
    dto: ParsedLogDto,
}

impl ParsedLog {
    /// Borrows the versioned public contract DTO.
    #[must_use]
    pub fn as_dto(&self) -> &ParsedLogDto {
        &self.dto
    }

    /// Consumes this wrapper and returns the versioned DTO.
    #[must_use]
    pub fn into_dto(self) -> ParsedLogDto {
        self.dto
    }

    /// Serialises the parsed transcript as pretty-printed versioned JSON.
    ///
    /// # Errors
    /// Returns [`serde_json::Error`] only if serialization fails.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&self.dto)
    }

    /// Reconstructs the exact original text by concatenating each record's `raw_text` and
    /// `line_ending`, verifying lossless line preservation.
    #[must_use]
    pub fn reconstruct_raw_text(&self) -> String {
        let mut out = String::new();
        for rec in &self.dto.records {
            out.push_str(&rec.raw_text);
            out.push_str(&rec.line_ending);
        }
        out
    }
}

/// Parses an ingested command log from `cadl-ingest`, preserving source provenance metadata.
#[must_use]
pub fn parse_ingested_log(log: &IngestedLog, options: &ParserOptions) -> ParsedLog {
    let meta = log.metadata();
    let source = Some(SourceLogDto {
        source_path: meta.source_path.clone(),
        file_name: meta.file_name.clone(),
        byte_len: meta.byte_len,
        sha256: meta.sha256.clone(),
        encoding: meta.encoding,
        line_ending: meta.line_ending,
        line_count: meta.line_count,
    });
    parse_internal(log.decoded_text(), source, options)
}

/// Parses raw decoded command-log text into a lossless, traceable [`ParsedLog`].
#[must_use]
pub fn parse_command_log(text: &str, options: &ParserOptions) -> ParsedLog {
    parse_internal(text, None, options)
}

struct RawLine<'a> {
    line_number: usize,
    text: &'a str,
    ending: &'a str,
}

fn split_lines_lossless(input: &str) -> Vec<RawLine<'_>> {
    let mut lines = Vec::new();
    let bytes = input.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut line_number = 1usize;

    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                let end = if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    i + 2
                } else {
                    i + 1
                };
                lines.push(RawLine {
                    line_number,
                    text: &input[start..i],
                    ending: &input[i..end],
                });
                line_number += 1;
                start = end;
                i = end;
            }
            b'\n' => {
                lines.push(RawLine {
                    line_number,
                    text: &input[start..i],
                    ending: &input[i..=i],
                });
                line_number += 1;
                start = i + 1;
                i += 1;
            }
            _ => i += 1,
        }
    }

    if start < bytes.len() {
        lines.push(RawLine {
            line_number,
            text: &input[start..],
            ending: "",
        });
    }
    lines
}

struct ParserState<'a> {
    options: &'a ParserOptions,
    records: Vec<LogRecordDto>,
    blocks: Vec<CommandBlockDto>,
    diagnostics: Vec<ParserDiagnosticDto>,
    active_block: Option<usize>,
    last_command: Option<String>,
    last_category: CommandCategory,
    awaiting_response: bool,
    awaiting_free_text: bool,
    active_prompt_options: Vec<String>,
    skip_repeat_echo_pos: Option<usize>,
}

struct BlockStart {
    record_index: usize,
    line_number: usize,
    raw_command: Option<String>,
    normalized_command: Option<String>,
    category: CommandCategory,
    alias_applied: bool,
    command_known: bool,
    is_repeat: bool,
    evidence: EvidenceStatus,
}

impl<'a> ParserState<'a> {
    fn new(options: &'a ParserOptions) -> Self {
        Self {
            options,
            records: Vec::new(),
            blocks: Vec::new(),
            diagnostics: Vec::new(),
            active_block: None,
            last_command: None,
            last_category: CommandCategory::Unknown,
            awaiting_response: false,
            awaiting_free_text: false,
            active_prompt_options: Vec::new(),
            skip_repeat_echo_pos: None,
        }
    }

    fn diag(
        &mut self,
        severity: DiagnosticSeverity,
        code: &str,
        line_number: Option<usize>,
        message: impl Into<String>,
    ) {
        self.diagnostics.push(ParserDiagnosticDto {
            severity,
            code: code.to_owned(),
            line_number,
            message: message.into(),
        });
    }

    fn close_active_block(&mut self, default_outcome: CommandOutcome, end_line: Option<usize>) {
        if let Some(idx) = self.active_block.take() {
            let block = &mut self.blocks[idx];
            if let Some(line) = end_line {
                block.line_end = block.line_end.max(line);
            }
            if block.outcome == CommandOutcome::Uncertain {
                block.outcome = default_outcome;
            }
        }
        self.awaiting_response = false;
        self.awaiting_free_text = false;
        self.active_prompt_options.clear();
    }

    fn attach_record_to_active(&mut self, record_index: usize, line_number: usize) {
        if let Some(idx) = self.active_block {
            self.records[record_index].command_block_index = Some(idx);
            let block = &mut self.blocks[idx];
            block.line_end = block.line_end.max(line_number);
            block.record_indices.push(record_index);
        }
    }

    fn push_input_to_active(
        &mut self,
        record_index: usize,
        line_number: usize,
        inline: bool,
        parsed: ParsedInput,
    ) {
        if let Some(idx) = self.active_block {
            self.blocks[idx].inputs.push(InputEntryDto {
                line_number,
                record_index,
                inline,
                input: parsed,
            });
        }
    }

    fn start_block(&mut self, start: BlockStart) {
        let block_index = self.blocks.len();
        let filter_reason = self
            .options
            .filter
            .filter_reason(start.normalized_command.as_deref());
        let filtered = filter_reason.is_some();
        self.blocks.push(CommandBlockDto {
            block_index,
            line_start: start.line_number,
            line_end: start.line_number,
            raw_command: start.raw_command,
            normalized_command: start.normalized_command.clone(),
            command_category: start.category,
            alias_applied: start.alias_applied,
            command_known: start.command_known,
            is_repeat: start.is_repeat,
            outcome: CommandOutcome::Uncertain,
            evidence: start.evidence,
            record_indices: vec![start.record_index],
            inputs: Vec::new(),
            filtered,
            filter_reason,
        });
        self.records[start.record_index].command_block_index = Some(block_index);
        self.active_block = Some(block_index);
        if let Some(cmd) = start.normalized_command {
            self.last_command = Some(cmd);
            self.last_category = start.category;
        }
    }
}

fn parse_internal(text: &str, source: Option<SourceLogDto>, options: &ParserOptions) -> ParsedLog {
    let raw_lines = split_lines_lossless(text);
    let mut state = ParserState::new(options);

    if raw_lines.is_empty() {
        state.diag(
            DiagnosticSeverity::Warning,
            "EMPTY_LOG_CONTENT",
            None,
            "Command log text is empty; zero records produced.",
        );
    }

    for (pos, line) in raw_lines.iter().enumerate() {
        let record_index = state.records.len();
        let trimmed = line.text.trim();

        // 0. Echoed command name on the line immediately following an empty `Command:` repeat.
        if state.skip_repeat_echo_pos == Some(pos) {
            state.skip_repeat_echo_pos = None;
            let rec = base_record(
                record_index,
                line,
                RecordKind::StatusMessage,
                EvidenceStatus::Observed,
                Some("AutoCAD echoed repeated command name following empty 'Command:'.".to_owned()),
            );
            state.records.push(rec);
            state.attach_record_to_active(record_index, line.line_number);
            continue;
        }

        // 1. Blank line (preserved verbatim).
        if trimmed.is_empty() {
            let mut note = None;
            let mut parsed_input = None;
            if state.awaiting_response && state.active_block.is_some() {
                note = Some(
                    "Blank line occurred while a prompt was active; may represent pressing Enter or formatting whitespace."
                        .to_owned(),
                );
                parsed_input = Some(ParsedInput::EmptyEnter {
                    raw: line.text.to_owned(),
                });
            }
            state.records.push(base_record(
                record_index,
                line,
                RecordKind::Blank,
                EvidenceStatus::Observed,
                note,
            ));
            state.records[record_index].parsed_input = parsed_input.clone();
            if let Some(inp) = parsed_input {
                state.attach_record_to_active(record_index, line.line_number);
                state.push_input_to_active(record_index, line.line_number, false, inp);
                state.awaiting_response = false;
                state.awaiting_free_text = false;
                state.active_prompt_options.clear();
            }
            continue;
        }

        // 2. Explicit `Command:` line.
        if let Some(after_cmd) = strip_command_prefix(trimmed) {
            let rest = after_cmd.trim();
            if rest.is_empty() {
                // Distinguish an idle boundary `Command:` from a repeat.
                // AutoCAD 2027 echoes the repeated command name on the next non-blank line
                // (`Command: \r\nFILLET`), whereas some logs jump straight to prompts.
                let next_non_blank = raw_lines[pos + 1..]
                    .iter()
                    .enumerate()
                    .find(|(_, l)| !l.text.trim().is_empty())
                    .map(|(off, l)| (pos + 1 + off, l));

                if let Some((next_pos, next_line)) = next_non_blank {
                    let nt = next_line.text.trim();
                    let is_single_token = !nt.contains(char::is_whitespace)
                        && strip_command_prefix(nt).is_none()
                        && !is_banner_line(nt)
                        && !is_status_line(nt)
                        && !is_error_line(nt)
                        && !input::is_cancellation_line(nt)
                        && split_prompt_line(nt).is_none();
                    if is_single_token {
                        let res = options.registry.resolve(nt);
                        let matches_last = state
                            .last_command
                            .as_deref()
                            .is_some_and(|last| last.eq_ignore_ascii_case(&res.normalized_name));
                        if res.known || matches_last {
                            state.close_active_block(CommandOutcome::CompletedOrEnded, None);
                            let note = format!(
                                "Empty 'Command:' followed by echoed command '{}' on line {}; observed command repeat.",
                                nt, next_line.line_number
                            );
                            let mut rec = base_record(
                                record_index,
                                line,
                                RecordKind::CommandRepeat,
                                EvidenceStatus::Observed,
                                Some(note),
                            );
                            rec.raw_command = Some(res.raw_token.clone());
                            rec.normalized_command = Some(res.normalized_name.clone());
                            rec.alias_applied = res.alias_applied;
                            rec.command_known = Some(res.known);
                            state.records.push(rec);
                            state.start_block(BlockStart {
                                record_index,
                                line_number: line.line_number,
                                raw_command: Some(res.raw_token),
                                normalized_command: Some(res.normalized_name),
                                category: res.category,
                                alias_applied: res.alias_applied,
                                command_known: res.known,
                                is_repeat: true,
                                evidence: EvidenceStatus::Observed,
                            });
                            state.skip_repeat_echo_pos = Some(next_pos);
                            continue;
                        }
                    }
                }

                let looks_like_repeat = next_non_blank.is_some_and(|(_, next)| {
                    let nt = next.text.trim();
                    strip_command_prefix(nt).is_none()
                        && !is_banner_line(nt)
                        && !is_status_line(nt)
                        && !input::is_cancellation_line(nt)
                        && (split_prompt_line(nt).is_some() || is_error_line(nt))
                });
                if looks_like_repeat {
                    state.close_active_block(CommandOutcome::CompletedOrEnded, None);
                    let prev = state.last_command.clone();
                    let note = match &prev {
                        Some(p) => format!(
                            "Empty 'Command:' followed by prompt activity; inferred as repeat of previous command '{p}'."
                        ),
                        None => "Empty 'Command:' followed by prompt activity, but no prior command exists to infer a repeat.".to_owned(),
                    };
                    let evidence = if prev.is_some() {
                        EvidenceStatus::Inferred
                    } else {
                        EvidenceStatus::Uncertain
                    };
                    let cat = if prev.is_some() {
                        state.last_category
                    } else {
                        CommandCategory::Unknown
                    };
                    let known = prev.is_some();
                    state.records.push(base_record(
                        record_index,
                        line,
                        RecordKind::CommandRepeat,
                        evidence,
                        Some(note.clone()),
                    ));
                    state.records[record_index].normalized_command = prev.clone();
                    state.records[record_index].command_known = prev.as_ref().map(|_| true);
                    state.start_block(BlockStart {
                        record_index,
                        line_number: line.line_number,
                        raw_command: None,
                        normalized_command: prev,
                        category: cat,
                        alias_applied: false,
                        command_known: known,
                        is_repeat: true,
                        evidence,
                    });
                    state.diag(
                        DiagnosticSeverity::Warning,
                        "INFERRED_COMMAND_REPEAT",
                        Some(line.line_number),
                        note,
                    );
                } else {
                    state.close_active_block(CommandOutcome::CompletedOrEnded, None);
                    state.records.push(base_record(
                        record_index,
                        line,
                        RecordKind::Prompt,
                        EvidenceStatus::Observed,
                        Some(
                            "Idle 'Command:' prompt with no command echoed on this line."
                                .to_owned(),
                        ),
                    ));
                    state.records[record_index].prompt_text = Some("Command:".to_owned());
                }
                continue;
            }

            // Idle command-line cancel (`Command: *Cancel*`) is a cancellation, not a command.
            if input::is_cancellation_line(rest) {
                let mut rec = base_record(
                    record_index,
                    line,
                    RecordKind::Cancellation,
                    EvidenceStatus::Observed,
                    Some("Explicit cancellation echoed at the Command prompt.".to_owned()),
                );
                rec.parsed_input = Some(ParsedInput::Cancellation {
                    raw: rest.to_owned(),
                });
                state.records.push(rec);
                if let Some(idx) = state.active_block {
                    state.attach_record_to_active(record_index, line.line_number);
                    state.blocks[idx].outcome = CommandOutcome::Cancelled;
                    state.close_active_block(CommandOutcome::Cancelled, Some(line.line_number));
                }
                continue;
            }

            // Close any previous open command block before starting the new one.
            state.close_active_block(CommandOutcome::CompletedOrEnded, None);

            // Split first token as command, preserve any inline remainder as inferred argument text.
            let (raw_token, inline_rest) = match rest.split_once(char::is_whitespace) {
                Some((tok, rem)) => (tok, Some(rem.trim()).filter(|s| !s.is_empty())),
                None => (rest, None),
            };
            let res = options.registry.resolve(raw_token);
            let evidence = if !res.known {
                EvidenceStatus::Uncertain
            } else if res.alias_applied || res.prefix_stripped || inline_rest.is_some() {
                EvidenceStatus::Inferred
            } else {
                EvidenceStatus::Observed
            };
            let mut note_parts = Vec::new();
            if res.alias_applied {
                note_parts.push(format!(
                    "Alias '{}' normalised to '{}' using active command registry.",
                    res.raw_token, res.normalized_name
                ));
            }
            if res.prefix_stripped {
                note_parts.push(format!(
                    "Leading AutoCAD command prefix stripped from '{}' during lookup.",
                    res.raw_token
                ));
            }
            if !res.known {
                note_parts.push(format!(
                    "Command '{}' is not in the active registry; preserved verbatim.",
                    res.raw_token
                ));
            }
            let inline_parsed = inline_rest.map(|rem| {
                note_parts.push(
                    "Additional tokens followed the command name on the same line; parsed conservatively as inline input."
                        .to_owned(),
                );
                input::parse_input(rem, &[])
            });
            let note = (!note_parts.is_empty()).then(|| note_parts.join(" "));
            let mut rec = base_record(
                record_index,
                line,
                RecordKind::CommandInvocation,
                evidence,
                note,
            );
            rec.raw_command = Some(res.raw_token.clone());
            rec.normalized_command = Some(res.normalized_name.clone());
            rec.alias_applied = res.alias_applied;
            rec.command_known = Some(res.known);
            rec.parsed_input = inline_parsed.clone();
            state.records.push(rec);

            state.start_block(BlockStart {
                record_index,
                line_number: line.line_number,
                raw_command: Some(res.raw_token.clone()),
                normalized_command: Some(res.normalized_name.clone()),
                category: res.category,
                alias_applied: res.alias_applied,
                command_known: res.known,
                is_repeat: false,
                evidence,
            });
            if let Some(inp) = inline_parsed {
                state.push_input_to_active(record_index, line.line_number, true, inp);
            }
            if !res.known {
                state.diag(
                    DiagnosticSeverity::Warning,
                    "UNKNOWN_COMMAND",
                    Some(line.line_number),
                    format!(
                        "Unrecognised command token '{}' recorded verbatim.",
                        res.raw_token
                    ),
                );
            }
            continue;
        }

        // 3. Cancellation line (`*Cancel*`, `<Esc>`, ...). Bare `"cancel"` is treated as literal
        //    response text when awaiting free-form text (e.g. after `Enter text:`).
        let is_cancel_line = if state.awaiting_response && state.awaiting_free_text {
            input::is_explicit_cancellation_line(trimmed)
        } else {
            input::is_cancellation_line(trimmed)
        };
        if is_cancel_line {
            let mut rec = base_record(
                record_index,
                line,
                RecordKind::Cancellation,
                EvidenceStatus::Observed,
                None,
            );
            rec.parsed_input = Some(ParsedInput::Cancellation {
                raw: line.text.to_owned(),
            });
            state.records.push(rec);
            if let Some(idx) = state.active_block {
                state.attach_record_to_active(record_index, line.line_number);
                state.blocks[idx].outcome = CommandOutcome::Cancelled;
                state.close_active_block(CommandOutcome::Cancelled, Some(line.line_number));
            } else {
                state.awaiting_response = false;
                state.awaiting_free_text = false;
                state.active_prompt_options.clear();
            }
            continue;
        }

        // 4. Recognised error echo (bypassed when awaiting free-form text response).
        if !(state.awaiting_response && state.awaiting_free_text) && is_error_line(trimmed) {
            let rec = base_record(
                record_index,
                line,
                RecordKind::ErrorMessage,
                EvidenceStatus::Observed,
                None,
            );
            state.records.push(rec);
            if let Some(idx) = state.active_block {
                state.attach_record_to_active(record_index, line.line_number);
                state.blocks[idx].outcome = CommandOutcome::ErrorReported;
                state.awaiting_response = false;
                state.awaiting_free_text = false;
                state.active_prompt_options.clear();
            }
            state.diag(
                DiagnosticSeverity::Warning,
                "COMMAND_ERROR_ECHO",
                Some(line.line_number),
                format!("Error message observed in command log: {trimmed}"),
            );
            continue;
        }

        // 5. Log banner / header echo.
        if is_banner_line(trimmed) {
            state.records.push(base_record(
                record_index,
                line,
                RecordKind::BannerOrHeader,
                EvidenceStatus::Observed,
                None,
            ));
            continue;
        }

        // 6a. First line of a wrapped two-line AutoCAD prompt (e.g. `Specify ... or ` followed by `[...]: ...`).
        if !state.awaiting_response
            && starts_like_wrapped_prompt(trimmed)
            && raw_lines.get(pos + 1).is_some_and(|next| {
                next.text.trim_start().starts_with('[')
                    && split_prompt_line(next.text.trim()).is_some()
            })
        {
            let mut rec = base_record(
                record_index,
                line,
                RecordKind::Prompt,
                EvidenceStatus::Observed,
                None,
            );
            rec.prompt_text = Some(trimmed.to_owned());
            state.records.push(rec);
            if state.active_block.is_some() {
                state.attach_record_to_active(record_index, line.line_number);
            }
            continue;
        }

        // 6. Prompt line (with optional inline user response; bypassed when awaiting free-form text).
        if !(state.awaiting_response && state.awaiting_free_text)
            && let Some((prompt_text, inline_resp)) = split_prompt_line(trimmed)
        {
            let prompt_options = input::extract_prompt_options(prompt_text);
            let free_text_prompt = is_free_text_prompt(prompt_text);
            let parsed_inline = inline_resp
                .map(|resp| input::parse_input_with_mode(resp, &prompt_options, !free_text_prompt));
            let has_block = state.active_block.is_some();
            let evidence = if !has_block {
                EvidenceStatus::Uncertain
            } else if parsed_inline.is_some() {
                EvidenceStatus::Inferred
            } else {
                EvidenceStatus::Observed
            };
            let note = if !has_block {
                Some("Prompt appeared with no preceding active command in the log; possible mid-session log start.".to_owned())
            } else {
                None
            };
            let mut rec = base_record(record_index, line, RecordKind::Prompt, evidence, note);
            rec.prompt_text = Some(prompt_text.to_owned());
            rec.prompt_options = prompt_options.clone();
            rec.parsed_input = parsed_inline.clone();
            state.records.push(rec);

            if has_block {
                state.attach_record_to_active(record_index, line.line_number);
                if let Some(inp) = parsed_inline {
                    let is_cancel = matches!(inp, ParsedInput::Cancellation { .. });
                    state.push_input_to_active(record_index, line.line_number, true, inp);
                    state.awaiting_response = false;
                    state.awaiting_free_text = false;
                    state.active_prompt_options.clear();
                    if is_cancel && let Some(idx) = state.active_block {
                        state.blocks[idx].outcome = CommandOutcome::Cancelled;
                        state.close_active_block(CommandOutcome::Cancelled, Some(line.line_number));
                    }
                } else {
                    state.awaiting_response = true;
                    state.awaiting_free_text = free_text_prompt;
                    state.active_prompt_options = prompt_options;
                }
            } else {
                state.awaiting_response = parsed_inline.is_none();
                state.awaiting_free_text = parsed_inline.is_none() && free_text_prompt;
                state.active_prompt_options = prompt_options;
                state.diag(
                    DiagnosticSeverity::Warning,
                    "ORPHAN_PROMPT",
                    Some(line.line_number),
                    "Prompt appeared without a preceding 'Command:' block.",
                );
            }
            continue;
        }

        // 7. Informational status message (only when not expecting a free-text prompt answer).
        let active_cmd_name = state
            .active_block
            .and_then(|idx| state.blocks[idx].normalized_command.as_deref());
        let is_contextual_status = !state.awaiting_response
            && is_contextual_command_output(active_cmd_name, trimmed, options);
        if !state.awaiting_response && (is_status_line(trimmed) || is_contextual_status) {
            let rec = base_record(
                record_index,
                line,
                RecordKind::StatusMessage,
                EvidenceStatus::Observed,
                None,
            );
            state.records.push(rec);
            if state.active_block.is_some() {
                state.attach_record_to_active(record_index, line.line_number);
            }
            continue;
        }

        // 8. Standalone response immediately after an open prompt.
        if state.awaiting_response {
            let parsed = input::parse_input_with_mode(
                line.text,
                &state.active_prompt_options,
                !state.awaiting_free_text,
            );
            let has_block = state.active_block.is_some();
            let note = Some(if has_block {
                "Response line associated with the preceding active prompt by sequence order."
                    .to_owned()
            } else {
                "Response followed an orphan prompt with no owning command block.".to_owned()
            });
            let evidence = if has_block {
                EvidenceStatus::Inferred
            } else {
                EvidenceStatus::Uncertain
            };
            let mut rec = base_record(record_index, line, RecordKind::Response, evidence, note);
            rec.parsed_input = Some(parsed.clone());
            state.records.push(rec);
            if has_block {
                state.attach_record_to_active(record_index, line.line_number);
                state.push_input_to_active(record_index, line.line_number, false, parsed);
            }
            state.awaiting_response = false;
            state.awaiting_free_text = false;
            state.active_prompt_options.clear();
            continue;
        }

        // 9. Anything remaining is explicitly marked `Ambiguous` (never forced or dropped).
        let rec = base_record(
            record_index,
            line,
            RecordKind::Ambiguous,
            EvidenceStatus::Uncertain,
            Some(
                "Line did not match known command, prompt, cancellation, status, or error syntax."
                    .to_owned(),
            ),
        );
        state.records.push(rec);
        if state.active_block.is_some() {
            state.attach_record_to_active(record_index, line.line_number);
        }
        state.diag(
            DiagnosticSeverity::Warning,
            "AMBIGUOUS_LINE",
            Some(line.line_number),
            "Line could not be classified reliably and was preserved as ambiguous.",
        );
    }

    // Finalise any command block still open at EOF.
    if let Some(idx) = state.active_block.take() {
        let block = &mut state.blocks[idx];
        let is_session_closer = matches!(
            block.normalized_command.as_deref(),
            Some("LOGFILEOFF" | "EXIT" | "QUIT" | "CLOSE" | "QSAVE" | "SAVE" | "DXFOUT")
        );
        if block.outcome == CommandOutcome::Uncertain {
            if state.awaiting_response {
                block.outcome = CommandOutcome::Truncated;
                block.evidence = EvidenceStatus::Uncertain;
                let line_end = block.line_end;
                state.diag(
                    DiagnosticSeverity::Warning,
                    "TRUNCATED_COMMAND",
                    Some(line_end),
                    "Log ended while a command prompt was awaiting input.",
                );
            } else if is_session_closer {
                block.outcome = CommandOutcome::CompletedOrEnded;
            } else if block.inputs.is_empty() {
                block.outcome = CommandOutcome::Truncated;
                block.evidence = EvidenceStatus::Uncertain;
                let line_end = block.line_end;
                state.diag(
                    DiagnosticSeverity::Warning,
                    "TRUNCATED_COMMAND",
                    Some(line_end),
                    "Log ended immediately after a command invocation without closing prompt or input.",
                );
            } else {
                block.outcome = CommandOutcome::Uncertain;
                let line_end = block.line_end;
                state.diag(
                    DiagnosticSeverity::Warning,
                    "UNTERMINATED_COMMAND",
                    Some(line_end),
                    "Log ended without an explicit idle 'Command:' boundary; completion is uncertain.",
                );
            }
        }
    }

    let verification = VerificationStatusDto::autocad_2027_baseline();
    ParsedLog {
        dto: ParsedLogDto {
            schema: PARSER_SCHEMA_ID.to_owned(),
            schema_version: PARSER_SCHEMA_VERSION.to_owned(),
            cad_family: "autocad".to_owned(),
            autocad_2027_verified: verification.is_verified(),
            verification,
            format_assumptions: FORMAT_ASSUMPTIONS.iter().map(|s| (*s).to_owned()).collect(),
            source,
            records: state.records,
            command_blocks: state.blocks,
            diagnostics: state.diagnostics,
        },
    }
}

fn base_record(
    record_index: usize,
    line: &RawLine<'_>,
    kind: RecordKind,
    evidence: EvidenceStatus,
    uncertainty_note: Option<String>,
) -> LogRecordDto {
    LogRecordDto {
        record_index,
        line_start: line.line_number,
        line_end: line.line_number,
        raw_text: line.text.to_owned(),
        line_ending: line.ending.to_owned(),
        kind,
        evidence,
        raw_command: None,
        normalized_command: None,
        alias_applied: false,
        command_known: None,
        prompt_text: None,
        prompt_options: Vec::new(),
        parsed_input: None,
        command_block_index: None,
        uncertainty_note,
    }
}

fn strip_command_prefix(trimmed: &str) -> Option<&str> {
    trimmed.strip_prefix("Command:")
}

fn is_banner_line(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    (lower.starts_with('[') && lower.contains("autocad") && lower.contains(']'))
        || lower.starts_with("opening an autocad")
        || lower.starts_with("autocad menu utilities loaded")
        || lower.starts_with("customization file loaded")
        || lower.starts_with("log file opened")
        || lower.starts_with("log file closed")
}

fn is_error_line(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("unknown command")
        || lower.starts_with("*invalid")
        || lower.starts_with("invalid input")
        || lower.starts_with("invalid point")
        || lower.starts_with("requires numeric")
        || lower.starts_with("point or option keyword required")
        || lower.starts_with("error:")
}

fn is_status_line(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("regenerating model")
        || lower.starts_with("regenerating layout")
        || lower.starts_with("automatic save to ")
        || lower.starts_with("core console")
        || lower.ends_with(" found")
        || lower.ends_with(" total")
        || lower.ends_with(" selected")
        || lower.starts_with("current layer:")
        || lower.starts_with("current settings:")
        || lower.starts_with("current line-width is ")
        || lower.starts_with("current hatch pattern:")
        || lower.starts_with("current dimension style:")
        || lower.starts_with("current text style:")
        || (lower.starts_with("units:") && lower.contains("conversion:"))
        || lower.starts_with("mtext:")
        || lower.starts_with("reset model space limits")
        || lower.starts_with("non-associative dimension created")
        || lower.starts_with("associative dimension created")
        || lower.starts_with("dimension text = ")
        || lower.starts_with("logfilename = ")
        || lower.starts_with("expects a point or ")
        || lower.starts_with("command history")
        || lower.starts_with("drawing saved")
        || lower.starts_with("saving ")
        || lower.starts_with("already ")
        || lower.starts_with("no objects found")
}

/// Recognises genuine AutoCAD informational output emitted inside specific commands
/// (e.g., `-DIMSTYLE` variable dumps, `-UNITS` menu tables, and `UNDO` command echoes).
fn is_contextual_command_output(
    active_cmd: Option<&str>,
    trimmed: &str,
    options: &ParserOptions,
) -> bool {
    match active_cmd {
        Some("DIMSTYLE") => trimmed.starts_with("DIM"),
        Some("UNITS") => {
            let lower = trimmed.to_ascii_lowercase();
            lower.starts_with("report formats:")
                || lower.starts_with("systems of angle measure:")
                || lower.starts_with("direction for angle ")
                || lower.starts_with("with the exception of ")
                || lower.starts_with("these formats can be used")
                || lower.starts_with("for example, decimal mode")
                || lower.starts_with("as decimal english units")
                || lower.starts_with("east ")
                || lower.starts_with("north ")
                || lower.starts_with("west ")
                || lower.starts_with("south ")
                || (trimmed.len() >= 2
                    && trimmed.as_bytes()[0].is_ascii_digit()
                    && trimmed.as_bytes()[1] == b'.')
        }
        Some("UNDO") => {
            !trimmed.contains(char::is_whitespace) && options.registry.resolve(trimmed).known
        }
        _ => false,
    }
}

fn is_free_text_prompt(prompt_text: &str) -> bool {
    let lower = prompt_text.to_ascii_lowercase();
    lower.contains("enter text")
        || lower.contains("dimension text")
        || lower.contains("enter mtext")
        || lower.contains("enter attribute")
}

/// Returns `true` when `trimmed` looks like the leading line of a wrapped AutoCAD prompt
/// whose `[Options]:` continuation appears on the next line.
fn starts_like_wrapped_prompt(trimmed: &str) -> bool {
    if trimmed.contains(':') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("specify ")
        || lower.starts_with("enter ")
        || lower.starts_with("select ")
        || lower.starts_with("pick ")
        || lower.starts_with("choose ")
}

/// Splits a prompt line into `(prompt_text, optional_inline_response)`.
/// Guards against matching drive letters (`C:\...`) or standalone timestamps (`12:34:56`).
fn split_prompt_line(trimmed: &str) -> Option<(&str, Option<&str>)> {
    // Reject obvious Windows paths and bare timestamps.
    if trimmed.len() >= 3
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
        && (trimmed.as_bytes()[2] == b'\\' || trimmed.as_bytes()[2] == b'/')
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let looks_like_prompt = lower.starts_with("specify ")
        || lower.starts_with("enter ")
        || lower.starts_with("select ")
        || lower.starts_with("pick ")
        || lower.starts_with("choose ")
        || lower.starts_with("press ")
        || lower.starts_with("type ")
        || lower.starts_with("object ")
        || lower.contains("] <")
        || (lower.contains('[') && lower.contains('/') && lower.contains(']'));
    if !looks_like_prompt {
        return None;
    }
    if let Some(colon) = trimmed.find(':') {
        // Ignore colons inside `[...]` before prompt terminator if another colon follows.
        let prompt_end = if colon < trimmed.len() - 1
            && trimmed[..colon].matches('[').count() > trimmed[..colon].matches(']').count()
        {
            trimmed[colon + 1..].find(':').map(|off| colon + 1 + off)?
        } else {
            colon
        };
        let prompt = trimmed[..=prompt_end].trim();
        let rest = trimmed[prompt_end + 1..].trim();
        let inline = (!rest.is_empty()).then_some(rest);
        return Some((prompt, inline));
    }

    // Handle AutoCAD colon-less question prompts such as:
    // `Measure angles clockwise? [Yes/No] <N> N`
    if let (Some(q), Some(gt)) = (trimmed.find('?'), trimmed.rfind('>'))
        && gt > q
        && trimmed[q..gt].contains('[')
        && trimmed[q..gt].contains('<')
    {
        let prompt = trimmed[..=gt].trim();
        let rest = trimmed[gt + 1..].trim();
        let inline = (!rest.is_empty()).then_some(rest);
        return Some((prompt, inline));
    }

    None
}
