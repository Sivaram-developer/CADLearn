//! `.runtimeconfig.json` CLR verification guard preventing `net8.0` / `net10.0` mismatches.

use std::fs;
use std::path::{Path, PathBuf};

use cadl_trace::HostClrTarget;
use serde_json::Value;

use crate::BridgeError;

/// Infers the [`HostClrTarget`] from a `.runtimeconfig.json` file's `runtimeOptions`.
pub fn detect_clr_from_runtimeconfig(path: &Path) -> Result<HostClrTarget, BridgeError> {
    let text = fs::read_to_string(path).map_err(|err| BridgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    parse_runtimeconfig_clr(&text)
}

/// Parses `.runtimeconfig.json` JSON text and maps the CLR major version strictly.
pub fn parse_runtimeconfig_clr(json_text: &str) -> Result<HostClrTarget, BridgeError> {
    let doc: Value = serde_json::from_str(json_text).map_err(|err| BridgeError::InvalidJson {
        path: "<runtimeconfig.json>".to_owned(),
        message: err.to_string(),
    })?;
    let Some(opts) = doc.get("runtimeOptions") else {
        return Err(BridgeError::InvalidField {
            detail: "runtimeconfig.json missing 'runtimeOptions'".to_owned(),
        });
    };

    if let Some(tfm) = opts.get("tfm").and_then(Value::as_str) {
        let mapped = map_tfm(tfm);
        if mapped != HostClrTarget::Unknown {
            return Ok(mapped);
        }
    }

    if let Some(ver) = opts
        .get("framework")
        .and_then(|f| f.get("version"))
        .and_then(Value::as_str)
    {
        return Ok(map_version(ver));
    }

    if let Some(frameworks) = opts.get("frameworks").and_then(Value::as_array) {
        for fw in frameworks {
            let is_core = fw
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.eq_ignore_ascii_case("Microsoft.NETCore.App"));
            if is_core && let Some(ver) = fw.get("version").and_then(Value::as_str) {
                return Ok(map_version(ver));
            }
        }
    }

    Ok(HostClrTarget::Unknown)
}

/// Returns the expected companion `<stem>.runtimeconfig.json` path for an executable or DLL.
#[must_use]
pub fn sibling_runtimeconfig_path(binary_path: &Path) -> PathBuf {
    let stem = binary_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    binary_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!("{stem}.runtimeconfig.json"))
}

/// Resolves the host CLR `.runtimeconfig.json` for an `accoreconsole.exe` or `acad.exe` path.
///
/// Checks `<exe_stem>.runtimeconfig.json` first (supports custom/mock hosts), then falls back
/// to AutoCAD 2025–2027's actual managed host runtime config (`acdbmgd.runtimeconfig.json`).
#[must_use]
pub fn resolve_host_runtimeconfig_path(executable_path: &Path) -> PathBuf {
    let sibling = sibling_runtimeconfig_path(executable_path);
    if sibling.is_file() {
        return sibling;
    }
    let parent = executable_path.parent().unwrap_or_else(|| Path::new("."));
    for candidate in ["acdbmgd.runtimeconfig.json", "AcDbMgd.runtimeconfig.json"] {
        let p = parent.join(candidate);
        if p.is_file() {
            return p;
        }
    }
    sibling
}

/// Ensures host executable CLR and worker DLL CLR match exactly and are verified (`Net8` or `Net10`).
pub fn assert_clr_compatible(
    host_clr: &HostClrTarget,
    worker_clr: &HostClrTarget,
) -> Result<(), BridgeError> {
    if *host_clr == HostClrTarget::Unknown || *worker_clr == HostClrTarget::Unknown {
        return Err(BridgeError::ClrMismatch {
            host: host_clr.clone(),
            worker: worker_clr.clone(),
            detail: "Refusing to load bridge DLL against an unverified or unknown CLR runtime."
                .to_owned(),
        });
    }
    if host_clr != worker_clr {
        return Err(BridgeError::ClrMismatch {
            host: host_clr.clone(),
            worker: worker_clr.clone(),
            detail: "Host executable CLR major version does not match Cadl.Autocad.Core.dll target framework.".to_owned(),
        });
    }
    Ok(())
}

fn map_tfm(tfm: &str) -> HostClrTarget {
    let lower = tfm.to_ascii_lowercase();
    if lower.starts_with("net10.") || lower == "net10" {
        HostClrTarget::Net10Windows
    } else if lower.starts_with("net8.") || lower == "net8" {
        HostClrTarget::Net8Windows
    } else {
        HostClrTarget::Unknown
    }
}

fn map_version(version: &str) -> HostClrTarget {
    let major = version
        .split('.')
        .next()
        .and_then(|part| part.parse::<u32>().ok());
    match major {
        Some(8) => HostClrTarget::Net8Windows,
        Some(10) => HostClrTarget::Net10Windows,
        _ => HostClrTarget::Unknown,
    }
}
