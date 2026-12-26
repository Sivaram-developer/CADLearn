//! CADL Layer 6: Editable teaching-document IR and deterministic exporters.
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Responsibilities
//! - Convert a Layer 4 [`ReconstructedProcessDto`] into an editable [`LessonDto`]
//!   (`cadl.docgen.lesson` `1.0.0`) keeping immutable log/geometry provenance separate from
//!   instructor edits.
//! - Render deterministic, student-friendly Markdown lessons with zero AI dependencies.
//!
//! # Boundaries
//! - Upstream: Layer 4 (`cadl-reconstruct`) and optional Layer 5 (`cadl-explainer`).
//! - Purely deterministic; makes no network or AI calls.

pub mod dto;
pub mod html;
pub mod markdown;
pub mod svg;

use cadl_reconstruct::{
    EpistemicTag, ReconstructedProcessDto, ReconstructedStepDto, StepLifecycle, TypedOperation,
};

pub use dto::{
    LESSON_SCHEMA_ID, LESSON_SCHEMA_VERSION, LessonDto, LessonParamDto, LessonSectionDto,
    LessonStepDto, LessonTemplateDto, StepAttachmentDto, TEMPLATE_SCHEMA_ID,
    TEMPLATE_SCHEMA_VERSION,
};
pub use html::{HtmlOptions, render_html};
pub use markdown::{MarkdownOptions, render_markdown};
pub use svg::{SvgOptions, render_scene_svg};

/// Returns visible lesson sections ordered by their earliest visible step's `display_order`.
pub(crate) fn ordered_visible_sections(
    lesson: &LessonDto,
) -> Vec<(&LessonSectionDto, Vec<&LessonStepDto>)> {
    let step_map: std::collections::BTreeMap<&str, &LessonStepDto> = lesson
        .steps
        .iter()
        .map(|s| (s.step_id.as_str(), s))
        .collect();
    let mut ordered: Vec<(usize, &LessonSectionDto, Vec<&LessonStepDto>)> = lesson
        .sections
        .iter()
        .enumerate()
        .filter_map(|(orig_idx, section)| {
            let mut steps: Vec<&LessonStepDto> = section
                .step_ids
                .iter()
                .filter_map(|id| step_map.get(id.as_str()).copied())
                .filter(|s| s.visible)
                .collect();
            steps.sort_by_key(|s| s.display_order);
            (!steps.is_empty()).then_some((orig_idx, section, steps))
        })
        .collect();
    ordered.sort_by_key(|(orig_idx, _, steps)| (steps[0].display_order, *orig_idx));
    ordered
        .into_iter()
        .map(|(_, sec, steps)| (sec, steps))
        .collect()
}

pub(crate) fn lifecycle_label(lc: StepLifecycle) -> &'static str {
    match lc {
        StepLifecycle::Active => "active",
        StepLifecycle::Cancelled => "cancelled",
        StepLifecycle::SupersededByUndo => "undone",
        StepLifecycle::ErrorReported => "error",
        StepLifecycle::Truncated => "truncated",
        StepLifecycle::FilteredNavigation => "filtered",
    }
}

/// Validates that an embedded attachment URL is strictly PNG or JPEG base64 data.
#[must_use]
pub fn is_safe_image_data_url(url: &str) -> bool {
    url.starts_with("data:image/png;base64,") || url.starts_with("data:image/jpeg;base64,")
}

/// Options controlling how a [`LessonDto`] is built from a reconstructed process.
#[derive(Debug, Clone)]
pub struct LessonBuildOptions {
    /// Lesson title override (defaults to file-derived or generic title).
    pub title: Option<String>,
    /// Optional subtitle or learning objective.
    pub subtitle: Option<String>,
}

impl Default for LessonBuildOptions {
    fn default() -> Self {
        Self {
            title: None,
            subtitle: Some(
                "Generated deterministically from AutoCAD command-log evidence.".to_owned(),
            ),
        }
    }
}

/// Builds an editable [`LessonDto`] from a Layer 4 [`ReconstructedProcessDto`].
#[must_use]
pub fn build_lesson(process: &ReconstructedProcessDto, options: &LessonBuildOptions) -> LessonDto {
    let title = options.title.clone().unwrap_or_else(|| {
        process.source_log.as_ref().map_or_else(
            || "AutoCAD Drawing Process Lesson".to_owned(),
            |s| format!("AutoCAD Drawing Lesson: {}", s.file_name),
        )
    });

    let sections = process
        .stages
        .iter()
        .map(|st| LessonSectionDto {
            section_id: st.stage_id.clone(),
            title: st.title.clone(),
            epistemic: st.epistemic,
            step_ids: st.step_ids.clone(),
        })
        .collect();

    let steps = process
        .steps
        .iter()
        .enumerate()
        .map(|(idx, step)| build_lesson_step(idx, step))
        .collect();

    LessonDto {
        schema: LESSON_SCHEMA_ID.to_owned(),
        schema_version: LESSON_SCHEMA_VERSION.to_owned(),
        title,
        subtitle: options.subtitle.clone(),
        autocad_verified: process.verification.is_verified(),
        verification: process.verification.clone(),
        geometry_correlation_status: process.geometry_correlation_status,
        source_log: process.source_log.clone(),
        source_dxf: process.source_dxf.clone(),
        sections,
        steps,
        gaps: process.gaps.clone(),
        limitations: process.limitations.clone(),
        ambiguity_notes: process.ambiguity_notes.clone(),
    }
}

fn build_lesson_step(display_order: usize, step: &ReconstructedStepDto) -> LessonStepDto {
    let command = step
        .normalized_command
        .clone()
        .or_else(|| step.raw_command.clone())
        .unwrap_or_else(|| "UNKNOWN".to_owned());

    let visible = step.lifecycle == StepLifecycle::Active
        && !matches!(step.operation, TypedOperation::UndoOrRedo { .. });

    let parameters = extract_lesson_params(&step.operation, step.epistemic);
    let geometry_refs = step
        .geometry_matches
        .iter()
        .map(|m| match &m.entity_handle {
            Some(h) => format!(
                "{} (handle `{}`, layer `{}`): {}",
                m.entity_type, h, m.layer, m.match_reason
            ),
            None => format!(
                "{} (layer `{}`): {}",
                m.entity_type, m.layer, m.match_reason
            ),
        })
        .collect();

    let candidate_handles = step
        .candidate_matches
        .iter()
        .map(|c| {
            c.entity_handle
                .clone()
                .unwrap_or_else(|| format!("#{}", c.entity_index))
        })
        .collect();

    LessonStepDto {
        step_id: step.step_id.clone(),
        command,
        line_start: step.line_start,
        line_end: step.line_end,
        lifecycle: step.lifecycle,
        epistemic: step.epistemic,
        auto_summary: step.summary.clone(),
        instructor_note: None,
        visible,
        display_order,
        parameters,
        geometry_refs,
        match_status: step.match_status,
        candidate_handles,
        match_explanation: step.match_explanation.clone(),
        explanation: None,
        caveats: step.notes.clone(),
        attachments: Vec::new(),
        rationale: step.rationale.clone(),
        motif_id: step.motif_id.clone(),
        variant_id: step.variant_id.clone(),
        alternative_workflows: step.alternative_workflows.clone(),
        pitfall_warnings: step.pitfall_warnings.clone(),
        pattern_provenance: step.pattern_provenance.clone(),
    }
}

fn extract_lesson_params(
    op: &TypedOperation,
    fallback_epistemic: EpistemicTag,
) -> Vec<LessonParamDto> {
    let mut out = Vec::new();
    match op {
        TypedOperation::Line { points, closed } => {
            for (i, p) in points.iter().enumerate() {
                out.push(LessonParamDto {
                    label: format!("Point {}", i + 1),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
            if *closed {
                out.push(LessonParamDto {
                    label: "Closure".to_owned(),
                    value: "Close".to_owned(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Pline {
            points,
            closed,
            arc_mode_used,
            width_specified,
        } => {
            for (i, p) in points.iter().enumerate() {
                out.push(LessonParamDto {
                    label: format!("Vertex {}", i + 1),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
            if *closed {
                out.push(LessonParamDto {
                    label: "Closure".to_owned(),
                    value: "Close".to_owned(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            if *arc_mode_used {
                out.push(LessonParamDto {
                    label: "Arc segments".to_owned(),
                    value: "Used".to_owned(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            if *width_specified {
                out.push(LessonParamDto {
                    label: "Width".to_owned(),
                    value: "Specified".to_owned(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Circle {
            center,
            radius,
            diameter,
            mode,
        } => {
            if let Some(c) = center {
                out.push(LessonParamDto {
                    label: "Center".to_owned(),
                    value: c.raw.clone(),
                    line_number: Some(c.line_number),
                    epistemic: c.epistemic,
                });
            }
            if let Some(r) = radius {
                out.push(LessonParamDto {
                    label: "Radius".to_owned(),
                    value: r.raw.clone(),
                    line_number: Some(r.line_number),
                    epistemic: r.epistemic,
                });
            }
            if let Some(d) = diameter {
                out.push(LessonParamDto {
                    label: "Diameter".to_owned(),
                    value: d.raw.clone(),
                    line_number: Some(d.line_number),
                    epistemic: d.epistemic,
                });
            }
            if let Some(m) = mode {
                out.push(LessonParamDto {
                    label: "Mode".to_owned(),
                    value: m.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Offset {
            distance,
            through_mode,
            ..
        } => {
            if let Some(d) = distance {
                out.push(LessonParamDto {
                    label: "Distance".to_owned(),
                    value: d.raw.clone(),
                    line_number: Some(d.line_number),
                    epistemic: d.epistemic,
                });
            } else if *through_mode {
                out.push(LessonParamDto {
                    label: "Mode".to_owned(),
                    value: "Through".to_owned(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Fillet { radius, .. } => {
            if let Some(r) = radius {
                out.push(LessonParamDto {
                    label: "Radius".to_owned(),
                    value: r.raw.clone(),
                    line_number: Some(r.line_number),
                    epistemic: r.epistemic,
                });
            }
        }
        TypedOperation::Chamfer {
            distances,
            angle_deg,
            ..
        } => {
            for (i, d) in distances.iter().enumerate() {
                out.push(LessonParamDto {
                    label: format!("Distance {}", i + 1),
                    value: d.raw.clone(),
                    line_number: Some(d.line_number),
                    epistemic: d.epistemic,
                });
            }
            if let Some(a) = angle_deg {
                out.push(LessonParamDto {
                    label: "Angle (deg)".to_owned(),
                    value: a.raw.clone(),
                    line_number: Some(a.line_number),
                    epistemic: a.epistemic,
                });
            }
        }
        TypedOperation::Rectang {
            first_corner,
            second_corner,
            dimensions,
            ..
        } => {
            if let Some(c) = first_corner {
                out.push(LessonParamDto {
                    label: "First corner".to_owned(),
                    value: c.raw.clone(),
                    line_number: Some(c.line_number),
                    epistemic: c.epistemic,
                });
            }
            if let Some(c) = second_corner {
                out.push(LessonParamDto {
                    label: "Second corner".to_owned(),
                    value: c.raw.clone(),
                    line_number: Some(c.line_number),
                    epistemic: c.epistemic,
                });
            }
            if let Some((w, h)) = dimensions {
                out.push(LessonParamDto {
                    label: "Dimensions".to_owned(),
                    value: format!("{} x {}", w.raw, h.raw),
                    line_number: Some(w.line_number),
                    epistemic: w.epistemic,
                });
            }
        }
        TypedOperation::Rotate {
            base_point,
            angle_deg,
            ..
        } => {
            if let Some(b) = base_point {
                out.push(LessonParamDto {
                    label: "Base point".to_owned(),
                    value: b.raw.clone(),
                    line_number: Some(b.line_number),
                    epistemic: b.epistemic,
                });
            }
            if let Some(a) = angle_deg {
                out.push(LessonParamDto {
                    label: "Angle (deg)".to_owned(),
                    value: a.raw.clone(),
                    line_number: Some(a.line_number),
                    epistemic: a.epistemic,
                });
            }
        }
        TypedOperation::Mirror {
            first_point,
            second_point,
            erase_source,
        } => {
            if let Some(p) = first_point {
                out.push(LessonParamDto {
                    label: "Mirror point 1".to_owned(),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
            if let Some(p) = second_point {
                out.push(LessonParamDto {
                    label: "Mirror point 2".to_owned(),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
            if let Some(erase) = erase_source {
                out.push(LessonParamDto {
                    label: "Erase source".to_owned(),
                    value: if *erase { "Yes" } else { "No" }.to_owned(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Layer {
            target_layer,
            options,
        } => {
            if let Some(name) = target_layer {
                out.push(LessonParamDto {
                    label: "Layer".to_owned(),
                    value: name.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            if !options.is_empty() {
                out.push(LessonParamDto {
                    label: "Options".to_owned(),
                    value: options.join(", "),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Hatch {
            pattern,
            scale,
            angle_deg,
            selection_mode,
            ..
        } => {
            if let Some(p) = pattern {
                out.push(LessonParamDto {
                    label: "Pattern".to_owned(),
                    value: p.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            if let Some(s) = scale {
                out.push(LessonParamDto {
                    label: "Scale".to_owned(),
                    value: s.raw.clone(),
                    line_number: Some(s.line_number),
                    epistemic: s.epistemic,
                });
            }
            if let Some(a) = angle_deg {
                out.push(LessonParamDto {
                    label: "Angle (deg)".to_owned(),
                    value: a.raw.clone(),
                    line_number: Some(a.line_number),
                    epistemic: a.epistemic,
                });
            }
            if let Some(sel) = selection_mode {
                out.push(LessonParamDto {
                    label: "Boundary selection".to_owned(),
                    value: sel.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Limits {
            lower_left,
            upper_right,
            mode,
        } => {
            if let Some(ll) = lower_left {
                out.push(LessonParamDto {
                    label: "Lower-left".to_owned(),
                    value: ll.raw.clone(),
                    line_number: Some(ll.line_number),
                    epistemic: ll.epistemic,
                });
            }
            if let Some(ur) = upper_right {
                out.push(LessonParamDto {
                    label: "Upper-right".to_owned(),
                    value: ur.raw.clone(),
                    line_number: Some(ur.line_number),
                    epistemic: ur.epistemic,
                });
            }
            if let Some(m) = mode {
                out.push(LessonParamDto {
                    label: "Mode".to_owned(),
                    value: m.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Units {
            length_format,
            length_precision,
            angle_format,
            angle_precision,
            angle_direction,
            clockwise,
        } => {
            if let Some(v) = length_format {
                out.push(LessonParamDto {
                    label: "Length format".to_owned(),
                    value: v.raw.clone(),
                    line_number: Some(v.line_number),
                    epistemic: v.epistemic,
                });
            }
            if let Some(v) = length_precision {
                out.push(LessonParamDto {
                    label: "Length precision".to_owned(),
                    value: v.raw.clone(),
                    line_number: Some(v.line_number),
                    epistemic: v.epistemic,
                });
            }
            if let Some(v) = angle_format {
                out.push(LessonParamDto {
                    label: "Angle format".to_owned(),
                    value: v.raw.clone(),
                    line_number: Some(v.line_number),
                    epistemic: v.epistemic,
                });
            }
            if let Some(v) = angle_precision {
                out.push(LessonParamDto {
                    label: "Angle precision".to_owned(),
                    value: v.raw.clone(),
                    line_number: Some(v.line_number),
                    epistemic: v.epistemic,
                });
            }
            if let Some(v) = angle_direction {
                out.push(LessonParamDto {
                    label: "Angle 0 direction".to_owned(),
                    value: v.raw.clone(),
                    line_number: Some(v.line_number),
                    epistemic: v.epistemic,
                });
            }
            if let Some(cw) = clockwise {
                out.push(LessonParamDto {
                    label: "Clockwise".to_owned(),
                    value: if *cw { "Yes" } else { "No" }.to_owned(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::DimStyle { action, style_name } => {
            if let Some(act) = action {
                out.push(LessonParamDto {
                    label: "Action".to_owned(),
                    value: act.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            if let Some(name) = style_name {
                out.push(LessonParamDto {
                    label: "Style".to_owned(),
                    value: name.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Xline {
            orientation,
            through_points,
        } => {
            if let Some(o) = orientation {
                out.push(LessonParamDto {
                    label: "Orientation".to_owned(),
                    value: o.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            for (i, p) in through_points.iter().enumerate() {
                out.push(LessonParamDto {
                    label: format!("Through point {}", i + 1),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
        }
        TypedOperation::Text {
            insertion_point,
            text_value,
            ..
        } => {
            if let Some(p) = insertion_point {
                out.push(LessonParamDto {
                    label: "Insertion point".to_owned(),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
            if let Some(t) = text_value {
                out.push(LessonParamDto {
                    label: "Text".to_owned(),
                    value: t.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Insert {
            block_name,
            insertion_point,
            scale_x,
            scale_y,
            rotation_deg,
        } => {
            if let Some(name) = block_name {
                out.push(LessonParamDto {
                    label: "Block".to_owned(),
                    value: name.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            if let Some(p) = insertion_point {
                out.push(LessonParamDto {
                    label: "Insertion point".to_owned(),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
            if let Some(sx) = scale_x {
                out.push(LessonParamDto {
                    label: "Scale X".to_owned(),
                    value: sx.raw.clone(),
                    line_number: Some(sx.line_number),
                    epistemic: sx.epistemic,
                });
            }
            if let Some(sy) = scale_y {
                out.push(LessonParamDto {
                    label: "Scale Y".to_owned(),
                    value: sy.raw.clone(),
                    line_number: Some(sy.line_number),
                    epistemic: sy.epistemic,
                });
            }
            if let Some(rot) = rotation_deg {
                out.push(LessonParamDto {
                    label: "Rotation (deg)".to_owned(),
                    value: rot.raw.clone(),
                    line_number: Some(rot.line_number),
                    epistemic: rot.epistemic,
                });
            }
        }
        TypedOperation::Generic { raw_inputs, .. } => {
            if !raw_inputs.is_empty() {
                out.push(LessonParamDto {
                    label: "Inputs".to_owned(),
                    value: raw_inputs.join(", "),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Arc {
            points,
            radius,
            angle_deg,
            ..
        } => {
            for (i, p) in points.iter().enumerate() {
                out.push(LessonParamDto {
                    label: format!("Point {}", i + 1),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
            if let Some(r) = radius {
                out.push(LessonParamDto {
                    label: "Radius".to_owned(),
                    value: r.raw.clone(),
                    line_number: Some(r.line_number),
                    epistemic: r.epistemic,
                });
            }
            if let Some(a) = angle_deg {
                out.push(LessonParamDto {
                    label: "Angle (deg)".to_owned(),
                    value: a.raw.clone(),
                    line_number: Some(a.line_number),
                    epistemic: a.epistemic,
                });
            }
        }
        TypedOperation::Copy {
            base_point,
            displacements,
            ..
        } => {
            if let Some(b) = base_point {
                out.push(LessonParamDto {
                    label: "Base point".to_owned(),
                    value: b.raw.clone(),
                    line_number: Some(b.line_number),
                    epistemic: b.epistemic,
                });
            }
            for (i, d) in displacements.iter().enumerate() {
                out.push(LessonParamDto {
                    label: format!("Target {}", i + 1),
                    value: d.raw.clone(),
                    line_number: Some(d.line_number),
                    epistemic: d.epistemic,
                });
            }
        }
        TypedOperation::Move {
            base_point,
            displacement,
        } => {
            if let Some(b) = base_point {
                out.push(LessonParamDto {
                    label: "Base point".to_owned(),
                    value: b.raw.clone(),
                    line_number: Some(b.line_number),
                    epistemic: b.epistemic,
                });
            }
            if let Some(d) = displacement {
                out.push(LessonParamDto {
                    label: "Displacement".to_owned(),
                    value: d.raw.clone(),
                    line_number: Some(d.line_number),
                    epistemic: d.epistemic,
                });
            }
        }
        TypedOperation::Dimension {
            points,
            text_override,
            measured_text,
            ..
        } => {
            for (i, p) in points.iter().enumerate() {
                out.push(LessonParamDto {
                    label: format!("Point {}", i + 1),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
            if let Some(m) = measured_text {
                out.push(LessonParamDto {
                    label: "Measured text".to_owned(),
                    value: m.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            if let Some(txt) = text_override {
                out.push(LessonParamDto {
                    label: "Text override".to_owned(),
                    value: txt.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
        }
        TypedOperation::Ucs {
            origin,
            angle_deg,
            mode,
        } => {
            if let Some(m) = mode {
                out.push(LessonParamDto {
                    label: "Mode".to_owned(),
                    value: m.clone(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            if let Some(o) = origin {
                out.push(LessonParamDto {
                    label: "Origin".to_owned(),
                    value: o.raw.clone(),
                    line_number: Some(o.line_number),
                    epistemic: o.epistemic,
                });
            }
            if let Some(a) = angle_deg {
                out.push(LessonParamDto {
                    label: "Z-axis angle (deg)".to_owned(),
                    value: a.raw.clone(),
                    line_number: Some(a.line_number),
                    epistemic: a.epistemic,
                });
            }
        }
        TypedOperation::Array {
            mode,
            count,
            spacing,
            angle_deg,
            base_point,
        } => {
            out.push(LessonParamDto {
                label: "Mode".to_owned(),
                value: mode.clone(),
                line_number: None,
                epistemic: fallback_epistemic,
            });
            if let Some(c) = count {
                out.push(LessonParamDto {
                    label: "Count".to_owned(),
                    value: c.to_string(),
                    line_number: None,
                    epistemic: fallback_epistemic,
                });
            }
            if let Some(s) = spacing {
                out.push(LessonParamDto {
                    label: "Spacing / pitch".to_owned(),
                    value: s.raw.clone(),
                    line_number: Some(s.line_number),
                    epistemic: s.epistemic,
                });
            }
            if let Some(a) = angle_deg {
                out.push(LessonParamDto {
                    label: "Step angle (deg)".to_owned(),
                    value: a.raw.clone(),
                    line_number: Some(a.line_number),
                    epistemic: a.epistemic,
                });
            }
            if let Some(b) = base_point {
                out.push(LessonParamDto {
                    label: "Base / center".to_owned(),
                    value: b.raw.clone(),
                    line_number: Some(b.line_number),
                    epistemic: b.epistemic,
                });
            }
        }
        TypedOperation::BlockInsert {
            block_name,
            position,
            scale,
            rotation_deg,
        } => {
            out.push(LessonParamDto {
                label: "Block".to_owned(),
                value: block_name.clone(),
                line_number: None,
                epistemic: fallback_epistemic,
            });
            if let Some(p) = position {
                out.push(LessonParamDto {
                    label: "Position".to_owned(),
                    value: p.raw.clone(),
                    line_number: Some(p.line_number),
                    epistemic: p.epistemic,
                });
            }
            if let Some(s) = scale {
                out.push(LessonParamDto {
                    label: "Scale".to_owned(),
                    value: s.raw.clone(),
                    line_number: Some(s.line_number),
                    epistemic: s.epistemic,
                });
            }
            if let Some(r) = rotation_deg {
                out.push(LessonParamDto {
                    label: "Rotation (deg)".to_owned(),
                    value: r.raw.clone(),
                    line_number: Some(r.line_number),
                    epistemic: r.epistemic,
                });
            }
        }
        TypedOperation::Trim { .. }
        | TypedOperation::Extend { .. }
        | TypedOperation::UndoOrRedo { .. }
        | TypedOperation::Erase { .. } => {}
    }
    out
}
