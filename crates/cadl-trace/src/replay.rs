//! Deterministic delta replay, keyframe checksum verification, and scene projection.
//!
//! Purely factual state reconstruction — zero motif mining, zero heuristic inference, zero AI.

use std::collections::BTreeMap;

use cadl_analysis::{
    EntitySummaryDto, GEOMETRY_SCENE_SCHEMA_ID, GEOMETRY_SCENE_SCHEMA_VERSION, GeometrySceneDto,
    LayerSummaryDto, UnitsStatusDto, ValueOrigin,
};
use serde::{Deserialize, Serialize};

use crate::{
    CanonicalEntityRecordDto, CommandPhase, EntityDeltaDto, RecordingStatus, SysVarValueDto,
    TraceError, TraceEventEnvelopeDto, TraceEventPayloadDto, TraceSessionManifestDto, UcsFrameDto,
};

/// Canonical state-hash input serialized with sorted `BTreeMap` keys.
#[derive(Serialize)]
struct CanonicalStateDigestInput<'a> {
    entities: &'a BTreeMap<String, CanonicalEntityRecordDto>,
    sysvars: &'a BTreeMap<String, SysVarValueDto>,
}

/// Computes the canonical lowercase hex SHA-256 over sorted `(entities, sysvars)` JSON.
pub fn compute_state_sha256(
    entities: &BTreeMap<String, CanonicalEntityRecordDto>,
    sysvars: &BTreeMap<String, SysVarValueDto>,
) -> Result<String, TraceError> {
    let payload = CanonicalStateDigestInput { entities, sysvars };
    let bytes = serde_json::to_vec(&payload).map_err(|err| TraceError::Serialization {
        message: err.to_string(),
    })?;
    Ok(cadl_ingest::sha256_hex(&bytes))
}

/// Verification result emitted for one `SceneKeyframe` encountered during replay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyframeCheckDto {
    /// Event sequence number of the keyframe.
    pub seq: u64,
    /// `true` when entity map, sysvars, and canonical SHA-256 match replayed state exactly.
    pub matched: bool,
    /// Expected SHA-256 from keyframe.
    pub expected_sha256: String,
    /// Recomputed SHA-256 from accumulated deltas.
    pub actual_sha256: String,
    /// Handles present in keyframe but missing from replayed delta state.
    pub missing_handles: Vec<String>,
    /// Handles present in replayed delta state but absent from keyframe.
    pub extra_handles: Vec<String>,
    /// Handles present in both maps with differing entity payloads.
    pub differing_handles: Vec<String>,
    /// System-variable names whose values differed between keyframe and replayed state.
    pub differing_sysvars: Vec<String>,
}

/// Snapshot of an open command invocation on the replay stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenCommandDto {
    /// Command correlation ID.
    pub command_id: u64,
    /// Global command name.
    pub global_name: String,
    /// Nesting depth.
    pub nest_depth: u32,
    /// Sequence number of `CommandLifecycle::WillStart`.
    pub start_seq: u64,
}

/// Result of deterministically replaying a trace stream (full or up to `target_seq`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceTimeline {
    /// Session manifest from `SessionStart`, if seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<TraceSessionManifestDto>,
    /// Session correlation ID.
    pub session_id: String,
    /// Highest event sequence number applied, if any event was processed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seq: Option<u64>,
    /// Total events applied.
    pub event_count: usize,
    /// Completed commands observed (`CommandPhase::Ended`).
    pub completed_command_count: u64,
    /// Cancelled commands observed (`CommandPhase::Cancelled`).
    pub cancelled_command_count: u64,
    /// Failed commands observed (`CommandPhase::Failed`).
    pub failed_command_count: u64,
    /// Current recording status.
    pub status: RecordingStatus,
    /// Currently active UCS frame, if observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_ucs: Option<UcsFrameDto>,
    /// Unclosed commands still on stack (empty on clean completed traces).
    pub open_commands: Vec<OpenCommandDto>,
    /// Replayed handle-indexed modelspace entities.
    pub entities: BTreeMap<String, CanonicalEntityRecordDto>,
    /// Replayed tracked system variables.
    pub sysvars: BTreeMap<String, SysVarValueDto>,
    /// Computed canonical SHA-256 of the replayed final state.
    pub state_sha256: String,
    /// Verification outcomes for every `SceneKeyframe` encountered.
    pub keyframe_checks: Vec<KeyframeCheckDto>,
    /// Non-fatal ordering or correlation anomalies (e.g. unclosed commands on abort).
    pub warnings: Vec<String>,
}

impl TraceTimeline {
    /// Replays an entire ordered trace event slice strictly from `seq = 0`.
    pub fn replay(events: &[TraceEventEnvelopeDto]) -> Result<Self, TraceError> {
        replay_internal(events, None)
    }

    /// Replays events up to and including `target_seq`.
    pub fn replay_until_seq(
        events: &[TraceEventEnvelopeDto],
        target_seq: u64,
    ) -> Result<Self, TraceError> {
        replay_internal(events, Some(target_seq))
    }

    /// Projects the replayed entity map into a backend-agnostic `GeometrySceneDto` (`1.1.0`).
    #[must_use]
    pub fn to_geometry_scene(&self) -> GeometrySceneDto {
        let mut layers: BTreeMap<String, LayerSummaryDto> = BTreeMap::new();
        let mut entities = Vec::with_capacity(self.entities.len());

        for rec in self.entities.values() {
            let entry = layers
                .entry(rec.layer.clone())
                .or_insert_with(|| LayerSummaryDto {
                    name: rec.layer.clone(),
                    entity_count: 0,
                    off: None,
                    frozen: None,
                    color_raw: None,
                    linetype: None,
                    lineweight: None,
                });
            entry.entity_count = entry.entity_count.saturating_add(1);

            entities.push(EntitySummaryDto {
                handle: Some(rec.handle.clone()),
                entity_type: rec.entity_type.clone(),
                layer: rec.layer.clone(),
                origin: ValueOrigin::DxfStored,
                bbox_2d: None,
                center: rec.center,
                start: rec.start,
                end: rec.end,
                radius: rec.radius,
                length: None,
                area: None,
                text_value: rec.text_value.clone(),
                block_name: rec.block_name.clone(),
                color_aci: rec.color_aci,
                true_color: rec.true_color,
                linetype: rec.linetype.clone(),
                lineweight: rec.lineweight,
                extrusion: rec.extrusion,
                detail: rec.detail.clone(),
            });
        }

        let units = match self.manifest.as_ref().and_then(|m| m.units_insunits) {
            Some(code) if code > 0 => UnitsStatusDto::Known {
                insunits_code: code,
                unit_name: format!("insunits_{code}"),
            },
            _ => UnitsStatusDto::Unknown {
                reason: "Units not specified in live trace manifest.".to_owned(),
            },
        };

        GeometrySceneDto {
            schema: GEOMETRY_SCENE_SCHEMA_ID.to_owned(),
            schema_version: GEOMETRY_SCENE_SCHEMA_VERSION.to_owned(),
            backend: "cadl-trace-replay".to_owned(),
            source: None,
            acadver: self.manifest.as_ref().map(|m| m.autocad_release.clone()),
            dimlfac: None,
            units,
            layers: layers.into_values().collect(),
            entities,
            blocks: Vec::new(),
            unsupported_entities: BTreeMap::new(),
            diagnostics: Vec::new(),
        }
    }
}

fn replay_internal(
    events: &[TraceEventEnvelopeDto],
    target_seq: Option<u64>,
) -> Result<TraceTimeline, TraceError> {
    let mut manifest: Option<TraceSessionManifestDto> = None;
    let mut session_id = String::new();
    let mut last_seq: Option<u64> = None;
    let mut event_count = 0usize;
    let mut completed = 0u64;
    let mut cancelled = 0u64;
    let mut failed = 0u64;
    let mut status = RecordingStatus::Recording;
    let mut active_ucs: Option<UcsFrameDto> = None;
    let mut open_commands: Vec<OpenCommandDto> = Vec::new();
    let mut entities: BTreeMap<String, CanonicalEntityRecordDto> = BTreeMap::new();
    let mut sysvars: BTreeMap<String, SysVarValueDto> = BTreeMap::new();
    let mut keyframe_checks: Vec<KeyframeCheckDto> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    for (idx, event) in events.iter().enumerate() {
        let expected_seq = idx as u64;
        if let Some(limit) = target_seq
            && event.seq > limit
        {
            break;
        }
        event.validate()?;

        if event_count == 0 {
            session_id = event.session_id.clone();
        } else if event.session_id != session_id {
            return Err(TraceError::SessionMismatch {
                expected: session_id,
                found: event.session_id.clone(),
                seq: event.seq,
            });
        }

        if event.seq != expected_seq {
            return Err(TraceError::SequenceGapOrRegression {
                expected: expected_seq,
                found: event.seq,
                line: event_count + 1,
            });
        }
        last_seq = Some(event.seq);
        event_count += 1;

        if let Some(ucs) = &event.ucs {
            active_ucs = Some(ucs.clone());
        }

        match &event.payload {
            TraceEventPayloadDto::SessionStart {
                manifest: m,
                initial_sysvars,
            } => {
                if event.seq != 0 {
                    warnings.push(format!(
                        "SessionStart appeared at seq {} instead of 0.",
                        event.seq
                    ));
                }
                manifest = Some(m.clone());
                sysvars = initial_sysvars.clone();
                status = RecordingStatus::Recording;
            }
            TraceEventPayloadDto::RecordingStateChanged { status: next } => {
                status = *next;
            }
            TraceEventPayloadDto::CommandLifecycle {
                phase, global_name, ..
            } => match phase {
                CommandPhase::WillStart => {
                    let cmd_id = event.command_id.unwrap_or(event.seq);
                    open_commands.push(OpenCommandDto {
                        command_id: cmd_id,
                        global_name: global_name.clone(),
                        nest_depth: event.nest_depth,
                        start_seq: event.seq,
                    });
                }
                CommandPhase::Ended | CommandPhase::Cancelled | CommandPhase::Failed => {
                    match phase {
                        CommandPhase::Ended => completed += 1,
                        CommandPhase::Cancelled => cancelled += 1,
                        CommandPhase::Failed => failed += 1,
                        CommandPhase::WillStart => {}
                    }
                    if let Some(cid) = event.command_id {
                        if let Some(pos) = open_commands.iter().rposition(|c| c.command_id == cid) {
                            open_commands.remove(pos);
                        } else {
                            warnings.push(format!(
                                "CommandLifecycle {phase:?} for '{global_name}' (command_id={cid}) had no matching WillStart at seq {}.",
                                event.seq
                            ));
                        }
                    } else if open_commands.pop().is_none() {
                        warnings.push(format!(
                            "CommandLifecycle {phase:?} for '{global_name}' had empty command stack at seq {}.",
                            event.seq
                        ));
                    }
                }
            },
            TraceEventPayloadDto::EntityDelta { delta } => {
                apply_delta(&mut entities, delta, event.seq)?;
            }
            TraceEventPayloadDto::SysVarDelta {
                name,
                before,
                after,
            } => {
                if let (Some(expected_before), Some(actual_before)) = (before, sysvars.get(name))
                    && actual_before != expected_before
                {
                    warnings.push(format!(
                        "SysVar '{name}' before-value mismatch at seq {}: expected {expected_before:?}, actual {actual_before:?}.",
                        event.seq
                    ));
                }
                sysvars.insert(name.clone(), after.clone());
            }
            TraceEventPayloadDto::UcsChanged { after, .. } => {
                active_ucs = Some(after.clone());
            }
            TraceEventPayloadDto::SceneKeyframe {
                state_sha256,
                entities: kf_entities,
                sysvars: kf_sysvars,
                ..
            } => {
                let actual_sha = compute_state_sha256(&entities, &sysvars)?;
                let mut missing = Vec::new();
                let mut extra = Vec::new();
                let mut differing = Vec::new();
                for (h, rec) in kf_entities {
                    match entities.get(h) {
                        None => missing.push(h.clone()),
                        Some(cur) if cur != rec => differing.push(h.clone()),
                        Some(_) => {}
                    }
                }
                for h in entities.keys() {
                    if !kf_entities.contains_key(h) {
                        extra.push(h.clone());
                    }
                }
                let mut diff_sysvars = Vec::new();
                for (k, v) in kf_sysvars {
                    if sysvars.get(k) != Some(v) {
                        diff_sysvars.push(k.clone());
                    }
                }
                for k in sysvars.keys() {
                    if !kf_sysvars.contains_key(k) && !diff_sysvars.contains(k) {
                        diff_sysvars.push(k.clone());
                    }
                }
                diff_sysvars.sort();
                let matched = missing.is_empty()
                    && extra.is_empty()
                    && differing.is_empty()
                    && diff_sysvars.is_empty()
                    && actual_sha == *state_sha256;
                keyframe_checks.push(KeyframeCheckDto {
                    seq: event.seq,
                    matched,
                    expected_sha256: state_sha256.clone(),
                    actual_sha256: actual_sha,
                    missing_handles: missing,
                    extra_handles: extra,
                    differing_handles: differing,
                    differing_sysvars: diff_sysvars,
                });
            }
            TraceEventPayloadDto::SessionEnd { status: end_st, .. } => {
                status = *end_st;
                if !open_commands.is_empty() {
                    warnings.push(format!(
                        "SessionEnd at seq {} closed with {} unclosed command(s).",
                        event.seq,
                        open_commands.len()
                    ));
                }
            }
            TraceEventPayloadDto::StageMarker { .. }
            | TraceEventPayloadDto::PromptInteraction { .. } => {}
        }
    }

    let state_sha256 = compute_state_sha256(&entities, &sysvars)?;
    Ok(TraceTimeline {
        manifest,
        session_id,
        last_seq,
        event_count,
        completed_command_count: completed,
        cancelled_command_count: cancelled,
        failed_command_count: failed,
        status,
        active_ucs,
        open_commands,
        entities,
        sysvars,
        state_sha256,
        keyframe_checks,
        warnings,
    })
}

fn apply_delta(
    entities: &mut BTreeMap<String, CanonicalEntityRecordDto>,
    delta: &EntityDeltaDto,
    seq: u64,
) -> Result<(), TraceError> {
    match delta {
        EntityDeltaDto::Appended { handle, after } | EntityDeltaDto::UnErased { handle, after } => {
            if entities.contains_key(handle) {
                return Err(TraceError::StateMismatch {
                    seq,
                    detail: format!("cannot append/unerase already-present handle '{handle}'"),
                });
            }
            entities.insert(handle.clone(), after.as_ref().clone());
        }
        EntityDeltaDto::Modified {
            handle,
            before,
            after,
        } => {
            let Some(current) = entities.get(handle) else {
                return Err(TraceError::StateMismatch {
                    seq,
                    detail: format!("cannot modify absent handle '{handle}'"),
                });
            };
            if current != before.as_ref() {
                return Err(TraceError::StateMismatch {
                    seq,
                    detail: format!(
                        "before-snapshot mismatch modifying handle '{handle}' (possible missed delta)"
                    ),
                });
            }
            entities.insert(handle.clone(), after.as_ref().clone());
        }
        EntityDeltaDto::Erased { handle, before } => {
            let Some(current) = entities.get(handle) else {
                return Err(TraceError::StateMismatch {
                    seq,
                    detail: format!("cannot erase absent handle '{handle}'"),
                });
            };
            if current != before.as_ref() {
                return Err(TraceError::StateMismatch {
                    seq,
                    detail: format!(
                        "before-snapshot mismatch erasing handle '{handle}' (possible missed delta)"
                    ),
                });
            }
            entities.remove(handle);
        }
    }
    Ok(())
}
