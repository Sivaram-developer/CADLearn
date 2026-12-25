//! Deterministic tight 2D axis-aligned bounding boxes including exact circular arc, bulge,
//! and planar ellipse extremes.
//!
//! Licensed under the Apache License, Version 2.0.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use civkit_drawing::{Boundary, Edge, Ellipse, Entity, EntityKind, Point3, Spline, Vertex};

use crate::BBox2Dto;

/// Tight 2D axis-aligned bounding box in drawing units (plan projection).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BBox2 {
    pub(crate) min_x: f64,
    pub(crate) min_y: f64,
    pub(crate) max_x: f64,
    pub(crate) max_y: f64,
}

impl BBox2 {
    pub(crate) fn from_point(x: f64, y: f64) -> Option<Self> {
        (x.is_finite() && y.is_finite()).then_some(Self {
            min_x: x,
            min_y: y,
            max_x: x,
            max_y: y,
        })
    }

    pub(crate) fn include_point(&mut self, x: f64, y: f64) {
        if !(x.is_finite() && y.is_finite()) {
            return;
        }
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
    }

    pub(crate) fn merge(a: Option<Self>, b: Option<Self>) -> Option<Self> {
        match (a, b) {
            (Some(mut acc), Some(other)) => {
                acc.include_point(other.min_x, other.min_y);
                acc.include_point(other.max_x, other.max_y);
                Some(acc)
            }
            (Some(x), None) | (None, Some(x)) => Some(x),
            (None, None) => None,
        }
    }

    pub(crate) fn into_dto(self) -> Option<BBox2Dto> {
        let dto = BBox2Dto {
            min_x: self.min_x,
            min_y: self.min_y,
            max_x: self.max_x,
            max_y: self.max_y,
        };
        dto.is_valid().then_some(dto)
    }
}

fn add_opt(acc: &mut Option<BBox2>, x: f64, y: f64) {
    if !(x.is_finite() && y.is_finite()) {
        return;
    }
    match acc {
        Some(b) => b.include_point(x, y),
        None => *acc = BBox2::from_point(x, y),
    }
}

fn wrap_rad(angle: f64) -> f64 {
    let r = angle.rem_euclid(TAU);
    if r >= TAU { 0.0 } else { r }
}

/// Exact tight bounding box for a circular arc with signed sweep `sweep_rad` (`|sweep_rad| <= TAU`).
pub(crate) fn arc_bbox(
    cx: f64,
    cy: f64,
    radius: f64,
    start_rad: f64,
    sweep_rad: f64,
) -> Option<BBox2> {
    if !(cx.is_finite()
        && cy.is_finite()
        && radius.is_finite()
        && radius >= 0.0
        && start_rad.is_finite()
        && sweep_rad.is_finite())
    {
        return None;
    }
    let abs_sweep = sweep_rad.abs().min(TAU);
    let mut b = None;
    let end_rad = start_rad + sweep_rad;
    add_opt(
        &mut b,
        cx + radius * start_rad.cos(),
        cy + radius * start_rad.sin(),
    );
    add_opt(
        &mut b,
        cx + radius * end_rad.cos(),
        cy + radius * end_rad.sin(),
    );
    for cardinal in [0.0, FRAC_PI_2, PI, 3.0 * FRAC_PI_2] {
        let rel = if sweep_rad >= 0.0 {
            wrap_rad(cardinal - start_rad)
        } else {
            wrap_rad(start_rad - cardinal)
        };
        if rel <= abs_sweep {
            add_opt(
                &mut b,
                cx + radius * cardinal.cos(),
                cy + radius * cardinal.sin(),
            );
        }
    }
    b
}

/// Adds tight bounding-box points for a bulged polyline segment from `p` to `q`.
pub(crate) fn include_bulge_segment(acc: &mut Option<BBox2>, p: (f64, f64), q: (f64, f64), b: f64) {
    add_opt(acc, p.0, p.1);
    add_opt(acc, q.0, q.1);
    if b == 0.0 || !b.is_finite() {
        return;
    }
    let dx = q.0 - p.0;
    let dy = q.1 - p.1;
    let chord = dx.hypot(dy);
    if !(chord.is_finite() && chord > 0.0) {
        return;
    }
    // Chord-offset centre formula: k = c * (1 - b^2) / (4b) along the chord's left normal.
    let mx = 0.5 * (p.0 + q.0);
    let my = 0.5 * (p.1 + q.1);
    let nx = -dy / chord;
    let ny = dx / chord;
    let k = chord * (1.0 - b * b) / (4.0 * b);
    let cx = mx + k * nx;
    let cy = my + k * ny;
    let radius = 0.25 * chord * (b.abs() + 1.0 / b.abs());
    let start_rad = (p.1 - cy).atan2(p.0 - cx);
    let sweep_rad = 4.0 * b.atan();
    *acc = BBox2::merge(*acc, arc_bbox(cx, cy, radius, start_rad, sweep_rad));
}

fn include_vertices(acc: &mut Option<BBox2>, vertices: &[Vertex], closed: bool) {
    if vertices.is_empty() {
        return;
    }
    if vertices.len() == 1 {
        add_opt(acc, vertices[0].x, vertices[0].y);
        return;
    }
    let segs = if closed {
        vertices.len()
    } else {
        vertices.len() - 1
    };
    for i in 0..segs {
        let a = vertices[i];
        let b = vertices[(i + 1) % vertices.len()];
        include_bulge_segment(acc, (a.x, a.y), (b.x, b.y), a.bulge);
    }
}

/// Computes the tight local 2D bounding box of a single entity in its stated coordinates.
/// Returns `None` for entities without directly bounded geometry (e.g. `INSERT`).
pub(crate) fn entity_local_bbox(entity: &Entity) -> Option<BBox2> {
    match &entity.kind {
        EntityKind::Line { start, end } => {
            let mut b = None;
            add_opt(&mut b, start.x, start.y);
            add_opt(&mut b, end.x, end.y);
            b
        }
        EntityKind::Circle { center, radius } => {
            if !(center.x.is_finite()
                && center.y.is_finite()
                && radius.is_finite()
                && *radius >= 0.0)
            {
                return None;
            }
            let mut b = BBox2::from_point(center.x - radius, center.y - radius)?;
            b.include_point(center.x + radius, center.y + radius);
            Some(b)
        }
        EntityKind::Arc {
            center,
            radius,
            start_deg,
            end_deg,
        } => {
            let sweep_deg =
                (end_deg.rem_euclid(360.0) - start_deg.rem_euclid(360.0)).rem_euclid(360.0);
            arc_bbox(
                center.x,
                center.y,
                *radius,
                start_deg.to_radians(),
                sweep_deg.to_radians(),
            )
        }
        EntityKind::Polyline(p) => {
            let mut b = None;
            include_vertices(&mut b, &p.vertices, p.closed);
            b
        }
        EntityKind::Text(t) => BBox2::from_point(t.point.x, t.point.y),
        EntityKind::Hatch(h) => {
            let mut b = None;
            for path in h.paths.iter() {
                match &path.boundary {
                    Boundary::Polyline { vertices, closed } => {
                        include_vertices(&mut b, vertices, *closed);
                    }
                    Boundary::Edges(edges) => {
                        for edge in edges.iter() {
                            match *edge {
                                Edge::Line { start, end } => {
                                    add_opt(&mut b, start.x, start.y);
                                    add_opt(&mut b, end.x, end.y);
                                }
                                Edge::Arc {
                                    center,
                                    radius,
                                    start_deg,
                                    end_deg,
                                    counter_clockwise,
                                } => {
                                    let mut sweep_deg = (end_deg - start_deg).rem_euclid(360.0);
                                    if sweep_deg == 0.0 && (end_deg - start_deg).abs() > 0.0 {
                                        sweep_deg = 360.0;
                                    }
                                    let (from, signed_sweep) = if counter_clockwise {
                                        (start_deg, sweep_deg)
                                    } else {
                                        (-start_deg, -sweep_deg)
                                    };
                                    b = BBox2::merge(
                                        b,
                                        arc_bbox(
                                            center.x,
                                            center.y,
                                            radius,
                                            from.to_radians(),
                                            signed_sweep.to_radians(),
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    Boundary::NotSupported { .. } => {}
                }
            }
            b
        }
        EntityKind::Dimension(d) => {
            let mut b = None;
            add_opt(&mut b, d.first_point.x, d.first_point.y);
            add_opt(&mut b, d.second_point.x, d.second_point.y);
            b
        }
        _ => None,
    }
}

/// Computes the exact tight 2D bounding box for a planar `ELLIPSE` or partial elliptical arc.
/// Returns `None` if required fields are missing, invalid, non-finite, or non-planar.
pub(crate) fn ellipse_local_bbox(e: &Ellipse, extrusion: Point3) -> Option<BBox2> {
    const PLAN_TOL: f64 = 1e-9;
    let center = e.center?;
    let major = e.major_axis?;
    let ratio = e.ratio?;
    if !(center.x.is_finite()
        && center.y.is_finite()
        && major.x.is_finite()
        && major.y.is_finite()
        && major.z.is_finite()
        && ratio.is_finite()
        && ratio > 0.0
        && ratio <= 1.0 + PLAN_TOL)
    {
        return None;
    }
    if extrusion.x.abs() > PLAN_TOL
        || extrusion.y.abs() > PLAN_TOL
        || (extrusion.z.abs() - 1.0).abs() > PLAN_TOL
        || major.z.abs() > PLAN_TOL
    {
        return None;
    }
    let major_len = major.x.hypot(major.y);
    if !(major_len.is_finite() && major_len > 0.0) {
        return None;
    }
    let ext_sign = if extrusion.z < 0.0 { -1.0 } else { 1.0 };
    let ax = major.x;
    let ay = major.y;
    let bx = -ay * ratio * ext_sign;
    let by = ax * ratio * ext_sign;

    let (start, end) = match (e.start_param, e.end_param) {
        (Some(s), Some(en)) => (s, en),
        _ => return None,
    };
    if !(start.is_finite() && end.is_finite()) {
        return None;
    }
    let eval = |t: f64| {
        let (s, c) = t.sin_cos();
        (center.x + ax * c + bx * s, center.y + ay * c + by * s)
    };
    let span = end - start;
    let is_full = span.abs() >= TAU - 1e-12;
    let sweep = span.rem_euclid(TAU);

    let mut b = None;
    let (sx, sy) = eval(start);
    add_opt(&mut b, sx, sy);
    let (ex, ey) = eval(end);
    add_opt(&mut b, ex, ey);

    let candidates = [
        by.atan2(ay),
        by.atan2(ay) + PI,
        bx.atan2(ax),
        bx.atan2(ax) + PI,
    ];
    for t in candidates {
        let inside = is_full || wrap_rad(t - start) <= sweep;
        if inside {
            let (px, py) = eval(t);
            add_opt(&mut b, px, py);
        }
    }
    b
}

/// Computes the control-point hull 2D bounding box of a `SPLINE` (not an evaluated curve bbox).
pub(crate) fn spline_control_hull_bbox(s: &Spline) -> Option<BBox2> {
    let mut b = None;
    for pt in s.control_points.iter() {
        add_opt(&mut b, pt.x, pt.y);
    }
    if b.is_none() {
        for pt in s.fit_points.iter() {
            add_opt(&mut b, pt.x, pt.y);
        }
    }
    b
}
