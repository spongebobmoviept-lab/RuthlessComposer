//! The lines of a plan: what is joined to what, what could be, and every change of it.
//!
//! A line is one of three things in a plan: a cable, what a room uses ("watch", "listen"), or a button of a keypad
//! that switches a light or a scene. Here they are all the same thing, two [`End`]s. [`join`] and [`cut`] turn what
//! a hand wants into changes of the plan ([`Put`]), and [`change`] writes those. The map (`lines.rs`) and the list
//! (`list.rs`) both stand on one [`Model`] and say what a hand did as a [`Hand`]: they change the very same lines,
//! so what is done in the one shows in the other. So does the third view, the gear with its ports and outlets
//! (`ports.rs`): what is plugged in there is a cable like every other one.
use crate::data::{self, Find, Joined, Look, called, net};
use crate::keys::{self, Edit, To};
use area::{Signal, Value, json};
use egui::Color32;
use std::collections::{BTreeMap, HashMap, HashSet};

/// The kind of a line from a button of a keypad.
pub const BUTTON: &str = "BUTTON_LINK";
/// The kinds of a line from a port and from an outlet.
pub const NETWORK: &str = "NETWORK";
pub const POWER: &str = "POWER";

/// What a line is about: the signals of the page Connections, and the power that only a plan knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class { Of(Signal), Power }
impl Class {
    pub const VIDEO: Class = Class::Of(Signal::Video);
    pub const AUDIO: Class = Class::Of(Signal::Audio);
    pub const NETWORK: Class = Class::Of(Signal::Network);
    pub const BUTTONS: Class = Class::Of(Signal::Buttons);
    pub const OTHER: Class = Class::Of(Signal::Other);
    pub fn name(self) -> &'static str { match self { Class::Of(s) => s.name(), Class::Power => "Power" } }
    pub fn color(self) -> Color32 { match self { Class::Of(s) => s.color(), Class::Power => kit::colors().blue } }
    /// Lines of one group go on through a box.
    pub fn group(self) -> u8 { match self { Class::Of(s) => s.group(), Class::Power => 100 } }
    /// Ports and outlets: they are for the installers, and nobody has to use them.
    pub fn plugged(self) -> bool { matches!(self, Class::NETWORK | Class::Power) }
    /// Power stands right after the network.
    fn place(self) -> (u8, bool) { match self { Class::Of(s) => (s as u8, false), Class::Power => (Signal::Network as u8, true) } }
}
impl Ord for Class { fn cmp(&self, o: &Class) -> std::cmp::Ordering { self.place().cmp(&o.place()) } }
impl PartialOrd for Class { fn partial_cmp(&self, o: &Class) -> Option<std::cmp::Ordering> { Some(self.cmp(o)) } }
/// What a button can do with a light, and with a scene: the name of the end, and the word of the plan.
const LIGHT: [(&str, &str); 3] = [("Toggle", "toggle"), ("On", "on"), ("Off", "off")];
const SCENE: [(&str, &str); 3] = [("On", "scene"), ("Off", "scene off"), ("Toggle", "scene toggle")];

/// What an end is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Place { #[default] Device, Room, Scene }

/// One end of a line that is there or could be: an input or output of a device, something a room uses, a button of a
/// keypad, what a button does with a light or a scene.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct End {
    /// The device ("Kitchen/TV"), the room ("Kitchen") or the scene ("Scene Dinner").
    pub at: String,
    pub place: Place,
    /// Its room, and the name of its box: "Movie Player", "Kitchen", "Dinner". As the plan has them, and not cut out of `at`: any name may have a slash in it.
    pub room: String,
    pub title: String,
    /// As the driver calls it ("HDMI 2"), the word of the plan for a room ("watch"), the name of a button.
    pub name: String,
    /// A line begins here. Else one stops here.
    pub gives: bool,
    pub kinds: Vec<String>,
    /// It holds one line: a new one takes the place of the old.
    pub one: bool,
    /// Nothing is joined to it yet.
    pub free: bool,
    /// The button of a keypad, counted from 0. A keypad's end without one is a button that is made when a line begins there.
    pub button: Option<usize>,
    /// A button that runs steps of its own: it is seen, and no line goes to it.
    pub steps: bool,
    /// What goes behind the colon in the plan. Of a port or an outlet it may be empty: then the device stands there alone.
    pub write: String,
    /// A port where a cable comes in, and one could go out as well.
    pub turns: bool,
    /// The lines that begin or stop here: which of [`Look::joined`].
    pub lines: Vec<usize>,
}
impl End {
    /// The same number as long as it is the same end, whatever else changes in the plan.
    pub fn key(&self) -> i64 { if let Some(k) = self.plugs() { return socket(&self.at, k, &self.name) } match self.button { Some(n) => kit::tree::key(&(&self.at, self.place, "button", n)), None => kit::tree::key(&(&self.at, self.place, &self.name, self.gives)) } }
    /// A port, an outlet, or the plug of a device that goes into one: which of the two kinds.
    pub fn plugs(&self) -> Option<&'static str> { self.kinds.iter().find_map(|k| match k.as_str() { NETWORK => Some(NETWORK), POWER => Some(POWER), _ => None }) }
    /// A port or an outlet with a place of its own: something else can be plugged in there.
    pub fn port(&self) -> bool { self.plugs().is_some() && !self.write.is_empty() }
    /// A line can begin here, also when one comes in now.
    fn can_give(&self) -> bool { self.gives || self.turns }
    /// The box it is on.
    pub fn card(&self) -> i64 { card(&self.at, self.place) }
    /// A button that is not there yet.
    pub fn new_button(&self) -> bool { self.gives && self.button.is_none() && self.is_button() }
    /// A button, or what one does with a light or a scene.
    pub fn is_button(&self) -> bool { self.kinds.iter().any(|k| k == BUTTON) }
    /// The name of its box: "Movie Player", "Kitchen", "Dinner".
    pub fn title(&self) -> &str { &self.title }
    /// Its own name as people read it: "HDMI Out", "Watch sound", "Toggle".
    pub fn shown(&self) -> String {
        if self.place == Place::Room { return room_end(&self.name) }
        let n = short(&self.name);
        if n.is_empty() { self.kinds.first().map_or("Not known yet".into(), |k| if self.place == Place::Device { crate::house::kit_word(&word(k)) } else { String::new() }) } else { crate::house::kit_word(n) }
    }
    /// What an end of a room is for, and what else comes along with it. Nothing for any other end.
    pub fn means(&self) -> String {
        match point(&self.name).filter(|_| self.place == Place::Room) { None => String::new(), Some(p) if p.also.is_empty() => format!("{}: {}.", p.name, p.about), Some(p) => format!("{}: {}. Also connects {}.", p.name, p.about, p.also) }
    }
    /// "Movie Player, HDMI Out".
    pub fn label(&self) -> String { format!("{}{}, {}", if self.place == Place::Scene { "Scene " } else { "" }, self.title(), self.shown()) }
    /// Whether a line can go here without another one leaving.
    pub fn open(&self) -> bool { self.free || !self.one }
    /// Why no line goes to a button with steps.
    pub fn runs_steps(&self) -> String { format!("{} runs its own steps. Change it on the tab Keypads", self.label()) }
    /// Whether it has to do with this kind of signal.
    pub fn is(&self, s: Class) -> bool { self.kinds.iter().any(|k| signal(k) == s) }
}
/// The number of a port or an outlet, or of the plug of a device. It stays the same whether a cable goes out there or comes in.
pub fn socket(full: &str, kind: &str, name: &str) -> i64 { kit::tree::key(&(full, "socket", kind, name)) }
/// "port 5" in a sentence, and "LAN 1" as it is.
pub fn small(name: &str) -> String { let name = hole(name); ["Port ", "Outlet ", "Network port", "Power cord", "Uplink"].iter().any(|w| name.starts_with(w)).then(|| { let mut c = name.chars(); c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect()) }).unwrap_or_else(|| name.into()) }
/// The name of a port as people say it. One of a patch panel is two ends, "Port 12 in" and "Port 12 out", and one port.
pub fn hole(name: &str) -> &str { match name.strip_suffix(" in").or(name.strip_suffix(" out")) { Some(n) if n.strip_prefix("Port ").is_some_and(|w| !w.is_empty()) => n, _ => name } }
/// What the plan writes for a port that only a cable names.
fn bare(name: &str) -> &str { match hole(name) { "Network port" | "Power cord" | "Uplink" => "", n => n.strip_prefix("Port ").or(n.strip_prefix("Outlet ")).unwrap_or(n) } }
pub fn card(at: &str, place: Place) -> i64 { kit::tree::key(&(at, place)) }
/// What a room uses, by the name Composer has for it: "Video End-Point" for "watch". Nothing else is called so.
pub fn room_end(word: &str) -> String { point(word).map_or_else(|| crate::house::kit_word(word), |p| p.name.to_string()) }
fn point(word: &str) -> Option<&'static c4_area_plan::writer::Point> { c4_area_plan::writer::POINTS.iter().find(|p| p.word == word) }
/// The room of a box, and its own name.
fn parts<'a>(look: &'a Look, at: &'a str, place: Place) -> (&'a str, &'a str) { match place { Place::Device => look.parts(at), Place::Room => (at, at), Place::Scene => ("", at.strip_prefix("Scene ").unwrap_or(at)) } }
/// The name of a connection without what every one of them says.
fn short(s: &str) -> &str { let s = s.trim_end_matches(" End-Point"); s.strip_suffix(" - Output").unwrap_or(s) }
/// What runs over a kind of connection.
pub fn signal(kind: &str) -> Class { match kind { NETWORK => Class::NETWORK, POWER => Class::Power, k => Class::Of(Signal::of(k, "")) } }
/// A kind of connection in the words of people.
pub fn word(kind: &str) -> String {
    match kind {
        NETWORK => "network".into(), POWER => "power".into(), BUTTON => "a keypad button".into(), "VIDEO_SELECTION" => "the picture for a room".into(), "AUDIO_SELECTION" => "the sound for a room".into(), "TEMPERATURE" => "the temperature for a room".into(),
        "SECURITY_SYSTEM" => "the alarm for a room".into(), "ONSCREEN_SELECTION" => "the menus on a TV".into(),
        k => c4_area_plan::papers::wire(k).map_or_else(|| k.replace('_', " ").to_lowercase(), str::to_string),
    }
}
fn words(kinds: &[String]) -> String { let mut v: Vec<String> = vec![]; for k in kinds { let w = word(k); if !v.contains(&w) { v.push(w) } } v.join(" or ") }

/// Where the line of a plan ends that this is: the place of what it goes to.
fn place_of(j: &Joined) -> Place { if j.room { Place::Room } else if j.scene { Place::Scene } else { Place::Device } }

/// Every end of a plan, with the lines that are on it. Devices first, in the order of the house; then rooms and scenes.
pub fn ends(look: &Look) -> Vec<End> {
    // The ports that take a cable now and could give one.
    let turns: HashSet<i64> = look.ports.gear.iter().flat_map(|g| g.sockets.iter().filter(|s| s.way != "in" && !s.write.is_empty()).map(|s| socket(&g.full, &s.kind, &s.name))).collect();
    let of = |at: &str, (room, title): (&str, &str), place: Place, e: &data::End| End { write: e.write.clone(), at: at.into(), place, room: room.into(), title: title.into(), name: e.name.clone(), gives: e.gives, kinds: e.kinds.clone(), one: e.one, free: e.free, button: e.button, steps: e.steps, turns: false, lines: vec![] };
    let rooms = || look.floors.iter().flat_map(|f| &f.rooms);
    let mut all: Vec<End> = rooms().flat_map(|r| r.devices.iter().map(move |d| (r, d))).flat_map(|(r, d)| d.ends.iter().map(move |e| of(&d.full, (&r.name, &d.name), Place::Device, e))).collect();
    all.extend(rooms().flat_map(|r| r.ends.iter().map(|e| of(&r.name, (&r.name, &r.name), Place::Room, e))));
    // A scene is switched like a light. Any number of buttons can do it.
    for s in &look.scenes { all.extend(SCENE.iter().map(|(name, _)| End { at: format!("Scene {}", s.name), title: s.name.clone(), place: Place::Scene, name: name.to_string(), kinds: vec![BUTTON.into()], free: true, ..Default::default() })) }
    for (i, j) in look.joined.iter().enumerate() {
        for (at, place, name, gives, button) in [(&j.from, Place::Device, &j.out, true, j.button), (&j.to, place_of(j), &j.into, false, None)] {
            let n = all.iter().position(|e| e.at == *at && e.place == place && e.gives == gives && if button.is_some() { e.button == button } else { e.name == *name && e.button.is_none() && (e.plugs().is_none() && !signal(&j.kind).plugged() || e.plugs() == Some(j.kind.as_str())) });
            // A line to something that has no driver, or of a kind nobody pulls by hand: its end is known by the line alone.
            // Where nobody knows which input it is, any number of cables may go.
            let n = n.unwrap_or_else(|| { let (room, title) = parts(look, at, place); let plug = signal(&j.kind).plugged(); all.push(End { write: if plug { bare(name).into() } else { String::new() }, at: at.clone(), place, room: room.into(), title: title.into(), name: name.clone(), gives, one: plug || gives == (j.kind == BUTTON) && !name.is_empty(), button, ..Default::default() }); all.len() - 1 });
            if all[n].kinds.is_empty() && !j.kind.is_empty() { all[n].kinds.push(j.kind.clone()) }
            all[n].lines.push(i);
            if place == Place::Scene { all[n].free = false }
        }
    }
    for e in all.iter_mut().filter(|e| !e.gives && e.plugs().is_some()) { e.turns = turns.contains(&e.key()) }
    all
}

/// Why nothing goes from a thing into itself.
fn itself(e: &End) -> String { if e.plugs() == Some(POWER) { format!("{} cannot feed itself", e.title()) } else { format!("Both are on {}. That would be a loop", e.title()) } }
/// Two of them of which one is a port, an outlet or the plug of a device.
fn plugged(a: &End, b: &End, only: Option<Class>) -> Result<String, String> {
    let (Some(x), Some(y)) = (a.plugs(), b.plugs()) else {
        let (p, o) = if a.plugs().is_some() { (a, b) } else { (b, a) };
        return Err(if p.plugs() == Some(POWER) { format!("{} is for power, and {} is not", p.label(), o.label()) } else { format!("{} is for the network, and {} is not", p.label(), o.label()) });
    };
    if x != y {
        // What is held needs the other kind of place.
        let (out, net) = if x == POWER { (a, b) } else { (b, a) };
        return Err(if out.port() { if net.port() { "An outlet gives power, and a port does not".into() } else { format!("An outlet gives power. {} needs a port here", called(&net.room, net.title())) } } else { "This is a network port. It gives no outlet power".into() });
    }
    if a.lines.iter().any(|l| b.lines.contains(l)) { return Err("These two are already connected".into()) }
    if a.at == b.at { return Err(itself(a)) }
    match (a.can_give(), b.can_give()) {
        (true, true) if x == POWER => return Err("Both are outlets. An outlet feeds a device".into()),
        (false, false) if x == POWER => return Err("Neither of them is an outlet. A power cable begins at an outlet".into()),
        (false, false) => return Err("Neither of them has a port to give. A network cable begins at a switch, a router or a modem".into()),
        _ => {}
    }
    if only.is_some_and(|s| signal(x) != s) { return Err(format!("These two are connected under {}. Choose that, or Everything, at the top", signal(x).name())) }
    Ok(x.into())
}

/// The kind of line that joins these two, or why none does. `only`: lines of this kind of signal.
pub fn fits(a: &End, b: &End, only: Option<Class>) -> Result<String, String> {
    if a.key() == b.key() { return Err("This is where it came from".into()) }
    if let Some(e) = [a, b].into_iter().find(|e| e.steps) { return Err(e.runs_steps()) }
    if a.plugs().is_some() || b.plugs().is_some() { return plugged(a, b, only) }
    let button = End::is_button;
    if a.gives == b.gives {
        return Err(match (a.gives, button(a) && button(b)) {
            (true, true) => "Both are buttons. A button goes to a light or a scene",
            (true, false) => "Both are outputs. An output goes to an input",
            (false, true) => "A light or a scene is switched by a button. Connect it to a button of a keypad",
            (false, false) => if a.place == Place::Room && b.place == Place::Room { "Both are rooms. A room uses a device" } else { "Both are inputs. An input needs an output" },
        }.into());
    }
    if a.lines.iter().any(|l| b.lines.contains(l)) { return Err("These two are already connected".into()) }
    let (from, to) = if a.gives { (a, b) } else { (b, a) };
    let both: Vec<&String> = to.kinds.iter().filter(|k| from.kinds.contains(k)).collect();
    // A keypad with a light of its own may switch it. A cable from a device into itself is a slip of the hand.
    if a.at == b.at && a.place == Place::Device && b.place == Place::Device && !both.is_empty() && !button(from) { return Err(format!("Both are on {}. A cable goes from one device to another", a.title())) }
    match both.iter().find(|k| only.is_none_or(|s| signal(k) == s)) {
        Some(k) => Ok(k.to_string()),
        None if a.kinds.is_empty() || b.kinds.is_empty() => Err(format!("Nobody knows yet what fits {}: a driver is missing. Get it under To do", if a.kinds.is_empty() { a.label() } else { b.label() })),
        None if both.is_empty() => Err(if button(from) { format!("A button goes to a light or a scene. {} is neither", to.label()) } else if button(to) { format!("Only a button of a keypad switches {}", to.title()) } else { format!("{} gives {}; {} takes {}", from.label(), words(&from.kinds), to.label(), words(&to.kinds)) }),
        None => Err(format!("These two are connected under {}. Choose that, or Everything, at the top", signal(both[0]).name())),
    }
}

/// A change of the lines of a plan.
#[derive(Debug, Clone, PartialEq)]
pub enum Put {
    /// A cable from an output to an input, each as "Room/Device:Connection", and its kind ("HDMI"). With a number it takes the place of
    /// that cable of the plan's list, which goes: every cable after it then finds the same ends free as before.
    Cable(Option<usize>, String, String, String),
    /// The cable at this place is plugged in elsewhere, or is of another kind: from, to, kind. It is still the same cable, so its number on the papers stays.
    Plug(usize, String, String, String),
    /// The cable at this place says from now on which ends it takes: those it has already. See [`Joined::named`].
    Named(usize, Value),
    /// The cable at this place of the plan's list goes.
    Uncable(usize),
    /// What a room uses: the room, the word ("watch", "listen"), and where it comes from as "Room/Device:Connection". None: nothing any more.
    Use(String, String, Option<String>),
    /// What a button of a keypad switches.
    Button(Edit),
    /// What is written on the cable at this place: at the port or outlet (`true`), or at the other end. Empty: the program makes it.
    Label(usize, bool, String),
    /// A line for the installers on the cable at this place.
    Note(usize, String),
    /// What is written on a port or an outlet with nothing of the plan in it: the device, the port as [`End::write`] has it, whether it is an outlet.
    Spare(String, String, bool, String),
    /// How many "ports" or "outlets" a device has, or their names.
    Count(String, &'static str, Value),
    /// Whether it gives power over the network cable, or gets its own that way. Null: nobody says.
    Poe(String, Value),
    /// Plug in what waits.
    Fill(Option<net::Kind>, net::Ports),
}

/// Writes the changes into a plan. False: there was nothing to do.
pub fn change(plan: &mut Value, all: &[Put]) -> bool { change_and_say(plan, all).0 }
/// The same, and what there is to tell about it.
pub fn change_and_say(plan: &mut Value, all: &[Put]) -> (bool, String) {
    let was = plan.clone();
    let cable = |from: &str, to: &str, kind: &str| { let mut c = json!({ "from": from, "to": to }); if signal(kind).plugged() { c["kind"] = json!(kind.to_lowercase()) } else if !kind.is_empty() { c["kind"] = json!(kind) } c };
    // The places are those of the list as it was: first what changes where it stands, then what goes, the last one first.
    let mut more = vec![];
    for p in all {
        let had = |plan: &mut Value, i: usize, new: &Value| if let (Some(c), Some(new)) = (plan.get_mut("cables").and_then(|c| c.get_mut(i)).and_then(Value::as_object_mut), new.as_object()) { for (k, v) in new { c.insert(k.clone(), v.clone()); } };
        match p { Put::Plug(i, from, to, kind) => had(plan, *i, &cable(from, to, kind)), Put::Named(i, ends) => had(plan, *i, ends), Put::Label(i, port, text) => label(plan, *i, *port, text.trim()), Put::Note(i, text) => if let Some(c) = plan.get_mut("cables").and_then(|c| c.get_mut(*i)) { put(c, "note", text.trim().into()) }, _ => {} }
        let Put::Cable(at, from, to, kind) = p else { continue };
        match at.and_then(|i| plan.get_mut("cables")?.as_array_mut()?.get_mut(i)) { Some(c) => *c = cable(from, to, kind), None => more.push(cable(from, to, kind)) }
    }
    let mut gone: Vec<usize> = all.iter().filter_map(|p| match p { Put::Uncable(i) => Some(*i), _ => None }).collect();
    gone.sort_unstable();
    gone.dedup();
    if let Some(c) = plan.get_mut("cables").and_then(Value::as_array_mut) { for i in gone.into_iter().rev() { if i < c.len() { c.remove(i); } } }
    if !more.is_empty() { match plan.get_mut("cables").and_then(Value::as_array_mut) { Some(a) => a.extend(more), None => if let Some(o) = plan.as_object_mut() { o.insert("cables".into(), Value::Array(more)); } } }
    let mut said = String::new();
    for p in all {
        match p {
            Put::Cable(..) | Put::Plug(..) | Put::Named(..) | Put::Uncable(_) | Put::Label(..) | Put::Note(..) => {}
            Put::Spare(full, write, outlet, text) => if let Some(d) = device(plan, full) { spare(d, write, *outlet, text.trim()) },
            Put::Count(full, what, n) => if let Some(d) = device(plan, full) { put(d, what, n.clone()) },
            Put::Poe(full, v) => if let Some(d) = device(plan, full) { put(d, "poe", v.clone()) },
            Put::Fill(what, now) => said = filled(&net::fill(plan, now, *what)),
            Put::Use(room, word, on) => uses(plan, room, word, on.as_deref()),
            Put::Button(e) => { keys::change(plan, e); }
        }
    }
    if plan.get("cables").and_then(Value::as_array).is_some_and(Vec::is_empty) && let Some(o) = plan.as_object_mut() { o.remove("cables"); }
    (*plan != was, said)
}
/// What "Fill it for me" did, in a sentence or two.
fn filled(f: &net::Filled) -> String {
    let mut v = vec![];
    // Through a patch panel it is two cables and one device: the patch cord says nothing.
    let count = f.plugged.iter().filter(|p| !p.says.is_empty()).count().max(f.plugged.len().min(1));
    // One device by itself needs no count: it is seen where it is now.
    if count != 1 || !f.left.is_empty() { v.push(match count { 0 if f.left.is_empty() => "Nothing waits for a port or an outlet".to_string(), 0 => "Nothing was plugged in".into(), n => format!("{n} plugged in") }) }
    if !f.left.is_empty() {
        let all: Vec<String> = f.left.iter().take(4).map(|l| data::said(&l.device)).collect();
        let more = f.left.len().saturating_sub(4);
        v.push(format!("{} found no place: {}{}", f.left.len(), all.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }));
        if let [one] = &f.left[..] && !one.why.is_empty() { v.push(one.why.clone()) }
    }
    v.extend(f.notes.iter().cloned());
    v.iter().map(|s| s.trim_end_matches('.')).collect::<Vec<_>>().join(". ")
}
/// Sets a part of something in the plan. Nothing in it: the part goes.
fn put(v: &mut Value, part: &str, to: Value) { if to.is_null() || to == "" { if let Some(o) = v.as_object_mut() { o.remove(part); } } else if v.is_object() { v[part] = to } }
fn device<'a>(plan: &'a mut Value, full: &str) -> Option<&'a mut Value> { plan.get_mut("devices")?.as_array_mut()?.iter_mut().find(|d| full.eq_ignore_ascii_case(format!("{}/{}", d["room"].as_str().unwrap_or("").trim(), d["name"].as_str().unwrap_or("").trim()).trim_start_matches('/'))) }
/// The label at one end of a cable. The other one stays, whichever way it was written.
fn label(plan: &mut Value, i: usize, port: bool, text: &str) {
    let Some(c) = plan.get_mut("cables").and_then(|c| c.get_mut(i)) else { return };
    let at = |n: usize| match &c["label"] { Value::String(s) if n == 0 => s.clone(), Value::Array(a) => a.get(n).and_then(Value::as_str).unwrap_or("").to_string(), _ => String::new() };
    let (here, there) = if port { (text.to_string(), at(1)) } else { (at(0), text.to_string()) };
    put(c, "label", if there.is_empty() { json!(here) } else { json!([here, there]) });
}
/// The word before the number of a port, taken away: "Outlet 3" and "3" are the same one.
fn number(key: &str) -> (Option<bool>, String) { let k = key.trim().to_lowercase(); if let Some(n) = k.strip_prefix("outlet ") { (Some(true), n.trim().into()) } else if let Some(n) = k.strip_prefix("port ") { (Some(false), n.trim().into()) } else { (None, k) } }
fn spare(d: &mut Value, write: &str, outlet: bool, text: &str) {
    // With ports and outlets on it, an outlet says that it is one.
    let numbered = write.chars().all(|c| c.is_ascii_digit());
    let mut all = d["labels"].as_object().cloned().unwrap_or_default();
    let want = number(write).1;
    all.retain(|k, _| { let (which, n) = number(k); n != want || numbered && which.unwrap_or(false) != outlet });
    if !text.is_empty() { all.insert(if outlet && numbered { format!("outlet {write}") } else { write.into() }, json!(text)); }
    put(d, "labels", if all.is_empty() { Value::Null } else { Value::Object(all) });
}
fn uses(plan: &mut Value, room: &str, word: &str, on: Option<&str>) {
    let Some(p) = plan.as_object_mut() else { return };
    if on.is_some() && !p.get("rooms").is_some_and(Value::is_object) { p.insert("rooms".into(), json!({})); }
    let Some(rooms) = p.get_mut("rooms").and_then(Value::as_object_mut) else { return };
    // The room as the plan writes it.
    let key = rooms.keys().find(|k| k.eq_ignore_ascii_case(room)).cloned().unwrap_or_else(|| room.to_string());
    match on {
        Some(on) => { let r = rooms.entry(key).or_insert_with(|| json!({})); if !r.is_object() { *r = json!({}) } r[word] = json!(on) }
        None => if let Some(r) = rooms.get_mut(&key).and_then(Value::as_object_mut) { r.remove(word); if r.is_empty() { rooms.remove(&key); } },
    }
    if rooms.is_empty() { p.remove("rooms"); }
}

/// What one move of a hand changes: its name for Undo, the changes, and what to tell when another line had to go for it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Step {
    pub title: String, pub puts: Vec<Put>, pub said: String,
    /// What is true from now on: "Outlet 3 of WattBox controls Router". For the view of the ports, where it is said.
    pub told: String,
    /// The end it is about, for a view that wants to show it: where the line stops.
    pub at: Option<(i64, i64)>,
    /// The devices where a cable leaves a place in the plan's list: see [`steady`].
    pub on: Vec<String>,
}
impl Step {
    /// A cable that names no end takes the first one that is free. So before another one goes away on the same devices, it is written down where it is plugged in now: only the line somebody touched changes.
    fn steady(mut self, look: &Look) -> Step {
        if self.on.is_empty() { return self }
        let mine: HashSet<usize> = self.puts.iter().filter_map(|p| match p { Put::Cable(Some(i), ..) | Put::Uncable(i) | Put::Plug(i, ..) => Some(*i), _ => None }).collect();
        for j in &look.joined {
            let (Some(i), Some(ends)) = (j.cable, &j.named) else { continue };
            if !mine.contains(&i) && self.on.iter().any(|d| *d == j.from || *d == j.to) { self.puts.push(Put::Named(i, ends.clone())) }
        }
        self
    }
}

/// What a view of the lines wants the page to do.
pub enum Want {
    /// Change the plan: what it is called for Undo, the changes, and what to tell once it is written.
    Put(String, Vec<Put>, String),
    Act(crate::Act),
}
impl From<Step> for Want { fn from(s: Step) -> Want { Want::Put(s.title, s.puts, s.said) } }

/// The two ends of a line in a sentence: without the room when both are in the same one.
fn names<'a>(look: &'a Look, a: (&'a str, Place), b: (&'a str, Place)) -> (String, String) {
    let parts = |(at, place): (&'a str, Place)| parts(look, at, place);
    let near = if parts(a).0 == parts(b).0 { parts(a).0 } else { "" };
    let who = |x: (&'a str, Place)| match (x.1, parts(x)) { (Place::Device, (r, n)) if r == near => n.to_string(), (Place::Device, (r, n)) => called(r, n), _ => x.0.to_string() };
    (who(a), who(b))
}
fn line(look: &Look, j: &Joined) -> String { let (a, b) = names(look, (&j.from, Place::Device), (&j.to, place_of(j))); format!("the connection from {a} to {b}") }
/// An end as a plan writes it: "Den/TV:HDMI 2".
fn written(e: &End) -> String { if e.plugs().is_some() { if e.write.is_empty() { e.at.clone() } else { format!("{}:{}", e.at, e.write) } } else if e.name.is_empty() { e.at.clone() } else { format!("{}:{}", e.at, e.name) } }

/// What a device is in the network: "switch", "router", "patch panel".
fn role<'a>(look: &'a Look, at: &str) -> &'a str { look.ports.gear.iter().find(|g| g.full == at).map(|g| &g.role).or_else(|| look.device(at).map(|d| &d.role)).map_or("", String::as_str) }
pub fn panel(look: &Look, at: &str) -> bool { role(look, at) == "patch panel" }
/// The two ends of a port of a patch panel: where the cable of the switch comes in, and where the one to the room goes out.
fn halves<'a>(all: &'a [End], e: &End) -> Option<(&'a End, &'a End)> {
    let half = |gives: bool| all.iter().find(|x| x.at == e.at && x.gives == gives && x.write == e.write && x.plugs() == e.plugs());
    Some((half(false)?, half(true)?))
}
/// The end of this port that a cable to `other` takes. Only a patch panel has two to choose from: what is nearer to the
/// internet comes in, everything else goes out.
fn side<'a>(look: &Look, all: &'a [End], e: &'a End, other: &End) -> &'a End {
    if !e.port() || !panel(look, &e.at) { return e }
    let Some((comes, goes)) = halves(all, e) else { return e };
    if panel(look, &other.at) { return if other.gives { comes } else { goes } }
    let feeds = other.can_give() && matches!(role(look, &other.at), "modem" | "router" | "switch");
    // A second switch behind the panel: what feeds it is there already.
    if feeds && (comes.open() || !goes.open()) { comes } else { goes }
}
/// The same for both. Between two panels it goes from the first to the second, unless only the other way is free.
fn sides<'a>(look: &Look, all: &'a [End], a: &'a End, b: &'a End) -> (&'a End, &'a End) {
    if a.port() && b.port() && panel(look, &a.at) && panel(look, &b.at) && let (Some(x), Some(y)) = (halves(all, a), halves(all, b)) {
        return if !(x.1.open() && y.0.open()) && x.0.open() && y.1.open() { (x.0, y.1) } else { (x.1, y.0) };
    }
    (side(look, all, a, b), side(look, all, b, a))
}
/// Whether a click may join these two ports: nothing has to leave for it.
pub fn free_for(look: &Look, all: &[End], a: &End, b: &End) -> bool { let (a, b) = sides(look, all, a, b); a.open() && b.open() }

/// Join these two, whichever of them the hand began with. An end that holds one line gives up the one it has.
/// A cable whose plug is pulled from its input to another input is plugged in there. Refused, with the reason, when
/// they do not fit. `all`: every end of the plan, see [`ends`].
pub fn join(look: &Look, all: &[End], a: &End, b: &End, only: Option<Class>) -> Result<Step, String> {
    if a.port() && b.port() && a.at == b.at && panel(look, &a.at) && let Some(s) = reseat(look, all, a, b) { return s }
    let (a, b) = sides(look, all, a, b);
    if let (Some(x), Some(y)) = (a.plugs(), b.plugs()) && x == y && a.key() != b.key() && let Some(s) = plugs(look, all, a, b, only) { return s }
    match moved(look, all, a, b, only) { Some((far, n)) => link(look, all, far, b, only, Some(n)), None => link(look, all, a, b, only, None) }
}
/// All that is in one port of a patch panel goes to another one of it, and what is there comes back here. None: there is nothing in it.
fn reseat(look: &Look, all: &[End], a: &End, b: &End) -> Option<Result<Step, String>> {
    if a.write == b.write { return Some(Err("This is where it came from".into())) }
    let mine = |e: &End| { let (x, y) = halves(all, e)?; Some([x, y].into_iter().flat_map(|h| h.lines.iter().map(move |l| (h, *l))).collect::<Vec<_>>()) };
    let (from, back) = (mine(a)?, mine(b)?);
    if from.is_empty() { return None }
    let (mut puts, mut on) = (vec![], vec![a.at.clone()]);
    for (lines, to) in [(&from, b), (&back, a)] {
        for (h, n) in lines {
            let (j, (f, t)) = (look.joined.get(*n)?, both(all, *n)?);
            let new = End { write: to.write.clone(), ..(*h).clone() };
            let (f, t) = if f.key() == h.key() { (&new, t) } else { (f, &new) };
            puts.push(Put::Plug(j.cable?, written(f), written(t), NETWORK.into()));
            on.extend([j.from.clone(), j.to.clone()]);
        }
    }
    let title = format!("{} {} {} {} on {}", if back.is_empty() { "move" } else { "trade" }, small(&a.name), if back.is_empty() { "to" } else { "and" }, small(&b.name), a.title());
    let said = unspared(look, all, b, &mut puts).unwrap_or_default();
    Some(Ok(Step { title, puts, said, at: Some((b.card(), b.key())), on, ..Default::default() }))
}
/// The plug of a cable, pulled out of its input and over to another one that the cable's other end fits: that other
/// end, and which of [`Look::joined`] it is.
fn moved<'a>(look: &Look, all: &'a [End], a: &End, b: &End, only: Option<Class>) -> Option<(&'a End, usize)> {
    let plug = |e: &End| !e.gives && e.place == Place::Device && !e.is_button();
    if !plug(a) || !plug(b) || a.open() || a.key() == b.key() { return None }
    let [n] = a.lines[..] else { return None };
    look.joined.get(n)?.cable?;
    let far = all.iter().find(|e| e.gives && e.lines.contains(&n))?;
    fits(far, b, only).ok().map(|_| (far, n))
}
/// How near to the internet a device is: a network cable begins at the nearer one.
pub fn near(look: &Look, at: &str) -> u8 { match role(look, at) { "modem" => 0, "router" => 1, "switch" => 2, "patch panel" => 3, "access point" => 4, _ => 5 } }
/// "Kitchen Access Point on Switch, port 5", by the two ends of a cable.
fn on_port(look: &Look, from: &End, to: &End) -> String {
    let alone = look.ports.gear.iter().filter(|g| g.name == from.title).count() < 2;
    let gear = if alone { from.title.clone() } else { called(&from.room, &from.title) };
    let what = if to.port() && look.ports.gear.iter().filter(|g| g.name == to.title).count() < 2 { to.title.clone() } else { called(&to.room, &to.title) };
    let what = if to.port() && panel(look, &to.at) { format!("{what} {}", to.write) } else { what };
    if from.port() { format!("{what} on {gear}, {}", small(&from.name)) } else { format!("{what} on {gear}") }
}
/// Which of the two a cable begins at: where it can, and else at the one nearer to the internet.
fn turned<'a>(look: &Look, a: &'a End, b: &'a End) -> (&'a End, &'a End) { match (a.can_give(), b.can_give()) { (true, false) => (a, b), (false, true) => (b, a), _ => if near(look, &b.at) < near(look, &a.at) { (b, a) } else { (a, b) } } }
/// "Port 1 of Switch goes to LAN 2 of Router", "Outlet 3 of WattBox controls Router". `a`: what the hand began with.
fn told(look: &Look, all: &[End], a: &End, b: &End, from: &End) -> String {
    let (x, y) = if a.port() && !(a.plugs() == Some(POWER) && !a.gives) { (a, b) } else { (b, a) };
    if !x.port() { return String::new() }
    let device = |e: &End| if e.room == x.room { e.title.clone() } else { called(&e.room, &e.title) };
    let behind = |e: &End| if panel(look, &e.at) { let other = halves(all, e).map(|(i, o)| if e.gives { i } else { o })?; let n = *other.lines.first()?; let (f, t) = both(all, n)?; let far = if other.gives { t } else { f }; Some(format!("{}, through {} {}", if far.port() { format!("{} of {}", small(&far.name), device(far)) } else { device(far) }, device(e), e.write)) } else { None };
    let what = behind(y).unwrap_or_else(|| if y.port() { format!("{} of {}", small(&y.name), device(y)) } else { device(y) });
    format!("{} of {} {} {what}", hole(&x.name), x.title, if x.plugs() == Some(POWER) { "controls" } else if x.key() == from.key() { "goes to" } else { "comes from" })
}
/// A cable that is there and goes to another port or outlet, or two that trade places. None: this is a new cable.
fn plugs(look: &Look, all: &[End], a: &End, b: &End, only: Option<Class>) -> Option<Result<Step, String>> {
    let [n] = a.lines[..] else { return None };
    let (from, to) = both(all, n)?;
    let far = if from.key() == a.key() { to } else { from };
    if far.key() == b.key() { return Some(Err("These two are already connected".into())) }
    if !b.port() { return None }
    // From port to port it is the plug that is held. The plug of a device goes where it is let go, and brings its cable.
    // So does a port of a patch panel: something else feeds it now. And what only goes to another port of the same thing keeps this end.
    if !a.port() || panel(look, &a.at) || far.at == b.at { return swap(look, all, n, None, a, b, only) }
    swap(look, all, n, Some(a), far, side(look, all, b, far), only)
}
/// The cable `n` keeps the end `stays` and goes to `b` with its other one. `held`: the port it leaves, where what is in `b` goes. None: that is unplugged.
fn swap(look: &Look, all: &[End], n: usize, held: Option<&End>, stays: &End, b: &End, only: Option<Class>) -> Option<Result<Step, String>> {
    let i = look.joined.get(n)?.cable?;
    let kind = stays.plugs()?;
    if b.lines.contains(&n) { return Some(Err("These two are already connected".into())) }
    // Whether this end and that one can hold a cable between them, whatever is in them now.
    let could = |x: &End, y: &End| plugged(&End { lines: vec![], ..x.clone() }, &End { lines: vec![], ..y.clone() }, only);
    if let Err(why) = could(stays, b) { return Some(Err(why)) }
    let (from, to) = turned(look, stays, b);
    let mut puts = vec![Put::Plug(i, written(from), written(to), kind.into())];
    let mut on = vec![look.joined[n].from.clone(), look.joined[n].to.clone(), b.at.clone()];
    let (mut title, mut said) = (on_port(look, from, to), vec![]);
    for m in &b.lines {
        let j = look.joined.get(*m)?;
        on.extend([j.from.clone(), j.to.clone()]);
        let other = both(all, *m).map(|(f, t)| if f.key() == b.key() { t } else { f })?;
        match held.filter(|_| b.lines.len() == 1).map(|a| (a, could(other, a))) {
            Some((a, Ok(_))) => { let (f, t) = turned(look, other, a); puts.push(Put::Plug(j.cable?, written(f), written(t), kind.into())); title = format!("trade {} and {} on {}", small(&a.name), small(&b.name), b.title()) }
            Some((_, Err(why))) => return Some(Err(why)),
            None => { puts.push(Put::Uncable(j.cable?)); said.push(format!("This replaced {}", line(look, j))) }
        }
    }
    said.extend(unspared(look, all, b, &mut puts));
    Some(Ok(Step { title, puts, told: if held.is_none() { told(look, all, b, stays, from) } else { String::new() }, said: said.join(". "), at: Some((b.card(), b.key())), on }))
}
/// A cable comes onto a port that had a label of its own: that goes, for the label of the cable counts now. Says so.
fn unspared(look: &Look, all: &[End], e: &End, puts: &mut Vec<Put>) -> Option<String> {
    let mine = |e: &End| look.ports.find(e.key()).map(|(_, s)| s).filter(|s| s.free && s.typed && !s.label.is_empty());
    let s = mine(e).or_else(|| halves(all, e).filter(|_| panel(look, &e.at)).and_then(|(x, y)| mine(x).or(mine(y))))?;
    puts.push(Put::Spare(e.at.clone(), e.write.clone(), e.plugs() == Some(POWER), String::new()));
    Some(format!("This replaced the label {}", s.label))
}
/// `same`: the line this is, when it only goes somewhere else.
fn link(look: &Look, all: &[End], a: &End, b: &End, only: Option<Class>, same: Option<usize>) -> Result<Step, String> {
    let kind = fits(a, b, only)?;
    let plug = a.plugs().is_some();
    let (from, to) = if plug { turned(look, a, b) } else if a.gives { (a, b) } else { (b, a) };
    let same = same.and_then(|n| look.joined.get(n));
    // The cable that is there stays the kind it is, where the new input takes that too.
    let kind = same.map(|j| &j.kind).filter(|k| from.kinds.contains(k) && to.kinds.contains(k)).cloned().unwrap_or(kind);
    let old: Vec<&Joined> = [from, to].into_iter().filter(|e| !e.open()).flat_map(|e| &e.lines).filter_map(|i| look.joined.get(*i)).collect();
    // A cable takes the place of the one that goes.
    let mut gone = old.iter().filter_map(|j| j.cable);
    let at = if same.is_some() { None } else { gone.next() };
    let mut puts: Vec<Put> = gone.map(Put::Uncable).collect();
    let mut on: Vec<String> = old.iter().copied().chain(same).filter(|j| j.cable.is_some()).flat_map(|j| [j.from.clone(), j.to.clone()]).collect();
    if !on.is_empty() { on.extend([from.at.clone(), to.at.clone()]) }
    let mut said: Vec<String> = old.iter().map(|j| format!("This replaced {}", line(look, j))).collect();
    puts.push(if kind == BUTTON {
        let scene = to.place == Place::Scene;
        let how = if scene { SCENE } else { LIGHT }.iter().find(|w| w.0 == to.name).map_or(if scene { "scene" } else { "toggle" }, |w| w.1);
        let what = if scene { to.title().to_string() } else { to.at.clone() };
        let pad = look.keypads.iter().find(|k| k.full == from.at);
        // A full keypad has a place for it only because a tall button gives one away.
        if let Some((name, size)) = pad.filter(|_| from.new_button()).and_then(keys::shrinks) { said.push(if size == 1 { format!("{name} is now one place high, to make room") } else { format!("{name} is now {size} places high, to make room") }) }
        let does = match from.button {
            Some(n) => To::Does(n, how, what),
            // A new one is called like what it is for, with the room when that is another one.
            None => To::New(if scene || to.room == from.room { to.title().to_string() } else { called(&to.room, &to.title) }, how, what),
        };
        Put::Button(Edit { key: pad.map_or_else(|| from.at.clone(), |k| k.key.clone()), full: from.at.clone(), to: does })
    } else if to.place == Place::Room { Put::Use(to.at.clone(), to.name.clone(), Some(written(from))) } else if let Some(i) = same.and_then(|j| j.cable) { Put::Plug(i, written(from), written(to), kind) } else { Put::Cable(at, written(from), written(to), kind) });
    let (x, y) = names(look, (&from.at, from.place), (&to.at, to.place));
    if plug { for e in [from, to] { said.extend(unspared(look, all, e, &mut puts)) } }
    Ok(Step { title: if plug { on_port(look, from, to) } else { format!("connect {x} to {y}") }, puts, said: said.join(". "), told: if plug { told(look, all, a, b, from) } else { String::new() }, at: Some(if plug && from.port() { (from.card(), from.key()) } else { (to.card(), to.key()) }), on })
}

/// The two ends of a line of the plan, where it begins and where it stops.
fn both<'a>(all: &'a [End], n: usize) -> Option<(&'a End, &'a End)> { Some((all.iter().find(|e| e.gives && e.lines.contains(&n))?, all.iter().find(|e| !e.gives && e.lines.contains(&n))?)) }
/// The kinds of cable a line could be, when its two plugs take more than one: the cable that is there is one of them.
pub fn cables(look: &Look, all: &[End], n: usize) -> Vec<String> {
    let Some((from, to)) = look.joined.get(n).filter(|j| j.cable.is_some()).and_then(|_| both(all, n)) else { return vec![] };
    let v: Vec<String> = to.kinds.iter().filter(|k| from.kinds.contains(k)).cloned().collect();
    if v.len() > 1 { v } else { vec![] }
}
/// Say which kind of cable this line is.
pub fn recable(look: &Look, all: &[End], n: usize, kind: &str) -> Result<Step, String> {
    let j = look.joined.get(n).ok_or("This connection is gone already")?;
    let ((from, to), i) = both(all, n).zip(j.cable).ok_or("Only a cable has a kind")?;
    Ok(Step { title: format!("kind of {}", line(look, j)), puts: vec![Put::Plug(i, written(from), written(to), kind.into())], at: Some((to.card(), to.key())), ..Default::default() })
}

/// Take this line out of the plan: which of [`Look::joined`].
pub fn cut(look: &Look, n: usize) -> Result<Step, String> {
    let j = look.joined.get(n).ok_or("This connection is gone already")?;
    let put = if let Some(c) = j.cable { Put::Uncable(c) }
        else if j.room && !j.follows.is_empty() {
            return Err(format!("{} hears what it watches from {}. Connect a receiver to \"{}\" to hear it there, or disconnect \"{}\"", j.to, look.parts(&j.from).1, room_end("watch sound"), room_end("watch")))
        }
        else if j.room { Put::Use(j.to.clone(), j.into.clone(), None) }
        else if let Some(b) = j.button { Put::Button(Edit { key: j.keypad.clone(), full: j.from.clone(), to: To::Does(b, "", String::new()) }) }
        else { return Err("The plan does not say where this connection comes from, so it cannot be taken out here".into()) };
    let on = if j.cable.is_some() { vec![j.from.clone(), j.to.clone()] } else { vec![] };
    let (a, b) = names(look, (&j.from, Place::Device), (&j.to, place_of(j)));
    let title = if signal(&j.kind).plugged() { format!("unplug {b} from {a}, {}", small(&j.out)) } else { format!("disconnect {a} from {b}") };
    Ok(Step { title, puts: vec![put], on, ..Default::default() })
}

/// Take every line of this end out of the plan, in one step. None: it has none.
pub fn clear(look: &Look, e: &End) -> Option<Result<Step, String>> {
    if let [n] = e.lines[..] { return Some(cut(look, n)) }
    let (mut all, mut on, mut no) = (vec![], vec![], None);
    // A line that comes with another one goes with it: only what the plan says is taken out.
    for n in &e.lines { match cut(look, *n) { Ok(s) => { all.extend(s.puts); on.extend(s.on) } Err(why) => no = Some(why) } }
    if all.is_empty() { return no.map(Err) }
    Some(Ok(Step { title: format!("disconnect all {} of {}", e.lines.len(), e.label()), puts: all, on, ..Default::default() }))
}

/// The ways the lines of a plan are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View { List, #[default] Map, Ports }

/// The port or outlet where something goes when nobody says which: a free one of this kind on this device. What needs its
/// power over the cable gets one that gives it; for the others these are kept free as long as there are some without.
/// SFP comes last, and so does a port with a label of its own.
pub fn next_free<'a>(look: &'a Look, gear: &str, kind: &str, who: &str) -> Option<&'a net::Socket> {
    let g = look.ports.gear.iter().find(|g| g.full == gear)?;
    let poe = look.ports.waiting.iter().any(|w| w.full == who && w.kind == NETWORK && w.poe == "needs");
    let some = g.sockets.iter().any(|s| s.kind == kind && s.poe) && g.sockets.iter().any(|s| s.kind == kind && !s.poe && !s.sfp && s.way != "in");
    // In a patch panel one with nothing in it at all.
    let empty = |s: &net::Socket| g.role != "patch panel" || !g.sockets.iter().any(|x| x.write == s.write && !x.free);
    g.sockets.iter().filter(|s| s.kind == kind && s.free && s.way != "in" && !s.write.is_empty() && empty(s)).min_by_key(|s| (s.typed, s.sfp, if poe { !s.poe } else { some && s.poe }))
}

/// A line let go on a box, on none of its ends: its one free end that fits is taken. A light or a scene takes it at
/// the first thing a button does. `card`: the box, see [`card`].
pub fn onto(look: &Look, all: &[End], from: &End, card: i64, only: Option<Class>, view: View) -> Result<Step, String> {
    let here: Vec<&End> = all.iter().filter(|e| e.card() == card).collect();
    // On a switch every free port is as good as the next: nobody is asked which.
    if let Some(kind) = from.plugs() && let Some(to) = here.first() && to.at != from.at {
        let free = next_free(look, &to.at, kind, &from.at).map(|s| socket(&to.at, kind, &s.name));
        let own = here.iter().find(|e| e.plugs() == Some(kind) && !e.can_give() && e.open() && from.can_give());
        let free = free.and_then(|k| here.iter().copied().find(|e| e.key() == k));
        // What is nearer to the internet feeds it, where it waits for that: a modem the WAN of a router. Else the next free port is as good as any.
        let feeds = from.lines.is_empty() && (kind == POWER || near(look, &from.at) < near(look, &to.at));
        if let Some(e) = if feeds { own.copied().or(free) } else { free.or(own.copied()) } { return join(look, all, from, e, only) }
        if here.iter().any(|e| e.port() && e.plugs() == Some(kind)) { return Err(format!("{} has no free {}", to.title(), if kind == POWER { "outlet" } else { "port" })) }
    }
    let join = |e: &End| join(look, all, from, e, only);
    let fit: Vec<&End> = here.iter().copied().filter(|e| join(e).is_ok()).collect();
    let open: Vec<&End> = fit.iter().copied().filter(|e| e.open()).collect();
    let name = here.first().map_or("it", |e| e.title());
    let list = view == View::List;
    match open.as_slice() {
        [one] => join(one),
        [first, ..] if open.iter().all(|e| !e.gives && e.is_button()) => join(first),
        [] if !fit.is_empty() => Err(format!("What fits on {name} is taken. {}", if list { "Drop it on that connection itself to put this one in its place" } else { "Let go on its dot to put this one in its place" })),
        [] => Err(match here.iter().map(|e| join(e)).find_map(Result::err) { Some(why) if here.len() == 1 => why, _ => format!("Nothing on {name} {} {}", if from.gives { "takes" } else { "gives" }, from.shown()) }),
        many => Err(format!("{} places on {name} fit. {}", many.len(), if list { "Drop it on the one you want" } else { "Let go on the dot you want" })),
    }
}

/// What to do instead of a connection that was refused: in words, and what a button can do about it at once.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Way { pub text: String, pub hand: Option<(String, Hand)> }
/// `from`: the end somebody began with. `to`: the end it was let go on, or none. `card`: the box that is on.
pub fn way_out(all: &[End], from: &End, to: Option<&End>, card: i64) -> Way {
    // Between buttons, lights and scenes the reason says it already.
    if from.is_button() || from.steps || from.plugs().is_some() || from.card() == card { return Way::default() }
    let good = |a: &End, b: &End| a.open() && b.open() && fits(a, b, None).is_ok();
    let here: Vec<&End> = all.iter().filter(|e| e.card() == card && good(from, e)).collect();
    let hand = if let [one] = here[..] { Some((format!("Use {} instead", one.shown()), Hand::Join(from.key(), one.key()))) } else { None };
    if let Some(e) = to.and_then(|to| all.iter().find(|e| e.card() == from.card() && e.key() != from.key() && good(e, to))) { return Way { text: format!("Use {} on {}.", e.shown(), e.title()), hand } }
    let mut free: Vec<&End> = all.iter().filter(|e| good(from, e)).collect();
    // Its own room first: that is where a cable mostly goes.
    free.sort_by_key(|e| (e.card() != card, e.room != from.room));
    let near = |e: &End| if e.place == Place::Device && e.room != from.room { format!("{} ({}), {}", e.title(), e.room, e.shown()) } else { e.label() };
    Way { text: if free.is_empty() { String::new() } else { format!("It fits: {}.", free.iter().take(3).map(|e| near(e)).collect::<Vec<_>>().join("; ")) }, hand }
}

/// On and Off of a light, Off and Toggle of a scene: a button mostly does the first thing, so these come after the others.
pub fn seldom(e: &End) -> bool { !e.gives && e.is_button() && e.name != if e.place == Place::Scene { "On" } else { "Toggle" } }

/// What a hand did, by the numbers of the ends ([`End::key`]): they stay the same when the plan is read again.
#[derive(Debug, Clone, PartialEq)]
pub enum Hand {
    Join(i64, i64),
    /// Let go on a box, on none of its ends: the end, and the box.
    Onto(i64, i64),
    /// The line between these two goes.
    Cut(i64, i64),
    /// Every line of this end goes.
    Clear(i64),
    /// This line is another kind of cable: which of those it can be.
    Kind(i64, i64, usize),
    /// The line between these two goes to a port or an outlet that is not there any more: it gets the next free one of the same gear.
    Next(i64, i64),
    /// Something that waits goes into this port or outlet: the device, and whether it is about "NETWORK" or "POWER".
    Plug(i64, String, String),
    /// The same on a whole piece of gear: its next free one.
    PlugOnto(String, String, String),
    /// What is written on this port or outlet (`true`), or at the other end of its cable.
    Label(i64, bool, String),
    /// The line for the installers on the cable in this port.
    Note(i64, String),
    /// How many "ports" or "outlets" it has, or their names.
    Count(String, &'static str, Value),
    Poe(String, Value),
    /// The numbers that were a guess are right. None: all of them.
    Sure(Option<(String, String)>),
    /// Everything that waits is plugged in where it goes best. With a device and a kind: only that one.
    Fill(Option<(String, String)>),
}

/// The ports or outlets of a device as a plan writes them: a number, or their names, or both.
pub fn counted(g: &net::Gear, kind: &str) -> Value {
    let mut all: Vec<&str> = g.sockets.iter().filter(|s| s.kind == kind).map(|s| s.write.as_str()).collect();
    // A port of a patch panel is there twice: where it comes in, and where it goes out.
    all.dedup();
    let n = all.iter().enumerate().take_while(|(i, w)| **w == (i + 1).to_string()).count();
    // One port that has no name of its own is a number too.
    if n == all.len() || all.iter().all(|w| w.is_empty()) { return json!(all.len()) }
    let mut v: Vec<Value> = if n > 0 { vec![json!(n)] } else { vec![] };
    v.extend(all[n..].iter().map(|w| json!(w)));
    Value::Array(v)
}

/// Everything the plan says about lines, once for each time it is read. The map and the list show the same one.
pub struct Model {
    pub ends: Vec<End>,
    /// The end behind every number.
    by: HashMap<i64, usize>,
    /// For each line of the plan: where it begins and where it stops.
    pub line: Vec<(usize, usize)>,
    /// Whether something in the plan could be joined to this end.
    pub mate: Vec<bool>,
    /// The kinds of signal there are, and how many lines of each.
    pub count: BTreeMap<Class, usize>,
    /// How many boxes have a line, or wait for one.
    pub boxes: usize,
}
impl Model {
    pub fn new(look: &Look) -> Model {
        let ends = ends(look);
        let mut line = vec![(0, 0); look.joined.len()];
        for (i, e) in ends.iter().enumerate() { for l in &e.lines { if let Some(x) = line.get_mut(*l) { if e.gives { x.0 = i } else { x.1 = i } } } }
        // Where every kind is given and taken: the first two boxes are enough to know whether there is another one.
        let mut have: HashMap<(bool, &str), Vec<&str>> = HashMap::new();
        for e in ends.iter().filter(|e| !e.steps) { for k in &e.kinds { let v = have.entry((e.gives, k)).or_default(); if v.len() < 2 && !v.contains(&e.at.as_str()) { v.push(&e.at) } } }
        let with = |e: &End, k: &str| have.get(&(!e.gives, k)).is_some_and(|v| k == BUTTON || v.iter().any(|at| *at != e.at));
        let mate: Vec<bool> = ends.iter().map(|e| e.plugs().is_some() || !e.steps && e.kinds.iter().any(|k| with(e, k))).collect();
        let mut count: BTreeMap<Class, usize> = BTreeMap::new();
        for j in &look.joined { *count.entry(signal(&j.kind)).or_default() += 1 }
        for (e, _) in ends.iter().zip(&mate).filter(|(e, m)| **m && e.open()) { for k in e.kinds.iter().filter(|k| signal(k).plugged() || with(e, k)) { count.entry(signal(k)).or_default(); } }
        // The free ports of a house say nothing about how much there is to see on the map.
        let boxes = ends.iter().zip(&mate).filter(|(e, m)| !e.lines.is_empty() || **m && e.plugs().is_none()).map(|(e, _)| e.card()).collect::<HashSet<_>>().len();
        Model { by: ends.iter().enumerate().map(|(i, e)| (e.key(), i)).collect(), ends, line, mate, count, boxes }
    }
    /// The plug of a device that waits for a port or an outlet. Not every device has one in the plan: a lamp gets it when somebody plugs it in.
    pub fn plug(&self, look: &Look, full: &str, kind: &str) -> End {
        let mine = |e: &&End| e.at == full && e.kinds.iter().any(|k| k == kind) && !e.gives;
        if let Some(e) = self.ends.iter().filter(mine).find(|e| e.lines.is_empty()).or_else(|| self.ends.iter().find(mine)) { return e.clone() }
        let (room, title) = look.parts(full);
        End { at: full.into(), room: room.into(), title: title.into(), name: if kind == POWER { "Power cord" } else { "Network port" }.into(), kinds: vec![kind.into()], one: true, free: true, ..Default::default() }
    }
    /// What goes to this gear when somebody plugs this device in there. One that is on a patch panel already lacks only its patch cord: then it is that port of the panel.
    fn goes_in(&self, look: &Look, full: &str, kind: &str, gear: &str) -> End {
        let cord = look.ports.waiting.iter().find(|w| w.full == full && w.kind == kind && !w.panel.is_empty()).filter(|_| !panel(look, gear)).and_then(|w| w.panel.rsplit_once(':'));
        cord.and_then(|(at, port)| self.ends.iter().find(|e| e.at == at && e.write == port && !e.gives)).cloned().unwrap_or_else(|| self.plug(look, full, kind))
    }
    /// The two ends of this cable of the plan, when one of them names a port or an outlet that its gear does not have: that one, and the other.
    pub fn adrift<'a>(&'a self, look: &Look, cable: usize) -> Option<(&'a End, &'a End)> {
        let n = look.joined.iter().position(|j| j.cable == Some(cable) && signal(&j.kind).plugged())?;
        let (a, b) = self.line.get(n).map(|(a, b)| (&self.ends[*a], &self.ends[*b]))?;
        let gone = |e: &End| { let k = e.plugs(); e.name != "Power cord" && look.ports.find(e.key()).is_none() && look.ports.gear.iter().any(|g| g.full == e.at && g.sockets.iter().any(|s| Some(s.kind.as_str()) == k)) };
        if gone(a) { Some((a, b)) } else if gone(b) { Some((b, a)) } else { None }
    }
    /// Plug this into that port: with the cable it has, when it has one.
    fn put(&self, look: &Look, what: &End, to: &End, only: Option<Class>) -> Result<Step, String> {
        if what.plugs() == Some(POWER) && to.plugs() == Some(POWER) && panel(look, &what.at) { return Err(format!("{} needs no power", what.title())) }
        let to = side(look, &self.ends, to, what);
        if let [n] = what.lines[..] && what.plugs() == to.plugs() && let Some(s) = swap(look, &self.ends, n, None, what, to, only) { return s }
        join(look, &self.ends, what, to, only)
    }
    pub fn end(&self, key: i64) -> Option<&End> { self.by.get(&key).map(|i| &self.ends[*i]) }
    /// The line between two ends: which of the plan's.
    pub fn wire(&self, a: i64, b: i64) -> Option<usize> { let (a, b) = (self.by.get(&a)?, self.by.get(&b)?); self.line.iter().position(|l| l == &(*a, *b)) }
    /// The ends at the other side of its lines.
    pub fn others<'a>(&'a self, e: &'a End) -> impl Iterator<Item = &'a End> + 'a { e.lines.iter().filter_map(|l| self.line.get(*l)).map(move |(a, b)| &self.ends[if e.gives { *b } else { *a }]) }
    /// "goes to TV, HDMI 1", or nothing when it is free.
    pub fn goes(&self, e: &End) -> Option<String> {
        let other: Vec<String> = self.others(e).map(End::label).collect();
        (!other.is_empty()).then(|| format!("{} {}", if e.gives { "goes to" } else { "comes from" }, other.join(" and ")))
    }
    /// What an end without a line says of itself. "Free" is one that [`Model::waits`]: so many are counted beside its device.
    pub fn idle(&self, i: usize) -> &'static str {
        let e = &self.ends[i];
        if e.steps { "Runs its own steps, see Keypads" } else if e.plugs().is_some() { if e.port() { "Free" } else { "Not plugged in" } } else if self.waits(i) { "Free" } else if !self.mate[i] { "Nothing fits yet" } else { "Not used" }
    }
    /// The port or outlet this is, or that the cable of this plug goes to. None: it has to do with neither.
    pub fn port(&self, key: i64) -> Option<i64> { let e = self.end(key).filter(|e| e.plugs().is_some())?; if e.port() { Some(key) } else { self.others(e).find(|o| o.port()).map(End::key) } }
    pub fn place(&self, key: i64) -> Option<usize> { self.by.get(&key).copied() }
    /// Whether somebody would still join this one: nothing is on it, something in the plan fits it, and it is not one of those a button seldom goes to.
    pub fn waits(&self, i: usize) -> bool { self.ends.get(i).is_some_and(|e| e.plugs().is_none() && e.free && self.mate[i] && !seldom(e)) }
    /// What a hand did, as a change of the plan. None: what it was about is gone, or there is nothing to do.
    /// `only`: lines of this kind of signal. `view`: where it was done, for the words of a refusal.
    pub fn step(&self, look: &Look, h: Hand, only: Option<Class>, view: View) -> Option<Result<Step, String>> {
        let shows = match &h { Hand::Cut(_, k) | Hand::Clear(k) | Hand::Label(k, ..) | Hand::Note(k, _) => self.end(*k).map(|e| (e.card(), *k)), _ => None };
        self.does(look, h, only, view).map(|r| r.map(|s| Step { at: s.at.or(shows), ..s }.steady(look)))
    }
    fn does(&self, look: &Look, h: Hand, only: Option<Class>, view: View) -> Option<Result<Step, String>> {
        match h {
            Hand::Join(a, b) => self.end(a).zip(self.end(b)).map(|(a, b)| join(look, &self.ends, a, b, only)),
            Hand::Onto(k, on) => self.end(k).map(|from| {
                if from.plugs().is_some() && from.card() == on { return Err(itself(from)) }
                // An outlet on a whole device: that is its power cord, also when the plan has not said yet that it has one.
                if from.plugs() == Some(POWER) && from.gives && from.lines.is_empty() && from.card() != on && let Some(d) = look.devices().find(|d| card(&d.full, Place::Device) == on) { return self.put(look, &self.plug(look, &d.full, POWER), from, only) }
                onto(look, &self.ends, from, on, only, view)
            }),
            Hand::Cut(a, b) => self.wire(a, b).map(|n| cut(look, n)),
            Hand::Next(a, b) => {
                let n = self.wire(a, b)?;
                let (gone, far) = self.adrift(look, look.joined[n].cable?)?;
                let kind = gone.plugs()?;
                match next_free(look, &gone.at, kind, &far.at).and_then(|s| self.end(socket(&gone.at, kind, &s.name))) {
                    Some(to) => swap(look, &self.ends, n, None, far, side(look, &self.ends, to, far), only),
                    None => Some(Err(format!("{} has no free {}", gone.title(), if kind == POWER { "outlet" } else { "port" }))),
                }
            }
            Hand::Clear(k) => self.end(k).and_then(|e| clear(look, e)),
            Hand::Plug(k, full, kind) => self.end(k).map(|to| self.put(look, &self.goes_in(look, &full, &kind, &to.at), to, only)),
            Hand::PlugOnto(gear, full, kind) => {
                // A router waits for its WAN and a switch for its uplink: then it is the other way round, and the port is one of the gear all the same.
                let from = self.goes_in(look, &full, &kind, &gear);
                Some(if full == gear { Err(itself(&from)) } else { match next_free(look, &gear, &kind, &full).and_then(|s| self.end(socket(&gear, &kind, &s.name))) {
                    Some(to) => self.put(look, &from, to, only),
                    None => { let g = look.ports.gear.iter().find(|g| g.full == gear)?; let (some, word) = if kind == POWER { (g.outlets, "outlet") } else { (g.ports, "port") }; Err(if some == 0 { format!("{} has no {word}s", g.name) } else { format!("{} has no free {word} for {}", g.name, called(&from.room, from.title())) }) }
                } })
            }
            Hand::Label(k, here, text) => {
                let e = self.end(k)?;
                let (g, s) = look.ports.find(k)?;
                let title = format!("label of {} of {}", small(&s.name), g.name);
                Some(Ok(Step { puts: vec![match s.cable { Some(i) => Put::Label(i, here == s.from, text), None => Put::Spare(e.at.clone(), e.write.clone(), s.kind == POWER, text) }], title: if here { title } else { format!("label at {}", called(&s.to.room, &s.to.name)) }, ..Default::default() }))
            }
            Hand::Note(k, text) => { let (g, s) = look.ports.find(k)?; Some(Ok(Step { title: format!("note on {} of {}", small(&s.name), g.name), puts: vec![Put::Note(s.cable?, text)], ..Default::default() })) }
            Hand::Count(full, what, v) => Some(Ok(Step { title: format!("{what} of {}", look.parts(&full).1), puts: vec![Put::Count(full, what, v)], ..Default::default() })),
            Hand::Poe(full, v) => Some(Ok(Step { title: format!("power over the network cable of {}", look.parts(&full).1), puts: vec![Put::Poe(full, v)], ..Default::default() })),
            Hand::Sure(who) => {
                let mut puts = vec![];
                for g in look.ports.gear.iter().filter(|g| who.as_ref().is_none_or(|w| w.0 == g.full)) {
                    let about = |kind: &str| who.as_ref().is_none_or(|w| w.1 == kind);
                    if g.guess_ports && about(NETWORK) { puts.push(Put::Count(g.full.clone(), "ports", counted(g, NETWORK))) }
                    if g.guess_outlets && about(POWER) { puts.push(Put::Count(g.full.clone(), "outlets", counted(g, POWER))) }
                    if g.guess_poe && about(NETWORK) && !g.gives_poe.is_empty() { puts.push(Put::Poe(g.full.clone(), json!(g.gives_poe == "yes"))) }
                }
                Some(Ok(Step { title: who.map_or("the numbers that were a guess".into(), |w| format!("{} of {}", if w.1 == POWER { "outlets" } else { "ports" }, look.parts(&w.0).1)), puts, ..Default::default() }))
            }
            Hand::Fill(one) => {
                let mut now = look.ports.clone();
                let mut title = "filling the ports".to_string();
                if let Some((full, kind)) = one {
                    title = format!("{} where it goes best", look.said(&full));
                    now.waiting.retain(|w| w.full == full && w.kind == kind);
                    // What one would not miss there is plugged in as well, when somebody asks for it.
                    for w in &mut now.waiting { w.rest = false }
                }
                Some(Ok(Step { title, puts: vec![Put::Fill(None, now)], ..Default::default() }))
            }
            Hand::Kind(a, b, i) => self.wire(a, b).and_then(|n| Some(recable(look, &self.ends, n, cables(look, &self.ends, n).get(i)?))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(at: &str, name: &str, gives: bool, kinds: &[&str]) -> End { End { at: at.into(), room: at.split_once('/').unwrap().0.into(), title: at.split_once('/').unwrap().1.into(), name: name.into(), gives, kinds: kinds.iter().map(|k| k.to_string()).collect(), one: !gives, free: true, ..Default::default() } }

    #[test]
    fn what_fits_and_why_not() {
        let (out, inp) = (end("Den/Player", "Sound Out", true, &["DIGITAL_OPTICAL", "STEREO"]), end("Den/Receiver", "Music In", false, &["STEREO", "DIGITAL_COAX"]));
        assert_eq!(fits(&out, &inp, None).unwrap(), "STEREO");
        assert_eq!(fits(&inp, &out, None).unwrap(), "STEREO", "whichever the hand began with");
        assert_eq!(fits(&out, &end("Den/TV", "Sound Out", true, &["STEREO"]), None).unwrap_err(), "Both are outputs. An output goes to an input");
        assert_eq!(fits(&out, &end("Den/TV", "HDMI 1", false, &["HDMI"]), None).unwrap_err(), "Player, Sound Out gives Digital audio, optical or Stereo audio; TV, HDMI 1 takes HDMI");
        assert!(fits(&out, &inp, Some(Class::VIDEO)).unwrap_err().contains("Audio"));
        // A button only goes to a light or a scene, and nothing else goes there.
        let (key, light) = (End { button: Some(0), one: true, ..end("Den/Keypad", "Cans", true, &[BUTTON]) }, End { one: false, ..end("Den/Cans", "Toggle", false, &[BUTTON]) });
        assert_eq!(fits(&key, &light, None).unwrap(), BUTTON);
        assert_eq!(fits(&key, &inp, None).unwrap_err(), "A button goes to a light or a scene. Receiver, Music In is neither");
        assert_eq!(fits(&out, &light, None).unwrap_err(), "Only a button of a keypad switches Cans");
        let (mut a, mut b) = (out.clone(), inp.clone());
        (a.lines, b.lines) = (vec![3], vec![3]);
        assert_eq!(fits(&a, &b, None).unwrap_err(), "These two are already connected");
        // Not from a device into itself. A keypad that is a dimmer too may switch its own light.
        assert_eq!(fits(&end("Den/Receiver", "Zone 2", true, &["STEREO"]), &inp, None).unwrap_err(), "Both are on Receiver. A cable goes from one device to another");
        assert_eq!(fits(&End { at: "Den/Cans".into(), title: "Cans".into(), ..key.clone() }, &light, None).unwrap(), BUTTON);
    }

    #[test]
    fn cables_come_and_go() {
        let mut p = json!({ "house": "H", "cables": [{ "from": "A", "to": "B" }, { "from": "C", "to": "D" }, { "from": "E", "to": "F" }] });
        // The old ones go by their places as they were, whatever the order they are named in, and a new one comes last.
        assert!(change(&mut p, &[Put::Uncable(0), Put::Cable(None, "Den/Player:HDMI Out".into(), "Den/TV:HDMI 2".into(), "HDMI".into()), Put::Uncable(2)]));
        assert_eq!(p["cables"], json!([{ "from": "C", "to": "D" }, { "from": "Den/Player:HDMI Out", "to": "Den/TV:HDMI 2", "kind": "HDMI" }]));
        // One that takes the place of another stands where that one stood: the cables after it find the same ends free.
        assert!(change(&mut p, &[Put::Cable(Some(0), "X:Out".into(), "D:In".into(), "STEREO".into())]));
        assert_eq!(p["cables"], json!([{ "from": "X:Out", "to": "D:In", "kind": "STEREO" }, { "from": "Den/Player:HDMI Out", "to": "Den/TV:HDMI 2", "kind": "HDMI" }]));
        assert!(!change(&mut p, &[Put::Uncable(7)]), "a cable that is not there");
        assert!(change(&mut p, &[Put::Uncable(1), Put::Uncable(0)]) && p.get("cables").is_none(), "{p}");
        assert!(change(&mut p, &[Put::Cable(Some(4), "A:1".into(), "B".into(), String::new())]), "its place is gone: it is one more");
        assert_eq!(p, json!({ "house": "H", "cables": [{ "from": "A:1", "to": "B" }] }));
    }

    #[test]
    fn what_a_room_uses_is_set_and_cleared() {
        let mut p = json!({ "rooms": { "den": { "watch": "TV" } } });
        assert!(change(&mut p, &[Put::Use("Den".into(), "listen".into(), Some("Den/Receiver:Zone 2".into()))]));
        assert_eq!(p["rooms"], json!({ "den": { "watch": "TV", "listen": "Den/Receiver:Zone 2" } }), "the room as the plan writes it");
        assert!(change(&mut p, &[Put::Use("Kitchen".into(), "watch".into(), Some("Kitchen/TV:Room Selection".into()))]) && p["rooms"]["Kitchen"]["watch"] == "Kitchen/TV:Room Selection");
        assert!(!change(&mut p, &[Put::Use("Hall".into(), "watch".into(), None)]) && p["rooms"].get("Hall").is_none());
        for (room, word) in [("Den", "watch"), ("Den", "listen"), ("Kitchen", "watch")] { assert!(change(&mut p, &[Put::Use(room.into(), word.into(), None)])) }
        assert_eq!(p, json!({}), "nothing is left behind");
    }

    #[test]
    fn a_line_in_a_sentence() {
        let j = |from: &str, to: &str, room: bool, kind: &str| Joined { from: from.into(), to: to.into(), room, kind: kind.into(), scene: to.starts_with("Scene "), ..Default::default() };
        let line = |j: &Joined| line(&Look::default(), j);
        assert_eq!(line(&j("Den/Player", "Den/Receiver", false, "HDMI")), "the connection from Player to Receiver");
        assert_eq!(line(&j("Rack/Player", "Den/Receiver", false, "HDMI")), "the connection from Rack Player to Den Receiver");
        assert_eq!(line(&j("Den/TV", "Den", true, "VIDEO_SELECTION")), "the connection from TV to Den");
        assert_eq!(line(&j("Den/Keypad", "Scene Movie", false, BUTTON)), "the connection from Den Keypad to Scene Movie");
    }
}
