//! Small painted controls shared across the window.

use crate::{graph, theme};
use eframe::egui::{
    self, Align, Button, Color32, ComboBox, CornerRadius, FontSelection, Frame, Layout, Margin, Painter, Pos2, Rect, Response,
    RichText, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};
use std::ops::RangeInclusive;

pub fn cross(painter: &Painter, center: Pos2, arm: f32, stroke: Stroke) {
    painter.line_segment([center - vec2(arm, arm), center + vec2(arm, arm)], stroke);
    painter.line_segment([center + vec2(-arm, arm), center + vec2(arm, -arm)], stroke);
}

pub fn chevron(painter: &Painter, center: Pos2, half: f32, down: bool, color: Color32) {
    let dy = if down { half / 2.0 } else { -half / 2.0 };
    let points = vec![center + vec2(-half, -dy), center + vec2(0.0, dy), center + vec2(half, -dy)];
    painter.line(points, Stroke::new(theme::GLYPH_W, color));
}

pub fn led(painter: &Painter, center: Pos2, on: bool, off: Color32) {
    let radius = theme::LED_RADIUS;
    if on {
        let glow = theme::LED_ON.gamma_multiply(theme::LED_GLOW_ALPHA);
        painter.add(graph::halo(center, radius, radius + 2.5, glow));
    }
    painter.circle_filled(center, radius, if on { theme::LED_ON } else { off });
}

pub fn divider(ui: &mut Ui, clear: f32) {
    let pad = clear - ui.spacing().item_spacing.x;
    ui.add_space(pad);
    let (line, _) = ui.allocate_exact_size(vec2(1.0, 16.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, theme::HAIRLINE);
    ui.add_space(pad);
}

pub fn top_highlight(ui: &Ui, rect: Rect) {
    let x = rect.shrink(theme::RADIUS as f32).x_range();
    ui.painter().hline(x, rect.top() + 1.5, Stroke::new(1.0, theme::TOP_HIGHLIGHT));
}

pub fn label(text: &str, enabled: bool) -> RichText {
    RichText::new(text).color(if enabled { theme::TEXT } else { theme::TEXT_DISABLED })
}

pub fn raised(ui: &mut Ui, enabled: bool, button: Button) -> Response {
    let response = ui.add_enabled(enabled, button);
    top_highlight(ui, response.rect);
    response
}

/// A raised button with a status LED. Only the LED shows the on state; the label never changes.
pub fn led_button(ui: &mut Ui, enabled: bool, on: bool, text: &str, size: egui::Vec2) -> Response {
    const GAP: f32 = 7.0;
    let response = raised(ui, enabled, Button::new("").min_size(size));
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, enabled, on, text));
    let color = if enabled { theme::TEXT } else { theme::TEXT_DISABLED };
    let font = FontSelection::Style(egui::TextStyle::Button).resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(text.into(), font, color);
    let led_w = 2.0 * theme::LED_RADIUS;
    let center = response.rect.center();
    let left = center.x - (led_w + GAP + galley.size().x) / 2.0;
    led(ui.painter(), pos2(left + theme::LED_RADIUS, center.y), on, theme::RIM);
    ui.painter().galley(pos2(left + led_w + GAP, center.y - galley.size().y / 2.0), galley, color);
    response
}

pub fn more_button(ui: &mut Ui) -> Response {
    const SIZE: f32 = 24.0;
    const DOT_RADIUS: f32 = 1.2;
    const DOT_SPACING: f32 = 4.5;
    let response = raised(ui, true, Button::new("").min_size(egui::Vec2::splat(SIZE)));
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, "More"));
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let color = if open || response.hovered() { theme::TEXT } else { theme::TEXT_MUTED };
    for dx in [-DOT_SPACING, 0.0, DOT_SPACING] {
        ui.painter().circle_filled(response.rect.center() + vec2(dx, 0.0), DOT_RADIUS, color);
    }
    response
}

pub fn combo(salt: impl egui::AsIdSalt, width: f32) -> ComboBox<'static> {
    ComboBox::from_id_salt(salt).width(width).popup_style(theme::menu.into()).icon(|ui, rect, visuals, _open| {
        let lit = visuals.bg_stroke.color != theme::HAIRLINE;
        let center = pos2(rect.right() - 4.0, rect.center().y);
        chevron(ui.painter(), center, 3.5, true, if lit { theme::TEXT } else { theme::TEXT_DIM });
    })
}

/// A keycap, painted at an exact size so a justified menu layout cannot stretch it.
pub fn key(ui: &mut Ui, key: &str) {
    let galley = ui.painter().layout_no_wrap(key.into(), egui::FontId::monospace(11.0), theme::TEXT);
    let (rect, _) = ui.allocate_exact_size(vec2((galley.size().x + 10.0).max(20.0), 18.0), Sense::hover());
    ui.painter().rect(rect, theme::RADIUS, theme::SURFACE_ACTIVE, Stroke::new(1.0, theme::RIM), egui::StrokeKind::Inside);
    top_highlight(ui, rect);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, theme::TEXT);
}

/// A dropdown entry; the current one carries the band table's selection bar.
pub fn choice(ui: &mut Ui, selected: bool, text: RichText) -> Response {
    let response = ui.selectable_label(selected, text);
    if selected {
        accent_bar(ui.painter(), response.rect, 2.0);
    }
    response
}

pub fn accent_bar(painter: &Painter, row: Rect, width: f32) {
    let r = theme::RADIUS;
    painter.rect_filled(row.with_max_x(row.left() + width), CornerRadius { nw: r, sw: r, ne: 0, se: 0 }, theme::TEXT);
}

const DIALOG_W: f32 = 420.0;
const DIALOG_MARGIN: Margin = Margin { left: 24, right: 24, top: 22, bottom: 20 };
const DIALOG_INNER_W: f32 = DIALOG_W - 48.0;

pub fn dialog_frame() -> Frame {
    Frame::new()
        .fill(theme::DIALOG_BG)
        .stroke(Stroke::new(1.0, theme::DIALOG_EDGE))
        .corner_radius(theme::DIALOG_RADIUS)
        .shadow(theme::DIALOG_SHADOW)
        .inner_margin(DIALOG_MARGIN)
}

/// The bundled fonts have no semibold, so strike the text twice, a hair apart.
fn paint_semibold(painter: &Painter, min: Pos2, galley: std::sync::Arc<egui::Galley>, color: Color32) {
    for dx in [-0.25, 0.25] {
        painter.galley(min + vec2(dx, 0.0), galley.clone(), color);
    }
}

pub fn dialog_title(ui: &mut Ui, title: &str) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.set_width(DIALOG_INNER_W);
    let galley = ui.painter().layout(title.into(), egui::FontId::proportional(15.5), theme::DIALOG_TITLE, DIALOG_INNER_W);
    let (rect, _) = ui.allocate_exact_size(vec2(DIALOG_INNER_W, galley.size().y), Sense::hover());
    paint_semibold(ui.painter(), rect.min, galley, theme::DIALOG_TITLE);
    ui.add_space(8.0);
}

pub fn body(text: impl Into<String>) -> RichText {
    RichText::new(text).size(13.0).line_height(Some(19.5)).color(theme::DIALOG_TEXT)
}

pub fn note(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.0).line_height(Some(18.0)).color(theme::DIALOG_NOTE)
}

pub fn dialog_body<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.set_width(DIALOG_INNER_W);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.visuals_mut().override_text_color = Some(theme::DIALOG_TEXT);
        contents(ui)
    })
    .inner
}

/// The button row, laid out right to left: add the main action first. A destructive action goes in
/// `left`, away from it.
pub fn dialog_actions<R>(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(22.0);
    let size = vec2(DIALOG_INNER_W, 32.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_size(size);
        ui.spacing_mut().item_spacing.x = 8.0;
        let inner = right(ui);
        ui.with_layout(Layout::left_to_right(Align::Center), left);
        inner
    })
    .inner
}

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Primary,
    Secondary,
}

pub fn dialog_button(ui: &mut Ui, kind: Action, enabled: bool, text: &str) -> Response {
    let font = egui::FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(text.into(), font, Color32::PLACEHOLDER);
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + 28.0, 32.0), if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, text));
    let (down, hover) = (enabled && response.is_pointer_button_down_on(), enabled && response.hovered());
    let (fill, edge, color) = match kind {
        Action::Primary if !enabled => (theme::SECONDARY, Color32::TRANSPARENT, theme::TEXT_DISABLED),
        Action::Primary => (
            if down {
                theme::PRIMARY_ACTIVE
            } else if hover {
                theme::PRIMARY_HOVER
            } else {
                theme::PRIMARY
            },
            Color32::TRANSPARENT,
            theme::ON_PRIMARY,
        ),
        Action::Secondary => (
            if hover || down { theme::SECONDARY_HOVER } else { theme::SECONDARY },
            theme::SECONDARY_EDGE,
            if enabled { theme::SECONDARY_TEXT } else { theme::TEXT_DISABLED },
        ),
    };
    ui.painter().rect(rect, 6, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let min = rect.center() - galley.size() / 2.0;
    if kind == Action::Primary {
        paint_semibold(ui.painter(), min, galley, color);
    } else {
        ui.painter().galley(min, galley, color);
    }
    response
}

pub fn well<R>(ui: &mut Ui, margin: Margin, contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(theme::WELL)
        .stroke(Stroke::new(1.0, theme::WELL_EDGE))
        .corner_radius(theme::RADIUS)
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui)
        })
        .inner
}

/// A horizontal fader; values snap to `1 / per_unit`.
pub fn fader(ui: &mut Ui, value: &mut f64, range: RangeInclusive<f64>, per_unit: f64, width: f32) -> Response {
    const THUMB: egui::Vec2 = vec2(3.0, 14.0);
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::drag());
    let (min, max) = (*range.start(), *range.end());
    let travel = rect.shrink2(vec2(THUMB.x / 2.0, 0.0)).x_range();
    if let Some(pos) = response.interact_pointer_pos() {
        let t = ((pos.x - travel.min) / travel.span()).clamp(0.0, 1.0) as f64;
        let next = ((min + t * (max - min)) * per_unit).round() / per_unit;
        if next != *value {
            *value = next;
            response.mark_changed();
        }
    }
    response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *value, ""));

    let t = ((*value - min) / (max - min)).clamp(0.0, 1.0) as f32;
    let x = travel.min + t * travel.span();
    let rail = Rect::from_center_size(rect.center(), vec2(rect.width(), 2.0));
    let painter = ui.painter();
    painter.rect_filled(rail, 0.0, theme::FADER_RAIL);
    let (fill, thumb_color) = match (theme::full_color(ui), response.hovered() || response.dragged()) {
        (false, _) => (theme::RIM, theme::TEXT_DISABLED),
        (_, true) => (theme::FADER_FILL, Color32::WHITE),
        _ => (theme::FADER_FILL, theme::TEXT),
    };
    painter.rect_filled(rail.with_max_x(x), 0.0, fill);
    let thumb = Rect::from_center_size(pos2(x, rect.center().y), THUMB);
    painter.rect_filled(thumb, 1.0, thumb_color);
    response
}

pub fn tip<'a>(title: &'a str, key: &'a str, body: &'a str) -> impl FnOnce(&mut Ui) + 'a {
    move |ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong());
            if !key.is_empty() {
                ui.label(RichText::new(key).monospace().size(11.0).color(theme::TEXT_DIM));
            }
        });
        if !body.is_empty() {
            ui.label(RichText::new(body).color(theme::TEXT_DIM));
        }
    }
}

/// A tooltip beside a menu item, enabled or not, so it never covers the neighbouring items.
pub fn menu_tip(item: &egui::Response, contents: impl FnOnce(&mut Ui)) {
    let mut tooltip = if item.enabled() { egui::Tooltip::for_enabled(item) } else { egui::Tooltip::for_disabled(item) };
    tooltip.popup = tooltip.popup.align(egui::RectAlign::LEFT_START);
    tooltip.gap(12.0).show(contents);
}
