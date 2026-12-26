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
    /// The step ran. When it failed the change is still there, so it goes back where it was.
    pub fn finish(&self, s: Step, undo: bool, ok: bool) {
        let mut l = self.0.lock().unwrap();
        l.busy = false;
        if undo == ok {
            l.undone.push(s)
        } else {
            l.done.push(s)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn a_failed_undo_can_be_tried_again() {
        let h = History::default();
        let s = Step {
            title: "Rename Den".into(),
            back: vec![Call::new("system", "rename", json!({}))],
            again: vec![],
            by_ai: false,
        };
        h.push(s.clone());
        let got = h.begin(true).unwrap();
        assert!(h.busy() && h.begin(true).is_none());
        h.finish(got, true, false);
        assert_eq!(h.next_undo(), Some(s.clone()));
        let got = h.begin(true).unwrap();
        h.finish(got, true, true);
        assert!(h.next_undo().is_none());
        let got = h.begin(false).unwrap();
        h.finish(got, false, true);
        assert_eq!(h.next_undo(), Some(s));
        assert!(h.next_redo().is_none());
    }
}
