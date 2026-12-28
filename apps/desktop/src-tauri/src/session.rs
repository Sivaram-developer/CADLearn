//! Pure, headless desktop session service calling the `crates/cadl-*` engine directly in-process.
//!
//! Kept independent of the Tauri window runtime so all session loading, DXF feature/defect
//! analysis, synthetic planning, knowledge compilation, live trace replay, bridge qualification,
//! and Markdown/HTML/SVG export logic can be verified by standard `cargo test`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use cadl_analysis::{
    CivKitDxfAnalyzer, DefectDetector, DrawingDefectsDto, DxfAnalyzer, FeatureGraphDto,
    FeatureGraphExtractor, GeometrySceneDto, SceneDiffDto, diff_dxf_scenes,
};
use cadl_bridge::{
    AccoreSupervisor, HeadlessOperation, LiveSessionReader, ProcessAccoreExecutor, ReceiptStatus,
    RunJobRequest, RuntimeQualificationDto,
};
use cadl_docgen::{
    HtmlOptions, LESSON_SCHEMA_ID, LessonBuildOptions, LessonDto, LessonTemplateDto,
    MarkdownOptions, StepAttachmentDto, SvgOptions, TEMPLATE_SCHEMA_ID, build_lesson,
    is_safe_image_data_url, render_html, render_markdown, render_scene_svg,
};
use cadl_ingest::{IngestOptions, ingest_dxf_file, ingest_log_file, write_atomic};
use cadl_knowledge::{
    KnowledgeBaseDto, apply_feedback_to_kb, canonical_json_pretty, compile_knowledge_base,
    load_exercises_from_dir, read_feedback_ledger, read_knowledge_base,
};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_ingested_log};
use cadl_planner::{
    ConstructionPlanSetDto, PlanOptions, StudentEvaluationDto, default_guide_title_and_subtitle,
    evaluate_student_workflow, plan_construction, summarize_process_commands,
};
use cadl_reconstruct::{ReconstructOptions, reconstruct_process};
use cadl_trace::{
    EntityDeltaDto, TraceEventEnvelopeDto, TraceEventPayloadDto, TraceSessionManifestDto,
    TraceTimeline, read_trace_jsonl,
};
use serde::{Deserialize, Serialize};

/// Request payload to ingest, parse, correlate, and build an editable desktop lesson.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadSessionRequest {
    /// Absolute or relative path to the AutoCAD `.LOG` file.
    pub log_path: String,
    /// Optional path to a paired ASCII `.DXF` file.
    pub dxf_path: Option<String>,
    /// Whether to apply default navigation/housekeeping command filters (`ZOOM`, `PAN`, etc.).
    #[serde(default = "default_true")]
    pub use_default_filter: bool,
    /// Extra canonical uppercase command names to mark as filtered.
    #[serde(default)]
    pub exclude_commands: Vec<String>,
    /// Canonical uppercase command names explicitly kept unfiltered even if in defaults.
    #[serde(default)]
    pub include_commands: Vec<String>,
    /// Allow opt-in Windows-1252 decoding for legacy `.LOG` files.
    #[serde(default)]
    pub allow_win1252: bool,
}

/// Request payload to analyze a DXF drawing and synthesize verified construction plans.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanSessionRequest {
    /// Path to an ASCII `.DXF` drawing.
    pub dxf_path: String,
    /// Optional path to a compiled `cadl.knowledge.kb` JSON file.
    #[serde(default)]
    pub kb_path: Option<String>,
    /// Optional candidate plan ID to project into the active teaching lesson.
    #[serde(default)]
    pub selected_plan_id: Option<String>,
    /// Optional custom lesson title override.
    #[serde(default)]
    pub title: Option<String>,
}

fn default_true() -> bool {
    true
}

/// One lossless raw transcript line for the desktop Raw Log Provenance Inspector.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawLineView {
    /// 1-based start line number in the source `.LOG` file.
    pub line_start: usize,
    /// 1-based inclusive end line number in the source `.LOG` file.
    pub line_end: usize,
    /// Deterministic classification label (e.g. `"command"`, `"prompt"`, `"cancel"`).
    pub kind: String,
    /// Lossless original text (without line ending).
    pub raw_text: String,
}

/// Complete desktop session payload returned to the UI for Log Lesson mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopSessionPayload {
    /// Resolved path of the loaded `.LOG` file.
    pub log_path: String,
    /// Resolved path of the optional paired `.DXF` file.
    pub dxf_path: Option<String>,
    /// Editable Lesson IR (`cadl.docgen.lesson` `1.2.0`).
    pub lesson: LessonDto,
    /// Optional verified DXF geometry scene (`cadl.analysis.geometry_scene` `1.1.0`).
    pub scene: Option<GeometrySceneDto>,
    /// Optional standalone 2D SVG rendering of `scene`.
    pub scene_svg: Option<String>,
    /// Optional deterministic feature graph derived from `scene`.
    #[serde(default)]
    pub feature_graph: Option<FeatureGraphDto>,
    /// Optional deterministic drawing defects report derived from `scene`.
    #[serde(default)]
    pub defects: Option<DrawingDefectsDto>,
    /// Maps `step_id` -> correlated DXF entity handles for interactive SVG highlighting.
    pub step_handles: BTreeMap<String, Vec<String>>,
    /// Maps `step_id` -> preserved ambiguous candidate handles (never forced as matches).
    #[serde(default)]
    pub candidate_handles: BTreeMap<String, Vec<String>>,
    /// Lossless raw `.LOG` transcript lines for provenance inspection.
    pub raw_lines: Vec<RawLineView>,
    /// Sorted unique canonical command names observed in this session.
    pub observed_commands: Vec<String>,
    /// Default navigation/housekeeping commands filtered when `use_default_filter` is true.
    pub default_filtered_commands: Vec<String>,
}

/// Complete desktop payload for Plan & Teach mode (`cadl-planner` + `cadl-analysis` + `cadl-docgen`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopPlanPayload {
    /// Source ASCII `.DXF` path.
    pub dxf_path: String,
    /// Optional `cadl.knowledge.kb` path applied during planning.
    pub kb_path: Option<String>,
    /// Parsed target geometry scene (`cadl.analysis.geometry_scene` `1.1.0`).
    pub scene: GeometrySceneDto,
    /// Standalone 2D SVG rendering of `scene`.
    pub scene_svg: Option<String>,
    /// Deterministic feature graph derived from `scene`.
    pub feature_graph: FeatureGraphDto,
    /// Deterministic drawing defects detected on `scene`.
    pub defects: DrawingDefectsDto,
    /// Ranked candidate plans and replay validation results.
    pub plan_set: ConstructionPlanSetDto,
    /// Currently projected Lesson IR built from the active candidate plan.
    pub lesson: LessonDto,
    /// Number of exercises compiled into the supplied knowledge base (`0` when none supplied).
    pub kb_exercise_count: usize,
    /// Number of motifs inside the supplied knowledge base (`0` when none supplied).
    pub kb_motif_count: usize,
}

/// Compact row summarizing one append-only `events.jsonl` live trace record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceEventRowView {
    /// Contiguous 0-based event sequence number.
    pub seq: u64,
    /// Optional enclosing command correlation ID.
    pub command_id: Option<u64>,
    /// Active command nesting depth.
    pub nest_depth: u32,
    /// Short payload event kind label.
    pub kind: String,
    /// Concise deterministic summary of the event.
    pub summary: String,
    /// Optional entity handle affected by this event.
    pub handle: Option<String>,
}

/// Complete desktop payload for Live Trace mode (`cadl-trace` + `cadl-bridge`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopTracePayload {
    /// Source `events.jsonl` path.
    pub trace_path: String,
    /// Sibling `session.manifest.json` metadata when present and readable.
    pub manifest: Option<TraceSessionManifestDto>,
    /// Highest `seq` present in the full trace file.
    pub max_seq: Option<u64>,
    /// Active replay cutoff `seq` (or `None` when replayed to end).
    pub at_seq: Option<u64>,
    /// Total event records in the full trace file.
    pub total_events: usize,
    /// Replayed timeline state (full or truncated at `at_seq`).
    pub timeline: TraceTimeline,
    /// Projected backend-agnostic `GeometrySceneDto` (`1.1.0`) at current replay position.
    pub scene: GeometrySceneDto,
    /// Standalone 2D SVG rendering of `scene`.
    pub scene_svg: Option<String>,
    /// Deterministic feature graph over the replayed drawing state.
    pub feature_graph: FeatureGraphDto,
    /// Deterministic defect report over the replayed drawing state.
    pub defects: DrawingDefectsDto,
    /// Event rows for inspecting the live recording stream.
    pub events: Vec<TraceEventRowView>,
    /// Optional manifest verification notes (e.g. paired DXF digest mismatch warnings).
    pub manifest_notes: Vec<String>,
}

/// Request payload for rendering instructor-edited lessons to Markdown and standalone HTML.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderExportsRequest {
    /// Current instructor-edited [`LessonDto`].
    pub lesson: LessonDto,
    /// Optional [`GeometrySceneDto`] to embed as 2D SVG in standalone HTML.
    pub scene: Option<GeometrySceneDto>,
    /// Show epistemic badges in rendered outputs.
    #[serde(default = "default_true")]
    pub show_epistemic_badges: bool,
    /// Include the appendix of undone, cancelled, or filtered commands.
    #[serde(default = "default_true")]
    pub include_non_active_appendix: bool,
    /// Embed the 2D SVG geometry preview in standalone HTML output.
    #[serde(default = "default_true")]
    pub embed_svg: bool,
}

/// Rendered deterministic exports produced in-process by `cadl-docgen`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedExports {
    /// Deterministic Markdown teaching guide.
    pub markdown: String,
    /// Self-contained, print-ready HTML5 teaching guide (with embedded SVG when available).
    pub html: String,
}

/// Loads, parses, optionally correlates, and builds a [`DesktopSessionPayload`] in-process.
pub fn load_session(req: &LoadSessionRequest) -> Result<DesktopSessionPayload, String> {
    let log_path = PathBuf::from(&req.log_path);
    let ingest_opts = IngestOptions {
        allow_windows_1252_log: req.allow_win1252,
        ..IngestOptions::default()
    };
    let ingested_log = ingest_log_file(&log_path, &ingest_opts).map_err(|e| e.to_string())?;

    let default_filter = FilterConfig::default_navigation_and_system();
    let default_filtered_commands: Vec<String> =
        default_filter.exclude_commands.iter().cloned().collect();

    let mut filter = if req.use_default_filter {
        default_filter
    } else {
        FilterConfig::none()
    };
    for cmd in &req.exclude_commands {
        let norm = cmd.trim().to_ascii_uppercase();
        if !norm.is_empty() {
            filter.exclude_commands.insert(norm);
        }
    }
    for cmd in &req.include_commands {
        let norm = cmd.trim().to_ascii_uppercase();
        if !norm.is_empty() {
            filter.include_commands.insert(norm);
        }
    }

    let transcript = parse_ingested_log(
        &ingested_log,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter,
        },
    );

    let (scene, dxf_resolved) = if let Some(dxf_str) = req
        .dxf_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let dxf_path = PathBuf::from(dxf_str);
        let ingested_dxf = ingest_dxf_file(&dxf_path, &ingest_opts).map_err(|e| e.to_string())?;
        let analyzed = CivKitDxfAnalyzer::default()
            .analyze(&ingested_dxf)
            .map_err(|e| e.to_string())?;
        (Some(analyzed), Some(dxf_str.to_owned()))
    } else {
        (None, None)
    };

    let (feature_graph, defects) = match scene.as_ref() {
        Some(sc) => (
            Some(FeatureGraphExtractor::default().extract(sc)),
            Some(DefectDetector::default().detect(sc)),
        ),
        None => (None, None),
    };

    let process = reconstruct_process(
        transcript.as_dto(),
        scene.as_ref(),
        &ReconstructOptions::default(),
    );
    let lesson = build_lesson(&process, &LessonBuildOptions::default());

    let scene_svg = scene
        .as_ref()
        .and_then(|s| render_scene_svg(s, &SvgOptions::default()));

    let mut step_handles: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut candidate_handles: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for step in &process.steps {
        let handles: Vec<String> = step
            .geometry_matches
            .iter()
            .filter_map(|m| m.entity_handle.clone())
            .collect();
        if !handles.is_empty() {
            step_handles.insert(step.step_id.clone(), handles);
        }
        let cands: Vec<String> = step
            .candidate_matches
            .iter()
            .filter_map(|c| c.entity_handle.clone())
            .collect();
        if !cands.is_empty() {
            candidate_handles.insert(step.step_id.clone(), cands);
        }
    }

    let raw_lines: Vec<RawLineView> = transcript
        .as_dto()
        .records
        .iter()
        .map(|rec| RawLineView {
            line_start: rec.line_start,
            line_end: rec.line_end,
            kind: format!("{:?}", rec.kind).to_ascii_lowercase(),
            raw_text: rec.raw_text.clone(),
        })
        .collect();

    let mut cmd_set = BTreeSet::new();
    for block in &transcript.as_dto().command_blocks {
        if let Some(cmd) = block
            .normalized_command
            .as_deref()
            .or(block.raw_command.as_deref())
        {
            cmd_set.insert(cmd.to_ascii_uppercase());
        }
    }

    Ok(DesktopSessionPayload {
        log_path: req.log_path.clone(),
        dxf_path: dxf_resolved,
        lesson,
        scene,
        scene_svg,
        feature_graph,
        defects,
        step_handles,
        candidate_handles,
        raw_lines,
        observed_commands: cmd_set.into_iter().collect(),
        default_filtered_commands,
    })
}

/// Builds a [`LessonDto`] directly from a [`ConstructionPlanSetDto`] for the chosen candidate plan.
#[must_use]
pub fn build_lesson_from_plan(
    plan_set: &ConstructionPlanSetDto,
    scene: &GeometrySceneDto,
    plan_id: Option<&str>,
    title: Option<String>,
) -> LessonDto {
    let process = plan_set.to_reconstructed_process(plan_id);
    let (resolved_title, resolved_subtitle) = default_guide_title_and_subtitle(scene, title);
    build_lesson(
        &process,
        &LessonBuildOptions {
            title: Some(resolved_title),
            subtitle: Some(resolved_subtitle),
        },
    )
}

/// Analyzes an ASCII `.DXF` file, synthesizes ranked plans against an optional KB, and projects a lesson.
pub fn build_plan_session(req: &PlanSessionRequest) -> Result<DesktopPlanPayload, String> {
    let dxf_path = PathBuf::from(&req.dxf_path);
    let ingested_dxf =
        ingest_dxf_file(&dxf_path, &IngestOptions::default()).map_err(|e| e.to_string())?;
    let scene = CivKitDxfAnalyzer::default()
        .analyze(&ingested_dxf)
        .map_err(|e| e.to_string())?;
    let feature_graph = FeatureGraphExtractor::default().extract(&scene);
    let defects = DefectDetector::default().detect(&scene);

    let (kb, kb_resolved) = match req
        .kb_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(p) => (
            read_knowledge_base(Path::new(p)).map_err(|e| e.to_string())?,
            Some(p.to_owned()),
        ),
        None => (KnowledgeBaseDto::empty(), None),
    };

    let plan_set = plan_construction(&scene, &kb, &PlanOptions::default());
    let lesson = build_lesson_from_plan(
        &plan_set,
        &scene,
        req.selected_plan_id.as_deref(),
        req.title.clone(),
    );
    let scene_svg = render_scene_svg(&scene, &SvgOptions::default());

    Ok(DesktopPlanPayload {
        dxf_path: req.dxf_path.clone(),
        kb_path: kb_resolved,
        scene,
        scene_svg,
        feature_graph,
        defects,
        plan_set,
        lesson,
        kb_exercise_count: kb.source_exercise_ids.len(),
        kb_motif_count: kb.motifs.len(),
    })
}

/// Loads a compiled `cadl.knowledge.kb` JSON file.
pub fn load_kb_file(path: &Path) -> Result<KnowledgeBaseDto, String> {
    read_knowledge_base(path).map_err(|e| e.to_string())
}

/// Compiles a deterministic [`KnowledgeBaseDto`] from a staged exercises directory.
pub fn build_kb_dir(
    exercises_dir: &Path,
    feedback_path: Option<&Path>,
) -> Result<KnowledgeBaseDto, String> {
    let exercises = load_exercises_from_dir(exercises_dir).map_err(|e| e.to_string())?;
    let feedback = match feedback_path {
        Some(p) => Some(read_feedback_ledger(p).map_err(|e| e.to_string())?),
        None => None,
    };
    compile_knowledge_base(&exercises, feedback.as_ref()).map_err(|e| e.to_string())
}

/// Applies a validated feedback ledger JSON onto an existing KB JSON file.
pub fn apply_kb_feedback_files(
    kb_path: &Path,
    ledger_path: &Path,
) -> Result<KnowledgeBaseDto, String> {
    let mut kb = read_knowledge_base(kb_path).map_err(|e| e.to_string())?;
    let ledger = read_feedback_ledger(ledger_path).map_err(|e| e.to_string())?;
    apply_feedback_to_kb(&mut kb, &ledger).map_err(|e| e.to_string())?;
    Ok(kb)
}

/// Serializes a [`KnowledgeBaseDto`] into canonical LF-terminated JSON.
pub fn serialize_kb_canonical(kb: &KnowledgeBaseDto) -> Result<String, String> {
    canonical_json_pretty(kb).map_err(|e| e.to_string())
}

/// Loads and replays an append-only `events.jsonl` live observation trace (read-only).
pub fn load_trace_session(
    trace_path: &Path,
    at_seq: Option<u64>,
    include_events: bool,
) -> Result<DesktopTracePayload, String> {
    let events = read_trace_jsonl(trace_path).map_err(|e| e.to_string())?;
    let mut manifest = None;
    let mut manifest_notes = Vec::new();
    if let Some(parent) = trace_path.parent()
        && let Ok(loaded) = LiveSessionReader.load_session(parent)
    {
        manifest = Some(loaded.manifest.clone());
        if let Ok(full_tl) = loaded.replay_timeline() {
            manifest_notes.extend(full_tl.warnings);
        }
    }

    let max_seq = events.last().map(|ev| ev.seq);
    let timeline = match at_seq {
        Some(seq) => TraceTimeline::replay_until_seq(&events, seq),
        None => TraceTimeline::replay(&events),
    }
    .map_err(|e| e.to_string())?;
    if manifest.is_none() {
        manifest = timeline.manifest.clone();
    }

    let scene = timeline.to_geometry_scene();
    let scene_svg = render_scene_svg(&scene, &SvgOptions::default());
    let feature_graph = FeatureGraphExtractor::default().extract(&scene);
    let defects = DefectDetector::default().detect(&scene);
    let event_rows = if include_events {
        events.iter().map(summarize_trace_event).collect()
    } else {
        Vec::new()
    };

    Ok(DesktopTracePayload {
        trace_path: trace_path.to_string_lossy().into_owned(),
        manifest,
        max_seq,
        at_seq,
        total_events: events.len(),
        timeline,
        scene,
        scene_svg,
        feature_graph,
        defects,
        events: event_rows,
        manifest_notes,
    })
}

fn summarize_trace_event(ev: &TraceEventEnvelopeDto) -> TraceEventRowView {
    let (kind, summary, handle) = match &ev.payload {
        TraceEventPayloadDto::SessionStart { manifest, .. } => (
            "session_start".to_owned(),
            format!(
                "Session started ({}, {})",
                manifest.autocad_release,
                format!("{:?}", manifest.host_clr).to_ascii_lowercase()
            ),
            None,
        ),
        TraceEventPayloadDto::StageMarker { label } => {
            ("stage_marker".to_owned(), format!("Stage: {label}"), None)
        }
        TraceEventPayloadDto::RecordingStateChanged { status } => (
            "recording_state".to_owned(),
            format!("Status -> {status:?}").to_ascii_lowercase(),
            None,
        ),
        TraceEventPayloadDto::CommandLifecycle {
            phase,
            global_name,
            status_note,
            ..
        } => {
            let note = status_note
                .as_deref()
                .map(|s| format!(" ({s})"))
                .unwrap_or_default();
            (
                "command".to_owned(),
                format!("{phase:?} {global_name}{note}"),
                None,
            )
        }
        TraceEventPayloadDto::PromptInteraction { prompt, .. } => {
            ("prompt".to_owned(), prompt.trim().to_owned(), None)
        }
        TraceEventPayloadDto::EntityDelta { delta } => match delta {
            EntityDeltaDto::Appended { handle, after } => (
                "delta_add".to_owned(),
                format!("Appended {} on layer {}", after.entity_type, after.layer),
                Some(handle.clone()),
            ),
            EntityDeltaDto::Modified { handle, after, .. } => (
                "delta_mod".to_owned(),
                format!("Modified {} on layer {}", after.entity_type, after.layer),
                Some(handle.clone()),
            ),
            EntityDeltaDto::Erased { handle, before } => (
                "delta_del".to_owned(),
                format!("Erased {} on layer {}", before.entity_type, before.layer),
                Some(handle.clone()),
            ),
            EntityDeltaDto::UnErased { handle, after } => (
                "delta_undo".to_owned(),
                format!("Restored {} on layer {}", after.entity_type, after.layer),
                Some(handle.clone()),
            ),
        },
        TraceEventPayloadDto::SysVarDelta { name, .. } => {
            ("sysvar".to_owned(), format!("Changed {name}"), None)
        }
        TraceEventPayloadDto::UcsChanged { after, .. } => (
            "ucs".to_owned(),
            format!(
                "UCS origin ({:.2}, {:.2}, {:.2})",
                after.origin[0], after.origin[1], after.origin[2]
            ),
            None,
        ),
        TraceEventPayloadDto::SceneKeyframe {
            command_count,
            entity_count,
            state_sha256,
            ..
        } => {
            let short: String = state_sha256.chars().take(12).collect();
            (
                "keyframe".to_owned(),
                format!("Keyframe cmd={command_count}, entities={entity_count}, sha={short}"),
                None,
            )
        }
        TraceEventPayloadDto::SessionEnd {
            final_command_count,
            status,
        } => (
            "session_end".to_owned(),
            format!("Ended ({status:?}, {final_command_count} commands)"),
            None,
        ),
    };

    TraceEventRowView {
        seq: ev.seq,
        command_id: ev.command_id,
        nest_depth: ev.nest_depth,
        kind,
        summary,
        handle,
    }
}

/// Runs read-only CLR and SHA-256 host qualification without launching AutoCAD.
pub fn qualify_bridge_runtime(
    accore_path: &Path,
    dll_path: &Path,
) -> Result<RuntimeQualificationDto, String> {
    AccoreSupervisor::qualify_runtime(accore_path, dll_path).map_err(|e| e.to_string())
}

/// Extracts a canonical `GeometrySceneDto` from a `.dwg` or `.dxf` via a disposable headless
/// `accoreconsole.exe` working copy without mutating the source drawing.
pub fn extract_scene_headless(
    accore_path: &Path,
    dll_path: &Path,
    input_path: &Path,
) -> Result<GeometrySceneDto, String> {
    let qual =
        AccoreSupervisor::qualify_runtime(accore_path, dll_path).map_err(|e| e.to_string())?;
    if !qual.qualified {
        return Err(qual
            .reason
            .unwrap_or_else(|| "runtime qualification failed".to_owned()));
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let work_dir = std::env::temp_dir().join(format!("cadl_desktop_extract_{nonce}"));
    fs::create_dir_all(&work_dir).map_err(|e| format!("failed to create temp work dir: {e}"))?;
    let result = (|| -> Result<GeometrySceneDto, String> {
        let supervisor = AccoreSupervisor::from_qualification(work_dir.clone(), qual)
            .map_err(|e| e.to_string())?;
        let req = RunJobRequest {
            job_id: "desktop_extract".to_owned(),
            source_drawing: input_path.to_path_buf(),
            operation: HeadlessOperation::ExtractScene,
            output_file_name: "output_scene.json".to_owned(),
            timeout_secs: 60,
            steps: Vec::new(),
        };
        let (job_dir, receipt) = supervisor
            .run_job(
                &req,
                &ProcessAccoreExecutor {
                    accore_executable: accore_path.to_path_buf(),
                },
            )
            .map_err(|e| e.to_string())?;
        if receipt.status != ReceiptStatus::Done {
            let detail = receipt
                .error
                .as_ref()
                .map(|e| format!("{}: {}", e.code, e.message))
                .unwrap_or_else(|| format!("{:?}", receipt.status));
            return Err(format!("headless extract_scene failed: {detail}"));
        }
        let out_name = receipt
            .output_file_name
            .as_deref()
            .unwrap_or("output_scene.json");
        let text = fs::read_to_string(job_dir.path().join(out_name))
            .map_err(|e| format!("failed to read extracted scene '{out_name}': {e}"))?;
        GeometrySceneDto::from_json_str(&text).map_err(|e| e.to_string())
    })();
    match result {
        Ok(scene) => {
            let _ = fs::remove_dir_all(&work_dir);
            Ok(scene)
        }
        Err(err) => Err(format!(
            "{err} (diagnostics retained at '{}')",
            work_dir.display()
        )),
    }
}

/// Evaluates a student `.log` session against the paired `.dxf` target drawing's synthesized plan.
pub fn evaluate_student_session(
    target_dxf: &Path,
    log_path: &Path,
    kb_path: Option<&Path>,
    allow_win1252: bool,
) -> Result<StudentEvaluationDto, String> {
    let opts = IngestOptions {
        allow_windows_1252_log: allow_win1252,
        ..IngestOptions::default()
    };
    let dxf_ing = ingest_dxf_file(target_dxf, &opts).map_err(|e| e.to_string())?;
    let target_scene = CivKitDxfAnalyzer::default()
        .analyze(&dxf_ing)
        .map_err(|e| e.to_string())?;
    let log_ing = ingest_log_file(log_path, &opts).map_err(|e| e.to_string())?;
    let transcript = parse_ingested_log(
        &log_ing,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter: FilterConfig::default_navigation_and_system(),
        },
    );
    let process = reconstruct_process(
        transcript.as_dto(),
        Some(&target_scene),
        &ReconstructOptions::default(),
    );
    let observed = summarize_process_commands(&process);
    let kb = match kb_path {
        Some(p) => read_knowledge_base(p).map_err(|e| e.to_string())?,
        None => KnowledgeBaseDto::empty(),
    };
    let plan_set = plan_construction(&target_scene, &kb, &PlanOptions::default());
    Ok(evaluate_student_workflow(
        &target_scene,
        &plan_set,
        &observed,
        None,
    ))
}

/// Renders Markdown and standalone HTML from an instructor-edited [`LessonDto`].
#[must_use]
pub fn render_exports(req: &RenderExportsRequest) -> RenderedExports {
    let md_opts = MarkdownOptions {
        show_epistemic_badges: req.show_epistemic_badges,
        include_non_active_appendix: req.include_non_active_appendix,
    };
    let html_opts = HtmlOptions {
        show_epistemic_badges: req.show_epistemic_badges,
        include_non_active_appendix: req.include_non_active_appendix,
        embed_svg: req.embed_svg,
        svg: SvgOptions::default(),
    };
    RenderedExports {
        markdown: render_markdown(&req.lesson, &md_opts),
        html: render_html(&req.lesson, req.scene.as_ref(), &html_opts),
    }
}

/// Locates the bundled real AutoCAD 2027 `s01` fixture pair when running inside a CADLearn checkout.
pub fn locate_sample_s01() -> Result<(PathBuf, PathBuf), String> {
    let candidates = [
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/fixtures/sessions/s01_autocad2027_2d_plate"),
        PathBuf::from("tests/fixtures/sessions/s01_autocad2027_2d_plate"),
    ];
    for dir in candidates {
        let log = dir.join("session.log");
        let dxf = dir.join("drawing.dxf");
        if log.is_file() && dxf.is_file() {
            return Ok((log, dxf));
        }
    }
    Err("Sample AutoCAD 2027 fixture (s01_autocad2027_2d_plate) was not found. Use Open .LOG to select a local session.".to_owned())
}

/// Locates the bundled `f3_units_mismatch.dxf` fixture for quick defect-detector inspection.
pub fn locate_sample_f3() -> Result<PathBuf, String> {
    let candidates = [
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/fixtures/dxf/f3_units_mismatch.dxf"),
        PathBuf::from("tests/fixtures/dxf/f3_units_mismatch.dxf"),
    ];
    for path in candidates {
        if path.is_file() {
            return Ok(path);
        }
    }
    Err("Sample fixture f3_units_mismatch.dxf was not found.".to_owned())
}

/// Validates that an export path uses a supported teaching-document extension.
pub fn validate_export_extension(path: &Path, expected_ext: &str) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase);
    if ext.as_deref() == Some(expected_ext) {
        Ok(())
    } else {
        Err(format!(
            "Export path must end with '.{expected_ext}': {}",
            path.display()
        ))
    }
}

/// Maximum raw image size permitted for embedded step screenshot attachments (5 MiB).
pub const MAX_ATTACHMENT_BYTES: u64 = 5 * 1024 * 1024;
/// Maximum Lesson IR JSON file size permitted on open (25 MiB).
pub const MAX_LESSON_JSON_BYTES: u64 = 25 * 1024 * 1024;

/// Local user preferences persisted under the OS app config directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesktopPrefs {
    /// Most recently opened `.LOG` file path.
    #[serde(default)]
    pub last_log_path: Option<String>,
    /// Most recently attached `.DXF` file path.
    #[serde(default)]
    pub last_dxf_path: Option<String>,
    /// Most recently saved/opened `.lesson.json` file path.
    #[serde(default)]
    pub last_lesson_path: Option<String>,
    /// Most recently opened `kb.json` path.
    #[serde(default)]
    pub last_kb_path: Option<String>,
    /// Most recently opened live trace `events.jsonl` path.
    #[serde(default)]
    pub last_trace_path: Option<String>,
    /// Active workbench mode (`"plan"`, `"log"`, `"kb"`, `"trace"`, `"bridge"`).
    #[serde(default = "default_mode")]
    pub active_mode: String,
    /// Left sidebar width in pixels (clamped `220..=420`).
    #[serde(default = "default_left_w")]
    pub pane_left_w: u32,
    /// Right inspector width in pixels (clamped `300..=640`).
    #[serde(default = "default_right_w")]
    pub pane_right_w: u32,
    /// Whether default navigation/system command filtering is enabled.
    #[serde(default = "default_true")]
    pub use_default_filter: bool,
    /// Whether epistemic badges are included in exports.
    #[serde(default = "default_true")]
    pub show_epistemic_badges: bool,
    /// Whether non-active commands appear in the export appendix.
    #[serde(default = "default_true")]
    pub include_non_active_appendix: bool,
    /// Whether the left session sidebar is collapsed.
    #[serde(default)]
    pub pane_left_collapsed: bool,
    /// Whether the right inspector sidebar is collapsed.
    #[serde(default)]
    pub pane_right_collapsed: bool,
}

fn default_mode() -> String {
    "plan".to_owned()
}

fn default_left_w() -> u32 {
    256
}

fn default_right_w() -> u32 {
    448
}

impl Default for DesktopPrefs {
    fn default() -> Self {
        Self {
            last_log_path: None,
            last_dxf_path: None,
            last_lesson_path: None,
            last_kb_path: None,
            last_trace_path: None,
            active_mode: default_mode(),
            pane_left_w: default_left_w(),
            pane_right_w: default_right_w(),
            use_default_filter: true,
            show_epistemic_badges: true,
            include_non_active_appendix: true,
            pane_left_collapsed: false,
            pane_right_collapsed: false,
        }
    }
}

/// Loads persisted [`DesktopPrefs`], returning defaults when missing or corrupt.
#[must_use]
pub fn load_prefs_file(path: &Path) -> DesktopPrefs {
    let Ok(text) = fs::read_to_string(path) else {
        return DesktopPrefs::default();
    };
    let mut prefs: DesktopPrefs = serde_json::from_str(&text).unwrap_or_default();
    prefs.pane_left_w = prefs.pane_left_w.clamp(220, 420);
    prefs.pane_right_w = prefs.pane_right_w.clamp(300, 640);
    prefs
}

/// Saves [`DesktopPrefs`] atomically into `path`, creating parent directories if needed.
pub fn save_prefs_file(path: &Path, prefs: &DesktopPrefs) -> Result<(), String> {
    let mut clean = prefs.clone();
    clean.pane_left_w = clean.pane_left_w.clamp(220, 420);
    clean.pane_right_w = clean.pane_right_w.clamp(300, 640);
    let json = serde_json::to_string_pretty(&clean)
        .map_err(|e| format!("failed to serialize prefs: {e}"))?;
    write_atomic(path, json.as_bytes())
        .map_err(|e| format!("failed to write '{}': {e}", path.display()))
}

/// Opens and validates a saved editable Lesson IR JSON file (`cadl.docgen.lesson`).
pub fn open_lesson_json(path: &Path) -> Result<LessonDto, String> {
    let meta = fs::metadata(path).map_err(|e| format!("cannot stat '{}': {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("not a regular file: {}", path.display()));
    }
    let mut buf = Vec::new();
    File::open(path)
        .map_err(|e| format!("cannot open '{}': {e}", path.display()))?
        .take(MAX_LESSON_JSON_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    if buf.len() as u64 > MAX_LESSON_JSON_BYTES {
        return Err("Lesson JSON exceeds 25 MiB limit.".to_owned());
    }
    let lesson: LessonDto =
        serde_json::from_slice(&buf).map_err(|e| format!("invalid Lesson JSON: {e}"))?;
    if lesson.schema != LESSON_SCHEMA_ID {
        return Err(format!(
            "Unsupported JSON schema '{}'; expected '{LESSON_SCHEMA_ID}'.",
            lesson.schema
        ));
    }
    for step in &lesson.steps {
        for att in &step.attachments {
            if !is_safe_image_data_url(&att.data_url) {
                return Err(format!(
                    "Rejected unsafe image attachment '{}' on step '{}'; only PNG/JPEG base64 data URLs are allowed.",
                    att.file_name, step.step_id
                ));
            }
        }
    }
    Ok(lesson)
}

/// Opens and validates a reusable lesson template JSON (`cadl.docgen.template`).
pub fn open_template_json(path: &Path) -> Result<LessonTemplateDto, String> {
    let meta = fs::metadata(path).map_err(|e| format!("cannot stat '{}': {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("not a regular file: {}", path.display()));
    }
    let mut buf = Vec::new();
    File::open(path)
        .map_err(|e| format!("cannot open '{}': {e}", path.display()))?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    if buf.len() > 1024 * 1024 {
        return Err("Template JSON exceeds 1 MiB limit.".to_owned());
    }
    let tpl: LessonTemplateDto =
        serde_json::from_slice(&buf).map_err(|e| format!("invalid template JSON: {e}"))?;
    if tpl.schema != TEMPLATE_SCHEMA_ID {
        return Err(format!(
            "Unsupported template schema '{}'; expected '{TEMPLATE_SCHEMA_ID}'.",
            tpl.schema
        ));
    }
    Ok(tpl)
}

/// Computes a deterministic handle-based diff between two user-supplied DXF checkpoint files.
pub fn diff_dxf_pair(before_path: &Path, after_path: &Path) -> Result<SceneDiffDto, String> {
    let opts = IngestOptions::default();
    let before_ingested = ingest_dxf_file(before_path, &opts).map_err(|e| e.to_string())?;
    let after_ingested = ingest_dxf_file(after_path, &opts).map_err(|e| e.to_string())?;
    let analyzer = CivKitDxfAnalyzer::default();
    let before_scene = analyzer
        .analyze(&before_ingested)
        .map_err(|e| e.to_string())?;
    let after_scene = analyzer
        .analyze(&after_ingested)
        .map_err(|e| e.to_string())?;
    Ok(diff_dxf_scenes(&before_scene, &after_scene))
}

/// Reads, validates (extension, size, magic bytes), and base64-encodes a PNG/JPEG screenshot.
pub fn encode_image_attachment(
    path: &Path,
    caption: Option<String>,
) -> Result<StepAttachmentDto, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| "Screenshot must have a .png, .jpg, or .jpeg extension.".to_owned())?;
    let expected_mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        other => {
            return Err(format!(
                "Unsupported screenshot extension '.{other}'; use .png, .jpg, or .jpeg."
            ));
        }
    };

    let meta = fs::metadata(path).map_err(|e| format!("cannot stat '{}': {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("not a regular file: {}", path.display()));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| format!("cannot open '{}': {e}", path.display()))?
        .take(MAX_ATTACHMENT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    if bytes.is_empty() {
        return Err("Screenshot file is empty.".to_owned());
    }
    if bytes.len() as u64 > MAX_ATTACHMENT_BYTES {
        return Err("Screenshot exceeds 5 MiB limit.".to_owned());
    }

    let is_png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    let is_jpg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let mime_ok =
        (expected_mime == "image/png" && is_png) || (expected_mime == "image/jpeg" && is_jpg);
    if !mime_ok {
        return Err(format!(
            "File contents do not match declared {expected_mime} signature."
        ));
    }

    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("screenshot")
        .to_owned();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let b64 = encode_base64(&bytes);
    Ok(StepAttachmentDto {
        attachment_id: format!("att-{stamp}"),
        file_name,
        mime_type: expected_mime.to_owned(),
        caption: caption.filter(|c| !c.trim().is_empty()),
        data_url: format!("data:{expected_mime};base64,{b64}"),
    })
}

/// Minimal zero-dependency RFC 4648 base64 encoder.
fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_real_autocad_2027_s01_sample_and_renders_exports() {
        let (log, dxf) = locate_sample_s01().expect("locate s01 fixture");
        let payload = load_session(&LoadSessionRequest {
            log_path: log.to_string_lossy().into_owned(),
            dxf_path: Some(dxf.to_string_lossy().into_owned()),
            use_default_filter: true,
            exclude_commands: Vec::new(),
            include_commands: Vec::new(),
            allow_win1252: false,
        })
        .expect("load s01 session");

        assert!(payload.lesson.autocad_verified);
        assert!(payload.scene.is_some());
        assert!(payload.feature_graph.is_some());
        assert!(payload.defects.is_some());
        let svg = payload.scene_svg.as_deref().expect("svg generated");
        assert!(svg.contains("<svg "));
        assert!(!payload.step_handles.is_empty());
        assert!(!payload.raw_lines.is_empty());
        assert!(payload.observed_commands.contains(&"PLINE".to_owned()));

        let mut edited = payload.lesson.clone();
        let target_step_id = edited
            .steps
            .iter()
            .find(|s| s.visible)
            .expect("at least one visible step")
            .step_id
            .clone();
        assert!(edited.set_step_note(
            &target_step_id,
            Some("Verify workspace limits before drafting.".to_owned())
        ));
        let exports = render_exports(&RenderExportsRequest {
            lesson: edited,
            scene: payload.scene,
            show_epistemic_badges: true,
            include_non_active_appendix: true,
            embed_svg: true,
        });
        assert!(
            exports
                .markdown
                .contains("Verify workspace limits before drafting.")
        );
        assert!(exports.html.contains("<!DOCTYPE html>"));
        assert!(exports.html.contains("<svg "));
    }

    #[test]
    fn builds_plan_session_and_detects_f3_defects() {
        let (_, s01_dxf) = locate_sample_s01().expect("locate s01 fixture");
        let plan_payload = build_plan_session(&PlanSessionRequest {
            dxf_path: s01_dxf.to_string_lossy().into_owned(),
            kb_path: None,
            selected_plan_id: None,
            title: None,
        })
        .expect("plan s01 dxf");
        assert!(!plan_payload.plan_set.plans.is_empty());
        assert!(!plan_payload.feature_graph.relations.is_empty());
        assert!(!plan_payload.plan_set.plans[0].is_historical);
        let exports = render_exports(&RenderExportsRequest {
            lesson: plan_payload.lesson,
            scene: Some(plan_payload.scene),
            show_epistemic_badges: true,
            include_non_active_appendix: true,
            embed_svg: true,
        });
        assert!(!exports.markdown.contains("log lines 0–0"));
        assert!(exports.markdown.contains("Synthetic plan"));
        assert!(exports.html.contains("Why this step:"));

        let f3 = locate_sample_f3().expect("locate f3");
        let f3_plan = build_plan_session(&PlanSessionRequest {
            dxf_path: f3.to_string_lossy().into_owned(),
            kb_path: None,
            selected_plan_id: None,
            title: None,
        })
        .expect("plan f3");
        assert!(
            f3_plan
                .defects
                .defect_counts
                .contains_key("DIMENSION_OVERRIDE_MISMATCH")
        );
    }

    #[test]
    fn trace_replay_kb_compile_and_bridge_qualify_work_offline() {
        let tmp = std::env::temp_dir().join(format!("cadl_desktop_eng_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let ex_dir = tmp.join("exercises").join("t1_01_demo");
        fs::create_dir_all(&ex_dir).expect("create ex dir");

        let ev0 = serde_json::json!({
            "schema": "cadl.trace.event",
            "schema_version": "1.0.0",
            "session_id": "desk_trace_01",
            "seq": 0,
            "command_id": 1,
            "nest_depth": 1,
            "payload": { "event_kind": "command_lifecycle", "phase": "will_start", "global_name": "LINE" }
        });
        let ev1 = serde_json::json!({
            "schema": "cadl.trace.event",
            "schema_version": "1.0.0",
            "session_id": "desk_trace_01",
            "seq": 1,
            "command_id": 1,
            "nest_depth": 0,
            "payload": { "event_kind": "command_lifecycle", "phase": "ended", "global_name": "LINE" }
        });
        let trace_path = ex_dir.join("events.jsonl");
        fs::write(
            &trace_path,
            format!(
                "{}\n{}\n",
                serde_json::to_string(&ev0).expect("ser 0"),
                serde_json::to_string(&ev1).expect("ser 1")
            ),
        )
        .expect("write trace");

        let traced = load_trace_session(&trace_path, None, true).expect("replay trace");
        assert_eq!(traced.total_events, 2);
        assert_eq!(traced.timeline.completed_command_count, 1);
        assert_eq!(traced.events.len(), 2);

        let traced_scrub = load_trace_session(&trace_path, Some(0), false).expect("scrub trace");
        assert_eq!(traced_scrub.total_events, 2);
        assert!(traced_scrub.events.is_empty());

        let kb = build_kb_dir(&tmp.join("exercises"), None).expect("build kb");
        assert_eq!(kb.source_exercise_ids, vec!["t1_01_demo".to_owned()]);
        let canon = serialize_kb_canonical(&kb).expect("canonical kb json");
        assert!(canon.contains("cadl.knowledge.kb"));

        let qual = qualify_bridge_runtime(
            Path::new("C:\\missing\\accoreconsole.exe"),
            Path::new("C:\\missing\\Cadl.Autocad.Core.dll"),
        )
        .expect("qualify returns report even when absent");
        assert!(!qual.qualified);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn non_destructive_command_filter_toggle_changes_step_lifecycle_without_dropping_lines() {
        let (log, _) = locate_sample_s01().expect("locate s01 fixture");
        let filtered = load_session(&LoadSessionRequest {
            log_path: log.to_string_lossy().into_owned(),
            dxf_path: None,
            use_default_filter: true,
            exclude_commands: Vec::new(),
            include_commands: Vec::new(),
            allow_win1252: false,
        })
        .expect("load filtered");
        let unfiltered = load_session(&LoadSessionRequest {
            log_path: log.to_string_lossy().into_owned(),
            dxf_path: None,
            use_default_filter: true,
            exclude_commands: Vec::new(),
            include_commands: vec!["ZOOM".to_owned()],
            allow_win1252: false,
        })
        .expect("load with ZOOM included");

        assert_eq!(filtered.raw_lines.len(), unfiltered.raw_lines.len());
        let zoom_filtered = filtered
            .lesson
            .steps
            .iter()
            .find(|s| s.command == "ZOOM")
            .expect("ZOOM step present");
        let zoom_included = unfiltered
            .lesson
            .steps
            .iter()
            .find(|s| s.command == "ZOOM")
            .expect("ZOOM step present");
        assert!(!zoom_filtered.visible);
        assert!(zoom_included.visible);
    }

    #[test]
    fn base64_screenshot_validation_lesson_open_and_prefs_round_trip() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");

        let tmp = std::env::temp_dir().join(format!("cadl_desktop_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).expect("create temp dir");

        let bad_png = tmp.join("bad.png");
        fs::write(&bad_png, b"not a png").expect("write bad png");
        assert!(encode_image_attachment(&bad_png, None).is_err());

        let good_png = tmp.join("good.png");
        fs::write(&good_png, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").expect("write good png");
        let att = encode_image_attachment(&good_png, Some("Viewport".to_owned()))
            .expect("valid png encodes");
        assert!(att.data_url.starts_with("data:image/png;base64,"));
        assert_eq!(att.caption.as_deref(), Some("Viewport"));

        let bad_svg = tmp.join("evil.svg");
        fs::write(&bad_svg, b"<svg/>").expect("write svg");
        assert!(encode_image_attachment(&bad_svg, None).is_err());

        let prefs_path = tmp.join("prefs.json");
        let prefs = DesktopPrefs {
            last_log_path: Some("C:\\demo.log".to_owned()),
            active_mode: "plan".to_owned(),
            pane_left_w: 999,
            pane_right_w: 50,
            ..DesktopPrefs::default()
        };
        save_prefs_file(&prefs_path, &prefs).expect("save prefs");
        let loaded = load_prefs_file(&prefs_path);
        assert_eq!(loaded.last_log_path.as_deref(), Some("C:\\demo.log"));
        assert_eq!(loaded.active_mode, "plan");
        assert_eq!(loaded.pane_left_w, 420);
        assert_eq!(loaded.pane_right_w, 300);

        let wrong_json = tmp.join("wrong.json");
        fs::write(&wrong_json, r#"{"schema":"other"}"#).expect("write wrong json");
        assert!(open_lesson_json(&wrong_json).is_err());

        let _ = fs::remove_dir_all(&tmp);
    }
}
