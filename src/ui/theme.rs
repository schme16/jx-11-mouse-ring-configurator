//! The look: colours, type and spacing. The colours are Frameling's Midnight Sketchbook and
//! Paper and Honey themes, and the type is Nunito, as there.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct Palette {
    /// Behind everything.
    pub bg: Color32,
    /// The floating panels and cards.
    pub panel: Color32,
    pub panel_2: Color32,
    /// Buttons and other things that sit on a panel.
    pub raised: Color32,
    pub line: Color32,
    pub line_soft: Color32,
    pub hover_bg: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    /// The chosen thing: a filled pill with dark ink on it.
    pub chosen_bg: Color32,
    pub chosen_fg: Color32,
    pub chosen_edge: Color32,
    pub accent: Color32,
    pub focus: Color32,
    pub danger: Color32,
    pub ok: Color32,
    /// Something to notice that is not broken, and the reason a control is unavailable.
    pub warn: Color32,
    pub shadow: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

static MIDNIGHT: Palette = Palette {
    bg: hex(0x17151f),
    panel: hex(0x211e2c),
    panel_2: hex(0x2a2638),
    raised: hex(0x322d43),
    line: hex(0x3a3550),
    line_soft: hex(0x2e2a3e),
    hover_bg: hex(0x36314a),
    text: hex(0xf4efe6),
    muted: hex(0xb3aac4),
    faint: hex(0x9d97b0),
    chosen_bg: hex(0xffc94a),
    chosen_fg: hex(0x1d1b26),
    chosen_edge: hex(0xf2a91c),
    accent: hex(0x9b7bff),
    focus: hex(0xffc94a),
    danger: hex(0xff7b7b),
    ok: hex(0x4fd1a5),
    warn: hex(0xff9e6d),
    shadow: Color32::from_black_alpha(90),
};

static PAPER: Palette = Palette {
    bg: hex(0xf3eee6),
    panel: hex(0xfffaf2),
    panel_2: hex(0xf7f0e4),
    raised: hex(0xffffff),
    line: hex(0xe2d8c7),
    line_soft: hex(0xf1e9dd),
    hover_bg: hex(0xf0e7d8),
    text: hex(0x2a2533),
    muted: hex(0x665e73),
    faint: hex(0x71697c),
    chosen_bg: hex(0xffc94a),
    chosen_fg: hex(0x1d1b26),
    chosen_edge: hex(0xf2a91c),
    accent: hex(0xb04f22),
    focus: hex(0xa86200),
    danger: hex(0xc93d3d),
    ok: hex(0x1f8262),
    warn: hex(0xb04f22),
    shadow: Color32::from_rgba_premultiplied(8, 7, 10, 40),
};

static DARK: AtomicBool = AtomicBool::new(true);

/// The colours in use.
pub fn pal() -> &'static Palette {
    if DARK.load(Ordering::Relaxed) { &MIDNIGHT } else { &PAPER }
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// The ways the Mode setting can be written, and what each is called.
pub const MODES: [(&str, &str); 3] = [("system", "System"), ("dark", "Dark"), ("light", "Light")];

/// Whether a Mode setting means dark here. System follows the desktop where it says, and is
/// dark where it does not.
pub fn wants_dark(mode: &str, ctx: &egui::Context) -> bool {
    match mode {
        "light" => false,
        "dark" => true,
        _ => ctx.system_theme() != Some(egui::Theme::Light),
    }
}

pub const RADIUS: u8 = 12;
pub const RADIUS_SMALL: u8 = 8;

const WEIGHTS: [(&str, &[u8]); 4] = [
    ("nunito-400", include_bytes!("../../assets/fonts/nunito-400.ttf")),
    ("nunito-600", include_bytes!("../../assets/fonts/nunito-600.ttf")),
    ("nunito-700", include_bytes!("../../assets/fonts/nunito-700.ttf")),
    ("nunito-800", include_bytes!("../../assets/fonts/nunito-800.ttf")),
];

/// Nunito at a weight: 400, 600, 700 or 800.
pub fn font(weight: u16, size: f32) -> FontId {
    let name = match weight {
        0..=499 => "nunito-400",
        500..=649 => "nunito-600",
        650..=749 => "nunito-700",
        _ => "nunito-800",
    };
    FontId::new(size, FontFamily::Name(name.into()))
}

/// Text at a weight, in the size it would have had.
pub fn weight(text: impl Into<String>, weight: u16) -> egui::RichText {
    egui::RichText::new(text).family(font(weight, 0.0).family)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    // Each weight falls back to the built-in fonts for the signs Nunito lacks.
    let fallbacks = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, bytes) in WEIGHTS {
        defs.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut chain = vec![name.to_string()];
        chain.extend(fallbacks.iter().cloned());
        defs.families.insert(FontFamily::Name(name.into()), chain);
    }
    let body = defs.families[&FontFamily::Name("nunito-400".into())].clone();
    defs.families.insert(FontFamily::Proportional, body);
    ctx.set_fonts(defs);
}

/// Dresses the whole window in the dark or the light colours.
pub fn apply(ctx: &egui::Context, dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
    let p = pal();
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.dark_mode = dark;
        v.override_text_color = None;
        v.weak_text_color = Some(p.muted);
        v.panel_fill = p.bg;
        v.window_fill = p.panel;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_corner_radius = CornerRadius::same(RADIUS + 4);
        v.menu_corner_radius = CornerRadius::same(RADIUS);
        v.window_shadow = Shadow { offset: [0, 8], blur: 28, spread: 0, color: p.shadow };
        v.popup_shadow = v.window_shadow;
        v.extreme_bg_color = p.bg;
        v.faint_bg_color = p.panel_2;
        v.code_bg_color = p.panel_2;
        v.hyperlink_color = p.accent;
        v.warn_fg_color = p.warn;
        v.error_fg_color = p.danger;
        v.selection.bg_fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 90);
        v.selection.stroke = Stroke::new(1.0, p.text);
        v.text_cursor.stroke = Stroke::new(2.0, p.focus);

        let small = CornerRadius::same(RADIUS_SMALL);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = p.panel;
        w.noninteractive.weak_bg_fill = p.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.line_soft);
        w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        w.noninteractive.corner_radius = small;
        w.inactive.bg_fill = p.raised;
        w.inactive.weak_bg_fill = p.raised;
        w.inactive.bg_stroke = Stroke::new(1.0, p.line);
        w.inactive.fg_stroke = Stroke::new(1.0, p.text);
        w.inactive.corner_radius = small;
        w.hovered.bg_fill = p.hover_bg;
        w.hovered.weak_bg_fill = p.hover_bg;
        w.hovered.bg_stroke = Stroke::new(1.0, p.faint);
        w.hovered.fg_stroke = Stroke::new(1.0, p.text);
        w.hovered.corner_radius = small;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = p.hover_bg;
        w.active.weak_bg_fill = p.hover_bg;
        w.active.bg_stroke = Stroke::new(1.0, p.focus);
        w.active.fg_stroke = Stroke::new(1.0, p.text);
        w.active.corner_radius = small;
        w.active.expansion = 0.0;
        w.open.bg_fill = p.hover_bg;
        w.open.weak_bg_fill = p.hover_bg;
        w.open.bg_stroke = Stroke::new(1.0, p.line);
        w.open.fg_stroke = Stroke::new(1.0, p.text);
        w.open.corner_radius = small;

        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(14.0, 6.0);
        style.spacing.interact_size = Vec2::new(30.0, 30.0);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.window_margin = Margin::same(18);
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 6.0,
            floating_width: 6.0,
            floating_allocated_width: 6.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 2.0,
            handle_min_length: 24.0,
            ..egui::style::ScrollStyle::floating()
        };
        style.text_styles.insert(TextStyle::Body, font(400, 14.5));
        style.text_styles.insert(TextStyle::Button, font(600, 14.0));
        style.text_styles.insert(TextStyle::Small, font(400, 12.5));
        style.text_styles.insert(TextStyle::Heading, font(800, 23.0));
        style.text_styles.insert(TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace));
    });
}
