//! CADLearn Desktop Workbench (Tauri 2) library entry point.
//!
//! Exposes typed in-process commands backed by `crates/cadl-*` and native OS file/folder dialogs.
//! File writes always go through native OS save dialogs so the frontend cannot supply arbitrary
//! filesystem write paths.

pub mod session;

use std::fs;
use std::path::PathBuf;

use cadl_analysis::{GeometrySceneDto, SceneDiffDto};
use cadl_bridge::RuntimeQualificationDto;
use cadl_docgen::{LessonDto, LessonTemplateDto, StepAttachmentDto};
use cadl_knowledge::KnowledgeBaseDto;
use cadl_planner::ConstructionPlanSetDto;
use serde::{Deserialize, Serialize};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::session::{
    DesktopPlanPayload, DesktopPrefs, DesktopSessionPayload, DesktopTracePayload,
    LoadSessionRequest, PlanSessionRequest, RenderExportsRequest, RenderedExports,
    apply_kb_feedback_files, build_kb_dir, build_lesson_from_plan, build_plan_session,
    diff_dxf_pair, encode_image_attachment, load_kb_file, load_prefs_file, load_trace_session,
    locate_sample_f3, locate_sample_s01, open_lesson_json, open_template_json,
    qualify_bridge_runtime, save_prefs_file, serialize_kb_canonical, validate_export_extension,
};

/// Supported export formats for the native Save dialog.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    /// Deterministic Markdown (`.md`).
    Markdown,
    /// Self-contained print-ready HTML with embedded SVG (`.html`).
    Html,
    /// Editable Lesson IR JSON (`.json`).
    LessonJson,
}

/// Request payload for saving an exported teaching artifact via native OS Save dialog.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportDialogRequest {
    /// Target format (`markdown`, `html`, or `lesson_json`).
    pub format: ExportFormat,
    /// Suggested default file name.
    pub suggested_name: String,
    /// Export rendering inputs (edited `LessonDto` + optional `GeometrySceneDto` + display toggles).
    pub render: RenderExportsRequest,
}

#[tauri::command]
fn load_session_cmd(request: LoadSessionRequest) -> Result<DesktopSessionPayload, String> {
    session::load_session(&request)
}

#[tauri::command]
fn load_sample_session_cmd() -> Result<DesktopSessionPayload, String> {
    let (log, dxf) = locate_sample_s01()?;
    session::load_session(&LoadSessionRequest {
        log_path: log.to_string_lossy().into_owned(),
        dxf_path: Some(dxf.to_string_lossy().into_owned()),
        use_default_filter: true,
        exclude_commands: Vec::new(),
        include_commands: Vec::new(),
        allow_win1252: false,
    })
}

#[tauri::command]
fn load_plan_session_cmd(request: PlanSessionRequest) -> Result<DesktopPlanPayload, String> {
    build_plan_session(&request)
}

#[tauri::command]
fn load_sample_plan_cmd(sample: String) -> Result<DesktopPlanPayload, String> {
    let dxf = match sample.as_str() {
        "f3" => locate_sample_f3()?,
        _ => locate_sample_s01()?.1,
    };
    build_plan_session(&PlanSessionRequest {
        dxf_path: dxf.to_string_lossy().into_owned(),
        kb_path: None,
        selected_plan_id: None,
        title: None,
    })
}

#[tauri::command]
fn select_plan_lesson_cmd(
    plan_set: ConstructionPlanSetDto,
    scene: GeometrySceneDto,
    plan_id: String,
    title: Option<String>,
) -> LessonDto {
    build_lesson_from_plan(&plan_set, &scene, Some(&plan_id), title)
}

#[tauri::command]
fn load_kb_cmd(path: String) -> Result<KnowledgeBaseDto, String> {
    load_kb_file(&PathBuf::from(path))
}

#[tauri::command]
fn build_kb_cmd(
    exercises_dir: String,
    feedback_path: Option<String>,
) -> Result<KnowledgeBaseDto, String> {
    let fb = feedback_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    build_kb_dir(&PathBuf::from(exercises_dir), fb.as_deref())
}

#[tauri::command]
fn apply_kb_feedback_cmd(kb_path: String, ledger_path: String) -> Result<KnowledgeBaseDto, String> {
    apply_kb_feedback_files(&PathBuf::from(kb_path), &PathBuf::from(ledger_path))
}

#[tauri::command]
async fn save_kb_dialog_cmd(
    app: tauri::AppHandle,
    kb: KnowledgeBaseDto,
    suggested_name: String,
) -> Result<Option<String>, String> {
    let json = serialize_kb_canonical(&kb)?;
    let default_name = if suggested_name.to_ascii_lowercase().ends_with(".json") {
        suggested_name
    } else {
        format!("{suggested_name}.kb.json")
    };
    let picked = app
        .dialog()
        .file()
        .set_title("Save Knowledge Base JSON")
        .set_file_name(&default_name)
        .add_filter("Knowledge Base JSON", &["json"])
        .blocking_save_file();
    let Some(fp) = picked else {
        return Ok(None);
    };
    let mut path = fp
        .into_path()
        .map_err(|e| format!("target path is not a local filesystem path: {e}"))?;
    if path.extension().is_none() {
        path.set_extension("json");
    }
    validate_export_extension(&path, "json")?;
    fs::write(&path, json).map_err(|e| format!("failed to write '{}': {e}", path.display()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
fn load_trace_cmd(trace_path: String, at_seq: Option<u64>) -> Result<DesktopTracePayload, String> {
    load_trace_session(&PathBuf::from(trace_path), at_seq)
}

#[tauri::command]
fn qualify_bridge_cmd(
    accore_path: String,
    dll_path: String,
) -> Result<RuntimeQualificationDto, String> {
    qualify_bridge_runtime(&PathBuf::from(accore_path), &PathBuf::from(dll_path))
}

#[tauri::command]
fn render_exports_cmd(request: RenderExportsRequest) -> RenderedExports {
    session::render_exports(&request)
}

fn prefs_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("failed to resolve app config directory: {e}"))?;
    Ok(dir.join("cadlearn-prefs.json"))
}

#[tauri::command]
fn open_lesson_json_cmd(path: String) -> Result<LessonDto, String> {
    open_lesson_json(&PathBuf::from(path))
}

#[tauri::command]
fn open_template_json_cmd(path: String) -> Result<LessonTemplateDto, String> {
    open_template_json(&PathBuf::from(path))
}

#[tauri::command]
async fn save_template_cmd(
    app: tauri::AppHandle,
    template: LessonTemplateDto,
    suggested_name: String,
) -> Result<Option<String>, String> {
    let json = serde_json::to_string_pretty(&template)
        .map_err(|e| format!("failed to serialize template: {e}"))?;
    let default_name = if suggested_name.to_ascii_lowercase().ends_with(".json") {
        suggested_name
    } else {
        format!("{suggested_name}.cadl-template.json")
    };
    let picked = app
        .dialog()
        .file()
        .set_title("Save Reusable Lesson Template")
        .set_file_name(&default_name)
        .add_filter("Template JSON", &["json"])
        .blocking_save_file();
    let Some(fp) = picked else {
        return Ok(None);
    };
    let mut path = fp
        .into_path()
        .map_err(|e| format!("target path is not a local filesystem path: {e}"))?;
    if path.extension().is_none() {
        path.set_extension("json");
    }
    validate_export_extension(&path, "json")?;
    fs::write(&path, json).map_err(|e| format!("failed to write '{}': {e}", path.display()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
fn diff_dxf_pair_cmd(before_path: String, after_path: String) -> Result<SceneDiffDto, String> {
    diff_dxf_pair(&PathBuf::from(before_path), &PathBuf::from(after_path))
}

#[tauri::command]
async fn attach_screenshot_cmd(
    app: tauri::AppHandle,
    caption: Option<String>,
) -> Result<Option<StepAttachmentDto>, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Attach Step Screenshot")
        .add_filter("Images (PNG, JPEG)", &["png", "jpg", "jpeg"])
        .blocking_pick_file();
    let Some(fp) = picked else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|e| format!("selected file is not a local filesystem path: {e}"))?;
    encode_image_attachment(&path, caption).map(Some)
}

#[tauri::command]
fn load_prefs_cmd(app: tauri::AppHandle) -> DesktopPrefs {
    let Ok(path) = prefs_path(&app) else {
        return DesktopPrefs::default();
    };
    load_prefs_file(&path)
}

#[tauri::command]
fn save_prefs_cmd(app: tauri::AppHandle, prefs: DesktopPrefs) -> Result<(), String> {
    let path = prefs_path(&app)?;
    save_prefs_file(&path, &prefs)
}

#[tauri::command]
async fn confirm_discard_cmd(app: tauri::AppHandle, message: String) -> bool {
    app.dialog()
        .message(message)
        .title("Unsaved Changes")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancel)
        .blocking_show()
}

#[tauri::command]
async fn pick_folder_cmd(app: tauri::AppHandle, title: String) -> Result<Option<String>, String> {
    let picked = app.dialog().file().set_title(&title).blocking_pick_folder();
    match picked {
        Some(fp) => {
            let path = fp
                .into_path()
                .map_err(|e| format!("selected folder is not a local path: {e}"))?;
            Ok(Some(path.to_string_lossy().into_owned()))
        }
        None => Ok(None),
    }
}

#[tauri::command]
async fn pick_file_cmd(app: tauri::AppHandle, kind: String) -> Result<Option<String>, String> {
    let (title, filter_name, exts): (&str, &str, &[&str]) = match kind.as_str() {
        "dxf" => ("Select AutoCAD ASCII DXF Drawing", "DXF Drawing", &["dxf"]),
        "lesson_json" => ("Open Editable Lesson IR (JSON)", "Lesson JSON", &["json"]),
        "template_json" => (
            "Apply Reusable Lesson Template (JSON)",
            "Template JSON",
            &["json"],
        ),
        "kb_json" => ("Select Knowledge Base JSON", "Knowledge Base", &["json"]),
        "feedback_json" => ("Select Feedback Ledger JSON", "Feedback Ledger", &["json"]),
        "trace_jsonl" => (
            "Select Live Trace (events.jsonl)",
            "Trace JSONL",
            &["jsonl"],
        ),
        "exe" => ("Select accoreconsole.exe", "Executable", &["exe"]),
        "dll" => ("Select Cadl.Autocad.Core.dll", ".NET Assembly", &["dll"]),
        _ => (
            "Select AutoCAD Command Log",
            "AutoCAD Command Log",
            &["log", "txt"],
        ),
    };
    let picked = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter(filter_name, exts)
        .blocking_pick_file();
    match picked {
        Some(fp) => {
            let path = fp
                .into_path()
                .map_err(|e| format!("selected file is not a local filesystem path: {e}"))?;
            Ok(Some(path.to_string_lossy().into_owned()))
        }
        None => Ok(None),
    }
}

#[tauri::command]
async fn export_with_dialog_cmd(
    app: tauri::AppHandle,
    request: ExportDialogRequest,
) -> Result<Option<String>, String> {
    let (title, filter_name, ext) = match request.format {
        ExportFormat::Markdown => ("Export Lesson as Markdown", "Markdown", "md"),
        ExportFormat::Html => ("Export Lesson as Standalone HTML", "HTML Document", "html"),
        ExportFormat::LessonJson => ("Save Editable Lesson IR (JSON)", "JSON", "json"),
    };

    let content = match request.format {
        ExportFormat::Markdown => session::render_exports(&request.render).markdown,
        ExportFormat::Html => session::render_exports(&request.render).html,
        ExportFormat::LessonJson => serde_json::to_string_pretty(&request.render.lesson)
            .map_err(|e| format!("failed to serialize LessonDto: {e}"))?,
    };

    let default_name = if request
        .suggested_name
        .to_ascii_lowercase()
        .ends_with(&format!(".{ext}"))
    {
        request.suggested_name.clone()
    } else {
        format!("{}.{ext}", request.suggested_name)
    };

    let picked = app
        .dialog()
        .file()
        .set_title(title)
        .set_file_name(&default_name)
        .add_filter(filter_name, &[ext])
        .blocking_save_file();

    let Some(fp) = picked else {
        return Ok(None);
    };
    let mut path = fp
        .into_path()
        .map_err(|e| format!("target path is not a local filesystem path: {e}"))?;
    if path.extension().is_none() {
        path.set_extension(ext);
    }
    validate_export_extension(&path, ext)?;
    fs::write(&path, content).map_err(|e| format!("failed to write '{}': {e}", path.display()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Launches the CADLearn Tauri 2 desktop workbench.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            load_session_cmd,
            load_sample_session_cmd,
            load_plan_session_cmd,
            load_sample_plan_cmd,
            select_plan_lesson_cmd,
            load_kb_cmd,
            build_kb_cmd,
            apply_kb_feedback_cmd,
            save_kb_dialog_cmd,
            load_trace_cmd,
            qualify_bridge_cmd,
            render_exports_cmd,
            open_lesson_json_cmd,
            open_template_json_cmd,
            save_template_cmd,
            diff_dxf_pair_cmd,
            attach_screenshot_cmd,
            load_prefs_cmd,
            save_prefs_cmd,
            confirm_discard_cmd,
            pick_folder_cmd,
            pick_file_cmd,
            export_with_dialog_cmd
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        eprintln!("error while running CADLearn desktop application: {err}");
    }
}
