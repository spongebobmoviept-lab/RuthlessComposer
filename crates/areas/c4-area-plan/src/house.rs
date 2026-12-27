//! The running house and its plan. A project is read the way a plan speaks of a house, so a plan can be made from a house
//! that never had one, and the two can stand side by side: what is the same, and each difference with what would bring
//! one side to the other. The project is the file the controller itself gives out ([`crate::writer`] writes the same).

use crate::{drivers::{txt, Drivers, End}, inside, names, place, tools, writer::{agents, apart, list, pairs, st, Written, LIGHTING, OUR_KEYPADS, ROOM}};
use c4_ctx::{c4_core::xml::Element, json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const MUSIC: &str = "control4_digitalaudio.c4i";
const PAD: &str = "keypad_proxy.c4i";
/// How a plan's notes say the house's programming is read into the plan (under `programming`) for
/// reading, but is not written back by a load and so stays on the controller. `check` and `load`
/// key their safety-stop on this, so a plan whose scripts a load would not rewrite does not check
/// as ok and cannot be loaded without accepting the loss.
pub(crate) const PROGRAMMING_LEFT: &str = "Programming:";
/// How a plan's notes say the house's agents (timers, announcements, macros, email/phone messages)
/// stayed on the controller. The safety-stop keys on this too, so a timers/announcements-only house
/// (no scripts) is not silently wiped by a load either.
pub(crate) const AGENTS_LEFT: &str = "Agents:";
/// Button n of a keypad is connected at 300 + 3n.
const KEYS: i64 = 300;
/// The three ends of a scene in the order of their numbers, and of a light, as a plan calls what a button does with them.
const SCENE: [&str; 3] = ["scene", "scene off", "scene toggle"];
const LIGHT: [(&str, &str); 3] = [("toggle", "Toggle Button Link"), ("on", "Top Button Link"), ("off", "Bottom Button Link")];

#[derive(Debug, Clone, Default)]
pub struct Room { pub id: String, pub name: String, pub floor: usize }
#[derive(Debug, Clone, Default)]
pub struct Dev { pub id: String, pub name: String, pub room: usize, pub file: String, /** Its parts in the order of its driver file; none where the driver has one and the house has not. */ pub parts: Vec<Option<String>>, /** The driver file of each part, lined up with `parts` (e.g. tv.c4i), so a part can be told from the device. */ pub part_files: Vec<Option<String>>, /** What the house calls each part of a device with several, lined up with `parts`: empty where the driver calls it so too. */ pub part_names: Vec<String>, pub address: Option<(i64, String)>, pub watts: Option<i64>, /** The part with the buttons. */ pub pad: Option<usize>, pub keys: Vec<Key>, /** What a person set in its driver, by name. */ pub props: BTreeMap<String, Value>, /** Parts the house gave it that its driver file does not list, as a plan writes them. They come last in `parts`, without a gap. */ pub more: Vec<Value>, /** How many of `parts` its driver file lists. */ pub listed: usize }
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Key { pub slot: i64, pub size: i64, pub name: String, pub engraving: String, pub on: String, pub off: String }
/// One end of a connection: a part of a device (0 is the device itself), a room, or a scene.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Side { Dev(usize, usize, i64), Room(usize, i64), Scene(usize, usize) }
#[derive(Debug, Clone, PartialEq)]
pub struct Link { pub from: Side, pub to: Side, pub name: String, pub kind: String }
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene { pub id: String, pub name: String, /** How long most of its lights take. */ pub ms: i64, /** How long each of them takes. */ pub times: BTreeMap<usize, i64>, pub then: Option<String>, pub lights: BTreeMap<usize, i64>, /** It does more than a plan can say. */ pub more: bool }

/// A project the way a plan speaks of it.
#[derive(Debug, Clone, Default)]
pub struct House {
    pub id: String, pub name: String, pub site: String, pub building: String, pub place: Value,
    pub floors: Vec<(String, String)>, pub rooms: Vec<Room>, pub devs: Vec<Dev>, pub links: Vec<Link>, pub scenes: Vec<Scene>,
    pub vars: Vec<(String, Value)>, /** Number, entry in the words of a plan, or none when a plan cannot say it. */ pub times: Vec<(String, String, Option<Value>)>,
    /** Countdown timers as a plan writes them: name, interval, repeats. */ pub timers: Vec<Value>,
    /** The house's programming, captured line for line for reading: for each event its trigger name, device and event ids, whether it is switched off, and the script (each step's `enabled` kept). A plan records it but does not load it back; the scripts stay on the controller. */ pub programs: Vec<Value>,
    /** For every id the captured programming refers to, keyed as `programming/export`'s names list is (`item:<d>`, `var:<d>,<v>`, `entry:<d>,<e>`), an object that maps it into another project: a device has its plan `name` and `driver`, a part adds its `part` number and `file`, a project variable has its `name`, a driver's own variable has its `name` and the device it is `of` with `driver_variable`, a lighting scene has its `name`, and anything the backup does not name is kept with `unresolved: true` rather than dropped. */ pub programming_names: Value,
    /** What starts a script, one for each script. */ pub scripts: Vec<String>, /** What was called differently because two had one name. */ pub twice: Vec<String>,
    /** What agents hold that a plan has words for, and this does not read. */ pub agents: Vec<String>, /** Agents of the house that neither every project has nor a plan brings along, by name. */ pub others: Vec<String>, /** Connections with an end that is not a device, room or scene known here. */ pub odd: usize,
    /** Entries of the calendar that an agent keeps for itself: which agent, and how many. */ pub kept: Vec<(String, usize)>, /** The room the controller's own music part is in. */ pub music: Option<usize>,
    /** What announcements and button screens it has, in the words of a plan. */ pub announcements: Vec<Value>, pub button_screens: Vec<Value>, /** What is missing of those that are there. */ pub lacks: Vec<String>,
    /** Properties of drivers that a plan does not get: the device, the name, and why. */ pub unset: Vec<(usize, String, inside::Why)>, /** Things inside a device that a plan has no words for. */ pub deep: Vec<String>, /** Devices whose own driver file is not on this computer, and what stands for it. */ pub stood_in: Vec<String>,
    /** The agent with the lighting scenes. */ pub lighting: String, /** The light part of each device that has one: scenes hold that. */ pub lights: HashMap<usize, String>,
}

fn low(s: &str) -> String { s.trim().to_lowercase() }
pub(crate) fn either<'e>(e: &'e Element, k: &str) -> &'e str { e.attr(k).unwrap_or_else(|| txt(e, k)) }
/// The file of an item. What stands beside its settings is the driver it runs; the one in the settings can still be the one it was
/// added with, so that counts only where nothing stands beside them.
pub(crate) fn file(i: &Element) -> String { Some(txt(i, "c4i")).filter(|f| !f.is_empty()).or_else(|| i.find_text("itemdata/config_data_file")).unwrap_or("").trim().to_string() }
/// The file a plan can use for an item: the driver it runs, or the one in its settings when only that one is on this computer.
/// Then also the name of the one it runs.
fn usable(i: &Element, dr: &Drivers) -> (String, String) {
    let runs = file(i);
    let added = i.find_text("itemdata/config_data_file").unwrap_or("").trim();
    if runs.is_empty() || added.is_empty() || added.eq_ignore_ascii_case(&runs) || dr.has(&runs) || !dr.has(added) { return (runs, String::new()) }
    (added.to_string(), runs)
}
pub(crate) fn state(i: &Element) -> Option<Element> { let s = i.child("state")?; if s.children.is_empty() { Element::parse(&format!("<all>{}</all>", s.text.trim().trim_start_matches(|c| c != '<').split_once("?>").map_or(s.text.trim(), |x| x.1))).ok() } else { Some(s.clone()) } }
fn inside(i: &Element) -> impl Iterator<Item = &Element> { i.children.iter().filter(|c| c.name == "subitems").flat_map(|s| &s.children).filter(|c| c.name == "item") }
/// Two lines and icons the way people write them here: "Movie | Night", "[icon 12]".
pub fn human(text: &str) -> String {
    let t = text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").replace("<icon>", "[icon ").replace("</icon>", "]");
    t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" | ")
}
/// The same the way a controller keeps it.
pub fn stored(text: &str) -> String {
    let mut t = text.split(" | ").map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    while let Some((a, rest)) = t.clone().split_once("[icon ") { let Some((n, z)) = rest.split_once(']') else { break }; t = format!("{a}<icon>{}</icon>{z}", n.trim()) }
    t
}

/// The named entries an agent (a type-9 item) holds — schedules, timers, custom buttons, lighting
/// scenes, media scenes, macros, announcements, messages, wake-ups — each as `(id, name)`. The id is
/// the one an event's `eventid` carries for that agent. Write-back names a captured entry this way so
/// it can be matched to the SAME entry BY NAME in another project, where the number is different.
pub(crate) fn agent_file_of(agent: &Element) -> String { file(agent).to_lowercase() }

pub(crate) fn agent_entries(agent: &Element) -> Vec<(String, String)> {
    let f = file(agent).to_lowercase();
    let pick = |root: &Element, el: &str, ids: &[&str], nms: &[&str]| -> Vec<(String, String)> {
        root.iter(el).filter_map(|e| {
            let id = ids.iter().map(|k| either(e, k)).find(|v| !v.trim().is_empty())?.trim().to_string();
            let nm = nms.iter().map(|k| either(e, k)).find(|v| !v.trim().is_empty())?.trim().to_string();
            Some((id, nm))
        }).collect()
    };
    // Schedules keep their entries in state_values/entry_data; every other agent in <state>.
    if f == "control4_agent_scheduler.c4i" {
        let v = agent.child("state_values").into_iter().flat_map(|v| &v.children).find(|v| v.attr("name") == Some("entry_data"));
        let v = v.and_then(|v| if v.children.is_empty() { Element::parse(v.text.trim()).ok() } else { Some(v.clone()) });
        return v.iter().flat_map(|v| pick(v, "entry", &["eventid", "id"], &["description", "name"])).collect();
    }
    let Some(s) = state(agent) else { return vec![] };
    if f == agents::TIMER { pick(&s, "timer", &["id"], &["name"]) }
    else if f == agents::BUTTONS {
        // A custom button's leaf name repeats across screens (the owner's house has two
        // "Normal" buttons). What makes one unique in the target is its SCREEN plus
        // its name, so qualify every entry that way; capture and target resolution
        // both come through here, so both sides see the same qualified string.
        let mut v: Vec<(String, String)> = s.iter("screen").flat_map(|sc| {
            let screen = either(sc, "name").trim().to_string();
            sc.iter("button").filter_map(move |b| {
                let id = either(b, "id").trim().to_string();
                let nm = either(b, "name").trim().to_string();
                (!id.is_empty() && !nm.is_empty()).then(|| (id, format!("{screen} / {nm}")))
            }).collect::<Vec<_>>()
        }).collect();
        if v.is_empty() { v = pick(&s, "button", &["id"], &["name"]); }
        v
    }
    else if f == LIGHTING { pick(&s, "AdvScene", &["scene_id", "id"], &["name"]) }
    else if f == agents::MUSIC { pick(&s, "scene", &["sceneid", "scene_id", "id"], &["name"]) }
    else if f == agents::MACROS { pick(&s, "macro", &["id"], &["name"]) }
    else if f == agents::ANNOUNCE { pick(&s, "announcement", &["id"], &["name"]) }
    else if f == agents::PUSH || f == agents::EMAIL { pick(&s, "template", &["id"], &["name"]) }
    else if f == agents::WAKE { pick(&s, "scene", &["id", "scene_id"], &["name"]) }
    else { vec![] }
}

impl House {
    /// `x`: a whole project, with `systemitems`, `bindings`, `networkbindings`, `variables` and `event_mgr`.
    pub fn read(x: &Element, dr: &Drivers) -> House {
        let mut h = House::default();
        let Some(top) = x.child("systemitems") else { return h };
        // Which item is which end.
        let mut at: HashMap<String, (usize, usize)> = HashMap::new();
        let mut names = HashSet::new();
        // An agent that made an entry of the calendar stands beside it with its number.
        let agents_here: HashMap<String, String> = top.iter("item").filter(|i| txt(i, "type") == "9" && txt(i, "id") != "0").map(|i| (txt(i, "id").to_string(), txt(i, "name").to_string())).collect();
        let mut raw = vec![];
        for root in top.children.iter().filter(|c| c.name == "item") {
            (h.id, h.name) = (txt(root, "id").into(), txt(root, "name").into());
            let d = root.child("itemdata");
            let data: serde_json::Map<String, Value> = d.into_iter().flat_map(|d| &d.children).filter(|c| c.children.is_empty()).map(|c| (c.name.clone(), json!(c.text.trim()))).collect();
            h.place = place::of_project(&json!({ "data": data }));
            for i in inside(root) {
                if txt(i, "type") == "9" { h.agent(i, &agents_here); continue }
                h.walk(i, dr, &mut at, &mut names, &mut raw);
            }
        }
        let rooms: HashMap<&str, usize> = h.rooms.iter().enumerate().map(|(n, r)| (r.id.as_str(), n)).collect();
        // Now the lights of the scenes have a device.
        let mut scenes = std::mem::take(&mut h.scenes);
        let ids: HashMap<String, usize> = scenes.iter().enumerate().map(|(n, s)| (s.id.clone(), n)).collect();
        for i in top.iter("item").filter(|i| txt(i, "id") == h.lighting) {
            for (n, s) in state(i).iter().flat_map(|s| s.iter("AdvScene")).enumerate() {
                for m in s.iter("AdvSceneMember") {
                    let Some(&(d, _)) = at.get(either(m, "device_id")) else { continue };
                    let e: Vec<&Element> = m.iter("element").collect();
                    let is = |e: &Element, k: &str| txt(e, k).eq_ignore_ascii_case("true");
                    if e.len() != 1 || is(e[0], "colorEnabled") || !is(e[0], "levelEnabled") || txt(e[0], "delay").parse::<i64>().unwrap_or(0) > 0 { scenes[n].more = true }
                    if let Some(e) = e.first() { scenes[n].lights.insert(d, txt(e, "level").parse().unwrap_or(0)); scenes[n].times.insert(d, txt(e, "levelRate").parse().unwrap_or(750)); }
                }
                // Each light has a time of its own. What most of them have is the time of the scene; of two the shorter one.
                let mut often: BTreeMap<i64, usize> = BTreeMap::new();
                for ms in scenes[n].times.values() { *often.entry(*ms).or_default() += 1 }
                if let Some((ms, _)) = often.iter().max_by_key(|x| (*x.1, std::cmp::Reverse(*x.0))) { scenes[n].ms = *ms }
            }
        }
        h.scenes = scenes;
        let side = |id: &str, b: i64| -> Option<Side> {
            if id == h.lighting && b > 0 { return Some(Side::Scene(*ids.get(&((b - 1) / 3).to_string())?, ((b - 1) % 3) as usize)) }
            if let Some(r) = rooms.get(id) { return Some(Side::Room(*r, b)) }
            at.get(id).map(|(d, p)| Side::Dev(*d, *p, b))
        };
        let music: HashSet<&str> = top.iter("item").filter(|i| file(i).eq_ignore_ascii_case(MUSIC)).map(|i| txt(i, "id")).collect();
        let (mut links, mut odd) = (vec![], 0);
        let mut own_joins: Vec<(usize, usize, Value)> = vec![];
        for b in x.child("bindings").into_iter().flat_map(|b| &b.children) {
            let giver = (txt(b, "deviceid"), txt(b, "bindingid").parse().unwrap_or(0));
            for t in b.iter("bound") {
                let taker = (txt(t, "deviceid"), txt(t, "bindingid").parse().unwrap_or(0));
                if music.contains(giver.0) || music.contains(taker.0) { continue }
                match (side(giver.0, giver.1), side(taker.0, taker.1)) {
                    // A device holds on to its own part. A keypad with a light in it also has its buttons on that light, and that is a choice.
                    // Only of a part that its driver file does not list has it to be written down.
                    (Some(Side::Dev(a, own, from)), Some(Side::Dev(z, part, i))) if a == z && !(KEYS..KEYS + 36).contains(&i) => if own == 0 && part > 0 {
                        own_joins.push((z, part, json!({ "from": from, "to": i, "name": txt(t, "name"), "kinds": t.iter("boundclass").map(|k| k.text_trim()).collect::<Vec<_>>() })));
                    },
                    (Some(from), Some(to)) => links.push(Link { from, to, name: txt(t, "name").into(), kind: t.iter("boundclass").next().or(b.iter("boundclass").next()).map(|k| k.text_trim().to_string()).unwrap_or_default() }),
                    _ => odd += 1,
                }
            }
        }
        links.sort_by(|a, b| (&a.to, &a.from).cmp(&(&b.to, &b.from)));
        (h.links, h.odd) = (links, odd);
        for (d, part, join) in own_joins {
            let d = &mut h.devs[d];
            if let Some(m) = part.checked_sub(d.listed + 1).and_then(|n| d.more.get_mut(n)) { if !m["joins"].is_array() { m["joins"] = json!([]) } m["joins"].as_array_mut().expect("made above").push(join) }
        }
        for n in x.child("networkbindings").into_iter().flat_map(|n| &n.children) {
            let addr = [txt(n, "addr"), txt(n, "uuid")].into_iter().find(|a| !a.trim().is_empty()).unwrap_or("").trim();
            // Zigbee devices have a number of their own: they are identified, nobody types it.
            let typed = addr.contains('.') || addr.contains(':') || addr.contains('-');
            if let (Some(&(d, _)), true) = (at.get(txt(n, "deviceid")), typed) { h.devs[d].address.get_or_insert((txt(n, "networkbindingid").parse().unwrap_or(6001), addr.into())); }
        }
        const KINDS: [(&str, &str); 4] = [("1", "text"), ("2", "number"), ("3", "decimal"), ("4", "yes/no")];
        for v in x.child("variables").into_iter().flat_map(|v| &v.children).filter(|v| either(v, "deviceid") == "100001") {
            let Some((_, kind)) = KINDS.iter().find(|k| k.0 == either(v, "type")) else { continue };
            let value = if v.attr("name").is_some() { v.text.trim() } else { txt(v, "value") };
            let mut one = json!({ "name": either(v, "name"), "kind": kind, "value": match (*kind, value) { ("yes/no", v) => if v == "1" || v.eq_ignore_ascii_case("true") { json!("yes") } else { json!("no") }, ("number", v) => v.parse::<i64>().map_or(json!(v), |n| json!(n)), (_, v) => json!(v) } });
            if !either(v, "description").is_empty() { one["note"] = json!(either(v, "description")) }
            h.vars.push((either(v, "variableid").into(), one));
        }
        h.properties(dr, &at, raw);
        for i in x.child("systemitems").into_iter().flat_map(|t| t.iter("item")).filter(|i| txt(i, "type") == "9") {
            let f = file(i).to_lowercase();
            let Some((part, _, one)) = inside::HOLDS.iter().find(|a| a.1 == f) else { continue };
            let held = if *part == "announcements" { inside::announcements(&h, i, &at) } else { inside::button_screens(&h, i) };
            // Nothing at all in it: the agent alone is what the plan does not bring along.
            if held.entries.is_empty() && held.without.is_empty() { h.other(i) }
            if !held.without.is_empty() { h.agents.push(format!("{} {one}{} ({})", held.without.len(), if held.without.len() == 1 { "" } else { "s" }, held.without.join("; "))) }
            if !held.lacks.is_empty() { h.lacks.push(format!("the {part} {}", held.lacks.join(", "))) }
            if *part == "announcements" { h.announcements = held.entries } else { h.button_screens = held.entries }
        }
        let called: HashMap<&str, &str> = top.iter("item").map(|i| (txt(i, "id"), txt(i, "name"))).collect();
        // The agents (type 9), by id -> driver file (which identifies the agent's kind, so write-back
        // can match an agent to the target's agent of the same kind), and every named entry they hold.
        let agent_file: HashMap<&str, String> = top.iter("item").filter(|i| txt(i, "type") == "9").map(|i| (txt(i, "id"), file(i).to_lowercase())).collect();
        let mut entry_names: HashMap<(String, String), String> = HashMap::new();
        for a in top.iter("item").filter(|i| txt(i, "type") == "9") {
            let aid = txt(a, "id").to_string();
            for (eid, nm) in agent_entries(a) { entry_names.insert((aid.clone(), eid), nm); }
        }
        // Every variable's NAME by (deviceid, variableid) — project variables AND the drivers' own.
        // A driver variable's number means nothing in another project, so capture its name and let
        // write-back re-find it by name at the same device/part there, even when the target holds no
        // driver files at all (its project.xml still lists the variable).
        let mut var_names: HashMap<(String, String), String> = HashMap::new();
        for v in x.child("variables").into_iter().flat_map(|v| &v.children) {
            let nm = either(v, "name").trim();
            if !nm.is_empty() { var_names.insert((either(v, "deviceid").into(), either(v, "variableid").into()), nm.into()); }
        }
        let mut events: Vec<&Element> = vec![];
        for e in x.child("event_mgr").into_iter().flat_map(|e| &e.children).filter(|e| e.iter("codeitem").count() > 1) {
            let id = txt(e, "deviceid");
            let on = at.get(id).map(|(d, _)| h.said(*d)).or(called.get(id).map(|n| n.to_string())).unwrap_or_else(|| if id == "100001" { "Variables".into() } else { "Another event".into() });
            h.scripts.push(on.clone());
            // Pull the script in line for line, so the plan holds it for reading. A load does not put it back:
            // `plan` keeps the "Programming:" note, and the safety-stop on it still guards against a wipe.
            let (lines, off) = c4_area_programming::event_lines(e);
            if lines.as_array().is_some_and(|a| !a.is_empty()) {
                let mut one = json!({ "on": on, "device": id.parse::<i64>().unwrap_or(0), "event": txt(e, "eventid").parse::<i64>().unwrap_or(0), "script": lines });
                if off { one["off"] = json!(true) }
                // A variable-triggered event is owned by the Variables agent and its event number IS the
                // variable's id — which means nothing in another project. Record the variable's NAME so the
                // write-back step can point the event at the right variable there instead of a stale number.
                if id == "100001" {
                    let evid = txt(e, "eventid");
                    if let Some(name) = h.vars.iter().find(|(vid, _)| vid == evid).and_then(|(_, v)| v["name"].as_str()) {
                        one["trigger"] = json!({ "variable": name });
                    }
                } else if let Some(f) = agent_file.get(id) {
                    // An agent-triggered event (a schedule, timer, macro, custom button, scene) has an
                    // ENTRY id for its event number. Name the entry so write-back can re-find it in the
                    // target agent of the same kind, instead of keeping a number that means nothing there.
                    // A timer-triggered event carries 100000 + the timer's id as its event number; strip
                    // that offset to find the timer by its own id (write-back re-adds it with the target's).
                    let evnum = txt(e, "eventid").parse::<i64>().unwrap_or(0);
                    let eid = (if evnum >= 100000 { evnum - 100000 } else { evnum }).to_string();
                    if let Some(name) = entry_names.get(&(id.to_string(), eid)) {
                        one["trigger"] = json!({ "entry": name, "driver": f });
                    }
                }
                h.programs.push(one);
                events.push(e);
            }
        }
        // Beside the scripts, a name for every id they use, so the plan can be mapped into another
        // project later the way `paste` does. The names come from this house: devices, project
        // variables, and the agents by driver with their named entries. Read-only: the writer never
        // puts programming back here; write_programming does, into a copy of a project file.
        if !h.programs.is_empty() {
            let mut out = serde_json::Map::new();
            // An item: the device in the plan's own name, and the device itself (part absent) told apart from each
            // part (its number and driver file, e.g. tv.c4i), so a step cannot map to the wrong one. `owner` marks the
            // device or agent a script belongs to (e.g. the Custom Buttons agent), kept even when no step refers to it.
            let item_value = |d: i64, owner: bool| -> Value {
                if let Some(&(n, p)) = at.get(d.to_string().as_str()) {
                    let mut o = serde_json::Map::new();
                    // Composer's own "Room->Device" name (an arrow, not a slash), so the write-back/remap
                    // step finds the device again by the SAME name the programming area reads it under.
                    o.insert("name".into(), json!(format!("{}->{}", h.rooms[h.devs[n].room].name, h.devs[n].name)));
                    o.insert("driver".into(), json!(h.devs[n].file.clone()));
                    if p >= 1 {
                        o.insert("part".into(), json!(p));
                        if let Some(Some(f)) = h.devs[n].part_files.get(p - 1) { o.insert("file".into(), json!(f.clone())); }
                    }
                    if owner { o.insert("agent_owner".into(), json!(true)); }
                    Value::Object(o)
                } else if let Some(r) = h.rooms.iter().find(|r| r.id == d.to_string()) {
                    // A room (its own programming, or a step that acts on the room): matched by room name.
                    if owner { json!({ "name": r.name.clone(), "room": true, "agent_owner": true }) } else { json!({ "name": r.name.clone(), "room": true }) }
                } else if d == 100001 {
                    // Variables is item 100001 in every project — a fixed id, matched directly, no driver.
                    let mut o = serde_json::Map::new();
                    o.insert("name".into(), json!("Variables"));
                    o.insert("agent".into(), json!(true));
                    if owner { o.insert("agent_owner".into(), json!(true)); }
                    Value::Object(o)
                } else if let Some(name) = called.get(d.to_string().as_str()) {
                    // An agent (Advanced Lighting, Scheduler, Timer, Custom Buttons, …). Matched to the
                    // target's agent of the same kind by its DRIVER FILE, not as a device by name.
                    let mut o = serde_json::Map::new();
                    o.insert("name".into(), json!(name.to_string()));
                    o.insert("agent".into(), json!(true));
                    if let Some(f) = agent_file.get(d.to_string().as_str()).filter(|f| !f.is_empty()) { o.insert("driver".into(), json!(f.clone())); }
                    if owner { o.insert("agent_owner".into(), json!(true)); }
                    Value::Object(o)
                } else if owner {
                    // An agent the backup does not name (e.g. Custom Buttons): kept, not dropped, so the write-back
                    // step knows the script's owner is there to resolve live.
                    json!({ "unresolved": true, "agent_owner": true })
                } else {
                    json!({ "unresolved": true })
                }
            };
            for (key, kind, d, i) in c4_area_programming::script_uses(&events) {
                let v = match kind {
                    "item" => item_value(d, false),
                    // A project variable by name; a driver's own variable is carried by its NAME too, with
                    // the device it is of and its part, so write-back can re-find it in the target by name.
                    "var" if d == 100001 => match h.vars.iter().find(|(vid, _)| *vid == i.to_string()).and_then(|(_, v)| v["name"].as_str()) {
                        // The programming area reads a project variable as "Variables->Name", so name it the
                        // same way here, or the write-back/remap step cannot find it again.
                        Some(name) => json!({ "name": format!("Variables->{name}"), "project_variable": true }),
                        None => json!({ "unresolved": true, "project_variable": true }),
                    },
                    "var" => {
                        let mut o = serde_json::Map::new();
                        // A driver's own variable belongs to a PART (the type-7 proxy), not the type-6 item,
                        // so carry the part number too — write-back keeps the number only when a variable of
                        // the SAME NAME is found at the same device/part in the target.
                        if let Some(&(n, p)) = at.get(d.to_string().as_str()) {
                            o.insert("of".into(), json!(format!("{}->{}", h.rooms[h.devs[n].room].name, h.devs[n].name)));
                            if p >= 1 { o.insert("part".into(), json!(p)); }
                        }
                        if let Some(name) = var_names.get(&(d.to_string(), i.to_string())) { o.insert("name".into(), json!(name.clone())); }
                        o.insert("driver_variable".into(), json!(true));
                        Value::Object(o)
                    }
                    // Any agent entry (lighting scene, schedule, timer, macro, custom button, …) by name,
                    // with the agent's driver so the target's agent of the same kind can be found.
                    "entry" => match entry_names.get(&(d.to_string(), i.to_string())) {
                        Some(name) => {
                            let mut o = serde_json::Map::new();
                            o.insert("name".into(), json!(name.clone()));
                            o.insert("agent_entry".into(), json!(true));
                            if let Some(f) = agent_file.get(d.to_string().as_str()).filter(|f| !f.is_empty()) { o.insert("driver".into(), json!(f.clone())); }
                            Value::Object(o)
                        }
                        None => json!({ "unresolved": true, "agent_entry": true }),
                    },
                    _ => json!({ "unresolved": true }),
                };
                out.insert(key, v);
            }
            // The owner of each captured script (its deviceid) — e.g. the Custom Buttons agent — so the write-back
            // step can place the script even when no step refers to the owner itself.
            for e in &events {
                let d = txt(e, "deviceid").parse::<i64>().unwrap_or(0);
                out.entry(format!("item:{d}")).or_insert_with(|| item_value(d, true));
            }
            h.programming_names = Value::Object(out);
        }
        h
    }

    /// "Den TV": the room only where the name does not say it.
    pub fn said(&self, d: usize) -> String { let d = &self.devs[d]; crate::look::brief(&self.rooms[d.room].name, &d.name, "") }
    /// The name a plan uses: "Den/TV".
    pub fn key(&self, d: usize) -> String { let d = &self.devs[d]; format!("{}/{}", self.rooms[d.room].name, d.name) }

    /// What it holds of a part of a plan, see [`inside::HOLDS`].
    pub(crate) fn held(&self, part: &str) -> &[Value] { match part { "announcements" => &self.announcements, "button screens" => &self.button_screens, _ => &[] } }

    fn agent(&mut self, i: &Element, agents_here: &HashMap<String, String>) {
        let f = file(i).to_lowercase();
        if f == LIGHTING {
            self.lighting = txt(i, "id").into();
            let s = state(i);
            let all: Vec<&Element> = s.iter().flat_map(|s| s.iter("AdvScene")).collect();
            self.scenes = all.iter().map(|x| Scene {
                id: txt(x, "scene_id").into(), name: txt(x, "name").into(), ms: 750, times: BTreeMap::new(), lights: BTreeMap::new(), more: false,
                then: all.iter().find(|o| txt(o, "scene_id") == txt(x, "toggle_id")).map(|o| txt(o, "name").to_string()),
            }).collect();
        } else if f == "control4_agent_scheduler.c4i" {
            let v = i.child("state_values").into_iter().flat_map(|v| &v.children).find(|v| v.attr("name") == Some("entry_data"));
            let v = v.and_then(|v| if v.children.is_empty() { Element::parse(v.text.trim()).ok() } else { Some(v.clone()) });
            for e in v.iter().flat_map(|v| v.iter("entry")) {
                // The Update Manager looks for updates at night, and puts that into the calendar itself. It does so in every house.
                if let Some(who) = agents_here.get(txt(e, "creatorid")) { match self.kept.iter_mut().find(|k| k.0 == *who) { Some(k) => k.1 += 1, None => self.kept.push((who.clone(), 1)) } continue }
                self.times.push((txt(e, "eventid").into(), txt(e, "description").into(), when(e)))
            }
        } else if f == agents::TIMER {
            // A countdown timer the way a plan writes it. What it does when it runs out is programming and comes in separately.
            for t in state(i).iter().flat_map(|s| s.iter("timer")).filter(|t| !either(t, "name").trim().is_empty()) {
                let ms: i64 = either(t, "timeval").trim().parse().unwrap_or(0);
                let (hh, mm, ss) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
                let mut one = json!({ "name": either(t, "name").trim() });
                if hh > 0 { one["hours"] = json!(hh) }
                if mm > 0 { one["minutes"] = json!(mm) }
                if ss > 0 || ms == 0 { one["seconds"] = json!(ss) }
                if either(t, "repeating").trim() == "1" { one["repeats"] = json!(true) }
                self.timers.push(one);
            }
            if self.timers.is_empty() { self.other(i) }
        } else if let Some((_, one, many, el)) = [(agents::MACROS, "macro", "macros", "macro"), (agents::PUSH, "phone message", "phone messages", "template"), (agents::EMAIL, "email", "emails", "template"), (agents::WAKE, "wake-up", "wake-ups", "scene"), (agents::MUSIC, "media scene", "media scenes", "scene")].iter().find(|a| a.0 == f) {
            let n = state(i).map_or(0, |s| s.iter(el).count());
            if n > 0 { self.agents.push(format!("{n} {}", if n == 1 { one } else { many })) } else if !crate::writer::every_project(&f) { self.other(i) }
        } else if !crate::writer::every_project(&f) && !inside::HOLDS.iter().any(|a| a.1 == f) { self.other(i) }
    }

    /// An agent a project made of the plan does not have.
    fn other(&mut self, i: &Element) {
        let n = txt(i, "name").trim();
        if txt(i, "id") != "100001" && !n.is_empty() && !self.others.iter().any(|o| o == n) { self.others.push(n.into()) }
    }

    fn free(&mut self, names: &mut HashSet<String>, scope: &str, name: &str, more: &str) -> String {
        let mut to = name.trim().to_string();
        let mut n = 1;
        while !names.insert(format!("{scope}/{}", low(&to))) { n += 1; to = if n == 2 && !more.is_empty() { format!("{} ({more})", name.trim()) } else { format!("{} {n}", name.trim()) } }
        if to != name.trim() { self.twice.push(format!("Two are called \"{}\"{}: one of them is \"{to}\" in the plan", name.trim(), if scope.is_empty() || scope == "floor" { String::new() } else { format!(" in {scope}") })) }
        to
    }

    fn walk(&mut self, i: &Element, dr: &Drivers, at: &mut HashMap<String, (usize, usize)>, names: &mut HashSet<String>, raw: &mut Vec<Vec<(String, String, bool)>>) {
        let (id, name) = (txt(i, "id").to_string(), txt(i, "name").to_string());
        match txt(i, "type") {
            "2" => if self.site.is_empty() { self.site = name },
            "3" => if self.building.is_empty() { self.building = name },
            "4" => { let above = self.building.clone(); let n = self.free(names, "floor", &name, &above); self.floors.push((id, n)) }
            "8" => {
                // A room right under the house still needs a floor in a plan.
                if self.floors.is_empty() { self.floors.push((String::new(), "Main".into())) }
                let (floor, above) = (self.floors.len() - 1, self.floors[self.floors.len() - 1].1.clone());
                let name = self.free(names, "", &name, &above);
                self.rooms.push(Room { id, name, floor });
            }
            "6" | "7" => {
                let (f, runs) = usable(i, dr);
                // The controller's own music part is in every house once, and stands in the room somebody put it in.
                if f.eq_ignore_ascii_case(MUSIC) { self.music = self.music.or(self.rooms.len().checked_sub(1)); return }
                if self.rooms.is_empty() { self.deep.push(format!("{name}, which is in no room")); return }
                let (room, n) = (self.rooms.len() - 1, self.devs.len());
                let scope = self.rooms[room].name.clone();
                // The person-visible name is on the main proxy (type 7), not the driver (type 6)
                // item, which keeps the driver's default name. Use the proxy's name when a driver
                // item has a single main proxy (a light, keypad, camera, TV); otherwise keep the item's.
                let shown = if txt(i, "type") == "6" {
                    let ps: Vec<&Element> = inside(i).filter(|k| txt(k, "type") == "7").collect();
                    match ps.as_slice() { [p] if !txt(p, "name").trim().is_empty() => txt(p, "name").trim().to_string(), _ => name.clone() }
                } else { name.clone() };
                let name = self.free(names, &scope, &shown, "");
                let mut d = Dev { id: id.clone(), name, room, file: f.clone(), ..Dev::default() };
                if !runs.is_empty() { self.stood_in.push(format!("{scope}/{} runs {runs}, and {f} stands for it", d.name)) }
                at.insert(id, (n, 0));
                // A part finds its number by its file: the order in a house can be another one.
                let mut own: Vec<&Element> = inside(i).filter(|k| txt(k, "type") == "7").collect();
                let mut take = |file_: Option<&str>| own.iter().position(|k| file_.is_none_or(|f| file(k).eq_ignore_ascii_case(f))).map(|n| own.remove(n));
                let (mut parts, mut elements) = (vec![], vec![]);
                for p in dr.parts(&f) { let k = take(Some(&p.driver)); parts.push(k.map(|k| txt(k, "id").to_string())); elements.push(k) }
                let listed = parts.len();
                while let Some(k) = take(None) { parts.push(Some(txt(k, "id").into())); elements.push(Some(k)) }
                for (p, id) in parts.iter().enumerate() { if let Some(id) = id { at.insert(id.clone(), (n, p + 1)); } }
                d.part_files = elements.iter().map(|e| e.map(|el| file(el))).collect();
                // A device with several parts: each has a name of its own in the house. Only what the driver would not call it
                // anyway is worth a word, and only where the driver file says which part is which.
                let known = dr.parts(&f);
                if known.len() > 1 {
                    let own: Vec<String> = known.iter().zip(&elements).map(|(p, e)| {
                        let n = e.map_or("", |e| txt(e, "name")).trim();
                        if n.is_empty() || n == crate::writer::part_name(&d.name, p, known.len()) { String::new() } else { n.to_string() }
                    }).collect();
                    if own.iter().any(|n| !n.is_empty()) { d.part_names = own }
                }
                // More parts than its driver file lists: a controller with a second picture for a TV, a touch screen with its intercom.
                d.listed = listed;
                let (folded, mut cut) = (dr.alone(&f), false);
                for k in elements[listed..].iter().flatten().filter(|_| dr.has(&f)) {
                    let (own, called) = (file(k), txt(k, "name"));
                    // A driver that is its own part is one thing in a plan.
                    if folded && own.eq_ignore_ascii_case(&f) { continue }
                    // A script finds a part by its number, so none may move up into the place of one that is left out.
                    cut |= folded || own.is_empty() || !dr.has(&own);
                    if cut { self.deep.push(format!("{} of {scope}/{}{}", if called.is_empty() { "a part" } else { called }, d.name, if own.is_empty() || dr.has(&own) { String::new() } else { format!(" (its driver file {own} is not here)") })); continue }
                    d.more.push(json!({ "name": called, "driver": own }));
                }
                // What stands deeper than a part, or beside the parts without being one.
                let below = inside(i).flat_map(|k| if txt(k, "type") == "7" { inside(k).collect::<Vec<_>>() } else { vec![k] });
                for k in below { self.deep.push(format!("{} in {scope}/{}", txt(k, "name"), d.name)) }
                d.parts = parts;
                d.watts = state(i).and_then(|s| s.iter("WATTS").next().and_then(|w| w.text_trim().parse().ok()));
                let pads = std::iter::once((0, Some(i))).chain(elements.iter().enumerate().map(|(p, k)| (p + 1, *k)));
                for (p, k) in pads.filter_map(|(p, k)| Some((p, k?))).filter(|(_, k)| file(k).eq_ignore_ascii_case(PAD)) {
                    if d.pad.is_some() { break }
                    d.pad = Some(p);
                    d.keys = keys_in(k);
                }
                let lit = if f.eq_ignore_ascii_case("light_v2.c4i") { Some(d.id.clone()) } else { elements.iter().zip(&d.parts).find(|(e, _)| e.is_some_and(|e| file(e).eq_ignore_ascii_case("light_v2.c4i"))).and_then(|x| x.1.clone()) };
                if let Some(l) = lit { self.lights.insert(n, l); }
                self.devs.push(d);
                raw.push(inside::stored(i));
                return;
            }
            _ => {}
        }
        for k in inside(i) { self.walk(k, dr, at, names, raw) }
    }

    fn end(&self, dr: &Drivers, s: &Side, takes: bool) -> Option<End> {
        let Side::Dev(d, p, id) = s else { return None };
        dr.ends(&self.devs[*d].file).iter().find(|e| e.part == *p && e.id == *id && e.takes == takes).cloned()
    }
    /// The end of a cable as a plan writes it, and whether the plan then has to say the kind.
    fn write(&self, dr: &Drivers, s: &Side, takes: bool, kind: &str) -> Option<(String, bool)> {
        let e = self.end(dr, s, takes)?;
        let Side::Dev(d, ..) = s else { return None };
        let all = dr.ends(&self.devs[*d].file);
        let (w, number) = crate::writer::word_for(&all.iter().filter(|x| x.takes == takes).collect::<Vec<_>>(), kind, &e);
        Some((format!("{}:{w}", self.key(*d)), number))
    }
    /// What a room uses, as a plan writes it: the device alone where that says enough. Its sound then comes along with the picture.
    fn gives(&self, dr: &Drivers, l: &Link) -> Option<String> {
        let whole = self.write(dr, &l.from, false, &l.kind)?.0;
        let Side::Dev(d, ..) = &l.from else { return Some(whole) };
        Some(if dr.ends(&self.devs[*d].file).iter().filter(|e| !e.takes && e.is(&l.kind)).count() == 1 { self.key(*d) } else { whole })
    }
    fn cable(&self, dr: &Drivers, l: &Link) -> Option<Value> {
        let ((from, a), (to, b)) = (self.write(dr, &l.from, false, &l.kind)?, self.write(dr, &l.to, true, &l.kind)?);
        let mut c = json!({ "from": from, "to": to });
        if a || b { c["kind"] = json!(l.kind) }
        Some(c)
    }
    /// What a person calls one end: "Rack Player, HDMI Out".
    fn end_said(&self, dr: &Drivers, s: &Side, takes: bool, name: &str) -> String {
        match s {
            Side::Room(r, _) => self.rooms[*r].name.clone(),
            Side::Scene(n, how) => format!("scene {}, {}", self.scenes[*n].name, ["on", "off", "toggle"][*how]),
            Side::Dev(d, _, id) => { let n = self.end(dr, s, takes).map(|e| e.name).filter(|n| !n.is_empty()).unwrap_or_else(|| if name.is_empty() { format!("connection {id}") } else { name.into() }); format!("{}, {n}", self.said(*d)) }
        }
    }
    fn who(&self, s: &Side) -> Option<(String, i64)> {
        Some(match s {
            Side::Dev(d, 0, b) => (self.devs[*d].id.clone(), *b),
            Side::Dev(d, p, b) => (self.devs[*d].parts.get(p - 1)?.clone()?, *b),
            Side::Room(r, b) => (self.rooms[*r].id.clone(), *b),
            Side::Scene(..) => return None,
        })
    }
    /// What a button does, as its keypad has it in a plan: ("toggle", "Kitchen/Cans").
    fn does(&self, dr: &Drivers, from: &Side) -> Option<(&'static str, String)> {
        match from {
            Side::Scene(n, how) => Some((SCENE[*how], self.scenes[*n].name.clone())),
            Side::Dev(d, ..) => { let e = self.end(dr, from, false)?; Some((LIGHT.iter().find(|l| l.1 == e.name)?.0, self.key(*d))) }
            Side::Room(..) => None,
        }
    }
    fn pads_link(&self, s: &Side) -> Option<(usize, i64)> { match s { Side::Dev(d, p, b) if self.devs[*d].pad == Some(*p) && (KEYS..KEYS + 36).contains(b) && (b - KEYS) % 3 == 0 => Some((*d, (b - KEYS) / 3)), _ => None } }
}

/// The word of a plan for what a room uses, and which of its connections that is (the first says it, the others come along).
fn uses(b: i64) -> Option<(&'static str, usize)> { ROOM.iter().find_map(|(w, all)| Some((*w, all.iter().position(|x| x.1 == b)?))) }

/// One entry of the calendar in the words of a plan, when they hold all of it.
fn when(e: &Element) -> Option<Value> {
    let n = |p: &str| e.find_text(p).and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
    let (minutes, mask) = (n("start/offset_minutes"), n("repeat/daymask"));
    if n("start/randomize") != 0 || n("repeat/rate") > 1 || txt(e, "enabled").eq_ignore_ascii_case("false") { return None }
    let mut out = json!({ "name": txt(e, "description") });
    match n("start/offset") {
        0 if (0..1440).contains(&minutes) => out["at"] = json!(format!("{:02}:{:02}", minutes / 60, minutes % 60)),
        k @ (1 | 2) => { out["at"] = json!(if k == 1 { "sunrise" } else { "sunset" }); if minutes != 0 { out["minutes"] = json!(minutes) } }
        _ => return None,
    }
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    match (n("repeat/frequency"), mask & 127) {
        (1, _) => {}
        (2, 62) => out["days"] = json!("weekdays"),
        (2, 65) => out["days"] = json!("weekends"),
        (2, 127) => {}
        (2, m) if m > 0 => out["days"] = json!((0..7).filter(|d| m >> d & 1 == 1).map(|d| DAYS[d]).collect::<Vec<_>>()),
        _ => return None,
    }
    Some(out)
}

/// A plan of the house, and what it cannot say: that stays on the controller only.
pub fn plan(h: &House, dr: &Drivers) -> (Value, Vec<String>) {
    let mut left = h.twice.clone();
    let mut p = json!({ "house": h.name });
    if !h.site.is_empty() && h.site != "Home" { p["site"] = json!(h.site) }
    for (k, v) in pairs(&h.place) { p[k] = v.clone() }
    p["floors"] = json!(h.floors.iter().enumerate().map(|(f, (_, n))| json!({ "name": n, "rooms": h.rooms.iter().filter(|r| r.floor == f).map(|r| &r.name).collect::<Vec<_>>() })).collect::<Vec<_>>());
    p["devices"] = json!(h.devs.iter().map(|d| device(h, d)).collect::<Vec<_>>());
    let (mut cables, mut rooms, mut keys, mut lost) = (vec![], json!({}), BTreeMap::new(), vec![]);
    for l in &h.links {
        if let Some(k) = h.pads_link(&l.to) { match h.does(dr, &l.from) { Some(d) => { keys.insert(k, d); } None => lost.push(l) } continue }
        if let Side::Room(r, b) = l.to {
            match (uses(b), h.gives(dr, l)) { (Some((w, 0)), Some(from)) => rooms[&h.rooms[r].name][w] = json!(from), (Some((_, 1..)), _) => {} _ => lost.push(l) }
            continue;
        }
        match h.cable(dr, l) { Some(c) => cables.push(c), None => lost.push(l) }
    }
    // A plan takes the sound from what is watched when it says nothing else.
    for (r, room) in h.rooms.iter().enumerate() {
        let u = &mut rooms[&room.name];
        if !u["watch"].is_null() && u["watch sound"].is_null() { u["watch sound"] = json!("") }
        // A picture that names its output says nothing about the sound.
        let bare = |v: &Value| v.as_str().filter(|s| apart(s, |t| h.devs.iter().enumerate().any(|(i, _)| h.key(i).eq_ignore_ascii_case(t))).1.is_empty()).map(str::to_string);
        if bare(&u["watch"]).is_some() && bare(&u["watch"]) == bare(&u["watch sound"]) && h.links.iter().filter(|l| l.to == Side::Room(r, 3)).count() == 1 { if let Some(o) = u.as_object_mut() { o.remove("watch sound"); } }
    }
    if let Some(o) = rooms.as_object_mut() { o.retain(|_, v| !v.is_null()) }
    p["cables"] = json!(cables);
    p["rooms"] = rooms;
    let mut pads = json!({});
    for (n, d) in h.devs.iter().enumerate().filter(|(_, d)| !d.keys.is_empty()) {
        let mut next = 0;
        let all: Vec<Value> = d.keys.iter().enumerate().map(|(at, k)| {
            let mut v = key(k, next, keys.get(&(n, k.slot)));
            next = k.slot + k.size;
            // Nobody may write that into a plan, but this house has it.
            if let Some(o) = shares(&d.keys, at) { v["shares place"] = json!(true); left.push(format!("{}: the keys \"{}\" and \"{}\" are both on place {} in this house. The plan keeps it that way", h.said(n), o.name, k.name, k.slot)) }
            v
        }).collect();
        pads[h.key(n)] = json!(all);
    }
    p["keypads"] = pads;
    p["scenes"] = json!(h.scenes.iter().map(|s| scene(h, s)).collect::<Vec<_>>());
    p["variables"] = json!(h.vars.iter().map(|v| &v.1).collect::<Vec<_>>());
    p["schedules"] = json!(h.times.iter().filter_map(|t| t.2.as_ref()).collect::<Vec<_>>());
    p["timers"] = json!(h.timers);
    for (k, ..) in inside::HOLDS { p[k] = json!(h.held(k)) }
    if let Some(r) = h.music { p["digital media"] = json!(h.rooms[r].name) }
    p["programming"] = json!(h.programs);
    if h.programming_names.as_object().is_some_and(|m| !m.is_empty()) { p["programming names"] = h.programming_names.clone(); }
    let many = |n: usize, one: &str, more: &str| format!("{n} {}", if n == 1 { one } else { more });
    if !h.scripts.is_empty() {
        let mut v: Vec<&str> = vec![];
        for s in &h.scripts { if !v.contains(&s.as_str()) { v.push(s) } }
        left.insert(0, format!("{PROGRAMMING_LEFT} {} on the controller ({}{}). The plan holds the scripts under \"programming\" for reading, but loading a plan does not write programming back, so it stays on the controller", many(h.scripts.len(), "script is", "scripts are"), v.iter().take(6).copied().collect::<Vec<_>>().join(", "), if v.len() > 6 { " and more" } else { "" }));
    }
    // What an entry lacks goes away with a load just as well as an entry that is missing, so it stops one too.
    let gone: Vec<&str> = h.agents.iter().chain(&h.lacks).map(String::as_str).collect();
    if !gone.is_empty() { left.push(format!("{AGENTS_LEFT} {} on the controller are not in this plan", gone.join(", "))) }
    if !h.kept.is_empty() { left.push(format!("Schedules that an agent keeps for itself are not in this plan, because it makes them again: {}", h.kept.iter().map(|(who, n)| format!("{who} ({n})")).collect::<Vec<_>>().join(", "))) }
    if !h.others.is_empty() { left.push(format!("Agents of this house that a project made from this plan does not have: {}. What was set in them is not in this plan. Add them again under Agents", h.others.join(", "))) }
    let odd: Vec<&str> = h.times.iter().filter(|t| t.2.is_none()).map(|t| t.1.as_str()).collect();
    if !odd.is_empty() { left.push(format!("Schedules a plan has no words for: {}", odd.join(", "))) }
    let more: Vec<&str> = h.scenes.iter().filter(|s| s.more).map(|s| s.name.as_str()).collect();
    if !more.is_empty() { left.push(format!("Scenes with colors or several steps, of which the plan has the levels only: {}", more.join(", "))) }
    if h.odd + lost.len() > 0 { left.push(format!("{} between parts a plan does not speak of{}", many(h.odd + lost.len(), "connection", "connections"), if lost.is_empty() { String::new() } else { format!(": {}{}", lost.iter().take(4).map(|l| format!("{} to {}", h.end_said(dr, &l.from, false, ""), h.end_said(dr, &l.to, true, &l.name))).collect::<Vec<_>>().join("; "), if lost.len() > 4 { "; and more" } else { "" }) })) }
    if !h.stood_in.is_empty() { left.push(format!("The driver file these devices run is not on this computer, so the plan has the one they were added with: {}", h.stood_in.join("; "))) }
    if !h.deep.is_empty() { left.push(format!("Parts of devices that a plan has no words for: {}", h.deep.join("; "))) }
    left.extend(inside::told(h));
    let set: usize = h.devs.iter().map(|d| d.props.len()).sum();
    if set > 0 { left.push(format!("Properties: {} that somebody set inside the drivers {} in this plan. A project saved from it has them. Loading the plan onto a controller does not set them", many(set, "value", "values"), if set == 1 { "is" } else { "are" })) }
    if let Some(o) = p.as_object_mut() { o.retain(|_, v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty) && !v.as_object().is_some_and(|o| o.is_empty())) }
    (p, left)
}
fn device(h: &House, d: &Dev) -> Value {
    let mut v = json!({ "name": d.name, "room": h.rooms[d.room].name });
    if !d.file.is_empty() { v["driver"] = json!(d.file) }
    if !d.part_names.is_empty() { v["part names"] = json!(d.part_names) }
    if let Some((_, a)) = &d.address { v["address"] = json!(a) }
    if let Some(w) = d.watts { v["watts"] = json!(w) }
    if !d.props.is_empty() { v["properties"] = json!(d.props) }
    if !d.more.is_empty() { v["more parts"] = json!(d.more) }
    v
}
fn key(k: &Key, next: i64, does: Option<&(&'static str, String)>) -> Value {
    let mut v = json!({ "name": k.name });
    if k.size != 1 { v["size"] = json!(k.size) }
    if k.slot != next { v["number"] = json!(k.slot) }
    if !k.engraving.is_empty() { v["engraving"] = json!(k.engraving) }
    if !k.on.is_empty() && k.on != "0000ff" { v["on color"] = json!(k.on) }
    if !k.off.is_empty() && k.off != "000000" { v["off color"] = json!(k.off) }
    if let Some((how, what)) = does { v[*how] = json!(what) }
    v
}
fn scene(h: &House, s: &Scene) -> Value {
    let lights: serde_json::Map<String, Value> = s.lights.iter().map(|(d, v)| (h.key(*d), json!(v))).collect();
    let mut v = json!({ "name": s.name, "lights": lights });
    if s.ms != 750 { v["seconds"] = json!(s.ms as f64 / 1000.0) }
    let own = own_times(s, |d| Some(h.key(d)));
    if !own.is_empty() { v["light seconds"] = json!(own) }
    if let Some(t) = &s.then { v["then"] = json!(t) }
    v
}

/// The lights that take another time than the scene, by the name a plan has for them, in seconds.
fn own_times(s: &Scene, name: impl Fn(usize) -> Option<String>) -> serde_json::Map<String, Value> { s.times.iter().filter(|(_, ms)| **ms != s.ms).filter_map(|(d, ms)| Some((name(*d)?, json!(*ms as f64 / 1000.0)))).collect() }

// ---------------------------------------------------------------- the plan and the house side by side

type Take = Box<dyn Fn(&mut Value) -> Result<(), String> + Send + Sync>;
/// One difference. `send`: what brings the plan's side into the house, as calls of other areas. `take`: what brings the house's side into the plan.
#[derive(Default)]
pub struct Row {
    /// The same for the same difference the next time, so a choice stays.
    pub id: String,
    /// house, place, floor, room, device, address, driver, connection, uses, button, scene, variable, schedule, script, agent
    pub kind: &'static str,
    pub name: String, pub plan: String, pub house: String,
    pub send: Vec<Value>, /** Why it cannot be sent, or what sending it means beyond the change itself. */ pub send_note: String,
    pub take: Vec<Take>, pub take_note: String,
    /// The item in the project it is about.
    pub item: Option<String>,
}
impl Row {
    fn new(kind: &'static str, id: impl std::fmt::Display, name: impl Into<String>) -> Row { Row { id: low(&format!("{kind}:{id}")), kind, name: name.into(), ..Row::default() } }
    fn is(mut self, plan: impl Into<String>, house: impl Into<String>) -> Row { (self.plan, self.house) = (plan.into(), house.into()); self }
    fn at(mut self, item: &str) -> Row { if !item.is_empty() { self.item = Some(item.into()) } self }
    fn send(mut self, area: &str, op: &str, args: Value) -> Row { self.send.push(json!({ "area": area, "op": op, "args": args })); self }
    fn cannot(mut self, why: impl Into<String>) -> Row { self.send.clear(); self.send_note = why.into(); self }
    fn take(mut self, f: impl Fn(&mut Value) -> Result<(), String> + Send + Sync + 'static) -> Row { self.take.push(Box::new(f)); self }
    fn set(self, part: Value) -> Row { self.take(move |p| tools::change(p, &part, &Value::Null)) }
    /// `send_waits`, `take_waits`: it can go as soon as something else of the list has gone.
    pub fn told(&self) -> Value { let first = |n: &str, w: &str| n.starts_with(w) && n.ends_with(" first"); json!({ "send_waits": first(&self.send_note, "Send "), "take_waits": self.take.is_empty() && first(&self.take_note, "Take "), "id": self.id, "kind": self.kind, "name": self.name, "plan": self.plan, "house": self.house, "send": self.send, "send_note": self.send_note, "takes": !self.take.is_empty(), "take_note": self.take_note, "item": self.item }) }
}
/// Brings the house's side of these rows into the plan: what was taken, and what was not with the reason. New names come last,
/// so that everything else still finds what it is about.
pub fn taken(plan: &Value, rows: &[&Row]) -> (Value, Vec<String>, Vec<Value>) {
    let mut rows = rows.to_vec();
    rows.sort_by_key(|r| match r.kind { "device" if r.id.ends_with("/room") => 1, "device" if r.id.ends_with("/name") => 2, "room" if r.id.ends_with("/name") => 3, _ => 0 });
    let (mut plan, mut done, mut left) = (plan.clone(), vec![], vec![]);
    for r in rows {
        let mut next = plan.clone();
        let is = if r.take.is_empty() { Err(if r.take_note.is_empty() { "A plan has no words for it".to_string() } else { r.take_note.clone() }) } else { r.take.iter().try_for_each(|t| t(&mut next)) };
        match is { Ok(()) => { plan = next; done.push(r.id.clone()) } Err(why) => left.push(json!({ "id": r.id, "name": r.name, "why": why })) }
    }
    (plan, done, left)
}
/// Finds the entry of a plan's device and changes it.
fn on_device(full: String, f: impl Fn(&mut Value) + Send + Sync + 'static) -> impl Fn(&mut Value) -> Result<(), String> + Send + Sync {
    move |p| {
        let d = p["devices"].as_array_mut().and_then(|a| a.iter_mut().find(|d| format!("{}/{}", st(d, "room"), st(d, "name")).eq_ignore_ascii_case(&full))).ok_or_else(|| format!("The plan has no {full}."))?;
        f(d);
        Ok(())
    }
}
/// The buttons of a keypad of a plan. It may be called by its name alone there.
fn on_keys(full: String, f: impl Fn(&mut Vec<Value>) + Send + Sync + 'static) -> impl Fn(&mut Value) -> Result<(), String> + Send + Sync {
    move |p| {
        let own = full.split_once('/').map_or("", |x| x.1).to_string();
        let k = pairs(&p["keypads"]).map(|x| x.0.clone()).find(|k| k.eq_ignore_ascii_case(&full)).or_else(|| pairs(&p["keypads"]).map(|x| x.0.clone()).find(|k| k.eq_ignore_ascii_case(&own))).unwrap_or_else(|| full.clone());
        if !p["keypads"].is_object() { p["keypads"] = json!({}) }
        if !p["keypads"][&k].is_array() { p["keypads"][&k] = json!([]) }
        f(p["keypads"][&k].as_array_mut().expect("made above"));
        Ok(())
    }
}
/// The button of a plan that stands at this place, counted the way the writer counts.
/// The keys that a keypad of a project or of a controller has, by their places.
pub(crate) fn keys_in(pad: &Element) -> Vec<Key> {
    let mut v: Vec<Key> = state(pad).iter().flat_map(|s| s.iter("KEYPAD_BUTTON_INFO")).map(|b| {
        let n = |t: &str| txt(b, t).parse::<i64>().unwrap_or(0);
        let engraved = b.child("ENGRAVING").map(|e| format!("{}{}", e.text, e.children.iter().map(|c| format!("{}{}", c.to_xml(), c.tail)).collect::<String>())).unwrap_or_default();
        Key { slot: n("BUTTON_ID"), size: n("SLOTS").max(1), name: txt(b, "NAME").into(), engraving: human(&engraved), on: txt(b, "ON_COLOR").into(), off: txt(b, "OFF_COLOR").into() }
    }).collect();
    v.sort_by_key(|k| k.slot);
    v
}
/// The key before it that takes a place of this one too. The first is not to blame.
fn shares(keys: &[Key], n: usize) -> Option<&Key> { keys[..n].iter().find(|k| k.slot + k.size > keys[n].slot) }
/// What is not as it should be with the keys of a keypad: missing, on another place, of another size or name, or one too many.
pub(crate) fn keys_beside(pad: &str, want: &[Key], have: &[Key]) -> Vec<String> {
    let same = |a: &Key, b: &Key| a.name.trim() == b.name.trim();
    let mut left: Vec<&Key> = have.iter().collect();
    // Those that are right first: what is left is what somebody looks for.
    let mut open: Vec<&Key> = vec![];
    let mut out = vec![];
    let size = |k: &Key, h: &Key| (k.size != h.size).then(|| format!("{pad}: the key \"{}\" on place {} takes {} place{}, not {}", k.name, k.slot, h.size, if h.size == 1 { "" } else { "s" }, k.size));
    for k in want { match left.iter().position(|h| h.slot == k.slot && same(k, h)) { Some(n) => out.extend(size(k, left.remove(n))), None => open.push(k) } }
    let mut gone = vec![];
    for k in open { match left.iter().position(|h| same(k, h)) { Some(n) => { let h = left.remove(n); out.push(format!("{pad}: the key \"{}\" is on place {}, not on {}", k.name, h.slot, k.slot)); out.extend(size(&Key { slot: h.slot, ..k.clone() }, h)) } None => gone.push(k) } }
    for k in gone { match left.iter().position(|h| h.slot == k.slot) { Some(n) => { let h = left.remove(n); out.push(format!("{pad}: the key on place {} is called \"{}\", not \"{}\"", k.slot, h.name, k.name)); out.extend(size(k, h)) } None => out.push(format!("{pad}: the key \"{}\" on place {} is missing", k.name, k.slot)) } }
    out.extend(left.into_iter().map(|h| format!("{pad}: there is one more key, \"{}\" on place {}", h.name, h.slot)));
    out
}
/// The same for every keypad of a plan that the house has too, by its name.
pub fn keys_apart(p: &House, h: &House) -> Vec<String> {
    p.devs.iter().enumerate().filter(|(_, d)| has_keys(&d.file, &d.keys)).filter_map(|(a, d)| Some((a, d, (0..h.devs.len()).find(|b| low(&p.said(a)) == low(&h.said(*b)))?))).flat_map(|(a, d, b)| keys_beside(&p.said(a), &d.keys, &h.devs[b].keys)).collect()
}
/// A keypad that brings its own keys: a plan leaves them out, and that is no difference.
pub(crate) fn has_keys(file: &str, keys: &[Key]) -> bool { !keys.is_empty() || OUR_KEYPADS.iter().any(|s| file.to_lowercase().starts_with(s)) }
fn slot_of(keys: &[Value], slot: i64) -> Option<usize> {
    let mut places = 0;
    for (n, k) in keys.iter().enumerate() {
        let at = k["number"].as_i64().unwrap_or(places);
        if at == slot { return Some(n) }
        places = at + k["size"].as_i64().unwrap_or(1).max(1);
    }
    None
}
fn edit(full: &str, slot: i64, f: impl Fn(&mut Value) + Send + Sync + 'static) -> impl Fn(&mut Value) -> Result<(), String> + Send + Sync { on_keys(full.into(), move |all| if let Some(n) = slot_of(all, slot) { f(&mut all[n]) }) }

/// Which one of the house each one of the plan is: by its name first; then the only one left over in the same place with the same driver.
fn pairs_of(n: usize, m: usize, same: impl Fn(usize, usize) -> bool, like: &[&dyn Fn(usize, usize) -> bool]) -> Vec<Option<usize>> {
    let (mut out, mut used) = (vec![None; n], HashSet::new());
    for (a, o) in out.iter_mut().enumerate() { if let Some(b) = (0..m).find(|b| !used.contains(b) && same(a, *b)) { *o = Some(b); used.insert(b); } }
    for l in like {
        let open: Vec<usize> = (0..n).filter(|a| out[*a].is_none()).collect();
        let free: Vec<usize> = (0..m).filter(|b| !used.contains(b)).collect();
        for &a in &open {
            let hits: Vec<usize> = free.iter().copied().filter(|b| l(a, *b)).collect();
            if let [b] = hits[..] { if open.iter().filter(|x| l(**x, b)).count() == 1 { out[a] = Some(b); used.insert(b); } }
        }
    }
    out
}

/// Everything in which a plan and a house differ. `p`: the plan as a project ([`Written`]) read the same way, `h`: the house.
pub fn differ(plan: &Value, w: &Written, p: &House, h: &House, dr: &Drivers) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    if low(&p.name) != low(&h.name) {
        let to = h.name.clone();
        out.push(Row::new("house", "name", "Name of the project").is(&p.name, &h.name).at(&h.id).send("system", "rename", json!({ "id": num(&h.id), "name": p.name })).set(json!({ "house": to })));
    }
    where_it_is(plan, h, &mut out);

    // Floors and rooms.
    let floors = pairs_of(p.floors.len(), h.floors.len(), |a, b| low(&p.floors[a].1) == low(&h.floors[b].1), &[]);
    let parent = h.floors.iter().map(|f| f.0.as_str()).find(|i| !i.is_empty()).unwrap_or(&h.id).to_string();
    for (a, _) in floors.iter().enumerate().filter(|x| x.1.is_none()) { out.push(Row::new("floor", &p.floors[a].1, &p.floors[a].1).is("There", "Not there").send("system", "add_location", json!({ "kind": "floor", "parent": num(&parent), "name": p.floors[a].1 }))) }
    let holds = |x: &House, r: usize| x.devs.iter().filter(|d| d.room == r).map(|d| (low(&d.name), low(&d.file))).collect::<HashSet<_>>();
    let rooms = pairs_of(p.rooms.len(), h.rooms.len(), |a, b| low(&p.rooms[a].name) == low(&h.rooms[b].name), &[&|a, b| { let (x, y) = (holds(p, a), holds(h, b)); 2 * x.intersection(&y).count() > x.len().max(y.len()) }]);
    for (a, b) in rooms.iter().enumerate() {
        let (mine, at) = (&p.rooms[a], floors[p.rooms[a].floor]);
        let on = |x: &House, f: usize| format!("There, on {}", x.floors[f].1);
        match b {
            None => {
                let r = Row::new("room", &mine.name, &mine.name).is(on(p, mine.floor), "Not there");
                out.push(match at { Some(f) => r.send("system", "add_location", json!({ "kind": "room", "parent": num(&h.floors[f].0), "name": mine.name })), None => r.cannot(format!("Send the floor {} first", p.floors[mine.floor].1)) });
            }
            Some(b) => {
                let theirs = &h.rooms[*b];
                if low(&mine.name) != low(&theirs.name) {
                    let (from, to) = (mine.name.clone(), theirs.name.clone());
                    out.push(Row::new("room", format!("{}/name", mine.name), &mine.name).is(format!("Called {from}"), format!("Called {to}")).at(&theirs.id).send("system", "rename", json!({ "id": num(&theirs.id), "name": from })).take(move |p| { *p = names::apply(p, &names::Do::RenameRoom(from.clone(), to.clone()))?.0; Ok(()) }));
                }
                if at != Some(theirs.floor) {
                    let (name, to) = (mine.name.clone(), h.floors[theirs.floor].1.clone());
                    let r = Row::new("room", format!("{}/floor", mine.name), &mine.name).is(format!("On {}", p.floors[mine.floor].1), format!("On {to}")).at(&theirs.id);
                    let r = match at { Some(f) => r.send("system", "move", json!({ "id": num(&theirs.id), "parent": num(&h.floors[f].0) })), None => r.cannot(format!("Send the floor {} first", p.floors[mine.floor].1)) };
                    out.push(r.take(move |p| { room_to(p, &name, &to); Ok(()) }));
                }
            }
        }
    }
    let new_room = |r: usize| !rooms.contains(&Some(r));
    for (b, r) in h.rooms.iter().enumerate().filter(|x| new_room(x.0)) {
        let (name, floor) = (r.name.clone(), h.floors[r.floor].1.clone());
        out.push(Row::new("room", &h.rooms[b].name, &r.name).is("Not there", format!("There, on {floor}")).at(&r.id).cannot("Nothing is deleted in the house from here").take(move |p| { room_to(p, &name, &floor); Ok(()) }));
    }

    // Devices.
    let file = |a: usize, b: usize| p.devs[a].file.eq_ignore_ascii_case(&h.devs[b].file);
    let room = |a: usize, b: usize| rooms[p.devs[a].room] == Some(h.devs[b].room);
    let name = |a: usize, b: usize| low(&p.devs[a].name) == low(&h.devs[b].name);
    let devs = pairs_of(p.devs.len(), h.devs.len(), |a, b| room(a, b) && name(a, b), &[&|a, b| name(a, b) && file(a, b), &|a, b| room(a, b) && file(a, b)]);
    // A room of the house by the name the plan has for it.
    let room_here = |r: usize| rooms.iter().position(|x| *x == Some(r)).map_or(h.rooms[r].name.clone(), |r| p.rooms[r].name.clone());
    // What the plan calls something of the house, for what is taken from there: its own name where both have it.
    let known = |d: usize| devs.iter().position(|x| *x == Some(d));
    for (a, b) in devs.iter().enumerate() {
        let (mine, full) = (&p.devs[a], p.key(a));
        let there = |x: &House, d: &Dev| format!("There, {}", if d.file.is_empty() { "without a driver".into() } else { format!("{} in {}", d.file, x.rooms[d.room].name) });
        let Some(b) = *b else {
            let r = Row::new("device", &full, p.said(a)).is(there(p, mine), "Not there");
            out.push(match rooms[mine.room] { Some(r_) => r.send("system", "add_device", json!({ "parent": num(&h.rooms[r_].id), "driver": mine.file, "name": mine.name })), None => r.cannot(format!("Send the room {} first", p.rooms[mine.room].name)) });
            continue;
        };
        let theirs = &h.devs[b];
        if !name(a, b) {
            // It may just have been moved to its room.
            let (from, to, also) = (full.clone(), theirs.name.clone(), format!("{}/{}", room_here(theirs.room), mine.name));
            out.push(Row::new("device", format!("{full}/name"), p.said(a)).is(format!("Called {}", mine.name), format!("Called {to}")).at(&theirs.id).send("system", "rename", json!({ "id": num(&theirs.id), "name": mine.name })).take(move |p| { *p = names::apply(p, &names::Do::RenameDevice(from.clone(), to.clone())).or_else(|e| names::apply(p, &names::Do::RenameDevice(also.clone(), to.clone())).map_err(|_| e))?.0; Ok(()) }));
        }
        if !room(a, b) {
            let (from, to) = (full.clone(), room_here(theirs.room));
            let r = Row::new("device", format!("{full}/room"), p.said(a)).is(format!("In {}", p.rooms[mine.room].name), format!("In {}", h.rooms[theirs.room].name)).at(&theirs.id);
            let r = match rooms[mine.room] { Some(r_) => r.send("system", "move", json!({ "id": num(&theirs.id), "parent": num(&h.rooms[r_].id) })), None => r.cannot(format!("Send the room {} first", p.rooms[mine.room].name)) };
            out.push(r.take(move |p| { *p = names::apply(p, &names::Do::MoveDevice(from.clone(), to.clone()))?.0; Ok(()) }));
        }
        if !file(a, b) {
            let to = theirs.file.clone();
            out.push(Row::new("driver", &full, p.said(a)).is(&mine.file, &to).at(&theirs.id).cannot("Swap the driver on the page of the device in System Design: its connections and programming have to go along").take(on_device(full.clone(), move |d| d["driver"] = json!(to))));
        }
        match (&mine.address, &theirs.address) {
            (Some(x), Some(y)) if low(&x.1) == low(&y.1) => {}
            (None, None) => {}
            (x, y) => {
                let said = |a: &Option<(i64, String)>| a.as_ref().map_or("None".to_string(), |a| a.1.clone());
                let mut r = Row::new("address", &full, p.said(a)).is(said(x), said(y)).at(&theirs.id);
                r = match x { Some((b, addr)) => r.send("connections", "network_set", json!({ "device": num(&theirs.id), "binding": y.as_ref().map_or(*b, |y| y.0), "address": addr })), None => r.cannot("The plan has no address to send") };
                if let Some((_, y)) = y.clone() { r = r.take(on_device(full.clone(), move |d| d["address"] = json!(y))) }
                out.push(r);
            }
        }
        if file(a, b) { if let Some(r) = properties(&full, p.said(a), mine, theirs, w, dr) { out.push(r) } }
    }
    for (b, d) in h.devs.iter().enumerate().filter(|x| known(x.0).is_none()) {
        let mut new = device(h, d);
        // The room by the name the plan has for it.
        if let Some(r) = rooms.iter().position(|x| *x == Some(d.room)) { new["room"] = json!(p.rooms[r].name) }
        let (room, floor) = (st(&new, "room"), h.floors[h.rooms[d.room].floor].1.clone());
        // It waits there without a driver, or speakers stand for it: then the plan says more than its project.
        let waits = list(&plan["devices"]).iter().any(|x| low(&st(x, "room")) == low(&room) && low(&st(x, "name")) == low(&d.name));
        out.push(Row::new("device", h.key(b), h.said(b)).is(if waits { "There, still without a driver" } else { "Not there" }, format!("There, {} in {}", d.file, h.rooms[d.room].name)).at(&d.id).cannot("Nothing is deleted in the house from here").take(move |p| {
            if !list(&p["floors"]).iter().any(|f| list(&f["rooms"]).iter().any(|r| low(&crate::writer::say(r)) == low(&room))) { room_to(p, &room, &floor) }
            tools::change(p, &json!({ "devices": [new] }), &Value::Null)
        }));
    }

    connections(plan, w, p, h, dr, (&rooms, &devs), &mut out);
    buttons(p, h, &devs, &mut out);
    scenes(p, h, &devs, &mut out);
    agents_hold(p, h, &mut out);
    if let (true, Some(x), Some(y)) = (!plan["digital media"].is_null(), p.music, h.music) {
        if rooms[x] != Some(y) {
            let to = room_here(y);
            let r = Row::new("device", "digital media/room", "Digital Media").is(format!("In {}", p.rooms[x].name), format!("In {}", h.rooms[y].name)).cannot("Move it to its room in System Design");
            out.push(if new_room(y) { r.tap(|r| r.take_note = format!("Take the room {to} first")) } else { r.take(move |p| { p["digital media"] = json!(to); Ok(()) }) });
        }
    }

    let have: HashMap<String, &Value> = h.vars.iter().map(|v| (low(&st(&v.1, "name")), &v.1)).collect();
    for (_, v) in p.vars.iter().filter(|v| !have.contains_key(&low(&st(&v.1, "name")))) {
        let kind = match st(v, "kind").as_str() { "text" => 1, "decimal" => 3, "yes/no" => 4, _ => 2 };
        let value = match (&v["value"], kind) { (Value::String(s), 4) => if s == "yes" { "1".into() } else { "0".to_string() }, (_, _) => st(v, "value") };
        out.push(Row::new("variable", st(v, "name"), st(v, "name")).is(format!("There, {}", st(v, "kind")), "Not there").send("agents", "variable_add", json!({ "name": st(v, "name"), "type": kind, "value": value, "description": st(v, "note") })));
    }
    for (_, v) in h.vars.iter().filter(|v| !p.vars.iter().any(|x| low(&st(&x.1, "name")) == low(&st(&v.1, "name")))) {
        let v = v.clone();
        out.push(Row::new("variable", st(&v, "name"), st(&v, "name")).is("Not there", format!("There, {}", st(&v, "kind"))).cannot("Nothing is deleted in the house from here").set(json!({ "variables": [v] })));
    }
    times(p, h, &mut out);
    if let Some(r) = scripts(plan, p, h) { out.push(r) }
    out
}
/// The scripts: those a load of the plan makes (`scripts`, the `do` of a key and so on), and those it brings along as they were
/// read from a house (`programming`), which are compared step by step with the names of what they use, never by numbers.
fn scripts(plan: &Value, p: &House, h: &House) -> Option<Row> {
    let n = |x: usize| if x == 1 { "1 script".to_string() } else { format!("{x} scripts") };
    let none = |x: usize| if x == 0 { "None".to_string() } else { n(x) };
    let carried = list(&plan["programming"]);
    let row = |mine: String, why: String| Some(Row::new("script", "count", "Programming").is(mine, none(h.scripts.len())).cannot(why));
    if carried.is_empty() { return if p.scripts.len() == h.scripts.len() { None } else { row(none(p.scripts.len()), "Scripts are not sent one by one. Copy them on the page Programming".into()) } }
    let said = |e: &Value, names: &Value| {
        let steps = c4_area_programming::remap::step_signatures(&e["script"], names).map_or_else(|_| e["script"].to_string(), |s| s.join("\n"));
        let event = if e["trigger"].is_null() { e["event"].to_string() } else { e["trigger"].to_string() };
        (low(&st(e, "on")), format!("{}|{event}|{}|{steps}", low(&st(e, "on")), e["off"] == true))
    };
    let mut theirs: Vec<(String, String)> = h.programs.iter().map(|e| said(e, &h.programming_names)).collect();
    let mut other: Vec<String> = vec![];
    for e in carried {
        let one = said(e, &plan["programming names"]);
        match theirs.iter().position(|t| t.1 == one.1) { Some(n) => { theirs.remove(n); } None => other.push(st(e, "on")) }
    }
    let mine = format!("{} as read from a house (programming){}", n(carried.len()), if p.scripts.is_empty() { String::new() } else { format!(", and {} of its own", p.scripts.len()) });
    if other.is_empty() && theirs.is_empty() && p.scripts.is_empty() { return None }
    let some = |v: Vec<String>| { let mut v = v; v.sort(); v.dedup(); let more = v.len().saturating_sub(6); v.truncate(6); format!("{}{}", v.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }) };
    let mut why = vec![];
    if !other.is_empty() { why.push(format!("Not in the house, or different there: {}", some(other))) }
    if !theirs.is_empty() { why.push(format!("In the house, and not in the plan or different: {}", some(theirs.into_iter().map(|t| t.0).collect()))) }
    why.push("Scripts are not sent from here. plan/write_programming puts those of a plan into a project file".into());
    row(mine, why.join(". "))
}
/// The answer of `compare` for a plan whose numbers are not those of the controller: how many things of each kind it has, and which
/// of them are not in the house as the plan says.
pub fn counted(p: &House, plan: &Value, rows: &[Row], keys: &[String]) -> (bool, serde_json::Map<String, Value>, Vec<Value>) {
    let groups: [(&str, &[&str], usize); 10] = [
        ("items", &["house", "floor", "room", "device", "driver"], 1 + p.floors.len() + p.rooms.len() + p.devs.len()),
        ("place", &["place"], p.place.as_object().map_or(0, |o| o.len())),
        ("connections", &["connection", "uses"], p.links.len()),
        ("keys", &["button"], p.devs.iter().map(|d| d.keys.len()).sum()),
        ("scenes", &["scene"], p.scenes.len()), ("variables", &["variable"], p.vars.len()),
        ("scripts", &["script"], list(&plan["programming"]).len() + p.scripts.len()),
        ("schedules", &["schedule"], p.times.len()), ("agents", &["agent"], p.announcements.len() + p.button_screens.len()), ("addresses", &["address"], p.devs.iter().filter(|d| d.address.is_some()).count()),
    ];
    let extra = |r: &&Row| r.plan == "Not there";
    let mut out = serde_json::Map::new();
    for (key, kinds, want) in groups {
        let wrong: Vec<String> = if key == "keys" { keys.to_vec() } else { rows.iter().filter(|r| kinds.contains(&r.kind) && !extra(r)).map(|r| format!("{}: {} in the plan, {} in the house", r.name, r.plan, r.house)).collect() };
        let want = want.max(wrong.len());
        if want == 0 { continue }
        out.insert(key.into(), json!({ "want": want, "right": want - wrong.len(), "more": wrong.len().saturating_sub(12), "wrong": wrong.into_iter().take(12).collect::<Vec<_>>() }));
    }
    (keys.is_empty() && !rows.iter().any(|r| !extra(&r)), out, rows.iter().filter(extra).map(|r| json!({ "id": r.item, "name": r.name, "kind": r.kind })).collect())
}
/// What is set in one driver, in the plan and in the house. What a plan gives a controller after loading counts as well.
fn properties(full: &str, said: String, mine: &Dev, theirs: &Dev, w: &Written, dr: &Drivers) -> Option<Row> {
    let mut want = mine.props.clone();
    let set: Vec<_> = w.settings.iter().filter(|s| s.device.eq_ignore_ascii_case(full)).collect();
    if !set.is_empty() {
        let defs = inside::props(dr, &theirs.file);
        for s in set { if let Some(d) = defs.iter().find(|d| d.name == s.name && !d.shows && !d.password && !inside::private(&d.name)) { if inside::as_made(d, &s.value) { want.remove(&s.name); } else { want.insert(s.name.clone(), json!(s.value)); } } }
    }
    let names: std::collections::BTreeSet<&String> = want.keys().chain(theirs.props.keys()).filter(|k| want.get(*k) != theirs.props.get(*k)).collect();
    if names.is_empty() { return None }
    let says = |x: &BTreeMap<String, Value>| names.iter().map(|k| format!("{k}: {}", x.get(*k).map_or("as the driver has it".to_string(), inside::shown))).collect::<Vec<_>>().join(", ");
    let (now, gone): (Vec<_>, Vec<_>) = names.iter().map(|k| ((*k).clone(), theirs.props.get(*k).cloned())).partition(|x| x.1.is_some());
    Some(Row::new("device", format!("{full}/properties"), format!("{said}, its properties")).is(says(&want), says(&theirs.props)).at(&theirs.id).cannot("Set them on the page of the device in System Design").take(on_device(full.to_string(), move |d| {
        let Some(o) = d.as_object_mut() else { return };
        for part in ["properties", "settings"] { if let Some(p) = o.get_mut(part).and_then(Value::as_object_mut) { for (k, _) in now.iter().chain(&gone) { p.remove(k); } } }
        if !now.is_empty() { let p = o.entry("properties").or_insert_with(|| json!({})); for (k, v) in &now { p[k.as_str()] = json!(v) } }
        for part in ["properties", "settings"] { if o.get(part).and_then(Value::as_object).is_some_and(|p| p.is_empty()) { o.remove(part); } }
    })))
}

/// Announcements and button screens, each one as a whole.
fn agents_hold(p: &House, h: &House, out: &mut Vec<Row>) {
    for (part, _, one) in inside::HOLDS {
        let is = |a: &Value, b: &Value| ["name", "room"].iter().all(|k| low(&st(a, k)) == low(&st(b, k)));
        let id = |v: &Value| format!("{part}/{}{}", if v["room"].is_null() { String::new() } else { format!("{}/", st(v, "room")) }, st(v, "name"));
        let title = |v: &Value| format!("{} {}", one[..1].to_uppercase() + &one[1..], st(v, "name"));
        // Only a house with the same rooms and devices can be said in the words of this plan.
        let take = |r: Row, v: &Value| {
            let (rooms, devs) = inside::speaks_of(v);
            let strange = rooms.into_iter().find(|x| !p.rooms.iter().any(|r| low(&r.name) == low(x))).or_else(|| devs.into_iter().find(|x| !(0..p.devs.len()).any(|d| low(&p.key(d)) == low(x))));
            match strange { Some(s) => r.tap(|r| r.take_note = format!("Take {s} first")), None => { let v = v.clone(); r.take(move |p| tools::change(p, &json!({ part: [with_steps(p, part, &v)] }), &Value::Null)) } }
        };
        for v in p.held(part) {
            match h.held(part).iter().find(|x| is(v, x)) {
                None => out.push(Row::new("agent", id(v), title(v)).is("There", "Not there").cannot("Add it on the page Agents, or load the whole plan")),
                Some(x) if x == v => {}
                Some(x) => out.push(take(Row::new("agent", id(v), title(v)).is(entry_said(v, x), entry_said(x, v)).cannot("Change it on the page Agents"), x)),
            }
        }
        for x in h.held(part).iter().filter(|x| !p.held(part).iter().any(|v| is(v, x))) { out.push(take(Row::new("agent", id(x), title(x)).is("Not there", "There").cannot("Nothing is deleted in the house from here"), x)) }
    }
}
/// What one has that the other has not, or has otherwise.
fn entry_said(v: &Value, other: &Value) -> String {
    let say = |v: &Value| match v { Value::Array(a) => a.iter().map(|b| if b.is_object() { st(b, "name") } else { crate::writer::say(b) }).collect::<Vec<_>>().join(", "), Value::Object(o) => o.iter().map(|(k, v)| if v.is_null() { k.clone() } else { format!("{k} {v}%") }).collect::<Vec<_>>().join(", "), v => crate::writer::say(v) };
    let all: Vec<String> = pairs(v).filter(|(k, x)| other[k.as_str()] != **x).map(|(k, x)| format!("{k}: {}", say(x))).collect();
    if all.is_empty() { "Otherwise the same".into() } else { all.join("; ") }
}
/// The house does not say what an entry does in the words of a plan: what the plan says about that stays.
fn with_steps(plan: &Value, part: &str, v: &Value) -> Value {
    let mut v = v.clone();
    let Some(was) = list(&plan[part]).iter().find(|x| ["name", "room"].iter().all(|k| low(&st(x, k)) == low(&st(&v, k)))) else { return v };
    if !was["do"].is_null() { v["do"] = was["do"].clone() }
    for b in v["buttons"].as_array_mut().into_iter().flatten() { if let Some(o) = list(&was["buttons"]).iter().find(|o| low(&st(o, "name")) == low(&st(b, "name"))).filter(|o| !o["do"].is_null()) { b["do"] = o["do"].clone() } }
    v
}
fn num(id: &str) -> Value { id.parse::<i64>().map_or(json!(id), |n| json!(n)) }

/// Puts a room on a floor of the plan, which is made when it is not there.
fn room_to(p: &mut Value, room: &str, floor: &str) {
    if !p["floors"].is_array() { p["floors"] = json!([]) }
    let all = p["floors"].as_array_mut().expect("made above");
    let mut own = json!(room);
    for f in all.iter_mut() { if let Some(r) = f["rooms"].as_array_mut() { if let Some(n) = r.iter().position(|x| low(&crate::writer::say(x)) == low(room)) { own = r.remove(n) } } }
    match all.iter_mut().find(|f| low(&st(f, "name")) == low(floor)) { Some(f) => match f["rooms"].as_array_mut() { Some(r) => r.push(own), None => f["rooms"] = json!([own]) }, None => all.push(json!({ "name": floor, "rooms": [own] })) }
}

/// The place of the house: only what the plan says itself, or what the house has and the plan leaves open.
fn where_it_is(plan: &Value, h: &House, out: &mut Vec<Row>) {
    let (mine, theirs) = (place::spot(plan), place::spot(&h.place));
    let text = |p: Option<(f64, f64)>| p.map_or("Not set".to_string(), |p| { let t = c4_place::position_text(p.0, p.1); format!("{}, {}", t.0, t.1) });
    if match (mine, theirs) { (Some(a), Some(b)) => c4_place::away(a, b) > 0.2, (None, None) => false, _ => true } {
        let mut r = Row::new("place", "position", "Place on the map").is(text(mine), text(theirs));
        r = if mine.is_some() { r.send("system", "set_project", json!({ "field": "position", "value": text(mine) })) } else { r.cannot("The plan has no place to send") };
        if theirs.is_some() { r = r.set(json!({ "latitude": h.place["latitude"], "longitude": h.place["longitude"] })) }
        out.push(r);
    }
    for (k, field, what) in [("city", "city_name", "City"), ("zip", "zipcode", "Zip code"), ("country", "country_code", "Country"), ("timezone", "timezone", "Time zone"), ("scale", "scale", "Temperature scale")] {
        let (a, b) = (st(plan, k), st(&h.place, k));
        if low(&a) == low(&b) || (a.trim().is_empty() && b.trim().is_empty()) { continue }
        let or_none = |s: &str| if s.trim().is_empty() { "Not set".to_string() } else { s.trim().into() };
        let mut args = json!({ "field": field, "value": a.trim() });
        if k == "timezone" { args["confirm"] = json!(true) }
        let mut r = Row::new("place", k, what).is(or_none(&a), or_none(&b));
        r = if a.trim().is_empty() { r.cannot("The plan says nothing about it") } else { r.send("system", "set_project", args) };
        if k == "timezone" && !a.trim().is_empty() { r.send_note = "The controller may start again when its time zone changes".into() }
        if !b.trim().is_empty() { let mut part = json!({}); part[k] = json!(b.trim()); r = r.set(part) }
        out.push(r);
    }
}

type Pairs<'a> = (&'a [Option<usize>], &'a [Option<usize>]);
fn connections(plan: &Value, w: &Written, p: &House, h: &House, dr: &Drivers, (rooms, devs): Pairs, out: &mut Vec<Row>) {
    let scene = |n: usize| h.scenes.iter().position(|s| low(&s.name) == low(&p.scenes[n].name));
    // An end of the plan as the same end of the house.
    let there = |s: &Side| match s { Side::Dev(d, part, b) => devs[*d].map(|d| Side::Dev(d, *part, *b)), Side::Room(r, b) => rooms[*r].map(|r| Side::Room(r, *b)), Side::Scene(n, how) => scene(*n).map(|n| Side::Scene(n, *how)) };
    let back = |s: &Side| match s { Side::Dev(d, part, b) => devs.iter().position(|x| x == &Some(*d)).map(|d| Side::Dev(d, *part, *b)), Side::Room(r, b) => rooms.iter().position(|x| x == &Some(*r)).map(|r| Side::Room(r, *b)), Side::Scene(n, how) => p.scenes.iter().position(|s| low(&s.name) == low(&h.scenes[*n].name)).map(|n| Side::Scene(n, *how)) };
    let of = |x: &House, to: &Side| x.links.iter().filter(|l| l.to == *to).cloned().collect::<Vec<_>>();
    // Every input once: those of the plan, then what only the house has.
    let mut done: HashSet<Side> = HashSet::new();
    let mut all: Vec<(Option<Side>, Option<Side>)> = vec![];
    for l in &p.links { let t = there(&l.to); if done.insert(l.to.clone()) { all.push((Some(l.to.clone()), t)) } }
    for l in &h.links { if all.iter().any(|x| x.1.as_ref() == Some(&l.to)) { continue } all.push((back(&l.to), Some(l.to.clone()))) }
    let mut follow: HashSet<(usize, &str)> = HashSet::new();
    for (mine, theirs) in all {
        let (a, b) = (mine.as_ref().map(|s| of(p, s)).unwrap_or_default(), theirs.as_ref().map(|s| of(h, s)).unwrap_or_default());
        let want: HashSet<Option<Side>> = a.iter().map(|l| there(&l.from)).collect();
        let is: HashSet<Option<Side>> = b.iter().map(|l| Some(l.from.clone())).collect();
        if want == is { continue }
        let said = |x: &House, v: &[Link]| if v.is_empty() { "Nothing".to_string() } else { v.iter().map(|l| x.end_said(dr, &l.from, false, "")).collect::<Vec<_>>().join(" and ") };
        // Its name in the plan where it has one there.
        let (x, to, name) = match (&mine, &theirs) { (Some(s), _) => (p, s, a.first()), (_, Some(s)) => (h, s, b.first()), _ => continue };
        let pad = x.pads_link(to).and_then(|(d, slot)| Some((d, slot, x.devs[d].keys.iter().find(|k| k.slot == slot)?)));
        let mut what = x.end_said(dr, to, true, name.map_or("", |l| &l.name));
        let mut id = what.clone();
        let mut kind = "connection";
        let word = match to { Side::Room(r, b) => uses(*b).map(|u| (*r, u.0, u.1)), _ => None };
        if let Some((d, slot, k)) = pad { (what, id, kind) = (format!("{}, button {}", x.said(d), k.name), format!("{}/{slot}", x.key(d)), "button") }
        else if let Some((r, w, n)) = word {
            // The volume goes with the sound: one line for both, unless only the volume is another one.
            if n == 0 { follow.insert((r, w)); } else if follow.contains(&(r, w)) { continue }
            (what, id, kind) = (format!("{}, {}{}", x.rooms[r].name, point(w), if n > 0 { " (volume)" } else { "" }), format!("{}/{w}/{n}", x.rooms[r].name), "uses");
        }
        let mut r = Row::new(kind, format!("{id}/line"), what).is(said(p, &a), said(h, &b));
        // Into the house.
        let target = theirs.as_ref().and_then(|s| h.who(s));
        if let Some(t) = &target { r = r.at(&t.0) }
        let waits = a.iter().map(|l| &l.from).chain(mine.as_ref()).find_map(|s| if there(s).is_some() { None } else { Some(match s { Side::Dev(d, ..) => p.said(*d), Side::Room(r, _) => p.rooms[*r].name.clone(), Side::Scene(n, _) => format!("the scene {}", p.scenes[*n].name) }) });
        r = match (waits, &target) {
            (Some(n), _) => r.cannot(format!("Send {n} first")),
            (_, None) => r.cannot("The house has no such connection"),
            (_, Some((dev, _))) => {
                // What goes into which input: with the sound of a room goes its volume.
                let mut lines: Vec<(Side, &Link)> = a.iter().filter_map(|l| Some((theirs.clone()?, l))).collect();
                if let (Some((r, w, 0)), Some(Side::Room(there_, _))) = (word, &theirs) {
                    let more: Vec<i64> = ROOM.iter().filter(|x| x.0 == w).flat_map(|x| x.1.iter().skip(1).map(|b| b.1)).collect();
                    lines.extend(more.iter().flat_map(|b| p.links.iter().filter(|l| mine.is_some() && l.to == Side::Room(r, *b)).map(|l| (Side::Room(*there_, *b), l))));
                }
                let mut known = true;
                for (to, l) in &lines {
                    let has = of(h, to);
                    let Some(from) = there(&l.from) else { known = false; continue };
                    if has.iter().any(|x| x.from == from) { continue }
                    let giver = match &from { Side::Scene(n, how) if !h.lighting.is_empty() => Some((h.lighting.clone(), 3 * h.scenes[*n].id.parse::<i64>().unwrap_or(0) + 1 + *how as i64)), s => h.who(s) };
                    match (giver, h.who(to)) { (Some((g, gb)), Some((_, tb))) => r = r.send("connections", "connect", json!({ "device": num(dev), "binding": tb, "to_device": num(&g), "to_binding": gb, "class": l.kind, "replace": !has.is_empty() })), _ => known = false }
                }
                if lines.is_empty() { for l in &b { if let Some((_, tb)) = h.who(&l.to) { r = r.send("connections", "disconnect", json!({ "device": num(dev), "binding": tb })); break } } }
                if known { r } else { r.cannot("The house has no such connection") }
            }
        };
        // Into the plan.
        let theirs_first = b.first().cloned();
        let from = theirs_first.as_ref().map(|l| back(&l.from));
        let new = theirs_first.as_ref().map(|l| Link { from: back(&l.from).unwrap_or(l.from.clone()), to: mine.clone().unwrap_or(l.to.clone()), ..l.clone() });
        if matches!(from, Some(None)) || mine.is_none() {
            let who = match (&from, &theirs_first) { (Some(None), Some(l)) => match &l.from { Side::Dev(d, ..) => h.said(*d), Side::Scene(n, _) => format!("the scene {}", h.scenes[*n].name), Side::Room(r, _) => h.rooms[*r].name.clone() }, _ => match &theirs { Some(Side::Dev(d, ..)) => h.said(*d), Some(Side::Room(r, _)) => h.rooms[*r].name.clone(), _ => String::new() } };
            r.take_note = format!("Take {who} first");
        } else if let Some((d, slot, _)) = pad {
            let does = new.as_ref().and_then(|l| p.does(dr, &l.from));
            if b.is_empty() || does.is_some() { r = r.take(edit(&p.key(d), slot, move |k| { if let Some(o) = k.as_object_mut() { for w in SCENE.iter().chain(&["toggle", "on", "off"]) { o.remove(*w); } } if let Some((how, what)) = &does { k[*how] = json!(what) } })) }
        } else if let Some((room, w, 0)) = word {
            let (room, written) = (p.rooms[room].name.clone(), new.as_ref().map(|l| p.gives(dr, l)));
            if !matches!(written, Some(None)) {
                let value = written.flatten();
                r = r.take(move |p| {
                    if !p["rooms"].is_object() { p["rooms"] = json!({}) }
                    let k = pairs(&p["rooms"]).map(|x| x.0.clone()).find(|k| k.eq_ignore_ascii_case(&room)).unwrap_or(room.clone());
                    match &value { Some(v) => p["rooms"][&k][w] = json!(v), None if w == "watch sound" => p["rooms"][&k][w] = json!(""), None => if let Some(o) = p["rooms"][&k].as_object_mut() { o.remove(w); } }
                    Ok(())
                });
            }
        } else if word.is_none() {
            // The cable of the plan that goes into this input today.
            let old = mine.as_ref().and_then(|s| { let (Side::Dev(d, ..), Some(e)) = (s, p.end(dr, s, true)) else { return None }; let full = p.key(*d); w.joined.iter().find(|j| !j.room && j.to == full && j.into == e.name && a.iter().any(|l| matches!(l.from, Side::Dev(g, ..) if p.key(g) == j.from)))?.cable }).map(|n| plan["cables"][n].clone());
            let cable = new.as_ref().map(|l| p.cable(dr, l));
            if !matches!(cable, Some(None)) {
                let cable = cable.flatten();
                r = r.take(move |p| {
                    if !p["cables"].is_array() { p["cables"] = json!([]) }
                    let all = p["cables"].as_array_mut().expect("made above");
                    let at = old.as_ref().and_then(|o| all.iter().position(|c| c == o));
                    match (at, &cable) { (Some(n), Some(c)) => { let mut c = c.clone(); if !all[n]["key"].is_null() { c["key"] = all[n]["key"].clone() } all[n] = c } (Some(n), None) => { all.remove(n); } (None, Some(c)) => all.push(c.clone()), (None, None) => {} }
                    Ok(())
                });
            }
        }
        if r.take.is_empty() && r.take_note.is_empty() { r.take_note = "A plan has no words for this one".into() }
        out.push(r);
    }
}
/// What a person calls the use of a room.
fn point(w: &str) -> &'static str { match w { "watch" => "what it watches", "watch sound" => "sound of the picture", "listen" => "music", "temperature" => "thermostat", "security" => "alarm", _ => "menus on the TV" } }

fn buttons(p: &House, h: &House, devs: &[Option<usize>], out: &mut Vec<Row>) {
    for (a, b) in devs.iter().enumerate().filter_map(|(a, b)| Some((a, (*b)?))) {
        let (mine, theirs) = (&p.devs[a], &h.devs[b]);
        let Some(pad) = theirs.pad.and_then(|x| if x == 0 { Some(theirs.id.clone()) } else { theirs.parts.get(x - 1)?.clone() }) else { continue };
        if !has_keys(&mine.file, &mine.keys) { continue }
        let full = p.key(a);
        for k in &mine.keys {
            let id = format!("{full}/{}", k.slot);
            let said = |k: &Key| format!("{}{}", k.name, if k.size > 1 { format!(", {} places high", k.size) } else { String::new() });
            let Some(t) = theirs.keys.iter().find(|t| t.slot == k.slot) else {
                let mut r = Row::new("button", &id, format!("{}, button {}", p.said(a), k.name)).is(said(k), "Not there").at(&theirs.id).send("system", "add_button", json!({ "id": num(&pad), "kind": "button", "button": k.slot, "name": k.name, "slots": k.size.min(3) }));
                if !k.engraving.is_empty() { r = r.send("system", "set_engraving", json!({ "texts": [{ "id": num(&pad), "button": k.slot, "text": k.engraving }] })) }
                out.push(r);
                continue;
            };
            let title = format!("{}, button {}", p.said(a), k.name);
            if t.name.trim() != k.name.trim() {
                let to = t.name.clone();
                out.push(Row::new("button", format!("{id}/name"), &title).is(format!("Called {}", k.name), format!("Called {}", t.name)).at(&theirs.id).send("system", "set_button", json!({ "id": num(&pad), "of": "keypad", "button": k.slot, "field": "name", "value": k.name })).take(edit(&full, k.slot, move |k| k["name"] = json!(to))));
            }
            if human(&t.engraving) != human(&k.engraving) {
                let (to, or_none) = (t.engraving.clone(), |s: &str| if s.is_empty() { "Nothing engraved".to_string() } else { format!("Engraved {s}") });
                let r = Row::new("button", format!("{id}/engraving"), &title).is(or_none(&k.engraving), or_none(&t.engraving)).at(&theirs.id).send("system", "set_engraving", json!({ "texts": [{ "id": num(&pad), "button": k.slot, "text": k.engraving }] }));
                out.push(r.take(edit(&full, k.slot, move |k| if to.is_empty() { if let Some(o) = k.as_object_mut() { o.remove("engraving"); } } else { k["engraving"] = json!(to) })));
            }
            if t.size != k.size {
                let to = t.size;
                out.push(Row::new("button", format!("{id}/size"), &title).is(format!("{} high", k.size), format!("{} high", t.size)).at(&theirs.id).send("system", "arrange_buttons", json!({ "id": num(&pad), "buttons": [{ "button": k.slot, "slots": k.size.min(3) }] })).take(edit(&full, k.slot, move |k| k["size"] = json!(to))));
            }
        }
        for (n, t) in theirs.keys.iter().enumerate().filter(|(_, t)| !mine.keys.iter().any(|k| k.slot == t.slot)) {
            let new = { let mut v = key(t, -1, None); v["number"] = json!(t.slot); if shares(&theirs.keys, n).is_some() { v["shares place"] = json!(true) } v };
            let slot = t.slot;
            out.push(Row::new("button", format!("{full}/{}", t.slot), format!("{}, button {}", p.said(a), t.name)).is("Not there", &t.name).at(&theirs.id).cannot("Nothing is deleted in the house from here").take(on_keys(full.clone(), move |all| {
                // In the order of the places, and numbered only where the count would be another one.
                let mut places = 0;
                let mut at = all.len();
                for (n, k) in all.iter().enumerate() { let s = k["number"].as_i64().unwrap_or(places); if s > slot { at = n; break } places = s + k["size"].as_i64().unwrap_or(1).max(1) }
                // The ones behind it keep their places.
                let mut places = 0;
                for (n, k) in all.iter_mut().enumerate() { let s = k["number"].as_i64().unwrap_or(places); places = s + k["size"].as_i64().unwrap_or(1).max(1); if n >= at { k["number"] = json!(s) } }
                all.insert(at, new.clone());
            })));
        }
    }
}

fn scenes(p: &House, h: &House, devs: &[Option<usize>], out: &mut Vec<Row>) {
    let said = |x: &House, l: &BTreeMap<usize, i64>| if l.is_empty() { "No lights".to_string() } else { l.iter().map(|(d, v)| format!("{} {v}%", x.said(*d))).collect::<Vec<_>>().join(", ") };
    for s in &p.scenes {
        let id = s.name.as_str();
        let Some(t) = h.scenes.iter().find(|t| low(&t.name) == low(&s.name)) else {
            out.push(Row::new("scene", id, &s.name).is(said(p, &s.lights), "Not there").send("agents", "scene_add", json!({ "name": s.name })).tap(|r| r.send_note = "Its lights follow as the next difference".into()));
            continue;
        };
        let want: BTreeMap<usize, i64> = s.lights.iter().filter_map(|(d, v)| Some((devs[*d]?, *v))).collect();
        let slow: BTreeMap<usize, i64> = s.times.iter().filter_map(|(d, v)| Some((devs[*d]?, *v))).collect();
        let waits = s.lights.keys().find(|d| devs[**d].is_none()).map(|d| p.said(*d));
        if want == t.lights && waits.is_none() && slow == t.times { continue }
        // The light part of a device is what a scene holds.
        let light = |d: usize| h.lights.get(&d).map(|i| num(i));
        let whole = |x: &House, s: &Scene| format!("{} in {} s{}", said(x, &s.lights), s.ms as f64 / 1000.0, own_times(s, |d| Some(x.said(d))).iter().map(|(l, v)| format!(", {l} in {v} s")).collect::<String>());
        let mut r = Row::new("scene", format!("{id}/lights"), &s.name).is(whole(p, s), whole(h, t));
        let scene = num(&t.id);
        let fresh: Vec<Value> = want.keys().filter(|d| !t.lights.contains_key(d)).filter_map(|d| light(*d)).collect();
        if !fresh.is_empty() { r = r.send("agents", "scene_members_add", json!({ "scene_id": scene, "device_ids": fresh })) }
        let mut levels: BTreeMap<(i64, i64), Vec<Value>> = BTreeMap::new();
        for (d, v) in &want { let ms = slow.get(d).copied().unwrap_or(s.ms); if t.lights.get(d) != Some(v) || t.times.get(d) != Some(&ms) { if let Some(l) = light(*d) { levels.entry((*v, ms)).or_default().push(l) } } }
        for ((v, ms), ids) in levels { r = r.send("agents", "scene_apply", json!({ "scene_id": scene, "device_ids": ids, "set": { "level": v, "level_rate": ms } })) }
        for d in t.lights.keys().filter(|d| !want.contains_key(d)) { if let Some(l) = light(*d) { r = r.send("agents", "scene_member_remove", json!({ "scene_id": scene, "device_id": l })) } }
        if let Some(w) = waits { r = r.cannot(format!("Send {w} first")) }
        if t.more && !r.send.is_empty() { r = r.cannot("In the house it has colors or several steps, which a plan does not say. Change it on the page Agents") }
        let mut lights = serde_json::Map::new();
        let mut unknown = None;
        for (d, v) in &t.lights { match devs.iter().position(|x| *x == Some(*d)) { Some(a) => { lights.insert(p.key(a), json!(v)); } None => unknown = Some(h.said(*d)) } }
        match unknown {
            Some(u) => r.take_note = format!("Take {u} first"),
            None => { let (name, ms, own) = (s.name.clone(), t.ms, own_times(t, |d| devs.iter().position(|x| *x == Some(d)).map(|a| p.key(a)))); r = r.take(move |p| { if let Some(s) = p["scenes"].as_array_mut().and_then(|a| a.iter_mut().find(|s| low(&st(s, "name")) == low(&name))) { s["lights"] = json!(lights); s["seconds"] = json!(ms as f64 / 1000.0); if own.is_empty() { if let Some(o) = s.as_object_mut() { o.remove("light seconds"); } } else { s["light seconds"] = json!(own) } } Ok(()) }) }
        }
        out.push(r);
    }
    for t in h.scenes.iter().filter(|t| !p.scenes.iter().any(|s| low(&s.name) == low(&t.name))) {
        let mut v = scene(h, t);
        let mut lights = serde_json::Map::new();
        let mut unknown = None;
        for (d, l) in &t.lights { match devs.iter().position(|x| *x == Some(*d)) { Some(a) => { lights.insert(p.key(a), json!(l)); } None => unknown = Some(h.said(*d)) } }
        v["lights"] = json!(lights);
        if !v["light seconds"].is_null() { v["light seconds"] = json!(own_times(t, |d| devs.iter().position(|x| *x == Some(d)).map(|a| p.key(a)))) }
        // The other scene may not be here yet, and a plan that names one it does not have is wrong.
        if t.then.as_ref().is_some_and(|n| !p.scenes.iter().any(|s| low(&s.name) == low(n))) { v.as_object_mut().expect("made here").remove("then"); }
        let mut r = Row::new("scene", &t.name, &t.name).is("Not there", said(h, &t.lights)).cannot("Nothing is deleted in the house from here");
        match unknown { Some(u) => r.take_note = format!("Take {u} first"), None => r = r.set(json!({ "scenes": [v] })) }
        out.push(r);
    }
}
impl Row { fn tap(mut self, f: impl FnOnce(&mut Row)) -> Row { f(&mut self); self } }

fn times(p: &House, h: &House, out: &mut Vec<Row>) {
    let said = |v: &Option<Value>| v.as_ref().map_or("Something a plan has no words for".to_string(), |v| { let m = v["minutes"].as_i64().unwrap_or(0); let at = match m { 0 => st(v, "at"), m => format!("{} minutes {} {}", m.abs(), if m < 0 { "before" } else { "after" }, st(v, "at")) }; let days = match &v["days"] { Value::Null => "every day".into(), Value::Array(d) => d.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "), d => crate::writer::say(d) }; format!("{at}, {days}") });
    let args = |v: &Value| {
        let clock = st(v, "at").split_once(':').and_then(|(a, b)| Some(a.parse::<i64>().ok()? * 60 + b.parse::<i64>().ok()?));
        let mask: i64 = match &v["days"] { Value::Null => 127, Value::String(s) if s == "weekdays" => 62, Value::String(s) if s == "weekends" => 65, d => list(d).iter().filter_map(|d| ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].iter().position(|x| Some(*x) == d.as_str())).fold(0, |m, d| m | 1 << d) };
        json!({ "name": st(v, "name"), "offset": match (clock, st(v, "at").as_str()) { (Some(_), _) => 0, (_, "sunrise") => 1, _ => 2 }, "offset_minutes": clock.unwrap_or(v["minutes"].as_i64().unwrap_or(0)), "frequency": if mask == 127 { 1 } else { 2 }, "daymask": mask })
    };
    for (_, name, v) in &p.times {
        let Some(v) = v else { continue };
        match h.times.iter().find(|t| low(&t.1) == low(name)) {
            None => out.push(Row::new("schedule", name, name).is(said(&Some(v.clone())), "Not there").send("agents", "schedule_save", args(v)).tap(|r| r.send_note = "Only the time: what it does is programming".into())),
            Some(t) if t.2.as_ref() == Some(v) => {}
            Some(t) => {
                let mut a = args(v);
                a["event_id"] = num(&t.0);
                let mut r = Row::new("schedule", name, name).is(said(&Some(v.clone())), said(&t.2)).send("agents", "schedule_save", a);
                match t.2.clone() {
                    Some(new) => { let name = name.clone(); r = r.take(move |p| { if let Some(s) = p["schedules"].as_array_mut().and_then(|a| a.iter_mut().find(|s| low(&st(s, "name")) == low(&name))) { for k in ["at", "minutes", "days"] { match new.get(k) { Some(v) => s[k] = v.clone(), None => if let Some(o) = s.as_object_mut() { o.remove(k); } } } } Ok(()) }) }
                    None => r.take_note = "A plan has no words for this one".into(),
                }
                out.push(r);
            }
        }
    }
    for (_, name, v) in h.times.iter().filter(|t| !p.times.iter().any(|x| low(&x.1) == low(&t.1))) {
        let r = Row::new("schedule", name, name).is("Not there", said(v)).cannot("Nothing is deleted in the house from here");
        out.push(match v.clone() { Some(v) => r.set(json!({ "schedules": [v] })), None => r.tap(|r| r.take_note = "A plan has no words for this one".into()) });
    }
}
