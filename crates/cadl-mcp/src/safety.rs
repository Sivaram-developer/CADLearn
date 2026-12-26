//! Strict execution allowlist and pre-flight validation mirroring `PlanStepExecutor.cs`.
//!
//! Never reports an operation as supported merely because `cadl-planner`'s `sim2d` can simulate it,
//! and never exposes arbitrary AutoCAD command or script execution.

use std::collections::BTreeSet;

use cadl_bridge::PlanCommandStepDto;

/// Exact command allowlist implemented and qualified in `Cadl.Autocad.Core/PlanStepExecutor.cs`.
pub const SUPPORTED_HEADLESS_COMMANDS: &[&str] = &[
    "ARC",
    "ARRAYPOLAR",
    "CIRCLE",
    "DIMLINEAR",
    "FILLET",
    "HATCH",
    "LAYER",
    "LINE",
    "PLINE",
    "RECTANG",
    "UCS",
];

/// Commands that `cadl-planner` / `cadl-reconstruct` may model or simulate but `PlanStepExecutor.cs`
/// does NOT currently execute — explicitly surfaced as unsupported rather than concealed.
pub const EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS: &[&str] = &[
    "ARRAY",
    "ARRAYPATH",
    "ARRAYRECT",
    "CHAMFER",
    "COPY",
    "ERASE",
    "EXTEND",
    "INSERT",
    "MINSERT",
    "MIRROR",
    "MOVE",
    "MTEXT",
    "OFFSET",
    "ROTATE",
    "TEXT",
    "TRIM",
];

/// Normalizes an AutoCAD command token (strips leading `_`, `.`, `-` and uppercases).
#[must_use]
pub fn normalize_command(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(['_', '.', '-'])
        .to_ascii_uppercase()
}

/// Validates structured `PlanCommandStepDto` inputs prior to staging a headless bridge job.
///
/// Rejects:
/// - Empty step lists
/// - Empty or unsafe `step_id`s
/// - Duplicate `step_id`s
/// - Commands outside [`SUPPORTED_HEADLESS_COMMANDS`] (including arbitrary scripts/commands)
/// - Raw non-`key=value` input tokens
/// - `FILLET` steps missing valid positive finite `radius=` or referencing an unexecuted `target=`
/// - `HATCH` / `DIMLINEAR` steps referencing missing/forward `boundary=` or `anchor=` step IDs
/// - `ARRAYPOLAR` steps referencing missing/forward `source=` step IDs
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

        let mut kv = std::collections::BTreeMap::new();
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
                let target = kv.get("target").ok_or_else(|| {
                    (
                        "INVALID_STEP_INPUT".to_owned(),
                        format!("FILLET step '{sid}' requires 'target=<prior_step_id>'"),
                    )
                })?;
                if !seen_steps.contains(target) {
                    return Err((
                        "INVALID_STEP_DEPENDENCY".to_owned(),
                        format!(
                            "FILLET step '{sid}' references missing or forward target '{target}'"
                        ),
                    ));
                }
                let raw_r = kv.get("radius").ok_or_else(|| {
                    (
                        "INVALID_STEP_INPUT".to_owned(),
                        format!("FILLET step '{sid}' requires positive 'radius=<number>'"),
                    )
                })?;
                let r = raw_r.parse::<f64>().map_err(|_| {
                    (
                        "INVALID_STEP_INPUT".to_owned(),
                        format!("FILLET step '{sid}' has invalid radius '{raw_r}'"),
                    )
                })?;
                if !r.is_finite() || r <= 0.0 {
                    return Err((
                        "INVALID_STEP_INPUT".to_owned(),
                        format!(
                            "FILLET step '{sid}' radius must be finite and > 0 (got '{raw_r}')"
                        ),
                    ));
                }
            }
            "ARRAYPOLAR" => {
                let src = kv.get("source").ok_or_else(|| {
                    (
                        "INVALID_STEP_INPUT".to_owned(),
                        format!("ARRAYPOLAR step '{sid}' requires 'source=<prior_step_id>'"),
                    )
                })?;
                if !seen_steps.contains(src) {
                    return Err((
                        "INVALID_STEP_DEPENDENCY".to_owned(),
                        format!(
                            "ARRAYPOLAR step '{sid}' references missing or forward source '{src}'"
                        ),
                    ));
                }
            }
            "HATCH" => {
                let boundary = kv.get("boundary").ok_or_else(|| {
                    (
                        "INVALID_STEP_INPUT".to_owned(),
                        format!("HATCH step '{sid}' requires 'boundary=<prior_step_id>'"),
                    )
                })?;
                if !seen_steps.contains(boundary) {
                    return Err((
                        "INVALID_STEP_DEPENDENCY".to_owned(),
                        format!(
                            "HATCH step '{sid}' references missing or forward boundary '{boundary}'"
                        ),
                    ));
                }
            }
            "DIMLINEAR" => {
                if let Some(anchor) = kv.get("anchor")
                    && !seen_steps.contains(anchor)
                {
                    return Err((
                        "INVALID_STEP_DEPENDENCY".to_owned(),
                        format!(
                            "DIMLINEAR step '{sid}' references missing or forward anchor '{anchor}'"
                        ),
                    ));
                }
            }
            _ => {}
        }

        seen_steps.insert(sid.to_owned());
    }

    Ok(())
}
