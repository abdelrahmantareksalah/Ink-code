use std::sync::OnceLock;

use egui::Color32;

use crate::sketch::{text_to_vector_doc, SketchFont};
use crate::studio::artboard::StudioArtboard;
use crate::studio::brushes::fill_polygons_styled;
use crate::studio::types::ShapeStyle;
use crate::types::{Point2, Polyline, VectorDocument};
use crate::vectorizer::generate_polygon_hatch;

#[allow(dead_code)]
static SYSTEM_FONTS: OnceLock<usvg::fontdb::Database> = OnceLock::new();

#[allow(dead_code)]
fn font_db() -> &'static usvg::fontdb::Database {
    SYSTEM_FONTS.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        db
    })
}

#[derive(Debug, Clone)]
pub struct TextBoxSession {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    #[allow(dead_code)]
    pub height: f32,
    pub text: String,
    pub font: SketchFont,
    pub font_size_px: f32,
    pub letter_spacing: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub opaque_bg: bool,
}

impl TextBoxSession {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            width: 260.0,
            height: 90.0,
            text: String::new(),
            font: SketchFont::SingleStrokeSans,
            font_size_px: 36.0,
            letter_spacing: 1.0,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            opaque_bg: false,
        }
    }

    /// Build a pure-vector `VectorDocument` for this text block (1-line smooth strokes or clean outlines).
    pub fn to_vector_doc(&self, fill_outline: bool) -> Option<(VectorDocument, f32, f32, f32, f32)> {
        build_vector_text_doc(
            &self.text,
            self.font,
            self.font_size_px,
            self.letter_spacing,
            self.italic,
            self.underline,
            self.strikethrough,
            fill_outline,
        )
        .map(|doc| {
            let w = (doc.source_width as f32).max(12.0);
            let h = (doc.source_height as f32).max(12.0);
            (doc, self.x, self.y, w, h)
        })
    }

    /// Rasterize the active MS Paint text box onto the unified artboard.
    #[allow(dead_code)]
    pub fn commit_to_artboard(
        &self,
        ab: &mut StudioArtboard,
        fg_color: Color32,
        bg_color: Color32,
    ) -> bool {
        if self.text.trim().is_empty() {
            return false;
        }
        ab.push_undo();

        // 1. Optional opaque background (Color 2)
        if self.opaque_bg {
            let x0 = (self.x.floor() as i32).max(0);
            let y0 = (self.y.floor() as i32).max(0);
            let x1 = ((self.x + self.width).ceil() as i32).min(ab.width_px as i32 - 1);
            let y1 = ((self.y + self.height).ceil() as i32).min(ab.height_px as i32 - 1);
            for py in y0..=y1 {
                for px in x0..=x1 {
                    ab.set_pixel(px, py, bg_color);
                }
            }
        }

        // 2. Single-stroke plotter stick font
        if self.font.is_single_stroke() {
            if let Ok(doc) = text_to_vector_doc(
                &self.text,
                self.font,
                self.font_size_px as f64,
                self.letter_spacing as f64,
                0.4,
            ) {
                let stroke_sz = if self.bold {
                    (self.font_size_px * 0.11).round().max(2.0) as u32
                } else {
                    (self.font_size_px * 0.07).round().max(1.0) as u32
                };
                for poly in &doc.polylines {
                    for w in poly.windows(2) {
                        let x0 = self.x + 6.0 + w[0].x as f32;
                        let y0 = self.y + 8.0 + w[0].y as f32;
                        let x1 = self.x + 6.0 + w[1].x as f32;
                        let y1 = self.y + 8.0 + w[1].y as f32;
                        ab.paint_stroke(x0, y0, x1, y1, stroke_sz, fg_color, false);
                    }
                }
                self.draw_decorations(ab, fg_color);
                ab.mark_dirty();
                return true;
            }
        }

        // 3. TrueType system font via cached usvg fontdb -> filled even-odd polygon scanlines!
        let escaped = self
            .text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");

        let line_h = self.font_size_px * 1.25;
        let weight = if self.bold { "bold" } else { "normal" };
        let style = if self.italic { "italic" } else { "normal" };

        let mut elems = String::new();
        for (idx, line) in escaped.lines().enumerate() {
            let baseline_y = self.font_size_px + (idx as f32) * line_h;
            elems.push_str(&format!(
                r#"<text x="4" y="{baseline_y:.1}" font-family="{}" font-size="{:.1}" font-weight="{weight}" font-style="{style}" fill="black">{line}</text>"#,
                self.font.css_family(),
                self.font_size_px
            ));
        }

        let svg_w = (self.width * 2.5).max(800.0);
        let svg_h = ((escaped.lines().count().max(1) as f32) * line_h + self.font_size_px * 2.0).max(200.0);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{svg_w:.1}" height="{svg_h:.1}" viewBox="0 0 {svg_w:.1} {svg_h:.1}">{elems}</svg>"#
        );

        let mut opt = usvg::Options::default();
        opt.fontdb = std::sync::Arc::new(font_db().clone());

        let mut rendered_any = false;
        if let Ok(tree) = usvg::Tree::from_str(&svg, &opt) {
            let mut sub_polys: Vec<Vec<(f32, f32)>> = Vec::new();
            collect_filled_glyph_polygons(tree.root(), self.x, self.y, &mut sub_polys);
            if !sub_polys.is_empty() {
                fill_polygons_styled(ab, &sub_polys, ShapeStyle::Solid, fg_color);
                rendered_any = true;
            }
        }

        if !rendered_any {
            // Graceful fallback to single-stroke vector font
            if let Ok(doc) = text_to_vector_doc(
                &self.text,
                SketchFont::SingleStrokeSans,
                self.font_size_px as f64,
                self.letter_spacing as f64,
                0.4,
            ) {
                for poly in &doc.polylines {
                    for w in poly.windows(2) {
                        ab.paint_stroke(
                            self.x + 6.0 + w[0].x as f32,
                            self.y + 8.0 + w[0].y as f32,
                            self.x + 6.0 + w[1].x as f32,
                            self.y + 8.0 + w[1].y as f32,
                            2,
                            fg_color,
                            false,
                        );
                    }
                }
            }
        }

        self.draw_decorations(ab, fg_color);
        ab.mark_dirty();
        true
    }

    #[allow(dead_code)]
    fn draw_decorations(&self, ab: &mut StudioArtboard, color: Color32) {
        if !self.underline && !self.strikethrough {
            return;
        }
        let line_h = self.font_size_px * 1.25;
        let thick = (self.font_size_px * 0.065).round().max(1.0) as u32;
        for (idx, line) in self.text.lines().enumerate() {
            let approx_w = (line.chars().count() as f32 * self.font_size_px * 0.56).max(8.0);
            let baseline = self.y + self.font_size_px + (idx as f32) * line_h;
            if self.underline {
                let uy = baseline + self.font_size_px * 0.12;
                ab.paint_stroke(self.x + 4.0, uy, self.x + 4.0 + approx_w, uy, thick, color, false);
            }
            if self.strikethrough {
                let sy = baseline - self.font_size_px * 0.30;
                ab.paint_stroke(self.x + 4.0, sy, self.x + 4.0 + approx_w, sy, thick, color, false);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_vector_text_doc(
    text: &str,
    font: SketchFont,
    font_size_px: f32,
    letter_spacing: f32,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    fill_outline: bool,
) -> Option<VectorDocument> {
    if text.trim().is_empty() {
        return None;
    }
    let effective_font = if italic && font == SketchFont::SingleStrokeSans {
        SketchFont::SingleStrokeItalic
    } else {
        font
    };
    let mut doc = text_to_vector_doc(
        text,
        effective_font,
        font_size_px.max(6.0) as f64,
        letter_spacing.clamp(0.4, 2.5) as f64,
        0.4,
    )
    .ok()?;

    if fill_outline && !effective_font.is_single_stroke() && !doc.polylines.is_empty() {
        let mut hatches = generate_polygon_hatch(&doc.polylines, (font_size_px as f64 * 0.08).max(1.5));
        doc.polylines.append(&mut hatches);
    }

    if underline || strikethrough {
        let w = doc.source_width.max(8.0);
        let h = doc.source_height.max(8.0);
        if underline {
            let uy = h + (font_size_px as f64 * 0.12).max(2.0);
            doc.polylines
                .push(vec![Point2::new(0.0, uy), Point2::new(w, uy)]);
            doc.source_height = uy;
        }
        if strikethrough {
            let sy = h * 0.52;
            doc.polylines
                .push(vec![Point2::new(0.0, sy), Point2::new(w, sy)]);
        }
    }

    Some(doc)
}

#[allow(dead_code)]
fn collect_filled_glyph_polygons(
    group: &usvg::Group,
    ox: f32,
    oy: f32,
    out: &mut Vec<Vec<(f32, f32)>>,
) {
    use usvg::tiny_skia_path::PathSegment;

    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect_filled_glyph_polygons(g, ox, oy, out),
            usvg::Node::Path(p) => {
                if !p.is_visible() {
                    continue;
                }
                let xf = p.abs_transform();
                let map_pt = |x: f32, y: f32| -> (f32, f32) {
                    let mut pt = usvg::tiny_skia_path::Point::from_xy(x, y);
                    xf.map_point(&mut pt);
                    (ox + pt.x, oy + pt.y)
                };

                let mut cur: Vec<(f32, f32)> = Vec::new();
                let mut cursor = (0.0_f32, 0.0_f32);
                let samples = 10usize;

                for seg in p.data().segments() {
                    match seg {
                        PathSegment::MoveTo(pt) => {
                            if cur.len() >= 3 {
                                out.push(std::mem::take(&mut cur));
                            } else {
                                cur.clear();
                            }
                            cursor = map_pt(pt.x, pt.y);
                            cur.push(cursor);
                        }
                        PathSegment::LineTo(pt) => {
                            cursor = map_pt(pt.x, pt.y);
                            cur.push(cursor);
                        }
                        PathSegment::QuadTo(c, end) => {
                            let p0 = cursor;
                            let pc = map_pt(c.x, c.y);
                            let p1 = map_pt(end.x, end.y);
                            for i in 1..=samples {
                                let t = i as f32 / samples as f32;
                                let u = 1.0 - t;
                                cur.push((
                                    u * u * p0.0 + 2.0 * u * t * pc.0 + t * t * p1.0,
                                    u * u * p0.1 + 2.0 * u * t * pc.1 + t * t * p1.1,
                                ));
                            }
                            cursor = p1;
                        }
                        PathSegment::CubicTo(c1, c2, end) => {
                            let p0 = cursor;
                            let p1 = map_pt(c1.x, c1.y);
                            let p2 = map_pt(c2.x, c2.y);
                            let p3 = map_pt(end.x, end.y);
                            for i in 1..=samples {
                                let t = i as f32 / samples as f32;
                                let u = 1.0 - t;
                                let u2 = u * u;
                                let t2 = t * t;
                                cur.push((
                                    u2 * u * p0.0 + 3.0 * u2 * t * p1.0 + 3.0 * u * t2 * p2.0 + t2 * t * p3.0,
                                    u2 * u * p0.1 + 3.0 * u2 * t * p1.1 + 3.0 * u * t2 * p2.1 + t2 * t * p3.1,
                                ));
                            }
                            cursor = p3;
                        }
                        PathSegment::Close => {
                            if cur.len() >= 3 {
                                out.push(std::mem::take(&mut cur));
                            } else {
                                cur.clear();
                            }
                        }
                    }
                }
                if cur.len() >= 3 {
                    out.push(cur);
                }
            }
            _ => {}
        }
    }
}

#[allow(dead_code)]
fn _unused_types(_: Point2, _: Polyline) {}
