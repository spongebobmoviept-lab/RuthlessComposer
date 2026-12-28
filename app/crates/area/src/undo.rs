//! One undo history for the whole program: the user's changes and an AI's.
use crate::{AreaResult, Job, Ops, Value, log, ops::Task};
use c4_ctx::{Items, Known, Moves, Waiting};
use std::sync::Arc;

/// One op with its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Call { pub area: String, pub op: String, pub args: Value }
impl Call { pub fn new(area: &str, op: &str, args: Value) -> Call { Call { area: area.into(), op: op.into(), args } } }

/// The title of an undo step, in one form everywhere: a plain verb, the full name, and what it was and became.
/// `said("rename", "Fireplace", "", "Hearth")` is "rename Fireplace to Hearth";
/// `said("change", "Level of Cans", "40", "60")` is "change Level of Cans from 40 to 60";
/// `said("disconnect", "Hearth Relay", "Entry Keypad Button 2", "")` is "disconnect Hearth Relay from Entry Keypad Button 2".
pub fn said(verb: &str, thing: &str, from: &str, to: &str) -> String {
    let mut s = format!("{} {}", verb.trim(), thing.trim()).trim().to_string();
    for (word, t) in [("from", from.trim()), ("to", to.trim())] { if !t.is_empty() { s += &format!(" {word} {t}") } }
    s
}
/// One change that can be taken back.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// `"Rename Kitchen"`; shown as "Undo Rename Kitchen".
    pub title: String,
    /// Run in order to take it back. Empty: it cannot be taken back, see [`Step::mark`].
    pub back: Vec<Call>,
    /// Run in order to do it again.
    pub again: Vec<Call>,
}
impl Step {
    /// The mark of a change that cannot be taken back: "Run an action (cannot be undone: only the driver knows what it did)".
    /// It stands in the list so that Undo says so, and does not quietly take back the change before it.
    pub fn mark(title: &str, why: &str) -> Step { Step { title: c4_ctx::cannot(title, why), back: vec![], again: vec![] } }
    pub fn is_mark(&self) -> bool { self.back.is_empty() }
}
/// A change of the person that worked and that nothing takes back, as its answer said. See [`Undo::noted`].
pub(crate) struct Stays { pub title: String, pub why: String, pub call: Call, pub at: std::time::Instant }
/// A step in the history, and what is left of a try that stopped halfway.
struct Kept { step: Step, /** How the calls are taken back that ran before the one that failed. */ first: Vec<Option<Vec<Call>>>, /** All calls, when only the rest of them is still to do. */ whole: Option<Vec<Call>>, look: Look, at: std::time::Instant, /** Of a mark: the call it is about. */ of: Option<Call>, /** What of it cannot be taken back, and why. */ stays: Vec<String> }
/// What the things of a step were when it was done: checked again before it runs, so that a step made in one project
/// never does anything in another that was put on the same controller since.
enum Look { /** Still to be read. */ Owed, /** `late`: something else was changed meanwhile, so it is read again when that was taken back. `None`: it could not be read. */ Is { known: Option<Known>, late: bool } }
impl Kept {
    fn new(step: Step) -> Kept { { let look = if step.is_mark() { Look::Is { known: None, late: false } } else { Look::Owed }; Kept { step, first: vec![], whole: None, look, at: std::time::Instant::now(), of: None, stays: vec![] } } }
    fn see(&mut self, items: Option<&Items>, late: bool) {
        let calls = self.step.back.iter().chain(&self.step.again).map(|c| (c.area.as_str(), c.op.as_str(), &c.args));
        self.look = Look::Is { known: items.map(|i| Known::of(i, calls)), late: late || items.is_none() };
    }
}
type Project = Task<AreaResult<Arc<Items>>>;
/// A step that is about to run: the project is read first, to see that it still fits.
struct Checking { kept: Kept, undo: bool, now: Project }
struct Running { kept: Kept, undo: bool, now: Call, left: Vec<Call>, job: Job, /** What this step gave another number. */ moves: Moves, /** What the answers say did not come back. */ lost: Vec<String>, /** The page waits until all calls are through. */ _hold: crate::ops::Hold }

fn calls(l: &mut [Call]) -> Vec<(&str, &mut Value)> { l.iter_mut().map(|c| (c.op.as_str(), &mut c.args)).collect() }
impl Waiting for Kept {
    fn back(&mut self) -> Vec<(&str, &mut Value)> { calls(&mut self.step.back) }
    fn again(&mut self) -> Vec<(&str, &mut Value)> { calls(&mut self.step.again) }
}

/// An answer says how its op is taken back: `"undo": [{ area?, op, args }]`.
fn way_back(c: &Call, answer: &Value) -> Option<Vec<Call>> {
    let l: Vec<Call> = answer["undo"].as_array()?.iter().filter_map(|x| Some(Call::new(x["area"].as_str().unwrap_or(&c.area), x["op"].as_str()?, x["args"].clone()))).collect();
    (!l.is_empty()).then_some(l)
}

type Said = Result<String, String>;
#[derive(Default)]
struct FarIn { done: Vec<String>, undone: Vec<String>, marks: usize, busy: bool, asks: std::collections::VecDeque<(bool, bool, std::sync::mpsc::Sender<Said>)> }
/// The undo list for who is not on the drawing thread: an AI that joined the window reads it and asks for an undo, and
/// gets the words a person would see. Every clone is the same one.
#[derive(Clone, Default)]
pub struct Far(std::sync::Arc<std::sync::Mutex<FarIn>>);
impl Far {
    fn get(&self) -> std::sync::MutexGuard<'_, FarIn> { self.0.lock().unwrap_or_else(|e| e.into_inner()) }
    /// The titles, newest first: what Undo takes back, what Redo does again, and whether one is running now.
    pub fn titles(&self) -> (Vec<String>, Vec<String>, bool) { let f = self.get(); (f.done.clone(), f.undone.clone(), f.busy) }
    /// How many of the newest changes cannot be taken back.
    pub fn marks(&self) -> usize { self.get().marks }
    /// Ask for one undo (or redo). It starts in the next frame of the window, so wake the window after asking. `older`: the
    /// changes at the top that cannot be taken back are known, and the one before them is meant.
    pub fn ask(&self, undo: bool, older: bool) -> std::sync::mpsc::Receiver<Said> { let (tx, rx) = std::sync::mpsc::channel(); self.get().asks.push_back((undo, older, tx)); rx }
}

#[derive(Default)]
pub struct Undo { done: Vec<Kept>, undone: Vec<Kept>, /** To say on the screen: the last change cannot be undone. */ notice: Option<String>, running: Option<Running>, far: Far, pushed: u64, /** The last step ended because its thing is gone: nothing went wrong. */ gone: bool, asker: Option<std::sync::mpsc::Sender<Said>>,
    checking: Option<Checking>, /** Pressed while a step was running, in this order: `true` is Undo. */ pressed: std::collections::VecDeque<bool>, /** The project is read for the steps that were added, with how much was written until then. */ looking: Option<(Project, (u64, bool))>, /** Which project the list belongs to: `History::project`. */ project: Option<u64> }
impl Undo {
    pub fn push(&mut self, step: Step) {
        let mut kept = Kept::new(step);
        // What the page knows of its own change says more than the mark that the answer left.
        let old = self.done.len().saturating_sub(100);
        let mine = |k: &Kept| k.of.as_ref().is_some_and(|c| kept.step.again.contains(c));
        let stays: Vec<String> = self.done.drain(old..).collect::<Vec<_>>().into_iter().filter_map(|k| if mine(&k) { Some(k.step.title) } else { self.done.push(k); None }).collect();
        if !kept.step.is_mark() { kept.stays = stays }
        self.add(kept)
    }
    fn add(&mut self, kept: Kept) { self.pushed += 1; self.done.push(kept); self.undone.clear(); if self.done.len() > 500 { self.done.remove(0); } self.tell() }
    /// Changes that left no way back: each stands in the list as a mark, unless the page put a step for it there.
    fn noted(&mut self, ops: &Ops) {
        for m in ops.stays() {
            let title = c4_ctx::cannot(&m.title, &m.why);
            match self.done.iter_mut().rev().find(|k| k.at >= m.at && k.step.again.contains(&m.call)) {
                Some(k) => if !k.step.is_mark() { k.stays.push(title) },
                None => { let mut k = Kept::new(Step { title, back: vec![], again: vec![] }); k.of = Some(m.call); self.add(k) }
            }
        }
    }
    /// How many of the newest changes cannot be taken back.
    pub fn marks(&self) -> usize { self.done.iter().rev().take_while(|k| k.step.is_mark()).count() }
    /// Which steps cannot be taken back, newest first, as [`Undo::titles`].
    pub fn stay(&self) -> Vec<bool> { self.done.iter().rev().map(|k| k.step.is_mark()).collect() }
    /// What Undo would take back.
    pub fn next_undo(&self) -> Option<&str> { self.done.last().map(|s| s.step.title.as_str()) }
    pub fn next_redo(&self) -> Option<&str> { self.undone.last().map(|s| s.step.title.as_str()) }
    /// The step the menu names: the next one, or the one that is just on its way into that list. Redo names what is being undone.
    pub fn named(&self, undo: bool) -> Option<&str> {
        let on_its_way = self.running.as_ref().map(|r| (r.undo, &r.kept)).or(self.checking.as_ref().map(|c| (c.undo, &c.kept))).filter(|w| w.0 != undo);
        on_its_way.map(|w| w.1.step.title.as_str()).or(if undo { self.next_undo() } else { self.next_redo() })
    }
    /// How many changes were added so far: it grows by one with each, also when an old one falls off the list.
    pub fn pushed(&self) -> u64 { self.pushed }
    pub fn busy(&self) -> bool { self.running.is_some() || self.checking.is_some() }
    /// Whether Undo (or Redo) has something to do: a step in its list, or the one that is just on its way there.
    pub fn may(&self, undo: bool) -> bool {
        let on_its_way = self.running.as_ref().map(|r| r.undo).or(self.checking.as_ref().map(|c| c.undo)).is_some_and(|now| now != undo);
        on_its_way || !self.pressed.is_empty() || !(if undo { &self.done } else { &self.undone }).is_empty()
    }
    /// Every step, newest first: what Undo takes back one after the other, and what Redo does again.
    pub fn titles(&self) -> (Vec<&str>, Vec<&str>) { (self.done.iter().rev().map(|k| k.step.title.as_str()).collect(), self.undone.iter().rev().map(|k| k.step.title.as_str()).collect()) }
    /// The same list for another thread. See [`Far`].
    pub fn far(&self) -> Far { self.far.clone() }
    fn tell(&self) { let mut f = self.far.get(); let (d, u) = self.titles(); (f.done, f.undone, f.busy, f.marks) = (d.into_iter().map(str::to_string).collect(), u.into_iter().map(str::to_string).collect(), self.busy(), self.marks()) }
    /// Another project was opened: the old steps mean nothing there.
    pub fn clear(&mut self) {
        (self.done, self.undone, self.running, self.checking, self.looking) = (vec![], vec![], None, None, None);
        self.pressed.clear();
        if let Some(a) = self.asker.take() { let _ = a.send(Err("Another project was opened, so there is nothing to take back.".into())); }
        self.tell()
    }
    /// Whose undo it is: an AI's own (it asked from its thread), or the person's. The list of changes names it.
    fn who(&self) -> &'static str { if self.asker.is_some() { "ai" } else { "person" } }
    pub fn undo(&mut self, ops: &Ops) { self.take(ops, true) }
    pub fn redo(&mut self, ops: &Ops) { self.take(ops, false) }
    fn take(&mut self, ops: &Ops, undo: bool) {
        self.same_project(ops);
        self.noted(ops);
        // Over a slow connection a step takes a while: what is pressed meanwhile is done right after it.
        if self.busy() { if self.pressed.len() < 20 { self.pressed.push_back(undo) } return }
        let n = self.marks();
        if undo && n > 0 {
            // Never quietly the change before it, as if that was the last one: it is said, and asked for with the next Undo.
            let marks = self.done.split_off(self.done.len() - n);
            let titles: Vec<&str> = marks.iter().rev().map(|k| k.step.title.as_str()).collect();
            let below = self.done.last().map_or("There is nothing else to undo.".to_string(), |k| format!("Undo again takes back what was done before {}: {}.", if n == 1 { "it" } else { "them" }, k.step.title));
            self.notice = Some(match titles.as_slice() { [one] => format!("The last change stays: {one}. {below}"), all => format!("The last {n} changes stay: {}. {below}", all.join("; ")) });
            return self.tell()
        }
        if let Some(kept) = (if undo { &mut self.done } else { &mut self.undone }).pop() {
            let here = ops.only_here(if undo { &kept.step.back } else { &kept.step.again });
            match ops.project_now().filter(|_| !here) { Some(now) => self.checking = Some(Checking { kept, undo, now }), None => self.start(ops, kept, undo) }
        }
        self.tell()
    }
    /// The list goes when the project was replaced, whoever did it. What works on files of this computer stays.
    fn same_project(&mut self, ops: &Ops) {
        let Some(now) = ops.session().map(|c| c.undo().project()) else { return };
        if self.project.replace(now).is_some_and(|was| was != now) && !(self.done.is_empty() && self.undone.is_empty() && !self.busy()) {
            let here = |l: &mut Vec<Kept>| l.drain(..).filter(|k| !k.step.is_mark() && ops.only_here(&k.step.back) && ops.only_here(&k.step.again)).collect::<Vec<_>>();
            let (done, undone) = (here(&mut self.done), here(&mut self.undone));
            self.clear();
            (self.done, self.undone) = (done, undone);
            self.tell()
        }
    }
    /// Reads what the things of the new steps are, as soon as there is one.
    fn look(&mut self, ops: &Ops) {
        let Some(c) = ops.session() else { return };
        if let Some((t, was)) = &mut self.looking {
            let Some(r) = t.take() else { return };
            let sure = !was.1 && c.undo().writes() == *was;
            self.looking = None;
            for list in [&mut self.done, &mut self.undone] {
                let top = list.len();
                for (n, k) in list.iter_mut().enumerate().filter(|(_, k)| matches!(k.look, Look::Owed)) { k.see(r.as_deref().ok(), !sure || n + 1 < top) }
            }
        }
        if !self.busy() && self.done.iter().chain(&self.undone).any(|k| matches!(k.look, Look::Owed)) { let was = c.undo().writes(); self.looking = ops.project_known().map(|t| (t, was)) }
    }
    /// The project was read: the step runs, or it is said why not. Nothing was sent until here.
    fn check(&mut self, ops: &Ops) -> Option<Said> {
        let r = self.checking.as_mut()?.now.take()?;
        let Checking { kept, undo, .. } = self.checking.take()?;
        let why = match r {
            Err(e) => {
                let text = format!("Could not {} \"{}\", nothing was changed: the project could not be read to see if it still fits. {}", if undo { "undo" } else { "redo" }, kept.step.title, c4_ctx::in_words(&e.message));
                if undo { self.done.push(kept) } else { self.undone.push(kept) }
                text
            }
            Ok(now) => {
                let known = match &kept.look { Look::Is { known, .. } => known.clone(), Look::Owed => { let mut k = Kept::new(kept.step.clone()); k.see(Some(&now), false); match k.look { Look::Is { known, .. } => known, Look::Owed => None } } };
                match ops.session()?.undo().may_run(&kept.step.title, undo, known.as_ref(), &now) {
                    Ok(()) => { self.start(ops, kept, undo); return None }
                    Err(e) => { if e.code == "another_project" { (self.done, self.undone) = (vec![], vec![]); self.project = ops.session().map(|c| c.undo().project()) } e.message }
                }
            }
        };
        log::log().push(log::Entry::new(log::Level::Warn, log::Source::Ui, "undo", &why));
        Some(Err(why))
    }
    fn start(&mut self, ops: &Ops, kept: Kept, undo: bool) {
        let mut left = if undo { kept.step.back.clone() } else { kept.step.again.clone() };
        if left.is_empty() { return }
        let now = left.remove(0);
        let job = ops.run_step(&now.area, &now.op, now.args.clone(), self.who());
        self.running = Some(Running { kept, undo, now, left, job, moves: Moves::default(), lost: vec![], _hold: ops.hold() });
    }
    /// The steps that wait in the same list name what came back by its new number.
    fn follow(&mut self, moves: Moves, undo: bool) { moves.follow(if undo { &mut self.done } else { &mut self.undone }.iter_mut().rev(), undo) }
    /// What was asked from another thread starts here, one at a time.
    fn serve(&mut self, ops: &Ops) {
        let Some((undo, older, to)) = self.far.get().asks.pop_front() else { return };
        let n = self.marks();
        if undo && n > 0 {
            if !older { let _ = to.send(Err(format!("Nothing was changed. The last change cannot be undone: {}.", self.next_undo().unwrap_or_default()))); return }
            if n == self.done.len() { let _ = to.send(Err("Nothing was changed. No change in the list can be undone.".into())); return }
            self.done.truncate(self.done.len() - n);
        }
        if (if undo { &self.done } else { &self.undone }).is_empty() { let _ = to.send(Err(if undo { "There is nothing to undo." } else { "There is nothing to do again." }.into())); return }
        self.asker = Some(to);
        if undo { self.undo(ops) } else { self.redo(ops) }
        if !self.busy() && let Some(to) = self.asker.take() { let _ = to.send(Err("That step does not say how it is taken back.".into())); }
    }
    /// Once per frame: goes on with the step that runs, and says on the screen how it ended. What cannot be taken back any
    /// more because it was deleted since is a notice, not an error.
    pub fn show(&mut self, ops: &Ops, ctx: &egui::Context) -> Option<Said> {
        let said = self.poll(ops)?;
        match &said { Ok(t) => kit::toast::ok(ctx, t.clone()), Err(t) if self.gone => kit::toast::info(ctx, t.clone()), Err(t) => kit::toast::error(ctx, t.clone()) }
        Some(said)
    }
    /// Gives the text to show when a step is finished or failed.
    pub fn poll(&mut self, ops: &Ops) -> Option<Said> {
        self.same_project(ops);
        self.noted(ops);
        self.look(ops);
        if let Some(n) = self.notice.take() {
            self.gone = true;
            log::log().push(log::Entry::new(log::Level::Info, log::Source::Ui, "undo", &n));
            return Some(Err(n))
        }
        if !self.busy() && let Some(undo) = self.pressed.pop_front() { self.take(ops, undo); return None }
        if !self.busy() { self.serve(ops) }
        let said = self.check(ops).or_else(|| self.step(ops));
        // What was pressed after it counted on this step.
        if matches!(said, Some(Err(_))) { self.pressed.clear() }
        if let Some(r) = &said { if let Some(a) = self.asker.take() { let _ = a.send(r.clone()); } self.tell() }
        said
    }
    fn step(&mut self, ops: &Ops) -> Option<Said> {
        let who = self.who();
        self.gone = false;
        let r = self.running.as_mut()?;
        match r.job.take()? {
            Ok(v) => { r.lost.extend(v["not_back"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string))); r.moves.learn(&r.now.op, &r.now.args, &v); r.kept.first.push(way_back(&r.now, &v)) }
            Err(e) => {
                let Running { mut kept, undo, now, left, moves, .. } = self.running.take()?;
                self.follow(moves, undo);
                // What it is about is not there any more, so it never works again. Put back it would stand in the way of
                // every step below it for good.
                if e.code == "not_found" {
                    self.gone = true;
                    let part = if kept.first.is_empty() { "" } else { " A part of it was done." };
                    let text = format!("\"{}\" cannot be {} any more and was taken off the list: {}{part}", kept.step.title, if undo { "undone" } else { "done again" }, e.message);
                    log::log().push(log::Entry::new(log::Level::Warn, log::Source::Ui, "undo", &text));
                    return Some(Err(text));
                }
                let text = format!("Could not {} \"{}\": {}", if undo { "undo" } else { "redo" }, kept.step.title, e.message);
                // The change is still there, so it can still be undone (or done again): what ran before this call is done.
                let all = if undo { &mut kept.step.back } else { &mut kept.step.again };
                let was = std::mem::replace(all, std::iter::once(now).chain(left).collect());
                kept.whole.get_or_insert(was);
                kept.look = Look::Owed;
                if undo { self.done.push(kept) } else { self.undone.push(kept) }
                return Some(Err(text));
            }
        }
        if !r.left.is_empty() {
            r.now = r.left.remove(0);
            // What an earlier call of this step made again has another number now.
            let mut args = r.now.args.clone();
            r.moves.apply(&r.now.op, &mut args);
            r.job = ops.run_step(&r.now.area, &r.now.op, args, who);
            return None
        }
        let Running { kept: Kept { mut step, first, whole, stays, .. }, undo, mut moves, mut lost, .. } = self.running.take()?;
        if undo { lost.extend(stays.iter().cloned()) }
        if let Some(w) = whole { if undo { step.back = w } else { step.again = w } }
        // The answers know best how this is taken back: what was made a second time has another number than the first.
        let mut was = step.back.clone();
        for (op, args) in calls(&mut step.back).into_iter().chain(calls(&mut step.again)) { moves.apply(op, args) }
        if let Some(l) = first.into_iter().collect::<Option<Vec<_>>>() {
            let mut l: Vec<Call> = l.into_iter().rev().flatten().collect();
            if undo { step.again = l } else { moves.between(calls(&mut was), calls(&mut l)); step.back = l }
        }
        self.follow(moves, undo);
        // This is how the project was when the next one was made.
        if let Some(k) = (if undo { &mut self.done } else { &mut self.undone }).last_mut().filter(|k| matches!(k.look, Look::Is { late: true, .. })) { k.look = Look::Owed }
        let mut text = format!("{}: {}", if undo { "Undone" } else { "Done again" }, step.title);
        if undo && !lost.is_empty() { text += &format!("\nNot brought back: {}", lost.join("; ")) }
        log::log().push(log::Entry::new(log::Level::Info, log::Source::Ui, "undo", &text));
        // What cannot be done again is not offered.
        let mut kept = Kept::new(step);
        kept.stays = stays;
        if !undo { self.done.push(kept) } else if !kept.step.again.is_empty() { self.undone.push(kept) }
        Some(Ok(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AreaError, json, record::Recording};
    use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

    fn run(u: &mut Undo, ops: &Ops, undo: bool) -> Result<String, String> {
        if undo { u.undo(ops) } else { u.redo(ops) }
        for _ in 0..50 { if let Some(r) = u.poll(ops) { return r } }
        panic!("it does not end")
    }
    fn call(op: &str, id: i64) -> Call { Call::new("agents", op, json!({ "id": id })) }
    fn asked(ops: &Ops) -> Vec<(String, i64)> { ops.asked().into_iter().map(|(_, op, a)| (op, a["id"].as_i64().unwrap_or(0))).collect() }

    #[test]
    fn a_step_says_what_it_takes_back_with_both_ends() {
        assert_eq!(said("rename", "Fireplace", "", "Hearth"), "rename Fireplace to Hearth");
        assert_eq!(said("change", "Level of Cans", "40", "60"), "change Level of Cans from 40 to 60");
        assert_eq!(said("disconnect", "Hearth Relay", "Entry Keypad Button 2", ""), "disconnect Hearth Relay from Entry Keypad Button 2");
        assert_eq!(said("delete", "Office TV", "", ""), "delete Office TV");
    }
    #[test]
    fn what_is_added_again_has_a_new_number() {
        // As on a controller: every time it is added it gets the next number.
        let next = AtomicI64::new(205);
        let ops = Ops::recorded(Recording::default()
            .on("agents", "agent_add", move |_| { let id = next.fetch_add(1, Relaxed); Ok(json!({ "id": id, "undo": [{ "op": "agent_remove", "args": { "id": id } }] })) })
            .on("agents", "agent_remove", |a| Ok(json!({ "removed": a["id"] }))));
        let mut u = Undo::default();
        u.push(Step { title: "Lamp added".into(), back: vec![call("agent_remove", 201)], again: vec![call("agent_add", 0)] });
        for _ in 0..2 { for undo in [true, false] { run(&mut u, &ops, undo).unwrap(); } }
        run(&mut u, &ops, true).unwrap();
        let l = |op: &str, id: i64| (op.to_string(), id);
        assert_eq!(asked(&ops), [l("agent_remove", 201), l("agent_add", 0), l("agent_remove", 205), l("agent_add", 0), l("agent_remove", 206)]);
    }
    #[test]
    fn another_thread_reads_the_list_and_asks_for_an_undo() {
        let ops = Ops::recorded(Recording::default().on("agents", "take", |a| Ok(json!({ "undo": [{ "op": "put", "args": a }] }))).on("agents", "put", |a| Ok(json!({ "undo": [{ "op": "take", "args": a }] }))));
        let mut u = Undo::default();
        let far = u.far();
        u.push(Step { title: "Lamp added".into(), back: vec![call("take", 1)], again: vec![call("put", 1)] });
        u.push(Step { title: "Shade added".into(), back: vec![call("take", 2)], again: vec![call("put", 2)] });
        assert_eq!(far.titles(), (vec!["Shade added".to_string(), "Lamp added".to_string()], vec![], false));
        let (first, second, third) = (far.ask(true, false), far.ask(false, false), far.ask(false, false));
        for _ in 0..20 { u.poll(&ops); }
        assert_eq!(first.try_recv().unwrap(), Ok("Undone: Shade added".to_string()));
        assert_eq!(second.try_recv().unwrap(), Ok("Done again: Shade added".to_string()));
        assert_eq!(third.try_recv().unwrap(), Err("There is nothing to do again.".to_string()));
        assert_eq!(asked(&ops), [("take".to_string(), 2), ("put".to_string(), 2)]);
        // Another project: the list is empty for everybody, and it is still the same list.
        u.clear();
        assert_eq!(far.titles(), (vec![], vec![], false));
        u.push(Step { title: "Den renamed".into(), back: vec![call("take", 3)], again: vec![] });
        assert_eq!(far.titles().0, ["Den renamed"]);
    }
    #[test]
    fn what_is_pressed_while_a_step_runs_is_done_after_it() {
        let ops = Ops::recorded(Recording::default().on("agents", "take", |a| if a["id"] == 1 { Err(AreaError::new(502, "off", "No answer.")) } else { Ok(json!({ "undo": [{ "op": "put", "args": a }] })) })
            .on("agents", "put", |a| Ok(json!({ "undo": [{ "op": "take", "args": a }] }))));
        let mut u = Undo::default();
        for n in 1..=3 { u.push(Step { title: format!("Lamp {n} added"), back: vec![call("take", n)], again: vec![call("put", n)] }) }
        let run = |u: &mut Undo| (0..40).filter_map(|_| u.poll(&ops)).map(|s| s.unwrap_or_else(|e| e)).collect::<Vec<_>>();
        u.undo(&ops); u.redo(&ops); u.undo(&ops); u.undo(&ops);
        assert_eq!(run(&mut u), ["Undone: Lamp 3 added", "Done again: Lamp 3 added", "Undone: Lamp 3 added", "Undone: Lamp 2 added"]);
        // After one that failed the rest is not done: it counted on that step.
        u.undo(&ops); u.redo(&ops);
        assert_eq!(run(&mut u), ["Could not undo \"Lamp 1 added\": No answer."]);
        assert_eq!(u.titles().1.len(), 2);
    }
    #[test]
    fn a_step_about_something_that_is_gone_does_not_block_the_ones_below() {
        let ops = Ops::recorded(Recording::default().on("agents", "take", |a| if a["id"] == 2 { Err(AreaError::not_found("There is no timer 2.")) } else { Ok(json!({ "undo": [{ "op": "put", "args": a }] })) }));
        let mut u = Undo::default();
        u.push(Step { title: "Lamp added".into(), back: vec![call("take", 1)], again: vec![call("put", 1)] });
        u.push(Step { title: "Timer added".into(), back: vec![call("take", 2)], again: vec![call("put", 2)] });
        assert_eq!(run(&mut u, &ops, true), Err("\"Timer added\" cannot be undone any more and was taken off the list: There is no timer 2.".into()));
        assert!(u.gone, "shown as a notice");
        assert_eq!((u.next_undo(), u.next_redo(), u.far().titles().0), (Some("Lamp added"), None, vec!["Lamp added".to_string()]));
        assert_eq!(run(&mut u, &ops, true), Ok("Undone: Lamp added".into()));
        // Halfway through, it says that a part was done.
        u.push(Step { title: "Both".into(), back: vec![call("take", 1), call("take", 2)], again: vec![] });
        assert_eq!(run(&mut u, &ops, true), Err("\"Both\" cannot be undone any more and was taken off the list: There is no timer 2. A part of it was done.".into()));
        assert_eq!(u.next_undo(), None);
    }
    #[test]
    fn a_change_that_cannot_be_undone_is_said_before_the_one_below_it_goes() {
        let ops = Ops::recorded(Recording::default().on("agents", "take", |a| Ok(json!({ "undo": [{ "op": "put", "args": a }] })))
            .on("system", "run_lua", |_| Ok(json!({ "no_undo": "nobody knows what it did" }))).on("system", "look", |_| Ok(json!({ "undo": [] }))));
        let mut u = Undo::default();
        let far = u.far();
        u.push(Step { title: "Lamp added".into(), back: vec![call("take", 1)], again: vec![call("put", 1)] });
        // The answer says it, the page does nothing about it. One that changed nothing leaves nothing.
        let lua = |u: &mut Undo, n: i64| { ops.run("system", "look", json!({})); ops.run("system", "run_lua", json!({ "name": "Shade", "id": n })); u.poll(&ops) };
        lua(&mut u, 1);
        let mark = "Change \"Shade\" (cannot be undone: nobody knows what it did)";
        assert_eq!((u.titles().0, u.marks()), (vec![mark, "Lamp added"], 1));
        let first = far.ask(true, false);
        for _ in 0..5 { u.poll(&ops); }
        assert_eq!(first.try_recv().unwrap(), Err(format!("Nothing was changed. The last change cannot be undone: {mark}.")));
        assert_eq!(run(&mut u, &ops, true), Err(format!("The last change stays: {mark}. Undo again takes back what was done before it: Lamp added.")));
        assert!(u.gone && ops.asked().iter().all(|a| a.1 != "take"), "a notice, and nothing was sent");
        assert_eq!(run(&mut u, &ops, true), Ok("Undone: Lamp added".into()));
        // An AI that was told goes behind it at once.
        run(&mut u, &ops, false).unwrap_err();
        u.push(Step { title: "Lamp added".into(), back: vec![call("take", 1)], again: vec![call("put", 1)] });
        lua(&mut u, 2);
        let again = far.ask(true, true);
        for _ in 0..5 { u.poll(&ops); }
        assert_eq!(again.try_recv().unwrap(), Ok("Undone: Lamp added".to_string()));
        // A page that has a way back of its own: one step, which says what of it stays.
        lua(&mut u, 3);
        u.push(Step { title: "Two things".into(), back: vec![call("take", 1)], again: vec![call("put", 1), Call::new("system", "run_lua", json!({ "name": "Shade", "id": 3 }))] });
        assert_eq!(u.titles().0, ["Two things"]);
        assert_eq!(run(&mut u, &ops, true), Ok(format!("Undone: Two things\nNot brought back: {mark}")));
    }
    #[test]
    fn redo_names_the_step_that_is_being_undone() {
        let ops = Ops::recorded(Recording::default().on("agents", "take", |_| Ok(json!({}))));
        let mut u = Undo::default();
        for n in ["One", "Two"] { u.push(Step { title: n.into(), back: vec![call("take", 1)], again: vec![call("put", 1)] }) }
        u.undo(&ops);
        assert_eq!((u.busy(), u.named(true), u.named(false)), (true, Some("One"), Some("Two")));
        while u.busy() { u.poll(&ops); }
        assert_eq!((u.named(true), u.named(false)), (Some("One"), Some("Two")));
    }
    #[test]
    fn a_step_that_stops_halfway_goes_on_from_there() {
        let broken = std::sync::Arc::new(AtomicI64::new(1));
        let b = broken.clone();
        let back = |a: &Value| Ok(json!({ "undo": [{ "op": "put", "args": a }] }));
        let ops = Ops::recorded(Recording::default().on("agents", "put", back)
            .on("agents", "take", move |a| if a["id"] == 2 && b.swap(0, Relaxed) == 1 { Err(AreaError::new(500, "internal", "No answer.")) } else { back(a) }));
        let mut u = Undo::default();
        u.push(Step { title: "Three".into(), back: vec![call("take", 1), call("take", 2), call("take", 3)], again: vec![call("three", 0)] });
        assert_eq!(run(&mut u, &ops, true), Err("Could not undo \"Three\": No answer.".into()));
        assert_eq!((u.next_undo(), u.next_redo()), (Some("Three"), None));
        run(&mut u, &ops, true).unwrap();
        // All three come back, the last one first.
        run(&mut u, &ops, false).unwrap();
        let l = |op: &str, id: i64| (op.to_string(), id);
        assert_eq!(asked(&ops), [l("take", 1), l("take", 2), l("take", 2), l("take", 3), l("put", 3), l("put", 2), l("put", 1)]);
    }
    /// Scene 4 comes back as 7: what was done to it before is taken back on 7, and done again on 7.
    #[test]
    fn a_scene_that_came_back_is_found_by_the_steps_below() {
        let next = AtomicI64::new(7);
        let ops = Ops::recorded(Recording::default()
            .on("agents", "entry_back", move |a| { let id = next.fetch_add(1, Relaxed); Ok(json!({ "renumbered": [{ "family": "scene", "was": a["was"], "is": id }], "undo": [{ "op": "scene_delete", "args": { "scene_id": id } }] })) })
            .on("agents", "scene_delete", |a| Ok(json!({ "undo": [{ "op": "entry_back", "args": { "family": "scene", "was": a["scene_id"] } }] })))
            .on("agents", "scene_rename", |a| Ok(json!({ "undo": [{ "op": "scene_rename", "args": a }] }))));
        let mut u = Undo::default();
        let c = |op: &str, args: Value| Call::new("agents", op, args);
        u.push(Step { title: "Renamed".into(), back: vec![c("scene_rename", json!({ "scene_id": 4 }))], again: vec![c("scene_rename", json!({ "scene_id": 4 }))] });
        u.push(Step { title: "Deleted".into(), back: vec![c("entry_back", json!({ "family": "scene", "was": 4 }))], again: vec![c("scene_delete", json!({ "scene_id": 4 }))] });
        for undo in [true, true, false, false, true, true] { run(&mut u, &ops, undo).unwrap(); }
        let asked: Vec<(String, i64)> = ops.asked().into_iter().map(|(_, op, a)| (op, a["scene_id"].as_i64().or(a["was"].as_i64()).unwrap())).collect();
        let l = |op: &str, id: i64| (op.to_string(), id);
        assert_eq!(asked, [l("entry_back", 4), l("scene_rename", 7), l("scene_rename", 7), l("scene_delete", 7), l("entry_back", 7), l("scene_rename", 8)]);
    }
}
