//! CADLearn Phase 2 Desktop Application (Tauri 2) library entry point.
//!
//! Exposes typed in-process commands backed by `crates/cadl-*` and native OS file dialogs.
//! File writes always go through native OS save dialogs so the frontend cannot supply arbitrary
//! filesystem write paths.

pub mod session;

use std::fs;

use serde::{Deserialize, Serialize};
use tauri_plugin_dialog::DialogExt;

use crate::session::{
    DesktopSessionPayload, LoadSessionRequest, RenderExportsRequest, RenderedExports,
    locate_sample_s01, validate_export_extension,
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

#[tauri::command]
async fn pick_file_cmd(app: tauri::AppHandle, kind: String) -> Result<Option<String>, String> {
    let (title, filter_name, exts): (&str, &str, &[&str]) = match kind.as_str() {
        "dxf" => ("Select AutoCAD ASCII DXF Drawing", "DXF Drawing", &["dxf"]),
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
            pick_file_cmd,
            export_with_dialog_cmd
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        eprintln!("error while running CADLearn desktop application: {err}");
    }
}
