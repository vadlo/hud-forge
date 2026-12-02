//! Russian-language user interface for Hud Forge.

pub mod browser;
pub mod canvas;
pub mod inspector;
pub mod status;
pub mod toolbar;

use eframe::egui::{self, Color32, Context, Frame, Margin, RichText, Stroke, Ui};

pub const ACCENT: Color32 = Color32::from_rgb(255, 158, 66);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(255, 196, 130);
pub const BG_PANEL: Color32 = Color32::from_rgb(27, 29, 34);
pub const BG_INPUT: Color32 = Color32::from_rgb(18, 20, 24);
pub const TEXT_DIM: Color32 = Color32::from_rgb(150, 154, 163);

pub fn apply_style(ctx: &Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = BG_PANEL;
    style.visuals.window_fill = Color32::from_rgb(32, 34, 40);
    style.visuals.extreme_bg_color = BG_INPUT;
    style.visuals.faint_bg_color = Color32::from_rgb(36, 38, 44);
    style.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(255, 158, 66, 80);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    style.visuals.hyperlink_color = ACCENT_SOFT;
    style.visuals.warn_fg_color = Color32::from_rgb(255, 196, 80);
    style.visuals.error_fg_color = Color32::from_rgb(255, 108, 96);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(45, 48, 55);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(40, 43, 49);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(58, 62, 70));
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(58, 62, 72);
    style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(54, 58, 67);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    style.visuals.widgets.active.bg_fill = Color32::from_rgb(72, 62, 48);
    style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(72, 62, 48);
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    style.visuals.widgets.noninteractive.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(45, 48, 55));
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.slider_width = 120.0;
    style.spacing.interact_size.y = 24.0;
    ctx.set_style(style);
}

pub fn panel_frame() -> Frame {
    Frame::none()
        .fill(BG_PANEL)
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(40, 43, 49)))
}

pub fn section_title(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).strong().color(ACCENT_SOFT).size(14.0));
    ui.add_space(2.0);
}

pub fn dim_label(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).color(TEXT_DIM).size(12.0));
}

pub fn chip(ui: &mut Ui, text: &str) {
    let label = RichText::new(text).size(11.0).color(BG_INPUT);
    egui::Frame::none()
        .fill(ACCENT_SOFT)
        .rounding(egui::Rounding::same(4.0))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.label(label);
        });
}
