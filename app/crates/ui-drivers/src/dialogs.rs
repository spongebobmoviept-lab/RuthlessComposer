//! Add devices to a room, update drivers on the controller, compare two versions.
use area::{Cx, Value, json};
use crate::data::{Check, Found, Held, Library, Project, State, Used, Version, other_file};
use crate::find::used_of;
use crate::manage::{Online, online};
use c4_area_drivers::library::compare_versions;
use egui::{Context, Key, Ui};
use kit::controls::Tone;
use kit::pickers::{Item, pick};
use kit::{Column, Icon, Table, colors, controls, dialog, states};
use serde::Deserialize;
use std::cmp::Ordering;
use std::collections::HashMap;

// ---------------------------------------------------------------- add to a room

/// Adding one driver, or several at once, to a room.
pub struct Adding { pub list: Vec<(String, String)>, pub room: Option<i64>, /** One that goes to another room than the others, by its place in the list. */ pub rooms: Vec<Option<i64>>, /// Devices that announced themselves, in the order of the list: they are carried whole, so each still gets its address.
    pub found: Vec<Found>, fresh: bool }
impl Adding {
    pub fn new(list: Vec<(String, String)>, room: Option<i64>) -> Adding { Adding { rooms: vec![None; list.len()], list, room, found: vec![], fresh: true } }
    pub fn found(found: Vec<Found>) -> Adding { Adding { list: found.iter().map(|f| (f.driver.clone(), f.label().to_string())).collect(), room: None, rooms: vec![None; found.len()], found, fresh: true } }
    /// True when it should happen now.
    pub fn show(slot: &mut Option<Self>, ctx: &Context, cx: &Cx) -> Option<Adding> {
        let a = slot.as_mut()?;
        let project = cx.ops.read::<Project>("drivers", "in_project", json!({}));
        let rooms = room_items(project.value.as_deref());
        for r in a.rooms.iter_mut().chain([&mut a.room]) { if r.is_some_and(|r| !rooms.is_empty() && !rooms.iter().any(|i| i.id == r)) { *r = None } }
        let all = a.room.is_some() || a.rooms.iter().all(Option::is_some);
        let (mut yes, mut no, mut enter) = (false, false, false);
        let named = a.list.iter().all(|(_, n)| !n.trim().is_empty());
        let why = if rooms.is_empty() { "There is no room to add it to" } else if !all { "Choose a room first" } else { "Every device needs a name" };
        let ready = all && named && !rooms.is_empty();
        let n = a.list.len();
        let title = if n == 1 { "Add to a room".to_string() } else { format!("Add {n} devices") };
        // The room is not known: its list opens by itself, once the rooms are read.
        let ask_room = a.room.is_none();
        // The button says where it goes: the room may be one that was used before.
        let room = rooms.iter().find(|r| Some(r.id) == a.room).map(|r| crate::manage::short(&r.label));
        let fresh = a.fresh && (!ask_room || !rooms.is_empty());
        if fresh { a.fresh = false }
        let many = a.rooms.iter().flatten().any(|r| Some(*r) != a.room);
        let open = dialog::show(ctx, &title, if n > 1 { 560.0 } else { 460.0 }, |ui| {
            // With the room chosen the name is next: the cursor goes there, so typing and Enter finish it.
            let picked = controls::row(ui, "Room", |ui| {
                let me = ui.scope_id().with(("pick", "add-room"));
                let hit = pick(ui, "add-room", &mut a.room, &rooms, "Choose a room", 0.0);
                if fresh && ask_room && let Some(r) = ui.ctx().read_response(me) { egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r)) }
                hit
            });
            if rooms.is_empty() {
                if project.busy { controls::hint(ui, "Reading the rooms..."); }
                else if let Some(e) = &project.error { states::note(ui, Icon::Warning, &format!("The rooms could not be read: {}", e.message)); if controls::button(ui, Icon::Refresh, "Try again").clicked() { cx.ops.refresh("drivers/in_project") } }
            }
            // Several can go to different rooms: each has a room of its own, which is the one above until it is changed.
            let common = room.clone().unwrap_or_else(|| "Its room".into());
            for (i, (file, name)) in a.list.iter_mut().enumerate() {
                let r = ui.push_id(i, |ui| controls::row(ui, if n == 1 { "Name" } else if file.is_empty() { "Device" } else { file }, |ui| {
                    if n == 1 { return controls::field(ui, name, "Name of the device", 0.0) }
                    let r = controls::field(ui, name, "Name of the device", (ui.available_width() - 150.0).max(90.0));
                    pick(ui, "its-room", &mut a.rooms[i], &rooms, &common, 0.0);
                    r
                })).inner;
                // Enter in a name adds. Enter in the list of rooms only chooses the room.
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if i == 0 && (fresh && !ask_room || picked) {
                    r.request_focus();
                    let mut st = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(name.chars().count()))));
                    st.store(ui.ctx(), r.id);
                }
            }
            for (file, _) in a.list.iter().take(6) {
                if file.is_empty() { controls::hint(ui, "Its driver is looked up by what the device says of itself."); continue }
                let p = cx.ops.read::<Value>("drivers", "add_plan", json!({ "file": file }));
                let text = p.value.as_ref().and_then(|v| v["text"].as_str().map(str::to_string)).or(p.error.map(|e| e.message)).unwrap_or_else(|| "Looking for the driver...".into());
                controls::hint(ui, &if n == 1 { text } else { format!("{file}: {text}") });
            }
        }, |ui| {
            let text = match (n, &room) { (1, Some(r)) => format!("Add to {r}"), (_, Some(_)) if many => format!("Add {n} to their rooms"), (_, Some(r)) => format!("Add {n} to {r}"), (1, None) => "Add".into(), _ => format!("Add {n}") };
            yes = controls::button_with(ui, Icon::None, &text, Tone::Primary, ready, why).clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        yes |= ready && enter;
        if yes { return slot.take() }
        if no || !open { *slot = None }
        None
    }
}
pub fn room_items(p: Option<&Project>) -> Vec<Item> { p.iter().flat_map(|p| &p.rooms).map(|r| Item::new(r.id, &r.name, &r.path, Icon::Room)).collect() }

// ---------------------------------------------------------------- compare

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Diff { same: bool, changes: Vec<Change>, files: Vec<FileChange>, text: Vec<TextChange> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Change { group: String, kind: String, name: String, from: String, to: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct FileChange { name: String, kind: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct TextChange { name: String, lines: Vec<Line>, added: usize, removed: usize, cut: bool }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Line { tag: String, a: Option<u32>, b: Option<u32>, text: String }

/// Two versions next to each other. Stands in the place of the page until it is closed.
pub struct Compare { pub title: String, pub versions: Vec<(String, String)>, pub a: usize, pub b: usize, page: usize, tables: HashMap<usize, Table> }
impl Compare {
    pub fn new(title: String, versions: Vec<(String, String)>, a: usize, b: usize) -> Compare { Compare { title, versions, a, b, page: 0, tables: HashMap::new() } }
    /// False when it should close.
    pub fn show(&mut self, ui: &mut Ui, cx: &Cx) -> bool {
        const WHAT: &[Column] = &[Column::new("what", "What", 110.0), Column::new("name", "Name", 200.0), Column::new("kind", "", 80.0), Column::new("from", "Before", 260.0).grow(), Column::new("to", "After", 260.0).grow()];
        const LINES: &[Column] = &[Column::new("a", "Before", 62.0).right().unsorted(), Column::new("b", "After", 62.0).right().unsorted(), Column::new("t", "", 24.0).unsorted(), Column::new("text", "Text", 500.0).grow().unsorted()];
        let mut stay = true;
        let names: Vec<(usize, String)> = self.versions.iter().enumerate().map(|(i, v)| (i, format!("Version {}", v.0))).collect();
        let list: Vec<(usize, &str)> = names.iter().map(|(i, s)| (*i, s.as_str())).collect();
        controls::toolbar(ui, |ui| {
            stay = !(controls::button(ui, Icon::Left, "Back").clicked() || ui.input(|i| i.key_pressed(Key::Escape)));
            ui.label(&self.title);
            let mut other = controls::choice(ui, "Before", &mut self.a, &list, 150.0);
            Icon::Right.show(ui);
            other |= controls::choice(ui, "After", &mut self.b, &list, 150.0);
            if controls::icon_button(ui, Icon::Sync, "Swap").clicked() { std::mem::swap(&mut self.a, &mut self.b); other = true }
            if other { self.page = 0; self.tables.clear() }
        });
        let (Some(a), Some(b)) = (self.versions.get(self.a), self.versions.get(self.b)) else { return false };
        let Some(d) = cx.ops.read::<Diff>("drivers", "compare", json!({ "a": a.1, "b": b.1 })).show(ui, cx.ops, "Comparing...") else { return stay };
        if d.same { states::empty(ui, Icon::Ok, "No difference", "Both files have the same contents."); return stay }
        let c = colors();
        let ink = |k: &str| match k { "added" | "+" => Some(c.green), "removed" | "-" => Some(c.danger), "~" => Some(c.faint), _ => None };
        let mut pages = vec![(0, format!("What changed ({})", d.changes.len()))];
        for (i, t) in d.text.iter().enumerate() { pages.push((i + 1, format!("{} +{} -{}", t.name, t.added, t.removed))) }
        pages.push((usize::MAX, format!("Files ({})", d.files.len())));
        kit::tabs(ui, "compare", &mut self.page, &pages.iter().map(|(i, s)| (*i, s.as_str())).collect::<Vec<_>>());
        let table = self.tables.entry(self.page).or_default();
        ui.push_id(self.page, |ui| match self.page {
            0 => { let l = &d.changes; table.view(WHAT, l.len(), |r| r as i64).tone(|r| ink(&l[r].kind)).text(|r, c| match c { 0 => &l[r].group, 1 => &l[r].name, 2 => &l[r].kind, 3 => &l[r].from, _ => &l[r].to }.as_str().into()).empty("The driver describes itself the same way. Look at the changed files.").show(ui); }
            usize::MAX => { let l = &d.files; table.view(&WHAT[1..3], l.len(), |r| r as i64).tone(|r| ink(&l[r].kind)).text(|r, c| if c == 0 { l[r].name.as_str() } else { &l[r].kind }.into()).show(ui); }
            p => if let Some(t) = d.text.get(p - 1) {
                if t.cut { states::note(ui, Icon::Info, "Only the first 3000 changed lines are shown.") }
                let n = |v: Option<u32>| v.map(|v| v.to_string()).unwrap_or_default();
                let l = &t.lines;
                table.view(LINES, l.len(), |r| r as i64).tone(|r| ink(&l[r].tag)).text(|r, c| match c { 0 => n(l[r].a).into(), 1 => n(l[r].b).into(), 2 => l[r].tag.replace('~', "...").into(), _ => l[r].text.replace('\t', "  ").into() }).show(ui);
            }
        });
        stay
    }
}

// ---------------------------------------------------------------- update a driver

/// Which file goes to the controller: one of this computer by its hash, or the one of the online database.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice { Here(String), Online, /** It lies on the controller already, only the devices run an older one. */ There }

/// Put another version of one driver on the controller, for every device that uses it.
pub struct Updating {
    pub file: String,
    /// Nothing chosen by hand yet: the newest that is known is taken, also when it becomes known a moment later.
    pick: Option<Choice>,
    /// The chosen file came to this computer just now.
    pub added: bool,
    open: bool, fresh: bool,
}
pub enum Said { Go(Value), UseFile, Cancelled }

/// Everything the window says, worked out from what is known now.
#[derive(Debug, Default, PartialEq)]
pub struct Plan { pub have: String, pub pick: Option<Choice>, pub to: String, pub line: String, pub button: String, pub why: &'static str, pub choices: Vec<(Choice, String)> }
/// `known`: the online database has answered, or is still being asked, or could not be.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Known { Yes, Asking, No }

/// What Undo can do after an update.
#[derive(Clone, Debug, PartialEq)]
pub enum Back { /** The version the devices run now comes back. */ Same, /** The devices run another version than the file that lies there: that file comes back. */ File(String), /** Nothing: the version they run is neither on the controller nor on this computer. */ No }
/// `to`: the version of the chosen file. The controller's own file is always kept, but it is not always what the devices run.
pub fn way_back(have: &str, there: Option<&str>, to: &str, versions: &[Version]) -> Back {
    let Some(t) = other_file(have, there) else { return Back::Same };
    // Another file takes the place of the one there, which is kept. The very file that lies there leaves nothing to keep.
    if compare_versions(to, t).is_ne() { return Back::File(t.into()) }
    if here(have, versions) { Back::Same } else { Back::No }
}
fn here(v: &str, versions: &[Version]) -> bool { versions.iter().any(|x| x.sha.is_some() && compare_versions(&x.version, v).is_eq()) }

/// `have`: the version the devices run. `there`: the version of the file on the controller, when it is known.
pub fn plan(have: &str, versions: &[Version], online: Option<&str>, there: Option<&str>, known: Known, picked: Option<&Choice>) -> Plan {
    let sha = |v: &Version| v.sha.clone().unwrap_or_default();
    let mut choices: Vec<(Choice, String, String)> = Vec::new();
    let other = other_file(have, there);
    let mark = |v: &str| if compare_versions(v, other.unwrap_or(have)).is_eq() { ", same number as on the controller" } else if compare_versions(v, have).is_eq() { ", the devices run this version" } else { "" };
    // The online one is a choice of its own as long as this computer does not have it.
    let net = online.filter(|o| !versions.iter().any(|v| compare_versions(&v.version, o).is_eq()));
    if let Some(o) = net { choices.push((Choice::Online, o.to_string(), format!("Version {o}, from the online database{}", mark(o)))) }
    for v in versions {
        let day = if v.added.is_empty() { kit::when::secs(v.mtime).date() } else { kit::when::written(&v.added) };
        choices.push((Choice::Here(sha(v)), v.version.clone(), format!("Version {}, from this computer{}{}", v.version, if day.is_empty() { String::new() } else { format!(", {day}") }, mark(&v.version))));
    }
    if let Some(t) = other { choices.push((Choice::There, t.to_string(), format!("Version {t}, on the controller already"))) }
    choices.sort_by(|a, b| compare_versions(&b.1, &a.1).then_with(|| (b.0 == Choice::There).cmp(&(a.0 == Choice::There))));
    let pick = match picked { Some(p) => choices.iter().find(|c| c.0 == *p), None => choices.first().filter(|c| compare_versions(&c.1, have).is_gt()) };
    let (line, button, why) = match pick {
        Some((c, v, _)) => {
            let from = match c { Choice::Online => "from the online database", Choice::Here(_) => "from this computer", Choice::There => "" };
            match compare_versions(v, have) {
                o if *c == Choice::There => { let b = if o == Ordering::Less { "Go back to" } else { "Update to" }; (format!("Version {v} is on the controller already, but the devices still run version {have}. This makes them run version {v}."), format!("{b} {v}"), "") }
                Ordering::Greater => (format!("Update it to version {v}, {from}."), format!("Update to {v}"), ""),
                Ordering::Less => (format!("Go back to version {v}, {from}."), format!("Go back to {v}"), ""),
                Ordering::Equal if other.is_some() => (format!("The devices run version {v} now. This puts its file on the controller, in place of version {}.", other.unwrap_or("")), "Put this file on the controller".to_string(), ""),
                Ordering::Equal => (format!("The controller has version {v}, too. If this file is different it takes its place. If it is the same, nothing is sent."), "Put this file on the controller".to_string(), ""),
            }
        }
        None => (match known { Known::Asking => "Looking for a newer version...".to_string(), Known::No => format!("{} The online database could not be asked. If you have a newer driver file, choose it.", if versions.is_empty() { "This computer has no copy of this driver.".to_string() } else { format!("This computer has nothing newer than version {have}.") }), Known::Yes => format!("Version {have} is the newest that was found.") }, "Update".to_string(), "Choose a version first"),
    };
    Plan { have: have.into(), pick: pick.map(|c| c.0.clone()), to: pick.map(|c| c.1.clone()).unwrap_or_default(), line, button, why, choices: choices.into_iter().map(|(c, _, s)| (c, s)).collect() }
}
/// What `drivers/install` gets for a choice.
pub fn install(file: &str, c: &Choice, versions: &[Version], online: Option<&str>) -> Value {
    let mut a = json!({ "file": file, "replace": true, "confirm": true, "newest": false });
    match c {
        Choice::Here(s) => if !s.is_empty() { a["sha"] = json!(s) },
        // "The newest" may be one of this computer: then the online one has to be asked for by name.
        Choice::There => a["on_controller"] = json!(true),
        Choice::Online => if versions.iter().any(|v| online.is_some_and(|o| compare_versions(&v.version, o).is_gt())) { a["online"] = json!(true) } else { a["newest"] = json!(true) },
    }
    a
}
fn who(u: &Used) -> String {
    let n = u.used_by.len();
    let names: Vec<String> = u.used_by.iter().take(5).map(|b| if b.room.is_empty() { b.name.clone() } else { format!("{} ({})", b.name, b.room) }).collect();
    let more = if n > 5 { format!(" and {} more", n - 5) } else { String::new() };
    if u.agent { return "It is an agent.".into() }
    format!("Used by {}: {}{more}.", crate::data::count(n, "device", "devices"), names.join(", "))
}

impl Updating {
    pub fn new(file: &str) -> Updating { Updating { file: file.into(), pick: None, added: false, open: false, fresh: true } }
    /// With this file of this computer chosen already.
    pub fn to(file: &str, sha: Option<String>) -> Updating { Updating { pick: sha.map(Choice::Here), ..Updating::new(file) } }
    pub fn choose(&mut self, sha: String) { self.pick = Some(Choice::Here(sha)); self.open = false }
    /// `behind`: another window stands over it, so Enter is not for this one.
    pub fn show(slot: &mut Option<Self>, ctx: &Context, cx: &Cx, behind: bool) -> Option<(Said, String, String)> {
        let a = slot.as_mut()?;
        let project = cx.ops.read::<Project>("drivers", "in_project", json!({}));
        let lib = cx.ops.read::<Library>("drivers", "library", json!({}));
        let net = cx.ops.read::<Check>("drivers", "check_online", json!({ "files": [a.file] }));
        let held = cx.ops.read::<Held>("drivers", "controller_files", json!({}));
        let used = used_of(project.value.as_deref(), &a.file);
        let none = Vec::new();
        let versions = lib.value.as_ref().and_then(|l| l.drivers.iter().find(|e| e.file.eq_ignore_ascii_case(&a.file))).map_or(&none, |e| &e.versions);
        let on = online(net.value.as_deref(), &a.file);
        let known = match on { Online::Unknown if net.busy => Known::Asking, Online::Unknown => Known::No, _ => Known::Yes };
        let newest = on.entry().map(|e| e.version.as_str());
        let have = used.map_or("", |u| u.controller_version.as_str());
        let there = held.value.as_ref().and_then(|h| h.of(&a.file)).map(|f| f.version.as_str());
        let mut p = plan(have, versions, newest, there, known, a.pick.as_ref());
        // A file that was picked a moment ago is chosen, and the list of this computer does not have it yet.
        let reading = p.pick.is_none() && a.pick.is_some() && (lib.busy || lib.value.is_none());
        if reading { (p.line, p.why) = ("Reading the drivers on this computer...".into(), "The drivers on this computer are not read yet") }
        let ready = used.is_some() && !have.is_empty() && p.pick.is_some() && lib.value.is_some();
        let why = if used.is_none() { "The drivers of this project are not read yet" } else if have.is_empty() { State::NoNumber.why() } else { p.why };
        let (mut yes, mut no, mut from, mut moved) = (false, false, false, false);
        let open = dialog::show(ctx, "Update Driver", 520.0, |ui| {
            let Some(u) = used else {
                if project.busy || project.error.is_none() && project.value.is_none() { controls::hint(ui, "Reading the drivers of this project..."); }
                else if let Some(e) = &project.error { states::note(ui, Icon::Warning, "The project could not be read, so nothing was sent to the controller."); controls::hint(ui, &e.message); if controls::button(ui, Icon::Refresh, "Try again").clicked() { cx.ops.refresh("drivers/in_project") } }
                else { ui.label(format!("This project does not use {}.", a.file)); }
                return
            };
            if a.added { ui.label("The file is on this computer now. The controller is not changed yet."); }
            ui.label(egui::RichText::new(format!("{}  ({})", if u.name.is_empty() { &u.file } else { &u.name }, u.file)).font(kit::theme::body_medium()).color(colors().strong));
            if have.is_empty() { ui.label(State::NoNumber.why()); return }
            ui.label(format!("{} version {have}. {}", if p.choices.iter().any(|c| c.0 == Choice::There) { "The devices run" } else { "On the controller now:" }, who(u)));
            if a.added && compare_versions(&p.to, have).is_lt() { ui.label(format!("The controller has version {have}, this file is version {}.", p.to)); }
            ui.label(&p.line);
            // Nothing newer: the choices are open. Not while it is still looked for, or they would stay open for nothing.
            if p.pick.is_none() && !reading && known != Known::Asking { a.open = true }
            if !a.open { a.open = controls::link(ui, "Another version...").clicked() } else {
                egui::ScrollArea::vertical().id_salt("versions").max_height(190.0).auto_shrink([false, true]).show(ui, |ui| for (i, (c, text)) in p.choices.iter().enumerate() {
                    ui.push_id(i, |ui| if ui.radio(p.pick.as_ref() == Some(c), text).clicked() { a.pick = Some(c.clone()); moved = true });
                });
                if p.choices.is_empty() && known == Known::Yes { controls::hint(ui, "This computer has no copy of it."); }
                from = controls::button(ui, Icon::Open, "Use a file...").clicked();
            }
            if held.value.is_none() && held.error.is_some() && !held.busy { states::note(ui, Icon::Warning, &format!("The controller did not list its driver files. {}", crate::manage::NO_FILES)) }
            let n = u.used_by.len();
            let kept = match way_back(have, there, &p.to, versions) {
                // Its list of files is not known: what is kept is the file, whatever its number.
                Back::Same if held.value.is_none() => " The file that is on the controller now is kept on this computer.".to_string(),
                Back::Same => format!(" Version {have} is kept on this computer."),
                Back::File(t) => format!(" Undo puts back version {t}, the file that is on the controller now.{}", if here(have, versions) { String::new() } else { format!(" Version {have} is not on this computer.") }),
                Back::No => String::new(),
            };
            if p.pick.is_some() && way_back(have, there, &p.to, versions) == Back::No { states::note(ui, Icon::Warning, &no_way_back(have)) }
            if p.pick.is_some() { controls::hint(ui, &format!("This changes the controller for {}.{kept}", if u.agent { "this agent. It may stop for a moment".to_string() } else if n == 1 { "the device that uses it. It may stop for a moment".into() } else if n == 2 { "both devices. They may stop for a moment".into() } else { format!("all {n} devices. They may stop for a moment") })); }
        }, |ui| {
            yes = controls::button_with(ui, Icon::None, &p.button, Tone::Primary, ready, why).clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        // Enter presses the blue button. On Cancel or on a choice it does what that says.
        yes |= ready && !a.fresh && !behind && !no && !moved && !from && ctx.input(|i| i.key_pressed(Key::Enter));
        a.fresh = false;
        if yes && let Some(c) = &p.pick { let args = install(&a.file, c, versions, newest); *slot = None; return Some((Said::Go(args), p.have, p.to)) }
        if from { return Some((Said::UseFile, p.have, p.to)) }
        if (no || !open) && !behind { return Some((Said::Cancelled, p.have, p.to)) }
        None
    }
}

/// Said before an update, and after it.
pub fn no_way_back(have: &str) -> String { format!("This cannot be undone: version {have} is not on this computer.") }

/// One driver of the window that updates several.
#[derive(Clone, Debug)]
pub struct Step { pub name: String, pub from: String, pub to: String, pub users: usize, pub args: Value, pub on: bool, pub back: Back }
/// Several drivers with one question.
pub struct Many { pub top: String, pub steps: Vec<Step>, /// Files that could not be read, with the reason.
    pub bad: Vec<(String, String)>, fresh: bool }
impl Many {
    pub fn new(top: String, steps: Vec<Step>, bad: Vec<(String, String)>) -> Many { Many { top, steps, bad, fresh: true } }
    /// The newest known version of each of these drivers.
    pub fn newest(files: &[String], p: &Project, lib: Option<&Library>, check: Option<&Check>, held: Option<&Held>) -> Many {
        let steps = files.iter().filter_map(|f| {
            let u = used_of(Some(p), f)?;
            let none = Vec::new();
            let versions = lib.and_then(|l| l.drivers.iter().find(|e| e.file.eq_ignore_ascii_case(f))).map_or(&none, |e| &e.versions);
            let on = online(check, f).entry().map(|e| e.version.as_str());
            let there = held.and_then(|h| h.of(f)).map(|f| f.version.as_str());
            let plan = plan(&u.controller_version, versions, on, there, Known::Yes, None);
            Some(Step { name: u.name.clone(), from: u.controller_version.clone(), args: install(f, plan.pick.as_ref()?, versions, on), back: way_back(&u.controller_version, there, &plan.to, versions), to: plan.to, users: u.used_by.len(), on: true })
        }).collect();
        Many::new(String::new(), steps, vec![])
    }
    pub fn show(slot: &mut Option<Self>, ctx: &Context) -> Option<Vec<Value>> {
        let a = slot.as_mut()?;
        let (mut yes, mut no, mut moved) = (false, false, false);
        let n = a.steps.iter().filter(|s| s.on).count();
        let why = if a.steps.is_empty() { "This project uses none of these files" } else { "Tick a driver first" };
        // Nothing to update, only files that could not be read: that is all there is to say.
        let only_bad = a.steps.is_empty() && !a.bad.is_empty();
        let open = dialog::show(ctx, if only_bad { "Add or Update Driver or Agent" } else { "Update Drivers" }, 520.0, |ui| {
            if !a.top.is_empty() { ui.label(&a.top); }
            for (i, s) in a.steps.iter_mut().enumerate() { ui.push_id(i, |ui| { moved |= ui.checkbox(&mut s.on, format!("{}: {} to {}, {}", s.name, s.from, s.to, crate::data::count(s.users, "device", "devices"))).changed();
                match &s.back { Back::No if s.on => states::note(ui, Icon::Warning, &no_way_back(&s.from)), Back::File(t) if s.on => { controls::hint(ui, &format!("Undo puts back version {t}, the file that is on the controller now.")); } _ => {} }
            }); }
            for (f, why) in &a.bad { states::note(ui, Icon::Warning, &format!("{f} could not be read: {why}")) }
            if only_bad { controls::hint(ui, if !a.top.is_empty() { "Get what could not be read again from where it came." } else if a.bad.len() == 1 { "Nothing was added, and the controller is not changed. Get the file again from where it came." } else { "These were not added, and the controller is not changed. Get the files again from where they came." }); }
            if !a.steps.is_empty() { controls::hint(ui, "This changes the controller. The devices may stop for a moment. The files that are on the controller now are kept on this computer."); }
        }, |ui| {
            if only_bad { no = controls::primary(ui, Icon::None, "Close").clicked(); return }
            yes = controls::button_with(ui, Icon::None, &if n == 1 { "Update 1 Driver".into() } else { format!("Update {n} Drivers") }, Tone::Primary, n > 0, why).clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        yes |= n > 0 && !a.fresh && !no && !moved && ctx.input(|i| i.key_pressed(Key::Enter));
        a.fresh = false;
        if yes { return slot.take().map(|a| a.steps.into_iter().filter(|s| s.on).map(|s| s.args).collect()) }
        if no || !open { *slot = None }
        None
    }
}

// ---------------------------------------------------------------- export

/// Composer's Export Driver As: the three fields that say whose driver it is, then the folder.
pub struct Export { pub file: String, pub sha: Option<String>, was: [String; 3], now: [String; 3], read: bool, fresh: bool }
impl Export {
    pub fn new(file: String, sha: Option<String>) -> Export { Export { file, sha, was: Default::default(), now: Default::default(), read: false, fresh: true } }
    /// The arguments for the export, without the folder. Only what was changed is written into the copy.
    fn args(&self) -> Value {
        let mut a = json!({ "file": self.file });
        if let Some(s) = &self.sha { a["sha"] = json!(s) }
        for (i, k) in ["manufacturer", "model", "creator"].into_iter().enumerate() { if self.now[i].trim() != self.was[i].trim() { a[k] = json!(self.now[i].trim()) } }
        a
    }
    /// What to export, and whether this computer has to copy it from the controller first.
    pub fn show(slot: &mut Option<Self>, ctx: &Context, cx: &Cx) -> Option<(Value, bool)> {
        let a = slot.as_mut()?;
        let lib = cx.ops.read::<Library>("drivers", "library", json!({}));
        let here = lib.value.as_ref().and_then(|l| l.drivers.iter().find(|e| e.source == "file" && e.file.eq_ignore_ascii_case(&a.file)));
        if !a.read && lib.value.is_some() {
            a.was = match here {
                Some(e) => [e.manufacturer.clone(), e.model.clone(), e.creator.clone()],
                None => {
                    // Only the controller has it: it says these three itself.
                    let held = cx.ops.read::<Held>("drivers", "controller_files", json!({}));
                    if held.value.is_none() && held.error.is_none() { return None }
                    held.value.as_ref().and_then(|h| h.of(&a.file)).map(|f| [f.manufacturer.clone(), f.model.clone(), f.creator.clone()]).unwrap_or_default()
                }
            };
            (a.now, a.read) = (a.was.clone(), true);
        }
        let (mut yes, mut no, mut enter) = (false, false, false);
        let open = dialog::show(ctx, "Export Driver As", 480.0, |ui| {
            ui.label(&a.file);
            for (i, l) in ["Manufacturer", "Model", "Driver Creator"].into_iter().enumerate() {
                let r = controls::row(ui, l, |ui| controls::field(ui, &mut a.now[i], l, 0.0));
                if i == 0 && a.read && std::mem::take(&mut a.fresh) { r.request_focus() }
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            }
            controls::hint(ui, "What you change here is written into the exported file only. The driver on this computer and on the controller stays as it is.");
        }, |ui| { yes = controls::button_with(ui, Icon::None, "Choose the folder...", Tone::Primary, a.read, "Reading the drivers on this computer").clicked(); no = controls::button(ui, Icon::None, "Cancel").clicked(); });
        if a.read && (yes || enter) { let r = (a.args(), here.is_none()); *slot = None; return Some(r) }
        if no || !open { *slot = None }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(n: &str, sha: &str) -> Version { Version { version: n.into(), sha: Some(sha.into()), added: "2026-12-20".into(), ..Default::default() } }
    #[test]
    fn the_newest_is_taken_and_the_button_says_the_direction() {
        let here = [v("9", "nine"), v("7", "seven"), v("6", "six")];
        let p = plan("7", &here, Some("8"), None, Known::Yes, None);
        assert_eq!((p.pick, p.button.as_str(), p.line.as_str()), (Some(Choice::Here("nine".into())), "Update to 9", "Update it to version 9, from this computer."));
        let p = plan("7", &here[1..], Some("8"), None, Known::Yes, None);
        assert_eq!((p.pick, p.button.as_str(), p.line.as_str()), (Some(Choice::Online), "Update to 8", "Update it to version 8, from the online database."));
        // Older, and the same number.
        let p = plan("7", &here, Some("8"), None, Known::Yes, Some(&Choice::Here("six".into())));
        assert_eq!((p.button.as_str(), p.why), ("Go back to 6", ""));
        let p = plan("7", &here, Some("8"), None, Known::Yes, Some(&Choice::Here("seven".into())));
        assert_eq!(p.button, "Put this file on the controller");
        assert!(p.line.starts_with("The controller has version 7, too."));
    }
    #[test]
    fn devices_that_are_behind_the_file_are_offered_it() {
        let p = plan("7", &[v("7", "seven")], None, Some("9"), Known::No, None);
        assert_eq!((p.pick.clone(), p.button.as_str()), (Some(Choice::There), "Update to 9"));
        assert_eq!(p.line, "Version 9 is on the controller already, but the devices still run version 7. This makes them run version 9.");
        assert_eq!(install("a.c4z", &Choice::There, &[], None)["on_controller"], true);
        // Each choice says what it is: the number the devices run is not the number on the controller.
        let p = plan("4", &[v("4", "four"), v("2", "two")], None, Some("5"), Known::No, Some(&Choice::Here("four".into())));
        assert!(p.choices[1].1.ends_with(", the devices run this version") && p.choices[2].1.starts_with("Version 2,") && !p.choices[2].1.contains("controller"), "{:?}", p.choices);
        assert_eq!(p.line, "The devices run version 4 now. This puts its file on the controller, in place of version 5.");
        // The same file as everywhere else: nothing to choose.
        assert_eq!(plan("7", &[v("7", "seven")], None, Some("7"), Known::No, None).choices.len(), 1);
    }
    #[test]
    fn what_undo_can_do_is_known_before() {
        let (one, three) = ([v("1", "one")], [v("3", "three")]);
        // An ordinary update: the file there is the version they run, and is kept.
        assert_eq!(way_back("1", Some("1"), "3", &three), Back::Same);
        // The newer file lies there already: back only with the old one on this computer.
        assert_eq!((way_back("1", Some("2"), "2", &one), way_back("1", Some("2"), "2", &three)), (Back::Same, Back::No));
        // A third file takes the place of the one there: that one comes back, not what they run.
        assert_eq!(way_back("1", Some("2"), "3", &three), Back::File("2".into()));
        // Without a file there is no way back either.
        assert_eq!(way_back("1", Some("2"), "2", &[Version { version: "1".into(), ..Default::default() }]), Back::No);
    }
    #[test]
    fn nothing_newer_says_what_was_asked() {
        let here = [v("7", "seven"), v("6", "six")];
        let p = |k| plan("7", &here, None, None, k, None);
        assert_eq!((p(Known::Yes).line.as_str(), p(Known::Yes).why), ("Version 7 is the newest that was found.", "Choose a version first"));
        assert_eq!(p(Known::No).line, "This computer has nothing newer than version 7. The online database could not be asked. If you have a newer driver file, choose it.");
        assert_eq!(plan("7", &[], None, None, Known::No, None).line, "This computer has no copy of this driver. The online database could not be asked. If you have a newer driver file, choose it.");
        assert_eq!(p(Known::Asking).line, "Looking for a newer version...");
        assert!(p(Known::Yes).pick.is_none() && p(Known::Yes).choices[0].1.ends_with("same number as on the controller"));
    }
    #[test]
    fn an_export_writes_only_what_was_changed() {
        let s = |a: &str, b: &str, c: &str| [a.to_string(), b.to_string(), c.to_string()];
        let mut e = Export { was: s("Acme", "F1", ""), now: s("Acme", "F1", ""), ..Export::new("fan.c4z".into(), None) };
        assert_eq!(e.args(), json!({ "file": "fan.c4z" }));
        e.now = s("Acme", "", " Us ");
        assert_eq!(e.args(), json!({ "file": "fan.c4z", "model": "", "creator": "Us" }));
    }
    #[test]
    fn exactly_the_chosen_file_is_sent() {
        let here = [v("9", "nine"), v("6", "six")];
        assert_eq!(install("a.c4z", &Choice::Here("six".into()), &here, Some("8")), json!({ "file": "a.c4z", "replace": true, "confirm": true, "newest": false, "sha": "six" }));
        // The online one is older than one of this computer: "the newest" would send another file.
        assert_eq!(install("a.c4z", &Choice::Online, &here, Some("8")), json!({ "file": "a.c4z", "replace": true, "confirm": true, "newest": false, "online": true }));
        assert_eq!(install("a.c4z", &Choice::Online, &here[1..], Some("8")), json!({ "file": "a.c4z", "replace": true, "confirm": true, "newest": true }));
    }
}
