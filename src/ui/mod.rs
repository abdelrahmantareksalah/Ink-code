pub mod canvas;
pub mod icons;
pub mod left_panel;
pub mod music_view;
pub mod physics_view;
pub mod settings_view;
pub mod theme;

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Instant;

use egui::{Color32, Context, RichText, ScrollArea, TextEdit};

use crate::gcode::{
    adjust_nc_feed_rate, generate_frame_commands, generate_gcode, parse_gcode,
    transform_vector_to_bed, FeedRateMode,
};
use crate::grbl::{GrblController, MachineStatus};
use crate::music::{generate_finish_tune_gcode, generate_music_gcode, MusicAxis, MusicSettings};
use crate::music_import::{
    export_music_file_to_notes_text, generate_gcode_from_music_file, is_music_file_extension,
    load_music_file, reanalyze_loaded_audio, LoadedMusicFile, MusicFileKind, MusicGcodeStats,
    MusicImportOptions, MusicVoiceMode, MUSIC_FILE_EXTENSIONS,
};
use crate::persistence::{load_state, save_state, PersistedState, PlotterProfile};
use crate::physics_sim::{
    run_circle_error_analysis, CircleAnalysisResult, LivePhysicsTracker, PlotterPhysicsParams,
};
use crate::studio::{StudioFrameActions, StudioState};
use crate::svg_io::{export_svg_file, vector_to_svg_string};
use crate::twin_3d::Twin3dViewer;
use crate::twin_bridge::TwinBridge;
use crate::types::{
    format_duration, BedSettings, PaperPreset, PenMechanism, PenSettings, PlotStats,
    ToolpathSegment, TransformSettings, VectorDocument,
};
use crate::ui::canvas::{sample_sim_segment, BedCanvasState, CanvasTool};
use crate::ui::icons::{icon_button, icon_button_colored, icon_tab, paint_icon, Icon};
use crate::ui::left_panel::draw_grbl_control_panel;
use crate::ui::music_view::draw_music_workspace;
use crate::ui::physics_view::{draw_physics_dashboard, draw_physics_sidebar};
use crate::ui::settings_view::{draw_settings_page, SettingsSection};
use crate::ui::theme::{AppTheme, ThemePalette};
use crate::vectorizer::VectorizeSettings;

/// Top-level workspaces: Control | Studio | G-Code | Music (plus Settings opened from the top bar)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Workspace {
    Control,
    Studio,
    Gcode,
    Twin3d,
    Physics,
    Music,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodeViewMode {
    Gcode,
    Svg,
}

pub struct PlotterApp {
    // Hardware / GRBL & Digital Twin Bridge
    grbl: GrblController,
    was_connected: bool,
    manual_disconnect: bool,
    twin_bridge: TwinBridge,
    twin_3d: Twin3dViewer,
    last_twin_pub: Instant,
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

    // Unified MS Paint Studio
    studio: StudioState,
    vec_settings: VectorizeSettings,
    vector_doc: VectorDocument,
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
    workspace: Workspace,
    settings_section: SettingsSection,
    theme: AppTheme,
    logo_tex: Option<egui::TextureHandle>,
    last_settings_hash: u64,
    last_settings_save: Instant,
    code_view_mode: CodeViewMode,
    music: MusicSettings,
    canvas: BedCanvasState,
    status_toast: Option<(String, bool, Instant)>,

    // Simple NC Feed Rate Booster tool (separate Drawing & Travel, uncapped!)
    feed_tool_open: bool,
    feed_tool_mode: FeedRateMode,
    feed_tool_draw_mult: f64,
    feed_tool_travel_mult: f64,
    feed_tool_draw_exact: f64,
    feed_tool_travel_exact: f64,
    feed_tool_skip_z: bool,
    feed_tool_status: String,

    // Music File -> G-Code converter (MIDI, MP3, WAV, OGG, FLAC, M4A, AAC, RTTTL, TXT)
    music_file_tool_open: bool,
    music_import_opts: MusicImportOptions,
    loaded_music_file: Option<LoadedMusicFile>,
    music_file_rx: Option<mpsc::Receiver<Result<LoadedMusicFile, String>>>,
    music_file_status: String,
    music_preview_stats: Option<MusicGcodeStats>,
    music_preview_dirty: bool,

    // Physics & Error Analysis Dashboard
    physics_params: PlotterPhysicsParams,
    physics_tracker: LivePhysicsTracker,
    physics_analysis: Option<CircleAnalysisResult>,
    physics_mag: f32,
    last_physics_tick: Instant,
}

impl PlotterApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let saved = load_state();
        let logo_tex = image::load_from_memory(include_bytes!("../../assets/icon.png"))
            .ok()
            .map(|img| {
                let rgba = img.into_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                cc.egui_ctx
                    .load_texture("ink_code_logo", color_img, egui::TextureOptions::LINEAR)
            });
        let ports = GrblController::list_ports();
        let selected_port = if !saved.last_port.is_empty() && ports.contains(&saved.last_port) {
            saved.last_port.clone()
        } else {
            ports.first().cloned().unwrap_or_default()
        };
        let studio = StudioState::new(&saved.bed);
        let theme = if saved.theme_dark {
            AppTheme::Dark
        } else {
            AppTheme::Light
        };
        theme.apply(&cc.egui_ctx);

        let mut canvas = BedCanvasState::default();
        canvas.show_travel_moves = saved.show_travel_moves;
        canvas.show_grid = saved.show_grid;

        let mut music = MusicSettings::default();
        music.bpm = saved.music_bpm;
        music.max_travel_mm = saved.music_max_travel_mm;
        music.steps_per_mm = saved.music_steps_per_mm;
        music.axis = saved.music_axis;
        if !saved.music_notes_text.is_empty() {
            music.notes_text = saved.music_notes_text.clone();
        }

        Self {
            grbl: GrblController::new(),
            was_connected: false,
            manual_disconnect: false,
            twin_bridge: TwinBridge::new(),
            twin_3d: Twin3dViewer::default(),
            last_twin_pub: Instant::now(),
            available_ports: ports,
            selected_port,
            baud_rate: if saved.last_baud > 0 {
                saved.last_baud
            } else {
                115200
            },
            last_port_scan: Instant::now(),
            console_input: String::new(),
            console_history: saved.command_history,
            history_idx: None,
            history_draft: String::new(),
            jog_step_mm: saved.jog_step_mm,
            jog_feed: saved.jog_feed,
            last_known_mpos: saved.last_mpos,
            studio,
            vec_settings: VectorizeSettings::default(),
            vector_doc: VectorDocument::default(),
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
            loaded_file_label: "Studio Canvas".to_string(),
            workspace: Workspace::Control,
            settings_section: SettingsSection::Appearance,
            theme,
            logo_tex,
            last_settings_hash: 0,
            last_settings_save: Instant::now(),
            code_view_mode: CodeViewMode::Gcode,
            music,
            canvas,
            status_toast: None,
            feed_tool_open: false,
            feed_tool_mode: FeedRateMode::Multiply,
            feed_tool_draw_mult: 1.5,
            feed_tool_travel_mult: 2.0,
            feed_tool_draw_exact: 3000.0,
            feed_tool_travel_exact: 8000.0,
            feed_tool_skip_z: true,
            feed_tool_status: String::new(),
            music_file_tool_open: false,
            music_import_opts: MusicImportOptions::default(),
            loaded_music_file: None,
            music_file_rx: None,
            music_file_status: String::new(),
            music_preview_stats: None,
            music_preview_dirty: false,
            physics_params: PlotterPhysicsParams::default(),
            physics_tracker: LivePhysicsTracker::default(),
            physics_analysis: None,
            physics_mag: 50.0,
            last_physics_tick: Instant::now(),
        }
    }

    fn draw_preview_playback_card(&mut self, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style())
            .corner_radius(6.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("PLOT PREVIEW").size(11.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.monospace(format!("{:>3.0}%", self.canvas.sim_progress * 100.0));
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (play_icon, play_label) = if self.canvas.sim_playing {
                        (Icon::Pause, "Pause")
                    } else {
                        (Icon::Play, "Run Preview")
                    };
                    if ui
                        .add_enabled_ui(!self.segments.is_empty(), |ui| {
                            icon_button(ui, play_icon, play_label)
                        })
                        .inner
                        .clicked()
                    {
                        if self.canvas.sim_progress >= 0.999 {
                            self.canvas.sim_progress = 0.0;
                        }
                        self.canvas.sim_last_frame = Instant::now();
                        self.canvas.sim_playing = !self.canvas.sim_playing;
                    }
                    if ui
                        .add_enabled(!self.segments.is_empty(), egui::Button::new("Reset"))
                        .clicked()
                    {
                        self.canvas.sim_playing = false;
                        self.canvas.sim_progress = 0.0;
                    }
                });
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    for &spd in &[1.0_f32, 5.0, 10.0, 25.0] {
                        if ui
                            .selectable_label(
                                (self.canvas.sim_speed - spd).abs() < 0.1,
                                format!("{spd:.0}x"),
                            )
                            .clicked()
                        {
                            self.canvas.sim_speed = spd;
                        }
                    }
                });
                let slider = ui.add_enabled(
                    !self.segments.is_empty(),
                    egui::Slider::new(&mut self.canvas.sim_progress, 0.0..=1.0).show_value(false),
                );
                if slider.changed() {
                    self.canvas.sim_playing = false;
                }
            });
    }

    fn pen_up_gcode(&self) -> String {
        match self.pen.mechanism {
            PenMechanism::ZAxis => format!("G90 G0 Z{:.2}", self.pen.z_up_mm),
            _ => self.pen.pen_up_cmd.clone(),
        }
    }

    fn build_stream_gcode(&self) -> String {
        if !self.pen.play_finish_tune {
            return self.gcode_text.clone();
        }
        let tune_block = generate_finish_tune_gcode(&self.music, &self.pen_up_gcode()).join("\n");
        let lines: Vec<&str> = self.gcode_text.lines().collect();
        if let Some(idx) = lines
            .iter()
            .position(|l| l.contains("; Return Home") || l.contains("; Disable steppers"))
        {
            let mut out = Vec::with_capacity(lines.len() + 20);
            out.extend_from_slice(&lines[..idx]);
            out.push(&tune_block);
            out.extend_from_slice(&lines[idx..]);
            out.join("\n")
        } else {
            let mut out = self.gcode_text.trim_end().to_string();
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&tune_block);
            if self.pen.return_home_at_end {
                out.push_str(&format!("\nG0 X0.00 Y0.00 F{}", self.pen.travel_rate));
            }
            if self.pen.disable_motors_at_end {
                out.push_str("\nM84");
            }
            out
        }
    }

    fn start_loading_music_file(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        self.music_file_tool_open = true;
        self.music_file_status = format!("Loading & analyzing '{name}'...");
        self.loaded_music_file = None;
        self.music_preview_stats = None;
        self.music_import_opts.selected_track = None;

        let opts = self.music_import_opts.clone();
        let (tx, rx) = mpsc::channel();
        self.music_file_rx = Some(rx);
        std::thread::spawn(move || {
            let res = load_music_file(&path, &opts);
            let _ = tx.send(res);
        });
    }

    fn pick_music_file_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Choose Music File to Convert to G-Code")
            .add_filter("All Music Files", MUSIC_FILE_EXTENSIONS)
            .add_filter("MIDI Files", &["mid", "midi"])
            .add_filter("Audio Files", &["mp3", "wav", "ogg", "flac", "m4a", "aac"])
            .add_filter("RTTTL / Text Notes", &["rtttl", "rttl", "txt"])
            .pick_file()
        {
            self.start_loading_music_file(path);
        }
    }

    fn settings_fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.selected_port.hash(&mut h);
        self.baud_rate.hash(&mut h);
        self.active_profile.hash(&mut h);
        (self.theme == AppTheme::Dark).hash(&mut h);
        self.jog_step_mm.to_bits().hash(&mut h);
        self.jog_feed.hash(&mut h);
        self.canvas.show_travel_moves.hash(&mut h);
        self.canvas.show_grid.hash(&mut h);
        self.bed.width_mm.to_bits().hash(&mut h);
        self.bed.height_mm.to_bits().hash(&mut h);
        self.bed.grid_size_mm.to_bits().hash(&mut h);
        self.bed.snap_to_grid.hash(&mut h);
        self.transform.anchor_x.to_bits().hash(&mut h);
        self.transform.anchor_y.to_bits().hash(&mut h);
        self.transform.rotation_deg.to_bits().hash(&mut h);
        self.transform.mirror_h.hash(&mut h);
        self.transform.mirror_v.hash(&mut h);
        self.transform.custom_width_mm.to_bits().hash(&mut h);
        self.transform.custom_height_mm.to_bits().hash(&mut h);
        self.transform.keep_aspect_ratio.hash(&mut h);
        self.transform.margin_mm.to_bits().hash(&mut h);
        format!("{:?}", self.transform.paper_preset).hash(&mut h);
        format!("{:?}", self.pen.mechanism).hash(&mut h);
        self.pen.feed_rate.hash(&mut h);
        self.pen.travel_rate.hash(&mut h);
        self.pen.z_feed_rate.hash(&mut h);
        self.pen.pen_up_cmd.hash(&mut h);
        self.pen.pen_down_cmd.hash(&mut h);
        self.pen.z_up_mm.to_bits().hash(&mut h);
        self.pen.z_down_mm.to_bits().hash(&mut h);
        self.pen.dwell_sec.to_bits().hash(&mut h);
        self.pen.pen_tip_mm.to_bits().hash(&mut h);
        self.pen.fill_shapes.hash(&mut h);
        self.pen.optimize_paths.hash(&mut h);
        self.pen.return_home_at_end.hash(&mut h);
        self.pen.disable_motors_at_end.hash(&mut h);
        format!("{:?}", self.pen.quality).hash(&mut h);
        self.music.bpm.hash(&mut h);
        self.music.max_travel_mm.to_bits().hash(&mut h);
        self.music.steps_per_mm.to_bits().hash(&mut h);
        format!("{:?}", self.music.axis).hash(&mut h);
        self.music.notes_text.hash(&mut h);
        self.profiles.len().hash(&mut h);
        h.finish()
    }

    fn persist_now(&self) {
        let state = PersistedState {
            last_port: self.selected_port.clone(),
            last_baud: self.baud_rate,
            last_mpos: self.last_known_mpos,
            has_last_pos: true,
            active_profile: self.active_profile.clone(),
            theme_dark: self.theme == AppTheme::Dark,
            jog_step_mm: self.jog_step_mm,
            jog_feed: self.jog_feed,
            show_travel_moves: self.canvas.show_travel_moves,
            show_grid: self.canvas.show_grid,
            music_bpm: self.music.bpm,
            music_max_travel_mm: self.music.max_travel_mm,
            music_steps_per_mm: self.music.steps_per_mm,
            music_axis: self.music.axis,
            music_notes_text: self.music.notes_text.clone(),
            bed: self.bed.clone(),
            transform: self.transform.clone(),
            pen: self.pen.clone(),
            command_history: self.console_history.clone(),
            profiles: self.profiles.clone(),
        };
        save_state(&state);
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_err: bool) {
        let m = msg.into();
        self.grbl.log_info(m.clone());
        self.status_toast = Some((m, is_err, Instant::now()));
    }

    /// Fast incremental bed preview update (kept for optional use).
    #[allow(dead_code)]
    fn rebuild_preview_segments_fast(&mut self) {
        self.vector_doc = self
            .studio
            .assemble_combined_vector_doc(&self.loaded_file_label);
        if self.vector_doc.is_empty() {
            self.segments.clear();
            self.stats = PlotStats {
                in_bounds: true,
                ..Default::default()
            };
            return;
        }
        let bed_polys = self.map_vector_doc_to_bed();
        let mut segs = Vec::with_capacity(bed_polys.len() * 4);
        let mut stats = crate::gcode::compute_polyline_stats(&bed_polys, &self.pen, &self.bed);
        for poly in &bed_polys {
            for w in poly.windows(2) {
                segs.push(ToolpathSegment {
                    from: w[0],
                    to: w[1],
                    is_draw: true,
                    gcode_line: 0,
                });
            }
        }
        stats.draw_segments = segs.len();
        self.segments = segs;
        self.stats = stats;
    }

    fn map_vector_doc_to_bed(&self) -> Vec<crate::types::Polyline> {
        let margin = self.transform.margin_mm.clamp(0.0, 40.0);
        let usable_w = (self.bed.width_mm - margin * 2.0).max(10.0);
        let usable_h = (self.bed.height_mm - margin * 2.0).max(10.0);
        let art_w = (self.studio.artboard.width_px as f64).max(1.0);
        let art_h = (self.studio.artboard.height_px as f64).max(1.0);

        let scale = (usable_w / art_w).min(usable_h / art_h);
        let ox = (self.bed.width_mm - art_w * scale) * 0.5;
        let oy = (self.bed.height_mm - art_h * scale) * 0.5;

        let mut bed_polys = Vec::with_capacity(self.vector_doc.polylines.len());
        for poly in &self.vector_doc.polylines {
            if poly.len() < 2 {
                continue;
            }
            let mapped = poly
                .iter()
                .map(|pt| {
                    let bx = ox + pt.x * scale;
                    let by = oy + (art_h - pt.y) * scale;
                    crate::types::Point2::new(
                        (bx * 100.0).round() / 100.0,
                        (by * 100.0).round() / 100.0,
                    )
                })
                .collect();
            bed_polys.push(mapped);
        }
        bed_polys
    }

    /// Assemble full optimized G-code & SVG once all chunks or smart object edits finish.
    fn rebuild_gcode_from_studio_vector(&mut self) {
        self.vector_doc = self
            .studio
            .assemble_combined_vector_doc(&self.loaded_file_label);
        if self.vector_doc.is_empty() {
            self.svg_preview_text.clear();
            self.gcode_text.clear();
            self.segments.clear();
            self.stats = PlotStats {
                in_bounds: true,
                ..Default::default()
            };
            self.gcode_dirty = false;
            self.twin_bridge
                .update_job(&self.bed, &self.loaded_file_label, &self.segments, &self.stats);
            return;
        }

        self.svg_preview_text =
            vector_to_svg_string(&self.vector_doc, self.pen.pen_tip_mm.max(0.3));
        let bed_polys = self.map_vector_doc_to_bed();

        let ordered = if self.pen.optimize_paths {
            crate::gcode::optimize_polyline_order(bed_polys)
        } else {
            bed_polys
        };

        let (gcode, segs, stats) = generate_gcode(&ordered, &self.pen, &self.bed);
        self.gcode_text = gcode;
        self.segments = segs;
        self.stats = stats;
        self.gcode_dirty = false;
        self.manual_gcode_mode = false;
        self.twin_bridge
            .update_job(&self.bed, &self.loaded_file_label, &self.segments, &self.stats);
    }

    fn paste_file_into_studio(&mut self, ctx: &Context) {
        let file = rfd::FileDialog::new()
            .set_title("Import Image, SVG, or NC into Studio")
            .add_filter(
                "Images, Vector & NC",
                &[
                    "png", "jpg", "jpeg", "bmp", "webp", "gif", "svg", "nc", "ngc", "gcode", "gc",
                    "tap", "cnc",
                ],
            )
            .add_filter("NC / G-Code", &["nc", "ngc", "gcode", "gc", "tap", "cnc"])
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp", "gif"])
            .add_filter("SVG Vector", &["svg"])
            .pick_file();

        if let Some(path) = file {
            self.import_path_into_studio(ctx, path);
        }
    }

    fn import_path_into_studio(&mut self, ctx: &Context, path: PathBuf) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        let res = match ext.as_str() {
            "svg" => self
                .studio
                .add_svg_object(&path, self.pen.quality, self.pen.pen_tip_mm),
            "nc" | "ngc" | "gcode" | "gc" | "tap" | "cnc" => {
                self.studio.add_nc_object(&path, &self.pen, &self.bed)
            }
            _ => self.studio.add_raster_object(ctx, &path),
        };

        match res {
            Ok(name) => {
                self.loaded_file_label = name.clone();
                self.workspace = Workspace::Studio;
                self.rebuild_gcode_from_studio_vector();
                self.set_toast(
                    format!("Imported '{name}' — click it anytime to edit all options!"),
                    false,
                );
            }
            Err(e) => self.set_toast(e, true),
        }
    }

    fn open_gcode_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .set_title("Open NC / G-Code File")
            .add_filter(
                "NC / G-Code",
                &["nc", "gcode", "ngc", "gc", "tap", "cnc", "txt"],
            )
            .pick_file();
        if let Some(path) = file {
            self.load_gcode_or_nc_path(&path);
        }
    }

    fn load_gcode_or_nc_path(&mut self, path: &PathBuf) {
        match fs::read_to_string(path) {
            Ok(text) => {
                self.loaded_file_label = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("job.nc")
                    .to_string();
                self.gcode_text = text;
                self.manual_gcode_mode = true;
                self.gcode_dirty = false;
                let (segs, stats) = parse_gcode(&self.gcode_text, &self.pen, &self.bed);
                self.segments = segs;
                self.stats = stats;
                self.workspace = Workspace::Gcode;
                self.code_view_mode = CodeViewMode::Gcode;
                self.set_toast(
                    format!("Loaded '{}'", self.loaded_file_label),
                    false,
                );
            }
            Err(e) => self.set_toast(format!("Failed to open NC / G-Code: {e}"), true),
        }
    }

    fn export_svg_dialog(&mut self) {
        if self.vector_doc.is_empty() {
            self.set_toast("No vector paths to export yet — draw or paste in Studio first.", true);
            return;
        }
        let default_name = format!(
            "{}.svg",
            self.loaded_file_label
                .rsplit_once('.')
                .map(|(stem, _)| stem)
                .unwrap_or("studio_drawing")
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

    fn save_gcode_dialog(&mut self, default_ext: &str) {
        if self.gcode_text.trim().is_empty() {
            self.set_toast("No G-Code / NC generated to save.", true);
            return;
        }
        let stem = self
            .loaded_file_label
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or("plotter_job");
        let default_name = format!("{stem}.{default_ext}");
        let mut dialog = rfd::FileDialog::new()
            .set_title(format!("Save Ink Code (.{default_ext})"))
            .set_file_name(&default_name);
        dialog = if default_ext == "nc" {
            dialog
                .add_filter("NC Program (*.nc)", &["nc", "ngc", "tap", "cnc"])
                .add_filter("G-Code (*.gcode)", &["gcode", "gc"])
        } else {
            dialog
                .add_filter("G-Code (*.gcode)", &["gcode", "gc"])
                .add_filter("NC Program (*.nc)", &["nc", "ngc", "tap", "cnc"])
        };
        if let Some(path) = dialog.save_file() {
            match fs::write(&path, &self.gcode_text) {
                Ok(()) => self.set_toast(format!("Saved to {}", path.display()), false),
                Err(e) => self.set_toast(format!("Failed to save file: {e}"), true),
            }
        }
    }

    fn apply_edited_gcode(&mut self) {
        let (segs, stats) = parse_gcode(&self.gcode_text, &self.pen, &self.bed);
        self.segments = segs;
        self.stats = stats;
        self.gcode_dirty = false;
        self.manual_gcode_mode = true;
        self.twin_bridge
            .update_job(&self.bed, &self.loaded_file_label, &self.segments, &self.stats);
        self.set_toast("Applied edited G-Code to preview.", false);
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
                    format!(
                        "G90 G1 Z{:.2} F{}",
                        self.pen.z_down_mm, self.pen.z_feed_rate
                    ),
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
            self.set_toast("Draw or load a job before framing.", true);
        }
    }

    fn draw_bed_preview_canvas(&mut self, ui: &mut egui::Ui, grbl_connected: bool, mpos: [f64; 3]) {
        let live_pos = if grbl_connected { Some(mpos) } else { None };
        let _ = transform_vector_to_bed;
        let _ = PaperPreset::CustomFree;
        self.canvas.draw(
            ui,
            &self.bed,
            &mut self.transform,
            &self.segments,
            &self.stats,
            &[],
            live_pos,
            false,
            CanvasTool::Select,
            |ui| {
                ui.label("Switch to Studio to draw, paste images, or edit the artwork.");
            },
        );
    }
}

impl eframe::App for PlotterApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_now();
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let grbl_state = self.grbl.snapshot();
        if self.was_connected && !grbl_state.connected {
            if !self.manual_disconnect {
                self.set_toast(
                    "Connection lost — serial port disconnected. Reconnect to continue.",
                    true,
                );
                self.available_ports = GrblController::list_ports();
            }
            self.manual_disconnect = false;
        }
        self.was_connected = grbl_state.connected;
        if grbl_state.connected {
            self.last_known_mpos = grbl_state.mpos;
        }
        if grbl_state.connected || grbl_state.streaming || self.canvas.sim_playing {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        // Advance Control preview simulation even when viewing 3D Twin or Physics!
        if self.canvas.sim_playing && self.workspace != Workspace::Control && !self.segments.is_empty() {
            let now = Instant::now();
            let dt = now
                .duration_since(self.canvas.sim_last_frame)
                .as_secs_f32()
                .clamp(0.001, 0.05);
            self.canvas.sim_last_frame = now;
            let total_sec = (self.stats.estimated_seconds as f32).max(1.5);
            self.canvas.sim_progress += (dt * self.canvas.sim_speed) / total_sec;
            if self.canvas.sim_progress >= 1.0 {
                self.canvas.sim_progress = 1.0;
                self.canvas.sim_playing = false;
            }
        }

        // Compute active machine pose (live GRBL streaming > Control Simulate preview > GRBL mpos)
        let active_pose: (f64, f64, bool) = if grbl_state.streaming {
            (grbl_state.cmd_pos[0], grbl_state.cmd_pos[1], grbl_state.pen_down)
        } else if (self.canvas.sim_playing
            || (self.canvas.sim_progress > 0.0 && self.canvas.sim_progress < 0.9999))
            && !self.segments.is_empty()
        {
            let (idx, frac) = sample_sim_segment(&self.segments, self.canvas.sim_progress);
            let seg = &self.segments[idx];
            let f = frac as f64;
            let x = seg.from.x + (seg.to.x - seg.from.x) * f;
            let y = seg.from.y + (seg.to.y - seg.from.y) * f;
            (x, y, seg.is_draw)
        } else {
            (grbl_state.mpos[0], grbl_state.mpos[1], grbl_state.pen_down)
        };

        // Stream live pen movement, pen-down state & timing to CNC Digital Twin (25 Hz)
        let phys_dt = self.last_physics_tick.elapsed().as_secs_f64();
        if phys_dt >= 0.015 {
            self.last_physics_tick = Instant::now();
            self.physics_tracker.update(
                active_pose.0,
                active_pose.1,
                active_pose.2,
                phys_dt,
                &self.physics_params,
            );
        }

        if self.last_twin_pub.elapsed() >= std::time::Duration::from_millis(40) {
            self.last_twin_pub = Instant::now();
            self.twin_bridge.publish_live(
                [active_pose.0, active_pose.1, grbl_state.mpos[2]],
                active_pose.2,
                grbl_state.feed_rate,
                grbl_state.streaming || self.canvas.sim_playing,
                grbl_state.paused,
                grbl_state.stream_sent,
                grbl_state.stream_total,
                grbl_state.stream_elapsed_sec,
                self.stats.estimated_seconds,
                if self.canvas.sim_playing && !grbl_state.streaming {
                    "Preview"
                } else {
                    grbl_state.status.label()
                },
            );
        }

        // Poll any background Studio chunk rendering even if user switched to Control/G-Code
        if self.workspace != Workspace::Studio && self.studio.chunk_renderer.is_busy() {
            let (updated, finished) = self.studio.poll_chunks(ctx);
            if finished {
                self.rebuild_gcode_from_studio_vector();
            } else if updated {
                self.rebuild_preview_segments_fast();
            }
        }

        // Auto-scan COM ports every 1.5s
        if self.last_port_scan.elapsed() >= std::time::Duration::from_millis(1500) {
            self.last_port_scan = Instant::now();
            let new_ports = GrblController::list_ports();
            if new_ports != self.available_ports {
                let added: Option<String> = new_ports
                    .iter()
                    .find(|p| !self.available_ports.contains(p))
                    .cloned();
                self.available_ports = new_ports;
                if self.selected_port.is_empty()
                    || !self.available_ports.contains(&self.selected_port)
                {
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

        // Poll background music file loader/analyzer thread
        if let Some(rx) = &self.music_file_rx {
            match rx.try_recv() {
                Ok(Ok(loaded)) => {
                    let msg = format!(
                        "Loaded '{}' ({}, {} notes)",
                        loaded.filename,
                        loaded.kind.label(),
                        loaded.notes.len()
                    );
                    self.music_file_status = msg.clone();
                    self.loaded_music_file = Some(loaded);
                    self.music_preview_dirty = true;
                    self.music_file_rx = None;
                    self.set_toast(msg, false);
                }
                Ok(Err(e)) => {
                    self.music_file_status = format!("Error: {e}");
                    self.music_file_rx = None;
                    self.set_toast(e, true);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.music_file_rx = None;
                }
            }
        }

        // Drag-and-drop PNG/JPEG/SVG/G-code/Music files onto window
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
                "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" | "svg" => {
                    self.import_path_into_studio(ctx, path);
                }
                "gcode" | "nc" | "gc" | "ngc" | "tap" | "cnc" => {
                    if self.workspace == Workspace::Studio {
                        self.import_path_into_studio(ctx, path);
                    } else {
                        self.load_gcode_or_nc_path(&path);
                    }
                }
                other if is_music_file_extension(other) => {
                    self.start_loading_music_file(path);
                }
                _ => {}
            }
        }

        // ============================================================
        // 1. TOP BAR: MENU + ORDER: Control | Studio | G-Code | Settings
        // ============================================================
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                if let Some(tex) = &self.logo_tex {
                    egui::Frame::new()
                        .fill(Color32::WHITE)
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::same(2))
                        .show(ui, |ui| {
                            ui.add(egui::Image::new(egui::load::SizedTexture::new(
                                tex.id(),
                                egui::vec2(16.0, 16.0),
                            )));
                        });
                }
                ui.label(RichText::new("Ink Code").strong());
                ui.separator();
                ui.menu_button("File", |ui| {
                    if ui.button("Import Image / SVG / NC into Studio...").clicked() {
                        self.paste_file_into_studio(ctx);
                        ui.close_menu();
                    }
                    if ui.button("Open NC / G-Code (.nc / .gcode)...").clicked() {
                        self.open_gcode_dialog();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Export Vector (.svg)...").clicked() {
                        self.export_svg_dialog();
                        ui.close_menu();
                    }
                    if ui.button("Save NC (.nc)...").clicked() {
                        self.save_gcode_dialog("nc");
                        ui.close_menu();
                    }
                    if ui.button("Save G-Code (.gcode)...").clicked() {
                        self.save_gcode_dialog("gcode");
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("NC Feed Rate Tool...").clicked() {
                        self.feed_tool_open = true;
                        ui.close_menu();
                    }
                    if ui.button("Music File to G-Code...").clicked() {
                        self.music_file_tool_open = true;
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
                            self.selected_port =
                                self.available_ports.first().cloned().unwrap_or_default();
                        }
                        ui.close_menu();
                    }
                    if ui.button("Read GRBL Settings ($$)").clicked() {
                        self.grbl.send_line("$$");
                        self.workspace = Workspace::Control;
                        ui.close_menu();
                    }
                    if ui.button("Soft Reset (Ctrl-X)").clicked() {
                        self.grbl.soft_reset();
                        ui.close_menu();
                    }
                });

                ui.menu_button("View", |ui| {
                    if ui.button("Fit Bed to Window").clicked() {
                        self.canvas.initialized_fit = false;
                        self.studio.viewport.initialized_fit = false;
                        ui.close_menu();
                    }
                    ui.checkbox(&mut self.canvas.show_travel_moves, "Show Rapid Travel (G0)");
                    ui.checkbox(&mut self.canvas.show_grid, "Show Millimeter Grid");
                });

                let settings_selected = self.workspace == Workspace::Settings;
                if ui.selectable_label(settings_selected, "Settings").clicked() {
                    self.workspace = Workspace::Settings;
                }
            });

            ui.separator();

            ui.horizontal(|ui| {
                // Main workspace tabs: Control | Studio | G-Code | Music
                icon_tab(
                    ui,
                    &mut self.workspace,
                    Workspace::Control,
                    Icon::Sliders,
                    "Control",
                );
                icon_tab(
                    ui,
                    &mut self.workspace,
                    Workspace::Studio,
                    Icon::PenNib,
                    "Studio",
                );
                let gcode_label = if self.gcode_dirty {
                    "G-Code *"
                } else {
                    "G-Code"
                };
                icon_tab(
                    ui,
                    &mut self.workspace,
                    Workspace::Gcode,
                    Icon::Code,
                    gcode_label,
                );
                icon_tab(
                    ui,
                    &mut self.workspace,
                    Workspace::Twin3d,
                    Icon::Layers,
                    "3D Twin",
                );
                icon_tab(
                    ui,
                    &mut self.workspace,
                    Workspace::Physics,
                    Icon::Bolt,
                    "Physics",
                );
                icon_tab(
                    ui,
                    &mut self.workspace,
                    Workspace::Music,
                    Icon::Play,
                    "Music",
                );

                ui.separator();

                // Serial Connection
                ui.label(RichText::new("COM:").strong());
                egui::ComboBox::from_id_salt("toolbar_com_port")
                    .selected_text(if self.selected_port.is_empty() {
                        "No Ports"
                    } else {
                        &self.selected_port
                    })
                    .width(84.0)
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
                        self.selected_port =
                            self.available_ports.first().cloned().unwrap_or_default();
                    }
                }

                egui::ComboBox::from_id_salt("toolbar_baud")
                    .selected_text(format!("{}", self.baud_rate))
                    .width(72.0)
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
                        self.manual_disconnect = true;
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

                // Job Playback Bar
                let can_start = grbl_state.connected
                    && !grbl_state.streaming
                    && !self.gcode_text.trim().is_empty()
                    && self.stats.in_bounds;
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
                    let stream_code = self.build_stream_gcode();
                    self.grbl.start_stream(&stream_code);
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

        // Auto-expire status toast after 4.5s (8s for errors) so it never lingers on the bar
        if let Some((_, is_err, ts)) = &self.status_toast {
            let ttl = if *is_err { 8.0 } else { 4.5 };
            if ts.elapsed().as_secs_f32() >= ttl {
                self.status_toast = None;
            }
        }

        // ============================================================
        // 2. BOTTOM STATUS BAR (Zero overlapping text; truncates gracefully!)
        // ============================================================
        let mut clear_toast = false;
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

                let short_name = if self.loaded_file_label.chars().count() > 22 {
                    let s: String = self.loaded_file_label.chars().take(19).collect();
                    format!("{s}...")
                } else {
                    self.loaded_file_label.clone()
                };
                ui.label(short_name)
                    .on_hover_text(&self.loaded_file_label);
                ui.separator();

                let (dw, dh) = self.stats.dimensions_mm();
                ui.monospace(format!("{dw:.1}×{dh:.1} mm"));
                ui.separator();

                if !self.segments.is_empty() {
                    if self.stats.in_bounds {
                        let (irec, _) =
                            ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
                        paint_icon(ui, irec, Icon::Check, Color32::from_rgb(46, 204, 113));
                        ui.label(
                            RichText::new("IN BOUNDS")
                                .strong()
                                .color(Color32::from_rgb(46, 204, 113)),
                        );
                    } else {
                        let (irec, _) =
                            ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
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
                    let elapsed = grbl_state.stream_elapsed_sec;
                    let rem_sec = if grbl_state.stream_sent >= 10 && elapsed >= 2.0 {
                        let pace_rem = elapsed
                            * ((grbl_state.stream_total - grbl_state.stream_sent) as f64
                                / grbl_state.stream_sent as f64);
                        let est_rem = (self.stats.estimated_seconds - elapsed).max(0.0);
                        let w = (grbl_state.stream_sent as f64 / 40.0).min(1.0);
                        pace_rem * w + est_rem * (1.0 - w)
                    } else {
                        (self.stats.estimated_seconds - elapsed).max(0.0)
                    };
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .desired_width(140.0)
                            .text(format!(
                                "{}/{}",
                                grbl_state.stream_sent, grbl_state.stream_total
                            )),
                    );
                    ui.monospace(format!(
                        "{} | ETA {}",
                        format_duration(elapsed),
                        format_duration(rem_sec)
                    ));
                }

                // Live Digital Twin Bridge status badge
                ui.separator();
                let twin_clients = self.twin_bridge.client_count();
                let pal = ThemePalette::from_ui(ui);
                if twin_clients > 0 {
                    ui.label(
                        RichText::new(format!("● Twin Linked ({twin_clients})"))
                            .small()
                            .strong()
                            .color(pal.status_ok),
                    )
                    .on_hover_text("Streaming perfect toolpath & live pen timing to CNC Digital Twin (127.0.0.1:47891)");
                } else {
                    ui.label(
                        RichText::new("Twin: Ready")
                            .small()
                            .color(pal.text_muted),
                    )
                    .on_hover_text("Open CNC CoreXY A3 Digital Twin to auto-connect on 127.0.0.1:47891");
                }

                // Render toast strictly inside leftover space with truncation (NEVER overlaps stats!)
                if let Some((msg, is_err, _)) = &self.status_toast {
                    if ui.available_width() > 60.0 {
                        ui.separator();
                        let col = if *is_err {
                            pal.status_err
                        } else {
                            pal.banner_fg
                        };
                        let resp = ui
                            .add(
                                egui::Label::new(RichText::new(msg).small().color(col))
                                    .truncate()
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_text(format!("{msg} (click to dismiss)"));
                        if resp.clicked() {
                            clear_toast = true;
                        }
                    }
                }
            });
        });
        if clear_toast {
            self.status_toast = None;
        }

        // ============================================================
        // 3. WORKSPACE PANELS (Studio gets guaranteed Top Ribbon + Right Live Preview/Inspector!)
        // ============================================================
        let mut studio_actions = StudioFrameActions::default();

        let studio_pal = self.theme.palette();
        if self.workspace == Workspace::Studio {
            if !self.studio.preview_fullscreen {
                egui::TopBottomPanel::top("studio_ribbon_panel")
                    .frame(egui::Frame::new().fill(studio_pal.panel))
                    .show(ctx, |ui| {
                        self.studio
                            .draw_top_ribbon(ctx, ui, &self.vec_settings, &mut studio_actions);
                    });
            }

            let show_right = if self.studio.preview_fullscreen {
                self.studio.preview_fs_show_settings
            } else {
                self.studio.show_plotter_preview || self.studio.selected_object.is_some()
            };

            if show_right {
                let screen_w = ctx.screen_rect().width().max(800.0);
                let (panel_id, default_w) = if self.studio.preview_fullscreen {
                    ("studio_right_fs_settings", 335.0)
                } else if self.studio.preview_expanded {
                    (
                        "studio_right_preview_expanded",
                        (screen_w * 0.46).clamp(380.0, screen_w - 300.0),
                    )
                } else {
                    ("studio_right_preview_compact", 335.0)
                };
                egui::SidePanel::right(panel_id)
                    .default_width(default_w)
                    .resizable(true)
                    .min_width(275.0)
                    .max_width((screen_w * 0.68).max(420.0))
                    .frame(
                        egui::Frame::new()
                            .fill(studio_pal.panel)
                            .stroke(egui::Stroke::new(1.0_f32, studio_pal.border))
                            .inner_margin(egui::Margin::same(8)),
                    )
                    .show(ctx, |ui| {
                        self.studio.draw_right_panel(
                            ctx,
                            ui,
                            &self.bed,
                            &self.segments,
                            &self.stats,
                            &mut self.vec_settings,
                            !self.studio.preview_fullscreen,
                            &mut studio_actions,
                        );
                    });
            }
        }

        match self.workspace {
            Workspace::Control => {
                egui::SidePanel::left("control_sidebar")
                    .resizable(false)
                    .exact_width(355.0)
                    .show(ctx, |ui| {
                        let actions = draw_grbl_control_panel(
                            ui,
                            &self.grbl,
                            &grbl_state,
                            &mut self.console_input,
                            &mut self.console_history,
                            &mut self.history_idx,
                            &mut self.history_draft,
                            &mut self.jog_step_mm,
                            &mut self.jog_feed,
                        );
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
            }
            Workspace::Twin3d => {
                egui::SidePanel::left("twin_3d_sidebar")
                    .resizable(false)
                    .exact_width(275.0)
                    .show(ctx, |ui| {
                        self.draw_preview_playback_card(ui);
                        ui.add_space(6.0);
                        self.twin_3d.draw_sidebar(
                            ui,
                            active_pose.0 as f32,
                            active_pose.1 as f32,
                            active_pose.2,
                            if self.canvas.sim_playing && !grbl_state.streaming {
                                "Preview"
                            } else {
                                grbl_state.status.label()
                            },
                            self.bed.width_mm as f32,
                            self.bed.height_mm as f32,
                        );
                    });
            }
            Workspace::Physics => {
                if self.physics_analysis.is_none() {
                    self.physics_analysis = Some(run_circle_error_analysis(&self.physics_params));
                }
                egui::SidePanel::left("physics_sidebar")
                    .resizable(false)
                    .exact_width(275.0)
                    .show(ctx, |ui| {
                        self.draw_preview_playback_card(ui);
                        ui.add_space(6.0);
                        let act = draw_physics_sidebar(ui, &mut self.physics_params);
                        if act.run_analysis {
                            self.physics_analysis =
                                Some(run_circle_error_analysis(&self.physics_params));
                            self.set_toast("7-case circle error analysis complete.", false);
                        }
                        if act.reset_tracker {
                            self.physics_tracker.reset(
                                active_pose.0,
                                active_pose.1,
                                &self.physics_params,
                            );
                        }
                    });
            }
            Workspace::Studio | Workspace::Gcode | Workspace::Music | Workspace::Settings => {}
        }

        // ============================================================
        // 4. CENTRAL WORKSPACE AREA
        // ============================================================
        let central_frame = if self.workspace == Workspace::Studio {
            egui::Frame::new()
                .fill(studio_pal.backdrop)
                .inner_margin(egui::Margin::ZERO)
        } else {
            egui::Frame::central_panel(&ctx.style())
        };
        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ctx, |ui| match self.workspace {
            Workspace::Control => {
                self.draw_bed_preview_canvas(ui, grbl_state.connected, grbl_state.mpos);
            }
            Workspace::Twin3d => {
                self.twin_3d.draw_viewport(
                    ui,
                    active_pose.0 as f32,
                    active_pose.1 as f32,
                    active_pose.2,
                    self.bed.width_mm as f32,
                    self.bed.height_mm as f32,
                    self.pen.pen_tip_mm as f32,
                    self.canvas.sim_progress,
                    &self.segments,
                );
            }
            Workspace::Physics => {
                let checks = self.physics_params.derived();
                draw_physics_dashboard(
                    ui,
                    &self.physics_params,
                    &checks,
                    &self.physics_tracker,
                    self.physics_analysis.as_ref(),
                    &mut self.physics_mag,
                );
            }
            Workspace::Music => {
                let pen_up = self.pen_up_gcode();
                let actions = draw_music_workspace(ui, &grbl_state, &mut self.music, &pen_up);
                if actions.play_music {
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
                    let cmds = generate_music_gcode(&self.music, &pen_up);
                    self.gcode_text = cmds.join("\n");
                    self.gcode_dirty = false;
                    self.manual_gcode_mode = true;
                    self.workspace = Workspace::Gcode;
                    self.code_view_mode = CodeViewMode::Gcode;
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
                                self.set_toast("Loaded music notes from file.", false);
                            }
                            Err(e) => self.set_toast(format!("Failed to read notes: {e}"), true),
                        }
                    }
                }
                if actions.open_music_file_tool {
                    self.music_file_tool_open = true;
                }
            }
            Workspace::Settings => {
                let actions = draw_settings_page(
                    ui,
                    &mut self.settings_section,
                    self.theme,
                    &mut self.canvas.show_travel_moves,
                    &mut self.canvas.show_grid,
                    &mut self.jog_step_mm,
                    &mut self.jog_feed,
                    &mut self.bed,
                    &mut self.pen,
                    &self.grbl,
                    &grbl_state,
                    &self.profiles,
                    &mut self.active_profile,
                    &mut self.profile_name_input,
                );
                if actions.close_settings {
                    self.workspace = Workspace::Control;
                }
                if let Some(new_theme) = actions.theme_changed {
                    self.theme = new_theme;
                    self.theme.apply(ctx);
                }
                if actions.fit_bed_view {
                    self.canvas.initialized_fit = false;
                }
                if actions.rebuild_gcode_now {
                    self.rebuild_gcode_from_studio_vector();
                }
                if let Some(name) = actions.load_profile {
                    if let Some(p) = self.profiles.iter().find(|p| p.name == name).cloned() {
                        self.bed = p.bed;
                        self.transform = p.transform;
                        self.pen = p.pen;
                        self.active_profile = name.clone();
                        self.canvas.initialized_fit = false;
                        self.rebuild_gcode_from_studio_vector();
                        self.persist_now();
                        self.set_toast(format!("Loaded profile '{name}'"), false);
                    }
                }
                if let Some(name) = actions.save_profile {
                    let prof = PlotterProfile {
                        name: name.clone(),
                        bed: self.bed.clone(),
                        transform: self.transform.clone(),
                        pen: self.pen.clone(),
                    };
                    if let Some(existing) = self.profiles.iter_mut().find(|p| p.name == name) {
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
            }
            Workspace::Studio => {
                if self.studio.preview_fullscreen {
                    self.studio.draw_fullscreen_preview(
                        ctx,
                        ui,
                        &self.bed,
                        &self.segments,
                        &self.stats,
                        &mut studio_actions,
                    );
                } else {
                    self.studio.draw_center_canvas(
                        ctx,
                        ui,
                        &self.bed,
                        &self.vec_settings,
                        &mut studio_actions,
                    );
                }
                if studio_actions.paste_from_file {
                    self.paste_file_into_studio(ctx);
                }
                // Only rebuild full G-code once all 256 squares finish (or object geometry/SVG changes)!
                // While streaming, the Studio canvas renders directly from the GPU-cached LivePlotterTex at 144 FPS!
                if studio_actions.chunks_finished_all || studio_actions.objects_changed {
                    self.rebuild_gcode_from_studio_vector();
                }
                if studio_actions.export_svg {
                    self.export_svg_dialog();
                }
            }
            Workspace::Gcode => {
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.code_view_mode,
                        CodeViewMode::Gcode,
                        if self.gcode_dirty {
                            "G-Code Editor *"
                        } else {
                            "G-Code Editor"
                        },
                    );
                    ui.selectable_value(
                        &mut self.code_view_mode,
                        CodeViewMode::Svg,
                        "Vector SVG",
                    );
                    ui.separator();

                    match self.code_view_mode {
                        CodeViewMode::Gcode => {
                            let line_count = self.gcode_text.lines().count();
                            ui.label(RichText::new(format!("{line_count} lines")).monospace());
                            ui.separator();
                            if ui
                                .add_enabled_ui(!self.gcode_text.trim().is_empty(), |ui| {
                                    icon_button(ui, Icon::Check, "Apply to Preview")
                                })
                                .inner
                                .clicked()
                            {
                                self.apply_edited_gcode();
                            }
                            if ui
                                .add_enabled_ui(!self.vector_doc.is_empty(), |ui| {
                                    icon_button(ui, Icon::Refresh, "Regenerate")
                                })
                                .inner
                                .clicked()
                            {
                                self.rebuild_gcode_from_studio_vector();
                            }
                            if icon_button(ui, Icon::Sliders, "Feed Rate")
                                .on_hover_text("Boost or set the feed rate (F...) of .nc / G-Code files")
                                .clicked()
                            {
                                self.feed_tool_open = true;
                            }
                            if icon_button(ui, Icon::Save, "Save .nc").clicked() {
                                self.save_gcode_dialog("nc");
                            }
                            if icon_button(ui, Icon::Save, "Save .gcode").clicked() {
                                self.save_gcode_dialog("gcode");
                            }
                            if icon_button(ui, Icon::Copy, "Copy").clicked() {
                                ui.ctx().copy_text(self.gcode_text.clone());
                                self.set_toast("Copied G-Code to clipboard.", false);
                            }
                        }
                        CodeViewMode::Svg => {
                            ui.monospace(format!(
                                "{} | {} paths | {} points",
                                self.loaded_file_label,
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
                        }
                    }
                });
                ui.separator();

                match self.code_view_mode {
                    CodeViewMode::Gcode => {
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
                    CodeViewMode::Svg => {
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
            }
        });

        // ============================================================
        // 5. SIMPLE NC FEED RATE BOOSTER TOOL WINDOW
        // ============================================================
        if self.feed_tool_open {
            let mut open = self.feed_tool_open;
            let mut apply_current = false;
            let mut boost_disk_files = false;

            egui::Window::new("NC Feed Rate Tool")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(340.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Increase or set the cutting/drawing feed rate (F...) in .nc / G-Code files.")
                            .small()
                            .color(Color32::from_rgb(165, 182, 200)),
                    );
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut self.feed_tool_mode,
                            FeedRateMode::Multiply,
                            "Multiply (e.g. 2x)",
                        );
                        ui.selectable_value(
                            &mut self.feed_tool_mode,
                            FeedRateMode::SetExact,
                            "Set Exact (mm/min)",
                        );
                    });

                    ui.add_space(6.0);
                    match self.feed_tool_mode {
                        FeedRateMode::Multiply => {
                            ui.label(
                                RichText::new("Drawing Feed (G1 / G2 / G3)")
                                    .small()
                                    .strong()
                                    .color(Color32::from_rgb(130, 195, 248)),
                            );
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut self.feed_tool_draw_mult)
                                        .range(0.01..=f64::MAX)
                                        .speed(0.05)
                                        .suffix("x")
                                        .fixed_decimals(2),
                                );
                                for m in [1.25_f64, 1.5, 2.0, 3.0, 5.0] {
                                    if ui
                                        .selectable_label(
                                            (self.feed_tool_draw_mult - m).abs() < 0.01,
                                            format!("{m}x"),
                                        )
                                        .clicked()
                                    {
                                        self.feed_tool_draw_mult = m;
                                    }
                                }
                            });

                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Travel Feed (G0 Rapid)")
                                    .small()
                                    .strong()
                                    .color(Color32::from_rgb(245, 185, 85)),
                            );
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut self.feed_tool_travel_mult)
                                        .range(0.01..=f64::MAX)
                                        .speed(0.05)
                                        .suffix("x")
                                        .fixed_decimals(2),
                                );
                                for m in [1.5_f64, 2.0, 3.0, 5.0, 10.0] {
                                    if ui
                                        .selectable_label(
                                            (self.feed_tool_travel_mult - m).abs() < 0.01,
                                            format!("{m}x"),
                                        )
                                        .clicked()
                                    {
                                        self.feed_tool_travel_mult = m;
                                    }
                                }
                            });
                        }
                        FeedRateMode::SetExact => {
                            ui.label(
                                RichText::new("Drawing Feed (G1 / G2 / G3) — No limit")
                                    .small()
                                    .strong()
                                    .color(Color32::from_rgb(130, 195, 248)),
                            );
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut self.feed_tool_draw_exact)
                                        .range(1.0..=f64::MAX)
                                        .speed(100.0)
                                        .suffix(" mm/min"),
                                );
                                for f in [2000.0_f64, 4000.0, 8000.0, 15000.0] {
                                    if ui
                                        .selectable_label(
                                            (self.feed_tool_draw_exact - f).abs() < 1.0,
                                            format!("{f:.0}"),
                                        )
                                        .clicked()
                                    {
                                        self.feed_tool_draw_exact = f;
                                    }
                                }
                            });

                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Travel Feed (G0 Rapid) — No limit")
                                    .small()
                                    .strong()
                                    .color(Color32::from_rgb(245, 185, 85)),
                            );
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut self.feed_tool_travel_exact)
                                        .range(1.0..=f64::MAX)
                                        .speed(100.0)
                                        .suffix(" mm/min"),
                                );
                                for f in [4000.0_f64, 8000.0, 15000.0, 30000.0] {
                                    if ui
                                        .selectable_label(
                                            (self.feed_tool_travel_exact - f).abs() < 1.0,
                                            format!("{f:.0}"),
                                        )
                                        .clicked()
                                    {
                                        self.feed_tool_travel_exact = f;
                                    }
                                }
                            });
                        }
                    }

                    ui.add_space(4.0);
                    ui.checkbox(
                        &mut self.feed_tool_skip_z,
                        "Keep Z-only plunge feed unchanged (safer)",
                    );

                    ui.separator();

                    let has_editor_code = !self.gcode_text.trim().is_empty();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                has_editor_code,
                                egui::Button::new(RichText::new("Apply to Open NC / G-Code").strong()),
                            )
                            .clicked()
                        {
                            apply_current = true;
                        }
                        if ui
                            .button(RichText::new("Boost .nc File(s)...").strong())
                            .on_hover_text("Select one or more .nc / .gcode files on disk to boost and save")
                            .clicked()
                        {
                            boost_disk_files = true;
                        }
                    });

                    if !self.feed_tool_status.is_empty() {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&self.feed_tool_status)
                                .small()
                                .color(Color32::from_rgb(75, 215, 165)),
                        );
                    }
                });

            self.feed_tool_open = open;

            let (draw_param, travel_param) = match self.feed_tool_mode {
                FeedRateMode::Multiply => (self.feed_tool_draw_mult, self.feed_tool_travel_mult),
                FeedRateMode::SetExact => (self.feed_tool_draw_exact, self.feed_tool_travel_exact),
            };

            if apply_current {
                let res = adjust_nc_feed_rate(
                    &self.gcode_text,
                    self.feed_tool_mode,
                    draw_param,
                    travel_param,
                    self.feed_tool_skip_z,
                );
                if res.total_modified_count == 0 {
                    self.feed_tool_status =
                        "No F-rate commands found (use 'Set Exact' to insert them).".to_string();
                } else {
                    self.gcode_text = res.gcode;
                    self.manual_gcode_mode = true;
                    self.gcode_dirty = false;
                    let (segs, stats) = parse_gcode(&self.gcode_text, &self.pen, &self.bed);
                    self.segments = segs;
                    self.stats = stats;
                    let msg = format!(
                        "Updated {} draw + {} travel F-rates — Est: {}",
                        res.draw_modified_count,
                        res.travel_modified_count,
                        self.stats.formatted_time()
                    );
                    self.feed_tool_status = msg.clone();
                    self.set_toast(msg, false);
                }
            }

            if boost_disk_files {
                if let Some(paths) = rfd::FileDialog::new()
                    .set_title("Select .nc / G-Code File(s) to Boost Feed Rate")
                    .add_filter("NC / G-Code", &["nc", "ngc", "gcode", "gc", "tap", "cnc"])
                    .pick_files()
                {
                    if paths.len() == 1 {
                        let src = &paths[0];
                        match fs::read_to_string(src) {
                            Ok(text) => {
                                let res = adjust_nc_feed_rate(
                                    &text,
                                    self.feed_tool_mode,
                                    draw_param,
                                    travel_param,
                                    self.feed_tool_skip_z,
                                );
                                let stem = src
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("job");
                                let ext = src
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .unwrap_or("nc");
                                let default_out = format!("{stem}_fast.{ext}");
                                let mut save_dlg = rfd::FileDialog::new()
                                    .set_title("Save Boosted .nc File")
                                    .set_file_name(&default_out)
                                    .add_filter("NC / G-Code", &["nc", "gcode", "ngc", "tap"]);
                                if let Some(parent) = src.parent() {
                                    save_dlg = save_dlg.set_directory(parent);
                                }
                                if let Some(out_path) = save_dlg.save_file() {
                                    match fs::write(&out_path, &res.gcode) {
                                        Ok(()) => {
                                            let msg = format!(
                                                "Saved '{}' ({} draw + {} travel F-rates)",
                                                out_path
                                                    .file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or("output.nc"),
                                                res.draw_modified_count,
                                                res.travel_modified_count
                                            );
                                            self.feed_tool_status = msg.clone();
                                            self.set_toast(msg, false);
                                        }
                                        Err(e) => {
                                            let msg = format!("Failed to write file: {e}");
                                            self.feed_tool_status = msg.clone();
                                            self.set_toast(msg, true);
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                let msg = format!("Failed to read file: {e}");
                                self.feed_tool_status = msg.clone();
                                self.set_toast(msg, true);
                            }
                        }
                    } else if !paths.is_empty() {
                        let mut ok_files = 0usize;
                        let mut total_draw = 0usize;
                        let mut total_travel = 0usize;
                        for src in &paths {
                            if let Ok(text) = fs::read_to_string(src) {
                                let res = adjust_nc_feed_rate(
                                    &text,
                                    self.feed_tool_mode,
                                    draw_param,
                                    travel_param,
                                    self.feed_tool_skip_z,
                                );
                                let stem = src
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("job");
                                let ext = src
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .unwrap_or("nc");
                                let out_path = src.with_file_name(format!("{stem}_fast.{ext}"));
                                if fs::write(&out_path, &res.gcode).is_ok() {
                                    ok_files += 1;
                                    total_draw += res.draw_modified_count;
                                    total_travel += res.travel_modified_count;
                                }
                            }
                        }
                        let msg = format!(
                            "Batch boosted {ok_files}/{} files ({total_draw} draw + {total_travel} travel F-rates)",
                            paths.len()
                        );
                        self.feed_tool_status = msg.clone();
                        self.set_toast(msg, false);
                    }
                }
            }
        }

        // ============================================================
        // 7. MUSIC FILE -> G-CODE CONVERTER WINDOW
        // ============================================================
        if self.music_file_tool_open {
            let mut open = self.music_file_tool_open;
            let mut pick_file = false;
            let mut reanalyze_audio = false;
            let mut action_load_gcode = false;
            let mut action_save_gcode = false;
            let mut action_to_notes = false;
            let mut action_sing_now = false;

            // Refresh cached G-code preview stats whenever options/file changed
            if self.music_preview_dirty {
                if let Some(ref loaded) = self.loaded_music_file {
                    let pen_up = self.pen_up_gcode();
                    let (_, stats) = generate_gcode_from_music_file(
                        loaded,
                        &self.music_import_opts,
                        &self.music,
                        &pen_up,
                    );
                    self.music_preview_stats = Some(stats);
                } else {
                    self.music_preview_stats = None;
                }
                self.music_preview_dirty = false;
            }

            egui::Window::new("Music File -> G-Code")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(500.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(
                            "Convert MIDI (.mid/.midi), Audio (.mp3/.wav/.ogg/.flac/.m4a/.aac), RTTTL, or .txt music files into GRBL stepper motor G-code.",
                        )
                        .small()
                        .color(Color32::from_rgb(175, 195, 215)),
                    );
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                self.music_file_rx.is_none(),
                                egui::Button::new(
                                    RichText::new("Choose Music File...")
                                        .strong()
                                        .color(Color32::from_rgb(120, 235, 175)),
                                ),
                            )
                            .clicked()
                        {
                            pick_file = true;
                        }
                        if self.music_file_rx.is_some() {
                            ui.spinner();
                            ui.label(
                                RichText::new("Decoding & analyzing audio...")
                                    .color(Color32::from_rgb(245, 200, 100)),
                            );
                        } else {
                            ui.label(
                                RichText::new("or drag & drop a music file onto the window")
                                    .small()
                                    .color(Color32::from_rgb(130, 148, 166)),
                            );
                        }
                    });

                    if !self.music_file_status.is_empty() {
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(&self.music_file_status)
                                .small()
                                .color(Color32::from_rgb(150, 210, 255)),
                        );
                    }

                    if let Some(ref loaded) = self.loaded_music_file {
                        ui.add_space(6.0);
                        egui::Frame::group(ui.style())
                            .fill(Color32::from_rgb(18, 24, 32))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(&loaded.filename).strong());
                                    ui.separator();
                                    ui.label(
                                        RichText::new(loaded.kind.label())
                                            .small()
                                            .color(Color32::from_rgb(120, 220, 165)),
                                    );
                                    if loaded.duration_sec > 0.0 {
                                        let m = (loaded.duration_sec as u64) / 60;
                                        let s = (loaded.duration_sec as u64) % 60;
                                        ui.separator();
                                        ui.label(
                                            RichText::new(format!("Length: {m}:{s:02}"))
                                                .small(),
                                        );
                                    }
                                    if loaded.kind != MusicFileKind::TextNotes {
                                        ui.separator();
                                        ui.label(
                                            RichText::new(format!(
                                                "~{:.0} BPM | {} notes",
                                                loaded.detected_bpm,
                                                loaded.notes.len()
                                            ))
                                            .small(),
                                        );
                                    }
                                });
                            });

                        // MIDI-specific track selector
                        if loaded.kind == MusicFileKind::Midi && !loaded.tracks.is_empty() {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label("MIDI Track:");
                                let selected_label = match self.music_import_opts.selected_track {
                                    None => "All Melodic Tracks (Auto)".to_string(),
                                    Some(idx) => loaded
                                        .tracks
                                        .iter()
                                        .find(|t| t.index == idx)
                                        .map(|t| format!("{} ({} notes)", t.name, t.note_count))
                                        .unwrap_or_else(|| format!("Track {}", idx + 1)),
                                };
                                egui::ComboBox::from_id_salt("music_midi_track_combo")
                                    .selected_text(selected_label)
                                    .width(240.0)
                                    .show_ui(ui, |ui| {
                                        if ui
                                            .selectable_value(
                                                &mut self.music_import_opts.selected_track,
                                                None,
                                                "All Melodic Tracks (Auto)",
                                            )
                                            .changed()
                                        {
                                            self.music_preview_dirty = true;
                                        }
                                        for trk in &loaded.tracks {
                                            let lbl = format!(
                                                "{} ({} notes){}",
                                                trk.name,
                                                trk.note_count,
                                                if trk.is_percussion { " [Drums]" } else { "" }
                                            );
                                            if ui
                                                .selectable_value(
                                                    &mut self.music_import_opts.selected_track,
                                                    Some(trk.index),
                                                    lbl,
                                                )
                                                .changed()
                                            {
                                                self.music_preview_dirty = true;
                                            }
                                        }
                                    });
                                if ui
                                    .checkbox(
                                        &mut self.music_import_opts.skip_percussion,
                                        "Skip Drums (Ch 10)",
                                    )
                                    .changed()
                                {
                                    self.music_preview_dirty = true;
                                }
                            });
                        }

                        // Audio-specific pitch detection controls
                        if loaded.kind == MusicFileKind::Audio {
                            ui.add_space(6.0);
                            egui::Frame::group(ui.style())
                                .fill(Color32::from_rgb(20, 26, 36))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Audio Pitch Detection (YIN)")
                                            .small()
                                            .strong(),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.label("Silence Gate:");
                                        ui.add(
                                            egui::Slider::new(
                                                &mut self.music_import_opts.audio_silence_db,
                                                -50.0..=-14.0,
                                            )
                                            .suffix(" dB"),
                                        );
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Min Note Length:");
                                        ui.add(
                                            egui::Slider::new(
                                                &mut self.music_import_opts.audio_min_note_ms,
                                                30.0..=250.0,
                                            )
                                            .suffix(" ms"),
                                        );
                                    });
                                    ui.horizontal(|ui| {
                                        if ui.button("Re-analyze Audio").clicked() {
                                            reanalyze_audio = true;
                                        }
                                        ui.label(
                                            RichText::new(
                                                "Tip: Pure melodies / vocals / piano work best for audio pitch detection.",
                                            )
                                            .small()
                                            .color(Color32::from_rgb(145, 165, 185)),
                                        );
                                    });
                                });
                        }

                        // Stepper G-Code conversion settings
                        if loaded.kind != MusicFileKind::TextNotes {
                            ui.add_space(6.0);
                            egui::Frame::group(ui.style())
                                .fill(Color32::from_rgb(20, 26, 34))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Stepper G-Code Options")
                                            .small()
                                            .strong(),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Voices:");
                                        if ui
                                            .selectable_value(
                                                &mut self.music_import_opts.voice_mode,
                                                MusicVoiceMode::SingleAxis,
                                                "1-Voice Melody",
                                            )
                                            .changed()
                                        {
                                            self.music_preview_dirty = true;
                                        }
                                        if loaded.kind == MusicFileKind::Midi
                                            && ui
                                                .selectable_value(
                                                    &mut self.music_import_opts.voice_mode,
                                                    MusicVoiceMode::DualAxisXY,
                                                    "2-Voice X+Y Harmony",
                                                )
                                                .on_hover_text(
                                                    "Plays melody on X and harmony/bass on Y simultaneously!",
                                                )
                                                .changed()
                                        {
                                            self.music_preview_dirty = true;
                                        }
                                    });

                                    if self.music_import_opts.voice_mode
                                        == MusicVoiceMode::SingleAxis
                                    {
                                        ui.horizontal(|ui| {
                                            ui.label("Axis:");
                                            for ax in MusicAxis::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut self.music.axis,
                                                        ax,
                                                        ax.label(),
                                                    )
                                                    .changed()
                                                {
                                                    self.music_preview_dirty = true;
                                                }
                                            }
                                        });
                                    }

                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Transpose:");
                                        if ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut self.music_import_opts.transpose_semitones,
                                                    -24..=24,
                                                )
                                                .suffix(" st"),
                                            )
                                            .changed()
                                        {
                                            self.music_preview_dirty = true;
                                        }
                                        if ui.small_button("-1 Oct").clicked() {
                                            self.music_import_opts.transpose_semitones =
                                                (self.music_import_opts.transpose_semitones - 12)
                                                    .clamp(-24, 24);
                                            self.music_preview_dirty = true;
                                        }
                                        if ui.small_button("0").clicked() {
                                            self.music_import_opts.transpose_semitones = 0;
                                            self.music_preview_dirty = true;
                                        }
                                        if ui.small_button("+1 Oct").clicked() {
                                            self.music_import_opts.transpose_semitones =
                                                (self.music_import_opts.transpose_semitones + 12)
                                                    .clamp(-24, 24);
                                            self.music_preview_dirty = true;
                                        }
                                    });

                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Speed:");
                                        if ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut self.music_import_opts.speed_scale,
                                                    0.25..=2.5,
                                                )
                                                .suffix("x"),
                                            )
                                            .changed()
                                        {
                                            self.music_preview_dirty = true;
                                        }
                                        if ui.small_button("1x").clicked() {
                                            self.music_import_opts.speed_scale = 1.0;
                                            self.music_preview_dirty = true;
                                        }
                                    });

                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Trim (0=Full):");
                                        if ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut self.music_import_opts.max_duration_sec,
                                                )
                                                .range(0.0..=600.0)
                                                .speed(1.0)
                                                .suffix(" s"),
                                            )
                                            .changed()
                                        {
                                            self.music_preview_dirty = true;
                                        }
                                        ui.separator();
                                        ui.label("Gap:");
                                        if ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut self.music_import_opts.gap_ms,
                                                )
                                                .range(0.0..=80.0)
                                                .speed(1.0)
                                                .suffix(" ms"),
                                            )
                                            .changed()
                                        {
                                            self.music_preview_dirty = true;
                                        }
                                    });

                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Travel:");
                                        if ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut self.music.max_travel_mm,
                                                )
                                                .range(20.0..=250.0)
                                                .speed(1.0)
                                                .suffix(" mm"),
                                            )
                                            .changed()
                                        {
                                            self.music_preview_dirty = true;
                                        }
                                        ui.separator();
                                        ui.label("Steps/mm:");
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut self.music.steps_per_mm)
                                                    .range(10.0..=1000.0)
                                                    .speed(1.0),
                                            )
                                            .changed()
                                        {
                                            self.music_preview_dirty = true;
                                        }
                                    });
                                });
                        }

                        if let Some(ref st) = self.music_preview_stats {
                            ui.add_space(5.0);
                            let mins = (st.duration_sec as u64) / 60;
                            let secs = (st.duration_sec as u64) % 60;
                            let dual_str = if st.dual_voice_events > 0 {
                                format!(" | {} 2-voice chords", st.dual_voice_events)
                            } else {
                                String::new()
                            };
                            ui.label(
                                RichText::new(format!(
                                    "Output: {} note slices{} | Play time: {}:{:02} | {} G-code lines",
                                    st.note_events, dual_str, mins, secs, st.gcode_lines
                                ))
                                .small()
                                .color(Color32::from_rgb(120, 235, 175)),
                            );
                        }

                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button(
                                    RichText::new("Load into G-Code Editor")
                                        .strong()
                                        .color(Color32::from_rgb(130, 225, 175)),
                                )
                                .clicked()
                            {
                                action_load_gcode = true;
                            }
                            if ui.button("Save .gcode / .nc...").clicked() {
                                action_save_gcode = true;
                            }
                            if ui
                                .button("To Stepper Notes")
                                .on_hover_text(
                                    "Load extracted melody into the editable Stepper Music notes box",
                                )
                                .clicked()
                            {
                                action_to_notes = true;
                            }
                            if ui
                                .add_enabled(
                                    grbl_state.connected && !grbl_state.streaming,
                                    egui::Button::new("Sing Now!"),
                                )
                                .clicked()
                            {
                                action_sing_now = true;
                            }
                        });
                    }
                });

            self.music_file_tool_open = open;

            if pick_file {
                self.pick_music_file_dialog();
            }

            if reanalyze_audio {
                if let Some(ref mut loaded) = self.loaded_music_file {
                    reanalyze_loaded_audio(loaded, &self.music_import_opts);
                    self.music_file_status = format!(
                        "Re-analyzed '{}': {} notes detected",
                        loaded.filename,
                        loaded.notes.len()
                    );
                    self.music_preview_dirty = true;
                }
            }

            if action_load_gcode {
                if let Some(ref loaded) = self.loaded_music_file {
                    let pen_up = self.pen_up_gcode();
                    let (cmds, stats) = generate_gcode_from_music_file(
                        loaded,
                        &self.music_import_opts,
                        &self.music,
                        &pen_up,
                    );
                    self.gcode_text = cmds.join("\n");
                    self.gcode_dirty = false;
                    self.manual_gcode_mode = true;
                    let (segs, plot_stats) = parse_gcode(&self.gcode_text, &self.pen, &self.bed);
                    self.segments = segs;
                    self.stats = plot_stats;
                    self.loaded_file_label = format!("Music: {}", loaded.filename);
                    self.workspace = Workspace::Gcode;
                    self.code_view_mode = CodeViewMode::Gcode;
                    self.music_file_tool_open = false;
                    self.set_toast(
                        format!(
                            "Converted '{}' -> {} G-code lines ({} notes)",
                            loaded.filename, stats.gcode_lines, stats.note_events
                        ),
                        false,
                    );
                }
            }

            if action_save_gcode {
                if let Some(ref loaded) = self.loaded_music_file {
                    let pen_up = self.pen_up_gcode();
                    let (cmds, stats) = generate_gcode_from_music_file(
                        loaded,
                        &self.music_import_opts,
                        &self.music,
                        &pen_up,
                    );
                    let stem = loaded
                        .path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("music");
                    let default_name = format!("{stem}_stepper.gcode");
                    let mut dlg = rfd::FileDialog::new()
                        .set_title("Save Stepper Music G-Code")
                        .set_file_name(&default_name)
                        .add_filter("G-Code (.gcode)", &["gcode"])
                        .add_filter("NC File (.nc)", &["nc"]);
                    if let Some(parent) = loaded.path.parent() {
                        dlg = dlg.set_directory(parent);
                    }
                    if let Some(out_path) = dlg.save_file() {
                        match fs::write(&out_path, cmds.join("\n")) {
                            Ok(()) => {
                                let msg = format!(
                                    "Saved {} G-code lines to '{}'",
                                    stats.gcode_lines,
                                    out_path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("music.gcode")
                                );
                                self.music_file_status = msg.clone();
                                self.set_toast(msg, false);
                            }
                            Err(e) => {
                                let msg = format!("Failed to save G-code: {e}");
                                self.music_file_status = msg.clone();
                                self.set_toast(msg, true);
                            }
                        }
                    }
                }
            }

            if action_to_notes {
                if let Some(ref loaded) = self.loaded_music_file {
                    let notes_text =
                        export_music_file_to_notes_text(loaded, &self.music_import_opts);
                    self.music.notes_text = notes_text;
                    self.music.bpm =
                        (loaded.detected_bpm * self.music_import_opts.speed_scale).clamp(60.0, 240.0)
                            as u32;
                    let msg = format!("Loaded notes from '{}' into Stepper Music", loaded.filename);
                    self.music_file_status = msg.clone();
                    self.set_toast(msg, false);
                }
            }

            if action_sing_now {
                if let Some(ref loaded) = self.loaded_music_file {
                    let pen_up = self.pen_up_gcode();
                    let (cmds, _) = generate_gcode_from_music_file(
                        loaded,
                        &self.music_import_opts,
                        &self.music,
                        &pen_up,
                    );
                    self.grbl.send_batch(cmds);
                    self.set_toast(format!("Singing '{}'!", loaded.filename), false);
                }
            }
        }

        // Auto-save whenever any setting changes (debounced 400ms)
        let fp = self.settings_fingerprint();
        if self.last_settings_hash == 0 {
            self.last_settings_hash = fp;
        } else if fp != self.last_settings_hash
            && self.last_settings_save.elapsed() >= std::time::Duration::from_millis(400)
        {
            self.last_settings_hash = fp;
            self.last_settings_save = Instant::now();
            self.persist_now();
        }
    }
}
