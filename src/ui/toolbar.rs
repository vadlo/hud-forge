//! Top toolbar and menus.

use eframe::egui::{self, ComboBox, RichText, Slider, Ui};

use crate::app::HudForgeApp;
use crate::presets::CONTROL_PRESETS;
use crate::ui::{ACCENT, TEXT_DIM};

const RESOLUTIONS: &[(u32, u32)] = &[
    (1024, 768),
    (1280, 720),
    (1280, 960),
    (1440, 900),
    (1600, 900),
    (1680, 1050),
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
];

pub fn show(app: &mut HudForgeApp, ctx: &egui::Context, ui: &mut Ui) {
    egui::menu::bar(ui, |ui| {
        ui.menu_button("Файл", |ui| {
            if ui.button("Открыть папку HUD…\tCtrl+O").clicked() {
                ui.close_menu();
                app.open_folder_dialog(ctx);
            }
            if ui.button("Перезагрузить с диска").clicked() {
                ui.close_menu();
                app.reload_project();
            }
            ui.separator();
            if ui.button("Открыть пример m0rehud").clicked() {
                ui.close_menu();
                app.open_bundled_example(ctx);
            }
            ui.separator();
            if ui.button("Сохранить\tCtrl+S").clicked() {
                ui.close_menu();
                app.save();
            }
            if ui.button("Экспорт в папку…\tCtrl+Shift+S").clicked() {
                ui.close_menu();
                app.export_dialog();
            }
            ui.separator();
            if ui.button("Выход").clicked() {
                ui.close_menu();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });

        ui.menu_button("Правка", |ui| {
            let can_undo = app
                .project
                .as_ref()
                .map(|project| project.can_undo())
                .unwrap_or(false);
            let can_redo = app
                .project
                .as_ref()
                .map(|project| project.can_redo())
                .unwrap_or(false);
            if ui
                .add_enabled(can_undo, egui::Button::new("Отменить\tCtrl+Z"))
                .clicked()
            {
                ui.close_menu();
                app.undo();
            }
            if ui
                .add_enabled(can_redo, egui::Button::new("Повторить\tCtrl+Y"))
                .clicked()
            {
                ui.close_menu();
                app.redo();
            }
            ui.separator();
            if ui.button("Дублировать элемент\tCtrl+D").clicked() {
                ui.close_menu();
                app.duplicate_selected();
            }
            if ui.button("Удалить элемент\tDelete").clicked() {
                ui.close_menu();
                app.delete_selected();
            }
        });

        ui.menu_button("Вид", |ui| {
            if ui.button("Сбросить масштаб\tCtrl+0").clicked() {
                ui.close_menu();
                app.reset_view();
            }
            ui.checkbox(&mut app.show_hidden, "Показывать скрытые элементы");
            ui.checkbox(&mut app.show_grid, "Сетка 64×64");
            ui.separator();
            ui.checkbox(&mut app.scenario.minmode, "Режим Minmode");
            if ui.button("Набор шрифтов по умолчанию").clicked() {
                ui.close_menu();
                if let Some(path) = app.assets.as_ref().and_then(|assets| {
                    assets
                        .font_sets
                        .iter()
                        .find(|set| {
                            set.path
                                .file_name()
                                .map(|name| name.eq_ignore_ascii_case("fonts_scheme.res"))
                                .unwrap_or(false)
                        })
                        .map(|set| set.path.clone())
                }) {
                    app.set_font_set(path, ctx);
                }
            }
        });

        ui.menu_button("Справка", |ui| {
            if ui.button("Горячие клавиши и советы").clicked() {
                ui.close_menu();
                app.show_help = true;
            }
            if ui.button("Об m0rehud").clicked() {
                ui.close_menu();
                app.show_help = true;
            }
        });

        ui.separator();
        ui.label(RichText::new("HUD FORGE").strong().color(ACCENT).size(15.0));
        ui.label(
            RichText::new("конструктор HUD для TF2")
                .color(TEXT_DIM)
                .size(11.0),
        );
    });

    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .button("Открыть")
            .on_hover_text("Выбрать папку HUD")
            .clicked()
        {
            app.open_folder_dialog(ctx);
        }
        if ui
            .button("Сохранить")
            .on_hover_text("Записать изменённые .res")
            .clicked()
        {
            app.save();
        }
        if ui
            .button("Экспорт")
            .on_hover_text("Скопировать HUD целиком")
            .clicked()
        {
            app.export_dialog();
        }
        ui.menu_button("Добавить", |ui| {
            ui.label(
                RichText::new("Типовой элемент в центр экрана:")
                    .size(10.5)
                    .color(TEXT_DIM),
            );
            for preset in CONTROL_PRESETS {
                if ui
                    .button(format!("{}  ·  {}", preset.label, preset.control_name))
                    .on_hover_text(format!("{}×{} единиц HUD", preset.width, preset.height))
                    .clicked()
                {
                    ui.close_menu();
                    app.add_control_from_preset(preset, None);
                }
            }
            ui.separator();
            ui.label(
                RichText::new("Или ПКМ на холсте → «Добавить здесь».")
                    .size(10.5)
                    .color(TEXT_DIM),
            );
        });

        ui.separator();

        let can_undo = app
            .project
            .as_ref()
            .map(|project| project.can_undo())
            .unwrap_or(false);
        let can_redo = app
            .project
            .as_ref()
            .map(|project| project.can_redo())
            .unwrap_or(false);
        if ui
            .add_enabled(can_undo, egui::Button::new("Отменить"))
            .on_hover_text("Ctrl+Z")
            .clicked()
        {
            app.undo();
        }
        if ui
            .add_enabled(can_redo, egui::Button::new("Повторить"))
            .on_hover_text("Ctrl+Y")
            .clicked()
        {
            app.redo();
        }

        ui.separator();
        ui.label("Экран:");
        let current = format!("{}×{}", app.screen_width, app.screen_height);
        ComboBox::from_id_salt("screen-resolution")
            .selected_text(current)
            .width(108.0)
            .show_ui(ui, |ui| {
                for (width, height) in RESOLUTIONS {
                    let selected = *width == app.screen_width && *height == app.screen_height;
                    if ui
                        .selectable_label(selected, format!("{width}×{height}"))
                        .clicked()
                    {
                        app.screen_width = *width;
                        app.screen_height = *height;
                        app.layout_dirty = true;
                    }
                }
            });

        ui.separator();
        ui.label("Шрифты:");
        font_set_combo(app, ctx, ui);

        ui.separator();
        if ui
            .checkbox(&mut app.scenario.minmode, "Minmode")
            .on_hover_text("Показывать _minmode-значения")
            .changed()
        {
            app.scenario_changed();
        }
        ui.checkbox(&mut app.show_hidden, "Скрытые")
            .on_hover_text("Показывать элементы с Visible 0");
        ui.checkbox(&mut app.show_grid, "Сетка");

        ui.separator();
        ui.label("Масштаб");
        let mut zoom = app.zoom;
        if ui
            .add(Slider::new(&mut zoom, 0.25..=3.0).show_value(false))
            .changed()
        {
            app.zoom = zoom;
        }
        if ui.button("Сброс").on_hover_text("Ctrl+0").clicked() {
            app.reset_view();
        }

        let dirty = app
            .project
            .as_ref()
            .map(|project| project.dirty.len())
            .unwrap_or(0);
        if dirty > 0 {
            ui.separator();
            ui.label(
                RichText::new(format!("не сохранено: {dirty}"))
                    .color(ACCENT)
                    .size(12.0),
            );
        }
    });
}

fn font_set_combo(app: &mut HudForgeApp, ctx: &egui::Context, ui: &mut Ui) {
    let sets = app
        .assets
        .as_ref()
        .map(|assets| assets.font_sets.clone())
        .unwrap_or_default();
    if sets.is_empty() {
        ui.label(RichText::new("не найдены").color(TEXT_DIM));
        return;
    }
    let active = app
        .assets
        .as_ref()
        .and_then(|assets| assets.active_font_set.clone());
    let current = active
        .as_ref()
        .and_then(|path| {
            sets.iter()
                .find(|set| &set.path == path)
                .map(|set| set.label.clone())
        })
        .or_else(|| sets.first().map(|set| set.label.clone()))
        .unwrap_or_else(|| "—".to_string());
    let mut chosen = None;
    ComboBox::from_id_salt("font-set")
        .selected_text(current)
        .width(150.0)
        .show_ui(ui, |ui| {
            for set in &sets {
                let selected = active
                    .as_ref()
                    .map(|path| path == &set.path)
                    .unwrap_or(false);
                if ui.selectable_label(selected, &set.label).clicked() {
                    chosen = Some(set.path.clone());
                }
            }
        });
    if let Some(path) = chosen {
        app.set_font_set(path, ctx);
    }
}
