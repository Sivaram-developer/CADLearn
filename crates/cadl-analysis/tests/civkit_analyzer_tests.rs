//! Integration tests for [`CivKitDxfAnalyzer`] implementing `cadl_analysis::DxfAnalyzer`.
//!
//! Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use cadl_analysis::{
    CivKitDxfAnalyzer, DxfAnalyzer, GEOMETRY_SCENE_SCHEMA_ID, GEOMETRY_SCENE_SCHEMA_VERSION,
    GeometrySceneDto, UnitsStatusDto, ValueOrigin,
};
use cadl_ingest::{IngestOptions, ingest_dxf_bytes};

fn analyze_bytes(label: &str, bytes: &[u8]) -> GeometrySceneDto {
    let dxf = ingest_dxf_bytes(label, bytes.to_vec(), &IngestOptions::default())
        .expect("DXF bytes ingest cleanly");
    CivKitDxfAnalyzer::default()
        .analyze(&dxf)
        .expect("CivKitDxfAnalyzer succeeds")
}

fn count_by_type(scene: &GeometrySceneDto) -> BTreeMap<&str, usize> {
    let mut counts = BTreeMap::new();
    for entity in &scene.entities {
        *counts.entry(entity.entity_type.as_str()).or_insert(0) += 1;
    }
    counts
}

fn assert_close(actual: f64, expected: f64, tol: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{label}: expected {expected}, got {actual} (tol {tol})"
    );
}

#[test]
fn analyzes_real_autocad_2027_s01_fixture_deterministically() {
    let bytes =
        include_bytes!("../../../tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    let scene = analyze_bytes("s01_autocad2027_2d_plate/drawing.dxf", bytes);
    let scene_repeat = analyze_bytes("s01_autocad2027_2d_plate/drawing.dxf", bytes);

    assert_eq!(scene.schema, GEOMETRY_SCENE_SCHEMA_ID);
    assert_eq!(scene.schema_version, GEOMETRY_SCENE_SCHEMA_VERSION);
    assert_eq!(scene.backend, "civkit");
    assert_eq!(
        scene.source.as_ref().map(|s| s.file_name.as_str()),
        Some("drawing.dxf")
    );
    assert_eq!(
        scene.units,
        UnitsStatusDto::Known {
            insunits_code: 4,
            unit_name: "millimeters".to_owned(),
        }
    );

    // Deterministic byte-identical JSON round-trip.
    let json_a = scene.to_json_pretty().expect("serialize scene A");
    let json_b = scene_repeat.to_json_pretty().expect("serialize scene B");
    assert_eq!(json_a, json_b);
    let decoded = GeometrySceneDto::from_json_str(&json_a).expect("round-trip scene");
    assert_eq!(decoded, scene);

    // Every entity in real AutoCAD 2027 DXF has a real non-empty handle and finite fields.
    assert!(!scene.entities.is_empty());
    assert!(
        scene
            .entities
            .iter()
            .all(|e| e.handle.as_deref().is_some_and(|h| !h.is_empty()))
    );

    // Expected model-space entities from s01_autocad2027_2d_plate:
    // 2 LWPOLYLINE, 1 HATCH, 4 LINE, 1 ARC, 2 CIRCLE, 1 DIMENSION.
    let counts = count_by_type(&scene);
    assert_eq!(counts.get("LWPOLYLINE").copied(), Some(2));
    assert_eq!(counts.get("HATCH").copied(), Some(1));
    assert_eq!(counts.get("LINE").copied(), Some(4));
    assert_eq!(counts.get("ARC").copied(), Some(1));
    assert_eq!(counts.get("CIRCLE").copied(), Some(2));
    assert_eq!(counts.get("DIMENSION").copied(), Some(1));

    // XLINE is not interpreted by CivKit and must be reported in unsupported_entities.
    assert_eq!(scene.unsupported_entities.get("XLINE").copied(), Some(2));

    // Outer rectangle LWPOLYLINE: 160 x 100 -> perimeter 520, area 16000.
    let rect = scene
        .entities
        .iter()
        .find(|e| {
            e.entity_type == "LWPOLYLINE" && e.area.is_some_and(|a| (a - 16_000.0).abs() <= 1e-6)
        })
        .expect("closed 160x100 LWPOLYLINE present");
    assert_close(
        rect.length.expect("rect length"),
        520.0,
        1e-6,
        "rect length",
    );
    let rect_bbox = rect.bbox_2d.expect("rect bbox");
    assert_close(rect_bbox.min_x, 0.0, 1e-6, "rect min_x");
    assert_close(rect_bbox.min_y, 0.0, 1e-6, "rect min_y");
    assert_close(rect_bbox.max_x, 160.0, 1e-6, "rect max_x");
    assert_close(rect_bbox.max_y, 100.0, 1e-6, "rect max_y");

    // Closed slot LWPOLYLINE with semicircular arc bulge (70,20 -> 70,60):
    // area = 50*40 + 0.5*pi*20^2 = 2000 + 200*pi; length = 140 + 20*pi.
    let slot_area = 2_000.0 + 200.0 * std::f64::consts::PI;
    let slot_len = 140.0 + 20.0 * std::f64::consts::PI;
    let slot = scene
        .entities
        .iter()
        .find(|e| {
            e.entity_type == "LWPOLYLINE" && e.area.is_some_and(|a| (a - slot_area).abs() <= 1e-4)
        })
        .expect("closed bulged slot LWPOLYLINE present");
    assert_close(
        slot.length.expect("slot length"),
        slot_len,
        1e-4,
        "slot length",
    );
    let slot_bbox = slot.bbox_2d.expect("slot bbox");
    assert_close(slot_bbox.max_x, 90.0, 1e-4, "slot bulge max_x");
    assert_eq!(slot.closed, Some(true));
    let slot_verts = slot.vertices.as_deref().expect("slot vertices exported");
    assert!(slot_verts.iter().any(|v| v.bulge.abs() > 0.5));

    // HATCH over the slot polyline matches derived area, pattern metadata, and associative handle.
    let hatch = scene
        .entities
        .iter()
        .find(|e| e.entity_type == "HATCH")
        .expect("HATCH entity present");
    assert_eq!(hatch.origin, ValueOrigin::DerivedFromDxf);
    assert_eq!(hatch.hatch_pattern.as_deref(), Some("ANSI31"));
    assert_eq!(hatch.hatch_solid, Some(false));
    assert_close(
        hatch.hatch_scale.expect("hatch scale"),
        5.0,
        1e-6,
        "hatch scale",
    );
    let hatch_paths = hatch.hatch_paths.as_deref().expect("hatch paths exported");
    assert!(!hatch_paths.is_empty());
    let slot_handle = slot.handle.as_deref().expect("slot handle");
    assert!(
        hatch_paths
            .iter()
            .any(|p| p.source_handles.iter().any(|h| h == slot_handle)),
        "expected HATCH source_handles to reference slot {slot_handle}: {hatch_paths:?}"
    );
    assert_close(
        hatch.area.expect("HATCH area computed"),
        slot_area,
        1e-4,
        "hatch area",
    );

    // Circles at (40,80) R=8 and (70,80) R=6.
    assert!(scene.entities.iter().any(|e| {
        e.entity_type == "CIRCLE"
            && e.center
                .is_some_and(|c| (c.x - 40.0).abs() <= 1e-6 && (c.y - 80.0).abs() <= 1e-6)
            && e.radius.is_some_and(|r| (r - 8.0).abs() <= 1e-6)
    }));
    assert!(scene.entities.iter().any(|e| {
        e.entity_type == "CIRCLE"
            && e.center
                .is_some_and(|c| (c.x - 70.0).abs() <= 1e-6 && (c.y - 80.0).abs() <= 1e-6)
            && e.radius.is_some_and(|r| (r - 6.0).abs() <= 1e-6)
    }));

    // DIMENSION measurement = 160.
    let dim = scene
        .entities
        .iter()
        .find(|e| e.entity_type == "DIMENSION")
        .expect("DIMENSION entity present");
    assert_close(dim.length.expect("dim length"), 160.0, 1e-6, "dim length");
}

#[test]
fn preserves_missing_handles_as_none_and_explicit_unknown_units() {
    let bytes = include_bytes!("../../../tests/fixtures/dxf/f4_legacy_r12.dxf");
    let scene = analyze_bytes("f4_legacy_r12.dxf", bytes);
    assert!(matches!(scene.units, UnitsStatusDto::Unknown { .. }));
    assert!(
        scene
            .diagnostics
            .iter()
            .any(|d| d.code == "UNITS_NOT_STATED"),
        "missing $INSUNITS must emit UNITS_NOT_STATED warning"
    );

    let minimal =
        include_bytes!("../../../tests/fixtures/dxf/third_party/ezdxf/Minimal_DXF_AC1009.dxf");
    let empty_scene = analyze_bytes("Minimal_DXF_AC1009.dxf", minimal);
    assert!(empty_scene.entities.is_empty());
    assert!(matches!(empty_scene.units, UnitsStatusDto::Unknown { .. }));

    // Synthetic entity with no group 5 handle and $INSUNITS = 0.
    let no_handle_dxf = "\
0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n0\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n8\n0\n10\n0\n20\n0\n30\n0\n11\n10\n21\n0\n31\n0\n\
0\nENDSEC\n0\nEOF\n";
    let synthetic = analyze_bytes("no_handle.dxf", no_handle_dxf.as_bytes());
    assert!(matches!(synthetic.units, UnitsStatusDto::Unknown { .. }));
    assert_eq!(synthetic.entities.len(), 1);
    assert_eq!(synthetic.entities[0].handle, None);
    assert_close(
        synthetic.entities[0].length.expect("line length"),
        10.0,
        1e-9,
        "line len",
    );
}

#[test]
fn reports_conflicting_units_and_block_insert_counts() {
    let mismatch = include_bytes!("../../../tests/fixtures/dxf/f3_units_mismatch.dxf");
    let scene = analyze_bytes("f3_units_mismatch.dxf", mismatch);
    assert!(matches!(
        scene.units,
        UnitsStatusDto::Conflicting {
            insunits_code: 1,
            measurement_code: 1,
            ..
        }
    ));
    assert!(
        scene
            .diagnostics
            .iter()
            .any(|d| d.code == "UNITS_HEADER_CONFLICT")
    );

    let blocks_dxf = include_bytes!("../../../tests/fixtures/dxf/f5_blocks_inserts.dxf");
    let blocks_scene = analyze_bytes("f5_blocks_inserts.dxf", blocks_dxf);
    let tree = blocks_scene
        .blocks
        .iter()
        .find(|b| b.name == "TREE")
        .expect("TREE block summary");
    assert!(tree.entity_count >= 1);
    assert!(
        tree.insert_count >= 2,
        "expected nested TREE inserts counted"
    );
    assert!(
        blocks_scene
            .entities
            .iter()
            .any(|e| e.entity_type == "INSERT" && e.block_name.as_deref().is_some())
    );
}

#[test]
fn emits_extended_entities_without_double_counting_and_skips_paper_space() {
    let dxf = "\
0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nELLIPSE\n5\nE1\n8\nCURVES\n10\n10\n20\n20\n30\n0\n11\n5\n21\n0\n31\n0\n40\n0.5\n41\n0\n42\n6.283185307179586\n\
0\nSPLINE\n5\nS1\n8\nCURVES\n70\n8\n71\n3\n72\n0\n73\n2\n74\n0\n10\n0\n20\n0\n30\n0\n10\n10\n20\n5\n30\n0\n\
0\nMTEXT\n5\nM1\n8\nNOTES\n10\n1\n20\n2\n30\n0\n40\n2.5\n1\n{\\LTitle}\\PBody\n\
0\nLINE\n5\nP1\n8\nLAYOUT\n67\n1\n10\n0\n20\n0\n30\n0\n11\n5\n21\n0\n31\n0\n\
0\nENDSEC\n0\nEOF\n";
    let scene = analyze_bytes("extended.dxf", dxf.as_bytes());

    let counts = count_by_type(&scene);
    assert_eq!(counts.get("ELLIPSE").copied(), Some(1));
    assert_eq!(counts.get("SPLINE").copied(), Some(1));
    assert_eq!(counts.get("MTEXT").copied(), Some(1));
    assert_eq!(counts.get("LINE"), None, "paper-space LINE must be skipped");

    assert!(!scene.unsupported_entities.contains_key("ELLIPSE"));
    assert!(!scene.unsupported_entities.contains_key("SPLINE"));
    assert!(!scene.unsupported_entities.contains_key("MTEXT"));

    let ellipse = scene
        .entities
        .iter()
        .find(|e| e.entity_type == "ELLIPSE")
        .expect("ELLIPSE entity");
    let eb = ellipse.bbox_2d.expect("ellipse bbox");
    assert_close(eb.min_x, 5.0, 1e-6, "ellipse min_x");
    assert_close(eb.max_x, 15.0, 1e-6, "ellipse max_x");
    assert_close(eb.min_y, 17.5, 1e-6, "ellipse min_y");
    assert_close(eb.max_y, 22.5, 1e-6, "ellipse max_y");

    let mtext = scene
        .entities
        .iter()
        .find(|e| e.entity_type == "MTEXT")
        .expect("MTEXT entity");
    assert_eq!(mtext.text_value.as_deref(), Some("{\\LTitle}\\PBody"));

    assert!(
        scene
            .diagnostics
            .iter()
            .any(|d| d.code == "PAPER_SPACE_ENTITIES_SKIPPED")
    );
    assert!(
        scene
            .diagnostics
            .iter()
            .any(|d| d.code == "SPLINE_CONTROL_HULL_ONLY")
    );
    assert!(
        scene
            .diagnostics
            .iter()
            .any(|d| d.code == "MTEXT_RAW_FORMATTING_RETAINED")
    );
}

#[test]
fn rejects_malformed_ascii_dxf_with_backend_failure() {
    let dxf = ingest_dxf_bytes(
        "malformed.dxf",
        b"0\nSECTION\n2\nENTITIES\nNOT_A_CODE\nvalue\n0\nENDSEC\n0\nEOF\n".to_vec(),
        &IngestOptions::default(),
    )
    .expect("ASCII bytes pass ingest");
    let err = CivKitDxfAnalyzer::default()
        .analyze(&dxf)
        .expect_err("malformed ASCII DXF must be refused");
    assert_eq!(err.code(), "DXF_BACKEND_FAILURE");
}
