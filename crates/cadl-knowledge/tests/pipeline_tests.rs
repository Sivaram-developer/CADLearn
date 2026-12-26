//! End-to-end pipeline regression tests for `cadl-knowledge`.
//!
//! Covers:
//! - Frame- and scale-normalized DAG invariance + scaffolding snap retention
//! - AutoCAD 2027 `live_qual_02`-style cursor-tracking pick filtering
//! - Motif Grammar + multiple valid construction paths retention
//! - Strict geometric validity vs observed human frequency separation
//! - Pitfall Catalog mining across all mistake categories
//! - Validated human feedback gate (Pending/Rejected ignored, Approved applied, invalid refused)
//! - Order-independent byte-identical KB determinism

use std::collections::{BTreeMap, BTreeSet};

use cadl_analysis::{
    DEFECTS_SCHEMA_ID, DEFECTS_SCHEMA_VERSION, DefectSeverity, DrawingDefectDto, DrawingDefectsDto,
    Point2Dto,
};
use cadl_knowledge::{
    ContextGuardDto, DagEdgeKind, EpistemicClassification, FeedbackActionDto,
    FeedbackApprovalStatus, FeedbackEntryDto, FeedbackLedgerDto, GeometricValidityDto,
    GeometricValidityStatus, MistakeCategory, OperationRole, PriorityScoreBreakdownDto,
    ProvenanceRefDto, RecordedExerciseInput, SequenceOrigin, StepTemplateDto, WorkflowVariantDto,
    canonical_json_pretty, compile_knowledge_base, content_sha256, extract_normalized_dag,
};
use cadl_trace::{
    CanonicalEntityRecordDto, CommandPhase, EntityDeltaDto, HostClrTarget, PromptInteractionKind,
    RecordingStatus, TRACE_EVENT_SCHEMA_ID, TRACE_EVENT_SCHEMA_VERSION, TRACE_MANIFEST_SCHEMA_ID,
    TRACE_MANIFEST_SCHEMA_VERSION, TraceEventEnvelopeDto, TraceEventPayloadDto,
    TraceSessionManifestDto, UcsFrameDto, compute_state_sha256,
};

fn ev(
    session_id: &str,
    seq: u64,
    command_id: Option<u64>,
    nest_depth: u32,
    ucs: Option<UcsFrameDto>,
    payload: TraceEventPayloadDto,
) -> TraceEventEnvelopeDto {
    TraceEventEnvelopeDto {
        schema: TRACE_EVENT_SCHEMA_ID.to_owned(),
        schema_version: TRACE_EVENT_SCHEMA_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        seq,
        command_id,
        nest_depth,
        ucs,
        payload,
    }
}

fn manifest(session_id: &str) -> TraceSessionManifestDto {
    TraceSessionManifestDto {
        schema: TRACE_MANIFEST_SCHEMA_ID.to_owned(),
        schema_version: TRACE_MANIFEST_SCHEMA_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        autocad_release: "26.0s".to_owned(),
        host_clr: HostClrTarget::Net10Windows,
        drawing_name: "exercise.dxf".to_owned(),
        drawing_sha256: "1".repeat(64),
        units_insunits: Some(4),
        keyframe_interval: 25,
        events_file: "events.jsonl".to_owned(),
        paired_log_file: None,
        paired_log_sha256: None,
        paired_dxf_file: None,
        paired_dxf_sha256: None,
        status: RecordingStatus::Completed,
    }
}

fn line_rec(
    handle: &str,
    layer: &str,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
) -> CanonicalEntityRecordDto {
    CanonicalEntityRecordDto {
        handle: handle.to_owned(),
        entity_type: "LINE".to_owned(),
        layer: layer.to_owned(),
        color_aci: None,
        true_color: None,
        linetype: None,
        lineweight: None,
        extrusion: None,
        center: None,
        start: Some(Point2Dto { x: x1, y: y1 }),
        end: Some(Point2Dto { x: x2, y: y2 }),
        radius: None,
        text_value: None,
        block_name: None,
        detail: None,
    }
}

fn xform(p: [f64; 2], scale: f64, tx: f64, ty: f64, angle_deg: f64) -> [f64; 2] {
    let rad = angle_deg.to_radians();
    let (s, c) = rad.sin_cos();
    let x = p[0] * scale;
    let y = p[1] * scale;
    [x * c - y * s + tx, x * s + y * c + ty]
}

struct TwoLineCfg<'a> {
    exercise_id: &'a str,
    session_id: &'a str,
    scale: f64,
    tx: f64,
    ty: f64,
    angle_deg: f64,
    include_keyframe: bool,
    include_hover_jitter: bool,
    second_command: &'a str,
}

fn make_two_line_session(cfg: TwoLineCfg<'_>) -> RecordedExerciseInput {
    let TwoLineCfg {
        exercise_id,
        session_id,
        scale,
        tx,
        ty,
        angle_deg,
        include_keyframe,
        include_hover_jitter,
        second_command,
    } = cfg;
    let p0 = xform([0.0, 0.0], scale, tx, ty, angle_deg);
    let p1 = xform([100.0, 0.0], scale, tx, ty, angle_deg);
    let p2 = xform([100.0, 50.0], scale, tx, ty, angle_deg);

    let rad = angle_deg.to_radians();
    let ucs = UcsFrameDto {
        name: if angle_deg.abs() > 1e-6 {
            Some("ROT".to_owned())
        } else {
            None
        },
        origin: [tx, ty, 0.0],
        x_axis: [rad.cos(), rad.sin(), 0.0],
        y_axis: [-rad.sin(), rad.cos(), 0.0],
    };

    let l1 = line_rec("A1", "0", p0[0], p0[1], p1[0], p1[1]);
    let l2 = line_rec("A2", "0", p1[0], p1[1], p2[0], p2[1]);
    let sysvars = BTreeMap::new();

    let mut seq = 0u64;
    let mut next_seq = || {
        let s = seq;
        seq += 1;
        s
    };

    let mut events = vec![ev(
        session_id,
        next_seq(),
        None,
        0,
        Some(ucs.clone()),
        TraceEventPayloadDto::SessionStart {
            manifest: manifest(session_id),
            initial_sysvars: sysvars.clone(),
        },
    )];

    events.push(ev(
        session_id,
        next_seq(),
        Some(1),
        1,
        Some(ucs.clone()),
        TraceEventPayloadDto::CommandLifecycle {
            phase: CommandPhase::WillStart,
            global_name: "_LINE".to_owned(),
            local_name: None,
            status_note: None,
        },
    ));
    events.push(ev(
        session_id,
        next_seq(),
        Some(1),
        1,
        Some(ucs.clone()),
        TraceEventPayloadDto::PromptInteraction {
            prompt: "point".to_owned(),
            kind: PromptInteractionKind::PickPoint {
                wcs: [p0[0], p0[1], 0.0],
                ucs: [0.0, 0.0, 0.0],
                osmode_active: 16383,
            },
        },
    ));
    if include_hover_jitter {
        // Mirrors AutoCAD 2027 live_qual_02 extra rubber-band hover samples.
        for jitter in [[86.5, 49.8], [87.3, 49.9], [87.3, 49.9]] {
            events.push(ev(
                session_id,
                next_seq(),
                Some(1),
                1,
                Some(ucs.clone()),
                TraceEventPayloadDto::PromptInteraction {
                    prompt: "point".to_owned(),
                    kind: PromptInteractionKind::PickPoint {
                        wcs: [jitter[0], jitter[1], 0.0],
                        ucs: [jitter[0], jitter[1], 0.0],
                        osmode_active: 16383,
                    },
                },
            ));
        }
    }
    events.push(ev(
        session_id,
        next_seq(),
        Some(1),
        1,
        Some(ucs.clone()),
        TraceEventPayloadDto::PromptInteraction {
            prompt: "point".to_owned(),
            kind: PromptInteractionKind::PickPoint {
                wcs: [p1[0], p1[1], 0.0],
                ucs: [100.0 * scale, 0.0, 0.0],
                osmode_active: 16383,
            },
        },
    ));
    events.push(ev(
        session_id,
        next_seq(),
        Some(1),
        1,
        Some(ucs.clone()),
        TraceEventPayloadDto::EntityDelta {
            delta: EntityDeltaDto::Appended {
                handle: "A1".to_owned(),
                after: Box::new(l1.clone()),
            },
        },
    ));
    events.push(ev(
        session_id,
        next_seq(),
        Some(1),
        0,
        Some(ucs.clone()),
        TraceEventPayloadDto::CommandLifecycle {
            phase: CommandPhase::Ended,
            global_name: "_LINE".to_owned(),
            local_name: None,
            status_note: None,
        },
    ));

    // Second command snaps onto A1's endpoint p1!
    events.push(ev(
        session_id,
        next_seq(),
        Some(2),
        1,
        Some(ucs.clone()),
        TraceEventPayloadDto::CommandLifecycle {
            phase: CommandPhase::WillStart,
            global_name: second_command.to_owned(),
            local_name: None,
            status_note: None,
        },
    ));
    events.push(ev(
        session_id,
        next_seq(),
        Some(2),
        1,
        Some(ucs.clone()),
        TraceEventPayloadDto::PromptInteraction {
            prompt: "point".to_owned(),
            kind: PromptInteractionKind::PickPoint {
                wcs: [p1[0], p1[1], 0.0],
                ucs: [100.0 * scale, 0.0, 0.0],
                osmode_active: 16383,
            },
        },
    ));
    events.push(ev(
        session_id,
        next_seq(),
        Some(2),
        1,
        Some(ucs.clone()),
        TraceEventPayloadDto::EntityDelta {
            delta: EntityDeltaDto::Appended {
                handle: "A2".to_owned(),
                after: Box::new(l2.clone()),
            },
        },
    ));
    events.push(ev(
        session_id,
        next_seq(),
        Some(2),
        0,
        Some(ucs.clone()),
        TraceEventPayloadDto::CommandLifecycle {
            phase: CommandPhase::Ended,
            global_name: second_command.to_owned(),
            local_name: None,
            status_note: None,
        },
    ));

    if include_keyframe {
        let mut ents = BTreeMap::new();
        ents.insert("A1".to_owned(), l1);
        ents.insert("A2".to_owned(), l2);
        let sha = compute_state_sha256(&ents, &sysvars).expect("hash");
        events.push(ev(
            session_id,
            next_seq(),
            None,
            0,
            Some(ucs.clone()),
            TraceEventPayloadDto::SceneKeyframe {
                command_count: 2,
                entity_count: 2,
                state_sha256: sha,
                entities: ents,
                sysvars,
            },
        ));
    }

    events.push(ev(
        session_id,
        next_seq(),
        None,
        0,
        Some(ucs),
        TraceEventPayloadDto::SessionEnd {
            final_command_count: 2,
            status: RecordingStatus::Completed,
        },
    ));

    RecordedExerciseInput {
        exercise_id: exercise_id.to_owned(),
        tier: Some("T1".to_owned()),
        source_file_name: "events.jsonl".to_owned(),
        trace_sha256: "2".repeat(64),
        drawing_sha256: Some("3".repeat(64)),
        events,
        defects: None,
    }
}

#[test]
fn dag_normalizes_scale_translation_rotation_and_filters_hover_jitter() {
    let base = make_two_line_session(TwoLineCfg {
        exercise_id: "ex_base",
        session_id: "s_base",
        scale: 1.0,
        tx: 0.0,
        ty: 0.0,
        angle_deg: 0.0,
        include_keyframe: true,
        include_hover_jitter: true,
        second_command: "LINE",
    });
    let xformed = make_two_line_session(TwoLineCfg {
        exercise_id: "ex_rot_scaled",
        session_id: "s_rot",
        scale: 2.5,
        tx: 120.0,
        ty: -45.0,
        angle_deg: 35.0,
        include_keyframe: true,
        include_hover_jitter: false,
        second_command: "LINE",
    });

    let a_base = extract_normalized_dag(&base).expect("base dag");
    let a_rot = extract_normalized_dag(&xformed).expect("rot dag");

    // Hover jitter samples (86.5, 49.8 / 87.3, 49.9) must NOT appear as committed picks.
    assert_eq!(a_base.dag.nodes[0].normalized_picks.len(), 2);

    // SnapsToGeometry edge (node 0 -> node 1 on A1 endpoint) is preserved in both.
    assert!(a_base.dag.edges.iter().any(|e| matches!(
        &e.kind,
        DagEdgeKind::SnapsToGeometry { handle, .. } if handle == "A1"
    )));
    assert!(a_rot.dag.edges.iter().any(|e| matches!(
        &e.kind,
        DagEdgeKind::SnapsToGeometry { handle, .. } if handle == "A1"
    )));

    // Normalized line length ratios and picks match identically despite 2.5x scale + shift + 35° rotation!
    assert_eq!(
        a_base.dag.nodes[0].normalized_params["length_ratio"],
        a_rot.dag.nodes[0].normalized_params["length_ratio"]
    );
    assert_eq!(
        a_base.dag.nodes[0].normalized_picks,
        a_rot.dag.nodes[0].normalized_picks
    );
    assert_eq!(
        a_base.dag.aspect_ratio_bucket,
        a_rot.dag.aspect_ratio_bucket
    );
}

#[test]
fn mines_multiple_valid_paths_separates_validity_from_frequency_and_is_order_independent() {
    // Same final 2-LINE geometry signature constructed two ways:
    // - Path 1 (high support=2, NO keyframes -> Unverified!)
    // - Path 2 (low support=1, WITH verified keyframe -> GeometricallyValid!)
    let u1 = make_two_line_session(TwoLineCfg {
        exercise_id: "ex_1",
        session_id: "s_1",
        scale: 1.0,
        tx: 0.0,
        ty: 0.0,
        angle_deg: 0.0,
        include_keyframe: false,
        include_hover_jitter: false,
        second_command: "LINE",
    });
    let u2 = make_two_line_session(TwoLineCfg {
        exercise_id: "ex_2",
        session_id: "s_2",
        scale: 1.0,
        tx: 0.0,
        ty: 0.0,
        angle_deg: 0.0,
        include_keyframe: false,
        include_hover_jitter: false,
        second_command: "LINE",
    });
    let v1 = make_two_line_session(TwoLineCfg {
        exercise_id: "ex_3",
        session_id: "s_3",
        scale: 1.0,
        tx: 0.0,
        ty: 0.0,
        angle_deg: 0.0,
        include_keyframe: true,
        include_hover_jitter: false,
        second_command: "PLINE",
    });

    let kb_a = compile_knowledge_base(&[u1.clone(), u2.clone(), v1.clone()], None).expect("kb a");
    let kb_b = compile_knowledge_base(&[v1, u2, u1], None).expect("kb b");

    // Order-independent byte-identical serialization!
    assert_eq!(
        canonical_json_pretty(&kb_a).expect("json a"),
        canonical_json_pretty(&kb_b).expect("json b")
    );
    assert_eq!(
        content_sha256(&kb_a).expect("sha a"),
        content_sha256(&kb_b).expect("sha b")
    );

    assert_eq!(kb_a.motifs.len(), 1);
    let motif = kb_a.motifs.values().next().expect("one motif");
    assert_eq!(motif.workflows.len(), 2, "must retain both distinct paths");
    assert_eq!(kb_a.motif_grammar.len(), 2);

    let line_line = motif
        .workflows
        .iter()
        .find(|w| w.label == "LINE -> LINE")
        .expect("LINE -> LINE");
    let line_pline = motif
        .workflows
        .iter()
        .find(|w| w.label == "LINE -> PLINE")
        .expect("LINE -> PLINE");

    // Higher frequency does NOT upgrade Unverified to GeometricallyValid!
    assert_eq!(line_line.observed_frequency.support_count, 2);
    assert_eq!(
        line_line.validity.status,
        GeometricValidityStatus::Unverified
    );
    assert_eq!(line_pline.observed_frequency.support_count, 1);
    assert_eq!(
        line_pline.validity.status,
        GeometricValidityStatus::GeometricallyValid
    );
}

#[test]
fn mines_pitfall_catalog_and_enforces_feedback_validation_gate() {
    let sid = "s_pit";
    let l1 = line_rec("B1", "0", 0.0, 0.0, 40.0, 0.0);
    let l1_moved = line_rec("B1", "OUTLINE", 0.0, 0.0, 40.0, 0.0);
    let events = vec![
        ev(
            sid,
            0,
            None,
            0,
            None,
            TraceEventPayloadDto::SessionStart {
                manifest: manifest(sid),
                initial_sysvars: BTreeMap::new(),
            },
        ),
        // Cancelled FILLET -> immediately retried active FILLET (zero delta too).
        ev(
            sid,
            1,
            Some(1),
            1,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::WillStart,
                global_name: "FILLET".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        ev(
            sid,
            2,
            Some(1),
            0,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::Cancelled,
                global_name: "FILLET".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        ev(
            sid,
            3,
            Some(2),
            1,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::WillStart,
                global_name: "FILLET".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        ev(
            sid,
            4,
            Some(2),
            0,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::Ended,
                global_name: "FILLET".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        // LINE created on layer 0 then patched to OUTLINE.
        ev(
            sid,
            5,
            Some(3),
            1,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::WillStart,
                global_name: "LINE".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        ev(
            sid,
            6,
            Some(3),
            1,
            None,
            TraceEventPayloadDto::EntityDelta {
                delta: EntityDeltaDto::Appended {
                    handle: "B1".to_owned(),
                    after: Box::new(l1.clone()),
                },
            },
        ),
        ev(
            sid,
            7,
            Some(3),
            0,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::Ended,
                global_name: "LINE".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        ev(
            sid,
            8,
            Some(4),
            1,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::WillStart,
                global_name: "CHPROP".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        ev(
            sid,
            9,
            Some(4),
            1,
            None,
            TraceEventPayloadDto::EntityDelta {
                delta: EntityDeltaDto::Modified {
                    handle: "B1".to_owned(),
                    before: Box::new(l1),
                    after: Box::new(l1_moved),
                },
            },
        ),
        ev(
            sid,
            10,
            Some(4),
            0,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::Ended,
                global_name: "CHPROP".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        // UNDO reversing CHPROP.
        ev(
            sid,
            11,
            Some(5),
            1,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::WillStart,
                global_name: "U".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        ev(
            sid,
            12,
            Some(5),
            0,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::Ended,
                global_name: "U".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        ev(
            sid,
            13,
            None,
            0,
            None,
            TraceEventPayloadDto::SessionEnd {
                final_command_count: 5,
                status: RecordingStatus::Completed,
            },
        ),
    ];

    let defects = DrawingDefectsDto {
        schema: DEFECTS_SCHEMA_ID.to_owned(),
        schema_version: DEFECTS_SCHEMA_VERSION.to_owned(),
        drawing_diag: 40.0,
        defects: vec![DrawingDefectDto {
            code: "OPEN_CONTOUR_MICRO_GAP".to_owned(),
            severity: DefectSeverity::Warning,
            epistemic: "established_geometry".to_owned(),
            message: "Micro-gap detected at corner".to_owned(),
            entity_indices: vec![0],
            entity_handles: vec!["B1".to_owned()],
            location: Some(Point2Dto { x: 40.0, y: 0.0 }),
            measured_value: Some(0.05),
            expected_value: Some(0.0),
        }],
        defect_counts: BTreeMap::from([("OPEN_CONTOUR_MICRO_GAP".to_owned(), 1)]),
    };

    let ex = RecordedExerciseInput {
        exercise_id: "ex_pitfalls".to_owned(),
        tier: Some("T6".to_owned()),
        source_file_name: "events.jsonl".to_owned(),
        trace_sha256: "4".repeat(64),
        drawing_sha256: Some("5".repeat(64)),
        events,
        defects: Some(defects),
    };

    let base_kb = compile_knowledge_base(std::slice::from_ref(&ex), None).expect("base kb");
    let cats: BTreeSet<MistakeCategory> = base_kb.pitfalls.values().map(|p| p.category).collect();
    assert!(cats.contains(&MistakeCategory::ImmediateCancelRetry));
    assert!(cats.contains(&MistakeCategory::ZeroDeltaCommand));
    assert!(cats.contains(&MistakeCategory::PropertyPatchup));
    assert!(cats.contains(&MistakeCategory::UndoAndReconstruct));
    assert!(cats.contains(&MistakeCategory::DraftingDefectObserved));

    let motif_id = base_kb.motifs.keys().next().expect("motif").clone();
    let variant_id = base_kb.motifs[&motif_id].workflows[0].variant_id.clone();

    // Pending feedback must NOT mutate KB; Approved feedback DOES mutate deterministically.
    let ledger = FeedbackLedgerDto {
        schema: "cadl.knowledge.feedback".to_owned(),
        schema_version: "1.0.0".to_owned(),
        entries: vec![
            FeedbackEntryDto {
                feedback_id: "fb-pending".to_owned(),
                author_role: "reviewer".to_owned(),
                approval_status: FeedbackApprovalStatus::Pending,
                rationale: "Needs review before applying".to_owned(),
                provenance: None,
                action: FeedbackActionDto::AdjustDefectThreshold {
                    defect_code: "OPEN_CONTOUR_MICRO_GAP".to_owned(),
                    value: 99.0,
                },
            },
            FeedbackEntryDto {
                feedback_id: "fb-approve-thresh".to_owned(),
                author_role: "instructor".to_owned(),
                approval_status: FeedbackApprovalStatus::Approved,
                rationale: "Calibrated micro-gap tolerance".to_owned(),
                provenance: None,
                action: FeedbackActionDto::AdjustDefectThreshold {
                    defect_code: "OPEN_CONTOUR_MICRO_GAP".to_owned(),
                    value: 0.25,
                },
            },
            FeedbackEntryDto {
                feedback_id: "fb-approve-guard".to_owned(),
                author_role: "instructor".to_owned(),
                approval_status: FeedbackApprovalStatus::Approved,
                rationale: "Add layer precondition guard".to_owned(),
                provenance: None,
                action: FeedbackActionDto::AddContextGuard {
                    motif_id: motif_id.clone(),
                    variant_id: variant_id.clone(),
                    guard: ContextGuardDto {
                        predicate: "target_layer".to_owned(),
                        expected: "OUTLINE".to_owned(),
                    },
                },
            },
            FeedbackEntryDto {
                feedback_id: "fb-approve-alt".to_owned(),
                author_role: "instructor".to_owned(),
                approval_status: FeedbackApprovalStatus::Approved,
                rationale: "Document direct alternate path".to_owned(),
                provenance: Some(ProvenanceRefDto {
                    session_id: sid.to_owned(),
                    exercise_id: "ex_pitfalls".to_owned(),
                    tier: Some("T6".to_owned()),
                    source_file_name: "events.jsonl".to_owned(),
                    trace_sha256: "4".repeat(64),
                    drawing_sha256: Some("5".repeat(64)),
                    seq_start: 0,
                    seq_end: 13,
                    command_ids: vec![3],
                    handles: vec!["B1".to_owned()],
                    epistemic: EpistemicClassification::ObservedTrace,
                    sequence_origin: SequenceOrigin::RecordedHumanTrace,
                }),
                action: FeedbackActionDto::RegisterAlternativeVariant {
                    motif_id: motif_id.clone(),
                    variant: WorkflowVariantDto {
                        variant_id: "alt_pline_direct".to_owned(),
                        label: "Set CLAYER first -> PLINE".to_owned(),
                        step_templates: vec![StepTemplateDto {
                            step_order: 0,
                            role: OperationRole::ConfigureLayer,
                            canonical_command: "CLAYER".to_owned(),
                            parameter_slots: vec!["OUTLINE".to_owned()],
                            bindings: Vec::new(),
                        }],
                        context_guards: Vec::new(),
                        validity: GeometricValidityDto {
                            status: GeometricValidityStatus::Unverified,
                            evidence_basis: "instructor_adjudicated_pending_replay".to_owned(),
                            notes: Vec::new(),
                        },
                        observed_frequency: cadl_knowledge::ObservedFrequencyDto {
                            support_count: 0,
                            total_matching_exercises: 1,
                            session_ids: BTreeSet::new(),
                        },
                        priority_breakdown: PriorityScoreBreakdownDto::compute(0, 950, 100),
                        epistemic: EpistemicClassification::Inferred,
                        sequence_origin: SequenceOrigin::AdjudicatedHumanRule,
                        provenance: Vec::new(),
                    },
                },
            },
        ],
    };

    let updated =
        compile_knowledge_base(std::slice::from_ref(&ex), Some(&ledger)).expect("updated kb");
    assert_eq!(updated.defect_thresholds["OPEN_CONTOUR_MICRO_GAP"], 0.25);
    assert!(
        !updated
            .applied_feedback_ids
            .contains(&"fb-pending".to_owned())
    );
    assert_eq!(updated.applied_feedback_ids.len(), 3);
    assert!(updated.diagnostics.iter().any(|d| d.contains("fb-pending")));
    assert_eq!(updated.motifs[&motif_id].workflows.len(), 2);

    // Approved entry pointing to missing motif MUST fail validation loudly.
    let bad_target = FeedbackLedgerDto {
        schema: "cadl.knowledge.feedback".to_owned(),
        schema_version: "1.0.0".to_owned(),
        entries: vec![FeedbackEntryDto {
            feedback_id: "fb-missing".to_owned(),
            author_role: "instructor".to_owned(),
            approval_status: FeedbackApprovalStatus::Approved,
            rationale: "typo".to_owned(),
            provenance: None,
            action: FeedbackActionDto::AdjustVariantPriority {
                motif_id: "does_not_exist".to_owned(),
                variant_id: "v".to_owned(),
                delta_milli: 100,
            },
        }],
    };
    assert_eq!(
        compile_knowledge_base(&[ex], Some(&bad_target))
            .expect_err("missing target rejected")
            .code(),
        "KNOWLEDGE_FEEDBACK_INVALID"
    );
}
