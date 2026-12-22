use egui::{Color32, RichText, ScrollArea, TextEdit, Ui, Vec2};

use crate::grbl::{GrblController, GrblSharedState, LogDirection, MachineStatus};
use crate::music::{AI_SONG_PROMPT_TEMPLATE, MusicAxis, MusicSettings, SONG_PRESETS};
use crate::persistence::PlotterProfile;
use crate::types::{BedSettings, PenMechanism, PenSettings, VectorQuality};
use crate::ui::icons::{icon_button, icon_button_sized, tip_icon, Icon};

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
pub struct MachinePanelActions {
    pub rebuild_gcode_now: bool,
    pub fit_bed_view: bool,
    pub load_profile: Option<String>,
    pub save_profile: Option<String>,
    pub delete_profile: Option<String>,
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

    // 1. Machine Status & DRO Readout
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

    // 2. GRBL Console Log
    ui.horizontal(|ui| {
        ui.label(RichText::new("GRBL Console").strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Clear").clicked() {
                grbl.clear_logs();
            }
        });
    });

    let console_h = (ui.available_height() - 285.0).max(140.0);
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
        .fill(Color32::from_rgb(22, 28, 36))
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

    actions
}

#[allow(clippy::too_many_arguments)]
pub fn draw_machine_setup_panel(
    ui: &mut Ui,
    grbl: &GrblController,
    state: &GrblSharedState,
    bed: &mut BedSettings,
    pen: &mut PenSettings,
    profiles: &[PlotterProfile],
    active_profile: &mut String,
    profile_name_input: &mut String,
    music: &mut MusicSettings,
) -> MachinePanelActions {
    let mut actions = MachinePanelActions::default();
    let mut dirty = false;

    // 1. Saved Plotter Profiles
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Plotter Profiles").strong());
            tip_icon(
                ui,
                "Save and load named presets for your Bed and Pen settings.",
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

    ui.add_space(6.0);

    // 2. Machine Bed & Grid
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new("Machine Bed & Grid (mm)").strong());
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
        ui.horizontal(|ui| {
            ui.checkbox(&mut bed.snap_to_grid, "Snap to Grid");
            ui.label("Grid:");
            ui.add(
                egui::DragValue::new(&mut bed.grid_size_mm)
                    .range(1.0..=100.0)
                    .suffix(" mm"),
            );
        });
    });

    ui.add_space(6.0);

    // 3. Pen Actuator & Speeds
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Pen Actuator & Speed").strong());
            tip_icon(
                ui,
                "Configure Servo PWM (M3 S...), Z-Axis stepper (G0/G1 Z), or combined mode.",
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
            });
        }

        if matches!(
            pen.mechanism,
            PenMechanism::ZAxis | PenMechanism::CombinedServoAndZ
        ) {
            dirty |= ui
                .add(
                    egui::Slider::new(&mut pen.z_up_mm, -50.0..=50.0)
                        .text("Z Up")
                        .suffix(" mm"),
                )
                .changed();
            dirty |= ui
                .add(
                    egui::Slider::new(&mut pen.z_down_mm, -50.0..=50.0)
                        .text("Z Down")
                        .suffix(" mm"),
                )
                .changed();
        }

        ui.horizontal(|ui| {
            ui.label("Draw:");
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut pen.feed_rate)
                        .range(1..=u32::MAX)
                        .speed(50.0)
                        .suffix(" mm/m"),
                )
                .changed();
            ui.label("Travel:");
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut pen.travel_rate)
                        .range(1..=u32::MAX)
                        .speed(50.0)
                        .suffix(" mm/m"),
                )
                .changed();
        });

        egui::CollapsingHeader::new(RichText::new("Advanced G-Code & Timing").small().strong())
            .id_salt("machine_advanced_gcode")
            .default_open(false)
            .show(ui, |ui| {
                dirty |= ui
                    .add(
                        egui::Slider::new(&mut pen.dwell_sec, 0.0..=1.5)
                            .text("Pen Dwell")
                            .suffix(" s"),
                    )
                    .changed();
                dirty |= ui
                    .add(
                        egui::Slider::new(&mut pen.pen_tip_mm, 0.1..=5.0)
                            .text("Pen Tip")
                            .suffix(" mm"),
                    )
                    .changed();
                ui.horizontal(|ui| {
                    ui.label("SVG Quality:");
                    egui::ComboBox::from_id_salt("svg_qual_combo")
                        .selected_text(pen.quality.label())
                        .show_ui(ui, |ui| {
                            for q in VectorQuality::ALL {
                                ui.selectable_value(&mut pen.quality, q, q.label());
                            }
                        });
                });
                dirty |= ui
                    .checkbox(&mut pen.optimize_paths, "Optimize Path Order (Min Travel)")
                    .changed();
                dirty |= ui
                    .checkbox(&mut pen.fill_shapes, "Hatch-Fill Closed Shapes")
                    .changed();
                dirty |= ui
                    .checkbox(&mut pen.return_home_at_end, "Return to Origin (X0 Y0)")
                    .changed();
                dirty |= ui
                    .checkbox(&mut pen.disable_motors_at_end, "Disable Steppers (M84)")
                    .changed();
            });
    });

    ui.add_space(6.0);

    // 4. Homing & Limit Switches (Streamlined Wiring & Setup)
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum BoardPinout {
        CncShieldV3,
        ArduinoUno,
        MksEsp32,
    }
    let board_id = ui.make_persistent_id("limit_board_pinout");
    let wiring_id = ui.make_persistent_id("limit_wiring_nc");
    let corner_id = ui.make_persistent_id("limit_home_corner");
    let pulloff_id = ui.make_persistent_id("limit_pulloff_mm");

    let mut board = ui.data_mut(|d| d.get_temp::<BoardPinout>(board_id)).unwrap_or(BoardPinout::CncShieldV3);
    let mut wiring_nc = ui.data_mut(|d| d.get_temp::<bool>(wiring_id)).unwrap_or(false);
    let mut home_mask = ui.data_mut(|d| d.get_temp::<u8>(corner_id)).unwrap_or(3);
    let mut pulloff_mm = ui.data_mut(|d| d.get_temp::<u8>(pulloff_id)).unwrap_or(3);

    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(20, 27, 35))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Limit Switches & Homing").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !state.connected {
                        ui.label(RichText::new("Offline").small().weak());
                    } else if state.limit_pins.is_empty() {
                        ui.label(
                            RichText::new("All Clear")
                                .small()
                                .strong()
                                .color(Color32::from_rgb(46, 204, 113)),
                        );
                    } else {
                        ui.label(
                            RichText::new(format!("HIT: {}", state.limit_pins))
                                .small()
                                .strong()
                                .color(Color32::from_rgb(231, 76, 60)),
                        );
                    }
                });
            });

            // Step 1: Wiring & Pinout Quick Reference
            egui::CollapsingHeader::new(RichText::new("1. Wiring & Pinout Guide").small().strong())
                .id_salt("limit_wiring_guide")
                .default_open(false)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut board, BoardPinout::CncShieldV3, "CNC Shield V3");
                        ui.selectable_value(&mut board, BoardPinout::ArduinoUno, "Arduino Uno");
                        ui.selectable_value(&mut board, BoardPinout::MksEsp32, "MKS / ESP32");
                    });
                    let pinout_txt = match board {
                        BoardPinout::CncShieldV3 => {
                            "• X-Lim: D9 (X+/X-)   • Y-Lim: D10 (Y+/Y-)\n• Z-Lim: D11 (Z+/Z-)   • GND: Black pin row"
                        }
                        BoardPinout::ArduinoUno => {
                            "• X-Lim: Pin D9   • Y-Lim: Pin D10\n• Z-Lim: Pin D11  • Probe: Pin A5   • GND: Any GND"
                        }
                        BoardPinout::MksEsp32 => {
                            "• X_LIM: IO36   • Y_LIM: IO35   • Z_LIM: IO34\n• 2-pin plug: S (Signal) -> IO, G -> GND"
                        }
                    };
                    ui.label(RichText::new(pinout_txt).small().monospace());
                    ui.label(
                        RichText::new(
                            "Switch pins: COM (C) -> GND, NO -> Limit Pin (recommended, $5=0).\n\
                             For 2 switches on one axis, wire NO switches in parallel.",
                        )
                        .small()
                        .weak(),
                    );
                });

            // Step 2: Live Switch Test Badges
            ui.horizontal(|ui| {
                ui.label(RichText::new("2. Live Test:").small());
                for (axis, ch) in [("X", 'X'), ("Y", 'Y'), ("Z", 'Z'), ("Probe", 'P')] {
                    let hit = state.limit_pins.contains(ch);
                    let (bg, fg) = if !state.connected {
                        (Color32::from_rgb(38, 46, 56), Color32::from_rgb(130, 140, 155))
                    } else if hit {
                        (Color32::from_rgb(192, 57, 43), Color32::WHITE)
                    } else {
                        (Color32::from_rgb(28, 72, 52), Color32::from_rgb(120, 235, 175))
                    };
                    egui::Frame::new()
                        .fill(bg)
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(axis).small().strong().color(fg));
                        });
                }
            });
            if state.connected {
                if state.limit_pins.is_empty() {
                    ui.label(
                        RichText::new("Press each switch by hand — its badge above should turn red.")
                            .small()
                            .weak(),
                    );
                } else {
                    ui.label(
                        RichText::new("If a badge is red while untouched, switch Wiring to NC ($5=1) or check GND.")
                            .small()
                            .color(Color32::from_rgb(243, 156, 18)),
                    );
                }
            }

            ui.add_space(2.0);

            // Step 3: Configuration & 1-Click Install
            ui.horizontal(|ui| {
                ui.label(RichText::new("Wiring:").small());
                if ui.selectable_label(!wiring_nc, "NO ($5=0)").clicked() {
                    wiring_nc = false;
                    if state.connected {
                        grbl.send_line("$5=0");
                    }
                }
                if ui.selectable_label(wiring_nc, "NC ($5=1)").clicked() {
                    wiring_nc = true;
                    if state.connected {
                        grbl.send_line("$5=1");
                    }
                }
                ui.label(RichText::new("Home:").small());
                for &(label, mask) in &[("BL", 3u8), ("BR", 2), ("TL", 1), ("TR", 0)] {
                    if ui
                        .selectable_label(home_mask == mask, label)
                        .on_hover_text(format!("Homing corner {label} ($23={mask})"))
                        .clicked()
                    {
                        home_mask = mask;
                        if state.connected {
                            grbl.send_line(format!("$23={mask}"));
                        }
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.label(RichText::new("Pull-off:").small());
                ui.add(egui::Slider::new(&mut pulloff_mm, 1..=10).suffix(" mm"));
            });

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        state.connected,
                        egui::Button::new(RichText::new("Apply & Enable All").strong())
                            .fill(Color32::from_rgb(30, 110, 170)),
                    )
                    .on_hover_text("Writes $5 (NO/NC), $10=1 (pin report), $21=1 (hard limits), $22=1 (homing), $23 (corner), $27 (pull-off)")
                    .clicked()
                {
                    let inv = if wiring_nc { 1 } else { 0 };
                    grbl.send_batch(vec![
                        format!("$5={inv}"),
                        "$10=1".into(),
                        "$21=1".into(),
                        "$22=1".into(),
                        format!("$23={home_mask}"),
                        format!("$27={pulloff_mm}"),
                    ]);
                }
                if ui
                    .add_enabled(state.connected, egui::Button::new("Home ($H)"))
                    .clicked()
                {
                    grbl.send_line("$H");
                }
                if ui
                    .add_enabled(state.connected, egui::Button::new("Unlock ($X)"))
                    .on_hover_text("Clear ALARM after testing or hitting a limit switch")
                    .clicked()
                {
                    grbl.send_line("$X");
                }
                if ui
                    .add_enabled(state.connected, egui::Button::new("Disable ($21=0)"))
                    .clicked()
                {
                    grbl.send_line("$21=0");
                }
            });
        });

    ui.data_mut(|d| {
        d.insert_temp(board_id, board);
        d.insert_temp(wiring_id, wiring_nc);
        d.insert_temp(corner_id, home_mask);
        d.insert_temp(pulloff_id, pulloff_mm);
    });

    ui.add_space(6.0);

    // 5. Stepper Music (Collapsed by default so Machine setup stays clean)
    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(20, 27, 35))
        .show(ui, |ui| {
            egui::CollapsingHeader::new(RichText::new("Stepper Music (Sing)").strong())
                .id_salt("machine_stepper_music")
                .default_open(false)
                .show(ui, |ui| {
                    ui.add(
                        TextEdit::multiline(&mut music.notes_text)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .hint_text("BPM=130 | C#4:0.5 R:0.5 Eb4:1 F#4:2 | R:250ms ..."),
                    );
                    let push_token = |buf: &mut String, tok: &str| {
                        if !buf.is_empty() && !buf.ends_with(|c: char| c.is_whitespace()) {
                            buf.push(' ');
                        }
                        buf.push_str(tok);
                    };
                    let fmt_timed = |name: &str, beats: f64| -> String {
                        if (beats - 1.0).abs() < 1e-6 {
                            name.to_string()
                        } else if (beats - beats.round()).abs() < 1e-6 {
                            format!("{name}:{}", beats.round() as i32)
                        } else {
                            format!("{name}:{beats}")
                        }
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Oct:").small());
                        for oct in 2..=6 {
                            ui.selectable_value(&mut music.pad_octave, oct, format!("{oct}"));
                        }
                        ui.separator();
                        ui.selectable_value(&mut music.pad_use_flats, false, "#");
                        ui.selectable_value(&mut music.pad_use_flats, true, "b");
                    });
                    // Timing selector for pad notes
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Len:").small());
                        for &(beats, lbl, tip) in &[
                            (0.25, "0.25", "16th note (0.25 beats)"),
                            (0.5, "0.5", "8th note (0.5 beats)"),
                            (1.0, "1", "Quarter note (1 beat)"),
                            (1.5, "1.5", "Dotted quarter (1.5 beats)"),
                            (2.0, "2", "Half note (2 beats)"),
                            (4.0, "4", "Whole note (4 beats)"),
                        ] {
                            let selected = (music.pad_beats - beats).abs() < 1e-6;
                            if ui.selectable_label(selected, lbl).on_hover_text(tip).clicked() {
                                music.pad_beats = beats;
                            }
                        }
                    });
                    // Black keys (Sharps / Flats)
                    let black_keys: [&str; 5] = if music.pad_use_flats {
                        ["Db", "Eb", "Gb", "Ab", "Bb"]
                    } else {
                        ["C#", "D#", "F#", "G#", "A#"]
                    };
                    let oct = music.pad_octave;
                    let pad_beats = music.pad_beats;
                    ui.horizontal_wrapped(|ui| {
                        for &k in &black_keys {
                            let label = format!("{k}{oct}");
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(&label)
                                            .small()
                                            .color(Color32::from_rgb(245, 200, 100)),
                                    )
                                    .fill(Color32::from_rgb(26, 32, 42)),
                                )
                                .clicked()
                            {
                                let tok = fmt_timed(&label, pad_beats);
                                push_token(&mut music.notes_text, &tok);
                            }
                        }
                    });
                    // White keys (Naturals)
                    ui.horizontal_wrapped(|ui| {
                        for &k in &["C", "D", "E", "F", "G", "A", "B"] {
                            let label = format!("{k}{oct}");
                            if ui.small_button(&label).clicked() {
                                let tok = fmt_timed(&label, pad_beats);
                                push_token(&mut music.notes_text, &tok);
                            }
                        }
                    });
                    // Empty Notes (Rests / Silence) & Bar / Clear
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Empty:").small());
                        for &(tok, tip) in &[
                            ("R:0.25", "Empty note / rest (16th, 0.25 beats)"),
                            ("R:0.5", "Empty note / rest (8th, 0.5 beats)"),
                            ("R:1", "Empty note / rest (quarter, 1 beat)"),
                            ("R:2", "Empty note / rest (half, 2 beats)"),
                            ("R:4", "Empty note / rest (whole, 4 beats)"),
                        ] {
                            if ui.small_button(tok).on_hover_text(tip).clicked() {
                                push_token(&mut music.notes_text, tok);
                            }
                        }
                        if ui
                            .small_button("|")
                            .on_hover_text("Insert bar/measure divider")
                            .clicked()
                        {
                            push_token(&mut music.notes_text, "|");
                        }
                        if ui.small_button("Clear").clicked() {
                            music.notes_text.clear();
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Songs:").small());
                        for &(name, notes) in SONG_PRESETS {
                            if ui.small_button(name).clicked() {
                                music.notes_text = notes.to_string();
                            }
                        }
                    });
                    ui.add(egui::Slider::new(&mut music.bpm, 60..=240).text("BPM"));
                    ui.add(
                        egui::Slider::new(&mut music.max_travel_mm, 20.0..=200.0)
                            .text("Travel")
                            .suffix(" mm"),
                    );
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
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled_ui(
                                state.connected
                                    && !state.streaming
                                    && !music.notes_text.trim().is_empty(),
                                |ui| icon_button(ui, Icon::Play, "Sing!"),
                            )
                            .inner
                            .clicked()
                        {
                            actions.play_music = true;
                        }
                        if ui
                            .add_enabled(
                                !music.notes_text.trim().is_empty(),
                                egui::Button::new("To G-Code"),
                            )
                            .clicked()
                        {
                            actions.load_music_to_editor = true;
                        }
                        if icon_button(ui, Icon::FolderOpen, "Load .txt").clicked() {
                            actions.load_music_txt = true;
                        }
                        if ui
                            .button(
                                RichText::new("Music File -> G-Code...")
                                    .strong()
                                    .color(Color32::from_rgb(120, 235, 175)),
                            )
                            .on_hover_text(
                                "Convert MIDI (.mid), MP3, WAV, OGG, FLAC, M4A, or RTTTL music files directly into stepper G-code",
                            )
                            .clicked()
                        {
                            actions.open_music_file_tool = true;
                        }
                        if ui
                            .button(
                                RichText::new("Copy AI Prompt")
                                    .color(Color32::from_rgb(130, 215, 255)),
                            )
                            .on_hover_text(
                                "Copy the AI Song Prompt Template to clipboard — paste into any AI and replace [SONG NAME]",
                            )
                            .clicked()
                        {
                            ui.ctx().copy_text(AI_SONG_PROMPT_TEMPLATE.to_string());
                        }
                    });
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(
                        RichText::new("AI Prompt & Timing Guide")
                            .small()
                            .color(Color32::from_rgb(150, 210, 255)),
                    )
                    .id_salt("music_ai_prompt_guide")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "Empty notes: R, P, REST, PAUSE, -, _, ., 0\n\
                                 Timing: :0.25 :0.5 :1 :1.5 :2 :4  |  Fractions: :1/2 :3/4 :1/3\n\
                                 Shorthand: :w :h :q :e :s :t (dotted: :h. :q. :e.)  |  Exact: :250ms :0.5s\n\
                                 Inline: BPM=140  GAP=25  LEGATO  STACCATO  | (bars)  ~ (smooth tie)",
                            )
                            .small()
                            .color(Color32::from_rgb(175, 195, 215)),
                        );
                        ui.add_space(3.0);
                        if ui
                            .small_button("Copy Template to Clipboard")
                            .clicked()
                        {
                            ui.ctx().copy_text(AI_SONG_PROMPT_TEMPLATE.to_string());
                        }
                        let mut preview = AI_SONG_PROMPT_TEMPLATE;
                        ui.add(
                            TextEdit::multiline(&mut preview)
                                .desired_rows(7)
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Monospace),
                        );
                    });
                });
        });

    if dirty {
        actions.rebuild_gcode_now = true;
    }

    actions
}
