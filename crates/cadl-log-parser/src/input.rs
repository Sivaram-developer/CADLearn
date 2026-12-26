//! Deterministic parsing of AutoCAD command-line inputs, coordinates, and numeric values.
//!
//! Every parsed representation retains the exact verbatim `raw` text so formatting and precision
//! are never lost. Non-finite numbers (`NaN`, `inf`, overflow) are never accepted as numeric values.

use serde::{Deserialize, Serialize};

/// Structured coordinate representation parsed from an AutoCAD command-line input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CoordinateInput {
    /// Absolute Cartesian coordinates (`x,y` or `x,y,z`).
    AbsoluteCartesian {
        /// X coordinate.
        x: f64,
        /// Y coordinate.
        y: f64,
        /// Optional Z coordinate.
        z: Option<f64>,
    },
    /// Relative Cartesian offset (`@dx,dy` or `@dx,dy,dz`).
    RelativeCartesian {
        /// Delta X.
        dx: f64,
        /// Delta Y.
        dy: f64,
        /// Optional delta Z.
        dz: Option<f64>,
    },
    /// Absolute polar coordinates (`distance<angle_deg`).
    AbsolutePolar {
        /// Radial distance.
        distance: f64,
        /// Angle in degrees as entered.
        angle_deg: f64,
    },
    /// Relative polar coordinates (`@distance<angle_deg`).
    RelativePolar {
        /// Radial distance.
        distance: f64,
        /// Angle in degrees as entered.
        angle_deg: f64,
    },
}

/// Classification of a single user input token/line following a prompt or inline after `:`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ParsedInput {
    /// Empty input (Enter pressed to accept default, end command, or repeat).
    EmptyEnter {
        /// Exact raw text (empty or whitespace).
        raw: String,
    },
    /// Cancellation marker (`*Cancel*`, `<Esc>`, etc.).
    Cancellation {
        /// Exact raw text.
        raw: String,
    },
    /// Parsed 2D/3D Cartesian or 2D polar coordinate.
    Coordinate {
        /// Exact raw text as written in the log.
        raw: String,
        /// Structured coordinate value.
        value: CoordinateInput,
    },
    /// Single finite numeric parameter (e.g. offset distance, radius, angle, fillet radius).
    Number {
        /// Exact raw text as written in the log.
        raw: String,
        /// Parsed finite `f64`.
        value: f64,
    },
    /// Option keyword matched against the active prompt's `[...]` options.
    OptionKeyword {
        /// Exact raw text as written in the log.
        raw: String,
        /// Canonical option text from the prompt when matched.
        matched_option: String,
    },
    /// Unstructured text or input not unambiguously recognised as coordinate, number, or option.
    FreeText {
        /// Exact raw text as written in the log.
        raw: String,
    },
}

impl ParsedInput {
    /// Returns the original verbatim text of this input.
    #[must_use]
    pub fn raw(&self) -> &str {
        match self {
            Self::EmptyEnter { raw }
            | Self::Cancellation { raw }
            | Self::Coordinate { raw, .. }
            | Self::Number { raw, .. }
            | Self::OptionKeyword { raw, .. }
            | Self::FreeText { raw } => raw,
        }
    }
}

/// Returns `true` for explicit cancellation markers that cannot be ordinary free-form text.
#[must_use]
pub(crate) fn is_explicit_cancellation_line(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "*cancel*" | "<esc>" | "*escape*" | "*cancelled*"
    ) || lower.ends_with("*cancel*")
}

/// Returns `true` when `trimmed` represents an explicit command cancellation echo.
#[must_use]
pub(crate) fn is_cancellation_line(trimmed: &str) -> bool {
    trimmed.eq_ignore_ascii_case("cancel") || is_explicit_cancellation_line(trimmed)
}

/// Parses a single response text against optional bracketed prompt options (`[Arc/Close/Undo]`).
#[must_use]
pub(crate) fn parse_input(raw: &str, prompt_options: &[String]) -> ParsedInput {
    parse_input_with_mode(raw, prompt_options, true)
}

/// Parses a single response text, optionally treating bare `"cancel"` as free-form text.
#[must_use]
pub(crate) fn parse_input_with_mode(
    raw: &str,
    prompt_options: &[String],
    allow_bare_cancel: bool,
) -> ParsedInput {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedInput::EmptyEnter {
            raw: raw.to_owned(),
        };
    }
    let is_cancel = if allow_bare_cancel {
        is_cancellation_line(trimmed)
    } else {
        is_explicit_cancellation_line(trimmed)
    };
    if is_cancel {
        return ParsedInput::Cancellation {
            raw: raw.to_owned(),
        };
    }
    if let Some(coord) = parse_coordinate(trimmed) {
        return ParsedInput::Coordinate {
            raw: raw.to_owned(),
            value: coord,
        };
    }
    if let Some(num) = parse_finite_f64(trimmed) {
        return ParsedInput::Number {
            raw: raw.to_owned(),
            value: num,
        };
    }
    if let Some(matched) = match_prompt_option(trimmed, prompt_options) {
        return ParsedInput::OptionKeyword {
            raw: raw.to_owned(),
            matched_option: matched,
        };
    }
    ParsedInput::FreeText {
        raw: raw.to_owned(),
    }
}

fn parse_finite_f64(token: &str) -> Option<f64> {
    let t = token.trim();
    if t.is_empty() {
        return None;
    }
    // Reject bare Rust-accepted strings like "inf", "infinity", "NaN".
    if t.eq_ignore_ascii_case("nan")
        || t.eq_ignore_ascii_case("inf")
        || t.eq_ignore_ascii_case("-inf")
        || t.eq_ignore_ascii_case("+inf")
        || t.eq_ignore_ascii_case("infinity")
        || t.eq_ignore_ascii_case("-infinity")
        || t.eq_ignore_ascii_case("+infinity")
    {
        return None;
    }
    let val = t.parse::<f64>().ok()?;
    val.is_finite().then_some(val)
}

fn parse_coordinate(trimmed: &str) -> Option<CoordinateInput> {
    let (relative, body) = match trimmed.strip_prefix('@') {
        Some(rest) => (true, rest.trim()),
        None => (false, trimmed),
    };
    if body.is_empty() {
        return None;
    }
    // 2D polar form: `dist<angle` (reject spherical/cylindrical `a<b<c` or `a<b,z` so we never mis-parse).
    if let Some((dist_str, angle_str)) = body.split_once('<') {
        if angle_str.contains('<') || angle_str.contains(',') || dist_str.contains(',') {
            return None;
        }
        let distance = parse_finite_f64(dist_str)?;
        let angle_deg = parse_finite_f64(angle_str)?;
        return Some(if relative {
            CoordinateInput::RelativePolar {
                distance,
                angle_deg,
            }
        } else {
            CoordinateInput::AbsolutePolar {
                distance,
                angle_deg,
            }
        });
    }

    // Cartesian 2D/3D form: `x,y` or `x,y,z`
    let parts: Vec<&str> = body.split(',').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    let a = parse_finite_f64(parts[0])?;
    let b = parse_finite_f64(parts[1])?;
    let c = match parts.get(2) {
        Some(s) => Some(parse_finite_f64(s)?),
        None => None,
    };
    Some(if relative {
        CoordinateInput::RelativeCartesian {
            dx: a,
            dy: b,
            dz: c,
        }
    } else {
        CoordinateInput::AbsoluteCartesian { x: a, y: b, z: c }
    })
}

/// Extracts slash-separated keywords from `[...]` blocks in a prompt (e.g. `[Arc/Close/Undo]`).
#[must_use]
pub(crate) fn extract_prompt_options(prompt_text: &str) -> Vec<String> {
    let mut options = Vec::new();
    let mut rest = prompt_text;
    while let Some(open) = rest.find('[') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find(']') else {
            break;
        };
        let inside = &after_open[..close];
        if inside.contains('/') || is_single_option_word(inside) {
            for part in inside.split('/') {
                let opt = part.trim();
                if !opt.is_empty() && opt.len() <= 40 {
                    options.push(opt.to_owned());
                }
            }
        }
        rest = &after_open[close + 1..];
    }
    options
}

fn is_single_option_word(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && t.len() <= 24
        && t.chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn match_prompt_option(input: &str, prompt_options: &[String]) -> Option<String> {
    let candidate = input.trim();
    if candidate.is_empty() || candidate.contains(char::is_whitespace) {
        return None;
    }
    let upper = candidate.to_ascii_uppercase();
    // Exact case-insensitive match first.
    for opt in prompt_options {
        if opt.eq_ignore_ascii_case(candidate) {
            return Some(opt.clone());
        }
    }
    // Match AutoCAD's capitalised shortcut prefix (e.g. `C` for `Close`, `HA` for `HAlfwidth`).
    for opt in prompt_options {
        let shortcut: String = opt
            .chars()
            .take_while(|ch| ch.is_ascii_uppercase())
            .collect();
        if !shortcut.is_empty() && upper == shortcut {
            return Some(opt.clone());
        }
    }
    // Single-letter unambiguous prefix if only one option starts with it.
    if upper.len() == 1 {
        let mut hits = prompt_options
            .iter()
            .filter(|opt| opt.to_ascii_uppercase().starts_with(&upper));
        if let (Some(only), None) = (hits.next(), hits.next()) {
            return Some(only.clone());
        }
    }
    None
}
