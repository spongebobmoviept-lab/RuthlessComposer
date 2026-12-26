//! Racks: which piece of gear stands in which space. An extra: a plan without one misses nothing, and nothing of it goes
//! into the project.
//!
//! A space is 1.75 inches high (1 U) and is counted from the bottom, like the numbers on the rails. What a device takes
//! comes from the maker's data sheet where we have read one, else from what such a thing usually takes: that is a guess,
//! and is shown as one until somebody says how high it is.

use crate::look::Names;
use crate::writer::{list, pairs, say, st};
use c4_ctx::{json, Value};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// How high a rack is when the plan does not say it.
pub const HIGH: i64 = 42;
/// Higher than this stands in no house.
pub const MOST: i64 = 60;
/// How high racks usually are.
pub const USUAL: [i64; 7] = [8, 12, 16, 21, 27, 35, 42];
/// As many small things stand side by side on one shelf.
const SIDE: usize = 3;

/// What is in a rack besides the devices of the plan.
pub struct Part { pub key: &'static str, pub name: &'static str, pub size: i64, pub about: &'static str }
pub static PARTS: [Part; 10] = [
    Part { key: "shelf", name: "Shelf", size: 2, about: "For everything that cannot be screwed to the rails. Things can be dropped on it" },
    Part { key: "patch panel", name: "Patch panel", size: 1, about: "Where the network cables of the house end" },
    Part { key: "vent", name: "Vent plate", size: 1, about: "Lets the heat out" },
    Part { key: "blank", name: "Blank plate", size: 1, about: "Closes a space" },
    Part { key: "brush", name: "Brush plate", size: 1, about: "Cables go through it to the back" },
    Part { key: "power", name: "Power strip", size: 1, about: "Outlets, also at the back" },
    Part { key: "battery", name: "Battery backup", size: 2, about: "Keeps things running when the power fails" },
    Part { key: "drawer", name: "Drawer", size: 2, about: "For remotes, tools and papers" },
    Part { key: "fan", name: "Fans", size: 1, about: "Blow the heat out" },
    Part { key: "other", name: "Something else", size: 1, about: "A modem from the provider: anything the plan does not have" },
];
pub fn part(key: &str) -> Option<&'static Part> { PARTS.iter().find(|p| p.key.eq_ignore_ascii_case(key.trim())) }

/// How a device goes into a rack.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fit {
    /// What it is there: `controller`, `amplifier`, `box`. It decides how it is drawn.
    pub kind: String,
    /// The spaces it takes.
    pub size: i64,
    /// From the maker's data sheet. Otherwise it is what such a thing usually takes.
    pub known: bool,
    /// It is screwed to the rails. Without ears it stands on a shelf.
    pub ears: bool,
}

/// Read in the makers' data sheets in December 2026: words of the model, spaces, ears that come with it.
static KNOWN: [(&[&str], i64, bool); 8] = [
    (&["core5", "core 5", "ca10", "ca 10", "ea5", "ea 5", "core3", "core 3"], 1, true),
    (&["core1", "core 1", "corelite", "core lite", "ca1", "ca 1", "ea1", "ea 1", "ea3", "ea 3"], 1, false),
    (&["ams8", "ams8v2"], 1, true),
    (&["ams16", "ams24"], 2, true),
    (&["ea rsp 2d"], 1, true),
    (&["ea rsp 8d", "ea rsp 12d", "ea rsp 16d"], 2, true),
    (&["wb 800 ipvm 12", "wb 800vps ipvm 12"], 1, true),
    (&["wb 700 ipv 12", "wb 700ch ipv 12"], 1, true),
];

/// Whole words, so that "ups" is not found in "groups".
pub(crate) fn words(t: &str) -> String { format!(" {} ", t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")) }

/// How this device goes into a rack, or None for what hangs on a wall or stands in a room. `d`: as `look` tells it.
pub fn fit(d: &Value) -> Option<Fit> {
    let text = words(&["name", "kind", "maker", "model", "what", "driver"].map(|k| st(d, k)).join(" "));
    let has = |all: &[&str]| all.iter().any(|w| text.contains(&format!(" {w} ")));
    // A rack stands in no rack.
    if st(d, "kind").eq_ignore_ascii_case("rack") { return None }
    let icon = d["icon"].as_str().unwrap_or("");
    if crate::ports::panel(d) { return Some(Fit { kind: "patch panel".into(), size: 1, known: false, ears: true }) }
    let (kind, size, ears) = match icon {
        // On a wall, in a room, in the lighting panel (the modules that feed lights), or only a program.
        "light" | "dimmer" | "switch" | "relay" | "outlet" | "table" | "zigbee" | "keypad" | "grid" | "touchscreen" | "remote" | "tv" | "projector" | "speaker" | "blinds" | "thermostat" | "fan" | "fireplace" | "pool" | "water" | "sprinkler" | "lock" | "unlock" | "motion" | "sensor" | "doorstation" | "garage" | "wifi" | "agent" | "music" | "voice" => return None,
        _ if has(&["ups", "battery"]) => ("battery", 2, true),
        _ if has(&["wattbox", "pdu", "power strip", "power conditioner", "power center"]) => ("power", 1, true),
        _ if has(&["nvr", "dvr", "recorder"]) => ("recorder", 1, true),
        // A camera or the alarm hangs somewhere in the house.
        "camera" | "security" | "contact" => return None,
        _ if has(&["router", "firewall", "dream machine", "udm"]) => ("router", 1, true),
        "network" if has(&["bridge", "hub"]) => ("box", 1, false),
        "network" => ("network", 1, true),
        "controller" => ("controller", 1, true),
        "receiver" => ("receiver", 4, true),
        "amplifier" if has(&["matrix", "audio switch", "video switch", "hdmi switch"]) => ("matrix", 1, true),
        "amplifier" => ("amplifier", 2, true),
        _ => ("box", 1, false),
    };
    let known = KNOWN.iter().find(|k| has(k.0));
    Some(Fit { kind: kind.into(), size: known.map_or(size, |k| k.1), known: known.is_some(), ears: known.map_or(ears, |k| k.2) })
}

/// A room that is there for the gear.
pub fn away(room: &str) -> bool { let t = words(room); ["rack", "racks", "equipment", "eq", "server", "head end", "headend", "it", "av closet", "network closet"].iter().any(|w| t.contains(&format!(" {w} "))) }

// ------------------------------------------------------------------ the spaces

/// What takes spaces on one side of a rack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block { pub at: i64, pub size: i64, pub back: bool }
/// Whether it can stand there.
pub fn free(all: &[Block], b: Block, spaces: i64) -> bool { b.at >= 1 && b.size >= 1 && b.at + b.size - 1 <= spaces && !all.iter().any(|o| o.back == b.back && o.at < b.at + b.size && b.at < o.at + o.size) }
/// The nearest place where it fits, no more than `reach` spaces away.
pub fn near(all: &[Block], b: Block, spaces: i64, reach: i64) -> Option<i64> { (0..=reach).flat_map(|n| [b.at - n, b.at + n]).find(|at| free(all, Block { at: *at, ..b }, spaces)) }

/// What is written wrong. What stands in another's way is no mistake of the plan: see [`told`].
pub fn wrong(plan: &Value) -> Vec<String> {
    let mut out = vec![];
    if !plan["racks"].is_null() && !plan["racks"].is_array() { return vec!["\"racks\" is a list".into()] }
    for (i, r) in list(&plan["racks"]).iter().enumerate() {
        let me = format!("The rack {}", Some(st(r, "name")).filter(|n| !n.is_empty()).map_or_else(|| format!("number {}", i + 1), |n| format!("\"{n}\"")));
        for (k, _) in pairs(r) { if !["name", "room", "spaces", "gear"].contains(&k.as_str()) { out.push(format!("{me}: \"{k}\" is not a part of a rack (name, room, spaces, gear)")) } }
        if !r["spaces"].is_null() && r["spaces"].as_i64().is_none_or(|n| !(1..=MOST).contains(&n)) { out.push(format!("{me}: \"spaces\" is how high it is, a number from 1 to {MOST}")) }
        if !r["gear"].is_null() && !r["gear"].is_array() { out.push(format!("{me}: \"gear\" is a list")) }
        for g in list(&r["gear"]) {
            let it = Some(st(g, "device")).filter(|d| !d.is_empty()).or_else(|| Some(st(g, "name"))).filter(|d| !d.is_empty()).unwrap_or_else(|| st(g, "is"));
            for (k, _) in pairs(g) {
                // Ports belong to a device, which stands here by its name.
                let made = match (k.as_str(), part(&st(g, "is")).map(|p| p.key)) { ("ports", Some("patch panel")) => Some(("patch panel", "patch panel")), ("outlets", Some("power")) => Some(("power strip", "power strip")), ("outlets", Some("battery")) => Some(("battery", "battery")), _ => None };
                if let Some((what, kind)) = made { out.push(format!("{me}, \"{it}\": \"{k}\" belongs to a device: write the {what} under \"devices\" with the kind \"{kind}\", and name it here as \"device\"")); continue }
                if !["at", "size", "device", "is", "name", "holds", "back"].contains(&k.as_str()) { out.push(format!("{me}, \"{it}\": \"{k}\" is not known there (at, size, device, is, name, holds, back)")) }
            }
            if g["at"].as_i64().is_none_or(|n| n < 1) { out.push(format!("{me}, \"{it}\": \"at\" is the lowest space it takes, counted from the bottom, from 1 on")) }
            if !g["size"].is_null() && g["size"].as_i64().is_none_or(|n| !(1..=MOST).contains(&n)) { out.push(format!("{me}, \"{it}\": \"size\" is how many spaces it takes")) }
            match (g["device"].as_str(), g["is"].as_str()) {
                (Some(_), None) => {}
                (None, Some(k)) if part(k).is_some() => {}
                (None, Some(k)) => out.push(format!("{me}: \"{k}\" is nothing a rack knows ({})", PARTS.iter().map(|p| p.key).collect::<Vec<_>>().join(", "))),
                _ => out.push(format!("{me}: everything in it is a \"device\" of the plan, or \"is\" one of {}", PARTS.iter().map(|p| p.key).collect::<Vec<_>>().join(", "))),
            }
            if !g["holds"].is_null() && (!g["holds"].is_array() || !st(g, "is").eq_ignore_ascii_case("shelf")) { out.push(format!("{me}, \"{it}\": only a shelf \"holds\" something, a list of names")) }
        }
    }
    out
}

/// The racks for the page, the papers and an AI. `full`: the whole name of a device. `fit`: how it goes into a rack.
pub fn told(plan: &Value, full: impl Fn(&str) -> Option<String>, fit: impl Fn(&str) -> Option<Fit>) -> Vec<Value> {
    let n = Names::new(plan);
    list(&plan["racks"]).iter().enumerate().map(|(i, r)| {
        let (room, spaces) = (st(r, "room"), r["spaces"].as_i64().unwrap_or(HIGH).clamp(1, MOST));
        let mut blocks: Vec<(Block, String)> = vec![];
        let gear: Vec<Value> = list(&r["gear"]).iter().map(|g| {
            let device = g["device"].as_str().unwrap_or("");
            let is = part(&st(g, "is"));
            let whole = full(device);
            let known = whole.as_deref().and_then(&fit).unwrap_or(Fit { kind: "box".into(), size: 1, known: false, ears: true });
            let size = g["size"].as_i64().unwrap_or(is.map_or(known.size, |p| p.size)).clamp(1, MOST);
            let name = Some(st(g, "name")).filter(|t| !t.is_empty()).unwrap_or_else(|| match (&whole, is) { (Some(f), _) => n.short(f, &room), (None, Some(p)) => p.name.into(), _ => n.short(device, &room) });
            let b = Block { at: g["at"].as_i64().unwrap_or(1), size, back: g["back"] == true };
            // The first one there has it.
            let clash = if b.at < 1 || b.at + b.size - 1 > spaces { "It is higher than the rack".to_string() } else { blocks.iter().find(|o| !free(&[o.0], b, spaces)).map_or(String::new(), |o| format!("{} is there too", o.1)) };
            blocks.push((b, name.clone()));
            let on: Vec<Value> = list(&g["holds"]).iter().map(|h| { let h = say(h); let f = full(&h); json!({ "name": f.as_deref().map_or(h, |f| n.short(f, &room)), "full": f.unwrap_or_default() }) }).collect();
            json!({ "at": b.at, "size": size, "guess": is.is_none() && g["size"].is_null() && !known.known, "back": b.back, "kind": is.map_or(known.kind.as_str(), |p| p.key), "part": is.map_or("", |p| p.key), "key": device, "name": name, "own": st(g, "name"), "full": whole.clone().unwrap_or_default(), "gone": is.is_none() && whole.is_none(), "holds": on, "clash": clash })
        }).collect();
        let used: HashSet<i64> = blocks.iter().filter(|b| !b.0.back).flat_map(|b| b.0.at..b.0.at + b.0.size).collect();
        json!({ "name": Some(st(r, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Rack {}", i + 1)), "room": room, "spaces": spaces, "free": spaces - used.iter().filter(|u| (1..=spaces).contains(*u)).count() as i64, "gear": gear })
    }).collect()
}

// ------------------------------------------------------------------ filling it

/// A device that can go into a rack.
pub struct Gear { pub full: String, pub room: String, pub fit: Fit }
/// All of them, from what `look` answers.
pub fn gear(look: &Value) -> Vec<Gear> {
    list(&look["floors"]).iter().flat_map(|f| list(&f["rooms"])).flat_map(|r| list(&r["devices"])).filter_map(|d| Some(Gear { full: st(d, "full"), room: st(d, "room"), fit: serde_json::from_value(d["rack"].clone()).ok()? })).collect()
}
/// The room of a rack that has none yet: the one for the gear, else the one with the controller.
pub fn home(gear: &[Gear]) -> String {
    let room = |g: &Gear| g.room.clone();
    gear.iter().map(room).find(|r| away(r)).or_else(|| gear.iter().find(|g| g.fit.kind == "controller").map(room)).unwrap_or_default()
}
/// What stands in a rack already, by its whole name.
pub fn placed(plan: &Value, full: impl Fn(&str) -> Option<String>) -> HashSet<String> {
    list(&plan["racks"]).iter().flat_map(|r| list(&r["gear"])).flat_map(|g| g["device"].as_str().map(str::to_string).into_iter().chain(list(&g["holds"]).iter().map(say)).collect::<Vec<_>>()).filter_map(|d| full(&d)).collect()
}
/// A height that leaves room to grow.
pub fn high(gear: &[&Gear]) -> i64 {
    let boxes = gear.iter().filter(|g| !g.fit.ears).count();
    let need: i64 = gear.iter().filter(|g| g.fit.ears).map(|g| g.fit.size + warm(&g.fit.kind) as i64).sum::<i64>() + (boxes.div_ceil(SIDE) as i64) * 2 + 3;
    USUAL.into_iter().find(|u| *u * 3 >= need * 4).unwrap_or(HIGH)
}
/// It needs air around it.
fn warm(kind: &str) -> bool { matches!(kind, "amplifier" | "receiver") }

/// Puts gear into the free spaces of a rack the way racks are built: the network on top, then what controls and records,
/// the small boxes on shelves, and what is heavy at the bottom with air around it. The middle stays free for later.
/// Nothing that stands there already is moved. Answers what found no place.
pub fn fill(rack: &mut Value, all: &[&Gear], blocks: &[Block]) -> Vec<String> {
    let spaces = rack["spaces"].as_i64().unwrap_or(HIGH).clamp(1, MOST);
    // One is a group of its own, with a free space before the next.
    let rank = |k: &str| match k { "router" => 0, "patch panel" => 1, "network" => 2, "recorder" => 3, "controller" => 4, "matrix" => 5, "box" => 6, "receiver" => 7, "amplifier" => 8, "power" => 9, _ => 10 };
    let group = |k: &str| match k { "router" | "patch panel" | "network" => 0, "recorder" | "controller" | "matrix" => 1, "box" => 2, "receiver" | "amplifier" => 3, _ => 4 };
    let mut order: Vec<&&Gear> = all.iter().collect();
    order.sort_by_key(|g| if g.fit.ears { rank(&g.fit.kind) } else { rank("box") });
    let (heavy, light): (Vec<&&Gear>, Vec<&&Gear>) = order.into_iter().partition(|g| g.fit.ears && group(&g.fit.kind) >= 3);
    let mut pieces: Vec<(i64, usize, bool, Value)> = light.iter().filter(|g| g.fit.ears).map(|g| (g.fit.size, group(&g.fit.kind), false, json!({ "device": g.full }))).collect();
    let mut boxes: Vec<&str> = light.iter().filter(|g| !g.fit.ears).map(|g| g.full.as_str()).collect();
    // A shelf that is there and has room comes first.
    for g in rack["gear"].as_array_mut().into_iter().flatten().filter(|g| st(g, "is").eq_ignore_ascii_case("shelf") && g["back"] != true) {
        let room = SIDE.saturating_sub(list(&g["holds"]).len()).min(boxes.len());
        if room == 0 { continue }
        if !g["holds"].is_array() { g["holds"] = json!([]) }
        if let Some(h) = g["holds"].as_array_mut() { h.extend(boxes.drain(..room).map(Value::from)) }
    }
    pieces.extend(boxes.chunks(SIDE).map(|c| (2, 2, false, json!({ "is": "shelf", "holds": c }))));
    let low: Vec<(i64, usize, bool, Value)> = heavy.iter().rev().map(|g| (g.fit.size, group(&g.fit.kind), warm(&g.fit.kind), json!({ "device": g.full }))).collect();

    // With room between the groups first, then closer together.
    let try_with = |gap: i64, air: i64| {
        let (mut taken, mut new, mut left) = (blocks.to_vec(), vec![], vec![]);
        let mut put = |size: i64, places: Vec<i64>, v: &Value| match places.into_iter().find(|at| free(&taken, Block { at: *at, size, back: false }, spaces)) {
            Some(at) => { taken.push(Block { at, size, back: false }); let mut v = v.clone(); v["at"] = json!(at); new.push(v); Some(at) }
            None => { left.extend(v["device"].as_str().map(str::to_string).into_iter().chain(list(&v["holds"]).iter().map(say))); None }
        };
        let (mut under, mut last) = (spaces, None);
        for (size, group, _, v) in &pieces {
            if last.is_some_and(|l| l != *group) { under -= gap }
            if let Some(at) = put(*size, (1..=under - size + 1).rev().collect(), v) { under = at - 1; last = Some(*group) }
        }
        let (mut over, mut before) = (1, None);
        for (size, group, hot, v) in &low {
            if before.is_some_and(|(g, h)| h || *hot || g != *group) { over += air }
            if let Some(at) = put(*size, (over..=spaces - size + 1).collect(), v) { over = at + size; before = Some((*group, *hot)) }
        }
        (new, left)
    };
    let (new, left) = [(1, 1), (0, 1), (0, 0)].into_iter().map(|(g, a)| try_with(g, a)).min_by_key(|t| t.1.len()).unwrap_or_default();
    if !rack["gear"].is_array() { rack["gear"] = json!([]) }
    if let Some(g) = rack["gear"].as_array_mut() { g.extend(new); g.sort_by_key(|x| -x["at"].as_i64().unwrap_or(0)) }
    left
}
/// The racks of a plan, with what is known about its gear.
pub fn of(plan: &Value, gear: &[Gear]) -> Vec<Value> {
    let fits: HashMap<&str, &Fit> = gear.iter().map(|g| (g.full.as_str(), &g.fit)).collect();
    let n = Names::new(plan);
    told(plan, |d| n.full(d, "").map(str::to_string), |f| fits.get(f).map(|f| (*f).clone()))
}
/// One rack more, for the gear that stands in none yet: in its room, and as high as it needs. Answers which one it is.
pub fn new(plan: &mut Value, gear: &[Gear]) -> usize {
    let there = { let n = Names::new(plan); placed(plan, |d| n.full(d, "").map(str::to_string)) };
    let wait: Vec<Gear> = gear.iter().filter(|g| !there.contains(&g.full)).map(|g| Gear { full: g.full.clone(), room: g.room.clone(), fit: g.fit.clone() }).collect();
    let room = home(if wait.is_empty() { gear } else { &wait });
    let mine: Vec<&Gear> = wait.iter().filter(|g| g.room == room).collect();
    if !plan["racks"].is_array() { plan["racks"] = json!([]) }
    let taken = |n: &str| list(&plan["racks"]).iter().any(|r| st(r, "name").eq_ignore_ascii_case(n));
    let name = std::iter::once("Main Rack".to_string()).chain((2..).map(|n| format!("Rack {n}"))).find(|n| !taken(n)).unwrap_or_default();
    let spaces = high(&mine);
    if let Some(all) = plan["racks"].as_array_mut() { all.push(json!({ "name": name, "room": room, "spaces": spaces, "gear": [] })) }
    list(&plan["racks"]).len() - 1
}
/// Puts the gear of its room that stands nowhere yet into a rack: [`fill`]. Answers how many went in, and what found no place.
pub fn settle(plan: &mut Value, gear: &[Gear], rack: usize) -> (usize, Vec<String>) {
    let (now, there) = { let n = Names::new(plan); (of(plan, gear), placed(plan, |d| n.full(d, "").map(str::to_string))) };
    let Some(me) = now.get(rack) else { return (0, vec![]) };
    let room = Some(st(me, "room")).filter(|r| !r.is_empty()).unwrap_or_else(|| home(gear));
    let wait: Vec<&Gear> = gear.iter().filter(|g| !there.contains(&g.full) && g.room.eq_ignore_ascii_case(&room)).collect();
    let left = fill(&mut plan["racks"][rack], &wait, &blocks(me));
    (wait.len() - left.len(), left)
}
/// Makes a device of a part that is only drawn: a patch panel gets its ports that way, a power strip and a battery their
/// outlets. It stays where it is. Answers its whole name, or None when this part has none of them.
pub fn with_ports(plan: &mut Value, rack: usize, gear: usize) -> Option<String> {
    let part = part(&st(&plan["racks"][rack]["gear"][gear], "is"))?;
    let (kind, usual) = match part.key { "patch panel" => ("patch panel", "Patch Panel"), "power" => ("power strip", "Power Strip"), "battery" => ("battery", "Battery Backup"), _ => return None };
    let own = Some(st(&plan["racks"][rack]["gear"][gear], "name").trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| usual.into());
    let taken = |n: &str| list(&plan["devices"]).iter().any(|d| st(d, "name").trim().eq_ignore_ascii_case(n));
    let name = std::iter::once(own.clone()).chain((2..).map(|n| format!("{own} {n}"))).find(|n| !taken(n))?;
    let rooms: Vec<String> = list(&plan["floors"]).iter().flat_map(|f| list(&f["rooms"])).map(say).collect();
    let room = Some(st(&plan["racks"][rack], "room").trim().to_string()).filter(|r| !r.is_empty()).or_else(|| {
        let all: Vec<Gear> = list(&plan["devices"]).iter().filter_map(|d| {
            let file = Some(st(d, "driver")).filter(|f| !f.eq_ignore_ascii_case(crate::writer::NONE)).unwrap_or_default();
            let mut told = d.clone();
            (told["driver"], told["icon"]) = (json!(file), json!(crate::look::icon("", &file, &st(d, "kind"), &st(d, "name"))));
            Some(Gear { full: String::new(), room: st(d, "room"), fit: fit(&told)? })
        }).collect();
        Some(home(&all)).filter(|r| !r.is_empty())
    }).or_else(|| rooms.first().cloned())?;
    // The way the floors write it.
    let room = rooms.into_iter().find(|r| r.eq_ignore_ascii_case(&room)).unwrap_or(room);
    let full = format!("{room}/{name}");
    if !plan["devices"].is_array() { plan["devices"] = json!([]) }
    plan["devices"].as_array_mut()?.push(json!({ "name": name, "room": room, "driver": crate::writer::NONE, "kind": kind }));
    let g = plan["racks"][rack]["gear"][gear].as_object_mut()?;
    for k in ["is", "name"] { g.remove(k); }
    g.insert("device".into(), json!(full));
    Some(full)
}
/// Closes every free space at the front with a plate: one that lets the heat out beside what gets warm, else a blank one.
pub fn close(plan: &mut Value, told: &Value, rack: usize) -> usize {
    let (spaces, all) = (told["spaces"].as_i64().unwrap_or(HIGH), blocks(told));
    let hot: Vec<Block> = list(&told["gear"]).iter().zip(&all).filter(|(g, _)| warm(g["kind"].as_str().unwrap_or(""))).map(|(_, b)| *b).collect();
    let open = |at: i64| free(&all, Block { at, size: 1, back: false }, spaces);
    let vent = |at: i64| hot.iter().any(|b| at == b.at - 1 || at == b.at + b.size);
    let (mut new, mut at) = (vec![], 1);
    while at <= spaces {
        if !open(at) { at += 1; continue }
        // Blank plates are made up to four spaces high.
        let size = if vent(at) { 1 } else { (1..=4).take_while(|n| open(at + n - 1) && !vent(at + n - 1)).count() as i64 };
        new.push(if size > 1 { json!({ "at": at, "is": "blank", "size": size }) } else { json!({ "at": at, "is": if vent(at) { "vent" } else { "blank" } }) });
        at += size;
    }
    let n = new.len();
    if let Some(g) = plan["racks"][rack]["gear"].as_array_mut() { g.extend(new); g.sort_by_key(|x| -x["at"].as_i64().unwrap_or(0)) }
    n
}
/// The spaces that a rack of [`told`] has taken.
pub fn blocks(told: &Value) -> Vec<Block> { list(&told["gear"]).iter().map(|g| Block { at: g["at"].as_i64().unwrap_or(1), size: g["size"].as_i64().unwrap_or(1), back: g["back"] == true }).collect() }

// ------------------------------------------------------------------ how it looks

/// What a mark on a front is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone { /** A hole, a port, a display that is off. */ Dark, /** A line in the metal. */ Edge, /** A piece of metal that stands out. */ Metal, /** A display that is on. */ Glow, /** A small lamp. */ Lamp }
/// Something on the front of a piece of gear. Across from 0 to 1, down in spaces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark { Box([f32; 4], Tone), Dot(f32, f32, f32, Tone) }
/// Where the name stands: left of this part, on everything that has a name.
pub const NAMED: f32 = 0.6;

/// The front of a piece of gear, the same on the screen and on paper: `Dot` is across, down and its size in spaces.
pub fn front(kind: &str, size: i64) -> Vec<Mark> {
    let h = size.max(1) as f32;
    let mut v = vec![];
    let row = |v: &mut Vec<Mark>, n: usize, from: f32, to: f32, y: f32, tall: f32, part: f32, t: Tone| { let step = (to - from) / n as f32; for i in 0..n { v.push(Mark::Box([from + step * (i as f32 + (1.0 - part) / 2.0), y, step * part, tall], t)) } };
    match kind {
        "network" => for k in 0..size.max(1) { for y in [0.2, 0.54] { row(&mut v, 12, 0.62, 0.945, k as f32 + y, 0.26, 0.74, Tone::Dark) } },
        "router" => { row(&mut v, 5, 0.72, 0.9, h / 2.0 - 0.17, 0.34, 0.74, Tone::Dark); v.push(Mark::Dot(0.935, h / 2.0, 0.09, Tone::Lamp)) }
        "patch panel" => for k in 0..size.max(1) { row(&mut v, 24, 0.36, 0.965, k as f32 + 0.3, 0.4, 0.66, Tone::Dark) },
        "controller" => { v.push(Mark::Box([0.66, h / 2.0 - 0.045, 0.2, 0.09], Tone::Edge)); v.push(Mark::Dot(0.9, h / 2.0, 0.09, Tone::Lamp)) }
        "matrix" => { row(&mut v, 8, 0.66, 0.9, h / 2.0 - 0.08, 0.16, 0.5, Tone::Lamp); v.push(Mark::Dot(0.935, h / 2.0, 0.09, Tone::Metal)) }
        "recorder" => { row(&mut v, 4, 0.64, 0.9, 0.18, h - 0.36, 0.88, Tone::Edge); v.push(Mark::Dot(0.935, h / 2.0, 0.09, Tone::Lamp)) }
        "amplifier" => { row(&mut v, 16, 0.64, 0.88, 0.22, h - 0.44, 0.34, Tone::Edge); v.push(Mark::Dot(0.925, h / 2.0, 0.17, Tone::Metal)); v.push(Mark::Dot(0.925, h / 2.0, 0.07, Tone::Lamp)) }
        "receiver" => { let y = h * 0.42; v.extend([Mark::Box([0.68, y - 0.34, 0.17, 0.68], Tone::Dark), Mark::Box([0.695, y - 0.09, 0.09, 0.18], Tone::Glow), Mark::Dot(0.92, y, 0.42f32.min(h * 0.3), Tone::Metal), Mark::Dot(0.635, y, 0.26f32.min(h * 0.25), Tone::Metal)]); if size > 2 { row(&mut v, 9, 0.66, 0.88, h * 0.76, 0.16, 0.5, Tone::Edge) } }
        "power" => { row(&mut v, 8, 0.6, 0.92, h / 2.0 - 0.25, 0.5, 0.62, Tone::Dark); v.push(Mark::Dot(0.94, h / 2.0, 0.08, Tone::Lamp)) }
        "battery" => { v.extend([Mark::Box([0.66, h / 2.0 - 0.34, 0.14, 0.68], Tone::Dark), Mark::Box([0.675, h / 2.0 - 0.12, 0.07, 0.24], Tone::Glow)]); row(&mut v, 7, 0.83, 0.94, 0.25, h - 0.5, 0.4, Tone::Edge) }
        "vent" => for k in 0..size.max(1) { for y in [0.22, 0.44, 0.66] { row(&mut v, 14, 0.06, 0.94, k as f32 + y, 0.11, 0.78, Tone::Dark) } },
        "brush" => { v.push(Mark::Box([0.08, h / 2.0 - 0.24, 0.84, 0.48], Tone::Dark)); row(&mut v, 60, 0.085, 0.915, h / 2.0 - 0.2, 0.4, 0.42, Tone::Edge) }
        "drawer" => { v.push(Mark::Box([0.045, 0.14, 0.91, h - 0.28], Tone::Edge)); v.push(Mark::Box([0.72, h / 2.0 - 0.1, 0.13, 0.2], Tone::Metal)); v.push(Mark::Dot(0.91, h / 2.0, 0.1, Tone::Dark)) }
        "fan" => for x in [0.62, 0.74, 0.86] { let r = 0.42f32.min(h * 0.42); v.extend([Mark::Dot(x, h / 2.0, r, Tone::Dark), Mark::Dot(x, h / 2.0, r * 0.34, Tone::Metal)]) },
        "blank" | "shelf" => {}
        _ => v.push(Mark::Dot(0.93, h / 2.0, 0.09, Tone::Lamp)),
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(name: &str, icon: &str, model: &str) -> Value { json!({ "full": format!("Rack/{name}"), "name": name, "icon": icon, "model": model }) }

    #[test]
    fn how_high_things_are() {
        let f = |v: Value| fit(&v).map(|f| (f.kind, f.size, f.known, f.ears));
        assert_eq!(f(d("Controller", "controller", "C4-CORE5")), Some(("controller".into(), 1, true, true)));
        // Small ones stand on a shelf, and "CA-10" is not a "CA-1".
        assert_eq!(f(d("Controller", "controller", "C4-CORE1")), Some(("controller".into(), 1, true, false)));
        assert_eq!(f(d("Controller", "controller", "CA-10")), Some(("controller".into(), 1, true, true)));
        assert_eq!(f(d("Amp", "amplifier", "EA-RSP-12D-100")), Some(("amplifier".into(), 2, true, true)));
        assert_eq!(f(d("Receiver", "receiver", "AVR-X")), Some(("receiver".into(), 4, false, true)));
        assert_eq!(f(d("Recorder", "camera", "NVR")).unwrap().0, "recorder");
        assert_eq!(f(d("Hue Bridge", "network", "")).unwrap().3, false);
        assert_eq!([d("Cans", "light", ""), d("Front Camera", "camera", ""), d("Keypad", "keypad", ""), d("Dimmer Module", "dimmer", ""), d("Relay Module", "relay", ""), d("Panel", "table", "")].map(|v| fit(&v)), [None, None, None, None, None, None]);
        // "module" only says that a driver is known and is no light: a receiver with its driver is still a receiver.
        let mut known = d("Receiver", "receiver", "");
        known["module"] = json!(true);
        assert_eq!(fit(&known).map(|f| f.size), Some(4));
        assert_eq!(["Rack", "Equipment Room", "IT Closet", "Kitchen", "Sitting Room"].map(away), [true, true, true, false, false]);
    }

    #[test]
    fn a_rack_as_it_is_told() {
        let plan = json!({ "racks": [{ "name": "Main", "room": "Rack", "spaces": 12, "gear": [
            { "at": 12, "is": "patch panel" }, { "at": 9, "device": "Amp" }, { "at": 10, "device": "Rack/Switch", "size": 1 }, { "at": 3, "is": "shelf", "holds": ["Rack/Player", "Cable box"] }, { "at": 9, "is": "power", "name": "Strip", "back": true }, { "at": 12, "device": "Gone", "size": 2 }] }] });
        assert_eq!(wrong(&plan), Vec::<String>::new());
        let full = |n: &str| ["Rack/Amp", "Rack/Switch", "Rack/Player"].iter().find(|f| **f == n || f.ends_with(&format!("/{n}"))).map(|f| f.to_string());
        let all = told(&plan, full, |f| fit(&d(&f[5..], if f.ends_with("Amp") { "amplifier" } else { "network" }, "")));
        let g = |i: usize, k: &str| all[0]["gear"][i][k].clone();
        assert_eq!((g(1, "size"), g(1, "guess"), g(1, "kind"), g(1, "full")), (json!(2), json!(true), json!("amplifier"), json!("Rack/Amp")));
        // The amplifier reaches into the space of the switch. What is at the back is in nobody's way.
        assert_eq!((g(2, "clash"), g(2, "guess"), g(4, "clash"), g(4, "name")), (json!("Amp is there too"), json!(false), json!(""), json!("Strip")));
        assert_eq!(g(3, "holds"), json!([{ "name": "Player", "full": "Rack/Player" }, { "name": "Cable box", "full": "" }]));
        assert_eq!((g(5, "gone"), g(5, "clash"), all[0]["free"].clone()), (json!(true), json!("It is higher than the rack"), json!(7)));
        assert_eq!(placed(&plan, full).len(), 3);

        let bad = json!({ "racks": [{ "name": "Main", "spaces": 0, "color": "black", "gear": [{ "device": "Amp" }, { "at": 1, "is": "toaster" }, { "at": 2 }, { "at": 3, "device": "Amp", "holds": ["x"], "high": 2 }] }] });
        assert_eq!(wrong(&bad).len(), 7, "{:#?}", wrong(&bad));
        assert_eq!(wrong(&json!({ "racks": {} })).len(), 1);
    }

    #[test]
    fn a_rack_that_fills_itself() {
        let all: Vec<Gear> = [("Player", "media-player", ""), ("Amp 1", "amplifier", ""), ("UPS", "other", ""), ("Controller", "controller", "CORE 5"), ("Switch", "network", ""), ("Amp 2", "amplifier", ""), ("Receiver", "receiver", ""), ("Router", "network", ""), ("Cable Box", "satellite", ""), ("Bridge", "hub", ""), ("Tuner", "tuner", "")].map(|(n, i, m)| { let v = d(n, i, m); Gear { full: st(&v, "full"), room: "Rack".into(), fit: fit(&v).unwrap() } }).into();
        let all: Vec<&Gear> = all.iter().collect();
        assert_eq!((home(&[Gear { full: "Den/Core".into(), room: "Den".into(), fit: Fit { kind: "controller".into(), ..Default::default() } }]), high(&all)), ("Den".into(), 35));
        let mut rack = json!({ "name": "Main", "spaces": 27, "gear": [{ "at": 27, "is": "patch panel" }] });
        let mine = [Block { at: 27, size: 1, back: false }];
        assert_eq!(fill(&mut rack, &all, &mine), Vec::<String>::new());
        let at: Vec<String> = list(&rack["gear"]).iter().map(|g| format!("{} {}", g["at"], if g["holds"].is_array() { list(&g["holds"]).iter().map(|h| say(h).replace("Rack/", "")).collect::<Vec<_>>().join("+") } else { st(g, "device").replace("Rack/", "") + &st(g, "is") })).collect();
        // The network on top, the small boxes on shelves, the heavy things at the bottom with air between them.
        assert_eq!(at, ["27 patch panel", "26 Router", "25 Switch", "23 Controller", "20 Player+Cable Box+Bridge", "18 Tuner", "10 Receiver", "7 Amp 1", "4 Amp 2", "1 UPS"]);
        // The spaces that are left get plates: warm air goes out beside the amplifiers.
        let mut plan = json!({ "racks": [rack] });
        let now = told(&plan, |f| Some(f.to_string()), |f| all.iter().find(|g| g.full == f).map(|g| g.fit.clone()));
        assert_eq!(close(&mut plan, &now[0], 0), 7);
        let plates: Vec<String> = list(&plan["racks"][0]["gear"]).iter().filter(|g| matches!(g["is"].as_str(), Some("vent" | "blank"))).map(|g| format!("{}{}x{}", &st(g, "is")[..1], g["at"], g["size"].as_i64().unwrap_or(1))).collect();
        assert_eq!(plates, ["b24x1", "b22x1", "b15x3", "v14x1", "v9x1", "v6x1", "v3x1"]);
        // One more small box goes onto the shelf that has room.
        let more = Gear { full: "Rack/Modem".into(), room: "Rack".into(), fit: Fit { kind: "box".into(), size: 1, ..Default::default() } };
        let mut shelf = json!({ "spaces": 12, "gear": [{ "at": 5, "is": "shelf", "holds": ["Rack/Tuner"] }] });
        assert_eq!(fill(&mut shelf, &[&more], &[Block { at: 5, size: 2, back: false }]), Vec::<String>::new());
        assert_eq!(shelf["gear"], json!([{ "at": 5, "is": "shelf", "holds": ["Rack/Tuner", "Rack/Modem"] }]));
        // In a small one they stand closer, and what does not fit is told.
        let mut small = json!({ "name": "Small", "spaces": 12 });
        let left = fill(&mut small, &all, &[]);
        assert!(!left.is_empty() && list(&small["gear"]).len() >= 6, "{left:?} {small}");
        assert_eq!(near(&[Block { at: 5, size: 2, back: false }], Block { at: 6, size: 1, back: false }, 10, 2), Some(7));
        assert_eq!(near(&[Block { at: 1, size: 9, back: false }], Block { at: 6, size: 2, back: false }, 10, 9), None);
    }
}
