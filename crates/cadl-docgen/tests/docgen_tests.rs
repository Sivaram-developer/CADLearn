//! Integration tests for `cadl-docgen` editable Lesson IR and deterministic Markdown export.

use cadl_docgen::{
    LESSON_SCHEMA_ID, LESSON_SCHEMA_VERSION, LessonBuildOptions, LessonDto, MarkdownOptions,
    build_lesson, render_markdown,
};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_command_log};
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
