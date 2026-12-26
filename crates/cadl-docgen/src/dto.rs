//! Versioned editable Lesson IR (`cadl.docgen.lesson` `1.0.0`).
//!
//! Immutable deterministic evidence (commands, line numbers, exact parameters, epistemic tags)
//! is kept distinct from instructor-editable presentation fields (`instructor_note`, `visible`,
//! `display_order`, `title`).

use cadl_analysis::SourceDxfDto;
use cadl_log_parser::SourceLogDto;
use cadl_reconstruct::{EpistemicTag, GapItemDto, GeometryCorrelationStatus, StepLifecycle};
use serde::{Deserialize, Serialize};

/// Stable schema identifier for serialized editable lessons.
pub const LESSON_SCHEMA_ID: &str = "cadl.docgen.lesson";
/// Semantic version of [`LessonDto`] (backward-compatible with `1.0.0` JSON).
pub const LESSON_SCHEMA_VERSION: &str = "1.1.0";

/// Single factual parameter row attached to a lesson step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonParamDto {
    /// Human-readable parameter label (e.g. `"Distance"`, `"Radius"`, `"Point 1"`).
    pub label: String,
    /// Exact verbatim value preserved from the command log.
    pub value: String,
    /// 1-based source line number when applicable.
    pub line_number: Option<usize>,
    /// Epistemic provenance of this parameter.
    pub epistemic: EpistemicTag,
}

/// One lesson step combining immutable source provenance with instructor edit overlays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonStepDto {
    /// Stable deterministic step ID (`"step-001"`, ...).
    pub step_id: String,
    /// Canonical or raw AutoCAD command name.
    pub command: String,
    /// 1-based start line in the raw `.LOG` file.
    pub line_start: usize,
    /// 1-based inclusive end line in the raw `.LOG` file.
    pub line_end: usize,
    /// Step lifecycle from Layer 4.
    pub lifecycle: StepLifecycle,
    /// Epistemic provenance tag from Layer 4.
    pub epistemic: EpistemicTag,
    /// Immutable deterministic summary generated from verified inputs.
    pub auto_summary: String,
    /// Optional instructor-authored explanation or teaching tip.
    pub instructor_note: Option<String>,
    /// Whether this step is shown in student-facing exports.
    pub visible: bool,
    /// Editable display order (0-based).
    pub display_order: usize,
    /// Ordered factual parameters extracted from the log.
    pub parameters: Vec<LessonParamDto>,
    /// Matched DXF geometry descriptions when geometry correlation ran.
    pub geometry_refs: Vec<String>,
    /// Explicit caveats or uncertainty notes for this step.
    pub caveats: Vec<String>,
    /// Factual rationale explaining why this operation is recommended (v1.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    /// Originating `cadl-knowledge` motif ID, if applicable (v1.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motif_id: Option<String>,
    /// Originating `cadl-knowledge` workflow variant ID, if applicable (v1.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_id: Option<String>,
    /// Alternative valid construction paths surfaced for this step (v1.1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternative_workflows: Vec<String>,
    /// Pitfall warnings linked from the Knowledge Base (v1.1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitfall_warnings: Vec<String>,
    /// Provenance citations back to source knowledge recordings (v1.1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pattern_provenance: Vec<String>,
}

/// Logical lesson section grouping one or more steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonSectionDto {
    /// Deterministic section identifier (`"stage-01"`, ...).
    pub section_id: String,
    /// Section heading (editable by instructor).
    pub title: String,
    /// Epistemic tag for this grouping (`Inferred` when derived automatically).
    pub epistemic: EpistemicTag,
    /// Ordered step IDs assigned to this section.
    pub step_ids: Vec<String>,
}

/// Editable, format-agnostic teaching-document IR (`cadl.docgen.lesson` `1.0.0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonDto {
    /// Contract schema identifier (`cadl.docgen.lesson`).
    pub schema: String,
    /// Contract schema version (`1.0.0`).
    pub schema_version: String,
    /// Editable lesson title.
    pub title: String,
    /// Optional editable subtitle or learning objective.
    pub subtitle: Option<String>,
    /// Whether upstream command-log parsing was verified on genuine AutoCAD captures.
    pub autocad_verified: bool,
    /// Whether DXF geometry was correlated.
    pub geometry_correlation_status: GeometryCorrelationStatus,
    /// Source command-log provenance metadata.
    pub source_log: Option<SourceLogDto>,
    /// Source DXF provenance metadata when correlated.
    pub source_dxf: Option<SourceDxfDto>,
    /// Ordered lesson sections.
    pub sections: Vec<LessonSectionDto>,
    /// All lesson steps (including hidden/undone/filtered steps for non-destructive editing).
    pub steps: Vec<LessonStepDto>,
    /// Explicit gaps and ambiguities carried forward from Layer 4.
    pub gaps: Vec<GapItemDto>,
    /// Explicit limitations and verification disclosures.
    pub limitations: Vec<String>,
    /// Explicit ambiguity disclosures when multiple valid construction paths exist (v1.1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguity_notes: Vec<String>,
}

impl LessonDto {
    /// Sets or clears an instructor note on `step_id` without altering immutable provenance.
    /// Returns `true` if `step_id` was found.
    pub fn set_step_note(&mut self, step_id: &str, note: Option<String>) -> bool {
        if let Some(step) = self.steps.iter_mut().find(|s| s.step_id == step_id) {
            step.instructor_note = note;
            return true;
        }
        false
    }

    /// Shows or hides `step_id` in student exports without deleting it from the IR.
    /// Returns `true` if `step_id` was found.
    pub fn set_step_visibility(&mut self, step_id: &str, visible: bool) -> bool {
        if let Some(step) = self.steps.iter_mut().find(|s| s.step_id == step_id) {
            step.visible = visible;
            return true;
        }
        false
    }

    /// Reorders `display_order` according to `ordered_step_ids`; any remaining steps preserve
    /// their relative order after the explicitly listed ones.
    pub fn reorder_steps(&mut self, ordered_step_ids: &[&str]) {
        let mut next_order = 0usize;
        for wanted in ordered_step_ids {
            if let Some(step) = self.steps.iter_mut().find(|s| s.step_id == *wanted) {
                step.display_order = next_order;
                next_order += 1;
            }
        }
        let mut remaining: Vec<usize> = self
            .steps
            .iter()
            .enumerate()
            .filter(|(_, s)| !ordered_step_ids.contains(&s.step_id.as_str()))
            .map(|(i, _)| i)
            .collect();
        remaining.sort_by_key(|&i| self.steps[i].display_order);
        for idx in remaining {
            self.steps[idx].display_order = next_order;
            next_order += 1;
        }
    }
}
