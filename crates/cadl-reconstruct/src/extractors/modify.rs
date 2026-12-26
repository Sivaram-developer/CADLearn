//! Geometry-modification command extractors (`OFFSET`, `TRIM`, `FILLET`, `CHAMFER`, `COPY`,
//! `MOVE`, `MIRROR`, `ROTATE`, `UNDO`/`REDO`/`OOPS`, `ERASE`).

use cadl_log_parser::{CommandBlockDto, LogRecordDto, ParsedInput};

use crate::dto::{EpistemicTag, TypedOperation};

use super::{ExtractedCommand, coord_param, numeric_param, owning_prompt_lower};

pub(super) fn extract_offset(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
    let mut distance = None;
    let mut through_mode = false;
    let mut options = Vec::new();

    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::Number { .. } if distance.is_none() => {
                distance = numeric_param(entry, epistemic);
            }
            ParsedInput::OptionKeyword { matched_option, .. } => {
                if matched_option.eq_ignore_ascii_case("through") {
                    through_mode = true;
                }
                options.push(matched_option.clone());
            }
            _ => {}
        }
    }

    let summary = if let Some(d) = &distance {
        format!("OFFSET by distance {}", d.raw)
    } else if through_mode {
        "OFFSET using Through mode".to_owned()
    } else {
        "OFFSET (distance not captured in command log)".to_owned()
    };
    let notes = vec![
        "Standard AutoCAD LOGFILEON does not record which object or side was clicked for OFFSET."
            .to_owned(),
    ];
    ExtractedCommand {
        operation: TypedOperation::Offset {
            distance,
            through_mode,
            options,
        },
        summary,
        notes,
    }
}

pub(super) fn extract_trim(block: &CommandBlockDto) -> ExtractedCommand {
    let mut options = Vec::new();
    let mut selection_notes = Vec::new();
    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } => {
                options.push(matched_option.clone());
            }
            ParsedInput::FreeText { raw } | ParsedInput::Coordinate { raw, .. } => {
                let t = raw.trim();
                if !t.is_empty() {
                    selection_notes.push(t.to_owned());
                }
            }
            _ => {}
        }
    }
    let summary = if options.is_empty() {
        "TRIM geometry".to_owned()
    } else {
        format!("TRIM geometry (options: {})", options.join(", "))
    };
    let notes = vec![
        "TRIM target entities are picked graphically and not listed by handle in LOGFILEON."
            .to_owned(),
    ];
    ExtractedCommand {
        operation: TypedOperation::Trim {
            options,
            selection_notes,
        },
        summary,
        notes,
    }
}

pub(super) fn extract_extend(block: &CommandBlockDto) -> ExtractedCommand {
    let mut options = Vec::new();
    let mut selection_notes = Vec::new();
    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } => {
                options.push(matched_option.clone());
            }
            ParsedInput::FreeText { raw } | ParsedInput::Coordinate { raw, .. } => {
                let t = raw.trim();
                if !t.is_empty() {
                    selection_notes.push(t.to_owned());
                }
            }
            _ => {}
        }
    }
    let summary = if options.is_empty() {
        "EXTEND geometry".to_owned()
    } else {
        format!("EXTEND geometry (options: {})", options.join(", "))
    };
    let notes = vec![
        "EXTEND boundary/target entities are picked graphically and not listed by handle in LOGFILEON."
            .to_owned(),
    ];
    ExtractedCommand {
        operation: TypedOperation::Extend {
            options,
            selection_notes,
        },
        summary,
        notes,
    }
}

pub(super) fn extract_fillet(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut radius = None;
    let mut options = Vec::new();
    let mut expect_radius = false;

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        if prompt.contains("fillet radius") {
            expect_radius = true;
        }
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } => {
                if matched_option.eq_ignore_ascii_case("radius") {
                    expect_radius = true;
                }
                options.push(matched_option.clone());
            }
            ParsedInput::Number { .. } if expect_radius || radius.is_none() => {
                radius = numeric_param(entry, epistemic);
                expect_radius = false;
            }
            _ => {}
        }
    }

    let summary = match &radius {
        Some(r) => format!("FILLET with radius {}", r.raw),
        None => "FILLET using active radius (radius not entered in log)".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::Fillet { radius, options },
        summary,
        notes: vec![
            "FILLET target entity handles are omitted from standard LOGFILEON transcripts."
                .to_owned(),
        ],
    }
}

pub(super) fn extract_chamfer(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut distances = Vec::new();
    let mut angle_deg = None;
    let mut options = Vec::new();
    let mut angle_mode = false;

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        if prompt.contains("chamfer length") || prompt.contains("chamfer distance") {
            angle_mode = false;
        } else if prompt.contains("chamfer angle") {
            angle_mode = true;
        }
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } => {
                if matched_option.eq_ignore_ascii_case("angle") {
                    angle_mode = true;
                } else if matched_option.eq_ignore_ascii_case("distance") {
                    angle_mode = false;
                }
                options.push(matched_option.clone());
            }
            ParsedInput::Number { .. } => {
                if let Some(n) = numeric_param(entry, epistemic) {
                    if angle_mode && angle_deg.is_none() {
                        angle_deg = Some(n);
                    } else {
                        distances.push(n);
                    }
                }
            }
            _ => {}
        }
    }

    let summary = match (distances.as_slice(), &angle_deg) {
        ([len], Some(a)) => format!("CHAMFER with length {} and angle {} deg", len.raw, a.raw),
        (ds, _) if !ds.is_empty() => {
            let raw: Vec<&str> = ds.iter().map(|d| d.raw.as_str()).collect();
            format!("CHAMFER with distance(s) {}", raw.join(", "))
        }
        ([], Some(a)) => format!("CHAMFER with angle {} deg", a.raw),
        _ => "CHAMFER using active settings".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::Chamfer {
            distances,
            angle_deg,
            options,
        },
        summary,
        notes: vec![
            "CHAMFER target entity handles are omitted from standard LOGFILEON transcripts."
                .to_owned(),
        ],
    }
}

pub(super) fn extract_copy(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
    let mut base_point = None;
    let mut displacements = Vec::new();
    let mut options = Vec::new();

    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::Coordinate { .. } => {
                if let Some(pt) = coord_param(entry, epistemic) {
                    if base_point.is_none() {
                        base_point = Some(pt);
                    } else {
                        displacements.push(pt);
                    }
                }
            }
            ParsedInput::OptionKeyword { matched_option, .. } => {
                options.push(matched_option.clone());
            }
            _ => {}
        }
    }

    let summary = match (&base_point, displacements.first()) {
        (Some(b), Some(d)) => format!(
            "COPY from {} to {} ({} placement(s))",
            b.raw,
            d.raw,
            displacements.len()
        ),
        (Some(b), None) => format!("COPY with base point {}", b.raw),
        _ => "COPY objects (points not captured in command log)".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::Copy {
            base_point,
            displacements,
            options,
        },
        summary,
        notes: vec![
            "COPY selection-set entity handles are omitted from standard LOGFILEON transcripts."
                .to_owned(),
        ],
    }
}

pub(super) fn extract_move(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
    let mut base_point = None;
    let mut displacement = None;

    for entry in &block.inputs {
        if let Some(pt) = coord_param(entry, epistemic) {
            if base_point.is_none() {
                base_point = Some(pt);
            } else if displacement.is_none() {
                displacement = Some(pt);
            }
        }
    }

    let summary = match (&base_point, &displacement) {
        (Some(b), Some(d)) => format!("MOVE from {} to {}", b.raw, d.raw),
        (Some(b), None) => format!("MOVE with base point {}", b.raw),
        _ => "MOVE objects (points not captured in command log)".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::Move {
            base_point,
            displacement,
        },
        summary,
        notes: vec![
            "MOVE selection-set entity handles are omitted from standard LOGFILEON transcripts."
                .to_owned(),
        ],
    }
}

pub(super) fn extract_mirror(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut first_point = None;
    let mut second_point = None;
    let mut erase_source = None;

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::Coordinate { .. } => {
                if let Some(pt) = coord_param(entry, epistemic) {
                    if first_point.is_none() {
                        first_point = Some(pt);
                    } else if second_point.is_none() {
                        second_point = Some(pt);
                    }
                }
            }
            ParsedInput::OptionKeyword { matched_option, .. }
                if prompt.contains("erase source") =>
            {
                if matched_option.eq_ignore_ascii_case("yes") {
                    erase_source = Some(true);
                } else if matched_option.eq_ignore_ascii_case("no") {
                    erase_source = Some(false);
                }
            }
            ParsedInput::FreeText { raw } if prompt.contains("erase source") => {
                let t = raw.trim().to_ascii_lowercase();
                if t == "y" || t == "yes" {
                    erase_source = Some(true);
                } else if t == "n" || t == "no" {
                    erase_source = Some(false);
                }
            }
            _ => {}
        }
    }

    let summary = match (&first_point, &second_point, erase_source) {
        (Some(a), Some(b), Some(true)) => {
            format!("MIRROR across {} -> {} (erase source: Yes)", a.raw, b.raw)
        }
        (Some(a), Some(b), Some(false)) => {
            format!("MIRROR across {} -> {} (keep source)", a.raw, b.raw)
        }
        (Some(a), Some(b), None) => format!("MIRROR across {} -> {}", a.raw, b.raw),
        _ => "MIRROR objects".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::Mirror {
            first_point,
            second_point,
            erase_source,
        },
        summary,
        notes: vec![
            "MIRROR selection-set entity handles are omitted from standard LOGFILEON transcripts."
                .to_owned(),
        ],
    }
}

pub(super) fn extract_rotate(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
    let mut base_point = None;
    let mut angle_deg = None;
    let mut reference_mode = false;

    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::Coordinate { .. } if base_point.is_none() => {
                base_point = coord_param(entry, epistemic);
            }
            ParsedInput::Number { .. } if angle_deg.is_none() => {
                angle_deg = numeric_param(entry, epistemic);
            }
            ParsedInput::OptionKeyword { matched_option, .. }
                if matched_option.eq_ignore_ascii_case("reference") =>
            {
                reference_mode = true;
            }
            _ => {}
        }
    }

    let summary = match (&base_point, &angle_deg) {
        (Some(b), Some(a)) => format!("ROTATE around {} by {} deg", b.raw, a.raw),
        (None, Some(a)) => format!("ROTATE by {} deg", a.raw),
        (Some(b), None) => format!("ROTATE around {} (angle not logged)", b.raw),
        (None, None) => "ROTATE objects".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::Rotate {
            base_point,
            angle_deg,
            reference_mode,
        },
        summary,
        notes: vec![
            "ROTATE selection-set entity handles are omitted from standard LOGFILEON transcripts."
                .to_owned(),
        ],
    }
}

pub(super) fn extract_undo_or_redo(cmd: &str, block: &CommandBlockDto) -> ExtractedCommand {
    let mut count = None;
    let mut options = Vec::new();
    let mut saw_non_empty_input = false;

    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::Number { value, .. } => {
                saw_non_empty_input = true;
                if value.is_finite() && *value >= 1.0 && *value <= f64::from(u32::MAX) {
                    let rounded = value.round();
                    if (value - rounded).abs() <= 1e-9 {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        {
                            count = Some(rounded as u32);
                        }
                    }
                }
            }
            ParsedInput::FreeText { raw } => {
                if !raw.trim().is_empty() {
                    saw_non_empty_input = true;
                }
            }
            ParsedInput::OptionKeyword { matched_option, .. } => {
                options.push(matched_option.clone());
            }
            _ => {}
        }
    }

    if !saw_non_empty_input
        && count.is_none()
        && options.is_empty()
        && (cmd == "UNDO" || cmd == "REDO")
    {
        count = Some(1);
    }

    let summary = match (cmd, count) {
        ("UNDO", Some(n)) => format!("UNDO last {n} operation(s)"),
        ("UNDO", None) if !options.is_empty() => format!("UNDO ({})", options.join(", ")),
        ("REDO", Some(n)) => format!("REDO {n} operation(s)"),
        _ => cmd.to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::UndoOrRedo {
            command: cmd.to_owned(),
            count,
            options,
        },
        summary,
        notes: Vec::new(),
    }
}

pub(super) fn extract_erase(block: &CommandBlockDto) -> ExtractedCommand {
    let mut options = Vec::new();
    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } => {
                options.push(matched_option.clone());
            }
            ParsedInput::FreeText { raw } => {
                let t = raw.trim();
                if !t.is_empty() {
                    options.push(t.to_owned());
                }
            }
            _ => {}
        }
    }
    let summary = "ERASE selected object(s)".to_owned();
    let notes = vec!["Standard LOGFILEON does not list the handles of erased entities.".to_owned()];
    ExtractedCommand {
        operation: TypedOperation::Erase { options },
        summary,
        notes,
    }
}
