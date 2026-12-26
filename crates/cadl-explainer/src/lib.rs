//! CADL Layer 5: Deterministic-first, offline-safe explanation boundary and verifier.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Provide a provider-agnostic [`ExplainerProvider`] trait (offline [`DisabledProvider`] by
//!   default; zero required network or HTTP dependencies).
//! - Accept structured [`StepExplanationRequest`] snapshots derived exclusively from Layer 4
//!   (`cadl-reconstruct`) — never raw unrestricted logs or DXF files.
//! - Verify every generated draft deterministically via [`verify_explanation`], blocking invented
//!   numbers, unknown entity handles, missing citations, or overstated certainty on uncertain steps.

pub mod dto;
pub mod provider;
pub mod verifier;

use cadl_reconstruct::ReconstructedStepDto;

pub use dto::{
    CitedEvidenceRef, EXPLAINER_SCHEMA_ID, EXPLAINER_SCHEMA_VERSION, ExplainerConfig,
    ExplanationStatus, RawExplanationDraft, StepExplanationDto, StepExplanationRequest,
    VerifierFinding,
};
pub use provider::{DisabledProvider, ExplainerError, ExplainerProvider, MockProvider};
pub use verifier::verify_explanation;

/// Generates and deterministically verifies an explanation overlay for one Layer 4 step.
pub fn explain_step(
    provider: &dyn ExplainerProvider,
    step: &ReconstructedStepDto,
) -> Result<StepExplanationDto, ExplainerError> {
    let request = StepExplanationRequest::from_step(step);
    let draft = provider.draft_explanation(&request)?;
    Ok(verify_explanation(&request, draft))
}

#[cfg(test)]
mod tests {
    use cadl_reconstruct::{EpistemicTag, StepLifecycle, StepMatchStatus, TypedOperation};

    use super::*;

    fn sample_step(status: StepMatchStatus) -> ReconstructedStepDto {
        ReconstructedStepDto {
            step_id: "step-001".to_owned(),
            step_index: 0,
            source_block_index: 0,
            line_start: 10,
            line_end: 13,
            raw_command: Some("CIRCLE".to_owned()),
            normalized_command: Some("CIRCLE".to_owned()),
            is_repeat: false,
            lifecycle: StepLifecycle::Active,
            superseded_by_step_id: None,
            epistemic: EpistemicTag::ObservedLog,
            operation: TypedOperation::Circle {
                center: None,
                radius: None,
                diameter: None,
                mode: None,
            },
            summary: "Draw CIRCLE radius 8 at 40,80".to_owned(),
            geometry_matches: Vec::new(),
            match_status: status,
            candidate_matches: Vec::new(),
            match_explanation: None,
            notes: Vec::new(),
            rationale: None,
            motif_id: None,
            variant_id: None,
            alternative_workflows: Vec::new(),
            pitfall_warnings: Vec::new(),
            pattern_provenance: Vec::new(),
        }
    }

    #[test]
    fn disabled_provider_keeps_core_offline() {
        let step = sample_step(StepMatchStatus::Unverified);
        let err = explain_step(&DisabledProvider, &step).expect_err("offline default");
        assert_eq!(err, ExplainerError::Disabled);
    }

    #[test]
    fn verifier_blocks_invented_numbers_and_overstated_certainty() {
        let step = sample_step(StepMatchStatus::Ambiguous);
        let draft = RawExplanationDraft {
            prose: "Confirmed CIRCLE with radius 42.".to_owned(),
            citations: vec![CitedEvidenceRef {
                step_id: "step-001".to_owned(),
                line_start: 10,
                line_end: 13,
                entity_handle: Some("DEAD".to_owned()),
            }],
            provider_label: "mock".to_owned(),
        };
        let verified = explain_step(&MockProvider::new(draft), &step).expect("verify mock");
        assert_eq!(verified.status, ExplanationStatus::BlockedByVerifier);
        assert!(
            verified
                .verifier_findings
                .iter()
                .any(|f| f.code == "UNSUPPORTED_NUMBER")
        );
        assert!(
            verified
                .verifier_findings
                .iter()
                .any(|f| f.code == "UNKNOWN_ENTITY_HANDLE")
        );
        assert!(
            verified
                .verifier_findings
                .iter()
                .any(|f| f.code == "OVERSTATED_CERTAINTY")
        );
    }

    #[test]
    fn verifier_accepts_grounded_cited_explanation() {
        let step = sample_step(StepMatchStatus::Confirmed);
        let draft = RawExplanationDraft {
            prose: "Creates a circle of radius 8 centered at 40,80.".to_owned(),
            citations: vec![CitedEvidenceRef {
                step_id: "step-001".to_owned(),
                line_start: 10,
                line_end: 13,
                entity_handle: None,
            }],
            provider_label: "mock".to_owned(),
        };
        let verified = explain_step(&MockProvider::new(draft), &step).expect("verify mock");
        assert_eq!(verified.status, ExplanationStatus::PendingReview);
        assert!(verified.verifier_findings.is_empty());
    }
}
