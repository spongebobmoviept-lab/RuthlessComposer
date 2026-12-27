//! What the ops of the area `plan` answer.
use area::Value;
use serde::Deserialize;
use std::collections::BTreeMap;
/// Ports and outlets, by the types of the engine.
pub use crate::net;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Plans { pub plans: Vec<Row>, pub example: String, pub folder: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Row { pub name: String, /** The house it became, or was made from, and the controller that holds it. */ pub project: Option<String>, pub controller: Option<String>, /** Made from the house on that controller. */ pub made: bool, pub changed: i64, pub devices: Option<usize>, pub rooms: Option<usize> }

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Opened { pub plan: Value, pub text: String, /** When it was put on a controller. */ pub loaded: Option<Loaded>, /** Its proposal is kept beside it. */ pub from: bool }
/// The last time a plan was loaded from here.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Loaded { /** "Dec 23, 16:10". */ pub when: String, pub project: String, /** The controller it was put on, by its own number: two houses can have one name. */ pub controller: Option<String>, /** The plan is still the one that was sent. */ pub same: bool, /** It was made from the house on the controller, never loaded. */ pub made: bool, /** So many scripts of that house are not in the plan. */ pub scripts: usize, /** What its drivers got and did not get then, as the answer of the load says it. */ pub properties: Value, pub settings_refused: Value, pub not_put_on_the_controller: Value }

/// The plan and the house that is connected, held side by side.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Differences { /** The plan can be compared. */ pub ok: bool, pub problems: Vec<String>, pub rows: Vec<Diff>, pub house: Holds }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Holds { pub name: String }
/// One difference: what the two say, the calls that bring the plan's side into the house, and whether the house's side can go into the plan.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Diff {
    pub id: String, pub kind: String, pub name: String, pub plan: String, pub house: String, pub send: Vec<Ask>, /** Why it cannot be sent. */ pub send_note: String, /** It can go once another one has gone. */ pub send_waits: bool,
    pub takes: bool, pub take_waits: bool, pub take_note: String, /** The room or device in the project. */ pub item: Option<String>,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Ask { pub area: String, pub op: String, pub args: Value }

/// Where the house is: what the plan leaves open, and who knows it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Place { pub plan: Value, /** What the connected project says. */ pub house: Option<Value>, pub fill: Vec<Fill>, pub missing: Vec<String>, /** Tabs of the project's Information that have words on them. */ pub information: Vec<String> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Fill { pub key: String, pub what: String, pub value: Value, pub from: String }
/// The drawings, racks and labels that ride in the connected project, beside those of the plan.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Rides { /** The project carries some. */ pub found: bool, /** They are of this plan. */ pub own: bool, pub same: bool, pub differs: Vec<String>, /** "system" or "here": which was changed last. */ pub newer: Option<String>, /** The plan has some. */ pub has: bool }

/// A plan as a person reads it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Look {
    pub house: String, pub city: String, /** What nobody said about where the house is. */ pub placeless: Vec<String>, pub ok: bool, pub problems: Vec<Problem>, /** Devices that have no driver yet: the project goes without them. */ pub waiting: Vec<String>, /** Fields of its entries that nobody knows, and that do nothing. */ pub not_known: Vec<String>, pub guessed: Vec<String>, /** What a person still does once it is on the controller. */ pub todo: Vec<Todo>, pub counts: BTreeMap<String, usize>,
    pub floors: Vec<Floor>, pub joined: Vec<Joined>, pub modules: Vec<Module>, pub scenes: Vec<Scene>, pub keypads: Vec<Keypad>, pub variables: Vec<Variable>, pub schedules: Vec<Script>, pub scripts: Vec<Script>, /** Timers, macros, messages and so on. */ pub agents: Vec<Held>, /** The floor plans, and the folder they are kept in. */ pub blueprints: Vec<Sheet>, pub drawings: String, /** What stands where in a rack, for those who draw it. */ pub racks: Vec<Rack>, /** The network and power gear, with what is plugged into it. */ pub ports: net::Ports, pub notes: String,
}
/// Finds a port or an outlet by its number, see `wires::socket`.
pub trait Find { fn find(&self, key: i64) -> Option<(&net::Gear, &net::Socket)>; }
impl Find for net::Ports { fn find(&self, key: i64) -> Option<(&net::Gear, &net::Socket)> { self.gear.iter().find_map(|g| Some((g, g.sockets.iter().find(|s| crate::wires::socket(&g.full, &s.kind, &s.name) == key)?))) } }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Todo { pub kind: String, pub what: String, pub with: Vec<String> }
impl Look {
    pub fn devices(&self) -> impl Iterator<Item = &Device> { self.floors.iter().flat_map(|f| &f.rooms).flat_map(|r| &r.devices) }
    pub fn device(&self, full: &str) -> Option<&Device> { self.devices().find(|d| d.full == full) }
    /// The room of a device and its own name.
    pub fn parts<'a>(&'a self, full: &'a str) -> (&'a str, &'a str) { self.device(full).filter(|d| !d.room.is_empty()).map_or_else(|| full.split_once('/').unwrap_or(("", full)), |d| (&d.room, &d.name)) }
    /// "Kitchen Cans" for "Kitchen/Cans", see [`called`].
    pub fn said(&self, full: &str) -> String { match self.parts(full) { ("", n) => n.into(), (r, n) => called(r, n) } }
    pub fn count(&self, k: &str) -> usize { self.counts.get(k).copied().unwrap_or(0) }
    /// Some of its devices are made up, and only pretend to be there.
    pub fn pretends(&self) -> bool { self.devices().any(|d| d.driver.starts_with("pretend_")) }
    /// "3 floors, 13 rooms, 39 devices".
    pub fn size(&self) -> String {
        let all = [("floors", "floor"), ("rooms", "room"), ("devices", "device"), ("keypads", "keypad"), ("scenes", "scene")];
        let mut v: Vec<String> = all.iter().map(|(k, w)| (self.count(k), *w)).filter(|x| x.0 > 0).map(|(n, w)| many(n, w)).collect();
        let runs = self.count("schedules") + self.count("scripts");
        if runs > 0 { v.push(many(runs, "script")) }
        let held: usize = self.agents.iter().map(|g| g.rows.len()).sum();
        if held > 0 { v.push(format!("{held} agent settings")) }
        v.join(", ")
    }
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Problem { pub text: String, pub devices: Vec<String>, pub driver: Option<String>, pub choose: bool, pub after: bool, /** Control4's own driver files that are not on this computer: a controller has them. */ pub parts: Vec<String>, /** A line of a script that needs something the plan does not have. */ pub line: Option<Lost> }
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Lost { /** What is missing. */ pub name: String, /** Where the line is in the plan. */ pub at: String, /** It is what starts the script. */ pub starts: bool, /** There are lines inside it. */ pub more: bool, /** The keypad whose button runs it. */ pub keypad: String }
impl Lost {
    /// The script or schedule it is in: "/scripts/2".
    pub fn whole(&self) -> String { self.at.split('/').take(3).collect::<Vec<_>>().join("/") }
    /// Which button of the keypad, counted from 0.
    pub fn button(&self) -> Option<usize> { self.at.split('/').nth(3)?.parse().ok() }
    pub fn asked(&self) -> c4_area_plan::names::Lost { c4_area_plan::names::Lost { name: self.name.clone(), at: self.at.clone(), starts: self.starts } }
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Floor { pub name: String, pub rooms: Vec<Room> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Room { pub name: String, pub uses: Vec<Use>, pub devices: Vec<Device>, pub missing: bool, /** What it can watch and listen to: a line to each. */ pub ends: Vec<End> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Use { pub what: String, pub device: String, pub connection: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Device {
    pub name: String, /** Its room, by its own name: a room and a device may have a slash in theirs. */ pub room: String, pub full: String, pub key: String, pub driver: String, /** The file of its driver is not on this computer. */ pub gone: bool, /** It needs none: speakers, an access point. */ pub plain: bool, /** What it is, as the plan says. */ pub kind: String, /** It feeds lights and is none itself. */ pub module: bool, pub what: String, pub maker: String, pub model: String, pub icon: String, pub address: String, pub watts: Value,
    pub settings: Vec<Setting>, pub wrong: Vec<String>, /** How it goes into a rack. None: it hangs on a wall or stands in a room. */ pub rack: Option<c4_area_plan::racks::Fit>, /** Where a line can begin or stop on it. */ pub ends: Vec<End>, /** What it is in the network: "switch", "router", "power". */ pub role: String, /** What it is plugged into, in words. */ pub plugged: Plugged,
}
impl Device { /** "Kitchen Cans". */ pub fn said(&self) -> String { if self.room.is_empty() { said(&self.full) } else { called(&self.room, &self.name) } } }
/// "Port 8 of Switch, through Patch Panel 12" and "Outlet 3 of WattBox". Empty: nothing.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Plugged { pub network: String, pub power: String }
/// One end that a person would join: an input or output for a cable, what a room uses, a button of a keypad. See `wires.rs`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct End { pub name: String, /** A line begins here. */ pub gives: bool, pub kinds: Vec<String>, /** Nothing is joined to it yet. */ pub free: bool, /** It holds one line. */ pub one: bool, /** Which button of a keypad, counted from 0. */ pub button: Option<usize>, /** A button that runs steps of its own: no line goes to it. */ pub steps: bool, /** What goes behind the colon in the plan. */ pub write: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Setting { pub name: String, pub value: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Joined {
    pub from: String, pub out: String, pub to: String, pub into: String, pub kind: String, pub room: bool,
    /// What it is in the plan: which of its cables; else what a room uses (`to` the room, `into` the word); else a button (the keypad as the plan calls it, and which one, counted from 0).
    pub cable: Option<usize>, pub keypad: String, pub button: Option<usize>, /** `to` is a scene. */ pub scene: bool,
    /// A cable that leaves open which ends it takes: what to write into it so that it stays on the ones it has now.
    pub named: Option<Value>,
    /// The plan does not say it: it comes with what the room uses under this word.
    pub follows: String,
    /// Of a network or power cable: what is written where it begins and where it stops.
    pub labels: Vec<String>, pub note: String,
    /// What is on each of its two ends, through any patch panel: seen from `from`, and from `to`.
    pub says: Vec<String>,
}
/// A floor plan, and what is where on it. A place is a part of the page, from the upper left corner.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Sheet { pub name: String, pub file: String, pub path: String, /** Its file is on this computer. */ pub here: bool, pub page: usize, pub turn: i64, pub rooms: Vec<Mark>, pub pins: Vec<Pin>, /** Names on it that are no device of the plan. */ pub gone: Vec<String> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Mark { pub name: String, /** Left, top, right, bottom. */ pub area: [f64; 4], pub known: bool }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Pin { pub full: String, /** One for every lamp of a group. */ pub at: Vec<[f64; 2]>, /** Where the dimmer of a light sits in the wall. */ pub switch: Vec<[f64; 2]>, /** Nobody has looked at it yet. */ pub guess: bool, /** Its name in the plan. */ pub key: String }

/// A rack. Its spaces are counted from the bottom.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Rack { pub name: String, pub room: String, pub spaces: i64, /** Free spaces at the front. */ pub free: i64, pub gear: Vec<Gear> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Gear {
    /** The lowest space it takes. */ pub at: i64, pub size: i64, /** Nobody said how high it is. */ pub guess: bool, pub back: bool, /** How it is drawn. */ pub kind: String, /** What it is when it is no device: a shelf, a plate. */ pub part: String,
    pub name: String, /** The name somebody gave it. */ pub own: String, pub full: String, /** What the plan calls it. */ pub key: String, /** The plan has no such device any more. */ pub gone: bool, /** What stands on a shelf. */ pub holds: Vec<Kept>, /** What is in its way. */ pub clash: String,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Kept { pub name: String, /** Empty: it is no device of the plan. */ pub full: String }

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Scene { pub name: String, pub seconds: Value, pub then: Option<String>, pub lights: Vec<Level> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Level { pub light: String, /** The way the scene writes it. */ pub key: String, pub to: Value }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Keypad { pub name: String, pub room: String, pub full: String, /** What the plan calls it. */ pub key: String, pub keys: Vec<Key>, /** How many are taken. */ pub places: i64 }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Key { pub name: String, /** What stands on it, when that is not its name: "upper line | lower line". */ pub engraving: String, pub size: i64, pub does: String, /** `toggle`, `scene off`, ... as in the plan; `do`: steps of its own. */ pub how: String, /** The light or the scene. */ pub what: String, /** Every light it reaches, also through a scene. */ pub lights: Vec<String>, pub lines: Vec<Line>, pub when: String, pub on: String, pub off: String, /** What the customer reads. */ pub says: Vec<Says>, /** The same as somebody wrote it; empty when the program found the words. */ pub words: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Says { pub is: String, pub text: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Line { pub depth: usize, pub icon: String, pub text: String, /** Where its step stands in the plan. Empty: it is only told. */ pub at: String }
/// What a device or a room can do in a script, in the words of a plan.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Can { pub events: Vec<String>, pub commands: Vec<String>, /** Commands that need a value. */ pub needs: Vec<String>, /** What each of those asks for, by the name of the command. */ pub fields: BTreeMap<String, Vec<Value>>, pub conditions: Vec<String> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Variable { pub name: String, pub kind: String, pub value: String, pub note: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Script { pub name: String, pub note: String, pub icon: String, pub when: String, /** Of a schedule: "06:45" or "sunset", and the minutes after it. */ pub at: String, pub minutes: i64, pub lines: Vec<Line> }

/// One kind of thing that agents hold: the timers, the macros.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Held { /** What the plan calls it. */ pub part: String, pub title: String, pub about: String, pub icon: String, pub rows: Vec<Entry> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Entry { pub name: String, pub what: String, pub lines: Vec<Line> }

/// A module that lights hang on: its outputs that are still free, and the drivers a light on it is made with.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Module { pub full: String, pub free: Vec<usize>, pub fits: Vec<String> }

/// How far putting it on the controller is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Load { pub id: u64, pub state: String, pub house: String, pub stage: String, pub done: f32, pub total: f32, pub result: Value, pub error: Option<String> }

/// The AI on this computer that writes a plan.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Ai {
    pub program: Option<String>, pub id: u64, pub state: String, pub name: Option<String>, pub changes: bool, pub steps: Vec<Step>, pub said: String, pub error: Option<String>,
    pub seconds: f32, pub grows: u64, pub rooms: usize, pub devices: usize,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Step { pub at: f32, pub text: String }

/// A driver, from the library or from the maker's database.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Driver { pub source: String, pub file: String, pub name: String, pub manufacturer: String, pub model: String, pub version: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Found { pub drivers: Vec<Driver>, pub results: Vec<Driver> }

/// "Kitchen/Cans" as somebody says it: "Kitchen Cans", and "Garage Door" for the "Garage Door" in the garage.
pub fn said(full: &str) -> String {
    full.split_once('/').map_or_else(|| full.into(), |(r, n)| called(r, n))
}
/// The same for a room and a name: either may have a slash in it.
pub fn called(room: &str, name: &str) -> String { if name.to_lowercase().starts_with(&room.to_lowercase()) { name.into() } else { format!("{room} {name}") } }
pub fn many(n: usize, word: &str) -> String { format!("{n} {word}{}", if n == 1 { "" } else { "s" }) }

#[cfg(test)]
mod tests {
    #[test]
    fn names_as_somebody_says_them() {
        assert_eq!(["Kitchen/Cans", "Garage/Garage Door", "Hall", "Den/TV/2"].map(super::said), ["Kitchen Cans", "Garage Door", "Hall", "Den TV/2"]);
    }
}
