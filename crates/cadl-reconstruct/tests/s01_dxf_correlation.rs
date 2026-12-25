//! End-to-end integration test parsing the real AutoCAD 2027 `s01` fixture DXF through
//! [`CivKitDxfAnalyzer`] and passing the resulting [`GeometrySceneDto`] into
//! [`reconstruct_process`] with the paired `session.log`.
//!
//! Licensed under the Apache License, Version 2.0.

use cadl_analysis::{CivKitDxfAnalyzer, DxfAnalyzer, GeometrySceneDto};
use cadl_ingest::{IngestOptions, ingest_dxf_bytes};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_command_log};
use cadl_reconstruct::{
    GeometryCorrelationStatus, MatchConfidence, ReconstructOptions, StepLifecycle, StepMatchStatus,
    TypedOperation, reconstruct_process,
};

#[test]
fn correlates_real_autocad_2027_s01_dxf_with_session_log() {
    let dxf_bytes =
        include_bytes!("../../../tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    let log_text =
        include_str!("../../../tests/fixtures/sessions/s01_autocad2027_2d_plate/session.log");

    let ingested = ingest_dxf_bytes(
        "s01_autocad2027_2d_plate/drawing.dxf",
        dxf_bytes.to_vec(),
        &IngestOptions::default(),
    )
    .expect("ingest real s01 drawing.dxf");
    let scene = CivKitDxfAnalyzer::default()
        .analyze(&ingested)
        .expect("analyze real s01 drawing.dxf with CivKit");

    // Ensure the JSON contract boundary round-trips cleanly before reconstruction.
    let scene_json = scene.to_json_pretty().expect("serialize scene JSON");
    let decoded_scene = GeometrySceneDto::from_json_str(&scene_json).expect("reload scene JSON");

    let transcript = parse_command_log(
        log_text,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter: FilterConfig::default_navigation_and_system(),
        },
    )
    .into_dto();

    let process = reconstruct_process(
        &transcript,
        Some(&decoded_scene),
        &ReconstructOptions::default(),
    );
    assert_eq!(
        process.geometry_correlation_status,
        GeometryCorrelationStatus::Correlated
    );
    assert!(!process.gaps.iter().any(|g| g.code == "DXF_NOT_PROVIDED"));

    // Active LINE square (100,20 -> @40,0 -> @40<90 -> 100,60, C) matches all 4 DXF LINE entities.
    let line_step = process
        .steps
        .iter()
        .find(|s| {
            s.lifecycle == StepLifecycle::Active
                && matches!(s.operation, TypedOperation::Line { .. })
        })
        .expect("active LINE step present");
    assert_eq!(line_step.geometry_matches.len(), 4);
    assert_eq!(line_step.match_status, StepMatchStatus::Confirmed);
    assert!(
        line_step
            .geometry_matches
            .iter()
            .all(|m| m.entity_type == "LINE"
                && m.entity_handle.is_some()
                && m.match_confidence == MatchConfidence::High
                && !m.criteria.is_empty())
    );

    // Active CIRCLE steps at (40,80) r=8 and (70,80) d=12 each match their real DXF CIRCLE entity.
    let circle_matches: Vec<_> = process
        .steps
        .iter()
        .filter(|s| {
            s.lifecycle == StepLifecycle::Active
                && matches!(s.operation, TypedOperation::Circle { .. })
        })
        .collect();
    assert_eq!(circle_matches.len(), 2);
    for step in circle_matches {
        assert_eq!(step.geometry_matches.len(), 1);
        assert_eq!(step.geometry_matches[0].entity_type, "CIRCLE");
        assert!(step.geometry_matches[0].entity_handle.is_some());
    }

    // Both closed PLINEs (outer 160x100 rect and arc-mode slot) match their DXF LWPOLYLINEs.
    let pline_matches: Vec<_> = process
        .steps
        .iter()
        .filter(|s| {
            s.lifecycle == StepLifecycle::Active
                && matches!(s.operation, TypedOperation::Pline { .. })
        })
        .collect();
    assert_eq!(pline_matches.len(), 2);
    for step in pline_matches {
        assert_eq!(step.geometry_matches.len(), 1);
        assert_eq!(step.geometry_matches[0].entity_type, "LWPOLYLINE");
        assert!(step.geometry_matches[0].entity_handle.is_some());
    }

    // 3-point ARC, ANSI31 HATCH, and DIMLINEAR=160 each match their DXF entities.
    for (label, expected_type, pred) in [
        (
            "ARC",
            "ARC",
            (|op: &TypedOperation| matches!(op, TypedOperation::Arc { .. }))
                as fn(&TypedOperation) -> bool,
        ),
        (
            "HATCH",
            "HATCH",
            (|op: &TypedOperation| matches!(op, TypedOperation::Hatch { .. }))
                as fn(&TypedOperation) -> bool,
        ),
        (
            "DIMENSION",
            "DIMENSION",
            (|op: &TypedOperation| matches!(op, TypedOperation::Dimension { .. }))
                as fn(&TypedOperation) -> bool,
        ),
    ] {
        let step = process
            .steps
            .iter()
            .find(|s| s.lifecycle == StepLifecycle::Active && pred(&s.operation))
            .unwrap_or_else(|| panic!("active {label} step present"));
        assert_eq!(step.geometry_matches.len(), 1, "{label} match count");
        assert_eq!(step.geometry_matches[0].entity_type, expected_type);
        assert!(step.geometry_matches[0].entity_handle.is_some());
    }

    // All 11 model-space entities in s01 drawing.dxf are accounted for (zero unmatched DXF entities).
    assert!(
        !process
            .gaps
            .iter()
            .any(|g| g.code == "DXF_ENTITY_WITHOUT_LOG_MATCH"),
        "expected all 11 supported s01 DXF entities to correlate: {:?}",
        process.gaps
    );

    // Re-running reconstruction yields byte-identical JSON.
    let process_repeat =
        reconstruct_process(&transcript, Some(&scene), &ReconstructOptions::default());
    let json_a = serde_json::to_string_pretty(&process).expect("serialize process A");
    let json_b = serde_json::to_string_pretty(&process_repeat).expect("serialize process B");
    assert_eq!(json_a, json_b);
}
