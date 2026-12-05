//! The brand lockup: the head mark, painted as vectors, and the wordmark.

use crate::theme;
use eframe::egui::{
    self, Color32, FontFamily, FontId, Pos2, RichText, Sense, Stroke, Ui,
    epaint::{CubicBezierShape, PathShape},
    pos2, vec2,
};

/// The artwork's size, in the units of `assets/otis-head.svg`.
const ART: egui::Vec2 = vec2(587.188, 512.0);

/// Nunito ExtraBold (SIL OFL 1.1), cut down to the letters of "Otis".
const WORDMARK: &[u8] = include_bytes!("../assets/otis-wordmark.ttf");
const WORDMARK_FAMILY: &str = "otis-wordmark";

/// Register the wordmark's font; call once, before the first frame.
pub fn install(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    ctx.add_font(FontInsert::new(
        WORDMARK_FAMILY,
        egui::FontData::from_static(WORDMARK),
        vec![InsertFontFamily { family: FontFamily::Name(WORDMARK_FAMILY.into()), priority: FontPriority::Highest }],
    ));
}

/// Mark and wordmark side by side, for the title bar.
pub fn lockup(ui: &mut Ui) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        mark(ui, 15.0, theme::TEXT);
        let font = FontId::new(14.0, FontFamily::Name(WORDMARK_FAMILY.into()));
        ui.add(egui::Label::new(RichText::new("Otis").font(font).color(theme::TEXT)).selectable(false));
    });
}

/// The head mark, `height` points tall, painted from the curves of
/// `assets/otis-head.svg`.
fn mark(ui: &mut Ui, height: f32, color: Color32) {
    let scale = height / ART.y;
    let (rect, _) = ui.allocate_exact_size(ART * scale, Sense::hover());
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * scale;
    let mirrored =
        |points: &[Pos2]| -> Vec<Pos2> { points.iter().map(|p| pos2(rect.left() + rect.right() - p.x, p.y)).collect() };
    // Appends a cubic curve from the last point.
    let curve = |points: &mut Vec<Pos2>, [x1, y1, x2, y2, x, y]: [f32; 6]| {
        let from = points[points.len() - 1];
        let cubic = [from, at(x1, y1), at(x2, y2), at(x, y)];
        let cubic = CubicBezierShape::from_points_stroke(cubic, false, Color32::TRANSPARENT, Stroke::NONE);
        points.extend((1..=16).map(|i| cubic.sample(i as f32 / 16.0)));
    };
    let painter = ui.painter();

    // Head: a ring, stroked along its centre line.
    let ring = (0..96).map(|i| {
        let (sin, cos) = (i as f32 / 96.0 * std::f32::consts::TAU).sin_cos();
        at(293.6 + 146.8 * cos, 314.2 + 163.8 * sin)
    });
    painter.add(PathShape::closed_line(ring.collect(), Stroke::new(74.0 * scale, color)));

    // Headband: the left half, then its mirror image back down.
    let mut band = vec![at(68.9, 220.2)];
    curve(&mut band, [88.6, 102.1, 178.1, 17.0, 293.6, 17.0]);
    let right = mirrored(&band);
    band.extend(right.into_iter().rev().skip(1));
    painter.add(PathShape::line(band, Stroke::new(34.0 * scale, color)));

    // Earcups. Their inner edge is slightly concave, which is fine here: the
    // fill fans out from the first point, and from the middle of the outer
    // edge every other point is in plain sight.
    let mut cup = vec![at(0.0, 302.5), at(0.0, 329.4)];
    curve(&mut cup, [0.0, 367.0, 30.4, 395.6, 73.4, 395.6]);
    cup.push(at(78.8, 395.6));
    curve(&mut cup, [91.3, 395.6, 98.5, 386.7, 94.9, 372.4]);
    curve(&mut cup, [85.9, 325.8, 87.7, 275.7, 103.8, 234.5]);
    curve(&mut cup, [111.0, 216.6, 96.7, 211.2, 73.4, 211.2]);
    curve(&mut cup, [30.4, 211.2, 0.0, 239.9, 0.0, 275.7]);
    painter.add(PathShape::convex_polygon(mirrored(&cup), color, Stroke::NONE));
    painter.add(PathShape::convex_polygon(cup, color, Stroke::NONE));
}
