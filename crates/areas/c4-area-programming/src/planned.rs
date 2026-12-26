//! The editor for a house that is only planned yet. A plan names events, commands and conditions in words; here they
//! become the very lines the editor makes, so there is one list of what a device can do, and every line a plan
//! writes can be opened in the editor again.

use std::sync::Arc;

use c4_ctx::c4_core::Response;
use c4_ctx::c4_core::decode::{self, Variable};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{AreaError, AreaResult, Items, Value, json};

use crate::actions::{self, AgentData, Declared, Proj};
use crate::model::Names;
use crate::proxies;
use crate::tables::{LOGIC, ROOM_KEYS};

/// One line of a script: the item it belongs to, 1 do, 2 if, 3 while, its sentence, and its command.
#[derive(Debug, Clone)]
pub struct Made { pub device: i64, pub kind: i64, pub display: String, pub what: Option<Element> }

impl Made {
    /// The same condition, joined to the one before it with And or Or.
    pub fn joined(self) -> Made { Made { kind: 2, display: crate::model::bare(&self.display), ..self } }
}

/// Why there is no line.
#[derive(Debug, Clone, PartialEq)]
pub enum Miss {
    /// Nothing is called that. What there is.
    Unknown(Vec<String>),
    /// It is there, and this is wrong with it.
    Wrong(String),
}

pub struct Planned { p: Proj }

/// What the agents of a planned house hold, beside its lighting scenes and its schedule: number and name.
#[derive(Default)]
pub struct Lists {
    pub timers: Vec<(i64, String)>,
    pub macros: Vec<(i64, String)>,
    /// Messages to the phones.
    pub pushes: Vec<(i64, String)>,
    pub announcements: Vec<(i64, String)>,
    /// The other agents, by driver file: their list the way they answer it.
    pub others: Vec<(&'static str, Element)>,
}

/// Words without what does not tell two things apart: "When the NAME is opened" is "opened", `IS_OPEN` is "open".
fn bare(words: &str, name: &str) -> String {
    let small = words.replace('_', " ").to_lowercase();
    let small = if name.is_empty() { small } else { small.replace(&name.to_lowercase(), " ") };
    let w: Vec<&str> = small.split(|c: char| !(c.is_alphanumeric() || c == '%')).filter(|w| !w.is_empty() && !matches!(*w, "the" | "a" | "an" | "is" | "are" | "has" | "it" | "when" | "if" | "name" | "room")).collect();
    w.join(" ")
}

/// Whether two sentences say the same about a thing, with its name or without: a sensor called "Motion" also "senses motion".
fn same(a: &str, b: &str, name: &str) -> bool {
    let of = |s: &str| [bare(s, ""), bare(s, name)];
    let (a, b) = (of(a), of(b));
    a.iter().any(|a| !a.is_empty() && b.contains(a))
}

/// Words without their endings: "opens", "opened" and "open" are one.
fn stems(words: &str) -> String {
    let one = |w: &str| ["ed", "es", "s", "e"].iter().find_map(|end| w.strip_suffix(end).filter(|r| r.len() > 2)).unwrap_or(w).to_string();
    words.split(' ').map(one).collect::<Vec<_>>().join(" ")
}

fn text(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or("").to_string() }

impl Planned {
    /// `items`: the project as `GetItems` answers it, each item with the `<devicedata>` of its driver file. `fahrenheit`: how the house reads a thermostat.
    pub fn new(items: String, vars: Vec<Variable>, scenes: Vec<(i64, String)>, schedules: Vec<(i64, String)>, fahrenheit: bool) -> AreaResult<Planned> {
        let response = Response::parse(items)?;
        let items = Arc::new(Items { flat: decode::items_flat(&response.root), tree: decode::item_tree(&response.root), fetched_at: std::time::SystemTime::now(), response });
        let decl = Declared::from_items(&items.response.root);
        // A thermostat only says what it can do when it is asked. Its driver file says the same words.
        let state = Element::parse(&format!("<thermostat_state><scale>{}</scale></thermostat_state>", if fahrenheit { "FAHRENHEIT" } else { "CELSIUS" })).map_err(|e| AreaError::internal(e.to_string()))?;
        let setups = decl.data.iter().filter(|(id, _)| proxies::control(&decl, **id) == "thermostatV2")
            .map(|(id, d)| { let mut s = d.child("capabilities").cloned().unwrap_or_default(); s.name = "thermostat_setup".into(); (*id, (s, state.clone())) }).collect();
        let mut names = Names::new(&items, &vars, &scenes);
        names.buttons = decl.keypads.clone();
        let agents = AgentData { scenes, schedules, ..AgentData::default() };
        Ok(Planned { p: Proj { items, decl: Arc::new(decl), vars: Arc::new(vars), agents: Arc::new(agents), code: Arc::new(vec![]), names, setups: Arc::new(setups), media: Default::default(), media_at: 0, volumes: Default::default() } })
    }

    /// The same house, with what its agents hold.
    pub fn holding(mut self, l: Lists) -> Planned {
        let was = Arc::try_unwrap(std::mem::take(&mut self.p.agents)).unwrap_or_default();
        self.p.agents = Arc::new(AgentData { timers: l.timers, macros: l.macros, pushes: l.pushes, announcements: l.announcements, lists: l.others.into_iter().collect(), ..was });
        self
    }

    /// A line by the editor's own key for it (`light.set`, `var.is`, `flow.delay`) and its values.
    pub fn line(&self, item: i64, variable: Option<i64>, key: &str, values: &Value, again: bool) -> Result<Made, String> {
        let b = actions::build(&self.p, item, variable, key, values, again).map_err(|e| e.message)?;
        let what = if b.xml.is_empty() { None } else { Some(Element::parse(&b.xml).map_err(|e| e.to_string())?) };
        Ok(Made { device: b.device, kind: b.kind, display: b.display, what })
    }

    fn offers(&self, items: &[i64], cond: bool) -> Vec<Value> {
        let mut out: Vec<Value> = vec![];
        for a in items.iter().flat_map(|i| actions::actions_for(&self.p, *i, None)) {
            if (a["kind"] == "conditional") == cond && !out.iter().any(|x| x["key"] == a["key"] && x["device"] == a["device"]) { out.push(a) }
        }
        out
    }
    fn name(&self, item: i64) -> String { self.p.items.by_id(item).map(|n| n.name.clone()).unwrap_or_default() }
    /// Whether this is what somebody means: 0 by the driver's own word for it, 1 by its sentence, and nothing.
    fn meant(&self, a: &Value, words: &str) -> Option<u8> {
        let key = text(a, "key");
        let own = key.split_once([':', '.']).map_or(key.as_str(), |k| k.1);
        let name = self.name(a["device"].as_i64().unwrap_or(0));
        if same(own, words, &name) { Some(0) } else if same(&text(a, "label"), words, &name) { Some(1) } else { None }
    }
    fn pick<'a>(&self, l: &'a [Value], words: &str) -> Option<&'a Value> { l.iter().filter_map(|a| Some((self.meant(a, words)?, a))).min_by_key(|x| x.0).map(|x| x.1) }
    /// What an offer can be called: the driver's word for it, and its sentence.
    fn called(&self, a: &Value) -> (String, String) {
        let key = text(a, "key");
        let own = key.split_once([':', '.']).map_or(key.as_str(), |k| k.1);
        (bare(own, ""), bare(&text(a, "label"), &self.name(a["device"].as_i64().unwrap_or(0))))
    }
    fn make(&self, a: &Value, values: &Value, again: bool) -> Result<Made, Miss> {
        if let Some(no) = a["disabled"].as_str() { return Err(Miss::Unknown(vec![no.into()])) }
        // A choice may be given by its words.
        let mut v = if values.is_object() { values.clone() } else { json!({}) };
        for f in a["fields"].as_array().into_iter().flatten() {
            let name = text(f, "name");
            // Names count, not how they are written.
            if v.get(&name).is_none() && let Some(k) = v.as_object().and_then(|o| o.keys().find(|k| k.eq_ignore_ascii_case(&name)).cloned()) { v[name.as_str()] = v[k.as_str()].clone() }
            let given = match v.get(&name) { None | Some(Value::Null) => continue, Some(Value::String(s)) => s.clone(), Some(x) => x.to_string() };
            if let Some(o) = f["options"].as_array().and_then(|l| l.iter().find(|o| text(o, "value") == given || text(o, "value").eq_ignore_ascii_case(&given) || text(o, "label").eq_ignore_ascii_case(&given))) { v[name.as_str()] = o["value"].clone() }
        }
        self.line(a["device"].as_i64().unwrap_or(0), None, &text(a, "key"), &v, again).map_err(Miss::Wrong)
    }
    fn unknown(&self, l: &[Value]) -> Miss { Miss::Unknown(l.iter().map(|a| self.called(a).1).filter(|s| !s.is_empty()).collect()) }

    /// A command by what the driver calls it or by what it says: `OPEN`, "open the door". `items`: the parts of the device, the likeliest first.
    pub fn command(&self, items: &[i64], words: &str, values: &Value) -> Result<Made, Miss> {
        let l = self.offers(items, false);
        match self.pick(&l, words) {
            Some(a) => self.make(a, values, false),
            None => Err(self.unknown(&l)),
        }
    }

    /// What a command or a condition asks for, in the words `command` and `condition` take: name, label, type, options and limits
    /// of each value. Empty: it asks for nothing, or there is no such thing.
    pub fn fields(&self, items: &[i64], words: &str) -> Vec<Value> {
        [false, true].iter().find_map(|cond| self.pick(&self.offers(items, *cond), words).map(|a| a["fields"].as_array().cloned().unwrap_or_default())).unwrap_or_default()
    }

    /// A key of the remote control in a room: "Mute toggle", `PULSE_VOL_UP`, "Volume up" (once).
    pub fn press(&self, room: i64, words: &str) -> Result<Made, Miss> {
        let want = bare(words, "");
        let fits = |r: &&(&str, &str, &str, i64)| bare(r.2, "") == want || bare(&format!("{} {}", r.1, r.0), "") == want || bare(r.0, "") == want && matches!(r.1, "" | "pulse");
        let r = ROOM_KEYS.iter().find(fits).ok_or_else(|| Miss::Unknown(ROOM_KEYS.iter().filter(|r| matches!(r.1, "" | "pulse")).map(|r| r.0.to_lowercase()).collect()))?;
        let key = if r.1.is_empty() { r.0.to_string() } else { format!("{}|{}", r.0, r.1) };
        self.line(room, None, "room.key", &json!({ "key": key }), false).map_err(Miss::Wrong)
    }

    /// A condition in words: "is open", "is on", "not muted", "temperature > 72", "brightness <= 20", "hvac mode = Cool".
    pub fn condition(&self, items: &[i64], words: &str, values: &Value, again: bool) -> Result<Made, Miss> {
        let l = self.offers(items, true);
        let me = self.name(items[0]);
        // With a comparison: what is compared, how, with what.
        if let Some((at, op)) = LOGIC.iter().filter_map(|(_, op)| Some((words.find(op)?, *op))).min_by_key(|(at, op)| (*at, std::cmp::Reverse(op.len()))) {
            let (what, to) = (bare(&words[..at], &me), words[at + op.len()..].trim().trim_end_matches(['%', '°']).trim());
            let logic = |a: &Value| a["fields"].as_array().is_some_and(|f| f.iter().any(|f| f["name"] == "logic"));
            let fits = |a: &&Value| logic(a) && { let (key, label) = self.called(a); what == label || what == key || what.is_empty() && key == "bright" || !what.is_empty() && label.ends_with(&what) };
            let Some(a) = l.iter().find(fits) else { return Err(Miss::Unknown(l.iter().filter(|a| logic(a)).map(|a| format!("{} {op} ...", self.called(a).1)).collect())) };
            let mut v = json!({ "logic": LOGIC.iter().find(|x| x.1 == op).expect("from this list").0, "which": "CURRENT" });
            // What the plan says beside it, such as which output of a receiver. The number goes into the field that is left.
            for (k, x) in values.as_object().into_iter().flatten() { v[k.as_str()] = x.clone() }
            let Some(f) = a["fields"].as_array().into_iter().flatten().find(|f| !matches!(f["name"].as_str(), Some("logic" | "which")) && v[f["name"].as_str().unwrap_or("")].is_null()) else { return Err(Miss::Unknown(vec![])) };
            v[f["name"].as_str().unwrap_or("")] = to.parse::<i64>().map(|n| json!(n)).or_else(|_| to.parse::<f64>().map(|n| json!(n))).unwrap_or_else(|_| json!(to));
            return self.make(a, &v, again);
        }
        let want = bare(words, &me);
        if let Some(a) = self.pick(&l, words)
            && (values.is_object() || a["fields"].as_array().is_none_or(|f| f.is_empty())) { return self.make(a, values, again) }
        // One choice says it all: a room "is on", "is muted", "is not muted".
        let (no, yes) = (want.strip_prefix("not "), want.as_str());
        for a in &l {
            let [f] = &a["fields"].as_array().cloned().unwrap_or_default()[..] else { continue };
            let label = self.called(a).1;
            let pick = f["options"].as_array().into_iter().flatten().find(|o| {
                let (v, said) = (text(o, "value"), bare(&text(o, "label"), ""));
                match v.as_str() { "TRUE" => label == yes, "FALSE" => Some(label.as_str()) == no, _ => said == yes || format!("{label} {said}") == yes }
            });
            if let Some(o) = pick { return self.make(a, &json!({ f["name"].as_str().unwrap_or(""): o["value"] }), again) }
        }
        Err(self.unknown(&l))
    }

    /// The event of a device by its number, by what the driver calls it, or by its sentence: `(item, event)`. Otherwise what it has.
    pub fn event(&self, items: &[i64], words: &str) -> Result<(i64, i64), Vec<String>> {
        let l: Vec<Value> = items.iter().flat_map(|i| actions::events_for(&self.p, *i, None)).collect();
        let at = |e: &Value| (e["device"].as_i64().unwrap_or(0), e["id"].as_i64().unwrap_or(0));
        let (said, me) = (|e: &Value| bare(&text(e, "raw"), ""), self.name(items[0]));
        if let Ok(n) = words.trim().parse::<i64>() && let Some(e) = l.iter().find(|e| e["id"] == n) { return Ok(at(e)) }
        if let Some(e) = l.iter().find(|e| same(&text(e, "raw"), words, &me)) { return Ok(at(e)) }
        // The driver's own word for it leads to its sentence, and that to the number it really has.
        for i in items {
            let named = self.p.decl.data.get(i).into_iter().flat_map(|d| d.iter("event")).find(|e| same(e.child_text("name").unwrap_or(""), words, &me));
            let Some(d) = named.map(|e| e.child_text("description").map(str::trim).filter(|d| !d.is_empty()).or_else(|| e.child_text("name")).unwrap_or("").trim().to_string()) else { continue };
            if let Some(e) = l.iter().find(|e| e["device"] == *i && text(e, "raw") == d) { return Ok(at(e)) }
        }
        // "opens" for "opened", "senses motion" for "sensed motion": when only one of them can be meant.
        let mut near: Vec<(i64, i64)> = l.iter().filter(|e| stems(&said(e)) == stems(&bare(words, "")) || stems(&bare(&text(e, "raw"), &me)) == stems(&bare(words, &me))).map(at).collect();
        near.dedup();
        if let [one] = near[..] { return Ok(one) }
        let mut has: Vec<String> = vec![];
        for s in l.iter().map(said) { if !has.contains(&s) { has.push(s) } }
        Err(has)
    }
}

/// Turns the stored text of a line into the sentence a person reads, for a saved project (`<currentstate>`).
pub struct Sentences(Names);
impl Sentences {
    /// `vars`: `((device, variable), name)`.
    pub fn new(project: &Element, vars: Vec<((i64, i64), String)>, scenes: Vec<(i64, String)>) -> Sentences {
        fn walk(e: &Element, up: i64, out: &mut Vec<(i64, String, i64, i64)>) {
            for i in e.children_named("item").filter(|i| i.child("type").is_some()) {
                let n = |k: &str| i.child_text(k).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
                out.push((n("id"), i.child_text("name").unwrap_or("").trim().into(), n("type"), up));
                if let Some(s) = i.child("subitems") { walk(s, n("id"), out) }
            }
        }
        let mut items = vec![];
        if let Some(top) = project.child("systemitems") { walk(top, 0, &mut items) }
        Sentences(Names::from_parts(items, vars, scenes))
    }
    pub fn of(&self, stored: &str, device: i64) -> String { crate::model::render_display(stored, device, &self.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_command_tells_what_it_asks_for() {
        let e = Planned { p: crate::sample::house(0) };
        let words = |items: &[i64]| match e.command(items, "\u{1}", &Value::Null) { Err(Miss::Unknown(v)) => v, _ => vec![] };
        let level = words(&[21]).into_iter().find(|w| w.contains("brightness")).expect("a light has a level");
        let f = e.fields(&[21], &level);
        assert!(!f.is_empty() && f.iter().all(|f| f["name"].is_string() && f["type"].is_string()), "{level}: {f:?}");
        assert!(e.fields(&[21], "sing a song").is_empty());
    }
}
