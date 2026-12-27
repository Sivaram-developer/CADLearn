//! Real AutoCAD 2027 headless execution qualification harness (`#[ignore]` in offline CI).
//!
//! Run explicitly with:
//! `cargo test -p cadl-cli --test headless_plan_qual -- --ignored --nocapture`
//!
//! Strictly validates the boundary between `cadl-planner` (pure Rust, simulator equivalence) and
//! `accoreconsole.exe` + `Cadl.Autocad.Core.dll` (`execute_plan_steps`, real AutoCAD equivalence).

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use cadl_analysis::{
    BBox2Dto, CivKitDxfAnalyzer, DxfAnalyzer, EntityGeometryDetailDto, EntitySummaryDto,
    GEOMETRY_SCENE_SCHEMA_ID, GEOMETRY_SCENE_SCHEMA_VERSION, GeometrySceneDto, LayerSummaryDto,
    Point2Dto, UnitsStatusDto, ValueOrigin, VertexBulgeDto,
};
use cadl_bridge::{
    AccoreSupervisor, BridgeError, HeadlessOperation, PlanCommandStepDto, ProcessAccoreExecutor,
    ReceiptStatus, RunJobRequest,
};
use cadl_ingest::{IngestOptions, ingest_dxf_file, sha256_hex};
use cadl_knowledge::{
    EpistemicClassification, GeometricValidityDto, GeometricValidityStatus, KnowledgeBaseDto,
    MistakeCategory, MotifDto, ObservedFrequencyDto, OperationRole, PitfallCatalogEntryDto,
    PriorityScoreBreakdownDto, ProvenanceRefDto, SequenceOrigin, StepTemplateDto,
    TargetFeatureSignatureDto, WorkflowVariantDto,
};
use cadl_planner::{
    CandidatePlanDto, PlanOptions, PlannedOpParams, SimEntity, plan_construction,
    validate_plan_against_scene,
};
use cadl_reconstruct::EpistemicTag;

const ACCORE_DEFAULT: &str = r"C:\Program Files\Autodesk\AutoCAD 2027\accoreconsole.exe";

fn worker_dll_path() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let p_qual = root.join(
        "integrations/autocad/Cadl.Autocad.Core/bin_qual_exec/Release/net10.0-windows/Cadl.Autocad.Core.dll",
    );
    if p_qual.is_file() {
        p_qual
    } else {
        root.join(
            "integrations/autocad/Cadl.Autocad.Core/bin/x64/Release/net10.0-windows/Cadl.Autocad.Core.dll",
        )
    }
}

fn minimal_blank_dxf() -> &'static str {
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n"
}

fn rounded_rect_scene(w: f64, h: f64, r: f64) -> GeometrySceneDto {
    let bulge = (PI / 8.0).tan();
    let vertices = vec![
        VertexBulgeDto {
            x: r,
            y: 0.0,
            bulge: 0.0,
        },
        VertexBulgeDto {
            x: w - r,
            y: 0.0,
            bulge,
        },
        VertexBulgeDto {
            x: w,
            y: r,
            bulge: 0.0,
        },
        VertexBulgeDto {
            x: w,
            y: h - r,
            bulge,
        },
        VertexBulgeDto {
            x: w - r,
            y: h,
            bulge: 0.0,
        },
        VertexBulgeDto { x: r, y: h, bulge },
        VertexBulgeDto {
            x: 0.0,
            y: h - r,
            bulge: 0.0,
        },
        VertexBulgeDto {
            x: 0.0,
            y: r,
            bulge,
        },
    ];
    GeometrySceneDto {
        schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
        schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
        backend: "target".to_owned(),
        source: None,
        acadver: Some("AC1032".to_owned()),
        dimlfac: Some(1.0),
        units: UnitsStatusDto::Known {
            insunits_code: 4,
            unit_name: "millimeters".to_owned(),
        },
        layers: vec![LayerSummaryDto {
            name: "0".to_owned(),
            entity_count: 1,
            off: Some(false),
            frozen: Some(false),
            color_raw: None,
            linetype: None,
            lineweight: None,
        }],
        entities: vec![EntitySummaryDto {
            handle: Some("100".to_owned()),
            entity_type: "LWPOLYLINE".to_owned(),
            layer: "0".to_owned(),
            origin: ValueOrigin::DxfStored,
            bbox_2d: Some(BBox2Dto {
                min_x: 0.0,
                min_y: 0.0,
                max_x: w,
                max_y: h,
            }),
            center: None,
            start: Some(Point2Dto { x: r, y: 0.0 }),
            end: Some(Point2Dto { x: r, y: 0.0 }),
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
            detail: Some(EntityGeometryDetailDto::Polyline {
                vertices,
                closed: true,
                elevation: 0.0,
                source: "lwpolyline".to_owned(),
            }),
        }],
        blocks: Vec::new(),
        unsupported_entities: BTreeMap::new(),
        diagnostics: Vec::new(),
    }
}

fn kb_with_fillet_motif() -> KnowledgeBaseDto {
    let mut kb = KnowledgeBaseDto::empty();
    let prov = ProvenanceRefDto {
        session_id: "sess_kb_qual".to_owned(),
        exercise_id: "t2_01_rounded_plate".to_owned(),
        tier: Some("T2".to_owned()),
        source_file_name: "events.jsonl".to_owned(),
        trace_sha256: "a".repeat(64),
        drawing_sha256: Some("b".repeat(64)),
        seq_start: 0,
        seq_end: 10,
        command_ids: vec![1, 2],
        handles: vec!["100".to_owned()],
        epistemic: EpistemicClassification::ObservedTrace,
        sequence_origin: SequenceOrigin::RecordedHumanTrace,
    };
    kb.source_exercise_ids
        .push("t2_01_rounded_plate".to_owned());
    kb.source_trace_digests
        .insert("t2_01_rounded_plate".to_owned(), "a".repeat(64));
    let pitfall = PitfallCatalogEntryDto {
        pitfall_id: "cancel_retry_fillet".to_owned(),
        category: MistakeCategory::ImmediateCancelRetry,
        title: "FILLET cancelled before setting radius".to_owned(),
        trigger_signature: "FILLET".to_owned(),
        drafting_mistake: "Invoked FILLET with radius 0.".to_owned(),
        consequence: "Corner stays sharp.".to_owned(),
        recovery_operations: vec!["CANCEL".to_owned(), "FILLET(R)".to_owned()],
        preventive_guidance: "Set Radius before selecting edges.".to_owned(),
        observed_support_count: 1,
        epistemic: EpistemicClassification::ObservedTrace,
        sequence_origin: SequenceOrigin::RecordedHumanTrace,
        provenance: vec![prov.clone()],
    };
    kb.pitfalls.insert(pitfall.pitfall_id.clone(), pitfall);
    let motif = MotifDto {
        motif_id: "motif_rounded_plate".to_owned(),
        title: "Rounded Rectangular Plate".to_owned(),
        target_signature: TargetFeatureSignatureDto {
            entity_counts: BTreeMap::from([("LWPOLYLINE".to_owned(), 1)]),
            relation_counts: BTreeMap::from([("tangent_fillet".to_owned(), 4)]),
            aspect_ratio_bucket: "wide".to_owned(),
            symmetry_order: 2,
            uses_rotated_ucs: false,
            has_fillet: true,
            has_chamfer: false,
            has_trim: false,
            has_offset: false,
            has_array: false,
            has_hatch: false,
            has_dimension: false,
            is_closed_profile: true,
        },
        workflows: vec![WorkflowVariantDto {
            variant_id: "v_rectang_fillet".to_owned(),
            label: "RECTANG -> FILLET Polyline".to_owned(),
            step_templates: vec![
                StepTemplateDto {
                    step_order: 0,
                    role: OperationRole::CreatePrimitive,
                    canonical_command: "RECTANG".to_owned(),
                    parameter_slots: vec!["corner0".to_owned(), "corner1".to_owned()],
                    bindings: Vec::new(),
                },
                StepTemplateDto {
                    step_order: 1,
                    role: OperationRole::ModifyFillet,
                    canonical_command: "FILLET".to_owned(),
                    parameter_slots: vec!["Polyline".to_owned(), "R".to_owned()],
                    bindings: Vec::new(),
                },
            ],
            context_guards: Vec::new(),
            validity: GeometricValidityDto {
                status: GeometricValidityStatus::GeometricallyValid,
                evidence_basis: "live_trace_keyframe_verified".to_owned(),
                notes: Vec::new(),
            },
            observed_frequency: ObservedFrequencyDto {
                support_count: 1,
                total_matching_exercises: 1,
                session_ids: BTreeSet::from(["sess_kb_qual".to_owned()]),
            },
            priority_breakdown: PriorityScoreBreakdownDto::compute(1000, 900, 0),
            epistemic: EpistemicClassification::Inferred,
            sequence_origin: SequenceOrigin::InferredGeneralization,
            provenance: vec![prov.clone()],
        }],
        linked_pitfall_ids: vec!["cancel_retry_fillet".to_owned()],
        epistemic: EpistemicClassification::Inferred,
        provenance: vec![prov],
    };
    kb.motifs.insert(motif.motif_id.clone(), motif);
    kb
}

fn lower_plan_to_steps(plan: &CandidatePlanDto) -> Vec<PlanCommandStepDto> {
    plan.steps
        .iter()
        .map(|op| {
            let sid = format!("step-{:03}", op.op_index + 1);
            let inputs = match &op.params {
                PlannedOpParams::SetUcs { origin, angle_deg } => vec![
                    "mode=origin".to_owned(),
                    format!("origin={},{}", origin.x, origin.y),
                    format!("angle_deg={angle_deg}"),
                ],
                PlannedOpParams::ResetUcsWorld => vec!["mode=world".to_owned()],
                PlannedOpParams::Line { start, end } => vec![
                    format!("layer={}", op.layer),
                    format!("start={},{}", start.x, start.y),
                    format!("end={},{}", end.x, end.y),
                ],
                PlannedOpParams::Rectang { corner0, corner1 } => vec![
                    format!("layer={}", op.layer),
                    format!("corner0={},{}", corner0.x, corner0.y),
                    format!("corner1={},{}", corner1.x, corner1.y),
                ],
                PlannedOpParams::Polyline { vertices, closed } => {
                    let encoded = vertices
                        .iter()
                        .map(|v| format!("{},{},{}", v.x, v.y, v.bulge))
                        .collect::<Vec<_>>()
                        .join(";");
                    vec![
                        format!("layer={}", op.layer),
                        format!("closed={closed}"),
                        format!("vertices={encoded}"),
                    ]
                }
                PlannedOpParams::Circle { center, radius } => vec![
                    format!("layer={}", op.layer),
                    format!("center={},{}", center.x, center.y),
                    format!("radius={radius}"),
                ],
                PlannedOpParams::Arc {
                    center,
                    radius,
                    start_deg,
                    end_deg,
                } => vec![
                    format!("layer={}", op.layer),
                    format!("center={},{}", center.x, center.y),
                    format!("radius={radius}"),
                    format!("start_deg={start_deg}"),
                    format!("end_deg={end_deg}"),
                ],
                PlannedOpParams::Fillet {
                    target_op_indices,
                    radius,
                    ..
                } => {
                    let t = target_op_indices[0] + 1;
                    vec![format!("target=step-{t:03}"), format!("radius={radius}")]
                }
                PlannedOpParams::PolarArray {
                    source_op_index,
                    center,
                    count,
                    step_deg,
                } => vec![
                    format!("source=step-{:03}", source_op_index + 1),
                    format!("center={},{}", center.x, center.y),
                    format!("count={count}"),
                    format!("step_deg={step_deg}"),
                ],
                PlannedOpParams::Hatch {
                    pattern_name,
                    boundary_op_indices,
                    ..
                } => {
                    let b = boundary_op_indices[0] + 1;
                    vec![
                        format!("layer={}", op.layer),
                        format!("pattern={}", pattern_name.as_deref().unwrap_or("ANSI31")),
                        format!("boundary=step-{b:03}"),
                    ]
                }
                PlannedOpParams::Dimension {
                    first_point,
                    second_point,
                    ..
                } => {
                    let fp = first_point.unwrap_or(Point2Dto { x: 0.0, y: 0.0 });
                    let sp = second_point.unwrap_or(Point2Dto { x: 10.0, y: 0.0 });
                    vec![
                        format!("layer={}", op.layer),
                        format!("p1={},{}", fp.x, fp.y),
                        format!("p2={},{}", sp.x, sp.y),
                    ]
                }
                other => panic!("unexpected plan op in qual harness: {other:?}"),
            };
            PlanCommandStepDto {
                step_id: sid,
                global_command: format!("_{}", op.command),
                inputs,
            }
        })
        .collect()
}

fn scene_to_sim_entities(scene: &GeometrySceneDto) -> Vec<SimEntity> {
    let mut out = Vec::new();
    for (idx, e) in scene.entities.iter().enumerate() {
        match e.entity_type.as_str() {
            "LINE" => {
                if let (Some(start), Some(end)) = (e.start, e.end) {
                    out.push(SimEntity::Line {
                        op_index: idx,
                        layer: e.layer.clone(),
                        start,
                        end,
                    });
                }
            }
            "CIRCLE" => {
                if let (Some(center), Some(radius)) = (e.center, e.radius) {
                    out.push(SimEntity::Circle {
                        op_index: idx,
                        layer: e.layer.clone(),
                        center,
                        radius,
                    });
                }
            }
            "ARC" => {
                if let (Some(center), Some(radius)) = (e.center, e.radius) {
                    let (start_deg, end_deg) = match &e.detail {
                        Some(EntityGeometryDetailDto::ArcAngles {
                            start_deg, end_deg, ..
                        }) => (*start_deg, *end_deg),
                        _ => (0.0, 0.0),
                    };
                    out.push(SimEntity::Arc {
                        op_index: idx,
                        layer: e.layer.clone(),
                        center,
                        radius,
                        start_deg,
                        end_deg,
                    });
                }
            }
            "LWPOLYLINE" | "POLYLINE" => {
                if let Some(EntityGeometryDetailDto::Polyline {
                    vertices, closed, ..
                }) = &e.detail
                {
                    out.push(SimEntity::Polyline {
                        op_index: idx,
                        layer: e.layer.clone(),
                        vertices: vertices.clone(),
                        closed: *closed,
                    });
                }
            }
            "HATCH" => {
                let pattern_name = match &e.detail {
                    Some(EntityGeometryDetailDto::HatchLoops { pattern_name, .. }) => {
                        Some(pattern_name.clone())
                    }
                    _ => None,
                };
                let anchor = e
                    .bbox_2d
                    .map(|b| Point2Dto {
                        x: (b.min_x + b.max_x) * 0.5,
                        y: (b.min_y + b.max_y) * 0.5,
                    })
                    .unwrap_or(Point2Dto { x: 0.0, y: 0.0 });
                out.push(SimEntity::Hatch {
                    op_index: idx,
                    layer: e.layer.clone(),
                    pattern_name,
                    anchor,
                });
            }
            "DIMENSION" => {
                let (fp, sp, meas) = match &e.detail {
                    Some(EntityGeometryDetailDto::DimensionAnchors {
                        first_point,
                        second_point,
                        measurement,
                        ..
                    }) => (Some(*first_point), Some(*second_point), *measurement),
                    _ => (e.start, e.end, None),
                };
                out.push(SimEntity::Dimension {
                    op_index: idx,
                    layer: e.layer.clone(),
                    first_point: fp,
                    second_point: sp,
                    measurement: meas,
                });
            }
            _ => {}
        }
    }
    out
}

fn reopen_and_analyze_dxf(
    sup: &AccoreSupervisor,
    exec: &ProcessAccoreExecutor,
    job_id: &str,
    dxf_path: &Path,
) -> (GeometrySceneDto, GeometrySceneDto) {
    // 1. Reopen inside real AutoCAD 2027 accoreconsole.exe (extract_scene).
    let (extract_dir, extract_receipt) = sup
        .run_job(
            &RunJobRequest {
                job_id: job_id.to_owned(),
                source_drawing: dxf_path.to_path_buf(),
                operation: HeadlessOperation::ExtractScene,
                output_file_name: "reopened_scene.json".to_owned(),
                timeout_secs: 60,
                steps: Vec::new(),
            },
            exec,
        )
        .expect("extract_scene succeeds on executed DXF");
    assert_eq!(extract_receipt.status, ReceiptStatus::Done);
    assert_eq!(
        extract_receipt.dbmod, 0,
        "extract_scene must stay read-only"
    );
    let raw_scene =
        fs::read_to_string(extract_dir.path().join("reopened_scene.json")).expect("read scene");
    let accore_scene = GeometrySceneDto::from_json_str(&raw_scene).expect("valid extracted scene");

    // 2. Parse independently via CivKitDxfAnalyzer.
    let ingested =
        ingest_dxf_file(dxf_path, &IngestOptions::default()).expect("ingest executed dxf");
    let civkit_scene = CivKitDxfAnalyzer::default()
        .analyze(&ingested)
        .expect("civkit analyze executed dxf");
    (accore_scene, civkit_scene)
}

#[test]
#[ignore = "requires local AutoCAD 2027 accoreconsole.exe"]
fn qualify_autocad_2027_headless_plan_execution() {
    let accore = PathBuf::from(ACCORE_DEFAULT);
    assert!(accore.is_file(), "AutoCAD 2027 accoreconsole.exe missing");
    let dll = worker_dll_path();
    assert!(
        dll.is_file(),
        "Cadl.Autocad.Core.dll missing: {}",
        dll.display()
    );

    let qual = AccoreSupervisor::qualify_runtime(&accore, &dll).expect("qualify runtime");
    assert!(qual.qualified, "runtime not qualified: {:?}", qual.reason);
    println!(
        "QUAL_RUNTIME host_clr={:?} worker_clr={:?} dll_sha={}",
        qual.host_clr, qual.worker_clr, qual.worker_dll_sha256
    );

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s01_path = root.join("tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    let s01_sha_before = sha256_hex(&fs::read(&s01_path).expect("read s01"));

    let work_root = env::temp_dir().join(format!("cadl_exec_qual_{}", std::process::id()));
    let _ = fs::remove_dir_all(&work_root);
    fs::create_dir_all(&work_root).expect("create work_root");

    let blank_path = work_root.join("blank_source.dxf");
    fs::write(&blank_path, minimal_blank_dxf()).expect("write blank dxf");
    let blank_sha_before = sha256_hex(&fs::read(&blank_path).expect("read blank"));

    let sup = AccoreSupervisor::from_qualification(work_root.clone(), qual.clone())
        .expect("create supervisor");
    let exec = ProcessAccoreExecutor {
        accore_executable: accore.clone(),
    };

    // ------------------------------------------------------------------
    // 1. KB-aligned structural-peel plan (RECTANG -> FILLET Polyline)
    // ------------------------------------------------------------------
    let target_plate = rounded_rect_scene(160.0, 100.0, 10.0);
    let kb = kb_with_fillet_motif();
    let plan_set = plan_construction(&target_plate, &kb, &PlanOptions::default());
    assert!(plan_set.multiple_valid_plans_available);

    let peel_plan = plan_set
        .plans
        .iter()
        .find(|p| p.plan_id == "plan_structural_peel")
        .expect("structural peel plan");
    assert_eq!(
        peel_plan.kb_motif_id.as_deref(),
        Some("motif_rounded_plate")
    );
    assert!(peel_plan.validation.exact_match, "sim2d exact match");

    let (peel_dir, peel_receipt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "exec_01_peel".to_owned(),
                source_drawing: blank_path.clone(),
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "executed.dxf".to_owned(),
                timeout_secs: 60,
                steps: lower_plan_to_steps(peel_plan),
            },
            &exec,
        )
        .expect("exec_01_peel completes");
    assert_eq!(peel_receipt.status, ReceiptStatus::Done);
    assert!(peel_receipt.step_deltas_file.is_some());
    assert!(!peel_dir.path().join("job.transition.lock").exists());
    let peel_dxf = peel_dir.path().join("executed.dxf");
    let (peel_accore, peel_civkit) =
        reopen_and_analyze_dxf(&sup, &exec, "reopen_01_peel", &peel_dxf);
    let peel_diff_accore = validate_plan_against_scene(
        &target_plate,
        &peel_plan.steps,
        &scene_to_sim_entities(&peel_accore),
        peel_plan.validation.tolerance_used,
    );
    let peel_diff_civkit = validate_plan_against_scene(
        &target_plate,
        &peel_plan.steps,
        &scene_to_sim_entities(&peel_civkit),
        peel_plan.validation.tolerance_used,
    );
    println!(
        "CASE_1_PEEL plan_id={} sim_exact={} autocad_reopen_exact={} civkit_exact={} dbmod={} out_sha={}",
        peel_plan.plan_id,
        peel_plan.validation.exact_match,
        peel_diff_accore.exact_match,
        peel_diff_civkit.exact_match,
        peel_receipt.dbmod,
        peel_receipt.output_sha256.as_deref().unwrap_or("none")
    );
    assert!(peel_diff_accore.exact_match);
    assert!(peel_diff_civkit.exact_match);

    // ------------------------------------------------------------------
    // 2. Geometrically valid alternative plan (explicit bulged PLINE)
    // ------------------------------------------------------------------
    let alt_plan = plan_set
        .plans
        .iter()
        .find(|p| p.plan_id != "plan_structural_peel" && p.validation.exact_match)
        .expect("alternative valid plan");
    assert!(alt_plan.validation.exact_match, "alt sim2d exact match");
    let (alt_dir, alt_receipt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "exec_02_alt_pline".to_owned(),
                source_drawing: blank_path.clone(),
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "executed.dxf".to_owned(),
                timeout_secs: 60,
                steps: lower_plan_to_steps(alt_plan),
            },
            &exec,
        )
        .expect("exec_02_alt_pline completes");
    assert_eq!(alt_receipt.status, ReceiptStatus::Done);
    let alt_dxf = alt_dir.path().join("executed.dxf");
    let (alt_accore, alt_civkit) = reopen_and_analyze_dxf(&sup, &exec, "reopen_02_alt", &alt_dxf);
    let alt_diff_accore = validate_plan_against_scene(
        &target_plate,
        &alt_plan.steps,
        &scene_to_sim_entities(&alt_accore),
        alt_plan.validation.tolerance_used,
    );
    let alt_diff_civkit = validate_plan_against_scene(
        &target_plate,
        &alt_plan.steps,
        &scene_to_sim_entities(&alt_civkit),
        alt_plan.validation.tolerance_used,
    );
    println!(
        "CASE_2_ALT plan_id={} sim_exact={} autocad_reopen_exact={} civkit_exact={} dbmod={} out_sha={}",
        alt_plan.plan_id,
        alt_plan.validation.exact_match,
        alt_diff_accore.exact_match,
        alt_diff_civkit.exact_match,
        alt_receipt.dbmod,
        alt_receipt.output_sha256.as_deref().unwrap_or("none")
    );
    assert!(alt_diff_accore.exact_match);
    assert!(alt_diff_civkit.exact_match);

    // ------------------------------------------------------------------
    // 3. Unverified fallback plan — epistemic status MUST NOT upgrade!
    // ------------------------------------------------------------------
    let fallback_target = GeometrySceneDto {
        schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
        schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
        backend: "target".to_owned(),
        source: None,
        acadver: Some("AC1032".to_owned()),
        dimlfac: Some(1.0),
        units: UnitsStatusDto::Known {
            insunits_code: 4,
            unit_name: "millimeters".to_owned(),
        },
        layers: Vec::new(),
        entities: vec![EntitySummaryDto {
            handle: Some("200".to_owned()),
            entity_type: "ARC".to_owned(),
            layer: "0".to_owned(),
            origin: ValueOrigin::DxfStored,
            bbox_2d: None,
            center: Some(Point2Dto { x: 20.0, y: 20.0 }),
            start: Some(Point2Dto { x: 30.0, y: 20.0 }),
            end: Some(Point2Dto { x: 20.0, y: 30.0 }),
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
                end_deg: 90.0,
                ccw: true,
            }),
        }],
        blocks: Vec::new(),
        unsupported_entities: BTreeMap::new(),
        diagnostics: Vec::new(),
    };
    let fb_set = plan_construction(
        &fallback_target,
        &KnowledgeBaseDto::empty(),
        &PlanOptions::default(),
    );
    let fb_plan = &fb_set.plans[0];
    assert_eq!(
        fb_plan.steps[0].epistemic,
        EpistemicTag::UnverifiedSyntheticFallback,
        "planner must emit UnverifiedSyntheticFallback for unpeeled ARC"
    );
    let (fb_dir, fb_receipt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "exec_03_fallback".to_owned(),
                source_drawing: blank_path.clone(),
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "executed.dxf".to_owned(),
                timeout_secs: 60,
                steps: lower_plan_to_steps(fb_plan),
            },
            &exec,
        )
        .expect("exec_03_fallback completes");
    assert_eq!(fb_receipt.status, ReceiptStatus::Done);
    let (fb_accore, fb_civkit) = reopen_and_analyze_dxf(
        &sup,
        &exec,
        "reopen_03_fb",
        &fb_dir.path().join("executed.dxf"),
    );
    let fb_diff_accore = validate_plan_against_scene(
        &fallback_target,
        &fb_plan.steps,
        &scene_to_sim_entities(&fb_accore),
        fb_plan.validation.tolerance_used,
    );
    let fb_diff_civkit = validate_plan_against_scene(
        &fallback_target,
        &fb_plan.steps,
        &scene_to_sim_entities(&fb_civkit),
        fb_plan.validation.tolerance_used,
    );
    // Epistemic preservation: fallback step stays UnverifiedSyntheticFallback!
    assert_eq!(
        fb_plan.steps[0].epistemic,
        EpistemicTag::UnverifiedSyntheticFallback
    );
    assert_eq!(fb_plan.validation.unverified_fallback_count, 1);
    println!(
        "CASE_3_FALLBACK plan_id={} epistemic={:?} sim_exact={} autocad_reopen_exact={} civkit_exact={} unverified_count={} out_sha={}",
        fb_plan.plan_id,
        fb_plan.steps[0].epistemic,
        fb_plan.validation.exact_match,
        fb_diff_accore.exact_match,
        fb_diff_civkit.exact_match,
        fb_plan.validation.unverified_fallback_count,
        fb_receipt.output_sha256.as_deref().unwrap_or("none")
    );
    assert!(fb_diff_accore.exact_match);
    assert!(fb_diff_civkit.exact_match);

    // ------------------------------------------------------------------
    // 4. Annotation and hatch dependency ordering (positive + negative)
    // ------------------------------------------------------------------
    let bad_order_steps = vec![PlanCommandStepDto {
        step_id: "step-001".to_owned(),
        global_command: "_HATCH".to_owned(),
        inputs: vec![
            "layer=0".to_owned(),
            "pattern=ANSI31".to_owned(),
            "boundary=step-002".to_owned(),
        ],
    }];
    let (bad_ord_dir, bad_ord_receipt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "exec_04a_hatch_bad_order".to_owned(),
                source_drawing: blank_path.clone(),
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "executed.dxf".to_owned(),
                timeout_secs: 60,
                steps: bad_order_steps,
            },
            &exec,
        )
        .expect("bad order yields structured failed receipt");
    assert_eq!(bad_ord_receipt.status, ReceiptStatus::Failed);
    let bad_deltas = fs::read_to_string(bad_ord_dir.path().join("step_deltas.jsonl"))
        .expect("read step_deltas.jsonl");
    assert!(bad_deltas.contains("\"status\":\"failed\""));
    println!(
        "CASE_4A_BAD_ORDER status={:?} error={}",
        bad_ord_receipt.status,
        bad_ord_receipt
            .error
            .as_ref()
            .map_or("none", |e| e.message.as_str())
    );

    let good_order_steps = vec![
        PlanCommandStepDto {
            step_id: "step-001".to_owned(),
            global_command: "_RECTANG".to_owned(),
            inputs: vec![
                "layer=0".to_owned(),
                "corner0=0,0".to_owned(),
                "corner1=100,60".to_owned(),
            ],
        },
        PlanCommandStepDto {
            step_id: "step-002".to_owned(),
            global_command: "_HATCH".to_owned(),
            inputs: vec![
                "layer=HATCH".to_owned(),
                "pattern=ANSI31".to_owned(),
                "boundary=step-001".to_owned(),
            ],
        },
        PlanCommandStepDto {
            step_id: "step-003".to_owned(),
            global_command: "_DIMLINEAR".to_owned(),
            inputs: vec![
                "layer=DIM".to_owned(),
                "anchor=step-001".to_owned(),
                "p1=0,0".to_owned(),
                "p2=100,0".to_owned(),
            ],
        },
    ];
    let (good_dir, good_receipt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "exec_04b_hatch_dim_ok".to_owned(),
                source_drawing: blank_path.clone(),
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "executed.dxf".to_owned(),
                timeout_secs: 60,
                steps: good_order_steps,
            },
            &exec,
        )
        .expect("exec_04b_hatch_dim_ok completes");
    assert_eq!(good_receipt.status, ReceiptStatus::Done);
    let (_, good_civkit) = reopen_and_analyze_dxf(
        &sup,
        &exec,
        "reopen_04b_ok",
        &good_dir.path().join("executed.dxf"),
    );
    let mut types = BTreeSet::new();
    for e in &good_civkit.entities {
        types.insert(e.entity_type.clone());
    }
    assert!(types.contains("LWPOLYLINE"));
    assert!(types.contains("HATCH"));
    assert!(types.contains("DIMENSION"));
    println!(
        "CASE_4B_GOOD_ORDER status={:?} entities={} types={:?} out_sha={}",
        good_receipt.status,
        good_civkit.entities.len(),
        types,
        good_receipt.output_sha256.as_deref().unwrap_or("none")
    );

    // ------------------------------------------------------------------
    // 5. Execution failure, cancellation, and timeout behavior
    // ------------------------------------------------------------------
    let fail_steps = vec![
        PlanCommandStepDto {
            step_id: "step-001".to_owned(),
            global_command: "_RECTANG".to_owned(),
            inputs: vec!["corner0=0,0".to_owned(), "corner1=100,60".to_owned()],
        },
        PlanCommandStepDto {
            step_id: "step-002".to_owned(),
            global_command: "_FILLET".to_owned(),
            inputs: vec!["target=step-001".to_owned(), "radius=999".to_owned()],
        },
    ];
    let (fail_dir, fail_receipt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "exec_05a_bad_fillet".to_owned(),
                source_drawing: blank_path.clone(),
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "executed.dxf".to_owned(),
                timeout_secs: 60,
                steps: fail_steps,
            },
            &exec,
        )
        .expect("bad fillet yields failed receipt");
    assert_eq!(fail_receipt.status, ReceiptStatus::Failed);
    assert!(!fail_dir.path().join("job.transition.lock").exists());
    println!(
        "CASE_5A_FAIL status={:?} error={}",
        fail_receipt.status,
        fail_receipt
            .error
            .as_ref()
            .map_or("none", |e| e.message.as_str())
    );

    // 5b. Pre-cancelled job refuses execution cleanly without claiming.
    let cancel_dir =
        cadl_bridge::JobDirectory::create_fresh(&work_root, "exec_05b_cancel").expect("cancel dir");
    let cancel_sha = cancel_dir
        .copy_disposable_input(&blank_path, "working_copy.dxf")
        .expect("copy");
    let cancel_job = cadl_bridge::HeadlessJobDto {
        schema: cadl_bridge::BRIDGE_JOB_SCHEMA_ID.to_owned(),
        schema_version: cadl_bridge::BRIDGE_JOB_SCHEMA_VERSION.to_owned(),
        job_id: "exec_05b_cancel".to_owned(),
        operation: HeadlessOperation::ExecutePlanSteps,
        expected_host_clr: qual.host_clr.clone(),
        worker_dll_path: qual.worker_dll_path.clone(),
        worker_dll_sha256: qual.worker_dll_sha256.clone(),
        working_copy_file: "working_copy.dxf".to_owned(),
        input_drawing_sha256: cancel_sha,
        output_file_name: "executed.dxf".to_owned(),
        timeout_secs: 60,
        steps: Vec::new(),
    };
    cancel_dir.stage_job(&cancel_job).expect("stage");
    cancel_dir.cancel_unclaimed_job().expect("cancel");
    let script = cadl_bridge::generate_bootstrap_script(&qual.worker_dll_path);
    fs::write(cancel_dir.bootstrap_script_path(), script.as_bytes()).expect("bootstrap");
    cadl_bridge::JobExecutor::execute(
        &exec,
        &cancel_dir,
        &cancel_job,
        std::time::Duration::from_secs(60),
    )
    .expect("accoreconsole exits cleanly refusing cancelled job");
    assert!(!cancel_dir.path().join("job.claimed.json").exists());
    assert!(cancel_dir.path().join("job.cancelled.json").exists());
    assert!(!cancel_dir.path().join("receipt.done.json").exists());
    assert!(!cancel_dir.path().join("receipt.failed.json").exists());
    assert!(!cancel_dir.path().join("job.transition.lock").exists());
    println!("CASE_5B_CANCEL claimed=false cancelled=true receipt=false lock_leaked=false");

    // 5c. Timeout kills child cleanly with zero leaked lock.
    let timeout_res = sup.run_job(
        &RunJobRequest {
            job_id: "exec_05c_timeout".to_owned(),
            source_drawing: blank_path.clone(),
            operation: HeadlessOperation::ExtractScene,
            output_file_name: "out.json".to_owned(),
            timeout_secs: 1,
            steps: Vec::new(),
        },
        &exec,
    );
    assert!(matches!(timeout_res, Err(BridgeError::Timeout { .. })));
    assert!(
        !work_root
            .join("exec_05c_timeout")
            .join("job.transition.lock")
            .exists()
    );
    let leaked = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "if (Get-Process accoreconsole -ErrorAction SilentlyContinue) { 'LEAKED' } else { 'CLEAN' }",
        ])
        .output()
        .expect("check accoreconsole");
    let leak_status = String::from_utf8_lossy(&leaked.stdout).trim().to_owned();
    assert_eq!(leak_status, "CLEAN");
    println!("CASE_5C_TIMEOUT result=TIMEOUT_KILLED lock_leaked=false process={leak_status}");

    // Original drawings MUST remain byte-identical!
    let s01_sha_after = sha256_hex(&fs::read(&s01_path).expect("re-read s01"));
    let blank_sha_after = sha256_hex(&fs::read(&blank_path).expect("re-read blank"));
    assert_eq!(s01_sha_before, s01_sha_after);
    assert_eq!(blank_sha_before, blank_sha_after);
    println!("ISOLATION s01_unchanged=true blank_unchanged=true s01_sha={s01_sha_after}");

    let _ = fs::remove_dir_all(&work_root);
}

#[test]
#[ignore = "requires local AutoCAD 2027 accoreconsole.exe"]
fn qualify_extended_24_commands_and_enriched_extract_scene() {
    let accore = PathBuf::from(ACCORE_DEFAULT);
    assert!(accore.is_file(), "AutoCAD 2027 accoreconsole.exe missing");
    let dll = worker_dll_path();
    assert!(dll.is_file(), "Cadl.Autocad.Core.dll missing: {dll:?}");

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s01_path = repo_root.join("tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    let s04_path = repo_root.join("tests/fixtures/sessions/s04_blocks_and_gui_gaps/drawing.dxf");
    let s01_sha_before = sha256_hex(&fs::read(&s01_path).expect("read s01"));
    let s04_sha_before = sha256_hex(&fs::read(&s04_path).expect("read s04"));

    let work_root = env::temp_dir().join(format!("cadl_ext_qual_{}", std::process::id()));
    let _ = fs::remove_dir_all(&work_root);
    fs::create_dir_all(&work_root).expect("create work root");
    let blank_path = work_root.join("blank_metric.dxf");
    fs::write(
        &blank_path,
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n9\n$INSUNITS\n70\n4\n9\n$MEASUREMENT\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n",
    )
    .expect("write blank metric dxf");

    let qual = AccoreSupervisor::qualify_runtime(&accore, &dll).expect("qualify");
    assert!(qual.qualified, "runtime not qualified: {:?}", qual.reason);
    let sup = AccoreSupervisor::from_qualification(work_root.clone(), qual).expect("supervisor");
    let exec = ProcessAccoreExecutor {
        accore_executable: accore,
    };

    // 1. Enriched extract_scene on real s01 DXF (layers, blocks, bbox_2d, length, area, units, dimlfac).
    let (ext_dir, ext_rcpt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "ext_scene_s01".to_owned(),
                source_drawing: s01_path.clone(),
                operation: HeadlessOperation::ExtractScene,
                output_file_name: "scene.json".to_owned(),
                timeout_secs: 60,
                steps: Vec::new(),
            },
            &exec,
        )
        .expect("extract_scene s01");
    assert_eq!(ext_rcpt.status, ReceiptStatus::Done);
    assert_eq!(ext_rcpt.dbmod, 0);
    let scene_raw = fs::read_to_string(ext_dir.path().join("scene.json")).expect("read scene");
    let scene =
        GeometrySceneDto::from_json_str(&scene_raw).expect("parse enriched GeometrySceneDto");
    assert!(!scene.layers.is_empty(), "layers table must be populated");
    assert!(
        scene.blocks.iter().any(|b| b.name == "*Model_Space"),
        "blocks table must include *Model_Space"
    );
    assert!(
        scene
            .entities
            .iter()
            .any(|e| e.bbox_2d.is_some() && e.length.is_some() && e.area.is_some()),
        "closed entities must carry bbox_2d, length, and area"
    );
    assert!(
        matches!(scene.units, UnitsStatusDto::Known { insunits_code: 4, ref unit_name } if unit_name == "millimeters"),
        "expected known millimeters units, got {:?}",
        scene.units
    );
    assert!(scene.dimlfac.is_some(), "dimlfac header must be populated");
    assert!(
        scene
            .entities
            .iter()
            .any(|e| e.entity_type == "HATCH" && e.detail.is_some())
            && scene
                .entities
                .iter()
                .any(|e| e.entity_type == "DIMENSION" && e.detail.is_some()),
        "HATCH and DIMENSION must include rich detail"
    );
    println!(
        "EXT_EXTRACT_SCENE layers={} blocks={} entities={} units={:?}",
        scene.layers.len(),
        scene.blocks.len(),
        scene.entities.len(),
        scene.units
    );

    // 2. All newly added 2D editing, array, and annotation commands + 2-LINE FILLET.
    let step = |id: &str, cmd: &str, inputs: &[&str]| PlanCommandStepDto {
        step_id: id.to_owned(),
        global_command: cmd.to_owned(),
        inputs: inputs.iter().map(|s| (*s).to_owned()).collect(),
    };
    let steps = vec![
        step("s01_layer", "_LAYER", &["name=GEOM", "color_aci=3"]),
        step("s02_l1", "_LINE", &["start=0,0", "end=60,0", "layer=GEOM"]),
        step("s03_l2", "_LINE", &["start=0,0", "end=0,60", "layer=GEOM"]),
        step(
            "s04_fillet2",
            "_FILLET",
            &["target=s02_l1,s03_l2", "radius=10"],
        ),
        step("s05_c1", "_LINE", &["start=100,0", "end=150,0"]),
        step("s06_c2", "_LINE", &["start=100,0", "end=100,50"]),
        step(
            "s07_chamfer2",
            "_CHAMFER",
            &["target=s05_c1,s06_c2", "dist_a=5", "dist_b=8"],
        ),
        step("s08_rect", "_RECTANG", &["corner0=200,0", "corner1=260,40"]),
        step(
            "s09_chamfer_rect",
            "_CHAMFER",
            &["target=s08_rect", "dist_a=4", "dist_b=4"],
        ),
        step(
            "s10_offset",
            "_OFFSET",
            &["source=s08_rect", "distance=5", "side_point=230,20"],
        ),
        step("s11_seed", "_CIRCLE", &["center=0,100", "radius=4"]),
        step(
            "s12_arr",
            "_ARRAYRECT",
            &[
                "source=s11_seed",
                "rows=2",
                "cols=3",
                "row_spacing=15",
                "col_spacing=15",
            ],
        ),
        step("s13_copy", "_COPY", &["source=s11_seed", "dx=100", "dy=0"]),
        step("s14_move", "_MOVE", &["source=s13_copy", "dx=10", "dy=5"]),
        step(
            "s15_mirror",
            "_MIRROR",
            &["source=s14_move", "axis_p1=0,0", "axis_p2=0,200"],
        ),
        step(
            "s16_rot",
            "_ROTATE",
            &["source=s14_move", "center=100,100", "angle_deg=90"],
        ),
        step("s17_tmp", "_CIRCLE", &["center=300,300", "radius=2"]),
        step("s18_erase", "_ERASE", &["target=s17_tmp"]),
        step("s19_cutter", "_LINE", &["start=320,0", "end=320,40"]),
        step("s20_over", "_LINE", &["start=300,20", "end=350,20"]),
        step(
            "s21_trim",
            "_TRIM",
            &[
                "target=s20_over",
                "boundary=s19_cutter",
                "keep_point=305,20",
            ],
        ),
        step("s22_short", "_LINE", &["start=300,30", "end=310,30"]),
        step(
            "s23_extend",
            "_EXTEND",
            &["target=s22_short", "boundary=s19_cutter", "end=end"],
        ),
        step(
            "s24_text",
            "_TEXT",
            &["text=CADL QUAL", "position=0,-20", "height=5"],
        ),
        step(
            "s25_mtext",
            "_MTEXT",
            &[
                "text=Extended 24-op kernel",
                "position=0,-35",
                "height=3",
                "width=80",
            ],
        ),
    ];
    let (ops_dir, ops_rcpt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "ext_24_ops".to_owned(),
                source_drawing: blank_path,
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "executed.dxf".to_owned(),
                timeout_secs: 60,
                steps,
            },
            &exec,
        )
        .expect("execute extended ops");
    assert_eq!(ops_rcpt.status, ReceiptStatus::Done, "{:?}", ops_rcpt.error);
    let out_dxf = ops_dir.path().join("executed.dxf");
    let ing = ingest_dxf_file(&out_dxf, &IngestOptions::default()).expect("ingest out");
    let parsed = CivKitDxfAnalyzer::default()
        .analyze(&ing)
        .expect("analyze out");
    let types: BTreeSet<String> = parsed
        .entities
        .iter()
        .map(|e| e.entity_type.clone())
        .collect();
    for expected in ["LINE", "ARC", "LWPOLYLINE", "CIRCLE", "TEXT", "MTEXT"] {
        assert!(
            types.contains(expected),
            "missing entity type {expected} in {types:?}"
        );
    }
    let deltas_txt = fs::read_to_string(ops_dir.path().join("step_deltas.jsonl")).expect("deltas");
    assert_eq!(deltas_txt.lines().count(), 25);
    assert!(
        deltas_txt.contains("\"global_command\":\"ERASE\""),
        "ERASE delta missing"
    );
    println!(
        "EXT_24_OPS status=Done types={types:?} entity_count={} out_sha={}",
        parsed.entities.len(),
        ops_rcpt.output_sha256.as_deref().unwrap_or("")
    );

    // 3. INSERT positive case on real s04 drawing containing block BOLT + negative case for missing block.
    let (ins_ok_dir, ins_ok_rcpt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "ext_insert_ok".to_owned(),
                source_drawing: s04_path.clone(),
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "with_bolt.dxf".to_owned(),
                timeout_secs: 60,
                steps: vec![step(
                    "ins1",
                    "_INSERT",
                    &[
                        "block=BOLT",
                        "position=160,50",
                        "scale=1.5",
                        "rotation_deg=45",
                    ],
                )],
            },
            &exec,
        )
        .expect("insert BOLT");
    assert_eq!(
        ins_ok_rcpt.status,
        ReceiptStatus::Done,
        "{:?}",
        ins_ok_rcpt.error
    );
    let ins_ing = ingest_dxf_file(
        ins_ok_dir.path().join("with_bolt.dxf"),
        &IngestOptions::default(),
    )
    .expect("ingest with_bolt");
    let ins_scene = CivKitDxfAnalyzer::default()
        .analyze(&ins_ing)
        .expect("analyze with_bolt");
    let bolt_inserts = ins_scene
        .entities
        .iter()
        .filter(|e| e.entity_type == "INSERT" && e.block_name.as_deref() == Some("BOLT"))
        .count();
    assert_eq!(bolt_inserts, 3, "expected 2 existing + 1 new BOLT insert");

    let (_, ins_bad_rcpt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "ext_insert_missing".to_owned(),
                source_drawing: s04_path.clone(),
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "unused.dxf".to_owned(),
                timeout_secs: 60,
                steps: vec![step(
                    "ins_bad",
                    "_INSERT",
                    &["block=NO_SUCH_BLOCK", "position=0,0"],
                )],
            },
            &exec,
        )
        .expect("missing block receipt");
    assert_eq!(ins_bad_rcpt.status, ReceiptStatus::Failed);
    println!("EXT_INSERT ok_bolt_count={bolt_inserts} missing_block_failed=true");

    // 4. Remaining 3 ops: ARRAYPATH, ARRAY (mode=rect), and MINSERT.
    let (arr_dir, arr_rcpt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "ext_27_ops".to_owned(),
                source_drawing: s04_path.clone(),
                operation: HeadlessOperation::ExecutePlanSteps,
                output_file_name: "ext27.dxf".to_owned(),
                timeout_secs: 60,
                steps: vec![
                    step("path1", "_LINE", &["start=0,0", "end=100,0"]),
                    step("seed1", "_CIRCLE", &["center=0,0", "radius=3"]),
                    step(
                        "ap1",
                        "_ARRAYPATH",
                        &["source=seed1", "path=path1", "count=4", "align=true"],
                    ),
                    step(
                        "ar1",
                        "_ARRAY",
                        &[
                            "mode=rect",
                            "source=seed1",
                            "rows=2",
                            "cols=2",
                            "row_spacing=20",
                            "col_spacing=20",
                        ],
                    ),
                    step(
                        "mi1",
                        "_MINSERT",
                        &[
                            "block=BOLT",
                            "position=200,50",
                            "rows=2",
                            "cols=3",
                            "row_spacing=15",
                            "col_spacing=25",
                        ],
                    ),
                ],
            },
            &exec,
        )
        .expect("ext 27 ops");
    assert_eq!(arr_rcpt.status, ReceiptStatus::Done, "{:?}", arr_rcpt.error);
    let arr_deltas = fs::read_to_string(arr_dir.path().join("step_deltas.jsonl")).expect("deltas");
    assert_eq!(arr_deltas.lines().count(), 5);
    assert!(arr_deltas.contains("\"global_command\":\"ARRAYPATH\""));
    assert!(arr_deltas.contains("\"global_command\":\"ARRAY\""));
    assert!(arr_deltas.contains("\"global_command\":\"MINSERT\""));
    let ext27_dxf = arr_dir.path().join("ext27.dxf");
    let (_, ext27_sc_rcpt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "ext_27_scene".to_owned(),
                source_drawing: ext27_dxf.clone(),
                operation: HeadlessOperation::ExtractScene,
                output_file_name: "ext27_scene.json".to_owned(),
                timeout_secs: 60,
                steps: Vec::new(),
            },
            &exec,
        )
        .expect("extract ext27 scene");
    assert_eq!(ext27_sc_rcpt.status, ReceiptStatus::Done);
    let ext27_scene_dir = arr_dir
        .path()
        .parent()
        .expect("parent")
        .join("ext_27_scene");
    let ext27_scene_txt =
        fs::read_to_string(ext27_scene_dir.join("ext27_scene.json")).expect("ext27 scene");
    let ext27_scene: serde_json::Value =
        serde_json::from_str(&ext27_scene_txt).expect("parse ext27 scene");
    let ext27_circles = ext27_scene["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .filter(|e| e["entity_type"] == "CIRCLE")
        .count();
    let s04_ing = ingest_dxf_file(&s04_path, &IngestOptions::default()).expect("ingest s04");
    let s04_scene = CivKitDxfAnalyzer::default()
        .analyze(&s04_ing)
        .expect("analyze s04");
    let s04_circles = s04_scene
        .entities
        .iter()
        .filter(|e| e.entity_type == "CIRCLE")
        .count();
    assert_eq!(ext27_circles, s04_circles + 7);
    let ext27_bolts = ext27_scene["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .filter(|e| e["block_name"] == "BOLT")
        .count();
    assert_eq!(
        ext27_bolts, 3,
        "expected 2 existing INSERTs + 1 MINSERT of BOLT"
    );
    let ext27_ing = ingest_dxf_file(&ext27_dxf, &IngestOptions::default()).expect("ingest ext27");
    let ext27_civ = CivKitDxfAnalyzer::default()
        .analyze(&ext27_ing)
        .expect("civkit ext27");
    println!(
        "EXT_27_OPS status=Done circles_added={} bolt_refs={ext27_bolts} civkit_entities={} civkit_unsupported={:?} out_sha={}",
        ext27_circles - s04_circles,
        ext27_civ.entities.len(),
        ext27_civ.unsupported_entities,
        arr_rcpt.output_sha256.as_deref().unwrap_or("")
    );

    // Originals untouched!
    assert_eq!(
        s01_sha_before,
        sha256_hex(&fs::read(&s01_path).expect("re-read s01"))
    );
    assert_eq!(
        s04_sha_before,
        sha256_hex(&fs::read(&s04_path).expect("re-read s04"))
    );
    println!("EXT_ISOLATION s01_unchanged=true s04_unchanged=true");
    let _ = fs::remove_dir_all(&work_root);
}
