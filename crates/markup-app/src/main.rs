#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod control;
mod greeting;
mod icons;
mod pictures;
mod session;
mod settings;
mod surface;
mod theme;
mod update;
mod web;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    // macOS icons carry a margin, others fill their square.
    let icon: &[u8] = if cfg!(target_os = "macos") {
        include_bytes!("../../../assets/icons/app-macos.png")
    } else {
        include_bytes!("../../../assets/icons/app.png")
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Markup")
            .with_icon(eframe::icon_data::from_png_bytes(icon).unwrap_or_default())
            .with_app_id("markup")
            .with_inner_size([1320.0, 820.0])
            .with_min_inner_size([640.0, 420.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("Markup", options, Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx, file)))))
}
