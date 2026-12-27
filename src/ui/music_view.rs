use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Stroke, TextEdit, Ui, Vec2};

use crate::grbl::GrblSharedState;
use crate::music::{
    generate_music_gcode, parse_music_roll, AI_SONG_PROMPT_TEMPLATE, MusicAxis, MusicSettings,
    SONG_PRESETS,
};
use crate::ui::icons::{icon_button, Icon};
use crate::ui::left_panel::StepperMusicActions;
use crate::ui::theme::ThemePalette;

pub fn draw_music_workspace(
    ui: &mut Ui,
    state: &GrblSharedState,
    music: &mut MusicSettings,
    pen_up_cmd: &str,
) -> StepperMusicActions {
    let mut actions = StepperMusicActions::default();
    let pal = ThemePalette::from_ui(ui);

    let notes = parse_music_roll(music);
    let total_sec: f64 = notes
        .iter()
        .map(|n| n.start_sec + n.dur_sec)
        .fold(0.0, f64::max);
    let peak_hz: f64 = notes.iter().map(|n| n.hz).fold(0.0, f64::max);
    let gcode_lines = generate_music_gcode(music, pen_up_cmd);

    let avail_w = ui.available_width();
    let col_w = ((avail_w - 16.0) * 0.5).max(320.0);

    ScrollArea::vertical()
        .id_salt("music_workspace_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                // ============================================================
                // LEFT COLUMN: Composer, Tactile Piano, Songs & Controls
                // ============================================================
                ui.vertical(|ui| {
                    ui.set_width(col_w);

                    // Card 1: Note Sequence & Piano Keyboard
                    egui::Frame::new()
                        .fill(pal.card)
                        .stroke(Stroke::new(1.5_f32, pal.border))
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Stepper Music (Sing)").size(16.0).strong());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    egui::Frame::new()
                                        .fill(pal.panel)
                                        .stroke(Stroke::new(1.0_f32, pal.border))
                                        .corner_radius(999.0)
                                        .inner_margin(egui::Margin::symmetric(8, 2))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(format!("{} Notes", notes.len()))
                                                    .small()
                                                    .monospace()
                                                    .color(pal.text_muted),
                                            );
                                        });
                                });
                            });
                            ui.add_space(4.0);
                            ui.label(RichText::new("Note Sequence").small().color(pal.text_muted));
                            ui.add(
                                TextEdit::multiline(&mut music.notes_text)
                                    .desired_rows(2)
                                    .desired_width(f32::INFINITY)
                                    .font(egui::TextStyle::Monospace)
                                    .hint_text("BPM=130 | C4 C4 G4 G4 A4 A4 G4:2 ..."),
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

                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Oct:").small().color(pal.text_muted));
                                for oct in 2..=6 {
                                    ui.selectable_value(&mut music.pad_octave, oct, format!("{oct}"));
                                }
                                ui.separator();
                                ui.selectable_value(&mut music.pad_use_flats, false, "#");
                                ui.selectable_value(&mut music.pad_use_flats, true, "b");
                                ui.separator();
                                ui.label(RichText::new("Len:").small().color(pal.text_muted));
                                for &(beats, lbl) in &[
                                    (0.25, "0.25"),
                                    (0.5, "0.5"),
                                    (1.0, "1"),
                                    (1.5, "1.5"),
                                    (2.0, "2"),
                                    (4.0, "4"),
                                ] {
                                    let sel = (music.pad_beats - beats).abs() < 1e-6;
                                    if ui.selectable_label(sel, lbl).clicked() {
                                        music.pad_beats = beats;
                                    }
                                }
                            });

                            // Tactile Piano Keyboard
                            let black_keys: [&str; 5] = if music.pad_use_flats {
                                ["Db", "Eb", "Gb", "Ab", "Bb"]
                            } else {
                                ["C#", "D#", "F#", "G#", "A#"]
                            };
                            let oct = music.pad_octave;
                            let pad_beats = music.pad_beats;
                            egui::Frame::new()
                                .fill(pal.panel)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .corner_radius(8.0)
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        for &k in &black_keys {
                                            let label = format!("{k}{oct}");
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(&label)
                                                            .small()
                                                            .monospace()
                                                            .color(Color32::from_rgb(245, 200, 100)),
                                                    )
                                                    .fill(Color32::from_rgb(27, 28, 26)),
                                                )
                                                .clicked()
                                            {
                                                let tok = fmt_timed(&label, pad_beats);
                                                push_token(&mut music.notes_text, &tok);
                                            }
                                        }
                                    });
                                    ui.horizontal_wrapped(|ui| {
                                        for &k in &["C", "D", "E", "F", "G", "A", "B"] {
                                            let label = format!("{k}{oct}");
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(&label).monospace(),
                                                    )
                                                    .min_size(Vec2::new(40.0, 30.0)),
                                                )
                                                .clicked()
                                            {
                                                let tok = fmt_timed(&label, pad_beats);
                                                push_token(&mut music.notes_text, &tok);
                                            }
                                        }
                                    });
                                });

                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Empty:").small().color(pal.text_muted));
                                for tok in ["R:0.25", "R:0.5", "R:1", "R:2", "R:4"] {
                                    if ui.small_button(tok).clicked() {
                                        push_token(&mut music.notes_text, tok);
                                    }
                                }
                                if ui.small_button("|").clicked() {
                                    push_token(&mut music.notes_text, "|");
                                }
                                if ui
                                    .small_button(RichText::new("Clear").color(pal.status_err))
                                    .clicked()
                                {
                                    music.notes_text.clear();
                                }
                            });
                        });

                    ui.add_space(8.0);

                    // Card 2: Song Presets
                    egui::Frame::new()
                        .fill(pal.card)
                        .stroke(Stroke::new(1.5_f32, pal.border))
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Songs").strong());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        RichText::new("Tap a preset to load melody")
                                            .small()
                                            .color(pal.text_muted),
                                    );
                                });
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                for &(name, preset_notes) in SONG_PRESETS {
                                    let active = music.notes_text.trim() == preset_notes.trim();
                                    if ui.selectable_label(active, name).clicked() {
                                        music.notes_text = preset_notes.to_string();
                                    }
                                }
                            });
                        });

                    ui.add_space(8.0);

                    // Card 3: Tempo, Travel, Axis & Actions
                    egui::Frame::new()
                        .fill(pal.card)
                        .stroke(Stroke::new(1.5_f32, pal.border))
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.add(egui::Slider::new(&mut music.bpm, 60..=240).text("Tempo (BPM)"));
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
                                egui::ComboBox::from_id_salt("music_tab_axis")
                                    .selected_text(music.axis.label())
                                    .width(120.0)
                                    .show_ui(ui, |ui| {
                                        for ax in MusicAxis::ALL {
                                            ui.selectable_value(&mut music.axis, ax, ax.label());
                                        }
                                    });
                            });
                            ui.add_space(4.0);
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
                                            .color(pal.status_ok),
                                    )
                                    .clicked()
                                {
                                    actions.open_music_file_tool = true;
                                }
                                if ui
                                    .button(RichText::new("Copy AI Prompt").color(pal.banner_fg))
                                    .clicked()
                                {
                                    ui.ctx().copy_text(AI_SONG_PROMPT_TEMPLATE.to_string());
                                }
                            });
                            ui.add_space(4.0);
                            egui::CollapsingHeader::new(
                                RichText::new("AI Prompt & Timing Guide")
                                    .small()
                                    .color(pal.banner_fg),
                            )
                            .id_salt("music_tab_ai_guide")
                            .default_open(false)
                            .show(ui, |ui| {
                                let mut preview = AI_SONG_PROMPT_TEMPLATE;
                                ui.add(
                                    TextEdit::multiline(&mut preview)
                                        .desired_rows(6)
                                        .desired_width(f32::INFINITY)
                                        .font(egui::TextStyle::Monospace),
                                );
                            });
                        });
                });

                ui.add_space(10.0);

                // ============================================================
                // RIGHT COLUMN: Live Stepper Piano-Roll & Generated G-Code
                // ============================================================
                ui.vertical(|ui| {
                    ui.set_width(col_w);

                    // Card 1: Live Stepper Piano-Roll
                    egui::Frame::new()
                        .fill(pal.card)
                        .stroke(Stroke::new(1.5_f32, pal.border))
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new("Live Stepper Piano-Roll").size(15.0).strong());
                                    ui.label(
                                        RichText::new(format!(
                                            "Frequency-to-feedrate melody map for {} stepper resonance",
                                            music.axis.label()
                                        ))
                                        .small()
                                        .color(pal.text_muted),
                                    );
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("Peak {:.0} Hz", peak_hz))
                                            .small()
                                            .monospace()
                                            .color(pal.banner_fg),
                                    );
                                    ui.separator();
                                    ui.label(
                                        RichText::new(format!("{:.2}s", total_sec))
                                            .small()
                                            .monospace()
                                            .color(pal.text_muted),
                                    );
                                });
                            });

                            ui.add_space(6.0);

                            let roll_h = 250.0;
                            let (roll_rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), roll_h),
                                egui::Sense::hover(),
                            );
                            let painter = ui.painter_at(roll_rect);
                            painter.rect_filled(roll_rect, CornerRadius::same(8), pal.surface);
                            painter.rect_stroke(
                                roll_rect,
                                CornerRadius::same(8),
                                Stroke::new(1.0_f32, pal.border),
                                egui::StrokeKind::Inside,
                            );

                            // Horizontal pitch guide lines
                            for row in 0..6 {
                                let y = roll_rect.top() + 26.0 + row as f32 * 36.0;
                                painter.hline(
                                    (roll_rect.left() + 40.0)..=(roll_rect.right() - 12.0),
                                    y,
                                    Stroke::new(1.0_f32, pal.grid_minor),
                                );
                            }

                            if notes.is_empty() {
                                painter.text(
                                    roll_rect.center(),
                                    Align2::CENTER_CENTER,
                                    "Enter notes or pick a song preset to preview the Piano-Roll",
                                    FontId::proportional(13.0),
                                    pal.text_muted,
                                );
                            } else {
                                let min_hz = notes.iter().map(|n| n.hz).fold(f64::INFINITY, f64::min);
                                let max_hz = notes.iter().map(|n| n.hz).fold(0.0, f64::max);
                                let min_log = min_hz.max(20.0).ln();
                                let max_log = max_hz.max(min_hz + 1.0).ln();
                                let span_log = (max_log - min_log).max(0.25);

                                let plot_l = roll_rect.left() + 44.0;
                                let plot_r = roll_rect.right() - 14.0;
                                let plot_w = (plot_r - plot_l).max(20.0);
                                let plot_t = roll_rect.top() + 22.0;
                                let plot_b = roll_rect.bottom() - 26.0;
                                let plot_h = (plot_b - plot_t).max(20.0);
                                let tot_t = total_sec.max(0.1);

                                let ink_palette = [
                                    Color32::from_rgb(29, 78, 216),
                                    Color32::from_rgb(253, 101, 30),
                                    Color32::from_rgb(219, 39, 119),
                                    Color32::from_rgb(217, 119, 6),
                                    Color32::from_rgb(5, 150, 105),
                                    Color32::from_rgb(220, 38, 38),
                                ];

                                for (idx, n) in notes.iter().enumerate() {
                                    let x0 = plot_l + ((n.start_sec / tot_t) as f32) * plot_w;
                                    let bw = (((n.dur_sec / tot_t) as f32) * plot_w - 2.0).max(4.0);
                                    let norm_y = ((n.hz.max(20.0).ln() - min_log) / span_log) as f32;
                                    let cy = plot_b - norm_y.clamp(0.0, 1.0) * (plot_h - 18.0) - 9.0;
                                    let rect = Rect::from_min_size(Pos2::new(x0, cy - 9.0), Vec2::new(bw, 18.0));
                                    let col = ink_palette[idx % ink_palette.len()];
                                    painter.rect_filled(rect, CornerRadius::same(4), col);
                                    if bw >= 22.0 {
                                        painter.text(
                                            rect.center(),
                                            Align2::CENTER_CENTER,
                                            &n.label,
                                            FontId::monospace(10.0),
                                            Color32::WHITE,
                                        );
                                    }
                                }
                            }

                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} Oscillation · {:.0} mm Stroke",
                                        music.axis.label(),
                                        music.max_travel_mm
                                    ))
                                    .small()
                                    .monospace()
                                    .color(pal.text_muted),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{:.0} steps/mm · Safe Travel",
                                            music.steps_per_mm
                                        ))
                                        .small()
                                        .monospace()
                                        .color(pal.status_ok),
                                    );
                                });
                            });
                        });

                    ui.add_space(8.0);

                    // Card 2: Generated Stepper G-Code Preview
                    egui::Frame::new()
                        .fill(pal.card)
                        .stroke(Stroke::new(1.5_f32, pal.border))
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Generated Stepper G-Code").strong());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{} lines · G91 Relative", gcode_lines.len()))
                                            .small()
                                            .monospace()
                                            .color(pal.text_muted),
                                    );
                                });
                            });
                            ui.add_space(4.0);
                            egui::Frame::new()
                                .fill(pal.console_bg)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ScrollArea::vertical()
                                        .id_salt("music_gcode_preview_scroll")
                                        .max_height(155.0)
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            for line in gcode_lines.iter().take(40) {
                                                let col = if line.starts_with(';') {
                                                    pal.text_muted
                                                } else if line.starts_with("G01") || line.starts_with("G1") {
                                                    pal.banner_fg
                                                } else {
                                                    pal.text
                                                };
                                                ui.monospace(RichText::new(line).size(11.5).color(col));
                                            }
                                            if gcode_lines.len() > 40 {
                                                ui.monospace(
                                                    RichText::new(format!(
                                                        "... ({} more lines)",
                                                        gcode_lines.len() - 40
                                                    ))
                                                    .size(11.5)
                                                    .color(pal.text_muted),
                                                );
                                            }
                                        });
                                });
                        });
                });
            });
        });

    actions
}
