use std::f32::consts::{FRAC_PI_2, TAU};

use egui::Color32;

use crate::studio::artboard::StudioArtboard;
use crate::studio::brushes::{fill_polygons_styled, paint_styled_polyline};
use crate::studio::types::{PaintShape, ShapeStyle};

#[derive(Debug, Clone)]
pub struct ActiveShapeSession {
    pub kind: PaintShape,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// For Curve tool: 0 = dragging base line, 1 = bending control 1, 2 = bending control 2, 3 = live box
    pub curve_stage: u8,
    pub curve_c1: (f32, f32),
    pub curve_c2: (f32, f32),
    /// For Polygon tool: list of clicked vertices (closed when finalized)
    pub poly_pts: Vec<(f32, f32)>,
    pub poly_closed: bool,
}

impl ActiveShapeSession {
    pub fn new(kind: PaintShape, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let mid_x = (x0 + x1) * 0.5;
        let mid_y = (y0 + y1) * 0.5;
        Self {
            kind,
            x0,
            y0,
            x1,
            y1,
            curve_stage: 0,
            curve_c1: (mid_x, mid_y),
            curve_c2: (mid_x, mid_y),
            poly_pts: vec![(x0, y0), (x1, y1)],
            poly_closed: false,
        }
    }

    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        if self.kind == PaintShape::Polygon && !self.poly_pts.is_empty() {
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for &(x, y) in &self.poly_pts {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            (min_x, min_y, max_x, max_y)
        } else {
            (
                self.x0.min(self.x1),
                self.y0.min(self.y1),
                self.x0.max(self.x1),
                self.y0.max(self.y1),
            )
        }
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.x0 += dx;
        self.y0 += dy;
        self.x1 += dx;
        self.y1 += dy;
        self.curve_c1.0 += dx;
        self.curve_c1.1 += dy;
        self.curve_c2.0 += dx;
        self.curve_c2.1 += dy;
        for pt in &mut self.poly_pts {
            pt.0 += dx;
            pt.1 += dy;
        }
    }

    /// Generate outline polyline(s) and whether the shape is fillable.
    pub fn build_geometry(&self) -> (Vec<(f32, f32)>, bool) {
        let min_x = self.x0.min(self.x1);
        let min_y = self.y0.min(self.y1);
        let max_x = self.x0.max(self.x1);
        let max_y = self.y0.max(self.y1);
        let w = (max_x - min_x).max(1.0);
        let h = (max_y - min_y).max(1.0);
        let cx = min_x + w * 0.5;
        let cy = min_y + h * 0.5;
        let rx = w * 0.5;
        let ry = h * 0.5;

        match self.kind {
            PaintShape::Line => (vec![(self.x0, self.y0), (self.x1, self.y1)], false),
            PaintShape::Curve => {
                let p0 = (self.x0, self.y0);
                let p1 = self.curve_c1;
                let p2 = self.curve_c2;
                let p3 = (self.x1, self.y1);
                let steps = 40;
                let mut pts = Vec::with_capacity(steps + 1);
                for i in 0..=steps {
                    let t = i as f32 / steps as f32;
                    let u = 1.0 - t;
                    let u2 = u * u;
                    let t2 = t * t;
                    let x = u2 * u * p0.0 + 3.0 * u2 * t * p1.0 + 3.0 * u * t2 * p2.0 + t2 * t * p3.0;
                    let y = u2 * u * p0.1 + 3.0 * u2 * t * p1.1 + 3.0 * u * t2 * p2.1 + t2 * t * p3.1;
                    pts.push((x, y));
                }
                (pts, false)
            }
            PaintShape::Polygon => {
                let mut pts = self.poly_pts.clone();
                if self.poly_closed && pts.len() >= 3 {
                    pts.push(pts[0]);
                }
                (pts, self.poly_closed && self.poly_pts.len() >= 3)
            }
            PaintShape::Oval => {
                let segs = 64;
                let pts = (0..=segs)
                    .map(|i| {
                        let a = (i as f32 / segs as f32) * TAU;
                        (cx + a.cos() * rx, cy + a.sin() * ry)
                    })
                    .collect();
                (pts, true)
            }
            PaintShape::Rectangle => (
                vec![
                    (min_x, min_y),
                    (max_x, min_y),
                    (max_x, max_y),
                    (min_x, max_y),
                    (min_x, min_y),
                ],
                true,
            ),
            PaintShape::RoundedRect => {
                let r = (w.min(h) * 0.2).max(2.0);
                let corners = [
                    (max_x - r, min_y + r, -FRAC_PI_2, 0.0),
                    (max_x - r, max_y - r, 0.0, FRAC_PI_2),
                    (min_x + r, max_y - r, FRAC_PI_2, std::f32::consts::PI),
                    (min_x + r, min_y + r, std::f32::consts::PI, 3.0 * FRAC_PI_2),
                ];
                let mut pts = Vec::new();
                for (ccx, ccy, a0, a1) in corners {
                    for i in 0..=8 {
                        let a = a0 + (a1 - a0) * (i as f32 / 8.0);
                        pts.push((ccx + a.cos() * r, ccy + a.sin() * r));
                    }
                }
                if let Some(&first) = pts.first() {
                    pts.push(first);
                }
                (pts, true)
            }
            PaintShape::Triangle => (
                vec![
                    (cx, min_y),
                    (max_x, max_y),
                    (min_x, max_y),
                    (cx, min_y),
                ],
                true,
            ),
            PaintShape::RightTriangle => (
                vec![
                    (min_x, min_y),
                    (max_x, max_y),
                    (min_x, max_y),
                    (min_x, min_y),
                ],
                true,
            ),
            PaintShape::Diamond => (
                vec![
                    (cx, min_y),
                    (max_x, cy),
                    (cx, max_y),
                    (min_x, cy),
                    (cx, min_y),
                ],
                true,
            ),
            PaintShape::Pentagon => (regular_polygon(cx, cy, rx, ry, 5, -FRAC_PI_2), true),
            PaintShape::Hexagon => (regular_polygon(cx, cy, rx, ry, 6, -FRAC_PI_2), true),
            PaintShape::RightArrow => (
                vec![
                    (min_x, min_y + h * 0.28),
                    (min_x + w * 0.55, min_y + h * 0.28),
                    (min_x + w * 0.55, min_y),
                    (max_x, cy),
                    (min_x + w * 0.55, max_y),
                    (min_x + w * 0.55, min_y + h * 0.72),
                    (min_x, min_y + h * 0.72),
                    (min_x, min_y + h * 0.28),
                ],
                true,
            ),
            PaintShape::LeftArrow => (
                vec![
                    (max_x, min_y + h * 0.28),
                    (min_x + w * 0.45, min_y + h * 0.28),
                    (min_x + w * 0.45, min_y),
                    (min_x, cy),
                    (min_x + w * 0.45, max_y),
                    (min_x + w * 0.45, min_y + h * 0.72),
                    (max_x, min_y + h * 0.72),
                    (max_x, min_y + h * 0.28),
                ],
                true,
            ),
            PaintShape::UpArrow => (
                vec![
                    (min_x + w * 0.28, max_y),
                    (min_x + w * 0.28, min_y + h * 0.45),
                    (min_x, min_y + h * 0.45),
                    (cx, min_y),
                    (max_x, min_y + h * 0.45),
                    (min_x + w * 0.72, min_y + h * 0.45),
                    (min_x + w * 0.72, max_y),
                    (min_x + w * 0.28, max_y),
                ],
                true,
            ),
            PaintShape::DownArrow => (
                vec![
                    (min_x + w * 0.28, min_y),
                    (min_x + w * 0.28, min_y + h * 0.55),
                    (min_x, min_y + h * 0.55),
                    (cx, max_y),
                    (max_x, min_y + h * 0.55),
                    (min_x + w * 0.72, min_y + h * 0.55),
                    (min_x + w * 0.72, min_y),
                    (min_x + w * 0.28, min_y),
                ],
                true,
            ),
            PaintShape::FourPointStar => (star_polygon(cx, cy, rx, ry, 4, 0.36), true),
            PaintShape::FivePointStar => (star_polygon(cx, cy, rx, ry, 5, 0.40), true),
            PaintShape::SixPointStar => (star_polygon(cx, cy, rx, ry, 6, 0.52), true),
            PaintShape::RoundedCallout => {
                let bh = h * 0.76;
                let r = (w.min(bh) * 0.18).max(2.0);
                let mut pts = Vec::new();
                // Top-left -> top-right -> bottom-right
                for i in 0..=6 {
                    let a = std::f32::consts::PI + FRAC_PI_2 * (i as f32 / 6.0);
                    pts.push((min_x + r + a.cos() * r, min_y + r + a.sin() * r));
                }
                for i in 0..=6 {
                    let a = -FRAC_PI_2 + FRAC_PI_2 * (i as f32 / 6.0);
                    pts.push((max_x - r + a.cos() * r, min_y + r + a.sin() * r));
                }
                for i in 0..=6 {
                    let a = FRAC_PI_2 * (i as f32 / 6.0);
                    pts.push((max_x - r + a.cos() * r, min_y + bh - r + a.sin() * r));
                }
                // Speech tail
                pts.push((min_x + w * 0.42, min_y + bh));
                pts.push((min_x + w * 0.20, max_y));
                pts.push((min_x + w * 0.26, min_y + bh));
                // Bottom-left corner
                for i in 0..=6 {
                    let a = FRAC_PI_2 + FRAC_PI_2 * (i as f32 / 6.0);
                    pts.push((min_x + r + a.cos() * r, min_y + bh - r + a.sin() * r));
                }
                if let Some(&first) = pts.first() {
                    pts.push(first);
                }
                (pts, true)
            }
            PaintShape::OvalCallout => {
                let bcy = min_y + h * 0.40;
                let bry = h * 0.40;
                let segs = 48;
                let mut pts = Vec::new();
                for i in 0..=segs {
                    let a = (i as f32 / segs as f32) * TAU;
                    if a > 1.85 && a < 2.25 {
                        continue;
                    }
                    if a >= 2.25 && pts.last().map_or(false, |p: &(f32, f32)| p.1 < max_y - 1.0) && i == (segs as f32 * (2.25 / TAU)).ceil() as usize {
                        pts.push((min_x + w * 0.16, max_y));
                    }
                    pts.push((cx + a.cos() * rx, bcy + a.sin() * bry));
                }
                if let Some(&first) = pts.first() {
                    pts.push(first);
                }
                (pts, true)
            }
            PaintShape::CloudCallout => {
                // Scalloped 10-bump cloud outline
                let bcy = min_y + h * 0.42;
                let bry = h * 0.38;
                let bumps = 10.0_f32;
                let segs = 90;
                let pts = (0..=segs)
                    .map(|i| {
                        let t = i as f32 / segs as f32;
                        let a = t * TAU;
                        let lobe = 0.84 + 0.16 * (a * bumps).sin().abs();
                        (cx + a.cos() * rx * lobe, bcy + a.sin() * bry * lobe)
                    })
                    .collect();
                (pts, true)
            }
            PaintShape::Heart => {
                let segs = 64;
                let mut raw = Vec::with_capacity(segs + 1);
                let mut rmin_x = f32::INFINITY;
                let mut rmax_x = f32::NEG_INFINITY;
                let mut rmin_y = f32::INFINITY;
                let mut rmax_y = f32::NEG_INFINITY;
                for i in 0..=segs {
                    let t = (i as f32 / segs as f32) * TAU;
                    let hx = 16.0 * t.sin().powi(3);
                    let hy = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
                    rmin_x = rmin_x.min(hx);
                    rmax_x = rmax_x.max(hx);
                    rmin_y = rmin_y.min(hy);
                    rmax_y = rmax_y.max(hy);
                    raw.push((hx, hy));
                }
                let rw = (rmax_x - rmin_x).max(1e-3);
                let rh = (rmax_y - rmin_y).max(1e-3);
                let pts = raw
                    .into_iter()
                    .map(|(hx, hy)| (min_x + ((hx - rmin_x) / rw) * w, min_y + ((hy - rmin_y) / rh) * h))
                    .collect();
                (pts, true)
            }
            PaintShape::Lightning => (
                vec![
                    (min_x + w * 0.42, min_y),
                    (min_x + w * 0.86, min_y),
                    (min_x + w * 0.54, min_y + h * 0.42),
                    (max_x, min_y + h * 0.42),
                    (min_x + w * 0.24, max_y),
                    (min_x + w * 0.44, min_y + h * 0.56),
                    (min_x, min_y + h * 0.56),
                    (min_x + w * 0.42, min_y),
                ],
                true,
            ),
        }
    }

    pub fn commit_to_artboard(
        &self,
        ab: &mut StudioArtboard,
        outline_style: ShapeStyle,
        fill_style: ShapeStyle,
        stroke_size: u32,
        outline_color: Color32,
        fill_color: Color32,
    ) {
        let (pts, fillable) = self.build_geometry();
        if pts.len() < 2 {
            return;
        }
        ab.push_undo();
        if fillable && fill_style != ShapeStyle::None {
            fill_polygons_styled(ab, std::slice::from_ref(&pts), fill_style, fill_color);
        }
        if outline_style != ShapeStyle::None {
            paint_styled_polyline(ab, &pts, outline_style, stroke_size, outline_color);
        }
    }
}

fn regular_polygon(cx: f32, cy: f32, rx: f32, ry: f32, sides: usize, start_a: f32) -> Vec<(f32, f32)> {
    (0..=sides)
        .map(|i| {
            let a = start_a + (i as f32 / sides as f32) * TAU;
            (cx + a.cos() * rx, cy + a.sin() * ry)
        })
        .collect()
}

fn star_polygon(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    points: usize,
    inner_ratio: f32,
) -> Vec<(f32, f32)> {
    let total = points * 2;
    (0..=total)
        .map(|i| {
            let scale = if i % 2 == 0 { 1.0 } else { inner_ratio };
            let a = -FRAC_PI_2 + (i as f32 / total as f32) * TAU;
            (cx + a.cos() * rx * scale, cy + a.sin() * ry * scale)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_23_shapes_generate_valid_geometry() {
        for sh in PaintShape::ALL {
            let mut s = ActiveShapeSession::new(sh, 10.0, 10.0, 110.0, 90.0);
            if sh == PaintShape::Polygon {
                s.poly_pts = vec![(10.0, 10.0), (110.0, 20.0), (60.0, 90.0)];
                s.poly_closed = true;
            }
            let (pts, _) = s.build_geometry();
            assert!(pts.len() >= 2, "Shape {:?} produced empty geometry", sh);
        }
    }
}
