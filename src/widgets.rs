//! Small painted controls shared across the window.

use crate::{graph, theme};
use eframe::egui::{
    self, Align, Button, Color32, ComboBox, CornerRadius, FontSelection, Frame, Layout, Margin, Painter, Pos2, Rect, Response,
    RichText, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use std::ops::RangeInclusive;

// --- Glyphs -------------------------------------------------------------------

/// An X whose arms reach `arm` points out from `center` on each axis.
pub fn cross(painter: &Painter, center: Pos2, arm: f32, stroke: Stroke) {
    painter.line_segment([center - vec2(arm, arm), center + vec2(arm, arm)], stroke);
    painter.line_segment([center + vec2(-arm, arm), center + vec2(arm, -arm)], stroke);
}

/// A caret `2 * half` wide, pointing down (or up).
pub fn chevron(painter: &Painter, center: Pos2, half: f32, down: bool, color: Color32) {
    let dy = if down { half / 2.0 } else { -half / 2.0 };
    let points = vec![center + vec2(-half, -dy), center + vec2(0.0, dy), center + vec2(half, -dy)];
    painter.line(points, Stroke::new(theme::GLYPH_W, color));
}

/// A round status LED: green with a soft halo when lit, flat `off` when not.
pub fn led(painter: &Painter, center: Pos2, on: bool, off: Color32) {
    let radius = theme::LED_RADIUS;
    if on {
        let glow = theme::LED_ON.gamma_multiply(theme::LED_GLOW_ALPHA);
        painter.add(graph::halo(center, radius, radius + 2.5, glow));
    }
    painter.circle_filled(center, radius, if on { theme::LED_ON } else { off });
}

// --- Buttons ------------------------------------------------------------------

/// The faint light along the top inner edge of a raised control.
pub fn top_highlight(ui: &Ui, rect: Rect) {
    let x = rect.shrink(theme::RADIUS as f32).x_range();
    ui.painter().hline(x, rect.top() + 1.5, Stroke::new(1.0, theme::TOP_HIGHLIGHT));
}

/// Text for a button that may be unavailable.
pub fn label(text: &str, enabled: bool) -> RichText {
    RichText::new(text).color(if enabled { theme::TEXT } else { theme::TEXT_DISABLED })
}

/// A raised button, with its machined top edge.
pub fn raised(ui: &mut Ui, enabled: bool, button: Button) -> Response {
    let response = ui.add_enabled(enabled, button);
    top_highlight(ui, response.rect);
    response
}

/// A raised button with a status LED left of its fixed label. Only the LED
/// shows whether it is `on`.
pub fn led_button(ui: &mut Ui, enabled: bool, on: bool, text: &str, size: egui::Vec2) -> Response {
    const GAP: f32 = 7.0;
    // Empty: the LED and label are painted over it.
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

/// The one brushed-silver button in a dialog.
pub fn primary(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let font = FontSelection::Style(egui::TextStyle::Button).resolve(ui.style());
    let color = if enabled { theme::ON_PRIMARY } else { theme::TEXT_DIM };
    let galley = ui.painter().layout_no_wrap(text.into(), font, color);
    let size = vec2(galley.size().x + 24.0, ui.spacing().interact_size.y);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, text));
    let fill = match (enabled, response.is_pointer_button_down_on(), response.hovered()) {
        (false, ..) => theme::SURFACE_HOVER,
        (_, true, _) => theme::PRIMARY_ACTIVE,
        (_, _, true) => theme::PRIMARY_HOVER,
        _ => theme::PRIMARY,
    };
    ui.painter().rect_filled(rect, theme::RADIUS, fill);
    // The bundled fonts have no bold: strike the text twice, a hair apart.
    let min = rect.center() - galley.size() / 2.0;
    for dx in [-0.25, 0.25] {
        ui.painter().galley(min + vec2(dx, 0.0), galley.clone(), color);
    }
    response
}

/// A square "⋯" button for an overflow menu. The dots are painted, so no font
/// metrics push them off centre.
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

/// A dropdown with a hairline caret.
pub fn combo(salt: impl egui::AsIdSalt, width: f32) -> ComboBox<'static> {
    ComboBox::from_id_salt(salt).width(width).popup_style(theme::menu.into()).icon(|ui, rect, visuals, _open| {
        let lit = visuals.bg_stroke.color != theme::HAIRLINE;
        let center = pos2(rect.right() - 4.0, rect.center().y);
        chevron(ui.painter(), center, 3.5, true, if lit { theme::TEXT } else { theme::TEXT_DIM });
    })
}

/// A keyboard key, as drawn in the shortcut reference. Painted at
/// an exact size: a menu's justified layout would stretch a framed label
/// across the whole row.
pub fn key(ui: &mut Ui, key: &str) {
    let galley = ui.painter().layout_no_wrap(key.into(), egui::FontId::monospace(11.0), theme::TEXT);
    let (rect, _) = ui.allocate_exact_size(vec2((galley.size().x + 10.0).max(20.0), 18.0), Sense::hover());
    ui.painter().rect(rect, theme::RADIUS, theme::SURFACE_ACTIVE, Stroke::new(1.0, theme::RIM), egui::StrokeKind::Inside);
    top_highlight(ui, rect);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, theme::TEXT);
}

/// One choice in a dropdown. The current one carries the same accent bar as
/// the selected row of the band table.
pub fn choice(ui: &mut Ui, selected: bool, text: RichText) -> Response {
    let response = ui.selectable_label(selected, text);
    if selected {
        accent_bar(ui.painter(), response.rect, 2.0);
    }
    response
}

/// The bright left edge of a selected row.
pub fn accent_bar(painter: &Painter, row: Rect, width: f32) {
    let r = theme::RADIUS;
    painter.rect_filled(row.with_max_x(row.left() + width), CornerRadius { nw: r, sw: r, ne: 0, se: 0 }, theme::TEXT);
}

// --- Dialogs and popovers -------------------------------------------------------

/// Every dialog is this wide, and made of a header, a body and an action strip.
const DIALOG_W: f32 = 480.0;

/// The surface a dialog's three parts sit on.
pub fn dialog_frame() -> Frame {
    Frame::new()
        .fill(theme::WINDOW_BG)
        .stroke(Stroke::new(1.0, theme::RIM))
        .corner_radius(theme::PANEL_RADIUS)
        .shadow(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(160) })
}

/// Title and close button, like a small title bar; true when closed.
pub fn dialog_header(ui: &mut Ui, title: &str) -> bool {
    const H: f32 = 34.0;
    ui.spacing_mut().item_spacing.y = 0.0;
    let (rect, _) = ui.allocate_exact_size(vec2(DIALOG_W, H), Sense::hover());
    let (title_rect, close_rect) = rect.split_left_right_at_x(rect.right() - H);
    let title_rect = title_rect.with_min_x(rect.left() + 16.0);
    let mut title_ui = ui.new_child(UiBuilder::new().max_rect(title_rect).layout(Layout::left_to_right(Align::Center)));
    title_ui.add(egui::Label::new(RichText::new(title).size(13.5)).truncate().selectable(false));

    let close = ui.interact(close_rect, ui.scope_id().with("dialog-close"), Sense::click());
    close.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, "Close"));
    let (fill, color) = match (close.is_pointer_button_down_on(), close.hovered()) {
        (true, _) => (theme::CLOSE_ACTIVE, Color32::WHITE),
        (_, true) => (theme::CLOSE_HOVER, Color32::WHITE),
        _ => (Color32::TRANSPARENT, theme::TEXT_DIM),
    };
    let painter = ui.painter();
    painter.rect_filled(close_rect, CornerRadius { ne: theme::RADIUS, ..CornerRadius::ZERO }, fill);
    cross(painter, close_rect.center(), 4.0, Stroke::new(theme::GLYPH_W, color));
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::HAIRLINE));
    close.clicked()
}

pub fn dialog_body<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let margin = Margin::symmetric(16, 14);
    Frame::new()
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(DIALOG_W - margin.sum().x);
            ui.spacing_mut().item_spacing.y = 10.0;
            contents(ui)
        })
        .inner
}

/// The recessed strip of buttons along the bottom, laid out right to left:
/// add the main action first.
pub fn dialog_actions<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let margin = Margin::symmetric(12, 10);
    let r = theme::RADIUS;
    let strip = Frame::new()
        .fill(theme::GRAPH_BG)
        .corner_radius(CornerRadius { sw: r, se: r, ne: 0, nw: 0 })
        .inner_margin(margin)
        .show(ui, |ui| {
            let size = vec2(DIALOG_W - margin.sum().x, ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                ui.set_min_size(size);
                contents(ui)
            })
            .inner
        });
    let rect = strip.response.rect;
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, theme::HAIRLINE));
    strip.inner
}

/// A full-width recessed panel for read-only facts.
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

// --- Fader --------------------------------------------------------------------

/// A horizontal fader: a thin recessed rail and a slim machined thumb.
/// Values snap to `1 / per_unit`.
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
