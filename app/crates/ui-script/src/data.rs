//! The shapes of the answers, and scripts and events turned into rows.
use crate::shared::{self, Top};
use area::{Action, ScriptPos, StepKind, Value};
use kit::{Icon, Node, colors, tree};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

pub const VARIABLES: i64 = 100_001;
/// The number the controller keeps for a line that is the customer's (Composer: Change Owner).
pub const CUSTOMER: i64 = 3;

// ------------------------------------------------------------------------------ events side

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Project { pub nodes: Vec<Item>, pub variables: Vec<Var>, pub events_with_script: usize }
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Item { pub id: i64, pub also: Option<i64>, pub name: String, #[serde(rename = "type")] pub kind: i64, pub driver: Option<String>, pub proxy: Option<String>, /** What an agent has: its timers, macros, scenes. */ pub names: Vec<String>, pub scripted: usize, pub children: Vec<Item> }
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Var { pub device: i64, pub id: i64, pub name: String, #[serde(rename = "type")] pub kind: i64, pub hidden: bool, pub scripted: usize, pub value: String }

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Events { pub name: String, pub events: Vec<Ev>, pub note: Option<String> }
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Ev { pub device: i64, pub id: i64, pub text: String, /** Without the name of the device: "Is opened". */ pub short: String, /** What else people call it, for the search. */ pub also: String, pub group: String, pub steps: usize, pub disabled: Option<String>, /** The whole event is switched off. */ pub off: bool, /** Its group says whose event it is: shown also when there is one group only. */ pub heading: bool }

/// What a row of the left tree stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thing { pub device: i64, pub variable: Option<i64> }

fn picture(kind: i64, proxy: &str, driver: &str) -> Icon {
    match kind { 1 => return Icon::Project, 2 => return Icon::Site, 3 => return Icon::Building, 4 => return Icon::Floor, 8 => return Icon::Room, _ => {} }
    if kind == 9 { return Icon::agent(driver, proxy) }
    let f = format!("{proxy} {driver}").to_lowercase();
    for (word, i) in [
        ("keypad", Icon::Keypad), ("light", Icon::Light), ("dimmer", Icon::Dimmer), ("thermostat", Icon::Thermostat), ("lock", Icon::Lock), ("garage", Icon::Garage), ("motion", Icon::Motion), ("contact", Icon::Sensor), ("relay", Icon::Relay), ("blind", Icon::Blinds), ("shade", Icon::Blinds), ("fan", Icon::Fan), ("doorstation", Icon::Doorstation), ("camera", Icon::Camera), ("security", Icon::Security),
        ("projector", Icon::Projector), ("tv", Icon::Tv), ("receiver", Icon::Receiver), ("amplifier", Icon::Amplifier), ("avswitch", Icon::Receiver), ("media", Icon::MediaPlayer), ("tuner", Icon::Tuner), ("uidevice", Icon::Touchscreen), ("touch", Icon::Touchscreen), ("controller", Icon::Controller), ("speaker", Icon::Speaker), ("pool", Icon::Pool)] {
        if f.contains(word) { return i }
    }
    Icon::Device
}
/// The numbers of a device (its own and that of its part) and its name with the room.
pub fn thing(p: &Project, id: i64) -> Option<(Vec<i64>, String)> {
    fn find<'a>(l: &'a [Item], room: &'a str, id: i64) -> Option<(&'a Item, &'a str)> { l.iter().find_map(|i| if i.id == id || i.also == Some(id) { Some((i, room)) } else { find(&i.children, if i.kind == 8 { &i.name } else { room }, id) }) }
    let (i, room) = find(&p.nodes, "", id)?;
    if !matches!(i.kind, 6..=9) { return None }
    Some((std::iter::once(i.id).chain(i.also).collect(), if room.is_empty() || i.kind == 9 { i.name.clone() } else { format!("{room}->{}", i.name) }))
}
/// The picture of every item, and of its part that takes the commands.
pub fn pictures(p: &Project) -> HashMap<i64, Icon> {
    fn add(l: &[Item], out: &mut HashMap<i64, Icon>) { for i in l { let x = picture(i.kind, i.proxy.as_deref().unwrap_or(""), i.driver.as_deref().unwrap_or("")); out.insert(i.id, x); if let Some(a) = i.also { out.insert(a, x); } add(&i.children, out) } }
    let mut out = HashMap::from([(VARIABLES, Icon::Variable)]);
    add(&p.nodes, &mut out);
    out
}
fn var_icon(kind: i64) -> Icon { match kind { 4 => Icon::Bool, 1 => Icon::Text, _ => Icon::Number } }

/// The project as rows, and which of them are rooms and devices.
#[derive(Default)]
pub struct Side { pub rows: Vec<Node>, pub what: HashMap<i64, Thing>, pub rooms: Vec<i64>, pub devices: Vec<i64>, /** The icons there are among the devices. */ pub icons: Vec<Icon> }
/// `only`: just what has a script. `kind`: just the devices with this icon. `cat`: just those of this category.
pub fn project_rows(p: &Project, only: bool, kind: Option<Icon>, cat: Option<&shared::Category>) -> Side {
    let mut out = Side::default();
    fn add(l: &[Item], depth: usize, room: &str, only: bool, kind: Option<Icon>, cat: Option<&shared::Category>, out: &mut Side) -> bool {
        let mut any = false;
        // The agents stand outside, after the house.
        for i in l.iter().filter(|i| depth == 0 || i.kind != 9) {
            let at = out.rows.len();
            // Two of one name in one room: only their numbers tell them apart.
            let twice = matches!(i.kind, 6 | 7) && l.iter().filter(|x| x.name.eq_ignore_ascii_case(&i.name)).count() > 1;
            let mut detail = if twice { vec![format!("id {}", i.id)] } else { vec![] };
            if i.scripted > 0 { detail.push(scripts(i.scripted)) }
            let icon = picture(i.kind, i.proxy.as_deref().unwrap_or(""), i.driver.as_deref().unwrap_or(""));
            let device = matches!(i.kind, 6 | 7);
            if device && !out.icons.contains(&icon) { out.icons.push(icon) }
            out.rows.push(Node::new(i.id, depth, i.name.clone(), icon).detail(detail.join("   ")).also(format!("{} {} {} {} {}", i.id, i.also.unwrap_or(0), room, i.names.join(" "), shared::many(i.kind, &i.name))).tip(if matches!(i.kind, 6 | 7) { format!("Device ID {}", i.id) } else { String::new() }));
            out.what.insert(i.id, Thing { device: i.id, variable: None });
            match i.kind { 8 => out.rooms.push(i.id), 6 | 7 => out.devices.push(i.id), _ => {} }
            let below = add(&i.children, depth + 1, if i.kind == 8 { &i.name } else { room }, only, kind, cat, out);
            if (only && i.scripted == 0 || kind.is_some_and(|k| !device || icon != k) || cat.is_some_and(|c| !device || !c.ids.contains(&i.id) && !i.also.is_some_and(|a| c.ids.contains(&a)))) && !below { out.rows.truncate(at) } else { any = true }
        }
        any
    }
    for t in shared::top(&p.nodes, |i| (i.id, i.kind, i.name.as_str(), &i.children)) {
        match t {
            Top::Item(i) => { add(std::slice::from_ref(i), 0, "", only, kind, cat, &mut out); }
            Top::Control => if !only && kind.is_none() && cat.is_none() { out.rows.push(Node::new(shared::CONTROL, 0, shared::CONTROL_NAME, Icon::AreaProgramming).also("delay break stop else")) },
            Top::Variables if kind.is_some() || cat.is_some() => {}
            Top::Variables => {
                let mut vars: Vec<&Var> = p.variables.iter().filter(|v| v.device == VARIABLES && (!only || v.scripted > 0)).collect();
                vars.sort_by_key(|v| v.name.to_lowercase());
                if vars.is_empty() && only { continue }
                out.rows.push(Node::new(VARIABLES, 0, "Variables", Icon::Variable));
                for v in vars {
                    let id = tree::key(&("variable", v.device, v.id));
                    out.rows.push(Node::new(id, 1, v.name.clone(), var_icon(v.kind)).detail(if v.scripted > 0 { lines(v.scripted) } else { String::new() }).also("variables"));
                    out.what.insert(id, Thing { device: v.device, variable: Some(v.id) });
                }
            }
        }
    }
    out
}
pub fn lines(n: usize) -> String { if n == 1 { "1 line".into() } else { format!("{n} lines") } }
fn scripts(n: usize) -> String { if n == 1 { "1 script".into() } else { format!("{n} scripts") } }

/// How much all events of a thing begin with, in whole words: "When Kitchen->Keypad " is not worth writing on every row.
fn same_start(e: &[Ev]) -> usize {
    if e.iter().any(|x| !x.short.is_empty()) { return 0 }
    let Some(a) = e.first().filter(|_| e.len() > 1) else { return 0 };
    let n = e[1..].iter().fold(a.text.len(), |n, x| a.text.char_indices().zip(x.text.chars()).find(|((_, a), b)| a != b).map_or(a.text.len().min(x.text.len()), |((i, _), _)| i).min(n));
    a.text[..n].rfind(' ').map_or(0, |i| if i > 10 { i + 1 } else { 0 })
}
/// The events of one thing, all at once, under small headings when there are several kinds.
/// `times`: when the entries of the Scheduler run.
pub fn event_rows(e: &Events, only: bool, find: &str, times: Option<&HashMap<i64, String>>) -> Vec<Node> {
    let words: Vec<String> = find.to_lowercase().split_whitespace().map(str::to_string).collect();
    let shown: Vec<(usize, &Ev)> = e.events.iter().enumerate().filter(|(_, x)| (!only || x.steps > 0) && { let t = format!("{} {} {} {}", x.text, x.short, x.also, x.group).to_lowercase(); words.iter().all(|w| t.contains(w.as_str())) }).collect();
    // A keypad has five events for each button: every button is a group of its own.
    let button = |x: &'_ Ev| -> Option<String> { if x.group != "Buttons" { return None } x.short.split_once(" button is ").map(|b| b.0.to_string()) };
    let several = e.events.len() > 12 && { let mut b: Vec<String> = e.events.iter().filter_map(button).collect(); b.dedup(); b.len() > 1 };
    let of = |x: &Ev| button(x).filter(|_| several).unwrap_or_else(|| x.group.clone());
    let mut groups: Vec<String> = Vec::new();
    for (_, x) in &shown { let g = of(x); if !groups.contains(&g) { groups.push(g) } }
    let (mut out, skip) = (Vec::new(), same_start(&e.events));
    if times.is_some() && !shown.is_empty() { out.push(Node::new(tree::key(&"columns"), 0, "Name", Icon::None).detail("Time")) }
    for g in &groups {
        let d = usize::from(groups.len() > 1 || times.is_some() || shown.iter().any(|x| x.1.heading));
        if d > 0 && times.is_none() { out.push(Node::new(tree::key(&("group", g)), 0, g.to_string(), Icon::None)) }
        for (i, x) in shown.iter().filter(|(_, x)| of(x) == *g) {
            let mut n = Node::new(*i as i64, d, match times.and_then(|_| x.text.split_once('\'')?.1.rsplit_once('\'')) { Some((name, _)) => name.to_string(), None if x.short.is_empty() => x.text.clone(), None => x.short.clone() }, Icon::Event).detail(match (x.steps, x.off) { (0, _) => String::new(), (n, false) => lines(n), (n, true) => format!("disabled, {}", lines(n)) }).muted(x.disabled.is_some()).also(format!("{} {} {} {}", x.text, x.short, x.also, x.group));
            if let Some(t) = times.and_then(|t| t.get(&x.id)) { n.detail = if n.detail.is_empty() { t.clone() } else { format!("{}   {t}", n.detail) } }
            if x.steps == 0 { n.tint = Some(colors().faint) }
            n.skip = skip;
            out.push(n);
        }
    }
    out
}

// ------------------------------------------------------------------------------ a script

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Script { pub device: i64, pub event: i64, pub device_name: String, pub title: String, pub step_count: usize, pub steps: Vec<Step>, pub text: String, pub mark: String, pub lines: Value, pub warnings: Vec<Warn>, pub last: Option<Last>, /** The whole event is switched off: the script is kept and does not run. */ pub event_off: bool, /** The event is not in the project any more. */ pub gone: bool }
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Step { pub id: i64, #[serde(rename = "type")] pub kind: i64, pub device: i64, pub device_name: String, pub text: String, pub enabled: bool, pub steps: Vec<Step>, pub action: Option<Value>, pub test: Option<Value>, pub command: Option<Value>, /** Whose line it is: 3 the customer's, else the dealer's. */ pub creator: i64 }
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Warn { pub step: i64, pub level: String, pub short: String, pub text: String, /** A timer can do what waits for this Delay: how long, and how many lines. */ pub delay: Value, /** The announcement it is about: its agent and its number. */ pub go: Value }
/// A way out of what a warning says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way { Replace, Timer, Announcement { agent: i64, id: i64 } }
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Last { pub at: u64, pub what: String, pub changed_since: bool }

impl Step {
    pub fn holds(&self) -> bool { matches!(self.kind, 2..=4) }
    pub fn is_test(&self) -> bool { matches!(self.kind, 2 | 3) }
    /// Conditions joined with And / Or.
    pub fn joined(&self) -> bool { self.test.as_ref().is_some_and(|t| t["all"].is_array() || t["any"].is_array()) }
    pub fn icon(&self) -> Icon {
        let key = self.action.as_ref().and_then(|a| a["key"].as_str()).unwrap_or("");
        match (self.kind, key) { (2, _) => Icon::Conditional, (3, _) => Icon::Loop, (4, _) => Icon::Else, (5, _) => Icon::Comment, (_, "flow.stop") => Icon::Halt, (_, "flow.break") => Icon::Break, (_, "flow.delay") => Icon::Delay, _ => Icon::Command }
    }
    fn step_kind(&self) -> StepKind { match self.icon() { Icon::Conditional => StepKind::If, Icon::Loop => StepKind::While, Icon::Else => StepKind::Else, Icon::Comment => StepKind::Comment, Icon::Halt => StepKind::Stop, Icon::Break => StepKind::Break, Icon::Delay => StepKind::Delay, _ => StepKind::Command } }
}
pub fn to_action(a: &Value, kind: StepKind, sentence: &str) -> Action {
    Action { device: a["device"].as_i64().unwrap_or(0), variable: a["variable"].as_i64(), key: a["key"].as_str().unwrap_or("").into(), values: a["values"].clone(), looped: a["loop"].as_bool().unwrap_or(false), kind, sentence: sentence.into() }
}
pub fn step_action(s: &Step) -> Option<Action> { Some(to_action(s.action.as_ref()?, s.step_kind(), &s.text)) }

/// Where a line stands.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spot { pub parent: i64, pub index: usize, pub row: usize }

/// The open script, with what drawing and moving need to know about it, made once per answer.
#[derive(Default)]
pub struct Doc { pub script: Script, pub rows: Vec<Node>, pub spots: HashMap<i64, Spot> }
impl Doc {
    pub fn new(script: Script) -> Doc {
        let mut d = Doc { script, ..Default::default() };
        // `off`: what is around it is disabled, so it does not run either.
        fn add(d: &mut Doc, l: &[Step], parent: i64, depth: usize, off: bool) {
            for (index, s) in l.iter().enumerate() {
                let off = off || s.kind == 4 && index > 0 && l[index - 1].is_test() && !l[index - 1].enabled;
                d.spots.insert(s.id, Spot { parent, index, row: d.rows.len() });
                let mut n = Node::new(s.id, depth, s.text.clone(), s.icon()).muted(off || !s.enabled);
                if s.holds() { n = n.holds() }
                if !s.enabled { n.detail = "disabled".into() } else if s.creator == CUSTOMER { n.detail = "customer".into() }
                d.rows.push(n);
                add(d, &s.steps, s.id, depth + 1, off || !s.enabled);
            }
        }
        let steps = std::mem::take(&mut d.script.steps);
        add(&mut d, &steps, 0, 0, false);
        d.script.steps = steps;
        for w in &d.script.warnings {
            let Some(n) = d.spots.get(&w.step).and_then(|s| d.rows.get_mut(s.row)) else { continue };
            if w.level != "note" || n.detail.is_empty() { n.detail = w.short.clone() }
            match w.level.as_str() { "bad" => n.bad = true, "warn" => n.icon = Icon::Warning, _ => {} }
        }
        d
    }
    pub fn step(&self, id: i64) -> Option<&Step> {
        fn find(l: &[Step], id: i64) -> Option<&Step> { l.iter().find_map(|s| if s.id == id { Some(s) } else { find(&s.steps, id) }) }
        find(&self.script.steps, id)
    }
    pub fn under(&self, parent: i64) -> &[Step] { if parent == 0 { &self.script.steps } else { self.step(parent).map_or(&[], |s| &s.steps) } }
    pub fn parent(&self, id: i64) -> i64 { self.spots.get(&id).map_or(0, |s| s.parent) }
    fn at(&self, parent: i64, index: usize) -> i64 { self.under(parent).get(index).map_or(0, |s| s.id) }
    pub fn before(&self, id: i64) -> Option<&Step> { let s = self.spots.get(&id)?; self.under(s.parent).get(s.index.checked_sub(1)?) }
    pub fn els(&self, id: i64) -> Option<&Step> { let s = self.spots.get(&id)?; let l = self.under(s.parent); l.get(s.index).filter(|i| i.kind == 2)?; l.get(s.index + 1).filter(|e| e.kind == 4) }
    /// Right after a line (after its Else, when it is an If with one).
    pub fn after(&self, id: i64) -> ScriptPos {
        let Some(s) = self.spots.get(&id) else { return ScriptPos::default() };
        ScriptPos { parent: s.parent, before: self.at(s.parent, s.index + 1 + usize::from(self.els(id).is_some())) }
    }
    /// The nearest If or While: the line itself, the If of an Else, or what is around it.
    pub fn test_at(&self, id: i64) -> Option<&Step> {
        let mut id = id;
        loop {
            let s = self.step(id)?;
            if s.is_test() { return Some(s) }
            if s.kind == 4 && let Some(i) = self.before(id) { return Some(i) }
            id = self.parent(id);
        }
    }
    /// The lines that are about one of these, in the order they stand: they act on it, ask it, or name it in a joined conditional.
    pub fn about(&self, ids: &[i64]) -> Vec<i64> {
        fn asks(v: &Value, ids: &[i64]) -> bool { v["device"].as_i64().is_some_and(|d| ids.contains(&d)) || ["all", "any"].iter().any(|k| v[*k].as_array().into_iter().flatten().any(|x| asks(x, ids))) }
        fn look(l: &[Step], ids: &[i64], out: &mut Vec<i64>) { for s in l { if ids.contains(&s.device) || s.test.as_ref().is_some_and(|t| asks(t, ids)) { out.push(s.id) } look(&s.steps, ids, out) } }
        let mut out = vec![];
        look(&self.script.steps, ids, &mut out);
        out
    }
    pub fn inside(&self, id: i64, of: i64) -> bool { let mut p = id; while p != 0 { if p == of { return true } p = self.parent(p) } false }
    /// Of these lines only the outermost, in script order; an Else goes with its If.
    pub fn outer(&self, ids: &HashSet<i64>) -> Vec<i64> {
        let mut v: Vec<(usize, i64)> = ids.iter().filter(|i| self.spots.contains_key(i) && !ids.contains(&self.parent(**i)) && !self.around(**i).iter().any(|p| ids.contains(p))).map(|i| (self.spots[i].row, *i)).collect();
        v.sort_unstable();
        v.into_iter().map(|x| x.1).filter(|i| !(self.step(*i).is_some_and(|s| s.kind == 4) && self.before(*i).is_some_and(|b| ids.contains(&b.id)))).collect()
    }
    fn around(&self, id: i64) -> Vec<i64> { let mut v = vec![]; let mut p = self.parent(id); while p != 0 { v.push(p); p = self.parent(p) } v }

    /// One place up: over the line above, into it when it holds lines, or out of what it is in.
    pub fn up(&self, first: i64) -> Option<ScriptPos> {
        let s = self.spots.get(&first)?;
        match self.before(first) {
            Some(b) if b.holds() => Some(ScriptPos { parent: b.id, before: 0 }),
            Some(b) => Some(ScriptPos { parent: s.parent, before: b.id }),
            None if s.parent == 0 => None,
            None => match self.step(s.parent) {
                Some(p) if p.kind == 4 => Some(ScriptPos { parent: self.before(p.id)?.id, before: 0 }),
                _ => Some(ScriptPos { parent: self.parent(s.parent), before: s.parent }),
            },
        }
    }
    pub fn down(&self, last: i64) -> Option<ScriptPos> {
        let s = self.spots.get(&last)?;
        let next = self.after(last).before;
        match self.step(next) {
            Some(n) if n.holds() => Some(ScriptPos { parent: n.id, before: self.at(n.id, 0) }),
            Some(n) => Some(self.after(n.id)),
            None if s.parent == 0 => None,
            None => match self.els(s.parent) { Some(e) => Some(ScriptPos { parent: e.id, before: self.at(e.id, 0) }), None => Some(self.after(self.whole(s.parent))) },
        }
    }
    /// The If when this is its Else.
    fn whole(&self, id: i64) -> i64 { self.step(id).filter(|s| s.kind == 4).and_then(|_| self.before(id)).map_or(id, |i| i.id) }
    /// Tab: into the If, While or Else above it.
    pub fn nest(&self, first: i64) -> Result<ScriptPos, &'static str> {
        match self.before(first) { Some(b) if b.holds() => Ok(ScriptPos { parent: b.id, before: 0 }), _ => Err("The line above has to be an If, a While or an Else") }
    }
    /// Shift+Tab: out, to right after what it was in.
    pub fn unnest(&self, first: i64) -> Result<ScriptPos, &'static str> {
        match self.parent(first) { 0 => Err("It is not inside anything"), p => Ok(self.after(self.whole(p))) }
    }
    /// Where a drop lands, or why not.
    pub fn land(&self, to: kit::Place) -> Result<ScriptPos, String> {
        use kit::Place::*;
        match to {
            Into(id) => match self.step(id) { Some(s) if s.holds() => Ok(ScriptPos { parent: id, before: 0 }), _ => Err("Lines go inside an If, a While or an Else".into()) },
            Before(id) => { let s = self.spots.get(&id).ok_or("That line is gone")?; if self.step(id).is_some_and(|s| s.kind == 4) { Err("Nothing goes between an If and its Else".into()) } else { Ok(ScriptPos { parent: s.parent, before: id }) } }
            After(id) => if self.els(id).is_some() { Err("Nothing goes between an If and its Else".into()) } else { Ok(self.after(id)) },
        }
    }
    /// What is said about a line is only good to know, nothing is wrong with it.
    /// What the person can do about the warnings of a line, right there: the link, and what it does.
    pub fn ways(&self, id: i64) -> Vec<(Way, &'static str, &'static str)> {
        let mut out = vec![];
        for w in self.script.warnings.iter().filter(|w| w.step == id) {
            if matches!(w.short.as_str(), "device is gone" | "variable is gone") { out.push((Way::Replace, "Point it at another one...", "Find and Replace, with this line's missing thing picked already. It offers what can do the same.")) }
            if w.delay.is_object() { out.push((Way::Timer, "Use a timer instead...", "Makes a timer, moves the lines behind the Delay into its script and starts it here. A timer can be stopped.")) }
            if let (Some(agent), Some(id)) = (w.go["agent"].as_i64(), w.go["id"].as_i64()) { out.push((Way::Announcement { agent, id }, "Open the announcement", "Agents, with this announcement selected. Give it a room, a sound or a screen there.")) }
        }
        out
    }
    pub fn only_notes(&self, id: i64) -> bool { self.script.warnings.iter().filter(|w| w.step == id).all(|w| w.level == "note") }
    /// The place is somewhere inside a While.
    pub fn looped(&self, p: ScriptPos) -> bool { let mut at = p.parent; while at != 0 { if self.step(at).is_some_and(|s| s.kind == 3) { return true } at = self.parent(at) } false }
    pub fn all_text(&self, id: i64) -> String { self.script.warnings.iter().filter(|w| w.step == id).map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ") }
}

// ------------------------------------------------------------------------------ typed entry and fields

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Found { pub lines: Vec<Line>, /** Several fit equally well: nobody but the user knows which. */ pub several: bool, /** Why nothing fits. */ pub say: String, /** And a page that helps. */ pub go: String, /** The timer it would take: how long, its name, and the action it does then. */ pub timer: Value }
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Line { pub text: String, #[serde(rename = "where")] pub place: String, pub kind: String, pub action: Value, pub join: Option<String>, /** A part of it was not said: Enter does not take it by itself. */ pub guessed: bool, /** Several conditions at once, in place of the action. */ pub condition: Value, #[serde(rename = "loop")] pub looped: bool }
impl Line {
    pub fn is_test(&self) -> bool { matches!(self.kind.as_str(), "if" | "while") }
    pub fn icon(&self) -> Icon { match (self.kind.as_str(), self.action["key"].as_str().unwrap_or("")) { ("if", _) => Icon::Conditional, ("while", _) => Icon::Loop, ("else", _) => Icon::Else, ("comment", _) => Icon::Comment, (_, "flow.stop") => Icon::Halt, (_, "flow.break") => Icon::Break, (_, "flow.delay") => Icon::Delay, _ => Icon::Command } }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Acts { pub actions: Vec<Act>, pub flow: Vec<Act> }
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Act { pub key: String, pub label: String, pub device: i64, pub fields: Vec<Field> }
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Field { pub name: String, pub label: String, #[serde(rename = "type")] pub kind: String, pub min: Option<f64>, pub max: Option<f64>, pub default: Value, pub unit: String, pub options: Vec<Choice>, pub allow_variable: bool, /** A browsed value: its driver can search, and by what. */ pub search: bool, pub filters: Vec<Choice> }
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Choice { pub value: Value, pub label: String }

/// "3 minutes ago"; older than a day: the date and the time.
pub fn ago(ms: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let s = now.saturating_sub(ms) / 1000;
    let n = |n: u64, w: &str| if n == 1 { format!("1 {w} ago") } else { format!("{n} {w}s ago") };
    match s { 0..60 => "just now".into(), 60..3600 => n(s / 60, "minute"), 3600..86_400 => n(s / 3600, "hour"), _ => kit::when::ms(ms as i64).full() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_filter_by_category_keeps_a_device_and_its_rooms() {
        let p: Project = serde_json::from_value(area::json!({ "nodes": [{ "id": 1, "type": 1, "name": "House", "children": [
            { "id": 10, "type": 8, "name": "Den", "children": [{ "id": 20, "type": 6, "name": "Lamp", "also": 21 }, { "id": 30, "type": 6, "name": "TV" }] }, { "id": 11, "type": 8, "name": "Hall" }] }] })).unwrap();
        let all = shared::categories(&area::json!({ "tree": [{ "id": 10, "kind": "room", "children": [{ "id": 21, "deviceId": 21, "kind": "device", "category": "Lighting" }, { "id": 30, "deviceId": 30, "kind": "device", "category": "TVs" }] }] }));
        assert_eq!(all.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Lighting", "TVs"]);
        let names = |c: Option<&shared::Category>| project_rows(&p, false, None, c).rows.iter().map(|n| n.label.clone()).collect::<Vec<_>>();
        assert_eq!(names(Some(&all[0])), ["House", "Den", "Lamp"]);
        assert!(names(None).contains(&"Hall".to_string()));
    }
    #[test]
    fn what_is_long_ago_has_a_date() {
        assert_eq!(ago(1_700_000_000_000), kit::when::ms(1_700_000_000_000).full());
        assert!(ago(1_700_000_000_000).contains(", 2023") && ago(chrono::Utc::now().timestamp_millis() as u64 - 7_200_000) == "2 hours ago");
    }
    #[test]
    fn what_is_in_a_disabled_if_looks_disabled() {
        let step = |id, kind, enabled, steps| Step { id, kind, enabled, steps, ..Default::default() };
        let d = Doc::new(Script { steps: vec![step(1, 2, false, vec![step(2, 1, true, vec![])]), step(3, 4, true, vec![step(4, 1, true, vec![])]), step(5, 1, true, vec![])], ..Default::default() });
        assert_eq!(d.rows.iter().map(|n| n.muted).collect::<Vec<_>>(), [true, true, true, true, false]);
        assert_eq!(d.rows.iter().map(|n| n.detail.as_str()).collect::<Vec<_>>(), ["disabled", "", "", "", ""]);
    }
    #[test]
    fn a_keypad_shows_its_events_by_button() {
        let events: Vec<Ev> = ["Cans", "Fan", "All Off"].iter().enumerate().flat_map(|(b, name)| ["pushed", "released", "single tapped", "double tapped", "triple tapped"].iter().enumerate().map(move |(k, w)| Ev { id: (b * 10 + k) as i64, text: format!("When Den->Keypad {name} button is {w}"), short: format!("{name} button is {w}"), group: "Buttons".into(), ..Default::default() })).collect();
        let rows = event_rows(&Events { events, ..Default::default() }, false, "", None);
        assert_eq!(rows.iter().filter(|n| n.id < 0).map(|n| n.label.as_str()).collect::<Vec<_>>(), ["Cans", "Fan", "All Off"]);
        assert_eq!(rows[1].label, "Cans button is pushed");
        assert_eq!(rows.len(), 18);
    }
    #[test]
    fn event_rows_leave_out_what_they_all_begin_with() {
        let e = |id, t: &str| Ev { id, text: t.into(), ..Default::default() };
        let shown = |e: Vec<Ev>| event_rows(&Events { events: e, ..Default::default() }, false, "", None).iter().map(|n| n.label[n.skip..].to_string()).collect::<Vec<_>>();
        assert_eq!(shown(vec![e(1, "When Kitchen->Keypad Dinner button is pushed"), e(2, "When Kitchen->Keypad Dinner button is released"), e(3, "When Kitchen->Keypad Patio button is pushed")]),
            ["Dinner button is pushed", "Dinner button is released", "Patio button is pushed"]);
        assert_eq!(shown(vec![e(1, "When Kitchen->Cans turns on")]), ["When Kitchen->Cans turns on"]);
        assert_eq!(shown(vec![e(1, "When Café->Tür opens"), e(2, "When Café->Tür closes")]), ["opens", "closes"]);
        assert_eq!(shown(vec![e(1, "When Away changes"), e(2, "The project is loaded")]), ["When Away changes", "The project is loaded"]);
    }
}
