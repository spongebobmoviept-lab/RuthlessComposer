//! New numbers after something was made again, followed through the steps that wait in an undo list.
//!
//! What an undo makes again has another number than before: scene 4 comes back as 7. The steps that
//! wait below it in the list still say 4. [`Moves`] holds what one step renumbered, and
//! [`Moves::follow`] puts it into the others.
//!
//! The controller hands out the lowest free number, so a number can mean one thing in one step and
//! another in the next. Three rules keep them apart. All numbers of one step change at once, never
//! one after the other. A number is only followed as far as the step that made or deleted what it
//! stands for. And a number that is taken now, while an older step still means something deleted by
//! it, becomes a name of its own there (below zero) until that comes back too.

use crate::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering};

/// The op that makes an entry of an agent again. It has `family` and `was` of what it makes; `known_as`
/// is the number older steps have for it when that is another one.
const AGAIN: &str = "entry_back";
/// These hold numbers inside what they give back (scripts, a whole scene). They get the list `moved`
/// and put the new numbers in themselves.
const CARRY: [&str; 3] = [AGAIN, "restore", "put_back"];

/// Old numbers with what stands for them, for each family: `scene`, `timer`, `message:push`, `item`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moves(HashMap<String, BTreeMap<i64, i64>>);

/// One undo step, whatever type a list keeps it in: op and arguments of every call.
pub trait Waiting {
    /// The calls that take it back.
    fn back(&mut self) -> Vec<(&str, &mut Value)>;
    /// The calls that do it again.
    fn again(&mut self) -> Vec<(&str, &mut Value)>;
}

fn number(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}
/// The family of what an op is about. A number is only ever followed within one.
fn family(op: &str, args: &Value) -> Option<String> {
    if op.starts_with("scene_") {
        return Some("scene".into());
    }
    if op.starts_with("message_") {
        return Some(format!("message:{}", args["kind"].as_str().unwrap_or("")));
    }
    if op.starts_with("button_screen_") {
        return Some(format!("button_screen:{}", number(args.get("room_id")).unwrap_or(0)));
    }
    if let Some(f) = ["media_scene", "announcement", "macro", "timer"].iter().find(|f| op.strip_prefix(**f).is_some_and(|r| r.starts_with('_'))) {
        return Some(f.to_string());
    }
    if op == "service_order" {
        return Some("service".into());
    }
    // Any other op by its name without the action word. One without it is about nothing known.
    let suffix = ["_save", "_delete", "_remove", "_add", "_modify", "_set", "_create", "_switch"];
    suffix.iter().find_map(|s| op.strip_suffix(s)).map(str::to_string)
}
/// Every number of the op's own family in its arguments.
fn each(op: &str, args: &mut Value, f: &mut dyn FnMut(&str, &mut Value)) {
    let Some(fam) = family(op, args) else { return };
    let keys: &[&str] = if fam == "scene" { &["scene_id", "scene_ids"] } else if op == "service_order" { &["ids"] } else { &["id", "event_id"] };
    let Some(o) = args.as_object_mut() else { return };
    for (k, v) in o.iter_mut() {
        if keys.contains(&k.as_str()) || op == "scene_toggle_set" && k == "to" {
            match v {
                Value::Array(a) => a.iter_mut().for_each(|v| f(&fam, v)),
                v => f(&fam, v),
            }
        }
    }
}
fn deletes(op: &str) -> bool {
    if op.starts_with("scene_") { op == "scene_delete" } else { op.ends_with("_delete") || op.ends_with("_remove") }
}
/// The numbers these calls delete, and the ones they make again, as the calls know them.
fn deleted(calls: Vec<(&str, &mut Value)>) -> HashSet<(String, i64)> {
    let mut out = HashSet::new();
    for (op, args) in calls.into_iter().filter(|c| deletes(c.0)) {
        each(op, args, &mut |f, v| out.extend(number(Some(v)).map(|n| (f.to_string(), n))));
    }
    out
}
fn made_again(calls: Vec<(&str, &mut Value)>) -> HashSet<(String, i64)> {
    let of = |a: &Value| Some((a["family"].as_str()?.to_string(), number(a.get("known_as")).or_else(|| number(a.get("was")))?));
    calls.into_iter().filter(|c| c.0 == AGAIN).filter_map(|(_, a)| of(a)).collect()
}

impl Moves {
    /// Nothing has another number.
    pub fn is_empty(&self) -> bool {
        self.0.values().all(BTreeMap::is_empty)
    }
    fn put(&mut self, family: &str, was: i64, is: i64) {
        if was != is {
            self.0.entry(family.into()).or_default().insert(was, is);
        }
    }
    fn get(&self, family: &str, n: i64) -> Option<i64> {
        self.0.get(family)?.get(&n).copied()
    }
    /// What a call renumbered. `args` as the step had them, not as they were sent.
    pub fn learn(&mut self, op: &str, args: &Value, answer: &Value) {
        for r in answer["renumbered"].as_array().into_iter().flatten() {
            let (Some(f), Some(was), Some(is)) = (r["family"].as_str(), r["was"].as_i64(), r["is"].as_i64()) else { continue };
            let known = if op == AGAIN && args["family"] == f && args["was"] == was { number(args.get("known_as")) } else { None };
            self.put(f, known.unwrap_or(was), is);
        }
        if op == "put_back" {
            for r in answer["numbers"].as_array().into_iter().flatten() {
                if let (Some(was), Some(is)) = (r["was"].as_i64(), r["is"].as_i64()) {
                    self.put("item", was, is);
                }
            }
        }
        // A save that names what it is about, and answers with another number: it was made anew.
        if let Some(f) = op.ends_with("_save").then(|| family(op, args)).flatten() {
            for k in ["id", "event_id"] {
                if let (Some(was), Some(is)) = (number(args.get(k)), number(answer.get(k))) {
                    self.put(&f, was, is);
                }
            }
        }
    }
    /// Something was made a second time: what takes it back now names another number than before.
    pub fn between(&mut self, before: Vec<(&str, &mut Value)>, now: Vec<(&str, &mut Value)>) {
        if before.len() != now.len() || before.iter().zip(&now).any(|(a, b)| a.0 != b.0) {
            return;
        }
        for ((op, a), (_, b)) in before.into_iter().zip(now).filter(|c| deletes(c.0 .0)) {
            let (mut x, mut y) = (Vec::new(), Vec::new());
            each(op, a, &mut |f, v| x.extend(number(Some(v)).map(|n| (f.to_string(), n))));
            each(op, b, &mut |f, v| y.extend(number(Some(v)).map(|n| (f.to_string(), n))));
            for ((f, was), (g, is)) in x.into_iter().zip(y) {
                if f == g && self.get(&f, was).is_none() {
                    self.put(&f, was, is);
                }
            }
        }
    }
    /// Put the new numbers into one call. A number keeps the shape it had.
    pub fn apply(&self, op: &str, args: &mut Value) {
        if self.is_empty() {
            return;
        }
        if !CARRY.contains(&op) {
            return each(op, args, &mut |f, v| {
                if let Some(is) = number(Some(v)).and_then(|n| self.get(f, n)) {
                    *v = if v.is_string() { json!(is.to_string()) } else { json!(is) };
                }
            });
        }
        let own = (args["family"].as_str().unwrap_or("").to_string(), number(args.get("was")));
        let known = number(args.get("known_as")).or(own.1);
        if let Some(is) = known.and_then(|n| self.get(&own.0, n)) {
            args["known_as"] = json!(is);
        }
        let mut list = args["moved"].as_array().cloned().unwrap_or_default();
        for m in &mut list {
            if let Some(is) = m["family"].as_str().zip(m["is"].as_i64()).and_then(|(f, n)| self.get(f, n)) {
                m["is"] = json!(is);
            }
        }
        let had: HashSet<(String, i64)> = list.iter().filter_map(|m| Some((m["family"].as_str()?.to_string(), m["was"].as_i64()?))).collect();
        for (f, was, is) in self.0.iter().flat_map(|(f, m)| m.iter().map(move |(a, b)| (f, *a, *b))) {
            if !had.contains(&(f.clone(), was)) && !(*f == own.0 && Some(was) == own.1) {
                list.push(json!({ "family": f, "was": was, "is": is }));
            }
        }
        if !list.is_empty() {
            args["moved"] = json!(list);
        }
    }
    /// Put the new numbers into the steps that wait, the next one to run first. `undo`: they wait to be taken
    /// back; else to be done again.
    pub fn follow<'a, S: Waiting + 'a>(mut self, steps: impl Iterator<Item = &'a mut S>, undo: bool) {
        static NAME: AtomicI64 = AtomicI64::new(-1_000_000);
        for s in steps {
            // Beyond this step the first ones mean something that is not there now, the others nothing yet known.
            let (come, go) = if undo {
                (made_again(s.back()), deleted(s.back()))
            } else {
                (deleted(s.back()).into_iter().chain(made_again(s.again())).collect(), deleted(s.again()))
            };
            for (f, n) in &come {
                let Some(m) = self.0.get_mut(f) else { continue };
                m.remove(n);
                if m.values().any(|is| is == n) {
                    m.insert(*n, NAME.fetch_sub(1, Ordering::Relaxed));
                }
            }
            for (op, args) in s.back() {
                self.apply(op, args);
            }
            for (op, args) in s.again() {
                self.apply(op, args);
            }
            for (f, n) in &go {
                if let Some(m) = self.0.get_mut(f) {
                    m.remove(n);
                }
            }
            if self.is_empty() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Call, Step};

    fn call(op: &str, args: Value) -> Call { Call::new("agents", op, args) }
    fn del(id: i64) -> Call { call("scene_delete", json!({ "scene_id": id })) }
    fn back(was: i64) -> Call { call("entry_back", json!({ "family": "scene", "was": was })) }
    fn set(id: i64) -> Step { Step { title: String::new(), back: vec![call("scene_rename", json!({ "scene_id": id }))], again: vec![call("scene_rename", json!({ "scene_id": id }))], by_ai: false, stays: vec![] } }
    fn step(back: Vec<Call>, again: Vec<Call>) -> Step { Step { title: String::new(), back, again, by_ai: false, stays: vec![] } }
    fn moves(l: &[(i64, i64)]) -> Moves { let mut m = Moves::default(); for (a, b) in l { m.put("scene", *a, *b) } m }
    fn id(s: &Step) -> i64 { s.back[0].args["scene_id"].as_i64().unwrap() }

    #[test]
    fn a_number_is_followed_to_the_step_that_made_it_and_no_further() {
        // Oldest first: another scene 4 was renamed and deleted, then this one was made and renamed.
        let mut l = [set(4), step(vec![back(4)], vec![del(4)]), step(vec![del(4)], vec![call("scene_add", json!({}))]), set(4)];
        moves(&[(4, 7)]).follow(l.iter_mut().rev(), true);
        assert_eq!((id(&l[3]), l[2].back[0].args["scene_id"].clone(), &l[1], id(&l[0])), (7, json!(7), &step(vec![back(4)], vec![del(4)]), 4));
    }
    #[test]
    fn a_number_that_is_taken_now_does_not_mix_two_scenes_up() {
        // 4 was deleted, then 5. Taken back, 5 comes as 4, the lowest free one. Then 4 comes as 5.
        let mut l = vec![set(4), set(5), step(vec![back(4)], vec![del(4)])];
        moves(&[(5, 4)]).follow(l.iter_mut().rev(), true);
        assert_eq!(id(&l[1]), 4);
        assert!(id(&l[0]) < 0, "4 is another scene now");
        let s = l.pop().unwrap();
        assert_eq!(s.back[0].args["moved"], json!([{ "family": "scene", "was": 5, "is": 4 }]));
        let mut m = Moves::default();
        m.learn("entry_back", &s.back[0].args, &json!({ "renumbered": [{ "family": "scene", "was": 4, "is": 5 }] }));
        m.follow(l.iter_mut().rev(), true);
        assert_eq!((id(&l[0]), id(&l[1])), (5, 4));
    }
    #[test]
    fn two_numbers_that_change_places_change_at_once() {
        let mut a = json!({ "scene_ids": [4, 5], "id": 4 });
        moves(&[(4, 5), (5, 4)]).apply("scene_sync", &mut a);
        assert_eq!(a, json!({ "scene_ids": [5, 4], "id": 4 }));
        let mut t = json!({ "scene_id": 4, "to": 5 });
        moves(&[(4, 5), (5, 4)]).apply("scene_toggle_set", &mut t);
        assert_eq!(t, json!({ "scene_id": 5, "to": 4 }));
        // Another family with the same number is left alone, and a string stays one.
        let mut other = json!({ "id": 4 });
        moves(&[(4, 5)]).apply("announcement_remove", &mut other);
        assert_eq!(other, json!({ "id": 4 }));
        let mut m = Moves::default();
        m.learn("timer_save", &json!({ "id": 4 }), &json!({ "id": 7 }));
        let mut s = json!({ "id": "4" });
        m.apply("timer_delete", &mut s);
        assert_eq!(s, json!({ "id": "7" }));
    }
    #[test]
    fn done_again_it_is_followed_the_other_way() {
        // Next to do again last: make a scene, rename it, delete it, make another one with its number.
        let mut l = [step(vec![del(4)], vec![call("scene_add", json!({}))]), step(vec![back(4)], vec![del(4)]), set(4)];
        let mut m = Moves::default();
        let (mut a, mut b) = (json!({ "scene_id": 4 }), json!({ "scene_id": 6 }));
        m.between(vec![("scene_delete", &mut a)], vec![("scene_delete", &mut b)]);
        m.follow(l.iter_mut().rev(), false);
        assert_eq!((id(&l[2]), l[1].again[0].args["scene_id"].clone(), l[0].back[0].args["scene_id"].clone()), (6, json!(6), json!(4)));
    }
}
