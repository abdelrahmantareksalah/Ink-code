use std::collections::HashMap;
use std::path::Path;

use image::{DynamicImage, GenericImageView, RgbaImage};

use crate::types::{Point2, Polyline, VectorDocument};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorizeMode {
    OutlineContours,
    EdgeTrace,
    CenterlineSkeleton,
    HorizontalHatch,
    CrossHatchShading,
}

impl VectorizeMode {
    pub const ALL: [VectorizeMode; 5] = [
        VectorizeMode::OutlineContours,
        VectorizeMode::EdgeTrace,
        VectorizeMode::CenterlineSkeleton,
        VectorizeMode::HorizontalHatch,
        VectorizeMode::CrossHatchShading,
    ];

    pub fn label(self) -> &'static str {
        match self {
            VectorizeMode::OutlineContours => "Vectorize (Outline Contours)",
            VectorizeMode::EdgeTrace => "Edge Trace (Line Art)",
            VectorizeMode::CenterlineSkeleton => "Centerline (Single-Stroke)",
            VectorizeMode::HorizontalHatch => "Line-to-Line (Horizontal Hatch)",
            VectorizeMode::CrossHatchShading => "Cross-Hatch Shading (Photo)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            VectorizeMode::OutlineContours => "Traces sharp outlines around dark regions (great for logos, icons, text).",
            VectorizeMode::EdgeTrace => "Extracts Sobel edges for crisp sketches and technical drawings.",
            VectorizeMode::CenterlineSkeleton => "Thins strokes to 1px centerlines for single-pass pen drawing.",
            VectorizeMode::HorizontalHatch => "LaserGRBL-style horizontal scanlines for filled shapes and silhouettes.",
            VectorizeMode::CrossHatchShading => "Multi-angle (0/45/-45/90 deg) tonal hatching for portraits and photos.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailPreset {
    Low,
    Medium,
    High,
}

impl DetailPreset {
    pub const ALL: [DetailPreset; 3] = [
        DetailPreset::Low,
        DetailPreset::Medium,
        DetailPreset::High,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DetailPreset::Low => "Low (Fast)",
            DetailPreset::Medium => "Medium",
            DetailPreset::High => "High (Fine)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct VectorizeSettings {
    pub mode: VectorizeMode,
    /// Threshold 0..=255 (pixels darker than threshold are ink)
    pub threshold: u8,
    /// Brightness shift -100..=100
    pub brightness: i32,
    /// Contrast multiplier 0.2..=3.0
    pub contrast: f32,
    /// Invert light/dark before vectorizing
    pub invert: bool,
    /// Box blur passes (0..=4) for noise suppression
    pub blur_radius: u8,
    /// RDP simplification tolerance in pixels (0.0..=8.0)
    pub simplify_epsilon: f64,
    /// Chaikin smoothing iterations (0..=3)
    pub smooth_passes: u8,
    /// Discard tiny speckle paths shorter than this many pixels
    pub min_path_length_px: f64,
    /// Line spacing in pixels for Hatch / Cross-Hatch / Solid Fill modes
    pub hatch_spacing_px: f64,
    /// Also hatch-fill inside Outline Contours
    pub fill_outlines: bool,
    /// Maximum working image dimension (px) for ultra-fast vectorization
    pub max_working_dim: u32,
}

impl VectorizeSettings {
    pub fn apply_preset(&mut self, preset: DetailPreset) {
        match preset {
            DetailPreset::Low => {
                self.blur_radius = 2;
                self.simplify_epsilon = 2.5;
                self.smooth_passes = 1;
                self.min_path_length_px = 12.0;
                self.hatch_spacing_px = 9.0;
            }
            DetailPreset::Medium => {
                self.blur_radius = 1;
                self.simplify_epsilon = 1.0;
                self.smooth_passes = 1;
                self.min_path_length_px = 4.0;
                self.hatch_spacing_px = 5.0;
            }
            DetailPreset::High => {
                self.blur_radius = 0;
                self.simplify_epsilon = 0.35;
                self.smooth_passes = 2;
                self.min_path_length_px = 1.5;
                self.hatch_spacing_px = 3.0;
            }
        }
    }

    pub fn matching_preset(&self) -> Option<DetailPreset> {
        if self.blur_radius == 2
            && (self.simplify_epsilon - 2.5).abs() < 0.01
            && self.smooth_passes == 1
            && (self.min_path_length_px - 12.0).abs() < 0.01
        {
            Some(DetailPreset::Low)
        } else if self.blur_radius == 1
            && (self.simplify_epsilon - 1.0).abs() < 0.01
            && self.smooth_passes == 1
            && (self.min_path_length_px - 4.0).abs() < 0.01
        {
            Some(DetailPreset::Medium)
        } else if self.blur_radius == 0
            && (self.simplify_epsilon - 0.35).abs() < 0.01
            && self.smooth_passes == 2
            && (self.min_path_length_px - 1.5).abs() < 0.01
        {
            Some(DetailPreset::High)
        } else {
            None
        }
    }
}

impl Default for VectorizeSettings {
    fn default() -> Self {
        Self {
            mode: VectorizeMode::OutlineContours,
            threshold: 128,
            brightness: 0,
            contrast: 1.0,
            invert: false,
            blur_radius: 1,
            simplify_epsilon: 1.0,
            smooth_passes: 1,
            min_path_length_px: 4.0,
            hatch_spacing_px: 5.0,
            fill_outlines: false,
            max_working_dim: 900,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedRasterImage {
    pub file_name: String,
    pub original_width: u32,
    pub original_height: u32,
    pub work_width: u32,
    pub work_height: u32,
    /// Working grayscale luma [0..255], row-major (work_width * work_height)
    pub base_luma: Vec<u8>,
    /// RGBA thumbnail for UI display (max 360px)
    pub preview_orig_rgba: RgbaImage,
}

impl LoadedRasterImage {
    pub fn load_from_path(path: &Path, max_working_dim: u32) -> Result<Self, String> {
        let img = image::open(path).map_err(|e| format!("Failed to open image: {e}"))?;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image")
            .to_string();
        Ok(Self::from_dynamic_image(img, file_name, max_working_dim))
    }

    pub fn from_dynamic_image(
        img: DynamicImage,
        file_name: String,
        max_working_dim: u32,
    ) -> Self {
        let (orig_w, orig_h) = img.dimensions();
        let max_dim = max_working_dim.max(64);
        let work_img = if orig_w > max_dim || orig_h > max_dim {
            img.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
        } else {
            img.clone()
        };

        let rgba_work = work_img.to_rgba8();
        let (work_w, work_h) = rgba_work.dimensions();

        // Alpha-composite onto white paper background before computing luminance
        let mut base_luma = Vec::with_capacity((work_w * work_h) as usize);
        for px in rgba_work.pixels() {
            let a = px[3] as f32 / 255.0;
            let r = px[0] as f32 * a + 255.0 * (1.0 - a);
            let g = px[1] as f32 * a + 255.0 * (1.0 - a);
            let b = px[2] as f32 * a + 255.0 * (1.0 - a);
            let y = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 255.0) as u8;
            base_luma.push(y);
        }

        let preview_orig_rgba = work_img
            .resize(320, 240, image::imageops::FilterType::Triangle)
            .to_rgba8();

        Self {
            file_name,
            original_width: orig_w,
            original_height: orig_h,
            work_width: work_w,
            work_height: work_h,
            base_luma,
            preview_orig_rgba,
        }
    }

    /// Compute optimal binary threshold using Otsu's method.
    pub fn compute_otsu_threshold(&self, settings: &VectorizeSettings) -> u8 {
        let luma = preprocess_luma(
            &self.base_luma,
            self.work_width as usize,
            self.work_height as usize,
            settings,
        );
        otsu_threshold(&luma)
    }

    /// Generate a processed preview RGBA image (matching preview_orig_rgba dimensions) showing threshold/shading.
    pub fn generate_processed_preview(&self, settings: &VectorizeSettings) -> RgbaImage {
        let w = self.work_width as usize;
        let h = self.work_height as usize;
        let luma = preprocess_luma(&self.base_luma, w, h, settings);

        let mut full = RgbaImage::new(self.work_width, self.work_height);
        for y in 0..h {
            for x in 0..w {
                let v = luma[y * w + x];
                let px = match settings.mode {
                    VectorizeMode::CrossHatchShading => {
                        let q = if v < settings.threshold / 3 {
                            30
                        } else if v < (settings.threshold as u16 * 2 / 3) as u8 {
                            95
                        } else if v < settings.threshold {
                            165
                        } else {
                            245
                        };
                        [q, q, q, 255]
                    }
                    _ => {
                        if v < settings.threshold {
                            [20, 28, 36, 255]
                        } else {
                            [242, 244, 248, 255]
                        }
                    }
                };
                full.put_pixel(x as u32, y as u32, image::Rgba(px));
            }
        }

        DynamicImage::ImageRgba8(full)
            .resize(320, 240, image::imageops::FilterType::Triangle)
            .to_rgba8()
    }
}

/// Convert a loaded PNG/JPEG raster image into a `VectorDocument`.
pub fn vectorize_image(image: &LoadedRasterImage, settings: &VectorizeSettings) -> VectorDocument {
    let w = image.work_width as usize;
    let h = image.work_height as usize;
    let luma = preprocess_luma(&image.base_luma, w, h, settings);

    let mut raw_polylines = match settings.mode {
        VectorizeMode::OutlineContours => {
            let mut polys = trace_marching_squares(&luma, w, h, settings.threshold);
            if settings.fill_outlines {
                let mut fills = generate_horizontal_hatch(
                    &luma,
                    w,
                    h,
                    settings.threshold,
                    settings.hatch_spacing_px.max(2.0),
                );
                polys.append(&mut fills);
            }
            polys
        }
        VectorizeMode::EdgeTrace => trace_sobel_edges(&luma, w, h, settings.threshold),
        VectorizeMode::CenterlineSkeleton => {
            trace_centerline_skeleton(&luma, w, h, settings.threshold)
        }
        VectorizeMode::HorizontalHatch => generate_horizontal_hatch(
            &luma,
            w,
            h,
            settings.threshold,
            settings.hatch_spacing_px.max(2.0),
        ),
        VectorizeMode::CrossHatchShading => generate_cross_hatch(
            &luma,
            w,
            h,
            settings.threshold,
            settings.hatch_spacing_px.max(2.5),
        ),
    };

    // Apply smoothing, RDP simplification, and minimum length filter
    let is_hatch_mode = matches!(
        settings.mode,
        VectorizeMode::HorizontalHatch | VectorizeMode::CrossHatchShading
    );

    let mut cleaned = Vec::with_capacity(raw_polylines.len());
    for mut poly in raw_polylines.drain(..) {
        if poly.len() < 2 {
            continue;
        }
        if !is_hatch_mode {
            for _ in 0..settings.smooth_passes {
                poly = chaikin_smooth(&poly);
            }
            if settings.simplify_epsilon > 0.01 {
                poly = rdp_simplify(&poly, settings.simplify_epsilon);
            }
        }
        if polyline_length(&poly) >= settings.min_path_length_px && poly.len() >= 2 {
            cleaned.push(poly);
        }
    }

    VectorDocument {
        polylines: cleaned,
        source_width: image.work_width as f64,
        source_height: image.work_height as f64,
        source_name: image.file_name.clone(),
        y_down: true,
    }
}

fn preprocess_luma(
    base: &[u8],
    w: usize,
    h: usize,
    settings: &VectorizeSettings,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(base.len());
    let brightness = settings.brightness as f32;
    let contrast = settings.contrast;

    for &px in base {
        let mut v = ((px as f32 - 128.0) * contrast + 128.0 + brightness).clamp(0.0, 255.0);
        if settings.invert {
            v = 255.0 - v;
        }
        out.push(v as u8);
    }

    if settings.blur_radius > 0 && w >= 3 && h >= 3 {
        let r = settings.blur_radius.min(4) as usize;
        out = box_blur(&out, w, h, r);
    }

    out
}

fn box_blur(src: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    // Separable horizontal then vertical box blur (O(N))
    let mut tmp = vec![0u8; w * h];
    let mut dst = vec![0u8; w * h];

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let mut sum = 0u32;
            for xi in x0..=x1 {
                sum += src[row + xi] as u32;
            }
            tmp[row + x] = (sum / (x1 - x0 + 1) as u32) as u8;
        }
    }

    for x in 0..w {
        for y in 0..h {
            let y0 = y.saturating_sub(radius);
            let y1 = (y + radius).min(h - 1);
            let mut sum = 0u32;
            for yi in y0..=y1 {
                sum += tmp[yi * w + x] as u32;
            }
            dst[y * w + x] = (sum / (y1 - y0 + 1) as u32) as u8;
        }
    }

    dst
}

pub fn otsu_threshold(luma: &[u8]) -> u8 {
    if luma.is_empty() {
        return 128;
    }
    let mut hist = [0u64; 256];
    for &v in luma {
        hist[v as usize] += 1;
    }
    let total = luma.len() as f64;
    let mut sum_all = 0.0f64;
    for (i, &count) in hist.iter().enumerate() {
        sum_all += (i as f64) * (count as f64);
    }

    let mut sum_bg = 0.0f64;
    let mut w_bg = 0.0f64;
    let mut max_var = -1.0f64;
    let mut best_t = 128u8;

    for (t, &count) in hist.iter().enumerate() {
        w_bg += count as f64;
        if w_bg == 0.0 {
            continue;
        }
        let w_fg = total - w_bg;
        if w_fg == 0.0 {
            break;
        }
        sum_bg += (t as f64) * (count as f64);
        let m_bg = sum_bg / w_bg;
        let m_fg = (sum_all - sum_bg) / w_fg;
        let diff = m_bg - m_fg;
        let var_between = w_bg * w_fg * diff * diff;
        if var_between > max_var {
            max_var = var_between;
            best_t = t as u8;
        }
    }
    best_t
}

/// Mode 1: Marching Squares contour extraction with sub-pixel edge interpolation & loop stitching.
fn trace_marching_squares(luma: &[u8], w: usize, h: usize, threshold: u8) -> Vec<Polyline> {
    if w < 2 || h < 2 {
        return Vec::new();
    }
    // Pad by 1 pixel of white (255) on all sides so contours touching the border close cleanly!
    let pw = w + 2;
    let ph = h + 2;
    let mut grid = vec![255.0f64; pw * ph];
    for y in 0..h {
        for x in 0..w {
            grid[(y + 1) * pw + (x + 1)] = luma[y * w + x] as f64;
        }
    }

    let iso = threshold as f64;
    let mut segments: Vec<(Point2, Point2)> = Vec::new();

    let interp = |v1: f64, v2: f64| -> f64 {
        let denom = v2 - v1;
        if denom.abs() < 1e-6 {
            0.5
        } else {
            ((iso - v1) / denom).clamp(0.05, 0.95)
        }
    };

    for y in 0..(ph - 1) {
        for x in 0..(pw - 1) {
            let v00 = grid[y * pw + x];
            let v10 = grid[y * pw + x + 1];
            let v11 = grid[(y + 1) * pw + x + 1];
            let v01 = grid[(y + 1) * pw + x];

            // Dark (< iso) is "inside"
            let mut idx = 0u8;
            if v00 < iso {
                idx |= 1;
            }
            if v10 < iso {
                idx |= 2;
            }
            if v11 < iso {
                idx |= 4;
            }
            if v01 < iso {
                idx |= 8;
            }
            if idx == 0 || idx == 15 {
                continue;
            }

            // Coordinates shifted by -1 to undo padding
            let fx = x as f64 - 0.5;
            let fy = y as f64 - 0.5;

            let top = Point2::new(fx + interp(v00, v10), fy);
            let right = Point2::new(fx + 1.0, fy + interp(v10, v11));
            let bottom = Point2::new(fx + interp(v01, v11), fy + 1.0);
            let left = Point2::new(fx, fy + interp(v00, v01));

            match idx {
                1 | 14 => segments.push((left, top)),
                2 | 13 => segments.push((top, right)),
                3 | 12 => segments.push((left, right)),
                4 | 11 => segments.push((right, bottom)),
                5 => {
                    segments.push((left, bottom));
                    segments.push((top, right));
                }
                6 | 9 => segments.push((top, bottom)),
                7 | 8 => segments.push((left, bottom)),
                10 => {
                    segments.push((left, top));
                    segments.push((right, bottom));
                }
                _ => {}
            }
        }
    }

    stitch_segments(segments)
}

fn quantize(pt: Point2) -> (i64, i64) {
    ((pt.x * 100.0).round() as i64, (pt.y * 100.0).round() as i64)
}

fn stitch_segments(segments: Vec<(Point2, Point2)>) -> Vec<Polyline> {
    if segments.is_empty() {
        return Vec::new();
    }

    let mut adj: HashMap<(i64, i64), Vec<usize>> = HashMap::with_capacity(segments.len() * 2);
    for (idx, (a, b)) in segments.iter().enumerate() {
        adj.entry(quantize(*a)).or_default().push(idx);
        adj.entry(quantize(*b)).or_default().push(idx);
    }

    let mut used = vec![false; segments.len()];
    let mut polylines = Vec::new();

    for start_idx in 0..segments.len() {
        if used[start_idx] {
            continue;
        }
        used[start_idx] = true;
        let (a, b) = segments[start_idx];
        let mut chain = vec![a, b];

        // Extend forward from end
        loop {
            let tail_key = quantize(*chain.last().unwrap());
            let next_seg = adj
                .get(&tail_key)
                .and_then(|list| list.iter().copied().find(|&i| !used[i]));
            let Some(seg_idx) = next_seg else {
                break;
            };
            used[seg_idx] = true;
            let (p1, p2) = segments[seg_idx];
            if quantize(p1) == tail_key {
                chain.push(p2);
            } else {
                chain.push(p1);
            }
        }

        // Extend backward from front
        chain.reverse();
        loop {
            let tail_key = quantize(*chain.last().unwrap());
            let next_seg = adj
                .get(&tail_key)
                .and_then(|list| list.iter().copied().find(|&i| !used[i]));
            let Some(seg_idx) = next_seg else {
                break;
            };
            used[seg_idx] = true;
            let (p1, p2) = segments[seg_idx];
            if quantize(p1) == tail_key {
                chain.push(p2);
            } else {
                chain.push(p1);
            }
        }

        polylines.push(chain);
    }

    polylines
}

/// Mode 2: Sobel edge detection + non-maximum suppression + 8-neighbor tracing.
fn trace_sobel_edges(luma: &[u8], w: usize, h: usize, threshold: u8) -> Vec<Polyline> {
    if w < 3 || h < 3 {
        return Vec::new();
    }

    let mut mag = vec![0.0f32; w * h];
    let mut gx_arr = vec![0.0f32; w * h];
    let mut gy_arr = vec![0.0f32; w * h];

    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let p = |dx: isize, dy: isize| -> f32 {
                luma[((y as isize + dy) as usize) * w + ((x as isize + dx) as usize)] as f32
            };
            let gx = -p(-1, -1) + p(1, -1) - 2.0 * p(-1, 0) + 2.0 * p(1, 0) - p(-1, 1) + p(1, 1);
            let gy = -p(-1, -1) - 2.0 * p(0, -1) - p(1, -1) + p(-1, 1) + 2.0 * p(0, 1) + p(1, 1);
            let idx = y * w + x;
            gx_arr[idx] = gx;
            gy_arr[idx] = gy;
            mag[idx] = (gx * gx + gy * gy).sqrt();
        }
    }

    // Map user threshold (0..255) to edge sensitivity (higher threshold => fewer edges, lower => more)
    // Actually invert intuition so dragging threshold slider behaves smoothly:
    let edge_thresh = (255.0 - threshold as f32).max(15.0) * 1.4;
    let mut binary = vec![false; w * h];

    // Non-maximum suppression for crisp 1px edges
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            let m = mag[idx];
            if m < edge_thresh {
                continue;
            }
            let angle = gy_arr[idx].atan2(gx_arr[idx]).to_degrees().rem_euclid(180.0);
            let (m1, m2) = if !(22.5..157.5).contains(&angle) {
                (mag[idx - 1], mag[idx + 1])
            } else if angle < 67.5 {
                (mag[(y - 1) * w + x + 1], mag[(y + 1) * w + x - 1])
            } else if angle < 112.5 {
                (mag[(y - 1) * w + x], mag[(y + 1) * w + x])
            } else {
                (mag[(y - 1) * w + x - 1], mag[(y + 1) * w + x + 1])
            };
            if m >= m1 && m >= m2 {
                binary[idx] = true;
            }
        }
    }

    trace_binary_pixels(&mut binary, w, h)
}

/// Mode 3: Zhang-Suen morphological thinning -> 1px centerline skeleton tracing.
fn trace_centerline_skeleton(luma: &[u8], w: usize, h: usize, threshold: u8) -> Vec<Polyline> {
    if w < 3 || h < 3 {
        return Vec::new();
    }

    let mut img: Vec<u8> = luma
        .iter()
        .map(|&v| if v < threshold { 1 } else { 0 })
        .collect();

    // Clear 1px border
    for x in 0..w {
        img[x] = 0;
        img[(h - 1) * w + x] = 0;
    }
    for y in 0..h {
        img[y * w] = 0;
        img[y * w + (w - 1)] = 0;
    }

    let mut to_remove = Vec::new();
    let max_iters = 60;

    for _ in 0..max_iters {
        let mut changed = false;

        for step in 0..2 {
            to_remove.clear();
            for y in 1..(h - 1) {
                let row = y * w;
                for x in 1..(w - 1) {
                    let idx = row + x;
                    if img[idx] == 0 {
                        continue;
                    }
                    let p2 = img[idx - w];
                    let p3 = img[idx - w + 1];
                    let p4 = img[idx + 1];
                    let p5 = img[idx + w + 1];
                    let p6 = img[idx + w];
                    let p7 = img[idx + w - 1];
                    let p8 = img[idx - 1];
                    let p9 = img[idx - w - 1];

                    let b = p2 + p3 + p4 + p5 + p6 + p7 + p8 + p9;
                    if !(2..=6).contains(&b) {
                        continue;
                    }

                    let a = (p2 == 0 && p3 == 1) as u8
                        + (p3 == 0 && p4 == 1) as u8
                        + (p4 == 0 && p5 == 1) as u8
                        + (p5 == 0 && p6 == 1) as u8
                        + (p6 == 0 && p7 == 1) as u8
                        + (p7 == 0 && p8 == 1) as u8
                        + (p8 == 0 && p9 == 1) as u8
                        + (p9 == 0 && p2 == 1) as u8;

                    if a != 1 {
                        continue;
                    }

                    let cond = if step == 0 {
                        (p2 * p4 * p6 == 0) && (p4 * p6 * p8 == 0)
                    } else {
                        (p2 * p4 * p8 == 0) && (p2 * p6 * p8 == 0)
                    };

                    if cond {
                        to_remove.push(idx);
                    }
                }
            }

            if !to_remove.is_empty() {
                changed = true;
                for &idx in &to_remove {
                    img[idx] = 0;
                }
            }
        }

        if !changed {
            break;
        }
    }

    let mut binary: Vec<bool> = img.into_iter().map(|v| v != 0).collect();
    trace_binary_pixels(&mut binary, w, h)
}

/// Traces 8-connected binary pixel curves into continuous polylines, preferring endpoints first.
fn trace_binary_pixels(binary: &mut [bool], w: usize, h: usize) -> Vec<Polyline> {
    const DIRS: [(isize, isize); 8] = [
        (1, 0),
        (0, 1),
        (-1, 0),
        (0, -1),
        (1, 1),
        (-1, 1),
        (-1, -1),
        (1, -1),
    ];

    let count_neighbors = |bin: &[bool], x: usize, y: usize| -> usize {
        let mut c = 0;
        for &(dx, dy) in &DIRS {
            let nx = x as isize + dx;
            let ny = y as isize + dy;
            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                if bin[(ny as usize) * w + (nx as usize)] {
                    c += 1;
                }
            }
        }
        c
    };

    let mut polylines = Vec::new();

    // Pass 1: start from endpoints (degree == 1), Pass 2: remaining closed loops
    for pass in 0..2 {
        for sy in 0..h {
            for sx in 0..w {
                if !binary[sy * w + sx] {
                    continue;
                }
                if pass == 0 && count_neighbors(binary, sx, sy) != 1 {
                    continue;
                }

                let mut poly = Vec::new();
                let mut cx = sx;
                let mut cy = sy;
                binary[cy * w + cx] = false;
                poly.push(Point2::new(cx as f64, cy as f64));

                let mut prev_dir: Option<(isize, isize)> = None;

                loop {
                    // Prefer continuing in the same direction for cleaner paths at junctions
                    let mut best_next: Option<(usize, usize, (isize, isize), i32)> = None;
                    for &(dx, dy) in &DIRS {
                        let nx = cx as isize + dx;
                        let ny = cy as isize + dy;
                        if nx < 0 || ny < 0 || (nx as usize) >= w || (ny as usize) >= h {
                            continue;
                        }
                        let (ux, uy) = (nx as usize, ny as usize);
                        if !binary[uy * w + ux] {
                            continue;
                        }
                        let is_ortho = (dx == 0 || dy == 0) as i32;
                        let align = if let Some((pdx, pdy)) = prev_dir {
                            (pdx * dx + pdy * dy) as i32 * 4
                        } else {
                            0
                        };
                        let score = align + is_ortho;
                        if best_next.map_or(true, |b| score > b.3) {
                            best_next = Some((ux, uy, (dx, dy), score));
                        }
                    }

                    if let Some((nx, ny, dir, _)) = best_next {
                        binary[ny * w + nx] = false;
                        poly.push(Point2::new(nx as f64, ny as f64));
                        cx = nx;
                        cy = ny;
                        prev_dir = Some(dir);
                    } else {
                        break;
                    }
                }

                if poly.len() >= 2 {
                    polylines.push(poly);
                }
            }
        }
    }

    polylines
}

/// Mode 4: LaserGRBL-style horizontal line-to-line scanline hatching (bidirectional).
fn generate_horizontal_hatch(
    luma: &[u8],
    w: usize,
    h: usize,
    threshold: u8,
    spacing_px: f64,
) -> Vec<Polyline> {
    let step = spacing_px.max(1.5);
    let mut polylines = Vec::new();
    let mut y = step * 0.5;
    let mut reverse = false;

    while (y as usize) < h {
        let yi = y as usize;
        let row = yi * w;
        let mut x = 0usize;
        let mut row_segments: Vec<Polyline> = Vec::new();

        while x < w {
            if luma[row + x] < threshold {
                let start_x = x;
                while x < w && luma[row + x] < threshold {
                    x += 1;
                }
                let end_x = x - 1;
                if end_x > start_x {
                    row_segments.push(vec![
                        Point2::new(start_x as f64, y),
                        Point2::new(end_x as f64, y),
                    ]);
                }
            } else {
                x += 1;
            }
        }

        if reverse {
            row_segments.reverse();
            for seg in &mut row_segments {
                seg.reverse();
            }
        }
        polylines.extend(row_segments);

        y += step;
        reverse = !reverse;
    }

    polylines
}

/// Mode 5: Multi-angle tonal cross-hatching (0°, 45°, -45°, 90°) for grayscale photos.
fn generate_cross_hatch(
    luma: &[u8],
    w: usize,
    h: usize,
    threshold: u8,
    spacing_px: f64,
) -> Vec<Polyline> {
    let t = threshold.max(30) as f64;
    let layers: [(f64, u8); 4] = [
        (0.0, t as u8),
        (45.0, (t * 0.72) as u8),
        (-45.0, (t * 0.48) as u8),
        (90.0, (t * 0.25) as u8),
    ];

    let mut result = Vec::new();
    let step = spacing_px.max(2.5);
    let diag = (w as f64).hypot(h as f64);
    let cx = w as f64 * 0.5;
    let cy = h as f64 * 0.5;

    for (angle_deg, layer_thresh) in layers {
        let rad = angle_deg.to_radians();
        let cos_a = rad.cos();
        let sin_a = rad.sin();
        // Line direction (cos_a, sin_a), perpendicular (-sin_a, cos_a)
        let mut offset = -diag * 0.5;
        let mut reverse = false;

        while offset <= diag * 0.5 {
            let mut segs: Vec<Polyline> = Vec::new();
            let mut s = -diag * 0.5;
            let mut in_run = false;
            let mut run_start = Point2::new(0.0, 0.0);
            let mut run_end = Point2::new(0.0, 0.0);

            while s <= diag * 0.5 {
                let px = cx + s * cos_a - offset * sin_a;
                let py = cy + s * sin_a + offset * cos_a;
                let ix = px.round() as isize;
                let iy = py.round() as isize;

                let is_dark = if ix >= 0 && iy >= 0 && (ix as usize) < w && (iy as usize) < h {
                    luma[(iy as usize) * w + (ix as usize)] < layer_thresh
                } else {
                    false
                };

                if is_dark {
                    let pt = Point2::new(px, py);
                    if !in_run {
                        run_start = pt;
                        in_run = true;
                    }
                    run_end = pt;
                } else if in_run {
                    if run_start.dist(run_end) >= 1.5 {
                        segs.push(vec![run_start, run_end]);
                    }
                    in_run = false;
                }
                s += 1.0;
            }

            if in_run && run_start.dist(run_end) >= 1.5 {
                segs.push(vec![run_start, run_end]);
            }

            if reverse {
                segs.reverse();
                for seg in &mut segs {
                    seg.reverse();
                }
            }
            result.extend(segs);
            offset += step;
            reverse = !reverse;
        }
    }

    result
}

/// Chaikin's corner-cutting curve smoothing algorithm.
pub fn chaikin_smooth(points: &[Point2]) -> Polyline {
    if points.len() < 3 {
        return points.to_vec();
    }
    let closed = points.first().unwrap().dist(*points.last().unwrap()) < 1.5;
    let mut out = Vec::with_capacity(points.len() * 2);

    if !closed {
        out.push(points[0]);
    }

    let n = points.len();
    for i in 0..(n - 1) {
        let p0 = points[i];
        let p1 = points[i + 1];
        let q = Point2::new(0.75 * p0.x + 0.25 * p1.x, 0.75 * p0.y + 0.25 * p1.y);
        let r = Point2::new(0.25 * p0.x + 0.75 * p1.x, 0.25 * p0.y + 0.75 * p1.y);
        out.push(q);
        out.push(r);
    }

    if closed {
        if let Some(&first) = out.first() {
            out.push(first);
        }
    } else {
        out.push(*points.last().unwrap());
    }

    out
}

/// Ramer-Douglas-Peucker polyline simplification.
pub fn rdp_simplify(points: &[Point2], epsilon: f64) -> Polyline {
    if points.len() < 3 || epsilon <= 0.0 {
        return points.to_vec();
    }

    let first = points[0];
    let last = *points.last().unwrap();
    let mut dmax = 0.0;
    let mut idx = 0usize;

    for (i, &pt) in points.iter().enumerate().take(points.len() - 1).skip(1) {
        let d = perpendicular_distance(pt, first, last);
        if d > dmax {
            dmax = d;
            idx = i;
        }
    }

    if dmax > epsilon {
        let mut left = rdp_simplify(&points[..=idx], epsilon);
        let right = rdp_simplify(&points[idx..], epsilon);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![first, last]
    }
}

fn perpendicular_distance(pt: Point2, start: Point2, end: Point2) -> f64 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = dx.hypot(dy);
    if len < 1e-9 {
        return pt.dist(start);
    }
    ((dy * pt.x - dx * pt.y + end.x * start.y - end.y * start.x).abs()) / len
}

pub fn polyline_length(poly: &[Point2]) -> f64 {
    poly.windows(2).map(|w| w[0].dist(w[1])).sum()
}

/// Scanline hatch fill for closed vector polylines (even-odd winding rule).
pub fn generate_polygon_hatch(polylines: &[Polyline], step_size: f64) -> Vec<Polyline> {
    if polylines.is_empty() || step_size <= 0.0 {
        return Vec::new();
    }

    let mut ymin = f64::INFINITY;
    let mut ymax = f64::NEG_INFINITY;
    for poly in polylines {
        for pt in poly {
            ymin = ymin.min(pt.y);
            ymax = ymax.max(pt.y);
        }
    }
    if !ymin.is_finite() || !ymax.is_finite() || ymax <= ymin {
        return Vec::new();
    }

    let height = ymax - ymin;
    let effective_step = step_size.max(height / 450.0);
    let mut hatches = Vec::new();
    let mut curr_y = ymin + effective_step * 0.5;
    let mut reverse = false;

    while curr_y < ymax {
        let mut intersections = Vec::new();

        for poly in polylines {
            let n = poly.len();
            if n < 3 {
                continue;
            }
            for i in 0..n {
                let p1 = poly[i];
                let p2 = poly[(i + 1) % n];
                let (y1, y2) = (p1.y, p2.y);
                if (y1 <= curr_y && curr_y < y2) || (y2 <= curr_y && curr_y < y1) {
                    let dy = y2 - y1;
                    if dy.abs() > 1e-6 {
                        let x_int = p1.x + (curr_y - y1) * (p2.x - p1.x) / dy;
                        intersections.push(x_int);
                    }
                }
            }
        }

        intersections.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let mut row_hatches = Vec::new();
        for pair in intersections.chunks_exact(2) {
            let (x_start, x_end) = (pair[0], pair[1]);
            if (x_end - x_start).abs() > 0.08 {
                row_hatches.push(vec![Point2::new(x_start, curr_y), Point2::new(x_end, curr_y)]);
            }
        }

        if reverse {
            row_hatches.reverse();
            for h in &mut row_hatches {
                h.reverse();
            }
        }
        hatches.extend(row_hatches);

        curr_y += effective_step;
        reverse = !reverse;
    }

    hatches
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn vectorize_simple_square_produces_paths() {
        // Draw a thick hollow square frame (stroke width 8px) which exercises outlines,
        // edges, centerline skeletons, and both hatch modes cleanly.
        let mut rgba = ImageBuffer::from_pixel(100, 100, Rgba([255, 255, 255, 255]));
        for y in 20..80 {
            for x in 20..80 {
                let on_border = x < 28 || x >= 72 || y < 28 || y >= 72;
                if on_border {
                    rgba.put_pixel(x, y, Rgba([0, 0, 0, 255]));
                }
            }
        }
        let loaded = LoadedRasterImage::from_dynamic_image(
            DynamicImage::ImageRgba8(rgba),
            "test_frame.png".into(),
            200,
        );

        for mode in VectorizeMode::ALL {
            let settings = VectorizeSettings {
                mode,
                blur_radius: 0,
                ..Default::default()
            };
            let doc = vectorize_image(&loaded, &settings);
            assert!(
                !doc.is_empty(),
                "Expected non-empty vector document for mode {:?}",
                mode
            );
        }
    }
}
