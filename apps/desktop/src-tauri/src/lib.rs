//! CADLearn Phase 2 Desktop Application (Tauri 2) library entry point.
//!
//! Exposes typed in-process commands backed by `crates/cadl-*` and native OS file dialogs.
//! File writes always go through native OS save dialogs so the frontend cannot supply arbitrary
//! filesystem write paths.

pub mod session;

use std::fs;
use std::path::PathBuf;

use cadl_analysis::SceneDiffDto;
use cadl_docgen::{LessonDto, LessonTemplateDto, StepAttachmentDto};
use serde::{Deserialize, Serialize};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::session::{
    DesktopPrefs, DesktopSessionPayload, LoadSessionRequest, RenderExportsRequest, RenderedExports,
    diff_dxf_pair, encode_image_attachment, load_prefs_file, locate_sample_s01, open_lesson_json,
    open_template_json, save_prefs_file, validate_export_extension,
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
async fn pick_file_cmd(app: tauri::AppHandle, kind: String) -> Result<Option<String>, String> {
    let (title, filter_name, exts): (&str, &str, &[&str]) = match kind.as_str() {
        "dxf" => ("Select AutoCAD ASCII DXF Drawing", "DXF Drawing", &["dxf"]),
        "lesson_json" => ("Open Editable Lesson IR (JSON)", "Lesson JSON", &["json"]),
        "template_json" => (
            "Apply Reusable Lesson Template (JSON)",
            "Template JSON",
            &["json"],
        ),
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

/// Launches the CADLearn Tauri 2 desktop application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            load_session_cmd,
            load_sample_session_cmd,
            render_exports_cmd,
            open_lesson_json_cmd,
            open_template_json_cmd,
            save_template_cmd,
            diff_dxf_pair_cmd,
            attach_screenshot_cmd,
            load_prefs_cmd,
            save_prefs_cmd,
            confirm_discard_cmd,
            pick_file_cmd,
            export_with_dialog_cmd
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        eprintln!("error while running CADLearn desktop application: {err}");
    }
}
