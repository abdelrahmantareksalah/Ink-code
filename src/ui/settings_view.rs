use egui::{Color32, RichText, ScrollArea, TextEdit, Ui, Vec2};

use crate::grbl::{GrblController, GrblSharedState};
use crate::persistence::PlotterProfile;
use crate::types::{BedSettings, PenMechanism, PenSettings};
use crate::ui::theme::{AppTheme, ThemePalette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Appearance,
    Speeds,
    Bed,
    Pen,
    Limits,
    Profiles,
}

impl SettingsSection {
    pub const ALL: [SettingsSection; 6] = [
        SettingsSection::Appearance,
        SettingsSection::Speeds,
        SettingsSection::Bed,
        SettingsSection::Pen,
        SettingsSection::Limits,
        SettingsSection::Profiles,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsSection::Appearance => "Appearance",
            SettingsSection::Speeds => "Speeds & Jogging",
            SettingsSection::Bed => "Bed & Paper",
            SettingsSection::Pen => "Pen Actuator",
            SettingsSection::Limits => "Limit Switches",
            SettingsSection::Profiles => "Profiles",
        }
    }
}

#[derive(Default)]
pub struct SettingsViewActions {
    pub close_settings: bool,
    pub theme_changed: Option<AppTheme>,
    pub rebuild_gcode_now: bool,
    pub fit_bed_view: bool,
    pub load_profile: Option<String>,
    pub save_profile: Option<String>,
    pub delete_profile: Option<String>,
}

/// Minimal text button with a crisp line underneath the text to indicate interactivity.
fn underline_button(
    ui: &mut Ui,
    pal: &ThemePalette,
    label: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let font_id = egui::FontId::proportional(13.0);
    let text_color = if !enabled {
        pal.text_muted
    } else if active {
        pal.accent
    } else {
        pal.text
    };

    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        font_id,
        text_color,
    );
    let pad_x = 4.0;
    let pad_top = 4.0;
    let underline_gap = 3.0;
    let pad_bottom = 4.0;
    let size = Vec2::new(
        galley.size().x + pad_x * 2.0,
        galley.size().y + pad_top + underline_gap + pad_bottom,
    );

    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let draw_color = if !enabled {
            pal.text_muted
        } else if active || hovered {
            pal.accent
        } else {
            pal.text
        };

        // Re-tint text on hover for crisp feedback.
        let text_pos = egui::pos2(rect.left() + pad_x, rect.top() + pad_top);
        if hovered && !active {
            let hover_galley = ui.painter().layout_no_wrap(
                label.to_string(),
                egui::FontId::proportional(13.0),
                draw_color,
            );
            ui.painter().galley(text_pos, hover_galley, draw_color);
        } else {
            ui.painter().galley(text_pos, galley, draw_color);
        }

        let line_y = rect.bottom() - pad_bottom + 1.0;
        let (line_color, line_width) = if !enabled {
            (
                Color32::from_rgba_unmultiplied(
                    pal.text_muted.r(),
                    pal.text_muted.g(),
                    pal.text_muted.b(),
                    90,
                ),
                1.0,
            )
        } else if active {
            (pal.accent, 2.0_f32)
        } else if hovered {
            (pal.accent, 1.5_f32)
        } else {
            (pal.border, 1.0_f32)
        };

        ui.painter().line_segment(
            [
                egui::pos2(rect.left() + pad_x, line_y),
                egui::pos2(rect.right() - pad_x, line_y),
            ],
            egui::Stroke::new(line_width, line_color),
        );
    }

    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    resp
}

fn hairline(ui: &mut Ui, pal: &ThemePalette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1.0_f32, pal.border),
    );
}

fn setting_row(
    ui: &mut Ui,
    pal: &ThemePalette,
    title: &str,
    desc: &str,
    add_controls: impl FnOnce(&mut Ui),
) {
    ui.add_space(10.0);
    ui.label(RichText::new(title).strong().size(13.5).color(pal.text));
    ui.add_space(2.0);
    ui.label(RichText::new(desc).small().color(pal.text_muted));
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(12.0, 6.0);
        add_controls(ui);
    });
    ui.add_space(10.0);
    hairline(ui, pal);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_settings_page(
    ui: &mut Ui,
    section: &mut SettingsSection,
    theme: AppTheme,
    show_travel_moves: &mut bool,
    show_grid: &mut bool,
    jog_step_mm: &mut f64,
    jog_feed: &mut u32,
    bed: &mut BedSettings,
    pen: &mut PenSettings,
    grbl: &GrblController,
    grbl_state: &GrblSharedState,
    profiles: &[PlotterProfile],
    active_profile: &mut String,
    profile_name_input: &mut String,
) -> SettingsViewActions {
    let mut actions = SettingsViewActions::default();
    let pal = ThemePalette::from_ui(ui);

    ScrollArea::vertical()
        .id_salt("settings_page_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = ui.available_width();
            let content_w = (avail_w - 32.0).clamp(280.0, 720.0);
            let side_pad = ((avail_w - content_w) * 0.5).max(0.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(side_pad);
                ui.vertical(|ui| {
                    ui.set_width(content_w);
                    ui.add_space(12.0);

                    // Minimal Header
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Settings").size(20.0).strong().color(pal.text));
                            ui.label(
                                RichText::new(
                                    "Minimal configuration — all changes save automatically.",
                                )
                                .small()
                                .color(pal.text_muted),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if underline_button(ui, &pal, "Close", false, true).clicked() {
                                actions.close_settings = true;
                            }
                        });
                    });

                    ui.add_space(14.0);

                    // Minimal Underline Category Tabs
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(14.0, 6.0);
                        for &sec in &SettingsSection::ALL {
                            let selected = *section == sec;
                            if underline_button(ui, &pal, sec.label(), selected, true).clicked() {
                                *section = sec;
                            }
                        }
                    });

                    ui.add_space(6.0);
                    hairline(ui, &pal);
                    ui.add_space(6.0);

                    // Section Content
                    match *section {
                        SettingsSection::Appearance => {
                            setting_row(
                                ui,
                                &pal,
                                "Color Theme",
                                "Choose between White Mode (Drafting Paper) and Black Mode (Dark Studio).",
                                |ui| {
                                    if underline_button(
                                        ui,
                                        &pal,
                                        "White Mode",
                                        theme == AppTheme::Light,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        actions.theme_changed = Some(AppTheme::Light);
                                    }
                                    if underline_button(
                                        ui,
                                        &pal,
                                        "Black Mode",
                                        theme == AppTheme::Dark,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        actions.theme_changed = Some(AppTheme::Dark);
                                    }
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Show Rapid Travel (G0)",
                                "Display dashed amber rapid travel moves between drawn paths on the 2D bed preview.",
                                |ui| {
                                    ui.checkbox(show_travel_moves, "Enabled");
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Show Millimeter Grid",
                                "Display millimeter grid lines and axis ticks on the plotter bed.",
                                |ui| {
                                    ui.checkbox(show_grid, "Enabled");
                                },
                            );
                        }
                        SettingsSection::Speeds => {
                            let mut dirty = false;
                            setting_row(
                                ui,
                                &pal,
                                "Drawing Speed (G1 / G2 / G3)",
                                "Feed rate used when the pen is down and drawing paths.",
                                |ui| {
                                    dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut pen.feed_rate)
                                                .range(1..=u32::MAX)
                                                .speed(50.0)
                                                .suffix(" mm/min"),
                                        )
                                        .changed();
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Travel Speed (G0 Rapid)",
                                "Speed used when the pen is lifted and moving between paths.",
                                |ui| {
                                    dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut pen.travel_rate)
                                                .range(1..=u32::MAX)
                                                .speed(50.0)
                                                .suffix(" mm/min"),
                                        )
                                        .changed();
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Z-Axis Plunge Speed",
                                "Vertical speed for Z-axis pen lifts and drops (when Z-Axis is enabled).",
                                |ui| {
                                    dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut pen.z_feed_rate)
                                                .range(1..=u32::MAX)
                                                .speed(25.0)
                                                .suffix(" mm/min"),
                                        )
                                        .changed();
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Default Jog Step",
                                "Distance moved per click on the Control Jog Pad.",
                                |ui| {
                                    ui.add(
                                        egui::DragValue::new(jog_step_mm)
                                            .range(0.1..=200.0)
                                            .speed(0.5)
                                            .suffix(" mm"),
                                    );
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Default Jog Speed",
                                "Feed rate used for manual jogging on the Control Jog Pad.",
                                |ui| {
                                    ui.add(
                                        egui::DragValue::new(jog_feed)
                                            .range(50..=20000)
                                            .speed(25.0)
                                            .suffix(" mm/min"),
                                    );
                                },
                            );
                            if dirty {
                                actions.rebuild_gcode_now = true;
                            }
                        }
                        SettingsSection::Bed => {
                            let mut dirty = false;
                            setting_row(
                                ui,
                                &pal,
                                "Bed Presets",
                                "Quickly set bed dimensions to standard paper sizes or fit the view.",
                                |ui| {
                                    let is_a3 = (bed.width_mm - 420.0).abs() < 0.5
                                        && (bed.height_mm - 297.0).abs() < 0.5;
                                    let is_a4 = (bed.width_mm - 210.0).abs() < 0.5
                                        && (bed.height_mm - 297.0).abs() < 0.5;
                                    let is_a5 = (bed.width_mm - 148.0).abs() < 0.5
                                        && (bed.height_mm - 210.0).abs() < 0.5;
                                    if underline_button(ui, &pal, "A3 (420×297)", is_a3, true).clicked()
                                    {
                                        bed.width_mm = 420.0;
                                        bed.height_mm = 297.0;
                                        actions.fit_bed_view = true;
                                        dirty = true;
                                    }
                                    if underline_button(ui, &pal, "A4 (210×297)", is_a4, true).clicked()
                                    {
                                        bed.width_mm = 210.0;
                                        bed.height_mm = 297.0;
                                        actions.fit_bed_view = true;
                                        dirty = true;
                                    }
                                    if underline_button(ui, &pal, "A5 (148×210)", is_a5, true).clicked()
                                    {
                                        bed.width_mm = 148.0;
                                        bed.height_mm = 210.0;
                                        actions.fit_bed_view = true;
                                        dirty = true;
                                    }
                                    if underline_button(ui, &pal, "Fit View", false, true).clicked()
                                    {
                                        actions.fit_bed_view = true;
                                    }
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Bed Dimensions",
                                "Physical working area width (X) and height (Y) in millimeters.",
                                |ui| {
                                    dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut bed.width_mm)
                                                .range(20.0..=2000.0)
                                                .speed(1.0)
                                                .prefix("W ")
                                                .suffix(" mm"),
                                        )
                                        .changed();
                                    dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut bed.height_mm)
                                                .range(20.0..=2000.0)
                                                .speed(1.0)
                                                .prefix("H ")
                                                .suffix(" mm"),
                                        )
                                        .changed();
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Grid Spacing & Snap",
                                "Millimeter grid interval and snap-to-grid toggle.",
                                |ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut bed.grid_size_mm)
                                            .range(1.0..=100.0)
                                            .suffix(" mm"),
                                    );
                                    ui.checkbox(&mut bed.snap_to_grid, "Snap to Grid");
                                },
                            );
                            if dirty {
                                actions.rebuild_gcode_now = true;
                            }
                        }
                        SettingsSection::Pen => {
                            let mut dirty = false;
                            setting_row(
                                ui,
                                &pal,
                                "Pen Lift Mechanism",
                                "Servo PWM (M3/M5), Z-Axis stepper (G0/G1 Z), or Combined mode.",
                                |ui| {
                                    egui::ComboBox::from_id_salt("settings_pen_mech")
                                        .selected_text(pen.mechanism.label())
                                        .width(210.0)
                                        .show_ui(ui, |ui| {
                                            for mech in PenMechanism::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut pen.mechanism,
                                                        mech,
                                                        mech.label(),
                                                    )
                                                    .changed()
                                                {
                                                    dirty = true;
                                                }
                                            }
                                        });
                                },
                            );
                            if matches!(
                                pen.mechanism,
                                PenMechanism::ServoPwm | PenMechanism::CombinedServoAndZ
                            ) {
                                setting_row(
                                    ui,
                                    &pal,
                                    "Servo Commands (Up / Down)",
                                    "G-code commands sent to raise and lower the servo pen holder.",
                                    |ui| {
                                        ui.label("Up:");
                                        dirty |= ui
                                            .add(
                                                TextEdit::singleline(&mut pen.pen_up_cmd)
                                                    .desired_width(90.0),
                                            )
                                            .changed();
                                        ui.label("Down:");
                                        dirty |= ui
                                            .add(
                                                TextEdit::singleline(&mut pen.pen_down_cmd)
                                                    .desired_width(90.0),
                                            )
                                            .changed();
                                    },
                                );
                            }
                            if matches!(
                                pen.mechanism,
                                PenMechanism::ZAxis | PenMechanism::CombinedServoAndZ
                            ) {
                                setting_row(
                                    ui,
                                    &pal,
                                    "Z-Axis Heights (Up / Down)",
                                    "Z positions in mm for pen lifted vs. pen touching paper.",
                                    |ui| {
                                        dirty |= ui
                                            .add(
                                                egui::DragValue::new(&mut pen.z_up_mm)
                                                    .range(-50.0..=50.0)
                                                    .speed(0.2)
                                                    .prefix("Up ")
                                                    .suffix(" mm"),
                                            )
                                            .changed();
                                        dirty |= ui
                                            .add(
                                                egui::DragValue::new(&mut pen.z_down_mm)
                                                    .range(-50.0..=50.0)
                                                    .speed(0.2)
                                                    .prefix("Down ")
                                                    .suffix(" mm"),
                                            )
                                            .changed();
                                    },
                                );
                            }
                            setting_row(
                                ui,
                                &pal,
                                "Pen Dwell & Tip Width",
                                "Pause after pen lift/drop (G4) and pen nib diameter for hatch spacing.",
                                |ui| {
                                    dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut pen.dwell_sec)
                                                .range(0.0..=1.5)
                                                .speed(0.02)
                                                .prefix("Dwell ")
                                                .suffix(" s"),
                                        )
                                        .changed();
                                    dirty |= ui
                                        .add(
                                            egui::DragValue::new(&mut pen.pen_tip_mm)
                                                .range(0.1..=5.0)
                                                .speed(0.05)
                                                .prefix("Tip ")
                                                .suffix(" mm"),
                                        )
                                        .changed();
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Path & End-of-Job Options",
                                "Optimize travel order, hatch-fill shapes, home on finish, or disable steppers.",
                                |ui| {
                                    dirty |= ui
                                        .checkbox(&mut pen.optimize_paths, "Optimize Path Order")
                                        .changed();
                                    dirty |= ui
                                        .checkbox(&mut pen.fill_shapes, "Hatch-Fill Closed Shapes")
                                        .changed();
                                    dirty |= ui
                                        .checkbox(
                                            &mut pen.return_home_at_end,
                                            "Return to Origin (X0 Y0)",
                                        )
                                        .changed();
                                    dirty |= ui
                                        .checkbox(
                                            &mut pen.disable_motors_at_end,
                                            "Disable Steppers (M84)",
                                        )
                                        .changed();
                                    ui.checkbox(
                                        &mut pen.play_finish_tune,
                                        "Play Finish Tune Before Homing",
                                    );
                                },
                            );
                            if dirty {
                                actions.rebuild_gcode_now = true;
                            }
                        }
                        SettingsSection::Limits => {
                            draw_limit_switches_section(ui, &pal, grbl, grbl_state);
                        }
                        SettingsSection::Profiles => {
                            setting_row(
                                ui,
                                &pal,
                                "Load or Delete Profile",
                                "Switch between saved plotter configurations.",
                                |ui| {
                                    egui::ComboBox::from_id_salt("settings_profile_combo")
                                        .selected_text(if active_profile.is_empty() {
                                            "Default"
                                        } else {
                                            active_profile.as_str()
                                        })
                                        .width(170.0)
                                        .show_ui(ui, |ui| {
                                            for p in profiles {
                                                ui.selectable_value(
                                                    active_profile,
                                                    p.name.clone(),
                                                    &p.name,
                                                );
                                            }
                                        });
                                    if underline_button(
                                        ui,
                                        &pal,
                                        "Load",
                                        false,
                                        !active_profile.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        actions.load_profile = Some(active_profile.clone());
                                    }
                                    if underline_button(
                                        ui,
                                        &pal,
                                        "Delete",
                                        false,
                                        !active_profile.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        actions.delete_profile = Some(active_profile.clone());
                                    }
                                },
                            );
                            setting_row(
                                ui,
                                &pal,
                                "Save Current Settings As",
                                "Store current bed, speeds, and pen settings under a profile name.",
                                |ui| {
                                    ui.add(
                                        TextEdit::singleline(profile_name_input)
                                            .desired_width(170.0)
                                            .hint_text("Profile name..."),
                                    );
                                    if underline_button(
                                        ui,
                                        &pal,
                                        "Save",
                                        false,
                                        !profile_name_input.trim().is_empty(),
                                    )
                                    .clicked()
                                    {
                                        actions.save_profile =
                                            Some(profile_name_input.trim().to_string());
                                    }
                                },
                            );
                        }
                    }

                    ui.add_space(24.0);
                });
            });
        });

    actions
}

fn draw_limit_switches_section(
    ui: &mut Ui,
    pal: &ThemePalette,
    grbl: &GrblController,
    state: &GrblSharedState,
) {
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

    let mut board = ui
        .data_mut(|d| d.get_temp::<BoardPinout>(board_id))
        .unwrap_or(BoardPinout::CncShieldV3);
    let mut wiring_nc = ui
        .data_mut(|d| d.get_temp::<bool>(wiring_id))
        .unwrap_or(false);
    let mut home_mask = ui.data_mut(|d| d.get_temp::<u8>(corner_id)).unwrap_or(3);
    let mut pulloff_mm = ui.data_mut(|d| d.get_temp::<u8>(pulloff_id)).unwrap_or(3);

    setting_row(
        ui,
        pal,
        "Live Switch Test",
        "Press each switch by hand — its badge turns red when triggered.",
        |ui| {
            for (axis, ch) in [("X", 'X'), ("Y", 'Y'), ("Z", 'Z'), ("Probe", 'P')] {
                let hit = state.limit_pins.contains(ch);
                let (bg, fg) = if !state.connected {
                    (pal.badge_off_bg, pal.badge_off_fg)
                } else if hit {
                    (Color32::from_rgb(186, 26, 26), Color32::WHITE)
                } else {
                    (pal.badge_ok_bg, pal.badge_ok_fg)
                };
                egui::Frame::new()
                    .fill(bg)
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(RichText::new(axis).small().strong().color(fg));
                    });
            }
        },
    );

    setting_row(
        ui,
        pal,
        "Switch Wiring (NO / NC)",
        "Normally Open ($5=0) is recommended; use NC ($5=1) if switches show hit while untouched.",
        |ui| {
            if underline_button(ui, pal, "NO ($5=0)", !wiring_nc, true).clicked() {
                wiring_nc = false;
                if state.connected {
                    grbl.send_line("$5=0");
                }
            }
            if underline_button(ui, pal, "NC ($5=1)", wiring_nc, true).clicked() {
                wiring_nc = true;
                if state.connected {
                    grbl.send_line("$5=1");
                }
            }
        },
    );

    setting_row(
        ui,
        pal,
        "Home Corner ($23) & Pull-Off ($27)",
        "Select which corner your switches sit in and how far the head backs off after homing.",
        |ui| {
            for &(label, mask) in &[("BL", 3u8), ("BR", 2), ("TL", 1), ("TR", 0)] {
                if underline_button(ui, pal, label, home_mask == mask, true).clicked() {
                    home_mask = mask;
                    if state.connected {
                        grbl.send_line(format!("$23={mask}"));
                    }
                }
            }
            ui.add(egui::Slider::new(&mut pulloff_mm, 1..=10).suffix(" mm"));
        },
    );

    setting_row(
        ui,
        pal,
        "Apply & Test Homing",
        "Writes $5, $10=1, $21=1, $22=1, $23, and $27 to GRBL in one click.",
        |ui| {
            if underline_button(ui, pal, "Apply & Enable All", true, state.connected).clicked() {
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
            if underline_button(ui, pal, "Home ($H)", false, state.connected).clicked() {
                grbl.send_line("$H");
            }
            if underline_button(ui, pal, "Unlock ($X)", false, state.connected).clicked() {
                grbl.send_line("$X");
            }
            if underline_button(ui, pal, "Disable ($21=0)", false, state.connected).clicked() {
                grbl.send_line("$21=0");
            }
        },
    );

    ui.add_space(10.0);
    egui::CollapsingHeader::new(RichText::new("Wiring & Pinout Guide").small().strong())
        .id_salt("settings_limit_pinout")
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 6.0);
                if underline_button(
                    ui,
                    pal,
                    "CNC Shield V3",
                    board == BoardPinout::CncShieldV3,
                    true,
                )
                .clicked()
                {
                    board = BoardPinout::CncShieldV3;
                }
                if underline_button(
                    ui,
                    pal,
                    "Arduino Uno",
                    board == BoardPinout::ArduinoUno,
                    true,
                )
                .clicked()
                {
                    board = BoardPinout::ArduinoUno;
                }
                if underline_button(
                    ui,
                    pal,
                    "MKS / ESP32",
                    board == BoardPinout::MksEsp32,
                    true,
                )
                .clicked()
                {
                    board = BoardPinout::MksEsp32;
                }
            });
            ui.add_space(4.0);
            let pinout_txt = match board {
                BoardPinout::CncShieldV3 => {
                    "X-Lim: D9 (X+/X-)   Y-Lim: D10 (Y+/Y-)   Z-Lim: D11 (Z+/Z-)   GND: Black row"
                }
                BoardPinout::ArduinoUno => {
                    "X-Lim: D9   Y-Lim: D10   Z-Lim: D11   Probe: A5   GND: Any GND"
                }
                BoardPinout::MksEsp32 => {
                    "X_LIM: IO36   Y_LIM: IO35   Z_LIM: IO34   (S -> IO, G -> GND)"
                }
            };
            ui.label(RichText::new(pinout_txt).small().monospace());
            ui.label(
                RichText::new("Switch pins: COM (C) -> GND, NO -> Limit Pin. Wire 2 NO switches per axis in parallel.")
                    .small()
                    .color(pal.text_muted),
            );
        });

    ui.data_mut(|d| {
        d.insert_temp(board_id, board);
        d.insert_temp(wiring_id, wiring_nc);
        d.insert_temp(corner_id, home_mask);
        d.insert_temp(pulloff_id, pulloff_mm);
    });
}
