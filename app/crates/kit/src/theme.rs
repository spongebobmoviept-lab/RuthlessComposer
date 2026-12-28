//! The look: named colours, fonts, sizes. No other file of the program writes down a colour.
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle, vec2};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

macro_rules! colors {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        /// Every colour of the program, by what it is for. Get it with [`colors`].
        #[derive(Clone, Copy, PartialEq, Debug)]
        pub struct Colors { $($(#[$doc])* pub $name: Color32),* }
        impl Colors {
            /// The names, for the theme editor and for custom themes.
            pub const NAMES: &'static [&'static str] = &[$(stringify!($name)),*];
            pub fn get(&self, name: &str) -> Option<Color32> { match name { $(stringify!($name) => Some(self.$name),)* _ => None } }
            pub fn set(&mut self, name: &str, c: Color32) -> bool { match name { $(stringify!($name) => { self.$name = c; true })* _ => false } }
        }
    };
}

colors! {
    /// Behind everything: gaps, status bar.
    window,
    /// Trees, tables, editors.
    pane,
    /// Toolbars, headers, cards, dialogs.
    raised,
    /// The title bar of a pane, and what stands in it.
    title, title_text,
    /// Buttons, and anything the pointer is over.
    hover,
    /// Held down, or switched on.
    press,
    /// Text fields and lists you type into.
    input,
    /// Laid over the window behind a dialog.
    shade,
    line, line_strong,
    /// The ring around what has the keyboard.
    focus,
    text, strong, muted, faint, on_accent,
    accent, accent_hover, accent_soft,
    ok, ok_soft, warn, warn_soft, danger, danger_soft, info, info_soft,
    /// The selected row, and its text.
    select, select_text,
    /// The selected row of a pane that does not have the keyboard.
    select_idle,
    row_hover, row_alt,
    /// Found text.
    mark,
    /// Hues for icons and tags. Use them for kinds of things, never for good or bad.
    blue, sky, teal, green, amber, orange, red, purple, grey,
}

const fn hex(v: u32) -> Color32 { Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }
fn soft(c: Color32, a: u8) -> Color32 { Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a) }

/// The themes that come with the program. `Custom` starts from one of them and changes some names.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    #[default]
    Dark,
    Light,
    /// True black, for OLED screens and dark equipment rooms.
    Black,
    /// Close to Composer Pro: charcoal, grey pane titles, bright blue selection.
    Classic,
}
impl Preset {
    pub const ALL: [Preset; 4] = [Preset::Dark, Preset::Light, Preset::Black, Preset::Classic];
    pub fn name(self) -> &'static str { match self { Preset::Dark => "Dark", Preset::Light => "Light", Preset::Black => "Black", Preset::Classic => "Classic Composer" } }
    /// By its name in small or capital letters. `classic` alone is what it was called before.
    pub fn named(name: &str) -> Option<Preset> { let n = name.trim(); if n.eq_ignore_ascii_case("classic") { return Some(Preset::Classic) } Preset::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(n)) }
    pub fn is_dark(self) -> bool { self != Preset::Light }
    pub fn colors(self) -> Colors {
        let dark = Colors {
            window: hex(0x1B1B1B), pane: hex(0x1B1B1B), raised: hex(0x2A2A2A), title: hex(0x2A2A2A), title_text: hex(0xFFFFFF), hover: hex(0x303030), press: hex(0x3C3C3C), input: hex(0x0A0A0A), shade: Color32::from_black_alpha(150),
            line: hex(0x3C3C3C), line_strong: hex(0x5A5A5A), focus: hex(0xC0DEFF),
            text: hex(0xC4C4C4), strong: hex(0xFFFFFF), muted: hex(0x9A9A9A), faint: hex(0x7C7C7C), on_accent: hex(0x10151C),
            accent: hex(0xC0DEFF), accent_hover: hex(0xDCECFF), accent_soft: soft(hex(0xC0DEFF), 36),
            ok: hex(0x44BF82), ok_soft: soft(hex(0x44BF82), 38), warn: hex(0xE5AB3C), warn_soft: soft(hex(0xE5AB3C), 38),
            danger: hex(0xEF6262), danger_soft: soft(hex(0xEF6262), 38), info: hex(0x5CB3EC), info_soft: soft(hex(0x5CB3EC), 38),
            select: hex(0x005C80), select_text: hex(0xFFFFFF), select_idle: hex(0x373737), row_hover: Color32::from_white_alpha(10), row_alt: Color32::from_white_alpha(4), mark: soft(hex(0xE5AB3C), 90),
            blue: hex(0x5A9CF8), sky: hex(0x56BCEB), teal: hex(0x45C1B4), green: hex(0x58BF7F), amber: hex(0xE6B450), orange: hex(0xEC8F55), red: hex(0xEC6B6B), purple: hex(0xA98BF0), grey: hex(0x98A0AF),
        };
        match self {
            Preset::Dark => dark,
            Preset::Black => Colors {
                window: hex(0x000000), pane: hex(0x050505), raised: hex(0x101010), title: hex(0x101010), hover: hex(0x1C1C1C), press: hex(0x2A2A2A), input: hex(0x000000),
                line: hex(0x242424), line_strong: hex(0x404040), text: hex(0xCCCCCC), select_idle: hex(0x262626), ..dark
            },
            Preset::Classic => Colors {
                window: hex(0x1C1C1C), pane: hex(0x1E1E1E), raised: hex(0x333333), title: hex(0x858585), title_text: hex(0x1F1F1F), hover: hex(0x404040), press: hex(0x505050), input: hex(0x141414),
                line: hex(0x4A4A4A), line_strong: hex(0x6E6E6E), text: hex(0xE4E4E4), strong: hex(0xFFFFFF), muted: hex(0xB2B2B2), faint: hex(0x868686),
                accent: hex(0x2D8CEB), accent_hover: hex(0x4CA0F5), accent_soft: soft(hex(0x2D8CEB), 44), focus: hex(0x4CA0F5), on_accent: hex(0xFFFFFF), select: hex(0x2D7FD8), select_idle: hex(0x3C4650), ..dark
            },
            Preset::Light => Colors {
                window: hex(0xE6E9EE), pane: hex(0xFFFFFF), raised: hex(0xF3F5F8), title: hex(0xF3F5F8), title_text: hex(0x0D1117), hover: hex(0xE6EAF0), press: hex(0xD3DAE4), input: hex(0xFFFFFF), shade: Color32::from_black_alpha(80),
                line: hex(0xD8DDE5), line_strong: hex(0xB2BAC7), focus: hex(0x1A6FE0),
                text: hex(0x272C35), strong: hex(0x0D1117), muted: hex(0x5A6372), faint: hex(0x7E8797), on_accent: hex(0xFFFFFF),
                accent: hex(0x1A6AD6), accent_hover: hex(0x0F5ABD), accent_soft: soft(hex(0x1A6AD6), 30),
                ok: hex(0x1B7F4C), ok_soft: soft(hex(0x1B7F4C), 28), warn: hex(0x94600A), warn_soft: soft(hex(0xC48200), 40),
                danger: hex(0xC93434), danger_soft: soft(hex(0xC93434), 28), info: hex(0x1874AD), info_soft: soft(hex(0x1874AD), 28),
                select: hex(0x1A6AD6), select_text: hex(0xFFFFFF), select_idle: hex(0xDCE3EC), row_hover: soft(hex(0x14284F), 14), row_alt: soft(hex(0x14284F), 6), mark: soft(hex(0xFFC400), 120),
                blue: hex(0x1F66C9), sky: hex(0x1579A8), teal: hex(0x0E7F74), green: hex(0x24804A), amber: hex(0x9A6700), orange: hex(0xB5541A), red: hex(0xC23B3B), purple: hex(0x6E4BC4), grey: hex(0x626B7A),
            },
        }
    }
}

/// Row and control heights and text size.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    /// As many rows as Composer Pro.
    Compact,
    #[default]
    Normal,
    /// For touch and for reading from a distance.
    Roomy,
}
impl Density {
    pub const ALL: [Density; 3] = [Density::Compact, Density::Normal, Density::Roomy];
    pub fn name(self) -> &'static str { match self { Density::Compact => "Compact", Density::Normal => "Normal", Density::Roomy => "Roomy" } }
}

/// Sizes that follow the density. Get them with [`sizes`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sizes {
    /// Height of a tree or table row.
    pub row: f32,
    /// Height of a button, a text field, a drop-down.
    pub control: f32,
    /// Height of a toolbar and of a pane title.
    pub bar: f32,
    /// Space inside a pane.
    pub pad: f32,
    pub font: f32,
    pub small: f32,
    pub title: f32,
    /// Icon size in rows and buttons.
    pub icon: f32,
}
impl Density {
    pub fn sizes(self) -> Sizes {
        match self {
            Density::Compact => Sizes { row: 22.0, control: 24.0, bar: 32.0, pad: 8.0, font: 12.5, small: 11.0, title: 15.0, icon: 15.0 },
            Density::Normal => Sizes { row: 26.0, control: 28.0, bar: 38.0, pad: 12.0, font: 13.0, small: 11.5, title: 16.0, icon: 16.0 },
            Density::Roomy => Sizes { row: 32.0, control: 34.0, bar: 46.0, pad: 16.0, font: 14.5, small: 12.5, title: 18.0, icon: 18.0 },
        }
    }
}

/// What the user picked. Saved with the settings.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub preset: Preset,
    pub density: Density,
    /// Colour name to `#rrggbb`. Anything here makes it a custom theme on top of the preset.
    pub custom: BTreeMap<String, String>,
}
impl Theme {
    pub fn colors(&self) -> Colors {
        let mut c = self.preset.colors();
        for (name, v) in &self.custom {
            if let Some(v) = parse_hex(v) {
                c.set(name, v);
                if name == "accent" { c.on_accent = if 0.299 * v.r() as f32 + 0.587 * v.g() as f32 + 0.114 * v.b() as f32 > 140.0 { hex(0x10151C) } else { Color32::WHITE }; c.accent_soft = soft(v, 44); c.accent_hover = v.lerp_to_gamma(if self.preset.is_dark() { Color32::WHITE } else { Color32::BLACK }, 0.15); }
            }
        }
        // The title bars are like every other bar, except where a theme gives them their own colour.
        if self.preset != Preset::Classic {
            if !self.custom.contains_key("title") { c.title = c.raised }
            if !self.custom.contains_key("title_text") { c.title_text = c.strong }
        }
        c
    }
}

/// `#rrggbb` or `rrggbb` to a colour.
pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() { return None }
    u32::from_str_radix(s, 16).ok().map(hex)
}
/// A colour as `#rrggbb`.
pub fn to_hex(c: Color32) -> String { format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()) }

thread_local! {
    static NOW: Cell<Option<(Colors, Sizes, bool)>> = const { Cell::new(None) };
}
fn now() -> (Colors, Sizes, bool) { NOW.get().unwrap_or_else(|| (Preset::Dark.colors(), Density::Normal.sizes(), true)) }
/// The colours in use.
pub fn colors() -> Colors { now().0 }
/// The sizes in use.
pub fn sizes() -> Sizes { now().1 }
/// True for dark themes.
pub fn is_dark() -> bool { now().2 }

pub fn medium() -> FontFamily { FontFamily::Name("medium".into()) }
pub fn semibold() -> FontFamily { FontFamily::Name("semibold".into()) }
/// The normal text font at the normal size.
pub fn body() -> FontId { FontId::proportional(sizes().font) }
pub fn body_medium() -> FontId { FontId::new(sizes().font, medium()) }
pub fn small() -> FontId { FontId::proportional(sizes().small) }
pub fn mono() -> FontId { FontId::monospace(sizes().font - 0.5) }
pub fn title() -> FontId { FontId::new(sizes().title, semibold()) }

/// Load the fonts. Once, before the first frame. Letters they do not have come from the system, see `letters.rs`.
pub fn install_fonts(ctx: &egui::Context) { own_fonts(ctx); crate::letters::install(ctx) }
pub(crate) fn own_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| { f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes))); };
    // These two are for printouts too: from there, so that they are in the program once.
    add("inter", c4_letters::REGULAR);
    add("inter-medium", include_bytes!("../../../assets/fonts/Inter-Medium.ttf"));
    add("inter-semibold", c4_letters::SEMIBOLD);
    add("jetbrains-mono", include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"));
    f.font_data.insert("icons".into(), Arc::new(FontData::from_static(egui_phosphor::Variant::Regular.font_bytes())));
    f.font_data.insert("icons-fill".into(), Arc::new(FontData::from_static(egui_phosphor::Variant::Fill.font_bytes())));
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let chain = |first: &str| { let mut v = vec![first.to_string(), "icons".into()]; v.extend(fallback.iter().cloned()); v };
    f.families.insert(FontFamily::Proportional, chain("inter"));
    f.families.insert(medium(), chain("inter-medium"));
    f.families.insert(semibold(), chain("inter-semibold"));
    f.families.insert(FontFamily::Name("icons".into()), vec!["icons".into()]);
    f.families.insert(FontFamily::Name("icons-fill".into()), vec!["icons-fill".into()]);
    if let Some(m) = f.families.get_mut(&FontFamily::Monospace) { m.insert(0, "jetbrains-mono".into()); m.insert(1, "icons".into()) }
    ctx.set_fonts(f);
}

/// A cursor that blinks has the whole window drawn twice a second. Nobody touched anything for ten seconds: it stays lit
/// until somebody does, as in other programs. Call it at the start of every frame.
pub fn rest_cursor(ctx: &egui::Context) {
    const REST: f64 = 10.0;
    let (now, touched) = ctx.input(|i| (i.time, !i.events.is_empty()));
    let last = ctx.data_mut(|d| { let t = d.get_temp_mut_or(egui::Id::unique("kit.cursor"), now); if touched { *t = now } *t });
    let blink = now - last < REST;
    if ctx.global_style().visuals.text_cursor.blink != blink { ctx.all_styles_mut(|s| s.visuals.text_cursor.blink = blink) }
}

/// Use this theme from the next frame on.
pub fn apply(ctx: &egui::Context, theme: &Theme) {
    let (c, z) = (theme.colors(), theme.density.sizes());
    NOW.set(Some((c, z, theme.preset.is_dark())));
    let dark = theme.preset.is_dark();
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let r = CornerRadius::same(5);
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(z.small)), (TextStyle::Body, FontId::proportional(z.font)), (TextStyle::Button, FontId::proportional(z.font)),
            (TextStyle::Heading, FontId::new(z.title, semibold())), (TextStyle::Monospace, FontId::monospace(z.font - 0.5)),
        ].into();
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.35;
        s.animation_time = 0.08;
        let p = &mut s.spacing;
        p.item_spacing = vec2(8.0, 6.0);
        p.button_padding = vec2(10.0, ((z.control - z.font * 1.25) / 2.0 - 1.0).max(2.0));
        p.interact_size = vec2(z.control, z.control);
        p.combo_width = 160.0;
        p.text_edit_width = 240.0;
        p.menu_margin = egui::Margin::same(5);
        p.window_margin = egui::Margin::same(z.pad as i8);
        p.icon_width = 16.0;
        p.icon_width_inner = 9.0;
        p.slider_width = 160.0;
        // How high a menu or a window may be while its size is measured the first time (never more than the program's own
        // window). egui says 400, and what scrolls inside kept that height although there was room below.
        p.default_area_size.y = 4000.0;
        p.scroll.floating = true;
        p.scroll.bar_width = 9.0;
        p.scroll.floating_width = 5.0;
        p.scroll.floating_allocated_width = 0.0;
        // What goes on says so also while the pointer is somewhere else, the same as the lists of this kit.
        p.scroll.dormant_handle_opacity = 0.6;
        let v = &mut s.visuals;
        *v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.override_text_color = None;
        v.weak_text_color = Some(c.muted);
        v.panel_fill = c.pane;
        v.window_fill = c.raised;
        v.window_stroke = Stroke::new(1.0, c.line_strong);
        v.window_corner_radius = CornerRadius::same(9);
        v.menu_corner_radius = CornerRadius::same(7);
        v.window_shadow = Shadow { offset: [0, 12], blur: 36, spread: 0, color: Color32::from_black_alpha(if dark { 130 } else { 50 }) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 40 }) };
        v.extreme_bg_color = c.input;
        v.text_edit_bg_color = Some(c.input);
        v.faint_bg_color = c.row_alt;
        v.hyperlink_color = c.accent_hover;
        v.warn_fg_color = c.warn;
        v.error_fg_color = c.danger;
        v.selection.bg_fill = if dark { c.select } else { c.accent.linear_multiply(0.30) };
        v.selection.stroke = Stroke::new(1.0, if dark { c.select_text } else { c.accent });
        let w = &mut v.widgets;
        let set = |w: &mut egui::style::WidgetVisuals, fill: Color32, line: Color32, text: Color32| {
            w.bg_fill = fill; w.weak_bg_fill = fill; w.bg_stroke = Stroke::new(1.0, line); w.fg_stroke = Stroke::new(1.0, text); w.corner_radius = r; w.expansion = 0.0;
        };
        set(&mut w.noninteractive, c.pane, c.line, c.text);
        set(&mut w.inactive, c.raised, c.line_strong, c.text);
        set(&mut w.hovered, c.hover, c.line_strong, c.strong);
        set(&mut w.active, c.press, c.accent, c.strong);
        set(&mut w.open, c.hover, c.accent, c.strong);
    });
}

/// Fonts and theme together. For tests and for the program's start.
pub fn setup(ctx: &egui::Context, theme: &Theme) { install_fonts(ctx); apply(ctx, theme) }

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(c: Color32) -> f32 { let f = |v: u8| { let v = v as f32 / 255.0; if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }; 0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b()) }
    fn contrast(a: Color32, b: Color32) -> f32 { let (a, b) = (luminance(a), luminance(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) }
    #[test]
    fn text_can_be_read_in_every_theme() {
        for p in Preset::ALL {
            let c = p.colors();
            for (name, fg, bg, least) in [("text", c.text, c.pane, 7.0), ("muted", c.muted, c.pane, 4.5), ("muted on raised", c.muted, c.raised, 4.5), ("select", c.select_text, c.select, 4.0), ("on accent", c.on_accent, c.accent, 3.4), ("title", c.title_text, c.title, 4.4), ("danger", c.danger, c.pane, 4.5), ("ok", c.ok, c.pane, 4.5), ("faint", c.faint, c.pane, 3.3)] {
                assert!(contrast(fg, bg) >= least, "{} {name}: {:.2}", p.name(), contrast(fg, bg));
            }
        }
    }
    #[test]
    fn custom_colours_sit_on_a_preset() {
        let t = Theme { custom: [("accent".to_string(), "#ff0000".to_string()), ("nonsense".into(), "x".into())].into(), ..Default::default() };
        assert_eq!(t.colors().accent, Color32::from_rgb(255, 0, 0));
        assert_eq!(t.colors().pane, Preset::Dark.colors().pane);
        assert_eq!(to_hex(parse_hex("#0a1B2c").unwrap()), "#0a1b2c");
    }
}
