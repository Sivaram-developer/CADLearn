//! Deterministic, Git-diffable JSON I/O and canonical SHA-256 digests for `cadl-knowledge`.
//!
//! Emits LF-terminated pretty JSON using `BTreeMap`/`BTreeSet` keys and `serde_json`
//! (`float_roundtrip`) so repeated compilations on identical inputs yield byte-identical output.

use std::path::Path;

use serde::Serialize;

use crate::{FeedbackLedgerDto, KnowledgeBaseDto, KnowledgeError};

const MAX_KNOWLEDGE_BYTES: u64 = 128 * 1024 * 1024;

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
    let text = cadl_ingest::read_to_string_limited(path, MAX_KNOWLEDGE_BYTES).map_err(|err| {
        KnowledgeError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        }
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
    cadl_ingest::write_atomic(path, json.as_bytes()).map_err(|err| KnowledgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    Ok(cadl_ingest::sha256_hex(json.as_bytes()))
}

/// Reads and validates a [`FeedbackLedgerDto`] from JSON on disk.
pub fn read_feedback_ledger(path: &Path) -> Result<FeedbackLedgerDto, KnowledgeError> {
    let text = cadl_ingest::read_to_string_limited(path, MAX_KNOWLEDGE_BYTES).map_err(|err| {
        KnowledgeError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        }
    })?;
    let ledger: FeedbackLedgerDto =
        serde_json::from_str(&text).map_err(|err| KnowledgeError::InvalidJson {
            message: err.to_string(),
        })?;
    ledger.validate()?;
    Ok(ledger)
}

/// Validates and writes a [`FeedbackLedgerDto`] atomically to disk with canonical LF JSON.
pub fn write_feedback_ledger(
    path: &Path,
    ledger: &FeedbackLedgerDto,
) -> Result<String, KnowledgeError> {
    ledger.validate()?;
    let json = canonical_json_pretty(ledger)?;
    cadl_ingest::write_atomic(path, json.as_bytes()).map_err(|err| KnowledgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    Ok(cadl_ingest::sha256_hex(json.as_bytes()))
}
