//! Strict execution allowlist and pre-flight validation mirroring `PlanStepExecutor.cs`.
//!
//! Never reports an operation as supported merely because `cadl-planner`'s `sim2d` can simulate it,
//! and never exposes arbitrary AutoCAD command or script execution.

use std::collections::{BTreeMap, BTreeSet};

use cadl_bridge::PlanCommandStepDto;

/// Exact command allowlist implemented and qualified in `Cadl.Autocad.Core/PlanStepExecutor.cs`.
pub const SUPPORTED_HEADLESS_COMMANDS: &[&str] = &[
    "ARC",
    "ARRAY",
    "ARRAYPATH",
    "ARRAYPOLAR",
    "ARRAYRECT",
    "CHAMFER",
    "CIRCLE",
    "COPY",
    "DIMALIGNED",
    "DIMLINEAR",
    "DIMRADIUS",
    "ERASE",
    "EXTEND",
    "FILLET",
    "HATCH",
    "INSERT",
    "LAYER",
    "LINE",
    "MINSERT",
    "MIRROR",
    "MOVE",
    "MTEXT",
    "OFFSET",
    "PLINE",
    "RECTANG",
    "ROTATE",
    "TEXT",
    "TRIM",
    "UCS",
];

/// Commands that `cadl-planner` / `cadl-reconstruct` may model or simulate but `PlanStepExecutor.cs`
/// does NOT currently execute — explicitly surfaced as unsupported rather than concealed.
pub const EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS: &[&str] = &[];

/// Normalizes an AutoCAD command token (strips leading `_`, `.`, `-` and uppercases).
#[must_use]
pub fn normalize_command(raw: &str) -> String {
    cadl_ingest::normalize_cad_command(raw)
}

/// Validates structured `PlanCommandStepDto` inputs prior to staging a headless bridge job.
///
/// Rejects empty lists, unsafe/duplicate `step_id`s, commands outside
/// [`SUPPORTED_HEADLESS_COMMANDS`], raw non-`key=value` tokens, control characters,
/// forward/missing step references, and non-positive/non-finite numeric dimensions.
pub fn validate_execution_steps(steps: &[PlanCommandStepDto]) -> Result<(), (String, String)> {
    if steps.is_empty() {
        return Err((
            "EMPTY_PLAN_STEPS".to_owned(),
            "plan_steps must contain at least one structured step".to_owned(),
        ));
    }

    let mut seen_steps: BTreeSet<String> = BTreeSet::new();

    for step in steps {
        let sid = step.step_id.trim();
        if sid.is_empty()
            || sid != step.step_id
            || sid.contains('/')
            || sid.contains('\\')
            || sid.chars().any(char::is_control)
        {
            return Err((
                "INVALID_STEP_ID".to_owned(),
                format!("invalid step_id '{}'", step.step_id),
            ));
        }
        if seen_steps.contains(sid) {
            return Err((
                "DUPLICATE_STEP_ID".to_owned(),
                format!("duplicate step_id '{sid}' in plan_steps"),
            ));
        }

        let cmd = normalize_command(&step.global_command);
        if !SUPPORTED_HEADLESS_COMMANDS.contains(&cmd.as_str()) {
            return Err((
                "UNSUPPORTED_HEADLESS_COMMAND".to_owned(),
                format!(
                    "command '{}' (normalized '{cmd}') is not supported by Cadl.Autocad.Core PlanStepExecutor; arbitrary command execution is disabled",
                    step.global_command
                ),
            ));
        }

        let mut kv: BTreeMap<String, String> = BTreeMap::new();
        for token in &step.inputs {
            if token.chars().any(char::is_control) {
                return Err((
                    "INVALID_STEP_INPUT".to_owned(),
                    format!("control character disallowed in input on step '{sid}'"),
                ));
            }
            let Some((k, v)) = token.split_once('=') else {
                return Err((
                    "INVALID_STEP_INPUT".to_owned(),
                    format!(
                        "step '{sid}' input '{token}' must use structured key=value syntax (raw command tokens are disallowed)"
                    ),
                ));
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key.is_empty() || val.is_empty() {
                return Err((
                    "INVALID_STEP_INPUT".to_owned(),
                    format!("step '{sid}' contains empty key or value in '{token}'"),
                ));
            }
            kv.insert(key, val.to_owned());
        }

        match cmd.as_str() {
            "FILLET" => {
                check_step_refs(&kv, "target", sid, &cmd, &seen_steps)?;
                parse_positive_f64(&kv, "radius", sid, &cmd)?;
            }
            "CHAMFER" => {
                check_step_refs(&kv, "target", sid, &cmd, &seen_steps)?;
                parse_positive_f64(&kv, "dist_a", sid, &cmd)?;
                if kv.contains_key("dist_b") {
                    parse_positive_f64(&kv, "dist_b", sid, &cmd)?;
                }
            }
            "OFFSET" => {
                check_step_refs(&kv, "source", sid, &cmd, &seen_steps)?;
                let raw_d = req_kv(&kv, "distance", sid, &cmd)?;
                let d = raw_d.parse::<f64>().map_err(|_| {
                    (
                        "INVALID_STEP_INPUT".to_owned(),
                        format!("OFFSET step '{sid}' has invalid distance '{raw_d}'"),
                    )
                })?;
                if !d.is_finite() || d.abs() <= 1e-9 {
                    return Err((
                        "INVALID_STEP_INPUT".to_owned(),
                        format!("OFFSET step '{sid}' distance must be finite and non-zero"),
                    ));
                }
            }
            "MIRROR" => {
                check_step_refs(&kv, "source", sid, &cmd, &seen_steps)?;
                req_kv(&kv, "axis_p1", sid, &cmd)?;
                req_kv(&kv, "axis_p2", sid, &cmd)?;
            }
            "MOVE" | "COPY" => {
                check_step_refs(&kv, "source", sid, &cmd, &seen_steps)?;
                parse_finite_f64(&kv, "dx", sid, &cmd)?;
                parse_finite_f64(&kv, "dy", sid, &cmd)?;
            }
            "ROTATE" => {
                check_step_refs(&kv, "source", sid, &cmd, &seen_steps)?;
                req_kv(&kv, "center", sid, &cmd)?;
                parse_finite_f64(&kv, "angle_deg", sid, &cmd)?;
            }
            "ERASE" => {
                check_step_refs(&kv, "target", sid, &cmd, &seen_steps)?;
            }
            "TRIM" => {
                check_step_refs(&kv, "target", sid, &cmd, &seen_steps)?;
                check_step_refs(&kv, "boundary", sid, &cmd, &seen_steps)?;
                req_kv(&kv, "keep_point", sid, &cmd)?;
            }
            "EXTEND" => {
                check_step_refs(&kv, "target", sid, &cmd, &seen_steps)?;
                check_step_refs(&kv, "boundary", sid, &cmd, &seen_steps)?;
                if let Some(end) = kv.get("end")
                    && !matches!(end.to_ascii_lowercase().as_str(), "start" | "end")
                {
                    return Err((
                        "INVALID_STEP_INPUT".to_owned(),
                        format!("EXTEND step '{sid}' end= must be 'start' or 'end' (got '{end}')"),
                    ));
                }
            }
            "ARRAY" => match req_kv(&kv, "mode", sid, &cmd)?
                .to_ascii_lowercase()
                .as_str()
            {
                "polar" => validate_array_polar(&kv, sid, &cmd, &seen_steps)?,
                "rect" => validate_array_grid(&kv, sid, &cmd, &seen_steps, true)?,
                "path" => validate_array_path(&kv, sid, &cmd, &seen_steps)?,
                other => {
                    return Err((
                        "INVALID_STEP_INPUT".to_owned(),
                        format!(
                            "ARRAY step '{sid}' mode= must be 'polar', 'rect', or 'path' (got '{other}')"
                        ),
                    ));
                }
            },
            "ARRAYPOLAR" => validate_array_polar(&kv, sid, &cmd, &seen_steps)?,
            "ARRAYRECT" => validate_array_grid(&kv, sid, &cmd, &seen_steps, true)?,
            "ARRAYPATH" => validate_array_path(&kv, sid, &cmd, &seen_steps)?,
            "MINSERT" => {
                req_kv(&kv, "block", sid, &cmd)?;
                req_kv(&kv, "position", sid, &cmd)?;
                validate_array_grid(&kv, sid, &cmd, &seen_steps, false)?;
            }
            "HATCH" => {
                check_step_refs(&kv, "boundary", sid, &cmd, &seen_steps)?;
            }
            "DIMLINEAR" | "DIMALIGNED" => {
                if kv.contains_key("anchor") {
                    check_step_refs(&kv, "anchor", sid, &cmd, &seen_steps)?;
                }
            }
            "DIMRADIUS" => {
                req_kv(&kv, "center", sid, &cmd)?;
                req_kv(&kv, "chord_point", sid, &cmd)?;
                if kv.contains_key("leader_length") {
                    parse_positive_f64(&kv, "leader_length", sid, &cmd)?;
                }
                if kv.contains_key("anchor") {
                    check_step_refs(&kv, "anchor", sid, &cmd, &seen_steps)?;
                }
            }
            "TEXT" | "MTEXT" => {
                req_kv(&kv, "text", sid, &cmd)?;
                req_kv(&kv, "position", sid, &cmd)?;
                if kv.contains_key("height") {
                    parse_positive_f64(&kv, "height", sid, &cmd)?;
                }
            }
            "INSERT" => {
                req_kv(&kv, "block", sid, &cmd)?;
                req_kv(&kv, "position", sid, &cmd)?;
            }
            _ => {}
        }

        seen_steps.insert(sid.to_owned());
    }

    Ok(())
}

fn validate_array_polar(
    kv: &BTreeMap<String, String>,
    sid: &str,
    cmd: &str,
    seen: &BTreeSet<String>,
) -> Result<(), (String, String)> {
    check_step_refs(kv, "source", sid, cmd, seen)?;
    let cnt = parse_usize(kv, "count", sid, cmd)?;
    if !(2..=1000).contains(&cnt) {
        return Err((
            "INVALID_STEP_INPUT".to_owned(),
            format!("{cmd} count must be in 2..=1000 (got {cnt})"),
        ));
    }
    Ok(())
}

fn validate_array_grid(
    kv: &BTreeMap<String, String>,
    sid: &str,
    cmd: &str,
    seen: &BTreeSet<String>,
    needs_source: bool,
) -> Result<(), (String, String)> {
    if needs_source {
        check_step_refs(kv, "source", sid, cmd, seen)?;
    }
    let rows = parse_usize(kv, "rows", sid, cmd)?;
    let cols = parse_usize(kv, "cols", sid, cmd)?;
    if rows < 1 || cols < 1 || rows.saturating_mul(cols) < 2 || rows.saturating_mul(cols) > 1000 {
        return Err((
            "INVALID_STEP_INPUT".to_owned(),
            format!(
                "{cmd} requires rows>=1, cols>=1, and 2 <= rows*cols <= 1000 (got {rows}x{cols})"
            ),
        ));
    }
    parse_finite_f64(kv, "row_spacing", sid, cmd)?;
    parse_finite_f64(kv, "col_spacing", sid, cmd)?;
    Ok(())
}

fn validate_array_path(
    kv: &BTreeMap<String, String>,
    sid: &str,
    cmd: &str,
    seen: &BTreeSet<String>,
) -> Result<(), (String, String)> {
    check_step_refs(kv, "source", sid, cmd, seen)?;
    check_step_refs(kv, "path", sid, cmd, seen)?;
    let cnt = parse_usize(kv, "count", sid, cmd)?;
    if !(2..=1000).contains(&cnt) {
        return Err((
            "INVALID_STEP_INPUT".to_owned(),
            format!("{cmd} count must be in 2..=1000 (got {cnt})"),
        ));
    }
    Ok(())
}

fn req_kv<'a>(
    kv: &'a BTreeMap<String, String>,
    key: &str,
    sid: &str,
    cmd: &str,
) -> Result<&'a str, (String, String)> {
    kv.get(key).map(String::as_str).ok_or_else(|| {
        (
            "INVALID_STEP_INPUT".to_owned(),
            format!("{cmd} step '{sid}' requires '{key}=<value>'"),
        )
    })
}

fn check_step_refs(
    kv: &BTreeMap<String, String>,
    key: &str,
    sid: &str,
    cmd: &str,
    seen: &BTreeSet<String>,
) -> Result<(), (String, String)> {
    let raw = req_kv(kv, key, sid, cmd)?;
    let refs: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if refs.is_empty() {
        return Err((
            "INVALID_STEP_INPUT".to_owned(),
            format!("{cmd} step '{sid}' '{key}=' must reference at least one prior step"),
        ));
    }
    for r in refs {
        if !seen.contains(r) {
            return Err((
                "INVALID_STEP_DEPENDENCY".to_owned(),
                format!("{cmd} step '{sid}' references missing or forward {key} '{r}'"),
            ));
        }
    }
    Ok(())
}

fn parse_finite_f64(
    kv: &BTreeMap<String, String>,
    key: &str,
    sid: &str,
    cmd: &str,
) -> Result<f64, (String, String)> {
    let raw = req_kv(kv, key, sid, cmd)?;
    let v = raw.parse::<f64>().map_err(|_| {
        (
            "INVALID_STEP_INPUT".to_owned(),
            format!("{cmd} step '{sid}' has invalid {key} '{raw}'"),
        )
    })?;
    if !v.is_finite() {
        return Err((
            "INVALID_STEP_INPUT".to_owned(),
            format!("{cmd} step '{sid}' {key} must be finite (got '{raw}')"),
        ));
    }
    Ok(v)
}

fn parse_positive_f64(
    kv: &BTreeMap<String, String>,
    key: &str,
    sid: &str,
    cmd: &str,
) -> Result<f64, (String, String)> {
    let v = parse_finite_f64(kv, key, sid, cmd)?;
    if v <= 0.0 {
        return Err((
            "INVALID_STEP_INPUT".to_owned(),
            format!("{cmd} step '{sid}' {key} must be finite and > 0 (got {v})"),
        ));
    }
    Ok(v)
}

fn parse_usize(
    kv: &BTreeMap<String, String>,
    key: &str,
    sid: &str,
    cmd: &str,
) -> Result<usize, (String, String)> {
    let raw = req_kv(kv, key, sid, cmd)?;
    raw.parse::<usize>().map_err(|_| {
        (
            "INVALID_STEP_INPUT".to_owned(),
            format!("{cmd} step '{sid}' has invalid integer {key} '{raw}'"),
        )
    })
}
