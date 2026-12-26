//! Themes: the ready-made ones, and the ones that are worked out from one or two colours.
//!
//! A [`Design`] is small enough to share as one line of text. [`Design::shades`] turns it into every
//! colour of the program and moves whatever would be hard to read until it is not.
use egui::Color32;
use kit::theme::{Colors, Density, Preset, Theme, parse_hex, to_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ---------------------------------------------------------------- colour arithmetic (OKLCH)

/// Lightness 0..1, strength of colour 0..0.3, hue in turns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lch { pub l: f32, pub c: f32, pub h: f32 }
fn linear(v: u8) -> f32 { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }
fn gamma(v: f32) -> f32 { if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 } }
impl Lch {
    pub fn of(k: Color32) -> Lch {
        let (r, g, b) = (linear(k.r()), linear(k.g()), linear(k.b()));
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        let (y, a, b) = (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s);
        Lch { l: y, c: a.hypot(b), h: b.atan2(a) / std::f32::consts::TAU }
    }
    fn rgb(self) -> [f32; 3] {
        let (a, b) = (self.c * (self.h * std::f32::consts::TAU).cos(), self.c * (self.h * std::f32::consts::TAU).sin());
        let l = (self.l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m = (self.l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s = (self.l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        [4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s, -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s, -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s]
    }
    /// The nearest colour a screen can show: less strong, same lightness.
    pub fn color(mut self) -> Color32 {
        self.l = self.l.clamp(0.0, 1.0);
        for _ in 0..24 { if self.rgb().iter().all(|v| (-0.0005..=1.0005).contains(v)) { break } self.c *= 0.88 }
        let [r, g, b] = self.rgb().map(|v| (gamma(v.clamp(0.0, 1.0)) * 255.0).round() as u8);
        Color32::from_rgb(r, g, b)
    }
}
pub fn luminance(k: Color32) -> f32 { 0.2126 * linear(k.r()) + 0.7152 * linear(k.g()) + 0.0722 * linear(k.b()) }
/// How well one can be read on the other: 1 (not at all) to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 { let (a, b) = (luminance(a), luminance(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) }
/// Move `k` away from the backgrounds until it can be read on all of them.
fn readable(k: Color32, on: &[Color32], least: f32) -> Color32 {
    let worst = |k| on.iter().map(|b| contrast(k, *b)).fold(f32::MAX, f32::min);
    if worst(k) >= least { return k }
    let up = on.iter().map(|b| luminance(*b)).fold(0.0, f32::max) < 0.18;
    let mut c = Lch::of(k);
    for _ in 0..100 { c.l += if up { 0.01 } else { -0.01 }; if worst(c.color()) >= least || c.l <= 0.0 || c.l >= 1.0 { break } }
    c.color()
}

// ---------------------------------------------------------------- designs

/// What a theme is made from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Design {
    pub name: String,
    /// One of the four hand-made ones: `charcoal` (shown as Dark; the word stays for themes that were shared), `light`, `black`, `classic`. Empty: worked out.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fixed: String,
    /// The colour of the panes, and of what is selected.
    pub one: String,
    /// A second colour: the panes blend from the first into this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub two: Option<String>,
    /// 0 black, up to 0.5 dark, from there light, 1 white.
    pub light: f32,
    /// 0 grey, 1 strong.
    pub strength: f32,
    /// Single colours changed by hand, by name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub set: BTreeMap<String, String>,
}
impl Default for Design { fn default() -> Self { Design { name: "My theme".into(), fixed: String::new(), one: "#4a7fb5".into(), two: None, light: 0.25, strength: 0.5, set: BTreeMap::new() } } }

/// A blend for the panes and one for the window behind them: upper left to lower right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend { pub pane: [Color32; 2], pub window: [Color32; 2] }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shades { pub colors: Colors, pub blend: Option<Blend>, pub dark: bool }

fn fixed(name: &str) -> Option<(Preset, &'static [(&'static str, u32)])> {
    Some(match name {
        // From the picture the owner likes, with the faint and muted greys a little lighter so that they can be read.
        "charcoal" => (Preset::Dark, &[
            ("window", 0x1B1B1B), ("pane", 0x1B1B1B), ("raised", 0x242424), ("hover", 0x303030), ("press", 0x404040), ("input", 0x0A0A0A), ("line", 0x3C3C3C), ("line_strong", 0x525252), ("focus", 0xC0DEFF),
            ("text", 0xD0D0D0), ("strong", 0xF4F4F4), ("muted", 0x9A9A9A), ("faint", 0x787878), ("on_accent", 0x14202C), ("accent", 0x9CC4EE), ("accent_hover", 0xC0DEFF), ("select", 0x3A4C60), ("select_text", 0xFFFFFF), ("select_idle", 0x373737),
        ]),
        "light" => (Preset::Light, &[]),
        "black" => (Preset::Black, &[]),
        // Its red is a little too dark for its grey, the rest is the preset.
        "classic" => (Preset::Classic, &[("danger", 0xF4837C)]),
        _ => return None,
    })
}
/// The names of colours that let what is behind them shine through; they follow the others.
const SHEER: &[&str] = &["shade", "accent_soft", "ok_soft", "warn_soft", "danger_soft", "info_soft", "row_hover", "row_alt", "mark"];

impl Design {
    fn made(name: &str, one: &str, two: Option<&str>, light: f32, strength: f32) -> Design { Design { name: name.into(), one: one.into(), two: two.map(Into::into), light, strength, ..Default::default() } }
    fn hand(name: &str, key: &str) -> Design { Design { name: name.into(), fixed: key.into(), ..Default::default() } }
    pub fn preset(&self) -> Preset { fixed(&self.fixed).map(|f| f.0).unwrap_or(if self.light < 0.5 { Preset::Dark } else { Preset::Light }) }

    /// Every colour. `highlight` replaces the accent and the selection.
    pub fn shades(&self, highlight: Option<&str>) -> Shades {
        let preset = self.preset();
        let dark = preset.is_dark();
        let mut c = preset.colors();
        let mut blend = None;
        if let Some((_, own)) = fixed(&self.fixed) { for (n, v) in own { c.set(n, Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, *v as u8)); } }
        else {
            let one = Lch::of(parse_hex(&self.one).unwrap_or(Color32::GRAY));
            let two = self.two.as_deref().and_then(parse_hex).map(Lch::of);
            let (light, strength) = (self.light.clamp(0.0, 1.0), self.strength.clamp(0.0, 1.0));
            // Strong colours only where the eye does not have to work: the panes stay quiet.
            let tint = |of: Lch, l: f32, k: f32| Lch { l, c: strength * k * (of.c / 0.12).min(1.0), h: of.h }.color();
            let pane = if dark { 0.13 + light * 0.36 } else { 0.90 + (light - 0.5) * 0.19 };
            // Away from the panes: lighter on dark themes, darker on light ones.
            let d = if dark { 1.0 } else { -1.0 };
            let k = if dark { 0.075 } else { 0.045 };
            let mix = two.unwrap_or(one);
            c.pane = tint(one, pane, k);
            c.window = tint(one, pane - if dark { 0.025 } else { 0.035 }, k * 1.1);
            c.raised = tint(one, pane + if dark { 0.035 } else { -0.018 }, k);
            c.hover = tint(one, pane + d * 0.075, k * 1.1);
            c.press = tint(one, pane + d * 0.125, k * 1.2);
            c.input = tint(one, if dark { (pane - 0.055).max(0.05) } else { (pane + 0.03).min(1.0) }, k * 0.7);
            c.line = tint(one, pane + d * 0.095, k);
            c.line_strong = tint(one, pane + d * 0.19, k);
            c.select_idle = tint(mix, pane + d * 0.095, k);
            let ink = |l: f32| tint(one, if dark { l } else { 1.0 - l }, 0.022);
            (c.text, c.strong, c.muted, c.faint) = (ink(0.88), ink(0.97), ink(0.72), ink(0.60));
            let bright = |of: Lch, l: f32| Lch { l, c: (0.05 + strength * 0.13).min(of.c.max(0.02) * 1.6), h: of.h }.color();
            c.accent = bright(mix, if dark { 0.70 } else { 0.50 });
            c.select = bright(mix, if dark { 0.42 } else { 0.50 });
            if let Some(two) = two { blend = Some(Blend { pane: [c.pane, tint(two, pane, k)], window: [c.window, tint(two, pane - if dark { 0.025 } else { 0.035 }, k * 1.1)] }) }
        }
        if let Some(h) = highlight.and_then(parse_hex) { let o = Lch::of(h); c.accent = h; c.select = Lch { l: if dark { 0.44 } else { 0.50 }, ..o }.color(); }
        let own = highlight.is_some() || self.fixed.is_empty();
        for (n, v) in &self.set { if let Some(v) = parse_hex(v) && !SHEER.contains(&n.as_str()) { c.set(n, v); } }
        // What was changed by hand on a pane also ends a blend there.
        if self.set.contains_key("pane") || self.set.contains_key("window") { blend = None }
        // The title bars go with the other bars, except in Classic Composer, which has Composer's grey ones.
        if preset != Preset::Classic { if !self.set.contains_key("title") { c.title = c.raised } }
        if own || !self.set.is_empty() { mend(&mut c, blend, dark, own, &self.set) }
        if !self.set.contains_key("title_text") && (preset != Preset::Classic || self.set.contains_key("title")) { c.title_text = readable(c.strong, &[c.title], 4.5) }
        Shades { colors: c, blend, dark }
    }
    /// The same as a theme of the kit.
    pub fn theme(&self, highlight: Option<&str>, density: Density) -> (Theme, Option<Blend>) {
        let s = self.shades(highlight);
        let custom = Colors::NAMES.iter().filter(|n| !SHEER.contains(n)).filter_map(|n| Some((n.to_string(), to_hex(s.colors.get(n)?)))).collect();
        (Theme { preset: self.preset(), density, custom }, s.blend)
    }

    // ---- sharing
    /// One short line to paste anywhere.
    pub fn line(&self) -> String {
        let name: String = self.name.chars().filter(|c| !matches!(c, ';' | '=' | '\n' | '\r')).collect();
        let mut s = format!("composer-theme;name={};", name.trim());
        if self.fixed.is_empty() {
            s += &format!("one={};", self.one.trim_start_matches('#'));
            if let Some(t) = &self.two { s += &format!("two={};", t.trim_start_matches('#')) }
            s += &format!("light={};strength={};", (self.light * 100.0).round(), (self.strength * 100.0).round());
        } else { s += &format!("base={};", self.fixed) }
        for (k, v) in &self.set { s += &format!("{k}={};", v.trim_start_matches('#')) }
        s
    }
    /// Read such a line. Says what is wrong with it.
    pub fn read(line: &str) -> Result<Design, String> {
        let line = line.trim();
        let rest = line.strip_prefix("composer-theme;").ok_or("This is not a theme. A theme line starts with \"composer-theme;\".")?;
        let mut d = Design::default();
        let hex = |v: &str| parse_hex(v).map(to_hex).ok_or(format!("\"{}\" is not a color.", v.chars().take(20).collect::<String>()));
        let part = |v: &str| v.parse::<f32>().ok().filter(|v| (0.0..=100.0).contains(v)).map(|v| v / 100.0).ok_or("Lightness and strength go from 0 to 100.".to_string());
        for p in rest.split(';').filter(|p| !p.trim().is_empty()) {
            let (k, v) = p.split_once('=').ok_or("This theme line is cut off or damaged.")?;
            match (k.trim(), v.trim()) {
                ("name", v) => d.name = v.chars().filter(|c| !c.is_control()).take(40).collect(),
                ("base", v) => { fixed(v).ok_or("This theme is built on one this program does not have.")?; d.fixed = v.into() }
                ("one", v) => d.one = hex(v)?,
                ("two", v) => d.two = Some(hex(v)?),
                ("light", v) => d.light = part(v)?,
                ("strength", v) => d.strength = part(v)?,
                (k, v) if Colors::NAMES.contains(&k) => { d.set.insert(k.into(), hex(v)?); }
                _ => {} // from a newer version
            }
        }
        if d.name.is_empty() { d.name = "Shared theme".into() }
        Ok(d)
    }
    /// A random one that still looks good. `seed`: any number.
    pub fn surprise(seed: u64) -> Design {
        let mut s = seed | 1;
        let mut next = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s % 10_000) as f32 / 10_000.0 };
        let h = next();
        let two = (next() < 0.6).then(|| { let by = [0.08, 0.14, 0.33, 0.5][(next() * 4.0) as usize % 4]; to_hex(Lch { l: 0.62, c: 0.14, h: h + by }.color()) });
        Design { name: "Surprise".into(), one: to_hex(Lch { l: 0.62, c: 0.14, h }.color()), two, light: if next() < 0.8 { 0.08 + next() * 0.30 } else { 0.6 + next() * 0.35 }, strength: 0.35 + next() * 0.6, ..Default::default() }
    }
}

/// Keep everything readable, whatever was picked. A colour set by hand is left alone; the text on it moves.
fn mend(c: &mut Colors, blend: Option<Blend>, dark: bool, own: bool, set: &BTreeMap<String, String>) {
    let mut on = vec![c.pane, c.window, c.raised];
    if let Some(b) = blend { on.extend(b.pane); on.extend(b.window) }
    let mut wide = on.clone();
    wide.extend([c.hover, c.input]);
    let free = |n: &str| !set.contains_key(n);
    if free("text") { c.text = readable(c.text, &wide, 7.0) }
    if free("strong") { c.strong = readable(c.strong, &wide, 9.0) }
    if free("muted") { c.muted = readable(c.muted, &on, 4.6) }
    if free("faint") { c.faint = readable(c.faint, &on, 3.4) }
    for n in ["ok", "warn", "danger", "info"] { if free(n) && let Some(k) = c.get(n) { c.set(n, readable(k, &on, 4.6)); } }
    for n in ["blue", "sky", "teal", "green", "amber", "orange", "red", "purple", "grey"] { if free(n) && let Some(k) = c.get(n) { c.set(n, readable(k, &on, 3.2)); } }
    if own {
        if free("accent") { c.accent = readable(c.accent, &on, 3.2) }
        let away = Lch::of(c.accent);
        if free("accent_hover") { c.accent_hover = readable(Lch { l: away.l + if dark { 0.09 } else { -0.07 }, ..away }.color(), &on, 4.6) }
        if free("focus") { c.focus = c.accent_hover }
    }
    // Text on a filled button: black or white, whichever is easier to read there.
    let best = |bg| if contrast(Color32::WHITE, bg) >= contrast(Color32::from_rgb(16, 18, 22), bg) { Color32::WHITE } else { Color32::from_rgb(16, 18, 22) };
    if free("on_accent") { c.on_accent = best(c.accent) }
    if free("select_text") {
        c.select_text = best(c.select);
        if free("select") { let up = c.select_text != Color32::WHITE; let mut l = Lch::of(c.select); for _ in 0..60 { if contrast(c.select_text, c.select) >= 4.8 { break } l.l += if up { 0.01 } else { -0.01 }; c.select = l.color() } }
    }
}

/// The ones that come with the program, in the order of the swatches.
pub fn ready_made() -> Vec<Design> {
    let m = Design::made;
    vec![
        Design::hand("Dark", "charcoal"), Design::hand("Light", "light"), Design::hand("Black", "black"), Design::hand("Classic Composer", "classic"),
        m("Midnight", "#3f6fd8", None, 0.12, 0.75), m("Forest", "#3f9a5d", None, 0.17, 0.70), m("Harbor", "#2f9aa8", None, 0.18, 0.70), m("Plum", "#9a5fc4", None, 0.18, 0.70),
        m("Wine", "#c04a62", None, 0.15, 0.65), m("Walnut", "#b98242", None, 0.18, 0.60), m("Graphite", "#7c8aa0", None, 0.26, 0.45), m("Paper", "#c79a4b", None, 0.82, 0.60),
        m("Mint", "#3fae86", None, 0.88, 0.75), m("Lavender", "#8a78d8", None, 0.86, 0.75),
        m("Dusk", "#4767c9", Some("#b0568f"), 0.17, 0.90), m("Aurora", "#2b9d7c", Some("#5a5fd0"), 0.15, 0.90), m("Ember", "#a8463c", Some("#c08a3a"), 0.15, 0.85), m("Deep Sea", "#1f7f9c", Some("#2e4fb8"), 0.13, 0.95),
        m("Orchard", "#6f9a3a", Some("#2f8f86"), 0.16, 0.85), m("Sunrise", "#e0885a", Some("#c56fa8"), 0.86, 0.85), m("Sky", "#4a90e0", Some("#58b8a8"), 0.90, 0.85),
    ]
}

/// What is chosen now: a theme by name, and what goes on top of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: String,
    /// `#rrggbb`; empty: the one of the theme.
    pub highlight: String,
    pub density: Density,
    /// 1.0 is normal.
    pub size: f32,
}
/// The name of the choice that follows the computer.
pub const MATCH: &str = "Follow the Computer";
/// The name a theme has now. Settings and lines from before call two of them something else.
pub fn renewed(name: &str) -> &str { if name.eq_ignore_ascii_case("Charcoal") { "Dark" } else if name.eq_ignore_ascii_case("Match my computer") { MATCH } else if name.eq_ignore_ascii_case("Classic") { "Classic Composer" } else { name } }
impl Default for Look { fn default() -> Self { Look { theme: "Dark".into(), highlight: String::new(), density: Density::Normal, size: 1.0 } } }

#[cfg(test)]
mod tests {
    use super::*;
    fn check(d: &Design, highlight: Option<&str>) {
        let s = d.shades(highlight);
        let c = s.colors;
        let mut panes = vec![c.pane, c.raised];
        if let Some(b) = s.blend { panes.extend(b.pane) }
        for bg in panes {
            for (n, k, least) in [("text", c.text, 7.0), ("strong", c.strong, 7.0), ("muted", c.muted, 4.5), ("faint", c.faint, 3.0), ("ok", c.ok, 4.0), ("warn", c.warn, 3.8), ("danger", c.danger, 4.0), ("info", c.info, 4.0), ("accent_hover", c.accent_hover, 3.4)] {
                assert!(contrast(k, bg) >= least, "{} {highlight:?}: {n} {:.2} on {}", d.name, contrast(k, bg), to_hex(bg));
            }
        }
        assert!(contrast(c.select_text, c.select) >= 4.0, "{}: selection {:.2}", d.name, contrast(c.select_text, c.select));
        assert!(contrast(c.on_accent, c.accent) >= 3.4, "{}: button {:.2}", d.name, contrast(c.on_accent, c.accent));
        // Good, careful and bad stay green, yellow and red.
        let hue = |k| Lch::of(k).h.rem_euclid(1.0);
        assert!((0.30..0.50).contains(&hue(c.ok)) && (0.12..0.30).contains(&hue(c.warn)) && !(0.12..0.90).contains(&hue(c.danger)), "{}: ok {} warn {} danger {}", d.name, hue(c.ok), hue(c.warn), hue(c.danger));
    }
    #[test]
    fn every_ready_made_theme_can_be_read() {
        let all = ready_made();
        assert!(all.iter().filter(|d| d.fixed.is_empty()).count() >= 12 && all.iter().filter(|d| d.two.is_some()).count() >= 4);
        for d in &all { check(d, None); for h in ["#ff0000", "#00ff00", "#0000ff", "#ffff00", "#ffffff", "#000000", "#ff7a00"] { check(d, Some(h)) } }
    }
    #[test]
    fn any_two_colours_give_a_theme_that_can_be_read() {
        for one in ["#ffffff", "#000000", "#ffff00", "#0000ff", "#ff00ff", "#808080", "#00ff00"] { for two in [None, Some("#ff0000"), Some("#00ffff")] { for light in [0.0, 0.2, 0.35, 0.49, 0.5, 0.7, 1.0] { for strength in [0.0, 0.5, 1.0] {
            check(&Design { name: format!("{one} {two:?} {light} {strength}"), one: one.into(), two: two.map(Into::into), light, strength, ..Default::default() }, None);
        } } } }
        for seed in 1..300 { check(&Design { name: format!("surprise {seed}"), ..Design::surprise(seed * 7919) }, None) }
    }
    #[test]
    fn dark_has_the_colours_of_the_picture() {
        let c = ready_made()[0].shades(None).colors;
        for (n, v) in [("window", "#1b1b1b"), ("pane", "#1b1b1b"), ("input", "#0a0a0a"), ("line", "#3c3c3c"), ("accent_hover", "#c0deff")] { assert_eq!(to_hex(c.get(n).unwrap()), v, "{n}") }
        for n in ["window", "pane", "raised", "hover", "press", "line", "text", "muted", "faint"] { let k = c.get(n).unwrap(); assert!(k.r() == k.g() && k.g() == k.b(), "{n} has a tint") }
    }
    #[test]
    fn a_theme_travels_as_one_line() {
        let mut d = Design::surprise(42);
        d.name = "Shop; floor=2".into();
        d.set.insert("line".into(), "#112233".into());
        let back = Design::read(&d.line()).unwrap();
        assert_eq!((back.name.as_str(), &back.one, &back.two, &back.set), ("Shop floor2", &d.one, &d.two, &d.set));
        assert!((back.light - d.light).abs() < 0.006 && !d.line().contains('\n'));
        for bad in ["", "hello", "composer-theme;one=zzz", "composer-theme;light=900", "composer-theme;name", "composer-theme;base=other"] { assert!(Design::read(bad).is_err(), "{bad}") }
        for d in ready_made() { let r = Design::read(&d.line()).unwrap(); assert_eq!(r.shades(None), d.shades(None), "{}", d.name) }
    }
    #[test]
    fn colour_arithmetic_goes_both_ways() {
        for k in [0x336699u32, 0xff8800, 0x101010, 0xffffff] { let c = Color32::from_rgb((k >> 16) as u8, (k >> 8) as u8, k as u8); let b = Lch::of(c).color(); assert!(c.r().abs_diff(b.r()) < 2 && c.g().abs_diff(b.g()) < 2 && c.b().abs_diff(b.b()) < 2, "{c:?} {b:?}") }
    }
}
