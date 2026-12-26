//! Phase 3 (M5) Guided Coach protocol, deterministic event-replay verifier, and stdio IPC.
//!
//! All coaching rules live here in pure Rust so the AutoCAD .NET plugin in
//! `integrations/autocad/` stays thin, read-only, and auditable.

use std::io::{self, BufRead, Write};

use cadl_reconstruct::{ReconstructedProcessDto, StepLifecycle, StepMatchStatus};
use serde::{Deserialize, Serialize};

/// Schema identifier for serialized guided-coach plans.
pub const COACH_PLAN_SCHEMA_ID: &str = "cadl.coach.plan";
/// Schema version for guided-coach plans.
pub const COACH_PLAN_SCHEMA_VERSION: &str = "1.0.0";

/// Schema identifier for coaching feedback responses.
pub const COACH_FEEDBACK_SCHEMA_ID: &str = "cadl.coach.feedback";
/// Schema version for coaching feedback responses.
pub const COACH_FEEDBACK_SCHEMA_VERSION: &str = "1.0.0";

/// One verified step inside a read-only Guided Coach plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoachStepDto {
    /// 0-based sequence index in the coaching plan.
    pub step_index: usize,
    /// Originating reconstructed step identifier (e.g. `"step-001"`).
    pub step_id: String,
    /// Canonical uppercase expected command name (e.g. `"CIRCLE"`, `"LINE"`).
    pub command: String,
    /// Concise student-facing summary derived strictly from deterministic Layer 4 output.
    pub summary: String,
    /// Source correlation status carried from reconstruction.
    pub match_status: StepMatchStatus,
    /// 1-based start line in the source log.
    pub source_line_start: usize,
    /// 1-based inclusive end line in the source log.
    pub source_line_end: usize,
    /// Optional explicit caveat when upstream reconstruction was uncertain or unverified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caveat: Option<String>,
}

/// Deterministic, read-only Guided Coach plan emitted from a [`ReconstructedProcessDto`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoachPlanDto {
    /// Schema identifier (`cadl.coach.plan`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Human-readable plan title.
    pub title: String,
    /// Target CAD family (e.g. `"autocad"`).
    pub cad_family: String,
    /// Always `true`: Guided Coach never mutates the user's CAD drawing.
    pub read_only: bool,
    /// Ordered active coaching steps.
    pub steps: Vec<CoachStepDto>,
}

/// Normalized event streamed from a thin CAD host plugin (e.g. AutoCAD .NET `PaletteSet`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum LiveCadEventDto {
    /// Host command started (`CommandWillStart`).
    CommandWillStart {
        /// Raw or canonical command name reported by the CAD host.
        command: String,
        /// Optional host timestamp in epoch milliseconds.
        #[serde(default)]
        timestamp_ms: Option<u64>,
    },
    /// Host command ended (`CommandEnded`).
    CommandEnded {
        /// Raw or canonical command name reported by the CAD host.
        command: String,
        /// Optional host timestamp in epoch milliseconds.
        #[serde(default)]
        timestamp_ms: Option<u64>,
    },
    /// Host command cancelled (`CommandCancelled`).
    CommandCancelled {
        /// Raw or canonical command name reported by the CAD host.
        command: String,
        /// Optional host timestamp in epoch milliseconds.
        #[serde(default)]
        timestamp_ms: Option<u64>,
    },
    /// Database entity appended (`ObjectAppended`).
    ObjectAppended {
        /// Canonical DXF entity type (e.g. `"CIRCLE"`, `"LINE"`).
        entity_type: String,
        /// Optional DXF handle if reported (never fabricated).
        #[serde(default)]
        handle: Option<String>,
        /// Optional layer name.
        #[serde(default)]
        layer: Option<String>,
    },
    /// Database entity modified (`ObjectModified`).
    ObjectModified {
        /// Canonical DXF entity type.
        entity_type: String,
        /// Optional DXF handle if reported (never fabricated).
        #[serde(default)]
        handle: Option<String>,
        /// Optional layer name.
        #[serde(default)]
        layer: Option<String>,
    },
}

/// Coaching state emitted after evaluating one [`LiveCadEventDto`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoachStateKind {
    /// Waiting for the student to run the current expected command.
    Waiting,
    /// Student started the expected command or an entity event was observed.
    InProgress,
    /// Current expected command ended cleanly; plan advanced to the next step.
    Matched,
    /// Expected command was cancelled; step remains active.
    Cancelled,
    /// Student ran an unexpected non-navigation command; step does not advance.
    Deviation,
    /// All steps in the coaching plan have been completed.
    Completed,
}

/// Deterministic feedback emitted for each incoming [`LiveCadEventDto`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoachFeedbackDto {
    /// Schema identifier (`cadl.coach.feedback`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// 0-based index of the evaluated event.
    pub event_index: usize,
    /// 0-based index of the active step after processing this event.
    pub current_step_index: usize,
    /// Total steps in the coaching plan.
    pub total_steps: usize,
    /// Command expected next (`None` when complete).
    pub expected_command: Option<String>,
    /// Canonicalized command observed on this event, when applicable.
    pub observed_command: Option<String>,
    /// Coaching state after evaluating this event.
    pub state: CoachStateKind,
    /// Concise student-facing guidance message.
    pub message: String,
    /// Always `true`: coaching engine performs zero canvas mutations.
    pub read_only: bool,
    /// Real handles observed via host object events during the current step.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observed_handles: Vec<String>,
}

/// Builds a deterministic read-only [`CoachPlanDto`] from a Layer 4 [`ReconstructedProcessDto`].
#[must_use]
pub fn build_coach_plan(process: &ReconstructedProcessDto, title: Option<String>) -> CoachPlanDto {
    let mut steps = Vec::new();
    for step in &process.steps {
        if step.lifecycle != StepLifecycle::Active {
            continue;
        }
        let command = step
            .normalized_command
            .as_deref()
            .or(step.raw_command.as_deref())
            .map(normalize_cad_command)
            .unwrap_or_else(|| "UNKNOWN".to_owned());
        if is_navigation_or_housekeeping(&command) || command == "UNDO" || command == "REDO" {
            continue;
        }
        let caveat = step.match_explanation.clone().or_else(|| {
            matches!(
                step.match_status,
                StepMatchStatus::Ambiguous
                    | StepMatchStatus::Unverified
                    | StepMatchStatus::PartiallyMatched
            )
            .then(|| format!("Upstream match status: {:?}.", step.match_status))
        });
        steps.push(CoachStepDto {
            step_index: steps.len(),
            step_id: step.step_id.clone(),
            command,
            summary: step.summary.clone(),
            match_status: step.match_status,
            source_line_start: step.line_start,
            source_line_end: step.line_end,
            caveat,
        });
    }

    let resolved_title = title.unwrap_or_else(|| {
        process.source_log.as_ref().map_or_else(
            || "CADLearn Guided Coach Plan".to_owned(),
            |src| format!("Guided Coach: {}", src.file_name),
        )
    });

    CoachPlanDto {
        schema: COACH_PLAN_SCHEMA_ID.to_owned(),
        schema_version: COACH_PLAN_SCHEMA_VERSION.to_owned(),
        title: resolved_title,
        cad_family: process.cad_family.clone(),
        read_only: true,
        steps,
    }
}

/// Stateful, pure-Rust Guided Coach evaluator driven by normalized [`LiveCadEventDto`] events.
pub struct CoachSession {
    plan: CoachPlanDto,
    current_step_index: usize,
    event_index: usize,
    observed_handles: Vec<String>,
}

impl CoachSession {
    /// Creates a new coaching session starting at step `0`.
    #[must_use]
    pub fn new(plan: CoachPlanDto) -> Self {
        Self {
            plan,
            current_step_index: 0,
            event_index: 0,
            observed_handles: Vec::new(),
        }
    }

    /// Evaluates one normalized CAD host event and returns deterministic feedback.
    pub fn handle_event(&mut self, event: &LiveCadEventDto) -> CoachFeedbackDto {
        let ev_idx = self.event_index;
        self.event_index += 1;

        if self.current_step_index >= self.plan.steps.len() {
            return self.make_feedback(
                ev_idx,
                None,
                CoachStateKind::Completed,
                "All coaching steps are already complete.".to_owned(),
            );
        }

        let expected = self.plan.steps[self.current_step_index].command.clone();
        match event {
            LiveCadEventDto::CommandWillStart { command, .. } => {
                let obs = normalize_cad_command(command);
                if obs == expected {
                    self.make_feedback(
                        ev_idx,
                        Some(obs),
                        CoachStateKind::InProgress,
                        format!("Started expected command {expected}."),
                    )
                } else if is_navigation_or_housekeeping(&obs) {
                    self.make_feedback(
                        ev_idx,
                        Some(obs.clone()),
                        CoachStateKind::Waiting,
                        format!(
                            "Navigation command {obs} ignored; next expected step is {expected}."
                        ),
                    )
                } else {
                    self.make_feedback(
                        ev_idx,
                        Some(obs.clone()),
                        CoachStateKind::Deviation,
                        format!("Started {obs}, but expected {expected} for the current step."),
                    )
                }
            }
            LiveCadEventDto::CommandEnded { command, .. } => {
                let obs = normalize_cad_command(command);
                if obs == expected {
                    let completed_step = self.current_step_index + 1;
                    self.current_step_index += 1;
                    self.observed_handles.clear();
                    if self.current_step_index >= self.plan.steps.len() {
                        self.make_feedback(
                            ev_idx,
                            Some(obs),
                            CoachStateKind::Completed,
                            format!(
                                "Matched final step {completed_step}/{}: {expected}. Coaching plan complete.",
                                self.plan.steps.len()
                            ),
                        )
                    } else {
                        let next_cmd = &self.plan.steps[self.current_step_index].command;
                        self.make_feedback(
                            ev_idx,
                            Some(obs),
                            CoachStateKind::Matched,
                            format!(
                                "Matched step {completed_step}/{}: {expected}. Next step: {next_cmd}.",
                                self.plan.steps.len()
                            ),
                        )
                    }
                } else if is_navigation_or_housekeeping(&obs) {
                    self.make_feedback(
                        ev_idx,
                        Some(obs.clone()),
                        CoachStateKind::Waiting,
                        format!("Navigation command {obs} completed; waiting for {expected}."),
                    )
                } else {
                    self.make_feedback(
                        ev_idx,
                        Some(obs.clone()),
                        CoachStateKind::Deviation,
                        format!("Finished {obs}, but current step still expects {expected}."),
                    )
                }
            }
            LiveCadEventDto::CommandCancelled { command, .. } => {
                let obs = normalize_cad_command(command);
                if is_navigation_or_housekeeping(&obs) {
                    return self.make_feedback(
                        ev_idx,
                        Some(obs.clone()),
                        CoachStateKind::Waiting,
                        format!("Navigation command {obs} cancelled; waiting for {expected}."),
                    );
                }
                if obs == expected {
                    self.observed_handles.clear();
                }
                self.make_feedback(
                    ev_idx,
                    Some(obs.clone()),
                    CoachStateKind::Cancelled,
                    format!("{obs} was cancelled. Retry {expected} to advance."),
                )
            }
            LiveCadEventDto::ObjectAppended {
                entity_type,
                handle,
                ..
            }
            | LiveCadEventDto::ObjectModified {
                entity_type,
                handle,
                ..
            } => {
                if let Some(h) = handle.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty())
                    && !self.observed_handles.iter().any(|existing| existing == h)
                {
                    self.observed_handles.push(h.to_owned());
                }
                let action = if matches!(event, LiveCadEventDto::ObjectAppended { .. }) {
                    "appended"
                } else {
                    "modified"
                };
                let handle_desc = handle
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map_or_else(|| "no handle".to_owned(), |h| format!("handle {h}"));
                self.make_feedback(
                    ev_idx,
                    None,
                    CoachStateKind::InProgress,
                    format!(
                        "Observed {entity_type} {action} ({handle_desc}) during step {expected}."
                    ),
                )
            }
        }
    }

    fn make_feedback(
        &self,
        event_index: usize,
        observed_command: Option<String>,
        state: CoachStateKind,
        message: String,
    ) -> CoachFeedbackDto {
        let expected_command = self
            .plan
            .steps
            .get(self.current_step_index)
            .map(|s| s.command.clone());
        CoachFeedbackDto {
            schema: COACH_FEEDBACK_SCHEMA_ID.to_owned(),
            schema_version: COACH_FEEDBACK_SCHEMA_VERSION.to_owned(),
            event_index,
            current_step_index: self.current_step_index,
            total_steps: self.plan.steps.len(),
            expected_command,
            observed_command,
            state,
            message,
            read_only: true,
            observed_handles: self.observed_handles.clone(),
        }
    }
}

/// Normalizes leading AutoCAD prefixes (`_`, `.`, `-`) and common short aliases.
#[must_use]
pub fn normalize_cad_command(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches(['_', '.', '-', '\''])
        .to_ascii_uppercase();
    match trimmed.as_str() {
        "L" => "LINE",
        "PL" => "PLINE",
        "C" => "CIRCLE",
        "A" => "ARC",
        "REC" => "RECTANG",
        "O" => "OFFSET",
        "TR" => "TRIM",
        "EX" => "EXTEND",
        "F" => "FILLET",
        "CHA" => "CHAMFER",
        "CO" | "CP" => "COPY",
        "M" => "MOVE",
        "MI" => "MIRROR",
        "RO" => "ROTATE",
        "E" => "ERASE",
        "H" | "BH" | "BHATCH" => "HATCH",
        "DLI" => "DIMLINEAR",
        "DAL" => "DIMALIGNED",
        "Z" => "ZOOM",
        "P" => "PAN",
        "U" => "UNDO",
        other => return other.to_owned(),
    }
    .to_owned()
}

fn is_navigation_or_housekeeping(cmd: &str) -> bool {
    matches!(
        cmd,
        "ZOOM"
            | "PAN"
            | "REGEN"
            | "REGENALL"
            | "REDRAW"
            | "QSAVE"
            | "SAVE"
            | "SAVEAS"
            | "LOGFILEON"
            | "LOGFILEOFF"
            | "LOGFILENAME"
            | "SCRIPT"
            | "DXFOUT"
    )
}

/// Replays NDJSON [`LiveCadEventDto`] lines against `plan`, returning newline-delimited feedback.
pub fn replay_events_jsonl(plan: &CoachPlanDto, events_jsonl: &str) -> Result<String, String> {
    let mut session = CoachSession::new(plan.clone());
    let mut out = String::new();
    for (idx, line) in events_jsonl.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let event: LiveCadEventDto = serde_json::from_str(trimmed)
            .map_err(|err| format!("invalid event JSON on line {}: {err}", idx + 1))?;
        let fb = session.handle_event(&event);
        let serialized = serde_json::to_string(&fb)
            .map_err(|err| format!("failed to serialize feedback: {err}"))?;
        out.push_str(&serialized);
        out.push('\n');
    }
    Ok(out)
}

/// Maximum accepted single NDJSON line length on Guided Coach stdio IPC (4 MiB).
pub const MAX_COACH_LINE_BYTES: usize = 4 * 1024 * 1024;

enum CoachLineRead {
    Eof,
    Line(String),
    TooLong,
}

fn read_line_limited<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<CoachLineRead> {
    let mut buf = Vec::new();
    let mut too_long = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() && !too_long {
                return Ok(CoachLineRead::Eof);
            }
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            if !too_long {
                let take = &available[..pos];
                if buf.len().saturating_add(take.len()) > max_bytes {
                    too_long = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(take);
                }
            }
            reader.consume(pos + 1);
            break;
        }
        let len = available.len();
        if !too_long {
            if buf.len().saturating_add(len) > max_bytes {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(available);
            }
        }
        reader.consume(len);
    }
    if too_long {
        return Ok(CoachLineRead::TooLong);
    }
    if buf.ends_with(b"\r") {
        buf.pop();
    }
    String::from_utf8(buf)
        .map(CoachLineRead::Line)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

fn write_coach_error<W: Write>(out: &mut W, message: String) -> Result<(), String> {
    let err_payload = serde_json::json!({
        "schema": COACH_FEEDBACK_SCHEMA_ID,
        "schema_version": COACH_FEEDBACK_SCHEMA_VERSION,
        "error": message,
        "read_only": true,
    });
    let json = serde_json::to_string(&err_payload)
        .map_err(|err| format!("failed to serialize error feedback: {err}"))?;
    writeln!(out, "{json}").map_err(|err| format!("failed writing stdout: {err}"))?;
    out.flush()
        .map_err(|err| format!("failed flushing stdout: {err}"))
}

/// Runs synchronous NDJSON stdio IPC over caller-supplied `reader` and `writer`, emitting JSON
/// error lines and continuing on malformed or oversized input lines.
pub fn run_stdio_reader_writer<R: BufRead, W: Write>(
    plan: &CoachPlanDto,
    mut reader: R,
    mut out: W,
) -> Result<(), String> {
    let mut session = CoachSession::new(plan.clone());

    loop {
        let line = match read_line_limited(&mut reader, MAX_COACH_LINE_BYTES) {
            Ok(CoachLineRead::Eof) => break,
            Ok(CoachLineRead::TooLong) => {
                write_coach_error(
                    &mut out,
                    format!(
                        "input line exceeds maximum allowed size of {MAX_COACH_LINE_BYTES} bytes"
                    ),
                )?;
                continue;
            }
            Ok(CoachLineRead::Line(l)) => l,
            Err(err) if err.kind() == io::ErrorKind::InvalidData => {
                write_coach_error(&mut out, format!("invalid UTF-8 input line: {err}"))?;
                continue;
            }
            Err(err) => return Err(format!("failed reading stdin: {err}")),
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let event: LiveCadEventDto = match serde_json::from_str(trimmed) {
            Ok(ev) => ev,
            Err(err) => {
                write_coach_error(&mut out, format!("invalid event JSON: {err}"))?;
                continue;
            }
        };
        let fb = session.handle_event(&event);
        let json = serde_json::to_string(&fb)
            .map_err(|err| format!("failed to serialize feedback: {err}"))?;
        writeln!(out, "{json}").map_err(|err| format!("failed writing stdout: {err}"))?;
        out.flush()
            .map_err(|err| format!("failed flushing stdout: {err}"))?;
    }
    Ok(())
}

/// Runs synchronous NDJSON stdio IPC (`stdin` events → `stdout` feedback) for local plugins.
pub fn run_stdio_loop(plan: &CoachPlanDto) -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    run_stdio_reader_writer(plan, stdin.lock(), stdout.lock())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_plan() -> CoachPlanDto {
        CoachPlanDto {
            schema: COACH_PLAN_SCHEMA_ID.to_owned(),
            schema_version: COACH_PLAN_SCHEMA_VERSION.to_owned(),
            title: "Test Plan".to_owned(),
            cad_family: "autocad".to_owned(),
            read_only: true,
            steps: vec![
                CoachStepDto {
                    step_index: 0,
                    step_id: "step-001".to_owned(),
                    command: "LINE".to_owned(),
                    summary: "Draw line".to_owned(),
                    match_status: StepMatchStatus::Confirmed,
                    source_line_start: 1,
                    source_line_end: 3,
                    caveat: None,
                },
                CoachStepDto {
                    step_index: 1,
                    step_id: "step-002".to_owned(),
                    command: "CIRCLE".to_owned(),
                    summary: "Draw circle".to_owned(),
                    match_status: StepMatchStatus::Confirmed,
                    source_line_start: 4,
                    source_line_end: 6,
                    caveat: None,
                },
            ],
        }
    }

    #[test]
    fn normalizes_prefixes_and_aliases() {
        assert_eq!(normalize_cad_command("_line"), "LINE");
        assert_eq!(normalize_cad_command(".-c"), "CIRCLE");
        assert_eq!(normalize_cad_command("ex"), "EXTEND");
        assert_eq!(normalize_cad_command("'-z"), "ZOOM");
    }

    #[test]
    fn replays_navigation_deviation_cancel_handles_and_completion() {
        let mut session = CoachSession::new(sample_plan());
        let fb0 = session.handle_event(&LiveCadEventDto::CommandWillStart {
            command: "ZOOM".to_owned(),
            timestamp_ms: None,
        });
        assert_eq!(fb0.state, CoachStateKind::Waiting);
        assert_eq!(fb0.current_step_index, 0);

        let fb1 = session.handle_event(&LiveCadEventDto::CommandEnded {
            command: "RECTANG".to_owned(),
            timestamp_ms: None,
        });
        assert_eq!(fb1.state, CoachStateKind::Deviation);
        assert_eq!(fb1.current_step_index, 0);

        let fb2 = session.handle_event(&LiveCadEventDto::CommandCancelled {
            command: "_line".to_owned(),
            timestamp_ms: None,
        });
        assert_eq!(fb2.state, CoachStateKind::Cancelled);
        assert_eq!(fb2.current_step_index, 0);

        let fb3 = session.handle_event(&LiveCadEventDto::ObjectAppended {
            entity_type: "LINE".to_owned(),
            handle: Some("2A".to_owned()),
            layer: Some("0".to_owned()),
        });
        assert_eq!(fb3.state, CoachStateKind::InProgress);
        assert_eq!(fb3.observed_handles, vec!["2A".to_owned()]);

        let fb4 = session.handle_event(&LiveCadEventDto::CommandEnded {
            command: "l".to_owned(),
            timestamp_ms: None,
        });
        assert_eq!(fb4.state, CoachStateKind::Matched);
        assert_eq!(fb4.current_step_index, 1);
        assert!(fb4.observed_handles.is_empty());

        let fb5 = session.handle_event(&LiveCadEventDto::CommandEnded {
            command: "_circle".to_owned(),
            timestamp_ms: None,
        });
        assert_eq!(fb5.state, CoachStateKind::Completed);
        assert_eq!(fb5.current_step_index, 2);
        assert!(fb5.read_only);
    }

    #[test]
    fn jsonl_replay_round_trips_deterministically() {
        let events = "\
{\"event\":\"command_will_start\",\"command\":\"_line\"}\n\
{\"event\":\"command_ended\",\"command\":\"LINE\"}\n\
{\"event\":\"command_ended\",\"command\":\"C\"}\n";
        let out_a = replay_events_jsonl(&sample_plan(), events).expect("replay A");
        let out_b = replay_events_jsonl(&sample_plan(), events).expect("replay B");
        assert_eq!(out_a, out_b);
        assert!(out_a.contains("\"completed\""));
    }

    #[test]
    fn cancel_expected_clears_handles_while_cancel_zoom_waits() {
        let mut session = CoachSession::new(sample_plan());
        let app = session.handle_event(&LiveCadEventDto::ObjectAppended {
            entity_type: "LINE".to_owned(),
            handle: Some("3B".to_owned()),
            layer: Some("0".to_owned()),
        });
        assert_eq!(app.observed_handles, vec!["3B".to_owned()]);

        let zoom_cancel = session.handle_event(&LiveCadEventDto::CommandCancelled {
            command: "ZOOM".to_owned(),
            timestamp_ms: None,
        });
        assert_eq!(zoom_cancel.state, CoachStateKind::Waiting);
        assert_eq!(zoom_cancel.current_step_index, 0);
        assert_eq!(zoom_cancel.observed_handles, vec!["3B".to_owned()]);

        let expected_cancel = session.handle_event(&LiveCadEventDto::CommandCancelled {
            command: "_line".to_owned(),
            timestamp_ms: None,
        });
        assert_eq!(expected_cancel.state, CoachStateKind::Cancelled);
        assert_eq!(expected_cancel.current_step_index, 0);
        assert!(expected_cancel.observed_handles.is_empty());
    }

    #[test]
    fn stdio_loop_recovers_from_malformed_and_oversized_lines() {
        let mut input = b"{not-json\n".to_vec();
        input.extend(std::iter::repeat_n(b'a', MAX_COACH_LINE_BYTES + 8));
        input.push(b'\n');
        input.extend_from_slice(b"{\"event\":\"command_ended\",\"command\":\"LINE\"}\n");

        let mut output = Vec::new();
        run_stdio_reader_writer(&sample_plan(), io::Cursor::new(input), &mut output)
            .expect("stdio recovers");
        let lines: Vec<serde_json::Value> = String::from_utf8(output)
            .expect("utf8")
            .lines()
            .map(|l| serde_json::from_str(l).expect("valid json line"))
            .collect();
        assert_eq!(lines.len(), 3);
        assert!(
            lines[0]["error"]
                .as_str()
                .is_some_and(|s| s.contains("invalid event JSON"))
        );
        assert!(
            lines[1]["error"]
                .as_str()
                .is_some_and(|s| s.contains("maximum allowed size"))
        );
        assert_eq!(lines[2]["state"], "matched");
        assert_eq!(lines[2]["current_step_index"], 1);
    }
}
