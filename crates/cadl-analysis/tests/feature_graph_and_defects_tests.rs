//! Tests for enriched `GeometrySceneDto` (`1.1.0`) details, [`FeatureGraphExtractor`],
//! and [`DefectDetector`].
//!
//! Licensed under the Apache License, Version 2.0.

use std::f64::consts::PI;

use cadl_analysis::{
    CivKitDxfAnalyzer, DEFECTS_SCHEMA_ID, DefectDetector, DefectSeverity, DxfAnalyzer,
    EntityGeometryDetailDto, EntitySummaryDto, FEATURE_GRAPH_SCHEMA_ID, FeatureGraphExtractor,
    GeometrySceneDto, Point2Dto, ValueOrigin, VertexBulgeDto,
};
use cadl_ingest::{IngestOptions, ingest_dxf_bytes};

fn analyze_dxf(label: &str, bytes: &[u8]) -> GeometrySceneDto {
    let ingested = ingest_dxf_bytes(label, bytes.to_vec(), &IngestOptions::default())
        .expect("DXF ingests cleanly");
    CivKitDxfAnalyzer::default()
        .analyze(&ingested)
        .expect("CivKitDxfAnalyzer succeeds")
}

fn assert_close(actual: f64, expected: f64, tol: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{label}: expected {expected}, got {actual} (tol {tol})"
    );
}

fn blank_entity(entity_type: &str, layer: &str, handle: &str) -> EntitySummaryDto {
    EntitySummaryDto {
        handle: Some(handle.to_owned()),
        entity_type: entity_type.to_owned(),
        layer: layer.to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: None,
        center: None,
        start: None,
        end: None,
        radius: None,
        length: None,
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
    }
}

fn line_ent(handle: &str, layer: &str, a: (f64, f64), b: (f64, f64)) -> EntitySummaryDto {
    let mut e = blank_entity("LINE", layer, handle);
    e.start = Some(Point2Dto { x: a.0, y: a.1 });
    e.end = Some(Point2Dto { x: b.0, y: b.1 });
    e.length = Some((b.0 - a.0).hypot(b.1 - a.1));
    e
}

fn circle_ent(handle: &str, layer: &str, c: (f64, f64), r: f64) -> EntitySummaryDto {
    let mut e = blank_entity("CIRCLE", layer, handle);
    e.center = Some(Point2Dto { x: c.0, y: c.1 });
    e.radius = Some(r);
    e.length = Some(2.0 * PI * r);
    e.area = Some(PI * r * r);
    e
}

fn arc_ent(
    handle: &str,
    layer: &str,
    c: (f64, f64),
    r: f64,
    start_deg: f64,
    end_deg: f64,
) -> EntitySummaryDto {
    let mut e = blank_entity("ARC", layer, handle);
    let s = start_deg.to_radians();
    let en = end_deg.to_radians();
    e.center = Some(Point2Dto { x: c.0, y: c.1 });
    e.radius = Some(r);
    e.start = Some(Point2Dto {
        x: c.0 + r * s.cos(),
        y: c.1 + r * s.sin(),
    });
    e.end = Some(Point2Dto {
        x: c.0 + r * en.cos(),
        y: c.1 + r * en.sin(),
    });
    e.detail = Some(EntityGeometryDetailDto::ArcAngles {
        start_deg,
        end_deg,
        ccw: true,
    });
    e
}

fn transform_pt(p: Point2Dto, scale: f64, tx: f64, ty: f64, rot_rad: f64) -> Point2Dto {
    let (s, c) = rot_rad.sin_cos();
    let sx = p.x * scale;
    let sy = p.y * scale;
    Point2Dto {
        x: sx * c - sy * s + tx,
        y: sx * s + sy * c + ty,
    }
}

fn transform_scene(
    scene: &GeometrySceneDto,
    scale: f64,
    tx: f64,
    ty: f64,
    rot_deg: f64,
) -> GeometrySceneDto {
    let rot_rad = rot_deg.to_radians();
    let mut out = scene.clone();
    for e in &mut out.entities {
        e.start = e.start.map(|p| transform_pt(p, scale, tx, ty, rot_rad));
        e.end = e.end.map(|p| transform_pt(p, scale, tx, ty, rot_rad));
        e.center = e.center.map(|p| transform_pt(p, scale, tx, ty, rot_rad));
        e.radius = e.radius.map(|r| r * scale);
        e.length = e.length.map(|l| l * scale);
        e.area = e.area.map(|a| a * scale * scale);
        e.bbox_2d = None;
        if let Some(detail) = &mut e.detail {
            match detail {
                EntityGeometryDetailDto::ArcAngles {
                    start_deg, end_deg, ..
                } => {
                    *start_deg = (*start_deg + rot_deg).rem_euclid(360.0);
                    *end_deg = (*end_deg + rot_deg).rem_euclid(360.0);
                }
                EntityGeometryDetailDto::Polyline { vertices, .. } => {
                    for v in vertices {
                        let tp = transform_pt(Point2Dto { x: v.x, y: v.y }, scale, tx, ty, rot_rad);
                        v.x = tp.x;
                        v.y = tp.y;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

#[test]
fn populates_rich_v1_1_details_on_real_s01_dxf_and_reads_legacy_v1_0_json() {
    let bytes =
        include_bytes!("../../../tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    let scene = analyze_dxf("s01/drawing.dxf", bytes);
    assert_eq!(scene.acadver.as_deref(), Some("AC1032"));
    assert_eq!(scene.schema_version, "1.1.0");

    // Outer closed rectangle polyline has 4 vertices with bulge 0.0.
    let rect = scene
        .entities
        .iter()
        .find(|e| {
            e.entity_type == "LWPOLYLINE" && e.area.is_some_and(|a| (a - 16_000.0).abs() <= 1e-6)
        })
        .expect("outer rectangle present");
    match rect.detail.as_ref().expect("polyline detail populated") {
        EntityGeometryDetailDto::Polyline {
            vertices, closed, ..
        } => {
            assert!(*closed);
            assert_eq!(vertices.len(), 4);
            assert!(vertices.iter().all(|v| v.bulge.abs() <= 1e-9));
        }
        other => panic!("expected Polyline detail, got {other:?}"),
    }

    // Slot polyline retains non-zero bulge.
    let slot = scene
        .entities
        .iter()
        .find(|e| {
            e.entity_type == "LWPOLYLINE" && e.area.is_some_and(|a| (a - 16_000.0).abs() > 1.0)
        })
        .expect("slot polyline present");
    match slot.detail.as_ref().expect("slot detail populated") {
        EntityGeometryDetailDto::Polyline { vertices, .. } => {
            assert!(vertices.iter().any(|v| (v.bulge - 1.0).abs() <= 1e-6));
        }
        other => panic!("expected Polyline detail, got {other:?}"),
    }

    // ARC preserves exact angles.
    let arc = scene
        .entities
        .iter()
        .find(|e| e.entity_type == "ARC")
        .expect("ARC present");
    assert!(matches!(
        arc.detail,
        Some(EntityGeometryDetailDto::ArcAngles { ccw: true, .. })
    ));

    // HATCH preserves pattern metadata and loops.
    let hatch = scene
        .entities
        .iter()
        .find(|e| e.entity_type == "HATCH")
        .expect("HATCH present");
    match hatch.detail.as_ref().expect("hatch detail populated") {
        EntityGeometryDetailDto::HatchLoops {
            pattern_name,
            loops,
            ..
        } => {
            assert_eq!(pattern_name, "ANSI31");
            assert!(!loops.is_empty());
        }
        other => panic!("expected HatchLoops detail, got {other:?}"),
    }

    // DIMENSION preserves anchor definition points and measurement.
    let dim = scene
        .entities
        .iter()
        .find(|e| e.entity_type == "DIMENSION")
        .expect("DIMENSION present");
    match dim.detail.as_ref().expect("dim detail populated") {
        EntityGeometryDetailDto::DimensionAnchors { measurement, .. } => {
            assert_close(measurement.expect("dim measurement"), 160.0, 1e-6, "dim");
        }
        other => panic!("expected DimensionAnchors detail, got {other:?}"),
    }

    // Backward compatibility: legacy 1.0.0 JSON omitting optional fields deserializes cleanly.
    let legacy = r#"{
        "schema": "cadl.analysis.geometry_scene",
        "schema_version": "1.0.0",
        "backend": "legacy",
        "source": null,
        "units": { "status": "unknown", "reason": "missing" },
        "layers": [{ "name": "0", "entity_count": 1, "off": false, "frozen": false, "color_raw": 7 }],
        "entities": [{
            "handle": "1A",
            "entity_type": "CIRCLE",
            "layer": "0",
            "origin": "dxf_stored",
            "bbox_2d": null,
            "center": { "x": 10.0, "y": 20.0 },
            "start": null,
            "end": null,
            "radius": 5.0,
            "length": null,
            "area": null,
            "text_value": null,
            "block_name": null
        }],
        "blocks": [],
        "unsupported_entities": {},
        "diagnostics": []
    }"#;
    let parsed = GeometrySceneDto::from_json_str(legacy).expect("1.0.0 JSON still loads");
    assert_eq!(parsed.entities.len(), 1);
    assert!(parsed.entities[0].detail.is_none());
    assert!(parsed.acadver.is_none());
}

#[test]
fn feature_graph_is_scale_invariant_across_real_f1_m_and_f2_mm_fixtures() {
    let f1 = analyze_dxf(
        "f1.dxf",
        include_bytes!("../../../tests/fixtures/dxf/f1_site_plan_m.dxf"),
    );
    let f2 = analyze_dxf(
        "f2.dxf",
        include_bytes!("../../../tests/fixtures/dxf/f2_site_plan_mm.dxf"),
    );
    let extractor = FeatureGraphExtractor::default();
    let g1 = extractor.extract(&f1);
    let g2 = extractor.extract(&f2);

    assert_eq!(g1.schema, FEATURE_GRAPH_SCHEMA_ID);
    assert_eq!(g1.relation_counts, g2.relation_counts);
    assert_close(
        g2.drawing_diag / g1.drawing_diag,
        1000.0,
        1e-6,
        "diag ratio",
    );

    // Determinism check: identical runs produce byte-identical JSON.
    let j1 = g1.to_json_pretty().expect("serialize g1");
    let j1_b = extractor
        .extract(&f1)
        .to_json_pretty()
        .expect("serialize g1b");
    assert_eq!(j1, j1_b);
}

#[test]
fn feature_graph_detects_all_key_relations_and_survives_scale_translate_rotate() {
    let mut scene = GeometrySceneDto::empty("synthetic", None);
    // Tangent fillet at corner (100, 0), R = 10:
    // bottom line (0,0)-(90,0), right line (100,10)-(100,60), arc center (90,10), 270->360 deg.
    scene
        .entities
        .push(line_ent("L1", "0", (0.0, 0.0), (90.0, 0.0)));
    scene
        .entities
        .push(line_ent("L2", "0", (100.0, 10.0), (100.0, 60.0)));
    scene
        .entities
        .push(arc_ent("A1", "0", (90.0, 10.0), 10.0, 270.0, 360.0));
    // Chamfer at top-right corner (100, 60) -> cut 8x8 -> (100, 52) to (92, 60), top line (0,60)-(92,60) — wait keep L2 to 52:
    scene.entities[1] = line_ent("L2", "0", (100.0, 10.0), (100.0, 52.0));
    scene
        .entities
        .push(line_ent("CH", "0", (100.0, 52.0), (92.0, 60.0)));
    scene
        .entities
        .push(line_ent("L3", "0", (92.0, 60.0), (0.0, 60.0)));
    // Concentric circles + 6-bolt polar ring centered at (40, 30), pitch R = 18.
    scene
        .entities
        .push(circle_ent("C1", "0", (40.0, 30.0), 6.0));
    scene
        .entities
        .push(circle_ent("C2", "0", (40.0, 30.0), 10.0));
    for k in 0..6 {
        let ang = (k as f64 * 60.0).to_radians();
        scene.entities.push(circle_ent(
            &format!("B{k}"),
            "0",
            (40.0 + 18.0 * ang.cos(), 30.0 + 18.0 * ang.sin()),
            2.0,
        ));
    }
    let extractor = FeatureGraphExtractor::default();
    let g_base = extractor.extract(&scene);
    let g_xform = extractor.extract(&transform_scene(&scene, 2.5, 120.0, -45.0, 37.0));

    // WCS-invariant relation counts must match identically across scale + translate + rotate;
    // `rotated_frame_cluster` is intentionally relative to WCS cardinal axes and must detect 37 deg.
    let mut base_inv = g_base.relation_counts.clone();
    base_inv.remove("rotated_frame_cluster");
    let mut xform_inv = g_xform.relation_counts.clone();
    xform_inv.remove("rotated_frame_cluster");
    assert_eq!(base_inv, xform_inv);

    let rot_angle = g_xform
        .relations
        .iter()
        .find_map(|r| match r {
            cadl_analysis::GeometricRelationDto::RotatedFrameCluster { angle_deg, .. } => {
                Some(*angle_deg)
            }
            _ => None,
        })
        .expect("rotated frame cluster detected after 37 deg rotation");
    assert_close(rot_angle, 37.0, 0.5, "rotated frame angle");

    assert!(
        g_base
            .relation_counts
            .contains_key("tangent_fillet_candidate")
    );
    assert!(g_base.relation_counts.contains_key("chamfer_candidate"));
    assert!(g_base.relation_counts.contains_key("concentric"));
    assert!(g_base.relation_counts.contains_key("polar_repetition"));
    assert!(g_base.relation_counts.contains_key("parallel_offset"));

    // Verify exact virtual corner and radius on fillet.
    let fillet = g_base
        .relations
        .iter()
        .find_map(|r| match r {
            cadl_analysis::GeometricRelationDto::TangentFilletCandidate {
                radius,
                virtual_corner,
                same_entity_polyline,
                ..
            } => Some((*radius, *virtual_corner, *same_entity_polyline)),
            _ => None,
        })
        .expect("fillet detected");
    assert_close(fillet.0, 10.0, 1e-6, "fillet radius");
    assert_close(fillet.1.x, 100.0, 1e-6, "fillet virtual corner x");
    assert_close(fillet.1.y, 0.0, 1e-6, "fillet virtual corner y");
    assert!(!fillet.2);
}

#[test]
fn feature_graph_detects_polyline_fillet_trim_split_symmetry_linear_array_and_rotated_ucs() {
    let extractor = FeatureGraphExtractor::default();

    // 1. Rounded closed LWPOLYLINE (100x60 with R=10 corners) -> 4 same_entity_polyline fillets!
    let r = 10.0_f64;
    let b = (PI / 8.0).tan(); // 90 deg CCW bulge = tan(22.5 deg)
    let mut rounded = GeometrySceneDto::empty("synthetic", None);
    let mut poly = blank_entity("LWPOLYLINE", "0", "RP1");
    poly.detail = Some(EntityGeometryDetailDto::Polyline {
        vertices: vec![
            VertexBulgeDto {
                x: r,
                y: 0.0,
                bulge: 0.0,
            },
            VertexBulgeDto {
                x: 100.0 - r,
                y: 0.0,
                bulge: b,
            },
            VertexBulgeDto {
                x: 100.0,
                y: r,
                bulge: 0.0,
            },
            VertexBulgeDto {
                x: 100.0,
                y: 60.0 - r,
                bulge: b,
            },
            VertexBulgeDto {
                x: 100.0 - r,
                y: 60.0,
                bulge: 0.0,
            },
            VertexBulgeDto {
                x: r,
                y: 60.0,
                bulge: b,
            },
            VertexBulgeDto {
                x: 0.0,
                y: 60.0 - r,
                bulge: 0.0,
            },
            VertexBulgeDto {
                x: 0.0,
                y: r,
                bulge: b,
            },
        ],
        closed: true,
        elevation: 0.0,
        source: "lwpolyline".to_owned(),
    });
    rounded.entities.push(poly);
    let gr = extractor.extract(&rounded);
    let poly_fillets = gr
        .relations
        .iter()
        .filter(|rel| {
            matches!(
                rel,
                cadl_analysis::GeometricRelationDto::TangentFilletCandidate {
                    same_entity_polyline: true,
                    ..
                }
            )
        })
        .count();
    assert_eq!(poly_fillets, 4);

    // 2. Collinear TRIM split (wall cut by two door jambs).
    let mut wall = GeometrySceneDto::empty("synthetic", None);
    wall.entities
        .push(line_ent("W1", "WALL", (0.0, 0.0), (40.0, 0.0)));
    wall.entities
        .push(line_ent("W2", "WALL", (70.0, 0.0), (120.0, 0.0)));
    wall.entities
        .push(line_ent("J1", "WALL", (40.0, -5.0), (40.0, 10.0)));
    wall.entities
        .push(line_ent("J2", "WALL", (70.0, -5.0), (70.0, 10.0)));
    let gw = extractor.extract(&wall);
    assert!(gw.relation_counts.contains_key("collinear_trim_split"));

    // 3. Bilateral symmetry + linear array of 4 holes.
    let mut sym = GeometrySceneDto::empty("synthetic", None);
    for (i, x) in [10.0, 30.0, 50.0, 70.0].into_iter().enumerate() {
        sym.entities
            .push(circle_ent(&format!("H{i}"), "0", (x, 20.0), 3.0));
    }
    let gs = extractor.extract(&sym);
    assert!(gs.relation_counts.contains_key("linear_array_group"));
    assert!(gs.relation_counts.contains_key("bilateral_symmetry"));

    // 4. Rotated UCS cluster at 35 degrees.
    let mut ucs = GeometrySceneDto::empty("synthetic", None);
    let th = 35.0_f64.to_radians();
    let (s, c) = th.sin_cos();
    ucs.entities
        .push(line_ent("U1", "0", (0.0, 0.0), (50.0 * c, 50.0 * s)));
    ucs.entities.push(line_ent(
        "U2",
        "0",
        (50.0 * c, 50.0 * s),
        (50.0 * c - 20.0 * s, 50.0 * s + 20.0 * c),
    ));
    let gu = extractor.extract(&ucs);
    let angle = gu
        .relations
        .iter()
        .find_map(|rel| match rel {
            cadl_analysis::GeometricRelationDto::RotatedFrameCluster { angle_deg, .. } => {
                Some(*angle_deg)
            }
            _ => None,
        })
        .expect("rotated frame cluster detected");
    assert_close(angle, 35.0, 0.5, "ucs angle");
}

#[test]
fn defect_detector_catches_real_f3_override_and_synthetic_drafting_errors() {
    // 1. Real fixture f3_units_mismatch.dxf: P1 header conflict + P4 dimension override (15 vs 12).
    let f3 = analyze_dxf(
        "f3.dxf",
        include_bytes!("../../../tests/fixtures/dxf/f3_units_mismatch.dxf"),
    );
    let detector = DefectDetector::default();
    let d3 = detector.detect(&f3);
    assert_eq!(d3.schema, DEFECTS_SCHEMA_ID);
    assert!(d3.defect_counts.contains_key("UNITS_HEADER_CONFLICT"));
    let dim_err = d3
        .defects
        .iter()
        .find(|d| d.code == "DIMENSION_OVERRIDE_MISMATCH")
        .expect("P4 dimension override mismatch detected");
    assert_eq!(dim_err.severity, DefectSeverity::Error);
    assert_close(
        dim_err.measured_value.expect("override"),
        15.0,
        1e-6,
        "override",
    );
    assert_close(
        dim_err.expected_value.expect("expected"),
        12.0,
        1e-6,
        "expected",
    );

    // 2. Clean real AutoCAD 2027 fixture s01 has zero precision/contradiction errors.
    let s01 = analyze_dxf(
        "s01/drawing.dxf",
        include_bytes!("../../../tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf"),
    );
    let d_s01 = detector.detect(&s01);
    assert!(
        !d_s01
            .defect_counts
            .contains_key("DIMENSION_OVERRIDE_MISMATCH")
    );
    assert!(!d_s01.defect_counts.contains_key("ZERO_LENGTH_ENTITY"));
    assert!(
        !d_s01
            .defect_counts
            .contains_key("DUPLICATE_OVERLAPPING_ENTITY")
    );
    assert!(!d_s01.defect_counts.contains_key("NEAR_ORTHO_DRIFT"));

    // 3. Synthetic scene exercising every remaining defect detector.
    let mut bad = GeometrySceneDto::empty("synthetic", None);
    bad.layers.push(cadl_analysis::LayerSummaryDto {
        name: "DIM".to_owned(),
        entity_count: 0,
        off: Some(false),
        frozen: Some(false),
        color_raw: Some(2),
        linetype: None,
        lineweight: None,
    });
    // Zero-length line
    bad.entities
        .push(line_ent("Z1", "0", (10.0, 10.0), (10.0, 10.0)));
    // Duplicate reversed line
    bad.entities
        .push(line_ent("D1", "0", (0.0, 0.0), (100.0, 0.0)));
    bad.entities
        .push(line_ent("D2", "0", (100.0, 0.0), (0.0, 0.0)));
    // Open contour micro-gap of 0.1 mm on ~100 mm drawing
    bad.entities
        .push(line_ent("G1", "0", (0.0, 50.0), (49.9, 50.0)));
    bad.entities
        .push(line_ent("G2", "0", (50.0, 50.0), (100.0, 50.0)));
    // Near-ortho drift of 0.6 degrees
    let drift_rad = 0.6_f64.to_radians();
    bad.entities.push(line_ent(
        "DR1",
        "0",
        (0.0, 20.0),
        (50.0 * drift_rad.cos(), 20.0 + 50.0 * drift_rad.sin()),
    ));
    // Non-tangent fillet kink: line leaves (100, 10) tilted 2 degrees from vertical
    let kink_rad = 88.0_f64.to_radians();
    bad.entities
        .push(arc_ent("AK1", "0", (90.0, 10.0), 10.0, 270.0, 360.0));
    bad.entities.push(line_ent(
        "LK1",
        "0",
        (100.0, 10.0),
        (100.0 + 30.0 * kink_rad.cos(), 10.0 + 30.0 * kink_rad.sin()),
    ));
    // Dimension sitting on layer 0 when DIM layer exists
    let mut dim = blank_entity("DIMENSION", "0", "DM1");
    dim.length = Some(100.0);
    bad.entities.push(dim);

    let db = detector.detect(&bad);
    for code in [
        "ZERO_LENGTH_ENTITY",
        "DUPLICATE_OVERLAPPING_ENTITY",
        "OPEN_CONTOUR_MICRO_GAP",
        "NEAR_ORTHO_DRIFT",
        "NON_TANGENT_FILLET_KINK",
        "LAYER_DISCIPLINE_ANOMALY",
    ] {
        assert!(
            db.defect_counts.contains_key(code),
            "expected defect '{code}' in {:?}",
            db.defect_counts
        );
    }
}

#[test]
fn geometry_scene_validation_rejects_non_finite_detail_fields() {
    let mut scene = GeometrySceneDto::empty("synthetic", None);
    let mut arc = blank_entity("ARC", "0", "A1");
    arc.detail = Some(EntityGeometryDetailDto::ArcAngles {
        start_deg: f64::NAN,
        end_deg: 90.0,
        ccw: true,
    });
    scene.entities.push(arc);
    assert!(scene.validate().is_err());
}
