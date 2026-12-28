//! A stand-in controller on 127.0.0.1 with a small made-up house in it: items, connections, scripts and agents that act on
//! each other the way the real one does when something is deleted and made again. The undo tests of several crates share it
//! (`#[path]`). It proves the logic only: that a real controller takes a call like this one is for a controller to prove.
//!
//! As measured on 4.x with an example house:
//! * What is made gets a new number; the entries of an agent get the lowest free one.
//! * A television connects itself to every free endpoint of its room as it is made, and brings "Cable TV" and "UHF/VHF"
//!   along a moment later, connected to its aerial.
//! * A removed device leaves its scripts behind, on a number that is nobody's. A line about a removed room stays in the
//!   scripts of others with the old number; one about a removed device goes a moment later.
//! * A controller that is made connects to nothing by itself, and puts two events for its updates into the Scheduler, a
//!   moment later. The old ones stay.
//! * A line that has conditions behind And / Or is not taken out before these are.
//! * The colors of a button can stay locked when its connection is gone and its lamp does what it did before (`locks`).
//! * A deleted scene, timer, macro takes every line about it out of all scripts, empties its own scripts and lets go of the
//!   buttons wired to it. A room goes on listing the number of a deleted scene until it is asked.
//!
//! Not measured, and taken as the worse case: asked for one event of a device that is gone, it says that there is no script,
//! though the list of all scripts has it.
#![allow(dead_code)]

use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{Ctx, CtxConfig, Target};
use openssl::{asn1::Asn1Time, hash::MessageDigest, pkey::PKey, rsa::Rsa, ssl, x509::{X509NameBuilder, X509}};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

pub const LIGHTING: i64 = 100;
pub const TIMERS: i64 = 101;
pub const MACROS: i64 = 102;
pub const ANNOUNCE: i64 = 103;
pub const PUSH: i64 = 104;
pub const EMAIL: i64 = 105;
pub const MEDIA: i64 = 106;
pub const BUTTONS: i64 = 107;
pub const SCHEDULER: i64 = 100_100;
pub const WAKEUP: i64 = 109;
pub const DAYLIGHT: i64 = 110;
pub const INTERCOM: i64 = 111;
/// Where the music of the house comes from. It takes one connection from each controller.
pub const SERVICES: i64 = 112;
pub const BACKUP: i64 = 113;
pub const SCREENS: i64 = 114;
pub const DIGITAL: i64 = 120;

#[derive(Clone, Debug)]
pub struct Item { pub id: i64, pub parent: i64, pub ty: i64, pub name: String, pub file: String }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line { pub id: i64, pub device: i64, pub kind: i64, pub display: String, pub xml: String, pub off: bool, pub creator: i64, pub expr: Vec<Line>, pub steps: Vec<Line> }
impl Line {
    /// A command to a device: name and values.
    pub fn cmd(device: i64, command: &str, values: &[(&str, &str)]) -> Line { Line { device, kind: 1, display: format!("{command} of item {device}"), xml: command_xml(command, values, "", "-1"), ..Line::default() } }
    /// A line about an entry of an agent.
    pub fn about(agent: i64, command: &str, param: &str, id: i64) -> Line { Line { device: agent, kind: 1, display: format!("{command} <X SCENE_ID={id}\">"), xml: command_xml(command, &[(param, &id.to_string())], "agent", &id.to_string()), ..Line::default() } }
    fn owner(&self) -> Option<i64> { let e = Element::parse(&self.xml).ok()?; if e.attr("owneridtype") != Some("agent") { return None } e.attr("owneriditem")?.parse().ok() }
    fn xml(&self) -> String {
        let list = |tag: &str, l: &[Line]| if l.is_empty() { String::new() } else { format!("<{tag}>{}</{tag}>", l.iter().map(Line::xml).collect::<String>()) };
        format!("<codeitem><id>{}</id><device>{}</device><type>{}</type><display>{}</display><cmdcond>{}</cmdcond>{}{}<creator>{}</creator><creatorstate></creatorstate><enabled>{}</enabled></codeitem>",
            self.id, self.device, self.kind, esc(&self.display), self.xml, list("expression", &self.expr), list("subitems", &self.steps), self.creator, if self.off { "False" } else { "True" })
    }
}
fn command_xml(command: &str, values: &[(&str, &str)], owner: &str, id: &str) -> String {
    let p: String = values.iter().map(|(n, v)| format!("<param><name>{n}</name><value type=\"INTEGER\"><static>{v}</static></value></param>")).collect();
    format!("<devicecommand owneridtype=\"{owner}\" owneriditem=\"{id}\"><command>{command}</command><params>{p}</params></devicecommand>")
}
pub fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
#[derive(Clone, Debug)]
pub struct Event { pub device: i64, pub event: i64, pub steps: Vec<Line>, pub off: bool }
#[derive(Clone, Debug)]
pub struct Point { pub device: i64, pub id: i64, pub ty: i64, pub name: String, pub gives: bool, pub class: &'static str }
/// provider, its point, consumer, its point, class
pub type Link = (i64, i64, i64, i64, String);
#[derive(Clone, Debug, Default)]
pub struct Scene { pub id: i64, pub values: BTreeMap<String, String>, pub lights: Vec<(i64, BTreeMap<String, String>, Vec<BTreeMap<String, String>>)> }

#[derive(Default)]
pub struct House {
    /** What a driver declares: item, the inside of its `devicedata`. */ pub declares: Vec<(i64, String)>,
    /** Hangs up when it is asked this, before it does it. */ pub cuts: Option<&'static str>, /** Never answers this. */ pub mute: Option<&'static str>,
    pub items: Vec<Item>, pub next: i64, pub events: Vec<Event>, pub next_line: i64, pub points: Vec<Point>, pub links: Vec<Link>,
    pub scenes: Vec<Scene>, /** id, name, milliseconds, repeating, running */ pub timers: Vec<(i64, String, i64, bool, bool)>, pub macros: Vec<(i64, String)>,
    /** The records of the agents that store what they are sent: agent, number, xml. */ pub records: Vec<(i64, i64, Element)>,
    /** What the rooms store of their menu of lights: a light and whether it is hidden, in order. `None`: the rooms say nothing of lights. */ pub lights: Option<BTreeMap<i64, Vec<(i64, bool)>>>,
    /** What a room stores of its scene menu: room, shown, hidden. */ pub menus: Vec<(i64, Vec<i64>, Vec<i64>)>,
    /** Menus a room made because somebody asked for them. */ pub asked: Vec<(i64, String)>,
    /** The lamps in the buttons of a keypad: keypad, button, behavior (0: follows its connection), color on, color off. */ pub leds: Vec<(i64, i64, i64, String, String)>,
    /** Buttons that follow their connection and have colors of their own all the same, as some projects do: keypad, button. A
    connection that is made locks the colors, and nothing unlocks them. */ pub unlocked: Vec<(i64, i64)>,
    /** A connection locks the colors of a button for good, whatever its lamp does afterwards. */ pub locks: bool, /** The buttons this happened to. */ pub locked: Vec<(i64, i64)>,
    /** The volumes a room starts with: used, listening, watching, mute when paused. */ pub volumes: BTreeMap<i64, (bool, i64, i64, bool)>,
    /** What happens a moment later: after so many calls. */ pub soon: Vec<(usize, Soon)>, /** The events for updates come only when everything else is over. */ pub late: bool,
    /** Every call, and for an agent its command. */ pub calls: Vec<String>,
    /** Calls that are accepted and not done. */ pub deaf: Vec<&'static str>,
    /** Calls that are refused. */ pub refuse: Vec<&'static str>,
    /** Which controller this is. Two tests at the same time are two controllers. */ pub uuid: String,
    /** What the Scheduler has. */ pub entries: Vec<Element>, /** The variables of the user: number, name, type, value, description. */ pub variables: Vec<(i64, String, i64, String, String)>,
    /** Brightness presets that were added to a light: light, number, name, level. Each has a point for buttons. */ pub presets: Vec<(i64, i64, String, i64)>,
    /** Where the project stands. */ pub zipcode: String,
    /** What an agent says a moment after its answer. */ pub says: Vec<(i64, String)>, pub version: &'static str,
    /** It tells of every change of its items and connections a moment after its answer, as a controller does. */ pub tells: bool, /** The version of its media part. Empty: it says none. */ pub media: &'static str, /** What it tells next: the name, and the number of the item. */ pub notices: Vec<(&'static str, i64)>,
}
#[derive(Clone, Debug)]
pub enum Soon { Bands(i64, i64), DropLines(i64), Entry(&'static str, i64) }

/// Take one condition behind And / Or out of its line. Whether there was one.
fn untest(l: &mut Vec<Line>, id: i64) -> bool {
    for i in 0..l.len() {
        if let Some(k) = l[i].expr.iter().position(|e| e.id == id) {
            l[i].expr.drain(k.saturating_sub(1)..=k);
            if l.get(i + 1).is_some_and(|n| n.kind == 4) { l.remove(i + 1); }
            return true;
        }
        if untest(&mut l[i].steps, id) { return true }
    }
    false
}
fn cut(l: &mut Vec<Line>, gone: &dyn Fn(&Line) -> bool) {
    // An If goes with everything inside when its condition goes, and its Else with it.
    let mut i = 0;
    while i < l.len() {
        if gone(&l[i]) || l[i].expr.iter().any(gone) {
            let was_if = l[i].kind == 2;
            l.remove(i);
            if was_if && l.get(i).is_some_and(|n| n.kind == 4) { l.remove(i); }
            continue;
        }
        cut(&mut l[i].steps, gone);
        i += 1;
    }
}

impl House {
    /// Nothing but the places.
    pub fn bare(project: &str) -> House {
        let mut h = House { next: 300, next_line: 1, version: "4.3.0", ..House::default() };
        for (id, parent, ty, name) in [(1, 0, 1, project), (2, 1, 2, "Home"), (3, 2, 3, "House"), (4, 3, 4, "Main")] { h.put(id, parent, ty, name, "") }
        h
    }
    /// Two rooms on one floor, an audio matrix, a keypad, two lights, and every agent.
    pub fn new() -> House {
        let mut h = House::bare("Example");
        for (id, parent, ty, name, file) in [
            (10, 4, 8, "Kitchen", "roomdevice.c4i"), (11, 4, 8, "Den", "roomdevice.c4i"),
            (20, 11, 6, "matrix.c4i", "matrix.c4i"), (21, 20, 7, "Audio Matrix", "audio_matrix_proxy.c4i"),
            (30, 11, 6, "keys.c4i", "keys.c4i"), (31, 30, 7, "Keypad", "keypad_proxy.c4i"),
            (40, 10, 6, "lamp.c4i", "lamp.c4i"), (41, 40, 7, "Lamp", "light_v2.c4i"), (42, 11, 6, "lamp.c4i", "lamp.c4i"), (43, 42, 7, "Cans", "light_v2.c4i"),
            (LIGHTING, 1, 9, "Advanced Lighting", "control4_agent_adv_lighting.c4i"), (TIMERS, 1, 9, "Timer", "control4_agent_timer.c4i"), (MACROS, 1, 9, "Macros", "control4_agent_macros.c4i"),
            (ANNOUNCE, 1, 9, "Announcements", "control4_agent_announcements.c4i"), (PUSH, 1, 9, "Push Notification", "control4_agent_notification.c4i"), (EMAIL, 1, 9, "Email Notification", "control4_agent_emailnotification.c4i"),
            (MEDIA, 1, 9, "Media Scenes", "control4_agent_audioscenes.c4i"), (BUTTONS, 1, 9, "Custom Buttons", "control4_agent_custombuttons.c4i"),
            (SCHEDULER, 1, 9, "Scheduler", "control4_agent_scheduler.c4i"),
        ] { h.put(id, parent, ty, name, file) }
        h
    }
    pub fn put(&mut self, id: i64, parent: i64, ty: i64, name: &str, file: &str) { self.items.push(Item { id, parent, ty, name: name.into(), file: file.into() }); self.born(id, file) }
    /// Another project behind the back of the program: same controller, everything else is new.
    pub fn becomes(&mut self, other: House) { let (calls, uuid) = (std::mem::take(&mut self.calls), self.uuid.clone()); *self = House { calls, uuid, ..other } }
    /// The connections something comes with.
    fn born(&mut self, id: i64, file: &str) {
        let mut p = |id, n, ty, name: &str, gives, class| self.points.push(Point { device: id, id: n, ty, name: name.into(), gives, class });
        match file {
            "roomdevice.c4i" => for (n, name, class) in [(2, "Audio", "AUDIO_SELECTION"), (3, "Volume", "AUDIO_VOLUME"), (4, "Video", "VIDEO_SELECTION"), (5, "Video Volume", "VIDEO_VOLUME")] { p(id, n, 7, name, false, class) },
            "audio_matrix_proxy.c4i" => for class in ["AUDIO_SELECTION", "AUDIO_VOLUME", "VIDEO_SELECTION", "VIDEO_VOLUME"] { p(id, 7000, 7, "Output 1", true, class) },
            "tv_proxy.c4i" => { for class in ["AUDIO_SELECTION", "AUDIO_VOLUME", "VIDEO_SELECTION", "VIDEO_VOLUME"] { p(id, 7000, 7, "Room", true, class) } p(id, 3001, 5, "Aerial", false, "RF_CABLE"); p(id, 3002, 5, "Antenna", false, "RF_UHF_VHF"); p(id, 2000, 5, "HDMI 1", false, "HDMI") }
            "core5.c4i" => p(id, 4100, 6, "Digital Media", true, "DIGITAL_MEDIA_SERVER"),
            "light_v2.c4i" => p(id, 1, 1, "Toggle", false, "BUTTON_LINK"),
            "digital_media.c4i" => p(id, 4000, 6, "Server", false, "DIGITAL_MEDIA"),
            "rf_cable.c4i" => p(id, 1000, 5, "Cable", true, "RF_CABLE"),
            "rf_uhf_vhf.c4i" => p(id, 1000, 5, "Antenna", true, "RF_UHF_VHF"),
            "keypad_proxy.c4i" => for n in 0..6 { p(id, 300 + n, 1, &format!("Button {}", n + 1), true, "BUTTON_LINK") },
            _ => {}
        }
    }
    pub fn add(&mut self, parent: i64, ty: i64, name: &str, file: &str) -> i64 { self.next += 1; let id = self.next; self.put(id, parent, ty, name, file); id }
    /// Its driver and its row.
    pub fn device(&mut self, parent: i64, name: &str, file: &str) -> (i64, i64) {
        // A controller is one item. It makes two events for its updates.
        if file == "core5.c4i" {
            let d = self.add(parent, 6, name, file);
            for what in ["Check for Updates", "Install Updates"] { self.soon.push((if self.late { usize::MAX } else { 6 }, Soon::Entry(what, d))) }
            return (d, d);
        }
        let d = self.add(parent, 6, file, file);
        let proxy = match file { "tv.c4i" => "tv_proxy.c4i", "keys.c4i" => "keypad_proxy.c4i", "lamp.c4i" => "light_v2.c4i", "matrix.c4i" => "audio_matrix_proxy.c4i", f => f };
        let x = self.add(d, 7, name, proxy);
        if file == "tv.c4i" {
            for e in self.points.clone().into_iter().filter(|p| p.device == parent && !p.gives) { if !self.links.iter().any(|l| (l.2, l.3) == (e.device, e.id)) { self.links.push((x, 7000, e.device, e.id, e.class.into())) } }
            self.soon.push((3, Soon::Bands(parent, x)));
        }
        (d, x)
    }
    /// An event of the Scheduler that something else made.
    pub fn add_entry(&mut self, name: &str, creator: i64) {
        let id = self.free(|n| self.entries.iter().any(|e| e.child_text("eventid") == Some(n.to_string().as_str())), 1);
        self.entries.push(Element::parse(&format!("<entry><eventid>{id}</eventid><description>{name}</description><category/><enabled>True</enabled><locked>False</locked><creatorid>{creator}</creatorid><creatorstate/><hidden>False</hidden><user_hidden>False</user_hidden><start><offset>0</offset><offset_minutes>120</offset_minutes><start_date><start_day>1</start_day><start_month>1</start_month><start_year>2026</start_year><start_period>0</start_period><start_weekday>0</start_weekday></start_date><randomize>0</randomize></start><repeat><frequency>1</frequency><rate>1</rate><daymask>0</daymask></repeat></entry>")).unwrap());
    }
    fn schedule(&mut self, command: &str, of: &dyn Fn(&str) -> String) -> String {
        let number = |e: &Element| e.child_text("eventid").and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
        let next = |e: &Element| { let mut e = e.clone(); e.children.push(Element::parse("<next_occurrence><year>2027</year><month>1</month><day>2</day><hour>2</hour><min>0</min><timezone>EST</timezone></next_occurrence>").unwrap()); e.to_xml() };
        match command {
            "GET_ALL_ENTRIES" => return format!("<entries>{}</entries>", self.entries.iter().map(next).collect::<String>()),
            "ADD_ENTRY" => {
                let mut e = Element::parse(of("ENTRY_XML").trim()).unwrap();
                let id = self.free(|n| self.entries.iter().any(|e| number(e) == n), 1);
                for c in e.children.iter_mut().filter(|c| c.name == "eventid") { c.text = id.to_string() }
                self.entries.push(e);
                self.says.push((SCHEDULER, "<entry_added/>".into()));
            }
            "MODIFY_ENTRY" => {
                let e = Element::parse(of("ENTRY_XML").trim()).unwrap();
                for x in self.entries.iter_mut().filter(|x| number(x) == number(&e)) { *x = e.clone() }
                self.says.push((SCHEDULER, "<entry_modified/>".into()));
            }
            "DELETE_ENTRY" => {
                let id: i64 = of("EVENT_ID").parse().unwrap();
                self.entries.retain(|e| number(e) != id);
                self.forget(SCHEDULER, id);
                self.says.push((SCHEDULER, "<entry_deleted/>".into()));
            }
            _ => {}
        }
        "<success/>".into()
    }
    /// Everything that happens a moment later has happened.
    pub fn settle(&mut self) { for s in &mut self.soon { s.0 = s.0.min(20) } while !self.soon.is_empty() { self.later() } }
    /// The lights a room offers: what it stores, and behind it the others. Nobody touched those: its own it shows, the rest it hides.
    pub fn lights_of(&self, room: i64) -> Vec<(i64, bool)> {
        let own = |i: &Item| self.at(i.parent).is_some_and(|d| d.parent == room);
        let mut out: Vec<(i64, bool)> = self.lights.iter().filter_map(|l| l.get(&room)).flatten().copied().filter(|l| self.at(l.0).is_some()).collect();
        for i in self.items.iter().filter(|i| i.file == "light_v2.c4i") { if !out.iter().any(|l| l.0 == i.id) { out.push((i.id, !own(i))) } }
        out
    }
    pub fn at(&self, id: i64) -> Option<&Item> { self.items.iter().find(|i| i.id == id) }
    pub fn find(&self, name: &str) -> i64 { self.items.iter().rfind(|i| i.name == name && i.ty != 6).or_else(|| self.items.iter().rfind(|i| i.name == name)).unwrap_or_else(|| panic!("there is no {name}")).id }
    pub fn path(&self, id: i64) -> String { match self.at(id) { None => format!("GONE {id}"), Some(i) if i.parent <= 4 => i.name.clone(), Some(i) => format!("{}/{}", self.path(i.parent), i.name) } }

    // ------------------------------------------------------------------ scripts
    pub fn script(&mut self, device: i64, event: i64, steps: Vec<Line>) {
        fn number(l: &mut [Line], n: &mut i64) { for x in l { *n += 1; x.id = *n; number(&mut x.expr, n); number(&mut x.steps, n) } }
        let mut steps = steps;
        number(&mut steps, &mut self.next_line);
        self.events.retain(|e| (e.device, e.event) != (device, event));
        self.events.push(Event { device, event, steps, off: false });
    }
    fn event(&mut self, device: i64, event: i64) -> &mut Event {
        let at = self.events.iter().position(|e| (e.device, e.event) == (device, event)).unwrap_or_else(|| { self.events.push(Event { device, event, steps: vec![], off: false }); self.events.len() - 1 });
        &mut self.events[at]
    }
    fn event_xml(e: &Event) -> String { if e.steps.is_empty() { String::new() } else { format!("<codeitem><id>0</id><device>0</device><type>0</type><display></display><cmdcond></cmdcond><subitems>{}</subitems><creator>0</creator><enabled>{}</enabled></codeitem>", e.steps.iter().map(Line::xml).collect::<String>(), if e.off { "False" } else { "True" }) } }
    /// Every script in words, with names in place of numbers: what has to be the same after an undo.
    pub fn scripts(&self) -> Vec<String> {
        fn say(h: &House, l: &Line, depth: usize, out: &mut String) {
            let x = Element::parse(&l.xml).ok();
            let entry = l.owner().map(|o| h.entry(l.device, o)).unwrap_or_default();
            let mut values = String::new();
            for p in x.iter().flat_map(|x| x.iter("param")) {
                let (n, v) = (p.child_text("name").unwrap_or(""), p.find_text("value/static").unwrap_or(""));
                let v = match v.parse::<i64>() { Ok(i) if n.eq_ignore_ascii_case("deviceid") || n.eq_ignore_ascii_case("room_id") => h.path(i), Ok(i) if l.owner() == Some(i) => "it".into(), _ => v.to_string() };
                values += &format!(" {n}={v}");
            }
            *out += &format!("{}{} {} {}{entry}{values}{}; ", "> ".repeat(depth), l.kind, h.path(l.device), x.as_ref().and_then(|x| x.child_text("command").or_else(|| x.child_text("name"))).unwrap_or(""), if l.off { " off" } else { "" });
            for c in &l.expr { *out += "if "; say(h, c, depth, out) }
            for c in &l.steps { say(h, c, depth + 1, out) }
        }
        let mut out = Vec::new();
        for e in self.events.iter().filter(|e| !e.steps.is_empty()) {
            let mut s = format!("{} {}{}: ", self.path(e.device), self.event_name(e.device, e.event), if e.off { " (off)" } else { "" });
            for l in &e.steps { say(self, l, 0, &mut s) }
            out.push(s.trim_end().to_string());
        }
        out.sort();
        out
    }
    /// An entry of an agent by its name.
    fn entry(&self, agent: i64, id: i64) -> String {
        let name = match agent {
            LIGHTING => self.scenes.iter().find(|s| s.id == id).map(|s| s.values["name"].clone()),
            TIMERS => self.timers.iter().find(|t| t.0 == id).map(|t| t.1.clone()),
            MACROS => self.macros.iter().find(|m| m.0 == id).map(|m| m.1.clone()),
            SCHEDULER => self.entries.iter().find(|e| e.child_text("eventid") == Some(id.to_string().as_str())).map(|e| e.child_text("description").unwrap_or("").to_string()),
            _ => self.records.iter().find(|r| (r.0, r.1) == (agent, id)).map(|r| r.2.attr("name").or(r.2.child_text("name")).unwrap_or("").to_string()),
        };
        name.map_or(format!("[GONE {id}]"), |n| format!("[{n}]"))
    }
    fn event_name(&self, device: i64, event: i64) -> String {
        let of = |id: i64, rest: i64| format!("{} +{rest}", self.entry(device, id));
        match device {
            LIGHTING => of(event / 5, event % 5), TIMERS => of(event % 100_000, event / 100_000), MACROS | SCHEDULER => of(event, 0), ANNOUNCE => of(event % 50_000, event / 50_000), MEDIA => of(event % 1000, event / 1000),
            BUTTONS => of(event / 100 % 10, event % 100), _ => event.to_string(),
        }
    }
    /// Every connection by names, like `Den/keys.c4i/Keypad 300 > [Movie] 1`.
    pub fn joined(&self) -> Vec<String> {
        let end = |d: i64, p: i64| if d == LIGHTING { format!("{} {}", self.entry(LIGHTING, (p - 1) / 3), (p - 1) % 3 + 1) } else { format!("{} {p}", self.path(d)) };
        let mut l: Vec<String> = self.links.iter().map(|l| format!("{} > {} {}", end(l.0, l.1), end(l.2, l.3), l.4)).collect();
        l.sort();
        l
    }
    pub fn tree(&self) -> Vec<String> { let mut l: Vec<String> = self.items.iter().map(|i| format!("{} {} {}", self.path(i.id), i.ty, i.file)).collect(); l.sort(); l }
    /// Scenes, timers, macros and the records of the agents, without their numbers.
    pub fn entries(&self) -> Vec<String> {
        fn clear(e: &mut Element, id: &str) {
            if ["id", "sceneid", "templateid"].contains(&e.name.as_str()) && e.text.trim() == id { e.text.clear() }
            for a in e.attrs.iter_mut().filter(|a| a.0 == "id" && a.1 == id) { a.1.clear() }
        }
        let mut out: Vec<String> = Vec::new();
        for s in &self.scenes {
            let mut v = s.values.clone();
            if let Some(t) = v.get("toggle_id").and_then(|t| t.parse().ok()).filter(|t| *t != 65535) { v.insert("toggle_id".into(), self.entry(LIGHTING, t)); }
            let mut lights: Vec<String> = s.lights.iter().map(|(d, m, e)| format!("{} {m:?} {e:?}", self.path(*d))).collect();
            // The order of the lights in a scene is no difference.
            lights.sort();
            out.push(format!("scene {v:?} {lights:?}"));
        }
        out.extend(self.timers.iter().map(|t| format!("timer {} {} {}", t.1, t.2, t.3)));
        out.extend(self.macros.iter().map(|m| format!("macro {}", m.1)));
        for e in &self.entries { let mut e = e.clone(); e.children.retain(|c| !["eventid", "creatorid"].contains(&c.name.as_str())); out.push(format!("event {}", e.to_xml())) }
        for (a, id, x) in &self.records { let mut x = x.clone(); clear(&mut x, &id.to_string()); for c in &mut x.children { clear(c, &id.to_string()) } out.push(format!("{} {}", self.path(*a), x.to_xml())) }
        out.sort();
        out
    }
    pub fn rooms(&self) -> Vec<String> {
        let all = |l: &[i64]| l.iter().map(|s| self.entry(LIGHTING, *s)).collect::<Vec<_>>().join(" ");
        let mut l: Vec<String> = self.menus.iter().filter(|m| self.at(m.0).is_some() && !(m.1.is_empty() && m.2.is_empty())).map(|(r, on, off)| format!("{}: {} | {}", self.path(*r), all(on), all(off))).collect();
        l.sort();
        l
    }
    /// All of it, by names.
    pub fn whole(&self) -> Vec<String> { [self.tree(), self.joined(), self.scripts(), self.entries(), self.rooms(), self.set()].concat() }
    /// What is set in keypads and rooms.
    fn set(&self) -> Vec<String> { self.asked.iter().map(|(r, m)| format!("{} made its menu {m}", self.path(*r))).chain(self.leds.iter().map(|l| format!("{} lamp {}: {} {} {}{}", self.path(l.0), l.1, l.2, l.3, l.4, if self.unlocked.contains(&(l.0, l.1)) { " its own" } else if self.locked.contains(&(l.0, l.1)) { " locked" } else { "" }))).chain(self.volumes.iter().map(|(r, v)| format!("{} starts with {v:?}", self.path(*r)))).chain((!self.zipcode.is_empty()).then(|| format!("zip {}", self.zipcode))).chain(self.presets.iter().map(|p| format!("{} preset {} {}", self.path(p.0), p.2, p.3))).chain(self.variables.iter().map(|v| format!("variable {}: {} {} {}", v.1, v.2, v.3, v.4))).collect() }

    // ------------------------------------------------------------------ what a delete takes along
    fn forget(&mut self, agent: i64, id: i64) {
        for e in &mut self.events { cut(&mut e.steps, &|l| l.device == agent && l.owner() == Some(id)) }
        let own = |e: i64| match agent { LIGHTING => e / 5 == id, TIMERS => e >= 100_000 && e % 100_000 == id, ANNOUNCE => e % 50_000 == id, MEDIA => e % 1000 == id, BUTTONS => e / 100 % 10 == id, _ => e == id };
        self.events.retain(|e| !(e.device == agent && own(e.event)));
        if agent == LIGHTING {
            self.links.retain(|l| !(l.2 == agent && (l.3 - 1) / 3 == id || l.0 == agent && (l.1 - 1) / 3 == id));
            for s in &mut self.scenes { if s.values["toggle_id"] == id.to_string() { s.values.insert("toggle_id".into(), "65535".into()); } }
        }
    }
    fn free(&self, used: impl Fn(i64) -> bool, from: i64) -> i64 { (from..).find(|n| !used(*n)).unwrap() }
    fn later(&mut self) {
        let mut due = Vec::new();
        self.soon.retain_mut(|s| { if s.0 == 0 { due.push(s.1.clone()); false } else { s.0 -= 1; true } });
        for s in due { match s {
            Soon::Bands(room, tv) => for (file, name, point) in [("rf_cable.c4i", "Cable TV", 3001), ("rf_uhf_vhf.c4i", "UHF/VHF", 3002)] {
                if self.at(tv).is_none() || self.at(room).is_none() { continue }
                let one = self.items.iter().find(|i| i.file == file).map(|i| i.id).unwrap_or_else(|| self.add(room, 7, name, file));
                if file == "rf_cable.c4i" { let class = self.points.iter().find(|p| p.device == one).unwrap().class; self.links.push((one, 1000, tv, point, class.into())) }
            },
            Soon::Entry(what, of) => self.add_entry(what, of),
            Soon::DropLines(id) => for e in &mut self.events { cut(&mut e.steps, &|l| l.device == id) },
        } }
    }

    // ------------------------------------------------------------------ answers
    fn item_xml(&self, i: &Item) -> String {
        let kids: String = self.items.iter().filter(|k| k.parent == i.id).map(|k| self.item_xml(k)).collect();
        let state = if i.id == LIGHTING { format!("<state>{}</state>", esc(&format!("<lighting>{}</lighting>", self.scenes.iter().map(Self::scene_xml).collect::<String>()))) } else if self.leds.iter().any(|l| l.0 == i.id) {
            let rows: String = self.leds.iter().filter(|l| l.0 == i.id).map(|l| format!("<KEYPAD_BUTTON_INFO><BUTTON_ID>{}</BUTTON_ID><NAME>Button</NAME><LED_BEHAVIOR>{}</LED_BEHAVIOR><ON_COLOR>{}</ON_COLOR><OFF_COLOR>{}</OFF_COLOR><LOCK_COLORS>{}</LOCK_COLORS></KEYPAD_BUTTON_INFO>", l.1, l.2, l.3, l.4, if l.2 == 0 && !self.unlocked.contains(&(l.0, l.1)) || self.locked.contains(&(l.0, l.1)) { "True" } else { "False" })).collect();
            format!("<state>{}</state><devicedata><capabilities><has_leds>True</has_leds><led_behavior>True</led_behavior><leds_have_color>True</leds_have_color></capabilities></devicedata>", esc(&format!("<keypad>{rows}<capabilities><has_leds>True</has_leds><led_behavior>True</led_behavior><leds_have_color>True</leds_have_color></capabilities></keypad>")))
        } else if i.file == "light_v2.c4i" {
            let own: String = self.presets.iter().filter(|p| p.0 == i.id).map(|p| format!(",\"{}\":{{\"id\":{},\"level\":{}.0,\"bindingID\":{}}}", p.2, p.1, p.3, p.1 - 600)).collect();
            format!("<state_values><value name=\"c4type::Light Level::preset::Light Levelpresets\">{}</value></state_values>", esc(&format!("{{\"On\":{{\"id\":1,\"level\":100.0,\"bindingID\":0}},\"Off\":{{\"id\":2,\"level\":0.0,\"bindingID\":0}}{own}}}")))
        } else if i.ty == 8 {
            // The menus it has made. The others are not there.
            let made: String = self.asked.iter().filter(|a| a.0 == i.id).map(|a| { let l = match a.1.as_str() { "GET_TV_DEVICES" => "TV", "GET_MOVIE_DEVICES" => "Movie", "GET_MUSIC_DEVICES" => "Music", _ => "Radio" }; format!("<Ordered{l}List><device><deviceid>4294966295</deviceid><order>1</order><hidden>1</hidden></device></Ordered{l}List>") }).collect();
            let lights: String = self.lights.iter().filter_map(|l| l.get(&i.id)).map(|l| format!("<OrderedLightList>{}</OrderedLightList>", l.iter().enumerate().map(|(n, (id, hidden))| format!("<device><deviceid>{id}</deviceid><order>{n}</order><hidden>{}</hidden></device>", u8::from(*hidden))).collect::<String>())).collect();
            format!("<state>{}</state>", esc(&format!("<room>{made}{lights}</room>")))
        } else { String::new() };
        let own: String = self.declares.iter().filter(|d| d.0 == i.id).map(|d| format!("<devicedata>{}</devicedata>", d.1)).collect();
        format!("<item><id>{}</id><name>{}</name><type>{}</type><itemdata><config_data_file>{}</config_data_file>{}</itemdata><device_data_ref>{}</device_data_ref>{state}{own}<subitems>{kids}</subitems></item>", i.id, esc(&i.name), i.ty, i.file, if i.ty == 1 && !self.zipcode.is_empty() { format!("<zipcode>{}</zipcode>", self.zipcode) } else { String::new() }, i.file)
    }
    /// The project as a file, the way it is exported.
    pub fn file(&self) -> String { format!("<currentstate>{}</currentstate>", self.item_xml(&self.items[0])) }
    /// A project that was sent: its items stand, the rest is not read by this controller.
    fn load(&mut self, project: &Element) {
        fn all(e: &Element, parent: i64, h: &mut House) {
            let id: i64 = e.child_text("id").unwrap().trim().parse().unwrap();
            h.put(id, parent, e.child_text("type").unwrap().trim().parse().unwrap(), e.child_text("name").unwrap_or(""), e.find_text("itemdata/config_data_file").unwrap_or(""));
            h.next = h.next.max(id);
            for k in e.child("subitems").into_iter().flat_map(|s| s.children_named("item")) { all(k, id, h) }
        }
        let mut h = House { next_line: 1, version: self.version, ..House::default() };
        for i in project.children_named("item") { all(i, 0, &mut h) }
        self.becomes(h)
    }
    fn scene_xml(s: &Scene) -> String {
        let all = |m: &BTreeMap<String, String>| m.iter().map(|(k, v)| format!("<{k}>{}</{k}>", esc(v))).collect::<String>();
        let lights: String = s.lights.iter().map(|(d, m, e)| format!("<AdvSceneMember><device_id>{d}</device_id>{}<all_elements>{}</all_elements></AdvSceneMember>", all(m), e.iter().map(|e| format!("<element>{}</element>", all(e))).collect::<String>())).collect();
        format!("<AdvScene><scene_id>{}</scene_id>{}<all_members>{lights}</all_members></AdvScene>", s.id, all(&s.values))
    }
    pub fn new_scene(name: &str, id: i64) -> Scene {
        let v = [("name", name), ("hold_rate_up", "5000"), ("hold_rate_down", "5000"), ("track_mode", "0"), ("toggle_id", "65535"), ("off_toggle_id", "65535"), ("lock_loads", "False"), ("user_defined", "False"), ("top_active_color", "0000ff"), ("top_inactive_color", "000000"), ("btm_active_color", "000000"), ("btm_inactive_color", "0000ff"), ("toggle_active_color", "0000ff"), ("toggle_inactive_color", "000000")];
        Scene { id, values: v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), lights: vec![] }
    }
    pub fn new_member() -> BTreeMap<String, String> { [("track_level_tracking", "4"), ("track_level", "0"), ("track_color_tracking", "0"), ("flash", "False"), ("ignore_ramp", "False")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    pub fn new_element() -> BTreeMap<String, String> { [("delay", "0"), ("levelEnabled", "True"), ("levelRate", "0"), ("level", "0"), ("levelPresetID", "0"), ("colorEnabled", "False"), ("colorRate", "0"), ("colorX", "0"), ("colorY", "0"), ("colorMode", "0"), ("colorPresetID", "0"), ("colorPresetOrigin", "0")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    fn lighting(&mut self, command: &str, of: &dyn Fn(&str) -> String) -> String {
        let id: i64 = of("SCENE_ID").parse().unwrap_or(-1);
        let num = |n: &str| of(n).parse::<i64>().unwrap_or(-1);
        if command == "GET_SCENE_LIST" { return format!("<scenes>{}</scenes>", self.scenes.iter().map(|s| format!("<scene_info><scene_id>{}</scene_id><name>{}</name><is_active>False</is_active></scene_info>", s.id, esc(&s.values["name"]))).collect::<String>()) }
        if command == "NEW_SCENE" { let id = self.free(|n| self.scenes.iter().any(|s| s.id == n), 0); self.scenes.push(Self::new_scene(&of("name"), id)); return "<success/>".into() }
        let Some(at) = self.scenes.iter().position(|s| s.id == id) else { return "<failure>No such scene</failure>".into() };
        if command == "DELETE_SCENE" { self.scenes.remove(at); self.forget(LIGHTING, id); return "<success/>".into() }
        let s = &mut self.scenes[at];
        let member = num("MEMBER_ID");
        // The agent writes the values of an action in another way than it takes them.
        let stored = |k: &str| { let mut out = String::new(); let mut up = false; for c in k.chars() { if c == '_' { up = true } else if up { out.push(c.to_ascii_uppercase()); up = false } else { out.push(c) } } out.replace("PresetId", "PresetID") };
        match command {
            "GET_SCENE" => return Self::scene_xml(s),
            "EDIT_SCENE" => for k in ["RENAME", "HOLD_RATE_UP", "HOLD_RATE_DOWN", "TRACK_MODE", "TOGGLE_ID", "ACTIVE_COLOR", "INACTIVE_COLOR", "USER_DEFINED", "USE_CURRENT_LEVELS"] {
                let v = of(k);
                if v.is_empty() { continue }
                let key = match k { "RENAME" => "name".to_string(), "ACTIVE_COLOR" | "INACTIVE_COLOR" => format!("{}_{}", match of("BUTTON_ID").as_str() { "0" => "top", "1" => "btm", _ => "toggle" }, k.to_lowercase()), k => k.to_lowercase() };
                if k == "USE_CURRENT_LEVELS" { for l in &mut s.lights { for e in &mut l.2 { e.insert("level".into(), "33".into()); } } } else { s.values.insert(key, v); }
            },
            "ADD_MEMBERS" => for d in Element::parse(&format!("<x>{}</x>", of("members"))).unwrap().iter("MEMBER_ID").filter_map(|m| m.text.trim().parse::<i64>().ok()) { if !s.lights.iter().any(|l| l.0 == d) { s.lights.push((d, Self::new_member(), vec![Self::new_element()])) } },
            "DELETE_MEMBER" => s.lights.retain(|l| l.0 != member),
            "ADD_ELEMENT" => if let Some(l) = s.lights.iter_mut().find(|l| l.0 == member) { l.2.push(Self::new_element()) },
            "DELETE_ELEMENT" => if let Some(l) = s.lights.iter_mut().find(|l| l.0 == member) { l.2.remove(num("ELEMENT_ID") as usize); },
            "EDIT_MEMBER" => if let Some(l) = s.lights.iter_mut().find(|l| l.0 == member) { for k in ["track_level_tracking", "track_level", "track_color_tracking", "flash", "ignore_ramp"] { if !of(k).is_empty() { l.1.insert(k.into(), of(k)); } } },
            "EDIT_ELEMENT" => if let Some(e) = s.lights.iter_mut().find(|l| l.0 == member).and_then(|l| l.2.get_mut(num("ELEMENT_ID") as usize)) { for k in ["delay", "level_enabled", "level_rate", "level", "level_preset_id", "color_enabled", "color_rate", "color_x", "color_y", "color_mode", "color_preset_id", "color_preset_origin"] { if !of(k).is_empty() { e.insert(stored(k), of(k)); } } },
            "LOCK_SCENE_LOADS" => { s.values.insert("lock_loads".into(), of("lock_loads")); }
            _ => {}
        }
        "<success/>".into()
    }
    /// Agents that keep the record they are sent.
    /// The agents a new project does not have.
    pub fn with_more_agents(mut self) -> House {
        for (id, name, file) in [(WAKEUP, "Wake/Sleep", "wakeup"), (DAYLIGHT, "Daylight", "daylight"), (INTERCOM, "Communication", "videointercom"), (SERVICES, "Guest Services", "services"), (BACKUP, "Backup", "backup"), (SCREENS, "UI Configuration", "uiconfiguration")] { self.put(id, 1, 9, name, &format!("control4_agent_{file}.c4i")) }
        self.records.push((BACKUP, 0, Element::parse("<setup><backups_enabled>False</backups_enabled><hour>0</hour><minute>0</minute><days/></setup>").unwrap()));
        self.records.push((SCREENS, 0, Element::parse("<state><display_logo>True</display_logo><show_history>False</show_history></state>").unwrap()));
        self
    }
    fn more(&mut self, agent: i64, command: &str, of: &dyn Fn(&str) -> String) -> String {
        let all = |h: &House| h.records.iter().filter(|r| r.0 == agent).map(|r| r.2.to_xml()).collect::<String>();
        let new = |h: &House, from: i64| h.free(|n| h.records.iter().any(|r| (r.0, r.1) == (agent, n)), from);
        let number = |k: &str| of(k).trim().parse::<i64>().unwrap_or(-1);
        let attr = |e: &mut Element, k: &str, v: &str| match e.attrs.iter_mut().find(|a| a.0 == k) { Some(a) => a.1 = v.into(), None => e.attrs.push((k.into(), v.into())) };
        let put = |e: &mut Element, k: &str, v: &str| match e.children.iter_mut().find(|c| c.name == k) { Some(c) => c.text = v.into(), None => e.children.push(Element { text: v.into(), ..Element::new(k) }) };
        let says = |h: &mut House, t: &str| h.says.push((agent, format!("<{t}/>")));
        match command {
            // One record for a room; the switch on the touch screen is a second one, and is off for a new record.
            "GET_WAKEUPGOODNIGHTSCENE_LIST" => return format!("<scenes>{}</scenes>", all(self)),
            "GET_WAKEUPGOODNIGHT_LIST" => return format!("<wakeups>{}</wakeups>", self.records.iter().filter(|r| r.0 == agent).map(|r| format!("<wakeup sceneid=\"{}\" enabled=\"{}\"/>", r.1, r.2.attr("on") == Some("1"))).collect::<String>()),
            "ADD_WAKEUPGOODNIGHTSCENE" | "MODIFY_WAKEUPGOODNIGHTSCENE" => {
                let mut e = Element::parse(&of("scene")).unwrap();
                let id = if command.starts_with("ADD") { new(self, 1) } else { e.attr("id").unwrap().parse().unwrap() };
                let on = self.records.iter().find(|r| (r.0, r.1) == (agent, id)).and_then(|r| r.2.attr("on")).unwrap_or("0").to_string();
                attr(&mut e, "id", &id.to_string());
                attr(&mut e, "on", &on);
                self.records.retain(|r| (r.0, r.1) != (agent, id));
                self.records.push((agent, id, e));
                says(self, if command.starts_with("ADD") { "scene_added" } else { "scene_modified" });
            }
            "ENABLE_WAKEUP" | "DISABLE_WAKEUP" => {
                for r in self.records.iter_mut().filter(|r| r.0 == agent && r.2.attr("roomid") == Some(of("ROOMID").as_str())) { attr(&mut r.2, "on", if command.starts_with("ENABLE") { "1" } else { "0" }) }
                says(self, "wakeup_modified");
            }
            "DELETE_WAKEUPGOODNIGHTSCENE" => { let id = number("sceneid"); self.records.retain(|r| (r.0, r.1) != (agent, id)); self.forget(agent, id); says(self, "scene_deleted") }
            "GET_ALL_SERVICES" => return format!("<guest_services>{}</guest_services>", all(self)),
            "ADD_SERVICE" => {
                let (id, mut e) = (new(self, 1), Element::new("guest_service"));
                for (k, v) in [("id", id.to_string()), ("name", of("name")), ("description", of("description")), ("delay", of("delay")), ("icon", of("icon")), ("operarequest", String::new())] { attr(&mut e, k, &v) }
                self.says.push((agent, format!("<service_added>{}</service_added>", e.to_xml())));
                self.records.push((agent, id, e));
            }
            "EDIT_SERVICE" => { let e = Element::parse(&of("guest_service")).unwrap(); let id: i64 = e.attr("id").unwrap().parse().unwrap(); for r in self.records.iter_mut().filter(|r| (r.0, r.1) == (agent, id)) { r.2 = e.clone() } says(self, "service_changed") }
            "REMOVE_SERVICE" => { let id = number("id"); self.records.retain(|r| (r.0, r.1) != (agent, id)); self.forget(agent, id); says(self, "service_removed") }
            "REORDER_SERVICES" => { let order: Vec<i64> = of("order").split(',').filter_map(|n| n.parse().ok()).collect(); self.records.sort_by_key(|r| if r.0 == agent { order.iter().position(|n| *n == r.1) } else { None }); says(self, "services_reordered") }
            "GET_DAYLIGHT_PROGRAMS" => return format!("<response><status>0</status><programs>{}</programs></response>", all(self)),
            "GET_DEFAULTS" => return format!("<response><status>0</status><defaults><sunrise_time>07:00</sunrise_time><sunset_time>19:00</sunset_time>{}</defaults></response>", ["morning", "midday", "evening"].iter().map(|p| format!("<brightness_{p}>80</brightness_{p}><color_correlated_temperature_{p}>3000</color_correlated_temperature_{p}>")).collect::<String>()),
            "ADD_DAYLIGHT_PROGRAM" | "EDIT_DAYLIGHT_PROGRAM" => {
                let id = if command.starts_with("ADD") { new(self, 0) } else { number("PROGRAM_ID") };
                let mut e = self.records.iter().find(|r| (r.0, r.1) == (agent, id)).map(|r| r.2.clone()).unwrap_or_else(|| Element::parse(&format!("<program><id>{id}</id><active>False</active></program>")).unwrap());
                for (tag, k) in [("name", "NAME"), ("type", "TYPE"), ("devices", "DEVICE_IDS"), ("active_led_color", "ACTIVE_LED_COLOR"), ("inactive_led_color", "INACTIVE_LED_COLOR"), ("virtual_sunrise_time", "VIRTUAL_SUNRISE_TIME"), ("virtual_sunset_time", "VIRTUAL_SUNSET_TIME"), ("use_virtual_times", "USE_VIRTUAL_TIMES"), ("latitude", "LATITUDE"), ("longitude", "LONGITUDE"), ("address", "ADDRESS")] { put(&mut e, tag, &of(k)) }
                for p in ["morning", "midday", "evening"] { for k in ["brightness", "color_correlated_temperature"] { put(&mut e, &format!("{k}_{p}"), &of(&format!("{k}_{p}").to_uppercase())) } }
                if let Ok(steps) = Element::parse(&of("EVENTS")) { e.children.retain(|c| c.name != "events"); e.children.push(steps) }
                self.records.retain(|r| (r.0, r.1) != (agent, id));
                self.records.push((agent, id, e));
                return format!("<response><status>0</status><id>{id}</id></response>");
            }
            "DELETE_DAYLIGHT_PROGRAM" => { let id = number("PROGRAM_ID"); self.records.retain(|r| (r.0, r.1) != (agent, id)); return "<response><status>0</status></response>".into() }
            "GET_COMMSERVER_EVENTS" => return format!("<response><events>{}</events></response>", all(self)),
            "ADD_COMMSERVER_EVENT" => { let id = new(self, 500_001); self.records.push((agent, id, Element::parse(&format!("<event><id>{id}</id><name>{}</name></event>", esc(&of("name")))).unwrap())) }
            "EDIT_COMMSERVER_EVENT" => for r in self.records.iter_mut().filter(|r| r.0 == agent && r.2.child_text("name") == Some(of("original").as_str())) { put(&mut r.2, "name", &of("name")) },
            "REMOVE_COMMSERVER_EVENT" => self.records.retain(|r| !(r.0 == agent && r.2.child_text("name") == Some(of("name").as_str()))),
            "GET_SETUP" | "GET_STATE" => return all(self),
            // It takes a list without days as none at all, and says nothing.
            "ENABLE_BACKUPS" | "SET_BACKUP_SCHEDULE" => for (k, tag) in [("backups_enabled", "backups_enabled"), ("hour", "hour"), ("minute", "minute"), ("days", "days")] { if !of(k).is_empty() { for r in self.records.iter_mut().filter(|r| r.0 == agent) { put(&mut r.2, tag, &of(k)) } } },
            "SET_DISPLAY_LOGO" | "SET_SHOW_HISTORY" => for r in self.records.iter_mut().filter(|r| r.0 == agent) { let k = &command[4..]; put(&mut r.2, &k.to_lowercase(), &of(k)) },
            _ => {}
        }
        "<success/>".into()
    }
    fn keeps(&mut self, agent: i64, command: &str, of: &dyn Fn(&str) -> String) -> String {
        let set = |e: &mut Element, tag: &str, id: i64| match e.children.iter_mut().find(|c| c.name == tag) { Some(c) => c.text = id.to_string(), None => { for a in e.attrs.iter_mut().filter(|a| a.0 == tag) { a.1 = id.to_string() } } };
        let (tag, xml) = match agent { ANNOUNCE => ("id", "announcement"), PUSH | EMAIL => ("templateid", "TEMPLATE_XML"), MEDIA => ("sceneid", "SCENE_XML"), _ => ("id", "SCREEN_XML") };
        let number = |k: &str| of(k).parse::<i64>().unwrap_or(-1);
        match command {
            "get_announcements" | "GET_TEMPLATE_LIST" | "GET_SCENE_LIST" | "GET_ALL_SCREENS" => format!("<all>{}</all>", self.records.iter().filter(|r| r.0 == agent).map(|r| r.2.to_xml()).collect::<String>()),
            "add_announcement" | "ADD_TEMPLATE" | "ADD_SCENE" | "ADD_SCREEN" => {
                let mut e = Element::parse(of(xml).trim()).unwrap();
                let id = if agent == BUTTONS { e.child_text("id").unwrap().parse().unwrap() } else { self.free(|n| self.records.iter().any(|r| (r.0, r.1) == (agent, n)), 1) };
                set(&mut e, tag, id);
                if agent == MEDIA { for (k, v) in [("AlwaysActive", "False"), ("HasDiscreteVolume", "False"), ("sceneInitialVolume", "0")] { e.children.push(Element { text: v.into(), ..Element::new(k) }) } }
                self.records.push((agent, id, e));
                if agent == PUSH { self.says.push((PUSH, "<template_added/>".into())) }
                match agent { MEDIA => format!("<sceneid>{id}</sceneid>"), PUSH | EMAIL => format!("<templateid>{id}</templateid>"), _ => format!("<success>{id}</success>") }
            }
            "modify_announcement" | "MODIFY_TEMPLATE" | "MODIFY_SCENE" | "EDIT_SCREEN" => {
                let mut new = Element::parse(of(xml).trim()).unwrap();
                let own = |e: &Element| e.child_text(tag).or(e.attr(tag)).and_then(|t| t.trim().parse::<i64>().ok());
                let id = if command == "MODIFY_SCENE" { number("SCENE_ID") } else { own(&new).unwrap_or(-1) };
                set(&mut new, tag, id);
                if let Some(r) = self.records.iter_mut().find(|r| (r.0, r.1) == (agent, id)) {
                    // What it is not sent it keeps.
                    for c in &r.2.children { if !new.children.iter().any(|n| n.name == c.name) { new.children.push(c.clone()) } }
                    r.2 = new;
                }
                if agent == PUSH { self.says.push((PUSH, "<template_modified/>".into())) }
                "<success/>".into()
            }
            "remove_announcement" | "DELETE_TEMPLATE" | "DELETE_SCENE" | "REMOVE_SCREEN" => {
                let id = number(match command { "remove_announcement" => "id", "DELETE_TEMPLATE" => "TEMPLATE_ID", "DELETE_SCENE" => "SCENE_ID", _ => "SCREEN_ID" });
                self.records.retain(|r| (r.0, r.1) != (agent, id));
                if agent != EMAIL { self.forget(agent, id) }
                if agent == PUSH { self.says.push((PUSH, "<template_deleted/>".into())) }
                "<success/>".into()
            }
            "SET_SCENE_DISCRETE" | "SET_INITIAL_VOLUME" | "SET_SCENE_ALWAYS_ACTIVE" => {
                let id = number("SCENE_ID");
                let (k, v) = match command { "SET_SCENE_DISCRETE" => ("HasDiscreteVolume", of("DISCRETE_VALUE")), "SET_INITIAL_VOLUME" => ("sceneInitialVolume", of("INITIAL_SCENE_VOLUME")), _ => ("AlwaysActive", of("ALWAYS_ACTIVE")) };
                if let Some(c) = self.records.iter_mut().find(|r| (r.0, r.1) == (agent, id)).and_then(|r| r.2.children.iter_mut().find(|c| c.name == k)) { c.text = v }
                "<success/>".into()
            }
            _ => "<success/>".into(),
        }
    }
    /// What a room lists of the scenes: first what it stores, then what came since, hidden. The number of a deleted scene
    /// goes when it is asked.
    fn menu(&mut self, room: i64, hidden: bool) -> String {
        let all: Vec<(i64, String)> = self.scenes.iter().map(|s| (s.id, s.values["name"].clone())).collect();
        if !self.menus.iter().any(|m| m.0 == room) { self.menus.push((room, vec![], vec![])) }
        let m = self.menus.iter_mut().find(|m| m.0 == room).unwrap();
        for l in [&mut m.1, &mut m.2] { l.retain(|s| all.iter().any(|a| a.0 == *s)) }
        for a in &all { if !m.1.contains(&a.0) && !m.2.contains(&a.0) { m.2.push(a.0) } }
        format!("<items>{}</items>", (if hidden { &m.2 } else { &m.1 }).iter().map(|s| format!("<item><id>{s}</id><name>{}</name></item>", esc(&all.iter().find(|a| a.0 == *s).unwrap().1))).collect::<String>())
    }
    fn agent(&mut self, to: i64, c: &Element) -> String {
        let value = |v: &Element| match v.child("static") { Some(s) if s.children.is_empty() => s.text.clone(), Some(s) => s.children.iter().map(|x| x.to_xml()).collect(), None if v.children.is_empty() => v.text.clone(), None => v.children.iter().map(|x| x.to_xml()).collect() };
        let said: Vec<(String, String)> = c.iter("param").map(|p| (p.child_text("name").unwrap_or("").to_string(), p.iter("value").next().map(value).unwrap_or_default().trim().to_string())).collect();
        let of = |n: &str| said.iter().find(|s| s.0 == n).map(|s| s.1.clone()).unwrap_or_default();
        let command = c.child_text("command").unwrap_or("").to_string();
        self.calls.push(command.clone());
        if self.deaf.contains(&command.as_str()) { return "<success/>".into() }
        let num = |n: &str| of(n).parse::<i64>().unwrap_or(-1);
        match (to, command.as_str()) {
            (LIGHTING, _) => self.lighting(&command, &of),
            (TIMERS, "GetTimers") => format!("<timers>{}</timers>", self.timers.iter().map(|t| format!("<timer id=\"{}\" name=\"{}\" timeval=\"{}\" repeating=\"{}\" status=\"{}\" expired=\"0\" paused_remaining=\"0\"/>", t.0, esc(&t.1), t.2, i64::from(t.3), i64::from(t.4))).collect::<String>()),
            (TIMERS, "AddTimer") => { let id = self.free(|n| self.timers.iter().any(|t| t.0 == n), 1); self.timers.push((id, of("name"), num("timeval"), of("repeating") == "1", false)); "<success/>".into() }
            (TIMERS, "DeleteTimer") => { let id = num("id"); self.timers.retain(|t| t.0 != id); self.forget(TIMERS, id); "<success/>".into() }
            (MACROS, "GET_MACROS") => format!("<macros>{}</macros>", self.macros.iter().map(|m| format!("<macro><id>{}</id><name>{}</name></macro>", m.0, esc(&m.1))).collect::<String>()),
            (MACROS, "ADD_MACRO") => { let id = self.free(|n| self.macros.iter().any(|m| m.0 == n), 1); self.macros.push((id, of("name"))); "<success/>".into() }
            (MACROS, "DELETE_MACRO") => { let id = num("id"); self.macros.retain(|m| m.0 != id); self.forget(MACROS, id); "<success/>".into() }
            (SCHEDULER, _) => self.schedule(&command, &of),
            (WAKEUP | DAYLIGHT | INTERCOM | SERVICES | BACKUP | SCREENS, _) => self.more(to, &command, &of),
            (ANNOUNCE | PUSH | EMAIL | MEDIA | BUTTONS, _) => self.keeps(to, &command, &of),
            (keypad, "KEYPAD_BUTTON_INFO" | "KEYPAD_BUTTON_COLOR") => {
                // While the lamp follows its connection its colors are not its own.
                if let Some(l) = self.leds.iter_mut().find(|l| (l.0, l.1) == (keypad, num("BUTTON_ID"))) {
                    if !of("LED_BEHAVIOR").is_empty() { l.2 = num("LED_BEHAVIOR") }
                    if (l.2 != 0 || self.unlocked.contains(&(l.0, l.1))) && !self.locked.contains(&(l.0, l.1)) && !of("ON_COLOR").is_empty() { (l.3, l.4) = (of("ON_COLOR"), of("OFF_COLOR")) }
                }
                "<success/>".into()
            }
            (room, "GET_TV_DEVICES" | "GET_MOVIE_DEVICES" | "GET_MUSIC_DEVICES" | "GET_RADIO_DEVICES") => { if !self.asked.contains(&(room, command.clone())) { self.asked.push((room, command)) } "<sources/>".into() }
            (light, "C4TYPE_COMMAND") => {
                match of("ACTION").as_str() {
                    "PRESET_ADD" => { let id = self.free(|n| self.presets.iter().any(|p| p.1 == n), 1000); self.presets.push((light, id, of("PRESET_NAME"), num("PRESET_LEVEL"))); self.points.push(Point { device: light, id: id - 600, ty: 1, name: of("PRESET_NAME"), gives: false, class: "BUTTON_LINK" }) }
                    "PRESET_REMOVE" => { let id = num("PRESET_ID"); self.presets.retain(|p| (p.0, p.1) != (light, id)); self.points.retain(|p| (p.device, p.id) != (light, id - 600)); self.links.retain(|l| (l.2, l.3) != (light, id - 600)) }
                    _ => for p in &mut self.presets { if (p.0, p.1) == (light, num("PRESET_ID")) { p.3 = num("PRESET_LEVEL") } }
                }
                "<success/>".into()
            }
            (room, "GET_DEFAULT_VOLUME_INFO") => match self.volumes.get(&room) { None => "<success/>".into(), Some(v) => format!("<DefaultVolumeInfo><UseDefaultVolumes>{}</UseDefaultVolumes><DefaultAudioVolume>{}</DefaultAudioVolume><DefaultVideoVolume>{}</DefaultVideoVolume><MuteWhenPaused>{}</MuteWhenPaused></DefaultVolumeInfo>", v.0, v.1, v.2, v.3) },
            (room, "SET_DEFAULT_AUDIO_VOLUME" | "SET_DEFAULT_VIDEO_VOLUME" | "SET_USE_DEFAULT_VOLUMES" | "SET_MUTE_WHEN_PAUSED") => {
                let v = self.volumes.entry(room).or_default();
                match command.as_str() { "SET_DEFAULT_AUDIO_VOLUME" => v.1 = num("DEFAULT_VAL"), "SET_DEFAULT_VIDEO_VOLUME" => v.2 = num("DEFAULT_VAL"), "SET_USE_DEFAULT_VOLUMES" => v.0 = of("USE_DEFAULTS") == "1", _ => v.3 = of("ENABLED") == "1" }
                "<success/>".into()
            }
            (room, "GET_LIGHT_DEVICES") if self.lights.is_some() => {
                let rows: String = self.lights_of(room).into_iter().filter(|l| l.1 == (of("hidden") == "1")).map(|l| format!("<source><id>{}</id></source>", l.0)).collect();
                format!("<sources>{rows}</sources>")
            }
            (room, "SET_LIGHT_DEVICE_ORDER") if self.lights.is_some() => {
                let mut l: Vec<(i64, i64, bool)> = Element::parse(&of("DEVICE_DATA_XML")).unwrap().iter("device").map(|d| { let n = |t: &str| d.child_text(t).unwrap().trim().parse::<i64>().unwrap(); (n("order"), n("deviceid"), n("hidden") == 1) }).collect();
                l.sort();
                self.lights.as_mut().unwrap().insert(room, l.into_iter().map(|x| (x.1, x.2)).collect());
                "<success/>".into()
            }
            (room, "GET_LIGHT_SCENES") => self.menu(room, of("hidden") == "1"),
            (room, "SET_LIGHT_SCENE_ORDER") => {
                let mut l: Vec<(i64, i64, bool)> = Element::parse(&of("DEVICE_DATA_XML")).unwrap().iter("device").map(|d| { let n = |t: &str| d.child_text(t).unwrap().trim().parse::<i64>().unwrap(); (n("order"), n("deviceid"), n("hidden") == 1) }).collect();
                l.sort();
                let side = |h: bool| l.iter().filter(|x| x.2 == h).map(|x| x.1).collect::<Vec<_>>();
                self.menus.retain(|m| m.0 != room);
                self.menus.push((room, side(false), side(true)));
                "<success/>".into()
            }
            _ => "<success/>".into(),
        }
    }
    fn points_xml(&self, which: impl Fn(&Point) -> bool) -> String {
        let mut all = self.points.clone();
        // Three for every scene: top, bottom, toggle.
        for s in &self.scenes { for (n, name) in ["Top", "Bottom", "Toggle"].iter().enumerate() { all.push(Point { device: LIGHTING, id: 3 * s.id + 1 + n as i64, ty: 1, name: format!("{} {name}", s.values["name"]), gives: false, class: "BUTTON_LINK" }) } }
        let name = |d: i64, p: i64| all.iter().find(|x| (x.device, x.id) == (d, p)).map(|x| x.name.clone()).unwrap_or_default();
        let mut done: Vec<(i64, i64)> = vec![];
        let mut out = String::from("<bindings>");
        for p in all.iter().filter(|p| which(p)) {
            if done.contains(&(p.device, p.id)) { continue }
            done.push((p.device, p.id));
            let ends: Vec<(i64, i64, &str)> = self.links.iter().filter_map(|l| if p.gives { ((l.0, l.1) == (p.device, p.id)).then_some((l.2, l.3, l.4.as_str())) } else { ((l.2, l.3) == (p.device, p.id)).then_some((l.0, l.1, l.4.as_str())) }).collect();
            let classes: String = all.iter().filter(|x| (x.device, x.id) == (p.device, p.id)).map(|x| format!("<bindingclass><class>{}</class><rank>0</rank><autobind>False</autobind></bindingclass>", x.class)).collect();
            let bound: String = ends.iter().map(|(d, b, c)| format!("<bound><deviceid>{d}</deviceid><bindingid>{b}</bindingid><name>{}</name><boundclasses><boundclass>{c}</boundclass></boundclasses></bound>", esc(&name(*d, *b)))).collect();
            let side = if p.gives { "boundconsumers" } else { "boundprovider" };
            out += &format!("<binding><type>{}</type><name>{}</name><deviceid>{}</deviceid><bindingid>{}</bindingid><provider>{}</provider><isbound>{}</isbound><bindingclasses>{classes}</bindingclasses><{side}>{bound}</{side}></binding>", p.ty, esc(&p.name), p.device, p.id, if p.gives { "True" } else { "False" }, if ends.is_empty() { "False" } else { "True" });
        }
        out + "</bindings>"
    }
    pub fn answer(&mut self, text: &str) -> String {
        let e = Element::parse(text.trim_end_matches('\0')).unwrap();
        let method = e.attr("name").unwrap_or("").to_string();
        // The connection asks this by itself when it was quiet for a while. On a slow computer that comes in the middle of a test.
        if method != "Ping" { self.calls.push(method.clone()) }
        self.telling(|h| h.does(&e, &method), method == "MoveItem")
    }
    /// What comes by itself, while nobody asks for anything.
    fn alone(&mut self) { self.telling(|h| h.later(), false) }
    fn telling<T>(&mut self, does: impl FnOnce(&mut House) -> T, moves: bool) -> T {
        let (items, links) = (self.items.iter().map(|i| (i.id, i.parent, i.name.clone())).collect::<Vec<_>>(), self.links.len());
        let out = does(self);
        if self.tells {
            let was = |id: i64| items.iter().find(|i| i.0 == id);
            let mut told: Vec<(&'static str, i64)> = items.iter().filter(|i| self.at(i.0).is_none()).map(|i| ("OnItemRemoved", i.0)).collect();
            for i in &self.items {
                match was(i.id) { None => told.push(("OnItemAdded", i.id)), Some(w) if w.1 != i.parent => told.push(("OnItemMoved", i.id)), Some(w) if w.2 != i.name => told.push(("OnItemNameChanged", i.id)), _ => {} }
            }
            if moves && told.is_empty() { told.push(("OnItemMoved", 0)) }
            if self.links.len() != links { told.push((if self.links.len() > links { "OnBindingAdded" } else { "OnBindingRemoved" }, 0)) }
            self.notices.extend(told);
        }
        out
    }
    fn does(&mut self, e: &Element, method: &str) -> String {
        let p = |n: &str| e.iter("param").find(|p| p.attr("name") == Some(n));
        let num = |n: &str| p(n).and_then(|p| p.text_content().trim().parse::<i64>().ok()).unwrap_or(-1);
        let txt = |n: &str| p(n).map(|p| p.text_content()).unwrap_or_default();
        let raw = |n: &str| p(n).map(|p| if p.children.is_empty() { p.text.clone() } else { p.children.iter().map(|c| c.to_xml()).collect() }).unwrap_or_default();
        let yes = |n: &str| matches!(txt(n).trim(), "1" | "True" | "true");
        self.later();
        if self.refuse.contains(&method) { return format!("<c4soap name=\"{method}\" result=\"0\"><error>Refused by the test.</error></c4soap>\0") }
        let body = if self.deaf.contains(&method) { "<success/>".to_string() } else { match method {
            "GetItems" => format!("<systemitems>{}</systemitems>", self.items.iter().filter(|i| i.parent == 0).map(|i| self.item_xml(i)).collect::<String>()),
            "GetMultipleItems" => { let ids: Vec<i64> = p("items").into_iter().flat_map(|p| p.iter("item").filter_map(|i| i.text.trim().parse().ok()).collect::<Vec<_>>()).collect(); format!("<items>{}</items>", self.items.iter().filter(|i| ids.contains(&i.id)).map(|i| self.item_xml(i)).collect::<String>()) }
            "GetProxyIDs" => { let ids: Vec<i64> = p("items").into_iter().flat_map(|p| p.iter("item").filter_map(|i| i.text.trim().parse().ok()).collect::<Vec<_>>()).collect(); format!("<ids>{}</ids>", ids.iter().filter(|i| self.at(**i).is_some()).map(|i| format!("<iditem id=\"{i}\" type=\"6\">{}</iditem>", self.items.iter().filter(|k| k.parent == *i && k.ty == 7).map(|k| format!("<proxy name=\"{}\" type=\"7\">{}</proxy>", esc(&k.name), k.id)).collect::<String>())).collect::<String>()) }
            "GetItem" => self.at(num("iditem")).map(|i| self.item_xml(i)).unwrap_or_default(),
            "GetDirectorInfo" => format!("<directorinfo><name>Example</name><uuid>{}</uuid><devId>0</devId></directorinfo>", self.uuid),
            "GetVersionInfo" => format!("<versions><version name=\"Director\" version=\"{}\" buildtype=\"\" builddate=\"\" buildtime=\"\"/>{}</versions>", self.version, if self.media.is_empty() { String::new() } else { format!("<version name=\"MediaManager\" version=\"{}\" buildtype=\"\" builddate=\"\" buildtime=\"\"/>", self.media) }),
            "GetVariables" => format!("<variables>{}</variables>", self.variables.iter().map(|v| format!("<variable deviceid=\"100001\" variableid=\"{}\" name=\"{}\" type=\"{}\" readonly=\"0\" hidden=\"0\" description=\"{}\">{}</variable>", v.0, esc(&v.1), v.2, esc(&v.4), esc(&v.3))).collect::<String>()),
            "AddVariable" => { let id = self.free(|n| self.variables.iter().any(|v| v.0 == n), 1); self.variables.push((id, txt("name"), num("type"), txt("value"), txt("description"))); id.to_string() }
            "RemoveVariable" => { let id = num("idvariable"); self.variables.retain(|v| v.0 != id); "<success/>".into() }
            "RenameVariable" | "ModifyVariable" => {
                let (id, name, value, about) = (num("idvariable"), txt("name"), p("value").map(|_| txt("value")), p("description").map(|_| txt("description")));
                if let Some(v) = self.variables.iter_mut().find(|v| v.0 == id) { if method == "RenameVariable" { v.1 = name } if let Some(t) = value { v.3 = t } if let Some(t) = about.filter(|t| !t.is_empty()) { v.4 = t } }
                "<success/>".into()
            }
            "GetAllCodeItems" => format!("<codeitems>{}</codeitems>", self.events.iter().map(|e| format!("<event><deviceid>{}</deviceid><eventid>{}</eventid>{}</event>", e.device, e.event, Self::event_xml(e))).collect::<String>()),
            "GetCodeItems" => format!("<codeitems>{}</codeitems>", self.events.iter().filter(|e| e.device >= 100_000 || self.at(e.device).is_some()).find(|e| (e.device, e.event) == (num("iddevice"), num("idevent"))).map(Self::event_xml).unwrap_or_default()),
            "AddCodeItem" | "AddCodeItemToExpression" => {
                fn list(l: &mut Vec<Line>, of: i64) -> Option<&mut Line> { for x in l { if x.id == of { return Some(x) } if let Some(y) = list(&mut x.steps, of) { return Some(y) } } None }
                self.next_line += 1;
                let new = Line { id: self.next_line, device: num("idcmdconddevice"), kind: num("type"), display: txt("displayname"), xml: raw("cmdcond"), creator: num("idcreator").max(0), ..Line::default() };
                let id = new.id;
                let ev = self.event(num("iddevice"), num("idevent"));
                if method == "AddCodeItemToExpression" { list(&mut ev.steps, num("idexpressioncodeitem")).unwrap().expr.push(new) } else {
                    let (up, before) = (num("idparentcodeitem"), num("idbeforecodeitem"));
                    let l = if up > 0 { &mut list(&mut ev.steps, up).unwrap().steps } else { &mut ev.steps };
                    let at = l.iter().position(|x| x.id == before).unwrap_or(l.len());
                    l.insert(at, new);
                }
                id.to_string()
            }
            "UpdateCodeItemCommand" | "RemoveCodeItem" | "EnableCodeItem" | "MoveCodeItem" => {
                fn each(l: &mut [Line], f: &mut dyn FnMut(&mut Line)) { for x in l { f(x); each(&mut x.expr, f); each(&mut x.steps, f) } }
                fn take(l: &mut Vec<Line>, id: i64) -> Option<Line> { if let Some(i) = l.iter().position(|x| x.id == id) { return Some(l.remove(i)) } l.iter_mut().find_map(|x| take(&mut x.steps, id)) }
                fn under(l: &mut Vec<Line>, id: i64) -> Option<&mut Vec<Line>> { if id <= 0 { return Some(l) } for x in l { if x.id == id { return Some(&mut x.steps) } if let Some(y) = under(&mut x.steps, id) { return Some(y) } } None }
                let (id, to, display, xml, on) = (num("idcodeitem"), num("idcodeitemdevice"), txt("display"), raw("cmdcond"), !matches!(txt("enable").trim(), "0" | "False" | "false"));
                let (up, before) = (num("idnewparentcodeitem"), num("idbeforecodeitem"));
                let ev = self.event(num("iddevice"), num("idevent"));
                match method {
                    "UpdateCodeItemCommand" => each(&mut ev.steps, &mut |l| if l.id == id { (l.device, l.display, l.xml) = (to, display.clone(), xml.clone()) }),
                    "EnableCodeItem" if id == 0 => ev.off = !on,
                    "EnableCodeItem" => each(&mut ev.steps, &mut |l| if l.id == id { l.off = !on }),
                    "MoveCodeItem" => { let one = take(&mut ev.steps, id).unwrap(); let l = under(&mut ev.steps, up).unwrap(); let at = l.iter().position(|x| x.id == before).unwrap_or(l.len()); l.insert(at, one) }
                    // One of several conditions: the word before it goes too, and an Else. A line that still has them stays.
                    _ if !untest(&mut ev.steps, id) => cut(&mut ev.steps, &|l| l.id == id && l.expr.is_empty()),
                    _ => {}
                }
                "<success/>".into()
            }
            "GetBindings" => self.points_xml(|_| true),
            "GetBindingsByDevice" => { let d = num("iddevice"); self.points_xml(|x| x.device == d) }
            "GetBindingsByType" => { let (t, gives) = (num("type"), yes("isprovider")); self.points_xml(|x| x.ty == t && x.gives == gives) }
            "GetBindingsByClass" => { let (c, gives) = (txt("class"), yes("isprovider")); self.points_xml(|x| x.class == c.trim() && x.gives == gives) }
            // An input takes one connection. A second one changes nothing, and nobody says so.
            "AddBinding" => { let l: Link = (num("idproviderdevice"), num("idproviderbinding"), num("idconsumerdevice"), num("idconsumerbinding"), txt("class").trim().to_string()); if (l.2 == LIGHTING || !self.links.iter().any(|x| (x.2, x.3) == (l.2, l.3))) && !self.links.contains(&l) {
                // The lamp of a button follows what it is joined to from then on, and keeps doing so when that is taken away.
                if l.4 == "BUTTON_LINK" { for (d, b) in [(l.0, l.1), (l.2, l.3)] { if let Some(x) = self.leds.iter_mut().find(|x| x.0 == d && x.1 == (b - 300).div_euclid(3)) { (x.2, x.3, x.4) = (0, "0000ff".into(), "000000".into()); self.unlocked.retain(|u| *u != (x.0, x.1)); if self.locks { self.locked.push((x.0, x.1)) } } } }
                self.links.push(l)
            } "<success/>".into() }
            "RemoveBinding" => { let (d, b) = (num("idconsumerdevice"), num("idconsumerbinding")); self.links.retain(|l| (l.2, l.3) != (d, b)); "<success/>".into() }
            "GetNetworkBindings" | "GetNetworkBindingsByDevice" => "<networkbindings/>".into(),
            "AddItem" => { let ty = num("type"); self.add(num("idparent"), ty, &txt("name"), if ty == 8 { "roomdevice.c4i" } else { "" }).to_string() }
            "AddDevice" => { let (d, x) = self.device(num("idparent"), &txt("name"), &txt("c4i_name")); format!("<devices><protocol>{d}</protocol><proxy>{x}</proxy></devices>") }
            "EditItemName" => { let (id, n) = (num("iditem"), txt("name")); if let Some(i) = self.items.iter_mut().find(|i| i.id == id) { i.name = n } "<success/>".into() }
            "MoveItem" => { let id = num("iditem"); if let Some(at) = self.items.iter().position(|i| i.id == id) { let mut m = self.items.remove(at); m.parent = num("idparent"); let to = self.items.iter().position(|i| i.id == num("idbeforeitem")).unwrap_or(self.items.len()); self.items.insert(to, m); } "<success/>".into() }
            "RemoveItem" => {
                let mut gone = vec![num("iditem")];
                while let Some(g) = gone.pop() {
                    gone.extend(self.items.iter().filter(|i| i.parent == g).map(|i| i.id));
                    let room = self.at(g).is_some_and(|i| i.ty == 8);
                    self.items.retain(|i| i.id != g);
                    self.points.retain(|p| p.device != g);
                    self.links.retain(|l| l.0 != g && l.2 != g);
                    for s in &mut self.scenes { s.lights.retain(|l| l.0 != g) }
                    self.menus.retain(|m| m.0 != g);
                    if !room { self.soon.push((4, Soon::DropLines(g))) }
                }
                "<success/>".into()
            }
            "SendToDevice" => { let c = p("data").and_then(|d| d.iter("devicecommand").next().cloned()).or_else(|| Element::parse(&txt("data")).ok()).unwrap(); self.agent(num("iddevice"), &c) }
            "Upload" => self.file(),
            "Download" => { let x = p("project").and_then(|p| p.iter("currentstate").next().cloned()).unwrap(); self.load(&x); "<success/>".into() }
            "New" => { self.becomes(House::bare("New Project")); "<success/>".into() }
            "GetZipcode" => self.zipcode.clone(),
            "SetZipcode" => { self.zipcode = txt("zipcode"); "<success/>".into() }
            _ => "<success/>".into(),
        } };
        format!("<c4soap name=\"{method}\" result=\"1\">{body}</c4soap>\0")
    }
}

fn cert() -> (X509, PKey<openssl::pkey::Private>) {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut n = X509NameBuilder::new().unwrap();
    n.append_entry_by_text("CN", "example").unwrap();
    let n = n.build();
    let mut b = X509::builder().unwrap();
    b.set_version(2).unwrap();
    b.set_subject_name(&n).unwrap();
    b.set_issuer_name(&n).unwrap();
    b.set_pubkey(&key).unwrap();
    b.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
    b.set_not_after(&Asn1Time::days_from_now(2).unwrap()).unwrap();
    b.sign(&key, MessageDigest::sha256()).unwrap();
    (b.build(), key)
}
pub struct Bench { pub ctx: Ctx, pub house: Arc<Mutex<House>>, pub dir: tempfile::TempDir }
/// A wait that is over is called "timed out" on Windows, and the encryption takes that for a broken line (elsewhere it says
/// "nothing yet"): the stand-in then hung up in the middle of a change.
struct Door(std::net::TcpStream);
impl std::io::Read for Door {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> { self.0.read(buf).map_err(|e| if e.kind() == std::io::ErrorKind::TimedOut { std::io::ErrorKind::WouldBlock.into() } else { e }) }
}
impl std::io::Write for Door {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> { self.0.write(buf) }
    fn flush(&mut self) -> std::io::Result<()> { self.0.flush() }
}
impl Bench {
    pub fn new(house: House) -> Bench {
        let (c, k) = cert();
        let mut b = ssl::SslAcceptor::mozilla_intermediate(ssl::SslMethod::tls_server()).unwrap();
        b.set_certificate(&c).unwrap();
        b.set_private_key(&k).unwrap();
        let tls = b.build();
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        let house = Arc::new(Mutex::new(House { uuid: format!("example-{port}"), ..house }));
        let shared = house.clone();
        std::thread::spawn(move || for tcp in door.incoming().flatten() {
            let (house, Ok(mut s)) = (shared.clone(), tls.accept(Door(tcp))) else { continue };
            std::thread::spawn(move || {
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                // Time goes on also while nobody asks: one that tells of its changes does so then too.
                if house.lock().unwrap().tells { s.get_ref().0.set_read_timeout(Some(std::time::Duration::from_millis(100))).unwrap() }
                loop {
                    let quiet = match s.read(&mut buf) {
                        Ok(n @ 1..) => { frames.push(&buf[..n]); false }
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => true,
                        _ => return,
                    };
                    let mut alone = quiet;
                    while let Some(f) = if std::mem::take(&mut alone) { Some(vec![]) } else { frames.next_frame() } {
                        if !f.is_empty() && house.lock().unwrap().cuts.is_some_and(|c| String::from_utf8_lossy(&f).contains(c)) { return }
                        if !f.is_empty() && house.lock().unwrap().mute.is_some_and(|c| String::from_utf8_lossy(&f).contains(c)) { continue }
                        let (a, says, notices) = { let mut h = house.lock().unwrap(); let a = if f.is_empty() { h.alone(); String::new() } else { h.answer(&String::from_utf8_lossy(&f)) }; (a, std::mem::take(&mut h.says), std::mem::take(&mut h.notices)) };
                        if s.write_all(a.as_bytes()).is_err() { return }
                        for (name, id) in notices {
                            // A new name is in the notice, as the real one has it.
                            let called = house.lock().unwrap().at(id).filter(|_| name == "OnItemNameChanged").map(|i| format!("<param name=\"name\" type=\"string\">{}</param>", esc(&i.name))).unwrap_or_default();
                            let _ = s.write_all(format!("<c4soap async=\"1\" name=\"{name}\" result=\"0\"><param name=\"iditem\" type=\"number\">{id}</param>{called}</c4soap>\0").as_bytes());
                        }
                        // Some agents say what they did a moment after their answer.
                        for (agent, t) in says { let _ = s.write_all(format!("<c4soap name=\"OnDataToUI\" async=\"1\"><param name=\"iddevice\" type=\"number\">{agent}</param><param name=\"data\" type=\"string\">{t}</param></c4soap>\0").as_bytes()); }
                    }
                }
            });
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("c.pem"), c.to_pem().unwrap()).unwrap();
        std::fs::write(dir.path().join("k.pem"), k.private_key_to_pem_pkcs8().unwrap()).unwrap();
        let identity = Identity::new(dir.path().join("c.pem"), dir.path().join("k.pem"));
        let ctx = Ctx::new(CtxConfig { target: Some(Target { host: "127.0.0.1".into(), port, identity: identity.clone() }), default_identity: Some(identity), data_dir: dir.path().join("data"), ..CtxConfig::default() });
        Bench { ctx, house, dir }
    }
    pub fn whole(&self) -> Vec<String> { self.house.lock().unwrap().whole() }
}
/// What is in one list and not in the other, for a test that says what is wrong.
pub fn differs(before: &[String], now: &[String]) -> Vec<String> {
    let less = |a: &[String], b: &[String], sign: &str| { let mut b = b.to_vec(); a.iter().filter(|x| match b.iter().position(|y| y == *x) { Some(i) => { b.remove(i); false } None => true }).map(|x| format!("{sign} {x}")).collect::<Vec<_>>() };
    [less(before, now, "LOST"), less(now, before, "NEW")].concat()
}
