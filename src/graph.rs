//! The frequency-response canvas, painted directly with `egui::Painter`.
//!
//! Read-only apart from selecting bands and dragging the sweep cursor: bands are edited in the
//! table or from the keyboard, never by dragging here.

use crate::dsp;
use crate::model::{FREQ_MAX, FREQ_MIN, Workspace};
use crate::theme;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use eframe::epaint::Mesh;

const GRID_FREQS: [(f64, &str); 10] = [
    (20.0, "20"),
    (50.0, "50"),
    (100.0, "100"),
    (200.0, "200"),
    (500.0, "500"),
    (1000.0, "1k"),
    (2000.0, "2k"),
    (5000.0, "5k"),
    (10_000.0, "10k"),
    (20_000.0, "20k"),
];
const MIN_RANGE_DB: f64 = 12.0;
/// The selected band's own curve is stroked only where it departs this far from the baseline,
/// so it never hides the dashed preamp line.
const BAND_STROKE_MIN_DB: f64 = 0.05;
/// Click target around a node, much larger than the dot.
const HIT_RADIUS: f32 = 12.0;
const CURSOR_GRAB: f32 = 6.0;

const DOT_RADIUS: f32 = 2.9;
/// Dark ring behind each dot that breaks the curve around it.
const KNOCKOUT_RADIUS: f32 = 4.4;
const HOVER_LIFT_ACTIVE: f32 = 1.0;
const HOVER_LIFT_BYPASSED: f32 = 0.45;
const HOVER_SECS: f32 = 0.1;
const HOVER_HALO_RADIUS: f32 = 9.0;

/// A node's number sits diagonally off the dot, so the cursor line through it never covers it.
const NUMBER_OFFSET: Vec2 = vec2(5.0, 4.0);

const PING_PERIOD: f64 = 1.5;
const PING_MAX_RADIUS: f32 = 13.0;

pub struct View<'a> {
    pub workspace: &'a Workspace,
    pub selected: Option<usize>,
    pub linked_hover: Option<usize>,
    pub cursor_hz: f64,
    pub bypass: bool,
}

pub enum Event {
    SelectBand(usize),
    SnapToBand(usize),
    Deselect,
    MoveCursor(f64),
}

/// Caller-held state: the cursor drag, the hovered node (echoed by the band table), and sample
/// buffers reused across frames.
#[derive(Default)]
pub struct State {
    dragging: bool,
    pub hovered_node: Option<usize>,
    freqs: Vec<f64>,
    curve: Vec<f64>,
    points: Vec<Pos2>,
}

fn area_mesh(points: &[Pos2], base_y: f32, color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(points.len() * 2);
    mesh.reserve_triangles(points.len().saturating_sub(1) * 2);
    for (i, p) in points.iter().enumerate() {
        mesh.colored_vertex(*p, color);
        mesh.colored_vertex(pos2(p.x, base_y), color);
        if i > 0 {
            let n = (i * 2) as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    Shape::mesh(mesh)
}

pub fn halo(center: Pos2, inner: f32, outer: f32, color: Color32) -> Shape {
    const SEGMENTS: u32 = 32;
    let mut mesh = Mesh::default();
    for k in 0..SEGMENTS {
        let dir = Vec2::angled(k as f32 / SEGMENTS as f32 * std::f32::consts::TAU);
        mesh.colored_vertex(center + dir * inner, color);
        mesh.colored_vertex(center + dir * outer, Color32::TRANSPARENT);
        let (a, b) = (2 * k, 2 * ((k + 1) % SEGMENTS));
        mesh.add_triangle(a, a + 1, b);
        mesh.add_triangle(a + 1, b, b + 1);
    }
    Shape::mesh(mesh)
}

/// Picks one of the four diagonal spots for a node's number: away from the fill first, then the
/// side with more clearance from the curve, kept inside the plot.
fn number_rect(center: Pos2, size: Vec2, baseline: f32, curve: &[Pos2], plot: Rect) -> Rect {
    let rect_at = |right: bool, above: bool| {
        let (sx, sy) = (if right { 1.0 } else { -1.0 }, if above { -1.0 } else { 1.0 });
        let corner = center + vec2(sx * NUMBER_OFFSET.x, sy * NUMBER_OFFSET.y);
        let min = pos2(if right { corner.x } else { corner.x - size.x }, if above { corner.y - size.y } else { corner.y });
        Rect::from_min_size(min, size)
    };
    let clearance = |rect: Rect, above: bool| -> f32 {
        let span = curve.iter().filter(|p| p.x >= rect.left() && p.x <= rect.right());
        if above {
            span.map(|p| p.y - rect.bottom()).fold(f32::INFINITY, f32::min)
        } else {
            span.map(|p| rect.top() - p.y).fold(f32::INFINITY, f32::min)
        }
    };
    let prefer_above = center.y <= baseline;
    let mut best: Option<(f32, Rect)> = None;
    for above in [prefer_above, !prefer_above] {
        for right in [true, false] {
            let rect = rect_at(right, above);
            let mut score = clearance(rect, above).min(40.0);
            if above != prefer_above {
                score -= 20.0;
            }
            if !plot.contains_rect(rect) {
                score -= 100.0;
            }
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, rect));
            }
        }
    }
    let rect = best.map_or_else(|| rect_at(true, true), |(_, r)| r);
    let dx = (plot.left() - rect.left()).max(0.0) - (rect.right() - plot.right()).max(0.0);
    let dy = (plot.top() - rect.top()).max(0.0) - (rect.bottom() - plot.bottom()).max(0.0);
    rect.translate(vec2(dx, dy))
}

pub fn show(ui: &mut Ui, view: &View, state: &mut State) -> Option<Event> {
    let (outer, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(outer);
    let plot = Rect::from_min_max(outer.min + vec2(44.0, 14.0), outer.max - vec2(18.0, 26.0));
    if plot.width() < 40.0 || plot.height() < 40.0 {
        return None;
    }

    let bands = &view.workspace.bands;
    let preamp = view.workspace.preamp_db();
    let eq = dsp::Response::new(bands);
    let combined = |freq: f64| eq.db_at(freq) + preamp;

    let steps = plot.width().ceil().max(1.0) as usize;
    state.freqs.clear();
    state.freqs.extend((0..=steps).map(|i| FREQ_MIN * (FREQ_MAX / FREQ_MIN).powf(i as f64 / steps as f64)));
    state.curve.clear();
    state.curve.extend(state.freqs.iter().map(|&f| combined(f)));
    let (freqs, curve) = (&state.freqs, &state.curve);

    // ±12 dB, growing in 6 dB steps. Pass-filter skirts fall forever, so cuts widen the range only as
    // far as band gains and preamp account for.
    let cut_budget =
        preamp.abs() + bands.iter().filter(|b| b.enabled && b.kind.has_gain()).map(|b| (-b.gain).max(0.0)).sum::<f64>();
    let highest = curve.iter().copied().fold(0.0, f64::max);
    let lowest = curve.iter().copied().fold(0.0, f64::min);
    let extent = MIN_RANGE_DB.max(highest).max((-lowest).min(cut_budget));
    let range = ((extent / 6.0).ceil() * 6.0).min(60.0);

    let span = (FREQ_MAX / FREQ_MIN).ln();
    let x_of = |freq: f64| plot.left() + ((freq / FREQ_MIN).ln() / span) as f32 * plot.width();
    let y_of = |db: f64| plot.center().y - (db / range).clamp(-1.2, 1.2) as f32 * plot.height() / 2.0;
    let freq_at = |x: f32| {
        let t = ((x - plot.left()) / plot.width()).clamp(0.0, 1.0) as f64;
        FREQ_MIN * (span * t).exp()
    };

    state.points.clear();
    state.points.extend(freqs.iter().zip(curve).map(|(&f, &v)| pos2(x_of(f), y_of(v))));
    let points = &state.points;

    let centers: Vec<Pos2> =
        bands.iter().map(|band| pos2(x_of(band.freq), y_of(combined(band.freq)).clamp(plot.top(), plot.bottom()))).collect();
    let nearest_node = |pos: Pos2| -> Option<usize> {
        centers
            .iter()
            .enumerate()
            .filter_map(|(i, &c)| {
                let d = pos.distance(c);
                (d <= HIT_RADIUS).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    let hovered_node = (!state.dragging).then(|| response.hover_pos().and_then(nearest_node)).flatten();
    state.hovered_node = hovered_node;
    let hovered = hovered_node.or(view.linked_hover.filter(|_| !state.dragging));
    let pressed_at = response
        .is_pointer_button_down_on()
        .then(|| ui.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten()))
        .flatten();

    let cursor_x = x_of(view.cursor_hz);
    let readout = format!("{} · {:+.1} dB", format_hz(view.cursor_hz), combined(view.cursor_hz));
    let readout = painter.layout_no_wrap(readout, FontId::monospace(11.5), theme::ON_PRIMARY);
    let pill = Rect::from_center_size(pos2(cursor_x, plot.top() + 12.0), readout.size() + vec2(14.0, 6.0));
    let shift = (plot.left() - pill.left()).max(0.0) - (pill.right() - plot.right()).max(0.0);
    let pill = pill.translate(vec2(shift, 0.0));
    let on_cursor = |pos: Pos2| {
        pill.contains(pos) || ((pos.x - cursor_x).abs() <= CURSOR_GRAB && (plot.top()..=plot.bottom()).contains(&pos.y))
    };
    let hovering_cursor = !state.dragging && hovered_node.is_none() && response.hover_pos().is_some_and(on_cursor);

    // A press picks a node first, then the cursor; anything else deselects.
    let mut event = None;
    if let Some(pos) = pressed_at {
        if let Some(i) = nearest_node(pos) {
            event = Some(Event::SelectBand(i));
        } else if on_cursor(pos) {
            state.dragging = true;
        } else {
            event = Some(Event::Deselect);
        }
    }
    if response.double_clicked()
        && let Some(i) = response.interact_pointer_pos().and_then(nearest_node)
    {
        event = Some(Event::SnapToBand(i));
    }

    painter.rect_filled(plot, 0.0, theme::GRAPH_BG);
    for (freq, _) in GRID_FREQS {
        let color = match freq {
            100.0 | 1000.0 | 10_000.0 => theme::GRID_MAJOR,
            20.0 | 20_000.0 => continue,
            _ => theme::GRID_MINOR,
        };
        painter.vline(x_of(freq), plot.y_range(), Stroke::new(1.0, color));
    }
    let label_font = FontId::proportional(11.0);
    let db_step = if range <= 24.0 { 6.0 } else { 12.0 };
    let mut db = -range;
    while db <= range {
        if db != 0.0 && db.abs() < range {
            painter.hline(plot.x_range(), y_of(db), Stroke::new(1.0, theme::GRID_DB));
        }
        painter.text(
            pos2(plot.left() - 8.0, y_of(db)),
            Align2::RIGHT_CENTER,
            if db == 0.0 { "0".to_string() } else { format!("{db:+.0}") },
            label_font.clone(),
            theme::TEXT_DIM,
        );
        db += db_step;
    }
    painter.hline(plot.x_range(), y_of(0.0), Stroke::new(1.0, theme::GRID_ZERO));

    for (freq, label) in GRID_FREQS {
        painter.text(pos2(x_of(freq), plot.bottom() + 6.0), Align2::CENTER_TOP, label, label_font.clone(), theme::TEXT_DIM);
    }

    let clipped = painter.with_clip_rect(plot);
    let baseline = y_of(preamp);

    let zero_y = y_of(0.0);
    // With Auto off, anything above 0 dB clips: tint that zone, and the overshoot more strongly.
    if !view.workspace.auto_preamp && highest > 0.01 {
        clipped.rect_filled(Rect::from_min_max(plot.min, pos2(plot.right(), zero_y)), 0.0, theme::CLIP_ZONE);
        let over: Vec<Pos2> = points.iter().map(|p| pos2(p.x, p.y.min(zero_y))).collect();
        clipped.add(area_mesh(&over, zero_y, theme::CLIP_FILL));
        clipped.hline(plot.x_range(), zero_y, Stroke::new(1.0, theme::CLIP_LINE));
    }

    if !view.bypass {
        clipped.add(area_mesh(points, baseline, theme::CURVE_FILL));
    }

    if let Some(band) = view.selected.and_then(|i| bands.get(i)) {
        let own_coeffs = dsp::band_coeffs(band);
        let own_db: Vec<f64> = freqs.iter().map(|&f| own_coeffs.db_at(f, dsp::PREVIEW_RATE)).collect();
        let own: Vec<Pos2> = freqs.iter().zip(&own_db).map(|(&f, &db)| pos2(x_of(f), y_of(preamp + db))).collect();
        clipped.add(area_mesh(&own, baseline, theme::BAND_FILL));
        let mut run: Vec<Pos2> = Vec::new();
        for (p, db) in own.iter().zip(&own_db) {
            if db.abs() >= BAND_STROKE_MIN_DB {
                run.push(*p);
            } else if !run.is_empty() {
                clipped.line(std::mem::take(&mut run), Stroke::new(1.0, theme::BAND_LINE));
            }
        }
        if run.len() > 1 {
            clipped.line(run, Stroke::new(1.0, theme::BAND_LINE));
        }
    }

    if preamp.abs() > 0.05 && baseline >= plot.top() && baseline <= plot.bottom() {
        clipped.extend(Shape::dashed_line(
            &[pos2(plot.left(), baseline), pos2(plot.right(), baseline)],
            Stroke::new(1.0, theme::PREAMP_LINE),
            4.0,
            4.0,
        ));
    }

    if view.bypass {
        clipped.extend(Shape::dashed_line(points, Stroke::new(1.5, theme::CURVE_BYPASSED), 6.0, 5.0));
    } else {
        clipped.line(points.clone(), Stroke::new(6.0, theme::BLOOM_OUTER));
        clipped.line(points.clone(), Stroke::new(3.0, theme::BLOOM_INNER));
        clipped.line(points.clone(), Stroke::new(1.5, theme::CURVE));
    }

    painter.rect_stroke(plot, 0.0, Stroke::new(1.0, theme::PLOT_BORDER), StrokeKind::Inside);

    let mut order: Vec<usize> = (0..bands.len()).collect();
    order.sort_by_key(|&i| (view.selected == Some(i), hovered == Some(i)));
    let ctx = ui.ctx();
    let mut numbers: Vec<(usize, f32)> = Vec::new();
    for i in order {
        let center = centers[i];
        let base = if bands[i].enabled { theme::NODE_ACTIVE } else { theme::NODE_BYPASSED };
        let lift = if bands[i].enabled { HOVER_LIFT_ACTIVE } else { HOVER_LIFT_BYPASSED };
        let hover =
            ctx.animate_value_with_time(egui::Id::unique(("otis-node-hover", i)), (hovered == Some(i)) as u8 as f32, HOVER_SECS);

        if view.selected == Some(i) {
            let phase = (ui.input(|inp| inp.time) % PING_PERIOD / PING_PERIOD) as f32;
            let eased = 1.0 - (1.0 - phase).powi(3);
            let radius = KNOCKOUT_RADIUS + (PING_MAX_RADIUS - KNOCKOUT_RADIUS) * eased;
            let alpha = (theme::PING_ALPHA as f32 * (1.0 - phase)).round() as u8;
            painter.circle_stroke(center, radius, Stroke::new(1.0, Color32::from_white_alpha(alpha)));
        }
        if hover > 0.0 {
            let alpha = (theme::HOVER_HALO_ALPHA as f32 * hover).round() as u8;
            painter.add(halo(center, KNOCKOUT_RADIUS, HOVER_HALO_RADIUS, Color32::from_white_alpha(alpha)));
        }
        painter.circle_filled(center, KNOCKOUT_RADIUS, theme::GRAPH_BG);
        painter.circle_filled(center, DOT_RADIUS, base.lerp_to_gamma(Color32::WHITE, hover * lift));
        let shown = if view.selected == Some(i) { 1.0 } else { hover };
        if shown > 0.0 {
            numbers.push((i, shown));
        }
    }

    let number_font = FontId::proportional(10.5);
    for (i, fade) in numbers {
        let galley = painter.layout_no_wrap((i + 1).to_string(), number_font.clone(), Color32::PLACEHOLDER);
        let rect = number_rect(centers[i], galley.size(), baseline, points, plot);
        let color = if bands[i].enabled { theme::NODE_NUMBER } else { theme::NODE_NUMBER_BYPASSED };
        painter.galley(rect.min, galley, color.gamma_multiply(fade));
    }
    // The selection ping is the only continuous animation, so an idle window costs no CPU.
    if view.selected.is_some() {
        ctx.request_repaint();
    }

    painter.vline(cursor_x, plot.y_range(), Stroke::new(1.5, theme::CURSOR));
    painter.rect_filled(pill, pill.height() / 2.0, theme::CURSOR);
    painter.galley(pill.center() - readout.size() / 2.0, readout, Color32::PLACEHOLDER);

    if !response.is_pointer_button_down_on() {
        state.dragging = false;
    }
    if state.dragging
        && let Some(pos) = response.interact_pointer_pos()
    {
        event = Some(Event::MoveCursor(freq_at(pos.x)));
    }
    if state.dragging || hovering_cursor {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    } else if hovered_node.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    event
}

/// "6,420 Hz"; one decimal below 100 Hz.
pub fn format_hz(freq: f64) -> String {
    if freq < 100.0 {
        return format!("{freq:.1} Hz");
    }
    let whole = freq.round() as u64;
    if whole >= 1000 { format!("{},{:03} Hz", whole / 1000, whole % 1000) } else { format!("{whole} Hz") }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_frequencies() {
        assert_eq!(super::format_hz(6420.3), "6,420 Hz");
        assert_eq!(super::format_hz(20000.0), "20,000 Hz");
        assert_eq!(super::format_hz(440.0), "440 Hz");
        assert_eq!(super::format_hz(31.5), "31.5 Hz");
    }
}
