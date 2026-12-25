//! Deterministic per-command typed parameter extractors over `cadl-log-parser` blocks,
//! split by command category (`draw`, `modify`, `setup`, `annotate`).

mod annotate;
mod draw;
mod modify;
mod setup;

use cadl_log_parser::{CommandBlockDto, InputEntryDto, LogRecordDto, ParsedInput};

use crate::dto::{CoordParamDto, EpistemicTag, NumericParamDto, TypedOperation};

/// Extraction result pairing the typed operation with a factual summary and any caveats.
pub(crate) struct ExtractedCommand {
    pub operation: TypedOperation,
    pub summary: String,
    pub notes: Vec<String>,
}

/// Extracts a typed operation for `block` using only literal parsed inputs and owning prompts.
pub(crate) fn extract_command(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    base_epistemic: EpistemicTag,
) -> ExtractedCommand {
    let cmd = block
        .normalized_command
        .as_deref()
        .or(block.raw_command.as_deref())
        .unwrap_or("UNKNOWN");

    match cmd {
        "LINE" => draw::extract_line(block, base_epistemic),
        "PLINE" => draw::extract_pline(block, base_epistemic),
        "CIRCLE" => draw::extract_circle(block, records, base_epistemic),
        "ARC" => draw::extract_arc(block, records, base_epistemic),
        "RECTANG" => draw::extract_rectang(block, base_epistemic),
        "XLINE" => draw::extract_xline(block, base_epistemic),
        "OFFSET" => modify::extract_offset(block, base_epistemic),
        "TRIM" => modify::extract_trim(block),
        "EXTEND" => modify::extract_extend(block),
        "FILLET" => modify::extract_fillet(block, records, base_epistemic),
        "CHAMFER" => modify::extract_chamfer(block, records, base_epistemic),
        "COPY" => modify::extract_copy(block, base_epistemic),
        "MOVE" => modify::extract_move(block, base_epistemic),
        "MIRROR" => modify::extract_mirror(block, records, base_epistemic),
        "ROTATE" => modify::extract_rotate(block, base_epistemic),
        "UNDO" | "REDO" | "OOPS" => modify::extract_undo_or_redo(cmd, block),
        "ERASE" => modify::extract_erase(block),
        "LIMITS" => setup::extract_limits(block, base_epistemic),
        "UNITS" => setup::extract_units(block, records, base_epistemic),
        "DIMSTYLE" => setup::extract_dimstyle(block, records),
        "LAYER" | "CLAYER" => setup::extract_layer(cmd, block, records),
        "INSERT" => setup::extract_insert(block, records, base_epistemic),
        "HATCH" => annotate::extract_hatch(block, records, base_epistemic),
        "TEXT" | "MTEXT" => annotate::extract_text(cmd, block, records, base_epistemic),
        "DIMENSION" | "DIMLINEAR" | "DIMALIGNED" | "DIMRADIUS" | "DIMDIAMETER" | "DIMANGULAR"
        | "DIMORDINATE" => annotate::extract_dimension(cmd, block, records, base_epistemic),
        _ => extract_generic(cmd, block),
    }
}

pub(super) fn coord_param(entry: &InputEntryDto, epistemic: EpistemicTag) -> Option<CoordParamDto> {
    match &entry.input {
        ParsedInput::Coordinate { raw, value } => Some(CoordParamDto {
            value: value.clone(),
            raw: raw.trim().to_owned(),
            line_number: entry.line_number,
            epistemic,
        }),
        _ => None,
    }
}

pub(super) fn numeric_param(
    entry: &InputEntryDto,
    epistemic: EpistemicTag,
) -> Option<NumericParamDto> {
    match &entry.input {
        ParsedInput::Number { raw, value } if value.is_finite() => Some(NumericParamDto {
            value: *value,
            raw: raw.trim().to_owned(),
            line_number: entry.line_number,
            epistemic,
        }),
        _ => None,
    }
}

/// Finds the prompt text associated with an input entry (including a wrapped preceding prompt line
/// when AutoCAD split the prompt across two lines).
pub(super) fn owning_prompt_lower(entry: &InputEntryDto, records: &[LogRecordDto]) -> String {
    let Some(rec) = records.get(entry.record_index) else {
        return String::new();
    };
    let prompt_idx = if rec.prompt_text.is_some() {
        Some(entry.record_index)
    } else {
        let mut idx = entry.record_index;
        let mut found = None;
        while idx > 0 {
            idx -= 1;
            let prev = &records[idx];
            if prev.command_block_index != rec.command_block_index {
                break;
            }
            if prev.prompt_text.is_some() {
                found = Some(idx);
                break;
            }
        }
        found
    };
    let Some(p_idx) = prompt_idx else {
        return String::new();
    };
    let cur = records[p_idx].prompt_text.as_deref().unwrap_or("");
    if cur.starts_with('[')
        && p_idx > 0
        && records[p_idx - 1].command_block_index == records[p_idx].command_block_index
        && let Some(lead) = records[p_idx - 1].prompt_text.as_deref()
    {
        return format!("{lead} {cur}").to_ascii_lowercase();
    }
    cur.to_ascii_lowercase()
}

fn extract_generic(cmd: &str, block: &CommandBlockDto) -> ExtractedCommand {
    let raw_inputs: Vec<String> = block
        .inputs
        .iter()
        .map(|e| e.input.raw().trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    let summary = if raw_inputs.is_empty() {
        format!("Execute {cmd}")
    } else {
        format!("Execute {cmd} (inputs: {})", raw_inputs.join(", "))
    };
    ExtractedCommand {
        operation: TypedOperation::Generic {
            command: cmd.to_owned(),
            raw_inputs,
        },
        summary,
        notes: Vec::new(),
    }
}
