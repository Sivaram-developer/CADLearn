//! Deterministic evaluation comparing a student's command history (and optional DXF scene)
//! against a target drawing's synthesized [`ConstructionPlanSetDto`].
//!
//! Pure Rust, AI-free, zero AutoCAD/MCP deps. Never claims inferred constructive recommendations
//! are historical truth (`epistemic: "inferred"` / `is_historical: false`).

use std::collections::BTreeMap;

use cadl_analysis::{GeometrySceneDto, SceneDiffDto, diff_dxf_scenes};
use cadl_reconstruct::{EpistemicTag, ReconstructedProcessDto, StepLifecycle};
use serde::{Deserialize, Serialize};

use crate::dto::{CandidatePlanDto, ConstructionPlanSetDto, PlannedOpParams};

/// Schema identifier for serialized student workflow evaluations.
pub const STUDENT_EVAL_SCHEMA_ID: &str = "cadl.planner.student_eval";
/// Schema version of [`StudentEvaluationDto`].
pub const STUDENT_EVAL_SCHEMA_VERSION: &str = "1.0.0";

/// Normalized observed command counts drawn from a `.LOG` transcript or live `.jsonl` trace.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedWorkflowSummaryDto {
    /// Source provenance label (`"observed_log"` or `"observed_trace"`).
    pub source_kind: String,
    /// Map of uppercase canonical command name -> active completion count.
    pub command_counts: BTreeMap<String, usize>,
    /// Count of cancelled commands observed.
    pub cancelled_count: usize,
    /// Count of undo/oops commands observed.
    pub undo_count: usize,
}

/// One deterministic coaching/efficiency diagnostic for a student workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudentFindingDto {
    /// Stable diagnostic code.
    pub code: String,
    /// `"info"` or `"warning"`.
    pub severity: String,
    /// Recommended canonical command or workflow feature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_command: Option<String>,
    /// Observed count of the relevant command/primitive in the student workflow.
    pub observed_count: usize,
    /// Count in the top-ranked synthesized reference plan.
    pub reference_count: usize,
    /// Concise actionable explanation.
    pub message: String,
    /// Explicit provenance tag (`inferred` for constructive advice).
    pub epistemic: EpistemicTag,
}

/// Deterministic comparison between a student's workflow and a synthesized target plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudentEvaluationDto {
    /// Schema identifier (`cadl.planner.student_eval`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Always `false`: reference plan is synthesized, not claimed historical.
    pub is_historical: bool,
    /// ID of the top-ranked reference plan used for comparison, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_plan_id: Option<String>,
    /// Total active commands observed in the student workflow.
    pub observed_command_total: usize,
    /// Total operations in the reference plan.
    pub reference_step_count: usize,
    /// Optional handle-based geometry diff when the student's DXF/scene was supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_diff: Option<SceneDiffDto>,
    /// Ordered deterministic efficiency and correction-churn findings.
    pub findings: Vec<StudentFindingDto>,
    /// Summary of observed command frequencies.
    pub observed: ObservedWorkflowSummaryDto,
}

/// Summarizes active command frequencies, cancellations, and undos from a Layer 4
/// [`ReconstructedProcessDto`] (`.LOG` input).
#[must_use]
pub fn summarize_process_commands(process: &ReconstructedProcessDto) -> ObservedWorkflowSummaryDto {
    let mut command_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut cancelled_count = 0usize;
    let mut undo_count = 0usize;

    for step in &process.steps {
        let cmd = step
            .normalized_command
            .as_deref()
            .or(step.raw_command.as_deref())
            .map(normalize_cmd)
            .unwrap_or_else(|| "UNKNOWN".to_owned());
        match step.lifecycle {
            StepLifecycle::Cancelled => {
                cancelled_count += 1;
            }
            StepLifecycle::SupersededByUndo => {
                undo_count += 1;
            }
            StepLifecycle::Active => {
                if is_undo_cmd(&cmd) {
                    undo_count += 1;
                } else if !is_housekeeping_cmd(&cmd) {
                    *command_counts.entry(cmd).or_insert(0) += 1;
                }
            }
            StepLifecycle::ErrorReported
            | StepLifecycle::Truncated
            | StepLifecycle::FilteredNavigation => {}
        }
    }

    ObservedWorkflowSummaryDto {
        source_kind: "observed_log".to_owned(),
        command_counts,
        cancelled_count,
        undo_count,
    }
}

/// Evaluates a student's observed command workflow (and optional DXF/scene) against a target
/// drawing's [`ConstructionPlanSetDto`].
#[must_use]
pub fn evaluate_student_workflow(
    target_scene: &GeometrySceneDto,
    plan_set: &ConstructionPlanSetDto,
    observed: &ObservedWorkflowSummaryDto,
    student_scene: Option<&GeometrySceneDto>,
) -> StudentEvaluationDto {
    let reference: Option<&CandidatePlanDto> = plan_set.plans.first();
    let observed_command_total: usize = observed.command_counts.values().sum();
    let reference_step_count = reference.map_or(0, |p| p.steps.len());
    let mut findings = Vec::new();

    if let Some(plan) = reference {
        let ref_arrays = plan
            .steps
            .iter()
            .filter(|s| {
                matches!(
                    s.params,
                    PlannedOpParams::PolarArray { .. } | PlannedOpParams::LinearArray { .. }
                )
            })
            .count();
        let ref_fillets = plan
            .steps
            .iter()
            .filter(|s| matches!(s.params, PlannedOpParams::Fillet { .. }))
            .count();
        let ref_chamfers = plan
            .steps
            .iter()
            .filter(|s| matches!(s.params, PlannedOpParams::Chamfer { .. }))
            .count();
        let ref_mirrors = plan
            .steps
            .iter()
            .filter(|s| matches!(s.params, PlannedOpParams::Mirror { .. }))
            .count();
        let ref_offsets = plan
            .steps
            .iter()
            .filter(|s| matches!(s.params, PlannedOpParams::Offset { .. }))
            .count();
        let ref_ucs = plan
            .steps
            .iter()
            .filter(|s| matches!(s.params, PlannedOpParams::SetUcs { .. }))
            .count();

        let obs_arrays = cmd_count(&observed.command_counts, "ARRAY")
            + cmd_count(&observed.command_counts, "ARRAYPOLAR")
            + cmd_count(&observed.command_counts, "ARRAYRECT")
            + cmd_count(&observed.command_counts, "ARRAYPATH");
        let obs_primitives = cmd_count(&observed.command_counts, "CIRCLE")
            + cmd_count(&observed.command_counts, "LINE")
            + cmd_count(&observed.command_counts, "ARC")
            + cmd_count(&observed.command_counts, "INSERT");
        if ref_arrays > 0 && obs_arrays == 0 && obs_primitives >= 3 {
            findings.push(StudentFindingDto {
                code: "MANUAL_REPETITION_VS_ARRAY".to_owned(),
                severity: "warning".to_owned(),
                recommended_command: Some("ARRAYPOLAR/ARRAYRECT".to_owned()),
                observed_count: obs_primitives,
                reference_count: ref_arrays,
                message: format!(
                    "Observed {obs_primitives} primitive draw commands with no array command; reference plan uses {ref_arrays} array operation(s)."
                ),
                epistemic: EpistemicTag::Inferred,
            });
        }

        let obs_fillets = cmd_count(&observed.command_counts, "FILLET");
        let obs_arcs = cmd_count(&observed.command_counts, "ARC");
        if ref_fillets > 0 && obs_fillets == 0 && obs_arcs > 0 {
            findings.push(StudentFindingDto {
                code: "MANUAL_ARC_VS_FILLET".to_owned(),
                severity: "warning".to_owned(),
                recommended_command: Some("FILLET".to_owned()),
                observed_count: obs_arcs,
                reference_count: ref_fillets,
                message: format!(
                    "Observed {obs_arcs} ARC command(s) without FILLET; reference plan models {ref_fillets} corner fillet(s) with FILLET."
                ),
                epistemic: EpistemicTag::Inferred,
            });
        }

        let obs_chamfers = cmd_count(&observed.command_counts, "CHAMFER");
        let obs_lines = cmd_count(&observed.command_counts, "LINE");
        if ref_chamfers > 0 && obs_chamfers == 0 && obs_lines > 0 {
            findings.push(StudentFindingDto {
                code: "MANUAL_LINE_VS_CHAMFER".to_owned(),
                severity: "info".to_owned(),
                recommended_command: Some("CHAMFER".to_owned()),
                observed_count: obs_lines,
                reference_count: ref_chamfers,
                message: format!(
                    "Observed {obs_lines} LINE command(s) without CHAMFER; reference plan uses {ref_chamfers} CHAMFER operation(s)."
                ),
                epistemic: EpistemicTag::Inferred,
            });
        }

        let obs_mirrors = cmd_count(&observed.command_counts, "MIRROR");
        if ref_mirrors > 0 && obs_mirrors == 0 && obs_primitives >= 2 {
            findings.push(StudentFindingDto {
                code: "SYMMETRY_WITHOUT_MIRROR".to_owned(),
                severity: "info".to_owned(),
                recommended_command: Some("MIRROR".to_owned()),
                observed_count: obs_mirrors,
                reference_count: ref_mirrors,
                message: format!(
                    "Detected bilateral symmetry in reference plan ({ref_mirrors} MIRROR op(s)), but no MIRROR command was observed."
                ),
                epistemic: EpistemicTag::Inferred,
            });
        }

        let obs_offsets = cmd_count(&observed.command_counts, "OFFSET");
        if ref_offsets > 0 && obs_offsets == 0 && obs_lines >= 2 {
            findings.push(StudentFindingDto {
                code: "PARALLEL_WITHOUT_OFFSET".to_owned(),
                severity: "info".to_owned(),
                recommended_command: Some("OFFSET".to_owned()),
                observed_count: obs_lines,
                reference_count: ref_offsets,
                message: format!(
                    "Observed {obs_lines} LINE command(s) without OFFSET; reference plan uses {ref_offsets} OFFSET operation(s)."
                ),
                epistemic: EpistemicTag::Inferred,
            });
        }

        let obs_ucs = cmd_count(&observed.command_counts, "UCS");
        if ref_ucs > 0 && obs_ucs == 0 {
            findings.push(StudentFindingDto {
                code: "ROTATED_UCS_OPPORTUNITY".to_owned(),
                severity: "info".to_owned(),
                recommended_command: Some("UCS".to_owned()),
                observed_count: obs_ucs,
                reference_count: ref_ucs,
                message: format!(
                    "Reference plan sets a local rotated UCS ({ref_ucs} time(s)) for inclined features; no UCS change was observed."
                ),
                epistemic: EpistemicTag::Inferred,
            });
        }
    }

    if observed.cancelled_count > 0 || observed.undo_count > 0 {
        findings.push(StudentFindingDto {
            code: "CORRECTION_CHURN".to_owned(),
            severity: "info".to_owned(),
            recommended_command: None,
            observed_count: observed.cancelled_count + observed.undo_count,
            reference_count: 0,
            message: format!(
                "Observed {} cancelled command(s) and {} undo/oops action(s) (normal drafting recovery; not a geometry error).",
                observed.cancelled_count, observed.undo_count
            ),
            epistemic: EpistemicTag::Inferred,
        });
    }

    let geometry_diff = student_scene.map(|s| diff_dxf_scenes(target_scene, s));

    StudentEvaluationDto {
        schema: STUDENT_EVAL_SCHEMA_ID.to_owned(),
        schema_version: STUDENT_EVAL_SCHEMA_VERSION.to_owned(),
        is_historical: false,
        reference_plan_id: reference.map(|p| p.plan_id.clone()),
        observed_command_total,
        reference_step_count,
        geometry_diff,
        findings,
        observed: observed.clone(),
    }
}

fn cmd_count(map: &BTreeMap<String, usize>, name: &str) -> usize {
    map.get(name).copied().unwrap_or(0)
}

fn normalize_cmd(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(['_', '.', '-'])
        .to_ascii_uppercase()
}

fn is_undo_cmd(cmd: &str) -> bool {
    matches!(cmd, "U" | "UNDO" | "OOPS")
}

fn is_housekeeping_cmd(cmd: &str) -> bool {
    matches!(
        cmd,
        "ZOOM" | "PAN" | "REDRAW" | "REGEN" | "REGENALL" | "SAVE" | "QSAVE" | "SAVEAS" | "DXFOUT"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{PlanScoreDto, PlanStrategySource, PlanValidationReportDto, PlannedOpDto};
    use cadl_analysis::{
        GEOMETRY_SCENE_SCHEMA_ID, GEOMETRY_SCENE_SCHEMA_VERSION, Point2Dto, UnitsStatusDto,
    };
    use cadl_reconstruct::StageKind;

    fn empty_scene() -> GeometrySceneDto {
        GeometrySceneDto {
            schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
            schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
            backend: "test".to_owned(),
            source: None,
            acadver: Some("AC1032".to_owned()),
            dimlfac: None,
            units: UnitsStatusDto::Unknown {
                reason: "unitless".to_owned(),
            },
            layers: Vec::new(),
            entities: Vec::new(),
            blocks: Vec::new(),
            unsupported_entities: BTreeMap::new(),
            diagnostics: Vec::new(),
        }
    }

    fn dummy_op(op_index: usize, command: &str, params: PlannedOpParams) -> PlannedOpDto {
        PlannedOpDto {
            op_index,
            op_id: format!("plan-op-{:03}", op_index + 1),
            depends_on: Vec::new(),
            stage_kind: StageKind::PrimaryGeometry,
            command: command.to_owned(),
            layer: "0".to_owned(),
            params,
            target_entity_indices: Vec::new(),
            target_handles: Vec::new(),
            epistemic: EpistemicTag::VerifiedSyntheticPlan,
            rationale: "test".to_owned(),
            motif_id: None,
            variant_id: None,
            rule_id: None,
            pitfall_warnings: Vec::new(),
            provenance_refs: Vec::new(),
        }
    }

    #[test]
    fn flags_manual_repetition_fillet_ucs_and_correction_churn() {
        let target = empty_scene();
        let mut plan_set = crate::plan_construction(
            &target,
            &cadl_knowledge::KnowledgeBaseDto::empty(),
            &crate::PlanOptions::default(),
        );
        plan_set.selected_plan_id = "plan_structural_peel".to_owned();
        plan_set.plans = vec![CandidatePlanDto {
            plan_id: "plan_structural_peel".to_owned(),
            label: "Peel".to_owned(),
            strategy_source: PlanStrategySource::StructuralPeel,
            is_historical: false,
            kb_motif_id: None,
            kb_variant_id: None,
            kb_rule_id: None,
            kb_validity_status: None,
            kb_observed_support: 0,
            score: PlanScoreDto::compute(0, 0, 0, 0),
            steps: vec![
                dummy_op(
                    0,
                    "UCS",
                    PlannedOpParams::SetUcs {
                        origin: Point2Dto { x: 0.0, y: 0.0 },
                        angle_deg: 30.0,
                    },
                ),
                dummy_op(
                    1,
                    "ARRAYPOLAR",
                    PlannedOpParams::PolarArray {
                        source_op_index: 0,
                        center: Point2Dto { x: 0.0, y: 0.0 },
                        count: 6,
                        step_deg: 60.0,
                    },
                ),
                dummy_op(
                    2,
                    "FILLET",
                    PlannedOpParams::Fillet {
                        target_op_indices: vec![0],
                        radius: 5.0,
                        polyline_all_corners: true,
                        arc_center: None,
                        arc_start_deg: None,
                        arc_end_deg: None,
                    },
                ),
            ],
            validation: PlanValidationReportDto {
                exact_match: true,
                matched_entity_count: 0,
                target_entity_count: 0,
                missing_target_indices: Vec::new(),
                extra_simulated_count: 0,
                unverified_fallback_count: 0,
                tolerance_used: 1e-4,
                details: Vec::new(),
            },
            linked_pitfall_ids: Vec::new(),
            provenance_refs: Vec::new(),
        }];

        let mut command_counts = BTreeMap::new();
        command_counts.insert("CIRCLE".to_owned(), 6);
        command_counts.insert("ARC".to_owned(), 4);
        let obs = ObservedWorkflowSummaryDto {
            source_kind: "observed_log".to_owned(),
            command_counts,
            cancelled_count: 1,
            undo_count: 2,
        };

        let eval = evaluate_student_workflow(&target, &plan_set, &obs, Some(&empty_scene()));
        assert!(!eval.is_historical);
        assert_eq!(eval.observed_command_total, 10);
        assert!(eval.geometry_diff.is_some());
        let codes: Vec<&str> = eval.findings.iter().map(|f| f.code.as_str()).collect();
        assert!(codes.contains(&"MANUAL_REPETITION_VS_ARRAY"));
        assert!(codes.contains(&"MANUAL_ARC_VS_FILLET"));
        assert!(codes.contains(&"ROTATED_UCS_OPPORTUNITY"));
        assert!(codes.contains(&"CORRECTION_CHURN"));
    }
}
