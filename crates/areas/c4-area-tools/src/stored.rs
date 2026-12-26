//! What a device, a part of one or a room keeps in its stored state beside the properties of its driver: how bright a
//! light comes on, the buttons of a keypad, the volumes and menus of a room. Compare reads it from two project files.
//!
//! The names and words come from `data/settings.json`, made from the table behind the pages of System Design
//! (`data/gen_settings.py`). A value that table does not have is never dropped in silence: it is handed out apart
//! ([`Stored::others`]), because nobody can say whether a person set it.

use c4_ctx::c4_core::{redact, Element};
use c4_ctx::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// One setting: what decides whether two are the same, and what a person reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub exact: String,
    pub shown: String,
}
#[derive(Debug, Default)]
pub struct Stored {
    /// By the name on its page.
    pub settings: BTreeMap<String, Setting>,
    /// By the tag they are stored under.
    pub others: BTreeMap<String, String>,
}

fn table() -> &'static BTreeMap<String, Value> {
    static CELL: OnceLock<BTreeMap<String, Value>> = OnceLock::new();
    CELL.get_or_init(|| serde_json::from_str(include_str!("../data/settings.json")).expect("data/settings.json"))
}

/// The settings of a room (`RoomDeviceData`), in the words of its page.
const ROOM: &[(&str, &str, &str)] = &[
    ("UseDefaultVolumes", "Enable Default Volume", ""),
    ("DefaultAudioVolume", "Audio Volume", "%"),
    ("DefaultVideoVolume", "Video Volume", "%"),
    ("MuteWhenPaused", "Mute When Paused", ""),
    ("AnnouncementDisabled", "Announcements Disabled", ""),
    ("RoomHidden", "Hide Room in Location Menu", ""),
    ("TempHidden", "Hide Room's Thermostat", ""),
    ("EqHidden", "Hide EQ in Navigator", ""),
];
/// The room's own built-in Navigator entries (Channels, Movies, Now Playing, ...) are numbered from
/// here up. The controller materialises them into a room's menus the moment the Navigator tab is
/// looked at, so Compare leaves them out — see [`room`].
const OWN_ENTRY_FIRST: u64 = 4_294_966_295;
/// The menus of a room: `Ordered<..>List`.
const MENUS: &[(&str, &str)] = &[
    ("Comfort", "Comfort"), ("Light", "Lights"), ("Listen", "Listen"), ("Security", "Security"), ("Blind", "Shades"), ("Watch", "Watch"), ("Camera", "Cameras"), ("TV", "Channels"),
    ("LightScene", "Lighting Scenes"), ("ContactRelay", "Locks & Sensors"), ("Movie", "Movies"), ("Music", "Music"), ("Pool", "Pools"), ("Radio", "Stations"),
];
/// The fields of one button that a person sets.
const BUTTON: &[(&str, &str)] = &[("NAME", "name"), ("ENGRAVING", "engraving"), ("LED_BEHAVIOR", "LED"), ("BUTTON_BEHAVIOR", "press"), ("ON_COLOR", "color when on"), ("OFF_COLOR", "color when off"), ("LOCK_COLORS", "colors locked")];
const LED: &[(&str, &str)] = &[("0", "Follow the connection"), ("1", "Follow the load"), ("2", "Push and release"), ("10", "Programmed"), ("11", "Follow load 2")];
const PRESS: &[(&str, &str)] = &[("0", "Load on"), ("1", "Load off"), ("2", "Toggle the load"), ("3", "Keypad button"), ("16", "Load 2 on"), ("17", "Load 2 off"), ("18", "Toggle load 2")];

/// Is this what a device reports about itself, and not something a person set? It is new after every use, or after an
/// update of the device.
fn reading(tag: &str) -> bool {
    let t = tag.to_lowercase();
    let parts: Vec<&str> = t.split('_').collect();
    let has = |w: &str| parts.contains(&w);
    t.starts_with("last") || t.starts_with("current") || t.starts_with("is_first") || t.starts_with("enc_") || t.starts_with("has_") || t.starts_with("can_") || t.starts_with("hide_proxy")
        || t.ends_with("_support") || t.ends_with("_values") || t.ends_with("dataversion")
        || ["timestamp", "value", "status", "state", "level", "firmware", "version", "online", "battery", "lqi", "rssi", "guid", "uptime", "count"].iter().any(|w| has(w) || t == *w)
}

/// `value` as the page shows it.
fn said(tag: &str, row: Option<&Value>, value: &str) -> String {
    if row.is_some_and(|r| r["secret"] == true) || redact::is_secret(tag) {
        return if value.is_empty() { String::new() } else { redact::HIDDEN.into() };
    }
    if let Some(w) = row.and_then(|r| r["words"][value].as_str()) {
        return w.into();
    }
    match value.to_lowercase().as_str() {
        "true" => return "Yes".into(),
        "false" => return "No".into(),
        "" => return "empty".into(),
        _ => {}
    }
    let number = value.parse::<f64>().ok();
    match row {
        // Tenths of a kelvin say nothing to anybody.
        Some(r) if r["tenths"] == "Warmth" => number.map_or_else(|| value.into(), |n| format!("{:.0} °F", (n / 10.0 - 273.15) * 1.8 + 32.0)),
        Some(r) if r["tenths"] == "Degrees" => number.map_or_else(|| value.into(), |n| format!("{:.1} °F", n * 0.18)),
        Some(r) if r["unit"] == "ms" => number.map_or_else(|| value.into(), |n| format!("{} s", n / 1000.0)),
        Some(r) => match r["unit"].as_str() {
            Some(u) => format!("{value} {u}").replace(" %", "%"),
            None => redact::text(value),
        },
        None => redact::text(value),
    }
}

fn leaf(e: &Element) -> String {
    e.text_content().trim().to_string()
}

/// What is stored in one item. `state`: its stored state; `values`: the `state_values` beside it; `name`: what an item
/// of the project (or, with `true`, a lighting scene) is called.
pub fn read(state: Option<&Element>, values: Option<&Element>, name: &dyn Fn(i64, bool) -> String) -> Stored {
    let mut out = Stored::default();
    if let Some(s) = state {
        if s.name == "RoomDeviceData" || s.child("RoomDeviceDataVersion").is_some() {
            room(s, name, &mut out);
        } else if let Some(r) = s.child("RoomDeviceData") {
            room(r, name, &mut out);
        } else {
            walk(s, &mut out);
        }
    }
    presets(values, &mut out);
    out
}

fn put(out: &mut Stored, what: String, exact: String, shown: String) {
    // Two of the same name on one device (both pages of a combined device say "Address"): numbered, never lost.
    let mut key = what.clone();
    let mut n = 1;
    while out.settings.contains_key(&key) {
        n += 1;
        key = format!("{what} ({n})");
    }
    out.settings.insert(key, Setting { exact, shown });
}

fn walk(e: &Element, out: &mut Stored) {
    for (n, c) in e.children.iter().enumerate() {
        match c.name.as_str() {
            // What it can do, and what others keep: the properties of the driver and the scenes are compared themselves.
            "capabilities" | "can" | "SceneMap" | "lua_gen_persisting" | "property" | "JSONPersistentData" | "LicensedDeviceGuid" => continue,
            "BUTTON_INFO" | "KEYPAD_BUTTON_INFO" => {
                button(c, out);
                continue;
            }
            _ => {}
        }
        for (k, v) in &c.attrs {
            if let Some(row) = table().get(&format!("{}@{k}", c.name)) {
                put(out, label(row), v.clone(), said(k, Some(row), v));
            }
        }
        // `PARENT#2/TAG`: in the second of them.
        let nth = e.children[..=n].iter().filter(|x| x.name == c.name).count();
        let known = [format!("{}/{}", e.name, c.name), c.name.clone()].into_iter().find_map(|k| table().get(&k));
        if c.children.is_empty() || (c.name == "ENGRAVING" && known.is_some()) {
            let value = leaf(c);
            match known {
                Some(row) => put(out, label(row), value.clone(), said(&c.name, Some(row), &value)),
                None if !reading(&c.name) => {
                    out.others.entry(c.name.clone()).and_modify(|v| *v += &format!("|{value}")).or_insert(value);
                }
                None => {}
            }
        } else if c.name.starts_with("custom_button") {
            for x in &c.children {
                if let Some(row) = table().get(&format!("{}#{nth}/{}", c.name, x.name)) {
                    put(out, format!("Button {nth} in a call: {}", label(row)), leaf(x), said(&x.name, Some(row), &leaf(x)));
                }
            }
        } else {
            walk(c, out);
        }
    }
}
fn label(row: &Value) -> String {
    row["label"].as_str().unwrap_or("").to_string()
}

fn button(b: &Element, out: &mut Stored) {
    let id = b.child_text("BUTTON_ID").unwrap_or("").trim().to_string();
    let n = id.parse::<i64>().map_or(id, |i| (i + 1).to_string());
    for (tag, word) in BUTTON {
        let Some(x) = b.child(tag) else { continue };
        let v = leaf(x);
        let of = |l: &[(&str, &str)]| l.iter().find(|w| w.0 == v).map_or_else(|| v.clone(), |w| w.1.to_string());
        let shown = match *tag { "LED_BEHAVIOR" => of(LED), "BUTTON_BEHAVIOR" => of(PRESS), "ON_COLOR" | "OFF_COLOR" => format!("#{v}"), _ => said(tag, None, &v) };
        put(out, format!("Button {n}, {word}"), v, shown);
    }
}

fn room(s: &Element, name: &dyn Fn(i64, bool) -> String, out: &mut Stored) {
    for (tag, word, unit) in ROOM {
        if let Some(v) = s.child_text(tag).map(str::trim) {
            let shown = if unit.is_empty() { said(tag, None, v) } else { format!("{v}{unit}") };
            put(out, word.to_string(), v.to_string(), shown);
        }
    }
    for (list, word) in MENUS {
        // A controller writes some of these lists twice.
        let mut rows: Vec<(u64, bool, String)> = Vec::new();
        for d in s.children_named(&format!("Ordered{list}List")).flat_map(|l| l.children_named("device")) {
            let number = |k: &str| d.child_text(k).and_then(|t| t.trim().parse::<u64>().ok()).unwrap_or(0);
            // The entries a room has of its own (Channels, Movies, Now Playing, ...) materialise on a
            // read of the Navigator, so one side can have them and the other not though nobody arranged
            // anything. They are not a person's setting: leave them out, keep only real devices.
            if number("deviceid") >= OWN_ENTRY_FIRST {
                continue;
            }
            let who = name(number("deviceid") as i64, *list == "LightScene");
            if !rows.iter().any(|r| r.2 == who) {
                rows.push((number("order"), number("hidden") != 0, who));
            }
        }
        rows.sort();
        // Only a menu the room has stored a real device in. An empty list, or one with only the room's
        // own entries, is the controller's default — materialised the moment the Navigator is looked at —
        // so it is nobody's change. Leaving it out means Compare's own "the other side has this setting
        // too" rule drops a menu one side stored and the other did not: a read no longer invents changes.
        if rows.is_empty() {
            continue;
        }
        // The numbers in front are the controller's own: the order is what a person made.
        let line = rows.iter().map(|(_, hidden, who)| format!("{who}{}", if *hidden { " (hidden)" } else { "" })).collect::<Vec<_>>().join(", ");
        put(out, format!("Menu {word}"), line.clone(), line);
    }
}

/// The presets of a light (`On` is what it comes on at) and how fast it changes.
fn presets(values: Option<&Element>, out: &mut Stored) {
    for v in values.into_iter().flat_map(|v| v.iter("value")) {
        let Some(key) = v.attr("name") else { continue };
        for (at, tag) in [("c4type::Light Level::rateIncreaseDefault", "light_level_rate"), ("c4type::Light Color::rateDefault", "light_color_rate")] {
            if key == at {
                let row = table().get(tag);
                put(out, row.map(label).unwrap_or_default(), v.text.trim().into(), said(tag, row, v.text.trim()));
            }
        }
        let Some(what) = ["Level", "Color"].into_iter().find(|w| key == format!("c4type::Light {w}::preset::Light {w}presets")) else { continue };
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(v.text.trim()) else { continue };
        for (name, p) in &map {
            let round = |k: &str| p[k].as_f64().map_or(0.0, |n| (n * 1000.0).round() / 1000.0);
            let shown = if what == "Level" { format!("{:.0}%", p["level"].as_f64().unwrap_or(0.0)) } else { format!("{}, {}", round("colorX"), round("colorY")) };
            let word = match (what, p["id"].as_i64()) {
                // The last level is a reading.
                (_, Some(10)) => continue,
                ("Level", Some(1)) => "Default On Brightness".to_string(),
                ("Level", _) => format!("Preset {name}"),
                _ => format!("Color preset {name}"),
            };
            put(out, word, shown.clone(), shown);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(state: &str, values: &str) -> Stored {
        let (s, v) = (Element::parse(state).unwrap(), Element::parse(values).unwrap());
        read(Some(&s), Some(&v), &|id, scene| format!("{} {id}", if scene { "scene" } else { "item" }))
    }

    #[test]
    fn a_light_in_the_words_of_its_page() {
        let on = |level: i64| format!(r#"<state_values><value name="c4type::Light Level::level">12</value><value name="c4type::Light Level::rateIncreaseDefault">750</value><value name="c4type::Light Level::preset::Light Levelpresets">{{"Off":{{"id":2,"level":0}},"On":{{"id":1,"level":{level}}},"Previous On":{{"id":10,"level":33}}}}</value></state_values>"#);
        let s = of("<State><HOLD_RATE_UP>5000</HOLD_RATE_UP><MIN_ON_LEVEL>1</MIN_ON_LEVEL><advanced_scene_support>True</advanced_scene_support><SceneMap><x>1</x></SceneMap><strange>7</strange><BUTTON_LIST_INFO><BUTTON_INFO><BUTTON_ID>0</BUTTON_ID><ON_COLOR>0000ff</ON_COLOR></BUTTON_INFO></BUTTON_LIST_INFO></State>", &on(60));
        let rows: Vec<(&str, &str)> = s.settings.iter().map(|(k, v)| (k.as_str(), v.shown.as_str())).collect();
        assert_eq!(rows, [("Button 1, color when on", "#0000ff"), ("Default Brightness Rate", "0.75 s"), ("Default On Brightness", "60%"), ("Hold Ramp Rate Up", "5 s"), ("Min On", "1%"), ("Preset Off", "0%")]);
        // Not known here: named apart, never lost and never called a setting.
        assert_eq!(s.others, BTreeMap::from([("strange".to_string(), "7".to_string())]));
    }

    /// What a contact, a relay or a thermostat last was is no setting.
    #[test]
    fn what_a_device_reports_is_left_out() {
        let s = of("<properties><invertsensor>False</invertsensor><debouncetime>100</debouncetime><last_known_state>CLOSED</last_known_state></properties>", "<v/>");
        assert_eq!(s.settings.keys().collect::<Vec<_>>(), ["Debounce Time", "Invert Sensor"]);
        let t = of("<State><TEMPERATURE_VALUE>2942</TEMPERATURE_VALUE><HUMIDITY_TIMESTAMP>1798049814</HUMIDITY_TIMESTAMP><CURRENT_COLOR>1</CURRENT_COLOR></State>", "<v/>");
        assert!(t.settings.is_empty() && t.others.is_empty(), "{t:?}");
        let c = of("<state><address>camera.example</address><password>c2VjcmV0</password></state>", "<v/>");
        assert_eq!(c.settings["Password"].shown, redact::HIDDEN);
    }

    #[test]
    fn the_menus_of_a_room_by_name_and_order() {
        let s = of("<RoomDeviceData><RoomDeviceDataVersion>1</RoomDeviceDataVersion><MuteWhenPaused>True</MuteWhenPaused><OrderedWatchList><device><deviceid>9</deviceid><order>40</order><hidden>1</hidden></device><device><deviceid>8</deviceid><order>3</order><hidden>0</hidden></device><device><deviceid>8</deviceid><order>3</order><hidden>0</hidden></device></OrderedWatchList><OrderedLightSceneList><device><deviceid>2</deviceid><order>1</order><hidden>0</hidden></device></OrderedLightSceneList></RoomDeviceData>", "<v/>");
        assert_eq!((s.settings["Mute When Paused"].shown.as_str(), s.settings["Menu Watch"].shown.as_str(), s.settings["Menu Lighting Scenes"].shown.as_str()), ("Yes", "item 8, item 9 (hidden)", "scene 2"));
    }

    /// A read of the Navigator materialises the room's own entries (Channels, Movies, ...) and the room's
    /// connected devices in default order. Neither is a person's arrangement, so Compare leaves the own
    /// entries out and does not list a menu that holds nothing a person put there: a menu with only its
    /// own entries makes no row at all, so Compare's "the other side has it too" rule cannot invent a
    /// change from a read. Only a menu with a real device in it is kept.
    #[test]
    fn a_rooms_own_navigator_entries_are_left_out() {
        let s = of("<RoomDeviceData><RoomDeviceDataVersion>1</RoomDeviceDataVersion><OrderedWatchList><device><deviceid>4294966295</deviceid><order>1</order><hidden>0</hidden></device><device><deviceid>8</deviceid><order>2</order><hidden>0</hidden></device></OrderedWatchList><OrderedTVList><device><deviceid>4294966295</deviceid><order>1</order><hidden>0</hidden></device></OrderedTVList></RoomDeviceData>", "<v/>");
        assert_eq!(s.settings["Menu Watch"].shown.as_str(), "item 8");
        assert!(!s.settings.contains_key("Menu Channels"), "a menu with only the room's own entries is not compared");
    }
}
