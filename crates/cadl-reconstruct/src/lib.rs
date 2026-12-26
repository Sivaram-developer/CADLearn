//! CADL Layer 4: Deterministic AutoCAD drawing-process reconstruction.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Transform a parsed command-log transcript ([`ParsedLogDto`]) and an optional
//!   [`GeometrySceneDto`] into a deterministic [`ReconstructedProcessDto`]
//!   (`cadl.reconstruct.process` `1.0.0`).
//! - Extract typed parameters for core 2D drafting, modification, organization, and annotation
//!   commands while preserving exact numeric values and 1-based line numbers.
//! - Track cancelled, errored, truncated, filtered, and `UNDO`-superseded steps explicitly without
//!   discarding source provenance.
//! - Group active instructional steps conservatively into inferred teaching stages.
//! - Report missing evidence, GUI-only gaps, and log/DXF mismatches explicitly.
//!
//! # Boundaries
//! - Upstream: Layer 2 (`cadl-log-parser`) and optional Layer 3 (`cadl-analysis`).
//! - Downstream: Layer 5 (`cadl-explainer`) and Layer 6 (`cadl-docgen`).
//! - Purely deterministic; makes no AI or network calls.

mod correlate;
pub mod dto;
mod extractors;
mod undo;

use cadl_analysis::GeometrySceneDto;
use cadl_log_parser::{
    CommandCategory, CommandOutcome, EvidenceStatus, ParsedLogDto, VerificationStatusDto,
};

pub use cadl_log_parser::VerificationStatusDto as ProcessVerificationStatusDto;
pub use dto::{
    CoordParamDto, EpistemicTag, GapItemDto, GeometryCandidateDto, GeometryCorrelationStatus,
    GeometryMatchDto, MatchConfidence, NumericParamDto, RECONSTRUCT_SCHEMA_ID,
    RECONSTRUCT_SCHEMA_VERSION, ReconstructedProcessDto, ReconstructedStepDto, StageKind,
    StepLifecycle, StepMatchStatus, TeachingStageDto, TypedOperation,
};

/// Options controlling deterministic reconstruction.
#[derive(Debug, Clone, Default)]
pub struct ReconstructOptions {
    /// When `true`, include filtered navigation/system steps inside inferred teaching stages.
    /// Defaults to `false` (filtered steps remain in `steps` for provenance, omitted from stages).
    pub include_filtered_in_stages: bool,
}

/// Reconstructs a drawing process deterministically from a parsed command-log transcript and
/// an optional DXF [`GeometrySceneDto`].
#[must_use]
pub fn reconstruct_process(
    transcript: &ParsedLogDto,
    scene: Option<&GeometrySceneDto>,
    options: &ReconstructOptions,
) -> ReconstructedProcessDto {
    let mut steps = Vec::with_capacity(transcript.command_blocks.len());
    let mut gaps = Vec::new();

    for (idx, block) in transcript.command_blocks.iter().enumerate() {
        let step_id = format!("step-{:03}", idx + 1);
        let lifecycle = classify_lifecycle(block);
        let epistemic = map_evidence(block.evidence, lifecycle);
        let extracted = extractors::extract_command(block, &transcript.records, epistemic);

        let mut notes = extracted.notes;
        if block.is_repeat {
            notes.push("Inferred command repeat from empty 'Command:' prompt.".to_owned());
        }
        if let Some(reason) = &block.filter_reason {
            notes.push(format!("Marked filtered: {reason}."));
        }

        if matches!(
            lifecycle,
            StepLifecycle::Cancelled | StepLifecycle::ErrorReported | StepLifecycle::Truncated
        ) {
            let code = match lifecycle {
                StepLifecycle::Cancelled => "COMMAND_CANCELLED",
                StepLifecycle::ErrorReported => "COMMAND_ERROR_REPORTED",
                StepLifecycle::Truncated => "COMMAND_TRUNCATED",
                _ => "COMMAND_INCOMPLETE",
            };
            gaps.push(GapItemDto {
                code: code.to_owned(),
                epistemic: EpistemicTag::ObservedLog,
                message: format!(
                    "Step '{step_id}' ({}) at lines {}..={} ended with status {:?}.",
                    block
                        .normalized_command
                        .as_deref()
                        .or(block.raw_command.as_deref())
                        .unwrap_or("UNKNOWN"),
                    block.line_start,
                    block.line_end,
                    lifecycle
                ),
                line_start: Some(block.line_start),
                line_end: Some(block.line_end),
                entity_handle: None,
            });
        }

        if !block.command_known && lifecycle == StepLifecycle::Active {
            gaps.push(GapItemDto {
                code: "UNKNOWN_COMMAND".to_owned(),
                epistemic: EpistemicTag::Unknown,
                message: format!(
                    "Unrecognized command '{}' at lines {}..={} was preserved generically without guessing semantics.",
                    block
                        .raw_command
                        .as_deref()
                        .unwrap_or("<empty>"),
                    block.line_start,
                    block.line_end
                ),
                line_start: Some(block.line_start),
                line_end: Some(block.line_end),
                entity_handle: None,
            });
        }

        steps.push(ReconstructedStepDto {
            step_id,
            step_index: idx,
            source_block_index: block.block_index,
            line_start: block.line_start,
            line_end: block.line_end,
            raw_command: block.raw_command.clone(),
            normalized_command: block.normalized_command.clone(),
            is_repeat: block.is_repeat,
            lifecycle,
            superseded_by_step_id: None,
            epistemic,
            operation: extracted.operation,
            summary: extracted.summary,
            geometry_matches: Vec::new(),
            match_status: StepMatchStatus::NotApplicable,
            candidate_matches: Vec::new(),
            match_explanation: None,
            notes,
            rationale: None,
            motif_id: None,
            variant_id: None,
            alternative_workflows: Vec::new(),
            pitfall_warnings: Vec::new(),
            pattern_provenance: Vec::new(),
        });
    }

    // Track UNDO / REDO / OOPS reversals without deleting superseded steps.
    undo::apply_undo_tracking(&mut steps, transcript, &mut gaps);

    // Optional DXF geometry correlation.
    let (geometry_correlation_status, source_dxf) = match scene {
        Some(sc) => {
            correlate::correlate_with_scene(&mut steps, sc, &mut gaps);
            (GeometryCorrelationStatus::Correlated, sc.source.clone())
        }
        None => {
            gaps.push(GapItemDto {
                code: "DXF_NOT_PROVIDED".to_owned(),
                epistemic: EpistemicTag::Unknown,
                message: "No DXF geometry scene was provided; reconstruction is based solely on command-log text and cannot verify final geometry or detect GUI-only actions.".to_owned(),
                line_start: None,
                line_end: None,
                entity_handle: None,
            });
            (GeometryCorrelationStatus::NotProvidedLogOnly, None)
        }
    };

    // Group active instructional steps conservatively into inferred teaching stages.
    let stages = build_stages(&steps, transcript, options.include_filtered_in_stages);

    let mut limitations = vec![
        if transcript.cad_family == "autocad" {
            "Standard AutoCAD LOGFILEON transcripts omit timestamps, mouse picks, selection-set handles, and many dialog-box actions.".to_owned()
        } else {
            "Command-log transcripts may omit timestamps, mouse picks, selection-set handles, and GUI dialog choices.".to_owned()
        },
        "Teaching stage boundaries are heuristic groupings tagged as 'inferred' rather than observed CAD metadata.".to_owned(),
    ];
    let verification: VerificationStatusDto = transcript.verification.clone();
    if !verification.is_verified() {
        limitations.push(
            "Parser and reconstruction rules have not yet been calibrated against genuine CAD benchmark captures (verification.tested_versions is empty)."
                .to_owned(),
        );
    } else if !verification.untested_target_versions.is_empty() {
        limitations.push(format!(
            "Verified only on [{}]; target release(s) [{}] remain untested pending real captures.",
            verification.tested_versions.join(", "),
            verification.untested_target_versions.join(", ")
        ));
    }

    ReconstructedProcessDto {
        schema: RECONSTRUCT_SCHEMA_ID.to_owned(),
        schema_version: RECONSTRUCT_SCHEMA_VERSION.to_owned(),
        cad_family: transcript.cad_family.clone(),
        autocad_verified: verification.is_verified(),
        verification,
        geometry_correlation_status,
        source_log: transcript.source.clone(),
        source_dxf,
        steps,
        stages,
        gaps,
        limitations,
        ambiguity_notes: Vec::new(),
    }
}

fn classify_lifecycle(block: &cadl_log_parser::CommandBlockDto) -> StepLifecycle {
    if block.filtered {
        return StepLifecycle::FilteredNavigation;
    }
    match block.outcome {
        CommandOutcome::Cancelled => StepLifecycle::Cancelled,
        CommandOutcome::ErrorReported => StepLifecycle::ErrorReported,
        CommandOutcome::Truncated => StepLifecycle::Truncated,
        CommandOutcome::CompletedOrEnded | CommandOutcome::Uncertain => StepLifecycle::Active,
    }
}

fn map_evidence(status: EvidenceStatus, lifecycle: StepLifecycle) -> EpistemicTag {
    if lifecycle == StepLifecycle::Truncated {
        return EpistemicTag::Unknown;
    }
    match status {
        EvidenceStatus::Observed => EpistemicTag::ObservedLog,
        EvidenceStatus::Inferred => EpistemicTag::Inferred,
        EvidenceStatus::Uncertain => EpistemicTag::Unknown,
    }
}

fn stage_kind_for_step(step: &ReconstructedStepDto, transcript: &ParsedLogDto) -> StageKind {
    if matches!(
        step.operation,
        TypedOperation::Hatch { .. } | TypedOperation::Dimension { .. }
    ) {
        return StageKind::AnnotationAndHatching;
    }
    let category = transcript
        .command_blocks
        .get(step.source_block_index)
        .map_or(CommandCategory::Unknown, |b| b.command_category);

    match category {
        CommandCategory::OrganizeOrSetup => StageKind::DrawingSetup,
        CommandCategory::Draw => StageKind::PrimaryGeometry,
        CommandCategory::Modify => StageKind::RefinementAndEditing,
        CommandCategory::Annotation => StageKind::AnnotationAndHatching,
        CommandCategory::NavigationOrSystem | CommandCategory::Unknown => StageKind::Other,
    }
}

fn stage_title(kind: StageKind) -> &'static str {
    match kind {
        StageKind::DrawingSetup => "Drawing Setup & Organization",
        StageKind::PrimaryGeometry => "Primary Geometry Construction",
        StageKind::RefinementAndEditing => "Geometry Refinement & Editing",
        StageKind::AnnotationAndHatching => "Annotation & Hatching",
        StageKind::Other => "Additional Commands",
    }
}

fn build_stages(
    steps: &[ReconstructedStepDto],
    transcript: &ParsedLogDto,
    include_filtered: bool,
) -> Vec<TeachingStageDto> {
    let mut stages: Vec<TeachingStageDto> = Vec::new();

    for step in steps {
        let include = match step.lifecycle {
            StepLifecycle::Active => !matches!(step.operation, TypedOperation::UndoOrRedo { .. }),
            StepLifecycle::FilteredNavigation => include_filtered,
            StepLifecycle::Cancelled
            | StepLifecycle::SupersededByUndo
            | StepLifecycle::ErrorReported
            | StepLifecycle::Truncated => false,
        };
        if !include {
            continue;
        }

        let kind = stage_kind_for_step(step, transcript);
        if let Some(last) = stages.last_mut()
            && last.kind == kind
        {
            last.step_ids.push(step.step_id.clone());
            continue;
        }

        let stage_id = format!("stage-{:02}", stages.len() + 1);
        stages.push(TeachingStageDto {
            stage_id,
            kind,
            title: stage_title(kind).to_owned(),
            epistemic: EpistemicTag::Inferred,
            step_ids: vec![step.step_id.clone()],
        });
    }

    stages
}
