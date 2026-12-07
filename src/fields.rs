//! Numeric fields: right-aligned monospace values with a muted unit, adjustable by dragging,
//! typing or the mouse wheel.

use crate::theme;
use eframe::egui::{self, Color32, DragValue, Rect, Ui};
use std::ops::RangeInclusive;

pub const NUM_INSET_PX: f32 = 8.0;

/// Signed, one decimal, and never "-0.0".
pub fn format_db(n: f64) -> String {
    if n.abs() < 0.05 { "0.0".into() } else { format!("{n:+.1}") }
}

pub fn paint_value(ui: &Ui, right_center: egui::Pos2, text: &str, unit: &str, color: Color32, unit_color: Color32) {
    let painter = ui.painter();
    let egui::Pos2 { x: mut right, y } = right_center;
    if !unit.is_empty() {
        let unit_rect =
            painter.text(egui::pos2(right, y), egui::Align2::RIGHT_CENTER, unit, egui::FontId::proportional(11.0), unit_color);
        right = unit_rect.left() - 4.0;
    }
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    painter.text(egui::pos2(right, y), egui::Align2::RIGHT_CENTER, text, mono, color);
}

pub fn paint_number(ui: &Ui, rect: Rect, inset: f32, text: &str, unit: &str) {
    let (color, unit_color) =
        if theme::full_color(ui) { (theme::TEXT, theme::TEXT_DIM) } else { (theme::TEXT_DISABLED, theme::TEXT_DISABLED) };
    paint_value(ui, rect.right_center() - egui::vec2(inset, 0.0), text, unit, color, unit_color);
}

/// A `DragValue` showing its number right-aligned with a unit.
///
/// `DragValue` always centres its text, so except while being typed into it renders empty and
/// the number is painted over it.
pub fn num_field(
    ui: &mut Ui,
    value: &mut f64,
    size: egui::Vec2,
    unit: &str,
    format: fn(f64) -> String,
    configure: impl FnOnce(DragValue) -> DragValue,
) -> egui::Response {
    num_field_inset(ui, value, size, NUM_INSET_PX, unit, format, configure)
}

pub fn num_field_inset(
    ui: &mut Ui,
    value: &mut f64,
    size: egui::Vec2,
    inset: f32,
    unit: &str,
    format: fn(f64) -> String,
    configure: impl FnOnce(DragValue) -> DragValue,
) -> egui::Response {
    let (response, typing) = ui
        .scope(|ui| {
            theme::wells(ui);
            ui.style_mut().override_text_style = Some(egui::TextStyle::Monospace);
            // The DragValue below takes the next auto id: that is the id it focuses under.
            let id = ui.next_auto_id();
            let typing = ui.is_enabled() && ui.memory(|m| m.has_focus(id));
            let drag = DragValue::new(value)
                .min_size(size)
                .custom_formatter(move |n, _| if typing { format(n) } else { String::new() })
                // Accept a typed unit ("120 Hz") by keeping only the number's characters.
                .custom_parser(|s| {
                    s.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+')).collect::<String>().parse().ok()
                });
            (ui.add(configure(drag)), typing)
        })
        .inner;
    if !typing {
        paint_number(ui, response.rect, inset, &format(*value), unit);
    }
    response
}

#[derive(Clone, Copy)]
pub enum Wheel {
    /// Add `step` per notch, then round to `precision` so values never drift.
    Linear { step: f64, precision: f64 },
    /// Multiply per notch, so every part of a log scale moves at the same perceived speed.
    Ratio(f64),
}

impl Wheel {
    /// Each set is `[normal, Shift (coarse), Alt (fine)]`, matching the keyboard steps.
    pub const FREQ: [Wheel; 3] = [Wheel::Ratio(1.01), Wheel::Ratio(1.10), Wheel::Ratio(1.002)];
    pub const GAIN: [Wheel; 3] = [Wheel::gain(0.1), Wheel::gain(1.0), Wheel::gain(0.1)];
    pub const Q: [Wheel; 3] = [Wheel::q(0.5), Wheel::q(2.0), Wheel::q(0.01)];

    const fn gain(step: f64) -> Wheel {
        Wheel::Linear { step, precision: 0.1 }
    }

    const fn q(step: f64) -> Wheel {
        Wheel::Linear { step, precision: 0.01 }
    }

    fn apply(self, value: f64, notches: f64) -> f64 {
        match self {
            Wheel::Linear { step, precision } => ((value + notches * step) / precision).round() * precision,
            Wheel::Ratio(ratio) => (value * ratio.powf(notches) * 10.0).round() / 10.0,
        }
    }
}

/// Adjust `value` with the wheel while `response` is hovered. The scroll is consumed, so the
/// table does not scroll under a field being adjusted.
pub fn wheel_adjust(ui: &Ui, response: &mut egui::Response, value: &mut f64, steps: [Wheel; 3], range: RangeInclusive<f64>) {
    if !response.hovered() || !ui.is_enabled() {
        return;
    }
    // Trackpads report points, not notches: accumulate until a notch's worth.
    const POINTS_PER_NOTCH: f32 = 50.0;
    let (notches, mods) = ui.input_mut(|i| {
        let mut lines = 0.0;
        for event in &i.events {
            if let egui::Event::MouseWheel { unit, delta, .. } = event {
                // Some systems deliver Shift+wheel as horizontal scrolling.
                let d = if delta.y != 0.0 { delta.y } else { delta.x };
                lines += match unit {
                    egui::MouseWheelUnit::Point => d / POINTS_PER_NOTCH,
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => d,
                };
            }
        }
        i.smooth_scroll_delta = egui::Vec2::ZERO;
        (lines, i.modifiers)
    });
    let id = response.id.with("wheel");
    let whole = ui.data_mut(|d| {
        let acc = d.get_temp_mut_or_default::<f32>(id);
        *acc += notches;
        let whole = acc.trunc();
        *acc -= whole;
        whole
    });
    if whole == 0.0 {
        return;
    }
    let step = steps[if mods.shift {
        1
    } else if mods.alt {
        2
    } else {
        0
    }];
    let next = step.apply(*value, whole as f64).clamp(*range.start(), *range.end());
    if next != *value {
        *value = next;
        response.mark_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_steps() {
        assert_eq!(Wheel::gain(0.1).apply(2.96, 1.0), 3.1);
        assert!((Wheel::q(0.01).apply(0.70, -3.0) - 0.67).abs() < 1e-12);
        assert!((Wheel::q(0.5).apply(0.71, 1.0) - 1.21).abs() < 1e-12);
        assert_eq!(Wheel::Ratio(1.01).apply(1000.0, 1.0), 1010.0);
        assert_eq!(Wheel::Ratio(1.01).apply(1000.0, -1.0), 990.1);
    }
}
