//! One undo history for the whole program: a person's changes and an AI's.
//!
//! A step says how to take a change back as plain ops, so undoing is the same checked path as
//! doing. Whoever makes the change pushes the step after it was confirmed.

use crate::known::{Differs, Known};
use crate::moves::{Moves, Waiting};
use crate::{AreaError, AreaResult, Items, Value};
use std::collections::HashMap;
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

impl Step {
    /// Every call of it, both ways.
    fn calls(&self) -> impl Iterator<Item = (&str, &str, &Value)> {
        self.back.iter().chain(&self.again).map(|c| (c.area.as_str(), c.op.as_str(), &c.args))
    }
}

#[cfg(test)]
impl Waiting for Step {
    fn back(&mut self) -> Vec<(&str, &mut Value)> {
        self.back.iter_mut().map(|c| (c.op.as_str(), &mut c.args)).collect()
    }
    fn again(&mut self) -> Vec<(&str, &mut Value)> {
        self.again.iter_mut().map(|c| (c.op.as_str(), &mut c.args)).collect()
    }
}

/// A step in the history, with what its things were.
#[derive(Clone)]
struct Kept {
    step: Step,
    /// `None`: the project could not be read then.
    known: Option<Known>,
    /// Something else was changed while it was read, so it may show what a later step did. It is read again when that one
    /// was taken back.
    late: bool,
}
impl Kept {
    fn look(&mut self, items: &Items) {
        self.known = Some(Known::of(items, self.step.calls()));
        self.late = false;
    }
}
impl Waiting for Kept {
    fn back(&mut self) -> Vec<(&str, &mut Value)> {
        self.step.back.iter_mut().map(|c| (c.op.as_str(), &mut c.args)).collect()
    }
    fn again(&mut self) -> Vec<(&str, &mut Value)> {
        self.step.again.iter_mut().map(|c| (c.op.as_str(), &mut c.args)).collect()
    }
}

#[derive(Default)]
struct Lists {
    done: Vec<Kept>,
    undone: Vec<Kept>,
    /// Steps that could not be undone or redone. Set aside so they are reported but do not block
    /// the steps older than them (#46).
    failed: Vec<Step>,
    busy: bool,
    /// How often the project was replaced or another one opened.
    project: u64,
    /// `project` when the step that runs was taken out.
    began: u64,
    /// Items that were made again: old number and new.
    moved: HashMap<i64, i64>,
    /// Changes that run now, and how many began or ended so far.
    writing: usize,
    writes: u64,
}

/// How a step ended.
pub enum End<'a> {
    /// Not started: it stays where it was.
    NotRun,
    /// It failed or was refused: it is set aside in `failed`, reported but never pushed back where it would be tried
    /// over and over and block every step older than it (#46).
    Failed,
    /// It ran; with the project read after it.
    Ran(Option<&'a Items>),
}

/// The history. Cheap to clone; every clone is the same one.
#[derive(Clone, Default)]
pub struct History(Arc<Mutex<Lists>>);

impl History {
    /// A change was made and confirmed. `project`: what [`History::project`] was before it; when another project came
    /// since, the step is dropped. `seen`: the project read after the change; `sure`: nothing else was changed until then.
    pub fn push(&self, step: Step, project: u64, seen: Option<&Items>, sure: bool) {
        let mut l = self.0.lock().unwrap();
        if l.project != project {
            return;
        }
        let mut k = Kept { step, known: None, late: true };
        if let Some(items) = seen {
            k.look(items);
            k.late = !sure;
        }
        if let (Some(k), Some(before)) = (&mut k.known, l.done.last().and_then(|b| b.known.as_ref())) {
            k.share(before);
        }
        l.done.push(k);
        l.undone.clear();
        if l.done.len() > 500 {
            l.done.remove(0);
        }
    }
    /// What Undo would take back.
    pub fn next_undo(&self) -> Option<Step> {
        self.0.lock().unwrap().done.last().map(|k| k.step.clone())
    }
    /// What Redo would do again.
    pub fn next_redo(&self) -> Option<Step> {
        self.0.lock().unwrap().undone.last().map(|k| k.step.clone())
    }
    /// An undo or redo is running.
    pub fn busy(&self) -> bool {
        self.0.lock().unwrap().busy
    }
    /// Another project was opened, or put on the controller: the old steps mean nothing there. The list of the window
    /// goes by [`History::project`] and is emptied too.
    pub fn clear(&self) {
        let mut l = self.0.lock().unwrap();
        l.project += 1;
        l.done.clear();
        l.undone.clear();
        l.failed.clear();
        l.moved.clear();
    }
    /// Grows with each [`History::clear`]: what was written down under another number belongs to another project.
    pub fn project(&self) -> u64 {
        self.0.lock().unwrap().project
    }
    /// These items were made again under other numbers (old, new).
    pub fn renumbered(&self, ids: &HashMap<i64, i64>) {
        self.0.lock().unwrap().moved.extend(ids);
    }
    /// May this step run on the project as it is `now`? An error says in plain words why not; with the code
    /// `another_project` the whole list was emptied. `known`: what its things were, `None` when that could not be read.
    pub fn may_run(&self, title: &str, undo: bool, known: Option<&Known>, now: &Items) -> AreaResult<()> {
        let not = if undo { "Not undone" } else { "Not done again" };
        let moved = self.0.lock().unwrap().moved.clone();
        let off = |why: &str, code| AreaError::new(409, code, format!("{not}, nothing was changed: \"{title}\" was taken off the list. {why}"));
        match known.map(|k| k.check(now, &moved)) {
            Some(Ok(())) => Ok(()),
            Some(Err(Differs::Item(why))) => Err(off(&why, "changed_since")),
            None => Err(off("The project could not be read when it was done, so nobody can say if it is still about the same things.", "not_known")),
            Some(Err(Differs::Project(why))) => {
                self.clear();
                Err(AreaError::new(409, "another_project", format!("{not}, nothing was changed. {why} The changes in the list were made in the other project, so the list was emptied.")))
            }
        }
    }
    /// A change begins; it ends when what this gives is dropped.
    pub fn writing(&self) -> Writing {
        let mut l = self.0.lock().unwrap();
        l.writing += 1;
        l.writes += 1;
        Writing(self.clone())
    }
    /// How many changes began or ended, and whether one runs now. The same twice with none running: nothing changed.
    pub fn writes(&self) -> (u64, bool) {
        let l = self.0.lock().unwrap();
        (l.writes, l.writing > 0)
    }
    /// The titles, newest first: `(done, undone)`.
    pub fn titles(&self, limit: usize) -> (Vec<String>, Vec<String>) {
        let l = self.0.lock().unwrap();
        let t = |v: &[Kept]| v.iter().rev().take(limit).map(|k| k.step.title.clone()).collect();
        (t(&l.done), t(&l.undone))
    }
    /// Take the next step out to run it, with what its things were. `None`: nothing there, or one is running already.
    /// Always call [`History::finish`] afterwards.
    pub fn begin(&self, undo: bool) -> Option<(Step, Option<Known>)> {
        let mut l = self.0.lock().unwrap();
        if l.busy {
            return None;
        }
        let k = if undo { l.done.pop() } else { l.undone.pop() }?;
        l.busy = true;
        l.began = l.project;
        Some((k.step, k.known))
    }
    /// The step ended. A success goes to the stack it can be reversed from (an undone step to the
    /// redo stack, a redone one back to the undo stack).
    pub fn finish(&self, step: Step, known: Option<Known>, undo: bool, end: End) {
        let mut l = self.0.lock().unwrap();
        l.busy = false;
        if l.began != l.project {
            return;
        }
        let mut k = Kept { step, known, late: false };
        match end {
            End::NotRun => if undo { l.done.push(k) } else { l.undone.push(k) },
            End::Failed => l.failed.push(k.step),
            End::Ran(seen) => {
                (k.known, k.late) = (None, true);
                if let Some(items) = seen {
                    k.look(items);
                }
                let (from, to) = { let l = &mut *l; if undo { (&mut l.done, &mut l.undone) } else { (&mut l.undone, &mut l.done) } };
                to.push(k);
                // This is how the project was when the next one was made.
                if let (Some(next), Some(items)) = (from.last_mut().filter(|n| n.late), seen) {
                    next.look(items);
                }
            }
        }
    }
    /// Titles of the steps that could not be undone or redone and were set aside, newest first.
    pub fn failed_titles(&self, limit: usize) -> Vec<String> {
        self.0.lock().unwrap().failed.iter().rev().take(limit).map(|s| s.title.clone()).collect()
    }
    /// A step gave things other numbers: the steps that wait in the same list get them too. `undo`: the ones that
    /// can still be taken back, else the ones that can be done again.
    pub fn follow(&self, moves: Moves, undo: bool) {
        let mut l = self.0.lock().unwrap();
        let list = if undo { &mut l.done } else { &mut l.undone };
        moves.follow(list.iter_mut().rev(), undo);
    }
}
/// A change that runs. See [`History::writing`].
pub struct Writing(History);
impl Drop for Writing {
    fn drop(&mut self) {
        let mut l = self.0 .0.lock().unwrap();
        l.writing -= 1;
        l.writes += 1;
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
        h.push(older.clone(), 0, None, true);
        h.push(newer.clone(), 0, None, true);
        // The newest undo fails.
        let (got, known) = h.begin(true).unwrap();
        assert!(h.busy() && h.begin(true).is_none());
        h.finish(got, known, true, End::Failed);
        // It is set aside and reported, NOT left on top blocking: the older step is now reachable.
        assert_eq!(h.failed_titles(9), vec!["Rename Den".to_string()]);
        assert_eq!(h.next_undo(), Some(older.clone()));
        // The older one undoes fine and can be redone.
        let (got, known) = h.begin(true).unwrap();
        h.finish(got, known, true, End::Ran(None));
        assert!(h.next_undo().is_none());
        assert_eq!(h.next_redo(), Some(older));
    }
}
