//! The tuning GUI: one window, four stacked zones between a title bar and a slim footer.

use crate::dsp::{self, PreviewParams};
use crate::graph::{self, format_hz};
use crate::model::{Band, FEED_MAX, FEED_MIN, FREQ_MAX, FREQ_MIN, FilterType, MAX_BANDS, Q_MAX, Q_MIN, Workspace};
use crate::pw::{self, Graph};
use crate::pwconf::{self, SINK_NAME};
use crate::store::{self, Config, Devices, State};
use crate::chrome::{self, Chrome};
use crate::{logo, preset, system, theme, widgets};
use eframe::egui::{self, Align, Button, Color32, DragValue, Key, Layout, Rect, RichText, Sense, Ui};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const UNDO_STEPS: usize = 50;
/// Edits closer together than this collapse into one undo step.
const UNDO_SETTLE: Duration = Duration::from_millis(400);
/// How long after a restart Otis keeps trying to make Otis EQ the default.
const RESTART_SETTLE: Duration = Duration::from_secs(4);
/// The stream is paused this long after Sweep Off, once the fade has played.
const PAUSE_DELAY: Duration = Duration::from_millis(150);
/// How long transient Apply / Disable / Restart confirmation stays visible in the footer.
const FLASH_DURATION: Duration = Duration::from_secs(3);
/// The graph can never be dragged shorter than this…
const MIN_GRAPH_H: f32 = 220.0;
/// …nor so tall that the band table drops below this.
const MIN_BANDS_H: f32 = 110.0;
/// Above and below the footer's controls.
const FOOTER_PAD: i8 = 8;

/// Gap between a numeric field's right edge and its unit (or number).
const NUM_INSET_PX: f32 = 8.0;

/// "+3.7", "-1.8", "0.0": signed, one decimal, no "-0.0".
fn format_db(n: f64) -> String {
    if n.abs() < 0.05 { "0.0".into() } else { format!("{n:+.1}") }
}

/// A number in monospace followed by a smaller unit, ending at `right_center`.
fn paint_value(ui: &Ui, right_center: egui::Pos2, text: &str, unit: &str, color: Color32, unit_color: Color32) {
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

/// The number and muted unit of a field, `inset` from its right edge.
fn paint_number(ui: &Ui, rect: Rect, inset: f32, text: &str, unit: &str) {
    let (color, unit_color) =
        if theme::full_color(ui) { (theme::TEXT, theme::TEXT_DIM) } else { (theme::TEXT_DISABLED, theme::TEXT_DISABLED) };
    paint_value(ui, rect.right_center() - egui::vec2(inset, 0.0), text, unit, color, unit_color);
}

/// A DragValue whose number reads right-aligned with a muted unit.
///
/// DragValue always centres its own text, so while it is not being typed
/// into it renders empty and the number is painted over it instead.
fn num_field(
    ui: &mut Ui,
    value: &mut f64,
    size: egui::Vec2,
    unit: &str,
    format: fn(f64) -> String,
    configure: impl FnOnce(DragValue) -> DragValue,
) -> egui::Response {
    num_field_inset(ui, value, size, NUM_INSET_PX, unit, format, configure)
}

/// `num_field` with its own gap between the right edge and the unit.
fn num_field_inset(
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
            // DragValue takes the next auto id, so this is the id it focuses under.
            let id = ui.next_auto_id();
            let typing = ui.is_enabled() && ui.memory(|m| m.has_focus(id));
            let drag = DragValue::new(value)
                .min_size(size)
                .custom_formatter(move |n, _| if typing { format(n) } else { String::new() })
                // Tolerate a typed unit: keep only the number's characters.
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

/// How one mouse-wheel notch changes a field.
#[derive(Clone, Copy)]
enum Wheel {
    /// Add `step` per notch, then round to `precision` (the field's display
    /// precision), so values never drift but big steps keep their offset.
    Linear { step: f64, precision: f64 },
    /// Multiply by this ratio per notch, so every part of a log scale moves
    /// at the same perceived speed; rounded to 0.1.
    Ratio(f64),
}

impl Wheel {
    /// Frequency: 1% a notch, ~10% with Shift, ~0.2% with Alt (as the keys).
    const FREQ: [Wheel; 3] = [Wheel::Ratio(1.01), Wheel::Ratio(1.10), Wheel::Ratio(1.002)];
    /// Gain: 0.1 dB a notch, 1 dB with Shift. Already at display precision,
    /// so Alt keeps the normal step.
    const GAIN: [Wheel; 3] = [Wheel::gain(0.1), Wheel::gain(1.0), Wheel::gain(0.1)];
    /// Q: 0.5 a notch, 2 with Shift, 0.01 with Alt.
    const Q: [Wheel; 3] = [Wheel::q(0.5), Wheel::q(2.0), Wheel::q(0.01)];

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

/// Adjust `value` with the mouse wheel while `response` is hovered: wheel up
/// (or right) raises it, Shift takes coarse steps and Alt fine ones, like the
/// keyboard. Over the field the wheel adjusts it instead of scrolling the table.
fn wheel_adjust(ui: &Ui, response: &mut egui::Response, value: &mut f64, steps: [Wheel; 3], range: RangeInclusive<f64>) {
    if !response.hovered() || !ui.is_enabled() {
        return;
    }
    // Trackpads report points, not notches: accumulate until a notch's worth.
    const POINTS_PER_NOTCH: f32 = 50.0;
    let (notches, mods) = ui.input_mut(|i| {
        let mut lines = 0.0;
        for event in &i.events {
            if let egui::Event::MouseWheel { unit, delta, .. } = event {
                // Shift+wheel arrives as horizontal scrolling on some systems.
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
    let step = steps[if mods.shift { 1 } else if mods.alt { 2 } else { 0 }];
    let next = step.apply(*value, whole as f64).clamp(*range.start(), *range.end());
    if next != *value {
        *value = next;
        response.mark_changed();
    }
}

/// A tooltip: bold title, its shortcut key (if any), and one dim line.
fn tip<'a>(title: &'a str, key: &'a str, body: &'a str) -> impl FnOnce(&mut Ui) + 'a {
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

/// A tooltip for a main menu item, enabled or not: beside the menu, so it
/// never covers the neighbouring items.
fn menu_tip(item: &egui::Response, contents: impl FnOnce(&mut Ui)) {
    let mut tooltip = if item.enabled() { egui::Tooltip::for_enabled(item) } else { egui::Tooltip::for_disabled(item) };
    tooltip.popup = tooltip.popup.align(egui::RectAlign::LEFT_START);
    tooltip.gap(12.0).show(contents);
}

/// The keyboard reference popover; shortcuts stay live while it is open.
fn shortcuts_popup_id() -> egui::Id {
    egui::Id::unique("otis-shortcuts")
}

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Otis")
            .with_app_id("otis")
            // Otis paints its own frame; see `chrome`.
            .with_decorations(false)
            .with_inner_size([1180.0, 720.0])
            .with_min_inner_size([1120.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native("otis", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
}

#[derive(Clone, Copy, PartialEq)]
enum RestartAction {
    Apply,
    Disable,
    /// Restart the services only; the config file is left alone.
    Restart,
}

/// A switch that discards the workspace, held back while it has unsaved edits.
enum Pending {
    Device(String),
    Preset(Option<String>),
    /// Not a switch: Apply, waiting for the workspace to be given a name.
    Apply,
}

enum Modal {
    ConfirmRestart { action: RestartAction, dont_show_again: bool },
    Unsaved(Pending),
    UnsavedApply,
    SaveAs { name: String, then: Option<Pending> },
    Preferences,
    Error(String),
}

struct App {
    chrome: Chrome,
    pw: pw::Handle,
    graph: Graph,
    /// Writer for the audio thread's parameters; replaced per preview stream.
    params_tx: Option<triple_buffer::Input<PreviewParams>>,
    last_params: Option<PreviewParams>,
    last_preview_cmd: (Option<String>, bool),
    pause_at: Option<Instant>,

    config: Config,
    devices: Devices,
    presets: Vec<String>,
    daemon_enabled: bool,
    active_units: Vec<String>,
    /// Whether the generated config is on disk. Cached so that no frame does
    /// I/O: refreshed after each restart and when the main menu opens.
    config_exists: bool,

    /// Selected hardware sink (`node.name`).
    device: Option<String>,
    preset: Option<String>,
    workspace: Workspace,
    /// Serialized form of the preset as last loaded or saved.
    saved: String,

    selected: Option<usize>,
    cursor_hz: f64,
    plot: graph::State,
    /// The band row under the pointer last frame, echoed on the graph.
    hovered_row: Option<usize>,
    /// Last frame's sweep strip height, used to bound the graph's resize.
    sweep_h: f32,
    sweep: bool,
    bypass: bool,
    level_db: f32,

    committed: Workspace,
    last_seen: Workspace,
    last_change: Instant,
    undo: Vec<Workspace>,
    redo: Vec<Workspace>,

    modal: Option<Modal>,
    restart_rx: Option<Receiver<Result<(), String>>>,
    /// Active restart action and whether it enables (true) or disables (false) EQ.
    restarting: Option<(RestartAction, bool)>,
    restart_at: Option<Instant>,
    flash: Option<(&'static str, Instant)>,
    /// Make Otis EQ the default sink once the applied node shows up.
    want_default: bool,
    import_rx: Option<Receiver<Option<PathBuf>>>,
    /// Delivers an error if the file manager could not be opened.
    folder_rx: Option<Receiver<String>>,
    drop_focus: bool,
    _lock: system::GuiLock,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        logo::install(ctx);
        let repaint = ctx.clone();
        let state = State::load().unwrap_or_default();
        let mut app = App {
            chrome: Chrome::default(),
            pw: pw::Handle::spawn(move || repaint.request_repaint()),
            graph: Graph::default(),
            params_tx: None,
            last_params: None,
            last_preview_cmd: (None, false),
            pause_at: None,
            config: Config::load(),
            devices: Devices::load(),
            presets: store::list_presets(),
            daemon_enabled: system::daemon_enabled(),
            active_units: system::active_units(),
            config_exists: pwconf::exists(),
            device: state.device,
            preset: None,
            workspace: Workspace::default(),
            saved: String::new(),
            selected: None,
            cursor_hz: 1000.0,
            plot: graph::State::default(),
            hovered_row: None,
            sweep_h: 48.0,
            sweep: false,
            bypass: false,
            level_db: dsp::LEVEL_DEFAULT_DB,
            committed: Workspace::default(),
            last_seen: Workspace::default(),
            last_change: Instant::now(),
            undo: Vec::new(),
            redo: Vec::new(),
            modal: None,
            restart_rx: None,
            restarting: None,
            restart_at: None,
            flash: None,
            want_default: false,
            import_rx: None,
            folder_rx: None,
            drop_focus: false,
            _lock: system::GuiLock::acquire(),
        };
        // Restore the last workspace on top of the preset it was based on,
        // so unsaved edits come back still marked as unsaved.
        app.load(state.preset);
        app.workspace = state.workspace;
        app.reset_history();
        app
    }

    // --- Workspace, presets, history ------------------------------------------

    fn dirty(&self) -> bool {
        preset::serialize(&self.workspace) != self.saved
    }

    /// False for the pristine "None" preset, which means "no EQ at all".
    fn wants_eq(&self) -> bool {
        self.preset.is_some() || self.dirty()
    }

    fn wanted_hash(&self) -> Option<String> {
        let device = self.device.as_deref()?;
        self.wants_eq().then(|| pwconf::config_hash(&self.workspace, device))
    }

    fn reset_history(&mut self) {
        self.workspace.normalize();
        self.committed = self.workspace.clone();
        self.last_seen = self.workspace.clone();
        self.undo.clear();
        self.redo.clear();
        self.selected = None;
    }

    fn load(&mut self, name: Option<String>) {
        let loaded = name.as_deref().and_then(store::load_preset);
        self.preset = name.filter(|_| loaded.is_some());
        self.workspace = loaded.unwrap_or_default();
        self.saved = preset::serialize(&self.workspace);
        self.reset_history();
    }

    fn save_as(&mut self, name: &str) -> bool {
        self.workspace.normalize();
        if let Err(e) = store::save_preset(name, &self.workspace) {
            self.modal = Some(Modal::Error(format!("Could not save preset \"{name}\": {e}")));
            return false;
        }
        self.saved = preset::serialize(&self.workspace);
        self.preset = Some(name.to_string());
        self.presets = store::list_presets();
        true
    }

    /// Save to the current preset, or ask for a name if there is none.
    fn save(&mut self, then: Option<Pending>) {
        match self.preset.clone() {
            Some(name) => {
                if self.save_as(&name) && let Some(pending) = then {
                    self.switch(pending);
                }
            }
            None => self.modal = Some(Modal::SaveAs { name: String::new(), then }),
        }
    }

    /// Switch device or preset, asking first if that would lose edits.
    fn request(&mut self, pending: Pending) {
        let replaces_workspace = match &pending {
            Pending::Device(name) => self.devices.devices.contains_key(name),
            Pending::Preset(_) => true,
            Pending::Apply => false,
        };
        if replaces_workspace && self.dirty() {
            self.modal = Some(Modal::Unsaved(pending));
        } else {
            self.switch(pending);
        }
    }

    fn switch(&mut self, pending: Pending) {
        match pending {
            Pending::Device(name) => {
                // A known device brings its assigned preset; a new one keeps
                // whatever is in the workspace.
                if self.devices.devices.contains_key(&name) {
                    self.load(self.devices.preset_of(&name).map(str::to_string));
                }
                self.device = Some(name);
            }
            Pending::Preset(name) => self.load(name),
            Pending::Apply => self.request_restart(RestartAction::Apply),
        }
    }

    fn import(&mut self, path: PathBuf) {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => return self.modal = Some(Modal::Error(format!("Could not read {}: {e}", path.display()))),
        };
        let mut imported = preset::parse_raw(&text);
        if imported.bands.len() > MAX_BANDS {
            return self.modal = Some(Modal::Error(format!(
                "{} has {} filters, but Otis holds at most {MAX_BANDS} bands.\n\n\
                 Remove some filters from the file, then import it again.",
                path.display(),
                imported.bands.len()
            )));
        }
        imported.normalize();
        if imported.bands.is_empty() {
            return self.modal = Some(Modal::Error(format!(
                "No EQ filters found in {}.\n\nOtis imports Equalizer APO text, as exported by AutoEQ and \
                 Squiglink: one filter per line, like\n\nFilter 1: ON PK Fc 1000 Hz Gain -3.0 dB Q 1.41",
                path.display()
            )));
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported");
        let name = store::unique_preset_name(stem);
        match store::save_preset(&name, &imported) {
            Ok(()) => {
                self.presets = store::list_presets();
                self.request(Pending::Preset(Some(name)));
            }
            Err(e) => self.modal = Some(Modal::Error(format!("Could not import preset: {e}"))),
        }
    }

    fn commit(&mut self) {
        if self.workspace != self.committed {
            self.undo.push(std::mem::replace(&mut self.committed, self.workspace.clone()));
            if self.undo.len() > UNDO_STEPS {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    fn step_history(&mut self, back: bool) {
        self.commit();
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(workspace) = from.pop() {
            to.push(std::mem::replace(&mut self.committed, workspace.clone()));
            self.last_seen = workspace.clone();
            self.workspace = workspace;
            self.selected = self.selected.filter(|&i| i < self.workspace.bands.len());
        }
    }

    /// Normalise the workspace and fold finished edits into the undo stack.
    fn track_history(&mut self, ctx: &egui::Context) {
        self.workspace.normalize();
        if self.workspace == self.committed {
            return;
        }
        if self.workspace != self.last_seen {
            self.last_seen = self.workspace.clone();
            self.last_change = Instant::now();
        }
        let editing = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input();
        if !editing && self.last_change.elapsed() >= UNDO_SETTLE {
            self.commit();
        } else {
            ctx.request_repaint_after(UNDO_SETTLE / 2);
        }
    }

    // --- Band operations --------------------------------------------------------

    /// Select a band and snap the cursor to it (a double-click on its node or row).
    fn snap_to(&mut self, index: usize) {
        if let Some(band) = self.workspace.bands.get(index) {
            self.selected = Some(index);
            self.cursor_hz = band.freq;
        }
    }

    /// Select a band. The cursor stays put; a double-click snaps it (`snap_to`).
    fn select(&mut self, index: usize) {
        if index < self.workspace.bands.len() {
            self.selected = Some(index);
        }
    }

    fn add_band(&mut self) {
        if self.workspace.bands.len() < MAX_BANDS {
            self.workspace.bands.push(Band::peak(self.cursor_hz));
            self.select(self.workspace.bands.len() - 1);
        }
    }

    fn delete_band(&mut self, index: usize) {
        if index < self.workspace.bands.len() {
            self.workspace.bands.remove(index);
            self.selected = match self.selected {
                Some(s) if s == index => None,
                Some(s) if s > index => Some(s - 1),
                other => other,
            };
        }
    }

    fn sort_bands(&mut self) {
        let selected = self.selected.map(|i| self.workspace.bands[i]);
        self.workspace.bands.sort_by(|a, b| a.freq.total_cmp(&b.freq));
        self.selected = selected.and_then(|band| self.workspace.bands.iter().position(|b| *b == band));
    }

    fn cycle_band(&mut self, backwards: bool) {
        let count = self.workspace.bands.len();
        if count == 0 {
            return;
        }
        let next = match (self.selected, backwards) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(i), false) => (i + 1) % count,
            (Some(i), true) => (i + count - 1) % count,
        };
        self.select(next);
    }

    // --- Keyboard ---------------------------------------------------------------

    fn keyboard(&mut self, ctx: &egui::Context) {
        // Focus guard: typing into a field never triggers single-key shortcuts.
        let popup_open = egui::Popup::is_any_open(ctx) && !egui::Popup::is_id_open(ctx, shortcuts_popup_id());
        if self.modal.is_some() || ctx.egui_wants_keyboard_input() || popup_open {
            return;
        }
        let (keys, mods) = ctx.input(|i| {
            let keys: Vec<Key> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, .. } => Some(*key),
                    _ => None,
                })
                .collect();
            (keys, i.modifiers)
        });
        // Default / Shift (coarse) / Alt (fine) steps.
        let (freq_step, gain_step, q_step, level_step) = match (mods.shift, mods.alt) {
            (true, _) => (1.10, 2.0, 0.5, 6.0),
            (_, true) => (1.005, 0.1, 0.02, 1.0),
            _ => (1.02, 0.5, 0.1, 2.0),
        };

        for key in keys {
            if mods.command {
                if key == Key::Z {
                    self.step_history(!mods.shift);
                }
                continue;
            }
            match key {
                // Like their controls: Sweep needs a connected output, Bypass and Level a running sweep.
                Key::Space if self.device_online() => self.sweep = !self.sweep,
                Key::B if self.sweep => self.bypass = !self.bypass,
                // Shift+= arrives as Plus.
                Key::Minus | Key::Equals | Key::Plus if self.sweep => {
                    let delta = if key == Key::Minus { -level_step } else { level_step };
                    self.level_db = (self.level_db + delta).clamp(dsp::LEVEL_MIN_DB, dsp::LEVEL_CAP_DB);
                }
                Key::A => self.add_band(),
                Key::Tab => {
                    self.cycle_band(mods.shift);
                    self.drop_focus = true;
                }
                Key::H | Key::ArrowLeft | Key::L | Key::ArrowRight => {
                    let factor = if matches!(key, Key::H | Key::ArrowLeft) { 1.0 / freq_step } else { freq_step };
                    let freq = match self.selected {
                        Some(i) => &mut self.workspace.bands[i].freq,
                        None => &mut self.cursor_hz,
                    };
                    *freq = (*freq * factor).clamp(FREQ_MIN, FREQ_MAX);
                }
                _ => {
                    if let Some(digit) = (Key::Num1 as u8..=Key::Num9 as u8).position(|k| k == key as u8) {
                        self.select(digit);
                    } else if let Some(index) = self.selected {
                        self.band_key(key, index, gain_step, q_step);
                    } else {
                        match key {
                            Key::Enter => self.add_band(),
                            Key::Escape => self.sweep = false,
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    /// Band-Edit Mode keys.
    fn band_key(&mut self, key: Key, index: usize, gain_step: f64, q_step: f64) {
        let band = &mut self.workspace.bands[index];
        match key {
            Key::K | Key::ArrowUp if band.kind.has_gain() => band.gain += gain_step,
            Key::J | Key::ArrowDown if band.kind.has_gain() => band.gain -= gain_step,
            // Lower Q is a wider band.
            Key::OpenBracket => band.q -= q_step,
            Key::CloseBracket => band.q += q_step,
            Key::M => band.enabled = !band.enabled,
            Key::D | Key::Delete => self.delete_band(index),
            Key::Escape => self.selected = None,
            _ => {}
        }
    }

    // --- PipeWire ---------------------------------------------------------------

    fn device_online(&self) -> bool {
        self.device.as_deref().is_some_and(|d| self.graph.sink(d).is_some())
    }

    fn device_label(&self, name: &str) -> String {
        match (self.graph.sink(name), self.devices.devices.get(name)) {
            (Some(sink), _) => sink.description.clone(),
            (None, Some(device)) if !device.description.is_empty() => format!("{} (Offline)", device.description),
            _ => format!("{name} (Offline)"),
        }
    }

    /// Pull in everything that happened off the UI thread since last frame.
    fn sync(&mut self, ctx: &egui::Context) {
        self.graph = self.pw.graph();

        if self.device.is_none() && self.graph.settled {
            let live_target = self.graph.otis.as_ref().and_then(|o| o.target.clone());
            let default = self.graph.default_sink.clone().filter(|d| self.graph.sink(d).is_some());
            self.device = default.or(live_target).or_else(|| self.graph.sinks.first().map(|s| s.name.clone()));
        }
        // Keep the cached label of a mapped device fresh.
        if let Some(sink) = self.device.as_deref().and_then(|d| self.graph.sink(d))
            && let Some(known) = self.devices.devices.get_mut(&sink.name)
            && known.description != sink.description
        {
            known.description = sink.description.clone();
            let _ = self.devices.save();
        }

        if let Some(result) = self.restart_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.restart_rx = None;
            let outcome = self.restarting.take();
            self.active_units = system::active_units();
            self.config_exists = pwconf::exists();
            match result {
                Ok(()) => {
                    let msg = match outcome {
                        Some((RestartAction::Restart, _)) => "PipeWire restarted",
                        Some((_, true)) => "Applied to PipeWire",
                        _ => "EQ disabled",
                    };
                    self.flash = Some((msg, Instant::now()));
                }
                Err(e) if matches!(outcome, Some((RestartAction::Restart, _))) => {
                    self.modal = Some(Modal::Error(format!("PipeWire could not be restarted:\n\n{e}")));
                }
                Err(e) => {
                    self.want_default = false;
                    let done = if matches!(outcome, Some((_, true))) { "written" } else { "deleted" };
                    self.modal = Some(Modal::Error(format!(
                        "The config file was {done}, but PipeWire could not be restarted:\n\n{e}\n\n\
                         The change takes effect the next time PipeWire starts: log out and back in, or run\n\
                         systemctl --user restart pipewire wireplumber"
                    )));
                }
            }
        }
        if self.want_default
            && let Some(live) = &self.graph.otis
            && live.hash.is_some()
            && live.hash == self.wanted_hash()
        {
            if !self.graph.otis_is_default() {
                self.pw.set_default_sink(SINK_NAME);
            }
            self.want_default = false;
        }
        if self.restart_at.is_some_and(|t| t.elapsed() > RESTART_SETTLE) {
            self.restart_at = None;
            self.want_default = false;
        }

        if let Some(path) = self.import_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.import_rx = None;
            if let Some(path) = path {
                self.import(path);
            }
        }
        if let Some(error) = self.folder_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.folder_rx = None;
            self.modal = Some(Modal::Error(error));
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped {
            self.import(path);
        }
    }

    /// Publish the audio parameters and keep the preview stream in step.
    fn drive_preview(&mut self, ctx: &egui::Context) {
        let online = self.device_online();
        if !online {
            self.sweep = false;
        }
        if let Some(input) = self.pw.take_input() {
            self.params_tx = Some(input);
            self.last_params = None;
        }

        let mut params = PreviewParams {
            playing: self.sweep,
            bypass: self.bypass,
            freq: self.cursor_hz,
            level: dsp::db_to_lin(self.level_db.min(dsp::LEVEL_CAP_DB) as f64),
            preamp: dsp::db_to_lin(self.workspace.preamp_db()),
            bands: self.workspace.bands.len(),
            ..Default::default()
        };
        // Disabled bands keep their slot as a pass-through so toggling one
        // never shuffles filter state between the others.
        for (slot, band) in params.coeffs.iter_mut().zip(&self.workspace.bands) {
            if band.enabled {
                *slot = dsp::band_coeffs(band);
            }
        }
        if self.last_params != Some(params)
            && let Some(tx) = &mut self.params_tx
        {
            tx.write(params);
            self.last_params = Some(params);
        }

        // The stream runs while sweeping, plus a moment after Sweep Off so
        // the fade-out is actually heard before the node is paused.
        let was_on = self.last_preview_cmd.1;
        if self.sweep {
            self.pause_at = None;
        } else if was_on && self.pause_at.is_none() {
            self.pause_at = Some(Instant::now() + PAUSE_DELAY);
        }
        let fading = self.pause_at.is_some_and(|t| Instant::now() < t);
        if fading {
            ctx.request_repaint_after(PAUSE_DELAY / 3);
        } else if !self.sweep {
            // Every sweep starts through the EQ. Not before the fade-out is
            // over, or its last moment would switch back audibly.
            self.bypass = false;
        }
        let cmd = (self.device.clone().filter(|_| online), self.sweep || fading);
        if cmd != self.last_preview_cmd {
            self.pw.preview(cmd.0.clone(), cmd.1);
            self.last_preview_cmd = cmd;
        }
    }

    fn request_restart(&mut self, action: RestartAction) {
        // What is live always belongs to a named preset, so the device
        // mapping (and with it the daemon) knows what this output uses.
        if action == RestartAction::Apply && self.wants_eq() {
            if self.preset.is_none() {
                self.modal = Some(Modal::SaveAs { name: String::new(), then: Some(Pending::Apply) });
                return;
            }
            if self.dirty() {
                self.modal = Some(Modal::UnsavedApply);
                return;
            }
        }
        self.proceed_restart(action);
    }

    fn proceed_restart(&mut self, action: RestartAction) {
        if *self.skip_warning(action) {
            self.restart(action);
        } else {
            self.modal = Some(Modal::ConfirmRestart { action, dont_show_again: false });
        }
    }

    /// Whether `action` goes ahead without its confirmation. A bare restart
    /// has its own flag: it is a different decision from Apply and Disable.
    fn skip_warning(&mut self, action: RestartAction) -> &mut bool {
        match action {
            RestartAction::Restart => &mut self.config.skip_pw_restart_warning,
            _ => &mut self.config.skip_restart_warning,
        }
    }

    /// Write or delete the drop-in, then restart PipeWire in the background.
    fn restart(&mut self, action: RestartAction) {
        if action == RestartAction::Restart {
            return self.spawn_restart(action, false);
        }
        let enable = action == RestartAction::Apply && self.wants_eq();
        let description = self.device.as_deref().and_then(|d| self.graph.sink(d)).map(|s| s.description.clone());
        let result = match (&self.device, enable) {
            (Some(device), true) if description.is_some() => {
                self.workspace.normalize();
                pwconf::write(&self.workspace, device).map_err(|e| {
                    format!("Could not write the PipeWire config {}: {e}", store::display(&store::pipewire_conf()))
                })
            }
            (_, true) => Err("The selected output is not connected. The EQ is pinned to one specific device, \
                              so plug it in, or pick a connected output, before using \"Apply to PipeWire\"."
                .into()),
            (_, false) => pwconf::delete().map_err(|e| {
                format!("Could not delete the PipeWire config {}: {e}", store::display(&store::pipewire_conf()))
            }),
        };
        if let Err(e) = result {
            return self.modal = Some(Modal::Error(e));
        }
        // Remember what this device now uses; the daemon reads this mapping.
        if let Some(device) = &self.device {
            let preset = self.preset.clone().filter(|_| enable);
            self.devices.assign(device, description.as_deref().unwrap_or_default(), preset);
            let _ = self.devices.save();
        }
        self.save_state();
        self.spawn_restart(action, enable);
    }

    fn spawn_restart(&mut self, action: RestartAction, enable: bool) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || tx.send(system::restart_pipewire()));
        self.restart_rx = Some(rx);
        self.restarting = Some((action, enable));
        self.restart_at = Some(Instant::now());
        self.flash = None;
        self.want_default = enable;
    }

    /// Show `pipewire.conf.d` in the file manager, creating it if needed.
    fn open_config_folder(&mut self, ctx: &egui::Context) {
        let conf = store::pipewire_conf();
        let Some(dir) = conf.parent().map(PathBuf::from) else { return };
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Err(e) = system::open_folder(&dir) {
                let _ = tx.send(format!("Could not open {}: {e}", store::display(&dir)));
                ctx.request_repaint();
            }
        });
        self.folder_rx = Some(rx);
    }

    fn save_state(&self) {
        let state = State { device: self.device.clone(), preset: self.preset.clone(), workspace: self.workspace.clone() };
        if let Err(e) = state.save() {
            eprintln!("otis: could not save state: {e}");
        }
    }

    // --- Zone 1: routing & action bar -------------------------------------------

    fn top_bar(&mut self, ui: &mut Ui) {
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
                let apply = widgets::raised(ui, !busy, apply).on_hover_ui(|ui| Self::restart_tip(ui, RestartAction::Apply));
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
                    Self::restart_tip(ui, RestartAction::Disable);
                } else {
                    ui.label("No active Otis config in PipeWire.");
                }
            });
            if disable.clicked() {
                self.request_restart(RestartAction::Disable);
            }
            let restart = ui.add_enabled(!busy, Button::new(widgets::label("Restart PipeWire…", !busy)));
            menu_tip(&restart, |ui| Self::restart_tip(ui, RestartAction::Restart));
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
            if self.active_units.is_empty() {
                ui.label(RichText::new("no PipeWire user services found").size(11.5).color(theme::DANGER));
            } else {
                let units: Vec<_> = self.active_units.iter().map(|u| u.trim_end_matches(".service")).collect();
                ui.label(mono(units.join(", ")));
            }
        });
    }

    /// Static tooltip for Apply / Disable / Restart: what the button does to the system.
    fn restart_tip(ui: &mut Ui, action: RestartAction) {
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
                ui.label(mono("~/.config/pipewire/pipewire.conf.d/99-otis-eq.conf"));
                ui.end_row();
            }
            ui.label(RichText::new("Restarts").color(theme::TEXT_DIM));
            ui.label(mono("pipewire, wireplumber, pipewire-pulse"));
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
                save_as = ui
                    .button("Save As…")
                    .on_hover_text("Save under a new name.")
                    .clicked();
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
                    if widgets::choice(ui, self.device.as_deref() == Some(&sink.name), RichText::new(&sink.description)).clicked() {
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

    /// A PipeWire that is unreachable or too old makes Otis useless; say so.
    fn pipewire_problem(&self) -> Option<String> {
        match self.graph.conn {
            pw::Conn::Unavailable => Some(
                "Cannot connect to PipeWire. Is it running? Check with: systemctl --user status pipewire".into(),
            ),
            pw::Conn::Connected if !self.graph.version_ok() => Some(format!(
                "PipeWire {} is too old: Otis needs {}.{} or newer, whose filter-chain provides the param_eq \
                 node the generated config relies on.",
                self.graph.version.as_deref().unwrap_or("?"),
                pw::MIN_VERSION.0,
                pw::MIN_VERSION.1,
            )),
            _ => None,
        }
    }

    /// App-level preferences, rarely touched: the body of their dialog.
    fn preferences(&mut self, ui: &mut Ui) {
        let mut daemon = self.daemon_enabled;
        let toggle = ui.checkbox(&mut daemon, "Run hot-swap daemon (otis.service)").on_hover_ui(tip(
            "Hot-swap daemon",
            "",
            "Re-applies each output's preset when devices change. Does no audio processing.",
        ));
        if toggle.changed() {
            match system::set_daemon_enabled(daemon) {
                Ok(()) => self.daemon_enabled = daemon,
                Err(e) => {
                    let verb = if daemon { "enable" } else { "disable" };
                    self.modal = Some(Modal::Error(format!("Could not {verb} the hot-swap daemon: {e}")));
                }
            }
        }
        let tray = ui.checkbox(&mut self.config.tray, "Show tray icon while the daemon runs").on_hover_text("Switch presets from the system tray.");
        if tray.changed() {
            let _ = self.config.save();
            system::reload_daemon();
        }
        ui.separator();
        let reset_hint = "Bring back the confirmation before \"Apply to PipeWire\", \"Disable EQ\" and \"Restart PipeWire\".";
        let can_reset = self.config.skip_restart_warning || self.config.skip_pw_restart_warning;
        let reset = widgets::raised(ui, can_reset, Button::new(widgets::label("Reset dismissed warnings", can_reset)))
            .on_hover_text(reset_hint)
            .on_disabled_hover_text(reset_hint);
        if reset.clicked() {
            self.config.skip_restart_warning = false;
            self.config.skip_pw_restart_warning = false;
            let _ = self.config.save();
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
                widgets::fader(ui, &mut crossfeed.feed_db, FEED_MIN..=FEED_MAX, 10.0, 160.0).on_hover_ui(tip("Feed", "", FEED_TIP));
                num_field(ui, &mut crossfeed.feed_db, egui::vec2(76.0, 24.0), "dB", |n| format!("{n:.1}"), |d| {
                    d.range(FEED_MIN..=FEED_MAX).speed(0.05).fixed_decimals(1)
                })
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
                ui.label(RichText::new("Reference levels").strong());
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
                        ui.new_child(egui::UiBuilder::new().max_rect(cell).layout(Layout::left_to_right(Align::Center))).label(text);
                    }
                    if i != last {
                        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, theme::WELL_EDGE));
                    }
                }
            });
            ui.label(
                RichText::new("Applied in PipeWire only: not audible during the sweep preview.").size(11.0).color(theme::TEXT_DIM),
            );
        });
    }

    // --- Zone 3: sweep & preview strip ------------------------------------------

    fn sweep_strip(&mut self, ui: &mut Ui) {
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
            let mut field = num_field_inset(ui, &mut self.cursor_hz, size, 10.0, "Hz", format, |d| {
                d.range(FREQ_MIN..=FREQ_MAX).speed(speed)
            });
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

    /// Preamp: set once per preset, so it lives in the footer.
    fn preamp_group(&mut self, ui: &mut Ui) {
        let preamp = self.workspace.preamp_db();
        ui.label(RichText::new("Preamp").color(theme::TEXT_DIM))
            .on_hover_ui(tip("Preamp", "", "Lowers the overall level so boosts don't clip."));
        let size = egui::vec2(84.0, 24.0);
        if self.workspace.auto_preamp {
            // Read-only: a recessed well instead of a draggable field.
            let (rect, well) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().rect(rect, theme::RADIUS, theme::WELL, egui::Stroke::new(1.0, theme::WELL_EDGE), egui::StrokeKind::Inside);
            paint_number(ui, rect, NUM_INSET_PX, &format_db(preamp), "dB");
            well.on_hover_text("Overall level, applied ahead of the EQ bands. Auto is recommended.");
        } else {
            num_field(ui, &mut self.workspace.manual_preamp, size, "dB", format_db, |d| d.range(-30.0..=30.0).speed(0.1))
                .on_hover_text("Overall level, applied ahead of the EQ bands. Auto is recommended.");
        }
        let mut auto = self.workspace.auto_preamp;
        let toggle = ui.checkbox(&mut auto, "Auto").on_hover_ui(tip("Auto preamp", "", "Offsets the curve's highest peak, plus 0.2 dB, so nothing clips."));
        if toggle.changed() {
            // Start manual adjustment from the value that was in effect.
            self.workspace.manual_preamp = preamp;
            self.workspace.auto_preamp = auto;
        }
    }

    // --- Zone 4: band table -------------------------------------------------------

    fn band_table(&mut self, ui: &mut Ui) {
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
                let mut freq = num_field(&mut c, &mut band.freq, field(3), "Hz", |n| format!("{n:.1}"), |d| {
                    d.range(FREQ_MIN..=FREQ_MAX).speed(speed)
                });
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
                        let mut r = num_field(c, &mut band.gain, field(4), "dB", format_db, |d| d.range(-30.0..=30.0).speed(0.05));
                        if has_gain {
                            wheel_adjust(c, &mut r, &mut band.gain, Wheel::GAIN, -30.0..=30.0);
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
                if del_resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Delete (D) · Ctrl+Z undoes").clicked() {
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

    // --- Footer: preamp, crossfeed, transient feedback, shortcut reference ------

    fn footer_bar(&mut self, ui: &mut Ui) {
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

    /// The keyboard reference, in a popover so it never crowds the footer.
    /// Shortcuts stay live while it is open, so keys can be tried out.
    fn shortcuts(ui: &mut Ui) {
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

    // --- Zone 2: response graph ---------------------------------------------------

    fn graph_view(&mut self, ui: &mut Ui) {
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

    // --- Dialogs ----------------------------------------------------------------

    fn show_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.modal.take() else { return };
        let mut close = false;
        let dialog = egui::Modal::new(egui::Id::unique("otis-modal")).frame(widgets::dialog_frame()).backdrop_color(theme::SCRIM);
        use widgets::Action::{Destructive, Primary, Secondary};
        let button = |ui: &mut Ui, text: &str| widgets::dialog_button(ui, Secondary, true, text).clicked();
        let none = |_: &mut Ui| {};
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
                        .on_hover_text("Re-enable with \"Reset dismissed warnings\" in Preferences.");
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
                    ui.label(widgets::note("Discarding cannot be undone. The EQ running in PipeWire is not affected either way."));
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
                    close = true;
                    let Modal::Unsaved(pending) = std::mem::replace(&mut modal, Modal::Error(String::new())) else {
                        unreachable!()
                    };
                    if save { self.save(Some(pending)) } else { self.switch(pending) }
                }
            }
            Modal::UnsavedApply => {
                let name = self.preset.clone().unwrap_or_else(|| "this preset".into());
                widgets::dialog_title(ui, &format!("Save changes to \"{name}\" first?"));
                widgets::dialog_body(ui, |ui| {
                    ui.label(widgets::body(
                        "\"Apply to PipeWire\" writes exactly what you see, saved or not. But Otis remembers this \
                         output by preset name, and the hot-swap daemon and tray reload the saved preset file.",
                    ));
                    ui.label(widgets::note(
                        "Without saving, the next device reconnect or tray switch will quietly revert to the saved version.",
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
                        "Every applied EQ belongs to a named preset, so Otis (and the hot-swap daemon) \
                         know which EQ this output uses."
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
        // An action above may have opened a follow-up dialog; keep that one.
        if !close && self.modal.is_none() {
            self.modal = Some(modal);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.sync(&ctx);
        self.keyboard(&ctx);

        // Clicking empty space anywhere deselects the band. Registered first,
        // so every widget added after it (rows, fields, the graph) sits on top
        // and keeps its own clicks; only background clicks fall through to it.
        let background = ui.interact(ui.max_rect(), egui::Id::unique("otis-background"), Sense::click());
        if background.clicked() {
            self.selected = None;
        }

        // Room for the title bar, which floats in its own layer (see below).
        egui::Panel::top("title").exact_size(chrome::TITLE_H).frame(egui::Frame::new()).show_separator_line(false).show(ui, |_| {});
        let frame = egui::Frame::new().fill(theme::WINDOW_BG).inner_margin(egui::Margin::symmetric(12, 8));
        egui::Panel::top("routing").frame(frame).show_separator_line(false).show(ui, |ui| {
            self.top_bar(ui);
            if let Some(problem) = self.pipewire_problem() {
                ui.label(RichText::new(problem).color(theme::DANGER));
            }
        });
        // Mirrors the routing bar at the top.
        let footer_frame = frame.inner_margin(egui::Margin::symmetric(12, FOOTER_PAD));
        egui::Panel::bottom("footer").frame(footer_frame).show_separator_line(false).show(ui, |ui| {
            self.footer_bar(ui);
        });
        // Graph and sweep strip share one resizable panel whose handle sits
        // just above the band table. The band table is the central panel, so
        // it alone absorbs window resizes, and its content never feeds back
        // into the graph's size (panels persist the size of their content).
        let graph_max = (ui.available_height() - MIN_BANDS_H).max(MIN_GRAPH_H + self.sweep_h);
        egui::Panel::top("graph")
            .frame(egui::Frame::new())
            .resizable(true)
            .default_size(420.0)
            .size_range((MIN_GRAPH_H + self.sweep_h)..=graph_max)
            .show_separator_line(false)
            .show(ui, |ui| {
                self.sweep_h = egui::Panel::bottom("sweep")
                    .frame(frame.inner_margin(egui::Margin { left: 12, top: 8, right: 12, bottom: 4 }))
                    .show_separator_line(false)
                    .show(ui, |ui| self.sweep_strip(ui))
                    .response
                    .rect
                    .height();
                egui::CentralPanel::default().frame(frame.inner_margin(egui::Margin::symmetric(12, 0))).show(ui, |ui| {
                    self.graph_view(ui);
                });
            });
        egui::CentralPanel::default()
            .frame(frame.inner_margin(egui::Margin { left: 12, top: 4, right: 12, bottom: 8 }))
            .show(ui, |ui| self.band_table(ui));

        self.show_modal(&ctx);
        self.chrome.title_bar(&ctx, self.modal.is_some());
        self.chrome.finish(&ctx);
        self.track_history(&ctx);
        self.drive_preview(&ctx);

        // Tab is ours (band cycling); do not let it leave a widget focused.
        if std::mem::take(&mut self.drop_focus) {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.chrome.filter_input(ctx, raw_input);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_state();
    }
}

#[cfg(test)]
mod tests {
    use super::Wheel;

    #[test]
    fn wheel_steps() {
        // Linear steps round to display precision, keeping their offset.
        assert_eq!(Wheel::gain(0.1).apply(2.96, 1.0), 3.1);
        assert!((Wheel::q(0.01).apply(0.70, -3.0) - 0.67).abs() < 1e-12);
        assert!((Wheel::q(0.5).apply(0.71, 1.0) - 1.21).abs() < 1e-12);
        // Ratios scale and round to 0.1 Hz.
        assert_eq!(Wheel::Ratio(1.01).apply(1000.0, 1.0), 1010.0);
        assert_eq!(Wheel::Ratio(1.01).apply(1000.0, -1.0), 990.1);
    }
}
