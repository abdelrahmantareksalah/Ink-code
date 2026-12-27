use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

impl Point2 {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn dist(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

pub type Polyline = Vec<Point2>;

#[derive(Debug, Clone, Default)]
pub struct VectorDocument {
    /// Raw vector polylines in source coordinates (Y-down like image/SVG pixels).
    pub polylines: Vec<Polyline>,
    /// Source width & height in source units (pixels for raster, SVG units for SVG).
    pub source_width: f64,
    pub source_height: f64,
    /// Optional label describing the source file.
    #[allow(dead_code)]
    pub source_name: String,
    /// Whether Y is already Y-up (CNC coords) or Y-down (SVG/Image coords).
    pub y_down: bool,
}

impl VectorDocument {
    pub fn is_empty(&self) -> bool {
        self.polylines.iter().all(|p| p.len() < 2)
    }

    pub fn bounds(&self) -> Option<(Point2, Point2)> {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let mut any = false;

        for poly in &self.polylines {
            for pt in poly {
                any = true;
                min_x = min_x.min(pt.x);
                min_y = min_y.min(pt.y);
                max_x = max_x.max(pt.x);
                max_y = max_y.max(pt.y);
            }
        }

        if any {
            Some((Point2::new(min_x, min_y), Point2::new(max_x, max_y)))
        } else {
            None
        }
    }

    pub fn point_count(&self) -> usize {
        self.polylines.iter().map(|p| p.len()).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperPreset {
    CustomFree,
    Original1to1,
    A6,
    A5,
    A4,
    A3,
}

impl PaperPreset {
    #[allow(dead_code)]
    pub const ALL: [PaperPreset; 6] = [
        PaperPreset::CustomFree,
        PaperPreset::Original1to1,
        PaperPreset::A6,
        PaperPreset::A5,
        PaperPreset::A4,
        PaperPreset::A3,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PaperPreset::CustomFree => "Custom / Free",
            PaperPreset::Original1to1 => "1:1 (Original)",
            PaperPreset::A6 => "A6 (148 x 105 mm)",
            PaperPreset::A5 => "A5 (210 x 148 mm)",
            PaperPreset::A4 => "A4 (297 x 210 mm)",
            PaperPreset::A3 => "A3 (420 x 297 mm)",
        }
    }

    /// Landscape dimensions (width, height) in mm matching the existing plotter bed convention.
    pub fn dimensions_mm(self) -> Option<(f64, f64)> {
        match self {
            PaperPreset::A6 => Some((148.0, 105.0)),
            PaperPreset::A5 => Some((210.0, 148.0)),
            PaperPreset::A4 => Some((297.0, 210.0)),
            PaperPreset::A3 => Some((420.0, 297.0)),
            PaperPreset::CustomFree | PaperPreset::Original1to1 => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PenMechanism {
    /// Servo PWM via GRBL spindle pin (e.g. M3 S0 / M3 S90)
    ServoPwm,
    /// Stepper Z-axis lift/lower (G0 Z5 / G1 Z0)
    ZAxis,
    /// Both Servo PWM and Z-axis commands (compatible with dual setups)
    CombinedServoAndZ,
}

impl PenMechanism {
    pub const ALL: [PenMechanism; 3] = [
        PenMechanism::ServoPwm,
        PenMechanism::ZAxis,
        PenMechanism::CombinedServoAndZ,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PenMechanism::ServoPwm => "Servo PWM (M3 S...)",
            PenMechanism::ZAxis => "Z-Axis Stepper (G0/G1 Z)",
            PenMechanism::CombinedServoAndZ => "Combined Servo + Z-Axis",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorQuality {
    Auto,
    High,
    Medium,
    Low,
}

impl VectorQuality {
    pub const ALL: [VectorQuality; 4] = [
        VectorQuality::Auto,
        VectorQuality::High,
        VectorQuality::Medium,
        VectorQuality::Low,
    ];

    pub fn label(self) -> &'static str {
        match self {
            VectorQuality::Auto => "Auto (Adaptive)",
            VectorQuality::High => "High",
            VectorQuality::Medium => "Medium",
            VectorQuality::Low => "Low",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BedSettings {
    pub width_mm: f64,
    pub height_mm: f64,
    pub grid_size_mm: f64,
    pub snap_to_grid: bool,
}

impl Default for BedSettings {
    fn default() -> Self {
        Self {
            width_mm: 420.0,
            height_mm: 297.0,
            grid_size_mm: 10.0,
            snap_to_grid: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TransformSettings {
    pub anchor_x: f64,
    pub anchor_y: f64,
    pub rotation_deg: f64,
    pub mirror_h: bool,
    pub mirror_v: bool,
    pub custom_width_mm: f64,
    pub custom_height_mm: f64,
    pub keep_aspect_ratio: bool,
    pub paper_preset: PaperPreset,
    pub margin_mm: f64,
}

impl Default for TransformSettings {
    fn default() -> Self {
        Self {
            anchor_x: 210.0,
            anchor_y: 148.5,
            rotation_deg: 0.0,
            mirror_h: false,
            mirror_v: false,
            custom_width_mm: 150.0,
            custom_height_mm: 150.0,
            keep_aspect_ratio: true,
            paper_preset: PaperPreset::CustomFree,
            margin_mm: 10.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PenSettings {
    pub mechanism: PenMechanism,
    pub feed_rate: u32,
    pub travel_rate: u32,
    pub z_feed_rate: u32,
    pub pen_up_cmd: String,
    pub pen_down_cmd: String,
    pub z_up_mm: f64,
    pub z_down_mm: f64,
    pub dwell_sec: f64,
    pub pen_tip_mm: f64,
    pub fill_shapes: bool,
    pub optimize_paths: bool,
    pub return_home_at_end: bool,
    pub disable_motors_at_end: bool,
    pub play_finish_tune: bool,
    pub quality: VectorQuality,
}

impl Default for PenSettings {
    fn default() -> Self {
        Self {
            mechanism: PenMechanism::CombinedServoAndZ,
            feed_rate: 2000,
            travel_rate: 3000,
            z_feed_rate: 600,
            pen_up_cmd: "M3 S0".to_string(),
            pen_down_cmd: "M3 S90".to_string(),
            z_up_mm: 5.0,
            z_down_mm: 0.0,
            dwell_sec: 0.25,
            pen_tip_mm: 0.4,
            fill_shapes: false,
            optimize_paths: true,
            return_home_at_end: true,
            disable_motors_at_end: true,
            play_finish_tune: true,
            quality: VectorQuality::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolpathSegment {
    pub from: Point2,
    pub to: Point2,
    /// true = pen down (G1 drawing move), false = pen up (G0 rapid travel)
    pub is_draw: bool,
    /// Line index in the generated/edited G-code (0-based)
    pub gcode_line: usize,
}

#[derive(Debug, Clone, Default)]
pub struct PlotStats {
    pub path_count: usize,
    pub draw_segments: usize,
    pub travel_segments: usize,
    pub draw_distance_mm: f64,
    pub travel_distance_mm: f64,
    pub estimated_seconds: f64,
    pub bounds_min: Option<Point2>,
    pub bounds_max: Option<Point2>,
    pub in_bounds: bool,
}

pub fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}h {mins}m {secs}s")
    } else {
        format!("{mins}m {secs}s")
    }
}

impl PlotStats {
    pub fn formatted_time(&self) -> String {
        format_duration(self.estimated_seconds)
    }

    pub fn dimensions_mm(&self) -> (f64, f64) {
        match (self.bounds_min, self.bounds_max) {
            (Some(min), Some(max)) => ((max.x - min.x).max(0.0), (max.y - min.y).max(0.0)),
            _ => (0.0, 0.0),
        }
    }
}

pub fn deg_to_rad(deg: f64) -> f64 {
    deg * PI / 180.0
}
