<p align="center">
  <img src="assets/otis.svg" width="128" alt="Otis icon">
</p>

<h1 align="center">Otis</h1>

<p align="center">
  A by-ear headphone EQ that writes a PipeWire config file, then gets out of the way.
</p>

<p align="center">
  <img src="assets/screenshot.png" alt="Otis main window: a frequency-response graph above a table of EQ bands">
</p>

---

Otis is a **dotfile generator**, not a DSP. You tune by ear, press **Apply**,
and Otis writes a single file:

    ~/.config/pipewire/pipewire.conf.d/99-otis-eq.conf

From then on PipeWire's built-in `param_eq` does all the processing. Close
Otis; your EQ stays. Choose **Disable EQ** from the menu (or delete the file
and restart PipeWire) and it's gone.

## Workflow

1. Play the sine sweep and listen for peaks or dips.
2. Add a band at the problem frequency and adjust it.
3. Compare against bypass.
4. **Apply to PipeWire**, then close Otis.

The generated file defines a virtual sink, **Otis EQ**, pinned to the output
you chose, so headphone EQ never leaks onto your speakers.

## Install

From the [AUR](https://aur.archlinux.org/packages/otis), with any AUR helper:

    yay -S otis

Otis needs Linux with systemd, **PipeWire 1.4+** and WirePlumber. Install it
as a native package: sandboxed formats such as Flatpak or Snap can't write
PipeWire's config or restart it.

## Build from source

Needs Rust 1.95+, `clang`, `pkg-config` and the PipeWire development headers.

    cargo build --release
    ./target/release/otis

Fine for development; for everyday use, install the package so the desktop
entry and icon are in place.

## Features

- Up to 32 bands: peak, shelf, low/high pass
- Auto preamp to keep the curve below 0 dBFS
- Optional crossfeed
- Keyboard-first: `h` `j` `k` `l` or the arrow keys to move and adjust,
  `a` to add a band, `Space` to sweep, `-` `=` for sweep level,
  `b` to bypass
- Presets are plain Equalizer APO text, so AutoEQ and Squiglink files import
  directly

## Files

| Path | Purpose |
|------|---------|
| `~/.config/pipewire/pipewire.conf.d/99-otis-eq.conf` | The generated EQ |
| `~/.config/otis/presets/` | Your presets |
| `~/.config/otis/` | Otis's own state and settings |

## License

[GPL-3.0-or-later](LICENSE.txt)
