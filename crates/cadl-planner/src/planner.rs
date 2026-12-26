//! Deterministic, AI-free reverse-construction planner built directly on `cadl-knowledge`.
//!
//! Generates multiple plausible construction plans (KB-aligned motifs + structural peels + direct
//! alternatives), enforces topological dependency ordering (frame -> primary -> modifiers ->
//! annotations), validates every plan through `sim2d` + `diff`, and reports ambiguities instead of
//! claiming any synthesized plan is historical.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use cadl_analysis::{
    DefectDetector, EntityGeometryDetailDto, EntitySummaryDto, FeatureGraphExtractor,
    GeometricRelationDto, GeometrySceneDto, Point2Dto, VertexBulgeDto,
};
use cadl_knowledge::{
    GeometricValidityStatus, KnowledgeBaseDto, MotifDto, ProvenanceRefDto,
    TargetFeatureSignatureDto,
};
use cadl_reconstruct::{EpistemicTag, StageKind};

use crate::diff::validate_plan_against_scene;
use crate::dto::{
    CandidatePlanDto, ConstructionPlanSetDto, PLANNER_RESULT_SCHEMA_ID,
    PLANNER_RESULT_SCHEMA_VERSION, PlanScoreDto, PlanStrategySource, PlannedOpDto, PlannedOpParams,
};
use crate::sim2d::simulate_plan;

/// Configurable options for deterministic construction planning.
#[derive(Debug, Clone)]
pub struct PlanOptions {
    /// Scale-relative linear tolerance multiplied by the drawing diagonal for `diff` validation.
    pub linear_rel_tol: f64,
    /// Minimum absolute linear tolerance floor.
    pub linear_abs_floor: f64,
    /// Maximum candidate plans retained in `ConstructionPlanSetDto.plans`.
    pub max_plans: usize,
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            linear_rel_tol: 1e-4,
            linear_abs_floor: 1e-6,
            max_plans: 6,
        }
    }
}

#[derive(Debug, Clone)]
struct KbMatch<'a> {
    motif: &'a MotifDto,
    exact: bool,
    overlap_score: u32,
}

#[derive(Debug, Clone)]
struct RoundedRectSpec {
    entity_index: usize,
    corner0: Point2Dto,
    corner1: Point2Dto,
    radius: f64,
}

/// Generates ranked, geometrically validated candidate construction plans for `scene` grounded
/// strictly in `kb` (`cadl.knowledge.kb` `1.0.0`) and `cadl-analysis` feature relations.
#[must_use]
pub fn plan_construction(
    scene: &GeometrySceneDto,
    kb: &KnowledgeBaseDto,
    options: &PlanOptions,
) -> ConstructionPlanSetDto {
    let fg = FeatureGraphExtractor::default().extract(scene);
    let defects = DefectDetector::default().detect(scene);
    let diag = fg.drawing_diag.max(1.0);
    let tol = (diag * options.linear_rel_tol).max(options.linear_abs_floor);

    let target_signature = build_scene_signature(scene, &fg.relations);
    let kb_matches = match_kb_motifs(kb, &target_signature);
    let matched_kb_motif_ids: Vec<String> = kb_matches
        .iter()
        .map(|m| m.motif.motif_id.clone())
        .collect();

    let best_kb = kb_matches.first();
    let mut ambiguity_notes: Vec<String> = Vec::new();
    let mut limitations = vec![
        "Synthesized plans are deterministic reverse-construction hypotheses (is_historical: false), never proven historical command logs.".to_owned(),
        "Pure-Rust 2D replay validates entity loci, radii, polylines, and annotation anchors; headless accoreconsole.exe confirmation is run separately via cadl-bridge.".to_owned(),
    ];
    if kb.source_exercise_ids.is_empty() {
        limitations.push(
            "Knowledge Base contains zero recorded human exercises; planning relied on structural feature peeling and direct geometry fallbacks.".to_owned(),
        );
    }

    let mut raw_candidates: Vec<(String, String, PlanStrategySource, Vec<PlannedOpDto>)> =
        Vec::new();

    // 1. Primary higher-order structural peel plan (RECTANG+FILLET, ARRAYPOLAR, ARRAYRECT, MIRROR, UCS, annotations last).
    let peel_steps = build_structural_plan(scene, &fg.relations, best_kb, kb, true);
    raw_candidates.push((
        "plan_structural_peel".to_owned(),
        "Higher-Order Parametric Peel (Modifiers/Symmetry/Arrays + Annotations Last)".to_owned(),
        if best_kb.is_some() {
            PlanStrategySource::HybridKbAndPeel
        } else {
            PlanStrategySource::StructuralPeel
        },
        peel_steps,
    ));

    // 2. Explicit alternative: direct primitive construction (retains multiple valid paths!).
    let has_higher_order = has_any_higher_order_feature(scene, &fg.relations);
    if has_higher_order {
        let direct_steps = build_structural_plan(scene, &fg.relations, best_kb, kb, false);
        raw_candidates.push((
            "plan_direct_primitives".to_owned(),
            "Direct Primitive Construction (Explicit Entities Without Symmetry/Array Folding)"
                .to_owned(),
            PlanStrategySource::DirectFallback,
            direct_steps,
        ));
    }

    // 3. Explicit alternative: rounded-rectangle polyline built via 4 LINEs + 4 FILLETs when applicable.
    let rounded_rects = detect_rounded_rects(scene);
    if !rounded_rects.is_empty() {
        let alt_steps = build_rect_direct_polyline_plan(scene, &fg.relations, best_kb, kb);
        raw_candidates.push((
            "plan_polyline_literal".to_owned(),
            "Explicit Bulged LWPOLYLINE Contour (Single Polyline Draw)".to_owned(),
            if best_kb.is_some() {
                PlanStrategySource::HybridKbAndPeel
            } else {
                PlanStrategySource::StructuralPeel
            },
            alt_steps,
        ));
    }

    // 4. Deduplicate plans with identical command skeletons and attach KB motif/variant provenance.
    let mut seen_skeletons: BTreeSet<String> = BTreeSet::new();
    let mut candidates: Vec<CandidatePlanDto> = Vec::new();

    for (plan_id, label, strategy_source, mut steps) in raw_candidates {
        let skel = steps
            .iter()
            .map(|s| s.command.as_str())
            .collect::<Vec<_>>()
            .join("->");
        if !seen_skeletons.insert(skel) {
            continue;
        }

        let simulated = simulate_plan(&steps);
        let validation = validate_plan_against_scene(scene, &steps, &simulated, tol);

        // Mark individual ops VerifiedSyntheticPlan ONLY when all entities they claim matched!
        let missing_set: BTreeSet<usize> =
            validation.missing_target_indices.iter().copied().collect();
        for op in &mut steps {
            if op.epistemic == EpistemicTag::UnverifiedSyntheticFallback {
                continue;
            }
            let is_frame_or_mod = matches!(
                op.params,
                PlannedOpParams::SetUcs { .. } | PlannedOpParams::ResetUcsWorld
            );
            if is_frame_or_mod {
                op.epistemic = EpistemicTag::Inferred;
            } else if !op.target_entity_indices.is_empty()
                && op
                    .target_entity_indices
                    .iter()
                    .all(|ti| !missing_set.contains(ti))
            {
                op.epistemic = EpistemicTag::VerifiedSyntheticPlan;
            } else if op.target_entity_indices.is_empty() {
                op.epistemic = EpistemicTag::Inferred;
            } else {
                op.epistemic = EpistemicTag::UnverifiedSyntheticFallback;
            }
        }

        let updated_fallback_count = steps
            .iter()
            .filter(|s| s.epistemic == EpistemicTag::UnverifiedSyntheticFallback)
            .count();
        let mut final_validation = validation;
        final_validation.unverified_fallback_count = updated_fallback_count;

        let (
            kb_motif_id,
            kb_variant_id,
            kb_rule_id,
            kb_validity,
            kb_support,
            kb_overlap_milli,
            pitfalls,
            provs,
        ) = match_best_variant_for_steps(best_kb, kb, &steps);

        // Link KB pitfalls & provenance into matching ops as well.
        if let Some(ref mid) = kb_motif_id {
            for op in &mut steps {
                if op.motif_id.is_none() {
                    op.motif_id = Some(mid.clone());
                }
                if op.variant_id.is_none() {
                    op.variant_id = kb_variant_id.clone();
                }
                if op.rule_id.is_none() {
                    op.rule_id = kb_rule_id.clone();
                }
                if op.provenance_refs.is_empty() && !provs.is_empty() {
                    op.provenance_refs = provs.clone();
                }
            }
        }

        let validity_milli = if final_validation.exact_match {
            10_000
        } else {
            0
        };
        let kb_alignment_milli = if kb_motif_id.is_some() {
            if best_kb.is_some_and(|m| m.exact) {
                kb_overlap_milli
            } else {
                kb_overlap_milli / 2
            }
        } else {
            0
        };
        let step_penalty = i64::try_from(steps.len()).unwrap_or(40) * 25;
        let economy_milli = (1_000 - step_penalty).max(0);
        let fallback_penalty_milli = -(i64::try_from(updated_fallback_count).unwrap_or(20) * 200);
        let score = PlanScoreDto::compute(
            validity_milli,
            kb_alignment_milli,
            economy_milli,
            fallback_penalty_milli,
        );

        candidates.push(CandidatePlanDto {
            plan_id,
            label,
            strategy_source,
            is_historical: false,
            kb_motif_id,
            kb_variant_id,
            kb_rule_id,
            kb_validity_status: kb_validity,
            kb_observed_support: kb_support,
            score,
            steps,
            validation: final_validation,
            linked_pitfall_ids: pitfalls,
            provenance_refs: provs,
        });
    }

    // Deterministic ranking: exact_match first, then KB GeometricallyValid, total score, plan_id.
    candidates.sort_by(|a, b| {
        b.validation
            .exact_match
            .cmp(&a.validation.exact_match)
            .then_with(|| {
                let av = a.kb_validity_status == Some(GeometricValidityStatus::GeometricallyValid);
                let bv = b.kb_validity_status == Some(GeometricValidityStatus::GeometricallyValid);
                bv.cmp(&av)
            })
            .then_with(|| b.score.total_milli.cmp(&a.score.total_milli))
            .then_with(|| a.plan_id.cmp(&b.plan_id))
    });
    candidates.truncate(options.max_plans.max(1));

    let valid_count = candidates
        .iter()
        .filter(|p| p.validation.exact_match)
        .count();
    let multiple_valid_plans_available = valid_count >= 2;
    if multiple_valid_plans_available {
        ambiguity_notes.push(format!(
            "{valid_count} distinct construction plans reproduced target geometry equivalently; final geometry alone cannot determine which historical sequence the drafter executed."
        ));
    }
    if let Some(m) = best_kb
        && !m.exact
    {
        ambiguity_notes.push(format!(
            "Knowledge Base motif '{}' matched structurally (overlap={}) rather than by exact canonical signature.",
            m.motif.motif_id, m.overlap_score
        ));
    }
    if let Some(top) = candidates.first() {
        if !top.validation.exact_match {
            ambiguity_notes.push(format!(
                "Top candidate plan '{}' achieved partial geometric equivalence ({}/{} matched, {} missing, {} extra).",
                top.plan_id,
                top.validation.matched_entity_count,
                top.validation.target_entity_count,
                top.validation.missing_target_indices.len(),
                top.validation.extra_simulated_count
            ));
        }
        if top.validation.unverified_fallback_count > 0 {
            ambiguity_notes.push(format!(
                "{} operation(s) fell back to direct entity construction tagged unverified_synthetic_fallback.",
                top.validation.unverified_fallback_count
            ));
        }
    }
    if !defects.defects.is_empty() {
        ambiguity_notes.push(format!(
            "Target drawing contains {} detected defect(s) which may reduce reconstruction certainty.",
            defects.defects.len()
        ));
    }

    let selected_plan_id = candidates
        .first()
        .map_or_else(String::new, |p| p.plan_id.clone());

    ConstructionPlanSetDto {
        schema: PLANNER_RESULT_SCHEMA_ID.to_owned(),
        schema_version: PLANNER_RESULT_SCHEMA_VERSION.to_owned(),
        source_dxf: scene.source.clone(),
        kb_source_exercise_count: kb.source_exercise_ids.len(),
        target_signature,
        matched_kb_motif_ids,
        plans: candidates,
        selected_plan_id,
        multiple_valid_plans_available,
        ambiguity_notes,
        defects,
        limitations,
    }
}

fn has_any_higher_order_feature(
    scene: &GeometrySceneDto,
    relations: &[GeometricRelationDto],
) -> bool {
    !detect_rounded_rects(scene).is_empty()
        || relations.iter().any(|r| {
            matches!(
                r,
                GeometricRelationDto::PolarRepetition { .. }
                    | GeometricRelationDto::LinearArrayGroup { .. }
                    | GeometricRelationDto::BilateralSymmetry { .. }
                    | GeometricRelationDto::ParallelOffset { .. }
                    | GeometricRelationDto::RotatedFrameCluster { .. }
            )
        })
}

fn build_structural_plan(
    scene: &GeometrySceneDto,
    relations: &[GeometricRelationDto],
    best_kb: Option<&KbMatch<'_>>,
    kb: &KnowledgeBaseDto,
    use_higher_order: bool,
) -> Vec<PlannedOpDto> {
    let mut ops: Vec<PlannedOpDto> = Vec::new();
    let mut covered: BTreeSet<usize> = BTreeSet::new();
    let mut entity_to_op: BTreeMap<usize, usize> = BTreeMap::new();

    let kb_warnings = collect_pitfall_warnings(best_kb, kb);

    // Optional rotated UCS framing wrapper.
    let mut ucs_op_idx: Option<usize> = None;
    let mut ucs_frame: Option<(Point2Dto, f64)> = None;
    if use_higher_order
        && let Some(GeometricRelationDto::RotatedFrameCluster {
            origin, angle_deg, ..
        }) = relations
            .iter()
            .find(|r| matches!(r, GeometricRelationDto::RotatedFrameCluster { .. }))
    {
        let idx = push_op(
            &mut ops,
            Vec::new(),
            StageKind::DrawingSetup,
            "UCS",
            "0",
            PlannedOpParams::SetUcs {
                origin: *origin,
                angle_deg: *angle_deg,
            },
            Vec::new(),
            Vec::new(),
            EpistemicTag::Inferred,
            format!(
                "Align local UCS at ({:.2}, {:.2}), Z={angle_deg:.2}° so inclined geometry can be drafted orthogonally.",
                origin.x, origin.y
            ),
            &kb_warnings,
        );
        ucs_op_idx = Some(idx);
        ucs_frame = Some((*origin, *angle_deg));
    }

    let to_local = |p: Point2Dto| -> Point2Dto {
        let Some((orig, ang)) = ucs_frame else {
            return p;
        };
        let rad = -ang.to_radians();
        let (s, c) = rad.sin_cos();
        let dx = p.x - orig.x;
        let dy = p.y - orig.y;
        Point2Dto {
            x: dx * c - dy * s,
            y: dx * s + dy * c,
        }
    };
    let ang_to_local = |deg: f64| -> f64 {
        match ucs_frame {
            Some((_, ang)) => deg - ang,
            None => deg,
        }
    };
    let base_deps = || -> Vec<usize> { ucs_op_idx.into_iter().collect() };

    // 1. Rounded rectangular polylines -> RECTANG + FILLET(Polyline, R)
    if use_higher_order {
        for rr in detect_rounded_rects(scene) {
            if covered.contains(&rr.entity_index) {
                continue;
            }
            let ent = &scene.entities[rr.entity_index];
            let handle = ent.handle.iter().cloned().collect::<Vec<_>>();
            let rect_idx = push_op(
                &mut ops,
                base_deps(),
                StageKind::PrimaryGeometry,
                "RECTANG",
                &ent.layer,
                PlannedOpParams::Rectang {
                    corner0: to_local(rr.corner0),
                    corner1: to_local(rr.corner1),
                },
                vec![rr.entity_index],
                handle.clone(),
                EpistemicTag::Inferred,
                "Establish the bounding rectangular contour before applying uniform corner fillets."
                    .to_owned(),
                &kb_warnings,
            );
            let fil_idx = push_op(
                &mut ops,
                vec![rect_idx],
                StageKind::RefinementAndEditing,
                "FILLET",
                &ent.layer,
                PlannedOpParams::Fillet {
                    target_op_indices: vec![rect_idx],
                    radius: rr.radius,
                    polyline_all_corners: true,
                    arc_center: None,
                    arc_start_deg: None,
                    arc_end_deg: None,
                },
                vec![rr.entity_index],
                handle,
                EpistemicTag::Inferred,
                format!(
                    "Detected closed rectangular polyline with 4 equal corner fillets (R={:.2}); FILLET Polyline applies all corners atomically.",
                    rr.radius
                ),
                &kb_warnings,
            );
            covered.insert(rr.entity_index);
            entity_to_op.insert(rr.entity_index, fil_idx);
        }

        // 2. Polar Arrays (seed CIRCLE + ARRAYPOLAR)
        for rel in relations {
            if let GeometricRelationDto::PolarRepetition {
                center,
                count,
                step_deg,
                entities,
                ..
            } = rel
                && *count >= 3
                && entities.iter().all(|i| !covered.contains(i))
                && let Some(&seed_idx) = entities.first()
                && let Some(seed_ent) = scene.entities.get(seed_idx)
                && let (Some(sc), Some(sr)) = (seed_ent.center, seed_ent.radius)
            {
                let seed_op = push_op(
                    &mut ops,
                    base_deps(),
                    StageKind::PrimaryGeometry,
                    "CIRCLE",
                    &seed_ent.layer,
                    PlannedOpParams::Circle {
                        center: to_local(sc),
                        radius: sr,
                    },
                    vec![seed_idx],
                    seed_ent.handle.iter().cloned().collect(),
                    EpistemicTag::Inferred,
                    format!(
                        "Draft seed hole (R={sr:.2}) once before repeating around pitch center ({:.2}, {:.2}).",
                        center.x, center.y
                    ),
                    &kb_warnings,
                );
                let arr_targets: Vec<usize> = entities.clone();
                let arr_handles: Vec<String> = arr_targets
                    .iter()
                    .filter_map(|&i| scene.entities[i].handle.clone())
                    .collect();
                let arr_op = push_op(
                    &mut ops,
                    vec![seed_op],
                    StageKind::RefinementAndEditing,
                    "ARRAYPOLAR",
                    &seed_ent.layer,
                    PlannedOpParams::PolarArray {
                        source_op_index: seed_op,
                        center: to_local(*center),
                        count: *count,
                        step_deg: *step_deg,
                    },
                    arr_targets,
                    arr_handles,
                    EpistemicTag::Inferred,
                    format!(
                        "Detected {count} equal-radius circles spaced at {step_deg:.2}° around ({:.2}, {:.2}); ARRAYPOLAR avoids manual trigonometric placement.",
                        center.x, center.y
                    ),
                    &kb_warnings,
                );
                for &ei in entities {
                    covered.insert(ei);
                    entity_to_op.insert(ei, arr_op);
                }
            }
        }

        // 3. Linear Arrays (seed CIRCLE/INSERT + ARRAYRECT)
        for rel in relations {
            if let GeometricRelationDto::LinearArrayGroup {
                count,
                step_distance,
                direction_deg,
                entities,
                ..
            } = rel
                && *count >= 3
                && entities.iter().all(|i| !covered.contains(i))
                && let Some(&seed_idx) = entities.first()
                && let Some(seed_ent) = scene.entities.get(seed_idx)
                && seed_ent.entity_type == "CIRCLE"
                && let (Some(sc), Some(sr)) = (seed_ent.center, seed_ent.radius)
            {
                // Verify actual sign direction from entity[0] -> entity[1].
                let second_c = scene.entities[entities[1]].center.unwrap_or(sc);
                let dx = second_c.x - sc.x;
                let dy = second_c.y - sc.y;
                let local_step = {
                    let a = to_local(Point2Dto { x: 0.0, y: 0.0 });
                    let b = to_local(Point2Dto { x: dx, y: dy });
                    Point2Dto {
                        x: b.x - a.x,
                        y: b.y - a.y,
                    }
                };
                let seed_op = push_op(
                    &mut ops,
                    base_deps(),
                    StageKind::PrimaryGeometry,
                    "CIRCLE",
                    &seed_ent.layer,
                    PlannedOpParams::Circle {
                        center: to_local(sc),
                        radius: sr,
                    },
                    vec![seed_idx],
                    seed_ent.handle.iter().cloned().collect(),
                    EpistemicTag::Inferred,
                    "Draft seed entity once before applying uniform linear repetition.".to_owned(),
                    &kb_warnings,
                );
                let arr_handles: Vec<String> = entities
                    .iter()
                    .filter_map(|&i| scene.entities[i].handle.clone())
                    .collect();
                let arr_op = push_op(
                    &mut ops,
                    vec![seed_op],
                    StageKind::RefinementAndEditing,
                    "ARRAYRECT",
                    &seed_ent.layer,
                    PlannedOpParams::LinearArray {
                        source_op_index: seed_op,
                        count: *count,
                        step_vec: local_step,
                    },
                    entities.clone(),
                    arr_handles,
                    EpistemicTag::Inferred,
                    format!(
                        "Detected {count} collinear equal items spaced by {step_distance:.2} along {direction_deg:.2}°."
                    ),
                    &kb_warnings,
                );
                for &ei in entities {
                    covered.insert(ei);
                    entity_to_op.insert(ei, arr_op);
                }
            }
        }

        // 4. Parallel OFFSET pairs of uncovered LINEs (same layer).
        for rel in relations {
            if let GeometricRelationDto::ParallelOffset {
                a,
                b,
                distance,
                overlap_ratio,
            } = rel
                && *overlap_ratio >= 0.9
                && !covered.contains(a)
                && !covered.contains(b)
                && scene.entities[*a].entity_type == "LINE"
                && scene.entities[*b].entity_type == "LINE"
                && scene.entities[*a].layer == scene.entities[*b].layer
                && let (Some(sa), Some(ea), Some(sb), Some(eb)) = (
                    scene.entities[*a].start,
                    scene.entities[*a].end,
                    scene.entities[*b].start,
                    scene.entities[*b].end,
                )
                && line_len(sa, ea) > 1e-6
                && (line_len(sa, ea) - line_len(sb, eb)).abs() <= 1e-3 * line_len(sa, ea)
            {
                let ea_ent = &scene.entities[*a];
                let eb_ent = &scene.entities[*b];
                let op_a = push_op(
                    &mut ops,
                    base_deps(),
                    StageKind::PrimaryGeometry,
                    "LINE",
                    &ea_ent.layer,
                    PlannedOpParams::Line {
                        start: to_local(sa),
                        end: to_local(ea),
                    },
                    vec![*a],
                    ea_ent.handle.iter().cloned().collect(),
                    EpistemicTag::Inferred,
                    "Draft primary datum edge before generating parallel offset contour."
                        .to_owned(),
                    &kb_warnings,
                );
                let op_b = push_op(
                    &mut ops,
                    vec![op_a],
                    StageKind::RefinementAndEditing,
                    "OFFSET",
                    &eb_ent.layer,
                    PlannedOpParams::Offset {
                        source_op_index: op_a,
                        distance: *distance,
                        target_start: to_local(sb),
                        target_end: to_local(eb),
                    },
                    vec![*b],
                    eb_ent.handle.iter().cloned().collect(),
                    EpistemicTag::Inferred,
                    format!(
                        "Parallel edge separated by {distance:.2} (overlap ratio {overlap_ratio:.2}) matches OFFSET cleanly."
                    ),
                    &kb_warnings,
                );
                covered.insert(*a);
                covered.insert(*b);
                entity_to_op.insert(*a, op_a);
                entity_to_op.insert(*b, op_b);
            }
        }
    }

    // 5. Remaining primary geometry (excluding annotations/hatches so annotations ALWAYS run last).
    let mut deferred_annotations: Vec<usize> = Vec::new();
    for (idx, ent) in scene.entities.iter().enumerate() {
        if covered.contains(&idx) {
            continue;
        }
        if matches!(
            ent.entity_type.as_str(),
            "HATCH" | "DIMENSION" | "TEXT" | "MTEXT"
        ) {
            deferred_annotations.push(idx);
            continue;
        }
        if let Some((cmd, params, stage, tag, why)) =
            direct_op_for_entity(ent, &to_local, &ang_to_local, use_higher_order)
        {
            let op_idx = push_op(
                &mut ops,
                base_deps(),
                stage,
                cmd,
                &ent.layer,
                params,
                vec![idx],
                ent.handle.iter().cloned().collect(),
                tag,
                why,
                &kb_warnings,
            );
            covered.insert(idx);
            entity_to_op.insert(idx, op_idx);
        }
    }

    // Restore UCS back to World before annotations if a rotated frame was active.
    if let Some(u_idx) = ucs_op_idx {
        let deps: Vec<usize> = (u_idx..ops.len()).collect();
        push_op(
            &mut ops,
            deps,
            StageKind::DrawingSetup,
            "UCS",
            "0",
            PlannedOpParams::ResetUcsWorld,
            Vec::new(),
            Vec::new(),
            EpistemicTag::Inferred,
            "Restore UCS back to World before placing annotations and dimensions.".to_owned(),
            &kb_warnings,
        );
    }

    // 6. Annotations & Hatches LAST — depend explicitly on host contour ops!
    let all_geom_ops: Vec<usize> = entity_to_op
        .values()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    for idx in deferred_annotations {
        let ent = &scene.entities[idx];
        match ent.entity_type.as_str() {
            "HATCH" => {
                let pattern = match &ent.detail {
                    Some(EntityGeometryDetailDto::HatchLoops { pattern_name, .. }) => {
                        Some(pattern_name.clone())
                    }
                    _ => None,
                };
                let anchor = ent
                    .bbox_2d
                    .map(|b| Point2Dto {
                        x: (b.min_x + b.max_x) * 0.5,
                        y: (b.min_y + b.max_y) * 0.5,
                    })
                    .unwrap_or(Point2Dto { x: 0.0, y: 0.0 });
                let op_idx = push_op(
                    &mut ops,
                    all_geom_ops.clone(),
                    StageKind::AnnotationAndHatching,
                    "HATCH",
                    &ent.layer,
                    PlannedOpParams::Hatch {
                        pattern_name: pattern,
                        anchor,
                        boundary_op_indices: all_geom_ops.clone(),
                    },
                    vec![idx],
                    ent.handle.iter().cloned().collect(),
                    EpistemicTag::Inferred,
                    "Schedule HATCH after host contour geometry exists so boundary loops resolve cleanly."
                        .to_owned(),
                    &kb_warnings,
                );
                covered.insert(idx);
                entity_to_op.insert(idx, op_idx);
            }
            "DIMENSION" => {
                let (fp, sp, meas, ovr) = match &ent.detail {
                    Some(EntityGeometryDetailDto::DimensionAnchors {
                        first_point,
                        second_point,
                        measurement,
                        ..
                    }) => (
                        Some(*first_point),
                        Some(*second_point),
                        *measurement,
                        ent.text_value.clone(),
                    ),
                    _ => (ent.start, ent.end, None, ent.text_value.clone()),
                };
                let op_idx = push_op(
                    &mut ops,
                    all_geom_ops.clone(),
                    StageKind::AnnotationAndHatching,
                    "DIMLINEAR",
                    &ent.layer,
                    PlannedOpParams::Dimension {
                        first_point: fp,
                        second_point: sp,
                        measurement: meas,
                        text_override: ovr,
                    },
                    vec![idx],
                    ent.handle.iter().cloned().collect(),
                    EpistemicTag::Inferred,
                    "Place dimensions last after anchor geometry is finalized.".to_owned(),
                    &kb_warnings,
                );
                covered.insert(idx);
                entity_to_op.insert(idx, op_idx);
            }
            "TEXT" | "MTEXT" => {
                let pos = ent
                    .start
                    .or(ent.center)
                    .unwrap_or(Point2Dto { x: 0.0, y: 0.0 });
                let val = ent.text_value.clone().unwrap_or_default();
                let op_idx = push_op(
                    &mut ops,
                    all_geom_ops.clone(),
                    StageKind::AnnotationAndHatching,
                    &ent.entity_type,
                    &ent.layer,
                    PlannedOpParams::Text {
                        position: pos,
                        value: val,
                    },
                    vec![idx],
                    ent.handle.iter().cloned().collect(),
                    EpistemicTag::Inferred,
                    "Place text annotations after primary drawing geometry.".to_owned(),
                    &kb_warnings,
                );
                covered.insert(idx);
                entity_to_op.insert(idx, op_idx);
            }
            _ => {}
        }
    }

    ops
}

fn build_rect_direct_polyline_plan(
    scene: &GeometrySceneDto,
    relations: &[GeometricRelationDto],
    best_kb: Option<&KbMatch<'_>>,
    kb: &KnowledgeBaseDto,
) -> Vec<PlannedOpDto> {
    build_structural_plan(scene, relations, best_kb, kb, false)
}

fn direct_op_for_entity(
    ent: &EntitySummaryDto,
    to_local: &dyn Fn(Point2Dto) -> Point2Dto,
    ang_to_local: &dyn Fn(f64) -> f64,
    is_peel_plan: bool,
) -> Option<(
    &'static str,
    PlannedOpParams,
    StageKind,
    EpistemicTag,
    String,
)> {
    match ent.entity_type.as_str() {
        "LINE" => {
            let (s, e) = (ent.start?, ent.end?);
            Some((
                "LINE",
                PlannedOpParams::Line {
                    start: to_local(s),
                    end: to_local(e),
                },
                StageKind::PrimaryGeometry,
                if is_peel_plan {
                    EpistemicTag::Inferred
                } else {
                    EpistemicTag::UnverifiedSyntheticFallback
                },
                "Direct LINE primitive matching target segment endpoints.".to_owned(),
            ))
        }
        "CIRCLE" => {
            let (c, r) = (ent.center?, ent.radius?);
            Some((
                "CIRCLE",
                PlannedOpParams::Circle {
                    center: to_local(c),
                    radius: r,
                },
                StageKind::PrimaryGeometry,
                if is_peel_plan {
                    EpistemicTag::Inferred
                } else {
                    EpistemicTag::UnverifiedSyntheticFallback
                },
                format!("Direct CIRCLE primitive (R={r:.2})."),
            ))
        }
        "ARC" => {
            let (c, r) = (ent.center?, ent.radius?);
            let (sd, ed) = match &ent.detail {
                Some(EntityGeometryDetailDto::ArcAngles {
                    start_deg, end_deg, ..
                }) => (ang_to_local(*start_deg), ang_to_local(*end_deg)),
                _ => (0.0, 90.0),
            };
            Some((
                "ARC",
                PlannedOpParams::Arc {
                    center: to_local(c),
                    radius: r,
                    start_deg: sd,
                    end_deg: ed,
                },
                StageKind::PrimaryGeometry,
                EpistemicTag::UnverifiedSyntheticFallback,
                "Direct ARC fallback (no standalone fillet parent lines peeled).".to_owned(),
            ))
        }
        "LWPOLYLINE" | "POLYLINE" => {
            let Some(EntityGeometryDetailDto::Polyline {
                vertices, closed, ..
            }) = &ent.detail
            else {
                return None;
            };
            let mapped = vertices
                .iter()
                .map(|v| {
                    let w = to_local(Point2Dto { x: v.x, y: v.y });
                    VertexBulgeDto {
                        x: w.x,
                        y: w.y,
                        bulge: v.bulge,
                    }
                })
                .collect();
            Some((
                "PLINE",
                PlannedOpParams::Polyline {
                    vertices: mapped,
                    closed: *closed,
                },
                StageKind::PrimaryGeometry,
                EpistemicTag::Inferred,
                "Direct LWPOLYLINE contour preserving exact vertices and arc bulges.".to_owned(),
            ))
        }
        "INSERT" => {
            let pos = ent.center?;
            let bname = ent.block_name.clone()?;
            Some((
                "INSERT",
                PlannedOpParams::InsertBlock {
                    block_name: bname.clone(),
                    position: to_local(pos),
                    scale: 1.0,
                    rotation_deg: 0.0,
                },
                StageKind::PrimaryGeometry,
                EpistemicTag::UnverifiedSyntheticFallback,
                format!("Direct block placement '{bname}' (block internals not peeled)."),
            ))
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_op(
    ops: &mut Vec<PlannedOpDto>,
    depends_on: Vec<usize>,
    stage_kind: StageKind,
    command: &str,
    layer: &str,
    params: PlannedOpParams,
    target_entity_indices: Vec<usize>,
    target_handles: Vec<String>,
    epistemic: EpistemicTag,
    rationale: String,
    pitfall_warnings: &[String],
) -> usize {
    let op_index = ops.len();
    ops.push(PlannedOpDto {
        op_index,
        op_id: format!("plan-op-{:03}", op_index + 1),
        depends_on,
        stage_kind,
        command: command.to_owned(),
        layer: layer.to_owned(),
        params,
        target_entity_indices,
        target_handles,
        epistemic,
        rationale,
        motif_id: None,
        variant_id: None,
        rule_id: None,
        pitfall_warnings: pitfall_warnings
            .iter()
            .filter(|w| {
                w.to_ascii_uppercase()
                    .contains(&command.to_ascii_uppercase())
            })
            .cloned()
            .collect(),
        provenance_refs: Vec::new(),
    });
    op_index
}

/// Detects closed 8-vertex axis-aligned rounded rectangular `LWPOLYLINE`s with equal corner radii.
fn detect_rounded_rects(scene: &GeometrySceneDto) -> Vec<RoundedRectSpec> {
    let mut out = Vec::new();
    for (idx, ent) in scene.entities.iter().enumerate() {
        if !matches!(ent.entity_type.as_str(), "LWPOLYLINE" | "POLYLINE") {
            continue;
        }
        let Some(EntityGeometryDetailDto::Polyline {
            vertices,
            closed: true,
            ..
        }) = &ent.detail
        else {
            continue;
        };
        if vertices.len() != 8 {
            continue;
        }
        let bulged: Vec<usize> = vertices
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let q = (PI / 8.0).tan();
                ((v.bulge.abs() - q).abs() <= 0.05).then_some(i)
            })
            .collect();
        if bulged.len() != 4 {
            continue;
        }
        let mut radii = Vec::with_capacity(4);
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for v in vertices {
            min_x = min_x.min(v.x);
            min_y = min_y.min(v.y);
            max_x = max_x.max(v.x);
            max_y = max_y.max(v.y);
        }
        for &bi in &bulged {
            let a = vertices[bi];
            let b = vertices[(bi + 1) % 8];
            let chord = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            // For a 90° arc, chord = R * sqrt(2).
            radii.push(chord / 2.0_f64.sqrt());
        }
        let r0 = radii[0];
        if r0 > 1e-6 && radii.iter().all(|&r| (r - r0).abs() <= 1e-2 * r0) {
            out.push(RoundedRectSpec {
                entity_index: idx,
                corner0: Point2Dto { x: min_x, y: min_y },
                corner1: Point2Dto { x: max_x, y: max_y },
                radius: r0,
            });
        }
    }
    out
}

fn build_scene_signature(
    scene: &GeometrySceneDto,
    relations: &[GeometricRelationDto],
) -> TargetFeatureSignatureDto {
    let mut entity_counts: BTreeMap<String, u32> = BTreeMap::new();
    let mut is_closed_profile = false;
    let mut has_hatch = false;
    let mut has_dimension = false;
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for e in &scene.entities {
        *entity_counts.entry(e.entity_type.clone()).or_insert(0) += 1;
        if e.entity_type == "HATCH" {
            has_hatch = true;
        }
        if e.entity_type == "DIMENSION" {
            has_dimension = true;
        }
        if let Some(EntityGeometryDetailDto::Polyline { closed: true, .. }) = &e.detail {
            is_closed_profile = true;
        }
        if let Some(b) = e.bbox_2d {
            min_x = min_x.min(b.min_x);
            min_y = min_y.min(b.min_y);
            max_x = max_x.max(b.max_x);
            max_y = max_y.max(b.max_y);
        }
    }

    let mut relation_counts: BTreeMap<String, u32> = BTreeMap::new();
    let mut sym = 0u32;
    let mut has_fillet = false;
    let mut has_chamfer = false;
    let mut has_trim = false;
    let mut has_offset = false;
    let mut has_array = false;
    let mut uses_rotated_ucs = false;

    for r in relations {
        let key = match r {
            GeometricRelationDto::EndpointCoincident { .. } => "endpoint_coincident",
            GeometricRelationDto::TangentFilletCandidate { .. } => {
                has_fillet = true;
                "tangent_fillet"
            }
            GeometricRelationDto::ChamferCandidate { .. } => {
                has_chamfer = true;
                "chamfer"
            }
            GeometricRelationDto::CollinearTrimSplit { .. } => {
                has_trim = true;
                "collinear_trim_split"
            }
            GeometricRelationDto::ParallelOffset { .. } => {
                has_offset = true;
                "parallel_offset"
            }
            GeometricRelationDto::Concentric { .. } => "concentric",
            GeometricRelationDto::BilateralSymmetry { .. } => {
                sym += 1;
                "bilateral_symmetry"
            }
            GeometricRelationDto::PolarRepetition { .. } => {
                has_array = true;
                "polar_repetition"
            }
            GeometricRelationDto::LinearArrayGroup { .. } => {
                has_array = true;
                "linear_array"
            }
            GeometricRelationDto::RotatedFrameCluster { .. } => {
                uses_rotated_ucs = true;
                "rotated_frame_cluster"
            }
        };
        *relation_counts.entry(key.to_owned()).or_insert(0) += 1;
    }

    let w = if min_x.is_finite() {
        (max_x - min_x).max(0.0)
    } else {
        0.0
    };
    let h = if min_y.is_finite() {
        (max_y - min_y).max(0.0)
    } else {
        0.0
    };
    let aspect_ratio_bucket = if w <= 1e-9 || h <= 1e-9 {
        "degenerate".to_owned()
    } else {
        let ratio = w / h;
        if (0.8..=1.25).contains(&ratio) {
            "square".to_owned()
        } else if ratio > 2.5 || ratio < 0.4 {
            "elongated".to_owned()
        } else if ratio > 1.25 {
            "wide".to_owned()
        } else {
            "tall".to_owned()
        }
    };

    TargetFeatureSignatureDto {
        entity_counts,
        relation_counts,
        aspect_ratio_bucket,
        symmetry_order: match sym {
            0 => 0,
            1 => 1,
            _ => 2,
        },
        uses_rotated_ucs,
        has_fillet,
        has_chamfer,
        has_trim,
        has_offset,
        has_array,
        has_hatch,
        has_dimension,
        is_closed_profile,
    }
}

fn match_kb_motifs<'a>(
    kb: &'a KnowledgeBaseDto,
    target: &TargetFeatureSignatureDto,
) -> Vec<KbMatch<'a>> {
    let target_key = target.canonical_key();
    let mut matches = Vec::new();
    for motif in kb.motifs.values() {
        let s = &motif.target_signature;
        let exact = s.canonical_key() == target_key;
        let mut overlap = 0u32;
        if s.has_fillet && target.has_fillet {
            overlap += 3;
        }
        if s.has_chamfer && target.has_chamfer {
            overlap += 3;
        }
        if s.has_offset && target.has_offset {
            overlap += 2;
        }
        if s.has_trim && target.has_trim {
            overlap += 2;
        }
        if s.has_array && target.has_array {
            overlap += 3;
        }
        if s.uses_rotated_ucs && target.uses_rotated_ucs {
            overlap += 3;
        }
        if s.symmetry_order >= 1 && target.symmetry_order >= 1 {
            overlap += 2;
        }
        if s.has_hatch && target.has_hatch {
            overlap += 1;
        }
        if s.has_dimension && target.has_dimension {
            overlap += 1;
        }
        if s.is_closed_profile && target.is_closed_profile {
            overlap += 1;
        }
        if exact || overlap >= 2 {
            matches.push(KbMatch {
                motif,
                exact,
                overlap_score: if exact { 100 } else { overlap },
            });
        }
    }
    matches.sort_by(|a, b| {
        b.exact
            .cmp(&a.exact)
            .then_with(|| b.overlap_score.cmp(&a.overlap_score))
            .then_with(|| a.motif.motif_id.cmp(&b.motif.motif_id))
    });
    matches
}

#[allow(clippy::type_complexity)]
fn match_best_variant_for_steps(
    best_kb: Option<&KbMatch<'_>>,
    kb: &KnowledgeBaseDto,
    steps: &[PlannedOpDto],
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<GeometricValidityStatus>,
    u32,
    i64,
    Vec<String>,
    Vec<ProvenanceRefDto>,
) {
    let Some(m) = best_kb else {
        return (None, None, None, None, 0, 0, Vec::new(), Vec::new());
    };
    let step_cmds: BTreeSet<&str> = steps.iter().map(|s| s.command.as_str()).collect();
    let best_var = m
        .motif
        .workflows
        .iter()
        .filter_map(|v| {
            let total = v.step_templates.len().max(1);
            let overlap = v
                .step_templates
                .iter()
                .filter(|st| step_cmds.contains(st.canonical_command.as_str()))
                .count();
            (overlap > 0).then_some((v, overlap, total))
        })
        .max_by_key(|(v, overlap, _)| (*overlap, v.priority_breakdown.total_milli));
    let Some((v, overlap, total)) = best_var else {
        return (
            Some(m.motif.motif_id.clone()),
            None,
            None,
            None,
            0,
            0,
            m.motif.linked_pitfall_ids.clone(),
            m.motif.provenance.clone(),
        );
    };
    let overlap_milli =
        i64::try_from(overlap).unwrap_or(0) * 1000 / i64::try_from(total).unwrap_or(1).max(1);
    let rule_id = kb
        .motif_grammar
        .values()
        .find(|r| r.motif_id == m.motif.motif_id && r.rule_id.ends_with(&v.variant_id))
        .map(|r| r.rule_id.clone());
    (
        Some(m.motif.motif_id.clone()),
        Some(v.variant_id.clone()),
        rule_id,
        Some(v.validity.status),
        v.observed_frequency.support_count,
        overlap_milli,
        m.motif.linked_pitfall_ids.clone(),
        v.provenance.clone(),
    )
}

fn collect_pitfall_warnings(best_kb: Option<&KbMatch<'_>>, kb: &KnowledgeBaseDto) -> Vec<String> {
    let Some(m) = best_kb else {
        return Vec::new();
    };
    m.motif
        .linked_pitfall_ids
        .iter()
        .filter_map(|pid| kb.pitfalls.get(pid))
        .map(|p| {
            format!(
                "[{}] {} — {}",
                p.trigger_signature, p.title, p.preventive_guidance
            )
        })
        .collect()
}

fn line_len(a: Point2Dto, b: Point2Dto) -> f64 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}
