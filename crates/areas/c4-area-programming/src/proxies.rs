//! What each kind of device can do, when its driver file does not say it: contacts, relays, locks,
//! thermostats, blinds, shades, fans, alarm partitions and keypads (picture and sound: `av.rs`, lights: `light.rs`). Names, parameters,
//! types and event numbers are the ones Composer Pro 4.3.0 itself uses for these controls.
use std::collections::HashMap;

use c4_ctx::c4_core::cmd_param;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{AreaError, AreaResult, Value, json};

use crate::actions::Declared;
use crate::model::CmdCond;
use crate::tables::LOGIC;

pub enum Kind {
    /// Sent as it is, never shown.
    Fixed(String),
    /// `(value, label)`
    List(Vec<(String, String)>),
    Range { min: f64, max: f64, whole: bool, unit: &'static str, start: Option<f64> },
    /// Shown in degrees, sent in tenths of a kelvin. The controller rounds both sides to whole degrees before it compares (tried on 4.3.0 in both scales).
    Kelvin { min: f64, max: f64, fahrenheit: bool, halves: bool, start: Option<f64> },
    Color,
    Text,
    /// A text the controller spoils when it has one of the signs & < >, and what to say then.
    Plain(&'static str),
    /// Whole seconds up to this many. Sent in milliseconds.
    Seconds(f64),
    /// How long: a number and its unit. Sent in milliseconds.
    Over,
    /// Sent empty. A stored line may have anything there.
    Unsaid,
    /// A color, sent as its place among all colors (X and Y).
    Place,
    /// A part of the names, where they say `{}`: `(value, label, the sentence with it)`.
    InName(Vec<(String, String, String)>),
    /// A variable of one of these types. Who asks for the rows puts in the list.
    Variable(&'static [i64]),
}
pub struct Prm {
    pub name: &'static str, pub label: &'static str, pub ty: &'static str, pub kind: Kind,
    /// What it is sent as, when its field has another name. With several names the choice `1000,1` is sent as two values;
    /// one without a name is only the owner of the line.
    pub sent: &'static str,
}
impl Prm {
    pub(crate) fn sent(self, sent: &'static str) -> Prm { Prm { sent, ..self } }
    /// The number its field begins with.
    pub(crate) fn start(mut self, at: f64) -> Prm { if let Kind::Range { start, .. } = &mut self.kind { *start = Some(at) } self }
    fn names(&self) -> Vec<&'static str> { if self.sent.is_empty() { vec![self.name] } else { self.sent.split(',').collect() } }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Cmp {
    No, Equal, All,
    /// This word is stored with it, and nobody picks it.
    Word(&'static str),
    /// The comparison is the end of the name (`CURRENT_VOLUME_LTE`), these in the order of `LOGIC`. One word is stored with all of them.
    Ending(&'static [&'static str]),
    /// The same, and the whole name is the word that is stored with it. Without endings there is nothing to compare.
    Twice(&'static [&'static str]),
}
impl Cmp {
    fn choices(self) -> usize { match self { Cmp::No | Cmp::Word(_) => 0, Cmp::Equal => 2, Cmp::All => 6, Cmp::Ending(e) | Cmp::Twice(e) => e.len() } }
}
pub struct Row {
    pub key: String,
    pub name: String,
    pub cond: bool,
    pub group: &'static str,
    pub label: String,
    /// With NAME, `{0}`, `{1}` (the shown parameters in order; `{#0}` is what is sent), `{op}` and `{button}`.
    /// `[1: after {1} seconds]` is only said when there is a `{1}`, and then nobody has to give it. `{rest}`: all the choices that may be left open and were not.
    pub text: String,
    pub cmp: Cmp,
    pub params: Vec<Prm>,
    /// Why this device cannot do it. Without words it is only there to read lines that have it already.
    pub no: Option<&'static str>,
    /// An agent's line belongs to one entry of its list: the field that picks it, or `1`.
    pub owner: &'static str,
}

pub(crate) fn prm(name: &'static str, label: &'static str, ty: &'static str, kind: Kind) -> Prm { Prm { name, label, ty, kind, sent: "" } }
pub(crate) fn list(name: &'static str, label: &'static str, ty: &'static str, l: Vec<(String, String)>) -> Prm { prm(name, label, ty, Kind::List(l)) }
pub(crate) fn fixed(name: &'static str, ty: &'static str, v: &str) -> Prm { prm(name, "", ty, Kind::Fixed(v.into())) }
pub(crate) fn range(name: &'static str, label: &'static str, ty: &'static str, min: f64, max: f64, unit: &'static str) -> Prm { prm(name, label, ty, Kind::Range { min, max, whole: ty == "INTEGER", unit, start: None }) }
pub(crate) fn color(name: &'static str) -> Prm { prm(name, "Color", "STRING", Kind::Color) }
pub(crate) fn row(cond: bool, name: &'static str, group: &'static str, label: &str, text: &str, cmp: Cmp, params: Vec<Prm>) -> Row {
    Row { key: String::new(), name: name.into(), cond, group, label: label.into(), text: text.into(), cmp, params, no: None, owner: "" }
}
pub(crate) fn cmd(name: &'static str, group: &'static str, label: &str, text: &str, params: Vec<Prm>) -> Row { row(false, name, group, label, text, Cmp::No, params) }
pub(crate) fn is(name: &'static str, group: &'static str, label: &str, text: &str) -> Row { row(true, name, group, label, text, Cmp::No, vec![]) }

/// Reads `<x>` below an element, or its attribute `x`.
pub(crate) fn get(e: &Element, n: &str) -> String { e.child_text(n).map(str::trim).map(str::to_string).or_else(|| e.attr(n).map(str::to_string)).unwrap_or_default() }
pub(crate) fn yes(e: &Element, n: &str) -> bool { matches!(get(e, n).to_lowercase().as_str(), "true" | "1") }
pub(crate) fn num(e: &Element, n: &str) -> Option<f64> { get(e, n).parse().ok() }
fn csv(s: &str) -> Vec<(String, String)> { s.split(',').map(str::trim).filter(|x| !x.is_empty()).map(|x| (x.to_string(), x.to_string())).collect() }
fn counted(s: &str) -> Vec<(String, String)> { std::iter::once("Off").chain(s.split(',').map(str::trim).filter(|x| !x.is_empty())).enumerate().map(|(i, x)| (i.to_string(), x.to_string())).collect() }

/// The units of a time, and how many milliseconds they have.
const UNITS: [(&str, i64); 2] = [("Seconds", 1000), ("Milliseconds", 1)];
/// What is stored with every comparison that has it in its name: Composer's own conversion makes this word of anything it does not know.
pub(crate) const ONE_FOR_ALL: &str = "GREATER_THAN_OR_EQUAL";

/// The control a proxy is drawn with in Composer.
pub fn control(d: &Declared, id: i64) -> String {
    d.data.get(&id).map(|e| get(e, "control")).unwrap_or_default().trim_end_matches(".c4i").to_string()
}
/// Many say what they can do when they are asked (`asks`): `(setup, state)`. A light says it in two of its variables: `(abilities, colors)`,
/// and the codes of an infrared device are in its driver file.
pub type Setups = HashMap<i64, (Element, Element)>;
pub const NO_BUTTONS: &str = "This keypad has no buttons yet. Set them up in its properties first.";
/// What this kind is asked about itself: the question, and the part of the answer that counts. The first one says what it can do.
pub fn asks(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "thermostatV2" => &[("GET_SETUP", "thermostat_setup"), ("GET_STATE", "thermostat_state")],
        "blind" => &[("GET_SETUP", "blind_setup"), ("GET_STATE", "blind_state")],
        "uidevice" => &[("GET_SETUP", "display_device_setup"), ("GET_STATE", "uidevice_state")],
        "uidevice_glassedge" => &[("GET_SETUP", "uidevice_glassedge_setup")],
        "intercom" => &[("GET_DEVICE_STATE", "device_props")],
        "doorstation" => &[("GET_PROPERTIES", "properties")],
        // What can be listened to and watched in it.
        "room" => &[("GET_AUDIO_DEVICES", "sources"), ("GET_VIDEO_DEVICES", "sources")],
        "camera" => &[("GET_PROPERTIES", "camera_properties"), ("GET_PRESETS", "c4soap")],
        "pool" => &[("GET_SETUP", "pool_setup"), ("GET_PROPERTIES", "pool_properties")],
        // The events a driver made while it ran. Those of its file it does not say.
        "lua_gen" => &[("GET_EVENTS", "events")],
        _ => &[],
    }
}

/// Gives every row its own key.
pub(crate) fn keyed(o: &mut [Row]) {
    let mut seen: HashMap<(bool, String), usize> = HashMap::new();
    for r in o {
        if r.key.is_empty() {
            let n = seen.entry((r.cond, r.name.clone())).or_default();
            r.key = format!("{}:{}{}", if r.cond { "pxc" } else { "px" }, r.name, if *n > 0 { format!(":{n}") } else { String::new() });
            *n += 1;
        }
        for l in r.label.get_mut(0..1).into_iter() { l.make_ascii_uppercase() }
    }
}
/// Everything offered for one item.
pub fn rows(d: &Declared, setups: &Setups, id: i64) -> Vec<Row> {
    let Some(dd) = d.data.get(&id) else { return vec![] };
    let none = Element::default();
    let cap = dd.child("capabilities").unwrap_or(&none);
    let mut o: Vec<Row> = vec![];
    let kind = control(d, id);
    match kind.as_str() {
        "control4_contactsingle" => o.extend([is("IS_OPEN", "Contact", "Is open", "NAME opened"), is("IS_CLOSED", "Contact", "Is closed", "NAME closed")]),
        "control4_relaysingle" => o.extend([
            cmd("OPEN", "Relay", "Open", "Turn the NAME off", vec![]), cmd("CLOSE", "Relay", "Close", "Turn the NAME on", vec![]), cmd("TOGGLE", "Relay", "Toggle", "Toggle the NAME", vec![]),
            is("IS_OPEN", "Relay", "Is open", "NAME is opened"), is("IS_CLOSED", "Relay", "Is closed", "NAME is closed"),
        ]),
        "lock" => o.extend([
            cmd("UNLOCK", "Lock", "Unlock", "Unlock the NAME", vec![]), cmd("LOCK", "Lock", "Lock", "Lock the NAME", vec![]), cmd("TOGGLE", "Lock", "Toggle", "Toggle the NAME", vec![]),
            is("IS_LOCKED", "Lock", "Is locked", "NAME is locked"), is("IS_UNLOCKED", "Lock", "Is unlocked", "NAME is unlocked"), is("IS_FAULT", "Lock", "Has a fault", "NAME is fault"),
            is("IS_BATTERY_NORMAL", "Lock", "Battery is normal", "NAME is battery normal"), is("IS_BATTERY_WARNING", "Lock", "Battery is low", "NAME is battery warning"), is("IS_BATTERY_CRITICAL", "Lock", "Battery is critical", "NAME is battery critical"),
        ]),
        "thermostatV2" => if let Some((setup, state)) = setups.get(&id) { thermostat(&mut o, setup, state) },
        "blindV2" => blinds(&mut o, cap),
        "blind" => shade(&mut o, cap, setups.get(&id).map(|s| &s.0)),
        "fan" => fan(&mut o, cap),
        "security" => security(&mut o, cap),
        "securitypanel" => o.push(is("IN_TROUBLE", "Alarm", "Is in trouble", "NAME is in a TROUBLE state")),
        "keypad_proxy" => match d.keypads.get(&id) {
            Some(b) => keypad(&mut o, cap, b),
            None => o.push(Row { no: Some(NO_BUTTONS), ..cmd("KEYPAD_BUTTON_ACTION", "Buttons", "Press a button", "Press a button on the NAME", vec![]) }),
        },
        "control4_keypad" => old_keypad(&mut o, &old_buttons(cap)),
        "light_v2" | "light" => {
            o = crate::light::rows(&kind, dd, cap, setups.get(&id), d.levels.get(&id).map_or(&[], |l| &l[..]));
            if let Some(b) = d.buttons.get(&id).filter(|_| kind == "light_v2") { light_buttons(&mut o, cap, &b.iter().enumerate().map(|(i, n)| (i as i64, n.clone())).collect::<Vec<_>>()) }
        }
        k if crate::av::knows(k) => {
            o = crate::av::rows(k, dd, cap);
            // The keys a driver made itself for the remote on the screens. A script sends them the same way.
            for b in cap.iter("button").filter(|b| matches!(get(b, "type").as_str(), "" | "PROXY")) {
                let name = get(b, "command");
                let said = Some(get(b, "name")).filter(|t| !t.is_empty()).unwrap_or_else(|| name.clone());
                if !name.is_empty() && !o.iter().any(|r| r.name == name) { o.push(Row { name, ..cmd("", "Keys of this driver", &said, &format!("Send '{said}' to NAME"), vec![]) }) }
            }
        }
        k => {
            o = crate::screens::rows(k, cap, setups.get(&id));
            o.extend(crate::hardware::rows(k, cap, setups.get(&id)));
            o.extend(crate::controllers::rows(k, dd, cap, setups.get(&id).map(|s| &s.0)));
        }
    }
    let by_number = matches!(kind.as_str(), "control4_contactsingle" | "control4_relaysingle" | "lock" | "thermostatV2" | "blindV2" | "blind" | "fan" | "security" | "securitypanel" | "keypad_proxy" | "control4_keypad");
    // The driver's own words win; it lists them by number, in this order.
    for (listed, one, cond) in [("commands", "command", false), ("conditionals", "conditional", true)] {
        let Some(l) = dd.child(listed).filter(|_| by_number) else { continue };
        for (i, r) in o.iter_mut().filter(|r| r.cond == cond && r.params.is_empty()).enumerate() {
            let said = l.children_named(one).find(|c| get(c, "name") == r.name || get(c, "name").is_empty() && get(c, "id") == i.to_string()).map(|c| get(c, "description")).unwrap_or_default();
            if !said.is_empty() { r.label = crate::actions::name_in(&said, "it").replace("the it", "it"); r.text = said }
        }
    }
    keyed(&mut o);
    // Some drivers of keypads and lights only want their own words on the screen. The device has these flags too, for its part.
    let hidden = |n: &[&str]| matches!(control(d, id).as_str(), "keypad_proxy" | "light_v2") && n.iter().any(|n| yes(cap, n) || setups.get(&id).is_some_and(|s| yes(&s.0, n)));
    let (commands, conditions) = (hidden(&["hide_proxy_commands"]), hidden(&["hide_proxy_conditionals", "hide_proxy_conditionals_loops"]));
    for r in o.iter_mut().filter(|r| if r.cond { conditions } else { commands }) { r.no = Some("") }
    o
}

/// In the order and with the sentences of Composer's page.
fn thermostat(o: &mut Vec<Row>, s: &Element, state: &Element) {
    const G: &str = "Thermostat";
    let f = !get(state, "scale").to_uppercase().starts_with('C');
    let (x, letter, scale, unit) = if f { ("f", "F", "FAHRENHEIT", "\u{b0}F") } else { ("c", "C", "CELSIUS", "\u{b0}C") };
    let (heat, cool, single) = (yes(s, "can_heat"), yes(s, "can_cool"), yes(s, "has_single_setpoint"));
    let (humid, dry) = (yes(s, "can_humidify"), yes(s, "can_dehumidify"));
    let of = |what: &str, part: &str| num(s, &format!("{what}_{part}_{x}"));
    // Many only keep whole degrees. It begins where the thermostat stands now.
    let whole = |what: &str| of(what, "resolution").is_none_or(|r| r.fract() == 0.0);
    let now = |what: &str| Some(num(state, &format!("{what}_{x}")).unwrap_or(if f { 70.0 } else { 21.0 }));
    let limits = |what: &str| { let (a, b) = if what.starts_with("setpoint") { if f { (40.0, 99.0) } else { (4.0, 37.0) } } else { (-40.0, if f { 120.0 } else { 50.0 }) }; (of(what, "min").unwrap_or(a), of(what, "max").unwrap_or(b)) };
    let to = |what: &str| { let (min, max) = limits(what); prm(scale, "To", "STRING", Kind::Range { min, max, whole: whole(what), unit, start: now(what) }) };
    let degrees = |what: &str| { let (min, max) = limits(what); vec![prm("TEMPERATURE", "Temperature", "FLOAT", Kind::Kelvin { min, max, fahrenheit: f, halves: !whole(what), start: now(what) })] };
    let on_off = || csv("On,Off");

    if yes(s, "can_change_scale") { o.push(cmd("SET_SCALE", G, "Set the scale", "Set the units scale on NAME to {0}", vec![list("SCALE", "To", "STRING", csv("Fahrenheit,Celsius"))])) }
    let points = [(heat && !single, "setpoint_heat", "heat ", ["SET_SETPOINT_HEAT", "INC_SETPOINT_HEAT", "DEC_SETPOINT_HEAT"]), (cool && !single, "setpoint_cool", "cool ", ["SET_SETPOINT_COOL", "INC_SETPOINT_COOL", "DEC_SETPOINT_COOL"]), (single, "setpoint_single", "", ["SET_SETPOINT_SINGLE", "INC_SETPOINT_SINGLE", "DEC_SETPOINT_SINGLE"])];
    for (_, what, w, name) in points.iter().filter(|p| p.0) { o.push(cmd(name[0], G, &format!("Set the {w}setpoint"), &format!("Set the {}setpoint on NAME to {{0}}{letter}", if w.is_empty() { "single " } else { w }), vec![to(what)])) }
    for (_, what, w, name) in points.iter().filter(|p| p.0) {
        let by = short(of(what, "resolution").unwrap_or(1.0));
        o.push(cmd(name[1], G, &format!("Raise the {w}setpoint"), &format!("Increment the {w}setpoint on NAME by {by} degree"), vec![]));
        o.push(cmd(name[2], G, &format!("Lower the {w}setpoint"), &format!("Decrement the {w}setpoint on NAME by {by} degree"), vec![]));
        // Tried on 4.3.0. Where the controller counts itself it is right.
        if single && yes(s, "can_inc_dec_setpoints") && let Some(r) = o.last_mut() { r.no = Some("This thermostat would be told to lower its heat setpoint instead. Set the setpoint to a value.") }
    }
    let mode = |csv_of: &str, name: &'static str, what: &str| { let l = csv(&get(s, csv_of)); (!l.is_empty()).then(|| cmd(name, G, &format!("Set the {what}"), &format!("Set the {} on NAME to {{0}}", if what == "mode" { "system mode" } else { what }), vec![list("MODE", "To", "STRING", l)])) };
    o.extend([mode("hvac_modes", "SET_MODE_HVAC", "mode"), mode("fan_modes", "SET_MODE_FAN", "fan mode"), mode("hold_modes", "SET_MODE_HOLD", "hold mode")].into_iter().flatten());
    if yes(s, "can_lock_buttons") { o.push(cmd("SET_BUTTONS_LOCK", G, "Lock its buttons", "Set buttons locked on NAME to {0}", vec![list("LOCKED", "To", "STRING", on_off())])) }
    if yes(s, "can_lock_screen") { o.extend(mode("lock_screen_modes", "SET_LOCK_SCREEN_MODE", "lock screen mode")) }
    if yes(s, "has_vacation_mode") { o.push(cmd("SET_VACATION_MODE", G, "Set vacation mode", "Set vacation mode on NAME to {0}", vec![list("MODE", "To", "STRING", on_off())])) }
    o.extend(mode("humidity_modes", "SET_MODE_HUMIDITY", "humidity mode"));
    let damp = [(humid, "Humidify", ["SET_SETPOINT_HUMIDIFY", "INC_SETPOINT_HUMIDIFY", "DEC_SETPOINT_HUMIDIFY"], "IF_HUMIDIFY_SETPOINT"), (dry, "Dehumidify", ["SET_SETPOINT_DEHUMIDIFY", "INC_SETPOINT_DEHUMIDIFY", "DEC_SETPOINT_DEHUMIDIFY"], "IF_DEHUMIDIFY_SETPOINT")];
    let damp_at = |w: &str| { let n = |part: &str| num(s, &format!("setpoint_{}_{part}", w.to_lowercase())); (n("min").unwrap_or(0.0), n("max").unwrap_or(100.0), n("resolution").unwrap_or(1.0), num(state, &format!("setpoint_{}", w.to_lowercase()))) };
    for (_, w, name, _) in damp.iter().filter(|d| d.0) { let (min, max, _, start) = damp_at(w); o.push(cmd(name[0], G, &format!("Set the {} setpoint", w.to_lowercase()), &format!("Set the {w} setpoint on NAME to {{0}}"), vec![prm("SETPOINT", "To", "INTEGER", Kind::Range { min, max, whole: true, unit: "%", start })])) }
    for (_, w, name, _) in damp.iter().filter(|d| d.0) {
        let (w, by) = (w.to_lowercase(), short(damp_at(w).2));
        o.push(cmd(name[1], G, &format!("Raise the {w} setpoint"), &format!("Increment the {w} setpoint on NAME by {by}"), vec![]));
        o.push(cmd(name[2], G, &format!("Lower the {w} setpoint"), &format!("Decrement the {w} setpoint on NAME by {by}"), vec![]));
    }
    let presets = csv(&get(s, "preset_names"));
    if !presets.is_empty() { o.push(cmd("SET_PRESET", G, "Set a preset", "Set the Preset on NAME to {0}", vec![list("NAME", "Preset", "STRING", presets.clone())])) }

    o.push(row(true, "IF_TEMPERATURE", G, "The temperature", &format!("Temperature on NAME is {{op}} {{0}}{letter}"), Cmp::All, degrees("current_temperature")));
    for (can, what, name, w) in [(heat, "setpoint_heat", "IF_HEAT_SETPOINT", "Heat"), (cool, "setpoint_cool", "IF_COOL_SETPOINT", "Cool"), (single, "setpoint_single", "IF_SINGLE_SETPOINT", "Single")] {
        if can { o.push(row(true, name, G, &format!("The {} setpoint", w.to_lowercase()), &format!("the {w} setpoint on NAME is {{op}} {{0}}{letter}"), Cmp::All, degrees(what))) }
    }
    let state = |csv_of: &str, name: &'static str, param: &'static str, label: &str, w: &str| { let l = csv(&get(s, csv_of)); (!l.is_empty()).then(|| row(true, name, G, label, &format!("the {w} on NAME is {{0}}"), Cmp::No, vec![list(param, "Is", "STRING", l)])) };
    o.extend([state("hvac_modes", "IF_HVAC_MODE", "MODE", "Mode", "HVAC mode"), state("fan_modes", "IF_FAN_MODE", "MODE", "Fan mode", "Fan mode"), state("hold_modes", "IF_HOLD_MODE", "MODE", "Hold mode", "Hold mode"),
        state("hvac_states", "IF_HVAC_STATE", "STATE", "What it is doing", "HVAC state"), state("fan_states", "IF_FAN_STATE", "STATE", "What the fan is doing", "Fan state")].into_iter().flatten());
    if yes(s, "has_vacation_mode") { o.push(row(true, "IF_VACATION_MODE", G, "Vacation mode", "the Vacation mode on NAME is {0}", Cmp::No, vec![list("MODE", "Is", "STRING", on_off())])) }
    if yes(s, "has_humidity") { o.push(row(true, "IF_HUMIDITY", G, "Humidity", "the Humidity on NAME is {op} {0}%", Cmp::All, vec![range("HUMIDITY", "Humidity", "INTEGER", 0.0, 100.0, "%")])) }
    o.extend([state("humidity_modes", "IF_HUMIDITY_MODE", "MODE", "Humidity mode", "Humidity mode"), state("humidity_states", "IF_HUMIDITY_STATE", "STATE", "What it does about the humidity", "Humidity state")].into_iter().flatten());
    for (_, w, _, name) in damp.iter().filter(|d| d.0) { o.push(row(true, name, G, &format!("The {} setpoint", w.to_lowercase()), &format!("the {w} setpoint on NAME is {{op}} {{0}}"), Cmp::All, vec![range("SETPOINT", "Setpoint", "INTEGER", 0.0, 100.0, "%")])) }
    if yes(s, "has_outdoor_temperature") { o.push(row(true, "IF_OUTDOOR_TEMPERATURE", G, "The temperature outside", &format!("the Outdoor Temperature on NAME is {{op}} {{0}}{letter}"), Cmp::All, degrees("outdoor_temperature"))) }
    if !presets.is_empty() { o.push(row(true, "IF_PRESET", G, "Preset", "the Preset on NAME is {0}", Cmp::No, vec![list("PRESET", "Is", "STRING", presets)])) }
}
fn blinds(o: &mut Vec<Row>, c: &Element) {
    let presets = |n: &str| (1..=num(c, n).unwrap_or(0.0) as i64).map(|i| (i.to_string(), format!("Preset {i}"))).collect::<Vec<_>>();
    let level = || range("LEVEL", "To", "INTEGER", 0.0, 100.0, "%");
    let value = || range("VALUE", "Level", "INTEGER", 0.0, 100.0, "%");
    if yes(c, "has_blinds") {
        o.extend([cmd("BLINDS_OPEN", "Blinds", "Open", "Open NAME Blinds", vec![]), cmd("BLINDS_CLOSE", "Blinds", "Close", "Close NAME Blinds", vec![]), cmd("BLINDS_TOGGLE", "Blinds", "Toggle", "Toggle NAME Blinds", vec![])]);
        if yes(c, "can_stop_blinds") { o.push(cmd("BLINDS_STOP", "Blinds", "Stop", "Stop NAME Blinds", vec![])) }
        o.extend([is("BLINDS_OPEN", "Blinds", "Are open", "NAME blinds are open"), is("BLINDS_CLOSED", "Blinds", "Are closed", "NAME blinds are closed")]);
        if yes(c, "can_designate_blinds_level") {
            o.push(cmd("BLINDS_GOTO_LEVEL", "Blinds", "Set the level", "Set NAME Blinds Level to {0}", vec![level()]));
            o.push(row(true, "BLINDS_LEVEL", "Blinds", "Level", "NAME Blinds Level {op} {0}", Cmp::All, vec![value()]));
        }
        let p = presets("blinds_preset_count");
        if !p.is_empty() {
            o.push(cmd("BLINDS_GOTO_PRESET", "Blinds", "Go to a preset", "NAME Go To Blinds Preset {0}", vec![list("PRESET", "Preset", "INTEGER", p.clone())]));
            o.push(row(true, "BLINDS_AT_PRESET", "Blinds", "Preset", "NAME Blinds Preset {op} {0}", Cmp::Equal, vec![list("VALUE", "Preset", "INTEGER", p)]));
        }
    }
    if yes(c, "has_louvers") {
        o.extend([cmd("LOUVERS_OPEN", "Louvers", "Open the louvers", "Open NAME Louvers", vec![]), cmd("LOUVERS_CLOSE", "Louvers", "Close the louvers", "Close NAME Louvers", vec![]), cmd("LOUVERS_TOGGLE", "Louvers", "Toggle the louvers", "Toggle NAME Louvers", vec![])]);
        if yes(c, "can_stop_louvers") { o.push(cmd("LOUVERS_STOP", "Louvers", "Stop the louvers", "Stop NAME Louvers", vec![])) }
        o.extend([is("LOUVERS_OPEN", "Louvers", "Louvers are open", "NAME louvers are open"), is("LOUVERS_CLOSED", "Louvers", "Louvers are closed", "NAME louvers are closed")]);
        if yes(c, "can_designate_louvers_level") {
            o.push(cmd("LOUVERS_GOTO_LEVEL", "Louvers", "Set the louver level", "Set NAME Louvers Level to {0}", vec![level()]));
            o.push(row(true, "LOUVERS_LEVEL", "Louvers", "Louver level", "NAME Louvers Level {op} {0}", Cmp::All, vec![value()]));
        }
        let p = presets("louvers_preset_count");
        if !p.is_empty() {
            o.push(cmd("LOUVERS_GOTO_PRESET", "Louvers", "Go to a louver preset", "NAME Go To Louvers Preset {0}", vec![list("PRESET", "Preset", "INTEGER", p.clone())]));
            o.push(row(true, "LOUVERS_AT_PRESET", "Louvers", "Louver preset", "NAME Louvers Preset {op} {0}", Cmp::Equal, vec![list("VALUE", "Preset", "INTEGER", p)]));
        }
    }
}
/// A newer shade (`blind`) says itself what it can do (`GET_SETUP`); its driver file has the same words.
fn shade(o: &mut Vec<Row>, c: &Element, setup: Option<&Element>) {
    let has = |n: &str| yes(setup.unwrap_or(c), n);
    let (lo, hi) = match setup.and_then(|s| s.child("levels")) {
        Some(l) => (num(l, "minimum").unwrap_or(0.0), num(l, "maximum").unwrap_or(100.0)),
        None => {
            let (a, b) = (num(c, "level_closed").unwrap_or(0.0), num(c, "level_open").unwrap_or(100.0));
            // Some close at both ends.
            let far = num(c, "level_closed_secondary").filter(|_| yes(c, "has_level_closed_secondary")).unwrap_or(b);
            (a.min(b).min(far), a.max(b).max(far))
        }
    };
    let level = |name, label| range(name, label, "INTEGER", lo, hi, "%");
    let mut presets: Vec<(String, String)> = setup.and_then(|s| s.child("presets")).map(|l| l.children_named("preset").map(|p| (get(p, "id"), get(p, "name"))).collect()).unwrap_or_default();
    if presets.is_empty() { presets = vec![("1".into(), "Open".into()), ("2".into(), "Closed".into())] }
    let to = |key: &str, label: &str, id: &str, said: &str| Row { key: format!("px:{key}"), ..cmd("SET_LEVEL_TARGET", "Shade", label, &format!("Set the blind target level on NAME to {said}"), vec![fixed("LEVEL_TARGET_PRESET_ID", "INTEGER", id)]) };
    o.extend([to("OPEN", "Open", "1", "Open"), to("CLOSE", "Close", "2", "Closed"), cmd("TOGGLE", "Shade", "Toggle", "Toggle the NAME", vec![])]);
    if has("can_stop") { o.push(cmd("STOP", "Shade", "Stop", "Stop the NAME", vec![])) }
    if has("level_discrete_control") { o.push(cmd("SET_LEVEL_TARGET", "Shade", "Set the level", "Set the blind target level on NAME to {0}", vec![level("LEVEL_TARGET", "To")])) }
    if presets.len() > 2 { o.push(Row { key: "px:LEVEL_TARGET_PRESET_ID".into(), ..cmd("SET_LEVEL_TARGET", "Shade", "Go to a preset", "Set the blind target level on NAME to {0}", vec![list("LEVEL_TARGET_PRESET_ID", "Preset", "INTEGER", presets.clone())]) }) }
    o.extend([
        is("IF_OPEN", "Shade", "Is open", "NAME is open at any level"), is("IF_FULLY_OPEN", "Shade", "Is fully open", "NAME is fully open"), is("IF_FULLY_CLOSED", "Shade", "Is closed", "NAME is fully closed"),
        is("IF_OPENING", "Shade", "Is opening", "NAME is opening"), is("IF_CLOSING", "Shade", "Is closing", "NAME is closing"), is("IF_MOVING", "Shade", "Is moving", "NAME is moving"), is("IF_STOPPED", "Shade", "Is stopped", "NAME is stopped"),
    ]);
    if has("has_level") {
        o.push(row(true, "IF_LEVEL", "Shade", "Level", "NAME level {op} {0}", Cmp::All, vec![level("LEVEL", "Level")]));
        o.push(row(true, "IF_LEVEL_TARGET", "Shade", "Target level", "NAME target level {op} {0}", Cmp::All, vec![level("LEVEL_TARGET", "Level")]));
    }
    o.push(row(true, "IF_LEVEL_PRESET", "Shade", "Level of a preset", "NAME level {op} {0}", Cmp::All, vec![list("LEVEL_PRESET_ID", "Preset", "STRING", presets.clone())]));
    o.push(row(true, "IF_LEVEL_TARGET_PRESET", "Shade", "Target level of a preset", "NAME target level {op} {0}", Cmp::All, vec![list("LEVEL_PRESET_ID", "Preset", "STRING", presets)]));
}
fn fan(o: &mut Vec<Row>, c: &Element) {
    o.extend([
        cmd("ON", "Fan", "Turn on", "Turn NAME on", vec![]), cmd("OFF", "Fan", "Turn off", "Turn NAME off", vec![]), cmd("TOGGLE", "Fan", "Toggle", "Toggle power on NAME", vec![]),
        cmd("CYCLE_SPEED_UP", "Fan", "Faster", "Increase speed on NAME", vec![]), cmd("CYCLE_SPEED_DOWN", "Fan", "Slower", "Decrease speed on NAME", vec![]),
        is("IS_ON", "Fan", "Is on", "NAME is on"), is("IS_OFF", "Fan", "Is off", "NAME is off"),
    ]);
    let speeds = counted(&get(c, "speed_names"));
    if speeds.len() > 1 {
        o.push(cmd("SET_SPEED", "Fan", "Set the speed", "Set the speed on NAME to {0}", vec![list("SPEED", "Speed", "STRING", speeds.clone())]));
        if yes(c, "can_set_preset") { o.push(cmd("DESIGNATE_PRESET", "Fan", "Choose the preset speed", "Set the Preset on NAME to {0}", vec![list("PRESET", "Speed", "STRING", speeds.clone())])) }
        o.push(row(true, "CURRENT_SPEED", "Fan", "Speed", "The fan speed on NAME {op} {0}", Cmp::Equal, vec![list("SPEED", "Speed", "STRING", speeds)]));
    }
    if yes(c, "can_reverse") {
        o.push(cmd("SET_DIRECTION", "Fan", "Set the direction", "Set fan direction to {0} on NAME", vec![list("DIRECTION", "Direction", "STRING", vec![("0".into(), "Forward".into()), ("1".into(), "Reverse".into())])]));
        o.push(cmd("TOGGLE_DIRECTION", "Fan", "Turn the other way", "Toggle direction on NAME", vec![]));
        o.push(is("IS_REVERSED", "Fan", "Is reversed", "NAME is reversed"));
    }
}
fn security(o: &mut Vec<Row>, c: &Element) {
    let me = || fixed("InterfaceID", "STRING", "DirectorProgramming");
    let code = || fixed("UserCode", "STRING", "");
    let new = num(c, "ui_version").unwrap_or(0.0) > 1.0;
    let arm = csv(&get(c, "arm_states"));
    // How it is armed. An old panel only knows two ways, and is asked for each of them.
    let ways = [("DISARMED:".to_string(), "Disarmed".to_string()), ("ARMED:".into(), "Armed".into())].into_iter().chain(arm.iter().map(|a| (format!("ARMED:{}", a.0), format!("Armed | {}", a.0)))).collect::<Vec<_>>();
    if new {
        if !arm.is_empty() { o.push(cmd("PARTITION_ARM", "Alarm", "Arm", "Arm Partition NAME to {0}", vec![list("ArmType", "To", "STRING", arm), code(), me(), fixed("Bypass", "STRING", "false")])) }
        o.push(cmd("PARTITION_DISARM", "Alarm", "Disarm", "Disarm Partition NAME", vec![code(), me()]));
        let e: Vec<(String, String)> = [("has_fire", "Fire"), ("has_medical", "Medical"), ("has_police", "Police"), ("has_panic", "Panic")].iter().filter(|x| yes(c, x.0)).map(|x| (x.1.to_string(), x.1.to_string())).collect();
        if !e.is_empty() { o.push(cmd("EXECUTE_EMERGENCY", "Alarm", "Set off an emergency", "Trigger {0} Emergency on NAME", vec![list("EmergencyType", "Kind", "STRING", e), code(), me()])) }
        let f = csv(&get(c, "functions"));
        if !f.is_empty() { o.push(cmd("EXECUTE_FUNCTION", "Alarm", "Run a function of the panel", "{0} on NAME", vec![list("Function", "Function", "STRING", f), me(), fixed("Bypass", "STRING", "false")])) }
    } else {
        let b: Vec<(String, String)> = c.child("button_list").and_then(|l| l.child("keypad")).map(|k| k.children_named("button").map(|b| (get(b, "id"), get(b, "button_text"))).filter(|b| !b.0.is_empty()).collect()).unwrap_or_default();
        if !b.is_empty() { o.push(cmd("BUTTON_PRESS", "Alarm", "Press a button", "Press Button {0} on NAME", vec![list("ButtonID", "Button", "STRING", b)])) }
    }
    let only = |on: bool, r: Row| Row { no: (!on).then_some(""), ..r };
    let status = |name, label: &str, when: &str, word, says: &str| row(true, name, "Alarm", label, &format!("{when} Arm Status of NAME is {says} {{0}}"), Cmp::Word(word), vec![list("ARM_STATUS", "Status", "STRING", ways.clone())]);
    o.extend([
        only(!new, is("IS_HOME", "Alarm", "Is armed to home", "NAME is armed to Home")), only(!new, is("IS_AWAY", "Alarm", "Is armed to away", "NAME is armed to Away")), only(new, is("IS_ARMED", "Alarm", "Is armed", "NAME is Armed")),
        is("IS_DISARMED", "Alarm", "Is disarmed", "NAME is Disarmed"), is("IS_ALARM", "Alarm", "Is in alarm", "NAME is in Alarm"),
        only(new, is("IS_IN_EXIT_DELAY", "Alarm", "Is in exit delay", "NAME is in an Exit Delay")), only(new, is("IS_IN_ENTRY_DELAY", "Alarm", "Is in entry delay", "NAME is in an Entry Delay")),
        only(new, status("CURRENT_ARM_STATUS", "Arm status now", "Current", "EQUAL", "=")), only(new, status("PREVIOUS_ARM_STATUS", "Arm status before", "Previous", "EQUAL", "=")),
        // The controller does not look at the "not": the same line is true, whatever word stands there (4.3.0). `check.rs` says so.
        only(false, status("CURRENT_ARM_STATUS", "Arm status now is not", "Current", "NOT_EQUAL", "!=")), only(false, status("PREVIOUS_ARM_STATUS", "Arm status before was not", "Previous", "NOT_EQUAL", "!=")),
        // Only the panel knows this one. Lines that have it anyway can still be read.
        only(false, is("IN_TROUBLE", "Alarm", "Is in trouble", "NAME is in a TROUBLE state")),
    ]);
}
/// The keypads of before (`control4_keypad`, up to OS 3): their buttons have no names, and the second of two is number 2.
fn old_buttons(c: &Element) -> Vec<(i64, String)> {
    let n = num(c, "button_count").unwrap_or(0.0) as i64;
    (0..n.min(6)).map(|i| (if n == 2 { 2 * i } else { i }, (i + 1).to_string())).collect()
}
fn old_keypad(o: &mut Vec<Row>, buttons: &[(i64, String)]) {
    let btn = || list("BUTTON_ID", "Button", "INTEGER", buttons.iter().map(|b| (b.0.to_string(), b.1.clone())).collect());
    let hue = || Prm { ty: "INTEGER", ..color("COLOR") };
    let state = |on: &str| fixed("STATE", "BOOL", on);
    o.extend([
        cmd("DO_PUSH", "Buttons", "Press a button", "Press button: {0} on NAME", vec![btn()]), cmd("DO_RELEASE", "Buttons", "Release a button", "Release button: {0} on NAME", vec![btn()]),
        cmd("SET_LED_STATE", "LEDs", "Turn a button's LED on", "Turn LED: {0} ON on NAME", vec![state("True"), btn()]), cmd("SET_LED_STATE", "LEDs", "Turn a button's LED off", "Turn LED: {0} OFF on NAME", vec![state("False"), btn()]),
        cmd("SET_LED_COLOR", "LEDs", "Set a button's color", "Set LED: {1} current color to {0} on NAME", vec![hue(), btn()]), cmd("SET_LED_ON", "LEDs", "Set a button's color when on", "Set LED: {1} on color to {0} on NAME", vec![hue(), btn()]),
        cmd("SET_LED_OFF", "LEDs", "Set a button's color when off", "Set LED: {1} off color to {0} on NAME", vec![hue(), btn()]), cmd("SET_ALL_LED_COLOR", "LEDs", "Set the color of all buttons", "Set all LED current colors to {0} on NAME", vec![hue()]),
        cmd("SET_ALL_LED_ON_COLOR", "LEDs", "Set the color of all buttons when on", "Set all LED on colors to {0} on NAME", vec![hue()]), cmd("SET_ALL_LED_OFF_COLOR", "LEDs", "Set the color of all buttons when off", "Set all LED off colors to {0} on NAME", vec![hue()]),
    ]);
    let ask = |name, label: &str, text: &str, with: Vec<Prm>| row(true, name, "LEDs", label, text, Cmp::Word(ONE_FOR_ALL), with);
    o.extend([
        ask("LED_STATE_ON", "A button's LED is on", "Device NAME LED number {0} is ON", vec![btn()]), ask("LED_STATE_OFF", "A button's LED is off", "Device NAME LED number {0} is OFF", vec![btn()]),
        ask("LED_COLOR_EQ", "A button's color is", "Device NAME LED number {1} color is equal to {0}", vec![color("COLOR"), btn()]), ask("LED_COLOR_NEQ", "A button's color is not", "Device NAME LED number {1} color is not equal to {0}", vec![color("COLOR"), btn()]),
    ]);
}
fn keypad(o: &mut Vec<Row>, c: &Element, buttons: &[(i64, String)]) {
    let btn = || list("BUTTON_ID", "Button", "INTEGER", buttons.iter().map(|b| (b.0.to_string(), b.1.clone())).collect());
    let colors = yes(c, "leds_have_color") && !yes(c, "fixed_colors");
    if yes(c, "has_leds") {
        if colors {
            for (p, when) in [("CURRENT_COLOR", ""), ("ON_COLOR", " when on"), ("OFF_COLOR", " when off")] {
                o.push(cmd("KEYPAD_BUTTON_COLOR", "LEDs", &format!("Set a button's color{when}"), &format!("Set {{button}} LED on the NAME to {{1}}{when}"), vec![btn(), color(p)]));
                o.push(cmd("KEYPAD_ALL_BUTTON_COLOR", "LEDs", &format!("Set the color of all buttons{when}"), &format!("Set all LEDs on the NAME to {{0}}{when}"), vec![color(p)]));
            }
        }
        for (v, w) in [("True", "on"), ("False", "off")] {
            let (label, text) = if colors { (format!("Use a button's {w} color"), format!("Use the {w} color for {{button}} on NAME")) } else { (format!("Turn a button's LED {w}"), format!("Turn {w} LED for {{button}} on NAME")) };
            o.push(cmd("KEYPAD_BUTTON_INFO", "LEDs", &label, &text, vec![fixed("STATE", "STRING", v), btn()]));
        }
    }
    let mut act = |n: &str, label: &str, text: &str| o.push(cmd("KEYPAD_BUTTON_ACTION", "Buttons", label, text, vec![btn(), fixed("ACTION", "INTEGER", n)]));
    if get(c, "push_release_support").to_lowercase() != "false" {
        act("1", "Press a button", "Press the {button} button on the NAME");
        act("0", "Release a button", "Release the {button} button on the NAME");
    }
    if yes(c, "click_support") {
        act("2", "Tap a button", "Click the {button} button on the NAME");
        if yes(c, "multi_click_support") {
            act("3", "Tap a button twice", "Double click the {button} button on the NAME");
            act("4", "Tap a button three times", "Triple click the {button} button on the NAME");
        }
    }
    for (name, label, text) in [("BUTTON_PRESSED", "A button is held", "NAME {button} is pressed"), ("BUTTON_RELEASED", "A button is not held", "NAME {button} is released"), ("BUTTON_USING_ON_COLOR", "A button's LED is on", "NAME {button} is using it's ON color"), ("BUTTON_USING_OFF_COLOR", "A button's LED is off", "NAME {button} is using it's OFF color")] {
        o.push(row(true, name, "Buttons", label, text, Cmp::No, vec![btn()]));
    }
    if colors {
        o.push(row(true, "BUTTON_COLOR", "LEDs", "A button's color is", "NAME {button} color equals {1}", Cmp::No, vec![btn(), color("COLOR")]));
        o.push(row(true, "BUTTON_NOT_COLOR", "LEDs", "A button's color is not", "NAME {button} color doesn't equal {1}", Cmp::No, vec![btn(), color("COLOR")]));
    }
}

/// The buttons of a dimmer or switch.
fn light_buttons(o: &mut Vec<Row>, c: &Element, buttons: &[(i64, String)]) {
    let btn = || list("BUTTON_ID", "Button", "INTEGER", buttons.iter().map(|b| (b.0.to_string(), b.1.clone())).collect());
    if yes(c, "has_leds") {
        o.push(cmd("SET_ALL_LED", "LEDs", "Set the color of all buttons", "Set all LEDs on the NAME to {0}", vec![color("COLOR")]));
        for (p, when) in [("CURRENT_COLOR", ""), ("ON_COLOR", " when on"), ("OFF_COLOR", " when off")] {
            o.push(cmd("SET_BUTTON_COLOR", "LEDs", &format!("Set a button's color{when}"), &format!("Set {{button}} LED on the NAME to {{1}}{when}"), vec![btn(), color(p)]));
        }
        o.push(row(true, "BUTTON_COLOR", "LEDs", "A button's color is", "NAME {button} color equals {1}", Cmp::No, vec![btn(), color("COLOR")]));
        o.push(row(true, "BUTTON_NOT_COLOR", "LEDs", "A button's color is not", "NAME {button} color doesn't equal {1}", Cmp::No, vec![btn(), color("COLOR")]));
    }
    let taps = if get(c, "multi_click").to_lowercase() == "false" { 2 } else { 5 };
    for (n, label, text) in [("1", "Press a button", "Press"), ("0", "Release a button", "Release"), ("2", "Tap a button", "Click"), ("3", "Tap a button twice", "Double click"), ("4", "Tap a button three times", "Triple click")].into_iter().take(taps) {
        o.push(cmd("BUTTON_ACTION", "Buttons", label, &format!("{text} the {{button}} button on the NAME"), vec![fixed("ACTION", "INTEGER", n), btn()]));
    }
    for (name, label, text) in [("BUTTON_PRESSED", "A button is held", "NAME {button} is pressed"), ("BUTTON_RELEASED", "A button is not held", "NAME {button} is released")] { o.push(row(true, name, "Buttons", label, text, Cmp::No, vec![btn()])) }
}

impl Row {
    pub(crate) fn of(self, owner: &'static str) -> Row { Row { owner, ..self } }
    /// Whether this row makes lines with that command or condition.
    pub fn is_about(&self, name: &str) -> bool { self.name.split_once("{}").map_or(self.name == name, |(a, b)| name.starts_with(a) && name.ends_with(b)) }
    pub fn fields(&self) -> Vec<Value> {
        let mut out = vec![];
        let l: Vec<Value> = LOGIC.iter().take(self.cmp.choices()).map(|(t, s)| json!({ "value": t, "label": s })).collect();
        let mut logic = (!l.is_empty()).then(|| json!({ "name": "logic", "label": "Is", "type": "list", "default": "EQUAL", "options": l }));
        for p in &self.params {
            // What is compared comes first, then how, then with what.
            if !matches!(p.kind, Kind::InName(_)) { out.extend(logic.take()) }
            let one = match &p.kind {
                Kind::Fixed(_) => continue,
                Kind::List(l) => json!({ "name": p.name, "label": p.label, "type": "list", "default": l.first().map(|x| x.0.clone()), "options": l.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>() }),
                // A level begins in the middle, a number like a channel at the first one.
                Kind::Range { min, max, whole, unit, start } => { let mid = if let Some(at) = start { *at } else if max - min > 200.0 { min.max(1.0) } else { ((min + max) / 2.0).round() }; json!({ "name": p.name, "label": p.label, "type": if *whole { "int" } else { "float" }, "min": min, "max": max, "default": if *whole { json!(mid as i64) } else { json!(mid) }, "unit": unit }) }
                Kind::Kelvin { min, max, fahrenheit, halves, start } => json!({ "name": p.name, "label": if *halves { "Temperature, rounded" } else { p.label }, "type": "int", "min": min, "max": max, "default": start.unwrap_or(if *fahrenheit { 70.0 } else { 21.0 }).round() as i64, "unit": if *fahrenheit { "\u{b0}F" } else { "\u{b0}C" } }),
                Kind::Color => json!({ "name": p.name, "label": p.label, "type": "color", "default": "0000ff" }),
                Kind::Text | Kind::Plain(_) => json!({ "name": p.name, "label": p.label, "type": "text" }),
                Kind::Seconds(max) => json!({ "name": p.name, "label": p.label, "type": "int", "min": 0, "max": max, "default": 0, "unit": "seconds" }),
                Kind::Unsaid => continue,
                Kind::Over => {
                    out.push(json!({ "name": p.name, "label": p.label, "type": "int", "min": 0, "max": 86400, "default": 2, "unit": "" }));
                    json!({ "name": "unit", "label": "", "type": "list", "default": UNITS[0].0, "options": UNITS.map(|u| json!({ "value": u.0, "label": u.0.to_lowercase() })) })
                }
                Kind::Place => json!({ "name": p.name, "label": p.label, "type": "color", "default": "ff8000" }),
                // Nothing to pick from one.
                Kind::InName(l) if l.len() < 2 => continue,
                Kind::InName(l) => json!({ "name": p.name, "label": p.label, "type": "list", "default": l[0].0, "options": l.iter().map(|(v, l, _)| json!({ "value": v, "label": l })).collect::<Vec<_>>() }),
                Kind::Variable(_) => continue,
            };
            out.push(one);
        }
        out
    }
    /// `(command xml, sentence)`; a condition's sentence is without If.
    pub fn build(&self, v: &Value) -> AreaResult<(String, String)> {
        let (mut params, mut text, mut n, mut inside, mut rest) = (String::new(), self.text.clone(), 0, String::new(), String::new());
        let mut owner = if self.owner.is_empty() { "-1".to_string() } else { self.owner.to_string() };
        for p in &self.params {
            // What stands in the message has to be found again. A value that needs no word beside it on the screen goes by its own name.
            let called = if p.label.is_empty() { p.name } else { p.label };
            let missing = || AreaError::bad_request(format!("The value \"{}\" is missing.", called));
            let given = |x: &Value| x.as_str().map(|s| s.trim().to_string()).or_else(|| x.as_f64().map(short));
            let part = format!("[{n}:");
            let spare = self.text.contains(&part);
            // Something that is no number is not the same as nothing.
            let number = || -> AreaResult<f64> {
                match v.get(p.name).filter(|x| !x.is_null() && x.as_str().is_none_or(|t| !t.trim().is_empty())) {
                    Some(x) => x.as_f64().or_else(|| x.as_str()?.trim().replace(',', ".").parse().ok()).filter(|n| n.is_finite()).ok_or_else(|| AreaError::bad_request(format!("{} must be a number, and {} is not one.", called, if x.is_string() { x.to_string() } else { format!("\"{x}\"") }))),
                    None => spare.then_some(0.0).ok_or_else(missing),
                }
            };
            let within = |x: f64, min: f64, max: f64| if x < min || x > max { Err(AreaError::bad_request(format!("{} must be between {} and {}.", called, short(min), short(max)))) } else { Ok(x) };
            let (send, said) = match &p.kind {
                // XML stands in the line as it is.
                Kind::Fixed(x) => { params.push_str(&if p.ty == "XML" { format!("<param><name>{}</name><value type=\"XML\"><static>{x}</static></value></param>", p.name) } else { cmd_param(p.names()[0], x, p.ty) }); continue }
                Kind::Unsaid => { params.push_str(&cmd_param(p.name, "", p.ty)); continue }
                Kind::InName(l) => {
                    let x = v.get(p.name).and_then(given).unwrap_or_else(|| l[0].0.clone());
                    let e = l.iter().find(|e| e.0 == x).ok_or_else(|| AreaError::bad_request(format!("{} cannot be asked about.", if x.is_empty() { "Nothing" } else { &x })))?;
                    (inside, text) = (e.0.clone(), e.2.clone());
                    n += 1;
                    continue
                }
                Kind::Over => {
                    let t = within(number()?, 0.0, 86_400.0)?.round() as i64;
                    let unit = v.get("unit").and_then(given).unwrap_or_default();
                    let u = UNITS.iter().find(|u| u.0.eq_ignore_ascii_case(&unit)).ok_or_else(|| AreaError::bad_request("The time is in Seconds or Milliseconds."))?;
                    ((t * u.1).to_string(), format!("over {t} {}", u.0))
                }
                Kind::Place => {
                    let hex = v.get(p.name).and_then(given).ok_or_else(missing)?.trim_start_matches('#').to_lowercase();
                    let has = |k: &str| v.get(k).and_then(given).unwrap_or_default();
                    // A stored line keeps its exact numbers as long as the color is not changed.
                    let (x, y) = (has("x"), has("y"));
                    let (x, y) = if crate::light::hex(&x, &y).as_ref() == Some(&hex) { (x, y) } else { crate::light::place(&hex).ok_or_else(|| AreaError::bad_request("A color is six digits, for example 0000ff for blue."))? };
                    let six = |t: &str| format!("{:.6}", t.parse::<f64>().unwrap_or(0.0));
                    (format!("{x},{y}"), format!("( {}, {} )", six(&x), six(&y)))
                }
                Kind::Variable(_) => return Err(missing()),
                Kind::List(l) => {
                    // A choice without a value leaves the parameter out, and "for" it.
                    let x = v.get(p.name).and_then(given).or_else(|| l.iter().any(|e| e.0.is_empty()).then(String::new)).or_else(|| l.first().filter(|_| spare).map(|e| e.0.clone())).ok_or_else(missing)?;
                    if x.is_empty() && l.iter().any(|e| e.0.is_empty()) { text = text.replace(&format!(" for {{{n}}}"), "").replace(&format!("{{{n}}}"), &l.iter().find(|e| e.0.is_empty()).map(|e| e.1.clone()).unwrap_or_default()); n += 1; continue }
                    let e = l.iter().find(|e| e.0 == x).ok_or_else(|| AreaError::bad_request(format!("\"{x}\" is not one of the choices for {}.", called)))?;
                    if p.name == "BUTTON_ID" { text = text.replace("{button}", &format!("BTN_ID={}", e.0)) }
                    if l.iter().any(|e| e.0.is_empty()) { rest = format!("{rest}{} {}", if rest.is_empty() { ":" } else { "," }, e.1) }
                    (e.0.clone(), e.1.clone())
                }
                Kind::Range { min, max, whole, .. } => { let x = within(number()?, *min, *max)?; let s = if *whole { format!("{}", x.round() as i64) } else { short(x) }; (s.clone(), s) }
                Kind::Kelvin { min, max, fahrenheit, .. } => { let x = within(number()?, *min, *max)?.round(); let c = if *fahrenheit { ((x - 32.0) * 5.0 / 9.0 * 1000.0).round() / 1000.0 } else { x }; (short(((c + 273.15) * 10_000.0).round() / 1000.0), short(x)) }
                Kind::Color => {
                    let x = v.get(p.name).and_then(given).ok_or_else(missing)?.trim_start_matches('#').to_lowercase();
                    if x.len() != 6 || !x.chars().all(|c| c.is_ascii_hexdigit()) { return Err(AreaError::bad_request("A color is six digits, for example 0000ff for blue.")) }
                    (x.clone(), x)
                }
                Kind::Seconds(max) => { let t = within(number()?, 0.0, *max)?.round() as i64; ((t * 1000).to_string(), t.to_string()) }
                Kind::Text | Kind::Plain(_) => {
                    let x = v.get(p.name).and_then(given).or(spare.then(String::new)).ok_or_else(missing)?;
                    if let Kind::Plain(why) = p.kind && x.contains(['&', '<', '>']) { return Err(AreaError::bad_request(why)) }
                    (x.clone(), x)
                }
            };
            if p.name == self.owner { owner = send.split(',').next().unwrap_or_default().to_string() }
            if spare && let Some((a, (b, c))) = text.split_once(&part).and_then(|(a, b)| Some((a, b.split_once(']')?))) { text = format!("{a}{}{c}", if matches!(send.as_str(), "" | "0" | "False") { "" } else { b }) }
            text = text.replace(&format!("{{#{n}}}"), &send).replace(&format!("{{{n}}}"), &said);
            let names = p.names();
            let mut types = p.ty.split(',');
            let mut ty = "";
            for (name, x) in names.iter().zip(send.splitn(names.len(), ',')) {
                ty = types.next().unwrap_or(ty);
                if !name.is_empty() { params.push_str(&cmd_param(&name.replace("{}", &inside), x, ty)) }
            }
            n += 1;
        }
        text = text.replace("{rest}", &rest);
        let (mut name, mut word) = (c4_ctx::c4_core::xml::esc(&self.name.replace("{}", &inside)), "");
        if let Cmp::Word(w) = self.cmp { word = w }
        if self.cmp.choices() > 0 {
            let t = v.get("logic").and_then(|x| x.as_str()).unwrap_or("EQUAL");
            let i = LOGIC.iter().take(self.cmp.choices()).position(|l| l.0 == t).ok_or_else(|| AreaError::bad_request("Pick how to compare."))?;
            word = LOGIC[i].0;
            if let Cmp::Ending(e) | Cmp::Twice(e) = self.cmp { name = format!("{name}_{}", e[i]); word = ONE_FOR_ALL }
            text = text.replace("{op}", LOGIC[i].1);
        }
        if let Cmp::Twice(_) = self.cmp { word = &name }
        let logic = if word.is_empty() { String::new() } else { format!("<conditional>{word}</conditional>") };
        let tag = if self.cond { "deviceconditional" } else { "devicecommand" };
        let what = if self.cond { "name" } else { "command" };
        let ps = if params.is_empty() && self.cond { String::new() } else { format!("<params>{params}</params>") };
        let whose = if self.owner.is_empty() { "" } else { "agent" };
        Ok((format!("<{tag} owneridtype=\"{whose}\" owneriditem=\"{owner}\"><{what}>{name}</{what}>{logic}{ps}</{tag}>"), text))
    }
    /// The values a stored command was made with, when this row could have made it.
    /// The stored line is about something out of a list that is no longer in it: an entry of an agent, a button, a preset.
    pub(crate) fn gone(&self, c: &CmdCond) -> bool {
        self.cond == (c.tag == "deviceconditional") && self.name == c.name && self.params.iter().any(|p| {
            let Kind::List(l) = &p.kind else { return false };
            if p.name != self.owner && !matches!(p.name, "BUTTON_ID" | "preset" | "event") { return false }
            let sent = p.names()[0];
            let got = if sent.is_empty() { Some(c.owner.as_str()) } else { c.params.iter().find(|x| x.name == sent && x.variable.is_none()).map(|x| x.value.trim()) };
            got.is_some_and(|v| !l.iter().any(|e| e.0.split(',').next() == Some(v)))
        })
    }
    pub fn values(&self, c: &CmdCond) -> Option<Value> {
        let inside = self.params.iter().find_map(|p| match &p.kind { Kind::InName(l) => l.iter().find(|e| self.name.replace("{}", &e.0) == c.name).map(|e| e.0.as_str()), _ => None });
        let at = |n: &str| inside.map_or_else(|| n.to_string(), |i| n.replace("{}", i));
        if (c.tag == "deviceconditional") != self.cond || c.params.iter().any(|x| x.variable.is_some() || !self.params.iter().any(|p| p.names().iter().any(|n| at(n) == x.name))) { return None }
        let mut out = json!({});
        match self.cmp {
            Cmp::Ending(e) | Cmp::Twice(e) if !e.is_empty() => out["logic"] = json!(LOGIC.iter().zip(e).find(|(_, e)| c.name.strip_prefix(&self.name).and_then(|n| n.strip_prefix('_')) == Some(**e))?.0.0),
            _ if c.name != at(&self.name) => return None,
            Cmp::Word(w) => if c.logic != w { return None },
            Cmp::No | Cmp::Twice(_) => {}
            _ => out["logic"] = json!(c.logic),
        }
        for p in &self.params {
            if let Kind::InName(_) = p.kind { out[p.name] = json!(inside); continue }
            let got: Option<Vec<&str>> = p.names().iter().map(|n| if n.is_empty() { Some(c.owner.as_str()) } else { c.params.iter().find(|x| x.name == at(n)).map(|x| x.value.as_str()) }).collect();
            let Some(got) = got.map(|g| g.join(",")) else {
                if matches!(&p.kind, Kind::List(l) if l.iter().any(|e| e.0.is_empty())) { out[p.name] = json!(""); continue }
                return None
            };
            match &p.kind {
                Kind::Fixed(x) => if p.ty != "XML" && !got.eq_ignore_ascii_case(x) { return None },
                Kind::Unsaid => {}
                Kind::Seconds(_) => out[p.name] = json!(got.parse::<i64>().ok().filter(|t| t % 1000 == 0)? / 1000),
                Kind::Range { whole: true, .. } => out[p.name] = json!(got.parse::<f64>().ok().filter(|x| x.fract() == 0.0)? as i64),
                Kind::Range { .. } => out[p.name] = json!(got.parse::<f64>().ok()?),
                Kind::Over => {
                    let ms = got.parse::<i64>().ok()?;
                    let u = UNITS.iter().find(|u| ms % u.1 == 0)?;
                    out[p.name] = json!(ms / u.1);
                    out["unit"] = json!(u.0);
                }
                Kind::Place => { let (x, y) = got.split_once(',')?; out[p.name] = json!(crate::light::hex(x, y)?); out["x"] = json!(x); out["y"] = json!(y) }
                Kind::Kelvin { fahrenheit, .. } => { let c = got.parse::<f64>().ok()? / 10.0 - 273.15; let x = if *fahrenheit { c * 9.0 / 5.0 + 32.0 } else { c }; out[p.name] = json!(Some((x * 100.0).round() / 100.0).filter(|x| x.fract() == 0.0)? as i64) }
                _ => out[p.name] = json!(got),
            }
        }
        Some(out)
    }
}
/// A condition a driver brings itself (`<config><conditionals>`), by the kind it says it is. It belongs to the device, not to its part.
/// `pick`: the rooms (true) or the devices to choose from. The name of the one that is picked goes into the sentence as `{RNAME}` or `{DNAME}`.
pub fn declared(c: &Element, pick: &dyn Fn(bool) -> Vec<(String, String)>) -> Row {
    let kind = get(c, "type").to_uppercase();
    let words = |v: Vec<String>| Kind::List(v.into_iter().filter(|x| !x.is_empty()).map(|x| (x.clone(), x)).collect());
    let value = |ty, kind| vec![prm("VALUE", "Value", ty, kind)];
    let (cmp, word, shown, params) = match kind.as_str() {
        "BOOL" => (Cmp::Word("EQUAL"), "STRING", "{0}", value("STRING", words(vec![get(c, "true_text"), get(c, "false_text")]))),
        "NUMBER" => (Cmp::All, "INTEGER", "{0}", value("INTEGER", Kind::Range { min: num(c, "minimum").unwrap_or(i32::MIN.into()), max: num(c, "maximum").unwrap_or(i32::MAX.into()), whole: true, unit: "", start: None })),
        // Composer calls a text a number here, and the driver gets it all the same.
        // Seen on 4.3.0: the driver is asked about "Tom &amp; Jerry".
        "STRING" => (Cmp::Equal, "STRING", "{0}", value("INTEGER", Kind::Plain("The controller spoils the signs & < and > on the way to the driver, so this would never be true."))),
        "LIST" => {
            let mut l: Vec<String> = c.child("items").into_iter().flat_map(|l| l.children_named("item")).map(|i| i.text.trim().to_string()).collect();
            l.extend(get(c, "list_items").split(',').map(|x| x.trim().to_string()));
            (Cmp::Equal, "STRING", "{0}", value("STRING", words(l)))
        }
        "ROOM" => (Cmp::Equal, "ROOM", "{RNAME}", value("INTEGER", Kind::List(pick(true)))),
        "DEVICE" => (Cmp::Equal, "DEVICE", "{DNAME}", value("INTEGER", Kind::List(pick(false)))),
        _ => (Cmp::No, "", "", vec![]),
    };
    let first = |l: [&str; 2]| l.iter().map(|n| get(c, n)).find(|t| !t.is_empty()).unwrap_or_default();
    let mut text = first(["description", "name"]).replace("LOGIC", "{op}");
    if !word.is_empty() { text = text.replace(word, shown) }
    Row { key: format!("dwcond:{}", get(c, "name")), name: get(c, "name"), cond: true, group: "Driver conditionals", label: first(["condition_statement", "name"]), text, cmp, params, no: None, owner: "" }
}
fn short(x: f64) -> String { let s = format!("{x:.3}"); s.trim_end_matches('0').trim_end_matches('.').to_string() }

/// Events a control has that its driver file does not list, or not as they are: `(id, sentence, group)`. `None`: ask the file.
/// `stored`: whether an event has a script. It keeps its name then, even when the device says it cannot happen.
pub fn events(d: &Declared, setups: &Setups, id: i64, stored: &dyn Fn(i64) -> bool) -> Option<Vec<(i64, String, String)>> {
    let dd = d.data.get(&id)?;
    let none = Element::default();
    let cap = dd.child("capabilities").unwrap_or(&none);
    let hidden = control(d, id) == "keypad_proxy" && yes(cap, "hide_proxy_events");
    let mut o: Vec<(i64, String, String)> = vec![];
    let mut add = |on: bool, id: i64, t: &str, g: &str| if on && !hidden || stored(id) { o.push((id, t.to_string(), g.to_string())) };
    match control(d, id).as_str() {
        // Its driver file lists them, unless it is an old one.
        "lock" if dd.child("events").is_none_or(|e| e.children.is_empty()) => for (i, t) in ["When the NAME locks", "When the NAME unlocks", "When the NAME is locked manually", "When the NAME is unlocked manually", "When the NAME is locked by proxy", "When the NAME is unlocked by proxy", "When the NAME faults", "When the NAME battery changes to normal", "When the NAME battery changes to warning", "When the NAME battery changes to critical"].iter().enumerate() { add(true, i as i64 + 1, t, "Lock") },
        "thermostatV2" => {
            let s = &setups.get(&id)?.0;
            let has = |n: &str| !get(s, n).is_empty();
            let (hum, dehum) = (yes(s, "can_humidify"), yes(s, "can_dehumidify"));
            for (on, i, t) in [
                (true, 100, "When NAME changes temperature"), (yes(s, "can_heat"), 101, "When the heat setpoint changes on NAME"), (yes(s, "can_cool"), 102, "When the cool setpoint changes on NAME"), (yes(s, "has_single_setpoint"), 117, "When the single setpoint changes on NAME"),
                (has("hvac_modes"), 103, "When the HVAC mode changes on NAME"), (has("fan_modes"), 104, "When the fan mode changes on NAME"), (has("hold_modes"), 105, "When the hold mode changes on NAME"), (has("hvac_states"), 106, "When the HVAC state changes on NAME"), (has("fan_states"), 107, "When the fan state changes on NAME"),
                (yes(s, "has_vacation_mode"), 108, "When the vacation mode changes on NAME"), (yes(s, "has_humidity"), 110, "When NAME changes humidity"), (hum || dehum, 111, "When NAME changes humidity mode"), (has("humidity_states"), 112, "When NAME changes humidity state"),
                (hum, 113, "When the humidify setpoint changes on NAME"), (dehum, 114, "When the dehumidify setpoint changes on NAME"), (yes(s, "has_outdoor_temperature"), 109, "When NAME changes outdoor temperature"), (true, 115, "When the message changes on NAME"), (has("preset_names") || yes(s, "can_preset_schedule"), 116, "When the current preset changes on NAME"), (yes(s, "can_lock_screen"), 118, "When the lock screen mode changes on NAME"),
            ] { add(on, i, t, "Thermostat") }
        },
        "blindV2" => for (base, has, stop, level, count, w) in [(0, "has_blinds", "can_stop_blinds", "can_designate_blinds_level", "blinds_preset_count", "blinds"), (5, "has_louvers", "can_stop_louvers", "can_designate_louvers_level", "louvers_preset_count", "louvers")] {
            if !yes(cap, has) { continue }
            for (on, i, t) in [(true, 1, "open"), (true, 2, "close"), (yes(cap, stop), 3, "stop"), (yes(cap, level), 4, "level changes"), (num(cap, count).unwrap_or(0.0) > 0.0, 5, "preset changes")] { add(on, base + i, &format!("When NAME {w} {t}"), if base == 0 { "Blinds" } else { "Louvers" }) }
        },
        "blind" => {
            let stop = yes(setups.get(&id).map_or(cap, |s| &s.0), "can_stop");
            for (on, i, t) in [(true, 1, "When NAME is opened to any level"), (true, 4, "When NAME is fully opened"), (true, 2, "When NAME is fully closed"), (stop, 3, "When NAME has stopped"), (true, 5, "When NAME begins moving"), (true, 6, "When NAME level has changed"), (true, 7, "When NAME target level has changed"), (true, 8, "When NAME starts opening"), (true, 9, "When NAME starts closing")] { add(on, i, t, "Shade") }
        }
        "fan" => for (on, i, t) in [(true, 101, "When NAME turns on"), (true, 102, "When NAME turns off"), (true, 103, "When NAME changes fan speed"), (yes(cap, "can_reverse"), 104, "When NAME changes fan direction")] { add(on, i, t, "Fan") },
        "security" => {
            let new = num(cap, "ui_version").unwrap_or(0.0) > 1.0;
            for (on, i, t) in [(true, 3, "When NAME is in Alarm"), (true, 4, "When NAME Alarm is Cleared"), (true, 6, "When NAME has been Disarmed"), (!new, 1, "When NAME has been armed to Home"), (!new, 2, "When NAME has been armed to Away"), (!new, 5, "When NAME registers a Trouble condition"),
                (new, 7, "When NAME has been Armed"), (new, 8, "When NAME state changes"), (new, 9, "When ARM command failed on NAME"), (new, 10, "When DISARM command failed on NAME"), (new, 11, "When an emergency is triggered on NAME"), (true, 12, "When the arm status changes on NAME")] { add(on, i, t, "Alarm") }
        }
        "securitypanel" => { add(true, 1, "When NAME receives a TROUBLE notification", "Alarm"); add(true, 2, "When NAME clears its TROUBLE status", "Alarm") }
        // 5000, a hundred per button, and the number the file gives the kind of press.
        "keypad_proxy" => {
            let Some(all) = d.keypads.get(&id) else { return Some(vec![]) };
            // The last two are the up and the down key. When they follow the others, only 20 and 10 more than the event of the key before them comes.
            let rest = all.len().saturating_sub(2);
            let follow = d.follows.contains(&id) && rest > 0;
            let ways: Vec<(bool, i64, String)> = dd.child("events").into_iter().flat_map(|l| l.children_named("event")).filter_map(|e| {
                let k = get(e, "id").parse::<i64>().ok()?;
                // Only some can tell a tap, and only some two or three of them.
                Some((match k { 0 | 1 => true, 2 => yes(cap, "click_support"), _ => yes(cap, "multi_click_support") }, k, get(e, "description")))
            }).collect();
            for (i, (b, name)) in all.iter().enumerate() {
                for (can, k, text) in &ways { add(*can && !(follow && i >= rest), 5000 + k + 100 * b, &text.replace("BTN_ID", name), "Buttons") }
            }
            for (step, (_, key)) in [20, 10].iter().zip(&all[rest..]) {
                for (b, name) in &all[..rest] {
                    for (can, k, text) in &ways { add(*can && follow, 5000 + k + 100 * b + step, &text.replace("BTN_ID", &format!("{key} (when tracking {name})")), "Up and down") }
                }
            }
        }
        "control4_keypad" => for (b, name) in old_buttons(cap) {
            for (n, how) in [(2 * b + 1, "pressed"), (2 * b + 2, "released"), (5001 + 100 * b, "single-clicked"), (5002 + 100 * b, "double-clicked"), (5003 + 100 * b, "triple-clicked")] { add(true, n, &format!("When NAME button {name} is {how}"), "Buttons") }
        },
        k if crate::av::knows(k) => for (on, i, t, g) in crate::av::events(k, dd, cap) { add(on, i, &t, &g) },
        k if crate::controllers::knows(k) => for (i, t, g) in crate::controllers::events(k, dd, cap) { add(true, i, &t, &g) },
        k @ ("light_v2" | "light") => for (on, i, t, g) in crate::light::events(k, dd, cap, setups.get(&id).map(|s| &s.0), d.buttons.get(&id)) { add(on, i, &t, g) },
        k => for (on, i, t, g) in crate::screens::events(k, setups.get(&id).map(|s| &s.0)).or_else(|| crate::hardware::events(k, cap, setups.get(&id)))? { add(on, i, &t, g) },
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tstat(scale: &str) -> (Declared, Setups) {
        let mut d = Declared::default();
        d.data.insert(5, Element::parse("<devicedata><control>thermostatV2</control><commands/></devicedata>").unwrap());
        let s = Element::parse("<thermostat_setup><can_heat>true</can_heat><can_cool>true</can_cool><hvac_modes>Off,Heat,Cool,Auto</hvac_modes><setpoint_heat_min_f>40</setpoint_heat_min_f><setpoint_heat_max_f>90</setpoint_heat_max_f></thermostat_setup>").unwrap();
        (d, [(5, (s, Element::parse(&format!("<thermostat_state><scale>{scale}</scale></thermostat_state>")).unwrap()))].into())
    }
    #[test]
    fn a_thermostat_is_compared_in_kelvin_and_read_in_degrees() {
        let (d, s) = tstat("FAHRENHEIT");
        let r = rows(&d, &s, 5);
        let t = r.iter().find(|r| r.name == "IF_TEMPERATURE").unwrap();
        let (xml, text) = t.build(&json!({ "logic": "GREATER_THAN", "TEMPERATURE": 72 })).unwrap();
        assert_eq!(text, "Temperature on NAME is > 72F");
        assert!(xml.contains("<static>2953.72</static>"), "{xml}");
        let back = t.values(&crate::model::parse_cmdcond(&xml).unwrap()).unwrap();
        assert_eq!(back, json!({ "logic": "GREATER_THAN", "TEMPERATURE": 72 }));
        assert!(r.iter().any(|r| r.key == "px:SET_MODE_HVAC") && r.iter().any(|r| r.key == "pxc:IF_HVAC_MODE"));
        assert!(rows(&d, &s, 5).iter().find(|r| r.name == "SET_SETPOINT_HEAT").unwrap().build(&json!({ "FAHRENHEIT": 200 })).is_err());
        assert!(events(&d, &s, 5, &|_| false).unwrap().iter().any(|e| e.0 == 103));
    }
    #[test]
    fn a_thermostat_has_its_own_steps_and_begins_where_it_stands() {
        let q = crate::sample::others();
        let (a, b) = (rows(&q.decl, &q.setups, 107), rows(&q.decl, &q.setups, 147));
        let of = |l: &[Row], key: &str| l.iter().find(|r| r.key == key).map(|r| r.fields());
        // Whole degrees here, half degrees there.
        let f = &of(&a, "px:SET_SETPOINT_HEAT").unwrap()[0];
        assert_eq!((&f["type"], &f["default"], &f["max"]), (&json!("int"), &json!(68), &json!(90.0)));
        let c = &of(&b, "px:SET_SETPOINT_SINGLE").unwrap()[0];
        assert_eq!((&c["name"], &c["type"], &c["default"]), (&json!("CELSIUS"), &json!("float"), &json!(21.5)));
        let t = &of(&b, "pxc:IF_SINGLE_SETPOINT").unwrap()[1];
        assert_eq!((&t["type"], &t["default"]), (&json!("int"), &json!(22)));
        // One set point takes the place of the two.
        assert!(of(&a, "px:SET_SETPOINT_SINGLE").is_none() && of(&b, "px:SET_SETPOINT_HEAT").is_none() && of(&b, "px:DEC_SETPOINT_SINGLE").is_some());
        // Composer's own lines open too: it calculates the tenths of a kelvin a little differently.
        for (kelvin, f) in [("2931.49777777778", 68), ("2948.16444444444", 71), ("2737.05333333333", 33)] {
            let xml = format!("<deviceconditional owneridtype=\"\" owneriditem=\"-1\"><name>IF_TEMPERATURE</name><conditional>LESS_THAN</conditional><params><param><name>TEMPERATURE</name><value type=\"STRING\"><static>{kelvin}</static></value></param></params></deviceconditional>");
            assert_eq!(crate::actions::action_of(&q, 2, 107, "", &xml).unwrap()["values"], json!({ "logic": "LESS_THAN", "TEMPERATURE": f }));
        }
        // The controller only knows the word STATE here.
        let (xml, _) = a.iter().find(|r| r.key == "pxc:IF_HVAC_STATE").unwrap().build(&json!({ "STATE": "Heat" })).unwrap();
        assert!(xml.contains("<name>STATE</name>"), "{xml}");
    }
    #[test]
    fn a_garage_door_uses_the_words_of_its_driver() {
        let mut d = Declared::default();
        d.data.insert(5, Element::parse("<devicedata><control>control4_relaysingle</control><commands><command><id>0</id><description>Open the NAME</description></command><command><id>1</id><description>Close the NAME</description></command></commands><conditionals><conditional><id>1</id><description>the NAME is closed</description></conditional></conditionals></devicedata>").unwrap());
        let r = rows(&d, &Setups::new(), 5);
        assert_eq!(r.iter().find(|r| r.key == "px:CLOSE").unwrap().build(&json!({})).unwrap().1, "Close the NAME");
        assert_eq!(r.iter().find(|r| r.key == "pxc:IS_CLOSED").unwrap().text, "the NAME is closed");
    }
    #[test]
    fn keypad_buttons_have_their_own_events() {
        let mut d = Declared::default();
        d.data.insert(5, Element::parse("<devicedata><control>keypad_proxy</control><events><event><id>1</id><description>When NAME BTN_ID button is pushed</description></event></events><capabilities><has_leds>True</has_leds><leds_have_color>True</leds_have_color></capabilities></devicedata>").unwrap());
        d.keypads.insert(5, vec![(0, "Top".into()), (3, "Away".into())]);
        assert_eq!(events(&d, &Setups::new(), 5, &|_| false).unwrap()[1], (5301, "When NAME Away button is pushed".into(), "Buttons".into()));
        let r = rows(&d, &Setups::new(), 5);
        let (xml, text) = r.iter().find(|r| r.key == "px:KEYPAD_BUTTON_COLOR").unwrap().build(&json!({ "BUTTON_ID": "3", "CURRENT_COLOR": "#FF0000" })).unwrap();
        assert_eq!(text, "Set BTN_ID=3 LED on the NAME to ff0000");
        assert!(xml.contains("<name>CURRENT_COLOR</name><value type=\"STRING\"><static>ff0000</static>"));
        assert_ne!(r.iter().filter(|r| r.name == "KEYPAD_BUTTON_ACTION").map(|r| &r.key).collect::<std::collections::HashSet<_>>().len(), 1);
    }
}
