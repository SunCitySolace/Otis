//! Zone 4: the band table.

use super::App;
use crate::fields::{NUM_INSET_PX, Wheel, format_db, num_field, wheel_adjust};
use crate::model::{FREQ_MAX, FREQ_MIN, FilterType, GAIN_LIMIT, Q_MAX, Q_MIN};
use crate::theme;
use crate::widgets::{self, tip};
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, Ui};

impl App {
    pub(super) fn band_table(&mut self, ui: &mut Ui) {
        let previous_hover = self.hovered_row.take();
        let mut select = None;
        let mut snap = None;
        let mut delete = None;

        // #, On and the delete column are fixed; Type, Freq, Gain and Q share
        // the rest in proportion, so the table always spans the window.
        const ROW_H: f32 = 30.0;
        const INDEX_W: f32 = 34.0;
        const TOGGLE_W: f32 = 52.0;
        const DELETE_W: f32 = 40.0;
        const FLEX: [f32; 4] = [0.22, 0.30, 0.26, 0.22];
        const PAD: f32 = 7.0;
        const NUM_INSET: f32 = NUM_INSET_PX;
        let columns = |row: Rect| -> [Rect; 7] {
            let flex_w = (row.width() - INDEX_W - TOGGLE_W - DELETE_W).max(0.0);
            let widths = [INDEX_W, TOGGLE_W, FLEX[0] * flex_w, FLEX[1] * flex_w, FLEX[2] * flex_w, FLEX[3] * flex_w];
            let mut x = row.left();
            let fixed = widths.map(|w| {
                let rect = Rect::from_min_size(egui::pos2(x, row.top()), egui::vec2(w, row.height()));
                x += w;
                rect.shrink2(egui::vec2(PAD, 0.0))
            });
            let delete = Rect::from_min_max(egui::pos2(row.right() - DELETE_W, row.top()), row.max);
            std::array::from_fn(|i| fixed.get(i).copied().unwrap_or(delete))
        };
        // Type reads left-aligned, the numbers right-aligned, the rest centred.
        let align_of = |col: usize| match col {
            2 => Align::Min,
            3..=5 => Align::Max,
            _ => Align::Center,
        };
        let cell = |ui: &mut Ui, rect: Rect, col: usize, salt: (usize, usize)| {
            let layout = Layout::left_to_right(Align::Center).with_main_align(align_of(col));
            ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout).id_salt(salt))
        };

        let (header, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::hover());
        let cols = columns(header);
        let header_font = egui::FontId::proportional(11.0);
        let header_text = |ui: &Ui, col: usize, title: &str, color: Color32| -> Rect {
            let rect = cols[col];
            let galley = ui.painter().layout_no_wrap(title.into(), header_font.clone(), color);
            let size = galley.size();
            let x = match align_of(col) {
                Align::Min => rect.left(),
                // Numeric headers end where the numbers' units do.
                Align::Max => rect.right() - NUM_INSET - size.x,
                Align::Center => rect.center().x - size.x / 2.0,
            };
            let text_rect = Rect::from_min_size(egui::pos2(x, rect.center().y - size.y / 2.0), size);
            ui.painter().galley(text_rect.min, galley, color);
            text_rect
        };
        const HEADER_TIPS: [(usize, &str, &str, &str, &str); 5] = [
            (0, "#", "Band", "1–9", "Select a band. Tab cycles through all of them."),
            (1, "On", "On / Off", "M", "Compare with and without a band. Off bands are left out of the config."),
            (
                2,
                "Type",
                "Filter type",
                "",
                "Peak: bell boost or cut.\nShelf: tilts everything below (Low) or above (High).\n\
                 Pass: removes everything below (High) or above (Low).",
            ),
            (4, "Gain", "Gain", "j / k  or  ↓ / ↑", "Boost (+) or cut (−) in dB. Cuts need no preamp headroom."),
            (5, "Q", "Q", "[ / ]", "Bandwidth. Around 0.7 is broad; 4 and up targets one narrow peak."),
        ];
        for (col, title, tip_title, key, tip_body) in HEADER_TIPS {
            let rect = header_text(ui, col, title, theme::TEXT_DIM);
            ui.interact(rect.expand(4.0), ui.scope_id().with(("header-tip", col)), Sense::hover())
                .on_hover_ui(tip(tip_title, key, tip_body));
        }
        // The frequency header doubles as the sort control; its glyph sits left
        // of the right-aligned title.
        let sort_resp = ui
            .interact(cols[3], ui.scope_id().with("sort-by-freq"), Sense::click())
            .on_hover_ui(tip("Frequency", "h / l  or  ← / →", "Centre (Peak) or corner (Shelf, Pass). Click to sort."))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let sort_color = if sort_resp.hovered() { theme::TEXT } else { theme::TEXT_DIM };
        let glyph_x = header_text(ui, 3, "Freq", sort_color).left() - 8.0;
        let mid = cols[3].center().y;
        for down in [false, true] {
            let y = mid + if down { 3.0 } else { -3.0 };
            widgets::chevron(ui.painter(), egui::pos2(glyph_x, y), 3.0, down, sort_color);
        }
        let sort = sort_resp.clicked();
        ui.painter().hline(header.x_range(), header.bottom(), egui::Stroke::new(1.0, theme::HAIRLINE));

        if self.workspace.bands.is_empty() {
            let top = ui.available_rect_before_wrap().center_top() + egui::vec2(0.0, 18.0);
            let font = egui::FontId::proportional(18.0);
            ui.painter().text(top, egui::Align2::CENTER_TOP, "No Bands", font, theme::TEXT_DIM);
            return;
        }

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(3.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, band) in self.workspace.bands.iter_mut().enumerate() {
                let (row, row_response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
                let is_selected = self.selected == Some(i);
                // Hovering a widget inside the row still counts as hovering the row.
                let row_hovered = ui.rect_contains_pointer(row);
                if row_hovered {
                    self.hovered_row = Some(i);
                }
                // So does hovering its node on the graph.
                let row_hovered = row_hovered || self.plot.hovered_node == Some(i);
                let fill = match (is_selected, row_hovered) {
                    (true, _) => theme::ROW_SELECTED,
                    (false, true) => theme::ROW_HOVER,
                    _ => Color32::TRANSPARENT,
                };
                ui.painter().rect_filled(row, theme::RADIUS, fill);
                if is_selected {
                    widgets::accent_bar(ui.painter(), row, 3.0);
                }
                if row_response.clicked() {
                    select = Some(i);
                }
                if row_response.double_clicked() {
                    snap = Some(i);
                }
                let cols = columns(row);
                // A disabled band stays editable, but the whole row reads as
                // inactive; only its LED stays at full strength.
                let opacity = if band.enabled { 1.0 } else { 0.4 };
                let mut edited = false;

                let number_color = match (is_selected, row_hovered) {
                    (true, _) => theme::TEXT,
                    (false, true) => theme::TEXT_MUTED,
                    _ => theme::TEXT_DIM,
                };
                ui.painter().text(
                    cols[0].center(),
                    egui::Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    egui::FontId::monospace(12.0),
                    number_color.gamma_multiply(opacity),
                );

                // The whole cell is the target, not just the small LED.
                let on_resp = ui
                    .interact(cols[1], ui.scope_id().with(("on", i)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if on_resp.clicked() {
                    band.enabled = !band.enabled;
                }
                let unlit = if on_resp.hovered() { theme::LED_OFF_HOVER } else { theme::LED_OFF };
                widgets::led(ui.painter(), cols[1].center(), band.enabled, unlit);
                on_resp.on_hover_text("On / Off (M)");

                let mut c = cell(ui, cols[2], 2, (i, 2));
                c.multiply_opacity(opacity);
                widgets::combo(("type", i), cols[2].width()).selected_text(band.kind.name()).show_ui(&mut c, |ui| {
                    for kind in FilterType::ALL {
                        if widgets::choice(ui, band.kind == kind, RichText::new(kind.name())).clicked() && band.kind != kind {
                            band.kind = kind;
                            edited = true;
                        }
                    }
                });

                let field = |col: usize| egui::vec2(cols[col].width(), 22.0);
                let mut c = cell(ui, cols[3], 3, (i, 3));
                c.multiply_opacity(opacity);
                let speed = band.freq * 0.004;
                let mut freq = num_field(
                    &mut c,
                    &mut band.freq,
                    field(3),
                    "Hz",
                    |n| format!("{n:.1}"),
                    |d| d.range(FREQ_MIN..=FREQ_MAX).speed(speed),
                );
                wheel_adjust(&c, &mut freq, &mut band.freq, Wheel::FREQ, FREQ_MIN..=FREQ_MAX);
                edited |= freq.changed();

                let mut c = cell(ui, cols[4], 4, (i, 4));
                c.multiply_opacity(opacity);
                let has_gain = band.kind.has_gain();
                edited |= c
                    .add_enabled_ui(has_gain, |c| {
                        if !has_gain {
                            c.multiply_opacity(0.4);
                        }
                        let mut r = num_field(c, &mut band.gain, field(4), "dB", format_db, |d| {
                            d.range(-GAIN_LIMIT..=GAIN_LIMIT).speed(0.05)
                        });
                        if has_gain {
                            wheel_adjust(c, &mut r, &mut band.gain, Wheel::GAIN, -GAIN_LIMIT..=GAIN_LIMIT);
                        }
                        r
                    })
                    .inner
                    .changed();

                let mut c = cell(ui, cols[5], 5, (i, 5));
                c.multiply_opacity(opacity);
                let mut q =
                    num_field(&mut c, &mut band.q, field(5), "", |n| format!("{n:.2}"), |d| d.range(Q_MIN..=Q_MAX).speed(0.01));
                wheel_adjust(&c, &mut q, &mut band.q, Wheel::Q, Q_MIN..=Q_MAX);
                edited |= q.changed();

                // Delete is always there but muted like the row numbers; it
                // brightens with the row and turns soft red under the pointer.
                // Centred in the visible gap between the Q field and the row's
                // edge, and drawn as two strokes so no font metrics push it off.
                let gap_center = egui::pos2((cols[5].right() + row.right()) / 2.0, row.center().y);
                let del_rect = Rect::from_center_size(gap_center, egui::vec2(22.0, 22.0));
                let del_resp = ui.interact(del_rect, ui.scope_id().with(("delete", i)), Sense::click());
                let del_color = match (del_resp.hovered(), row_hovered) {
                    (true, _) => theme::DANGER,
                    (false, true) => theme::TEXT_DIM.lerp_to_gamma(theme::TEXT, 0.45),
                    (false, false) => theme::TEXT_DIM,
                };
                widgets::cross(ui.painter(), del_rect.center(), 3.5, egui::Stroke::new(theme::GLYPH_W, del_color));
                if del_resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Delete (D) · Ctrl+Z undoes").clicked()
                {
                    delete = Some(i);
                }

                if edited {
                    select = Some(i);
                }
            }
        });
        // The graph drew before this table; redraw it so the hover echo is current.
        if self.hovered_row != previous_hover {
            ui.ctx().request_repaint();
        }

        if let Some(i) = select {
            self.select(i);
        }
        if let Some(i) = snap {
            self.snap_to(i);
        }
        if let Some(i) = delete {
            self.delete_band(i);
        }
        if sort {
            self.sort_bands();
        }
    }
}
