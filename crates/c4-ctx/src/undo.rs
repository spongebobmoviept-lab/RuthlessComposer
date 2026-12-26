//! One undo history for the whole program: a person's changes and an AI's.
//!
//! A step says how to take a change back as plain ops, so undoing is the same checked path as
//! doing. Whoever makes the change pushes the step after it was confirmed.

use crate::Value;
use std::sync::{Arc, Mutex};

/// One op with its arguments.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Call {
    /// Area key.
    pub area: String,
    /// Op name.
    pub op: String,
    /// Its arguments.
    pub args: Value,
}
impl Call {
    /// From its parts.
    pub fn new(area: &str, op: &str, args: Value) -> Call {
        Call {
            area: area.into(),
            op: op.into(),
            args,
        }
    }
}

/// One change that can be taken back.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Step {
    /// `"Rename Kitchen"`; shown as "Undo Rename Kitchen".
    pub title: String,
    /// Run in order to take it back.
    pub back: Vec<Call>,
    /// Run in order to do it again.
    pub again: Vec<Call>,
    /// An AI made it.
    pub by_ai: bool,
}

#[derive(Default)]
struct Lists {
    done: Vec<Step>,
    undone: Vec<Step>,
    /// Steps that could not be undone or redone. Set aside so they are reported but do not block
    /// the steps older than them (#46).
    failed: Vec<Step>,
    /// Per family of item, the new number something came back under when a delete was undone, so
    /// the numbers still waiting in the rest of the history can follow it. `family -> old -> new`.
    remap: std::collections::HashMap<String, std::collections::HashMap<i64, i64>>,
    busy: bool,
}

/// The history. Cheap to clone; every clone is the same one.
#[derive(Clone, Default)]
pub struct History(Arc<Mutex<Lists>>);

impl History {
    /// A change was made and confirmed.
    pub fn push(&self, s: Step) {
        let mut l = self.0.lock().unwrap();
        l.done.push(s);
        l.undone.clear();
        if l.done.len() > 500 {
            l.done.remove(0);
        }
    }
    /// What Undo would take back.
    pub fn next_undo(&self) -> Option<Step> {
        self.0.lock().unwrap().done.last().cloned()
    }
    /// What Redo would do again.
    pub fn next_redo(&self) -> Option<Step> {
        self.0.lock().unwrap().undone.last().cloned()
    }
    /// An undo or redo is running.
    pub fn busy(&self) -> bool {
        self.0.lock().unwrap().busy
    }
    /// Another project was opened: the old steps mean nothing there.
    pub fn clear(&self) {
        let mut l = self.0.lock().unwrap();
        l.done.clear();
        l.undone.clear();
        l.failed.clear();
        l.remap.clear();
    }
    /// The titles, newest first: `(done, undone)`.
    pub fn titles(&self, limit: usize) -> (Vec<String>, Vec<String>) {
        let l = self.0.lock().unwrap();
        let t = |v: &[Step]| v.iter().rev().take(limit).map(|s| s.title.clone()).collect();
        (t(&l.done), t(&l.undone))
    }
    /// Take the next step out to run it. `None`: nothing there, or one is running already.
    /// Always call [`History::finish`] afterwards.
    pub fn begin(&self, undo: bool) -> Option<Step> {
        let mut l = self.0.lock().unwrap();
        if l.busy {
            return None;
        }
        let s = if undo { l.done.pop() } else { l.undone.pop() }?;
        l.busy = true;
        Some(s)
    }
    /// The step ran. A success goes to the stack it can be reversed from (an undone step to the
    /// redo stack, a redone one back to the undo stack). A FAILED step is set aside in `failed`,
    /// reported but never pushed back where it would be tried over and over and block every step
    /// older than it (#46).
    pub fn finish(&self, s: Step, undo: bool, ok: bool) {
        let mut l = self.0.lock().unwrap();
        l.busy = false;
        match (undo, ok) {
            (_, false) => l.failed.push(s),
            (true, true) => l.undone.push(s),
            (false, true) => l.done.push(s),
        }
    }
    /// Titles of the steps that could not be undone or redone and were set aside, newest first.
    pub fn failed_titles(&self, limit: usize) -> Vec<String> {
        self.0.lock().unwrap().failed.iter().rev().take(limit).map(|s| s.title.clone()).collect()
    }
    /// Learn that an item this `op`'s family had under one number came back under another, from a
    /// call's arguments (the old number) and its result (the new one). Used to follow the item
    /// through the numbers still waiting in the rest of the history.
    pub fn remap_learn(&self, op: &str, args: &Value, result: &Value) {
        let fam = family(op).to_string();
        let mut l = self.0.lock().unwrap();
        for key in ["id", "event_id"] {
            if let (Some(old), Some(new)) = (as_i64(args.get(key)), as_i64(result.get(key))) {
                if old != new {
                    l.remap.entry(fam.clone()).or_default().insert(old, new);
                }
            }
        }
    }
    /// Rewrite the `id`/`event_id` of a waiting call to the number its item has now, within the
    /// same family of op. The value keeps the shape it had (a number, or a string of digits).
    pub fn remap_apply(&self, op: &str, args: &mut Value) {
        let fam = family(op);
        let l = self.0.lock().unwrap();
        let Some(m) = l.remap.get(fam) else { return };
        for key in ["id", "event_id"] {
            if let Some(old) = as_i64(args.get(key)) {
                if let Some(&new) = m.get(&old) {
                    args[key] = if args[key].is_string() { Value::from(new.to_string()) } else { Value::from(new) };
                }
            }
        }
    }
}

/// The item family of an op: its name without a trailing action word, so `scene_save` and
/// `scene_delete` share one family and a renumbering seen by one is seen by the other. A number is
/// only ever followed within one family, so two kinds that happen to share a number are kept apart.
fn family(op: &str) -> &str {
    for suf in ["_save", "_delete", "_remove", "_add", "_modify", "_set", "_create", "_switch"] {
        if let Some(stem) = op.strip_suffix(suf) {
            return stem;
        }
    }
    op
}

/// A whole number from a value that may be a JSON number or a string of digits.
fn as_i64(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn a_failed_undo_is_set_aside_and_does_not_block_the_older_steps() {
        let h = History::default();
        let older = Step { title: "Rename Kitchen".into(), back: vec![Call::new("system", "rename", json!({}))], again: vec![], by_ai: false };
        let newer = Step { title: "Rename Den".into(), back: vec![Call::new("system", "rename", json!({}))], again: vec![], by_ai: false };
        h.push(older.clone());
        h.push(newer.clone());
        // The newest undo fails.
        let got = h.begin(true).unwrap();
        assert!(h.busy() && h.begin(true).is_none());
        h.finish(got, true, false);
        // It is set aside and reported, NOT left on top blocking: the older step is now reachable.
        assert_eq!(h.failed_titles(9), vec!["Rename Den".to_string()]);
        assert_eq!(h.next_undo(), Some(older.clone()));
        // The older one undoes fine and can be redone.
        let got = h.begin(true).unwrap();
        h.finish(got, true, true);
        assert!(h.next_undo().is_none());
        assert_eq!(h.next_redo(), Some(older));
    }

    #[test]
    fn a_renumbered_item_is_followed_through_the_rest_of_the_undo_list() {
        let h = History::default();
        // Undoing a delete re-added scene 4, which came back as 7.
        h.remap_learn("scene_save", &json!({ "id": 4 }), &json!({ "id": 7 }));
        // A waiting "delete scene 4" now points at 7.
        let mut del = json!({ "id": 4 });
        h.remap_apply("scene_delete", &mut del);
        assert_eq!(del, json!({ "id": 7 }));
        // A string id keeps its shape.
        let mut s = json!({ "id": "4" });
        h.remap_apply("scene_delete", &mut s);
        assert_eq!(s, json!({ "id": "7" }));
        // Another family with the same number is left alone.
        let mut other = json!({ "id": 4 });
        h.remap_apply("announcement_remove", &mut other);
        assert_eq!(other, json!({ "id": 4 }));
    }
}
