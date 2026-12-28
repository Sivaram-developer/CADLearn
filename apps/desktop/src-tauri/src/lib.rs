//! CADLearn Desktop Workbench (Tauri 2) library entry point.
//!
//! Exposes typed in-process commands backed by `crates/cadl-*` and native OS file/folder dialogs.
//! File writes always go through native OS save dialogs so the frontend cannot supply arbitrary
//! filesystem write paths.

pub mod session;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cadl_analysis::{GeometrySceneDto, SceneDiffDto};
use cadl_bridge::RuntimeQualificationDto;
use cadl_docgen::{LessonDto, LessonTemplateDto, StepAttachmentDto};
use cadl_knowledge::KnowledgeBaseDto;
use cadl_planner::{ConstructionPlanSetDto, StudentEvaluationDto};
use serde::{Deserialize, Serialize};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::session::{
    DesktopPlanPayload, DesktopPrefs, DesktopSessionPayload, DesktopTracePayload,
    LoadSessionRequest, PlanSessionRequest, RenderExportsRequest, RenderedExports,
    apply_kb_feedback_files, build_kb_dir, build_lesson_from_plan, build_plan_session,
    diff_dxf_pair, encode_image_attachment, evaluate_student_session, extract_scene_headless,
    load_kb_file, load_prefs_file, load_trace_session, locate_sample_f3, locate_sample_s01,
    open_lesson_json, open_template_json, qualify_bridge_runtime, save_prefs_file,
    serialize_kb_canonical, validate_export_extension,
};

#[derive(Default)]
struct ApprovedSets {
    files: BTreeSet<PathBuf>,
    dirs: BTreeSet<PathBuf>,
}

/// Canonicalized local paths approved via native dialogs, drag-and-drop, saved prefs, or samples.
#[derive(Default)]
struct ApprovedPaths(Mutex<ApprovedSets>);

impl ApprovedPaths {
    fn approve_file(&self, path: &Path) {
        if let Ok(canon) = fs::canonicalize(path) {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .files
                .insert(canon);
        }
    }

    fn approve_dir(&self, path: &Path) {
        if let Ok(canon) = fs::canonicalize(path) {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .dirs
                .insert(canon);
        }
    }

    fn require_file(&self, raw: &str) -> Result<PathBuf, String> {
        let canon = fs::canonicalize(Path::new(raw))
            .map_err(|_| format!("Path is not accessible or not approved: {raw}"))?;
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if guard.files.contains(&canon) {
            Ok(canon)
        } else {
            Err(format!(
                "Path was not approved via native file picker or drag-and-drop: {raw}"
            ))
        }
    }

    fn require_dir(&self, raw: &str) -> Result<PathBuf, String> {
        let canon = fs::canonicalize(Path::new(raw))
            .map_err(|_| format!("Directory is not accessible or not approved: {raw}"))?;
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if guard.dirs.contains(&canon) {
            Ok(canon)
        } else {
            Err(format!(
                "Directory was not approved via native folder picker or drag-and-drop: {raw}"
            ))
        }
    }

    fn require_file_or_in_approved_dir(&self, raw: &str) -> Result<PathBuf, String> {
        let canon = fs::canonicalize(Path::new(raw))
            .map_err(|_| format!("Path is not accessible or not approved: {raw}"))?;
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if guard.files.contains(&canon) || guard.dirs.iter().any(|d| canon.starts_with(d)) {
            Ok(canon)
        } else {
            Err(format!(
                "Path was not approved via native file picker, folder picker, or drag-and-drop: {raw}"
            ))
        }
    }
}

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
fn load_session_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    request: LoadSessionRequest,
) -> Result<DesktopSessionPayload, String> {
    let log_path = approved.require_file(&request.log_path)?;
    let dxf_path = match request
        .dxf_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(p) => Some(approved.require_file(p)?.to_string_lossy().into_owned()),
        None => None,
    };
    session::load_session(&LoadSessionRequest {
        log_path: log_path.to_string_lossy().into_owned(),
        dxf_path,
        ..request
    })
}

#[tauri::command]
fn load_sample_session_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
) -> Result<DesktopSessionPayload, String> {
    let (log, dxf) = locate_sample_s01()?;
    approved.approve_file(&log);
    approved.approve_file(&dxf);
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
fn load_plan_session_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    request: PlanSessionRequest,
) -> Result<DesktopPlanPayload, String> {
    let dxf_path = approved.require_file(&request.dxf_path)?;
    let kb_path = match request
        .kb_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(p) => Some(approved.require_file(p)?.to_string_lossy().into_owned()),
        None => None,
    };
    build_plan_session(&PlanSessionRequest {
        dxf_path: dxf_path.to_string_lossy().into_owned(),
        kb_path,
        ..request
    })
}

#[tauri::command]
fn load_sample_plan_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    sample: String,
) -> Result<DesktopPlanPayload, String> {
    let dxf = match sample.as_str() {
        "f3" => locate_sample_f3()?,
        _ => locate_sample_s01()?.1,
    };
    approved.approve_file(&dxf);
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
fn load_kb_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    path: String,
) -> Result<KnowledgeBaseDto, String> {
    let approved_path = approved.require_file(&path)?;
    load_kb_file(&approved_path)
}

#[tauri::command]
fn build_kb_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    exercises_dir: String,
    feedback_path: Option<String>,
) -> Result<KnowledgeBaseDto, String> {
    let dir = approved.require_dir(&exercises_dir)?;
    let fb = match feedback_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(p) => Some(approved.require_file_or_in_approved_dir(p)?),
        None => None,
    };
    build_kb_dir(&dir, fb.as_deref())
}

#[tauri::command]
fn apply_kb_feedback_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    kb_path: String,
    ledger_path: String,
) -> Result<KnowledgeBaseDto, String> {
    let kb = approved.require_file(&kb_path)?;
    let ledger = approved.require_file(&ledger_path)?;
    apply_kb_feedback_files(&kb, &ledger)
}

#[tauri::command]
async fn save_kb_dialog_cmd(
    app: tauri::AppHandle,
    approved: tauri::State<'_, ApprovedPaths>,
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
    approved.approve_file(&path);
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
fn load_trace_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    trace_path: String,
    at_seq: Option<u64>,
    include_events: Option<bool>,
) -> Result<DesktopTracePayload, String> {
    let path = approved.require_file(&trace_path)?;
    load_trace_session(&path, at_seq, include_events.unwrap_or(true))
}

#[tauri::command]
fn qualify_bridge_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    accore_path: String,
    dll_path: String,
) -> Result<RuntimeQualificationDto, String> {
    let accore = approved.require_file(&accore_path)?;
    let dll = approved.require_file(&dll_path)?;
    qualify_bridge_runtime(&accore, &dll)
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
fn open_lesson_json_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    path: String,
) -> Result<LessonDto, String> {
    let approved_path = approved.require_file(&path)?;
    open_lesson_json(&approved_path)
}

#[tauri::command]
fn open_template_json_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    path: String,
) -> Result<LessonTemplateDto, String> {
    let approved_path = approved.require_file(&path)?;
    open_template_json(&approved_path)
}

#[tauri::command]
async fn save_template_cmd(
    app: tauri::AppHandle,
    approved: tauri::State<'_, ApprovedPaths>,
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
    approved.approve_file(&path);
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
fn diff_dxf_pair_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    before_path: String,
    after_path: String,
) -> Result<SceneDiffDto, String> {
    let before = approved.require_file(&before_path)?;
    let after = approved.require_file(&after_path)?;
    diff_dxf_pair(&before, &after)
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
fn load_prefs_cmd(
    app: tauri::AppHandle,
    approved: tauri::State<'_, ApprovedPaths>,
) -> DesktopPrefs {
    let Ok(path) = prefs_path(&app) else {
        return DesktopPrefs::default();
    };
    let prefs = load_prefs_file(&path);
    for raw in [
        prefs.last_log_path.as_deref(),
        prefs.last_dxf_path.as_deref(),
        prefs.last_lesson_path.as_deref(),
        prefs.last_kb_path.as_deref(),
        prefs.last_trace_path.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        approved.approve_file(Path::new(raw));
    }
    prefs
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
async fn pick_folder_cmd(
    app: tauri::AppHandle,
    approved: tauri::State<'_, ApprovedPaths>,
    title: String,
) -> Result<Option<String>, String> {
    let picked = app.dialog().file().set_title(&title).blocking_pick_folder();
    match picked {
        Some(fp) => {
            let path = fp
                .into_path()
                .map_err(|e| format!("selected folder is not a local path: {e}"))?;
            approved.approve_dir(&path);
            Ok(Some(path.to_string_lossy().into_owned()))
        }
        None => Ok(None),
    }
}

#[tauri::command]
async fn pick_file_cmd(
    app: tauri::AppHandle,
    approved: tauri::State<'_, ApprovedPaths>,
    kind: String,
) -> Result<Option<String>, String> {
    let (title, filter_name, exts): (&str, &str, &[&str]) = match kind.as_str() {
        "dxf" => ("Select AutoCAD ASCII DXF Drawing", "DXF Drawing", &["dxf"]),
        "dwg" => (
            "Select AutoCAD Drawing (.dwg/.dxf)",
            "AutoCAD Drawing",
            &["dwg", "dxf"],
        ),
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
            approved.approve_file(&path);
            Ok(Some(path.to_string_lossy().into_owned()))
        }
        None => Ok(None),
    }
}

#[tauri::command]
async fn export_with_dialog_cmd(
    app: tauri::AppHandle,
    approved: tauri::State<'_, ApprovedPaths>,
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
    approved.approve_file(&path);
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn extract_scene_headless_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    accore_path: String,
    dll_path: String,
    input_path: String,
) -> Result<GeometrySceneDto, String> {
    let accore = approved.require_file(&accore_path)?;
    let dll = approved.require_file(&dll_path)?;
    let input = approved.require_file(&input_path)?;
    tauri::async_runtime::spawn_blocking(move || extract_scene_headless(&accore, &dll, &input))
        .await
        .map_err(|e| format!("background extraction task failed: {e}"))?
}

#[tauri::command]
fn evaluate_student_cmd(
    approved: tauri::State<'_, ApprovedPaths>,
    dxf_path: String,
    log_path: String,
    kb_path: Option<String>,
    allow_win1252: bool,
) -> Result<StudentEvaluationDto, String> {
    let dxf = approved.require_file(&dxf_path)?;
    let log = approved.require_file(&log_path)?;
    let kb = match kb_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => Some(approved.require_file(p)?),
        None => None,
    };
    evaluate_student_session(&dxf, &log, kb.as_deref(), allow_win1252)
}

/// Launches the CADLearn Tauri 2 desktop workbench.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .manage(ApprovedPaths::default())
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                let approved = window.state::<ApprovedPaths>();
                for path in paths {
                    if path.is_dir() {
                        approved.approve_dir(path);
                    } else {
                        approved.approve_file(path);
                    }
                }
            }
        })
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
            extract_scene_headless_cmd,
            evaluate_student_cmd,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_paths_enforce_exact_files_and_dir_containment() {
        let tmp = std::env::temp_dir().join(format!("cadl_approved_paths_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dir_a = tmp.join("exercises");
        let dir_sibling = tmp.join("exercises_evil");
        fs::create_dir_all(&dir_a).expect("create dir_a");
        fs::create_dir_all(&dir_sibling).expect("create dir_sibling");

        let file_a = dir_a.join("feedback.json");
        let file_outside = dir_sibling.join("feedback.json");
        let file_picked = tmp.join("picked.log");
        fs::write(&file_a, "{}").expect("write file_a");
        fs::write(&file_outside, "{}").expect("write file_outside");
        fs::write(&file_picked, "").expect("write file_picked");

        let approved = ApprovedPaths::default();
        assert!(
            approved
                .require_file(&file_picked.to_string_lossy())
                .is_err()
        );
        assert!(approved.require_dir(&dir_a.to_string_lossy()).is_err());

        approved.approve_file(&file_picked);
        approved.approve_dir(&dir_a);

        assert!(
            approved
                .require_file(&file_picked.to_string_lossy())
                .is_ok()
        );
        assert!(approved.require_file(&file_a.to_string_lossy()).is_err());
        assert!(approved.require_dir(&dir_a.to_string_lossy()).is_ok());
        assert!(
            approved
                .require_dir(&dir_sibling.to_string_lossy())
                .is_err()
        );
        assert!(
            approved
                .require_file_or_in_approved_dir(&file_a.to_string_lossy())
                .is_ok()
        );
        assert!(
            approved
                .require_file_or_in_approved_dir(&file_outside.to_string_lossy())
                .is_err()
        );
        let traversal = dir_a
            .join("..")
            .join("exercises_evil")
            .join("feedback.json");
        assert!(
            approved
                .require_file_or_in_approved_dir(&traversal.to_string_lossy())
                .is_err()
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
