use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

use crate::physics_sim::{
    CircleAnalysisResult, DerivedChecks, LivePhysicsTracker, PlotterPhysicsParams,
};

pub struct PhysicsActions {
    pub run_analysis: bool,
    pub reset_tracker: bool,
}

struct Palette {
    blue: Color32,
    green: Color32,
    amber: Color32,
    red: Color32,
    muted: Color32,
    card_bg: Color32,
    card_border: Stroke,
}

impl Palette {
    fn from_ui(ui: &egui::Ui) -> Self {
        let dark = ui.visuals().dark_mode;
        if dark {
            Self {
                blue: Color32::from_rgb(100, 195, 255),
                green: Color32::from_rgb(75, 215, 135),
                amber: Color32::from_rgb(255, 190, 75),
                red: Color32::from_rgb(245, 95, 95),
                muted: Color32::from_rgb(155, 165, 180),
                card_bg: ui.visuals().faint_bg_color,
                card_border: ui.visuals().widgets.noninteractive.bg_stroke,
            }
        } else {
            Self {
                blue: Color32::from_rgb(18, 98, 184),
                green: Color32::from_rgb(20, 130, 70),
                amber: Color32::from_rgb(185, 110, 10),
                red: Color32::from_rgb(195, 45, 45),
                muted: Color32::from_rgb(95, 105, 120),
                card_bg: ui.visuals().faint_bg_color,
                card_border: ui.visuals().widgets.noninteractive.bg_stroke,
            }
        }
    }
}

pub fn draw_physics_sidebar(ui: &mut egui::Ui, params: &mut PlotterPhysicsParams) -> PhysicsActions {
    let mut actions = PhysicsActions {
        run_analysis: false,
        reset_tracker: false,
    };
    let pal = Palette::from_ui(ui);

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.add_space(4.0);
        ui.heading(RichText::new("Physics & Error Lab").strong());
        ui.label(
            RichText::new("NEMA 17 + DRV8825 + GT2 Belt")
                .size(11.5)
                .color(pal.muted),
        );
        ui.add_space(8.0);

        if ui
            .add_sized(
                [ui.available_width(), 32.0],
                egui::Button::new(RichText::new("Run 7-Case Circle Analysis").strong()),
            )
            .clicked()
        {
            actions.run_analysis = true;
        }
        ui.add_space(4.0);
        if ui
            .add_sized(
                [ui.available_width(), 24.0],
                egui::Button::new("Reset Live Tracker"),
            )
            .clicked()
        {
            actions.reset_tracker = true;
        }

        ui.add_space(10.0);

        egui::CollapsingHeader::new("Motor & DRV8825")
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new("phys_motor_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Current (I_set):");
                        ui.add(
                            egui::DragValue::new(&mut params.i_set)
                                .speed(0.02)
                                .range(0.1..=2.5)
                                .suffix(" A"),
                        );
                        ui.end_row();

                        ui.label("Supply (Vsup):");
                        ui.add(
                            egui::DragValue::new(&mut params.v_sup)
                                .speed(0.5)
                                .range(8.0..=36.0)
                                .suffix(" V"),
                        );
                        ui.end_row();

                        ui.label("Microstep:");
                        egui::ComboBox::from_id_salt("phys_microstep")
                            .selected_text(format!("1/{}", params.microstep))
                            .width(80.0)
                            .show_ui(ui, |ui| {
                                for m in [1u32, 2, 4, 8, 16, 32] {
                                    ui.selectable_value(&mut params.microstep, m, format!("1/{m}"));
                                }
                            });
                        ui.end_row();

                        ui.label("Holding Torque:");
                        ui.add(
                            egui::DragValue::new(&mut params.t_hold)
                                .speed(0.01)
                                .range(0.1..=2.0)
                                .suffix(" N·m"),
                        );
                        ui.end_row();

                        ui.label("12V Torque:");
                        ui.add(
                            egui::DragValue::new(&mut params.t_12v)
                                .speed(0.01)
                                .range(0.05..=2.0)
                                .suffix(" N·m"),
                        );
                        ui.end_row();

                        ui.label("Step Accuracy:");
                        let mut acc_pct = params.step_acc * 100.0;
                        if ui
                            .add(
                                egui::DragValue::new(&mut acc_pct)
                                    .speed(0.5)
                                    .range(0.0..=20.0)
                                    .suffix(" %"),
                            )
                            .changed()
                        {
                            params.step_acc = acc_pct / 100.0;
                        }
                        ui.end_row();
                    });
            });

        ui.add_space(4.0);

        egui::CollapsingHeader::new("Belt & Mechanics")
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new("phys_mech_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Mass X:");
                        ui.add(
                            egui::DragValue::new(&mut params.mx)
                                .speed(0.01)
                                .range(0.05..=5.0)
                                .suffix(" kg"),
                        );
                        ui.end_row();

                        ui.label("Mass Y:");
                        ui.add(
                            egui::DragValue::new(&mut params.my)
                                .speed(0.02)
                                .range(0.05..=5.0)
                                .suffix(" kg"),
                        );
                        ui.end_row();

                        ui.label("Friction X:");
                        ui.add(
                            egui::DragValue::new(&mut params.ffx)
                                .speed(0.05)
                                .range(0.0..=15.0)
                                .suffix(" N"),
                        );
                        ui.end_row();

                        ui.label("Friction Y:");
                        ui.add(
                            egui::DragValue::new(&mut params.ffy)
                                .speed(0.05)
                                .range(0.0..=15.0)
                                .suffix(" N"),
                        );
                        ui.end_row();

                        ui.label("Backlash:");
                        let mut bl_mm = params.backlash * 1000.0;
                        if ui
                            .add(
                                egui::DragValue::new(&mut bl_mm)
                                    .speed(0.01)
                                    .range(0.0..=1.0)
                                    .suffix(" mm"),
                            )
                            .changed()
                        {
                            params.backlash = bl_mm / 1000.0;
                        }
                        ui.end_row();

                        ui.label("Belt Stiffness:");
                        ui.add(
                            egui::DragValue::new(&mut params.kbelt)
                                .speed(500.0)
                                .range(5e3..=2e5)
                                .suffix(" N/m"),
                        );
                        ui.end_row();

                        ui.label("Pitch Error:");
                        let mut sc_pct = params.scale_err * 100.0;
                        if ui
                            .add(
                                egui::DragValue::new(&mut sc_pct)
                                    .speed(0.01)
                                    .range(0.0..=2.0)
                                    .suffix(" %"),
                            )
                            .changed()
                        {
                            params.scale_err = sc_pct / 100.0;
                        }
                        ui.end_row();
                    });
            });

        ui.add_space(4.0);

        egui::CollapsingHeader::new("Circle Test Job")
            .default_open(false)
            .show(ui, |ui| {
                egui::Grid::new("phys_job_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Radius:");
                        ui.add(
                            egui::DragValue::new(&mut params.radius)
                                .speed(1.0)
                                .range(5.0..=120.0)
                                .suffix(" mm"),
                        );
                        ui.end_row();

                        ui.label("Feed Rate:");
                        ui.add(
                            egui::DragValue::new(&mut params.feed)
                                .speed(1.0)
                                .range(5.0..=200.0)
                                .suffix(" mm/s"),
                        );
                        ui.end_row();

                        ui.label("Rapid Rate:");
                        ui.add(
                            egui::DragValue::new(&mut params.rapid)
                                .speed(1.0)
                                .range(10.0..=300.0)
                                .suffix(" mm/s"),
                        );
                        ui.end_row();

                        ui.label("Acceleration:");
                        ui.add(
                            egui::DragValue::new(&mut params.acc)
                                .speed(10.0)
                                .range(50.0..=3000.0)
                                .suffix(" mm/s²"),
                        );
                        ui.end_row();
                    });
            });
    });

    actions
}

pub fn draw_physics_dashboard(
    ui: &mut egui::Ui,
    params: &PlotterPhysicsParams,
    checks: &DerivedChecks,
    tracker: &LivePhysicsTracker,
    analysis: Option<&CircleAnalysisResult>,
    mag_factor: &mut f32,
) {
    let pal = Palette::from_ui(ui);

    egui::ScrollArea::vertical().show(ui, |ui| {
        let avail_w = (ui.available_width() - 16.0).max(320.0);
        let gap = 10.0;
        let half_w = ((avail_w - gap) * 0.5).max(160.0);

        // 1. 2x2 KPI Grid (never overlaps or overflows horizontally)
        egui::Grid::new("phys_kpi_grid")
            .num_columns(2)
            .spacing([gap, gap])
            .show(ui, |ui| {
                kpi_card(ui, half_w, &pal, "STEPPER & DRV8825", |ui| {
                    ui.label(
                        RichText::new(format!("{:.1} steps/mm", checks.steps_per_mm))
                            .size(16.0)
                            .strong()
                            .color(pal.blue),
                    );
                    ui.label(
                        RichText::new(format!("{:.4} mm/µstep  |  VREF {:.2}V", checks.mm_us, checks.vref))
                            .size(11.0)
                            .monospace(),
                    );
                    let ok = checks.vsup_ok && checks.fstep_ok;
                    ui.label(
                        RichText::new(if ok {
                            format!("● {:.0} Hz (Driver OK)", checks.fstep)
                        } else {
                            "▲ Check Vsup / fstep".to_string()
                        })
                        .size(11.0)
                        .color(if ok { pal.green } else { pal.red }),
                    );
                });

                kpi_card(ui, half_w, &pal, "TORQUE MARGIN", |ui| {
                    ui.label(
                        RichText::new(format!("{:.3} / {:.3} N·m", checks.t_need, checks.t_avail))
                            .size(16.0)
                            .strong()
                            .color(if checks.torque_ok { pal.green } else { pal.red }),
                    );
                    let margin = if checks.t_avail > 1e-6 {
                        ((checks.t_avail - checks.t_need) / checks.t_avail) * 100.0
                    } else {
                        0.0
                    };
                    ui.label(
                        RichText::new(format!("Safety Margin: {:.1}%  |  T_hold: {:.3} N·m", margin, checks.t_max))
                            .size(11.0)
                            .monospace(),
                    );
                });
                ui.end_row();

                kpi_card(ui, half_w, &pal, "LIVE FOLLOWING ERROR", |ui| {
                    let err_mag = tracker.ex_mm.hypot(tracker.ey_mm);
                    ui.label(
                        RichText::new(format!("{:.3} mm", err_mag))
                            .size(16.0)
                            .strong()
                            .color(pal.amber),
                    );
                    ui.label(
                        RichText::new(format!("eX: {:+.3} mm  |  eY: {:+.3} mm", tracker.ex_mm, tracker.ey_mm))
                            .size(11.0)
                            .monospace(),
                    );
                });

                kpi_card(ui, half_w, &pal, "LOAD ANGLE (STEP LOSS > 3.6°)", |ui| {
                    let lost = tracker.peak_lag_deg > 3.6;
                    ui.label(
                        RichText::new(format!("{:.2}° peak", tracker.peak_lag_deg))
                            .size(16.0)
                            .strong()
                            .color(if lost { pal.red } else { pal.green }),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Lag X: {:+.2}°  Y: {:+.2}°  |  Servo {:.1}°",
                            tracker.lag_x_deg, tracker.lag_y_deg, tracker.pen_angle_deg
                        ))
                        .size(11.0)
                        .monospace(),
                    );
                });
                ui.end_row();
            });

        ui.add_space(10.0);

        // 2. Charts Row (side-by-side when wide, stacked when narrow)
        let two_cols = avail_w >= 640.0;
        let chart_w = if two_cols { half_w } else { avail_w };
        if two_cols {
            egui::Grid::new("phys_charts_grid")
                .num_columns(2)
                .spacing([gap, gap])
                .show(ui, |ui| {
                    draw_circle_card(ui, chart_w, &pal, params.radius as f32, analysis, mag_factor);
                    draw_tracking_card(ui, chart_w, &pal, tracker);
                    ui.end_row();
                });
        } else {
            draw_circle_card(ui, chart_w, &pal, params.radius as f32, analysis, mag_factor);
            ui.add_space(gap);
            draw_tracking_card(ui, chart_w, &pal, tracker);
        }

        ui.add_space(10.0);

        // 3. 7-Case Error Source Breakdown
        ui.allocate_ui_with_layout(
            Vec2::new(avail_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::Frame::new()
                    .fill(pal.card_bg)
                    .stroke(pal.card_border)
                    .corner_radius(6.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_min_width((avail_w - 24.0).max(200.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("7-Case Error Source Breakdown").strong());
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Blue = Max  ·  Amber = RMS")
                                    .size(11.0)
                                    .color(pal.muted),
                            );
                            if let Some(res) = analysis {
                                ui.add_space(10.0);
                                let ok = res.max_load_angle_deg <= 3.6;
                                ui.label(
                                    RichText::new(format!(
                                        "Sim Max Load Angle: {:.2}° ({})",
                                        res.max_load_angle_deg,
                                        if ok { "No Lost Steps" } else { "STEP LOSS RISK" }
                                    ))
                                    .monospace()
                                    .strong()
                                    .color(if ok { pal.green } else { pal.red }),
                                );
                            }
                        });
                        ui.add_space(8.0);

                        if let Some(res) = analysis {
                            let max_val = res
                                .cases
                                .iter()
                                .map(|c| c.max_err_mm)
                                .fold(0.01_f64, f64::max);
                            let bar_w = (avail_w - 410.0).max(80.0);

                            egui::Grid::new("physics_cases_grid")
                                .num_columns(3)
                                .spacing([12.0, 6.0])
                                .show(ui, |ui| {
                                    for c in &res.cases {
                                        ui.label(RichText::new(c.name).size(12.0));

                                        let (bar_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(bar_w, 14.0),
                                            Sense::hover(),
                                        );
                                        let p = ui.painter();
                                        p.rect_filled(bar_rect, 3.0, Color32::from_rgb(24, 29, 38));
                                        let frac_max = (c.max_err_mm / max_val).clamp(0.0, 1.0) as f32;
                                        let frac_rms = (c.rms_err_mm / max_val).clamp(0.0, 1.0) as f32;
                                        p.rect_filled(
                                            Rect::from_min_size(
                                                bar_rect.min,
                                                Vec2::new(bar_rect.width() * frac_max, bar_rect.height()),
                                            ),
                                            3.0,
                                            Color32::from_rgb(65, 145, 235),
                                        );
                                        p.rect_filled(
                                            Rect::from_min_size(
                                                bar_rect.min,
                                                Vec2::new(bar_rect.width() * frac_rms, bar_rect.height() * 0.5),
                                            ),
                                            2.0,
                                            Color32::from_rgb(245, 175, 65),
                                        );

                                        ui.label(
                                            RichText::new(format!(
                                                "Max {:6.3} | RMS {:6.3} mm",
                                                c.max_err_mm, c.rms_err_mm
                                            ))
                                            .monospace()
                                            .size(11.5),
                                        );
                                        ui.end_row();
                                    }
                                });
                        } else {
                            ui.label(
                                RichText::new("Running 7-case circle analysis...")
                                    .color(pal.muted),
                            );
                        }
                    });
            },
        );
    });
}

fn kpi_card(
    ui: &mut egui::Ui,
    width: f32,
    pal: &Palette,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, 76.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            egui::Frame::new()
                .fill(pal.card_bg)
                .stroke(pal.card_border)
                .corner_radius(6.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_min_width((width - 20.0).max(100.0));
                    ui.set_min_height(56.0);
                    ui.label(RichText::new(title).size(10.5).strong().color(pal.muted));
                    ui.add_space(3.0);
                    add_contents(ui);
                });
        },
    );
}

fn draw_circle_card(
    ui: &mut egui::Ui,
    width: f32,
    pal: &Palette,
    radius: f32,
    analysis: Option<&CircleAnalysisResult>,
    mag_factor: &mut f32,
) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, 268.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            egui::Frame::new()
                .fill(pal.card_bg)
                .stroke(pal.card_border)
                .corner_radius(6.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    let inner_w = (width - 20.0).max(140.0);
                    ui.set_min_width(inner_w);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Circle Error Magnified").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Slider::new(mag_factor, 1.0..=100.0)
                                    .prefix("x")
                                    .fixed_decimals(0),
                            );
                        });
                    });
                    ui.add_space(4.0);
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(inner_w, 218.0), Sense::hover());
                    draw_circle_plot(ui.painter(), rect, radius, analysis, *mag_factor);
                });
        },
    );
}

fn draw_tracking_card(
    ui: &mut egui::Ui,
    width: f32,
    pal: &Palette,
    tracker: &LivePhysicsTracker,
) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, 268.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            egui::Frame::new()
                .fill(pal.card_bg)
                .stroke(pal.card_border)
                .corner_radius(6.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    let inner_w = (width - 20.0).max(140.0);
                    ui.set_min_width(inner_w);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Live Machine Tracking").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new("Cyan: eX  ·  Amber: eY")
                                    .size(11.0)
                                    .color(pal.muted),
                            );
                        });
                    });
                    ui.add_space(4.0);
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(inner_w, 218.0), Sense::hover());
                    draw_live_sparkline(ui.painter(), rect, tracker);
                });
        },
    );
}

fn draw_circle_plot(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    analysis: Option<&CircleAnalysisResult>,
    mag: f32,
) {
    painter.rect_filled(rect, 4.0, Color32::from_rgb(16, 20, 27));
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0_f32, Color32::from_rgb(42, 50, 64)),
        StrokeKind::Inside,
    );

    let center = rect.center();
    let r_px = rect.width().min(rect.height()) * 0.36;

    painter.line_segment(
        [
            Pos2::new(center.x - r_px * 1.15, center.y),
            Pos2::new(center.x + r_px * 1.15, center.y),
        ],
        Stroke::new(0.8_f32, Color32::from_rgb(35, 42, 54)),
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - r_px * 1.15),
            Pos2::new(center.x, center.y + r_px * 1.15),
        ],
        Stroke::new(0.8_f32, Color32::from_rgb(35, 42, 54)),
    );
    painter.circle_stroke(
        center,
        r_px,
        Stroke::new(1.3_f32, Color32::from_rgb(95, 115, 145)),
    );

    if let Some(res) = analysis {
        if res.circle_samples.len() >= 3 {
            let mut pts: Vec<Pos2> = res
                .circle_samples
                .iter()
                .map(|&(ang, er)| {
                    let scale = if radius > 1e-3 {
                        (radius + er as f32 * mag) / radius
                    } else {
                        1.0
                    };
                    let rr = (r_px * scale).clamp(4.0, rect.height() * 0.46);
                    Pos2::new(
                        center.x + rr * (ang as f32).cos(),
                        center.y - rr * (ang as f32).sin(),
                    )
                })
                .collect();
            if let Some(&first) = pts.first() {
                pts.push(first);
            }
            painter.add(egui::Shape::line(
                pts,
                Stroke::new(1.8_f32, Color32::from_rgb(245, 85, 85)),
            ));
        }
        painter.text(
            rect.left_top() + Vec2::new(10.0, 8.0),
            egui::Align2::LEFT_TOP,
            format!("Gray: Ideal R={:.0}mm  |  Red: Actual (x{:.0})", radius, mag),
            egui::FontId::monospace(10.5),
            Color32::from_rgb(160, 175, 195),
        );
    }
}

fn draw_live_sparkline(painter: &egui::Painter, rect: Rect, tracker: &LivePhysicsTracker) {
    painter.rect_filled(rect, 4.0, Color32::from_rgb(16, 20, 27));
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0_f32, Color32::from_rgb(42, 50, 64)),
        StrokeKind::Inside,
    );

    let mid_y = rect.center().y;
    painter.line_segment(
        [Pos2::new(rect.left() + 6.0, mid_y), Pos2::new(rect.right() - 6.0, mid_y)],
        Stroke::new(1.0_f32, Color32::from_rgb(38, 46, 58)),
    );

    if tracker.history.len() < 2 {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Press Simulate in Control or stream G-code to track live...",
            egui::FontId::proportional(11.5),
            Color32::from_rgb(150, 160, 175),
        );
        return;
    }

    let max_e = tracker
        .history
        .iter()
        .map(|s| s.ex_mm.abs().max(s.ey_mm.abs()))
        .fold(0.05_f64, f64::max) as f32;

    let n = tracker.history.len();
    let pad = 10.0;
    let w = (rect.width() - pad * 2.0).max(1.0);
    let half_h = (rect.height() * 0.40).max(10.0);

    let mut ex_pts = Vec::with_capacity(n);
    let mut ey_pts = Vec::with_capacity(n);
    for (i, s) in tracker.history.iter().enumerate() {
        let x = rect.left() + pad + (i as f32 / (n - 1) as f32) * w;
        ex_pts.push(Pos2::new(x, mid_y - (s.ex_mm as f32 / max_e) * half_h));
        ey_pts.push(Pos2::new(x, mid_y - (s.ey_mm as f32 / max_e) * half_h));
    }

    painter.add(egui::Shape::line(
        ex_pts,
        Stroke::new(1.6_f32, Color32::from_rgb(70, 205, 250)),
    ));
    painter.add(egui::Shape::line(
        ey_pts,
        Stroke::new(1.6_f32, Color32::from_rgb(245, 180, 65)),
    ));
    painter.text(
        rect.left_top() + Vec2::new(10.0, 8.0),
        egui::Align2::LEFT_TOP,
        format!("Scale: ±{:.3} mm", max_e),
        egui::FontId::monospace(10.5),
        Color32::from_rgb(160, 175, 195),
    );
}
