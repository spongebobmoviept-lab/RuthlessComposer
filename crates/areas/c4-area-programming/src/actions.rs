//! What can be programmed: the events of an item, the commands and conditionals the Actions
//! pane offers for it, and the builder that turns one filled-in action into the stored
//! `<devicecommand>` / `<deviceconditional>` and its label.
//!
//! Where each wire shape comes from:
//! - plain driver commands, conditionals and events: the item's own declarations in `GetItems`;
//! - DriverWorks commands with parameters: the declarations (`config/commands`), stored with
//!   `STRING` values exactly as programming made by Composer reads back from the lab;
//! - rooms, timers, lighting scenes, Scheduler time tests: Composer Pro's own screens
//!   for those items, cross-checked against programming stored on the lab;
//! - every kind of device: `proxies.rs`, `light.rs` and `av.rs`;
//! - variables, Delay, Stop: programming stored on the lab; Break, Else: checked by read-back.
//!
//! Anything whose shape is not known from one of those is listed as disabled with the reason.

use std::collections::HashMap;
use std::sync::Arc;

use c4_ctx::c4_core::decode::{ItemNode, Variable};
use c4_ctx::c4_core::xml::{esc, Element};
use c4_ctx::c4_core::{cmd_param, device_command};
use c4_ctx::{json, AreaError, AreaResult, Items, Value};

use crate::model::{Names, PROGRAMMING_CONTROL, VARIABLES_AGENT};
use crate::proxies::Kind;
use crate::script::Script;
use crate::tables::{LOGIC, PLACEHOLDERS, ROOM_KEYS, TIME_OPS};

/// The project as the programming view needs it.
#[derive(Clone)]
pub struct Proj {
    pub items: Arc<Items>,
    /// `<devicedata>` of every item that has one: what its driver declares.
    pub decl: Arc<Declared>,
    pub vars: Arc<Vec<Variable>>,
    pub agents: Arc<AgentData>,
    pub code: Arc<Vec<Script>>,
    pub names: Names,
    /// What the thermostats say they can do.
    pub setups: Arc<crate::proxies::Setups>,
    /// What the rooms said they can play, and how often something new came when this was put together.
    pub media: Arc<Media>,
    pub media_at: u64,
    /// What a room's volume is set on: the device at its Audio Volume and at its Video Volume.
    pub volumes: Arc<HashMap<i64, Vec<i64>>>,
}

/// One thing a room can be told to play. `kind` is the controller's word for it, `more` what tells it from its namesakes.
#[derive(Debug, Clone, PartialEq)]
pub struct Playable { pub kind: &'static str, pub id: i64, pub name: String, pub more: String }
impl Playable {
    /// As it stands in a list to choose from: "Station: Blue Note Radio (98.7, Jazz)".
    pub fn said(&self) -> String {
        let what = MEDIA.iter().find(|m| m.0 == self.kind).map_or("", |m| m.5);
        if self.more.is_empty() { format!("{what}: {}", self.name) } else { format!("{what}: {} ({})", self.name, self.more) }
    }
}
/// What the rooms said they can play. A room is asked when somebody looks at it or a line needs it, and again after a minute.
#[derive(Default)]
pub struct Media {
    pub rooms: std::sync::Mutex<HashMap<i64, (Option<std::time::Instant>, Arc<Vec<Playable>>)>>,
    /// The rooms that did not answer, and when they were asked.
    pub silent: std::sync::Mutex<HashMap<i64, std::time::Instant>>,
    /// Goes up whenever a room says something else than before.
    pub edition: std::sync::atomic::AtomicU64,
    /// The rooms whose lines play something, and the scripts that was read from.
    pub used: std::sync::Mutex<(usize, Vec<i64>)>,
}
/// The kinds of media, as Composer's "Browse For Media" has them: `(the controller's word, the question to the room, an entry of
/// its answer, where its name stands, what Composer's sentence calls it, what a list calls it)`. Entries as a room of 4.3.0 gave them.
pub const MEDIA: [(&str, &str, &str, &str, &str, &str); 5] = [
    ("ALBUM", "GET_AUDIO_MEDIA", "album", "title", "album", "Album"),
    ("PLAYLIST", "GET_AUDIO_MEDIA", "playlist", "title", "playlist", "Playlist"),
    ("BROADCAST_AUDIO", "GET_AUDIO_MEDIA", "broadcast", "name", "channel", "Station"),
    ("MOVIE", "GET_VIDEO_MEDIA", "movie", "title", "video", "Movie"),
    ("BROADCAST_VIDEO", "GET_VIDEO_MEDIA", "broadcast", "name", "channel", "TV channel"),
];
/// The entries of one answer of a room: `<media><albums><album><id>1</id><title>..</title><artist>..</artist>..`.
pub fn playable_in(root: &Element, kind: &(&'static str, &str, &str, &str, &str, &str)) -> Vec<Playable> {
    root.iter(kind.2).filter_map(|e| {
        let id = text_of(e, "id").parse::<i64>().ok()?;
        let name = text_of(e, kind.3);
        let more: Vec<&str> = ["artist", "location", "genre"].into_iter().map(|t| text_of(e, t)).filter(|t| !t.is_empty()).collect();
        Some(Playable { kind: kind.0, id, name: if name.is_empty() { format!("{} {id}", kind.5) } else { name.to_string() }, more: more.join(", ") })
    }).collect()
}
/// The rooms that have a line which plays something of theirs.
pub fn rooms_that_play(code: &[Script]) -> Vec<i64> {
    fn walk(l: &[crate::script::Line], out: &mut Vec<i64>) { for s in l { if s.xml.contains("_MEDIA</command>") && !out.contains(&s.device) { out.push(s.device) } walk(&s.steps, out) } }
    let mut out = vec![];
    for e in code { walk(&e.steps, &mut out) }
    out
}

/// `<devicedata>` by item id.
pub type Decl = HashMap<i64, Element>;

/// What the items say about themselves beyond the tree: the driver declarations, and the
/// button names a light keeps in its saved state.
#[derive(Default, Clone)]
pub struct Declared {
    pub data: Decl,
    pub buttons: HashMap<i64, Vec<String>>,
    /// The buttons a keypad has: `(number, name)`.
    pub keypads: HashMap<i64, Vec<(i64, String)>>,
    /// Keypads whose up and down keys follow the key that was pushed before them.
    pub follows: std::collections::HashSet<i64>,
    /// The brightness presets of a light: `(number, name)`.
    pub levels: HashMap<i64, Vec<(i64, String)>>,
    /// Every item that was asked, also those that declare nothing.
    pub asked: std::collections::HashSet<i64>,
    /// When all of it was read.
    pub whole: Option<std::time::Instant>,
    /// Items that came a moment ago, since when: a driver that is still starting declares less than it will. They are asked
    /// again with every change until one minute has passed.
    pub fresh: HashMap<i64, std::time::Instant>,
}

impl Declared {
    /// What is known without the items that are gone, and which ones are new.
    pub fn without_gone(&self, now: &std::collections::HashSet<i64>) -> (Declared, Vec<i64>) {
        let mut d = self.clone();
        d.data.retain(|k, _| now.contains(k)); d.buttons.retain(|k, _| now.contains(k)); d.keypads.retain(|k, _| now.contains(k));
        d.levels.retain(|k, _| now.contains(k)); d.follows.retain(|k| now.contains(k)); d.asked.retain(|k| now.contains(k)); d.fresh.retain(|k, _| now.contains(k));
        let mut new: Vec<i64> = now.difference(&d.asked).copied().collect();
        new.sort_unstable();
        (d, new)
    }
    /// Adds what new items declare.
    pub fn add(&mut self, new: Declared) {
        self.data.extend(new.data); self.buttons.extend(new.buttons); self.keypads.extend(new.keypads);
        self.levels.extend(new.levels); self.follows.extend(new.follows); self.asked.extend(new.asked);
    }
    /// The items that keep names a person changes: buttons and presets.
    pub fn named(&self) -> Vec<i64> { self.data.keys().copied().filter(|id| matches!(crate::proxies::control(self, *id).as_str(), "keypad_proxy" | "light_v2")).collect() }
    /// Takes over these names from a reply that has them as they are now. In `GetItems` they are as old as the last save.
    pub fn refresh(&mut self, now: Declared) {
        self.buttons.extend(now.buttons);
        self.keypads.extend(now.keypads);
        self.levels.extend(now.levels);
        self.follows = now.follows;
    }
    /// Read both from a full `GetItems` reply.
    pub fn from_items(root: &Element) -> Declared {
        let mut out = Declared::default();
        for item in root.iter("item") {
            let Some(id) = item.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()) else { continue };
            out.asked.insert(id);
            if let Some(dd) = item.child("devicedata") {
                out.data.insert(id, dd.clone());
            }
            // Its presets by name, as JSON: {"Movie":{"id":1000,"level":35.0,"levelType":1}, ..}. The first has a longer name on Composer's screen.
            let kept = item.child("state_values").into_iter().flat_map(|l| l.children_named("value")).find(|v| v.attr("name") == Some("c4type::Light Level::preset::Light Levelpresets"));
            if let Some(Value::Object(l)) = kept.and_then(|v| serde_json::from_str(v.text.trim()).ok()) {
                let mut l: Vec<(i64, String)> = l.iter().filter_map(|(name, p)| { let n = p["id"].as_i64()?; Some((n, if n == 1 { "Default On".into() } else { name.clone() })) }).collect();
                l.sort();
                if !l.is_empty() { out.levels.insert(id, l); }
            }
            // The state is an XML document stored as text.
            let Some(state) = item.child_text("state") else { continue };
            if state.contains("KEYPAD_BUTTON_INFO") && let Ok(st) = Element::parse(state.trim()) {
                let mut l: Vec<(i64, String)> = st.iter("KEYPAD_BUTTON_INFO").filter_map(|b| {
                    let n = b.child_text("BUTTON_ID")?.trim().parse::<i64>().ok()?;
                    Some((n, b.child_text("NAME").map(str::trim).filter(|t| !t.is_empty()).map_or_else(|| format!("Button {}", n + 1), str::to_string)))
                }).collect();
                l.sort();
                if !l.is_empty() { out.keypads.insert(id, l); }
                if st.iter("UP_DOWN_BEHAVIOR").next().is_some_and(|m| m.text.trim() == "1") { out.follows.insert(id); }
                continue;
            }
            if !state.contains("BUTTON_LIST_INFO") {
                continue;
            }
            if let Ok(st) = Element::parse(state.trim()) {
                let mut rows: Vec<(i64, String)> = st
                    .iter("BUTTON_INFO")
                    .filter_map(|b| {
                        let name = b.child_text("NAME")?.trim().to_string();
                        let idx = b.child_text("BUTTON_ID")?.trim().parse::<i64>().ok()?;
                        (!name.is_empty()).then_some((idx, name))
                    })
                    .collect();
                rows.sort();
                // Event ids are built from the position, so the list must have no gaps.
                if !rows.is_empty() && rows.iter().enumerate().all(|(i, r)| r.0 == i as i64) {
                    out.buttons.insert(id, rows.into_iter().map(|r| r.1).collect());
                }
            }
        }
        out
    }
}

/// Lists read from the agents: lighting scenes, timers, schedule entries.
#[derive(Default, PartialEq)]
pub struct AgentData {
    pub scenes: Vec<(i64, String)>,
    pub timers: Vec<(i64, String)>,
    pub schedules: Vec<(i64, String)>,
    pub macros: Vec<(i64, String)>,
    /// Push notifications.
    pub pushes: Vec<(i64, String)>,
    pub announcements: Vec<(i64, String)>,
    /// Announcements nobody would hear or see, and why.
    pub mute: Vec<(i64, &'static str)>,
    /// What the other agents answered when they were asked for their list, by driver file.
    pub lists: HashMap<&'static str, Element>,
    /// Agents that gave no answer: what they have is not known.
    pub silent: Vec<&'static str>,
}

impl AgentData {
    /// What an agent has, by name: "door light" is looked for without knowing that it is a timer.
    pub fn names(&self, file: &str) -> Vec<&str> {
        let l = match file { "control4_agent_adv_lighting.c4i" => &self.scenes, "control4_agent_timer.c4i" => &self.timers, "control4_agent_scheduler.c4i" => &self.schedules, "control4_agent_macros.c4i" => &self.macros, _ => return vec![] };
        l.iter().map(|x| x.1.as_str()).collect()
    }
}

/// Why an announcement does nothing where it plays: `<announcement id=".."><audio file=".."/><video file=".." text=".." variableID=".."/><rooms/>..`.
pub fn mute(e: &Element) -> Option<&'static str> {
    let has = |tag: &str, a: &str| e.child(tag).and_then(|x| x.attr(a)).is_some_and(|t| !t.trim().is_empty() && t != "0");
    let any = |tag: &str| e.child(tag).is_some_and(|x| !x.children.is_empty());
    // An answer that says neither is not known well enough to judge.
    if e.child("audio").is_none() && e.child("video").is_none() { return None }
    let (sounds, shows) = (has("audio", "file"), ["file", "text", "variableID"].iter().any(|a| has("video", a)));
    match (sounds, shows) {
        (false, false) => Some("has no sound and nothing to show"),
        (true, false) if !any("rooms") && !any("touchscreens") => Some("has a sound, but no room to play it in"),
        (false, true) if !any("navigators") => Some("has something to show, but no screen"),
        (true, true) if !any("rooms") && !any("touchscreens") && !any("navigators") => Some("has no room and no screen"),
        _ => None,
    }
}

/// Agents whose one command runs one entry of their own list:
/// `(driver, key, command, parameter, type, label, sentence)`. Shapes from Composer's agent screens.
type RunRow = (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str);
pub const RUN: &[RunRow] = &[
    ("control4_agent_macros.c4i", "macro.run", "EXECUTE_MACRO", "id", "INTEGER", "Execute Macro", "Execute Macro '{}'"),
    ("control4_agent_notification.c4i", "push.send", "SEND_NOTIFICATION", "TEMPLATE_ID", "INTEGER", "Send a push notification", "Send Push Notification \"{}\""),
    ("control4_agent_announcements.c4i", "announce.run", "execute_announcement", "id", "INT", "Execute Announcement", "Execute Announcement '{}'"),
];
/// Timer tests: `(token, how the sentence ends)`. All four seen true and false by running them.
pub const TIMER_TESTS: &[(&str, &str)] = &[("RUNNING", "is running"), ("STOPPED", "is not running"), ("PAUSED", "is paused"), ("EXPIRED", "is expired")];
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

impl AgentData {
    pub fn run_list(&self, key: &str) -> &[(i64, String)] {
        match key { "macro.run" => &self.macros, "push.send" => &self.pushes, _ => &self.announcements }
    }
}

impl Proj {
    /// Its things offer the same: made from the same lists, whatever the variables stand on now. The scripts do not count,
    /// what this program adds to them was on offer before.
    pub fn offers_like(&self, o: &Proj) -> bool {
        let of = |v: &Variable| (v.device_id, v.variable_id, v.var_type, v.readonly, v.hidden);
        Arc::ptr_eq(&self.items, &o.items) && Arc::ptr_eq(&self.decl, &o.decl) && Arc::ptr_eq(&self.setups, &o.setups) && (Arc::ptr_eq(&self.agents, &o.agents) || self.agents == o.agents)
            && Arc::ptr_eq(&self.media, &o.media) && self.volumes == o.volumes && self.media_at == o.media_at
            && (Arc::ptr_eq(&self.vars, &o.vars) || self.vars.len() == o.vars.len() && self.vars.iter().zip(o.vars.iter()).all(|(a, b)| of(a) == of(b) && a.name == b.name))
    }
    /// What a room said it can play. `None`: it was not asked yet.
    pub fn playable(&self, room: i64) -> Option<Arc<Vec<Playable>>> {
        self.media.rooms.lock().unwrap_or_else(|e| e.into_inner()).get(&room).map(|x| x.1.clone())
    }
    /// Number of steps stored for an event (0 when it has no script).
    pub fn step_count(&self, device: i64, event: i64) -> usize {
        self.code
            .iter()
            .find(|e| e.device_id == device && e.event_id == event)
            .map(|e| e.count_steps())
            .unwrap_or(0)
    }

    /// A device and its single proxy are one node in Composer's tree. Returns every item id
    /// that node stands for, the one to show first.
    pub fn group(&self, id: i64) -> Vec<i64> {
        let Some(n) = self.items.by_id(id) else { return vec![id] };
        if n.item_type == 6 && n.children.len() == 1 && n.children[0].item_type == 7 {
            return vec![n.children[0].id, id];
        }
        if n.item_type == 7 {
            if let Some(p) = self.items.by_id(n.parent) {
                if p.item_type == 6 && p.children.len() == 1 {
                    return vec![id, p.id];
                }
            }
        }
        vec![id]
    }
}

static KELVIN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"<static>(\d{4}\.\d{2,})</static>").expect("pattern"));
static VALUE_TYPE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"<valuetype="\w*">"#).expect("pattern"));

fn driver_of(n: &ItemNode) -> &str {
    n.driver_file.as_deref().unwrap_or("")
}

fn is_light_v2(n: &ItemNode) -> bool {
    driver_of(n) == "light_v2.c4i"
}

fn text_of<'a>(e: &'a Element, tag: &str) -> &'a str {
    e.child_text(tag).map(str::trim).unwrap_or("")
}

fn has_placeholder(description: &str) -> bool {
    description
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|w| PLACEHOLDERS.contains(&w) || (w.starts_with("PARAM") && w[5..].chars().all(|c| c.is_ascii_digit())))
}

/// `devicedata/<list>/<one>` rows of an item: the proxy's own declarations.
fn declared<'a>(decl: &'a Decl, id: i64, list: &str, one: &str) -> Vec<&'a Element> {
    decl.get(&id)
        .and_then(|d| d.child(list))
        .map(|l| l.children.iter().filter(|c| c.name == one).collect())
        .unwrap_or_default()
}

/// `devicedata/config/<list>/<one>` rows: a DriverWorks driver's declarations.
fn declared_config<'a>(decl: &'a Decl, id: i64, list: &str, one: &str) -> Vec<&'a Element> {
    decl.get(&id)
        .and_then(|d| d.child("config"))
        .and_then(|d| d.child(list))
        .map(|l| l.children.iter().filter(|c| c.name == one).collect())
        .unwrap_or_default()
}

/// Put the item's name where a description says NAME (the whole word only: not BTN_NAME).
pub fn name_in(desc: &str, name: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for c in desc.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            out.push_str(if word == "NAME" { name } else { &word });
            word.clear();
            out.push(c);
        }
    }
    out.pop();
    out
}

// ------------------------------------------------------------------------------ events

/// What happens, for a list under the name of the device: "When NAME is opened" is "Is opened".
fn short(raw: &str) -> String {
    static NAME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(\b(on|of|from|at|in|for|to|by|with) )?(\bthe )?\bNAME\b('s)? ?").expect("pattern"));
    let t = NAME.replace_all(raw.strip_prefix("When ").or_else(|| raw.strip_prefix("when ")).unwrap_or(raw), "");
    let mut c = t.trim().chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// "Button 1 button is pushed": a button whose name ends in its number is one already.
static BUTTON: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)^(button \d+) button ").expect("pattern"));
/// Composer's own names for the rows of a list of events. The sentence above the script stays whole. `None`: it has none.
fn row_name(raw: &str, group: &str) -> Option<String> {
    static CUSTOM: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^When button '(.*)' of menu '.*' in (.*) is (pressed|released)$").expect("pattern"));
    static KEY: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^When command '(Pulse |Start |Stop )?(.*)' (?:is )?received$").expect("pattern"));
    if group == "Light" {
        return Some(match raw { "When NAME turns on" => "Turned On", "When NAME turns off" => "Turned Off", "When NAME brightness starts to change" => "Brightness begins to ramp", "When NAME brightness finishes changing" => "Brightness changed", _ => return None }.into())
    }
    // The list has the name of the menu as its heading, or of the scene.
    if let Some(c) = CUSTOM.captures(raw) { return Some(if &c[2] == "All Rooms" { format!("Button '{}' is {}", &c[1], &c[3]) } else { format!("Button '{}' in {} is {}", &c[1], &c[2], &c[3]) }) }
    if group == "Commands" && let Some(c) = KEY.captures(raw) { return Some(match c.get(1) { Some(m) => format!("{} ({})", &c[2], m.as_str().trim().to_lowercase()), None => c[2].to_string() }) }
    Some(match raw { "When the room turns off" => "Power Off", "When the audio selection changes" => "Audio Selection Changed", "When the video selection changes" => "Video Selection Changed", _ => return None }.into())
}
/// What people say for a tap or a press, whatever word the sentence has.
fn row_also(raw: &str) -> &'static str {
    let is = |w: &str| raw.ends_with(w);
    if is("is pushed") { "press pressed" } else if is("is pressed") { "press pushed" } else if is("is single tapped") { "single tap click" } else if is("is double tapped") { "double tap click" } else if is("is triple tapped") { "triple tap click" } else if is("is released") { "release" } else { "" }
}
fn ev(p: &Proj, device: i64, id: i64, raw: &str, group: &str) -> Value {
    json!({
        "also": row_also(raw),
        "device": device,
        "id": id,
        "raw": raw,
        "text": crate::model::render_display(raw, device, &p.names),
        "short": row_name(raw, group).unwrap_or_else(|| BUTTON.replace(&crate::model::render_display(&short(raw), device, &p.names), "$1 ").into_owned()),
        "group": group,
        "steps": p.step_count(device, id),
        "off": p.code.iter().any(|e| e.device_id == device && e.event_id == id && e.off),
    })
}

/// The events of one item (not of its group), Composer's ids and wording.
fn events_of_item(p: &Proj, n: &ItemNode, out: &mut Vec<Value>) {
    let id = n.id;
    let file = driver_of(n);
    let mut known: Vec<i64> = Vec::new();
    let mut push = |out: &mut Vec<Value>, v: Value| {
        known.push(v["id"].as_i64().unwrap_or(-1));
        out.push(v);
    };

    if n.item_type == 1 {
        // Composer's own numbers: the project's, and the two after it.
        for (i, t) in ["When the project NAME is loaded", "When media scanning starts", "When media scanning completes"].into_iter().enumerate() { push(out, ev(p, id, id + i as i64, t, "Project")) }
    } else if n.item_type == 8 {
        push(out, ev(p, id, 1, "When the room turns off", "Room"));
        push(out, ev(p, id, 2, "When the audio selection changes", "Room"));
        push(out, ev(p, id, 3, "When the video selection changes", "Room"));
        let mut keys: Vec<_> = ROOM_KEYS.iter().collect();
        keys.sort_by_key(|k| k.0.to_lowercase());
        for (label, mode, _cmd, event) in keys {
            let text = match *mode {
                "" => format!("When command '{label}' is received"),
                "pulse" => format!("When command 'Pulse {label}' received"),
                "start" => format!("When command 'Start {label}' is received"),
                _ => format!("When command 'Stop {label}' is received"),
            };
            let mut v = ev(p, id, *event, &text, "Commands");
            v["key"] = json!(label);
            v["mode"] = json!(mode);
            push(out, v);
        }
    } else if file == "control4_agent_scheduler.c4i" {
        for (eid, name) in &p.agents.schedules {
            push(out, ev(p, id, *eid, &format!("When scheduled event '{name}' executes"), "Schedule"));
        }
    } else if file == "control4_agent_macros.c4i" {
        for (mid, name) in &p.agents.macros {
            push(out, ev(p, id, *mid, &format!("When macro '{name}' is executed"), "Macros"));
        }
    } else if file == "control4_agent_timer.c4i" {
        for (tid, name) in &p.agents.timers {
            let forms = [
                (100_000, "expires"),
                (200_000, "has been started"),
                (300_000, "has been stopped"),
                (400_000, "has been reset"),
                (500_000, "has been paused"),
                (600_000, "has been resumed"),
            ];
            for (base, what) in forms {
                let mut v = ev(p, id, tid + base, &format!("When Timer '{name}' {what}"), name);
                v["timer"] = json!(tid);
                // The row stands under the name of its timer.
                (v["short"], v["heading"]) = (json!(format!("{}{}", what[..1].to_uppercase(), &what[1..])), json!(true));
                push(out, v);
            }
        }
    } else if file == "control4_agent_adv_lighting.c4i" {
        for (sid, name) in &p.agents.scenes {
            for (off, what) in [(0, "becomes active"), (1, "becomes inactive"), (4, "is invoked")] {
                let mut v = ev(p, id, sid * 5 + off, &format!("When Lighting Scene \"{name}\" {what}"), name);
                (v["short"], v["heading"]) = (json!(format!("{}{}", what[..1].to_uppercase(), &what[1..])), json!(true));
                push(out, v);
            }
        }
    } else if let Some(own) = crate::agents::events(p, file).or_else(|| match crate::proxies::control(&p.decl, id).as_str() { "control4_digitalaudio" => Some(crate::hardware::session_events(p)), "doorstation" => crate::screens::door_events(p, id), _ => None }) {
        for (eid, text, group) in own {
            let mut v = ev(p, id, eid, &text, &group);
            // The rows stand under the name of their scene, announcement or menu.
            if let Some(how) = ["media scene", "announcement"].iter().find_map(|k| text.strip_prefix(&format!("When {k} '{group}' "))) { v["short"] = json!(format!("{}{}", how[..1].to_uppercase(), &how[1..])) }
            if matches!(file, "control4_agent_custombuttons.c4i" | "control4_agent_audioscenes.c4i" | "control4_agent_announcements.c4i") { v["heading"] = json!(true) }
            push(out, v)
        }
    } else {
        let own = crate::proxies::events(&p.decl, &p.setups, id, &|e| p.step_count(id, e) > 0);
        let listed = if own.is_none() { declared(&p.decl.data, id, "events", "event") } else { vec![] };
        for (eid, text, group) in own.unwrap_or_default() {
            push(out, ev(p, id, eid, &text, &group));
        }
        let kind = crate::proxies::control(&p.decl, id);
        if kind == "keypad_proxy" && !p.decl.keypads.contains_key(&id) {
            let mut v = ev(p, id, -1, "When a button is pressed", "Buttons");
            v["disabled"] = json!(crate::proxies::NO_BUTTONS);
            push(out, v);
        }
        let made = p.setups.get(&id).filter(|_| kind == "lua_gen").map(|s| s.0.children_named("event").collect::<Vec<_>>());
        let mut had: Vec<i64> = vec![];
        for e in listed
            .into_iter()
            .chain(declared_config(&p.decl.data, id, "events", "event"))
            .chain(made.unwrap_or_default())
        {
            let Ok(eid) = text_of(e, "id").parse::<i64>() else { continue };
            if had.contains(&eid) { continue }
            had.push(eid);
            let desc = match text_of(e, "description") {
                "" => text_of(e, "name"),
                d => d,
            };
            // Without a word nobody knows what it is.
            if desc.is_empty() && p.step_count(id, eid) == 0 { continue }
            let mut v = ev(p, id, eid, desc, "Events");
            if desc.contains("BTN_NAME") || desc.contains("BTN_ID") {
                v["disabled"] =
                    json!("This driver numbers its button events in a way this program does not know yet.");
            }
            push(out, v);
        }
    }

    // Scripts stored under an id that none of the lists above produced.
    for e in p.code.iter().filter(|e| e.device_id == id && e.count_steps() > 0) {
        if known.contains(&e.event_id) {
            continue;
        }
        let text = if n.item_type == 8 && (2200..=6200).contains(&e.event_id) {
            format!("When custom ir code '{}' is received", e.event_id - 2200)
        } else if is_light_v2(n) && (5001..5100).contains(&e.event_id) {
            let rel = e.event_id - 5001;
            let what = ["released", "pushed", "single tapped", "double tapped", "triple tapped"][(rel % 5) as usize];
            format!("When NAME button {} is {what}", rel / 5 + 1)
        } else if file == "control4_agent_custombuttons.c4i" {
            let room = p.names.item_name(e.event_id / 1000).unwrap_or("a room").to_string();
            let what = if e.event_id % 2 == 0 { "pressed" } else { "released" };
            format!(
                "When custom button {} on screen {} in {room} is {what}",
                (e.event_id % 100) / 2,
                (e.event_id % 1000) / 100
            )
        } else if let Some(t) = avswitch_event(file, e.event_id) {
            t
        } else {
            format!("Event {} (this program has no name for it)", e.event_id)
        };
        let group = if file == "control4_agent_custombuttons.c4i" { "Custom buttons" } else { "Other scripts" };
        out.push(ev(p, id, e.event_id, &text, group));
    }
}

/// Amplifiers and AV switches number their per-output events from a base: base + output
/// index. The outputs are named by position here ("output 2"), not by their binding name.
fn avswitch_event(file: &str, event: i64) -> Option<String> {
    if !(file.starts_with("amplifier") || file.starts_with("avswitch")) {
        return None;
    }
    let what = match event / 100 {
        1 => "any audio setting changes",
        6 => "volume level changes",
        7 => "bass level changes",
        8 => "treble level changes",
        9 => "balance value changes",
        20 => "loudness state changes",
        21 => "mute state changes",
        22 => "input changes",
        _ => return None,
    };
    Some(format!("When {what} on output {} of NAME", event % 100 + 1))
}

/// Every event of the tree node `id` stands for.
pub fn events_for(p: &Proj, id: i64, variable: Option<i64>) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(v) = variable {
        // Verified on the lab for the project's own variables: the event id is the variable id.
        if id == VARIABLES_AGENT {
            let text = format!("When {} changes", p.names.var_path(id, v));
            out.push(ev(p, id, v, &text, "Variable"));
        }
        return out;
    }
    if id == VARIABLES_AGENT {
        for e in p.code.iter().filter(|e| e.device_id == id && e.count_steps() > 0) {
            let text = format!("When {} changes", p.names.var_path(id, e.event_id));
            out.push(ev(p, id, e.event_id, &text, "Variable"));
        }
        return out;
    }
    for gid in p.group(id) {
        if let Some(n) = p.items.by_id(gid) {
            events_of_item(p, n, &mut out);
        }
    }
    // Turned On and Turned Off first: five events for each button would bury them.
    // Of each button Pushed first: it starts nearly every script.
    for i in 1..out.len() {
        let before = |a: &Value, b: &Value| a["group"] == b["group"] && a["text"].as_str().zip(b["text"].as_str()).is_some_and(|(a, b)| a.strip_suffix("is released").is_some_and(|x| b.strip_suffix("is pushed") == Some(x)));
        if before(&out[i - 1], &out[i]) { out.swap(i - 1, i) }
    }
    if out.iter().any(|e| e["group"] == "Light") { out.sort_by_key(|e| e["group"] == "Buttons") }
    out
}

/// Something can start a script here: the item has this event, or a script stands there already.
pub fn has_event(p: &Proj, device: i64, event: i64) -> bool {
    if device == VARIABLES_AGENT { return p.vars.iter().any(|v| v.device_id == device && v.variable_id == event) }
    let mut out = Vec::new();
    if let Some(n) = p.items.by_id(device) { events_of_item(p, n, &mut out) }
    out.iter().any(|e| e["id"].as_i64() == Some(event) && e["disabled"].is_null())
}
/// What the list of events says of one that cannot have a script now.
pub fn why_not(p: &Proj, device: i64, event: i64) -> Option<String> {
    events_for(p, device, None).iter().find(|e| e["id"].as_i64() == Some(event))?["disabled"].as_str().map(str::to_string)
}
/// Whether the driver file of a device has this command.
pub fn has_command(p: &Proj, device: i64, name: &str) -> bool {
    find_decl(declared_config(&p.decl.data, device, "commands", "command"), name).or_else(|| find_decl(declared(&p.decl.data, device, "commands", "command"), name)).is_some()
}
/// The event exists, also where it cannot have a script now.
pub fn is_there(p: &Proj, device: i64, event: i64) -> bool {
    if device == VARIABLES_AGENT { return has_event(p, device, event) }
    let mut out = Vec::new();
    if let Some(n) = p.items.by_id(device) { events_of_item(p, n, &mut out) }
    out.iter().any(|e| e["id"].as_i64() == Some(event))
}

/// The sentence of one event, for a headline or a list of all scripts.
pub fn event_text(p: &Proj, device: i64, event: i64) -> String {
    if device == VARIABLES_AGENT {
        return format!("When {} changes", p.names.var_path(device, event));
    }
    let mut out = Vec::new();
    if let Some(n) = p.items.by_id(device) {
        events_of_item(p, n, &mut out);
    }
    out.iter()
        .find(|e| e["id"].as_i64() == Some(event))
        .and_then(|e| e["text"].as_str().map(str::to_string))
        .unwrap_or_else(|| format!("Event {event} of {}", p.names.device_path(device)))
}

// ------------------------------------------------------------------------------ actions

fn field(name: &str, label: &str, ty: &str) -> Value {
    json!({ "name": name, "label": label, "type": ty })
}

/// A date, today to begin with.
fn date_field(name: &str, label: &str) -> Value {
    json!({ "name": name, "label": label, "type": "date", "default": chrono::Local::now().format("%Y-%m-%d").to_string() })
}

fn int_field(name: &str, label: &str, min: i64, max: i64, default: i64, unit: &str) -> Value {
    json!({ "name": name, "label": label, "type": "int", "min": min, "max": max, "default": default, "unit": unit })
}

fn list_field(name: &str, label: &str, options: Vec<(String, String)>) -> Value {
    let default = options.first().map(|o| o.0.clone());
    json!({
        "name": name, "label": label, "type": "list", "default": default,
        "options": options.into_iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>(),
    })
}

fn logic_field() -> Value {
    list_field("logic", "Is", LOGIC.iter().map(|(t, s)| (t.to_string(), s.to_string())).collect())
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

struct Act {
    key: String,
    label: String,
    group: &'static str,
    cond: bool,
    device: i64,
    fields: Vec<Value>,
    disabled: Option<String>,
    /// Other words that find it: what it was called here before, and what people say.
    also: &'static str,
}

impl Act {
    fn cmd(key: impl Into<String>, label: impl Into<String>, group: &'static str, device: i64) -> Act {
        Act { key: key.into(), label: label.into(), group, cond: false, device, fields: vec![], disabled: None, also: "" }
    }
    fn cond(key: impl Into<String>, label: impl Into<String>, group: &'static str, device: i64) -> Act {
        Act { key: key.into(), label: label.into(), group, cond: true, device, fields: vec![], disabled: None, also: "" }
    }
    fn with(mut self, fields: Vec<Value>) -> Act {
        self.fields = fields;
        self
    }
    fn off(mut self, reason: &str) -> Act {
        self.disabled = Some(reason.to_string());
        self
    }
    fn also(mut self, words: &'static str) -> Act { self.also = words; self }
    fn json(self) -> Value {
        let (label, group) = composers(self.cond, self.group, &self.key, &self.label);
        let also = if label == self.label { self.also.to_string() } else { format!("{} {}", self.also, self.label).trim().to_string() };
        let (why, go) = self.disabled.as_deref().map_or(("", ""), short_why);
        json!({
            "also": also, "why": why, "go": go,
            "key": self.key, "label": label, "group": group,
            "kind": if self.cond { "conditional" } else { "command" },
            "device": self.device, "fields": self.fields, "disabled": self.disabled,
        })
    }
}

/// Composer's name and heading for what a light or a keypad can do. The names it had here go on finding it.
fn composers<'a>(cond: bool, group: &'a str, key: &str, label: &'a str) -> (&'a str, &'a str) {
    let group = match (cond, group) {
        (false, "Light" | "Brightness") => "Light Commands", (false, "LEDs") => "LED Commands", (false, "Buttons") => "Button Commands",
        (true, "Light" | "Brightness") => "Load Tests", (true, "LEDs" | "Buttons") => "Button Tests",
        _ => group,
    };
    let label = match (cond, key, label) {
        (false, _, "Set a brightness preset") => "Set Brightness Preset",
        (false, _, "Set the color") => "Set Color",
        (false, _, "Set a color preset") => "Set Color Preset",
        (false, _, "Activate a lighting scene") => "Activate Scene",
        (false, _, "Deactivate a lighting scene") => "Deactivate Scene",
        (false, _, "Toggle a lighting scene") => "Toggle Scene",
        (true, "light.bright" | "light.level_is", _) => "Is Brightness",
        (true, "light.bright_preset", _) => "Is Brightness Preset",
        (true, "light.is_color", _) => "Is Color",
        _ => label,
    };
    if !matches!(group, "LED Commands" | "Button Commands" | "Button Tests") { return (label, group) }
    // A light has one command for all its buttons; a keypad has three.
    let all = if key.contains("KEYPAD") || key.contains("ALL_LED_COLOR") { "Set All LED Current" } else { "Set All LED Colors" };
    (match label {
        "Set the color of all buttons" => all, "Set the color of all buttons when on" => "Set All LED On", "Set the color of all buttons when off" => "Set All LED Off",
        "Set a button's color" => "Set LED Current", "Set a button's color when on" => "Set LED On", "Set a button's color when off" => "Set LED Off",
        "Use a button's on color" => "Use On Color", "Use a button's off color" => "Use Off Color", "Turn a button's LED on" => "Turn LED On", "Turn a button's LED off" => "Turn LED Off",
        "A button's LED is on" => "LED is On", "A button's LED is off" => "LED is Off", "A button's color is" => "LED Color Equals", "A button's color is not" => "LED Color Not",
        "Press a button" => "Press", "Release a button" => "Release", "Tap a button" => "Single Click", "Tap a button twice" => "Double Click", "Tap a button three times" => "Triple Click",
        "A button is held" => "Is Pressed", "A button is not held" => "Is Released",
        other => other,
    }, group)
}

/// Why something cannot be done now in two or three words, for the row, and the page where that is put right.
fn short_why(long: &str) -> (&'static str, &'static str) {
    match long {
        NO_TIMERS => ("no timers yet", "timer"),
        NO_SCENES => ("no lighting scenes yet", "scenes"),
        NO_MEDIA => ("no media yet", "media"),
        NOT_ASKED => ("not asked yet", ""),
        NO_MACROS => ("no macros yet", "macro"),
        NOTHING_YET => ("none yet", "agents"),
        READ_ONLY => ("read only", ""),
        NO_OTHER | "There is no variable of this kind yet." => ("no other variable", "variable"),
        NEEDS_VALUES => ("not known here yet", ""),
        NO_FRACTIONS => ("whole numbers only", ""),
        t if t.starts_with("Nothing can be ") => ("nothing connected", "connections"),
        _ => ("not possible", ""),
    }
}
const NO_TIMERS: &str = "There are no timers. Add one in the Timer agent first.";
const NO_SCENES: &str = "There are no lighting scenes yet.";
const NO_MACROS: &str = "There are no macros yet. Add one first.";
const NO_MEDIA: &str = "This room has no album, playlist, channel or movie to choose from. They are kept on the controller: add them on the Media page, then they show here.";
const NOT_ASKED: &str = "This room was not asked yet what it can play. Ask for its actions first.";
const READ_ONLY: &str = "This variable is read-only: its driver sets it.";
const NO_OTHER: &str = "There is no other variable of this kind.";
/// A list that picks one entry of an agent: `what` it is ("timer"). Nobody but the user says which one.
fn one_of(what: &str, name: &str, options: Vec<(String, String)>) -> Value {
    let title: String = what.split(' ').map(|w| format!(" {}{}", w[..1].to_uppercase(), &w[1..])).collect();
    let mut f = list_field(name, &format!("Select{title}"), options);
    f["pick"] = json!(what);
    f
}

const NEEDS_VALUES: &str =
    "It takes values, and this program does not know yet how Composer sends them for this kind of device.";

fn device_options(p: &Proj) -> Vec<(String, String)> { items_of_type(p, 7) }
/// What can be selected in a room: it says so itself. What its lines have already stays in the list.
fn sources(p: &Proj, room: i64, video: bool) -> Vec<(String, String)> {
    let all = device_options(p);
    let Some(said) = p.setups.get(&room).map(|s| if video { &s.1 } else { &s.0 }) else { return all };
    let mut ids: Vec<String> = said.iter("source").map(|s| text_of(s, "id").to_string()).collect();
    ids.extend(stored_for(p, room).into_iter().flat_map(|c| c.params).filter(|x| x.name.eq_ignore_ascii_case("deviceid")).map(|x| x.value));
    all.into_iter().filter(|d| ids.contains(&d.0)).collect()
}
fn items_of_type(p: &Proj, ty: i64) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = p
        .items
        .all()
        .into_iter()
        .filter(|n| n.item_type == ty)
        .map(|n| (n.id.to_string(), p.names.device_path(n.id)))
        .collect();
    v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    v
}

/// What our own lists have for an item. Lines have what a device no longer offers, so those stay in it.
fn rows_of(p: &Proj, id: i64) -> Vec<crate::proxies::Row> {
    let mut o = match p.items.by_id(id) {
        Some(n) if n.item_type == 9 => crate::agents::rows(p, driver_of(n)),
        _ => crate::proxies::rows(&p.decl, &p.setups, id),
    };
    // Whom to call and which rooms there are, only the project knows.
    match crate::proxies::control(&p.decl, id).as_str() {
        "intercom" => o.extend(crate::screens::calls(p, id)),
        "control4_digitalaudio" => o.extend(crate::hardware::sessions(p, &stored_for(p, id))),
        _ => {}
    }
    crate::proxies::keyed(&mut o);
    o
}
/// What a line needs and is no longer there, besides devices and variables: the timer, the scene, the button, ..
pub(crate) fn entry_gone(p: &Proj, device: i64, xml: &str) -> Option<&'static str> {
    let (n, c) = (p.items.by_id(device)?, crate::model::parse_cmdcond(xml)?);
    let file = driver_of(n);
    if p.agents.silent.contains(&file) { return None }
    let get = |k: &str| c.params.iter().find(|x| x.name.eq_ignore_ascii_case(k) && x.variable.is_none()).map(|x| x.value.trim());
    // What a room was told to play is taken off the controller without a word to the script.
    if n.item_type == 8 {
        if !matches!(c.name.as_str(), "SELECT_AUDIO_MEDIA" | "SELECT_VIDEO_MEDIA") { return None }
        let (has, kind, id) = (p.playable(device)?, get("type")?, get("mediaid")?.parse::<i64>().ok()?);
        // Rooms are only asked for these five. Of a single song nobody knows whether it is still there.
        if !MEDIA.iter().any(|m| m.0 == kind) { return None }
        return (!has.iter().any(|x| x.kind == kind && x.id == id)).then_some("an album, playlist, station or movie");
    }
    let left = |l: &[(i64, String)], k: &str| get(k).is_some_and(|v| !l.iter().any(|e| e.0.to_string() == v));
    let no_item = |v: &str| v.split(',').filter_map(|x| x.trim().parse::<i64>().ok()).any(|i| i > 0 && p.items.by_id(i).is_none());
    if n.item_type != 9 {
        let asks = |e: Option<&Element>, kinds: &[&str]| e.is_some_and(|e| kinds.contains(&text_of(e, "type")));
        let own = declared_config(&p.decl.data, device, "commands", "command").into_iter().filter(|d| text_of(d, "name") == c.name).flat_map(|d| d.iter("param"));
        for x in own { if asks(Some(x), &["DEVICE_SELECTOR"]) && get(text_of(x, "name")).is_some_and(no_item) { return Some("a device or room") } }
        let own = declared_config(&p.decl.data, device, "conditionals", "conditional").into_iter().find(|d| text_of(d, "name") == c.name);
        if c.tag == "deviceconditional" && asks(own, &["ROOM", "DEVICE"]) && get("VALUE").is_some_and(no_item) { return Some("a device or room") }
        let what = match crate::proxies::control(&p.decl, device).as_str() { "keypad_proxy" => "a button", "light_v2" => "a preset", _ => return None };
        return rows_of(p, device).iter().any(|r| r.gone(&c)).then_some(what);
    }
    let a = &p.agents;
    let run = RUN.iter().find(|r| r.0 == file);
    match file {
        "control4_agent_timer.c4i" => left(&a.timers, "id").then_some("a timer"),
        "control4_agent_adv_lighting.c4i" => left(&a.scenes, "SCENE_ID").then_some("a lighting scene"),
        _ if let Some(r) = run => left(a.run_list(r.1), r.3).then_some(match r.1 { "macro.run" => "a macro", "push.send" => "a push message", _ => "an announcement" }),
        _ => crate::agents::entry(file).filter(|_| rows_of(p, device).iter().any(|r| r.gone(&c))),
    }
}
/// Why this item cannot be told to do this, although its line could be written: a light that cannot dim has no brightness.
/// Such a line is only known for scripts that have it already. `fresh`: also when one of its scripts has it.
pub(crate) fn not_for(p: &Proj, id: i64, key: &str, fresh: bool) -> Option<String> {
    if !["px:", "pxc:", "light."].iter().any(|k| key.starts_with(k)) { return None }
    let id = half(p, id, key);
    let r = rows_of(p, id).into_iter().find(|r| r.key == key)?;
    let why = r.no?;
    if !why.is_empty() { return Some(why.to_string()) }
    (fresh || !stored_for(p, id).iter().any(|c| r.values(c).is_some())).then(|| format!("{} cannot do that.", p.names.device_path(id)))
}
const NOTHING_YET: &str = "There is nothing in this agent's list yet. Add one on its page first.";
/// Puts in the variables to choose from.
fn with_variables(p: &Proj, r: &mut crate::proxies::Row) {
    for x in &mut r.params {
        if let Kind::Variable(types) = x.kind {
            let mut l: Vec<(String, String)> = p.vars.iter().filter(|v| types.contains(&v.var_type) && !v.hidden).map(|v| (format!("{},{}", v.device_id, v.variable_id), p.names.var_path(v.device_id, v.variable_id))).collect();
            l.sort_by_key(|v| v.1.to_lowercase());
            x.kind = Kind::List(l);
        }
    }
}
/// Every command and condition the scripts have for a device.
fn stored_for(p: &Proj, id: i64) -> Vec<crate::model::CmdCond> {
    fn walk(l: &[crate::script::Line], id: i64, out: &mut Vec<crate::model::CmdCond>) {
        for s in l {
            out.extend(std::iter::once(s).chain(&s.expr).filter(|s| s.device == id).filter_map(|s| crate::model::parse_cmdcond(&s.xml)));
            walk(&s.steps, id, out);
        }
    }
    let mut out = vec![];
    for e in p.code.iter() { walk(&e.steps, id, &mut out) }
    out
}

/// The conditions the driver of a device brings itself.
fn own_conditions(p: &Proj, id: i64) -> Vec<crate::proxies::Row> {
    declared_config(&p.decl.data, id, "conditionals", "conditional").into_iter().map(|c| crate::proxies::declared(c, &|room| items_of_type(p, if room { 8 } else { 7 }))).filter(|r| !r.name.is_empty()).collect()
}

/// The devices, rooms or variables a driver lets one pick for a value of its command, and how they stand in it.
fn selects(p: &Proj, prm: &Element) -> Option<Vec<(String, String)>> {
    let kind = text_of(prm, "type");
    if kind == "VARIABLE_SELECTOR" {
        let want = ["string", "number", "float", "boolean"].iter().position(|w| *w == text_of(prm, "variabletype")).map(|i| i as i64 + 1);
        let of = |v: &&Variable| match text_of(prm, "variabletype") { "user" => v.device_id == 100_001, _ => want.is_none_or(|w| v.var_type == w) };
        return Some(p.vars.iter().filter(of).map(|v| (format!("{},{}", v.device_id, v.variable_id), p.names.var_path(v.device_id, v.variable_id))).collect());
    }
    if kind != "DEVICE_SELECTOR" { return None }
    // It names the files it wants: of the part, or of the device the part belongs to.
    let files: Vec<&str> = prm.child("items").map(|i| i.children_named("item").map(|x| x.text.trim()).collect()).unwrap_or_default();
    let fits = |n: &&ItemNode| match n.item_type {
        8 => files.contains(&"roomdevice.c4i"),
        7 => files.contains(&driver_of(n)) || p.items.by_id(n.parent).is_some_and(|d| d.item_type == 6 && files.contains(&driver_of(d))),
        _ => false,
    };
    let mut l: Vec<_> = p.items.all().into_iter().filter(fits).map(|n| (n.id.to_string(), p.names.device_path(n.id))).collect();
    l.sort_by_key(|x| x.1.to_lowercase());
    Some(l)
}

/// A value its driver lets one browse for (`CUSTOM_SELECT:<function>`): the function that answers, and how it can be searched as
/// `(key, label)`; `None`: its file names no search. Composer reads the same (`ParameterCustomSelect`).
pub(crate) fn browsed(prm: &Element) -> Option<(String, Option<Vec<(String, String)>>)> {
    let f = text_of(prm, "type").strip_prefix("CUSTOM_SELECT:")?.trim();
    if f.is_empty() { return None }
    let ways = prm.child("search").map(|s| s.iter("filter").map(|x| { let t = x.text.trim().to_string(); (x.attr("name").filter(|n| !n.is_empty()).map_or_else(|| t.clone(), str::to_string), t) }).collect());
    Some((f.to_string(), ways))
}
pub(crate) fn browsed_of(p: &Proj, device: i64, command: &str, param: &str) -> Option<(String, Option<Vec<(String, String)>>)> {
    let c = find_decl(declared_config(&p.decl.data, device, "commands", "command"), command)?;
    c.child("params")?.children_named("param").find(|x| text_of(x, "name") == param).and_then(browsed)
}
/// The list in a notice of a driver, when it is the answer with this number. `Err`: the driver says why there is none.
pub(crate) fn browse_answer(root: &Element, seq: &str) -> Option<AreaResult<Element>> {
    let c = root.iter("devicecommand").find(|c| c.child_text("command").is_some_and(|n| n.trim() == "CUSTOM_SELECT_DATA"))?;
    let of = |name: &str| c.iter("param").find(|x| x.child_text("name").is_some_and(|n| n.trim() == name)).and_then(|x| x.child("value"));
    if of("SEQ")?.text_content().trim() != seq { return None }
    if let Some(e) = of("ERROR").map(|e| e.text_content().trim().to_string()).filter(|e| !e.is_empty()) { return Some(Err(AreaError::fault("GET_CUSTOM_SELECT_DATA", format!("The driver cannot show its list: {e}")))) }
    let data = of("DATA")?;
    // The list stands in it as text; a Director that hands it over as a tree is read too.
    let list = data.iter("list").next().cloned().or_else(|| Element::parse(data.text_content().trim()).ok().filter(|l| l.name == "list"));
    Some(list.ok_or_else(|| AreaError::fault("GET_CUSTOM_SELECT_DATA", "The driver sent a list this program cannot read. Type the value instead.")))
}
/// `<list back=".." searchable=".."><item folder="true" selectable="true"><text/><value/></item></list>` as Composer reads it.
pub(crate) fn browse_json(list: &Element, now: &str) -> Value {
    let yes = |e: &Element, k: &str| e.attr(k).is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    let items: Vec<Value> = list.children_named("item").map(|i| {
        let (text, value) = (text_of(i, "text"), text_of(i, "value"));
        let folder = yes(i, "folder");
        // A folder is only a choice when it says so; anything else needs a value.
        json!({ "text": if text.is_empty() { value } else { text }, "value": value, "folder": folder, "selectable": !value.is_empty() && (!folder || yes(i, "selectable")), "current": !now.is_empty() && value == now })
    }).collect();
    json!({ "items": items, "back": list.attr("back"), "searchable": list.attr("searchable").is_none_or(|v| !v.trim().eq_ignore_ascii_case("false")) })
}
/// What a stored sentence says where its description has a value: "Play PARAM1 on NAME" and "Play  Blue Hour on NAME" give
/// "Blue Hour" for the first value. A line keeps the text of a browsed value only there.
fn said_values(desc: &str, names: &[&str], display: &str) -> Vec<Option<String>> {
    let mut pattern = regex::escape(desc);
    for (i, name) in names.iter().enumerate().rev() {
        let group = format!(" ?(?P<v{i}>.*?)");
        for word in [regex::escape(&format!("PARAM{{{name}}}")), format!("PARAM{}", i + 1)] {
            if pattern.contains(&word) { pattern = pattern.replacen(&word, &group, 1).replace(&word, ".*?"); break }
        }
    }
    let Some(c) = regex::Regex::new(&format!("^{pattern}$")).ok().and_then(|r| r.captures(display.trim()).map(|c| (0..names.len()).map(|i| c.name(&format!("v{i}")).map(|m| m.as_str().trim().to_string()).filter(|t| !t.is_empty())).collect::<Vec<_>>())) else { return vec![None; names.len()] };
    c
}

fn dw_param_field(p: &Proj, prm: &Element) -> Value {
    let name = text_of(prm, "name");
    let ty = text_of(prm, "type");
    let default = text_of(prm, "default");
    let mut f = match ty {
        "LIST" => {
            let opts: Vec<(String, String)> = prm
                .child("items")
                .map(|i| i.children_named("item").map(|x| x.text.trim().to_string()).collect::<Vec<_>>())
                .unwrap_or_default()
                .into_iter()
                .map(|x| (x.clone(), x))
                .collect();
            list_field(name, name, opts)
        }
        "DYNAMIC_LIST" => field(name, name, "dynamic_list"),
        "COLOR_SELECTOR" => field(name, name, "color"),
        // The variable itself is meant here, and its value there.
        "VARIABLE_SELECTOR_VALUE" => json!({ "name": name, "label": name, "type": "variable", "default": { "variable": null } }),
        "DEVICE_SELECTOR" | "VARIABLE_SELECTOR" => {
            let mut f = list_field(name, name, selects(p, prm).unwrap_or_default());
            if text_of(prm, "multiselect").eq_ignore_ascii_case("true") { f["type"] = json!("several") }
            f
        }
        "RANGED_INTEGER" | "RANGED_FLOAT" => json!({
            "name": name, "label": name, "type": if ty == "RANGED_INTEGER" { "int" } else { "float" },
            "min": text_of(prm, "minimum").parse::<f64>().ok(),
            "max": text_of(prm, "maximum").parse::<f64>().ok(),
        }),
        "INTEGER" => field(name, name, "int"),
        "FLOAT" => field(name, name, "float"),
        // Chosen in a window that asks the driver (op custom_list). Its text is kept beside the value, as "<name>:text".
        _ if browsed(prm).is_some() => {
            let mut f = field(name, name, "browse");
            if let Some((_, Some(ways))) = browsed(prm) { (f["search"], f["filters"]) = (json!(true), json!(ways.iter().map(|(k, t)| json!({ "value": k, "label": t })).collect::<Vec<_>>())) }
            f
        }
        _ => field(name, name, "text"),
    };
    if !default.is_empty() {
        f["default"] = json!(default);
    }
    if ty == "COLOR_SELECTOR" && default.is_empty() { f["default"] = json!("0,0,255") }
    f["allow_variable"] = json!(!ty.ends_with("_SELECTOR") && !ty.ends_with("_VALUE") && browsed(prm).is_none());
    f["declared_type"] = json!(ty);
    f
}

/// A driver takes a color as three numbers, "255,160,60". Written as on a web page, "#ffa03c", it is turned into them.
fn red_green_blue(s: &str) -> Option<String> {
    let t = s.trim().trim_start_matches('#');
    let l: Vec<u8> = if t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit()) { (0..3).map(|i| u8::from_str_radix(&t[i * 2..i * 2 + 2], 16).ok()).collect::<Option<_>>()? } else { t.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()? };
    if let [r, g, b] = l[..] { Some(format!("{r},{g},{b}")) } else { None }
}

fn actions_of_item(p: &Proj, n: &ItemNode, out: &mut Vec<Act>) {
    let id = n.id;
    let file = driver_of(n);

    if n.item_type == 8 {
        let (audio, video) = (sources(p, id, false), sources(p, id, true));
        let some = |a: Act, l: &[(String, String)], done: &str| if l.is_empty() { a.off(&format!("Nothing can be {done} in this room yet. Connect it first.")) } else { a };
        out.push(Act::cmd("room.off", "Turn the Room Off (audio and video)", "Room", id));
        out.push(some(Act::cmd("room.audio", "Select an Audio Device", "Room", id).with(vec![list_field("device", "Audio device", audio.clone())]), &audio, "listened to"));
        out.push(some(Act::cmd("room.video", "Select a Video Device", "Room", id).with(vec![list_field("device", "Video device", video.clone())]), &video, "watched"));
        let mut keys: Vec<(String, String)> = Vec::new();
        for (label, mode, _, _) in ROOM_KEYS {
            let k = if mode.is_empty() { label.to_string() } else { format!("{label}|{mode}") };
            let l = match *mode {
                "" => label.to_string(),
                "pulse" => format!("{label} (pulse)"),
                "start" => format!("{label} (start)"),
                _ => format!("{label} (stop)"),
            };
            keys.push((k, l));
        }
        keys.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        // A room has no volume of its own to set. The device at its volume connection has.
        for dev in p.volumes.get(&id).into_iter().flatten() {
            for r in rows_of(p, *dev).into_iter().filter(|r| !r.cond && r.is_about("SET_VOLUME_LEVEL") && r.no.is_none()) {
                out.push(Act::cmd(r.key.clone(), format!("Set the Volume ({})", p.names.item_name(*dev).unwrap_or("")), "Room", *dev).also("volume level of the room").with(r.fields()));
            }
        }
        out.push(Act::cmd("room.key", "Commands (volume, channel, menu ...)", "Room", id).also("send a remote command").with(vec![{ let mut f = list_field("key", "Command", keys); f["pick"] = json!("command"); f }]));
        // Composer's "Select Media": what its window "Browse For Media" lists is what the room itself says it has.
        let plays = p.playable(id);
        let choices: Vec<(String, String)> = plays.iter().flat_map(|l| l.iter()).map(|m| (format!("{}:{}", m.kind, m.id), m.said())).collect();
        let none = choices.is_empty();
        let media = Act::cmd("room.media", "Select Media", "Room", id).also("album playlist station channel movie play radio").with(vec![one_of("media", "media", choices)]);
        out.push(match plays {
            None => media.off(NOT_ASKED),
            Some(_) if none => media.off(NO_MEDIA),
            _ => media,
        });

        let tf = || pairs(&[("TRUE", "true"), ("FALSE", "false")]);
        out.push(Act::cond("room.power", "Room power", "Room", id).with(vec![list_field("state", "Is", pairs(&[("ON", "on"), ("OFF", "off")]))]));
        out.push(
            Act::cond("room.volume", "Current volume", "Room", id)
                .with(vec![logic_field(), int_field("level", "Volume", 0, 100, 50, "")]),
        );
        out.push(Act::cond("room.muted", "Muted", "Room", id).with(vec![list_field("state", "Is", tf())]));
        out.push(Act::cond("room.innav", "In navigation", "Room", id).with(vec![list_field("state", "Is", tf())]));
        out.push(Act::cond("room.defaultvol", "Using default volumes", "Room", id).with(vec![list_field("state", "Is", tf())]));
        out.push(Act::cond("room.linked", "Media scene active", "Room", id).with(vec![list_field("state", "Is", tf())]));
        let isnot = || pairs(&[("IS", "is"), ("IS NOT", "is not")]);
        out.push(some(Act::cond("room.audio_is", "Audio Device Selected", "Room", id).also("selected audio device").with(vec![list_field("state", "", isnot()), list_field("device", "Device", audio.clone())]), &audio, "listened to"));
        out.push(some(Act::cond("room.video_is", "Video Device Selected", "Room", id).also("selected video device").with(vec![list_field("state", "", isnot()), list_field("device", "Device", video.clone())]), &video, "watched"));
        return;
    }

    if file == "control4_agent_timer.c4i" {
        let timers: Vec<(String, String)> = p.agents.timers.iter().map(|(i, n)| (i.to_string(), n.clone())).collect();
        for (cmd, label) in [
            ("StartTimer", "Start Timer"),
            ("StopTimer", "Stop Timer"),
            ("RestartTimer", "Restart Timer"),
            ("ResetTimer", "Reset Timer"),
            ("PauseTimer", "Pause Timer"),
            ("ResumeTimer", "Resume Timer"),
        ] {
            let mut a = Act::cmd(format!("timer.{cmd}"), label, "Timer", id).with(vec![one_of("timer", "timer", timers.clone())]);
            if timers.is_empty() {
                a = a.off(NO_TIMERS);
            }
            out.push(a);
        }
        let none = NO_TIMERS;
        let mut a = Act::cmd("timer.interval", "Change Interval", "Timer", id).also("change how long a timer runs").with(vec![
            one_of("timer", "timer", timers.clone()),
            int_field("amount", "To", 1, 86400, 5, ""),
            list_field("unit", "", pairs(&[("minutes", "minutes"), ("seconds", "seconds"), ("hours", "hours")])),
        ]);
        let mut c = Act::cond("timer.is", "Timer is ...", "Timer", id).also("state of a timer").with(vec![
            one_of("timer", "timer", timers.clone()),
            list_field("state", "", TIMER_TESTS.iter().map(|(t, l)| (t.to_string(), l.to_string())).collect()),
        ]);
        if timers.is_empty() {
            a = a.off(none);
            c = c.off(none);
        }
        out.push(a);
        out.push(c);
        return;
    }

    if let Some((_, key, _, _, _, label, _)) = RUN.iter().find(|r| r.0 == file) {
        let list = p.agents.run_list(key);
        let what = match *key { "macro.run" => "macro", "push.send" => "push notification", _ => "announcement" };
        let mut a = Act::cmd(*key, *label, "Commands", id).also(match what { "macro" => "run a macro", "announcement" => "play an announcement", _ => "" }).with(vec![one_of(what, "id", list.iter().map(|(i, n)| (i.to_string(), n.clone())).collect())]);
        if list.is_empty() {
            a = a.off(if what == "macro" { NO_MACROS } else { NOTHING_YET });
        }
        out.push(a);
        return;
    }
    if file == crate::agents::EMAIL {
        let l = crate::agents::mails(p);
        let none = l.is_empty();
        let a = Act::cmd("email.send", "Send an email of this agent", "Messages", id).with(vec![one_of("email", "id", l)]);
        out.push(if none { a.off(NOTHING_YET) } else { a });
        out.push(Act::cmd("email.write", "Write an email", "Messages", id).with(vec![field("to", "To", "text"), field("subject", "Subject", "text"), field("body", "Message", "text")]));
        return;
    }

    if file == "control4_agent_adv_lighting.c4i" {
        let scenes: Vec<(String, String)> = p.agents.scenes.iter().map(|(i, n)| (i.to_string(), n.clone())).collect();
        for (cmd, label) in [
            ("ACTIVATE_SCENE", "Activate a lighting scene"),
            ("DEACTIVATE_SCENE", "Deactivate a lighting scene"),
            ("TOGGLE_SCENE", "Toggle a lighting scene"),
        ] {
            let mut a = Act::cmd(format!("scene.{cmd}"), label, "Lighting scenes", id).with(vec![one_of("scene", "scene", scenes.clone())]);
            if scenes.is_empty() {
                a = a.off(NO_SCENES);
            }
            out.push(a);
        }
    }

    if file == "control4_agent_scheduler.c4i" {
        out.push(Act::cond("sched.day", "Day time", "Time", id).also("it is day time"));
        out.push(Act::cond("sched.night", "Night time", "Time", id).also("it is night time"));
        out.push(Act::cond("sched.compare", "Time", "Time", id).also("time of day").with(vec![
            list_field("op", "Is", TIME_OPS.iter().map(|(s, _)| (s.to_string(), s.to_string())).collect()),
            field("time", "Time", "time"),
        ]));
        out.push(
            Act::cond("sched.between", "Time Between", "Time", id).also("time is between")
                .with(vec![field("from", "From", "time"), field("to", "To", "time")]),
        );
        out.push(Act::cond("sched.within", "Time Within Minutes of Sunrise or Sunset", "Time", id).also("time is near sunrise or sunset").with(vec![
            int_field("minutes", "Within", 0, 720, 30, "minutes"),
            list_field(
                "astro",
                "",
                pairs(&[("0", "before sunrise"), ("1", "after sunrise"), ("2", "before sunset"), ("3", "after sunset")]),
            ),
        ]));
        let isnt = || list_field("op", "", pairs(&[("=", "is"), ("!=", "is not")]));
        let ops = || list_field("op", "Is", TIME_OPS.iter().map(|(s, _)| (s.to_string(), s.to_string())).collect());
        let mut days = pairs(&[("2,3,4,5,6", "a weekday (Monday to Friday)"), ("1,7", "in the weekend")]);
        days.extend(DAYS.iter().enumerate().map(|(i, d)| ((i + 1).to_string(), d.to_string())));
        out.push(Act::cond("sched.weekday", "Day", "Calendar", id).also("day of the week").with(vec![isnt(), list_field("days", "Day", days)]));
        out.push(Act::cond("sched.monthday", "Day of the month", "Calendar", id).with(vec![ops(), int_field("day", "Day", 1, 31, 1, "")]));
        out.push(Act::cond("sched.date", "Date", "Calendar", id).with(vec![ops(), date_field("date", "Date")]));
        out.push(Act::cond("sched.dates", "Date Between", "Calendar", id).also("date is between").with(vec![date_field("from", "From"), date_field("to", "To")]));
        out.push(Act::cond("sched.month", "Month", "Calendar", id).with(vec![isnt(), list_field("months", "Month", MONTHS.iter().enumerate().map(|(i, m)| ((i + 1).to_string(), m.to_string())).collect())]));
        out.push(Act::cond("sched.year", "Year", "Calendar", id).with(vec![ops(), int_field("year", "Year", 2000, 2100, i64::from(chrono::Datelike::year(&chrono::Local::now())), "")]));
        return;
    }

    let mut own = rows_of(p, id);
    // For these our list is the whole list.
    let kind = crate::proxies::control(&p.decl, id);
    let whole = !own.is_empty() && (n.item_type == 9 || kind == "keypad_proxy" || crate::av::knows(&kind));
    let mut has: Option<Vec<crate::model::CmdCond>> = None;
    for r in &mut own {
        if r.no == Some("") && !has.get_or_insert_with(|| stored_for(p, id)).iter().any(|c| r.values(c).is_some()) { continue }
        with_variables(p, r);
        let label = name_in(&r.label, &n.name);
        let a = if r.cond { Act::cond(r.key.clone(), label, r.group, id) } else { Act::cmd(r.key.clone(), label, r.group, id) }.with(r.fields());
        out.push(match r.no {
            Some(why) if !why.is_empty() => a.off(why),
            _ if r.params.iter().any(|x| matches!(&x.kind, Kind::List(l) if l.is_empty())) => a.off(if n.item_type == 9 { NOTHING_YET } else { "There is no variable of this kind yet." }),
            _ => a,
        });
    }
    let ours = |cond: bool, name: &str| own.iter().any(|r| r.cond == cond && r.is_about(name));
    // The file of a light lists what any light can be told. What needs a value and is not in our list is not for this one.
    let others = |desc: &str| !own.is_empty() && (desc.contains("BTN_NAME") || kind.starts_with("light") && has_placeholder(desc));
    for c in declared(&p.decl.data, id, "commands", "command") {
        let name = text_of(c, "name");
        let desc = text_of(c, "description");
        // The controller goes to full brightness instead of the preset.
        if name.is_empty() || whole || ours(false, name) || others(desc) || name == "RAMP_TO_PRESET" {
            continue;
        }
        let label = if desc.is_empty() { name.to_string() } else { name_in(desc, &n.name) };
        let mut a = Act::cmd(format!("cmd:{name}"), label, "Commands", id);
        if has_placeholder(desc) {
            a = a.off(NEEDS_VALUES);
        }
        out.push(a);
    }
    for c in declared_config(&p.decl.data, id, "commands", "command") {
        let name = text_of(c, "name");
        if name.is_empty() {
            continue;
        }
        let mut desc = text_of(c, "description").to_string();
        for (i, x) in c.child("params").into_iter().flat_map(|ps| ps.children_named("param")).enumerate().collect::<Vec<_>>().into_iter().rev() {
            let name = text_of(x, "name");
            desc = desc.replace(&format!("PARAM{{{name}}}"), &format!("[{name}]")).replace(&format!("PARAM{}", i + 1), &format!("[{name}]"));
        }
        let fields: Vec<Value> = c
            .child("params")
            .map(|ps| ps.children_named("param").map(|x| dw_param_field(p, x)).collect())
            .unwrap_or_default();
        let label = if desc.is_empty() { name.to_string() } else { format!("{name}: {}", name_in(&desc, &n.name)) };
        out.push(Act::cmd(format!("dw:{name}"), label, "Driver commands", id).with(fields));
    }
    for c in declared(&p.decl.data, id, "conditionals", "conditional") {
        let name = text_of(c, "name");
        let desc = text_of(c, "description");
        if name.is_empty() || whole || ours(true, name) || others(desc) {
            continue;
        }
        let label = if desc.is_empty() { name.to_string() } else { name_in(desc, &n.name) };
        let mut a = Act::cond(format!("cond:{name}"), label, "Conditionals", id);
        if has_placeholder(desc) {
            a = a.off(NEEDS_VALUES);
        }
        out.push(a);
    }
    for r in own_conditions(p, id) { out.push(Act::cond(r.key.clone(), name_in(&r.label, &n.name), r.group, id).with(r.fields())) }
}

/// Tried on 4.3.0, with every word for the type: 7.5 + 2.6 from another variable is 9, and 7.5 is not larger than 7.2.
const NO_FRACTIONS: &str = "The controller drops everything behind the point when it calculates with another variable. With a fixed value it is right.";
/// A variable takes the value of another one of its kind; text takes anything, and a decimal a whole number. Tried on 4.3.0.
fn copies(to: i64, from: i64) -> bool { to == from || to == 1 && (1..=4).contains(&from) || to == 3 && from == 2 }

fn variable_actions(p: &Proj, device: i64, vid: i64, out: &mut Vec<Act>) {
    let Some(var) = p.vars.iter().find(|v| v.device_id == device && v.variable_id == vid) else { return };
    let ro = var.readonly;
    let ro_reason = READ_ONLY;
    let tf = pairs(&[("1", "True"), ("0", "False")]);
    let others = |fits: &dyn Fn(i64) -> bool| -> Vec<(String, String)> {
        p.vars.iter().filter(|v| fits(v.var_type) && !(v.device_id == device && v.variable_id == vid)).map(|v| (format!("{},{}", v.device_id, v.variable_id), p.names.var_path(v.device_id, v.variable_id))).collect()
    };
    let none = NO_OTHER;
    match var.var_type {
        4 => {
            let same = others(&|t| t == 4);
            let mut set = Act::cmd("var.set", "Set to True or False", "Variable", device).also("set to value").with(vec![list_field("value", "Value", tf.clone())]);
            let mut tog = Act::cmd("var.toggle", "Toggle", "Variable", device);
            let mut copy = Act::cmd("var.copy", "Set to Value of", "Variable", device).also("set to the value of another variable").with(vec![list_field("source", "Variable", same.clone())]);
            let mut cmp = Act::cond("var.cmp", "Is (= != < > <= >=) the value of", "Variable", device).also("compare with another variable").with(vec![list_field("op", "Is", pairs(&[("==", "="), ("!=", "!=")])), list_field("source", "Variable", same.clone())]);
            if same.is_empty() { copy = copy.off(none); cmp = cmp.off(none) }
            if ro {
                set = set.off(ro_reason);
                tog = tog.off(ro_reason);
                copy = copy.off(ro_reason);
            }
            out.extend([set, tog, copy, Act::cond("var.is", "Is", "Variable", device).with(vec![list_field("value", "Value", tf)]), cmp]);
        }
        1..=3 => {
            let same = others(&|t| t == var.var_type);
            let from = others(&|t| copies(var.var_type, t));
            let int = |name: &str, label: &str, default: i64| match var.var_type {
                2 => int_field(name, label, -2147483648, 2147483647, default, ""),
                3 => { let mut f = field(name, label, "float"); f["default"] = json!(default as f64); f }
                _ => field(name, label, "text"),
            };
            let compare = || if var.var_type == 1 { pairs(&[("==", "="), ("!=", "!=")]) } else { pairs(&[("==", "="), ("!=", "!="), ("<", "<"), (">", ">"), ("<=", "<="), (">=", ">=")]) };
            let with_var = || if var.var_type == 2 { compare() } else { pairs(&[("==", "="), ("!=", "!=")]) };
            let math = || pairs(&[("+", "add"), ("-", "subtract"), ("*", "multiply by"), ("/", "divide by")]);
            let mut acts = vec![Act::cmd("var.set", "Set to Value", "Variable", device).with(vec![int("value", "Value", 0)])];
            if var.var_type == 1 {
                acts.push(Act::cmd("var.append", "Add text at the end", "Variable", device).with(vec![int("value", "Text", 0)]));
            } else {
                acts.push(Act::cmd("var.add", "+  (add)", "Variable", device).with(vec![int("value", "Add", 1)]));
                acts.push(Act::cmd("var.math", "-  *  /  (subtract, multiply, divide)", "Variable", device).with(vec![list_field("op", "", math().split_off(1)), int("value", "Value", 1)]));
            }
            let mut copy = Act::cmd("var.copy", "Set to Value of", "Variable", device).also("set to the value of another variable").with(vec![list_field("source", "Variable", from.clone())]);
            let mut cmp = Act::cond("var.cmp", "Is (= != < > <= >=) the value of", "Variable", device).also("compare with another variable").with(vec![list_field("op", "Is", with_var()), list_field("source", "Variable", same.clone())]);
            if from.is_empty() { copy = copy.off(none) }
            if same.is_empty() { cmp = cmp.off(none) }
            acts.push(copy);
            if var.var_type != 1 {
                if !same.is_empty() {
                    let a = Act::cmd("var.mathvar", "+  -  *  /  the value of", "Variable", device).also("calculate with another variable").with(vec![list_field("op", "", math()), list_field("source", "Variable", same)]);
                    acts.push(if var.var_type == 3 { a.off(NO_FRACTIONS) } else { a });
                }
                acts.push(Act::cmd("var.random", "Set to Random Value Between", "Variable", device).also("set to a random value").with(vec![int("min", "From", 0), int("max", "To", 100)]));
            }
            for a in acts.iter_mut() {
                if ro {
                    a.disabled = Some(ro_reason.to_string());
                }
            }
            out.append(&mut acts);
            out.push(Act::cond("var.is", "Is (= != < > <= >=) a value", "Variable", device).also("compare with a value").with(vec![list_field("op", "Is", compare()), int("value", "Value", 0)]));
            out.push(cmp);
        }
        _ => {
            out.push(
                Act::cmd("var.other", "Set this variable", "Variable", device)
                    .off("Only number, text and true/false variables can be programmed here so far."),
            );
        }
    }
}

/// What the Actions pane offers for a tree node (or for one variable of it).
pub fn actions_for(p: &Proj, id: i64, variable: Option<i64>) -> Vec<Value> {
    let mut out: Vec<Act> = Vec::new();
    if let Some(v) = variable {
        variable_actions(p, id, v, &mut out);
    } else if id == PROGRAMMING_CONTROL {
        // Composer's item of that name. And, Or and Comment belong to the script itself.
        return ["flow.delay", "flow.break", "flow.stop", "flow.else"].iter().filter_map(|k| { let mut a = flow_controls().as_array()?.iter().find(|a| a["key"] == *k)?.clone(); a["group"] = json!("Programming Control"); Some(a) }).collect();
    } else {
        for gid in p.group(id) {
            if let Some(n) = p.items.by_id(gid) {
                actions_of_item(p, n, &mut out);
            }
        }
    }
    out.into_iter().map(Act::json).collect()
}

/// The flow controls of the Script pane (Composer's "Programming Controls").
pub fn flow_controls() -> Value {
    json!([
        Act::cmd("flow.else", "Else", "Flow", 0).json(),
        Act::cmd("flow.break", "Break", "Flow", PROGRAMMING_CONTROL).json(),
        Act::cmd("flow.stop", "Stop", "Flow", PROGRAMMING_CONTROL).json(),
        Act::cmd("flow.delay", "Delay", "Flow", PROGRAMMING_CONTROL).with(vec![
            int_field("amount", "How long", 0, 86400000, 5, ""),
            list_field("unit", "", pairs(&[("seconds", "seconds"), ("milliseconds", "milliseconds"), ("minutes", "minutes"), ("hours", "hours")])),
        ]).json(),
        Act::cmd("flow.and", "And", "Flow", 0).json(),
        Act::cmd("flow.or", "Or", "Flow", 0).json(),
        Act::cmd("flow.comment", "Comment", "Flow", 0).with(vec![field("text", "Comment", "text")]).json(),
    ])
}

// ------------------------------------------------------------------------------ builder

/// One step ready to send: target device, type (1 action, 2 if, 3 while, 4 else, 5 comment), label, payload.
#[derive(Debug, Clone)]
pub struct Built {
    pub device: i64,
    pub kind: i64,
    pub display: String,
    pub xml: String,
}

fn vs<'a>(v: &'a Value, key: &str) -> AreaResult<&'a str> {
    v.get(key)
        .and_then(|x| x.as_str())
        .ok_or_else(|| AreaError::bad_request(format!("The value \"{key}\" is missing.")))
}

fn vi(v: &Value, key: &str) -> AreaResult<i64> {
    let x = v.get(key).ok_or_else(|| AreaError::bad_request(format!("The value \"{key}\" is missing.")))?;
    x.as_i64()
        .or_else(|| x.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))
        .or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))
        .ok_or_else(|| AreaError::bad_request(format!("The value \"{key}\" must be a whole number.")))
}

/// `"100001,324"`: a variable by its item and its own id.
pub fn pair(s: &str) -> Option<(i64, i64)> {
    s.split_once(',').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)))
}

/// Compare operators of a variable and their words.
pub const COMPARE: [(&str, &str); 6] = [
    ("==", "EQUAL TO"),
    ("!=", "NOT EQUAL TO"),
    ("<", "LESS THAN"),
    (">", "GREATER THAN"),
    ("<=", "LESS THAN OR EQUAL TO"),
    (">=", "GREATER THAN OR EQUAL TO"),
];

fn vf(v: &Value, key: &str) -> AreaResult<f64> {
    let x = v.get(key).ok_or_else(|| AreaError::bad_request(format!("The value \"{key}\" is missing.")))?;
    x.as_f64()
        .or_else(|| x.as_str().and_then(|s| s.trim().replace(',', ".").parse().ok()))
        .filter(|f| f.is_finite())
        .ok_or_else(|| AreaError::bad_request(format!("The value \"{key}\" must be a number.")))
}

/// `2026-12-24` as year, month, day.
fn date_of(t: &str) -> AreaResult<(i64, i64, i64)> {
    let n: Vec<i64> = t.trim().split('-').filter_map(|x| x.trim().parse().ok()).collect();
    match n[..] {
        [y, m, d] if (2000..=2100).contains(&y) && (1..=12).contains(&m) => {
            let last = match m { 2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29, 2 => 28, 4 | 6 | 9 | 11 => 30, _ => 31 };
            if (1..=last).contains(&d) { Ok((y, m, d)) } else { Err(AreaError::bad_request(format!("There is no day {d} in {}.", MONTHS[m as usize - 1]))) }
        }
        _ => Err(AreaError::bad_request(format!("\"{t}\" is not a date. Use year-month-day, for example 2026-12-24."))),
    }
}
fn date_said((y, m, d): (i64, i64, i64)) -> String {
    format!("{} {d}, {y}", MONTHS[m as usize - 1])
}
/// `"2,3"` as numbers from 1 to `max`, sorted, each once.
fn picks(t: &str, max: i64) -> AreaResult<Vec<i64>> {
    let mut v: Vec<i64> = t.split(',').map(|x| x.trim().parse().ok().filter(|n| (1..=max).contains(n))).collect::<Option<_>>().ok_or_else(|| AreaError::bad_request("Pick from the list."))?;
    v.sort();
    v.dedup();
    Ok(v)
}

fn in_range(n: i64, min: i64, max: i64, what: &str) -> AreaResult<i64> {
    if n < min || n > max {
        return Err(AreaError::bad_request(format!("{what} must be between {min} and {max}.")));
    }
    Ok(n)
}

fn minutes_of(t: &str) -> AreaResult<i64> {
    let bad = || AreaError::bad_request(format!("\"{t}\" is not a time. Use hours:minutes, for example 18:30."));
    let (h, m) = t.trim().split_once(':').ok_or_else(bad)?;
    let h: i64 = h.parse().map_err(|_| bad())?;
    let m: i64 = m.parse().map_err(|_| bad())?;
    if !(0..24).contains(&h) || !(0..60).contains(&m) {
        return Err(bad());
    }
    Ok(h * 60 + m)
}

fn clock(minutes: i64) -> String {
    let h = (minutes / 60) % 24;
    let m = minutes % 60;
    let (h12, ap) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{h12}:{m:02} {ap}")
}

fn conditional_xml(name: &str, logic: Option<&str>, params: &str) -> String {
    let mut s = format!("<deviceconditional owneridtype=\"\" owneriditem=\"-1\"><name>{}</name>", esc(name));
    if let Some(l) = logic {
        s.push_str(&format!("<conditional>{}</conditional>", esc(l)));
    }
    if !params.is_empty() {
        s.push_str(&format!("<params>{params}</params>"));
    }
    s.push_str("</deviceconditional>");
    s
}

fn logic_symbol(token: &str) -> AreaResult<&'static str> {
    LOGIC
        .iter()
        .find(|(t, _)| *t == token)
        .map(|(_, s)| *s)
        .ok_or_else(|| AreaError::bad_request("Pick how to compare (=, !=, <, >, <=, >=)."))
}

fn find_decl<'a>(rows: Vec<&'a Element>, name: &str) -> Option<&'a Element> {
    rows.into_iter().find(|c| text_of(c, "name") == name)
}

fn var_alias(device: i64, variable: i64) -> String {
    format!("VNAME:{device},{variable}")
}

/// A device and its only part are one row in the tree: the line goes to the half that has it.
pub(crate) fn half(p: &Proj, id: i64, key: &str) -> i64 {
    let both = p.group(id);
    let Some((kind, name)) = key.split_once([':', '.']).filter(|_| both.len() > 1) else { return id };
    let has = |id: &i64| match kind {
        "px" | "pxc" | "light" => rows_of(p, *id).iter().any(|r| r.key == key),
        "dwcond" => own_conditions(p, *id).iter().any(|r| r.key == key),
        "dw" => find_decl(declared_config(&p.decl.data, *id, "commands", "command"), name).is_some(),
        "cmd" => find_decl(declared(&p.decl.data, *id, "commands", "command"), name).is_some(),
        "cond" => find_decl(declared(&p.decl.data, *id, "conditionals", "conditional"), name).is_some(),
        _ => true,
    };
    if has(&id) { id } else { both.into_iter().find(has).unwrap_or(id) }
}
/// And back: the number of its row, as the page knows it.
pub(crate) fn row(p: &Proj, device: i64, key: &str) -> i64 {
    let r = p.group(device)[0];
    if r == device || half(p, r, key) == device { r } else { device }
}

/// Build one action. `variable` is set when the action is about a variable of `device`.
/// `as_loop` turns a conditional into a While.
pub fn build(p: &Proj, device: i64, variable: Option<i64>, key: &str, v: &Value, as_loop: bool) -> AreaResult<Built> {
    let device = if variable.is_some() { device } else { half(p, device, key) };
    let prefix = if as_loop { "While" } else { "If" };
    let cond_kind = if as_loop { 3 } else { 2 };
    let cmd = |xml: String, display: String| Ok(Built { device, kind: 1, display, xml });
    let cond = |xml: String, sentence: String| Ok(Built { device, kind: cond_kind, display: format!("{prefix} {sentence}"), xml });
    let item = || {
        p.items
            .by_id(device)
            .ok_or_else(|| AreaError::not_found(format!("There is no item {device} in the project.")))
    };
    let plain = |c: &str| device_command(c, "", "", "-1");

    // ---- flow controls
    match key {
        "flow.else" => {
            return Ok(Built { device: p.names.root, kind: 4, display: "Else".into(), xml: String::new() });
        }
        "flow.comment" => {
            let text = vs(v, "text")?.trim();
            if text.is_empty() {
                return Err(AreaError::bad_request("Write something in the comment."));
            }
            return Ok(Built { device: 0, kind: 5, display: text.split_whitespace().collect::<Vec<_>>().join(" "), xml: String::new() });
        }
        "flow.and" | "flow.or" => {
            return Err(AreaError::bad_request("And / Or joins a condition to an If or While. Use join_condition with that condition."));
        }
        "flow.stop" => {
            return Ok(Built { device: PROGRAMMING_CONTROL, kind: 1, display: "Stop".into(), xml: "<devicecommand><command>RETURN</command></devicecommand>".into() });
        }
        "flow.break" => {
            return Ok(Built { device: PROGRAMMING_CONTROL, kind: 1, display: "Break".into(), xml: "<devicecommand><command>BREAK</command></devicecommand>".into() });
        }
        "flow.delay" => {
            let (amount, unit) = (vf(v, "amount")?, vs(v, "unit")?);
            // Accept the unit in any case: "Seconds" and "seconds" are the same word, as light.ramp also allows now.
            let unit_lower = unit.to_ascii_lowercase();
            let unit = unit_lower.as_str();
            let one: i64 = match unit {
                "milliseconds" => 1,
                "seconds" => 1000,
                "minutes" => 60_000,
                "hours" => 3_600_000,
                _ => return Err(AreaError::bad_request("The delay unit must be milliseconds, seconds, minutes or hours.")),
            };
            // The controller counts a delay in milliseconds, in a number that ends near 23 days.
            let most = 2_000_000_000 / one;
            if amount < 0.0 { return Err(AreaError::bad_request(format!("A delay cannot be shorter than 0 {unit}."))) }
            if amount > most as f64 { return Err(AreaError::bad_request(format!("A delay can be {most} {unit} at most (23 days). For longer, start a timer or use the Scheduler."))) }
            // Composer's sentence has whole numbers only, so 1.5 seconds are 1500 milliseconds, as when it is typed.
            let ms = (amount * one as f64).round() as i64;
            let (amount, unit) = if amount.fract() == 0.0 { (amount as i64, unit) } else if (amount * one as f64 - ms as f64).abs() < 1e-6 { (ms, "milliseconds") } else { return Err(AreaError::bad_request("A delay is counted in whole milliseconds. Give a whole number of them.")) };
            let word = if amount == 1 { unit.trim_end_matches('s') } else { unit };
            return Ok(Built {
                device: PROGRAMMING_CONTROL,
                kind: 1,
                display: format!("delay {amount} {word}"),
                xml: format!("<devicecommand><command>DELAY</command><params>{}</params></devicecommand>", cmd_param("time", ms, "INT")),
            });
        }
        _ => {}
    }

    // ---- variables
    if let Some(vid) = variable {
        let var = p
            .vars
            .iter()
            .find(|x| x.device_id == device && x.variable_id == vid)
            .ok_or_else(|| AreaError::not_found(format!("There is no variable {vid} on item {device}.")))?;
        let me = format!("VNAME=\"{}\"", var_alias(device, vid));
        let is_bool = var.var_type == 4;
        let ty = match var.var_type {
            1 => "string",
            2 | 4 => "int",
            3 => "float",
            _ => return Err(AreaError::unsupported("Only number, text and true/false variables can be programmed here so far.")),
        };
        if var.readonly && !key.starts_with("var.is") && key != "var.cmp" {
            return Err(AreaError::bad_request("This variable is read-only: its driver sets it."));
        }
        // The value as it is stored, and as it is shown.
        let value = |name: &str| -> AreaResult<(String, String)> {
            Ok(match var.var_type {
                4 => { let n = (vi(v, name)? != 0) as i64; (n.to_string(), if n != 0 { "True".into() } else { "False".into() }) }
                2 => { let n = vi(v, name)?.to_string(); (n.clone(), n) }
                3 => { let f = vf(v, name)?; let t = f.to_string(); (t.clone(), t) }
                _ => {
                    let t = vs(v, name)?.to_string();
                    if t.contains(['&', '<', '>']) { return Err(AreaError::bad_request("The controller spoils the signs & < and > in a text variable. Leave them out.")) }
                    if t.contains('"') { return Err(AreaError::bad_request("Leave out the double quote sign: the label of the line is written between double quotes.")) }
                    (t.clone(), format!("'{t}'"))
                }
            })
        };
        let source = |any: bool| -> AreaResult<(i64, i64)> {
            let (sd, sv) = pair(vs(v, "source")?).ok_or_else(|| AreaError::bad_request("Pick the other variable."))?;
            let src = p.vars.iter().find(|x| x.device_id == sd && x.variable_id == sv).ok_or_else(|| AreaError::not_found("The other variable does not exist."))?;
            if src.var_type != var.var_type && !(any && copies(var.var_type, src.var_type)) { return Err(AreaError::bad_request("The two variables are not of the same kind.")) }
            Ok((sd, sv))
        };
        let step = |op: &str, params: &str, words: String| {
            cmd(format!("<devicecommand owneridtype=\"variable\" owneriditem=\"{vid}\" name=\"{op}\">{params}</devicecommand>"), format!("#!\"{words}\";{me}"))
        };
        let from_value = |x: &str| format!("<param name=\"value\" type=\"{ty}\">{x}</param>");
        let from_var = |(sd, sv): (i64, i64)| format!("<param name=\"variable\" type=\"{ty}\"/><param name=\"deviceid\" type=\"int\">{sd}</param><param name=\"variableid\" type=\"int\">{sv}</param>");
        let src_me = |(sd, sv): (i64, i64)| format!("{me};SRC_VNAME=\"{}\"", var_alias(sd, sv));
        let op_of = |all: bool| -> AreaResult<&'static str> {
            match vs(v, "op")? {
                "+" if all => Ok("+"),
                "-" => Ok("-"),
                "*" => Ok("*"),
                "/" => Ok("/"),
                _ => Err(AreaError::bad_request("Pick subtract, multiply or divide.")),
            }
        };
        let compare = || -> AreaResult<(&'static str, &'static str)> {
            let op = v.get("op").and_then(|x| x.as_str()).unwrap_or("==");
            COMPARE.iter().copied().find(|c| c.0 == op).filter(|c| var.var_type != 1 || matches!(c.0, "==" | "!=")).ok_or_else(|| AreaError::bad_request("Pick how to compare."))
        };
        let test = |op: &str, params: String, words: String, alias: String| {
            Ok(Built {
                device,
                kind: cond_kind,
                display: format!("#!\"{prefix} {{VNAME}} {words}\";{alias}"),
                xml: format!("<deviceconditional owneridtype=\"variable\" owneriditem=\"{vid}\" name=\"{}\">{params}</deviceconditional>", esc(op)),
            })
        };
        return match key {
            "var.set" => { let (x, said) = value("value")?; step("=", &from_value(&x), format!("{{VNAME}} = {said}")) }
            "var.append" if ty == "string" => { let (x, said) = value("value")?; step("+", &from_value(&x), format!("{{VNAME}} = {{VNAME}} + {said}")) }
            "var.add" if !is_bool && ty != "string" => { let (x, said) = value("value")?; step("+", &from_value(&x), format!("{{VNAME}} = {{VNAME}} + {said}")) }
            "var.math" if !is_bool && ty != "string" => {
                let (x, said) = value("value")?;
                let op = op_of(false)?;
                if op == "/" && x.parse::<f64>() == Ok(0.0) {
                    return Err(AreaError::bad_request("A number cannot be divided by 0."));
                }
                step(op, &from_value(&x), format!("{{VNAME}} = {{VNAME}} {op} {said}"))
            }
            "var.random" if matches!(var.var_type, 2 | 3) => {
                let (a, b) = if ty == "int" { (vi(v, "min")? as f64, vi(v, "max")? as f64) } else { (vf(v, "min")?, vf(v, "max")?) };
                if a >= b {
                    return Err(AreaError::bad_request("The first number must be the smaller one."));
                }
                step("rand", &from_value(&format!("{a},{b}")), format!("Set {{VNAME}} to a random value from {a} to {b}"))
            }
            "var.toggle" if is_bool => cmd(
                format!("<devicecommand owneridtype=\"variable\" owneriditem=\"{vid}\" name=\"toggle\"/>"),
                format!("#!\"Toggle {{VNAME}}\";{me}"),
            ),
            "var.copy" => {
                let src = source(true)?;
                cmd(
                    format!("<devicecommand owneridtype=\"variable\" owneriditem=\"{vid}\" name=\"=\">{}</devicecommand>", from_var(src)),
                    format!("#!\"Set {{VNAME}} to the value of {{SRC_VNAME}}\";{}", src_me(src)),
                )
            }
            "var.mathvar" if var.var_type == 2 => {
                let (src, op) = (source(false)?, op_of(true)?);
                cmd(
                    format!("<devicecommand owneridtype=\"variable\" owneriditem=\"{vid}\" name=\"{op}\">{}</devicecommand>", from_var(src)),
                    format!("#!\"{{VNAME}} = {{VNAME}} {op} {{SRC_VNAME}}\";{}", src_me(src)),
                )
            }
            "var.is" => {
                let (x, said) = value("value")?;
                let (op, words) = if is_bool { ("==", format!("is {said}")) } else { let c = compare()?; (c.0, format!("{} {said}", c.1)) };
                test(op, from_value(&x), words, me.clone())
            }
            "var.mathvar" if var.var_type == 3 => Err(AreaError::unsupported(NO_FRACTIONS)),
            "var.cmp" => {
                let (src, c) = (source(false)?, compare()?);
                // With another variable the controller only sees whole numbers, except for the same and not the same.
                if var.var_type != 2 && !matches!(c.0, "==" | "!=") { return Err(AreaError::bad_request("Two variables like these can only be compared as the same or not the same.")) }
                test(c.0, from_var(src), format!("{} {{SRC_VNAME}}", c.1), src_me(src))
            }
            _ => Err(AreaError::unsupported("That is not something this variable can do here.")),
        };
    }

    let n = item()?;
    let file = driver_of(n);

    if key.starts_with("px:") || key.starts_with("pxc:") || key.starts_with("light.") {
        let mut r = rows_of(p, device).into_iter().find(|r| r.key == key).ok_or_else(|| AreaError::not_found(format!("{} cannot do that.", n.name)))?;
        with_variables(p, &mut r);
        let (xml, text) = r.build(v)?;
        return if r.cond { cond(xml, text) } else { cmd(xml, text) };
    }

    if key.starts_with("dwcond:") {
        let r = own_conditions(p, device).into_iter().find(|r| r.key == key).ok_or_else(|| AreaError::not_found(format!("{} cannot do that.", n.name)))?;
        let (xml, text) = r.build(v)?;
        // A room or a device is stored by its number, so the sentence follows when it gets another name.
        if let Some(of) = ["RNAME", "DNAME"].into_iter().find(|a| text.contains(&format!("{{{a}}}"))) {
            return Ok(Built { device, kind: cond_kind, display: format!("#!\"{prefix} {text}\";{of}=\"{of}:{}\"", vi(v, "VALUE")?), xml });
        }
        return cond(xml, text);
    }

    // ---- declared commands and conditionals
    if let Some(name) = key.strip_prefix("cmd:") {
        let decl = find_decl(declared(&p.decl.data, device, "commands", "command"), name)
            .ok_or_else(|| AreaError::not_found(format!("{} has no command \"{name}\".", n.name)))?;
        let desc = text_of(decl, "description");
        if has_placeholder(desc) {
            return Err(AreaError::unsupported(NEEDS_VALUES));
        }
        return cmd(plain(name), if desc.is_empty() { name.to_string() } else { desc.to_string() });
    }
    if let Some(name) = key.strip_prefix("cond:") {
        let decl = find_decl(declared(&p.decl.data, device, "conditionals", "conditional"), name)
            .ok_or_else(|| AreaError::not_found(format!("{} has no conditional \"{name}\".", n.name)))?;
        let desc = text_of(decl, "description");
        if has_placeholder(desc) {
            return Err(AreaError::unsupported(NEEDS_VALUES));
        }
        return cond(conditional_xml(name, None, ""), if desc.is_empty() { name.to_string() } else { desc.to_string() });
    }
    if let Some(name) = key.strip_prefix("dw:") {
        let decl = find_decl(declared_config(&p.decl.data, device, "commands", "command"), name)
            .ok_or_else(|| AreaError::not_found(format!("{} has no command \"{name}\".", n.name)))?;
        let mut text = match text_of(decl, "description") {
            "" => name.to_string(),
            d => d.to_string(),
        };
        let mut params = String::new();
        let decls: Vec<&Element> = decl.child("params").map(|ps| ps.children_named("param").collect()).unwrap_or_default();
        // Highest number first, so PARAM1 does not eat the start of PARAM10.
        let mut shown: Vec<(usize, String, String)> = Vec::new();
        for (i, prm) in decls.iter().enumerate() {
            let pname = text_of(prm, "name");
            let val = v.get(pname).filter(|x| !x.is_null()).ok_or_else(|| AreaError::bad_request(format!("The value \"{pname}\" is missing.")))?;
            let mut shown_value;
            if let Some(var) = val.get("variable") {
                if var.is_null() { return Err(AreaError::bad_request(format!("Pick a variable for \"{pname}\"."))) }
                let d = vi(var, "device")?;
                let id = vi(var, "id")?;
                if !p.vars.iter().any(|x| x.device_id == d && x.variable_id == id) {
                    return Err(AreaError::not_found(format!("The variable picked for \"{pname}\" does not exist.")));
                }
                params.push_str(&format!(
                    "<param><name>{}</name><value type=\"STRING\"><variable><deviceid>{d}</deviceid><variableid>{id}</variableid></variable></value></param>",
                    esc(pname)
                ));
                shown_value = p.names.var_path(d, id);
            } else {
                let s = match val {
                    Value::String(s) => s.clone(),
                    Value::Number(x) => x.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => return Err(AreaError::bad_request(format!("The value \"{pname}\" is not text or a number."))),
                };
                // A driver that wants a number does not get words: it would do nothing, or anything.
                if let "INTEGER" | "RANGED_INTEGER" | "FLOAT" | "RANGED_FLOAT" = text_of(prm, "type") {
                    let n = s.trim().parse::<f64>().ok().filter(|n| n.is_finite()).ok_or_else(|| AreaError::bad_request(format!("{pname} must be a number, and \"{s}\" is not one.")))?;
                    if text_of(prm, "type").ends_with("INTEGER") && n.fract() != 0.0 { return Err(AreaError::bad_request(format!("{pname} must be a whole number."))) }
                }
                let s = if text_of(prm, "type") == "COLOR_SELECTOR" { red_green_blue(&s).ok_or_else(|| AreaError::bad_request(format!("\"{pname}\" is a color: red, green and blue from 0 to 255, like 255,160,60.")))? } else { s };
                if let (Ok(x), Some(min), Some(max)) = (
                    s.parse::<f64>(),
                    text_of(prm, "minimum").parse::<f64>().ok(),
                    text_of(prm, "maximum").parse::<f64>().ok(),
                ) {
                    if x < min || x > max {
                        return Err(AreaError::bad_request(format!("{pname} must be between {min} and {max}.")));
                    }
                }
                if text_of(prm, "type") == "LIST" {
                    let ok = prm.child("items").map(|i| i.children_named("item").any(|x| x.text.trim() == s)).unwrap_or(false);
                    if !ok {
                        return Err(AreaError::bad_request(format!("\"{s}\" is not one of the choices for {pname}.")));
                    }
                }
                let picked = browsed(prm).is_some();
                if picked && s.trim().is_empty() { return Err(AreaError::bad_request(format!("Choose what \"{pname}\" is first."))) }
                params.push_str(&cmd_param(pname, &s, "STRING"));
                shown_value = s;
                // The sentence says what was chosen by its name, the line keeps the driver's own value.
                if picked && let Some(t) = v.get(format!("{pname}:text")).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) { shown_value = t.to_string() }
                if let Some(all) = selects(p, prm) {
                    let one = |x: &str| all.iter().find(|a| a.0 == x).map(|a| a.1.clone()).ok_or_else(|| AreaError::bad_request(format!("Pick what \"{pname}\" is about.")));
                    let many = text_of(prm, "type") == "DEVICE_SELECTOR";
                    shown_value = if many { shown_value.split(',').map(one).collect::<AreaResult<Vec<_>>>()?.join(", ") } else { one(&shown_value)? };
                }
            }
            shown.push((i + 1, pname.to_string(), shown_value));
        }
        for (i, pname, val) in shown.iter().rev() {
            text = text.replace(&format!("PARAM{{{pname}}}"), &format!(" {val}"));
            text = text.replace(&format!("PARAM{i}"), &format!(" {val}"));
        }
        return cmd(device_command(name, &params, "", "-1"), text);
    }

    // ---- rooms
    if n.item_type == 8 {
        let dev_name = |key: &str| -> AreaResult<(i64, String)> {
            let id = vi(v, key)?;
            let d = p.items.by_id(id).ok_or_else(|| AreaError::not_found("That device is not in the project."))?;
            Ok((id, d.name.clone()))
        };
        let state = || vs(v, "state");
        let tf = |s: &str| -> AreaResult<&'static str> {
            match s {
                "TRUE" => Ok("TRUE"),
                "FALSE" => Ok("FALSE"),
                _ => Err(AreaError::bad_request("Pick true or false.")),
            }
        };
        return match key {
            "room.off" => cmd("<devicecommand><command>ROOM_OFF</command></devicecommand>".into(), "Turn off NAME".into()),
            "room.audio" | "room.video" => {
                let (id, name) = dev_name("device")?;
                let (token, what) = if key == "room.audio" { ("SELECT_AUDIO_DEVICE", "audio") } else { ("SELECT_VIDEO_DEVICE", "video") };
                cmd(
                    format!("<devicecommand><command>{token}</command><params>{}</params></devicecommand>", cmd_param("deviceid", id, "INT")),
                    format!("Select the {name} as the {what} source in NAME"),
                )
            }
            "room.media" => {
                let pick = v.get("media").map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).unwrap_or_default();
                let (kind, mid) = pick.split_once(':').and_then(|(k, i)| Some((k.trim(), i.trim().parse::<i64>().ok()?))).ok_or_else(|| AreaError::bad_request("Pick what the room should play. \"media\" is one of the choices of this action, like BROADCAST_AUDIO:2."))?;
                let m = MEDIA.iter().find(|m| m.0 == kind).ok_or_else(|| AreaError::bad_request(format!("\"{kind}\" is not a kind of media. It is one of ALBUM, PLAYLIST, BROADCAST_AUDIO, MOVIE, BROADCAST_VIDEO.")))?;
                let has = p.playable(device).ok_or_else(|| AreaError::bad_request("This room was not asked yet what it can play. Ask for its actions first."))?;
                let one = has.iter().find(|x| x.kind == kind && x.id == mid).ok_or_else(|| AreaError::not_found(format!("{} has no {} with the number {mid}. Pick one of the choices of this action.", n.name, m.5.to_lowercase())))?;
                // Composer's line: what was playing is let go first, then this is selected.
                let params = format!("{}{}{}", cmd_param("deselect", 1, "BOOL"), cmd_param("mediaid", mid, "INT"), cmd_param("type", kind, "STRING"));
                let command = if m.1 == "GET_AUDIO_MEDIA" { "SELECT_AUDIO_MEDIA" } else { "SELECT_VIDEO_MEDIA" };
                cmd(format!("<devicecommand><command>{command}</command><params>{params}</params></devicecommand>"), format!("Select the {} \"{}\" in NAME", m.4, one.name))
            }
            "room.key" => {
                let k = vs(v, "key")?;
                let (label, mode) = k.split_once('|').unwrap_or((k, ""));
                let row = ROOM_KEYS
                    .iter()
                    .find(|r| r.0 == label && r.1 == mode)
                    .ok_or_else(|| AreaError::bad_request(format!("\"{k}\" is not a remote command.")))?;
                let said = match mode {
                    "" => label.to_string(),
                    "pulse" => format!("Pulse {label}"),
                    "start" => format!("Start {label}"),
                    _ => format!("Stop {label}"),
                };
                cmd(plain(row.2), format!("Send command '{said}' to NAME"))
            }
            "room.power" => {
                let s = match state()? {
                    "ON" => "ON",
                    "OFF" => "OFF",
                    _ => return Err(AreaError::bad_request("Pick on or off.")),
                };
                cond(conditional_xml("PowerState", None, &cmd_param("STATE", s, "STRING")), format!("Room NAME Room Power is {s}"))
            }
            "room.volume" => {
                let logic = vs(v, "logic")?;
                let sym = logic_symbol(logic)?;
                let level = in_range(vi(v, "level")?, 0, 100, "The volume")?;
                // Composer only writes SETTING. The controller reads CURRENTVOL (tried on 4.3.0 and 3.4.2), so its lines are never true.
                let params = format!("{}{}", cmd_param("SETTING", level, "INTEGER"), cmd_param("CURRENTVOL", level, "INTEGER"));
                cond(conditional_xml("CurrentVol", Some(logic), &params), format!("Room NAME Current Volume is {sym} {level}"))
            }
            "room.muted" | "room.innav" | "room.defaultvol" | "room.linked" => {
                let s = tf(state()?)?;
                let (name, words) = match key {
                    "room.muted" => ("IsMuted", "Mute"),
                    "room.innav" => ("InNav", "In Navigation"),
                    "room.defaultvol" => ("DefaultVol", "Using Default Volumes"),
                    _ => ("Linked", "Active Media Scene"),
                };
                cond(conditional_xml(name, None, &cmd_param("STATE", s, "STRING")), format!("Room NAME {words} is {s}"))
            }
            "room.audio_is" | "room.video_is" => {
                let (id, name) = dev_name("device")?;
                let s = match state()? {
                    "IS" => "IS",
                    "IS NOT" => "IS NOT",
                    _ => return Err(AreaError::bad_request("Pick is or is not.")),
                };
                let (cname, what) = if key == "room.audio_is" { ("AudioSelection", "Audio") } else { ("VideoSelection", "Video") };
                let params = format!("{}{}", cmd_param("DEVICEID", id, "INTEGER"), cmd_param("STATE", s, "STRING"));
                cond(conditional_xml(cname, None, &params), format!("Room NAME Selected {what} Device {} {name}", s.to_lowercase()))
            }
            _ => Err(AreaError::unsupported("That room action is not built yet.")),
        };
    }

    // ---- timers
    if let Some(token) = key.strip_prefix("timer.") {
        if file != "control4_agent_timer.c4i" {
            return Err(AreaError::bad_request("Timer commands belong to the Timer agent."));
        }
        if token == "is" || token == "interval" {
            let tid = vi(v, "timer")?;
            let name = p.agents.timers.iter().find(|t| t.0 == tid).map(|t| t.1.clone()).ok_or_else(|| AreaError::not_found("That timer does not exist."))?;
            let id_param = cmd_param("id", tid, "INTEGER");
            if token == "is" {
                let st = vs(v, "state")?;
                let (st, words) = TIMER_TESTS.iter().find(|t| t.0 == st).ok_or_else(|| AreaError::bad_request("Pick running, not running, paused or expired."))?;
                let xml = format!("<deviceconditional owneridtype=\"agent\" owneriditem=\"{tid}\"><name>{st}</name><params>{id_param}</params></deviceconditional>");
                return cond(xml, format!("Timer '{name}' {words}"));
            }
            let amount = in_range(vi(v, "amount")?, 1, 86_400, "The time")?;
            let secs = amount * match vs(v, "unit")? { "seconds" => 1, "minutes" => 60, "hours" => 3600, _ => return Err(AreaError::bad_request("The unit must be seconds, minutes or hours.")) };
            if secs > 2_000_000 {
                return Err(AreaError::bad_request("That is too long for a timer."));
            }
            let params = format!("{id_param}{}", cmd_param("timeval", secs * 1000, "INTEGER"));
            return cmd(device_command("ModifyTimer", &params, "agent", &tid.to_string()), format!("Change '{name}' Interval to {:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60));
        }
        let verb = match token {
            "StartTimer" => "Start",
            "StopTimer" => "Stop",
            "RestartTimer" => "Restart",
            "ResetTimer" => "Reset",
            "PauseTimer" => "Pause",
            "ResumeTimer" => "Resume",
            _ => return Err(AreaError::unsupported("That timer command is not built yet.")),
        };
        let tid = vi(v, "timer")?;
        let name = p
            .agents
            .timers
            .iter()
            .find(|t| t.0 == tid)
            .map(|t| t.1.clone())
            .ok_or_else(|| AreaError::not_found("That timer does not exist."))?;
        return cmd(
            device_command(token, &cmd_param("id", tid, "INTEGER"), "agent", &tid.to_string()),
            format!("{verb} Timer '{name}'"),
        );
    }

    // ---- macros, push notifications, announcements
    if let Some((want, _, command, param, ty, _, said)) = RUN.iter().find(|r| r.1 == key) {
        if *want != file {
            return Err(AreaError::bad_request("That action belongs to another agent."));
        }
        let id = vi(v, "id")?;
        let name = p.agents.run_list(key).iter().find(|m| m.0 == id).map(|m| m.1.clone()).ok_or_else(|| AreaError::not_found("That is no longer in the agent's list."))?;
        return cmd(device_command(command, &cmd_param(param, id, ty), "agent", &id.to_string()), said.replace("{}", &name));
    }

    if key.starts_with("email.") {
        if file != crate::agents::EMAIL { return Err(AreaError::bad_request("That action belongs to another agent.")) }
        let (xml, text) = crate::agents::mail(p, key, v)?;
        return cmd(xml, text);
    }

    // ---- lighting scenes
    if let Some(token) = key.strip_prefix("scene.") {
        if file != "control4_agent_adv_lighting.c4i" {
            return Err(AreaError::bad_request("Scene commands belong to the Advanced Lighting agent."));
        }
        let verb = match token {
            "ACTIVATE_SCENE" => "Activate",
            "DEACTIVATE_SCENE" => "Deactivate",
            "TOGGLE_SCENE" => "Toggle",
            _ => return Err(AreaError::unsupported("That scene command is not built yet.")),
        };
        let sid = vi(v, "scene")?;
        if !p.agents.scenes.iter().any(|s| s.0 == sid) {
            return Err(AreaError::not_found("That lighting scene does not exist."));
        }
        return cmd(
            device_command(token, &cmd_param("SCENE_ID", sid, "INTEGER"), "agent", &sid.to_string()),
            format!("{verb} Lighting Scene \"SCENE_ID={sid}\""),
        );
    }

    // ---- Scheduler time tests
    if key.starts_with("sched.") {
        if file != "control4_agent_scheduler.c4i" {
            return Err(AreaError::bad_request("Time tests belong to the Scheduler agent."));
        }
        let mut test = "IF_TIME";
        let cmp = || -> AreaResult<(&'static str, &'static str)> {
            let op = vs(v, "op")?;
            TIME_OPS.iter().copied().find(|(s, _)| *s == op).ok_or_else(|| AreaError::bad_request("Pick how to compare."))
        };
        // Several days or months only work with = and != (Composer offers no more either).
        let eq = || cmp().and_then(|c| if matches!(c.0, "=" | "!=") { Ok(c) } else { Err(AreaError::bad_request("Pick is or is not.")) });
        let tags = |tag: &str, l: &[i64]| l.iter().map(|n| format!("<{tag}>{n}</{tag}>")).collect::<String>();
        let (inner, sentence) = match key {
            "sched.weekday" => {
                test = "IF_TODAY";
                let (sym, tok) = eq()?;
                let days = picks(vs(v, "days")?, 7)?;
                let said = days.iter().map(|d| DAYS[*d as usize - 1]).collect::<Vec<_>>().join(", ");
                (format!("<day><comparator>{tok}</comparator><day_current><day_name>Day</day_name><day_names>{}</day_names></day_current></day>", tags("day_curday", &days)), format!("day of the week {sym} {said}"))
            }
            "sched.monthday" => {
                test = "IF_TODAY";
                let (sym, tok) = cmp()?;
                let d = in_range(vi(v, "day")?, 1, 31, "The day")?;
                (format!("<day><comparator>{tok}</comparator><day_current><day_name>DayNum</day_name><cur_days><day_cur>{d}</day_cur></cur_days></day_current></day>"), format!("day of the month {sym} {d}"))
            }
            "sched.date" => {
                test = "IF_DATE";
                let (sym, tok) = cmp()?;
                let at @ (y, m, d) = date_of(vs(v, "date")?)?;
                (format!("<date><comparator>{tok}</comparator><date_current><date_curr_dd>{d}</date_curr_dd><date_curr_mm>{m}</date_curr_mm><date_curr_yy>{y}</date_curr_yy></date_current></date>"), format!("date {sym} {}", date_said(at)))
            }
            "sched.dates" => {
                test = "IF_DATE";
                let (a, b) = (date_of(vs(v, "from")?)?, date_of(vs(v, "to")?)?);
                if a > b {
                    return Err(AreaError::bad_request("The first date must be the earlier one."));
                }
                (
                    format!("<date><comparator>BT</comparator><date_between><date_from_dd>{}</date_from_dd><date_from_mm>{}</date_from_mm><date_from_yy>{}</date_from_yy><date_to_dd>{}</date_to_dd><date_to_mm>{}</date_to_mm><date_to_yy>{}</date_to_yy></date_between></date>", a.2, a.1, a.0, b.2, b.1, b.0),
                    format!("date is between {} and {}", date_said(a), date_said(b)),
                )
            }
            "sched.month" => {
                test = "IF_MONTH";
                let (sym, tok) = eq()?;
                let l = picks(vs(v, "months")?, 12)?;
                let said = l.iter().map(|m| MONTHS[*m as usize - 1]).collect::<Vec<_>>().join(", ");
                (format!("<month><comparator>{tok}</comparator><month_current><month_names>{}</month_names></month_current></month>", tags("month_curr", &l)), format!("month {sym} {said}"))
            }
            "sched.year" => {
                test = "IF_YEAR";
                let (sym, tok) = cmp()?;
                let y = in_range(vi(v, "year")?, 2000, 2100, "The year")?;
                (format!("<year><comparator>{tok}</comparator><year_current><year_curr>{y}</year_curr></year_current></year>"), format!("year {sym} {y}"))
            }
            "sched.day" => ("<time><type>Day</type></time>".to_string(), "time is day time".to_string()),
            "sched.night" => ("<time><type>Night</type></time>".to_string(), "time is night time".to_string()),
            "sched.compare" => {
                let op = vs(v, "op")?;
                let tok = TIME_OPS.iter().find(|(s, _)| *s == op).map(|(_, t)| *t).ok_or_else(|| AreaError::bad_request("Pick how to compare the time."))?;
                let m = minutes_of(vs(v, "time")?)?;
                (format!("<time><comparator>{tok}</comparator><comp_time>{m}</comp_time></time>"), format!("time {op} {}", clock(m)))
            }
            "sched.between" => {
                let a = minutes_of(vs(v, "from")?)?;
                let mut b = minutes_of(vs(v, "to")?)?;
                let said = format!("time is between {} and {}", clock(a), clock(b));
                if b <= a {
                    b += 1440;
                }
                (format!("<time><comparator>BT</comparator><offset_from>{a}</offset_from><offset_to>{b}</offset_to></time>"), said)
            }
            "sched.within" => {
                let mins = in_range(vi(v, "minutes")?, 0, 720, "The number of minutes")?;
                let (dir, ty, words) = match vi(v, "astro")? {
                    0 => ("Before", 1, "before sunrise"),
                    1 => ("After", 1, "after sunrise"),
                    2 => ("Before", 2, "before sunset"),
                    3 => ("After", 2, "after sunset"),
                    _ => return Err(AreaError::bad_request("Pick before or after sunrise or sunset.")),
                };
                (
                    format!("<time><type>Within</type><offset_minutes>{mins}</offset_minutes><offset>{dir}</offset><offset_type>{ty}</offset_type></time>"),
                    format!("time is within {mins} minute(s) {words}"),
                )
            }
            _ => return Err(AreaError::unsupported("That calendar test is not built yet.")),
        };
        let params = format!("<param><name>CONDITIONAL_XML</name><value type=\"XML\"><static>{inner}</static></value></param>");
        return cond(conditional_xml(test, None, &params), sentence);
    }

    Err(AreaError::unsupported("This program does not know how to build that action yet."))
}

/// Per-item counters for the tree: `(events that have a script)`.
pub fn scripted_by_device(code: &[Script]) -> HashMap<i64, usize> {
    let mut m = HashMap::new();
    for e in code {
        if e.count_steps() > 0 {
            *m.entry(e.device_id).or_insert(0) += 1;
        }
    }
    m
}

// ------------------------------------------------------------------------------ and back

/// A command without what makes no difference: lines stored without an owner, and the two words for a whole number.
fn loose(xml: &str) -> String {
    let s = crate::script::norm(xml).replace("owneridtype=\"\"owneriditem=\"-1\"", "");
    // What kind of value it is called differs from writer to writer: the controller reads them all alike.
    let s = VALUE_TYPE.replace_all(&s, "<value>").into_owned();
    // A temperature: Composer calculates 68 F as 2931.49777777778 tenths of a kelvin, others as 2931.5.
    let s = KELVIN.replace_all(&s, |c: &regex::Captures| format!("<static>{:.1}</static>", c[1].parse::<f64>().unwrap_or_default())).into_owned();
    // Composer writes the values in no fixed order, and some of them twice.
    let Some(((head, rest), at)) = s.split_once("<params>").zip(s.rfind("</params>")) else { return s };
    let mut l: Vec<&str> = rest[..at - head.len() - "<params>".len()].split_inclusive("</param>").collect();
    l.sort_unstable();
    l.dedup();
    format!("{head}<params>{}{}", l.concat(), &s[at..])
}

/// The action that would build this stored line, so it can be edited with the same fields it was
/// made with. Only given when building it again gives the very same command.
pub fn action_of(p: &Proj, kind: i64, device: i64, display: &str, xml: &str) -> Option<Value> {
    let looped = kind == 3;
    let try_it = |variable: Option<i64>, key: &str, values: Value| -> Option<Value> {
        let b = build(p, device, variable, key, &values, looped).ok()?;
        let same = b.device == device && loose(&b.xml) == loose(xml) && (kind != 5 || b.display == display);
        same.then(|| {
            let mut v = json!({ "device": if variable.is_some() { device } else { row(p, device, key) }, "key": key, "values": values });
            if let Some(x) = variable { v["variable"] = json!(x) }
            if looped { v["loop"] = json!(true) }
            v
        })
    };
    if kind == 5 { return try_it(None, "flow.comment", json!({ "text": display })) }
    let c = crate::model::parse_cmdcond(xml)?;
    let get = |n: &str| c.params.iter().find(|p| p.name.eq_ignore_ascii_case(n)).map(|p| p.value.clone());
    let num = |n: &str| get(n).and_then(|t| t.parse::<i64>().ok());
    if device == PROGRAMMING_CONTROL {
        return match c.name.as_str() {
            "RETURN" => try_it(None, "flow.stop", json!({})),
            "BREAK" => try_it(None, "flow.break", json!({})),
            "DELAY" => {
                let ms = num("time")?;
                let (amount, unit) = if ms > 0 && ms % 3_600_000 == 0 { (ms / 3_600_000, "hours") } else if ms > 0 && ms % 60_000 == 0 { (ms / 60_000, "minutes") } else if ms % 1000 == 0 { (ms / 1000, "seconds") } else { (ms, "milliseconds") };
                try_it(None, "flow.delay", json!({ "amount": amount, "unit": unit }))
            }
            _ => None,
        };
    }
    if c.owner_type == "variable" {
        let vid: i64 = c.owner.parse().ok()?;
        let ty = p.vars.iter().find(|v| v.device_id == device && v.variable_id == vid)?.var_type;
        let v = Some(vid);
        let other = num("variableid").map(|id| format!("{},{id}", num("deviceid").unwrap_or(VARIABLES_AGENT)));
        let val = get("value").unwrap_or_default();
        let val = match ty { 2 => json!(val.parse::<i64>().unwrap_or(0)), 3 => json!(val.parse::<f64>().unwrap_or(0.0)), _ => json!(val) };
        if c.tag == "deviceconditional" {
            return match other { Some(o) => try_it(v, "var.cmp", json!({ "op": c.op, "source": o })), None if ty == 4 => try_it(v, "var.is", json!({ "value": val })), None => try_it(v, "var.is", json!({ "op": c.op, "value": val })) };
        }
        return match (c.op.as_str(), other) {
            ("toggle", _) => try_it(v, "var.toggle", json!({})),
            ("=", Some(o)) => try_it(v, "var.copy", json!({ "source": o })),
            (op, Some(o)) => try_it(v, "var.mathvar", json!({ "op": op, "source": o })),
            ("=", None) => try_it(v, "var.set", json!({ "value": val })),
            ("+", None) => try_it(v, if ty == 1 { "var.append" } else { "var.add" }, json!({ "value": val })),
            ("rand", None) => { let r = get("value")?; let (a, b) = r.split_once(',')?; let n = |t: &str| t.trim().parse::<i64>().map(|n| json!(n)).or_else(|_| t.trim().parse::<f64>().map(|n| json!(n))).ok(); try_it(v, "var.random", json!({ "min": n(a)?, "max": n(b)? })) }
            (op, None) => try_it(v, "var.math", json!({ "op": op, "value": val })),
        };
    }
    let n = p.items.by_id(device)?;
    let file = driver_of(n);
    let name = c.name.as_str();
    if let Some(r) = RUN.iter().find(|r| r.0 == file && r.2 == name) { return try_it(None, r.1, json!({ "id": get(r.3)? })) }
    if file == "control4_agent_timer.c4i" {
        let timer = get("id")?;
        if TIMER_TESTS.iter().any(|t| t.0 == name) { return try_it(None, "timer.is", json!({ "timer": timer, "state": name })) }
        if name == "ModifyTimer" {
            let s = num("timeval")? / 1000;
            let (amount, unit) = if s % 3600 == 0 { (s / 3600, "hours") } else if s % 60 == 0 { (s / 60, "minutes") } else { (s, "seconds") };
            return try_it(None, "timer.interval", json!({ "timer": timer, "amount": amount, "unit": unit }));
        }
        return try_it(None, &format!("timer.{name}"), json!({ "timer": timer }));
    }
    if file == "control4_agent_adv_lighting.c4i" && c.tag == "devicecommand" { return try_it(None, &format!("scene.{name}"), json!({ "scene": get("SCENE_ID")? })) }
    // Composer also keeps the name of the message in the line. Its text is what counts.
    if file == crate::agents::EMAIL { return crate::agents::mail_of(&c).filter(|v| build(p, device, None, "email.write", v, looped).is_ok()).map(|v| json!({ "device": device, "key": "email.write", "values": v })) }
    if file == "control4_agent_scheduler.c4i" {
        let e = Element::parse(&get("CONDITIONAL_XML")?).ok()?;
        let t = |tag: &str| e.iter(tag).next().map(|x| x.text.trim().to_string());
        let ti = |tag: &str| t(tag).and_then(|x| x.parse::<i64>().ok());
        let all = |tag: &str| e.iter(tag).map(|x| x.text.trim().to_string()).collect::<Vec<_>>().join(",");
        let hm = |m: i64| format!("{:02}:{:02}", m / 60 % 24, m % 60);
        let op = t("comparator").and_then(|c| TIME_OPS.iter().find(|o| o.1 == c).map(|o| o.0));
        return match (name, t("type").as_deref()) {
            ("IF_TIME", Some("Day")) => try_it(None, "sched.day", json!({})),
            ("IF_TIME", Some("Night")) => try_it(None, "sched.night", json!({})),
            ("IF_TIME", Some("Within")) => {
                let astro = (ti("offset_type")? - 1) * 2 + (t("offset")? == "After") as i64;
                try_it(None, "sched.within", json!({ "minutes": ti("offset_minutes")?, "astro": astro.to_string() }))
            }
            ("IF_TIME", None) if op.is_some() => try_it(None, "sched.compare", json!({ "op": op, "time": hm(ti("comp_time")?) })),
            ("IF_TIME", None) => try_it(None, "sched.between", json!({ "from": hm(ti("offset_from")?), "to": hm(ti("offset_to")?) })),
            ("IF_TODAY", _) if t("day_name").as_deref() == Some("DayNum") => try_it(None, "sched.monthday", json!({ "op": op?, "day": ti("day_cur")? })),
            ("IF_TODAY", _) => try_it(None, "sched.weekday", json!({ "op": op?, "days": all("day_curday") })),
            ("IF_DATE", _) if op.is_some() => try_it(None, "sched.date", json!({ "op": op, "date": format!("{}-{:02}-{:02}", ti("date_curr_yy")?, ti("date_curr_mm")?, ti("date_curr_dd")?) })),
            ("IF_DATE", _) => try_it(None, "sched.dates", json!({ "from": format!("{}-{:02}-{:02}", ti("date_from_yy")?, ti("date_from_mm")?, ti("date_from_dd")?), "to": format!("{}-{:02}-{:02}", ti("date_to_yy")?, ti("date_to_mm")?, ti("date_to_dd")?) })),
            ("IF_MONTH", _) => try_it(None, "sched.month", json!({ "op": op?, "months": all("month_curr") })),
            ("IF_YEAR", _) => try_it(None, "sched.year", json!({ "op": op?, "year": ti("year_curr")? })),
            _ => None,
        };
    }
    if n.item_type == 8 {
        let state = get("STATE");
        return match name {
            "ROOM_OFF" => try_it(None, "room.off", json!({})),
            "SELECT_AUDIO_DEVICE" => try_it(None, "room.audio", json!({ "device": get("deviceid")? })),
            "SELECT_VIDEO_DEVICE" => try_it(None, "room.video", json!({ "device": get("deviceid")? })),
            "SELECT_AUDIO_MEDIA" | "SELECT_VIDEO_MEDIA" => try_it(None, "room.media", json!({ "media": format!("{}:{}", get("type")?, get("mediaid")?) })),
            "PowerState" => try_it(None, "room.power", json!({ "state": state? })),
            "CurrentVol" => try_it(None, "room.volume", json!({ "logic": c.logic, "level": num("SETTING")? })),
            "IsMuted" => try_it(None, "room.muted", json!({ "state": state? })),
            "InNav" => try_it(None, "room.innav", json!({ "state": state? })),
            "DefaultVol" => try_it(None, "room.defaultvol", json!({ "state": state? })),
            "Linked" => try_it(None, "room.linked", json!({ "state": state? })),
            "AudioSelection" => try_it(None, "room.audio_is", json!({ "state": state?, "device": get("DEVICEID")? })),
            "VideoSelection" => try_it(None, "room.video_is", json!({ "state": state?, "device": get("DEVICEID")? })),
            _ => {
                let r = ROOM_KEYS.iter().find(|r| r.2 == name)?;
                try_it(None, "room.key", json!({ "key": if r.1.is_empty() { r.0.to_string() } else { format!("{}|{}", r.0, r.1) } }))
            }
        };
    }
    for r in rows_of(p, device) {
        if let Some(v) = r.values(&c) && let Some(a) = try_it(None, &r.key, v) { return Some(a) }
    }
    for r in own_conditions(p, device) {
        if let Some(v) = r.values(&c) && let Some(a) = try_it(None, &r.key, v) { return Some(a) }
    }
    if c.tag == "deviceconditional" { return try_it(None, &format!("cond:{name}"), json!({})) }
    if c.params.is_empty() && let Some(a) = try_it(None, &format!("cmd:{name}"), json!({})) { return Some(a) }
    let mut values = json!({});
    for x in &c.params {
        values[x.name.as_str()] = match x.variable { Some((d, id)) => json!({ "variable": { "device": d, "id": id } }), None => json!(x.value) };
    }
    // What a browsed value is called stands only in the sentence.
    if let Some(d) = find_decl(declared_config(&p.decl.data, device, "commands", "command"), name) {
        let own: Vec<&Element> = d.child("params").map(|ps| ps.children_named("param").collect()).unwrap_or_default();
        if own.iter().any(|x| browsed(x).is_some()) {
            let names: Vec<&str> = own.iter().map(|x| text_of(x, "name")).collect();
            for (x, said) in own.iter().zip(said_values(text_of(d, "description"), &names, display)) {
                if let (true, Some(t)) = (browsed(x).is_some(), said) && values[text_of(x, "name")].as_str().is_some_and(|v| v != t) { values[format!("{}:text", text_of(x, "name"))] = json!(t) }
            }
        }
    }
    try_it(None, &format!("dw:{name}"), values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::house;

    #[test]
    fn a_line_somebody_else_wrote_opens_too() {
        let p = house(0);
        // Without an owner, and with the other word for a whole number.
        let xml = "<devicecommand><command>SET_BRIGHTNESS_TARGET</command><params><param><name>LIGHT_BRIGHTNESS_TARGET_PERCENT</name><value type=\"INT\"><static>40</static></value></param></params></devicecommand>";
        let a = action_of(&p, 1, 21, "", xml).unwrap();
        assert_eq!((a["key"].as_str(), a["values"]["percent"].as_i64()), (Some("light.set"), Some(40)));
        assert_eq!(action_of(&p, 1, 21, "", "<devicecommand><command>ON</command></devicecommand>").unwrap()["key"], "cmd:ON");
        // Another command is another command.
        assert!(action_of(&p, 1, 21, "", "<devicecommand owneridtype=\"agent\" owneriditem=\"4\"><command>ON</command></devicecommand>").is_none());
    }

    /// Everything offered with its first choices can be built, and is found again when it is read.
    #[test]
    fn what_is_offered_can_be_built_and_edited_again() {
        for (p, at_least) in [(house(0), 80), (crate::sample::devices(), 400), (crate::sample::others(), 400)] { all_offers(&p, at_least) }
    }
    fn all_offers(p: &Proj, at_least: usize) {
        let mut n = 0;
        let mut offers: Vec<(Option<i64>, Value)> = vec![];
        for i in p.items.all() { offers.extend(crate::actions_json(p, i.id, None).unwrap()["actions"].as_array().unwrap().iter().map(|a| (None, a.clone()))) }
        for v in p.vars.iter() { offers.extend(actions_for(p, v.device_id, Some(v.variable_id)).into_iter().map(|a| (Some(v.variable_id), a))) }
        for (var, a) in offers {
            if !a["disabled"].is_null() { continue }
            let mut values = json!({});
            for f in a["fields"].as_array().unwrap() {
                values[f["name"].as_str().unwrap()] = match (f["type"].as_str().unwrap(), &f["default"]) {
                    ("time", _) => json!("18:30"),
                    ("text", _) if f["label"].as_str().unwrap().contains("year-month") => json!("2026-12-24"),
                    ("text", _) => json!("Hello there"),
                    (_, d) if !d.is_null() => d.clone(),
                    _ => json!(3),
                };
            }
            let (dev, key) = (a["device"].as_i64().unwrap(), a["key"].as_str().unwrap());
            if key == "timer.interval" { values["amount"] = json!(7) }
            if key == "email.write" { values["to"] = json!("name@example.com") }
            for looped in [false, true] {
                let b = build(p, dev, var, key, &values, looped).unwrap_or_else(|e| panic!("{key}: {}", e.message));
                if a["kind"] == "command" && looped { continue }
                assert_eq!(b.kind, if a["kind"] == "command" { 1 } else if looped { 3 } else { 2 }, "{key}");
                let back = action_of(p, b.kind, b.device, &b.display, &b.xml).unwrap_or_else(|| panic!("{key} is not found again: {}", b.xml));
                // The page finds the fields of a line by this number.
                assert_eq!(back["device"], dev, "{key}");
                let again = build(p, dev, var, back["key"].as_str().unwrap(), &back["values"], looped).unwrap();
                assert_eq!((again.device, again.display, again.xml), (b.device, b.display, b.xml), "{key}");
                n += 1;
            }
        }
        assert!(n > at_least, "{n}");
        for (key, v) in [("flow.stop", json!({})), ("flow.break", json!({})), ("flow.delay", json!({ "amount": 90, "unit": "seconds" })), ("flow.comment", json!({ "text": "Night lights" }))] {
            let b = build(p, 0, None, key, &v, false).unwrap();
            assert_eq!(action_of(p, b.kind, b.device, &b.display, &b.xml).unwrap()["key"], key);
        }
    }
    #[test]
    fn an_event_is_said_without_its_device() {
        for (raw, said) in [
            ("When NAME is fully opened", "Is fully opened"), ("when the NAME locks", "Locks"), ("When the door of NAME is opened", "The door is opened"), ("When the fan mode changes on the NAME", "The fan mode changes"),
            ("When NAME Top button is pushed", "Top button is pushed"), ("When the room turns off", "The room turns off"), ("When NAME", ""),
        ] { assert_eq!(short(raw), said) }
    }
    /// The rows have Composer's names; what they were called here goes on finding them.
    #[test]
    fn rows_have_the_names_of_composer() {
        for (raw, group, said) in [
            ("When the room turns off", "Room", "Power Off"), ("When NAME turns on", "Light", "Turned On"), ("When NAME brightness starts to change", "Light", "Brightness begins to ramp"),
            ("When command 'Start Volume up' is received", "Commands", "Volume up (start)"), ("When command 'Pulse Volume up' received", "Commands", "Volume up (pulse)"), ("When command 'PIP' is received", "Commands", "PIP"),
            ("When button 'Dinner' of menu 'Moods' in All Rooms is pressed", "Moods", "Button 'Dinner' is pressed"), ("When button 'Dinner' of menu 'Moods' in Den is released", "Moods", "Button 'Dinner' in Den is released"),
        ] { assert_eq!(row_name(raw, group).as_deref(), Some(said)) }
        assert_eq!((row_name("When NAME turns on", "Fan"), row_name("When NAME Top button is pushed", "Buttons")), (None, None));
        let of = |cond, group: &'static str, key: &str, label: &str| { let a = if cond { Act::cond(key, label, group, 1) } else { Act::cmd(key, label, group, 1) }.json(); ["label", "group", "also"].map(|k| a[k].as_str().unwrap().to_string()) };
        assert_eq!(of(false, "Buttons", "cmd:BUTTON_ACTION", "Tap a button twice"), ["Double Click", "Button Commands", "Tap a button twice"]);
        assert_eq!(of(true, "LEDs", "x", "A button's color is not"), ["LED Color Not", "Button Tests", "A button's color is not"]);
        assert_eq!(of(false, "Light", "cmd:ON", "Turn on"), ["Turn on", "Light Commands", ""]);
        assert_eq!(of(false, "LEDs", "KEYPAD_ALL_BUTTON_COLOR", "Set the color of all buttons")[0], "Set All LED Current");
        let p = crate::sample::devices();
        for n in p.items.all().iter() { let e = events_for(&p, n.id, None); if e.iter().any(|e| e["group"] == "Light") { assert_ne!(e[0]["group"], "Buttons", "{}", n.name) } }
    }
    /// What a driver hides are the words of its part, not its own.
    #[test]
    fn a_device_does_not_hide_its_own_words() {
        let p = crate::sample::others();
        assert_eq!((events_for(&p, 159, None).len(), actions_for(&p, 159, None).len()), (11, 3));
    }
    /// Every event has its own number and a sentence with names in it.
    #[test]
    fn events_have_a_number_and_a_sentence() {
        for (p, at_least) in [(house(0), 20), (crate::sample::devices(), 150), (crate::sample::others(), 200)] {
            let mut all = 0;
            for n in p.items.all().iter() {
                let mut l = vec![];
                events_of_item(&p, n, &mut l);
                let mut ids: Vec<i64> = l.iter().map(|e| e["id"].as_i64().unwrap()).collect();
                ids.sort();
                let count = ids.len();
                ids.dedup();
                assert_eq!(ids.len(), count, "{}: {ids:?}", n.name);
                for e in &l { let t = e["text"].as_str().unwrap(); assert!(t.len() > 5 && !["NAME", "BTN_", "{", "  "].iter().any(|w| t.contains(w)), "{}: {t}", n.name) }
                all += count;
            }
            assert!(all > at_least, "{all}");
        }
        let p = crate::sample::others();
        let of = |id: i64| { let mut l = vec![]; events_of_item(&p, p.items.by_id(id).unwrap(), &mut l); l.iter().map(|e| (e["id"].as_i64().unwrap(), e["text"].as_str().unwrap().to_string())).collect::<Vec<_>>() };
        // A driver says while it runs what else it has; what stands in its file it says again.
        assert_eq!(of(165).iter().map(|e| e.0).collect::<Vec<_>>(), [5, 77]);
        // Buttons nobody has set up yet cannot be pressed.
        assert_eq!(of(105), [(-1, "When a button is pressed".to_string())]);
        assert_eq!(of(145).len(), 6);
        // An outside door station has four numbers.
        assert!(of(81).iter().any(|e| e.0 == 1 && e.1 == "When External Device 'Gate' Custom Button 'Open' is pressed"), "{:?}", of(81));
        assert_eq!(of(1)[0].0, 1);
    }
    /// How the values stand in the lines of a few kinds.
    #[test]
    fn values_go_out_the_way_the_controller_takes_them() {
        let p = crate::sample::others();
        let made = |dev: i64, key: &str, v: Value| build(&p, dev, None, key, &v, false).map(|b| (b.display, b.xml));
        let keys = |dev: i64, name: &str| actions_for(&p, dev, None).into_iter().filter(|a| a["key"].as_str().unwrap().contains(name)).map(|a| a["key"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        // Seconds go out as milliseconds, and what is not given is not said.
        let popup = &keys(125, "SHOW_POPUP")[0];
        let v = |m: &str, url: &str, s: i64| json!({ "MESSAGE": m, "IMGURL": url, "SIZE": 100, "SHOWOK": "False", "DELAY": s });
        let (said, xml) = made(125, popup, v("Dinner", "", 3)).unwrap();
        assert!(said == "Show popup message \"Dinner\" on NAME (Clear popup after 3 seconds)" && xml.contains("<static>3000</static>"), "{said} {xml}");
        assert_eq!(made(125, popup, v("Dinner", "", 0)).unwrap().0, "Show popup message \"Dinner\" on NAME");
        assert!(made(125, popup, v("Tom & Jerry", "", 0)).is_err());
        // Three choices that may stay as they are.
        let quiet = &keys(125, "SET_DO_NOT_DISTURB")[0];
        let (said, xml) = made(125, quiet, json!({ "ALLOW_INTERCOM": "true", "ALLOW_MOTION_ALERTS": "", "WAKE_ON_VOICE": "false" })).unwrap();
        assert!(said.contains("Allow Intercom") && said.contains("Do Not Wake on Voice") && !said.contains("Motion") && !xml.contains("MOTION"), "{said} {xml}");
        // A device is picked by name and goes out by number; several stand one after the other.
        let (said, xml) = made(164, "dw:Follow", json!({ "Lamp": "113" })).unwrap();
        assert!(said.contains("Lock") && xml.contains("<static>113</static>"), "{said} {xml}");
        assert!(made(164, "dw:Follow", json!({ "Lamp": "103" })).is_err());
        assert!(made(164, "dw:Group", json!({ "Rooms": "" })).is_err());
        assert!(made(164, "dw:Watch", json!({ "Variable": "100001,401" })).unwrap().0.contains("Level"));
        // A color goes out as three numbers, however it was written.
        for c in ["#12ab34", "12AB34", "18, 171, 52"] { let (said, xml) = made(164, "dw:Paint", json!({ "Color": c })).unwrap(); assert!(said.contains("18,171,52") && xml.contains("<static>18,171,52</static>"), "{said} {xml}"); }
        for c in ["green", "18,171", "18,171,300", ""] { assert!(made(164, "dw:Paint", json!({ "Color": c })).is_err(), "{c}"); }
        // What the others say about themselves has passwords in it. Those are not even kept.
        let mut e = Element::parse("<device_props><hasButtons>true</hasButtons><sipPassword>secret</sipPassword><useRinger>true</useRinger></device_props>").unwrap();
        crate::screens::slim("intercom", &mut e);
        assert_eq!(e.children.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["hasButtons", "useRinger"]);
        let mut e = Element::parse("<camera_properties><has_pan>true</has_pan><username>admin</username><password>secret</password></camera_properties>").unwrap();
        crate::screens::slim("camera", &mut e);
        assert_eq!(e.children.len(), 1);
        let kept = crate::screens::whom(vec![Element::parse("<device_props><deviceId>4</deviceId><displayName>Hall</displayName><password>secret</password></device_props>").unwrap()]);
        assert!(!format!("{kept:?}").contains("secret"));
    }
    #[test]
    fn a_driver_brings_its_own_conditions() {
        let p = crate::sample::devices();
        let made = |key: &str, v: Value| build(&p, 48, None, key, &v, false).unwrap();
        let b = made("dwcond:Door", json!({ "VALUE": "closed" }));
        assert_eq!((b.display.as_str(), b.xml.contains("<name>Door</name><conditional>EQUAL</conditional>")), ("If NAME door is closed", true), "{}", b.xml);
        let b = made("dwcond:Water Level", json!({ "logic": "LESS_THAN", "VALUE": 12 }));
        assert_eq!(b.display, "If NAME water level < 12");
        assert!(build(&p, 48, None, "dwcond:Water Level", &json!({ "logic": "LESS_THAN", "VALUE": 51 }), false).is_err());
        assert!(!made("dwcond:Somebody at the Door", json!({})).xml.contains("conditional>EQUAL"));
        // A room goes by its number, in the line and in its sentence.
        let b = made("dwcond:Follows", json!({ "logic": "NOT_EQUAL", "VALUE": "10" }));
        assert_eq!(b.display, "#!\"If NAME follows != {RNAME}\";RNAME=\"RNAME:10\"");
        assert!(crate::model::render_display(&b.display, 48, &p.names).ends_with("Media Room"));
        // Composer calls the value of a list a text and that of a text a number.
        let his = "<deviceconditional><name>Title</name><conditional>EQUAL</conditional><params><param><name>VALUE</name><value type=\"STRING\"><static>Jaws</static></value></param></params></deviceconditional>";
        assert_eq!(action_of(&p, 2, 48, "", his).unwrap()["values"], json!({ "logic": "EQUAL", "VALUE": "Jaws" }));
    }
    /// Composer's "Select Media": the room says what it has, and the line is Composer's own.
    #[test]
    fn a_room_plays_what_it_says_it_has() {
        let p = house(0);
        let offer = |p: &Proj| actions_for(p, 10, None).into_iter().find(|a| a["key"] == "room.media").unwrap();
        // Not asked, and asked with nothing there: shown, switched off, with what to do.
        assert!(offer(&p)["disabled"].as_str().unwrap().contains("not asked"));
        p.media.rooms.lock().unwrap().insert(10, (None, Arc::new(vec![])));
        assert!(offer(&p)["disabled"].as_str().unwrap().contains("Media page"));
        // The answers of a room of 4.3.0, entry for entry.
        let said = |xml: &str, kind: usize| playable_in(&Element::parse(xml).unwrap(), &MEDIA[kind]);
        let mut all = said("<c4soap><media><albums><album><id>1</id><device_id>84</device_id><title>Kind of Made Up</title><artist>The Pretend Trio</artist><location/><genre>Jazz</genre></album></albums></media></c4soap>", 0);
        all.extend(said("<c4soap><media><playlists><playlist><id>1</id><title>Dinner Mix</title></playlist></playlists></media></c4soap>", 1));
        all.extend(said("<c4soap><media><broadcasts><broadcast><id>2</id><device_id>84</device_id><name>Blue Note Radio</name><location>98.7</location><audio_only>True</audio_only><genre>Jazz</genre></broadcast></broadcasts></media></c4soap>", 2));
        all.extend(said("<c4soap><media><movies><movie><id>1</id><device_id>76</device_id><title>A Pretend Movie</title><location/><rating/></movie></movies></media></c4soap>", 3));
        all.extend(said("<c4soap><media><broadcasts><broadcast><id>3</id><name>News Four</name><location>4</location><audio_only>False</audio_only></broadcast></broadcasts></media></c4soap>", 4));
        p.media.rooms.lock().unwrap().insert(10, (None, Arc::new(all)));
        let a = offer(&p);
        assert!(a["disabled"].is_null());
        let choices: Vec<(&str, &str)> = a["fields"][0]["options"].as_array().unwrap().iter().map(|o| (o["value"].as_str().unwrap(), o["label"].as_str().unwrap())).collect();
        assert_eq!(choices, [("ALBUM:1", "Album: Kind of Made Up (The Pretend Trio, Jazz)"), ("PLAYLIST:1", "Playlist: Dinner Mix"), ("BROADCAST_AUDIO:2", "Station: Blue Note Radio (98.7, Jazz)"), ("MOVIE:1", "Movie: A Pretend Movie"), ("BROADCAST_VIDEO:3", "TV channel: News Four (4)")]);
        let made = |pick: &str| build(&p, 10, None, "room.media", &json!({ "media": pick }), false);
        let b = made("BROADCAST_AUDIO:2").unwrap();
        assert_eq!(b.display, "Select the channel \"Blue Note Radio\" in NAME");
        assert_eq!(b.xml, "<devicecommand><command>SELECT_AUDIO_MEDIA</command><params><param><name>deselect</name><value type=\"BOOL\"><static>1</static></value></param><param><name>mediaid</name><value type=\"INT\"><static>2</static></value></param><param><name>type</name><value type=\"STRING\"><static>BROADCAST_AUDIO</static></value></param></params></devicecommand>");
        for (pick, command, words) in [("ALBUM:1", "SELECT_AUDIO_MEDIA", "the album \"Kind of Made Up\""), ("PLAYLIST:1", "SELECT_AUDIO_MEDIA", "the playlist \"Dinner Mix\""), ("MOVIE:1", "SELECT_VIDEO_MEDIA", "the video \"A Pretend Movie\""), ("BROADCAST_VIDEO:3", "SELECT_VIDEO_MEDIA", "the channel \"News Four\"")] {
            let b = made(pick).unwrap();
            assert!(b.xml.contains(command) && b.display == format!("Select {words} in NAME"), "{pick}: {} {}", b.display, b.xml);
            // And it opens again with the same choice.
            assert_eq!(action_of(&p, 1, 10, &b.display, &b.xml).unwrap(), json!({ "device": 10, "key": "room.media", "values": { "media": pick } }));
        }
        // A line Composer wrote, with its own spaces and order.
        let his = "<devicecommand><command>SELECT_AUDIO_MEDIA</command><params><param><name>deselect</name><value type =\"BOOL\"><static>1</static></value></param><param><name>mediaid</name><value type=\"INT\"><static>1</static></value></param><param><name>type</name><value type=\"STRING\"><static>PLAYLIST</static></value></param></params></devicecommand>";
        assert_eq!(action_of(&p, 1, 10, "Select the playlist \"Dinner Mix\" in NAME", his).unwrap()["values"]["media"], "PLAYLIST:1");
        // What the room does not have is refused, and a stored line about it is found.
        for bad in ["BROADCAST_AUDIO:9", "SONG:1", "jazz", ""] { assert!(made(bad).is_err(), "{bad}") }
        assert!(build(&p, 11, None, "room.media", &json!({ "media": "ALBUM:1" }), false).is_err(), "another room was not asked");
        assert_eq!(entry_gone(&p, 10, &his.replace("<static>1</static></value></param><param><name>type", "<static>7</static></value></param><param><name>type")), Some("an album, playlist, station or movie"));
        assert_eq!(entry_gone(&p, 10, his), None);
        assert_eq!(rooms_that_play(&[Script { device_id: 20, event_id: 1, steps: vec![crate::script::Line::new(1, 10, "", his)], off: false }]), [10]);
    }
    /// A value a driver lets one browse for: asked with Composer's words, kept with what it is called.
    #[test]
    fn a_browsed_value_keeps_what_it_is_called() {
        let p = crate::sample::radio();
        let a = actions_for(&p, 60, None).into_iter().find(|a| a["key"] == "dw:Play a Station Quietly").unwrap();
        assert_eq!(a["fields"][0], json!({ "name": "Station", "label": "Station", "type": "browse", "search": true, "filters": [{ "value": "name", "label": "By name" }, { "value": "By kind of music", "label": "By kind of music" }], "allow_variable": false, "declared_type": "CUSTOM_SELECT:PickStation" }));
        assert_eq!(browsed_of(&p, 60, "Play a Station Quietly", "Station").unwrap().0, "PickStation");
        assert!(browsed_of(&p, 60, "Play a Station Quietly", "Volume").is_none() && browsed_of(&p, 60, "Play a Mood", "Mood").unwrap().1.is_none());
        let made = |v: Value| build(&p, 60, None, "dw:Play a Station Quietly", &v, false);
        let b = made(json!({ "Station": "jazz:2", "Station:text": "Late Set", "Volume": 35 })).unwrap();
        assert!(b.display == "Play  Late Set on NAME at volume  35" && b.xml.contains("<name>Station</name><value type=\"STRING\"><static>jazz:2</static>") && !b.xml.contains("Late Set"), "{} {}", b.display, b.xml);
        // Read again, the line knows both.
        assert_eq!(action_of(&p, 1, 60, &b.display, &b.xml).unwrap()["values"], json!({ "Station": "jazz:2", "Station:text": "Late Set", "Volume": "35" }));
        // Without its name the value itself is said, and nothing is made up when it is read.
        let b = made(json!({ "Station": "jazz:2", "Volume": 35 })).unwrap();
        assert_eq!(b.display, "Play  jazz:2 on NAME at volume  35");
        assert_eq!(action_of(&p, 1, 60, &b.display, &b.xml).unwrap()["values"], json!({ "Station": "jazz:2", "Volume": "35" }));
        assert!(made(json!({ "Station": "", "Volume": 35 })).unwrap_err().message.contains("Choose"));
        // The notice of the driver with its list, as a Director of 4.3.0 sent it.
        let notice = |seq: &str, data: &str| Element::parse(&format!("<c4soap async=\"1\" name=\"OnDataToUI\"><param name=\"iddevice\" type=\"ulong\">201</param><param name=\"data\" type=\"xml\"><devicecommand><command>CUSTOM_SELECT_DATA</command><params>{data}<param><name>SEQ</name><value type=\"NUMBER\"><static>{seq}</static></value></param></params></devicecommand></param></c4soap>")).unwrap();
        let data = "<param><name>DATA</name><value type=\"STRING\"><static>&lt;list back=\"\"&gt;&lt;item folder=\"true\"&gt;&lt;text&gt;Jazz&lt;/text&gt;&lt;value&gt;jazz&lt;/value&gt;&lt;/item&gt;&lt;item&gt;&lt;text&gt;Late Set&lt;/text&gt;&lt;value&gt;jazz:2&lt;/value&gt;&lt;/item&gt;&lt;item folder=\"true\" selectable=\"true\"&gt;&lt;text&gt;All of it&lt;/text&gt;&lt;value&gt;all&lt;/value&gt;&lt;/item&gt;&lt;/list&gt;</static></value></param>";
        assert!(browse_answer(&notice("7", data), "8").is_none(), "another question's answer");
        let l = browse_json(&browse_answer(&notice("7", data), "7").unwrap().unwrap(), "jazz:2");
        assert_eq!(l, json!({ "back": "", "searchable": true, "items": [
            { "text": "Jazz", "value": "jazz", "folder": true, "selectable": false, "current": false },
            { "text": "Late Set", "value": "jazz:2", "folder": false, "selectable": true, "current": true },
            { "text": "All of it", "value": "all", "folder": true, "selectable": true, "current": false }] }));
        let error = "<param><name>ERROR</name><value type=\"STRING\"><static>Not signed in</static></value></param>";
        assert!(browse_answer(&notice("7", error), "7").unwrap().unwrap_err().message.contains("Not signed in"));
        assert_eq!(said_values("Play PARAM1 on NAME at volume PARAM2", &["Station", "Volume"], "Play  Late Set on NAME at volume  35"), [Some("Late Set".to_string()), Some("35".to_string())]);
        assert_eq!(said_values("Tune PARAM{Station}", &["Station"], "Something else"), [None]);
    }
    /// Composer's Find and Replace: lines about one device act on another one that can do the same.
    #[test]
    fn the_lines_about_one_device_go_over_to_another() {
        let p = house(0);
        let line = |id: i64, dev: i64, key: &str, v: Value| { let b = build(&p, dev, None, key, &v, false).unwrap(); crate::script::Line { id, ..crate::script::Line::new(b.kind, b.device, b.display, b.xml) } };
        let mut test = line(3, 21, "cond:LOAD_ON", json!({}));
        test.steps = vec![line(4, 50, "cmd:LOCK", json!({})), line(5, 21, "cmd:OFF", json!({}))];
        let script = vec![line(1, 21, "cmd:ON", json!({})), line(2, 21, "light.set", json!({ "percent": 40 })), test, line(6, 31, "cmd:ON", json!({}))];
        let run = |l: &mut Vec<crate::script::Line>, v: Value| crate::edit::work(&p, l, "replace_device", &c4_ctx::Args::new(v), vec![]);
        let mut l = script.clone();
        assert_eq!(run(&mut l, json!({ "find": 21, "with": 41 })).unwrap(), "replace Kitchen->Lights with Hall->Lights in 4 lines");
        let about = |l: &[crate::script::Line]| { let mut o = vec![]; for s in l { s.walk(&mut |x| o.push((x.id, x.device))) } o };
        assert_eq!(about(&l), [(1, 41), (2, 41), (3, 41), (4, 50), (5, 41), (6, 31)]);
        assert!(l[1].xml.contains("<static>40</static>") && l[2].display == "If NAME is on" && l[2].kind == 2, "{} {}", l[1].xml, l[2].display);
        // The device and its part are one thing, whichever is named.
        let mut l = script.clone();
        assert!(run(&mut l, json!({ "find": 20, "with": 40 })).is_ok() && about(&l)[0] == (1, 41));
        // Only the selected lines, with what is inside them.
        let mut l = script.clone();
        assert_eq!(run(&mut l, json!({ "find": 21, "with": 41, "steps": [3] })).unwrap(), "replace Kitchen->Lights with Hall->Lights in 2 lines");
        assert_eq!(about(&l), [(1, 21), (2, 21), (3, 41), (4, 50), (5, 41), (6, 31)]);
        // A lock cannot be dimmed: what it can do goes over, the rest stays and is counted; nothing at all is refused.
        let mut l = script.clone();
        let why = run(&mut l, json!({ "find": 21, "with": 50 })).unwrap_err().message;
        assert!(why.contains("cannot do what these lines tell") && about(&l) == about(&script), "{why}");
        let mut l = script.clone();
        assert!(run(&mut l, json!({ "find": 41, "with": 21 })).unwrap_err().message.contains("No line here is about Hall->Lights"));
        assert!(run(&mut l, json!({ "find": 21, "with": 21 })).is_err() && run(&mut l, json!({ "find": 21, "with": 999 })).is_err());
    }
    /// A light takes its variables along, and only what the other one does not have stays behind.
    #[test]
    fn a_device_goes_over_with_its_variables() {
        let mut p = house(0);
        let mut vars = (*p.vars).clone();
        for (d, id, name, ro) in [(21, 2000, "Followed", false), (21, 2001, "Extra", false), (41, 2000, "Followed", false)] { vars.push(crate::sample::var(d, id, name, 4, ro)) }
        p.names = crate::model::Names::new(&p.items, &vars, &p.agents.scenes);
        p.vars = Arc::new(vars);
        let away = p.vars.iter().find(|v| v.name == "Away").unwrap().variable_id;
        let line = |n: i64, dev: i64, var: Option<i64>, key: &str, v: Value| { let b = build(&p, dev, var, key, &v, false).unwrap(); crate::script::Line { id: n, ..crate::script::Line::new(b.kind, b.device, b.display, b.xml) } };
        let script = vec![line(1, 21, None, "cmd:ON", json!({})), line(2, 21, Some(2000), "var.is", json!({ "value": 1 })), line(3, 21, Some(2000), "var.set", json!({ "value": 0 })), line(4, 100_001, Some(away), "var.copy", json!({ "source": "21,2000" }))];
        let used = |l: &[crate::script::Line], d: i64| crate::edit::replace_list(&p, l, None)["used"].as_array().unwrap().iter().find(|u| u["device"] == d && u["variable"].is_null()).map(|u| u["steps"].clone());
        assert_eq!(used(&script, 21), Some(json!([1, 2, 3, 4])));
        let run = |l: &mut Vec<crate::script::Line>| crate::edit::work(&p, l, "replace_device", &c4_ctx::Args::new(json!({ "find": 21, "with": 41 })), vec![]);
        let mut l = script.clone();
        assert_eq!(run(&mut l).unwrap(), "replace Kitchen->Lights with Hall->Lights in 4 lines");
        assert_eq!((used(&l, 21), used(&l, 41)), (None, Some(json!([1, 2, 3, 4]))));
        assert!(l[2].display.contains("41,2000") || crate::model::step_text(&l[2], &p.names).contains("Hall"), "{}", l[2].display);
        // An If with two conditions about it is one line, not two.
        let test = |v: i64| json!({ "action": { "device": 21, "variable": 2000, "key": "var.is", "values": { "value": v } } });
        let mut l = vec![];
        crate::edit::work(&p, &mut l, "add_step", &c4_ctx::Args::new(json!({ "condition": { "any": [{ "all": [test(1), test(0)] }] } })), vec![]).unwrap();
        assert_eq!((l.len(), run(&mut l).unwrap()), (1, "replace Kitchen->Lights with Hall->Lights in 1 line".into()));
        // Only a variable the other one does not have stays, and the count says so.
        let mut l = script.clone();
        l.push(line(5, 21, Some(2001), "var.set", json!({ "value": 1 })));
        assert!(run(&mut l).unwrap().contains("in 4 lines; 1 line about it stay"));
        assert_eq!(used(&l, 21), Some(json!([5])));
    }
    /// The same for a variable: one of its type stands in for it, and only what can is offered.
    #[test]
    fn one_variable_goes_over_to_another() {
        let p = house(0);
        let id = |n: &str| p.vars.iter().find(|v| v.name == n).unwrap().variable_id;
        let (counter, limit, away) = (id("Counter"), id("Limit"), id("Away"));
        let line = |n: i64, var: i64, key: &str, v: Value| { let b = build(&p, 100_001, Some(var), key, &v, false).unwrap(); crate::script::Line { id: n, ..crate::script::Line::new(b.kind, b.device, b.display, b.xml) } };
        let mut l = vec![line(1, counter, "var.add", json!({ "value": 2 })), line(2, counter, "var.is", json!({ "op": "<", "value": 9 })), line(3, away, "var.toggle", json!({}))];
        let list = crate::edit::replace_list(&p, &l, Some((100_001, Some(counter))));
        assert_eq!(list["used"][0]["name"], "Counter");
        assert_eq!(list["used"][0]["steps"], json!([1, 2]));
        assert!(list["fits"].as_array().unwrap().iter().any(|f| f["name"] == "Limit") && list["fits"].as_array().unwrap().iter().all(|f| f["name"] != "Away" && f["name"] != "Counter"), "{list:#}");
        let go = |l: &mut Vec<crate::script::Line>, to: i64| crate::edit::work(&p, l, "replace_device", &c4_ctx::Args::new(json!({ "find": 100_001, "find_variable": counter, "with": 100_001, "with_variable": to })), vec![]);
        assert_eq!(go(&mut l, limit).unwrap(), "replace Variables->Counter with Variables->Limit in 2 lines");
        assert!(l[0].display.contains("Limit") || l[0].xml.contains(&format!("owneriditem=\"{limit}\"")), "{} {}", l[0].display, l[0].xml);
        assert!(go(&mut l, away).unwrap_err().message.contains("not of the same type"));
        // A light: only other lights, no room, no lock, not the project.
        let b = build(&p, 21, None, "cmd:ON", &json!({}), false).unwrap();
        let l = vec![crate::script::Line { id: 1, ..crate::script::Line::new(b.kind, b.device, b.display, b.xml) }];
        let list = crate::edit::replace_list(&p, &l, Some((21, None)));
        let names: Vec<&str> = list["fits"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"Sink Light") && !names.contains(&"Kitchen") && !names.contains(&"Front Door"), "{names:?}");
    }
    /// A light that cannot dim gets no brightness, by whatever way.
    #[test]
    fn a_light_that_cannot_dim_gets_no_brightness() {
        let p = crate::sample::devices();
        let set = json!({ "device": 55, "key": "light.set", "values": { "percent": 40 } });
        let e = crate::edit::work(&p, &mut vec![], "add_step", &c4_ctx::Args::new(json!({ "action": set })), vec![]).unwrap_err().message;
        assert_eq!(e, "Media Room->Switch Light cannot do that.");
        let line = |id: i64, key: &str, v: Value| { let b = build(&p, 51, None, key, &v, false).unwrap(); crate::script::Line { id, ..crate::script::Line::new(b.kind, b.device, b.display, b.xml) } };
        let run = |l: &mut Vec<crate::script::Line>| crate::edit::work(&p, l, "replace_device", &c4_ctx::Args::new(json!({ "find": 51, "with": 55 })), vec![]);
        let mut l = vec![line(1, "light.set", json!({ "percent": 40 }))];
        assert!(run(&mut l).unwrap_err().message.contains("Media Room->Switch Light cannot do what these lines tell") && l[0].device == 51);
        let mut l = vec![line(1, "light.set", json!({ "percent": 40 })), line(2, "cmd:ON", json!({}))];
        assert!(run(&mut l).unwrap().contains("in 1 line; 1 line about it stay") && l[0].device == 51 && l[1].device == 55);
    }
    /// Rooms are not asked for single songs, so nothing is said about one.
    #[test]
    fn a_song_is_not_called_gone() {
        let p = house(0);
        p.media.rooms.lock().unwrap().insert(10, (None, Arc::new(vec![])));
        let xml = |kind: &str| format!("<devicecommand><command>SELECT_AUDIO_MEDIA</command><params><param><name>type</name><value type=\"STRING\"><static>{kind}</static></value></param><param><name>mediaid</name><value type=\"INT\"><static>7</static></value></param></params></devicecommand>");
        assert_eq!(entry_gone(&p, 10, &xml("SONG")), None);
        assert!(entry_gone(&p, 10, &xml("ALBUM")).is_some());
    }
    /// A script goes where something can start it.
    #[test]
    fn only_what_an_item_has_is_an_event() {
        let p = house(0);
        let first = events_for(&p, 10, None)[0]["id"].as_i64().unwrap();
        assert!(has_event(&p, 10, first) && !has_event(&p, 10, 424_242) && !has_event(&p, 21, 424_242) && !has_event(&p, 999, 1));
        assert!(has_event(&p, 100_001, 324) && !has_event(&p, 100_001, 9));
        assert!(has_event(&p, 72, 2) && !has_event(&p, 72, 3), "a macro that is there, and one that is not");
        assert!(is_there(&p, 72, 2) && !is_there(&p, 72, 3) && !is_there(&p, 999, 1) && is_there(&p, 100_001, 324));
        // A script that stands on a number nobody knows is still that event's script.
        let mut q = house(0);
        q.code = Arc::new(vec![Script { device_id: 21, event_id: 424_242, steps: vec![crate::script::Line::new(1, 21, "Turn on the NAME", "<devicecommand><command>ON</command></devicecommand>")], off: false }]);
        assert!(has_event(&q, 21, 424_242));
    }
    #[test]
    fn what_is_wrong_with_a_value_is_said_with_its_unit() {
        let p = house(0);
        let why = |dev: i64, key: &str, v: Value| build(&p, dev, None, key, &v, false).unwrap_err().message;
        assert_eq!(why(0, "flow.delay", json!({ "amount": -5, "unit": "seconds" })), "A delay cannot be shorter than 0 seconds.");
        assert_eq!(why(0, "flow.delay", json!({ "amount": 40_000, "unit": "minutes" })), "A delay can be 33333 minutes at most (23 days). For longer, start a timer or use the Scheduler.");
        assert!(build(&p, 0, None, "flow.delay", &json!({ "amount": 33_333, "unit": "minutes" }), false).is_ok());
        // Half a second is not rounded away, and a driver's number is a number.
        let half = build(&p, 0, None, "flow.delay", &json!({ "amount": 1.5, "unit": "seconds" }), false).unwrap();
        assert!(half.display == "delay 1500 milliseconds" && half.xml.contains("<static>1500</static>"), "{} {}", half.display, half.xml);
        assert!(build(&p, 0, None, "flow.delay", &json!({ "amount": 1.5, "unit": "milliseconds" }), false).is_err());
        assert_eq!(why(60, "dw:Say", json!({ "Text": "Hi", "Volume": "abc" })), "Volume must be a number, and \"abc\" is not one.");
        assert_eq!(why(60, "dw:Say", json!({ "Text": "Hi", "Volume": 2.5 })), "Volume must be a whole number.");
        assert!(build(&p, 60, None, "dw:Say", &json!({ "Text": "Hi", "Volume": "5" }), false).is_ok());
        assert_eq!(why(21, "light.set", json!({ "percent": "abc" })), "Brightness must be a number, and \"abc\" is not one.");
        assert!(build(&p, 21, None, "light.set", &json!({ "percent": "40" }), false).is_ok());
    }
    #[test]
    fn values_the_controller_would_spoil_are_refused() {
        let p = house(0);
        for (var, key, v) in [
            (Some(327), "var.set", json!({ "value": "a & b" })),
            (Some(325), "var.math", json!({ "op": "/", "value": 0 })),
            (Some(325), "var.copy", json!({ "source": "100001,327" })),
            (Some(325), "var.random", json!({ "min": 5, "max": 1 })),
            (Some(1000), "var.set", json!({ "value": 1 })),
        ] {
            let dev = if var == Some(1000) { 21 } else { 100_001 };
            assert!(build(&p, dev, var, key, &v, false).is_err(), "{key}");
        }
        assert!(build(&p, 71, None, "sched.date", &json!({ "op": "=", "date": "2026-02-30" }), false).is_err());
        assert!(build(&p, 71, None, "sched.weekday", &json!({ "op": "<", "days": "2" }), false).is_err());
    }
}
