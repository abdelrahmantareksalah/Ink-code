use std::collections::HashMap;
use std::path::Path;

use image::{DynamicImage, GenericImageView, RgbaImage};

use crate::types::{Point2, Polyline, VectorDocument};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotColorMode {
    /// Crisp 1-bit Black & White tracing (outlines, line art, centerline, line-to-line)
    PureBW,
    /// Multi-level Grayscale / Shades of Black & White tonal pen-plotter shading
    ShadesBW,
    /// Continuous or pen-lifted Archimedean Spiral Drawing
    Spiral,
}

impl PlotColorMode {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            PlotColorMode::PureBW => "Pure B&W",
            PlotColorMode::ShadesBW => "Shades of B&W",
            PlotColorMode::Spiral => "Spiral Drawing",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderQuality {
    Low,
    Medium,
    High,
    Ultra,
}

impl RenderQuality {
    pub const ALL: [RenderQuality; 4] = [
        RenderQuality::Low,
        RenderQuality::Medium,
        RenderQuality::High,
        RenderQuality::Ultra,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RenderQuality::Low => "Low",
            RenderQuality::Medium => "Med",
            RenderQuality::High => "High",
            RenderQuality::Ultra => "Ultra",
        }
    }

    pub fn max_working_dim(self) -> u32 {
        match self {
            RenderQuality::Low => 300,
            RenderQuality::Medium => 640,
            RenderQuality::High => 1100,
            RenderQuality::Ultra => 1600,
        }
    }

    /// Downsample factor for chunk/canvas processing (Low = 2x coarser & faster).
    pub fn downsample_factor(self) -> usize {
        match self {
            RenderQuality::Low => 2,
            RenderQuality::Medium | RenderQuality::High | RenderQuality::Ultra => 1,
        }
    }

    /// Spacing multiplier applied to hatch/shading/spiral step.
    pub fn spacing_scale(self) -> f64 {
        match self {
            RenderQuality::Low => 1.55,
            RenderQuality::Medium => 1.0,
            RenderQuality::High => 0.72,
            RenderQuality::Ultra => 0.52,
        }
    }

    /// Arc-length step in pixels along Archimedean spiral.
    pub fn spiral_arc_step(self) -> f64 {
        match self {
            RenderQuality::Low => 2.8,
            RenderQuality::Medium => 1.6,
            RenderQuality::High => 0.95,
            RenderQuality::Ultra => 0.6,
        }
    }

    /// RDP simplification multiplier so Low = blocky/fast and Ultra = razor sharp.
    pub fn simplify_scale(self) -> f64 {
        match self {
            RenderQuality::Low => 2.2,
            RenderQuality::Medium => 1.0,
            RenderQuality::High => 0.5,
            RenderQuality::Ultra => 0.22,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadeStyle {
    VariableLineShading,
    StippleDither,
    ContourBands,
}

impl ShadeStyle {
    pub const ALL: [ShadeStyle; 3] = [
        ShadeStyle::VariableLineShading,
        ShadeStyle::StippleDither,
        ShadeStyle::ContourBands,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ShadeStyle::VariableLineShading => "Variable-Density Lines (Engraving)",
            ShadeStyle::StippleDither => "Stipple Halftone (Dot Shading)",
            ShadeStyle::ContourBands => "Topographic Shade Bands",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorizeMode {
    OutlineContours,
    EdgeTrace,
    CenterlineSkeleton,
    HorizontalHatch,
    CrossHatch,
    Spiral,
}

#[allow(dead_code)]
impl VectorizeMode {
    pub const ALL: [VectorizeMode; 6] = [
        VectorizeMode::OutlineContours,
        VectorizeMode::EdgeTrace,
        VectorizeMode::CenterlineSkeleton,
        VectorizeMode::HorizontalHatch,
        VectorizeMode::CrossHatch,
        VectorizeMode::Spiral,
    ];

    pub fn label(self) -> &'static str {
        match self {
            VectorizeMode::OutlineContours => "Vectorize (Outline Contours)",
            VectorizeMode::EdgeTrace => "Edge Trace (Line Art)",
            VectorizeMode::CenterlineSkeleton => "Centerline (Single-Stroke)",
            VectorizeMode::HorizontalHatch => "Line-to-Line (Scanline Hatch)",
            VectorizeMode::CrossHatch => "Cross Hatch (Two-Direction)",
            VectorizeMode::Spiral => "Spiral Drawing (Modulated)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            VectorizeMode::OutlineContours => "Turns all colors to solid black first, then traces crisp outlines around shapes (great for logos, icons, text).",
            VectorizeMode::EdgeTrace => "Extracts Sobel edges with hysteresis for crisp sketches and technical drawings.",
            VectorizeMode::CenterlineSkeleton => "Thins strokes to 1px centerlines for single-pass pen drawing.",
            VectorizeMode::HorizontalHatch => "LaserGRBL-style parallel line-to-line hatching for filled shapes and silhouettes.",
            VectorizeMode::CrossHatch => "Fills silhouettes with two crossing sets of parallel lines (angle + 90°).",
            VectorizeMode::Spiral => "Radiating Archimedean spiral with darkness-modulated pen waves.",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailPreset {
    Low,
    Medium,
    High,
}

#[allow(dead_code)]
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
    /// Pure B&W vs Shades of Black & White vs Spiral Drawing
    pub color_mode: PlotColorMode,
    /// Overall output resolution & fidelity (Low / Medium / High / Ultra)
    pub quality: RenderQuality,
    pub mode: VectorizeMode,
    /// Shading algorithm used when `color_mode == PlotColorMode::ShadesBW`
    pub shade_style: ShadeStyle,
    /// Number of grayscale tone bands (3..=10) in Shades of B&W mode
    pub shade_levels: u8,
    /// Threshold 0..=255 (pixels darker than threshold are ink)
    pub threshold: u8,
    /// When true, ignore `threshold` and auto-compute the optimal value (Otsu) per image.
    pub threshold_auto: bool,
    /// Brightness shift -100..=100
    pub brightness: i32,
    /// Contrast multiplier 0.2..=3.0
    pub contrast: f32,
    /// Gamma tone curve (0.4..=2.5) for Shades of B&W tonal balance
    pub gamma: f32,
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
    /// Line spacing in pixels for Hatch / Cross-Hatch / Shades modes
    pub hatch_spacing_px: f64,
    /// Scanline angle in degrees (-90..=90) for Line-to-Line Hatch
    pub hatch_angle_deg: f32,
    /// Archimedean spiral turn spacing in pixels (3.0..=24.0)
    pub spiral_spacing_px: f64,
    /// Spiral wave modulation amplitude as fraction of spiral spacing (0.15..=0.95)
    pub spiral_amplitude: f64,
    /// Spiral wave oscillation frequency (0.3..=3.0)
    pub spiral_frequency: f64,
    /// Keep pen down continuously in Spiral mode (false = lift pen on bright/white areas)
    pub spiral_continuous: bool,
    /// Maximum working image dimension (px) synced with `quality`
    pub max_working_dim: u32,
}

impl VectorizeSettings {
    pub fn apply_quality(&mut self, q: RenderQuality) {
        self.quality = q;
        self.max_working_dim = q.max_working_dim();
        match q {
            RenderQuality::Low => {
                self.blur_radius = 1;
                self.simplify_epsilon = 2.0;
                self.smooth_passes = 0;
                self.min_path_length_px = 6.0;
            }
            RenderQuality::Medium => {
                self.blur_radius = 0;
                self.simplify_epsilon = 0.9;
                self.smooth_passes = 1;
                self.min_path_length_px = 3.0;
            }
            RenderQuality::High => {
                self.blur_radius = 0;
                self.simplify_epsilon = 0.45;
                self.smooth_passes = 1;
                self.min_path_length_px = 1.5;
            }
            RenderQuality::Ultra => {
                self.blur_radius = 0;
                self.simplify_epsilon = 0.2;
                self.smooth_passes = 2;
                self.min_path_length_px = 0.8;
            }
        }
    }

    #[allow(dead_code)]
    pub fn apply_preset(&mut self, preset: DetailPreset) {
        match preset {
            DetailPreset::Low => self.apply_quality(RenderQuality::Low),
            DetailPreset::Medium => self.apply_quality(RenderQuality::Medium),
            DetailPreset::High => self.apply_quality(RenderQuality::High),
        }
    }

    #[allow(dead_code)]
    pub fn matching_preset(&self) -> Option<DetailPreset> {
        match self.quality {
            RenderQuality::Low => Some(DetailPreset::Low),
            RenderQuality::Medium => Some(DetailPreset::Medium),
            RenderQuality::High | RenderQuality::Ultra => Some(DetailPreset::High),
        }
    }
}

impl Default for VectorizeSettings {
    fn default() -> Self {
        Self {
            color_mode: PlotColorMode::PureBW,
            quality: RenderQuality::Medium,
            mode: VectorizeMode::OutlineContours,
            shade_style: ShadeStyle::VariableLineShading,
            shade_levels: 6,
            threshold: 165,
            threshold_auto: false,
            brightness: 0,
            contrast: 1.0,
            gamma: 1.0,
            invert: false,
            blur_radius: 0,
            simplify_epsilon: 0.9,
            smooth_passes: 1,
            min_path_length_px: 3.0,
            hatch_spacing_px: 5.0,
            hatch_angle_deg: 0.0,
            spiral_spacing_px: 7.5,
            spiral_amplitude: 0.48,
            spiral_frequency: 1.15,
            spiral_continuous: false,
            max_working_dim: RenderQuality::Medium.max_working_dim(),
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct LoadedRasterImage {
    pub file_name: String,
    pub original_width: u32,
    pub original_height: u32,
    pub work_width: u32,
    pub work_height: u32,
    /// Working grayscale luma [0..255], row-major (work_width * work_height)
    pub base_luma: Vec<u8>,
    /// Pure B&W color-to-black luma [0..255]: min(R,G,B) so every non-white color becomes black first
    pub bw_luma: Vec<u8>,
    /// RGBA thumbnail for UI display (max 360px)
    pub preview_orig_rgba: RgbaImage,
}

#[allow(dead_code)]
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
        let work_img: std::borrow::Cow<'_, DynamicImage> = if orig_w > max_dim || orig_h > max_dim {
            std::borrow::Cow::Owned(img.resize(max_dim, max_dim, image::imageops::FilterType::Triangle))
        } else {
            std::borrow::Cow::Borrowed(&img)
        };

        let rgba_owned;
        let rgba_work = match work_img.as_rgba8() {
            Some(buf) => buf,
            None => {
                rgba_owned = work_img.to_rgba8();
                &rgba_owned
            }
        };
        let (work_w, work_h) = rgba_work.dimensions();

        // Alpha-composite onto white paper background before computing luminance & Pure B&W color-to-black mask
        let mut base_luma = Vec::with_capacity((work_w * work_h) as usize);
        let mut bw_luma = Vec::with_capacity((work_w * work_h) as usize);
        for px in rgba_work.pixels() {
            let a = px[3] as f32 / 255.0;
            let r = px[0] as f32 * a + 255.0 * (1.0 - a);
            let g = px[1] as f32 * a + 255.0 * (1.0 - a);
            let b = px[2] as f32 * a + 255.0 * (1.0 - a);
            let y = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 255.0) as u8;
            // Any color (even bright yellow/cyan/pink) has a low min(R,G,B), turning it black first!
            let min_rgb = r.min(g).min(b).clamp(0.0, 255.0) as u8;
            base_luma.push(y);
            bw_luma.push(min_rgb);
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
            bw_luma,
            preview_orig_rgba,
        }
    }

    /// Compute optimal binary threshold using Otsu's method.
    pub fn compute_otsu_threshold(&self, settings: &VectorizeSettings) -> u8 {
        let src = if settings.color_mode == PlotColorMode::PureBW {
            &self.bw_luma
        } else {
            &self.base_luma
        };
        let luma = preprocess_luma(
            src,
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
        let src = if settings.color_mode == PlotColorMode::PureBW {
            &self.bw_luma
        } else {
            &self.base_luma
        };
        let luma = preprocess_luma(src, w, h, settings);

        let mut full = RgbaImage::new(self.work_width, self.work_height);
        for y in 0..h {
            for x in 0..w {
                let v = luma[y * w + x];
                let px = if v < settings.threshold {
                    [20, 28, 36, 255]
                } else {
                    [242, 244, 248, 255]
                };
                full.put_pixel(x as u32, y as u32, image::Rgba(px));
            }
        }

        DynamicImage::ImageRgba8(full)
            .resize(320, 240, image::imageops::FilterType::Triangle)
            .to_rgba8()
    }
}

/// Global image bounds for seamless tile-by-tile (64-square) progressive rendering,
/// ensuring whole-image patterns like Archimedean Spiral align with zero seams across tiles.
#[derive(Debug, Clone, Copy)]
pub struct TileGlobalContext {
    pub full_w: f64,
    pub full_h: f64,
    /// Top-left of the passed luma buffer (including any tile padding) in full-image pixel coords
    pub buf_origin_x: f64,
    pub buf_origin_y: f64,
}

/// Vectorize a single grayscale luma buffer or spatial chunk according to `PlotColorMode`
/// (Pure B&W vs Shades of B&W vs Spiral Drawing) and `RenderQuality` (Low / Med / High / Ultra).
pub fn vectorize_luma_chunk(
    base_luma: &[u8],
    w: usize,
    h: usize,
    settings: &VectorizeSettings,
) -> Vec<Polyline> {
    vectorize_luma_tile(base_luma, w, h, settings, None)
}

/// Tile-aware vectorizer used by the 64-square (`8×8`) progressive background renderer.
pub fn vectorize_luma_tile(
    base_luma: &[u8],
    w: usize,
    h: usize,
    settings: &VectorizeSettings,
    tile_ctx: Option<TileGlobalContext>,
) -> Vec<Polyline> {
    if w < 2 || h < 2 || base_luma.len() < w * h {
        return Vec::new();
    }

    // Apply Quality downsampling for Low quality (2x faster & visibly coarser)
    let ds = settings.quality.downsample_factor();
    let (work_luma, ww, wh, coord_scale) = if ds > 1 && w >= 8 && h >= 8 {
        let nw = (w / ds).max(2);
        let nh = (h / ds).max(2);
        let mut sub = Vec::with_capacity(nw * nh);
        for y in 0..nh {
            for x in 0..nw {
                let mut sum = 0u32;
                let mut cnt = 0u32;
                for dy in 0..ds {
                    let sy = (y * ds + dy).min(h - 1);
                    for dx in 0..ds {
                        let sx = (x * ds + dx).min(w - 1);
                        sum += base_luma[sy * w + sx] as u32;
                        cnt += 1;
                    }
                }
                sub.push((sum / cnt.max(1)) as u8);
            }
        }
        (sub, nw, nh, ds as f64)
    } else {
        (base_luma[..w * h].to_vec(), w, h, 1.0_f64)
    };

    let mut luma = preprocess_luma(&work_luma, ww, wh, settings);
    let q_space = settings.quality.spacing_scale();
    let eff_hatch_spacing = ((settings.hatch_spacing_px * q_space) / coord_scale).max(1.6);

    let (mut raw_polylines, skip_curve_smooth, preserve_short_segments) = match settings.color_mode {
        PlotColorMode::Spiral => (
            generate_spiral_drawing(&luma, ww, wh, settings, coord_scale, tile_ctx),
            true,
            true,
        ),
        PlotColorMode::PureBW => {
            if settings.mode == VectorizeMode::Spiral {
                (
                    generate_spiral_drawing(&luma, ww, wh, settings, coord_scale, tile_ctx),
                    true,
                    true,
                )
            } else {
                // Make every colored/non-white pixel solid black (0) and background white (255) FIRST
                for v in &mut luma {
                    *v = if *v < settings.threshold { 0 } else { 255 };
                }
                let polys = match settings.mode {
                    VectorizeMode::OutlineContours => {
                        trace_marching_squares(&luma, ww, wh, 128, tile_ctx.is_none())
                    }
                    VectorizeMode::EdgeTrace => {
                        trace_sobel_edges(&luma, ww, wh, 128)
                    }
                    VectorizeMode::CenterlineSkeleton => {
                        trace_centerline_skeleton(&luma, ww, wh, 128)
                    }
                    VectorizeMode::HorizontalHatch => generate_angled_hatch(
                        &luma,
                        ww,
                        wh,
                        128,
                        eff_hatch_spacing,
                        settings.hatch_angle_deg as f64,
                    ),
                    VectorizeMode::CrossHatch => generate_cross_hatch(
                        &luma,
                        ww,
                        wh,
                        128,
                        eff_hatch_spacing,
                        settings.hatch_angle_deg as f64,
                    ),
                    VectorizeMode::Spiral => unreachable!(),
                };
                let is_hatch = matches!(
                    settings.mode,
                    VectorizeMode::HorizontalHatch | VectorizeMode::CrossHatch
                );
                (polys, is_hatch, is_hatch)
            }
        }
        PlotColorMode::ShadesBW => {
            let levels = settings.shade_levels.clamp(3, 10);
            let spacing = eff_hatch_spacing.max(2.0);
            match settings.shade_style {
                ShadeStyle::VariableLineShading => (
                    generate_variable_line_shading(&luma, ww, wh, levels, spacing),
                    true,
                    true,
                ),
                ShadeStyle::StippleDither => (
                    generate_stipple_dither(&luma, ww, wh, spacing),
                    true,
                    true,
                ),
                ShadeStyle::ContourBands => {
                    (generate_contour_bands(&luma, ww, wh, levels), false, false)
                }
            }
        }
    };

    let min_len = if preserve_short_segments {
        0.5
    } else {
        (settings.min_path_length_px / coord_scale).max(0.5)
    };
    let eff_eps = (settings.simplify_epsilon * settings.quality.simplify_scale()) / coord_scale;

    let mut cleaned = Vec::with_capacity(raw_polylines.len());
    for mut poly in raw_polylines.drain(..) {
        if poly.len() < 2 {
            continue;
        }
        if !skip_curve_smooth {
            for _ in 0..settings.smooth_passes {
                poly = chaikin_smooth(&poly);
            }
            if eff_eps > 0.01 {
                poly = rdp_simplify(&poly, eff_eps);
            }
        }
        if polyline_length(&poly) >= min_len && poly.len() >= 2 {
            if coord_scale != 1.0 {
                for pt in &mut poly {
                    pt.x *= coord_scale;
                    pt.y *= coord_scale;
                }
            }
            cleaned.push(poly);
        }
    }
    cleaned
}

/// Convert a loaded PNG/JPEG raster image into a `VectorDocument`.
#[allow(dead_code)]
pub fn vectorize_image(image: &LoadedRasterImage, settings: &VectorizeSettings) -> VectorDocument {
    let w = image.work_width as usize;
    let h = image.work_height as usize;
    let src = if settings.color_mode == PlotColorMode::PureBW {
        &image.bw_luma
    } else {
        &image.base_luma
    };
    let cleaned = vectorize_luma_chunk(src, w, h, settings);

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
    let brightness = settings.brightness as f32;
    let contrast = settings.contrast;
    let gamma = settings.gamma.clamp(0.35, 3.0);
    let apply_gamma = (gamma - 1.0).abs() > 0.01;
    let is_identity =
        settings.brightness == 0 && (contrast - 1.0).abs() < 1e-4 && !apply_gamma && !settings.invert;

    let mut out = if is_identity {
        base.to_vec()
    } else {
        // Build a 256-entry LUT so powf/clamp run 256 times instead of once per pixel.
        let mut lut = [0u8; 256];
        for (i, entry) in lut.iter_mut().enumerate() {
            let mut v = ((i as f32 - 128.0) * contrast + 128.0 + brightness).clamp(0.0, 255.0);
            if apply_gamma {
                v = ((v / 255.0).powf(gamma) * 255.0).clamp(0.0, 255.0);
            }
            if settings.invert {
                v = 255.0 - v;
            }
            *entry = v as u8;
        }
        base.iter().map(|&px| lut[px as usize]).collect()
    };

    if settings.blur_radius > 0 && w >= 3 && h >= 3 {
        let r = settings.blur_radius.min(4) as usize;
        out = box_blur(&out, w, h, r);
    }

    out
}

/// Shades of B&W #1: Variable-density engraving scanlines (dark regions activate finer intermediate lines).
fn generate_variable_line_shading(
    luma: &[u8],
    w: usize,
    h: usize,
    levels: u8,
    base_spacing: f64,
) -> Vec<Polyline> {
    let min_step = (base_spacing * 0.45).max(1.5);
    let levels_u = levels.clamp(3, 10) as usize;
    let mut polylines = Vec::new();
    let mut y = min_step * 0.5;
    let mut row_idx = 0usize;

    while (y as usize) < h {
        let yi = y as usize;
        let row = yi * w;
        // Assign each scanline a tonal activation threshold based on bit-reversed/modulo hierarchy
        // so light grays only draw every Nth line while pure blacks draw every line!
        let tier = if row_idx % levels_u == 0 {
            0
        } else if row_idx % (levels_u / 2).max(1) == 0 {
            1
        } else {
            (row_idx % levels_u).min(levels_u - 1)
        };
        let frac = 1.0 - (tier as f64 / levels_u as f64);
        let row_thresh = (28.0 + frac * 210.0).clamp(20.0, 240.0) as u8;

        let mut x = 0usize;
        let mut segs: Vec<Polyline> = Vec::new();
        while x < w {
            if luma[row + x] < row_thresh {
                let sx = x;
                while x < w && luma[row + x] < row_thresh {
                    x += 1;
                }
                let ex = x - 1;
                if ex > sx {
                    segs.push(vec![Point2::new(sx as f64, y), Point2::new(ex as f64, y)]);
                }
            } else {
                x += 1;
            }
        }
        if row_idx % 2 == 1 {
            segs.reverse();
            for s in &mut segs {
                s.reverse();
            }
        }
        polylines.extend(segs);
        y += min_step;
        row_idx += 1;
    }
    polylines
}

/// Shades of B&W #2: Ordered 4×4 Bayer stipple halftone (crisp pen micro-dashes proportional to darkness).
fn generate_stipple_dither(luma: &[u8], w: usize, h: usize, spacing: f64) -> Vec<Polyline> {
    const BAYER4: [[u8; 4]; 4] = [
        [0, 8, 2, 10],
        [12, 4, 14, 6],
        [3, 11, 1, 9],
        [15, 7, 13, 5],
    ];
    let cell = (spacing * 0.72).max(2.2);
    let mut polylines = Vec::new();
    let mut gy = 0usize;
    let mut y = cell * 0.5;
    while (y as usize) < h {
        let yi = y as usize;
        let mut gx = 0usize;
        let mut x = cell * 0.5;
        let mut row_dots: Vec<Polyline> = Vec::new();
        while (x as usize) < w {
            let xi = x as usize;
            let darkness = 255u8.saturating_sub(luma[yi * w + xi]) as f64 / 255.0;
            let bayer_thresh = (BAYER4[gy & 3][gx & 3] as f64 + 0.5) / 16.0;
            if darkness > bayer_thresh && darkness > 0.05 {
                let half_dash = (cell * 0.18 + darkness * cell * 0.28).max(0.55);
                row_dots.push(vec![
                    Point2::new(x - half_dash, y),
                    Point2::new(x + half_dash, y),
                ]);
            }
            x += cell;
            gx += 1;
        }
        if gy % 2 == 1 {
            row_dots.reverse();
        }
        polylines.extend(row_dots);
        y += cell;
        gy += 1;
    }
    polylines
}

/// Shades of B&W #3: Multi-threshold topographic contour bands across N grayscale shades.
fn generate_contour_bands(luma: &[u8], w: usize, h: usize, levels: u8) -> Vec<Polyline> {
    let n = levels.clamp(3, 10) as usize;
    let mut out = Vec::new();
    for i in 0..n {
        let frac = (i as f64 + 0.5) / (n as f64);
        let thresh = (22.0 + frac * 212.0).clamp(16.0, 240.0) as u8;
        out.extend(trace_marching_squares(luma, w, h, thresh, true));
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

#[allow(dead_code)]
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
///
/// `pad_white` controls the 1px border behaviour:
/// - `true`  (full image): pad white so contours touching the border close cleanly.
/// - `false` (tiled chunk): edge-replicate the border so a dark region cut at a tile
///   boundary is NOT traced as a false contour line — this removes the visible "grid"
///   that used to appear inside pictures split across 8×8 render squares.
fn trace_marching_squares(
    luma: &[u8],
    w: usize,
    h: usize,
    threshold: u8,
    pad_white: bool,
) -> Vec<Polyline> {
    if w < 2 || h < 2 {
        return Vec::new();
    }
    let pw = w + 2;
    let ph = h + 2;
    let mut grid = vec![255.0f64; pw * ph];
    for y in 0..h {
        for x in 0..w {
            grid[(y + 1) * pw + (x + 1)] = luma[y * w + x] as f64;
        }
    }
    if !pad_white {
        // Edge-replicate the 1px border so tile boundaries carry no artificial white→dark edge.
        for y in 0..h {
            let row = (y + 1) * pw;
            grid[row] = luma[y * w] as f64;
            grid[row + pw - 1] = luma[y * w + (w - 1)] as f64;
        }
        for x in 0..w {
            grid[x + 1] = luma[x] as f64;
            grid[(ph - 1) * pw + (x + 1)] = luma[(h - 1) * w + x] as f64;
        }
        grid[0] = luma[0] as f64;
        grid[pw - 1] = luma[w - 1] as f64;
        grid[(ph - 1) * pw] = luma[(h - 1) * w] as f64;
        grid[(ph - 1) * pw + (pw - 1)] = luma[(h - 1) * w + (w - 1)] as f64;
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

/// Mode 2: Sobel edge detection + non-maximum suppression + Canny-style hysteresis + 8-neighbor tracing.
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

    // Higher threshold => more edges captured (matches user intuition across all modes!)
    let high_thresh = ((255.0 - threshold as f32).max(10.0) * 1.15).clamp(14.0, 260.0);
    let low_thresh = high_thresh * 0.42;
    let mut strong = vec![false; w * h];
    let mut weak = vec![false; w * h];

    // Non-maximum suppression for crisp 1px edges
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            let m = mag[idx];
            if m < low_thresh {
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
                if m >= high_thresh {
                    strong[idx] = true;
                } else {
                    weak[idx] = true;
                }
            }
        }
    }

    // Hysteresis: promote weak edges connected to strong edges into continuous clean lines
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            if strong[y * w + x] {
                stack.push((x, y));
            }
        }
    }
    while let Some((cx, cy)) = stack.pop() {
        for dy in -1isize..=1 {
            for dx in -1isize..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = (cx as isize + dx) as usize;
                let ny = (cy as isize + dy) as usize;
                if nx > 0 && ny > 0 && nx + 1 < w && ny + 1 < h {
                    let ni = ny * w + nx;
                    if weak[ni] && !strong[ni] {
                        strong[ni] = true;
                        stack.push((nx, ny));
                    }
                }
            }
        }
    }

    trace_binary_pixels(&mut strong, w, h)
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

/// Mode 4: LaserGRBL-style parallel line-to-line scanline hatching (supports any angle -90..90 deg!).
fn generate_angled_hatch(
    luma: &[u8],
    w: usize,
    h: usize,
    threshold: u8,
    spacing_px: f64,
    angle_deg: f64,
) -> Vec<Polyline> {
    if angle_deg.abs() < 0.5 {
        return generate_horizontal_hatch(luma, w, h, threshold, spacing_px);
    }
    let step = spacing_px.max(1.5);
    let diag = (w as f64).hypot(h as f64);
    let cx = w as f64 * 0.5;
    let cy = h as f64 * 0.5;
    let rad = angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let mut result = Vec::new();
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
                luma[(iy as usize) * w + (ix as usize)] < threshold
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
                if run_start.dist(run_end) >= 0.8 {
                    segs.push(vec![run_start, run_end]);
                }
                in_run = false;
            }
            s += 0.85;
        }
        if in_run && run_start.dist(run_end) >= 0.8 {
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

    result
}

/// Two-direction cross-hatching: parallel lines at `angle_deg` and `angle_deg + 90°`.
/// Reuses the single-direction hatch so density (spacing) and angle match the sliders exactly.
fn generate_cross_hatch(
    luma: &[u8],
    w: usize,
    h: usize,
    threshold: u8,
    spacing_px: f64,
    angle_deg: f64,
) -> Vec<Polyline> {
    let mut result = generate_angled_hatch(luma, w, h, threshold, spacing_px, angle_deg);
    result.extend(generate_angled_hatch(
        luma,
        w,
        h,
        threshold,
        spacing_px,
        angle_deg + 90.0,
    ));
    result
}

/// Fast horizontal line-to-line scanline hatching (bidirectional).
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
                if end_x >= start_x {
                    row_segments.push(vec![
                        Point2::new(start_x as f64, y),
                        Point2::new((end_x as f64).max(start_x as f64 + 0.75), y),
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

/// Mode 6: Seamless Archimedean Spiral Drawing with darkness-modulated perpendicular waves!
/// Supports both full-image rendering and exact tile-clipped rendering (for 64-square streaming)
/// using closed-form spiral arc length so wave phase aligns seamlessly across tile borders.
fn generate_spiral_drawing(
    luma: &[u8],
    w: usize,
    h: usize,
    settings: &VectorizeSettings,
    coord_scale: f64,
    tile_ctx: Option<TileGlobalContext>,
) -> Vec<Polyline> {
    if w < 4 || h < 4 {
        return Vec::new();
    }

    // Work in downsampled local buffer units so returned coordinates match all other modes
    let (ox, oy, full_w, full_h) = if let Some(tc) = tile_ctx {
        (
            tc.buf_origin_x / coord_scale,
            tc.buf_origin_y / coord_scale,
            (tc.full_w / coord_scale).max(w as f64),
            (tc.full_h / coord_scale).max(h as f64),
        )
    } else {
        (0.0, 0.0, w as f64, h as f64)
    };

    let cx = full_w * 0.5;
    let cy = full_h * 0.5;
    let tile_x0 = ox;
    let tile_y0 = oy;
    let tile_x1 = ox + (w - 1) as f64;
    let tile_y1 = oy + (h - 1) as f64;

    let spacing = ((settings.spiral_spacing_px * settings.quality.spacing_scale()) / coord_scale)
        .clamp(2.2, 40.0);
    let ds = (settings.quality.spiral_arc_step() / coord_scale).clamp(0.4, 4.0);
    let b = spacing / std::f64::consts::TAU;
    let max_amp = spacing * settings.spiral_amplitude.clamp(0.1, 0.95);
    let freq = settings.spiral_frequency.clamp(0.25, 3.5);
    let continuous = settings.spiral_continuous;

    // Bound theta strictly to spiral rings that intersect this tile!
    let nearest_x = cx.clamp(tile_x0, tile_x1);
    let nearest_y = cy.clamp(tile_y0, tile_y1);
    let r_min = (cx - nearest_x).hypot(cy - nearest_y);
    let r_max = [
        (cx - tile_x0).hypot(cy - tile_y0),
        (cx - tile_x1).hypot(cy - tile_y0),
        (cx - tile_x0).hypot(cy - tile_y1),
        (cx - tile_x1).hypot(cy - tile_y1),
    ]
    .into_iter()
    .fold(0.0_f64, f64::max)
        + max_amp
        + 2.0;

    let theta_start = (((r_min - max_amp - 2.0).max(0.0)) / b).max(1.2);
    let theta_end = r_max / b;

    let sample_luma_local = |lx: f64, ly: f64| -> Option<f64> {
        if lx < 0.0 || ly < 0.0 || lx > (w - 1) as f64 || ly > (h - 1) as f64 {
            return None;
        }
        let x0 = lx.floor() as usize;
        let y0 = ly.floor() as usize;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let fx = lx - x0 as f64;
        let fy = ly - y0 as f64;
        let v00 = luma[y0 * w + x0] as f64;
        let v10 = luma[y0 * w + x1] as f64;
        let v01 = luma[y1 * w + x0] as f64;
        let v11 = luma[y1 * w + x1] as f64;
        let top = v00 * (1.0 - fx) + v10 * fx;
        let bot = v01 * (1.0 - fx) + v11 * fx;
        Some(top * (1.0 - fy) + bot * fy)
    };

    let mut polylines: Vec<Polyline> = Vec::new();
    let mut current: Polyline = Vec::new();
    let mut theta = theta_start;

    while theta <= theta_end {
        let r = b * theta;
        let cos_t = theta.cos();
        let sin_t = theta.sin();
        let gx = cx + r * cos_t;
        let gy = cy + r * sin_t;

        if gx >= tile_x0 - max_amp
            && gx <= tile_x1 + max_amp
            && gy >= tile_y0 - max_amp
            && gy <= tile_y1 + max_amp
        {
            let lx = gx - ox;
            let ly = gy - oy;
            if let Some(lv) = sample_luma_local(lx, ly) {
                let darkness = ((255.0 - lv) / 255.0).clamp(0.0, 1.0);
                let ink = darkness.powf(0.85);

                if !continuous && ink < 0.07 {
                    if current.len() >= 2 {
                        polylines.push(std::mem::take(&mut current));
                    } else {
                        current.clear();
                    }
                } else {
                    // Exact closed-form spiral arc length -> 100% seamless wave phase across tile boundaries!
                    let arc_s = 0.5 * b * (theta * (1.0 + theta * theta).sqrt() + theta.asinh());
                    let phase = arc_s * freq * 0.85;
                    let wave = if ink > 0.06 {
                        phase.sin() * max_amp * ink
                    } else {
                        0.0
                    };
                    let rm = (r + wave).max(0.5);
                    let px = (cx + rm * cos_t) - ox;
                    let py = (cy + rm * sin_t) - oy;
                    if px >= -0.5 && px <= (w as f64 - 0.5) && py >= -0.5 && py <= (h as f64 - 0.5)
                    {
                        current.push(Point2::new(
                            px.clamp(0.0, (w - 1) as f64),
                            py.clamp(0.0, (h - 1) as f64),
                        ));
                    } else if current.len() >= 2 {
                        polylines.push(std::mem::take(&mut current));
                    } else {
                        current.clear();
                    }
                }
            } else if current.len() >= 2 {
                polylines.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        } else if current.len() >= 2 {
            polylines.push(std::mem::take(&mut current));
        } else {
            current.clear();
        }

        let d_theta = ds / r.max(2.0);
        theta += d_theta;
    }

    if current.len() >= 2 {
        polylines.push(current);
    }

    polylines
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

/// Ramer-Douglas-Peucker polyline simplification (iterative, single allocation).
pub fn rdp_simplify(points: &[Point2], epsilon: f64) -> Polyline {
    if points.len() < 3 || epsilon <= 0.0 {
        return points.to_vec();
    }

    let n = points.len();
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;

    let mut stack = vec![(0usize, n - 1)];
    while let Some((start_idx, end_idx)) = stack.pop() {
        if end_idx <= start_idx + 1 {
            continue;
        }
        let start = points[start_idx];
        let end = points[end_idx];
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let len = dx.hypot(dy);

        let mut dmax = 0.0;
        let mut idx = start_idx;
        if len < 1e-9 {
            for (i, &pt) in points.iter().enumerate().take(end_idx).skip(start_idx + 1) {
                let d = pt.dist(start);
                if d > dmax {
                    dmax = d;
                    idx = i;
                }
            }
        } else {
            let inv_len = 1.0 / len;
            let c = end.x * start.y - end.y * start.x;
            for (i, &pt) in points.iter().enumerate().take(end_idx).skip(start_idx + 1) {
                let d = (dy * pt.x - dx * pt.y + c).abs() * inv_len;
                if d > dmax {
                    dmax = d;
                    idx = i;
                }
            }
        }

        if dmax > epsilon {
            keep[idx] = true;
            stack.push((start_idx, idx));
            stack.push((idx, end_idx));
        }
    }

    points
        .iter()
        .enumerate()
        .filter_map(|(i, &pt)| if keep[i] { Some(pt) } else { None })
        .collect()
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

    #[test]
    fn shades_of_bw_modes_render_tonal_gradient() {
        // Horizontal gradient from pure black (left) to pure white (right)
        let mut rgba = ImageBuffer::from_pixel(120, 80, Rgba([255, 255, 255, 255]));
        for y in 0..80 {
            for x in 0..120 {
                let v = ((x as f32 / 119.0) * 255.0).round() as u8;
                rgba.put_pixel(x, y, Rgba([v, v, v, 255]));
            }
        }
        let loaded = LoadedRasterImage::from_dynamic_image(
            DynamicImage::ImageRgba8(rgba),
            "gradient.png".into(),
            200,
        );

        for style in ShadeStyle::ALL {
            let settings = VectorizeSettings {
                color_mode: PlotColorMode::ShadesBW,
                shade_style: style,
                shade_levels: 5,
                hatch_spacing_px: 4.0,
                ..Default::default()
            };
            let doc = vectorize_image(&loaded, &settings);
            assert!(
                !doc.is_empty(),
                "Expected non-empty strokes for ShadesBW style {:?}",
                style
            );
        }
    }

    #[test]
    fn spiral_drawing_and_quality_levels_produce_distinct_output() {
        let mut rgba = ImageBuffer::from_pixel(120, 120, Rgba([255, 255, 255, 255]));
        for y in 25..95 {
            for x in 25..95 {
                let d = ((x as f32 - 60.0).hypot(y as f32 - 60.0) / 45.0).clamp(0.0, 1.0);
                let v = (d * 230.0) as u8;
                rgba.put_pixel(x, y, Rgba([v, v, v, 255]));
            }
        }
        let loaded = LoadedRasterImage::from_dynamic_image(
            DynamicImage::ImageRgba8(rgba),
            "spiral_test.png".into(),
            200,
        );

        let mut low_s = VectorizeSettings::default();
        low_s.color_mode = PlotColorMode::Spiral;
        low_s.apply_quality(RenderQuality::Low);
        let low_doc = vectorize_image(&loaded, &low_s);

        let mut high_s = VectorizeSettings::default();
        high_s.color_mode = PlotColorMode::Spiral;
        high_s.apply_quality(RenderQuality::High);
        let high_doc = vectorize_image(&loaded, &high_s);

        assert!(!low_doc.is_empty(), "Low quality spiral should produce paths");
        assert!(!high_doc.is_empty(), "High quality spiral should produce paths");
        assert!(
            high_doc.point_count() > low_doc.point_count(),
            "High quality spiral ({}) should have finer detail than Low quality ({})",
            high_doc.point_count(),
            low_doc.point_count()
        );
    }

    #[test]
    fn pure_bw_converts_bright_colors_to_black_first_and_outlines_cleanly() {
        // Bright yellow (255,255,0 -> normal luma ~226) and cyan (0,255,255 -> luma ~179) on white
        let mut rgba = ImageBuffer::from_pixel(100, 100, Rgba([255, 255, 255, 255]));
        for y in 20..50 {
            for x in 15..45 {
                rgba.put_pixel(x, y, Rgba([255, 255, 0, 255]));
            }
        }
        for y in 55..85 {
            for x in 55..85 {
                rgba.put_pixel(x, y, Rgba([0, 255, 255, 255]));
            }
        }
        let loaded = LoadedRasterImage::from_dynamic_image(
            DynamicImage::ImageRgba8(rgba),
            "colors.png".into(),
            200,
        );
        let settings = VectorizeSettings {
            color_mode: PlotColorMode::PureBW,
            mode: VectorizeMode::OutlineContours,
            threshold: 165,
            ..Default::default()
        };
        let doc = vectorize_image(&loaded, &settings);
        assert_eq!(
            doc.polylines.len(),
            2,
            "Expected exactly 2 clean outlines (no crosshatch fill) for yellow & cyan squares, got {}",
            doc.polylines.len()
        );
    }
}
