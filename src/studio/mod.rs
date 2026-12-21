pub mod artboard;
pub mod brushes;
pub mod canvas_view;
pub mod chunk_renderer;
pub mod objects;
pub mod ribbon;
pub mod selection;
pub mod shapes;
pub mod text_tool;
pub mod types;

use std::path::Path;

use egui::{Color32, Context, RichText, ScrollArea, Ui};

use crate::studio::artboard::{LivePlotterTex, StudioArtboard};
use crate::studio::canvas_view::{
    draw_fullscreen_plotter_preview, draw_studio_original_reference, draw_studio_vector_settings,
    StudioViewport,
};
use crate::studio::chunk_renderer::{ChunkRenderer, RasterTileStreamer64, TOTAL_GRID_SQUARES};
use crate::studio::objects::{draw_object_inspector, StudioObject};
use crate::studio::ribbon::{draw_inkscape_toolbox, draw_paint_ribbon};
use crate::studio::selection::{FloatingSelection, ResizeSkewDialog};
use crate::studio::shapes::ActiveShapeSession;
use crate::studio::text_tool::TextBoxSession;
use crate::studio::types::{
    ActiveColorSlot, BrushKind, PaintRibbonTab, PaintShape, PaintTool, SelectMode, ShapeStyle,
};
use crate::types::{BedSettings, PlotStats, ToolpathSegment, VectorDocument, VectorQuality};
use crate::vectorizer::VectorizeSettings;

#[derive(Default)]
pub struct StudioFrameActions {
    pub paste_from_file: bool,
    pub export_svg: bool,
    pub chunks_updated: bool,
    pub chunks_finished_all: bool,
    pub objects_changed: bool,
}

/// Complete state for the unified dark-mode Ink Code Studio workspace:
/// - Paint raster artboard + smart editable PNG/JPG/SVG objects
/// - Always-visible docked & expandable Live Plotter Preview (SidePanel::right)
/// - Minecraft-style progressive chunk renderer + Pure B&W / Shades of B&W modes
pub struct StudioState {
    pub artboard: StudioArtboard,
    pub live_plotter_tex: LivePlotterTex,
    pub viewport: StudioViewport,
    pub chunk_renderer: ChunkRenderer,
    pub raster_streamer: RasterTileStreamer64,

    // Smart editable imported PNG/JPEG & SVG objects
    pub objects: Vec<StudioObject>,
    pub selected_object: Option<usize>,
    next_object_id: u64,

    // Ribbon & tool state
    pub ribbon_tab: PaintRibbonTab,
    pub tool: PaintTool,
    pub previous_tool: PaintTool,
    pub select_mode: SelectMode,
    pub transparent_selection: bool,
    pub brush_kind: BrushKind,
    pub shape: PaintShape,
    pub outline_style: ShapeStyle,
    pub fill_style: ShapeStyle,
    pub stroke_size: u32,
    pub active_color_slot: ActiveColorSlot,
    pub color1: Color32,
    pub color2: Color32,
    pub show_rulers: bool,
    pub show_gridlines: bool,
    pub grid_spacing_px: u32,
    pub show_vector_overlay: bool,
    pub show_status_bar: bool,
    pub show_plotter_preview: bool,
    pub preview_expanded: bool,
    pub preview_fullscreen: bool,
    pub preview_fs_zoom: f32,
    pub preview_fs_pan: egui::Vec2,
    pub preview_fs_show_settings: bool,

    // Live interactive overlays
    pub active_selection: Option<FloatingSelection>,
    pub clipboard_selection: Option<FloatingSelection>,
    pub active_shape: Option<ActiveShapeSession>,
    pub active_text: Option<TextBoxSession>,
    pub resize_skew_dialog: ResizeSkewDialog,
}

impl StudioState {
    pub fn new(bed: &BedSettings) -> Self {
        Self {
            artboard: StudioArtboard::from_bed(bed),
            live_plotter_tex: LivePlotterTex::default(),
            viewport: StudioViewport::default(),
            chunk_renderer: ChunkRenderer::new(),
            raster_streamer: RasterTileStreamer64::new(),
            objects: Vec::new(),
            selected_object: None,
            next_object_id: 1,
            ribbon_tab: PaintRibbonTab::Home,
            tool: PaintTool::Select,
            previous_tool: PaintTool::Select,
            select_mode: SelectMode::Rectangular,
            transparent_selection: false,
            brush_kind: BrushKind::Brush,
            shape: PaintShape::Oval,
            outline_style: ShapeStyle::Solid,
            fill_style: ShapeStyle::None,
            stroke_size: 1,
            active_color_slot: ActiveColorSlot::Color1,
            color1: Color32::BLACK,
            color2: Color32::WHITE,
            show_rulers: false,
            show_gridlines: false,
            grid_spacing_px: 16,
            show_vector_overlay: false,
            show_status_bar: true,
            show_plotter_preview: true,
            preview_expanded: false,
            preview_fullscreen: false,
            preview_fs_zoom: 1.0,
            preview_fs_pan: egui::Vec2::ZERO,
            preview_fs_show_settings: false,
            active_selection: None,
            clipboard_selection: None,
            active_shape: None,
            active_text: None,
            resize_skew_dialog: ResizeSkewDialog::default(),
        }
    }

    pub fn commit_all_overlays(&mut self) -> bool {
        let mut changed = false;
        if let Some(sel) = self.active_selection.take() {
            sel.commit_to_artboard(&mut self.artboard, self.transparent_selection, self.color2);
            changed = true;
        }
        if let Some(sh) = self.active_shape.take() {
            let id = self.next_object_id;
            self.next_object_id += 1;
            if let Some(obj) =
                StudioObject::from_shape_session(id, &sh, self.fill_style, self.stroke_size)
            {
                self.objects.push(obj);
                self.selected_object = Some(self.objects.len() - 1);
                self.live_plotter_tex.mark_dirty();
                changed = true;
            }
        }
        if let Some(tb) = self.active_text.take() {
            let id = self.next_object_id;
            self.next_object_id += 1;
            if let Some(obj) = StudioObject::from_text_session(id, &tb) {
                self.objects.push(obj);
                self.selected_object = Some(self.objects.len() - 1);
                self.live_plotter_tex.mark_dirty();
                changed = true;
            }
        }
        changed
    }

    /// Import a PNG/JPEG/BMP/WebP/GIF as a smart editable Image object and stream its 64 squares progressively!
    pub fn add_raster_object(&mut self, ctx: &Context, path: &Path) -> Result<String, String> {
        self.commit_all_overlays();
        let id = self.next_object_id;
        self.next_object_id += 1;
        let obj = StudioObject::from_raster_path(
            ctx,
            id,
            path,
            self.artboard.width_px,
            self.artboard.height_px,
        )?;
        let name = obj.name.clone();
        self.objects.push(obj);
        let new_idx = self.objects.len() - 1;
        self.selected_object = Some(new_idx);
        self.tool = PaintTool::Select;
        self.show_plotter_preview = true;
        self.enqueue_object_64(new_idx);
        Ok(name)
    }

    /// Queue all 64 squares (`8×8`) for a smart object (or re-parse SVG directly).
    pub fn enqueue_object_64(&mut self, idx: usize) {
        if let Some(obj) = self.objects.get_mut(idx) {
            if let Some((id, loaded, settings)) = obj.prepare_for_64_stream() {
                self.raster_streamer.enqueue_object(id, loaded, settings);
            } else {
                obj.revectorize_svg_only();
            }
        }
    }

    /// Combine pending 64-square progress rectangles from both the Paint artboard and streaming imported images!
    pub fn all_pending_rects(&self) -> (Vec<(f32, f32, f32, f32)>, usize) {
        let mut rects = self.chunk_renderer.pending_chunk_rects();
        let mut active_grids = usize::from(!rects.is_empty());

        for obj in &self.objects {
            let norm = self.raster_streamer.pending_normalized_rects(obj.id);
            if !norm.is_empty() {
                active_grids += 1;
                for (u0, v0, uw, vh) in norm {
                    rects.push((
                        obj.x + u0 * obj.width,
                        obj.y + v0 * obj.height,
                        uw * obj.width,
                        vh * obj.height,
                    ));
                }
            }
        }

        let total = active_grids.max(1) * TOTAL_GRID_SQUARES;
        (rects, total)
    }

    /// Import an SVG as a smart editable Vector object on the Studio canvas!
    pub fn add_svg_object(
        &mut self,
        path: &Path,
        quality: VectorQuality,
        pen_tip_mm: f64,
    ) -> Result<String, String> {
        self.commit_all_overlays();
        let id = self.next_object_id;
        self.next_object_id += 1;
        let obj = StudioObject::from_svg_path(
            id,
            path,
            quality,
            pen_tip_mm,
            self.artboard.width_px,
            self.artboard.height_px,
        )?;
        let name = obj.name.clone();
        self.objects.push(obj);
        self.selected_object = Some(self.objects.len() - 1);
        self.tool = PaintTool::Select;
        self.show_plotter_preview = true;
        self.live_plotter_tex.mark_dirty();
        Ok(name)
    }

    /// Import an `.nc` / `.ngc` / `.gcode` / `.tap` / `.cnc` file as an editable vector object in Studio!
    pub fn add_nc_object(
        &mut self,
        path: &Path,
        pen: &crate::types::PenSettings,
        bed: &BedSettings,
    ) -> Result<String, String> {
        self.commit_all_overlays();
        let id = self.next_object_id;
        self.next_object_id += 1;
        let obj = StudioObject::from_nc_path(
            id,
            path,
            pen,
            bed,
            self.artboard.width_px,
            self.artboard.height_px,
        )?;
        let name = obj.name.clone();
        self.objects.push(obj);
        self.selected_object = Some(self.objects.len() - 1);
        self.tool = PaintTool::Select;
        self.show_plotter_preview = true;
        self.live_plotter_tex.mark_dirty();
        Ok(name)
    }

    /// Combine the chunk-rendered Paint artboard + all visible smart Image/SVG objects into ONE VectorDocument!
    pub fn assemble_combined_vector_doc(&self, name: &str) -> VectorDocument {
        let mut doc = self.chunk_renderer.assemble_vector_doc(name);
        doc.source_width = self.artboard.width_px as f64;
        doc.source_height = self.artboard.height_px as f64;
        for obj in &self.objects {
            if obj.visible {
                doc.polylines.extend(obj.mapped_artboard_polylines());
            }
        }
        doc
    }

    pub fn trigger_chunk_sync(&mut self, vec_settings: &VectorizeSettings) {
        self.chunk_renderer
            .sync_artboard(&self.artboard, vec_settings, self.viewport.cursor_px);
    }

    pub fn poll_chunks(&mut self, ctx: &Context) -> (bool, bool) {
        let art_st = self.chunk_renderer.poll_results();
        let (touched_ids, finished_obj_ids) = self.raster_streamer.poll_results();

        if !touched_ids.is_empty() {
            for obj in &mut self.objects {
                if touched_ids.contains(&obj.id) && !finished_obj_ids.contains(&obj.id) {
                    if let crate::studio::objects::StudioObjectKind::RasterImage { loaded, .. } =
                        &obj.kind
                    {
                        obj.vector_doc = self.raster_streamer.assemble_doc(
                            obj.id,
                            &obj.name,
                            loaded.work_width,
                            loaded.work_height,
                        );
                    }
                }
            }
        }

        // Once an object's progressive tile stream settles, swap in ONE seamless full-image
        // vectorization pass so contours are not cut at 16×16 tile boundaries.
        let obj_finished_all = !finished_obj_ids.is_empty();
        if obj_finished_all {
            let mut any_finalized = false;
            for obj in &mut self.objects {
                if finished_obj_ids.contains(&obj.id) {
                    any_finalized |= obj.finalize_seamless_vectors();
                }
            }
            if any_finalized {
                self.live_plotter_tex.mark_dirty();
            }
        }

        let any_busy = self.chunk_renderer.is_busy() || self.raster_streamer.is_busy();
        let any_updated = art_st.updated_any || !touched_ids.is_empty();
        if any_updated {
            self.live_plotter_tex.mark_dirty();
        }
        if any_busy || any_updated {
            ctx.request_repaint();
        }
        let finished_all_now = (art_st.finished_all_now || obj_finished_all) && !any_busy;
        (any_updated, finished_all_now)
    }

    /// Ensure GPU-cached Live Plotter Texture is up-to-date (0 CPU work on idle/zoom/pan frames!).
    fn ensure_live_plotter_tex(&mut self, ctx: &Context) -> egui::TextureId {
        let aw = self.artboard.width_px;
        let ah = self.artboard.height_px;
        let chunk_ref = &self.chunk_renderer;
        let objs = &self.objects;
        self.live_plotter_tex.ensure_texture(ctx, aw, ah, |plot| {
            chunk_ref.for_each_polyline(|poly| {
                for wpair in poly.windows(2) {
                    plot(
                        wpair[0].x as f32,
                        wpair[0].y as f32,
                        wpair[1].x as f32,
                        wpair[1].y as f32,
                    );
                }
            });
            for obj in objs {
                obj.for_each_mapped_segment(|x0, y0, x1, y1| plot(x0, y0, x1, y1));
            }
        })
    }

    /// 1) Top Ribbon Bar (rendered inside `TopBottomPanel::top("studio_ribbon")`)
    pub fn draw_top_ribbon(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        vec_settings: &VectorizeSettings,
        actions: &mut StudioFrameActions,
    ) {
        let mut need_chunk_sync = false;

        // Keyboard shortcuts
        let typing_text = self.active_text.is_some();

        // Inkscape-style single-key tool shortcuts (when not typing in any text box)
        if !typing_text && !ctx.wants_keyboard_input() {
            ctx.input(|i| {
                if !i.modifiers.ctrl && !i.modifiers.alt {
                    if i.key_pressed(egui::Key::S) {
                        self.tool = PaintTool::Select;
                    } else if i.key_pressed(egui::Key::R) {
                        self.shape = PaintShape::Rectangle;
                        self.tool = PaintTool::Shape;
                    } else if i.key_pressed(egui::Key::E) {
                        self.shape = PaintShape::Oval;
                        self.tool = PaintTool::Shape;
                    } else if i.key_pressed(egui::Key::L) {
                        self.shape = PaintShape::Line;
                        self.tool = PaintTool::Shape;
                    } else if i.key_pressed(egui::Key::T) {
                        self.tool = PaintTool::Text;
                    } else if i.key_pressed(egui::Key::P) {
                        self.tool = PaintTool::Pencil;
                    }
                }
            });
        }
        let (undo_k, redo_k, cut_k, copy_k, paste_k, sel_all_k, del_k, enter_k, esc_k, ctrl_enter_k, resize_k) =
            ctx.input(|i| {
                let ctrl = i.modifiers.ctrl;
                (
                    !typing_text && ctrl && i.key_pressed(egui::Key::Z) && !i.modifiers.shift,
                    !typing_text
                        && ctrl
                        && (i.key_pressed(egui::Key::Y)
                            || (i.key_pressed(egui::Key::Z) && i.modifiers.shift)),
                    !typing_text && ctrl && i.key_pressed(egui::Key::X),
                    !typing_text && ctrl && i.key_pressed(egui::Key::C),
                    !typing_text && ctrl && i.key_pressed(egui::Key::V),
                    !typing_text && ctrl && i.key_pressed(egui::Key::A),
                    !typing_text && i.key_pressed(egui::Key::Delete),
                    !typing_text && i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                    typing_text && ctrl && i.key_pressed(egui::Key::Enter),
                    !typing_text && ctrl && i.key_pressed(egui::Key::W),
                )
            });

        if undo_k {
            self.active_selection = None;
            self.active_shape = None;
            if self.artboard.undo() {
                need_chunk_sync = true;
            } else if !self.objects.is_empty() {
                let removed = self.objects.pop().unwrap();
                self.raster_streamer.remove_object(removed.id);
                self.selected_object = None;
                actions.objects_changed = true;
            }
        }
        if redo_k && self.artboard.redo() {
            need_chunk_sync = true;
        }
        if enter_k && self.commit_all_overlays() {
            actions.objects_changed = true;
            need_chunk_sync = true;
        }
        if ctrl_enter_k {
            if let Some(tb) = self.active_text.take() {
                let id = self.next_object_id;
                self.next_object_id += 1;
                if let Some(obj) = StudioObject::from_text_session(id, &tb) {
                    self.objects.push(obj);
                    self.selected_object = Some(self.objects.len() - 1);
                    actions.objects_changed = true;
                }
            }
        }
        if esc_k {
            self.active_text = None;
            self.active_shape = None;
            self.selected_object = None;
            if self.active_selection.take().is_some() {
                self.artboard.undo();
                need_chunk_sync = true;
            }
        }
        if cut_k {
            if let Some(sel) = self.active_selection.take() {
                self.clipboard_selection = Some(sel);
                need_chunk_sync = true;
            }
        }
        if copy_k {
            if let Some(sel) = self.active_selection.as_ref() {
                self.clipboard_selection = Some(sel.clone());
            }
        }
        if paste_k {
            if let Some(mut pasted) = self.clipboard_selection.clone() {
                self.commit_all_overlays();
                pasted.x = (pasted.x + 12.0).min((self.artboard.width_px as f32 - 16.0).max(0.0));
                pasted.y = (pasted.y + 12.0).min((self.artboard.height_px as f32 - 16.0).max(0.0));
                self.active_selection = Some(pasted);
                self.tool = PaintTool::Select;
            }
        }
        if sel_all_k {
            self.commit_all_overlays();
            let (aw, ah) = (self.artboard.width_px, self.artboard.height_px);
            if let Some(sel) =
                FloatingSelection::lift_rect(&mut self.artboard, 0, 0, aw, ah, self.color2)
            {
                self.active_selection = Some(sel);
                self.tool = PaintTool::Select;
            }
        }
        if del_k {
            if self.active_selection.take().is_some() {
                need_chunk_sync = true;
            } else if let Some(idx) = self.selected_object.take() {
                if idx < self.objects.len() {
                    self.objects.remove(idx);
                    actions.objects_changed = true;
                }
            }
        }
        if resize_k {
            self.resize_skew_dialog
                .open_for(self.artboard.width_px, self.artboard.height_px);
        }

        let r_act = draw_paint_ribbon(
            ui,
            &mut self.ribbon_tab,
            &mut self.tool,
            &mut self.previous_tool,
            &mut self.select_mode,
            &mut self.transparent_selection,
            self.active_selection.is_some(),
            self.clipboard_selection.is_some(),
            &mut self.brush_kind,
            &mut self.shape,
            &mut self.outline_style,
            &mut self.fill_style,
            &mut self.stroke_size,
            &mut self.active_color_slot,
            &mut self.color1,
            &mut self.color2,
            self.artboard.can_undo(),
            self.artboard.can_redo(),
            &mut self.show_rulers,
            &mut self.show_gridlines,
            &mut self.show_status_bar,
            &mut self.show_plotter_preview,
            &mut self.preview_expanded,
            &mut self.active_text,
        );

        if r_act.undo {
            self.active_selection = None;
            self.active_shape = None;
            if self.artboard.undo() {
                need_chunk_sync = true;
            }
        }
        if r_act.redo && self.artboard.redo() {
            need_chunk_sync = true;
        }
        if r_act.clear_canvas {
            self.active_selection = None;
            self.active_shape = None;
            self.active_text = None;
            self.objects.clear();
            self.selected_object = None;
            self.artboard.clear_with(self.color2);
            need_chunk_sync = true;
            actions.objects_changed = true;
        }
        if r_act.paste_from_file {
            actions.paste_from_file = true;
        }
        if r_act.paste_clipboard {
            if let Some(mut pasted) = self.clipboard_selection.clone() {
                self.commit_all_overlays();
                pasted.x = 12.0;
                pasted.y = 12.0;
                self.active_selection = Some(pasted);
                self.tool = PaintTool::Select;
            }
        }
        if r_act.cut_selection {
            if let Some(sel) = self.active_selection.take() {
                self.clipboard_selection = Some(sel);
                need_chunk_sync = true;
            }
        }
        if r_act.copy_selection {
            if let Some(sel) = self.active_selection.as_ref() {
                self.clipboard_selection = Some(sel.clone());
            }
        }
        if r_act.select_all {
            self.commit_all_overlays();
            let (aw, ah) = (self.artboard.width_px, self.artboard.height_px);
            if let Some(sel) =
                FloatingSelection::lift_rect(&mut self.artboard, 0, 0, aw, ah, self.color2)
            {
                self.active_selection = Some(sel);
                self.tool = PaintTool::Select;
            }
        }
        if r_act.invert_selection {
            if let Some(sel) = self.active_selection.as_mut() {
                for px in sel.pixels.chunks_exact_mut(4) {
                    px[0] = 255 - px[0];
                    px[1] = 255 - px[1];
                    px[2] = 255 - px[2];
                }
            }
        }
        if r_act.delete_selection && self.active_selection.take().is_some() {
            need_chunk_sync = true;
        }
        if r_act.crop_selection {
            if let Some(sel) = self.active_selection.take() {
                let (x, y, w, h) = (
                    sel.x.round() as i32,
                    sel.y.round() as i32,
                    sel.width.round().max(16.0) as u32,
                    sel.height.round().max(16.0) as u32,
                );
                sel.commit_to_artboard(&mut self.artboard, self.transparent_selection, self.color2);
                self.artboard.crop(x, y, w, h, self.color2);
                self.viewport.initialized_fit = false;
                need_chunk_sync = true;
            }
        }
        if r_act.open_resize_skew {
            self.commit_all_overlays();
            self.resize_skew_dialog
                .open_for(self.artboard.width_px, self.artboard.height_px);
        }
        if r_act.rotate_90_cw {
            self.commit_all_overlays();
            self.artboard.rotate_90_cw();
            self.viewport.initialized_fit = false;
            need_chunk_sync = true;
        }
        if r_act.rotate_90_ccw {
            self.commit_all_overlays();
            self.artboard.rotate_90_ccw();
            self.viewport.initialized_fit = false;
            need_chunk_sync = true;
        }
        if r_act.rotate_180 {
            self.commit_all_overlays();
            self.artboard.rotate_180();
            need_chunk_sync = true;
        }
        if r_act.flip_v {
            self.commit_all_overlays();
            self.artboard.flip_vertical();
            need_chunk_sync = true;
        }
        if r_act.flip_h {
            self.commit_all_overlays();
            self.artboard.flip_horizontal();
            need_chunk_sync = true;
        }
        if r_act.zoom_in {
            self.viewport.zoom = (self.viewport.zoom * 1.25).clamp(0.125, 8.0);
        }
        if r_act.zoom_out {
            self.viewport.zoom = (self.viewport.zoom / 1.25).clamp(0.125, 8.0);
        }
        if r_act.zoom_100 {
            self.viewport.zoom = 1.0;
        }
        if r_act.fit_canvas {
            self.viewport.initialized_fit = false;
        }
        if r_act.sync_to_plotter {
            self.commit_all_overlays();
            self.chunk_renderer.invalidate_all();
            for i in 0..self.objects.len() {
                self.enqueue_object_64(i);
            }
            need_chunk_sync = true;
            actions.objects_changed = true;
        }
        if r_act.export_svg {
            actions.export_svg = true;
        }
        if r_act.commit_text {
            if let Some(tb) = self.active_text.take() {
                let id = self.next_object_id;
                self.next_object_id += 1;
                if let Some(obj) = StudioObject::from_text_session(id, &tb) {
                    self.objects.push(obj);
                    self.selected_object = Some(self.objects.len() - 1);
                    actions.objects_changed = true;
                }
            }
        }
        if r_act.cancel_text {
            self.active_text = None;
        }

        if actions.objects_changed {
            self.live_plotter_tex.mark_dirty();
        }
        if need_chunk_sync {
            self.trigger_chunk_sync(vec_settings);
        }
    }

    /// 2) Docked Right Panel (`SidePanel::right`): Live Plotter Preview + ALL Screen, Quality,
    ///    Conversion (Pure B&W / Shades / Spiral), and Selected Image/SVG Settings!
    #[allow(clippy::too_many_arguments)]
    pub fn draw_right_panel(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        bed: &BedSettings,
        _segments: &[ToolpathSegment],
        stats: &PlotStats,
        vec_settings: &mut VectorizeSettings,
        show_top_preview: bool,
        actions: &mut StudioFrameActions,
    ) {
        let mut need_chunk_sync = false;

        // A) Original / Source Reference Box pinned cleanly at the top (so the OG stays visible
        //    while all live plotter edits stream onto the big left canvas in 128 squares!)
        if show_top_preview {
            let (pending_rects, total_chunks) = self.all_pending_rects();
            let preview_h = if self.preview_expanded {
                (ui.available_height() * 0.42).clamp(210.0, 380.0)
            } else {
                (ui.available_height() * 0.28).clamp(150.0, 220.0)
            };
            draw_studio_original_reference(
                ctx,
                ui,
                &mut self.artboard,
                &self.objects,
                stats,
                pending_rects.len(),
                total_chunks,
                &mut self.preview_expanded,
                &mut self.preview_fullscreen,
                preview_h,
            );

            ui.separator();
        }

        // B) Scrollable Studio Settings Panel (Quality, Modes, Spiral, Screen/Canvas, Image/SVG Inspector)
        ScrollArea::vertical()
            .id_salt("studio_right_settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // --- 1. SINGLE UNIFIED QUALITY, VECTORIZE & SPIRAL SETTINGS ---
                // Edits the selected imported raster image directly (with zero duplicate panels!),
                // or edits the Canvas (and propagates to raster images) when none is selected.
                // Every change streams progressively across 64 squares (8x8) in the background!
                let selected_raster_idx = self.selected_object.filter(|&idx| {
                    idx < self.objects.len()
                        && matches!(
                            self.objects[idx].kind,
                            crate::studio::objects::StudioObjectKind::RasterImage { .. }
                        )
                });
                let sec_title = if let Some(idx) = selected_raster_idx {
                    format!("Quality, Vectorize & Spiral — {}", self.objects[idx].name)
                } else {
                    "Quality, Vectorize & Spiral".to_string()
                };

                egui::CollapsingHeader::new(
                    RichText::new(sec_title)
                        .strong()
                        .color(Color32::from_rgb(130, 195, 248)),
                )
                .id_salt("studio_sec_vec_quality")
                .default_open(true)
                .show(ui, |ui| {
                    if let Some(idx) = selected_raster_idx {
                        let mut changed = false;
                        if let crate::studio::objects::StudioObjectKind::RasterImage {
                            vec_settings: obj_vs,
                            ..
                        } = &mut self.objects[idx].kind
                        {
                            changed = draw_studio_vector_settings(ui, obj_vs);
                        }
                        if changed {
                            self.enqueue_object_64(idx);
                        }
                    } else {
                        let changed = draw_studio_vector_settings(ui, vec_settings);
                        if changed {
                            need_chunk_sync = true;
                            for i in 0..self.objects.len() {
                                if self.objects[i].set_global_settings(vec_settings) {
                                    self.enqueue_object_64(i);
                                }
                            }
                        }
                    }
                });

                ui.separator();

                // --- 2. IMPORTED IMAGES / SVGs & SELECTED OBJECT INSPECTOR ---
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Images & SVGs:")
                            .small()
                            .strong()
                            .color(Color32::from_rgb(185, 200, 218)),
                    );
                    for (i, obj) in self.objects.iter().enumerate() {
                        let is_sel = self.selected_object == Some(i);
                        let lbl = format!("[{}] {}", obj.badge(), obj.name);
                        if ui
                            .selectable_label(is_sel, RichText::new(lbl).small())
                            .clicked()
                        {
                            self.selected_object = if is_sel { None } else { Some(i) };
                            self.tool = PaintTool::Select;
                        }
                    }
                    if ui.small_button("+ Import").clicked() {
                        actions.paste_from_file = true;
                    }
                });

                if let Some(idx) = self.selected_object {
                    if idx < self.objects.len() {
                        ui.add_space(4.0);
                        let obj_act = draw_object_inspector(
                            ui,
                            &mut self.objects[idx],
                            self.artboard.width_px,
                            self.artboard.height_px,
                        );
                        if obj_act.revectorize_selected {
                            let is_direct_vector = !self.objects[idx].is_raster();
                            self.enqueue_object_64(idx);
                            if is_direct_vector {
                                actions.objects_changed = true;
                            }
                        }
                        if obj_act.geometry_changed {
                            actions.objects_changed = true;
                        }
                        if obj_act.flatten_selected {
                            let obj = self.objects.remove(idx);
                            self.raster_streamer.remove_object(obj.id);
                            obj.flatten_into_artboard(&mut self.artboard);
                            self.selected_object = None;
                            need_chunk_sync = true;
                            actions.objects_changed = true;
                        } else if obj_act.delete_selected {
                            let obj = self.objects.remove(idx);
                            self.raster_streamer.remove_object(obj.id);
                            self.selected_object = None;
                            actions.objects_changed = true;
                        }
                    }
                }

                ui.separator();

                // --- 3. SCREEN & CANVAS SETTINGS ---
                egui::CollapsingHeader::new(
                    RichText::new("Screen & Canvas Settings")
                        .strong()
                        .color(Color32::from_rgb(185, 200, 218)),
                )
                .id_salt("studio_sec_screen_settings")
                .default_open(true)
                .show(ui, |ui| {
                    // Display Overlays
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut self.show_vector_overlay, "Original Ghost")
                            .on_hover_text("Faintly show the original image/sketch underneath the live plotter lines");
                        ui.checkbox(&mut self.show_gridlines, "Gridlines")
                            .on_hover_text("Subtle faded negative-color gridlines");
                        ui.checkbox(&mut self.show_rulers, "Rulers");
                        ui.checkbox(&mut self.show_status_bar, "Status Bar");
                    });

                    if self.show_gridlines {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Grid Step:").small());
                            for step in [8u32, 16, 32, 64] {
                                ui.selectable_value(
                                    &mut self.grid_spacing_px,
                                    step,
                                    format!("{step}px"),
                                );
                            }
                        });
                    }

                    // Zoom Controls
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Zoom:").small());
                        if ui.small_button("-").clicked() {
                            self.viewport.zoom = (self.viewport.zoom / 1.25).clamp(0.125, 8.0);
                        }
                        ui.monospace(format!("{:.0}%", self.viewport.zoom * 100.0));
                        if ui.small_button("+").clicked() {
                            self.viewport.zoom = (self.viewport.zoom * 1.25).clamp(0.125, 8.0);
                        }
                        if ui.small_button("100%").clicked() {
                            self.viewport.zoom = 1.0;
                        }
                        if ui.small_button("Fit").clicked() {
                            self.viewport.initialized_fit = false;
                        }
                    });

                    ui.add_space(3.0);

                    // Canvas Size Presets & Actions
                    ui.label(
                        RichText::new(format!(
                            "Canvas: {}x{} px (Bed: {:.0}x{:.0} mm)",
                            self.artboard.width_px,
                            self.artboard.height_px,
                            bed.width_mm,
                            bed.height_mm
                        ))
                        .small()
                        .monospace()
                        .color(Color32::from_rgb(145, 165, 185)),
                    );

                    ui.horizontal_wrapped(|ui| {
                        let presets: [(&str, u32, u32); 4] = [
                            ("A4", 794, 1123),
                            ("A4 Wide", 1123, 794),
                            ("Square", 800, 800),
                            ("HD", 1200, 900),
                        ];
                        for (lbl, pw, ph) in presets {
                            if ui.small_button(lbl).clicked() {
                                self.commit_all_overlays();
                                self.artboard.resize_canvas(pw, ph, self.color2);
                                self.viewport.initialized_fit = false;
                                need_chunk_sync = true;
                            }
                        }
                        if ui.small_button("Match Bed").clicked() {
                            self.commit_all_overlays();
                            let bw = (bed.width_mm * 3.5).round().clamp(320.0, 1400.0) as u32;
                            let bh = (bed.height_mm * 3.5).round().clamp(320.0, 1400.0) as u32;
                            self.artboard.resize_canvas(bw, bh, self.color2);
                            self.viewport.initialized_fit = false;
                            need_chunk_sync = true;
                        }
                    });

                    ui.horizontal(|ui| {
                        if ui.small_button("Resize / Skew...").clicked() {
                            self.commit_all_overlays();
                            self.resize_skew_dialog
                                .open_for(self.artboard.width_px, self.artboard.height_px);
                        }
                        if ui.small_button("Clear Sheet").clicked() {
                            self.active_selection = None;
                            self.active_shape = None;
                            self.active_text = None;
                            for o in self.objects.drain(..) {
                                self.raster_streamer.remove_object(o.id);
                            }
                            self.selected_object = None;
                            self.artboard.clear_with(self.color2);
                            self.chunk_renderer.invalidate_all();
                            need_chunk_sync = true;
                            actions.objects_changed = true;
                        }
                    });
                });
            });

        if actions.objects_changed {
            self.live_plotter_tex.mark_dirty();
        }
        if need_chunk_sync {
            self.trigger_chunk_sync(vec_settings);
        }
    }

    /// 3) Center Paint Canvas + Studio Status Bar + Resize/Skew Dialog (rendered inside `CentralPanel`)
    pub fn draw_center_canvas(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        bed: &BedSettings,
        vec_settings: &VectorizeSettings,
        actions: &mut StudioFrameActions,
    ) {
        let mut need_chunk_sync = false;

        // Contextual hint strip for active Selection / Shape / Object
        if self.active_selection.is_some() || self.active_shape.is_some() {
            ui.horizontal(|ui| {
                let msg = if self.active_selection.is_some() {
                    "Selection: Drag to move | Corner to resize | Ctrl+X/C/V | Crop | Enter to stamp"
                } else if let Some(sh) = self.active_shape.as_ref() {
                    if sh.kind == PaintShape::Polygon && !sh.poly_closed {
                        "Polygon: Click vertices | Click start or double-click to close"
                    } else if sh.kind == PaintShape::Curve && sh.curve_stage < 3 {
                        "Curve: Drag or click Bend 1, then Bend 2"
                    } else {
                        "Shape: Drag to move | Corner to resize | Edit Outline/Fill/Colors live | Enter to stamp"
                    }
                } else {
                    ""
                };
                ui.label(RichText::new(msg).small().color(Color32::from_rgb(115, 195, 250)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Stamp (Enter)").clicked() && self.commit_all_overlays() {
                        need_chunk_sync = true;
                    }
                });
            });
        }

        let status_h = if self.show_status_bar { 25.0 } else { 0.0 };
        let body_h = (ui.available_height() - status_h).max(160.0);
        let avail_w = ui.available_width();

        let plotter_tex_id = self.ensure_live_plotter_tex(ctx);
        let (pending_rects, _) = self.all_pending_rects();

        ui.allocate_ui_with_layout(
            egui::vec2(avail_w, body_h),
            egui::Layout::left_to_right(egui::Align::Min),
            |ui| {
                // Inkscape-style Vertical Left Toolbox Rail (Cursor at top!)
                draw_inkscape_toolbox(
                    ui,
                    &mut self.tool,
                    &mut self.previous_tool,
                    &mut self.shape,
                );

                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), body_h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let ev = self.viewport.draw_canvas(
                            ctx,
                            ui,
                            &mut self.artboard,
                            &mut self.objects,
                            &mut self.selected_object,
                            self.tool,
                            self.select_mode,
                            self.transparent_selection,
                            self.brush_kind,
                            self.shape,
                            self.outline_style,
                            self.fill_style,
                            self.stroke_size,
                            &mut self.color1,
                            &mut self.color2,
                            self.show_rulers,
                            self.show_gridlines,
                            self.grid_spacing_px,
                            self.show_vector_overlay,
                            plotter_tex_id,
                            &pending_rects,
                            &mut self.active_selection,
                            &mut self.active_shape,
                            &mut self.active_text,
                        );
                        if ev.artboard_changed {
                            need_chunk_sync = true;
                        }
                        if ev.object_changed {
                            self.live_plotter_tex.mark_dirty();
                            actions.objects_changed = true;
                        }
                        if ev.return_to_previous_tool {
                            self.tool = self.previous_tool;
                        }
                    },
                );
            },
        );

        // Resize & Skew Modal Dialog
        if self.resize_skew_dialog.open {
            let mut apply_rs = false;
            let mut close_rs = false;
            egui::Window::new("Resize and Skew")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(RichText::new("Resize").strong());
                    ui.horizontal(|ui| {
                        ui.label("By:");
                        if ui
                            .radio_value(&mut self.resize_skew_dialog.by_percent, true, "Percentage")
                            .changed()
                        {
                            self.resize_skew_dialog.horiz = 100.0;
                            self.resize_skew_dialog.vert = 100.0;
                        }
                        if ui
                            .radio_value(&mut self.resize_skew_dialog.by_percent, false, "Pixels")
                            .changed()
                        {
                            self.resize_skew_dialog.horiz = self.resize_skew_dialog.orig_w as f32;
                            self.resize_skew_dialog.vert = self.resize_skew_dialog.orig_h as f32;
                        }
                    });
                    let suffix = if self.resize_skew_dialog.by_percent { "%" } else { " px" };
                    ui.horizontal(|ui| {
                        ui.label("Horizontal:");
                        let old_h = self.resize_skew_dialog.horiz;
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.resize_skew_dialog.horiz)
                                    .range(10.0..=2400.0)
                                    .suffix(suffix),
                            )
                            .changed()
                            && self.resize_skew_dialog.maintain_aspect
                            && old_h > 0.0
                        {
                            let ratio = self.resize_skew_dialog.horiz / old_h;
                            self.resize_skew_dialog.vert =
                                (self.resize_skew_dialog.vert * ratio).clamp(10.0, 2400.0);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Vertical:   ");
                        let old_v = self.resize_skew_dialog.vert;
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.resize_skew_dialog.vert)
                                    .range(10.0..=2400.0)
                                    .suffix(suffix),
                            )
                            .changed()
                            && self.resize_skew_dialog.maintain_aspect
                            && old_v > 0.0
                        {
                            let ratio = self.resize_skew_dialog.vert / old_v;
                            self.resize_skew_dialog.horiz =
                                (self.resize_skew_dialog.horiz * ratio).clamp(10.0, 2400.0);
                        }
                    });
                    ui.checkbox(
                        &mut self.resize_skew_dialog.maintain_aspect,
                        "Maintain aspect ratio",
                    );

                    ui.separator();
                    ui.label(RichText::new("Skew (Degrees)").strong());
                    ui.horizontal(|ui| {
                        ui.label("Horizontal:");
                        ui.add(
                            egui::DragValue::new(&mut self.resize_skew_dialog.skew_h)
                                .range(-75.0..=75.0)
                                .suffix("°"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Vertical:   ");
                        ui.add(
                            egui::DragValue::new(&mut self.resize_skew_dialog.skew_v)
                                .range(-75.0..=75.0)
                                .suffix("°"),
                        );
                    });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            apply_rs = true;
                            close_rs = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close_rs = true;
                        }
                    });
                });

            if apply_rs {
                let (nw, nh) = self.resize_skew_dialog.target_dimensions();
                self.artboard.resize_and_skew(
                    nw,
                    nh,
                    self.resize_skew_dialog.skew_h,
                    self.resize_skew_dialog.skew_v,
                    self.color2,
                );
                self.viewport.initialized_fit = false;
                need_chunk_sync = true;
            }
            if close_rs {
                self.resize_skew_dialog.open = false;
            }
        }

        // Studio Bottom Status Bar
        if self.show_status_bar {
            egui::Frame::new()
                .fill(Color32::from_rgb(20, 26, 33))
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(44, 56, 70)))
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let txt = Color32::from_rgb(195, 208, 222);
                        let muted = Color32::from_rgb(120, 136, 155);
                        if let Some((cx, cy)) = self.viewport.cursor_px {
                            ui.monospace(
                                RichText::new(format!("Pos: {cx}, {cy} px"))
                                    .size(11.0)
                                    .color(txt),
                            );
                        } else {
                            ui.monospace(RichText::new("Pos: --").size(11.0).color(muted));
                        }

                        ui.add_space(12.0);
                        ui.separator();
                        ui.monospace(
                            RichText::new(format!(
                                "Canvas: {}x{} px ({:.0}x{:.0} mm)",
                                self.artboard.width_px,
                                self.artboard.height_px,
                                bed.width_mm,
                                bed.height_mm
                            ))
                            .size(11.0)
                            .color(txt),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("+").on_hover_text("Zoom in").clicked() {
                                self.viewport.zoom = (self.viewport.zoom * 1.25).clamp(0.125, 8.0);
                            }
                            ui.add(
                                egui::Slider::new(&mut self.viewport.zoom, 0.125..=8.0)
                                    .logarithmic(true)
                                    .show_value(false),
                            );
                            if ui.small_button("-").on_hover_text("Zoom out").clicked() {
                                self.viewport.zoom = (self.viewport.zoom / 1.25).clamp(0.125, 8.0);
                            }
                            ui.monospace(
                                RichText::new(format!("{:.0}%", self.viewport.zoom * 100.0))
                                    .size(11.0)
                                    .color(txt),
                            );
                        });
                    });
                });
        }

        if actions.objects_changed {
            self.live_plotter_tex.mark_dirty();
        }
        if need_chunk_sync {
            self.trigger_chunk_sync(vec_settings);
        }

        let (updated, finished_all) = self.poll_chunks(ctx);
        actions.chunks_updated = updated;
        actions.chunks_finished_all = finished_all;
    }

    /// 4) Fullscreen Live Plotter Preview (GPU-cached 1-quad texture -> locked 144 FPS zoom & pan!)
    #[allow(clippy::too_many_arguments)]
    pub fn draw_fullscreen_preview(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        bed: &BedSettings,
        _segments: &[ToolpathSegment],
        stats: &PlotStats,
        actions: &mut StudioFrameActions,
    ) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.preview_fullscreen = false;
            return;
        }

        let plotter_tex_id = self.ensure_live_plotter_tex(ctx);
        let (pending_rects, total_chunks) = self.all_pending_rects();
        draw_fullscreen_plotter_preview(
            ui,
            bed,
            self.artboard.width_px,
            self.artboard.height_px,
            plotter_tex_id,
            stats,
            &pending_rects,
            total_chunks,
            &mut self.preview_fs_zoom,
            &mut self.preview_fs_pan,
            &mut self.preview_fs_show_settings,
            &mut self.preview_fullscreen,
        );

        let (updated, finished_all) = self.poll_chunks(ctx);
        actions.chunks_updated = updated;
        actions.chunks_finished_all = finished_all;
    }
}
