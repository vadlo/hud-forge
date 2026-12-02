//! Hud Forge — visual HUD constructor for Team Fortress 2.

// Release builds are GUI-only: without this attribute Windows opens a console
// window before the application window appears.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// The editor keeps a few small helper APIs that are only used by some views.
#![allow(dead_code)]

mod app;
mod assets;
mod layout;
mod model;
mod presets;
mod ui;
mod vdf;

use app::HudForgeApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1500.0, 940.0])
            .with_min_inner_size([1100.0, 680.0])
            .with_title("Hud Forge — конструктор HUD для Team Fortress 2"),
        ..Default::default()
    };

    eframe::run_native(
        "hud-forge",
        options,
        Box::new(|cc| Ok(Box::new(HudForgeApp::new(cc)))),
    )
}
