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

## Tuning your headphones

1. **Pick your output.** Choose your headphones under **Output**. Each output
   remembers its own preset.
2. **Sweep.** Press **Sweep** (`Space`) to play a sine tone at the cursor.
   Drag the cursor across the graph (or use `h` / `l`) and listen for
   frequencies that jump out or drop away. Keep the level quiet but clear.
3. **Add a band.** Press `a` to drop a band at the cursor, then shape its
   type, gain and Q in the table. Scroll over any value to nudge it.
4. **Compare.** Toggle **Bypass** (`b`) to hear the same tone with and without
   your EQ. Repeat steps 2–4 until the sweep sounds even.
5. **Apply.** Press **Apply to PipeWire**. Otis writes the config, restarts
   PipeWire (audio drops out for a moment) and makes **Otis EQ** your default
   output. Close Otis; the EQ keeps running.

> [!NOTE]
> Only the sweep tone previews your edits. Music and other apps won't hear
> changes until you press **Apply**, and crossfeed is only audible once
> applied.

The generated file defines a virtual sink, **Otis EQ**, pinned to the output
you chose, so headphone EQ never leaks onto your speakers.

## Install

Otis needs Linux with systemd, **PipeWire 1.4+** and WirePlumber. Run it
natively: sandboxed formats such as Flatpak or Snap can't write PipeWire's
config or restart it.

### Arch Linux

    git clone --depth 1 https://github.com/SunCitySolace/Otis.git
    cd Otis/packaging/aur
    makepkg -sic

Once it's installed you can delete the clone `rm -rf Otis`

Uninstall Otis with `pacman -Rns otis`

<details>
<summary><b>Other distros (build from source, untested)</b></summary>

Otis should work on any modern distro that meets the requirements above, but
only Arch is tested. Building needs Rust 1.95+, `clang`, `pkg-config` and the
PipeWire development headers.

    cargo build --release --locked
    ./target/release/otis

To install it for your user, with a launcher entry and icon:

    install -Dm755 target/release/otis ~/.local/bin/otis
    install -Dm644 assets/otis.desktop ~/.local/share/applications/otis.desktop
    install -Dm644 assets/otis.svg ~/.local/share/icons/hicolor/scalable/apps/otis.svg

`~/.local/bin` must be on your `PATH`. To uninstall, choose **Disable EQ**,
then delete those three files.

</details>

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
