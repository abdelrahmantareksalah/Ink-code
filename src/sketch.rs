use std::f64::consts::PI;

use crate::svg_io::parse_svg_str;
use crate::types::{Point2, Polyline, VectorDocument, VectorQuality};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchFont {
    SingleStroke,
    Arial,
    TimesNewRoman,
    CourierNew,
    Consolas,
    Georgia,
    Impact,
    ComicSans,
    Verdana,
    SegoeUI,
}

impl SketchFont {
    pub const ALL: [SketchFont; 10] = [
        SketchFont::SingleStroke,
        SketchFont::Arial,
        SketchFont::TimesNewRoman,
        SketchFont::CourierNew,
        SketchFont::Consolas,
        SketchFont::Georgia,
        SketchFont::Impact,
        SketchFont::ComicSans,
        SketchFont::Verdana,
        SketchFont::SegoeUI,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SketchFont::SingleStroke => "Single-Stroke (Plotter Stick)",
            SketchFont::Arial => "Arial",
            SketchFont::TimesNewRoman => "Times New Roman",
            SketchFont::CourierNew => "Courier New",
            SketchFont::Consolas => "Consolas",
            SketchFont::Georgia => "Georgia",
            SketchFont::Impact => "Impact",
            SketchFont::ComicSans => "Comic Sans MS",
            SketchFont::Verdana => "Verdana",
            SketchFont::SegoeUI => "Segoe UI",
        }
    }

    pub fn css_family(self) -> &'static str {
        match self {
            SketchFont::SingleStroke => "sans-serif",
            SketchFont::Arial => "Arial",
            SketchFont::TimesNewRoman => "Times New Roman",
            SketchFont::CourierNew => "Courier New",
            SketchFont::Consolas => "Consolas",
            SketchFont::Georgia => "Georgia",
            SketchFont::Impact => "Impact",
            SketchFont::ComicSans => "Comic Sans MS",
            SketchFont::Verdana => "Verdana",
            SketchFont::SegoeUI => "Segoe UI",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchShape {
    Rectangle,
    RoundedRect,
    Circle,
    Triangle,
    Hexagon,
    Star,
    Line,
    Arrow,
}

#[allow(dead_code)]
impl SketchShape {
    pub const ALL: [SketchShape; 8] = [
        SketchShape::Rectangle,
        SketchShape::RoundedRect,
        SketchShape::Circle,
        SketchShape::Triangle,
        SketchShape::Hexagon,
        SketchShape::Star,
        SketchShape::Line,
        SketchShape::Arrow,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SketchShape::Rectangle => "Rectangle",
            SketchShape::RoundedRect => "Rounded Box",
            SketchShape::Circle => "Circle",
            SketchShape::Triangle => "Triangle",
            SketchShape::Hexagon => "Hexagon",
            SketchShape::Star => "5-Point Star",
            SketchShape::Line => "Straight Line",
            SketchShape::Arrow => "Arrow",
        }
    }
}

#[allow(dead_code)]
pub fn shape_to_vector_doc(shape: SketchShape, width: f64, height: f64) -> VectorDocument {
    let w = width.max(5.0);
    let h = height.max(5.0);
    let mut polylines = Vec::new();

    match shape {
        SketchShape::Rectangle => {
            polylines.push(vec![
                Point2::new(0.0, 0.0),
                Point2::new(w, 0.0),
                Point2::new(w, h),
                Point2::new(0.0, h),
                Point2::new(0.0, 0.0),
            ]);
        }
        SketchShape::RoundedRect => {
            let r = (w.min(h) * 0.18).max(1.0);
            let mut pts = Vec::new();
            let corners = [
                (w - r, r, -PI / 2.0, 0.0),
                (w - r, h - r, 0.0, PI / 2.0),
                (r, h - r, PI / 2.0, PI),
                (r, r, PI, 1.5 * PI),
            ];
            for (cx, cy, a0, a1) in corners {
                for i in 0..=8 {
                    let a = a0 + (a1 - a0) * (i as f64 / 8.0);
                    pts.push(Point2::new(cx + a.cos() * r, cy + a.sin() * r));
                }
            }
            if let Some(&first) = pts.first() {
                pts.push(first);
            }
            polylines.push(pts);
        }
        SketchShape::Circle => {
            let n = 64;
            let cx = w * 0.5;
            let cy = h * 0.5;
            let rx = w * 0.5;
            let ry = h * 0.5;
            let mut pts: Polyline = (0..=n)
                .map(|i| {
                    let a = (i as f64 / n as f64) * 2.0 * PI;
                    Point2::new(cx + a.cos() * rx, cy + a.sin() * ry)
                })
                .collect();
            if let Some(&first) = pts.first() {
                if pts.last() != Some(&first) {
                    pts.push(first);
                }
            }
            polylines.push(pts);
        }
        SketchShape::Triangle => {
            polylines.push(vec![
                Point2::new(w * 0.5, 0.0),
                Point2::new(w, h),
                Point2::new(0.0, h),
                Point2::new(w * 0.5, 0.0),
            ]);
        }
        SketchShape::Hexagon => {
            let cx = w * 0.5;
            let cy = h * 0.5;
            let rx = w * 0.5;
            let ry = h * 0.5;
            let pts: Polyline = (0..=6)
                .map(|i| {
                    let a = (i as f64 / 6.0) * 2.0 * PI - PI / 6.0;
                    Point2::new(cx + a.cos() * rx, cy + a.sin() * ry)
                })
                .collect();
            polylines.push(pts);
        }
        SketchShape::Star => {
            let cx = w * 0.5;
            let cy = h * 0.5;
            let r_out = w.min(h) * 0.5;
            let r_in = r_out * 0.382;
            let mut pts = Vec::new();
            for i in 0..=10 {
                let r = if i % 2 == 0 { r_out } else { r_in };
                let a = (i as f64 / 10.0) * 2.0 * PI - PI / 2.0;
                pts.push(Point2::new(cx + a.cos() * r, cy + a.sin() * r));
            }
            polylines.push(pts);
        }
        SketchShape::Line => {
            polylines.push(vec![Point2::new(0.0, h * 0.5), Point2::new(w, h * 0.5)]);
        }
        SketchShape::Arrow => {
            let mid_y = h * 0.5;
            polylines.push(vec![Point2::new(0.0, mid_y), Point2::new(w, mid_y)]);
            polylines.push(vec![
                Point2::new(w * 0.72, h * 0.2),
                Point2::new(w, mid_y),
                Point2::new(w * 0.72, h * 0.8),
            ]);
        }
    }

    VectorDocument {
        polylines,
        source_width: w,
        source_height: h,
        source_name: shape.label().to_string(),
        y_down: true,
    }
}

pub fn text_to_vector_doc(
    text: &str,
    font: SketchFont,
    font_size_px: f64,
    pen_tip_mm: f64,
) -> Result<VectorDocument, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Enter some text first.".into());
    }

    if font == SketchFont::SingleStroke {
        return Ok(single_stroke_text(trimmed));
    }

    let escaped = trimmed
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");

    let lines: Vec<&str> = escaped.lines().collect();
    let line_h = font_size_px * 1.25;
    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f64;
    let svg_w = (max_chars * font_size_px * 0.75 + 40.0).max(100.0);
    let svg_h = (lines.len() as f64 * line_h + 40.0).max(80.0);

    let mut text_elems = String::new();
    for (idx, line) in lines.iter().enumerate() {
        let y = font_size_px + (idx as f64) * line_h + 10.0;
        text_elems.push_str(&format!(
            r#"<text x="10" y="{y:.1}" font-family="{}" font-size="{font_size_px:.1}" fill="none" stroke="black" stroke-width="1">{line}</text>"#,
            font.css_family()
        ));
    }

    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{svg_w:.1}" height="{svg_h:.1}" viewBox="0 0 {svg_w:.1} {svg_h:.1}">{text_elems}</svg>"#
    );

    let mut doc = parse_svg_str(&svg, &format!("Text: {trimmed}"), VectorQuality::High, pen_tip_mm, true)?;
    if doc.is_empty() {
        // Fallback to single-stroke if the selected system font wasn't found
        doc = single_stroke_text(trimmed);
    }
    Ok(doc)
}

/// Crisp built-in single-stroke vector font (ideal for single-pass pen plotting).
fn single_stroke_text(text: &str) -> VectorDocument {
    let mut polylines: Vec<Polyline> = Vec::new();
    let char_w = 10.0;
    let char_h = 16.0;
    let spacing = 3.5;
    let line_gap = 6.0;

    let mut max_x = 0.0_f64;
    let mut cur_y = 0.0_f64;

    for line in text.lines() {
        let mut cur_x = 0.0_f64;
        for ch in line.chars() {
            let strokes = glyph_strokes(ch.to_ascii_uppercase());
            for stroke in strokes {
                let poly: Polyline = stroke
                    .iter()
                    .map(|&(nx, ny)| Point2::new(cur_x + nx * char_w, cur_y + (1.0 - ny) * char_h))
                    .collect();
                if poly.len() >= 2 {
                    polylines.push(poly);
                }
            }
            cur_x += char_w + spacing;
            max_x = max_x.max(cur_x);
        }
        cur_y += char_h + line_gap;
    }

    VectorDocument {
        polylines,
        source_width: max_x.max(char_w),
        source_height: cur_y.max(char_h),
        source_name: format!("Text: {text}"),
        y_down: true,
    }
}

fn glyph_strokes(c: char) -> Vec<Vec<(f64, f64)>> {
    match c {
        'A' => vec![vec![(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)], vec![(0.2, 0.4), (0.8, 0.4)]],
        'B' => vec![
            vec![(0.0, 0.0), (0.0, 1.0), (0.7, 1.0), (0.9, 0.85), (0.9, 0.65), (0.7, 0.5), (0.0, 0.5)],
            vec![(0.7, 0.5), (0.95, 0.35), (0.95, 0.15), (0.7, 0.0), (0.0, 0.0)],
        ],
        'C' => vec![vec![(0.95, 0.85), (0.7, 1.0), (0.25, 1.0), (0.0, 0.75), (0.0, 0.25), (0.25, 0.0), (0.7, 0.0), (0.95, 0.15)]],
        'D' => vec![vec![(0.0, 0.0), (0.0, 1.0), (0.65, 1.0), (1.0, 0.7), (1.0, 0.3), (0.65, 0.0), (0.0, 0.0)]],
        'E' => vec![vec![(0.95, 1.0), (0.0, 1.0), (0.0, 0.0), (0.95, 0.0)], vec![(0.0, 0.5), (0.7, 0.5)]],
        'F' => vec![vec![(0.95, 1.0), (0.0, 1.0), (0.0, 0.0)], vec![(0.0, 0.5), (0.7, 0.5)]],
        'G' => vec![vec![(0.95, 0.85), (0.7, 1.0), (0.25, 1.0), (0.0, 0.75), (0.0, 0.25), (0.25, 0.0), (0.75, 0.0), (1.0, 0.25), (1.0, 0.45), (0.55, 0.45)]],
        'H' => vec![vec![(0.0, 0.0), (0.0, 1.0)], vec![(1.0, 0.0), (1.0, 1.0)], vec![(0.0, 0.5), (1.0, 0.5)]],
        'I' => vec![vec![(0.2, 1.0), (0.8, 1.0)], vec![(0.5, 1.0), (0.5, 0.0)], vec![(0.2, 0.0), (0.8, 0.0)]],
        'J' => vec![vec![(0.85, 1.0), (0.85, 0.25), (0.6, 0.0), (0.25, 0.0), (0.0, 0.25)]],
        'K' => vec![vec![(0.0, 0.0), (0.0, 1.0)], vec![(0.95, 1.0), (0.0, 0.45), (0.95, 0.0)]],
        'L' => vec![vec![(0.0, 1.0), (0.0, 0.0), (0.95, 0.0)]],
        'M' => vec![vec![(0.0, 0.0), (0.0, 1.0), (0.5, 0.4), (1.0, 1.0), (1.0, 0.0)]],
        'N' => vec![vec![(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)]],
        'O' | '0' => vec![vec![(0.25, 0.0), (0.75, 0.0), (1.0, 0.25), (1.0, 0.75), (0.75, 1.0), (0.25, 1.0), (0.0, 0.75), (0.0, 0.25), (0.25, 0.0)]],
        'P' => vec![vec![(0.0, 0.0), (0.0, 1.0), (0.75, 1.0), (1.0, 0.8), (1.0, 0.6), (0.75, 0.45), (0.0, 0.45)]],
        'Q' => vec![vec![(0.25, 0.0), (0.75, 0.0), (1.0, 0.25), (1.0, 0.75), (0.75, 1.0), (0.25, 1.0), (0.0, 0.75), (0.0, 0.25), (0.25, 0.0)], vec![(0.6, 0.25), (1.05, -0.05)]],
        'R' => vec![vec![(0.0, 0.0), (0.0, 1.0), (0.75, 1.0), (1.0, 0.8), (1.0, 0.6), (0.75, 0.45), (0.0, 0.45)], vec![(0.55, 0.45), (1.0, 0.0)]],
        'S' => vec![vec![(0.95, 0.85), (0.7, 1.0), (0.25, 1.0), (0.0, 0.8), (0.0, 0.6), (0.25, 0.5), (0.75, 0.45), (1.0, 0.3), (1.0, 0.15), (0.75, 0.0), (0.25, 0.0), (0.0, 0.15)]],
        'T' => vec![vec![(0.0, 1.0), (1.0, 1.0)], vec![(0.5, 1.0), (0.5, 0.0)]],
        'U' => vec![vec![(0.0, 1.0), (0.0, 0.25), (0.25, 0.0), (0.75, 0.0), (1.0, 0.25), (1.0, 1.0)]],
        'V' => vec![vec![(0.0, 1.0), (0.5, 0.0), (1.0, 1.0)]],
        'W' => vec![vec![(0.0, 1.0), (0.25, 0.0), (0.5, 0.55), (0.75, 0.0), (1.0, 1.0)]],
        'X' => vec![vec![(0.0, 1.0), (1.0, 0.0)], vec![(1.0, 1.0), (0.0, 0.0)]],
        'Y' => vec![vec![(0.0, 1.0), (0.5, 0.5), (1.0, 1.0)], vec![(0.5, 0.5), (0.5, 0.0)]],
        'Z' => vec![vec![(0.0, 1.0), (1.0, 1.0), (0.0, 0.0), (1.0, 0.0)]],
        '1' => vec![vec![(0.25, 0.8), (0.5, 1.0), (0.5, 0.0)], vec![(0.2, 0.0), (0.8, 0.0)]],
        '2' => vec![vec![(0.05, 0.8), (0.3, 1.0), (0.75, 1.0), (0.95, 0.8), (0.95, 0.6), (0.0, 0.0), (1.0, 0.0)]],
        '3' => vec![vec![(0.05, 0.85), (0.3, 1.0), (0.75, 1.0), (0.95, 0.8), (0.95, 0.6), (0.6, 0.5), (0.95, 0.35), (0.95, 0.15), (0.7, 0.0), (0.25, 0.0), (0.0, 0.15)]],
        '4' => vec![vec![(0.75, 0.0), (0.75, 1.0), (0.0, 0.3), (1.0, 0.3)]],
        '5' => vec![vec![(0.95, 1.0), (0.1, 1.0), (0.05, 0.55), (0.75, 0.55), (1.0, 0.35), (1.0, 0.15), (0.75, 0.0), (0.2, 0.0), (0.0, 0.15)]],
        '6' => vec![vec![(0.85, 0.9), (0.6, 1.0), (0.25, 1.0), (0.0, 0.7), (0.0, 0.2), (0.25, 0.0), (0.75, 0.0), (1.0, 0.2), (1.0, 0.4), (0.75, 0.55), (0.0, 0.55)]],
        '7' => vec![vec![(0.0, 1.0), (1.0, 1.0), (0.3, 0.0)]],
        '8' => vec![vec![(0.25, 0.5), (0.05, 0.65), (0.05, 0.85), (0.3, 1.0), (0.7, 1.0), (0.95, 0.85), (0.95, 0.65), (0.75, 0.5), (0.25, 0.5), (0.0, 0.35), (0.0, 0.15), (0.25, 0.0), (0.75, 0.0), (1.0, 0.15), (1.0, 0.35), (0.75, 0.5)]],
        '9' => vec![vec![(1.0, 0.45), (0.25, 0.45), (0.0, 0.6), (0.0, 0.85), (0.25, 1.0), (0.75, 1.0), (1.0, 0.8), (1.0, 0.25), (0.7, 0.0), (0.2, 0.0)]],
        '-' => vec![vec![(0.15, 0.5), (0.85, 0.5)]],
        '+' => vec![vec![(0.15, 0.5), (0.85, 0.5)], vec![(0.5, 0.2), (0.5, 0.8)]],
        '.' => vec![vec![(0.45, 0.0), (0.55, 0.0), (0.55, 0.1), (0.45, 0.1), (0.45, 0.0)]],
        ',' => vec![vec![(0.5, 0.15), (0.4, -0.05)]],
        '!' => vec![vec![(0.5, 1.0), (0.5, 0.25)], vec![(0.5, 0.08), (0.5, 0.0)]],
        '?' => vec![vec![(0.1, 0.8), (0.3, 1.0), (0.75, 1.0), (0.95, 0.8), (0.95, 0.6), (0.5, 0.45), (0.5, 0.25)], vec![(0.5, 0.08), (0.5, 0.0)]],
        ':' => vec![vec![(0.5, 0.7), (0.5, 0.6)], vec![(0.5, 0.2), (0.5, 0.1)]],
        '/' => vec![vec![(0.0, 0.0), (1.0, 1.0)]],
        _ => vec![],
    }
}
