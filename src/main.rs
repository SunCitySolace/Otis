//! Otis: parametric EQ and manual headphone tuner for PipeWire.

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
Otis: parametric EQ and manual headphone tuner for PipeWire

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
