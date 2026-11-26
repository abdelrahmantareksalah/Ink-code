pub mod canvas;
pub mod icons;
pub mod left_panel;

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use egui::{
    Color32, ColorImage, Context, RichText, ScrollArea, TextEdit, TextureHandle, TextureOptions,
};

use crate::gcode::{
    generate_frame_commands, generate_gcode, parse_gcode, transform_vector_to_bed,
};
use crate::grbl::{GrblController, MachineStatus};
use crate::music::{generate_music_gcode, MusicSettings};
use crate::persistence::{load_state, save_state, PersistedState, PlotterProfile};
use crate::sketch::{shape_to_vector_doc, text_to_vector_doc, SketchFont};
use crate::svg_io::{export_svg_file, load_svg_file, vector_to_svg_string};
use crate::types::{
    BedSettings, PenMechanism, PenSettings, PlotStats, Point2, Polyline, ToolpathSegment,
    TransformSettings, VectorDocument,
};
use crate::ui::canvas::{BedCanvasState, CanvasTool, LayerCanvasInfo};
use crate::ui::icons::{icon_button, icon_button_colored, icon_tab, paint_icon, Icon};
use crate::ui::left_panel::{draw_left_panel, LeftTab, SketchState};
use crate::vectorizer::{
    vectorize_image, DetailPreset, LoadedRasterImage, VectorizeMode, VectorizeSettings,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CenterTab {
    Visualizer,
    GcodeEditor,
    VectorSvg,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayerKind {
    Image,
    Text { text: String, font: SketchFont },
    VectorShape,
}

impl LayerKind {
    pub fn badge(&self) -> &'static str {
        match self {
            LayerKind::Image => "IMAGE",
            LayerKind::Text { .. } => "TEXT",
            LayerKind::VectorShape => "SHAPE",
        }
    }
}

pub struct ImageLayer {
    pub id: u64,
    pub name: String,
    pub kind: LayerKind,
    pub visible: bool,
    pub raster_image: Option<LoadedRasterImage>,
    pub orig_preview_tex: Option<TextureHandle>,
    pub proc_preview_tex: Option<TextureHandle>,
    pub vec_settings: VectorizeSettings,
    pub vector_doc: VectorDocument,
    pub transform: TransformSettings,
    pub last_vectorize_ms: f64,
    pub bounds_min: Option<Point2>,
    pub bounds_max: Option<Point2>,
}

pub struct PlotterApp {
    // Hardware / GRBL
    grbl: GrblController,
    available_ports: Vec<String>,
    selected_port: String,
    baud_rate: u32,
    last_port_scan: Instant,
    console_input: String,
    console_history: Vec<String>,
    history_idx: Option<usize>,
    history_draft: String,
    jog_step_mm: f64,
    jog_feed: u32,
    last_known_mpos: [f64; 3],
    last_session_pos: Option<[f64; 3]>,

    // Multi-picture layers
    layers: Vec<ImageLayer>,
    selected_layer: usize,
    next_layer_id: u64,
    default_vec_settings: VectorizeSettings,
    empty_vector_doc: VectorDocument,
    svg_preview_text: String,

    // Plotter & G-Code state
    bed: BedSettings,
    transform: TransformSettings,
    pen: PenSettings,
    profiles: Vec<PlotterProfile>,
    active_profile: String,
    profile_name_input: String,
    gcode_text: String,
    gcode_dirty: bool,
    manual_gcode_mode: bool,
    segments: Vec<ToolpathSegment>,
    stats: PlotStats,
    loaded_file_label: String,

    // UI state
    left_tab: LeftTab,
    sketch: SketchState,
    music: MusicSettings,
    center_tab: CenterTab,
    canvas: BedCanvasState,
    status_toast: Option<(String, bool)>,
}

impl PlotterApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let saved = load_state();
        let ports = GrblController::list_ports();
        let selected_port = if !saved.last_port.is_empty() && ports.contains(&saved.last_port) {
            saved.last_port.clone()
        } else {
            ports.first().cloned().unwrap_or_default()
        };
        let last_session_pos = if saved.has_last_pos {
            Some(saved.last_mpos)
        } else {
            None
        };

        Self {
            grbl: GrblController::new(),
            available_ports: ports,
            selected_port,
            baud_rate: if saved.last_baud > 0 { saved.last_baud } else { 115200 },
            last_port_scan: Instant::now(),
            console_input: String::new(),
            console_history: saved.command_history,
            history_idx: None,
            history_draft: String::new(),
            jog_step_mm: 10.0,
            jog_feed: 2000,
            last_known_mpos: saved.last_mpos,
            last_session_pos,
            layers: Vec::new(),
            selected_layer: 0,
            next_layer_id: 1,
            default_vec_settings: VectorizeSettings::default(),
            empty_vector_doc: VectorDocument::default(),
            svg_preview_text: String::new(),
            bed: saved.bed,
            transform: saved.transform,
            pen: saved.pen,
            profiles: saved.profiles,
            active_profile: saved.active_profile.clone(),
            profile_name_input: saved.active_profile,
            gcode_text: String::new(),
            gcode_dirty: false,
            manual_gcode_mode: false,
            segments: Vec::new(),
            stats: PlotStats {
                in_bounds: true,
                ..Default::default()
            },
            loaded_file_label: "No file loaded".to_string(),
            left_tab: LeftTab::Control,
            sketch: SketchState::default(),
            music: MusicSettings::default(),
            center_tab: CenterTab::Visualizer,
            canvas: BedCanvasState::default(),
            status_toast: None,
        }
    }

    fn persist_now(&self) {
        let state = PersistedState {
            last_port: self.selected_port.clone(),
            last_baud: self.baud_rate,
            last_mpos: self.last_known_mpos,
            has_last_pos: true,
            active_profile: self.active_profile.clone(),
            bed: self.bed.clone(),
            transform: self.transform.clone(),
            pen: self.pen.clone(),
            command_history: self.console_history.clone(),
            profiles: self.profiles.clone(),
        };
        save_state(&state);
    }

    fn add_text_layer_at(&mut self, pos: Point2) {
        let txt = self.sketch.text_input.clone();
        let font = self.sketch.font;
        match text_to_vector_doc(&txt, font, 48.0, self.pen.pen_tip_mm) {
            Ok(doc) => {
                let id = self.next_layer_id;
                self.next_layer_id += 1;
                let name = doc.source_name.clone();
                let mut tr = self.transform.clone();
                tr.anchor_x = (pos.x * 10.0).round() / 10.0;
                tr.anchor_y = (pos.y * 10.0).round() / 10.0;
                tr.custom_width_mm = self.sketch.text_width_mm;
                tr.custom_height_mm = self.sketch.text_width_mm;
                tr.keep_aspect_ratio = true;
                tr.paper_preset = crate::types::PaperPreset::CustomFree;
                self.layers.push(ImageLayer {
                    id,
                    name: name.clone(),
                    kind: LayerKind::Text { text: txt, font },
                    visible: true,
                    raster_image: None,
                    orig_preview_tex: None,
                    proc_preview_tex: None,
                    vec_settings: self.default_vec_settings.clone(),
                    vector_doc: doc,
                    transform: tr,
                    last_vectorize_ms: 0.0,
                    bounds_min: None,
                    bounds_max: None,
                });
                self.selected_layer = self.layers.len() - 1;
                self.rebuild_gcode_from_vector(false);
                self.set_toast(format!("Added '{name}' to bed"), false);
            }
            Err(e) => self.set_toast(e, true),
        }
    }

    fn add_shape_layer_at(
        &mut self,
        shape: crate::sketch::SketchShape,
        pos: Point2,
        w: f64,
        h: f64,
    ) {
        let doc = shape_to_vector_doc(shape, w, h);
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        let name = doc.source_name.clone();
        let mut tr = self.transform.clone();
        tr.anchor_x = (pos.x * 10.0).round() / 10.0;
        tr.anchor_y = (pos.y * 10.0).round() / 10.0;
        tr.custom_width_mm = (w * 10.0).round() / 10.0;
        tr.custom_height_mm = (h * 10.0).round() / 10.0;
        tr.keep_aspect_ratio = false;
        tr.paper_preset = crate::types::PaperPreset::CustomFree;
        self.layers.push(ImageLayer {
            id,
            name: name.clone(),
            kind: LayerKind::VectorShape,
            visible: true,
            raster_image: None,
            orig_preview_tex: None,
            proc_preview_tex: None,
            vec_settings: self.default_vec_settings.clone(),
            vector_doc: doc,
            transform: tr,
            last_vectorize_ms: 0.0,
            bounds_min: None,
            bounds_max: None,
        });
        self.selected_layer = self.layers.len() - 1;
        self.rebuild_gcode_from_vector(false);
        self.set_toast(format!("Added shape '{name}' to bed"), false);
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_err: bool) {
        let m = msg.into();
        self.grbl.log_info(m.clone());
        self.status_toast = Some((m, is_err));
    }

    fn open_raster_image(&mut self, ctx: &Context) {
        let files = rfd::FileDialog::new()
            .set_title("Add Raster Image(s) (PNG / JPEG)")
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp", "gif"])
            .pick_files();

        if let Some(paths) = files {
            for path in paths {
                self.load_raster_path(ctx, path);
            }
        }
    }

    fn load_raster_path(&mut self, ctx: &Context, path: PathBuf) {
        let mut settings = self.default_vec_settings.clone();
        match LoadedRasterImage::load_from_path(&path, settings.max_working_dim) {
            Ok(loaded) => {
                let name = loaded.file_name.clone();
                let otsu = loaded.compute_otsu_threshold(&settings);
                settings.threshold = otsu;

                let id = self.next_layer_id;
                self.next_layer_id += 1;

                let orig_tex = rgba_to_texture(
                    ctx,
                    &format!("orig_preview_{id}"),
                    &loaded.preview_orig_rgba,
                );
                let mut tr = self.transform.clone();
                let offset = ((self.layers.len() % 5) as f64) * 12.0;
                tr.anchor_x = (self.bed.width_mm * 0.5 + offset).min(self.bed.width_mm - 20.0);
                tr.anchor_y = (self.bed.height_mm * 0.5 - offset).max(20.0);

                let layer = ImageLayer {
                    id,
                    name: name.clone(),
                    kind: LayerKind::Image,
                    visible: true,
                    raster_image: Some(loaded),
                    orig_preview_tex: Some(orig_tex),
                    proc_preview_tex: None,
                    vec_settings: settings,
                    vector_doc: VectorDocument::default(),
                    transform: tr,
                    last_vectorize_ms: 0.0,
                    bounds_min: None,
                    bounds_max: None,
                };

                self.layers.push(layer);
                self.selected_layer = self.layers.len() - 1;
                self.loaded_file_label = if self.layers.len() == 1 {
                    name.clone()
                } else {
                    format!("{} pictures", self.layers.len())
                };
                self.left_tab = LeftTab::Features;
                self.manual_gcode_mode = false;
                self.run_vectorize_and_build(ctx);
                self.set_toast(
                    format!(
                        "Added & vectorized '{}' (Auto Otsu threshold: {})",
                        name, otsu
                    ),
                    false,
                );
            }
            Err(e) => self.set_toast(e, true),
        }
    }

    fn run_vectorize_and_build(&mut self, ctx: &Context) {
        let idx = self.selected_layer;
        let Some(layer) = self.layers.get_mut(idx) else {
            return;
        };
        let Some(ref img) = layer.raster_image else {
            return;
        };
        let t0 = Instant::now();
        let proc_rgba = img.generate_processed_preview(&layer.vec_settings);
        layer.proc_preview_tex = Some(rgba_to_texture(
            ctx,
            &format!("proc_preview_{}", layer.id),
            &proc_rgba,
        ));

        let doc = vectorize_image(img, &layer.vec_settings);
        layer.last_vectorize_ms = t0.elapsed().as_secs_f64() * 1000.0;
        layer.vector_doc = doc;
        self.manual_gcode_mode = false;
        self.rebuild_gcode_from_vector(false);
    }

    fn open_svg_dialog(&mut self) {
        let files = rfd::FileDialog::new()
            .set_title("Add Vector SVG File(s)")
            .add_filter("SVG Vector", &["svg"])
            .pick_files();
        if let Some(paths) = files {
            for path in paths {
                self.load_svg_path(path);
            }
        }
    }

    fn load_svg_path(&mut self, path: PathBuf) {
        match load_svg_file(&path, self.pen.quality, self.pen.pen_tip_mm, false) {
            Ok(doc) => {
                let id = self.next_layer_id;
                self.next_layer_id += 1;
                let name = doc.source_name.clone();
                let count = doc.polylines.len();
                let mut tr = self.transform.clone();
                let offset = ((self.layers.len() % 5) as f64) * 12.0;
                tr.anchor_x = (self.bed.width_mm * 0.5 + offset).min(self.bed.width_mm - 20.0);
                tr.anchor_y = (self.bed.height_mm * 0.5 - offset).max(20.0);

                self.layers.push(ImageLayer {
                    id,
                    name: name.clone(),
                    kind: LayerKind::VectorShape,
                    visible: true,
                    raster_image: None,
                    orig_preview_tex: None,
                    proc_preview_tex: None,
                    vec_settings: self.default_vec_settings.clone(),
                    vector_doc: doc,
                    transform: tr,
                    last_vectorize_ms: 0.0,
                    bounds_min: None,
                    bounds_max: None,
                });
                self.selected_layer = self.layers.len() - 1;
                self.loaded_file_label = if self.layers.len() == 1 {
                    name.clone()
                } else {
                    format!("{} pictures", self.layers.len())
                };
                self.manual_gcode_mode = false;
                self.rebuild_gcode_from_vector(false);
                self.set_toast(format!("Added SVG '{name}' ({count} paths)"), false);
            }
            Err(e) => self.set_toast(e, true),
        }
    }

    fn open_gcode_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .set_title("Open G-Code File")
            .add_filter("G-Code", &["gcode", "nc", "gc", "ngc", "tap", "txt"])
            .pick_file();
        if let Some(path) = file {
            match fs::read_to_string(&path) {
                Ok(text) => {
                    self.loaded_file_label = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("job.gcode")
                        .to_string();
                    self.gcode_text = text;
                    self.manual_gcode_mode = true;
                    self.gcode_dirty = false;
                    let (segs, stats) = parse_gcode(&self.gcode_text, &self.pen, &self.bed);
                    self.segments = segs;
                    self.stats = stats;
                    self.set_toast(
                        format!("Loaded G-Code '{}'", self.loaded_file_label),
                        false,
                    );
                }
                Err(e) => self.set_toast(format!("Failed to open G-Code: {e}"), true),
            }
        }
    }

    fn export_svg_dialog(&mut self) {
        let doc = self.layers.get(self.selected_layer).map(|l| &l.vector_doc);
        let Some(doc) = doc.filter(|d| !d.is_empty()) else {
            self.set_toast("No vector paths to export.", true);
            return;
        };
        let default_name = format!(
            "{}.svg",
            self.layers[self.selected_layer]
                .name
                .rsplit_once('.')
                .map(|(stem, _)| stem)
                .unwrap_or("vectorized")
        );
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Vector SVG")
            .set_file_name(&default_name)
            .add_filter("SVG Vector", &["svg"])
            .save_file()
        {
            match export_svg_file(doc, &path, self.pen.pen_tip_mm.max(0.3)) {
                Ok(()) => self.set_toast(format!("Exported SVG to {}", path.display()), false),
                Err(e) => self.set_toast(e, true),
            }
        }
    }

    fn save_gcode_dialog(&mut self) {
        if self.gcode_text.trim().is_empty() {
            self.set_toast("No G-Code generated to save.", true);
            return;
        }
        let default_name = format!(
            "{}.gcode",
            self.loaded_file_label
                .rsplit_once('.')
                .map(|(stem, _)| stem)
                .unwrap_or("plotter_job")
        );
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Save Ink Code G-Code")
            .set_file_name(&default_name)
            .add_filter("G-Code", &["gcode", "nc"])
            .save_file()
        {
            match fs::write(&path, &self.gcode_text) {
                Ok(()) => self.set_toast(format!("Saved G-Code to {}", path.display()), false),
                Err(e) => self.set_toast(format!("Failed to save G-Code: {e}"), true),
            }
        }
    }

    fn rebuild_gcode_from_vector(&mut self, is_interacting: bool) {
        let mut combined_polylines: Vec<Polyline> = Vec::new();
        for layer in &mut self.layers {
            if layer.vector_doc.is_empty() {
                layer.bounds_min = None;
                layer.bounds_max = None;
                continue;
            }
            let polys = transform_vector_to_bed(
                &layer.vector_doc,
                &layer.transform,
                &self.pen,
                !is_interacting,
            );
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            let mut any = false;
            for poly in &polys {
                for pt in poly {
                    any = true;
                    min_x = min_x.min(pt.x);
                    min_y = min_y.min(pt.y);
                    max_x = max_x.max(pt.x);
                    max_y = max_y.max(pt.y);
                }
            }
            if any {
                layer.bounds_min = Some(Point2::new(min_x, min_y));
                layer.bounds_max = Some(Point2::new(max_x, max_y));
            } else {
                layer.bounds_min = None;
                layer.bounds_max = None;
            }
            if layer.visible {
                combined_polylines.extend(polys);
            }
        }

        if let Some(sel) = self.layers.get(self.selected_layer) {
            if !sel.vector_doc.is_empty() {
                self.svg_preview_text =
                    vector_to_svg_string(&sel.vector_doc, self.pen.pen_tip_mm.max(0.3));
            } else {
                self.svg_preview_text.clear();
            }
        } else {
            self.svg_preview_text.clear();
        }

        if combined_polylines.is_empty() {
            self.gcode_text.clear();
            self.segments.clear();
            self.stats = PlotStats {
                in_bounds: true,
                ..Default::default()
            };
            self.gcode_dirty = false;
            return;
        }

        let (gcode, segs, stats) = generate_gcode(&combined_polylines, &self.pen, &self.bed);
        self.gcode_text = gcode;
        self.segments = segs;
        self.stats = stats;
        self.gcode_dirty = false;
        self.manual_gcode_mode = false;
    }

    fn apply_edited_gcode(&mut self) {
        let (segs, stats) = parse_gcode(&self.gcode_text, &self.pen, &self.bed);
        self.segments = segs;
        self.stats = stats;
        self.gcode_dirty = false;
        self.manual_gcode_mode = true;
        self.set_toast("Applied edited G-Code to bed visualizer.", false);
    }

    fn send_pen_up(&self) {
        match self.pen.mechanism {
            PenMechanism::ServoPwm => self.grbl.send_line(self.pen.pen_up_cmd.clone()),
            PenMechanism::ZAxis => {
                self.grbl
                    .send_line(format!("G90 G0 Z{:.2}", self.pen.z_up_mm));
            }
            PenMechanism::CombinedServoAndZ => {
                self.grbl.send_batch(vec![
                    format!("G90 G0 Z{:.2}", self.pen.z_up_mm),
                    self.pen.pen_up_cmd.clone(),
                ]);
            }
        }
    }

    fn send_pen_down(&self) {
        match self.pen.mechanism {
            PenMechanism::ServoPwm => self.grbl.send_line(self.pen.pen_down_cmd.clone()),
            PenMechanism::ZAxis => {
                self.grbl.send_line(format!(
                    "G90 G1 Z{:.2} F{}",
                    self.pen.z_down_mm, self.pen.z_feed_rate
                ));
            }
            PenMechanism::CombinedServoAndZ => {
                self.grbl.send_batch(vec![
                    self.pen.pen_down_cmd.clone(),
                    format!("G90 G1 Z{:.2} F{}", self.pen.z_down_mm, self.pen.z_feed_rate),
                ]);
            }
        }
    }

    fn send_pen_tap(&self) {
        let mut cmds = Vec::new();
        match self.pen.mechanism {
            PenMechanism::ServoPwm => {
                cmds.push(self.pen.pen_down_cmd.clone());
                cmds.push("G4 P0.35".into());
                cmds.push(self.pen.pen_up_cmd.clone());
            }
            PenMechanism::ZAxis => {
                cmds.push(format!(
                    "G90 G1 Z{:.2} F{}",
                    self.pen.z_down_mm, self.pen.z_feed_rate
                ));
                cmds.push("G4 P0.35".into());
                cmds.push(format!("G90 G0 Z{:.2}", self.pen.z_up_mm));
            }
            PenMechanism::CombinedServoAndZ => {
                cmds.push(self.pen.pen_down_cmd.clone());
                cmds.push(format!(
                    "G90 G1 Z{:.2} F{}",
                    self.pen.z_down_mm, self.pen.z_feed_rate
                ));
                cmds.push("G4 P0.35".into());
                cmds.push(format!("G90 G0 Z{:.2}", self.pen.z_up_mm));
                cmds.push(self.pen.pen_up_cmd.clone());
            }
        }
        self.grbl.send_batch(cmds);
    }

    fn send_frame(&mut self) {
        if let Some(cmds) = generate_frame_commands(&self.stats, &self.pen) {
            self.grbl.send_batch(cmds);
            self.set_toast("Tracing job frame bounds (Pen UP)...", false);
        } else {
            self.set_toast("Load or generate a job before framing.", true);
        }
    }
}

impl eframe::App for PlotterApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_now();
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let grbl_state = self.grbl.snapshot();
        if grbl_state.connected {
            self.last_known_mpos = grbl_state.mpos;
        }
        if grbl_state.connected || grbl_state.streaming {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(1500));
        }

        // Auto-scan COM ports every 1.5s so USB devices plugged in after launch appear automatically
        if self.last_port_scan.elapsed() >= std::time::Duration::from_millis(1500) {
            self.last_port_scan = Instant::now();
            let new_ports = GrblController::list_ports();
            if new_ports != self.available_ports {
                let added: Option<String> = new_ports
                    .iter()
                    .find(|p| !self.available_ports.contains(p))
                    .cloned();
                self.available_ports = new_ports;
                if self.selected_port.is_empty() || !self.available_ports.contains(&self.selected_port) {
                    self.selected_port = added
                        .or_else(|| self.available_ports.first().cloned())
                        .unwrap_or_default();
                } else if let Some(new_p) = added {
                    if !grbl_state.connected {
                        self.selected_port = new_p;
                    }
                }
            }
        }

        // Support drag-and-drop of PNG/JPEG/SVG/G-code files onto the window!
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        for path in dropped {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            match ext.as_str() {
                "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" => {
                    self.load_raster_path(ctx, path);
                }
                "svg" => {
                    self.load_svg_path(path);
                }
                "gcode" | "nc" | "gc" | "ngc" => {
                    if let Ok(text) = fs::read_to_string(&path) {
                        self.loaded_file_label = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("job.gcode")
                            .to_string();
                        self.gcode_text = text;
                        self.manual_gcode_mode = true;
                        let (segs, stats) = parse_gcode(&self.gcode_text, &self.pen, &self.bed);
                        self.segments = segs;
                        self.stats = stats;
                    }
                }
                _ => {}
            }
        }

        // ============================================================
        // 1. TOP MENU BAR + LASERGRBL-STYLE CONNECTION & JOB TOOLBAR
        // ============================================================
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            // Menu Bar
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Open Image (PNG / JPEG)...").clicked() {
                        self.open_raster_image(ctx);
                        ui.close_menu();
                    }
                    if ui.button("Open Vector (SVG)...").clicked() {
                        self.open_svg_dialog();
                        ui.close_menu();
                    }
                    if ui.button("Open G-Code (.gcode / .nc)...").clicked() {
                        self.open_gcode_dialog();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Export Vector (.svg)...").clicked() {
                        self.export_svg_dialog();
                        ui.close_menu();
                    }
                    if ui.button("Save G-Code (.gcode)...").clicked() {
                        self.save_gcode_dialog();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Exit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("Grbl", |ui| {
                    if ui.button("Scan COM Ports").clicked() {
                        self.available_ports = GrblController::list_ports();
                        if !self.available_ports.contains(&self.selected_port) {
                            self.selected_port = self.available_ports.first().cloned().unwrap_or_default();
                        }
                        ui.close_menu();
                    }
                    if ui.button("Home ($H)").clicked() {
                        self.grbl.send_line("$H");
                        ui.close_menu();
                    }
                    if ui.button("Unlock ($X)").clicked() {
                        self.grbl.send_line("$X");
                        ui.close_menu();
                    }
                    if ui.button("Read GRBL Settings ($$)").clicked() {
                        self.grbl.send_line("$$");
                        ui.close_menu();
                    }
                    if ui.button("Soft Reset (Ctrl-X)").clicked() {
                        self.grbl.soft_reset();
                        ui.close_menu();
                    }
                });

                ui.menu_button("Pen", |ui| {
                    if ui.button("Pen UP").clicked() {
                        self.send_pen_up();
                        ui.close_menu();
                    }
                    if ui.button("Pen DOWN").clicked() {
                        self.send_pen_down();
                        ui.close_menu();
                    }
                    if ui.button("Pen Tap Test").clicked() {
                        self.send_pen_tap();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Frame Job Bounds").clicked() {
                        self.send_frame();
                        ui.close_menu();
                    }
                });

                ui.menu_button("View", |ui| {
                    if ui.button("Fit Bed to Window").clicked() {
                        self.canvas.initialized_fit = false;
                        ui.close_menu();
                    }
                    ui.checkbox(&mut self.canvas.show_travel_moves, "Show Rapid Travel (G0)");
                    ui.checkbox(&mut self.canvas.show_grid, "Show Millimeter Grid");
                    ui.checkbox(&mut self.canvas.show_handles, "Show Transform Handles");
                });
            });

            ui.separator();

            // LaserGRBL-inspired Toolbar Row
            ui.horizontal_wrapped(|ui| {
                // Serial Port selector
                ui.label(RichText::new("COM:").strong());
                egui::ComboBox::from_id_salt("toolbar_com_port")
                    .selected_text(if self.selected_port.is_empty() {
                        "No Ports"
                    } else {
                        &self.selected_port
                    })
                    .width(88.0)
                    .show_ui(ui, |ui| {
                        for p in &self.available_ports {
                            ui.selectable_value(&mut self.selected_port, p.clone(), p);
                        }
                    });

                if icon_button(ui, Icon::Refresh, "")
                    .on_hover_text("Scan Serial Ports")
                    .clicked()
                {
                    self.available_ports = GrblController::list_ports();
                    if !self.available_ports.contains(&self.selected_port) {
                        self.selected_port = self.available_ports.first().cloned().unwrap_or_default();
                    }
                }

                egui::ComboBox::from_id_salt("toolbar_baud")
                    .selected_text(format!("{}", self.baud_rate))
                    .width(74.0)
                    .show_ui(ui, |ui| {
                        for &b in &[115200u32, 250000, 57600, 38400, 9600] {
                            ui.selectable_value(&mut self.baud_rate, b, format!("{b}"));
                        }
                    });

                if grbl_state.connected {
                    if icon_button_colored(
                        ui,
                        Icon::Plug,
                        "Disconnect",
                        Some(Color32::from_rgb(185, 55, 50)),
                        Some(Color32::WHITE),
                    )
                    .clicked()
                    {
                        self.grbl.disconnect();
                    }
                } else if ui
                    .add_enabled_ui(!self.selected_port.is_empty(), |ui| {
                        icon_button_colored(
                            ui,
                            Icon::Plug,
                            "Connect",
                            Some(Color32::from_rgb(35, 145, 85)),
                            Some(Color32::WHITE),
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.grbl.connect(self.selected_port.clone(), self.baud_rate);
                }

                ui.separator();

                // File workflow buttons: PNG/JPEG -> Vector -> G-Code
                if icon_button(ui, Icon::Image, "Open PNG/JPG").clicked() {
                    self.open_raster_image(ctx);
                }
                if icon_button(ui, Icon::PenNib, "Open SVG").clicked() {
                    self.open_svg_dialog();
                }
                if icon_button(ui, Icon::Save, "Export SVG").clicked() {
                    self.export_svg_dialog();
                }
                if icon_button(ui, Icon::Save, "Save G-Code").clicked() {
                    self.save_gcode_dialog();
                }

                ui.separator();

                // LaserGRBL-style Job Execution Bar
                let can_start =
                    grbl_state.connected && !grbl_state.streaming && !self.gcode_text.trim().is_empty() && self.stats.in_bounds;
                if ui
                    .add_enabled_ui(can_start, |ui| {
                        icon_button_colored(
                            ui,
                            Icon::Play,
                            "Plot",
                            Some(Color32::from_rgb(38, 155, 92)),
                            Some(Color32::WHITE),
                        )
                    })
                    .inner
                    .on_hover_text("Stream G-Code to GRBL Plotter")
                    .clicked()
                {
                    self.grbl.start_stream(&self.gcode_text);
                }

                if grbl_state.paused {
                    if icon_button_colored(
                        ui,
                        Icon::Play,
                        "Resume",
                        Some(Color32::from_rgb(41, 128, 185)),
                        Some(Color32::WHITE),
                    )
                    .clicked()
                    {
                        self.grbl.cycle_resume();
                    }
                } else if ui
                    .add_enabled_ui(grbl_state.connected, |ui| icon_button(ui, Icon::Pause, "Hold"))
                    .inner
                    .on_hover_text("GRBL Feed Hold (!)")
                    .clicked()
                {
                    self.grbl.feed_hold();
                }

                if ui
                    .add_enabled_ui(grbl_state.connected, |ui| {
                        icon_button_colored(
                            ui,
                            Icon::Stop,
                            "Stop",
                            Some(Color32::from_rgb(175, 52, 48)),
                            Some(Color32::WHITE),
                        )
                    })
                    .inner
                    .on_hover_text("Abort job & Soft Reset GRBL")
                    .clicked()
                {
                    self.grbl.soft_reset();
                }

                if ui
                    .add_enabled_ui(grbl_state.connected && !self.segments.is_empty(), |ui| {
                        icon_button(ui, Icon::Frame, "Frame")
                    })
                    .inner
                    .on_hover_text("Trace bounding box with Pen UP")
                    .clicked()
                {
                    self.send_frame();
                }
            });
        });

        // ============================================================
        // 2. BOTTOM STATUS BAR (LaserGRBL Style)
        // ============================================================
        egui::TopBottomPanel::bottom("bottom_status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let status_color = match grbl_state.status {
                    MachineStatus::Idle => Color32::from_rgb(46, 204, 113),
                    MachineStatus::Run | MachineStatus::Jog => Color32::from_rgb(52, 152, 219),
                    MachineStatus::Hold => Color32::from_rgb(241, 196, 15),
                    MachineStatus::Alarm => Color32::from_rgb(231, 76, 60),
                    _ => Color32::from_rgb(150, 160, 170),
                };
                ui.label(
                    RichText::new(format!("● {}", grbl_state.status.label()))
                        .strong()
                        .color(status_color),
                );
                ui.separator();
                ui.label(&self.loaded_file_label);
                ui.separator();

                let (dw, dh) = self.stats.dimensions_mm();
                ui.monospace(format!("{dw:.1}×{dh:.1} mm"));
                ui.separator();

                if !self.segments.is_empty() {
                    if self.stats.in_bounds {
                        let (irec, _) = ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
                        paint_icon(ui, irec, Icon::Check, Color32::from_rgb(46, 204, 113));
                        ui.label(
                            RichText::new("IN BOUNDS")
                                .strong()
                                .color(Color32::from_rgb(46, 204, 113)),
                        );
                    } else {
                        let (irec, _) = ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
                        paint_icon(ui, irec, Icon::Warning, Color32::from_rgb(231, 76, 60));
                        ui.label(
                            RichText::new("OUT OF BOUNDS")
                                .strong()
                                .color(Color32::from_rgb(231, 76, 60)),
                        );
                    }
                    ui.separator();
                    ui.monospace(format!(
                        "Paths: {} | Draw: {:.0}mm | Travel: {:.0}mm | Est: {}",
                        self.stats.path_count,
                        self.stats.draw_distance_mm,
                        self.stats.travel_distance_mm,
                        self.stats.formatted_time()
                    ));
                }

                if grbl_state.streaming && grbl_state.stream_total > 0 {
                    ui.separator();
                    let frac = grbl_state.stream_sent as f32 / grbl_state.stream_total as f32;
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .desired_width(140.0)
                            .text(format!(
                                "{}/{}",
                                grbl_state.stream_sent, grbl_state.stream_total
                            )),
                    );
                }

                if let Some((msg, is_err)) = &self.status_toast {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let col = if *is_err {
                            Color32::from_rgb(245, 110, 100)
                        } else {
                            Color32::from_rgb(150, 195, 235)
                        };
                        ui.label(RichText::new(msg).small().color(col));
                    });
                }
            });
        });

        // ============================================================
        // 3. LEFT PANEL (SOLIDWORKS-STYLE SINGLE-SIDE PROPERTY MANAGER + PICTURES)
        // ============================================================
        egui::SidePanel::left("left_control_panel")
            .default_width(355.0)
            .min_width(320.0)
            .max_width(480.0)
            .resizable(true)
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt("left_panel_main_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let actions = if let Some(layer) = self.layers.get_mut(self.selected_layer) {
                            draw_left_panel(
                                ui,
                                &mut self.left_tab,
                                &self.grbl,
                                &grbl_state,
                                &mut self.console_input,
                                &mut self.console_history,
                                &mut self.history_idx,
                                &mut self.history_draft,
                                self.last_session_pos,
                                &mut self.jog_step_mm,
                                &mut self.jog_feed,
                                &layer.raster_image,
                                &layer.orig_preview_tex,
                                &layer.proc_preview_tex,
                                &mut layer.vec_settings,
                                &layer.vector_doc,
                                layer.last_vectorize_ms,
                                &mut self.bed,
                                &mut layer.transform,
                                &mut self.pen,
                                &self.profiles,
                                &mut self.active_profile,
                                &mut self.profile_name_input,
                                &mut self.sketch,
                                &mut self.music,
                            )
                        } else {
                            draw_left_panel(
                                ui,
                                &mut self.left_tab,
                                &self.grbl,
                                &grbl_state,
                                &mut self.console_input,
                                &mut self.console_history,
                                &mut self.history_idx,
                                &mut self.history_draft,
                                self.last_session_pos,
                                &mut self.jog_step_mm,
                                &mut self.jog_feed,
                                &None,
                                &None,
                                &None,
                                &mut self.default_vec_settings,
                                &self.empty_vector_doc,
                                0.0,
                                &mut self.bed,
                                &mut self.transform,
                                &mut self.pen,
                                &self.profiles,
                                &mut self.active_profile,
                                &mut self.profile_name_input,
                                &mut self.sketch,
                                &mut self.music,
                            )
                        };

                        if actions.open_image_dialog {
                            self.open_raster_image(ctx);
                        }
                        if actions.open_svg_dialog {
                            self.open_svg_dialog();
                        }
                        if actions.export_svg_dialog {
                            self.export_svg_dialog();
                        }
                        if actions.auto_otsu {
                            if let Some(layer) = self.layers.get_mut(self.selected_layer) {
                                if let Some(ref img) = layer.raster_image {
                                    layer.vec_settings.threshold =
                                        img.compute_otsu_threshold(&layer.vec_settings);
                                }
                            }
                            self.run_vectorize_and_build(ctx);
                        }
                        if actions.revectorize_now {
                            self.run_vectorize_and_build(ctx);
                        }
                        if actions.center_on_bed {
                            let cx = (self.bed.width_mm * 0.5 * 10.0).round() / 10.0;
                            let cy = (self.bed.height_mm * 0.5 * 10.0).round() / 10.0;
                            if let Some(layer) = self.layers.get_mut(self.selected_layer) {
                                layer.transform.anchor_x = cx;
                                layer.transform.anchor_y = cy;
                            } else {
                                self.transform.anchor_x = cx;
                                self.transform.anchor_y = cy;
                            }
                            self.rebuild_gcode_from_vector(false);
                        }
                        if actions.fit_bed_view {
                            self.canvas.initialized_fit = false;
                        }
                        if actions.rebuild_gcode_now {
                            self.rebuild_gcode_from_vector(false);
                        }
                        if actions.send_pen_up {
                            self.send_pen_up();
                        }
                        if actions.send_pen_down {
                            self.send_pen_down();
                        }
                        if actions.send_pen_tap {
                            self.send_pen_tap();
                        }
                        if actions.send_frame {
                            self.send_frame();
                        }
                        if actions.restore_last_pos {
                            if let Some(pos) = self.last_session_pos {
                                self.grbl.send_line(format!(
                                    "G92 X{:.3} Y{:.3} Z{:.3}",
                                    pos[0], pos[1], pos[2]
                                ));
                                self.last_session_pos = None;
                                self.set_toast("Restored last session position (G92).", false);
                            }
                        }
                        if actions.dismiss_last_pos {
                            self.last_session_pos = None;
                        }
                        if let Some(name) = actions.load_profile {
                            if let Some(p) = self.profiles.iter().find(|p| p.name == name).cloned() {
                                self.bed = p.bed;
                                self.transform = p.transform.clone();
                                if let Some(layer) = self.layers.get_mut(self.selected_layer) {
                                    layer.transform = p.transform;
                                }
                                self.pen = p.pen;
                                self.active_profile = name.clone();
                                self.canvas.initialized_fit = false;
                                self.rebuild_gcode_from_vector(false);
                                self.persist_now();
                                self.set_toast(format!("Loaded profile '{name}'"), false);
                            }
                        }
                        if let Some(name) = actions.save_profile {
                            let tr = self
                                .layers
                                .get(self.selected_layer)
                                .map(|l| l.transform.clone())
                                .unwrap_or_else(|| self.transform.clone());
                            let prof = PlotterProfile {
                                name: name.clone(),
                                bed: self.bed.clone(),
                                transform: tr,
                                pen: self.pen.clone(),
                            };
                            if let Some(existing) =
                                self.profiles.iter_mut().find(|p| p.name == name)
                            {
                                *existing = prof;
                            } else {
                                self.profiles.push(prof);
                            }
                            self.active_profile = name.clone();
                            self.persist_now();
                            self.set_toast(format!("Saved profile '{name}'"), false);
                        }
                        if let Some(name) = actions.delete_profile {
                            self.profiles.retain(|p| p.name != name);
                            if self.active_profile == name {
                                self.active_profile.clear();
                            }
                            self.persist_now();
                            self.set_toast(format!("Deleted profile '{name}'"), false);
                        }
                        if actions.add_sketch_text {
                            let pos = Point2::new(self.bed.width_mm * 0.5, self.bed.height_mm * 0.5);
                            self.add_text_layer_at(pos);
                        }
                        if actions.add_sketch_shape {
                            let pos = Point2::new(self.bed.width_mm * 0.5, self.bed.height_mm * 0.5);
                            self.add_shape_layer_at(
                                self.sketch.shape,
                                pos,
                                self.sketch.shape_width_mm,
                                self.sketch.shape_height_mm,
                            );
                        }
                        if actions.play_music {
                            let pen_up = match self.pen.mechanism {
                                PenMechanism::ZAxis => format!("G90 G0 Z{:.2}", self.pen.z_up_mm),
                                _ => self.pen.pen_up_cmd.clone(),
                            };
                            let cmds = generate_music_gcode(&self.music, &pen_up);
                            self.grbl.send_batch(cmds);
                            self.set_toast(
                                format!(
                                    "Singing! (bounded to {:.0} cm up/down)",
                                    self.music.max_travel_mm / 10.0
                                ),
                                false,
                            );
                        }
                        if actions.load_music_to_editor {
                            let pen_up = match self.pen.mechanism {
                                PenMechanism::ZAxis => format!("G90 G0 Z{:.2}", self.pen.z_up_mm),
                                _ => self.pen.pen_up_cmd.clone(),
                            };
                            let cmds = generate_music_gcode(&self.music, &pen_up);
                            self.gcode_text = cmds.join("\n");
                            self.gcode_dirty = false;
                            self.manual_gcode_mode = true;
                            self.center_tab = CenterTab::GcodeEditor;
                            self.set_toast("Loaded stepper music G-code into editor.", false);
                        }
                        if actions.load_music_txt {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_title("Load Music Notes (.txt)")
                                .add_filter("Text Notes", &["txt"])
                                .pick_file()
                            {
                                match fs::read_to_string(&path) {
                                    Ok(contents) => {
                                        self.music.notes_text = contents;
                                        self.set_toast(
                                            format!("Loaded notes from {}", path.display()),
                                            false,
                                        );
                                    }
                                    Err(e) => {
                                        self.set_toast(format!("Failed to read notes: {e}"), true)
                                    }
                                }
                            }
                        }

                        // Directly underneath Features or Sketch content: Pictures / Layers list
                        if matches!(self.left_tab, LeftTab::Features | LeftTab::Sketch) {
                            ui.add_space(6.0);
                            egui::Frame::group(ui.style())
                                .fill(Color32::from_rgb(18, 24, 31))
                                .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (irec, _) = ui.allocate_exact_size(
                                    egui::vec2(15.0, 15.0),
                                    egui::Sense::hover(),
                                );
                                paint_icon(
                                    ui,
                                    irec,
                                    Icon::Layers,
                                    Color32::from_rgb(130, 195, 255),
                                );
                                ui.label(
                                    RichText::new(format!("Pictures ({})", self.layers.len()))
                                        .strong(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add_enabled(
                                                !self.layers.is_empty(),
                                                egui::Button::new("Clear"),
                                            )
                                            .clicked()
                                        {
                                            self.layers.clear();
                                            self.selected_layer = 0;
                                            self.loaded_file_label = "No file loaded".to_string();
                                            self.rebuild_gcode_from_vector(false);
                                        }
                                        if icon_button(ui, Icon::PenNib, "SVG").clicked() {
                                            self.open_svg_dialog();
                                        }
                                        if icon_button(ui, Icon::Plus, "Add").clicked() {
                                            self.open_raster_image(ctx);
                                        }
                                    },
                                );
                            });

                            let mut delete_idx: Option<usize> = None;
                            let mut select_idx: Option<usize> = None;
                            let mut rebuild_needed = false;

                            if self.layers.is_empty() {
                                ui.label(
                                    RichText::new("No pictures yet — click '+ Add' or drop PNG/JPG/SVG onto the bed.")
                                        .small()
                                        .color(Color32::from_rgb(145, 160, 178)),
                                );
                            } else {
                                ScrollArea::vertical()
                                    .id_salt("feature_tree_scroll")
                                    .max_height(105.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        for (idx, layer) in self.layers.iter_mut().enumerate() {
                                            let is_sel = idx == self.selected_layer;
                                            let row_fill = if is_sel {
                                                Color32::from_rgb(32, 52, 74)
                                            } else {
                                                Color32::from_rgb(22, 28, 36)
                                            };
                                            let row_stroke = if is_sel {
                                                egui::Stroke::new(
                                                    1.2_f32,
                                                    Color32::from_rgb(241, 196, 15),
                                                )
                                            } else {
                                                egui::Stroke::new(
                                                    1.0_f32,
                                                    Color32::from_rgb(40, 50, 62),
                                                )
                                            };
                                            egui::Frame::new()
                                                .fill(row_fill)
                                                .stroke(row_stroke)
                                                .corner_radius(4.0)
                                                .inner_margin(egui::Margin::symmetric(6, 3))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        if ui.checkbox(&mut layer.visible, "").changed() {
                                                            rebuild_needed = true;
                                                        }
                                                        if let Some(tex) = layer
                                                            .proc_preview_tex
                                                            .as_ref()
                                                            .or(layer.orig_preview_tex.as_ref())
                                                        {
                                                            if ui
                                                                .add(
                                                                    egui::Image::new((
                                                                        tex.id(),
                                                                        egui::vec2(22.0, 22.0),
                                                                    ))
                                                                    .sense(egui::Sense::click()),
                                                                )
                                                                .clicked()
                                                            {
                                                                select_idx = Some(idx);
                                                            }
                                                        }
                                                        ui.label(
                                                            RichText::new(layer.kind.badge())
                                                                .small()
                                                                .color(Color32::from_rgb(120, 190, 240)),
                                                        );
                                                        let lbl = ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&layer.name)
                                                                    .small()
                                                                    .strong()
                                                                    .color(if is_sel {
                                                                        Color32::WHITE
                                                                    } else {
                                                                        Color32::from_rgb(195, 208, 222)
                                                                    }),
                                                            )
                                                            .sense(egui::Sense::click()),
                                                        );
                                                        if lbl.clicked() {
                                                            select_idx = Some(idx);
                                                        }
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                if icon_button(ui, Icon::Trash, "")
                                                                    .on_hover_text("Delete item")
                                                                    .clicked()
                                                                {
                                                                    delete_idx = Some(idx);
                                                                }
                                                                ui.label(
                                                                    RichText::new(format!(
                                                                        "({:.0},{:.0}) {:.0}°",
                                                                        layer.transform.anchor_x,
                                                                        layer.transform.anchor_y,
                                                                        layer.transform.rotation_deg
                                                                    ))
                                                                    .small()
                                                                    .color(Color32::from_rgb(
                                                                        135, 155, 175,
                                                                    )),
                                                                );
                                                            },
                                                        );
                                                    });
                                                });
                                        }
                                    });
                            }

                            if let Some(idx) = select_idx {
                                self.selected_layer = idx;
                                if let Some(sel) = self.layers.get(idx) {
                                    if !sel.vector_doc.is_empty() {
                                        self.svg_preview_text = vector_to_svg_string(
                                            &sel.vector_doc,
                                            self.pen.pen_tip_mm.max(0.3),
                                        );
                                    }
                                }
                            }
                            if let Some(idx) = delete_idx {
                                let removed = self.layers.remove(idx);
                                if self.selected_layer >= self.layers.len()
                                    && !self.layers.is_empty()
                                {
                                    self.selected_layer = self.layers.len() - 1;
                                }
                                self.loaded_file_label = match self.layers.len() {
                                    0 => "No file loaded".to_string(),
                                    1 => self.layers[0].name.clone(),
                                    n => format!("{n} pictures"),
                                };
                                self.set_toast(format!("Removed '{}'", removed.name), false);
                                rebuild_needed = true;
                            }
                            if rebuild_needed {
                                self.rebuild_gcode_from_vector(false);
                            }

                            if let Some(layer) = self.layers.get_mut(self.selected_layer) {
                                ui.add_space(3.0);
                                let mut tr_dirty = false;
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("X:").small().strong());
                                    tr_dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut layer.transform.anchor_x)
                                                .speed(1.0)
                                                .suffix("mm"),
                                        )
                                        .changed();
                                    ui.label(RichText::new("Y:").small().strong());
                                    tr_dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut layer.transform.anchor_y)
                                                .speed(1.0)
                                                .suffix("mm"),
                                        )
                                        .changed();
                                    ui.label(RichText::new("Angle:").small().strong());
                                    tr_dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut layer.transform.rotation_deg)
                                                .range(0.0..=360.0)
                                                .speed(1.0)
                                                .suffix("°"),
                                        )
                                        .changed();
                                });
                                if tr_dirty {
                                    self.rebuild_gcode_from_vector(false);
                                }
                            }
                        });
                        }
                    });
            });

        // ============================================================
        // 4. CENTER / RIGHT PANEL: VISUALIZER | G-CODE EDITOR | SVG VIEW
        // ============================================================
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                icon_tab(
                    ui,
                    &mut self.center_tab,
                    CenterTab::Visualizer,
                    Icon::Target,
                    "Bed & Toolpath Visualizer",
                );
                let gcode_label = if self.gcode_dirty {
                    "G-Code Editor *"
                } else {
                    "G-Code Editor"
                };
                icon_tab(
                    ui,
                    &mut self.center_tab,
                    CenterTab::GcodeEditor,
                    Icon::Code,
                    gcode_label,
                );
                icon_tab(
                    ui,
                    &mut self.center_tab,
                    CenterTab::VectorSvg,
                    Icon::PenNib,
                    "Vector (SVG)",
                );
            });
            ui.separator();

            match self.center_tab {
                CenterTab::Visualizer => {
                    let live_pos = if grbl_state.connected {
                        Some(grbl_state.mpos)
                    } else {
                        None
                    };
                    let layer_infos: Vec<LayerCanvasInfo> = self
                        .layers
                        .iter()
                        .enumerate()
                        .filter_map(|(idx, l)| {
                            Some(LayerCanvasInfo {
                                name: l.name.clone(),
                                bounds_min: l.bounds_min?,
                                bounds_max: l.bounds_max?,
                                anchor: Point2::new(l.transform.anchor_x, l.transform.anchor_y),
                                selected: idx == self.selected_layer,
                                visible: l.visible,
                            })
                        })
                        .collect();
                    let can_edit = !self.layers.is_empty() && !self.manual_gcode_mode;
                    let active_tool = if self.left_tab == LeftTab::Sketch {
                        self.sketch.tool
                    } else {
                        CanvasTool::Select
                    };

                    let mut ctx_rebuild = false;
                    let mut ctx_revectorize = false;
                    let mut ctx_delete_selected = false;
                    let mut ctx_retext: Option<(String, SketchFont)> = None;
                    let sel_idx_for_ctx = self.selected_layer;
                    let bed_cx = self.bed.width_mm * 0.5;
                    let bed_cy = self.bed.height_mm * 0.5;

                    let res = {
                        let layers_ref = &mut self.layers;
                        let fallback_tr = &mut self.transform;
                        let selected_layer_ptr = if sel_idx_for_ctx < layers_ref.len() {
                            Some(&mut layers_ref[sel_idx_for_ctx] as *mut ImageLayer)
                        } else {
                            None
                        };
                        let active_transform = if let Some(ptr) = selected_layer_ptr {
                            unsafe { &mut (*ptr).transform }
                        } else {
                            fallback_tr
                        };

                        self.canvas.draw(
                            ui,
                            &self.bed,
                            active_transform,
                            &self.segments,
                            &self.stats,
                            &layer_infos,
                            live_pos,
                            can_edit,
                            active_tool,
                            |ui| {
                                let Some(ptr) = selected_layer_ptr else {
                                    ui.label("Right-click any picture, text, or shape on the bed to edit it.");
                                    return;
                                };
                                let layer = unsafe { &mut *ptr };
                                ui.label(
                                    RichText::new(format!("[{}] {}", layer.kind.badge(), layer.name))
                                        .strong()
                                        .color(Color32::from_rgb(241, 196, 15)),
                                );
                                ui.separator();

                                // Common Transform Controls
                                ui.horizontal(|ui| {
                                    ui.label("X:");
                                    ctx_rebuild |= ui
                                        .add(egui::DragValue::new(&mut layer.transform.anchor_x).speed(1.0).suffix("mm"))
                                        .changed();
                                    ui.label("Y:");
                                    ctx_rebuild |= ui
                                        .add(egui::DragValue::new(&mut layer.transform.anchor_y).speed(1.0).suffix("mm"))
                                        .changed();
                                    ui.label("Angle:");
                                    ctx_rebuild |= ui
                                        .add(egui::DragValue::new(&mut layer.transform.rotation_deg).range(0.0..=360.0).speed(1.0).suffix("°"))
                                        .changed();
                                });
                                ui.horizontal(|ui| {
                                    ui.label("W:");
                                    ctx_rebuild |= ui
                                        .add(egui::DragValue::new(&mut layer.transform.custom_width_mm).range(1.0..=2000.0).speed(1.0).suffix("mm"))
                                        .changed();
                                    ui.label("H:");
                                    ctx_rebuild |= ui
                                        .add(egui::DragValue::new(&mut layer.transform.custom_height_mm).range(1.0..=2000.0).speed(1.0).suffix("mm"))
                                        .changed();
                                });
                                ui.horizontal(|ui| {
                                    ctx_rebuild |= ui.checkbox(&mut layer.transform.keep_aspect_ratio, "Lock Aspect").changed();
                                    ctx_rebuild |= ui.checkbox(&mut layer.transform.mirror_h, "Flip H").changed();
                                    ctx_rebuild |= ui.checkbox(&mut layer.transform.mirror_v, "Flip V").changed();
                                });

                                ui.separator();

                                // Classifier-Specific Editor
                                match &mut layer.kind {
                                    LayerKind::Image => {
                                        ui.label(RichText::new("Image Vector Settings").small().strong());
                                        egui::ComboBox::from_id_salt("ctx_vec_mode")
                                            .selected_text(layer.vec_settings.mode.label())
                                            .show_ui(ui, |ui| {
                                                for m in VectorizeMode::ALL {
                                                    if ui.selectable_value(&mut layer.vec_settings.mode, m, m.label()).changed() {
                                                        ctx_revectorize = true;
                                                    }
                                                }
                                            });
                                        ui.horizontal(|ui| {
                                            let active_p = layer.vec_settings.matching_preset();
                                            for p in DetailPreset::ALL {
                                                if ui.selectable_label(active_p == Some(p), p.label()).clicked() {
                                                    layer.vec_settings.apply_preset(p);
                                                    ctx_revectorize = true;
                                                }
                                            }
                                        });
                                        ctx_revectorize |= ui.add(egui::Slider::new(&mut layer.vec_settings.threshold, 1..=254).text("Threshold")).changed();
                                        ctx_revectorize |= ui.add(egui::Slider::new(&mut layer.vec_settings.brightness, -100..=100).text("Brightness")).changed();
                                        ctx_revectorize |= ui.add(egui::Slider::new(&mut layer.vec_settings.contrast, 0.2..=3.0).text("Contrast")).changed();
                                        ctx_revectorize |= ui.add(egui::Slider::new(&mut layer.vec_settings.blur_radius, 0..=4).text("Blur")).changed();
                                        ctx_revectorize |= ui.checkbox(&mut layer.vec_settings.invert, "Invert").changed();
                                    }
                                    LayerKind::Text { text, font } => {
                                        ui.label(RichText::new("Text Block Settings").small().strong());
                                        let mut changed_text = ui.text_edit_multiline(text).changed();
                                        egui::ComboBox::from_id_salt("ctx_text_font")
                                            .selected_text(font.label())
                                            .show_ui(ui, |ui| {
                                                for f in SketchFont::ALL {
                                                    if ui.selectable_value(font, f, f.label()).changed() {
                                                        changed_text = true;
                                                    }
                                                }
                                            });
                                        if changed_text {
                                            ctx_retext = Some((text.clone(), *font));
                                        }
                                    }
                                    LayerKind::VectorShape => {
                                        ui.label(RichText::new("Shape / Sketch").small().strong());
                                    }
                                }

                                ui.separator();
                                ui.horizontal(|ui| {
                                    if ui.button("Center on Bed").clicked() {
                                        layer.transform.anchor_x = bed_cx;
                                        layer.transform.anchor_y = bed_cy;
                                        ctx_rebuild = true;
                                        ui.close_menu();
                                    }
                                    ctx_rebuild |= ui.checkbox(&mut layer.visible, "Visible").changed();
                                    if ui.button("Delete").clicked() {
                                        ctx_delete_selected = true;
                                        ui.close_menu();
                                    }
                                });
                            },
                        )
                    };

                    if let Some((new_txt, new_font)) = ctx_retext {
                        if let Ok(new_doc) = text_to_vector_doc(&new_txt, new_font, 48.0, self.pen.pen_tip_mm) {
                            if let Some(layer) = self.layers.get_mut(self.selected_layer) {
                                layer.name = new_doc.source_name.clone();
                                layer.vector_doc = new_doc;
                            }
                            ctx_rebuild = true;
                        }
                    }
                    if ctx_delete_selected && self.selected_layer < self.layers.len() {
                        self.layers.remove(self.selected_layer);
                        if self.selected_layer >= self.layers.len() && !self.layers.is_empty() {
                            self.selected_layer = self.layers.len() - 1;
                        }
                        ctx_rebuild = true;
                    }
                    if ctx_revectorize {
                        self.run_vectorize_and_build(ctx);
                    } else if ctx_rebuild {
                        self.rebuild_gcode_from_vector(false);
                    }

                    if let Some(erase_idx) = res.erase_layer_index {
                        if erase_idx < self.layers.len() {
                            let removed = self.layers.remove(erase_idx);
                            if self.selected_layer >= self.layers.len() && !self.layers.is_empty() {
                                self.selected_layer = self.layers.len() - 1;
                            }
                            self.set_toast(format!("Erased '{}'", removed.name), false);
                            self.rebuild_gcode_from_vector(false);
                        }
                    }
                    if let Some(pos_mm) = res.place_text_at_mm {
                        self.add_text_layer_at(pos_mm);
                        self.sketch.tool = CanvasTool::Select;
                    }
                    if let Some((shape, center_mm, w, h)) = res.finished_shape {
                        self.add_shape_layer_at(shape, center_mm, w, h);
                    }
                    if let Some(stroke) = res.finished_free_stroke {
                        let mut min_x = f64::INFINITY;
                        let mut min_y = f64::INFINITY;
                        let mut max_x = f64::NEG_INFINITY;
                        let mut max_y = f64::NEG_INFINITY;
                        for pt in &stroke {
                            min_x = min_x.min(pt.x);
                            min_y = min_y.min(pt.y);
                            max_x = max_x.max(pt.x);
                            max_y = max_y.max(pt.y);
                        }
                        let w = (max_x - min_x).max(1.0);
                        let h = (max_y - min_y).max(1.0);
                        let norm_poly: Polyline = stroke
                            .into_iter()
                            .map(|pt| Point2::new(pt.x - min_x, max_y - pt.y))
                            .collect();
                        let doc = VectorDocument {
                            polylines: vec![norm_poly],
                            source_width: w,
                            source_height: h,
                            source_name: format!("Sketch #{}", self.next_layer_id),
                            y_down: true,
                        };
                        let id = self.next_layer_id;
                        self.next_layer_id += 1;
                        let name = doc.source_name.clone();
                        let mut tr = self.transform.clone();
                        tr.anchor_x = (min_x + max_x) * 0.5;
                        tr.anchor_y = (min_y + max_y) * 0.5;
                        tr.custom_width_mm = w;
                        tr.custom_height_mm = h;
                        tr.keep_aspect_ratio = false;
                        tr.paper_preset = crate::types::PaperPreset::CustomFree;
                        self.layers.push(ImageLayer {
                            id,
                            name,
                            kind: LayerKind::VectorShape,
                            visible: true,
                            raster_image: None,
                            orig_preview_tex: None,
                            proc_preview_tex: None,
                            vec_settings: self.default_vec_settings.clone(),
                            vector_doc: doc,
                            transform: tr,
                            last_vectorize_ms: 0.0,
                            bounds_min: None,
                            bounds_max: None,
                        });
                        self.selected_layer = self.layers.len() - 1;
                        self.rebuild_gcode_from_vector(false);
                    }
                    if let Some(new_sel) = res.selected_layer_index {
                        if new_sel < self.layers.len() {
                            self.selected_layer = new_sel;
                        }
                    }
                    if res.transform_changed {
                        self.rebuild_gcode_from_vector(res.is_interacting);
                    } else if res.interaction_finished {
                        self.rebuild_gcode_from_vector(false);
                    }
                }
                CenterTab::GcodeEditor => {
                    ui.horizontal(|ui| {
                        let line_count = self.gcode_text.lines().count();
                        ui.label(RichText::new(format!("{line_count} lines")).monospace());
                        ui.separator();
                        if ui
                            .add_enabled_ui(!self.gcode_text.trim().is_empty(), |ui| {
                                icon_button(ui, Icon::Check, "Apply G-Code to Preview")
                            })
                            .inner
                            .clicked()
                        {
                            self.apply_edited_gcode();
                        }
                        if ui
                            .add_enabled_ui(!self.layers.is_empty(), |ui| {
                                icon_button(ui, Icon::Refresh, "Regenerate from Vector")
                            })
                            .inner
                            .clicked()
                        {
                            self.rebuild_gcode_from_vector(false);
                        }
                        if icon_button(ui, Icon::Save, "Save .gcode").clicked() {
                            self.save_gcode_dialog();
                        }
                        if icon_button(ui, Icon::Copy, "Copy").clicked() {
                            ui.ctx().copy_text(self.gcode_text.clone());
                            self.set_toast("Copied G-Code to clipboard.", false);
                        }
                    });
                    ui.add_space(4.0);

                    ScrollArea::both()
                        .id_salt("gcode_editor_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let resp = ui.add_sized(
                                ui.available_size(),
                                TextEdit::multiline(&mut self.gcode_text)
                                    .code_editor()
                                    .desired_width(f32::INFINITY),
                            );
                            if resp.changed() {
                                self.gcode_dirty = true;
                            }
                        });
                }
                CenterTab::VectorSvg => {
                    let (src_name, poly_count, pt_count, has_doc) =
                        if let Some(d) = self.layers.get(self.selected_layer).map(|l| &l.vector_doc) {
                            (
                                if d.source_name.is_empty() {
                                    "None".to_string()
                                } else {
                                    d.source_name.clone()
                                },
                                d.polylines.len(),
                                d.point_count(),
                                !d.is_empty(),
                            )
                        } else {
                            ("None".to_string(), 0, 0, false)
                        };
                    ui.horizontal(|ui| {
                        ui.monospace(format!(
                            "Source: {src_name} | {poly_count} paths | {pt_count} points"
                        ));
                        ui.separator();
                        if ui
                            .add_enabled_ui(has_doc, |ui| {
                                icon_button(ui, Icon::Save, "Export .svg")
                            })
                            .inner
                            .clicked()
                        {
                            self.export_svg_dialog();
                        }
                        if ui
                            .add_enabled_ui(has_doc, |ui| {
                                icon_button(ui, Icon::Gear, "Convert Vector → G-Code")
                            })
                            .inner
                            .clicked()
                        {
                            self.rebuild_gcode_from_vector(false);
                            self.center_tab = CenterTab::Visualizer;
                        }
                    });
                    ui.add_space(4.0);

                    ScrollArea::both()
                        .id_salt("svg_xml_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let mut read_only_text = if self.svg_preview_text.len() > 200_000 {
                                format!(
                                    "{}\n\n<!-- Truncated preview ({} bytes total). Use 'Export .svg' to save the complete SVG file. -->",
                                    &self.svg_preview_text[..200_000],
                                    self.svg_preview_text.len()
                                )
                            } else {
                                self.svg_preview_text.clone()
                            };
                            ui.add_sized(
                                ui.available_size(),
                                TextEdit::multiline(&mut read_only_text)
                                    .code_editor()
                                    .desired_width(f32::INFINITY),
                            );
                        });
                }
            }
        });
    }
}

fn rgba_to_texture(ctx: &Context, name: &str, img: &image::RgbaImage) -> TextureHandle {
    let size = [img.width() as usize, img.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    ctx.load_texture(name, color_image, TextureOptions::LINEAR)
}
