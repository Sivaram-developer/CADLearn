//! Append-only JSONL writer and strict sequence-validating reader for `cadl-trace`.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::{TraceError, TraceEventEnvelopeDto, TraceSessionManifestDto};

/// Maximum accepted trace JSONL input size: 128 MiB.
const MAX_TRACE_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum accepted trace manifest JSON size: 16 MiB.
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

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
    let text = cadl_ingest::read_to_string_limited(path, MAX_MANIFEST_BYTES).map_err(|err| {
        TraceError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        }
    })?;
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
    let manifest: TraceSessionManifestDto =
        serde_json::from_str(clean).map_err(|err| TraceError::InvalidJson {
            line: 1,
            message: err.to_string(),
        })?;
    manifest.validate()?;
    Ok(manifest)
}

/// Reads and strictly validates an entire append-only `events.jsonl` file starting at `seq = 0`.
pub fn read_trace_jsonl(path: &Path) -> Result<Vec<TraceEventEnvelopeDto>, TraceError> {
    let text = cadl_ingest::read_to_string_limited(path, MAX_TRACE_BYTES).map_err(|err| {
        TraceError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        }
    })?;
    parse_trace_jsonl(&text, None, 0)
}

/// Reads events appended strictly starting at `from_seq` after validating the full trace stream.
pub fn read_trace_jsonl_from(
    path: &Path,
    expected_session_id: &str,
    from_seq: u64,
) -> Result<Vec<TraceEventEnvelopeDto>, TraceError> {
    let text = cadl_ingest::read_to_string_limited(path, MAX_TRACE_BYTES).map_err(|err| {
        TraceError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        }
    })?;
    let all = parse_trace_jsonl(&text, Some(expected_session_id), 0)?;
    Ok(all.into_iter().filter(|e| e.seq >= from_seq).collect())
}

/// Reads newly completed JSONL lines starting at `byte_offset`, returning `(events, next_offset)`.
pub fn read_trace_jsonl_from_offset(
    path: &Path,
    expected_session_id: &str,
    byte_offset: u64,
    from_seq: u64,
) -> Result<(Vec<TraceEventEnvelopeDto>, u64), TraceError> {
    let meta = fs::metadata(path).map_err(|err| TraceError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    if !meta.is_file() {
        return Err(TraceError::Io {
            path: path.display().to_string(),
            message: "trace path is not a regular file".to_owned(),
        });
    }
    if meta.len() < byte_offset {
        return Err(TraceError::InvalidField {
            detail: format!(
                "trace file '{}' shrank below byte_offset {byte_offset} (len={})",
                path.display(),
                meta.len()
            ),
        });
    }
    let remaining = meta.len() - byte_offset;
    if remaining == 0 {
        return Ok((Vec::new(), byte_offset));
    }
    if remaining > MAX_TRACE_BYTES {
        return Err(TraceError::Io {
            path: path.display().to_string(),
            message: format!(
                "trace tail ({remaining} bytes) exceeds limit ({MAX_TRACE_BYTES} bytes)"
            ),
        });
    }
    let mut file = File::open(path).map_err(|err| TraceError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    file.seek(SeekFrom::Start(byte_offset))
        .map_err(|err| TraceError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
    let mut buf = Vec::new();
    file.take(MAX_TRACE_BYTES.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|err| TraceError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
    if buf.len() as u64 > MAX_TRACE_BYTES {
        return Err(TraceError::Io {
            path: path.display().to_string(),
            message: format!("trace tail exceeds limit ({MAX_TRACE_BYTES} bytes)"),
        });
    }
    let Some(last_nl) = buf.iter().rposition(|&b| b == b'\n') else {
        return Ok((Vec::new(), byte_offset));
    };
    let complete = &buf[..=last_nl];
    let text = std::str::from_utf8(complete).map_err(|err| TraceError::Io {
        path: path.display().to_string(),
        message: format!("trace tail is not valid UTF-8: {err}"),
    })?;
    let events = parse_trace_jsonl(text, Some(expected_session_id), from_seq)?;
    Ok((events, byte_offset + complete.len() as u64))
}

/// Parses and validates line-delimited trace JSON with contiguous `seq` and session checks.
pub fn parse_trace_jsonl(
    text: &str,
    expected_session_id: Option<&str>,
    start_seq: u64,
) -> Result<Vec<TraceEventEnvelopeDto>, TraceError> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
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
