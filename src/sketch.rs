use std::f64::consts::PI;

use crate::svg_io::parse_svg_str;
use crate::types::{Point2, Polyline, VectorDocument, VectorQuality};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchFont {
    SingleStrokeSans,
    SingleStrokeItalic,
    SingleStrokeTech,
    SingleStrokeWide,
    Arial,
    TimesNewRoman,
    Consolas,
    Georgia,
    Impact,
    ComicSans,
    Verdana,
    SegoeUI,
}

impl SketchFont {
    pub const ALL: [SketchFont; 12] = [
        SketchFont::SingleStrokeSans,
        SketchFont::SingleStrokeItalic,
        SketchFont::SingleStrokeTech,
        SketchFont::SingleStrokeWide,
        SketchFont::Arial,
        SketchFont::TimesNewRoman,
        SketchFont::Consolas,
        SketchFont::Georgia,
        SketchFont::Impact,
        SketchFont::ComicSans,
        SketchFont::Verdana,
        SketchFont::SegoeUI,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SketchFont::SingleStrokeSans => "Single-Stroke Sans (1-Line)",
            SketchFont::SingleStrokeItalic => "Single-Stroke Italic (1-Line)",
            SketchFont::SingleStrokeTech => "Single-Stroke CAD (1-Line)",
            SketchFont::SingleStrokeWide => "Single-Stroke Wide (1-Line)",
            SketchFont::Arial => "Arial (Outline)",
            SketchFont::TimesNewRoman => "Times New Roman (Outline)",
            SketchFont::Consolas => "Consolas (Outline)",
            SketchFont::Georgia => "Georgia (Outline)",
            SketchFont::Impact => "Impact (Outline)",
            SketchFont::ComicSans => "Comic Sans MS (Outline)",
            SketchFont::Verdana => "Verdana (Outline)",
            SketchFont::SegoeUI => "Segoe UI (Outline)",
        }
    }

    pub fn is_single_stroke(self) -> bool {
        matches!(
            self,
            SketchFont::SingleStrokeSans
                | SketchFont::SingleStrokeItalic
                | SketchFont::SingleStrokeTech
                | SketchFont::SingleStrokeWide
        )
    }

    pub fn css_family(self) -> &'static str {
        match self {
            SketchFont::Arial => "Arial",
            SketchFont::TimesNewRoman => "Times New Roman",
            SketchFont::Consolas => "Consolas",
            SketchFont::Georgia => "Georgia",
            SketchFont::Impact => "Impact",
            SketchFont::ComicSans => "Comic Sans MS",
            SketchFont::Verdana => "Verdana",
            SketchFont::SegoeUI => "Segoe UI",
            _ => "sans-serif",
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

/// Generate a single, clean, closed vector polyline (no double walls, no pixel gaps).
pub fn shape_to_vector_doc(shape: SketchShape, width: f64, height: f64) -> VectorDocument {
    let w = width.max(2.0);
    let h = height.max(2.0);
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
                for i in 0..=14 {
                    let a = a0 + (a1 - a0) * (i as f64 / 14.0);
                    pts.push(Point2::new(cx + a.cos() * r, cy + a.sin() * r));
                }
            }
            if let Some(&first) = pts.first() {
                pts.push(first);
            }
            polylines.push(pts);
        }
        SketchShape::Circle => {
            // Single smooth, 100%-closed vector circle (96 segments)
            let n = 96;
            let cx = w * 0.5;
            let cy = h * 0.5;
            let rx = w * 0.5;
            let ry = h * 0.5;
            let mut pts: Polyline = Vec::with_capacity(n + 1);
            for i in 0..n {
                let a = (i as f64 / n as f64) * 2.0 * PI;
                pts.push(Point2::new(cx + a.cos() * rx, cy + a.sin() * ry));
            }
            // Exact closure to the first point
            pts.push(pts[0]);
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
            let mut pts: Polyline = (0..6)
                .map(|i| {
                    let a = (i as f64 / 6.0) * 2.0 * PI - PI / 6.0;
                    Point2::new(cx + a.cos() * rx, cy + a.sin() * ry)
                })
                .collect();
            pts.push(pts[0]);
            polylines.push(pts);
        }
        SketchShape::Star => {
            let cx = w * 0.5;
            let cy = h * 0.5;
            let r_out = w.min(h) * 0.5;
            let r_in = r_out * 0.382;
            let mut pts = Vec::with_capacity(11);
            for i in 0..10 {
                let r = if i % 2 == 0 { r_out } else { r_in };
                let a = (i as f64 / 10.0) * 2.0 * PI - PI / 2.0;
                pts.push(Point2::new(cx + a.cos() * r, cy + a.sin() * r));
            }
            pts.push(pts[0]);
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

/// Convert text into a real-world mm vector document where each capital letter is `font_height_mm` tall.
pub fn text_to_vector_doc(
    text: &str,
    font: SketchFont,
    font_height_mm: f64,
    letter_spacing: f64,
    pen_tip_mm: f64,
) -> Result<VectorDocument, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Enter some text first.".into());
    }

    let cap_h = font_height_mm.clamp(3.0, 250.0);

    if font.is_single_stroke() {
        return Ok(single_stroke_text(trimmed, font, cap_h, letter_spacing));
    }

    let escaped = trimmed
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");

    // Render SVG at cap_h * 1.38 px so cap height matches `font_height_mm` in mm 1:1
    let font_size = cap_h * 1.38;
    let line_h = cap_h * 1.45;
    let lines: Vec<&str> = escaped.lines().collect();
    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f64;
    let svg_w = (max_chars * font_size * 0.9 + 60.0).max(120.0);
    let svg_h = (lines.len() as f64 * line_h + font_size + 40.0).max(80.0);

    let mut text_elems = String::new();
    for (idx, line) in lines.iter().enumerate() {
        let y = font_size + (idx as f64) * line_h + 10.0;
        text_elems.push_str(&format!(
            r#"<text x="10" y="{y:.2}" font-family="{}" font-size="{font_size:.2}" letter-spacing="{:.2}" fill="none" stroke="black" stroke-width="0.5">{line}</text>"#,
            font.css_family(),
            (letter_spacing - 1.0) * cap_h * 0.25
        ));
    }

    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{svg_w:.1}" height="{svg_h:.1}" viewBox="0 0 {svg_w:.1} {svg_h:.1}">{text_elems}</svg>"#
    );

    let mut doc = parse_svg_str(
        &svg,
        &format!("Text: {}", trimmed.lines().next().unwrap_or(trimmed)),
        VectorQuality::High,
        pen_tip_mm,
        true,
    )?;
    if doc.is_empty() {
        doc = single_stroke_text(trimmed, SketchFont::SingleStrokeSans, cap_h, letter_spacing);
    }
    Ok(doc)
}

/// Smooth single-stroke vector font engine (1 pen pass per stroke, uppercase + lowercase + smooth curves).
fn single_stroke_text(
    text: &str,
    style: SketchFont,
    cap_h: f64,
    letter_spacing: f64,
) -> VectorDocument {
    let mut polylines: Vec<Polyline> = Vec::new();

    let (width_scale, slant) = match style {
        SketchFont::SingleStrokeItalic => (0.62, 0.22),
        SketchFont::SingleStrokeTech => (0.68, 0.0),
        SketchFont::SingleStrokeWide => (0.86, 0.0),
        _ => (0.64, 0.0), // SingleStrokeSans
    };

    let char_w = cap_h * width_scale;
    let gap = cap_h * 0.22 * letter_spacing.clamp(0.4, 2.5);
    let line_step = cap_h * 1.45;

    let mut max_x = 0.0_f64;
    let mut cur_y = 0.0_f64;

    for line in text.lines() {
        let mut cur_x = 0.0_f64;
        for ch in line.chars() {
            if ch == ' ' {
                cur_x += char_w * 0.65 + gap;
                continue;
            }
            let (advance_ratio, strokes) = smooth_glyph(ch, style == SketchFont::SingleStrokeTech);
            let gw = char_w * advance_ratio;
            for stroke in strokes {
                let poly: Polyline = stroke
                    .iter()
                    .map(|&(nx, ny)| {
                        // ny is 0 at baseline, 1 at cap top (can go negative for descenders like g, j, p, q, y)
                        let sx = cur_x + nx * char_w + ny * cap_h * slant;
                        let sy = cur_y + (1.0 - ny) * cap_h;
                        Point2::new(sx, sy)
                    })
                    .collect();
                if poly.len() >= 2 {
                    polylines.push(poly);
                }
            }
            cur_x += gw + gap;
            max_x = max_x.max(cur_x);
        }
        cur_y += line_step;
    }

    // Normalize bounds to (0,0)..(w,h)
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut bmax_x = f64::NEG_INFINITY;
    let mut bmax_y = f64::NEG_INFINITY;
    for poly in &polylines {
        for pt in poly {
            min_x = min_x.min(pt.x);
            min_y = min_y.min(pt.y);
            bmax_x = bmax_x.max(pt.x);
            bmax_y = bmax_y.max(pt.y);
        }
    }
    if min_x.is_finite() {
        for poly in &mut polylines {
            for pt in poly {
                pt.x -= min_x;
                pt.y -= min_y;
            }
        }
    }

    let w = if min_x.is_finite() { (bmax_x - min_x).max(1.0) } else { max_x.max(char_w) };
    let h = if min_y.is_finite() { (bmax_y - min_y).max(1.0) } else { cur_y.max(cap_h) };

    VectorDocument {
        polylines,
        source_width: w,
        source_height: h,
        source_name: format!("Text: {}", text.lines().next().unwrap_or(text)),
        y_down: true,
    }
}

fn arc(cx: f64, cy: f64, rx: f64, ry: f64, start_deg: f64, end_deg: f64, steps: usize) -> Vec<(f64, f64)> {
    (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let a = (start_deg + (end_deg - start_deg) * t).to_radians();
            (cx + a.cos() * rx, cy + a.sin() * ry)
        })
        .collect()
}

fn smooth_glyph(c: char, tech_block: bool) -> (f64, Vec<Vec<(f64, f64)>>) {
    let ch = if tech_block { c.to_ascii_uppercase() } else { c };
    match ch {
        // Uppercase
        'A' => (1.0, vec![vec![(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)], vec![(0.2, 0.36), (0.8, 0.36)]]),
        'B' => {
            let mut s1 = vec![(0.0, 0.0), (0.0, 1.0), (0.55, 1.0)];
            s1.extend(arc(0.55, 0.76, 0.35, 0.24, 90.0, -90.0, 10));
            s1.push((0.0, 0.52));
            let mut s2 = vec![(0.55, 0.52)];
            s2.extend(arc(0.55, 0.26, 0.4, 0.26, 90.0, -90.0, 10));
            s2.push((0.0, 0.0));
            (0.95, vec![s1, s2])
        }
        'C' => (0.95, vec![arc(0.52, 0.5, 0.48, 0.5, 42.0, 318.0, 18)]),
        'D' => {
            let mut s = vec![(0.0, 0.0), (0.0, 1.0), (0.45, 1.0)];
            s.extend(arc(0.45, 0.5, 0.5, 0.5, 90.0, -90.0, 14));
            s.push((0.0, 0.0));
            (0.95, vec![s])
        }
        'E' => (0.88, vec![vec![(0.88, 1.0), (0.0, 1.0), (0.0, 0.0), (0.88, 0.0)], vec![(0.0, 0.52), (0.68, 0.52)]]),
        'F' => (0.85, vec![vec![(0.85, 1.0), (0.0, 1.0), (0.0, 0.0)], vec![(0.0, 0.52), (0.65, 0.52)]]),
        'G' => {
            let mut s = arc(0.5, 0.5, 0.48, 0.5, 42.0, 360.0, 20);
            s.push((0.52, 0.5));
            (0.98, vec![s])
        }
        'H' => (0.92, vec![vec![(0.0, 0.0), (0.0, 1.0)], vec![(0.92, 0.0), (0.92, 1.0)], vec![(0.0, 0.52), (0.92, 0.52)]]),
        'I' => (0.5, vec![vec![(0.1, 1.0), (0.4, 1.0)], vec![(0.25, 1.0), (0.25, 0.0)], vec![(0.1, 0.0), (0.4, 0.0)]]),
        'J' => {
            let mut s = vec![(0.78, 1.0), (0.78, 0.3)];
            s.extend(arc(0.39, 0.3, 0.39, 0.3, 0.0, -180.0, 12));
            (0.82, vec![s])
        }
        'K' => (0.9, vec![vec![(0.0, 0.0), (0.0, 1.0)], vec![(0.88, 1.0), (0.0, 0.45), (0.9, 0.0)]]),
        'L' => (0.82, vec![vec![(0.0, 1.0), (0.0, 0.0), (0.82, 0.0)]]),
        'M' => (1.05, vec![vec![(0.0, 0.0), (0.0, 1.0), (0.52, 0.38), (1.05, 1.0), (1.05, 0.0)]]),
        'N' => (0.92, vec![vec![(0.0, 0.0), (0.0, 1.0), (0.92, 0.0), (0.92, 1.0)]]),
        'O' | '0' => (1.0, vec![arc(0.5, 0.5, 0.48, 0.5, 0.0, 360.0, 24)]),
        'P' => {
            let mut s = vec![(0.0, 0.0), (0.0, 1.0), (0.52, 1.0)];
            s.extend(arc(0.52, 0.74, 0.38, 0.26, 90.0, -90.0, 12));
            s.push((0.0, 0.48));
            (0.92, vec![s])
        }
        'Q' => (1.0, vec![arc(0.5, 0.5, 0.48, 0.5, 0.0, 360.0, 24), vec![(0.62, 0.28), (1.0, -0.04)]]),
        'R' => {
            let mut s = vec![(0.0, 0.0), (0.0, 1.0), (0.52, 1.0)];
            s.extend(arc(0.52, 0.74, 0.38, 0.26, 90.0, -90.0, 12));
            s.push((0.0, 0.48));
            (0.94, vec![s, vec![(0.52, 0.48), (0.92, 0.0)]])
        }
        'S' => {
            let mut s = arc(0.48, 0.75, 0.44, 0.25, 25.0, 270.0, 12);
            s.extend(arc(0.48, 0.25, 0.46, 0.25, 90.0, -155.0, 12));
            (0.94, vec![s])
        }
        'T' => (0.92, vec![vec![(0.0, 1.0), (0.92, 1.0)], vec![(0.46, 1.0), (0.46, 0.0)]]),
        'U' => {
            let mut s = vec![(0.0, 1.0), (0.0, 0.35)];
            s.extend(arc(0.46, 0.35, 0.46, 0.35, 180.0, 360.0, 12));
            s.push((0.92, 1.0));
            (0.92, vec![s])
        }
        'V' => (0.94, vec![vec![(0.0, 1.0), (0.47, 0.0), (0.94, 1.0)]]),
        'W' => (1.12, vec![vec![(0.0, 1.0), (0.28, 0.0), (0.56, 0.58), (0.84, 0.0), (1.12, 1.0)]]),
        'X' => (0.92, vec![vec![(0.0, 1.0), (0.92, 0.0)], vec![(0.92, 1.0), (0.0, 0.0)]]),
        'Y' => (0.92, vec![vec![(0.0, 1.0), (0.46, 0.48), (0.92, 1.0)], vec![(0.46, 0.48), (0.46, 0.0)]]),
        'Z' => (0.9, vec![vec![(0.0, 1.0), (0.9, 1.0), (0.0, 0.0), (0.9, 0.0)]]),

        // Lowercase (smooth single-stroke!)
        'a' => (0.82, vec![arc(0.38, 0.34, 0.36, 0.34, 0.0, 360.0, 18), vec![(0.74, 0.68), (0.74, 0.0)]]),
        'b' => (0.82, vec![vec![(0.0, 1.0), (0.0, 0.0)], arc(0.38, 0.34, 0.38, 0.34, 180.0, -180.0, 18)]),
        'c' => (0.76, vec![arc(0.4, 0.34, 0.38, 0.34, 42.0, 318.0, 14)]),
        'd' => (0.82, vec![arc(0.38, 0.34, 0.38, 0.34, 0.0, 360.0, 18), vec![(0.76, 1.0), (0.76, 0.0)]]),
        'e' => {
            let mut s = vec![(0.02, 0.36), (0.76, 0.36)];
            s.extend(arc(0.39, 0.34, 0.37, 0.34, 5.0, 325.0, 16));
            (0.78, vec![s])
        }
        'f' => {
            let mut s = arc(0.48, 0.82, 0.22, 0.18, 25.0, 180.0, 8);
            s.push((0.26, 0.0));
            (0.62, vec![s, vec![(0.04, 0.62), (0.58, 0.62)]])
        }
        'g' => {
            let mut tail = vec![(0.74, 0.68), (0.74, -0.05)];
            tail.extend(arc(0.38, -0.05, 0.36, 0.25, 0.0, -165.0, 10));
            (0.8, vec![arc(0.38, 0.34, 0.36, 0.34, 0.0, 360.0, 16), tail])
        }
        'h' => {
            let mut arch = vec![(0.0, 0.44)];
            arch.extend(arc(0.38, 0.44, 0.38, 0.24, 180.0, 0.0, 10));
            arch.push((0.76, 0.0));
            (0.8, vec![vec![(0.0, 1.0), (0.0, 0.0)], arch])
        }
        'i' => (0.34, vec![vec![(0.17, 0.66), (0.17, 0.0)], vec![(0.17, 0.88), (0.17, 0.94)]]),
        'j' => {
            let mut s = vec![(0.42, 0.66), (0.42, -0.08)];
            s.extend(arc(0.22, -0.08, 0.2, 0.2, 0.0, -160.0, 8));
            (0.5, vec![s, vec![(0.42, 0.88), (0.42, 0.94)]])
        }
        'k' => (0.75, vec![vec![(0.0, 1.0), (0.0, 0.0)], vec![(0.7, 0.68), (0.0, 0.3), (0.72, 0.0)]]),
        'l' => (0.34, vec![vec![(0.17, 1.0), (0.17, 0.0)]]),
        'm' => {
            let mut a1 = vec![(0.0, 0.45)];
            a1.extend(arc(0.25, 0.45, 0.25, 0.23, 180.0, 0.0, 8));
            a1.push((0.5, 0.0));
            let mut a2 = vec![(0.5, 0.45)];
            a2.extend(arc(0.75, 0.45, 0.25, 0.23, 180.0, 0.0, 8));
            a2.push((1.0, 0.0));
            (1.04, vec![vec![(0.0, 0.68), (0.0, 0.0)], a1, a2])
        }
        'n' => {
            let mut arch = vec![(0.0, 0.45)];
            arch.extend(arc(0.38, 0.45, 0.38, 0.23, 180.0, 0.0, 10));
            arch.push((0.76, 0.0));
            (0.8, vec![vec![(0.0, 0.68), (0.0, 0.0)], arch])
        }
        'o' => (0.8, vec![arc(0.39, 0.34, 0.38, 0.34, 0.0, 360.0, 18)]),
        'p' => (0.82, vec![vec![(0.0, 0.68), (0.0, -0.3)], arc(0.38, 0.34, 0.38, 0.34, 180.0, -180.0, 18)]),
        'q' => (0.82, vec![arc(0.38, 0.34, 0.38, 0.34, 0.0, 360.0, 18), vec![(0.76, 0.68), (0.76, -0.3)]]),
        'r' => {
            let mut s = vec![(0.0, 0.45)];
            s.extend(arc(0.34, 0.45, 0.34, 0.23, 180.0, 35.0, 8));
            (0.62, vec![vec![(0.0, 0.68), (0.0, 0.0)], s])
        }
        's' => {
            let mut s = arc(0.36, 0.51, 0.33, 0.17, 25.0, 270.0, 10);
            s.extend(arc(0.36, 0.17, 0.35, 0.17, 90.0, -155.0, 10));
            (0.74, vec![s])
        }
        't' => (0.56, vec![vec![(0.26, 0.92), (0.26, 0.08), (0.48, 0.0)], vec![(0.04, 0.66), (0.5, 0.66)]]),
        'u' => {
            let mut s = vec![(0.0, 0.68), (0.0, 0.25)];
            s.extend(arc(0.37, 0.25, 0.37, 0.25, 180.0, 360.0, 10));
            s.push((0.74, 0.68));
            (0.78, vec![s, vec![(0.74, 0.68), (0.74, 0.0)]])
        }
        'v' => (0.76, vec![vec![(0.0, 0.68), (0.38, 0.0), (0.76, 0.68)]]),
        'w' => (1.02, vec![vec![(0.0, 0.68), (0.25, 0.0), (0.51, 0.48), (0.77, 0.0), (1.02, 0.68)]]),
        'x' => (0.74, vec![vec![(0.0, 0.68), (0.74, 0.0)], vec![(0.74, 0.68), (0.0, 0.0)]]),
        'y' => (0.76, vec![vec![(0.0, 0.68), (0.38, 0.0)], vec![(0.76, 0.68), (0.22, -0.3)]]),
        'z' => (0.74, vec![vec![(0.0, 0.68), (0.74, 0.68), (0.0, 0.0), (0.74, 0.0)]]),

        // Digits & Punctuation
        '1' => (0.65, vec![vec![(0.14, 0.78), (0.36, 1.0), (0.36, 0.0)], vec![(0.12, 0.0), (0.6, 0.0)]]),
        '2' => {
            let mut s = arc(0.45, 0.74, 0.42, 0.26, 165.0, -30.0, 12);
            s.push((0.02, 0.0));
            s.push((0.9, 0.0));
            (0.92, vec![s])
        }
        '3' => {
            let mut s = arc(0.44, 0.75, 0.42, 0.25, 160.0, -90.0, 12);
            s.extend(arc(0.44, 0.25, 0.44, 0.25, 90.0, -165.0, 12));
            (0.9, vec![s])
        }
        '4' => (0.9, vec![vec![(0.68, 0.0), (0.68, 1.0), (0.0, 0.3), (0.88, 0.3)]]),
        '5' => {
            let mut s = vec![(0.84, 1.0), (0.1, 1.0), (0.05, 0.54)];
            s.extend(arc(0.44, 0.3, 0.44, 0.3, 125.0, -155.0, 14));
            (0.9, vec![s])
        }
        '6' => {
            let mut s = arc(0.48, 0.5, 0.44, 0.5, 45.0, 210.0, 10);
            s.extend(arc(0.46, 0.28, 0.44, 0.28, 180.0, -180.0, 16));
            (0.92, vec![s])
        }
        '7' => (0.88, vec![vec![(0.0, 1.0), (0.88, 1.0), (0.28, 0.0)]]),
        '8' => (0.92, vec![arc(0.46, 0.75, 0.38, 0.25, 0.0, 360.0, 16), arc(0.46, 0.25, 0.44, 0.25, 0.0, 360.0, 16)]),
        '9' => {
            let mut s = arc(0.46, 0.72, 0.44, 0.28, 0.0, 360.0, 16);
            let mut tail = vec![(0.9, 0.72), (0.9, 0.35)];
            tail.extend(arc(0.46, 0.35, 0.44, 0.35, 0.0, -145.0, 10));
            s.clear();
            (0.92, vec![arc(0.46, 0.72, 0.44, 0.28, 0.0, 360.0, 16), tail])
        }
        '-' => (0.65, vec![vec![(0.1, 0.5), (0.55, 0.5)]]),
        '+' => (0.75, vec![vec![(0.1, 0.5), (0.65, 0.5)], vec![(0.375, 0.22), (0.375, 0.78)]]),
        '.' => (0.3, vec![arc(0.15, 0.05, 0.04, 0.04, 0.0, 360.0, 6)]),
        ',' => (0.32, vec![vec![(0.18, 0.12), (0.08, -0.08)]]),
        '!' => (0.34, vec![vec![(0.17, 1.0), (0.17, 0.25)], arc(0.17, 0.05, 0.04, 0.04, 0.0, 360.0, 6)]),
        '?' => {
            let mut s = arc(0.44, 0.75, 0.38, 0.25, 165.0, -45.0, 12);
            s.push((0.44, 0.26));
            (0.84, vec![s, arc(0.44, 0.05, 0.04, 0.04, 0.0, 360.0, 6)])
        }
        ':' => (0.3, vec![arc(0.15, 0.65, 0.04, 0.04, 0.0, 360.0, 6), arc(0.15, 0.15, 0.04, 0.04, 0.0, 360.0, 6)]),
        '/' => (0.7, vec![vec![(0.05, 0.0), (0.65, 1.0)]]),
        '(' => (0.45, vec![arc(0.55, 0.5, 0.45, 0.55, 130.0, 230.0, 10)]),
        ')' => (0.45, vec![arc(-0.1, 0.5, 0.45, 0.55, -50.0, 50.0, 10)]),
        _ => (0.5, vec![]),
    }
}
