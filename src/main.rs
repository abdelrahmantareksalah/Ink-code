mod gcode;
mod grbl;
mod music;
mod music_import;
mod persistence;
mod sketch;
mod studio;
mod svg_io;
mod twin_bridge;
mod types;
mod ui;
mod vectorizer;

use eframe::egui;

fn load_app_icon() -> Option<egui::IconData> {
    let candidates = [
        std::path::PathBuf::from("assets/icon.png"),
        std::path::PathBuf::from("icon.png"),
    ];
    for path in candidates {
        if let Ok(img) = image::open(&path) {
            let rgba = img.into_rgba8();
            let (width, height) = rgba.dimensions();
            return Some(egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            });
        }
    }
    None
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Ink Code")
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([960.0, 620.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Ink Code",
        options,
        Box::new(|cc| {
            configure_lasergrbl_dark_theme(&cc.egui_ctx);
            Ok(Box::new(ui::PlotterApp::new(cc)))
        }),
    )
}

fn configure_lasergrbl_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(19, 24, 30);
    visuals.panel_fill = egui::Color32::from_rgb(24, 30, 38);
    visuals.extreme_bg_color = egui::Color32::from_rgb(14, 18, 23);
    visuals.faint_bg_color = egui::Color32::from_rgb(30, 38, 48);
    visuals.selection.bg_fill = egui::Color32::from_rgb(36, 118, 182);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(36, 45, 57);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(48, 62, 78);
    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(41, 128, 185);
    ctx.set_visuals(visuals);
}
