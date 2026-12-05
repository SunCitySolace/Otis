//! The window's own frame: title bar, outer border and edge resizing.
//!
//! Otis draws these itself so it looks the same under every compositor.
//! Moving and resizing are still the compositor's: Otis only asks it to start.

use crate::{logo, theme};
use eframe::egui::{
    self, Align, Color32, CursorIcon, Event, Id, LayerId, Layout, Order, PointerButton, Pos2, Rect, ResizeDirection, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};

pub const TITLE_H: f32 = 32.0;
const BUTTON_W: f32 = 38.0;
/// Resize zones: this deep along the edges, and this far from each corner.
const EDGE: f32 = 5.0;
const CORNER: f32 = 10.0;

#[derive(Clone, Copy)]
enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

#[derive(Default)]
pub struct Chrome {
    /// The compositor took over the pointer for a move, so the release will
    /// never arrive; egui has to be told the button is up.
    release_pointer: bool,
}

/// Maximized or fullscreen: no border and no resizing, so the close button
/// reaches the very corner of the screen.
fn fills_screen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized == Some(true) || i.viewport().fullscreen == Some(true))
}

fn buttons_rect(window: Rect) -> Rect {
    Rect::from_min_max(pos2(window.right() - 3.0 * BUTTON_W, window.top()), pos2(window.right(), window.top() + TITLE_H))
}

/// The resize zone under `pos`, if any. Window buttons win over the zones.
fn resize_zone(window: Rect, pos: Pos2) -> Option<ResizeDirection> {
    if !window.contains(pos) || buttons_rect(window).contains(pos) {
        return None;
    }
    let (left, right) = (pos.x - window.left(), window.right() - pos.x);
    let (top, bottom) = (pos.y - window.top(), window.bottom() - pos.y);
    let corner = |x: f32, y: f32| x < CORNER && y < CORNER;
    Some(match () {
        _ if corner(left, top) => ResizeDirection::NorthWest,
        _ if corner(right, top) => ResizeDirection::NorthEast,
        _ if corner(left, bottom) => ResizeDirection::SouthWest,
        _ if corner(right, bottom) => ResizeDirection::SouthEast,
        _ if left < EDGE => ResizeDirection::West,
        _ if right < EDGE => ResizeDirection::East,
        _ if top < EDGE => ResizeDirection::North,
        _ if bottom < EDGE => ResizeDirection::South,
        _ => return None,
    })
}

fn resize_cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    }
}

impl Chrome {
    /// Runs before egui sees the input. A press in a resize zone goes to the
    /// compositor and is removed, so nothing underneath reacts to it.
    pub fn filter_input(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if std::mem::take(&mut self.release_pointer)
            && let Some(pos) = ctx.pointer_latest_pos()
        {
            let release =
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Default::default() };
            input.events.insert(0, release);
        }
        if fills_screen(ctx) {
            return;
        }
        let window = input.screen_rect.unwrap_or_else(|| ctx.viewport_rect());
        input.events.retain(|event| {
            if let Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } = event
                && let Some(direction) = resize_zone(window, *pos)
            {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
                return false;
            }
            true
        });
    }

    /// The title bar. `over_modal` lifts it above an open dialog, which would
    /// otherwise keep the window from being moved or closed.
    pub fn title_bar(&mut self, ctx: &egui::Context, over_modal: bool) {
        let window = ctx.viewport_rect();
        let bar = Rect::from_min_size(window.min, vec2(window.width(), TITLE_H));
        egui::Area::new(Id::unique("otis-title-bar"))
            .order(if over_modal { Order::Tooltip } else { Order::Middle })
            .fixed_pos(bar.min)
            .default_size(bar.size())
            .constrain(false)
            .movable(false)
            .fade_in(false)
            .show(ctx, |ui| self.title_bar_ui(ui, bar));
    }

    fn title_bar_ui(&mut self, ui: &mut Ui, bar: Rect) {
        // Registered first, so the window buttons sit on top of it.
        let drag = ui.allocate_rect(bar, Sense::click_and_drag());
        ui.painter().rect_filled(bar, 0.0, theme::TITLE_BG);

        let brand = UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 0.0))).layout(Layout::left_to_right(Align::Center));
        logo::lockup(&mut ui.new_child(brand));

        let maximized = ui.input(|i| i.viewport().maximized == Some(true));
        if drag.double_clicked_by(PointerButton::Primary) {
            ui.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(PointerButton::Primary) {
            ui.send_viewport_cmd(ViewportCommand::StartDrag);
            self.release_pointer = true;
            ui.request_repaint();
        }

        let buttons = buttons_rect(bar);
        for (i, button) in [WindowButton::Minimize, WindowButton::Maximize, WindowButton::Close].into_iter().enumerate() {
            let rect = Rect::from_min_size(buttons.min + vec2(i as f32 * BUTTON_W, 0.0), vec2(BUTTON_W, TITLE_H));
            if window_button(ui, rect, button, maximized) {
                ui.send_viewport_cmd(match button {
                    WindowButton::Minimize => ViewportCommand::Minimized(true),
                    WindowButton::Maximize => ViewportCommand::Maximized(!maximized),
                    WindowButton::Close => ViewportCommand::Close,
                });
            }
        }
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, theme::TITLE_EDGE));
    }

    /// The outer border and the resize cursor. Call last: both go over
    /// everything else.
    pub fn finish(&self, ctx: &egui::Context) {
        if fills_screen(ctx) {
            return;
        }
        let window = ctx.viewport_rect();
        let edge = if ctx.input(|i| i.focused) { theme::WINDOW_EDGE } else { theme::WINDOW_EDGE_UNFOCUSED };
        ctx.layer_painter(LayerId::new(Order::Debug, Id::unique("otis-window-edge"))).rect_stroke(
            window,
            0.0,
            Stroke::new(1.0, edge),
            StrokeKind::Inside,
        );
        // Not while something is being dragged across the edge.
        let hover = ctx.input(|i| i.pointer.latest_pos().filter(|_| !i.pointer.any_down()));
        if let Some(direction) = hover.and_then(|pos| resize_zone(window, pos)) {
            ctx.set_cursor_icon(resize_cursor(direction));
        }
    }
}

/// One full-height title bar button; true when clicked.
fn window_button(ui: &Ui, rect: Rect, button: WindowButton, maximized: bool) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(("window-button", button as u8)), Sense::click());
    let close = matches!(button, WindowButton::Close);
    let fill = match (response.is_pointer_button_down_on(), response.hovered()) {
        (true, _) if close => theme::CLOSE_ACTIVE,
        (true, _) => theme::SURFACE_ACTIVE,
        (_, true) if close => theme::CLOSE_HOVER,
        (_, true) => theme::SURFACE_HOVER,
        _ => Color32::TRANSPARENT,
    };
    let color = match (response.hovered(), close) {
        (true, true) => Color32::WHITE,
        (true, false) => theme::TEXT,
        _ => theme::TEXT_DIM,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, fill);
    let stroke = Stroke::new(theme::GLYPH_W, color);
    let c = rect.center();
    match button {
        WindowButton::Minimize => {
            painter.hline(c.x - 5.0..=c.x + 5.0, c.y, stroke);
        }
        WindowButton::Maximize if maximized => {
            // Two 7 px squares; the front one covers the back one's corner.
            let back = Rect::from_min_size(c + vec2(-2.5, -4.5), vec2(7.0, 7.0));
            let front = back.translate(vec2(-2.0, 2.0));
            painter.rect_stroke(back, 0.0, stroke, StrokeKind::Inside);
            painter.rect(
                front,
                0.0,
                if fill == Color32::TRANSPARENT { theme::TITLE_BG } else { fill },
                stroke,
                StrokeKind::Inside,
            );
        }
        WindowButton::Maximize => {
            painter.rect_stroke(Rect::from_center_size(c, vec2(9.0, 9.0)), 0.0, stroke, StrokeKind::Inside);
        }
        WindowButton::Close => crate::widgets::cross(painter, c, 4.5, stroke),
    }
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_zones() {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(1180.0, 720.0));
        let zone = |x: f32, y: f32| resize_zone(window, pos2(x, y));
        assert_eq!(zone(2.0, 300.0), Some(ResizeDirection::West));
        assert_eq!(zone(1177.0, 300.0), Some(ResizeDirection::East));
        assert_eq!(zone(600.0, 2.0), Some(ResizeDirection::North));
        assert_eq!(zone(600.0, 717.0), Some(ResizeDirection::South));
        // Corners reach further in than edges do.
        assert_eq!(zone(8.0, 8.0), Some(ResizeDirection::NorthWest));
        assert_eq!(zone(8.0, 712.0), Some(ResizeDirection::SouthWest));
        assert_eq!(zone(1172.0, 712.0), Some(ResizeDirection::SouthEast));
        assert_eq!(zone(8.0, 300.0), None);
        // The window buttons keep their whole area, corner included.
        assert_eq!(zone(1179.0, 1.0), None);
        assert_eq!(zone(1090.0, 1.0), None);
        assert_eq!(zone(1179.0, TITLE_H + 1.0), Some(ResizeDirection::East));
    }
}
