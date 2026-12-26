//! Fast pure-Rust 2D constructive replay kernel (`sim2d`) for deterministic plan validation.
//!
//! Executes [`PlannedOpDto`] sequences strictly in memory without AutoCAD, Python, or AI.

use std::f64::consts::PI;

use cadl_analysis::{Point2Dto, VertexBulgeDto};

use crate::dto::{PlannedOpDto, PlannedOpParams};

/// One entity emitted by forward execution of a synthetic construction plan.
#[derive(Debug, Clone, PartialEq)]
pub enum SimEntity {
    /// Straight 2D line segment in WCS.
    Line {
        /// Producing operation index.
        op_index: usize,
        /// Target layer.
        layer: String,
        /// Start point in WCS.
        start: Point2Dto,
        /// End point in WCS.
        end: Point2Dto,
    },
    /// 2D lightweight polyline (straight and bulged segments) in WCS.
    Polyline {
        /// Producing operation index.
        op_index: usize,
        /// Target layer.
        layer: String,
        /// Vertices in order.
        vertices: Vec<VertexBulgeDto>,
        /// Closed loop flag.
        closed: bool,
    },
    /// Full circle in WCS.
    Circle {
        /// Producing operation index.
        op_index: usize,
        /// Target layer.
        layer: String,
        /// Center in WCS.
        center: Point2Dto,
        /// Radius.
        radius: f64,
    },
    /// Circular arc in WCS (CCW from `start_deg` to `end_deg`).
    Arc {
        /// Producing operation index.
        op_index: usize,
        /// Target layer.
        layer: String,
        /// Center in WCS.
        center: Point2Dto,
        /// Radius.
        radius: f64,
        /// Start angle in degrees.
        start_deg: f64,
        /// End angle in degrees.
        end_deg: f64,
    },
    /// Block insert anchor marker.
    Insert {
        /// Producing operation index.
        op_index: usize,
        /// Target layer.
        layer: String,
        /// Block name.
        block_name: String,
        /// Insertion point in WCS.
        position: Point2Dto,
    },
    /// Hatch boundary anchor marker.
    Hatch {
        /// Producing operation index.
        op_index: usize,
        /// Target layer.
        layer: String,
        /// Optional pattern name.
        pattern_name: Option<String>,
        /// Anchor location in WCS.
        anchor: Point2Dto,
    },
    /// Dimension anchor marker.
    Dimension {
        /// Producing operation index.
        op_index: usize,
        /// Target layer.
        layer: String,
        /// First anchor point.
        first_point: Option<Point2Dto>,
        /// Second anchor point.
        second_point: Option<Point2Dto>,
        /// Optional measured distance.
        measurement: Option<f64>,
    },
    /// Text / MText anchor marker.
    Text {
        /// Producing operation index.
        op_index: usize,
        /// Target layer.
        layer: String,
        /// Anchor position in WCS.
        position: Point2Dto,
        /// Text contents.
        value: String,
    },
}

impl SimEntity {
    /// Returns the producing operation index.
    #[must_use]
    pub fn op_index(&self) -> usize {
        match self {
            Self::Line { op_index, .. }
            | Self::Polyline { op_index, .. }
            | Self::Circle { op_index, .. }
            | Self::Arc { op_index, .. }
            | Self::Insert { op_index, .. }
            | Self::Hatch { op_index, .. }
            | Self::Dimension { op_index, .. }
            | Self::Text { op_index, .. } => *op_index,
        }
    }

    /// Returns the assigned layer name.
    #[must_use]
    pub fn layer(&self) -> &str {
        match self {
            Self::Line { layer, .. }
            | Self::Polyline { layer, .. }
            | Self::Circle { layer, .. }
            | Self::Arc { layer, .. }
            | Self::Insert { layer, .. }
            | Self::Hatch { layer, .. }
            | Self::Dimension { layer, .. }
            | Self::Text { layer, .. } => layer,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Ucs2d {
    origin: Point2Dto,
    angle_deg: f64,
}

impl Default for Ucs2d {
    fn default() -> Self {
        Self {
            origin: Point2Dto { x: 0.0, y: 0.0 },
            angle_deg: 0.0,
        }
    }
}

impl Ucs2d {
    fn to_wcs(self, p: Point2Dto) -> Point2Dto {
        let rad = self.angle_deg.to_radians();
        let (s, c) = rad.sin_cos();
        Point2Dto {
            x: self.origin.x + p.x * c - p.y * s,
            y: self.origin.y + p.x * s + p.y * c,
        }
    }

    fn angle_to_wcs(self, deg: f64) -> f64 {
        normalize_deg_360(deg + self.angle_deg)
    }
}

/// Simulates `steps` sequentially in pure Rust and returns the resulting WCS entity list.
#[must_use]
pub fn simulate_plan(steps: &[PlannedOpDto]) -> Vec<SimEntity> {
    let mut entities: Vec<SimEntity> = Vec::new();
    let mut ucs = Ucs2d::default();

    for op in steps {
        match &op.params {
            PlannedOpParams::SetUcs { origin, angle_deg } => {
                ucs = Ucs2d {
                    origin: *origin,
                    angle_deg: *angle_deg,
                };
            }
            PlannedOpParams::ResetUcsWorld => {
                ucs = Ucs2d::default();
            }
            PlannedOpParams::Line { start, end } => {
                entities.push(SimEntity::Line {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    start: ucs.to_wcs(*start),
                    end: ucs.to_wcs(*end),
                });
            }
            PlannedOpParams::Polyline { vertices, closed } => {
                let mapped = vertices
                    .iter()
                    .map(|v| {
                        let w = ucs.to_wcs(Point2Dto { x: v.x, y: v.y });
                        VertexBulgeDto {
                            x: w.x,
                            y: w.y,
                            bulge: v.bulge,
                        }
                    })
                    .collect();
                entities.push(SimEntity::Polyline {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    vertices: mapped,
                    closed: *closed,
                });
            }
            PlannedOpParams::Rectang { corner0, corner1 } => {
                let min_x = corner0.x.min(corner1.x);
                let min_y = corner0.y.min(corner1.y);
                let max_x = corner0.x.max(corner1.x);
                let max_y = corner0.y.max(corner1.y);
                let corners = [
                    Point2Dto { x: min_x, y: min_y },
                    Point2Dto { x: max_x, y: min_y },
                    Point2Dto { x: max_x, y: max_y },
                    Point2Dto { x: min_x, y: max_y },
                ]
                .into_iter()
                .map(|p| {
                    let w = ucs.to_wcs(p);
                    VertexBulgeDto {
                        x: w.x,
                        y: w.y,
                        bulge: 0.0,
                    }
                })
                .collect();
                entities.push(SimEntity::Polyline {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    vertices: corners,
                    closed: true,
                });
            }
            PlannedOpParams::Circle { center, radius } => {
                entities.push(SimEntity::Circle {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    center: ucs.to_wcs(*center),
                    radius: *radius,
                });
            }
            PlannedOpParams::Arc {
                center,
                radius,
                start_deg,
                end_deg,
            } => {
                entities.push(SimEntity::Arc {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    center: ucs.to_wcs(*center),
                    radius: *radius,
                    start_deg: ucs.angle_to_wcs(*start_deg),
                    end_deg: ucs.angle_to_wcs(*end_deg),
                });
            }
            PlannedOpParams::Offset {
                target_start,
                target_end,
                ..
            } => {
                entities.push(SimEntity::Line {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    start: ucs.to_wcs(*target_start),
                    end: ucs.to_wcs(*target_end),
                });
            }
            PlannedOpParams::Trim { kept_segments, .. } => {
                for (a, b) in kept_segments {
                    entities.push(SimEntity::Line {
                        op_index: op.op_index,
                        layer: op.layer.clone(),
                        start: ucs.to_wcs(*a),
                        end: ucs.to_wcs(*b),
                    });
                }
            }
            PlannedOpParams::Fillet {
                target_op_indices,
                radius,
                polyline_all_corners,
                arc_center,
                arc_start_deg,
                arc_end_deg,
            } => {
                if *polyline_all_corners
                    && let Some(&src_idx) = target_op_indices.first()
                    && let Some(pos) = entities.iter().position(|e| {
                        matches!(e, SimEntity::Polyline { op_index, .. } if *op_index == src_idx)
                    })
                    && let SimEntity::Polyline {
                        vertices, closed, ..
                    } = &entities[pos]
                    && *closed
                    && vertices.len() == 4
                    && let Some(rounded) = fillet_closed_rect_vertices(vertices, *radius)
                {
                    let layer = entities[pos].layer().to_owned();
                    entities[pos] = SimEntity::Polyline {
                        op_index: op.op_index,
                        layer,
                        vertices: rounded,
                        closed: true,
                    };
                } else if let (Some(c), Some(s_deg), Some(e_deg)) =
                    (arc_center, arc_start_deg, arc_end_deg)
                {
                    entities.push(SimEntity::Arc {
                        op_index: op.op_index,
                        layer: op.layer.clone(),
                        center: ucs.to_wcs(*c),
                        radius: *radius,
                        start_deg: ucs.angle_to_wcs(*s_deg),
                        end_deg: ucs.angle_to_wcs(*e_deg),
                    });
                }
            }
            PlannedOpParams::Chamfer {
                bevel_start,
                bevel_end,
                ..
            } => {
                entities.push(SimEntity::Line {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    start: ucs.to_wcs(*bevel_start),
                    end: ucs.to_wcs(*bevel_end),
                });
            }
            PlannedOpParams::Mirror {
                source_op_indices,
                axis_p1,
                axis_p2,
            } => {
                let p1 = ucs.to_wcs(*axis_p1);
                let p2 = ucs.to_wcs(*axis_p2);
                let mirrored: Vec<SimEntity> = entities
                    .iter()
                    .filter(|e| source_op_indices.contains(&e.op_index()))
                    .filter_map(|e| mirror_entity(e, op.op_index, p1, p2))
                    .collect();
                entities.extend(mirrored);
            }
            PlannedOpParams::PolarArray {
                source_op_index,
                center,
                count,
                step_deg,
            } => {
                let c = ucs.to_wcs(*center);
                let seeds: Vec<SimEntity> = entities
                    .iter()
                    .filter(|e| e.op_index() == *source_op_index)
                    .cloned()
                    .collect();
                for k in 1..*count {
                    let ang = *step_deg * (k as f64);
                    for s in &seeds {
                        if let Some(rot) = rotate_entity(s, op.op_index, c, ang) {
                            entities.push(rot);
                        }
                    }
                }
            }
            PlannedOpParams::LinearArray {
                source_op_index,
                count,
                step_vec,
            } => {
                let w_step = {
                    let a = ucs.to_wcs(Point2Dto { x: 0.0, y: 0.0 });
                    let b = ucs.to_wcs(*step_vec);
                    Point2Dto {
                        x: b.x - a.x,
                        y: b.y - a.y,
                    }
                };
                let seeds: Vec<SimEntity> = entities
                    .iter()
                    .filter(|e| e.op_index() == *source_op_index)
                    .cloned()
                    .collect();
                for k in 1..*count {
                    let dx = w_step.x * (k as f64);
                    let dy = w_step.y * (k as f64);
                    for s in &seeds {
                        entities.push(translate_entity(s, op.op_index, dx, dy));
                    }
                }
            }
            PlannedOpParams::InsertBlock {
                block_name,
                position,
                ..
            } => {
                entities.push(SimEntity::Insert {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    block_name: block_name.clone(),
                    position: ucs.to_wcs(*position),
                });
            }
            PlannedOpParams::Hatch {
                pattern_name,
                anchor,
                ..
            } => {
                entities.push(SimEntity::Hatch {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    pattern_name: pattern_name.clone(),
                    anchor: ucs.to_wcs(*anchor),
                });
            }
            PlannedOpParams::Dimension {
                first_point,
                second_point,
                measurement,
                ..
            } => {
                entities.push(SimEntity::Dimension {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    first_point: first_point.map(|p| ucs.to_wcs(p)),
                    second_point: second_point.map(|p| ucs.to_wcs(p)),
                    measurement: *measurement,
                });
            }
            PlannedOpParams::Text { position, value } => {
                entities.push(SimEntity::Text {
                    op_index: op.op_index,
                    layer: op.layer.clone(),
                    position: ucs.to_wcs(*position),
                    value: value.clone(),
                });
            }
        }
    }

    entities
}

/// Fillets all 4 corners of a closed rectangular polyline with quarter-circle tangent bulges.
fn fillet_closed_rect_vertices(verts: &[VertexBulgeDto], r: f64) -> Option<Vec<VertexBulgeDto>> {
    if verts.len() != 4 || r <= 1e-9 || !r.is_finite() {
        return None;
    }
    let mut out = Vec::with_capacity(8);
    for i in 0..4 {
        let prev = verts[(i + 3) % 4];
        let curr = verts[i];
        let next = verts[(i + 1) % 4];
        let v_in = [curr.x - prev.x, curr.y - prev.y];
        let v_out = [next.x - curr.x, next.y - curr.y];
        let len_in = (v_in[0] * v_in[0] + v_in[1] * v_in[1]).sqrt();
        let len_out = (v_out[0] * v_out[0] + v_out[1] * v_out[1]).sqrt();
        if len_in <= 2.0 * r + 1e-9 || len_out <= 2.0 * r + 1e-9 {
            return None;
        }
        let u_in = [v_in[0] / len_in, v_in[1] / len_in];
        let u_out = [v_out[0] / len_out, v_out[1] / len_out];
        let dot = u_in[0] * u_out[0] + u_in[1] * u_out[1];
        if dot.abs() > 1e-3 {
            return None;
        }
        let cross = u_in[0] * u_out[1] - u_in[1] * u_out[0];
        // Quarter-circle bulge = tan(90° / 4) = sqrt(2) - 1, signed by turn direction.
        let bulge = if cross >= 0.0 {
            (PI / 8.0).tan()
        } else {
            -(PI / 8.0).tan()
        };
        let p_in = VertexBulgeDto {
            x: curr.x - u_in[0] * r,
            y: curr.y - u_in[1] * r,
            bulge,
        };
        let p_out = VertexBulgeDto {
            x: curr.x + u_out[0] * r,
            y: curr.y + u_out[1] * r,
            bulge: 0.0,
        };
        out.push(p_in);
        out.push(p_out);
    }
    Some(out)
}

fn mirror_pt(p: Point2Dto, a: Point2Dto, b: Point2Dto) -> Option<Point2Dto> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 <= 1e-18 {
        return None;
    }
    let t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2;
    let proj_x = a.x + t * dx;
    let proj_y = a.y + t * dy;
    Some(Point2Dto {
        x: 2.0 * proj_x - p.x,
        y: 2.0 * proj_y - p.y,
    })
}

fn mirror_entity(e: &SimEntity, op_index: usize, a: Point2Dto, b: Point2Dto) -> Option<SimEntity> {
    match e {
        SimEntity::Line {
            layer, start, end, ..
        } => Some(SimEntity::Line {
            op_index,
            layer: layer.clone(),
            start: mirror_pt(*start, a, b)?,
            end: mirror_pt(*end, a, b)?,
        }),
        SimEntity::Circle {
            layer,
            center,
            radius,
            ..
        } => Some(SimEntity::Circle {
            op_index,
            layer: layer.clone(),
            center: mirror_pt(*center, a, b)?,
            radius: *radius,
        }),
        SimEntity::Arc {
            layer,
            center,
            radius,
            start_deg,
            end_deg,
            ..
        } => {
            let axis_deg = (b.y - a.y).atan2(b.x - a.x).to_degrees();
            let ns = normalize_deg_360(2.0 * axis_deg - *end_deg);
            let ne = normalize_deg_360(2.0 * axis_deg - *start_deg);
            Some(SimEntity::Arc {
                op_index,
                layer: layer.clone(),
                center: mirror_pt(*center, a, b)?,
                radius: *radius,
                start_deg: ns,
                end_deg: ne,
            })
        }
        SimEntity::Polyline {
            layer,
            vertices,
            closed,
            ..
        } => {
            let mut m = Vec::with_capacity(vertices.len());
            for v in vertices {
                let p = mirror_pt(Point2Dto { x: v.x, y: v.y }, a, b)?;
                m.push(VertexBulgeDto {
                    x: p.x,
                    y: p.y,
                    bulge: -v.bulge,
                });
            }
            Some(SimEntity::Polyline {
                op_index,
                layer: layer.clone(),
                vertices: m,
                closed: *closed,
            })
        }
        _ => None,
    }
}

fn rotate_pt(p: Point2Dto, c: Point2Dto, angle_deg: f64) -> Point2Dto {
    let rad = angle_deg.to_radians();
    let (s, cs) = rad.sin_cos();
    let dx = p.x - c.x;
    let dy = p.y - c.y;
    Point2Dto {
        x: c.x + dx * cs - dy * s,
        y: c.y + dx * s + dy * cs,
    }
}

fn rotate_entity(
    e: &SimEntity,
    op_index: usize,
    c: Point2Dto,
    angle_deg: f64,
) -> Option<SimEntity> {
    match e {
        SimEntity::Circle {
            layer,
            center,
            radius,
            ..
        } => Some(SimEntity::Circle {
            op_index,
            layer: layer.clone(),
            center: rotate_pt(*center, c, angle_deg),
            radius: *radius,
        }),
        SimEntity::Line {
            layer, start, end, ..
        } => Some(SimEntity::Line {
            op_index,
            layer: layer.clone(),
            start: rotate_pt(*start, c, angle_deg),
            end: rotate_pt(*end, c, angle_deg),
        }),
        SimEntity::Arc {
            layer,
            center,
            radius,
            start_deg,
            end_deg,
            ..
        } => Some(SimEntity::Arc {
            op_index,
            layer: layer.clone(),
            center: rotate_pt(*center, c, angle_deg),
            radius: *radius,
            start_deg: normalize_deg_360(start_deg + angle_deg),
            end_deg: normalize_deg_360(end_deg + angle_deg),
        }),
        _ => None,
    }
}

fn translate_entity(e: &SimEntity, op_index: usize, dx: f64, dy: f64) -> SimEntity {
    let shift = |p: Point2Dto| Point2Dto {
        x: p.x + dx,
        y: p.y + dy,
    };
    match e {
        SimEntity::Circle {
            layer,
            center,
            radius,
            ..
        } => SimEntity::Circle {
            op_index,
            layer: layer.clone(),
            center: shift(*center),
            radius: *radius,
        },
        SimEntity::Line {
            layer, start, end, ..
        } => SimEntity::Line {
            op_index,
            layer: layer.clone(),
            start: shift(*start),
            end: shift(*end),
        },
        SimEntity::Arc {
            layer,
            center,
            radius,
            start_deg,
            end_deg,
            ..
        } => SimEntity::Arc {
            op_index,
            layer: layer.clone(),
            center: shift(*center),
            radius: *radius,
            start_deg: *start_deg,
            end_deg: *end_deg,
        },
        SimEntity::Polyline {
            layer,
            vertices,
            closed,
            ..
        } => SimEntity::Polyline {
            op_index,
            layer: layer.clone(),
            vertices: vertices
                .iter()
                .map(|v| VertexBulgeDto {
                    x: v.x + dx,
                    y: v.y + dy,
                    bulge: v.bulge,
                })
                .collect(),
            closed: *closed,
        },
        SimEntity::Insert {
            layer,
            block_name,
            position,
            ..
        } => SimEntity::Insert {
            op_index,
            layer: layer.clone(),
            block_name: block_name.clone(),
            position: shift(*position),
        },
        SimEntity::Hatch {
            layer,
            pattern_name,
            anchor,
            ..
        } => SimEntity::Hatch {
            op_index,
            layer: layer.clone(),
            pattern_name: pattern_name.clone(),
            anchor: shift(*anchor),
        },
        SimEntity::Dimension {
            layer,
            first_point,
            second_point,
            measurement,
            ..
        } => SimEntity::Dimension {
            op_index,
            layer: layer.clone(),
            first_point: first_point.map(shift),
            second_point: second_point.map(shift),
            measurement: *measurement,
        },
        SimEntity::Text {
            layer,
            position,
            value,
            ..
        } => SimEntity::Text {
            op_index,
            layer: layer.clone(),
            position: shift(*position),
            value: value.clone(),
        },
    }
}

fn normalize_deg_360(deg: f64) -> f64 {
    let mut m = deg % 360.0;
    if m < 0.0 {
        m += 360.0;
    }
    m
}
