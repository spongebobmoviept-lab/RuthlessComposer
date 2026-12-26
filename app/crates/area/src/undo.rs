//! One undo history for the whole program: the user's changes and an AI's.
use crate::{Job, Ops, Value, log};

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
    /// Run in order to take it back.
    pub back: Vec<Call>,
    /// Run in order to do it again.
    pub again: Vec<Call>,
}
/// A step in the history, and what is left of a try that stopped halfway.
struct Kept { step: Step, /** How the calls are taken back that ran before the one that failed. */ first: Vec<Option<Vec<Call>>>, /** All calls, when only the rest of them is still to do. */ whole: Option<Vec<Call>> }
struct Running { kept: Kept, undo: bool, now: Call, left: Vec<Call>, job: Job }

/// An answer says how its op is taken back: `"undo": [{ area?, op, args }]`.
fn way_back(c: &Call, answer: &Value) -> Option<Vec<Call>> {
    let l: Vec<Call> = answer["undo"].as_array()?.iter().filter_map(|x| Some(Call::new(x["area"].as_str().unwrap_or(&c.area), x["op"].as_str()?, x["args"].clone()))).collect();
    (!l.is_empty()).then_some(l)
}

type Said = Result<String, String>;
#[derive(Default)]
struct FarIn { done: Vec<String>, undone: Vec<String>, busy: bool, asks: std::collections::VecDeque<(bool, std::sync::mpsc::Sender<Said>)> }
/// The undo list for who is not on the drawing thread: an AI that joined the window reads it and asks for an undo, and
/// gets the words a person would see. Every clone is the same one.
#[derive(Clone, Default)]
pub struct Far(std::sync::Arc<std::sync::Mutex<FarIn>>);
impl Far {
    fn get(&self) -> std::sync::MutexGuard<'_, FarIn> { self.0.lock().unwrap_or_else(|e| e.into_inner()) }
    /// The titles, newest first: what Undo takes back, what Redo does again, and whether one is running now.
    pub fn titles(&self) -> (Vec<String>, Vec<String>, bool) { let f = self.get(); (f.done.clone(), f.undone.clone(), f.busy) }
    /// Ask for one undo (or redo). It starts in the next frame of the window, so wake the window after asking.
    pub fn ask(&self, undo: bool) -> std::sync::mpsc::Receiver<Said> { let (tx, rx) = std::sync::mpsc::channel(); self.get().asks.push_back((undo, tx)); rx }
}

#[derive(Default)]
pub struct Undo { done: Vec<Kept>, undone: Vec<Kept>, running: Option<Running>, far: Far, pushed: u64, /** The last step ended because its thing is gone: nothing went wrong. */ gone: bool, asker: Option<std::sync::mpsc::Sender<Said>> }
impl Undo {
    pub fn push(&mut self, step: Step) { self.pushed += 1; self.done.push(Kept { step, first: vec![], whole: None }); self.undone.clear(); if self.done.len() > 500 { self.done.remove(0); } self.tell() }
    /// What Undo would take back.
    pub fn next_undo(&self) -> Option<&str> { self.done.last().map(|s| s.step.title.as_str()) }
    pub fn next_redo(&self) -> Option<&str> { self.undone.last().map(|s| s.step.title.as_str()) }
    /// How many changes were added so far: it grows by one with each, also when an old one falls off the list.
    pub fn pushed(&self) -> u64 { self.pushed }
    pub fn busy(&self) -> bool { self.running.is_some() }
    /// Every step, newest first: what Undo takes back one after the other, and what Redo does again.
    pub fn titles(&self) -> (Vec<&str>, Vec<&str>) { (self.done.iter().rev().map(|k| k.step.title.as_str()).collect(), self.undone.iter().rev().map(|k| k.step.title.as_str()).collect()) }
    /// The same list for another thread. See [`Far`].
    pub fn far(&self) -> Far { self.far.clone() }
    fn tell(&self) { let mut f = self.far.get(); let (d, u) = self.titles(); (f.done, f.undone, f.busy) = (d.into_iter().map(str::to_string).collect(), u.into_iter().map(str::to_string).collect(), self.running.is_some()) }
    /// Another project was opened: the old steps mean nothing there.
    pub fn clear(&mut self) {
        (self.done, self.undone, self.running) = (vec![], vec![], None);
        if let Some(a) = self.asker.take() { let _ = a.send(Err("Another project was opened, so there is nothing to take back.".into())); }
        self.tell()
    }
    /// Whose undo it is: an AI's own (it asked from its thread), or the person's. The list of changes names it.
    fn who(&self) -> &'static str { if self.asker.is_some() { "ai" } else { "person" } }
    pub fn undo(&mut self, ops: &Ops) { if self.running.is_none() && let Some(s) = self.done.pop() { self.start(ops, s, true) } self.tell() }
    pub fn redo(&mut self, ops: &Ops) { if self.running.is_none() && let Some(s) = self.undone.pop() { self.start(ops, s, false) } self.tell() }
    fn start(&mut self, ops: &Ops, kept: Kept, undo: bool) {
        let mut left = if undo { kept.step.back.clone() } else { kept.step.again.clone() };
        if left.is_empty() { return }
        let now = left.remove(0);
        let job = ops.run_step(&now.area, &now.op, now.args.clone(), self.who());
        self.running = Some(Running { kept, undo, now, left, job });
    }
    /// What was asked from another thread starts here, one at a time.
    fn serve(&mut self, ops: &Ops) {
        let Some((undo, to)) = self.far.get().asks.pop_front() else { return };
        if (if undo { &self.done } else { &self.undone }).is_empty() { let _ = to.send(Err(if undo { "There is nothing to undo." } else { "There is nothing to do again." }.into())); return }
        self.asker = Some(to);
        if undo { self.undo(ops) } else { self.redo(ops) }
        if self.running.is_none() && let Some(to) = self.asker.take() { let _ = to.send(Err("That step does not say how it is taken back.".into())); }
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
        if self.running.is_none() { self.serve(ops) }
        let said = self.step(ops);
        if let Some(r) = &said { if let Some(a) = self.asker.take() { let _ = a.send(r.clone()); } self.tell() }
        said
    }
    fn step(&mut self, ops: &Ops) -> Option<Said> {
        let who = self.who();
        self.gone = false;
        let r = self.running.as_mut()?;
        match r.job.take()? {
            Ok(v) => r.kept.first.push(way_back(&r.now, &v)),
            Err(e) => {
                let Running { mut kept, undo, now, left, .. } = self.running.take()?;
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
                if undo { self.done.push(kept) } else { self.undone.push(kept) }
                return Some(Err(text));
            }
        }
        if !r.left.is_empty() { r.now = r.left.remove(0); r.job = ops.run_step(&r.now.area, &r.now.op, r.now.args.clone(), who); return None }
        let Running { kept: Kept { mut step, first, whole }, undo, .. } = self.running.take()?;
        if let Some(w) = whole { if undo { step.back = w } else { step.again = w } }
        // The answers know best how this is taken back: what was made a second time has another number than the first.
        if let Some(l) = first.into_iter().collect::<Option<Vec<_>>>() { let l = l.into_iter().rev().flatten().collect(); if undo { step.again = l } else { step.back = l } }
        let text = format!("{}: {}", if undo { "Undone" } else { "Done again" }, step.title);
        log::log().push(log::Entry::new(log::Level::Info, log::Source::Ui, "undo", &text));
        // What cannot be done again is not offered.
        let kept = Kept { step, first: vec![], whole: None };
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
        let (first, second, third) = (far.ask(true), far.ask(false), far.ask(false));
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
}
