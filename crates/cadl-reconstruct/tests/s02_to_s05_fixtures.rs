//! Integration tests over genuine AutoCAD 2027 paired captures `s02`–`s05`.
//!
//! Verifies end-to-end ingestion, parsing, CivKit DXF analysis (including AutoCAD 2018+ `MTEXT`
//! trailing `101 Embedded Object`), correlation accuracy, honest gap reporting, and determinism.

use cadl_analysis::{CivKitDxfAnalyzer, DxfAnalyzer};
use cadl_ingest::{IngestOptions, ingest_dxf_bytes};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_command_log};
use cadl_reconstruct::{
    EpistemicTag, MatchConfidence, ReconstructOptions, StepLifecycle, StepMatchStatus,
    TypedOperation, reconstruct_process,
};

fn run_pair(
    name: &str,
    log_text: &str,
    dxf_bytes: &[u8],
) -> (
    cadl_reconstruct::ReconstructedProcessDto,
    cadl_analysis::GeometrySceneDto,
) {
    let label = format!("{name}.dxf");
    let ingested = ingest_dxf_bytes(&label, dxf_bytes.to_vec(), &IngestOptions::default())
        .expect("ingest DXF bytes");
    let scene = CivKitDxfAnalyzer::default()
        .analyze(&ingested)
        .expect("analyze DXF with CivKit");
    let transcript = parse_command_log(
        log_text,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter: FilterConfig::default_navigation_and_system(),
        },
    )
    .into_dto();
    let process = reconstruct_process(&transcript, Some(&scene), &ReconstructOptions::default());
    let repeat = reconstruct_process(&transcript, Some(&scene), &ReconstructOptions::default());
    assert_eq!(
        serde_json::to_string_pretty(&process).expect("serialize A"),
        serde_json::to_string_pretty(&repeat).expect("serialize B"),
        "{name}: reconstruction must be byte-identical across runs"
    );
    (process, scene)
}

#[test]
fn s02_modify_undo_recovery_reports_honest_modification_and_undo_gaps() {
    let log = include_str!("../../../tests/fixtures/sessions/s02_modify_undo_recovery/session.log");
    let dxf =
        include_bytes!("../../../tests/fixtures/sessions/s02_modify_undo_recovery/drawing.dxf");
    let (process, scene) = run_pair("s02", log, dxf);
    assert!(process.autocad_verified);
    assert!(!process.verification.tested_versions.is_empty());
    assert!(!process.verification.untested_target_versions.is_empty());
    assert!(
        process
            .steps
            .iter()
            .filter(|s| s.lifecycle == StepLifecycle::Active
                && matches!(
                    s.operation,
                    TypedOperation::Offset { .. }
                        | TypedOperation::Trim { .. }
                        | TypedOperation::Extend { .. }
                        | TypedOperation::Fillet { .. }
                        | TypedOperation::Chamfer { .. }
                        | TypedOperation::Copy { .. }
                        | TypedOperation::Move { .. }
                        | TypedOperation::Mirror { .. }
                        | TypedOperation::Rotate { .. }
                        | TypedOperation::Erase { .. }
                ))
            .all(|s| s.match_status == StepMatchStatus::Unverified)
    );
    assert!(!scene.entities.is_empty());
    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "OOPS_STATE_UNCERTAIN")
    );
    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "REDO_STATE_UNCERTAIN")
    );
    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "LOG_STEP_WITHOUT_DXF_MATCH")
    );
    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "DXF_ENTITY_WITHOUT_LOG_MATCH")
    );
    assert!(
        process
            .steps
            .iter()
            .any(|s| s.lifecycle == StepLifecycle::SupersededByUndo)
    );
}

#[test]
fn s03_layers_hatch_dims_matches_all_ten_entities_including_associative_hatches() {
    let log = include_str!("../../../tests/fixtures/sessions/s03_layers_hatch_dims/session.log");
    let dxf = include_bytes!("../../../tests/fixtures/sessions/s03_layers_hatch_dims/drawing.dxf");
    let (process, scene) = run_pair("s03", log, dxf);

    assert_eq!(scene.entities.len(), 10);
    assert!(
        scene.layers.iter().any(|l| l.name == "OUTLINE")
            && scene.layers.iter().any(|l| l.name == "HATCHING")
            && scene.layers.iter().any(|l| l.name == "DIMS")
    );

    // Both associative hatches match via DXF group 330 source_handles (EstablishedGeometry).
    let hatch_steps: Vec<_> = process
        .steps
        .iter()
        .filter(|s| matches!(s.operation, TypedOperation::Hatch { .. }))
        .collect();
    assert_eq!(hatch_steps.len(), 2);
    for hs in hatch_steps {
        assert_eq!(hs.geometry_matches.len(), 1);
        assert_eq!(hs.match_status, StepMatchStatus::Confirmed);
        assert_eq!(
            hs.geometry_matches[0].match_confidence,
            MatchConfidence::High
        );
        assert_eq!(
            hs.geometry_matches[0].confidence,
            EpistemicTag::EstablishedGeometry
        );
    }

    // All 10 model-space entities (2 LWPOLYLINE, 2 HATCH, 3 DIMENSION, CIRCLE, TEXT, MTEXT) match.
    assert!(
        !process
            .gaps
            .iter()
            .any(|g| g.code == "DXF_ENTITY_WITHOUT_LOG_MATCH"),
        "unexpected unmatched DXF entities in s03: {:?}",
        process.gaps
    );

    // Mutation check: altering logged DIMALIGNED endpoint prevents exact match.
    let mutated_log = log.replace("160,50", "160,55");
    let (mutated_process, _) = run_pair("s03_mutated", &mutated_log, dxf);
    assert!(
        mutated_process
            .gaps
            .iter()
            .any(|g| g.code == "DXF_ENTITY_WITHOUT_LOG_MATCH"),
        "mutated coordinate must fail exact correlation"
    );
}

#[test]
fn s04_blocks_and_gui_gaps_matches_inserts_and_flags_mouse_only_circle() {
    let log = include_str!("../../../tests/fixtures/sessions/s04_blocks_and_gui_gaps/session.log");
    let dxf =
        include_bytes!("../../../tests/fixtures/sessions/s04_blocks_and_gui_gaps/drawing.dxf");
    let (process, scene) = run_pair("s04", log, dxf);

    assert!(scene.blocks.iter().any(|b| b.name == "BOLT"));

    let inserts: Vec<_> = process
        .steps
        .iter()
        .filter(|s| matches!(s.operation, TypedOperation::Insert { .. }))
        .collect();
    assert_eq!(inserts.len(), 2);
    for ins in inserts {
        assert_eq!(ins.geometry_matches.len(), 1);
        assert_eq!(ins.geometry_matches[0].entity_type, "INSERT");
    }

    // The single unmatched final DXF entity must be the mouse-only GUI CIRCLE.
    let unmatched: Vec<_> = process
        .gaps
        .iter()
        .filter(|g| g.code == "DXF_ENTITY_WITHOUT_LOG_MATCH")
        .collect();
    assert_eq!(
        unmatched.len(),
        1,
        "expected only GUI circle unmatched: {unmatched:?}"
    );
    assert!(unmatched[0].message.contains("CIRCLE"));
}

#[test]
fn s05_edge_cases_multiline_flags_unknown_command_and_preexisting_rect() {
    let log = include_str!("../../../tests/fixtures/sessions/s05_edge_cases_multiline/session.log");
    let dxf =
        include_bytes!("../../../tests/fixtures/sessions/s05_edge_cases_multiline/drawing.dxf");
    let (process, scene) = run_pair("s05", log, dxf);

    // MTEXT with trailing AutoCAD 101 Embedded Object parsed cleanly.
    assert!(scene.entities.iter().any(|e| e.entity_type == "MTEXT"));

    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "COMMAND_ERROR_REPORTED" && g.message.contains("NOTACOMMAND"))
    );

    // Pre-existing RECTANG created before LOGFILEON must be flagged as unmatched LWPOLYLINE.
    let unmatched: Vec<_> = process
        .gaps
        .iter()
        .filter(|g| g.code == "DXF_ENTITY_WITHOUT_LOG_MATCH")
        .collect();
    assert!(
        unmatched.iter().any(|g| g.message.contains("LWPOLYLINE")),
        "expected pre-existing LWPOLYLINE flagged: {unmatched:?}"
    );
}
