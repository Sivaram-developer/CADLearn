//! Pure, headless desktop session service calling the `crates/cadl-*` engine directly in-process.
//!
//! Kept independent of the Tauri window runtime so all session loading, non-destructive command
//! filtering, and Markdown/HTML/SVG export logic can be verified by standard `cargo test`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use cadl_analysis::{CivKitDxfAnalyzer, DxfAnalyzer, GeometrySceneDto};
use cadl_docgen::{
    HtmlOptions, LessonBuildOptions, LessonDto, MarkdownOptions, SvgOptions, build_lesson,
    render_html, render_markdown, render_scene_svg,
};
use cadl_ingest::{IngestOptions, ingest_dxf_file, ingest_log_file};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_ingested_log};
use cadl_reconstruct::{ReconstructOptions, reconstruct_process};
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

/// Complete desktop session payload returned to the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopSessionPayload {
    /// Resolved path of the loaded `.LOG` file.
    pub log_path: String,
    /// Resolved path of the optional paired `.DXF` file.
    pub dxf_path: Option<String>,
    /// Editable Lesson IR (`cadl.docgen.lesson` `1.0.0`).
    pub lesson: LessonDto,
    /// Optional verified DXF geometry scene (`cadl.analysis.geometry_scene` `1.0.0`).
    pub scene: Option<GeometrySceneDto>,
    /// Optional standalone 2D SVG rendering of `scene`.
    pub scene_svg: Option<String>,
    /// Maps `step_id` -> correlated DXF entity handles for interactive SVG highlighting.
    pub step_handles: BTreeMap<String, Vec<String>>,
    /// Lossless raw `.LOG` transcript lines for provenance inspection.
    pub raw_lines: Vec<RawLineView>,
    /// Sorted unique canonical command names observed in this session.
    pub observed_commands: Vec<String>,
    /// Default navigation/housekeeping commands filtered when `use_default_filter` is true.
    pub default_filtered_commands: Vec<String>,
}

/// Request payload for rendering instructor-edited lessons to Markdown and standalone HTML.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderExportsRequest {
    /// Current instructor-edited [`LessonDto`].
    pub lesson: LessonDto,
    /// Optional [`GeometrySceneDto`] to embed as 2D SVG in standalone HTML.
    pub scene: Option<GeometrySceneDto>,
    /// Show `[Observed]` / `[Geometry]` / `[Inferred]` / `[Unknown]` badges.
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
    for step in &process.steps {
        let handles: Vec<String> = step
            .geometry_matches
            .iter()
            .filter_map(|m| m.entity_handle.clone())
            .collect();
        if !handles.is_empty() {
            step_handles.insert(step.step_id.clone(), handles);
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
        step_handles,
        raw_lines,
        observed_commands: cmd_set.into_iter().collect(),
        default_filtered_commands,
    })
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
}
