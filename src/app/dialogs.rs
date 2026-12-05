//! Modal dialogs, and the text that explains a PipeWire restart.

use super::{App, Modal, Pending, RestartAction};
use crate::{store, theme, widgets};
use eframe::egui::{self, Key, RichText, Ui};

const NO_UNITS: &str = "no PipeWire user services found";

/// "pipewire, wireplumber, …", or `None` when no PipeWire service is active.
fn unit_list(units: &[String]) -> Option<String> {
    let names: Vec<&str> = units.iter().map(|u| u.trim_end_matches(".service")).collect();
    (!names.is_empty()).then(|| names.join(", "))
}

impl App {
    pub(super) fn show_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.modal.take() else { return };
        let mut close = false;
        let dialog = egui::Modal::new(egui::Id::unique("otis-modal")).frame(widgets::dialog_frame()).backdrop_color(theme::SCRIM);
        use widgets::Action::{Destructive, Primary, Secondary};
        let button = |ui: &mut Ui, text: &str| widgets::dialog_button(ui, Secondary, true, text).clicked();
        let none = |_: &mut Ui| {};
        // The Unsaved dialog's answer: save first (true) or discard (false).
        // Acted on after the dialog, once its pending switch can be moved out.
        let mut unsaved_choice: Option<bool> = None;
        let response = dialog.show(ctx, |ui| match &mut modal {
            Modal::ConfirmRestart { action, dont_show_again } => {
                let writes = *action == RestartAction::Apply && self.wants_eq();
                widgets::dialog_title(
                    ui,
                    match (*action, writes) {
                        (RestartAction::Apply, true) => "Apply this EQ to PipeWire?",
                        (RestartAction::Apply, false) => "Remove the EQ from PipeWire?",
                        (RestartAction::Disable, _) => "Disable the EQ?",
                        (RestartAction::Restart, _) => "Restart PipeWire?",
                    },
                );
                widgets::dialog_body(ui, |ui| {
                    ui.label(widgets::body(Self::restart_warning(*action)));
                    self.restart_plan(ui, *action);
                    ui.checkbox(dont_show_again, widgets::body("Don't ask again"))
                        .on_hover_text("You can turn this confirmation back on in Preferences.");
                });
                widgets::dialog_actions(ui, none, |ui| {
                    let confirm = match action {
                        RestartAction::Restart => "Restart",
                        _ if writes => "Write Config & Restart",
                        _ => "Delete Config & Restart",
                    };
                    if widgets::dialog_button(ui, Primary, true, confirm).clicked() {
                        if *dont_show_again {
                            *self.skip_warning(*action) = true;
                            let _ = self.config.save();
                        }
                        self.restart(*action);
                        close = true;
                    }
                    close |= button(ui, "Cancel");
                });
            }
            Modal::Unsaved(pending) => {
                widgets::dialog_title(ui, "Unsaved changes");
                let what = match &self.preset {
                    Some(name) => format!("Your edits to \"{name}\" have not been saved"),
                    None => "These bands have not been saved as a preset".to_string(),
                };
                let why = match pending {
                    Pending::Device(_) => "switching outputs loads the preset that output uses.",
                    _ => "loading another preset replaces the workspace.",
                };
                let save_label = if self.preset.is_some() { "Save" } else { "Save As…" };
                widgets::dialog_body(ui, |ui| {
                    ui.label(widgets::body(format!("{what}, and {why}")));
                    ui.label(widgets::note(
                        "Discarding cannot be undone. The EQ running in PipeWire is not affected either way.",
                    ));
                });
                let mut discard = false;
                let save = widgets::dialog_actions(
                    ui,
                    |ui| discard = widgets::dialog_button(ui, Destructive, true, "Discard").clicked(),
                    |ui| {
                        let save = widgets::dialog_button(ui, Primary, true, save_label).clicked();
                        close |= button(ui, "Cancel");
                        save
                    },
                );
                if save || discard {
                    unsaved_choice = Some(save);
                }
            }
            Modal::UnsavedApply => {
                let name = self.preset.clone().unwrap_or_else(|| "this preset".into());
                widgets::dialog_title(ui, &format!("Save changes to \"{name}\" first?"));
                widgets::dialog_body(ui, |ui| {
                    ui.label(widgets::body(
                        "\"Apply to PipeWire\" writes exactly what you see, saved or not. But Otis remembers this \
                         output by preset name, and loads the saved preset file when you switch back to it.",
                    ));
                    ui.label(widgets::note(
                        "Without saving, switching back to this output shows the saved version, not the one running in PipeWire.",
                    ));
                });
                widgets::dialog_actions(ui, none, |ui| {
                    if widgets::dialog_button(ui, Primary, true, "Save & Apply").clicked() {
                        close = true;
                        if self.save_as(&name) {
                            self.proceed_restart(RestartAction::Apply);
                        }
                    }
                    if button(ui, "Apply Without Saving") {
                        close = true;
                        self.proceed_restart(RestartAction::Apply);
                    }
                    close |= button(ui, "Cancel");
                });
            }
            Modal::SaveAs { name, then } => {
                let applying = matches!(then, Some(Pending::Apply));
                widgets::dialog_title(ui, if applying { "Name this preset to apply it" } else { "Save preset as" });
                let clean = widgets::dialog_body(ui, |ui| {
                    ui.label(widgets::body(if applying {
                        "Every applied EQ belongs to a named preset, so Otis knows which EQ this output uses."
                    } else {
                        "Saved as an Equalizer APO text file in ~/.config/otis/presets/, readable by other EQ tools."
                    }));
                    theme::wells(ui);
                    let field = egui::TextEdit::singleline(name)
                        .hint_text("Preset name")
                        .desired_width(f32::INFINITY)
                        .min_size(egui::vec2(0.0, 32.0))
                        .align(egui::Align2::LEFT_CENTER)
                        .text_color(theme::TEXT);
                    ui.add(field).request_focus();
                    let clean = store::sanitize_name(name);
                    if self.presets.contains(&clean) {
                        ui.label(widgets::note(format!("A preset named \"{clean}\" already exists. Saving replaces it.")));
                    }
                    clean
                });
                widgets::dialog_actions(ui, none, |ui| {
                    let valid = !clean.is_empty();
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    let label = if applying { "Save & Apply" } else { "Save" };
                    let save = widgets::dialog_button(ui, Primary, valid, label).clicked() || (enter && valid);
                    if save && self.save_as(&clean) {
                        if let Some(pending) = then.take() {
                            self.switch(pending);
                        }
                        close = true;
                    }
                    close |= button(ui, "Cancel");
                });
            }
            Modal::Preferences => {
                widgets::dialog_title(ui, "Preferences");
                widgets::dialog_body(ui, |ui| self.preferences(ui));
                widgets::dialog_actions(ui, none, |ui| close |= button(ui, "Close"));
            }
            Modal::Error(message) => {
                widgets::dialog_title(ui, "Something went wrong");
                widgets::dialog_body(ui, |ui| ui.label(widgets::body(message.as_str())));
                widgets::dialog_actions(ui, none, |ui| close |= button(ui, "Close"));
            }
        });
        close |= response.should_close();
        match (unsaved_choice, modal) {
            (Some(true), Modal::Unsaved(pending)) => self.save(Some(pending)),
            (Some(false), Modal::Unsaved(pending)) => self.switch(pending),
            // An action above may have opened a follow-up dialog; keep that one.
            (_, modal) => {
                if !close && self.modal.is_none() {
                    self.modal = Some(modal);
                }
            }
        }
    }

    /// App-level preferences, rarely touched: the body of their dialog.
    /// Each "Don't ask again" in a confirmation unticks its box here.
    fn preferences(&mut self, ui: &mut Ui) {
        ui.label(widgets::note("Applying, disabling and restarting all restart PipeWire, which briefly interrupts audio."));
        let config = &mut self.config;
        let confirmations = [
            (
                &mut config.skip_restart_warning,
                "Confirm before applying or disabling the EQ",
                "Asks before \"Apply to PipeWire\" and \"Disable EQ\".",
            ),
            (
                &mut config.skip_pw_restart_warning,
                "Confirm before restarting PipeWire",
                "Asks before \"Restart PipeWire…\" in the menu.",
            ),
        ];
        let mut changed = false;
        for (skip, label, hint) in confirmations {
            let mut confirm = !*skip;
            if ui.checkbox(&mut confirm, widgets::body(label)).on_hover_text(hint).changed() {
                *skip = !confirm;
                changed = true;
            }
        }
        if changed && let Err(e) = config.save() {
            self.modal = Some(Modal::Error(format!("Could not save preferences: {e}")));
        }
    }

    /// What an action will do to the system: the file it writes or deletes
    /// (if any), then the services it restarts. Shown in the confirmation dialog.
    fn restart_plan(&self, ui: &mut Ui, action: RestartAction) {
        let writes = action == RestartAction::Apply && self.wants_eq();
        // Each label above its value: a full path does not fit beside one.
        widgets::well(ui, egui::Margin::symmetric(12, 10), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let label = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).size(11.0).color(theme::TEXT_DIM));
            let mono = |text: String| RichText::new(text).monospace().size(11.5).color(theme::TEXT);
            if action != RestartAction::Restart {
                label(ui, if writes { "Writes" } else { "Deletes" });
                ui.label(mono(store::display(&store::pipewire_conf())));
                ui.add_space(6.0);
            }
            label(ui, "Restarts");
            match unit_list(&self.active_units) {
                Some(list) => ui.label(mono(list)),
                None => ui.label(RichText::new(NO_UNITS).size(11.5).color(theme::DANGER)),
            };
        });
    }

    /// Static tooltip for Apply / Disable / Restart: what the button does to the system.
    /// `units` are the active PipeWire services, as `restart_plan` shows them.
    pub(super) fn restart_tip(ui: &mut Ui, action: RestartAction, units: &[String]) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let (title, body, verb) = match action {
            RestartAction::Apply => (
                "Apply to PipeWire",
                "Turns the preset into a PipeWire config. PipeWire runs the EQ, so Otis can be closed.",
                Some("Writes"),
            ),
            RestartAction::Disable => (
                "Disable EQ",
                "Removes the Otis config. Audio goes straight to your hardware; presets are kept.",
                Some("Deletes"),
            ),
            RestartAction::Restart => (
                "Restart PipeWire",
                "Restarts the audio services without changing any config. Useful after editing PipeWire files by hand.",
                None,
            ),
        };
        ui.label(RichText::new(title).strong());
        ui.label(RichText::new(body).color(theme::TEXT_DIM));
        egui::Grid::new(("restart-tip", verb)).num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
            let mono = |text: &str| RichText::new(text).monospace().size(11.5).color(theme::TEXT);
            if let Some(verb) = verb {
                ui.label(RichText::new(verb).color(theme::TEXT_DIM));
                ui.label(mono(&store::display(&store::pipewire_conf())));
                ui.end_row();
            }
            ui.label(RichText::new("Restarts").color(theme::TEXT_DIM));
            match unit_list(units) {
                Some(list) => ui.label(mono(&list)),
                None => ui.label(RichText::new(NO_UNITS).size(11.5).color(theme::DANGER)),
            };
            ui.end_row();
        });
        ui.label(RichText::new(Self::restart_warning(action)).size(11.0).color(theme::TEXT));
    }

    fn restart_warning(action: RestartAction) -> &'static str {
        match action {
            RestartAction::Restart => {
                "Restarting audio services will interrupt playing audio. \
                 For best results, stop or pause your media playback first."
            }
            _ => {
                "Applying or disabling Otis will restart audio services and interrupt playing audio. \
                 For best results, stop or pause your media playback before applying or disabling the EQ."
            }
        }
    }
}
