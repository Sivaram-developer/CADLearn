//! Deterministic Motif Grammar miner and multi-path alternative workflow aggregator.
//!
//! Strictly separates **geometric validity** (proven by trace keyframe replay parity, never by
//! count) from **observed human frequency**, and preserves **multiple valid construction paths**
//! for every motif.

use std::collections::{BTreeMap, BTreeSet};

use crate::dag::AnalyzedExercise;
use crate::{
    CommandOutcome, ContextGuardDto, EpistemicClassification, GeometricValidityDto,
    GeometricValidityStatus, MotifDto, MotifGrammarRuleDto, ObservedFrequencyDto, OperationRole,
    ParameterBindingDto, PitfallCatalogEntryDto, PriorityScoreBreakdownDto, ProvenanceRefDto,
    SequenceOrigin, StepTemplateDto, TargetFeatureSignatureDto, WorkflowVariantDto,
};

struct VariantAccum {
    label: String,
    step_templates: Vec<StepTemplateDto>,
    context_guards: BTreeSet<ContextGuardDto>,
    all_keyframes_verified: bool,
    support_count: u32,
    session_ids: BTreeSet<String>,
    provenance: BTreeSet<ProvenanceRefDto>,
    param_ratio_samples: BTreeMap<(usize, String), Vec<f64>>,
}

struct MotifAccum {
    motif_id: String,
    title: String,
    signature: TargetFeatureSignatureDto,
    variants: BTreeMap<String, VariantAccum>,
    provenance: BTreeSet<ProvenanceRefDto>,
    total_matching_exercises: u32,
}

/// Mines [`MotifDto`] records (with alternative valid paths) and formal [`MotifGrammarRuleDto`]
/// productions from normalized exercise DAGs.
#[must_use]
pub fn mine_motifs_and_grammar(
    exercises: &[AnalyzedExercise],
    pitfalls: &BTreeMap<String, PitfallCatalogEntryDto>,
) -> (
    BTreeMap<String, MotifDto>,
    BTreeMap<String, MotifGrammarRuleDto>,
) {
    let mut by_sig: BTreeMap<String, MotifAccum> = BTreeMap::new();

    // Sort deterministically by exercise_id so aggregation order is always identical.
    let mut sorted_refs: Vec<&AnalyzedExercise> = exercises.iter().collect();
    sorted_refs.sort_by(|a, b| a.dag.exercise_id.cmp(&b.dag.exercise_id));

    for ex in sorted_refs {
        let sig = &ex.dag.target_signature;
        let sig_key = sig.canonical_key();
        let motif_id = derive_motif_id(sig, &sig_key);
        let title = derive_motif_title(sig);

        let motif_acc = by_sig.entry(sig_key).or_insert_with(|| MotifAccum {
            motif_id,
            title,
            signature: sig.clone(),
            variants: BTreeMap::new(),
            provenance: BTreeSet::new(),
            total_matching_exercises: 0,
        });
        motif_acc.total_matching_exercises = motif_acc.total_matching_exercises.saturating_add(1);
        motif_acc.provenance.insert(ProvenanceRefDto {
            epistemic: EpistemicClassification::Inferred,
            sequence_origin: SequenceOrigin::InferredGeneralization,
            ..ex.dag.provenance.clone()
        });

        let active_nodes: Vec<_> = ex
            .dag
            .nodes
            .iter()
            .filter(|n| n.outcome == CommandOutcome::Active && n.role != OperationRole::UndoOrRedo)
            .collect();
        if active_nodes.is_empty() {
            continue;
        }

        let variant_id = derive_variant_id(&active_nodes);
        let variant_label = active_nodes
            .iter()
            .map(|n| n.global_command.as_str())
            .collect::<Vec<_>>()
            .join(" -> ");

        let var_acc = motif_acc
            .variants
            .entry(variant_id)
            .or_insert_with(|| VariantAccum {
                label: variant_label,
                step_templates: active_nodes
                    .iter()
                    .enumerate()
                    .map(|(i, n)| StepTemplateDto {
                        step_order: i,
                        role: n.role,
                        canonical_command: n.global_command.clone(),
                        parameter_slots: infer_parameter_slots(n.role, &n.global_command),
                        bindings: Vec::new(),
                    })
                    .collect(),
                context_guards: derive_context_guards(sig),
                all_keyframes_verified: true,
                support_count: 0,
                session_ids: BTreeSet::new(),
                provenance: BTreeSet::new(),
                param_ratio_samples: BTreeMap::new(),
            });

        var_acc.support_count = var_acc.support_count.saturating_add(1);
        var_acc.session_ids.insert(ex.dag.session_id.clone());
        // Strict invariant: geometric validity requires verified replay parity on ALL supporting traces.
        var_acc.all_keyframes_verified &= ex.keyframes_all_verified;
        var_acc.provenance.insert(ProvenanceRefDto {
            epistemic: if ex.keyframes_all_verified {
                EpistemicClassification::ObservedTrace
            } else {
                EpistemicClassification::Inferred
            },
            sequence_origin: SequenceOrigin::RecordedHumanTrace,
            ..ex.dag.provenance.clone()
        });

        for (i, n) in active_nodes.iter().enumerate() {
            for (param_name, ratio) in &n.normalized_params {
                var_acc
                    .param_ratio_samples
                    .entry((i, param_name.clone()))
                    .or_default()
                    .push(*ratio);
            }
        }
    }

    let mut motifs: BTreeMap<String, MotifDto> = BTreeMap::new();
    let mut grammar: BTreeMap<String, MotifGrammarRuleDto> = BTreeMap::new();

    for acc in by_sig.into_values() {
        let total = acc.total_matching_exercises.max(1);
        let motif_sessions: BTreeSet<String> = acc
            .provenance
            .iter()
            .map(|p| p.session_id.clone())
            .collect();

        let linked_pitfall_ids: Vec<String> = pitfalls
            .iter()
            .filter(|(_, p)| {
                p.provenance
                    .iter()
                    .any(|pr| motif_sessions.contains(&pr.session_id))
            })
            .map(|(pid, _)| pid.clone())
            .collect();

        let mut workflows: Vec<WorkflowVariantDto> = Vec::new();
        for (variant_id, var_acc) in acc.variants {
            let mut templates = var_acc.step_templates;
            for ((step_idx, param_name), mut samples) in var_acc.param_ratio_samples {
                samples.sort_by(f64::total_cmp);
                let median = samples[samples.len() / 2];
                if let Some(step) = templates.get_mut(step_idx) {
                    step.bindings.push(ParameterBindingDto {
                        param_name: param_name.clone(),
                        constraint_expr: format!("{param_name} normalized by drawing diagonal"),
                        observed_ratio: Some(median),
                    });
                }
            }

            let validity = if var_acc.all_keyframes_verified {
                GeometricValidityDto {
                    status: GeometricValidityStatus::GeometricallyValid,
                    evidence_basis: "live_trace_keyframe_verified".to_owned(),
                    notes: vec![
                        "Verified by matching SceneKeyframe SHA-256 checksums across all supporting traces.".to_owned(),
                    ],
                }
            } else {
                GeometricValidityDto {
                    status: GeometricValidityStatus::Unverified,
                    evidence_basis: "unverified_missing_or_mismatched_keyframe".to_owned(),
                    notes: vec![
                        "Observed frequency does not imply geometric validity; replay checksum verification required.".to_owned(),
                    ],
                }
            };

            let freq_milli = i64::from(var_acc.support_count) * 1000 / i64::from(total);
            let step_penalty = i64::try_from(templates.len()).unwrap_or(20) * 50;
            let economy_milli = (1000 - step_penalty).max(0);
            let priority_breakdown =
                PriorityScoreBreakdownDto::compute(freq_milli, economy_milli, 0);

            let rule_id = format!("rule_{}_{variant_id}", acc.motif_id);
            let guards: Vec<ContextGuardDto> = var_acc.context_guards.into_iter().collect();

            grammar.insert(
                rule_id.clone(),
                MotifGrammarRuleDto {
                    rule_id,
                    motif_id: acc.motif_id.clone(),
                    target_signature: acc.signature.clone(),
                    production_steps: templates.iter().map(|s| s.role).collect(),
                    context_guards: guards.clone(),
                    epistemic: EpistemicClassification::Inferred,
                    sequence_origin: SequenceOrigin::InferredGeneralization,
                },
            );

            workflows.push(WorkflowVariantDto {
                variant_id,
                label: var_acc.label,
                step_templates: templates,
                context_guards: guards,
                validity,
                observed_frequency: ObservedFrequencyDto {
                    support_count: var_acc.support_count,
                    total_matching_exercises: total,
                    session_ids: var_acc.session_ids,
                },
                priority_breakdown,
                epistemic: EpistemicClassification::Inferred,
                sequence_origin: SequenceOrigin::InferredGeneralization,
                provenance: var_acc.provenance.into_iter().collect(),
            });
        }

        // Deterministic sort: highest score first, variant_id ascending on ties.
        workflows.sort_by(|a, b| {
            b.priority_breakdown
                .total_milli
                .cmp(&a.priority_breakdown.total_milli)
                .then_with(|| a.variant_id.cmp(&b.variant_id))
        });

        motifs.insert(
            acc.motif_id.clone(),
            MotifDto {
                motif_id: acc.motif_id,
                title: acc.title,
                target_signature: acc.signature,
                workflows,
                linked_pitfall_ids,
                epistemic: EpistemicClassification::Inferred,
                provenance: acc.provenance.into_iter().collect(),
            },
        );
    }

    (motifs, grammar)
}

fn derive_motif_id(sig: &TargetFeatureSignatureDto, sig_key: &str) -> String {
    let mut tags: Vec<&str> = Vec::new();
    if sig.uses_rotated_ucs {
        tags.push("rotated_ucs");
    }
    if sig.symmetry_order >= 2 {
        tags.push("dual_sym");
    } else if sig.symmetry_order == 1 {
        tags.push("sym");
    }
    if sig.has_array {
        tags.push("array");
    }
    if sig.has_fillet {
        tags.push("fillet");
    }
    if sig.has_chamfer {
        tags.push("chamfer");
    }
    if sig.has_offset {
        tags.push("offset");
    }
    if sig.has_trim {
        tags.push("trim");
    }
    if sig.has_hatch {
        tags.push("hatch");
    }
    if sig.has_dimension {
        tags.push("dim");
    }
    if tags.is_empty() {
        tags.push(if sig.is_closed_profile {
            "closed_profile"
        } else {
            "primitive_profile"
        });
    }
    let short_hash = &cadl_ingest::sha256_hex(sig_key.as_bytes())[..8];
    format!("motif_{}_{short_hash}", tags.join("_"))
}

fn derive_motif_title(sig: &TargetFeatureSignatureDto) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if sig.uses_rotated_ucs {
        parts.push("Rotated-UCS");
    }
    if sig.symmetry_order >= 2 {
        parts.push("Dual-Symmetric");
    } else if sig.symmetry_order == 1 {
        parts.push("Symmetric");
    }
    if sig.has_fillet {
        parts.push("Filleted");
    }
    if sig.has_chamfer {
        parts.push("Chamfered");
    }
    if sig.has_offset {
        parts.push("Offset");
    }
    if sig.has_trim {
        parts.push("Trimmed");
    }
    if sig.has_array {
        parts.push("Arrayed");
    }
    if sig.has_hatch {
        parts.push("Hatched");
    }
    if sig.has_dimension {
        parts.push("Dimensioned");
    }
    if parts.is_empty() {
        return format!("{} 2D Profile", sig.aspect_ratio_bucket);
    }
    format!("{} 2D Profile", parts.join(" "))
}

fn derive_variant_id(active_nodes: &[&crate::DagNodeDto]) -> String {
    let seq = active_nodes
        .iter()
        .map(|n| n.global_command.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("_");
    let hash = &cadl_ingest::sha256_hex(seq.as_bytes())[..8];
    let prefix: String = seq.chars().take(32).collect();
    let trimmed = prefix.trim_end_matches('_');
    format!("v_{trimmed}_{hash}")
}

fn derive_context_guards(sig: &TargetFeatureSignatureDto) -> BTreeSet<ContextGuardDto> {
    let mut guards = BTreeSet::new();
    if sig.symmetry_order >= 1 {
        guards.insert(ContextGuardDto {
            predicate: "symmetry_order".to_owned(),
            expected: format!(">={}", sig.symmetry_order),
        });
    }
    if sig.uses_rotated_ucs {
        guards.insert(ContextGuardDto {
            predicate: "uses_rotated_ucs".to_owned(),
            expected: "true".to_owned(),
        });
    }
    if sig.is_closed_profile {
        guards.insert(ContextGuardDto {
            predicate: "is_closed_profile".to_owned(),
            expected: "true".to_owned(),
        });
    }
    if sig.has_fillet {
        guards.insert(ContextGuardDto {
            predicate: "has_fillet".to_owned(),
            expected: "true".to_owned(),
        });
    }
    guards
}

fn infer_parameter_slots(role: OperationRole, cmd: &str) -> Vec<String> {
    match (role, cmd) {
        (OperationRole::CreatePrimitive, "LINE") => vec!["p0".to_owned(), "p1".to_owned()],
        (OperationRole::CreatePrimitive, "CIRCLE") => vec!["center".to_owned(), "R".to_owned()],
        (OperationRole::CreatePrimitive, "RECTANG") => {
            vec!["corner0".to_owned(), "corner1".to_owned()]
        }
        (OperationRole::ModifyFillet, _) => {
            vec!["edge_a".to_owned(), "edge_b".to_owned(), "R".to_owned()]
        }
        (OperationRole::ModifyChamfer, _) => vec![
            "edge_a".to_owned(),
            "edge_b".to_owned(),
            "d1".to_owned(),
            "d2".to_owned(),
        ],
        (OperationRole::ModifyOffset, _) => vec![
            "distance".to_owned(),
            "source".to_owned(),
            "side".to_owned(),
        ],
        (OperationRole::ModifyTrim, _) => vec!["cutting_edges".to_owned(), "span".to_owned()],
        (OperationRole::TransformMirror, _) => vec![
            "selection".to_owned(),
            "axis_p1".to_owned(),
            "axis_p2".to_owned(),
        ],
        (OperationRole::TransformArray, _) => vec![
            "selection".to_owned(),
            "count".to_owned(),
            "spacing_or_angle".to_owned(),
        ],
        (OperationRole::SetUcsFrame, _) => vec!["origin".to_owned(), "z_angle".to_owned()],
        (OperationRole::AnnotateHatch, _) => vec!["pattern".to_owned(), "boundary".to_owned()],
        (OperationRole::AnnotateDimension, _) => vec![
            "anchor1".to_owned(),
            "anchor2".to_owned(),
            "dim_line".to_owned(),
        ],
        _ => Vec::new(),
    }
}
