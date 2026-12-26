//! Scenes, scripts and what they work with, made and changed by hand: every change of the page Plan that Claude used to
//! be asked for. Each one goes into the plan as somebody would write it, and a new name is followed wherever it stands.

use crate::writer::{list, st};
use c4_ctx::{json, Value};

/// The parts of a plan that are lists of things with a name, and how one of them is called.
pub const PARTS: [(&str, &str); 7] = [("scenes", "scene"), ("schedules", "schedule"), ("scripts", "script"), ("timers", "timer"), ("macros", "macro"), ("messages", "message"), ("variables", "variable")];
pub fn word(part: &str) -> &'static str { PARTS.iter().find(|p| p.0 == part).map_or("entry", |p| p.1) }

/// One change. `list` and `at` say where in the plan, as a JSON pointer: "/scripts/2/do" is a list of steps, "/scripts/2/do/0" one of them.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    /// A new thing at the end of a part: a scene, a script.
    New { part: String, entry: Value },
    /// The same once more, right behind the first, under a free name.
    Copy { part: String, n: usize },
    Name { part: String, n: usize, to: String },
    /// It goes, with the lines and buttons that ran it. Refused when something starts with it or looks at it.
    Delete { part: String, n: usize },
    /// One word of a thing, a step or a button: `null` takes it away.
    Set { at: String, key: String, to: Value },
    /// A step comes into a list before the one with this number.
    Add { list: String, n: usize, step: Value },
    /// Another step in the place of this one.
    Put { at: String, step: Value },
    Take { at: String },
    /// One place up or down in its list.
    Move { at: String, down: bool },
}

/// What went along with something that was deleted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Went { pub buttons: usize, pub lines: usize }
impl Went {
    pub fn said(&self) -> String {
        let one = |n: usize, w: &str| (n > 0).then(|| format!("{n} {w}{}", if n == 1 { "" } else { "s" }));
        [one(self.buttons, "keypad button"), one(self.lines, "script line")].into_iter().flatten().collect::<Vec<_>>().join(" and ")
    }
}

fn same(a: &str, b: &str) -> bool { a.trim().eq_ignore_ascii_case(b.trim()) }
fn proper(name: &str) -> Result<String, String> { let n = name.trim(); if n.is_empty() { Err("Type a name first".into()) } else if n.contains(['/', ':']) { Err("No / or : in a name".into()) } else { Ok(n.into()) } }
/// Two of them may not have the same name. Phone and email messages are one list.
fn taken(plan: &Value, part: &str, name: &str, but: Option<usize>) -> Option<String> { list(&plan[part]).iter().enumerate().filter(|(i, _)| Some(*i) != but).map(|(_, x)| st(x, "name")).find(|n| same(n, name)) }
/// This name, or with the next number that is free.
pub fn free(plan: &Value, part: &str, name: &str) -> String {
    if taken(plan, part, name, None).is_none() { return name.into() }
    (2..).map(|i| format!("{name} {i}")).find(|n| taken(plan, part, n, None).is_none()).unwrap_or_default()
}

/// How the other parts of a plan speak of a thing.
struct Said { /** The words of a step or a button that hold its name. */ run: &'static [&'static str], /** What a script starts with. */ start: &'static [&'static str], /** It can stand in an "if". */ asked: bool }
fn said(part: &str) -> Said {
    let s = |run, start, asked| Said { run, start, asked };
    match part {
        "scenes" => s(&["scene", "scene off", "scene toggle"], &["scene"], true), "schedules" => s(&[], &["schedule"], false), "timers" => s(&["timer"], &["timer"], true),
        "macros" => s(&["macro"], &["macro"], false), "messages" => s(&["send"], &[], false), "variables" => s(&["set"], &["variable"], true), _ => s(&[], &[], false),
    }
}
/// Everything of a plan that can speak of such a thing.
const SPEAK: [&str; 10] = ["scenes", "keypads", "schedules", "scripts", "timers", "macros", "messages", "announcements", "button screens", "wake ups"];

/// A device, a room or a variable is called so too: then an "if" with this name means that one.
fn other(plan: &Value, part: &str, name: &str) -> bool {
    let devices = list(&plan["devices"]).iter().any(|d| same(&st(d, "name"), name) || same(&st(d, "key"), name) || same(&format!("{}/{}", st(d, "room"), st(d, "name")), name));
    let rooms = list(&plan["floors"]).iter().flat_map(|f| list(&f["rooms"])).any(|r| r.as_str().is_some_and(|r| same(r, name)));
    // A variable comes before everything else.
    part != "variables" && (devices || rooms || taken(plan, "variables", name, None).is_some())
}

fn rename(v: &mut Value, s: &Said, asked: bool, old: &str, new: &str) {
    let hit = |x: &Value| x.as_str().is_some_and(|x| same(x, old));
    match v {
        Value::Array(a) => for x in a { rename(x, s, asked, old, new) },
        Value::Object(o) => for (k, x) in o.iter_mut() {
            match k.as_str() {
                // The values of a driver's own command are its own.
                "with" | "lights" => {}
                "when" if x.is_object() => for w in s.start { if hit(&x[*w]) { x[*w] = json!(new) } },
                "if" | "while" => {
                    let mut all: Vec<&mut Value> = match x { Value::Array(a) => a.iter_mut().collect(), x => vec![x] };
                    for t in all.iter_mut().filter_map(|t| t.as_object_mut()) {
                        // The order of the conditions stays.
                        if asked && t.keys().any(|k| same(k, old)) { *t = std::mem::take(t).into_iter().map(|(k, v)| (if same(&k, old) { new.to_string() } else { k }, v)).collect() }
                        if s.run.contains(&"set") { for (_, v) in t.iter_mut() { if v.is_object() && hit(&v["variable"]) { v["variable"] = json!(new) } } }
                    }
                }
                k if s.run.contains(&k) && hit(x) => *x = json!(new),
                // `{ "to": { "variable": "Other" } }`
                "variable" if s.run.contains(&"set") && hit(x) => *x = json!(new),
                _ => rename(x, s, asked, old, new),
            }
        },
        // "${Guests} are here" in a message.
        Value::String(t) if s.run.contains(&"set") => { let was = format!("${{{old}}}"); if t.contains(&was) { *t = t.replace(&was, &format!("${{{new}}}")) } }
        _ => {}
    }
}

/// Who still needs it: it is what starts them, or what they look at.
fn needed(plan: &Value, part: &str, name: &str) -> Vec<String> {
    let (s, mut out) = (said(part), vec![]);
    let asked = s.asked && !other(plan, part, name);
    fn looks(v: &Value, s: &Said, asked: bool, name: &str) -> bool {
        let hit = |x: &Value| x.as_str().is_some_and(|x| same(x, name));
        match v {
            Value::Array(a) => a.iter().any(|x| looks(x, s, asked, name)),
            Value::Object(o) => o.iter().any(|(k, x)| match k.as_str() {
                "with" | "lights" => false,
                "when" if x.is_object() => s.start.iter().any(|w| hit(&x[*w])),
                "if" | "while" => { let one = std::slice::from_ref(x); x.as_array().map_or(one, Vec::as_slice).iter().filter_map(Value::as_object).any(|t| asked && t.keys().any(|k| same(k, name)) || s.run.contains(&"set") && t.values().any(|v| hit(&v["variable"]))) }
                "variable" => s.run.contains(&"set") && hit(x),
                _ => looks(x, s, asked, name),
            }),
            Value::String(t) => s.run.contains(&"set") && t.contains(&format!("${{{name}}}")),
            _ => false,
        }
    }
    for p in SPEAK {
        if p == "keypads" { for (k, v) in plan[p].as_object().into_iter().flatten() { if looks(v, &s, asked, name) { out.push(format!("the keypad {}", k.replace('/', " "))) } } continue }
        for x in list(&plan[p]) {
            // The steps of a schedule or a timer go with it, and what starts with it does not stand in it.
            if p == part && same(&st(x, "name"), name) { continue }
            if looks(x, &s, asked, name) { let called = [st(x, "name"), st(x, "note"), st(x, "room")].into_iter().find(|n| !n.is_empty()).unwrap_or_default(); out.push(format!("the {} {called}", if p == "scripts" { "script" } else { p.trim_end_matches('s') }).trim_end().to_string()) }
        }
    }
    out
}

/// The lines and buttons that run it go.
fn drop_runs(v: &mut Value, run: &[&str], name: &str, went: &mut Went) {
    let hits = |x: &Value| run.iter().any(|k| x[*k].as_str().is_some_and(|t| same(t, name)));
    match v {
        Value::Array(a) => { let n = a.len(); a.retain(|x| x.get("name").is_some() || !hits(x)); went.lines += n - a.len(); for x in a { drop_runs(x, run, name, went) } }
        Value::Object(o) => for (k, x) in o.iter_mut() { if !matches!(k.as_str(), "with" | "lights" | "if" | "while" | "when") { drop_runs(x, run, name, went) } },
        _ => {}
    }
}

fn above(at: &str) -> Option<(String, usize)> { let (a, i) = at.rsplit_once('/')?; Some((a.into(), i.parse().ok()?)) }
const GONE: &str = "The plan is another one by now. Try it once more";
fn steps<'p>(p: &'p mut Value, at: &str) -> Result<&'p mut Vec<Value>, String> {
    // A script without a step may have no list yet, and an "if" no "else".
    if p.pointer(at).is_none_or(Value::is_null) { let (up, key) = at.rsplit_once('/').ok_or(GONE)?; p.pointer_mut(up).and_then(Value::as_object_mut).ok_or(GONE)?.insert(key.into(), json!([])); }
    p.pointer_mut(at).and_then(Value::as_array_mut).ok_or_else(|| GONE.into())
}

/// The plan with this change in it, and what went along. The words of an error are for a person.
pub fn apply(plan: &Value, d: &Do) -> Result<(Value, Went), String> {
    let (mut p, mut went) = (plan.clone(), Went::default());
    let one = |p: &Value, part: &str, n: usize| p[part].get(n).cloned().ok_or(GONE);
    match d {
        Do::New { part, entry } => {
            let mut entry = entry.clone();
            // A script has a note, and no name that somebody goes by.
            if part != "scripts" { let n = proper(&st(&entry, "name"))?; if let Some(t) = taken(&p, part, &n, None) { return Err(format!("There is a {} called {t} already.", word(part))) } entry["name"] = json!(n) }
            if !p[part].is_array() { p[part] = json!([]) }
            p[part].as_array_mut().ok_or(GONE)?.push(entry);
        }
        Do::Copy { part, n } => {
            let mut x = one(&p, part, *n)?;
            if part == "scripts" { if !st(&x, "note").is_empty() { x["note"] = json!(format!("{} (copy)", st(&x, "note"))) } } else { x["name"] = json!(free(&p, part, &st(&x, "name"))) }
            // It goes in at the end: scripts and scenes that are known by their place keep it.
            p[part].as_array_mut().ok_or(GONE)?.push(x);
        }
        Do::Name { part, n, to } => {
            let (old, to) = (st(&one(&p, part, *n)?, "name"), proper(to)?);
            if let Some(t) = taken(&p, part, &to, Some(*n)) { return Err(format!("There is a {} called {t} already.", word(part))) }
            let s = said(part);
            let asked = s.asked && !other(&p, part, &old);
            if !old.is_empty() {
                for k in SPEAK { if !p[k].is_null() { rename(&mut p[k], &s, asked, &old, &to) } }
                if part == "scenes" { for x in p["scenes"].as_array_mut().into_iter().flatten() { if x["then"].as_str().is_some_and(|t| same(t, &old)) { x["then"] = json!(to) } } }
            }
            p[part][*n]["name"] = json!(to);
        }
        Do::Delete { part, n } => {
            let name = st(&one(&p, part, *n)?, "name");
            if part != "scripts" && !name.is_empty() {
                let who = needed(&p, part, &name);
                if !who.is_empty() { return Err(format!("{name} is still needed by {}{}. Change or delete that first.", who[..who.len().min(3)].join(", "), if who.len() > 3 { format!(" and {} more", who.len() - 3) } else { String::new() })) }
                let run = said(part).run;
                if !run.is_empty() {
                    // A button stays, and does nothing for now.
                    for keys in p["keypads"].as_object_mut().into_iter().flat_map(|o| o.values_mut()) {
                        for b in keys.as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) { for k in run { if b.get(*k).and_then(Value::as_str).is_some_and(|t| same(t, &name)) { b.remove(*k); went.buttons += 1 } } }
                    }
                    for k in SPEAK { if !matches!(k, "scenes" | "messages") && !p[k].is_null() { drop_runs(&mut p[k], run, &name, &mut went) } }
                    if part == "scenes" { for x in p["scenes"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) { if x.get("then").and_then(Value::as_str).is_some_and(|t| same(t, &name)) { x.remove("then"); } } }
                }
            }
            let all = p[part].as_array_mut().ok_or(GONE)?;
            all.remove(*n);
            if all.is_empty() && let_go(part) { if let Some(o) = p.as_object_mut() { o.remove(part.as_str()); } }
        }
        Do::Set { at, key, to } => {
            let o = p.pointer_mut(at).and_then(Value::as_object_mut).ok_or(GONE)?;
            if to.is_null() { o.remove(key); } else { o.insert(key.clone(), to.clone()); }
        }
        Do::Add { list, n, step } => { let l = steps(&mut p, list)?; l.insert((*n).min(l.len()), step.clone()) }
        Do::Put { at, step } => *p.pointer_mut(at).ok_or(GONE)? = step.clone(),
        Do::Take { at } => {
            // "Else" goes with everything in it.
            if let Some(i) = at.strip_suffix("/else") { p.pointer_mut(i).and_then(Value::as_object_mut).ok_or(GONE)?.remove("else"); }
            else { let (up, i) = above(at).ok_or(GONE)?; let l = steps(&mut p, &up)?; if i >= l.len() { return Err(GONE.into()) } l.remove(i); }
        }
        Do::Move { at, down } => {
            let (up, i) = above(at).ok_or(GONE)?;
            let l = steps(&mut p, &up)?;
            let to = if *down { i + 1 } else { i.wrapping_sub(1) };
            if i < l.len() && to < l.len() { l.swap(i, to) }
        }
    }
    Ok((p, went))
}
/// An empty list is no part of a plan any more, but scenes and scripts are asked for by everybody.
fn let_go(part: &str) -> bool { !matches!(part, "scenes" | "scripts") }

#[cfg(test)]
mod tests {
    use super::*;
    fn house() -> Value { serde_json::from_str(crate::example::HOUSE).unwrap() }
    fn go(p: &Value, d: Do) -> Value { apply(p, &d).unwrap().0 }
    fn s(t: &str) -> String { t.into() }
    /// Every text of a plan, so that a name can be looked for.
    fn all(v: &Value, out: &mut Vec<String>) { match v { Value::String(t) => out.push(t.clone()), Value::Array(a) => a.iter().for_each(|x| all(x, out)), Value::Object(o) => o.iter().for_each(|(k, x)| { out.push(k.clone()); all(x, out) }), _ => {} } }

    #[test]
    fn a_new_name_is_followed_and_comes_back() {
        for (part, _) in PARTS.iter().filter(|p| p.0 != "scripts") {
            let h = house();
            for n in 0..list(&h[*part]).len() {
                let was = st(&h[*part][n], "name");
                let new = go(&h, Do::Name { part: s(part), n, to: s("Brand New") });
                assert_eq!(new[*part][n]["name"], "Brand New");
                assert_eq!(go(&new, Do::Name { part: s(part), n, to: was.clone() }), h, "{part} {was}");
            }
        }
        let new = go(&house(), Do::Name { part: s("scenes"), n: 1, to: s("Sleep") });
        let mut t = vec![];
        for k in ["scenes", "schedules", "scripts", "macros", "keypads"] { all(&new[k], &mut t) }
        // The buttons keep the name on them.
        assert_eq!(t.iter().filter(|x| *x == "Goodnight").count(), 2, "{t:?}");
        assert_eq!(new["macros"][0]["do"][0], json!({ "scene": "Sleep" }));
        let new = go(&house(), Do::Name { part: s("variables"), n: 1, to: s("Openings") });
        assert_eq!((&new["scripts"][1]["when"], &new["messages"][1]["text"], &new["scripts"][1]["do"][0]["if"][0]["Openings"]), (&json!({ "variable": "Openings" }), &json!("The doors were opened ${Openings} times while nobody was home."), &json!(">= 3")));
        assert!(!new.to_string().contains("Doors Opened"));
        assert_eq!(apply(&house(), &Do::Name { part: s("scenes"), n: 0, to: s("dinner") }).unwrap_err(), "There is a scene called Dinner already.");
    }
    #[test]
    fn what_goes_with_it_and_what_holds_it() {
        let (p, w) = apply(&house(), &Do::Delete { part: s("scenes"), n: 2 }).unwrap();
        assert_eq!((w.buttons, w.said().as_str()), (2, "2 keypad buttons and 1 script line"));
        assert_eq!(p["keypads"]["Kitchen/Keypad"][3], json!({ "name": "Dinner" }));
        // The button on the screen stays as well, without its step.
        assert_eq!(p["button screens"][0]["buttons"][1], json!({ "name": "Dinner", "do": [] }));
        assert_eq!(apply(&house(), &Do::Delete { part: s("variables"), n: 0 }).unwrap_err(), "Away is still needed by the schedule Outside on, the schedule Work morning, the script Coming home and 1 more. Change or delete that first.");
        let (p, w) = apply(&house(), &Do::Delete { part: s("timers"), n: 0 }).unwrap();
        assert_eq!((w.lines, list(&p["scripts"][3]["do"]).len()), (1, 1));
        assert!(apply(&house(), &Do::Delete { part: s("scripts"), n: 99 }).is_err());
    }
    #[test]
    fn steps_come_move_and_go() {
        let p = go(&house(), Do::New { part: s("scripts"), entry: json!({ "when": { "device": "Hall/Motion", "event": "senses motion" }, "do": [] }) });
        let n = list(&p["scripts"]).len() - 1;
        let l = format!("/scripts/{n}/do");
        let p = go(&p, Do::Add { list: l.clone(), n: 9, step: json!({ "light": "Hall/Cans", "to": "on" }) });
        let p = go(&p, Do::Add { list: l.clone(), n: 1, step: json!({ "if": { "Away": "yes" }, "then": [] }) });
        let p = go(&p, Do::Add { list: format!("{l}/1/then"), n: 0, step: json!({ "wait": 5 }) });
        let p = go(&p, Do::Add { list: format!("{l}/1/else"), n: 0, step: json!({ "stop": true }) });
        let p = go(&p, Do::Set { at: format!("{l}/0"), key: s("to"), to: json!(40) });
        let p = go(&p, Do::Move { at: format!("{l}/0"), down: true });
        assert_eq!(p["scripts"][n]["do"], json!([{ "if": { "Away": "yes" }, "then": [{ "wait": 5 }], "else": [{ "stop": true }] }, { "light": "Hall/Cans", "to": 40 }]));
        // The last one stays the last one.
        assert_eq!(go(&p, Do::Move { at: format!("{l}/1"), down: true }), p);
        assert_eq!(go(&p, Do::Move { at: format!("{l}/0"), down: false }), p);
        let p = go(&p, Do::Take { at: format!("{l}/0/else") });
        let p = go(&p, Do::Take { at: format!("{l}/1") });
        assert_eq!(p["scripts"][n]["do"], json!([{ "if": { "Away": "yes" }, "then": [{ "wait": 5 }] }]));
        assert!(apply(&p, &Do::Take { at: format!("{l}/7") }).is_err());
    }
    #[test]
    fn a_copy_has_a_name_of_its_own() {
        let p = go(&house(), Do::Copy { part: s("scenes"), n: 0 });
        assert_eq!((&p["scenes"][3]["name"], &p["scenes"][3]["lights"]), (&json!("Welcome 2"), &p["scenes"][0]["lights"]));
        assert!(apply(&house(), &Do::New { part: s("scenes"), entry: json!({ "name": " " }) }).is_err());
    }
}
