//! The shapes of the answers, and the project turned into rows.
use area::{Value, json};
use ui_script::shared::{self, Top};
use kit::{Icon, Node, pickers, tree};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

pub const VARIABLES: i64 = 100_001;

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Project { pub nodes: Vec<Item>, pub variables: Vec<Var> }
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Item { pub id: i64, pub also: Option<i64>, pub name: String, #[serde(rename = "type")] pub kind: i64, pub driver: Option<String>, pub proxy: Option<String>, /** What an agent has: its timers, macros, scenes. */ pub names: Vec<String>, pub children: Vec<Item> }
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Var { pub device: i64, pub id: i64, pub name: String, #[serde(rename = "type")] pub kind: i64, pub readonly: bool, pub hidden: bool, pub value: String }

/// Only for the icons.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Icons { pub tree: Vec<Pic> }
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Pic { pub id: Value, pub device_id: Value, pub icon: String, pub children: Vec<Pic> }

#[derive(Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Acts { pub name: String, pub actions: Vec<Act>, pub flow: Vec<Act> }
#[derive(Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Act { pub key: String, pub label: String, pub group: String, pub kind: String, pub device: i64, pub fields: Vec<Field>, pub disabled: Option<String>, /** Other words that find it. */ pub also: String, /** Why it is grey, in two words, and the page where that is put right. */ pub why: String, pub go: String }
#[derive(Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Field { pub name: String, pub label: String, #[serde(rename = "type")] pub kind: String, pub min: Option<f64>, pub max: Option<f64>, pub default: Value, pub unit: String, pub options: Vec<Choice>, pub allow_variable: bool, /** A browsed value: its driver can search, and by what. */ pub search: bool, pub filters: Vec<Choice>, /** It picks one entry of an agent ("timer"): never one that nobody chose. */ pub pick: String }
#[derive(Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Choice { pub value: Value, pub label: String }

/// What a row of the tree stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Target { pub device: i64, pub variable: Option<i64> }

/// Which rows to show.
#[derive(Clone, Default, PartialEq)]
pub struct Show { pub agents: bool, pub variables: bool, pub hidden: bool, /** Only devices with this icon. */ pub only: Option<Icon>, /** Only devices of this category. */ pub cat: Option<shared::Category> }
impl Show { fn all(&self) -> bool { self.only.is_none() && self.cat.is_none() } }

/// The project as rows, and as things to pick.
#[derive(Default)]
pub struct Rows {
    pub nodes: Vec<Node>,
    pub target: HashMap<i64, Target>,
    /// Devices and rooms.
    pub items: Vec<pickers::Item>,
    /// Every variable; its id here is the row id.
    pub vars: Vec<pickers::Item>,
    /// The icons there are among the devices.
    pub icons: Vec<Icon>,
    pub rooms: Vec<i64>,
    pub devices: Vec<i64>,
    /// The room of a device, and of its part that takes the commands.
    pub room: HashMap<i64, i64>,
}

pub fn var_row(device: i64, id: i64) -> i64 { tree::key(&("variable", device, id)) }
pub fn var_icon(kind: i64) -> Icon { match kind { 4 => Icon::Bool, 1 => Icon::Text, _ => Icon::Variable } }

fn icons(p: &[Pic], out: &mut HashMap<i64, Icon>) {
    let num = |v: &Value| v.as_i64().or_else(|| v.as_str()?.parse().ok());
    for x in p {
        if !x.icon.is_empty() { for i in [num(&x.id), num(&x.device_id)].into_iter().flatten() { out.entry(i).or_insert(Icon::named(&x.icon)); } }
        icons(&x.children, out);
    }
}
fn plain(kind: i64) -> Icon { match kind { 1 => Icon::Project, 2 => Icon::Site, 3 => Icon::Building, 4 => Icon::Floor, 8 => Icon::Room, _ => Icon::Device } }

impl Rows {
    pub fn new(p: &Project, pics: Option<&Icons>, show: &Show) -> Rows {
        let mut pic = HashMap::new();
        if let Some(t) = pics { icons(&t.tree, &mut pic) }
        let mut by: HashMap<i64, Vec<&Var>> = HashMap::new();
        for v in &p.variables { if !v.hidden || show.hidden || v.device == VARIABLES { by.entry(v.device).or_default().push(v) } }
        for l in by.values_mut() { l.sort_by_key(|v| v.name.to_lowercase()) }
        let mut out = Rows::default();
        for t in shared::top(&p.nodes, |i| (i.id, i.kind, i.name.as_str(), &i.children)) {
            match t {
                Top::Item(n) => { out.add(n, 0, None, false, &pic, &by, show); }
                // Neither stands in the controller's tree: the project's own variables, and Delay, Break, Stop and Else.
                Top::Control => if show.all() && show.agents {
                    out.nodes.push(Node::new(shared::CONTROL, 0, shared::CONTROL_NAME, Icon::AreaProgramming).also("delay break stop else"));
                    out.target.insert(shared::CONTROL, Target { device: shared::CONTROL, variable: None });
                },
                Top::Variables => if show.all() {
                    out.nodes.push(Node::new(VARIABLES, 0, "Variables", Icon::Variable));
                    out.target.insert(VARIABLES, Target { device: VARIABLES, variable: None });
                    for v in by.get(&VARIABLES).into_iter().flatten() { out.nodes.push(Node::new(var_row(v.device, v.id), 1, v.name.clone(), var_icon(v.kind)).detail(now(v)).also(format!("variable {}", v.id)).muted(v.hidden)) }
                },
            }
        }
        let mut names: HashMap<i64, String> = out.items.iter().map(|i| (i.id, if i.detail.is_empty() { i.label.clone() } else { format!("{}->{}", i.detail, i.label) })).collect();
        names.insert(VARIABLES, "Variables".into());
        for v in &p.variables {
            if v.hidden && v.device != VARIABLES { continue }
            out.vars.push(pickers::Item::new(var_row(v.device, v.id), v.name.clone(), names.get(&v.device).cloned().unwrap_or_default(), var_icon(v.kind)));
            out.target.insert(var_row(v.device, v.id), Target { device: v.device, variable: Some(v.id) });
        }
        out.vars.sort_by_cached_key(|v| (v.detail != "Variables", v.detail.to_lowercase(), v.label.to_lowercase()));
        out
    }
    /// `twice`: another device of this room has the same name.
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, n: &Item, depth: usize, inside: Option<(i64, &str)>, twice: bool, pic: &HashMap<i64, Icon>, by: &HashMap<i64, Vec<&Var>>, show: &Show) -> bool {
        let agent = n.kind == 9;
        let room = inside.map_or("", |r| r.1);
        if let Some((r, _)) = inside { for i in [Some(n.id), n.also].into_iter().flatten() { self.room.insert(i, r); } }
        if n.kind == 8 { self.room.insert(n.id, n.id); }
        let icon = match n.kind { 9 => Icon::agent(n.driver.as_deref().unwrap_or(""), &n.name), 6 | 7 => pic.get(&n.id).or_else(|| n.also.and_then(|a| pic.get(&a))).copied().filter(|i| *i != Icon::Unknown).unwrap_or(plain(n.kind)), k => plain(k) };
        let device = matches!(n.kind, 6 | 7);
        if device && !self.icons.contains(&icon) { self.icons.push(icon) }
        if matches!(n.kind, 6..=8) { self.items.push(pickers::Item::new(n.id, n.name.clone(), if n.kind == 8 { "" } else { room }, icon)) }
        if agent && !show.agents { return false }
        let at = self.nodes.len();
        let mut row = Node::new(n.id, depth, n.name.clone(), icon).also(format!("{} {} {} {} {}", n.id, room, n.driver.as_deref().unwrap_or(""), n.proxy.as_deref().unwrap_or(""), n.names.join(" ") + " " + &shared::many(n.kind, &n.name)));
        if device && twice { row = row.detail(format!("id {}", n.id)) }
        if device { row = row.tip(format!("Device ID {}", n.id)) }
        self.nodes.push(row);
        self.target.insert(n.id, Target { device: n.id, variable: None });
        if n.kind == 8 { self.rooms.push(n.id) } else if device { self.devices.push(n.id) }
        let mut keep = show.all() || device && show.only.is_none_or(|k| k == icon) && show.cat.as_ref().is_none_or(|c| c.ids.contains(&n.id) || n.also.is_some_and(|a| c.ids.contains(&a)));
        // Variables of the driver and of its proxy stand together.
        let mut vars: Vec<&Var> = by.get(&n.id).into_iter().chain(n.also.and_then(|a| by.get(&a))).flatten().copied().collect();
        if !show.variables { vars.clear() }
        if !vars.is_empty() && (show.all() || keep) {
            let g = tree::key(&("variables of", n.id));
            self.nodes.push(Node::new(g, depth + 1, match n.kind { 8 => "Room Variables", 6 | 7 => "Device Variables", 9 => "Agent Variables", _ => "Built-in Variables" }, Icon::Variable));
            for v in vars {
                self.nodes.push(Node::new(var_row(v.device, v.id), depth + 2, v.name.clone(), var_icon(v.kind)).detail(now(v)).also(v.id.to_string()).muted(v.hidden));
            }
        }
        let inside = if n.kind == 8 { Some((n.id, n.name.as_str())) } else { inside };
        for c in n.children.iter().filter(|c| c.kind != 9) { let twice = n.children.iter().filter(|x| matches!(x.kind, 6 | 7) && x.name.eq_ignore_ascii_case(&c.name)).count() > 1; keep |= self.add(c, depth + 1, inside, twice, pic, by, show) }
        if !keep { self.nodes.truncate(at) }
        keep
    }
    /// Open down to the rooms.
    pub fn first_open(&self) -> HashSet<i64> { self.nodes.iter().filter(|n| matches!(n.icon, Icon::Project | Icon::Site | Icon::Building | Icon::Floor)).map(|n| n.id).collect() }
    pub fn node(&self, id: i64) -> Option<&Node> { self.nodes.iter().find(|n| n.id == id) }
}
/// What a variable is now: "= 70", "= True".
pub fn now(v: &Var) -> String { let t = if v.kind == 4 { match v.value.as_str() { "" => "", "1" | "true" | "True" => "True", _ => "False" }.to_string() } else { short(&v.value) }; if t.is_empty() { t } else { format!("= {t}") } }
pub fn short(s: &str) -> String { let one = s.lines().next().unwrap_or(""); if one.chars().count() > 24 { format!("{}...", one.chars().take(22).collect::<String>()) } else { one.to_string() } }

/// "Select a timer", "Select an email".
pub fn ask(what: &str) -> String { if what == "media" { return "Select what to play".into() } format!("Select {} {what}", if what.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" }) }

impl Act {
    /// The values it starts with.
    pub fn defaults(&self) -> Value {
        let mut m = serde_json::Map::new();
        for f in &self.fields {
            let v = if f.kind == "date" { json!(ui_script::date::today()) } else if self.key == "sched.year" && f.name == "year" { json!(chrono::Datelike::year(&kit::when::today())) } else if !f.pick.is_empty() { if let [one] = &f.options[..] { one.value.clone() } else { Value::Null } } else if !f.default.is_null() { f.default.clone() } else {
                match f.kind.as_str() {
                    "int" => json!(f.min.unwrap_or(0.0).max(0.0) as i64),
                    "float" => json!(f.min.unwrap_or(0.0).max(0.0)),
                    "list" => f.options.first().map_or(Value::Null, |o| o.value.clone()),
                    "time" => json!("18:00"),
                    "dynamic_list" => continue,
                    _ => json!(""),
                }
            };
            m.insert(f.name.clone(), v);
        }
        Value::Object(m)
    }
    /// "Select a timer first", as long as nobody picked one.
    pub fn unpicked(&self, values: &Value) -> Option<String> {
        self.fields.iter().find(|f| !f.pick.is_empty() && values[f.name.as_str()].is_null()).map(|f| format!("{} first.", ask(&f.pick)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> Project {
        serde_json::from_value(json!({ "nodes": [{ "id": 1, "name": "Home", "type": 1, "children": [
            { "id": 10, "name": "Den", "type": 8, "children": [{ "id": 12, "also": 11, "name": "Lamp", "type": 7 }, { "id": 13, "name": "Screen", "type": 7 }] },
            { "id": 20, "name": "Hall", "type": 8, "children": [{ "id": 23, "name": "Screen", "type": 7 }] }] }],
            "variables": [{ "device": 100001, "id": 5, "name": "Away", "type": 4 }, { "device": 11, "id": 1000, "name": "LEVEL", "type": 2 }, { "device": 12, "id": 1, "name": "SECRET", "hidden": true }] })).unwrap()
    }
    fn pics() -> Icons { serde_json::from_value(json!({ "tree": [{ "id": 1, "icon": "project", "children": [{ "id": 11, "deviceId": 12, "icon": "light" }, { "id": 13, "icon": "tv" }, { "id": "23", "icon": "tv" }] }] })).unwrap() }
    fn labels(r: &Rows) -> Vec<&str> { r.nodes.iter().map(|n| n.label.as_str()).collect() }

    #[test]
    fn variables_stand_with_their_device_and_hidden_ones_do_not() {
        let r = Rows::new(&project(), Some(&pics()), &Show { agents: true, variables: true, hidden: false, only: None, cat: None });
        assert_eq!(labels(&r), ["Home", "Den", "Lamp", "Device Variables", "LEVEL", "Screen", "Hall", "Screen", "Programming Control", "Variables", "Away"]);
        assert_eq!(r.target[&var_row(11, 1000)], Target { device: 11, variable: Some(1000) });
        assert_eq!(r.node(12).unwrap().icon, Icon::Light);
        // No bare numbers: two screens in two rooms need none.
        assert!(r.nodes.iter().all(|n| !n.detail.chars().all(|c| c.is_ascii_digit()) || n.detail.is_empty()));
        assert_eq!((r.room[&11], r.room[&12], r.room[&23]), (10, 10, 20));
    }
    /// The year stood on 2026 for good, and the date on that of this computer.
    #[test]
    fn a_date_begins_today_in_the_house() {
        let a: Act = serde_json::from_value(json!({ "key": "sched.year", "fields": [{ "name": "year", "type": "int", "default": 2026 }, { "name": "date", "type": "date", "default": "2020-01-01" }] })).unwrap();
        let d = kit::when::today();
        assert_eq!(a.defaults(), json!({ "year": chrono::Datelike::year(&d), "date": d.format("%Y-%m-%d").to_string() }));
    }
    #[test]
    fn nobody_picks_a_timer_for_the_user() {
        let a = |n: usize| -> Act { serde_json::from_value(json!({ "key": "timer.StartTimer", "fields": [{ "name": "timer", "type": "list", "pick": "timer", "default": "1", "options": (0..n).map(|i| json!({ "value": i.to_string(), "label": "T" })).collect::<Vec<_>>() }] })).unwrap() };
        assert_eq!(a(2).unpicked(&a(2).defaults()).as_deref(), Some("Select a timer first."));
        assert_eq!(a(1).unpicked(&a(1).defaults()), None, "a single one is no choice");
    }
    #[test]
    fn the_filter_keeps_the_way_to_what_it_shows() {
        let r = Rows::new(&project(), Some(&pics()), &Show { agents: false, variables: false, hidden: false, only: Some(Icon::Light), cat: None });
        assert_eq!(labels(&r), ["Home", "Den", "Lamp"]);
        assert_eq!(r.items.len(), 5, "pickers still know everything");
    }
}
