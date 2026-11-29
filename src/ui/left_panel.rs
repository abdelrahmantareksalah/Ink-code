use egui::{Color32, RichText, ScrollArea, TextEdit, Ui, Vec2};

use crate::grbl::{GrblController, GrblSharedState, LogDirection, MachineStatus};
use crate::music::{MusicAxis, MusicSettings, SONG_PRESETS};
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
                        .range(100..=6000)
                        .speed(25.0)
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
                        .range(100..=10000)
                        .speed(25.0)
                        .suffix(" mm/m"),
                )
                .changed();
            ui.label("Travel:");
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut pen.travel_rate)
                        .range(200..=12000)
                        .speed(25.0)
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

    // 4. Homing & Limit Switches
    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(20, 27, 35))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Homing & Limit Switches").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (txt, col) = if state.limit_pins.is_empty() {
                        ("Switches: Clear".to_string(), Color32::from_rgb(46, 204, 113))
                    } else {
                        (
                            format!("TRIGGERED: {}", state.limit_pins),
                            Color32::from_rgb(231, 76, 60),
                        )
                    };
                    ui.label(RichText::new(txt).small().strong().color(col));
                });
            });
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
                    .add_enabled(state.connected, egui::Button::new("Disable ($21=0)"))
                    .clicked()
                {
                    grbl.send_line("$21=0");
                }
            });
            ui.horizontal(|ui| {
                ui.label("Wiring:");
                if ui
                    .add_enabled(state.connected, egui::Button::new("NO ($5=0)"))
                    .clicked()
                {
                    grbl.send_line("$5=0");
                }
                if ui
                    .add_enabled(state.connected, egui::Button::new("NC ($5=1)"))
                    .clicked()
                {
                    grbl.send_line("$5=1");
                }
                ui.label("Corner:");
                for &(label, mask) in &[("BL", 3), ("BR", 2), ("TL", 1), ("TR", 0)] {
                    if ui
                        .add_enabled(state.connected, egui::Button::new(label))
                        .clicked()
                    {
                        grbl.send_line(format!("$23={mask}"));
                    }
                }
            });
            if ui
                .add_enabled(state.connected, egui::Button::new("Pull-Off 3mm ($27=3)"))
                .clicked()
            {
                grbl.send_line("$27=3");
            }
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
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .hint_text("C4 D4 E4 F4 G4:2 R:1 ..."),
                    );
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
                    ui.horizontal(|ui| {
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
                    });
                });
        });

    if dirty {
        actions.rebuild_gcode_now = true;
    }

    actions
}
