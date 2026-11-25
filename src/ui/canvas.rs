use egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2,
};

use crate::types::{
    BedSettings, PlotStats, Point2, ToolpathSegment, TransformSettings,
};
use crate::ui::icons::{icon_button, Icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Pan,
    MoveDesign,
    ResizeCorner(usize),
    RotateDesign,
}

pub struct BedCanvasState {
    /// Zoom in screen pixels per millimeter
    pub pixels_per_mm: f32,
    /// Pan offset in screen pixels relative to canvas center
    pub pan_offset: Vec2,
    pub initialized_fit: bool,
    pub show_travel_moves: bool,
    pub show_grid: bool,
    pub show_handles: bool,
    pub sim_progress: f32,
    pub sim_playing: bool,
    pub hover_mm: Option<Point2>,
    drag_mode: DragMode,
    drag_start_mm: Point2,
    drag_orig_anchor: Point2,
}

impl Default for BedCanvasState {
    fn default() -> Self {
        Self {
            pixels_per_mm: 2.0,
            pan_offset: Vec2::ZERO,
            initialized_fit: false,
            show_travel_moves: true,
            show_grid: true,
            show_handles: true,
            sim_progress: 1.0,
            sim_playing: false,
            hover_mm: None,
            drag_mode: DragMode::None,
            drag_start_mm: Point2::new(0.0, 0.0),
            drag_orig_anchor: Point2::new(0.0, 0.0),
        }
    }
}

pub struct CanvasInteractionResult {
    pub transform_changed: bool,
    pub interaction_finished: bool,
    pub is_interacting: bool,
}

impl BedCanvasState {
    pub fn fit_bed(&mut self, rect: Rect, bed: &BedSettings) {
        let margin = 48.0;
        let avail_w = (rect.width() - margin * 2.0).max(50.0);
        let avail_h = (rect.height() - margin * 2.0).max(50.0);
        let scale_x = avail_w / (bed.width_mm as f32).max(1.0);
        let scale_y = avail_h / (bed.height_mm as f32).max(1.0);
        self.pixels_per_mm = scale_x.min(scale_y).clamp(0.15, 25.0);
        self.pan_offset = Vec2::ZERO;
        self.initialized_fit = true;
    }

    pub fn draw(
        &mut self,
        ui: &mut Ui,
        bed: &BedSettings,
        transform: &mut TransformSettings,
        segments: &[ToolpathSegment],
        stats: &PlotStats,
        live_machine_pos: Option<[f64; 3]>,
        can_edit_transform: bool,
    ) -> CanvasInteractionResult {
        let mut result = CanvasInteractionResult {
            transform_changed: false,
            interaction_finished: false,
            is_interacting: false,
        };

        // Top canvas mini-toolbar (LaserGRBL-style overlay controls)
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.show_travel_moves, "Travel (G0)");
            ui.checkbox(&mut self.show_grid, "Grid");
            if can_edit_transform {
                ui.checkbox(&mut self.show_handles, "Handles");
            }
            ui.separator();
            if ui.button("Fit Bed").clicked() {
                self.initialized_fit = false;
            }
            if ui.button("+").on_hover_text("Zoom In").clicked() {
                self.pixels_per_mm = (self.pixels_per_mm * 1.2).min(40.0);
            }
            if ui.button("-").on_hover_text("Zoom Out").clicked() {
                self.pixels_per_mm = (self.pixels_per_mm / 1.2).max(0.15);
            }
            ui.separator();
            ui.label(format!("Zoom: {:.0}%", self.pixels_per_mm * 50.0));
            if let Some(pos) = self.hover_mm {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.monospace(format!("Cursor: X {:.1} mm  Y {:.1} mm", pos.x, pos.y));
                });
            }
        });

        // Reserve space for simulation bar at the bottom
        let avail = ui.available_size();
        let canvas_h = (avail.y - 34.0).max(180.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(avail.x, canvas_h), Sense::click_and_drag());

        if !self.initialized_fit {
            self.fit_bed(rect, bed);
        }

        // Coordinate conversion: bed center maps to rect.center() + pan_offset
        let bed_cx = bed.width_mm as f32 * 0.5;
        let bed_cy = bed.height_mm as f32 * 0.5;
        let origin_screen = rect.center() + self.pan_offset;
        let ppm = self.pixels_per_mm;

        let mm_to_screen = |pt: Point2| -> Pos2 {
            Pos2::new(
                origin_screen.x + (pt.x as f32 - bed_cx) * ppm,
                origin_screen.y - (pt.y as f32 - bed_cy) * ppm,
            )
        };

        let screen_to_mm = |pos: Pos2| -> Point2 {
            Point2::new(
                ((pos.x - origin_screen.x) / ppm + bed_cx) as f64,
                ((origin_screen.y - pos.y) / ppm + bed_cy) as f64,
            )
        };

        // Mouse wheel zoom toward cursor
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.1 {
                if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                    let before = screen_to_mm(pointer);
                    let factor = if scroll > 0.0 { 1.12 } else { 1.0 / 1.12 };
                    self.pixels_per_mm = (self.pixels_per_mm * factor).clamp(0.15, 40.0);
                    let new_ppm = self.pixels_per_mm;
                    let after_screen = Pos2::new(
                        rect.center().x + self.pan_offset.x + (before.x as f32 - bed_cx) * new_ppm,
                        rect.center().y + self.pan_offset.y - (before.y as f32 - bed_cy) * new_ppm,
                    );
                    self.pan_offset += pointer - after_screen;
                }
            }
        }

        // Track hovered bed coordinate
        if let Some(hover) = response.hover_pos() {
            if rect.contains(hover) {
                self.hover_mm = Some(screen_to_mm(hover));
            }
        }

        // Precompute handle screen positions if we have bounds
        let mut corner_handles: [Pos2; 4] = [Pos2::ZERO; 4];
        let mut rot_handle = Pos2::ZERO;
        let mut has_bounds = false;
        if let (Some(bmin), Some(bmax)) = (stats.bounds_min, stats.bounds_max) {
            has_bounds = true;
            corner_handles = [
                mm_to_screen(Point2::new(bmin.x, bmax.y)), // TL
                mm_to_screen(Point2::new(bmax.x, bmax.y)), // TR
                mm_to_screen(Point2::new(bmax.x, bmin.y)), // BR
                mm_to_screen(Point2::new(bmin.x, bmin.y)), // BL
            ];
            let top_mid = mm_to_screen(Point2::new((bmin.x + bmax.x) * 0.5, bmax.y));
            rot_handle = Pos2::new(top_mid.x, top_mid.y - 24.0);
        }

        // Handle drag start / move / end
        let secondary_down = ui.input(|i| i.pointer.secondary_down() || i.pointer.middle_down());
        let primary_down = ui.input(|i| i.pointer.primary_down());

        if response.drag_started() {
            if secondary_down {
                self.drag_mode = DragMode::Pan;
            } else if primary_down && can_edit_transform && self.show_handles && has_bounds {
                if let Some(pos) = response.interact_pointer_pos() {
                    if pos.distance(rot_handle) <= 12.0 {
                        self.drag_mode = DragMode::RotateDesign;
                    } else if let Some((idx, _)) = corner_handles
                        .iter()
                        .enumerate()
                        .find(|(_, &h)| pos.distance(h) <= 10.0)
                    {
                        self.drag_mode = DragMode::ResizeCorner(idx);
                    } else {
                        self.drag_mode = DragMode::MoveDesign;
                        self.drag_start_mm = screen_to_mm(pos);
                        self.drag_orig_anchor = Point2::new(transform.anchor_x, transform.anchor_y);
                    }
                }
            } else if primary_down {
                self.drag_mode = DragMode::Pan;
            }
        }

        if response.dragged() {
            match self.drag_mode {
                DragMode::Pan => {
                    self.pan_offset += response.drag_delta();
                }
                DragMode::MoveDesign => {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let cur_mm = screen_to_mm(pos);
                        let dx = cur_mm.x - self.drag_start_mm.x;
                        let dy = cur_mm.y - self.drag_start_mm.y;
                        let mut nx = self.drag_orig_anchor.x + dx;
                        let mut ny = self.drag_orig_anchor.y + dy;
                        if bed.snap_to_grid && bed.grid_size_mm > 0.0 {
                            nx = (nx / bed.grid_size_mm).round() * bed.grid_size_mm;
                            ny = (ny / bed.grid_size_mm).round() * bed.grid_size_mm;
                        }
                        transform.anchor_x = (nx * 10.0).round() / 10.0;
                        transform.anchor_y = (ny * 10.0).round() / 10.0;
                        result.transform_changed = true;
                        result.is_interacting = true;
                    }
                }
                DragMode::ResizeCorner(_) => {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let cur_mm = screen_to_mm(pos);
                        let new_w = ((cur_mm.x - transform.anchor_x).abs() * 2.0).clamp(5.0, 2000.0);
                        let new_h = ((cur_mm.y - transform.anchor_y).abs() * 2.0).clamp(5.0, 2000.0);
                        transform.paper_preset = crate::types::PaperPreset::CustomFree;
                        transform.custom_width_mm = (new_w * 10.0).round() / 10.0;
                        transform.custom_height_mm = (new_h * 10.0).round() / 10.0;
                        result.transform_changed = true;
                        result.is_interacting = true;
                    }
                }
                DragMode::RotateDesign => {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let cur_mm = screen_to_mm(pos);
                        let angle = (cur_mm.y - transform.anchor_y)
                            .atan2(cur_mm.x - transform.anchor_x)
                            .to_degrees()
                            - 90.0;
                        let norm = angle.rem_euclid(360.0);
                        transform.rotation_deg = (norm * 2.0).round() / 2.0;
                        result.transform_changed = true;
                        result.is_interacting = true;
                    }
                }
                DragMode::None => {}
            }
        }

        if response.drag_stopped() {
            if !matches!(self.drag_mode, DragMode::None | DragMode::Pan) {
                result.interaction_finished = true;
            }
            self.drag_mode = DragMode::None;
        }

        // Advance simulation playback if playing
        if self.sim_playing && !segments.is_empty() {
            let dt = ui.input(|i| i.stable_dt);
            self.sim_progress += dt * 0.14;
            if self.sim_progress >= 1.0 {
                self.sim_progress = 1.0;
                self.sim_playing = false;
            }
            ui.ctx().request_repaint();
        }

        // === PAINTING ===
        let painter = ui.painter_at(rect);

        // Background (LaserGRBL dark engineering backdrop)
        painter.rect_filled(rect, 4.0, Color32::from_rgb(18, 22, 27));

        // Bed Surface
        let bed_tl = mm_to_screen(Point2::new(0.0, bed.height_mm));
        let bed_br = mm_to_screen(Point2::new(bed.width_mm, 0.0));
        let bed_rect = Rect::from_two_pos(bed_tl, bed_br);
        painter.rect_filled(bed_rect, 2.0, Color32::from_rgb(28, 35, 44));

        // Grid & Ruler Ticks
        if self.show_grid && bed.grid_size_mm >= 1.0 {
            let step = bed.grid_size_mm;
            let minor_stroke = Stroke::new(1.0_f32, Color32::from_rgb(42, 54, 68));
            let major_stroke = Stroke::new(1.0_f32, Color32::from_rgb(58, 76, 96));
            let label_color = Color32::from_rgb(130, 148, 168);

            let mut x = 0.0;
            let mut idx = 0;
            while x <= bed.width_mm + 0.01 {
                let p0 = mm_to_screen(Point2::new(x, 0.0));
                let p1 = mm_to_screen(Point2::new(x, bed.height_mm));
                let is_major = idx % 5 == 0;
                painter.line_segment([p0, p1], if is_major { major_stroke } else { minor_stroke });
                if is_major && (step * 5.0) as f32 * ppm >= 28.0 {
                    painter.text(
                        Pos2::new(p0.x, bed_rect.bottom() + 4.0),
                        Align2::CENTER_TOP,
                        format!("{:.0}", x),
                        FontId::monospace(10.0),
                        label_color,
                    );
                }
                x += step;
                idx += 1;
            }

            let mut y = 0.0;
            idx = 0;
            while y <= bed.height_mm + 0.01 {
                let p0 = mm_to_screen(Point2::new(0.0, y));
                let p1 = mm_to_screen(Point2::new(bed.width_mm, y));
                let is_major = idx % 5 == 0;
                painter.line_segment([p0, p1], if is_major { major_stroke } else { minor_stroke });
                if is_major && (step * 5.0) as f32 * ppm >= 24.0 {
                    painter.text(
                        Pos2::new(bed_rect.left() - 5.0, p0.y),
                        Align2::RIGHT_CENTER,
                        format!("{:.0}", y),
                        FontId::monospace(10.0),
                        label_color,
                    );
                }
                y += step;
                idx += 1;
            }
        }

        // Paper Preset overlay outline (if A6/A5/A4/A3 selected)
        if let Some((pw, ph)) = transform.paper_preset.dimensions_mm() {
            let half_w = pw * 0.5;
            let half_h = ph * 0.5;
            let p_tl = mm_to_screen(Point2::new(
                transform.anchor_x - half_w,
                transform.anchor_y + half_h,
            ));
            let p_br = mm_to_screen(Point2::new(
                transform.anchor_x + half_w,
                transform.anchor_y - half_h,
            ));
            let p_rect = Rect::from_two_pos(p_tl, p_br);
            painter.rect_stroke(
                p_rect,
                0.0,
                Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(230, 235, 245, 110)),
                egui::StrokeKind::Outside,
            );
            painter.text(
                Pos2::new(p_rect.left() + 6.0, p_rect.top() + 4.0),
                Align2::LEFT_TOP,
                transform.paper_preset.label(),
                FontId::proportional(11.0),
                Color32::from_rgba_unmultiplied(230, 235, 245, 150),
            );
        }

        // Bed Border (red when out of bounds, crisp steel-blue otherwise)
        let bed_border = if !stats.in_bounds && !segments.is_empty() {
            Stroke::new(2.5_f32, Color32::from_rgb(231, 76, 60))
        } else {
            Stroke::new(2.0_f32, Color32::from_rgb(80, 115, 150))
        };
        painter.rect_stroke(bed_rect, 2.0, bed_border, egui::StrokeKind::Outside);

        // Origin (0,0) Axes (Red X, Green Y — classic CNC/GRBL convention)
        let o = mm_to_screen(Point2::new(0.0, 0.0));
        let ox = mm_to_screen(Point2::new(22.0, 0.0));
        let oy = mm_to_screen(Point2::new(0.0, 22.0));
        painter.line_segment([o, ox], Stroke::new(2.2_f32, Color32::from_rgb(231, 76, 60)));
        painter.line_segment([o, oy], Stroke::new(2.2_f32, Color32::from_rgb(46, 204, 113)));
        painter.circle_filled(o, 3.5, Color32::from_rgb(241, 196, 15));

        // Toolpath Rendering (supports simulation scrubber!)
        let visible_count = if segments.is_empty() {
            0
        } else {
            ((segments.len() as f32 * self.sim_progress).ceil() as usize).clamp(1, segments.len())
        };

        let draw_color = if !stats.in_bounds {
            Color32::from_rgb(235, 95, 85)
        } else {
            Color32::from_rgb(56, 217, 169) // Vivid plotter ink cyan-green
        };
        let travel_color = Color32::from_rgba_unmultiplied(245, 159, 60, 95);
        let draw_stroke = Stroke::new(1.6_f32, draw_color);
        let travel_stroke = Stroke::new(1.0_f32, travel_color);

        let mut sim_head: Option<(Pos2, bool)> = None;

        for seg in segments.iter().take(visible_count) {
            let p0 = mm_to_screen(seg.from);
            let p1 = mm_to_screen(seg.to);
            if seg.is_draw {
                painter.line_segment([p0, p1], draw_stroke);
            } else if self.show_travel_moves {
                draw_dashed_line(&painter, p0, p1, travel_stroke, 5.0, 4.0);
            }
            sim_head = Some((p1, seg.is_draw));
        }

        // Simulated pen head cursor when scrubbing
        if self.sim_progress < 0.999 {
            if let Some((head_pos, pen_down)) = sim_head {
                let col = if pen_down {
                    Color32::from_rgb(46, 204, 113)
                } else {
                    Color32::from_rgb(243, 156, 18)
                };
                painter.circle_filled(head_pos, 5.5, col);
                painter.circle_stroke(head_pos, 9.0, Stroke::new(1.5_f32, col));
            }
        }

        // Live GRBL Machine Position Crosshair (LaserGRBL signature red/yellow laser/pen head!)
        if let Some(mpos) = live_machine_pos {
            let mp = mm_to_screen(Point2::new(mpos[0], mpos[1]));
            let c = Color32::from_rgb(255, 80, 120);
            painter.circle_stroke(mp, 8.0, Stroke::new(2.0_f32, c));
            painter.line_segment(
                [Pos2::new(mp.x - 12.0, mp.y), Pos2::new(mp.x + 12.0, mp.y)],
                Stroke::new(1.5_f32, c),
            );
            painter.line_segment(
                [Pos2::new(mp.x, mp.y - 12.0), Pos2::new(mp.x, mp.y + 12.0)],
                Stroke::new(1.5_f32, c),
            );
        }

        // Interactive Transform Bounding Box, Resize Handles & Rotation Node
        if can_edit_transform && self.show_handles && has_bounds {
            let bbox_rect = Rect::from_two_pos(corner_handles[0], corner_handles[2]);
            painter.rect_stroke(
                bbox_rect,
                0.0,
                Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(241, 196, 15, 190)),
                egui::StrokeKind::Outside,
            );

            for &h in &corner_handles {
                let hr = Rect::from_center_size(h, Vec2::splat(9.0));
                painter.rect_filled(hr, 1.5, Color32::from_rgb(230, 126, 34));
                painter.rect_stroke(hr, 1.5, Stroke::new(1.0_f32, Color32::WHITE), egui::StrokeKind::Outside);
            }

            let top_mid = Pos2::new((corner_handles[0].x + corner_handles[1].x) * 0.5, corner_handles[0].y);
            painter.line_segment(
                [top_mid, rot_handle],
                Stroke::new(1.5_f32, Color32::from_rgb(241, 196, 15)),
            );
            painter.circle_filled(rot_handle, 6.0, Color32::from_rgb(52, 152, 219));
            painter.circle_stroke(rot_handle, 6.0, Stroke::new(1.2_f32, Color32::WHITE));

            // Center anchor reticle
            let ac = mm_to_screen(Point2::new(transform.anchor_x, transform.anchor_y));
            let anchor_stroke = Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(241, 196, 15, 200));
            painter.line_segment([Pos2::new(ac.x - 8.0, ac.y), Pos2::new(ac.x + 8.0, ac.y)], anchor_stroke);
            painter.line_segment([Pos2::new(ac.x, ac.y - 8.0), Pos2::new(ac.x, ac.y + 8.0)], anchor_stroke);
            painter.circle_stroke(ac, 4.5, anchor_stroke);
        }

        // Empty-state hint
        if segments.is_empty() {
            painter.text(
                bed_rect.center(),
                Align2::CENTER_CENTER,
                "Open a PNG / JPEG image to vectorize,\nor load an SVG / G-Code file",
                FontId::proportional(16.0),
                Color32::from_rgba_unmultiplied(160, 180, 200, 140),
            );
        }

        // Bottom Simulation Scrubber Bar
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (play_icon, play_label) = if self.sim_playing {
                (Icon::Pause, "Pause")
            } else {
                (Icon::Play, "Simulate")
            };
            if ui
                .add_enabled_ui(!segments.is_empty(), |ui| icon_button(ui, play_icon, play_label))
                .inner
                .clicked()
            {
                if self.sim_progress >= 0.999 {
                    self.sim_progress = 0.0;
                }
                self.sim_playing = !self.sim_playing;
            }
            ui.add_enabled(
                !segments.is_empty(),
                egui::Slider::new(&mut self.sim_progress, 0.0..=1.0)
                    .show_value(false)
                    .text("Preview Progress"),
            );
            ui.monospace(format!("{:.0}%", self.sim_progress * 100.0));
        });

        result
    }
}

fn draw_dashed_line(
    painter: &Painter,
    start: Pos2,
    end: Pos2,
    stroke: Stroke,
    dash_len: f32,
    gap_len: f32,
) {
    let diff = end - start;
    let total_len = diff.length();
    if total_len < 1.0 {
        return;
    }
    if total_len <= dash_len * 1.5 {
        painter.line_segment([start, end], stroke);
        return;
    }
    let dir = diff / total_len;
    let mut dist = 0.0;
    let step = dash_len + gap_len;
    let mut shapes = Vec::new();
    while dist < total_len {
        let seg_end = (dist + dash_len).min(total_len);
        shapes.push(Shape::line_segment(
            [start + dir * dist, start + dir * seg_end],
            stroke,
        ));
        dist += step;
    }
    painter.extend(shapes);
}
