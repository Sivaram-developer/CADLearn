//! Drawing-entity command extractors (`LINE`, `PLINE`, `CIRCLE`, `ARC`, `RECTANG`, `XLINE`).

use cadl_log_parser::{CommandBlockDto, LogRecordDto, ParsedInput};

use crate::dto::{EpistemicTag, TypedOperation};

use super::{ExtractedCommand, coord_param, numeric_param, owning_prompt_lower};

pub(super) fn extract_line(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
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

pub(super) fn extract_pline(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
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

pub(super) fn extract_circle(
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

pub(super) fn extract_arc(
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

pub(super) fn extract_rectang(
    block: &CommandBlockDto,
    epistemic: EpistemicTag,
) -> ExtractedCommand {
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

pub(super) fn extract_xline(block: &CommandBlockDto, epistemic: EpistemicTag) -> ExtractedCommand {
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
