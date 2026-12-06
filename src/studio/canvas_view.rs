use egui::{
    Align2, Color32, Context, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit,
    Ui, Vec2,
};

use crate::studio::artboard::StudioArtboard;
use crate::studio::brushes::paint_brush_stroke;
use crate::studio::objects::{StudioObject, StudioObjectKind};
use crate::studio::selection::FloatingSelection;
use crate::studio::shapes::ActiveShapeSession;
use crate::studio::text_tool::TextBoxSession;
use crate::studio::types::{BrushKind, PaintShape, PaintTool, SelectMode, ShapeStyle};
use crate::types::{BedSettings, PlotStats};
use crate::vectorizer::{
    PlotColorMode, RenderQuality, ShadeStyle, VectorizeMode, VectorizeSettings,
};

fn hit_test_innermost_object(objects: &[StudioObject], px: f32, py: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, obj) in objects.iter().enumerate() {
        if obj.contains_artboard_pt(px, py) {
            let area = (obj.width.max(1.0)) * (obj.height.max(1.0));
            if best.is_none_or(|(_, ba)| area < ba) {
                best = Some((i, area));
            }
        }
    }
    best.map(|(i, _)| i)
}

fn push_shape_as_vector_object(
    objects: &mut Vec<StudioObject>,
    selected_object: &mut Option<usize>,
    session: &ActiveShapeSession,
    fill_style: ShapeStyle,
    border_thickness: u32,
) -> bool {
    let next_id = objects.iter().map(|o| o.id).max().unwrap_or(0) + 1;
    if let Some(obj) = StudioObject::from_shape_session(next_id, session, fill_style, border_thickness) {
        objects.push(obj);
        *selected_object = Some(objects.len() - 1);
        true
    } else {
        false
    }
}

fn push_text_as_vector_object(
    objects: &mut Vec<StudioObject>,
    selected_object: &mut Option<usize>,
    session: &TextBoxSession,
) -> bool {
    let next_id = objects.iter().map(|o| o.id).max().unwrap_or(0) + 1;
    if let Some(obj) = StudioObject::from_text_session(next_id, session) {
        objects.push(obj);
        *selected_object = Some(objects.len() - 1);
        true
    } else {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeHandle {
    Right,
    Bottom,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverlayDrag {
    None,
    MoveSelection,
    ResizeSelectionBR,
    MoveShape,
    ResizeShapeBR,
    DragNewShape,
    DragNewRectSelect,
    DragFreeFormLasso,
    MoveObject(usize),
    ResizeObjectBR(usize),
    RotateObject(usize),
}

pub struct StudioViewport {
    pub zoom: f32,
    pub pan: Vec2,
    pub initialized_fit: bool,
    pub cursor_px: Option<(i32, i32)>,
    drawing_active: bool,
    draw_button_secondary: bool,
    last_draw_px: Option<(f32, f32)>,
    stroke_dist: f32,
    spray_counter: u32,
    panning: bool,
    resizing: Option<ResizeHandle>,
    overlay_drag: OverlayDrag,
    drag_anchor_px: (f32, f32),
    sel_start_px: (f32, f32),
    sel_cur_px: (f32, f32),
    lasso_pts: Vec<(f32, f32)>,
}

impl Default for StudioViewport {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            initialized_fit: false,
            cursor_px: None,
            drawing_active: false,
            draw_button_secondary: false,
            last_draw_px: None,
            stroke_dist: 0.0,
            spray_counter: 1,
            panning: false,
            resizing: None,
            overlay_drag: OverlayDrag::None,
            drag_anchor_px: (0.0, 0.0),
            sel_start_px: (0.0, 0.0),
            sel_cur_px: (0.0, 0.0),
            lasso_pts: Vec::new(),
        }
    }
}

#[derive(Default)]
pub struct ViewportEvents {
    pub artboard_changed: bool,
    pub object_changed: bool,
    pub return_to_previous_tool: bool,
}

impl StudioViewport {
    pub fn fit_to_rect(&mut self, rect: Rect, artboard: &StudioArtboard) {
        let pad = 16.0;
        let avail_w = (rect.width() - pad * 2.0).max(60.0);
        let avail_h = (rect.height() - pad * 2.0).max(60.0);
        let sx = avail_w / (artboard.width_px as f32).max(1.0);
        let sy = avail_h / (artboard.height_px as f32).max(1.0);
        self.zoom = sx.min(sy).min(1.0).clamp(0.125, 8.0);
        self.pan = Vec2::ZERO;
        self.initialized_fit = true;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_canvas(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        artboard: &mut StudioArtboard,
        objects: &mut Vec<StudioObject>,
        selected_object: &mut Option<usize>,
        tool: PaintTool,
        select_mode: SelectMode,
        transparent_selection: bool,
        brush_kind: BrushKind,
        shape_kind: PaintShape,
        outline_style: ShapeStyle,
        fill_style: ShapeStyle,
        stroke_size: u32,
        color1: &mut Color32,
        color2: &mut Color32,
        show_rulers: bool,
        show_gridlines: bool,
        grid_spacing_px: u32,
        show_original_ghost: bool,
        plotter_tex_id: egui::TextureId,
        pending_chunks: &[(f32, f32, f32, f32)],
        active_selection: &mut Option<FloatingSelection>,
        active_shape: &mut Option<ActiveShapeSession>,
        active_text: &mut Option<TextBoxSession>,
    ) -> ViewportEvents {
        let mut events = ViewportEvents::default();
        let ruler_sz = if show_rulers { 22.0 } else { 0.0 };

        let full_avail = ui.available_size();
        let (full_rect, _) = ui.allocate_exact_size(
            Vec2::new(full_avail.x.max(120.0), full_avail.y.max(120.0)),
            Sense::hover(),
        );

        let canvas_rect = Rect::from_min_max(
            Pos2::new(full_rect.left() + ruler_sz, full_rect.top() + ruler_sz),
            full_rect.max,
        );

        if !self.initialized_fit {
            self.fit_to_rect(canvas_rect, artboard);
        }

        let response = ui.interact(
            canvas_rect,
            ui.id().with("studio_paint_canvas"),
            Sense::click_and_drag(),
        );

        let art_w = artboard.width_px as f32;
        let art_h = artboard.height_px as f32;

        // Top-left anchored artboard just like Windows 10 MS Paint!
        let base_origin = canvas_rect.min + Vec2::new(6.0, 6.0);
        let initial_art_rect = Rect::from_min_size(
            base_origin + self.pan,
            Vec2::new(art_w * self.zoom, art_h * self.zoom),
        );

        let screen_to_px = |pos: Pos2, z: f32, r: Rect| -> (f32, f32) {
            ((pos.x - r.left()) / z, (pos.y - r.top()) / z)
        };
        let px_to_screen = |px: f32, py: f32, z: f32, r: Rect| -> Pos2 {
            Pos2::new(r.left() + px * z, r.top() + py * z)
        };

        // Ctrl+Scroll zooms smoothly toward cursor
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            let ctrl = ui.input(|i| i.modifiers.ctrl);
            if scroll.abs() > 0.1 && ctrl {
                if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                    let (px, py) = screen_to_px(pointer, self.zoom, initial_art_rect);
                    let factor = if scroll > 0.0 { 1.15 } else { 1.0 / 1.15 };
                    self.zoom = (self.zoom * factor).clamp(0.125, 8.0);
                    let new_left = pointer.x - px * self.zoom;
                    let new_top = pointer.y - py * self.zoom;
                    self.pan = Pos2::new(new_left, new_top) - base_origin;
                }
            }
        }

        let art_rect = Rect::from_min_size(
            base_origin + self.pan,
            Vec2::new(art_w * self.zoom, art_h * self.zoom),
        );

        self.cursor_px = response.hover_pos().and_then(|pos| {
            if art_rect.contains(pos) {
                let (px, py) = screen_to_px(pos, self.zoom, art_rect);
                Some((px.floor() as i32, py.floor() as i32))
            } else {
                None
            }
        });

        let h_right = Pos2::new(art_rect.right() + 3.0, art_rect.center().y);
        let h_bottom = Pos2::new(art_rect.center().x, art_rect.bottom() + 3.0);
        let h_corner = Pos2::new(art_rect.right() + 3.0, art_rect.bottom() + 3.0);

        let middle_down = ui.input(|i| i.pointer.middle_down());
        let space_down = ui.input(|i| i.key_down(egui::Key::Space));
        let shift_down = ui.input(|i| i.modifiers.shift);
        let primary_down = ui.input(|i| i.pointer.primary_down());
        let secondary_down = ui.input(|i| i.pointer.secondary_down());

        // Single-click tools (Fill Bucket, Eyedropper, Magnifier, Text, Polygon vertex, Curve bends)
        if response.clicked() || response.secondary_clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let (px, py) = screen_to_px(pos, self.zoom, art_rect);
                let is_right = response.secondary_clicked();

                // Click outside active floating selection stamps it down cleanly
                if let Some(sel) = active_selection.as_ref() {
                    let sr = Rect::from_min_size(
                        px_to_screen(sel.x, sel.y, self.zoom, art_rect),
                        Vec2::new(sel.width * self.zoom, sel.height * self.zoom),
                    );
                    if !sr.expand(10.0).contains(pos) {
                        if let Some(s) = active_selection.take() {
                            s.commit_to_artboard(artboard, transparent_selection, *color2);
                            events.artboard_changed = true;
                        }
                    }
                }

                // Click outside active shape commits it (except Polygon/Curve while still building!)
                let shape_still_building = active_shape.as_ref().map_or(false, |s| {
                    (s.kind == PaintShape::Polygon && !s.poly_closed)
                        || (s.kind == PaintShape::Curve && s.curve_stage < 3)
                });
                if !shape_still_building {
                    if let Some(sh) = active_shape.as_ref() {
                        let (b0, b1, b2, b3) = sh.bounds();
                        let sr = Rect::from_min_max(
                            px_to_screen(b0, b1, self.zoom, art_rect),
                            px_to_screen(b2, b3, self.zoom, art_rect),
                        );
                        if !sr.expand(14.0).contains(pos) {
                            if let Some(s) = active_shape.take() {
                                if push_shape_as_vector_object(objects, selected_object, &s, fill_style, stroke_size) {
                                    events.object_changed = true;
                                }
                            }
                        }
                    }
                }

                // Right-click OR Select-tool click picks the innermost (smallest-area) object so nested circles work!
                if !is_right && tool == PaintTool::Select {
                    *selected_object = hit_test_innermost_object(objects, px, py);
                } else if is_right {
                    if let Some(hit) = hit_test_innermost_object(objects, px, py) {
                        *selected_object = Some(hit);
                    }
                }

                match tool {
                    PaintTool::FillBucket => {
                        let col = if is_right { *color2 } else { *color1 };
                        if artboard.flood_fill(px.floor() as i32, py.floor() as i32, col, 14) {
                            events.artboard_changed = true;
                        }
                    }
                    PaintTool::ColorPicker => {
                        if let Some(picked) =
                            artboard.get_pixel(px.floor() as i32, py.floor() as i32)
                        {
                            if is_right {
                                *color2 = picked;
                            } else {
                                *color1 = picked;
                            }
                            events.return_to_previous_tool = true;
                        }
                    }
                    PaintTool::Magnifier => {
                        let old_z = self.zoom;
                        self.zoom = if is_right {
                            (self.zoom / 1.5).clamp(0.125, 8.0)
                        } else {
                            (self.zoom * 1.5).clamp(0.125, 8.0)
                        };
                        if (self.zoom - old_z).abs() > 1e-4 {
                            let new_left = pos.x - px * self.zoom;
                            let new_top = pos.y - py * self.zoom;
                            self.pan = Pos2::new(new_left, new_top) - base_origin;
                        }
                    }
                    PaintTool::Text => {
                        if !is_right && art_rect.contains(pos) {
                            if let Some(prev) = active_text.take() {
                                if push_text_as_vector_object(objects, selected_object, &prev) {
                                    events.object_changed = true;
                                }
                            }
                            *active_text = Some(TextBoxSession::new(px, py));
                        }
                    }
                    PaintTool::Shape if shape_kind == PaintShape::Polygon && !is_right => {
                        if let Some(sh) = active_shape.as_mut().filter(|s| s.kind == PaintShape::Polygon && !s.poly_closed) {
                            let first = sh.poly_pts[0];
                            if sh.poly_pts.len() >= 3
                                && (px - first.0).hypot(py - first.1) <= (12.0 / self.zoom).max(6.0)
                            {
                                sh.poly_closed = true;
                            } else {
                                sh.poly_pts.push((px, py));
                            }
                        } else {
                            let mut s = ActiveShapeSession::new(PaintShape::Polygon, px, py, px, py);
                            s.poly_pts = vec![(px, py)];
                            *active_shape = Some(s);
                        }
                    }
                    PaintTool::Shape if shape_kind == PaintShape::Curve && !is_right => {
                        if let Some(sh) = active_shape.as_mut().filter(|s| s.kind == PaintShape::Curve) {
                            if sh.curve_stage == 1 {
                                sh.curve_c1 = (px, py);
                                sh.curve_stage = 2;
                            } else if sh.curve_stage == 2 {
                                sh.curve_c2 = (px, py);
                                sh.curve_stage = 3;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Double-click closes open Polygon
        if response.double_clicked() {
            if let Some(sh) = active_shape.as_mut().filter(|s| s.kind == PaintShape::Polygon && !s.poly_closed) {
                if sh.poly_pts.len() >= 3 {
                    sh.poly_closed = true;
                }
            }
        }

        // Drag start
        if response.drag_started() {
            if middle_down || (space_down && primary_down) {
                self.panning = true;
            } else if let Some(pos) = response.interact_pointer_pos() {
                let (px, py) = screen_to_px(pos, self.zoom, art_rect);

                if primary_down && pos.distance(h_corner) <= 9.0 {
                    self.resizing = Some(ResizeHandle::BottomRight);
                } else if primary_down && pos.distance(h_right) <= 9.0 {
                    self.resizing = Some(ResizeHandle::Right);
                } else if primary_down && pos.distance(h_bottom) <= 9.0 {
                    self.resizing = Some(ResizeHandle::Bottom);
                } else if primary_down && active_selection.is_some() {
                    let sel = active_selection.as_ref().unwrap();
                    let sr = Rect::from_min_size(
                        px_to_screen(sel.x, sel.y, self.zoom, art_rect),
                        Vec2::new(sel.width * self.zoom, sel.height * self.zoom),
                    );
                    if pos.distance(sr.right_bottom()) <= 11.0 {
                        self.overlay_drag = OverlayDrag::ResizeSelectionBR;
                    } else if sr.contains(pos) {
                        self.overlay_drag = OverlayDrag::MoveSelection;
                        self.drag_anchor_px = (px - sel.x, py - sel.y);
                    } else {
                        // Stamp current selection & start new selection if in Select tool
                        if let Some(s) = active_selection.take() {
                            s.commit_to_artboard(artboard, transparent_selection, *color2);
                            events.artboard_changed = true;
                        }
                        if tool == PaintTool::Select {
                            match select_mode {
                                SelectMode::Rectangular => {
                                    self.overlay_drag = OverlayDrag::DragNewRectSelect;
                                    self.sel_start_px = (px, py);
                                    self.sel_cur_px = (px, py);
                                }
                                SelectMode::FreeForm => {
                                    self.overlay_drag = OverlayDrag::DragFreeFormLasso;
                                    self.lasso_pts.clear();
                                    self.lasso_pts.push((px, py));
                                }
                            }
                        }
                    }
                } else if primary_down && active_shape.is_some() && tool == PaintTool::Shape {
                    let sh = active_shape.as_mut().unwrap();
                    if sh.kind == PaintShape::Curve && sh.curve_stage == 1 {
                        sh.curve_c1 = (px, py);
                    } else if sh.kind == PaintShape::Curve && sh.curve_stage == 2 {
                        sh.curve_c2 = (px, py);
                    } else {
                        let (b0, b1, b2, b3) = sh.bounds();
                        let sr = Rect::from_min_max(
                            px_to_screen(b0, b1, self.zoom, art_rect),
                            px_to_screen(b2, b3, self.zoom, art_rect),
                        );
                        if pos.distance(sr.right_bottom()) <= 11.0 {
                            self.overlay_drag = OverlayDrag::ResizeShapeBR;
                        } else if sr.contains(pos) {
                            self.overlay_drag = OverlayDrag::MoveShape;
                            self.drag_anchor_px = (px, py);
                        } else {
                            // Commit previous shape as pure vector object and start dragging a new one
                            if let Some(old) = active_shape.take() {
                                if push_shape_as_vector_object(objects, selected_object, &old, fill_style, stroke_size) {
                                    events.object_changed = true;
                                }
                            }
                            if shape_kind != PaintShape::Polygon {
                                *active_shape = Some(ActiveShapeSession::new(shape_kind, px, py, px, py));
                                self.overlay_drag = OverlayDrag::DragNewShape;
                            }
                        }
                    }
                } else if primary_down && tool == PaintTool::Select {
                    // Check if dragging an existing imported Image/SVG object's handles or body first!
                    let mut started_obj_drag = false;
                    if let Some(sel_i) = *selected_object {
                        if let Some(obj) = objects.get(sel_i) {
                            let obj_rect = Rect::from_min_size(
                                px_to_screen(obj.x, obj.y, self.zoom, art_rect),
                                Vec2::new(obj.width * self.zoom, obj.height * self.zoom),
                            );
                            let rot_pos = Pos2::new(obj_rect.center().x, obj_rect.top() - 20.0);
                            if pos.distance(rot_pos) <= 10.0 {
                                self.overlay_drag = OverlayDrag::RotateObject(sel_i);
                                started_obj_drag = true;
                            } else if pos.distance(obj_rect.right_bottom()) <= 11.0 {
                                self.overlay_drag = OverlayDrag::ResizeObjectBR(sel_i);
                                started_obj_drag = true;
                            } else if obj.contains_artboard_pt(px, py) {
                                self.overlay_drag = OverlayDrag::MoveObject(sel_i);
                                self.drag_anchor_px = (px - obj.x, py - obj.y);
                                started_obj_drag = true;
                            }
                        }
                    }
                    if !started_obj_drag {
                        if let Some(hit) = hit_test_innermost_object(objects, px, py) {
                            *selected_object = Some(hit);
                            let obj = &objects[hit];
                            self.overlay_drag = OverlayDrag::MoveObject(hit);
                            self.drag_anchor_px = (px - obj.x, py - obj.y);
                            started_obj_drag = true;
                        }
                    }
                    if !started_obj_drag {
                        *selected_object = None;
                        match select_mode {
                            SelectMode::Rectangular => {
                                self.overlay_drag = OverlayDrag::DragNewRectSelect;
                                self.sel_start_px = (px, py);
                                self.sel_cur_px = (px, py);
                            }
                            SelectMode::FreeForm => {
                                self.overlay_drag = OverlayDrag::DragFreeFormLasso;
                                self.lasso_pts.clear();
                                self.lasso_pts.push((px, py));
                            }
                        }
                    }
                } else if primary_down && tool == PaintTool::Shape && shape_kind != PaintShape::Polygon {
                    *active_shape = Some(ActiveShapeSession::new(shape_kind, px, py, px, py));
                    self.overlay_drag = OverlayDrag::DragNewShape;
                } else if (primary_down || secondary_down)
                    && matches!(tool, PaintTool::Pencil | PaintTool::Eraser | PaintTool::Brush)
                {
                    // Commit any pending shape/selection/text before freehand painting
                    if let Some(s) = active_selection.take() {
                        s.commit_to_artboard(artboard, transparent_selection, *color2);
                        events.artboard_changed = true;
                    }
                    if let Some(s) = active_shape.take() {
                        if push_shape_as_vector_object(objects, selected_object, &s, fill_style, stroke_size) {
                            events.object_changed = true;
                        }
                    }
                    artboard.push_undo();
                    self.drawing_active = true;
                    self.draw_button_secondary = secondary_down && !primary_down;
                    self.stroke_dist = 0.0;
                    self.apply_freehand_segment(
                        artboard,
                        tool,
                        brush_kind,
                        stroke_size,
                        *color1,
                        *color2,
                        px,
                        py,
                        px,
                        py,
                    );
                    self.last_draw_px = Some((px, py));
                    events.artboard_changed = true;
                }
            }
        }

        // Continuous Airbrush spray while holding mouse button down (even without moving!)
        if self.drawing_active && tool == PaintTool::Brush && brush_kind == BrushKind::Airbrush {
            if let Some((lx, ly)) = self.last_draw_px {
                self.spray_counter = self.spray_counter.wrapping_add(1);
                let col = if self.draw_button_secondary { *color2 } else { *color1 };
                paint_brush_stroke(
                    artboard,
                    BrushKind::Airbrush,
                    lx,
                    ly,
                    lx,
                    ly,
                    stroke_size,
                    col,
                    self.stroke_dist,
                    self.spray_counter,
                );
                events.artboard_changed = true;
                ctx.request_repaint();
            }
        }

        // Active drag
        if response.dragged() {
            if self.panning {
                self.pan += response.drag_delta();
            } else if let Some(pos) = response.interact_pointer_pos() {
                let (mut px, mut py) = screen_to_px(pos, self.zoom, art_rect);

                match self.overlay_drag {
                    OverlayDrag::MoveObject(idx) => {
                        if let Some(obj) = objects.get_mut(idx) {
                            obj.x = px - self.drag_anchor_px.0;
                            obj.y = py - self.drag_anchor_px.1;
                            events.object_changed = true;
                        }
                    }
                    OverlayDrag::ResizeObjectBR(idx) => {
                        if let Some(obj) = objects.get_mut(idx) {
                            let nw = (px - obj.x).max(16.0);
                            let nh = if obj.lock_aspect {
                                (nw / obj.aspect_ratio()).max(16.0)
                            } else {
                                (py - obj.y).max(16.0)
                            };
                            obj.width = nw;
                            obj.height = nh;
                            events.object_changed = true;
                        }
                    }
                    OverlayDrag::RotateObject(idx) => {
                        if let Some(obj) = objects.get_mut(idx) {
                            let (cx, cy) = obj.center();
                            let ang = (py - cy).atan2(px - cx).to_degrees() + 90.0;
                            obj.rotation_deg = ang.rem_euclid(360.0);
                            events.object_changed = true;
                        }
                    }
                    OverlayDrag::MoveSelection => {
                        if let Some(sel) = active_selection.as_mut() {
                            sel.x = px - self.drag_anchor_px.0;
                            sel.y = py - self.drag_anchor_px.1;
                        }
                    }
                    OverlayDrag::ResizeSelectionBR => {
                        if let Some(sel) = active_selection.as_mut() {
                            sel.width = (px - sel.x).max(8.0);
                            sel.height = (py - sel.y).max(8.0);
                        }
                    }
                    OverlayDrag::MoveShape => {
                        if let Some(sh) = active_shape.as_mut() {
                            let dx = px - self.drag_anchor_px.0;
                            let dy = py - self.drag_anchor_px.1;
                            sh.translate(dx, dy);
                            self.drag_anchor_px = (px, py);
                        }
                    }
                    OverlayDrag::ResizeShapeBR => {
                        if let Some(sh) = active_shape.as_mut() {
                            sh.x1 = px;
                            sh.y1 = py;
                        }
                    }
                    OverlayDrag::DragNewShape => {
                        if let Some(sh) = active_shape.as_mut() {
                            if shift_down {
                                let dx = px - sh.x0;
                                let dy = py - sh.y0;
                                if sh.kind == PaintShape::Line {
                                    let ang = (dy.atan2(dx) / (std::f32::consts::FRAC_PI_4)).round()
                                        * std::f32::consts::FRAC_PI_4;
                                    let len = dx.hypot(dy);
                                    px = sh.x0 + ang.cos() * len;
                                    py = sh.y0 + ang.sin() * len;
                                } else {
                                    let s = dx.abs().max(dy.abs());
                                    px = sh.x0 + s * dx.signum();
                                    py = sh.y0 + s * dy.signum();
                                }
                            }
                            sh.x1 = px;
                            sh.y1 = py;
                            sh.curve_c1 = ((sh.x0 + px) * 0.5, (sh.y0 + py) * 0.5);
                            sh.curve_c2 = sh.curve_c1;
                        }
                    }
                    OverlayDrag::DragNewRectSelect => {
                        self.sel_cur_px = (px, py);
                    }
                    OverlayDrag::DragFreeFormLasso => {
                        if self
                            .lasso_pts
                            .last()
                            .map_or(true, |&(lx, ly)| (px - lx).hypot(py - ly) >= 3.0)
                        {
                            self.lasso_pts.push((px, py));
                        }
                    }
                    OverlayDrag::None => {
                        if let Some(sh) = active_shape.as_mut().filter(|s| s.kind == PaintShape::Curve) {
                            if sh.curve_stage == 1 {
                                sh.curve_c1 = (px, py);
                            } else if sh.curve_stage == 2 {
                                sh.curve_c2 = (px, py);
                            }
                        } else if self.drawing_active {
                            let (x0, y0) = self.last_draw_px.unwrap_or((px, py));
                            self.apply_freehand_segment(
                                artboard,
                                tool,
                                brush_kind,
                                stroke_size,
                                *color1,
                                *color2,
                                x0,
                                y0,
                                px,
                                py,
                            );
                            self.stroke_dist += (px - x0).hypot(py - y0);
                            self.last_draw_px = Some((px, py));
                            events.artboard_changed = true;
                        }
                    }
                }
            }
        }

        // Drag end
        if response.drag_stopped() {
            if let Some(handle) = self.resizing.take() {
                if let Some(pos) = response.interact_pointer_pos() {
                    let (px, py) = screen_to_px(pos, self.zoom, art_rect);
                    let nw = match handle {
                        ResizeHandle::Right | ResizeHandle::BottomRight => px.round().max(64.0) as u32,
                        ResizeHandle::Bottom => artboard.width_px,
                    };
                    let nh = match handle {
                        ResizeHandle::Bottom | ResizeHandle::BottomRight => py.round().max(64.0) as u32,
                        ResizeHandle::Right => artboard.height_px,
                    };
                    artboard.resize_canvas(nw, nh, *color2);
                    events.artboard_changed = true;
                }
            }
            match self.overlay_drag {
                OverlayDrag::DragNewRectSelect => {
                    let x0 = self.sel_start_px.0.min(self.sel_cur_px.0).floor() as i32;
                    let y0 = self.sel_start_px.1.min(self.sel_cur_px.1).floor() as i32;
                    let w = (self.sel_start_px.0 - self.sel_cur_px.0).abs().round() as u32;
                    let h = (self.sel_start_px.1 - self.sel_cur_px.1).abs().round() as u32;
                    if let Some(sel) = FloatingSelection::lift_rect(artboard, x0, y0, w, h, *color2) {
                        *active_selection = Some(sel);
                        events.artboard_changed = true;
                    }
                }
                OverlayDrag::DragFreeFormLasso => {
                    if let Some(sel) =
                        FloatingSelection::lift_freeform(artboard, &self.lasso_pts, *color2)
                    {
                        *active_selection = Some(sel);
                        events.artboard_changed = true;
                    }
                    self.lasso_pts.clear();
                }
                OverlayDrag::DragNewShape => {
                    let is_curve = active_shape
                        .as_ref()
                        .is_some_and(|sh| sh.kind == PaintShape::Curve);
                    if is_curve {
                        if let Some(sh) = active_shape.as_mut() {
                            if sh.curve_stage == 0 {
                                sh.curve_stage = 1;
                            }
                        }
                    } else if let Some(sh) = active_shape.take() {
                        // Immediately commit finished drag-shape as a pure-vector StudioObject
                        // so you can draw nested circles inside each other seamlessly!
                        let (b0, b1, b2, b3) = sh.bounds();
                        if (b2 - b0).abs() >= 3.0 || (b3 - b1).abs() >= 3.0 {
                            if push_shape_as_vector_object(objects, selected_object, &sh, fill_style, stroke_size) {
                                events.object_changed = true;
                            }
                        }
                    }
                }
                _ => {
                    if let Some(sh) = active_shape.as_mut().filter(|s| s.kind == PaintShape::Curve) {
                        if sh.curve_stage == 1 {
                            sh.curve_stage = 2;
                        } else if sh.curve_stage == 2 {
                            sh.curve_stage = 3;
                        }
                    }
                }
            }
            self.overlay_drag = OverlayDrag::None;

            if self.drawing_active {
                self.drawing_active = false;
                self.last_draw_px = None;
                events.artboard_changed = true;
            }
            self.panning = false;
        }

        // === RENDER DARK-MODE STUDIO WORKSPACE & GPU-CACHED LIVE PLOTTER SHEET (1 QUAD!) ===
        let painter = ui.painter_at(canvas_rect);
        // Sleek dark slate canvas desk matching Ink Code dark mode
        painter.rect_filled(canvas_rect, 0.0, Color32::from_rgb(16, 21, 27));
        // Soft deep drop shadow under crisp white plotter paper
        painter.rect_filled(
            art_rect.translate(Vec2::new(5.0, 5.0)),
            0.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, 125),
        );

        // Single GPU quad for the entire live plotter output (locked 60–144 FPS even with 200k+ lines!)
        painter.image(
            plotter_tex_id,
            art_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );

        // Optional subtle Original Ghost underneath (or instant live stroke feedback while dragging Paint tools!)
        if show_original_ghost || self.drawing_active {
            let tex_id = artboard.ensure_texture(ctx, self.zoom >= 2.0);
            let tint = if self.drawing_active {
                Color32::from_rgba_unmultiplied(255, 255, 255, 110)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 48)
            };
            painter.image(
                tex_id,
                art_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                tint,
            );
            if show_original_ghost {
                for obj in objects.iter() {
                    if !obj.visible {
                        continue;
                    }
                    if let StudioObjectKind::RasterImage { canvas_tex: Some(tex), .. } = &obj.kind {
                        paint_rotated_object_tex(
                            &painter,
                            obj,
                            tex.id(),
                            self.zoom,
                            art_rect,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 48),
                        );
                    }
                }
            }
        }

        // Selection bounding box, resize handle & rotation knob when an imported object is selected!
        if let Some(sel_idx) = *selected_object {
            if let Some(obj) = objects.get(sel_idx) {
                if obj.visible {
                    let obj_rect = Rect::from_min_size(
                        px_to_screen(obj.x, obj.y, self.zoom, art_rect),
                        Vec2::new(obj.width * self.zoom, obj.height * self.zoom),
                    );
                    draw_dashed_rect(&painter, obj_rect, Color32::from_rgb(56, 175, 250));
                    let br_h = Rect::from_center_size(obj_rect.right_bottom(), Vec2::splat(9.0));
                    painter.rect(
                        br_h,
                        1.0,
                        Color32::from_rgb(245, 165, 45),
                        Stroke::new(1.0_f32, Color32::WHITE),
                        StrokeKind::Middle,
                    );
                    let top_mid = Pos2::new(obj_rect.center().x, obj_rect.top());
                    let rot_h = Pos2::new(obj_rect.center().x, obj_rect.top() - 20.0);
                    painter.line_segment([top_mid, rot_h], Stroke::new(1.4_f32, Color32::from_rgb(56, 175, 250)));
                    painter.circle_filled(rot_h, 5.5, Color32::from_rgb(41, 134, 204));
                    painter.circle_stroke(rot_h, 5.5, Stroke::new(1.2_f32, Color32::WHITE));
                }
            }
        }

        // Progressive 256-square visual tile overlays right on the main edited canvas while streaming!
        if !pending_chunks.is_empty() {
            let tile_fill = Color32::from_rgba_unmultiplied(52, 165, 240, 24);
            let tile_stroke = Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(52, 165, 240, 110));
            for &(cx, cy, cw, ch) in pending_chunks {
                let tr = Rect::from_min_size(
                    px_to_screen(cx, cy, self.zoom, art_rect),
                    Vec2::new(cw * self.zoom, ch * self.zoom),
                );
                painter.rect(tr, 0.0, tile_fill, tile_stroke, StrokeKind::Middle);
            }
        }

        // Render Floating Selection overlay (if active)
        if let Some(sel) = active_selection.as_mut() {
            let sr = Rect::from_min_size(
                px_to_screen(sel.x, sel.y, self.zoom, art_rect),
                Vec2::new(sel.width * self.zoom, sel.height * self.zoom),
            );
            let stex = sel.ensure_texture(ctx, transparent_selection, *color2);
            painter.image(
                stex,
                sr,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            draw_dashed_rect(&painter, sr, Color32::from_rgb(40, 145, 255));
            let br_h = Rect::from_center_size(sr.right_bottom(), Vec2::splat(8.0));
            painter.rect(
                br_h,
                0.0,
                Color32::WHITE,
                Stroke::new(1.2_f32, Color32::from_rgb(40, 145, 255)),
                StrokeKind::Middle,
            );
        }

        // Active new rectangle / lasso drag preview
        if self.overlay_drag == OverlayDrag::DragNewRectSelect {
            let p0 = px_to_screen(self.sel_start_px.0, self.sel_start_px.1, self.zoom, art_rect);
            let p1 = px_to_screen(self.sel_cur_px.0, self.sel_cur_px.1, self.zoom, art_rect);
            draw_dashed_rect(&painter, Rect::from_two_pos(p0, p1), Color32::from_rgb(50, 165, 255));
        } else if self.overlay_drag == OverlayDrag::DragFreeFormLasso && self.lasso_pts.len() >= 2 {
            let stroke = Stroke::new(1.4_f32, Color32::from_rgb(50, 165, 255));
            for w in self.lasso_pts.windows(2) {
                painter.line_segment(
                    [
                        px_to_screen(w[0].0, w[0].1, self.zoom, art_rect),
                        px_to_screen(w[1].0, w[1].1, self.zoom, art_rect),
                    ],
                    stroke,
                );
            }
        }

        // Render Live Editable Shape Preview overlay (exact MS Paint live shape box!)
        if let Some(sh) = active_shape.as_ref() {
            let (pts, fillable) = sh.build_geometry();
            let screen_pts: Vec<Pos2> = pts
                .iter()
                .map(|&(x, y)| px_to_screen(x, y, self.zoom, art_rect))
                .collect();

            if fillable && fill_style != ShapeStyle::None && screen_pts.len() >= 3 {
                let fill_col = match fill_style {
                    ShapeStyle::Marker | ShapeStyle::Watercolor => {
                        Color32::from_rgba_unmultiplied(color2.r(), color2.g(), color2.b(), 120)
                    }
                    _ => *color2,
                };
                let (b0, b1, b2, b3) = sh.bounds();
                let _ = fill_col;
                // Show lightweight convex/bounding tint for preview; exact scanline fill runs on commit
                let preview_r = Rect::from_min_max(
                    px_to_screen(b0, b1, self.zoom, art_rect),
                    px_to_screen(b2, b3, self.zoom, art_rect),
                );
                painter.rect_filled(
                    preview_r,
                    0.0,
                    Color32::from_rgba_unmultiplied(color2.r(), color2.g(), color2.b(), 45),
                );
            }
            if outline_style != ShapeStyle::None && screen_pts.len() >= 2 {
                let s = Stroke::new((stroke_size as f32 * self.zoom).max(1.2), *color1);
                for w in screen_pts.windows(2) {
                    painter.line_segment([w[0], w[1]], s);
                }
            }

            let (b0, b1, b2, b3) = sh.bounds();
            let br = Rect::from_min_max(
                px_to_screen(b0, b1, self.zoom, art_rect),
                px_to_screen(b2, b3, self.zoom, art_rect),
            );
            draw_dashed_rect(&painter, br, Color32::from_rgb(45, 150, 255));
            let br_h = Rect::from_center_size(br.right_bottom(), Vec2::splat(8.0));
            painter.rect(
                br_h,
                0.0,
                Color32::WHITE,
                Stroke::new(1.2_f32, Color32::from_rgb(45, 150, 255)),
                StrokeKind::Middle,
            );
        }

        // Subtle Faded Negative-Color Gridlines (inverts underlying color gently so it stays readable without distracting!)
        if show_gridlines {
            let base_step = (grid_spacing_px.clamp(4, 128)) as f32;
            let step_px = if self.zoom >= 4.0 {
                (base_step * 0.25).max(4.0)
            } else {
                base_step
            };

            let sample_neg = |px: f32, py: f32| -> Color32 {
                let base = objects
                    .iter()
                    .rev()
                    .find_map(|o| o.sample_pixel_at(px, py))
                    .or_else(|| artboard.get_pixel(px.floor() as i32, py.floor() as i32))
                    .unwrap_or(Color32::WHITE);
                let [r, g, b, _] = base.to_array();
                let mut nr = 255u8.saturating_sub(r);
                let mut ng = 255u8.saturating_sub(g);
                let mut nb = 255u8.saturating_sub(b);
                let dr = (nr as i32 - r as i32).abs();
                let dg = (ng as i32 - g as i32).abs();
                let db = (nb as i32 - b as i32).abs();
                if dr < 55 && dg < 55 && db < 55 {
                    let luma = (r as u16 + g as u16 + b as u16) / 3;
                    if luma > 127 {
                        nr = 28;
                        ng = 28;
                        nb = 28;
                    } else {
                        nr = 235;
                        ng = 235;
                        nb = 235;
                    }
                }
                // Soft faded opacity (~21%) so grid stays visible everywhere without distracting!
                Color32::from_rgba_unmultiplied(nr, ng, nb, 54)
            };

            // Clip strictly to visible viewport & sample in larger spans so gridlines are ~10x faster!
            let vis_x0 = ((canvas_rect.left() - art_rect.left()) / self.zoom).clamp(0.0, art_w);
            let vis_x1 = ((canvas_rect.right() - art_rect.left()) / self.zoom).clamp(0.0, art_w);
            let vis_y0 = ((canvas_rect.top() - art_rect.top()) / self.zoom).clamp(0.0, art_h);
            let vis_y1 = ((canvas_rect.bottom() - art_rect.top()) / self.zoom).clamp(0.0, art_h);
            let seg_span = step_px.max(48.0);

            let mut gx = ((vis_x0 / step_px).floor() * step_px).max(step_px);
            while gx < vis_x1 {
                let sx = art_rect.left() + gx * self.zoom;
                let mut gy = vis_y0;
                while gy < vis_y1 {
                    let ny = (gy + seg_span).min(vis_y1);
                    let col = sample_neg(gx, (gy + ny) * 0.5);
                    painter.line_segment(
                        [
                            Pos2::new(sx, art_rect.top() + gy * self.zoom),
                            Pos2::new(sx, art_rect.top() + ny * self.zoom),
                        ],
                        Stroke::new(0.75_f32, col),
                    );
                    gy = ny;
                }
                gx += step_px;
            }
            let mut gy = ((vis_y0 / step_px).floor() * step_px).max(step_px);
            while gy < vis_y1 {
                let sy = art_rect.top() + gy * self.zoom;
                let mut gx2 = vis_x0;
                while gx2 < vis_x1 {
                    let nx = (gx2 + seg_span).min(vis_x1);
                    let col = sample_neg((gx2 + nx) * 0.5, gy);
                    painter.line_segment(
                        [
                            Pos2::new(art_rect.left() + gx2 * self.zoom, sy),
                            Pos2::new(art_rect.left() + nx * self.zoom, sy),
                        ],
                        Stroke::new(0.75_f32, col),
                    );
                    gx2 = nx;
                }
                gy += step_px;
            }
        }

        painter.rect_stroke(
            art_rect,
            0.0,
            Stroke::new(1.0_f32, Color32::from_rgb(66, 84, 106)),
            StrokeKind::Outside,
        );

        // Crisp dark-mode resize handles (right, bottom, bottom-right)
        for hpos in [h_right, h_bottom, h_corner] {
            let hr = Rect::from_center_size(hpos, Vec2::splat(6.0));
            painter.rect(
                hr,
                1.0,
                Color32::from_rgb(225, 235, 245),
                Stroke::new(1.0_f32, Color32::from_rgb(41, 134, 204)),
                StrokeKind::Middle,
            );
        }

        // Live cursor preview (Brush/Eraser/Magnifier)
        if let Some(hover) = response.hover_pos() {
            if art_rect.contains(hover) {
                match tool {
                    PaintTool::Eraser => {
                        let dia = ((stroke_size * 3).max(6) as f32 * self.zoom).max(4.0);
                        painter.rect_stroke(
                            Rect::from_center_size(hover, Vec2::splat(dia)),
                            0.0,
                            Stroke::new(1.0_f32, Color32::from_rgb(35, 35, 35)),
                            StrokeKind::Middle,
                        );
                    }
                    PaintTool::Pencil | PaintTool::Brush => {
                        let mult = if tool == PaintTool::Brush && brush_kind == BrushKind::Airbrush {
                            3.6
                        } else {
                            1.1
                        };
                        let dia = (stroke_size as f32 * mult * self.zoom).max(3.0);
                        painter.circle_stroke(
                            hover,
                            dia * 0.5,
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(40, 120, 220, 185)),
                        );
                    }
                    PaintTool::Magnifier => {
                        painter.rect_stroke(
                            Rect::from_center_size(hover, Vec2::new(56.0, 42.0)),
                            2.0,
                            Stroke::new(1.2_f32, Color32::from_rgb(45, 150, 255)),
                            StrokeKind::Middle,
                        );
                    }
                    _ => {}
                }
            }
        }

        // Live Interactive Floating Vector Text Box (directly overlaid on the artboard!)
        let mut commit_floating_text = false;
        let mut cancel_floating_text = false;
        if let Some(tb) = active_text.as_mut() {
            // Live vector preview of the text strokes directly on the canvas as you type!
            if let Some((doc, tx, ty, _, _)) = tb.to_vector_doc(false) {
                let preview_stroke = Stroke::new(1.6_f32, Color32::from_rgb(56, 217, 169));
                for poly in &doc.polylines {
                    for w in poly.windows(2) {
                        let p0 = px_to_screen(tx + w[0].x as f32, ty + w[0].y as f32, self.zoom, art_rect);
                        let p1 = px_to_screen(tx + w[1].x as f32, ty + w[1].y as f32, self.zoom, art_rect);
                        painter.line_segment([p0, p1], preview_stroke);
                    }
                }
            }

            let pos = px_to_screen(tb.x, tb.y, self.zoom, art_rect);
            let box_w = (tb.width * self.zoom).clamp(240.0, 460.0);
            let area_id = ui.id().with("studio_live_text_box");

            egui::Area::new(area_id)
                .fixed_pos(Pos2::new(pos.x, (pos.y - 76.0).max(art_rect.top())))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(20, 27, 36))
                        .stroke(Stroke::new(1.5_f32, Color32::from_rgb(60, 165, 255)))
                        .corner_radius(5.0)
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_min_width(box_w);
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("floating_text_font")
                                    .selected_text(tb.font.label())
                                    .width(155.0)
                                    .show_ui(ui, |ui| {
                                        for f in crate::sketch::SketchFont::ALL {
                                            ui.selectable_value(&mut tb.font, f, f.label());
                                        }
                                    });
                                ui.add(
                                    egui::DragValue::new(&mut tb.font_size_px)
                                        .range(10.0..=180.0)
                                        .speed(1.0)
                                        .suffix("px"),
                                );
                                if ui
                                    .button(RichText::new("Done").strong().color(Color32::from_rgb(80, 230, 150)))
                                    .on_hover_text("Place pure-vector text (Ctrl+Enter)")
                                    .clicked()
                                {
                                    commit_floating_text = true;
                                }
                                if ui.small_button("X").on_hover_text("Cancel (Esc)").clicked() {
                                    cancel_floating_text = true;
                                }
                            });
                            ui.add_space(3.0);
                            let resp = ui.add(
                                TextEdit::multiline(&mut tb.text)
                                    .hint_text("Type text here (live vector preview)...")
                                    .desired_rows(2)
                                    .desired_width(box_w),
                            );
                            if !resp.has_focus() {
                                resp.request_focus();
                            }
                        });
                });
        }
        if commit_floating_text {
            if let Some(tb) = active_text.take() {
                if push_text_as_vector_object(objects, selected_object, &tb) {
                    events.object_changed = true;
                }
            }
        } else if cancel_floating_text {
            *active_text = None;
        }

        // === DARK-MODE STUDIO RULERS ===
        if show_rulers {
            let rp = ui.painter_at(full_rect);
            let ruler_bg = Color32::from_rgb(22, 28, 36);
            let ruler_border = Stroke::new(1.0_f32, Color32::from_rgb(46, 58, 72));
            let tick_col = Color32::from_rgb(138, 154, 174);

            let top_r = Rect::from_min_max(
                Pos2::new(full_rect.left() + ruler_sz, full_rect.top()),
                Pos2::new(full_rect.right(), full_rect.top() + ruler_sz),
            );
            let left_r = Rect::from_min_max(
                Pos2::new(full_rect.left(), full_rect.top() + ruler_sz),
                Pos2::new(full_rect.left() + ruler_sz, full_rect.bottom()),
            );
            let corner_r = Rect::from_min_size(full_rect.min, Vec2::splat(ruler_sz));

            rp.rect_filled(top_r, 0.0, ruler_bg);
            rp.rect_filled(left_r, 0.0, ruler_bg);
            rp.rect_filled(corner_r, 0.0, Color32::from_rgb(18, 23, 30));
            rp.line_segment([top_r.left_bottom(), top_r.right_bottom()], ruler_border);
            rp.line_segment([left_r.right_top(), left_r.right_bottom()], ruler_border);

            let tick_step = if self.zoom >= 2.0 {
                50.0
            } else if self.zoom >= 0.6 {
                100.0
            } else {
                200.0
            };

            let mut tx = 0.0_f32;
            while tx <= art_w {
                let sx = art_rect.left() + tx * self.zoom;
                if sx >= top_r.left() && sx <= top_r.right() {
                    rp.line_segment(
                        [Pos2::new(sx, top_r.bottom() - 7.0), Pos2::new(sx, top_r.bottom())],
                        Stroke::new(1.0_f32, tick_col),
                    );
                    rp.text(
                        Pos2::new(sx + 2.0, top_r.top() + 2.0),
                        Align2::LEFT_TOP,
                        format!("{:.0}", tx),
                        FontId::monospace(9.0),
                        tick_col,
                    );
                }
                tx += tick_step;
            }

            let mut ty = 0.0_f32;
            while ty <= art_h {
                let sy = art_rect.top() + ty * self.zoom;
                if sy >= left_r.top() && sy <= left_r.bottom() {
                    rp.line_segment(
                        [Pos2::new(left_r.right() - 7.0, sy), Pos2::new(left_r.right(), sy)],
                        Stroke::new(1.0_f32, tick_col),
                    );
                    rp.text(
                        Pos2::new(left_r.left() + 2.0, sy + 1.0),
                        Align2::LEFT_TOP,
                        format!("{:.0}", ty),
                        FontId::monospace(8.5),
                        tick_col,
                    );
                }
                ty += tick_step;
            }

            if let Some((cx, cy)) = self.cursor_px {
                let sx = art_rect.left() + cx as f32 * self.zoom;
                let sy = art_rect.top() + cy as f32 * self.zoom;
                let red = Stroke::new(1.5_f32, Color32::from_rgb(235, 90, 90));
                if sx >= top_r.left() && sx <= top_r.right() {
                    rp.line_segment([Pos2::new(sx, top_r.top()), Pos2::new(sx, top_r.bottom())], red);
                }
                if sy >= left_r.top() && sy <= left_r.bottom() {
                    rp.line_segment([Pos2::new(left_r.left(), sy), Pos2::new(left_r.right(), sy)], red);
                }
            }
        }

        events
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_freehand_segment(
        &mut self,
        ab: &mut StudioArtboard,
        tool: PaintTool,
        brush_kind: BrushKind,
        size: u32,
        color1: Color32,
        color2: Color32,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
    ) {
        match tool {
            PaintTool::Pencil => {
                let col = if self.draw_button_secondary { color2 } else { color1 };
                ab.paint_stroke(x0, y0, x1, y1, size, col, false);
            }
            PaintTool::Eraser => {
                let sz = (size * 3).max(6);
                if self.draw_button_secondary {
                    ab.color_erase_stroke(x0, y0, x1, y1, sz, color1, color2);
                } else {
                    ab.paint_stroke(x0, y0, x1, y1, sz, color2, true);
                }
            }
            PaintTool::Brush => {
                let col = if self.draw_button_secondary { color2 } else { color1 };
                self.spray_counter = self.spray_counter.wrapping_add(1);
                paint_brush_stroke(
                    ab,
                    brush_kind,
                    x0,
                    y0,
                    x1,
                    y1,
                    size,
                    col,
                    self.stroke_dist,
                    self.spray_counter,
                );
            }
            _ => {}
        }
    }
}

fn draw_dashed_rect(painter: &egui::Painter, rect: Rect, color: Color32) {
    let s = Stroke::new(1.2_f32, color);
    let edges = [
        (rect.left_top(), rect.right_top()),
        (rect.right_top(), rect.right_bottom()),
        (rect.right_bottom(), rect.left_bottom()),
        (rect.left_bottom(), rect.left_top()),
    ];
    for (a, b) in edges {
        let diff = b - a;
        let len = diff.length();
        if len < 1.0 {
            continue;
        }
        let dir = diff / len;
        let mut d = 0.0;
        while d < len {
            let e = (d + 5.0).min(len);
            painter.line_segment([a + dir * d, a + dir * e], s);
            d += 9.0;
        }
    }
}

fn paint_rotated_object_tex(
    painter: &egui::Painter,
    obj: &StudioObject,
    tex_id: egui::TextureId,
    scale: f32,
    sheet_rect: Rect,
    tint: Color32,
) {
    let u0 = if obj.flip_h { 1.0 } else { 0.0 };
    let u1 = if obj.flip_h { 0.0 } else { 1.0 };
    let v0 = if obj.flip_v { 1.0 } else { 0.0 };
    let v1 = if obj.flip_v { 0.0 } else { 1.0 };
    let mut mesh = egui::Mesh::with_texture(tex_id);
    let (cx, cy) = obj.center();
    let sc = Pos2::new(
        sheet_rect.left() + cx * scale,
        sheet_rect.top() + cy * scale,
    );
    let hw = obj.width * scale * 0.5;
    let hh = obj.height * scale * 0.5;
    let rad = obj.rotation_deg.to_radians();
    let (ca, sa) = (rad.cos(), rad.sin());
    let rot = |lx: f32, ly: f32| -> Pos2 {
        Pos2::new(sc.x + lx * ca - ly * sa, sc.y + lx * sa + ly * ca)
    };
    let p0 = rot(-hw, -hh);
    let p1 = rot(hw, -hh);
    let p2 = rot(hw, hh);
    let p3 = rot(-hw, hh);
    mesh.vertices.push(egui::epaint::Vertex { pos: p0, uv: Pos2::new(u0, v0), color: tint });
    mesh.vertices.push(egui::epaint::Vertex { pos: p1, uv: Pos2::new(u1, v0), color: tint });
    mesh.vertices.push(egui::epaint::Vertex { pos: p2, uv: Pos2::new(u1, v1), color: tint });
    mesh.vertices.push(egui::epaint::Vertex { pos: p3, uv: Pos2::new(u0, v1), color: tint });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

/// Crisp Original / Source Reference Box (upper-right panel!) so the original sketch & photos
/// stay clearly visible while all live edits stream onto the big left/center canvas in 128 squares!
#[allow(clippy::too_many_arguments)]
pub fn draw_studio_original_reference(
    ctx: &Context,
    ui: &mut Ui,
    artboard: &mut StudioArtboard,
    objects: &[StudioObject],
    stats: &PlotStats,
    pending_count: usize,
    total_chunks: usize,
    expanded: &mut bool,
    fullscreen: &mut bool,
    box_height: f32,
) {
    // Header
    ui.horizontal(|ui| {
        ui.label(RichText::new("Original Reference").strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("Fullscreen")
                .on_hover_text("Open Fullscreen Live Plotter Preview (Esc to exit)")
                .clicked()
            {
                *fullscreen = true;
            }
            let lbl = if *expanded { "Compact" } else { "Expand" };
            if ui.small_button(lbl).clicked() {
                *expanded = !*expanded;
            }
        });
    });

    // Live 128-Square Streaming Status + Plot Stats
    if pending_count > 0 && total_chunks > 0 {
        let done_n = total_chunks.saturating_sub(pending_count);
        let frac = (done_n as f32 / total_chunks as f32).clamp(0.0, 1.0);
        ui.add(
            egui::ProgressBar::new(frac)
                .desired_height(13.0)
                .text(format!("Updating {done_n}/{total_chunks} squares")),
        );
    } else {
        ui.label(
            RichText::new(format!(
                "{} paths | Est: {} | {}",
                stats.path_count,
                stats.formatted_time(),
                if stats.in_bounds { "IN BOUNDS" } else { "OUT OF BOUNDS" }
            ))
            .small()
            .monospace()
            .color(if stats.in_bounds {
                Color32::from_rgb(75, 215, 165)
            } else {
                Color32::from_rgb(235, 95, 85)
            }),
        );
    }

    // Original Unaltered Paper Surface (Artboard + Original Full-Color Imported Photos + SVGs)
    let avail_w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(avail_w, box_height.max(130.0)),
        Sense::click(),
    );
    if resp.double_clicked() {
        *fullscreen = true;
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, Color32::from_rgb(14, 18, 24));

    let pad = 8.0;
    let art_w = (artboard.width_px as f32).max(1.0);
    let art_h = (artboard.height_px as f32).max(1.0);
    let sx = (rect.width() - pad * 2.0).max(20.0) / art_w;
    let sy = (rect.height() - pad * 2.0).max(20.0) / art_h;
    let scale = sx.min(sy);

    let sheet_rect = Rect::from_center_size(
        rect.center(),
        Vec2::new(art_w * scale, art_h * scale),
    );

    painter.rect_filled(
        sheet_rect.translate(Vec2::new(3.0, 3.0)),
        0.0,
        Color32::from_rgba_unmultiplied(0, 0, 0, 120),
    );
    let tex_id = artboard.ensure_texture(ctx, false);
    painter.image(
        tex_id,
        sheet_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );

    // Draw original unaltered imported PNG/JPG images and SVGs!
    for obj in objects {
        if !obj.visible {
            continue;
        }
        match &obj.kind {
            StudioObjectKind::RasterImage { canvas_tex: Some(tex), .. } => {
                paint_rotated_object_tex(
                    &painter,
                    obj,
                    tex.id(),
                    scale,
                    sheet_rect,
                    Color32::WHITE,
                );
            }
            StudioObjectKind::SvgVector { .. } => {
                let polys = obj.mapped_artboard_polylines();
                let s = Stroke::new(1.0_f32, Color32::from_rgb(20, 28, 38));
                for poly in &polys {
                    for wpair in poly.windows(2) {
                        let p0 = Pos2::new(
                            sheet_rect.left() + wpair[0].x as f32 * scale,
                            sheet_rect.top() + wpair[0].y as f32 * scale,
                        );
                        let p1 = Pos2::new(
                            sheet_rect.left() + wpair[1].x as f32 * scale,
                            sheet_rect.top() + wpair[1].y as f32 * scale,
                        );
                        painter.line_segment([p0, p1], s);
                    }
                }
            }
            _ => {}
        }
    }

    painter.rect_stroke(
        sheet_rect,
        2.0,
        Stroke::new(1.2_f32, Color32::from_rgb(76, 102, 130)),
        StrokeKind::Outside,
    );
}

/// Fullscreen Live Plotter Preview (GPU-cached 1-quad texture -> locked 144 FPS zoom & pan!)
#[allow(clippy::too_many_arguments)]
pub fn draw_fullscreen_plotter_preview(
    ui: &mut Ui,
    bed: &BedSettings,
    art_w: u32,
    art_h: u32,
    plotter_tex_id: egui::TextureId,
    stats: &PlotStats,
    pending_chunks: &[(f32, f32, f32, f32)],
    total_chunks: usize,
    zoom: &mut f32,
    pan: &mut Vec2,
    show_settings: &mut bool,
    fullscreen: &mut bool,
) {
    // Top Fullscreen HUD Bar
    egui::Frame::new()
        .fill(Color32::from_rgb(20, 26, 34))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(44, 56, 70)))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Live Plotter Preview")
                        .strong()
                        .size(14.0)
                        .color(Color32::WHITE),
                );
                ui.separator();

                let pending_n = pending_chunks.len();
                if pending_n > 0 && total_chunks > 0 {
                    let done_n = total_chunks.saturating_sub(pending_n);
                    let frac = (done_n as f32 / total_chunks as f32).clamp(0.0, 1.0);
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .desired_width(185.0)
                            .desired_height(15.0)
                            .text(format!("Updating {done_n}/{total_chunks} squares")),
                    );
                } else {
                    let (dw, dh) = stats.dimensions_mm();
                    ui.label(
                        RichText::new(format!(
                            "{} paths  |  {dw:.1}x{dh:.1} mm  |  Est: {}  |  {}",
                            stats.path_count,
                            stats.formatted_time(),
                            if stats.in_bounds { "IN BOUNDS" } else { "OUT OF BOUNDS" }
                        ))
                        .small()
                        .monospace()
                        .color(if stats.in_bounds {
                            Color32::from_rgb(75, 215, 165)
                        } else {
                            Color32::from_rgb(235, 95, 85)
                        }),
                    );
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(
                            RichText::new("Exit Fullscreen (Esc)")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .clicked()
                    {
                        *fullscreen = false;
                    }
                    ui.separator();
                    let s_lbl = if *show_settings {
                        "Hide Settings"
                    } else {
                        "Settings"
                    };
                    if ui.selectable_label(*show_settings, s_lbl).clicked() {
                        *show_settings = !*show_settings;
                    }
                    ui.separator();
                    if ui.small_button("Fit").clicked() {
                        *zoom = 1.0;
                        *pan = Vec2::ZERO;
                    }
                    if ui.small_button("+").clicked() {
                        *zoom = (*zoom * 1.25).clamp(0.5, 10.0);
                    }
                    ui.monospace(format!("{:.0}%", *zoom * 100.0));
                    if ui.small_button("-").clicked() {
                        *zoom = (*zoom / 1.25).clamp(0.5, 10.0);
                    }
                });
            });
        });

    // Full-viewport interactive preview sheet (1 GPU quad -> instant smooth zoom & pan!)
    let avail = ui.available_size();
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(avail.x.max(200.0), avail.y.max(200.0)),
        Sense::click_and_drag(),
    );

    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let factor = (1.0 + scroll * 0.0025).clamp(0.8, 1.25);
            *zoom = (*zoom * factor).clamp(0.5, 10.0);
        }
    }
    if resp.dragged() {
        *pan += resp.drag_delta();
    }
    if resp.double_clicked() {
        *zoom = 1.0;
        *pan = Vec2::ZERO;
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(14, 18, 24));

    let pad = 20.0;
    let aw = (art_w as f32).max(1.0);
    let ah = (art_h as f32).max(1.0);
    let sx = (rect.width() - pad * 2.0).max(20.0) / aw;
    let sy = (rect.height() - pad * 2.0).max(20.0) / ah;
    let scale = sx.min(sy) * (*zoom);

    let sheet_rect = Rect::from_center_size(
        rect.center() + *pan,
        Vec2::new(aw * scale, ah * scale),
    );

    painter.rect_filled(
        sheet_rect.translate(Vec2::new(5.0, 5.0)),
        0.0,
        Color32::from_rgba_unmultiplied(0, 0, 0, 140),
    );
    painter.image(
        plotter_tex_id,
        sheet_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    painter.rect_stroke(
        sheet_rect,
        2.0,
        Stroke::new(
            1.5_f32,
            if stats.in_bounds {
                Color32::from_rgb(80, 115, 150)
            } else {
                Color32::from_rgb(231, 76, 60)
            },
        ),
        StrokeKind::Outside,
    );

    // Progressive 256-square streaming overlays in fullscreen
    if !pending_chunks.is_empty() {
        let tile_fill = Color32::from_rgba_unmultiplied(52, 165, 240, 26);
        let tile_stroke = Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(52, 165, 240, 115));
        for &(cx, cy, cw, ch) in pending_chunks {
            let tr = Rect::from_min_size(
                Pos2::new(sheet_rect.left() + cx * scale, sheet_rect.top() + cy * scale),
                Vec2::new(cw * scale, ch * scale),
            );
            painter.rect(tr, 0.0, tile_fill, tile_stroke, StrokeKind::Middle);
        }
    }

    let _ = bed;
}

/// Complete Quality, Conversion Mode, Line-to-Line, Shades, and Spiral Drawing Settings Panel!
pub fn draw_studio_vector_settings(
    ui: &mut Ui,
    vec_settings: &mut VectorizeSettings,
) -> bool {
    let mut changed = false;

    // 1. Quality Selector (Low / Med / High / Ultra)
    ui.horizontal(|ui| {
        ui.label(RichText::new("Quality:").small().strong());
        for q in RenderQuality::ALL {
            if ui
                .selectable_label(vec_settings.quality == q, q.label())
                .on_hover_text(match q {
                    RenderQuality::Low => "Fast & coarse (300px, fewer paths)",
                    RenderQuality::Medium => "Balanced speed & clarity (640px)",
                    RenderQuality::High => "Crisp fine detail (1100px)",
                    RenderQuality::Ultra => "Maximum precision (1600px)",
                })
                .clicked()
                && vec_settings.quality != q
            {
                vec_settings.apply_quality(q);
                changed = true;
            }
        }
    });

    // 2. Style Selector: Pure B&W | Shades | Spiral Drawing
    ui.horizontal(|ui| {
        changed |= ui
            .selectable_value(
                &mut vec_settings.color_mode,
                PlotColorMode::PureBW,
                "Pure B&W",
            )
            .changed();
        changed |= ui
            .selectable_value(
                &mut vec_settings.color_mode,
                PlotColorMode::ShadesBW,
                "Shades",
            )
            .changed();
        changed |= ui
            .selectable_value(
                &mut vec_settings.color_mode,
                PlotColorMode::Spiral,
                "Spiral",
            )
            .changed();
    });

    // 3. Mode-Specific Controls (always directly accessible!)
    match vec_settings.color_mode {
        PlotColorMode::PureBW => {
            egui::ComboBox::from_id_salt("studio_bw_mode")
                .selected_text(vec_settings.mode.label())
                .width(ui.available_width() - 6.0)
                .show_ui(ui, |ui| {
                    for m in VectorizeMode::ALL {
                        changed |= ui
                            .selectable_value(&mut vec_settings.mode, m, m.label())
                            .on_hover_text(m.description())
                            .changed();
                    }
                });

            if vec_settings.mode == VectorizeMode::Spiral {
                changed |= draw_spiral_sliders(ui, vec_settings);
            } else {
                let t_lbl = if vec_settings.mode == VectorizeMode::EdgeTrace {
                    "Sensitivity"
                } else {
                    "Threshold"
                };
                changed |= ui
                    .add(egui::Slider::new(&mut vec_settings.threshold, 1..=254).text(t_lbl))
                    .changed();

                if vec_settings.mode == VectorizeMode::HorizontalHatch {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut vec_settings.hatch_spacing_px, 2.0..=22.0)
                                .text("Line Spacing"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut vec_settings.hatch_angle_deg, -90.0..=90.0)
                                .suffix("°")
                                .text("Hatch Angle"),
                        )
                        .changed();
                } else if vec_settings.mode == VectorizeMode::CrossHatchShading {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut vec_settings.hatch_spacing_px, 2.5..=22.0)
                                .text("Hatch Gap"),
                        )
                        .changed();
                } else if vec_settings.mode == VectorizeMode::OutlineContours {
                    changed |= ui
                        .checkbox(&mut vec_settings.fill_outlines, "Add Solid Hatch Fill")
                        .changed();
                    if vec_settings.fill_outlines {
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut vec_settings.hatch_spacing_px, 2.0..=22.0)
                                    .text("Fill Spacing"),
                            )
                            .changed();
                    }
                }
            }
        }
        PlotColorMode::ShadesBW => {
            egui::ComboBox::from_id_salt("studio_shade_style")
                .selected_text(vec_settings.shade_style.label())
                .width(ui.available_width() - 6.0)
                .show_ui(ui, |ui| {
                    for st in ShadeStyle::ALL {
                        changed |= ui
                            .selectable_value(&mut vec_settings.shade_style, st, st.label())
                            .changed();
                    }
                });
            changed |= ui
                .add(egui::Slider::new(&mut vec_settings.shade_levels, 3..=10).text("Shades"))
                .changed();
            changed |= ui
                .add(
                    egui::Slider::new(&mut vec_settings.hatch_spacing_px, 2.0..=16.0)
                        .text("Spacing"),
                )
                .changed();
        }
        PlotColorMode::Spiral => {
            changed |= draw_spiral_sliders(ui, vec_settings);
        }
    }

    // 4. Fine-Tune Conditioning & Geometry
    egui::CollapsingHeader::new(RichText::new("Fine Tune (Tone & Curves)").small())
        .id_salt("studio_preview_fine_tune")
        .default_open(false)
        .show(ui, |ui| {
            changed |= ui
                .add(egui::Slider::new(&mut vec_settings.brightness, -100..=100).text("Bright"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(&mut vec_settings.contrast, 0.2..=3.0).text("Contrast"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(&mut vec_settings.gamma, 0.4..=2.5).text("Gamma"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(&mut vec_settings.blur_radius, 0..=4).text("Blur"))
                .changed();
            changed |= ui
                .checkbox(&mut vec_settings.invert, "Invert Dark / Light")
                .changed();
            changed |= ui
                .add(
                    egui::Slider::new(&mut vec_settings.simplify_epsilon, 0.0..=6.0)
                        .text("Simplify"),
                )
                .changed();
            changed |= ui
                .add(egui::Slider::new(&mut vec_settings.smooth_passes, 0..=3).text("Smooth"))
                .changed();
            changed |= ui
                .add(
                    egui::Slider::new(&mut vec_settings.min_path_length_px, 0.0..=40.0)
                        .text("Min Path"),
                )
                .changed();
        });

    changed
}

fn draw_spiral_sliders(ui: &mut Ui, vec_settings: &mut VectorizeSettings) -> bool {
    let mut changed = false;
    changed |= ui
        .add(
            egui::Slider::new(&mut vec_settings.spiral_spacing_px, 3.0..=22.0)
                .text("Spiral Gap"),
        )
        .changed();
    changed |= ui
        .add(
            egui::Slider::new(&mut vec_settings.spiral_amplitude, 0.15..=0.95)
                .text("Wave Amp"),
        )
        .changed();
    changed |= ui
        .add(
            egui::Slider::new(&mut vec_settings.spiral_frequency, 0.3..=3.0)
                .text("Wave Freq"),
        )
        .changed();
    changed |= ui
        .checkbox(
            &mut vec_settings.spiral_continuous,
            "Continuous Single-Line Spiral",
        )
        .changed();
    changed
}
