//! Right inspector: file info, element tree, properties and conditions.

use eframe::egui::{
    self, CollapsingHeader, Color32, ComboBox, DragValue, Grid, RichText, ScrollArea, TextEdit, Ui,
};

use crate::app::HudForgeApp;
use crate::model::{Condition, ControlPath};
use crate::presets::CONTROL_PRESETS;
use crate::ui::{section_title, ACCENT, TEXT_DIM};

struct TreeRow {
    path: ControlPath,
    name: String,
    control_name: String,
    depth: usize,
    hidden: bool,
}

struct PropRow {
    key: String,
    value: String,
    source: String,
}

struct Action {
    key: String,
    value: String,
    condition: Option<String>,
}

pub fn show(app: &mut HudForgeApp, ctx: &egui::Context, ui: &mut Ui) {
    app.ensure_layout();

    let focused = ctx.memory(|memory| memory.focused());
    if focused != app.last_focused {
        app.last_focused = focused;
        app.edit_undo_pushed = false;
    }

    ScrollArea::vertical()
        .id_salt("inspector-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            file_section(app, ui);
            ui.separator();
            scenario_section(app, ui);
            ui.separator();
            tree_section(app, ui);
            ui.separator();
            add_control_section(app, ui);
            ui.separator();
            selected_section(app, ui);
        });
}

fn file_section(app: &mut HudForgeApp, ui: &mut Ui) {
    section_title(ui, "Открытый файл");
    let Some(project) = app.project.as_ref() else {
        ui.label(RichText::new("Проект не открыт").color(TEXT_DIM));
        return;
    };
    let file = project
        .selected
        .as_ref()
        .map(|path| project.rel_path(path))
        .unwrap_or_else(|| "—".to_string());
    let dirty = project
        .selected
        .as_ref()
        .map(|path| project.dirty.contains(path))
        .unwrap_or(false);
    let controls = project
        .resolved
        .as_ref()
        .map(|doc| doc.controls.len())
        .unwrap_or(0);
    let warnings: Vec<String> = project
        .resolved
        .as_ref()
        .map(|doc| doc.warnings.clone())
        .unwrap_or_default();
    let root_pairs: Vec<(String, String)> = project
        .resolved
        .as_ref()
        .map(|doc| doc.root_pairs.clone())
        .unwrap_or_default();

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&file).strong());
        if dirty {
            ui.label(RichText::new("● изменён").color(ACCENT).size(11.0));
        }
    });
    ui.label(
        RichText::new(format!("Элементов в файле: {controls}"))
            .size(11.5)
            .color(TEXT_DIM),
    );

    if !warnings.is_empty() {
        CollapsingHeader::new(format!("Предупреждения ({})", warnings.len()))
            .id_salt("file-warnings")
            .default_open(false)
            .show(ui, |ui| {
                for warning in warnings.iter().take(24) {
                    ui.label(
                        RichText::new(warning)
                            .size(11.5)
                            .color(ui.visuals().warn_fg_color),
                    );
                }
            });
    }

    if !root_pairs.is_empty() {
        CollapsingHeader::new("Параметры файла")
            .id_salt("root-pairs")
            .default_open(false)
            .show(ui, |ui| {
                for (key, value) in root_pairs.iter().take(40) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(key).size(11.0).color(TEXT_DIM));
                        ui.label(RichText::new(value).size(11.0));
                    });
                }
            });
    }
}

fn scenario_section(app: &mut HudForgeApp, ui: &mut Ui) {
    CollapsingHeader::new("Сценарий и условия")
        .id_salt("scenario")
        .default_open(true)
        .show(ui, |ui| {
            if ui.checkbox(&mut app.scenario.minmode, "Minmode").changed() {
                app.scenario_changed();
            }

            let conditions: Vec<String> = app
                .project
                .as_ref()
                .and_then(|project| project.resolved.as_ref())
                .map(|doc| {
                    doc.conditions
                        .iter()
                        .filter(|name| name.as_str() != "if_minmode")
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();

            if !conditions.is_empty() {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Активные условия (if_*):")
                        .size(11.5)
                        .color(TEXT_DIM),
                );
                for name in conditions {
                    let mut active = app.scenario.conditions.contains(&name);
                    if ui.checkbox(&mut active, &name).changed() {
                        if active {
                            app.scenario.conditions.insert(name);
                        } else {
                            app.scenario.conditions.remove(&name);
                        }
                        app.scenario_changed();
                    }
                }
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Экран:").size(11.5).color(TEXT_DIM));
                let mut width = app.screen_width as i32;
                let mut height = app.screen_height as i32;
                let changed = ui
                    .add(DragValue::new(&mut width).range(320..=7680).speed(1.0))
                    .changed()
                    | ui.add(DragValue::new(&mut height).range(240..=4320).speed(1.0))
                        .changed();
                if changed {
                    app.screen_width = width.max(320) as u32;
                    app.screen_height = height.max(240) as u32;
                    app.layout_dirty = true;
                }
            });
        });
}

fn tree_section(app: &mut HudForgeApp, ui: &mut Ui) {
    let rows: Vec<TreeRow> = {
        let Some(doc) = app
            .project
            .as_ref()
            .and_then(|project| project.resolved.as_ref())
        else {
            return;
        };
        doc.controls
            .iter()
            .enumerate()
            .map(|(index, control)| TreeRow {
                path: control.path.clone(),
                name: control.name.clone(),
                control_name: control.control_name.clone(),
                depth: control.depth,
                hidden: app
                    .layout
                    .as_ref()
                    .and_then(|layout| layout.visible.get(index).copied())
                    .map(|visible| !visible)
                    .unwrap_or(false),
            })
            .collect()
    };

    CollapsingHeader::new(format!("Элементы ({})", rows.len()))
        .id_salt("tree")
        .default_open(true)
        .show(ui, |ui| {
            let selected = app.selected_path.clone();
            let mut chosen = None;
            ScrollArea::vertical()
                .id_salt("tree-scroll")
                .max_height(250.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for row in &rows {
                        ui.horizontal(|ui| {
                            ui.add_space(row.depth as f32 * 11.0);
                            let marker = if row.hidden { "○" } else { "▸" };
                            let mut text = RichText::new(format!("{marker} {}", row.name));
                            if row.hidden {
                                text = text.weak();
                            }
                            let is_selected = selected.as_deref() == Some(row.path.as_slice());
                            if ui.selectable_label(is_selected, text).clicked() {
                                chosen = Some(row.path.clone());
                            }
                            ui.label(RichText::new(&row.control_name).size(10.5).color(TEXT_DIM));
                        });
                    }
                });
            if let Some(path) = chosen {
                app.select_control(Some(path));
            }
            ui.add_space(2.0);
            if ui.button("Снять выделение").clicked() {
                app.select_control(None);
            }
        });
}

fn add_control_section(app: &mut HudForgeApp, ui: &mut Ui) {
    CollapsingHeader::new("Добавить элемент")
        .id_salt("add-control")
        .default_open(true)
        .show(ui, |ui| {
            ui.label(
                RichText::new("Быстрое добавление в центр экрана:")
                    .size(11.5)
                    .color(TEXT_DIM),
            );
            ui.horizontal_wrapped(|ui| {
                for preset in CONTROL_PRESETS {
                    if ui
                        .small_button(preset.label)
                        .on_hover_text(format!(
                            "{} · {}×{}",
                            preset.control_name, preset.width, preset.height
                        ))
                        .clicked()
                    {
                        app.add_control_from_preset(preset, None);
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Свой тип и имя. Подсказка: ПКМ на холсте → «Добавить здесь».")
                    .size(11.0)
                    .color(TEXT_DIM),
            );
            ui.horizontal(|ui| {
                ui.label("Тип:");
                ComboBox::from_id_salt("new-control-type")
                    .selected_text(&app.new_control_type)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for preset in CONTROL_PRESETS {
                            if ui
                                .selectable_label(
                                    app.new_control_type == preset.control_name,
                                    format!("{} · {}", preset.label, preset.control_name),
                                )
                                .clicked()
                            {
                                app.new_control_type = preset.control_name.to_string();
                                app.new_control_name = preset.default_name.to_string();
                            }
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label("Имя:");
                ui.add(
                    TextEdit::singleline(&mut app.new_control_name).desired_width(f32::INFINITY),
                );
            });
            if ui.button("Добавить в центр экрана").clicked() {
                app.add_control();
            }
        });
}

fn selected_section(app: &mut HudForgeApp, ui: &mut Ui) {
    section_title(ui, "Свойства элемента");

    let Some(control) = app.selected_control().cloned() else {
        ui.label(RichText::new("Выберите элемент на холсте или в дереве выше.").color(TEXT_DIM));
        return;
    };
    let path = control.path.clone();

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&control.name).strong().size(15.0));
        ui.label(
            RichText::new(&control.control_name)
                .size(11.5)
                .color(ACCENT),
        );
    });
    ui.label(RichText::new(path.join(" / ")).size(10.5).color(TEXT_DIM));

    ui.horizontal(|ui| {
        if ui.button("Дублировать").on_hover_text("Ctrl+D").clicked() {
            app.duplicate_selected();
            return;
        }
        if ui.button("Удалить").on_hover_text("Delete").clicked() {
            app.delete_selected();
            return;
        }
    });

    let props: Vec<PropRow> = control
        .props
        .values()
        .map(|prop| PropRow {
            key: prop.key.clone(),
            value: prop.value.clone(),
            source: app
                .project
                .as_ref()
                .map(|project| project.rel_path(&prop.src))
                .unwrap_or_default(),
        })
        .collect();

    ui.add_space(4.0);
    let mut actions: Vec<Action> = Vec::new();
    Grid::new("control-properties")
        .num_columns(2)
        .striped(true)
        .spacing([8.0, 5.0])
        .show(ui, |ui| {
            for row in &props {
                ui.label(
                    RichText::new(property_label(&row.key))
                        .size(11.5)
                        .color(TEXT_DIM),
                )
                .on_hover_text(format!("{}\nисточник: {}", row.key, row.source));
                value_editor(ui, app, &path, row, None, &mut actions);
                ui.end_row();
            }
        });
    apply_actions(app, &path, actions);

    ui.add_space(4.0);
    condition_section(app, ui, &path, &control.conditions);

    add_property_section(app, ui, &path);
}

fn condition_section(
    app: &mut HudForgeApp,
    ui: &mut Ui,
    path: &[String],
    conditions: &[Condition],
) {
    if conditions.is_empty() {
        return;
    }
    CollapsingHeader::new(format!("Условия элемента ({})", conditions.len()))
        .id_salt(("control-conditions", path))
        .default_open(false)
        .show(ui, |ui| {
            for (index, condition) in conditions.iter().enumerate() {
                CollapsingHeader::new(&condition.name)
                    .id_salt(("condition", path, index))
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "Значения ниже действуют, когда условие включено в сценарии.",
                            )
                            .size(10.5)
                            .color(TEXT_DIM),
                        );
                        let mut actions: Vec<Action> = Vec::new();
                        Grid::new(("condition-props", path, index))
                            .num_columns(2)
                            .striped(true)
                            .spacing([8.0, 4.0])
                            .show(ui, |ui| {
                                for prop in condition.props.values() {
                                    let row = PropRow {
                                        key: prop.key.clone(),
                                        value: prop.value.clone(),
                                        source: String::new(),
                                    };
                                    ui.label(
                                        RichText::new(property_label(&row.key))
                                            .size(11.0)
                                            .color(TEXT_DIM),
                                    )
                                    .on_hover_text(&row.key);
                                    value_editor(
                                        ui,
                                        app,
                                        path,
                                        &row,
                                        Some(condition.name.clone()),
                                        &mut actions,
                                    );
                                    ui.end_row();
                                }
                            });
                        apply_actions(app, path, actions);
                        for nested in &condition.conditions {
                            ui.label(
                                RichText::new(format!("вложенное условие: {}", nested.name))
                                    .size(10.5)
                                    .color(TEXT_DIM),
                            );
                        }
                    });
            }
        });
}

fn add_property_section(app: &mut HudForgeApp, ui: &mut Ui, path: &[String]) {
    CollapsingHeader::new("Добавить свойство")
        .id_salt(("add-prop", path))
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Ключ:");
                ui.add(
                    TextEdit::singleline(&mut app.new_prop_key)
                        .hint_text("например Image")
                        .desired_width(120.0),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Значение:");
                ui.add(TextEdit::singleline(&mut app.new_prop_value).desired_width(f32::INFINITY));
            });

            let conditions: Vec<String> = app
                .project
                .as_ref()
                .and_then(|project| project.resolved.as_ref())
                .map(|doc| doc.conditions.iter().cloned().collect())
                .unwrap_or_default();
            let current = app
                .new_prop_condition
                .clone()
                .unwrap_or_else(|| "Без условия".to_string());
            ComboBox::from_id_salt(("new-prop-condition", path))
                .selected_text(current)
                .width(200.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(app.new_prop_condition.is_none(), "Без условия")
                        .clicked()
                    {
                        app.new_prop_condition = None;
                    }
                    for name in &conditions {
                        let selected = app.new_prop_condition.as_deref() == Some(name.as_str());
                        if ui.selectable_label(selected, name).clicked() {
                            app.new_prop_condition = Some(name.clone());
                        }
                    }
                });

            if ui.button("Добавить свойство").clicked() {
                let key = app.new_prop_key.trim().to_string();
                let value = app.new_prop_value.clone();
                let condition = app.new_prop_condition.clone();
                if key.is_empty() {
                    app.fail("Укажите ключ свойства");
                } else {
                    app.add_prop(path, &key, &value, condition.as_deref());
                    app.new_prop_key.clear();
                    app.new_prop_value.clear();
                }
            }
        });
}

fn value_editor(
    ui: &mut Ui,
    app: &mut HudForgeApp,
    path: &[String],
    row: &PropRow,
    condition: Option<String>,
    actions: &mut Vec<Action>,
) {
    let key_lower = row.key.to_ascii_lowercase();
    let id = ui.make_persistent_id((
        "prop-value",
        path,
        &row.key,
        condition.as_deref().unwrap_or(""),
    ));

    if key_lower == "font" || key_lower == "fonttext" {
        let fonts = app
            .assets
            .as_ref()
            .map(|assets| assets.font_names())
            .unwrap_or_default();
        let current = if row.value.is_empty() {
            "—".to_string()
        } else {
            row.value.clone()
        };
        let mut chosen: Option<String> = None;
        ComboBox::from_id_salt(id)
            .selected_text(current.clone())
            .width(ui.available_width().min(240.0))
            .show_ui(ui, |ui| {
                for name in &fonts {
                    if ui
                        .selectable_label(name.eq_ignore_ascii_case(&row.value), name)
                        .clicked()
                    {
                        chosen = Some(name.clone());
                    }
                }
            });
        if let Some(name) = chosen {
            actions.push(Action {
                key: row.key.clone(),
                value: name,
                condition,
            });
        }
    } else if key_lower.contains("color") {
        let mut color = app
            .assets
            .as_ref()
            .and_then(|assets| assets.color(&row.value))
            .unwrap_or(Color32::WHITE);
        let mut text = row.value.clone();
        ui.horizontal(|ui| {
            if ui.color_edit_button_srgba(&mut color).changed() {
                let value = format!("{} {} {} {}", color.r(), color.g(), color.b(), color.a());
                actions.push(Action {
                    key: row.key.clone(),
                    value,
                    condition: condition.clone(),
                });
            }
            let response = ui.add(
                TextEdit::singleline(&mut text)
                    .id(id.with("text"))
                    .desired_width(f32::INFINITY),
            );
            if response.changed() {
                actions.push(Action {
                    key: row.key.clone(),
                    value: text,
                    condition,
                });
            }
        });
    } else {
        let mut text = row.value.clone();
        let response = ui.add(
            TextEdit::singleline(&mut text)
                .id(id)
                .desired_width(f32::INFINITY),
        );
        if response.changed() {
            actions.push(Action {
                key: row.key.clone(),
                value: text,
                condition,
            });
        }
    }
}

fn apply_actions(app: &mut HudForgeApp, path: &[String], actions: Vec<Action>) {
    if actions.is_empty() {
        return;
    }
    if !app.edit_undo_pushed {
        app.push_undo();
        app.edit_undo_pushed = true;
    }
    for action in actions {
        app.apply_prop(
            path,
            &action.key,
            &action.value,
            action.condition.as_deref(),
        );
    }
}

fn property_label(key: &str) -> String {
    let lower = key.to_ascii_lowercase();
    let label = match lower.as_str() {
        "xpos" => "X",
        "ypos" => "Y",
        "wide" => "Ширина",
        "tall" => "Высота",
        "zpos" => "Слой (Z)",
        "visible" => "Видимый",
        "enabled" => "Включён",
        "alpha" => "Прозрачность",
        "image" => "Изображение",
        "labeltext" => "Текст",
        "text" => "Текст",
        "font" => "Шрифт",
        "fonttext" => "Шрифт",
        "fgcolor" => "Цвет текста",
        "bgcolor" => "Цвет фона",
        "textalignment" => "Выравнивание",
        "controlname" => "Тип (ControlName)",
        "fieldname" => "Поле (FieldName)",
        "pin_to_sibling" => "Привязка к",
        "pin_corner_to_sibling" => "Угол привязки",
        "pin_to_sibling_corner" => "Свой угол",
        "border" => "Рамка",
        "scaleimage" => "Масштабировать",
        "src_border" => "Рамка (src)",
        _ => return key.to_string(),
    };
    format!("{label}")
}
