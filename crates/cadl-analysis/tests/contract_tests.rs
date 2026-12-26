//! Contract tests for `cadl-analysis` (`GeometrySceneDto` and `DxfAnalyzer` boundary).

use cadl_analysis::{
    AnalysisError, BBox2Dto, DxfAnalyzer, EntitySummaryDto, GEOMETRY_SCENE_SCHEMA_ID,
    GEOMETRY_SCENE_SCHEMA_VERSION, GeometrySceneDto, LayerSummaryDto, NullDxfAnalyzer, Point2Dto,
    PolylineVertexDto, UnitsStatusDto, ValueOrigin,
};
use cadl_ingest::{IngestOptions, ingest_dxf_bytes};

#[test]
fn null_analyzer_refuses_explicitly_without_guessing() {
    let dxf = ingest_dxf_bytes(
        "sample.dxf",
        b"0\r\nSECTION\r\n2\r\nENTITIES\r\n0\r\nENDSEC\r\n0\r\nEOF\r\n".to_vec(),
        &IngestOptions::default(),
    )
    .expect("minimal dxf ingests cleanly");

    let err = NullDxfAnalyzer
        .analyze(&dxf)
        .expect_err("null analyzer must return BackendNotConfigured");
    assert_eq!(err.code(), "DXF_BACKEND_NOT_CONFIGURED");
}

#[test]
fn geometry_scene_round_trips_json_and_preserves_unknown_units() {
    let mut scene = GeometrySceneDto::empty("synthetic_test", None);
    scene.layers.push(LayerSummaryDto {
        name: "0".to_owned(),
        entity_count: 1,
        off: Some(false),
        frozen: Some(false),
        color_raw: Some(7),
        linetype: None,
        lineweight: None,
    });
    scene.entities.push(EntitySummaryDto {
        handle: None,
        entity_type: "CIRCLE".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: Some(BBox2Dto {
            min_x: 13.0,
            min_y: 27.5,
            max_x: 38.0,
            max_y: 52.5,
        }),
        center: Some(Point2Dto { x: 25.5, y: 40.0 }),
        start: None,
        end: None,
        radius: Some(12.5),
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
    });

    let json = scene.to_json_pretty().expect("serialize valid scene");
    let decoded = GeometrySceneDto::from_json_str(&json).expect("deserialize valid scene");
    assert_eq!(decoded.schema, GEOMETRY_SCENE_SCHEMA_ID);
    assert_eq!(decoded.schema_version, GEOMETRY_SCENE_SCHEMA_VERSION);
    assert!(matches!(decoded.units, UnitsStatusDto::Unknown { .. }));
    assert_eq!(decoded, scene);
}

#[test]
fn geometry_scene_rejects_non_finite_and_schema_mismatch() {
    let mut bad = GeometrySceneDto::empty("synthetic_test", None);
    bad.entities.push(EntitySummaryDto {
        handle: Some("A1".to_owned()),
        entity_type: "CIRCLE".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: None,
        center: Some(Point2Dto {
            x: f64::NAN,
            y: 0.0,
        }),
        start: None,
        end: None,
        radius: Some(5.0),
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
    });

    let err = bad.validate().expect_err("NaN center must fail validation");
    assert!(matches!(err, AnalysisError::NonFiniteGeometry { .. }));

    // Backward compatibility: legacy 1.0.0 JSON omitting 1.1.0 optional fields still loads cleanly.
    let v1_json = r#"{"schema":"cadl.analysis.geometry_scene","schema_version":"1.0.0","backend":"legacy","source":null,"units":{"status":"unknown","reason":"none"},"layers":[],"entities":[{"handle":"A1","entity_type":"LWPOLYLINE","layer":"0","origin":"dxf_stored","bbox_2d":null,"center":null,"start":null,"end":null,"radius":null,"length":null,"area":null,"text_value":null,"block_name":null}],"blocks":[],"unsupported_entities":{},"diagnostics":[]}"#;
    let v1 = GeometrySceneDto::from_json_str(v1_json).expect("1.0.0 JSON loads");
    assert_eq!(v1.entities[0].vertices, None);
    assert_eq!(v1.entities[0].hatch_paths, None);
    assert_eq!(v1.entities[0].detail, None);

    // Non-finite polyline vertex bulge is rejected.
    let mut bad_bulge = GeometrySceneDto::empty("synthetic_test", None);
    bad_bulge.entities.push(EntitySummaryDto {
        handle: None,
        entity_type: "LWPOLYLINE".to_owned(),
        layer: "0".to_owned(),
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
        closed: Some(false),
        vertices: Some(vec![PolylineVertexDto {
            x: 0.0,
            y: 0.0,
            bulge: f64::NAN,
        }]),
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
    });
    assert!(matches!(
        bad_bulge.validate(),
        Err(AnalysisError::NonFiniteGeometry { .. })
    ));

    let wrong_schema = r#"{"schema":"other.schema","schema_version":"1.0.0","backend":"x","source":null,"units":{"status":"unknown","reason":"none"},"layers":[],"entities":[],"blocks":[],"unsupported_entities":{},"diagnostics":[]}"#;
    let err = GeometrySceneDto::from_json_str(wrong_schema)
        .expect_err("wrong schema must fail validation");
    assert_eq!(err.code(), "SCENE_SCHEMA_MISMATCH");
}
