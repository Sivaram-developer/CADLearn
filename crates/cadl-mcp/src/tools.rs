//! Thin MCP tool catalog and typed handlers delegating directly to existing CADLearn libraries.
//!
//! Zero geometry analysis, motif mining, planning, reconstruction, or execution logic lives here.

use std::fs;
use std::path::{Path, PathBuf};

use cadl_analysis::{
    CivKitDxfAnalyzer, DefectDetector, DxfAnalyzer, FeatureGraphExtractor, GeometrySceneDto,
};
use cadl_bridge::{
    AccoreSupervisor, BridgeError, HeadlessOperation, JobDirectory, JobExecutor, JobReceiptDto,
    LiveSessionReader, PlanCommandStepDto, RunJobRequest, validate_safe_segment,
};
use cadl_docgen::{LessonBuildOptions, MarkdownOptions, build_lesson, render_markdown};
use cadl_ingest::{IngestOptions, ingest_dxf_file, ingest_log_file, read_to_string_limited};
use cadl_knowledge::{KnowledgeBaseDto, read_knowledge_base};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_ingested_log};
use cadl_planner::{
    ObservedWorkflowSummaryDto, PlanOptions, default_guide_title_and_subtitle,
    evaluate_student_workflow, plan_construction, summarize_process_commands,
};
use cadl_reconstruct::{ReconstructOptions, reconstruct_process};
use cadl_trace::{TraceTimeline, read_trace_jsonl};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::protocol::{ToolAnnotations, ToolCallResult, ToolDescriptor};
use crate::safety::{
    EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS, SUPPORTED_HEADLESS_COMMANDS, validate_execution_steps,
};
use crate::service::McpRuntimeConfig;

/// Structured error envelope emitted by tool handlers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolErrorPayload {
    /// Machine-readable error code.
    pub code: String,
    /// Human-readable error message.
    pub message: String,
}

/// Returns the complete deterministic MCP tool catalog across Inspection, Planning, Teaching,
/// and Execution groups.
#[must_use]
pub fn tool_catalog() -> Vec<ToolDescriptor> {
    vec![
        // ---------------- 1. Inspection (read-only) ----------------
        ro_tool(
            "cadl_inspect_drawing",
            "Read-only inspection of an ASCII .DXF or previously extracted GeometryScene JSON, optionally including feature graph and defects.",
            json!({
                "type": "object",
                "properties": {
                    "dxf_path": { "type": "string" },
                    "scene_path": { "type": "string" },
                    "include_feature_graph": { "type": "boolean" },
                    "include_defects": { "type": "boolean" },
                    "include_all": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        ro_tool(
            "cadl_inspect_knowledge",
            "Read-only inspection of a compiled cadl.knowledge.kb JSON file (motifs, multi-path variants, grammar rules, pitfalls, validity vs frequency).",
            json!({
                "type": "object",
                "required": ["kb_path"],
                "properties": {
                    "kb_path": { "type": "string" },
                    "motif_id": { "type": "string" },
                    "pitfall_id": { "type": "string" },
                    "include_dags": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        ro_tool(
            "cadl_inspect_trace",
            "Read-only replay and keyframe checksum verification of an append-only events.jsonl trace or live observation session directory.",
            json!({
                "type": "object",
                "properties": {
                    "trace_path": { "type": "string" },
                    "session_dir": { "type": "string" },
                    "at_seq": { "type": "integer", "minimum": 0 }
                },
                "additionalProperties": false
            }),
        ),
        ro_tool(
            "cadl_execution_capabilities",
            "Lists exact commands supported vs explicitly unsupported by headless PlanStepExecutor and optionally checks host CLR qualification.",
            json!({
                "type": "object",
                "properties": {
                    "accore_path": { "type": "string" },
                    "worker_dll_path": { "type": "string" }
                },
                "additionalProperties": false
            }),
        ),
        // ---------------- 2. Planning (read-only) ----------------
        ro_tool(
            "cadl_plan_construction",
            "Generates deterministic, AI-free candidate construction plans grounded in cadl.knowledge.kb (preserves alternatives, is_historical=false, and ambiguity notes).",
            json!({
                "type": "object",
                "properties": {
                    "dxf_path": { "type": "string" },
                    "scene_path": { "type": "string" },
                    "kb_path": { "type": "string" },
                    "max_plans": { "type": "integer", "minimum": 1, "maximum": 20 }
                },
                "additionalProperties": false
            }),
        ),
        ro_tool(
            "cadl_list_plan_alternatives",
            "Returns ranked alternative construction plans with separate sim2d equivalence, KB validity status, observed support, fallback count, and ambiguities.",
            json!({
                "type": "object",
                "properties": {
                    "dxf_path": { "type": "string" },
                    "scene_path": { "type": "string" },
                    "kb_path": { "type": "string" }
                },
                "additionalProperties": false
            }),
        ),
        ro_tool(
            "cadl_explain_plan_step",
            "Explains one plan operation including strict topological dependencies, dependents, rationale, epistemic status, motif provenance, and pitfall warnings.",
            json!({
                "type": "object",
                "properties": {
                    "dxf_path": { "type": "string" },
                    "scene_path": { "type": "string" },
                    "kb_path": { "type": "string" },
                    "plan_id": { "type": "string" },
                    "op_index": { "type": "integer", "minimum": 0 },
                    "op_id": { "type": "string" }
                },
                "additionalProperties": false
            }),
        ),
        // ---------------- 3. Teaching (read-only) ----------------
        ro_tool(
            "cadl_generate_walkthrough",
            "Generates deterministic Lesson IR and/or Markdown walkthrough from a DXF/scene and KB, explicitly distinguishing synthetic plans from historical recordings.",
            json!({
                "type": "object",
                "properties": {
                    "dxf_path": { "type": "string" },
                    "scene_path": { "type": "string" },
                    "kb_path": { "type": "string" },
                    "plan_id": { "type": "string" },
                    "title": { "type": "string" },
                    "include_markdown": { "type": "boolean" },
                    "include_lesson_ir": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        ro_tool(
            "cadl_reconstruct_log_lesson",
            "Preserves legacy LOGFILEON (+ optional DXF) deterministic reconstruction and Markdown lesson export, distinguishing observed log text from inferred steps.",
            json!({
                "type": "object",
                "required": ["log_path"],
                "properties": {
                    "log_path": { "type": "string" },
                    "dxf_path": { "type": "string" },
                    "scene_path": { "type": "string" },
                    "title": { "type": "string" },
                    "allow_win1252": { "type": "boolean" },
                    "no_filter": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        // ---------------- 4. Execution (bridge-gated, explicit intent required) ----------------
        rw_tool(
            "cadl_submit_execution_job",
            "Submits a strictly allowlisted structured plan through AccoreSupervisor against a disposable copy. Requires explicit_user_intent=true; never runs arbitrary commands or scripts.",
            json!({
                "type": "object",
                "required": ["explicit_user_intent", "job_id", "source_drawing", "plan_steps"],
                "properties": {
                    "explicit_user_intent": { "type": "boolean" },
                    "job_id": { "type": "string" },
                    "source_drawing": { "type": "string" },
                    "workspace_root": { "type": "string" },
                    "accore_path": { "type": "string" },
                    "worker_dll_path": { "type": "string" },
                    "output_file_name": { "type": "string" },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 600 },
                    "plan_epistemic": { "type": "string" },
                    "plan_steps": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "required": ["step_id", "global_command", "inputs"],
                            "properties": {
                                "step_id": { "type": "string" },
                                "global_command": { "type": "string" },
                                "inputs": {
                                    "type": "array",
                                    "items": { "type": "string" }
                                }
                            },
                            "additionalProperties": false
                        }
                    }
                },
                "additionalProperties": false
            }),
        ),
        ro_tool(
            "cadl_get_job_status",
            "Read-only status lookup over an existing isolated headless job directory (state, receipt, step_deltas provenance, lock status).",
            json!({
                "type": "object",
                "required": ["job_id"],
                "properties": {
                    "job_id": { "type": "string" },
                    "workspace_root": { "type": "string" }
                },
                "additionalProperties": false
            }),
        ),
        ro_tool(
            "cadl_evaluate_session",
            "Read-only evaluation comparing a student .LOG or live events.jsonl trace (plus optional student DXF/scene) against the target drawing's synthesized plan.",
            json!({
                "type": "object",
                "properties": {
                    "dxf_path": { "type": "string" },
                    "scene_path": { "type": "string" },
                    "log_path": { "type": "string" },
                    "trace_path": { "type": "string" },
                    "student_dxf_path": { "type": "string" },
                    "student_scene_path": { "type": "string" },
                    "kb_path": { "type": "string" },
                    "allow_win1252": { "type": "boolean" },
                    "no_filter": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
        ),
        ro_tool(
            "cadl_extract_scene",
            "Extracts a canonical GeometryScene JSON from a .DWG or .DXF on a disposable working copy via headless AccoreSupervisor without mutating the source drawing.",
            json!({
                "type": "object",
                "required": ["job_id", "source_drawing"],
                "properties": {
                    "job_id": { "type": "string" },
                    "source_drawing": { "type": "string" },
                    "workspace_root": { "type": "string" },
                    "accore_path": { "type": "string" },
                    "worker_dll_path": { "type": "string" },
                    "output_file_name": { "type": "string" },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 600 }
                },
                "additionalProperties": false
            }),
        ),
        rw_tool(
            "cadl_convert_dwg_to_dxf",
            "Exports a .DWG or .DXF drawing to AC1032 ASCII DXF inside an isolated job directory via headless AccoreSupervisor. Requires explicit_user_intent=true.",
            json!({
                "type": "object",
                "required": ["explicit_user_intent", "job_id", "source_drawing"],
                "properties": {
                    "explicit_user_intent": { "type": "boolean" },
                    "job_id": { "type": "string" },
                    "source_drawing": { "type": "string" },
                    "workspace_root": { "type": "string" },
                    "accore_path": { "type": "string" },
                    "worker_dll_path": { "type": "string" },
                    "output_file_name": { "type": "string" },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 600 }
                },
                "additionalProperties": false
            }),
        ),
        rw_tool(
            "cadl_cancel_job",
            "Cancels an unclaimed staged job using existing atomic JobDirectory lifecycle rules. Requires explicit_user_intent=true.",
            json!({
                "type": "object",
                "required": ["explicit_user_intent", "job_id"],
                "properties": {
                    "explicit_user_intent": { "type": "boolean" },
                    "job_id": { "type": "string" },
                    "workspace_root": { "type": "string" }
                },
                "additionalProperties": false
            }),
        ),
    ]
}

fn ro_tool(name: &str, description: &str, input_schema: Value) -> ToolDescriptor {
    ToolDescriptor {
        name: name.to_owned(),
        description: description.to_owned(),
        input_schema,
        annotations: ToolAnnotations {
            read_only_hint: true,
            destructive_hint: false,
        },
    }
}

fn rw_tool(name: &str, description: &str, input_schema: Value) -> ToolDescriptor {
    ToolDescriptor {
        name: name.to_owned(),
        description: description.to_owned(),
        input_schema,
        annotations: ToolAnnotations {
            read_only_hint: false,
            destructive_hint: true,
        },
    }
}

const MAX_MCP_JSON_BYTES: u64 = 64 * 1024 * 1024;

/// Dispatches one MCP tool call cleanly through the existing CADLearn library crates.
pub fn dispatch_tool(
    name: &str,
    args: Value,
    cfg: &McpRuntimeConfig,
    executor: &dyn JobExecutor,
) -> ToolCallResult {
    match name {
        "cadl_inspect_drawing" => handle_inspect_drawing(args, cfg),
        "cadl_inspect_knowledge" => handle_inspect_knowledge(args, cfg),
        "cadl_inspect_trace" => handle_inspect_trace(args, cfg),
        "cadl_execution_capabilities" => handle_execution_capabilities(args, cfg),
        "cadl_plan_construction" => handle_plan_construction(args, cfg),
        "cadl_list_plan_alternatives" => handle_list_plan_alternatives(args, cfg),
        "cadl_explain_plan_step" => handle_explain_plan_step(args, cfg),
        "cadl_generate_walkthrough" => handle_generate_walkthrough(args, cfg),
        "cadl_reconstruct_log_lesson" => handle_reconstruct_log_lesson(args, cfg),
        "cadl_evaluate_session" => handle_evaluate_session(args, cfg),
        "cadl_submit_execution_job" => handle_submit_execution_job(args, cfg, executor),
        "cadl_extract_scene" => handle_extract_scene(args, cfg, executor),
        "cadl_convert_dwg_to_dxf" => handle_convert_dwg_to_dxf(args, cfg, executor),
        "cadl_get_job_status" => handle_get_job_status(args, cfg),
        "cadl_cancel_job" => handle_cancel_job(args, cfg),
        other => ToolCallResult::err("UNKNOWN_TOOL", format!("unknown MCP tool '{other}'")),
    }
}

fn parse_args<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T, ToolCallResult> {
    serde_json::from_value(args)
        .map_err(|err| ToolCallResult::err("INVALID_ARGUMENTS", err.to_string()))
}

fn resolve_confined_path(
    workspace_root: Option<&Path>,
    raw: &str,
) -> Result<PathBuf, ToolCallResult> {
    if raw.trim().is_empty()
        || raw.chars().any(char::is_control)
        || raw.starts_with(r"\\")
        || raw.starts_with("//")
    {
        return Err(ToolCallResult::err(
            "INVALID_PATH",
            "path must be non-empty, free of control/NUL characters, and not a UNC/device path",
        ));
    }
    let Some(root) = workspace_root else {
        return Ok(PathBuf::from(raw));
    };
    let canon_root = fs::canonicalize(root).map_err(|err| {
        ToolCallResult::err(
            "WORKSPACE_ROOT_INVALID",
            format!("failed to resolve workspace_root: {err}"),
        )
    })?;
    let candidate = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        root.join(raw)
    };
    let canon = fs::canonicalize(&candidate)
        .map_err(|err| ToolCallResult::err("FILE_READ_ERROR", err.to_string()))?;
    if !canon.starts_with(&canon_root) {
        return Err(ToolCallResult::err(
            "PATH_OUTSIDE_WORKSPACE",
            "requested path resolves outside configured workspace_root",
        ));
    }
    Ok(canon)
}

fn resolve_confined_job_dir(
    workspace_root: &Path,
    job_id: &str,
) -> Result<Option<PathBuf>, ToolCallResult> {
    if let Err(err) = validate_safe_segment(job_id, "job_id") {
        return Err(ToolCallResult::err(err.code(), err.to_string()));
    }
    let candidate = workspace_root.join(job_id);
    match fs::symlink_metadata(&candidate) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ToolCallResult::err(
                    "SYMLINK_REJECTED",
                    format!("job path '{job_id}' must not be a symlink"),
                ));
            }
            let canon_root = fs::canonicalize(workspace_root)
                .map_err(|err| ToolCallResult::err("WORKSPACE_ROOT_INVALID", err.to_string()))?;
            let canon_dir = fs::canonicalize(&candidate)
                .map_err(|err| ToolCallResult::err("FILE_READ_ERROR", err.to_string()))?;
            if !canon_dir.starts_with(&canon_root) {
                return Err(ToolCallResult::err(
                    "PATH_OUTSIDE_WORKSPACE",
                    format!("job path '{job_id}' resolves outside workspace_root"),
                ));
            }
            Ok(Some(canon_dir))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(ToolCallResult::err("FILE_READ_ERROR", err.to_string())),
    }
}

fn is_regular_non_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}

fn load_scene(
    dxf_path: Option<&str>,
    scene_path: Option<&str>,
    workspace_root: Option<&Path>,
) -> Result<GeometrySceneDto, ToolCallResult> {
    match (dxf_path, scene_path) {
        (Some(_), Some(_)) => Err(ToolCallResult::err(
            "INVALID_ARGUMENTS",
            "provide either 'dxf_path' or 'scene_path', not both",
        )),
        (Some(dxf), None) => {
            let path = resolve_confined_path(workspace_root, dxf)?;
            let ingested = ingest_dxf_file(&path, &IngestOptions::default())
                .map_err(|err| ToolCallResult::err(err.code(), err.to_string()))?;
            CivKitDxfAnalyzer::default()
                .analyze(&ingested)
                .map_err(|err| ToolCallResult::err(err.code(), err.to_string()))
        }
        (None, Some(sc)) => {
            let path = resolve_confined_path(workspace_root, sc)?;
            let raw = read_to_string_limited(&path, MAX_MCP_JSON_BYTES)
                .map_err(|err| ToolCallResult::err("FILE_READ_ERROR", err.to_string()))?;
            GeometrySceneDto::from_json_str(&raw)
                .map_err(|err| ToolCallResult::err(err.code(), err.to_string()))
        }
        (None, None) => Err(ToolCallResult::err(
            "MISSING_ARGUMENT",
            "requires either 'dxf_path' or 'scene_path'",
        )),
    }
}

fn load_optional_kb(
    kb_path: Option<&str>,
    workspace_root: Option<&Path>,
) -> Result<KnowledgeBaseDto, ToolCallResult> {
    match kb_path {
        Some(p) => {
            let path = resolve_confined_path(workspace_root, p)?;
            read_knowledge_base(&path)
                .map_err(|err| ToolCallResult::err(err.code(), err.to_string()))
        }
        None => Ok(KnowledgeBaseDto::empty()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectDrawingArgs {
    dxf_path: Option<String>,
    scene_path: Option<String>,
    #[serde(default)]
    include_feature_graph: bool,
    #[serde(default)]
    include_defects: bool,
    #[serde(default)]
    include_all: bool,
}

fn handle_inspect_drawing(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: InspectDrawingArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let scene = match load_scene(
        req.dxf_path.as_deref(),
        req.scene_path.as_deref(),
        cfg.default_workspace_root.as_deref(),
    ) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let out = if req.include_all || (req.include_feature_graph && req.include_defects) {
        let fg = FeatureGraphExtractor::default().extract(&scene);
        let defects = DefectDetector::default().detect(&scene);
        json!({
            "schema": "cadl.analysis.bundle",
            "schema_version": "1.0.0",
            "scene": scene,
            "feature_graph": fg,
            "defects": defects,
        })
    } else if req.include_feature_graph {
        let fg = FeatureGraphExtractor::default().extract(&scene);
        serde_json::to_value(fg).unwrap_or_else(|_| json!({}))
    } else if req.include_defects {
        let defects = DefectDetector::default().detect(&scene);
        serde_json::to_value(defects).unwrap_or_else(|_| json!({}))
    } else {
        serde_json::to_value(scene).unwrap_or_else(|_| json!({}))
    };
    ToolCallResult::ok_json(&out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectKnowledgeArgs {
    kb_path: String,
    motif_id: Option<String>,
    pitfall_id: Option<String>,
    #[serde(default)]
    include_dags: bool,
}

fn handle_inspect_knowledge(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: InspectKnowledgeArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let kb_path = match resolve_confined_path(cfg.default_workspace_root.as_deref(), &req.kb_path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let kb = match read_knowledge_base(&kb_path) {
        Ok(k) => k,
        Err(err) => return ToolCallResult::err(err.code(), err.to_string()),
    };
    if let Some(mid) = req.motif_id {
        let Some(motif) = kb.motifs.get(&mid) else {
            return ToolCallResult::err("MOTIF_NOT_FOUND", format!("motif '{mid}' not found"));
        };
        return ToolCallResult::ok_json(&json!({
            "schema": kb.schema,
            "schema_version": kb.schema_version,
            "motif": motif,
            "linked_pitfalls": motif.linked_pitfall_ids.iter().filter_map(|pid| kb.pitfalls.get(pid)).collect::<Vec<_>>(),
        }));
    }
    if let Some(pid) = req.pitfall_id {
        let Some(pitfall) = kb.pitfalls.get(&pid) else {
            return ToolCallResult::err("PITFALL_NOT_FOUND", format!("pitfall '{pid}' not found"));
        };
        return ToolCallResult::ok_json(&json!({
            "schema": kb.schema,
            "schema_version": kb.schema_version,
            "pitfall": pitfall,
        }));
    }
    let mut payload = json!({
        "schema": kb.schema,
        "schema_version": kb.schema_version,
        "source_exercise_ids": kb.source_exercise_ids,
        "source_trace_digests": kb.source_trace_digests,
        "motif_count": kb.motifs.len(),
        "grammar_rule_count": kb.motif_grammar.len(),
        "pitfall_count": kb.pitfalls.len(),
        "motifs": kb.motifs,
        "motif_grammar": kb.motif_grammar,
        "pitfalls": kb.pitfalls,
        "defect_thresholds": kb.defect_thresholds,
        "applied_feedback_ids": kb.applied_feedback_ids,
        "diagnostics": kb.diagnostics,
    });
    if req.include_dags
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert(
            "dags".to_owned(),
            serde_json::to_value(kb.dags).unwrap_or_else(|_| json!({})),
        );
    }
    ToolCallResult::ok_json(&payload)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectTraceArgs {
    trace_path: Option<String>,
    session_dir: Option<String>,
    at_seq: Option<u64>,
}

fn handle_inspect_trace(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: InspectTraceArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = cfg.default_workspace_root.as_deref();
    let events = match (req.trace_path.as_deref(), req.session_dir.as_deref()) {
        (Some(_), Some(_)) => {
            return ToolCallResult::err(
                "INVALID_ARGUMENTS",
                "provide either 'trace_path' or 'session_dir', not both",
            );
        }
        (Some(tp), None) => {
            let path = match resolve_confined_path(root, tp) {
                Ok(p) => p,
                Err(e) => return e,
            };
            match read_trace_jsonl(&path) {
                Ok(ev) => ev,
                Err(err) => return ToolCallResult::err(err.code(), err.to_string()),
            }
        }
        (None, Some(sd)) => {
            let path = match resolve_confined_path(root, sd) {
                Ok(p) => p,
                Err(e) => return e,
            };
            match LiveSessionReader.load_session(&path) {
                Ok(loaded) => loaded.events,
                Err(err) => return ToolCallResult::err(err.code(), err.to_string()),
            }
        }
        (None, None) => {
            return ToolCallResult::err(
                "MISSING_ARGUMENT",
                "requires either 'trace_path' or 'session_dir'",
            );
        }
    };
    let timeline = match req.at_seq {
        Some(seq) => TraceTimeline::replay_until_seq(&events, seq),
        None => TraceTimeline::replay(&events),
    };
    match timeline {
        Ok(tl) => ToolCallResult::ok_json(&serde_json::to_value(tl).unwrap_or_else(|_| json!({}))),
        Err(err) => ToolCallResult::err(err.code(), err.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExecCapabilitiesArgs {
    accore_path: Option<String>,
    worker_dll_path: Option<String>,
}

fn handle_execution_capabilities(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: ExecCapabilitiesArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if req.accore_path.is_some() || req.worker_dll_path.is_some() {
        if cfg.execution_disabled {
            return ToolCallResult::err(
                "EXECUTION_DISABLED",
                "cannot probe caller-supplied runtime paths while execution is disabled on this cadl-mcp server",
            );
        }
        if cfg.default_accore_path.is_some() || cfg.default_worker_dll_path.is_some() {
            return ToolCallResult::err(
                "EXECUTION_PATH_OVERRIDE_FORBIDDEN",
                "caller may not probe custom runtime paths when server-pinned paths are configured",
            );
        }
    }
    let accore = match req.accore_path.as_deref() {
        Some(raw) => match resolve_confined_path(None, raw) {
            Ok(p) => Some(p),
            Err(e) => return e,
        },
        None => cfg.default_accore_path.clone(),
    };
    let dll = match req.worker_dll_path.as_deref() {
        Some(raw) => match resolve_confined_path(None, raw) {
            Ok(p) => Some(p),
            Err(e) => return e,
        },
        None => cfg.default_worker_dll_path.clone(),
    };

    let qualification = match (accore, dll) {
        (Some(a), Some(d)) => match AccoreSupervisor::qualify_runtime(&a, &d) {
            Ok(q) => serde_json::to_value(q).unwrap_or(Value::Null),
            Err(err) => json!({ "qualified": false, "reason": err.to_string() }),
        },
        _ => json!({
            "qualified": false,
            "reason": "No accore_path and worker_dll_path supplied or configured."
        }),
    };

    ToolCallResult::ok_json(&json!({
        "supported_headless_commands": SUPPORTED_HEADLESS_COMMANDS,
        "explicitly_unsupported_commands": EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS,
        "arbitrary_command_execution": false,
        "explicit_user_intent_required": true,
        "execution_enabled": !cfg.execution_disabled,
        "note": "Commands simulable by cadl-planner sim2d are NOT reported as executable unless implemented in PlanStepExecutor.cs.",
        "runtime_qualification": qualification,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanArgs {
    dxf_path: Option<String>,
    scene_path: Option<String>,
    kb_path: Option<String>,
    max_plans: Option<usize>,
}

fn handle_plan_construction(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: PlanArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = cfg.default_workspace_root.as_deref();
    let scene = match load_scene(req.dxf_path.as_deref(), req.scene_path.as_deref(), root) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let kb = match load_optional_kb(req.kb_path.as_deref(), root) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let max_plans = req
        .max_plans
        .unwrap_or_else(|| PlanOptions::default().max_plans);
    if !(1..=20).contains(&max_plans) {
        return ToolCallResult::err(
            "INVALID_ARGUMENTS",
            format!("max_plans must be in 1..=20 (got {max_plans})"),
        );
    }
    let opts = PlanOptions {
        max_plans,
        ..PlanOptions::default()
    };
    let plan_set = plan_construction(&scene, &kb, &opts);
    ToolCallResult::ok_json(&serde_json::to_value(plan_set).unwrap_or_else(|_| json!({})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AlternativesArgs {
    dxf_path: Option<String>,
    scene_path: Option<String>,
    kb_path: Option<String>,
}

fn handle_list_plan_alternatives(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: AlternativesArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = cfg.default_workspace_root.as_deref();
    let scene = match load_scene(req.dxf_path.as_deref(), req.scene_path.as_deref(), root) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let kb = match load_optional_kb(req.kb_path.as_deref(), root) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let plan_set = plan_construction(&scene, &kb, &PlanOptions::default());
    let alternatives: Vec<Value> = plan_set
        .plans
        .iter()
        .map(|p| {
            json!({
                "plan_id": p.plan_id,
                "label": p.label,
                "strategy_source": p.strategy_source,
                "is_historical": p.is_historical,
                "kb_motif_id": p.kb_motif_id,
                "kb_variant_id": p.kb_variant_id,
                "kb_validity_status": p.kb_validity_status,
                "kb_observed_support": p.kb_observed_support,
                "sim2d_exact_match": p.validation.exact_match,
                "unverified_fallback_count": p.validation.unverified_fallback_count,
                "step_count": p.steps.len(),
                "score": p.score,
                "linked_pitfall_ids": p.linked_pitfall_ids,
            })
        })
        .collect();
    ToolCallResult::ok_json(&json!({
        "selected_plan_id": plan_set.selected_plan_id,
        "multiple_valid_plans_available": plan_set.multiple_valid_plans_available,
        "ambiguity_notes": plan_set.ambiguity_notes,
        "alternatives": alternatives,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExplainStepArgs {
    dxf_path: Option<String>,
    scene_path: Option<String>,
    kb_path: Option<String>,
    plan_id: Option<String>,
    op_index: Option<usize>,
    op_id: Option<String>,
}

fn handle_explain_plan_step(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: ExplainStepArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if req.op_index.is_none() && req.op_id.is_none() {
        return ToolCallResult::err("MISSING_ARGUMENT", "requires either 'op_index' or 'op_id'");
    }
    let root = cfg.default_workspace_root.as_deref();
    let scene = match load_scene(req.dxf_path.as_deref(), req.scene_path.as_deref(), root) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let kb = match load_optional_kb(req.kb_path.as_deref(), root) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let plan_set = plan_construction(&scene, &kb, &PlanOptions::default());
    let target_plan_id = req
        .plan_id
        .as_deref()
        .unwrap_or(plan_set.selected_plan_id.as_str());
    let Some(plan) = plan_set.plans.iter().find(|p| p.plan_id == target_plan_id) else {
        return ToolCallResult::err(
            "PLAN_NOT_FOUND",
            format!("plan '{target_plan_id}' not found"),
        );
    };
    let Some(op) = plan.steps.iter().find(|s| {
        req.op_index.is_some_and(|i| s.op_index == i)
            || req.op_id.as_deref().is_some_and(|id| s.op_id == id)
    }) else {
        return ToolCallResult::err("STEP_NOT_FOUND", "requested operation not found in plan");
    };
    let dependents: Vec<usize> = plan
        .steps
        .iter()
        .filter(|s| s.depends_on.contains(&op.op_index))
        .map(|s| s.op_index)
        .collect();
    ToolCallResult::ok_json(&json!({
        "plan_id": plan.plan_id,
        "is_historical": plan.is_historical,
        "multiple_valid_plans_available": plan_set.multiple_valid_plans_available,
        "operation": op,
        "dependents": dependents,
        "ambiguity_notes": plan_set.ambiguity_notes,
        "plan_sim2d_exact_match": plan.validation.exact_match,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WalkthroughArgs {
    dxf_path: Option<String>,
    scene_path: Option<String>,
    kb_path: Option<String>,
    plan_id: Option<String>,
    title: Option<String>,
    #[serde(default = "default_true")]
    include_markdown: bool,
    #[serde(default)]
    include_lesson_ir: bool,
}

const fn default_true() -> bool {
    true
}

fn handle_generate_walkthrough(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: WalkthroughArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = cfg.default_workspace_root.as_deref();
    let scene = match load_scene(req.dxf_path.as_deref(), req.scene_path.as_deref(), root) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let kb = match load_optional_kb(req.kb_path.as_deref(), root) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let plan_set = plan_construction(&scene, &kb, &PlanOptions::default());
    let chosen_id = req
        .plan_id
        .as_deref()
        .unwrap_or(plan_set.selected_plan_id.as_str());
    if !plan_set.plans.iter().any(|p| p.plan_id == chosen_id) {
        return ToolCallResult::err("PLAN_NOT_FOUND", format!("plan '{chosen_id}' not found"));
    }
    let process = plan_set.to_reconstructed_process(Some(chosen_id));
    let (title, subtitle) = default_guide_title_and_subtitle(&scene, req.title);
    let lesson = build_lesson(
        &process,
        &LessonBuildOptions {
            title: Some(title),
            subtitle: Some(subtitle),
        },
    );
    let mut payload = json!({
        "plan_id": chosen_id,
        "is_historical": false,
        "multiple_valid_plans_available": plan_set.multiple_valid_plans_available,
        "ambiguity_notes": plan_set.ambiguity_notes,
        "epistemic_summary": "Synthesized steps use verified_synthetic_plan, inferred, or unverified_synthetic_fallback — never observed_trace/observed_log.",
    });
    if req.include_markdown
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert(
            "markdown".to_owned(),
            Value::String(render_markdown(&lesson, &MarkdownOptions::default())),
        );
    }
    if req.include_lesson_ir
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert(
            "lesson_ir".to_owned(),
            serde_json::to_value(lesson).unwrap_or_else(|_| json!({})),
        );
    }
    ToolCallResult::ok_json(&payload)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LogLessonArgs {
    log_path: String,
    dxf_path: Option<String>,
    scene_path: Option<String>,
    title: Option<String>,
    #[serde(default)]
    allow_win1252: bool,
    #[serde(default)]
    no_filter: bool,
}

fn handle_reconstruct_log_lesson(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: LogLessonArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = cfg.default_workspace_root.as_deref();
    let scene = match (req.dxf_path.as_deref(), req.scene_path.as_deref()) {
        (None, None) => None,
        (d, s) => match load_scene(d, s, root) {
            Ok(sc) => Some(sc),
            Err(e) => return e,
        },
    };
    let log_path = match resolve_confined_path(root, &req.log_path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let ingested = match ingest_log_file(
        &log_path,
        &IngestOptions {
            allow_windows_1252_log: req.allow_win1252,
            ..IngestOptions::default()
        },
    ) {
        Ok(i) => i,
        Err(err) => return ToolCallResult::err(err.code(), err.to_string()),
    };
    let transcript = parse_ingested_log(
        &ingested,
        &ParserOptions {
            registry: CommandRegistry::with_defaults(),
            filter: if req.no_filter {
                FilterConfig::none()
            } else {
                FilterConfig::default_navigation_and_system()
            },
        },
    );
    let process = reconstruct_process(
        transcript.as_dto(),
        scene.as_ref(),
        &ReconstructOptions::default(),
    );
    let lesson = build_lesson(
        &process,
        &LessonBuildOptions {
            title: req.title,
            ..LessonBuildOptions::default()
        },
    );
    let md = render_markdown(&lesson, &MarkdownOptions::default());
    ToolCallResult::ok_json(&json!({
        "schema": lesson.schema,
        "schema_version": lesson.schema_version,
        "autocad_verified": lesson.autocad_verified,
        "geometry_correlation_status": lesson.geometry_correlation_status,
        "markdown": md,
        "gaps": lesson.gaps,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvaluateSessionArgs {
    dxf_path: Option<String>,
    scene_path: Option<String>,
    log_path: Option<String>,
    trace_path: Option<String>,
    student_dxf_path: Option<String>,
    student_scene_path: Option<String>,
    kb_path: Option<String>,
    #[serde(default)]
    allow_win1252: bool,
    #[serde(default)]
    no_filter: bool,
}

fn handle_evaluate_session(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: EvaluateSessionArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = cfg.default_workspace_root.as_deref();
    let target_scene = match load_scene(req.dxf_path.as_deref(), req.scene_path.as_deref(), root) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let observed = match (req.log_path.as_deref(), req.trace_path.as_deref()) {
        (Some(_), Some(_)) => {
            return ToolCallResult::err(
                "INVALID_ARGUMENTS",
                "pass either log_path or trace_path, not both",
            );
        }
        (Some(raw_log), None) => {
            let log_path = match resolve_confined_path(root, raw_log) {
                Ok(p) => p,
                Err(e) => return e,
            };
            let ingested = match ingest_log_file(
                &log_path,
                &IngestOptions {
                    allow_windows_1252_log: req.allow_win1252,
                    ..IngestOptions::default()
                },
            ) {
                Ok(i) => i,
                Err(err) => return ToolCallResult::err(err.code(), err.to_string()),
            };
            let transcript = parse_ingested_log(
                &ingested,
                &ParserOptions {
                    registry: CommandRegistry::with_defaults(),
                    filter: if req.no_filter {
                        FilterConfig::none()
                    } else {
                        FilterConfig::default_navigation_and_system()
                    },
                },
            );
            let process = reconstruct_process(
                transcript.as_dto(),
                Some(&target_scene),
                &ReconstructOptions::default(),
            );
            summarize_process_commands(&process)
        }
        (None, Some(raw_trace)) => {
            let trace_path = match resolve_confined_path(root, raw_trace) {
                Ok(p) => p,
                Err(e) => return e,
            };
            let events = match read_trace_jsonl(&trace_path) {
                Ok(ev) => ev,
                Err(err) => return ToolCallResult::err(err.code(), err.to_string()),
            };
            if let Err(err) = TraceTimeline::replay(&events) {
                return ToolCallResult::err(err.code(), err.to_string());
            }
            let mut command_counts = std::collections::BTreeMap::new();
            let mut cancelled_count = 0usize;
            let mut undo_count = 0usize;
            for ev in &events {
                if let cadl_trace::TraceEventPayloadDto::CommandLifecycle {
                    phase,
                    global_name,
                    ..
                } = &ev.payload
                {
                    match phase {
                        cadl_trace::CommandPhase::Ended => {
                            let cmd = global_name
                                .trim()
                                .trim_start_matches(['_', '.', '-'])
                                .to_ascii_uppercase();
                            if matches!(cmd.as_str(), "U" | "UNDO" | "OOPS") {
                                undo_count += 1;
                            } else if !matches!(
                                cmd.as_str(),
                                "ZOOM"
                                    | "PAN"
                                    | "REDRAW"
                                    | "REGEN"
                                    | "REGENALL"
                                    | "SAVE"
                                    | "QSAVE"
                                    | "DXFOUT"
                            ) {
                                *command_counts.entry(cmd).or_insert(0) += 1;
                            }
                        }
                        cadl_trace::CommandPhase::Cancelled => {
                            cancelled_count += 1;
                        }
                        cadl_trace::CommandPhase::WillStart | cadl_trace::CommandPhase::Failed => {}
                    }
                }
            }
            ObservedWorkflowSummaryDto {
                source_kind: "observed_trace".to_owned(),
                command_counts,
                cancelled_count,
                undo_count,
            }
        }
        (None, None) => {
            return ToolCallResult::err(
                "MISSING_INPUT",
                "cadl_evaluate_session requires either log_path or trace_path",
            );
        }
    };
    let student_scene = match (
        req.student_dxf_path.as_deref(),
        req.student_scene_path.as_deref(),
    ) {
        (Some(_), Some(_)) => {
            return ToolCallResult::err(
                "INVALID_ARGUMENTS",
                "pass either student_dxf_path or student_scene_path, not both",
            );
        }
        (None, None) => None,
        (d, s) => match load_scene(d, s, root) {
            Ok(sc) => Some(sc),
            Err(e) => return e,
        },
    };
    let kb = match load_optional_kb(req.kb_path.as_deref(), root) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let plan_set = plan_construction(&target_scene, &kb, &PlanOptions::default());
    let eval =
        evaluate_student_workflow(&target_scene, &plan_set, &observed, student_scene.as_ref());
    match serde_json::to_value(&eval) {
        Ok(v) => ToolCallResult::ok_json(&v),
        Err(err) => ToolCallResult::err("SERIALIZATION_ERROR", err.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitStepArg {
    step_id: String,
    global_command: String,
    inputs: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitJobArgs {
    explicit_user_intent: bool,
    job_id: String,
    source_drawing: String,
    workspace_root: Option<String>,
    accore_path: Option<String>,
    worker_dll_path: Option<String>,
    output_file_name: Option<String>,
    timeout_secs: Option<u64>,
    plan_epistemic: Option<String>,
    plan_steps: Vec<SubmitStepArg>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BridgeJobArgs {
    job_id: String,
    source_drawing: String,
    workspace_root: Option<String>,
    accore_path: Option<String>,
    worker_dll_path: Option<String>,
    output_file_name: Option<String>,
    timeout_secs: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConvertDwgArgs {
    explicit_user_intent: bool,
    job_id: String,
    source_drawing: String,
    workspace_root: Option<String>,
    accore_path: Option<String>,
    worker_dll_path: Option<String>,
    output_file_name: Option<String>,
    timeout_secs: Option<u64>,
}

#[allow(clippy::too_many_arguments)]
fn run_bridge_job(
    cfg: &McpRuntimeConfig,
    executor: &dyn JobExecutor,
    job_id: &str,
    source_drawing: &str,
    workspace_root_arg: Option<&str>,
    accore_arg: Option<&str>,
    dll_arg: Option<&str>,
    output_file_name: &str,
    timeout_secs: u64,
    operation: HeadlessOperation,
    steps: Vec<PlanCommandStepDto>,
) -> Result<(JobDirectory, JobReceiptDto), ToolCallResult> {
    if cfg.execution_disabled {
        return Err(ToolCallResult::err(
            "EXECUTION_DISABLED",
            "headless execution is disabled on this cadl-mcp server (start with --accore to enable)",
        ));
    }
    if let Err(err) = validate_safe_segment(job_id, "job_id") {
        return Err(ToolCallResult::err(err.code(), err.to_string()));
    }
    if let Err(err) = validate_safe_segment(output_file_name, "output_file_name") {
        return Err(ToolCallResult::err(err.code(), err.to_string()));
    }
    if !(1..=600).contains(&timeout_secs) {
        return Err(ToolCallResult::err(
            "INVALID_TIMEOUT",
            format!("timeout_secs must be in 1..=600 (got {timeout_secs})"),
        ));
    }
    let workspace_root = resolve_pinned_path(
        cfg.default_workspace_root.as_deref(),
        workspace_root_arg,
        "workspace_root",
        "MISSING_WORKSPACE_ROOT",
    )?;
    // Idempotency / duplicate-execution & symlink guard prior to staging.
    match resolve_confined_job_dir(&workspace_root, job_id) {
        Ok(Some(_)) => {
            return Err(ToolCallResult::err(
                "DUPLICATE_JOB_ID",
                format!(
                    "job '{job_id}' already exists under workspace_root; refusing duplicate execution"
                ),
            ));
        }
        Ok(None) => {}
        Err(e) => return Err(e),
    }
    let source_path = resolve_confined_path(Some(&workspace_root), source_drawing)?;
    let accore = resolve_pinned_path(
        cfg.default_accore_path.as_deref(),
        accore_arg,
        "accoreconsole.exe path",
        "MISSING_ACCORE_PATH",
    )?;
    let dll = resolve_pinned_path(
        cfg.default_worker_dll_path.as_deref(),
        dll_arg,
        "worker_dll_path",
        "MISSING_WORKER_DLL_PATH",
    )?;
    let qual = AccoreSupervisor::qualify_runtime(&accore, &dll)
        .map_err(|err| ToolCallResult::err(err.code(), err.to_string()))?;
    if !qual.qualified {
        return Err(ToolCallResult::err(
            "RUNTIME_NOT_QUALIFIED",
            qual.reason
                .unwrap_or_else(|| "runtime qualification failed".to_owned()),
        ));
    }
    let supervisor = AccoreSupervisor::from_qualification(workspace_root, qual)
        .map_err(|err| ToolCallResult::err(err.code(), err.to_string()))?;
    let run_req = RunJobRequest {
        job_id: job_id.to_owned(),
        source_drawing: source_path,
        operation,
        output_file_name: output_file_name.to_owned(),
        timeout_secs,
        steps,
    };
    supervisor
        .run_job(&run_req, executor)
        .map_err(|err| ToolCallResult::err(err.code(), err.to_string()))
}

fn handle_extract_scene(
    args: Value,
    cfg: &McpRuntimeConfig,
    executor: &dyn JobExecutor,
) -> ToolCallResult {
    let req: BridgeJobArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let output_file_name = req
        .output_file_name
        .unwrap_or_else(|| "output_scene.json".to_owned());
    let (job_dir, receipt) = match run_bridge_job(
        cfg,
        executor,
        &req.job_id,
        &req.source_drawing,
        req.workspace_root.as_deref(),
        req.accore_path.as_deref(),
        req.worker_dll_path.as_deref(),
        &output_file_name,
        req.timeout_secs.unwrap_or(60),
        HeadlessOperation::ExtractScene,
        Vec::new(),
    ) {
        Ok(pair) => pair,
        Err(e) => return e,
    };
    let is_done = receipt.status == cadl_bridge::ReceiptStatus::Done;
    let scene = if is_done {
        let out_name = receipt
            .output_file_name
            .as_deref()
            .unwrap_or(&output_file_name);
        read_to_string_limited(&job_dir.path().join(out_name), MAX_MCP_JSON_BYTES)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
    } else {
        None
    };
    let mut res = ToolCallResult::ok_json(&json!({
        "ok": is_done,
        "job_id": receipt.job_id,
        "job_dir": job_dir.path().display().to_string(),
        "receipt": receipt,
        "scene": scene,
    }));
    res.is_error = !is_done;
    res
}

fn handle_convert_dwg_to_dxf(
    args: Value,
    cfg: &McpRuntimeConfig,
    executor: &dyn JobExecutor,
) -> ToolCallResult {
    let req: ConvertDwgArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !req.explicit_user_intent {
        return ToolCallResult::err(
            "USER_INTENT_REQUIRED",
            "headless DXF export requires explicit_user_intent: true",
        );
    }
    let output_file_name = req
        .output_file_name
        .unwrap_or_else(|| "exported.dxf".to_owned());
    let (job_dir, receipt) = match run_bridge_job(
        cfg,
        executor,
        &req.job_id,
        &req.source_drawing,
        req.workspace_root.as_deref(),
        req.accore_path.as_deref(),
        req.worker_dll_path.as_deref(),
        &output_file_name,
        req.timeout_secs.unwrap_or(60),
        HeadlessOperation::ConvertDwgToDxf,
        Vec::new(),
    ) {
        Ok(pair) => pair,
        Err(e) => return e,
    };
    let is_done = receipt.status == cadl_bridge::ReceiptStatus::Done;
    let output_path = receipt
        .output_file_name
        .as_deref()
        .map(|f| job_dir.path().join(f).display().to_string());
    let mut res = ToolCallResult::ok_json(&json!({
        "ok": is_done,
        "job_id": receipt.job_id,
        "job_dir": job_dir.path().display().to_string(),
        "output_path": output_path,
        "receipt": receipt,
    }));
    res.is_error = !is_done;
    res
}

fn handle_submit_execution_job(
    args: Value,
    cfg: &McpRuntimeConfig,
    executor: &dyn JobExecutor,
) -> ToolCallResult {
    let req: SubmitJobArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !req.explicit_user_intent {
        return ToolCallResult::err(
            "USER_INTENT_REQUIRED",
            "headless drawing execution requires explicit_user_intent: true",
        );
    }
    let plan_steps: Vec<PlanCommandStepDto> = req
        .plan_steps
        .into_iter()
        .map(|s| PlanCommandStepDto {
            step_id: s.step_id,
            global_command: s.global_command,
            inputs: s.inputs,
        })
        .collect();
    if let Err((code, msg)) = validate_execution_steps(&plan_steps) {
        return ToolCallResult::err(&code, msg);
    }
    let output_file_name = req
        .output_file_name
        .unwrap_or_else(|| "executed.dxf".to_owned());
    let (job_dir, receipt) = match run_bridge_job(
        cfg,
        executor,
        &req.job_id,
        &req.source_drawing,
        req.workspace_root.as_deref(),
        req.accore_path.as_deref(),
        req.worker_dll_path.as_deref(),
        &output_file_name,
        req.timeout_secs.unwrap_or(60),
        HeadlessOperation::ExecutePlanSteps,
        plan_steps,
    ) {
        Ok(pair) => pair,
        Err(e) => return e,
    };

    let step_deltas =
        read_optional_step_deltas(job_dir.path(), receipt.step_deltas_file.as_deref());
    let preserved_epistemic = req.plan_epistemic.unwrap_or_else(|| "unknown".to_owned());
    let is_done = receipt.status == cadl_bridge::ReceiptStatus::Done;

    let mut res = ToolCallResult::ok_json(&json!({
        "ok": is_done,
        "job_id": receipt.job_id,
        "job_dir": job_dir.path().display().to_string(),
        "receipt": receipt,
        "step_deltas": step_deltas,
        "plan_epistemic_preserved": preserved_epistemic,
        "epistemic_note": "Execution receipt proves headless command execution only; unverified plans are never automatically upgraded to verified_synthetic_plan.",
    }));
    res.is_error = !is_done;
    res
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JobStatusArgs {
    job_id: String,
    workspace_root: Option<String>,
}

fn handle_get_job_status(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: JobStatusArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Err(err) = validate_safe_segment(&req.job_id, "job_id") {
        return ToolCallResult::err(err.code(), err.to_string());
    }
    let workspace_root = match resolve_pinned_path(
        cfg.default_workspace_root.as_deref(),
        req.workspace_root.as_deref(),
        "workspace_root",
        "MISSING_WORKSPACE_ROOT",
    ) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let dir = match resolve_confined_job_dir(&workspace_root, &req.job_id) {
        Ok(Some(d)) if d.is_dir() => d,
        Ok(_) => {
            return ToolCallResult::ok_json(&json!({
                "job_id": req.job_id,
                "state": "not_found",
            }));
        }
        Err(e) => return e,
    };

    let lock_present = fs::symlink_metadata(dir.join("job.transition.lock")).is_ok();
    let receipt: Option<JobReceiptDto> = ["receipt.done.json", "receipt.failed.json"]
        .into_iter()
        .find_map(|name| {
            let p = dir.join(name);
            is_regular_non_symlink(&p)
                .then(|| read_to_string_limited(&p, MAX_MCP_JSON_BYTES).ok())
                .flatten()
                .and_then(|s| serde_json::from_str::<JobReceiptDto>(&s).ok())
        });

    let state = if is_regular_non_symlink(&dir.join("receipt.done.json")) {
        "done"
    } else if is_regular_non_symlink(&dir.join("receipt.failed.json")) {
        "failed"
    } else if is_regular_non_symlink(&dir.join("job.cancelled.json")) {
        "cancelled"
    } else if is_regular_non_symlink(&dir.join("job.claimed.json")) {
        "claimed"
    } else if is_regular_non_symlink(&dir.join("job.ready.json")) {
        "ready"
    } else {
        "unknown"
    };

    let deltas = read_optional_step_deltas(
        &dir,
        receipt
            .as_ref()
            .and_then(|r| r.step_deltas_file.as_deref())
            .or(Some("step_deltas.jsonl")),
    );

    ToolCallResult::ok_json(&json!({
        "job_id": req.job_id,
        "state": state,
        "lock_present": lock_present,
        "receipt": receipt,
        "step_deltas": deltas,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelJobArgs {
    explicit_user_intent: bool,
    job_id: String,
    workspace_root: Option<String>,
}

fn handle_cancel_job(args: Value, cfg: &McpRuntimeConfig) -> ToolCallResult {
    let req: CancelJobArgs = match parse_args(args) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !req.explicit_user_intent {
        return ToolCallResult::err(
            "USER_INTENT_REQUIRED",
            "job cancellation requires explicit_user_intent: true",
        );
    }
    if cfg.execution_disabled {
        return ToolCallResult::err(
            "EXECUTION_DISABLED",
            "job cancellation is disabled on this read-only cadl-mcp server (start with --accore, --worker-dll, and --workspace-root to enable)",
        );
    }
    if let Err(err) = validate_safe_segment(&req.job_id, "job_id") {
        return ToolCallResult::err(err.code(), err.to_string());
    }
    let workspace_root = match resolve_pinned_path(
        cfg.default_workspace_root.as_deref(),
        req.workspace_root.as_deref(),
        "workspace_root",
        "MISSING_WORKSPACE_ROOT",
    ) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let dir_path = match resolve_confined_job_dir(&workspace_root, &req.job_id) {
        Ok(Some(d)) if d.is_dir() => d,
        Ok(_) => {
            return ToolCallResult::err(
                "JOB_NOT_FOUND",
                format!("job directory '{}' does not exist", req.job_id),
            );
        }
        Err(e) => return e,
    };

    let job_dir = JobDirectory::open_existing(dir_path);
    match job_dir.cancel_unclaimed_job() {
        Ok(()) => ToolCallResult::ok_json(&json!({
            "ok": true,
            "job_id": req.job_id,
            "state": "cancelled",
        })),
        Err(BridgeError::AlreadyClaimed { .. }) => ToolCallResult::err(
            "BRIDGE_ALREADY_CLAIMED",
            format!(
                "job '{}' was already claimed and cannot be cancelled as unclaimed",
                req.job_id
            ),
        ),
        Err(BridgeError::AlreadyCancelled { .. }) => ToolCallResult::err(
            "BRIDGE_ALREADY_CANCELLED",
            format!("job '{}' is already cancelled", req.job_id),
        ),
        Err(err) => ToolCallResult::err(err.code(), err.to_string()),
    }
}

fn resolve_pinned_path(
    pinned: Option<&Path>,
    requested: Option<&str>,
    label: &str,
    missing_code: &str,
) -> Result<PathBuf, ToolCallResult> {
    match (pinned, requested) {
        (Some(default_path), Some(req_path)) if Path::new(req_path) != default_path => {
            Err(ToolCallResult::err(
                "EXECUTION_PATH_OVERRIDE_FORBIDDEN",
                format!("caller may not override the server-configured {label}"),
            ))
        }
        (Some(default_path), _) => Ok(default_path.to_path_buf()),
        (None, Some(req_path)) => resolve_confined_path(None, req_path),
        (None, None) => Err(ToolCallResult::err(
            missing_code,
            format!("requires '{label}' or configured server default"),
        )),
    }
}

fn read_optional_step_deltas(job_dir: &Path, rel_name: Option<&str>) -> Vec<Value> {
    let Some(name) = rel_name else {
        return Vec::new();
    };
    if validate_safe_segment(name, "step_deltas_file").is_err() {
        return Vec::new();
    }
    let path = job_dir.join(name);
    if !is_regular_non_symlink(&path) {
        return Vec::new();
    }
    let Ok(raw) = read_to_string_limited(&path, MAX_MCP_JSON_BYTES) else {
        return Vec::new();
    };
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect()
}
