//! Left file browser for `resource/ui/**/*.res`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{self, RichText, ScrollArea, TextEdit, Ui};

use crate::app::HudForgeApp;
use crate::ui::{section_title, ACCENT, TEXT_DIM};

pub fn show(app: &mut HudForgeApp, ctx: &egui::Context, ui: &mut Ui) {
    section_title(ui, "Файлы HUD");

    let (selected, dirty, root_label, total) = match app.project.as_ref() {
        Some(project) => (
            project.selected.clone(),
            project.dirty.clone(),
            project.root.display().to_string(),
            project.file_entries().len(),
        ),
        None => (None, BTreeSet::new(), String::new(), 0),
    };

    if total == 0 {
        ui.label(
            RichText::new("Проект не открыт.\nНажмите «Открыть» на панели сверху.")
                .color(TEXT_DIM),
        );
        ui.add_space(8.0);
        if ui.button("Открыть папку HUD…").clicked() {
            app.open_folder_dialog(ctx);
        }
        return;
    }

    ui.label(
        RichText::new(root_label)
            .size(11.0)
            .color(TEXT_DIM),
    )
    .on_hover_text("Корень проекта");

    ui.add_space(4.0);
    ui.add(
        TextEdit::singleline(&mut app.file_filter)
            .hint_text("Поиск файла…")
            .desired_width(f32::INFINITY),
    );

    let filter = app.file_filter.trim().to_lowercase();
    let entries: Vec<_> = app
        .project
        .as_ref()
        .map(|project| project.file_entries())
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| filter.is_empty() || entry.rel.to_lowercase().contains(&filter))
        .collect();

    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{} из {total}", entries.len()))
                .size(11.0)
                .color(TEXT_DIM),
        );
        if !dirty.is_empty() {
            ui.label(
                RichText::new(format!("● изменено: {}", dirty.len()))
                    .size(11.0)
                    .color(ACCENT),
            );
        }
    });
    ui.separator();

    let mut chosen: Option<PathBuf> = None;
    ScrollArea::vertical()
        .id_salt("files")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut last_dir = String::new();
            for entry in &entries {
                let directory = entry
                    .rel
                    .rsplit_once('/')
                    .map(|(dir, _)| dir.to_string())
                    .unwrap_or_default();
                if directory != last_dir {
                    if !last_dir.is_empty() {
                        ui.add_space(5.0);
                    }
                    ui.label(
                        RichText::new(if directory.is_empty() {
                            "корень HUD".to_string()
                        } else {
                            directory.clone()
                        })
                        .size(10.5)
                        .color(TEXT_DIM),
                    );
                    last_dir = directory;
                }

                let name = entry
                    .rel
                    .rsplit_once('/')
                    .map(|(_, name)| name)
                    .unwrap_or(entry.rel.as_str());
                let is_selected = selected.as_ref() == Some(&entry.path);
                let is_dirty = dirty.contains(&entry.path);
                let mut text = String::new();
                if is_dirty {
                    text.push_str("● ");
                } else if entry.error.is_some() {
                    text.push_str("! ");
                }
                text.push_str(name);

                let rich = if entry.error.is_some() {
                    RichText::new(text)
                        .color(egui::Color32::from_rgb(255, 108, 96))
                } else if is_selected {
                    RichText::new(text).strong().color(ACCENT)
                } else if is_dirty {
                    RichText::new(text).color(ACCENT)
                } else {
                    RichText::new(text)
                };

                let response = ui
                    .selectable_label(is_selected, rich)
                    .on_hover_text(format!("{}\nэлементов: {}", entry.rel, entry.controls));
                if response.clicked() {
                    chosen = Some(entry.path.clone());
                }
                if let Some(error) = &entry.error {
                    response.on_hover_text(error);
                }
            }

            if entries.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Ничего не найдено").color(TEXT_DIM));
            }
        });

    if let Some(path) = chosen {
        app.select_file(path, ctx);
    }

    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Всего .res:").size(11.0).color(TEXT_DIM));
        ui.label(RichText::new(total.to_string()).size(11.0).color(ACCENT));
    });
}
