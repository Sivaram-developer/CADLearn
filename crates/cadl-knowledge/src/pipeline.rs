//! End-to-end deterministic CADLearn knowledge compilation pipeline:
//!
//! `Record -> Normalize -> Extract DAG -> Mine Motifs -> Identify Alternatives -> Validate -> Update KB`

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use cadl_analysis::{CivKitDxfAnalyzer, DefectDetector, DxfAnalyzer};
use cadl_ingest::{IngestOptions, ingest_dxf_file};
use cadl_trace::{parse_trace_jsonl, read_manifest};
use serde::Deserialize;

const MAX_TRACE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_META_BYTES: u64 = 4 * 1024 * 1024;

use crate::dag::{AnalyzedExercise, RecordedExerciseInput, extract_normalized_dag};
use crate::motif_miner::mine_motifs_and_grammar;
use crate::pitfalls::mine_pitfalls;
use crate::{
    FeedbackActionDto, FeedbackApprovalStatus, FeedbackLedgerDto, KnowledgeBaseDto, KnowledgeError,
    PriorityScoreBreakdownDto,
};

#[derive(Debug, Deserialize)]
struct ExerciseMetaFile {
    #[serde(default)]
    exercise_id: Option<String>,
    #[serde(default)]
    tier: Option<String>,
}

/// Loads all exercise subdirectories containing `events.jsonl` under `exercises_dir`.
///
/// Subdirectories are read in sorted deterministic name order. Any paired `drawing.dxf` is
/// analyzed locally via `CivKitDxfAnalyzer` + `DefectDetector` (zero AutoCAD dependency).
pub fn load_exercises_from_dir(
    exercises_dir: &Path,
) -> Result<Vec<RecordedExerciseInput>, KnowledgeError> {
    let entries = fs::read_dir(exercises_dir).map_err(|err| KnowledgeError::Io {
        path: exercises_dir.display().to_string(),
        message: err.to_string(),
    })?;
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| KnowledgeError::Io {
            path: exercises_dir.display().to_string(),
            message: err.to_string(),
        })?;
        let path = entry.path();
        if path.is_dir() && path.join("events.jsonl").is_file() {
            dirs.push(path);
        }
    }
    dirs.sort();

    let mut out = Vec::with_capacity(dirs.len());
    for dir in dirs {
        let fallback_id = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("exercise")
            .to_owned();
        let meta: Option<ExerciseMetaFile> = {
            let meta_path = dir.join("exercise.json");
            if meta_path.is_file() {
                let raw = cadl_ingest::read_to_string_limited(&meta_path, MAX_META_BYTES).map_err(
                    |err| KnowledgeError::Io {
                        path: meta_path.display().to_string(),
                        message: err.to_string(),
                    },
                )?;
                Some(
                    serde_json::from_str(&raw).map_err(|err| KnowledgeError::InvalidJson {
                        message: err.to_string(),
                    })?,
                )
            } else {
                None
            }
        };

        let trace_path = dir.join("events.jsonl");
        let trace_bytes =
            cadl_ingest::read_bytes_limited(&trace_path, MAX_TRACE_BYTES).map_err(|err| {
                KnowledgeError::Io {
                    path: trace_path.display().to_string(),
                    message: err.to_string(),
                }
            })?;
        let trace_sha256 = cadl_ingest::sha256_hex(&trace_bytes);
        let trace_text = std::str::from_utf8(&trace_bytes).map_err(|err| KnowledgeError::Io {
            path: trace_path.display().to_string(),
            message: format!("trace is not valid UTF-8: {err}"),
        })?;
        let events =
            parse_trace_jsonl(trace_text, None, 0).map_err(|err| KnowledgeError::Trace {
                message: err.to_string(),
            })?;

        let manifest_path = dir.join("session.manifest.json");
        let manifest_drawing_sha = if manifest_path.is_file() {
            Some(
                read_manifest(&manifest_path)
                    .map_err(|err| KnowledgeError::Trace {
                        message: err.to_string(),
                    })?
                    .drawing_sha256,
            )
        } else {
            None
        };

        let dxf_path = dir.join("drawing.dxf");
        let (drawing_sha256, defects) = if dxf_path.is_file() {
            let ingested =
                ingest_dxf_file(&dxf_path, &IngestOptions::default()).map_err(|err| {
                    KnowledgeError::Io {
                        path: dxf_path.display().to_string(),
                        message: err.to_string(),
                    }
                })?;
            let sha = ingested.metadata().sha256.clone();
            let scene = CivKitDxfAnalyzer::default()
                .analyze(&ingested)
                .map_err(|err| KnowledgeError::InvalidField {
                    detail: err.to_string(),
                })?;
            let defs = DefectDetector::default().detect(&scene);
            (Some(sha), Some(defs))
        } else {
            (manifest_drawing_sha, None)
        };

        let exercise_id = meta
            .as_ref()
            .and_then(|m| m.exercise_id.clone())
            .unwrap_or(fallback_id);
        let tier = meta.and_then(|m| m.tier);

        out.push(RecordedExerciseInput {
            exercise_id,
            tier,
            source_file_name: "events.jsonl".to_owned(),
            trace_sha256,
            drawing_sha256,
            events,
            defects,
        });
    }
    Ok(out)
}

/// Pure deterministic compilation from recorded exercises and an optional human feedback ledger.
///
/// Running this function repeatedly on identical inputs always emits byte-identical output.
pub fn compile_knowledge_base(
    exercises: &[RecordedExerciseInput],
    feedback: Option<&FeedbackLedgerDto>,
) -> Result<KnowledgeBaseDto, KnowledgeError> {
    let mut sorted_inputs: Vec<&RecordedExerciseInput> = exercises.iter().collect();
    sorted_inputs.sort_by(|a, b| a.exercise_id.cmp(&b.exercise_id));

    let mut seen_ids = BTreeSet::new();
    let mut analyzed: Vec<AnalyzedExercise> = Vec::with_capacity(sorted_inputs.len());
    let mut kb = KnowledgeBaseDto::empty();

    for ex in sorted_inputs {
        if !seen_ids.insert(ex.exercise_id.as_str()) {
            return Err(KnowledgeError::InvalidField {
                detail: format!("duplicate exercise_id '{}'", ex.exercise_id),
            });
        }
        let item = extract_normalized_dag(ex)?;
        kb.source_exercise_ids.push(ex.exercise_id.clone());
        kb.source_trace_digests
            .insert(ex.exercise_id.clone(), ex.trace_sha256.clone());
        kb.dags.insert(ex.exercise_id.clone(), item.dag.clone());
        analyzed.push(item);
    }

    let pitfalls = mine_pitfalls(&analyzed);
    let (motifs, grammar) = mine_motifs_and_grammar(&analyzed, &pitfalls);
    kb.pitfalls = pitfalls;
    kb.motifs = motifs;
    kb.motif_grammar = grammar;

    if let Some(ledger) = feedback {
        apply_feedback_to_kb(&mut kb, ledger)?;
    }

    kb.validate()?;
    Ok(kb)
}

/// Validates and folds approved entries from `ledger` into `kb`.
///
/// - Rejects any malformed, duplicate, or out-of-bounds ledger entry before mutating `kb`.
/// - Leaves `Pending` and `Rejected` entries unapplied with explicit diagnostic notes.
/// - Refuses `Approved` entries referencing non-existent motifs/variants (never silently drops).
pub fn apply_feedback_to_kb(
    kb: &mut KnowledgeBaseDto,
    ledger: &FeedbackLedgerDto,
) -> Result<(), KnowledgeError> {
    ledger.validate()?;
    kb.validate()?;

    let mut staged = kb.clone();
    let mut applied_set: BTreeSet<String> = staged.applied_feedback_ids.iter().cloned().collect();

    for entry in &ledger.entries {
        if entry.approval_status != FeedbackApprovalStatus::Approved {
            staged.diagnostics.push(format!(
                "Skipped feedback '{}' (status={:?}): only Approved feedback may mutate authoritative knowledge.",
                entry.feedback_id, entry.approval_status
            ));
            continue;
        }
        if applied_set.contains(&entry.feedback_id) {
            continue;
        }

        match &entry.action {
            FeedbackActionDto::AdjustVariantPriority {
                motif_id,
                variant_id,
                delta_milli,
            } => {
                let motif = staged.motifs.get_mut(motif_id).ok_or_else(|| {
                    KnowledgeError::FeedbackValidation {
                        feedback_id: entry.feedback_id.clone(),
                        detail: format!("target motif '{motif_id}' not found"),
                    }
                })?;
                let variant = motif
                    .workflows
                    .iter_mut()
                    .find(|w| w.variant_id == *variant_id)
                    .ok_or_else(|| KnowledgeError::FeedbackValidation {
                        feedback_id: entry.feedback_id.clone(),
                        detail: format!("target variant '{variant_id}' not found in '{motif_id}'"),
                    })?;
                let new_fb = variant
                    .priority_breakdown
                    .feedback_delta_milli
                    .saturating_add(*delta_milli);
                variant.priority_breakdown = PriorityScoreBreakdownDto::compute(
                    variant.priority_breakdown.frequency_component_milli,
                    variant.priority_breakdown.economy_component_milli,
                    new_fb,
                );
                motif.workflows.sort_by(|a, b| {
                    b.priority_breakdown
                        .total_milli
                        .cmp(&a.priority_breakdown.total_milli)
                        .then_with(|| a.variant_id.cmp(&b.variant_id))
                });
            }
            FeedbackActionDto::AddContextGuard {
                motif_id,
                variant_id,
                guard,
            } => {
                let motif = staged.motifs.get_mut(motif_id).ok_or_else(|| {
                    KnowledgeError::FeedbackValidation {
                        feedback_id: entry.feedback_id.clone(),
                        detail: format!("target motif '{motif_id}' not found"),
                    }
                })?;
                let variant = motif
                    .workflows
                    .iter_mut()
                    .find(|w| w.variant_id == *variant_id)
                    .ok_or_else(|| KnowledgeError::FeedbackValidation {
                        feedback_id: entry.feedback_id.clone(),
                        detail: format!("target variant '{variant_id}' not found in '{motif_id}'"),
                    })?;
                if !variant.context_guards.contains(guard) {
                    variant.context_guards.push(guard.clone());
                    variant.context_guards.sort();
                }
            }
            FeedbackActionDto::RegisterAlternativeVariant { motif_id, variant } => {
                let motif = staged.motifs.get_mut(motif_id).ok_or_else(|| {
                    KnowledgeError::FeedbackValidation {
                        feedback_id: entry.feedback_id.clone(),
                        detail: format!("target motif '{motif_id}' not found"),
                    }
                })?;
                if motif
                    .workflows
                    .iter()
                    .any(|w| w.variant_id == variant.variant_id)
                {
                    return Err(KnowledgeError::FeedbackValidation {
                        feedback_id: entry.feedback_id.clone(),
                        detail: format!(
                            "variant '{}' already exists in motif '{motif_id}'",
                            variant.variant_id
                        ),
                    });
                }
                motif.workflows.push(variant.clone());
                motif.workflows.sort_by(|a, b| {
                    b.priority_breakdown
                        .total_milli
                        .cmp(&a.priority_breakdown.total_milli)
                        .then_with(|| a.variant_id.cmp(&b.variant_id))
                });
            }
            FeedbackActionDto::RegisterPitfall { entry: pitfall } => {
                if staged.pitfalls.contains_key(&pitfall.pitfall_id) {
                    return Err(KnowledgeError::FeedbackValidation {
                        feedback_id: entry.feedback_id.clone(),
                        detail: format!("pitfall '{}' already exists", pitfall.pitfall_id),
                    });
                }
                staged
                    .pitfalls
                    .insert(pitfall.pitfall_id.clone(), pitfall.clone());
            }
            FeedbackActionDto::AdjustDefectThreshold { defect_code, value } => {
                staged.defect_thresholds.insert(defect_code.clone(), *value);
            }
        }
        applied_set.insert(entry.feedback_id.clone());
    }

    staged.applied_feedback_ids = applied_set.into_iter().collect();
    staged.diagnostics.sort();
    staged.diagnostics.dedup();
    staged.validate()?;
    *kb = staged;
    Ok(())
}
