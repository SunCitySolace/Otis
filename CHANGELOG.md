# Changelog

All notable changes to Otis are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and Otis uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.9.4] - 2026-12-06

First public release.

### Added

- By-ear tuning: a sine sweep with adjustable level, and a bypass to compare
  against.
- Up to 32 bands: peak, low/high shelf and low/high pass.
- Auto preamp that keeps the curve below 0 dBFS.
- Optional crossfeed.
- Apply writes `~/.config/pipewire/pipewire.conf.d/99-otis-eq.conf`, a
  virtual **Otis EQ** sink pinned to the chosen output, processed by
  PipeWire's built-in `param_eq`. Otis does not need to keep running.
- Disable EQ, which removes the generated file.
- Presets stored as Equalizer APO text, so AutoEQ and Squiglink files import
  directly.
- Keyboard-first controls (`h` `j` `k` `l` / arrow keys, `a`, `Space`, `-`
  `=`, `b`) and undo history.
- AUR package.

[0.9.4]: https://github.com/SunCitySolace/Otis/releases/tag/v0.9.4
