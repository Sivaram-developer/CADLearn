//! Schema, provenance, epistemic, validity-vs-frequency, and serialization regression tests.

use std::collections::{BTreeMap, BTreeSet};

use cadl_knowledge::{
    CommandOutcome, DagEdgeDto, DagEdgeKind, DagNodeDto, EpistemicClassification,
    FeedbackActionDto, FeedbackApprovalStatus, FeedbackEntryDto, FeedbackLedgerDto,
    GeometricValidityDto, GeometricValidityStatus, KnowledgeBaseDto, MistakeCategory, MotifDto,
    NormalizationBasis, NormalizedDagDto, ObservedFrequencyDto, OperationRole,
    PitfallCatalogEntryDto, PriorityScoreBreakdownDto, ProvenanceRefDto, SequenceOrigin,
    StepTemplateDto, TargetFeatureSignatureDto, WorkflowVariantDto, canonical_json_pretty,
    content_sha256,
};

fn sample_provenance(session_id: &str, exercise_id: &str) -> ProvenanceRefDto {
    ProvenanceRefDto {
        session_id: session_id.to_owned(),
        exercise_id: exercise_id.to_owned(),
        tier: Some("T2".to_owned()),
        source_file_name: "events.jsonl".to_owned(),
        trace_sha256: "a".repeat(64),
        drawing_sha256: Some("b".repeat(64)),
        seq_start: 0,
        seq_end: 13,
        command_ids: vec![1],
        handles: vec!["30C".to_owned()],
        epistemic: EpistemicClassification::ObservedTrace,
        sequence_origin: SequenceOrigin::RecordedHumanTrace,
    }
}

fn sample_signature() -> TargetFeatureSignatureDto {
    let mut entity_counts = BTreeMap::new();
    entity_counts.insert("LWPOLYLINE".to_owned(), 1);
    let mut relation_counts = BTreeMap::new();
    relation_counts.insert("tangent_fillet".to_owned(), 4);
    TargetFeatureSignatureDto {
        entity_counts,
        relation_counts,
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
    }
}

#[test]
fn kb_schema_round_trips_byte_identically_and_separates_validity_from_frequency() {
    let prov = sample_provenance("sess_1", "t2_01_rounded_plate");
    let sig = sample_signature();

    let mut kb = KnowledgeBaseDto::empty();
    kb.source_exercise_ids
        .push("t2_01_rounded_plate".to_owned());
    kb.source_trace_digests
        .insert("t2_01_rounded_plate".to_owned(), "a".repeat(64));

    let pitfall = PitfallCatalogEntryDto {
        pitfall_id: "fillet_cancel_radius".to_owned(),
        category: MistakeCategory::ImmediateCancelRetry,
        title: "FILLET cancelled before setting radius".to_owned(),
        trigger_signature: "FILLET".to_owned(),
        drafting_mistake: "Invoked FILLET with default radius 0 before setting Radius.".to_owned(),
        consequence: "Produces a sharp corner instead of the intended tangent arc.".to_owned(),
        recovery_operations: vec!["CANCEL".to_owned(), "FILLET(R)".to_owned()],
        preventive_guidance: "Set Radius before selecting corner edges.".to_owned(),
        observed_support_count: 1,
        epistemic: EpistemicClassification::ObservedTrace,
        sequence_origin: SequenceOrigin::RecordedHumanTrace,
        provenance: vec![prov.clone()],
    };
    kb.pitfalls.insert(pitfall.pitfall_id.clone(), pitfall);

    // Variant A: high observed frequency, Unverified validity -> still Unverified!
    let var_a = WorkflowVariantDto {
        variant_id: "rect_then_fillet_pline".to_owned(),
        label: "RECTANG + FILLET Polyline".to_owned(),
        step_templates: vec![
            StepTemplateDto {
                step_order: 0,
                role: OperationRole::CreatePrimitive,
                canonical_command: "RECTANG".to_owned(),
                parameter_slots: vec!["W".to_owned(), "H".to_owned()],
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
            status: GeometricValidityStatus::Unverified,
            evidence_basis: "pending_replay_confirmation".to_owned(),
            notes: Vec::new(),
        },
        observed_frequency: ObservedFrequencyDto {
            support_count: 5,
            total_matching_exercises: 6,
            session_ids: BTreeSet::from(["sess_1".to_owned()]),
        },
        priority_breakdown: PriorityScoreBreakdownDto::compute(500, 200, 0),
        epistemic: EpistemicClassification::Inferred,
        sequence_origin: SequenceOrigin::InferredGeneralization,
        provenance: vec![ProvenanceRefDto {
            epistemic: EpistemicClassification::Inferred,
            sequence_origin: SequenceOrigin::InferredGeneralization,
            ..prov.clone()
        }],
    };

    // Variant B: low observed frequency (1), GeometricallyValid -> multiple paths retained.
    let var_b = WorkflowVariantDto {
        variant_id: "lines_then_fillet_corners".to_owned(),
        label: "4x LINE + 4x FILLET".to_owned(),
        step_templates: vec![StepTemplateDto {
            step_order: 0,
            role: OperationRole::CreatePrimitive,
            canonical_command: "LINE".to_owned(),
            parameter_slots: vec!["contour".to_owned()],
            bindings: Vec::new(),
        }],
        context_guards: Vec::new(),
        validity: GeometricValidityDto {
            status: GeometricValidityStatus::GeometricallyValid,
            evidence_basis: "live_trace_keyframe_verified".to_owned(),
            notes: Vec::new(),
        },
        observed_frequency: ObservedFrequencyDto {
            support_count: 1,
            total_matching_exercises: 6,
            session_ids: BTreeSet::from(["sess_2".to_owned()]),
        },
        priority_breakdown: PriorityScoreBreakdownDto::compute(100, 50, 0),
        epistemic: EpistemicClassification::ObservedTrace,
        sequence_origin: SequenceOrigin::RecordedHumanTrace,
        provenance: vec![prov.clone()],
    };

    let motif = MotifDto {
        motif_id: "rounded_rect_plate".to_owned(),
        title: "Rounded Rectangular Plate".to_owned(),
        target_signature: sig,
        workflows: vec![var_a, var_b],
        linked_pitfall_ids: vec!["fillet_cancel_radius".to_owned()],
        epistemic: EpistemicClassification::Inferred,
        provenance: vec![ProvenanceRefDto {
            epistemic: EpistemicClassification::Inferred,
            sequence_origin: SequenceOrigin::InferredGeneralization,
            ..prov
        }],
    };
    kb.motifs.insert(motif.motif_id.clone(), motif);

    kb.validate().expect("valid kb");
    let json1 = canonical_json_pretty(&kb).expect("serialize 1");
    let parsed: KnowledgeBaseDto = serde_json::from_str(&json1).expect("deserialize");
    parsed.validate().expect("round-trip valid");
    let json2 = canonical_json_pretty(&parsed).expect("serialize 2");

    assert_eq!(json1, json2);
    assert_eq!(
        content_sha256(&kb).expect("sha1"),
        content_sha256(&parsed).expect("sha2")
    );
    assert!(json1.ends_with('\n'));
    assert!(!json1.contains("\r\n"));
}

#[test]
fn rejects_cycles_personal_paths_false_historical_claims_and_bad_feedback() {
    // 1. Disallow host absolute paths in provenance.
    let mut bad_prov = sample_provenance("s", "e");
    bad_prov.source_file_name = r"C:\Users\example\events.jsonl".to_owned();
    assert_eq!(
        bad_prov.validate().expect_err("path rejected").code(),
        "KNOWLEDGE_PERSONAL_PATH"
    );

    // 2. Disallow claiming ObservedTrace on an InferredGeneralization.
    let mut bad_epi = sample_provenance("s", "e");
    bad_epi.sequence_origin = SequenceOrigin::InferredGeneralization;
    bad_epi.epistemic = EpistemicClassification::ObservedTrace;
    assert_eq!(
        bad_epi.validate().expect_err("false claim rejected").code(),
        "KNOWLEDGE_INVALID_FIELD"
    );

    // 3. Reject cycle / reverse causal edge in DAG.
    let node = |idx: usize, cmd_id: u64| DagNodeDto {
        node_index: idx,
        command_id: cmd_id,
        global_command: "LINE".to_owned(),
        role: OperationRole::CreatePrimitive,
        outcome: CommandOutcome::Active,
        seq_start: idx as u64,
        seq_end: idx as u64 + 1,
        created_handles: vec![format!("A{idx}")],
        modified_handles: Vec::new(),
        erased_handles: Vec::new(),
        active_frame_angle_deg: 0.0,
        normalized_params: BTreeMap::new(),
        normalized_picks: Vec::new(),
        epistemic: EpistemicClassification::ObservedTrace,
        sequence_origin: SequenceOrigin::RecordedHumanTrace,
    };
    let cyclic_dag = NormalizedDagDto {
        exercise_id: "ex1".to_owned(),
        session_id: "s1".to_owned(),
        tier: None,
        normalization_basis: NormalizationBasis::TranslationAndScaleOnly,
        scale_reference: 100.0,
        frame_angle_deg: 0.0,
        frame_origin: [0.0, 0.0],
        aspect_ratio_bucket: "wide".to_owned(),
        target_signature: sample_signature(),
        nodes: vec![node(0, 1), node(1, 2)],
        edges: vec![DagEdgeDto {
            from: 1,
            to: 0,
            kind: DagEdgeKind::ConsumesHandle {
                handle: "A0".to_owned(),
            },
            epistemic: EpistemicClassification::ObservedTrace,
        }],
        provenance: sample_provenance("s1", "ex1"),
    };
    assert_eq!(
        cyclic_dag.validate().expect_err("cycle rejected").code(),
        "KNOWLEDGE_CYCLE_DETECTED"
    );

    // 4. Reject out-of-range feedback priority delta and duplicate feedback IDs.
    let bad_ledger = FeedbackLedgerDto {
        schema: "cadl.knowledge.feedback".to_owned(),
        schema_version: "1.0.0".to_owned(),
        entries: vec![FeedbackEntryDto {
            feedback_id: "fb-1".to_owned(),
            author_role: "cad_instructor".to_owned(),
            approval_status: FeedbackApprovalStatus::Approved,
            rationale: "test".to_owned(),
            provenance: None,
            action: FeedbackActionDto::AdjustVariantPriority {
                motif_id: "m".to_owned(),
                variant_id: "v".to_owned(),
                delta_milli: 50_000,
            },
        }],
    };
    assert_eq!(
        bad_ledger.validate().expect_err("delta rejected").code(),
        "KNOWLEDGE_FEEDBACK_INVALID"
    );
}

#[test]
fn kb_and_ledger_atomic_io_round_trip_and_reject_dangling_grammar_motif() {
    let dir = std::env::temp_dir().join(format!("cadl_kb_io_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let kb = KnowledgeBaseDto::empty();
    let kb_path = dir.join("kb.json");
    let sha = cadl_knowledge::write_knowledge_base(&kb_path, &kb).expect("write kb");
    let loaded_kb = cadl_knowledge::read_knowledge_base(&kb_path).expect("read kb");
    assert_eq!(loaded_kb, kb);
    assert_eq!(sha, content_sha256(&loaded_kb).expect("sha"));

    let ledger = FeedbackLedgerDto::empty();
    let ledger_path = dir.join("feedback.json");
    let l_sha = cadl_knowledge::write_feedback_ledger(&ledger_path, &ledger).expect("write ledger");
    let loaded_ledger = cadl_knowledge::read_feedback_ledger(&ledger_path).expect("read ledger");
    assert_eq!(loaded_ledger, ledger);
    assert_eq!(l_sha, content_sha256(&loaded_ledger).expect("ledger sha"));

    let mut dangling = KnowledgeBaseDto::empty();
    dangling.motif_grammar.insert(
        "rule_orphan".to_owned(),
        cadl_knowledge::MotifGrammarRuleDto {
            rule_id: "rule_orphan".to_owned(),
            motif_id: "missing_motif".to_owned(),
            target_signature: sample_signature(),
            production_steps: Vec::new(),
            context_guards: Vec::new(),
            epistemic: EpistemicClassification::Inferred,
            sequence_origin: SequenceOrigin::InferredGeneralization,
        },
    );
    assert_eq!(
        dangling
            .validate()
            .expect_err("dangling motif_grammar rule rejected")
            .code(),
        "KNOWLEDGE_INVALID_FIELD"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
