//! What the house looks like now. Read once (`navigator/rooms`), then kept current by the
//! controller's own `OnVariableChanged` events: the answer carries a table that says which variable
//! feeds which field.
use area::{LiveEvent, Value};
use kit::Icon;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Rooms { pub rooms: Vec<Room>, pub watch: HashMap<String, Feeds> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Feeds { pub group: String, pub id: i64, pub room: i64, pub field: String, #[serde(rename = "as")] pub kind: String }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Room { pub id: i64, pub name: String, pub place: Vec<String>, pub floor: Option<String>, pub hidden: bool, pub temp_hidden: bool, pub lights: Vec<Light>, pub climate: Vec<Climate>, pub fans: Vec<Fan>, pub others: Vec<Other>, pub av: Av }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Light { pub id: i64, pub name: String, pub on: Option<bool>, pub level: Option<f64>, pub dimmable: bool, pub on_from_level: bool, pub known: bool, /** It has a color. */ pub color: bool, /** What color: `x,y,mode`. */ pub chroma: String, pub kelvin: Option<f64> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Climate {
    pub id: i64, pub name: String, pub scale: String, pub temperature: Option<f64>, pub heat_setpoint: Option<f64>, pub cool_setpoint: Option<f64>, pub single_setpoint: Option<f64>, pub humidity: Option<f64>, pub outdoor_temperature: Option<f64>,
    pub hvac_mode: String, pub fan_mode: String, pub hold_mode: String, pub hvac_state: String, pub message: String, pub connected: Option<bool>, pub hvac_modes: Vec<String>, pub fan_modes: Vec<String>, pub hold_modes: Vec<String>,
    /// False: the thermostat has no outside sensor, and the 0 it reports for it means nothing.
    pub has_outdoor: Option<bool>,
}
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Fan { pub id: i64, pub name: String, pub on: Option<bool>, pub speed: Option<f64>, /** How many speeds it has, if it says so. */ pub speeds: Option<i64> }
impl Fan {
    /// The speed it runs at now: 0 when it is off, whatever speed it still names.
    pub fn runs(&self) -> Option<i64> { if self.on == Some(false) { Some(0) } else { self.speed.map(|s| s.round() as i64) } }
    /// Why it cannot go one step up or down; empty when it can, or when it does not say.
    pub fn ends(&self, up: bool) -> &'static str {
        match (up, self.runs(), self.speeds) {
            (true, Some(n), Some(top)) if n >= top => "It is at its highest speed",
            (false, Some(0), Some(_)) => "It is off",
            (false, Some(1), Some(_)) => "It is at its lowest speed. Turn it off with its switch",
            _ => "",
        }
    }
}
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Other {
    /** The item with the network address. */ pub driver: i64,
    pub id: i64, pub name: String, pub model: Option<String>, pub kind: String, pub proxy: String, pub can: Can, pub words: Words,
    /// A keypad: what can be pressed.
    pub buttons: Vec<Pushed>,
    /// A shade: where it is and where it goes.
    pub level: Option<f64>, pub target: Option<f64>, pub opening: Option<bool>, pub closing: Option<bool>,
    /// A contact or a relay.
    pub closed: Option<bool>,
    pub lock: String, pub battery: String, pub last: String,
    /// An alarm partition.
    pub state: String, pub armed: String, pub text: String, pub trouble: String, pub alarm: String, pub arm_failed: String, pub delay: Option<i64>, pub open_zones: Option<i64>,
}
/// A button of a keypad.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Pushed { pub id: i64, pub name: String }
/// What a shade or an alarm can do.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Can { pub level: bool, pub stop: bool, pub low: f64, pub high: f64, pub arm: Vec<String>, pub code_to_arm: bool }
/// How a contact or relay is spoken of.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Words { pub open: String, pub closed: String, pub to_open: String, pub to_close: String, pub tells: String, pub alarm: bool, pub way_in: bool }
/// How much a state wants to be seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mood { Quiet, On, Look, Danger }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Av { pub selected: Option<i64>, pub video: Option<i64>, pub audio: Option<i64>, pub power: Option<bool>, pub volume: Option<i64>, pub muted: Option<bool>, pub discrete_volume: Option<bool>, pub volume_device: Option<i64> }

impl Av {
    /// What the room plays, if anything.
    pub fn playing(&self) -> Option<i64> { self.selected.filter(|&d| d > 0) }
    /// A volume the room really knows: -1 means "no volume".
    pub fn level(&self) -> Option<i64> { self.volume.filter(|v| (0..=100).contains(v)) }
}
impl Room {
    pub fn lights_on(&self) -> usize { self.lights.iter().filter(|l| l.on == Some(true)).count() }
    pub fn temperature(&self) -> Option<String> { self.climate.iter().find_map(|t| t.reading().map(|v| degrees(v, &t.scale))) }
}
/// A thing that has told the controller nothing about itself.
pub const SILENT: &str = "No state yet";
impl Other {
    /// It should say how it is, and does not.
    pub fn silent(&self) -> bool { matches!(self.kind.as_str(), "shade" | "lock" | "sensor" | "relay") && self.says().0 == SILENT }
    /// How it is now, in words.
    pub fn says(&self) -> (String, Mood) {
        let quiet = |t: &str| (t.to_string(), Mood::Quiet);
        match self.kind.as_str() {
            "shade" => {
                if self.opening == Some(true) { return ("Opening".into(), Mood::On) }
                if self.closing == Some(true) { return ("Closing".into(), Mood::On) }
                match self.level { None => quiet(SILENT), Some(v) if v <= self.can.low => quiet("Closed"), Some(v) if v >= self.can.high.max(1.0) => ("Open".into(), Mood::On), Some(v) => (format!("{v:.0}% open"), Mood::On) }
            }
            "lock" => match self.lock.to_lowercase().as_str() { "locked" => quiet("Locked"), "unlocked" => ("Unlocked".into(), Mood::Look), "" | "unknown" => quiet(SILENT), "fault" => ("Jammed or faulty".into(), Mood::Danger), _ => (self.lock.clone(), Mood::Look) },
            "sensor" | "relay" => {
                let w = &self.words;
                let Some(closed) = self.closed else { return quiet(SILENT) };
                let word = if closed { &w.closed } else { &w.open };
                let seen = matches!((w.tells.as_str(), closed), ("closed", true) | ("open", false));
                (word.clone(), if !seen { Mood::Quiet } else if w.alarm { Mood::Danger } else if w.way_in || (self.kind == "sensor" && word == "Open") { Mood::Look } else { Mood::On })
            }
            "security" => {
                let up = self.state.to_uppercase();
                let zones = self.open_zones.filter(|&n| n > 0).map(|n| if n == 1 { ", 1 zone open".to_string() } else { format!(", {n} zones open") }).unwrap_or_default();
                let armed = if self.armed.is_empty() { String::new() } else { format!(": {}", self.armed) };
                let left = self.delay.filter(|&n| n > 0).map(|n| format!(", {n} s left")).unwrap_or_default();
                match up.as_str() {
                    "" => quiet(""),
                    s if s.starts_with("DISARMED") => (format!("Disarmed{zones}"), if zones.is_empty() { Mood::Quiet } else { Mood::Look }),
                    "ARMED" => (format!("Armed{armed}"), Mood::On),
                    "EXIT_DELAY" => (format!("Arming{left}"), Mood::Look),
                    "ENTRY_DELAY" => (format!("Somebody came in{left}"), Mood::Danger),
                    "ALARM" => (if self.alarm.is_empty() { "ALARM".into() } else { format!("ALARM: {}", self.alarm) }, Mood::Danger),
                    "OFFLINE" => ("The panel does not answer".into(), Mood::Danger),
                    _ => (up[..1].to_string() + &up[1..].to_lowercase().replace('_', " "), Mood::Look),
                }
            }
            _ => quiet(""),
        }
    }
    /// A door, a gate or a lock that is open now, or something that gives alarm.
    pub fn open_now(&self) -> bool { self.kind != "shade" && self.says().1 >= Mood::Look }
    /// A battery that wants changing.
    pub fn battery_low(&self) -> bool { matches!(self.battery.to_lowercase().as_str(), "warning" | "critical" | "low") }
    /// The switch of a relay that is on or off (a fireplace, a fountain), else none.
    pub fn is_switch(&self) -> bool { self.kind == "relay" && self.words.closed == "On" }
}
impl Climate {
    pub fn away(&self) -> bool { self.connected == Some(false) }
    /// The one temperature it is set to, when it knows no other two (an air conditioner): those then stand at 0.
    pub fn one(&self) -> Option<f64> { self.single_setpoint.filter(|v| *v != 0.0 && self.heat_setpoint.unwrap_or(0.0) == 0.0 && self.cool_setpoint.unwrap_or(0.0) == 0.0) }
    /// The temperature, if there is one: a thermostat that is not connected reports 0.
    pub fn reading(&self) -> Option<f64> { self.temperature.filter(|v| !self.away() || *v != 0.0) }
}
/// What is said about a path of another kind than the ones that were seen.
pub const NO_PATH: &str = "The controller gave a path this program cannot read.";
/// "Multi Tuner V2 > Office Receiver > Office": the devices of a path, and the room it ends in.
pub fn path<'a>(devices: impl Iterator<Item = (i64, Option<&'a str>)>, room: &str) -> String { devices.map(|(id, n)| n.map_or_else(|| gone(id), str::to_string)).chain([room.to_string()]).collect::<Vec<_>>().join(" > ") }
pub fn gone(id: i64) -> String { format!("a device that is gone ({id})") }

/// `71.5°F`, `72°F`.
pub fn degrees(v: f64, scale: &str) -> String { let v = (v * 10.0).round() / 10.0; if v.fract() == 0.0 { format!("{v:.0}\u{b0}{scale}") } else { format!("{v:.1}\u{b0}{scale}") } }

/// The icon for a device, from its kind and proxy name.
pub fn icon(kind: &str, proxy: &str) -> Icon {
    if proxy == "roomdevice" { return Icon::Room }
    // The same picture as on every other page.
    let known = kit::Kind::of(&kit::kind::Facts { proxy, ..Default::default() });
    if !matches!(known.key, "device" | "driver") { return known.icon }
    match kind {
        "light" => Icon::Light, "thermostat" => Icon::Thermostat, "fan" => Icon::Fan, "av" => Icon::Speaker, "shade" => Icon::Blinds, "lock" => Icon::Lock, "camera" => Icon::Camera, "security" => Icon::Security, "sensor" => Icon::Sensor, "relay" => Icon::Relay,
        "remote" => Icon::Remote, "keypad" => Icon::Keypad, "screen" => Icon::Touchscreen, "intercom" => Icon::Intercom, "controller" => Icon::Controller, "scene" => Icon::Scene, "menu" => Icon::List, _ => Icon::Device,
    }
}
pub fn kind_words(kind: &str) -> &'static str {
    match kind { "light" => "Light", "thermostat" => "Thermostat", "fan" => "Fan", "shade" => "Shade", "lock" => "Lock", "camera" => "Camera", "security" => "Security", "sensor" => "Sensor", "relay" => "Relay", "remote" => "Remote", "keypad" => "Keypad", "screen" => "Screen", "intercom" => "Intercom", "button" => "Home screen button", "controller" => "Controller", "av" => "Audio and video", "scene" => "Lighting scene", "menu" => "Menu item", _ => "Other" }
}

/// How long the newest event of a variable is put on top of a new read. Longer than a slow read takes: with less, an
/// event that came while a big project was read was lost, and the old volume stood on screen.
const LATE: Duration = Duration::from_secs(20);
struct Seen { key: String, value: String, at: Instant }
/// The model on screen.
#[derive(Default)]
pub struct Live { from: Option<Arc<Rooms>>, pub now: Rooms, names: HashMap<i64, String>, late: Vec<Seen>, /** Counts every change, to know when rows must be made again. */ pub version: u64 }

impl Live {
    /// Take a new answer. Events that came while it was read may be newer than it: they are put on top.
    pub fn take(&mut self, r: &Arc<Rooms>) {
        if self.from.as_ref().is_some_and(|f| Arc::ptr_eq(f, r)) { return }
        self.from = Some(r.clone());
        self.now = (**r).clone();
        self.names = r.rooms.iter().flat_map(|r| r.lights.iter().map(|d| (d.id, &d.name)).chain(r.climate.iter().map(|d| (d.id, &d.name))).chain(r.fans.iter().map(|d| (d.id, &d.name))).chain(r.others.iter().map(|d| (d.id, &d.name)))).map(|(i, n)| (i, n.clone())).collect();
        self.version += 1;
        self.late.retain(|s| s.at.elapsed() < LATE);
        for s in std::mem::take(&mut self.late) { self.put(&s.key, &s.value); self.late.push(s) }
    }
    pub fn ready(&self) -> bool { self.from.is_some() }
    pub fn room(&self, id: i64) -> Option<&Room> { self.now.rooms.iter().find(|r| r.id == id) }
    pub fn name(&self, id: i64) -> String { self.names.get(&id).cloned().unwrap_or_else(|| format!("Device {id}")) }

    /// One event. Returns true when the model has to be read again.
    pub fn event(&mut self, e: &LiveEvent) -> bool {
        if e.name != "OnVariableChanged" { return e.kind == "event" }
        let text = |k: &str| match &e.data[k] { Value::String(s) => Some(s.trim().to_string()), Value::Number(n) => Some(n.to_string()), _ => None };
        let (Some(d), Some(v), Some(value)) = (text("iddevice"), text("idvariable"), text("value")) else { return false };
        let key = format!("{d}:{v}");
        if !self.now.watch.contains_key(&key) { return false }
        let again = self.put(&key, &value);
        self.late.retain(|s| s.key != key && s.at.elapsed() < LATE);
        self.late.push(Seen { key, value, at: Instant::now() });
        again
    }
    /// What a room said about itself in the answer to a command. A field that just had an event keeps it: of several quick
    /// presses the last event is newer than the answer to the first.
    pub fn answered(&mut self, state: &Value) {
        let Some(room) = state["room"].as_i64() else { return };
        for k in ["selected", "video", "audio", "volume", "power", "muted"] {
            let value = match &state[k] { Value::Bool(b) => if *b { "1" } else { "0" }.to_string(), Value::Number(n) => n.to_string(), _ => continue };
            let Some(key) = self.now.watch.iter().find(|(_, f)| f.group == "av" && f.room == room && f.field == k).map(|(key, _)| key.clone()) else { continue };
            if self.late.iter().any(|s| s.key == key && s.at.elapsed() < Duration::from_secs(2)) { continue }
            self.put(&key, &value);
            self.late.retain(|s| s.key != key);
            self.late.push(Seen { key, value, at: Instant::now() });
        }
    }
    fn put(&mut self, key: &str, raw: &str) -> bool {
        let Some(f) = self.now.watch.get(key).cloned() else { return false };
        if f.group == "reload" { return true }
        let Some(room) = self.now.rooms.iter_mut().find(|r| r.id == f.room) else { return false };
        let yes = matches!(raw.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes");
        let num = raw.parse::<f64>().ok().filter(|v| v.is_finite());
        let int = num.map(|v| v.round() as i64);
        let list = || raw.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>();
        match f.group.as_str() {
            "light" => if let Some(l) = room.lights.iter_mut().find(|l| l.id == f.id) { match f.field.as_str() { "on" => l.on = Some(yes), "level" => { l.level = num; if l.on_from_level { l.on = num.map(|v| v > 0.0) } } "chroma" => l.chroma = raw.into(), "kelvin" => l.kelvin = num, _ => {} } },
            "fan" => if let Some(l) = room.fans.iter_mut().find(|l| l.id == f.id) { match f.field.as_str() { "on" => l.on = Some(yes), "speed" => l.speed = num, _ => {} } },
            "thermostat" => if let Some(t) = room.climate.iter_mut().find(|l| l.id == f.id) { match f.field.as_str() {
                "temperature" => t.temperature = num, "heat_setpoint" => t.heat_setpoint = num, "cool_setpoint" => t.cool_setpoint = num, "single_setpoint" => t.single_setpoint = num, "humidity" => t.humidity = num, "outdoor_temperature" => t.outdoor_temperature = num,
                "hvac_mode" => t.hvac_mode = raw.into(), "fan_mode" => t.fan_mode = raw.into(), "hold_mode" => t.hold_mode = raw.into(), "hvac_state" => t.hvac_state = raw.into(), "message" => t.message = raw.into(), "connected" => t.connected = Some(yes),
                "hvac_modes" => t.hvac_modes = list(), "fan_modes" => t.fan_modes = list(), "hold_modes" => t.hold_modes = list(), _ => {}
            } },
            "other" => if let Some(o) = room.others.iter_mut().find(|o| o.id == f.id) { match f.field.as_str() {
                "level" => o.level = num, "target" => o.target = num, "opening" => o.opening = Some(yes), "closing" => o.closing = Some(yes), "closed" => o.closed = Some(yes),
                "lock" => o.lock = raw.into(), "battery" => o.battery = raw.into(), "last" => o.last = raw.into(),
                "state" => o.state = raw.into(), "armed" => o.armed = raw.into(), "text" => o.text = raw.into(), "trouble" => o.trouble = raw.into(), "alarm" => o.alarm = raw.into(), "arm_failed" => o.arm_failed = raw.into(),
                "delay" => o.delay = int, "open_zones" => o.open_zones = int, _ => {}
            } },
            "av" => { let a = &mut room.av; match f.field.as_str() { "selected" => a.selected = int, "video" => a.video = int, "audio" => a.audio = int, "power" => a.power = Some(yes), "volume" => a.volume = int, "muted" => a.muted = Some(yes), "discrete_volume" => a.discrete_volume = Some(yes), "volume_device" => a.volume_device = int, _ => {} } }
            _ => {}
        }
        self.version += 1;
        false
    }
}
