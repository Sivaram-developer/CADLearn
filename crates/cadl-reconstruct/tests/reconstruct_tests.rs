//! Deterministic integration tests for `cadl-reconstruct`.

use cadl_analysis::{EntitySummaryDto, GeometrySceneDto, Point2Dto, ValueOrigin};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_command_log};
use cadl_reconstruct::{
    EpistemicTag, GeometryCorrelationStatus, RECONSTRUCT_SCHEMA_ID, RECONSTRUCT_SCHEMA_VERSION,
    ReconstructOptions, StepLifecycle, TypedOperation, reconstruct_process,
};

fn parse_with_default_filter(log: &str) -> cadl_log_parser::ParsedLogDto {
    let opts = ParserOptions {
        registry: CommandRegistry::with_defaults(),
        filter: FilterConfig::default_navigation_and_system(),
    };
    parse_command_log(log, &opts).into_dto()
}

#[test]
fn reconstructs_core_commands_exact_numbers_and_log_only_disclosure() {
    let log =
        include_str!("../../cadl-log-parser/tests/synthetic_logs/s01_basic_drafting_synthetic.log");
    let transcript = parse_with_default_filter(log);
    let process = reconstruct_process(&transcript, None, &ReconstructOptions::default());

    assert_eq!(process.schema, RECONSTRUCT_SCHEMA_ID);
    assert_eq!(process.schema_version, RECONSTRUCT_SCHEMA_VERSION);
    assert!(!process.autocad_verified);
    assert_eq!(
        process.geometry_correlation_status,
        GeometryCorrelationStatus::NotProvidedLogOnly
    );
    assert!(
        process.gaps.iter().any(|g| g.code == "DXF_NOT_PROVIDED"),
        "log-only run must explicitly disclose missing DXF"
    );

    // Step 1: LINE closed chain with 3 points
    let line_step = &process.steps[0];
    assert_eq!(line_step.lifecycle, StepLifecycle::Active);
    match &line_step.operation {
        TypedOperation::Line { points, closed } => {
            assert_eq!(points.len(), 3);
            assert!(*closed);
            assert_eq!(points[0].raw, "0,0");
            assert_eq!(points[1].raw, "@100,0");
            assert_eq!(points[2].raw, "@50<90");
        }
        other => panic!("expected Line, got {other:?}"),
    }

    // Step 2: OFFSET distance 10 exact numeric preservation
    let offset_step = &process.steps[1];
    match &offset_step.operation {
        TypedOperation::Offset { distance, .. } => {
            let d = distance.as_ref().expect("offset distance extracted");
            assert!((d.value - 10.0).abs() <= 1e-12);
            assert_eq!(d.raw, "10");
        }
        other => panic!("expected Offset, got {other:?}"),
    }

    // Step 3: ZOOM filtered non-destructively (still present in steps, excluded from stages)
    let zoom_step = &process.steps[2];
    assert_eq!(zoom_step.lifecycle, StepLifecycle::FilteredNavigation);
    assert!(
        !process
            .stages
            .iter()
            .any(|st| st.step_ids.contains(&zoom_step.step_id))
    );

    // Determinism check: identical inputs produce byte-identical JSON
    let json_a = serde_json::to_string_pretty(&process).expect("serialize a");
    let process_b = reconstruct_process(&transcript, None, &ReconstructOptions::default());
    let json_b = serde_json::to_string_pretty(&process_b).expect("serialize b");
    assert_eq!(json_a, json_b);
}

#[test]
fn tracks_undo_cancelled_errored_and_truncated_steps_without_losing_provenance() {
    let log = "\
Command: CIRCLE
Specify center point for circle or [3P/2P/Ttr (tan tan radius)]: 10,20
Specify radius of circle or [Diameter] <5.0>: D
Specify diameter of circle <10.0>: 25
Command: FILLET
Select first object or [Undo/Polyline/Radius/Trim/Multiple]: R
Specify fillet radius <0.0>: 3.5
Command: U
Command: MIRROR
Specify first point of mirror line: 0,0
Specify second point of mirror line: 0,50
Erase source objects? [Yes/No] <N>: Y
Command: CIRCLE
Specify center point for circle or [3P/2P/Ttr (tan tan radius)]: 5,5
*Cancel*
Command: NOPE
Unknown command \"NOPE\".
Command: PLINE
Specify start point: 0,0
Specify next point or [Arc/Close/Undo]:";

    let transcript = parse_with_default_filter(log);
    let process = reconstruct_process(&transcript, None, &ReconstructOptions::default());

    // CIRCLE with Diameter 25 remains Active
    match &process.steps[0].operation {
        TypedOperation::Circle {
            center,
            radius,
            diameter,
            ..
        } => {
            assert_eq!(center.as_ref().expect("center").raw, "10,20");
            assert!(radius.is_none());
            let d = diameter.as_ref().expect("diameter extracted");
            assert!((d.value - 25.0).abs() <= 1e-12);
        }
        other => panic!("expected Circle, got {other:?}"),
    }
    assert_eq!(process.steps[0].lifecycle, StepLifecycle::Active);

    // FILLET radius 3.5 was reversed by step-003 (U)
    assert_eq!(process.steps[1].lifecycle, StepLifecycle::SupersededByUndo);
    assert_eq!(
        process.steps[1].superseded_by_step_id.as_deref(),
        Some("step-003")
    );
    match &process.steps[1].operation {
        TypedOperation::Fillet { radius, .. } => {
            assert!((radius.as_ref().expect("fillet radius").value - 3.5).abs() <= 1e-12);
        }
        other => panic!("expected Fillet, got {other:?}"),
    }

    // MIRROR parsed erase_source = Some(true)
    match &process.steps[3].operation {
        TypedOperation::Mirror { erase_source, .. } => assert_eq!(*erase_source, Some(true)),
        other => panic!("expected Mirror, got {other:?}"),
    }

    // Cancelled, Errored, Truncated lifecycles preserved
    assert_eq!(process.steps[4].lifecycle, StepLifecycle::Cancelled);
    assert_eq!(process.steps[5].lifecycle, StepLifecycle::ErrorReported);
    assert_eq!(process.steps[6].lifecycle, StepLifecycle::Truncated);
    assert_eq!(process.steps[6].epistemic, EpistemicTag::Unknown);
}

#[test]
fn correlates_with_geometry_scene_and_surfaces_gui_only_and_erased_gaps() {
    let log = "\
Command: LINE
Specify first point: 0,0
Specify next point or [Undo]: 100,0
Specify next point or [Undo]:
Command: CIRCLE
Specify center point for circle or [3P/2P/Ttr (tan tan radius)]: 25.5,40
Specify radius of circle or [Diameter]: 12.5
Command: CIRCLE
Specify center point for circle or [3P/2P/Ttr (tan tan radius)]: 99,99
Specify radius of circle or [Diameter]: 4";

    let transcript = parse_with_default_filter(log);

    // Scene contains the LINE and first CIRCLE, omits second CIRCLE (erased), and has an extra GUI-only ARC.
    let mut scene = GeometrySceneDto::empty("synthetic", None);
    scene.entities.push(EntitySummaryDto {
        handle: Some("10A".to_owned()),
        entity_type: "LINE".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: None,
        center: None,
        start: Some(Point2Dto { x: 0.0, y: 0.0 }),
        end: Some(Point2Dto { x: 100.0, y: 0.0 }),
        radius: None,
        length: Some(100.0),
        area: None,
        text_value: None,
        block_name: None,
    });
    scene.entities.push(EntitySummaryDto {
        handle: Some("10B".to_owned()),
        entity_type: "CIRCLE".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: None,
        center: Some(Point2Dto { x: 25.5, y: 40.0 }),
        start: None,
        end: None,
        radius: Some(12.5),
        length: None,
        area: None,
        text_value: None,
        block_name: None,
    });
    scene.entities.push(EntitySummaryDto {
        handle: Some("10C".to_owned()),
        entity_type: "ARC".to_owned(),
        layer: "GUI_ONLY".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: None,
        center: Some(Point2Dto { x: 10.0, y: 10.0 }),
        start: None,
        end: None,
        radius: Some(5.0),
        length: None,
        area: None,
        text_value: None,
        block_name: None,
    });

    let process = reconstruct_process(&transcript, Some(&scene), &ReconstructOptions::default());
    assert_eq!(
        process.geometry_correlation_status,
        GeometryCorrelationStatus::Correlated
    );
    assert_eq!(process.steps[0].geometry_matches.len(), 1);
    assert_eq!(
        process.steps[0].geometry_matches[0]
            .entity_handle
            .as_deref(),
        Some("10A")
    );
    assert_eq!(process.steps[1].geometry_matches.len(), 1);
    assert_eq!(
        process.steps[1].geometry_matches[0]
            .entity_handle
            .as_deref(),
        Some("10B")
    );
    assert!(process.steps[2].geometry_matches.is_empty());

    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "LOG_STEP_WITHOUT_DXF_MATCH"),
        "erased/unmatched CIRCLE step must be reported"
    );
    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "DXF_ENTITY_WITHOUT_LOG_MATCH"
                && g.entity_handle.as_deref() == Some("10C")),
        "unmatched GUI-only DXF entity must be reported"
    );
}
