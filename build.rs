//! Rasterizes `assets/otis.svg` into the window icon, so the SVG stays the only icon source.
//! Writes raw straight-alpha RGBA, `ICON_SIZE` pixels square, to `$OUT_DIR/icon.rgba`.

use resvg::{tiny_skia, usvg};

const ICON_SIZE: u32 = 128;

fn main() {
    println!("cargo::rerun-if-changed=assets/otis.svg");
    let svg = std::fs::read("assets/otis.svg").expect("read assets/otis.svg");
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default()).expect("parse assets/otis.svg");
    let mut pixmap = tiny_skia::Pixmap::new(ICON_SIZE, ICON_SIZE).unwrap();
    let scale = ICON_SIZE as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icon.rgba");
    std::fs::write(out, rgba).expect("write icon.rgba");
}
