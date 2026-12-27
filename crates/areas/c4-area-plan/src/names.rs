//! A device or a room gets another name, goes to another room or goes away, and everything in the plan that speaks of it follows.
//!
//! A plan calls a device in several ways: "Kitchen/Cans", "Cans" where only one is called so or on a keypad of its own room,
//! or by its key. So nothing is replaced letter by letter: every word that means a device or a room is looked up before the
//! change, and gets a word afterwards that still means the same one.

use crate::writer::{apart, list, or, say, st};
use c4_ctx::{json, Value};
use std::collections::{HashMap, HashSet};

/// What somebody wants. A device goes by its full name, "Kitchen/Cans".
#[derive(Debug, Clone, PartialEq)]
pub enum Do { RenameDevice(String, String), MoveDevice(String, String), DeleteDevice(String), RenameRoom(String, String), DeleteRoom(String), RenameFloor(String, String), /** The same room once more under another name, behind the first: its devices, its keypads and what is connected inside it. */ CopyRoom(String, String) }

/// What went away together with it, and how many lines of scripts still speak of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Went { pub devices: usize, pub connections: usize, pub buttons: usize, pub in_scenes: usize, pub others: usize, pub lines_left: usize }
impl Went {
    /// "2 connections, 1 keypad button and 1 line in scenes". Empty: nothing went along.
    pub fn said(&self) -> String {
        let many = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
        let scenes = if self.in_scenes == 1 { "1 line in scenes".to_string() } else { format!("{} lines in scenes", self.in_scenes) };
        let v: Vec<String> = [(self.devices, many(self.devices, "device")), (self.connections, many(self.connections, "connection")), (self.buttons, many(self.buttons, "keypad button")), (self.in_scenes, scenes), (self.others, if self.others == 1 { "1 other setting".into() } else { format!("{} other settings", self.others) })].into_iter().filter(|x| x.0 > 0).map(|x| x.1).collect();
        match &v[..] { [] => String::new(), [one] => one.clone(), [first @ .., last] => format!("{} and {last}", first.join(", ")) }
    }
    pub fn told(&self) -> Value { json!({ "devices": self.devices, "connections": self.connections, "keypad_buttons": self.buttons, "scene_lines": self.in_scenes, "others": self.others, "script_lines_left": self.lines_left }) }
}

fn low(s: &str) -> String { s.trim().to_lowercase() }
fn same(a: &str, b: &str) -> bool { low(a) == low(b) }

/// Everything a plan calls by a name.
struct Known { by: HashMap<String, Vec<usize>>, full: Vec<String>, own: Vec<String>, key: Vec<String>, room: Vec<String>, rooms: Vec<String>, vars: HashSet<String>, held: HashSet<String> }
/// What a word in a condition means.
#[derive(PartialEq, Debug)]
enum Hit { Variable, Calendar, Device(usize), Room(usize), Held, Nothing }
impl Known {
    fn new(p: &Value) -> Known {
        let mut k = Known { by: HashMap::new(), full: vec![], own: vec![], key: vec![], room: vec![], rooms: vec![], vars: list(&p["variables"]).iter().map(|v| low(&st(v, "name"))).collect(), held: ["timers", "scenes", "media scenes"].iter().flat_map(|h| list(&p[*h])).map(|v| low(&st(v, "name"))).collect() };
        for (i, d) in list(&p["devices"]).iter().enumerate() {
            let (room, own, key) = (st(d, "room"), st(d, "name"), st(d, "key"));
            let full = format!("{}/{}", room.trim(), own.trim());
            for n in [&full, &own, &key] { let v = k.by.entry(low(n)).or_default(); if !n.trim().is_empty() && !v.contains(&i) { v.push(i) } }
            k.full.push(full);
            k.own.push(own.trim().into());
            k.key.push(key);
            k.room.push(room.trim().into());
        }
        k.rooms = rooms(p);
        k
    }
    /// "Cans" is the one of this room first. None: nobody, or more than one.
    fn device(&self, text: &str, room: Option<&str>) -> Option<usize> { match self.hits(text, room) { [one] => Some(*one), _ => None } }
    fn hits(&self, text: &str, room: Option<&str>) -> &[usize] {
        let get = |t: String| self.by.get(&t).filter(|v| !v.is_empty()).map(Vec::as_slice);
        room.and_then(|r| get(low(&format!("{}/{}", r.trim(), text.trim())))).or_else(|| get(low(text))).unwrap_or(&[])
    }
    fn place(&self, text: &str) -> Option<usize> { self.rooms.iter().position(|r| same(r, text)) }
    /// The same order in which the writer looks.
    fn looked_at(&self, text: &str, room: Option<&str>) -> Hit {
        let t = low(text);
        if self.vars.contains(&t) { return Hit::Variable }
        let (device, place) = (self.device(text, room), self.place(text));
        if matches!(t.as_str(), "time" | "day" | "month" | "date") && self.hits(text, None).is_empty() && place.is_none() { return Hit::Calendar }
        if let Some(d) = device { return Hit::Device(d) }
        if let Some(r) = place { return Hit::Room(r) }
        if self.held.contains(&t) { Hit::Held } else { Hit::Nothing }
    }
}
/// The rooms under the floors, and those that only devices speak of.
fn rooms(p: &Value) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for r in list(&p["floors"]).iter().flat_map(|f| list(&f["rooms"])).map(say).chain(list(&p["devices"]).iter().map(|d| st(d, "room"))) { let r = r.trim(); if !r.is_empty() && !v.iter().any(|x| same(x, r)) { v.push(r.into()) } }
    v
}

/// What becomes of a word.
enum To { Same, New(String), Gone }
/// The house before and after, and which device and room is which.
struct Turn { was: Known, now: Known, devices: Vec<Option<usize>>, rooms: Vec<Option<usize>>, went: Went, wrong: Vec<String> }
impl Turn {
    /// The room somebody is in when he says a short name: before, and afterwards.
    fn near(&self, room: &str) -> (Option<String>, Option<String>) {
        if room.trim().is_empty() { return (None, None) }
        let now = match self.was.place(room) { Some(r) => self.rooms[r].map(|n| self.now.rooms[n].clone()), None => Some(room.to_string()) };
        (Some(room.into()), now)
    }
    fn device(&mut self, text: &str, (was, now): &(Option<String>, Option<String>)) -> To {
        let Some(i) = self.was.device(text, was.as_deref()) else { return To::Same };
        let Some(n) = self.devices[i] else { return To::Gone };
        self.word(text, i, n, |k, t| k.device(t, now.as_deref()) == Some(n))
    }
    /// The first way to say it that means the same device: as it was, by its new name alone, with its room.
    fn word(&mut self, text: &str, i: usize, n: usize, fits: impl Fn(&Known, &str) -> bool) -> To {
        if fits(&self.now, text) { return To::Same }
        let mut ways = vec![];
        if !same(text, &self.was.full[i]) { ways.push(self.now.own[n].clone()) }
        ways.extend([self.now.full[n].clone(), self.now.key[n].clone()]);
        match ways.into_iter().find(|w| !w.is_empty() && fits(&self.now, w)) { Some(w) => To::New(w), None => { self.wrong.push(self.now.full[n].clone()); To::Same } }
    }
    /// "Kitchen/TV:HDMI 1": the device changes, its connection stays.
    fn end(&mut self, text: &str, near: &(Option<String>, Option<String>)) -> To {
        let d = apart(text, |t| !self.was.hits(t, near.0.as_deref()).is_empty()).0.to_string();
        let rest = text.trim()[d.len()..].to_string();
        match self.device(&d, near) { To::New(w) => To::New(w + &rest), t => t }
    }
    fn place(&mut self, text: &str) -> To {
        let Some(r) = self.was.place(text) else { return To::Same };
        match self.rooms[r] { None => To::Gone, Some(n) if same(&self.now.rooms[n], text) => To::Same, Some(n) => To::New(self.now.rooms[n].clone()) }
    }
    fn looked_at(&mut self, text: &str, near: &(Option<String>, Option<String>)) -> To {
        let (was, now) = (self.was.looked_at(text, near.0.as_deref()), self.now.looked_at(text, near.1.as_deref()));
        match was {
            Hit::Device(i) => { let Some(n) = self.devices[i] else { return To::Gone }; self.word(text, i, n, |k, t| k.looked_at(t, near.1.as_deref()) == Hit::Device(n)) }
            Hit::Room(r) => {
                let Some(n) = self.rooms[r] else { return To::Gone };
                if now == Hit::Room(n) { return To::Same }
                let name = self.now.rooms[n].clone();
                if self.now.looked_at(&name, near.1.as_deref()) == Hit::Room(n) { To::New(name) } else { self.wrong.push(name); To::Same }
            }
            // A script looks at a variable or a timer of this name: a device that is called the same would take its place.
            was if was != now && was != Hit::Nothing => { self.wrong.push(text.into()); To::Same }
            _ => To::Same,
        }
    }

    // ------------------------------------------------------------ steps
    fn steps(&mut self, v: &mut Value, near: &(Option<String>, Option<String>)) {
        for s in v.as_array_mut().into_iter().flatten() {
            for k in ["if", "while"] { if s[k].is_array() { for t in s[k].as_array_mut().into_iter().flatten() { self.test(t, near) } } else if s[k].is_object() { self.test(&mut s[k], near) } }
            for k in ["then", "else", "do"] { if s[k].is_array() { self.steps(&mut s[k], near) } }
            // In a step about a room, its devices need no room name.
            let room = or(s, "room", &st(s, "room off"));
            let inside = self.near(&room);
            for (k, near) in [("light", near), ("device", near), ("watch", &inside), ("listen", &inside)] { self.line(s, k, |me, t| me.device(t, near)) }
            for k in ["room", "room off", "wake up"] { self.line(s, k, |me, t| me.place(t)) }
        }
    }
    /// One word of a script. When what it speaks of is gone, the line stays: only a person knows what should happen now.
    fn line(&mut self, s: &mut Value, k: &str, to: impl FnOnce(&mut Self, &str) -> To) {
        let Some(t) = s.get(k).and_then(Value::as_str).map(str::to_string) else { return };
        match to(self, &t) { To::New(w) => s[k] = json!(w), To::Gone => self.went.lines_left += 1, To::Same => {} }
    }
    fn test(&mut self, v: &mut Value, near: &(Option<String>, Option<String>)) {
        let mut left = 0;
        let mut me = std::mem::replace(self, Turn::nothing());
        keys(v, |t| match me.looked_at(t, near) { To::Gone => { left += 1; To::Same } t => t });
        me.went.lines_left += left;
        *self = me;
    }
    fn starts(&mut self, w: &mut Value) {
        if !w["key"].is_null() { self.line(w, "on", |me, t| me.device(t, &(None, None))) }
        self.line(w, "device", |me, t| me.device(t, &(None, None)));
        for k in ["room", "wake up"] { self.line(w, k, |me, t| me.place(t)) }
    }
    fn nothing() -> Turn { let k = || Known::new(&Value::Null); Turn { was: k(), now: k(), devices: vec![], rooms: vec![], went: Went::default(), wrong: vec![] } }

    /// The value of a property that points at devices or rooms. Answers how many of them are gone; with all of them gone it is `null`.
    fn points(&mut self, v: &mut Value) -> usize {
        match v {
            Value::Array(a) => { let mut n = 0; a.retain_mut(|x| { n += self.points(x); !x.is_null() }); if a.is_empty() { *v = Value::Null } n }
            Value::Object(o) => {
                let to = if let Some(t) = o.get("device").and_then(Value::as_str).map(str::to_string) { ("device", self.device(&t, &(None, None))) } else if let Some(t) = o.get("room").and_then(Value::as_str).map(str::to_string) { ("room", self.place(&t)) } else { return 0 };
                match to { (k, To::New(w)) => { o.insert(k.into(), json!(w)); 0 } (_, To::Gone) => { *v = Value::Null; 1 } _ => 0 }
            }
            _ => 0,
        }
    }

    // ------------------------------------------------------------ the whole plan
    fn whole(&mut self, p: &mut Value) {
        let house = (None, None);
        // Their devices first: a keypad says which room its buttons are about.
        let mut cables = 0;
        if let Some(all) = p["cables"].as_array_mut() {
            all.retain_mut(|c| {
                for k in ["from", "to"] {
                    match self.end(&st(c, k), &house) { To::New(w) => c[k] = json!(w), To::Gone => { cables += 1; return false } To::Same => {} }
                }
                true
            });
        }
        self.went.connections += cables;
        for (room, uses) in p["rooms"].as_object_mut().into_iter().flatten() {
            let near = self.near(room);
            let Some(uses) = uses.as_object_mut() else { continue };
            let mut gone = 0;
            uses.retain(|_, v| match self.end(&say(v), &near) { To::New(w) => { *v = json!(w); true } To::Gone => { gone += 1; false } To::Same => true });
            if near.1.is_some() { self.went.connections += gone }
        }
        keys(&mut p["rooms"], |t| self.place(t));
        if let Some(r) = p["rooms"].as_object_mut() { r.retain(|_, v| v.as_object().is_none_or(|v| !v.is_empty())) }
        for s in p["scenes"].as_array_mut().into_iter().flatten() { let n = keys(&mut s["lights"], |t| self.device(t, &house)); self.went.in_scenes += n; keys(&mut s["light seconds"], |t| self.device(t, &house)); }
        if let Some(t) = p["digital media"].as_str().map(str::to_string) { match self.place(&t) { To::New(w) => p["digital media"] = json!(w), To::Gone => p["digital media"] = Value::Null, To::Same => {} } }
        for d in p["devices"].as_array_mut().into_iter().flatten() {
            let Some(all) = d.get_mut("properties").and_then(Value::as_object_mut) else { continue };
            // One that pointed at something that is gone has nothing to say any more.
            all.retain(|_, v| { let n = self.points(v); self.went.others += n; !v.is_null() });
        }
        for (pad, all) in p["keypads"].as_object_mut().into_iter().flatten() {
            let me = self.was.device(pad, None);
            let near = (me.map(|i| self.was.room[i].clone()), me.and_then(|i| self.devices[i]).map(|n| self.now.room[n].clone()));
            // The buttons go with their keypad.
            if me.is_some() && near.1.is_none() { self.went.buttons += list(all).len(); continue }
            let mut gone = 0;
            if let Some(all) = all.as_array_mut() {
                all.retain_mut(|b| {
                    self.steps(&mut b["do"], &near);
                    if b["do"].is_null() { if let Some(o) = b.as_object_mut() { o.remove("do"); } }
                    for how in ["on", "off", "toggle"] {
                        let Some(t) = b.get(how).and_then(Value::as_str).map(str::to_string) else { continue };
                        match self.device(&t, &near) { To::New(w) => b[how] = json!(w), To::Gone => { gone += 1; return false } To::Same => {} }
                    }
                    true
                });
            }
            self.went.buttons += gone;
        }
        keys(&mut p["keypads"], |t| self.device(t, &house));
        for part in ["schedules", "scripts", "timers", "macros", "announcements"] {
            for s in p[part].as_array_mut().into_iter().flatten() {
                if s["when"].is_object() { self.starts(&mut s["when"]) }
                let near = self.near(&if part == "scripts" { st(s, "room") } else { String::new() });
                if s["do"].is_array() { self.steps(&mut s["do"], &near) }
            }
        }
        for s in p["button screens"].as_array_mut().into_iter().flatten() {
            let near = self.near(&st(s, "room"));
            for b in s["buttons"].as_array_mut().into_iter().flatten() { if b["do"].is_array() { self.steps(&mut b["do"], &near) } }
            self.line(s, "room", |me, t| me.place(t));
        }
        for a in p["announcements"].as_array_mut().into_iter().flatten() {
            self.went.others += words(&mut a["screens"], |t| self.device(t, &house));
            self.went.others += keys(&mut a["speakers"], |t| self.device(t, &house));
            self.went.others += words(&mut a["rooms"], |t| self.place(t));
        }
        for m in p["media scenes"].as_array_mut().into_iter().flatten() { let n = words(&mut m["rooms"], |t| self.place(t)); self.went.others += n }
        if let Some(all) = p["wake ups"].as_array_mut() {
            all.retain_mut(|w| {
                let room = st(w, "room");
                let near = self.near(&room);
                match self.place(&room) { To::Gone => { self.went.others += 1; return false } To::New(r) => w["room"] = json!(r), To::Same => {} }
                for k in ["lights", "shades"] {
                    let Some(t) = w[k].as_str().map(str::to_string) else { continue };
                    match self.device(&t, &near) { To::New(d) => w[k] = json!(d), To::Gone => { self.went.others += 1; if let Some(o) = w.as_object_mut() { o.remove(k); } } To::Same => {} }
                }
                if w["do"].is_array() { self.steps(&mut w["do"], &near) }
                true
            });
        }
        // Drawings: the place of something that is gone goes without a word.
        for b in p["blueprints"].as_array_mut().into_iter().flatten() {
            for k in ["places", "switches"] { keys(&mut b[k], |t| self.device(t, &house)); }
            words(&mut b["guessed"], |t| self.device(t, &house));
            keys(&mut b["rooms"], |t| self.place(t));
        }
        for r in p["racks"].as_array_mut().into_iter().flatten() {
            match self.place(&st(r, "room")) { To::New(w) => r["room"] = json!(w), To::Gone => { if let Some(o) = r.as_object_mut() { o.remove("room"); } } To::Same => {} }
            let Some(gear) = r["gear"].as_array_mut() else { continue };
            gear.retain_mut(|g| {
                words(&mut g["holds"], |t| self.device(t, &house));
                match g["device"].as_str().map(str::to_string).map(|t| self.device(&t, &house)) { Some(To::New(w)) => { g["device"] = json!(w); true } Some(To::Gone) => false, _ => true }
            });
        }
        tidy(p);
    }
}
/// Looking into a plan with `[]` leaves an empty place behind. In a list of rooms, nothing behind a room is meant: as loud as it is.
fn tidy(v: &mut Value) {
    match v { Value::Object(o) => { o.retain(|_, v| !v.is_null()); o.iter_mut().filter(|x| x.0 != "rooms" && x.0 != "speakers").for_each(|x| tidy(x.1)) } Value::Array(a) => a.iter_mut().for_each(tidy), _ => {} }
}
/// Gives the keys of an object other names. Answers how many went.
fn keys(v: &mut Value, mut to: impl FnMut(&str) -> To) -> usize {
    let Some(o) = v.as_object_mut() else { return 0 };
    let mut gone = 0;
    *o = std::mem::take(o).into_iter().filter_map(|(k, v)| match to(&k) { To::Same => Some((k, v)), To::New(w) => Some((w, v)), To::Gone => { gone += 1; None } }).collect();
    gone
}
/// The same for a list of names, a list with a value for each, or one name.
fn words(v: &mut Value, mut to: impl FnMut(&str) -> To) -> usize {
    let mut gone = 0;
    match v {
        Value::Object(_) => return keys(v, to),
        Value::Array(a) => a.retain_mut(|x| match x.as_str().map(&mut to) { Some(To::New(w)) => { *x = json!(w); true } Some(To::Gone) => { gone += 1; false } _ => true }),
        Value::String(t) => match to(t) { To::New(w) => *v = json!(w), To::Gone => { gone = 1; *v = Value::Null } To::Same => {} },
        _ => {}
    }
    gone
}

/// A name that can be used. A colon and a slash have a meaning in a plan.
fn proper(name: &str) -> Result<String, String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() { return Err("Type a name first.".into()) }
    if n.contains(['/', ':']) { Err("No / or : in a name.".into()) } else { Ok(n) }
}

/// The room once more. Scenes, scripts and drawings are about the first one. `connections` says how many could not
/// be copied, because they go to another room.
fn copy_room(plan: &Value, name: &str, to: &str) -> Result<(Value, Went), String> {
    let was = Known::new(plan);
    let (r, to) = (was.place(name).ok_or(format!("There is no room \"{name}\" in this plan."))?, proper(to)?);
    if was.place(&to).is_some() { return Err(format!("{to} is in this plan already.")) }
    let mut p = plan.clone();
    for f in p["floors"].as_array_mut().into_iter().flatten() {
        let Some(a) = f["rooms"].as_array_mut() else { continue };
        if let Some(i) = a.iter().position(|x| same(&say(x), name)) { a.insert(i + 1, json!(to)) }
    }
    let n = was.full.len();
    let mine: Vec<usize> = (0..n).filter(|i| same(&was.room[*i], name)).collect();
    for i in &mine {
        let mut d = plan["devices"][*i].clone();
        d["room"] = json!(to);
        // These belong to the one that hangs in the first room.
        if let Some(o) = d.as_object_mut() { for k in ["key", "address"] { o.remove(k); } }
        if let Some(a) = p["devices"].as_array_mut() { a.push(d) }
    }
    let known = || (Known::new(plan), Known::new(&p));
    // "TV" meant the only one there was: from now on it needs its room.
    let (was, now) = known();
    let rooms: Vec<Option<usize>> = was.rooms.iter().map(|x| now.place(x)).collect();
    let mut first = Turn { was, now, devices: (0..n).map(Some).collect(), rooms: rooms.clone(), went: Went::default(), wrong: vec![] };
    // What is only about this room, said of the copy.
    let (was, now) = known();
    let mut went = Went::default();
    let house = |t: &str| was.hits(t, None).is_empty();
    let inside = |t: &str, near: Option<&str>| was.device(apart(t, |t| if near.is_some() { !was.hits(t, near).is_empty() } else { !house(t) }).0, near).is_some_and(|i| mine.contains(&i));
    let mut part = json!({ "cables": [], "rooms": {}, "keypads": {} });
    let mut cables = vec![];
    for c in list(&plan["cables"]) {
        match (inside(&st(c, "from"), None), inside(&st(c, "to"), None)) { (true, true) => cables.push(c.clone()), (false, false) => {} _ => went.connections += 1 }
    }
    part["cables"] = Value::Array(cables);
    for (x, uses) in plan["rooms"].as_object().into_iter().flatten().filter(|x| same(x.0, name)) {
        let mut own = serde_json::Map::new();
        for (k, v) in uses.as_object().into_iter().flatten() { if v.as_str().is_some_and(|t| inside(t, Some(name))) { own.insert(k.clone(), v.clone()); } else { went.connections += 1 } }
        if !own.is_empty() { part["rooms"][x.as_str()] = Value::Object(own) }
    }
    for (k, v) in plan["keypads"].as_object().into_iter().flatten() { if was.device(k, None).is_some_and(|i| mine.contains(&i)) { part["keypads"][k.as_str()] = v.clone() } }
    let place = now.place(&to);
    let devices = (0..n).map(|i| Some(mine.iter().position(|m| *m == i).map_or(i, |at| n + at))).collect();
    let rooms = rooms.into_iter().enumerate().map(|(i, x)| if i == r { place } else { x }).collect();
    let mut copy = Turn { was: Known::new(plan), now, devices, rooms, went: Went::default(), wrong: vec![] };
    copy.whole(&mut part);
    first.whole(&mut p);
    if let Some(w) = first.wrong.iter().chain(&copy.wrong).next() { return Err(format!("\"{w}\" would mean two things in this plan. Choose another name.")) }
    for c in list(&part["cables"]) { if let Some(a) = p["cables"].as_array_mut() { a.push(c.clone()) } }
    for k in ["rooms", "keypads"] { for (x, v) in part[k].as_object().into_iter().flatten() { p[k][x.as_str()] = v.clone() } }
    Ok((p, went))
}

/// The plan afterwards, and what went along. An error says in plain words why it cannot be.
pub fn apply(plan: &Value, d: &Do) -> Result<(Value, Went), String> {
    if let Do::CopyRoom(name, to) = d { return copy_room(plan, name, to) }
    let was = Known::new(plan);
    let mut p = plan.clone();
    let device = |full: &str| was.full.iter().position(|f| same(f, full)).ok_or(format!("There is no device \"{full}\" in this plan."));
    let room = |name: &str| was.place(name).ok_or(format!("There is no room \"{name}\" in this plan."));
    let mut devices: Vec<Option<usize>> = (0..was.full.len()).map(Some).collect();
    let mut went = Went::default();
    let free = |i: usize, room: &str, name: &str| match was.full.iter().enumerate().any(|(n, f)| n != i && same(f, &format!("{room}/{name}"))) { true => Err(format!("{room} has a {name} already.")), false => Ok(()) };
    // Every room by its old number, with its name afterwards.
    let mut names: Vec<Option<String>> = was.rooms.iter().cloned().map(Some).collect();
    match d {
        Do::RenameDevice(full, to) => { let (i, to) = (device(full)?, proper(to)?); free(i, &was.room[i], &to)?; p["devices"][i]["name"] = json!(to) }
        Do::MoveDevice(full, to) => { let (i, r) = (device(full)?, room(to)?); free(i, &was.rooms[r], &was.own[i])?; p["devices"][i]["room"] = json!(was.rooms[r]) }
        Do::DeleteDevice(full) => { devices[device(full)?] = None }
        Do::RenameRoom(name, to) => {
            let (r, to) = (room(name)?, proper(to)?);
            if was.place(&to).is_some_and(|x| x != r) { return Err(format!("{to} is in this plan already.")) }
            for f in p["floors"].as_array_mut().into_iter().flatten() { for x in f["rooms"].as_array_mut().into_iter().flatten() { if same(&say(x), name) { *x = json!(to) } } }
            for (i, x) in p["devices"].as_array_mut().into_iter().flatten().enumerate() { if same(&was.room[i], name) { x["room"] = json!(to) } }
            names[r] = Some(to);
        }
        Do::DeleteRoom(name) => {
            let r = room(name)?;
            names[r] = None;
            for f in p["floors"].as_array_mut().into_iter().flatten() { if let Some(a) = f["rooms"].as_array_mut() { a.retain(|x| !same(&say(x), name)) } }
            for (i, x) in was.room.iter().enumerate() { if same(x, name) { devices[i] = None; went.devices += 1 } }
        }
        Do::RenameFloor(name, to) => {
            let to = proper(to)?;
            let all = list(&plan["floors"]);
            let Some(i) = all.iter().position(|f| same(&st(f, "name"), name)) else { return Err(format!("There is no floor \"{name}\" in this plan.")) };
            if all.iter().enumerate().any(|(n, f)| n != i && same(&st(f, "name"), &to)) { return Err(format!("{to} is in this plan already.")) }
            p["floors"][i]["name"] = json!(to);
            return Ok((p, went));
        }
        Do::CopyRoom(..) => {}
    }
    // Where the others are once some are gone.
    let mut n = 0;
    for d in devices.iter_mut().filter(|d| d.is_some()) { *d = Some(n); n += 1 }
    if let Some(a) = p["devices"].as_array_mut() { let mut i = 0; a.retain(|_| { i += 1; devices[i - 1].is_some() }) }
    let now = Known::new(&p);
    let rooms = names.iter().map(|n| n.as_ref().and_then(|n| now.place(n))).collect();
    let mut t = Turn { was, now, devices, rooms, went, wrong: vec![] };
    t.whole(&mut p);
    if let Some(w) = t.wrong.first() { return Err(format!("\"{w}\" would mean two things in this plan. Choose another name.")) }
    Ok((p, t.went))
}

/// A line of a script that speaks of a device or a room the plan does not have, or no longer has.
#[derive(Debug, Clone, PartialEq)]
pub struct Lost { pub name: String, /** Where the line is in the plan, as a JSON pointer. */ pub at: String, /** It is what starts the script: `at` is the whole script. */ pub starts: bool }

/// Every one of them, in the order of the plan.
pub fn lost(p: &Value) -> Vec<Lost> {
    let (k, mut out) = (Known::new(p), vec![]);
    let rooms = |v: &Value| Some(st(v, "room")).filter(|r| !r.trim().is_empty());
    for part in ["scripts", "schedules", "timers", "macros", "announcements", "wake ups"] {
        for (i, s) in list(&p[part]).iter().enumerate() {
            let at = format!("/{part}/{i}");
            let w = &s["when"];
            let mut start = |key: &str, there: &dyn Fn(&str) -> bool| if let Some(t) = w[key].as_str().filter(|t| !there(t)) { out.push(Lost { name: t.into(), at: at.clone(), starts: true }) };
            if part == "scripts" {
                if !w["key"].is_null() { start("on", &|t| !k.hits(t, None).is_empty()) }
                start("device", &|t| !k.hits(t, None).is_empty());
                start("room", &|t| k.place(t).is_some());
            }
            lost_in(&k, &s["do"], rooms(s).filter(|_| matches!(part, "scripts" | "wake ups")).as_deref(), &format!("{at}/do"), &mut out);
        }
    }
    for (pad, keys) in p["keypads"].as_object().into_iter().flatten() {
        let room = k.device(pad, None).map(|i| k.room[i].clone());
        for (i, b) in list(keys).iter().enumerate() { lost_in(&k, &b["do"], room.as_deref(), &format!("/keypads/{}/{i}/do", pad.replace('~', "~0").replace('/', "~1")), &mut out) }
    }
    for (i, s) in list(&p["button screens"]).iter().enumerate() {
        for (n, b) in list(&s["buttons"]).iter().enumerate() { lost_in(&k, &b["do"], rooms(s).as_deref(), &format!("/button screens/{i}/buttons/{n}/do"), &mut out) }
    }
    out
}
fn lost_in(k: &Known, steps: &Value, room: Option<&str>, at: &str, out: &mut Vec<Lost>) {
    for (i, s) in list(steps).iter().enumerate() {
        let at = format!("{at}/{i}");
        let mut gone = |t: &str| if !out.iter().any(|o| o.at == at && o.name == t) { out.push(Lost { name: t.into(), at: at.clone(), starts: false }) };
        for w in ["if", "while"] {
            let one = std::slice::from_ref(&s[w]);
            for t in s[w].as_array().map_or(one, Vec::as_slice).iter().filter_map(Value::as_object).flat_map(|o| o.keys()) {
                if k.looked_at(t, room) == Hit::Nothing && k.hits(t, room).is_empty() { gone(t) }
            }
        }
        // In a step about a room, its devices need no room name.
        let inside = Some(or(s, "room", &st(s, "room off"))).filter(|r| !r.trim().is_empty());
        for (w, near) in [("light", room), ("device", room), ("watch", inside.as_deref()), ("listen", inside.as_deref())] {
            if let Some(t) = s[w].as_str().filter(|t| k.hits(t, near).is_empty()) { gone(t) }
        }
        for w in ["room", "room off"] { if let Some(t) = s[w].as_str().filter(|t| k.place(t).is_none()) { gone(t) } }
        for w in ["then", "else", "do"] { lost_in(k, &s[w], room, &format!("{at}/{w}"), out) }
    }
}
/// Takes such a line away, with the lines inside it, or the whole script when it is what starts it. False: the plan
/// is another one by now, and nothing was done.
pub fn unline(p: &mut Value, l: &Lost) -> bool {
    if !lost(p).contains(l) { return false }
    let Some((above, i)) = l.at.rsplit_once('/').and_then(|(a, i)| Some((a.to_string(), i.parse::<usize>().ok()?))) else { return false };
    let Some(all) = p.pointer_mut(&above).and_then(Value::as_array_mut).filter(|a| i < a.len()) else { return false };
    all.remove(i);
    // A button without a step left does nothing yet, like a new one.
    if all.is_empty() && above.starts_with("/keypads/") {
        if let Some(b) = above.strip_suffix("/do").and_then(|b| p.pointer_mut(b)).and_then(Value::as_object_mut) { b.remove("do"); b.remove("when"); }
    }
    true
}

/// The floor plan where this device still has its dot outside of its room, after it moved. Dots are never moved by
/// themselves: where a thing hangs is somebody's own word.
pub fn left_behind(p: &Value, full: &str) -> Option<String> {
    let k = Known::new(p);
    let i = k.full.iter().position(|f| same(f, full))?;
    list(&p["blueprints"]).iter().find_map(|b| {
        let at = b["places"].as_object()?.iter().find(|(d, _)| k.device(d, None) == Some(i))?.1;
        let spots: Vec<&Value> = if at[0].is_array() { list(at).iter().collect() } else { vec![at] };
        let area = b["rooms"].as_object().and_then(|r| r.iter().find(|(r, _)| same(r, &k.room[i]))).map(|r| r.1);
        let inside = |s: &Value| area.is_some_and(|a| { let n = |v: &Value| v.as_f64().unwrap_or(-1.0); (n(&a[0])..=n(&a[2])).contains(&n(&s[0])) && (n(&a[1])..=n(&a[3])).contains(&n(&s[1])) });
        (!spots.is_empty() && !spots.into_iter().all(inside)).then(|| or(b, "name", "the floor plan"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn house() -> Value {
        json!({
            "floors": [{ "name": "Main", "rooms": ["Kitchen", "Den"] }],
            "devices": [{ "name": "Cans", "room": "Kitchen", "key": "L-1" }, { "name": "Keypad", "room": "Kitchen" }, { "name": "Cans", "room": "Den" }, { "name": "TV", "room": "Den" }, { "name": "Player", "room": "Den" }, { "name": "Lamp", "room": "Den" }],
            "cables": [{ "from": "Player:HDMI Out", "to": "Den/TV:HDMI 1" }, { "from": "Player", "to": "L-1" }],
            "rooms": { "Den": { "watch": "TV", "listen": "Player:Out" }, "Kitchen": { "listen": "Den/TV" } },
            "scenes": [{ "name": "Movie", "lights": { "Lamp": 5, "Kitchen/Cans": 0 } }],
            "variables": [{ "name": "Away" }], "timers": [{ "name": "Porch", "do": [{ "light": "Lamp" }] }],
            "keypads": { "Kitchen/Keypad": [{ "name": "Cans", "toggle": "Cans" }, { "name": "Lamp", "on": "Lamp" }, { "name": "Off", "do": [{ "light": "Cans", "to": "off" }, { "room": "Den", "watch": "Player" }] }] },
            "scripts": [{ "when": { "key": "Off", "on": "Kitchen/Keypad" }, "do": [{ "if": { "Away": "yes", "Den": "on", "Lamp": "on", "Porch": "running" }, "then": [{ "device": "TV", "command": "off" }, { "room off": "Den" }] }] }],
            "wake ups": [{ "room": "Den", "lights": "Lamp" }], "media scenes": [{ "name": "Down", "rooms": ["Kitchen", "Den"] }],
            "blueprints": [{ "name": "A", "rooms": { "Den": [0, 0, 1, 1] }, "places": { "Den/Lamp": [0.1, 0.2] }, "guessed": ["Den/Lamp"] }],
            "racks": [{ "name": "R", "room": "Den", "gear": [{ "at": 1, "device": "Den/Player" }, { "at": 2, "is": "shelf", "holds": ["Player", "Cable modem"] }] }]
        })
    }
    fn done(d: Do) -> (Value, Went) { apply(&house(), &d).unwrap() }
    fn s(t: &str) -> String { t.into() }

    #[test]
    fn a_new_name_is_followed_everywhere() {
        let (p, w) = done(Do::RenameDevice(s("Den/Lamp"), s("Floor Lamp")));
        assert_eq!(w, Went::default());
        let t = p.to_string();
        assert!(!t.contains("\"Lamp\":") && t.matches("Floor Lamp").count() == 8, "{t}");
        assert_eq!((&p["scenes"][0]["lights"], &p["keypads"]["Kitchen/Keypad"][1]), (&json!({ "Floor Lamp": 5, "Kitchen/Cans": 0 }), &json!({ "name": "Lamp", "on": "Floor Lamp" })), "the engraving is somebody's own word");
        // A short name that would mean two gets its room, and nothing that was short becomes another one.
        let (p, _) = done(Do::RenameDevice(s("Den/Lamp"), s("Keypad")));
        assert!(p["scenes"][0]["lights"]["Den/Keypad"] == 5 && p["wake ups"][0]["lights"] == "Keypad" && p["keypads"]["Kitchen/Keypad"][1]["on"] == "Den/Keypad" && p["scripts"][0]["do"][0]["if"]["Den/Keypad"] == "on", "{p}");
        // Its connection and its key stay.
        let (p, _) = done(Do::RenameDevice(s("Den/Player"), s("Movies")));
        assert_eq!((&p["cables"][0]["from"], &p["rooms"]["Den"]["listen"], &p["racks"][0]["gear"][1]["holds"]), (&json!("Movies:HDMI Out"), &json!("Movies:Out"), &json!(["Movies", "Cable modem"])));
        assert_eq!(done(Do::RenameDevice(s("Kitchen/Cans"), s("Downlights"))).0["cables"][1]["to"], "L-1");
        // Back again it is the same plan.
        let (p, _) = done(Do::RenameDevice(s("Den/TV"), s("Screen")));
        assert_eq!(apply(&p, &Do::RenameDevice(s("Den/Screen"), s("TV"))).unwrap().0, house());
        for (d, why) in [(Do::RenameDevice(s("Den/Lamp"), s("tv")), "Den has a tv already."), (Do::RenameDevice(s("Den/Lamp"), s("A/B")), "No / or : in a name."), (Do::RenameDevice(s("Den/Lamp"), s("Porch")), "\"Porch\" would mean two things in this plan. Choose another name."), (Do::MoveDevice(s("Den/Cans"), s("Kitchen")), "Kitchen has a Cans already.")] { assert_eq!(apply(&house(), &d).unwrap_err(), why) }
    }
    #[test]
    fn rooms_and_devices_that_move() {
        let (p, _) = done(Do::RenameRoom(s("Den"), s("Library")));
        assert!(!p.to_string().contains("Den"), "{p}");
        assert_eq!(apply(&p, &Do::RenameRoom(s("Library"), s("Den"))).unwrap().0, house());
        // The keypad goes: what it called by a short name is in another room now.
        let (p, w) = done(Do::MoveDevice(s("Kitchen/Keypad"), s("Den")));
        assert_eq!((&p["keypads"]["Den/Keypad"][0]["toggle"], &p["keypads"]["Den/Keypad"][2]["do"][0]["light"], &p["scripts"][0]["when"]["on"], w), (&json!("Kitchen/Cans"), &json!("Kitchen/Cans"), &json!("Den/Keypad"), Went::default()), "{p}");
        assert!(apply(&house(), &Do::RenameRoom(s("Den"), s("kitchen"))).is_err() && apply(&house(), &Do::RenameFloor(s("Main"), s("Downstairs"))).unwrap().0["floors"][0]["name"] == "Downstairs");
    }
    #[test]
    fn what_goes_with_it() {
        let (p, w) = done(Do::DeleteDevice(s("Den/Lamp")));
        assert_eq!((w.buttons, w.in_scenes, w.others, w.lines_left), (1, 1, 1, 2), "{p}");
        assert_eq!(w.said(), "1 keypad button, 1 line in scenes and 1 other setting");
        assert_eq!((&p["blueprints"][0]["places"], &p["blueprints"][0]["guessed"], &p["keypads"]["Kitchen/Keypad"][1]["name"]), (&json!({}), &json!([]), &json!("Off")));
        let (p, w) = done(Do::DeleteDevice(s("Den/TV")));
        assert_eq!((w.connections, w.lines_left, &p["cables"], &p["rooms"]), (3, 1, &json!([{ "from": "Player", "to": "L-1" }]), &json!({ "Den": { "listen": "Player:Out" } })));
        let (p, w) = done(Do::DeleteRoom(s("Den")));
        assert_eq!((w.devices, list(&p["devices"]).len(), &p["floors"][0]["rooms"], &p["rooms"], &p["wake ups"], &p["media scenes"][0]["rooms"]), (4, 2, &json!(["Kitchen"]), &json!({}), &json!([]), &json!(["Kitchen"])), "{p}");
    }
    #[test]
    fn lines_that_need_something_that_is_gone() {
        assert_eq!(lost(&house()), []);
        let (mut p, w) = done(Do::DeleteDevice(s("Den/Lamp")));
        let l = |name: &str, at: &str| Lost { name: s(name), at: s(at), starts: false };
        assert_eq!(lost(&p), [l("Lamp", "/scripts/0/do/0"), l("Lamp", "/timers/0/do/0")]);
        assert_eq!(w.lines_left, 2);
        // Away with them, and with nothing else. A second time there is nothing to do.
        assert!(unline(&mut p, &l("Lamp", "/timers/0/do/0")) && !unline(&mut p, &l("Lamp", "/timers/0/do/0")));
        assert_eq!((&p["timers"][0]["do"], lost(&p).len(), &p["timers"][0]["name"]), (&json!([]), 1, &json!("Porch")));
        // In a step about a room, and on a button, which does nothing yet when its last line went.
        let (mut p, _) = done(Do::DeleteDevice(s("Den/Player")));
        p["keypads"]["Kitchen/Keypad"][2]["do"].as_array_mut().unwrap().remove(0);
        assert_eq!(lost(&p), [l("Player", "/keypads/Kitchen~1Keypad/2/do/0")]);
        assert!(unline(&mut p, &l("Player", "/keypads/Kitchen~1Keypad/2/do/0")));
        assert_eq!(p["keypads"]["Kitchen/Keypad"][2], json!({ "name": "Off" }));
        // What starts a script: the script itself goes.
        let (mut p, _) = done(Do::DeleteDevice(s("Kitchen/Keypad")));
        let start = Lost { name: s("Kitchen/Keypad"), at: s("/scripts/0"), starts: true };
        assert_eq!(lost(&p), [start.clone()]);
        assert!(unline(&mut p, &start) && p["scripts"] == json!([]) && lost(&p).is_empty());
    }
    #[test]
    fn a_dot_that_stays_in_the_old_room_is_told() {
        let (p, _) = done(Do::MoveDevice(s("Den/Lamp"), s("Kitchen")));
        assert_eq!(left_behind(&p, "Kitchen/Lamp"), Some(s("A")));
        let mut there = p.clone();
        there["blueprints"][0]["rooms"]["Kitchen"] = json!([0, 0, 0.5, 0.5]);
        assert_eq!(left_behind(&there, "Kitchen/Lamp"), None, "it stands in its new room already");
        assert_eq!(left_behind(&p, "Kitchen/Cans"), None, "it is on no drawing");
    }
}
