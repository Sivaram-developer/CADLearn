//! Deterministic Pitfall Catalog miner (`drafting mistake -> consequence -> recovery`).
//!
//! Mines only factual patterns directly evidenced in recorded live traces and `cadl-analysis`
//! drawing defects — zero hallucinated warnings or fabricated historical sequences.

use std::collections::{BTreeMap, BTreeSet};

use cadl_trace::{EntityDeltaDto, TraceEventPayloadDto};

use crate::dag::AnalyzedExercise;
use crate::{
    CommandOutcome, EpistemicClassification, MistakeCategory, OperationRole,
    PitfallCatalogEntryDto, ProvenanceRefDto, SequenceOrigin,
};

struct PitfallAccum {
    category: MistakeCategory,
    title: String,
    trigger_signature: String,
    drafting_mistake: String,
    consequence: String,
    recovery_operations: Vec<String>,
    preventive_guidance: String,
    support_count: u32,
    epistemic: EpistemicClassification,
    sequence_origin: SequenceOrigin,
    provenance: BTreeSet<ProvenanceRefDto>,
}

/// Mines and aggregates Pitfall Catalog entries across analyzed exercise sessions.
#[must_use]
pub fn mine_pitfalls(exercises: &[AnalyzedExercise]) -> BTreeMap<String, PitfallCatalogEntryDto> {
    let mut table: BTreeMap<String, PitfallAccum> = BTreeMap::new();

    for ex in exercises {
        mine_cancel_retry(ex, &mut table);
        mine_undo_reconstruct(ex, &mut table);
        mine_zero_delta_modify(ex, &mut table);
        mine_erase_and_redraw(ex, &mut table);
        mine_property_patchup(ex, &mut table);
        mine_observed_defects(ex, &mut table);
    }

    table
        .into_iter()
        .map(|(id, acc)| {
            (
                id.clone(),
                PitfallCatalogEntryDto {
                    pitfall_id: id,
                    category: acc.category,
                    title: acc.title,
                    trigger_signature: acc.trigger_signature,
                    drafting_mistake: acc.drafting_mistake,
                    consequence: acc.consequence,
                    recovery_operations: acc.recovery_operations,
                    preventive_guidance: acc.preventive_guidance,
                    observed_support_count: acc.support_count,
                    epistemic: acc.epistemic,
                    sequence_origin: acc.sequence_origin,
                    provenance: acc.provenance.into_iter().collect(),
                },
            )
        })
        .collect()
}

fn slug(prefix: &str, trigger: &str) -> String {
    let clean: String = trigger
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{prefix}_{clean}")
}

fn make_prov(
    ex: &AnalyzedExercise,
    seq_start: u64,
    seq_end: u64,
    command_ids: Vec<u64>,
    handles: Vec<String>,
    epistemic: EpistemicClassification,
) -> ProvenanceRefDto {
    let mut sorted_handles = handles;
    sorted_handles.sort();
    sorted_handles.dedup();
    ProvenanceRefDto {
        session_id: ex.timeline.session_id.clone(),
        exercise_id: ex.input.exercise_id.clone(),
        tier: ex.input.tier.clone(),
        source_file_name: ex.input.source_file_name.clone(),
        trace_sha256: ex.input.trace_sha256.clone(),
        drawing_sha256: ex.input.drawing_sha256.clone(),
        seq_start,
        seq_end: seq_end.max(seq_start),
        command_ids,
        handles: sorted_handles,
        epistemic,
        sequence_origin: SequenceOrigin::RecordedHumanTrace,
    }
}

fn record_pitfall(
    table: &mut BTreeMap<String, PitfallAccum>,
    id: String,
    template: PitfallAccum,
    prov: ProvenanceRefDto,
) {
    let entry = table.entry(id).or_insert(template);
    entry.support_count = entry.support_count.saturating_add(1);
    entry.provenance.insert(prov);
}

fn mine_cancel_retry(ex: &AnalyzedExercise, table: &mut BTreeMap<String, PitfallAccum>) {
    let nodes = &ex.dag.nodes;
    for i in 0..nodes.len() {
        if nodes[i].outcome != CommandOutcome::Cancelled {
            continue;
        }
        let cmd_name = &nodes[i].global_command;
        if let Some(retry) = nodes
            .iter()
            .skip(i + 1)
            .take(2)
            .find(|n| n.global_command == *cmd_name && n.outcome == CommandOutcome::Active)
        {
            let id = slug("cancel_retry", cmd_name);
            let prov = make_prov(
                ex,
                nodes[i].seq_start,
                retry.seq_end,
                vec![nodes[i].command_id, retry.command_id],
                retry.created_handles.clone(),
                EpistemicClassification::ObservedTrace,
            );
            record_pitfall(
                table,
                id,
                PitfallAccum {
                    category: MistakeCategory::ImmediateCancelRetry,
                    title: format!("{cmd_name} cancelled and immediately retried"),
                    trigger_signature: cmd_name.clone(),
                    drafting_mistake: format!(
                        "{cmd_name} was cancelled mid-command before re-running it with corrected options or picks."
                    ),
                    consequence: format!(
                        "Wastes steps and risks leaving stale active defaults when {cmd_name} is re-entered."
                    ),
                    recovery_operations: vec!["CANCEL".to_owned(), format!("RETRY {cmd_name}")],
                    preventive_guidance: format!(
                        "Verify active options and system variables (e.g., radius, distance, layer) before executing {cmd_name}."
                    ),
                    support_count: 0,
                    epistemic: EpistemicClassification::ObservedTrace,
                    sequence_origin: SequenceOrigin::RecordedHumanTrace,
                    provenance: BTreeSet::new(),
                },
                prov,
            );
        }
    }
}

fn mine_undo_reconstruct(ex: &AnalyzedExercise, table: &mut BTreeMap<String, PitfallAccum>) {
    let nodes = &ex.dag.nodes;
    for i in 0..nodes.len() {
        if nodes[i].outcome != CommandOutcome::Undone {
            continue;
        }
        let undone_cmd = &nodes[i].global_command;
        let undo_node = nodes
            .iter()
            .skip(i + 1)
            .find(|n| n.role == OperationRole::UndoOrRedo);
        let replacement = undo_node.and_then(|u| {
            nodes
                .iter()
                .skip(u.node_index + 1)
                .take(3)
                .find(|n| n.outcome == CommandOutcome::Active && !n.created_handles.is_empty())
        });
        let end_seq = replacement
            .or(undo_node)
            .map_or(nodes[i].seq_end, |n| n.seq_end);
        let mut cids = vec![nodes[i].command_id];
        if let Some(u) = undo_node {
            cids.push(u.command_id);
        }
        if let Some(r) = replacement {
            cids.push(r.command_id);
        }
        let recovery = match replacement {
            Some(r) => vec!["UNDO".to_owned(), r.global_command.clone()],
            None => vec!["UNDO".to_owned()],
        };
        let id = slug("undo_reconstruct", undone_cmd);
        let prov = make_prov(
            ex,
            nodes[i].seq_start,
            end_seq,
            cids,
            nodes[i].created_handles.clone(),
            EpistemicClassification::ObservedTrace,
        );
        record_pitfall(
            table,
            id,
            PitfallAccum {
                category: MistakeCategory::UndoAndReconstruct,
                title: format!("{undone_cmd} undone and reconstructed"),
                trigger_signature: undone_cmd.clone(),
                drafting_mistake: format!(
                    "Completed {undone_cmd} operation required reversal via UNDO before continuing."
                ),
                consequence: "Introduces avoidable rework and breaks downstream handle assumptions if not reversed cleanly.".to_owned(),
                recovery_operations: recovery,
                preventive_guidance: format!(
                    "Confirm reference snaps, active UCS frame, and numeric inputs prior to committing {undone_cmd}."
                ),
                support_count: 0,
                epistemic: EpistemicClassification::ObservedTrace,
                sequence_origin: SequenceOrigin::RecordedHumanTrace,
                provenance: BTreeSet::new(),
            },
            prov,
        );
    }
}

fn mine_zero_delta_modify(ex: &AnalyzedExercise, table: &mut BTreeMap<String, PitfallAccum>) {
    for node in &ex.dag.nodes {
        if node.outcome != CommandOutcome::Active {
            continue;
        }
        let is_modify = matches!(
            node.role,
            OperationRole::ModifyTrim
                | OperationRole::ModifyExtend
                | OperationRole::ModifyFillet
                | OperationRole::ModifyChamfer
                | OperationRole::ModifyOffset
                | OperationRole::AnnotateHatch
        );
        if is_modify
            && node.created_handles.is_empty()
            && node.modified_handles.is_empty()
            && node.erased_handles.is_empty()
        {
            let id = slug("zero_delta", &node.global_command);
            let prov = make_prov(
                ex,
                node.seq_start,
                node.seq_end,
                vec![node.command_id],
                Vec::new(),
                EpistemicClassification::ObservedTrace,
            );
            record_pitfall(
                table,
                id,
                PitfallAccum {
                    category: MistakeCategory::ZeroDeltaCommand,
                    title: format!("{} completed with zero geometry change", node.global_command),
                    trigger_signature: node.global_command.clone(),
                    drafting_mistake: format!(
                        "{} finished without modifying or creating any entities.",
                        node.global_command
                    ),
                    consequence: "Usually signals an open contour gap, zero fillet radius, or missed cutting boundary selection.".to_owned(),
                    recovery_operations: vec![
                        "INSPECT_BOUNDARY_OR_RADIUS".to_owned(),
                        format!("RETRY {}", node.global_command),
                    ],
                    preventive_guidance: format!(
                        "Verify closed boundaries, intersecting cutting edges, and non-zero parameters before finalizing {}.",
                        node.global_command
                    ),
                    support_count: 0,
                    epistemic: EpistemicClassification::ObservedTrace,
                    sequence_origin: SequenceOrigin::RecordedHumanTrace,
                    provenance: BTreeSet::new(),
                },
                prov,
            );
        }
    }
}

fn mine_erase_and_redraw(ex: &AnalyzedExercise, table: &mut BTreeMap<String, PitfallAccum>) {
    let mut created_at: BTreeMap<String, (usize, String, u64)> = BTreeMap::new();
    for node in &ex.dag.nodes {
        for h in &node.created_handles {
            created_at.insert(
                h.clone(),
                (node.node_index, node.global_command.clone(), node.seq_start),
            );
        }
        if node.role == OperationRole::Erase {
            for h in &node.erased_handles {
                if let Some((orig_idx, orig_cmd, orig_seq)) = created_at.get(h)
                    && node.node_index > *orig_idx
                    && node.node_index - *orig_idx <= 4
                {
                    let id = slug("erase_redraw", orig_cmd);
                    let prov = make_prov(
                        ex,
                        *orig_seq,
                        node.seq_end,
                        vec![ex.dag.nodes[*orig_idx].command_id, node.command_id],
                        vec![h.clone()],
                        EpistemicClassification::ObservedTrace,
                    );
                    record_pitfall(
                        table,
                        id,
                        PitfallAccum {
                            category: MistakeCategory::EraseAndRedraw,
                            title: format!("{orig_cmd} output erased shortly after creation"),
                            trigger_signature: orig_cmd.clone(),
                            drafting_mistake: format!(
                                "Entity {h} created by {orig_cmd} was erased within 4 commands."
                            ),
                            consequence: "Adds manual cleanup steps and risks orphaned dimensions or broken associative hatches.".to_owned(),
                            recovery_operations: vec!["ERASE".to_owned(), orig_cmd.clone()],
                            preventive_guidance: "Double-check placement, construction scaffolding, and trim intent before drawing duplicate primitives.".to_owned(),
                            support_count: 0,
                            epistemic: EpistemicClassification::ObservedTrace,
                            sequence_origin: SequenceOrigin::RecordedHumanTrace,
                            provenance: BTreeSet::new(),
                        },
                        prov,
                    );
                }
            }
        }
    }
}

fn mine_property_patchup(ex: &AnalyzedExercise, table: &mut BTreeMap<String, PitfallAccum>) {
    let mut created_on_zero: BTreeMap<String, (u64, Option<u64>)> = BTreeMap::new();
    for ev in &ex.input.events {
        if let TraceEventPayloadDto::EntityDelta { delta } = &ev.payload {
            match delta {
                EntityDeltaDto::Appended { handle, after } => {
                    if after.layer == "0" {
                        created_on_zero.insert(handle.clone(), (ev.seq, ev.command_id));
                    }
                }
                EntityDeltaDto::Modified {
                    handle,
                    before,
                    after,
                } => {
                    if before.layer == "0"
                        && after.layer != "0"
                        && let Some(&(start_seq, start_cid)) = created_on_zero.get(handle)
                    {
                        let mut cids = Vec::new();
                        if let Some(cid) = start_cid {
                            cids.push(cid);
                        }
                        if let Some(cid) = ev.command_id
                            && !cids.contains(&cid)
                        {
                            cids.push(cid);
                        }
                        let id = slug("property_patchup", "layer_0");
                        let prov = make_prov(
                            ex,
                            start_seq,
                            ev.seq,
                            cids,
                            vec![handle.clone()],
                            EpistemicClassification::ObservedTrace,
                        );
                        record_pitfall(
                            table,
                            id,
                            PitfallAccum {
                                category: MistakeCategory::PropertyPatchup,
                                title: "Entity drafted on layer 0 then moved to target layer".to_owned(),
                                trigger_signature: "CLAYER=0".to_owned(),
                                drafting_mistake: "Created geometry on default layer '0' and reassigned its layer afterwards.".to_owned(),
                                consequence: "Breaks layer discipline and increases risk of hatching/dimensioning on layer 0.".to_owned(),
                                recovery_operations: vec!["CHPROP/LAYER_CHANGE".to_owned()],
                                preventive_guidance: "Set CLAYER to the intended discipline layer before creating new geometry.".to_owned(),
                                support_count: 0,
                                epistemic: EpistemicClassification::ObservedTrace,
                                sequence_origin: SequenceOrigin::RecordedHumanTrace,
                                provenance: BTreeSet::new(),
                            },
                            prov,
                        );
                        created_on_zero.remove(handle);
                    }
                }
                _ => {}
            }
        }
    }
}

fn mine_observed_defects(ex: &AnalyzedExercise, table: &mut BTreeMap<String, PitfallAccum>) {
    let Some(defects) = &ex.input.defects else {
        return;
    };
    for d in &defects.defects {
        let id = slug("defect", &d.code);
        let handles: Vec<String> = d.entity_handles.clone();
        let prov = make_prov(
            ex,
            0,
            ex.timeline.last_seq.unwrap_or(0),
            Vec::new(),
            handles,
            EpistemicClassification::EstablishedGeometry,
        );
        let recovery = match d.code.as_str() {
            "OPEN_CONTOUR_MICRO_GAP" => vec!["JOIN".to_owned(), "PEDIT_CLOSE".to_owned()],
            "NON_TANGENT_FILLET_KINK" => vec!["ERASE_ARC".to_owned(), "FILLET(R)".to_owned()],
            "DIMENSION_OVERRIDE_MISMATCH" => {
                vec!["DIMEDIT_HOME".to_owned(), "VERIFY_GEOMETRY".to_owned()]
            }
            "UNITS_HEADER_CONFLICT" => vec!["-DWGUNITS".to_owned(), "VERIFY_INSUNITS".to_owned()],
            "DUPLICATE_OVERLAPPING_ENTITY" => vec!["OVERKILL".to_owned()],
            "ZERO_LENGTH_ENTITY" => vec!["ERASE".to_owned()],
            _ => vec!["INSPECT_DEFECT".to_owned()],
        };
        record_pitfall(
            table,
            id,
            PitfallAccum {
                category: MistakeCategory::DraftingDefectObserved,
                title: format!("Observed drawing defect: {}", d.code),
                trigger_signature: d.code.clone(),
                drafting_mistake: d.message.clone(),
                consequence: "Compromises geometric validity, hatching closure, or downstream fabrication accuracy.".to_owned(),
                recovery_operations: recovery,
                preventive_guidance: format!(
                    "Resolve {} before publishing or using the drawing for downstream manufacturing.",
                    d.code
                ),
                support_count: 0,
                epistemic: EpistemicClassification::EstablishedGeometry,
                sequence_origin: SequenceOrigin::RecordedHumanTrace,
                provenance: BTreeSet::new(),
            },
            prov,
        );
    }
}
