//! Frame- and scale-normalized Construction Dependency DAG extraction (`Extract DAG` + `Normalize`).
//!
//! Operates strictly on deterministic `cadl-trace` event streams and `cadl-analysis` feature
//! graphs. Never fabricates commands, handles, or historical provenance claims.

use std::collections::{BTreeMap, BTreeSet};

use cadl_analysis::{
    EntityGeometryDetailDto, FeatureGraphExtractor, GeometricRelationDto, GeometrySceneDto,
};
use cadl_trace::{
    CanonicalEntityRecordDto, CommandPhase, EntityDeltaDto, PromptInteractionKind, SysVarValueDto,
    TraceEventEnvelopeDto, TraceEventPayloadDto, TraceTimeline, UcsFrameDto,
};

use crate::{
    CommandOutcome, DagEdgeDto, DagEdgeKind, DagNodeDto, EpistemicClassification, KnowledgeError,
    NormalizationBasis, NormalizedDagDto, OperationRole, ProvenanceRefDto, SequenceOrigin,
    TargetFeatureSignatureDto,
};

/// Input bundle representing a single recorded human exercise session (`Record` stage).
#[derive(Debug, Clone)]
pub struct RecordedExerciseInput {
    /// Stable exercise slug (e.g., `"t2_01_rounded_plate"`).
    pub exercise_id: String,
    /// Optional curriculum tier (`"T1"`–`"T6"`).
    pub tier: Option<String>,
    /// Sanitized basename of the trace file (never a host directory path).
    pub source_file_name: String,
    /// Exact lowercase hex SHA-256 of the raw `events.jsonl` bytes.
    pub trace_sha256: String,
    /// Optional lowercase hex SHA-256 of the paired/source drawing bytes.
    pub drawing_sha256: Option<String>,
    /// Ordered validated trace events loaded from `events.jsonl`.
    pub events: Vec<TraceEventEnvelopeDto>,
    /// Optional precomputed drawing defects (from `cadl-analysis::DefectDetector`).
    pub defects: Option<cadl_analysis::DrawingDefectsDto>,
}

/// Output of extracting and normalizing one recorded exercise before motif aggregation.
#[derive(Debug, Clone)]
pub struct AnalyzedExercise {
    /// Replayed factual trace timeline (including keyframe verification results).
    pub timeline: TraceTimeline,
    /// Frame- and scale-normalized dependency DAG.
    pub dag: NormalizedDagDto,
    /// `true` iff at least one `SceneKeyframe` was present and every keyframe check passed.
    pub keyframes_all_verified: bool,
    /// Original recorded exercise metadata and events.
    pub input: RecordedExerciseInput,
}

#[derive(Debug)]
enum SnapOp {
    Upsert {
        handle: String,
        feats: Vec<(&'static str, [f64; 2])>,
    },
    Erase {
        handle: String,
    },
}

#[derive(Debug, Default)]
struct CommandAccum {
    command_id: u64,
    global_command: String,
    seq_start: u64,
    seq_end: u64,
    outcome: CommandOutcome,
    created: BTreeSet<String>,
    modified: BTreeSet<String>,
    erased: BTreeSet<String>,
    picks_wcs: Vec<[f64; 2]>,
    delta_anchors: Vec<[f64; 2]>,
    snap_ops: Vec<SnapOp>,
    active_ucs: Option<UcsFrameDto>,
    sysvars_after: BTreeMap<String, SysVarValueDto>,
    has_any_delta: bool,
}

/// Replays a recorded exercise and produces a validated, frame-/scale-normalized DAG.
pub fn extract_normalized_dag(
    input: &RecordedExerciseInput,
) -> Result<AnalyzedExercise, KnowledgeError> {
    if input.events.is_empty() {
        return Err(KnowledgeError::InvalidField {
            detail: format!("exercise '{}' has zero trace events", input.exercise_id),
        });
    }
    let timeline = TraceTimeline::replay(&input.events).map_err(|err| KnowledgeError::Trace {
        message: err.to_string(),
    })?;
    let keyframes_all_verified =
        !timeline.keyframe_checks.is_empty() && timeline.keyframe_checks.iter().all(|k| k.matched);

    let mut commands: Vec<CommandAccum> = Vec::new();
    let mut open_map: BTreeMap<u64, usize> = BTreeMap::new();
    let mut active_stack: Vec<usize> = Vec::new();
    let mut initial_snap_points: BTreeMap<String, Vec<(&'static str, [f64; 2])>> = BTreeMap::new();
    let mut saw_any_command = false;
    let mut handle_last_owner: BTreeMap<String, usize> = BTreeMap::new();
    let mut last_ucs_setter: Option<(usize, Option<String>)> = None;
    let mut ucs_angles_observed: Vec<f64> = Vec::new();

    for ev in &input.events {
        match &ev.payload {
            TraceEventPayloadDto::CommandLifecycle {
                phase, global_name, ..
            } => {
                let norm = normalize_command_name(global_name);
                match phase {
                    CommandPhase::WillStart => {
                        saw_any_command = true;
                        let cid = ev.command_id.unwrap_or(ev.seq);
                        let idx = commands.len();
                        commands.push(CommandAccum {
                            command_id: cid,
                            global_command: norm,
                            seq_start: ev.seq,
                            seq_end: ev.seq,
                            outcome: CommandOutcome::Active,
                            active_ucs: ev.ucs.clone(),
                            ..CommandAccum::default()
                        });
                        open_map.insert(cid, idx);
                        active_stack.push(idx);
                    }
                    CommandPhase::Ended | CommandPhase::Cancelled | CommandPhase::Failed => {
                        let idx_opt = ev
                            .command_id
                            .and_then(|cid| open_map.remove(&cid))
                            .or_else(|| active_stack.pop());
                        if let Some(idx) = idx_opt {
                            active_stack.retain(|&i| i != idx);
                            let cmd = &mut commands[idx];
                            cmd.seq_end = ev.seq;
                            cmd.outcome = match phase {
                                CommandPhase::Ended => CommandOutcome::Active,
                                CommandPhase::Cancelled => CommandOutcome::Cancelled,
                                CommandPhase::Failed => CommandOutcome::Failed,
                                CommandPhase::WillStart => CommandOutcome::Active,
                            };
                            if matches!(phase, CommandPhase::Ended)
                                && classify_command_role(&cmd.global_command)
                                    == OperationRole::UndoOrRedo
                                && (cmd.global_command == "U" || cmd.global_command == "UNDO")
                                && let Some(prev) = commands[..idx].iter_mut().rev().find(|c| {
                                    c.outcome == CommandOutcome::Active
                                        && classify_command_role(&c.global_command)
                                            != OperationRole::UndoOrRedo
                                })
                            {
                                prev.outcome = CommandOutcome::Undone;
                            }
                        }
                    }
                }
            }
            TraceEventPayloadDto::EntityDelta { delta } => {
                let cur_idx = ev
                    .command_id
                    .and_then(|cid| open_map.get(&cid).copied())
                    .or_else(|| active_stack.last().copied());
                match delta {
                    EntityDeltaDto::Appended { handle, after }
                    | EntityDeltaDto::UnErased { handle, after } => {
                        if let Some(idx) = cur_idx {
                            let cmd = &mut commands[idx];
                            cmd.created.insert(handle.clone());
                            cmd.has_any_delta = true;
                            cmd.seq_end = cmd.seq_end.max(ev.seq);
                            collect_entity_anchors(after, &mut cmd.delta_anchors);
                            cmd.snap_ops.push(SnapOp::Upsert {
                                handle: handle.clone(),
                                feats: extract_snap_features(after),
                            });
                        }
                    }
                    EntityDeltaDto::Modified { handle, after, .. } => {
                        if let Some(idx) = cur_idx {
                            let cmd = &mut commands[idx];
                            cmd.modified.insert(handle.clone());
                            cmd.has_any_delta = true;
                            cmd.seq_end = cmd.seq_end.max(ev.seq);
                            collect_entity_anchors(after, &mut cmd.delta_anchors);
                            cmd.snap_ops.push(SnapOp::Upsert {
                                handle: handle.clone(),
                                feats: extract_snap_features(after),
                            });
                        }
                    }
                    EntityDeltaDto::Erased { handle, before } => {
                        if let Some(idx) = cur_idx {
                            let cmd = &mut commands[idx];
                            cmd.erased.insert(handle.clone());
                            cmd.has_any_delta = true;
                            cmd.seq_end = cmd.seq_end.max(ev.seq);
                            collect_entity_anchors(before, &mut cmd.delta_anchors);
                            cmd.snap_ops.push(SnapOp::Erase {
                                handle: handle.clone(),
                            });
                        }
                    }
                }
            }
            TraceEventPayloadDto::PromptInteraction {
                kind: PromptInteractionKind::PickPoint { wcs, .. },
                ..
            } => {
                let cur_idx = ev
                    .command_id
                    .and_then(|cid| open_map.get(&cid).copied())
                    .or_else(|| active_stack.last().copied());
                if let Some(idx) = cur_idx {
                    commands[idx].picks_wcs.push([wcs[0], wcs[1]]);
                }
            }
            TraceEventPayloadDto::SysVarDelta { name, after, .. } => {
                let cur_idx = ev
                    .command_id
                    .and_then(|cid| open_map.get(&cid).copied())
                    .or_else(|| active_stack.last().copied());
                if let Some(idx) = cur_idx {
                    commands[idx]
                        .sysvars_after
                        .insert(name.clone(), after.clone());
                    commands[idx].has_any_delta = true;
                }
            }
            TraceEventPayloadDto::UcsChanged { after, .. } => {
                let ang = normalize_angle_180(after.x_axis[1].atan2(after.x_axis[0]).to_degrees());
                if !is_cardinal_angle(ang) {
                    ucs_angles_observed.push(ang);
                }
            }
            TraceEventPayloadDto::SceneKeyframe { entities, .. } => {
                // Baseline entities present before any command serve as initial snap targets.
                if !saw_any_command {
                    for (h, rec) in entities {
                        initial_snap_points
                            .entry(h.clone())
                            .or_insert_with(|| extract_snap_features(rec));
                    }
                }
            }
            _ => {}
        }
        if let Some(ucs) = &ev.ucs {
            let ang = normalize_angle_180(ucs.x_axis[1].atan2(ucs.x_axis[0]).to_degrees());
            if !is_cardinal_angle(ang) {
                ucs_angles_observed.push(ang);
            }
        }
    }

    let scene = timeline.to_geometry_scene();
    let fg = FeatureGraphExtractor::default().extract(&scene);
    let (normalization_basis, frame_angle_deg) =
        choose_normalization_frame(&ucs_angles_observed, &fg.relations);
    let (frame_origin, scale_reference, aspect_ratio_bucket) =
        compute_scene_frame(&timeline.entities, frame_angle_deg);

    let active_roles: Vec<OperationRole> = commands
        .iter()
        .filter(|c| c.outcome == CommandOutcome::Active)
        .map(|c| classify_command_role(&c.global_command))
        .collect();
    let target_signature = build_target_signature_core(
        &scene,
        &fg.relations,
        &active_roles,
        &aspect_ratio_bucket,
        !ucs_angles_observed.is_empty(),
    );

    let snap_tol = (scale_reference * 1e-4).max(1e-6);
    let bucket_cell = (snap_tol * 16.0).max(scale_reference * 0.02);
    let mut nodes: Vec<DagNodeDto> = Vec::with_capacity(commands.len());
    let mut edges_set: BTreeSet<DagEdgeDto> = BTreeSet::new();
    let mut entity_snap_producers: BTreeMap<String, usize> = BTreeMap::new();
    let mut live_snap_points = initial_snap_points;
    let mut snap_gen: BTreeMap<String, u64> = BTreeMap::new();
    type SnapBucketEntry = (String, u64, &'static str, [f64; 2]);
    let mut spatial_buckets: Option<BTreeMap<(i64, i64), Vec<SnapBucketEntry>>> = None;
    let mut buckets_overflowed = false;

    for (idx, cmd) in commands.iter().enumerate() {
        let role = classify_command_role(&cmd.global_command);
        let committed_picks = select_committed_picks(&cmd.picks_wcs, &cmd.delta_anchors, snap_tol);

        // ConsumesHandle causal edges (ObservedTrace).
        for h in cmd.modified.iter().chain(cmd.erased.iter()) {
            if let Some(&producer) = handle_last_owner.get(h)
                && producer < idx
            {
                edges_set.insert(DagEdgeDto {
                    from: producer,
                    to: idx,
                    kind: DagEdgeKind::ConsumesHandle { handle: h.clone() },
                    epistemic: EpistemicClassification::ObservedTrace,
                });
            }
        }

        // Lazily activate coarse spatial bucketing once active snap entities exceed 64.
        if live_snap_points.len() > 64 && spatial_buckets.is_none() && !buckets_overflowed {
            let mut built: BTreeMap<(i64, i64), Vec<SnapBucketEntry>> = BTreeMap::new();
            let mut ok = true;
            'build_buckets: for (h, feats) in &live_snap_points {
                let g = snap_gen.get(h).copied().unwrap_or(0);
                for &(feat_kind, pt) in feats {
                    let (Some(bx), Some(by)) = (
                        bucket_coord(pt[0], bucket_cell),
                        bucket_coord(pt[1], bucket_cell),
                    ) else {
                        ok = false;
                        break 'build_buckets;
                    };
                    built
                        .entry((bx, by))
                        .or_default()
                        .push((h.clone(), g, feat_kind, pt));
                }
            }
            if ok {
                spatial_buckets = Some(built);
            } else {
                buckets_overflowed = true;
            }
        }

        // SnapsToGeometry causal edges (Inferred — queries pre-command geometry snapshot!).
        for pick in &committed_picks {
            if let Some(ref buckets) = spatial_buckets
                && let (Some(bx), Some(by)) = (
                    bucket_coord(pick[0], bucket_cell),
                    bucket_coord(pick[1], bucket_cell),
                )
            {
                let mut matched_handles: BTreeSet<&str> = BTreeSet::new();
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        let Some(entries) = buckets.get(&(bx + dx, by + dy)) else {
                            continue;
                        };
                        for (h, entry_gen, feat_kind, pt) in entries {
                            if matched_handles.contains(h.as_str()) {
                                continue;
                            }
                            if snap_gen.get(h.as_str()).copied().unwrap_or(0) != *entry_gen {
                                continue;
                            }
                            if let Some(&producer) = entity_snap_producers.get(h.as_str())
                                && producer < idx
                                && dist2(*pick, *pt) <= snap_tol
                            {
                                edges_set.insert(DagEdgeDto {
                                    from: producer,
                                    to: idx,
                                    kind: DagEdgeKind::SnapsToGeometry {
                                        handle: h.clone(),
                                        feature_kind: (*feat_kind).to_owned(),
                                    },
                                    epistemic: EpistemicClassification::Inferred,
                                });
                                matched_handles.insert(h.as_str());
                            }
                        }
                    }
                }
            } else {
                for (h, feats) in &live_snap_points {
                    if let Some(&producer) = entity_snap_producers.get(h)
                        && producer < idx
                    {
                        for (feat_kind, pt) in feats {
                            if dist2(*pick, *pt) <= snap_tol {
                                edges_set.insert(DagEdgeDto {
                                    from: producer,
                                    to: idx,
                                    kind: DagEdgeKind::SnapsToGeometry {
                                        handle: h.clone(),
                                        feature_kind: (*feat_kind).to_owned(),
                                    },
                                    epistemic: EpistemicClassification::Inferred,
                                });
                                break;
                            }
                        }
                    }
                }
            }
        }

        // ExecutesInFrame causal edge when operating under a non-world UCS set earlier.
        let active_angle = cmd
            .active_ucs
            .as_ref()
            .map(|u| normalize_angle_180(u.x_axis[1].atan2(u.x_axis[0]).to_degrees()))
            .unwrap_or(0.0);
        if !is_cardinal_angle(active_angle)
            && role != OperationRole::SetUcsFrame
            && let Some((setter_idx, ref ucs_name)) = last_ucs_setter
            && setter_idx < idx
        {
            edges_set.insert(DagEdgeDto {
                from: setter_idx,
                to: idx,
                kind: DagEdgeKind::ExecutesInFrame {
                    ucs_name: ucs_name.clone(),
                },
                epistemic: EpistemicClassification::ObservedTrace,
            });
        }

        // Register producers & advance snap state strictly AFTER creating incoming edges so `from < to`.
        for h in &cmd.created {
            handle_last_owner.insert(h.clone(), idx);
        }
        for h in &cmd.modified {
            handle_last_owner.insert(h.clone(), idx);
        }
        let mut overflow = false;
        for snap_op in &cmd.snap_ops {
            match snap_op {
                SnapOp::Upsert { handle, feats } => {
                    let g = snap_gen
                        .entry(handle.clone())
                        .and_modify(|v| *v += 1)
                        .or_insert(1);
                    let gen_val = *g;
                    if feats.is_empty() {
                        live_snap_points.remove(handle);
                        entity_snap_producers.remove(handle);
                    } else {
                        live_snap_points.insert(handle.clone(), feats.clone());
                        entity_snap_producers.insert(handle.clone(), idx);
                        if let Some(ref mut buckets) = spatial_buckets {
                            for &(feat_kind, pt) in feats {
                                let (Some(bx), Some(by)) = (
                                    bucket_coord(pt[0], bucket_cell),
                                    bucket_coord(pt[1], bucket_cell),
                                ) else {
                                    overflow = true;
                                    break;
                                };
                                buckets.entry((bx, by)).or_default().push((
                                    handle.clone(),
                                    gen_val,
                                    feat_kind,
                                    pt,
                                ));
                            }
                        }
                    }
                }
                SnapOp::Erase { handle } => {
                    snap_gen
                        .entry(handle.clone())
                        .and_modify(|v| *v += 1)
                        .or_insert(1);
                    live_snap_points.remove(handle);
                    entity_snap_producers.remove(handle);
                }
            }
        }
        if overflow {
            buckets_overflowed = true;
            spatial_buckets = None;
        }
        if role == OperationRole::SetUcsFrame {
            let name = cmd.active_ucs.as_ref().and_then(|u| u.name.clone());
            last_ucs_setter = Some((idx, name));
        }

        let normalized_picks = committed_picks
            .iter()
            .map(|p| normalize_point(*p, frame_origin, frame_angle_deg, scale_reference))
            .collect();
        let normalized_params = extract_normalized_params(cmd, &timeline.entities, scale_reference);

        nodes.push(DagNodeDto {
            node_index: idx,
            command_id: cmd.command_id,
            global_command: cmd.global_command.clone(),
            role,
            outcome: cmd.outcome,
            seq_start: cmd.seq_start,
            seq_end: cmd.seq_end,
            created_handles: cmd.created.iter().cloned().collect(),
            modified_handles: cmd.modified.iter().cloned().collect(),
            erased_handles: cmd.erased.iter().cloned().collect(),
            active_frame_angle_deg: active_angle,
            normalized_params,
            normalized_picks,
            epistemic: EpistemicClassification::ObservedTrace,
            sequence_origin: SequenceOrigin::RecordedHumanTrace,
        });
    }

    let mut all_handles = BTreeSet::new();
    for node in &nodes {
        all_handles.extend(node.created_handles.iter().cloned());
        all_handles.extend(node.modified_handles.iter().cloned());
        all_handles.extend(node.erased_handles.iter().cloned());
    }
    let provenance = ProvenanceRefDto {
        session_id: timeline.session_id.clone(),
        exercise_id: input.exercise_id.clone(),
        tier: input.tier.clone(),
        source_file_name: input.source_file_name.clone(),
        trace_sha256: input.trace_sha256.clone(),
        drawing_sha256: input.drawing_sha256.clone(),
        seq_start: 0,
        seq_end: timeline.last_seq.unwrap_or(0),
        command_ids: nodes.iter().map(|n| n.command_id).collect(),
        handles: all_handles.into_iter().collect(),
        epistemic: EpistemicClassification::ObservedTrace,
        sequence_origin: SequenceOrigin::RecordedHumanTrace,
    };

    let dag = NormalizedDagDto {
        exercise_id: input.exercise_id.clone(),
        session_id: timeline.session_id.clone(),
        tier: input.tier.clone(),
        normalization_basis,
        scale_reference,
        frame_angle_deg,
        frame_origin,
        aspect_ratio_bucket,
        target_signature,
        nodes,
        edges: edges_set.into_iter().collect(),
        provenance,
    };
    dag.validate()?;

    Ok(AnalyzedExercise {
        timeline,
        dag,
        keyframes_all_verified,
        input: input.clone(),
    })
}

/// Normalizes an AutoCAD global command token (`"_LINE"`, `"._FILLET"` -> `"LINE"`, `"FILLET"`).
#[must_use]
pub fn normalize_command_name(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(['_', '.', '-'])
        .to_ascii_uppercase()
}

/// Classifies a canonical AutoCAD command name into its abstract DAG [`OperationRole`].
#[must_use]
pub fn classify_command_role(cmd: &str) -> OperationRole {
    match cmd {
        "LINE" | "PLINE" | "POLYLINE" | "CIRCLE" | "ARC" | "RECTANG" | "RECTANGLE" | "POLYGON"
        | "ELLIPSE" | "SPLINE" | "POINT" => OperationRole::CreatePrimitive,
        "XLINE" | "RAY" => OperationRole::ConstructScaffolding,
        "OFFSET" => OperationRole::ModifyOffset,
        "TRIM" => OperationRole::ModifyTrim,
        "EXTEND" => OperationRole::ModifyExtend,
        "FILLET" => OperationRole::ModifyFillet,
        "CHAMFER" => OperationRole::ModifyChamfer,
        "MIRROR" => OperationRole::TransformMirror,
        "ARRAY" | "ARRAYRECT" | "ARRAYPOLAR" | "ARRAYPATH" => OperationRole::TransformArray,
        "COPY" => OperationRole::TransformCopy,
        "MOVE" => OperationRole::TransformMove,
        "ROTATE" => OperationRole::TransformRotate,
        "UCS" => OperationRole::SetUcsFrame,
        "INSERT" | "MINSERT" => OperationRole::InsertBlock,
        "HATCH" | "BHATCH" => OperationRole::AnnotateHatch,
        c if c.starts_with("DIM") && c != "DIMSTYLE" => OperationRole::AnnotateDimension,
        "TEXT" | "MTEXT" | "LEADER" | "QLEADER" | "MLEADER" => OperationRole::AnnotateText,
        "LAYER" | "CLAYER" | "DIMSTYLE" | "UNITS" => OperationRole::ConfigureLayer,
        "ERASE" => OperationRole::Erase,
        "U" | "UNDO" | "REDO" | "OOPS" => OperationRole::UndoOrRedo,
        _ => OperationRole::Other,
    }
}

/// Correlates raw editor `PromptedForPoint` picks against affected entity anchors so extra
/// rubber-band cursor-tracking samples (observed in AutoCAD 2027 `live_qual_02`) do not masquerade
/// as committed vertices.
fn select_committed_picks(picks: &[[f64; 2]], anchors: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    if !anchors.is_empty() {
        let mut matched = Vec::new();
        for &p in picks {
            let is_anchor = anchors.iter().any(|&a| dist2(p, a) <= tol);
            if is_anchor && !matched.iter().any(|&m| dist2(p, m) <= tol) {
                matched.push(p);
            }
        }
        if !matched.is_empty() {
            return matched;
        }
    }
    let mut deduped = Vec::new();
    for &p in picks {
        if deduped.last().is_none_or(|&prev| dist2(prev, p) > tol) {
            deduped.push(p);
        }
    }
    deduped
}

fn collect_entity_anchors(rec: &CanonicalEntityRecordDto, out: &mut Vec<[f64; 2]>) {
    if let Some(s) = rec.start {
        out.push([s.x, s.y]);
    }
    if let Some(e) = rec.end {
        out.push([e.x, e.y]);
    }
    if let Some(c) = rec.center {
        out.push([c.x, c.y]);
    }
    if let Some(EntityGeometryDetailDto::Polyline { vertices, .. }) = &rec.detail {
        for v in vertices {
            out.push([v.x, v.y]);
        }
    }
}

fn extract_snap_features(rec: &CanonicalEntityRecordDto) -> Vec<(&'static str, [f64; 2])> {
    let mut feats = Vec::new();
    if let Some(c) = rec.center {
        feats.push(("center", [c.x, c.y]));
    }
    if let Some(s) = rec.start {
        feats.push(("endpoint", [s.x, s.y]));
    }
    if let Some(e) = rec.end {
        feats.push(("endpoint", [e.x, e.y]));
        if let Some(s) = rec.start {
            feats.push(("midpoint", [(s.x + e.x) * 0.5, (s.y + e.y) * 0.5]));
        }
    }
    if let Some(EntityGeometryDetailDto::Polyline { vertices, .. }) = &rec.detail {
        for v in vertices {
            feats.push(("endpoint", [v.x, v.y]));
        }
    }
    feats
}

/// Computes frame-aligned `(frame_origin_wcs, scale_reference_diag, aspect_ratio_bucket)`
/// so bounding diagonal and aspect ratio remain invariant under rotation + uniform scale + shift.
fn compute_scene_frame(
    entities: &BTreeMap<String, CanonicalEntityRecordDto>,
    frame_angle_deg: f64,
) -> ([f64; 2], f64, String) {
    let rad = -frame_angle_deg.to_radians();
    let (s, c) = rad.sin_cos();
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut push_local = |rx: f64, ry: f64| {
        if rx.is_finite() && ry.is_finite() {
            min_x = min_x.min(rx);
            min_y = min_y.min(ry);
            max_x = max_x.max(rx);
            max_y = max_y.max(ry);
        }
    };

    for rec in entities.values() {
        if let Some(p) = rec.start.filter(|p| p.is_finite()) {
            push_local(p.x * c - p.y * s, p.x * s + p.y * c);
        }
        if let Some(p) = rec.end.filter(|p| p.is_finite()) {
            push_local(p.x * c - p.y * s, p.x * s + p.y * c);
        }
        if let Some(center) = rec.center.filter(|p| p.is_finite()) {
            let cx = center.x * c - center.y * s;
            let cy = center.x * s + center.y * c;
            if let Some(r) = rec.radius.filter(|r| r.is_finite() && *r >= 0.0) {
                push_local(cx - r, cy - r);
                push_local(cx + r, cy + r);
            } else {
                push_local(cx, cy);
            }
        }
        if let Some(EntityGeometryDetailDto::Polyline { vertices, .. }) = &rec.detail {
            for v in vertices {
                if v.x.is_finite() && v.y.is_finite() {
                    push_local(v.x * c - v.y * s, v.x * s + v.y * c);
                }
            }
        }
    }

    if !min_x.is_finite() {
        return ([0.0, 0.0], 1.0, "degenerate".to_owned());
    }
    let w = (max_x - min_x).max(0.0);
    let h = (max_y - min_y).max(0.0);
    let diag = (w * w + h * h).sqrt();
    let scale_ref = if diag > 1e-9 { diag } else { 1.0 };
    // Rotate frame-aligned midpoint back to WCS so `normalize_point` remains consistent.
    let local_cx = (min_x + max_x) * 0.5;
    let local_cy = (min_y + max_y) * 0.5;
    let inv_rad = frame_angle_deg.to_radians();
    let (is, ic) = inv_rad.sin_cos();
    let origin = [local_cx * ic - local_cy * is, local_cx * is + local_cy * ic];
    let bucket = aspect_ratio_bucket(w, h);
    (origin, scale_ref, bucket)
}

/// Classifies a bounding-box aspect ratio into a canonical scale-invariant bucket.
#[must_use]
pub fn aspect_ratio_bucket(w: f64, h: f64) -> String {
    if w <= 1e-9 || h <= 1e-9 {
        return "degenerate".to_owned();
    }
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
}

/// Builds a dimensionless, frame-invariant [`TargetFeatureSignatureDto`] directly from a
/// [`GeometrySceneDto`] and its extracted relations using local-frame bounds (including circle
/// `center ± radius` when `bbox_2d` is `None`).
#[must_use]
pub fn build_scene_signature(
    scene: &GeometrySceneDto,
    relations: &[GeometricRelationDto],
) -> TargetFeatureSignatureDto {
    let (_, frame_angle_deg) = choose_normalization_frame(&[], relations);
    let rad = -frame_angle_deg.to_radians();
    let (s, c) = rad.sin_cos();
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut push_local = |rx: f64, ry: f64| {
        if rx.is_finite() && ry.is_finite() {
            min_x = min_x.min(rx);
            min_y = min_y.min(ry);
            max_x = max_x.max(rx);
            max_y = max_y.max(ry);
        }
    };

    for e in &scene.entities {
        if let Some(b) = e.bbox_2d {
            for (x, y) in [
                (b.min_x, b.min_y),
                (b.max_x, b.min_y),
                (b.max_x, b.max_y),
                (b.min_x, b.max_y),
            ] {
                if x.is_finite() && y.is_finite() {
                    push_local(x * c - y * s, x * s + y * c);
                }
            }
        } else {
            if let Some(p) = e.start.filter(|p| p.is_finite()) {
                push_local(p.x * c - p.y * s, p.x * s + p.y * c);
            }
            if let Some(p) = e.end.filter(|p| p.is_finite()) {
                push_local(p.x * c - p.y * s, p.x * s + p.y * c);
            }
            if let Some(center) = e.center.filter(|p| p.is_finite()) {
                let cx = center.x * c - center.y * s;
                let cy = center.x * s + center.y * c;
                if let Some(r) = e.radius.filter(|r| r.is_finite() && *r >= 0.0) {
                    push_local(cx - r, cy - r);
                    push_local(cx + r, cy + r);
                } else {
                    push_local(cx, cy);
                }
            }
            if let Some(EntityGeometryDetailDto::Polyline { vertices, .. }) = &e.detail {
                for v in vertices {
                    if v.x.is_finite() && v.y.is_finite() {
                        push_local(v.x * c - v.y * s, v.x * s + v.y * c);
                    }
                }
            }
        }
    }

    let (w, h) = if min_x.is_finite() {
        ((max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
    } else {
        (0.0, 0.0)
    };
    let bucket = aspect_ratio_bucket(w, h);
    build_target_signature_core(scene, relations, &[], &bucket, false)
}

fn bucket_coord(v: f64, cell: f64) -> Option<i64> {
    if cell <= 0.0 || !cell.is_finite() {
        return None;
    }
    let q = (v / cell).floor();
    if !q.is_finite() || q.abs() > 1e15 {
        return None;
    }
    Some(q as i64)
}

fn choose_normalization_frame(
    ucs_angles: &[f64],
    relations: &[GeometricRelationDto],
) -> (NormalizationBasis, f64) {
    if let Some(&ang) = ucs_angles.first() {
        return (NormalizationBasis::ActiveUcs, ang);
    }
    for rel in relations {
        if let GeometricRelationDto::RotatedFrameCluster { angle_deg, .. } = rel {
            let norm = normalize_angle_180(*angle_deg);
            if !is_cardinal_angle(norm) {
                return (NormalizationBasis::PrincipalFrame, norm);
            }
        }
    }
    (NormalizationBasis::TranslationAndScaleOnly, 0.0)
}

fn build_target_signature_core(
    scene: &GeometrySceneDto,
    relations: &[GeometricRelationDto],
    active_command_roles: &[OperationRole],
    aspect_ratio_bucket: &str,
    uses_rotated_ucs: bool,
) -> TargetFeatureSignatureDto {
    let mut entity_counts: BTreeMap<String, u32> = BTreeMap::new();
    let mut is_closed_profile = false;
    let mut has_hatch = false;
    let mut has_dimension = false;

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
    }

    let mut relation_counts: BTreeMap<String, u32> = BTreeMap::new();
    let mut sym_count = 0u32;
    let mut has_fillet = false;
    let mut has_chamfer = false;
    let mut has_trim = false;
    let mut has_offset = false;
    let mut has_array = false;
    let mut rotated_cluster = false;

    for rel in relations {
        let key = match rel {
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
                sym_count += 1;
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
                rotated_cluster = true;
                "rotated_frame_cluster"
            }
        };
        *relation_counts.entry(key.to_owned()).or_insert(0) += 1;
    }

    for role in active_command_roles {
        match role {
            OperationRole::ModifyFillet => has_fillet = true,
            OperationRole::ModifyChamfer => has_chamfer = true,
            OperationRole::ModifyTrim => has_trim = true,
            OperationRole::ModifyOffset => has_offset = true,
            OperationRole::TransformArray => has_array = true,
            OperationRole::AnnotateHatch => has_hatch = true,
            OperationRole::AnnotateDimension => has_dimension = true,
            _ => {}
        }
    }

    let symmetry_order = match sym_count {
        0 => 0,
        1 => 1,
        _ => 2,
    };

    TargetFeatureSignatureDto {
        entity_counts,
        relation_counts,
        aspect_ratio_bucket: aspect_ratio_bucket.to_owned(),
        symmetry_order,
        uses_rotated_ucs: uses_rotated_ucs || rotated_cluster,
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

fn extract_normalized_params(
    cmd: &CommandAccum,
    entities: &BTreeMap<String, CanonicalEntityRecordDto>,
    scale_ref: f64,
) -> BTreeMap<String, f64> {
    let mut params = BTreeMap::new();
    for (k, v) in &cmd.sysvars_after {
        if let SysVarValueDto::Float(val) = v
            && val.is_finite()
            && *val > 0.0
            && matches!(
                k.as_str(),
                "FILLETRAD" | "CHAMFERA" | "CHAMFERB" | "OFFSETDIST"
            )
        {
            params.insert(
                format!("{}_ratio", k.to_ascii_lowercase()),
                round_6(*val / scale_ref),
            );
        }
    }
    if cmd.created.len() == 1
        && let Some(h) = cmd.created.iter().next()
        && let Some(rec) = entities.get(h)
    {
        if let (Some(s), Some(e)) = (rec.start, rec.end)
            && rec.entity_type == "LINE"
        {
            params.insert(
                "length_ratio".to_owned(),
                round_6(dist2([s.x, s.y], [e.x, e.y]) / scale_ref),
            );
        }
        if let Some(r) = rec.radius
            && r.is_finite()
            && r > 0.0
        {
            params.insert("radius_ratio".to_owned(), round_6(r / scale_ref));
        }
    }
    params
}

fn normalize_point(p: [f64; 2], origin: [f64; 2], angle_deg: f64, scale_ref: f64) -> [f64; 2] {
    let dx = p[0] - origin[0];
    let dy = p[1] - origin[1];
    let rad = -angle_deg.to_radians();
    let (s, c) = rad.sin_cos();
    let rx = (dx * c - dy * s) / scale_ref;
    let ry = (dx * s + dy * c) / scale_ref;
    [round_6(rx), round_6(ry)]
}

fn normalize_angle_180(deg: f64) -> f64 {
    let mut m = deg % 180.0;
    if m < 0.0 {
        m += 180.0;
    }
    if (180.0 - m) < 1e-6 { 0.0 } else { m }
}

fn is_cardinal_angle(deg: f64) -> bool {
    deg.abs() < 0.5 || (deg - 90.0).abs() < 0.5 || (deg - 180.0).abs() < 0.5
}

fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn round_6(val: f64) -> f64 {
    let r = (val * 1_000_000.0).round() / 1_000_000.0;
    if r == 0.0 { 0.0 } else { r }
}
