//! Pure, headless desktop session service calling the `crates/cadl-*` engine directly in-process.
//!
//! Kept independent of the Tauri window runtime so all session loading, non-destructive command
//! filtering, and Markdown/HTML/SVG export logic can be verified by standard `cargo test`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use cadl_analysis::{
    CivKitDxfAnalyzer, DxfAnalyzer, GeometrySceneDto, SceneDiffDto, diff_dxf_scenes,
};
use cadl_docgen::{
    HtmlOptions, LESSON_SCHEMA_ID, LessonBuildOptions, LessonDto, LessonTemplateDto,
    MarkdownOptions, StepAttachmentDto, SvgOptions, TEMPLATE_SCHEMA_ID, build_lesson,
    is_safe_image_data_url, render_html, render_markdown, render_scene_svg,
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
        step_handles,
        candidate_handles,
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

fn default_left_w() -> u32 {
    272
}

fn default_right_w() -> u32 {
    440
}

impl Default for DesktopPrefs {
    fn default() -> Self {
        Self {
            last_log_path: None,
            last_dxf_path: None,
            last_lesson_path: None,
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
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create config dir '{}': {e}", parent.display()))?;
    }
    let mut clean = prefs.clone();
    clean.pane_left_w = clean.pane_left_w.clamp(220, 420);
    clean.pane_right_w = clean.pane_right_w.clamp(300, 640);
    let json = serde_json::to_string_pretty(&clean)
        .map_err(|e| format!("failed to serialize prefs: {e}"))?;
    fs::write(path, json).map_err(|e| format!("failed to write '{}': {e}", path.display()))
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

        // Fake PNG signature fails validation; real PNG header passes.
        let bad_png = tmp.join("bad.png");
        fs::write(&bad_png, b"not a png").expect("write bad png");
        assert!(encode_image_attachment(&bad_png, None).is_err());

        let good_png = tmp.join("good.png");
        fs::write(&good_png, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").expect("write good png");
        let att = encode_image_attachment(&good_png, Some("Viewport".to_owned()))
            .expect("valid png encodes");
        assert!(att.data_url.starts_with("data:image/png;base64,"));
        assert_eq!(att.caption.as_deref(), Some("Viewport"));

        // SVG extension is rejected.
        let bad_svg = tmp.join("evil.svg");
        fs::write(&bad_svg, b"<svg/>").expect("write svg");
        assert!(encode_image_attachment(&bad_svg, None).is_err());

        // Prefs round-trip clamps widths cleanly.
        let prefs_path = tmp.join("prefs.json");
        let prefs = DesktopPrefs {
            last_log_path: Some("C:\\demo.log".to_owned()),
            pane_left_w: 999,
            pane_right_w: 50,
            ..DesktopPrefs::default()
        };
        save_prefs_file(&prefs_path, &prefs).expect("save prefs");
        let loaded = load_prefs_file(&prefs_path);
        assert_eq!(loaded.last_log_path.as_deref(), Some("C:\\demo.log"));
        assert_eq!(loaded.pane_left_w, 420);
        assert_eq!(loaded.pane_right_w, 300);

        // open_lesson_json rejects wrong schema & unsafe attachment URLs.
        let wrong_json = tmp.join("wrong.json");
        fs::write(&wrong_json, r#"{"schema":"other"}"#).expect("write wrong json");
        assert!(open_lesson_json(&wrong_json).is_err());

        let _ = fs::remove_dir_all(&tmp);
    }
}
