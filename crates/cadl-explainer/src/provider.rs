//! Provider-agnostic explanation trait and zero-network built-in providers.

use std::fmt;

use crate::dto::{RawExplanationDraft, StepExplanationRequest};

/// Errors produced when invoking an [`ExplainerProvider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplainerError {
    /// Explanation generation is disabled in offline-only mode.
    Disabled,
    /// Provider rejected or failed to generate a response.
    ProviderFailure {
        /// Diagnostic message (never contains API secrets).
        message: String,
    },
}

impl fmt::Display for ExplainerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disabled => {
                write!(
                    f,
                    "AI explanation layer is disabled (offline deterministic mode)."
                )
            }
            Self::ProviderFailure { message } => write!(f, "explainer provider failed: {message}"),
        }
    }
}

impl std::error::Error for ExplainerError {}

/// Trait implemented by offline mocks or optional caller-supplied explanation providers.
/// (No built-in HTTP or AI client exists in `cadl-explainer`.)
pub trait ExplainerProvider {
    /// Short non-secret label describing this provider.
    fn provider_label(&self) -> &'static str;

    /// Drafts an explanation using only the structured [`StepExplanationRequest`].
    fn draft_explanation(
        &self,
        request: &StepExplanationRequest,
    ) -> Result<RawExplanationDraft, ExplainerError>;
}

/// Default offline provider used when no AI backend is configured.
#[derive(Debug, Default, Clone, Copy)]
pub struct DisabledProvider;

impl ExplainerProvider for DisabledProvider {
    fn provider_label(&self) -> &'static str {
        "offline-disabled"
    }

    fn draft_explanation(
        &self,
        _request: &StepExplanationRequest,
    ) -> Result<RawExplanationDraft, ExplainerError> {
        Err(ExplainerError::Disabled)
    }
}

/// Deterministic mock provider for offline testing of the verification pipeline.
#[derive(Debug, Clone)]
pub struct MockProvider {
    draft: RawExplanationDraft,
}

impl MockProvider {
    /// Creates a mock provider returning `draft` verbatim.
    #[must_use]
    pub fn new(draft: RawExplanationDraft) -> Self {
        Self { draft }
    }
}

impl ExplainerProvider for MockProvider {
    fn provider_label(&self) -> &'static str {
        "mock"
    }

    fn draft_explanation(
        &self,
        _request: &StepExplanationRequest,
    ) -> Result<RawExplanationDraft, ExplainerError> {
        Ok(self.draft.clone())
    }
}
