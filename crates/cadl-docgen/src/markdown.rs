//! Deterministic no-AI Markdown renderer over [`LessonDto`].

use std::collections::BTreeMap;
use std::fmt::Write as _;

use cadl_reconstruct::{EpistemicTag, GeometryCorrelationStatus, StepLifecycle};

use crate::dto::{LessonDto, LessonStepDto};

/// Configuration for deterministic Markdown export.
#[derive(Debug, Clone)]
pub struct MarkdownOptions {
    /// Include epistemic provenance badges (`[Observed]`, `[Geometry]`, `[Inferred]`, `[Unknown]`).
    pub show_epistemic_badges: bool,
    /// Include a collapsible/appendix section listing cancelled, undone, or filtered steps.
    pub include_non_active_appendix: bool,
}

impl Default for MarkdownOptions {
    fn default() -> Self {
        Self {
            show_epistemic_badges: true,
            include_non_active_appendix: true,
        }
    }
}

/// Renders a [`LessonDto`] into clean, deterministic, student-friendly Markdown with zero AI calls.
#[must_use]
pub fn render_markdown(lesson: &LessonDto, options: &MarkdownOptions) -> String {
    let mut out = String::new();

    let _ = writeln!(out, "# {}", lesson.title);
    if let Some(sub) = &lesson.subtitle {
        let _ = writeln!(out, "\n_{sub}_");
    }
    let _ = writeln!(out);

    // Provenance & verification summary table
    let _ = writeln!(out, "## Session Provenance & Verification Status");
    let _ = writeln!(out);
    let _ = writeln!(out, "| Property | Value |");
    let _ = writeln!(out, "| --- | --- |");
    if let Some(log) = &lesson.source_log {
        let short_hash: String = log.sha256.chars().take(12).collect();
        let _ = writeln!(
            out,
            "| Command Log | `{}` ({} bytes, SHA-256 `{short_hash}...`) |",
            log.file_name, log.byte_len
        );
    } else if lesson.source_dxf.is_some() {
        let _ = writeln!(
            out,
            "| Input Mode | Synthesized from DXF/scene + Knowledge Base (no command log) |"
        );
    } else {
        let _ = writeln!(out, "| Command Log | Inline / in-memory transcript |");
    }
    if let Some(dxf) = &lesson.source_dxf {
        let short_hash: String = dxf.sha256.chars().take(12).collect();
        let _ = writeln!(
            out,
            "| Source DXF | `{}` ({} bytes, SHA-256 `{short_hash}...`) |",
            dxf.file_name, dxf.byte_len
        );
    }
    let corr_label = match lesson.geometry_correlation_status {
        GeometryCorrelationStatus::NotProvidedLogOnly => {
            "Command-log only (no DXF geometry supplied)"
        }
        GeometryCorrelationStatus::Correlated => "Correlated with DXF geometry scene",
    };
    let _ = writeln!(out, "| Geometry Correlation | {corr_label} |");
    let _ = writeln!(
        out,
        "| AutoCAD 2024–2027 Verified | {} |",
        if lesson.autocad_verified {
            "Yes (calibrated against genuine AutoCAD 2027 R26.0 capture)"
        } else {
            "No (rules not yet calibrated on real AutoCAD captures)"
        }
    );
    let _ = writeln!(out);

    // Map step_id -> LessonStepDto for fast lookup
    let step_map: BTreeMap<&str, &LessonStepDto> = lesson
        .steps
        .iter()
        .map(|s| (s.step_id.as_str(), s))
        .collect();

    let mut rendered_step_ids: Vec<&str> = Vec::new();
    let mut step_counter = 0usize;

    // Order sections by their earliest visible step's display_order so cross-section reordering works.
    let mut ordered_sections: Vec<(usize, &crate::dto::LessonSectionDto, Vec<&LessonStepDto>)> =
        lesson
            .sections
            .iter()
            .enumerate()
            .filter_map(|(orig_idx, section)| {
                let mut section_steps: Vec<&LessonStepDto> = section
                    .step_ids
                    .iter()
                    .filter_map(|id| step_map.get(id.as_str()).copied())
                    .filter(|s| s.visible)
                    .collect();
                section_steps.sort_by_key(|s| s.display_order);
                (!section_steps.is_empty()).then_some((orig_idx, section, section_steps))
            })
            .collect();
    ordered_sections.sort_by_key(|(orig_idx, _, steps)| (steps[0].display_order, *orig_idx));

    // Render ordered sections and their visible steps with continuous 1-based step numbering.
    for (sec_idx, (_, section, section_steps)) in ordered_sections.iter().enumerate() {
        let badge = if options.show_epistemic_badges {
            format!(" {}", epistemic_badge(section.epistemic))
        } else {
            String::new()
        };
        let _ = writeln!(out, "## {}. {}{badge}", sec_idx + 1, section.title);
        let _ = writeln!(out);

        for step in section_steps {
            step_counter += 1;
            rendered_step_ids.push(step.step_id.as_str());
            write_step(&mut out, step_counter, step, options);
        }
    }

    // Any visible active steps not assigned to a section
    let mut unsectioned: Vec<&LessonStepDto> = lesson
        .steps
        .iter()
        .filter(|s| s.visible && !rendered_step_ids.contains(&s.step_id.as_str()))
        .collect();
    unsectioned.sort_by_key(|s| s.display_order);

    if !unsectioned.is_empty() {
        let _ = writeln!(out, "## Additional Steps");
        let _ = writeln!(out);
        for step in unsectioned {
            step_counter += 1;
            write_step(&mut out, step_counter, step, options);
        }
    }

    // Ambiguities & multiple valid interpretations
    if !lesson.ambiguity_notes.is_empty() {
        let _ = writeln!(out, "## Ambiguities & Alternative Interpretations");
        let _ = writeln!(out);
        for note in &lesson.ambiguity_notes {
            let _ = writeln!(out, "- {note}");
        }
        let _ = writeln!(out);
    }

    // Gaps & Uncertainty
    if !lesson.gaps.is_empty() {
        let _ = writeln!(out, "## Gaps & Unknowns");
        let _ = writeln!(out);
        for gap in &lesson.gaps {
            let badge = if options.show_epistemic_badges {
                format!("{} ", epistemic_badge(gap.epistemic))
            } else {
                String::new()
            };
            let loc = match (gap.line_start, gap.line_end) {
                (Some(s), Some(e)) => format!(" (log lines {s}–{e})"),
                _ => String::new(),
            };
            let _ = writeln!(out, "- {badge}`{}`{loc}: {}", gap.code, gap.message);
        }
        let _ = writeln!(out);
    }

    // Non-active appendix (cancelled, undone, filtered, errored, truncated)
    if options.include_non_active_appendix {
        let non_active: Vec<&LessonStepDto> = lesson
            .steps
            .iter()
            .filter(|s| s.lifecycle != StepLifecycle::Active)
            .collect();
        if !non_active.is_empty() {
            let _ = writeln!(out, "## Appendix: Undone, Cancelled, or Filtered Commands");
            let _ = writeln!(out);
            let _ = writeln!(out, "| Step | Command | Lines | Status | Summary |");
            let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
            for step in non_active {
                let _ = writeln!(
                    out,
                    "| `{}` | `{}` | {}–{} | `{}` | {} |",
                    step.step_id,
                    step.command,
                    step.line_start,
                    step.line_end,
                    lifecycle_label(step.lifecycle),
                    step.auto_summary.replace('|', "\\|")
                );
            }
            let _ = writeln!(out);
        }
    }

    // Limitations
    if !lesson.limitations.is_empty() {
        let _ = writeln!(out, "## Limitations");
        let _ = writeln!(out);
        for item in &lesson.limitations {
            let _ = writeln!(out, "- {item}");
        }
    }

    out
}

fn write_step(
    out: &mut String,
    display_num: usize,
    step: &LessonStepDto,
    options: &MarkdownOptions,
) {
    let badge = if options.show_epistemic_badges {
        format!(" {}", epistemic_badge(step.epistemic))
    } else {
        String::new()
    };
    let _ = writeln!(
        out,
        "### Step {display_num}: `{}` — {}{badge}",
        step.command, step.auto_summary
    );
    let _ = writeln!(
        out,
        "- **Source:** `{}` (log lines {}–{})",
        step.step_id, step.line_start, step.line_end
    );
    if !step.parameters.is_empty() {
        let _ = writeln!(out, "- **Parameters:**");
        for param in &step.parameters {
            let line_ref = param
                .line_number
                .map_or_else(String::new, |n| format!(" (line {n})"));
            let _ = writeln!(out, "  - {}: `{}`{line_ref}", param.label, param.value);
        }
    }
    if !step.geometry_refs.is_empty() {
        let _ = writeln!(out, "- **Verified DXF Geometry:**");
        for g in &step.geometry_refs {
            let _ = writeln!(out, "  - `[Geometry]` {g}");
        }
    }
    if let Some(why) = &step.rationale {
        let _ = writeln!(out, "- **Why This Step:** {why}");
    }
    if step.motif_id.is_some() || !step.pattern_provenance.is_empty() {
        let mut refs = Vec::new();
        if let Some(mid) = &step.motif_id {
            refs.push(format!("motif `{mid}`"));
        }
        if let Some(vid) = &step.variant_id {
            refs.push(format!("variant `{vid}`"));
        }
        for p in &step.pattern_provenance {
            refs.push(format!("`{p}`"));
        }
        let _ = writeln!(out, "- **Pattern Provenance:** {}", refs.join(", "));
    }
    if !step.alternative_workflows.is_empty() {
        let _ = writeln!(
            out,
            "- **Alternative Valid Workflows:** {}",
            step.alternative_workflows.join(" | ")
        );
    }
    if !step.pitfall_warnings.is_empty() {
        let _ = writeln!(out, "- **Watch Out:**");
        for w in &step.pitfall_warnings {
            let _ = writeln!(out, "  - {w}");
        }
    }
    if let Some(note) = &step.instructor_note {
        let _ = writeln!(out, "- **Instructor Note:** {note}");
    }
    for caveat in &step.caveats {
        let _ = writeln!(out, "- _Note:_ {caveat}");
    }
    let _ = writeln!(out);
}

fn epistemic_badge(tag: EpistemicTag) -> &'static str {
    match tag {
        EpistemicTag::ObservedLog => "`[Observed]`",
        EpistemicTag::ObservedTrace => "`[Observed Trace]`",
        EpistemicTag::EstablishedGeometry => "`[Geometry]`",
        EpistemicTag::VerifiedSyntheticPlan => "`[Verified Plan]`",
        EpistemicTag::Inferred => "`[Inferred]`",
        EpistemicTag::UnverifiedSyntheticFallback => "`[Unverified Fallback]`",
        EpistemicTag::Unknown => "`[Unknown]`",
    }
}

fn lifecycle_label(lc: StepLifecycle) -> &'static str {
    match lc {
        StepLifecycle::Active => "active",
        StepLifecycle::Cancelled => "cancelled",
        StepLifecycle::SupersededByUndo => "undone",
        StepLifecycle::ErrorReported => "error",
        StepLifecycle::Truncated => "truncated",
        StepLifecycle::FilteredNavigation => "filtered",
    }
}
