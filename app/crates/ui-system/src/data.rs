//! The answers of the `system` ops, and the project as tree rows. Only what the page uses is named;
//! everything else in an answer is ignored.
use area::Value;
use kit::{Held, Icon, Node, Place};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TreeReply { pub project: Option<Named>, pub tree: Vec<Branch>, pub device_types: Vec<String>, pub categories: Vec<String> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Named { pub id: i64, pub name: String, pub icon: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Branch { pub id: i64, pub device_id: i64, pub name: String, pub kind: String, pub icon: String, pub file: Option<String>, pub image: Option<String>, pub category: String, pub proxy: String, pub manufacturer: String, pub model: String, pub children: Vec<Branch> }

#[derive(Debug, Default, Clone)]
pub struct Fact { pub kind: String, pub category: String, pub proxy: String, pub room: String, pub device: i64, pub file: String, pub image: String }

impl TreeReply {
    pub fn rows(&self) -> Vec<Node> {
        // What is in a room is found with it: a search for the room shows its devices too, as the whole
        // tree of Composer does. The room stands behind `IN`, so that only the room itself counts as found.
        fn walk(b: &Branch, depth: usize, room: &str, out: &mut Vec<Node>) {
            let mut n = Node::new(b.id, depth, b.name.clone(), Icon::named(&b.icon)).also(format!("{} {} {} {} {}{IN}{room}", b.id, b.device_id, b.file.as_deref().unwrap_or(""), b.manufacturer, b.model));
            n.holds = b.kind != "device";
            out.push(n);
            let room = if b.kind == "room" { b.name.as_str() } else { room };
            for c in &b.children { walk(c, depth + 1, room, out) }
        }
        let mut out = Vec::new();
        for b in &self.tree { walk(b, 0, "", &mut out) }
        out
    }
    /// What the rows do not show but the page needs to know about each item.
    pub fn facts(&self) -> HashMap<i64, Fact> {
        fn walk(b: &Branch, room: (i64, &str), out: &mut HashMap<i64, Fact>) {
            out.insert(b.id, Fact { kind: b.kind.clone(), category: b.category.clone(), proxy: b.proxy.clone(), room: room.1.to_string(), device: b.device_id, file: b.file.clone().unwrap_or_default(), image: b.image.clone().unwrap_or_default() });
            let room = if b.kind == "room" { (b.id, b.name.as_str()) } else { room };
            for c in &b.children { walk(c, room, out) }
        }
        let mut out = HashMap::new();
        for b in &self.tree { walk(b, (0, ""), &mut out) }
        out
    }
    /// The branches to open at the start: everything above and including the rooms.
    pub fn open_to_rooms(&self) -> Vec<i64> {
        fn walk(b: &Branch, out: &mut Vec<i64>) { if b.kind != "device" { out.push(b.id); for c in &b.children { walk(c, out) } } }
        let mut out = Vec::new();
        for b in &self.tree { walk(b, &mut out) }
        out
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Item {
    pub id: i64, pub device_id: i64, pub name: String, pub kind: String, pub icon: String, pub path: Vec<Named>, pub children: Option<Vec<Named>>,
    pub info: Option<serde_json::Map<String, Value>>, pub properties: Vec<Property>, pub actions: Vec<Action>, pub room: Option<serde_json::Map<String, Value>>, pub light: Vec<Light>, pub setup: Vec<Setup>, pub presets: Vec<Preset>, pub buttons: Vec<Button>, #[serde(rename = "can_add_buttons")] pub can_add_buttons: bool, pub lua: bool, pub group: Option<Vec<Lamp>>, pub zones: Vec<ZoneRow>, #[serde(rename = "zone_types")] pub zone_types: Vec<Pick>, pub screens: Option<Vec<ScreenRow>>, pub schedule: Option<Week>, pub documentation: Option<Doc>, pub counts: Option<serde_json::Map<String, Value>>,
}
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Property { pub name: String, #[serde(rename = "type")] pub kind: String, pub value: Value, pub readonly: bool, pub hidden: bool, pub password: bool, pub has_value: bool, pub description: String, pub min: Option<f64>, pub max: Option<f64>, pub options: Vec<String>, pub choices: Vec<Choice>, pub multiselect: bool, pub shown: Option<String>, pub variable_type: String }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Choice { pub value: String, pub label: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Action { pub name: String, pub command: String, pub params: Vec<Param> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Param { pub name: String, #[serde(rename = "type")] pub kind: String, pub default: String, pub options: Vec<String>, pub choices: Vec<Choice>, pub multiselect: bool, pub variable_type: String, pub min: Option<f64>, pub max: Option<f64> }
/// What drivers printed (`lua_output` of the tools area), newest last.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Printed { pub lines: Vec<PrintedLine> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct PrintedLine { pub seq: u64, pub text: String }
/// Every variable of the house (`variables` of the tools area).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Variables { pub variables: Vec<Variable> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Variable { pub device_id: i64, pub device: String, pub room: Option<String>, pub variable_id: i64, pub name: String, #[serde(rename = "type")] pub kind: i64 }
/// One setting of a device's own page (`set_setup`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Setup { pub key: String, pub label: String, pub group: String, pub unit: String, pub help: String, pub value: Value, pub kind: String, pub min: Option<f64>, pub max: Option<f64>, pub has_value: bool, pub choices: Vec<Choice> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Preset { pub id: i64, pub name: String, pub level: i64, pub own: bool, pub binding: i64 }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Button { pub of: String, pub button: i64, pub slots: i64, pub name: String, pub engraving: Option<String>, pub engraving_plain: bool, pub engraving_takes: String, pub order_blank: Option<bool>, pub on_color: Option<String>, pub off_color: Option<String>, pub colors_locked: bool, pub led: Option<i64>, pub press: Option<i64>, pub led_choices: Vec<Pick>, pub press_choices: Vec<Pick>, pub can: Vec<String> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Pick { pub value: i64, pub label: String }
/// A light a load group works. `on`: whether it does (`group_lights`).
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Lamp { pub id: i64, pub name: String, pub room: Option<String>, #[serde(rename = "in")] pub on: bool }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct GroupLights { pub lights: Vec<Lamp> }
/// A zone of an alarm panel (`set_zone`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ZoneRow { pub zone: i64, pub name: String, #[serde(rename = "type")] pub kind: i64, pub chime: bool, pub hidden: bool, pub controllable: bool, pub pulse: bool, pub open: bool }
/// A touch screen and what an alarm partition does on it (`set_panel_screen`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScreenRow { pub id: i64, pub name: String, pub room: Option<String>, pub panel: bool, pub entry_chime: bool, pub chime: bool }
/// The schedule of a thermostat (`set_schedule`). `unit`: F or C.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Week { pub unit: String, pub entries: Vec<Entrance> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Entrance { pub day: i64, pub entry: i64, pub name: String, pub time: String, pub on: bool, pub heat: f64, pub cool: f64 }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Doc { pub file: String, pub text: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Loss { pub scenes: Vec<String>, pub names: Vec<String>, pub floors: usize, pub rooms: usize, pub devices: usize, pub connections: usize, pub automatic: usize, pub scripts: usize, pub steps: usize, pub lines_elsewhere: usize, pub used_by: Vec<UsedBy> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct UsedBy { pub name: String, pub lines: usize }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Menus { pub menus: Vec<Menu> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Menu { pub menu: String, pub icon: String, pub visible: usize, pub devices: Vec<Entry> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Entry { pub id: i64, pub name: String, pub icon: String, /** What it is, as its driver calls it: light_v2. */ pub kind: String, pub room: Option<String>, pub hidden: bool }
/// The connection points of a room (`bindings` of the connections area): what it plays through.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RoomPoints { pub points: Vec<RoomPoint> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RoomPoint { pub device_id: i64, pub binding_id: i64, pub name: String, pub class_label: String, #[serde(rename = "type")] pub sort: i64, pub provider: bool, pub internal: bool, pub mirror: bool, pub bound: Vec<RoomEnd> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RoomEnd { pub device_kind: String, pub device_id: i64, pub binding_id: i64, pub device_name: String, pub room: Option<String>, pub name: String,
    /// Of something that could be connected: what it is connected to now, and whether that would have to go.
    pub bound: Vec<RoomEnd>, pub busy: bool, /** It gives and the other end takes: an end that gives can serve several. */ pub provider: bool }
/// The three ways a button works a light or a scene, as the controller names them and in words.
const WAYS: [(&str, &str); 3] = [("Toggle", "toggle"), ("Top", "turn on (Top)"), ("Bottom", "turn off (Bottom)")];
pub use kit::pickers::fits;
impl RoomEnd {
    /// "Kitchen > Cans, turn on (Top)", "Movie, scene, toggle".
    pub fn said(&self) -> String { let (name, about) = self.parts(); match (&self.room, self.scene()) { (Some(r), None) => format!("{r} > {name}, {}", self.does()), _ => format!("{name}, {about}") } }
    /// A lighting scene is a connection of the agent that holds them: "Scene Movie Top Button Link".
    fn scene(&self) -> Option<(&str, &str)> {
        let rest = self.name.strip_prefix("Scene ").filter(|_| self.device_kind == "agent")?;
        let rest = rest.strip_suffix(" Button Link").or_else(|| rest.strip_suffix(" Link")).unwrap_or(rest);
        rest.rsplit_once(' ').filter(|(_, way)| WAYS.iter().any(|w| w.0 == *way))
    }
    /// It switches a lighting scene on and off in turn.
    pub fn toggles_scene(&self) -> bool { self.scene().is_some_and(|s| s.1 == "Toggle") }
    /// What the connection does, without the words of the controller around it.
    fn does(&self) -> String {
        let way = self.scene().map_or_else(|| self.name.strip_suffix(" Button Link").or_else(|| self.name.strip_suffix(" Link")).unwrap_or(&self.name), |s| s.1);
        WAYS.iter().find(|w| w.0 == way).map_or_else(|| way.to_string(), |w| w.1.to_string())
    }
    /// The two halves of its line in a list. What the connection does stands with the name, where there is room to read it.
    pub fn line(&self) -> (String, String) { let (name, _) = self.parts(); (format!("{name}, {}", self.does()), if self.scene().is_some() { "scene".into() } else { self.room.clone().unwrap_or_default() }) }
    /// Its own name, and what there is to say about it: where it is and what the connection does.
    pub fn parts(&self) -> (String, String) {
        if let Some((name, _)) = self.scene() { return (name.to_string(), format!("scene, {}", self.does())) }
        (self.device_name.clone(), [self.room.clone().unwrap_or_default(), self.does()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "))
    }
}
/// What a connection point can be connected to (`candidates` of the connections area).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Candidates { pub candidates: Vec<RoomEnd> }
/// In which rooms' menus a device stands (`shown_in`), shown or hidden.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ShownIn { pub menus: Vec<String>, pub rooms: Vec<ShownRoom> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ShownRoom { pub id: i64, pub name: String, pub place: Option<String>, pub menu: String, pub hidden: bool }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Templates { pub groups: Vec<Group> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Group { pub kind: String, pub label: String, pub templates: Vec<Template> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Template { pub kind: String, pub name: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Drivers { pub total: usize, pub controller_error: Option<String>, pub categories: Vec<String>, pub manufacturers: Vec<String>, pub drivers: Vec<Driver> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Driver { pub file: String, pub name: String, pub manufacturer: String, pub model: String, pub version: String, pub category: String, pub proxies: Vec<String>, pub used: usize, pub in_project: bool, pub in_library: bool, pub on_controller: bool, pub icon: String, pub needs_os: String, pub placeholder: bool, /** Why no device is behind it: it is the part of one. */ pub no_device: String,
    /// The day its file was changed last, as its maker wrote it: 5/14/2012 3:20 PM.
    pub modified: String }
impl Driver {
    /// It puts the button of an app on the screens and is no device of its own.
    pub fn app(&self) -> bool { !self.proxies.is_empty() && self.proxies.iter().all(|p| p.starts_with("uibutton")) }
    /// Made for no certain product.
    pub fn general(&self) -> bool { !self.placeholder && (self.manufacturer.trim().is_empty() || self.manufacturer.trim().eq_ignore_ascii_case("generic") || self.proxies.is_empty() && self.model.trim().is_empty() && self.on_controller) }
    /// Where it stands among what was found: real products first, then by how well its name fits. What is called or is of
    /// the kind that was typed ("controller", "keypad") comes before what only has the word somewhere in its name.
    pub fn rank(&self, typed: &str) -> (bool, bool, u8, String) {
        let one = |t: &str| t.trim().to_lowercase().trim_end_matches('s').to_string();
        // What it is counts more than the group it stands in: an extender is among the controllers and is none.
        let is = !typed.trim().is_empty() && self.proxies.first().is_some_and(|p| one(&crate::kind_name(p)) == one(typed) || one(p) == one(typed));
        let kind = is || !typed.trim().is_empty() && one(&self.category) == one(typed);
        let name = self.name.to_lowercase();
        let fit = fits(&self.name, typed);
        // Of one kind, what the system itself is made of comes first: the controllers before a button that hangs on one.
        let own = self.manufacturer.eq_ignore_ascii_case("control4");
        (self.general(), self.app(), if fit == 0 { 0 } else if is && own { 1 } else if is { 2 } else if kind && own { 3 } else if kind { 4 } else { fit + 4 }, name)
    }
    /// That day as a number that sorts: 20120514. None when the file does not say.
    pub fn day(&self) -> Option<i64> {
        let n: Vec<i64> = self.modified.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty()).take(3).filter_map(|t| t.parse().ok()).collect();
        let [a, b, c] = n[..] else { return None };
        let (y, m, d) = if a > 999 { (a, b, c) } else if a > 12 { (c, b, a) } else { (c, a, b) };
        let y = if y < 100 { y + 2000 } else { y };
        ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some(y * 10_000 + m * 100 + d)
    }
}
/// What the online driver database has (`online_search` of the drivers area).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Online { pub total: Option<i64>, pub results: Vec<OnlineDriver> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct OnlineDriver { pub file: String, pub name: String, pub manufacturer: String, pub model: String, pub version: String, pub proxies: Vec<String>, pub notes: Vec<String> }
/// What one driver file says about itself.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DriverInfo { pub driver: Driver }
/// What would move to a device that takes the place of another one, and what would stay.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Moves { pub rows: Vec<Move>, pub left: usize, pub settings: Taken, pub buttons: Option<MoveButtons>, pub network: Address }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Move { pub kind: String, pub ok: bool, pub text: String, pub note: String }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Taken { pub set: Vec<String>, pub left: Vec<String> }
/// Only for a keypad of the old kind. `made`: the new one gets these buttons with it.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct MoveButtons { pub old: Vec<Key>, pub new: Vec<Key>, pub pairs: Vec<Pair>, pub made: bool }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Key { pub button: i64, pub name: String }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Pair { pub old: i64, pub new: i64 }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Address { pub address: Option<String>, pub can_take: bool }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Discovered { pub devices: Vec<Found> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Found { pub kind: String, pub uuid: String, pub host: String, pub address: String, #[serde(rename = "type")] pub what: String, pub manufacturer: String, pub model: String, pub driver: String, pub device_id: Option<i64>, /** Who found it, when it was not Control4. */ #[serde(skip)] pub from: Vec<&'static str> }
impl Found {
    pub fn key(&self) -> i64 { if self.uuid.is_empty() { kit::tree::key(&("found", &self.address, &self.host)) } else { kit::tree::key(&self.uuid) } }
    pub fn source(&self, scanned: bool) -> String { if self.from.is_empty() { if scanned { "Control4, Scan" } else { "Control4" }.into() } else { self.from.join(", ") } }
}
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListReply { pub rooms: Vec<ListRoom>, /** Which variable ("device:variable") is what of which light. */ pub watch: HashMap<String, Feed> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Feed { pub id: i64, pub field: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListRoom { pub id: i64, pub name: String, pub devices: Vec<ListDevice> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListDevice { pub id: i64, pub name: String, pub icon: String, #[serde(rename = "driverName")] pub driver: String, pub category: String, pub level: Option<i64>, pub on: Option<bool> }
/// The network addresses of one device (`network_device` of the connections area).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Network { pub rows: Vec<NetworkRow> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct NetworkRow { pub device_id: i64, pub binding_id: i64, pub network: String, pub address: String, pub identified: bool, pub online: Option<bool> }
/// The scripts on the events of one device (`events` of the programming area).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Happens { pub events: Vec<Happening> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Happening { pub id: i64, pub text: String, pub steps: usize }
/// What is engraved on the lights and keypads (`engraving`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Engraved { /** Keypads in the place that have no plate to engrave. */ pub keypads: usize, pub colors: std::collections::HashMap<String, String>, pub devices: Vec<Plate>, pub choices: std::collections::HashMap<String, Vec<Choice>>, pub defaults: std::collections::HashMap<String, Option<String>>, pub lux_defaults: std::collections::HashMap<String, Option<String>> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Plate { pub id: i64, pub row: i64, pub name: String, pub room: Option<String>, pub lux: bool, pub style: std::collections::HashMap<String, String>, pub texts: Vec<Mark> }
impl Engraved {
    fn word<'a>(&'a self, tag: &str, value: &'a str) -> &'a str { self.choices.get(tag).and_then(|c| c.iter().find(|c| c.value == value)).map_or(value, |c| c.label.as_str()) }
    /// A style in words.
    pub fn words(&self, style: &std::collections::HashMap<String, Option<String>>) -> String { ["FINISH", "TEXT_SIZE", "ENGRAVING_ALIGNMENT"].iter().filter_map(|t| Some(self.word(t, style.get(*t)?.as_deref()?))).collect::<Vec<_>>().join(", ") }
}
impl Plate {
    /// The word for a part of its style.
    pub fn is<'a>(&'a self, all: &'a Engraved, tag: &str) -> &'a str { self.style.get(tag).map_or("", |v| all.word(tag, v)) }
}
/// One text: of a button, or of the device itself.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Mark { pub button: Option<i64>, pub name: String, pub text: String, pub plain: bool, pub takes: String, pub problem: Option<String> }
/// The lighting scenes (`scenes` of the agents area).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Scenes { pub agent_id: i64, pub scenes: Vec<Scene> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Scene { pub scene_id: i64, pub name: String, pub member_ids: Vec<i64>,
    /// What a second press does: another scene, or this one switched off. Neither: nothing. Null when it is not known.
    pub toggle_id: Option<i64>, pub off_toggle: Option<bool> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Programming { pub events: Vec<Script>, pub used_by: Vec<Script> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Script { pub device: i64, pub event: i64, pub name: String, pub owner: String, pub lines: Vec<String>, pub steps: Vec<Step> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Step { pub kind: String, pub display: String, pub enabled: bool, pub children: Vec<Step> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Project { pub information: std::collections::HashMap<String, std::collections::HashMap<String, String>>, pub director_version: Option<String>, pub data: serde_json::Map<String, Value>, pub locale: Option<serde_json::Map<String, Value>>, pub date: Option<String>, pub time: Option<String>, pub editable: Vec<String>, pub choices: std::collections::HashMap<String, Vec<Choice>>, pub counts: serde_json::Map<String, Value> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Same { pub items: Vec<SameItem> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SameItem { pub id: i64, pub name: String, pub room: Option<String>, pub same_driver: bool }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Picture { pub available: bool, pub data: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Light { pub key: String, pub label: String, pub value: i64, pub unit: String, pub min: Option<f64>, pub max: Option<f64> }

fn at(rows: &[Node], id: i64) -> Option<usize> { rows.iter().position(|n| n.id == id) }
fn parent(rows: &[Node], i: usize) -> Option<usize> { rows[..i].iter().rposition(|n| n.depth < rows[i].depth) }
fn end(rows: &[Node], i: usize) -> usize { (i + 1..rows.len()).find(|&j| rows[j].depth <= rows[i].depth).unwrap_or(rows.len()) }
/// The next row at the same depth under the same parent.
fn next(rows: &[Node], i: usize) -> Option<i64> { let e = end(rows, i); rows.get(e).filter(|n| n.depth == rows[i].depth).map(|n| n.id) }

/// The nearest thing that a row was in and that is still there.
pub fn around(old: &[Node], now: &[Node], id: i64) -> Option<i64> {
    let mut i = at(old, id)?;
    loop { i = parent(old, i)?; if at(now, old[i].id).is_some() { return Some(old[i].id) } }
}
/// Where an item is now: its parent, and what comes after it.
pub fn position(rows: &[Node], id: i64) -> (i64, Option<i64>) { at(rows, id).map_or((0, None), |i| (parent(rows, i).map_or(0, |p| rows[p].id), next(rows, i))) }
/// A place in the tree as the `move` op wants it: the parent, and what it goes before.
pub fn landing(rows: &[Node], to: Place) -> Option<(i64, Option<i64>)> {
    Some(match to {
        Place::Into(id) => (id, None),
        Place::Before(id) => (rows[parent(rows, at(rows, id)?)?].id, Some(id)),
        Place::After(id) => { let i = at(rows, id)?; (rows[parent(rows, i)?].id, next(rows, i)) }
    })
}
/// The rows that stay when only some devices are wanted, with everything above them.
pub fn only(rows: &[Node], keep: impl Fn(i64) -> bool) -> Vec<Node> {
    let mut on = vec![false; rows.len()];
    for i in 0..rows.len() { if keep(rows[i].id) { on[i] = true; let mut at = i; while let Some(p) = parent(rows, at) { on[p] = true; at = p } } }
    rows.iter().zip(on).filter(|(_, k)| *k).map(|(n, _)| n.clone()).collect()
}
/// The rows that have every word themselves, by the rule of the tree's own search. What is only shown
/// because it is above one of them does not count.
pub fn found(rows: &[Node], text: &str) -> Vec<usize> {
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() { return vec![] }
    rows.iter().enumerate().filter(|(_, n)| { let t = format!("{} {}", n.label, n.also.split(IN).next().unwrap_or("")).to_lowercase(); words.iter().all(|w| t.contains(w)) }).map(|(i, _)| i).collect()
}
/// The rows whose name another row has too, as their places.
pub fn twins(rows: &[Node]) -> Vec<usize> {
    let mut seen = HashMap::<&str, u32>::new();
    for n in rows { *seen.entry(&n.label).or_default() += 1 }
    (0..rows.len()).filter(|&i| seen[rows[i].label.as_str()] > 1).collect()
}
/// Stands in what a row is also found by, before the room it is in.
pub const IN: char = '\u{1f}';
/// The one of the found rows that is meant most likely: the name is what was typed, begins with it, or
/// has it in one piece. Otherwise the first.
pub fn best(rows: &[Node], hits: &[usize], text: &str) -> Option<usize> {
    let want = text.trim().to_lowercase();
    let rank = |i: &usize| { let l = rows[*i].label.to_lowercase(); if l == want { 0 } else if l.starts_with(&want) { 1 } else if l.contains(&want) { 2 } else { 3 } };
    hits.iter().copied().min_by_key(|i| (rank(i), *i))
}
/// Selected rows without those that are inside another selected one, in the order of the tree.
pub fn outermost(rows: &[Node], sel: &BTreeSet<i64>) -> Vec<i64> {
    let (mut out, mut inside) = (vec![], None::<usize>);
    for n in rows {
        if inside.is_some_and(|d| n.depth > d) { continue }
        inside = None;
        if sel.contains(&n.id) { out.push(n.id); inside = Some(n.depth) }
    }
    out
}
/// What goes into what: the icon of the parent an item needs, in words too.
fn home_of(icon: Icon) -> (Icon, &'static str) {
    match icon {
        Icon::Site => (Icon::Project, "A site goes into the project"), Icon::Building => (Icon::Site, "A building goes into a site"), Icon::Floor => (Icon::Building, "A floor goes into a building"),
        Icon::Room => (Icon::Floor, "A room goes on a floor"), _ => (Icon::Room, "A device goes into a room"),
    }
}
/// The nearest place at or above `at` that takes a thing with this icon, or why there is none.
pub fn home(rows: &[Node], from: Option<i64>, icon: Icon) -> Result<i64, &'static str> {
    let (want, words) = home_of(icon);
    let mut i = from.and_then(|id| at(rows, id));
    while let Some(k) = i { if rows[k].icon == want { return Ok(rows[k].id) } i = parent(rows, k) }
    // Only one of them in the project: there is no doubt which one is meant.
    let mut all = rows.iter().filter(|n| n.icon == want);
    match (all.next(), all.next()) { (Some(n), None) => Ok(n.id), _ => Err(words) }
}
/// Every place that takes a thing with this icon, for a picker.
pub fn homes(rows: &[Node], icon: Icon) -> Vec<kit::Item> {
    let want = home_of(icon).0;
    (0..rows.len()).filter(|&i| rows[i].icon == want).map(|i| {
        let (mut above, mut p) = (vec![], parent(rows, i));
        while let Some(k) = p { if rows[k].depth > 0 { above.insert(0, rows[k].label.clone()) } p = parent(rows, k) }
        kit::Item::new(rows[i].id, rows[i].label.clone(), above.join(" / "), rows[i].icon)
    }).collect()
}
/// The same rules the controller has: may something with this icon land here?
pub fn may_add(rows: &[Node], icon: Icon, to: Place) -> Result<i64, String> {
    let id = match to { Place::Into(id) | Place::Before(id) | Place::After(id) => id };
    let (want, words) = home_of(icon);
    let mut i = at(rows, id);
    while let Some(k) = i { if rows[k].icon == want { return Ok(rows[k].id) } i = parent(rows, k) }
    Err(words.into())
}
/// What may go where, for items that are moved.
pub fn may_land(rows: &[Node], held: &Held, to: Place) -> Result<(), String> {
    if held.kind != "item" { return Err("This does not go into the project tree".into()) }
    let Some((home, _)) = landing(rows, to) else { return Err("The project stays at the top".into()) };
    let Some(home) = at(rows, home) else { return Err("That is gone".into()) };
    for i in held.ids.iter().filter_map(|&id| at(rows, id)) {
        if rows[i].icon == Icon::Project { return Err("The project stays at the top".into()) }
        if (i..end(rows, i)).contains(&home) { return Err("An item cannot go into itself".into()) }
        let (want, words) = home_of(rows[i].icon);
        if rows[home].icon != want { return Err(words.into()) }
        if part_of_device(rows, rows[i].id) { return Err("This is a part of a device. Move the device".into()) }
    }
    Ok(())
}
/// A second part of a device (a receiver's tuner): it cannot be moved or removed by itself.
pub fn part_of_device(rows: &[Node], id: i64) -> bool { at(rows, id).and_then(|i| parent(rows, i)).is_some_and(|p| !rows[p].holds) }

#[cfg(test)]
mod round3 {
    use super::*;
    #[test]
    fn a_light_is_found_by_its_name_and_not_by_the_words_of_its_connection() {
        let end = |kind: &str, device: &str, name: &str| RoomEnd { device_kind: kind.into(), device_name: device.into(), name: name.into(), room: (kind != "agent").then(|| "Kitchen".into()), ..Default::default() };
        assert_eq!(end("proxy", "Cans", "Top Button Link").said(), "Kitchen > Cans, turn on (Top)");
        assert_eq!(end("agent", "Advanced Lighting", "Scene Movie Night Bottom Button Link").parts(), ("Movie Night".into(), "scene, turn off (Bottom)".into()));
        assert_eq!(end("proxy", "TV", "Room Selection - Output").parts().1, "Kitchen, Room Selection - Output");
        let mut all = ["JJ Lamp A (old)", "Big TT Lamp", "TT Lamp 2", "TT Lamp"];
        all.sort_by_key(|n| fits(n, "tt lamp"));
        assert_eq!(all, ["TT Lamp", "TT Lamp 2", "Big TT Lamp", "JJ Lamp A (old)"]);
    }
    #[test]
    fn real_products_stand_before_general_drivers_and_app_buttons() {
        let d = |name: &str, maker: &str, category: &str, proxy: &str| Driver { name: name.into(), manufacturer: maker.into(), category: category.into(), proxies: vec![proxy.into()], ..Default::default() };
        let mut all = [d("Controller", "", "Controllers", "controller"), d("Pool Controller", "Control4", "Pool and spa", "pool"), d("Control4 CORE 5", "Control4", "Controllers", "controller"), d("Controller App", "Example", "Media", "uibutton")];
        all.sort_by_cached_key(|d| d.rank("controller"));
        assert_eq!(all.map(|d| d.name), ["Control4 CORE 5", "Pool Controller", "Controller App", "Controller"]);
    }
}
