//! Dimmers, switches and color lights (`light_v2`): brightness, colors, presets and what they turn on with; and the lights
//! of before (`light`). Names, values and sentences are Composer Pro's (`light_v2.c4d.dll`, `light.c4d.dll`), and each was
//! run on 4.3.0 and 3.4.2. The buttons of a `light_v2` are in `proxies.rs`.
use c4_ctx::c4_core::xml::Element;

use crate::proxies::{Cmp, Kind, Prm, Row, Setups, cmd, color, fixed, get, list, prm, range, row};

/// What a light can do. What it says itself counts more than its driver file.
struct Light<'a> { file: &'a Element, itself: Option<&'a Element> }
impl Light<'_> {
    fn said(&self, n: &str) -> Option<String> { self.itself.into_iter().chain([self.file]).map(|e| get(e, n)).find(|t| !t.is_empty()) }
    /// `unsaid`: what counts when nobody says it.
    fn can(&self, n: &str, unsaid: bool) -> bool { self.said(n).map_or(unsaid, |t| matches!(t.to_lowercase().as_str(), "true" | "1")) }
    fn num(&self, n: &str) -> Option<f64> { self.said(n)?.parse().ok() }
}
type Choices = Vec<(String, String)>;

/// What every light says about itself. Two of its variables hold it, as XML.
pub(crate) fn itself(variables: &Element) -> Setups {
    let mut out = Setups::new();
    for v in variables.iter("variable") {
        let (Some(id), Some(e)) = (v.attr("deviceid").and_then(|t| t.trim().parse::<i64>().ok()), v.children.first()) else { continue };
        match e.name.as_str() { "DynamicCapabilities" => out.entry(id).or_default().0 = e.clone(), "colors" => out.entry(id).or_default().1 = e.clone(), _ => {} }
    }
    out
}

/// `itself`: its abilities and its colors, as the light tells them. `levels`: its brightness presets.
pub(crate) fn rows(kind: &str, dd: &Element, file: &Element, itself: Option<&(Element, Element)>, levels: &[(i64, String)]) -> Vec<Row> {
    let me = Light { file, itself: itself.map(|s| &s.0) };
    let said = |l: &str, n: &str| dd.child(l).into_iter().flat_map(|l| &l.children).find(|c| get(c, "name") == n).map(|c| get(c, "description"));
    let mut o: Vec<Row> = vec![];
    // Only what its driver file names. The words are from there too.
    let mut add = |can: bool, key: &str, r: Row, words: &[(&str, &str)]| {
        let Some(mut text) = said(if r.cond { "conditionals" } else { "commands" }, &r.name) else { return };
        for (what, by) in words { text = text.replace(what, by) }
        o.push(Row { key: key.into(), text: text.trim().into(), no: if can { r.no } else { Some("") }, ..r });
    };
    let one = |cond: bool, name: &'static str, group: &'static str, label: &str, params: Vec<Prm>| row(cond, name, group, label, "", Cmp::No, params);
    let over = |sent: &'static str| prm("time", "Over", "INTEGER", Kind::Over).sent(sent);
    let percent = || range("percent", "Brightness", "INTEGER", 0.0, 100.0, "%").start(100.0);
    let old = kind == "light";
    let (dims, ramps) = (me.can(if old { "set_level" } else { "dimmer" }, true), me.can("ramp_level", true));

    let (is_on, is_off) = if old { ("ON", "OFF") } else { ("LOAD_ON", "LOAD_OFF") };
    let on = me.can("on_off", true);
    for (name, label) in [("ON", "Turn on"), ("OFF", "Turn off"), ("TOGGLE", "Toggle")] { add(on, &format!("cmd:{name}"), one(false, name, "Light", label, vec![]), &[]) }
    for (name, label) in [(is_on, "Is on"), (is_off, "Is off")] { add(on, &format!("cond:{name}"), one(true, name, "Light", label, vec![]), &[]) }

    // Everything comes twice, as in Composer: as fast as the light does it by itself, and over a time.
    let mut twice = |can: bool, keys: [&str; 2], name: &'static str, group, labels: [&str; 2], (what, by): (&str, &str), rate: &'static str, value: &dyn Fn(bool) -> Prm| {
        let ramp = if name == "SET_BRIGHTNESS_TARGET" { "Ramp" } else { "Ramp to" };
        add(can, keys[0], one(false, name, group, labels[0], vec![value(false)]), &[("WHAT", "Set"), ("TIME_STRING", ""), (what, by)]);
        add(can && ramps, keys[1], one(false, name, group, labels[1], vec![value(true), over(rate)]), &[("WHAT", ramp), ("TIME_STRING", "{1}"), (what, by)]);
    };
    let shown = |leave: &[i64]| -> Choices { levels.iter().filter(|l| !leave.contains(&l.0)).map(|l| (l.0.to_string(), l.1.clone())).collect() };
    let preset = |l: Choices| list("preset", "Preset", "INTEGER", l);
    const TARGET: &str = "SET_BRIGHTNESS_TARGET";
    twice(dims, ["light.set", "light.ramp"], TARGET, "Brightness", ["Set brightness", "Ramp brightness over time"], ("VALUE", "{0}"), "RATE", &|ramp| percent().sent(if ramp { "LEVEL" } else { "LIGHT_BRIGHTNESS_TARGET_PERCENT" }));
    twice(dims && !levels.is_empty(), ["light.preset", "light.preset_ramp"], TARGET, "Brightness", ["Set a brightness preset", "Ramp to a brightness preset over time"], ("VALUE", "preset '{0}'"), "RATE", &|_| preset(shown(&[10])).sent("LIGHT_BRIGHTNESS_TARGET_PRESET_ID"));
    twice(dims, ["light.var", "light.var_ramp"], "SET_BRIGHTNESS_TARGET_TO_VARIABLE", "Brightness", ["Set brightness to a variable", "Ramp brightness to a variable over time"], ("VAR_DEVICE->VARIABLE", "{0}"), "LIGHT_BRIGHTNESS_TARGET_RATE",
        &|_| prm("source", "Variable", "INTEGER", Kind::Variable(&[2, 3])).sent("LIGHT_BRIGHTNESS_VARIABLE_DEVICE_ID,LIGHT_BRIGHTNESS_VARIABLE_ID"));

    // The colors.
    let (full, white) = (me.can("supports_color", false), me.can("supports_color_correlated_temperature", false));
    let any = full || white;
    let (coldest, warmest) = (me.num("color_correlated_temperature_max").unwrap_or(20000.0), me.num("color_correlated_temperature_min").unwrap_or(1000.0));
    let kelvin = |label| range("kelvin", label, "INTEGER", warmest, coldest, "K").start(2700f64.clamp(warmest.min(coldest), coldest));
    // The light has its own presets, and there are those of the color agent. They come in any order.
    let mut own: Vec<&Element> = itself.into_iter().flat_map(|s| s.1.children_named("color")).collect();
    own.sort_by_key(|c| (get(c, "origin"), get(c, "id").parse::<i64>().unwrap_or(0)));
    let hues: Choices = own.iter().filter(|c| get(c, "id") != "10").map(|c| {
        let twin = own.iter().any(|o| get(o, "name") == get(c, "name") && get(o, "origin") != get(c, "origin"));
        (format!("{},{}", get(c, "id"), get(c, "origin")), if twin && get(c, "origin") == "2" { format!("{} (of the house)", get(c, "name")) } else { get(c, "name") })
    }).collect();
    let hue = |name, label, l: &Choices| list(name, label, "INTEGER", l.clone());
    const COLOR: &str = "SET_COLOR_TARGET";
    const RATE: &str = "LIGHT_COLOR_TARGET_RATE";
    twice(full, ["light.color", "light.color_ramp"], COLOR, "Color", ["Set the color", "Ramp the color over time"], ("COLOR", "{0}"), RATE, &|_| prm("color", "Color", "STRING", Kind::Place).sent("LIGHT_COLOR_TARGET_X,LIGHT_COLOR_TARGET_Y"));
    twice(white, ["light.cct", "light.cct_ramp"], COLOR, "Color", ["Set color temperature", "Ramp color temperature over time"], ("COLOR", "{0}K"), RATE, &|_| Prm { ty: "STRING", ..kelvin("Color temperature") }.sent("LIGHT_COLOR_TARGET_COLOR_CORRELATED_TEMPERATURE"));
    twice(any && !hues.is_empty(), ["light.color_preset", "light.color_preset_ramp"], COLOR, "Color", ["Set a color preset", "Ramp to a color preset over time"], ("COLOR", "preset \"{0}\""), RATE, &|_| hue("preset", "Preset", &hues).sent("LIGHT_COLOR_TARGET_PRESET_ID,LIGHT_COLOR_TARGET_PRESET_ORIGIN"));
    twice(any, ["light.color_var", "light.color_var_ramp"], "SET_COLOR_TARGET_TO_VARIABLE", "Color", ["Set the color to a variable", "Ramp the color to a variable over time"], ("VAR_DEVICE->VARIABLE", "{0}"), RATE,
        &|_| prm("source", "Variable", "INTEGER", Kind::Variable(&[15])).sent("LIGHT_COLOR_VARIABLE_DEVICE_ID,LIGHT_COLOR_VARIABLE_ID"));
    add(me.can("supports_brightness_stop", false), "light.stop", one(false, "SET_BRIGHTNESS_STOP", "Brightness", "Stop changing the brightness", vec![]), &[]);
    add(me.can("supports_color_stop", false), "light.color_stop", one(false, "SET_COLOR_STOP", "Color", "Stop changing the color", vec![]), &[]);

    // An old light has only these two; in a newer one they are lines of an older program.
    let newer = said("commands", TARGET).is_some();
    let level = || percent().sent("LEVEL");
    add(dims && !newer, if newer { "light.level" } else { "light.set" }, one(false, "SET_LEVEL", "Brightness", "Set brightness", vec![level()]), &[("INTEGER", "{0}")]);
    add(dims && ramps && !newer, if newer { "light.level_ramp" } else { "light.ramp" }, one(false, "RAMP_TO_LEVEL", "Brightness", "Ramp brightness over time", vec![level(), over("TIME")]), &[("INTEGER", "{0}"), ("over TIME STRING", "{1}")]);

    // What it is now, and where it is going.
    let target = me.can("supports_target", false);
    let which = |name: &str, now: &str, then: &str, words: &[(&str, &str)]| -> Prm {
        prm("which", "Which", "", Kind::InName([("CURRENT", now), ("TARGET", then)].iter().filter(|w| target || w.0 == "CURRENT").filter_map(|(w, label)| {
            let text = words.iter().fold(said("conditionals", &name.replace("{}", w))?, |t, (what, by)| t.replace(what, by));
            Some((w.to_string(), label.to_string(), text))
        }).collect()))
    };
    let mut ask = |can: bool, no: Option<&'static str>, key: &str, name: &'static str, group, label: &str, cmp, words: (&str, &str, &[(&str, &str)]), value: Prm| {
        let w = which(name, words.0, words.1, words.2);
        if matches!(&w.kind, Kind::InName(l) if l.is_empty()) { return }
        o.push(Row { key: key.into(), no: if can { no } else { Some("") }, ..row(true, name, group, label, "", cmp, vec![w, value]) });
    };
    const LEVEL: (&str, &str) = ("current brightness", "brightness target");
    const HUE: (&str, &str) = ("current color", "color target");
    let sets = me.can("set_level", true) && dims;
    ask(sets, None, "light.bright", "IS_BRIGHTNESS_{}", "Brightness", "Brightness", Cmp::All, (LEVEL.0, LEVEL.1, &[("LOGIC", "{op}"), ("INTEGER", "{1}"), ("VALUE", "{1}"), ("TYPE", "%")]), Prm { label: "", ..percent() }.sent("LIGHT_BRIGHTNESS_{}_PERCENT"));
    ask(sets && !levels.is_empty(), None, "light.bright_preset", "IS_BRIGHTNESS_{}", "Brightness", "Brightness of a preset", Cmp::All, (LEVEL.0, LEVEL.1, &[("LOGIC", "{op}"), ("VALUE", "{1}"), ("TYPE", "Preset")]), preset(shown(&[10])).sent("LIGHT_BRIGHTNESS_{}_PRESET_ID"));
    ask(full, None, "light.is_color", "IS_COLOR_{}", "Color", "Color is", Cmp::No, (HUE.0, HUE.1, &[("COLOR", "{1}")]), prm("color", "Color", "STRING", Kind::Place).sent("LIGHT_COLOR_{}_X,LIGHT_COLOR_{}_Y"));
    // Tried on both versions: without a tolerance a white is never the same, not even the one that was just set, and of the presets only those with short numbers.
    let near = itself.and_then(|s| get(&s.1, "color_trace_tolerance").parse::<f64>().ok()).unwrap_or(0.0) > 0.0;
    let never = (!near).then_some(if full { "The driver of this light does not say how far off a color may be, so the controller does not find it to be the same. Ask for a color instead." } else { "The driver of this light does not say how far off a white may be, so the controller does not find it to be the same." });
    ask(any && !hues.is_empty(), never, "light.is_preset", "IS_COLOR_{}", "Color", "Color is a preset", Cmp::No, (HUE.0, HUE.1, &[("COLOR", "preset \"{1}\"")]), hue("preset", "Preset", &hues).sent("LIGHT_COLOR_{}_PRESET_ID,LIGHT_COLOR_{}_PRESET_ORIGIN"));
    ask(white, never, "light.is_cct", "IS_COLOR_{}", "Color", "Color temperature is", Cmp::No, (HUE.0, HUE.1, &[("COLOR", "{1}K")]),
        Prm { ty: "STRING", ..kelvin("") }.sent("LIGHT_COLOR_{}_COLOR_CORRELATED_TEMPERATURE"));

    // What it turns on with: only the driver file says that this can be chosen.
    let mut add = |can: bool, key: &str, r: Row, words: &[(&str, &str)]| {
        let Some(text) = said(if r.cond { "conditionals" } else { "commands" }, &r.name) else { return };
        o.push(Row { key: key.into(), text: words.iter().fold(text, |t, (what, by)| t.replace(what, by)), no: if can { None } else { Some("") }, ..r });
    };
    const START: &str = "When it turns on";
    let pick = |on: bool, l: Choices, before: bool, last: (&str, &str)| -> Choices { l.into_iter().filter(|_| on).chain(before.then(|| (last.0.to_string(), last.1.to_string()))).collect() };
    let (at, before) = (me.can("brightness_on_mode_preset", false), me.can("brightness_on_mode_previous", false));
    let levels = |last| pick(at, shown(&[2, 10]), before, ("10", last));
    add(at || before, "light.on_mode", one(false, "SET_BRIGHTNESS_ON_MODE", START, "Choose how bright it turns on", vec![preset(levels("Previous Level")).sent("PRESET_ID")]), &[("VALUE", "{0}")]);
    add(target && (at || before), "light.is_on_mode", one(true, "IS_BRIGHTNESS_ON_MODE", START, "How bright it turns on", vec![preset(levels("Previous On")).sent("LIGHT_BRIGHTNESS_ON_MODE_PRESET_ID")]), &[("MODE", "preset \"{0}\"")]);
    let (at, before, fades) = (me.can("color_on_mode_preset", false), me.can("color_on_mode_previous", false), me.can("color_on_mode_fade", false) && !hues.is_empty());
    let colors = pick(at, hues.clone(), before, ("10,1", "Previous On"));
    let none = |id, origin| [fixed(id, "INTEGER", "0"), fixed(origin, "INTEGER", "0")];
    let with = |first: Prm, rest: Vec<Prm>| std::iter::once(first).chain(rest).collect::<Vec<_>>();
    add(any && !colors.is_empty(), "light.color_on_mode", one(false, "SET_COLOR_ON_MODE", START, "Choose the color it turns on with", with(hue("preset", "Color", &colors).sent("PRESET_ID,PRESET_ORIGIN"), none("FADE_PRESET_ID", "FADE_PRESET_ORIGIN").into())), &[("VALUE", "{0}")]);
    add(any && fades, "light.color_on_fade", one(false, "SET_COLOR_ON_MODE", START, "Choose a color for bright and one for dim", vec![hue("preset", "Bright", &hues).sent("PRESET_ID,PRESET_ORIGIN"), hue("fade", "Dim", &hues).sent("FADE_PRESET_ID,FADE_PRESET_ORIGIN")]),
        &[("VALUE", "Fade with colors {0} at the default on brightness and {1} at 1% brightness")]);
    const ASKED: &str = "LIGHT_COLOR_ON_MODE_PRESET_ID,LIGHT_COLOR_ON_MODE_PRESET_ORIGIN";
    add(any && target && !colors.is_empty(), "light.is_color_on_mode", one(true, "IS_COLOR_ON_MODE", START, "The color it turns on with", with(hue("preset", "Color", &colors).sent(ASKED), none("LIGHT_COLOR_ON_MODE_FADE_ID", "LIGHT_COLOR_ON_MODE_FADE_ORIGIN").into())), &[("MODE", "preset \"{0}\"")]);
    add(any && target && fades, "light.is_color_on_fade", one(true, "IS_COLOR_ON_MODE", START, "The colors for bright and for dim", vec![hue("preset", "Bright", &hues).sent(ASKED), hue("fade", "Dim", &hues).sent("LIGHT_COLOR_ON_MODE_FADE_ID,LIGHT_COLOR_ON_MODE_FADE_ORIGIN")]),
        &[("MODE", "Fade with colors \"{0}\" at the default on brightness and \"{1}\" at 1% brightness")]);
    if !old {
        o.push(Row { key: "light.level_is".into(), no: Some(""), ..row(true, "IS_LEVEL", "Brightness", "Brightness", "NAME level is {op} {0}%", Cmp::All, vec![Prm { label: "", ..percent() }.sent("SETTING")]) });
        return o
    }

    // The paddles and LEDs of an old light have a command each.
    o.push(Row { key: "light.bright".into(), no: if dims { None } else { Some("") }, ..row(true, "LEVEL", "Brightness", "Brightness", "the NAME level is {op} {0}%", Cmp::All, vec![Prm { label: "", ..percent() }.sent("SETTING")]) });
    let (single, double) = (me.can("has_single_led", false), me.can("has_double_led", false));
    let mut add = |can: bool, key: String, r: Row| if let Some(t) = said("commands", &r.name) { o.push(Row { key, text: t.replace("STRING", "{0}"), no: if can { None } else { Some("") }, ..r }) };
    for (can, name, label) in [(double, "SET_ALL_LED", "Set the color of all buttons"), (single || double, "SET_TOP_LED_ON", "Set the top button's color when on"), (single || double, "SET_TOP_LED_OFF", "Set the top button's color when off"), (double, "SET_BOTTOM_LED_ON", "Set the bottom button's color when on"), (double, "SET_BOTTOM_LED_OFF", "Set the bottom button's color when off")] {
        add(can, String::new(), cmd(name, "LEDs", label, "", vec![color("RGB")]));
    }
    let paddles = me.can("single_button", false) || me.can("double_button", false);
    for (name, label) in [("PUSH_TOP_BUTTON", "Press the top button"), ("RELEASE_TOP_BUTTON", "Release the top button"), ("PUSH_BOTTOM_BUTTON", "Press the bottom button"), ("RELEASE_BOTTOM_BUTTON", "Release the bottom button"), ("PUSH_TOGGLE_BUTTON", "Press the toggle button"), ("RELEASE_TOGGLE_BUTTON", "Release the toggle button")] {
        add(paddles, format!("cmd:{name}"), cmd(name, "Buttons", label, "", vec![]));
    }
    o
}

/// The buttons of a light: as it has them itself, or as many as its driver file says.
fn buttons(file: &Element, saved: Option<&Vec<String>>) -> Vec<String> {
    let names = |l: &[&str]| l.iter().map(|n| n.to_string()).collect();
    match (saved, get(file, "num_buttons").parse::<usize>().unwrap_or(0).min(12)) {
        (Some(l), _) => l.clone(),
        // Composer's own three when nobody says how many there are.
        (_, 0 | 3) => names(&["Top", "Bottom", "Toggle"]),
        (_, 2) => names(&["Top", "Bottom"]),
        (_, n) => (1..=n).map(|i| format!("Button {i}")).collect(),
    }
}

/// `(whether it can come, id, sentence, group)`
pub(crate) fn events(kind: &str, dd: &Element, file: &Element, itself: Option<&Element>, saved: Option<&Vec<String>>) -> Vec<(bool, i64, String, &'static str)> {
    let me = Light { file, itself };
    let mut o = vec![];
    if kind == "light" {
        let (one, two) = (me.can("single_button", false), me.can("double_button", false));
        let (press, release) = (me.can("has_press_events", false), me.can("has_release_events", false));
        for (n, button, has) in [(0, "top", one || two), (1, "bottom", two && !one)] {
            for (on, id, what) in [(press, 1, "pushed"), (release, 2, "released")] { o.push((has && on, id + 2 * n, format!("When NAME {button} button is {what}"), "Buttons")) }
            let (twice, thrice) = (me.can(&format!("double_tap_{button}"), false), me.can(&format!("triple_tap_{button}"), false));
            for (on, id, what) in [(has || twice, 1, "single"), (twice, 2, "double"), (thrice, 3, "triple")] { o.push((on, 5000 + 100 * n + id, format!("When NAME {button} button is {what} tapped"), "Buttons")) }
        }
        o.insert(0, (true, 5, "When NAME level changes".into(), "Light"));
    } else {
        let target = me.can("supports_target", false);
        let colors = me.can("supports_color", false) || me.can("supports_color_correlated_temperature", false);
        let (paddles, taps) = (me.can("has_button_events", true), me.can("multi_click", true));
        let buttons = buttons(file, saved);
        for e in dd.child("events").into_iter().flat_map(|l| l.children_named("event")) {
            let Ok(id) = get(e, "id").parse::<i64>() else { continue };
            let text = get(e, "description");
            match id {
                // Released, pushed, and the three taps, five to a button.
                1..=5 => for (b, name) in buttons.iter().enumerate() { o.push((paddles && (id < 3 || taps), 5000 + id + 5 * b as i64, text.replace("BTN_NAME", name), "Buttons")) },
                100 | 101 => o.push((true, 5000 + id, text, "Light")),
                // With a target it says when it starts and when it is there; without one only that the level changed.
                3001 | 3002 => o.push((target, id, text, "Light")),
                5000 => o.push((!target, id, text, "Light")),
                4001 | 4002 => o.push((colors, id, text, "Light")),
                _ => o.push((true, id, text, "Light")),
            }
        }
    }
    if me.can("hide_proxy_events", false) { for e in &mut o { e.0 = false } }
    o
}

/// Where a color of the screen (`ff8000`) lies among all colors, as X and Y. The numbers are Composer's, but only six digits:
/// the controller hands no more to the light, and a light without a tolerance is asked for exactly this number.
pub(crate) fn place(hex: &str) -> Option<(String, String)> {
    if hex.len() != 6 || !hex.is_ascii() { return None }
    let part = |i: usize| i64::from_str_radix(&hex[i..i + 2], 16).ok().map(|v| { let v = v as f64 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
    let (r, g, b) = (part(0)?, part(2)?, part(4)?);
    let (x, y, z) = (0.636958 * r + 0.1446169 * g + 0.168881 * b, 0.2627002 * r + 0.6779981 * g + 0.0593017 * b, 0.0280727 * g + 1.0609851 * b);
    let all = x + y + z;
    // Black has no color of its own: white.
    if all <= 0.0 { return place("ffffff") }
    let digits = |v: f64| format!("{v:.6}").trim_end_matches('0').to_string();
    Some((digits(x / all), digits(y / all)))
}
/// The color of the screen that comes closest to a place, at its brightest.
pub(crate) fn hex(x: &str, y: &str) -> Option<String> {
    let (x, y) = (x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok().filter(|y| *y > 0.0)?);
    let (big_x, big_z) = (x / y, (1.0 - x - y) / y);
    let rgb = [
        1.71666342779588 * big_x - 0.3556733197301399 - 0.25336808789024773 * big_z,
        -0.6666738361988866 * big_x + 1.6164557398246977 + 0.015768297096133727 * big_z,
        0.017642481784977227 * big_x - 0.042776976382753185 + 0.9422432810184306 * big_z,
    ].map(|v| v.max(0.0));
    let most = rgb.iter().copied().fold(0.0, f64::max);
    if most <= 0.0 { return None }
    Some(rgb.map(|v| { let v = v / most; let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }; format!("{:02x}", (v * 255.0).round() as i64) }).concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_keeps_its_place() {
        for c in ["ff0000", "00ff00", "0000ff", "ffffff", "ff8000", "ffb46b"] {
            let (x, y) = place(c).unwrap();
            assert_eq!(hex(&x, &y).as_deref(), Some(c), "{x}, {y}");
        }
        // Dark colors are the same color as their bright one.
        let (x, y) = place("800000").unwrap();
        assert_eq!(hex(&x, &y).as_deref(), Some("ff0000"));
        assert!(place("12").is_none() && hex("a", "b").is_none());
    }

    use crate::actions::{Proj, action_of, actions_for, build, events_for};
    use c4_ctx::{Value, json};
    fn keys(p: &Proj, id: i64) -> Vec<String> { actions_for(p, id, None).iter().filter(|a| a["disabled"].is_null()).map(|a| a["key"].as_str().unwrap().to_string()).collect() }

    /// Lines as Composer Pro writes them, in its own order and with its own types.
    #[test]
    fn lines_of_composer_open_in_the_same_fields() {
        let p = crate::sample::devices();
        let line = |cond: bool, name: &str, word: &str, l: &[(&str, &str, &str)]| {
            let l: String = l.iter().map(|(n, t, v)| format!("<param><name>{n}</name><value type=\"{t}\"><static>{v}</static></value></param>")).collect();
            if cond { format!("<deviceconditional owneridtype=\"\" owneriditem=\"-1\"><name>{name}</name>{}<params>{l}</params></deviceconditional>", if word.is_empty() { String::new() } else { format!("<conditional>{word}</conditional>") }) } else { format!("<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>{name}</command><params>{l}</params></devicecommand>") }
        };
        let two = |a: &'static str, b: &'static str| [(a, "INTEGER", "1000"), (b, "INTEGER", "1")];
        for (cond, name, word, params, key, values, said) in [
            (false, "SET_BRIGHTNESS_TARGET", "", vec![("RATE", "INTEGER", "1500"), ("LIGHT_BRIGHTNESS_TARGET_PRESET_ID", "INTEGER", "1000")], "light.preset_ramp", json!({ "preset": "1000", "time": 1500, "unit": "Milliseconds" }), "Ramp the brightness to preset 'Movie' on the NAME over 1500 Milliseconds"),
            (false, "SET_COLOR_TARGET", "", vec![("LIGHT_COLOR_TARGET_Y", "STRING", "0.292000006224586"), ("LIGHT_COLOR_TARGET_X", "STRING", "0.707999993775414")], "light.color", json!({ "color": "ff0000", "x": "0.707999993775414", "y": "0.292000006224586" }), "Set the color ( 0.708000, 0.292000 ) on the NAME"),
            (false, "SET_COLOR_TARGET", "", vec![("LIGHT_COLOR_TARGET_COLOR_CORRELATED_TEMPERATURE", "STRING", "2700"), ("LIGHT_COLOR_TARGET_RATE", "INTEGER", "2000")], "light.cct_ramp", json!({ "kelvin": 2700, "time": 2, "unit": "Seconds" }), "Ramp to the color 2700K on the NAME over 2 Seconds"),
            (false, "SET_COLOR_TARGET", "", two("LIGHT_COLOR_TARGET_PRESET_ID", "LIGHT_COLOR_TARGET_PRESET_ORIGIN").to_vec(), "light.color_preset", json!({ "preset": "1000,1" }), "Set the color preset \"Sunset\" on the NAME"),
            (false, "SET_BRIGHTNESS_TARGET_TO_VARIABLE", "", vec![("LIGHT_BRIGHTNESS_VARIABLE_DEVICE_ID", "INTEGER", "100001"), ("LIGHT_BRIGHTNESS_VARIABLE_ID", "INTEGER", "401")], "light.var", json!({ "source": "100001,401" }), "Set the brightness on the NAME = Variables->Level"),
            (false, "SET_COLOR_ON_MODE", "", vec![("PRESET_ID", "INTEGER", "10"), ("PRESET_ORIGIN", "INTEGER", "1"), ("FADE_PRESET_ID", "INTEGER", "0"), ("FADE_PRESET_ORIGIN", "INTEGER", "0")], "light.color_on_mode", json!({ "preset": "10,1" }), "Set the Color On Mode to Previous On on the NAME"),
            (false, "SET_COLOR_ON_MODE", "", vec![("PRESET_ID", "INTEGER", "1"), ("PRESET_ORIGIN", "INTEGER", "1"), ("FADE_PRESET_ID", "INTEGER", "1000"), ("FADE_PRESET_ORIGIN", "INTEGER", "2")], "light.color_on_fade", json!({ "preset": "1,1", "fade": "1000,2" }), "Set the Color On Mode to Fade with colors On Color at the default on brightness and Sunset (of the house) at 1% brightness on the NAME"),
            (true, "IS_BRIGHTNESS_TARGET", "LESS_THAN", vec![("LIGHT_BRIGHTNESS_TARGET_PRESET_ID", "INTEGER", "1000")], "light.bright_preset", json!({ "which": "TARGET", "logic": "LESS_THAN", "preset": "1000" }), "If NAME brightness target < Movie Preset"),
            (true, "IS_COLOR_CURRENT", "", two("LIGHT_COLOR_CURRENT_PRESET_ID", "LIGHT_COLOR_CURRENT_PRESET_ORIGIN").to_vec(), "light.is_preset", json!({ "which": "CURRENT", "preset": "1000,1" }), "If NAME current color is preset \"Sunset\""),
            // A line of an older program.
            (false, "SET_LEVEL", "", vec![("LEVEL", "INTEGER", "40")], "light.level", json!({ "percent": 40 }), "Set Level on the NAME to 40"),
        ] {
            let xml = line(cond, name, word, &params);
            let a = action_of(&p, if cond { 2 } else { 1 }, 51, "", &xml).unwrap_or_else(|| panic!("{key}: {xml}"));
            assert_eq!((a["key"].as_str(), &a["values"]), (Some(key), &values), "{xml}");
            assert_eq!(build(&p, 51, None, key, &values, false).unwrap().display, said);
        }
        // Another color gets its own numbers.
        assert!(build(&p, 51, None, "light.color", &json!({ "color": "0000ff", "x": "0.7", "y": "0.3" }), false).unwrap().display.contains("( 0.1"));
    }

    #[test]
    fn a_light_offers_what_it_can_do() {
        let p = crate::sample::devices();
        let (all, switch, old) = (keys(&p, 51), keys(&p, 55), keys(&p, 53));
        for k in ["cmd:ON", "light.set", "light.color", "light.color_preset", "light.color_var", "light.on_mode", "light.is_cct", "light.is_color_on_fade", "px:SET_ALL_LED"] { assert!(all.iter().any(|a| a == k), "{k}: {all:?}") }
        assert!(!all.iter().any(|k| k == "light.level" || k == "cmd:RAMP_TO_PRESET"), "{all:?}");
        assert_eq!(switch, ["cmd:ON", "cmd:OFF", "cmd:TOGGLE"]);
        assert!(["light.set", "light.ramp", "light.bright", "cond:ON", "px:SET_TOP_LED_ON", "cmd:PUSH_TOP_BUTTON"].iter().all(|k| old.iter().any(|o| o == k)), "{old:?}");
        let ids = |p: &Proj, id: i64| events_for(p, id, None).iter().filter_map(|e: &Value| e["id"].as_i64()).collect::<Vec<_>>();
        assert_eq!(ids(&p, 51), [5100, 3001, 4001, 5001, 5006, 5002, 5007, 5003, 5008]);
        assert_eq!(ids(&p, 55), [5000, 5100]);
        assert_eq!(ids(&p, 53), [5, 1, 2, 5001, 5002, 3, 4, 5101]);
        // An old light is dimmed with the command it knows.
        assert!(build(&p, 53, None, "light.ramp", &json!({ "percent": 10, "time": 3, "unit": "Seconds" }), false).unwrap().xml.contains("RAMP_TO_LEVEL"));
    }

    #[test]
    fn a_line_the_light_no_longer_offers_can_still_be_changed() {
        let mut p = crate::sample::devices();
        let old = build(&p, 51, None, "light.level", &json!({ "percent": 40 }), false).unwrap();
        p.code = std::sync::Arc::new(vec![crate::script::Script { device_id: 1, event_id: 1, steps: vec![crate::script::Line::new(1, 51, old.display, old.xml)], off: false }]);
        assert!(keys(&p, 51).iter().any(|k| k == "light.level"));
    }
}
