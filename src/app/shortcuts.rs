//! The keyboard shortcut reference popover.

use super::App;
use crate::{theme, widgets};
use eframe::egui::{self, Align, Layout, RichText, Sense, Ui};

/// The keyboard reference popover; shortcuts stay live while it is open.
pub(super) fn shortcuts_popup_id() -> egui::Id {
    egui::Id::unique("otis-shortcuts")
}

impl App {
    /// The keyboard reference, in a popover so it never crowds the footer.
    /// Shortcuts stay live while it is open, so keys can be tried out.
    pub(super) fn shortcuts(ui: &mut Ui) {
        // Each row: what it does, then its keys. Alternatives are separated by
        // "/", keys pressed together by "+".
        type Row = (&'static str, &'static [&'static [&'static str]]);
        const SWEEP: &[Row] = &[
            ("Play / stop", &[&["Space"]]),
            ("Move cursor", &[&["h"], &["l"], &["←"], &["→"]]),
            ("Level down / up", &[&["-"], &["="]]),
            ("Bypass EQ in preview", &[&["b"]]),
        ];
        const BANDS: &[Row] = &[
            ("Add band at cursor", &[&["a"]]),
            ("Select band", &[&["1–9"]]),
            ("Next band", &[&["Tab"]]),
            ("Previous band", &[&["Shift", "Tab"]]),
        ];
        const HISTORY: &[Row] = &[("Undo", &[&["Ctrl", "Z"]]), ("Redo", &[&["Ctrl", "Shift", "Z"]])];
        const BAND: &[Row] = &[
            ("Frequency", &[&["h"], &["l"], &["←"], &["→"]]),
            ("Gain", &[&["j"], &["k"], &["↓"], &["↑"]]),
            ("Q wider / narrower", &[&["["], &["]"]]),
            ("Mute / unmute", &[&["m"]]),
            ("Adjust value under pointer", &[&["Scroll"]]),
            ("Delete band", &[&["d"], &["Del"]]),
            ("Deselect", &[&["Esc"]]),
        ];
        const STEPS: &[Row] = &[("Coarse steps", &[&["Shift"]]), ("Fine steps", &[&["Alt"]])];
        const COL_W: f32 = 250.0;

        let joiner = |ui: &mut Ui, text: &str| {
            let galley = ui.painter().layout_no_wrap(text.into(), egui::FontId::proportional(10.5), theme::TEXT_DIM);
            let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
            ui.painter().galley(rect.min, galley, theme::TEXT_DIM);
        };
        let rows = |ui: &mut Ui, rows: &[Row]| {
            for &(desc, keys) in rows {
                let layout = Layout::left_to_right(Align::Center);
                ui.allocate_ui_with_layout(egui::vec2(COL_W, 22.0), layout, |ui| {
                    ui.set_width(COL_W);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.label(RichText::new(desc).size(11.5).color(theme::TEXT_DIM));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        // Right to left, so everything goes in reverse.
                        for (n, combo) in keys.iter().rev().enumerate() {
                            if n > 0 {
                                // Four keys are two pairs: letters or arrows.
                                joiner(ui, if n == 2 { "or" } else { "/" });
                            }
                            for (m, key) in combo.iter().rev().enumerate() {
                                if m > 0 {
                                    joiner(ui, "+");
                                }
                                widgets::key(ui, key);
                            }
                        }
                    });
                });
            }
        };
        let heading = |ui: &mut Ui, title: &str| {
            ui.add_space(4.0);
            ui.label(RichText::new(title).size(12.5).strong().color(theme::TEXT));
            let y = ui.cursor().top();
            ui.painter().hline(ui.min_rect().left()..=ui.min_rect().left() + COL_W, y, egui::Stroke::new(1.0, theme::HAIRLINE));
            ui.add_space(4.0);
        };

        let columns: [&[(&str, &[Row])]; 2] = [
            &[("Sweep", SWEEP), ("Bands", BANDS), ("History", HISTORY)],
            &[("Selected band", BAND), ("Step size (hold while adjusting)", STEPS)],
        ];
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(28.0, 2.0);
            for sections in columns {
                ui.vertical(|ui| {
                    for (n, &(title, section)) in sections.iter().enumerate() {
                        if n > 0 {
                            ui.add_space(8.0);
                        }
                        heading(ui, title);
                        rows(ui, section);
                    }
                });
            }
        });
    }
}
