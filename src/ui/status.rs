//! Bottom status bar.

use eframe::egui::{self, RichText, Ui};

use crate::app::HudForgeApp;
use crate::ui::TEXT_DIM;

pub fn show(app: &mut HudForgeApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if let Some(error) = &app.error {
            ui.label(
                RichText::new(format!("Ошибка: {error}"))
                    .color(ui.visuals().error_fg_color)
                    .size(12.0),
            );
        } else {
            ui.label(RichText::new(&app.status).size(12.0));
        }

        let (file, controls, dirty) = match app.project.as_ref() {
            Some(project) => (
                project
                    .selected
                    .as_ref()
                    .map(|path| project.rel_path(path))
                    .unwrap_or_else(|| "файл не выбран".to_string()),
                project
                    .resolved
                    .as_ref()
                    .map(|doc| doc.controls.len())
                    .unwrap_or(0),
                project.dirty.len(),
            ),
            None => ("проект не открыт".to_string(), 0, 0),
        };

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if dirty > 0 {
                ui.label(
                    RichText::new(format!("● {dirty}"))
                        .color(super::ACCENT)
                        .size(11.5),
                );
            }
            ui.label(
                RichText::new(format!("{file} · элементов: {controls}"))
                    .color(TEXT_DIM)
                    .size(11.5),
            )
            .on_hover_text(file);
        });
    });
}
