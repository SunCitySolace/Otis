//! The window's bars and strips, top to bottom: routing and actions,
//! the response graph, the sweep strip, and the footer.

use super::shortcuts::shortcuts_popup_id;
use super::{App, FLASH_DURATION, FOOTER_PAD, Modal, Pending, RestartAction};
use crate::fields::{NUM_INSET_PX, Wheel, format_db, num_field, num_field_inset, paint_number, paint_value, wheel_adjust};
use crate::graph::{self, format_hz};
use crate::model::{FEED_MAX, FEED_MIN, FREQ_MAX, FREQ_MIN, GAIN_LIMIT, MAX_BANDS};
use crate::widgets::{self, menu_tip, tip};
use crate::{dsp, pwconf, theme};
use eframe::egui::{self, Align, Button, Color32, Layout, RichText, Sense, Ui};
use std::sync::mpsc;

impl App {
    // --- Zone 1: routing & action bar ------------------------------------------------

    pub(super) fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Output").color(theme::TEXT_DIM));
            self.device_picker(ui);
            ui.label(RichText::new("Preset").color(theme::TEXT_DIM));
            self.preset_picker(ui);

            self.preset_actions(ui);

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Right to left: the menu sits in the corner, Apply beside it.
                self.main_menu(ui);

                let busy = self.restart_rx.is_some();
                let text = if busy { "Restarting…" } else { "Apply to PipeWire" };
                // Fixed width so the label swap does not move its edge.
                let apply = Button::new(widgets::label(text, !busy)).min_size(egui::vec2(124.0, 0.0));
                let apply = widgets::raised(ui, !busy, apply)
                    .on_hover_ui(|ui| Self::restart_tip(ui, RestartAction::Apply, &self.active_units));
                if apply.clicked() {
                    self.request_restart(RestartAction::Apply);
                }
            });
        });
    }

    /// Everything that is not part of the tuning loop.
    fn main_menu(&mut self, ui: &mut Ui) {
        // Painted: three hairlines, like the dots beside Save.
        let menu = widgets::raised(ui, true, Button::new("").min_size(egui::vec2(28.0, 0.0))).on_hover_text("Menu");
        let c = menu.rect.center();
        for dy in [-4.0, 0.0, 4.0] {
            ui.painter().hline(c.x - 6.0..=c.x + 6.0, c.y + dy, egui::Stroke::new(theme::GLYPH_W, theme::TEXT));
        }
        if menu.clicked() {
            self.config_exists = pwconf::exists();
        }
        let busy = self.restart_rx.is_some();
        egui::Popup::menu(&menu).align(egui::RectAlign::BOTTOM_END).style(theme::menu).show(|ui| {
            ui.set_min_width(210.0);
            let can_disable = !busy && self.config_exists;
            let disable = ui.add_enabled(can_disable, Button::new(widgets::label("Disable EQ", can_disable)));
            menu_tip(&disable, |ui| {
                if self.config_exists {
                    Self::restart_tip(ui, RestartAction::Disable, &self.active_units);
                } else {
                    ui.label("No active Otis config in PipeWire.");
                }
            });
            if disable.clicked() {
                self.request_restart(RestartAction::Disable);
            }
            let restart = ui.add_enabled(!busy, Button::new(widgets::label("Restart PipeWire…", !busy)));
            menu_tip(&restart, |ui| Self::restart_tip(ui, RestartAction::Restart, &self.active_units));
            if restart.clicked() {
                self.request_restart(RestartAction::Restart);
            }
            ui.separator();
            let folder = ui.button("Open PipeWire Config Folder");
            menu_tip(&folder, |ui| {
                ui.label("Where Otis writes 99-otis-eq.conf.");
            });
            if folder.clicked() {
                self.open_config_folder(ui.ctx());
            }
            ui.separator();
            if ui.button("Preferences…").clicked() {
                self.modal = Some(Modal::Preferences);
            }
        });
    }

    /// Save, and a separate menu for the less frequent Save As / Import, which
    /// stay available when there is nothing to save.
    fn preset_actions(&mut self, ui: &mut Ui) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            const SAVE_TIP: &str = "Save edits to the current preset. Only \"Apply to PipeWire\" changes what you hear.";
            let dirty = self.dirty();
            let save = widgets::raised(ui, dirty, Button::new(widgets::label("Save", dirty)))
                .on_hover_text(SAVE_TIP)
                .on_disabled_hover_text(SAVE_TIP);
            if save.clicked() {
                self.save(None);
            }
            let more = widgets::more_button(ui).on_hover_text("\"Save As…\" and \"Import…\"");
            let (mut save_as, mut import) = (false, false);
            egui::Popup::menu(&more).style(theme::menu).show(|ui| {
                ui.set_min_width(150.0);
                save_as = ui.button("Save As…").on_hover_text("Save under a new name.").clicked();
                let can_import = self.import_rx.is_none();
                import = ui
                    .add_enabled(can_import, Button::new(widgets::label("Import…", can_import)))
                    .on_hover_ui(tip("Import", "", "An Equalizer APO / AutoEQ .txt file. Or drop one on the window."))
                    .clicked();
            });
            if save_as {
                let name = self.preset.clone().unwrap_or_default();
                self.modal = Some(Modal::SaveAs { name, then: None });
            }
            if import {
                let (tx, rx) = mpsc::channel();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let picked = rfd::FileDialog::new()
                        .set_title("Import EQ preset")
                        .add_filter("Equalizer APO preset", &["txt"])
                        .pick_file();
                    let _ = tx.send(picked);
                    ctx.request_repaint();
                });
                self.import_rx = Some(rx);
            }
        });
    }

    fn device_picker(&mut self, ui: &mut Ui) {
        let current = self.device.as_deref().map(|d| self.device_label(d)).unwrap_or_else(|| "No output".into());
        let mut picked = None;
        widgets::combo("device", 200.0)
            .selected_text(current)
            .show_ui(ui, |ui| {
                for sink in &self.graph.sinks {
                    if widgets::choice(ui, self.device.as_deref() == Some(&sink.name), RichText::new(&sink.description)).clicked()
                    {
                        picked = Some(sink.name.clone());
                    }
                }
                // Mapped devices that are unplugged stay listed, greyed out.
                for name in self.devices.devices.keys().filter(|name| self.graph.sink(name).is_none()) {
                    let label = RichText::new(self.device_label(name)).color(theme::TEXT_DIM);
                    if widgets::choice(ui, self.device.as_deref() == Some(name), label).clicked() {
                        picked = Some(name.clone());
                    }
                }
                if self.graph.sinks.is_empty() && self.devices.devices.is_empty() {
                    ui.label(RichText::new("No hardware outputs found").color(theme::TEXT_DIM));
                }
            })
            .response
            .on_hover_ui(tip("Output", "", "The device the EQ is pinned to. Each output keeps its own preset."));
        if let Some(name) = picked.filter(|name| self.device.as_ref() != Some(name)) {
            self.request(Pending::Device(name));
        }
    }

    fn preset_picker(&mut self, ui: &mut Ui) {
        let dirty = self.dirty();
        let current = format!("{}{}", self.preset.as_deref().unwrap_or("None"), if dirty { " *" } else { "" });
        let mut picked = None;
        widgets::combo("preset", 150.0)
            .selected_text(current)
            .show_ui(ui, |ui| {
                if widgets::choice(ui, self.preset.is_none(), RichText::new("None")).clicked() {
                    picked = Some(None);
                }
                for name in &self.presets {
                    if widgets::choice(ui, self.preset.as_ref() == Some(name), RichText::new(name)).clicked() {
                        picked = Some(Some(name.clone()));
                    }
                }
            })
            .response
            .on_hover_ui(tip("Preset", "", "Load your saved presets."));
        if let Some(name) = picked.filter(|name| *name != self.preset || dirty) {
            self.request(Pending::Preset(name));
        }
    }

    // --- Zone 2: response graph ------------------------------------------------------

    pub(super) fn graph_view(&mut self, ui: &mut Ui) {
        egui::Frame::new()
            .fill(theme::GRAPH_BG)
            .stroke(egui::Stroke::new(1.0, theme::HAIRLINE))
            .corner_radius(egui::CornerRadius::same(theme::PANEL_RADIUS))
            .show(ui, |ui| {
                let view = graph::View {
                    workspace: &self.workspace,
                    selected: self.selected,
                    linked_hover: self.hovered_row,
                    cursor_hz: self.cursor_hz,
                    bypass: self.sweep && self.bypass,
                };
                match graph::show(ui, &view, &mut self.plot) {
                    Some(graph::Event::SelectBand(i)) => self.select(i),
                    Some(graph::Event::SnapToBand(i)) => self.snap_to(i),
                    Some(graph::Event::Deselect) => self.selected = None,
                    Some(graph::Event::MoveCursor(freq)) => self.cursor_hz = freq,
                    None => {}
                }
            });
    }

    // --- Zone 3: sweep & preview strip -----------------------------------------------

    pub(super) fn sweep_strip(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            // Left: the sweep preview. Nothing here touches system audio; it
            // only drives Otis's own test tone.
            self.sweep_group(ui);

            // A hairline, 10 px clear on both sides, then the cursor: not part
            // of the rack, since it also places new bands.
            widgets::divider(ui, 10.0);
            self.cursor_field(ui);

            // Right: growing the band list.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_add = self.workspace.bands.len() < MAX_BANDS;
                let add = Button::new(widgets::label("+  Add Band", can_add)).min_size(egui::vec2(0.0, 26.0));
                let add = widgets::raised(ui, can_add, add)
                    .on_hover_ui(tip("+ Add Band", "A", "A Peak band at the cursor frequency."))
                    .on_disabled_hover_ui(tip("+ Add Band", "A", "A Peak band at the cursor frequency."));
                if add.clicked() {
                    self.add_band();
                }
            });
        });
    }

    /// The cursor frequency. Always live, sweeping or not.
    fn cursor_field(&mut self, ui: &mut Ui) {
        let size = egui::vec2(170.0, 26.0);
        let speed = self.cursor_hz * 0.004;
        let format = |n: f64| format_hz(n).trim_end_matches(" Hz").to_string();
        // Right to left, so the text stays on the right while it is typed.
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            let mut field =
                num_field_inset(ui, &mut self.cursor_hz, size, 10.0, "Hz", format, |d| d.range(FREQ_MIN..=FREQ_MAX).speed(speed));
            wheel_adjust(ui, &mut field, &mut self.cursor_hz, Wheel::FREQ, FREQ_MIN..=FREQ_MAX);
            field.on_hover_ui(tip("Cursor", "h / l", "Sweep frequency, and where new bands go. Click to type."));
        });
    }

    fn sweep_group(&mut self, ui: &mut Ui) {
        let online = self.device_online();
        const SWEEP_TIP: &str = "A sine at the cursor, through your EQ. Listen for peaks and dips. Preview only.";
        let sweep = widgets::led_button(ui, online, self.sweep, "Sweep", egui::vec2(78.0, 26.0))
            .on_hover_ui(tip("Sweep", "Space", SWEEP_TIP))
            .on_disabled_hover_ui(tip("Sweep", "Space", SWEEP_TIP));
        if sweep.clicked() {
            self.sweep = !self.sweep;
        }
        ui.scope(|ui| {
            theme::fade_disabled(ui, theme::RACK_OFF_ALPHA);
            ui.add_enabled_ui(self.sweep, |ui| self.sweep_options(ui));
        });
    }

    /// What only matters while the sweep runs; disabled and faded as one otherwise.
    fn sweep_options(&mut self, ui: &mut Ui) {
        let on = ui.is_enabled();
        // Fixed width so the label swap does not shift the row.
        let mut button = Button::new(widgets::label("Bypass", true));
        if on && self.bypass {
            button = Button::new(RichText::new("Bypassing").color(Color32::WHITE))
                .fill(theme::OVERRIDE_FILL)
                .stroke(egui::Stroke::new(1.0, theme::OVERRIDE_EDGE));
        }
        let bypass = widgets::raised(ui, on, button.min_size(egui::vec2(92.0, 26.0)))
            .on_hover_ui(tip("Bypass", "B", "Hear the sweep without EQ to compare. Preview only."))
            .on_disabled_hover_ui(tip("Bypass", "B", "Hear the sweep without EQ to compare. Needs Sweep on."));
        if bypass.clicked() {
            self.bypass = !self.bypass;
        }

        ui.label(RichText::new("Level").color(theme::TEXT_DIM));
        const LEVEL_TIP: &str = "Sweep volume, capped at −6 dBFS. Keep it quiet but clear.";
        let range = dsp::LEVEL_MIN_DB as f64..=dsp::LEVEL_CAP_DB as f64;
        let mut level = self.level_db as f64;
        widgets::fader(ui, &mut level, range, 1.0, 120.0).on_hover_ui(tip("Level", "- / =", LEVEL_TIP));
        // Plain text, wide enough for "-40 dBFS" so the row never shifts.
        let (rect, readout) = ui.allocate_exact_size(egui::vec2(54.0, 22.0), Sense::hover());
        paint_value(ui, rect.right_center(), &format!("{level:.0}"), "dBFS", theme::TEXT_MUTED, theme::TEXT_FAINT);
        readout.on_hover_ui(tip("Level", "- / =", LEVEL_TIP));
        self.level_db = level as f32;
    }

    // --- Footer: preamp, crossfeed, transient feedback -------------------------------

    pub(super) fn footer_bar(&mut self, ui: &mut Ui) {
        // Inset like the rule under the table header, to close the table off.
        let top = ui.max_rect().top() - f32::from(FOOTER_PAD) + 0.5;
        ui.painter().hline(ui.max_rect().x_range(), top, egui::Stroke::new(1.0, theme::HAIRLINE));
        ui.horizontal(|ui| {
            self.preamp_group(ui);
            widgets::divider(ui, 12.0);
            self.crossfeed_group(ui);

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let help = Button::new("?").min_size(egui::vec2(28.0, 0.0));
                let help = widgets::raised(ui, true, help).on_hover_text("Keyboard shortcuts");
                egui::Popup::menu(&help)
                    .id(shortcuts_popup_id())
                    .align(egui::RectAlign::TOP_END)
                    .style(theme::popover)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(Self::shortcuts);

                if self.restart_rx.is_some() {
                    ui.label(RichText::new("Restarting PipeWire…").size(11.0).color(theme::TEXT_DIM));
                } else if let Some((msg, at)) = self.flash {
                    if let Some(remaining) = FLASH_DURATION.checked_sub(at.elapsed()) {
                        ui.label(RichText::new(msg).size(11.0).color(theme::TEXT));
                        ui.ctx().request_repaint_after(remaining);
                    } else {
                        self.flash = None;
                    }
                }
            });
        });
    }

    /// Preamp: set once per preset, so it lives in the footer.
    fn preamp_group(&mut self, ui: &mut Ui) {
        let preamp = self.workspace.preamp_db();
        ui.label(RichText::new("Preamp").color(theme::TEXT_DIM)).on_hover_ui(tip(
            "Preamp",
            "",
            "Lowers the overall level so boosts don't clip.",
        ));
        let size = egui::vec2(84.0, 24.0);
        if self.workspace.auto_preamp {
            // Read-only: a recessed well instead of a draggable field.
            let (rect, well) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().rect(
                rect,
                theme::RADIUS,
                theme::WELL,
                egui::Stroke::new(1.0, theme::WELL_EDGE),
                egui::StrokeKind::Inside,
            );
            paint_number(ui, rect, NUM_INSET_PX, &format_db(preamp), "dB");
            well.on_hover_text("Overall level, applied ahead of the EQ bands. Auto is recommended.");
        } else {
            num_field(ui, &mut self.workspace.manual_preamp, size, "dB", format_db, |d| {
                d.range(-GAIN_LIMIT..=GAIN_LIMIT).speed(0.1)
            })
            .on_hover_text("Overall level, applied ahead of the EQ bands. Auto is recommended.");
        }
        let mut auto = self.workspace.auto_preamp;
        let toggle = ui.checkbox(&mut auto, "Auto").on_hover_ui(tip(
            "Auto preamp",
            "",
            "Offsets the curve's highest peak, plus 0.2 dB, so nothing clips.",
        ));
        if toggle.changed() {
            // Start manual adjustment from the value that was in effect.
            self.workspace.manual_preamp = preamp;
            self.workspace.auto_preamp = auto;
        }
    }

    /// Crossfeed: the switch, then its feed level and reference, which are
    /// disabled and faded as one while it is off, like the sweep rack.
    fn crossfeed_group(&mut self, ui: &mut Ui) {
        const CROSSFEED_TIP: &str =
            "Blends each channel into the other, as speakers do, to ease hard panning. Takes effect on \"Apply to PipeWire\".";
        // As tall as the other footer controls.
        let size = egui::vec2(98.0, 24.0);
        let crossfeed = &mut self.workspace.crossfeed;
        let toggle =
            widgets::led_button(ui, true, crossfeed.enabled, "Crossfeed", size).on_hover_ui(tip("Crossfeed", "", CROSSFEED_TIP));
        if toggle.clicked() {
            crossfeed.enabled = !crossfeed.enabled;
        }
        ui.scope(|ui| {
            theme::fade_disabled(ui, theme::RACK_OFF_ALPHA);
            ui.add_enabled_ui(crossfeed.enabled, |ui| {
                const FEED_TIP: &str = "Higher is a stronger blend and a narrower image.";
                // 160 px across a 12.0 dB span: ~1.3 px per 0.1 dB step; the
                // field beside it takes exact values.
                widgets::fader(ui, &mut crossfeed.feed_db, FEED_MIN..=FEED_MAX, 10.0, 160.0)
                    .on_hover_ui(tip("Feed", "", FEED_TIP));
                num_field(
                    ui,
                    &mut crossfeed.feed_db,
                    egui::vec2(76.0, 24.0),
                    "dB",
                    |n| format!("{n:.1}"),
                    |d| d.range(FEED_MIN..=FEED_MAX).speed(0.05).fixed_decimals(1),
                )
                .on_hover_ui(tip("Feed", "", FEED_TIP));
                Self::crossfeed_info(ui, crossfeed.feed_db);
            });
        });
    }

    /// The "i" button: reference feed levels, the current one highlighted.
    /// What crossfeed is lives in the Crossfeed button's tooltip.
    fn crossfeed_info(ui: &mut Ui, feed_db: f64) {
        let on = ui.is_enabled();
        let button = Button::new(widgets::label("i", true)).min_size(egui::Vec2::splat(24.0));
        let info = widgets::raised(ui, on, button).on_hover_text("Reference feed levels");
        let popup = egui::Popup::menu(&info)
            .align(egui::RectAlign::TOP_START)
            .style(theme::popover)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        popup.show(|ui| {
            ui.set_width(524.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Crossfeed reference levels").strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("700 Hz low-pass · 260 µs delay").size(11.0).color(theme::TEXT_DIM));
                });
            });

            const REFERENCES: [(f64, &str); 5] = [
                (-15.0, "Minimum — lightest blend; same lower limit as BS2B"),
                (-9.5, "Jan Meier — subtle and airy, softens hard panning with minimal tonal shift"),
                (-6.0, "Chu Moy — balanced speaker-like center image; natural all-rounder"),
                (-4.5, "BS2B Default — distinct nearfield monitor feel; narrower, cohesive stage"),
                (-3.0, "Maximum — heavy blend approaching mono; tames extreme 60s hard-panning"),
            ];
            // Painted rows, so the hairlines run the full width of the well.
            widgets::well(ui, egui::Margin::ZERO, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let last = REFERENCES.len() - 1;
                for (i, (level, desc)) in REFERENCES.into_iter().enumerate() {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::hover());
                    let current = (feed_db - level).abs() < 0.05;
                    if current {
                        // Inset so the fill stays inside the well's rounded edge.
                        ui.painter().rect_filled(rect.shrink(1.0), theme::RADIUS - 1, theme::ROW_SELECTED);
                    }
                    let color = if current { theme::TEXT } else { theme::TEXT_MUTED };
                    let cells = [
                        (12.0, RichText::new(format!("{level:.1} dB")).monospace().size(12.0).color(color)),
                        (92.0, RichText::new(desc).size(11.5).color(color)),
                    ];
                    for (x, text) in cells {
                        let cell = rect.with_min_x(rect.left() + x);
                        ui.new_child(egui::UiBuilder::new().max_rect(cell).layout(Layout::left_to_right(Align::Center)))
                            .label(text);
                    }
                    if i != last {
                        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, theme::WELL_EDGE));
                    }
                }
            });
            ui.label(
                RichText::new("Applied in PipeWire only: not audible during the sweep preview.")
                    .size(11.0)
                    .color(theme::TEXT_DIM),
            );
        });
    }
}
