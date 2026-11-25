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
use crate::svg_io::{export_svg_file, load_svg_file, vector_to_svg_string};
use crate::types::{
    BedSettings, PenMechanism, PenSettings, PlotStats, ToolpathSegment, TransformSettings,
    VectorDocument,
};
use crate::ui::canvas::BedCanvasState;
use crate::ui::icons::{icon_button, icon_button_colored, icon_tab, paint_icon, Icon};
use crate::ui::left_panel::{draw_left_panel, LeftTab};
use crate::vectorizer::{vectorize_image, LoadedRasterImage, VectorizeSettings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CenterTab {
    Visualizer,
    GcodeEditor,
    VectorSvg,
}

pub struct PlotterApp {
    // Hardware / GRBL
    grbl: GrblController,
    available_ports: Vec<String>,
    selected_port: String,
    baud_rate: u32,
    console_input: String,
    jog_step_mm: f64,
    jog_feed: u32,

    // Raster -> Vector state
    raster_image: Option<LoadedRasterImage>,
    orig_preview_tex: Option<TextureHandle>,
    proc_preview_tex: Option<TextureHandle>,
    vec_settings: VectorizeSettings,
    last_vectorize_ms: f64,

    // Intermediate Vector & SVG representation
    vector_doc: VectorDocument,
    svg_preview_text: String,

    // Plotter & G-Code state
    bed: BedSettings,
    transform: TransformSettings,
    pen: PenSettings,
    gcode_text: String,
    gcode_dirty: bool,
    manual_gcode_mode: bool,
    segments: Vec<ToolpathSegment>,
    stats: PlotStats,
    loaded_file_label: String,

    // UI state
    left_tab: LeftTab,
    center_tab: CenterTab,
    canvas: BedCanvasState,
    status_toast: Option<(String, bool)>,
}

impl PlotterApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let ports = GrblController::list_ports();
        let selected_port = ports.first().cloned().unwrap_or_default();

        Self {
            grbl: GrblController::new(),
            available_ports: ports,
            selected_port,
            baud_rate: 115200,
            console_input: String::new(),
            jog_step_mm: 10.0,
            jog_feed: 2000,
            raster_image: None,
            orig_preview_tex: None,
            proc_preview_tex: None,
            vec_settings: VectorizeSettings::default(),
            last_vectorize_ms: 0.0,
            vector_doc: VectorDocument::default(),
            svg_preview_text: String::new(),
            bed: BedSettings::default(),
            transform: TransformSettings::default(),
            pen: PenSettings::default(),
            gcode_text: String::new(),
            gcode_dirty: false,
            manual_gcode_mode: false,
            segments: Vec::new(),
            stats: PlotStats {
                in_bounds: true,
                ..Default::default()
            },
            loaded_file_label: "No file loaded".to_string(),
            left_tab: LeftTab::GrblControl,
            center_tab: CenterTab::Visualizer,
            canvas: BedCanvasState::default(),
            status_toast: None,
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_err: bool) {
        let m = msg.into();
        self.grbl.log_info(m.clone());
        self.status_toast = Some((m, is_err));
    }

    fn open_raster_image(&mut self, ctx: &Context) {
        let file = rfd::FileDialog::new()
            .set_title("Open Raster Image (PNG / JPEG)")
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp", "gif"])
            .pick_file();

        if let Some(path) = file {
            self.load_raster_path(ctx, path);
        }
    }

    fn load_raster_path(&mut self, ctx: &Context, path: PathBuf) {
        match LoadedRasterImage::load_from_path(&path, self.vec_settings.max_working_dim) {
            Ok(loaded) => {
                self.loaded_file_label = loaded.file_name.clone();
                let otsu = loaded.compute_otsu_threshold(&self.vec_settings);
                self.vec_settings.threshold = otsu;

                self.orig_preview_tex = Some(rgba_to_texture(
                    ctx,
                    "orig_preview",
                    &loaded.preview_orig_rgba,
                ));
                self.raster_image = Some(loaded);
                self.left_tab = LeftTab::ImageToVector;
                self.manual_gcode_mode = false;
                self.run_vectorize_and_build(ctx);
                self.set_toast(
                    format!(
                        "Loaded & vectorized '{}' (Auto Otsu threshold: {})",
                        self.loaded_file_label, self.vec_settings.threshold
                    ),
                    false,
                );
            }
            Err(e) => self.set_toast(e, true),
        }
    }

    fn run_vectorize_and_build(&mut self, ctx: &Context) {
        let Some(ref img) = self.raster_image else {
            return;
        };
        let t0 = Instant::now();
        let proc_rgba = img.generate_processed_preview(&self.vec_settings);
        self.proc_preview_tex = Some(rgba_to_texture(ctx, "proc_preview", &proc_rgba));

        let doc = vectorize_image(img, &self.vec_settings);
        self.last_vectorize_ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.svg_preview_text = vector_to_svg_string(&doc, self.pen.pen_tip_mm.max(0.3));
        self.vector_doc = doc;
        self.manual_gcode_mode = false;
        self.rebuild_gcode_from_vector(false);
    }

    fn open_svg_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .set_title("Open Vector SVG File")
            .add_filter("SVG Vector", &["svg"])
            .pick_file();
        if let Some(path) = file {
            match load_svg_file(&path, self.pen.quality, self.pen.pen_tip_mm, false) {
                Ok(doc) => {
                    self.loaded_file_label = doc.source_name.clone();
                    self.svg_preview_text = vector_to_svg_string(&doc, self.pen.pen_tip_mm.max(0.3));
                    self.vector_doc = doc;
                    self.manual_gcode_mode = false;
                    self.rebuild_gcode_from_vector(false);
                    self.set_toast(
                        format!(
                            "Loaded SVG '{}' ({} paths)",
                            self.loaded_file_label,
                            self.vector_doc.polylines.len()
                        ),
                        false,
                    );
                }
                Err(e) => self.set_toast(e, true),
            }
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
        if self.vector_doc.is_empty() {
            self.set_toast("No vector paths to export.", true);
            return;
        }
        let default_name = format!(
            "{}.svg",
            self.loaded_file_label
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
            match export_svg_file(&self.vector_doc, &path, self.pen.pen_tip_mm.max(0.3)) {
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
        if self.vector_doc.is_empty() {
            return;
        }
        let polylines = transform_vector_to_bed(
            &self.vector_doc,
            &self.transform,
            &self.pen,
            !is_interacting,
        );
        let (gcode, segs, stats) = generate_gcode(&polylines, &self.pen, &self.bed);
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
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let grbl_state = self.grbl.snapshot();
        if grbl_state.connected || grbl_state.streaming {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }

        // Support drag-and-drop of PNG/JPEG/SVG/G-code files onto the window!
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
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
                    if let Ok(doc) = load_svg_file(&path, self.pen.quality, self.pen.pen_tip_mm, false) {
                        self.loaded_file_label = doc.source_name.clone();
                        self.svg_preview_text = vector_to_svg_string(&doc, self.pen.pen_tip_mm.max(0.3));
                        self.vector_doc = doc;
                        self.rebuild_gcode_from_vector(false);
                    }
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
        // 3. LEFT PANEL: GRBL CONTROL / IMAGE -> VECTOR / PLOTTER LAYOUT
        // ============================================================
        egui::SidePanel::left("left_control_panel")
            .default_width(355.0)
            .min_width(310.0)
            .max_width(470.0)
            .resizable(true)
            .show(ctx, |ui| {
                let actions = draw_left_panel(
                    ui,
                    &mut self.left_tab,
                    &self.grbl,
                    &grbl_state,
                    &mut self.console_input,
                    &mut self.jog_step_mm,
                    &mut self.jog_feed,
                    &self.raster_image,
                    &self.orig_preview_tex,
                    &self.proc_preview_tex,
                    &mut self.vec_settings,
                    &self.vector_doc,
                    self.last_vectorize_ms,
                    &mut self.bed,
                    &mut self.transform,
                    &mut self.pen,
                );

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
                    if let Some(ref img) = self.raster_image {
                        self.vec_settings.threshold = img.compute_otsu_threshold(&self.vec_settings);
                        self.run_vectorize_and_build(ctx);
                    }
                }
                if actions.revectorize_now {
                    self.run_vectorize_and_build(ctx);
                }
                if actions.center_on_bed {
                    self.transform.anchor_x = (self.bed.width_mm * 0.5 * 10.0).round() / 10.0;
                    self.transform.anchor_y = (self.bed.height_mm * 0.5 * 10.0).round() / 10.0;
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
                    let can_edit = !self.vector_doc.is_empty() && !self.manual_gcode_mode;
                    let res = self.canvas.draw(
                        ui,
                        &self.bed,
                        &mut self.transform,
                        &self.segments,
                        &self.stats,
                        live_pos,
                        can_edit,
                    );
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
                            .add_enabled_ui(!self.vector_doc.is_empty(), |ui| {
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
                    ui.horizontal(|ui| {
                        ui.monospace(format!(
                            "Source: {} | {} paths | {} points",
                            if self.vector_doc.source_name.is_empty() {
                                "None"
                            } else {
                                &self.vector_doc.source_name
                            },
                            self.vector_doc.polylines.len(),
                            self.vector_doc.point_count()
                        ));
                        ui.separator();
                        if ui
                            .add_enabled_ui(!self.vector_doc.is_empty(), |ui| {
                                icon_button(ui, Icon::Save, "Export .svg")
                            })
                            .inner
                            .clicked()
                        {
                            self.export_svg_dialog();
                        }
                        if ui
                            .add_enabled_ui(!self.vector_doc.is_empty(), |ui| {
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
