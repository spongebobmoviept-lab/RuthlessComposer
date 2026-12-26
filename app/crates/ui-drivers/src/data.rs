//! The shapes of the answers, and the one list of drivers made from all places.
use area::Value;
use chrono::Datelike;
use c4_area_drivers::library::compare_versions;
use kit::{Icon, tree};
use serde::Deserialize;
use std::collections::HashMap;

impl Project {
    /// The row System Design has for this device.
    pub fn row_of(&self, id: i64) -> i64 { self.drivers.iter().flat_map(|d| &d.used_by).find(|b| b.id == id && b.shown > 0).map_or(id, |b| b.shown) }
}
/// A driver of the library or of the online database: both use the same words.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub source: String, pub file: String, pub name: String, pub manufacturer: String, pub model: String, pub creator: String, pub version: String, pub control: String, /// How it reaches its device, as its connections say.
    pub method: String,
    pub proxies: Vec<String>, pub categories: Vec<String>, pub commands: Vec<String>, pub agent: bool, pub certified: bool, pub beta: bool, pub encrypted: bool, pub modified: String, pub min_os: String,
    pub notes: Vec<String>, pub replaces: Vec<String>, pub versions: Vec<Version>,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Version { pub version: String, pub path: String, pub size: u64, pub sha: Option<String>, pub mtime: i64, pub source: String, pub added: String, /// In how many places of this computer exactly this file lies.
    pub places: usize }
/// My Drivers as the area crate keeps it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Pins { pub pins: Vec<String> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Library { pub drivers: Vec<Entry>, pub pins: Vec<String>, pub roots: Vec<Root>, pub unreadable: Vec<Value>, pub stats: Stats }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Root { pub path: String, pub label: String, pub builtin: bool, pub exists: bool, pub count: usize }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Stats { pub with_file: usize, pub files: usize }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Online { pub total: usize, pub results: Vec<Entry> }

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Project { pub drivers: Vec<Used>, pub rooms: Vec<Room> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Used { pub file: String, pub name: String, pub manufacturer: String, pub model: String, pub proxy: String, pub control: String, pub method: String, pub agent: bool, pub controller_version: String, pub local_version: Option<String>, pub used_by: Vec<By> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct By { pub id: i64, /** The room it is in; 0: not known. */ pub room_id: i64, /// The number of its row in System Design: a device and its first proxy are one row there.
    pub shown: i64, pub name: String, pub kind: String, pub room: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Room { pub id: i64, pub name: String, pub path: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Check { pub files: HashMap<String, Option<Entry>>, pub failed: usize }

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Found { pub manufacturer: String, pub model: String, #[serde(rename = "type")] pub kind: String, pub proxy: String, pub driver: String, pub ip: String, pub host: String, /// The name the controller knows it by; empty when only this computer heard it.
    pub uuid: String, /// Typed in the window that adds it.
    #[serde(skip)] pub name: String, /// Its own room, when several are added at once.
    #[serde(skip)] pub room: Option<i64>, pub in_library: bool, pub seen_by: String, pub item: Option<Named>, pub same_driver: Vec<Named> }
impl Found {
    /// What the new device is tied to: only the controller can tie it, and only to what it heard itself.
    pub fn tie(&self) -> Option<&str> { (self.seen_by == "controller" && !self.uuid.is_empty()).then_some(self.uuid.as_str()) }
    /// The name it gets in the project: the one somebody typed, else what it calls itself.
    pub fn label(&self) -> &str { if !self.name.is_empty() { &self.name } else if self.model.is_empty() { &self.host } else { &self.model } }
    /// Its address, when the controller did not hear it itself: then it has to be told.
    pub fn at(&self) -> Option<&str> { (self.seen_by != "controller" && !self.ip.is_empty()).then_some(self.ip.as_str()) }
    /// What tells it from the others that announce themselves.
    pub fn key(&self) -> String { if self.uuid.is_empty() { format!("{} {}", self.host, self.ip) } else { self.uuid.clone() } }
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Named { pub id: i64, pub name: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct FoundList { pub devices: Vec<Found>, pub note: Option<String> }

/// The driver files the controller holds, from its own file service.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Held { pub files: Vec<HeldFile>, pub can_remove: usize }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct HeldFile { pub file: String, pub name: String, pub manufacturer: String, pub model: String, pub creator: String, pub version: String, pub modified: String, pub kind: String, pub used: usize, pub control4: bool, pub can_remove: bool, pub why_not: String }
impl Held {
    pub fn of(&self, file: &str) -> Option<&HeldFile> { self.files.iter().find(|f| f.file.eq_ignore_ascii_case(file)) }
}
/// The version of the file on the controller, when the devices run another one than that.
pub fn other_file<'a>(have: &str, there: Option<&'a str>) -> Option<&'a str> { there.filter(|t| !t.is_empty() && !have.is_empty() && compare_versions(t, have).is_ne()) }
/// A file that only the controller has, as a row for the pane at the right.
pub fn held_row(f: &HeldFile) -> Row { Row { id: file_key(&f.file), e: Entry { file: f.file.clone(), name: f.name.clone(), manufacturer: f.manufacturer.clone(), model: f.model.clone(), creator: f.creator.clone(), version: f.version.clone(), modified: f.modified.clone(), agent: f.kind == "agent", ..Default::default() }, ..Default::default() } }
/// The day that is written in a driver file or in the database, for sorting: days since year 1. `None`: nobody knows it.
pub fn day(s: &str) -> Option<i64> { kit::when::read_day(s).map(|d| i64::from(d.num_days_from_ce())) }
/// "1 driver", "3 drivers".
pub fn count(n: usize, one: &str, many: &str) -> String { format!("{n} {}", if n == 1 { one } else { many }) }

pub fn file_key(file: &str) -> i64 { tree::key(&file.to_ascii_lowercase()) }
pub fn newer(a: &str, b: &str) -> bool { compare_versions(a, b).is_gt() }

/// The type of a driver in plain words, for the Device Type column, the type filter and search.
/// This builds on [`area::kind_name`] and cleans the few proxies that still carry a model code or a
/// long part number, so a keypad reads "Keypad" (not "Keypad kpz-11-w") and a DIN-rail module reads
/// by its function ("Light", "Relay"), the same word the single-channel versions already use.
pub fn kind_name(p: &str) -> String {
    let low = p.trim().to_ascii_lowercase();
    let bare = low.strip_prefix("control4_").unwrap_or(&low);
    // A keypad whose proxy names its model: show the kind, not the model code.
    if bare == "keypad" || bare.starts_with("keypad_") || bare.ends_with("_keypad") || bare.contains("_keypad_") { return "Keypad".into() }
    // DIN-rail modules and panels name their channel count and function: show the function, the way
    // the single-channel dimmers, relays and switches already read.
    if let Some(rest) = bare.strip_prefix("din_rail_") {
        if rest.contains("relay") { return "Relay".into() }
        if rest.contains("ethernet") || rest.contains("switch") { return "Network switch".into() }
        if rest.contains("dimmer") || rest.contains("0-10v") || rest.contains("fpd") || rest.contains("light") { return "Light".into() }
        if rest.contains("panel") { return "Power panel".into() }
    }
    area::kind_name(p)
}
/// How a driver talks to its device, in words. A building block (a proxy) names itself there.
/// Control Method of one driver: what its connections say, else what its file says.
pub fn method(e: &Entry) -> String { if e.method.is_empty() { control_name(&e.control) } else { e.method.clone() } }
pub fn control_name(c: &str) -> String {
    match c.to_ascii_lowercase().as_str() {
        "" => String::new(), "lua_gen" => "Network or other".into(), "ir" | "ir_gen" => "Infrared".into(), "serial" | "serial_gen" => "Serial".into(), "av_gen" => "Infrared or serial codes".into(),
        "zigbee" => "Zigbee".into(), "zwave" => "Z-Wave".into(), "ip" | "tcp" | "network" => "Network".into(), "relay" => "Relay".into(), "contact" => "Contact".into(),
        low if low.starts_with("control4") || low.starts_with("c4_") => "Control4's own".into(),
        _ => { let k = kind_name(c); if k.eq_ignore_ascii_case(&c.replace(['_', '-'], " ")) { k } else { format!("Built in ({k})") } }
    }
}
/// Its kind, as every page shows it: what it is, never how it stands.
pub fn icon_of(e: &Entry) -> Icon { kit::kind::icon_of(&facts(&e.proxies.join(","), e.categories.first().map_or("", |c| c), &e.name, &e.file, e.agent)) }
pub fn facts<'a>(proxy: &'a str, category: &'a str, name: &'a str, file: &'a str, agent: bool) -> kit::kind::Facts<'a> { kit::kind::Facts { proxy, category, name, file, agent } }

/// Its types in words, each once: a driver may bring three lights.
fn kinds(p: &[String]) -> String { let mut v: Vec<String> = Vec::new(); for k in p { let k = kind_name(k); if !v.contains(&k) { v.push(k) } } v.join(", ") }

/// One driver, wherever it is.
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub id: i64, pub e: Entry, pub kinds: String,
    /// Version on this computer, online, and on the controller with how many devices use it.
    pub here: Option<String>, pub online: Option<String>, pub used: Option<(String, usize)>,
    pub pinned: bool,
    /// Another driver of the list has the same name, and maker and model do not say which is which.
    pub twin: bool,
}
impl Row {
    pub fn name(&self) -> &str { if self.e.name.is_empty() { &self.e.file } else { &self.e.name } }
    /// What a list calls it. Two with the same name that maker and model do not tell apart get their file name with it.
    pub fn title(&self) -> String { if self.twin { format!("{} ({})", self.name(), self.e.file) } else { self.name().into() } }
    pub fn version(&self) -> &str { [self.used.as_ref().map(|u| &u.0), self.here.as_ref(), self.online.as_ref()].into_iter().flatten().fold("", |a, b| if a.is_empty() || newer(b, a) { b } else { a }) }
    pub fn place(&self) -> String {
        let mut v = Vec::new();
        if let Some((_, n)) = &self.used { v.push(format!("In project ({n})")) }
        if self.here.is_some() { v.push("This computer".into()) }
        if self.online.is_some() { v.push("Online".into()) }
        if v.is_empty() { "No file yet".into() } else { v.join(", ") }
    }
    /// Why another version of it cannot be put on the controller; empty: it can.
    pub fn built_in(&self) -> &'static str { if self.used.as_ref().is_some_and(|u| u.0.is_empty()) { State::NoNumber.why() } else { "" } }
    /// It can be added without anybody looking for a file.
    pub fn can_add(&self) -> bool { !self.e.agent }
}
pub fn used_entry(u: &Used) -> Entry { Entry { file: u.file.clone(), name: u.name.clone(), manufacturer: u.manufacturer.clone(), model: u.model.clone(), version: u.controller_version.clone(), control: u.control.clone(), method: u.method.clone(), proxies: u.proxy.split(", ").filter(|p| !p.is_empty()).map(str::to_string).collect(), agent: u.agent, ..Default::default() } }

/// Library, project and online rows as one list, each file once.
pub fn merge(lib: Option<&Library>, project: Option<&Project>, online: &[&Entry]) -> Vec<Row> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Row> = Vec::new();
    let mut put = |e: &Entry| -> usize { *at.entry(e.file.to_ascii_lowercase()).or_insert_with(|| { out.push(Row { id: file_key(&e.file), e: e.clone(), kinds: kinds(&e.proxies), ..Default::default() }); out.len() - 1 }) };
    let (mut here, mut used, mut net) = (vec![], vec![], vec![]);
    for e in lib.iter().flat_map(|l| &l.drivers) { let i = put(e); if e.source == "file" { here.push((i, e.version.clone())) } }
    for u in project.iter().flat_map(|p| &p.drivers) { let i = put(&used_entry(u)); used.push((i, (u.controller_version.clone(), u.used_by.len()))) }
    for e in online { let i = put(e); net.push((i, (*e).clone())) }
    for (i, v) in here { out[i].here = Some(v) }
    for (i, v) in used { out[i].used = Some(v) }
    for (i, e) in net {
        out[i].online = Some(e.version.clone());
        // The database knows more than a name.
        if out[i].here.is_none() && out[i].used.is_none() { out[i].kinds = kinds(&e.proxies); out[i].e = e } else { out[i].e.certified = e.certified; if out[i].e.categories.is_empty() { out[i].e.categories = e.categories } }
    }
    out
}

const MINE: &str = "system.my_drivers";
/// My Drivers, the one list of this name: System Design > Items > My Drivers shows it too, and keeps its order and folders.
pub fn mine(cx: &area::Cx) -> Vec<String> { files(cx.settings, MINE) }
fn files(s: &area::Settings, key: &str) -> Vec<String> { s.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(|f| f.as_str().map(String::from)).collect()).unwrap_or_default() }
/// Put a driver on it, or take it off.
pub fn set_mine(s: &mut area::Settings, file: &str, on: bool) {
    let mut l = files(s, MINE);
    let there = l.iter().any(|f| f.eq_ignore_ascii_case(file));
    if there == on { return }
    if on { l.push(file.into()) } else { l.retain(|f| !f.eq_ignore_ascii_case(file)) }
    s.set(MINE, l);
}
/// What an AI pinned or unpinned since the last look comes into the list as well.
pub fn take_pins(s: &mut area::Settings, pins: &[String]) {
    const SEEN: &str = "drivers.pins";
    let seen = files(s, SEEN);
    if seen == pins { return }
    let has = |l: &[String], f: &str| l.iter().any(|x| x.eq_ignore_ascii_case(f));
    for f in pins.iter().filter(|f| !has(&seen, f)) { set_mine(s, f, true) }
    for f in seen.iter().filter(|f| !has(pins, f)) { set_mine(s, f, false) }
    s.set(SEEN, pins.to_vec());
}
/// The rows, with the mark of My Drivers, and the ones that share their name.
pub fn mark(mut rows: Vec<Row>, mine: &[String]) -> Vec<Row> {
    let whole = |r: &Row| [r.name(), &r.e.manufacturer, &r.e.model].map(str::to_lowercase);
    let (mut n, mut same): (HashMap<String, usize>, HashMap<[String; 3], usize>) = Default::default();
    for r in &rows { *n.entry(r.name().to_lowercase()).or_default() += 1; *same.entry(whole(r)).or_default() += 1 }
    for r in &mut rows {
        r.pinned = mine.iter().any(|f| f.eq_ignore_ascii_case(&r.e.file));
        r.twin = same[&whole(r)] > 1 || r.e.manufacturer.is_empty() && r.e.model.is_empty() && n[&r.name().to_lowercase()] > 1;
    }
    rows
}

/// How well a driver fits the words; 0: not at all.
pub fn score(r: &Row, words: &[&str]) -> i32 {
    // Names without a file come after what is really there.
    if words.is_empty() { return if r.version().is_empty() && r.used.is_none() && r.here.is_none() { 1 } else { 2 } }
    let (name, model) = (r.name().to_lowercase(), r.e.model.to_lowercase());
    let hay = format!("{} {} {} {} {} {}", r.e.file, r.e.manufacturer, r.e.creator, r.e.proxies.join(" "), r.kinds, r.e.categories.join(" ")).to_lowercase();
    let mut s = 0;
    for w in words {
        s += if name.starts_with(w) { 30 } else if name.contains(w) || model.contains(w) { 20 } else if hay.contains(w) { 10 } else if r.e.commands.iter().any(|c| c.to_lowercase().contains(w)) { 2 } else { return 0 };
    }
    s
}

/// What stands in the way of "up to date" for a driver of the project.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { UpdateOnline, UpdateHere, /** The controller has the newer file already, its devices still run the old one. */ Behind, Unsaved, NewerThere, Same, /** Same as here, and the online database was not asked. */ SameHere, NoNumber }
impl State {
    /// `online`: what the database has, `None` when it could not be asked or does not know the driver. `file`: the version of
    /// the file that lies on the controller, when that is known.
    pub fn of(u: &Used, online: Option<&Entry>, file: Option<&str>) -> State {
        let have = &u.controller_version;
        if have.is_empty() { return State::NoNumber }
        let here = u.local_version.as_deref();
        let file = file.filter(|f| newer(f, have));
        if let Some(o) = online && newer(&o.version, have) && here.is_none_or(|h| !newer(h, &o.version)) && file.is_none_or(|f| newer(&o.version, f)) { return State::UpdateOnline }
        if let Some(f) = file && here.is_none_or(|h| !newer(h, f)) { return State::Behind }
        match here { None => State::Unsaved, Some(h) if newer(h, have) => State::UpdateHere, Some(h) if newer(have, h) => State::NewerThere, _ if online.is_some() => State::Same, _ => State::SameHere }
    }
    pub fn can_update(self) -> bool { matches!(self, State::UpdateOnline | State::UpdateHere | State::Behind) }
    pub fn words(self) -> &'static str { match self { State::UpdateOnline | State::UpdateHere | State::Behind => "Update available", State::Unsaved => "Only on the controller", State::NewerThere => "Older copy on this computer", State::Same => "Up to date", State::SameHere => "Same as this computer", State::NoNumber => "Built in" } }
    pub fn why(self) -> &'static str { match self { State::UpdateOnline => "The online database has a newer version than the controller.", State::UpdateHere => "This computer has a newer version than the controller.", State::Unsaved => "The controller has it and this computer has no copy. It works as it is. Copy it to this computer to keep a spare.", State::NewerThere => "The controller has a newer version than this computer.", State::Behind => "The newer file is on the controller already, but the devices still run the old version. Update Driver finishes it.", State::Same => "The controller has the newest version that the online database knows.", State::SameHere => "The controller and this computer have the same version. Whether there is a newer one online is not known.", State::NoNumber => "This is part of the controller's own software. It is updated with the controller." } }
    pub fn icon(self) -> Icon { match self { State::UpdateOnline => Icon::Download, State::UpdateHere => Icon::Upload, State::Unsaved => Icon::Info, State::NewerThere => Icon::Backup, State::Behind => Icon::Upload, State::Same => Icon::Ok, State::SameHere => Icon::Driver, State::NoNumber => Icon::Agent } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn used(v: &str, here: Option<&str>) -> Used { Used { controller_version: v.into(), local_version: here.map(Into::into), ..Default::default() } }
    #[test]
    fn says_what_to_update() {
        let on = |v: &str| Entry { version: v.into(), ..Default::default() };
        let of = |v: &str, here: Option<&str>, net: Option<&str>, file: Option<&str>| State::of(&used(v, here), net.map(on).as_ref(), file);
        assert_eq!(of("9", Some("9"), Some("10"), None), State::UpdateOnline);
        assert_eq!(of("9", Some("12"), Some("10"), None), State::UpdateHere);
        assert_eq!(of("12", Some("9"), Some("10"), None), State::NewerThere);
        assert_eq!(of("9", None, None, None), State::Unsaved);
        assert_eq!(of("", None, Some("3"), None), State::NoNumber);
        // Up to date is only said when the online database was asked and has nothing newer.
        assert_eq!((of("9", Some("9"), Some("9"), Some("9")), of("9", Some("9"), None, Some("9"))), (State::Same, State::SameHere));
        // The file alone does not count: the devices run what they loaded.
        assert_eq!((of("9", None, None, Some("10")), of("9", Some("10"), Some("10"), Some("10")), of("9", Some("11"), None, Some("10"))), (State::Behind, State::Behind, State::UpdateHere));
        assert!(State::Behind.can_update() && !State::SameHere.can_update());
    }
    #[test]
    fn names_are_words_not_code_names() {
        assert_eq!(kind_name("avswitch_232_altinex"), "A/V switch");
        assert_eq!(kind_name("aswitch"), "Audio switch");
        assert_eq!(kind_name("agent-example-wifi"), "Agent");
        assert_eq!(kind_name("pool_heater"), "Pool heater");
        assert_eq!(control_name("av_gen"), "Infrared or serial codes");
        assert_eq!(control_name("light_v2"), "Built in (Light)");
        assert_eq!(control_name("control4_lights_gen3"), "Control4's own");
        assert_eq!(control_name("lua_gen"), "Network or other");
        // A Lua driver for a serial port says so.
        assert_eq!(method(&Entry { control: "lua_gen".into(), method: "Serial".into(), ..Default::default() }), "Serial");
        assert_eq!((count(1, "driver", "drivers"), count(4, "driver", "drivers")), ("1 driver".to_string(), "4 drivers".to_string()));
        // Newest first works by the day: both ways of writing one are read.
        assert!(day("12/23/2026") > day("2026-09-29T10:00:00Z") && day("2026-09-29") > day("3/6/2018 03:20 PM") && day("").is_none());
    }
    #[test]
    fn only_what_the_controller_heard_is_tied() {
        let f = |by: &str, id: &str| Found { seen_by: by.into(), uuid: id.into(), host: "porch-01".into(), ..Default::default() };
        assert_eq!(f("controller", "example:fan-porch-01").tie(), Some("example:fan-porch-01"));
        assert_eq!(f("this computer", "").tie(), None);
        assert_eq!(f("controller", "").tie(), None);
        assert_eq!(f("controller", "x").label(), "porch-01");
    }
    #[test]
    fn there_is_one_list_of_my_drivers() {
        let mut s = area::Settings::default();
        s.set(MINE, vec!["tv.c4i".to_string()]);
        // Pinned before there was one list, or by an AI: it comes along, once.
        take_pins(&mut s, &["fan.c4z".into()]);
        assert_eq!(files(&s, MINE), ["tv.c4i", "fan.c4z"]);
        // Taken off in System Design: it does not come back by itself.
        set_mine(&mut s, "FAN.c4z", false);
        take_pins(&mut s, &["fan.c4z".into()]);
        assert_eq!(files(&s, MINE), ["tv.c4i"]);
        set_mine(&mut s, "fan.c4z", true);
        take_pins(&mut s, &[]);
        assert_eq!(files(&s, MINE), ["tv.c4i"]);
    }
    #[test]
    fn drivers_that_look_the_same_show_their_file() {
        let e = |f: &str, maker: &str, model: &str| Entry { file: f.into(), name: "Check Fan".into(), manufacturer: maker.into(), model: model.into(), source: "file".into(), ..Default::default() };
        let titles = |l: Vec<Entry>| mark(merge(Some(&Library { drivers: l, ..Default::default() }), None, &[]), &[]).iter().map(Row::title).collect::<Vec<_>>();
        assert_eq!(titles(vec![e("a.c4z", "Acme", "F1"), e("b.c4z", "ACME", "F1"), e("c.c4z", "Acme", "F2")]), ["Check Fan (a.c4z)", "Check Fan (b.c4z)", "Check Fan"]);
        assert_eq!(titles(vec![e("a.c4z", "Acme", "F1"), e("b.c4z", "", "")]), ["Check Fan", "Check Fan (b.c4z)"]);
    }
    #[test]
    fn a_device_type_is_never_a_file_word() {
        assert_eq!((kind_name("rf_am_fm"), kind_name("rf_cable"), kind_name("garden_pump")), ("AM/FM radio".into(), "Cable box".into(), "Garden pump".into()));
        // A keypad's model code and a DIN-rail module's part number are not shown as the type.
        assert_eq!((kind_name("control4_keypad_kpz-11-w"), kind_name("control4_keypad_kpz-61-w"), kind_name("keypad_proxy"), kind_name("lutron_hw_keypad")), ("Keypad".into(), "Keypad".into(), "Keypad".into(), "Keypad".into()));
        assert_eq!((kind_name("din_rail_8_channel_dimmer_module"), kind_name("din_rail_8_channel_relay_module"), kind_name("din_rail_8_port_ethernet_switch"), kind_name("din_rail_2_panel")), ("Light".into(), "Relay".into(), "Network switch".into(), "Power panel".into()));
        // A plain type is still spelled the usual way.
        assert_eq!((kind_name("light_v2"), kind_name("blind"), kind_name("amplifier")), ("Light".into(), "Blind".into(), "Amplifier".into()));
    }
    #[test]
    fn one_file_is_one_row() {
        let e = |f: &str, v: &str, s: &str| Entry { file: f.into(), version: v.into(), source: s.into(), name: "Lamp".into(), ..Default::default() };
        let lib = Library { drivers: vec![e("Lamp.c4z", "2", "file"), e("only_name.c4i", "", "catalog")], pins: vec!["lamp.c4z".into()], ..Default::default() };
        let pro = Project { drivers: vec![Used { file: "lamp.c4z".into(), controller_version: "1".into(), used_by: vec![By::default(); 3], ..Default::default() }], ..Default::default() };
        let r = merge(Some(&lib), Some(&pro), &[&e("LAMP.c4z", "3", "")]);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].version(), r[0].place().as_str(), mark(r.clone(), &["LAMP.c4z".into()])[0].pinned), ("3", "In project (3), This computer, Online", true));
        assert_eq!(r[1].place(), "No file yet");
    }
}
