//! Otis: a by-ear headphone EQ that writes one PipeWire drop-in, then gets out of the way.
//!
//! Otis is a config generator, not a running DSP. The live EQ is PipeWire's own `param_eq`,
//! loaded from `~/.config/pipewire/pipewire.conf.d/99-otis-eq.conf`, so Otis can be closed
//! once that file is applied.
//!
//! Threads and data flow:
//! - UI thread (`app`): owns the `model::Workspace`. Apply renders it with `pwconf`, writes it
//!   through `store`, and restarts the user services with `system` on a helper thread.
//! - PipeWire thread (`pw`): publishes a `pw::Graph` snapshot of sinks and the live Otis node,
//!   and plays the sweep preview. The UI sends it `dsp::PreviewParams` through a lock-free
//!   triple buffer; the stream's real-time callback runs `dsp::Engine`.
//!
//! Comment tags, greppable across the tree:
//! - `COMPAT:` must match something outside Otis: PipeWire's `param_eq` maths or config
//!   syntax, Equalizer APO text, or files already on users' disks.
//! - `RT:` runs on the real-time audio thread: no allocation, locks or I/O.
//! - `INVARIANT:` a guarantee other code relies on.

mod app;
mod chrome;
mod dsp;
mod fields;
mod graph;
mod logo;
mod model;
mod preset;
mod pw;
mod pwconf;
mod store;
mod system;
mod theme;
mod widgets;

const HELP: &str = "\
Otis: parametric EQ and by-ear headphone tuner for PipeWire

Usage: otis [OPTIONS]

Options:
  -V, --version    Print version
  -h, --help       Print help
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    if let Some(unknown) = args.iter().find(|a| !["-V", "--version", "-h", "--help"].contains(&a.as_str())) {
        eprintln!("otis: unknown argument '{unknown}'\n\n{HELP}");
        std::process::exit(2);
    }
    if has("-h") || has("--help") {
        print!("{HELP}");
    } else if has("-V") || has("--version") {
        println!("otis {}", env!("CARGO_PKG_VERSION"));
    } else if let Err(e) = app::run() {
        eprintln!("otis: {e}");
        std::process::exit(1);
    }
}
