//! Compare two projects: a port of `engine/compare_projects.py`.
//!
//! Everything is matched by name and place, so a project can be compared with one that was built
//! again. Two states of one project also have the same numbers in them: there a thing with another
//! name or in another place is known again (`follow`) and told once, as renamed or moved.
//! Each kind of thing gives rows of `(where, what, value)`; a row that is on one side only, or has
//! another value, is a difference.

use c4_area_programming::planned::Sentences;
use c4_ctx::c4_core::{redact, Element};
use c4_ctx::{json, AreaResult, Args, Ctx, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// One thing of a project.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    /// What decides if two are the same.
    exact: String,
    /// What a person reads.
    shown: String,
}
type Rows = BTreeMap<(String, String), Vec<Row>>;

/// One thing of the tree, without what is inside it.
struct Item {
    id: i64,
    kind: i64,
    name: String,
    /// The name, numbered where things with the same one stand side by side.
    label: String,
    file: String,
    /// The one it is in; always before it in the list.
    above: Option<usize>,
    path: String,
    own: Element,
}

/// A project with every id turned into a name.
pub struct Project {
    root: Element,
    path: HashMap<i64, String>,
    items: Vec<Item>,
    variables: HashMap<(i64, i64), String>,
    scenes: HashMap<String, String>,
    timers: HashMap<String, String>,
    /// Name and entry.
    schedules: Vec<(String, Element)>,
    /// What a person calls a place: the room and the name.
    say: HashMap<String, String>,
    /// Places the other project does not have.
    only: HashSet<String>,
    /// The two projects have the same numbers in them: two states of one project.
    numbered: bool,
    /// Events in the words of the program, when somebody knows them: `(device, event)`.
    pub titles: HashMap<(i64, i64), String>,
    /// What drivers only show about themselves (their last command, a state): `(driver file, setting)`. The
    /// project file of a controller does not say which these are; the driver files do. See [`readings`].
    pub readings: Readings,
    /// Events by the place of their device and their number, as either of the two projects calls them: a saved project can leave
    /// the names out, and the same event then has none on one side.
    events: HashMap<(String, i64), String>,
}

/// Settings nobody can fill in: `(driver file in small letters, name of the setting)`.
pub type Readings = HashSet<(String, String)>;

/// The settings of one driver that it only shows (read only in its own file).
pub fn readings(file: &str, bytes: &[u8]) -> Readings {
    c4_ctx::c4_core::drivers::parse_driver_bytes(file, bytes).map(|d| shown_only(file, &d)).unwrap_or_default()
}
fn shown_only(file: &str, d: &c4_ctx::c4_core::drivers::DriverInfo) -> Readings {
    d.properties.iter().filter(|p| p.readonly).map(|p| (file.to_lowercase(), p.name.trim().to_string())).collect()
}

fn text<'a>(e: &'a Element, name: &str) -> &'a str {
    e.child_text(name).unwrap_or("").trim()
}
fn number(e: &Element, name: &str) -> i64 {
    text(e, name).parse().unwrap_or(0)
}
/// The state of an item: XML inside the element, or XML written as its text.
fn state(item: &Element) -> Option<Element> {
    let s = item.child("state")?;
    if !s.children.is_empty() {
        return Some(s.clone());
    }
    Element::parse(s.text.trim()).ok()
}

const SCHEDULER: i64 = 100100;
const VARIABLES: i64 = 100001;

/// The entries a menu of a room has of its own, numbered from 4294966295 on.
const OWN_ENTRIES: &[&str] = &["Channels", "Movies", "Browse CDs", "Sessions", "Now Playing", "Stations", "Cameras", "Locks & Sensors", "Pools", "Wakeup", "Extras", "Weather", "Motorized Screens", "MultiDisplay Manager"];

const AGENT: i64 = 9;
const PART: i64 = 7;
const DEVICE: i64 = 6;
const ROOM: i64 = 8;

fn place(above: Option<&str>, label: &str) -> String {
    match above {
        Some(a) if a != "Project" => format!("{a} > {label}"),
        _ => label.to_string(),
    }
}

impl Project {
    pub fn new(root: Element) -> Project {
        let mut p = Project {
            root: Element::new("empty"),
            path: HashMap::from([(100000, "System".into()), (VARIABLES, "Variables".into()), (100002, "Digital Audio".into())]),
            items: vec![],
            variables: HashMap::new(),
            scenes: HashMap::new(),
            timers: HashMap::new(),
            schedules: vec![],
            say: HashMap::new(),
            only: HashSet::new(),
            numbered: false,
            titles: HashMap::new(),
            readings: Readings::new(),
            events: HashMap::new(),
        };
        if let Some(top) = root.child("systemitems") {
            p.walk(top, None);
        }
        for v in root.child("variables").into_iter().flat_map(|v| v.children.iter()) {
            let id = |k: &str| v.attr(k).and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
            p.variables.insert((id("deviceid"), id("variableid")), v.attr("name").unwrap_or("").to_string());
        }
        for i in &p.items {
            match i.name.as_str() {
                "Advanced Lighting" => {
                    if let Some(s) = state(&i.own) {
                        p.scenes = s.iter("AdvScene").map(|s| (text(s, "scene_id").into(), text(s, "name").into())).collect();
                    }
                }
                "Timer" => {
                    if let Some(s) = state(&i.own) {
                        p.timers = s
                            .iter("timer")
                            .map(|t| (t.attr("id").unwrap_or("").into(), t.attr("name").unwrap_or("").into()))
                            .collect();
                    }
                }
                _ => {}
            }
            if i.id == SCHEDULER || i.file.contains("agent_scheduler") {
                if let Some(v) = i.own.iter("value").find(|v| v.attr("name") == Some("entry_data")) {
                    if let Ok(t) = Element::parse(v.text.trim()) {
                        p.schedules = t.iter("entry").map(|e| (text(e, "description").to_string(), e.clone())).collect();
                    }
                }
            }
        }
        p.root = root;
        p
    }

    fn walk(&mut self, node: &Element, above: Option<usize>) {
        // Things with the same name in one place are numbered. Sorted by what is inside them, so
        // that the order in the file does not matter.
        let mut kids: Vec<&Element> = node.children_named("item").filter(|i| i.child("type").is_some()).collect();
        kids.sort_by_cached_key(|i| {
            let mut inside: Vec<String> = i
                .iter("item")
                .map(|x| format!("{}\u{1}{}", text(x, "name"), x.find_text("itemdata/config_data_file").unwrap_or("")))
                .collect();
            inside.sort();
            inside
        });
        let mut seen: HashMap<(String, i64), usize> = HashMap::new();
        for i in kids {
            let kind = number(i, "type");
            // The project itself is called the same on both sides, so another name is no difference.
            let name = if kind == 1 { "Project".to_string() } else { text(i, "name").to_string() };
            let n = seen.entry((name.clone(), kind)).or_default();
            *n += 1;
            let mut label = if *n > 1 { format!("{name} ({n})") } else { name.clone() };
            if kind == PART {
                label.push_str(" [proxy]");
            }
            let path = place(above.map(|u| self.items[u].path.as_str()), &label);
            let id = number(i, "id");
            self.path.insert(id, path.clone());
            let mut own = Element::new("item");
            own.children = i.children.iter().filter(|c| c.name != "subitems").cloned().collect();
            let file = own.find_text("itemdata/config_data_file").unwrap_or("").trim().to_string();
            self.items.push(Item { id, kind, name, label, file, above, path, own });
            let here = self.items.len() - 1;
            if let Some(s) = i.child("subitems") {
                self.walk(s, Some(here));
            }
        }
    }

    /// Gives everything here the name and the place it has in `a`, when it is the same thing with
    /// another name or in another place, and answers those. From then on the two can be compared by name.
    fn follow(&mut self, a: &Project) -> Vec<Value> {
        let mut out = vec![];
        let there: HashMap<&str, usize> = a.items.iter().enumerate().map(|(n, i)| (i.path.as_str(), n)).collect();
        // Two states of one project have the same numbers. One that was built again has others.
        let hits: Vec<bool> = self.items.iter().filter_map(|i| there.get(i.path.as_str()).map(|&n| a.items[n].id == i.id)).collect();
        let numbered = hits.iter().filter(|h| **h).count() * 2 > hits.len();
        self.numbered = numbered;
        let by_id: HashMap<i64, usize> = if numbered { a.items.iter().enumerate().map(|(n, i)| (i.id, n)).collect() } else { HashMap::new() };
        let mut pair: Vec<Option<usize>> =
            self.items.iter().map(|i| by_id.get(&i.id).copied().filter(|&m| a.items[m].kind == i.kind && a.items[m].file == i.file)).collect();
        let mut taken: HashSet<usize> = pair.iter().flatten().copied().collect();
        let mut used: HashSet<String> = HashSet::new();
        for n in 0..self.items.len() {
            // What is around it has its place already.
            let at = place(self.items[n].above.map(|u| self.items[u].path.as_str()), &self.items[n].label);
            if pair[n].is_none() {
                pair[n] = there.get(at.as_str()).copied().filter(|&m| a.items[m].kind == self.items[n].kind && !taken.contains(&m));
                taken.extend(pair[n]);
            }
            let path = match pair[n] {
                Some(m) => a.items[m].path.clone(),
                None => (1..).map(|k| if k == 1 { at.clone() } else { format!("{at} ({k})") }).find(|p| !there.contains_key(p.as_str()) && !used.contains(p)).unwrap_or(at),
            };
            if pair[n].is_none() {
                self.only.insert(path.clone());
            }
            used.insert(path.clone());
            self.path.insert(self.items[n].id, path.clone());
            self.items[n].path = path;
        }
        let renamed = |n: usize| pair[n].map(|m| (a.items[m].name.as_str(), self.items[n].name.as_str())).filter(|(x, y)| x != y);
        for (n, m) in pair.iter().enumerate().filter_map(|(n, m)| m.map(|m| (n, m))) {
            let (x, y) = (&a.items[m], &self.items[n]);
            // A device and its part get a new name together: that is one change.
            if let Some((was, is)) = renamed(n).filter(|r| y.kind != PART || y.above.and_then(renamed) != Some(*r)) {
                out.push(json!({ "kind": "drivers", "where": x.path, "what": "Name", "state": "renamed", "a": was, "b": is }));
            }
            let stays = match (x.above, y.above) {
                (Some(p), Some(q)) => pair[q] == Some(p),
                (p, q) => p.is_none() && q.is_none(),
            };
            if !stays {
                let up = |p: &Project, i: &Item| i.above.map(|u| p.items[u].path.clone()).unwrap_or_default();
                out.push(json!({ "kind": "drivers", "where": x.path, "what": "Place", "state": "moved", "a": up(a, x), "b": up(self, y) }));
            }
        }
        // A controller that has no file for one of its own agents calls it after the agent.
        let unknown = |i: &Item| i.kind == AGENT && i.file == format!("{}.c4i", i.name);
        let files: Vec<(usize, String)> = pair.iter().enumerate().filter_map(|(n, m)| Some((n, &a.items[(*m)?]))).filter(|(n, x)| unknown(x) || unknown(&self.items[*n])).map(|(n, x)| (n, x.file.clone())).collect();
        for (n, file) in files {
            self.items[n].file = file;
        }
        if !numbered {
            return out;
        }
        // What agents keep has numbers of its own.
        let mut lists: Vec<(&str, &str, HashMap<String, String>, Vec<(String, &mut String)>)> = vec![
            ("scenes", "Scene", a.scenes.clone(), self.scenes.iter_mut().map(|(k, v)| (k.clone(), v)).collect()),
            ("programs", "Timer", a.timers.clone(), self.timers.iter_mut().map(|(k, v)| (k.clone(), v)).collect()),
            (
                "variables",
                "Variable",
                a.variables.iter().filter(|(k, _)| k.0 == VARIABLES).map(|(k, v)| (k.1.to_string(), v.clone())).collect(),
                self.variables.iter_mut().filter(|(k, _)| k.0 == VARIABLES).map(|(k, v)| (k.1.to_string(), v)).collect(),
            ),
            (
                "schedules",
                "Schedule",
                a.schedules.iter().map(|(n, e)| (text(e, "eventid").to_string(), n.clone())).collect(),
                self.schedules.iter_mut().map(|(n, e)| (text(e, "eventid").to_string(), n)).collect(),
            ),
        ];
        for (kind, word, was, now) in &mut lists {
            let names: HashSet<String> = now.iter().map(|(_, n)| n.to_string()).collect();
            for (id, name) in now {
                let Some(old) = was.get(id).filter(|o| *o != &**name && !names.contains(*o) && !was.values().any(|w| w == &**name)) else { continue };
                out.push(json!({ "kind": kind, "where": format!("{word} {old}"), "what": "Name", "state": "renamed", "a": old, "b": name.as_str() }));
                **name = old.clone();
            }
        }
        out
    }

    /// The device a part belongs to, or the thing itself.
    fn whole(&self, n: usize) -> usize {
        match self.items[n].above {
            Some(u) if self.items[n].kind == PART => self.whole(u),
            _ => n,
        }
    }
    /// `(place, how a person calls it, the device it belongs to)`: the room and the name. A device
    /// with one part is called like that part, the way the tree shows it.
    fn calls(&self) -> Vec<(String, String, String)> {
        let mut parts: HashMap<usize, Vec<usize>> = HashMap::new();
        for (n, i) in self.items.iter().enumerate().filter(|(_, i)| i.kind == PART) {
            parts.entry(i.above.unwrap_or(n)).or_default().push(n);
        }
        let label = |n: usize| self.items[n].label.trim_end_matches(" [proxy]").to_string();
        let room = |mut n: usize| loop {
            match self.items[n].above {
                Some(u) if self.items[u].kind == ROOM => break Some(label(u)),
                Some(u) => n = u,
                None => break None,
            }
        };
        (0..self.items.len())
            .map(|n| {
                let i = &self.items[n];
                let name = match i.kind {
                    DEVICE => parts.get(&n).filter(|p| p.len() == 1).map_or_else(|| label(n), |p| label(p[0])),
                    PART => match i.above.filter(|u| parts.get(u).is_some_and(|p| p.len() > 1)) {
                        Some(u) => format!("{} > {}", label(u), label(n)),
                        None => label(n),
                    },
                    _ => label(n),
                };
                let said = if matches!(i.kind, DEVICE | PART) { room(n).map_or(name.clone(), |r| format!("{r} > {name}")) } else { name };
                (i.path.clone(), said, self.items[self.whole(n)].path.clone())
            })
            .collect()
    }
    fn said(&self, id: i64) -> String {
        let at = self.at(id);
        self.say.get(&at).cloned().unwrap_or(at)
    }

    fn at(&self, id: i64) -> String {
        self.path.get(&id).cloned().unwrap_or_else(|| format!("missing item {id}"))
    }
    fn at_text(&self, id: &str) -> String {
        id.trim().parse().map(|n| self.at(n)).unwrap_or_else(|_| id.to_string())
    }
    fn drivers(&self) -> Rows {
        let mut out = Rows::new();
        for (n, i) in self.items.iter().enumerate() {
            // The parts come and go with their device.
            if i.kind == PART && self.only.contains(&self.items[self.whole(n)].path) {
                continue;
            }
            let what = match i.kind { 1 => "Project", 2 => "Site", 3 => "Building", 4 => "Floor", ROOM => "Room", DEVICE => "Device", PART => "Part of a device", AGENT => "Agent", _ => "Item" };
            put(&mut out, &i.path, what, if i.file.is_empty() || matches!(i.kind, 1..=4 | ROOM) { "there" } else { &i.file });
        }
        out
    }
    fn connections(&self) -> Rows {
        let mut out = Rows::new();
        let mut seen = HashSet::new();
        let place_of: HashMap<i64, usize> = self.items.iter().enumerate().map(|(n, i)| (i.id, n)).collect();
        let device = |id: i64| place_of.get(&id).map(|&n| self.items[self.whole(n)].path.as_str());
        for b in self.root.iter("boundbinding") {
            let (from, id) = (number(b, "deviceid"), text(b, "bindingid"));
            for c in b.iter("bound") {
                let to = number(c, "deviceid");
                // A device is joined to its own parts for as long as it is there.
                if device(from).is_some_and(|d| device(to) == Some(d) && self.only.contains(d)) {
                    continue;
                }
                for k in c.iter("boundclass") {
                    let (kind, there) = (k.text.trim(), text(c, "bindingid"));
                    let exact = format!("{kind} to {}, connection {there}", self.at(to));
                    // A saved file can list one connection twice.
                    if seen.insert((from, id.to_string(), exact.clone())) {
                        let name = text(c, "name");
                        let shown = format!("{}: {} ({kind})", self.said(to), if name.is_empty() { format!("connection {there}") } else { name.to_string() });
                        out.entry((self.at(from), format!("Connection {id}"))).or_default().push(Row { exact, shown });
                    }
                }
            }
        }
        out
    }
    fn addresses(&self) -> Rows {
        let mut out = Rows::new();
        for n in self.root.iter("networkbinding") {
            let addr = [text(n, "addr"), text(n, "uuid")].into_iter().find(|t| !t.is_empty()).unwrap_or("not set");
            let at = self.at(number(n, "deviceid"));
            if self.only.contains(&at) {
                continue;
            }
            put(&mut out, &at, &format!("Network address {}", text(n, "networkbindingid")), addr);
        }
        out
    }
    /// Variables made by hand. What devices keep in theirs changes all the time.
    fn variables(&self) -> Rows {
        let mut out = Rows::new();
        for v in self.root.child("variables").into_iter().flat_map(|v| v.children.iter()) {
            if v.attr("deviceid").and_then(|d| d.parse().ok()) != Some(VARIABLES) {
                continue;
            }
            let ty = v.attr("type").and_then(|t| t.parse().ok()).unwrap_or(0);
            let ro = if v.attr("readonly").is_some_and(|r| r == "1" || r.eq_ignore_ascii_case("true")) { ", read only" } else { "" };
            let name = v.attr("variableid").and_then(|i| i.parse().ok()).and_then(|i: i64| self.variables.get(&(VARIABLES, i))).map_or(v.attr("name").unwrap_or(""), String::as_str);
            put(&mut out, "Variables", name, &format!("{}{ro}", crate::detective::variable_type_name(ty)));
            // Only where a person wrote one: an older controller has none at all.
            if let Some(d) = v.attr("description").map(str::trim).filter(|d| !d.is_empty()) {
                put(&mut out, "Variables", &format!("{name}, description"), d);
            }
        }
        out
    }
    /// What devices, their parts and rooms keep in their stored state, by place. See [`crate::stored`].
    fn stored(&self) -> HashMap<String, crate::stored::Stored> {
        let name = |id: i64, scene: bool| {
            if scene {
                return self.scenes.get(&id.to_string()).cloned().unwrap_or_else(|| format!("scene {id}"));
            }
            match OWN_ENTRIES.get((id - 4_294_966_295).max(-1) as usize) {
                Some(n) => n.to_string(),
                None => self.said(id),
            }
        };
        self.items
            .iter()
            .enumerate()
            .filter(|(n, i)| matches!(i.kind, DEVICE | PART | ROOM) && !self.only.contains(&self.items[self.whole(*n)].path))
            .map(|(_, i)| (i.path.clone(), crate::stored::read(state(&i.own).as_ref(), i.own.child("state_values"), &name)))
            .collect()
    }
    /// The devices whose settings are in this project. A device that was never loaded has none: its driver's own count.
    fn filled(&self) -> HashSet<String> {
        self.items.iter().filter(|i| state(&i.own).is_some_and(|s| s.iter("property").next().is_some())).map(|i| i.path.clone()).collect()
    }
    /// What was filled in on each device's settings page.
    fn settings(&self, readonly: &HashSet<(String, String)>, both: &HashSet<String>) -> Rows {
        let mut out = Rows::new();
        for (n, i) in self.items.iter().enumerate().filter(|(_, i)| both.contains(&i.path)) {
            if self.only.contains(&self.items[self.whole(n)].path) {
                continue;
            }
            let (at, file) = (&i.path, &i.file);
            let Some(s) = state(&i.own) else { continue };
            for q in s.iter("property") {
                let name = text(q, "name");
                if name.is_empty() || readonly.contains(&(file.to_lowercase(), name.to_string())) {
                    continue;
                }
                // A stored password is written with a new key every time, so two backups of the same project differ there.
                if q.child("value").and_then(|v| v.attr("encrypted")) == Some("true") {
                    out.entry((at.to_string(), name.to_string())).or_default().push(Row { exact: "password".into(), shown: redact::HIDDEN.into() });
                    continue;
                }
                put(&mut out, at, name, text(q, "value"));
            }
        }
        out
    }
    fn readonly(&self) -> Readings {
        self.items
            .iter()
            .flat_map(|i| i.own.iter("property").map(move |q| (&i.file, q)))
            .filter(|(_, q)| text(q, "readonly").eq_ignore_ascii_case("true"))
            .map(|(f, q)| (f.to_lowercase(), text(q, "name").to_string()))
            .chain(self.readings.iter().cloned())
            .collect()
    }
    /// The driver files whose devices keep settings here.
    pub fn files_with_settings(&self) -> HashSet<String> {
        self.items.iter().filter(|i| !i.file.is_empty() && state(&i.own).is_some_and(|s| s.iter("property").next().is_some())).map(|i| i.file.to_lowercase()).collect()
    }
    /// `both`: the scenes the other project has too. One that is only here is told in one line, with its lights.
    fn scenes(&self, both: &HashSet<String>) -> Rows {
        let mut out = Rows::new();
        for i in self.items.iter().filter(|i| i.name == "Advanced Lighting") {
            let Some(s) = state(&i.own) else { continue };
            for scene in s.iter("AdvScene") {
                let name = self.scenes.get(text(scene, "scene_id")).map_or(text(scene, "name"), String::as_str);
                let at = format!("Scene {name}");
                if !both.contains(name) {
                    let lights: Vec<String> = scene.iter("AdvSceneMember").map(|m| format!("{} {}", self.said(number(m, "device_id")), member(m))).collect();
                    put(&mut out, &at, "Lighting scene", &if lights.is_empty() { "no lights in it".to_string() } else { lights.join("\n") });
                    continue;
                }
                // `off_toggle_id` points into a list of its own (the scenes that only switch off), never at a scene a
                // person sees: it is a yes or no, Composer's box "Default Off Toggle". A toggle scene comes first,
                // as on the controller. One line, in the words of the scene's own page.
                let second = match (self.scenes.get(text(scene, "toggle_id")), off_toggle(scene)) {
                    (Some(other), _) => format!("runs {other}"),
                    (None, true) => "turns the lights off".to_string(),
                    (None, false) => "does nothing".to_string(),
                };
                put(&mut out, &at, "A second press", &second);
                let seconds = |k: &str| format!("{} s", text(scene, k).parse::<f64>().unwrap_or(0.0) / 1000.0);
                let color = |k: &str| format!("#{}", text(scene, k));
                let mut own = vec![
                    ("Lock its lights", if yes(scene, "lock_loads") { "Yes".to_string() } else { "No".into() }),
                    ("The scene is active when", if text(scene, "track_mode") == "1" { "any of its lights matches".into() } else { "all its lights match".into() }),
                ];
                for (tag, what) in [("hold_rate_up", "Brighten from 0 to 100%"), ("hold_rate_down", "Dim from 100 to 0%")] {
                    own.push((what, seconds(tag)));
                }
                for (tag, what) in [
                    ("top_active_color", "Top button, color when active"), ("top_inactive_color", "Top button, color when not active"),
                    ("btm_active_color", "Bottom button, color when active"), ("btm_inactive_color", "Bottom button, color when not active"),
                    ("toggle_active_color", "Toggle button, color when active"), ("toggle_inactive_color", "Toggle button, color when not active"),
                ] {
                    own.push((what, color(tag)));
                }
                for (what, v) in own {
                    put(&mut out, &at, what, &v);
                }
                for m in scene.iter("AdvSceneMember") {
                    let exact = in_use(m);
                    out.entry((at.clone(), self.at(number(m, "device_id")))).or_default().push(Row { exact, shown: member(m) });
                }
            }
        }
        out
    }
    /// What the other agents keep, and by agent and name the number each thing has. See [`crate::kept`].
    fn agents(&self) -> (Vec<(String, crate::kept::Kept)>, HashMap<(String, String), String>) {
        let (mut out, mut ids) = (vec![], HashMap::new());
        for i in self.items.iter().filter(|i| i.kind == AGENT && i.name != "Advanced Lighting" && i.id != SCHEDULER && !i.file.contains("agent_scheduler") && !self.only.contains(&i.path)) {
            let Some(s) = state(&i.own) else { continue };
            let kept = crate::kept::read(&i.file, &s, &|id| self.said(id), &|d, v| self.variables.get(&(d, v)).cloned(), &|t| self.timers.get(t).cloned());
            for t in &kept.things { if let Some(id) = &t.id { ids.insert((i.path.clone(), t.name.clone()), id.clone()); } }
            out.push((i.path.clone(), kept));
        }
        (out, ids)
    }
    /// The values the variables made by hand have, by name. Scripts change them all day: said, not called a change.
    fn values(&self) -> BTreeMap<String, String> {
        self.root.child("variables").into_iter().flat_map(|v| v.children.iter()).filter(|v| v.attr("deviceid").and_then(|d| d.parse().ok()) == Some(VARIABLES))
            .map(|v| (v.attr("name").unwrap_or("").to_string(), v.text.trim().to_string())).collect()
    }
    fn schedules(&self) -> Rows {
        let mut out = Rows::new();
        for (name, e) in &self.schedules {
            let made_by = text(e, "creatorid");
            // An agent makes its own, with a time that differs on every controller (looking for updates at night).
            if self.items.iter().any(|i| i.kind == AGENT && made_by.parse() == Ok(i.id)) {
                continue;
            }
            let mut exact = plain(e, &["eventid", "description", "creatorid"]);
            if !matches!(made_by, "" | "0") {
                exact.push_str(&format!(", made by {}", self.at_text(made_by)));
            }
            out.entry(("Scheduler".into(), name.clone())).or_default().push(Row { exact, shown: when(e) });
        }
        out
    }

    /// A parameter of a step, with the ids in it turned into names.
    fn param(&self, device: i64, name: &str, v: &str) -> String {
        let n = name.to_lowercase();
        let owner = self.at(device);
        if n == "scene_id" && owner.ends_with("Advanced Lighting") {
            return self.scenes.get(v).cloned().unwrap_or_else(|| v.into());
        }
        if n == "id" && owner.ends_with("Timer") {
            return self.timers.get(v).cloned().unwrap_or_else(|| v.into());
        }
        if n.contains("device") || n == "room_id" || n == "roomid" {
            if let Some(p) = v.parse().ok().and_then(|i: i64| self.path.get(&i)) {
                return p.clone();
            }
        }
        v.to_string()
    }
    fn command(&self, c: &Element, device: i64) -> String {
        let var = |d: i64, v: &str| {
            v.trim().parse().ok().and_then(|v: i64| self.variables.get(&(d, v)).cloned()).unwrap_or_else(|| v.trim().to_string())
        };
        if c.child("deviceid").is_some() && c.child("variableid").is_some() {
            let d = number(c, "deviceid");
            return format!("{}[{} {}]", c.name, self.at(d), var(d, text(c, "variableid")));
        }
        if c.name == "param" && c.child("name").is_some() {
            if let Some(s) = c.find("value/static") {
                let name = text(c, "name");
                return format!("{name}={}", self.param(device, name, s.text.trim()));
            }
        }
        let mut out = c.name.clone();
        let mut attrs: Vec<_> = c.attrs.iter().collect();
        attrs.sort();
        for (k, v) in attrs {
            let v = match k.as_str() {
                "owneriditem" => match c.attr("owneridtype") {
                    Some("variable") => var(device, v),
                    Some("agent") => self.scenes.get(v).cloned().unwrap_or_else(|| v.clone()),
                    _ => v.clone(),
                },
                "deviceid" => self.at_text(v),
                "variableid" => var(c.attr("deviceid").and_then(|d| d.parse().ok()).unwrap_or(0), v),
                _ => v.clone(),
            };
            out.push_str(&format!(" {k}={v}"));
        }
        match c.name.as_str() {
            "deviceid" | "device" => out.push_str(&format!(" {}", self.at_text(&c.text))),
            "variableid" => {}
            _ if !c.text.trim().is_empty() => out.push_str(&format!(" {}", c.text.trim())),
            _ => {}
        }
        if !c.children.is_empty() {
            let inner: Vec<String> = c.children.iter().map(|x| self.command(x, device)).collect();
            out.push_str(&format!("({})", inner.join("; ")));
        }
        out
    }
    fn step(&self, s: &Element, depth: usize, say: &Sentences, exact: &mut String, shown: &mut String) {
        let device = number(s, "device");
        let body: Vec<String> = s.child("cmdcond").into_iter().flat_map(|c| c.children.iter()).map(|c| self.command(c, device)).collect();
        let on = text(s, "enabled");
        exact.push_str(&format!("{}{}|{}|{on}|{}\n", " ".repeat(depth), self.at(device), text(s, "type"), body.join("; ")));
        let display = text(s, "display");
        let off = if on.eq_ignore_ascii_case("false") || on == "0" { " (off)" } else { "" };
        let line = if display.is_empty() { format!("{}: {}", self.at(device), body.join("; ")) } else if text(s, "type") == "5" { display.to_string() } else { say.of(display, device) };
        shown.push_str(&format!("{}{line}{off}\n", "    ".repeat(depth)));
        for x in s.child("subitems").into_iter().flat_map(|c| c.children_named("codeitem")) {
            self.step(x, depth + 1, say, exact, shown);
        }
    }
    /// The names events have in the drivers.
    fn event_names(&self) -> HashMap<(i64, i64), String> {
        let mut out = HashMap::new();
        for i in &self.items {
            for e in i.own.child("devicedata").into_iter().flat_map(|d| d.iter("event")) {
                if !text(e, "name").is_empty() {
                    out.insert((i.id, number(e, "id")), text(e, "name").to_string());
                }
            }
        }
        out
    }
    /// The scripts, and the words for their events where somebody knows them.
    fn programs(&self) -> (Rows, HashMap<(String, String), String>) {
        let mut out = Rows::new();
        let mut words = HashMap::new();
        let names = self.event_names();
        let say = Sentences::new(&self.root, self.variables.iter().map(|(k, v)| (*k, v.clone())).collect(), self.scenes.iter().filter_map(|(k, v)| Some((k.trim().parse().ok()?, v.clone()))).collect());
        for e in self.root.child("event_mgr").into_iter().flat_map(|m| m.children.iter()) {
            let (device, id) = (number(e, "deviceid"), number(e, "eventid"));
            let owner = self.at(device);
            let what = if let Some(t) = self.items.iter().filter(|i| i.id == device && i.kind == AGENT).find_map(|i| state(&i.own).and_then(|s| crate::kept::events(&i.file, &s, &|r| self.said(r)).into_iter().find(|e| e.0 == id))) {
                Some(t.1)
            } else if device == SCHEDULER {
                self.schedules.iter().find(|s| number(&s.1, "eventid") == id).map(|s| s.0.clone())
            } else if device == VARIABLES {
                self.variables.get(&(device, id)).map(|n| format!("{n} changes"))
            } else if owner.ends_with("Timer") {
                self.timers.get(&(id % 100_000).to_string()).map(|n| format!("{n}, event {}", id / 100_000))
            } else {
                names.get(&(device, id)).or_else(|| self.events.get(&(owner.clone(), id))).cloned()
            };
            let what = what.unwrap_or_else(|| format!("Event {id}"));
            if let Some(t) = self.titles.get(&(device, id)) {
                words.insert((owner.clone(), what.clone()), t.clone());
            }
            for top in e.children_named("codeitem") {
                let (mut exact, mut shown) = (String::new(), String::new());
                for s in top.child("subitems").into_iter().flat_map(|c| c.children_named("codeitem")) {
                    self.step(s, 0, &say, &mut exact, &mut shown);
                }
                if !exact.is_empty() {
                    out.entry((owner.clone(), what.clone())).or_default().push(Row { exact, shown: redact::text(shown.trim_end()) });
                }
            }
        }
        (out, words)
    }

    /// The project root item's settings block (`<itemdata>`), where the project-wide settings and the
    /// Information tab live. There is one project root (kind 1).
    fn project_root_data(&self) -> Option<&Element> {
        self.items.iter().find(|i| i.kind == 1).and_then(|i| i.own.child("itemdata"))
    }
    /// The owner, the dealer and the installation notes — Composer's Information tab — kept in the
    /// project root under `project_info`. Only entries a person filled in; empty ones are left out so
    /// a project that never had an owner is no difference from one with an empty owner.
    fn information(&self) -> Rows {
        let mut out = Rows::new();
        let Some(info) = self.project_root_data().and_then(|d| d.child("project_info")) else { return out };
        for &(tab, entries) in INFO_TABS {
            let Some(at) = info.children.iter().find(|c| c.name == "tab" && c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(tab))) else { continue };
            for &name in entries {
                if let Some(e) = at.children.iter().find(|c| c.name == "entry" && c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(name))) {
                    let v = info_text(&e.text);
                    if !v.trim().is_empty() {
                        put(&mut out, tab, name, &v);
                    }
                }
            }
        }
        out
    }
    /// The project-wide settings Composer keeps in the root item's `<itemdata>`: where the house is, how
    /// it shows temperature and time, the colours new keypads get, and which networks may reach the
    /// controller. The project's own id and version, which change by themselves, are left out.
    fn project_settings(&self) -> Rows {
        let mut out = Rows::new();
        let Some(data) = self.project_root_data() else { return out };
        for &(field, section, label, kind) in PROJECT_SETTINGS {
            let raw = data.child_text(field).unwrap_or("").trim();
            if let Some((exact, shown)) = setting_value(kind, raw) {
                out.entry((section.to_string(), label.to_string())).or_default().push(Row { exact, shown });
            }
        }
        out
    }
}

/// Is this one of the settings there can be more or fewer of, because a person adds them?
fn made_by_hand(what: &str) -> bool {
    ["Preset ", "Color preset ", "Button "].iter().any(|p| what.starts_with(p))
}
/// A stored tag's key as words. These keys are a controller's own field names (`all_disabled_state`),
/// never something a person wrote, so Compare's "not judged" note shows them without the underscores
/// and the run-together case instead of as raw field names.
fn readable(key: &str) -> String {
    let spaced = key.trim().trim_matches('_').replace(['_', '-'], " ").to_lowercase();
    let spaced = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if spaced.is_empty() { key.trim().to_string() } else { spaced }
}
/// Stored values that differ and that no page of this program has a name for: said, not called a change.
fn not_judged(a: &HashMap<String, crate::stored::Stored>, b: &HashMap<String, crate::stored::Stored>, show: &dyn Fn(&str) -> String) -> Option<String> {
    let mut all: Vec<String> = a
        .iter()
        .filter_map(|(at, s)| {
            let o = b.get(at)?;
            let mut tags: Vec<String> = s.others.iter().filter(|(k, v)| o.others.get(*k).is_some_and(|w| w != *v)).map(|(k, _)| readable(k)).collect();
            tags.sort();
            tags.dedup();
            (!tags.is_empty()).then(|| format!("{} ({})", show(at), tags.join(", ")))
        })
        .collect();
    all.sort();
    all.dedup();
    let more = all.len().saturating_sub(4);
    all.truncate(4);
    let end = if more > 0 { format!(" and {more} more") } else { String::new() };
    (!all.is_empty()).then(|| format!("Also not the same, but this program does not know if a person set it: {}{end}.", all.join("; ")))
}

/// Every value below an element, as it is stored.
fn plain(e: &Element, not: &[&str]) -> String {
    let all = e.descendants().into_iter().filter(|x| x.children.is_empty() && !std::ptr::eq(*x, e) && !not.contains(&x.name.as_str()) && !x.text.trim().is_empty());
    all.map(|x| format!("{}={}", x.name, x.text.trim())).collect::<Vec<_>>().join(", ")
}
/// What one light has in a scene, without what is not in use: the agent keeps a color for a light that shows none, and a
/// level to compare with that it never compares. Those are nobody's setting; the agent itself refuses to change them.
fn in_use(m: &Element) -> String {
    let set = |e: &Element, k: &str| yes(e, k);
    let mut not = vec!["device_id"];
    if text(m, "track_level_tracking") != "3" { not.push("track_level") }
    if text(m, "track_color_tracking") != "1" { not.extend(["track_color_x", "track_color_y", "track_color_mode"]) }
    let mut own = m.clone();
    own.children.retain(|c| c.name != "all_elements");
    let mut out = vec![plain(&own, &not)];
    for e in m.iter("element") {
        // The rate of a color follows the one of the level on many lights.
        let mut not = vec!["colorRate"];
        if !set(e, "levelEnabled") { not.extend(["level", "levelRate", "levelPresetID"]) }
        if !set(e, "colorEnabled") { not.extend(["colorX", "colorY", "colorMode", "colorPresetID", "colorPresetOrigin", "colorHue", "colorSaturation", "colorTemperature"]) }
        out.push(plain(e, &not));
    }
    out.join(", then ")
}
/// The values that differ between two that read alike in words, each with a name a person knows.
fn only_differences(a: &str, b: &str) -> (String, String) {
    let word = |k: &str| match k {
        "ignore_ramp" => "Left out when the scene is dimmed".to_string(), "levelPresetID" => "Preset number".into(), "colorPresetID" => "Color preset number".into(), "colorPresetOrigin" => "Kind of color preset".into(), "colorMode" => "Kind of color".into(),
        "track_color_tracking" => "What counts as its color".into(), "track_color_x" | "colorX" => "Color, x".into(), "track_color_y" | "colorY" => "Color, y".into(), "track_color_mode" => "Kind of color that counts".into(),
        "levelEnabled" => "Changes the brightness".into(), "colorEnabled" => "Changes the color".into(), "locked" => "Locked".into(), "hidden" => "Hidden".into(), "user_hidden" => "Hidden from the people".into(), "category" => "Category".into(),
        k => { let mut t = String::new(); for c in k.chars() { if c == '_' { t.push(' ') } else if c.is_uppercase() && !t.is_empty() { t.push(' '); t.extend(c.to_lowercase()) } else { t.push(c) } } let mut c = t.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() }
    };
    let split = |t: &str| t.split(", ").map(|p| { let p = p.trim_start_matches("then "); let (k, v) = p.split_once('=').unwrap_or((p, "")); (k.to_string(), v.to_string()) }).collect::<Vec<_>>();
    let (x, y) = (split(a), split(b));
    let tell = |mine: &[(String, String)], other: &[(String, String)]| {
        let mut left = other.to_vec();
        let mut out = vec![];
        for p in mine { match left.iter().position(|q| q == p) { Some(n) => { left.remove(n); } None if !p.0.is_empty() => out.push(format!("{}: {}", word(&p.0), match p.1.as_str() { "True" => "Yes", "False" => "No", v => v })), None => {} } }
        out.join(", ")
    };
    (tell(&x, &y), tell(&y, &x))
}
/// Has this scene an off toggle of its own? No number, -1 and 65535 all mean none.
fn off_toggle(scene: &Element) -> bool {
    text(scene, "off_toggle_id").parse::<i64>().is_ok_and(|n| (0..65535).contains(&n))
}
fn yes(e: &Element, name: &str) -> bool {
    matches!(text(e, name), "1") || text(e, name).eq_ignore_ascii_case("true")
}
/// What a scene does with one light: "to 70% in 1 s".
fn member(m: &Element) -> String {
    let secs = |k: f64| format!("{} s", (k / 100.0).round() / 10.0);
    let ms = |e: &Element, name: &str| text(e, name).parse::<f64>().unwrap_or(0.0);
    let steps: Vec<String> = m
        .iter("element")
        .map(|e| {
            let mut s = vec![];
            if ms(e, "delay") > 0.0 { s.push(format!("after {}", secs(ms(e, "delay")))) }
            if yes(e, "levelEnabled") { s.push(format!("to {}% in {}", text(e, "level"), secs(ms(e, "levelRate")))) }
            if yes(e, "colorEnabled") { s.push(format!("color {}, {} in {}", text(e, "colorX"), text(e, "colorY"), secs(ms(e, "colorRate")))) }
            s.join(", ")
        })
        .filter(|s| !s.is_empty())
        .collect();
    let mut out = steps.join(", then ");
    if yes(m, "flash") { out.push_str(", and again from the start") }
    if out.is_empty() { out.push_str("nothing") }
    // What counts as "this scene is active" for this light. The last one is what every new light starts with.
    match text(m, "track_level_tracking") {
        "0" => out.push_str(", its brightness does not count for the scene"),
        "1" => out.push_str(", counts when it is off"),
        "2" => out.push_str(", counts when it is on"),
        "3" => out.push_str(&format!(", counts at {}%", text(m, "track_level"))),
        _ => {}
    }
    out
}
/// When a schedule runs: "10 min after sunset, every day".
fn when(e: &Element) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let none = Element::new("none");
    let (start, again) = (e.child("start").unwrap_or(&none), e.child("repeat").unwrap_or(&none));
    let (m, sun) = (number(start, "offset_minutes"), number(start, "offset"));
    let mut out = match sun {
        0 => format!("at {}:{:02} {}", (m / 60 + 11) % 12 + 1, m % 60, if m < 720 { "AM" } else { "PM" }),
        n => {
            let sun = if n == 1 { "sunrise" } else { "sunset" };
            match m { 0 => format!("at {sun}"), m => format!("{} min {} {sun}", m.abs(), if m < 0 { "before" } else { "after" }) }
        }
    };
    let every = |one: &str| match number(again, "rate") { 0 | 1 => format!("every {one}"), n => format!("every {n} {one}s") };
    let day = start.child("start_date").unwrap_or(&none);
    let mask = number(again, "daymask");
    out.push_str(&match number(again, "frequency") {
        0 => format!(", once on {}/{}/{}", number(day, "start_month"), number(day, "start_day"), number(day, "start_year")),
        1 => format!(", {}", every("day")),
        2 => {
            let days: Vec<&str> = DAYS.iter().enumerate().filter(|(n, _)| mask >> n & 1 == 1).map(|(_, d)| *d).collect();
            format!(", {} on {}", every("week"), if days.is_empty() || days.len() == 7 { "all days".into() } else { days.join(", ") })
        }
        3 => format!(", {}", every("month")),
        _ => format!(", {}", every("year")),
    });
    if number(start, "randomize") > 0 { out.push_str(&format!(", up to {} min off", number(start, "randomize"))) }
    if !yes(e, "enabled") { out.push_str(" (off)") }
    out
}

fn put(out: &mut Rows, at: &str, what: &str, value: &str) {
    let shown = if redact::is_secret(what) && !value.is_empty() { redact::HIDDEN.to_string() } else { redact::text(value) };
    out.entry((at.to_string(), what.to_string())).or_default().push(Row { exact: value.to_string(), shown });
}

/// Composer's Information tab, by the tab name the controller stores and the entry names under it.
/// The same shape [`crate`]'s system area writes (`project_info`). See [`Project::information`].
/// The System Report (`crate::report`) reads it too.
pub(crate) const INFO_TABS: &[(&str, &[&str])] = &[
    ("System Owner", &["Name", "Address", "Phone", "Email"]),
    ("Dealer", &["Name", "Address", "Phone", "Email", "Primary Contact", "Lead Installer", "Original Install Date", "Date of Last Update"]),
    ("Installation Notes", &["Notes"]),
];
/// How a setting's value is read out: text as it stands, a time zone with spaces, the temperature
/// scale, on/off, mains volts, a six-digit colour, or a number that has a name (finish, alignment,
/// size), or the allowed networks.
#[derive(Clone, Copy)]
pub(crate) enum Shown {
    Text,
    Zone,
    Scale,
    Bool,
    Volts,
    Color,
    Finish,
    Align,
    Size,
    Networks,
}
/// A project-wide setting: its field in `<itemdata>`, the section it sits under, the words a person
/// reads, and how its value is shown. The order here is the order the differences come out in.
/// See [`Project::project_settings`].
pub(crate) const PROJECT_SETTINGS: &[(&str, &str, &str, Shown)] = &[
    ("city_name", "Location", "City", Shown::Text),
    ("country_name", "Location", "Country", Shown::Text),
    ("zipcode", "Location", "Zip code", Shown::Text),
    ("latitude", "Location", "Latitude", Shown::Text),
    ("longitude", "Location", "Longitude", Shown::Text),
    ("timezone", "Location", "Time zone", Shown::Zone),
    ("scale", "Display", "Temperature scale", Shown::Scale),
    ("use_24hour_clock", "Display", "24-hour clock", Shown::Bool),
    ("nominal_voltage", "Centralized lighting", "Mains voltage", Shown::Volts),
    ("din_rail_c4_panel", "Centralized lighting", "DIN rail C4 panel", Shown::Bool),
    ("din_rail_arc_fault", "Centralized lighting", "DIN rail arc fault", Shown::Bool),
    ("top_on", "Default LED colours", "Top button, on", Shown::Color),
    ("top_off", "Default LED colours", "Top button, off", Shown::Color),
    ("bottom_on", "Default LED colours", "Bottom button, on", Shown::Color),
    ("bottom_off", "Default LED colours", "Bottom button, off", Shown::Color),
    ("toggle_on", "Default LED colours", "Toggle button, on", Shown::Color),
    ("toggle_off", "Default LED colours", "Toggle button, off", Shown::Color),
    ("backlight", "Default LED colours", "Backlight", Shown::Color),
    ("keycap_finish", "Default engraving", "Button finish", Shown::Finish),
    ("text_alignment", "Default engraving", "Alignment", Shown::Align),
    ("text_size", "Default engraving", "Text size", Shown::Size),
    ("lux_keycap_finish", "Default engraving", "Lux button finish", Shown::Finish),
    ("lux_text_alignment", "Default engraving", "Lux alignment", Shown::Align),
    ("lux_text_size", "Default engraving", "Lux text size", Shown::Size),
    ("cidr_rules", "Allowed networks", "Networks that may reach the controller", Shown::Networks),
];
/// The keypad button finishes, by the number the controller keeps. The same list the system area shows.
const FINISH: &[(&str, &str)] = &[
    ("0", "White"), ("1", "Light Almond"), ("2", "Ivory"), ("3", "Brown"), ("4", "Black"), ("5", "Aluminum"), ("6", "Snow White"), ("7", "Biscuit"),
    ("8", "Midnight Black"), ("9", "Gray"), ("10", "Stone Gray"), ("11", "Light Gray"), ("12", "Taupe"), ("13", "Coffee"),
];
const ALIGNMENT: &[(&str, &str)] = &[("0", "Center"), ("1", "Left"), ("2", "Right")];
const TEXT_SIZE: &[(&str, &str)] = &[("0", "Standard"), ("1", "Large"), ("2", "Standard, contemporary"), ("3", "Large, contemporary"), ("4", "Standard, Lux"), ("5", "Large, Lux")];

/// A setting's value for matching (first) and for reading (second); `None` when nothing is set, so an
/// unset setting is no difference from a missing one. The allowed networks are always told, even empty.
pub(crate) fn setting_value(kind: Shown, raw: &str) -> Option<(String, String)> {
    let raw = raw.trim();
    let named = |all: &[(&str, &str)]| all.iter().find(|c| c.0 == raw).map(|c| c.1.to_string()).unwrap_or_else(|| raw.to_string());
    match kind {
        Shown::Networks if raw.is_empty() => Some((String::new(), "no limit (every network may reach it)".into())),
        Shown::Networks => Some((raw.to_string(), raw.replace(':', "\n"))),
        _ if raw.is_empty() => None,
        Shown::Text => Some((raw.to_string(), raw.to_string())),
        Shown::Zone => Some((raw.to_string(), raw.replace('_', " "))),
        Shown::Scale => {
            let c = raw.to_ascii_uppercase();
            let s = match c.as_str() { "CELSIUS" => "Celsius", "FAHRENHEIT" => "Fahrenheit", _ => raw };
            Some((c, s.to_string()))
        }
        Shown::Bool => {
            let yes = matches!(raw.to_ascii_lowercase().as_str(), "true" | "1" | "on");
            Some((if yes { "true".into() } else { "false".into() }, if yes { "Yes".into() } else { "No".into() }))
        }
        Shown::Volts if raw == "0" => None,
        Shown::Volts => Some((raw.to_string(), format!("{raw} V"))),
        Shown::Color => {
            let c = raw.trim_start_matches('#').to_ascii_lowercase();
            Some((c.clone(), format!("#{c}")))
        }
        Shown::Finish => Some((raw.to_string(), named(FINISH))),
        Shown::Align => Some((raw.to_string(), named(ALIGNMENT))),
        Shown::Size => Some((raw.to_string(), named(TEXT_SIZE))),
    }
}
/// The Information tab keeps line ends as words. Read them back.
pub(crate) fn info_text(text: &str) -> String {
    text.replace("{CR}{LF}", "\n").replace("{LF}", "\n").replace("{CR}", "\n").replace("\r\n", "\n")
}

/// The kinds that are compared, and what a person calls them.
pub const KINDS: &[(&str, &str)] = &[
    ("drivers", "Rooms and devices"),
    ("connections", "Connections"),
    ("addresses", "Network addresses"),
    ("variables", "Variables"),
    ("settings", "Device settings"),
    ("scenes", "Lighting scenes"),
    ("schedules", "Schedules"),
    ("programs", "Programming"),
    ("agents", "Agents"),
    ("information", "Owner, dealer and notes"),
    ("project", "Project settings"),
];

/// Every difference between two projects, and how much is the same.
pub fn compare(mut a: Project, mut b: Project) -> Value {
    let told = b.follow(&a);
    let there: HashSet<&str> = b.items.iter().map(|i| i.path.as_str()).collect();
    a.only = a.items.iter().filter(|i| !there.contains(i.path.as_str())).map(|i| i.path.clone()).collect();
    // Room and name are enough, as long as they mean one thing.
    let calls: Vec<(String, String, String)> = b.calls().into_iter().chain(a.calls()).collect();
    let mut owners: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (_, said, owner) in &calls {
        owners.entry(said).or_default().insert(owner);
    }
    let say: HashMap<String, String> = calls.iter().filter(|c| owners[c.1.as_str()].len() == 1).map(|c| (c.0.clone(), c.1.clone())).collect();
    (a.say, b.say) = (say.clone(), say.clone());
    let called: HashMap<(String, i64), String> = [&a, &b].into_iter().flat_map(|p| p.event_names().into_iter().map(|((d, e), n)| ((p.at(d), e), n)).collect::<Vec<_>>()).collect();
    (a.events, b.events) = (called.clone(), called);
    let show = |s: &str| say.get(s).cloned().unwrap_or_else(|| s.trim_end_matches(" [proxy]").to_string());

    let mut readonly = a.readonly();
    readonly.extend(b.readonly());
    let (left, right) = (a.filled(), b.filled());
    let both: HashSet<String> = left.intersection(&right).cloned().collect();
    // Of the devices that are in both.
    let without = |has: &HashSet<String>, p: &Project| has.iter().filter(|x| !both.contains(*x) && p.path.values().any(|y| y == *x)).count();
    let mut notes: Vec<String> = [("first", without(&right, &a)), ("second", without(&left, &b))]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(which, n)| format!("The {which} one holds no settings for {n} device{}, so these settings are not compared.", if n == 1 { "" } else { "s" }))
        .collect();
    let scenes: HashSet<String> = { let names = |p: &Project| p.scenes.values().cloned().collect::<HashSet<String>>(); names(&a).intersection(&names(&b)).cloned().collect() };
    let (stored_a, stored_b) = (a.stored(), b.stored());
    notes.extend(not_judged(&stored_a, &stored_b, &show));
    let ((agents_a, ids_a), (mut agents_b, ids_b)) = (a.agents(), b.agents());
    // The same number and another name: the same thing, renamed. Told once, then compared under its old name.
    let mut told = told;
    if b.numbered {
        for (at, kept) in &mut agents_b {
            for t in &mut kept.things {
                let key = (at.clone(), t.name.clone());
                if t.id.is_none() || ids_a.contains_key(&key) { continue }
                let Some(old) = ids_a.iter().find(|(k, id)| k.0 == *at && Some(*id) == t.id.as_ref() && !ids_b.contains_key(*k)).map(|(k, _)| k.1.clone()) else { continue };
                told.push(json!({ "kind": "agents", "where": at.as_str(), "what": "Name", "state": "renamed", "a": old, "b": t.name }));
                t.name = old;
            }
        }
    }
    {
        let others = |l: &[(String, crate::kept::Kept)]| l.iter().map(|(at, k)| (at.clone(), crate::stored::Stored { others: k.others.clone(), ..Default::default() })).collect::<HashMap<_, _>>();
        notes.extend(not_judged(&others(&agents_a), &others(&agents_b), &show));
        let (x, y) = (a.values(), b.values());
        let mut differ: Vec<String> = x.iter().filter_map(|(n, v)| y.get(n).filter(|w| *w != v).map(|w| { let s = |t: &str| { let t = redact::text(t); if t.is_empty() { "empty".to_string() } else { t.chars().take(40).collect() } }; format!("{n} ({} and {})", s(v), s(w)) })).collect();
        let more = differ.len().saturating_sub(6);
        differ.truncate(6);
        if !differ.is_empty() { notes.push(format!("Scripts change the values of variables all day, so these are not counted: {}{}.", differ.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() })) }
    }
    let agent_rows = |l: &[(String, crate::kept::Kept)], other: &[(String, crate::kept::Kept)]| {
        let mut out = Rows::new();
        for (at, k) in l {
            // An agent that was never opened has nothing stored: its defaults are nobody's change.
            let there = other.iter().find(|o| o.0 == *at).map(|o| &o.1);
            for t in &k.things {
                let loose = t.id.is_none();
                if there.is_none_or(|o| loose && !o.things.iter().any(|x| x.id.is_none() && x.name == t.name)) { continue }
                put(&mut out, at, &t.name, &t.shown);
            }
        }
        out
    };
    let rows = |p: &Project, kind: &str| match kind {
        "drivers" => (p.drivers(), HashMap::new()),
        "connections" => (p.connections(), HashMap::new()),
        "addresses" => (p.addresses(), HashMap::new()),
        "variables" => (p.variables(), HashMap::new()),
        "settings" => {
            let mut rows = p.settings(&readonly, &both);
            let (mine, other) = if std::ptr::eq(p, &a) { (&stored_a, &stored_b) } else { (&stored_b, &stored_a) };
            for (at, s) in mine {
                let Some(o) = other.get(at) else { continue };
                for (what, v) in &s.settings {
                    // A newer controller or driver keeps settings an older one never had: that is nobody's change. A preset, a
                    // button and a color are made by a person.
                    if o.settings.contains_key(what) || (!o.settings.is_empty() && made_by_hand(what)) {
                        rows.entry((at.clone(), what.clone())).or_default().push(Row { exact: v.exact.clone(), shown: v.shown.clone() });
                    }
                }
            }
            (rows, HashMap::new())
        }
        "scenes" => (p.scenes(&scenes), HashMap::new()),
        "schedules" => (p.schedules(), HashMap::new()),
        "agents" => (if std::ptr::eq(p, &a) { agent_rows(&agents_a, &agents_b) } else { agent_rows(&agents_b, &agents_a) }, HashMap::new()),
        "information" => (p.information(), HashMap::new()),
        "project" => (p.project_settings(), HashMap::new()),
        _ => p.programs(),
    };
    // What every controller has by itself (its music, its agents) has a number up here.
    let own: Vec<String> = b.items.iter().filter(|i| i.id >= 100_000).map(|i| i.path.clone()).collect();
    let mut kinds = Vec::new();
    let mut out = Vec::new();
    for (kind, label) in KINDS {
        let ((x, mut words), (mut y, more)) = (rows(&a, kind), rows(&b, kind));
        for (k, v) in more {
            words.entry(k).or_insert(v);
        }
        let count = |r: &Rows| r.values().map(Vec::len).sum::<usize>();
        let (left, right) = (count(&x), count(&y));
        let (mut same, before) = (0usize, out.len());
        for t in told.iter().filter(|t| t["kind"] == *kind) {
            let mut t = t.clone();
            for k in ["where", "a", "b"] {
                t[k] = json!(show(t[k].as_str().unwrap_or("")));
            }
            out.push(t);
        }
        let mut diff = |key: &(String, String), l: Vec<Row>, r: Vec<Row>| {
            let state = if l.is_empty() { "added" } else if r.is_empty() { "removed" } else { "changed" };
            // One against one is a change; anything else is told apart line by line. Where the words
            // for two different things are the same, what is stored tells them apart.
            let join = |v: &[Row], f: fn(&Row) -> &str| v.iter().map(f).collect::<Vec<_>>().join("\n");
            let (mut p, mut q) = (join(&l, |r| &r.shown), join(&r, |r| &r.shown));
            if p == q && matches!(*kind, "scenes" | "schedules") {
                (p, q) = only_differences(&join(&l, |r| &r.exact), &join(&r, |r| &r.exact));
            }
            let mut row = json!({ "kind": kind, "where": show(&key.0), "what": words.get(key).cloned().unwrap_or_else(|| show(&key.1)), "state": state, "a": p, "b": q });
            if state == "added" && (own.contains(&key.0) || *kind == "connections" && r.iter().all(|r| own.iter().any(|o| r.exact.contains(&format!(" to {o}, connection "))))) { row["of_the_controller"] = json!(true) }
            out.push(row);
        };
        for (key, mut l) in x {
            let mut r = y.remove(&key).unwrap_or_default();
            l.retain(|v| match r.iter().position(|w| w.exact == v.exact) {
                Some(n) => {
                    r.remove(n);
                    same += 1;
                    false
                }
                None => true,
            });
            if !l.is_empty() || !r.is_empty() {
                diff(&key, l, r);
            }
        }
        for (key, r) in y {
            diff(&key, vec![], r);
        }
        kinds.push(json!({ "kind": kind, "label": label, "a": left, "b": right, "same": same, "differences": out.len() - before }));
    }
    json!({ "same": out.is_empty(), "count": out.len(), "kinds": kinds, "notes": notes, "differences": out })
}

/// `compare`: two projects, each `"live"` (the controller now) or the name of a backup.
pub async fn run(ctx: &Ctx, args: &Args) -> AreaResult {
    let (a, b) = (args.str("a")?.to_string(), args.str_or("b", "live")?.to_string());
    let limit = args.i64_or("limit", 5000)?.clamp(1, 50_000) as usize;
    let left = crate::backup::project_xml(ctx, &a).await?;
    let right = crate::backup::project_xml(ctx, &b).await?;
    let only = args.opt_str("kind")?.map(str::to_string);
    // Events in the words of the program: the open project knows them.
    let mut titles: HashMap<(i64, i64), String> = HashMap::new();
    if a == "live" || b == "live" {
        titles = c4_area_find::words(ctx).await.map(|w| w.into_iter().map(|(k, (t, _))| (k, t)).collect()).unwrap_or_default();
    }
    let live = [a == "live", b == "live"];
    let said = [&a, &b].map(|n| if n == "live" { titles.clone() } else { crate::backup::titles_of(ctx, n) });
    // What a driver only shows about itself is no setting. The driver files of a backup say which these are.
    let mut known = Readings::new();
    let mut read_files: HashSet<String> = HashSet::new();
    for name in [&a, &b].into_iter().filter(|n| *n != "live") {
        for (file, bytes) in crate::backup::drivers_of(ctx, name) {
            if read_files.insert(file.to_lowercase()) {
                known.extend(readings(&file, &bytes));
            }
        }
    }
    let failed = |e: tokio::task::JoinError| c4_ctx::AreaError::internal(e.to_string());
    // A big project is a few million characters: not on a thread that others wait for.
    let (mut x, y) = tokio::task::spawn_blocking(move || -> AreaResult<(Project, Project)> {
        let read = |x: &str| Element::parse(x).map_err(|e| c4_ctx::AreaError::bad_request(format!("This project file is damaged: {e}")));
        let (mut x, mut y) = (Project::new(read(&left)?), Project::new(read(&right)?));
        for (p, t) in [&mut x, &mut y].into_iter().zip(said) {
            p.titles = t;
        }
        Ok((x, y))
    })
    .await
    .map_err(failed)??;
    // For the drivers no backup holds, the controller itself says it (one question for each kind of driver).
    if live[0] || live[1] {
        let mut ask: Vec<String> = x.files_with_settings().union(&y.files_with_settings()).filter(|f| !read_files.contains(*f)).cloned().collect();
        ask.sort();
        if !ask.is_empty() {
            let d = ctx.director().await?;
            for file in ask {
                if let Ok(r) = d.get_project_c4i(Some(&file)).await {
                    if let Some(data) = r.root.find(".//devicedata") {
                        known.extend(shown_only(&file, &c4_ctx::c4_core::drivers::parse_devicedata(data, &file)));
                    }
                }
            }
        }
    }
    x.readings = known;
    let mut v = tokio::task::spawn_blocking(move || compare(x, y)).await.map_err(failed)?;
    if let Some(list) = v["differences"].as_array_mut() {
        list.retain(|d| only.as_deref().is_none_or(|k| d["kind"] == k));
        list.truncate(limit);
    }
    (v["a"], v["b"]) = (json!(a), json!(b));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up project. `base` moves every id, `lamp` is what the lamp is called.
    fn sample(base: i64, lamp: &str, level: &str, pass: &str) -> String {
        let (room, dev, tv) = (base + 1, base + 2, base + 3);
        format!(
            r#"<currentstate><systemitems><item><id>1</id><name>Example {base}</name><type>1</type><subitems>
            <item><id>{room}</id><name>Den</name><type>8</type><subitems>
              <item><id>{dev}</id><name>{lamp}</name><type>6</type><itemdata><config_data_file>lamp.c4z</config_data_file></itemdata>
                <state>&lt;s&gt;&lt;property&gt;&lt;name&gt;Password&lt;/name&gt;&lt;value&gt;{pass}&lt;/value&gt;&lt;/property&gt;&lt;/s&gt;</state>
                <devicedata><events><event><id>5</id><name>Turned On</name></event></events></devicedata></item>
              <item><id>{tv}</id><name>TV</name><type>6</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item>
            </subitems></item></subitems></item></systemitems>
            <variables><variable deviceid="{dev}" variableid="7" name="Level" type="1"/></variables>
            <bindings><boundbinding><deviceid>{dev}</deviceid><bindingid>1</bindingid><bound><deviceid>{tv}</deviceid><bindingid>2</bindingid><boundclass>RELAY</boundclass></bound></boundbinding></bindings>
            <event_mgr><event><deviceid>{dev}</deviceid><eventid>5</eventid><codeitem><id>0</id><subitems><codeitem><id>9</id><device>{tv}</device><type>1</type><enabled>True</enabled>
              <display>#!"Set the NAME to {{V}} and {level}";V="VNAME:{dev},7"</display><cmdcond><devicecommand><command>SET_LEVEL</command><params><param><name>LEVEL</name><value type="INT"><static>{level}</static></value></param></params></devicecommand></cmdcond></codeitem></subitems></codeitem></event></event_mgr></currentstate>"#
        )
    }
    fn p(x: &str) -> Project {
        Project::new(Element::parse(x).unwrap())
    }

    #[test]
    fn other_ids_are_no_difference() {
        let r = compare(p(&sample(100, "Lamp", "5", "a")), p(&sample(900, "Lamp", "5", "a")));
        assert_eq!(r["same"], true, "{r:#}");
        assert_eq!(r["kinds"][1]["same"], 1);
        assert_eq!(r["kinds"][7]["same"], 1);
    }

    #[test]
    fn a_changed_step_and_a_changed_password() {
        let r = compare(p(&sample(100, "Lamp", "5", "zebra1")), p(&sample(100, "Lamp", "7", "zebra2")));
        let d = r["differences"].as_array().unwrap();
        assert_eq!(d.len(), 2, "{r:#}");
        assert_eq!((&d[0]["what"], &d[0]["a"], &d[0]["state"]), (&json!("Password"), &json!("[hidden]"), &json!("changed")));
        assert_eq!((&d[1]["where"], &d[1]["what"], &d[1]["b"]), (&json!("Den > Lamp"), &json!("Turned On"), &json!("Set the Den->TV to Den->Lamp->Level and 7")));
        assert!(!r.to_string().contains("zebra"));
    }

    /// Told once. In a project that was built again nobody can know that it is the same lamp.
    #[test]
    fn a_renamed_lamp_is_known_again() {
        let r = compare(p(&sample(100, "Lamp", "5", "a")), p(&sample(100, "Big Lamp", "5", "a")));
        assert_eq!(r["differences"], json!([{ "kind": "drivers", "where": "Den > Lamp", "what": "Name", "state": "renamed", "a": "Lamp", "b": "Big Lamp" }]), "{r:#}");
        let r = compare(p(&sample(100, "Lamp", "5", "a")), p(&sample(900, "Big Lamp", "5", "a")));
        let states: Vec<&str> = r["differences"].as_array().unwrap().iter().filter(|d| d["kind"] == "drivers").filter_map(|d| d["state"].as_str()).collect();
        assert_eq!(states, ["removed", "added"]);
    }

    #[test]
    fn a_lamp_in_another_room_and_one_that_is_gone() {
        let (was, rest) = (sample(100, "Lamp", "5", "a"), "<item><id>150</id><name>Hall</name><type>8</type><subitems/></item></subitems></item></systemitems>");
        let two = |x: &str| x.replace("</subitems></item></systemitems>", rest);
        let lamp = { let a = was.find("<item><id>102").unwrap(); &was[a..a + was[a..].find("</item>").unwrap() + 7] };
        let moved = two(&was.replace(lamp, "")).replace("<name>Hall</name><type>8</type><subitems/>", &format!("<name>Hall</name><type>8</type><subitems>{lamp}</subitems>"));
        let r = compare(p(&two(&was)), p(&moved));
        assert_eq!(r["differences"], json!([{ "kind": "drivers", "where": "Den > Lamp", "what": "Place", "state": "moved", "a": "Den", "b": "Hall" }]), "{r:#}");
        // Gone: its settings go with it, its connection and its script are told.
        let r = compare(p(&two(&was)), p(&two(&was.replace(lamp, ""))));
        let d: Vec<(&str, &str)> = r["differences"].as_array().unwrap().iter().map(|d| (d["kind"].as_str().unwrap(), d["state"].as_str().unwrap())).collect();
        assert!(d.contains(&("drivers", "removed")) && !d.iter().any(|d| d.0 == "settings"), "{r:#}");
    }

    /// A house as a plan writes it, and the same one on a controller: that filled in what is its own.
    #[test]
    fn what_a_controller_adds_is_nobodys_change() {
        let agents = |file: &str, more: &str| format!(
            r#"<item><id>50</id><name>Update Manager</name><type>9</type><itemdata><config_data_file>{file}</config_data_file></itemdata></item>
            <item><id>51</id><name>Scheduler</name><type>9</type><itemdata><config_data_file>control4_agent_scheduler.c4i</config_data_file></itemdata>
              <state_values><value name="entry_data">&lt;entries&gt;&lt;entry&gt;&lt;eventid&gt;1&lt;/eventid&gt;&lt;description&gt;Outside on&lt;/description&gt;&lt;creatorid&gt;0&lt;/creatorid&gt;&lt;/entry&gt;{more}&lt;/entries&gt;</value></state_values></item></subitems></item></systemitems>"#
        );
        let whole = |state: bool, tail: String| {
            let s = sample(100, "Lamp", "5", "a").replace("</subitems></item></systemitems>", &tail);
            if state { s } else { let (x, y) = (s.find("<state>").unwrap(), s.find("</state>").unwrap() + 8); format!("{}{}", &s[..x], &s[y..]) }
        };
        let night = "&lt;entry&gt;&lt;eventid&gt;2&lt;/eventid&gt;&lt;description&gt;Look for updates&lt;/description&gt;&lt;creatorid&gt;50&lt;/creatorid&gt;&lt;/entry&gt;";
        let (plan, live) = (whole(false, agents("control4_agent_updatemanager.c4i", "")), whole(true, agents("Update Manager.c4i", night)));
        for (a, b, which) in [(&plan, &live, "first"), (&live, &plan, "second")] {
            let r = compare(p(a), p(b));
            assert_eq!((&r["differences"], &r["notes"]), (&json!([]), &json!([format!("The {which} one holds no settings for 1 device, so these settings are not compared.")])), "{r:#}");
        }
        // A schedule of the person's is still told.
        let r = compare(p(&live), p(&live.replace("Outside on", "Outside off")));
        assert!(r["count"].as_u64() > Some(0) && r["notes"] == json!([]), "{r:#}");
    }

    /// What a driver only shows (its last command) is new after every key press. The project file of a controller
    /// does not mark it, the driver's own file does.
    #[test]
    fn what_a_driver_only_shows_is_no_setting() {
        let with = |last: &str, speed: &str| sample(100, "Lamp", "5", "a").replace(
            "&lt;s&gt;",
            &format!("&lt;s&gt;&lt;property&gt;&lt;name&gt;Last Command&lt;/name&gt;&lt;value&gt;{last}&lt;/value&gt;&lt;/property&gt;&lt;property&gt;&lt;name&gt;Speed&lt;/name&gt;&lt;value&gt;{speed}&lt;/value&gt;&lt;/property&gt;"),
        );
        let file = b"<devicedata><name>Lamp</name><config><properties><property><name>Last Command</name><type>STRING</type><readonly>true</readonly></property><property><name>Speed</name><type>STRING</type><readonly>false</readonly></property></properties></config></devicedata>";
        let known = readings("Lamp.c4z.c4i", file);
        assert_eq!(known, Readings::from([("lamp.c4z.c4i".to_string(), "Last Command".to_string())]));
        let pair = |speed: &str, known: &Readings| {
            let (mut a, b) = (p(&with("ON", "slow")), p(&with("SET_BUTTON_COLOR: BUTTON_ID = 2", speed)));
            a.readings = known.iter().map(|(_, n)| ("lamp.c4z".to_string(), n.clone())).collect();
            compare(a, b)
        };
        // Nobody told which settings are readings: the old answer, one line.
        assert_eq!(pair("slow", &Readings::new())["count"], 1);
        let r = pair("slow", &known);
        assert_eq!((&r["same"], &r["count"]), (&json!(true), &json!(0)), "{r:#}");
        // A setting a person filled in is still told, and only that one.
        let r = pair("fast", &known);
        assert_eq!(r["differences"], json!([{ "kind": "settings", "where": "Den > Lamp", "what": "Speed", "state": "changed", "a": "slow", "b": "fast" }]), "{r:#}");
    }

    /// Composer's box "Default Off Toggle": the number points into a list of its own, so it is a yes or no.
    #[test]
    fn the_second_press_of_a_scene() {
        let house = |toggle: &str, off: &str| {
            let scene = |id: i64, name: &str, more: &str| format!("&lt;AdvScene&gt;&lt;scene_id&gt;{id}&lt;/scene_id&gt;&lt;name&gt;{name}&lt;/name&gt;{more}&lt;/AdvScene&gt;");
            let agent = format!(
                "<item><id>60</id><name>Advanced Lighting</name><type>9</type><itemdata><config_data_file>control4_agent_advanced_lighting.c4i</config_data_file></itemdata><state>&lt;State&gt;{}{}&lt;/State&gt;</state></item></subitems></item></systemitems>",
                scene(0, "Welcome", "&lt;toggle_id&gt;65535&lt;/toggle_id&gt;"),
                scene(2, "Dinner", &format!("&lt;toggle_id&gt;{toggle}&lt;/toggle_id&gt;{off}")),
            );
            sample(100, "Lamp", "5", "a").replace("</subitems></item></systemitems>", &agent)
        };
        let off = |n: i64| format!("&lt;off_toggle_id&gt;{n}&lt;/off_toggle_id&gt;");
        let second = |a: String, b: String| {
            let r = compare(p(&a), p(&b));
            let d = r["differences"].as_array().unwrap().clone();
            assert!(d.len() <= 1, "{r:#}");
            d.first().map(|d| format!("{} | {} | {} -> {}", d["where"].as_str().unwrap(), d["what"].as_str().unwrap(), d["a"].as_str().unwrap(), d["b"].as_str().unwrap()))
        };
        // No number, 65535 and -1 all mean that there is none.
        assert_eq!(second(house("65535", ""), house("65535", &off(65535))), None);
        assert_eq!(second(house("65535", ""), house("65535", &off(-1))), None);
        // It was invisible: the number 7 is no scene a person sees.
        assert_eq!(second(house("65535", ""), house("65535", &off(7))).as_deref(), Some("Scene Dinner | A second press | does nothing -> turns the lights off"));
        // Another number of the same kind is the same answer.
        assert_eq!(second(house("65535", &off(7)), house("65535", &off(9))), None);
        assert_eq!(second(house("65535", &off(7)), house("0", "")).as_deref(), Some("Scene Dinner | A second press | turns the lights off -> runs Welcome"));
    }

    /// Seen by the checker: a light that comes on at 60 instead of 100, a room that mutes, a scene that locks its lights:
    /// "No differences".
    #[test]
    fn what_devices_rooms_and_scenes_keep_is_compared() {
        let house = |rate: i64, mute: &str, lock: &str, seen: &str| {
            let lamp = format!("<item><id>103</id><name>Cans</name><type>7</type><itemdata><config_data_file>light_v2.c4i</config_data_file></itemdata><state>&lt;State&gt;&lt;HOLD_RATE_UP&gt;{rate}&lt;/HOLD_RATE_UP&gt;&lt;last_known_state&gt;{seen}&lt;/last_known_state&gt;&lt;odd&gt;{seen}&lt;/odd&gt;&lt;/State&gt;</state></item>");
            let agent = format!("<item><id>60</id><name>Advanced Lighting</name><type>9</type><state>&lt;State&gt;&lt;AdvScene&gt;&lt;scene_id&gt;2&lt;/scene_id&gt;&lt;name&gt;Dinner&lt;/name&gt;&lt;lock_loads&gt;{lock}&lt;/lock_loads&gt;&lt;/AdvScene&gt;&lt;/State&gt;</state></item>");
            p(&format!("<currentstate><systemitems><item><id>1</id><name>House</name><type>1</type><subitems>{agent}<item><id>101</id><name>Den</name><type>8</type><state>&lt;RoomDeviceData&gt;&lt;MuteWhenPaused&gt;{mute}&lt;/MuteWhenPaused&gt;&lt;/RoomDeviceData&gt;</state><subitems><item><id>102</id><name>Cans</name><type>6</type><subitems>{lamp}</subitems></item></subitems></item></subitems></item></systemitems></currentstate>"))
        };
        let r = compare(house(5000, "False", "False", "on"), house(2000, "True", "True", "on"));
        let d: Vec<String> = r["differences"].as_array().unwrap().iter().map(|d| ["where", "what", "a", "b"].map(|k| d[k].as_str().unwrap()).join(" | ")).collect();
        assert_eq!(d, ["Den | Mute When Paused | No | Yes", "Den > Cans | Hold Ramp Rate Up | 5 s | 2 s", "Scene Dinner | Lock its lights | No | Yes"], "{r:#}");
        // What a device reports is no difference. A value nobody here knows is said, but not called a change.
        let r = compare(house(5000, "False", "False", "on"), house(5000, "False", "False", "off"));
        assert_eq!((&r["same"], &r["notes"]), (&json!(true), &json!(["Also not the same, but this program does not know if a person set it: Den > Cans (odd)."])), "{r:#}");
    }

    /// The "not judged" note names a controller's own fields as words, not raw `snake_case` identifiers.
    #[test]
    fn raw_field_names_in_a_note_are_shown_as_words() {
        assert_eq!(readable("all_disabled_state"), "all disabled state");
        assert_eq!(readable("all_enabled_state"), "all enabled state");
        assert_eq!(readable("odd"), "odd");
        assert_eq!(readable("WAKE-mode"), "wake mode");
    }

    #[test]
    fn scenes_and_schedules_in_words() {
        let m = Element::parse("<AdvSceneMember><device_id>4</device_id><flash>False</flash><all_elements><element><delay>0</delay><levelEnabled>True</levelEnabled><levelRate>1500</levelRate><level>70</level><colorEnabled>False</colorEnabled></element></all_elements></AdvSceneMember>").unwrap();
        assert_eq!(member(&m), "to 70% in 1.5 s");
        let e = |o: i64, m: i64, f: i64, mask: i64| when(&Element::parse(&format!("<entry><enabled>True</enabled><start><offset>{o}</offset><offset_minutes>{m}</offset_minutes><start_date/></start><repeat><frequency>{f}</frequency><rate>1</rate><daymask>{mask}</daymask></repeat></entry>")).unwrap());
        assert_eq!((e(2, 10, 1, 0), e(1, 0, 1, 0), e(0, 405, 2, 62), e(0, 780, 1, 0)), ("10 min after sunset, every day".into(), "at sunrise, every day".into(), "at 6:45 AM, every week on Mon, Tue, Wed, Thu, Fri".into(), "at 1:00 PM, every day".into()));
    }

    /// Seen by the judge: the Owner, the Installation Notes, the city, the units, the clock and the
    /// default LED colours differ between a backup and the controller, and Compare said "No differences".
    #[test]
    fn project_settings_and_the_information_tab_are_compared() {
        let house = |city: &str, scale: &str, clock: &str, color: &str, owner: &str, notes: &str| {
            p(&format!(
                r#"<currentstate><systemitems><item><id>1</id><name>Example</name><type>1</type>
                <itemdata><city_name>{city}</city_name><scale>{scale}</scale><use_24hour_clock>{clock}</use_24hour_clock><top_on>{color}</top_on>
                <project_info><tab name="System Owner" position="FIRST"><entry name="Name" type="STRING" default="">{owner}</entry></tab>
                <tab name="Installation Notes" position="LAST"><entry name="Notes" type="TEXT" default="">{notes}</entry></tab></project_info></itemdata>
                <subitems/></item></systemitems></currentstate>"#
            ))
        };
        // The same project: nothing.
        let same = compare(house("Springfield", "FAHRENHEIT", "False", "0000ff", "", ""), house("Springfield", "FAHRENHEIT", "False", "0000ff", "", ""));
        assert_eq!(same["same"], true, "{same:#}");
        // The judge's six changes: city, temperature, clock, the default LED colour, the owner and the notes.
        let r = compare(house("Springfield", "FAHRENHEIT", "False", "0000ff", "", ""), house("Shelbyville", "CELSIUS", "True", "ff0000", "Pat Example", "Fixed the dimmer"));
        let mut got: Vec<String> = r["differences"].as_array().unwrap().iter().map(|d| ["kind", "where", "what", "a", "b"].map(|k| d[k].as_str().unwrap_or("")).join(" | ")).collect();
        got.sort();
        assert_eq!(got, [
            "information | Installation Notes | Notes |  | Fixed the dimmer",
            "information | System Owner | Name |  | Pat Example",
            "project | Default LED colours | Top button, on | #0000ff | #ff0000",
            "project | Display | 24-hour clock | No | Yes",
            "project | Display | Temperature scale | Fahrenheit | Celsius",
            "project | Location | City | Springfield | Shelbyville",
        ], "{r:#}");
    }
}
