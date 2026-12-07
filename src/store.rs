//! Otis's own files under `$XDG_CONFIG_HOME/otis`, and the atomic write used for every file
//! Otis owns, the PipeWire drop-in included.

use crate::model::Workspace;
use crate::preset;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn xdg(var: &str, fallback: &str) -> PathBuf {
    env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(fallback))
}

pub fn config_home() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

fn otis_dir() -> PathBuf {
    config_home().join("otis")
}

pub fn presets_dir() -> PathBuf {
    otis_dir().join("presets")
}

pub fn pipewire_conf() -> PathBuf {
    config_home().join("pipewire/pipewire.conf.d/99-otis-eq.conf")
}

/// `path` with the home directory shortened to `~`, for messages.
pub fn display(path: &Path) -> String {
    let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
    match path.strip_prefix(&home) {
        Ok(rest) if !home.as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}

/// Write-then-rename, with an fsync between, so neither a reader nor a crash ever sees a partial
/// file. PipeWire reads the drop-in at startup, so a truncated one would break the user's audio.
pub fn write_file(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let written = fs::File::create(&tmp)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&tmp, path));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// A file that does not parse is moved aside to `<name>.bak` and the default returned, so the
/// next save cannot silently destroy the user's settings.
fn load_toml<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = fs::read_to_string(path) else { return T::default() };
    toml::from_str(&text).unwrap_or_else(|e| {
        let mut backup = path.as_os_str().to_owned();
        backup.push(".bak");
        eprintln!("otis: could not parse {}, moved it to {}: {e}", display(path), display(Path::new(&backup)));
        let _ = fs::rename(path, &backup);
        T::default()
    })
}

fn save_toml<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = toml::to_string_pretty(value).map_err(io::Error::other)?;
    write_file(path, &text)
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Config {
    /// "Don't ask again" on the Apply / Disable confirmation.
    pub skip_restart_warning: bool,
    /// The same for a bare "Restart PipeWire…", which is a separate decision.
    pub skip_pw_restart_warning: bool,
}

impl Config {
    pub fn load() -> Self {
        load_toml(&otis_dir().join("config.toml"))
    }

    pub fn save(&self) -> io::Result<()> {
        save_toml(&otis_dir().join("config.toml"), self)
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
pub struct Device {
    /// Last seen `node.description`, so an unplugged output still has a readable name.
    pub description: String,
    /// The preset applied to this output; `None` means no EQ.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub preset: Option<String>,
}

/// Keyed by PipeWire `node.name`, which is stable across reboots; numeric ids are not.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
pub struct Devices {
    #[serde(default)]
    pub devices: BTreeMap<String, Device>,
}

impl Devices {
    pub fn load() -> Self {
        load_toml(&otis_dir().join("devices.toml"))
    }

    pub fn save(&self) -> io::Result<()> {
        save_toml(&otis_dir().join("devices.toml"), self)
    }

    pub fn preset_of(&self, node_name: &str) -> Option<&str> {
        self.devices.get(node_name)?.preset.as_deref()
    }

    pub fn assign(&mut self, node_name: &str, description: &str, preset: Option<String>) {
        let device = self.devices.entry(node_name.to_string()).or_default();
        if !description.is_empty() {
            device.description = description.to_string();
        }
        device.preset = preset;
    }
}

fn preset_path(name: &str) -> PathBuf {
    presets_dir().join(format!("{name}.txt"))
}

/// Make `name` safe as a file stem: no path separators, control characters or leading dots.
pub fn sanitize_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c == '/' || c.is_control() { '-' } else { c }).collect();
    cleaned.trim().trim_start_matches('.').to_string()
}

pub fn list_presets() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(presets_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_string()))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

pub fn load_preset(name: &str) -> Option<Workspace> {
    fs::read_to_string(preset_path(name)).ok().map(|text| preset::parse(&text))
}

pub fn save_preset(name: &str, ws: &Workspace) -> io::Result<()> {
    write_file(&preset_path(name), &preset::serialize(ws))
}

pub fn unique_preset_name(stem: &str) -> String {
    let base = Some(sanitize_name(stem)).filter(|s| !s.is_empty()).unwrap_or_else(|| "Imported".into());
    let taken = list_presets();
    (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|candidate| !taken.contains(candidate)).unwrap()
}

/// The last workspace, restored on launch: preset text plus two tag lines naming the device and
/// preset it belongs to, so unsaved edits come back still marked as unsaved.
#[derive(Default)]
pub struct State {
    pub device: Option<String>,
    pub preset: Option<String>,
    pub workspace: Workspace,
}

const STATE_DEVICE: &str = "# otis-device:";
const STATE_PRESET: &str = "# otis-preset:";

impl State {
    pub fn load() -> Option<Self> {
        Self::load_file("state.txt")
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_file("state.txt")
    }

    fn load_file(name: &str) -> Option<Self> {
        let text = fs::read_to_string(otis_dir().join(name)).ok()?;
        let tagged =
            |tag: &str| text.lines().find_map(|l| l.strip_prefix(tag)).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        Some(State { device: tagged(STATE_DEVICE), preset: tagged(STATE_PRESET), workspace: preset::parse(&text) })
    }

    fn save_file(&self, name: &str) -> io::Result<()> {
        let text = format!(
            "{STATE_DEVICE} {}\n{STATE_PRESET} {}\n{}",
            self.device.as_deref().unwrap_or(""),
            self.preset.as_deref().unwrap_or(""),
            preset::serialize(&self.workspace),
        );
        write_file(&otis_dir().join(name), &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_atomically_and_sets_aside_unparsable_toml() {
        let dir = env::temp_dir().join(format!("otis-store-test-{}", std::process::id()));
        let path = dir.join("nested/config.toml");
        write_file(&path, "skip_restart_warning = true\n").unwrap();
        assert!(!dir.join("nested/config.toml.tmp").exists());
        assert!(load_toml::<Config>(&path).skip_restart_warning);

        fs::write(&path, "skip_restart_warning = maybe\n").unwrap();
        assert!(load_toml::<Config>(&path) == Config::default());
        assert!(!path.exists());
        assert_eq!(fs::read_to_string(dir.join("nested/config.toml.bak")).unwrap(), "skip_restart_warning = maybe\n");
        fs::remove_dir_all(dir).unwrap();
    }
}
