//! Regression tests covering modify commands lacking selection handles, ambiguous duplicate
//! DXF candidates, partial LINE matches, UNDO echo mismatches, and equivalent command sequences.

use cadl_analysis::{
    BBox2Dto, EntityGeometryDetailDto, EntitySummaryDto, GeometrySceneDto, Point2Dto, ValueOrigin,
};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_command_log};
use cadl_reconstruct::{
    MatchConfidence, ReconstructOptions, StepLifecycle, StepMatchStatus, TypedOperation,
    reconstruct_process,
};

fn parse_and_reconstruct(
    log_text: &str,
    scene: Option<&GeometrySceneDto>,
) -> cadl_reconstruct::ReconstructedProcessDto {
    let transcript = parse_command_log(
        log_text,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter: FilterConfig::default_navigation_and_system(),
        },
    )
    .into_dto();
    reconstruct_process(&transcript, scene, &ReconstructOptions::default())
}

fn circle_entity(handle: &str, cx: f64, cy: f64, r: f64) -> EntitySummaryDto {
    EntitySummaryDto {
        handle: Some(handle.to_owned()),
        entity_type: "CIRCLE".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: Some(BBox2Dto {
            min_x: cx - r,
            min_y: cy - r,
            max_x: cx + r,
            max_y: cy + r,
        }),
        center: Some(Point2Dto { x: cx, y: cy }),
        start: None,
        end: None,
        radius: Some(r),
        length: Some(2.0 * std::f64::consts::PI * r),
        area: Some(std::f64::consts::PI * r * r),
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

fn line_entity(handle: &str, x1: f64, y1: f64, x2: f64, y2: f64) -> EntitySummaryDto {
    EntitySummaryDto {
        handle: Some(handle.to_owned()),
        entity_type: "LINE".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: Some(BBox2Dto {
            min_x: x1.min(x2),
            min_y: y1.min(y2),
            max_x: x1.max(x2),
            max_y: y1.max(y2),
        }),
        center: None,
        start: Some(Point2Dto { x: x1, y: y1 }),
        end: Some(Point2Dto { x: x2, y: y2 }),
        radius: None,
        length: Some((x2 - x1).hypot(y2 - y1)),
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

#[test]
fn duplicate_identical_circles_are_preserved_as_ambiguous_never_forced() {
    let mut scene = GeometrySceneDto::empty("synthetic", None);
    scene.entities.push(circle_entity("101", 20.0, 20.0, 5.0));
    scene.entities.push(circle_entity("102", 20.0, 20.0, 5.0));

    let log = "Command: CIRCLE\r\nSpecify center point for circle: 20,20\r\nSpecify radius of circle: 5\r\nCommand:\r\n";
    let process = parse_and_reconstruct(log, Some(&scene));

    let step = process
        .steps
        .iter()
        .find(|s| matches!(s.operation, TypedOperation::Circle { .. }))
        .expect("circle step present");
    assert_eq!(step.match_status, StepMatchStatus::Ambiguous);
    assert!(step.geometry_matches.is_empty());
    assert_eq!(step.candidate_matches.len(), 2);
    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "AMBIGUOUS_GEOMETRY_MATCH")
    );
}

#[test]
fn modify_commands_including_extend_are_marked_unverified_without_handles() {
    let scene = GeometrySceneDto::empty("synthetic", None);
    let log = "\
Command: OFFSET\r\nSpecify offset distance: 5\r\nCommand:\r\n\
Command: TRIM\r\nSelect object to trim: \r\nCommand:\r\n\
Command: EXTEND\r\nSelect object to extend: \r\nCommand:\r\n\
Command: FILLET\r\nSelect first object: R\r\nSpecify fillet radius: 3\r\nCommand:\r\n\
Command: COPY\r\nSpecify base point: 0,0\r\nSpecify second point: 10,0\r\nCommand:\r\n";
    let process = parse_and_reconstruct(log, Some(&scene));

    assert!(
        process
            .steps
            .iter()
            .any(|s| matches!(s.operation, TypedOperation::Extend { .. }))
    );
    for step in process
        .steps
        .iter()
        .filter(|s| s.lifecycle == StepLifecycle::Active)
    {
        assert_eq!(
            step.match_status,
            StepMatchStatus::Unverified,
            "modify step {} must remain unverified without selection handles",
            step.step_id
        );
        assert!(step.match_explanation.is_some());
    }
}

#[test]
fn partial_line_chain_reports_partially_matched_status_and_gap() {
    let mut scene = GeometrySceneDto::empty("synthetic", None);
    scene.entities.push(line_entity("A1", 0.0, 0.0, 10.0, 0.0));
    // Second segment (10,0)->(10,10) intentionally absent (simulating TRIM/ERASE).

    let log = "Command: LINE\r\nSpecify first point: 0,0\r\nSpecify next point: 10,0\r\nSpecify next point: 10,10\r\nSpecify next point: \r\nCommand:\r\n";
    let process = parse_and_reconstruct(log, Some(&scene));

    let line_step = process
        .steps
        .iter()
        .find(|s| matches!(s.operation, TypedOperation::Line { .. }))
        .expect("line step present");
    assert_eq!(line_step.match_status, StepMatchStatus::PartiallyMatched);
    assert_eq!(line_step.geometry_matches.len(), 1);
    assert_eq!(
        line_step.geometry_matches[0].match_confidence,
        MatchConfidence::High
    );
    assert!(process.gaps.iter().any(|g| g.code == "PARTIAL_DXF_MATCH"));
}

#[test]
fn undo_echo_mismatch_preserves_both_steps_and_emits_gap() {
    let log = "\
Command: CIRCLE\r\nSpecify center point: 0,0\r\nSpecify radius: 10\r\n\
Command: U\r\nLINE\r\n\
Command:\r\n";
    let process = parse_and_reconstruct(log, None);

    assert!(process.gaps.iter().any(|g| g.code == "UNDO_ECHO_MISMATCH"));
    let circle_step = process
        .steps
        .iter()
        .find(|s| matches!(s.operation, TypedOperation::Circle { .. }))
        .expect("circle step preserved");
    assert_eq!(circle_step.lifecycle, StepLifecycle::Active);
    assert_eq!(circle_step.match_status, StepMatchStatus::Ambiguous);
}

#[test]
fn equivalent_sequences_do_not_force_line_chain_to_match_closed_rect_polyline() {
    // Final DXF contains a single closed LWPOLYLINE rectangle, while log drew 4 separate LINEs.
    let mut scene = GeometrySceneDto::empty("synthetic", None);
    scene.entities.push(EntitySummaryDto {
        handle: Some("R1".to_owned()),
        entity_type: "LWPOLYLINE".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: Some(BBox2Dto {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 20.0,
            max_y: 10.0,
        }),
        center: None,
        start: None,
        end: None,
        radius: None,
        length: Some(60.0),
        area: Some(200.0),
        text_value: None,
        block_name: None,
        closed: Some(true),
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

    let log = "Command: LINE\r\nSpecify first point: 0,0\r\nSpecify next point: 20,0\r\nSpecify next point: 20,10\r\nSpecify next point: 0,10\r\nSpecify next point: C\r\nCommand:\r\n";
    let process = parse_and_reconstruct(log, Some(&scene));

    let line_step = process
        .steps
        .iter()
        .find(|s| matches!(s.operation, TypedOperation::Line { .. }))
        .expect("line step present");
    assert_eq!(line_step.match_status, StepMatchStatus::Unmatched);
    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "DXF_ENTITY_WITHOUT_LOG_MATCH")
    );
}

#[test]
fn chamfer_angle_mode_separates_length_and_angle() {
    let log = "\
Command: CHAMFER\r\n\
Select first line or [Undo/Polyline/Distance/Angle/Trim/mEthod/Multiple]: A\r\n\
Specify chamfer length on the first line <0.0000>: 5\r\n\
Specify chamfer angle from the first line <0>: 30\r\n\
Command:\r\n";
    let process = parse_and_reconstruct(log, None);
    let step = process
        .steps
        .iter()
        .find(|s| matches!(s.operation, TypedOperation::Chamfer { .. }))
        .expect("chamfer step present");
    match &step.operation {
        TypedOperation::Chamfer {
            distances,
            angle_deg,
            options,
        } => {
            assert_eq!(distances.len(), 1);
            assert!((distances[0].value - 5.0).abs() <= 1e-12);
            let ang = angle_deg.as_ref().expect("angle extracted");
            assert!((ang.value - 30.0).abs() <= 1e-12);
            assert!(options.iter().any(|o| o.eq_ignore_ascii_case("angle")));
        }
        other => panic!("expected Chamfer, got {other:?}"),
    }
}

#[test]
fn undo_zero_does_not_default_to_one_or_reverse_prior_step() {
    let log = "\
Command: CIRCLE\r\n\
Specify center point for circle: 0,0\r\n\
Specify radius of circle: 5\r\n\
Command: UNDO\r\n\
Enter the number of operations to undo or [Auto/Control/BEgin/End/Mark/Back] <1>: 0\r\n\
Command:\r\n";
    let process = parse_and_reconstruct(log, None);
    let circle_step = process
        .steps
        .iter()
        .find(|s| matches!(s.operation, TypedOperation::Circle { .. }))
        .expect("circle step present");
    assert_eq!(circle_step.lifecycle, StepLifecycle::Active);

    let undo_step = process
        .steps
        .iter()
        .find(|s| matches!(s.operation, TypedOperation::UndoOrRedo { .. }))
        .expect("undo step present");
    match &undo_step.operation {
        TypedOperation::UndoOrRedo { count, .. } => assert_eq!(*count, None),
        other => panic!("expected UndoOrRedo, got {other:?}"),
    }
    assert!(
        process
            .gaps
            .iter()
            .any(|g| g.code == "UNDO_COUNT_UNSUPPORTED")
    );
}

#[test]
fn accepts_numeric_inputs_for_layer_text_dimension_dimstyle_and_insert() {
    let log = "\
Command: CLAYER\r\n\
Enter new value for CLAYER <\"A\">: 0\r\n\
Command: TEXT\r\n\
Specify start point of text: 10,20\r\n\
Specify height <2.5>: 5\r\n\
Specify rotation angle of text <0>: 0\r\n\
Enter text: 123\r\n\
Enter text:\r\n\
Command: DIMLINEAR\r\n\
Specify first extension line origin or <select object>: 0,0\r\n\
Specify second extension line origin: 100,0\r\n\
Specify dimension line location or [Mtext/Text/Angle/Horizontal/Vertical/Rotated]: T\r\n\
Enter dimension text <100>: 99\r\n\
Specify dimension line location or [Mtext/Text/Angle/Horizontal/Vertical/Rotated]: 50,10\r\n\
Command: -DIMSTYLE\r\n\
Enter a dimension style option [ANnotative/Save/Restore/STatus/Variables/Apply/?] <Restore>: R\r\n\
Enter a dimension style name, [?] or <select dimension>: 25\r\n\
Command: -INSERT\r\n\
Enter block name or [?]: 100\r\n\
Specify insertion point or [Basepoint/Scale/X/Y/Z/Rotate]: 10,20\r\n\
Command:\r\n";
    let process = parse_and_reconstruct(log, None);

    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Layer {
            target_layer: Some(name),
            ..
        } if name == "0"
    )));
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Text {
            text_value: Some(txt),
            ..
        } if txt == "123"
    )));
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Dimension {
            text_override: Some(ov),
            ..
        } if ov == "99"
    )));
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::DimStyle {
            style_name: Some(st),
            ..
        } if st == "25"
    )));
    assert!(process.steps.iter().any(|s| matches!(
        &s.operation,
        TypedOperation::Insert {
            block_name: Some(bn),
            ..
        } if bn == "100"
    )));
}

#[test]
fn arc_3pt_correlation_rejects_complementary_sweep_and_missing_endpoints() {
    let log = "\
Command: ARC\r\n\
Specify start point of arc: 10,0\r\n\
Specify second point of arc: 0,10\r\n\
Specify end point of arc: -10,0\r\n\
Command:\r\n";

    let mut wrong_scene = GeometrySceneDto::empty("synthetic", None);
    // Complementary lower semicircle (180 -> 360 deg).
    wrong_scene.entities.push(EntitySummaryDto {
        handle: Some("A_LOW".to_owned()),
        entity_type: "ARC".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: None,
        center: Some(Point2Dto { x: 0.0, y: 0.0 }),
        start: Some(Point2Dto { x: -10.0, y: 0.0 }),
        end: Some(Point2Dto { x: 10.0, y: 0.0 }),
        radius: Some(10.0),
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
        detail: Some(EntityGeometryDetailDto::ArcAngles {
            start_deg: 180.0,
            end_deg: 360.0,
            ccw: true,
        }),
    });
    // Arc with missing start/end must also not match.
    wrong_scene.entities.push(EntitySummaryDto {
        handle: Some("A_NOEP".to_owned()),
        entity_type: "ARC".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: None,
        center: Some(Point2Dto { x: 0.0, y: 0.0 }),
        start: None,
        end: None,
        radius: Some(10.0),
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
        detail: Some(EntityGeometryDetailDto::ArcAngles {
            start_deg: 0.0,
            end_deg: 180.0,
            ccw: true,
        }),
    });

    let wrong = parse_and_reconstruct(log, Some(&wrong_scene));
    assert_eq!(wrong.steps[0].match_status, StepMatchStatus::Unmatched);

    // Matching upper semicircle (0 -> 180 deg) confirms cleanly.
    let mut good_scene = GeometrySceneDto::empty("synthetic", None);
    good_scene.entities.push(EntitySummaryDto {
        handle: Some("A_UP".to_owned()),
        entity_type: "ARC".to_owned(),
        layer: "0".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: None,
        center: Some(Point2Dto { x: 0.0, y: 0.0 }),
        start: Some(Point2Dto { x: 10.0, y: 0.0 }),
        end: Some(Point2Dto { x: -10.0, y: 0.0 }),
        radius: Some(10.0),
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
        detail: Some(EntityGeometryDetailDto::ArcAngles {
            start_deg: 0.0,
            end_deg: 180.0,
            ccw: true,
        }),
    });
    let good = parse_and_reconstruct(log, Some(&good_scene));
    assert_eq!(good.steps[0].match_status, StepMatchStatus::Confirmed);
    assert_eq!(
        good.steps[0].geometry_matches[0].entity_handle.as_deref(),
        Some("A_UP")
    );
}

#[test]
fn relative_only_entities_without_anchor_are_unverified() {
    let scene = GeometrySceneDto::empty("synthetic", None);
    let log = "\
Command: LINE\r\n\
Specify first point: @10,0\r\n\
Specify next point: @0,10\r\n\
Command: PLINE\r\n\
Specify start point: @10,0\r\n\
Specify next point: @0,10\r\n\
Command: RECTANG\r\n\
Specify first corner point: @10,0\r\n\
Specify other corner point: @20,10\r\n\
Command: ARC\r\n\
Specify start point of arc: @10,0\r\n\
Specify second point of arc: @0,10\r\n\
Specify end point of arc: @-10,0\r\n\
Command: -INSERT\r\n\
Enter block name or [?]: BOLT\r\n\
Specify insertion point: @10,0\r\n\
Command:\r\n";
    let process = parse_and_reconstruct(log, Some(&scene));
    assert_eq!(process.steps.len(), 5);
    for step in &process.steps {
        assert_eq!(
            step.match_status,
            StepMatchStatus::Unverified,
            "relative-only step {} must be Unverified, not {:?}",
            step.step_id,
            step.match_status
        );
    }
}
