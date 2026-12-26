//! Read-only reader for live AutoCAD observation sessions recorded by `Cadl.Autocad.Live`.
//!
//! Strictly separated from headless `accoreconsole.exe` execution: never launches AutoCAD,
//! never touches lock files, never writes to the session directory, and never steals focus.

use std::fs;
use std::path::{Path, PathBuf};

use cadl_trace::{
    TraceEventEnvelopeDto, TraceSessionManifestDto, TraceTimeline, read_manifest, read_trace_jsonl,
    read_trace_jsonl_from,
};

use crate::{BridgeError, protocol::validate_safe_segment};

/// Default manifest filename inside a live observation session directory.
pub const SESSION_MANIFEST_FILE: &str = "session.manifest.json";

/// Verified read-only snapshot of a live AutoCAD observation session directory.
#[derive(Debug, Clone)]
pub struct LoadedLiveSession {
    /// Absolute directory path.
    pub session_dir: PathBuf,
    /// Validated session manifest.
    pub manifest: TraceSessionManifestDto,
    /// Ordered validated trace events.
    pub events: Vec<TraceEventEnvelopeDto>,
    /// Verified paired `LOGFILEON` file path, when declared and present.
    pub paired_log_path: Option<PathBuf>,
    /// Verified paired ASCII `.DXF` file path, when declared and present.
    pub paired_dxf_path: Option<PathBuf>,
}

impl LoadedLiveSession {
    /// Deterministically replays all loaded events into a [`TraceTimeline`].
    pub fn replay_timeline(&self) -> Result<TraceTimeline, BridgeError> {
        TraceTimeline::replay(&self.events).map_err(|err| BridgeError::Trace {
            message: err.to_string(),
        })
    }
}

/// Strictly read-only reader over `Cadl.Autocad.Live` recording directories.
#[derive(Debug, Default, Clone, Copy)]
pub struct LiveSessionReader;

impl LiveSessionReader {
    /// Loads and verifies manifest, append-only `events.jsonl`, and any declared paired SHA-256s.
    pub fn load_session(&self, session_dir: &Path) -> Result<LoadedLiveSession, BridgeError> {
        let manifest_path = session_dir.join(SESSION_MANIFEST_FILE);
        let manifest = read_manifest(&manifest_path).map_err(|err| BridgeError::Trace {
            message: err.to_string(),
        })?;
        validate_safe_segment(&manifest.events_file, "events_file")?;

        let events_path = session_dir.join(&manifest.events_file);
        let events = read_trace_jsonl(&events_path).map_err(|err| BridgeError::Trace {
            message: err.to_string(),
        })?;

        for ev in &events {
            if ev.session_id != manifest.session_id {
                return Err(BridgeError::InvalidField {
                    detail: format!(
                        "event seq {} session_id '{}' mismatches manifest '{}'",
                        ev.seq, ev.session_id, manifest.session_id
                    ),
                });
            }
        }

        let paired_log_path = verify_optional_paired_file(
            session_dir,
            manifest.paired_log_file.as_deref(),
            manifest.paired_log_sha256.as_deref(),
            "paired_log_file",
        )?;
        let paired_dxf_path = verify_optional_paired_file(
            session_dir,
            manifest.paired_dxf_file.as_deref(),
            manifest.paired_dxf_sha256.as_deref(),
            "paired_dxf_file",
        )?;

        Ok(LoadedLiveSession {
            session_dir: session_dir.to_path_buf(),
            manifest,
            events,
            paired_log_path,
            paired_dxf_path,
        })
    }

    /// Reads newly appended events starting at `next_seq` without modifying the session directory.
    pub fn tail_events(
        &self,
        session_dir: &Path,
        next_seq: u64,
    ) -> Result<Vec<TraceEventEnvelopeDto>, BridgeError> {
        let manifest = read_manifest(&session_dir.join(SESSION_MANIFEST_FILE)).map_err(|err| {
            BridgeError::Trace {
                message: err.to_string(),
            }
        })?;
        validate_safe_segment(&manifest.events_file, "events_file")?;
        read_trace_jsonl_from(
            &session_dir.join(&manifest.events_file),
            &manifest.session_id,
            next_seq,
        )
        .map_err(|err| BridgeError::Trace {
            message: err.to_string(),
        })
    }
}

fn verify_optional_paired_file(
    session_dir: &Path,
    rel_name: Option<&str>,
    expected_sha: Option<&str>,
    field: &str,
) -> Result<Option<PathBuf>, BridgeError> {
    let Some(name) = rel_name else {
        return Ok(None);
    };
    validate_safe_segment(name, field)?;
    let path = session_dir.join(name);
    if !path.is_file() {
        return Ok(None);
    }
    if let Some(expected) = expected_sha {
        let bytes = fs::read(&path).map_err(|err| BridgeError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
        let actual = cadl_ingest::sha256_hex(&bytes);
        if actual != expected {
            return Err(BridgeError::HashMismatch {
                label: name.to_owned(),
                expected: expected.to_owned(),
                actual,
            });
        }
    }
    Ok(Some(path))
}
