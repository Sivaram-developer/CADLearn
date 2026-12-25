//! Deterministic, backend-agnostic 2D SVG preview renderer over [`GeometrySceneDto`].
//!
//! Renders verified DXF geometry into an offline, self-contained `<svg>` with CAD Y-up to
//! SVG Y-down projection and `data-handle` / `data-entity-type` attributes for interactive
//! step highlighting.

use std::f64::consts::PI;
use std::fmt::Write as _;

use cadl_analysis::{BBox2Dto, EntitySummaryDto, GeometrySceneDto, Point2Dto, UnitsStatusDto};

/// Configuration for deterministic 2D SVG rendering.
#[derive(Debug, Clone)]
pub struct SvgOptions {
    /// Viewport width in SVG pixels.
    pub width: f64,
    /// Viewport height in SVG pixels.
    pub height: f64,
    /// Inner margin around projected geometry in SVG pixels.
    pub padding: f64,
    /// Whether to draw subtle background grid lines and axes.
    pub show_grid: bool,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self {
            width: 760.0,
            height: 440.0,
            padding: 36.0,
            show_grid: true,
        }
    }
}

/// Escapes XML/HTML special characters so dynamic DXF text and metadata cannot inject markup.
#[must_use]
pub(crate) fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Renders a [`GeometrySceneDto`] to a standalone 2D `<svg>` string.
///
/// Returns `None` when the scene has no entities with finite 2D bounds.
#[must_use]
pub fn render_scene_svg(scene: &GeometrySceneDto, options: &SvgOptions) -> Option<String> {
    let bounds = compute_scene_bounds(&scene.entities)?;
    let width = options.width.max(160.0);
    let height = options.height.max(120.0);
    let pad = options
        .padding
        .clamp(8.0, (width.min(height) / 3.0).max(8.0));

    let world_w = (bounds.max_x - bounds.min_x).max(1.0);
    let world_h = (bounds.max_y - bounds.min_y).max(1.0);
    let inner_w = (width - 2.0 * pad).max(1.0);
    let inner_h = (height - 2.0 * pad).max(1.0);
    let scale = (inner_w / world_w).min(inner_h / world_h);
    let proj = Projection {
        min_x: bounds.min_x,
        max_y: bounds.max_y,
        scale,
        offset_x: pad + (inner_w - world_w * scale) * 0.5,
        offset_y: pad + (inner_h - world_h * scale) * 0.5,
    };

    let mut out = String::new();
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width:.0} {height:.0}\" class=\"cadl-svg\" role=\"img\" aria-label=\"2D DXF geometry preview\">"
    );
    let _ = writeln!(out, "<defs>");
    let _ = writeln!(
        out,
        "  <pattern id=\"cadl-hatch\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\">"
    );
    let _ = writeln!(
        out,
        "    <line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"8\" stroke=\"#0f766e\" stroke-width=\"1\" stroke-opacity=\"0.42\" />"
    );
    let _ = writeln!(out, "  </pattern>");
    let _ = writeln!(out, "</defs>");
    let _ = writeln!(
        out,
        "<rect x=\"0\" y=\"0\" width=\"{width:.0}\" height=\"{height:.0}\" fill=\"#f8fafc\" />"
    );

    if options.show_grid {
        write_grid(&mut out, width, height, pad, &bounds, &proj);
    }

    // Draw hatches first so outlines remain crisp on top.
    let _ = writeln!(out, "<g class=\"cadl-layer-hatches\">");
    for entity in &scene.entities {
        if entity.entity_type == "HATCH" {
            write_entity(&mut out, entity, &proj);
        }
    }
    let _ = writeln!(out, "</g>");

    let _ = writeln!(out, "<g class=\"cadl-layer-geometry\">");
    for entity in &scene.entities {
        if entity.entity_type != "HATCH" {
            write_entity(&mut out, entity, &proj);
        }
    }
    let _ = writeln!(out, "</g>");

    // Footer metadata bar (bounds + explicit units)
    let unit_label = format_units_label(&scene.units);
    let footer = format!(
        "Bounds: ({:.2}, {:.2}) to ({:.2}, {:.2}) | {} | {} entities",
        bounds.min_x,
        bounds.min_y,
        bounds.max_x,
        bounds.max_y,
        unit_label,
        scene.entities.len()
    );
    let _ = writeln!(
        out,
        "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"ui-monospace, SFMono-Regular, Consolas, monospace\" font-size=\"10\" fill=\"#475569\">{}</text>",
        10.0,
        height - 10.0,
        escape_xml(&footer)
    );
    let _ = writeln!(out, "</svg>");
    Some(out)
}

#[derive(Debug, Clone, Copy)]
struct Projection {
    min_x: f64,
    max_y: f64,
    scale: f64,
    offset_x: f64,
    offset_y: f64,
}

impl Projection {
    fn map(self, pt: Point2Dto) -> (f64, f64) {
        (
            self.offset_x + (pt.x - self.min_x) * self.scale,
            self.offset_y + (self.max_y - pt.y) * self.scale,
        )
    }

    fn len(self, d: f64) -> f64 {
        d * self.scale
    }
}

fn format_units_label(units: &UnitsStatusDto) -> String {
    match units {
        UnitsStatusDto::Known { unit_name, .. } => unit_name.clone(),
        UnitsStatusDto::Unknown { .. } => "units unknown".to_owned(),
        UnitsStatusDto::Conflicting {
            insunits_code,
            measurement_code,
            ..
        } => format!(
            "units conflicting ($INSUNITS={insunits_code}, $MEASUREMENT={measurement_code})"
        ),
    }
}

fn write_grid(
    out: &mut String,
    width: f64,
    height: f64,
    pad: f64,
    bounds: &BBox2Dto,
    proj: &Projection,
) {
    let _ = writeln!(
        out,
        "<g class=\"cadl-grid\" stroke=\"#e2e8f0\" stroke-width=\"1\">"
    );
    for i in 1..4 {
        let frac = f64::from(i) / 4.0;
        let x = pad + (width - 2.0 * pad) * frac;
        let y = pad + (height - 2.0 * pad) * frac;
        let _ = writeln!(
            out,
            "  <line x1=\"{x:.1}\" y1=\"{pad:.1}\" x2=\"{x:.1}\" y2=\"{:.1}\" />",
            height - pad
        );
        let _ = writeln!(
            out,
            "  <line x1=\"{pad:.1}\" y1=\"{y:.1}\" x2=\"{:.1}\" y2=\"{y:.1}\" />",
            width - pad
        );
    }
    let _ = writeln!(out, "</g>");

    // Origin crosshair if (0, 0) lies within the scene bounds.
    if bounds.min_x <= 0.0 && bounds.max_x >= 0.0 && bounds.min_y <= 0.0 && bounds.max_y >= 0.0 {
        let (ox, oy) = proj.map(Point2Dto { x: 0.0, y: 0.0 });
        let _ = writeln!(
            out,
            "<g class=\"cadl-origin\" stroke=\"#cbd5e1\" stroke-width=\"1\" stroke-dasharray=\"4 3\">"
        );
        let _ = writeln!(
            out,
            "  <line x1=\"{ox:.2}\" y1=\"{pad:.1}\" x2=\"{ox:.2}\" y2=\"{:.1}\" />",
            height - pad
        );
        let _ = writeln!(
            out,
            "  <line x1=\"{pad:.1}\" y1=\"{oy:.2}\" x2=\"{:.1}\" y2=\"{oy:.2}\" />",
            width - pad
        );
        let _ = writeln!(out, "</g>");
    }
}

fn write_entity(out: &mut String, entity: &EntitySummaryDto, proj: &Projection) {
    let handle_attr = entity
        .handle
        .as_deref()
        .map(|h| format!(" data-handle=\"{}\"", escape_xml(h)))
        .unwrap_or_default();
    let etype_esc = escape_xml(&entity.entity_type);
    let layer_esc = escape_xml(&entity.layer);
    let tooltip = escape_xml(&entity_tooltip(entity));
    let common = format!(
        "class=\"cad-entity cad-{}\"{handle_attr} data-entity-type=\"{etype_esc}\" data-layer=\"{layer_esc}\"",
        entity.entity_type.to_ascii_lowercase()
    );

    match entity.entity_type.as_str() {
        "LINE" => {
            if let (Some(s), Some(e)) = (entity.start, entity.end) {
                let (x1, y1) = proj.map(s);
                let (x2, y2) = proj.map(e);
                let _ = writeln!(
                    out,
                    "  <line {common} x1=\"{x1:.2}\" y1=\"{y1:.2}\" x2=\"{x2:.2}\" y2=\"{y2:.2}\" stroke=\"#0f172a\" stroke-width=\"1.6\" stroke-linecap=\"round\"><title>{tooltip}</title></line>"
                );
            }
        }
        "CIRCLE" => {
            if let (Some(c), Some(r)) = (entity.center, entity.radius) {
                let (cx, cy) = proj.map(c);
                let sr = proj.len(r).max(1.0);
                let _ = writeln!(
                    out,
                    "  <circle {common} cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"{sr:.2}\" fill=\"none\" stroke=\"#0369a1\" stroke-width=\"1.6\"><title>{tooltip}</title></circle>"
                );
            }
        }
        "ARC" => {
            if let (Some(c), Some(r), Some(s), Some(e)) =
                (entity.center, entity.radius, entity.start, entity.end)
            {
                let (sx, sy) = proj.map(s);
                let (ex, ey) = proj.map(e);
                let sr = proj.len(r).max(1.0);
                let a_start = (s.y - c.y).atan2(s.x - c.x);
                let a_end = (e.y - c.y).atan2(e.x - c.x);
                let sweep = (a_end - a_start).rem_euclid(2.0 * PI);
                let large_arc = i32::from(sweep > PI);
                // DXF arcs sweep CCW in Y-up, which corresponds to sweep-flag=0 in SVG Y-down.
                let _ = writeln!(
                    out,
                    "  <path {common} d=\"M {sx:.2} {sy:.2} A {sr:.2} {sr:.2} 0 {large_arc} 0 {ex:.2} {ey:.2}\" fill=\"none\" stroke=\"#0369a1\" stroke-width=\"1.6\" stroke-linecap=\"round\"><title>{tooltip}</title></path>"
                );
            }
        }
        "HATCH" => {
            // shortcut: renders HATCH via bbox_2d until EntitySummaryDto carries boundary polygons;
            // upgrade when arbitrary non-rectangular hatch contours are needed in SVG previews.
            if let Some(b) = entity.bbox_2d {
                let (x, y, w, h) = map_bbox(b, proj);
                let _ = writeln!(
                    out,
                    "  <rect {common} x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" fill=\"url(#cadl-hatch)\" stroke=\"#0f766e\" stroke-width=\"1\" stroke-dasharray=\"3 2\"><title>{tooltip}</title></rect>"
                );
            }
        }
        "LWPOLYLINE" | "POLYLINE" => {
            // shortcut: renders polyline via bbox_2d until EntitySummaryDto exposes vertex arrays;
            // upgrade when multi-segment/bulge polygon previews are needed beyond bounding outlines.
            if let Some(b) = entity.bbox_2d {
                let (x, y, w, h) = map_bbox(b, proj);
                let _ = writeln!(
                    out,
                    "  <rect {common} x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" fill=\"none\" stroke=\"#1e293b\" stroke-width=\"1.6\"><title>{tooltip}</title></rect>"
                );
            }
        }
        "DIMENSION" => {
            if let (Some(s), Some(e)) = (entity.start, entity.end) {
                let (x1, y1) = proj.map(s);
                let (x2, y2) = proj.map(e);
                let mx = (x1 + x2) * 0.5;
                let my = (y1 + y2) * 0.5 - 6.0;
                let label = entity
                    .text_value
                    .as_deref()
                    .filter(|t| !t.trim().is_empty())
                    .map(str::to_owned)
                    .or_else(|| entity.length.map(|v| format!("{v:.2}")))
                    .unwrap_or_else(|| "DIM".to_owned());
                let _ = writeln!(out, "  <g {common}><title>{tooltip}</title>");
                let _ = writeln!(
                    out,
                    "    <line x1=\"{x1:.2}\" y1=\"{y1:.2}\" x2=\"{x2:.2}\" y2=\"{y2:.2}\" stroke=\"#b45309\" stroke-width=\"1.2\" stroke-dasharray=\"4 2\" />"
                );
                let _ = writeln!(
                    out,
                    "    <circle cx=\"{x1:.2}\" cy=\"{y1:.2}\" r=\"2.2\" fill=\"#b45309\" />"
                );
                let _ = writeln!(
                    out,
                    "    <circle cx=\"{x2:.2}\" cy=\"{y2:.2}\" r=\"2.2\" fill=\"#b45309\" />"
                );
                let _ = writeln!(
                    out,
                    "    <text x=\"{mx:.2}\" y=\"{my:.2}\" text-anchor=\"middle\" font-family=\"ui-monospace, SFMono-Regular, Consolas, monospace\" font-size=\"11\" font-weight=\"600\" fill=\"#92400e\">{}</text>",
                    escape_xml(&label)
                );
                let _ = writeln!(out, "  </g>");
            }
        }
        "TEXT" | "MTEXT" => {
            if let Some(s) = entity.start {
                let (x, y) = proj.map(s);
                let txt = entity.text_value.as_deref().unwrap_or("TEXT");
                let _ = writeln!(
                    out,
                    "  <text {common} x=\"{x:.2}\" y=\"{y:.2}\" font-family=\"ui-sans-serif, system-ui, sans-serif\" font-size=\"11\" fill=\"#334155\"><title>{tooltip}</title>{}</text>",
                    escape_xml(txt)
                );
            }
        }
        "ELLIPSE" => {
            if let Some(b) = entity.bbox_2d {
                let (x, y, w, h) = map_bbox(b, proj);
                let _ = writeln!(
                    out,
                    "  <ellipse {common} cx=\"{:.2}\" cy=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"none\" stroke=\"#0369a1\" stroke-width=\"1.4\"><title>{tooltip}</title></ellipse>",
                    x + w * 0.5,
                    y + h * 0.5,
                    (w * 0.5).max(1.0),
                    (h * 0.5).max(1.0)
                );
            }
        }
        _ => {
            if let Some(b) = entity.bbox_2d {
                let (x, y, w, h) = map_bbox(b, proj);
                let _ = writeln!(
                    out,
                    "  <rect {common} x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" fill=\"none\" stroke=\"#64748b\" stroke-width=\"1\" stroke-dasharray=\"2 2\"><title>{tooltip}</title></rect>"
                );
            }
        }
    }
}

fn map_bbox(b: BBox2Dto, proj: &Projection) -> (f64, f64, f64, f64) {
    let (x1, y1) = proj.map(Point2Dto {
        x: b.min_x,
        y: b.max_y,
    });
    let (x2, y2) = proj.map(Point2Dto {
        x: b.max_x,
        y: b.min_y,
    });
    (x1, y1, (x2 - x1).max(1.0), (y2 - y1).max(1.0))
}

fn entity_tooltip(entity: &EntitySummaryDto) -> String {
    let mut parts = vec![entity.entity_type.clone()];
    if let Some(h) = &entity.handle {
        parts.push(format!("handle {h}"));
    }
    parts.push(format!("layer {}", entity.layer));
    if let Some(r) = entity.radius {
        parts.push(format!("R={r:.2}"));
    }
    if let Some(len) = entity.length {
        parts.push(format!("L={len:.2}"));
    }
    if let Some(area) = entity.area {
        parts.push(format!("A={area:.2}"));
    }
    parts.join(" | ")
}

fn compute_scene_bounds(entities: &[EntitySummaryDto]) -> Option<BBox2Dto> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut include_pt = |x: f64, y: f64| {
        if x.is_finite() && y.is_finite() {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    };

    for e in entities {
        if let Some(b) = e.bbox_2d {
            include_pt(b.min_x, b.min_y);
            include_pt(b.max_x, b.max_y);
        }
        if let Some(p) = e.start {
            include_pt(p.x, p.y);
        }
        if let Some(p) = e.end {
            include_pt(p.x, p.y);
        }
        if let Some(c) = e.center {
            if let Some(r) = e.radius.filter(|r| r.is_finite() && *r >= 0.0) {
                include_pt(c.x - r, c.y - r);
                include_pt(c.x + r, c.y + r);
            } else {
                include_pt(c.x, c.y);
            }
        }
    }

    let bbox = BBox2Dto {
        min_x,
        min_y,
        max_x,
        max_y,
    };
    bbox.is_valid().then_some(bbox)
}
