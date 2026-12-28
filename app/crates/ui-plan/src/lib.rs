//! Plan: from a proposal or an idea to a whole house, and onto the controller.
//!
//! A plan is a file on this computer (`c4-area-plan`). An AI writes it, a person looks through it here, and
//! it becomes a Control4 project in one go. Nothing here needs a controller until the very last step.
//!
//! * `start.rs`: a new one: a proposal, somebody's own words, or what an AI answered.
//! * `write.rs`: the AI on this computer that writes it, or changes it when it is asked to.
//! * `blueprint.rs`: the floor plans, with every device where it goes.
//! * `rack.rs`: what stands where in the rack, for those who draw it.
//! * `house.rs`, `words.rs`: the house room by room, what happens in it.
//! * `connections.rs`: what is joined to what, as a list (`list.rs`) and as a map where lines are pulled (`lines.rs`).
//!   Both make the same changes, and those are in `wires.rs`.
//! * `sides.rs`: the plan and the house that is connected, side by side; each difference goes either way.
//! * `place.rs`: where the house is, beside what the project and OvrC say.
//! * `real.rs`: what really is in the house: what answers there, and what is plugged in where.
//! * `about.rs`: what each tab is for, in the program itself.
//! * `points.rs`: what is still open, and choosing a driver.
//! * `send.rs`: onto the controller.
//!
//! The plans are read again whenever their folder changes, so what an AI keeps while it works shows up by itself.
pub mod blueprint;
pub mod connections;
pub mod data;
mod about;
pub mod add;
mod grid;
pub mod hand;
mod house;
pub mod keys;
pub mod levels;
mod lines;
mod list;
mod loaded;
mod names;
mod papers;
mod place;
mod points;
pub mod rack;
pub mod real;
mod send;
pub mod shelf;
mod sides;
mod source;
mod start;
pub mod wires;
pub mod ports;
pub mod net;
mod words;
mod write;

use area::{Area, Call, Command, Cx, Jobs, Module, Msg, Value, json, op_set};
use data::{Look, Opened, Plans, Row, many, said};
use egui::{Key, Modifiers, Ui};
use kit::tree::Node;
use kit::{Ask, Files, Icon, Size, Tree, code, controls, menu, pane, split, states, tabs};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub use c4_area_plan::tools;
pub fn module() -> Module { Module::new().area(Plan::default()).ops(op_set!(c4_area_plan)) }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab { #[default] House, /** The plan and the house on the controller. */ Sides, Blueprints, Racks, Wires, Scenes, Keypads, Scripts, Points, Papers, Source, Text }

/// Something of a device that can be changed here.
pub enum Field { Driver, Address, Watts, Maker, Model, Setting(String) }
/// What a part of the page wants done.
pub enum Act {
    /// Choose a driver for these devices ("Kitchen/Cans").
    Choose(Vec<String>),
    /// Fetch these driver files into the library.
    Fetch(Vec<String>),
    /// Copy Control4's own driver files from the controller into the library.
    Parts(Vec<String>),
    /// Open the window that connects to a controller.
    Connect,
    Driver(Vec<String>, String),
    Set(String, Field, String),
    Guides(data::Device),
    Device(String),
    /// Where this device is on the drawing.
    Place(String),
    /// Where it stands in the rack.
    Rack(String),
    Go(Tab),
    /// Something new goes into the plan.
    New(Vec<add::New>),
    /// Search a driver for something new in this room.
    Find(String),
    /// The card for something new in this room, with the driver that was found: its file and its name.
    Card(String, Option<(String, String)>),
    /// Another name or another room for something of the house, or it goes: all that speaks of it follows.
    Names(c4_area_plan::names::Do),
    /// Ask for the name of a copy of this room.
    CopyRoom(String),
    /// The connections of this device.
    Ends(String),
    /// This port or outlet in the view "Ports and Outlets": the device, and "Port 5". Empty: the device itself.
    Port(String, String),
    /// A part that is only drawn in a rack gets its ports or outlets: which rack, and which piece.
    Ports(usize, rack::At),
    /// The next thing an empty house needs.
    Next,
    /// Show the script with this line, and take the line away.
    Line(data::Lost),
    Unline(data::Lost),
    /// This note of the writer is dealt with.
    Noted(String),
    /// Ask the AI for a change that begins with these words.
    Ai(String),
    /// Where the house is.
    Where,
    /// Another page, or a command of it.
    Open(Vec<Msg>),
    /// Save only this plan's blueprint and extras up to the connected system (additive; no house write).
    SaveExtras(String),
}
pub(crate) enum Todo {
    /// A plan came in: open it.
    New,
    /// It is written: the name, what was done, the plan before (none: there was none), the plan now.
    Keep(String, String, Option<Value>, Value),
    Remove(String), Rename(String, String), Save, Fetch(String), Brief, Read(String),
    /// Control4's own driver files come from the controller.
    Parts,
    /// A drawing for this plan.
    Drawing(String),
    /// The example is copied, and this is what the AI does with the copy: the words and the files.
    Copied(String, String, Vec<String>),
    /// A plan is made from the house that is connected.
    House,
    /// The drawings, racks and labels the system carries, or rooms and devices of the project, come into this plan.
    Take(Call),
    /// A proposal is put beside the plan.
    Source,
    /// This plan's blueprint and extras are sent up to the connected system.
    PushExtras(String),
}
/// What the blue button does.
enum Next { Loading, Connect, /** The controller holds this very house: only what differs goes there. */ Sides, /** Drivers are on their way. */ Coming, Get(Vec<String>), Choose(Vec<Vec<String>>), Fix(usize), /** No room yet, or no device: what is missing. */ Empty(&'static str), Load }
/// The button "Undo" on a message.
const UNDO: &str = "plan.undo";
/// The setting that puts the lines on what a tab is for away.
const HINTS: &str = "plan.hints";
const EMPTY: &str = "This house is still empty. Add a room first";
const FIX: &str = "Fix what is under To do first";
enum About { /** A house without a room. */ Empty, /** A copy of this room. */ Room(String), /** Another plan, though the text of this one was changed and not saved. */ Leave(Option<String>), Remove(String), /** The drawings, racks and labels of the system replace those of this plan. */ Extras(String), Rename(String), Copy(String) }

/// Notices that a plan was written, by whoever: its folder changes then.
#[derive(Default)]
struct Watch { last: Option<Instant>, was: Option<Option<SystemTime>> }
impl Watch {
    fn look(&mut self, ctx: &egui::Context, folder: &str) -> bool {
        if folder.is_empty() { return false }
        ctx.request_repaint_after(Duration::from_millis(1000));
        if self.last.is_some_and(|t| t.elapsed() < Duration::from_millis(900)) { return false }
        self.last = Some(Instant::now());
        // What is known beside the plans has folders of its own.
        let now = ["", "loaded", "from"].iter().filter_map(|d| std::fs::metadata(Path::new(folder).join(d)).and_then(|m| m.modified()).ok()).max();
        self.was.replace(now).is_some_and(|w| w != now)
    }
}

/// The text of a plan while somebody changes it.
#[derive(Default)]
struct Text { of: String, kept: String, now: String, wrong: Option<String> }

#[derive(Default)]
pub struct Plan {
    list: Tree,
    /// The plan that is open. None: the page for a new one.
    open: Option<String>,
    tab: Tab,
    house: house::House,
    wires: connections::Connections,
    sheets: blueprint::Blueprints,
    racks: rack::Racks,
    /// The sets of Control4's own files that were asked of a controller already.
    asked: std::collections::HashSet<String>,
    pads: keys::Pads,
    /// The scene or the script that is changed at the right.
    hand: hand::Hand,
    /// The script to bring into view on the tab Programming.
    seek: Option<String>,
    /// The level or the time that is being changed.
    edit: levels::Edit,
    papers: papers::Papers,
    /// What was written last, until it is read back: the next change builds on it.
    wrote: Option<(String, Value)>,
    /// Written one after another, so that the last one stays.
    later: VecDeque<(String, String, Option<Value>, Value)>,
    /// How many times a plan was written from here.
    writes: u64,
    /// What to tell when a change is written: its name for Undo, and the words.
    tell: Vec<(String, String)>,
    /// The deletion whose message has a button "Undo".
    gone: Option<String>,
    choose: points::Choose,
    text: Text,
    /// The tab the plan file was opened from.
    text_from: Tab,
    /// The example, as long as it is only shipped with the program, and the name its copy gets.
    example: Option<(String, String)>,
    /// The first change of the example is on its way to this copy.
    copying: Option<String>,
    /// The rack was the drawing that was looked at last.
    rack_last: bool,
    /// Driver files that could not be fetched: another one has to be chosen.
    refused: std::collections::HashSet<String>,
    start: start::Start,
    send: send::Send,
    compare: send::Compare,
    source: source::Source,
    sides: sides::Sides,
    place: place::Where,
    real: real::Real,
    writer: write::Writer,
    /// "What do you want it to do?" on the tabs Scenes and Programming.
    wish: kit::AskBox,
    jobs: Jobs<Todo>,
    ask: Option<Ask<About>>,
    save: Option<Files<String>>,
    watch: Watch,
    /// A driver that was chosen and has to be fetched first: what to do when it is here.
    then: Vec<(String, Act)>,
    /// The plan of the last time was opened again.
    started: bool,
    find: bool,
}

/// The tabs by the names they are found under.
const TABS: [(&str, &str, Icon, Tab); 7] = [
    ("plan.tab.house", "Plan: House", Icon::Building, Tab::House), ("plan.tab.sides", "Plan: Plan and house side by side", Icon::AreaConnections, Tab::Sides), ("plan.tab.blueprints", "Plan: Blueprints", Icon::AreaPlan, Tab::Blueprints), ("plan.tab.connections", "Plan: Connections", Icon::AreaConnections, Tab::Wires),
    ("plan.tab.scenes", "Plan: Scenes", Icon::Scene, Tab::Scenes), ("plan.tab.keypads", "Plan: Keypads", Icon::Keypad, Tab::Keypads), ("plan.tab.programming", "Plan: Programming", Icon::AreaProgramming, Tab::Scripts),
];
/// The row of the plan that is being written.
const WRITTEN: i64 = -7;
fn row_id(name: &str) -> i64 { kit::tree::key(&name) }

impl Plan {
    fn go(&mut self, name: Option<String>, cx: &mut Cx) {
        if self.open == name && name.is_some() { return }
        // Words that somebody typed into the plan file are not dropped without a question.
        if self.text.now != self.text.kept && self.open.as_ref() == Some(&self.text.of) {
            self.list.select(row_id(&self.text.of));
            self.ask = Some(Ask::danger("The plan file has changes that are not saved", format!("They are lost when you leave {}.", self.text.of), "Discard changes", About::Leave(name)));
            return;
        }
        match &name { Some(n) => self.list.select(row_id(n)), None => self.list.selected.clear() }
        cx.settings.set("plan.open", name.clone().unwrap_or_default());
        self.open = name;
        (self.tab, self.text_from, self.rack_last) = Default::default();
        self.house = Default::default();
        self.wires.forget();
        self.sheets.forget();
        self.racks.forget();
        self.pads = Default::default();
        self.hand = Default::default();
        self.edit = Default::default();
        self.source = Default::default();
    }

    /// Write the plan with something changed in it.
    fn keep(&mut self, cx: &mut Cx, name: &str, what: String, change: impl FnOnce(&mut Value) -> bool) {
        let name = &self.goes(name);
        // Two changes in one second: the second one builds on the first, which is not read back yet.
        let old = match &self.wrote {
            Some((n, p)) if n == name => p.clone(),
            _ => match cx.ops.read::<Opened>("plan", "open", json!({ "name": name })).value { Some(o) => o.plan.clone(), None => return cx.ok("One moment, the plan is still being read") },
        };
        let mut new = old.clone();
        if change(&mut new) && new != old { self.write(cx, name, what, Some(old), new) }
    }
    /// Where a change of this plan goes: the first one of the example makes a copy, and that is the plan from then on.
    fn goes(&self, name: &str) -> String { match &self.copying { Some(to) if self.example.as_ref().is_some_and(|e| e.0 == name) => to.clone(), _ => name.into() } }
    /// "My example house", and the plan under that name.
    fn copy_of(&self, p: &Value) -> (String, Value) {
        let to = self.example.as_ref().map_or(String::new(), |e| e.1.clone());
        let mut p = p.clone();
        p["house"] = json!(to);
        (to, p)
    }
    /// The page shows the copy from now on, where it stood in the example.
    fn moved(&mut self, to: &str, cx: &mut Cx) {
        self.list.select(row_id(to));
        cx.settings.set("plan.open", json!(to));
        self.open = Some(to.into());
        if self.text.now == self.text.kept { self.text = Text::default() } else { self.text.of = to.into() }
        cx.ok(format!("The example stays as it is. Your change is in \"{to}\"."));
    }
    fn write(&mut self, cx: &mut Cx, name: &str, what: String, old: Option<Value>, new: Value) {
        if self.copying.is_none() && self.example.as_ref().is_some_and(|e| e.0 == name) {
            let (to, new) = self.copy_of(&new);
            let old = old.map(|o| self.copy_of(&o).1);
            self.copying = Some(to.clone());
            return self.write(cx, &to, what, old, new);
        }
        let name = &self.goes(name);
        self.writes += 1;
        self.wrote = Some((name.into(), new.clone()));
        self.later.push_back((name.into(), what, old, new));
        self.next(cx);
    }
    fn next(&mut self, cx: &mut Cx) {
        if self.jobs.running(|t| matches!(t, Todo::Keep(..))) { return }
        if let Some((name, what, old, new)) = self.later.pop_front() {
            let job = cx.run("plan", "keep", json!({ "name": name, "plan": new }));
            self.jobs.start(Todo::Keep(name, what, old, new), job);
        }
    }

    fn finish(&mut self, cx: &mut Cx) {
        // What was done at the ports is said until it is no longer the last step.
        if cx.undo.next_undo() != self.gone.as_deref() { self.wires.hush() }
        if kit::toast::pressed(cx.ctx, UNDO) || self.wires.back() {
            // Only the deletion itself, not what was done after it.
            if self.gone.is_some() && cx.undo.next_undo() == self.gone.as_deref() { cx.undo.undo(cx.ops) } else { cx.ok(&kit::keys::named("Something else was changed since then. Ctrl+Z takes back one step after the other")) }
            self.gone = None;
        }
        for (t, r) in self.jobs.done() {
            let v = match r {
                Ok(v) => v,
                Err(e) => {
                    if let Todo::Fetch(f) = &t { self.then.retain(|x| x.0 != *f); self.refused.insert(f.clone()); }
                    // What was to come after it was made from something that is not there.
                    if let Todo::Keep(..) = &t { self.later.clear(); self.tell.clear(); self.copying = None; self.wrote = None; self.sheets.is(None, ""); self.racks.is(None, None); cx.ops.refresh("plan") }
                    cx.error(&e);
                    continue;
                }
            };
            let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
            match t {
                Todo::New => { let n = text("name"); cx.ops.refresh("plan"); self.start.clear(); self.go(Some(n), cx) }
                Todo::House => {
                    let n = text("name");
                    cx.ops.refresh("plan");
                    let left: Vec<&str> = v["left"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    write::say(cx, &n, &if left.is_empty() { format!("{n} is a plan now, with everything of the house.") } else { format!("{n} is a plan now. What a plan cannot hold stays on the controller only:\n{}", left.join("\n")) });
                    cx.did(format!("make the plan {n}"), Call::new("plan", "remove", json!({ "name": n })), Call::new("plan", "from_house", json!({ "name": n })));
                    self.go(Some(n), cx)
                }
                Todo::Take(call) => {
                    cx.ops.refresh("plan");
                    let extras = call.op == "extras_take";
                    let back: Vec<Call> = v["undo"].as_array().into_iter().flatten().filter_map(|c| Some(Call::new("plan", c["op"].as_str()?, c["args"].clone()))).collect();
                    let n = v["taken"].as_array().map_or(0, Vec::len);
                    if !back.is_empty() { cx.undo.push(area::Step { title: if extras { "take the drawings and labels of the system".into() } else { "add to the plan from the house".into() }, again: vec![call], back }) }
                    for l in v["left"].as_array().into_iter().flatten() { kit::toast::info(cx.ctx, format!("{}: {}", l["name"].as_str().unwrap_or(""), l["why"].as_str().unwrap_or(""))) }
                    if extras { cx.ok("The plan has the drawings, racks and labels of the system now. Undo brings the others back") } else if n > 0 { cx.ok(format!("{} in the plan now", if n == 1 { "It is".to_string() } else { format!("{n} are") })) }
                    self.compare.again(cx);
                    self.send.again();
                }
                Todo::Keep(name, what, old, new) => {
                    cx.ops.refresh("plan");
                    if self.copying.as_ref() == Some(&name) { self.copying = None; self.moved(&name, cx) }
                    let call = |p: &Value| Call::new("plan", "keep", json!({ "name": name, "plan": p }));
                    // Cables that nobody touched say from now on where they are plugged in: the next change builds on that.
                    if v["plan"].is_object() && self.later.is_empty() && self.wrote.as_ref().is_some_and(|w| w.0 == name) { self.wrote = Some((name.clone(), v["plan"].clone())) }
                    // Only now is it true: another line had to go for this one.
                    if let Some(i) = self.tell.iter().position(|t| t.0 == what) { let (t, text) = self.tell.remove(i); if self.gone.as_ref() == Some(&t) { if self.tab != Tab::Wires || !self.wires.tell(&text, cx.ctx.input(|i| i.time)) {
                        kit::toast::ok_with(cx.ctx, text, "Undo", UNDO);
                        if self.tab == Tab::Wires { kit::toast::stay(cx.ctx, 4.0) }
                    } } else { kit::toast::info(cx.ctx, text) } }
                    if let Some(old) = old { cx.did(what, call(&old), call(&new)) }
                    self.next(cx);
                }
                Todo::Source => { cx.ops.refresh("plan"); cx.ok("The proposal is kept beside this plan") }
                Todo::Copied(name, words, files) => { cx.ops.refresh("plan"); self.moved(&name, cx); self.writer.change(cx, &name, &words, &files) }
                Todo::Drawing(name) => if self.open.as_ref() == Some(&name) && let Some(l) = cx.ops.read::<Look>("plan", "look", json!({ "name": name })).value {
                    self.tab = Tab::Blueprints;
                    if let Some(w) = self.sheets.arrived(&v, &l) { self.want(w, cx, &l) }
                },
                Todo::Remove(n) => { if self.text.of == n { self.text = Text::default() } cx.ops.refresh("plan");
                    // The whole plan is in the answer: one click brings it back.
                    if let Some(c) = v["undo"].as_array().and_then(|u| u.first()) {
                        let title = format!("delete the plan {n}");
                        cx.did(title.clone(), Call::new("plan", c["op"].as_str().unwrap_or("keep"), c["args"].clone()), Call::new("plan", "remove", json!({ "name": n })));
                        self.gone = Some(title);
                        kit::toast::ok_with(cx.ctx, format!("The plan {n} is deleted."), "Undo", UNDO);
                    } else { cx.ok(format!("{n} is gone. Its older versions stay in the folder of the plans")) }
                    if self.open.as_ref() == Some(&n) { self.open = Some(String::new()); self.go(None, cx) } }
                Todo::Rename(old, new) => { if self.text.of == old { self.text = Text::default() } cx.ops.refresh("plan"); if self.open.as_ref() == Some(&old) { let tab = self.tab; self.go(Some(new), cx); self.tab = tab } }
                Todo::Save => cx.ok(format!("Saved as {}", text("file"))),
                Todo::PushExtras(n) => { cx.ok(format!("Saved \"{n}\"'s blueprint and extras to this system. Any computer that connects will pull them from the controller.")); }
                Todo::Fetch(f) => {
                    cx.ops.refresh("drivers");
                    cx.ops.refresh("plan");
                    let (now, later) = std::mem::take(&mut self.then).into_iter().partition(|x| x.0 == f);
                    self.then = later;
                    for (_, act) in Vec::from_iter::<Vec<_>>(now) { self.act(act, cx) }
                    cx.ok(format!("{f} is on this computer now"));
                }
                Todo::Parts => {
                    cx.ops.refresh("drivers");
                    cx.ops.refresh("plan");
                    let count = |k: &str| v[k].as_array().map_or(0, Vec::len);
                    let (came, not) = (count("saved"), count("failed") + count("left"));
                    cx.ok(if not == 0 { format!("{} of Control4's own came from the controller", many(came, "driver file")) } else { format!("{} came from the controller, {not} it does not have", many(came, "driver file")) });
                }
                Todo::Brief => { cx.ctx.copy_text(text("text")); cx.ok("Copied. Paste it into the AI") }
                Todo::Read(path) => {
                    self.start.add(&text("text"));
                    let name = path.rsplit(['/', '\\']).next().unwrap_or("").to_string();
                    cx.ok(match v["pages"].as_u64() { Some(n) if n > 0 => format!("{name}: {} read", many(n as usize, "page")), _ => format!("{name} was read") });
                }
            }
        }
    }

    /// A device of the plan that is open, as somebody says it.
    fn called(&self, cx: &mut Cx, plan: &str, full: &str) -> String { cx.ops.read::<Look>("plan", "look", json!({ "name": plan })).value.map_or_else(|| said(full), |l| l.said(full)) }
    fn act(&mut self, a: Act, cx: &mut Cx) {
        let Some(name) = self.open.clone() else { return };
        match a {
            Act::Go(t) => { if t == Tab::Text { self.text_from = self.tab } self.tab = t }
            Act::New(all) => { let what = add::title(&all); self.keep(cx, &name, what, |p| add::change(p, &all)) }
            Act::Find(room) => self.choose.begin_new(&room),
            Act::Card(room, own) => if let Some(l) = cx.ops.read::<Look>("plan", "look", json!({ "name": name })).value { self.tab = Tab::House; self.house.begin(shelf::KINDS.len() - 1, &room, own, &l) },
            Act::Ai(words) => self.writer.ask_with(&name, &words),
            Act::Where => self.place.begin(&name),
            Act::Open(all) => for m in all { cx.publish(m) },
            Act::Ends(d) => { self.wires.of(&d); self.tab = Tab::Wires }
            Act::Port(d, socket) => { self.wires.port(&d, &socket); self.tab = Tab::Wires }
            Act::Ports(i, at) => if let Some(l) = cx.ops.read::<Look>("plan", "look", json!({ "name": name })).value { self.rack(rack::Want::Put(rack::gives(&at.what), vec![rack::Put::Ports(i, at)]), cx, &l) },
            Act::Names(d) => self.names(cx, &name, d),
            Act::CopyRoom(r) => if let Some(l) = cx.ops.read::<Look>("plan", "look", json!({ "name": name })).value {
                let there = |n: &str| l.floors.iter().flat_map(|f| &f.rooms).any(|x| x.name.eq_ignore_ascii_case(n));
                let new = (2..).map(|i| format!("{r} {i}")).find(|n| !there(n)).unwrap_or_default();
                self.ask = Some(Ask::text(format!("Copy {r}"), "Name of the new room", new, "Copy", About::Room(r)));
            },
            Act::Next => if let Some(l) = cx.ops.read::<Look>("plan", "look", json!({ "name": name })).value { self.tab = Tab::House; self.house.next(&l) },
            Act::Line(l) => if l.keypad.is_empty() { self.seek = Some(l.whole()); self.tab = Tab::Scripts } else { self.pads.open(&l.keypad, l.button()); self.tab = Tab::Keypads },
            Act::Unline(l) => self.keep(cx, &name, format!("remove a script line about {}", said(&l.name)), |p| c4_area_plan::names::unline(p, &l.asked())),
            Act::Noted(n) => self.keep(cx, &name, "note that is done".into(), |p| points::noted(p, &n)),
            Act::Place(d) => if let Some(l) = cx.ops.read::<Look>("plan", "look", json!({ "name": name })).value && self.sheets.seek(&l, &d) { self.house.device = Some(d); self.tab = Tab::Blueprints },
            Act::Rack(d) => if let Some(l) = cx.ops.read::<Look>("plan", "look", json!({ "name": name })).value && self.racks.seek(&l, &d) { self.tab = Tab::Racks },
            Act::Device(d) => { self.house.find.clear(); self.house.device = Some(d); self.tab = Tab::House }
            Act::Guides(d) => { cx.publish(Msg::Other { to: "docs", what: "model", data: json!({ "maker": d.maker, "model": d.model, "name": d.what, "file": d.driver }) }); cx.publish(Msg::Show("docs")) }
            Act::Choose(all) => if let Some(l) = cx.ops.read::<Look>("plan", "look", json!({ "name": name })).value && let Some(d) = all.first().and_then(|d| l.device(d)) { self.choose.begin(d, all.clone()) },
            // The list of systems stands where a page needs a controller.
            Act::Connect => { cx.publish(Msg::Show("system")); cx.publish(Msg::Run("shell.connect".into())) }
            Act::Parts(all) => if !self.jobs.running(|t| matches!(t, Todo::Parts)) { self.jobs.start(Todo::Parts, cx.run("drivers", "save_from_controller", json!({ "files": all }))) },
            Act::SaveExtras(n) => if !self.jobs.running(|t| matches!(t, Todo::PushExtras(_))) { self.jobs.start(Todo::PushExtras(n.clone()), cx.run("plan", "push_extras", json!({ "name": n }))) },
            Act::Fetch(all) => for f in all { if !self.fetching(&f) { self.jobs.start(Todo::Fetch(f.clone()), cx.run("drivers", "download", json!({ "file": f }))) } },
            Act::Driver(all, file) => {
                let what = if let [one] = &all[..] { format!("driver of {}", self.called(cx, &name, one)) } else { format!("driver of {} devices", all.len()) };
                self.keep(cx, &name, what, |p| all.iter().filter(|d| house::change(p, d, &Field::Driver, &file)).count() > 0)
            }
            Act::Set(full, f, v) => {
                let what = match &f { Field::Driver => "driver", Field::Address => "address", Field::Watts => "watts", Field::Maker => "maker", Field::Model => "model", Field::Setting(s) => s };
                let what = format!("{what} of {}", self.called(cx, &name, &full));
                self.keep(cx, &name, what, |p| house::change(p, &full, &f, &v))
            }
        }
        cx.ctx.request_repaint();
    }
    /// A device, a room or a floor gets another name, moves or goes.
    fn names(&mut self, cx: &mut Cx, name: &str, d: c4_area_plan::names::Do) {
        use c4_area_plan::names::{Do, apply};
        let last = |f: &str| f.rsplit('/').next().unwrap_or("").to_string();
        let own = |cx: &mut Cx, f: &str| cx.ops.read::<Look>("plan", "look", json!({ "name": name })).value.and_then(|l| l.device(f).map(|d| (d.room.clone(), d.name.clone()))).unwrap_or_else(|| (f.split('/').next().unwrap_or("").into(), last(f)));
        let what = match &d {
            Do::RenameDevice(f, to) => format!("rename {} to {to}", own(cx, f).1), Do::MoveDevice(f, to) => format!("move {} to {to}", own(cx, f).1), Do::DeleteDevice(f) => format!("delete {}", self.called(cx, name, f)),
            Do::RenameRoom(r, to) | Do::RenameFloor(r, to) => format!("rename {r} to {to}"), Do::DeleteRoom(r) => format!("delete {r}"), Do::CopyRoom(r, to) => format!("copy {r} to {to}"),
        };
        // It stays the one that is picked, under its new name.
        let picked = match &d { Do::RenameDevice(f, to) => Some(format!("{}/{to}", own(cx, f).0)), Do::MoveDevice(f, to) => Some(format!("{to}/{}", own(cx, f).1)), _ => None };
        let called = if let Do::MoveDevice(f, _) = &d { own(cx, f).1 } else { String::new() };
        let (mut out, mut dot) = (None, None);
        self.keep(cx, name, what.clone(), |p| match apply(p, &d) { Ok((new, went)) => { *p = new; if let (Do::MoveDevice(..), Some(to)) = (&d, &picked) { dot = c4_area_plan::names::left_behind(p, to) } out = Some(Ok(went)); true } Err(e) => { out = Some(Err(e)); false } });
        match out {
            Some(Err(e)) => cx.error(&area::AreaError::bad_request(e)),
            Some(Ok(w)) => {
                match &d { Do::RenameRoom(_, to) => self.house.room = self.house.room.take().map(|_| to.clone()), Do::CopyRoom(..) | Do::RenameFloor(..) => {} _ => { if self.house.device.is_some() { self.house.device = picked } } }
                // Where a thing hangs is somebody's own word: its dot is never moved by itself, and that is said.
                if let (Some(sheet), Do::MoveDevice(_, to)) = (dot, &d) { self.tell.push((what.clone(), format!("{called} is in {to} now. Its dot on the floor plan {sheet} stays where it was: drag it to its new place."))) }
                if let Do::CopyRoom(r, to) = &d {
                    let left = match w.connections { 0 => String::new(), 1 => " 1 connection to another room was not copied: make it on Connections.".into(), n => format!(" {n} connections to other rooms were not copied: make them on Connections.") };
                    self.house.room = Some(to.clone());
                    self.tell.push((what.clone(), format!("{to} has the devices, keypads and connections of {r}. Scenes and scripts stay as they are.{left}")));
                }
                if matches!(d, Do::DeleteDevice(_) | Do::DeleteRoom(_)) {
                    let mut text = format!("Deleted {}.", what.trim_start_matches("delete "));
                    if !w.said().is_empty() { text.push_str(&format!(" With it went {}.", w.said())) }
                    if w.lines_left > 0 { text.push_str(&format!(" {} under To do.", if w.lines_left == 1 { "1 script line that needs it is".into() } else { format!("{} script lines that need it are", w.lines_left) })) }
                    self.gone = Some(what.clone());
                    self.tell.push((what, text));
                }
            }
            None => {}
        }
    }
    /// What somebody did on a drawing.
    fn want(&mut self, w: blueprint::Want, cx: &mut Cx, look: &Look) {
        let Some(name) = self.open.clone() else { return };
        match w {
            blueprint::Want::Put(what, all) => {
                // A drawing that goes can be brought back from the message itself.
                if all.iter().any(|p| matches!(p, blueprint::Put::Remove(_))) { self.gone = Some(what.clone()); self.tell.push((what.clone(), format!("The blueprint {} is gone from the plan.", what.trim_start_matches("removing the blueprint ")))) }
                self.keep(cx, &name, what, |p| blueprint::change(p, &all));
                // It is seen at once, not only when it was written and read again.
                self.sheets.is(self.wrote.as_ref().filter(|w| w.0 == name).map(|w| &w.1), &look.drawings);
            }
            blueprint::Want::Take(all) => for f in all { self.jobs.start(Todo::Drawing(name.clone()), cx.run("plan", "blueprint_file", json!({ "path": f.to_string_lossy() }))) },
            blueprint::Want::Act(a) => self.act(a, cx),
            blueprint::Want::Ai(words) => self.writer.ask_with(&name, &words),
        }
        cx.ctx.request_repaint();
    }
    /// The newest there is of the plan: what was written last, also when it is not read back yet.
    fn newest(&self, name: &str, o: Option<&Opened>) -> Option<Value> { self.wrote.as_ref().filter(|w| w.0 == name).map(|w| w.1.clone()).or_else(|| o.map(|o| o.plan.clone())) }
    /// A scene, a script or a step that was changed by hand.
    fn hands(&mut self, cx: &mut Cx, name: &str, (what, all): hand::Did) {
        use c4_area_plan::hand::{Do, Went, apply};
        let mut end: Option<Result<Went, String>> = None;
        self.keep(cx, name, what.clone(), |p| {
            let (mut new, mut went) = (p.clone(), Went::default());
            for d in &all { match apply(&new, d) { Ok((n, w)) => { new = n; went.buttons += w.buttons; went.lines += w.lines } Err(e) => { end = Some(Err(e)); return false } } }
            *p = new;
            end = Some(Ok(went));
            true
        });
        match end {
            Some(Err(e)) => cx.error(&area::AreaError::bad_request(e)),
            Some(Ok(w)) if all.iter().any(|d| matches!(d, Do::Delete { .. })) => {
                self.hand.close();
                let more = if w.said().is_empty() { String::new() } else { format!(" With it went {}.", w.said()) };
                self.gone = Some(what.clone());
                self.tell.push((what.clone(), format!("Deleted {}.{more}", what.trim_start_matches("delete "))));
            }
            _ => {}
        }
        cx.ctx.request_repaint();
    }
    /// Something new for the tab Scenes or Programming.
    fn made(&mut self, cx: &mut Cx, name: &str, part: &str) {
        let Some(p) = self.newest(name, cx.ops.read::<Opened>("plan", "open", json!({ "name": name })).value.as_deref()) else { return cx.ok("One moment, the plan is still being read") };
        self.tab = if part == "scenes" { Tab::Scenes } else { Tab::Scripts };
        if let Some(d) = self.hand.add(&p, part) { self.hands(cx, name, d) }
        // What is new is at the end of its list.
        self.seek = self.hand.open.clone().filter(|o| part != "scenes" && o != "/scripts/new");
    }
    /// The easy way in: say what it should do, and the AI writes it into the plan.
    fn wishes(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str, scenes: bool, empty: bool) {
        // While it writes, its strip above says how far it is.
        if self.writer.at(name) { return }
        let some: [&str; 3] = if scenes { ["Goodnight: every light off", "Movie: the lights in the room with the big TV at 10%", "Welcome Home: hall and kitchen at 70%"] } else { ["All lights off at 11 PM", "Outside lights on at sunset, off at 11 PM", "A message when a door stays open for ten minutes"] };
        let off = self.no_ai();
        let none = self.writer.program().is_none();
        let mut send = false;
        controls::padded(ui, |ui| {
            controls::heading(ui, "What do you want it to do?");
            if empty || !self.wish.is_empty() { ui.horizontal_wrapped(|ui| for s in some { if controls::chip(ui, s, self.wish.text == s).clicked() { self.wish.text = s.into() } }); }
            send = self.wish.show(ui, &kit::ask::AskLook { name: "In your own words", hint: if scenes { "The name of the scene, and which lights at which level" } else { "When something happens, and what should happen then" }, rows: if empty { 2 } else { 1 }, send: "Write it into the plan", off, files: false });
            if none && controls::link(ui, "Choose an AI...").clicked() { cx.publish(Msg::Run("shell.sign_ins".into())) }
        });
        if send { let (words, _) = self.wish.take(); let part = if scenes { "Add or change a scene" } else { "Programming" }; self.wanted(cx, name, &format!("{part}: {words}"), vec![]) }
    }
    /// The AI changes the plan. The example stays the example: it works on a copy of it.
    fn wanted(&mut self, cx: &mut Cx, plan: &str, words: &str, files: Vec<String>) {
        if self.example.as_ref().is_some_and(|e| e.0 == plan) {
            if let Some(o) = cx.ops.read::<Opened>("plan", "open", json!({ "name": plan })).value { let (to, p) = self.copy_of(&o.plan); self.jobs.start(Todo::Copied(to.clone(), words.into(), files), cx.run("plan", "keep", json!({ "name": to, "plan": p }))) }
        } else { self.writer.change(cx, plan, words, &files) }
    }
    /// The tabs Scenes and Programming: what the plan has, and at the right the one that is changed.
    fn by_hand(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str, l: &Look, o: Option<&Opened>) {
        let scenes = self.tab == Tab::Scenes;
        let plan = self.newest(name, o).unwrap_or_default();
        let open = self.hand.shown(&plan, scenes);
        if !open && self.hand.open.is_some() { self.hand.close() }
        let empty = if scenes { l.scenes.is_empty() } else { l.schedules.is_empty() && l.scripts.is_empty() && l.variables.is_empty() && l.agents.is_empty() };
        self.wishes(ui, cx, name, scenes, empty);
        let rest = ui.available_rect_before_wrap();
        split::opens(ui.ctx(), "plan.by_hand", open);
        // The bar of a level is wider than its field: the second click of two would land beside the field and close it.
        split::opens(ui.ctx(), "plan.words", self.edit.any());
        let [left, side] = if open { split::columns(ui, if scenes { "plan.scenes" } else { "plan.scripts" }, [Size::Rest(380.0), Size::Fixed(340.0, 270.0)]) } else { ui.advance_cursor_after_rect(rest); [rest, egui::Rect::NOTHING] };
        let mut did = None;
        let mut new = None;
        let want = self.seek.clone();
        let hit = pane(ui, left, |ui| {
            if !empty { return if scenes { words::scenes(ui, &l.scenes, &mut self.edit, &self.hand) } else { words::programming(ui, l, &mut self.edit, &mut self.seek, &self.hand) } }
            // An empty tab says how to begin.
            let (icon, title, text, one, part) = if scenes { (Icon::Scene, "No scenes in this plan", "A scene sets several lights with one button.", "Add a scene", "scenes") }
                else { (Icon::AreaProgramming, "Nothing happens by itself yet", "Schedules, and what should happen when a door opens, somebody walks by or the sun goes down.", "Add a script", "scripts") };
            if states::offer(ui, icon, title, text, &[(Icon::Add, one)]).is_some() { new = Some(part) }
            None
        });
        // After the list, so that the list stays the same one, and where it was scrolled to, when this pane opens.
        if open { pane(ui, side, |ui| did = self.hand.show(ui, cx, name, &plan, l)) }
        // What was only just made is in the list as soon as the plan is read back.
        if self.wrote.is_some() && self.seek.is_none() { self.seek = want }
        let spot = |at: &str| hand::spot(at).map(|(p, n)| (p.to_string(), n));
        match hit {
            Some(hand::Hit::Change(c)) => self.level(cx, name, l, c),
            Some(hand::Hit::Open(at)) => self.hand.hit(at, None),
            Some(hand::Hit::Step(at, step)) => self.hand.hit(at, Some(step)),
            Some(hand::Hit::Copy(at)) => if let Some((part, n)) = spot(&at) {
                let one = c4_area_plan::hand::word(&part);
                self.hand.hit(format!("/{part}/{}", plan[&part].as_array().map_or(0, Vec::len)), None);
                self.hands(cx, name, (format!("copy of a {one}"), vec![c4_area_plan::hand::Do::Copy { part, n }]));
            },
            Some(hand::Hit::Delete(at)) => if let Some((part, n)) = spot(&at) {
                let x = &plan[&part][n];
                let called = ["name", "note"].iter().find_map(|k| x[*k].as_str().filter(|s| !s.is_empty())).unwrap_or("a script").to_string();
                did = Some((format!("delete {called}"), vec![c4_area_plan::hand::Do::Delete { part, n }]));
            },
            None => {}
        }
        if let Some(p) = new { self.made(cx, name, p) }
        if let Some(d) = did {
            // A script that was just made comes into view.
            if d.1.iter().any(|x| matches!(x, c4_area_plan::hand::Do::New { .. })) { self.seek = self.hand.open.clone() }
            self.hands(cx, name, d)
        }
    }
    /// What somebody did in a rack.
    fn rack(&mut self, w: rack::Want, cx: &mut Cx, look: &Look) {
        let Some(name) = self.open.clone() else { return };
        match w {
            rack::Want::Put(what, all) => {
                let gear = rack::gear(look);
                self.keep(cx, &name, what, |p| rack::change(p, &all, &gear));
                self.racks.is(self.wrote.as_ref().filter(|w| w.0 == name).map(|w| &w.1), Some(look));
            }
            rack::Want::Act(a) => self.act(a, cx),
        }
        cx.ctx.request_repaint();
    }
    /// What somebody did with a line.
    fn line(&mut self, w: wires::Want, cx: &mut Cx) {
        let Some(name) = self.open.clone() else { return };
        match w {
            wires::Want::Put(what, all, said) => {
                let before = self.writes;
                let mut more = String::new();
                self.keep(cx, &name, what.clone(), |p| { let (did, told) = wires::change_and_say(p, &all); more = told; did });
                let said = [said, more].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(". ");
                // Nothing was done, and there is a reason for it: nobody is left waiting.
                if !said.is_empty() { if self.writes > before {
                    // Its message has "Undo", and the one before it has it no more: that one is no longer the last step.
                    kit::toast::unlink(cx.ctx, UNDO);
                    self.gone = Some(what.clone());
                    self.tell.push((what, said));
                } else { cx.ok(format!("{}.", said.trim_end_matches('.'))) } }
            }
            wires::Want::Act(a) => self.act(a, cx),
        }
        cx.ctx.request_repaint();
    }
    fn fetching(&self, file: &str) -> bool { self.jobs.running(|t| matches!(t, Todo::Fetch(f) if f == file)) }

    // ------------------------------------------------------------ the plans
    fn side(&mut self, ui: &mut Ui, cx: &mut Cx, all: &Plans) {
        let mut new = false;
        controls::pane_title(ui, "Plans", |ui| new = controls::icon_button(ui, Icon::Add, "New plan").clicked());
        let shipped = !all.plans.iter().any(|p| p.name == all.example);
        let mut nodes: Vec<Node> = all.plans.iter().map(|p| Node::new(row_id(&p.name), 0, &p.name, Icon::AreaPlan).detail(size(p))).collect();
        if shipped && !all.example.is_empty() { nodes.push(Node::new(row_id(&all.example), 0, &all.example, Icon::AreaPlan).detail("example")) }
        // The one that is being written has no name yet.
        if self.writer.begins() { nodes.insert(0, Node::new(WRITTEN, 0, "New plan", Icon::Ai).detail("being written")); if self.open.is_none() { self.list.select(WRITTEN) } }
        let out = self.list.view(&nodes).single().empty("No plans yet").show(ui);
        let name = |id: i64| nodes.iter().find(|n| n.id == id).map(|n| n.label.clone());
        let kept = |n: &str| all.plans.iter().any(|p| p.name == n);
        out.menu(|ui, id| {
            let Some(n) = name(id) else { return };
            self.about(ui, &n, kept(&n));
        });
        if new || self.open.is_some() && self.list.one() == Some(WRITTEN) { self.go(None, cx) } else if let Some(n) = self.list.one().filter(|i| *i != WRITTEN).and_then(name) && self.open.as_ref() != Some(&n) { self.go(Some(n), cx) }
    }

    /// What can be done with a plan as a whole. `kept`: it is somebody's own, not the example.
    fn about(&mut self, ui: &mut Ui, n: &str, kept: bool) {
        if menu::item(ui, Icon::Duplicate, "Make a copy...", "").clicked() { self.ask = Some(Ask::text("Make a copy", "Name of the copy", format!("{n} 2"), "Copy", About::Copy(n.into()))) }
        if !kept { return }
        if menu::item(ui, Icon::Rename, "Rename...", "").clicked() { self.ask = Some(Ask::text("Rename the plan", "New name", n, "Rename", About::Rename(n.into()))) }
        menu::separator(ui);
        if menu::danger(ui, Icon::Delete, "Delete...", "").clicked() { self.ask = Some(ask_remove(n)) }
    }

    // ------------------------------------------------------------ one plan
    /// Why the AI cannot be asked for a change now. Empty: it can.
    fn no_ai(&self) -> &'static str { if self.writer.program().is_none() { "No AI is on this computer yet. New plan says how to get one." } else if self.writer.runs() { "The AI is still at work" } else { "" } }
    /// The open project is the house of this plan, on the same controller.
    fn here(&self, cx: &Cx, l: Option<&data::Loaded>) -> bool { l.is_some_and(|l| loaded::at(l, cx.ops.is_connected(), &loaded::controller(cx), &cx.shared.project) == loaded::Where::Here) }
    /// The house that is connected, and the plan that is of it.
    fn running(&self, cx: &Cx, all: &Plans) -> Option<start::Running> {
        let name = cx.shared.project.trim().to_string();
        if !cx.ops.is_connected() || name.is_empty() { return None }
        let uuid = loaded::controller(cx);
        let plan = all.plans.iter().filter(|p| p.project.is_some()).find(|p| loaded::at(&data::Loaded { project: p.project.clone().unwrap_or_default(), controller: p.controller.clone(), ..Default::default() }, true, &uuid, &name) == loaded::Where::Here).map(|p| p.name.clone());
        Some(start::Running { name, plan })
    }
    fn begin_load(&mut self, cx: &mut Cx, name: &str, l: &Look) {
        let was = cx.ops.read::<Opened>("plan", "open", json!({ "name": name })).value.and_then(|o| o.loaded.clone());
        let here = self.here(cx, was.as_ref());
        self.send.begin(name, l.size(), l.waiting.len(), l.pretends(), here && !was.as_ref().is_some_and(|w| w.made));
        if let Some(w) = was.filter(|w| here && w.made) { self.send.made(w.scripts) }
    }
    /// The next thing this plan needs on its way onto a controller.
    fn next_step(&self, cx: &Cx, l: &Look, broken: bool, loaded: Option<&data::Loaded>) -> Next {
        if self.send.runs() { return Next::Loading }
        let first: Vec<&data::Problem> = l.problems.iter().filter(|p| !p.after).collect();
        if first.iter().any(|p| !p.parts.is_empty()) {
            if !cx.ops.is_connected() { return Next::Connect }
            if self.jobs.running(|t| matches!(t, Todo::Parts)) { return Next::Coming }
        }
        let mut get: Vec<String> = first.iter().filter_map(|p| p.driver.clone()).filter(|f| !self.refused.contains(f)).collect();
        get.sort();
        get.dedup();
        if !get.is_empty() { return if get.iter().any(|f| self.fetching(f)) { Next::Coming } else { Next::Get(get) } }
        let choose: Vec<Vec<String>> = first.iter().filter(|p| p.choose && !p.devices.is_empty()).map(|p| p.devices.clone()).collect();
        if !choose.is_empty() { return Next::Choose(choose) }
        if broken || !l.ok || !first.is_empty() { return Next::Fix(points::to_fix(l).max(1)) }
        if l.count("rooms") == 0 { return Next::Empty("Add a room") }
        if l.count("devices") == 0 && loaded.is_none() { return Next::Empty("Add a device") }
        // A house that a plan was made from is changed, not written new.
        if loaded.is_some_and(|l| l.made) && self.here(cx, loaded) { return Next::Sides }
        if cx.ops.is_connected() { Next::Load } else { Next::Connect }
    }
    fn blue(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str, next: Option<Next>, look: Option<&Look>, loaded: bool) {
        let main = |ui: &mut Ui, icon: Icon, text: &str, off: &str| controls::button_with(ui, icon, text, controls::Tone::Primary, off.is_empty(), off);
        match next {
            None => { main(ui, Icon::Upload, "Load Project...", "One moment, the plan is still being read"); }
            Some(Next::Loading) => if controls::button(ui, Icon::Upload, "Loading...").on_hover_text("Shows how far it is").clicked() { self.send.back(name) },
            Some(Next::Coming) => { main(ui, Icon::Download, "Getting the drivers...", "They are on their way"); }
            Some(Next::Connect) => if main(ui, Icon::Connect, "Connect to a system...", "").on_hover_text("This plan stays open here").clicked() { self.act(Act::Connect, cx) },
            Some(Next::Sides) => if main(ui, Icon::AreaConnections, "Plan and house...", "").on_hover_text("What differs between this plan and the house, and sends only that").clicked() { self.tab = Tab::Sides },
            Some(Next::Get(all)) => if main(ui, Icon::Download, &format!("Get {}", many(all.len(), "missing driver")), "").on_hover_text("From the maker's public driver database").clicked() { self.act(Act::Fetch(all), cx) },
            Some(Next::Choose(all)) => if main(ui, Icon::Driver, &if all.len() == 1 { "Choose a driver...".into() } else { format!("Choose {} drivers...", all.len()) }, "").clicked() { self.act(Act::Choose(all[0].clone()), cx) },
            Some(Next::Empty(what)) => if main(ui, Icon::Add, what, "").clicked() { self.act(Act::Next, cx) },
            Some(Next::Fix(n)) => if main(ui, Icon::Warning, &format!("See {} to fix", many(n, "thing")), "").clicked() { self.tab = Tab::Points },
            Some(Next::Load) => {
                let there = cx.shared.project.trim();
                let tip = format!("Sends this plan to {} and replaces the house there. You are asked first, and a backup is made. (File > Load Project opens a saved project file instead.)", if there.is_empty() { "the controller" } else { there });
                // Once it is on a controller, work goes on there: loading again is no longer the next thing.
                if controls::button_with(ui, Icon::Upload, "Load Project...", if loaded { controls::Tone::Normal } else { controls::Tone::Primary }, true, "").on_hover_text(tip).clicked() && let Some(l) = look { self.begin_load(cx, name, l) }
            }
        }
    }
    fn main(&mut self, ui: &mut Ui, cx: &mut Cx, all: &Plans) {
        let Some(name) = self.open.clone() else {
            if self.writer.begins() { return self.writer.growing(ui, cx) }
            let kept: Vec<String> = all.plans.iter().map(|p| p.name.clone()).collect();
            let running = self.running(cx, all);
            match self.start.show(ui, cx, &mut self.jobs, &mut self.writer, &all.example, &kept, running) {
                Some(start::Go::Ais) => cx.publish(Msg::Run("shell.sign_ins".into())),
                Some(start::Go::Plan(n)) => self.go(Some(n), cx),
                Some(start::Go::Page(p)) => cx.publish(Msg::Show(p)),
                Some(start::Go::Empty) => self.ask = Some(Ask::text("Start with an empty house", "Name of the house", free(all, "New House"), "Start", About::Empty)),
                None => {}
            }
            return;
        };
        let look = cx.ops.read::<Look>("plan", "look", json!({ "name": name }));
        // Read before somebody wants to change something.
        let opened = cx.ops.read::<Opened>("plan", "open", json!({ "name": name }));
        if self.wrote.is_some() && self.later.is_empty() && !opened.busy && !look.busy && !self.jobs.running(|t| matches!(t, Todo::Keep(..))) { self.wrote = None; self.sheets.is(None, ""); self.racks.is(None, None) }
        let next = look.value.as_ref().map(|l| self.next_step(cx, l, look.error.is_some(), opened.value.as_ref().and_then(|o| o.loaded.as_ref())));
        let kept = all.plans.iter().any(|p| p.name == name);
        let (loaded, from) = opened.value.as_ref().map_or((None, false), |o| (o.loaded.clone(), o.from));
        // In a small window the buttons get shorter: the name of the house has to stay.
        let small = ui.available_width() < 700.0;
        controls::pane_title(ui, &name, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            self.blue(ui, cx, &name, next, look.value.as_deref(), loaded.is_some());
            let more = controls::icon_button(ui, Icon::More, "More for this plan");
            egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(210.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                if kept && menu::item(ui, Icon::File, if from { "Show my proposal" } else { "Attach a proposal..." }, "").clicked() { self.tab = Tab::Source }
                self.about(ui, &name, kept);
                if cx.ops.is_connected() {
                    menu::separator(ui);
                    if menu::item(ui, Icon::Upload, "Save blueprint & extras to this system", "").on_hover_text("Sends only this plan's blueprint, labels, ports and Plan up to the controller, so any computer that connects gets them. It does not change the rooms, devices or programming on the system.").clicked() { self.act(Act::SaveExtras(name.clone()), cx); }
                }
                menu::separator(ui);
                if menu::item(ui, Icon::Target, "Where is the house?", "").clicked() { self.place.begin(&name) }
                if menu::item(ui, Icon::Add, "New plan", "").clicked() { self.run("plan.new", cx) }
                if menu::item(ui, Icon::Open, "Add a proposal or open a plan...", "").clicked() { self.run("plan.open", cx) }
            });
            let off = if look.value.as_ref().is_some_and(|l| l.ok && l.count("rooms") == 0) { EMPTY } else if look.value.as_ref().is_some_and(|l| l.ok) && look.error.is_none() { "" } else { FIX };
            menu::button(ui, Icon::Save, if small { "Save" } else { "Save or print" }, |ui| {
                if menu::item_with(ui, Icon::Export, "Save As Project (.c4p)...", "", None, off).on_hover_text("A Control4 project file. Composer Pro can load it too.").clicked() { self.run("plan.save", cx) }
                if menu::item(ui, Icon::File, "Installer printouts (PDF)", "").clicked() { self.run("plan.papers", cx) }
                if menu::item(ui, Icon::Building, "Customer home guide (PDF)", "").clicked() { self.run("plan.guide", cx) }
            });
            if kept && controls::icon_button(ui, Icon::Delete, "Delete this plan...").clicked() { self.ask = Some(ask_remove(&name)) }
            let off = self.no_ai();
            if controls::button_with(ui, Icon::Ai, if small { "Change..." } else { "Change with AI..." }, controls::Tone::Normal, off.is_empty(), off).on_hover_text("Say what should be different, or add a new proposal, and your AI changes the plan").clicked() { self.writer.ask(&name) }
        });
        if self.writer.at(&name) { self.writer.strip(ui, cx, false) } else { self.writer.said(ui, cx, &name) }
        let error = look.error.clone();
        // A change is on its way, or the plan is being read again: what is on screen is the one before.
        let stale = self.wrote.is_some() || look.busy || opened.busy;
        let Some(l) = look.show(ui, cx.ops, "Reading the plan...") else { return };
        let n = points::count(&l);
        // Control4's own driver files are missing here, and a controller that has them is connected: they are copied
        // from it without anybody asking, once for each set of them.
        let own: Vec<String> = l.problems.iter().flat_map(|p| p.parts.clone()).collect();
        if !own.is_empty() && cx.ops.is_connected() && self.asked.insert(own.join(" ")) { self.act(Act::Parts(own), cx) }
        controls::toolbar(ui, |ui| {
            let c = kit::colors();
            if error.is_some() { controls::badge(ui, "Cannot be read", c.danger); }
            // Beside a controller that holds a house of the same name this has to be plain.
            controls::badge(ui, "Plan on this computer", c.accent).on_hover_text("Nothing you change here reaches a controller. Only Load Project puts it on one.");
            // What there is to do is one click away.
            let mut badge = |text: String, ink| { let r = controls::badge(ui, &text, ink); if ui.interact(r.rect, r.id.with("go"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Show them under To do").clicked() { self.tab = Tab::Points } };
            if error.is_none() && !l.problems.is_empty() { badge(format!("{} to fix", points::to_fix(&l)), c.warn) }
            if error.is_none() && !l.waiting.is_empty() { badge(format!("{} without a driver", l.waiting.len()), c.muted) }
            // Where the house is: sunrise, sunset and its clock come from it.
            let (text, ink) = if !l.placeless.is_empty() { ("Where is it?", c.warn) } else if l.city.trim().is_empty() { ("Place", c.muted) } else { (l.city.trim(), c.muted) };
            let r = controls::badge(ui, text, ink);
            if controls::named(ui.interact(r.rect, r.id.with("where"), egui::Sense::click()), "Where is the house?").on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Town, zip code and time zone, beside what the project and OvrC say. Click to change them").clicked() { self.place.begin(&name) }
            size_line(ui, &l, if self.tab == Tab::House { 350.0 } else if matches!(self.tab, Tab::Blueprints | Tab::Racks) { 270.0 } else if matches!(self.tab, Tab::Scenes | Tab::Scripts) { 130.0 } else { 0.0 });
            if l.pretends() { controls::badge(ui, "Made-up devices", c.muted).on_hover_text(send::PRETEND); }
            if matches!(self.tab, Tab::Scenes | Tab::Scripts) {
                let mut new = None;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if self.tab == Tab::Scenes { if controls::button(ui, Icon::Add, "Add a scene").clicked() { new = Some("scenes") } }
                    else { menu::button(ui, Icon::Add, "Add", |ui| for (part, text, icon) in hand::KINDS { if menu::item(ui, icon, text, "").clicked() { new = Some(part) } }) });
                if let Some(p) = new { self.made(cx, &name, p) }
                return;
            }
            if !matches!(self.tab, Tab::House | Tab::Blueprints | Tab::Racks) { return }
            let more = if self.tab == Tab::House { 78.0 } else { 0.0 };
            // Too short a rest of the line: the field goes into the next one, with the button beside it.
            const LEAST: f32 = 200.0;
            let room = ui.available_size_before_wrap().x - more;
            if room >= LEAST { ui.add_space((room - 260.0).max(0.0)) } else { controls::keep_whole(ui, more + LEAST) }
            if more > 0.0 { menu::button(ui, Icon::Add, "Add", |ui| self.house.adds(ui, &l)) }
            let r = controls::search(ui, &mut self.house.find, "Find a room or device", room.clamp(LEAST, 255.0));
            if std::mem::take(&mut self.find) { r.request_focus() }
        });
        if let Some(l) = &loaded { match loaded::line(ui, cx, l) { Some(loaded::Go::Page(p)) => cx.publish(Msg::Show(p)), Some(loaded::Go::Compare) => self.compare.begin(cx, &name), Some(loaded::Go::Sides) => self.tab = Tab::Sides, None => {} } }
        // Never loaded, and the controller holds a house of this name: not the same one.
        else if opened.value.is_some() && cx.ops.is_connected() && [&name, &l.house].iter().any(|n| !n.trim().is_empty() && n.trim().eq_ignore_ascii_case(cx.shared.project.trim())) {
            states::note(ui, Icon::Info, &format!("The controller also holds a house called {}. This is the plan, not that house: nothing here changes the controller until you press Load Project.", cx.shared.project.trim()));
        }
        self.rides(ui, cx, &name, loaded.as_ref());
        if let Some(e) = error { states::note(ui, Icon::Error, &e.message) }
        if self.text.of == name && self.text.now != self.text.kept && self.tab != Tab::Text {
            controls::toolbar(ui, |ui| {
                Icon::Warning.show_with(ui, kit::sizes().icon, kit::colors().warn);
                ui.label("The plan file has changes that are not saved.");
                if controls::link(ui, "Open it").clicked() { self.text_from = self.tab; self.tab = Tab::Text }
                if controls::link(ui, "Discard them").clicked() { self.text = Text::default() }
            });
        }
        let todo = if n > 0 { format!("To do ({n})") } else { "To do".into() };
        // The floor plans and the rack are two drawings of one tab. The printouts have a place in the row only while they are open.
        let some = [(Tab::House, "House", true), (Tab::Sides, "Plan and house", cx.ops.is_connected()), (Tab::Blueprints, "Blueprints", true), (Tab::Wires, "Connections", true), (Tab::Scenes, "Scenes", true), (Tab::Keypads, "Keypads", true), (Tab::Scripts, "Programming", true), (Tab::Points, &todo, true), (Tab::Papers, "Printouts", false), (Tab::Source, "My proposal", false), (Tab::Text, "Plan file", false)];
        let was = if self.tab == Tab::Racks { Tab::Blueprints } else { self.tab };
        let mut now = was;
        let some: Vec<(Tab, &str)> = some.into_iter().filter(|t| t.2 || t.0 == was).map(|t| (t.0, t.1)).collect();
        tabs(ui, "plan.tabs", &mut now, &some);
        if now != was { self.tab = if now == Tab::Blueprints && self.rack_last { Tab::Racks } else { now } }
        if matches!(self.tab, Tab::Blueprints | Tab::Racks) { self.rack_last = self.tab == Tab::Racks }
        self.aim(ui, cx, &l);
        // An empty tab says how to begin.
        let begin = |ui: &mut Ui, icon, title: &str, text: &str, way: (Icon, &str), then: Act| if way.1.is_empty() { states::empty(ui, icon, title, text); None } else { states::offer(ui, icon, title, text, &[way]).map(|_| then) };
        let act = match self.tab {
            Tab::House => { self.near(cx); self.house.show(ui, &l) }
            Tab::Sides => {
                let own = loaded.as_ref().map(|x| loaded::at(x, cx.ops.is_connected(), &loaded::controller(cx), &cx.shared.project));
                let there = cx.shared.project.trim().to_string();
                // A plan that never was on this controller belongs to it only when it is called like its house.
                let other = match own { Some(w) => matches!(w, loaded::Where::Other(_)), None => ![&name, &l.house].iter().any(|n| n.trim().eq_ignore_ascii_case(&there)) };
                match self.sides.show(ui, cx, &name, (other && !there.is_empty()).then_some(there.as_str()), stale) {
                    Some(sides::Want::Connect) => Some(Act::Connect), Some(sides::Want::Todo) => Some(Act::Go(Tab::Points)), Some(sides::Want::Item(id)) => Some(Act::Open(vec![Msg::OpenItem { area: "system", id }])), Some(sides::Want::Page(p)) => Some(Act::Open(vec![Msg::Show(p)])), None => None,
                }
            }
            Tab::Blueprints => {
                self.near(cx);
                let ai = self.no_ai().is_empty();
                if let Some(w) = self.sheets.show(ui, cx, &l, &mut self.house, ai) { self.want(w, cx, &l) }
                if self.sheets.rack { self.tab = Tab::Racks }
                None
            }
            Tab::Racks => { if let Some(w) = self.racks.show(ui, &l, &mut self.house) { self.rack(w, cx, &l) } if self.racks.floors { self.tab = Tab::Blueprints } None }
            Tab::Wires => {
                // The very house of this plan is connected: what is drawn here can be made there.
                if self.here(cx, loaded.as_ref()) { self.sides.drawn(cx, &name, stale); if self.sides.strip(ui, cx, &name) { self.tab = Tab::Sides } }
                self.real.read(cx, &l);
                self.wires.real(self.real.counts.clone());
                if self.wires.view() == wires::View::Ports && self.real.strip(ui) { cx.publish(Msg::Run("shell.sign_ins".into())) }
                self.real.names.ui(cx);
                self.real.dialog(ui, &l, stale || self.wires.waits());
                if !stale && !self.wires.waits() && let Some(h) = self.real.next() { let now = ui.input(|i| i.time); self.wires.take(h, now) }
                if let Some(w) = self.wires.show(ui, &l, stale, cx.settings) { if matches!(w, wires::Want::Put(..)) && self.here(cx, loaded.as_ref()) { self.sides.draws(cx, &name) } self.line(w, cx) }
                None
            }
            Tab::Scenes | Tab::Scripts => { self.by_hand(ui, cx, &name, &l, opened.value.as_deref()); None }
            Tab::Keypads if !keys::Pads::any(&l) => begin(ui, Icon::Keypad, "No keypads in this plan", "Add one in its room on the tab House, or click it and then a room on a blueprint.", (Icon::AreaPlan, "Put one on a blueprint"), Act::Go(Tab::Blueprints)),
            Tab::Keypads => { 
                let plan = self.newest(&name, opened.value.as_deref()).unwrap_or_default();
                match self.pads.show(ui, cx, &name, &plan, &l) { Some(keys::Did::Key(what, e)) => self.keep(cx, &name, what, |p| keys::change(p, &e)), Some(keys::Did::Hand(d)) => self.hands(cx, &name, d), None => {} }
                None
            }
            Tab::Points => points::show(ui, &l, |f| self.fetching(f), points::Own { connected: cx.ops.is_connected(), busy: self.jobs.running(|t| matches!(t, Todo::Parts)), ai: self.no_ai() }),
            Tab::Papers => { self.papers.show(ui, cx, &name); None }
            Tab::Source => { if self.source.show(ui, cx, &name, &mut self.jobs) { self.tab = Tab::House } None }
            Tab::Text => { if let Some(o) = opened.show(ui, cx.ops, "Reading the plan...") { self.text(ui, cx, &name, &o) } None }
        };
        if let Some(a) = act { self.act(a, cx) }
    }

    /// The drawings, racks and labels ride along in the project: when the two are not the same, that is said here and not
    /// only when somebody looks for them on another computer.
    fn rides(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str, l: Option<&data::Loaded>) {
        if !self.here(cx, l) { return }
        let Some(r) = cx.ops.read::<data::Rides>("plan", "extras_state", json!({ "name": name })).value else { return };
        let busy = self.jobs.running(|t| matches!(t, Todo::PushExtras(_) | Todo::Take(_)));
        let what = if r.differs.is_empty() { "drawings, racks and labels".to_string() } else { r.differs.join(", ") };
        let text = if r.same || r.found && !r.own || !r.found && !r.has { return } else if !r.found { "The drawings, racks and labels of this plan are only on this computer.".to_string() }
            else if r.newer.as_deref() == Some("system") { format!("The system has a newer version of this: {what}. Somebody changed it on another computer.") } else { format!("Newer here than on the system: {what}.") };
        controls::toolbar(ui, |ui| {
            if r.newer.as_deref() == Some("system") { Icon::Warning } else { Icon::Info }.show(ui);
            ui.add(egui::Label::new(&text).truncate()).on_hover_text(&text);
        });
        controls::toolbar(ui, |ui| {
            if r.found && controls::button_with(ui, Icon::Download, "Take the system's into the plan...", controls::Tone::Normal, !busy, "One moment").clicked() { self.ask = Some(Ask::danger("Take what the system has?", format!("{what}: the plan \"{name}\" gets those of the system in place of its own. Undo brings its own back."), "Take them", About::Extras(name.into()))) }
            if controls::button_with(ui, Icon::Upload, "Send mine to the system", controls::Tone::Normal, !busy, "One moment").on_hover_text("Only the drawings, racks and labels. Rooms, devices and programming stay as they are").clicked() { self.act(Act::SaveExtras(name.into()), cx) }
            if busy { states::busy(ui) }
        });
    }
    /// What answers in the house, for the address of the device that is open.
    fn near(&mut self, cx: &Cx) { self.house.scans = cx.ops.has("net"); self.house.near = if self.house.device.is_some() { real::seen(cx) } else { vec![] } }
    /// What the question before loading, or the comparison, leads to.
    fn follows(&mut self, g: send::Go, cx: &mut Cx) {
        let Some(name) = self.open.clone() else { return };
        match g {
            send::Go::Act(a) => self.act(a, cx),
            send::Go::Where => self.place.begin(&name),
            send::Go::Sides => self.tab = Tab::Sides,
            send::Go::Add(items) => self.take(cx, "take", json!({ "name": name, "items": items })),
        }
    }
    fn take(&mut self, cx: &mut Cx, op: &str, args: Value) { if !self.jobs.running(|t| matches!(t, Todo::Take(_))) { let call = Call::new("plan", op, args); let job = cx.run("plan", op, call.args.clone()); self.jobs.start(Todo::Take(call), job) } }

    /// A level or a time that somebody typed.
    fn level(&mut self, cx: &mut Cx, name: &str, l: &Look, c: levels::Change) {
        use levels::Change::*;
        let scene = |n: &usize| l.scenes.get(*n).map_or("", |s| &s.name);
        let what = match &c {
            Level(n, key, _) => format!("level of {} in {}", l.scenes.get(*n).and_then(|s| s.lights.iter().find(|x| x.key == *key)).map_or(key.as_str(), |x| &x.light), scene(n)),
            Seconds(n, _) => format!("seconds of {}", scene(n)),
            Time(n, ..) => format!("time of {}", l.schedules.get(*n).map_or("a schedule", |s| &s.name)),
        };
        self.keep(cx, name, what, |p| levels::change(p, &c))
    }
    /// One line on what a tab is for, where that is not plain to see.
    fn aim(&self, ui: &mut Ui, cx: &Cx, l: &Look) {
        if cx.settings.get(HINTS) == Some(&json!(false)) { return }
        // An empty tab says how to begin in its middle.
        let bare = match self.tab { Tab::Scenes => l.scenes.is_empty(), Tab::Keypads => !keys::Pads::any(l), Tab::Racks => l.racks.is_empty(), Tab::House => l.count("rooms") == 0, Tab::Blueprints => l.blueprints.is_empty(), _ => false };
        if bare { return }
        let Some(a) = about::of(self.tab, self.wires.view()) else { return };
        egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 12, top: 3, bottom: 0 }).show(ui, |ui| a.line(ui));
    }

    fn text(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str, o: &Opened) {
        let t = &mut self.text;
        if t.of != name || t.now == t.kept && t.kept != o.text { *t = Text { of: name.into(), kept: o.text.clone(), now: o.text.clone(), wrong: None } }
        let changed = t.now != t.kept;
        let (mut keep, mut back, mut newer, mut back_to) = (false, false, false, false);
        controls::toolbar(ui, |ui| {
            back_to = controls::button(ui, Icon::Left, "Back").clicked();
            let ok = changed && t.wrong.is_none();
            keep = controls::button_with(ui, Icon::Save, "Save", controls::Tone::Primary, ok, if changed { "The text has a mistake" } else { "Nothing was changed" }).clicked();
            back = controls::button_with(ui, Icon::Undo, "Discard changes", controls::Tone::Normal, changed, "Nothing was changed").clicked();
            if changed && t.kept != o.text { newer = controls::button(ui, Icon::Refresh, "Take the new one").on_hover_text("Somebody else wrote this plan in the meantime. Your changes are lost").clicked(); points::quiet(ui, "The plan was written by somebody else in the meantime."); }
            else { match &t.wrong { Some(w) => points::quiet(ui, w), None => points::quiet(ui, "The plan as the program stores it (JSON). You never need this: everything on the other tabs is made from it.") } }
        });
        let r = code::editor(ui, "plan.text", &mut t.now, code::Lang::Json, true);
        if r.changed() { t.wrong = serde_json::from_str::<Value>(&t.now).err().map(|e| format!("Line {}: {}", e.line(), e.to_string().split(" at line").next().unwrap_or(""))) }
        if back { t.now = t.kept.clone(); t.wrong = None }
        if newer { *t = Text::default() }
        let to = self.text_from;
        if back_to { self.tab = if matches!(to, Tab::Text) { Tab::House } else { to } }
        let t = &mut self.text;
        if keep && let Ok(new) = serde_json::from_str::<Value>(&t.now) {
            // Until it comes back from the file, this is what is there.
            t.kept = t.now.clone();
            self.write(cx, name, format!("plan file of {name}"), Some(o.plan.clone()), new);
        }
    }

    fn dialogs(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some((what, typed)) = Ask::show(&mut self.ask, ui.ctx()) {
            match what {
                About::Leave(to) => { self.text = Text::default(); self.go(to, cx) }
                About::Empty => self.jobs.start(Todo::New, cx.run("plan", "keep", json!({ "name": typed, "plan": { "house": typed, "floors": [{ "name": "Main Floor", "rooms": [] }] } }))),
                About::Room(r) => self.act(Act::Names(c4_area_plan::names::Do::CopyRoom(r, typed)), cx),
                About::Remove(n) => self.jobs.start(Todo::Remove(n.clone()), cx.run("plan", "remove", json!({ "name": n }))),
                About::Extras(n) => self.take(cx, "extras_take", json!({ "name": n })),
                About::Rename(n) => self.jobs.start(Todo::Rename(n.clone(), typed.clone()), cx.run("plan", "rename", json!({ "name": n, "to": typed }))),
                About::Copy(n) => if let Some(o) = cx.ops.read::<Opened>("plan", "open", json!({ "name": n })).value { self.jobs.start(Todo::New, cx.run("plan", "keep", json!({ "name": typed, "plan": o.plan, "copy_of": n }))) },
            }
        }
        // The person said yes to an existing file in the window already.
        if let Some((n, to)) = Files::show(&mut self.save, ui.ctx()) { self.jobs.start(Todo::Save, cx.run("plan", "save", json!({ "name": n, "to": to[0].to_string_lossy(), "replace": true }))) }
        if let Some((act, fetch)) = self.choose.show(ui, cx) {
            match fetch { Some(f) => { self.then.push((f.clone(), act)); self.act(Act::Fetch(vec![f]), cx) } None => self.act(act, cx) }
        }
        if let Some((plan, all)) = self.place.show(ui, cx) { self.keep(cx, &plan, "the place of the house".into(), |p| place::change(p, &all)); cx.ops.refresh("plan/place") }
        if let Some((plan, words, files)) = self.writer.dialog(ui) {
            self.wanted(cx, &plan, &words, files)
        }
        self.sides.question(ui, cx);
        let busy = self.jobs.running(|t| matches!(t, Todo::Take(_)));
        if let Some(g) = self.compare.show(ui, busy) { self.follows(g, cx) }
        if let Some(g) = self.send.show(ui, cx) { self.follows(g, cx) }
    }
}

/// How big the house is, cut when there is no room for it. `keep`: what comes after it on the line.
fn size_line(ui: &mut Ui, l: &Look, keep: f32) {
    let keep = keep + if l.pretends() { 125.0 } else { 0.0 };
    let text = egui::RichText::new(l.size()).font(kit::theme::small()).color(kit::colors().muted);
    let room = ui.available_width() - keep;
    if room > 60.0 { ui.scope(|ui| { ui.set_max_width(room); ui.add(egui::Label::new(text).truncate()) }); }
}
/// This name, or with the next number when a plan is called so already.
fn free(all: &Plans, name: &str) -> String {
    let there = |n: &str| all.plans.iter().any(|p| p.name.eq_ignore_ascii_case(n));
    if !there(name) { return name.into() }
    (2..).map(|i| format!("{name} {i}")).find(|n| !there(n)).unwrap_or_default()
}
fn ask_remove(n: &str) -> Ask<About> { Ask::danger("Delete this plan?", format!("The plan \"{n}\" is taken away from this computer. No controller and no project file changes. Undo brings it back."), "Delete", About::Remove(n.into())) }
/// Beside the name in the list: there is only room for a word or two.
fn size(p: &Row) -> String { match p.devices { Some(n) => many(n, "device"), None => "cannot be read".into() } }

impl Area for Plan {
    fn key(&self) -> &'static str { "plan" }
    fn name(&self) -> &'static str { "Plan" }
    fn icon(&self) -> Icon { Icon::AreaPlan }
    fn order(&self) -> i32 { 5 }
    fn alone(&self) -> bool { true }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.finish(cx);
        self.sides.work(cx);
        match self.writer.follow(cx) {
            Some(write::End::Done(n)) => { cx.ok(format!("{n} is written")); self.start.clear(); if self.open.is_none() { self.go(Some(n), cx) } }
            Some(write::End::Off(Some(n))) if self.open.is_none() => self.go(Some(n), cx),
            _ => {}
        }
        // The first version is there: it is looked at while the rest is corrected.
        if let Some(n) = self.writer.first() && self.open.is_none() { cx.ops.refresh("plan"); self.go(Some(n), cx) }
        let Some(all) = cx.ops.read::<Plans>("plan", "plans", json!({})).show(ui, cx.ops, "Reading the plans...") else { return };
        self.example = (!all.example.is_empty() && !all.plans.iter().any(|p| p.name == all.example)).then(|| (all.example.clone(), free(&all, "My example house")));
        if self.watch.look(ui.ctx(), &all.folder) { cx.ops.refresh("plan") }
        let there = |n: &str| n == all.example || all.plans.iter().any(|p| p.name == n);
        let first = !std::mem::replace(&mut self.started, true);
        self.start.keep(cx, first);
        if first && self.open.is_none() && let Some(n) = cx.settings.get("plan.open").and_then(Value::as_str).filter(|n| there(n)).map(str::to_string) { self.go(Some(n), cx) }
        let [left, main] = split::columns(ui, "plan", [Size::Fixed(250.0, 190.0), Size::Rest(420.0)]);
        let all: Arc<Plans> = all;
        pane(ui, left, |ui| self.side(ui, cx, &all));
        pane(ui, main, |ui| self.main(ui, cx, &all));
        self.dialogs(ui, cx);
    }

    fn commands(&self, cx: &Cx) -> Vec<Command> {
        let one = self.open.is_some();
        let of = |id, title: &str, icon| Command::new(id, title, icon).only_if(one, "Open a plan first");
        let mut v = vec![
            Command::new("plan.new", "New plan", Icon::Add),
            Command::new("plan.open", "Add a proposal or open a plan...", Icon::Open),
            of("plan.load", "Load Project (this plan)...", Icon::Upload),
            of("plan.save", "Save As Project (.c4p)...", Icon::Export),
            of("plan.change", "Change with AI...", Icon::Ai),
            of("plan.find", "Find a room or device in the plan", Icon::Search).menu("Edit").key(Modifiers::COMMAND, Key::F),
            of("plan.rack", "Rack", Icon::Controller).menu("View"),
            of("plan.text", "Plan file (advanced)", Icon::Text).menu("View"),
            Command::new("plan.hints", "Hints on the Plan page", Icon::Info).menu("View").checked(cx.settings.get(HINTS) != Some(&json!(false))),
            of("plan.add.scene", "Add a scene to the plan", Icon::Scene),
            of("plan.add.script", "Add a script to the plan", Icon::AreaProgramming),
            of("plan.where", "Where is the house? (place and time zone)", Icon::Target),
            of("plan.todo", "To do", Icon::Ok),
            of("plan.papers", "Installer printouts (PDF)", Icon::File),
            of("plan.guide", "Customer home guide (PDF)", Icon::Building),
            of("plan.source", "My proposal", Icon::File),
            of("plan.delete", "Delete the plan...", Icon::Delete).menu("Edit"),
        ];
        v.extend(TABS.iter().map(|(id, title, icon, _)| of(id, title, *icon)));
        v
    }
    fn anywhere(&self) -> Vec<Command> { vec![Command::new("plan.new", "New plan", Icon::AreaPlan)] }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        match id {
            "plan.new" => self.go(None, cx),
            "plan.open" => { self.go(None, cx); self.start.open() }
            "plan.rack" => self.tab = Tab::Racks,
            "plan.source" => self.tab = Tab::Source,
            "plan.hints" => { let on = cx.settings.get(HINTS) == Some(&json!(false)); cx.settings.set(HINTS, json!(on)) }
            "plan.add.scene" | "plan.add.script" => if let Some(n) = self.open.clone() { self.made(cx, &n, if id == "plan.add.scene" { "scenes" } else { "scripts" }) },
            "plan.where" => if let Some(n) = self.open.clone() { self.place.begin(&n) },
            "plan.todo" => self.tab = Tab::Points,
            "plan.text" => self.act(Act::Go(Tab::Text), cx),
            "plan.change" => if let Some(n) = self.open.clone() { let off = self.no_ai(); if off.is_empty() { self.writer.ask(&n) } else { cx.ok(off) } },
            // The same box as under "Save or print" and behind the blue button: what is missing comes first there too.
            "plan.save" | "plan.load" => if let Some(n) = self.open.clone() {
                let look = cx.ops.read::<Look>("plan", "look", json!({ "name": n }));
                let Some(l) = look.value.clone() else { return cx.ok("One moment, the plan is still being read") };
                if !l.ok || look.error.is_some() { self.tab = Tab::Points; cx.ok(FIX) }
                else if l.count("rooms") == 0 { self.act(Act::Next, cx); cx.ok(EMPTY) }
                else if id == "plan.save" { self.save = Some(Files::save("Save As Project", &n, n.clone()).kind("Control4 projects", &["c4p"])) }
                else if cx.ops.is_connected() { self.begin_load(cx, &n, &l) } else { cx.ok("Connect to a system first") }
            },
            id if TABS.iter().any(|t| t.0 == id) => self.tab = TABS.iter().find(|t| t.0 == id).map_or(self.tab, |t| t.3),
            "plan.papers" => (self.tab, self.papers.whom) = (Tab::Papers, papers::Whom::Installers),
            "plan.guide" => (self.tab, self.papers.whom) = (Tab::Papers, papers::Whom::Client),
            // The connections have a search of their own.
            "plan.find" if self.tab == Tab::Wires => self.wires.seek(),
            "plan.find" => { if !matches!(self.tab, Tab::Blueprints | Tab::Racks) { self.tab = Tab::House } self.find = true }
            "plan.delete" => if let Some(n) = &self.open { self.ask = Some(ask_remove(n)) },
            _ => {}
        }
        cx.ctx.request_repaint();
    }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::Other { to: "plan", .. }) }
    /// `open` (`{name}`): show this plan. `new` (`{text}`): begin one from these words.
    fn receive(&mut self, m: Msg, cx: &mut Cx) {
        if let Msg::Other { what, data, .. } = m {
            let text = |k: &str| data[k].as_str().unwrap_or("").to_string();
            match what { "open" => { cx.ops.refresh("plan"); self.go(Some(text("name")), cx) } "new" => { self.go(None, cx); self.start.add(&text("text")) } _ => {} }
        }
    }
}
