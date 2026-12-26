//! Append-only JSONL writer and strict sequence-validating reader for `cadl-trace`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::{TraceError, TraceEventEnvelopeDto, TraceSessionManifestDto};

/// Appends one validated [`TraceEventEnvelopeDto`] as a single compact JSON line and syncs it.
pub fn append_event(path: &Path, event: &TraceEventEnvelopeDto) -> Result<(), TraceError> {
    event.validate()?;
    let line = serde_json::to_string(event).map_err(|err| TraceError::Serialization {
        message: err.to_string(),
    })?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|err| TraceError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
    writeln!(file, "{line}").map_err(|err| TraceError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    file.sync_data().map_err(|err| TraceError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })
}

/// Loads and validates a [`TraceSessionManifestDto`] from JSON file.
pub fn read_manifest(path: &Path) -> Result<TraceSessionManifestDto, TraceError> {
    let text = fs::read_to_string(path).map_err(|err| TraceError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    let manifest: TraceSessionManifestDto =
        serde_json::from_str(&text).map_err(|err| TraceError::InvalidJson {
            line: 1,
            message: err.to_string(),
        })?;
    manifest.validate()?;
    Ok(manifest)
}

/// Reads and strictly validates an entire append-only `events.jsonl` file starting at `seq = 0`.
pub fn read_trace_jsonl(path: &Path) -> Result<Vec<TraceEventEnvelopeDto>, TraceError> {
    let text = fs::read_to_string(path).map_err(|err| TraceError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    parse_trace_jsonl(&text, None, 0)
}

/// Reads events appended strictly starting at `from_seq` (for incremental live tailing).
pub fn read_trace_jsonl_from(
    path: &Path,
    expected_session_id: &str,
    from_seq: u64,
) -> Result<Vec<TraceEventEnvelopeDto>, TraceError> {
    let text = fs::read_to_string(path).map_err(|err| TraceError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    let mut events = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let line_no = idx + 1;
        let event: TraceEventEnvelopeDto =
            serde_json::from_str(trimmed).map_err(|err| TraceError::InvalidJson {
                line: line_no,
                message: err.to_string(),
            })?;
        if event.seq < from_seq {
            continue;
        }
        event.validate()?;
        if event.session_id != expected_session_id {
            return Err(TraceError::SessionMismatch {
                expected: expected_session_id.to_owned(),
                found: event.session_id,
                seq: event.seq,
            });
        }
        let expected_seq = from_seq + events.len() as u64;
        if event.seq != expected_seq {
            return Err(TraceError::SequenceGapOrRegression {
                expected: expected_seq,
                found: event.seq,
                line: line_no,
            });
        }
        events.push(event);
    }
    Ok(events)
}

/// Parses and validates line-delimited trace JSON with contiguous `seq` and session checks.
pub fn parse_trace_jsonl(
    text: &str,
    expected_session_id: Option<&str>,
    start_seq: u64,
) -> Result<Vec<TraceEventEnvelopeDto>, TraceError> {
    let mut events = Vec::new();
    let mut session_id = expected_session_id.map(str::to_owned);
    let mut next_seq = start_seq;

    for (idx, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let line_no = idx + 1;
        let event: TraceEventEnvelopeDto =
            serde_json::from_str(trimmed).map_err(|err| TraceError::InvalidJson {
                line: line_no,
                message: err.to_string(),
            })?;
        event.validate()?;

        match &session_id {
            Some(expected) if expected != &event.session_id => {
                return Err(TraceError::SessionMismatch {
                    expected: expected.clone(),
                    found: event.session_id,
                    seq: event.seq,
                });
            }
            None => session_id = Some(event.session_id.clone()),
            Some(_) => {}
        }

        if event.seq != next_seq {
            return Err(TraceError::SequenceGapOrRegression {
                expected: next_seq,
                found: event.seq,
                line: line_no,
            });
        }
        next_seq += 1;
        events.push(event);
    }

    Ok(events)
}
