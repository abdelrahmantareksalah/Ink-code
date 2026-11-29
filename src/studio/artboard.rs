use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use image::{DynamicImage, RgbaImage};

use crate::types::BedSettings;
use crate::vectorizer::LoadedRasterImage;

const MAX_UNDO_STEPS: usize = 30;

#[derive(Clone)]
struct Snapshot {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// Single unified RGBA8 raster artboard backing the MS Paint Studio.
pub struct StudioArtboard {
    pub width_px: u32,
    pub height_px: u32,
    pub pixels: Vec<u8>,
    pub revision: u64,
    texture: Option<TextureHandle>,
    uploaded_revision: u64,
    uploaded_nearest: bool,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl StudioArtboard {
    pub fn new(width_px: u32, height_px: u32) -> Self {
        let w = width_px.clamp(64, 2400);
        let h = height_px.clamp(64, 2400);
        Self {
            width_px: w,
            height_px: h,
            pixels: vec![255u8; (w as usize) * (h as usize) * 4],
            revision: 1,
            texture: None,
            uploaded_revision: 0,
            uploaded_nearest: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn from_bed(bed: &BedSettings) -> Self {
        let max_side = 1000.0_f64;
        let aspect = (bed.width_mm / bed.height_mm.max(1.0)).clamp(0.25, 4.0);
        let (w, h) = if aspect >= 1.0 {
            (max_side as u32, (max_side / aspect).round() as u32)
        } else {
            ((max_side * aspect).round() as u32, max_side as u32)
        };
        Self::new(w, h)
    }

    pub fn push_undo(&mut self) {
        self.undo_stack.push(Snapshot {
            width: self.width_px,
            height: self.height_px,
            pixels: self.pixels.clone(),
        });
        if self.undo_stack.len() > MAX_UNDO_STEPS {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(Snapshot {
                width: self.width_px,
                height: self.height_px,
                pixels: std::mem::replace(&mut self.pixels, prev.pixels),
            });
            self.width_px = prev.width;
            self.height_px = prev.height;
            self.mark_dirty();
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(Snapshot {
                width: self.width_px,
                height: self.height_px,
                pixels: std::mem::replace(&mut self.pixels, next.pixels),
            });
            self.width_px = next.width;
            self.height_px = next.height;
            self.mark_dirty();
            true
        } else {
            false
        }
    }

    pub fn mark_dirty(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn clear_with(&mut self, color: Color32) {
        self.push_undo();
        let [r, g, b, _] = color.to_array();
        for chunk in self.pixels.chunks_exact_mut(4) {
            chunk[0] = r;
            chunk[1] = g;
            chunk[2] = b;
            chunk[3] = 255;
        }
        self.mark_dirty();
    }

    #[allow(dead_code)]
    pub fn is_blank_white(&self) -> bool {
        self.pixels
            .chunks_exact(4)
            .all(|px| px[0] >= 250 && px[1] >= 250 && px[2] >= 250)
    }

    #[inline]
    pub fn get_pixel(&self, x: i32, y: i32) -> Option<Color32> {
        if x < 0 || y < 0 || x >= self.width_px as i32 || y >= self.height_px as i32 {
            return None;
        }
        let idx = ((y as usize) * (self.width_px as usize) + (x as usize)) * 4;
        Some(Color32::from_rgba_unmultiplied(
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        ))
    }

    #[inline]
    pub fn set_pixel(&mut self, x: i32, y: i32, color: Color32) {
        if x < 0 || y < 0 || x >= self.width_px as i32 || y >= self.height_px as i32 {
            return;
        }
        let idx = ((y as usize) * (self.width_px as usize) + (x as usize)) * 4;
        let [r, g, b, _] = color.to_array();
        self.pixels[idx] = r;
        self.pixels[idx + 1] = g;
        self.pixels[idx + 2] = b;
        self.pixels[idx + 3] = 255;
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Color32, alpha: f32) {
        if alpha <= 0.004 || x < 0 || y < 0 || x >= self.width_px as i32 || y >= self.height_px as i32 {
            return;
        }
        if alpha >= 0.996 {
            self.set_pixel(x, y, color);
            return;
        }
        let idx = ((y as usize) * (self.width_px as usize) + (x as usize)) * 4;
        let [sr, sg, sb, _] = color.to_array();
        let inv = 1.0 - alpha;
        self.pixels[idx] = (sr as f32 * alpha + self.pixels[idx] as f32 * inv).round() as u8;
        self.pixels[idx + 1] =
            (sg as f32 * alpha + self.pixels[idx + 1] as f32 * inv).round() as u8;
        self.pixels[idx + 2] =
            (sb as f32 * alpha + self.pixels[idx + 2] as f32 * inv).round() as u8;
        self.pixels[idx + 3] = 255;
    }

    /// Classic MS Paint Right-Click Color Eraser: only replaces pixels matching `match_color` with `replace_color`.
    pub fn color_erase_stroke(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        size: u32,
        match_color: Color32,
        replace_color: Color32,
    ) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let dist = dx.hypot(dy);
        let steps = (dist / (size as f32 * 0.35).max(1.0)).ceil().max(1.0) as i32;
        let half = (size as i32 / 2).max(1);
        let [mr, mg, mb, _] = match_color.to_array();

        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let cx = (x0 + dx * t).round() as i32;
            let cy = (y0 + dy * t).round() as i32;
            for oy in -half..=half {
                for ox in -half..=half {
                    let px = cx + ox;
                    let py = cy + oy;
                    if let Some(cur) = self.get_pixel(px, py) {
                        let [cr, cg, cb, _] = cur.to_array();
                        let diff = (cr as i32 - mr as i32).abs()
                            + (cg as i32 - mg as i32).abs()
                            + (cb as i32 - mb as i32).abs();
                        if diff <= 36 {
                            self.set_pixel(px, py, replace_color);
                        }
                    }
                }
            }
        }
        self.mark_dirty();
    }

    /// Fast iterative scanline Flood Fill (Fill with Color bucket).
    pub fn flood_fill(&mut self, sx: i32, sy: i32, fill_color: Color32, tolerance: u8) -> bool {
        let Some(seed_color) = self.get_pixel(sx, sy) else {
            return false;
        };
        let [sr, sg, sb, _] = seed_color.to_array();
        let [fr, fg, fb, _] = fill_color.to_array();
        if (sr as i32 - fr as i32).abs() <= 2
            && (sg as i32 - fg as i32).abs() <= 2
            && (sb as i32 - fb as i32).abs() <= 2
        {
            return false;
        }

        self.push_undo();
        let w = self.width_px as i32;
        let h = self.height_px as i32;
        let tol = tolerance as i32;
        let mut visited = vec![false; (w as usize) * (h as usize)];

        let matches_seed = |pixels: &[u8], x: i32, y: i32| -> bool {
            let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
            (pixels[idx] as i32 - sr as i32).abs() <= tol
                && (pixels[idx + 1] as i32 - sg as i32).abs() <= tol
                && (pixels[idx + 2] as i32 - sb as i32).abs() <= tol
        };

        let mut stack: Vec<(i32, i32)> = vec![(sx, sy)];
        while let Some((x, y)) = stack.pop() {
            if y < 0 || y >= h || x < 0 || x >= w {
                continue;
            }
            if visited[(y as usize) * (w as usize) + (x as usize)] || !matches_seed(&self.pixels, x, y) {
                continue;
            }

            let mut lx = x;
            while lx > 0
                && !visited[(y as usize) * (w as usize) + ((lx - 1) as usize)]
                && matches_seed(&self.pixels, lx - 1, y)
            {
                lx -= 1;
            }
            let mut rx = x;
            while rx + 1 < w
                && !visited[(y as usize) * (w as usize) + ((rx + 1) as usize)]
                && matches_seed(&self.pixels, rx + 1, y)
            {
                rx += 1;
            }

            let mut span_above = false;
            let mut span_below = false;
            for cx in lx..=rx {
                visited[(y as usize) * (w as usize) + (cx as usize)] = true;
                self.set_pixel(cx, y, fill_color);

                if y > 0 {
                    let up_ok = !visited[((y - 1) as usize) * (w as usize) + (cx as usize)]
                        && matches_seed(&self.pixels, cx, y - 1);
                    if !span_above && up_ok {
                        stack.push((cx, y - 1));
                        span_above = true;
                    } else if span_above && !up_ok {
                        span_above = false;
                    }
                }
                if y + 1 < h {
                    let dn_ok = !visited[((y + 1) as usize) * (w as usize) + (cx as usize)]
                        && matches_seed(&self.pixels, cx, y + 1);
                    if !span_below && dn_ok {
                        stack.push((cx, y + 1));
                        span_below = true;
                    } else if span_below && !dn_ok {
                        span_below = false;
                    }
                }
            }
        }

        self.mark_dirty();
        true
    }

    /// Crop artboard to `[x..x+w, y..y+h]`.
    pub fn crop(&mut self, x: i32, y: i32, w: u32, h: u32, bg_color: Color32) {
        let nw = w.clamp(16, 2400);
        let nh = h.clamp(16, 2400);
        self.push_undo();
        let [br, bg, bb, _] = bg_color.to_array();
        let mut next = vec![0u8; (nw as usize) * (nh as usize) * 4];
        for py in 0..nh as i32 {
            for px in 0..nw as i32 {
                let dst = ((py as usize) * (nw as usize) + (px as usize)) * 4;
                if let Some(c) = self.get_pixel(x + px, y + py) {
                    let [r, g, b, _] = c.to_array();
                    next[dst] = r;
                    next[dst + 1] = g;
                    next[dst + 2] = b;
                    next[dst + 3] = 255;
                } else {
                    next[dst] = br;
                    next[dst + 1] = bg;
                    next[dst + 2] = bb;
                    next[dst + 3] = 255;
                }
            }
        }
        self.width_px = nw;
        self.height_px = nh;
        self.pixels = next;
        self.mark_dirty();
    }

    /// MS Paint Resize & Skew: scales artwork to `(new_w, new_h)` and optionally shears by `(skew_h_deg, skew_v_deg)`.
    pub fn resize_and_skew(
        &mut self,
        new_w: u32,
        new_h: u32,
        skew_h_deg: f32,
        skew_v_deg: f32,
        bg_color: Color32,
    ) {
        let tw = new_w.clamp(32, 2400);
        let th = new_h.clamp(32, 2400);
        self.push_undo();

        let src_rgba = RgbaImage::from_raw(self.width_px, self.height_px, self.pixels.clone())
            .unwrap_or_else(|| RgbaImage::new(self.width_px, self.height_px));
        let scaled = DynamicImage::ImageRgba8(src_rgba)
            .resize_exact(tw, th, image::imageops::FilterType::Triangle)
            .to_rgba8();

        let tan_h = skew_h_deg.clamp(-75.0, 75.0).to_radians().tan();
        let tan_v = skew_v_deg.clamp(-75.0, 75.0).to_radians().tan();

        if tan_h.abs() < 1e-4 && tan_v.abs() < 1e-4 {
            self.width_px = tw;
            self.height_px = th;
            self.pixels = scaled.into_raw();
            self.mark_dirty();
            return;
        }

        let extra_x = (th as f32 * tan_h.abs()).ceil() as u32;
        let extra_y = (tw as f32 * tan_v.abs()).ceil() as u32;
        let out_w = (tw + extra_x).clamp(32, 2400);
        let out_h = (th + extra_y).clamp(32, 2400);
        let shift_x = if tan_h < 0.0 { extra_x as f32 } else { 0.0 };
        let shift_y = if tan_v < 0.0 { extra_y as f32 } else { 0.0 };

        let [br, bg, bb, _] = bg_color.to_array();
        let mut next = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
        for px in next.chunks_exact_mut(4) {
            px[0] = br;
            px[1] = bg;
            px[2] = bb;
            px[3] = 255;
        }

        for oy in 0..out_h {
            for ox in 0..out_w {
                let fx = ox as f32 - shift_x;
                let fy = oy as f32 - shift_y;
                // Inverse shear approximation (exact for single-axis skew)
                let denom = 1.0 - tan_h * tan_v;
                if denom.abs() < 1e-4 {
                    continue;
                }
                let sx = ((fx - fy * tan_h) / denom).round() as i32;
                let sy = ((fy - fx * tan_v) / denom).round() as i32;
                if sx >= 0 && sy >= 0 && (sx as u32) < tw && (sy as u32) < th {
                    let sp = scaled.get_pixel(sx as u32, sy as u32);
                    let idx = ((oy as usize) * (out_w as usize) + (ox as usize)) * 4;
                    next[idx] = sp[0];
                    next[idx + 1] = sp[1];
                    next[idx + 2] = sp[2];
                    next[idx + 3] = 255;
                }
            }
        }

        self.width_px = out_w;
        self.height_px = out_h;
        self.pixels = next;
        self.mark_dirty();
    }

    /// Paint a filled circular brush dab at `(cx, cy)`.
    pub fn paint_disk(&mut self, cx: i32, cy: i32, diameter: u32, color: Color32) {
        if diameter <= 1 {
            self.set_pixel(cx, cy, color);
            return;
        }
        let r = (diameter as f32 * 0.5).max(0.5);
        let r_ceil = r.ceil() as i32;
        let r2 = r * r;
        for dy in -r_ceil..=r_ceil {
            for dx in -r_ceil..=r_ceil {
                if (dx * dx + dy * dy) as f32 <= r2 {
                    self.set_pixel(cx + dx, cy + dy, color);
                }
            }
        }
    }

    /// Paint a square eraser dab (classic MS Paint square eraser!).
    pub fn paint_square(&mut self, cx: i32, cy: i32, size: u32, color: Color32) {
        let half = (size as i32 / 2).max(1);
        for dy in -half..=half {
            for dx in -half..=half {
                self.set_pixel(cx + dx, cy + dy, color);
            }
        }
    }

    /// Smoothly interpolate strokes between two points so fast mouse drags never leave gaps.
    pub fn paint_stroke(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        size: u32,
        color: Color32,
        square: bool,
    ) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let dist = dx.hypot(dy);
        let steps = (dist / (size as f32 * 0.35).max(1.0)).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let px = (x0 + dx * t).round() as i32;
            let py = (y0 + dy * t).round() as i32;
            if square {
                self.paint_square(px, py, size, color);
            } else {
                self.paint_disk(px, py, size, color);
            }
        }
        self.mark_dirty();
    }

    /// MS Paint-style canvas resize (anchored top-left, new area filled with `bg_color`).
    pub fn resize_canvas(&mut self, new_w: u32, new_h: u32, bg_color: Color32) {
        let nw = new_w.clamp(64, 2400);
        let nh = new_h.clamp(64, 2400);
        if nw == self.width_px && nh == self.height_px {
            return;
        }
        self.push_undo();
        let [br, bg, bb, _] = bg_color.to_array();
        let mut next = vec![0u8; (nw as usize) * (nh as usize) * 4];
        for px in next.chunks_exact_mut(4) {
            px[0] = br;
            px[1] = bg;
            px[2] = bb;
            px[3] = 255;
        }
        let copy_w = self.width_px.min(nw) as usize;
        let copy_h = self.height_px.min(nh) as usize;
        for y in 0..copy_h {
            let src_off = y * (self.width_px as usize) * 4;
            let dst_off = y * (nw as usize) * 4;
            next[dst_off..dst_off + copy_w * 4]
                .copy_from_slice(&self.pixels[src_off..src_off + copy_w * 4]);
        }
        self.width_px = nw;
        self.height_px = nh;
        self.pixels = next;
        self.mark_dirty();
    }

    pub fn rotate_90_cw(&mut self) {
        self.push_undo();
        let w = self.width_px as usize;
        let h = self.height_px as usize;
        let mut next = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let nx = h - 1 - y;
                let ny = x;
                let s = (y * w + x) * 4;
                let d = (ny * h + nx) * 4;
                next[d..d + 4].copy_from_slice(&self.pixels[s..s + 4]);
            }
        }
        self.width_px = h as u32;
        self.height_px = w as u32;
        self.pixels = next;
        self.mark_dirty();
    }

    pub fn rotate_90_ccw(&mut self) {
        self.push_undo();
        let w = self.width_px as usize;
        let h = self.height_px as usize;
        let mut next = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let nx = y;
                let ny = w - 1 - x;
                let s = (y * w + x) * 4;
                let d = (ny * h + nx) * 4;
                next[d..d + 4].copy_from_slice(&self.pixels[s..s + 4]);
            }
        }
        self.width_px = h as u32;
        self.height_px = w as u32;
        self.pixels = next;
        self.mark_dirty();
    }

    pub fn rotate_180(&mut self) {
        self.push_undo();
        let w = self.width_px as usize;
        let h = self.height_px as usize;
        let mut next = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let s = (y * w + x) * 4;
                let d = ((h - 1 - y) * w + (w - 1 - x)) * 4;
                next[d..d + 4].copy_from_slice(&self.pixels[s..s + 4]);
            }
        }
        self.pixels = next;
        self.mark_dirty();
    }

    pub fn flip_horizontal(&mut self) {
        self.push_undo();
        let w = self.width_px as usize;
        let h = self.height_px as usize;
        for y in 0..h {
            for x in 0..(w / 2) {
                let a = (y * w + x) * 4;
                let b = (y * w + (w - 1 - x)) * 4;
                for c in 0..4 {
                    self.pixels.swap(a + c, b + c);
                }
            }
        }
        self.mark_dirty();
    }

    pub fn flip_vertical(&mut self) {
        self.push_undo();
        let row_bytes = (self.width_px as usize) * 4;
        let h = self.height_px as usize;
        for y in 0..(h / 2) {
            let top = y * row_bytes;
            let bot = (h - 1 - y) * row_bytes;
            for i in 0..row_bytes {
                self.pixels.swap(top + i, bot + i);
            }
        }
        self.mark_dirty();
    }

    /// Composite a loaded PNG/JPEG onto the center of the artboard (fitting nicely if larger).
    #[allow(dead_code)]
    pub fn paste_image_centered(&mut self, img: &DynamicImage) {
        self.push_undo();
        let max_w = (self.width_px as f32 * 0.92).max(32.0) as u32;
        let max_h = (self.height_px as f32 * 0.92).max(32.0) as u32;
        let fitted = if img.width() > max_w || img.height() > max_h {
            img.resize(max_w, max_h, image::imageops::FilterType::Triangle)
        } else {
            img.clone()
        };
        let rgba = fitted.to_rgba8();
        let ox = ((self.width_px as i32 - rgba.width() as i32) / 2).max(0);
        let oy = ((self.height_px as i32 - rgba.height() as i32) / 2).max(0);

        for y in 0..rgba.height() {
            for x in 0..rgba.width() {
                let px = rgba.get_pixel(x, y);
                let a = px[3] as f32 / 255.0;
                if a <= 0.01 {
                    continue;
                }
                let dx = ox + x as i32;
                let dy = oy + y as i32;
                if let Some(dst) = self.get_pixel(dx, dy) {
                    let [dr, dg, db, _] = dst.to_array();
                    let r = (px[0] as f32 * a + dr as f32 * (1.0 - a)).round() as u8;
                    let g = (px[1] as f32 * a + dg as f32 * (1.0 - a)).round() as u8;
                    let b = (px[2] as f32 * a + db as f32 * (1.0 - a)).round() as u8;
                    self.set_pixel(dx, dy, Color32::from_rgb(r, g, b));
                }
            }
        }
        self.mark_dirty();
    }

    /// Convert the entire unified Studio artboard into a `LoadedRasterImage` for vectorization & G-code.
    #[allow(dead_code)]
    pub fn to_loaded_raster_image(&self, name: &str, max_working_dim: u32) -> LoadedRasterImage {
        let rgba = RgbaImage::from_raw(self.width_px, self.height_px, self.pixels.clone())
            .unwrap_or_else(|| RgbaImage::new(self.width_px, self.height_px));
        LoadedRasterImage::from_dynamic_image(
            DynamicImage::ImageRgba8(rgba),
            name.to_string(),
            max_working_dim,
        )
    }

    /// Ensure GPU texture is up to date (uses Nearest filtering at high zoom like MS Paint).
    pub fn ensure_texture(&mut self, ctx: &Context, nearest: bool) -> egui::TextureId {
        if self.texture.is_none()
            || self.uploaded_revision != self.revision
            || self.uploaded_nearest != nearest
        {
            let color_image = ColorImage::from_rgba_unmultiplied(
                [self.width_px as usize, self.height_px as usize],
                &self.pixels,
            );
            let opts = if nearest {
                TextureOptions::NEAREST
            } else {
                TextureOptions::LINEAR
            };
            if let Some(tex) = &mut self.texture {
                if self.uploaded_nearest == nearest {
                    tex.set(color_image, opts);
                } else {
                    *tex = ctx.load_texture("studio_artboard_tex", color_image, opts);
                }
            } else {
                self.texture = Some(ctx.load_texture("studio_artboard_tex", color_image, opts));
            }
            self.uploaded_revision = self.revision;
            self.uploaded_nearest = nearest;
        }
        self.texture.as_ref().unwrap().id()
    }
}

/// GPU-cached rasterized Live Plotter Output texture!
/// Eliminates per-frame CPU tessellation of 50,000+ vector segments so panning, zooming,
/// 256-square streaming, and Fullscreen Preview run at a locked 60–144 FPS (1 GPU quad/frame!).
pub struct LivePlotterTex {
    width_px: u32,
    height_px: u32,
    pixels: Vec<u8>,
    texture: Option<TextureHandle>,
    dirty: bool,
}

impl Default for LivePlotterTex {
    fn default() -> Self {
        Self {
            width_px: 0,
            height_px: 0,
            pixels: Vec::new(),
            texture: None,
            dirty: true,
        }
    }
}

impl LivePlotterTex {
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn ensure_texture(
        &mut self,
        ctx: &Context,
        art_w: u32,
        art_h: u32,
        draw_segments: impl FnOnce(&mut dyn FnMut(f32, f32, f32, f32)),
    ) -> egui::TextureId {
        let max_side = 1280u32;
        let scale = if art_w.max(art_h) > max_side {
            max_side as f32 / art_w.max(art_h) as f32
        } else {
            1.0_f32
        };
        let tw = ((art_w as f32 * scale).round() as u32).clamp(32, max_side);
        let th = ((art_h as f32 * scale).round() as u32).clamp(32, max_side);

        if self.dirty || self.texture.is_none() || self.width_px != tw || self.height_px != th {
            self.width_px = tw;
            self.height_px = th;
            let needed = (tw as usize) * (th as usize) * 4;
            if self.pixels.len() != needed {
                self.pixels.resize(needed, 255);
            }
            // Crisp white plotter paper background [249, 250, 252, 255]
            for px in self.pixels.chunks_exact_mut(4) {
                px[0] = 249;
                px[1] = 250;
                px[2] = 252;
                px[3] = 255;
            }

            let sx = tw as f32 / (art_w as f32).max(1.0);
            let sy = th as f32 / (art_h as f32).max(1.0);
            let w_i = tw as i32;
            let h_i = th as i32;
            let buf = &mut self.pixels;

            let mut plot_seg = |x0: f32, y0: f32, x1: f32, y1: f32| {
                let mut ix0 = (x0 * sx).round() as i32;
                let mut iy0 = (y0 * sy).round() as i32;
                let ix1 = (x1 * sx).round() as i32;
                let iy1 = (y1 * sy).round() as i32;

                let dx = (ix1 - ix0).abs();
                let dy = -(iy1 - iy0).abs();
                let step_x = if ix0 < ix1 { 1 } else { -1 };
                let step_y = if iy0 < iy1 { 1 } else { -1 };
                let mut err = dx + dy;

                loop {
                    if ix0 >= 0 && iy0 >= 0 && ix0 < w_i && iy0 < h_i {
                        let idx = ((iy0 as usize) * (w_i as usize) + (ix0 as usize)) * 4;
                        buf[idx] = 16;
                        buf[idx + 1] = 22;
                        buf[idx + 2] = 30;
                    }
                    if ix0 == ix1 && iy0 == iy1 {
                        break;
                    }
                    let e2 = 2 * err;
                    if e2 >= dy {
                        err += dy;
                        ix0 += step_x;
                    }
                    if e2 <= dx {
                        err += dx;
                        iy0 += step_y;
                    }
                }
            };

            draw_segments(&mut plot_seg);

            let color_image =
                ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &self.pixels);
            let opts = TextureOptions::LINEAR;
            if let Some(tex) = &mut self.texture {
                if tex.size() == [tw as usize, th as usize] {
                    tex.set(color_image, opts);
                } else {
                    *tex = ctx.load_texture("studio_live_plotter_tex", color_image, opts);
                }
            } else {
                self.texture = Some(ctx.load_texture("studio_live_plotter_tex", color_image, opts));
            }
            self.dirty = false;
        }

        self.texture.as_ref().unwrap().id()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artboard_draw_undo_redo_and_rotate() {
        let mut ab = StudioArtboard::new(120, 80);
        assert!(ab.is_blank_white());
        ab.push_undo();
        ab.paint_stroke(10.0, 10.0, 40.0, 30.0, 3, Color32::BLACK, false);
        assert!(!ab.is_blank_white());
        assert_eq!(ab.get_pixel(10, 10), Some(Color32::BLACK));

        assert!(ab.undo());
        assert!(ab.is_blank_white());
        assert!(ab.redo());
        assert!(!ab.is_blank_white());

        ab.rotate_90_cw();
        assert_eq!(ab.width_px, 80);
        assert_eq!(ab.height_px, 120);

        // Verify scanline flood fill and color eraser
        let mut ab2 = StudioArtboard::new(64, 64);
        assert!(ab2.flood_fill(10, 10, Color32::from_rgb(80, 80, 80), 10));
        assert_eq!(ab2.get_pixel(50, 50), Some(Color32::from_rgb(80, 80, 80)));
        ab2.color_erase_stroke(
            10.0,
            10.0,
            20.0,
            10.0,
            6,
            Color32::from_rgb(80, 80, 80),
            Color32::WHITE,
        );
        assert_eq!(ab2.get_pixel(15, 10), Some(Color32::WHITE));
    }
}
