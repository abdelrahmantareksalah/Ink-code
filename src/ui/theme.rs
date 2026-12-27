use egui::{Color32, Stroke, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTheme {
    Light,
    Dark,
}

impl AppTheme {
    pub fn apply(self, ctx: &egui::Context) {
        let p = self.palette();
        let mut visuals = match self {
            AppTheme::Light => egui::Visuals::light(),
            AppTheme::Dark => egui::Visuals::dark(),
        };

        visuals.window_fill = p.surface;
        visuals.panel_fill = p.panel;
        visuals.extreme_bg_color = p.extreme;
        visuals.faint_bg_color = p.backdrop;
        visuals.override_text_color = Some(p.text);
        visuals.selection.bg_fill = p.primary;
        visuals.selection.stroke = Stroke::new(1.5_f32, p.accent);
        visuals.slider_trailing_fill = true;

        let (inactive_fill, inactive_stroke, hovered_fill) = match self {
            AppTheme::Light => (
                Color32::from_rgb(228, 230, 238),
                Color32::from_rgb(152, 158, 178),
                Color32::from_rgb(214, 218, 230),
            ),
            AppTheme::Dark => (
                Color32::from_rgb(54, 58, 70),
                Color32::from_rgb(112, 120, 142),
                Color32::from_rgb(72, 78, 94),
            ),
        };

        visuals.widgets.noninteractive.bg_fill = p.card;
        visuals.widgets.noninteractive.weak_bg_fill = p.panel;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
        visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(8);

        visuals.widgets.inactive.bg_fill = inactive_fill;
        visuals.widgets.inactive.weak_bg_fill = p.panel;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.2_f32, inactive_stroke);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.2_f32, p.text);
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);

        visuals.widgets.hovered.bg_fill = hovered_fill;
        visuals.widgets.hovered.weak_bg_fill = hovered_fill;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, p.accent);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, p.text);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);

        visuals.widgets.active.bg_fill = p.primary;
        visuals.widgets.active.weak_bg_fill = p.banner_bg;
        visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, p.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
        visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);

        ctx.set_visuals(visuals);
        ctx.style_mut(|s| {
            s.spacing.button_padding = egui::vec2(8.0, 4.0);
            s.spacing.item_spacing = egui::vec2(6.0, 6.0);
        });
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            AppTheme::Light => ThemePalette {
                surface: Color32::from_rgb(251, 249, 245),   // #FBF9F5
                panel: Color32::from_rgb(245, 243, 239),     // #F5F3EF
                backdrop: Color32::from_rgb(239, 238, 234),  // #EFEEEA
                card: Color32::WHITE,                        // #FFFFFF
                extreme: Color32::WHITE,                     // #FFFFFF
                hover: Color32::from_rgb(234, 232, 228),     // #EAE8E4
                border: Color32::from_rgb(196, 197, 215),    // #C4C5D7
                text: Color32::from_rgb(27, 28, 26),         // #1B1C1A
                text_muted: Color32::from_rgb(67, 70, 85),   // #434655
                primary: Color32::from_rgb(0, 55, 176),      // #0037B0
                accent: Color32::from_rgb(29, 78, 216),      // #1D4ED8
                banner_bg: Color32::from_rgb(224, 225, 244), // #E0E1F4
                banner_fg: Color32::from_rgb(0, 55, 176),
                console_bg: Color32::WHITE,
                log_tx: Color32::from_rgb(0, 55, 176),
                log_rx: Color32::from_rgb(21, 128, 61),
                log_info: Color32::from_rgb(67, 70, 85),
                log_err: Color32::from_rgb(186, 26, 26),
                dro_x: Color32::from_rgb(186, 26, 26),
                dro_y: Color32::from_rgb(21, 128, 61),
                dro_z: Color32::from_rgb(0, 55, 176),
                bed_paper: Color32::WHITE,
                grid_minor: Color32::from_rgb(232, 233, 240),
                grid_major: Color32::from_rgb(206, 210, 224),
                draw_ink: Color32::from_rgb(29, 78, 216),
                travel_ink: Color32::from_rgba_unmultiplied(217, 119, 6, 175),
                status_ok: Color32::from_rgb(21, 128, 61),
                status_err: Color32::from_rgb(186, 26, 26),
                badge_off_bg: Color32::from_rgb(239, 238, 234),
                badge_off_fg: Color32::from_rgb(113, 114, 130),
                badge_ok_bg: Color32::from_rgb(220, 245, 228),
                badge_ok_fg: Color32::from_rgb(21, 128, 61),
            },
            AppTheme::Dark => ThemePalette {
                surface: Color32::from_rgb(19, 20, 18),      // #131412
                panel: Color32::from_rgb(27, 28, 26),        // #1B1C1A
                backdrop: Color32::from_rgb(14, 14, 12),     // #0E0E0C
                card: Color32::from_rgb(31, 32, 30),         // #1F201E
                extreme: Color32::from_rgb(14, 14, 12),      // #0E0E0C
                hover: Color32::from_rgb(42, 42, 40),        // #2A2A28
                border: Color32::from_rgb(67, 70, 85),       // #434655
                text: Color32::from_rgb(228, 226, 222),      // #E4E2DE
                text_muted: Color32::from_rgb(196, 197, 215),// #C4C5D7
                primary: Color32::from_rgb(29, 78, 216),     // #1D4ED8
                accent: Color32::from_rgb(183, 196, 255),    // #B7C4FF
                banner_bg: Color32::from_rgb(24, 34, 54),
                banner_fg: Color32::from_rgb(183, 196, 255),
                console_bg: Color32::from_rgb(14, 14, 12),
                log_tx: Color32::from_rgb(120, 190, 255),
                log_rx: Color32::from_rgb(90, 225, 145),
                log_info: Color32::from_rgb(180, 188, 202),
                log_err: Color32::from_rgb(255, 140, 132),
                dro_x: Color32::from_rgb(255, 138, 128),
                dro_y: Color32::from_rgb(110, 235, 155),
                dro_z: Color32::from_rgb(183, 196, 255),
                bed_paper: Color32::from_rgb(24, 25, 23),
                grid_minor: Color32::from_rgb(36, 38, 42),
                grid_major: Color32::from_rgb(56, 60, 70),
                draw_ink: Color32::from_rgb(56, 217, 169),
                travel_ink: Color32::from_rgba_unmultiplied(255, 186, 70, 130),
                status_ok: Color32::from_rgb(56, 217, 169),
                status_err: Color32::from_rgb(255, 140, 132),
                badge_off_bg: Color32::from_rgb(42, 42, 40),
                badge_off_fg: Color32::from_rgb(150, 155, 168),
                badge_ok_bg: Color32::from_rgb(24, 64, 44),
                badge_ok_fg: Color32::from_rgb(110, 235, 165),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub surface: Color32,
    pub panel: Color32,
    pub backdrop: Color32,
    pub card: Color32,
    pub extreme: Color32,
    #[allow(dead_code)]
    pub hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub primary: Color32,
    pub accent: Color32,
    pub banner_bg: Color32,
    pub banner_fg: Color32,
    pub console_bg: Color32,
    pub log_tx: Color32,
    pub log_rx: Color32,
    pub log_info: Color32,
    pub log_err: Color32,
    pub dro_x: Color32,
    pub dro_y: Color32,
    pub dro_z: Color32,
    pub bed_paper: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub draw_ink: Color32,
    pub travel_ink: Color32,
    pub status_ok: Color32,
    pub status_err: Color32,
    pub badge_off_bg: Color32,
    pub badge_off_fg: Color32,
    pub badge_ok_bg: Color32,
    pub badge_ok_fg: Color32,
}

impl ThemePalette {
    pub fn from_ui(ui: &Ui) -> Self {
        if ui.visuals().dark_mode {
            AppTheme::Dark.palette()
        } else {
            AppTheme::Light.palette()
        }
    }
}
