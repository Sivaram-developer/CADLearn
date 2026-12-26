//! CADL Deterministic Knowledge Engine (`cadl-knowledge`).
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Architecture & Invariants
//! - Pure Rust (`#![forbid(unsafe_code)]`), **zero AI/LLM/neural weights**, zero random seeds,
//!   zero wall-clock timestamps, zero AutoCAD SDK, and zero MCP transport dependencies.
//! - Keeps **geometric validity** strictly separate from **observed human frequency**.
//! - Never claims an inferred construction sequence is the historical sequence: every DAG node,
//!   edge, motif, workflow variant, pitfall, and provenance reference carries an explicit
//!   [`EpistemicClassification`] and [`SequenceOrigin`].
//! - Human feedback (`cadl.knowledge.feedback` `1.0.0`) must pass strict validation and explicit
//!   approval before modifying authoritative knowledge (`cadl.knowledge.kb` `1.0.0`).
//! - Emits canonical, LF-terminated, byte-identical Git-diffable JSON via `BTreeMap`/`BTreeSet`
//!   and `serde_json` (`float_roundtrip`).

pub mod dag;
pub mod dto;
pub mod io;
pub mod motif_miner;
pub mod pipeline;
pub mod pitfalls;

use std::fmt;

pub use dag::{
    AnalyzedExercise, RecordedExerciseInput, aspect_ratio_bucket, build_scene_signature,
    classify_command_role, extract_normalized_dag, normalize_command_name,
};
pub use dto::{
    CommandOutcome, ContextGuardDto, DagEdgeDto, DagEdgeKind, DagNodeDto, EpistemicClassification,
    FEEDBACK_LEDGER_SCHEMA_ID, FEEDBACK_LEDGER_SCHEMA_VERSION, FeedbackActionDto,
    FeedbackApprovalStatus, FeedbackEntryDto, FeedbackLedgerDto, GeometricValidityDto,
    GeometricValidityStatus, KNOWLEDGE_BASE_SCHEMA_ID, KNOWLEDGE_BASE_SCHEMA_VERSION,
    KnowledgeBaseDto, MistakeCategory, MotifDto, MotifGrammarRuleDto, NormalizationBasis,
    NormalizedDagDto, ObservedFrequencyDto, OperationRole, ParameterBindingDto,
    PitfallCatalogEntryDto, PriorityScoreBreakdownDto, ProvenanceRefDto, SequenceOrigin,
    StepTemplateDto, TargetFeatureSignatureDto, WorkflowVariantDto,
};
pub use io::{
    canonical_json_pretty, content_sha256, read_feedback_ledger, read_knowledge_base,
    write_feedback_ledger, write_knowledge_base,
};
pub use motif_miner::mine_motifs_and_grammar;
pub use pipeline::{apply_feedback_to_kb, compile_knowledge_base, load_exercises_from_dir};
pub use pitfalls::mine_pitfalls;

/// Errors emitted while validating, serializing, loading, or compiling CADL knowledge artifacts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnowledgeError {
    /// Filesystem I/O failure.
    Io {
        /// Offending path label.
        path: String,
        /// Error detail.
        message: String,
    },
    /// Malformed JSON syntax or unexpected structure.
    InvalidJson {
        /// Parser error message.
        message: String,
    },
    /// Serialization failure.
    Serialization {
        /// Serializer error message.
        message: String,
    },
    /// Unexpected schema identifier.
    SchemaMismatch {
        /// Expected schema ID.
        expected: String,
        /// Observed schema ID.
        found: String,
    },
    /// Unsupported schema major version.
    UnsupportedVersion {
        /// Observed version string.
        version: String,
    },
    /// Invalid or missing contract field.
    InvalidField {
        /// Detail message.
        detail: String,
    },
    /// Non-finite (`NaN`/`Infinity`) floating-point value.
    NonFiniteValue {
        /// Detail message.
        detail: String,
    },
    /// Dependency graph contained a cycle or non-topological causal edge.
    CycleDetected {
        /// Detail identifying the violating edge.
        detail: String,
    },
    /// Trace ingestion or replay failure.
    Trace {
        /// Underlying trace error message.
        message: String,
    },
    /// Feedback ledger entry failed validation and was rejected before mutating knowledge.
    FeedbackValidation {
        /// Offending feedback entry ID.
        feedback_id: String,
        /// Validation failure detail.
        detail: String,
    },
    /// Attempted to encode a disallowed personal/host absolute path inside committed provenance.
    PersonalPathDetected {
        /// Field containing the path.
        field: String,
    },
}

impl KnowledgeError {
    /// Stable machine-readable error code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io { .. } => "KNOWLEDGE_IO_ERROR",
            Self::InvalidJson { .. } => "KNOWLEDGE_INVALID_JSON",
            Self::Serialization { .. } => "KNOWLEDGE_SERIALIZATION_ERROR",
            Self::SchemaMismatch { .. } => "KNOWLEDGE_SCHEMA_MISMATCH",
            Self::UnsupportedVersion { .. } => "KNOWLEDGE_UNSUPPORTED_VERSION",
            Self::InvalidField { .. } => "KNOWLEDGE_INVALID_FIELD",
            Self::NonFiniteValue { .. } => "KNOWLEDGE_NON_FINITE_VALUE",
            Self::CycleDetected { .. } => "KNOWLEDGE_CYCLE_DETECTED",
            Self::Trace { .. } => "KNOWLEDGE_TRACE_ERROR",
            Self::FeedbackValidation { .. } => "KNOWLEDGE_FEEDBACK_INVALID",
            Self::PersonalPathDetected { .. } => "KNOWLEDGE_PERSONAL_PATH",
        }
    }
}

impl fmt::Display for KnowledgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "knowledge I/O error at '{path}': {message}"),
            Self::InvalidJson { message } => write!(f, "invalid knowledge JSON: {message}"),
            Self::Serialization { message } => {
                write!(f, "knowledge serialization error: {message}")
            }
            Self::SchemaMismatch { expected, found } => {
                write!(
                    f,
                    "knowledge schema mismatch: expected '{expected}', found '{found}'"
                )
            }
            Self::UnsupportedVersion { version } => {
                write!(f, "unsupported knowledge schema version '{version}'")
            }
            Self::InvalidField { detail } => write!(f, "invalid knowledge field: {detail}"),
            Self::NonFiniteValue { detail } => write!(f, "non-finite knowledge value: {detail}"),
            Self::CycleDetected { detail } => write!(f, "construction DAG cycle: {detail}"),
            Self::Trace { message } => write!(f, "trace error: {message}"),
            Self::FeedbackValidation {
                feedback_id,
                detail,
            } => write!(f, "feedback entry '{feedback_id}' rejected: {detail}"),
            Self::PersonalPathDetected { field } => {
                write!(
                    f,
                    "disallowed personal or absolute host path detected in field '{field}'"
                )
            }
        }
    }
}

impl std::error::Error for KnowledgeError {}
