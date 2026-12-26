//! Integration tests for `cadl-docgen` editable Lesson IR and deterministic Markdown export.

use cadl_analysis::{
    BBox2Dto, CivKitDxfAnalyzer, DxfAnalyzer, EntitySummaryDto, GEOMETRY_SCENE_SCHEMA_ID,
    GEOMETRY_SCENE_SCHEMA_VERSION, GeometrySceneDto, Point2Dto, UnitsStatusDto, ValueOrigin,
};
use cadl_docgen::{
    HtmlOptions, LESSON_SCHEMA_ID, LESSON_SCHEMA_VERSION, LessonBuildOptions, LessonDto,
    MarkdownOptions, SvgOptions, build_lesson, render_html, render_markdown, render_scene_svg,
};
use cadl_explainer::{
    EXPLAINER_SCHEMA_ID, EXPLAINER_SCHEMA_VERSION, ExplanationStatus, StepExplanationDto,
};
use cadl_ingest::{IngestOptions, ingest_dxf_file, ingest_log_file};
use cadl_log_parser::{
    CommandRegistry, FilterConfig, ParserOptions, parse_command_log, parse_ingested_log,
};
use cadl_reconstruct::{ReconstructOptions, reconstruct_process};

#[test]
fn lesson_ir_supports_instructor_edits_and_deterministic_markdown_export() {
    let log =
        include_str!("../../cadl-log-parser/tests/synthetic_logs/s01_basic_drafting_synthetic.log");
    let transcript = parse_command_log(
        log,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter: FilterConfig::default_navigation_and_system(),
        },
    )
    .into_dto();
    let process = reconstruct_process(&transcript, None, &ReconstructOptions::default());

    let mut lesson = build_lesson(
        &process,
        &LessonBuildOptions {
            title: Some("Synthetic Bracket Exercise".to_owned()),
            subtitle: None,
        },
    );
    assert_eq!(lesson.schema, LESSON_SCHEMA_ID);
    assert_eq!(lesson.schema_version, LESSON_SCHEMA_VERSION);

    // Apply instructor edits without mutating immutable provenance
    assert!(lesson.set_step_note(
        "step-002",
        Some("Offset inward by 10 units to create wall thickness.".to_owned())
    ));
    let orig_summary = lesson.steps[1].auto_summary.clone();
    assert!(orig_summary.contains("10"));

    // JSON round-trip preserves instructor edits
    let json = serde_json::to_string_pretty(&lesson).expect("serialize lesson");
    let decoded: LessonDto = serde_json::from_str(&json).expect("deserialize lesson");
    assert_eq!(decoded, lesson);

    // Deterministic Markdown contains exact numbers, badges, instructor note, and gaps.
    // Note: s01 uses aliases (`_L`, `O`) and an inferred repeat, so blocks carry `[Inferred]`.
    let md_a = render_markdown(&lesson, &MarkdownOptions::default());
    let md_b = render_markdown(&lesson, &MarkdownOptions::default());
    assert_eq!(md_a, md_b);
    assert!(md_a.contains("# Synthetic Bracket Exercise"));
    assert!(md_a.contains("`[Inferred]`"));
    assert!(md_a.contains("`10`"));
    assert!(md_a.contains("Offset inward by 10 units to create wall thickness."));
    assert!(md_a.contains("## Gaps & Unknowns"));
    assert!(md_a.contains("DXF_NOT_PROVIDED"));
    assert!(md_a.contains("## Appendix: Undone, Cancelled, or Filtered Commands"));

    // Hiding a step removes it from main steps while keeping it in LessonDto
    assert!(lesson.set_step_visibility("step-001", false));
    let md_hidden = render_markdown(&lesson, &MarkdownOptions::default());
    assert!(!md_hidden.contains("Draw closed LINE chain"));
    assert_eq!(lesson.steps[0].step_id, "step-001");

    // Step numbers are continuous across multiple sections (Step 1, Step 2, not Step 1 twice)
    assert!(md_a.contains("### Step 1:"));
    assert!(md_a.contains("### Step 2:"));
}

#[test]
fn canonical_command_renders_observed_badge_and_reordering_works() {
    let log = "\
Command: CIRCLE
Specify center point for circle or [3P/2P/Ttr (tan tan radius)]: 0,0
Specify radius of circle or [Diameter]: 15
Command: LINE
Specify first point: 0,0
Specify next point or [Undo]: 20,0
Specify next point or [Undo]:
Command:";

    let transcript = parse_command_log(
        log,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter: FilterConfig::default_navigation_and_system(),
        },
    )
    .into_dto();
    let process = reconstruct_process(&transcript, None, &ReconstructOptions::default());
    let mut lesson = build_lesson(&process, &LessonBuildOptions::default());

    let md = render_markdown(&lesson, &MarkdownOptions::default());
    assert!(md.contains("`[Observed]`"));
    let circle_pos = md.find("`CIRCLE`").expect("CIRCLE present");
    let line_pos = md.find("`LINE`").expect("LINE present");
    assert!(circle_pos < line_pos);

    lesson.reorder_steps(&["step-002", "step-001"]);
    let md_reordered = render_markdown(&lesson, &MarkdownOptions::default());
    let circle_pos2 = md_reordered.find("`CIRCLE`").expect("CIRCLE present");
    let line_pos2 = md_reordered.find("`LINE`").expect("LINE present");
    assert!(line_pos2 < circle_pos2);
}

#[test]
fn standalone_html_and_svg_render_real_autocad_2027_s01_and_escape_html() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture_dir = manifest_dir.join("../../tests/fixtures/sessions/s01_autocad2027_2d_plate");
    let log = ingest_log_file(fixture_dir.join("session.log"), &IngestOptions::default())
        .expect("ingest s01 log");
    let dxf = ingest_dxf_file(fixture_dir.join("drawing.dxf"), &IngestOptions::default())
        .expect("ingest s01 dxf");
    let transcript = parse_ingested_log(
        &log,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter: FilterConfig::default_navigation_and_system(),
        },
    );
    let scene = CivKitDxfAnalyzer::default()
        .analyze(&dxf)
        .expect("analyze s01 dxf");
    let process = reconstruct_process(
        transcript.as_dto(),
        Some(&scene),
        &ReconstructOptions::default(),
    );
    let mut lesson = build_lesson(
        &process,
        &LessonBuildOptions {
            title: Some("Plate <script>alert(1)</script> Lesson".to_owned()),
            subtitle: Some("Units: mm & verified".to_owned()),
        },
    );
    assert!(lesson.set_step_note(
        "step-001",
        Some("Check <img src=x onerror=alert(1)> bounds".to_owned())
    ));

    let svg = render_scene_svg(&scene, &SvgOptions::default()).expect("render s01 svg");
    assert!(svg.contains("<svg "));
    assert!(svg.contains("millimeters"));
    assert!(svg.contains("cad-circle"));
    assert!(svg.contains("cad-line"));
    assert!(svg.contains("cad-arc"));
    assert!(svg.contains("cad-dimension"));
    assert!(svg.contains("data-handle="));
    // Real s01 slot LWPOLYLINE and HATCH emit exact <path> geometry (including SVG arc command `A `),
    // not bounding-box <rect> fallbacks.
    assert!(svg.contains("<path class=\"cad-entity cad-lwpolyline\""));
    assert!(svg.contains("<path class=\"cad-entity cad-hatch\""));
    assert!(svg.contains(" A "));
    assert!(!svg.contains("<rect class=\"cad-entity cad-lwpolyline\""));

    // Safe PNG screenshot attachment renders in HTML; unsafe svg+xml data URL is blocked.
    let target_step = lesson
        .steps
        .iter_mut()
        .find(|s| s.visible)
        .expect("visible step");
    target_step
        .attachments
        .push(cadl_docgen::StepAttachmentDto {
            attachment_id: "att-1".to_owned(),
            file_name: "ok.png".to_owned(),
            mime_type: "image/png".to_owned(),
            caption: Some("Reference view".to_owned()),
            data_url: "data:image/png;base64,iVBORw0KGgo=".to_owned(),
        });
    target_step
        .attachments
        .push(cadl_docgen::StepAttachmentDto {
            attachment_id: "att-bad".to_owned(),
            file_name: "evil.svg".to_owned(),
            mime_type: "image/svg+xml".to_owned(),
            caption: Some("Should be blocked".to_owned()),
            data_url: "data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=".to_owned(),
        });

    let html_a = render_html(&lesson, Some(&scene), &HtmlOptions::default());
    let html_b = render_html(&lesson, Some(&scene), &HtmlOptions::default());
    assert_eq!(html_a, html_b);
    assert!(html_a.contains("<!DOCTYPE html>"));
    assert!(html_a.contains("<svg "));
    assert!(html_a.contains("@media print"));
    assert!(!html_a.contains("<script>alert(1)</script>"));
    assert!(!html_a.contains("<img src=x"));
    assert!(html_a.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(html_a.contains("data:image/png;base64,iVBORw0KGgo="));
    assert!(!html_a.contains("data:image/svg+xml"));
    assert!(html_a.contains("Verified DXF Geometry:"));
}

#[test]
fn svg_html_and_markdown_sanitize_xss_blocked_prose_and_table_delimiters() {
    let scene = GeometrySceneDto {
        schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
        schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
        backend: "civkit".to_owned(),
        source: None,
        acadver: Some("AC1032".to_owned()),
        dimlfac: Some(1.0),
        units: UnitsStatusDto::Known {
            insunits_code: 4,
            unit_name: "millimeters".to_owned(),
        },
        layers: Vec::new(),
        entities: vec![EntitySummaryDto {
            handle: Some("A1\"><script>alert(1)</script>".to_owned()),
            entity_type: "LINE\" onclick=\"alert(1)".to_owned(),
            layer: "0<img src=x onerror=alert(1)>".to_owned(),
            origin: ValueOrigin::DxfStored,
            bbox_2d: Some(BBox2Dto {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 10.0,
                max_y: 10.0,
            }),
            center: None,
            start: Some(Point2Dto { x: 0.0, y: 0.0 }),
            end: Some(Point2Dto { x: 10.0, y: 10.0 }),
            radius: None,
            length: Some(14.14),
            area: None,
            text_value: None,
            block_name: None,
            closed: None,
            vertices: None,
            hatch_pattern: None,
            hatch_scale: None,
            hatch_angle_deg: None,
            hatch_solid: None,
            hatch_paths: None,
            dimension_type: None,
            color_aci: None,
            true_color: None,
            linetype: None,
            lineweight: None,
            extrusion: None,
            detail: None,
        }],
        blocks: Vec::new(),
        unsupported_entities: std::collections::BTreeMap::new(),
        diagnostics: Vec::new(),
    };

    let svg = render_scene_svg(&scene, &SvgOptions::default()).expect("render svg");
    assert!(svg.contains("class=\"cad-entity cad-lineonclickalert1\""));
    assert!(!svg.contains("onclick=\"alert(1)\""));
    assert!(!svg.contains("<script>"));
    assert!(!svg.contains("<img src=x"));

    let log = "\
Command: LINE
Specify first point: 0,0
Specify next point or [Undo]: 10,0
Specify next point or [Undo]:
Command: CIRCLE
Specify center point for circle: 0,0
Specify radius of circle or [Diameter]: *Cancel*
Command:";
    let transcript = parse_command_log(
        log,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter: FilterConfig::default_navigation_and_system(),
        },
    )
    .into_dto();
    let process = reconstruct_process(&transcript, None, &ReconstructOptions::default());
    let mut lesson = build_lesson(
        &process,
        &LessonBuildOptions {
            title: Some("Title <script>x</script>".to_owned()),
            subtitle: Some("Sub <b>bold</b>".to_owned()),
        },
    );
    lesson.verification.tested_versions = vec!["2027|evil\r\nline".to_owned()];
    lesson.sections[0].title = "Section <svg onload=1>".to_owned();
    if let Some(src) = lesson.source_log.as_mut() {
        src.file_name = "a|b`c\n<script>.log".to_owned();
    }
    lesson.steps[0].instructor_note = Some("Note <iframe src=x>".to_owned());
    lesson.steps[0].geometry_refs = vec!["LINE <script>g</script>".to_owned()];
    lesson.steps[0].caveats = vec!["Caveat <img>".to_owned()];
    lesson.steps[0].parameters[0].value = "0,0`<b>x</b>".to_owned();
    lesson.steps[0]
        .attachments
        .push(cadl_docgen::StepAttachmentDto {
            attachment_id: "att-1".to_owned(),
            file_name: "shot`1.png".to_owned(),
            mime_type: "image/png".to_owned(),
            caption: Some("Cap <script>c</script>".to_owned()),
            data_url: "data:image/png;base64,iVBORw0KGgo=".to_owned(),
        });
    lesson.steps[0].explanation = Some(StepExplanationDto {
        schema: EXPLAINER_SCHEMA_ID.to_owned(),
        schema_version: EXPLAINER_SCHEMA_VERSION.to_owned(),
        prose: "SECRET_BLOCKED_HALLUCINATION_999".to_owned(),
        citations: Vec::new(),
        status: ExplanationStatus::BlockedByVerifier,
        verifier_findings: Vec::new(),
        provider_label: "mock".to_owned(),
    });
    lesson.steps[1].step_id = "step|002\n`x`".to_owned();
    lesson.steps[1].command = "CIR|CLE\r\n`y`".to_owned();
    lesson.steps[1].explanation = Some(StepExplanationDto {
        schema: EXPLAINER_SCHEMA_ID.to_owned(),
        schema_version: EXPLAINER_SCHEMA_VERSION.to_owned(),
        prose: "SECRET_REJECTED_PROSE_888".to_owned(),
        citations: Vec::new(),
        status: ExplanationStatus::Rejected,
        verifier_findings: Vec::new(),
        provider_label: "mock".to_owned(),
    });

    let html = render_html(&lesson, Some(&scene), &HtmlOptions::default());
    assert!(!html.contains("SECRET_BLOCKED_HALLUCINATION_999"));
    assert!(html.contains("Explanation suppressed (blocked by verifier)."));
    assert!(!html.contains("<script>c</script>"));
    assert!(html.contains("&lt;script&gt;c&lt;/script&gt;"));

    let md = render_markdown(&lesson, &MarkdownOptions::default());
    assert!(!md.contains("SECRET_BLOCKED_HALLUCINATION_999"));
    assert!(md.contains("Explanation suppressed (blocked by verifier)."));
    assert!(!md.contains("<script>"));
    assert!(!md.contains("<svg onload=1>"));
    assert!(!md.contains("<iframe src=x>"));
    assert!(!md.contains("<b>"));
    assert!(!md.contains("<img>"));
    assert!(md.contains("&lt;script&gt;x&lt;/script&gt;"));
    assert!(md.contains("&lt;svg onload=1&gt;"));
    assert!(md.contains("2027\\|evil line"));
    assert!(md.contains("step\\|002"));
    assert!(md.contains("CIR\\|CLE"));
    assert!(md.contains("``0,0`&lt;b&gt;x&lt;/b&gt;``"));

    // Rejected prose is also suppressed in both renderers when visible.
    lesson.steps[0].explanation = Some(StepExplanationDto {
        schema: EXPLAINER_SCHEMA_ID.to_owned(),
        schema_version: EXPLAINER_SCHEMA_VERSION.to_owned(),
        prose: "SECRET_REJECTED_PROSE_888".to_owned(),
        citations: Vec::new(),
        status: ExplanationStatus::Rejected,
        verifier_findings: Vec::new(),
        provider_label: "mock".to_owned(),
    });
    let html_rej = render_html(&lesson, None, &HtmlOptions::default());
    let md_rej = render_markdown(&lesson, &MarkdownOptions::default());
    assert!(!html_rej.contains("SECRET_REJECTED_PROSE_888"));
    assert!(html_rej.contains("Explanation suppressed (rejected by instructor)."));
    assert!(!md_rej.contains("SECRET_REJECTED_PROSE_888"));
    assert!(md_rej.contains("Explanation suppressed (rejected by instructor)."));
}
