//! systemd user-service control and desktop helpers.

use std::fs;
use std::path::Path;
use std::process::Command;

/// Units that may make up the user's PipeWire stack.
const CANDIDATE_UNITS: [&str; 4] =
    ["pipewire.service", "wireplumber.service", "pipewire-pulse.service", "pipewire-media-session.service"];

fn systemctl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| format!("could not run systemctl: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&output.stderr);
        Err(format!("systemctl --user {} failed: {}", args.join(" "), err.trim()))
    }
}

/// The candidate units that are currently active.
pub fn active_units() -> Vec<String> {
    // `is-active` prints one state per unit, in order, and exits non-zero
    // unless all are active, so read stdout regardless of the status.
    let output = Command::new("systemctl").args(["--user", "is-active"]).args(CANDIDATE_UNITS).output();
    let Ok(output) = output else { return Vec::new() };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .zip(CANDIDATE_UNITS)
        .filter(|(state, _)| state.trim() == "active")
        .map(|(_, unit)| unit.to_string())
        .collect()
}

/// Restart every active PipeWire unit in one batched call.
pub fn restart_pipewire() -> Result<(), String> {
    let units = active_units();
    if units.is_empty() {
        return Err("no active PipeWire user services found".into());
    }
    let mut args = vec!["restart"];
    args.extend(units.iter().map(String::as_str));
    systemctl(&args).map(drop)
}

/// Open `dir` in the desktop's file manager, creating it first if missing.
/// Blocks until `xdg-open` returns, so call it off the UI thread.
pub fn open_folder(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let status = Command::new("xdg-open").arg(dir).status().map_err(|e| format!("could not run xdg-open: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("xdg-open failed ({status})")) }
}
