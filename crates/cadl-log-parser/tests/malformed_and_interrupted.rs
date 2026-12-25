//! Synthetic stress tests for malformed, truncated, interrupted, and encoding-quirk logs.
//!
//! These are intentionally synthetic edge-case tests and never replace real AutoCAD captures.

use cadl_log_parser::{
    AutoCadLogParser, CommandLogParser, CommandOutcome, CommandRegistry, FilterConfig,
    ParserOptions, parse_command_log,
};

fn default_opts() -> ParserOptions {
    ParserOptions {
        registry: CommandRegistry::with_defaults(),
        filter: FilterConfig::default_navigation_and_system(),
    }
}

#[test]
fn handles_truncated_eof_mid_prompt_without_panicking() {
    let raw = "Command: LINE\r\nSpecify first point: 0,0\r\nSpecify next point or [Undo]: ";
    let dto = parse_command_log(raw, &default_opts()).into_dto();
    assert_eq!(dto.cad_family, "autocad");
    assert_eq!(dto.command_blocks.len(), 1);
    assert!(matches!(
        dto.command_blocks[0].outcome,
        CommandOutcome::Truncated | CommandOutcome::Uncertain
    ));
    assert!(!dto.diagnostics.is_empty());
}

#[test]
fn preserves_mixed_line_endings_and_empty_lines_losslessly() {
    let raw = "Command: CIRCLE\nSpecify center point: 10,20\r\nSpecify radius: 5\r\n\rCommand: ZOOM\nSpecify corner: E";
    let parsed = parse_command_log(raw, &default_opts());
    assert_eq!(parsed.reconstruct_raw_text(), raw);
}

#[test]
fn handles_malformed_coordinates_and_unknown_commands_conservatively() {
    let raw = "Command: BOGUSCMD\r\nEnter value: 12,abc,??\r\nCommand: LINE\r\nSpecify first point: not_a_point\r\nSpecify next point: *Cancel*\r\n";
    let dto = parse_command_log(raw, &default_opts()).into_dto();
    assert!(dto.command_blocks.iter().any(|b| !b.command_known));
    assert!(
        dto.command_blocks
            .iter()
            .any(|b| b.outcome == CommandOutcome::Cancelled)
    );
    assert!(dto.verification.is_verified());
}

#[test]
fn autocad_log_parser_adapter_matches_direct_entry_point() {
    let raw =
        "Command: LINE\r\nSpecify first point: 0,0\r\nSpecify next point: 10,0\r\nCommand:\r\n";
    let ingested = cadl_ingest::ingest_log_bytes(
        "synthetic_adapter.log",
        raw.as_bytes().to_vec(),
        &cadl_ingest::IngestOptions::default(),
    )
    .expect("ingest synthetic log");
    let adapter = AutoCadLogParser;
    assert_eq!(adapter.cad_family(), "autocad");
    let via_trait = adapter.parse(&ingested, &default_opts());
    let via_fn = cadl_log_parser::parse_ingested_log(&ingested, &default_opts()).into_dto();
    assert_eq!(via_trait, via_fn);
}
