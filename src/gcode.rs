use std::fmt::Write as _;

use crate::types::{
    deg_to_rad, BedSettings, PaperPreset, PenMechanism, PenSettings, PlotStats, Point2, Polyline,
    ToolpathSegment, TransformSettings, VectorDocument,
};
use crate::vectorizer::generate_polygon_hatch;

/// Transform raw vector polylines into physical bed coordinates (mm, Y-up CNC space).
pub fn transform_vector_to_bed(
    doc: &VectorDocument,
    transform: &TransformSettings,
    pen: &PenSettings,
    include_hatch_fill: bool,
) -> Vec<Polyline> {
    let Some((bmin, bmax)) = doc.bounds() else {
        return Vec::new();
    };

    let raw_w = (bmax.x - bmin.x).max(1e-6);
    let raw_h = (bmax.y - bmin.y).max(1e-6);
    let center_x = bmin.x + raw_w * 0.5;
    let center_y = bmin.y + raw_h * 0.5;

    let rad = deg_to_rad(transform.rotation_deg);
    let cos_a = rad.cos();
    let sin_a = rad.sin();

    let scale_mh = if transform.mirror_h { -1.0 } else { 1.0 };
    // Convert Y-down image/SVG coordinates into Y-up CNC coordinates unless flipped
    let base_mv = if doc.y_down { -1.0 } else { 1.0 };
    let scale_mv = if transform.mirror_v { -base_mv } else { base_mv };

    let mut rotated: Vec<Polyline> = Vec::with_capacity(doc.polylines.len());
    let mut r_min_x = f64::INFINITY;
    let mut r_max_x = f64::NEG_INFINITY;
    let mut r_min_y = f64::INFINITY;
    let mut r_max_y = f64::NEG_INFINITY;

    for poly in &doc.polylines {
        if poly.len() < 2 {
            continue;
        }
        let mut new_poly = Vec::with_capacity(poly.len());
        for pt in poly {
            let rx = (pt.x - center_x) * scale_mh;
            let ry = (pt.y - center_y) * scale_mv;
            let tx = rx * cos_a - ry * sin_a;
            let ty = rx * sin_a + ry * cos_a;
            r_min_x = r_min_x.min(tx);
            r_max_x = r_max_x.max(tx);
            r_min_y = r_min_y.min(ty);
            r_max_y = r_max_y.max(ty);
            new_poly.push(Point2::new(tx, ty));
        }
        rotated.push(new_poly);
    }

    if rotated.is_empty() {
        return Vec::new();
    }

    let rot_w = (r_max_x - r_min_x).max(1e-6);
    let rot_h = (r_max_y - r_min_y).max(1e-6);

    let (scale_x, scale_y) = match transform.paper_preset {
        PaperPreset::Original1to1 => (1.0, 1.0),
        PaperPreset::CustomFree => {
            if transform.custom_width_mm > 0.0 && transform.custom_height_mm > 0.0 {
                if transform.keep_aspect_ratio {
                    let s = (transform.custom_width_mm / rot_w)
                        .min(transform.custom_height_mm / rot_h);
                    (s, s)
                } else {
                    (
                        transform.custom_width_mm / rot_w,
                        transform.custom_height_mm / rot_h,
                    )
                }
            } else {
                (1.0, 1.0)
            }
        }
        preset => {
            if let Some((pw, ph)) = preset.dimensions_mm() {
                let usable_w = (pw - 2.0 * transform.margin_mm).max(1.0);
                let usable_h = (ph - 2.0 * transform.margin_mm).max(1.0);
                let s = (usable_w / rot_w).min(usable_h / rot_h);
                (s, s)
            } else {
                (1.0, 1.0)
            }
        }
    };

    let mut transformed: Vec<Polyline> = rotated
        .into_iter()
        .map(|poly| {
            poly.into_iter()
                .map(|p| {
                    Point2::new(
                        ((transform.anchor_x + p.x * scale_x) * 100.0).round() / 100.0,
                        ((transform.anchor_y + p.y * scale_y) * 100.0).round() / 100.0,
                    )
                })
                .collect()
        })
        .collect();

    if include_hatch_fill && pen.fill_shapes {
        let mut hatches = generate_polygon_hatch(&transformed, pen.pen_tip_mm.max(0.2));
        transformed.append(&mut hatches);
    }

    if pen.optimize_paths {
        transformed = optimize_polyline_order(transformed);
    }

    transformed
}

/// Fast spatial-grid Nearest-Neighbor path ordering with polyline reversal to minimize pen-up travel.
/// Runs in ~O(N) average time (milliseconds even for 30,000+ hatch/stipple paths instead of O(N^2)!).
pub fn optimize_polyline_order(mut polylines: Vec<Polyline>) -> Vec<Polyline> {
    polylines.retain(|p| p.len() >= 2);
    let n = polylines.len();
    if n <= 1 {
        return polylines;
    }

    // Compute bounding box for spatial grid hashing
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut endpoints: Vec<(Point2, Point2)> = Vec::with_capacity(n);
    for p in &polylines {
        let a = p[0];
        let b = *p.last().unwrap();
        min_x = min_x.min(a.x).min(b.x);
        min_y = min_y.min(a.y).min(b.y);
        max_x = max_x.max(a.x).max(b.x);
        max_y = max_y.max(a.y).max(b.y);
        endpoints.push((a, b));
    }

    let grid_dim: usize = if n > 4000 { 48 } else if n > 500 { 24 } else { 8 };
    let span_x = (max_x - min_x).max(1e-3);
    let span_y = (max_y - min_y).max(1e-3);
    let inv_cx = (grid_dim as f64) / span_x;
    let inv_cy = (grid_dim as f64) / span_y;

    let cell_of = |pt: Point2| -> (usize, usize) {
        let cx = (((pt.x - min_x) * inv_cx).floor() as isize).clamp(0, (grid_dim - 1) as isize)
            as usize;
        let cy = (((pt.y - min_y) * inv_cy).floor() as isize).clamp(0, (grid_dim - 1) as isize)
            as usize;
        (cx, cy)
    };

    // Each bucket holds `(poly_idx, is_end)` entries
    let mut buckets: Vec<Vec<(usize, bool)>> = vec![Vec::new(); grid_dim * grid_dim];
    for (i, &(a, b)) in endpoints.iter().enumerate() {
        let (ax, ay) = cell_of(a);
        buckets[ay * grid_dim + ax].push((i, false));
        let (bx, by) = cell_of(b);
        buckets[by * grid_dim + bx].push((i, true));
    }

    let mut used = vec![false; n];
    let mut ordered = Vec::with_capacity(n);
    let mut cursor = Point2::new(0.0, 0.0);
    let mut fallback_scan = 0usize;

    let dist_sq = |a: Point2, b: Point2| -> f64 {
        let dx = a.x - b.x;
        let dy = a.y - b.y;
        dx * dx + dy * dy
    };

    for _ in 0..n {
        let (cx, cy) = cell_of(cursor);
        let mut best_idx = usize::MAX;
        let mut best_rev = false;
        let mut best_d2 = f64::INFINITY;

        // Expanding Chebyshev ring search around cursor's cell
        let max_ring = grid_dim;
        for ring in 0..max_ring {
            let x0 = cx.saturating_sub(ring);
            let x1 = (cx + ring).min(grid_dim - 1);
            let y0 = cy.saturating_sub(ring);
            let y1 = (cy + ring).min(grid_dim - 1);

            for gy in y0..=y1 {
                for gx in x0..=x1 {
                    if ring > 0 && gx > x0 && gx < x1 && gy > y0 && gy < y1 {
                        continue;
                    }
                    let bucket = &mut buckets[gy * grid_dim + gx];
                    // Compact used entries lazily so buckets stay tiny and O(1)!
                    let mut k = 0;
                    while k < bucket.len() {
                        let (idx, is_end) = bucket[k];
                        if used[idx] {
                            bucket.swap_remove(k);
                            continue;
                        }
                        let pt = if is_end { endpoints[idx].1 } else { endpoints[idx].0 };
                        let d2 = dist_sq(cursor, pt);
                        if d2 < best_d2 {
                            best_d2 = d2;
                            best_idx = idx;
                            best_rev = is_end;
                        }
                        k += 1;
                    }
                }
            }

            // Once we've found a match and checked 1 extra ring for corner safety, stop immediately!
            if best_idx != usize::MAX && ring >= 1 {
                break;
            }
            if best_idx != usize::MAX && best_d2 < 1e-4 {
                break;
            }
        }

        if best_idx == usize::MAX {
            while fallback_scan < n && used[fallback_scan] {
                fallback_scan += 1;
            }
            best_idx = fallback_scan;
            best_rev = false;
        }

        used[best_idx] = true;
        let mut chosen = std::mem::take(&mut polylines[best_idx]);
        if best_rev {
            chosen.reverse();
        }
        cursor = *chosen.last().unwrap();
        ordered.push(chosen);
    }

    ordered
}

/// Generate GRBL Pen Plotter G-code, preview segments, and plot statistics.
pub fn generate_gcode(
    polylines: &[Polyline],
    pen: &PenSettings,
    bed: &BedSettings,
) -> (String, Vec<ToolpathSegment>, PlotStats) {
    let mut stats = compute_polyline_stats(polylines, pen, bed);
    let est_time_str = stats.formatted_time();

    let mut out = String::with_capacity(polylines.len() * 180 + 512);
    let mut segments = Vec::new();
    let mut line_no = 0usize;

    let push_line = |buf: &mut String, line_no: &mut usize, s: &str| {
        buf.push_str(s);
        buf.push('\n');
        *line_no += 1;
    };

    push_line(
        &mut out,
        &mut line_no,
        &format!("; --- Ink Code (GRBL) ---"),
    );
    push_line(
        &mut out,
        &mut line_no,
        &format!(
            "; Paths: {} | Draw: {:.1}mm | Travel: {:.1}mm | Est. Time: {}",
            stats.path_count, stats.draw_distance_mm, stats.travel_distance_mm, est_time_str
        ),
    );
    push_line(&mut out, &mut line_no, "G21 ; Units: millimeters");
    push_line(&mut out, &mut line_no, "G90 ; Positioning: absolute");

    emit_pen_up(&mut out, &mut line_no, pen, "Initial Pen UP");
    push_line(
        &mut out,
        &mut line_no,
        &format!("G0 X0.00 Y0.00 F{} ; Move to origin", pen.travel_rate),
    );
    push_line(&mut out, &mut line_no, "");

    let mut cursor = Point2::new(0.0, 0.0);

    for (idx, poly) in polylines.iter().enumerate() {
        if poly.len() < 2 {
            continue;
        }
        push_line(&mut out, &mut line_no, &format!("; --- Path #{} ---", idx + 1));
        let start = poly[0];

        // Rapid travel to path start (pen UP)
        let travel_line = line_no;
        match pen.mechanism {
            PenMechanism::ServoPwm => {
                push_line(
                    &mut out,
                    &mut line_no,
                    &format!("G0 X{:.2} Y{:.2} F{}", start.x, start.y, pen.travel_rate),
                );
            }
            PenMechanism::ZAxis | PenMechanism::CombinedServoAndZ => {
                push_line(
                    &mut out,
                    &mut line_no,
                    &format!(
                        "G0 X{:.2} Y{:.2} Z{:.2} F{}",
                        start.x, start.y, pen.z_up_mm, pen.travel_rate
                    ),
                );
            }
        }
        if cursor.dist(start) > 1e-4 {
            segments.push(ToolpathSegment {
                from: cursor,
                to: start,
                is_draw: false,
                gcode_line: travel_line,
            });
        }
        cursor = start;

        // Pen DOWN
        emit_pen_down(&mut out, &mut line_no, pen);

        // Draw polyline segments
        let mut first_draw = true;
        for &pt in &poly[1..] {
            let draw_line = line_no;
            if first_draw {
                push_line(
                    &mut out,
                    &mut line_no,
                    &format!("G1 X{:.2} Y{:.2} F{}", pt.x, pt.y, pen.feed_rate),
                );
                first_draw = false;
            } else {
                push_line(
                    &mut out,
                    &mut line_no,
                    &format!("G1 X{:.2} Y{:.2}", pt.x, pt.y),
                );
            }
            segments.push(ToolpathSegment {
                from: cursor,
                to: pt,
                is_draw: true,
                gcode_line: draw_line,
            });
            cursor = pt;
        }

        // Pen UP
        emit_pen_up(&mut out, &mut line_no, pen, "Lift Pen");
        push_line(&mut out, &mut line_no, "");
    }

    push_line(&mut out, &mut line_no, "; --- End of Job ---");
    emit_pen_up(&mut out, &mut line_no, pen, "Final Pen UP");
    if pen.return_home_at_end {
        let home_line = line_no;
        push_line(
            &mut out,
            &mut line_no,
            &format!("G0 X0.00 Y0.00 F{} ; Return Home", pen.travel_rate),
        );
        let origin = Point2::new(0.0, 0.0);
        if cursor.dist(origin) > 1e-4 {
            segments.push(ToolpathSegment {
                from: cursor,
                to: origin,
                is_draw: false,
                gcode_line: home_line,
            });
        }
    }
    if pen.disable_motors_at_end {
        push_line(&mut out, &mut line_no, "M84 ; Disable steppers");
    }

    stats.draw_segments = segments.iter().filter(|s| s.is_draw).count();
    stats.travel_segments = segments.iter().filter(|s| !s.is_draw).count();

    (out, segments, stats)
}

fn emit_pen_up(buf: &mut String, line_no: &mut usize, pen: &PenSettings, comment: &str) {
    match pen.mechanism {
        PenMechanism::ServoPwm => {
            let _ = writeln!(buf, "{} ; {}", pen.pen_up_cmd.trim(), comment);
            *line_no += 1;
        }
        PenMechanism::ZAxis => {
            let _ = writeln!(buf, "G0 Z{:.2} ; {}", pen.z_up_mm, comment);
            *line_no += 1;
        }
        PenMechanism::CombinedServoAndZ => {
            let _ = writeln!(buf, "G0 Z{:.2} ; {} (Z)", pen.z_up_mm, comment);
            *line_no += 1;
            let _ = writeln!(buf, "{} ; {} (Servo)", pen.pen_up_cmd.trim(), comment);
            *line_no += 1;
        }
    }
    if pen.dwell_sec > 0.001 {
        let _ = writeln!(buf, "G4 P{:.2} ; Pen dwell", pen.dwell_sec);
        *line_no += 1;
    }
}

fn emit_pen_down(buf: &mut String, line_no: &mut usize, pen: &PenSettings) {
    match pen.mechanism {
        PenMechanism::ServoPwm => {
            let _ = writeln!(buf, "{} ; Pen DOWN (Servo)", pen.pen_down_cmd.trim());
            *line_no += 1;
        }
        PenMechanism::ZAxis => {
            let _ = writeln!(
                buf,
                "G1 Z{:.2} F{} ; Pen DOWN (Z)",
                pen.z_down_mm, pen.z_feed_rate
            );
            *line_no += 1;
        }
        PenMechanism::CombinedServoAndZ => {
            let _ = writeln!(buf, "{} ; Pen DOWN (Servo)", pen.pen_down_cmd.trim());
            *line_no += 1;
            let _ = writeln!(
                buf,
                "G1 Z{:.2} F{} ; Pen DOWN (Z)",
                pen.z_down_mm, pen.z_feed_rate
            );
            *line_no += 1;
        }
    }
    if pen.dwell_sec > 0.001 {
        let _ = writeln!(buf, "G4 P{:.2} ; Pen dwell", pen.dwell_sec);
        *line_no += 1;
    }
}

/// Typical CoreXY / 2020 pen plotter acceleration (mm/s²) used for kinematic time estimation.
const DEFAULT_ACCEL_MM_S2: f64 = 400.0;
/// Per-command GRBL serial/planner overhead (seconds).
const CMD_OVERHEAD_SEC: f64 = 0.008;

/// Estimate trapezoidal/triangular move duration (seconds) for a segment of length `dist`
/// given `v_entry`, `v_exit`, and cruise speed `v_max` (all in mm/s).
fn estimate_move_seconds(dist: f64, v_max: f64, v_entry: f64, v_exit: f64) -> f64 {
    if dist <= 1e-6 || v_max <= 1e-6 {
        return 0.0;
    }
    let a = DEFAULT_ACCEL_MM_S2;
    let ve = v_entry.min(v_max);
    let vx = v_exit.min(v_max);
    let d_ramp = ((v_max * v_max) - 0.5 * (ve * ve + vx * vx)) / a;
    let motion_t = if dist >= d_ramp {
        let d_cruise = dist - d_ramp.max(0.0);
        (v_max - ve).max(0.0) / a + (v_max - vx).max(0.0) / a + d_cruise / v_max
    } else {
        let v_peak = (a * dist + 0.5 * (ve * ve + vx * vx)).sqrt().min(v_max);
        (2.0 * v_peak - ve - vx).max(0.0) / a
    };
    motion_t + CMD_OVERHEAD_SEC
}

/// Junction speed factor in `[0.0, 1.0]` based on turning angle between consecutive unit directions.
fn junction_speed_factor(prev_dir: Option<(f64, f64)>, cur_dir: (f64, f64)) -> f64 {
    let Some(p) = prev_dir else {
        return 0.0;
    };
    let cos_t = (p.0 * cur_dir.0 + p.1 * cur_dir.1).clamp(-1.0, 1.0);
    if cos_t <= 0.0 {
        0.0
    } else {
        cos_t * cos_t
    }
}

pub fn compute_polyline_stats(
    polylines: &[Polyline],
    pen: &PenSettings,
    bed: &BedSettings,
) -> PlotStats {
    let mut stats = PlotStats {
        in_bounds: true,
        ..Default::default()
    };

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let draw_speed = (pen.feed_rate as f64 / 60.0).max(1.0);
    let travel_speed = (pen.travel_rate as f64 / 60.0).max(1.0);
    let z_stroke_sec = match pen.mechanism {
        PenMechanism::ServoPwm => 0.0,
        PenMechanism::ZAxis | PenMechanism::CombinedServoAndZ => {
            let dz = (pen.z_up_mm - pen.z_down_mm).abs();
            let z_speed = (pen.z_feed_rate as f64 / 60.0).max(1.0);
            (2.0 * dz) / z_speed
        }
    };

    let mut cursor = Point2::new(0.0, 0.0);
    let mut total_dwell = 0.0;
    let mut motion_sec = 0.0;

    for poly in polylines {
        if poly.len() < 2 {
            continue;
        }
        stats.path_count += 1;
        let start = poly[0];
        let travel_d = cursor.dist(start);
        stats.travel_distance_mm += travel_d;
        motion_sec += estimate_move_seconds(travel_d, travel_speed, 0.0, 0.0);
        total_dwell += pen.dwell_sec * 2.0 + z_stroke_sec;

        for pt in poly {
            min_x = min_x.min(pt.x);
            min_y = min_y.min(pt.y);
            max_x = max_x.max(pt.x);
            max_y = max_y.max(pt.y);
        }

        let mut prev_dir: Option<(f64, f64)> = None;
        for i in 0..(poly.len() - 1) {
            let a = poly[i];
            let b = poly[i + 1];
            let d = a.dist(b);
            if d <= 1e-6 {
                continue;
            }
            let dir = ((b.x - a.x) / d, (b.y - a.y) / d);
            let v_entry = draw_speed * junction_speed_factor(prev_dir, dir);
            let v_exit = if i + 2 < poly.len() {
                let c = poly[i + 2];
                let d_next = b.dist(c);
                if d_next > 1e-6 {
                    let next_dir = ((c.x - b.x) / d_next, (c.y - b.y) / d_next);
                    draw_speed * junction_speed_factor(Some(dir), next_dir)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            motion_sec += estimate_move_seconds(d, draw_speed, v_entry, v_exit);
            stats.draw_distance_mm += d;
            stats.draw_segments += 1;
            prev_dir = Some(dir);
        }
        stats.travel_segments += 1;
        cursor = *poly.last().unwrap();
    }

    if stats.path_count > 0 {
        if pen.return_home_at_end {
            let ret_d = cursor.dist(Point2::new(0.0, 0.0));
            stats.travel_distance_mm += ret_d;
            motion_sec += estimate_move_seconds(ret_d, travel_speed, 0.0, 0.0);
        }
        stats.bounds_min = Some(Point2::new(min_x, min_y));
        stats.bounds_max = Some(Point2::new(max_x, max_y));
        stats.in_bounds =
            min_x >= 0.0 && max_x <= bed.width_mm && min_y >= 0.0 && max_y <= bed.height_mm;
    }

    stats.estimated_seconds = motion_sec + total_dwell;
    stats
}

/// Parse user-edited or external G-code / `.nc` / `.ngc` / `.tap` files back into toolpath segments & stats.
/// Supports G0/G1 linear moves, G2/G3 CW/CCW arcs (I/J offsets or R radius), G20/G21 units, G90/G91 modes,
/// `%` delimiters, `N` line numbers, and smart auto-detection of Z-axis vs Servo/Laser vs pure-2D `.nc` files.
pub fn parse_gcode(
    gcode: &str,
    pen: &PenSettings,
    bed: &BedSettings,
) -> (Vec<ToolpathSegment>, PlotStats) {
    // Lightweight pre-scan so external .nc files using Z-axis plunge OR M3/M5 OR pure 2D G1/G2/G3
    // always preview accurately regardless of the user's currently configured pen mechanism!
    let mut file_has_m3_or_s = false;
    let mut file_z_min = f64::INFINITY;
    let mut file_z_max = f64::NEG_INFINITY;
    for raw_line in gcode.lines() {
        let cleaned = strip_gcode_comments(raw_line).trim().to_uppercase();
        if cleaned.is_empty() || cleaned.starts_with('%') {
            continue;
        }
        for (ch, val) in tokenize_gcode(&cleaned) {
            match ch {
                'M' => {
                    let m = val.round() as i32;
                    if m == 3 || m == 4 || m == 5 {
                        file_has_m3_or_s = true;
                    }
                }
                'S' => {
                    if val > 0.0 {
                        file_has_m3_or_s = true;
                    }
                }
                'Z' => {
                    file_z_min = file_z_min.min(val);
                    file_z_max = file_z_max.max(val);
                }
                _ => {}
            }
        }
    }
    let file_has_z_plunge = file_z_min.is_finite() && (file_z_max - file_z_min) > 1e-3;
    let auto_z_mid = if file_has_z_plunge {
        (file_z_min + file_z_max) * 0.5
    } else {
        (pen.z_up_mm + pen.z_down_mm) * 0.5
    };

    let mut segments = Vec::new();
    let mut cursor = Point2::new(0.0, 0.0);
    let mut cur_z = if file_has_z_plunge {
        file_z_max
    } else {
        pen.z_up_mm
    };
    let mut modal_g: u32 = 0; // 0 = rapid, 1 = linear, 2 = CW arc, 3 = CCW arc
    let mut absolute = true;
    let mut arc_ijk_absolute = false; // G91.1 default (incremental I/J), G90.1 = absolute
    let mut unit_scale = 1.0; // G21 mm = 1.0, G20 inch = 25.4
    let mut servo_down = false;
    let mut pen_down_s_threshold = extract_s_value(&pen.pen_down_cmd).unwrap_or(10.0) * 0.5;
    if pen_down_s_threshold <= 0.0 {
        pen_down_s_threshold = 1.0;
    }

    let mut cur_draw_feed = pen.feed_rate as f64;
    let mut cur_travel_feed = pen.travel_rate as f64;
    let mut stats = PlotStats {
        in_bounds: true,
        ..Default::default()
    };
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut in_path = false;
    let mut total_dwell = 0.0;
    let mut prev_dir: Option<(f64, f64)> = None;
    let mut prev_was_draw = false;

    for (line_idx, raw_line) in gcode.lines().enumerate() {
        let line = strip_gcode_comments(raw_line).trim().to_uppercase();
        if line.is_empty() || line.starts_with('%') {
            continue;
        }

        let mut x_val: Option<f64> = None;
        let mut y_val: Option<f64> = None;
        let mut z_val: Option<f64> = None;
        let mut i_val: Option<f64> = None;
        let mut j_val: Option<f64> = None;
        let mut r_val: Option<f64> = None;
        let mut s_val: Option<f64> = None;
        let mut p_val: Option<f64> = None;
        let mut is_dwell = false;

        for token in tokenize_gcode(&line) {
            let (letter, val) = token;
            match letter {
                'G' => {
                    if (val - 90.1).abs() < 0.05 {
                        arc_ijk_absolute = true;
                    } else if (val - 91.1).abs() < 0.05 {
                        arc_ijk_absolute = false;
                    } else {
                        let g = val.round() as i32;
                        match g {
                            0 => modal_g = 0,
                            1 => modal_g = 1,
                            2 => modal_g = 2,
                            3 => modal_g = 3,
                            4 => is_dwell = true,
                            20 => unit_scale = 25.4,
                            21 => unit_scale = 1.0,
                            90 => absolute = true,
                            91 => absolute = false,
                            _ => {}
                        }
                    }
                }
                'M' => {
                    let m = val.round() as i32;
                    if m == 5 {
                        servo_down = false;
                    } else if m == 3 || m == 4 {
                        servo_down = true;
                    }
                }
                'X' => x_val = Some(val * unit_scale),
                'Y' => y_val = Some(val * unit_scale),
                'Z' => z_val = Some(val * unit_scale),
                'I' => i_val = Some(val * unit_scale),
                'J' => j_val = Some(val * unit_scale),
                'R' => r_val = Some(val * unit_scale),
                'F' => {
                    if val > 0.0 {
                        let f_mm = val * unit_scale;
                        if modal_g == 0 {
                            cur_travel_feed = f_mm;
                        } else {
                            cur_draw_feed = f_mm;
                        }
                    }
                }
                'S' => s_val = Some(val),
                'P' => p_val = Some(val),
                _ => {}
            }
        }

        if let Some(s) = s_val {
            servo_down = s >= pen_down_s_threshold;
        }
        if is_dwell {
            if let Some(p) = p_val {
                // GRBL uses seconds (e.g. G4 P0.25); some CAM postprocessors emit ms (e.g. G4 P250).
                total_dwell += if p >= 50.0 { p / 1000.0 } else { p };
            }
            continue;
        }
        if let Some(z) = z_val {
            let next_z = if absolute { z } else { cur_z + z };
            let dz = (next_z - cur_z).abs();
            if dz > 1e-4 && x_val.is_none() && y_val.is_none() {
                let z_feed = (pen.z_feed_rate as f64 / 60.0).max(1.0);
                stats.estimated_seconds += estimate_move_seconds(dz, z_feed, 0.0, 0.0);
            }
            cur_z = next_z;
        }

        let has_xy_or_arc = x_val.is_some()
            || y_val.is_some()
            || ((modal_g == 2 || modal_g == 3) && (i_val.is_some() || j_val.is_some() || r_val.is_some()));

        if has_xy_or_arc {
            let nx = match x_val {
                Some(x) => {
                    if absolute {
                        x
                    } else {
                        cursor.x + x
                    }
                }
                None => cursor.x,
            };
            let ny = match y_val {
                Some(y) => {
                    if absolute {
                        y
                    } else {
                        cursor.y + y
                    }
                }
                None => cursor.y,
            };
            let target = Point2::new(nx, ny);

            let pen_is_down = if modal_g == 0 {
                false
            } else if file_has_z_plunge && !file_has_m3_or_s {
                cur_z <= auto_z_mid
            } else if file_has_m3_or_s && !file_has_z_plunge {
                servo_down
            } else if file_has_z_plunge && file_has_m3_or_s {
                match pen.mechanism {
                    PenMechanism::ServoPwm => servo_down && cur_z <= auto_z_mid,
                    PenMechanism::ZAxis => cur_z <= auto_z_mid,
                    PenMechanism::CombinedServoAndZ => servo_down || cur_z <= auto_z_mid,
                }
            } else {
                // Pure 2D G0/G1/G2/G3 .nc file with neither Z nor M3/M5
                true
            };

            let move_pts: Vec<Point2> = if modal_g == 2 || modal_g == 3 {
                interpolate_gcode_arc(
                    cursor,
                    target,
                    i_val,
                    j_val,
                    r_val,
                    modal_g == 2,
                    arc_ijk_absolute,
                )
            } else {
                vec![cursor, target]
            };

            for w in move_pts.windows(2) {
                let a = w[0];
                let b = w[1];
                let dist = a.dist(b);
                if dist <= 1e-4 {
                    continue;
                }
                segments.push(ToolpathSegment {
                    from: a,
                    to: b,
                    is_draw: pen_is_down,
                    gcode_line: line_idx,
                });

                let dir = ((b.x - a.x) / dist, (b.y - a.y) / dist);
                let speed = if pen_is_down {
                    (cur_draw_feed / 60.0).max(1.0)
                } else {
                    (cur_travel_feed / 60.0).max(1.0)
                };
                let v_entry = if prev_was_draw == pen_is_down {
                    speed * junction_speed_factor(prev_dir, dir)
                } else {
                    0.0
                };
                let v_exit = if move_pts.len() > 2 { speed * 0.8 } else { 0.0 };
                stats.estimated_seconds += estimate_move_seconds(dist, speed, v_entry, v_exit);
                prev_dir = Some(dir);
                prev_was_draw = pen_is_down;

                if pen_is_down {
                    if !in_path {
                        stats.path_count += 1;
                        in_path = true;
                    }
                    stats.draw_segments += 1;
                    stats.draw_distance_mm += dist;

                    for pt in [a, b] {
                        min_x = min_x.min(pt.x);
                        min_y = min_y.min(pt.y);
                        max_x = max_x.max(pt.x);
                        max_y = max_y.max(pt.y);
                    }
                } else {
                    in_path = false;
                    stats.travel_segments += 1;
                    stats.travel_distance_mm += dist;
                }
            }
            cursor = target;
        }
    }

    stats.estimated_seconds += total_dwell;
    if min_x.is_finite() {
        stats.bounds_min = Some(Point2::new(min_x, min_y));
        stats.bounds_max = Some(Point2::new(max_x, max_y));
        stats.in_bounds =
            min_x >= 0.0 && max_x <= bed.width_mm && min_y >= 0.0 && max_y <= bed.height_mm;
    }

    (segments, stats)
}

/// Interpolate a G02 (CW) or G03 (CCW) circular arc from `start` to `end` into smooth chord segments.
fn interpolate_gcode_arc(
    start: Point2,
    end: Point2,
    i_val: Option<f64>,
    j_val: Option<f64>,
    r_val: Option<f64>,
    clockwise: bool,
    ijk_absolute: bool,
) -> Vec<Point2> {
    let center = if i_val.is_some() || j_val.is_some() {
        let iv = i_val.unwrap_or(0.0);
        let jv = j_val.unwrap_or(0.0);
        if ijk_absolute {
            Point2::new(iv, jv)
        } else {
            Point2::new(start.x + iv, start.y + jv)
        }
    } else if let Some(r_raw) = r_val {
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let chord = dx.hypot(dy);
        let r = r_raw.abs();
        if chord < 1e-6 || r < chord * 0.5 - 1e-5 {
            return vec![start, end];
        }
        let h = (r * r - (chord * 0.5).powi(2)).max(0.0).sqrt();
        let mx = (start.x + end.x) * 0.5;
        let my = (start.y + end.y) * 0.5;
        // Left-hand normal (-dy/chord, dx/chord)
        let nx = -dy / chord;
        let ny = dx / chord;
        // Positive R picks shorter arc (<=180 deg); negative R picks longer arc (>180 deg)
        let sign = if (clockwise && r_raw > 0.0) || (!clockwise && r_raw < 0.0) {
            -1.0
        } else {
            1.0
        };
        Point2::new(mx + sign * h * nx, my + sign * h * ny)
    } else {
        return vec![start, end];
    };

    let r0 = start.dist(center);
    let r1 = end.dist(center);
    if r0 < 1e-5 {
        return vec![start, end];
    }

    let a0 = (start.y - center.y).atan2(start.x - center.x);
    let a1 = (end.y - center.y).atan2(end.x - center.x);
    let mut sweep = a1 - a0;

    let is_full_circle = start.dist(end) < 1e-4;
    if is_full_circle {
        sweep = if clockwise {
            -std::f64::consts::TAU
        } else {
            std::f64::consts::TAU
        };
    } else if clockwise {
        if sweep >= 0.0 {
            sweep -= std::f64::consts::TAU;
        }
    } else if sweep <= 0.0 {
        sweep += std::f64::consts::TAU;
    }

    let arc_len = sweep.abs() * ((r0 + r1) * 0.5);
    let steps = ((arc_len / 0.8).ceil() as usize).clamp(4, 360);
    let mut pts = Vec::with_capacity(steps + 1);
    pts.push(start);
    for s in 1..steps {
        let t = s as f64 / steps as f64;
        let a = a0 + sweep * t;
        let r = r0 + (r1 - r0) * t;
        pts.push(Point2::new(center.x + r * a.cos(), center.y + r * a.sin()));
    }
    pts.push(end);
    pts
}

/// Convert an `.nc` / `.gcode` file's draw toolpaths into a Y-down `VectorDocument` for Studio editing!
pub fn gcode_to_vector_doc(
    gcode: &str,
    name: &str,
    pen: &PenSettings,
    bed: &BedSettings,
) -> Result<VectorDocument, String> {
    let (segments, _) = parse_gcode(gcode, pen, bed);
    let mut polylines: Vec<Polyline> = Vec::new();
    let mut current: Polyline = Vec::new();

    for seg in segments {
        if seg.is_draw {
            if let Some(&last) = current.last() {
                if last.dist(seg.from) <= 0.05 {
                    current.push(seg.to);
                } else {
                    if current.len() >= 2 {
                        polylines.push(std::mem::take(&mut current));
                    } else {
                        current.clear();
                    }
                    current.push(seg.from);
                    current.push(seg.to);
                }
            } else {
                current.push(seg.from);
                current.push(seg.to);
            }
        } else if current.len() >= 2 {
            polylines.push(std::mem::take(&mut current));
        } else {
            current.clear();
        }
    }
    if current.len() >= 2 {
        polylines.push(current);
    }

    if polylines.is_empty() {
        return Err(format!("No draw paths found in '{name}'."));
    }

    // Flip Y from CNC Y-up into Studio Y-down coordinates cleanly
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for poly in &polylines {
        for pt in poly {
            min_x = min_x.min(pt.x);
            min_y = min_y.min(pt.y);
            max_x = max_x.max(pt.x);
            max_y = max_y.max(pt.y);
        }
    }

    for poly in &mut polylines {
        for pt in poly {
            pt.x -= min_x;
            pt.y = max_y - pt.y;
        }
    }

    Ok(VectorDocument {
        polylines,
        source_width: (max_x - min_x).max(1.0),
        source_height: (max_y - min_y).max(1.0),
        source_name: name.to_string(),
        y_down: true,
    })
}

/// Generate a dry-run bounding box framing sequence (Pen UP) like LaserGRBL's Frame button.
pub fn generate_frame_commands(stats: &PlotStats, pen: &PenSettings) -> Option<Vec<String>> {
    let (bmin, bmax) = (stats.bounds_min?, stats.bounds_max?);
    let mut cmds = vec!["G21".into(), "G90".into()];

    match pen.mechanism {
        PenMechanism::ServoPwm => cmds.push(pen.pen_up_cmd.trim().to_string()),
        PenMechanism::ZAxis => cmds.push(format!("G0 Z{:.2}", pen.z_up_mm)),
        PenMechanism::CombinedServoAndZ => {
            cmds.push(format!("G0 Z{:.2}", pen.z_up_mm));
            cmds.push(pen.pen_up_cmd.trim().to_string());
        }
    }

    let f = pen.travel_rate;
    cmds.push(format!("G0 X{:.2} Y{:.2} F{f}", bmin.x, bmin.y));
    cmds.push(format!("G1 X{:.2} Y{:.2} F{f}", bmax.x, bmin.y));
    cmds.push(format!("G1 X{:.2} Y{:.2} F{f}", bmax.x, bmax.y));
    cmds.push(format!("G1 X{:.2} Y{:.2} F{f}", bmin.x, bmax.y));
    cmds.push(format!("G1 X{:.2} Y{:.2} F{f}", bmin.x, bmin.y));
    Some(cmds)
}

pub fn strip_gcode_comments(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_paren = false;
    for ch in line.chars() {
        match ch {
            ';' if !in_paren => break,
            '(' => in_paren = true,
            ')' => in_paren = false,
            _ if !in_paren => out.push(ch),
            _ => {}
        }
    }
    out
}

fn tokenize_gcode(line: &str) -> Vec<(char, f64)> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_alphabetic() {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() {
                let nc = bytes[end] as char;
                if nc.is_ascii_digit() || nc == '.' || nc == '-' || nc == '+' {
                    end += 1;
                } else {
                    break;
                }
            }
            if end > start {
                if let Ok(val) = line[start..end].parse::<f64>() {
                    tokens.push((c, val));
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    tokens
}

fn extract_s_value(cmd: &str) -> Option<f64> {
    let upper = cmd.to_uppercase();
    for (ch, val) in tokenize_gcode(&upper) {
        if ch == 'S' {
            return Some(val);
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedRateMode {
    Multiply,
    SetExact,
}

#[derive(Debug, Clone)]
pub struct FeedRateAdjustResult {
    pub gcode: String,
    pub draw_modified_count: usize,
    pub travel_modified_count: usize,
    pub total_modified_count: usize,
}

/// Adjust or boost separate Drawing (`G1/G2/G3`) and Travel (`G0`) feed rates (`F...`) inside an `.nc` / G-Code file
/// with NO upper speed limit, while preserving all comments (`(...)` and `;...`), line numbers, arcs, and formatting.
pub fn adjust_nc_feed_rate(
    gcode: &str,
    mode: FeedRateMode,
    draw_value: f64,
    travel_value: f64,
    skip_z_only_plunge: bool,
) -> FeedRateAdjustResult {
    let line_ending = if gcode.contains("\r\n") { "\r\n" } else { "\n" };
    let trailing_newline = gcode.ends_with('\n');
    let mut out_lines: Vec<String> = Vec::new();
    let mut draw_modified_count = 0usize;
    let mut travel_modified_count = 0usize;
    let mut modal_is_travel = true; // G0 rapid by default until G1/G2/G3 appears

    let format_f = |f: f64| -> String {
        let clamped = f.max(1.0);
        let rounded = (clamped * 10.0).round() / 10.0;
        if (rounded - rounded.round()).abs() < 1e-4 {
            format!("{:.0}", rounded)
        } else {
            format!("{:.1}", rounded)
        }
    };

    for raw_line in gcode.lines() {
        let stripped = strip_gcode_comments(raw_line).to_uppercase();
        if stripped.trim().is_empty() || stripped.trim().starts_with('%') {
            out_lines.push(raw_line.to_string());
            continue;
        }

        // Update modal G0 (travel) vs G1/G2/G3 (drawing) and check Z-only plunge safety
        let mut has_z = false;
        let mut has_xy = false;
        for (ch, val) in tokenize_gcode(&stripped) {
            match ch {
                'G' => {
                    let g = val.round() as i32;
                    if g == 0 {
                        modal_is_travel = true;
                    } else if matches!(g, 1..=3) {
                        modal_is_travel = false;
                    }
                }
                'Z' => has_z = true,
                'X' | 'Y' | 'I' | 'J' => has_xy = true,
                _ => {}
            }
        }

        if skip_z_only_plunge && has_z && !has_xy {
            out_lines.push(raw_line.to_string());
            continue;
        }

        // Scan raw_line preserving comments & spacing, rewriting F<number> outside comments!
        let bytes = raw_line.as_bytes();
        let mut rebuilt = String::with_capacity(raw_line.len() + 12);
        let mut i = 0usize;
        let mut in_paren = false;
        let mut in_semi = false;
        let mut cur_is_travel = modal_is_travel;

        while i < bytes.len() {
            let c = bytes[i] as char;
            if in_semi {
                rebuilt.push(c);
                i += 1;
                continue;
            }
            if c == ';' && !in_paren {
                in_semi = true;
                rebuilt.push(c);
                i += 1;
                continue;
            }
            if c == '(' {
                in_paren = true;
                rebuilt.push(c);
                i += 1;
                continue;
            }
            if c == ')' && in_paren {
                in_paren = false;
                rebuilt.push(c);
                i += 1;
                continue;
            }

            // Track inline G0 / G1 / G2 / G3 transitions on the same line
            if !in_paren && (c == 'G' || c == 'g') {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() {
                    let nc = bytes[end] as char;
                    if nc.is_ascii_digit() || nc == '.' {
                        end += 1;
                    } else {
                        break;
                    }
                }
                if end > start {
                    if let Ok(g_num) = raw_line[start..end].parse::<f64>() {
                        let gi = g_num.round() as i32;
                        if gi == 0 {
                            cur_is_travel = true;
                        } else if matches!(gi, 1..=3) {
                            cur_is_travel = false;
                        }
                    }
                }
            }

            if !in_paren && (c == 'F' || c == 'f') {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() {
                    let nc = bytes[end] as char;
                    if nc.is_ascii_digit() || nc == '.' || nc == '+' || nc == '-' {
                        end += 1;
                    } else {
                        break;
                    }
                }
                if end > start {
                    if let Ok(old_f) = raw_line[start..end].parse::<f64>() {
                        if old_f > 0.0 {
                            let target_param = if cur_is_travel {
                                travel_value
                            } else {
                                draw_value
                            };
                            let new_f = match mode {
                                FeedRateMode::Multiply => (old_f * target_param).max(1.0),
                                FeedRateMode::SetExact => target_param.max(1.0),
                            };
                            rebuilt.push(c);
                            rebuilt.push_str(&format_f(new_f));
                            if cur_is_travel {
                                travel_modified_count += 1;
                            } else {
                                draw_modified_count += 1;
                            }
                            i = end;
                            continue;
                        }
                    }
                }
            }

            rebuilt.push(c);
            i += 1;
        }

        out_lines.push(rebuilt);
    }

    // In SetExact mode, if the file had NO F on drawing moves or NO F on travel moves, inject them cleanly!
    if mode == FeedRateMode::SetExact {
        if draw_modified_count == 0 {
            let target_f = draw_value.max(1.0);
            for line in &mut out_lines {
                let stripped = strip_gcode_comments(line).to_uppercase();
                let mut has_draw_g = false;
                let mut has_xy = false;
                for (ch, val) in tokenize_gcode(&stripped) {
                    if ch == 'G' && matches!(val.round() as i32, 1..=3) {
                        has_draw_g = true;
                    } else if matches!(ch, 'X' | 'Y') {
                        has_xy = true;
                    }
                }
                if has_draw_g && has_xy {
                    let insert_pos = line.find(';').or_else(|| line.find('(')).unwrap_or(line.len());
                    let (head, tail) = line.split_at(insert_pos);
                    let new_line = if tail.is_empty() {
                        format!("{} F{}", head.trim_end(), format_f(target_f))
                    } else {
                        format!("{} F{} {}", head.trim_end(), format_f(target_f), tail)
                    };
                    *line = new_line;
                    draw_modified_count = 1;
                    break;
                }
            }
        }
        if travel_modified_count == 0 {
            let target_f = travel_value.max(1.0);
            for line in &mut out_lines {
                let stripped = strip_gcode_comments(line).to_uppercase();
                let mut has_g0 = false;
                let mut has_xy = false;
                for (ch, val) in tokenize_gcode(&stripped) {
                    if ch == 'G' && val.round() as i32 == 0 {
                        has_g0 = true;
                    } else if matches!(ch, 'X' | 'Y') {
                        has_xy = true;
                    }
                }
                if has_g0 && has_xy {
                    let insert_pos = line.find(';').or_else(|| line.find('(')).unwrap_or(line.len());
                    let (head, tail) = line.split_at(insert_pos);
                    let new_line = if tail.is_empty() {
                        format!("{} F{}", head.trim_end(), format_f(target_f))
                    } else {
                        format!("{} F{} {}", head.trim_end(), format_f(target_f), tail)
                    };
                    *line = new_line;
                    travel_modified_count = 1;
                    break;
                }
            }
        }
    }

    let mut joined = out_lines.join(line_ending);
    if trailing_newline && !joined.ends_with('\n') {
        joined.push_str(line_ending);
    }

    FeedRateAdjustResult {
        gcode: joined,
        draw_modified_count,
        travel_modified_count,
        total_modified_count: draw_modified_count + travel_modified_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_and_reparse_gcode_roundtrip() {
        let polys = vec![vec![
            Point2::new(10.0, 10.0),
            Point2::new(50.0, 10.0),
            Point2::new(50.0, 50.0),
            Point2::new(10.0, 50.0),
            Point2::new(10.0, 10.0),
        ]];
        let pen = PenSettings::default();
        let bed = BedSettings::default();

        let (gcode, gen_segs, gen_stats) = generate_gcode(&polys, &pen, &bed);
        assert!(gcode.contains("G21"));
        assert!(gcode.contains("G1 X50.00 Y10.00"));
        assert!(gen_stats.in_bounds);
        assert_eq!(gen_stats.path_count, 1);

        let (parsed_segs, parsed_stats) = parse_gcode(&gcode, &pen, &bed);
        assert_eq!(parsed_stats.path_count, 1);
        assert!((parsed_stats.draw_distance_mm - 160.0).abs() < 0.2);
        assert_eq!(
            parsed_segs.iter().filter(|s| s.is_draw).count(),
            gen_segs.iter().filter(|s| s.is_draw).count()
        );
    }

    #[test]
    fn path_optimizer_reduces_travel() {
        let p_far = vec![Point2::new(200.0, 200.0), Point2::new(210.0, 200.0)];
        let p_near = vec![Point2::new(5.0, 5.0), Point2::new(10.0, 5.0)];
        let ordered = optimize_polyline_order(vec![p_far, p_near]);
        assert_eq!(ordered[0][0], Point2::new(5.0, 5.0));
    }

    #[test]
    fn parse_nc_file_with_arcs_and_z_plunge() {
        let nc = "\
%
(Test .nc CNC file with Z plunge and G02 semicircle arc)
N10 G21 G90
N20 G00 Z5.0
N30 G00 X10.0 Y20.0
N40 G01 Z-1.0 F400
N50 G02 X30.0 Y20.0 I10.0 J0.0 F1200
N60 G01 X10.0 Y20.0
N70 G00 Z5.0
%
";
        let pen = PenSettings::default(); // default is ServoPwm; auto-detect should still handle Z-plunge!
        let bed = BedSettings::default();
        let (segs, stats) = parse_gcode(nc, &pen, &bed);
        let draw_count = segs.iter().filter(|s| s.is_draw).count();
        assert!(draw_count > 10, "Expected curved G02 arc to subdivide into >10 segments, got {draw_count}");
        // Semicircle (radius 10 => pi*10 ~ 31.42mm) + straight chord 20mm => ~51.42mm
        assert!((stats.draw_distance_mm - 51.415).abs() < 0.8);
        let doc = gcode_to_vector_doc(nc, "test.nc", &pen, &bed).expect("nc to vector doc");
        assert_eq!(doc.polylines.len(), 1);
    }

    #[test]
    fn adjust_nc_feed_rate_scales_xy_and_preserves_z_and_comments() {
        let nc = "(F100 comment untouched)\nG00 X10 Y20 F3000\nG01 Z-1.0 F400\nG01 X20 Y20 F1000 ; F500 note\nG02 X40 Y20 I10 J0 F1200\n";
        let res = adjust_nc_feed_rate(nc, FeedRateMode::Multiply, 2.0, 4.0, true);
        assert_eq!(res.draw_modified_count, 2);
        assert_eq!(res.travel_modified_count, 1);
        assert!(res.gcode.contains("(F100 comment untouched)"));
        assert!(res.gcode.contains("G00 X10 Y20 F12000"));
        assert!(res.gcode.contains("G01 Z-1.0 F400"));
        assert!(res.gcode.contains("G01 X20 Y20 F2000 ; F500 note"));
        assert!(res.gcode.contains("G02 X40 Y20 I10 J0 F2400"));

        // Verify uncapped ultra-high exact feed rates work with zero artificial limit!
        let exact = adjust_nc_feed_rate(nc, FeedRateMode::SetExact, 120_000.0, 250_000.0, false);
        assert_eq!(exact.draw_modified_count, 3);
        assert_eq!(exact.travel_modified_count, 1);
        assert!(exact.gcode.contains("G00 X10 Y20 F250000"));
        assert!(exact.gcode.contains("G01 X20 Y20 F120000"));
    }

    #[test]
    fn kinematic_timer_accounts_for_short_segments_and_ms_dwell() {
        let pen = PenSettings {
            feed_rate: 2400,
            travel_rate: 3000,
            dwell_sec: 0.0,
            ..Default::default()
        };
        let bed = BedSettings::default();
        // 100mm straight line vs 100x 1mm zigzag corners (same total distance)
        let straight = vec![vec![Point2::new(0.0, 0.0), Point2::new(100.0, 0.0)]];
        let mut zigzag = Vec::new();
        for i in 0..=100 {
            zigzag.push(Point2::new(i as f64, if i % 2 == 0 { 0.0 } else { 1.0 }));
        }
        let s_straight = compute_polyline_stats(&straight, &pen, &bed);
        let s_zigzag = compute_polyline_stats(&[zigzag], &pen, &bed);
        assert!(
            s_zigzag.estimated_seconds > s_straight.estimated_seconds * 2.0,
            "short cornered segments ({:.2}s) should take >2x longer than straight ({:.2}s)",
            s_zigzag.estimated_seconds,
            s_straight.estimated_seconds
        );

        let gcode_ms = "G21\nG90\nG0 X0 Y0\nM3 S100\nG4 P250\nG1 X40 Y0 F2400\nM5\n";
        let (_, stats_ms) = parse_gcode(gcode_ms, &pen, &bed);
        assert!(
            stats_ms.estimated_seconds < 5.0,
            "G4 P250 should be treated as 0.25s, not 250s (got {:.2}s)",
            stats_ms.estimated_seconds
        );
    }
}
