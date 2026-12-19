use std::path::{Path, PathBuf};

use egui::{Color32, ColorImage, Context, RichText, TextureHandle, TextureOptions, Ui};
use image::{DynamicImage, GenericImageView};

use crate::sketch::SketchFont;
use crate::studio::artboard::StudioArtboard;
use crate::studio::shapes::{build_thick_shape_polylines, ActiveShapeSession};
use crate::studio::text_tool::{build_vector_text_doc, TextBoxSession};
use crate::studio::types::{PaintShape, ShapeStyle};
use crate::svg_io::load_svg_file;
use crate::types::{Point2, Polyline, VectorDocument, VectorQuality};
use crate::vectorizer::{vectorize_image, LoadedRasterImage, VectorizeSettings};

pub enum StudioObjectKind {
    RasterImage {
        raw_image: DynamicImage,
        loaded: LoadedRasterImage,
        vec_settings: VectorizeSettings,
        canvas_tex: Option<TextureHandle>,
    },
    SvgVector {
        source_path: Option<PathBuf>,
        quality: VectorQuality,
        fill_shapes: bool,
        hatch_spacing_mm: f64,
    },
    VectorShape {
        shape: PaintShape,
        base_outline: Vec<Polyline>,
        border_thickness: u32,
        fill_shapes: bool,
        hatch_spacing_px: f64,
    },
    VectorText {
        text: String,
        font: SketchFont,
        font_size_px: f32,
        letter_spacing: f32,
        italic: bool,
        underline: bool,
        strikethrough: bool,
        fill_outline: bool,
    },
}

/// An editable imported PNG/JPEG or SVG object placed on the Studio canvas.
/// Click it on the canvas (or in the object strip) to customize every setting live!
pub struct StudioObject {
    #[allow(dead_code)]
    pub id: u64,
    pub name: String,
    pub visible: bool,
    /// Top-left & size in Studio artboard pixel coordinates
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rotation_deg: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub lock_aspect: bool,
    pub kind: StudioObjectKind,
    pub vector_doc: VectorDocument,
}

impl StudioObject {
    pub fn from_raster_path(
        ctx: &Context,
        id: u64,
        path: &Path,
        art_w: u32,
        art_h: u32,
    ) -> Result<Self, String> {
        let raw_image = image::open(path).map_err(|e| format!("Failed to open image: {e}"))?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image.png")
            .to_string();

        let mut vec_settings = VectorizeSettings::default();
        let loaded = LoadedRasterImage::from_dynamic_image(
            raw_image.clone(),
            name.clone(),
            vec_settings.max_working_dim,
        );
        vec_settings.threshold = loaded.compute_otsu_threshold(&vec_settings);

        let canvas_rgba = raw_image
            .resize(
                art_w.min(900).max(256),
                art_h.min(900).max(256),
                image::imageops::FilterType::Triangle,
            )
            .to_rgba8();
        let canvas_tex = Some(rgba_to_tex(ctx, &format!("obj_canvas_{id}"), &canvas_rgba));

        // Vector strokes will immediately stream in bit-by-bit across 64 squares via RasterTileStreamer64!
        let vector_doc = VectorDocument {
            polylines: Vec::new(),
            source_width: loaded.work_width as f64,
            source_height: loaded.work_height as f64,
            source_name: name.clone(),
            y_down: true,
        };

        // Fit nicely onto artboard (max 75% of canvas)
        let (iw, ih) = raw_image.dimensions();
        let scale = ((art_w as f32 * 0.72) / (iw as f32).max(1.0))
            .min((art_h as f32 * 0.72) / (ih as f32).max(1.0))
            .min(1.0);
        let w = (iw as f32 * scale).max(24.0);
        let h = (ih as f32 * scale).max(24.0);
        let x = ((art_w as f32 - w) * 0.5).max(0.0);
        let y = ((art_h as f32 - h) * 0.5).max(0.0);

        Ok(Self {
            id,
            name,
            visible: true,
            x,
            y,
            width: w,
            height: h,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            lock_aspect: true,
            kind: StudioObjectKind::RasterImage {
                raw_image,
                loaded,
                vec_settings,
                canvas_tex,
            },
            vector_doc,
        })
    }

    pub fn from_svg_path(
        id: u64,
        path: &Path,
        quality: VectorQuality,
        pen_tip_mm: f64,
        art_w: u32,
        art_h: u32,
    ) -> Result<Self, String> {
        let vector_doc = load_svg_file(path, quality, pen_tip_mm, false)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("vector.svg")
            .to_string();

        let (sw, sh) = if let Some((bmin, bmax)) = vector_doc.bounds() {
            ((bmax.x - bmin.x).max(1.0) as f32, (bmax.y - bmin.y).max(1.0) as f32)
        } else {
            (200.0, 200.0)
        };
        let scale = ((art_w as f32 * 0.65) / sw).min((art_h as f32 * 0.65) / sh);
        let w = (sw * scale).max(24.0);
        let h = (sh * scale).max(24.0);
        let x = ((art_w as f32 - w) * 0.5).max(0.0);
        let y = ((art_h as f32 - h) * 0.5).max(0.0);

        Ok(Self {
            id,
            name,
            visible: true,
            x,
            y,
            width: w,
            height: h,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            lock_aspect: true,
            kind: StudioObjectKind::SvgVector {
                source_path: Some(path.to_path_buf()),
                quality,
                fill_shapes: false,
                hatch_spacing_mm: pen_tip_mm.max(0.4),
            },
            vector_doc,
        })
    }

    /// Import an `.nc` / `.ngc` / `.gcode` / `.tap` / `.cnc` toolpath file as an editable vector object on the Studio canvas!
    pub fn from_nc_path(
        id: u64,
        path: &Path,
        pen: &crate::types::PenSettings,
        bed: &crate::types::BedSettings,
        art_w: u32,
        art_h: u32,
    ) -> Result<Self, String> {
        let gcode = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read NC file: {e}"))?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("toolpath.nc")
            .to_string();
        let vector_doc = crate::gcode::gcode_to_vector_doc(&gcode, &name, pen, bed)?;

        let (sw, sh) = if let Some((bmin, bmax)) = vector_doc.bounds() {
            ((bmax.x - bmin.x).max(1.0) as f32, (bmax.y - bmin.y).max(1.0) as f32)
        } else {
            (200.0, 200.0)
        };
        let scale = ((art_w as f32 * 0.65) / sw).min((art_h as f32 * 0.65) / sh);
        let w = (sw * scale).max(24.0);
        let h = (sh * scale).max(24.0);
        let x = ((art_w as f32 - w) * 0.5).max(0.0);
        let y = ((art_h as f32 - h) * 0.5).max(0.0);

        Ok(Self {
            id,
            name,
            visible: true,
            x,
            y,
            width: w,
            height: h,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            lock_aspect: true,
            kind: StudioObjectKind::SvgVector {
                source_path: None,
                quality: pen.quality,
                fill_shapes: false,
                hatch_spacing_mm: pen.pen_tip_mm.max(0.4),
            },
            vector_doc,
        })
    }

    pub fn from_shape_session(
        id: u64,
        session: &ActiveShapeSession,
        fill_style: ShapeStyle,
        border_thickness: u32,
    ) -> Option<Self> {
        let hatch_spacing_px = 6.0;
        let thickness = border_thickness.clamp(1, 12);
        let (doc, x, y, w, h) = session.to_vector_doc(fill_style, thickness, hatch_spacing_px)?;
        let base_outline = if doc.polylines.is_empty() {
            Vec::new()
        } else {
            vec![doc.polylines[0].clone()]
        };
        Some(Self {
            id,
            name: session.kind.label().to_string(),
            visible: true,
            x,
            y,
            width: w,
            height: h,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            lock_aspect: false,
            kind: StudioObjectKind::VectorShape {
                shape: session.kind,
                base_outline,
                border_thickness: thickness,
                fill_shapes: fill_style != ShapeStyle::None,
                hatch_spacing_px,
            },
            vector_doc: doc,
        })
    }

    pub fn from_text_session(id: u64, session: &TextBoxSession) -> Option<Self> {
        let (doc, x, y, w, h) = session.to_vector_doc(false)?;
        let name = doc.source_name.clone();
        Some(Self {
            id,
            name,
            visible: true,
            x,
            y,
            width: w,
            height: h,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            lock_aspect: true,
            kind: StudioObjectKind::VectorText {
                text: session.text.clone(),
                font: session.font,
                font_size_px: session.font_size_px,
                letter_spacing: session.letter_spacing,
                italic: session.italic,
                underline: session.underline,
                strikethrough: session.strikethrough,
                fill_outline: false,
            },
            vector_doc: doc,
        })
    }

    pub fn is_raster(&self) -> bool {
        matches!(self.kind, StudioObjectKind::RasterImage { .. })
    }

    pub fn badge(&self) -> &'static str {
        match &self.kind {
            StudioObjectKind::RasterImage { .. } => "IMG",
            StudioObjectKind::SvgVector { source_path, .. } => {
                if source_path.is_some() {
                    "SVG"
                } else {
                    "NC"
                }
            }
            StudioObjectKind::VectorShape { .. } => "SHP",
            StudioObjectKind::VectorText { .. } => "TXT",
        }
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    pub fn aspect_ratio(&self) -> f32 {
        match &self.kind {
            StudioObjectKind::RasterImage { raw_image, .. } => {
                let (w, h) = raw_image.dimensions();
                (w as f32 / (h as f32).max(1.0)).max(0.05)
            }
            StudioObjectKind::SvgVector { .. }
            | StudioObjectKind::VectorShape { .. }
            | StudioObjectKind::VectorText { .. } => {
                if let Some((bmin, bmax)) = self.vector_doc.bounds() {
                    (((bmax.x - bmin.x).max(1.0)) / ((bmax.y - bmin.y).max(1.0))) as f32
                } else {
                    1.0
                }
            }
        }
    }

    pub fn contains_artboard_pt(&self, px: f32, py: f32) -> bool {
        if !self.visible {
            return false;
        }
        let (cx, cy) = self.center();
        let rad = (-self.rotation_deg).to_radians();
        let dx = px - cx;
        let dy = py - cy;
        let lx = dx * rad.cos() - dy * rad.sin();
        let ly = dx * rad.sin() + dy * rad.cos();
        lx.abs() <= self.width * 0.5 && ly.abs() <= self.height * 0.5
    }

    /// Sample approximate RGB color at an artboard pixel `(px, py)` (fast-path when unrotated!).
    pub fn sample_pixel_at(&self, px: f32, py: f32) -> Option<Color32> {
        if !self.visible {
            return None;
        }
        let StudioObjectKind::RasterImage { raw_image, .. } = &self.kind else {
            return None;
        };
        let (mut u, mut v) = if self.rotation_deg.abs() < 0.01 {
            if px < self.x || py < self.y || px > self.x + self.width || py > self.y + self.height {
                return None;
            }
            (
                (px - self.x) / self.width.max(1.0),
                (py - self.y) / self.height.max(1.0),
            )
        } else {
            let (cx, cy) = self.center();
            let rad = (-self.rotation_deg).to_radians();
            let dx = px - cx;
            let dy = py - cy;
            let lx = dx * rad.cos() - dy * rad.sin();
            let ly = dx * rad.sin() + dy * rad.cos();
            if lx.abs() > self.width * 0.5 || ly.abs() > self.height * 0.5 {
                return None;
            }
            (
                (lx / self.width.max(1.0)) + 0.5,
                (ly / self.height.max(1.0)) + 0.5,
            )
        };
        if self.flip_h {
            u = 1.0 - u;
        }
        if self.flip_v {
            v = 1.0 - v;
        }
        let (iw, ih) = raw_image.dimensions();
        let ix = ((u * iw as f32).floor() as i32).clamp(0, iw as i32 - 1) as u32;
        let iy = ((v * ih as f32).floor() as i32).clamp(0, ih as i32 - 1) as u32;
        let p = raw_image.get_pixel(ix, iy);
        if p[3] < 32 {
            return None;
        }
        Some(Color32::from_rgb(p[0], p[1], p[2]))
    }

    /// Resample `loaded` if Quality changed, then return `(id, loaded, settings)` for 64-square streaming.
    pub fn prepare_for_64_stream(
        &mut self,
    ) -> Option<(u64, &LoadedRasterImage, &VectorizeSettings)> {
        let obj_id = self.id;
        let obj_name = self.name.clone();
        if let StudioObjectKind::RasterImage {
            raw_image,
            loaded,
            vec_settings,
            ..
        } = &mut self.kind
        {
            let target_dim = vec_settings.quality.max_working_dim();
            vec_settings.max_working_dim = target_dim;
            let (ow, oh) = raw_image.dimensions();
            let expected_max = target_dim.min(ow.max(oh).max(1));
            let cur_max = loaded.work_width.max(loaded.work_height);
            if cur_max.abs_diff(expected_max) > 4 {
                *loaded = LoadedRasterImage::from_dynamic_image(
                    raw_image.clone(),
                    obj_name,
                    target_dim,
                );
            }
            // Auto threshold mode: recompute the optimal (Otsu) cutoff for THIS image.
            if vec_settings.threshold_auto {
                vec_settings.threshold = loaded.compute_otsu_threshold(vec_settings);
            }
            Some((obj_id, loaded, vec_settings))
        } else {
            None
        }
    }

    /// Copy global Studio vectorize/quality/spiral settings onto this raster object (caller enqueues 64 squares!).
    pub fn set_global_settings(&mut self, src: &VectorizeSettings) -> bool {
        if let StudioObjectKind::RasterImage { vec_settings, .. } = &mut self.kind {
            *vec_settings = src.clone();
            true
        } else {
            false
        }
    }

    /// Replace the tile-streamed (16×16, seam-prone) vectors with ONE seamless
    /// full-image vectorization pass once the progressive preview has settled.
    /// This removes the horizontal/vertical cuts at tile boundaries so contours
    /// stay continuous. Returns true when a raster object was finalized.
    pub fn finalize_seamless_vectors(&mut self) -> bool {
        let Some((loaded, settings)) = (match &self.kind {
            StudioObjectKind::RasterImage { loaded, vec_settings, .. } => {
                Some((loaded, vec_settings))
            }
            _ => None,
        }) else {
            return false;
        };
        self.vector_doc = vectorize_image(loaded, settings);
        true
    }

    pub fn revectorize_svg_only(&mut self) {
        match &mut self.kind {
            StudioObjectKind::SvgVector {
                source_path,
                quality,
                fill_shapes,
                hatch_spacing_mm,
            } => {
                if let Some(path) = source_path {
                    if let Ok(doc) = load_svg_file(path, *quality, *hatch_spacing_mm, *fill_shapes) {
                        self.vector_doc = doc;
                    }
                }
            }
            StudioObjectKind::VectorShape {
                base_outline,
                border_thickness,
                fill_shapes,
                hatch_spacing_px,
                ..
            } => {
                self.vector_doc.polylines = build_thick_shape_polylines(
                    base_outline,
                    self.vector_doc.source_width.max(2.0),
                    self.vector_doc.source_height.max(2.0),
                    *border_thickness,
                    *fill_shapes,
                    *hatch_spacing_px,
                );
            }
            StudioObjectKind::VectorText {
                text,
                font,
                font_size_px,
                letter_spacing,
                italic,
                underline,
                strikethrough,
                fill_outline,
            } => {
                if let Some(doc) = build_vector_text_doc(
                    text,
                    *font,
                    *font_size_px,
                    *letter_spacing,
                    *italic,
                    *underline,
                    *strikethrough,
                    *fill_outline,
                ) {
                    self.name = doc.source_name.clone();
                    self.width = (doc.source_width as f32).max(12.0);
                    self.height = (doc.source_height as f32).max(12.0);
                    self.vector_doc = doc;
                }
            }
            StudioObjectKind::RasterImage { .. } => {}
        }
    }

    /// Zero-allocation iterator emitting mapped `(x0, y0, x1, y1)` segments in artboard pixel space
    /// for instant GPU plotter texture rasterization (never allocates `Vec<Polyline>`!).
    pub fn for_each_mapped_segment(&self, mut emit: impl FnMut(f32, f32, f32, f32)) {
        if !self.visible || self.vector_doc.is_empty() {
            return;
        }
        let (src_min_x, src_min_y, src_w, src_h) = match &self.kind {
            StudioObjectKind::RasterImage { loaded, .. } => (
                0.0_f64,
                0.0_f64,
                (loaded.work_width as f64).max(1.0),
                (loaded.work_height as f64).max(1.0),
            ),
            StudioObjectKind::SvgVector { .. }
            | StudioObjectKind::VectorShape { .. }
            | StudioObjectKind::VectorText { .. } => {
                if let Some((bmin, bmax)) = self.vector_doc.bounds() {
                    (
                        bmin.x,
                        bmin.y,
                        (bmax.x - bmin.x).max(1.0),
                        (bmax.y - bmin.y).max(1.0),
                    )
                } else {
                    return;
                }
            }
        };

        let cx = self.x as f64 + self.width as f64 * 0.5;
        let cy = self.y as f64 + self.height as f64 * 0.5;
        let unrotated = self.rotation_deg.abs() < 0.01;
        let rad = (self.rotation_deg as f64).to_radians();
        let cos_a = rad.cos();
        let sin_a = rad.sin();
        let fh = if self.flip_h { -1.0 } else { 1.0 };
        let fv = if self.flip_v { -1.0 } else { 1.0 };
        let w = self.width as f64;
        let h = self.height as f64;
        let inv_sw = 1.0 / src_w;
        let inv_sh = 1.0 / src_h;

        let map_pt = |pt: Point2| -> (f32, f32) {
            let nx = ((pt.x - src_min_x) * inv_sw - 0.5) * fh;
            let ny = ((pt.y - src_min_y) * inv_sh - 0.5) * fv;
            let lx = nx * w;
            let ly = ny * h;
            if unrotated {
                ((cx + lx) as f32, (cy + ly) as f32)
            } else {
                (
                    (cx + lx * cos_a - ly * sin_a) as f32,
                    (cy + lx * sin_a + ly * cos_a) as f32,
                )
            }
        };

        for poly in &self.vector_doc.polylines {
            if poly.len() < 2 {
                continue;
            }
            let mut prev = map_pt(poly[0]);
            for &pt in &poly[1..] {
                let cur = map_pt(pt);
                emit(prev.0, prev.1, cur.0, cur.1);
                prev = cur;
            }
        }
    }

    /// Map this object's vector polylines into Studio artboard pixel space (Y-down).
    pub fn mapped_artboard_polylines(&self) -> Vec<Polyline> {
        if !self.visible || self.vector_doc.is_empty() {
            return Vec::new();
        }
        let (src_min_x, src_min_y, src_w, src_h) = match &self.kind {
            StudioObjectKind::RasterImage { loaded, .. } => (
                0.0_f64,
                0.0_f64,
                (loaded.work_width as f64).max(1.0),
                (loaded.work_height as f64).max(1.0),
            ),
            StudioObjectKind::SvgVector { .. }
            | StudioObjectKind::VectorShape { .. }
            | StudioObjectKind::VectorText { .. } => {
                if let Some((bmin, bmax)) = self.vector_doc.bounds() {
                    (
                        bmin.x,
                        bmin.y,
                        (bmax.x - bmin.x).max(1.0),
                        (bmax.y - bmin.y).max(1.0),
                    )
                } else {
                    return Vec::new();
                }
            }
        };

        let cx = self.x as f64 + self.width as f64 * 0.5;
        let cy = self.y as f64 + self.height as f64 * 0.5;
        let rad = (self.rotation_deg as f64).to_radians();
        let cos_a = rad.cos();
        let sin_a = rad.sin();
        let fh = if self.flip_h { -1.0 } else { 1.0 };
        let fv = if self.flip_v { -1.0 } else { 1.0 };
        let w = self.width as f64;
        let h = self.height as f64;

        let mut out = Vec::with_capacity(self.vector_doc.polylines.len());
        for poly in &self.vector_doc.polylines {
            if poly.len() < 2 {
                continue;
            }
            let mapped = poly
                .iter()
                .map(|pt| {
                    let nx = ((pt.x - src_min_x) / src_w - 0.5) * w * fh;
                    let ny = ((pt.y - src_min_y) / src_h - 0.5) * h * fv;
                    let rx = nx * cos_a - ny * sin_a;
                    let ry = nx * sin_a + ny * cos_a;
                    Point2::new(cx + rx, cy + ry)
                })
                .collect();
            out.push(mapped);
        }
        out
    }

    /// Stamp this smart object permanently onto the Paint artboard so you can paint/erase over it.
    pub fn flatten_into_artboard(&self, ab: &mut StudioArtboard) {
        ab.push_undo();
        match &self.kind {
            StudioObjectKind::RasterImage { raw_image, .. } => {
                let tw = self.width.round().max(1.0) as u32;
                let th = self.height.round().max(1.0) as u32;
                let mut resized = raw_image.resize_exact(tw, th, image::imageops::FilterType::Triangle);
                if self.flip_h {
                    resized = resized.fliph();
                }
                if self.flip_v {
                    resized = resized.flipv();
                }
                let rgba = resized.to_rgba8();
                let (cx, cy) = self.center();
                let rad = (-self.rotation_deg).to_radians();
                let cos_a = rad.cos();
                let sin_a = rad.sin();
                let half_diag = (self.width * 0.5).hypot(self.height * 0.5).ceil() as i32;
                let x0 = (cx as i32 - half_diag).max(0);
                let y0 = (cy as i32 - half_diag).max(0);
                let x1 = (cx as i32 + half_diag).min(ab.width_px as i32 - 1);
                let y1 = (cy as i32 + half_diag).min(ab.height_px as i32 - 1);
                for py in y0..=y1 {
                    for px in x0..=x1 {
                        let dx = px as f32 - cx;
                        let dy = py as f32 - cy;
                        let lx = dx * cos_a - dy * sin_a + self.width * 0.5;
                        let ly = dx * sin_a + dy * cos_a + self.height * 0.5;
                        let sx = lx.round() as i32;
                        let sy = ly.round() as i32;
                        if sx >= 0 && sy >= 0 && (sx as u32) < tw && (sy as u32) < th {
                            let sp = rgba.get_pixel(sx as u32, sy as u32);
                            let a = sp[3] as f32 / 255.0;
                            if a > 0.02 {
                                ab.blend_pixel(px, py, Color32::from_rgb(sp[0], sp[1], sp[2]), a);
                            }
                        }
                    }
                }
            }
            StudioObjectKind::SvgVector { .. }
            | StudioObjectKind::VectorShape { .. }
            | StudioObjectKind::VectorText { .. } => {
                let polys = self.mapped_artboard_polylines();
                for poly in polys {
                    for w in poly.windows(2) {
                        ab.paint_stroke(
                            w[0].x as f32,
                            w[0].y as f32,
                            w[1].x as f32,
                            w[1].y as f32,
                            2,
                            Color32::BLACK,
                            false,
                        );
                    }
                }
            }
        }
        ab.mark_dirty();
    }
}

#[derive(Default)]
pub struct ObjectInspectorActions {
    pub revectorize_selected: bool,
    pub geometry_changed: bool,
    pub flatten_selected: bool,
    pub delete_selected: bool,
}

/// Full Image & SVG Customization Inspector shown whenever an imported object is selected!
pub fn draw_object_inspector(
    ui: &mut Ui,
    obj: &mut StudioObject,
    art_w: u32,
    art_h: u32,
) -> ObjectInspectorActions {
    let mut actions = ObjectInspectorActions::default();

    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(20, 26, 34))
        .show(ui, |ui| {
            // Header
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("[{}] {}", obj.badge(), obj.name))
                        .strong()
                        .color(Color32::from_rgb(120, 200, 255)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(RichText::new("Delete").color(Color32::from_rgb(245, 110, 105)))
                        .clicked()
                    {
                        actions.delete_selected = true;
                    }
                    if ui
                        .small_button("Flatten")
                        .on_hover_text("Merge onto Paint canvas so you can paint/erase over it")
                        .clicked()
                    {
                        actions.flatten_selected = true;
                    }
                });
            });

            // 1. Placement & Transform (for both Images & SVGs)
            ui.add_space(2.0);
            let mut geom_dirty = false;
            let aspect = obj.aspect_ratio();
            ui.horizontal(|ui| {
                ui.label("W:");
                if ui
                    .add(
                        egui::DragValue::new(&mut obj.width)
                            .range(16.0..=2400.0)
                            .speed(1.5)
                            .suffix("px"),
                    )
                    .changed()
                {
                    if obj.lock_aspect {
                        obj.height = (obj.width / aspect).clamp(16.0, 2400.0);
                    }
                    geom_dirty = true;
                }
                ui.label("H:");
                if ui
                    .add(
                        egui::DragValue::new(&mut obj.height)
                            .range(16.0..=2400.0)
                            .speed(1.5)
                            .suffix("px"),
                    )
                    .changed()
                {
                    if obj.lock_aspect {
                        obj.width = (obj.height * aspect).clamp(16.0, 2400.0);
                    }
                    geom_dirty = true;
                }
                if ui.small_button("Center").clicked() {
                    obj.x = ((art_w as f32 - obj.width) * 0.5).max(0.0);
                    obj.y = ((art_h as f32 - obj.height) * 0.5).max(0.0);
                    geom_dirty = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Rot:");
                geom_dirty |= ui
                    .add(
                        egui::DragValue::new(&mut obj.rotation_deg)
                            .range(0.0..=360.0)
                            .speed(1.0)
                            .suffix("°"),
                    )
                    .changed();
                if ui.small_button("+90°").clicked() {
                    obj.rotation_deg = (obj.rotation_deg + 90.0) % 360.0;
                    geom_dirty = true;
                }
                geom_dirty |= ui.checkbox(&mut obj.flip_h, "Flip H").changed();
                geom_dirty |= ui.checkbox(&mut obj.flip_v, "Flip V").changed();
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut obj.lock_aspect, "Lock Aspect");
                geom_dirty |= ui.checkbox(&mut obj.visible, "Visible").changed();
            });
            if geom_dirty {
                actions.geometry_changed = true;
            }

            ui.separator();

            // 2. Kind-Specific Compact Controls (NO duplicate preview or duplicate vector settings!)
            let path_count = obj.vector_doc.polylines.len();
            let doc_pts = obj.vector_doc.point_count();

            match &mut obj.kind {
                StudioObjectKind::RasterImage {
                    loaded,
                    vec_settings,
                    ..
                } => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}x{} | {} paths | {} pts",
                                loaded.work_width, loaded.work_height, path_count, doc_pts
                            ))
                            .small()
                            .monospace()
                            .color(Color32::from_rgb(56, 217, 169)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("Auto Thr")
                                .on_hover_text("Compute optimal Otsu threshold for this image")
                                .clicked()
                            {
                                vec_settings.threshold = loaded.compute_otsu_threshold(vec_settings);
                                actions.revectorize_selected = true;
                            }
                        });
                    });
                }
                StudioObjectKind::SvgVector {
                    source_path,
                    quality,
                    fill_shapes,
                    hatch_spacing_mm,
                } => {
                    let mut changed = false;
                    if source_path.is_some() {
                        ui.horizontal(|ui| {
                            ui.label("SVG Quality:");
                            egui::ComboBox::from_id_salt("obj_svg_qual")
                                .selected_text(quality.label())
                                .show_ui(ui, |ui| {
                                    for q in VectorQuality::ALL {
                                        changed |=
                                            ui.selectable_value(quality, q, q.label()).changed();
                                    }
                                });
                        });
                        changed |= ui
                            .checkbox(fill_shapes, "Hatch-Fill Closed Shapes")
                            .changed();
                        if *fill_shapes {
                            changed |= ui
                                .add(
                                    egui::Slider::new(hatch_spacing_mm, 0.2..=6.0)
                                        .text("Hatch Spacing")
                                        .suffix(" mm"),
                                )
                                .changed();
                        }
                    } else {
                        ui.label(
                            RichText::new("NC / G-Code Vector Toolpath")
                                .small()
                                .strong()
                                .color(Color32::from_rgb(130, 195, 250)),
                        );
                    }
                    ui.label(
                        RichText::new(format!("{path_count} paths | {doc_pts} pts"))
                            .small()
                            .monospace()
                            .color(Color32::from_rgb(56, 217, 169)),
                    );
                    if changed {
                        actions.revectorize_selected = true;
                    }
                }
                StudioObjectKind::VectorShape {
                    shape,
                    border_thickness,
                    fill_shapes,
                    hatch_spacing_px,
                    ..
                } => {
                    let mut changed = false;
                    ui.label(
                        RichText::new(format!(
                            "Pure Vector {} | {path_count} paths | {doc_pts} pts",
                            shape.label()
                        ))
                        .small()
                        .monospace()
                        .color(Color32::from_rgb(56, 217, 169)),
                    );
                    changed |= ui
                        .add(
                            egui::Slider::new(border_thickness, 1..=12)
                                .text("Border Thickness")
                                .suffix(" passes"),
                        )
                        .changed();
                    changed |= ui
                        .checkbox(fill_shapes, "Hatch-Fill Shape (Vector)")
                        .changed();
                    if *fill_shapes {
                        changed |= ui
                            .add(
                                egui::Slider::new(hatch_spacing_px, 2.0..=24.0)
                                    .text("Hatch Spacing")
                                    .suffix(" px"),
                            )
                            .changed();
                    }
                    if changed {
                        actions.revectorize_selected = true;
                    }
                }
                StudioObjectKind::VectorText {
                    text,
                    font,
                    font_size_px,
                    letter_spacing,
                    italic,
                    underline,
                    strikethrough,
                    fill_outline,
                } => {
                    let mut changed = false;
                    ui.label(
                        RichText::new("Live Vector Text Editor")
                            .small()
                            .strong()
                            .color(Color32::from_rgb(241, 196, 15)),
                    );
                    changed |= ui
                        .add(
                            egui::TextEdit::multiline(text)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .hint_text("Type text..."),
                        )
                        .changed();
                    ui.horizontal(|ui| {
                        ui.label("Font:");
                        egui::ComboBox::from_id_salt("obj_text_font")
                            .selected_text(font.label())
                            .width(ui.available_width() - 8.0)
                            .show_ui(ui, |ui| {
                                for f in SketchFont::ALL {
                                    changed |= ui.selectable_value(font, f, f.label()).changed();
                                }
                            });
                    });
                    changed |= ui
                        .add(
                            egui::Slider::new(font_size_px, 10.0..=180.0)
                                .text("Size")
                                .suffix(" px"),
                        )
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(letter_spacing, 0.5..=2.2).text("Spacing"))
                        .changed();
                    ui.horizontal_wrapped(|ui| {
                        changed |= ui.checkbox(italic, "Italic").changed();
                        changed |= ui.checkbox(underline, "Underline").changed();
                        changed |= ui.checkbox(strikethrough, "Strike").changed();
                        if !font.is_single_stroke() {
                            changed |= ui.checkbox(fill_outline, "Hatch Fill").changed();
                        }
                    });
                    ui.label(
                        RichText::new(format!("{path_count} strokes | {doc_pts} pts"))
                            .small()
                            .monospace()
                            .color(Color32::from_rgb(56, 217, 169)),
                    );
                    if changed {
                        actions.revectorize_selected = true;
                    }
                }
            }
        });

    actions
}

fn rgba_to_tex(ctx: &Context, name: &str, img: &image::RgbaImage) -> TextureHandle {
    let size = [img.width() as usize, img.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    ctx.load_texture(name, color_image, TextureOptions::LINEAR)
}
