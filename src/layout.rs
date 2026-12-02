//! VGUI layout engine.
//!
//! TF2 HUD coordinates are authored for a 640x480 canvas and scale with the
//! screen height.  This module understands the alignment prefixes (`c`, `r`,
//! `s`, `p`, `f`), arithmetic expressions like `c-175+10` and the
//! `Pin_To_Sibling` anchor system.

use std::collections::{BTreeMap, HashMap};

use egui::{pos2, vec2, Pos2, Rect, Vec2};

use crate::model::{Control, ResolvedDoc, Scenario};

#[derive(Debug, Clone)]
pub struct LayoutContext {
    pub screen: Rect,
    pub scale: f32,
    pub rects: Vec<Option<Rect>>,
    pub z: Vec<i32>,
    pub visible: Vec<bool>,
    pub alpha: Vec<u8>,
    pub effective: Vec<BTreeMap<String, String>>,
    names: HashMap<String, Vec<usize>>,
}

impl LayoutContext {
    pub fn compute(doc: &ResolvedDoc, scenario: &Scenario, width: f32, height: f32) -> Self {
        let effective: Vec<BTreeMap<String, String>> = doc
            .controls
            .iter()
            .map(|control| control.effective(scenario))
            .collect();
        let z = effective
            .iter()
            .map(|props| {
                props
                    .get("zpos")
                    .and_then(|value| value.trim().parse::<i32>().ok())
                    .unwrap_or(0)
            })
            .collect();
        let visible = effective
            .iter()
            .map(|props| {
                let shown = props
                    .get("visible")
                    .map(|value| !is_zero(value))
                    .unwrap_or(true);
                let alpha = props
                    .get("alpha")
                    .and_then(|value| parse_alpha(value))
                    .unwrap_or(255);
                shown && alpha > 0
            })
            .collect();
        let alpha = effective
            .iter()
            .map(|props| {
                props
                    .get("alpha")
                    .and_then(|value| parse_alpha(value))
                    .unwrap_or(255)
            })
            .collect();
        let mut names: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, control) in doc.controls.iter().enumerate() {
            names
                .entry(control.name.to_ascii_lowercase())
                .or_default()
                .push(index);
        }
        let mut context = LayoutContext {
            screen: Rect::from_min_size(pos2(0.0, 0.0), vec2(width.max(1.0), height.max(1.0))),
            scale: height.max(1.0) / 480.0,
            rects: vec![None; doc.controls.len()],
            z,
            visible,
            alpha,
            effective,
            names,
        };
        let mut visiting = vec![false; doc.controls.len()];
        for index in 0..doc.controls.len() {
            compute_rect(&mut context, doc, index, &mut visiting);
        }
        context
    }

    pub fn rect(&self, control: &Control, _doc: &ResolvedDoc) -> Option<Rect> {
        self.rects.get(control.order).copied().flatten()
    }

    pub fn rect_at(&self, index: usize) -> Option<Rect> {
        self.rects.get(index).copied().flatten()
    }

    pub fn is_visible(&self, _control: &Control, _scenario: &Scenario) -> bool {
        self.visible.get(_control.order).copied().unwrap_or(true)
    }

    pub fn z(&self, control: &Control, _scenario: &Scenario) -> i32 {
        self.z.get(control.order).copied().unwrap_or(0)
    }

    pub fn effective(&self, index: usize) -> Option<&BTreeMap<String, String>> {
        self.effective.get(index)
    }

    pub fn pick(
        &self,
        doc: &ResolvedDoc,
        x: f32,
        y: f32,
        show_hidden: bool,
    ) -> Option<usize> {
        let point = pos2(x, y);
        let mut best: Option<(i32, usize)> = None;
        for (index, control) in doc.controls.iter().enumerate() {
            let Some(rect) = self.rects[index] else {
                continue;
            };
            if !rect.contains(point) {
                continue;
            }
            if !self.visible[index] && !show_hidden {
                continue;
            }
            let z = self.z[index];
            if best.map_or(true, |(best_z, best_order)| {
                z > best_z || (z == best_z && control.order > best_order)
            }) {
                best = Some((z, control.order));
            }
        }
        best.map(|(_, order)| order)
    }

    fn find_sibling(
        &self,
        doc: &ResolvedDoc,
        index: usize,
        name: &str,
    ) -> Option<usize> {
        let candidates = self.names.get(&name.to_ascii_lowercase())?;
        let parent = doc.controls.get(index).and_then(|control| control.parent);
        candidates
            .iter()
            .copied()
            .find(|candidate| doc.controls[*candidate].parent == parent)
            .or_else(|| candidates.first().copied())
    }
}

fn compute_rect(
    context: &mut LayoutContext,
    doc: &ResolvedDoc,
    index: usize,
    visiting: &mut [bool],
) -> Option<Rect> {
    if let Some(rect) = context.rects.get(index).copied().flatten() {
        return Some(rect);
    }
    if visiting.get(index).copied().unwrap_or(true) {
        return None;
    }
    visiting[index] = true;

    let control = &doc.controls[index];
    let props = context.effective[index].clone();
    let parent_rect = match control.parent {
        Some(parent) => compute_rect(context, doc, parent, visiting).unwrap_or(context.screen),
        None => context.screen,
    };
    let width = resolve_size(
        props.get("wide").map(String::as_str),
        parent_rect.width(),
        context.scale,
    );
    let height = resolve_size(
        props.get("tall").map(String::as_str),
        parent_rect.height(),
        context.scale,
    );

    let pin = props
        .get("pin_to_sibling")
        .map(String::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != "0");
    if let Some(pin_name) = pin {
        if let Some(sibling) = context.find_sibling(doc, index, pin_name) {
            if let Some(sibling_rect) = compute_rect(context, doc, sibling, visiting) {
                let reference_corner = parse_corner(props.get("pin_corner_to_sibling"));
                let own_corner = parse_corner(props.get("pin_to_sibling_corner"));
                let reference = corner_point(sibling_rect, reference_corner);
                let own_offset = corner_offset(own_corner, vec2(width, height));
                let dx = resolve_offset(props.get("xpos").map(String::as_str), context.scale);
                let dy = resolve_offset(props.get("ypos").map(String::as_str), context.scale);
                let rect = Rect::from_min_size(
                    pos2(reference.x + dx - own_offset.x, reference.y + dy - own_offset.y),
                    vec2(width, height),
                );
                context.rects[index] = Some(rect);
                visiting[index] = false;
                return Some(rect);
            }
        }
    }

    let x = resolve_coord(
        props.get("xpos").map(String::as_str),
        parent_rect,
        Axis::X,
        context.scale,
    );
    let y = resolve_coord(
        props.get("ypos").map(String::as_str),
        parent_rect,
        Axis::Y,
        context.scale,
    );
    let rect = Rect::from_min_size(pos2(x, y), vec2(width, height));
    context.rects[index] = Some(rect);
    visiting[index] = false;
    Some(rect)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CoordExpr {
    align: Align,
    scaled: bool,
    value: f32,
}

fn parse_coord_expr(input: &str) -> CoordExpr {
    let mut text = input.trim();
    let mut align = Align::Start;
    if let Some(rest) = text.strip_prefix(['c', 'C']) {
        align = Align::Center;
        text = rest;
    } else if let Some(rest) = text.strip_prefix(['r', 'R']) {
        align = Align::End;
        text = rest;
    }
    let mut scaled = false;
    if let Some(rest) = text.strip_prefix(['s', 'S', 'p', 'P']) {
        scaled = true;
        text = rest;
    }
    CoordExpr {
        align,
        scaled,
        value: eval_terms(text),
    }
}

fn resolve_coord(input: Option<&str>, parent: Rect, axis: Axis, scale: f32) -> f32 {
    let Some(input) = input else {
        return match axis {
            Axis::X => parent.min.x,
            Axis::Y => parent.min.y,
        };
    };
    let expr = parse_coord_expr(input);
    let (start, extent) = match axis {
        Axis::X => (parent.min.x, parent.width()),
        Axis::Y => (parent.min.y, parent.height()),
    };
    let base = match expr.align {
        Align::Start => start,
        Align::Center => start + extent * 0.5,
        Align::End => start + extent,
    };
    let offset = if expr.scaled {
        expr.value * extent
    } else {
        expr.value * scale
    };
    base + offset
}

fn resolve_offset(input: Option<&str>, scale: f32) -> f32 {
    let Some(input) = input else { return 0.0 };
    let text = input.trim();
    let text = text
        .strip_prefix(['c', 'C', 'r', 'R', 's', 'S', 'p', 'P'])
        .unwrap_or(text);
    eval_terms(text) * scale
}

fn resolve_size(input: Option<&str>, parent_extent: f32, scale: f32) -> f32 {
    let Some(input) = input else { return 0.0 };
    let text = input.trim();
    if text.is_empty() {
        return 0.0;
    }
    let first = text.as_bytes()[0].to_ascii_lowercase();
    let rest = &text[1..];
    let value = eval_terms(rest);
    let result = match first {
        b'f' => parent_extent + value * scale,
        b'p' | b's' => value * parent_extent,
        _ => eval_terms(text) * scale,
    };
    result.max(0.0)
}

fn eval_terms(input: &str) -> f32 {
    let bytes = input.as_bytes();
    let mut index = 0;
    let mut total = 0.0f32;
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let mut sign = 1.0f32;
        if bytes[index] == b'+' {
            index += 1;
        } else if bytes[index] == b'-' {
            sign = -1.0;
            index += 1;
        }
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let start = index;
        let mut seen_digit = false;
        while index < bytes.len()
            && (bytes[index].is_ascii_digit()
                || bytes[index] == b'.'
                || ((bytes[index] == b'e' || bytes[index] == b'E')
                    && seen_digit
                    && index + 1 < bytes.len()
                    && (bytes[index + 1].is_ascii_digit()
                        || bytes[index + 1] == b'-')))
        {
            if bytes[index].is_ascii_digit() {
                seen_digit = true;
            }
            index += 1;
        }
        if start == index || !seen_digit {
            index += 1;
            continue;
        }
        if let Ok(value) = input[start..index].parse::<f32>() {
            total += sign * value;
        }
    }
    total
}

fn is_zero(value: &str) -> bool {
    value.trim() == "0" || value.trim().eq_ignore_ascii_case("false")
}

fn parse_alpha(value: &str) -> Option<u8> {
    let value = value.trim();
    if let Ok(number) = value.parse::<f32>() {
        // Some HUDs use 0..1, most use 0..255.
        if number <= 1.0 {
            return Some((number * 255.0) as u8);
        }
        return Some(number.clamp(0.0, 255.0) as u8);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    CenterTop,
    CenterRight,
    CenterBottom,
    CenterLeft,
}

fn parse_corner(input: Option<&String>) -> Corner {
    let Some(input) = input else {
        return Corner::TopLeft;
    };
    let text = input.trim();
    if let Ok(number) = text.parse::<u8>() {
        return match number {
            0 => Corner::TopLeft,
            1 => Corner::TopRight,
            2 => Corner::BottomLeft,
            3 => Corner::BottomRight,
            4 => Corner::CenterTop,
            5 => Corner::CenterRight,
            6 => Corner::CenterBottom,
            7 => Corner::CenterLeft,
            _ => Corner::TopLeft,
        };
    }
    let upper = text.to_ascii_uppercase();
    match upper.as_str() {
        "PIN_TOPLEFT" => Corner::TopLeft,
        "PIN_TOPRIGHT" => Corner::TopRight,
        "PIN_BOTTOMLEFT" => Corner::BottomLeft,
        "PIN_BOTTOMRIGHT" => Corner::BottomRight,
        "PIN_CENTER_TOP" => Corner::CenterTop,
        "PIN_CENTER_RIGHT" => Corner::CenterRight,
        "PIN_CENTER_BOTTOM" => Corner::CenterBottom,
        "PIN_CENTER_LEFT" => Corner::CenterLeft,
        _ => Corner::TopLeft,
    }
}

fn corner_point(rect: Rect, corner: Corner) -> Pos2 {
    match corner {
        Corner::TopLeft => rect.min,
        Corner::TopRight => pos2(rect.max.x, rect.min.y),
        Corner::BottomLeft => pos2(rect.min.x, rect.max.y),
        Corner::BottomRight => rect.max,
        Corner::CenterTop => pos2(rect.center().x, rect.min.y),
        Corner::CenterRight => pos2(rect.max.x, rect.center().y),
        Corner::CenterBottom => pos2(rect.center().x, rect.max.y),
        Corner::CenterLeft => pos2(rect.min.x, rect.center().y),
    }
}

fn corner_offset(corner: Corner, size: Vec2) -> Vec2 {
    match corner {
        Corner::TopLeft => Vec2::ZERO,
        Corner::TopRight => vec2(size.x, 0.0),
        Corner::BottomLeft => vec2(0.0, size.y),
        Corner::BottomRight => size,
        Corner::CenterTop => vec2(size.x * 0.5, 0.0),
        Corner::CenterRight => vec2(size.x, size.y * 0.5),
        Corner::CenterBottom => vec2(size.x * 0.5, size.y),
        Corner::CenterLeft => vec2(0.0, size.y * 0.5),
    }
}

/// Converts a screen-space delta back into the coordinate units used by a
/// property expression while keeping its alignment prefix intact.
pub fn nudge_x(expr: &str, delta_pixels: f32, parent_width: f32, scale: f32) -> String {
    nudge_expr(expr, delta_pixels, parent_width, scale, true)
}

pub fn nudge_y(expr: &str, delta_pixels: f32, parent_height: f32, scale: f32) -> String {
    nudge_expr(expr, delta_pixels, parent_height, scale, false)
}

/// Converts a screen-space delta into a new `Wide` expression.
pub fn resize_width(expr: &str, delta_pixels: f32, parent_width: f32, scale: f32) -> String {
    resize_expr(expr, delta_pixels, parent_width, scale)
}

/// Converts a screen-space delta into a new `Tall` expression.
pub fn resize_height(expr: &str, delta_pixels: f32, parent_height: f32, scale: f32) -> String {
    resize_expr(expr, delta_pixels, parent_height, scale)
}

fn resize_expr(input: &str, delta_pixels: f32, parent_extent: f32, scale: f32) -> String {
    let text = input.trim();
    let bytes = text.as_bytes();
    let first = bytes.first().copied().map(|byte| byte.to_ascii_lowercase());
    let (prefix, unit) = match first {
        Some(b'f') => {
            if scale.abs() < f32::EPSILON {
                return text.to_string();
            }
            ("f", scale)
        }
        Some(b'p') | Some(b's') => {
            if parent_extent.abs() < f32::EPSILON {
                return text.to_string();
            }
            (&text[..1], parent_extent)
        }
        _ => {
            if scale.abs() < f32::EPSILON {
                return text.to_string();
            }
            ("", scale)
        }
    };
    let value = eval_terms(&text[prefix.len()..]);
    let new_value = value + delta_pixels / unit;
    if (new_value - new_value.round()).abs() < 0.001 {
        format!("{prefix}{:.0}", new_value)
    } else {
        format!("{prefix}{:.2}", new_value)
    }
}

fn nudge_expr(
    input: &str,
    delta_pixels: f32,
    parent_extent: f32,
    scale: f32,
    x_axis: bool,
) -> String {
    let text = input.trim();
    let mut prefix_len = 0;
    let bytes = text.as_bytes();
    if !bytes.is_empty() && matches!(bytes[0], b'c' | b'C' | b'r' | b'R') {
        prefix_len += 1;
    }
    let mut scaled = false;
    if prefix_len < bytes.len() && matches!(bytes[prefix_len], b's' | b'S' | b'p' | b'P') {
        scaled = true;
        prefix_len += 1;
    }
    let prefix = &text[..prefix_len];
    let value = eval_terms(&text[prefix_len..]);
    let unit = if scaled { parent_extent } else { scale };
    if unit.abs() < f32::EPSILON {
        return text.to_string();
    }
    let new_value = value + delta_pixels / unit;
    let _ = x_axis;
    if (new_value - new_value.round()).abs() < 0.001 {
        format!("{prefix}{:.0}", new_value)
    } else {
        format!("{prefix}{:.2}", new_value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_expressions() {
        assert!((eval_terms("-175") - -175.0).abs() < 0.001);
        assert!((eval_terms("200+30+30") - 260.0).abs() < 0.001);
        assert!((eval_terms("c-0.5") - -0.5).abs() < 0.001);
    }

    #[test]
    fn resizes_expressions() {
        assert_eq!(resize_width("100", 225.0, 1920.0, 2.25), "200");
        assert_eq!(resize_width("p0.5", 960.0, 1920.0, 2.25), "p1");
        assert_eq!(resize_height("f0", 112.5, 1080.0, 2.25), "f50");
        assert_eq!(resize_width("c100", 22.5, 1920.0, 2.25), "110");
    }

    #[test]
    fn resolves_center_coordinates() {
        let parent = Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0));
        // 2.25 scale, centre minus 100 HUD units
        let x = resolve_coord(Some("c-100"), parent, Axis::X, 2.25);
        assert!((x - (960.0 - 225.0)).abs() < 0.01);
        let x = resolve_coord(Some("cs-0.5"), parent, Axis::X, 2.25);
        assert!((x - 0.0).abs() < 0.01);
        let w = resolve_size(Some("p0.5"), 1920.0, 2.25);
        assert!((w - 960.0).abs() < 0.01);
        let w = resolve_size(Some("f0"), 1920.0, 2.25);
        assert!((w - 1920.0).abs() < 0.01);
    }
}
