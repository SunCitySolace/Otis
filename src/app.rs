//! The tuning GUI: one window, four stacked zones between a title bar and a slim footer.

use crate::chrome::{self, Chrome};
use crate::dsp::{self, PreviewParams};
use crate::graph;
use crate::model::{Band, FREQ_MAX, FREQ_MIN, MAX_BANDS, Workspace};
use crate::pw::{self, Graph};
use crate::pwconf::{self, SINK_NAME};
use crate::store::{self, Config, Devices, State};
use crate::{logo, preset, system, theme};
use eframe::egui::{self, Key, RichText, Sense, Ui};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

mod dialogs;
mod history;
mod panels;
mod shortcuts;
mod table;

use history::History;
use shortcuts::shortcuts_popup_id;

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

    history: History,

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
            history: History::new(&Workspace::default()),
            modal: None,
            restart_rx: None,
            restarting: None,
            restart_at: None,
            flash: None,
            want_default: false,
            import_rx: None,
            folder_rx: None,
            drop_focus: false,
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
        self.history.reset(&self.workspace);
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
                if self.save_as(&name)
                    && let Some(pending) = then
                {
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

    fn step_history(&mut self, back: bool) {
        if let Some(workspace) = self.history.step(&self.workspace, back) {
            self.workspace = workspace;
            self.selected = self.selected.filter(|&i| i < self.workspace.bands.len());
        }
    }

    /// Normalise the workspace and fold finished edits into the undo history.
    fn track_history(&mut self, ctx: &egui::Context) {
        self.workspace.normalize();
        let editing = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input();
        if self.history.track(&self.workspace, editing, Instant::now()) {
            ctx.request_repaint_after(history::SETTLE / 2);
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
        // mapping knows what this output uses.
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
                pwconf::write(&self.workspace, device)
                    .map_err(|e| format!("Could not write the PipeWire config {}: {e}", store::display(&store::pipewire_conf())))
            }
            (_, true) => Err("The selected output is not connected. The EQ is pinned to one specific device, \
                              so plug it in, or pick a connected output, before using \"Apply to PipeWire\"."
                .into()),
            (_, false) => pwconf::delete()
                .map_err(|e| format!("Could not delete the PipeWire config {}: {e}", store::display(&store::pipewire_conf()))),
        };
        if let Err(e) = result {
            return self.modal = Some(Modal::Error(e));
        }
        // Remember what this device now uses.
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

    /// A PipeWire that is unreachable or too old makes Otis useless; say so.
    fn pipewire_problem(&self) -> Option<String> {
        match self.graph.conn {
            pw::Conn::Unavailable => {
                Some("Cannot connect to PipeWire. Is it running? Check with: systemctl --user status pipewire".into())
            }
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
        egui::Panel::top("title")
            .exact_size(chrome::TITLE_H)
            .frame(egui::Frame::new())
            .show_separator_line(false)
            .show(ui, |_| {});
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
