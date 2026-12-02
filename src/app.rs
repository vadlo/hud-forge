//! Application state, project lifecycle and editing commands.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Context, Pos2, Vec2};
use serde::{Deserialize, Serialize};

use crate::assets::Assets;
use crate::layout::{self, LayoutContext};
use crate::model::{normalize_lexically, Control, ControlPath, Project, Scenario};
use crate::presets::ControlPreset;
use crate::ui;

const STORAGE_KEY: &str = "hud-forge.state.v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    Move,
    Resize(ResizeCorner),
}

#[derive(Debug, Clone)]
pub struct DragState {
    pub path: ControlPath,
    pub mode: DragMode,
    pub last: Pos2,
    pub pushed_undo: bool,
    pub moved: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct PersistedState {
    project_root: Option<PathBuf>,
    screen_width: u32,
    screen_height: u32,
    show_hidden: bool,
    show_grid: bool,
    minmode: bool,
    conditions: Vec<String>,
    font_set: Option<PathBuf>,
}

pub struct HudForgeApp {
    pub project: Option<Project>,
    pub assets: Option<Assets>,
    pub scenario: Scenario,
    pub screen_width: u32,
    pub screen_height: u32,
    pub selected_path: Option<ControlPath>,
    pub show_hidden: bool,
    pub show_grid: bool,
    pub file_filter: String,
    pub layout: Option<LayoutContext>,
    pub layout_dirty: bool,
    pub zoom: f32,
    pub pan: Vec2,
    pub context_menu_pos: Option<Pos2>,
    pub drag: Option<DragState>,
    pub status: String,
    pub error: Option<String>,
    pub edit_undo_pushed: bool,
    pub last_focused: Option<egui::Id>,
    pub show_help: bool,
    pub new_control_type: String,
    pub new_control_name: String,
    pub new_prop_key: String,
    pub new_prop_value: String,
    pub new_prop_condition: Option<String>,
    preferred_font_set: Option<PathBuf>,
}

impl HudForgeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let persisted = cc.storage.and_then(load_persisted).unwrap_or_default();

        let mut app = HudForgeApp {
            project: None,
            assets: None,
            scenario: Scenario::default(),
            screen_width: if persisted.screen_width == 0 {
                1920
            } else {
                persisted.screen_width
            },
            screen_height: if persisted.screen_height == 0 {
                1080
            } else {
                persisted.screen_height
            },
            selected_path: None,
            show_hidden: persisted.show_hidden,
            show_grid: persisted.show_grid,
            file_filter: String::new(),
            layout: None,
            layout_dirty: true,
            zoom: 1.0,
            pan: Vec2::ZERO,
            context_menu_pos: None,
            drag: None,
            status: "Готово".to_string(),
            error: None,
            edit_undo_pushed: false,
            last_focused: None,
            show_help: false,
            new_control_type: "CExLabel".to_string(),
            new_control_name: "NewLabel".to_string(),
            new_prop_key: String::new(),
            new_prop_value: String::new(),
            new_prop_condition: None,
            preferred_font_set: persisted.font_set.clone(),
        };
        app.scenario.minmode = persisted.minmode;
        app.scenario.conditions = persisted.conditions.into_iter().collect();

        ui::apply_style(&cc.egui_ctx);

        let root = persisted
            .project_root
            .filter(|path| path.is_dir())
            .or_else(|| locate_bundled_hud().map(prepare_example_workspace));
        if let Some(root) = root {
            app.open_project(root, &cc.egui_ctx);
        } else {
            app.status =
                "Откройте папку HUD (например, tf/custom/my_hud) или пример m0rehud.".to_string();
        }
        app
    }

    // ------------------------------------------------------------------
    // Project lifecycle
    // ------------------------------------------------------------------

    pub fn open_folder_dialog(&mut self, ctx: &Context) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Выберите папку HUD (custom/…)")
            .pick_folder()
        {
            self.open_project(folder, ctx);
        }
    }

    pub fn open_bundled_example(&mut self, ctx: &Context) {
        match locate_bundled_hud() {
            Some(bundled) => {
                let root = prepare_example_workspace(bundled);
                self.open_project(root, ctx);
            }
            None => self.fail("Встроенный пример m0rehud не найден рядом с программой"),
        }
    }

    pub fn open_project(&mut self, root: PathBuf, ctx: &Context) {
        let root = normalize_lexically(&root);
        match Project::open(root) {
            Ok(project) => {
                let assets = Assets::load(&project.root, ctx);
                let files = project.file_entries().len();
                let warnings = project.load_warnings.len();
                self.project = Some(project);
                self.assets = Some(assets);
                self.layout = None;
                self.layout_dirty = true;
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
                self.drag = None;
                self.selected_path = self.first_selectable();
                self.edit_undo_pushed = false;

                if let Some(font_set) = self.preferred_font_set.clone() {
                    if let Some(assets) = self.assets.as_mut() {
                        let exists = assets.font_sets.iter().any(|set| set.path == font_set);
                        if exists {
                            assets.set_font_set(ctx, font_set);
                        }
                    }
                }

                let mut message = format!("Загружено файлов: {files}");
                if warnings > 0 {
                    message.push_str(&format!(", предупреждений: {warnings}"));
                }
                self.ok(message);
            }
            Err(error) => self.fail(format!("Не удалось открыть HUD: {error}")),
        }
    }

    pub fn reload_project(&mut self) {
        let result = self.project.as_mut().map(Project::reload_all);
        match result {
            Some(Ok(())) => {
                self.layout_dirty = true;
                self.selected_path = self
                    .selected_path
                    .clone()
                    .filter(|path| self.control(path).is_some())
                    .or_else(|| self.first_selectable());
                self.ok("Проект перезагружен");
            }
            Some(Err(error)) => self.fail(format!("Не удалось перезагрузить: {error}")),
            None => self.fail("Проект не открыт"),
        }
    }

    pub fn select_file(&mut self, path: PathBuf, _ctx: &Context) {
        let result = match self.project.as_mut() {
            Some(project) => project.select(path),
            None => return,
        };
        match result {
            Ok(()) => {
                self.layout_dirty = true;
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
                self.drag = None;
                self.selected_path = self.first_selectable();
                let name = self
                    .project
                    .as_ref()
                    .and_then(|project| project.selected.clone())
                    .map(|path| {
                        path.file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_default()
                    })
                    .unwrap_or_default();
                self.ok(format!("Открыт {name}"));
            }
            Err(error) => self.fail(format!("Не удалось открыть файл: {error}")),
        }
    }

    fn first_selectable(&self) -> Option<ControlPath> {
        let doc = self.project.as_ref()?.resolved.as_ref()?;
        doc.controls.first().map(|control| control.path.clone())
    }

    pub fn save(&mut self) {
        let result = self.project.as_mut().map(Project::save);
        match result {
            Some(Ok(saved)) => {
                if saved == 0 {
                    self.ok("Нет изменений для сохранения");
                } else {
                    self.ok(format!("Сохранено файлов: {saved}"));
                }
            }
            Some(Err(error)) => self.fail(format!("Ошибка сохранения: {error}")),
            None => self.fail("Проект не открыт"),
        }
    }

    pub fn export_dialog(&mut self) {
        if let Some(destination) = rfd::FileDialog::new()
            .set_title("Экспорт HUD в папку")
            .pick_folder()
        {
            self.export_to(destination);
        }
    }

    pub fn export_to(&mut self, destination: PathBuf) {
        let result = self
            .project
            .as_mut()
            .map(|project| project.export_to(&destination));
        match result {
            Some(Ok(copied)) => self.ok(format!(
                "Экспортировано файлов: {copied} → {}",
                destination.display()
            )),
            Some(Err(error)) => self.fail(format!("Ошибка экспорта: {error}")),
            None => self.fail("Проект не открыт"),
        }
    }

    // ------------------------------------------------------------------
    // Selection and layout
    // ------------------------------------------------------------------

    pub fn control(&self, path: &[String]) -> Option<&Control> {
        self.project.as_ref()?.resolved.as_ref()?.control(path)
    }

    pub fn selected_control(&self) -> Option<&Control> {
        self.selected_path
            .as_deref()
            .and_then(|path| self.control(path))
    }

    pub fn select_control(&mut self, path: Option<ControlPath>) {
        if let Some(path) = &path {
            if self.control(path).is_none() {
                return;
            }
        }
        self.selected_path = path;
        self.edit_undo_pushed = false;
    }

    pub fn scenario_changed(&mut self) {
        self.layout_dirty = true;
    }

    pub fn ensure_layout(&mut self) {
        if !self.layout_dirty {
            return;
        }
        self.layout_dirty = false;
        self.layout = self
            .project
            .as_ref()
            .and_then(|project| project.resolved.as_ref())
            .map(|doc| {
                LayoutContext::compute(
                    doc,
                    &self.scenario,
                    self.screen_width as f32,
                    self.screen_height as f32,
                )
            });
    }

    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
    }

    // ------------------------------------------------------------------
    // Editing
    // ------------------------------------------------------------------

    pub fn push_undo(&mut self) {
        if let Some(project) = self.project.as_mut() {
            project.push_undo();
        }
    }

    pub fn undo(&mut self) {
        let result = self.project.as_mut().map(Project::undo);
        match result {
            Some(Ok(true)) => {
                self.layout_dirty = true;
                self.selected_path = self
                    .selected_path
                    .clone()
                    .filter(|path| self.control(path).is_some());
                self.ok("Отменено");
            }
            Some(Ok(false)) => self.ok("Нечего отменять"),
            Some(Err(error)) => self.fail(format!("Ошибка отмены: {error}")),
            None => self.fail("Проект не открыт"),
        }
    }

    pub fn redo(&mut self) {
        let result = self.project.as_mut().map(Project::redo);
        match result {
            Some(Ok(true)) => {
                self.layout_dirty = true;
                self.selected_path = self
                    .selected_path
                    .clone()
                    .filter(|path| self.control(path).is_some());
                self.ok("Повторено");
            }
            Some(Ok(false)) => self.ok("Нечего повторять"),
            Some(Err(error)) => self.fail(format!("Ошибка повтора: {error}")),
            None => self.fail("Проект не открыт"),
        }
    }

    pub fn apply_prop(&mut self, path: &[String], key: &str, value: &str, condition: Option<&str>) {
        let result = match self.project.as_mut() {
            Some(project) => project.set_prop(path, key, value, condition),
            None => return,
        };
        match result {
            Ok(()) => {
                self.layout_dirty = true;
                self.error = None;
            }
            Err(error) => self.fail(format!("Не удалось изменить {key}: {error}")),
        }
    }

    pub fn apply_props(
        &mut self,
        path: &[String],
        values: &[(String, String)],
        condition: Option<&str>,
    ) {
        let result = match self.project.as_mut() {
            Some(project) => project.set_props(path, values, condition),
            None => return,
        };
        match result {
            Ok(()) => {
                self.layout_dirty = true;
                self.error = None;
            }
            Err(error) => self.fail(format!("Не удалось изменить свойства: {error}")),
        }
    }

    pub fn add_prop(&mut self, path: &[String], key: &str, value: &str, condition: Option<&str>) {
        if key.trim().is_empty() {
            self.fail("Имя свойства не может быть пустым");
            return;
        }
        self.push_undo();
        self.apply_prop(path, key.trim(), value, condition);
        self.ok(format!("Добавлено свойство {}", key.trim()));
    }

    pub fn set_control_name(&mut self, path: &[String], value: &str) {
        self.apply_prop(path, "ControlName", value.trim(), None);
    }

    pub fn add_control(&mut self) {
        let control_type = self.new_control_type.clone();
        let name = self.new_control_name.clone();
        self.add_control_at(&control_type, &name, 260.0, 225.0, 120.0, 30.0);
    }

    /// Adds a typified element, centred on `center` in HUD coordinates or in
    /// the middle of the screen when no position is given.
    pub fn add_control_from_preset(&mut self, preset: &ControlPreset, center: Option<(f32, f32)>) {
        let (center_x, center_y) = center.unwrap_or((
            self.screen_width as f32 / 2.0,
            self.screen_height as f32 / 2.0,
        ));
        let max_x = (self.screen_width as f32 - preset.width).max(0.0);
        let max_y = (self.screen_height as f32 - preset.height).max(0.0);
        let x = (center_x - preset.width / 2.0).clamp(0.0, max_x);
        let y = (center_y - preset.height / 2.0).clamp(0.0, max_y);
        self.add_control_at(
            preset.control_name,
            preset.default_name,
            x,
            y,
            preset.width,
            preset.height,
        );
    }

    fn add_control_at(
        &mut self,
        control_type: &str,
        name: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        if self.project.is_none() {
            self.fail("Проект не открыт");
            return;
        }
        self.push_undo();
        let result = match self.project.as_mut() {
            Some(project) => project.add_control(control_type, name, x, y, width, height),
            None => return,
        };
        match result {
            Ok(path) => {
                self.layout_dirty = true;
                self.selected_path = Some(path);
                self.ok(format!("Добавлен элемент {control_type}"));
            }
            Err(error) => self.fail(format!("Не удалось добавить элемент: {error}")),
        }
    }

    pub fn duplicate_selected(&mut self) {
        let Some(path) = self.selected_path.clone() else {
            self.fail("Элемент не выбран");
            return;
        };
        self.push_undo();
        let result = match self.project.as_mut() {
            Some(project) => project.duplicate_control(&path),
            None => return,
        };
        match result {
            Ok(path) => {
                self.layout_dirty = true;
                self.selected_path = Some(path);
                self.ok("Элемент продублирован");
            }
            Err(error) => self.fail(format!("Не удалось продублировать: {error}")),
        }
    }

    pub fn delete_selected(&mut self) {
        let Some(path) = self.selected_path.clone() else {
            self.fail("Элемент не выбран");
            return;
        };
        self.push_undo();
        let result = match self.project.as_mut() {
            Some(project) => project.remove_control(&path),
            None => return,
        };
        match result {
            Ok(true) => {
                self.layout_dirty = true;
                self.selected_path = path
                    .split_last()
                    .map(|(_, parent)| parent.to_vec())
                    .filter(|parent| !parent.is_empty())
                    .filter(|parent| self.control(parent).is_some());
                self.ok("Элемент удалён");
            }
            Ok(false) => {
                self.fail("Элемент объявлен во включённом файле и не может быть удалён здесь");
            }
            Err(error) => self.fail(format!("Не удалось удалить: {error}")),
        }
    }

    pub fn nudge_selected(&mut self, dx: f32, dy: f32) {
        let Some(path) = self.selected_path.clone() else {
            return;
        };
        self.ensure_layout();
        let Some(layout) = self.layout.as_ref() else {
            return;
        };
        let Some(doc) = self.project.as_ref().and_then(|p| p.resolved.as_ref()) else {
            return;
        };
        let Some(index) = doc.index.get(&path).copied() else {
            return;
        };
        let Some(control) = doc.controls.get(index) else {
            return;
        };
        let parent_rect = control
            .parent
            .and_then(|parent| layout.rect_at(parent))
            .unwrap_or(layout.screen);
        let Some(props) = layout.effective(index) else {
            return;
        };
        let xpos = props
            .get("xpos")
            .cloned()
            .unwrap_or_else(|| "0".to_string());
        let ypos = props
            .get("ypos")
            .cloned()
            .unwrap_or_else(|| "0".to_string());
        let new_x = layout::nudge_x(&xpos, dx, parent_rect.width(), layout.scale);
        let new_y = layout::nudge_y(&ypos, dy, parent_rect.height(), layout.scale);
        self.push_undo();
        self.apply_props(
            &path,
            &[("XPos".to_string(), new_x), ("YPos".to_string(), new_y)],
            None,
        );
        self.ok("Позиция изменена");
    }

    pub fn drag_control(&mut self, path: &[String], delta: Vec2, mode: DragMode) {
        self.ensure_layout();
        let Some(layout) = self.layout.as_ref() else {
            return;
        };
        let Some(doc) = self.project.as_ref().and_then(|p| p.resolved.as_ref()) else {
            return;
        };
        let Some(index) = doc.index.get(path).copied() else {
            return;
        };
        let Some(control) = doc.controls.get(index) else {
            return;
        };
        let parent_rect = control
            .parent
            .and_then(|parent| layout.rect_at(parent))
            .unwrap_or(layout.screen);
        let Some(props) = layout.effective(index) else {
            return;
        };
        let xpos = props
            .get("xpos")
            .cloned()
            .unwrap_or_else(|| "0".to_string());
        let ypos = props
            .get("ypos")
            .cloned()
            .unwrap_or_else(|| "0".to_string());
        let wide = props
            .get("wide")
            .cloned()
            .unwrap_or_else(|| "0".to_string());
        let tall = props
            .get("tall")
            .cloned()
            .unwrap_or_else(|| "0".to_string());

        let (w_delta, h_delta, x_delta, y_delta) = match mode {
            DragMode::Move => (0.0, 0.0, delta.x, delta.y),
            DragMode::Resize(corner) => match corner {
                ResizeCorner::BottomRight => (delta.x, delta.y, 0.0, 0.0),
                ResizeCorner::BottomLeft => (-delta.x, delta.y, delta.x, 0.0),
                ResizeCorner::TopRight => (delta.x, -delta.y, 0.0, delta.y),
                ResizeCorner::TopLeft => (-delta.x, -delta.y, delta.x, delta.y),
            },
        };

        let new_x = layout::nudge_x(&xpos, x_delta, parent_rect.width(), layout.scale);
        let new_y = layout::nudge_y(&ypos, y_delta, parent_rect.height(), layout.scale);
        let new_w = layout::resize_width(&wide, w_delta, parent_rect.width(), layout.scale);
        let new_h = layout::resize_height(&tall, h_delta, parent_rect.height(), layout.scale);

        let mut values = vec![("XPos".to_string(), new_x), ("YPos".to_string(), new_y)];
        if !matches!(mode, DragMode::Move) {
            values.push(("Wide".to_string(), new_w));
            values.push(("Tall".to_string(), new_h));
        }
        self.apply_props(path, &values, None);
    }

    pub fn set_font_set(&mut self, path: PathBuf, ctx: &Context) {
        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Some(assets) = self.assets.as_mut() {
            assets.set_font_set(ctx, path.clone());
        }
        self.preferred_font_set = Some(path);
        self.ok(format!("Набор шрифтов: {label}"));
    }

    // ------------------------------------------------------------------
    // Status helpers
    // ------------------------------------------------------------------

    pub fn ok(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.error = None;
    }

    pub fn fail(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.status = message.clone();
        self.error = Some(message);
    }

    // ------------------------------------------------------------------
    // Keyboard and frame
    // ------------------------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let input = ctx.input(|input| input.clone());

        if input.modifiers.command && input.key_pressed(egui::Key::S) {
            if input.modifiers.shift {
                self.export_dialog();
            } else {
                self.save();
            }
        }
        if input.modifiers.command && input.key_pressed(egui::Key::O) {
            self.open_folder_dialog(ctx);
        }
        if input.modifiers.command && input.key_pressed(egui::Key::Z) {
            if input.modifiers.shift {
                self.redo();
            } else {
                self.undo();
            }
        }
        if input.modifiers.command && input.key_pressed(egui::Key::Y) {
            self.redo();
        }
        if input.modifiers.command && input.key_pressed(egui::Key::D) {
            self.duplicate_selected();
        }
        if input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace) {
            self.delete_selected();
        }

        let step = if input.modifiers.shift { 10.0 } else { 1.0 };
        if input.key_pressed(egui::Key::ArrowLeft) {
            self.nudge_selected(-step, 0.0);
        }
        if input.key_pressed(egui::Key::ArrowRight) {
            self.nudge_selected(step, 0.0);
        }
        if input.key_pressed(egui::Key::ArrowUp) {
            self.nudge_selected(0.0, -step);
        }
        if input.key_pressed(egui::Key::ArrowDown) {
            self.nudge_selected(0.0, step);
        }
        if input.key_pressed(egui::Key::Escape) {
            self.drag = None;
            self.show_help = false;
        }
        if input.modifiers.command && input.key_pressed(egui::Key::Num0) {
            self.reset_view();
        }
    }

    fn help_window(&mut self, ctx: &Context) {
        let mut open = self.show_help;
        egui::Window::new("Справка — Hud Forge")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .default_height(620.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(600.0)
                    .show(ui, |ui| {
                        ui.heading("Быстрый старт");
                        ui.label("• Выберите .res файл в списке слева.");
                        ui.label("• Щёлкните элемент на холсте или в дереве.");
                        ui.label("• Тяните элемент мышью, размер — за угловые маркеры.");
                        ui.label("• Меняйте свойства справа. Изменения попадают в открытый файл.");
                        ui.add_space(4.0);
                        ui.separator();
                        ui.heading("Добавление элементов");
                        ui.label(
                            "• ПКМ (правая кнопка мыши) на холсте → «Добавить здесь»: \
                             типовой элемент появится в точке клика.",
                        );
                        ui.label("• Кнопка «Добавить» на верхней панели — добавить в центр экрана.");
                        ui.label("• Блок «Добавить элемент» справа — быстрые кнопки и свой тип/имя.");
                        ui.label(
                            "• В контекстном меню можно дублировать (Ctrl+D) или удалять (Delete) \
                             выбранный элемент, а также снять выделение.",
                        );
                        ui.label(
                            egui::RichText::new(
                                "Типовые элементы: Панель, Метка, Изображение, Кнопка, \
                                 Кнопка-картинка, HUD-картинка, Иконка, Чекбокс, Прогресс-бар, \
                                 Поле ввода, Список, Рамка.",
                            )
                            .weak(),
                        );
                        ui.add_space(4.0);
                        ui.separator();
                        ui.heading("Редактирование");
                        ui.label("• Координаты VGUI: c/r/s/p/f, арифметика, Pin_To_Sibling, _Minmode.");
                        ui.label("• Условия if_* и Minmode переключаются в блоке «Сценарий и условия».");
                        ui.label("• Свойства редактируются прямо в полях инспектора.");
                        ui.label("• Стрелки сдвигают на 1 (Shift — на 10), Ctrl+Z/Ctrl+Y — отмена/повтор.");
                        ui.add_space(4.0);
                        ui.separator();
                        ui.heading("Файлы и сохранение");
                        ui.label("• Правки пишутся в текущий .res; элементы из #base получают переопределения.");
                        ui.label("• Ctrl+S сохраняет изменённые .res, Ctrl+Shift+S экспортирует всю папку HUD.");
                        ui.add_space(4.0);
                        ui.separator();
                        ui.heading("Горячие клавиши");
                        egui::Grid::new("help-keys")
                            .num_columns(2)
                            .spacing([24.0, 4.0])
                            .show(ui, |ui| {
                                for (keys, action) in [
                                    ("Ctrl+S", "Сохранить"),
                                    ("Ctrl+Shift+S", "Экспорт в папку"),
                                    ("Ctrl+O", "Открыть папку HUD"),
                                    ("Ctrl+Z / Ctrl+Y", "Отменить / повторить"),
                                    ("Ctrl+D", "Дублировать элемент"),
                                    ("Delete", "Удалить элемент"),
                                    ("ПКМ на холсте", "Контекстное меню «Добавить здесь»"),
                                    ("Стрелки", "Сдвиг на 1 (Shift — на 10)"),
                                    ("Колесо мыши", "Масштаб холста"),
                                    ("Средняя кнопка", "Панорамирование"),
                                    ("Ctrl+0", "Сбросить масштаб"),
                                    ("Esc", "Снять выделение / закрыть справку"),
                                ] {
                                    ui.label(egui::RichText::new(keys).strong());
                                    ui.label(action);
                                    ui.end_row();
                                }
                            });
                        ui.add_space(4.0);
                        ui.separator();
                        ui.label(
                            egui::RichText::new(
                                "Полное руководство по функционалу: docs/USER_GUIDE.md \
                                 (в комплекте и на GitHub).",
                            )
                            .weak(),
                        );
                        ui.label(
                            egui::RichText::new("Колесо мыши масштабирует холст, средняя кнопка панорамирует.").weak(),
                        );
                    });
            });
        self.show_help = open;
    }
}

impl eframe::App for HudForgeApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.handle_shortcuts(ctx);

        egui::TopBottomPanel::top("hud-forge-toolbar")
            .frame(ui::panel_frame())
            .show(ctx, |ui| {
                ui::toolbar::show(self, ctx, ui);
            });

        egui::TopBottomPanel::bottom("hud-forge-status")
            .frame(ui::panel_frame())
            .show(ctx, |ui| {
                ui::status::show(self, ui);
            });

        egui::SidePanel::left("hud-forge-browser")
            .resizable(true)
            .default_width(292.0)
            .width_range(200.0..=560.0)
            .frame(ui::panel_frame())
            .show(ctx, |ui| {
                ui::browser::show(self, ctx, ui);
            });

        egui::SidePanel::right("hud-forge-inspector")
            .resizable(true)
            .default_width(372.0)
            .width_range(280.0..=660.0)
            .frame(ui::panel_frame())
            .show(ctx, |ui| {
                ui::inspector::show(self, ctx, ui);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui::canvas::show(self, ctx, ui);
            });

        self.help_window(ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let state = PersistedState {
            project_root: self.project.as_ref().map(|project| project.root.clone()),
            screen_width: self.screen_width,
            screen_height: self.screen_height,
            show_hidden: self.show_hidden,
            show_grid: self.show_grid,
            minmode: self.scenario.minmode,
            conditions: self.scenario.conditions.iter().cloned().collect(),
            font_set: self
                .assets
                .as_ref()
                .and_then(|assets| assets.active_font_set.clone())
                .or_else(|| self.preferred_font_set.clone()),
        };
        if let Ok(text) = serde_json::to_string(&state) {
            storage.set_string(STORAGE_KEY, text);
        }
    }
}

fn load_persisted(storage: &dyn eframe::Storage) -> Option<PersistedState> {
    let text = storage.get_string(STORAGE_KEY)?;
    serde_json::from_str(&text).ok()
}

fn locate_bundled_hud() -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(current) = std::env::current_dir() {
        roots.push(current);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            roots.push(parent.to_path_buf());
        }
    }

    for root in roots {
        let mut directory = root;
        for _ in 0..6 {
            for candidate in [
                "assets/base-hud",
                "hud-forge/assets/base-hud",
                "../assets/base-hud",
            ] {
                let path = normalize_lexically(&directory.join(candidate));
                if path.join("resource/ui").is_dir() {
                    return Some(path);
                }
            }
            if !directory.pop() {
                break;
            }
        }
    }
    None
}

pub fn is_dirty(project: Option<&Project>, path: &Path) -> bool {
    project.is_some_and(|project| project.dirty.contains(path))
}

/// Copies the bundled m0rehud example into a user-writable workspace once so
/// that saving never modifies the files shipped with the program.
fn prepare_example_workspace(bundled: PathBuf) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    let destination = base.join("HudForge").join("workspace").join("base-hud");
    if destination.join("resource/ui").is_dir() {
        return destination;
    }
    if copy_tree(&bundled, &destination).is_ok() {
        destination
    } else {
        bundled
    }
}

fn copy_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    for entry in walkdir::WalkDir::new(source).follow_links(false) {
        let entry = entry.map_err(std::io::Error::other)?;
        let relative = match entry.path().strip_prefix(source) {
            Ok(relative) => relative,
            Err(_) => continue,
        };
        let target = destination.join(relative);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}
