//! Drawing-setup and organization command extractors (`LIMITS`, `UNITS`, `DIMSTYLE`,
//! `LAYER`/`CLAYER`).

use cadl_log_parser::{CommandBlockDto, LogRecordDto, ParsedInput};

use crate::dto::{EpistemicTag, TypedOperation};

use super::{ExtractedCommand, coord_param, numeric_param, owning_prompt_lower};

pub(super) fn extract_limits(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
    let mut lower_left = None;
    let mut upper_right = None;
    let mut mode = None;

    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::Coordinate { .. } => {
                if let Some(pt) = coord_param(entry, epistemic) {
                    if lower_left.is_none() {
                        lower_left = Some(pt);
                    } else if upper_right.is_none() {
                        upper_right = Some(pt);
                    }
                }
            }
            ParsedInput::OptionKeyword { matched_option, .. } => {
                mode = Some(matched_option.clone());
            }
            _ => {}
        }
    }

    let summary = match (&lower_left, &upper_right, &mode) {
        (Some(ll), Some(ur), _) => format!("Set drawing LIMITS from {} to {}", ll.raw, ur.raw),
        (_, _, Some(m)) => format!("Set drawing LIMITS mode to {m}"),
        (Some(ll), None, None) => format!("Set drawing LIMITS lower-left to {}", ll.raw),
        _ => "Configure drawing LIMITS".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::Limits {
            lower_left,
            upper_right,
            mode,
        },
        summary,
        notes: Vec::new(),
    }
}

pub(super) fn extract_units(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut length_format = None;
    let mut length_precision = None;
    let mut angle_format = None;
    let mut angle_precision = None;
    let mut angle_direction = None;
    let mut clockwise = None;

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::Number { .. } => {
                if let Some(n) = numeric_param(entry, epistemic) {
                    if prompt.contains("digits to right") {
                        length_precision = Some(n);
                    } else if prompt.contains("fractional places") {
                        angle_precision = Some(n);
                    } else if prompt.contains("direction for angle") {
                        angle_direction = Some(n);
                    } else if prompt.contains("choice, 1 to 5") {
                        if length_format.is_none() {
                            length_format = Some(n);
                        } else if angle_format.is_none() {
                            angle_format = Some(n);
                        }
                    }
                }
            }
            ParsedInput::OptionKeyword { matched_option, .. } if prompt.contains("clockwise") => {
                if matched_option.eq_ignore_ascii_case("yes") {
                    clockwise = Some(true);
                } else if matched_option.eq_ignore_ascii_case("no") {
                    clockwise = Some(false);
                }
            }
            ParsedInput::FreeText { raw } if prompt.contains("clockwise") => {
                let t = raw.trim().to_ascii_lowercase();
                if t == "y" || t == "yes" {
                    clockwise = Some(true);
                } else if t == "n" || t == "no" {
                    clockwise = Some(false);
                }
            }
            _ => {}
        }
    }

    let mut parts = Vec::new();
    if let Some(lf) = &length_format {
        let label = match lf.raw.as_str() {
            "1" => "Scientific",
            "2" => "Decimal",
            "3" => "Engineering",
            "4" => "Architectural",
            "5" => "Fractional",
            other => other,
        };
        parts.push(format!("length: {label}"));
    }
    if let Some(lp) = &length_precision {
        parts.push(format!("precision {}", lp.raw));
    }
    if let Some(af) = &angle_format {
        let label = match af.raw.as_str() {
            "1" => "Decimal degrees",
            "2" => "DMS",
            "3" => "Grads",
            "4" => "Radians",
            "5" => "Surveyor",
            other => other,
        };
        parts.push(format!("angles: {label}"));
    }
    if let Some(ap) = &angle_precision {
        parts.push(format!("angle precision {}", ap.raw));
    }
    if let Some(cw) = clockwise {
        parts.push(format!("clockwise: {}", if cw { "Yes" } else { "No" }));
    }

    let summary = if parts.is_empty() {
        "Configure drawing UNITS".to_owned()
    } else {
        format!("Configure UNITS ({})", parts.join(", "))
    };
    ExtractedCommand {
        operation: TypedOperation::Units {
            length_format,
            length_precision,
            angle_format,
            angle_precision,
            angle_direction,
            clockwise,
        },
        summary,
        notes: Vec::new(),
    }
}

pub(super) fn extract_dimstyle(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
) -> ExtractedCommand {
    let mut action = None;
    let mut style_name = None;

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } if action.is_none() => {
                action = Some(matched_option.clone());
            }
            ParsedInput::FreeText { raw } | ParsedInput::Number { raw, .. } => {
                let t = raw.trim();
                if !t.is_empty() && (prompt.contains("name") || prompt.contains("style")) {
                    style_name = Some(t.to_owned());
                }
            }
            _ => {}
        }
    }

    if style_name.is_none() {
        for &rec_idx in &block.record_indices {
            if let Some(rec) = records.get(rec_idx)
                && let Some(rest) = rec.raw_text.trim().strip_prefix("Current dimension style:")
            {
                let name = rest.split_whitespace().next().unwrap_or("").trim();
                if !name.is_empty() {
                    style_name = Some(name.to_owned());
                    break;
                }
            }
        }
    }

    let summary = match (&action, &style_name) {
        (Some(act), Some(st)) => format!("DIMSTYLE {act} (style '{st}')"),
        (Some(act), None) => format!("DIMSTYLE {act}"),
        (None, Some(st)) => format!("Manage DIMSTYLE '{st}'"),
        (None, None) => "Manage DIMSTYLE".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::DimStyle { action, style_name },
        summary,
        notes: Vec::new(),
    }
}

pub(super) fn extract_layer(
    cmd: &str,
    block: &CommandBlockDto,
    records: &[LogRecordDto],
) -> ExtractedCommand {
    let mut target_layer = None;
    let mut options = Vec::new();

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } => {
                options.push(matched_option.clone());
            }
            ParsedInput::FreeText { raw } | ParsedInput::Number { raw, .. } => {
                let t = raw.trim();
                if !t.is_empty()
                    && (cmd == "CLAYER" || prompt.contains("layer") || prompt.contains("name"))
                    && target_layer.is_none()
                {
                    target_layer = Some(t.to_owned());
                }
            }
            _ => {}
        }
    }

    let summary = match &target_layer {
        Some(name) => format!("{cmd}: target layer '{name}'"),
        None if !options.is_empty() => format!("{cmd} ({})", options.join(", ")),
        None => format!("Manage layers ({cmd})"),
    };
    ExtractedCommand {
        operation: TypedOperation::Layer {
            target_layer,
            options,
        },
        summary,
        notes: Vec::new(),
    }
}

pub(super) fn extract_insert(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut block_name = None;
    let mut insertion_point = None;
    let mut scale_x = None;
    let mut scale_y = None;
    let mut rotation_deg = None;

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::FreeText { raw } | ParsedInput::Number { raw, .. }
                if block_name.is_none() && prompt.contains("block name") =>
            {
                let t = raw.trim();
                if !t.is_empty() {
                    block_name = Some(t.to_owned());
                }
            }
            ParsedInput::Coordinate { .. } if insertion_point.is_none() => {
                insertion_point = coord_param(entry, epistemic);
            }
            ParsedInput::Number { .. } => {
                if let Some(n) = numeric_param(entry, epistemic) {
                    if prompt.contains("x scale") && scale_x.is_none() {
                        scale_x = Some(n);
                    } else if prompt.contains("y scale") && scale_y.is_none() {
                        scale_y = Some(n);
                    } else if prompt.contains("rotation") && rotation_deg.is_none() {
                        rotation_deg = Some(n);
                    }
                }
            }
            _ => {}
        }
    }

    let summary = match (&block_name, &insertion_point) {
        (Some(name), Some(pt)) => format!("INSERT block '{name}' at {}", pt.raw),
        (Some(name), None) => format!("INSERT block '{name}'"),
        (None, Some(pt)) => format!("INSERT block at {}", pt.raw),
        (None, None) => "INSERT block reference".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::Insert {
            block_name,
            insertion_point,
            scale_x,
            scale_y,
            rotation_deg,
        },
        summary,
        notes: Vec::new(),
    }
}
