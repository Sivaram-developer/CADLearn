//! Versioned DTO contracts for `cadl-planner` (`cadl.planner.result` `1.0.0`) and projection
//! into `cadl-reconstruct` `1.1.0` (`ReconstructedProcessDto`).

use cadl_analysis::{DrawingDefectsDto, GeometrySceneDto, Point2Dto, SourceDxfDto, VertexBulgeDto};
use cadl_knowledge::{GeometricValidityStatus, ProvenanceRefDto, TargetFeatureSignatureDto};
use cadl_log_parser::CoordinateInput;
use cadl_reconstruct::{
    CoordParamDto, EpistemicTag, GapItemDto, GeometryCorrelationStatus, NumericParamDto,
    RECONSTRUCT_SCHEMA_ID, RECONSTRUCT_SCHEMA_VERSION, ReconstructedProcessDto,
    ReconstructedStepDto, StageKind, StepLifecycle, TeachingStageDto, TypedOperation,
};
use serde::{Deserialize, Serialize};

/// Builds the default guide title and subtitle shared by CLI, MCP, and Desktop.
#[must_use]
pub fn default_guide_title_and_subtitle(
    scene: &GeometrySceneDto,
    title_override: Option<String>,
) -> (String, String) {
    let title = title_override
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| {
            format!(
                "Synthetic construction guide: {}",
                scene
                    .source
                    .as_ref()
                    .map_or("drawing.dxf", |d| d.file_name.as_str())
            )
        });
    let subtitle = "Deterministic reverse-construction guide grounded in geometry and knowledge base (not claimed historical).".to_owned();
    (title, subtitle)
}

/// Stable schema identifier for serialized reverse-construction plan sets.
pub const PLANNER_RESULT_SCHEMA_ID: &str = "cadl.planner.result";
/// Semantic version of [`ConstructionPlanSetDto`].
pub const PLANNER_RESULT_SCHEMA_VERSION: &str = "1.0.0";

/// Source strategy explaining where a candidate plan originated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStrategySource {
    /// Matched directly to a learned `cadl-knowledge` motif + workflow variant.
    KnowledgeBaseMotif,
    /// Derived by structural inverse-modifier peeling aligned with KB grammar rules.
    StructuralPeel,
    /// Hybrid of KB-matched motif provenance and geometric parameter peeling.
    HybridKbAndPeel,
    /// Direct primitive fallback when no higher-order motif explained the geometry.
    DirectFallback,
}

/// Deterministic geometric operation payload executable by [`crate::sim2d::simulate_plan`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op_kind", rename_all = "snake_case")]
pub enum PlannedOpParams {
    /// Establish a rotated/shifted 2D local UCS frame.
    SetUcs {
        /// Local frame origin in WCS.
        origin: Point2Dto,
        /// Rotation angle in degrees.
        angle_deg: f64,
    },
    /// Restore active coordinate frame back to WCS.
    ResetUcsWorld,
    /// Draw a single straight `LINE` segment in active frame coordinates.
    Line {
        /// Segment start point.
        start: Point2Dto,
        /// Segment end point.
        end: Point2Dto,
    },
    /// Draw a `LWPOLYLINE` with optional vertex bulges.
    Polyline {
        /// Vertices in order.
        vertices: Vec<VertexBulgeDto>,
        /// Whether the loop closes back to vertex 0.
        closed: bool,
    },
    /// Draw an axis-aligned rectangle (`RECTANG`).
    Rectang {
        /// First corner point.
        corner0: Point2Dto,
        /// Opposite corner point.
        corner1: Point2Dto,
    },
    /// Draw a `CIRCLE`.
    Circle {
        /// Circle center.
        center: Point2Dto,
        /// Circle radius.
        radius: f64,
    },
    /// Draw a circular `ARC`.
    Arc {
        /// Arc center.
        center: Point2Dto,
        /// Arc radius.
        radius: f64,
        /// Start angle in degrees (CCW from +X).
        start_deg: f64,
        /// End angle in degrees (CCW from +X).
        end_deg: f64,
    },
    /// Generate a parallel `OFFSET` line from an existing line step.
    Offset {
        /// Source line step index (must satisfy `< current_op_index`).
        source_op_index: usize,
        /// Signed perpendicular offset distance (`> 0` left of segment normal).
        distance: f64,
        /// Explicit expected output start point for unambiguous side selection.
        target_start: Point2Dto,
        /// Explicit expected output end point.
        target_end: Point2Dto,
    },
    /// Merge collinear split segments conceptually via `TRIM` across cutting boundaries.
    Trim {
        /// Resulting trimmed start/end segments kept after trimming.
        kept_segments: Vec<(Point2Dto, Point2Dto)>,
        /// Indices of cutting boundary steps (for dependency ordering).
        cutting_op_indices: Vec<usize>,
    },
    /// Apply tangent arc `FILLET` to a sharp-cornered polyline or pair of lines.
    Fillet {
        /// Target step index being filleted (polyline or line).
        target_op_indices: Vec<usize>,
        /// Fillet radius in drawing units.
        radius: f64,
        /// `true` when applied to all corners of a closed rectangular polyline.
        polyline_all_corners: bool,
        /// Optional expected standalone arc when filleting two separate lines.
        arc_center: Option<Point2Dto>,
        /// Start angle of generated arc (deg).
        arc_start_deg: Option<f64>,
        /// End angle of generated arc (deg).
        arc_end_deg: Option<f64>,
    },
    /// Apply bevel `CHAMFER` across a corner.
    Chamfer {
        /// Target line/polyline step indices.
        target_op_indices: Vec<usize>,
        /// First setback distance.
        dist_a: f64,
        /// Second setback distance.
        dist_b: f64,
        /// Bevel segment start point.
        bevel_start: Point2Dto,
        /// Bevel segment end point.
        bevel_end: Point2Dto,
    },
    /// Reflect geometry produced by `source_op_indices` across a symmetry axis.
    Mirror {
        /// Producer step indices whose geometry is mirrored (source retained).
        source_op_indices: Vec<usize>,
        /// First point on reflection axis.
        axis_p1: Point2Dto,
        /// Second point on reflection axis.
        axis_p2: Point2Dto,
    },
    /// Replicate a seed circular entity around a pitch circle (`ARRAYPOLAR`).
    PolarArray {
        /// Producer step index of the seed entity.
        source_op_index: usize,
        /// Pitch-circle center.
        center: Point2Dto,
        /// Total item count including the seed.
        count: usize,
        /// Angular step between consecutive copies in degrees.
        step_deg: f64,
    },
    /// Replicate a seed entity along a linear step vector (`ARRAYRECT`).
    LinearArray {
        /// Producer step index of the seed entity.
        source_op_index: usize,
        /// Total item count including the seed.
        count: usize,
        /// Step displacement vector `(dx, dy)` between consecutive items.
        step_vec: Point2Dto,
    },
    /// Place a block reference (`INSERT`).
    InsertBlock {
        /// Block definition name.
        block_name: String,
        /// Insertion position.
        position: Point2Dto,
        /// Uniform scale if known.
        scale: f64,
        /// Rotation angle in degrees.
        rotation_deg: f64,
    },
    /// Place an associative or non-associative `HATCH` marker tied to boundary host steps.
    Hatch {
        /// Pattern name if stored.
        pattern_name: Option<String>,
        /// Anchor location / bounding center.
        anchor: Point2Dto,
        /// Host boundary step indices.
        boundary_op_indices: Vec<usize>,
    },
    /// Place a `DIMENSION` annotation tied to anchor geometry.
    Dimension {
        /// First anchor point.
        first_point: Option<Point2Dto>,
        /// Second anchor point.
        second_point: Option<Point2Dto>,
        /// Measured value if stored.
        measurement: Option<f64>,
        /// Optional override text.
        text_override: Option<String>,
    },
    /// Place a `TEXT` / `MTEXT` annotation.
    Text {
        /// Anchor position.
        position: Point2Dto,
        /// Text content verbatim.
        value: String,
    },
}

/// One step in a synthesized deterministic construction plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedOpDto {
    /// Deterministic 0-based index within the plan.
    pub op_index: usize,
    /// Stable ID (`"plan-op-001"`, ...).
    pub op_id: String,
    /// Strict topological dependencies (`dep < op_index`).
    #[serde(default)]
    pub depends_on: Vec<usize>,
    /// Pedagogical stage category.
    pub stage_kind: StageKind,
    /// Canonical AutoCAD command name (`"RECTANG"`, `"FILLET"`, `"MIRROR"`, etc.).
    pub command: String,
    /// Target DXF layer name.
    pub layer: String,
    /// Concrete executable parameters.
    pub params: PlannedOpParams,
    /// Original DXF entity indices explained by this operation.
    #[serde(default)]
    pub target_entity_indices: Vec<usize>,
    /// Original DXF handles (when present) explained by this operation.
    #[serde(default)]
    pub target_handles: Vec<String>,
    /// Epistemic classification (`VerifiedSyntheticPlan`, `Inferred`, or `UnverifiedSyntheticFallback`).
    pub epistemic: EpistemicTag,
    /// Factual rationale explaining why this operation is recommended.
    pub rationale: String,
    /// Originating `cadl-knowledge` motif ID when linked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motif_id: Option<String>,
    /// Originating `cadl-knowledge` variant ID when linked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_id: Option<String>,
    /// Originating `cadl-knowledge` grammar rule ID when linked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<String>,
    /// Pitfall warnings drawn directly from `cadl-knowledge` `PitfallCatalogEntryDto`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitfall_warnings: Vec<String>,
    /// Provenance citations back to original human recordings in the KB.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provenance_refs: Vec<ProvenanceRefDto>,
}

/// Result of simulating and validating a candidate plan against the target `GeometrySceneDto`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanValidationReportDto {
    /// `true` iff every target entity matched 1-to-1 within `tolerance_used` and zero extras remain.
    pub exact_match: bool,
    /// Number of target entities matched by simulated output.
    pub matched_entity_count: usize,
    /// Total target entities evaluated.
    pub target_entity_count: usize,
    /// 0-based indices of target entities NOT reproduced by simulation.
    #[serde(default)]
    pub missing_target_indices: Vec<usize>,
    /// Simulated entities that did not match any target entity.
    pub extra_simulated_count: usize,
    /// Count of steps tagged `UnverifiedSyntheticFallback`.
    pub unverified_fallback_count: usize,
    /// Linear equivalence tolerance used during matching.
    pub tolerance_used: f64,
    /// Human-readable validation diagnostics.
    #[serde(default)]
    pub details: Vec<String>,
}

/// Decomposed deterministic ranking score for a candidate plan (zero hidden weights).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanScoreDto {
    /// Validity bonus (`10_000` for `exact_match`, `0` otherwise).
    pub validity_milli: i64,
    /// Bonus from matching a `cadl-knowledge` motif/variant (`0` if pure structural peel).
    pub kb_alignment_milli: i64,
    /// Economy bonus (fewer operations => higher score).
    pub economy_milli: i64,
    /// Penalty per `UnverifiedSyntheticFallback` step (`-200` each).
    pub fallback_penalty_milli: i64,
    /// Explicit total (`validity + kb_alignment + economy + fallback_penalty`).
    pub total_milli: i64,
}

impl PlanScoreDto {
    /// Computes the deterministic composite sum.
    #[must_use]
    pub fn compute(validity: i64, kb_alignment: i64, economy: i64, fallback_penalty: i64) -> Self {
        Self {
            validity_milli: validity,
            kb_alignment_milli: kb_alignment,
            economy_milli: economy,
            fallback_penalty_milli: fallback_penalty,
            total_milli: validity
                .saturating_add(kb_alignment)
                .saturating_add(economy)
                .saturating_add(fallback_penalty),
        }
    }
}

/// One complete plausible construction plan (never claimed historical!).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CandidatePlanDto {
    /// Deterministic plan identifier (e.g., `"plan_01_rectang_fillet"`).
    pub plan_id: String,
    /// Human-readable strategy label.
    pub label: String,
    /// Strategy origin.
    pub strategy_source: PlanStrategySource,
    /// Always `false` — synthesized plans are never claimed to be the historical sequence.
    pub is_historical: bool,
    /// Linked `cadl-knowledge` motif ID, if matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kb_motif_id: Option<String>,
    /// Linked `cadl-knowledge` workflow variant ID, if matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kb_variant_id: Option<String>,
    /// Linked `cadl-knowledge` motif grammar rule ID, if matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kb_rule_id: Option<String>,
    /// Independent KB geometric validity status, when KB-linked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kb_validity_status: Option<GeometricValidityStatus>,
    /// Independent KB empirical human support count (`0` when pure peel or unrecorded).
    pub kb_observed_support: u32,
    /// Transparent score breakdown.
    pub score: PlanScoreDto,
    /// Ordered topologically valid construction operations.
    pub steps: Vec<PlannedOpDto>,
    /// Pure-Rust 2D replay validation result against the target drawing.
    pub validation: PlanValidationReportDto,
    /// Pitfall IDs from `cadl-knowledge` relevant to this plan.
    #[serde(default)]
    pub linked_pitfall_ids: Vec<String>,
    /// Aggregated provenance references back to source KB recordings.
    #[serde(default)]
    pub provenance_refs: Vec<ProvenanceRefDto>,
}

/// Versioned planner output (`cadl.planner.result` `1.0.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstructionPlanSetDto {
    /// Schema identifier (`cadl.planner.result`).
    pub schema: String,
    /// Schema version (`1.0.0`).
    pub schema_version: String,
    /// Source DXF provenance metadata, if analyzed from a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_dxf: Option<SourceDxfDto>,
    /// Number of recorded exercises inside the supplied `cadl.knowledge.kb`.
    pub kb_source_exercise_count: usize,
    /// Dimensionless target signature built using `cadl-knowledge`'s canonical schema.
    pub target_signature: TargetFeatureSignatureDto,
    /// Sorted `cadl-knowledge` motif IDs matched (exact or structural overlap).
    #[serde(default)]
    pub matched_kb_motif_ids: Vec<String>,
    /// Ranked candidate plans (retaining valid alternatives explicitly).
    pub plans: Vec<CandidatePlanDto>,
    /// Plan ID of the top-ranked candidate.
    pub selected_plan_id: String,
    /// `true` when at least two distinct candidate plans passed `exact_match`.
    pub multiple_valid_plans_available: bool,
    /// Explicit ambiguity disclosures (never inventing a definitive historical sequence).
    #[serde(default)]
    pub ambiguity_notes: Vec<String>,
    /// Deterministic drawing defects detected on the target scene.
    pub defects: DrawingDefectsDto,
    /// Explicit limitations of synthetic reverse-construction planning.
    #[serde(default)]
    pub limitations: Vec<String>,
}

impl ConstructionPlanSetDto {
    /// Projects the selected (or named) candidate plan into a `cadl-reconstruct` `1.1.0`
    /// [`ReconstructedProcessDto`] for deterministic `cadl-docgen` lesson rendering.
    #[must_use]
    pub fn to_reconstructed_process(&self, plan_id: Option<&str>) -> ReconstructedProcessDto {
        let wanted = plan_id.unwrap_or(self.selected_plan_id.as_str());
        let plan = self
            .plans
            .iter()
            .find(|p| p.plan_id == wanted)
            .or_else(|| self.plans.first());

        let mut steps = Vec::new();
        let mut stages: Vec<TeachingStageDto> = Vec::new();
        let mut gaps: Vec<GapItemDto> = Vec::new();

        if let Some(p) = plan {
            let alt_labels: Vec<String> = self
                .plans
                .iter()
                .filter(|other| other.plan_id != p.plan_id && other.validation.exact_match)
                .map(|other| format!("{} ({})", other.label, other.plan_id))
                .collect();

            for op in &p.steps {
                let step_id = format!("step-{:03}", op.op_index + 1);
                let typed_op = to_typed_operation(&op.command, &op.params);
                let summary = format_op_summary(op);
                let prov_strings: Vec<String> = op
                    .provenance_refs
                    .iter()
                    .map(|pr| {
                        let short: String = pr.trace_sha256.chars().take(12).collect();
                        format!("{}|{}|trace:{short}", pr.exercise_id, pr.session_id)
                    })
                    .collect();

                let mut notes = Vec::new();
                if op.epistemic == EpistemicTag::VerifiedSyntheticPlan {
                    notes.push(
                        "Verified by deterministic 2D replay equivalence (not claimed as the historical sequence)."
                            .to_owned(),
                    );
                }
                if op.epistemic == EpistemicTag::UnverifiedSyntheticFallback {
                    gaps.push(GapItemDto {
                        code: "UNMATCHED_MOTIF_DIRECT_FALLBACK".to_owned(),
                        epistemic: EpistemicTag::UnverifiedSyntheticFallback,
                        message: format!(
                            "Step '{step_id}' ({}) used direct fallback without verified higher-order motif peel.",
                            op.command
                        ),
                        line_start: None,
                        line_end: None,
                        entity_handle: op.target_handles.first().cloned(),
                    });
                }

                if let Some(last) = stages.last_mut()
                    && last.kind == op.stage_kind
                {
                    last.step_ids.push(step_id.clone());
                } else {
                    stages.push(TeachingStageDto {
                        stage_id: format!("stage-{:02}", stages.len() + 1),
                        kind: op.stage_kind,
                        title: stage_title(op.stage_kind).to_owned(),
                        epistemic: EpistemicTag::Inferred,
                        step_ids: vec![step_id.clone()],
                    });
                }

                steps.push(ReconstructedStepDto {
                    step_id,
                    step_index: op.op_index,
                    source_block_index: op.op_index,
                    line_start: 0,
                    line_end: 0,
                    raw_command: Some(op.command.clone()),
                    normalized_command: Some(op.command.clone()),
                    is_repeat: false,
                    lifecycle: StepLifecycle::Active,
                    superseded_by_step_id: None,
                    epistemic: op.epistemic,
                    operation: typed_op,
                    summary,
                    geometry_matches: Vec::new(),
                    match_status: cadl_reconstruct::StepMatchStatus::NotApplicable,
                    candidate_matches: Vec::new(),
                    match_explanation: None,
                    notes,
                    rationale: Some(op.rationale.clone()),
                    motif_id: op.motif_id.clone(),
                    variant_id: op.variant_id.clone(),
                    alternative_workflows: if op.op_index == 0 {
                        alt_labels.clone()
                    } else {
                        Vec::new()
                    },
                    pitfall_warnings: op.pitfall_warnings.clone(),
                    pattern_provenance: prov_strings,
                });
            }

            if !p.validation.exact_match {
                gaps.push(GapItemDto {
                    code: "PLAN_PARTIAL_GEOMETRIC_MATCH".to_owned(),
                    epistemic: EpistemicTag::Unknown,
                    message: format!(
                        "Selected plan '{}' matched {}/{} target entities ({} missing, {} extra).",
                        p.plan_id,
                        p.validation.matched_entity_count,
                        p.validation.target_entity_count,
                        p.validation.missing_target_indices.len(),
                        p.validation.extra_simulated_count
                    ),
                    line_start: None,
                    line_end: None,
                    entity_handle: None,
                });
            }
        }

        for d in &self.defects.defects {
            gaps.push(GapItemDto {
                code: d.code.clone(),
                epistemic: EpistemicTag::EstablishedGeometry,
                message: d.message.clone(),
                line_start: None,
                line_end: None,
                entity_handle: d.entity_handles.first().cloned(),
            });
        }

        ReconstructedProcessDto {
            schema: RECONSTRUCT_SCHEMA_ID.to_owned(),
            schema_version: RECONSTRUCT_SCHEMA_VERSION.to_owned(),
            cad_family: "autocad".to_owned(),
            verification: cadl_reconstruct::ProcessVerificationStatusDto::default(),
            autocad_verified: false,
            geometry_correlation_status: GeometryCorrelationStatus::Correlated,
            source_log: None,
            source_dxf: self.source_dxf.clone(),
            steps,
            stages,
            gaps,
            limitations: self.limitations.clone(),
            ambiguity_notes: self.ambiguity_notes.clone(),
        }
    }
}

fn stage_title(kind: StageKind) -> &'static str {
    match kind {
        StageKind::DrawingSetup => "Coordinate Frame & Setup",
        StageKind::PrimaryGeometry => "Primary Geometry Construction",
        StageKind::RefinementAndEditing => "Geometry Refinement & Modifiers",
        StageKind::AnnotationAndHatching => "Annotation & Hatching",
        StageKind::Other => "Additional Operations",
    }
}

fn num_param(val: f64) -> NumericParamDto {
    NumericParamDto {
        value: val,
        raw: format!("{val:.4}"),
        line_number: 0,
        epistemic: EpistemicTag::VerifiedSyntheticPlan,
    }
}

fn pt_param(p: Point2Dto) -> CoordParamDto {
    CoordParamDto {
        value: cadl_reconstruct_abs_coord(p),
        raw: format!("{:.4},{:.4}", p.x, p.y),
        line_number: 0,
        epistemic: EpistemicTag::VerifiedSyntheticPlan,
    }
}

fn cadl_reconstruct_abs_coord(p: Point2Dto) -> CoordinateInput {
    CoordinateInput::AbsoluteCartesian {
        x: p.x,
        y: p.y,
        z: None,
    }
}

fn to_typed_operation(cmd: &str, params: &PlannedOpParams) -> TypedOperation {
    match params {
        PlannedOpParams::SetUcs { origin, angle_deg } => TypedOperation::Ucs {
            origin: Some(pt_param(*origin)),
            angle_deg: Some(num_param(*angle_deg)),
            mode: Some("Origin+Z".to_owned()),
        },
        PlannedOpParams::ResetUcsWorld => TypedOperation::Ucs {
            origin: None,
            angle_deg: None,
            mode: Some("World".to_owned()),
        },
        PlannedOpParams::Line { start, end } => TypedOperation::Line {
            points: vec![pt_param(*start), pt_param(*end)],
            closed: false,
        },
        PlannedOpParams::Polyline { vertices, closed } => TypedOperation::Pline {
            points: vertices
                .iter()
                .map(|v| pt_param(Point2Dto { x: v.x, y: v.y }))
                .collect(),
            closed: *closed,
            arc_mode_used: vertices.iter().any(|v| v.bulge.abs() > 1e-9),
            width_specified: false,
        },
        PlannedOpParams::Rectang { corner0, corner1 } => TypedOperation::Rectang {
            first_corner: Some(pt_param(*corner0)),
            second_corner: Some(pt_param(*corner1)),
            dimensions: None,
            options: Vec::new(),
        },
        PlannedOpParams::Circle { center, radius } => TypedOperation::Circle {
            center: Some(pt_param(*center)),
            radius: Some(num_param(*radius)),
            diameter: None,
            mode: None,
        },
        PlannedOpParams::Arc {
            center,
            radius,
            start_deg,
            end_deg,
        } => TypedOperation::Arc {
            points: vec![pt_param(*center)],
            radius: Some(num_param(*radius)),
            angle_deg: Some(num_param(end_deg - start_deg)),
            mode: Some("Center/Angles".to_owned()),
        },
        PlannedOpParams::Offset { distance, .. } => TypedOperation::Offset {
            distance: Some(num_param(*distance)),
            through_mode: false,
            options: Vec::new(),
        },
        PlannedOpParams::Trim { .. } => TypedOperation::Trim {
            options: Vec::new(),
            selection_notes: vec!["Synthetic trim across inferred cutting boundary.".to_owned()],
        },
        PlannedOpParams::Fillet {
            radius,
            polyline_all_corners,
            ..
        } => TypedOperation::Fillet {
            radius: Some(num_param(*radius)),
            options: if *polyline_all_corners {
                vec!["Polyline".to_owned(), "Radius".to_owned()]
            } else {
                vec!["Radius".to_owned()]
            },
        },
        PlannedOpParams::Chamfer { dist_a, dist_b, .. } => TypedOperation::Chamfer {
            distances: vec![num_param(*dist_a), num_param(*dist_b)],
            angle_deg: None,
            options: vec!["Distance".to_owned()],
        },
        PlannedOpParams::Mirror {
            axis_p1, axis_p2, ..
        } => TypedOperation::Mirror {
            first_point: Some(pt_param(*axis_p1)),
            second_point: Some(pt_param(*axis_p2)),
            erase_source: Some(false),
        },
        PlannedOpParams::PolarArray {
            center,
            count,
            step_deg,
            ..
        } => TypedOperation::Array {
            mode: "polar".to_owned(),
            count: Some(*count as u32),
            spacing: None,
            angle_deg: Some(num_param(*step_deg)),
            base_point: Some(pt_param(*center)),
        },
        PlannedOpParams::LinearArray {
            count, step_vec, ..
        } => TypedOperation::Array {
            mode: "rectangular".to_owned(),
            count: Some(*count as u32),
            spacing: Some(num_param(
                (step_vec.x * step_vec.x + step_vec.y * step_vec.y).sqrt(),
            )),
            angle_deg: None,
            base_point: None,
        },
        PlannedOpParams::InsertBlock {
            block_name,
            position,
            scale,
            rotation_deg,
        } => TypedOperation::BlockInsert {
            block_name: block_name.clone(),
            position: Some(pt_param(*position)),
            scale: Some(num_param(*scale)),
            rotation_deg: Some(num_param(*rotation_deg)),
        },
        PlannedOpParams::Hatch { pattern_name, .. } => TypedOperation::Hatch {
            pattern: pattern_name.clone(),
            scale: None,
            angle_deg: None,
            selection_mode: Some("boundary".to_owned()),
            options: Vec::new(),
        },
        PlannedOpParams::Dimension {
            first_point,
            second_point,
            measurement,
            text_override,
        } => {
            let mut pts = Vec::new();
            if let Some(a) = first_point {
                pts.push(pt_param(*a));
            }
            if let Some(b) = second_point {
                pts.push(pt_param(*b));
            }
            TypedOperation::Dimension {
                command: cmd.to_owned(),
                points: pts,
                text_override: text_override.clone(),
                measured_text: measurement.map(|m| format!("{m:.4}")),
                options: Vec::new(),
            }
        }
        PlannedOpParams::Text { position, value } => TypedOperation::Generic {
            command: cmd.to_owned(),
            raw_inputs: vec![
                format!("{:.4},{:.4}", position.x, position.y),
                value.clone(),
            ],
        },
    }
}

fn format_op_summary(op: &PlannedOpDto) -> String {
    match &op.params {
        PlannedOpParams::SetUcs { origin, angle_deg } => {
            format!(
                "Set local UCS at ({:.2}, {:.2}), Z={angle_deg:.2}°",
                origin.x, origin.y
            )
        }
        PlannedOpParams::ResetUcsWorld => "Restore UCS back to World".to_owned(),
        PlannedOpParams::Line { start, end } => {
            format!(
                "Draw LINE from ({:.2}, {:.2}) to ({:.2}, {:.2})",
                start.x, start.y, end.x, end.y
            )
        }
        PlannedOpParams::Polyline { vertices, closed } => {
            format!(
                "Draw {} LWPOLYLINE ({} vertices)",
                if *closed { "closed" } else { "open" },
                vertices.len()
            )
        }
        PlannedOpParams::Rectang { corner0, corner1 } => {
            format!(
                "Draw RECTANG from ({:.2}, {:.2}) to ({:.2}, {:.2})",
                corner0.x, corner0.y, corner1.x, corner1.y
            )
        }
        PlannedOpParams::Circle { center, radius } => {
            format!(
                "Draw CIRCLE center ({:.2}, {:.2}), R={radius:.2}",
                center.x, center.y
            )
        }
        PlannedOpParams::Arc { center, radius, .. } => {
            format!(
                "Draw ARC center ({:.2}, {:.2}), R={radius:.2}",
                center.x, center.y
            )
        }
        PlannedOpParams::Offset { distance, .. } => {
            format!("OFFSET source geometry by distance {distance:.2}")
        }
        PlannedOpParams::Trim { kept_segments, .. } => {
            format!(
                "TRIM across cutting boundary ({} kept segments)",
                kept_segments.len()
            )
        }
        PlannedOpParams::Fillet {
            radius,
            polyline_all_corners,
            ..
        } => {
            if *polyline_all_corners {
                format!("FILLET Polyline corners with R={radius:.2}")
            } else {
                format!("FILLET corner with R={radius:.2}")
            }
        }
        PlannedOpParams::Chamfer { dist_a, dist_b, .. } => {
            format!("CHAMFER corner ({dist_a:.2} x {dist_b:.2})")
        }
        PlannedOpParams::Mirror {
            axis_p1, axis_p2, ..
        } => {
            format!(
                "MIRROR across ({:.2}, {:.2})–({:.2}, {:.2})",
                axis_p1.x, axis_p1.y, axis_p2.x, axis_p2.y
            )
        }
        PlannedOpParams::PolarArray {
            count, step_deg, ..
        } => format!("ARRAYPOLAR {count} items at {step_deg:.2}° step"),
        PlannedOpParams::LinearArray {
            count, step_vec, ..
        } => {
            let d = (step_vec.x * step_vec.x + step_vec.y * step_vec.y).sqrt();
            format!("ARRAYRECT {count} items at spacing {d:.2}")
        }
        PlannedOpParams::InsertBlock {
            block_name,
            position,
            ..
        } => {
            format!(
                "INSERT block '{block_name}' at ({:.2}, {:.2})",
                position.x, position.y
            )
        }
        PlannedOpParams::Hatch { pattern_name, .. } => format!(
            "HATCH boundary ({})",
            pattern_name.as_deref().unwrap_or("pattern")
        ),
        PlannedOpParams::Dimension { measurement, .. } => match measurement {
            Some(m) => format!("Place DIMENSION (measured {m:.2})"),
            None => "Place DIMENSION".to_owned(),
        },
        PlannedOpParams::Text { value, .. } => format!("Place annotation text '{value}'"),
    }
}
