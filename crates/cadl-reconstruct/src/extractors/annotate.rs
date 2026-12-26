//! Annotation and hatching command extractors (`HATCH`, `DIM*`).

use cadl_log_parser::{CommandBlockDto, LogRecordDto, ParsedInput};

use crate::dto::{EpistemicTag, TypedOperation};

use super::{ExtractedCommand, coord_param, numeric_param, owning_prompt_lower};

pub(super) fn extract_hatch(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut pattern = None;
    let mut scale = None;
    let mut angle_deg = None;
    let mut selection_mode = None;
    let mut options = Vec::new();

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } => {
                if matched_option.eq_ignore_ascii_case("select objects") {
                    selection_mode = Some("Select objects".to_owned());
                }
                options.push(matched_option.clone());
            }
            ParsedInput::Number { .. } => {
                if let Some(n) = numeric_param(entry, epistemic) {
                    if prompt.contains("scale") && scale.is_none() {
                        scale = Some(n);
                    } else if prompt.contains("angle") && angle_deg.is_none() {
                        angle_deg = Some(n);
                    }
                }
            }
            ParsedInput::FreeText { raw } => {
                let t = raw.trim();
                if !t.is_empty() {
                    if prompt.contains("pattern name") && pattern.is_none() {
                        pattern = Some(t.to_owned());
                    } else if prompt.contains("select objects") {
                        selection_mode = Some(format!("Select objects ({t})"));
                    }
                }
            }
            _ => {}
        }
    }

    let mut details = Vec::new();
    if let Some(s) = &scale {
        details.push(format!("scale {}", s.raw));
    }
    if let Some(a) = &angle_deg {
        details.push(format!("angle {} deg", a.raw));
    }
    if let Some(sel) = &selection_mode {
        details.push(sel.clone());
    }
    let summary = match (&pattern, details.is_empty()) {
        (Some(p), true) => format!("Apply HATCH pattern '{p}'"),
        (Some(p), false) => format!("Apply HATCH pattern '{p}' ({})", details.join(", ")),
        (None, true) => "Apply HATCH".to_owned(),
        (None, false) => format!("Apply HATCH ({})", details.join(", ")),
    };
    ExtractedCommand {
        operation: TypedOperation::Hatch {
            pattern,
            scale,
            angle_deg,
            selection_mode,
            options,
        },
        summary,
        notes: Vec::new(),
    }
}

pub(super) fn extract_dimension(
    cmd: &str,
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut points = Vec::new();
    let mut text_override = None;
    let mut options = Vec::new();

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::Coordinate { .. } => {
                if let Some(pt) = coord_param(entry, epistemic) {
                    points.push(pt);
                }
            }
            ParsedInput::OptionKeyword { matched_option, .. } => {
                options.push(matched_option.clone());
            }
            ParsedInput::FreeText { raw } | ParsedInput::Number { raw, .. }
                if prompt.contains("dimension text") =>
            {
                let t = raw.trim();
                if !t.is_empty() {
                    text_override = Some(t.to_owned());
                }
            }
            _ => {}
        }
    }

    let mut measured_text = None;
    for &rec_idx in &block.record_indices {
        if let Some(rec) = records.get(rec_idx)
            && let Some(val) = rec.raw_text.trim().strip_prefix("Dimension text =")
        {
            let v = val.trim();
            if !v.is_empty() {
                measured_text = Some(v.to_owned());
                break;
            }
        }
    }

    let summary = if let Some(txt) = &text_override {
        format!("Add {cmd} dimension (text override: '{txt}')")
    } else if !points.is_empty() {
        let pts: Vec<&str> = points.iter().map(|p| p.raw.as_str()).collect();
        match &measured_text {
            Some(m) => format!(
                "Add {cmd} dimension at {} (measured text = {m})",
                pts.join(" -> ")
            ),
            None => format!("Add {cmd} dimension at {}", pts.join(" -> ")),
        }
    } else {
        format!("Add {cmd} dimension")
    };
    ExtractedCommand {
        operation: TypedOperation::Dimension {
            command: cmd.to_owned(),
            points,
            text_override,
            measured_text,
            options,
        },
        summary,
        notes: Vec::new(),
    }
}

pub(super) fn extract_text(
    cmd: &str,
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut insertion_point = None;
    let mut text_parts = Vec::new();

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::Coordinate { .. } if insertion_point.is_none() => {
                insertion_point = coord_param(entry, epistemic);
            }
            ParsedInput::FreeText { raw } | ParsedInput::Number { raw, .. }
                if prompt.contains("enter text") =>
            {
                let t = raw.trim();
                if !t.is_empty() {
                    text_parts.push(t.to_owned());
                }
            }
            _ => {}
        }
    }

    if cmd == "MTEXT" {
        for &rec_idx in &block.record_indices {
            if let Some(rec) = records.get(rec_idx)
                && let Some(rest) = rec.raw_text.trim().strip_prefix("MText:")
            {
                let line = rest.trim();
                if !line.is_empty() {
                    text_parts.push(line.to_owned());
                }
            }
        }
    }

    let text_value = (!text_parts.is_empty()).then(|| {
        if cmd == "MTEXT" {
            text_parts.join("\\P")
        } else {
            text_parts.join(" ")
        }
    });

    let summary = match (&text_value, &insertion_point) {
        (Some(t), Some(p)) => format!("Add {cmd} '{t}' at {}", p.raw),
        (Some(t), None) => format!("Add {cmd} '{t}'"),
        (None, Some(p)) => format!("Add {cmd} at {}", p.raw),
        (None, None) => format!("Add {cmd}"),
    };
    ExtractedCommand {
        operation: TypedOperation::Text {
            command: cmd.to_owned(),
            insertion_point,
            text_value,
        },
        summary,
        notes: Vec::new(),
    }
}
