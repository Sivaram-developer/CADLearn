//! Offline integration tests for `cadl-log-parser` (Phase 1B+).
//!
//! Combines clearly labelled synthetic unit fixtures with real privacy-scrubbed AutoCAD 2027
//! (`R26.0`) captures (`s01`–`s05`). AutoCAD 2024–2026 compatibility remains pending real captures.

use std::path::PathBuf;

use cadl_ingest::{IngestOptions, ingest_log_file};
use cadl_log_parser::{
    CommandCategory, CommandOutcome, CommandRegistry, CoordinateInput, EvidenceStatus,
    FilterConfig, PARSER_SCHEMA_ID, PARSER_SCHEMA_VERSION, ParsedInput, ParsedLogDto,
    ParserOptions, RecordKind, parse_command_log, parse_ingested_log,
};

fn synthetic_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/synthetic_logs")
        .join(name)
}

#[test]
fn parses_recognised_commands_aliases_multiline_coords_and_preserves_lossless_text() {
    let path = synthetic_path("s01_basic_drafting_synthetic.log");
    let ingested = ingest_log_file(&path, &IngestOptions::default()).expect("ingest synthetic log");
    let opts = ParserOptions {
        registry: CommandRegistry::with_defaults(),
        filter: FilterConfig::default_navigation_and_system(),
    };

    let parsed = parse_ingested_log(&ingested, &opts);
    // Exact line-by-line lossless round-trip.
    assert_eq!(parsed.reconstruct_raw_text(), ingested.decoded_text());

    let dto = parsed.as_dto();
    assert_eq!(dto.schema, PARSER_SCHEMA_ID);
    assert_eq!(dto.schema_version, PARSER_SCHEMA_VERSION);
    assert!(dto.autocad_2027_verified);
    assert!(!dto.format_assumptions.is_empty());

    // Source provenance preserved from cadl-ingest.
    let src = dto.source.as_ref().expect("source metadata present");
    assert_eq!(src.sha256, ingested.metadata().sha256);
    assert_eq!(src.file_name, "s01_basic_drafting_synthetic.log");

    // Verify JSON contract round-trips cleanly.
    let json = parsed.to_json_pretty().expect("serialize parsed log");
    let rt: ParsedLogDto = serde_json::from_str(&json).expect("deserialize parsed log");
    assert_eq!(rt.schema, PARSER_SCHEMA_ID);
    assert_eq!(rt.records.len(), dto.records.len());
    assert_eq!(rt.command_blocks.len(), dto.command_blocks.len());

    // Block 0: `_L` -> `LINE` (prefix stripped + alias applied, raw token preserved!).
    let b0 = &dto.command_blocks[0];
    assert_eq!(b0.raw_command.as_deref(), Some("_L"));
    assert_eq!(b0.normalized_command.as_deref(), Some("LINE"));
    assert!(b0.alias_applied);
    assert!(b0.command_known);
    assert_eq!(b0.command_category, CommandCategory::Draw);
    assert_eq!(b0.evidence, EvidenceStatus::Inferred);
    assert_eq!(b0.line_start, 3);
    assert_eq!(b0.line_end, 8);
    assert!(!b0.filtered);
    assert_eq!(b0.outcome, CommandOutcome::CompletedOrEnded);
    assert!(matches!(
        &b0.inputs[0].input,
        ParsedInput::Coordinate {
            raw,
            value: CoordinateInput::AbsoluteCartesian { x, y, z: None },
        } if raw == "0,0" && (*x - 0.0).abs() < 1e-12 && (*y - 0.0).abs() < 1e-12
    ));
    assert!(matches!(
        &b0.inputs[1].input,
        ParsedInput::Coordinate {
            value: CoordinateInput::RelativeCartesian { dx, dy, dz: None },
            ..
        } if (*dx - 100.0).abs() < 1e-12 && (*dy - 0.0).abs() < 1e-12
    ));
    assert!(matches!(
        &b0.inputs[2].input,
        ParsedInput::Coordinate {
            value: CoordinateInput::RelativePolar { distance, angle_deg },
            ..
        } if (*distance - 50.0).abs() < 1e-12 && (*angle_deg - 90.0).abs() < 1e-12
    ));
    assert!(matches!(
        &b0.inputs[3].input,
        ParsedInput::OptionKeyword { raw, matched_option }
            if raw == "C" && matched_option == "Close"
    ));

    // Block 1: `O` -> `OFFSET` with numeric distance `10` on next line.
    let b1 = &dto.command_blocks[1];
    assert_eq!(b1.raw_command.as_deref(), Some("O"));
    assert_eq!(b1.normalized_command.as_deref(), Some("OFFSET"));
    assert!(matches!(
        &b1.inputs[0].input,
        ParsedInput::Number { raw, value } if raw == "10" && (*value - 10.0).abs() < 1e-12
    ));
    assert!(!b1.inputs[0].inline);
    assert_eq!(b1.inputs[0].line_number, 12);

    // Block 2: `Z` -> `ZOOM`, marked filtered non-destructively (still present!).
    let b2 = &dto.command_blocks[2];
    assert_eq!(b2.normalized_command.as_deref(), Some("ZOOM"));
    assert!(b2.filtered);
    assert_eq!(b2.filter_reason.as_deref(), Some("configured_filter_rule"));

    // Block 3: empty `Command:` followed by circle prompts -> inferred repeat of ZOOM (honestly labelled Inferred!).
    let b3 = &dto.command_blocks[3];
    assert!(b3.is_repeat);
    assert_eq!(b3.raw_command, None);
    assert_eq!(b3.normalized_command.as_deref(), Some("ZOOM"));
    assert_eq!(b3.evidence, EvidenceStatus::Inferred);
    assert!(
        dto.diagnostics
            .iter()
            .any(|d| d.code == "INFERRED_COMMAND_REPEAT")
    );
    // Notice `12.5` numeric precision & raw text preserved even inside the repeat block.
    assert!(b3.inputs.iter().any(|i| matches!(
        &i.input,
        ParsedInput::Number { raw, value } if raw == "12.5" && (*value - 12.5).abs() < 1e-12
    )));

    // Block 4: `LOGFILEOFF` at EOF ends cleanly as a session closer and is marked filtered.
    let b4 = &dto.command_blocks[4];
    assert_eq!(b4.normalized_command.as_deref(), Some("LOGFILEOFF"));
    assert_eq!(b4.outcome, CommandOutcome::CompletedOrEnded);
    assert!(b4.filtered);

    // Line numbers strictly ascend 1..=len.
    for (idx, rec) in dto.records.iter().enumerate() {
        assert_eq!(rec.record_index, idx);
        assert_eq!(rec.line_start, idx + 1);
        assert_eq!(rec.line_end, idx + 1);
    }
    // Blank line 9 is preserved verbatim.
    assert_eq!(dto.records[8].kind, RecordKind::Blank);
}

#[test]
fn handles_ambiguous_unknown_cancelled_error_and_truncated_sequences() {
    let path = synthetic_path("s02_ambiguous_truncated_synthetic.log");
    let ingested = ingest_log_file(&path, &IngestOptions::default()).expect("ingest s02");
    let parsed = parse_ingested_log(&ingested, &ParserOptions::default());
    let dto = parsed.as_dto();

    assert_eq!(parsed.reconstruct_raw_text(), ingested.decoded_text());

    // Block 0: unknown command preserved verbatim with Uncertain evidence.
    let b0 = &dto.command_blocks[0];
    assert_eq!(b0.raw_command.as_deref(), Some("MYCUSTOMCMD"));
    assert_eq!(b0.normalized_command.as_deref(), Some("MYCUSTOMCMD"));
    assert!(!b0.command_known);
    assert_eq!(b0.command_category, CommandCategory::Unknown);
    assert_eq!(b0.evidence, EvidenceStatus::Uncertain);

    // Line 2 bare text is preserved as Ambiguous (never dropped or invented as a command).
    assert_eq!(dto.records[1].kind, RecordKind::Ambiguous);
    assert_eq!(dto.records[1].evidence, EvidenceStatus::Uncertain);
    assert!(
        dto.diagnostics
            .iter()
            .any(|d| d.code == "AMBIGUOUS_LINE" && d.line_number == Some(2))
    );

    // Block 1: `CIRCLE` cancelled explicitly via `*Cancel*`.
    let b1 = &dto.command_blocks[1];
    assert_eq!(b1.normalized_command.as_deref(), Some("CIRCLE"));
    assert_eq!(b1.outcome, CommandOutcome::Cancelled);

    // Block 2: unknown command with `Unknown command` error echo.
    let b2 = &dto.command_blocks[2];
    assert!(!b2.command_known);
    assert_eq!(b2.outcome, CommandOutcome::ErrorReported);
    assert!(
        dto.diagnostics
            .iter()
            .any(|d| d.code == "COMMAND_ERROR_ECHO")
    );

    // Block 3: `PLINE` ends mid-prompt at EOF -> Truncated + Uncertain.
    let b3 = &dto.command_blocks[3];
    assert_eq!(b3.normalized_command.as_deref(), Some("PLINE"));
    assert_eq!(b3.outcome, CommandOutcome::Truncated);
    assert_eq!(b3.evidence, EvidenceStatus::Uncertain);
    assert!(
        dto.diagnostics
            .iter()
            .any(|d| d.code == "TRUNCATED_COMMAND")
    );
}

#[test]
fn handles_empty_log_orphan_prompt_and_idle_command_boundary() {
    let empty = parse_command_log("", &ParserOptions::default());
    assert!(empty.as_dto().records.is_empty());
    assert!(empty.as_dto().command_blocks.is_empty());
    assert!(
        empty
            .as_dto()
            .diagnostics
            .iter()
            .any(|d| d.code == "EMPTY_LOG_CONTENT")
    );

    let orphan = parse_command_log(
        "Specify first point:\n1,2,3\nCommand:\n",
        &ParserOptions::default(),
    );
    let dto = orphan.as_dto();
    assert_eq!(dto.records[0].kind, RecordKind::Prompt);
    assert_eq!(dto.records[0].evidence, EvidenceStatus::Uncertain);
    assert_eq!(dto.records[1].kind, RecordKind::Response);
    assert_eq!(dto.records[1].evidence, EvidenceStatus::Uncertain);
    assert!(matches!(
        &dto.records[1].parsed_input,
        Some(ParsedInput::Coordinate {
            value: CoordinateInput::AbsoluteCartesian { x, y, z: Some(z) },
            ..
        }) if (*x - 1.0).abs() < 1e-12 && (*y - 2.0).abs() < 1e-12 && (*z - 3.0).abs() < 1e-12
    ));
    // Idle `Command:` at EOF does NOT fabricate a repeat command block.
    assert!(dto.command_blocks.is_empty());
    assert_eq!(dto.records[2].kind, RecordKind::Prompt);
    assert!(dto.diagnostics.iter().any(|d| d.code == "ORPHAN_PROMPT"));
}

#[test]
fn parses_polar_negative_and_rejects_non_finite_numeric_tokens() {
    let log = "\
Command: LINE\r\n\
Specify first point: 10<-45\r\n\
Specify next point: NaN\r\n\
Specify next point: inf\r\n\
Specify next point: @10<30,5\r\n\
Specify next point: -12.750\r\n\
Command:\r\n";
    let parsed = parse_command_log(log, &ParserOptions::default());
    assert_eq!(parsed.reconstruct_raw_text(), log);
    let inputs = &parsed.as_dto().command_blocks[0].inputs;
    assert_eq!(inputs.len(), 5);
    assert!(matches!(
        &inputs[0].input,
        ParsedInput::Coordinate {
            value: CoordinateInput::AbsolutePolar { distance, angle_deg },
            ..
        } if (*distance - 10.0).abs() < 1e-12 && (*angle_deg - (-45.0)).abs() < 1e-12
    ));
    // Non-finite tokens and cylindrical coords stay FreeText verbatim, never fabricated numbers.
    assert!(matches!(&inputs[1].input, ParsedInput::FreeText { raw } if raw == "NaN"));
    assert!(matches!(&inputs[2].input, ParsedInput::FreeText { raw } if raw == "inf"));
    assert!(matches!(&inputs[3].input, ParsedInput::FreeText { raw } if raw == "@10<30,5"));
    assert!(matches!(
        &inputs[4].input,
        ParsedInput::Number { raw, value } if raw == "-12.750" && (*value - (-12.75)).abs() < 1e-12
    ));
}

#[test]
fn supports_extensible_registry_and_filter_include_override() {
    let mut registry = CommandRegistry::with_defaults();
    registry.register_with_aliases("CUSTOMWALL", CommandCategory::Draw, &["CW"]);
    let mut filter = FilterConfig::default_navigation_and_system();
    filter.include_commands.insert("ZOOM".to_owned());

    let parsed = parse_command_log(
        "Command: cw\nCommand: ZOOM\nCommand: PAN\n",
        &ParserOptions { registry, filter },
    );
    let blocks = &parsed.as_dto().command_blocks;
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].raw_command.as_deref(), Some("cw"));
    assert_eq!(blocks[0].normalized_command.as_deref(), Some("CUSTOMWALL"));
    assert!(blocks[0].command_known);
    assert!(blocks[0].alias_applied);
    assert!(!blocks[1].filtered); // explicitly overridden via include_commands
    assert!(blocks[2].filtered); // still excluded by default filter, still retained
}

#[test]
fn guards_windows_paths_from_being_misclassified_as_prompts() {
    let parsed = parse_command_log("C:\\Drawings\\sample.dwg\n", &ParserOptions::default());
    let rec = &parsed.as_dto().records[0];
    assert_eq!(rec.kind, RecordKind::Ambiguous);
    assert!(rec.prompt_text.is_none());
}

#[test]
fn verifies_real_autocad_2027_s01_session_fixture() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/sessions/s01_autocad2027_2d_plate/session.log");
    let ingested =
        ingest_log_file(&path, &IngestOptions::default()).expect("ingest real AutoCAD 2027 log");
    let opts = ParserOptions {
        registry: CommandRegistry::with_defaults(),
        filter: FilterConfig::default_navigation_and_system(),
    };
    let parsed = parse_ingested_log(&ingested, &opts);

    // Lossless raw text round-trip (including trailing CR on LOGFILEOFF).
    assert_eq!(parsed.reconstruct_raw_text(), ingested.decoded_text());

    let dto = parsed.as_dto();
    assert!(dto.autocad_2027_verified);
    assert!(
        !dto.diagnostics.iter().any(|d| d.code == "UNKNOWN_COMMAND"),
        "all commands in real AutoCAD 2027 s01 session should resolve cleanly: {:?}",
        dto.diagnostics
    );
    assert!(
        !dto.diagnostics.iter().any(|d| d.code == "AMBIGUOUS_LINE"),
        "wrapped prompts and status lines in real s01 session should classify cleanly: {:?}",
        dto.diagnostics
    );

    // Transparent `'_script` resolved & filtered non-destructively.
    assert!(
        dto.command_blocks
            .iter()
            .any(|b| b.raw_command.as_deref() == Some("'_script")
                && b.normalized_command.as_deref() == Some("SCRIPT")
                && b.filtered)
    );

    // Real AutoCAD 2027 empty-Enter repeat (`Command: \r\nFILLET`) captured as Observed repeat & Cancelled.
    let repeat_fillet = dto
        .command_blocks
        .iter()
        .find(|b| b.is_repeat && b.normalized_command.as_deref() == Some("FILLET"))
        .expect("observed FILLET repeat block present");
    assert_eq!(repeat_fillet.evidence, EvidenceStatus::Observed);
    assert_eq!(repeat_fillet.outcome, CommandOutcome::Cancelled);

    // Colon-less `-UNITS` clockwise prompt parsed `N` -> `No`.
    let units_block = dto
        .command_blocks
        .iter()
        .find(|b| b.normalized_command.as_deref() == Some("UNITS"))
        .expect("UNITS block present");
    assert!(units_block.inputs.iter().any(|i| matches!(
        &i.input,
        ParsedInput::OptionKeyword { raw, matched_option }
            if raw == "N" && matched_option == "No"
    )));
}
