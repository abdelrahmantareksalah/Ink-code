use egui::{Color32, RichText, ScrollArea, TextEdit, TextureHandle, Ui, Vec2};

use crate::grbl::{GrblController, GrblSharedState, LogDirection, MachineStatus};
use crate::types::{
    BedSettings, PaperPreset, PenMechanism, PenSettings, TransformSettings, VectorDocument,
    VectorQuality,
};
use crate::ui::icons::{icon_button, icon_button_sized, icon_tab, tip_icon, Icon};
use crate::vectorizer::{DetailPreset, LoadedRasterImage, VectorizeMode, VectorizeSettings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    GrblControl,
    ImageToVector,
    PlotterLayout,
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
}

#[allow(clippy::too_many_arguments)]
pub fn draw_left_panel(
    ui: &mut Ui,
    active_tab: &mut LeftTab,
    grbl: &GrblController,
    grbl_state: &GrblSharedState,
    console_input: &mut String,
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
) -> LeftPanelActions {
    let mut actions = LeftPanelActions::default();

    // LaserGRBL-style Tab Selector Header
    ui.horizontal(|ui| {
        icon_tab(ui, active_tab, LeftTab::GrblControl, Icon::Sliders, "GRBL Control");
        icon_tab(ui, active_tab, LeftTab::ImageToVector, Icon::Image, "Image → Vector");
        icon_tab(ui, active_tab, LeftTab::PlotterLayout, Icon::Gear, "Plotter & Layout");
    });
    ui.separator();

    match active_tab {
        LeftTab::GrblControl => {
            draw_grbl_control_tab(
                ui,
                grbl,
                grbl_state,
                console_input,
                jog_step_mm,
                jog_feed,
                &mut actions,
            );
        }
        LeftTab::ImageToVector => {
            draw_image_to_vector_tab(
                ui,
                raster_img,
                orig_tex,
                proc_tex,
                vec_settings,
                vector_doc,
                last_vec_ms,
                &mut actions,
            );
        }
        LeftTab::PlotterLayout => {
            draw_plotter_layout_tab(ui, bed, transform, pen, &mut actions);
        }
    }

    actions
}

fn draw_grbl_control_tab(
    ui: &mut Ui,
    grbl: &GrblController,
    state: &GrblSharedState,
    console_input: &mut String,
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

    // "Type gcode here" box (classic LaserGRBL!)
    ui.horizontal(|ui| {
        let resp = ui.add(
            TextEdit::singleline(console_input)
                .hint_text("Type G-code here (e.g. $$, G0 X10 Y10)...")
                .desired_width(ui.available_width() - 56.0),
        );
        let enter_pressed = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Send").clicked() || enter_pressed {
            let cmd = console_input.trim().to_string();
            if !cmd.is_empty() {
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
fn draw_image_to_vector_tab(
    ui: &mut Ui,
    raster_img: &Option<LoadedRasterImage>,
    orig_tex: &Option<TextureHandle>,
    proc_tex: &Option<TextureHandle>,
    settings: &mut VectorizeSettings,
    vector_doc: &VectorDocument,
    last_vec_ms: f64,
    actions: &mut LeftPanelActions,
) {
    ScrollArea::vertical()
        .id_salt("img_vec_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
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
        });
}

fn draw_plotter_layout_tab(
    ui: &mut Ui,
    bed: &mut BedSettings,
    transform: &mut TransformSettings,
    pen: &mut PenSettings,
    actions: &mut LeftPanelActions,
) {
    let mut dirty = false;

    ScrollArea::vertical()
        .id_salt("plotter_layout_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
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
        });

    if dirty {
        actions.rebuild_gcode_now = true;
    }
}
