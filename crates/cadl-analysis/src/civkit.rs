//! CivKit DXF reader adapter implementing [`DxfAnalyzer`].
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! Keeps `civkit-drawing` and `civkit-geometry` completely internal to this module so downstream
//! crates (`cadl-reconstruct`, `cadl-docgen`, `cadl-cli`) remain backend-agnostic.

use std::collections::BTreeMap;

use cadl_ingest::IngestedDxf;
use civkit_drawing::{
    Boundary, Budget, Dimension, Drawing, Edge, Entity, EntityKind, ExtendedEntity,
    ExtendedEntityKind, Hatch, Insert, Limits, Note, Point3, Polyline, Text, Where, read_dxf_with,
};
use civkit_geometry::{
    Arc as GArc, Circle as GCircle, Point, Vertex as GVertex, WorkLimit, arc_length, circle_area,
    circle_circumference, distance, polygon_area_limited, polyline_length, region_area_limited,
};

use crate::bbox::{BBox2, ellipse_local_bbox, entity_local_bbox, spline_control_hull_bbox};
use crate::{
    AnalysisDiagnosticDto, AnalysisDiagnosticSeverity, AnalysisError, BlockSummaryDto, DxfAnalyzer,
    EntitySummaryDto, GeometrySceneDto, HatchBoundaryDto, HatchEdgeDto, HatchPathDto,
    LayerSummaryDto, Point2Dto, PolylineVertexDto, UnitsStatusDto, ValueOrigin,
    source_from_ingested,
};

const BACKEND_NAME: &str = "civkit";
const DEFAULT_MAX_VALIDITY_PAIRS: u64 = 100_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnitSystem {
    Imperial,
    Metric,
    Other,
}

/// DXF `$INSUNITS` code metadata (DXF reference specification).
fn insunits_meta(code: i16) -> Option<(&'static str, UnitSystem)> {
    let entry = match code {
        1 => ("inches", UnitSystem::Imperial),
        2 => ("feet", UnitSystem::Imperial),
        3 => ("miles", UnitSystem::Imperial),
        4 => ("millimeters", UnitSystem::Metric),
        5 => ("centimeters", UnitSystem::Metric),
        6 => ("meters", UnitSystem::Metric),
        7 => ("kilometers", UnitSystem::Metric),
        8 => ("microinches", UnitSystem::Imperial),
        9 => ("mils", UnitSystem::Imperial),
        10 => ("yards", UnitSystem::Imperial),
        11 => ("angstroms", UnitSystem::Metric),
        12 => ("nanometers", UnitSystem::Metric),
        13 => ("microns", UnitSystem::Metric),
        14 => ("decimeters", UnitSystem::Metric),
        15 => ("decameters", UnitSystem::Metric),
        16 => ("hectometers", UnitSystem::Metric),
        17 => ("gigameters", UnitSystem::Metric),
        18 => ("astronomical units", UnitSystem::Other),
        19 => ("light years", UnitSystem::Other),
        20 => ("parsecs", UnitSystem::Other),
        21 => ("US survey feet", UnitSystem::Imperial),
        22 => ("US survey inches", UnitSystem::Imperial),
        23 => ("US survey yards", UnitSystem::Imperial),
        24 => ("US survey miles", UnitSystem::Imperial),
        _ => return None,
    };
    Some(entry)
}

/// [`DxfAnalyzer`] implementation backed by the vendored Apache-2.0 `civkit-drawing` and
/// `civkit-geometry` crates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CivKitDxfAnalyzer {
    budget_bytes: usize,
    max_input_bytes: usize,
    max_validity_pairs: u64,
}

impl Default for CivKitDxfAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl CivKitDxfAnalyzer {
    /// Creates a [`CivKitDxfAnalyzer`] with CivKit's default bounded heap budget and limits.
    #[must_use]
    pub fn new() -> Self {
        Self {
            budget_bytes: Limits::DEFAULT_BUDGET_BYTES,
            max_input_bytes: Limits::DEFAULT_MAX_INPUT_BYTES,
            max_validity_pairs: DEFAULT_MAX_VALIDITY_PAIRS,
        }
    }

    /// Overrides the bounded heap allocation budget (in bytes) reserved during DXF parsing.
    #[must_use]
    pub fn with_budget_bytes(mut self, budget_bytes: usize) -> Self {
        self.budget_bytes = budget_bytes;
        self
    }

    /// Overrides the maximum accepted DXF input size (in bytes).
    #[must_use]
    pub fn with_max_input_bytes(mut self, max_input_bytes: usize) -> Self {
        self.max_input_bytes = max_input_bytes;
        self
    }
}

impl DxfAnalyzer for CivKitDxfAnalyzer {
    fn backend_name(&self) -> &'static str {
        BACKEND_NAME
    }

    fn analyze(&self, dxf: &IngestedDxf) -> Result<GeometrySceneDto, AnalysisError> {
        let limits = Limits {
            max_input_bytes: self.max_input_bytes,
            ..Limits::default()
        };
        let budget = Budget::new(self.budget_bytes);
        let drawing = read_dxf_with(dxf.raw_bytes(), &budget, &limits).map_err(|err| {
            AnalysisError::BackendFailure {
                backend: BACKEND_NAME.to_owned(),
                message: err.to_string(),
            }
        })?;

        let mut scene = GeometrySceneDto::empty(BACKEND_NAME, Some(source_from_ingested(dxf)));
        let mut diagnostics = Vec::new();

        scene.units = resolve_units(&drawing, &mut diagnostics);
        push_reader_notes(&drawing, &mut diagnostics);

        let mut layers: BTreeMap<String, LayerSummaryDto> = BTreeMap::new();
        for layer in drawing.layers() {
            let name = drawing.name(layer.name).to_owned();
            layers.insert(
                name.clone(),
                LayerSummaryDto {
                    name,
                    entity_count: 0,
                    off: Some(layer.off),
                    frozen: Some(layer.frozen),
                    color_raw: layer.color_raw.map(i32::from),
                },
            );
        }

        let mut blocks: BTreeMap<String, BlockSummaryDto> = BTreeMap::new();
        for block in drawing.blocks() {
            let name = drawing.name(block.name).to_owned();
            blocks.insert(
                name.clone(),
                BlockSummaryDto {
                    name,
                    entity_count: block.entities.len(),
                    insert_count: 0,
                },
            );
        }

        // Count nested INSERT references declared inside block definitions.
        for block in drawing.blocks() {
            for entity in block.entities.iter() {
                if let EntityKind::Insert(ins) = &entity.kind {
                    increment_block_insert(&drawing, ins, &mut blocks);
                }
            }
        }

        let mut paper_space_skipped = 0usize;
        let mut saw_spline = false;
        let mut saw_mtext = false;

        for entity in drawing.entities() {
            if entity.paper_space {
                paper_space_skipped += 1;
                continue;
            }
            let layer_name = drawing.name(entity.layer).to_owned();
            increment_layer_count(&mut layers, &layer_name);
            if let EntityKind::Insert(ins) = &entity.kind {
                increment_block_insert(&drawing, ins, &mut blocks);
            }
            scene.entities.push(convert_entity(
                &drawing,
                entity,
                layer_name,
                self.max_validity_pairs,
                &mut diagnostics,
            ));
        }

        for ext in drawing.extended_entities() {
            match ext.place {
                Where::ModelSpace => {
                    let layer_name = drawing.name(ext.layer).to_owned();
                    increment_layer_count(&mut layers, &layer_name);
                    match &ext.kind {
                        ExtendedEntityKind::Spline(_) => saw_spline = true,
                        ExtendedEntityKind::Mtext(_) => saw_mtext = true,
                        _ => {}
                    }
                    scene
                        .entities
                        .push(convert_extended_entity(ext, layer_name, &mut diagnostics));
                }
                Where::PaperSpace => {
                    paper_space_skipped += 1;
                }
                Where::Block(_) => {}
            }
        }

        if paper_space_skipped > 0 {
            diagnostics.push(AnalysisDiagnosticDto {
                severity: AnalysisDiagnosticSeverity::Info,
                code: "PAPER_SPACE_ENTITIES_SKIPPED".to_owned(),
                message: format!(
                    "Skipped {paper_space_skipped} paper-space entit{}; model-space entities only are emitted in entities[].",
                    if paper_space_skipped == 1 { "y" } else { "ies" }
                ),
            });
        }
        if saw_spline {
            diagnostics.push(AnalysisDiagnosticDto {
                severity: AnalysisDiagnosticSeverity::Info,
                code: "SPLINE_CONTROL_HULL_ONLY".to_owned(),
                message: "One or more SPLINE entities were preserved with control-point hull bbox_2d (fallback fit-point hull); NURBS curve evaluation is not performed.".to_owned(),
            });
        }
        if saw_mtext {
            diagnostics.push(AnalysisDiagnosticDto {
                severity: AnalysisDiagnosticSeverity::Info,
                code: "MTEXT_RAW_FORMATTING_RETAINED".to_owned(),
                message: "One or more MTEXT entities preserve raw DXF formatting codes verbatim in text_value.".to_owned(),
            });
        }

        // Preserve counts for every uninterpreted DXF entity; omit model-space ELLIPSE/SPLINE/MTEXT
        // already emitted via Drawing::extended_entities() so they are never double-counted.
        for &((kind_id, _layer_id, place), count) in drawing.unsupported_where() {
            let kind_name = drawing.name(kind_id);
            if matches!(place, Where::ModelSpace)
                && matches!(kind_name, "ELLIPSE" | "SPLINE" | "MTEXT")
            {
                continue;
            }
            let add = usize::try_from(count).unwrap_or(usize::MAX);
            let entry = scene
                .unsupported_entities
                .entry(kind_name.to_owned())
                .or_insert(0);
            *entry = entry.saturating_add(add);
        }

        scene.layers = layers.into_values().collect();
        scene.blocks = blocks.into_values().collect();
        scene.diagnostics = diagnostics;
        scene.validate()?;
        Ok(scene)
    }
}

fn resolve_units(
    drawing: &Drawing,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) -> UnitsStatusDto {
    let insunits = drawing.insunits();
    let measurement = drawing.measurement();

    match (insunits, measurement) {
        (None, Some(m)) => {
            diagnostics.push(AnalysisDiagnosticDto {
                severity: AnalysisDiagnosticSeverity::Warning,
                code: "UNITS_NOT_STATED".to_owned(),
                message: format!(
                    "DXF header omits $INSUNITS ($MEASUREMENT = {m}); units are reported as unknown."
                ),
            });
            UnitsStatusDto::Unknown {
                reason: format!(
                    "DXF header does not state $INSUNITS ($MEASUREMENT = {m}); units are not assumed."
                ),
            }
        }
        (None, None) => {
            diagnostics.push(AnalysisDiagnosticDto {
                severity: AnalysisDiagnosticSeverity::Warning,
                code: "UNITS_NOT_STATED".to_owned(),
                message:
                    "DXF header omits $INSUNITS and $MEASUREMENT; units are reported as unknown."
                        .to_owned(),
            });
            UnitsStatusDto::Unknown {
                reason: "DXF header does not state $INSUNITS.".to_owned(),
            }
        }
        (Some(0), _) => {
            diagnostics.push(AnalysisDiagnosticDto {
                severity: AnalysisDiagnosticSeverity::Warning,
                code: "UNITS_UNITLESS".to_owned(),
                message: "DXF header declares $INSUNITS = 0 (unitless / unspecified); units are reported as unknown.".to_owned(),
            });
            UnitsStatusDto::Unknown {
                reason: "DXF header states $INSUNITS = 0 (unitless / unspecified).".to_owned(),
            }
        }
        (Some(u), meas) => match insunits_meta(u) {
            None => {
                diagnostics.push(AnalysisDiagnosticDto {
                    severity: AnalysisDiagnosticSeverity::Warning,
                    code: "UNITS_UNRECOGNIZED_CODE".to_owned(),
                    message: format!(
                        "DXF header states unrecognized $INSUNITS code {u}; units are reported as unknown."
                    ),
                });
                UnitsStatusDto::Unknown {
                    reason: format!("Unrecognized DXF $INSUNITS code {u}."),
                }
            }
            Some((name, system)) => {
                if let Some(m) = meas
                    && ((system == UnitSystem::Imperial && m == 1)
                        || (system == UnitSystem::Metric && m == 0))
                {
                    let note = format!(
                        "$INSUNITS = {u} ({name}) conflicts with $MEASUREMENT = {m} ({}).",
                        if m == 1 { "metric" } else { "imperial" }
                    );
                    diagnostics.push(AnalysisDiagnosticDto {
                        severity: AnalysisDiagnosticSeverity::Warning,
                        code: "UNITS_HEADER_CONFLICT".to_owned(),
                        message: note.clone(),
                    });
                    return UnitsStatusDto::Conflicting {
                        insunits_code: i32::from(u),
                        measurement_code: i32::from(m),
                        note,
                    };
                }
                UnitsStatusDto::Known {
                    insunits_code: i32::from(u),
                    unit_name: name.to_owned(),
                }
            }
        },
    }
}

fn push_reader_notes(drawing: &Drawing, diagnostics: &mut Vec<AnalysisDiagnosticDto>) {
    for note in drawing.notes() {
        let (code, message) = match note {
            Note::TextNotDecoded { codepage, count } => {
                let cp = codepage.map(|id| drawing.name(id)).unwrap_or("unspecified");
                (
                    "DXF_TEXT_NOT_DECODED",
                    format!(
                        "{count} string(s) could not be decoded using code page '{cp}'; undecodable bytes were replaced with U+FFFD."
                    ),
                )
            }
            Note::HatchEdgeNotSupported { handle, edge } => (
                "HATCH_EDGE_NOT_SUPPORTED",
                format!(
                    "HATCH {} contains unsupported {edge:?} boundary edge.",
                    fmt_handle_label(*handle)
                ),
            ),
            Note::HatchNotRead { handle } => (
                "HATCH_BOUNDARY_NOT_READ",
                format!(
                    "HATCH {} boundary data could not be read.",
                    fmt_handle_label(*handle)
                ),
            ),
            Note::HatchSourceHandlesMalformed { handle } => (
                "HATCH_SOURCE_HANDLES_MALFORMED",
                format!(
                    "HATCH {} had malformed source boundary handle metadata (groups 97/330).",
                    fmt_handle_label(*handle)
                ),
            ),
            Note::SplineCountMismatch { handle } => (
                "SPLINE_COUNT_MISMATCH",
                format!(
                    "SPLINE {} declared counts (groups 72/73/74) mismatched parsed elements.",
                    fmt_handle_label(*handle)
                ),
            ),
            _ => (
                "DXF_READER_NOTE",
                "DXF reader recorded an additional non-fatal note.".to_owned(),
            ),
        };
        diagnostics.push(AnalysisDiagnosticDto {
            severity: AnalysisDiagnosticSeverity::Warning,
            code: code.to_owned(),
            message,
        });
    }
}

fn fmt_handle_label(handle: Option<u64>) -> String {
    handle.map_or_else(|| "<no handle>".to_owned(), |h| format!("handle {h:X}"))
}

fn format_handle(handle: Option<u64>) -> Option<String> {
    handle.map(|h| format!("{h:X}"))
}

fn increment_layer_count(layers: &mut BTreeMap<String, LayerSummaryDto>, name: &str) {
    let entry = layers
        .entry(name.to_owned())
        .or_insert_with(|| LayerSummaryDto {
            name: name.to_owned(),
            entity_count: 0,
            off: None,
            frozen: None,
            color_raw: None,
        });
    entry.entity_count = entry.entity_count.saturating_add(1);
}

fn increment_block_insert(
    drawing: &Drawing,
    ins: &Insert,
    blocks: &mut BTreeMap<String, BlockSummaryDto>,
) {
    let name = drawing.name(ins.block).to_owned();
    let entry = blocks
        .entry(name.clone())
        .or_insert_with(|| BlockSummaryDto {
            name,
            entity_count: 0,
            insert_count: 0,
        });
    entry.insert_count = entry.insert_count.saturating_add(1);
}

fn finite_opt(
    value: f64,
    field: &str,
    entity_type: &str,
    handle: Option<u64>,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) -> Option<f64> {
    if value.is_finite() {
        Some(value)
    } else {
        diagnostics.push(AnalysisDiagnosticDto {
            severity: AnalysisDiagnosticSeverity::Warning,
            code: "NON_FINITE_VALUE_OMITTED".to_owned(),
            message: format!(
                "Omitted non-finite {field} on {entity_type} {}.",
                fmt_handle_label(handle)
            ),
        });
        None
    }
}

fn point2_opt(
    p: Point3,
    field: &str,
    entity_type: &str,
    handle: Option<u64>,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) -> Option<Point2Dto> {
    if p.x.is_finite() && p.y.is_finite() {
        Some(Point2Dto { x: p.x, y: p.y })
    } else {
        diagnostics.push(AnalysisDiagnosticDto {
            severity: AnalysisDiagnosticSeverity::Warning,
            code: "NON_FINITE_VALUE_OMITTED".to_owned(),
            message: format!(
                "Omitted non-finite {field} on {entity_type} {}.",
                fmt_handle_label(handle)
            ),
        });
        None
    }
}

fn base_summary(
    handle: Option<u64>,
    entity_type: &str,
    layer: String,
    origin: ValueOrigin,
    bbox_2d: Option<BBox2>,
) -> EntitySummaryDto {
    EntitySummaryDto {
        handle: format_handle(handle),
        entity_type: entity_type.to_owned(),
        layer,
        origin,
        bbox_2d: bbox_2d.and_then(BBox2::into_dto),
        center: None,
        start: None,
        end: None,
        radius: None,
        length: None,
        area: None,
        text_value: None,
        block_name: None,
        closed: None,
        vertices: None,
        hatch_pattern: None,
        hatch_scale: None,
        hatch_angle_deg: None,
        hatch_solid: None,
        hatch_paths: None,
        dimension_type: None,
    }
}

fn convert_entity(
    drawing: &Drawing,
    entity: &Entity,
    layer: String,
    max_validity_pairs: u64,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) -> EntitySummaryDto {
    let entity_type = entity.kind.dxf_name();
    let handle = entity.handle;
    let origin = if matches!(entity.kind, EntityKind::Hatch(_)) {
        ValueOrigin::DerivedFromDxf
    } else {
        ValueOrigin::DxfStored
    };
    let mut dto = base_summary(
        handle,
        entity_type,
        layer,
        origin,
        entity_local_bbox(entity),
    );

    match &entity.kind {
        EntityKind::Line { start, end } => {
            dto.start = point2_opt(*start, "start", entity_type, handle, diagnostics);
            dto.end = point2_opt(*end, "end", entity_type, handle, diagnostics);
            if let (Some(_), Some(_)) = (dto.start, dto.end) {
                let dz = end.z - start.z;
                let len = if dz.is_finite() && dz != 0.0 {
                    (end.x - start.x).hypot(end.y - start.y).hypot(dz)
                } else {
                    distance(Point::new(start.x, start.y), Point::new(end.x, end.y))
                        .unwrap_or(f64::NAN)
                };
                dto.length = finite_opt(len, "length", entity_type, handle, diagnostics);
            }
        }
        EntityKind::Circle { center, radius } => {
            dto.center = point2_opt(*center, "center", entity_type, handle, diagnostics);
            let r_opt = finite_opt(*radius, "radius", entity_type, handle, diagnostics)
                .filter(|r| *r >= 0.0);
            dto.radius = r_opt;
            if let (Some(c), Some(r)) = (dto.center, r_opt) {
                let circle = GCircle::new(Point::new(c.x, c.y), r);
                if let Ok(m) = circle_circumference(&circle, None) {
                    dto.length = finite_opt(m.value, "length", entity_type, handle, diagnostics);
                }
                if let Ok(m) = circle_area(&circle, None) {
                    dto.area = finite_opt(m.value, "area", entity_type, handle, diagnostics);
                }
            }
        }
        EntityKind::Arc {
            center,
            radius,
            start_deg,
            end_deg,
        } => {
            dto.center = point2_opt(*center, "center", entity_type, handle, diagnostics);
            let r_opt = finite_opt(*radius, "radius", entity_type, handle, diagnostics)
                .filter(|r| *r >= 0.0);
            dto.radius = r_opt;
            let s_opt = finite_opt(*start_deg, "start_deg", entity_type, handle, diagnostics);
            let e_opt = finite_opt(*end_deg, "end_deg", entity_type, handle, diagnostics);
            if let (Some(c), Some(r), Some(s_deg), Some(e_deg)) = (dto.center, r_opt, s_opt, e_opt)
            {
                let (s_sin, s_cos) = s_deg.to_radians().sin_cos();
                let (e_sin, e_cos) = e_deg.to_radians().sin_cos();
                dto.start = point2_opt(
                    Point3 {
                        x: c.x + r * s_cos,
                        y: c.y + r * s_sin,
                        z: 0.0,
                    },
                    "start",
                    entity_type,
                    handle,
                    diagnostics,
                );
                dto.end = point2_opt(
                    Point3 {
                        x: c.x + r * e_cos,
                        y: c.y + r * e_sin,
                        z: 0.0,
                    },
                    "end",
                    entity_type,
                    handle,
                    diagnostics,
                );
                let sweep_deg =
                    (e_deg.rem_euclid(360.0) - s_deg.rem_euclid(360.0)).rem_euclid(360.0);
                if sweep_deg == 0.0 {
                    dto.length = Some(0.0);
                } else {
                    let arc = GArc::new(
                        Point::new(c.x, c.y),
                        r,
                        s_deg.to_radians(),
                        sweep_deg.to_radians(),
                    );
                    if let Ok(m) = arc_length(&arc, None) {
                        dto.length =
                            finite_opt(m.value, "length", entity_type, handle, diagnostics);
                    }
                }
            }
        }
        EntityKind::Polyline(poly) => {
            populate_polyline(
                poly,
                entity_type,
                handle,
                max_validity_pairs,
                &mut dto,
                diagnostics,
            );
        }
        EntityKind::Text(t) => populate_text(t, entity_type, handle, &mut dto, diagnostics),
        EntityKind::Insert(ins) => {
            dto.center = point2_opt(ins.point, "center", entity_type, handle, diagnostics);
            dto.block_name = Some(drawing.name(ins.block).to_owned());
        }
        EntityKind::Hatch(hatch) => {
            dto.hatch_pattern = Some(drawing.name(hatch.pattern).to_owned());
            dto.hatch_solid = Some(hatch.solid);
            dto.hatch_scale = hatch
                .pattern_scale
                .and_then(|v| finite_opt(v, "hatch_scale", entity_type, handle, diagnostics));
            dto.hatch_angle_deg = hatch
                .pattern_angle_deg
                .and_then(|v| finite_opt(v, "hatch_angle_deg", entity_type, handle, diagnostics));
            let paths = extract_hatch_paths(hatch);
            if !paths.is_empty() {
                dto.hatch_paths = Some(paths);
            }
            dto.area = compute_hatch_area(hatch, handle, max_validity_pairs, diagnostics);
        }
        EntityKind::Dimension(dim) => {
            populate_dimension(dim, entity_type, handle, &mut dto, diagnostics);
        }
        _ => {}
    }

    dto
}

fn populate_polyline(
    poly: &Polyline,
    entity_type: &str,
    handle: Option<u64>,
    max_validity_pairs: u64,
    dto: &mut EntitySummaryDto,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) {
    dto.closed = Some(poly.closed);
    let verts_dto: Vec<PolylineVertexDto> = poly
        .vertices
        .iter()
        .filter(|v| v.x.is_finite() && v.y.is_finite() && v.bulge.is_finite())
        .map(|v| PolylineVertexDto {
            x: v.x,
            y: v.y,
            bulge: v.bulge,
        })
        .collect();
    if verts_dto.len() == poly.vertices.len() && !verts_dto.is_empty() {
        dto.vertices = Some(verts_dto);
    }

    if let Some(first) = poly.vertices.first() {
        dto.start = point2_opt(
            Point3 {
                x: first.x,
                y: first.y,
                z: 0.0,
            },
            "start",
            entity_type,
            handle,
            diagnostics,
        );
        let last = if poly.closed {
            first
        } else {
            poly.vertices.last().unwrap_or(first)
        };
        dto.end = point2_opt(
            Point3 {
                x: last.x,
                y: last.y,
                z: 0.0,
            },
            "end",
            entity_type,
            handle,
            diagnostics,
        );
    }

    if poly.vertices.len() < 2 {
        return;
    }

    let gverts: Vec<GVertex> = poly
        .vertices
        .iter()
        .map(|v| GVertex::new(v.x, v.y, v.bulge))
        .collect();

    if let Ok(m) = polyline_length(&gverts, poly.closed, None) {
        dto.length = finite_opt(m.value, "length", entity_type, handle, diagnostics);
    }

    if poly.closed {
        let mut work = WorkLimit::new(max_validity_pairs);
        match polygon_area_limited(&gverts, None, &mut work) {
            Ok(a) => {
                dto.area = finite_opt(a.area, "area", entity_type, handle, diagnostics);
            }
            Err(err) => {
                diagnostics.push(AnalysisDiagnosticDto {
                    severity: AnalysisDiagnosticSeverity::Info,
                    code: "POLYLINE_AREA_UNAVAILABLE".to_owned(),
                    message: format!(
                        "Could not compute exact area for closed {entity_type} {}: {err}.",
                        fmt_handle_label(handle)
                    ),
                });
            }
        }
    }
}

fn populate_text(
    text: &Text,
    entity_type: &str,
    handle: Option<u64>,
    dto: &mut EntitySummaryDto,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) {
    dto.start = point2_opt(text.point, "start", entity_type, handle, diagnostics);
    dto.text_value = Some(text.value.to_string());
}

fn populate_dimension(
    dim: &Dimension,
    entity_type: &str,
    handle: Option<u64>,
    dto: &mut EntitySummaryDto,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) {
    dto.start = point2_opt(dim.first_point, "start", entity_type, handle, diagnostics);
    dto.end = point2_opt(dim.second_point, "end", entity_type, handle, diagnostics);
    dto.length = dim
        .measurement
        .and_then(|v| finite_opt(v, "length", entity_type, handle, diagnostics));
    dto.text_value = dim.text.as_deref().map(str::to_owned);
    dto.dimension_type = Some(
        match dim.dim_type & 0x07 {
            0 => "linear",
            1 => "aligned",
            2 | 5 => "angular",
            3 => "diameter",
            4 => "radius",
            6 => "ordinate",
            _ => "unknown",
        }
        .to_owned(),
    );
}

fn extract_hatch_paths(hatch: &Hatch) -> Vec<HatchPathDto> {
    let mut out = Vec::new();
    for path in hatch.paths.iter() {
        let source_handles: Vec<String> = path
            .source_handles
            .as_ref()
            .map(|hs| hs.iter().map(|h| format!("{h:X}")).collect())
            .unwrap_or_default();
        let boundary = match &path.boundary {
            Boundary::Polyline { vertices, closed } => {
                let mut vs = Vec::with_capacity(vertices.len());
                let mut all_finite = true;
                for v in vertices.iter() {
                    if v.x.is_finite() && v.y.is_finite() && v.bulge.is_finite() {
                        vs.push(PolylineVertexDto {
                            x: v.x,
                            y: v.y,
                            bulge: v.bulge,
                        });
                    } else {
                        all_finite = false;
                        break;
                    }
                }
                if !all_finite || vs.len() < 2 {
                    continue;
                }
                HatchBoundaryDto::Polyline {
                    vertices: vs,
                    closed: *closed,
                }
            }
            Boundary::Edges(edges) => {
                let mut es = Vec::with_capacity(edges.len());
                let mut all_finite = true;
                for edge in edges.iter() {
                    match *edge {
                        Edge::Line { start, end }
                            if start.x.is_finite()
                                && start.y.is_finite()
                                && end.x.is_finite()
                                && end.y.is_finite() =>
                        {
                            es.push(HatchEdgeDto::Line {
                                start: Point2Dto {
                                    x: start.x,
                                    y: start.y,
                                },
                                end: Point2Dto { x: end.x, y: end.y },
                            });
                        }
                        Edge::Arc {
                            center,
                            radius,
                            start_deg,
                            end_deg,
                            counter_clockwise,
                        } if center.x.is_finite()
                            && center.y.is_finite()
                            && radius.is_finite()
                            && radius >= 0.0
                            && start_deg.is_finite()
                            && end_deg.is_finite() =>
                        {
                            es.push(HatchEdgeDto::Arc {
                                center: Point2Dto {
                                    x: center.x,
                                    y: center.y,
                                },
                                radius,
                                start_deg,
                                end_deg,
                                counter_clockwise,
                            });
                        }
                        _ => {
                            all_finite = false;
                            break;
                        }
                    }
                }
                if !all_finite || es.is_empty() {
                    continue;
                }
                HatchBoundaryDto::Edges { edges: es }
            }
            Boundary::NotSupported { .. } => continue,
        };
        out.push(HatchPathDto {
            boundary,
            source_handles,
        });
    }
    out
}

fn compute_hatch_area(
    hatch: &Hatch,
    handle: Option<u64>,
    max_validity_pairs: u64,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) -> Option<f64> {
    if hatch.paths.is_empty() {
        return None;
    }

    let mut rings: Vec<Vec<GVertex>> = Vec::with_capacity(hatch.paths.len());
    for path in hatch.paths.iter() {
        match &path.boundary {
            Boundary::Polyline { vertices, closed } => {
                if !*closed || vertices.len() < 2 {
                    return None;
                }
                let ring: Vec<GVertex> = vertices
                    .iter()
                    .map(|v| GVertex::new(v.x, v.y, v.bulge))
                    .collect();
                rings.push(ring);
            }
            Boundary::Edges(edges) => {
                let ring = edges_to_ring(edges, handle, diagnostics)?;
                rings.push(ring);
            }
            Boundary::NotSupported { .. } => return None,
        }
    }

    let refs: Vec<&[GVertex]> = rings.iter().map(Vec::as_slice).collect();
    let mut work = WorkLimit::new(max_validity_pairs);
    match region_area_limited(&refs, None, &mut work) {
        Ok(r) => finite_opt(r.area, "area", "HATCH", handle, diagnostics),
        Err(err) => {
            diagnostics.push(AnalysisDiagnosticDto {
                severity: AnalysisDiagnosticSeverity::Info,
                code: "HATCH_AREA_UNAVAILABLE".to_owned(),
                message: format!(
                    "Could not compute exact area for HATCH {}: {err}.",
                    fmt_handle_label(handle)
                ),
            });
            None
        }
    }
}

fn edges_to_ring(
    edges: &[Edge],
    handle: Option<u64>,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) -> Option<Vec<GVertex>> {
    if edges.is_empty() {
        return None;
    }
    let mut ring = Vec::with_capacity(edges.len());
    for edge in edges {
        match *edge {
            Edge::Line { start, end } => {
                if !(start.x.is_finite()
                    && start.y.is_finite()
                    && end.x.is_finite()
                    && end.y.is_finite())
                {
                    diagnostics.push(AnalysisDiagnosticDto {
                        severity: AnalysisDiagnosticSeverity::Warning,
                        code: "NON_FINITE_VALUE_OMITTED".to_owned(),
                        message: format!(
                            "Omitted HATCH {} area due to non-finite line edge.",
                            fmt_handle_label(handle)
                        ),
                    });
                    return None;
                }
                ring.push(GVertex::straight(start.x, start.y));
            }
            Edge::Arc {
                center,
                radius,
                start_deg,
                end_deg,
                counter_clockwise,
            } => {
                let mut sweep = (end_deg - start_deg).rem_euclid(360.0);
                if sweep == 0.0 && (end_deg - start_deg).abs() > 0.0 {
                    sweep = 360.0;
                }
                let (from, turn) = if counter_clockwise {
                    (start_deg, 1.0)
                } else {
                    (-start_deg, -1.0)
                };
                let b = turn * (sweep.to_radians() / 8.0).tan();
                let at = |deg: f64| {
                    let (s, c) = deg.to_radians().sin_cos();
                    (center.x + radius * c, center.y + radius * s)
                };
                let p0 = at(from);
                let pm = at(from + turn * sweep / 2.0);
                if !(p0.0.is_finite()
                    && p0.1.is_finite()
                    && pm.0.is_finite()
                    && pm.1.is_finite()
                    && b.is_finite())
                {
                    diagnostics.push(AnalysisDiagnosticDto {
                        severity: AnalysisDiagnosticSeverity::Warning,
                        code: "NON_FINITE_VALUE_OMITTED".to_owned(),
                        message: format!(
                            "Omitted HATCH {} area due to non-finite arc edge.",
                            fmt_handle_label(handle)
                        ),
                    });
                    return None;
                }
                // Split into two half-arcs so full 360° edges stay well-conditioned.
                ring.push(GVertex::new(p0.0, p0.1, b));
                ring.push(GVertex::new(pm.0, pm.1, b));
            }
        }
    }
    (ring.len() >= 2).then_some(ring)
}

fn convert_extended_entity(
    ext: &ExtendedEntity,
    layer: String,
    diagnostics: &mut Vec<AnalysisDiagnosticDto>,
) -> EntitySummaryDto {
    let handle = ext.handle;
    match &ext.kind {
        ExtendedEntityKind::Ellipse(ellipse) => {
            let mut dto = base_summary(
                handle,
                "ELLIPSE",
                layer,
                ValueOrigin::DxfStored,
                ellipse_local_bbox(ellipse, ext.extrusion),
            );
            dto.center = ellipse
                .center
                .and_then(|c| point2_opt(c, "center", "ELLIPSE", handle, diagnostics));
            dto
        }
        ExtendedEntityKind::Spline(spline) => base_summary(
            handle,
            "SPLINE",
            layer,
            ValueOrigin::DxfStored,
            spline_control_hull_bbox(spline),
        ),
        ExtendedEntityKind::Mtext(mtext) => {
            let pt = mtext
                .point
                .and_then(|p| point2_opt(p, "start", "MTEXT", handle, diagnostics));
            let bbox = pt.and_then(|p| BBox2::from_point(p.x, p.y));
            let mut dto = base_summary(handle, "MTEXT", layer, ValueOrigin::DxfStored, bbox);
            dto.start = pt;
            dto.text_value = mtext.value.as_deref().map(str::to_owned);
            dto
        }
        _ => base_summary(handle, "UNKNOWN", layer, ValueOrigin::Unavailable, None),
    }
}
