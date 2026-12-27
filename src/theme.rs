//! Colores, tipografía, iconos y movimiento.
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, RichText, Shadow, Stroke, vec2};
use std::cell::Cell;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    /// Reservado para los secretos y lo que falta por completar.
    pub secret: Color32,
    pub error: Color32,
    /// Capas translúcidas sobre el cristal, de menor a mayor relieve.
    pub card: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    /// Fondo opaco para menús y avisos.
    pub solid: Color32,
}

impl Palette {
    pub fn new(dark: bool, accent: Option<(f32, f32)>) -> Self {
        let (h, s) = accent.unwrap_or((0.70, 0.6));
        // Solo se toma el tono: el brillo es fijo para que siempre se lea.
        let hsv = |s: f32, v: f32| Color32::from(egui::ecolor::Hsva::new(h, s, v, 1.0));
        let light = |c: Color32| {
            let l = egui::ecolor::linear_f32_from_gamma_u8;
            0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
        };
        let accent = if dark {
            hsv(s.clamp(0.42, 0.56), 1.0)
        } else {
            // Se oscurece hasta que el texto blanco se lea bien encima.
            let mut v = 0.95;
            while v > 0.05 && 1.05 / (light(hsv(0.86, v)) + 0.05) < 4.8 {
                v -= 0.02;
            }
            hsv(0.86, v)
        };
        let on_accent = if light(accent) > 0.18 { Color32::from_rgb(14, 12, 20) } else { Color32::WHITE };
        if dark {
            let w = Color32::from_white_alpha;
            Palette {
                dark,
                text: Color32::from_rgb(245, 243, 249),
                dim: Color32::from_rgb(182, 178, 194),
                accent,
                on_accent,
                secret: Color32::from_rgb(248, 196, 96),
                error: Color32::from_rgb(255, 158, 150),
                card: w(12),
                raised: w(24),
                hover: w(42),
                line: w(30),
                solid: Color32::from_rgb(38, 35, 48),
            }
        } else {
            let b = Color32::from_black_alpha;
            Palette {
                dark,
                text: Color32::from_rgb(22, 20, 28),
                dim: Color32::from_rgb(76, 72, 86),
                accent,
                on_accent,
                secret: Color32::from_rgb(138, 78, 0),
                error: Color32::from_rgb(170, 24, 32),
                card: Color32::from_white_alpha(140),
                raised: b(12),
                hover: b(26),
                line: b(26),
                solid: Color32::from_rgb(250, 249, 253),
            }
        }
    }
}

thread_local! {
    static PALETTE: Cell<Option<Palette>> = const { Cell::new(None) };
    static MOTION: Cell<bool> = const { Cell::new(true) };
}

/// Colores vigentes. Solo los usa el hilo de la interfaz.
pub fn pal() -> Palette {
    PALETTE.get().unwrap_or_else(|| Palette::new(true, None))
}

pub fn set_motion(on: bool) {
    MOTION.set(on);
}

/// Lleva un valor hasta su destino. Sin animaciones, salta directo.
pub fn glide(ctx: &egui::Context, id: egui::Id, target: f32, secs: f32) -> f32 {
    ctx.animate_value_with_time(id, target, if MOTION.get() { secs } else { 0.0 })
}

/// Avance de 0 a 1 desde un instante, con frenado al final.
pub fn since(ctx: &egui::Context, start: Instant, secs: f32) -> f32 {
    let t = start.elapsed().as_secs_f32() / secs;
    if t >= 1.0 || !MOTION.get() {
        return 1.0;
    }
    ctx.request_repaint();
    egui::emath::easing::cubic_out(t)
}

pub mod icon {
    pub const HISTORY: &str = "\u{e198}";
    pub const TERMINAL: &str = "\u{eae8}";
    pub const BRACES: &str = "\u{e860}";
    pub const WRENCH: &str = "\u{e5d4}";
    pub const PROJECT: &str = "\u{eb60}";
    pub const GEAR: &str = "\u{e272}";
    pub const SEARCH: &str = "\u{e30c}";
    pub const PIN: &str = "\u{e3e2}";
    pub const UNPIN: &str = "\u{e3e4}";
    pub const TRASH: &str = "\u{e4a6}";
    pub const COPY: &str = "\u{e1ca}";
    pub const EYE: &str = "\u{e220}";
    pub const EYE_OFF: &str = "\u{e224}";
    pub const KEY: &str = "\u{e2d6}";
    pub const LINK: &str = "\u{e2e2}";
    pub const TEXT: &str = "\u{e6ee}";
    pub const LOCK: &str = "\u{e308}";
    pub const EDIT: &str = "\u{e3b4}";
    pub const PAUSE: &str = "\u{e39e}";
    pub const RESTORE: &str = "\u{e038}";
    pub const POWER: &str = "\u{e3da}";
    pub const MINUS: &str = "\u{e32a}";
    pub const CHECK: &str = "\u{e182}";
    pub const PLUS: &str = "\u{e3d4}";
    pub const HASH: &str = "\u{e2a2}";
    pub const NETWORK: &str = "\u{edde}";
    pub const CODE: &str = "\u{e1bc}";
    pub const GLOBE: &str = "\u{e288}";
    pub const WARNING: &str = "\u{e4e2}";
    pub const CARET: &str = "\u{e136}";
    pub const CLOSE: &str = "\u{e4f6}";
    pub const SHIELD: &str = "\u{e40c}";
    pub const RADAR: &str = "\u{e0f2}";
    pub const DOWNLOAD: &str = "\u{e20c}";
    pub const TRANSLATE: &str = "\u{e4a2}";
    pub const WAND: &str = "\u{e6b6}";
    pub const UP: &str = "\u{e08e}";
    pub const CLOUD: &str = "\u{e1aa}";
    pub const PHONE: &str = "\u{e1e0}";
    pub const WIFI: &str = "\u{e4ea}";
    pub const WINDOWS: &str = "\u{e692}";
    pub const LINUX: &str = "\u{eb02}";
    pub const ARROWS: &str = "\u{e0a6}";
    pub const PEOPLE: &str = "\u{e68e}";
    pub const BUG: &str = "\u{e5f4}";
    pub const PLUG: &str = "\u{e946}";
    pub const PACKAGE: &str = "\u{e390}";
    pub const TARGET: &str = "\u{e1d6}";
    pub const BOLT: &str = "\u{e2de}";
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("iconos".into()))
}

pub fn strong_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("fuerte".into()))
}

pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(strong_font(size)).color(pal().text)
}

pub fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text).color(pal().dim)
}

pub fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("selawik", include_bytes!("../assets/selawk.ttf").as_slice()),
        ("selawik-sb", include_bytes!("../assets/selawksb.ttf").as_slice()),
        ("phosphor", include_bytes!("../assets/Phosphor.ttf").as_slice()),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let base = fonts.families.entry(FontFamily::Proportional).or_default();
    let mut bold = base.clone();
    base.insert(0, "selawik".into());
    bold.insert(0, "selawik-sb".into());
    fonts.families.insert(FontFamily::Name("fuerte".into()), bold);
    fonts.families.insert(FontFamily::Name("iconos".into()), vec!["phosphor".into()]);
    ctx.set_fonts(fonts);
}

/// Aplica una paleta a los controles de egui.
pub fn apply(ctx: &egui::Context, p: Palette) {
    PALETTE.set(Some(p));
    let theme = if p.dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme);
    let mut style = (*ctx.style_of(theme)).clone();
    style.visuals = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    style.text_styles = [
        (egui::TextStyle::Small, FontId::proportional(12.5)),
        (egui::TextStyle::Body, FontId::proportional(14.5)),
        (egui::TextStyle::Button, FontId::proportional(14.5)),
        (egui::TextStyle::Heading, strong_font(20.0)),
        (egui::TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(14.0, 8.0);
    style.spacing.interact_size = vec2(40.0, 34.0);
    style.spacing.slider_width = 220.0;
    style.spacing.menu_margin = egui::Margin::same(8);

    let v = &mut style.visuals;
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.solid;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.menu_corner_radius = CornerRadius::same(16);
    v.popup_shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(90) };
    v.extreme_bg_color = p.raised;
    v.text_edit_bg_color = Some(p.raised);
    v.faint_bg_color = p.card;
    v.weak_text_color = Some(p.dim);
    v.error_fg_color = p.error;
    v.warn_fg_color = p.secret;
    v.selection.bg_fill = p.accent.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.5, p.accent);
    v.slider_trailing_fill = true;
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);
    let w = &mut v.widgets;
    w.noninteractive.fg_stroke.color = p.text;
    w.noninteractive.bg_stroke.color = p.line;
    for (s, fill) in
        [(&mut w.inactive, p.raised), (&mut w.hovered, p.hover), (&mut w.active, p.hover), (&mut w.open, p.hover)]
    {
        s.bg_fill = fill;
        s.weak_bg_fill = fill;
        s.bg_stroke = Stroke::NONE;
        s.fg_stroke = Stroke::new(1.0, p.text);
        s.corner_radius = CornerRadius::same(12);
        s.expansion = 0.0;
    }
    w.active.bg_stroke = Stroke::new(1.5, p.accent);
    ctx.set_style_of(theme, style);
}
