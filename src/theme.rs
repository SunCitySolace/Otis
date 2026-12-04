//! Colours and egui style for the single Otis window.
//!
//! Neutral deep-dark grays and crisp white chrome, with Hi-Res Gold (#E2B857)
//! reserved solely for the sweep cursor and LED green/red for active "On" and bypass states.

use eframe::egui::{self, Color32, CornerRadius, Stroke, vec2};

pub const WINDOW_BG: Color32 = Color32::from_rgb(0x12, 0x12, 0x14);
pub const GRAPH_BG: Color32 = Color32::from_rgb(0x0a, 0x0a, 0x0a);
pub const SURFACE: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1e);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0x25, 0x25, 0x29);
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(0x2f, 0x2f, 0x35);
pub const HAIRLINE: Color32 = Color32::from_rgb(0x28, 0x28, 0x2d);
pub const ZERO_LINE: Color32 = Color32::from_rgb(0x3f, 0x3f, 0x47);
pub const TEXT: Color32 = Color32::from_rgb(0xed, 0xed, 0xf0);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8c, 0x8c, 0x96);
pub const ACCENT: Color32 = Color32::from_rgb(0xe4, 0xe4, 0xe8);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x12, 0x12, 0x14);
/// The logo's own cream, reserved for the brand lockup.
pub const BRAND: Color32 = Color32::from_rgb(0xf8, 0xf0, 0xdf);
/// Hi-Res Gold, reserved strictly for the graph sweep/frequency cursor.
pub const CURSOR: Color32 = Color32::from_rgb(0xe2, 0xb8, 0x57);
/// Hardware LED green for active "On" indicators (Crossfeed, Sweep On).
pub const LED_GREEN: Color32 = Color32::from_rgb(0x3f, 0xd8, 0x72);
pub const LED_GLOW: Color32 = Color32::from_rgba_premultiplied(0x10, 0x36, 0x1c, 0x40);
/// Red LED for the Bypassing indicator.
pub const LED_RED: Color32 = Color32::from_rgb(0xf0, 0x4a, 0x44);
pub const LED_RED_GLOW: Color32 = Color32::from_rgba_premultiplied(0x3a, 0x10, 0x0f, 0x40);
pub const WARN: Color32 = Color32::from_rgb(0xe5, 0x85, 0x3a);
pub const DANGER: Color32 = Color32::from_rgb(0xe8, 0x62, 0x5c);
pub const CURVE_BYPASSED: Color32 = Color32::from_rgb(0x5a, 0x5a, 0x63);
/// The selected band's own fill: flat white at ~6%.
pub const BAND_FILL: Color32 = Color32::from_rgba_premultiplied(15, 15, 15, 15);
pub const BAND_LINE: Color32 = Color32::from_rgb(0x9a, 0x9a, 0xa4);
/// Striped reference grids (not the band table, which is unstriped).
pub const ROW_ALT: Color32 = Color32::from_rgb(0x16, 0x16, 0x19);
pub const ROW_HOVER: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x23);
pub const ROW_SELECTED: Color32 = Color32::from_rgb(0x23, 0x23, 0x28);
// --- Response graph ---------------------------------------------------------
pub const PLOT_BORDER: Color32 = Color32::from_rgb(0x1d, 0x1d, 0x1d);
/// Major (decade) and minor vertical grid lines: white at ~9% / ~4%.
pub const GRID_MAJOR: Color32 = Color32::from_rgba_premultiplied(23, 23, 23, 23);
pub const GRID_MINOR: Color32 = Color32::from_rgba_premultiplied(10, 10, 10, 10);
/// The 0 dB line (~14%) and the other dB lines (~5.5%).
pub const GRID_ZERO: Color32 = Color32::from_rgba_premultiplied(36, 36, 36, 36);
pub const GRID_DB: Color32 = Color32::from_rgba_premultiplied(14, 14, 14, 14);
/// Dashed preamp baseline, ~10%.
pub const PREAMP_LINE: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);
/// The response trace and its two stacked micro-bloom passes.
pub const CURVE: Color32 = Color32::from_rgb(0xf2, 0xf2, 0xf2);
pub const BLOOM_INNER: Color32 = Color32::from_rgba_premultiplied(11, 11, 11, 11);
pub const BLOOM_OUTER: Color32 = Color32::from_rgba_premultiplied(4, 4, 4, 4);
/// Fill between the curve and the preamp baseline: flat white at ~10%.
pub const CURVE_FILL: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);
/// Band nodes: colour means bypass state only, never selection.
pub const NODE_ACTIVE: Color32 = Color32::from_rgb(0xe6, 0xe6, 0xe6);
pub const NODE_BYPASSED: Color32 = Color32::from_rgb(0x4a, 0x4a, 0x4a);
/// A hovered node's number, beside the dot.
pub const NODE_NUMBER: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xb4);
pub const NODE_NUMBER_BYPASSED: Color32 = Color32::from_rgb(0x6a, 0x6a, 0x6a);
/// Soft halo behind a hovered node: ~12% at the dot, fading to nothing.
pub const HOVER_HALO_ALPHA: u8 = 30;
/// Peak alpha of the selection radar ping (~18%).
pub const PING_ALPHA: u8 = 46;
/// Recessed module wells (the sweep controls).
pub const WELL: Color32 = Color32::from_rgb(0x0e, 0x0e, 0x10);
/// Track of an "On" pill toggle: the LED green, toned down to sit in a table.
pub const PILL_ON: Color32 = Color32::from_rgb(0x2f, 0xa8, 0x5a);
/// Faint wash over everything above 0 dB while the response clips.
pub const CLIP_ZONE: Color32 = Color32::from_rgba_premultiplied(0x14, 0x05, 0x04, 0x14);
/// Stronger fill where the summed curve itself pokes above 0 dB.
pub const CLIP_FILL: Color32 = Color32::from_rgba_premultiplied(0x84, 0x20, 0x1d, 0x84);
pub const CLIP_LINE: Color32 = Color32::from_rgba_premultiplied(0x8c, 0x2a, 0x26, 0x8c);

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = WINDOW_BG;
    visuals.window_fill = Color32::from_rgb(0x16, 0x16, 0x19);
    visuals.window_stroke = Stroke::new(1.0, HAIRLINE);
    visuals.extreme_bg_color = GRAPH_BG;
    visuals.faint_bg_color = ROW_ALT;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(0x36, 0x36, 0x3e);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, HAIRLINE);
    for (widget, fill, edge) in [
        (&mut visuals.widgets.inactive, SURFACE, HAIRLINE),
        (&mut visuals.widgets.hovered, SURFACE_HOVER, ZERO_LINE),
        (&mut visuals.widgets.active, SURFACE_ACTIVE, ACCENT),
        (&mut visuals.widgets.open, SURFACE_HOVER, ZERO_LINE),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, edge);
        widget.fg_stroke = Stroke::new(1.0, TEXT);
    }
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(6);
    }
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(9.0, 4.0);
        style.spacing.interact_size.y = 24.0;
        // Tooltips carry explanations; keep their lines a comfortable length.
        style.spacing.tooltip_width = 380.0;
    });
}