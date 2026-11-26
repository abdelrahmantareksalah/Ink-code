use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use usvg::tiny_skia_path::PathSegment;

use crate::types::{Point2, Polyline, VectorDocument, VectorQuality};
use crate::vectorizer::{generate_polygon_hatch, rdp_simplify};

/// Parse an SVG string using `usvg`, optionally loading system fonts for `<text>` elements.
pub fn parse_svg_str(
    svg_xml: &str,
    name: &str,
    quality: VectorQuality,
    pen_tip_mm: f64,
    load_system_fonts: bool,
) -> Result<VectorDocument, String> {
    let mut opt = usvg::Options::default();
    if load_system_fonts {
        opt.fontdb_mut().load_system_fonts();
    }
    let tree = usvg::Tree::from_str(svg_xml, &opt).map_err(|e| format!("Invalid SVG: {e}"))?;
    let mut raw_paths: Vec<Polyline> = Vec::new();
    let mut path_count = 0usize;
    count_paths(tree.root(), &mut path_count);
    let samples = match quality {
        VectorQuality::High => 18,
        VectorQuality::Medium => 10,
        VectorQuality::Low => 5,
        VectorQuality::Auto => {
            if path_count > 500 {
                5
            } else if path_count > 120 {
                10
            } else {
                16
            }
        }
    };
    collect_group_paths(tree.root(), samples, &mut raw_paths);
    let epsilon = (pen_tip_mm * 0.15).max(0.03);
    let mut simplified: Vec<Polyline> = raw_paths
        .into_iter()
        .filter(|p| p.len() >= 2)
        .map(|p| rdp_simplify(&p, epsilon))
        .filter(|p| p.len() >= 2)
        .collect();

    let (src_w, src_h) = if let Some((bmin, bmax)) = bounds_of(&simplified) {
        for poly in &mut simplified {
            for pt in poly {
                pt.x -= bmin.x;
                pt.y -= bmin.y;
            }
        }
        ((bmax.x - bmin.x).max(1.0), (bmax.y - bmin.y).max(1.0))
    } else {
        let size = tree.size();
        (size.width() as f64, size.height() as f64)
    };

    Ok(VectorDocument {
        polylines: simplified,
        source_width: src_w,
        source_height: src_h,
        source_name: name.to_string(),
        y_down: true,
    })
}

/// Load an SVG file using `usvg` (supporting paths, rects, circles, transforms, groups, etc.).
pub fn load_svg_file(
    path: &Path,
    quality: VectorQuality,
    pen_tip_mm: f64,
    fill_shapes: bool,
) -> Result<VectorDocument, String> {
    let data = fs::read(path).map_err(|e| format!("Failed to read SVG file: {e}"))?;
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_data(&data, &opt).map_err(|e| format!("Invalid SVG: {e}"))?;

    let mut raw_paths: Vec<Polyline> = Vec::new();
    let mut path_count = 0usize;
    count_paths(tree.root(), &mut path_count);

    let samples_per_curve = match quality {
        VectorQuality::High => 18,
        VectorQuality::Medium => 10,
        VectorQuality::Low => 5,
        VectorQuality::Auto => {
            if path_count > 500 {
                5
            } else if path_count > 120 {
                10
            } else {
                16
            }
        }
    };

    collect_group_paths(tree.root(), samples_per_curve, &mut raw_paths);

    let epsilon = (pen_tip_mm * 0.2).max(0.05);
    let mut simplified: Vec<Polyline> = raw_paths
        .into_iter()
        .filter(|p| p.len() >= 2)
        .map(|p| rdp_simplify(&p, epsilon))
        .filter(|p| p.len() >= 2)
        .collect();

    // Filter out full-canvas background bounding rectangles (same smart filter as original app)
    if let Some((gmin, gmax)) = bounds_of(&simplified) {
        let total_w = (gmax.x - gmin.x).max(1e-6);
        let total_h = (gmax.y - gmin.y).max(1e-6);
        simplified.retain(|poly| {
            if poly.len() > 10 {
                return true;
            }
            if let Some((pmin, pmax)) = bounds_of(std::slice::from_ref(poly)) {
                let pw = pmax.x - pmin.x;
                let ph = pmax.y - pmin.y;
                !(pw > total_w * 0.98 && ph > total_h * 0.98)
            } else {
                false
            }
        });
    }

    if fill_shapes && !simplified.is_empty() {
        let mut hatches = generate_polygon_hatch(&simplified, pen_tip_mm.max(0.2));
        simplified.append(&mut hatches);
    }

    let size = tree.size();
    let source_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("vector.svg")
        .to_string();

    Ok(VectorDocument {
        polylines: simplified,
        source_width: size.width() as f64,
        source_height: size.height() as f64,
        source_name,
        y_down: true,
    })
}

fn count_paths(group: &usvg::Group, count: &mut usize) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => count_paths(g, count),
            usvg::Node::Text(t) => count_paths(t.flattened(), count),
            usvg::Node::Path(_) => *count += 1,
            _ => {}
        }
    }
}

fn collect_group_paths(group: &usvg::Group, samples: usize, out: &mut Vec<Polyline>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect_group_paths(g, samples, out),
            usvg::Node::Text(t) => collect_group_paths(t.flattened(), samples, out),
            usvg::Node::Path(p) => {
                if !p.is_visible() {
                    continue;
                }
                let xf = p.abs_transform();
                let mut current: Polyline = Vec::new();
                let mut start_pt = Point2::new(0.0, 0.0);
                let mut cursor = Point2::new(0.0, 0.0);

                let map_pt = |x: f32, y: f32| -> Point2 {
                    let mut pt = usvg::tiny_skia_path::Point::from_xy(x, y);
                    xf.map_point(&mut pt);
                    Point2::new(pt.x as f64, pt.y as f64)
                };

                for seg in p.data().segments() {
                    match seg {
                        PathSegment::MoveTo(pt) => {
                            if current.len() >= 2 {
                                out.push(std::mem::take(&mut current));
                            } else {
                                current.clear();
                            }
                            let p0 = map_pt(pt.x, pt.y);
                            start_pt = p0;
                            cursor = p0;
                            current.push(p0);
                        }
                        PathSegment::LineTo(pt) => {
                            let p1 = map_pt(pt.x, pt.y);
                            if current.is_empty() {
                                current.push(cursor);
                            }
                            current.push(p1);
                            cursor = p1;
                        }
                        PathSegment::QuadTo(c, end) => {
                            let p0 = cursor;
                            let pc = map_pt(c.x, c.y);
                            let p1 = map_pt(end.x, end.y);
                            for i in 1..=samples {
                                let t = i as f64 / samples as f64;
                                let u = 1.0 - t;
                                let x = u * u * p0.x + 2.0 * u * t * pc.x + t * t * p1.x;
                                let y = u * u * p0.y + 2.0 * u * t * pc.y + t * t * p1.y;
                                current.push(Point2::new(x, y));
                            }
                            cursor = p1;
                        }
                        PathSegment::CubicTo(c1, c2, end) => {
                            let p0 = cursor;
                            let p1 = map_pt(c1.x, c1.y);
                            let p2 = map_pt(c2.x, c2.y);
                            let p3 = map_pt(end.x, end.y);
                            for i in 1..=samples {
                                let t = i as f64 / samples as f64;
                                let u = 1.0 - t;
                                let u2 = u * u;
                                let t2 = t * t;
                                let x = u2 * u * p0.x
                                    + 3.0 * u2 * t * p1.x
                                    + 3.0 * u * t2 * p2.x
                                    + t2 * t * p3.x;
                                let y = u2 * u * p0.y
                                    + 3.0 * u2 * t * p1.y
                                    + 3.0 * u * t2 * p2.y
                                    + t2 * t * p3.y;
                                current.push(Point2::new(x, y));
                            }
                            cursor = p3;
                        }
                        PathSegment::Close => {
                            if !current.is_empty() && cursor.dist(start_pt) > 1e-4 {
                                current.push(start_pt);
                            }
                            cursor = start_pt;
                            if current.len() >= 2 {
                                out.push(std::mem::take(&mut current));
                            } else {
                                current.clear();
                            }
                        }
                    }
                }

                if current.len() >= 2 {
                    out.push(current);
                }
            }
            _ => {}
        }
    }
}

fn bounds_of(polylines: &[Polyline]) -> Option<(Point2, Point2)> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut any = false;
    for poly in polylines {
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

/// Serialize a `VectorDocument` into a clean, standards-compliant SVG string.
pub fn vector_to_svg_string(doc: &VectorDocument, stroke_width: f64) -> String {
    let (min_x, min_y, width, height) = if let Some((bmin, bmax)) = doc.bounds() {
        let pad = 4.0;
        let w = (bmax.x - bmin.x).max(1.0) + pad * 2.0;
        let h = (bmax.y - bmin.y).max(1.0) + pad * 2.0;
        (bmin.x - pad, bmin.y - pad, w, h)
    } else {
        (0.0, 0.0, doc.source_width.max(100.0), doc.source_height.max(100.0))
    };

    let mut svg = String::with_capacity(doc.point_count() * 16 + 256);
    let _ = writeln!(
        svg,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="{min_x:.2} {min_y:.2} {width:.2} {height:.2}" width="{width:.2}mm" height="{height:.2}mm">
  <g fill="none" stroke="\#000000" stroke-width="{stroke_width:.2}" stroke-linecap="round" stroke-linejoin="round">"#
    );

    // Fix escaped hash cleanly
    svg = svg.replace("\\#000000", "#000000");

    for poly in &doc.polylines {
        if poly.len() < 2 {
            continue;
        }
        let _ = write!(svg, "    <path d=\"M {:.2} {:.2}", poly[0].x, poly[0].y);
        for pt in &poly[1..] {
            let _ = write!(svg, " L {:.2} {:.2}", pt.x, pt.y);
        }
        let _ = writeln!(svg, "\"/>");
    }

    svg.push_str("  </g>\n</svg>\n");
    svg
}

pub fn export_svg_file(doc: &VectorDocument, path: &Path, stroke_width: f64) -> Result<(), String> {
    let content = vector_to_svg_string(doc, stroke_width);
    fs::write(path, content).map_err(|e| format!("Failed to save SVG: {e}"))
}
