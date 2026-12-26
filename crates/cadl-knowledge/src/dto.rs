//! Versioned public DTO contracts for `cadl-knowledge`.
//!
//! Covers:
//! - Knowledge Base (`cadl.knowledge.kb` `1.0.0`)
//! - Feedback Ledger (`cadl.knowledge.feedback` `1.0.0`)
//! - Frame- and scale-normalized Construction Dependency DAGs
//! - Motif Grammar with explicit multi-path workflows
//! - Pitfall Catalog for observed drafting mistakes, consequences, and recovery operations
//! - Provenance records preserving epistemic status and historical vs. inferred sequence origin

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::KnowledgeError;

/// Stable schema identifier for serialized CADLearn knowledge bases.
pub const KNOWLEDGE_BASE_SCHEMA_ID: &str = "cadl.knowledge.kb";
/// Semantic version of [`KnowledgeBaseDto`].
pub const KNOWLEDGE_BASE_SCHEMA_VERSION: &str = "1.0.0";

/// Stable schema identifier for serialized human feedback ledgers.
pub const FEEDBACK_LEDGER_SCHEMA_ID: &str = "cadl.knowledge.feedback";
/// Semantic version of [`FeedbackLedgerDto`].
pub const FEEDBACK_LEDGER_SCHEMA_VERSION: &str = "1.0.0";

/// Explicit epistemic classification attached to every knowledge record.
///
/// Mirrors CADLearn's anti-fabrication contract across `cadl-reconstruct` and `cadl-trace`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpistemicClassification {
    /// Directly proven by live AutoCAD reactor telemetry (`events.jsonl`).
    ObservedTrace,
    /// Directly proven by AutoCAD `LOGFILEON` command-line text.
    ObservedLog,
    /// Directly proven by parsed DXF/DWG geometry facts.
    EstablishedGeometry,
    /// Reverse-constructed sequence verified by geometric replay equivalence (not historical!).
    VerifiedSyntheticPlan,
    /// Derived deterministically via heuristic generalization (e.g., snap edge or motif mining).
    Inferred,
    /// Direct residual fallback emitted when no higher-order motif explained an entity.
    UnverifiedSyntheticFallback,
    /// Missing, truncated, or ambiguous evidence.
    Unknown,
}

/// Explicitly separates historical human sequences from adjudicated or inferred sequences.
///
/// An inferred construction sequence must never be labeled as a historical recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SequenceOrigin {
    /// Directly recorded from a live human drafting session in AutoCAD.
    RecordedHumanTrace,
    /// Directly recorded from a human `LOGFILEON` transcript.
    RecordedCommandLog,
    /// Explicitly authored/approved by a human reviewer in the feedback ledger.
    AdjudicatedHumanRule,
    /// Generalized deterministically from normalized observations (never historical!).
    InferredGeneralization,
}

/// Traceable provenance reference linking any knowledge item back to a source human recording.
///
/// Uses basenames and SHA-256 hashes only — never personal host directory paths.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProvenanceRefDto {
    /// Session correlation ID matching `cadl.trace.manifest.session_id`.
    pub session_id: String,
    /// Exercise slug (e.g., `"t2_01_rounded_plate"`).
    pub exercise_id: String,
    /// Optional curriculum tier (`"T1"`–`"T6"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// Basename of the source trace file (e.g., `"events.jsonl"`). Never a host directory path.
    pub source_file_name: String,
    /// Lowercase hex SHA-256 of the exact source trace bytes.
    pub trace_sha256: String,
    /// Optional lowercase hex SHA-256 of the paired/source drawing bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing_sha256: Option<String>,
    /// Inclusive starting event `seq` inside the trace.
    pub seq_start: u64,
    /// Inclusive ending event `seq` inside the trace.
    pub seq_end: u64,
    /// Sorted command correlation IDs involved in this observation.
    #[serde(default)]
    pub command_ids: Vec<u64>,
    /// Sorted uppercase hex entity handles referenced by this observation.
    #[serde(default)]
    pub handles: Vec<String>,
    /// Epistemic status of this specific observation link.
    pub epistemic: EpistemicClassification,
    /// Whether the referenced sequence is recorded, adjudicated, or inferred.
    pub sequence_origin: SequenceOrigin,
}

impl ProvenanceRefDto {
    /// Validates hashes, sequence range, non-empty IDs, and absence of host absolute paths.
    pub fn validate(&self) -> Result<(), KnowledgeError> {
        require_non_empty(&self.session_id, "provenance.session_id")?;
        require_non_empty(&self.exercise_id, "provenance.exercise_id")?;
        require_basename_no_pii(&self.source_file_name, "provenance.source_file_name")?;
        require_sha256(&self.trace_sha256, "provenance.trace_sha256")?;
        if let Some(dsha) = &self.drawing_sha256 {
            require_sha256(dsha, "provenance.drawing_sha256")?;
        }
        if self.seq_end < self.seq_start {
            return Err(KnowledgeError::InvalidField {
                detail: format!(
                    "provenance seq_end ({}) < seq_start ({}) for session '{}'",
                    self.seq_end, self.seq_start, self.session_id
                ),
            });
        }
        if self.sequence_origin == SequenceOrigin::InferredGeneralization
            && matches!(
                self.epistemic,
                EpistemicClassification::ObservedTrace | EpistemicClassification::ObservedLog
            )
        {
            return Err(KnowledgeError::InvalidField {
                detail: format!(
                    "inferred sequence cannot claim {:?} epistemic status (session '{}')",
                    self.epistemic, self.session_id
                ),
            });
        }
        Ok(())
    }
}

/// Coarse construction role assigned to a CAD command invocation inside a dependency DAG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationRole {
    /// Primary 2D geometry creation (`LINE`, `PLINE`, `CIRCLE`, `ARC`, `RECTANG`, etc.).
    CreatePrimitive,
    /// Construction scaffolding (`XLINE`, `RAY`, reference centerlines).
    ConstructScaffolding,
    /// Parallel contour generation (`OFFSET`).
    ModifyOffset,
    /// Cutting/splitting geometry (`TRIM`).
    ModifyTrim,
    /// Extending geometry to boundary (`EXTEND`).
    ModifyExtend,
    /// Tangent arc corner blending (`FILLET`).
    ModifyFillet,
    /// Bevel corner cutting (`CHAMFER`).
    ModifyChamfer,
    /// Reflection duplication (`MIRROR`).
    TransformMirror,
    /// Linear or polar repetition (`ARRAY`, `ARRAYRECT`, `ARRAYPOLAR`).
    TransformArray,
    /// Translation duplication (`COPY`).
    TransformCopy,
    /// Translation (`MOVE`).
    TransformMove,
    /// Rotation (`ROTATE`).
    TransformRotate,
    /// Coordinate frame definition (`UCS`).
    SetUcsFrame,
    /// Block insertion (`INSERT`).
    InsertBlock,
    /// Hatching (`HATCH`, `BHATCH`).
    AnnotateHatch,
    /// Dimensioning (`DIM*`).
    AnnotateDimension,
    /// Text annotation (`TEXT`, `MTEXT`, `LEADER`).
    AnnotateText,
    /// Layer/style setup (`LAYER`, `CLAYER`).
    ConfigureLayer,
    /// Entity removal (`ERASE`).
    Erase,
    /// History reversal (`U`, `UNDO`, `OOPS`, `REDO`).
    UndoOrRedo,
    /// Uncategorized command.
    Other,
}

/// Recorded execution outcome of a command invocation.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum CommandOutcome {
    /// Command completed and remained active in the resulting drawing.
    #[default]
    Active,
    /// Command was cancelled (`*Cancel*`).
    Cancelled,
    /// Command failed during execution.
    Failed,
    /// Command completed initially, then was superseded by `UNDO`/`U`.
    Undone,
}

/// One node in a frame- and scale-normalized Construction Dependency DAG.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DagNodeDto {
    /// Topological 0-based index within the DAG (`u.node_index < v.node_index` on causal edges).
    pub node_index: usize,
    /// Original command correlation ID from the trace.
    pub command_id: u64,
    /// Canonical uppercase command name (e.g., `"LINE"`, `"FILLET"`, `"UCS"`).
    pub global_command: String,
    /// Abstract role classification.
    pub role: OperationRole,
    /// Recorded lifecycle outcome.
    pub outcome: CommandOutcome,
    /// Inclusive starting event `seq`.
    pub seq_start: u64,
    /// Inclusive ending event `seq`.
    pub seq_end: u64,
    /// Handles newly created (`Appended`/`UnErased`) by this node.
    pub created_handles: Vec<String>,
    /// Handles mutated (`Modified`) by this node.
    pub modified_handles: Vec<String>,
    /// Handles erased (`Erased`) by this node.
    pub erased_handles: Vec<String>,
    /// Active UCS orientation angle in degrees `[0, 180)` relative to WCS at execution time.
    pub active_frame_angle_deg: f64,
    /// Dimensionless parameters normalized by the DAG's `scale_reference` (never raw coords).
    #[serde(default)]
    pub normalized_params: BTreeMap<String, f64>,
    /// Committed pick coordinates normalized into the DAG's local origin/rotation/scale frame.
    #[serde(default)]
    pub normalized_picks: Vec<[f64; 2]>,
    /// Epistemic status of the node (`ObservedTrace` for recorded nodes; `Inferred` if derived).
    pub epistemic: EpistemicClassification,
    /// Provenance origin (never claims inferred nodes are historical).
    pub sequence_origin: SequenceOrigin,
}

impl DagNodeDto {
    /// Validates finite normalized values and sequence bounds.
    pub fn validate(&self) -> Result<(), KnowledgeError> {
        require_non_empty(&self.global_command, "dag_node.global_command")?;
        if self.seq_end < self.seq_start {
            return Err(KnowledgeError::InvalidField {
                detail: format!(
                    "dag node {} seq_end ({}) < seq_start ({})",
                    self.node_index, self.seq_end, self.seq_start
                ),
            });
        }
        if !self.active_frame_angle_deg.is_finite() {
            return Err(KnowledgeError::NonFiniteValue {
                detail: format!(
                    "non-finite active_frame_angle_deg on dag node {}",
                    self.node_index
                ),
            });
        }
        for (k, v) in &self.normalized_params {
            if !v.is_finite() {
                return Err(KnowledgeError::NonFiniteValue {
                    detail: format!(
                        "non-finite normalized_params['{k}'] on dag node {}",
                        self.node_index
                    ),
                });
            }
        }
        for pt in &self.normalized_picks {
            if !pt[0].is_finite() || !pt[1].is_finite() {
                return Err(KnowledgeError::NonFiniteValue {
                    detail: format!("non-finite normalized pick on dag node {}", self.node_index),
                });
            }
        }
        Ok(())
    }
}

/// Causal dependency relationship between two DAG nodes (`from -> to`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "edge_kind", rename_all = "snake_case")]
pub enum DagEdgeKind {
    /// Node `to` modified, erased, or referenced an entity created or modified by `from`.
    ConsumesHandle {
        /// Uppercase hex handle connecting `from` and `to`.
        handle: String,
    },
    /// A committed pick in `to` snapped within tolerance onto geometry produced by `from`.
    SnapsToGeometry {
        /// Snapped entity handle (including construction scaffolding later erased).
        handle: String,
        /// Geometric snap feature (`"endpoint"`, `"midpoint"`, `"center"`).
        feature_kind: String,
    },
    /// Node `to` executed within a non-world UCS frame set by `from`.
    ExecutesInFrame {
        /// Optional named UCS label.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ucs_name: Option<String>,
    },
}

/// Directed causal edge (`from -> to`) inside a [`NormalizedDagDto`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DagEdgeDto {
    /// Producer node index (must satisfy `from < to`).
    pub from: usize,
    /// Consumer node index.
    pub to: usize,
    /// Dependency kind.
    pub kind: DagEdgeKind,
    /// Epistemic tag (`ObservedTrace` for direct handle mutation; `Inferred` for spatial snap).
    pub epistemic: EpistemicClassification,
}

/// Frame source used to normalize a construction DAG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NormalizationBasis {
    /// Normalized using the session's dominant active non-world UCS frame.
    ActiveUcs,
    /// Normalized using the dominant axis from WCS/feature-graph orientation.
    PrincipalFrame,
    /// Normalized by translation and uniform scale without rotation.
    TranslationAndScaleOnly,
}

/// Frame- and scale-normalized Construction Dependency DAG extracted from one recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizedDagDto {
    /// Exercise identifier.
    pub exercise_id: String,
    /// Source trace session ID.
    pub session_id: String,
    /// Optional curriculum tier (`"T1"`–`"T6"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// Basis used to orient the normalized local coordinate frame.
    pub normalization_basis: NormalizationBasis,
    /// Positive bounding diagonal used to divide linear lengths into dimensionless ratios.
    pub scale_reference: f64,
    /// Frame rotation angle subtracted during normalization, in degrees `[0, 180)`.
    pub frame_angle_deg: f64,
    /// Translation origin subtracted during normalization (WCS `[x, y]`).
    pub frame_origin: [f64; 2],
    /// Abstract aspect ratio bucket (`"square"`, `"wide"`, `"tall"`, `"elongated"`, `"degenerate"`).
    pub aspect_ratio_bucket: String,
    /// Canonical target geometry signature summarizing the resulting drawing state.
    pub target_signature: TargetFeatureSignatureDto,
    /// Ordered DAG nodes in topological execution order.
    pub nodes: Vec<DagNodeDto>,
    /// Sorted causal dependency edges (strictly acyclic: `from < to`).
    pub edges: Vec<DagEdgeDto>,
    /// Provenance link back to the original human recording.
    pub provenance: ProvenanceRefDto,
}

impl NormalizedDagDto {
    /// Validates acyclicity, node references, finite scale/frame values, and provenance.
    pub fn validate(&self) -> Result<(), KnowledgeError> {
        require_non_empty(&self.exercise_id, "dag.exercise_id")?;
        require_non_empty(&self.session_id, "dag.session_id")?;
        if !self.scale_reference.is_finite() || self.scale_reference <= 0.0 {
            return Err(KnowledgeError::NonFiniteValue {
                detail: format!(
                    "dag.scale_reference must be finite and > 0 (got {})",
                    self.scale_reference
                ),
            });
        }
        if !self.frame_angle_deg.is_finite()
            || !self.frame_origin[0].is_finite()
            || !self.frame_origin[1].is_finite()
        {
            return Err(KnowledgeError::NonFiniteValue {
                detail: "dag frame origin/angle must be finite".to_owned(),
            });
        }
        for (expected_idx, node) in self.nodes.iter().enumerate() {
            if node.node_index != expected_idx {
                return Err(KnowledgeError::InvalidField {
                    detail: format!(
                        "dag node_index {} out of order (expected {expected_idx})",
                        node.node_index
                    ),
                });
            }
            node.validate()?;
        }
        for edge in &self.edges {
            if edge.from >= self.nodes.len() || edge.to >= self.nodes.len() {
                return Err(KnowledgeError::InvalidField {
                    detail: format!(
                        "dag edge ({} -> {}) references missing node (len={})",
                        edge.from,
                        edge.to,
                        self.nodes.len()
                    ),
                });
            }
            if edge.from >= edge.to {
                return Err(KnowledgeError::CycleDetected {
                    detail: format!(
                        "edge ({} -> {}) violates topological DAG order in session '{}'",
                        edge.from, edge.to, self.session_id
                    ),
                });
            }
        }
        self.provenance.validate()?;
        Ok(())
    }
}

/// Dimensionless, frame-invariant target signature matched against unseen feature graphs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TargetFeatureSignatureDto {
    /// Sorted counts of resulting active entity classes (e.g. `{"ARC": 1, "LINE": 4}`).
    #[serde(default)]
    pub entity_counts: BTreeMap<String, u32>,
    /// Sorted counts of relational edges observed or extracted (e.g. `{"tangent_fillet": 4}`).
    #[serde(default)]
    pub relation_counts: BTreeMap<String, u32>,
    /// Aspect ratio bucket (`"square"`, `"wide"`, `"tall"`, `"elongated"`, `"degenerate"`).
    pub aspect_ratio_bucket: String,
    /// Detected reflection symmetry order (`0` = none, `1` = bilateral, `2` = dual-axis).
    pub symmetry_order: u8,
    /// Whether the drawing/motif uses a rotated local frame / UCS.
    pub uses_rotated_ucs: bool,
    /// Whether the motif involves corner fillets.
    pub has_fillet: bool,
    /// Whether the motif involves corner chamfers.
    pub has_chamfer: bool,
    /// Whether the motif involves trim splits.
    pub has_trim: bool,
    /// Whether the motif involves parallel offsets.
    pub has_offset: bool,
    /// Whether the motif involves linear or polar repetition arrays.
    pub has_array: bool,
    /// Whether the motif involves hatching.
    pub has_hatch: bool,
    /// Whether the motif involves dimension annotations.
    pub has_dimension: bool,
    /// Whether a closed loop contour is present.
    pub is_closed_profile: bool,
}

impl TargetFeatureSignatureDto {
    /// Returns a deterministic canonical key string for grouping isomorphic target signatures.
    #[must_use]
    pub fn canonical_key(&self) -> String {
        let ents = self
            .entity_counts
            .iter()
            .map(|(k, v)| format!("{k}:{v}"))
            .collect::<Vec<_>>()
            .join(",");
        let rels = self
            .relation_counts
            .iter()
            .map(|(k, v)| format!("{k}:{v}"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "e=[{ents}]|r=[{rels}]|ar={}|sym={}|ucs={}|f={}|c={}|t={}|o={}|a={}|h={}|d={}|cl={}",
            self.aspect_ratio_bucket,
            self.symmetry_order,
            u8::from(self.uses_rotated_ucs),
            u8::from(self.has_fillet),
            u8::from(self.has_chamfer),
            u8::from(self.has_trim),
            u8::from(self.has_offset),
            u8::from(self.has_array),
            u8::from(self.has_hatch),
            u8::from(self.has_dimension),
            u8::from(self.is_closed_profile),
        )
    }
}

/// Dimensionless parameter binding inside a motif grammar step template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParameterBindingDto {
    /// Symbolic parameter name (e.g., `"fillet_radius_ratio"`, `"offset_distance_ratio"`).
    pub param_name: String,
    /// Human-readable dimensionless formula or constraint (e.g., `"r / min(W, H) < 0.5"`).
    pub constraint_expr: String,
    /// Observed normalized median/representative value, if measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_ratio: Option<f64>,
}

/// Context guard restricting when a workflow variant should be preferred.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ContextGuardDto {
    /// Feature predicate key (e.g., `"all_corner_radii_equal"`, `"symmetric_entity_count >= 4"`).
    pub predicate: String,
    /// Expected boolean or comparison value encoded canonically (e.g., `"true"`, `">=4"`).
    pub expected: String,
}

/// One abstract parameterized step inside a workflow template or grammar rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepTemplateDto {
    /// 0-based order inside the workflow template.
    pub step_order: usize,
    /// Abstract role classification.
    pub role: OperationRole,
    /// Canonical AutoCAD command template (e.g., `"FILLET"`, `"RECTANG"`, `"UCS"`).
    pub canonical_command: String,
    /// Concise symbolic parameter slots (e.g., `["Polyline", "R"]`).
    #[serde(default)]
    pub parameter_slots: Vec<String>,
    /// Symbolic dimensionless parameter bindings attached to this step.
    #[serde(default)]
    pub bindings: Vec<ParameterBindingDto>,
}

/// Explicit geometric validity status — strictly independent of observed human frequency!
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeometricValidityStatus {
    /// Verified geometrically valid (e.g., replay matched target geometry or mathematically proven).
    GeometricallyValid,
    /// Observed or proposed, not yet verified by deterministic replay equivalence.
    Unverified,
    /// Proven geometrically invalid (e.g., breaks tangency/closure or contradicts target geometry).
    Invalid,
}

/// Separate geometric validity record (never inferred from human frequency).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometricValidityDto {
    /// Independent validity status.
    pub status: GeometricValidityStatus,
    /// Verification basis (e.g., `"live_trace_keyframe_verified"`, `"unverified_rule"`).
    pub evidence_basis: String,
    /// Optional factual notes or failure reasons.
    #[serde(default)]
    pub notes: Vec<String>,
}

/// Separate empirical human frequency record (never implies geometric validity!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedFrequencyDto {
    /// Number of exercise recordings using this exact workflow variant.
    pub support_count: u32,
    /// Total exercise recordings matching the parent motif's target signature.
    pub total_matching_exercises: u32,
    /// Sorted unique session IDs contributing to `support_count`.
    #[serde(default)]
    pub session_ids: BTreeSet<String>,
}

/// Decomposed deterministic ranking score (prevents opaque hidden weights).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriorityScoreBreakdownDto {
    /// Component from empirical human support (bounded integer milli-points).
    pub frequency_component_milli: i64,
    /// Component from step economy (fewer active operations => higher score).
    pub economy_component_milli: i64,
    /// Explicit adjustment from validated human feedback entries (`0` if none).
    pub feedback_delta_milli: i64,
    /// Total composite score (`frequency + economy + feedback`).
    pub total_milli: i64,
}

impl PriorityScoreBreakdownDto {
    /// Computes the deterministic composite sum.
    #[must_use]
    pub fn compute(frequency: i64, economy: i64, feedback: i64) -> Self {
        Self {
            frequency_component_milli: frequency,
            economy_component_milli: economy,
            feedback_delta_milli: feedback,
            total_milli: frequency.saturating_add(economy).saturating_add(feedback),
        }
    }
}

/// One valid or candidate construction workflow variant inside a [`MotifDto`].
///
/// Multiple valid paths are preserved simultaneously instead of collapsing to a single sequence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowVariantDto {
    /// Deterministic variant slug within the parent motif.
    pub variant_id: String,
    /// Human-readable description of this construction strategy.
    pub label: String,
    /// Ordered abstract parameterized step templates.
    pub step_templates: Vec<StepTemplateDto>,
    /// Context guards specifying when this strategy is preferred.
    #[serde(default)]
    pub context_guards: Vec<ContextGuardDto>,
    /// **Geometric validity** — strictly separated from human frequency.
    pub validity: GeometricValidityDto,
    /// **Observed human frequency** — strictly separated from geometric validity.
    pub observed_frequency: ObservedFrequencyDto,
    /// Transparent decomposed ranking score (zero hidden weights).
    pub priority_breakdown: PriorityScoreBreakdownDto,
    /// Epistemic classification of this variant.
    pub epistemic: EpistemicClassification,
    /// Whether this variant came from recorded human traces, adjudicated rules, or generalization.
    pub sequence_origin: SequenceOrigin,
    /// Original human recordings (or adjudicated feedback references) supporting this variant.
    #[serde(default)]
    pub provenance: Vec<ProvenanceRefDto>,
}

impl WorkflowVariantDto {
    /// Validates non-empty IDs, finite parameter bindings, validity/epistemic consistency, and provenance.
    pub fn validate(&self) -> Result<(), KnowledgeError> {
        require_non_empty(&self.variant_id, "variant.variant_id")?;
        require_non_empty(&self.label, "variant.label")?;
        require_non_empty(
            &self.validity.evidence_basis,
            "variant.validity.evidence_basis",
        )?;
        if self.sequence_origin == SequenceOrigin::InferredGeneralization
            && matches!(
                self.epistemic,
                EpistemicClassification::ObservedTrace | EpistemicClassification::ObservedLog
            )
        {
            return Err(KnowledgeError::InvalidField {
                detail: format!(
                    "variant '{}' cannot claim observed epistemic status when inferred",
                    self.variant_id
                ),
            });
        }
        if self.observed_frequency.session_ids.len()
            > self.observed_frequency.support_count as usize
        {
            return Err(KnowledgeError::InvalidField {
                detail: format!(
                    "variant '{}' session_ids count exceeds support_count",
                    self.variant_id
                ),
            });
        }
        for step in &self.step_templates {
            for b in &step.bindings {
                if b.observed_ratio.is_some_and(|r| !r.is_finite()) {
                    return Err(KnowledgeError::NonFiniteValue {
                        detail: format!(
                            "non-finite observed_ratio on variant '{}' param '{}'",
                            self.variant_id, b.param_name
                        ),
                    });
                }
            }
        }
        let expected_total = self
            .priority_breakdown
            .frequency_component_milli
            .saturating_add(self.priority_breakdown.economy_component_milli)
            .saturating_add(self.priority_breakdown.feedback_delta_milli);
        if self.priority_breakdown.total_milli != expected_total {
            return Err(KnowledgeError::InvalidField {
                detail: format!(
                    "variant '{}' priority_breakdown.total_milli ({}) != component sum ({expected_total})",
                    self.variant_id, self.priority_breakdown.total_milli
                ),
            });
        }
        for p in &self.provenance {
            p.validate()?;
        }
        Ok(())
    }
}

/// Formal Motif Grammar production rule linking a target signature to valid workflow templates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotifGrammarRuleDto {
    /// Deterministic rule slug (e.g., `"rule_rounded_rect_via_fillet_pline"`).
    pub rule_id: String,
    /// Motif ID produced by this grammar rule.
    pub motif_id: String,
    /// Target signature pattern matched on unseen drawings.
    pub target_signature: TargetFeatureSignatureDto,
    /// Ordered abstract step skeleton expressing the construction production.
    pub production_steps: Vec<OperationRole>,
    /// Context guards refining rule applicability.
    #[serde(default)]
    pub context_guards: Vec<ContextGuardDto>,
    /// Epistemic status of the grammar rule.
    pub epistemic: EpistemicClassification,
    /// Origin of this rule (`InferredGeneralization` for mined rules, `AdjudicatedHumanRule` for human rules).
    pub sequence_origin: SequenceOrigin,
}

/// Recurring geometric construction pattern with multiple valid workflows and full provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotifDto {
    /// Deterministic motif identifier slug.
    pub motif_id: String,
    /// Concise human-readable title.
    pub title: String,
    /// Dimensionless, frame-invariant geometric target signature.
    pub target_signature: TargetFeatureSignatureDto,
    /// All retained construction path variants (multiple valid paths supported explicitly).
    pub workflows: Vec<WorkflowVariantDto>,
    /// IDs of pitfalls in [`KnowledgeBaseDto::pitfalls`] linked to this motif.
    #[serde(default)]
    pub linked_pitfall_ids: Vec<String>,
    /// Epistemic status of the grouped motif concept.
    pub epistemic: EpistemicClassification,
    /// Provenance references across all exercises contributing to this motif.
    #[serde(default)]
    pub provenance: Vec<ProvenanceRefDto>,
}

impl MotifDto {
    /// Validates motif metadata, unique workflow IDs, and embedded invariants.
    pub fn validate(&self) -> Result<(), KnowledgeError> {
        require_non_empty(&self.motif_id, "motif.motif_id")?;
        require_non_empty(&self.title, "motif.title")?;
        let mut seen_variants = BTreeSet::new();
        for w in &self.workflows {
            if !seen_variants.insert(w.variant_id.as_str()) {
                return Err(KnowledgeError::InvalidField {
                    detail: format!(
                        "duplicate variant_id '{}' in motif '{}'",
                        w.variant_id, self.motif_id
                    ),
                });
            }
            w.validate()?;
        }
        for p in &self.provenance {
            p.validate()?;
        }
        Ok(())
    }
}

/// Deterministic category for observed drafting mistakes and pitfall warnings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MistakeCategory {
    /// Command cancelled and immediately restarted (e.g., wrong `FILLETRAD` or option).
    ImmediateCancelRetry,
    /// `U`/`UNDO` reversal followed by reconstructed replacement.
    UndoAndReconstruct,
    /// Newly drawn entity erased and redrawn.
    EraseAndRedraw,
    /// Entity created on default layer/style then patched up immediately.
    PropertyPatchup,
    /// Modifying command completed with zero database or sysvar deltas.
    ZeroDeltaCommand,
    /// Geometric or standards defect flagged by `cadl-analysis` `DefectDetector`.
    DraftingDefectObserved,
    /// Explicitly adjudicated human pitfall entry.
    AdjudicatedWarning,
}

/// Pitfall Catalog entry capturing a mistake, consequence, recovery operations, and provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PitfallCatalogEntryDto {
    /// Deterministic pitfall slug.
    pub pitfall_id: String,
    /// Mistake classification.
    pub category: MistakeCategory,
    /// Concise warning headline.
    pub title: String,
    /// Command, sysvar, or defect trigger signature (e.g., `"FILLET"`, `"OPEN_CONTOUR_MICRO_GAP"`).
    pub trigger_signature: String,
    /// Factual description of the drafting mistake observed or warned against.
    pub drafting_mistake: String,
    /// Concrete downstream geometric or workflow consequence.
    pub consequence: String,
    /// Observed or adjudicated recovery operation sequence (e.g., `["UNDO", "FILLET(R)", ...]`).
    #[serde(default)]
    pub recovery_operations: Vec<String>,
    /// Deterministic preventive guidance for learners.
    pub preventive_guidance: String,
    /// Empirical count across recorded sessions (`0` if solely adjudicated).
    pub observed_support_count: u32,
    /// Epistemic classification (`ObservedTrace` when directly observed, `Inferred` / `Adjudicated`).
    pub epistemic: EpistemicClassification,
    /// Sequence origin for the recovery operations.
    pub sequence_origin: SequenceOrigin,
    /// Provenance links back to original human recordings.
    #[serde(default)]
    pub provenance: Vec<ProvenanceRefDto>,
}

impl PitfallCatalogEntryDto {
    /// Validates required non-empty fields and provenance records.
    pub fn validate(&self) -> Result<(), KnowledgeError> {
        require_non_empty(&self.pitfall_id, "pitfall.pitfall_id")?;
        require_non_empty(&self.title, "pitfall.title")?;
        require_non_empty(&self.trigger_signature, "pitfall.trigger_signature")?;
        require_non_empty(&self.drafting_mistake, "pitfall.drafting_mistake")?;
        require_non_empty(&self.consequence, "pitfall.consequence")?;
        require_non_empty(&self.preventive_guidance, "pitfall.preventive_guidance")?;
        for p in &self.provenance {
            p.validate()?;
        }
        Ok(())
    }
}

/// Top-level versioned deterministic Knowledge Base (`cadl.knowledge.kb` `1.0.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeBaseDto {
    /// Schema identifier (`cadl.knowledge.kb`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Sorted list of source exercise IDs compiled into this KB.
    #[serde(default)]
    pub source_exercise_ids: Vec<String>,
    /// Sorted SHA-256 digests of every source exercise trace (`exercise_id -> trace_sha256`).
    #[serde(default)]
    pub source_trace_digests: BTreeMap<String, String>,
    /// Normalized Construction Dependency DAGs indexed by `exercise_id`.
    #[serde(default)]
    pub dags: BTreeMap<String, NormalizedDagDto>,
    /// Formal Motif Grammar rules indexed canonically by `rule_id`.
    #[serde(default)]
    pub motif_grammar: BTreeMap<String, MotifGrammarRuleDto>,
    /// Learned construction motifs indexed canonically by `motif_id`.
    #[serde(default)]
    pub motifs: BTreeMap<String, MotifDto>,
    /// Pitfall Catalog entries indexed canonically by `pitfall_id`.
    #[serde(default)]
    pub pitfalls: BTreeMap<String, PitfallCatalogEntryDto>,
    /// Optional defect threshold overrides applied via validated human feedback.
    #[serde(default)]
    pub defect_thresholds: BTreeMap<String, f64>,
    /// Sorted IDs of validated, approved feedback entries folded into this KB.
    #[serde(default)]
    pub applied_feedback_ids: Vec<String>,
    /// Non-fatal compilation warnings (e.g., skipped pending feedback entries).
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

impl KnowledgeBaseDto {
    /// Constructs an empty valid `KnowledgeBaseDto` (`1.0.0`).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            schema: KNOWLEDGE_BASE_SCHEMA_ID.to_owned(),
            schema_version: KNOWLEDGE_BASE_SCHEMA_VERSION.to_owned(),
            source_exercise_ids: Vec::new(),
            source_trace_digests: BTreeMap::new(),
            dags: BTreeMap::new(),
            motif_grammar: BTreeMap::new(),
            motifs: BTreeMap::new(),
            pitfalls: BTreeMap::new(),
            defect_thresholds: BTreeMap::new(),
            applied_feedback_ids: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    /// Validates schema header, DAG acyclicity, motifs, pitfalls, digests, and finite thresholds.
    pub fn validate(&self) -> Result<(), KnowledgeError> {
        if self.schema != KNOWLEDGE_BASE_SCHEMA_ID {
            return Err(KnowledgeError::SchemaMismatch {
                expected: KNOWLEDGE_BASE_SCHEMA_ID.to_owned(),
                found: self.schema.clone(),
            });
        }
        if !self.schema_version.starts_with("1.") {
            return Err(KnowledgeError::UnsupportedVersion {
                version: self.schema_version.clone(),
            });
        }
        for (ex_id, sha) in &self.source_trace_digests {
            require_sha256(sha, &format!("source_trace_digests[{ex_id}]"))?;
        }
        for (k, dag) in &self.dags {
            if k != &dag.exercise_id {
                return Err(KnowledgeError::InvalidField {
                    detail: format!("dags key '{k}' != dag.exercise_id '{}'", dag.exercise_id),
                });
            }
            dag.validate()?;
        }
        for (k, motif) in &self.motifs {
            if k != &motif.motif_id {
                return Err(KnowledgeError::InvalidField {
                    detail: format!("motifs key '{k}' != motif.motif_id '{}'", motif.motif_id),
                });
            }
            for pid in &motif.linked_pitfall_ids {
                if !self.pitfalls.contains_key(pid) {
                    return Err(KnowledgeError::InvalidField {
                        detail: format!("motif '{k}' links missing pitfall_id '{pid}'"),
                    });
                }
            }
            motif.validate()?;
        }
        for (k, pitfall) in &self.pitfalls {
            if k != &pitfall.pitfall_id {
                return Err(KnowledgeError::InvalidField {
                    detail: format!(
                        "pitfalls key '{k}' != pitfall.pitfall_id '{}'",
                        pitfall.pitfall_id
                    ),
                });
            }
            pitfall.validate()?;
        }
        for (k, rule) in &self.motif_grammar {
            if k != &rule.rule_id {
                return Err(KnowledgeError::InvalidField {
                    detail: format!("motif_grammar key '{k}' != rule.rule_id '{}'", rule.rule_id),
                });
            }
            require_non_empty(&rule.motif_id, "motif_grammar.motif_id")?;
            if !self.motifs.contains_key(&rule.motif_id) {
                return Err(KnowledgeError::InvalidField {
                    detail: format!(
                        "motif_grammar rule '{k}' references missing motif_id '{}'",
                        rule.motif_id
                    ),
                });
            }
        }
        for (k, v) in &self.defect_thresholds {
            if !v.is_finite() || *v < 0.0 {
                return Err(KnowledgeError::NonFiniteValue {
                    detail: format!("invalid defect_thresholds['{k}'] = {v}"),
                });
            }
        }
        Ok(())
    }
}

/// Approval state for a human feedback ledger entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackApprovalStatus {
    /// Awaiting review — must NOT modify authoritative knowledge.
    Pending,
    /// Reviewed and approved — eligible to be applied after strict validation.
    Approved,
    /// Explicitly rejected — retained for audit history, never applied.
    Rejected,
}

/// Explicit validated mutation requested by a human reviewer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FeedbackActionDto {
    /// Adjust an existing workflow variant's explicit feedback ranking delta (`-10_000..=10_000`).
    AdjustVariantPriority {
        /// Target motif slug.
        motif_id: String,
        /// Target workflow variant slug.
        variant_id: String,
        /// Explicit signed adjustment in milli-points.
        delta_milli: i64,
    },
    /// Attach a context guard narrowing when an existing workflow variant applies.
    AddContextGuard {
        /// Target motif slug.
        motif_id: String,
        /// Target workflow variant slug.
        variant_id: String,
        /// Context guard predicate to add.
        guard: ContextGuardDto,
    },
    /// Register an additional valid alternative construction path with explicit validity evidence.
    RegisterAlternativeVariant {
        /// Target motif slug (must exist in KB).
        motif_id: String,
        /// New alternative workflow variant.
        variant: WorkflowVariantDto,
    },
    /// Register a human-reviewed pitfall catalog entry.
    RegisterPitfall {
        /// Validated pitfall entry.
        entry: PitfallCatalogEntryDto,
    },
    /// Override a named geometric defect threshold (`>= 0`, finite).
    AdjustDefectThreshold {
        /// Defect code (e.g., `"OPEN_CONTOUR_MICRO_GAP"`).
        defect_code: String,
        /// Positive finite threshold value.
        value: f64,
    },
}

/// One append-only human feedback adjudication entry inside [`FeedbackLedgerDto`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackEntryDto {
    /// Unique deterministic feedback identifier (e.g., `"fb-0001"`).
    pub feedback_id: String,
    /// Reviewer role (e.g., `"cad_instructor"`, `"mechanical_engineer"` — no PII required).
    pub author_role: String,
    /// Approval state (`Pending`, `Approved`, `Rejected`).
    pub approval_status: FeedbackApprovalStatus,
    /// Human-readable rationale for this decision.
    pub rationale: String,
    /// Optional provenance link if justified by a recorded session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<ProvenanceRefDto>,
    /// Requested action.
    pub action: FeedbackActionDto,
}

/// Versioned append-only human feedback ledger (`cadl.knowledge.feedback` `1.0.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackLedgerDto {
    /// Schema identifier (`cadl.knowledge.feedback`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Ordered entries in append-only review sequence.
    #[serde(default)]
    pub entries: Vec<FeedbackEntryDto>,
}

impl FeedbackLedgerDto {
    /// Constructs an empty valid feedback ledger (`1.0.0`).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            schema: FEEDBACK_LEDGER_SCHEMA_ID.to_owned(),
            schema_version: FEEDBACK_LEDGER_SCHEMA_VERSION.to_owned(),
            entries: Vec::new(),
        }
    }

    /// Validates ledger schema header, unique IDs, non-empty rationales, and action bounds.
    pub fn validate(&self) -> Result<(), KnowledgeError> {
        if self.schema != FEEDBACK_LEDGER_SCHEMA_ID {
            return Err(KnowledgeError::SchemaMismatch {
                expected: FEEDBACK_LEDGER_SCHEMA_ID.to_owned(),
                found: self.schema.clone(),
            });
        }
        if !self.schema_version.starts_with("1.") {
            return Err(KnowledgeError::UnsupportedVersion {
                version: self.schema_version.clone(),
            });
        }
        let mut seen = BTreeSet::new();
        for entry in &self.entries {
            if entry.feedback_id.trim().is_empty() {
                return Err(KnowledgeError::FeedbackValidation {
                    feedback_id: entry.feedback_id.clone(),
                    detail: "feedback_id must not be empty".to_owned(),
                });
            }
            if !seen.insert(entry.feedback_id.as_str()) {
                return Err(KnowledgeError::FeedbackValidation {
                    feedback_id: entry.feedback_id.clone(),
                    detail: "duplicate feedback_id".to_owned(),
                });
            }
            if entry.author_role.trim().is_empty() || entry.rationale.trim().is_empty() {
                return Err(KnowledgeError::FeedbackValidation {
                    feedback_id: entry.feedback_id.clone(),
                    detail: "author_role and rationale must not be empty".to_owned(),
                });
            }
            if let Some(p) = &entry.provenance {
                p.validate()?;
            }
            match &entry.action {
                FeedbackActionDto::AdjustVariantPriority {
                    motif_id,
                    variant_id,
                    delta_milli,
                } => {
                    if motif_id.trim().is_empty() || variant_id.trim().is_empty() {
                        return Err(KnowledgeError::FeedbackValidation {
                            feedback_id: entry.feedback_id.clone(),
                            detail: "motif_id and variant_id must not be empty".to_owned(),
                        });
                    }
                    if !(-10_000..=10_000).contains(delta_milli) {
                        return Err(KnowledgeError::FeedbackValidation {
                            feedback_id: entry.feedback_id.clone(),
                            detail: format!("delta_milli {delta_milli} outside [-10000, 10000]"),
                        });
                    }
                }
                FeedbackActionDto::AddContextGuard {
                    motif_id,
                    variant_id,
                    guard,
                } => {
                    if motif_id.trim().is_empty()
                        || variant_id.trim().is_empty()
                        || guard.predicate.trim().is_empty()
                        || guard.expected.trim().is_empty()
                    {
                        return Err(KnowledgeError::FeedbackValidation {
                            feedback_id: entry.feedback_id.clone(),
                            detail: "guard target and predicate/expected must not be empty"
                                .to_owned(),
                        });
                    }
                }
                FeedbackActionDto::RegisterAlternativeVariant { motif_id, variant } => {
                    if motif_id.trim().is_empty() {
                        return Err(KnowledgeError::FeedbackValidation {
                            feedback_id: entry.feedback_id.clone(),
                            detail: "motif_id must not be empty".to_owned(),
                        });
                    }
                    variant
                        .validate()
                        .map_err(|err| KnowledgeError::FeedbackValidation {
                            feedback_id: entry.feedback_id.clone(),
                            detail: err.to_string(),
                        })?;
                    if variant.validity.status == GeometricValidityStatus::GeometricallyValid
                        && variant.validity.evidence_basis.trim().is_empty()
                    {
                        return Err(KnowledgeError::FeedbackValidation {
                            feedback_id: entry.feedback_id.clone(),
                            detail: "GeometricallyValid variant requires explicit evidence_basis"
                                .to_owned(),
                        });
                    }
                }
                FeedbackActionDto::RegisterPitfall { entry: pitfall } => {
                    pitfall
                        .validate()
                        .map_err(|err| KnowledgeError::FeedbackValidation {
                            feedback_id: entry.feedback_id.clone(),
                            detail: err.to_string(),
                        })?;
                }
                FeedbackActionDto::AdjustDefectThreshold { defect_code, value } => {
                    if defect_code.trim().is_empty() {
                        return Err(KnowledgeError::FeedbackValidation {
                            feedback_id: entry.feedback_id.clone(),
                            detail: "defect_code must not be empty".to_owned(),
                        });
                    }
                    if !value.is_finite() || *value < 0.0 {
                        return Err(KnowledgeError::FeedbackValidation {
                            feedback_id: entry.feedback_id.clone(),
                            detail: format!("threshold value {value} must be finite and >= 0"),
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

fn require_non_empty(value: &str, field: &str) -> Result<(), KnowledgeError> {
    if value.trim().is_empty() {
        return Err(KnowledgeError::InvalidField {
            detail: format!("{field} must not be empty"),
        });
    }
    Ok(())
}

fn require_sha256(value: &str, field: &str) -> Result<(), KnowledgeError> {
    if !cadl_ingest::is_valid_sha256(value) {
        return Err(KnowledgeError::InvalidField {
            detail: format!("invalid SHA-256 digest in {field}: '{value}'"),
        });
    }
    Ok(())
}

fn require_basename_no_pii(value: &str, field: &str) -> Result<(), KnowledgeError> {
    require_non_empty(value, field)?;
    if value.contains('/') || value.contains('\\') || value.contains(':') || value.contains("..") {
        return Err(KnowledgeError::PersonalPathDetected {
            field: field.to_owned(),
        });
    }
    Ok(())
}
