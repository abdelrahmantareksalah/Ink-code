use egui::Color32;

use crate::studio::artboard::StudioArtboard;
use crate::studio::types::{BrushKind, ShapeStyle};

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

#[inline]
fn noise_01(x: i32, y: i32, seed: u32) -> f32 {
    let h = hash_u32((x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ seed);
    (h & 0xFFFF) as f32 / 65535.0
}

/// Paint a single brush stroke segment `(x0, y0) -> (x1, y1)` using any of the 9 MS Paint brushes.
/// `stroke_distance` is cumulative pixel distance along the current drag (used by Oil & Watercolor depletion).
#[allow(clippy::too_many_arguments)]
pub fn paint_brush_stroke(
    ab: &mut StudioArtboard,
    kind: BrushKind,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    size: u32,
    color: Color32,
    stroke_distance: f32,
    spray_seed: u32,
) {
    let base_sz = size.max(1) as f32;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let dist = dx.hypot(dy);

    match kind {
        BrushKind::Brush => {
            let steps = (dist / (base_sz * 0.25).max(0.8)).ceil().max(1.0) as i32;
            let r = (base_sz * 0.55).max(0.75);
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let cx = x0 + dx * t;
                let cy = y0 + dy * t;
                stamp_soft_disk(ab, cx, cy, r, color, 1.0, 0.85);
            }
        }
        BrushKind::Calligraphy1 => {
            // 45° '/' slanted flat nib
            let steps = (dist / 0.8).ceil().max(1.0) as i32;
            let half_len = (base_sz * 0.85).max(2.0);
            let thick = (base_sz * 0.25).max(1.0);
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                stamp_angled_nib(ab, x0 + dx * t, y0 + dy * t, half_len, thick, -0.785398, color, 1.0);
            }
        }
        BrushKind::Calligraphy2 => {
            // -45° '\' slanted flat nib
            let steps = (dist / 0.8).ceil().max(1.0) as i32;
            let half_len = (base_sz * 0.85).max(2.0);
            let thick = (base_sz * 0.25).max(1.0);
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                stamp_angled_nib(ab, x0 + dx * t, y0 + dy * t, half_len, thick, 0.785398, color, 1.0);
            }
        }
        BrushKind::Airbrush => {
            // Soft scatter spray — works both when holding still and while dragging!
            let radius = (base_sz * 1.8).max(6.0);
            let steps = (dist / (radius * 0.45).max(2.0)).ceil().max(1.0) as i32;
            let dots_per_step = ((radius * radius * 0.14) as u32).clamp(12, 95);
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let cx = x0 + dx * t;
                let cy = y0 + dy * t;
                for d in 0..dots_per_step {
                    let h1 = hash_u32(spray_seed.wrapping_add(d * 7919 + (s as u32) * 104_729));
                    let h2 = hash_u32(h1.wrapping_mul(2_654_435_761));
                    let ang = (h1 as f32 / u32::MAX as f32) * std::f32::consts::TAU;
                    // Radial distribution denser near center
                    let u = (h2 as f32 / u32::MAX as f32).sqrt() * radius;
                    let px = (cx + ang.cos() * u).round() as i32;
                    let py = (cy + ang.sin() * u).round() as i32;
                    let alpha = (1.0 - (u / radius) * 0.65) * 0.55;
                    ab.blend_pixel(px, py, color, alpha);
                }
            }
        }
        BrushKind::Oil => {
            // Thick bristled oil brush that gradually depletes over ~650px
            let steps = (dist / 1.0).ceil().max(1.0) as i32;
            let r = (base_sz * 0.85).max(2.5);
            let dir_ang = if dist > 0.1 { dy.atan2(dx) } else { 0.0 };
            let nx = -dir_ang.sin();
            let ny = dir_ang.cos();
            let bristles = ((r * 2.0) as i32).clamp(5, 22);

            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let cx = x0 + dx * t;
                let cy = y0 + dy * t;
                let cur_d = stroke_distance + dist * t;
                let paint_left = (1.0 - cur_d / (650.0 + base_sz * 40.0)).clamp(0.08, 1.0);
                for b in 0..bristles {
                    let frac = (b as f32 / (bristles - 1).max(1) as f32) * 2.0 - 1.0;
                    let offset = frac * r;
                    let bx = (cx + nx * offset).round() as i32;
                    let by = (cy + ny * offset).round() as i32;
                    let bristle_var = 0.55 + 0.45 * noise_01(b, 17, 991);
                    let edge_fade = 1.0 - frac.abs() * 0.35;
                    let a = (paint_left * bristle_var * edge_fade).clamp(0.05, 0.92);
                    if noise_01(bx, by, 77) < a + 0.25 {
                        ab.blend_pixel(bx, by, color, a);
                        ab.blend_pixel(bx + 1, by, color, a * 0.55);
                    }
                }
            }
        }
        BrushKind::Crayon => {
            // Waxy grain paper-tooth texture
            let steps = (dist / (base_sz * 0.22).max(0.8)).ceil().max(1.0) as i32;
            let r = (base_sz * 0.75).max(2.0);
            let ri = r.ceil() as i32;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let cx = (x0 + dx * t).round() as i32;
                let cy = (y0 + dy * t).round() as i32;
                for oy in -ri..=ri {
                    for ox in -ri..=ri {
                        let d2 = (ox * ox + oy * oy) as f32;
                        if d2 <= r * r {
                            let px = cx + ox;
                            let py = cy + oy;
                            let tooth = noise_01(px, py, 31337);
                            let radial = 1.0 - (d2.sqrt() / r) * 0.45;
                            if tooth < radial * 0.72 {
                                ab.blend_pixel(px, py, color, 0.78 * radial);
                            }
                        }
                    }
                }
            }
        }
        BrushKind::Marker => {
            // Translucent flat chisel marker that darkens softly on overlap
            let steps = (dist / 1.0).ceil().max(1.0) as i32;
            let half_len = (base_sz * 0.9).max(3.0);
            let thick = (base_sz * 0.45).max(2.0);
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                stamp_angled_nib(ab, x0 + dx * t, y0 + dy * t, half_len, thick, -0.52, color, 0.22);
            }
        }
        BrushKind::NaturalPencil => {
            // Fine graphite pencil with soft paper grain
            let steps = (dist / 0.75).ceil().max(1.0) as i32;
            let r = (base_sz * 0.42).max(1.0);
            let ri = r.ceil() as i32;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let cx = (x0 + dx * t).round() as i32;
                let cy = (y0 + dy * t).round() as i32;
                for oy in -ri..=ri {
                    for ox in -ri..=ri {
                        let d = ((ox * ox + oy * oy) as f32).sqrt();
                        if d <= r {
                            let px = cx + ox;
                            let py = cy + oy;
                            let grain = noise_01(px, py, 5519);
                            if grain > 0.28 {
                                let a = (1.0 - d / (r + 0.5)) * 0.48 * grain;
                                ab.blend_pixel(px, py, color, a);
                            }
                        }
                    }
                }
            }
        }
        BrushKind::Watercolor => {
            // Translucent soft wash with slight darker edge pooling
            let steps = (dist / (base_sz * 0.3).max(1.2)).ceil().max(1.0) as i32;
            let r = (base_sz * 0.95).max(3.0);
            let ri = r.ceil() as i32;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let cx = x0 + dx * t;
                let cy = y0 + dy * t;
                let cur_d = stroke_distance + dist * t;
                let fade = (1.0 - cur_d / (900.0 + base_sz * 50.0)).clamp(0.15, 1.0);
                let icx = cx.round() as i32;
                let icy = cy.round() as i32;
                for oy in -ri..=ri {
                    for ox in -ri..=ri {
                        let px = icx + ox;
                        let py = icy + oy;
                        let d = ((px as f32 - cx).hypot(py as f32 - cy)) / r;
                        if d <= 1.0 {
                            let edge_ring = if d > 0.78 { 1.35 } else { 0.85 };
                            let jitter = 0.75 + 0.25 * noise_01(px, py, 8821);
                            let a = (0.14 * fade * edge_ring * jitter).clamp(0.02, 0.35);
                            ab.blend_pixel(px, py, color, a);
                        }
                    }
                }
            }
        }
    }

    ab.mark_dirty();
}

fn stamp_soft_disk(
    ab: &mut StudioArtboard,
    cx: f32,
    cy: f32,
    radius: f32,
    color: Color32,
    alpha: f32,
    hardness: f32,
) {
    let ri = (radius + 1.0).ceil() as i32;
    let icx = cx.round() as i32;
    let icy = cy.round() as i32;
    for oy in -ri..=ri {
        for ox in -ri..=ri {
            let px = icx + ox;
            let py = icy + oy;
            let d = (px as f32 - cx).hypot(py as f32 - cy);
            if d <= radius {
                let edge = if d > radius * hardness {
                    1.0 - (d - radius * hardness) / ((1.0 - hardness).max(0.05) * radius)
                } else {
                    1.0
                };
                ab.blend_pixel(px, py, color, (alpha * edge).clamp(0.0, 1.0));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stamp_angled_nib(
    ab: &mut StudioArtboard,
    cx: f32,
    cy: f32,
    half_len: f32,
    thick: f32,
    angle: f32,
    color: Color32,
    alpha: f32,
) {
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let bound = (half_len + thick).ceil() as i32;
    let icx = cx.round() as i32;
    let icy = cy.round() as i32;
    for oy in -bound..=bound {
        for ox in -bound..=bound {
            let px = icx + ox;
            let py = icy + oy;
            let rx = px as f32 - cx;
            let ry = py as f32 - cy;
            let u = rx * cos_a + ry * sin_a;
            let v = -rx * sin_a + ry * cos_a;
            if u.abs() <= half_len && v.abs() <= thick * 0.5 {
                ab.blend_pixel(px, py, color, alpha);
            }
        }
    }
}

/// Draw a styled outline polyline for MS Paint shapes using the chosen `ShapeStyle`.
#[allow(dead_code)]
pub fn paint_styled_polyline(
    ab: &mut StudioArtboard,
    points: &[(f32, f32)],
    style: ShapeStyle,
    size: u32,
    color: Color32,
) {
    if style == ShapeStyle::None || points.len() < 2 {
        return;
    }
    let kind = match style {
        ShapeStyle::None => return,
        ShapeStyle::Solid => BrushKind::Brush,
        ShapeStyle::Crayon => BrushKind::Crayon,
        ShapeStyle::Marker => BrushKind::Marker,
        ShapeStyle::Oil => BrushKind::Oil,
        ShapeStyle::NaturalPencil => BrushKind::NaturalPencil,
        ShapeStyle::Watercolor => BrushKind::Watercolor,
    };
    let mut dist_acc = 0.0_f32;
    for w in points.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        paint_brush_stroke(ab, kind, x0, y0, x1, y1, size, color, dist_acc, 42);
        dist_acc += (x1 - x0).hypot(y1 - y0);
    }
}

/// Scanline even-odd polygon rasterizer (handles multiple sub-polygons & glyph holes cleanly!).
#[allow(dead_code)]
pub fn fill_polygons_styled(
    ab: &mut StudioArtboard,
    polygons: &[Vec<(f32, f32)>],
    style: ShapeStyle,
    color: Color32,
) {
    if style == ShapeStyle::None || polygons.is_empty() {
        return;
    }
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for poly in polygons {
        for &(_, y) in poly {
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if !min_y.is_finite() || !max_y.is_finite() {
        return;
    }

    let y0 = (min_y.floor() as i32).max(0);
    let y1 = (max_y.ceil() as i32).min(ab.height_px as i32 - 1);
    let mut xs: Vec<f32> = Vec::with_capacity(64);

    for y in y0..=y1 {
        let fy = y as f32 + 0.5;
        xs.clear();

        for poly in polygons {
            let n = poly.len();
            if n < 3 {
                continue;
            }
            for i in 0..n {
                let (x1, py1) = poly[i];
                let (x2, py2) = poly[(i + 1) % n];
                if (py1 <= fy && fy < py2) || (py2 <= fy && fy < py1) {
                    let dy = py2 - py1;
                    if dy.abs() > 1e-6 {
                        xs.push(x1 + (fy - py1) * (x2 - x1) / dy);
                    }
                }
            }
        }

        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.chunks_exact(2) {
            let sx = (pair[0].ceil() as i32).max(0);
            let ex = (pair[1].floor() as i32).min(ab.width_px as i32 - 1);
            for x in sx..=ex {
                match style {
                    ShapeStyle::None => {}
                    ShapeStyle::Solid => ab.set_pixel(x, y, color),
                    ShapeStyle::Crayon => {
                        if noise_01(x, y, 31337) < 0.72 {
                            ab.blend_pixel(x, y, color, 0.85);
                        }
                    }
                    ShapeStyle::Marker => ab.blend_pixel(x, y, color, 0.52),
                    ShapeStyle::Oil => {
                        let a = 0.72 + 0.25 * noise_01(x / 2, y, 991);
                        ab.blend_pixel(x, y, color, a);
                    }
                    ShapeStyle::NaturalPencil => {
                        let g = noise_01(x, y, 5519);
                        if g > 0.30 {
                            ab.blend_pixel(x, y, color, 0.55 * g);
                        }
                    }
                    ShapeStyle::Watercolor => {
                        let w = 0.28 + 0.14 * noise_01(x / 3, y / 3, 8821);
                        ab.blend_pixel(x, y, color, w);
                    }
                }
            }
        }
    }

    ab.mark_dirty();
}
