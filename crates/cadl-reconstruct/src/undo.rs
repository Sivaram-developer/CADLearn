//! Deterministic `UNDO`, `REDO`, and `OOPS` state tracking across reconstructed steps.
//!
//! Undone steps are never deleted from provenance; they are marked [`StepLifecycle::SupersededByUndo`]
//! with a reference to the `UNDO` step that reversed them.

use cadl_log_parser::{ParsedLogDto, RecordKind};

use crate::dto::{EpistemicTag, GapItemDto, ReconstructedStepDto, StepLifecycle, TypedOperation};

/// Applies conservative `UNDO`/`REDO`/`OOPS` tracking over ordered steps and records any gaps.
pub(crate) fn apply_undo_tracking(
    steps: &mut [ReconstructedStepDto],
    transcript: &ParsedLogDto,
    gaps: &mut Vec<GapItemDto>,
) {
    let mut active_undoable_indices: Vec<usize> = Vec::new();

    for idx in 0..steps.len() {
        let lifecycle = steps[idx].lifecycle;
        if lifecycle != StepLifecycle::Active {
            continue;
        }

        let undo_info = match &steps[idx].operation {
            TypedOperation::UndoOrRedo {
                command,
                count,
                options,
            } => Some((command.clone(), *count, options.clone())),
            _ => None,
        };

        let Some((cmd, count, options)) = undo_info else {
            active_undoable_indices.push(idx);
            continue;
        };

        let step_id = steps[idx].step_id.clone();
        let line_start = steps[idx].line_start;
        let line_end = steps[idx].line_end;

        match cmd.as_str() {
            "UNDO" => {
                if !options.is_empty() {
                    gaps.push(GapItemDto {
                        code: "UNDO_COMPLEX_OPTION".to_owned(),
                        epistemic: EpistemicTag::Unknown,
                        message: format!(
                            "UNDO at lines {line_start}..={line_end} used sub-option(s) [{}]; exact reversed range cannot be proven from log alone.",
                            options.join(", ")
                        ),
                        line_start: Some(line_start),
                        line_end: Some(line_end),
                        entity_handle: None,
                    });
                    continue;
                }

                let requested = count.unwrap_or(1) as usize;
                let echoed_undo_cmd = transcript
                    .command_blocks
                    .get(steps[idx].source_block_index)
                    .and_then(|blk| {
                        blk.record_indices.iter().find_map(|&ri| {
                            let rec = transcript.records.get(ri)?;
                            (rec.kind == RecordKind::StatusMessage)
                                .then(|| rec.raw_text.trim().to_owned())
                                .filter(|s| !s.is_empty())
                        })
                    });

                let mut undone = 0usize;
                while undone < requested {
                    if let Some(target_idx) = active_undoable_indices.pop() {
                        steps[target_idx].lifecycle = StepLifecycle::SupersededByUndo;
                        steps[target_idx].superseded_by_step_id = Some(step_id.clone());
                        let note = match &echoed_undo_cmd {
                            Some(echo)
                                if steps[target_idx]
                                    .normalized_command
                                    .as_deref()
                                    .is_some_and(|c| c.eq_ignore_ascii_case(echo)) =>
                            {
                                format!(
                                    "Confirmed reversed by {step_id} (lines {line_start}..={line_end}; AutoCAD echoed '{echo}')."
                                )
                            }
                            _ => format!(
                                "Inferred reversed by {step_id} (lines {line_start}..={line_end})."
                            ),
                        };
                        steps[target_idx].notes.push(note);
                        undone += 1;
                    } else {
                        gaps.push(GapItemDto {
                            code: "UNDO_EXCEEDS_LOGGED_HISTORY".to_owned(),
                            epistemic: EpistemicTag::Unknown,
                            message: format!(
                                "UNDO at lines {line_start}..={line_end} requested {requested} reversal(s), but only {undone} prior logged step(s) were available (earlier actions may have occurred before LOGFILEON or via GUI)."
                            ),
                            line_start: Some(line_start),
                            line_end: Some(line_end),
                            entity_handle: None,
                        });
                        break;
                    }
                }
            }
            "REDO" | "OOPS" => {
                gaps.push(GapItemDto {
                    code: format!("{cmd}_STATE_UNCERTAIN"),
                    epistemic: EpistemicTag::Unknown,
                    message: format!(
                        "{cmd} at lines {line_start}..={line_end} restored prior drawing state; exact restored entities require DXF verification."
                    ),
                    line_start: Some(line_start),
                    line_end: Some(line_end),
                    entity_handle: None,
                });
            }
            _ => {}
        }
    }
}
