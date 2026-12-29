mod gcode;
mod glb_loader;
mod grbl;
mod music;
mod music_import;
mod persistence;
mod physics_sim;
mod sketch;
mod studio;
mod svg_io;
mod twin_3d;
mod twin_bridge;
mod types;
mod ui;
mod vectorizer;

use eframe::egui;

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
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
        depth_buffer: 24,
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Ink Code",
        options,
        Box::new(|cc| {
            ui::theme::AppTheme::Light.apply(&cc.egui_ctx);
            Ok(Box::new(ui::PlotterApp::new(cc)))
        }),
    )
}
