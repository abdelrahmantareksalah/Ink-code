use egui::{Color32, RichText, ScrollArea, TextEdit, Ui, Vec2};

use crate::grbl::{GrblController, GrblSharedState, LogDirection, MachineStatus};
use crate::ui::icons::{icon_button, icon_button_sized, tip_icon, Icon};
use crate::ui::theme::ThemePalette;

#[derive(Default)]
pub struct ControlPanelActions {
    pub send_pen_up: bool,
    pub send_pen_down: bool,
    pub send_pen_tap: bool,
    pub send_frame: bool,
    pub restore_last_pos: bool,
    pub dismiss_last_pos: bool,
}

#[derive(Default)]
pub struct StepperMusicActions {
    pub play_music: bool,
    pub load_music_to_editor: bool,
    pub load_music_txt: bool,
    pub open_music_file_tool: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn draw_grbl_control_panel(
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
) -> ControlPanelActions {
    let mut actions = ControlPanelActions::default();
    let pal = ThemePalette::from_ui(ui);

    ScrollArea::vertical()
        .id_salt("grbl_control_panel_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
    // 1. Machine Status & DRO Readout
    egui::Frame::group(ui.style())
        .fill(pal.card)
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
                        .strong()
                        .color(pal.dro_x),
                );
                cols[1].monospace(
                    RichText::new(format!("Y: {:>7.2}", state.mpos[1]))
                        .size(13.5)
                        .strong()
                        .color(pal.dro_y),
                );
                cols[2].monospace(
                    RichText::new(format!("Z: {:>7.2}", state.mpos[2]))
                        .size(13.5)
                        .strong()
                        .color(pal.dro_z),
                );
            });
        });

    // Resume Last Session Position Banner
    if let Some(pos) = last_session_pos {
        ui.add_space(4.0);
        egui::Frame::group(ui.style())
            .fill(pal.banner_bg)
            .stroke(egui::Stroke::new(1.5_f32, pal.accent))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Last Pos: X{:.1} Y{:.1} Z{:.1}",
                            pos[0], pos[1], pos[2]
                        ))
                        .small()
                        .strong()
                        .color(pal.banner_fg),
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

    // 2. GRBL Console Log
    ui.horizontal(|ui| {
        ui.label(RichText::new("GRBL Console").strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Clear").clicked() {
                grbl.clear_logs();
            }
        });
    });

    let console_h = (ui.available_height() - 340.0).clamp(90.0, 260.0);
    egui::Frame::group(ui.style())
        .fill(pal.console_bg)
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("grbl_console_scroll")
                .min_scrolled_height(console_h)
                .max_height(console_h)
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for entry in &state.logs {
                        let (prefix, color) = match entry.direction {
                            LogDirection::Tx => ("> ", pal.log_tx),
                            LogDirection::Rx => ("< ", pal.log_rx),
                            LogDirection::Info => ("• ", pal.log_info),
                            LogDirection::Error => ("! ", pal.log_err),
                        };
                        ui.monospace(
                            RichText::new(format!("{prefix}{}", entry.message))
                                .size(11.5)
                                .color(color),
                        );
                    }
                });
        });

    // Command input with Up/Down history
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

    // 3. LaserGRBL-style Jog Pad + Pen Actuator Controls
    egui::Frame::group(ui.style())
        .fill(pal.card)
        .show(ui, |ui| {
            ui.label(RichText::new("Manual Jog & Pen Control").strong());
            ui.add_space(4.0);

            ui.horizontal(|ui| {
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

            ui.horizontal(|ui| {
                ui.label("Step:");
                for &step in &[0.1, 1.0, 5.0, 10.0, 50.0] {
                    ui.selectable_value(jog_step_mm, step, format!("{step}"));
                }
                ui.label("mm");
            });
            ui.horizontal(|ui| {
                ui.label("Jog Speed:");
                ui.add(
                    egui::DragValue::new(jog_feed)
                        .range(1..=u32::MAX)
                        .speed(50.0)
                        .suffix(" mm/min"),
                );
            });
        });

    ui.add_space(6.0);

    // 4. Quick Action Strip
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
    });

    actions
}
