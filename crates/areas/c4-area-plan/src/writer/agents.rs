//! What the agents of a house hold beside its scenes and its schedule: timers, macros, messages, announcements,
//! buttons of one's own, the wake-up of a room, and rooms that play together.
//!
//! The records are the ones a controller keeps itself (read out of 4.3.0 after adding each by clicking). An agent that
//! is not there from the start comes into the project only when the plan has something for it.

use super::*;
use c4_area_programming::planned::Lists;

pub(crate) const TIMER: &str = "control4_agent_timer.c4i";
pub(crate) const MACROS: &str = "control4_agent_macros.c4i";
pub(crate) const ANNOUNCE: &str = "control4_agent_announcements.c4i";
pub(crate) const PUSH: &str = "control4_agent_notification.c4i";
pub(crate) const EMAIL: &str = "control4_agent_emailnotification.c4i";
pub(crate) const BUTTONS: &str = "control4_agent_custombuttons.c4i";
pub(crate) const WAKE: &str = "control4_agent_wakeup_goodnight.c4i";
pub(crate) const MUSIC: &str = "control4_agent_audioscenes.c4i";

/// Agents that come with the first entry, and what people call them.
const COME: [(&str, &str); 6] = [(TIMER, "Timer"), (MACROS, "Macros"), (ANNOUNCE, "Announcements"), (BUTTONS, "Custom Buttons"), (WAKE, "Wake/Sleep"), (MUSIC, "Media Scenes")];

/// What a script can start with: the word, the agent, and what can be said of it with the number its events are counted from. Without a word the first is meant.
pub(crate) type Starts = (&'static str, &'static str, &'static [(&'static str, i64)]);
pub(crate) const STARTS: [Starts; 6] = [
    ("timer", TIMER, &[("runs out", 100_000), ("starts", 200_000), ("stops", 300_000), ("is reset", 400_000), ("is paused", 500_000), ("goes on", 600_000)]),
    ("macro", MACROS, &[("runs", 0)]),
    ("announcement", ANNOUNCE, &[("starts", 0), ("ends", 50_000)]),
    ("media scene", MUSIC, &[("starts", 1000), ("stops", 2000)]),
    ("wake up", WAKE, &[("wakes", 0), ("falls asleep", 10_000)]),
    ("button", BUTTONS, &[("pressed", 0), ("released", 1)]),
];
/// What a step can do with a timer, and the editor's key for it. The first counts from the full time in any state.
pub(crate) const TIMER_TO: [(&str, &str); 6] = [("restart", "timer.RestartTimer"), ("start", "timer.StartTimer"), ("stop", "timer.StopTimer"), ("pause", "timer.PauseTimer"), ("resume", "timer.ResumeTimer"), ("reset", "timer.ResetTimer")];
/// What a message to the phones is about and how much it matters, with Control4's own numbers.
const ABOUT: [(&str, i64); 5] = [("security", 2), ("lighting", 1), ("music", 8), ("comfort", 9), ("doorbell", 10)];
const LEVEL: [(&str, i64); 3] = [("alert", 3), ("alarm", 2), ("info", 4)];

/// The entries of the agents: agent, name, number.
#[derive(Default)]
pub(super) struct Held(Vec<(&'static str, String, i64)>);
impl Held {
    fn of(&self, agent: &str) -> Vec<(i64, String)> { self.0.iter().filter(|h| h.0 == agent).map(|h| (h.2, h.1.clone())).collect() }
    /// By its name. A button is `screen/button` or `room/screen/button`.
    fn find(&self, agent: &str, name: &str) -> Vec<(i64, &str)> {
        let (want, end) = (name.trim().to_lowercase(), format!("/{}", name.trim().to_lowercase()));
        let named: Vec<_> = self.0.iter().filter(|h| h.0 == agent).collect();
        let same: Vec<_> = named.iter().filter(|h| h.1.to_lowercase() == want).collect();
        let hit = if same.is_empty() && agent == BUTTONS { named.iter().filter(|h| h.1.to_lowercase().ends_with(&end)).collect() } else { same };
        hit.into_iter().map(|h| (h.2, h.1.as_str())).collect()
    }
}

/// How long it is, in thousandths of a second: `hours`, `minutes` and `seconds` together.
pub(crate) fn millis(v: &Value) -> i64 { [("hours", 3600.0), ("minutes", 60.0), ("seconds", 1.0)].iter().map(|(k, n)| (1000.0 * n * v[*k].as_f64().unwrap_or(0.0)).round() as i64).sum() }
fn one_of<'t, T: Copy>(table: &'t [(&'t str, T)], word: &str) -> Option<T> { table.iter().find(|x| x.0 == word).map(|x| x.1) }
fn said<T>(table: &[(&str, T)]) -> String { table.iter().map(|x| x.0).collect::<Vec<_>>().join(", ") }
fn mark(name: &str, a: &[(&str, &str)]) -> Element { attrs(Element::new(name), a) }
fn is_address(a: &str) -> bool { a.trim().split_once('@').is_some_and(|(n, d)| !n.is_empty() && d.contains('.') && !d.starts_with('.') && !d.ends_with('.') && !d.contains(['@', ' '])) }

impl Writer<'_> {
    pub(super) fn agents_hold(&mut self, p: &Value) {
        self.timers(p);
        self.macros(p);
        self.messages(p);
        self.announcements(p);
        self.button_screens(p);
        self.wake_ups(p);
        self.media_scenes(p);
    }

    fn hold(&mut self, agent: &'static str, what: &str, name: &str, id: i64) {
        if name.trim().is_empty() { self.no(format!("A {what} needs a name")) }
        // Phone and email messages are sent by the same step.
        let alike = |a: &str| a == agent || [PUSH, EMAIL].contains(&a) && [PUSH, EMAIL].contains(&agent);
        if self.held.0.iter().any(|h| alike(h.0) && h.1.eq_ignore_ascii_case(name)) { self.no(format!("Two {what}s are called \"{name}\"")) }
        self.held.0.push((agent, name.into(), id));
    }
    /// The agent with what it holds. It comes into the house if it is not there yet.
    fn keep(&mut self, agent: &'static str, state: Element) {
        let n = match self.agents.get(agent) {
            Some(n) => *n,
            None => {
                let name = COME.iter().find(|a| a.0 == agent).map_or(agent, |a| a.1);
                let n = self.item(0, name, 9, agent, Some("devices_sm\\c4.gif".into()), Some("devices_lg\\c4.gif".into()), 0);
                self.agents.insert(agent.into(), n);
                n
            }
        };
        self.items[n].state = state.to_xml();
    }
    /// What an entry does when its time has come, written right beside it.
    fn starts(&mut self, when: Value, entry: &Value, room: &str) {
        if !entry["do"].is_null() { self.scripts.push(json!({ "when": when, "do": entry["do"], "room": if room.is_empty() { Value::Null } else { room.into() } })) }
    }
    /// "${Guests} are here": the number of a variable takes the place of its name.
    fn filled(&mut self, text: &str) -> String {
        let (mut out, mut rest) = (String::new(), text);
        while let Some((before, (name, after))) = rest.split_once("${").and_then(|(a, b)| Some((a, b.split_once('}')?))) {
            let id = self.var(name.trim()).0;
            out.push_str(&format!("{before}${{{VARIABLES}::{id}}}"));
            rest = after;
        }
        out + rest
    }
    /// `["Kitchen", "Hall"]`, `{ "Kitchen": 40, "Hall": null }` or `"all"`: the number of each room, and how loud.
    fn rooms_with(&mut self, v: &Value, about: &str) -> Vec<(String, Option<i64>)> {
        let all: Vec<(String, Value)> = match v {
            Value::Null => vec![],
            Value::Array(a) => a.iter().map(|r| (say(r), Value::Null)).collect(),
            Value::Object(_) => pairs(v).map(|(k, v)| (k.clone(), v.clone())).collect(),
            v if say(v).eq_ignore_ascii_case("all") => self.things.iter().filter(|t| t.place && t.driver.is_empty() && self.items[t.item].kind == 8).map(|t| (t.full.clone(), Value::Null)).collect(),
            v => vec![(say(v), Value::Null)],
        };
        let mut out = vec![];
        for (room, loud) in all {
            let Some(r) = self.find(&room, None, true) else { continue };
            let volume = say(&loud).trim_end_matches('%').parse::<i64>().ok();
            if !loud.is_null() && !volume.is_some_and(|v| (0..=100).contains(&v)) { self.no(format!("{about}: how loud in {room}? A volume goes from 0 to 100")) }
            out.push((self.things[r].parts[0].clone(), volume));
        }
        out
    }

    // ---------------------------------------------------------------- the lists

    fn timers(&mut self, p: &Value) {
        let all = list(&p["timers"]);
        if all.is_empty() { return }
        let mut x = row("timers", &[("lastid", &all.len().to_string()), ("version", "3")]);
        for (n, t) in all.iter().enumerate() {
            let (id, name, ms) = (n as i64 + 1, st(t, "name"), millis(t));
            self.hold(TIMER, "timer", &name, id);
            if !(1000..=2_000_000_000).contains(&ms) { self.no(format!("Timer {name}: how long does it run? For example \"minutes\": 5")) }
            let again = if t["repeats"].as_bool().unwrap_or(false) { "1" } else { "0" };
            x.children.push(mark("timer", &[("name", &name), ("id", &id.to_string()), ("timeval", &ms.to_string()), ("repeating", again), ("status", "0"), ("paused_remaining", "0"), ("expired", "0")]));
            self.starts(json!({ "timer": name }), t, "");
        }
        self.keep(TIMER, x);
    }

    fn macros(&mut self, p: &Value) {
        let all = list(&p["macros"]);
        if all.is_empty() { return }
        let mut rows = vec![];
        for (n, m) in all.iter().enumerate() {
            let (id, name) = (n as i64 + 1, st(m, "name"));
            self.hold(MACROS, "macro", &name, id);
            rows.push(row("macro", &[("id", &id.to_string()), ("name", &name)]));
            self.starts(json!({ "macro": name }), m, "");
        }
        // The number of a macro is the number of its event.
        self.keep(MACROS, all_in("agent_macro", vec![el("last_event_id", all.len()), super::all("macros", rows)]));
    }

    /// To the phones, or as an email when `to` is an address.
    fn messages(&mut self, p: &Value) {
        let (mut push, mut mail) = (vec![], vec![]);
        for m in list(&p["messages"]) {
            let (name, to) = (st(m, "name"), or(m, "to", "phones"));
            let (subject, text) = (self.filled(&st(m, "subject")), self.filled(&st(m, "text")));
            if subject.is_empty() && text.is_empty() { self.no(format!("Message {name}: what does it say? Give it a \"subject\" and a \"text\"")) }
            if matches!(to.to_lowercase().as_str(), "phones" | "phone") {
                // The first one a controller gives out is 2.
                let id = push.len() as i64 + 2;
                self.hold(PUSH, "message", &name, id);
                let mut pick = |k: &str, table: &[(&str, i64)]| { let w = or(m, k, table[0].0); one_of(table, &w.to_lowercase()).unwrap_or_else(|| { self.no(format!("Message {name}: \"{k}\" is one of {}, not \"{w}\"", said(table))); 0 }).to_string() };
                let (about, level) = (pick("about", &ABOUT), pick("level", &LEVEL));
                let mut t = row("template", &[("templateid", &id.to_string()), ("name", &name), ("category", &about), ("severity", &level), ("subject", &subject), ("message", &text), ("timestamp", "1")]);
                t.children.push(Element::new("attachments"));
                push.push(t);
            } else if to.split([',', ';']).all(is_address) {
                let id = mail.len() as i64 + 1;
                self.hold(EMAIL, "message", &name, id);
                let mut t = row("template", &[("templateid", &id.to_string()), ("name", &name)]);
                t.children.push(row("email", &[("to", &to.split([',', ';']).map(str::trim).collect::<Vec<_>>().join(",")), ("subject", &subject), ("body", &text), ("timestamp", "1")]));
                mail.push(t);
            } else { self.no(format!("Message {name}: \"to\" is \"phones\" or an email address, not \"{to}\"")) }
        }
        if !push.is_empty() { self.todo("phones", ""); }
        if !push.is_empty() { self.keep(PUSH, all_in("notification_data", vec![Element::new("categories"), Element::new("severities"), el("current_id", push.len() + 1), super::all("templates", push)])) }
        if !mail.is_empty() { self.keep(EMAIL, all_in("emailnotification", vec![el("current_id", mail.len()), super::all("templates", mail)])) }
    }

    fn announcements(&mut self, p: &Value) {
        let all = list(&p["announcements"]);
        if all.is_empty() { return }
        // Every screen of the house: the part the agent goes by, its room, and whether it is a picture on a TV.
        let screens: Vec<(usize, String, String, bool)> = (0..self.things.len()).filter(|&n| !self.things[n].place).filter_map(|n| {
            let (part, tv) = c4_area_agents::announcements::shows(&self.things[n].driver)?;
            let k = self.things[n].kinds.iter().skip(1).position(|k| k.starts_with(part))? + 1;
            let room = self.names.get(&self.things[n].room.to_lowercase())?.iter().find(|&&r| self.things[r].place)?;
            Some((n, self.things[n].parts[k].clone(), self.things[*room].parts[0].clone(), tv))
        }).collect();
        let mut rows = vec![];
        for (n, a) in all.iter().enumerate() {
            let (id, name, says, sound, picture) = (n as i64 + 1, st(a, "name"), st(a, "says"), st(a, "sound"), st(a, "picture"));
            let shows = !says.is_empty() || !picture.is_empty();
            let me = format!("Announcement {name}");
            self.hold(ANNOUNCE, "announcement", &name, id);
            if !shows && sound.is_empty() { self.no(format!("{me}: what does it show (\"says\") or play (\"sound\")?")) }
            // A text, or the value of one variable: the agent has no way to put one into the other.
            let shown = says.trim().strip_prefix("${").and_then(|t| t.strip_suffix('}')).filter(|t| !t.contains('}')).map(str::trim);
            if shown.is_none() && says.contains("${") { self.no(format!("{me}: it shows a text or the value of one variable, not both")) }
            let var = shown.map(|v| (self.var(v).0, v.to_string()));
            let stream = sound.starts_with("http://") || sound.starts_with("https://");
            if !sound.is_empty() && !stream { self.todo("sound", &sound) }
            if !picture.is_empty() { self.todo("sound", &picture) }
            let rooms = self.rooms_with(&a["rooms"], &me);
            if !sound.is_empty() && rooms.is_empty() && a["rooms"].is_null() && a["speakers"].is_null() { self.no(format!("{me}: in which \"rooms\" is {sound} heard?")) }
            // On the screens the plan names, or on every one of the house.
            let on: Vec<&(usize, String, String, bool)> = match &a["screens"] {
                Value::Null if !shows => vec![],
                Value::Null => screens.iter().collect(),
                v => {
                    let names = match v { Value::Array(v) => v.iter().map(say).collect(), v => vec![say(v)] };
                    let mut on = vec![];
                    for s in names {
                        let Some(d) = self.device(&s, None) else { continue };
                        match screens.iter().find(|x| x.0 == d) { Some(x) => on.push(x), None => self.no(format!("{me}: {s} cannot show it")) }
                    }
                    on
                }
            };
            if shows && screens.is_empty() && a["screens"].is_null() { self.no(format!("{me}: no device of this house has a screen that can show it")) }
            // Touch screens play the sound themselves, each as loud as it says.
            let mut speakers = vec![];
            for (s, loud) in match &a["speakers"] { Value::Array(v) => v.iter().map(|s| (say(s), Value::Null)).collect(), v => pairs(v).map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>() } {
                let Some(d) = self.device(&s, None) else { continue };
                let volume = say(&loud).trim_end_matches('%').parse::<i64>().ok();
                if !loud.is_null() && !volume.is_some_and(|v| (0..=100).contains(&v)) { self.no(format!("{me}: how loud on {s}? A volume goes from 0 to 100")) }
                match screens.iter().find(|x| x.0 == d && !x.3) { Some(x) => speakers.push(mark("touchscreen", &[("id", &x.1), ("room_id", &x.2), ("volume", &volume.unwrap_or(-1).to_string())])), None => self.no(format!("{me}: {s} is not a touch screen that can play it")) }
            }
            let long = if a["stays"] == true { 0 } else { match millis(a) { 0 => 30_000, ms => ms } };
            let after = |k: &str, other: i64| a[k].as_f64().map_or(other, |s| (1000.0 * s).round() as i64).to_string();
            for (_, k) in crate::inside::ORDERLY { if !a[k].is_null() && !a[k].is_i64() { self.no(format!("{me}: \"{k}\" is a whole number")) } }
            let order: Vec<String> = crate::inside::ORDERLY.iter().map(|(_, k)| a[*k].as_i64().unwrap_or(0).to_string()).collect();
            let mut x = mark("announcement", &[("id", &id.to_string()), ("name", &name), ("priority", &order[0]), ("targettime", &order[1]), ("playafter", &order[2]), ("killafter", &order[3]), ("dynamic", "false"), ("advanced", if stream { "false" } else { "true" })]);
            let (var_id, var_name) = var.clone().unwrap_or(("0".into(), String::new()));
            x.children = vec![
                mark("audio", &[("isurl", if stream { "true" } else { "false" }), ("file", &sound), ("delay", &after("sound after", 500)), ("delayStop", &after("sound ends after", 0))]),
                mark("video", &[("file", &picture), ("text", if var.is_some() { "" } else { &says }), ("delay", &after("shows after", 0)), ("timeout", &long.to_string()), ("displayID", if var.is_some() { VARIABLES } else { "0" }), ("variableID", &var_id), ("variableName", &var_name), ("OKButton", if a["ok button"] == false { "false" } else { "true" })]),
                super::all("rooms", rooms.iter().map(|(r, v)| mark("room", &[("id", r), ("volume", &v.unwrap_or(-1).to_string())])).collect()),
                super::all("navigators", on.iter().map(|s| mark("navigator", &[("id", &s.1), ("room_id", &s.2), ("onscreen", if s.3 { "true" } else { "false" })])).collect()),
                super::all("touchscreens", speakers),
            ];
            rows.push(x);
            self.starts(json!({ "announcement": name }), a, "");
        }
        self.keep(ANNOUNCE, all_in("announcements", rows));
    }

    /// Screens of up to six buttons, in one room or in every room. Button n is room * 1000 + screen * 100 + 2n: its number is the number of its event, so no two may be the same.
    fn button_screens(&mut self, p: &Value) {
        let all = list(&p["button screens"]);
        if all.is_empty() { return }
        let (mut rows, mut used, mut numbers) = (vec![], HashSet::new(), HashSet::new());
        for s in all {
            let (name, room) = (st(s, "name"), st(s, "room"));
            let me = if room.is_empty() { name.clone() } else { format!("{room}/{name}") };
            let at = if room.is_empty() { 0 } else { match self.find(&room, None, true) { Some(r) => num(&self.things[r].parts[0]), None => continue } };
            let buttons = list(&s["buttons"]);
            if name.is_empty() { self.no("A button screen needs a name".into()) }
            // A screen nobody has filled yet is one all the same, when the plan says so.
            if buttons.len() > 6 || buttons.is_empty() && !s["buttons"].is_array() { self.no(format!("Button screen {me}: it has {} buttons, and a screen takes one to six", buttons.len())) }
            let number = |screen: u64, n: usize| 1000 * at + 100 * screen + 2 * (n as u64 + 1);
            let id = (1..).find(|i| !used.contains(i) && (0..6).all(|n| !numbers.contains(&number(*i, n)))).expect("there is always one more");
            used.insert(id);
            let (mut own, mut next) = (vec![], 0);
            for b in buttons.iter().take(6) {
                // The places from the top down are 1 to 6, and one can stay empty.
                let n = if b["place"].is_null() { next } else { b["place"].as_u64().unwrap_or(0).wrapping_sub(1) as usize };
                next = n.wrapping_add(1);
                let (called, event) = (st(b, "name"), if n < 6 { number(id, n) } else { 0 });
                if n > 5 { self.no(format!("Button screen {me}: the \"place\" of {called} is a number from 1 to 6")); continue }
                if numbers.contains(&event) { self.no(format!("Button screen {me}: two buttons are in place {}", n + 1)); continue }
                numbers.insert(event);
                self.hold(BUTTONS, "button", &format!("{me}/{called}"), event as i64);
                own.push(row("button", &[("id", &event.to_string()), ("name", &called), ("title", &format!("button{}", n + 1))]));
                self.starts(json!({ "button": called, "on": me }), b, &room);
            }
            let mut x = attrs(row("screen", &[("id", &id.to_string()), ("name", &name)]), &[("roomid", &at.to_string())]);
            x.children.push(super::all("buttons", own));
            rows.push(x);
        }
        self.keep(BUTTONS, all_in("screens", rows));
    }

    /// `{"room", "at": "06:45", "days", "lights", "minutes", "shades", "sleep after", "on"}`. What the house starts with, and what people set on their screen, are two records.
    fn wake_ups(&mut self, p: &Value) {
        let all = list(&p["wake ups"]);
        if all.is_empty() { return }
        let (mut scenes, mut now, mut on_all) = (vec![], vec![], vec![]);
        let yes = |b: bool| if b { "true" } else { "false" };
        for (n, w) in all.iter().enumerate() {
            let (id, room) = ((n + 1).to_string(), st(w, "room"));
            let me = format!("Wake-up {room}");
            let Some(r) = self.find(&room, None, true) else { continue };
            let place = self.things[r].parts[0].clone();
            self.hold(WAKE, "wake-up", &room, n as i64 + 1);
            let at = or(w, "at", "07:00");
            let clock = at.split_once(':').and_then(|(h, m)| Some((h.trim().parse::<u32>().ok().filter(|h| *h < 24)?, m.trim().parse::<u32>().ok().filter(|m| *m < 60)?)));
            let Some((hour, min)) = clock else { self.no(format!("{me}: \"{at}\" is not a time like 06:45")); continue };
            let (hour, min) = (hour.to_string(), min.to_string());
            let days = match self.days(&w["days"], &me) { d if d.len() == 7 => "all".to_string(), mut d => { d.sort_by_key(|d| (d + 6) % 7); d.iter().map(|d| DAYS[*d]).collect::<Vec<_>>().join(",") } };
            // Nothing said: every light of the room, and the shades stay as they are.
            let (light, lights) = match &w["lights"] { Value::Null | Value::Bool(true) => ("0".to_string(), true), Value::Bool(false) => ("0".into(), false), v => (self.light(&say(v), Some(&room)).map(|l| l.0).unwrap_or_default(), true) };
            let (shade, shades) = match &w["shades"] { Value::Null | Value::Bool(false) => ("0".to_string(), false), Value::Bool(true) => ("0".into(), true), v => (self.device(&say(v), Some(&room)).map(|d| self.ids(d)[0].to_string()).unwrap_or_default(), true) };
            let slow = match millis(w) / 1000 { 0 => 10, s => s };
            if slow > 600 { self.no(format!("{me}: the lights come up in 10 minutes at most")) }
            let slow = slow.to_string();
            let (sleep, on) = (or(w, "sleep after", "30"), w["on"].as_bool().unwrap_or(false));
            if !sleep.parse::<u32>().is_ok_and(|m| (1..=60).contains(&m)) { self.no(format!("{me}: \"sleep after\" is 1 to 60 minutes")) }
            on_all.push(on);
            scenes.push(attrs(super::all("scene", vec![
                mark("wakeuptime_default", &[("hour", &hour), ("min", &min), ("days_default", &days)]), mark("goodnighttime_default", &[("min", &sleep)]),
                mark("lights", &[("visible", "true"), ("enabled_default", yes(lights)), ("lightid_default", &light), ("ramprate_default", &slow)]),
                mark("media", &[("visible", "true"), ("enabled_default", "false"), ("tvonly", "true"), ("sourceid_default", "0"), ("mediaid_default", "0"), ("type_default", "watch")]),
                mark("blinds", &[("visible", "true"), ("enabled_default", yes(shades)), ("blindid_default", &shade)]),
                mark("temp", &[("visible", "false"), ("enabled_default", "false"), ("mode_default", "Cool"), ("setpoint_default", "72")]),
            ]), &[("id", &id), ("roomid", &place)]));
            let temp = || mark("temp", &[("enabled", "false"), ("mode", "Cool"), ("setpoint", "72")]);
            now.push(attrs(super::all("wakeup", vec![
                mark("wakeuptime", &[("hour", &hour), ("min", &min), ("days", &days)]), mark("lights", &[("enabled", yes(lights)), ("lightid", &light), ("ramprate", &slow)]),
                mark("media", &[("enabled", "false"), ("mediaid", "0")]), mark("blinds", &[("enabled", yes(shades)), ("blindid", &shade)]), temp(),
            ]), &[("sceneid", &id), ("enabled", if on { "1" } else { "0" })]));
            now.push(attrs(super::all("goodnight", vec![
                mark("goodnighttime", &[("min", &sleep)]), mark("lights", &[("enabled", "true")]), mark("media", &[("enabled", "false")]), mark("blinds", &[("enabled", "false")]), temp(),
            ]), &[("sceneid", &id), ("enabled", "0")]));
            self.starts(json!({ "wake up": room }), w, &room);
        }
        let flag = |b: bool| if b { "1" } else { "0" };
        self.keep(WAKE, all_in("wakeupgoodnightstate", vec![
            super::all("wakeupgoodnightscenes", scenes), super::all("wakeupgoodnights", now),
            row("agent_state", &[("all_enabled_state", flag(!on_all.is_empty() && on_all.iter().all(|x| *x))), ("all_disabled_state", flag(!on_all.iter().any(|x| *x)))]),
        ]));
    }

    /// Rooms that play the same and go loud, quiet and off together.
    fn media_scenes(&mut self, p: &Value) {
        let all = list(&p["media scenes"]);
        if all.is_empty() { return }
        let mut rows = vec![];
        for (n, s) in all.iter().enumerate() {
            let (id, name) = ((n + 1).to_string(), st(s, "name"));
            self.hold(MUSIC, "media scene", &name, n as i64 + 1);
            if name.chars().count() > 26 { self.no(format!("Media scene {name}: its name has at most 26 letters")) }
            let rooms = self.rooms_with(&s["rooms"], &format!("Media scene {name}"));
            if rooms.len() < 2 { self.no(format!("Media scene {name}: which \"rooms\" play together? At least two")) }
            let mut x = row("scene", &[("sceneid", &id), ("name", &name), ("AlwaysActive", "False"), ("HasDiscreteVolume", "False"), ("sceneInitialVolume", "0")]);
            x.children.push(super::all("rooms", rooms.iter().map(|(r, v)| row("room", &[
                ("deviceid", r), ("volumeLevel", &v.unwrap_or(0).to_string()), ("selectionsLinked", "1"), ("volumeLinked", "1"), ("muteLinked", "1"), ("roomOffLinked", "1"), ("setInitialVolume", if v.is_some() { "1" } else { "0" }),
            ])).collect()));
            rows.push(x);
        }
        self.keep(MUSIC, all_in("audio_scenes", vec![el("sceneid", all.len()), super::all("scenes", rows)]));
    }

    // ---------------------------------------------------------------- in scripts

    /// For the editor: what each agent holds.
    pub(super) fn lists(&self) -> Lists {
        Lists {
            timers: self.held.of(TIMER), macros: self.held.of(MACROS), pushes: self.held.of(PUSH), announcements: self.held.of(ANNOUNCE),
            others: [EMAIL, BUTTONS, WAKE, MUSIC].into_iter().filter_map(|a| Some((a, Element::parse(&self.items[*self.agents.get(a)?].state).ok()?))).collect(),
        }
    }
    fn agent_id(&self, agent: &str) -> i64 { self.agents.get(agent).map_or(0, |n| num(&self.items[*n].id) as i64) }

    /// The number of an entry by its name. `None`: it has been complained about.
    fn entry(&mut self, agent: &str, what: &str, name: &str) -> Option<i64> {
        let hit: Vec<(i64, String)> = self.held.find(agent, name).into_iter().map(|h| (h.0, h.1.to_string())).collect();
        match &hit[..] {
            // Two of one name have been complained about already.
            [(id, name), more @ ..] if more.iter().all(|m| m.1.eq_ignore_ascii_case(name)) => Some(*id),
            [] => { self.no(format!("There is no {what} called \"{name}\"")); None }
            v => { let v = v.iter().map(|h| h.1.as_str()).collect::<Vec<_>>().join(", "); self.no(format!("\"{name}\" could be {v}")); None }
        }
    }

    /// `{"timer": "Closet Light Off"}`, `{"button": "Movie", "on": "Moods", "is": "released"}`: item and event. `Err`: it starts with something else.
    pub(super) fn agent_when(&mut self, w: &Value) -> Result<Option<(String, String)>, ()> {
        let (word, agent, says) = STARTS.into_iter().find(|s| !w[s.0].is_null()).ok_or(())?;
        let name = if word == "button" { format!("{}/{}", st(w, "on"), st(w, word)) } else { st(w, word) };
        let is = or(w, "is", says[0].0);
        let Some(first) = one_of(says, &is) else { self.no(format!("{name}: \"{is}\" is not something it does. It has: {}", said(says))); return Ok(None) };
        Ok(self.entry(agent, word, &name).map(|id| (self.agent_id(agent).to_string(), (first + id).to_string())))
    }

    /// A condition about an entry of an agent, or about a lighting scene. `None`: nothing of the kind is called that.
    pub(super) fn agent_is(&mut self, name: &str, v: &Value, again: bool, ed: &Planned) -> Option<Result<Made, String>> {
        let word = if let Some(b) = v.as_bool() { if b { "on" } else { "off" }.to_string() } else { say(v).trim().to_lowercase() };
        let word = word.strip_prefix("is ").unwrap_or(&word);
        let wrong = |has: &str| Some(Err(format!("{name}: \"{word}\" is not something it can be. It has: {has}")));
        let ask = |agent: i64, what: &str, values: Value| Some(ed.condition(&[agent], what, &values, again).map_err(|e| format!("{name}: {}", missing(what, e))));
        if let [(id, _)] = self.held.find(TIMER, name)[..] {
            let state = match word { "running" | "on" => "RUNNING", "not running" | "stopped" | "off" => "STOPPED", "paused" => "PAUSED", "expired" | "run out" | "over" => "EXPIRED", _ => return wrong("running, stopped, paused, run out") };
            return Some(ed.line(self.agent_id(TIMER), None, "timer.is", &json!({ "timer": id, "state": state }), again).map_err(|e| format!("{name}: {e}")));
        }
        if let Some(n) = self.scenes.get(&name.to_lowercase()) {
            let what = match word { "active" | "on" => "SCENE_ACTIVE", "not active" | "inactive" | "off" | "not on" => "SCENE_INACTIVE", _ => return wrong("active, not active") };
            return ask(self.agent_id(LIGHTING), what, json!({ "SCENE_ID": n.to_string() }));
        }
        if let [(id, _)] = self.held.find(MUSIC, name)[..] {
            let what = match word { "on" | "playing" | "active" => "IS_ACTIVATED", "off" | "not playing" | "not active" => "IS_DEACTIVATED", _ => return wrong("on, off") };
            return ask(self.agent_id(MUSIC), what, json!({ "SCENE_ID": id.to_string() }));
        }
        None
    }

    /// A step for one of these agents: what it is about, and its line. `None` inside: it has been complained about. `Err`: a step about something else.
    pub(super) fn agent_step(&mut self, s: &Value, ed: &Planned) -> Result<Option<(String, Result<Made, String>)>, ()> {
        let has = |k: &str| !s[k].is_null();
        let to = |other: &str| or(s, "to", other).to_lowercase();
        let no = |to: &str, has: &str| Err(format!("\"{to}\" is not something it can do. It has: {has}"));
        let run = |agent: i64, what: &str, values: Value| ed.command(&[agent], what, &values).map_err(|e| missing(what, e));
        Ok(if has("timer") {
            let (name, to) = (st(s, "timer"), to(TIMER_TO[0].0));
            let agent = self.agent_id(TIMER);
            self.entry(TIMER, "timer", &name).map(|id| (format!("Timer {name}"), match one_of(&TIMER_TO, &to) { Some(key) => ed.line(agent, None, key, &json!({ "timer": id }), false), None => no(&to, &said(&TIMER_TO)) }))
        } else if has("macro") {
            let name = st(s, "macro");
            let agent = self.agent_id(MACROS);
            self.entry(MACROS, "macro", &name).map(|id| (format!("Macro {name}"), ed.line(agent, None, "macro.run", &json!({ "id": id }), false)))
        } else if has("announce") {
            let name = st(s, "announce");
            let agent = self.agent_id(ANNOUNCE);
            self.entry(ANNOUNCE, "announcement", &name).map(|id| (format!("Announcement {name}"), ed.line(agent, None, "announce.run", &json!({ "id": id }), false)))
        } else if has("send") {
            let name = st(s, "send");
            let (agent, key, id) = match self.held.find(EMAIL, &name)[..] { [(id, _)] => (self.agent_id(EMAIL), "email.send", Some(id.to_string())), _ => (self.agent_id(PUSH), "push.send", self.entry(PUSH, "message", &name).map(|i| i.to_string())) };
            id.map(|id| (format!("Message {name}"), ed.line(agent, None, key, &json!({ "id": id }), false)))
        } else if has("media scene") {
            let (name, to) = (st(s, "media scene"), to("on"));
            let agent = self.agent_id(MUSIC);
            self.entry(MUSIC, "media scene", &name).map(|id| (format!("Media scene {name}"), match to.as_str() {
                "on" => run(agent, "ACTIVATE_SCENE", json!({ "SCENE_ID": id.to_string(), "START_ROOM": "0" })), "toggle" => run(agent, "TOGGLE_SCENE", json!({ "SCENE_ID": id.to_string(), "START_ROOM": "0" })),
                "off" => run(agent, "DEACTIVATE_SCENE", json!({ "SCENE_ID": id.to_string() })), _ => no(&to, "on, off, toggle"),
            }))
        } else if has("wake up") {
            let (name, to) = (st(s, "wake up"), to("now"));
            let agent = self.agent_id(WAKE);
            let room = self.names.get(&name.to_lowercase()).into_iter().flatten().find(|&&n| self.things[n].place).map(|&n| self.things[n].parts[0].clone()).unwrap_or_default();
            self.entry(WAKE, "wake-up", &name).map(|id| (format!("Wake-up {name}"), match to.as_str() {
                "now" => run(agent, "EXECUTE_WAKEUP", json!({ "sceneid": id.to_string() })), "sleep" => run(agent, "EXECUTE_GOODNIGHT", json!({ "sceneid": id.to_string() })),
                "on" => run(agent, "ENABLE_WAKEUP", json!({ "room": format!("{id},{room}") })), "off" => run(agent, "DISABLE_WAKEUP", json!({ "room": format!("{id},{room}") })), _ => no(&to, "now, sleep, on, off"),
            }))
        } else { return Err(()) })
    }
}

/// `all` of the file above; here `all` is the list that is being read.
fn all_in(name: &str, inside: Vec<Element>) -> Element { super::all(name, inside) }
