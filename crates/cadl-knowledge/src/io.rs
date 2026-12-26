//! Deterministic, Git-diffable JSON I/O and canonical SHA-256 digests for `cadl-knowledge`.
//!
//! Emits LF-terminated pretty JSON using `BTreeMap`/`BTreeSet` keys and `serde_json`
//! (`float_roundtrip`) so repeated compilations on identical inputs yield byte-identical output.

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::{FeedbackLedgerDto, KnowledgeBaseDto, KnowledgeError};

/// Serializes any validated DTO to canonical LF-terminated pretty-printed JSON.
pub fn canonical_json_pretty<T: Serialize>(value: &T) -> Result<String, KnowledgeError> {
    let mut json =
        serde_json::to_string_pretty(value).map_err(|err| KnowledgeError::Serialization {
            message: err.to_string(),
        })?;
    if !json.ends_with('\n') {
        json.push('\n');
    }
    Ok(json)
}

/// Computes the lowercase hex SHA-256 of canonical pretty-printed JSON output.
pub fn content_sha256<T: Serialize>(value: &T) -> Result<String, KnowledgeError> {
    let json = canonical_json_pretty(value)?;
    Ok(cadl_ingest::sha256_hex(json.as_bytes()))
}

/// Reads and validates a [`KnowledgeBaseDto`] from JSON on disk.
pub fn read_knowledge_base(path: &Path) -> Result<KnowledgeBaseDto, KnowledgeError> {
    let text = fs::read_to_string(path).map_err(|err| KnowledgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    let kb: KnowledgeBaseDto =
        serde_json::from_str(&text).map_err(|err| KnowledgeError::InvalidJson {
            message: err.to_string(),
        })?;
    kb.validate()?;
    Ok(kb)
}

/// Validates and writes a [`KnowledgeBaseDto`] atomically to disk with LF line endings.
pub fn write_knowledge_base(path: &Path, kb: &KnowledgeBaseDto) -> Result<String, KnowledgeError> {
    kb.validate()?;
    let json = canonical_json_pretty(kb)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| KnowledgeError::Io {
            path: parent.display().to_string(),
            message: err.to_string(),
        })?;
    }
    fs::write(path, json.as_bytes()).map_err(|err| KnowledgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    Ok(cadl_ingest::sha256_hex(json.as_bytes()))
}

/// Reads and validates a [`FeedbackLedgerDto`] from JSON on disk.
pub fn read_feedback_ledger(path: &Path) -> Result<FeedbackLedgerDto, KnowledgeError> {
    let text = fs::read_to_string(path).map_err(|err| KnowledgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    let ledger: FeedbackLedgerDto =
        serde_json::from_str(&text).map_err(|err| KnowledgeError::InvalidJson {
            message: err.to_string(),
        })?;
    ledger.validate()?;
    Ok(ledger)
}

/// Validates and writes a [`FeedbackLedgerDto`] to disk with canonical LF JSON.
pub fn write_feedback_ledger(
    path: &Path,
    ledger: &FeedbackLedgerDto,
) -> Result<String, KnowledgeError> {
    ledger.validate()?;
    let json = canonical_json_pretty(ledger)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| KnowledgeError::Io {
            path: parent.display().to_string(),
            message: err.to_string(),
        })?;
    }
    fs::write(path, json.as_bytes()).map_err(|err| KnowledgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    Ok(cadl_ingest::sha256_hex(json.as_bytes()))
}
