//! Integration and regression tests for `cadl-planner` + `cadl-reconstruct`/`cadl-docgen` `1.1.0`.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use cadl_analysis::{
    BBox2Dto, EntityGeometryDetailDto, EntitySummaryDto, GEOMETRY_SCENE_SCHEMA_ID,
    GEOMETRY_SCENE_SCHEMA_VERSION, GeometrySceneDto, LayerSummaryDto, Point2Dto, UnitsStatusDto,
    ValueOrigin, VertexBulgeDto,
};
use cadl_docgen::{
    LESSON_SCHEMA_ID, LESSON_SCHEMA_VERSION, LessonBuildOptions, LessonDto, MarkdownOptions,
    build_lesson, render_markdown,
};
use cadl_knowledge::{
    EpistemicClassification, GeometricValidityDto, GeometricValidityStatus, KnowledgeBaseDto,
    MistakeCategory, MotifDto, ObservedFrequencyDto, OperationRole, PitfallCatalogEntryDto,
    PriorityScoreBreakdownDto, ProvenanceRefDto, SequenceOrigin, StepTemplateDto,
    TargetFeatureSignatureDto, WorkflowVariantDto, canonical_json_pretty,
};
use cadl_planner::{PlanOptions, plan_construction};
use cadl_reconstruct::{
    EpistemicTag, RECONSTRUCT_SCHEMA_ID, RECONSTRUCT_SCHEMA_VERSION, ReconstructedProcessDto,
};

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
        backend: "test".to_owned(),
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
        session_id: "sess_kb_01".to_owned(),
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
        consequence: "Sharp corner remains unchanged.".to_owned(),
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
                session_ids: BTreeSet::from(["sess_kb_01".to_owned()]),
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

#[test]
fn plans_multiple_valid_paths_with_kb_provenance_validation_and_ambiguity() {
    let scene = rounded_rect_scene(160.0, 100.0, 10.0);
    let kb = kb_with_fillet_motif();

    let set1 = plan_construction(&scene, &kb, &PlanOptions::default());
    let set2 = plan_construction(&scene, &kb, &PlanOptions::default());

    // Byte-identical determinism.
    assert_eq!(
        canonical_json_pretty(&set1).expect("ser 1"),
        canonical_json_pretty(&set2).expect("ser 2")
    );

    // Multiple valid plans retained and ambiguity reported explicitly.
    assert!(set1.multiple_valid_plans_available);
    assert!(set1.plans.len() >= 2);
    assert!(set1.plans.iter().all(|p| !p.is_historical));
    assert!(
        set1.ambiguity_notes
            .iter()
            .any(|n| n.contains("cannot determine which historical sequence"))
    );

    // KB motif, variant, pitfall warnings, and provenance propagate cleanly.
    let top = &set1.plans[0];
    assert!(top.validation.exact_match);
    assert_eq!(top.kb_motif_id.as_deref(), Some("motif_rounded_plate"));
    assert_eq!(top.kb_variant_id.as_deref(), Some("v_rectang_fillet"));
    assert!(
        top.steps
            .iter()
            .any(|s| s.command == "FILLET" && !s.pitfall_warnings.is_empty())
    );
    assert!(
        top.steps
            .iter()
            .all(|s| s.epistemic == EpistemicTag::VerifiedSyntheticPlan)
    );

    // Projection into cadl-reconstruct 1.1.0 & cadl-docgen 1.1.0 Markdown.
    let proc_dto = set1.to_reconstructed_process(None);
    assert_eq!(proc_dto.schema, RECONSTRUCT_SCHEMA_ID);
    assert_eq!(proc_dto.schema_version, RECONSTRUCT_SCHEMA_VERSION);
    assert!(!proc_dto.ambiguity_notes.is_empty());

    let lesson = build_lesson(
        &proc_dto,
        &LessonBuildOptions {
            title: Some("Rounded Plate Guide".to_owned()),
            subtitle: None,
        },
    );
    assert_eq!(lesson.schema, LESSON_SCHEMA_ID);
    assert_eq!(lesson.schema_version, LESSON_SCHEMA_VERSION);

    let md = render_markdown(&lesson, &MarkdownOptions::default());
    assert!(md.contains("`[Verified Plan]`"));
    assert!(md.contains("**Why This Step:**"));
    assert!(md.contains("**Pattern Provenance:**"));
    assert!(md.contains("motif_rounded_plate"));
    assert!(md.contains("**Watch Out:**"));
    assert!(md.contains("FILLET cancelled before setting radius"));
    assert!(md.contains("## Ambiguities & Alternative Interpretations"));
}

#[test]
fn polar_array_and_annotations_respect_dependency_order_and_validate() {
    let mut entities = Vec::new();
    for k in 0..6 {
        let ang = (k as f64) * (2.0 * PI / 6.0);
        entities.push(EntitySummaryDto {
            handle: Some(format!("C{k}")),
            entity_type: "CIRCLE".to_owned(),
            layer: "0".to_owned(),
            origin: ValueOrigin::DxfStored,
            bbox_2d: None,
            center: Some(Point2Dto {
                x: 40.0 * ang.cos(),
                y: 40.0 * ang.sin(),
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
    }
    entities.push(EntitySummaryDto {
        handle: Some("D1".to_owned()),
        entity_type: "DIMENSION".to_owned(),
        layer: "DIM".to_owned(),
        origin: ValueOrigin::DxfStored,
        bbox_2d: None,
        center: None,
        start: Some(Point2Dto { x: -40.0, y: 0.0 }),
        end: Some(Point2Dto { x: 40.0, y: 0.0 }),
        radius: None,
        length: Some(80.0),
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
        detail: Some(EntityGeometryDetailDto::DimensionAnchors {
            dim_type: 0,
            def_point: Some(cadl_analysis::Point3Dto {
                x: 40.0,
                y: -20.0,
                z: 0.0,
            }),
            text_midpoint: Some(cadl_analysis::Point3Dto {
                x: 0.0,
                y: -20.0,
                z: 0.0,
            }),
            first_point: Point2Dto { x: -40.0, y: 0.0 },
            second_point: Point2Dto { x: 40.0, y: 0.0 },
            third_point: None,
            fourth_point: None,
            rotation_deg: None,
            measurement: Some(80.0),
            text_override: None,
            dim_style: Some("ISO-25".to_owned()),
        }),
    });

    let scene = GeometrySceneDto {
        schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
        schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
        backend: "test".to_owned(),
        source: None,
        acadver: None,
        dimlfac: Some(1.0),
        units: UnitsStatusDto::Known {
            insunits_code: 4,
            unit_name: "millimeters".to_owned(),
        },
        layers: Vec::new(),
        entities,
        blocks: Vec::new(),
        unsupported_entities: BTreeMap::new(),
        diagnostics: Vec::new(),
    };

    let plan_set = plan_construction(&scene, &KnowledgeBaseDto::empty(), &PlanOptions::default());
    let array_plan = plan_set
        .plans
        .iter()
        .find(|p| p.steps.iter().any(|s| s.command == "ARRAYPOLAR"))
        .expect("polar array plan generated");
    assert!(array_plan.validation.exact_match);

    // Dimension must occur strictly after ARRAYPOLAR and depend on it.
    let arr_idx = array_plan
        .steps
        .iter()
        .position(|s| s.command == "ARRAYPOLAR")
        .expect("arr idx");
    let dim_op = array_plan
        .steps
        .iter()
        .find(|s| s.command == "DIMLINEAR")
        .expect("dim op");
    assert!(dim_op.op_index > arr_idx);
    assert!(dim_op.depends_on.contains(&arr_idx));
    assert!(plan_set.multiple_valid_plans_available);
}

#[test]
fn reconstruct_and_lesson_v1_1_remain_backward_compatible_with_v1_0_json() {
    let legacy_process = serde_json::json!({
        "schema": "cadl.reconstruct.process",
        "schema_version": "1.0.0",
        "autocad_verified": false,
        "geometry_correlation_status": "not_provided_log_only",
        "source_log": null,
        "source_dxf": null,
        "steps": [],
        "stages": [],
        "gaps": [],
        "limitations": []
    });
    let proc_dto: ReconstructedProcessDto =
        serde_json::from_value(legacy_process).expect("deserialize v1.0 process");
    assert!(proc_dto.ambiguity_notes.is_empty());

    let legacy_lesson = serde_json::json!({
        "schema": "cadl.docgen.lesson",
        "schema_version": "1.0.0",
        "title": "Legacy",
        "subtitle": null,
        "autocad_verified": false,
        "geometry_correlation_status": "not_provided_log_only",
        "source_log": null,
        "source_dxf": null,
        "sections": [],
        "steps": [],
        "gaps": [],
        "limitations": []
    });
    let lesson: LessonDto = serde_json::from_value(legacy_lesson).expect("deserialize v1.0 lesson");
    assert!(lesson.ambiguity_notes.is_empty());
}

#[test]
fn rejects_reversed_open_polyline_bulge_mismatch_and_missing_detail_false_positives() {
    let make_poly_scene = |verts: Vec<VertexBulgeDto>| GeometrySceneDto {
        schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
        schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
        backend: "test".to_owned(),
        source: None,
        acadver: None,
        dimlfac: None,
        units: UnitsStatusDto::Unknown {
            reason: "test".to_owned(),
        },
        layers: Vec::new(),
        entities: vec![EntitySummaryDto {
            handle: Some("P1".to_owned()),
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
                vertices: verts,
                closed: false,
                elevation: 0.0,
                source: "lwpolyline".to_owned(),
            }),
        }],
        blocks: Vec::new(),
        unsupported_entities: BTreeMap::new(),
        diagnostics: Vec::new(),
    };

    // Target curves left (bulge +0.5); reversed sim with same bulge +0.5 (should be -0.5) MUST fail.
    let target_scene = make_poly_scene(vec![
        VertexBulgeDto {
            x: 0.0,
            y: 0.0,
            bulge: 0.5,
        },
        VertexBulgeDto {
            x: 10.0,
            y: 0.0,
            bulge: 0.0,
        },
    ]);
    let sim_wrong_bulge = vec![cadl_planner::SimEntity::Polyline {
        op_index: 0,
        layer: "0".to_owned(),
        vertices: vec![
            VertexBulgeDto {
                x: 10.0,
                y: 0.0,
                bulge: 0.5,
            },
            VertexBulgeDto {
                x: 0.0,
                y: 0.0,
                bulge: 0.0,
            },
        ],
        closed: false,
    }];
    let bad = cadl_planner::validate_plan_against_scene(&target_scene, &[], &sim_wrong_bulge, 1e-4);
    assert!(!bad.exact_match);

    let sim_matching_rev = vec![cadl_planner::SimEntity::Polyline {
        op_index: 0,
        layer: "0".to_owned(),
        vertices: vec![
            VertexBulgeDto {
                x: 10.0,
                y: 0.0,
                bulge: -0.5,
            },
            VertexBulgeDto {
                x: 0.0,
                y: 0.0,
                bulge: 0.0,
            },
        ],
        closed: false,
    }];
    let good =
        cadl_planner::validate_plan_against_scene(&target_scene, &[], &sim_matching_rev, 1e-4);
    assert!(good.exact_match);

    // Arc missing detail must NOT silently match.
    let arc_no_detail = GeometrySceneDto {
        schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
        schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
        backend: "test".to_owned(),
        source: None,
        acadver: None,
        dimlfac: None,
        units: UnitsStatusDto::Unknown {
            reason: "test".to_owned(),
        },
        layers: Vec::new(),
        entities: vec![EntitySummaryDto {
            handle: Some("A1".to_owned()),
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
            detail: None,
        }],
        blocks: Vec::new(),
        unsupported_entities: BTreeMap::new(),
        diagnostics: Vec::new(),
    };
    let sim_arc = vec![cadl_planner::SimEntity::Arc {
        op_index: 0,
        layer: "0".to_owned(),
        center: Point2Dto { x: 0.0, y: 0.0 },
        radius: 10.0,
        start_deg: 0.0,
        end_deg: 90.0,
    }];
    assert!(
        !cadl_planner::validate_plan_against_scene(&arc_no_detail, &[], &sim_arc, 1e-4).exact_match
    );
}

#[test]
fn rotated_rounded_rect_is_not_folded_into_axis_aligned_rectang() {
    let mut rotated = rounded_rect_scene(160.0, 100.0, 10.0);
    let rad = 30.0_f64.to_radians();
    let (s, c) = rad.sin_cos();
    if let Some(EntityGeometryDetailDto::Polyline { vertices, .. }) =
        &mut rotated.entities[0].detail
    {
        for v in vertices.iter_mut() {
            let x = v.x * c - v.y * s;
            let y = v.x * s + v.y * c;
            v.x = x;
            v.y = y;
        }
    }
    let set = plan_construction(
        &rotated,
        &KnowledgeBaseDto::empty(),
        &PlanOptions::default(),
    );
    assert!(
        set.plans
            .iter()
            .all(|p| p.steps.iter().all(|st| st.command != "RECTANG"))
    );
    assert!(set.plans[0].validation.exact_match);
}

#[test]
fn build_scene_signature_matches_bbox_on_circles_without_bbox_and_builds_default_titles() {
    let circle_scene = |bbox_2d: Option<BBox2Dto>| GeometrySceneDto {
        schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
        schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
        backend: "test".to_owned(),
        source: None,
        acadver: None,
        dimlfac: None,
        units: UnitsStatusDto::Unknown {
            reason: "test".to_owned(),
        },
        layers: Vec::new(),
        entities: vec![
            EntitySummaryDto {
                handle: Some("C1".to_owned()),
                entity_type: "CIRCLE".to_owned(),
                layer: "0".to_owned(),
                origin: ValueOrigin::DxfStored,
                bbox_2d,
                center: Some(Point2Dto { x: 0.0, y: 0.0 }),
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
            },
            EntitySummaryDto {
                handle: Some("C2".to_owned()),
                entity_type: "CIRCLE".to_owned(),
                layer: "0".to_owned(),
                origin: ValueOrigin::DxfStored,
                bbox_2d: bbox_2d.map(|b| BBox2Dto {
                    min_x: b.min_x + 20.0,
                    min_y: b.min_y,
                    max_x: b.max_x + 20.0,
                    max_y: b.max_y,
                }),
                center: Some(Point2Dto { x: 20.0, y: 0.0 }),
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
            },
        ],
        blocks: Vec::new(),
        unsupported_entities: BTreeMap::new(),
        diagnostics: Vec::new(),
    };

    let no_bbox = circle_scene(None);
    let with_bbox = circle_scene(Some(BBox2Dto {
        min_x: -5.0,
        min_y: -5.0,
        max_x: 5.0,
        max_y: 5.0,
    }));
    let sig_no_bbox = cadl_knowledge::build_scene_signature(&no_bbox, &[]);
    let sig_with_bbox = cadl_knowledge::build_scene_signature(&with_bbox, &[]);
    assert_eq!(sig_no_bbox.aspect_ratio_bucket, "elongated");
    assert_eq!(sig_no_bbox, sig_with_bbox);

    let (title, subtitle) = cadl_planner::default_guide_title_and_subtitle(&no_bbox, None);
    assert_eq!(title, "Synthetic construction guide: drawing.dxf");
    assert_eq!(
        subtitle,
        "Deterministic reverse-construction guide grounded in geometry and knowledge base (not claimed historical)."
    );
    let (custom_title, _) =
        cadl_planner::default_guide_title_and_subtitle(&no_bbox, Some("Custom Guide".to_owned()));
    assert_eq!(custom_title, "Custom Guide");
}
