//! Colours and egui style for the single Otis window.
//!
//! Pure-neutral monochrome: every gray has equal R, G and B, like matte-black
//! anodised hardware. Three colours are exempt, and none is an accent:
//! Hi-Res Gold marks the sweep cursor, green lights the status LEDs, and red
//! marks clipping, destructive hovers and error text.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Ui, vec2};

// --- Surfaces, darkest to brightest -----------------------------------------
/// The title bar: true black.
pub const TITLE_BG: Color32 = Color32::BLACK;
/// Abyss: the graph.
pub const GRAPH_BG: Color32 = Color32::from_gray(0x06);
/// Recessed wells: every editable or read-only number.
pub const WELL: Color32 = Color32::from_gray(0x09);
/// Chassis: the window itself.
pub const WINDOW_BG: Color32 = Color32::from_gray(0x0e);
/// Raised: buttons, dropdowns, menus.
pub const SURFACE: Color32 = Color32::from_gray(0x16);
pub const SURFACE_HOVER: Color32 = Color32::from_gray(0x1e);
pub const SURFACE_ACTIVE: Color32 = Color32::from_gray(0x26);

// --- Lines --------------------------------------------------------------------
pub const HAIRLINE: Color32 = Color32::from_gray(0x22);
/// Border of a hovered or pressed control.
pub const RIM: Color32 = Color32::from_gray(0x38);
/// Border of a well, and of the field being typed into.
pub const WELL_EDGE: Color32 = Color32::from_gray(0x22);
pub const FOCUS_EDGE: Color32 = Color32::from_gray(0x48);
/// Machined inner top edge of a raised button: white at ~5%.
pub const TOP_HIGHLIGHT: Color32 = Color32::from_rgba_premultiplied(13, 13, 13, 13);
/// Under the title bar.
pub const TITLE_EDGE: Color32 = Color32::from_gray(0x1c);
/// The window's outer border, focused and unfocused.
pub const WINDOW_EDGE: Color32 = Color32::from_gray(0x24);
pub const WINDOW_EDGE_UNFOCUSED: Color32 = Color32::from_gray(0x18);

// --- Text and glyphs ------------------------------------------------------------
pub const TEXT: Color32 = Color32::from_gray(0xea);
/// Between primary and secondary: muted button labels and reference text.
pub const TEXT_MUTED: Color32 = Color32::from_gray(0xa0);
pub const TEXT_DIM: Color32 = Color32::from_gray(0x72);
/// The unit of a read-only number that is itself `TEXT_MUTED`.
pub const TEXT_FAINT: Color32 = Color32::from_gray(0x60);
pub const TEXT_DISABLED: Color32 = Color32::from_gray(0x44);
/// Every painted glyph (carets, checks, crosses, window buttons) uses this weight.
pub const GLYPH_W: f32 = 1.25;
/// Opacity of the sweep rack while the sweep is stopped.
pub const RACK_OFF_ALPHA: f32 = 0.45;

// --- Dialogs and popovers: lifted a few shades above the chassis --------------------------
pub const DIALOG_BG: Color32 = Color32::from_gray(0x1c);
pub const DIALOG_EDGE: Color32 = Color32::from_gray(0x30);
pub const DIALOG_RADIUS: u8 = 10;
/// Behind a dialog: black at ~65%.
pub const SCRIM: Color32 = Color32::from_black_alpha(166);
/// A dialog's shadow: black at ~75%, 20 px down, 50 px blur.
pub const DIALOG_SHADOW: egui::Shadow =
    egui::Shadow { offset: [0, 20], blur: 50, spread: 0, color: Color32::from_black_alpha(191) };
pub const DIALOG_TITLE: Color32 = Color32::from_gray(0xf2);
/// Body copy: not pure white.
pub const DIALOG_TEXT: Color32 = Color32::from_gray(0xb0);
pub const DIALOG_NOTE: Color32 = Color32::from_gray(0x75);

// --- Dialog buttons -------------------------------------------------------------------
/// Primary: near-white, the one action a dialog leads with.
pub const PRIMARY: Color32 = Color32::from_gray(0xed);
pub const PRIMARY_HOVER: Color32 = Color32::WHITE;
pub const PRIMARY_ACTIVE: Color32 = Color32::from_gray(0xdc);
pub const ON_PRIMARY: Color32 = Color32::from_gray(0x11);
/// Secondary: Cancel, Close and other ways out.
pub const SECONDARY: Color32 = Color32::from_gray(0x26);
pub const SECONDARY_HOVER: Color32 = Color32::from_gray(0x2e);
pub const SECONDARY_EDGE: Color32 = Color32::from_gray(0x38);
pub const SECONDARY_TEXT: Color32 = Color32::from_gray(0xd4);
/// Destructive: text only, a faint red wash on hover.
pub const DESTRUCTIVE: Color32 = Color32::from_rgb(0xe0, 0x5a, 0x52);
pub const DESTRUCTIVE_HOVER: Color32 = Color32::from_rgba_premultiplied(27, 11, 10, 31);
pub const DESTRUCTIVE_ACTIVE: Color32 = Color32::from_rgba_premultiplied(45, 18, 16, 51);

// --- Controls -----------------------------------------------------------------------
/// Status LEDs: hardware green, so they never read as the graph's white nodes.
pub const LED_ON: Color32 = Color32::from_rgb(0x3f, 0xd8, 0x72);
pub const LED_RADIUS: f32 = 2.5;
pub const LED_OFF: Color32 = Color32::from_gray(0x30);
pub const LED_OFF_HOVER: Color32 = Color32::from_gray(0x50);
/// Peak alpha of the glow around a lit LED (~25%).
pub const LED_GLOW_ALPHA: f32 = 0.25;
pub const FADER_RAIL: Color32 = Color32::from_gray(0x20);
pub const FADER_FILL: Color32 = Color32::from_gray(0xcc);
/// The Bypass button while it overrides the EQ.
pub const OVERRIDE_FILL: Color32 = Color32::from_gray(0x24);
pub const OVERRIDE_EDGE: Color32 = Color32::from_gray(0x9a);
/// Band table rows. Hover stays dimmer than selection.
pub const ROW_HOVER: Color32 = Color32::from_gray(0x13);
pub const ROW_SELECTED: Color32 = Color32::from_gray(0x1b);
/// Highlight behind selected text in a field.
const TEXT_SELECTION: Color32 = Color32::from_gray(0x3a);

// --- The other two exceptions ---------------------------------------------------------------
/// Hi-Res Gold, reserved strictly for the graph sweep/frequency cursor.
pub const CURSOR: Color32 = Color32::from_rgb(0xe2, 0xb8, 0x57);
/// Functional red: destructive hovers and error text (clipping is below).
pub const DANGER: Color32 = Color32::from_rgb(0xe8, 0x62, 0x5c);
pub const CLOSE_HOVER: Color32 = Color32::from_rgb(0x3a, 0x18, 0x18);
pub const CLOSE_ACTIVE: Color32 = Color32::from_rgb(0x4c, 0x1e, 0x1e);

// --- Response graph ---------------------------------------------------------
pub const PLOT_BORDER: Color32 = Color32::from_gray(0x1a);
pub const CURVE_BYPASSED: Color32 = Color32::from_gray(0x5a);
/// The selected band's own fill (flat white at ~6%) and curve.
pub const BAND_FILL: Color32 = Color32::from_rgba_premultiplied(15, 15, 15, 15);
pub const BAND_LINE: Color32 = Color32::from_gray(0x9a);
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
/// Faint wash over everything above 0 dB while the response clips.
pub const CLIP_ZONE: Color32 = Color32::from_rgba_premultiplied(0x14, 0x05, 0x04, 0x14);
/// Stronger fill where the summed curve itself pokes above 0 dB.
pub const CLIP_FILL: Color32 = Color32::from_rgba_premultiplied(0x84, 0x20, 0x1d, 0x84);
pub const CLIP_LINE: Color32 = Color32::from_rgba_premultiplied(0x8c, 0x2a, 0x26, 0x8c);

/// Global corner radius of controls; panels and dialogs get one more.
pub const RADIUS: u8 = 3;
pub const PANEL_RADIUS: u8 = 4;

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = WINDOW_BG;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, HAIRLINE);
    visuals.window_corner_radius = CornerRadius::same(PANEL_RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(PANEL_RADIUS);
    visuals.extreme_bg_color = WELL;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = SURFACE_ACTIVE;
    // egui outlines the focused text field with this.
    visuals.selection.stroke = Stroke::new(1.0, FOCUS_EDGE);
    visuals.hyperlink_color = TEXT;
    // Unavailable controls say so with `TEXT_DISABLED`, not by fading away.
    visuals.disabled_alpha = 1.0;
    let widgets = &mut visuals.widgets;
    for (widget, fill, well, edge) in [
        (&mut widgets.noninteractive, SURFACE, WELL, HAIRLINE),
        (&mut widgets.inactive, SURFACE, WELL, HAIRLINE),
        (&mut widgets.hovered, SURFACE_HOVER, SURFACE_HOVER, RIM),
        (&mut widgets.active, SURFACE_ACTIVE, SURFACE_ACTIVE, RIM),
        (&mut widgets.open, SURFACE_HOVER, SURFACE_HOVER, RIM),
    ] {
        widget.weak_bg_fill = fill;
        // Checkbox wells.
        widget.bg_fill = well;
        widget.bg_stroke = Stroke::new(1.0, edge);
        widget.fg_stroke = Stroke::new(GLYPH_W, TEXT);
        widget.corner_radius = CornerRadius::same(RADIUS);
        widget.expansion = 0.0;
    }
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(9.0, 4.0);
        style.spacing.interact_size.y = 24.0;
        // Tooltips carry explanations; keep their lines a comfortable length.
        style.spacing.tooltip_width = 380.0;
        // Padding of every floating surface; menus are tighter (see `menu`).
        style.spacing.menu_margin = egui::Margin::symmetric(10, 8);
    });
}

/// Have controls disabled inside this `ui` keep their normal colours and fade
/// together to `alpha`, instead of each switching to `TEXT_DISABLED`.
pub fn fade_disabled(ui: &mut Ui, alpha: f32) {
    ui.visuals_mut().disabled_alpha = alpha;
}

/// Whether to paint with normal colours: enabled, or faded as a group.
pub fn full_color(ui: &Ui) -> bool {
    ui.is_enabled() || ui.visuals().disabled_alpha() < 1.0
}

/// Make the fields in this `ui` read as recessed wells rather than buttons.
pub fn wells(ui: &mut Ui) {
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = TEXT_SELECTION;
    let widgets = &mut visuals.widgets;
    for (widget, edge) in [
        (&mut widgets.noninteractive, WELL_EDGE),
        (&mut widgets.inactive, WELL_EDGE),
        (&mut widgets.hovered, RIM),
        (&mut widgets.active, FOCUS_EDGE),
    ] {
        widget.weak_bg_fill = WELL;
        widget.bg_stroke = Stroke::new(1.0, edge);
    }
}

/// Dropdowns and menus: compact full-width items, flat until hovered.
pub fn menu(style: &mut egui::Style) {
    egui::containers::menu::menu_style(style);
    style.spacing.menu_margin = egui::Margin::same(4);
    style.spacing.button_padding = vec2(9.0, 3.0);
    style.spacing.item_spacing.y = 1.0;
}

/// Popovers that hold controls or reference text rather than menu items.
/// They share the dialogs' lifted surface, but keep their tighter padding.
pub fn popover(style: &mut egui::Style) {
    style.spacing.menu_margin = egui::Margin::same(14);
    style.visuals.window_fill = DIALOG_BG;
    style.visuals.window_stroke = Stroke::new(1.0, DIALOG_EDGE);
    style.visuals.menu_corner_radius = CornerRadius::same(DIALOG_RADIUS);
    style.visuals.popup_shadow = DIALOG_SHADOW;
}
