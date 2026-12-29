use std::time::Instant;

use egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2,
};

use crate::sketch::{shape_to_vector_doc, SketchShape};
use crate::types::{
    format_duration, BedSettings, PlotStats, Point2, ToolpathSegment, TransformSettings,
};
use crate::ui::icons::{icon_button, Icon};
use crate::ui::theme::ThemePalette;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasTool {
    Select,
    Pencil,
    Text,
    Shape(SketchShape),
    Eraser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Pan,
    MoveDesign,
    ResizeCorner(usize),
    RotateDesign,
    FreeDraw,
    DrawShape(SketchShape),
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
    pub sim_speed: f32,
    pub sim_last_frame: Instant,
    pub hover_mm: Option<Point2>,
    drag_mode: DragMode,
    drag_start_mm: Point2,
    drag_orig_anchor: Point2,
    active_free_stroke: Vec<Point2>,
    shape_drag_end_mm: Point2,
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
            sim_speed: 5.0,
            sim_last_frame: Instant::now(),
            hover_mm: None,
            drag_mode: DragMode::None,
            drag_start_mm: Point2::new(0.0, 0.0),
            drag_orig_anchor: Point2::new(0.0, 0.0),
            active_free_stroke: Vec::new(),
            shape_drag_end_mm: Point2::new(0.0, 0.0),
        }
    }
}

pub struct LayerCanvasInfo {
    pub name: String,
    pub bounds_min: Point2,
    pub bounds_max: Point2,
    pub anchor: Point2,
    pub selected: bool,
    pub visible: bool,
}

pub struct CanvasInteractionResult {
    pub selected_layer_index: Option<usize>,
    pub erase_layer_index: Option<usize>,
    pub place_text_at_mm: Option<Point2>,
    pub finished_shape: Option<(SketchShape, Point2, f64, f64)>,
    pub transform_changed: bool,
    pub interaction_finished: bool,
    pub is_interacting: bool,
    pub finished_free_stroke: Option<Vec<Point2>>,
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

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        bed: &BedSettings,
        transform: &mut TransformSettings,
        segments: &[ToolpathSegment],
        stats: &PlotStats,
        layers: &[LayerCanvasInfo],
        live_machine_pos: Option<[f64; 3]>,
        can_edit_transform: bool,
        active_tool: CanvasTool,
        mut context_menu_fn: impl FnMut(&mut Ui),
    ) -> CanvasInteractionResult {
        let mut result = CanvasInteractionResult {
            selected_layer_index: None,
            erase_layer_index: None,
            place_text_at_mm: None,
            finished_shape: None,
            transform_changed: false,
            interaction_finished: false,
            is_interacting: false,
            finished_free_stroke: None,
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

        // Precompute handle screen positions for the selected layer (fallback to combined stats)
        let mut corner_handles: [Pos2; 4] = [Pos2::ZERO; 4];
        let mut rot_handle = Pos2::ZERO;
        let mut has_bounds = false;
        let selected_bounds = layers
            .iter()
            .find(|l| l.selected && l.visible)
            .map(|l| (l.bounds_min, l.bounds_max))
            .or_else(|| match (stats.bounds_min, stats.bounds_max) {
                (Some(a), Some(b)) => Some((a, b)),
                _ => None,
            });
        if let Some((bmin, bmax)) = selected_bounds {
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

        let hit_test_layer = |pt_mm: Point2| -> Option<usize> {
            // Pick the smallest (innermost) visible layer containing `pt_mm` so nested shapes
            // (e.g. a smaller circle inside a bigger circle) are always independently selectable!
            let mut best: Option<(usize, f64)> = None;
            for (idx, l) in layers.iter().enumerate() {
                if !l.visible {
                    continue;
                }
                if pt_mm.x >= l.bounds_min.x - 2.0
                    && pt_mm.x <= l.bounds_max.x + 2.0
                    && pt_mm.y >= l.bounds_min.y - 2.0
                    && pt_mm.y <= l.bounds_max.y + 2.0
                {
                    let area = ((l.bounds_max.x - l.bounds_min.x).max(0.1))
                        * ((l.bounds_max.y - l.bounds_min.y).max(0.1));
                    let better = match best {
                        None => true,
                        Some((_, best_area)) => area < best_area,
                    };
                    if better {
                        best = Some((idx, area));
                    }
                }
            }
            best.map(|(idx, _)| idx)
        };

        // Press-down immediately selects a photo (or places text / erases in Sketch mode)
        let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
        let secondary_pressed = ui.input(|i| i.pointer.secondary_pressed());

        if secondary_pressed && response.hovered() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let pt_mm = screen_to_mm(pos);
                if let Some(idx) = hit_test_layer(pt_mm) {
                    result.selected_layer_index = Some(idx);
                }
            }
        }

        if primary_pressed && response.hovered() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let pt_mm = screen_to_mm(pos);
                match active_tool {
                    CanvasTool::Select => {
                        let on_handle = self.show_handles
                            && has_bounds
                            && (pos.distance(rot_handle) <= 12.0
                                || corner_handles.iter().any(|&h| pos.distance(h) <= 10.0));
                        if !on_handle {
                            if let Some(idx) = hit_test_layer(pt_mm) {
                                result.selected_layer_index = Some(idx);
                            }
                        }
                    }
                    CanvasTool::Text => {
                        result.place_text_at_mm = Some(pt_mm);
                    }
                    CanvasTool::Eraser => {
                        if let Some(idx) = hit_test_layer(pt_mm) {
                            result.erase_layer_index = Some(idx);
                        }
                    }
                    CanvasTool::Pencil | CanvasTool::Shape(_) => {}
                }
            }
        }

        // Handle drag start / move / end
        let secondary_down = ui.input(|i| i.pointer.secondary_down() || i.pointer.middle_down());
        let primary_down = ui.input(|i| i.pointer.primary_down());

        if response.drag_started() {
            if secondary_down {
                self.drag_mode = DragMode::Pan;
            } else if primary_down {
                match active_tool {
                    CanvasTool::Pencil => {
                        if let Some(pos) = response.interact_pointer_pos() {
                            self.drag_mode = DragMode::FreeDraw;
                            self.active_free_stroke.clear();
                            self.active_free_stroke.push(screen_to_mm(pos));
                        }
                    }
                    CanvasTool::Shape(shape) => {
                        if let Some(pos) = response.interact_pointer_pos() {
                            let pt_mm = screen_to_mm(pos);
                            self.drag_mode = DragMode::DrawShape(shape);
                            self.drag_start_mm = pt_mm;
                            self.shape_drag_end_mm = pt_mm;
                        }
                    }
                    CanvasTool::Select if can_edit_transform => {
                        if let Some(pos) = response.interact_pointer_pos() {
                            if self.show_handles && has_bounds && pos.distance(rot_handle) <= 12.0 {
                                self.drag_mode = DragMode::RotateDesign;
                            } else if self.show_handles
                                && has_bounds
                                && corner_handles.iter().any(|&h| pos.distance(h) <= 10.0)
                            {
                                let idx = corner_handles
                                    .iter()
                                    .enumerate()
                                    .find(|(_, &h)| pos.distance(h) <= 10.0)
                                    .map(|(i, _)| i)
                                    .unwrap_or(0);
                                self.drag_mode = DragMode::ResizeCorner(idx);
                            } else {
                                let pt_mm = screen_to_mm(pos);
                                if let Some(hit_idx) = hit_test_layer(pt_mm) {
                                    let is_already_selected =
                                        layers.get(hit_idx).is_some_and(|l| l.selected);
                                    if !is_already_selected {
                                        result.selected_layer_index = Some(hit_idx);
                                    }
                                    self.drag_mode = DragMode::MoveDesign;
                                    self.drag_start_mm = pt_mm;
                                    self.drag_orig_anchor = layers[hit_idx].anchor;
                                } else {
                                    self.drag_mode = DragMode::Pan;
                                }
                            }
                        }
                    }
                    _ => {
                        if matches!(active_tool, CanvasTool::Select) {
                            self.drag_mode = DragMode::Pan;
                        }
                    }
                }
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
                DragMode::FreeDraw => {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let cur_mm = screen_to_mm(pos);
                        let push = self
                            .active_free_stroke
                            .last()
                            .is_none_or(|prev| prev.dist(cur_mm) >= 0.6);
                        if push {
                            self.active_free_stroke.push(cur_mm);
                        }
                    }
                }
                DragMode::DrawShape(_) => {
                    if let Some(pos) = response.interact_pointer_pos() {
                        self.shape_drag_end_mm = screen_to_mm(pos);
                    }
                }
                DragMode::None => {}
            }
        }

        if response.drag_stopped() {
            match self.drag_mode {
                DragMode::FreeDraw => {
                    if self.active_free_stroke.len() >= 2 {
                        result.finished_free_stroke =
                            Some(std::mem::take(&mut self.active_free_stroke));
                    } else {
                        self.active_free_stroke.clear();
                    }
                }
                DragMode::DrawShape(shape) => {
                    let mut w = (self.shape_drag_end_mm.x - self.drag_start_mm.x).abs();
                    let mut h = (self.shape_drag_end_mm.y - self.drag_start_mm.y).abs();
                    if ui.input(|i| i.modifiers.shift) {
                        let m = w.max(h);
                        w = m;
                        h = m;
                    }
                    if w >= 2.0 || h >= 2.0 {
                        let sx = if self.shape_drag_end_mm.x >= self.drag_start_mm.x { 1.0 } else { -1.0 };
                        let sy = if self.shape_drag_end_mm.y >= self.drag_start_mm.y { 1.0 } else { -1.0 };
                        let center = Point2::new(
                            self.drag_start_mm.x + sx * w * 0.5,
                            self.drag_start_mm.y + sy * h * 0.5,
                        );
                        result.finished_shape = Some((shape, center, w.max(4.0), h.max(4.0)));
                    }
                }
                DragMode::None | DragMode::Pan => {}
                _ => {
                    result.interaction_finished = true;
                }
            }
            self.drag_mode = DragMode::None;
        }

        response.context_menu(|ui| {
            context_menu_fn(ui);
        });

        // Advance simulation playback if playing (using wall-clock dt & real plot speed)
        let now = Instant::now();
        let dt = now.duration_since(self.sim_last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.sim_last_frame = now;
        if self.sim_playing && !segments.is_empty() {
            let total_sec = (stats.estimated_seconds as f32).max(1.5);
            self.sim_progress += (dt * self.sim_speed) / total_sec;
            if self.sim_progress >= 1.0 {
                self.sim_progress = 1.0;
                self.sim_playing = false;
            }
            ui.ctx().request_repaint();
        }

        // === PAINTING ===
        let pal = ThemePalette::from_ui(ui);
        let painter = ui.painter_at(rect);

        // Background (drafting backdrop)
        painter.rect_filled(rect, 4.0, pal.backdrop);

        // Bed Surface
        let bed_tl = mm_to_screen(Point2::new(0.0, bed.height_mm));
        let bed_br = mm_to_screen(Point2::new(bed.width_mm, 0.0));
        let bed_rect = Rect::from_two_pos(bed_tl, bed_br);
        painter.rect_filled(bed_rect, 4.0, pal.bed_paper);

        // Grid & Ruler Ticks
        if self.show_grid && bed.grid_size_mm >= 1.0 {
            let step = bed.grid_size_mm;
            let minor_stroke = Stroke::new(1.0_f32, pal.grid_minor);
            let major_stroke = Stroke::new(1.0_f32, pal.grid_major);
            let label_color = pal.text_muted;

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
            Stroke::new(2.5_f32, pal.status_err)
        } else {
            Stroke::new(2.0_f32, pal.border)
        };
        painter.rect_stroke(bed_rect, 4.0, bed_border, egui::StrokeKind::Outside);

        // Origin (0,0) Axes (Red X, Green Y — classic CNC/GRBL convention)
        let o = mm_to_screen(Point2::new(0.0, 0.0));
        let ox = mm_to_screen(Point2::new(22.0, 0.0));
        let oy = mm_to_screen(Point2::new(0.0, 22.0));
        painter.line_segment([o, ox], Stroke::new(2.2_f32, Color32::from_rgb(220, 38, 38)));
        painter.line_segment([o, oy], Stroke::new(2.2_f32, Color32::from_rgb(21, 128, 61)));
        painter.circle_filled(o, 3.5, Color32::from_rgb(167, 58, 0));

        // Toolpath Rendering (distance-weighted simulation with smooth active-segment interpolation!)
        let draw_color = if !stats.in_bounds {
            pal.status_err
        } else {
            pal.draw_ink
        };
        let travel_color = pal.travel_ink;
        let draw_stroke = Stroke::new(1.6_f32, draw_color);
        let ghost_stroke = Stroke::new(
            1.1_f32,
            Color32::from_rgba_unmultiplied(draw_color.r(), draw_color.g(), draw_color.b(), 45),
        );
        let travel_stroke = Stroke::new(1.0_f32, travel_color);

        let mut sim_head: Option<(Pos2, bool)> = None;
        if !segments.is_empty() {
            if self.sim_progress >= 0.9999 {
                for seg in segments {
                    let p0 = mm_to_screen(seg.from);
                    let p1 = mm_to_screen(seg.to);
                    if seg.is_draw {
                        painter.line_segment([p0, p1], draw_stroke);
                    } else if self.show_travel_moves {
                        draw_dashed_line(&painter, p0, p1, travel_stroke, 5.0, 4.0);
                    }
                }
            } else {
                let (active_idx, frac) = sample_sim_segment(segments, self.sim_progress);
                for (idx, seg) in segments.iter().enumerate() {
                    let p0 = mm_to_screen(seg.from);
                    let p1 = mm_to_screen(seg.to);
                    if idx < active_idx {
                        if seg.is_draw {
                            painter.line_segment([p0, p1], draw_stroke);
                        } else if self.show_travel_moves {
                            draw_dashed_line(&painter, p0, p1, travel_stroke, 5.0, 4.0);
                        }
                    } else if idx == active_idx {
                        let p_mid = p0.lerp(p1, frac);
                        if seg.is_draw {
                            painter.line_segment([p0, p_mid], draw_stroke);
                            painter.line_segment([p_mid, p1], ghost_stroke);
                        } else if self.show_travel_moves {
                            draw_dashed_line(&painter, p0, p_mid, travel_stroke, 5.0, 4.0);
                        }
                        sim_head = Some((p_mid, seg.is_draw));
                    } else if seg.is_draw {
                        painter.line_segment([p0, p1], ghost_stroke);
                    }
                }
                if self.sim_progress <= 0.0001 {
                    let first = &segments[0];
                    sim_head = Some((mm_to_screen(first.from), first.is_draw));
                }
            }
        }

        // Live free-draw preview stroke
        if self.active_free_stroke.len() >= 2 {
            let stroke = Stroke::new(2.0_f32, Color32::from_rgb(80, 220, 255));
            for w in self.active_free_stroke.windows(2) {
                painter.line_segment([mm_to_screen(w[0]), mm_to_screen(w[1])], stroke);
            }
        }

        // Live exact vector shape drag preview
        if let DragMode::DrawShape(shape) = self.drag_mode {
            let mut w = (self.shape_drag_end_mm.x - self.drag_start_mm.x).abs();
            let mut h = (self.shape_drag_end_mm.y - self.drag_start_mm.y).abs();
            if ui.input(|i| i.modifiers.shift) {
                let m = w.max(h);
                w = m;
                h = m;
            }
            if w >= 1.0 || h >= 1.0 {
                let sx = if self.shape_drag_end_mm.x >= self.drag_start_mm.x { 1.0 } else { -1.0 };
                let sy = if self.shape_drag_end_mm.y >= self.drag_start_mm.y { 1.0 } else { -1.0 };
                let min_x = self.drag_start_mm.x.min(self.drag_start_mm.x + sx * w);
                let max_y = self.drag_start_mm.y.max(self.drag_start_mm.y + sy * h);
                let doc = shape_to_vector_doc(shape, w.max(2.0), h.max(2.0));
                let stroke = Stroke::new(1.8_f32, Color32::from_rgb(80, 220, 255));
                for poly in &doc.polylines {
                    for pair in poly.windows(2) {
                        let p0 = mm_to_screen(Point2::new(min_x + pair[0].x, max_y - pair[0].y));
                        let p1 = mm_to_screen(Point2::new(min_x + pair[1].x, max_y - pair[1].y));
                        painter.line_segment([p0, p1], stroke);
                    }
                }
            }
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

        // Individual border around each visible picture (they can intersect)
        for layer in layers {
            if !layer.visible {
                continue;
            }
            let l_tl = mm_to_screen(Point2::new(layer.bounds_min.x, layer.bounds_max.y));
            let l_br = mm_to_screen(Point2::new(layer.bounds_max.x, layer.bounds_min.y));
            let l_rect = Rect::from_two_pos(l_tl, l_br);
            if layer.selected {
                painter.rect_stroke(
                    l_rect,
                    0.0,
                    Stroke::new(1.6_f32, Color32::from_rgba_unmultiplied(241, 196, 15, 220)),
                    egui::StrokeKind::Outside,
                );
            } else {
                painter.rect_stroke(
                    l_rect,
                    0.0,
                    Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(110, 175, 230, 140)),
                    egui::StrokeKind::Outside,
                );
            }
            painter.text(
                Pos2::new(l_rect.left() + 3.0, l_rect.top() - 2.0),
                Align2::LEFT_BOTTOM,
                &layer.name,
                FontId::proportional(10.5),
                if layer.selected {
                    Color32::from_rgb(241, 196, 15)
                } else {
                    Color32::from_rgba_unmultiplied(145, 185, 225, 190)
                },
            );
        }

        // Interactive Transform Bounding Box, Resize Handles & Rotation Node
        if can_edit_transform && self.show_handles && has_bounds {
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
                self.sim_last_frame = Instant::now();
                self.sim_playing = !self.sim_playing;
            }
            if ui
                .add_enabled(!segments.is_empty(), egui::Button::new("Reset"))
                .clicked()
            {
                self.sim_playing = false;
                self.sim_progress = 0.0;
            }
            ui.separator();
            for &spd in &[1.0_f32, 2.0, 5.0, 10.0, 25.0] {
                if ui
                    .selectable_label((self.sim_speed - spd).abs() < 0.1, format!("{spd:.0}x"))
                    .on_hover_text(format!("Simulation speed: {spd:.0}x real plot time"))
                    .clicked()
                {
                    self.sim_speed = spd;
                }
            }
            ui.separator();
            let slider = ui.add_enabled(
                !segments.is_empty(),
                egui::Slider::new(&mut self.sim_progress, 0.0..=1.0).show_value(false),
            );
            if slider.changed() {
                self.sim_playing = false;
            }
            let sim_cur = stats.estimated_seconds * (self.sim_progress as f64);
            ui.monospace(format!(
                "{:>3.0}%  ({} / {})",
                self.sim_progress * 100.0,
                format_duration(sim_cur),
                stats.formatted_time()
            ));
        });

        result
    }
}

/// Map normalized simulation progress `0.0..=1.0` to `(active_segment_index, segment_fraction)`
/// weighted by segment length so the pen moves smoothly across long and short segments alike.
pub fn sample_sim_segment(segments: &[ToolpathSegment], progress: f32) -> (usize, f32) {
    if segments.is_empty() {
        return (0, 0.0);
    }
    let p = progress.clamp(0.0, 1.0) as f64;
    let total_w: f64 = segments
        .iter()
        .map(|s| s.from.dist(s.to).max(0.5))
        .sum();
    if total_w <= 1e-6 {
        return (0, 0.0);
    }
    let target = p * total_w;
    let mut acc = 0.0;
    for (i, s) in segments.iter().enumerate() {
        let w = s.from.dist(s.to).max(0.5);
        if acc + w >= target || i + 1 == segments.len() {
            let frac = ((target - acc) / w).clamp(0.0, 1.0) as f32;
            return (i, frac);
        }
        acc += w;
    }
    (segments.len() - 1, 1.0)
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
