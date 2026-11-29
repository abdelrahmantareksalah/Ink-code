use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use image::{DynamicImage, RgbaImage};

use crate::studio::artboard::StudioArtboard;

/// Floating RGBA selection buffer supporting Rectangular, Free-Form Lasso, Cut/Copy/Paste,
/// Transparent Selection, Resize, Crop, and Paste-From PNG/JPEG/SVG.
#[derive(Clone)]
pub struct FloatingSelection {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub src_w: u32,
    pub src_h: u32,
    pub pixels: Vec<u8>,
    /// Optional per-pixel selection mask (used by Free-Form Lasso selection)
    pub mask: Option<Vec<bool>>,
    tex: Option<TextureHandle>,
    tex_transparent: bool,
    tex_bg_key: Color32,
}

impl FloatingSelection {
    /// Lift a rectangular region from the artboard (replacing lifted pixels with `bg_color`).
    pub fn lift_rect(
        ab: &mut StudioArtboard,
        x0: i32,
        y0: i32,
        w: u32,
        h: u32,
        bg_color: Color32,
    ) -> Option<Self> {
        let sx = x0.clamp(0, ab.width_px as i32 - 1);
        let sy = y0.clamp(0, ab.height_px as i32 - 1);
        let sw = w.min(ab.width_px.saturating_sub(sx as u32));
        let sh = h.min(ab.height_px.saturating_sub(sy as u32));
        if sw < 2 || sh < 2 {
            return None;
        }

        ab.push_undo();
        let mut pixels = vec![255u8; (sw as usize) * (sh as usize) * 4];
        for py in 0..sh as i32 {
            for px in 0..sw as i32 {
                if let Some(c) = ab.get_pixel(sx + px, sy + py) {
                    let idx = ((py as usize) * (sw as usize) + (px as usize)) * 4;
                    let [r, g, b, a] = c.to_array();
                    pixels[idx] = r;
                    pixels[idx + 1] = g;
                    pixels[idx + 2] = b;
                    pixels[idx + 3] = a;
                }
                ab.set_pixel(sx + px, sy + py, bg_color);
            }
        }
        ab.mark_dirty();

        Some(Self {
            x: sx as f32,
            y: sy as f32,
            width: sw as f32,
            height: sh as f32,
            src_w: sw,
            src_h: sh,
            pixels,
            mask: None,
            tex: None,
            tex_transparent: false,
            tex_bg_key: bg_color,
        })
    }

    /// Lift a free-form lasso polygon region from the artboard.
    pub fn lift_freeform(
        ab: &mut StudioArtboard,
        lasso_pts: &[(f32, f32)],
        bg_color: Color32,
    ) -> Option<Self> {
        if lasso_pts.len() < 3 {
            return None;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &(x, y) in lasso_pts {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        let sx = (min_x.floor() as i32).clamp(0, ab.width_px as i32 - 1);
        let sy = (min_y.floor() as i32).clamp(0, ab.height_px as i32 - 1);
        let ex = (max_x.ceil() as i32).clamp(sx, ab.width_px as i32 - 1);
        let ey = (max_y.ceil() as i32).clamp(sy, ab.height_px as i32 - 1);
        let sw = (ex - sx + 1) as u32;
        let sh = (ey - sy + 1) as u32;
        if sw < 2 || sh < 2 {
            return None;
        }

        let mut mask = vec![false; (sw as usize) * (sh as usize)];
        let mut any = false;
        for py in 0..sh as i32 {
            for px in 0..sw as i32 {
                let fx = (sx + px) as f32 + 0.5;
                let fy = (sy + py) as f32 + 0.5;
                if point_in_polygon(fx, fy, lasso_pts) {
                    mask[(py as usize) * (sw as usize) + (px as usize)] = true;
                    any = true;
                }
            }
        }
        if !any {
            return None;
        }

        ab.push_undo();
        let mut pixels = vec![0u8; (sw as usize) * (sh as usize) * 4];
        for py in 0..sh as i32 {
            for px in 0..sw as i32 {
                let mi = (py as usize) * (sw as usize) + (px as usize);
                if mask[mi] {
                    if let Some(c) = ab.get_pixel(sx + px, sy + py) {
                        let [r, g, b, _] = c.to_array();
                        pixels[mi * 4] = r;
                        pixels[mi * 4 + 1] = g;
                        pixels[mi * 4 + 2] = b;
                        pixels[mi * 4 + 3] = 255;
                    }
                    ab.set_pixel(sx + px, sy + py, bg_color);
                }
            }
        }
        ab.mark_dirty();

        Some(Self {
            x: sx as f32,
            y: sy as f32,
            width: sw as f32,
            height: sh as f32,
            src_w: sw,
            src_h: sh,
            pixels,
            mask: Some(mask),
            tex: None,
            tex_transparent: false,
            tex_bg_key: bg_color,
        })
    }

    /// Create a floating selection from a pasted external image (fits cleanly inside artboard).
    #[allow(dead_code)]
    pub fn from_image(img: &DynamicImage, ab_w: u32, ab_h: u32) -> Self {
        let max_w = (ab_w as f32 * 0.85).max(64.0) as u32;
        let max_h = (ab_h as f32 * 0.85).max(64.0) as u32;
        let fitted = if img.width() > max_w || img.height() > max_h {
            img.resize(max_w, max_h, image::imageops::FilterType::Triangle)
        } else {
            img.clone()
        };
        let rgba = fitted.to_rgba8();
        let (w, h) = rgba.dimensions();
        let ox = ((ab_w as f32 - w as f32) * 0.5).max(0.0);
        let oy = ((ab_h as f32 - h as f32) * 0.5).max(0.0);
        Self {
            x: ox,
            y: oy,
            width: w as f32,
            height: h as f32,
            src_w: w,
            src_h: h,
            pixels: rgba.into_raw(),
            mask: None,
            tex: None,
            tex_transparent: false,
            tex_bg_key: Color32::WHITE,
        }
    }

    /// Stamp the floating selection down onto the artboard (respecting scale, mask, and Transparent Selection).
    pub fn commit_to_artboard(
        &self,
        ab: &mut StudioArtboard,
        transparent: bool,
        bg_key: Color32,
    ) {
        let tw = self.width.round().max(1.0) as u32;
        let th = self.height.round().max(1.0) as u32;
        let ox = self.x.round() as i32;
        let oy = self.y.round() as i32;
        let [kr, kg, kb, _] = bg_key.to_array();

        let src_rgba = RgbaImage::from_raw(self.src_w, self.src_h, self.pixels.clone())
            .unwrap_or_else(|| RgbaImage::new(self.src_w, self.src_h));
        let scaled = if tw != self.src_w || th != self.src_h {
            DynamicImage::ImageRgba8(src_rgba)
                .resize_exact(tw, th, image::imageops::FilterType::Triangle)
                .to_rgba8()
        } else {
            src_rgba
        };

        for py in 0..th {
            for px in 0..tw {
                if let Some(ref mask) = self.mask {
                    let sx = ((px as f32 / tw as f32) * self.src_w as f32)
                        .floor()
                        .clamp(0.0, (self.src_w - 1) as f32) as usize;
                    let sy = ((py as f32 / th as f32) * self.src_h as f32)
                        .floor()
                        .clamp(0.0, (self.src_h - 1) as f32) as usize;
                    if !mask[sy * self.src_w as usize + sx] {
                        continue;
                    }
                }
                let sp = scaled.get_pixel(px, py);
                let a = sp[3] as f32 / 255.0;
                if a <= 0.02 {
                    continue;
                }
                if transparent {
                    let diff = (sp[0] as i32 - kr as i32).abs()
                        + (sp[1] as i32 - kg as i32).abs()
                        + (sp[2] as i32 - kb as i32).abs();
                    if diff <= 24 {
                        continue;
                    }
                }
                ab.blend_pixel(
                    ox + px as i32,
                    oy + py as i32,
                    Color32::from_rgb(sp[0], sp[1], sp[2]),
                    a,
                );
            }
        }
        ab.mark_dirty();
    }

    pub fn ensure_texture(
        &mut self,
        ctx: &Context,
        transparent: bool,
        bg_key: Color32,
    ) -> egui::TextureId {
        if self.tex.is_none() || self.tex_transparent != transparent || self.tex_bg_key != bg_key {
            let mut rgba = self.pixels.clone();
            let [kr, kg, kb, _] = bg_key.to_array();
            for (idx, px) in rgba.chunks_exact_mut(4).enumerate() {
                if let Some(ref mask) = self.mask {
                    if !mask[idx] {
                        px[3] = 0;
                        continue;
                    }
                }
                if transparent {
                    let diff = (px[0] as i32 - kr as i32).abs()
                        + (px[1] as i32 - kg as i32).abs()
                        + (px[2] as i32 - kb as i32).abs();
                    if diff <= 24 {
                        px[3] = 0;
                    }
                }
            }
            let img = ColorImage::from_rgba_unmultiplied(
                [self.src_w as usize, self.src_h as usize],
                &rgba,
            );
            self.tex = Some(ctx.load_texture("studio_selection_tex", img, TextureOptions::LINEAR));
            self.tex_transparent = transparent;
            self.tex_bg_key = bg_key;
        }
        self.tex.as_ref().unwrap().id()
    }
}

fn point_in_polygon(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersect = ((yi > y) != (yj > y))
            && (x < (xj - xi) * (y - yi) / ((yj - yi).abs().max(1e-6) * (yj - yi).signum()) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[derive(Debug, Clone)]
pub struct ResizeSkewDialog {
    pub open: bool,
    pub by_percent: bool,
    pub maintain_aspect: bool,
    pub horiz: f32,
    pub vert: f32,
    pub skew_h: f32,
    pub skew_v: f32,
    pub orig_w: u32,
    pub orig_h: u32,
}

impl Default for ResizeSkewDialog {
    fn default() -> Self {
        Self {
            open: false,
            by_percent: true,
            maintain_aspect: true,
            horiz: 100.0,
            vert: 100.0,
            skew_h: 0.0,
            skew_v: 0.0,
            orig_w: 1000,
            orig_h: 700,
        }
    }
}

impl ResizeSkewDialog {
    pub fn open_for(&mut self, w: u32, h: u32) {
        self.open = true;
        self.by_percent = true;
        self.maintain_aspect = true;
        self.horiz = 100.0;
        self.vert = 100.0;
        self.skew_h = 0.0;
        self.skew_v = 0.0;
        self.orig_w = w;
        self.orig_h = h;
    }

    pub fn target_dimensions(&self) -> (u32, u32) {
        if self.by_percent {
            let nw = ((self.orig_w as f32) * (self.horiz / 100.0)).round() as u32;
            let nh = ((self.orig_h as f32) * (self.vert / 100.0)).round() as u32;
            (nw.clamp(32, 2400), nh.clamp(32, 2400))
        } else {
            (
                self.horiz.round().clamp(32.0, 2400.0) as u32,
                self.vert.round().clamp(32.0, 2400.0) as u32,
            )
        }
    }
}
