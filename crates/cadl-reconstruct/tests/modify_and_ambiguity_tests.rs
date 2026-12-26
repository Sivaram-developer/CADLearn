//! Regression tests covering modify commands lacking selection handles, ambiguous duplicate
//! DXF candidates, partial LINE matches, UNDO echo mismatches, and equivalent command sequences.

use cadl_analysis::{BBox2Dto, EntitySummaryDto, GeometrySceneDto, Point2Dto, ValueOrigin};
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
