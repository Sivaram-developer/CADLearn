//! Deterministic, offline, print-ready standalone HTML renderer over [`LessonDto`].
//!
//! Produces a self-contained HTML5 document with zero external network dependencies, embedded
//! 2D SVG preview (when a [`GeometrySceneDto`] is supplied), strict XML/HTML escaping on all
//! dynamic values, and `@media print` styling for crisp PDF export.

use std::fmt::Write as _;

use cadl_analysis::GeometrySceneDto;
use cadl_explainer::ExplanationStatus;
use cadl_reconstruct::{EpistemicTag, GeometryCorrelationStatus, StepLifecycle, StepMatchStatus};

use crate::dto::{LessonDto, LessonStepDto};
use crate::svg::{SvgOptions, escape_xml, render_scene_svg};
use crate::{is_safe_image_data_url, lifecycle_label, ordered_visible_sections};

/// Configuration for deterministic standalone HTML export.
#[derive(Debug, Clone)]
pub struct HtmlOptions {
    /// Include epistemic provenance badges (`Observed`, `Geometry`, `Inferred`, `Unknown`).
    pub show_epistemic_badges: bool,
    /// Include an appendix table of undone, cancelled, filtered, or errored commands.
    pub include_non_active_appendix: bool,
    /// Include embedded 2D SVG diagram when a [`GeometrySceneDto`] is provided.
    pub embed_svg: bool,
    /// SVG viewport options when embedding geometry.
    pub svg: SvgOptions,
}

impl Default for HtmlOptions {
    fn default() -> Self {
        Self {
            show_epistemic_badges: true,
            include_non_active_appendix: true,
            embed_svg: true,
            svg: SvgOptions::default(),
        }
    }
}

/// Renders a [`LessonDto`] (plus optional [`GeometrySceneDto`]) into a self-contained HTML5 document.
#[must_use]
pub fn render_html(
    lesson: &LessonDto,
    scene: Option<&GeometrySceneDto>,
    options: &HtmlOptions,
) -> String {
    let mut out = String::new();
    let title_esc = escape_xml(&lesson.title);

    let _ = writeln!(out, "<!DOCTYPE html>");
    let _ = writeln!(out, "<html lang=\"en\">");
    let _ = writeln!(out, "<head>");
    let _ = writeln!(out, "  <meta charset=\"utf-8\" />");
    let _ = writeln!(
        out,
        "  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />"
    );
    let _ = writeln!(out, "  <title>{title_esc}</title>");
    let _ = writeln!(out, "  <style>{EMBEDDED_CSS}</style>");
    let _ = writeln!(out, "</head>");
    let _ = writeln!(out, "<body>");
    let _ = writeln!(out, "<main class=\"doc\">");

    let _ = writeln!(out, "  <header class=\"doc-header\">");
    let _ = writeln!(
        out,
        "    <div class=\"eyebrow\">CADLearn Teaching Guide</div>"
    );
    let _ = writeln!(out, "    <h1>{title_esc}</h1>");
    if let Some(sub) = &lesson.subtitle
        && !sub.trim().is_empty()
    {
        let _ = writeln!(out, "    <p class=\"subtitle\">{}</p>", escape_xml(sub));
    }
    let _ = writeln!(out, "  </header>");

    // Provenance table
    let _ = writeln!(out, "  <section class=\"card provenance\">");
    let _ = writeln!(out, "    <h2>Session Provenance &amp; Verification</h2>");
    let _ = writeln!(out, "    <table><tbody>");
    if let Some(log) = &lesson.source_log {
        let short_hash: String = log.sha256.chars().take(12).collect();
        let _ = writeln!(
            out,
            "      <tr><th>Command Log</th><td><code>{}</code> ({} bytes, SHA-256 <code>{}...</code>)</td></tr>",
            escape_xml(&log.file_name),
            log.byte_len,
            escape_xml(&short_hash)
        );
    } else if lesson.source_dxf.is_some() {
        let _ = writeln!(
            out,
            "      <tr><th>Input Mode</th><td>Synthesized from DXF/scene + Knowledge Base (no command log)</td></tr>"
        );
    } else {
        let _ = writeln!(
            out,
            "      <tr><th>Command Log</th><td>Inline / in-memory transcript</td></tr>"
        );
    }
    if let Some(dxf) = &lesson.source_dxf {
        let short_hash: String = dxf.sha256.chars().take(12).collect();
        let _ = writeln!(
            out,
            "      <tr><th>DXF Drawing</th><td><code>{}</code> ({} bytes, SHA-256 <code>{}...</code>)</td></tr>",
            escape_xml(&dxf.file_name),
            dxf.byte_len,
            escape_xml(&short_hash)
        );
    }
    let corr_label = match lesson.geometry_correlation_status {
        GeometryCorrelationStatus::NotProvidedLogOnly => {
            "Command-log only (no DXF geometry supplied)"
        }
        GeometryCorrelationStatus::Correlated => "Correlated with DXF geometry scene",
    };
    let _ = writeln!(
        out,
        "      <tr><th>Geometry Correlation</th><td>{corr_label}</td></tr>"
    );
    if lesson.source_log.is_none() && lesson.source_dxf.is_some() {
        let _ = writeln!(
            out,
            "      <tr><th>Verification</th><td>Synthetic plan (2D replay equivalence; not claimed historical)</td></tr>"
        );
    } else {
        let tested_label = if lesson.verification.tested_versions.is_empty() {
            if lesson.autocad_verified {
                "Calibrated (legacy flag; exact version list absent)".to_owned()
            } else {
                "None yet (rules not calibrated on real captures)".to_owned()
            }
        } else {
            lesson.verification.tested_versions.join(", ")
        };
        let untested_label = if lesson.verification.untested_target_versions.is_empty() {
            "None specified".to_owned()
        } else {
            format!(
                "{} (pending real captures)",
                lesson.verification.untested_target_versions.join(", ")
            )
        };
        let _ = writeln!(
            out,
            "      <tr><th>Tested Versions</th><td>{}</td></tr>",
            escape_xml(&tested_label)
        );
        let _ = writeln!(
            out,
            "      <tr><th>Untested Target Range</th><td>{}</td></tr>",
            escape_xml(&untested_label)
        );
    }
    let _ = writeln!(out, "    </tbody></table>");
    let _ = writeln!(out, "  </section>");

    // Embedded SVG geometry preview when available
    if options.embed_svg
        && let Some(sc) = scene
        && let Some(svg) = render_scene_svg(sc, &options.svg)
    {
        let _ = writeln!(out, "  <section class=\"card geometry-preview\">");
        let _ = writeln!(out, "    <h2>Verified 2D DXF Geometry</h2>");
        let _ = writeln!(out, "    <div class=\"svg-frame\">{svg}</div>");
        let _ = writeln!(out, "  </section>");
    }

    let ordered_sections = ordered_visible_sections(lesson);
    let mut rendered_step_ids: Vec<&str> = Vec::new();
    let mut step_counter = 0usize;

    for (sec_idx, (section, section_steps)) in ordered_sections.iter().enumerate() {
        let _ = writeln!(out, "  <section class=\"lesson-section\">");
        let badge = if options.show_epistemic_badges {
            format!(" {}", epistemic_badge_html(section.epistemic))
        } else {
            String::new()
        };
        let _ = writeln!(
            out,
            "    <h2>{}. {}{badge}</h2>",
            sec_idx + 1,
            escape_xml(&section.title)
        );
        for step in section_steps {
            step_counter += 1;
            rendered_step_ids.push(step.step_id.as_str());
            write_step_html(&mut out, step_counter, step, options);
        }
        let _ = writeln!(out, "  </section>");
    }

    let mut unsectioned: Vec<&LessonStepDto> = lesson
        .steps
        .iter()
        .filter(|s| s.visible && !rendered_step_ids.contains(&s.step_id.as_str()))
        .collect();
    unsectioned.sort_by_key(|s| s.display_order);

    if !unsectioned.is_empty() {
        let _ = writeln!(out, "  <section class=\"lesson-section\">");
        let _ = writeln!(out, "    <h2>Additional Steps</h2>");
        for step in unsectioned {
            step_counter += 1;
            write_step_html(&mut out, step_counter, step, options);
        }
        let _ = writeln!(out, "  </section>");
    }

    if !lesson.ambiguity_notes.is_empty() {
        let _ = writeln!(out, "  <section class=\"card gaps\">");
        let _ = writeln!(
            out,
            "    <h2>Ambiguities &amp; Alternative Interpretations</h2>"
        );
        let _ = writeln!(out, "    <ul>");
        for note in &lesson.ambiguity_notes {
            let _ = writeln!(out, "      <li>{}</li>", escape_xml(note));
        }
        let _ = writeln!(out, "    </ul>");
        let _ = writeln!(out, "  </section>");
    }

    if !lesson.gaps.is_empty() {
        let _ = writeln!(out, "  <section class=\"card gaps\">");
        let _ = writeln!(out, "    <h2>Gaps &amp; Unknowns</h2>");
        let _ = writeln!(out, "    <ul>");
        for gap in &lesson.gaps {
            let badge = if options.show_epistemic_badges {
                format!("{} ", epistemic_badge_html(gap.epistemic))
            } else {
                String::new()
            };
            let loc = match (gap.line_start, gap.line_end) {
                (Some(s), Some(e)) => format!(" <span class=\"meta\">(lines {s}–{e})</span>"),
                _ => String::new(),
            };
            let _ = writeln!(
                out,
                "      <li>{badge}<code>{}</code>{loc}: {}</li>",
                escape_xml(&gap.code),
                escape_xml(&gap.message)
            );
        }
        let _ = writeln!(out, "    </ul>");
        let _ = writeln!(out, "  </section>");
    }

    if options.include_non_active_appendix {
        let non_active: Vec<&LessonStepDto> = lesson
            .steps
            .iter()
            .filter(|s| s.lifecycle != StepLifecycle::Active)
            .collect();
        if !non_active.is_empty() {
            let _ = writeln!(out, "  <section class=\"card appendix\">");
            let _ = writeln!(
                out,
                "    <h2>Appendix: Undone, Cancelled, or Filtered Commands</h2>"
            );
            let _ = writeln!(
                out,
                "    <table><thead><tr><th>Step</th><th>Command</th><th>Lines</th><th>Status</th><th>Summary</th></tr></thead><tbody>"
            );
            for step in non_active {
                let _ = writeln!(
                    out,
                    "      <tr><td><code>{}</code></td><td><code>{}</code></td><td>{}–{}</td><td><code>{}</code></td><td>{}</td></tr>",
                    escape_xml(&step.step_id),
                    escape_xml(&step.command),
                    step.line_start,
                    step.line_end,
                    lifecycle_label(step.lifecycle),
                    escape_xml(&step.auto_summary)
                );
            }
            let _ = writeln!(out, "    </tbody></table>");
            let _ = writeln!(out, "  </section>");
        }
    }

    if !lesson.limitations.is_empty() {
        let _ = writeln!(out, "  <section class=\"card limitations\">");
        let _ = writeln!(out, "    <h2>Limitations</h2>");
        let _ = writeln!(out, "    <ul>");
        for item in &lesson.limitations {
            let _ = writeln!(out, "      <li>{}</li>", escape_xml(item));
        }
        let _ = writeln!(out, "    </ul>");
        let _ = writeln!(out, "  </section>");
    }

    let _ = writeln!(out, "</main>");
    let _ = writeln!(out, "</body>");
    let _ = writeln!(out, "</html>");
    out
}

fn write_step_html(
    out: &mut String,
    display_num: usize,
    step: &LessonStepDto,
    options: &HtmlOptions,
) {
    let badge = if options.show_epistemic_badges {
        epistemic_badge_html(step.epistemic)
    } else {
        String::new()
    };
    let match_badge = match_status_badge_html(step.match_status);
    let _ = writeln!(
        out,
        "    <article class=\"step\" id=\"preview-step-{}\">",
        escape_xml(&step.step_id)
    );
    let _ = writeln!(out, "      <div class=\"step-head\">");
    let _ = writeln!(
        out,
        "        <h3><span class=\"step-num\">Step {display_num}</span> <code class=\"cmd\">{}</code> {}</h3>",
        escape_xml(&step.command),
        escape_xml(&step.auto_summary)
    );
    let source_ref = if step.line_start > 0 {
        format!(
            "{} · lines {}–{}",
            escape_xml(&step.step_id),
            step.line_start,
            step.line_end
        )
    } else {
        format!("{} · synthetic", escape_xml(&step.step_id))
    };
    let _ = writeln!(
        out,
        "        <div class=\"step-meta\">{badge}{match_badge} <span class=\"source-ref\">{source_ref}</span></div>"
    );
    let _ = writeln!(out, "      </div>");
    if let Some(exp) = &step.match_explanation {
        let _ = writeln!(
            out,
            "      <p class=\"match-rationale\">{}</p>",
            escape_xml(exp)
        );
    }
    if !step.candidate_handles.is_empty() {
        let _ = writeln!(
            out,
            "      <p class=\"caveat\"><strong>Ambiguous candidates:</strong> {}</p>",
            step.candidate_handles
                .iter()
                .map(|h| format!("<code>{}</code>", escape_xml(h)))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    if !step.parameters.is_empty() {
        let _ = writeln!(out, "      <dl class=\"params\">");
        for param in &step.parameters {
            let line_ref = param
                .line_number
                .filter(|&n| n > 0)
                .map_or_else(String::new, |n| {
                    format!(" <span class=\"meta\">(line {n})</span>")
                });
            let _ = writeln!(
                out,
                "        <dt>{}</dt><dd><code>{}</code>{line_ref}</dd>",
                escape_xml(&param.label),
                escape_xml(&param.value)
            );
        }
        let _ = writeln!(out, "      </dl>");
    }

    if !step.geometry_refs.is_empty() {
        let _ = writeln!(out, "      <div class=\"geom-refs\">");
        let _ = writeln!(out, "        <strong>Verified DXF Geometry:</strong>");
        let _ = writeln!(out, "        <ul>");
        for g in &step.geometry_refs {
            let _ = writeln!(
                out,
                "          <li>{} {}</li>",
                epistemic_badge_html(EpistemicTag::EstablishedGeometry),
                escape_xml(g)
            );
        }
        let _ = writeln!(out, "        </ul>");
        let _ = writeln!(out, "      </div>");
    }

    if let Some(why) = &step.rationale {
        let _ = writeln!(
            out,
            "      <p class=\"match-rationale\"><strong>Why this step:</strong> {}</p>",
            escape_xml(why)
        );
    }
    if step.motif_id.is_some() || !step.pattern_provenance.is_empty() {
        let mut refs = Vec::new();
        if let Some(mid) = &step.motif_id {
            refs.push(format!("motif <code>{}</code>", escape_xml(mid)));
        }
        if let Some(vid) = &step.variant_id {
            refs.push(format!("variant <code>{}</code>", escape_xml(vid)));
        }
        for p in &step.pattern_provenance {
            refs.push(format!("<code>{}</code>", escape_xml(p)));
        }
        let _ = writeln!(
            out,
            "      <p class=\"match-rationale\"><strong>Pattern provenance:</strong> {}</p>",
            refs.join(", ")
        );
    }
    if !step.alternative_workflows.is_empty() {
        let _ = writeln!(
            out,
            "      <p class=\"match-rationale\"><strong>Alternatives:</strong> {}</p>",
            escape_xml(&step.alternative_workflows.join(" | "))
        );
    }
    if !step.pitfall_warnings.is_empty() {
        let _ = writeln!(out, "      <div class=\"geom-refs\">");
        let _ = writeln!(out, "        <strong>Watch out:</strong>");
        let _ = writeln!(out, "        <ul>");
        for w in &step.pitfall_warnings {
            let _ = writeln!(out, "          <li>{}</li>", escape_xml(w));
        }
        let _ = writeln!(out, "        </ul>");
        let _ = writeln!(out, "      </div>");
    }

    if let Some(exp) = &step.explanation {
        let body = match exp.status {
            ExplanationStatus::BlockedByVerifier => {
                "<em>Explanation suppressed (blocked by verifier).</em>".to_owned()
            }
            ExplanationStatus::Rejected => {
                "<em>Explanation suppressed (rejected by instructor).</em>".to_owned()
            }
            _ => escape_xml(&exp.prose),
        };
        let _ = writeln!(
            out,
            "      <div class=\"ai-explanation\"><strong>Explanation ({}, {}):</strong> {body}</div>",
            escape_xml(&exp.provider_label),
            escape_xml(&format!("{:?}", exp.status)),
        );
    }
    if let Some(note) = &step.instructor_note
        && !note.trim().is_empty()
    {
        let _ = writeln!(
            out,
            "      <div class=\"instructor-note\"><strong>Instructor note:</strong> {}</div>",
            escape_xml(note)
        );
    }

    for att in &step.attachments {
        if !is_safe_image_data_url(&att.data_url) {
            continue;
        }
        let alt = att
            .caption
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .unwrap_or(&att.file_name);
        let _ = writeln!(out, "      <figure class=\"step-attachment\">");
        let _ = writeln!(
            out,
            "        <img src=\"{}\" alt=\"{}\" />",
            escape_xml(&att.data_url),
            escape_xml(alt)
        );
        if let Some(cap) = &att.caption
            && !cap.trim().is_empty()
        {
            let _ = writeln!(out, "        <figcaption>{}</figcaption>", escape_xml(cap));
        }
        let _ = writeln!(out, "      </figure>");
    }

    for caveat in &step.caveats {
        let _ = writeln!(out, "      <p class=\"caveat\">{}</p>", escape_xml(caveat));
    }
    let _ = writeln!(out, "    </article>");
}

fn epistemic_badge_html(tag: EpistemicTag) -> String {
    let (cls, label) = match tag {
        EpistemicTag::ObservedLog => ("badge-observed", "Observed"),
        EpistemicTag::ObservedTrace => ("badge-observed", "Observed Trace"),
        EpistemicTag::EstablishedGeometry => ("badge-geometry", "Geometry"),
        EpistemicTag::VerifiedSyntheticPlan => ("badge-geometry", "Verified Plan"),
        EpistemicTag::Inferred => ("badge-inferred", "Inferred"),
        EpistemicTag::UnverifiedSyntheticFallback => ("badge-ambiguous", "Unverified Fallback"),
        EpistemicTag::Unknown => ("badge-unknown", "Unknown"),
    };
    format!("<span class=\"badge {cls}\">{label}</span>")
}

fn match_status_badge_html(status: StepMatchStatus) -> String {
    let (cls, label) = match status {
        StepMatchStatus::NotApplicable => return String::new(),
        StepMatchStatus::Confirmed => ("badge-geometry", "Confirmed"),
        StepMatchStatus::PartiallyMatched => ("badge-inferred", "Partially Matched"),
        StepMatchStatus::Ambiguous => ("badge-ambiguous", "Ambiguous"),
        StepMatchStatus::Unmatched => ("badge-unknown", "Unmatched"),
        StepMatchStatus::Unverified => ("badge-unverified", "Unverified"),
    };
    format!(" <span class=\"badge {cls}\">{label}</span>")
}

const EMBEDDED_CSS: &str = "\
:root { color-scheme: light; --ink:#181c20; --ink-2:#4b5563; --muted:#6b7280; --border:rgba(24,28,32,0.12); --surface:#ffffff; --bg:#f4f5f6; --accent:#0b5d8f; }
* { box-sizing: border-box; }
body { margin: 0; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif; color: var(--ink); background: var(--bg); line-height: 1.5; font-variant-numeric: tabular-nums; }
.doc { max-width: 880px; margin: 24px auto; padding: 0 24px 48px; }
.doc-header { border-bottom: 1.5px solid var(--ink); padding-bottom: 16px; margin-bottom: 20px; }
.eyebrow { font-size: 12px; font-weight: 500; color: var(--accent); margin-bottom: 4px; }
h1 { margin: 0 0 6px; font-size: 24px; font-weight: 600; line-height: 1.25; }
h2 { font-size: 16px; font-weight: 600; margin: 0 0 12px; display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
h3 { font-size: 14px; font-weight: 500; margin: 0; line-height: 1.4; }
.subtitle { margin: 0; color: var(--ink-2); font-size: 14px; }
.card { background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 16px 20px; margin-bottom: 16px; }
.lesson-section { margin: 24px 0; }
.step { background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 16px; margin-bottom: 12px; break-inside: avoid; }
.step-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; flex-wrap: wrap; margin-bottom: 8px; }
.step-num { color: var(--accent); font-weight: 500; margin-right: 4px; }
.cmd { background: #e9ecef; color: var(--ink); padding: 2px 6px; border-radius: 4px; font-size: 12px; font-weight: 500; }
.step-meta { display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--muted); }
code { font-family: ui-monospace, SFMono-Regular, Consolas, monospace; font-size: 0.92em; }
.params { display: grid; grid-template-columns: max-content 1fr; gap: 4px 16px; margin: 8px 0; font-size: 13px; }
.params dt { color: var(--ink-2); font-weight: 500; }
.params dd { margin: 0; }
.geom-refs { margin-top: 8px; padding-top: 8px; border-top: 1px solid var(--border); font-size: 13px; }
.geom-refs ul { margin: 4px 0 0 18px; padding: 0; }
.instructor-note { margin-top: 12px; padding: 8px 12px; background: #f2f7fa; border-left: 2px solid var(--accent); font-size: 13px; }
.step-attachment { margin: 12px 0 0; }
.step-attachment img { max-width: 100%; height: auto; border: 1px solid var(--border); border-radius: 6px; display: block; }
.step-attachment figcaption { margin-top: 4px; font-size: 12px; color: var(--muted); }
.caveat { margin: 8px 0 0; font-size: 12px; color: var(--muted); }
.meta { color: var(--muted); font-size: 12px; }
.badge { display: inline-block; padding: 2px 6px; border-radius: 4px; font-size: 11px; font-weight: 500; border: 1px solid transparent; }
.badge-observed { background: #e8f1f6; color: #0b5d8f; border-color: rgba(11,93,143,0.18); }
.badge-geometry { background: #eaf4ee; color: #1f5c3a; border-color: rgba(31,92,58,0.18); }
.badge-inferred { background: #f7f2e7; color: #755311; border-color: rgba(117,83,17,0.20); }
.badge-unknown { background: #f8ecec; color: #8c2a2a; border-color: rgba(140,42,42,0.18); }
.badge-ambiguous { background: #fdf0e1; color: #9a3412; border-color: rgba(154,52,18,0.22); }
.badge-unverified { background: #eef0f2; color: #4b5563; border-color: rgba(24,28,32,0.16); }
.match-rationale { margin: 4px 0 0; font-size: 12px; color: var(--ink-2); }
.ai-explanation { margin-top: 8px; padding: 8px 12px; background: #f7f7f8; border-left: 2px solid #6b7280; font-size: 12px; }
table { width: 100%; border-collapse: collapse; font-size: 13px; }
th, td { text-align: left; padding: 8px; border-bottom: 1px solid var(--border); vertical-align: top; }
th { color: var(--ink-2); font-weight: 500; width: 200px; }
.appendix th { width: auto; }
.svg-frame { border: 1px solid var(--border); border-radius: 6px; overflow: hidden; background: #fbfcfd; }
.cadl-svg { display: block; width: 100%; height: auto; }
@media print {
  body { background: #ffffff; }
  .doc { max-width: none; margin: 0; padding: 0; }
  .card, .step { border-color: #d1d5db; }
  .card { break-inside: avoid; }
}
";
