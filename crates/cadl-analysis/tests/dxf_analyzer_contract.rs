//! Backend-agnostic contract conformance tests for [`DxfAnalyzer`] implementations.
//!
//! Any alternate DXF reader plugged into `cadl-analysis` can be validated by passing it to
//! `assert_dxf_analyzer_contract` alongside `CivKitDxfAnalyzer`.

use cadl_analysis::{
    CivKitDxfAnalyzer, DxfAnalyzer, GEOMETRY_SCENE_SCHEMA_ID, GeometrySceneDto, NullDxfAnalyzer,
    diff_dxf_scenes,
};
use cadl_ingest::{IngestOptions, ingest_dxf_bytes};

fn assert_dxf_analyzer_contract(analyzer: &dyn DxfAnalyzer) {
    assert!(!analyzer.backend_name().trim().is_empty());

    let dxf_bytes =
        include_bytes!("../../../tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    let ingested = ingest_dxf_bytes(
        "s01_autocad2027_2d_plate/drawing.dxf",
        dxf_bytes.to_vec(),
        &IngestOptions::default(),
    )
    .expect("ingest s01 drawing.dxf");

    let scene = analyzer.analyze(&ingested).expect("analyze valid DXF");
    assert_eq!(scene.schema, GEOMETRY_SCENE_SCHEMA_ID);
    assert!(scene.source.is_some());
    assert!(!scene.entities.is_empty());

    // Deterministic JSON round-trip with strictly finite geometry.
    let json_a = scene.to_json_pretty().expect("serialize scene A");
    let decoded = GeometrySceneDto::from_json_str(&json_a).expect("round-trip scene");
    let json_b = decoded.to_json_pretty().expect("serialize scene B");
    assert_eq!(json_a, json_b);

    // Self-diff produces zero changes.
    let self_diff = diff_dxf_scenes(&scene, &decoded);
    assert!(self_diff.added.is_empty());
    assert!(self_diff.removed.is_empty());
    assert!(self_diff.modified.is_empty());
}

#[test]
fn civkit_dxf_analyzer_satisfies_contract() {
    assert_dxf_analyzer_contract(&CivKitDxfAnalyzer::default());
}

#[test]
fn null_dxf_analyzer_returns_backend_not_configured() {
    let dxf_bytes =
        include_bytes!("../../../tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    let ingested = ingest_dxf_bytes(
        "s01_autocad2027_2d_plate/drawing.dxf",
        dxf_bytes.to_vec(),
        &IngestOptions::default(),
    )
    .expect("ingest s01 drawing.dxf");
    let err = NullDxfAnalyzer
        .analyze(&ingested)
        .expect_err("null analyzer must fail cleanly");
    assert_eq!(err.code(), "DXF_BACKEND_NOT_CONFIGURED");
}
