use egui::{Color32, RichText, ScrollArea, TextEdit, TextureHandle, Ui, Vec2};

use crate::grbl::{GrblController, GrblSharedState, LogDirection, MachineStatus};
use crate::music::{MusicAxis, MusicSettings, SONG_PRESETS};
use crate::persistence::PlotterProfile;
use crate::sketch::{SketchFont, SketchShape};
use crate::types::{
    BedSettings, PaperPreset, PenMechanism, PenSettings, TransformSettings, VectorDocument,
    VectorQuality,
};
use crate::ui::canvas::CanvasTool;
use crate::ui::icons::{icon_button, icon_button_sized, icon_tab, tip_icon, Icon};
use crate::vectorizer::{DetailPreset, LoadedRasterImage, VectorizeMode, VectorizeSettings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Features,
    Sketch,
    Control,
    Machine,
}

#[derive(Debug, Clone)]
pub struct SketchState {
    pub tool: CanvasTool,
    pub text_input: String,
    pub font: SketchFont,
    pub text_width_mm: f64,
    pub shape: SketchShape,
    pub shape_width_mm: f64,
    pub shape_height_mm: f64,
}

impl Default for SketchState {
    fn default() -> Self {
        Self {
            tool: CanvasTool::Select,
            text_input: "Ink Code".to_string(),
            font: SketchFont::Arial,
            text_width_mm: 80.0,
            shape: SketchShape::Rectangle,
            shape_width_mm: 60.0,
            shape_height_mm: 60.0,
        }
    }
}

#[derive(Default)]
pub struct LeftPanelActions {
    pub open_image_dialog: bool,
    pub open_svg_dialog: bool,
    pub export_svg_dialog: bool,
    pub revectorize_now: bool,
    pub rebuild_gcode_now: bool,
    pub auto_otsu: bool,
    pub center_on_bed: bool,
    pub fit_bed_view: bool,
    pub send_pen_up: bool,
    pub send_pen_down: bool,
    pub send_pen_tap: bool,
    pub send_frame: bool,
    pub restore_last_pos: bool,
    pub dismiss_last_pos: bool,
    pub load_profile: Option<String>,
    pub save_profile: Option<String>,
    pub delete_profile: Option<String>,
    pub add_sketch_text: bool,
    pub add_sketch_shape: bool,
    pub play_music: bool,
    pub load_music_to_editor: bool,
    pub load_music_txt: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn draw_left_panel(
    ui: &mut Ui,
    active_tab: &mut LeftTab,
    grbl: &GrblController,
    grbl_state: &GrblSharedState,
    console_input: &mut String,
    console_history: &mut Vec<String>,
    history_idx: &mut Option<usize>,
    history_draft: &mut String,
    last_session_pos: Option<[f64; 3]>,
    jog_step_mm: &mut f64,
    jog_feed: &mut u32,
    raster_img: &Option<LoadedRasterImage>,
    orig_tex: &Option<TextureHandle>,
    proc_tex: &Option<TextureHandle>,
    vec_settings: &mut VectorizeSettings,
    vector_doc: &VectorDocument,
    last_vec_ms: f64,
    bed: &mut BedSettings,
    transform: &mut TransformSettings,
    pen: &mut PenSettings,
    profiles: &[PlotterProfile],
    active_profile: &mut String,
    profile_name_input: &mut String,
    sketch: &mut SketchState,
    music: &mut MusicSettings,
) -> LeftPanelActions {
    let mut actions = LeftPanelActions::default();

    // SolidWorks-style CommandManager Tabs
    ui.horizontal(|ui| {
        icon_tab(ui, active_tab, LeftTab::Features, Icon::Layers, "Features");
        icon_tab(ui, active_tab, LeftTab::Sketch, Icon::PenNib, "Sketch");
        icon_tab(ui, active_tab, LeftTab::Control, Icon::Sliders, "Control");
        icon_tab(ui, active_tab, LeftTab::Machine, Icon::Gear, "Machine");
    });
    ui.separator();

    match active_tab {
        LeftTab::Features => {
            draw_image_to_vector_body(
                ui,
                raster_img,
                orig_tex,
                proc_tex,
                vec_settings,
                vector_doc,
                last_vec_ms,
                &mut actions,
            );
            ui.add_space(6.0);
            draw_placement_section(ui, transform, &mut actions);
        }
        LeftTab::Sketch => {
            draw_sketch_tab(ui, sketch, &mut actions);
        }
        LeftTab::Control => {
            draw_grbl_control_tab(
                ui,
                grbl,
                grbl_state,
                console_input,
                console_history,
                history_idx,
                history_draft,
                last_session_pos,
                jog_step_mm,
                jog_feed,
                &mut actions,
            );
        }
        LeftTab::Machine => {
            draw_machine_setup_tab(
                ui,
                grbl,
                grbl_state,
                bed,
                transform,
                pen,
                profiles,
                active_profile,
                profile_name_input,
                music,
                &mut actions,
            );
        }
    }

    actions
}

fn paint_tool_tile(
    ui: &mut Ui,
    active: bool,
    label: &str,
    tooltip: &str,
    draw_fn: impl FnOnce(&egui::Painter, egui::Rect, Color32),
) -> bool {
    let size = Vec2::new(72.0, 44.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if active {
            Color32::from_rgb(38, 108, 175)
        } else if resp.hovered() {
            Color32::from_rgb(44, 56, 70)
        } else {
            Color32::from_rgb(28, 36, 46)
        };
        let border = if active {
            egui::Stroke::new(1.5_f32, Color32::from_rgb(130, 200, 255))
        } else {
            egui::Stroke::new(1.0_f32, Color32::from_rgb(52, 64, 78))
        };
        ui.painter().rect(rect, 4.0, bg, border, egui::StrokeKind::Middle);
        let fg = if active {
            Color32::WHITE
        } else {
            Color32::from_rgb(210, 222, 235)
        };
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.top() + 15.0),
            Vec2::splat(18.0),
        );
        draw_fn(ui.painter(), icon_rect, fg);
        ui.painter().text(
            egui::pos2(rect.center().x, rect.bottom() - 8.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(10.5),
            fg,
        );
    }
    resp.on_hover_text(tooltip).clicked()
}

fn paint_shape_tile(ui: &mut Ui, active: bool, shape: SketchShape) -> bool {
    let size = Vec2::new(72.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if active {
            Color32::from_rgb(38, 108, 175)
        } else if resp.hovered() {
            Color32::from_rgb(44, 56, 70)
        } else {
            Color32::from_rgb(28, 36, 46)
        };
        let border = if active {
            egui::Stroke::new(1.5_f32, Color32::from_rgb(130, 200, 255))
        } else {
            egui::Stroke::new(1.0_f32, Color32::from_rgb(52, 64, 78))
        };
        ui.painter().rect(rect, 4.0, bg, border, egui::StrokeKind::Middle);
        let fg = if active {
            Color32::WHITE
        } else {
            Color32::from_rgb(210, 222, 235)
        };
        let stroke = egui::Stroke::new(1.5_f32, fg);
        let c = rect.center();
        let rx = 11.0_f32;
        let ry = 9.0_f32;
        let p = ui.painter();
        match shape {
            SketchShape::Rectangle => {
                p.rect_stroke(
                    egui::Rect::from_center_size(c, Vec2::new(rx * 2.0, ry * 1.8)),
                    0.0,
                    stroke,
                    egui::StrokeKind::Middle,
                );
            }
            SketchShape::RoundedRect => {
                p.rect_stroke(
                    egui::Rect::from_center_size(c, Vec2::new(rx * 2.0, ry * 1.8)),
                    4.0,
                    stroke,
                    egui::StrokeKind::Middle,
                );
            }
            SketchShape::Circle => {
                p.circle_stroke(c, ry, stroke);
            }
            SketchShape::Triangle => {
                let pts = [
                    egui::pos2(c.x, c.y - ry),
                    egui::pos2(c.x + rx, c.y + ry),
                    egui::pos2(c.x - rx, c.y + ry),
                    egui::pos2(c.x, c.y - ry),
                ];
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], stroke);
                }
            }
            SketchShape::Hexagon => {
                let pts: Vec<egui::Pos2> = (0..=6)
                    .map(|i| {
                        let a = (i as f32 / 6.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_6;
                        egui::pos2(c.x + a.cos() * rx, c.y + a.sin() * ry)
                    })
                    .collect();
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], stroke);
                }
            }
            SketchShape::Star => {
                let pts: Vec<egui::Pos2> = (0..=10)
                    .map(|i| {
                        let r = if i % 2 == 0 { ry * 1.1 } else { ry * 0.45 };
                        let a = (i as f32 / 10.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                        egui::pos2(c.x + a.cos() * r, c.y + a.sin() * r)
                    })
                    .collect();
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], stroke);
                }
            }
            SketchShape::Line => {
                p.line_segment(
                    [egui::pos2(c.x - rx, c.y + ry * 0.7), egui::pos2(c.x + rx, c.y - ry * 0.7)],
                    stroke,
                );
            }
            SketchShape::Arrow => {
                p.line_segment([egui::pos2(c.x - rx, c.y), egui::pos2(c.x + rx, c.y)], stroke);
                p.line_segment([egui::pos2(c.x + rx - 5.0, c.y - 5.0), egui::pos2(c.x + rx, c.y)], stroke);
                p.line_segment([egui::pos2(c.x + rx - 5.0, c.y + 5.0), egui::pos2(c.x + rx, c.y)], stroke);
            }
        }
    }
    resp.on_hover_text(shape.label()).clicked()
}

fn draw_sketch_tab(ui: &mut Ui, sketch: &mut SketchState, actions: &mut LeftPanelActions) {
    // 1. MS Paint-style Tools Ribbon (4 icon tiles)
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tools").strong());
            tip_icon(
                ui,
                "MS Paint-style tools: Select/Move items, Pencil to free-draw, Text (A) to drop text on the bed, or Eraser to click-delete.",
            );
        });
        ui.horizontal_wrapped(|ui| {
            if paint_tool_tile(
                ui,
                sketch.tool == CanvasTool::Select,
                "Select",
                "Select, move, resize & rotate items on the bed",
                |p, r, fg| {
                    let s = egui::Stroke::new(1.5_f32, fg);
                    let pts = [
                        egui::pos2(r.left() + 3.0, r.top() + 2.0),
                        egui::pos2(r.left() + 3.0, r.bottom() - 2.0),
                        egui::pos2(r.center().x, r.bottom() - 6.0),
                        egui::pos2(r.right() - 2.0, r.center().y + 1.0),
                        egui::pos2(r.left() + 3.0, r.top() + 2.0),
                    ];
                    for w in pts.windows(2) {
                        p.line_segment([w[0], w[1]], s);
                    }
                },
            ) {
                sketch.tool = CanvasTool::Select;
            }
            if paint_tool_tile(
                ui,
                sketch.tool == CanvasTool::Pencil,
                "Pencil",
                "Freehand draw directly on the bed canvas",
                |p, r, fg| {
                    let s = egui::Stroke::new(1.6_f32, fg);
                    p.line_segment(
                        [egui::pos2(r.left() + 3.0, r.bottom() - 3.0), egui::pos2(r.right() - 3.0, r.top() + 3.0)],
                        s,
                    );
                    p.circle_filled(egui::pos2(r.left() + 3.0, r.bottom() - 3.0), 1.8, fg);
                },
            ) {
                sketch.tool = CanvasTool::Pencil;
            }
            if paint_tool_tile(
                ui,
                sketch.tool == CanvasTool::Text,
                "Text",
                "Click anywhere on the bed to place a Text Block",
                |p, r, fg| {
                    p.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        "A",
                        egui::FontId::proportional(16.0),
                        fg,
                    );
                },
            ) {
                sketch.tool = CanvasTool::Text;
            }
            if paint_tool_tile(
                ui,
                sketch.tool == CanvasTool::Eraser,
                "Eraser",
                "Click any item on the bed to delete it",
                |p, r, fg| {
                    let s = egui::Stroke::new(1.5_f32, fg);
                    let box_r = egui::Rect::from_center_size(r.center(), Vec2::new(13.0, 9.0));
                    p.rect_stroke(box_r, 2.0, s, egui::StrokeKind::Middle);
                    p.line_segment(
                        [egui::pos2(r.center().x, box_r.top()), egui::pos2(r.center().x, box_r.bottom())],
                        s,
                    );
                },
            ) {
                sketch.tool = CanvasTool::Eraser;
            }
        });
    });

    ui.add_space(4.0);

    // 2. MS Paint-style Shapes Palette (drawn shape tiles)
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Shapes").strong());
            tip_icon(
                ui,
                "Pick a shape and drag on the bed canvas to draw it, or click 'Place' for exact W × H size.",
            );
        });
        ui.horizontal_wrapped(|ui| {
            for &s in &SketchShape::ALL {
                if paint_shape_tile(ui, sketch.tool == CanvasTool::Shape(s), s) {
                    sketch.shape = s;
                    sketch.tool = CanvasTool::Shape(s);
                }
            }
        });
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.label("W:");
            ui.add(
                egui::DragValue::new(&mut sketch.shape_width_mm)
                    .range(5.0..=1000.0)
                    .speed(1.0)
                    .suffix(" mm"),
            );
            ui.label("H:");
            ui.add(
                egui::DragValue::new(&mut sketch.shape_height_mm)
                    .range(5.0..=1000.0)
                    .speed(1.0)
                    .suffix(" mm"),
            );
            if icon_button(ui, Icon::Plus, "Place").clicked() {
                sketch.tool = CanvasTool::Select;
                actions.add_sketch_shape = true;
            }
        });
    });

    ui.add_space(4.0);

    // 3. Text Block & Fonts
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Text & Fonts").strong());
            tip_icon(
                ui,
                "Type text and choose a font, then click on the bed with the Text tool (or click 'Add Text'). Right-click any text on the bed to edit it later.",
            );
        });
        ui.add(
            TextEdit::multiline(&mut sketch.text_input)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text("Type text here..."),
        );
        ui.horizontal(|ui| {
            ui.label("Font:");
            egui::ComboBox::from_id_salt("sketch_font_combo")
                .selected_text(sketch.font.label())
                .width(ui.available_width() - 8.0)
                .show_ui(ui, |ui| {
                    for f in SketchFont::ALL {
                        ui.selectable_value(&mut sketch.font, f, f.label());
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label("Width:");
            ui.add(
                egui::DragValue::new(&mut sketch.text_width_mm)
                    .range(10.0..=500.0)
                    .speed(1.0)
                    .suffix(" mm"),
            );
            if icon_button(ui, Icon::Plus, "Add Text").clicked() {
                sketch.tool = CanvasTool::Select;
                actions.add_sketch_text = true;
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_grbl_control_tab(
    ui: &mut Ui,
    grbl: &GrblController,
    state: &GrblSharedState,
    console_input: &mut String,
    console_history: &mut Vec<String>,
    history_idx: &mut Option<usize>,
    history_draft: &mut String,
    last_session_pos: Option<[f64; 3]>,
    jog_step_mm: &mut f64,
    jog_feed: &mut u32,
    actions: &mut LeftPanelActions,
) {
    // 1. Machine Status & DRO Readout (LaserGRBL style)
    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(22, 28, 36))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (badge_col, txt_col) = match state.status {
                    MachineStatus::Idle => (Color32::from_rgb(39, 174, 96), Color32::WHITE),
                    MachineStatus::Run | MachineStatus::Jog => {
                        (Color32::from_rgb(41, 128, 185), Color32::WHITE)
                    }
                    MachineStatus::Hold => (Color32::from_rgb(243, 156, 18), Color32::BLACK),
                    MachineStatus::Alarm => (Color32::from_rgb(192, 57, 43), Color32::WHITE),
                    MachineStatus::Home => (Color32::from_rgb(142, 68, 173), Color32::WHITE),
                    _ => (Color32::from_rgb(75, 85, 99), Color32::WHITE),
                };

                egui::Frame::new()
                    .fill(badge_col)
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(RichText::new(state.status.label()).strong().color(txt_col));
                    });

                if !state.limit_pins.is_empty() {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(192, 57, 43))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("LIMIT: {}", state.limit_pins))
                                    .small()
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.monospace(format!("F: {:.0}", state.feed_rate));
                });
            });

            ui.add_space(4.0);
            ui.columns(3, |cols| {
                cols[0].monospace(
                    RichText::new(format!("X: {:>7.2}", state.mpos[0]))
                        .size(13.5)
                        .color(Color32::from_rgb(255, 130, 120)),
                );
                cols[1].monospace(
                    RichText::new(format!("Y: {:>7.2}", state.mpos[1]))
                        .size(13.5)
                        .color(Color32::from_rgb(120, 235, 160)),
                );
                cols[2].monospace(
                    RichText::new(format!("Z: {:>7.2}", state.mpos[2]))
                        .size(13.5)
                        .color(Color32::from_rgb(120, 195, 255)),
                );
            });
        });

    // Resume Last Session Position Banner
    if let Some(pos) = last_session_pos {
        ui.add_space(4.0);
        egui::Frame::group(ui.style())
            .fill(Color32::from_rgb(24, 38, 52))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Last Pos: X{:.1} Y{:.1} Z{:.1}",
                            pos[0], pos[1], pos[2]
                        ))
                        .small()
                        .color(Color32::from_rgb(140, 205, 255)),
                    );
                    tip_icon(
                        ui,
                        "Restores your work coordinates (G92) to where the plotter was when you last closed Ink Code.",
                    );
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(state.connected, egui::Button::new("Restore Position (G92)"))
                        .clicked()
                    {
                        actions.restore_last_pos = true;
                    }
                    if ui.small_button("Dismiss").clicked() {
                        actions.dismiss_last_pos = true;
                    }
                });
            });
    }

    ui.add_space(6.0);

    // 2. GRBL Console Log (like LaserGRBL's left command stream box)
    ui.horizontal(|ui| {
        ui.label(RichText::new("GRBL Console").strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Clear").clicked() {
                grbl.clear_logs();
            }
        });
    });

    let console_h = (ui.available_height() - 285.0).max(120.0);
    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(14, 18, 23))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("grbl_console_scroll")
                .max_height(console_h)
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for entry in &state.logs {
                        let (prefix, color) = match entry.direction {
                            LogDirection::Tx => ("> ", Color32::from_rgb(96, 185, 255)),
                            LogDirection::Rx => ("< ", Color32::from_rgb(110, 225, 150)),
                            LogDirection::Info => ("• ", Color32::from_rgb(180, 192, 205)),
                            LogDirection::Error => ("! ", Color32::from_rgb(245, 100, 95)),
                        };
                        ui.monospace(
                            RichText::new(format!("{prefix}{}", entry.message))
                                .size(11.5)
                                .color(color),
                        );
                    }
                });
        });

    // "Type gcode here" box with Up/Down command history
    ui.horizontal(|ui| {
        let resp = ui.add(
            TextEdit::singleline(console_input)
                .hint_text("Type G-code here (Up/Down for history)...")
                .desired_width(ui.available_width() - 56.0),
        );
        if resp.has_focus() && !console_history.is_empty() {
            let up = ui.input(|i| i.key_pressed(egui::Key::ArrowUp));
            let down = ui.input(|i| i.key_pressed(egui::Key::ArrowDown));
            if up {
                match *history_idx {
                    None => {
                        *history_draft = console_input.clone();
                        let idx = console_history.len() - 1;
                        *history_idx = Some(idx);
                        *console_input = console_history[idx].clone();
                    }
                    Some(idx) if idx > 0 => {
                        let next = idx - 1;
                        *history_idx = Some(next);
                        *console_input = console_history[next].clone();
                    }
                    _ => {}
                }
            } else if down {
                if let Some(idx) = *history_idx {
                    if idx + 1 < console_history.len() {
                        let next = idx + 1;
                        *history_idx = Some(next);
                        *console_input = console_history[next].clone();
                    } else {
                        *history_idx = None;
                        *console_input = history_draft.clone();
                    }
                }
            }
        }
        let enter_pressed = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Send").clicked() || enter_pressed {
            let cmd = console_input.trim().to_string();
            if !cmd.is_empty() {
                if console_history.last().map(|s| s.as_str()) != Some(&cmd) {
                    console_history.push(cmd.clone());
                    if console_history.len() > 50 {
                        console_history.remove(0);
                    }
                }
                *history_idx = None;
                history_draft.clear();
                grbl.send_line(cmd);
                console_input.clear();
            }
            resp.request_focus();
        }
    });

    ui.add_space(6.0);

    // 3. LaserGRBL-style Jog Pad + Pen Lift Controls
    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(22, 28, 36))
        .show(ui, |ui| {
            ui.label(RichText::new("Manual Jog & Pen Control").strong());
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                // 3x3 Jog Pad
                ui.vertical(|ui| {
                    let btn = Vec2::new(42.0, 32.0);
                    let s = *jog_step_mm;
                    let f = *jog_feed;
                    let jog = |dx: f64, dy: f64| {
                        grbl.send_line(format!("$J=G91 G21 X{dx:.2} Y{dy:.2} F{f}"));
                    };

                    ui.horizontal(|ui| {
                        if icon_button_sized(ui, btn, Icon::ArrowUpLeft, "").clicked() {
                            jog(-s, s);
                        }
                        if icon_button_sized(ui, btn, Icon::ArrowUp, "Y+").clicked() {
                            jog(0.0, s);
                        }
                        if icon_button_sized(ui, btn, Icon::ArrowUpRight, "").clicked() {
                            jog(s, s);
                        }
                    });
                    ui.horizontal(|ui| {
                        if icon_button_sized(ui, btn, Icon::ArrowLeft, "X-").clicked() {
                            jog(-s, 0.0);
                        }
                        if icon_button_sized(ui, btn, Icon::Home, "")
                            .on_hover_text("Go to Origin (G0 X0 Y0)")
                            .clicked()
                        {
                            grbl.send_line("G90 G0 X0 Y0");
                        }
                        if icon_button_sized(ui, btn, Icon::ArrowRight, "X+").clicked() {
                            jog(s, 0.0);
                        }
                    });
                    ui.horizontal(|ui| {
                        if icon_button_sized(ui, btn, Icon::ArrowDownLeft, "").clicked() {
                            jog(-s, -s);
                        }
                        if icon_button_sized(ui, btn, Icon::ArrowDown, "Y-").clicked() {
                            jog(0.0, -s);
                        }
                        if icon_button_sized(ui, btn, Icon::ArrowDownRight, "").clicked() {
                            jog(s, -s);
                        }
                    });
                });

                ui.separator();

                // Pen Actuator Controls (Pen Plotter replacement for Laser Focus/Fire!)
                ui.vertical(|ui| {
                    let pbtn = Vec2::new(ui.available_width().max(115.0), 32.0);
                    if icon_button_sized(ui, pbtn, Icon::ArrowUp, "Pen UP").clicked() {
                        actions.send_pen_up = true;
                    }
                    if icon_button_sized(ui, pbtn, Icon::ArrowDown, "Pen DOWN").clicked() {
                        actions.send_pen_down = true;
                    }
                    if icon_button_sized(ui, pbtn, Icon::PenNib, "Pen Tap Test")
                        .on_hover_text("Lower pen briefly then lift")
                        .clicked()
                    {
                        actions.send_pen_tap = true;
                    }
                });
            });

            ui.add_space(6.0);

            // Step Size & Jog Speed Controls
            ui.horizontal(|ui| {
                ui.label("Step:");
                for &step in &[0.1, 1.0, 5.0, 10.0, 50.0] {
                    ui.selectable_value(jog_step_mm, step, format!("{step}"));
                }
                ui.label("mm");
                tip_icon(ui, "Distance in millimeters moved per jog pad button click.");
            });
            ui.horizontal(|ui| {
                ui.label("Jog Speed:");
                ui.add(
                    egui::DragValue::new(jog_feed)
                        .range(100..=6000)
                        .speed(25.0)
                        .suffix(" mm/min"),
                );
                tip_icon(ui, "Feed rate (mm/min) used when manually jogging X/Y axes. Click to type or drag.");
            });
        });

    ui.add_space(6.0);

    // 4. Custom Quick-Action Strip (LaserGRBL bottom-left button strip)
    ui.horizontal_wrapped(|ui| {
        if icon_button(ui, Icon::Home, "Home ($H)")
            .on_hover_text("Run GRBL Homing Cycle")
            .clicked()
        {
            grbl.send_line("$H");
        }
        if icon_button(ui, Icon::Unlock, "Unlock ($X)")
            .on_hover_text("Clear GRBL Alarm Lock")
            .clicked()
        {
            grbl.send_line("$X");
        }
        if icon_button(ui, Icon::Target, "Zero XY")
            .on_hover_text("Set current position as Work Origin (G92 X0 Y0)")
            .clicked()
        {
            grbl.send_line("G92 X0 Y0");
        }
        if icon_button(ui, Icon::Frame, "Frame")
            .on_hover_text("Trace job bounding box with Pen UP")
            .clicked()
        {
            actions.send_frame = true;
        }
        if icon_button(ui, Icon::Bolt, "Reset")
            .on_hover_text("GRBL Soft Reset (Ctrl-X)")
            .clicked()
        {
            grbl.soft_reset();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_machine_setup_tab(
    ui: &mut Ui,
    grbl: &GrblController,
    state: &GrblSharedState,
    bed: &mut BedSettings,
    transform: &mut TransformSettings,
    pen: &mut PenSettings,
    profiles: &[PlotterProfile],
    active_profile: &mut String,
    profile_name_input: &mut String,
    music: &mut MusicSettings,
    actions: &mut LeftPanelActions,
) {
    // 1. Homing & Limit Switches (Dedicated Card)
    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(20, 27, 35))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Homing & Limit Switches").strong());
                tip_icon(
                    ui,
                    "Configure GRBL hard limits ($21) so motion stops immediately on switch contact, homing ($22), switch polarity ($5), and homing corner ($23).",
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (txt, col) = if state.limit_pins.is_empty() {
                        ("Switches: Clear", Color32::from_rgb(46, 204, 113))
                    } else {
                        ("TRIGGERED", Color32::from_rgb(231, 76, 60))
                    };
                    let badge_txt = if state.limit_pins.is_empty() {
                        txt.to_string()
                    } else {
                        format!("{txt}: {}", state.limit_pins)
                    };
                    ui.label(RichText::new(badge_txt).small().strong().color(col));
                });
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        state.connected,
                        egui::Button::new("Enable Limits & Homing ($21=1, $22=1)"),
                    )
                    .clicked()
                {
                    grbl.send_batch(vec!["$21=1".into(), "$22=1".into()]);
                }
                if ui
                    .add_enabled(state.connected, egui::Button::new("Disable Limits ($21=0)"))
                    .clicked()
                {
                    grbl.send_line("$21=0");
                }
            });

            ui.horizontal(|ui| {
                ui.label("Switch Wiring:");
                if ui
                    .add_enabled(state.connected, egui::Button::new("NO ($5=0)"))
                    .on_hover_text("Normally Open limit switches (most common)")
                    .clicked()
                {
                    grbl.send_line("$5=0");
                }
                if ui
                    .add_enabled(state.connected, egui::Button::new("NC ($5=1)"))
                    .on_hover_text("Normally Closed limit switches")
                    .clicked()
                {
                    grbl.send_line("$5=1");
                }
            });

            ui.horizontal(|ui| {
                ui.label("Home Corner:");
                for &(label, mask) in &[("BL", 3), ("BR", 2), ("TL", 1), ("TR", 0)] {
                    if ui
                        .add_enabled(state.connected, egui::Button::new(label))
                        .on_hover_text(format!("Set GRBL homing direction mask $23={mask}"))
                        .clicked()
                    {
                        grbl.send_line(format!("$23={mask}"));
                    }
                }
                tip_icon(
                    ui,
                    "Sets GRBL $23 homing direction mask: BL (Bottom-Left), BR (Bottom-Right), TL (Top-Left), TR (Top-Right).",
                );
            });

            ui.horizontal(|ui| {
                if ui
                    .add_enabled_ui(state.connected, |ui| icon_button(ui, Icon::Home, "Home Now ($H)"))
                    .inner
                    .clicked()
                {
                    grbl.send_line("$H");
                }
                if ui
                    .add_enabled_ui(state.connected, |ui| icon_button(ui, Icon::Unlock, "Unlock ($X)"))
                    .inner
                    .clicked()
                {
                    grbl.send_line("$X");
                }
                if ui
                    .add_enabled(state.connected, egui::Button::new("Pull-Off 3mm ($27=3)"))
                    .on_hover_text("Backs off 3 mm after touching a limit switch")
                    .clicked()
                {
                    grbl.send_line("$27=3");
                }
            });
        });

    ui.add_space(6.0);

    // 2. Machine Bed, Pen Actuator & Profiles
    draw_plotter_layout_body(
        ui,
        bed,
        transform,
        pen,
        profiles,
        active_profile,
        profile_name_input,
        actions,
    );

    ui.add_space(6.0);

    // 3. Stepper Music (Sing) (Dedicated Card)
    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(20, 27, 35))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Stepper Music (Sing)").strong());
                tip_icon(
                    ui,
                    "Play musical notes on your stepper motors! Enter notes (C4, F#4, R for pause, :beats for length) or load a .txt file. Moves safely up/down within your Travel window (default 10 cm) with Pen UP.",
                );
            });

            ui.add(
                TextEdit::multiline(&mut music.notes_text)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text("C4 D4 E4 F4 G4:2 R:1 ..."),
            );

            // Quick Piano Note Buttons
            ui.horizontal_wrapped(|ui| {
                for &note in &["C4", "D4", "E4", "F4", "G4", "A4", "B4", "C5", "R"] {
                    if ui.small_button(note).clicked() {
                        if !music.notes_text.is_empty() && !music.notes_text.ends_with(' ') {
                            music.notes_text.push(' ');
                        }
                        music.notes_text.push_str(note);
                    }
                }
                if ui.small_button("Clear").clicked() {
                    music.notes_text.clear();
                }
            });

            // Song Presets
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Songs:").small());
                for &(name, notes) in SONG_PRESETS {
                    if ui.small_button(name).clicked() {
                        music.notes_text = notes.to_string();
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut music.bpm, 60..=240).text("BPM"));
                tip_icon(ui, "Tempo in beats per minute.");
            });

            ui.horizontal(|ui| {
                ui.label("Travel:");
                ui.add(egui::Slider::new(&mut music.max_travel_mm, 20.0..=200.0).suffix(" mm"));
                tip_icon(
                    ui,
                    "Max oscillation range (default 100 mm = 10 cm up and 10 cm down) so the plotter never moves too far.",
                );
            });

            ui.horizontal(|ui| {
                ui.label("Steps/mm:");
                ui.add(
                    egui::DragValue::new(&mut music.steps_per_mm)
                        .range(10.0..=1000.0)
                        .speed(1.0),
                );
                egui::ComboBox::from_id_salt("music_axis_combo")
                    .selected_text(music.axis.label())
                    .width(105.0)
                    .show_ui(ui, |ui| {
                        for ax in MusicAxis::ALL {
                            ui.selectable_value(&mut music.axis, ax, ax.label());
                        }
                    });
                tip_icon(
                    ui,
                    "Match your GRBL $100/$101 steps/mm for accurate pitch and choose which axis sings.",
                );
            });

            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled_ui(
                        state.connected && !state.streaming && !music.notes_text.trim().is_empty(),
                        |ui| icon_button(ui, Icon::Play, "Sing!"),
                    )
                    .inner
                    .clicked()
                {
                    actions.play_music = true;
                }
                if ui
                    .add_enabled(!music.notes_text.trim().is_empty(), egui::Button::new("To G-Code"))
                    .on_hover_text("Load the generated singing G-code into the G-Code Editor")
                    .clicked()
                {
                    actions.load_music_to_editor = true;
                }
                if icon_button(ui, Icon::FolderOpen, "Load .txt")
                    .on_hover_text("Load a .txt file of musical notes")
                    .clicked()
                {
                    actions.load_music_txt = true;
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_image_to_vector_body(
    ui: &mut Ui,
    raster_img: &Option<LoadedRasterImage>,
    orig_tex: &Option<TextureHandle>,
    proc_tex: &Option<TextureHandle>,
    settings: &mut VectorizeSettings,
    vector_doc: &VectorDocument,
    last_vec_ms: f64,
    actions: &mut LeftPanelActions,
) {
            // File load buttons
            ui.horizontal(|ui| {
                if icon_button(ui, Icon::FolderOpen, "Open PNG / JPEG").clicked() {
                    actions.open_image_dialog = true;
                }
                if icon_button(ui, Icon::FolderOpen, "Open SVG").clicked() {
                    actions.open_svg_dialog = true;
                }
            });

            if let Some(img) = raster_img {
                ui.label(
                    RichText::new(format!(
                        "{} ({}×{} px → working {}×{})",
                        img.file_name,
                        img.original_width,
                        img.original_height,
                        img.work_width,
                        img.work_height
                    ))
                    .small()
                    .color(Color32::from_rgb(150, 195, 240)),
                );

                // Side-by-side Original vs Thresholded Preview (LaserGRBL Raster Import look!)
                ui.add_space(4.0);
                ui.columns(2, |cols| {
                    cols[0].label(RichText::new("Original").small().strong());
                    if let Some(tex) = orig_tex {
                        let aspect = tex.aspect_ratio();
                        let w = cols[0].available_width().min(155.0);
                        let h = (w / aspect).min(115.0);
                        cols[0].image((tex.id(), Vec2::new(h * aspect, h)));
                    }
                    cols[1].label(RichText::new("Processed B&W").small().strong());
                    if let Some(tex) = proc_tex {
                        let aspect = tex.aspect_ratio();
                        let w = cols[1].available_width().min(155.0);
                        let h = (w / aspect).min(115.0);
                        cols[1].image((tex.id(), Vec2::new(h * aspect, h)));
                    }
                });
            } else {
                ui.add_space(6.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label("Load a PNG, JPEG, BMP, or WebP image to trace it into clean pen-plotter vectors and G-code.");
                });
            }

            ui.add_space(6.0);
            let mut changed = false;

            // Vectorization Mode
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("1. Conversion Mode").strong());
                    tip_icon(
                        ui,
                        "Algorithm used to trace the image into pen-plotter strokes (outlines, edges, single-line centerline, or hatching).",
                    );
                });
                egui::ComboBox::from_id_salt("vec_mode_combo")
                    .selected_text(settings.mode.label())
                    .width(ui.available_width() - 8.0)
                    .show_ui(ui, |ui| {
                        for mode in VectorizeMode::ALL {
                            if ui
                                .selectable_value(&mut settings.mode, mode, mode.label())
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                ui.label(
                    RichText::new(settings.mode.description())
                        .small()
                        .color(Color32::from_rgb(160, 175, 190)),
                );
            });

            ui.add_space(4.0);

            // Image Pre-Processing & Quality Presets
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("2. Detail Preset & Threshold").strong());
                    tip_icon(
                        ui,
                        "Quickly pick Low (fast & clean), Medium (balanced), or High (fine detail) settings, or fine-tune in Advanced Settings.",
                    );
                });

                ui.horizontal(|ui| {
                    ui.label("Quality:");
                    let active_preset = settings.matching_preset();
                    for preset in DetailPreset::ALL {
                        let selected = active_preset == Some(preset);
                        if ui.selectable_label(selected, preset.label()).clicked() {
                            settings.apply_preset(preset);
                            changed = true;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    changed |= ui
                        .add(egui::Slider::new(&mut settings.threshold, 1..=254).text("Threshold"))
                        .changed();
                    if ui
                        .add_enabled(raster_img.is_some(), egui::Button::new("Auto"))
                        .on_hover_text("Compute optimal Otsu threshold")
                        .clicked()
                    {
                        actions.auto_otsu = true;
                    }
                    tip_icon(
                        ui,
                        "Brightness cutoff (1–254) separating black (drawn) from white (background). Higher values include lighter grays.",
                    );
                });
            });

            ui.add_space(4.0);

            // Advanced Settings (collapsed by default)
            egui::Frame::group(ui.style()).show(ui, |ui| {
                egui::CollapsingHeader::new(RichText::new("Advanced Settings").strong())
                    .id_salt("img_vec_advanced_settings")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Image Conditioning").small().strong());
                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut settings.brightness, -100..=100)
                                        .text("Brightness"),
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Shifts overall image brightness (-100 to +100) before thresholding.",
                            );
                        });
                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut settings.contrast, 0.2..=3.0)
                                        .text("Contrast"),
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Stretches or compresses tonal contrast (0.2–3.0) to sharpen separation between dark and light areas.",
                            );
                        });
                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut settings.blur_radius, 0..=4)
                                        .text("Denoise Blur"),
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Blur radius (0–4 px) applied before tracing to remove speckles and grain.",
                            );
                        });
                        ui.horizontal(|ui| {
                            changed |=
                                ui.checkbox(&mut settings.invert, "Invert Dark / Light").changed();
                            tip_icon(
                                ui,
                                "Swaps dark and light pixels so bright areas are traced instead of dark areas.",
                            );
                        });

                        ui.separator();
                        ui.label(RichText::new("Vector Path Refinement").small().strong());

                        let is_hatch = matches!(
                            settings.mode,
                            VectorizeMode::HorizontalHatch | VectorizeMode::CrossHatchShading
                        );

                        if !is_hatch {
                            ui.horizontal(|ui| {
                                changed |= ui
                                    .add(
                                        egui::Slider::new(
                                            &mut settings.simplify_epsilon,
                                            0.0..=6.0,
                                        )
                                        .text("Simplify (RDP)"),
                                    )
                                    .changed();
                                tip_icon(
                                    ui,
                                    "Ramer-Douglas-Peucker tolerance (px). Higher values reduce point count at the cost of fine detail.",
                                );
                            });
                            ui.horizontal(|ui| {
                                changed |= ui
                                    .add(
                                        egui::Slider::new(&mut settings.smooth_passes, 0..=3)
                                            .text("Smooth"),
                                    )
                                    .changed();
                                tip_icon(
                                    ui,
                                    "Chaikin corner-smoothing passes (0–3) applied to traced polylines.",
                                );
                            });
                        }

                        if settings.mode == VectorizeMode::OutlineContours {
                            ui.horizontal(|ui| {
                                changed |= ui
                                    .checkbox(&mut settings.fill_outlines, "Add Solid Hatch Fill")
                                    .changed();
                                tip_icon(
                                    ui,
                                    "Fills closed outline contours with parallel hatch lines.",
                                );
                            });
                        }

                        if is_hatch || settings.fill_outlines {
                            ui.horizontal(|ui| {
                                changed |= ui
                                    .add(
                                        egui::Slider::new(
                                            &mut settings.hatch_spacing_px,
                                            2.0..=24.0,
                                        )
                                        .text("Line Spacing (px)"),
                                    )
                                    .changed();
                                tip_icon(
                                    ui,
                                    "Pixel spacing between adjacent hatch lines. Smaller values produce denser shading.",
                                );
                            });
                        }

                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(
                                    egui::Slider::new(
                                        &mut settings.min_path_length_px,
                                        0.0..=40.0,
                                    )
                                    .text("Min Path Len (px)"),
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Discards tiny isolated paths shorter than this length (px) to reduce pen-up/down chatter.",
                            );
                        });
                    });
            });

            if changed && raster_img.is_some() {
                actions.revectorize_now = true;
            }

            ui.add_space(6.0);

            // Stats & Export SVG / Generate G-Code
            egui::Frame::group(ui.style())
                .fill(Color32::from_rgb(20, 30, 38))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Vector: {} paths | {} pts ({:.1} ms)",
                            vector_doc.polylines.len(),
                            vector_doc.point_count(),
                            last_vec_ms
                        ))
                        .monospace()
                        .color(Color32::from_rgb(80, 220, 175)),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled_ui(!vector_doc.is_empty(), |ui| {
                                icon_button(ui, Icon::Save, "Export Vector (.svg)")
                            })
                            .inner
                            .clicked()
                        {
                            actions.export_svg_dialog = true;
                        }
                        if ui
                            .add_enabled_ui(!vector_doc.is_empty(), |ui| {
                                icon_button(ui, Icon::Gear, "Update G-Code")
                            })
                            .inner
                            .clicked()
                        {
                            actions.rebuild_gcode_now = true;
                        }
                    });
                });
}

fn draw_placement_section(
    ui: &mut Ui,
    transform: &mut TransformSettings,
    actions: &mut LeftPanelActions,
) {
    let mut dirty = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Placement & Sizing").strong());
            tip_icon(
                ui,
                "Choose a standard paper preset (A3–A6), 1:1 scale, or custom dimensions.",
            );
        });
        egui::ComboBox::from_id_salt("feat_paper_preset_combo")
            .selected_text(transform.paper_preset.label())
            .width(ui.available_width() - 8.0)
            .show_ui(ui, |ui| {
                for preset in PaperPreset::ALL {
                    if ui
                        .selectable_value(&mut transform.paper_preset, preset, preset.label())
                        .changed()
                    {
                        if let Some((pw, ph)) = preset.dimensions_mm() {
                            transform.custom_width_mm = pw;
                            transform.custom_height_mm = ph;
                        }
                        dirty = true;
                    }
                }
            });
        ui.horizontal(|ui| {
            ui.label("W:");
            if ui
                .add(
                    egui::DragValue::new(&mut transform.custom_width_mm)
                        .range(0.0..=2000.0)
                        .speed(1.0)
                        .suffix(" mm"),
                )
                .changed()
            {
                transform.paper_preset = PaperPreset::CustomFree;
                dirty = true;
            }
            ui.label("H:");
            if ui
                .add(
                    egui::DragValue::new(&mut transform.custom_height_mm)
                        .range(0.0..=2000.0)
                        .speed(1.0)
                        .suffix(" mm"),
                )
                .changed()
            {
                transform.paper_preset = PaperPreset::CustomFree;
                dirty = true;
            }
            if ui.small_button("Center").clicked() {
                actions.center_on_bed = true;
            }
        });
        ui.horizontal(|ui| {
            dirty |= ui
                .checkbox(&mut transform.keep_aspect_ratio, "Lock Aspect")
                .changed();
            dirty |= ui.checkbox(&mut transform.mirror_h, "Flip H").changed();
            dirty |= ui.checkbox(&mut transform.mirror_v, "Flip V").changed();
        });
    });
    if dirty {
        actions.rebuild_gcode_now = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_plotter_layout_body(
    ui: &mut Ui,
    bed: &mut BedSettings,
    transform: &mut TransformSettings,
    pen: &mut PenSettings,
    profiles: &[PlotterProfile],
    active_profile: &mut String,
    profile_name_input: &mut String,
    actions: &mut LeftPanelActions,
) {
    let mut dirty = false;

    {
            // 0. Saved Plotter & Layout Profiles
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Plotter Profiles").strong());
                    tip_icon(
                        ui,
                        "Save and load named presets for your Bed, Layout, and Pen settings.",
                    );
                });
                ui.horizontal(|ui| {
                    let selected_label = if active_profile.is_empty() {
                        "Select profile..."
                    } else {
                        active_profile.as_str()
                    };
                    egui::ComboBox::from_id_salt("plotter_profile_combo")
                        .selected_text(selected_label)
                        .width(ui.available_width() - 62.0)
                        .show_ui(ui, |ui| {
                            for p in profiles {
                                if ui
                                    .selectable_label(*active_profile == p.name, &p.name)
                                    .clicked()
                                {
                                    actions.load_profile = Some(p.name.clone());
                                    *profile_name_input = p.name.clone();
                                }
                            }
                        });
                    if ui
                        .add_enabled(!active_profile.is_empty(), egui::Button::new("Delete"))
                        .clicked()
                    {
                        actions.delete_profile = Some(active_profile.clone());
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(profile_name_input)
                            .hint_text("Profile name...")
                            .desired_width(ui.available_width() - 68.0),
                    );
                    if ui
                        .add_enabled(
                            !profile_name_input.trim().is_empty(),
                            egui::Button::new("Save"),
                        )
                        .clicked()
                    {
                        actions.save_profile = Some(profile_name_input.trim().to_string());
                    }
                });
            });

            ui.add_space(4.0);

            // 1. Machine Bed & Placement (Essentials)
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(RichText::new("Machine Bed (mm)").strong());
                ui.horizontal(|ui| {
                    ui.label("Bed W:");
                    dirty |= ui
                        .add(
                            egui::DragValue::new(&mut bed.width_mm)
                                .range(50.0..=2000.0)
                                .speed(2.0),
                        )
                        .changed();
                    ui.label("H:");
                    dirty |= ui
                        .add(
                            egui::DragValue::new(&mut bed.height_mm)
                                .range(50.0..=2000.0)
                                .speed(2.0),
                        )
                        .changed();
                    tip_icon(
                        ui,
                        "Printable X width and Y height of your plotter bed in millimeters. Click to type or drag.",
                    );
                });
                ui.horizontal(|ui| {
                    if ui.small_button("A3 (420×297)").clicked() {
                        bed.width_mm = 420.0;
                        bed.height_mm = 297.0;
                        actions.fit_bed_view = true;
                        dirty = true;
                    }
                    if ui.small_button("A4 (297×210)").clicked() {
                        bed.width_mm = 297.0;
                        bed.height_mm = 210.0;
                        actions.fit_bed_view = true;
                        dirty = true;
                    }
                    if ui.small_button("300×300").clicked() {
                        bed.width_mm = 300.0;
                        bed.height_mm = 300.0;
                        actions.fit_bed_view = true;
                        dirty = true;
                    }
                });
            });

            ui.add_space(4.0);

            // 2. Placement & Sizing
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Placement & Sizing").strong());
                    tip_icon(
                        ui,
                        "Choose a standard paper preset (A3–A6), 1:1 scale, or custom dimensions.",
                    );
                });

                egui::ComboBox::from_id_salt("paper_preset_combo")
                    .selected_text(transform.paper_preset.label())
                    .width(ui.available_width() - 8.0)
                    .show_ui(ui, |ui| {
                        for preset in PaperPreset::ALL {
                            if ui
                                .selectable_value(&mut transform.paper_preset, preset, preset.label())
                                .changed()
                            {
                                if let Some((pw, ph)) = preset.dimensions_mm() {
                                    transform.custom_width_mm = pw;
                                    transform.custom_height_mm = ph;
                                }
                                dirty = true;
                            }
                        }
                    });

                ui.horizontal(|ui| {
                    ui.label("Center X:");
                    dirty |= ui
                        .add(egui::DragValue::new(&mut transform.anchor_x).speed(1.0))
                        .changed();
                    ui.label("Y:");
                    dirty |= ui
                        .add(egui::DragValue::new(&mut transform.anchor_y).speed(1.0))
                        .changed();
                    if ui.small_button("Center").clicked() {
                        actions.center_on_bed = true;
                    }
                    tip_icon(
                        ui,
                        "X and Y coordinates (mm) of the design center on the bed. Click to type or drag.",
                    );
                });

                ui.horizontal(|ui| {
                    ui.label("Width:");
                    if ui
                        .add(
                            egui::DragValue::new(&mut transform.custom_width_mm)
                                .range(0.0..=2000.0)
                                .speed(1.0)
                                .suffix(" mm"),
                        )
                        .changed()
                    {
                        transform.paper_preset = PaperPreset::CustomFree;
                        dirty = true;
                    }
                    ui.label("Height:");
                    if ui
                        .add(
                            egui::DragValue::new(&mut transform.custom_height_mm)
                                .range(0.0..=2000.0)
                                .speed(1.0)
                                .suffix(" mm"),
                        )
                        .changed()
                    {
                        transform.paper_preset = PaperPreset::CustomFree;
                        dirty = true;
                    }
                    tip_icon(
                        ui,
                        "Target bounding box width and height (mm) on the bed. Click to type or drag.",
                    );
                });
            });

            ui.add_space(4.0);

            // 3. Pen Actuator (Essentials)
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Pen Actuator & Speed").strong());
                    tip_icon(
                        ui,
                        "Selects how your plotter lifts the pen: Servo PWM (M3 S...), Z-Axis stepper (G0/G1 Z), or both.",
                    );
                });

                egui::ComboBox::from_id_salt("pen_mech_combo")
                    .selected_text(pen.mechanism.label())
                    .width(ui.available_width() - 8.0)
                    .show_ui(ui, |ui| {
                        for mech in PenMechanism::ALL {
                            if ui
                                .selectable_value(&mut pen.mechanism, mech, mech.label())
                                .changed()
                            {
                                dirty = true;
                            }
                        }
                    });

                if matches!(
                    pen.mechanism,
                    PenMechanism::ServoPwm | PenMechanism::CombinedServoAndZ
                ) {
                    ui.horizontal(|ui| {
                        ui.label("Pen UP:");
                        dirty |= ui
                            .add(TextEdit::singleline(&mut pen.pen_up_cmd).desired_width(72.0))
                            .changed();
                        ui.label("DOWN:");
                        dirty |= ui
                            .add(TextEdit::singleline(&mut pen.pen_down_cmd).desired_width(72.0))
                            .changed();
                        tip_icon(
                            ui,
                            "GRBL commands sent to raise and lower the pen (e.g. M3 S0 and M3 S90).",
                        );
                    });
                }

                if matches!(
                    pen.mechanism,
                    PenMechanism::ZAxis | PenMechanism::CombinedServoAndZ
                ) {
                    ui.horizontal(|ui| {
                        dirty |= ui
                            .add(
                                egui::Slider::new(&mut pen.z_up_mm, -50.0..=50.0)
                                    .text("Z Up")
                                    .suffix(" mm"),
                            )
                            .changed();
                        tip_icon(ui, "Z-axis height (mm) when the pen is lifted for travel.");
                    });
                    ui.horizontal(|ui| {
                        dirty |= ui
                            .add(
                                egui::Slider::new(&mut pen.z_down_mm, -50.0..=50.0)
                                    .text("Z Down")
                                    .suffix(" mm"),
                            )
                            .changed();
                        tip_icon(ui, "Z-axis height (mm) when the pen is lowered onto the paper.");
                    });
                }

                ui.horizontal(|ui| {
                    ui.label("Draw Feed:");
                    dirty |= ui
                        .add(
                            egui::DragValue::new(&mut pen.feed_rate)
                                .range(100..=10000)
                                .speed(25.0)
                                .suffix(" mm/m"),
                        )
                        .changed();
                    tip_icon(
                        ui,
                        "Speed (mm/min) while the pen is down and drawing. Click to type or drag.",
                    );
                });
            });

            ui.add_space(4.0);

            // 4. Advanced Settings (Collapsed by default)
            egui::Frame::group(ui.style()).show(ui, |ui| {
                egui::CollapsingHeader::new(RichText::new("Advanced Settings").strong())
                    .id_salt("plotter_advanced_settings")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Grid & Layout").small().strong());
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut bed.snap_to_grid, "Snap to Grid");
                            tip_icon(
                                ui,
                                "Snaps design dragging on the bed canvas to the nearest grid increment.",
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Slider::new(&mut bed.grid_size_mm, 1.0..=100.0)
                                    .text("Grid")
                                    .suffix(" mm"),
                            );
                            tip_icon(
                                ui,
                                "Spacing in millimeters between grid lines and snap increments.",
                            );
                        });
                        ui.horizontal(|ui| {
                            dirty |= ui
                                .checkbox(&mut transform.keep_aspect_ratio, "Lock Aspect")
                                .changed();
                            tip_icon(
                                ui,
                                "Preserves original width-to-height proportions when resizing.",
                            );
                        });
                        ui.horizontal(|ui| {
                            dirty |= ui
                                .add(
                                    egui::Slider::new(&mut transform.margin_mm, 0.0..=100.0)
                                        .text("Margin")
                                        .suffix(" mm"),
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Inner padding (mm) reserved inside paper presets.",
                            );
                        });
                        ui.horizontal(|ui| {
                            dirty |= ui
                                .add(
                                    egui::Slider::new(&mut transform.rotation_deg, 0.0..=360.0)
                                        .text("Rotate")
                                        .suffix("°"),
                                )
                                .changed();
                            if ui.small_button("+90°").clicked() {
                                transform.rotation_deg = (transform.rotation_deg + 90.0) % 360.0;
                                dirty = true;
                            }
                            tip_icon(
                                ui,
                                "Rotates the design around its center in degrees (0–360°).",
                            );
                        });
                        ui.horizontal(|ui| {
                            dirty |= ui.checkbox(&mut transform.mirror_h, "Flip H").changed();
                            dirty |= ui.checkbox(&mut transform.mirror_v, "Flip V").changed();
                            tip_icon(
                                ui,
                                "Mirrors the design horizontally (X) or vertically (Y).",
                            );
                        });

                        ui.separator();
                        ui.label(RichText::new("G-Code & Timing").small().strong());

                        ui.horizontal(|ui| {
                            dirty |= ui
                                .add(
                                    egui::Slider::new(&mut pen.dwell_sec, 0.0..=1.5)
                                        .text("Pen Dwell")
                                        .suffix(" s"),
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Pause duration (seconds) after pen up/down so the actuator settles before moving.",
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Travel Feed:");
                            dirty |= ui
                                .add(
                                    egui::DragValue::new(&mut pen.travel_rate)
                                        .range(200..=12000)
                                        .speed(25.0)
                                        .suffix(" mm/m"),
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Speed (mm/min) for rapid travel moves when the pen is up. Click to type or drag.",
                            );
                        });
                        ui.horizontal(|ui| {
                            dirty |= ui
                                .add(
                                    egui::Slider::new(&mut pen.pen_tip_mm, 0.1..=5.0)
                                        .text("Pen Tip")
                                        .suffix(" mm"),
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Physical pen tip width (mm) used for preview stroke thickness and hatch spacing.",
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("SVG Quality:");
                            egui::ComboBox::from_id_salt("svg_qual_combo")
                                .selected_text(pen.quality.label())
                                .show_ui(ui, |ui| {
                                    for q in VectorQuality::ALL {
                                        ui.selectable_value(&mut pen.quality, q, q.label());
                                    }
                                });
                            tip_icon(
                                ui,
                                "Curve subdivision accuracy when importing SVG Bezier paths.",
                            );
                        });
                        ui.horizontal(|ui| {
                            dirty |= ui
                                .checkbox(&mut pen.optimize_paths, "Optimize Path Order (Min Travel)")
                                .changed();
                            tip_icon(
                                ui,
                                "Reorders and reverses strokes using nearest-neighbor sorting to minimize pen-up travel.",
                            );
                        });
                        ui.horizontal(|ui| {
                            dirty |= ui
                                .checkbox(&mut pen.fill_shapes, "Hatch-Fill Closed Shapes")
                                .changed();
                            tip_icon(
                                ui,
                                "Automatically fills closed vector shapes with parallel hatch lines in G-Code.",
                            );
                        });
                        ui.horizontal(|ui| {
                            dirty |= ui
                                .checkbox(
                                    &mut pen.return_home_at_end,
                                    "Return to Origin (X0 Y0) at End",
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Moves the pen back to X0 Y0 after finishing the plot.",
                            );
                        });
                        ui.horizontal(|ui| {
                            dirty |= ui
                                .checkbox(
                                    &mut pen.disable_motors_at_end,
                                    "Disable Steppers (M84) at End",
                                )
                                .changed();
                            tip_icon(
                                ui,
                                "Sends M84 at job end to power off stepper motors.",
                            );
                        });
                    });
            });
    }

    if dirty {
        actions.rebuild_gcode_now = true;
    }
}
