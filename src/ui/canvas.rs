//! Canvas: renders the selected `.res` file and handles direct manipulation.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui};

use crate::app::{DragMode, DragState, HudForgeApp, ResizeCorner};
use crate::assets::{sample_label, Assets};
use crate::layout::LayoutContext;
use crate::model::ResolvedDoc;
use crate::presets::CONTROL_PRESETS;
use crate::ui::{ACCENT, ACCENT_SOFT, TEXT_DIM};

pub fn show(app: &mut HudForgeApp, ctx: &egui::Context, ui: &mut Ui) {
    app.ensure_layout();

    let available = ui.available_size_before_wrap();
    let desired = vec2(available.x.max(64.0), available.y.max(64.0));
    let (response, painter) = ui.allocate_painter(desired, Sense::click_and_drag());
    let bounds = response.rect;
    painter.rect_filled(bounds, 0.0, Color32::from_rgb(13, 14, 17));

    let has_project = app
        .project
        .as_ref()
        .and_then(|project| project.resolved.as_ref())
        .is_some();
    if !has_project || app.layout.is_none() {
        painter.text(
            bounds.center(),
            Align2::CENTER_CENTER,
            "Откройте .res файл слева, чтобы увидеть холст",
            FontId::proportional(15.0),
            TEXT_DIM,
        );
        return;
    }

    let logical_width = app.screen_width.max(1) as f32;
    let logical_height = app.screen_height.max(1) as f32;
    let fit = (((bounds.width() - 36.0) / logical_width)
        .min((bounds.height() - 36.0) / logical_height))
    .max(0.02)
        * app.zoom;
    let game_rect = Rect::from_center_size(
        bounds.center() + app.pan,
        vec2(logical_width * fit, logical_height * fit),
    );

    let selected_path = app.selected_path.clone();
    let show_hidden = app.show_hidden;
    let show_grid = app.show_grid;

    let (picked_path, selected_screen_rect) = {
        let project = match app.project.as_ref() {
            Some(project) => project,
            None => return,
        };
        let doc = match project.resolved.as_ref() {
            Some(doc) => doc,
            None => return,
        };
        let layout = match app.layout.as_ref() {
            Some(layout) => layout,
            None => return,
        };
        let assets = match app.assets.as_mut() {
            Some(assets) => assets,
            None => return,
        };

        // Screen backdrop and HUD canvas.
        painter.rect_filled(game_rect.expand(1.0), 5.0, Color32::from_rgb(55, 58, 66));
        painter.rect_filled(game_rect, 4.0, Color32::from_rgb(23, 25, 29));

        if show_grid {
            paint_grid(&painter, game_rect, fit);
        }

        let pointer = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos());
        let logical_pointer = pointer
            .filter(|position| game_rect.contains(*position))
            .map(|position| {
                pos2(
                    (position.x - game_rect.min.x) / fit,
                    (position.y - game_rect.min.y) / fit,
                )
            });
        let hovered = logical_pointer
            .and_then(|position| layout.pick(doc, position.x, position.y, show_hidden));

        let selected_index = selected_path
            .as_deref()
            .and_then(|path| doc.index.get(path).copied());
        let selected_screen_rect =
            selected_index
                .and_then(|index| layout.rect_at(index))
                .map(|rect| {
                    Rect::from_min_size(game_rect.min + rect.min.to_vec2() * fit, rect.size() * fit)
                });

        paint_controls(
            &painter,
            ctx,
            assets,
            doc,
            layout,
            game_rect,
            fit,
            bounds,
            hovered,
            selected_index,
            show_hidden,
        );

        if let Some(index) = hovered {
            if Some(index) != selected_index {
                if let Some(rect) = layout.rect_at(index) {
                    let screen = Rect::from_min_size(
                        game_rect.min + rect.min.to_vec2() * fit,
                        rect.size() * fit,
                    );
                    painter.rect_stroke(
                        screen.expand(1.0),
                        2.0,
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 176, 100, 120)),
                    );
                }
            }
        }

        if let (Some(index), Some(screen)) = (selected_index, selected_screen_rect) {
            painter.rect_stroke(screen.expand(1.0), 2.0, Stroke::new(2.0_f32, ACCENT));
            if let Some(control) = doc.controls.get(index) {
                painter.text(
                    pos2(screen.min.x, screen.min.y - 3.0),
                    Align2::LEFT_BOTTOM,
                    format!("{}  ·  {}", control.name, control.control_name),
                    FontId::proportional(12.0),
                    ACCENT_SOFT,
                );
            }
            for corner in corner_points(screen) {
                let handle = Rect::from_center_size(corner, vec2(9.0, 9.0));
                painter.rect_filled(handle, 1.5, ACCENT);
                painter.rect_stroke(
                    handle,
                    1.5,
                    Stroke::new(1.0_f32, Color32::from_rgb(30, 30, 30)),
                );
            }
        }

        painter.text(
            bounds.left_top() + vec2(12.0, 10.0),
            Align2::LEFT_TOP,
            format!(
                "{}×{}   ·   {}%   ·   {} элементов",
                app.screen_width,
                app.screen_height,
                (app.zoom * 100.0).round() as i32,
                doc.controls.len()
            ),
            FontId::proportional(12.0),
            TEXT_DIM,
        );

        let picked_path =
            hovered.and_then(|index| doc.controls.get(index).map(|control| control.path.clone()));

        (picked_path, selected_screen_rect)
    };

    // ------------------------------------------------------------------
    // Interaction
    // ------------------------------------------------------------------
    if response.secondary_clicked() {
        app.context_menu_pos = response.interact_pointer_pos();
        if let Some(path) = picked_path.clone() {
            app.select_control(Some(path));
        }
    }

    let menu_logical = app.context_menu_pos.and_then(|position| {
        if fit <= 0.0 || !game_rect.contains(position) {
            return None;
        }
        Some((
            (position.x - game_rect.min.x) / fit,
            (position.y - game_rect.min.y) / fit,
        ))
    });
    response.context_menu(|ui| context_menu(app, ui, menu_logical));

    if response.drag_started_by(egui::PointerButton::Primary) {
        if let Some(position) = response.interact_pointer_pos() {
            if game_rect.contains(position) {
                let handle = selected_screen_rect
                    .and_then(|rect| corner_at(rect, position, 11.0))
                    .filter(|_| selected_path.is_some());
                if let (Some(corner), Some(path)) = (handle, selected_path.clone()) {
                    app.drag = Some(DragState {
                        path,
                        mode: DragMode::Resize(corner),
                        last: position,
                        pushed_undo: false,
                        moved: false,
                    });
                } else if let Some(path) = picked_path.clone() {
                    app.select_control(Some(path.clone()));
                    app.drag = Some(DragState {
                        path,
                        mode: DragMode::Move,
                        last: position,
                        pushed_undo: false,
                        moved: false,
                    });
                } else {
                    app.select_control(None);
                }
            } else {
                app.select_control(None);
            }
        }
    }

    if response.clicked_by(egui::PointerButton::Primary) {
        app.select_control(picked_path.clone());
    }

    if response.dragged_by(egui::PointerButton::Primary) {
        if let Some(mut drag) = app.drag.take() {
            let delta_screen = response.drag_delta();
            if delta_screen.length_sq() > 0.0 && fit > 0.0 {
                if !drag.pushed_undo {
                    app.push_undo();
                    drag.pushed_undo = true;
                }
                app.drag_control(&drag.path, delta_screen / fit, drag.mode);
                drag.moved = true;
            }
            drag.last = response.interact_pointer_pos().unwrap_or(drag.last);
            app.drag = Some(drag);
        }
    }

    if response.drag_stopped_by(egui::PointerButton::Primary) {
        if let Some(drag) = app.drag.take() {
            if drag.moved {
                app.ok("Элемент изменён");
            }
        }
    }

    if app.drag.is_some() && !ctx.input(|input| input.pointer.primary_down()) {
        if let Some(drag) = app.drag.take() {
            if drag.moved {
                app.ok("Элемент изменён");
            }
        }
    }

    if response.dragged_by(egui::PointerButton::Middle) {
        app.pan += response.drag_delta();
    }

    if response.hovered() {
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        if scroll.abs() > 0.01 {
            app.zoom = (app.zoom * (scroll * 0.0015).exp()).clamp(0.2, 5.0);
        }
    }
}

fn context_menu(app: &mut HudForgeApp, ui: &mut Ui, position: Option<(f32, f32)>) {
    ui.set_min_width(290.0);
    if let Some((x, y)) = position {
        ui.label(
            egui::RichText::new(format!("Позиция: X {x:.0}  ·  Y {y:.0}"))
                .size(10.5)
                .color(TEXT_DIM),
        );
    } else {
        ui.label(
            egui::RichText::new("Новый элемент будет добавлен в центр экрана")
                .size(10.5)
                .color(TEXT_DIM),
        );
    }
    ui.separator();
    ui.label(egui::RichText::new("Добавить здесь").strong());
    for preset in CONTROL_PRESETS {
        let label = format!("{}   {}", preset.label, preset.control_name);
        if ui
            .button(label)
            .on_hover_text(format!("{}×{} единиц HUD", preset.width, preset.height))
            .clicked()
        {
            app.add_control_from_preset(preset, position);
            ui.close_menu();
        }
    }
    ui.separator();
    if app.selected_path.is_some() {
        if ui.button("Дублировать выбранный\tCtrl+D").clicked() {
            app.duplicate_selected();
            ui.close_menu();
        }
        if ui.button("Удалить выбранный\tDelete").clicked() {
            app.delete_selected();
            ui.close_menu();
        }
    } else {
        ui.label(egui::RichText::new("Элемент не выбран").weak());
    }
    ui.separator();
    if ui.button("Добавить в центр экрана").clicked() {
        app.add_control();
        ui.close_menu();
    }
    if ui.button("Снять выделение").clicked() {
        app.select_control(None);
        ui.close_menu();
    }
}

fn paint_grid(painter: &egui::Painter, game_rect: Rect, fit: f32) {
    let stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 10));
    let step = 64.0 * fit;
    if step < 4.0 {
        return;
    }
    let mut x = game_rect.min.x + step;
    while x < game_rect.max.x {
        painter.line_segment([pos2(x, game_rect.min.y), pos2(x, game_rect.max.y)], stroke);
        x += step;
    }
    let mut y = game_rect.min.y + step;
    while y < game_rect.max.y {
        painter.line_segment([pos2(game_rect.min.x, y), pos2(game_rect.max.x, y)], stroke);
        y += step;
    }
    let center = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 158, 66, 28));
    painter.line_segment(
        [
            pos2(game_rect.center().x, game_rect.min.y),
            pos2(game_rect.center().x, game_rect.max.y),
        ],
        center,
    );
    painter.line_segment(
        [
            pos2(game_rect.min.x, game_rect.center().y),
            pos2(game_rect.max.x, game_rect.center().y),
        ],
        center,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_controls(
    painter: &egui::Painter,
    ctx: &egui::Context,
    assets: &mut Assets,
    doc: &ResolvedDoc,
    layout: &LayoutContext,
    game_rect: Rect,
    fit: f32,
    bounds: Rect,
    hovered: Option<usize>,
    selected: Option<usize>,
    show_hidden: bool,
) {
    let mut order: Vec<usize> = (0..doc.controls.len()).collect();
    order.sort_by_key(|index| (layout.z[*index], doc.controls[*index].order));
    let hud_scale = game_rect.height() / 480.0;

    for index in order {
        let control = &doc.controls[index];
        let visible = layout.visible.get(index).copied().unwrap_or(true);
        if !visible && !show_hidden {
            continue;
        }
        let Some(rect) = layout.rect_at(index) else {
            continue;
        };
        if rect.width() <= 0.1 || rect.height() <= 0.1 {
            continue;
        }
        let screen =
            Rect::from_min_size(game_rect.min + rect.min.to_vec2() * fit, rect.size() * fit);
        if !screen.intersects(bounds) {
            continue;
        }
        let Some(props) = layout.effective(index) else {
            continue;
        };
        let base_alpha = layout.alpha.get(index).copied().unwrap_or(255);
        let alpha = if visible {
            base_alpha as f32 / 255.0
        } else {
            (base_alpha as f32 / 255.0) * 0.35
        };
        let selected_here = selected == Some(index);
        let hovered_here = hovered == Some(index);
        let control_type = control.control_name.to_ascii_lowercase();
        let is_panel = control_type.contains("panel") || control_type.contains("frame");
        let is_button = control_type.contains("button");
        let is_label = control_type.contains("label");

        let mut drew_image = false;
        if let Some(image) = props
            .get("image")
            .or_else(|| props.get("bgimage"))
            .filter(|value| !value.trim().is_empty())
        {
            if let Some(texture) = assets.texture(ctx, image) {
                painter.image(
                    texture.id(),
                    screen,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::from_white_alpha((255.0 * alpha) as u8),
                );
                drew_image = true;
            } else {
                let tint = if selected_here || hovered_here {
                    70
                } else {
                    26
                };
                painter.rect_filled(
                    screen,
                    1.0,
                    Color32::from_rgba_unmultiplied(150, 96, 220, tint),
                );
                let color = Color32::from_rgba_unmultiplied(190, 150, 240, tint + 30);
                painter.line_segment(
                    [screen.left_top(), screen.right_bottom()],
                    Stroke::new(1.0_f32, color),
                );
                painter.line_segment(
                    [screen.right_top(), screen.left_bottom()],
                    Stroke::new(1.0_f32, color),
                );
            }
        }

        if !drew_image {
            if let Some(value) = props.get("bgcolor") {
                if let Some(color) = assets.color(value) {
                    painter.rect_filled(screen, 1.0, with_alpha(color, alpha));
                }
            }
        }

        if is_button && !drew_image {
            painter.rect_filled(
                screen,
                2.0,
                with_alpha(Color32::from_rgb(62, 66, 76), alpha),
            );
            painter.rect_stroke(
                screen,
                2.0,
                Stroke::new(1.0_f32, with_alpha(Color32::from_rgb(120, 126, 140), alpha)),
            );
        } else if is_panel && !drew_image {
            painter.rect_filled(
                screen,
                1.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, (7.0 * alpha) as u8),
            );
            painter.rect_stroke(
                screen,
                1.0,
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(255, 255, 255, (24.0 * alpha) as u8),
                ),
            );
        }

        if selected_here {
            painter.rect_filled(
                screen,
                1.0,
                Color32::from_rgba_unmultiplied(255, 158, 66, 18),
            );
        }

        if let Some(raw_text) = props
            .get("labeltext")
            .or_else(|| props.get("text"))
            .filter(|text| !text.trim().is_empty())
        {
            let text = sample_label(raw_text);
            if !text.is_empty() {
                let font_name = props
                    .get("font")
                    .or_else(|| props.get("fonttext"))
                    .map(String::as_str)
                    .unwrap_or("default");
                let font = assets.font_id(font_name, hud_scale);
                let color = props
                    .get("fgcolor")
                    .and_then(|value| assets.color(value))
                    .map(|color| with_alpha(color, alpha))
                    .unwrap_or_else(|| Color32::from_white_alpha((255.0 * alpha) as u8));
                let alignment = props
                    .get("textalignment")
                    .map(|value| value.to_ascii_lowercase())
                    .unwrap_or_else(|| "center".to_string());
                let (align, anchor) = text_anchor(&alignment, screen);
                let clip = screen.expand(2.0).intersect(bounds);
                let clipped = painter.with_clip_rect(clip);
                let drop_shadow = assets
                    .font_def(font_name)
                    .map(|definition| definition.drop_shadow)
                    .unwrap_or(false);
                if drop_shadow {
                    clipped.text(
                        anchor + vec2(1.5, 1.5),
                        align,
                        &text,
                        font.clone(),
                        Color32::from_black_alpha((170.0 * alpha) as u8),
                    );
                }
                clipped.text(anchor, align, &text, font, color);
            }
        } else if is_label && !drew_image {
            painter.rect_stroke(
                screen,
                1.0,
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(255, 158, 66, (65.0 * alpha) as u8),
                ),
            );
        }
    }
}

fn text_anchor(alignment: &str, rect: Rect) -> (Align2, Pos2) {
    match alignment {
        "left" | "west" => (Align2::LEFT_CENTER, rect.left_center()),
        "right" | "east" => (Align2::RIGHT_CENTER, rect.right_center()),
        "north" | "top" => (Align2::CENTER_TOP, rect.center_top()),
        "south" | "bottom" => (Align2::CENTER_BOTTOM, rect.center_bottom()),
        "north-west" | "northwest" => (Align2::LEFT_TOP, rect.left_top()),
        "north-east" | "northeast" => (Align2::RIGHT_TOP, rect.right_top()),
        "south-west" | "southwest" => (Align2::LEFT_BOTTOM, rect.left_bottom()),
        "south-east" | "southeast" => (Align2::RIGHT_BOTTOM, rect.right_bottom()),
        _ => (Align2::CENTER_CENTER, rect.center()),
    }
}

fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (color.a() as f32 * alpha).clamp(0.0, 255.0) as u8,
    )
}

fn corner_points(rect: Rect) -> [Pos2; 4] {
    [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ]
}

fn corner_at(rect: Rect, position: Pos2, radius: f32) -> Option<ResizeCorner> {
    let corners = [
        (rect.left_top(), ResizeCorner::TopLeft),
        (rect.right_top(), ResizeCorner::TopRight),
        (rect.left_bottom(), ResizeCorner::BottomLeft),
        (rect.right_bottom(), ResizeCorner::BottomRight),
    ];
    corners
        .into_iter()
        .find(|(corner, _)| (position - *corner).length() <= radius)
        .map(|(_, mode)| mode)
}
