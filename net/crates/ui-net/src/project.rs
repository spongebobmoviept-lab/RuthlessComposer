//! The open Control4 project beside what was found: which device is which, which address of the
//! project is out of date, and how a found device gets into the project.
//!
//! The project is read with the ops of the Connections page, and changed with them too. What
//! belongs to what is worked out by the engine (`net/project_check`).
use crate::list::{Device, List, kind_icon};
use area::{Call, Cx, Jobs, Msg, Step, Value, json};
use kit::{Ask, Column, Icon, Table, colors, controls, dialog, states};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Row { pub device_id: i64, pub binding_id: i64, pub device_name: String, pub room: Option<String>, pub network: String, pub address_type: i64, pub address: String, pub uuid: String, pub ip: String, pub ssdp_type: String, pub driver: Option<String>, pub model: Option<String>, /** What the controller says: it reaches the device, or not. `None`: it does not say. */ pub online: Option<bool> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Rows { rows: Vec<Row> }
/// A device that announces itself to the controller.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
struct Found { uuid: String, address: String, #[serde(rename = "type")] kind: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct FoundReply { devices: Vec<Found> }

/// One address of the project, and what the scan says about it.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Line {
    pub name: String, pub address: String, pub device_id: i64, pub binding_id: i64,
    /// It announces itself: the project finds it at any address.
    pub follows: bool,
    /// `same`, `moved`, `other`, `missing`, `unknown`, `none`.
    pub result: String, pub why: String,
    /// Where it is now.
    pub now: Option<String>,
    /// The found device: the right one, or the one that took its address.
    pub row: Option<i64>,
    /// Found devices that could be it, best first.
    pub maybe: Vec<i64>,
}
impl Line {
    /// Only the name of the device, without its room.
    pub fn short(&self) -> &str { self.name.rsplit(" › ").next().unwrap_or(&self.name) }
}

#[derive(Default, PartialEq, Clone, Debug)]
pub enum State { #[default] NoProject, Reading, Failed(String), OtherJob { job: String, project: String, text: String }, Ready }
/// What the project says about a found device.
pub enum Mark<'a> { Wait, In(&'a Line), Moved(&'a Line), /** It has the address of this one, but is something else. */ Took(&'a Line), /** It could be this one. */ Perhaps(&'a Line), Not }

enum Todo { Check, Driver(i64), Give { said: String, title: String, again: Call }, Many }
pub enum Question { Update(Vec<(i64, i64, String)>), Replace { row: (i64, i64), device: i64 }, FindDriver(String) }

/// "Which device of the project is it?"
struct Choose { device: i64, table: Table, /** Then the router gets a reservation for it, too. */ fix: bool }

#[derive(Default)]
pub struct Project {
    pub state: State,
    pub lines: Vec<Line>,
    /// Counts up with every new answer.
    pub version: u64,
    rows: Option<Arc<Rows>>,
    found: Option<Arc<FoundReply>>,
    marks: HashMap<i64, (u8, usize)>,
    /// What was checked last, and when.
    asked: u64,
    when: Option<Instant>,
    /// The list belongs to another project, and the user says it is all right.
    anyway: bool,
    name: String,
    jobs: Jobs<Todo>,
    ask: Option<Ask<Question>>,
    choose: Option<Choose>,
    /// Once the address is in the project: open the reservation for this one.
    fix: Option<crate::site::Want>,
    /// The page "Fixed addresses" is wanted for this one, now.
    pub wish: Option<crate::site::Want>,
    /// Addresses that are changed one after the other.
    many: VecDeque<(String, Call)>, done: Vec<(Vec<Call>, Call)>, refused: Vec<String>,
}

impl Project {
    /// Call it in every frame.
    pub fn poll(&mut self, cx: &mut Cx, list: &List) {
        self.finish(cx, list);
        if !cx.ops.is_connected() {
            if self.state != State::NoProject { *self = Project { jobs: std::mem::take(&mut self.jobs), version: self.version + 1, ..Default::default() } }
            return;
        }
        let r = cx.ops.read::<Rows>("connections", "network", json!({}));
        match (r.value, r.error) {
            (Some(v), _) => self.rows = Some(v),
            (None, Some(e)) if !r.busy => { self.state = State::Failed(e.message); return }
            _ => { if self.rows.is_none() { self.state = State::Reading; return } }
        }
        if let Some(v) = cx.ops.read::<FoundReply>("connections", "available", json!({})).value { self.found = Some(v) }
        // The name the controller gives; it is the same on every page.
        let status = cx.ops.status();
        let name = status["director"]["name"].as_str().filter(|n| !n.is_empty() && *n != "Unknown").unwrap_or(&cx.shared.project).to_string();
        if name != self.name { (self.anyway, self.name) = (false, name) }
        if !list.loaded || self.jobs.any() { return }
        let entries = self.entries();
        let mut h = DefaultHasher::new();
        (list.version, &list.job, &self.name, self.anyway, entries.to_string()).hash(&mut h);
        let key = h.finish();
        // While a scan runs the list changes all the time.
        if key == self.asked || self.when.is_some_and(|t| t.elapsed() < Duration::from_millis(if list.status.running { 1500 } else { 200 })) { if key != self.asked { cx.ctx.request_repaint_after(Duration::from_millis(300)) } return }
        (self.asked, self.when) = (key, Some(Instant::now()));
        // The last answer stays on the screen until the new one is there. If it went away for a moment,
        // the page would jump under the mouse, and a click just then would be lost.
        if self.state == State::NoProject { self.state = State::Reading }
        self.jobs.start(Todo::Check, cx.run("net", "project_check", json!({ "project": self.name, "entries": entries, "anyway": self.anyway })));
    }
    /// The addresses of the project, as the engine wants them.
    fn entries(&self) -> Value {
        let heard = |uuid: &str| self.found.iter().flat_map(|f| &f.devices).find(|f| !uuid.is_empty() && f.uuid.eq_ignore_ascii_case(uuid)).map(|f| f.address.clone()).unwrap_or_default();
        self.ip_rows().map(|r| {
            // A device that announces itself is known by its name; its address is only where it was heard.
            let (address, uuid) = if r.address_type == 1 { (if r.ip.is_empty() { heard(&r.uuid) } else { r.ip.clone() }, r.uuid.as_str()) } else { (r.address.clone(), "") };
            json!({ "name": match &r.room { Some(room) if !room.is_empty() => format!("{room} › {}", r.device_name), _ => r.device_name.clone() }, "address": address, "uuid": uuid, "model": r.model.as_deref().unwrap_or(""), "driver": r.driver.as_deref().unwrap_or(""), "device_id": r.device_id, "binding_id": r.binding_id })
        }).collect()
    }
    fn ip_rows(&self) -> impl Iterator<Item = &Row> { self.rows.iter().flat_map(|r| &r.rows).filter(|r| r.network == "ip") }
    fn row(&self, device: i64, binding: i64) -> Option<&Row> { self.ip_rows().find(|r| (r.device_id, r.binding_id) == (device, binding)) }

    fn finish(&mut self, cx: &mut Cx, list: &List) {
        for (todo, r) in self.jobs.done() {
            if matches!(todo, Todo::Check) { self.version += 1 }
            match (todo, r) {
                (Todo::Check, Ok(v)) => {
                    self.lines = serde_json::from_value(v["lines"].clone()).unwrap_or_default();
                    self.state = State::Ready;
                    self.marks.clear();
                    for (i, l) in self.lines.iter().enumerate() { for m in &l.maybe { self.marks.entry(*m).or_insert((3, i)); } }
                    for (i, l) in self.lines.iter().enumerate() { if let Some(id) = l.row { match l.result.as_str() { "same" => { self.marks.insert(id, (0, i)); } "moved" => { self.marks.insert(id, (1, i)); } "other" => { self.marks.entry(id).and_modify(|m| if m.0 > 1 { *m = (2, i) }).or_insert((2, i)); } _ => {} } } }
                }
                (Todo::Check, Err(e)) => {
                    let s = |k: &str| e.detail.as_ref().and_then(|d| d[k].as_str()).unwrap_or("").to_string();
                    self.state = if s("confirm") == "anyway" { State::OtherJob { job: s("job"), project: s("project"), text: e.message.clone() } } else { State::Failed(e.message.clone()) };
                    (self.lines, self.marks) = (vec![], HashMap::new());
                }
                (Todo::Driver(id), Ok(v)) => { let Some(d) = list.get(id) else { continue }; match v["file"].as_str() {
                    Some(file) => { cx.publish(Msg::Show("drivers")); cx.publish(Msg::Other { to: "drivers", what: "add", data: json!({ "files": [[file, d.label()]] }) }) }
                    None => self.ask = Some(Ask::new("No driver was found", format!("No driver says that it is for {}{}. You can look through the driver list yourself.", d.label(), if d.model.is_empty() || d.model == d.label() { String::new() } else { format!(" ({})", d.model) }), "Open the driver list", Question::FindDriver(if d.model.is_empty() { d.maker.clone() } else { d.model.clone() }))),
                } }
                (Todo::Give { said, title, again }, Ok(v)) => { cx.ok(said); self.wish = self.fix.take(); let back = back(&v); if !back.is_empty() { cx.undo.push(Step { title, back, again: vec![again] }) } }
                (Todo::Many, r) => {
                    let Some((name, call)) = self.many.pop_front() else { continue };
                    match r { Ok(v) => self.done.push((back(&v), call)), Err(e) => self.refused.push(format!("{name}: {}", e.message)) }
                    self.next(cx);
                }
                (t, Err(e)) => { if matches!(t, Todo::Give { .. }) { self.fix = None } cx.error(&e) }
            }
        }
    }
    fn next(&mut self, cx: &mut Cx) {
        if let Some((_, call)) = self.many.front() { return self.jobs.start(Todo::Many, cx.run(&call.area, &call.op, call.args.clone())) }
        let done = std::mem::take(&mut self.done);
        if !done.is_empty() {
            let title = count(done.len(), "address", "addresses");
            cx.ok(format!("{title} updated in the project"));
            // Taken back in the opposite order.
            cx.undo.push(Step { title: format!("update of {title}"), back: done.iter().rev().flat_map(|d| d.0.clone()).collect(), again: done.into_iter().map(|d| d.1).collect() });
        }
        for r in self.refused.drain(..) { cx.error(&area::AreaError::new(500, "not_confirmed", r)) }
    }

    pub fn ready(&self) -> bool { self.state == State::Ready }
    pub fn open(&self) -> bool { self.state != State::NoProject }
    pub fn mark(&self, id: i64) -> Mark<'_> {
        if !self.ready() { return Mark::Wait }
        let line = |i: &usize| self.lines.get(*i);
        match self.marks.get(&id) {
            Some((0, i)) => line(i).map_or(Mark::Not, Mark::In), Some((1, i)) => line(i).map_or(Mark::Not, Mark::Moved),
            Some((2, i)) => line(i).map_or(Mark::Not, Mark::Took), Some((_, i)) => line(i).map_or(Mark::Not, Mark::Perhaps), None => Mark::Not,
        }
    }
    /// What the open project is called.
    pub fn name(&self) -> &str { if self.state == State::NoProject { "" } else { &self.name } }
    /// Does the controller reach it? `None`: it does not say.
    pub fn online(&self, l: &Line) -> Option<bool> { self.row(l.device_id, l.binding_id)?.online }
    /// The controller has lost it, and here it answers.
    pub fn lost(&self, l: &Line) -> bool { matches!(l.result.as_str(), "same" | "moved") && self.online(l) == Some(false) }
    /// Where the controller and this computer do not see the same: what that means.
    pub fn apart(&self, l: &Line) -> Option<&'static str> {
        match (self.online(l), l.result.as_str()) {
            (Some(false), "same") => Some("Control4 lost it, but it answers on the network. Often a sign-in, a port or the driver is the reason."),
            (Some(false), "moved") => Some("Control4 lost it, because it has another address now."),
            (Some(false), "other") => Some("Control4 lost it, because another device has its address now."),
            (Some(false), "missing") => Some("Control4 lost it, and it does not answer here either. Look at its power and its cable."),
            (Some(true), "missing") => Some("Control4 reaches it, only this computer does not find it. It may be on another network, or not answer to a scan."),
            _ => None,
        }
    }
    pub fn moved(&self) -> Vec<&Line> { self.lines.iter().filter(|l| l.result == "moved" && l.now.is_some()).collect() }

    // ------------------------------------------------------------ changes

    /// Ask, then write the address where each of these is now.
    pub fn ask_update(&mut self, lines: &[Line]) {
        let all: Vec<(i64, i64, String)> = lines.iter().filter_map(|l| Some((l.device_id, l.binding_id, l.now.clone()?))).collect();
        let text = match lines { [l] => format!("{} answers at {} now. The project still has {}.", l.name, l.now.as_deref().unwrap_or(""), l.address), many => { let list: String = many.iter().take(12).map(|l| format!("\n{}: {} to {}", l.name, l.address, l.now.as_deref().unwrap_or(""))).collect(); format!("The project gets the address where each device answers now.{list}{}", if many.len() > 12 { format!("\nand {} more", many.len() - 12) } else { String::new() }) } };
        if !all.is_empty() { self.ask = Some(Ask::new(if all.len() == 1 { "Update the address?".into() } else { format!("Update {} addresses?", all.len()) }, text, if all.len() == 1 { "Update".to_string() } else { "Update all".into() }, Question::Update(all))) }
    }
    fn set(&self, device: i64, binding: i64, address: &str) -> Option<Call> {
        let r = self.row(device, binding)?;
        Some(Call::new("connections", "network_set", json!({ "device": device, "binding": binding, "address": address, "type": 2, "search_type": r.ssdp_type })))
    }
    /// The project device `row` is this found device. One that announces itself is known by its
    /// name, so that the project finds it at any address; the others by their address.
    fn give(&self, r: &Row, d: &Device) -> (Call, bool) {
        let heard = self.found.iter().flat_map(|f| &f.devices).find(|f| !f.uuid.is_empty() && (f.address == d.ip || d.also.contains(&f.address)));
        match heard.filter(|f| r.address_type == 1 || !r.ssdp_type.is_empty() && r.ssdp_type.eq_ignore_ascii_case(&f.kind)) {
            Some(f) => (Call::new("connections", "network_set", json!({ "device": r.device_id, "binding": r.binding_id, "address": f.uuid, "type": 1, "search_type": f.kind })), true),
            None => (Call::new("connections", "network_set", json!({ "device": r.device_id, "binding": r.binding_id, "address": d.ip, "type": 2, "search_type": r.ssdp_type })), false),
        }
    }
    fn use_for(&mut self, cx: &mut Cx, row: (i64, i64), d: &Device) {
        let Some(r) = self.row(row.0, row.1) else { return };
        let (call, _) = self.give(r, d);
        let (said, title) = (format!("{} is now {}", r.device_name, d.label()), format!("address of {}", r.device_name));
        self.jobs.start(Todo::Give { said, title, again: call.clone() }, cx.run(&call.area, &call.op, call.args.clone()));
        // Another device may have stood behind this address before.
        let _ = cx.run("net", "project_accept", json!({ "device_id": row.0, "binding_id": row.1, "address": d.ip }));
    }
    /// Use this found device for this line of the project; ask first when it has a working one.
    pub fn ask_use(&mut self, cx: &mut Cx, l: &Line, d: &Device) {
        let row = (l.device_id, l.binding_id);
        if l.result == "same" { self.ask = Some(Ask::danger("Replace the device?", format!("{} answers at {}. The project would use {} at {} in its place.", l.name, l.now.as_deref().unwrap_or(&l.address), d.label(), d.ip), "Replace", Question::Replace { row, device: d.id })) }
        else { self.use_for(cx, row, d) }
    }
    /// What answers at this address is the right device: it was replaced on site.
    pub fn accept(&mut self, cx: &mut Cx, l: &Line) { let _ = cx.run("net", "project_accept", json!({ "device_id": l.device_id, "binding_id": l.binding_id, "address": l.address })); self.again(); cx.ok(format!("{} is the device at {}", l.short(), l.address)) }
    pub fn choose(&mut self, d: &Device) {
        let mut table = Table::default();
        if let Some(i) = self.lines.iter().position(|l| l.maybe.first() == Some(&d.id)).or_else(|| self.lines.iter().position(|l| l.maybe.contains(&d.id))) { table.select(i as i64) }
        self.choose = Some(Choose { device: d.id, table, fix: false });
    }
    /// Look for its driver, then open the add dialog of the Drivers page.
    pub fn add(&mut self, cx: &mut Cx, d: &Device) {
        let said = |k: &str| d.facts.get(k).and_then(|m| m.get("sddp")).cloned().unwrap_or_default();
        self.jobs.start(Todo::Driver(d.id), cx.run("drivers", "match_driver", json!({ "driver": d.driver, "type": said("type"), "model": d.model, "manufacturer": d.maker })));
    }
    pub fn looking(&self) -> bool { self.jobs.running(|t| matches!(t, Todo::Driver(_) | Todo::Give { .. } | Todo::Many)) }

    /// Questions and the choice of a project device.
    pub fn dialogs(&mut self, cx: &mut Cx, list: &List) {
        if self.fix.is_some() && self.ask.is_none() && self.choose.is_none() && !self.looking() { self.fix = None }
        if let Some((q, _)) = Ask::show(&mut self.ask, cx.ctx) {
            match q {
                Question::Update(all) => match all.as_slice() {
                    [(d, b, ip)] => if let (Some(call), Some(r)) = (self.set(*d, *b, ip), self.row(*d, *b)) { let (said, title) = (format!("{} now has the address {ip}", r.device_name), format!("address of {}", r.device_name)); self.jobs.start(Todo::Give { said, title, again: call.clone() }, cx.run(&call.area, &call.op, call.args.clone())) },
                    many => { self.many = many.iter().filter_map(|(d, b, ip)| Some((self.row(*d, *b)?.device_name.clone(), self.set(*d, *b, ip)?))).collect(); self.next(cx) }
                },
                Question::Replace { row, device } => if let Some(d) = list.get(device) { self.use_for(cx, row, d) },
                Question::FindDriver(text) => { cx.publish(Msg::Show("drivers")); cx.publish(Msg::Other { to: "drivers", what: "find", data: json!({ "text": text }) }) }
            }
        }
        let Some(mut ch) = self.choose.take() else { return };
        let Some(d) = list.get(ch.device) else { return };
        let mut order: Vec<usize> = (0..self.lines.len()).collect();
        let rank = |l: &Line| match l.result.as_str() { _ if l.maybe.contains(&d.id) => 0, "none" => 1, "missing" | "other" => 2, "unknown" => 3, "moved" => 4, _ => 5 };
        order.sort_by_key(|i| (rank(&self.lines[*i]), *i));
        let (yes, mut no) = (std::cell::Cell::new(false), false);
        const COLS: &[Column] = &[Column::new("name", "Device in the project", 220.0).grow().unsorted(), Column::new("now", "Now", 264.0).unsorted()];
        let (table, fix) = (std::cell::RefCell::new(&mut ch.table), std::cell::Cell::new(ch.fix));
        let stay = dialog::show(cx.ctx, "Which device of the project is it?", 620.0, |ui| {
            ui.horizontal(|ui| { kind_icon(&d.kind).show(ui); ui.label(d.label()); controls::hint(ui, &format!("{}  {}", d.ip, d.maker)); });
            ui.add_space(4.0);
            if self.lines.is_empty() { states::note(ui, Icon::Info, "The project has no device with a network address yet."); return }
            let mut table = table.borrow_mut();
            controls::search(ui, &mut table.filter, "Search name or room", 0.0);
            let r = ui.allocate_space(egui::vec2(ui.available_width(), 270.0)).1;
            let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("choose").max_rect(r));
            let lines = &self.lines;
            let c = colors();
            let out = table.view(COLS, order.len(), |i| order[i] as i64).icon(|i| if rank(&lines[order[i]]) == 0 { (Icon::Check, Some(c.ok)) } else { (Icon::Device, None) })
                .text(|i, k| { let l = &lines[order[i]]; if k == 0 { l.name.as_str().into() } else { now(l) } }).tone(|i| (lines[order[i]].result == "same").then_some(c.muted)).single().empty("Nothing has this name").show(&mut inner);
            if out.activated.is_some() { yes.set(true) }
            if let Some(l) = table.one().and_then(|i| lines.get(i as usize)) && let Some(r) = self.row(l.device_id, l.binding_id) {
                ui.add_space(2.0);
                if self.give(r, d).1 { controls::hint(ui, "The project then knows it by the name it announces, and finds it at any address."); fix.set(false) } else {
                    controls::hint(ui, &format!("The project then has the address {}. The device should always get this same address.", d.ip));
                    if d.mac.is_empty() { controls::hint(ui, "It is behind the router, so its MAC address is not known here. Set a fixed address in the device itself."); }
                    else { let mut on = fix.get(); if controls::switch(ui, &mut on, &format!("Then have the router always give it {}", d.ip)).changed() { fix.set(on) } }
                }
            }
        }, |ui| {
            let ok = table.borrow().one().is_some();
            if controls::button_with(ui, Icon::None, "Use it", controls::Tone::Primary, ok, "Select a device first").clicked() { yes.set(true) }
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        ch.fix = fix.get();
        if yes.get() && let Some(l) = ch.table.one().and_then(|i| self.lines.get(i as usize)).cloned() { let d = d.clone(); self.fix = ch.fix.then(|| crate::site::Want { ip: d.ip.clone(), mac: d.mac.clone(), name: if d.given.is_empty() { l.short().to_string() } else { d.label() } }); return self.ask_use(cx, &l, &d) }
        if stay && !no { self.choose = Some(ch) }
    }
    /// The list belongs to another project by name, but it is the same house.
    pub fn go_on(&mut self) { (self.anyway, self.when) = (true, None) }
    pub fn again(&mut self) { (self.asked, self.when) = (0, None) }
}

/// What the project device has now, in a few words.
pub fn now(l: &Line) -> Cow<'static, str> {
    match l.result.as_str() {
        "same" => match &l.now { Some(n) if *n != l.address => format!("Answers at {n}").into(), _ => "Answers there".into() },
        "moved" => format!("Answers at {} now", l.now.as_deref().unwrap_or("")).into(),
        "none" => "No address yet".into(),
        "missing" => format!("{} does not answer", l.address).into(),
        "other" => format!("Another device answers at {}", l.address).into(),
        _ if l.address.is_empty() => "Not known where it is".into(),
        _ => format!("{}, nothing found there", l.address).into(),
    }
}
fn back(v: &Value) -> Vec<Call> { v["undo"].as_array().into_iter().flatten().filter_map(|c| Some(Call::new("connections", c["op"].as_str()?, c["args"].clone()))).collect() }
pub fn count(n: usize, one: &str, many: &str) -> String { format!("{n} {}", if n == 1 { one } else { many }) }
