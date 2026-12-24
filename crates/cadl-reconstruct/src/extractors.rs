//! Deterministic per-command typed parameter extractors over `cadl-log-parser` blocks.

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
        "LINE" => extract_line(block, base_epistemic),
        "PLINE" => extract_pline(block, base_epistemic),
        "CIRCLE" => extract_circle(block, records, base_epistemic),
        "ARC" => extract_arc(block, records, base_epistemic),
        "RECTANG" => extract_rectang(block, base_epistemic),
        "OFFSET" => extract_offset(block, base_epistemic),
        "TRIM" => extract_trim(block),
        "FILLET" => extract_fillet(block, records, base_epistemic),
        "CHAMFER" => extract_chamfer(block, records, base_epistemic),
        "COPY" => extract_copy(block, base_epistemic),
        "MOVE" => extract_move(block, base_epistemic),
        "MIRROR" => extract_mirror(block, records, base_epistemic),
        "ROTATE" => extract_rotate(block, base_epistemic),
        "HATCH" => extract_hatch(block, records, base_epistemic),
        "LIMITS" => extract_limits(block, base_epistemic),
        "UNITS" => extract_units(block, records, base_epistemic),
        "DIMSTYLE" => extract_dimstyle(block, records),
        "XLINE" => extract_xline(block, base_epistemic),
        "LAYER" | "CLAYER" => extract_layer(cmd, block, records),
        "DIMENSION" | "DIMLINEAR" | "DIMALIGNED" | "DIMRADIUS" | "DIMDIAMETER" | "DIMANGULAR"
        | "DIMORDINATE" => extract_dimension(cmd, block, records, base_epistemic),
        "UNDO" | "REDO" | "OOPS" => extract_undo_or_redo(cmd, block),
        "ERASE" => extract_erase(block),
        _ => extract_generic(cmd, block),
    }
}

fn coord_param(entry: &InputEntryDto, epistemic: EpistemicTag) -> Option<CoordParamDto> {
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

fn numeric_param(entry: &InputEntryDto, epistemic: EpistemicTag) -> Option<NumericParamDto> {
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
fn owning_prompt_lower(entry: &InputEntryDto, records: &[LogRecordDto]) -> String {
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

fn extract_line(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
    let mut points = Vec::new();
    let mut closed = false;
    for entry in &block.inputs {
        if let Some(pt) = coord_param(entry, epistemic) {
            points.push(pt);
        } else if let ParsedInput::OptionKeyword { matched_option, .. } = &entry.input
            && matched_option.eq_ignore_ascii_case("close")
        {
            closed = true;
        }
    }
    let summary = if points.is_empty() {
        "Draw LINE (coordinates not captured in command log)".to_owned()
    } else {
        let chain: Vec<&str> = points.iter().map(|p| p.raw.as_str()).collect();
        if closed {
            format!(
                "Draw closed LINE chain through {} (Close)",
                chain.join(" -> ")
            )
        } else {
            format!("Draw LINE through {}", chain.join(" -> "))
        }
    };
    let mut notes = Vec::new();
    if points.is_empty() {
        notes.push("LINE invoked without textual coordinates (likely mouse picks).".to_owned());
    }
    ExtractedCommand {
        operation: TypedOperation::Line { points, closed },
        summary,
        notes,
    }
}

fn extract_pline(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
    let mut points = Vec::new();
    let mut closed = false;
    let mut arc_mode_used = false;
    let mut width_specified = false;
    for entry in &block.inputs {
        if let Some(pt) = coord_param(entry, epistemic) {
            points.push(pt);
        } else if let ParsedInput::OptionKeyword { matched_option, .. } = &entry.input {
            let opt = matched_option.to_ascii_lowercase();
            if opt == "close" {
                closed = true;
            } else if opt == "arc" {
                arc_mode_used = true;
            } else if opt == "width" || opt == "halfwidth" {
                width_specified = true;
            }
        }
    }
    let summary = if points.is_empty() {
        "Draw PLINE (vertices not captured in command log)".to_owned()
    } else {
        let chain: Vec<&str> = points.iter().map(|p| p.raw.as_str()).collect();
        format!(
            "Draw {}PLINE through {}",
            if closed { "closed " } else { "" },
            chain.join(" -> ")
        )
    };
    let mut notes = Vec::new();
    if points.is_empty() {
        notes.push("PLINE vertices were not entered textually.".to_owned());
    }
    ExtractedCommand {
        operation: TypedOperation::Pline {
            points,
            closed,
            arc_mode_used,
            width_specified,
        },
        summary,
        notes,
    }
}

fn extract_circle(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut center = None;
    let mut radius = None;
    let mut diameter = None;
    let mut mode = None;
    let mut diameter_mode = false;

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        if prompt.contains("diameter of circle") {
            diameter_mode = true;
        }
        match &entry.input {
            ParsedInput::Coordinate { .. } if center.is_none() => {
                center = coord_param(entry, epistemic);
            }
            ParsedInput::OptionKeyword { matched_option, .. } => {
                let lower = matched_option.to_ascii_lowercase();
                if lower == "diameter" {
                    diameter_mode = true;
                } else {
                    mode = Some(matched_option.clone());
                }
            }
            ParsedInput::Number { .. } => {
                if let Some(num) = numeric_param(entry, epistemic) {
                    if diameter_mode {
                        diameter = Some(num);
                    } else if radius.is_none() {
                        radius = Some(num);
                    }
                }
            }
            _ => {}
        }
    }

    let summary = match (&center, &radius, &diameter) {
        (Some(c), Some(r), _) => format!("Draw CIRCLE at {} with radius {}", c.raw, r.raw),
        (Some(c), None, Some(d)) => format!("Draw CIRCLE at {} with diameter {}", c.raw, d.raw),
        (Some(c), None, None) => format!("Draw CIRCLE at {} (radius not logged)", c.raw),
        (None, Some(r), _) => format!("Draw CIRCLE with radius {} (center not logged)", r.raw),
        (None, None, Some(d)) => {
            format!("Draw CIRCLE with diameter {} (center not logged)", d.raw)
        }
        (None, None, None) => "Draw CIRCLE (parameters not captured in command log)".to_owned(),
    };
    let mut notes = Vec::new();
    if center.is_none() || (radius.is_none() && diameter.is_none()) {
        notes.push("One or more CIRCLE parameters were omitted or picked graphically.".to_owned());
    }
    ExtractedCommand {
        operation: TypedOperation::Circle {
            center,
            radius,
            diameter,
            mode,
        },
        summary,
        notes,
    }
}

fn extract_arc(
    block: &CommandBlockDto,
    records: &[LogRecordDto],
    epistemic: EpistemicTag,
) -> ExtractedCommand {
    let mut points = Vec::new();
    let mut radius = None;
    let mut angle_deg = None;
    let mut mode = None;
    let mut expect_radius = false;
    let mut expect_angle = false;

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        if prompt.contains("radius") {
            expect_radius = true;
            expect_angle = false;
        } else if prompt.contains("angle") {
            expect_angle = true;
            expect_radius = false;
        }
        match &entry.input {
            ParsedInput::Coordinate { .. } => {
                if let Some(pt) = coord_param(entry, epistemic) {
                    points.push(pt);
                }
            }
            ParsedInput::OptionKeyword { matched_option, .. } => {
                let lower = matched_option.to_ascii_lowercase();
                if lower == "radius" {
                    expect_radius = true;
                } else if lower == "angle" {
                    expect_angle = true;
                } else if mode.is_none() {
                    mode = Some(matched_option.clone());
                }
            }
            ParsedInput::Number { .. } => {
                if let Some(num) = numeric_param(entry, epistemic) {
                    if expect_radius {
                        radius = Some(num);
                        expect_radius = false;
                    } else if expect_angle {
                        angle_deg = Some(num);
                        expect_angle = false;
                    }
                }
            }
            _ => {}
        }
    }

    let summary = if points.is_empty() && radius.is_none() && angle_deg.is_none() {
        "Draw ARC (parameters not captured in command log)".to_owned()
    } else {
        let mut parts = Vec::new();
        if !points.is_empty() {
            let pts: Vec<&str> = points.iter().map(|p| p.raw.as_str()).collect();
            parts.push(format!("points {}", pts.join(" -> ")));
        }
        if let Some(r) = &radius {
            parts.push(format!("radius {}", r.raw));
        }
        if let Some(a) = &angle_deg {
            parts.push(format!("angle {} deg", a.raw));
        }
        format!("Draw ARC ({})", parts.join(", "))
    };
    ExtractedCommand {
        operation: TypedOperation::Arc {
            points,
            radius,
            angle_deg,
            mode,
        },
        summary,
        notes: Vec::new(),
    }
}

fn extract_rectang(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
    let mut first_corner = None;
    let mut second_corner = None;
    let mut dims_mode = false;
    let mut dim_nums = Vec::new();
    let mut options = Vec::new();

    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::Coordinate { .. } => {
                if let Some(pt) = coord_param(entry, epistemic) {
                    if first_corner.is_none() {
                        first_corner = Some(pt);
                    } else if second_corner.is_none() {
                        second_corner = Some(pt);
                    }
                }
            }
            ParsedInput::OptionKeyword { matched_option, .. } => {
                if matched_option.eq_ignore_ascii_case("dimensions") {
                    dims_mode = true;
                }
                options.push(matched_option.clone());
            }
            ParsedInput::Number { .. } if dims_mode => {
                if let Some(n) = numeric_param(entry, epistemic) {
                    dim_nums.push(n);
                }
            }
            _ => {}
        }
    }

    let dimensions = if dim_nums.len() >= 2 {
        Some((dim_nums[0].clone(), dim_nums[1].clone()))
    } else {
        None
    };

    let summary = match (&first_corner, &second_corner, &dimensions) {
        (Some(a), Some(b), _) => format!("Draw RECTANG from {} to {}", a.raw, b.raw),
        (Some(a), None, Some((w, h))) => {
            format!(
                "Draw RECTANG from {} with dimensions {} x {}",
                a.raw, w.raw, h.raw
            )
        }
        (Some(a), None, None) => format!(
            "Draw RECTANG starting at {} (second corner not logged)",
            a.raw
        ),
        _ => "Draw RECTANG (corners not captured in command log)".to_owned(),
    };
    ExtractedCommand {
        operation: TypedOperation::Rectang {
            first_corner,
            second_corner,
            dimensions,
            options,
        },
        summary,
        notes: Vec::new(),
    }
}

fn extract_offset(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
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

fn extract_trim(block: &CommandBlockDto) -> ExtractedCommand {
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

fn extract_fillet(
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
        notes: Vec::new(),
    }
}

fn extract_chamfer(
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
        if prompt.contains("angle") {
            angle_mode = true;
        } else if prompt.contains("chamfer distance") {
            angle_mode = false;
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

    let summary = if !distances.is_empty() {
        let ds: Vec<&str> = distances.iter().map(|d| d.raw.as_str()).collect();
        format!("CHAMFER with distance(s) {}", ds.join(", "))
    } else if let Some(a) = &angle_deg {
        format!("CHAMFER with angle {} deg", a.raw)
    } else {
        "CHAMFER using active settings".to_owned()
    };
    ExtractedCommand {
        operation: TypedOperation::Chamfer {
            distances,
            angle_deg,
            options,
        },
        summary,
        notes: Vec::new(),
    }
}

fn extract_copy(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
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
        notes: Vec::new(),
    }
}

fn extract_move(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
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
        notes: Vec::new(),
    }
}

fn extract_mirror(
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
        notes: Vec::new(),
    }
}

fn extract_rotate(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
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
        notes: Vec::new(),
    }
}

fn extract_hatch(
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

fn extract_limits(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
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

fn extract_units(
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

fn extract_dimstyle(block: &CommandBlockDto, records: &[LogRecordDto]) -> ExtractedCommand {
    let mut action = None;
    let mut style_name = None;

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } if action.is_none() => {
                action = Some(matched_option.clone());
            }
            ParsedInput::FreeText { raw } => {
                let t = raw.trim();
                if !t.is_empty() && (prompt.contains("name") || prompt.contains("style")) {
                    style_name = Some(t.to_owned());
                }
            }
            _ => {}
        }
    }

    // Check current style echo if not explicitly entered.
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

fn extract_xline(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
    let mut orientation = None;
    let mut through_points = Vec::new();

    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } if orientation.is_none() => {
                orientation = Some(matched_option.clone());
            }
            ParsedInput::Coordinate { .. } => {
                if let Some(pt) = coord_param(entry, epistemic) {
                    through_points.push(pt);
                }
            }
            _ => {}
        }
    }

    let orient_label = match orientation.as_deref() {
        Some("Hor") => "Horizontal ",
        Some("Ver") => "Vertical ",
        Some("Ang") => "Angular ",
        Some("Bisect") => "Bisecting ",
        Some("Offset") => "Offset ",
        Some(other) => other,
        None => "",
    };
    let summary = if through_points.is_empty() {
        format!("Draw {orient_label}XLINE")
    } else {
        let pts: Vec<&str> = through_points.iter().map(|p| p.raw.as_str()).collect();
        format!("Draw {orient_label}XLINE through {}", pts.join(", "))
    };
    ExtractedCommand {
        operation: TypedOperation::Xline {
            orientation,
            through_points,
        },
        summary,
        notes: Vec::new(),
    }
}

fn extract_layer(cmd: &str, block: &CommandBlockDto, records: &[LogRecordDto]) -> ExtractedCommand {
    let mut target_layer = None;
    let mut options = Vec::new();

    for entry in &block.inputs {
        let prompt = owning_prompt_lower(entry, records);
        match &entry.input {
            ParsedInput::OptionKeyword { matched_option, .. } => {
                options.push(matched_option.clone());
            }
            ParsedInput::FreeText { raw } => {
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

fn extract_dimension(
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
            ParsedInput::FreeText { raw } if prompt.contains("dimension text") => {
                let t = raw.trim();
                if !t.is_empty() {
                    text_override = Some(t.to_owned());
                }
            }
            _ => {}
        }
    }

    // Check AutoCAD's literal `Dimension text = ...` status echo inside this command block.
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

fn extract_undo_or_redo(cmd: &str, block: &CommandBlockDto) -> ExtractedCommand {
    let mut count = None;
    let mut options = Vec::new();

    for entry in &block.inputs {
        match &entry.input {
            ParsedInput::Number { value, .. }
                if value.is_finite() && *value >= 1.0 && *value <= f64::from(u32::MAX) =>
            {
                let rounded = value.round();
                if (value - rounded).abs() <= 1e-9 {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    {
                        count = Some(rounded as u32);
                    }
                }
            }
            ParsedInput::OptionKeyword { matched_option, .. } => {
                options.push(matched_option.clone());
            }
            _ => {}
        }
    }

    if count.is_none() && options.is_empty() && (cmd == "UNDO" || cmd == "REDO") {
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

fn extract_erase(block: &CommandBlockDto) -> ExtractedCommand {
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
