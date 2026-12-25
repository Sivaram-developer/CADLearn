//! Versioned telemetry DTO contracts for `cadl-trace`.
//!
//! Covers session manifests (`cadl.trace.manifest` `1.0.0`) and append-only JSONL
//! interaction events (`cadl.trace.event` `1.0.0`) emitted by `Cadl.Autocad.Live`.

use std::collections::BTreeMap;

use cadl_analysis::{EntityGeometryDetailDto, Point2Dto, Point3Dto};
use serde::{Deserialize, Serialize};

/// Stable schema identifier for trace session manifests.
pub const TRACE_MANIFEST_SCHEMA_ID: &str = "cadl.trace.manifest";
/// Semantic version of [`TraceSessionManifestDto`].
pub const TRACE_MANIFEST_SCHEMA_VERSION: &str = "1.0.0";

/// Stable schema identifier for append-only trace event records.
pub const TRACE_EVENT_SCHEMA_ID: &str = "cadl.trace.event";
/// Semantic version of [`TraceEventEnvelopeDto`].
pub const TRACE_EVENT_SCHEMA_VERSION: &str = "1.0.0";

/// Verified .NET CLR target reported by an AutoCAD host process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostClrTarget {
    /// `.NET 8` (`net8.0-windows`) — AutoCAD `2025` (`R25.0`) and `2026.0`–`2026.1.1`.
    Net8Windows,
    /// `.NET 10` (`net10.0-windows`) — AutoCAD `2026.1.2+` and `2027` (`R26.0`).
    Net10Windows,
    /// Unrecognized or unverified CLR runtime.
    Unknown,
}

/// Lifecycle state of an interactive AutoCAD recording session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingStatus {
    /// Recording is actively capturing events.
    Recording,
    /// Recording was explicitly paused via `CADL_RECORD_PAUSE`.
    Paused,
    /// Recording closed cleanly via `CADL_RECORD_STOP`.
    Completed,
    /// Recording ended abnormally without a clean stop.
    Aborted,
}

/// Versioned manifest describing a single live AutoCAD observation session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceSessionManifestDto {
    /// Schema identifier (`cadl.trace.manifest`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Unique stable identifier correlating manifest and every `events.jsonl` record.
    pub session_id: String,
    /// AutoCAD release label (e.g. `"AutoCAD 2027 (R26.0)"`).
    pub autocad_release: String,
    /// Verified host CLR target (`net8_windows` or `net10_windows`).
    pub host_clr: HostClrTarget,
    /// Sanitized base drawing filename (avoid personal directory paths).
    pub drawing_name: String,
    /// Lowercase hex SHA-256 of the initial drawing snapshot or bytes.
    pub drawing_sha256: String,
    /// Declared `$INSUNITS` code, or `None` if unspecified/unitless.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units_insunits: Option<i32>,
    /// Periodic keyframe interval in completed commands (e.g. `25`).
    pub keyframe_interval: u32,
    /// Relative append-only trace filename (typically `"events.jsonl"`).
    pub events_file: String,
    /// Optional relative `LOGFILEON` filename paired on stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_log_file: Option<String>,
    /// Optional expected SHA-256 of `paired_log_file`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_log_sha256: Option<String>,
    /// Optional relative ASCII `DXFOUT` filename paired on stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_dxf_file: Option<String>,
    /// Optional expected SHA-256 of `paired_dxf_file`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_dxf_sha256: Option<String>,
    /// Session recording status.
    pub status: RecordingStatus,
}

impl TraceSessionManifestDto {
    /// Validates schema header and required non-empty correlation identifiers.
    pub fn validate(&self) -> Result<(), crate::TraceError> {
        if self.schema != TRACE_MANIFEST_SCHEMA_ID {
            return Err(crate::TraceError::SchemaMismatch {
                expected: TRACE_MANIFEST_SCHEMA_ID.to_owned(),
                found: self.schema.clone(),
            });
        }
        if !self.schema_version.starts_with("1.") {
            return Err(crate::TraceError::UnsupportedVersion {
                version: self.schema_version.clone(),
            });
        }
        if self.session_id.trim().is_empty() {
            return Err(crate::TraceError::InvalidField {
                detail: "session_id must not be empty".to_owned(),
            });
        }
        if !is_valid_sha256(&self.drawing_sha256) {
            return Err(crate::TraceError::InvalidField {
                detail: format!("invalid drawing_sha256 '{}'", self.drawing_sha256),
            });
        }
        for (label, digest) in [
            ("paired_log_sha256", self.paired_log_sha256.as_deref()),
            ("paired_dxf_sha256", self.paired_dxf_sha256.as_deref()),
        ] {
            if let Some(hex) = digest
                && !is_valid_sha256(hex)
            {
                return Err(crate::TraceError::InvalidField {
                    detail: format!("invalid {label} '{hex}'"),
                });
            }
        }
        if self.events_file.trim().is_empty() {
            return Err(crate::TraceError::InvalidField {
                detail: "events_file must not be empty".to_owned(),
            });
        }
        Ok(())
    }
}

/// Active User Coordinate System frame in WCS coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UcsFrameDto {
    /// Named UCS label, if saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Origin in WCS coordinates.
    pub origin: [f64; 3],
    /// Unit X axis vector in WCS coordinates.
    pub x_axis: [f64; 3],
    /// Unit Y axis vector in WCS coordinates.
    pub y_axis: [f64; 3],
}

impl UcsFrameDto {
    /// Returns `true` when origin and axes are strictly finite.
    #[must_use]
    pub fn is_finite(&self) -> bool {
        self.origin.iter().all(|v| v.is_finite())
            && self.x_axis.iter().all(|v| v.is_finite())
            && self.y_axis.iter().all(|v| v.is_finite())
    }
}

/// Typed AutoCAD system-variable value preserved losslessly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "var_type", content = "value", rename_all = "snake_case")]
pub enum SysVarValueDto {
    /// Integer system variable (`OSMODE`, `ORTHOMODE`, `POLARMODE`, etc.).
    Int(i64),
    /// Floating-point system variable (`FILLETRAD`, `OFFSETDIST`, etc.).
    Float(f64),
    /// Text system variable (`CLAYER`, `CELTYPE`, `UCSNAME`, etc.).
    Text(String),
    /// 2D point system variable.
    Point2([f64; 2]),
    /// 3D point or vector system variable (`UCSORG`, `UCSXDIR`, `UCSYDIR`).
    Point3([f64; 3]),
}

impl SysVarValueDto {
    /// Validates that any numeric coordinates/scalars are finite.
    pub fn validate_finite(&self, name: &str) -> Result<(), crate::TraceError> {
        let ok = match self {
            Self::Int(_) | Self::Text(_) => true,
            Self::Float(v) => v.is_finite(),
            Self::Point2(p) => p.iter().all(|v| v.is_finite()),
            Self::Point3(p) => p.iter().all(|v| v.is_finite()),
        };
        if !ok {
            return Err(crate::TraceError::NonFiniteValue {
                detail: format!("non-finite system variable '{name}'"),
            });
        }
        Ok(())
    }
}

/// Command lifecycle phase emitted by AutoCAD `Document` command reactors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandPhase {
    /// `Document.CommandWillStart`.
    WillStart,
    /// `Document.CommandEnded`.
    Ended,
    /// `Document.CommandCancelled`.
    Cancelled,
    /// `Document.CommandFailed`.
    Failed,
}

/// Method used to build an AutoCAD selection set during a prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionMethod {
    /// Direct single entity pick.
    Pick,
    /// Rectangular window selection.
    Window,
    /// Crossing window selection.
    Crossing,
    /// Fence selection.
    Fence,
    /// Previous selection set (`_P`).
    Previous,
    /// All entities (`_ALL`).
    All,
    /// Unknown or GUI-originated selection method.
    Other,
}

/// Structured user interaction captured during an active AutoCAD editor prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "input_kind", rename_all = "snake_case")]
pub enum PromptInteractionKind {
    /// Point picked in editor with both WCS and active UCS coordinates plus `OSMODE`.
    PickPoint {
        /// Picked point in World Coordinate System.
        wcs: [f64; 3],
        /// Picked point in active User Coordinate System.
        ucs: [f64; 3],
        /// Active `OSMODE` bitmask at pick time.
        osmode_active: u32,
    },
    /// Entity picked directly by cursor.
    EntityPick {
        /// Picked entity handle (uppercase hex).
        handle: String,
        /// Pick point in WCS.
        pick_wcs: [f64; 3],
    },
    /// Selection set confirmed at a select-objects prompt.
    SelectionSet {
        /// Selected entity handles (uppercase hex).
        handles: Vec<String>,
        /// Selection method.
        method: SelectionMethod,
    },
    /// Prompt option keyword selected (e.g. `"Radius"`, `"Multiple"`, `"Through"`).
    Keyword {
        /// Keyword text verbatim.
        value: String,
    },
    /// Literal string input.
    TextInput {
        /// Input text verbatim.
        value: String,
    },
    /// Numeric value entered at prompt.
    NumericInput {
        /// Parsed finite value.
        value: f64,
        /// Verbatim input text.
        raw: String,
    },
    /// Prompt cancelled by user (`ESC`).
    Cancelled,
}

impl PromptInteractionKind {
    /// Validates that all coordinates and numeric values are finite.
    pub fn validate_finite(&self) -> Result<(), crate::TraceError> {
        let ok = match self {
            Self::PickPoint { wcs, ucs, .. } => {
                wcs.iter().all(|v| v.is_finite()) && ucs.iter().all(|v| v.is_finite())
            }
            Self::EntityPick { pick_wcs, .. } => pick_wcs.iter().all(|v| v.is_finite()),
            Self::NumericInput { value, .. } => value.is_finite(),
            Self::SelectionSet { .. }
            | Self::Keyword { .. }
            | Self::TextInput { .. }
            | Self::Cancelled => true,
        };
        if !ok {
            return Err(crate::TraceError::NonFiniteValue {
                detail: "non-finite value in prompt_interaction".to_owned(),
            });
        }
        Ok(())
    }
}

/// Canonical handle-indexed snapshot of a single AutoCAD database entity.
///
/// Mirrors `cadl_analysis::EntitySummaryDto` geometry fields so live traces and
/// headless `accoreconsole.exe` extractions compare deterministically without lossy mapping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalEntityRecordDto {
    /// Exact uppercase hex DXF/DWG entity handle.
    pub handle: String,
    /// Canonical uppercase entity type (`"LINE"`, `"LWPOLYLINE"`, `"CIRCLE"`, `"ARC"`, etc.).
    pub entity_type: String,
    /// Assigned layer name.
    pub layer: String,
    /// Optional explicit entity ACI color override (group 62).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_aci: Option<i16>,
    /// Optional explicit 24-bit RGB true color override (group 420).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_color: Option<u32>,
    /// Optional explicit entity linetype override (group 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linetype: Option<String>,
    /// Optional explicit entity lineweight override (group 370).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineweight: Option<i32>,
    /// Optional non-default extrusion vector (omitted when `(0, 0, 1)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrusion: Option<Point3Dto>,
    /// Optional center point (`CIRCLE`, `ARC`, `ELLIPSE`, `INSERT`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<Point2Dto>,
    /// Optional start point (`LINE`, open `LWPOLYLINE`, `ARC`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Point2Dto>,
    /// Optional end point (`LINE`, open `LWPOLYLINE`, `ARC`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Point2Dto>,
    /// Optional radius (`CIRCLE`, `ARC`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// Optional raw text content (`TEXT`, `MTEXT`, `DIMENSION` override).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_value: Option<String>,
    /// Optional referenced block name (`INSERT`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_name: Option<String>,
    /// Optional rich entity-specific geometry detail (`cadl-analysis` `1.1.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<EntityGeometryDetailDto>,
}

impl CanonicalEntityRecordDto {
    /// Validates handle presence and finiteness of every numeric coordinate/detail field.
    pub fn validate(&self) -> Result<(), crate::TraceError> {
        if self.handle.trim().is_empty() {
            return Err(crate::TraceError::InvalidField {
                detail: format!("empty entity handle on {}", self.entity_type),
            });
        }
        for (name, pt) in [
            ("center", self.center),
            ("start", self.start),
            ("end", self.end),
        ] {
            if pt.is_some_and(|p| !p.is_finite()) {
                return Err(crate::TraceError::NonFiniteValue {
                    detail: format!("non-finite {name} on entity handle {}", self.handle),
                });
            }
        }
        if self.radius.is_some_and(|r| !r.is_finite()) {
            return Err(crate::TraceError::NonFiniteValue {
                detail: format!("non-finite radius on entity handle {}", self.handle),
            });
        }
        if self.extrusion.is_some_and(|e| !e.is_finite()) {
            return Err(crate::TraceError::NonFiniteValue {
                detail: format!("non-finite extrusion on entity handle {}", self.handle),
            });
        }
        if let Some(detail) = &self.detail {
            detail.validate_finite(&self.entity_type).map_err(|err| {
                crate::TraceError::NonFiniteValue {
                    detail: err.to_string(),
                }
            })?;
        }
        Ok(())
    }
}

/// Atomic database entity delta captured within a live or headless command transaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "delta_kind", rename_all = "snake_case")]
pub enum EntityDeltaDto {
    /// Entity created (`Database.ObjectAppended`).
    Appended {
        /// Handle of the created entity (must match `after.handle`).
        handle: String,
        /// Full post-append entity state.
        after: Box<CanonicalEntityRecordDto>,
    },
    /// Entity mutated (`ObjectOpenedForModify` before-snapshot + `ObjectModified` after-snapshot).
    Modified {
        /// Handle of the mutated entity (must match `before.handle` and `after.handle`).
        handle: String,
        /// Exact immutable entity state captured prior to mutation.
        before: Box<CanonicalEntityRecordDto>,
        /// Exact entity state after mutation.
        after: Box<CanonicalEntityRecordDto>,
    },
    /// Entity erased (`Database.ObjectErased`).
    Erased {
        /// Handle of the erased entity (must match `before.handle`).
        handle: String,
        /// Exact entity state prior to erasure.
        before: Box<CanonicalEntityRecordDto>,
    },
    /// Previously erased entity restored (`OOPS` / `UNDO` via `Database.ObjectReappended`).
    UnErased {
        /// Handle of the restored entity (must match `after.handle`).
        handle: String,
        /// Full restored entity state.
        after: Box<CanonicalEntityRecordDto>,
    },
}

impl EntityDeltaDto {
    /// Validates handle consistency and finiteness of embedded records.
    pub fn validate(&self) -> Result<(), crate::TraceError> {
        match self {
            Self::Appended { handle, after } | Self::UnErased { handle, after } => {
                if handle != &after.handle {
                    return Err(crate::TraceError::InvalidField {
                        detail: format!(
                            "delta handle '{handle}' does not match after.handle '{}'",
                            after.handle
                        ),
                    });
                }
                after.validate()
            }
            Self::Erased { handle, before } => {
                if handle != &before.handle {
                    return Err(crate::TraceError::InvalidField {
                        detail: format!(
                            "delta handle '{handle}' does not match before.handle '{}'",
                            before.handle
                        ),
                    });
                }
                before.validate()
            }
            Self::Modified {
                handle,
                before,
                after,
            } => {
                if handle != &before.handle || handle != &after.handle {
                    return Err(crate::TraceError::InvalidField {
                        detail: format!(
                            "delta handle '{handle}' mismatches before='{}'/after='{}'",
                            before.handle, after.handle
                        ),
                    });
                }
                before.validate()?;
                after.validate()
            }
        }
    }
}

/// Discriminated payload of one append-only trace record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event_kind", rename_all = "snake_case")]
pub enum TraceEventPayloadDto {
    /// Initial session header emitted at `seq = 0`.
    SessionStart {
        /// Session manifest snapshot.
        manifest: TraceSessionManifestDto,
        /// Initial tracked AutoCAD system variables.
        initial_sysvars: BTreeMap<String, SysVarValueDto>,
    },
    /// User-invoked pedagogical stage marker (`CADL_RECORD_MARK_STAGE`).
    StageMarker {
        /// Marker label verbatim.
        label: String,
    },
    /// Explicit recording pause/resume/abort transition.
    RecordingStateChanged {
        /// New recording status.
        status: RecordingStatus,
    },
    /// Command start/end/cancel/fail notification.
    CommandLifecycle {
        /// Reactor phase.
        phase: CommandPhase,
        /// Global canonical English command name (e.g. `"_LINE"`, `"_FILLET"`).
        global_name: String,
        /// Optional localized/aliased command name invoked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        local_name: Option<String>,
        /// Optional failure/cancellation note.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status_note: Option<String>,
    },
    /// Interactive prompt pick/selection/input event.
    PromptInteraction {
        /// Prompt message verbatim.
        prompt: String,
        /// Structured interaction payload.
        kind: PromptInteractionKind,
    },
    /// Atomic database entity mutation.
    EntityDelta {
        /// Entity delta payload.
        delta: EntityDeltaDto,
    },
    /// Tracked AutoCAD system variable change.
    SysVarDelta {
        /// Variable name (uppercase, e.g. `"FILLETRAD"`, `"CLAYER"`).
        name: String,
        /// Previous value if previously tracked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<SysVarValueDto>,
        /// New value.
        after: SysVarValueDto,
    },
    /// Active User Coordinate System transformation change.
    UcsChanged {
        /// Previous UCS frame if previously known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<UcsFrameDto>,
        /// New active UCS frame.
        after: UcsFrameDto,
    },
    /// Periodic full-state checkpoint verifying cumulative delta replay parity.
    SceneKeyframe {
        /// Completed command count at keyframe time.
        command_count: u64,
        /// Entity count in snapshot (must match `entities.len()`).
        entity_count: usize,
        /// Canonical SHA-256 hex digest over sorted `(entities, sysvars)` JSON.
        state_sha256: String,
        /// Full handle-indexed modelspace entity map.
        entities: BTreeMap<String, CanonicalEntityRecordDto>,
        /// Full tracked system-variable map.
        sysvars: BTreeMap<String, SysVarValueDto>,
    },
    /// Terminal event closing the append-only session stream.
    SessionEnd {
        /// Total completed commands captured.
        final_command_count: u64,
        /// Final status (`Completed` or `Aborted`).
        status: RecordingStatus,
    },
}

/// One self-describing line in an append-only `events.jsonl` trace file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceEventEnvelopeDto {
    /// Schema identifier (`cadl.trace.event`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Session correlation ID matching [`TraceSessionManifestDto::session_id`].
    pub session_id: String,
    /// Strictly contiguous monotonic 0-based event sequence number.
    pub seq: u64,
    /// Optional correlation ID of the enclosing command invocation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<u64>,
    /// Nesting depth of active commands (`0` outside commands, `1` top-level, `2+` transparent/nested).
    pub nest_depth: u32,
    /// Active UCS frame at the moment this event fired, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ucs: Option<UcsFrameDto>,
    /// Event-specific payload.
    pub payload: TraceEventPayloadDto,
}

impl TraceEventEnvelopeDto {
    /// Validates envelope schema, correlation ID, and payload numeric/handle invariants.
    pub fn validate(&self) -> Result<(), crate::TraceError> {
        if self.schema != TRACE_EVENT_SCHEMA_ID {
            return Err(crate::TraceError::SchemaMismatch {
                expected: TRACE_EVENT_SCHEMA_ID.to_owned(),
                found: self.schema.clone(),
            });
        }
        if !self.schema_version.starts_with("1.") {
            return Err(crate::TraceError::UnsupportedVersion {
                version: self.schema_version.clone(),
            });
        }
        if self.session_id.trim().is_empty() {
            return Err(crate::TraceError::InvalidField {
                detail: format!("empty session_id on event seq {}", self.seq),
            });
        }
        if let Some(ucs) = &self.ucs
            && !ucs.is_finite()
        {
            return Err(crate::TraceError::NonFiniteValue {
                detail: format!("non-finite active UCS on event seq {}", self.seq),
            });
        }
        match &self.payload {
            TraceEventPayloadDto::SessionStart {
                manifest,
                initial_sysvars,
            } => {
                manifest.validate()?;
                if manifest.session_id != self.session_id {
                    return Err(crate::TraceError::SessionMismatch {
                        expected: self.session_id.clone(),
                        found: manifest.session_id.clone(),
                        seq: self.seq,
                    });
                }
                for (name, val) in initial_sysvars {
                    val.validate_finite(name)?;
                }
            }
            TraceEventPayloadDto::PromptInteraction { kind, .. } => kind.validate_finite()?,
            TraceEventPayloadDto::EntityDelta { delta } => delta.validate()?,
            TraceEventPayloadDto::SysVarDelta {
                name,
                before,
                after,
            } => {
                if let Some(b) = before {
                    b.validate_finite(name)?;
                }
                after.validate_finite(name)?;
            }
            TraceEventPayloadDto::UcsChanged { before, after } => {
                if before.as_ref().is_some_and(|u| !u.is_finite()) || !after.is_finite() {
                    return Err(crate::TraceError::NonFiniteValue {
                        detail: format!("non-finite UCS change on event seq {}", self.seq),
                    });
                }
            }
            TraceEventPayloadDto::SceneKeyframe {
                entity_count,
                state_sha256,
                entities,
                sysvars,
                ..
            } => {
                if *entity_count != entities.len() {
                    return Err(crate::TraceError::InvalidField {
                        detail: format!(
                            "keyframe entity_count {entity_count} != entities.len() {}",
                            entities.len()
                        ),
                    });
                }
                if !is_valid_sha256(state_sha256) {
                    return Err(crate::TraceError::InvalidField {
                        detail: format!("invalid keyframe state_sha256 '{state_sha256}'"),
                    });
                }
                for (handle, rec) in entities {
                    if handle != &rec.handle {
                        return Err(crate::TraceError::InvalidField {
                            detail: format!(
                                "keyframe key handle '{handle}' != record.handle '{}'",
                                rec.handle
                            ),
                        });
                    }
                    rec.validate()?;
                }
                for (name, val) in sysvars {
                    val.validate_finite(name)?;
                }
            }
            TraceEventPayloadDto::StageMarker { .. }
            | TraceEventPayloadDto::RecordingStateChanged { .. }
            | TraceEventPayloadDto::CommandLifecycle { .. }
            | TraceEventPayloadDto::SessionEnd { .. } => {}
        }
        Ok(())
    }
}

fn is_valid_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
