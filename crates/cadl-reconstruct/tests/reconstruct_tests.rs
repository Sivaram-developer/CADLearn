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
    assert!(process.autocad_verified);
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

#[test]
fn reconstructs_real_autocad_2027_s01_session_with_typed_operations_and_undo_confirmation() {
    let log = include_str!("../../../tests/fixtures/sessions/s01_autocad2027_2d_plate/session.log");
    let transcript = parse_with_default_filter(log);
    let process = reconstruct_process(&transcript, None, &ReconstructOptions::default());

    assert!(process.autocad_verified);
    assert!(
        !process.gaps.iter().any(|g| g.code == "UNKNOWN_COMMAND"),
        "no unknown command gaps expected on real s01 session: {:?}",
        process.gaps
    );

    // LIMITS 0,0 -> 420,297
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Limits {
            lower_left: Some(ll),
            upper_right: Some(ur),
            ..
        } if ll.raw == "0,0" && ur.raw == "420,297"
    )));

    // UNITS Decimal precision 2, clockwise = false
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Units {
            length_format: Some(lf),
            length_precision: Some(lp),
            clockwise: Some(false),
            ..
        } if lf.raw == "2" && lp.raw == "2"
    )));

    // DIMSTYLE STatus on ISO-25
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::DimStyle {
            action: Some(act),
            style_name: Some(st),
        } if act == "STatus" && st == "ISO-25"
    )));

    // XLINE Horizontal & Vertical through 0,0
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Xline {
            orientation: Some(o),
            through_points,
        } if o == "Hor" && through_points.first().is_some_and(|p| p.raw == "0,0")
    )));
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Xline {
            orientation: Some(o),
            through_points,
        } if o == "Ver" && through_points.first().is_some_and(|p| p.raw == "0,0")
    )));

    // HATCH ANSI31 scale 5 angle 0
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Hatch {
            pattern: Some(p),
            scale: Some(sc),
            angle_deg: Some(ang),
            ..
        } if p == "ANSI31" && (sc.value - 5.0).abs() <= 1e-12 && ang.value.abs() <= 1e-12
    )));

    // CIRCLE at 140,85 radius 5 confirmed undone by AutoCAD's literal 'CIRCLE' echo
    let undone_circle = process
        .steps
        .iter()
        .find(|s| {
            s.lifecycle == StepLifecycle::SupersededByUndo
                && matches!(
                    &s.operation,
                    TypedOperation::Circle { center: Some(c), .. } if c.raw == "140,85"
                )
        })
        .expect("undone CIRCLE step present");
    assert!(
        undone_circle
            .notes
            .iter()
            .any(|n| n.contains("AutoCAD echoed 'CIRCLE'")),
        "expected literal AutoCAD undo confirmation note: {:?}",
        undone_circle.notes
    );

    // Repeated FILLET cancelled cleanly
    assert!(process.steps.iter().any(|s| {
        s.is_repeat
            && s.normalized_command.as_deref() == Some("FILLET")
            && s.lifecycle == StepLifecycle::Cancelled
    }));

    // DIMLINEAR measured text = 160
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Dimension {
            command,
            measured_text: Some(m),
            ..
        } if command == "DIMLINEAR" && m == "160"
    )));
}

#[test]
fn closed_line_correlation_matches_closing_segment() {
    let log = "\
Command: LINE
Specify first point: 0,0
Specify next point or [Undo]: 10,0
Specify next point or [Close/Undo]: 10,10
Specify next point or [Close/Undo]: C
Command:";
    let transcript = parse_with_default_filter(log);

    let mut scene = GeometrySceneDto::empty("synthetic", None);
    for (handle, s, e) in [
        ("L1", (0.0, 0.0), (10.0, 0.0)),
        ("L2", (10.0, 0.0), (10.0, 10.0)),
        ("L3", (10.0, 10.0), (0.0, 0.0)),
    ] {
        scene.entities.push(EntitySummaryDto {
            handle: Some(handle.to_owned()),
            entity_type: "LINE".to_owned(),
            layer: "0".to_owned(),
            origin: ValueOrigin::DxfStored,
            bbox_2d: None,
            center: None,
            start: Some(Point2Dto { x: s.0, y: s.1 }),
            end: Some(Point2Dto { x: e.0, y: e.1 }),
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
        });
    }

    let process = reconstruct_process(&transcript, Some(&scene), &ReconstructOptions::default());
    assert_eq!(process.steps[0].geometry_matches.len(), 3);
    assert!(
        !process
            .gaps
            .iter()
            .any(|g| g.code == "DXF_ENTITY_WITHOUT_LOG_MATCH")
    );
}
