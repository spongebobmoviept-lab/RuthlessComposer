//! What a dealer set in a house beside its tree: the Properties of the drivers, the announcements and the button screens.
//! Read out of a project in the words of a plan, and checked against the driver files.
//!
//! What a plan cannot hold is never left out quietly: every function here gives it back by name, with the reason. The value
//! of something that may be a password, a key, a code or an account is not even in what is given back.

use crate::{drivers::{txt, Drivers}, house::{either, state, Dev, House}, writer::{agents, list, pairs, say, st}};
use c4_ctx::{c4_core::{redact, xml::Element}, json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

// ------------------------------------------------------------------ the properties of a driver

/// One property as its driver file describes it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Prop { pub name: String, /** In capital letters: LIST, RANGED_INTEGER, DEVICE_SELECTOR. */ pub kind: String, pub default: String, pub choices: Vec<String>, pub least: Option<f64>, pub most: Option<f64>, /** The driver shows something with it: nobody sets it. */ pub shows: bool, /** Its driver calls it a password. */ pub password: bool }

/// The properties a driver has, in its own order.
pub fn props(dr: &Drivers, f: &str) -> Vec<Prop> {
    let Some(x) = dr.xml(f) else { return vec![] };
    let yes = |p: &Element, k: &str| txt(p, k).eq_ignore_ascii_case("true");
    x.find_all("config/properties/property").into_iter().filter(|p| !txt(p, "name").is_empty()).map(|p| {
        let kind = txt(p, "type").to_uppercase();
        Prop {
            name: txt(p, "name").into(), default: p.child_text("default").unwrap_or("").into(), choices: p.find_all("items/item").iter().map(|i| i.text_trim().to_string()).collect(),
            least: txt(p, "minimum").parse().ok(), most: txt(p, "maximum").parse().ok(), shows: yes(p, "readonly") || kind == "LABEL", password: yes(p, "password") || kind == "PASSWORD", kind,
        }
    }).collect()
}

/// The name of a property says that it holds a password, a key, a code or an account. Better one too many than one too few.
pub fn private(name: &str) -> bool {
    let mut words = vec![String::new()];
    let mut small = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || small && c.is_uppercase() { words.push(String::new()) }
        small = c.is_lowercase();
        if c.is_alphanumeric() { words.last_mut().expect("one is there").extend(c.to_lowercase()) }
    }
    const WORDS: [&str; 24] = ["user", "username", "userid", "login", "logon", "signin", "account", "email", "mail", "mails", "key", "keys", "pin", "pins", "code", "codes", "pass", "auth", "license", "licence", "serial", "kennwort", "passwort", "benutzer"];
    redact::is_secret(name) || c4_area_agents::state::is_secret_name(name) || words.iter().any(|w| WORDS.contains(&w.as_str()))
}
/// A text that is one of those itself, whatever its property is called: an address of a person, a password inside a web address, a long row of letters and digits.
pub(crate) fn telling(v: &str) -> bool {
    let v = v.trim();
    let long = v.len() >= 20 && v.chars().all(|c| c.is_ascii_alphanumeric() || "+/=_-".contains(c)) && v.chars().any(|c| c.is_ascii_digit()) && v.chars().any(|c| c.is_ascii_alphabetic());
    long || redact::strict(v) != v || redact::people(v) != v
}
/// A folder or a file of somebody's computer.
fn local(v: &str) -> bool { let l = v.trim().to_lowercase(); l.contains(":\\") || l.starts_with("\\\\") || l.starts_with("file:") || ["/home/", "/users/", "/root/", "/mnt/", "/volumes/"].iter().any(|p| l.starts_with(p)) }

/// Why a driver would not take this value.
pub fn fits(p: &Prop, v: &str) -> Result<(), String> {
    if p.kind == "LIST" && !p.choices.is_empty() && !p.choices.iter().any(|c| c == v.trim()) { return Err(format!("it is one of {}", p.choices.join(", "))) }
    if !p.kind.starts_with("RANGED_") || v.trim().is_empty() { return Ok(()) }
    let n = if p.kind == "RANGED_INTEGER" { v.trim().parse::<i64>().ok().map(|n| n as f64) } else { v.trim().parse::<f64>().ok().filter(|n| n.is_finite()) };
    let Some(n) = n else { return Err("it is a number".into()) };
    if p.least.is_some_and(|m| n < m) || p.most.is_some_and(|m| n > m) { return Err(format!("it goes from {} to {}", p.least.map_or("any".into(), |m| m.to_string()), p.most.map_or("any".into(), |m| m.to_string()))) }
    Ok(())
}
/// The value it has by itself.
pub fn as_made(p: &Prop, v: &str) -> bool {
    let (a, b) = (v.trim(), p.default.trim());
    // A driver that points at nothing says so in different ways.
    let none = |t: &str| p.kind.ends_with("_SELECTOR") && p.kind != "COLOR_SELECTOR" && matches!(t, "" | "0" | "-1");
    a == b || none(a) && none(b) || p.kind.starts_with("RANGED_") && matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
}

/// What a driver has stored: name, value, and whether the controller keeps it encrypted.
pub(crate) fn stored(i: &Element) -> Vec<(String, String, bool)> {
    state(i).iter().flat_map(|s| s.iter("lua_gen_persisting")).flat_map(|l| l.find_all("properties/property")).filter(|p| !txt(p, "name").is_empty())
        .map(|p| (txt(p, "name").to_string(), p.child_text("value").unwrap_or("").to_string(), p.child("value").and_then(|v| v.attr("encrypted")).is_some_and(|e| e.eq_ignore_ascii_case("true")))).collect()
}
/// The same as a driver stores it.
pub(crate) fn to_store(all: &[(String, String)]) -> Element {
    let el = |n: &str, t: &str| { let mut e = Element::new(n); e.text = t.into(); e };
    let over = |n: &str, c: Vec<Element>| { let mut e = Element::new(n); e.children = c; e };
    over("lua_gen_persisting", vec![over("properties", all.iter().map(|(n, v)| over("property", vec![el("name", n), el("value", v)])).collect())])
}

/// Why a property of a house is not in its plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why { /** It may be a password, a key, a code or an account. */ Private, /** Without the driver file nobody knows what it is. */ NoDriver, /** The driver file does not have it. */ Unknown, /** The driver would not take the value. */ Refused, /** It points at something a plan cannot name. */ Points, /** A place on somebody's computer. */ Local, /** The state of this device holds something else. */ Taken }
const WHY: [(Why, &str); 7] = [
    (Why::Private, "Left out of this plan on purpose, because it may be a password, a key, a code or an account. Set it again in the new project"),
    (Why::NoDriver, "Properties that could not be read, because the driver file is not here"),
    (Why::Unknown, "Properties that the driver file here does not have (another version of the driver)"),
    (Why::Refused, "Properties with a value that the driver file here does not take"),
    (Why::Points, "Properties that point at something a plan cannot name"),
    (Why::Local, "Properties that name a place on somebody's computer"),
    (Why::Taken, "Properties of lights on a panel module, which a plan does not hold"),
];
/// A line for each reason, with the devices and the names of what is missing. Never a value.
pub(crate) fn told(h: &House) -> Vec<String> {
    WHY.iter().filter_map(|(why, says)| {
        let mut by: Vec<(String, Vec<&str>)> = vec![];
        for (d, name, _) in h.unset.iter().filter(|u| u.2 == *why) { let k = h.key(*d); match by.iter_mut().find(|b| b.0 == k) { Some(b) => b.1.push(name), None => by.push((k, vec![name])) } }
        (!by.is_empty()).then(|| format!("{says}: {}", by.iter().map(|(d, n)| format!("{d} ({})", n.join(", "))).collect::<Vec<_>>().join("; ")))
    }).collect()
}

impl House {
    /// The properties a person set, once every item is known by its number: `at` and `rooms`.
    pub(crate) fn properties(&mut self, dr: &Drivers, at: &HashMap<String, (usize, usize)>, raw: Vec<Vec<(String, String, bool)>>) {
        let mut known: HashMap<String, Vec<Prop>> = HashMap::new();
        for (d, all) in raw.into_iter().enumerate().filter(|x| !x.1.is_empty()) {
            let f = self.devs[d].file.clone();
            let has = dr.has(&f);
            let defs = known.entry(f.to_lowercase()).or_insert_with(|| props(dr, &f)).clone();
            for (name, value, locked) in all {
                let def = defs.iter().find(|p| p.name == name);
                if def.is_some_and(|p| p.shows || p.kind.is_empty()) { continue }
                let empty = value.trim().is_empty();
                let v = if locked || def.is_some_and(|p| p.password) || private(&name) {
                    // One that nobody filled in is no loss.
                    if empty || def.is_some_and(|p| !locked && as_made(p, &value)) { continue }
                    Err(Why::Private)
                } else if telling(&value) && !def.is_some_and(|p| as_made(p, &value)) { Err(Why::Private) }
                else if !has { Err(Why::NoDriver) }
                else if let Some(p) = def {
                    if as_made(p, &value) { continue }
                    if local(&value) { Err(Why::Local) }
                    else if matches!(p.kind.as_str(), "DEVICE_SELECTOR" | "VARIABLE_SELECTOR") { self.pointed(&p.kind, &value, at).ok_or(Why::Points) }
                    else if fits(p, &value).is_err() { Err(Why::Refused) }
                    else if self.devs[d].watts.is_some() || takes_power(dr, &f) { Err(Why::Taken) }
                    else { Ok(json!(value)) }
                } else if empty { continue } else { Err(Why::Unknown) };
                match v { Ok(v) => { self.devs[d].props.insert(name, v); } Err(why) => self.unset.push((d, name, why)) }
            }
        }
    }
    /// The numbers of a property that points at devices or at a variable, by name: another project has other numbers.
    fn pointed(&self, kind: &str, v: &str, at: &HashMap<String, (usize, usize)>) -> Option<Value> {
        if kind == "VARIABLE_SELECTOR" {
            let (of, id) = v.trim().split_once(',')?;
            if of.trim() != "100001" { return None }
            let name = self.vars.iter().find(|x| x.0 == id.trim()).map(|x| st(&x.1, "name"))?;
            return Some(json!({ "variable": name }));
        }
        let one = |id: &str| -> Option<Value> {
            if let Some(&(d, p)) = at.get(id) { return Some(if p == 0 { json!({ "device": self.key(d) }) } else { json!({ "device": self.key(d), "part": p }) }) }
            self.rooms.iter().find(|r| r.id == id).map(|r| json!({ "room": r.name }))
        };
        let mut all: Vec<Value> = v.split(',').map(str::trim).filter(|i| !i.is_empty()).map(one).collect::<Option<_>>()?;
        match all.len() { 0 => None, 1 => all.pop(), _ => Some(json!(all)) }
    }
}
/// A light on a panel module keeps its watts where other drivers keep their properties.
pub(crate) fn takes_power(dr: &Drivers, f: &str) -> bool { dr.ends(f).iter().any(|e| e.takes && e.kinds.iter().any(|k| k.starts_with("PANEL_"))) }

/// A value the way a person reads it.
pub fn shown(v: &Value) -> String {
    match v {
        Value::Array(a) => a.iter().map(shown).collect::<Vec<_>>().join(", "),
        Value::Object(_) => ["device", "room", "variable"].iter().find_map(|k| v[*k].as_str()).unwrap_or("").to_string(),
        v => { let t = say(v); if t.trim().is_empty() { "nothing".into() } else { t } }
    }
}

// ------------------------------------------------------------------ announcements and button screens

/// A length of time in seconds, whole where it is.
fn seconds(ms: i64) -> Value { if ms % 1000 == 0 { json!(ms / 1000) } else { json!(ms as f64 / 1000.0) } }

/// What an agent of a house holds in the words of a plan: the entries, how many of them a plan cannot say at all, and what is missing of the others.
#[derive(Debug, Default)]
pub(crate) struct Held { pub entries: Vec<Value>, pub without: Vec<String>, pub lacks: Vec<String> }

/// The announcements of a house.
pub(crate) fn announcements(h: &House, i: &Element, at: &HashMap<String, (usize, usize)>) -> Held {
    let mut out = Held::default();
    let mut names = HashSet::new();
    for a in state(i).iter().flat_map(|s| s.iter("announcement")) {
        let n = |e: Option<&Element>, k: &str| e.and_then(|e| e.attr(k)).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
        let t = |e: Option<&Element>, k: &str| e.and_then(|e| e.attr(k)).unwrap_or("").to_string();
        let yes = |s: String| s.trim().eq_ignore_ascii_case("true") || s.trim() == "1";
        let (me, video, audio) = (Some(a), a.child("video"), a.child("audio"));
        let name = either(a, "name").trim().to_string();
        let mut no = |why: &str| out.without.push(if name.is_empty() { format!("one without a name, {why}") } else { format!("\"{name}\", {why}") });
        if name.is_empty() { no("which a plan cannot call"); continue }
        if !names.insert(name.to_lowercase()) { no("another one has the same name"); continue }
        let mut v = json!({ "name": name });
        let mut lacks = vec![];
        let (mut says, sound, picture) = (t(video, "text"), t(audio, "file"), t(video, "file"));
        if n(video, "variableID") != 0 {
            let id = t(video, "variableID");
            match h.vars.iter().find(|x| x.0 == id.trim() && t(video, "displayID").trim() == "100001") {
                Some(x) => says = format!("${{{}}}", st(&x.1, "name")),
                None => { no("it shows a variable of a device, and those have other numbers in another project"); continue }
            }
        } else if says.contains("${") { no("its text would mean a variable in a plan"); continue }
        let stream = yes(t(audio, "isurl"));
        if [&sound, &picture].iter().any(|f| local(f)) { no("its sound or picture is a file on somebody's computer"); continue }
        if telling(&sound) && redact::strict(&sound) != sound { no("the web address of its sound holds a password"); continue }
        if !sound.is_empty() && stream != (sound.starts_with("http://") || sound.starts_with("https://")) { no("its sound is neither a file nor a web address"); continue }
        if says.is_empty() && sound.is_empty() && picture.is_empty() { no("it shows nothing and plays nothing"); continue }
        if yes(t(me, "dynamic")) { lacks.push("that it is a dynamic one".to_string()) }
        if !says.is_empty() { v["says"] = json!(says) }
        if !picture.is_empty() { v["picture"] = json!(picture); }
        if n(video, "delay") != 0 { v["shows after"] = seconds(n(video, "delay")) }
        match n(video, "timeout") { 0 => v["stays"] = json!(true), ms => v["seconds"] = seconds(ms) }
        if !yes(t(video, "OKButton")) { v["ok button"] = json!(false) }
        if !sound.is_empty() { v["sound"] = json!(sound) }
        if n(audio, "delay") != 500 { v["sound after"] = seconds(n(audio, "delay")) }
        if n(audio, "delayStop") != 0 { v["sound ends after"] = seconds(n(audio, "delayStop")) }
        for (k, to) in ORDERLY { if n(me, k) != 0 { v[to] = json!(n(me, k)) } }
        let volume = |e: &Element| match e.attr("volume").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0) { x if x < 0 => Value::Null, x => json!(x.min(100)) };
        let mut rooms = json!({});
        for r in a.find_all("rooms/room") {
            match h.rooms.iter().find(|x| x.id == either(r, "id").trim()) { Some(x) => rooms[&x.name] = volume(r), None => lacks.push("a room that the house does not have".into()) }
        }
        if !sound.is_empty() || rooms.as_object().is_some_and(|r| !r.is_empty()) { v["rooms"] = rooms }
        // A screen is a device here, and the part the agent goes by is found by the driver.
        let mut screen = |e: &Element, room: &str, tv: Option<bool>| -> Option<String> {
            let Some(&(d, p)) = at.get(either(e, "id").trim()) else { lacks.push("a screen that the house does not have".into()); return None };
            let dev = &h.devs[d];
            let fits = c4_area_agents::announcements::shows(&dev.file).is_some_and(|(part, on)| tv.is_none_or(|t| t == on) && dev.part_files.iter().position(|f| f.as_ref().is_some_and(|f| f.to_lowercase().starts_with(part))).is_some_and(|x| x + 1 == p));
            if fits && h.rooms[dev.room].id == room.trim() { Some(h.key(d)) } else { lacks.push(format!("{} as a screen in this way", h.key(d))); None }
        };
        let screens: Vec<String> = a.find_all("navigators/navigator").into_iter().filter_map(|s| screen(s, either(s, "room_id"), Some(yes(either(s, "onscreen").into())))).collect();
        let speakers: serde_json::Map<String, Value> = a.find_all("touchscreens/touchscreen").into_iter().filter_map(|s| Some((screen(s, either(s, "room_id"), Some(false))?, volume(s)))).collect();
        if !screens.is_empty() || !says.is_empty() || !picture.is_empty() { v["screens"] = json!(screens) }
        if !speakers.is_empty() { v["speakers"] = json!(speakers) }
        lacks.dedup();
        if !lacks.is_empty() { out.lacks.push(format!("\"{name}\" ({})", lacks.join(", "))) }
        out.entries.push(v);
    }
    out
}
/// How the agent queues an announcement: its own word, and the plan's. Numbers as they stand on the controller.
pub(crate) const ORDERLY: [(&str, &str); 4] = [("priority", "priority"), ("targettime", "target time"), ("playafter", "play after"), ("killafter", "not after")];

/// The button screens of a house.
pub(crate) fn button_screens(h: &House, i: &Element) -> Held {
    let mut out = Held::default();
    let mut buttons_used = HashSet::new();
    for s in state(i).iter().flat_map(|s| s.iter("screen")) {
        let name = either(s, "name").trim().to_string();
        let at = either(s, "roomid").trim().to_string();
        let room = match h.rooms.iter().find(|r| r.id == at) { Some(r) => r.name.clone(), None => String::new() };
        let me = if room.is_empty() { name.clone() } else { format!("{room}/{name}") };
        if name.is_empty() { out.without.push("one without a name, which a plan cannot call".into()); continue }
        if room.is_empty() && !matches!(at.as_str(), "" | "0") { out.without.push(format!("\"{name}\", its room is not in this house")); continue }
        let (mut places, mut buttons, mut lacks) = (HashSet::new(), vec![], vec![]);
        let mut next = 1;
        for b in s.iter("button") {
            let called = either(b, "name").trim().to_string();
            // Its place is in its title, "button3". Without one they follow each other.
            let title = either(b, "title").trim().to_lowercase();
            let place = if title.is_empty() { Some(next) } else { title.strip_prefix("button").and_then(|n| n.parse::<i64>().ok()) };
            let place = place.filter(|p| (1..=6).contains(p) && !places.contains(p));
            let Some(place) = place.filter(|_| !called.is_empty()) else { lacks.push(if called.is_empty() { "a button without a name".to_string() } else { format!("the button \"{called}\", whose place is not known") }); continue };
            if !buttons_used.insert(format!("{me}/{called}").to_lowercase()) { lacks.push(format!("a second button \"{called}\"")); continue }
            places.insert(place);
            let mut v = json!({ "name": called });
            if place != next { v["place"] = json!(place) }
            next = place + 1;
            buttons.push(v);
        }
        if !lacks.is_empty() { out.lacks.push(format!("\"{me}\" ({})", lacks.join(", "))) }
        let mut v = json!({ "name": name, "buttons": buttons });
        if !room.is_empty() { v["room"] = json!(room) }
        // Two of one name in one room: the plan could not say which one is meant.
        if out.entries.iter().any(|x: &Value| x["name"] == v["name"] && x["room"] == v["room"]) { out.without.push(format!("\"{me}\", another one has the same name")); continue }
        out.entries.push(v);
    }
    out
}

/// The rooms and the devices an entry speaks of.
pub(crate) fn speaks_of(v: &Value) -> (Vec<String>, Vec<String>) {
    let names = |v: &Value| match v { Value::Object(o) => o.keys().cloned().collect(), Value::Array(a) => a.iter().map(say).collect(), _ => vec![] };
    let mut rooms = names(&v["rooms"]);
    if let Some(r) = v["room"].as_str() { rooms.push(r.into()) }
    (rooms, names(&v["screens"]).into_iter().chain(names(&v["speakers"])).collect())
}
/// The parts of a plan that agents hold and a house gives back: where in the plan, the agent, one of them.
pub(crate) const HOLDS: [(&str, &str, &str); 2] = [("announcements", agents::ANNOUNCE, "announcement"), ("button screens", agents::BUTTONS, "button screen")];

// ------------------------------------------------------------------ the file, and what loading leaves out

/// Takes out what only a saved project gets: a load does not write it onto a controller. Answers what that was, by device.
/// `give`: the properties stay in, because the load gives them once the project is there.
pub fn not_loaded(plan: &mut Value, give: bool) -> Vec<Value> {
    let mut out = vec![];
    for d in plan["devices"].as_array_mut().into_iter().flatten() {
        let full = format!("{}/{}", st(d, "room"), st(d, "name"));
        let Some(o) = d.as_object_mut() else { continue };
        let props: Vec<String> = (if give { None } else { o.remove("properties") }).iter().flat_map(|p| pairs(p).map(|x| x.0.clone()).collect::<Vec<_>>()).collect();
        let parts: Vec<String> = o.remove("more parts").iter().flat_map(|p| list(p).iter().map(|x| st(x, "name")).collect::<Vec<_>>()).collect();
        if props.len() + parts.len() > 0 { out.push(json!({ "device": full, "properties": props, "parts": parts })) }
    }
    out
}

/// What a plan holds beside its tree, looked for by name in the project that was made of it: how much of it is there, and what is not.
pub fn landed(plan: &Value, h: &House, dr: &Drivers) -> (BTreeMap<&'static str, usize>, Vec<String>) {
    let (mut there, mut gone) = (BTreeMap::new(), vec![]);
    let find = |d: &Value| -> Option<&Dev> { h.devs.iter().enumerate().find(|(n, _)| h.key(*n).eq_ignore_ascii_case(&format!("{}/{}", st(d, "room"), st(d, "name")))).map(|x| x.1) };
    for d in list(&plan["devices"]) {
        let full = format!("{}/{}", st(d, "room"), st(d, "name"));
        let has = find(d);
        let defs = if pairs(&d["properties"]).next().is_some() { props(dr, &st(d, "driver")) } else { vec![] };
        for (k, v) in pairs(&d["properties"]) {
            // One that is as the driver has it anyway is not told apart from one that nobody set.
            let same = has.is_some_and(|x| match x.props.get(k) { Some(y) => shown(y) == shown(v), None => !v.is_object() && !v.is_array() && defs.iter().any(|p| p.name == *k && as_made(p, &say(v))) });
            if same { *there.entry("properties").or_insert(0) += 1 } else { gone.push(format!("{full}: {k}")) }
        }
        for m in list(&d["more parts"]) {
            if has.is_some_and(|x| x.more.iter().any(|y| y["name"] == m["name"] && st(y, "driver").eq_ignore_ascii_case(&st(m, "driver")))) { *there.entry("parts").or_insert(0) += 1 } else { gone.push(format!("{full}: its part {}", st(m, "name"))) }
        }
    }
    for (k, _, one) in HOLDS {
        for x in list(&plan[k]) {
            let same = |y: &&Value| ["name", "room"].iter().all(|w| st(x, w).eq_ignore_ascii_case(&st(y, w)));
            let whole = h.held(k).iter().find(same).is_some_and(|y| list(&x["buttons"]).iter().all(|b| list(&y["buttons"]).iter().any(|c| c["name"] == b["name"])));
            if whole { *there.entry(k).or_insert(0) += 1 } else { gone.push(format!("{one} {}", st(x, "name"))) }
        }
    }
    (there, gone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_may_be_a_secret_is_known_by_its_name_or_its_look() {
        for n in ["Password", "User Name", "UserName", "Account", "E-Mail", "Login ID", "API Key", "Key", "Alarm PIN", "Access Code", "Bearer Token", "License", "Serial Number", "Wi-Fi Passphrase"] { assert!(private(n), "{n}") }
        for n in ["Volume Step", "Keypad Color", "Log Level", "Poll Interval", "Port", "Passive Mode", "Mode", "Number of Zones", "Pinned Source"] { assert!(!private(n), "{n}") }
        for v in ["someone@example.com", "http://admin:letmein@192.0.2.7/x", "a8Kd93nfPq02Lm5Zx7Rt", "0123456789abcdef0123456789abcdef"] { assert!(telling(v), "{v}") }
        for v in ["Auto", "192.0.2.7", "http://192.0.2.7:8080/stream", "The big TV in the Den", "120"] { assert!(!telling(v), "{v}") }
        assert!(local("C:\\Users\\Somebody\\x.png") && local("/home/somebody/x") && !local("/doorbell"));
    }
    #[test]
    fn a_value_the_driver_does_not_take() {
        let p = |kind: &str| Prop { kind: kind.into(), choices: vec!["On".into(), "Off".into()], least: Some(1.0), most: Some(9.0), default: "5".into(), ..Prop::default() };
        assert!(fits(&p("LIST"), "On").is_ok() && fits(&p("LIST"), "Maybe").is_err() && fits(&p("DYNAMIC_LIST"), "Maybe").is_ok());
        assert!(fits(&p("RANGED_INTEGER"), "9").is_ok() && fits(&p("RANGED_INTEGER"), "10").is_err() && fits(&p("RANGED_INTEGER"), "2.5").is_err() && fits(&p("RANGED_FLOAT"), "2.5").is_ok());
        assert!(as_made(&p("RANGED_FLOAT"), "5.0") && !as_made(&p("STRING"), "5.0"));
    }
}
