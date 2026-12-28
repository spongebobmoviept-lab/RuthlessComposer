//! Drivers: find one anywhere and add it, see what announced itself, keep the drivers of a
//! project up to date, and make our own.
//!
//! * `data.rs`: the answers of the ops, and one list made from library, project and database.
//! * `find.rs`, `manage.rs`, `found.rs`, `shelf.rs`, `bench.rs`: the tabs. They draw, and say what the user wants.
//!   `maker.rs` is the AI in the Workshop.
//! * `detail.rs`: the selected driver. `dialogs.rs`: pick files, add to a room, compare.
//! * This file does what is wanted: every button here ends in an op of `c4-area-drivers`.
//!
//! Other screens can send `Msg::Other { to: "drivers", what, data }`:
//! `add` `{ files: [[file, name]], room? }` (a driver dropped on a room), `find` `{ text }`,
//! `discovered` `{}`, `update` `{ file }` (its row on the list), `ask_update` `{ file }` (the window that updates it),
//! `workshop` `{}`, `library` `{}` (the Driver Library), `edit` `{ file }` (Edit Driver), `export` `{ file }` (Export Driver). A dragged driver has the kind `"driver"` and holds
//! `Vec<(file, name)>` as its data.
mod auto;
mod bench;
mod codes;
mod data;
mod detail;
mod dialogs;
mod find;
mod found;
mod maker;
mod manage;
mod shelf;

use area::Step;
use area::{Area, Call, Command, Cx, Jobs, LiveEvent, Module, Msg, Value, json, op_set};
use bench::Bench;
use data::{Found, Held, Library, Named, Project, Row, file_key};
use dialogs::{Adding, Compare, Export, Many, Said, Updating};
use egui::{Key, Modifiers, Ui};
use find::Find;
use kit::{About, Ask, Files, Icon, Size, controls, pane, split, states, toast};
use found::Discovered;
use manage::{Manage, room_of};
use std::collections::VecDeque;
use std::sync::Arc;

pub fn module() -> Module { Module::new().area(Drivers::default()).ops(op_set!(c4_area_drivers)) }

/// What the user wants done. The tabs only say it; [`Drivers::act`] does it.
pub(crate) enum Want {
    Add(String, String), AddMany(Vec<(String, String)>), AddFound(Vec<Found>, i64), Download(String), SaveHere(Vec<String>), /// Another version for the devices that use this file: the window that shows both versions first.
    Update(String), UpdateMany(Vec<String>), Install { file: String, sha: Option<String> },
    CopyOut(String, Option<String>), /// The driver itself, in the Workshop.
    Edit(String), EditCopy(String, Option<String>), Pin(String, bool), Compare { versions: Vec<(String, String)>, a: usize, b: usize },
    /// An item of the project; `true`: an agent, which has its own page.
    Item(i64, bool), /// The first tab of the pane at the right, where "Used by" stands.
    Info, /// Devices that announced themselves, and no room is chosen yet.
    AskRoom(Vec<Found>, Option<i64>), /// This device of the project is the one that was found: it gets its address.
    ThisIs(Found, Named), /// An agent, by its file and its name.
    AddAgent(String, String), /// The side with the selected driver closes.
    Close, /// A guide, in Documentation: that one, or all of a model.
    Guide(Value), GuidesOf(Value), /// A command of this page.
    Run(&'static str), Look(String), OpenFolder, NewFile, AddFiles, RemoveFile(String), Test, Put(String),
    /// Driver files that no device uses, away from the controller.
    TakeOff(Vec<String>),
    /// Another driver for this device: System Design does the swap.
    Replace(i64),
}
enum Todo { Add(Next), ThisIs { name: String, args: Value }, /// The file of an agent goes on the controller first.
    AgentFile { file: String, name: String }, /// The agent itself; what taking the file off again takes stands with it.
    Agent { file: String, name: String, put: Option<(Call, Call)>, sure: bool }, Match { found: Found, room: i64 }, Download, Save { done: usize, failed: usize }, Install { args: Value, many: bool }, CopyOut { args: Value }, Copy, /// Open for editing under its own name.
    Edit, /// Copied from the controller first, then this.
    Fetch(Box<Then>), Pin(String, bool), Import { into: Option<String> }, /// A file that was picked to be edited.
    ImportEdit, Backup, FolderAdd, FolderRemove, OpenFolder, ReleaseFirst, TakeOff(String) }
enum Then { Edit(String), Export(Value), Copy(String) }
enum Question { /** The controller warns of this one. */ Agent { file: String, name: String, put: Option<(Call, Call)> }, Install { args: Value }, Replace(Value), EditCopy(String), RemoveFile(String), NewFile, Test, TakeOff(Vec<String>) }
/// What files or a folder are picked for.
/// A device to add. For one that announced itself: `tie` is the name the controller knows it by, `key` tells it from the others.
#[derive(Clone)]
struct Next { room: i64, file: String, name: String, tie: Option<String>, /** Its address, when the controller did not hear it itself. */ at: Option<String>, key: Option<String> }
impl Next { fn new(room: i64, file: String, name: String) -> Next { Next { room, file, name, tie: None, at: None, key: None } } }
/// Several updates, one after the other.
#[derive(Default)]
struct Batch { wait: VecDeque<Value>, total: usize, done: usize, failed: Vec<(String, String)>, /** Updated, and the old version is nowhere. */ fixed: Vec<String>, /** What Undo and Redo do: all of them are one step. */ back: Vec<Call>, again: Vec<Call>, /** The files Undo puts back. */ files: Vec<String> }
/// The last update, for the link in its message.
#[derive(Clone)]
struct Last { title: String, version: String, /** How many drivers it put on the controller. */ many: usize }
enum For { Import, /** The file for the window that updates this driver. */ Use(String), CopyOut(Value), Edit, Backup, Library, Workshop, Files }

#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Tab { #[default] Project, Find, Discovered, Library, Workshop }

#[derive(Default)]
pub struct Drivers {
    tab: Tab,
    find: Find,
    found: Discovered,
    manage: Manage,
    shelf: shelf::Shelf,
    bench: Bench,
    detail: detail::Detail,
    compare: Option<Compare>,
    adding: Option<Adding>,
    picker: Option<Files<For>>,
    folders: bool,
    ask: Option<Ask<Question>>,
    jobs: Jobs<Todo>,
    /// Devices still to add: one after the other, so each answer belongs to one device.
    queue: VecDeque<Next>,
    updating: Option<Updating>,
    many: Option<Many>,
    batch: Option<Batch>,
    export: Option<Export>,
    /// The Auto Update window is open.
    auto: Option<auto::Auto>,
    /// The last picture in which this page was on screen: what is selected here counts only then.
    seen: u64,
    /// The first picture since it was opened.
    since: u64,
    /// The tab that was drawn last.
    drawn: Tab,
    /// Edit Existing Driver was chosen: it goes on when the project is read. True: chosen from another page.
    editing: Option<bool>,
    /// A driver that is on its way from the controller, to be copied; and the pictures drawn meanwhile.
    copying: Option<(String, u32)>,
    /// Copy Existing Driver was chosen with no driver selected: the next one that is selected is copied.
    copies: bool,
    /// The steps Undo and Redo would take: when one about a driver moves, the updates are counted again.
    steps: (Option<String>, Option<String>),
    recount: bool,
    /// Driver files that just came to this computer, and the ones that could not be read: what comes next depends on
    /// whether the project uses them.
    came: Option<(Vec<Came>, Vec<(String, String)>)>,
    last: Option<Last>,
    /// It is being taken back; told when it is done.
    undoing: Option<Last>,
    /// Where the files of the last import can be added, for the button in the message.
    unused: Option<(String, String)>,
    progress: Option<(u64, u64)>,
    /// The device added last: the title of its step, and for a thermostat what Redo says of the rooms that get it too.
    also: Option<(String, String)>,
    /// The device added last, for the button in the message.
    added: Option<i64>,
    /// The agent added last, for the button in the message.
    agent: Option<i64>,
}

/// One driver file that came to this computer.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
struct Came { file: String, name: String, version: String, sha: String }

/// The Driver menu as Composer has it, with Composer's own names and its key for the list of drivers. These work from
/// every page.
fn driver_menu() -> Vec<Command> {
    vec![
        Command::new("drivers.new", "Create New Driver...", Icon::Add).menu("Driver"),
        Command::new("drivers.copy", "Copy Existing Driver...", Icon::Copy).menu("Driver").about("Makes your own copy of a driver, to edit in the Workshop."),
        Command::new("drivers.workshop", "Edit Existing Driver", Icon::Edit).menu("Driver").about("Opens the selected driver in the Workshop, with its form or its Lua code."),
        Command::new("drivers.import", "Add or Update Driver or Agent...", Icon::Open).menu("Driver").about("Adds a driver file (.c4z, .c4i) to this computer. If this project uses the driver, you are asked next to update the controller."),
        Command::new("drivers.manage", "Manage Drivers and Agents", Icon::Table).menu("Driver").about("The drivers of this project with their online, local and controller versions.").key(Modifiers::COMMAND, Key::M),
        Command::new("drivers.find", "Find a Driver", Icon::Search).menu("Driver"),
        Command::new("drivers.discovered", "Discovered Devices", Icon::Network).menu("Driver").about("New devices that announced themselves on the network (SDDP)."),
        Command::new("drivers.shelf", "Driver Library", Icon::Folder).menu("Driver").about("All drivers of the online database, and which of them are on this computer. Downloads one, some or all."),
        Command::new("drivers.bench", "Make a Driver with the AI", Icon::Ai).menu("Driver").about("Opens the Workshop: say what the driver should do."),
        Command::new("drivers.import_folder", "Add Every Driver in a Folder...", Icon::Folder).menu("Driver"),
    ]
}

/// "Entry", "Entry and Office", "Entry, Office and 3 more rooms".
fn also_rooms(l: &[&str]) -> String { match l { [] => String::new(), [a] => a.to_string(), [a, b] => format!("{a} and {b}"), [a, b, c] => format!("{a}, {b} and {c}"), [a, b, rest @ ..] => format!("{a}, {b} and {} more rooms", rest.len()) } }

/// What is said after several updates; `fixed`: the files Undo cannot take back.
fn updated(n: usize, fixed: &[String]) -> String {
    let head = if n == 1 { "1 driver updated.".to_string() } else { format!("{n} drivers updated.") };
    let old = |f: &[String]| if f.len() == 1 { "its old version is".to_string() } else { "their old versions are".into() };
    match (n.saturating_sub(fixed.len()), fixed) { (0 | 1, []) => head, (_, []) => format!("{head} Undo takes all of them back together."), (0, f) => format!("{head} This cannot be undone: the old version of {} is not on this computer.", f.join(", ")), (_, f) => format!("{head} Undo takes them back together, but not {}: {} not on this computer.", f.join(", "), old(f)) }
}
/// Puts a change into Undo with the way back that its answer names. Without one it cannot be taken back, and is no step.
pub(crate) fn back_to(cx: &mut Cx, title: &str, v: &Value, again: Vec<Call>) {
    let area = again.first().map_or("drivers".to_string(), |c| c.area.clone());
    let back: Vec<Call> = v["undo"].as_array().into_iter().flatten().filter_map(|u| Some(Call::new(u["area"].as_str().unwrap_or(&area), u["op"].as_str()?, u["args"].clone()))).collect();
    if !back.is_empty() { cx.undo.push(Step { title: title.into(), back, again }) }
}
/// The agent that keeps drivers up to date.
pub(crate) const UPDATER: &str = "control4_agent_driverupdate.c4i";

impl Came { fn hash(&self) -> String { self.sha.get(..16).unwrap_or(&self.sha).to_string() } }

impl Drivers {
    fn busy(&self) -> bool { self.jobs.running(|t| !matches!(t, Todo::Pin(..))) }

    fn act(&mut self, w: Want, cx: &mut Cx, rows: &[Row], project: Option<&Project>) {
        let row = |f: &str| rows.iter().find(|r| r.id == file_key(f));
        match w {
            Want::AddMany(l) => { let room = room_of(&cx.shared.items, project).or(self.found.room); self.adding = Some(Adding::new(l, room)) }
            Want::Add(file, name) => { let room = room_of(&cx.shared.items, project).or(self.found.room); self.adding = Some(Adding::new(vec![(file, name)], room)) }
            Want::AskRoom(list, room) => { let mut a = Adding::found(list); a.room = room; self.adding = Some(a) }
            Want::ThisIs(f, x) => {
                let mut a = json!({ "id": x.id });
                match f.tie() { Some(u) => a["found"] = json!(u), None => a["address"] = json!(f.ip) }
                self.jobs.start(Todo::ThisIs { name: x.name, args: a.clone() }, cx.run("drivers", "this_is", a))
            }
            Want::AddAgent(file, name) => {
                // The agents that come with the controller are there already. A downloaded one needs its file there first.
                let there = cx.ops.read::<Held>("drivers", "controller_files", json!({})).value.is_some_and(|h| h.of(&file).is_some());
                if there || file.to_ascii_lowercase().ends_with(".c4i") { self.agent(file, name, None, false, cx) } else {
                    let here = cx.ops.read::<Library>("drivers", "library", json!({})).value.is_some_and(|l| l.drivers.iter().any(|e| e.source == "file" && e.file.eq_ignore_ascii_case(&file)));
                    let mut a = json!({ "file": file });
                    if !here { a["online"] = json!(true) }
                    self.jobs.start(Todo::AgentFile { file, name }, cx.run("drivers", "install", a))
                }
            }
            Want::Close => { self.find.table.selected.clear(); self.manage.close() }
            Want::Guide(data) => { cx.publish(Msg::Other { to: "docs", what: "open", data }); cx.publish(Msg::Show("docs")) }
            Want::GuidesOf(data) => { cx.publish(Msg::Other { to: "docs", what: "model", data }); cx.publish(Msg::Show("docs")) }
            Want::Run(id) => self.run(id, cx),
            Want::Info => self.detail.info(),
            Want::AddFound(list, room) => for f in list { let room = f.room.unwrap_or(room); self.jobs.start(Todo::Match { found: f.clone(), room }, cx.run("drivers", "match_driver", json!({ "driver": f.driver, "type": f.kind, "model": f.model, "manufacturer": f.manufacturer }))) },
            Want::Download(file) => self.jobs.start(Todo::Download, cx.run("drivers", "download", json!({ "file": file }))),
            Want::SaveHere(files) => { self.progress = None; self.jobs.start(Todo::Save { done: 0, failed: 0 }, cx.run("drivers", "save_from_controller", json!({ "files": files }))) }
            Want::Update(file) => self.updating = Some(Updating::new(&file)),
            // For a driver the project uses it is an update, with both versions shown first.
            Want::Install { file, sha } => if project.is_some_and(|p| find::used_of(Some(p), &file).is_some()) { self.updating = Some(Updating::to(&file, sha)) } else {
                let mut a = json!({ "file": file, "replace": true, "confirm": true, "newest": false });
                if let Some(s) = &sha { a["sha"] = json!(s) }
                let v = sha.as_ref().and_then(|s| row(&file)?.e.versions.iter().find(|v| v.sha.as_ref() == Some(s))).map(|v| format!("version {} of ", v.version)).unwrap_or_default();
                self.ask = Some(Ask::new("Put on the controller", format!("Put {v}{file} on the controller? This project does not use it yet. If the controller has another version, that one is kept on this computer first."), "Put on the controller", Question::Install { args: a }));
            },
            Want::UpdateMany(files) => if let Some(p) = project {
                let (lib, check) = (cx.ops.read::<Library>("drivers", "library", json!({})).value, cx.ops.read::<data::Check>("drivers", "check_online", json!({})).value);
                self.many = Some(Many::newest(&files, p, lib.as_deref(), check.as_deref(), cx.ops.read::<Held>("drivers", "controller_files", json!({})).value.as_deref()));
            },
            Want::CopyOut(file, sha) => self.export = Some(Export::new(file, sha)),
            Want::Edit(file) => self.edit(file, cx),
            Want::EditCopy(file, path) => {
                let r = row(&file);
                let Some(path) = path.or_else(|| Some(r?.e.versions.first()?.path.clone())) else { return cx.ops.refresh("drivers") };
                let name = r.map_or(file.clone(), |r| r.name().to_string());
                self.ask = Some(copy_ask(&name, path))
            }
            Want::Pin(file, on) => { data::set_mine(cx.settings, &file, on); self.jobs.start(Todo::Pin(file.clone(), on), cx.run("drivers", if on { "pin" } else { "unpin" }, json!({ "file": file }))) }
            Want::Compare { versions, a, b } => { let id = match self.tab { Tab::Find => self.find.table.one(), Tab::Project => self.manage.now().one(), _ => None };
                let name = id.and_then(|i| rows.iter().find(|r| r.id == i)).map_or("Our driver".into(), |r| r.name().to_string()); self.compare = Some(Compare::new(name, versions, a, b)) }
            Want::Item(id, agent) => cx.publish(if agent { Msg::OpenItem { area: "agents", id } } else { Msg::OpenItem { area: "system", id: project.map_or(id, |p| p.row_of(id)) } }),
            Want::Look(text) => { self.tab = Tab::Find; self.find = Find::looking(text) }
            Want::OpenFolder => self.picker = Some(Files::folder("Open a driver folder", "Open", For::Workshop)),
            Want::AddFiles => self.picker = Some(Files::many("Add files to the driver", "Add", For::Files)),
            Want::NewFile => self.ask = Some(Ask::text("New file", "Name of the file, for example lib/tools.lua", "", "Create", Question::NewFile)),
            Want::RemoveFile(n) => self.ask = Some(Ask::danger("Delete from Driver", format!("Delete {n} from the driver? The file is kept in its folder, under .removed."), "Delete", Question::RemoveFile(n))),
            Want::Test => self.ask = Some(Ask::danger("Test on the controller", "This adds the driver to a new room, runs every action and command without values, and removes the room again. It runs unproven code, so it is refused when the open project has rooms or devices. Use an empty virtual controller.", "Run the test", Question::Test)),
            Want::Put(folder) => self.jobs.start(Todo::ReleaseFirst, cx.run("drivers", "workshop_release", json!({ "folder": folder }))),
            Want::TakeOff(files) => if !files.is_empty() {
                let (what, uses) = if let [f] = &files[..] { (format!("Remove {f} from the controller?"), "No device uses it. A copy is kept on this computer, so it can be put back.") } else { (format!("Remove {} driver files from the controller: {}?", files.len(), files.join(", ")), "No device uses them. A copy of each is kept on this computer, so they can be put back.") };
                self.ask = Some(Ask::danger("Remove from the Controller", format!("{what} {uses}"), "Remove", Question::TakeOff(files)));
            }
            // System Design knows what is selected only after it has drawn once, so its command follows a few frames later.
            Want::Replace(id) => { cx.publish(Msg::OpenItem { area: "system", id: project.map_or(id, |p| p.row_of(id)) }); cx.publish(Msg::Run("system.replace".into())) }
        }
    }

    /// Finished work: say so.
    fn finish(&mut self, cx: &mut Cx) {
        for (todo, r) in self.jobs.done() {
            let v = match r {
                Ok(v) => v,
                Err(e) => {
                    match todo {
                        Todo::CopyOut { mut args } if e.code == "needs_confirm" => { args["replace"] = json!(true); self.ask = Some(Ask::danger("Copy over it", format!("{} Copy over it?", e.message), "Copy over", Question::Replace(args))) }
                        Todo::Install { args, many: true } => if let Some(b) = &mut self.batch { b.failed.push((args["file"].as_str().unwrap_or("").into(), e.message.clone())) },
                        Todo::Add(_) if !self.queue.is_empty() => { let n = self.queue.len(); self.queue.clear(); cx.error(&e); toast::warn(cx.ctx, if n == 1 { "1 more was not added.".to_string() } else { format!("{n} more were not added.") }) }
                        Todo::Agent { file, name, put, sure: false } if e.message.contains("Send confirm: true") => self.ask = Some(Ask::danger(format!("Add {name}"), format!("{} Add it?", e.message.replace(" Send confirm: true to add it.", "")), "Add it", Question::Agent { file, name, put })),
                        // Its file is on the controller already: that alone can be taken back.
                        Todo::Agent { file, put: Some((back, again)), .. } => { cx.did(format!("putting {file} on the controller"), back, again); cx.error(&e) }
                        _ => cx.error(&e),
                    }
                    continue;
                }
            };
            let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
            match todo {
                Todo::ThisIs { name, args } => {
                    cx.ok(format!("{name} has the address of this device now{}.", v["address"].as_str().map(|a| format!(": {a}")).unwrap_or_default()));
                    back_to(cx, &format!("giving {name} its address"), &v, vec![Call::new("drivers", "this_is", args)]);
                    for a in ["drivers/discovered", "connections/network"] { cx.ops.refresh(a) }
                }
                Todo::AgentFile { file, name } => {
                    // Only a file that was not there before goes away again with Undo.
                    let put = (v["added"] == true).then(|| {
                        let mut again = json!({ "file": file, "replace": true, "confirm": true });
                        if let Some(s) = v["sha"].as_str() { again["sha"] = json!(s) }
                        (Call::new("drivers", "uninstall", json!({ "file": file, "confirm": true })), Call::new("drivers", "install", again))
                    });
                    self.agent(file, name, put, false, cx)
                }
                Todo::Agent { file, name, put, sure } => {
                    let name = if t("name").is_empty() { name } else { t("name") };
                    self.agent = v["id"].as_i64();
                    let mut a = json!({ "name": name, "file": file });
                    if sure { a["confirm"] = json!(true) }
                    let mut all = v.clone();
                    let mut again = vec![Call::new("agents", "agent_add", a)];
                    let known = v["undo"].as_array().is_some_and(|u| !u.is_empty());
                    if let Some((off, on)) = put.filter(|_| known) { all["undo"].as_array_mut().into_iter().for_each(|u| u.push(json!({ "area": "drivers", "op": off.op, "args": off.args }))); again.insert(0, on); for u in all["undo"].as_array_mut().into_iter().flatten().filter(|u| u["area"].is_null()) { u["area"] = json!("agents") } }
                    back_to(cx, &format!("adding the agent {name}"), &all, again);
                    toast::ok_with(cx.ctx, format!("{name} is in the project.{}", if known { "" } else { " This one cannot be taken back with Undo." }), "Show it", "drivers.agent");
                    cx.ops.refresh("drivers/in_project");
                }
                Todo::Add(Next { room, file, name, tie, at, key }) => {
                    let id = v["id"].as_i64().unwrap_or(0);
                    self.added = Some(v["proxies"][0]["id"].as_i64().unwrap_or(id));
                    let tied = if v["address"].is_array() { ", with its address" } else { "" };
                    // The controller gives a thermostat to every room that has none: who looks for it later should not wonder.
                    let also: Vec<&str> = v["also_used_for"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    let also = if also.is_empty() { String::new() } else { format!(". The controller uses it for {} too: Connections, Rooms.", also_rooms(&also)) };
                    toast::ok_with(cx.ctx, format!("Added {name}{tied}{}{also}", match v["installed"].as_str() { Some(h) if h.starts_with("already") => String::new(), Some(h) => format!(" (driver {h})"), None => String::new() }), "Show it", "drivers.added");
                    if !also.is_empty() { toast::stay(cx.ctx, 14.0) }
                    self.also = Some((format!("adding {name}"), if also.is_empty() { String::new() } else { format!("{name} is back{also}") }));
                    // It is in the project, but something is left to do by hand: say what.
                    if let Some(n) = v["note"].as_str() { toast::warn(cx.ctx, n) }
                    // The controller cannot tell that this one is in the project now: it is remembered, so it is not added twice.
                    if tied.is_empty() && let Some(k) = key { self.found.given.insert(k, (id, name.clone())); }
                    // What the controller made along with it (a receiver's radios) goes with it when this is taken back.
                    let back = match &v["undo"][0] { u if u["op"].is_string() => Call::new(u["area"].as_str().unwrap_or("drivers"), u["op"].as_str().unwrap_or(""), u["args"].clone()), _ => Call::new("drivers", "remove_device", json!({ "id": id })) };
                    let mut again = json!({ "room": room, "name": name, "file": file });
                    if let Some(u) = tie { again["found"] = json!(u) }
                    if let Some(i) = at { again["address"] = json!(i) }
                    cx.did(format!("adding {name}"), back, Call::new("drivers", "add_device", again));
                }
                Todo::Match { found, room } => match v["file"].as_str() {
                    Some(f) => self.queue.push_back(Next { room, file: f.into(), name: found.label().to_string(), tie: found.tie().map(str::to_string), at: found.at().map(str::to_string), key: Some(found.key()) }),
                    None => {
                        // The search goes on where the driver can be picked by hand, with what is known of the device.
                        let what = if found.model.is_empty() { found.manufacturer.clone() } else { format!("{} {}", found.manufacturer, found.model) };
                        let what = what.trim().to_string();
                        toast::warn(cx.ctx, format!("No driver was found by itself for {}. Pick one here{}.", if what.is_empty() { found.label() } else { &what }, if found.ip.is_empty() { String::new() } else { format!(". Its address is {}", found.ip) }));
                        (self.tab, self.compare) = (Tab::Find, None);
                        self.find = Find::looking(what);
                        self.found.room = Some(room);
                    }
                },
                Todo::Download => cx.ok(if v["already"] == true { format!("{} version {} was on this computer already", t("file"), t("version")) } else { format!("{} version {} is on this computer. The controller is not changed.", t("file"), t("version")) }),
                Todo::Save { done, failed } => {
                    let done = done + v["saved"].as_array().map_or(0, Vec::len);
                    let failed = failed + v["failed"].as_array().map_or(0, Vec::len);
                    if let Some(left) = v["left"].as_array().filter(|l| !l.is_empty()) { self.jobs.start(Todo::Save { done, failed }, cx.run("drivers", "save_from_controller", json!({ "files": left }))); continue }
                    self.progress = None;
                    if failed > 0 { toast::warn(cx.ctx, format!("{} copied to this computer, {failed} could not be read from the controller.", data::count(done, "driver file", "driver files"))) } else { cx.ok(format!("{} copied to this computer", data::count(done, "driver file", "driver files"))) }
                }
                Todo::Install { args, many } => {
                    let file = args["file"].as_str().unwrap_or("").to_string();
                    if let Some(b) = self.batch.as_mut().filter(|_| many) { b.done += 1 }
                    if v["changed"] != true { if !many { cx.ok(format!("{file}: {}", t("result"))) } continue }
                    // Exactly the file that was there goes back.
                    let title = format!("updating {file}");
                    let sha = v["kept_sha"].as_str();
                    // Doing it again puts the same file there, not what is the newest by then.
                    let again = v["sha"].as_str().map_or(args.clone(), |s| json!({ "file": file, "sha": s, "replace": true, "confirm": true }));
                    if let Some(b) = self.batch.as_mut().filter(|_| many) {
                        // The last one that was put there is the first to go back.
                        let back = if v["added"] == true { Some(Call::new("drivers", "uninstall", json!({ "file": file, "confirm": true }))) } else { sha.map(|s| Call::new("drivers", "install", json!({ "file": file, "sha": s, "replace": true, "confirm": true }))) };
                        match back { Some(c) => { b.back.insert(0, c); b.again.push(Call::new("drivers", "install", again)); b.files.push(file.clone()) } None => b.fixed.push(file.clone()) }
                        if let Some(n) = v["note"].as_str() { toast::warn(cx.ctx, format!("{file}: {n}")) }
                        continue
                    }
                    if let Some(s) = sha {
                        cx.did(&title, Call::new("drivers", "install", json!({ "file": file, "sha": s, "replace": true, "confirm": true })), Call::new("drivers", "install", again.clone()));
                        self.last = Some(Last { title, version: t("kept_version"), many: 1 });
                    }
                    // The controller did not have it: taking that back removes it again.
                    if v["added"] == true {
                        let title = format!("putting {file} on the controller");
                        cx.did(&title, Call::new("drivers", "uninstall", json!({ "file": file, "confirm": true })), Call::new("drivers", "install", again));
                        self.last = Some(Last { title, version: String::new(), many: 1 });
                        toast::ok_with(cx.ctx, format!("{file} version {} is on the controller.", t("version")), "Undo", "drivers.undo");
                        continue
                    }
                    if let Some(n) = v["note"].as_str() { toast::warn(cx.ctx, format!("{file}: {n}")); continue }
                    let p = cx.ops.read::<Project>("drivers", "in_project", json!({})).value;
                    let n = find::used_of(p.as_deref(), &file).map_or(0, |u| u.used_by.len());
                    match sha {
                        Some(_) if n > 0 => toast::ok_with(cx.ctx, format!("{file}: version {} to {}, {}.", t("kept_version"), t("version"), data::count(n, "device", "devices")), "Undo", "drivers.undo"),
                        // The devices ran a version that is neither on the controller nor here: nothing to go back to.
                        None if n > 0 && !t("kept_version").is_empty() => toast::info(cx.ctx, format!("{file}: version {} to {}, {}. {}", t("kept_version"), t("version"), data::count(n, "device", "devices"), dialogs::no_way_back(&t("kept_version")))),
                        _ => cx.ok(format!("{file} version {} is on the controller.", t("version"))),
                    }
                }
                Todo::CopyOut { .. } => cx.ok(format!("Exported to {}", t("path"))),
                Todo::Edit => {
                    (self.tab, self.compare) = (Tab::Workshop, None);
                    self.bench.open(&t("folder"));
                    cx.publish(Msg::Show("drivers"));
                    cx.ok(format!("{} is open in the Workshop. The controller is not changed.", t("file")))
                }
                Todo::Fetch(then) => {
                    if let Some(why) = v["failed"][0]["error"].as_str() { toast::error(cx.ctx, format!("The controller did not give the file: {why}")); continue }
                    match *then { Then::Copy(f) => self.copying = Some((f, 0)), Then::Edit(f) => self.jobs.start(Todo::Edit, cx.run("drivers", "workshop_edit", json!({ "file": f }))), Then::Export(a) => self.picker = Some(Files::folder("Export Driver As", "Export here", For::CopyOut(a))) }
                }
                Todo::ImportEdit => match (v["added"][0]["file"].as_str(), v["failed"][0]["error"].as_str()) { (Some(f), _) => self.edit(f.to_string(), cx), (_, why) => toast::error(cx.ctx, format!("The file could not be read: {}", why.unwrap_or("it is not a driver"))) },
                Todo::Copy | Todo::OpenFolder => { self.tab = Tab::Workshop; self.bench.open(&t("folder")); cx.ok("Open in the workshop") }
                Todo::Pin(file, on) => {
                    let (back, a) = (if on { ["unpin", "pin"] } else { ["pin", "unpin"] }, json!({ "file": file }));
                    cx.ok(if on { "Added to My Drivers" } else { "Removed from My Drivers" });
                    cx.did(format!("{} {file} {} My Drivers", if on { "adding" } else { "removing" }, if on { "to" } else { "from" }), Call::new("drivers", back[0], a.clone()), Call::new("drivers", back[1], a));
                }
                Todo::Import { into } => {
                    let list: Vec<Came> = serde_json::from_value(v["added"].clone()).unwrap_or_default();
                    let bad: Vec<(String, String)> = v["failed"].as_array().into_iter().flatten().map(|f| { let p = f["path"].as_str().unwrap_or(""); let n = p.rsplit(['/', '\\']).next().unwrap_or(p); let why = f["error"].as_str().unwrap_or(""); (n.to_string(), why.strip_prefix(n).and_then(|w| w.strip_prefix(": ")).unwrap_or(why).to_string()) }).collect();
                    match (into, self.updating.as_mut()) {
                        // Picked in the window that updates a driver: it is the choice there now.
                        (Some(f), Some(u)) if u.file == f => match (list.first(), bad.first()) { (Some(c), _) => u.choose(c.hash()), (None, Some((f, why))) => toast::error(cx.ctx, format!("{f} could not be read: {why}")), _ => {} },
                        _ => self.came = Some((list, bad)),
                    }
                }
                Todo::Backup => if v["complete"] == true { cx.ok(format!("{} files copied and checked in {}", v["files"], t("path"))) } else { toast::error(cx.ctx, format!("The backup is not complete: {} files could not be copied. See manifest.json in {}.", v["failed"].as_array().map_or(0, Vec::len), t("path"))) },
                Todo::FolderAdd => cx.ok("This folder is searched too"),
                Todo::FolderRemove => cx.ok("This folder is not searched any more. No file was removed."),
                Todo::TakeOff(file) => {
                    self.manage.forget(&file);
                    cx.ok(format!("{file} was removed from the controller. A copy is kept on this computer."));
                    // Exactly the copy that was kept goes back.
                    let mut back = json!({ "file": file });
                    if let Some(s) = v["kept_sha"].as_str() { back["sha"] = json!(s) }
                    cx.did(format!("removing {file} from the controller"), Call::new("drivers", "install", back), Call::new("drivers", "uninstall", json!({ "file": file, "confirm": true })));
                }
                Todo::ReleaseFirst => {
                    let (f, ver, sha) = (t("file"), t("version"), v["sha"].as_str().map(str::to_string));
                    let used = find::used_of(cx.ops.read::<Project>("drivers", "in_project", json!({})).value.as_deref(), &f).is_some();
                    if used { let mut u = Updating::to(&f, sha); u.added = true; self.updating = Some(u) }
                    else { let mut a = json!({ "file": f, "replace": true, "confirm": true }); if let Some(s) = sha { a["sha"] = json!(s) } self.ask = Some(Ask::new("Put on the controller", match v["note"].as_str() { Some(n) => format!("{n} Put it on the controller now?"), None => format!("Version {ver} of {f} is built and on this computer. Put it on the controller now?") }, "Put on the controller", Question::Install { args: a })) }
                }
            }
        }
        if !self.jobs.running(|t| matches!(t, Todo::Add(_))) && let Some(n) = self.queue.pop_front() { self.add(n, cx) }
        self.next_update(cx);
        self.what_next(cx);
        if toast::pressed(cx.ctx, "drivers.added") && let Some(id) = self.added { cx.publish(Msg::OpenItem { area: "system", id }) }
        if toast::pressed(cx.ctx, "drivers.agent") && let Some(id) = self.agent { cx.publish(Msg::OpenItem { area: "agents", id }) }
        if toast::pressed(cx.ctx, "drivers.agent_add") && let Some((f, n)) = self.unused.take() { self.act(Want::AddAgent(f, n), cx, &[], None) }
        if toast::pressed(cx.ctx, "drivers.add") && let Some((f, n)) = self.unused.take() { let p = cx.ops.read::<Project>("drivers", "in_project", json!({})).value; self.adding = Some(Adding::new(vec![(f, n)], room_of(&cx.shared.items, p.as_deref()).or(self.found.room))) }
        // The link takes back this one step, and only while it is still the last one.
        if toast::pressed(cx.ctx, "drivers.undo") && let Some(l) = self.last.clone() {
            if cx.undo.next_undo() == Some(l.title.as_str()) && !cx.undo.busy() { cx.undo.undo(cx.ops); self.undoing = Some(l) } else { toast::info(cx.ctx, "Something else was changed since. Use Edit, Undo History.") }
        }
        if self.undoing.is_some() && !cx.undo.busy() && let Some(l) = self.undoing.take() && cx.undo.next_redo() == Some(l.title.as_str()) { cx.ok(if l.many > 1 { format!("The old files of {} drivers are back on the controller.", l.many) } else if l.version.is_empty() { "The driver file is off the controller again.".to_string() } else { format!("The old driver file, version {}, is back on the controller.", l.version) }) }
    }
    /// A copy of this driver, wherever it is: one that is not on this computer comes here first.
    fn copy(&mut self, r: Row, cx: &mut Cx) {
        let f = r.e.file.clone();
        if r.here.is_some() { return self.act(Want::EditCopy(f, None), cx, &[r], None) }
        let job = if r.used.is_some() || r.online.is_none() { cx.run("drivers", "save_from_controller", json!({ "files": [f] })) } else { cx.run("drivers", "download", json!({ "file": f })) };
        self.jobs.start(Todo::Fetch(Box::new(Then::Copy(f))), job)
    }
    /// Edit Driver: the driver itself, not a copy. One that only the controller has comes to this computer first.
    fn edit(&mut self, file: String, cx: &Cx) {
        let here = cx.ops.read::<Library>("drivers", "library", json!({})).value.is_some_and(|l| l.drivers.iter().any(|e| e.source == "file" && e.file.eq_ignore_ascii_case(&file)));
        if here { self.jobs.start(Todo::Edit, cx.run("drivers", "workshop_edit", json!({ "file": file }))) } else { self.jobs.start(Todo::Fetch(Box::new(Then::Edit(file.clone()))), cx.run("drivers", "save_from_controller", json!({ "files": [file] }))) }
    }
    /// The driver Edit Existing Driver is for: the one selected here, else that of the device selected on another page.
    /// Chosen from the menu of another page, the device there is what is meant.
    fn meant(&self, cx: &Cx, came: bool, p: Option<&Project>) -> Option<String> {
        let here = self.chosen(cx).filter(|r| r.here.is_some() || r.used.is_some()).map(|r| r.e.file);
        let there = cx.shared.items.first().and_then(|id| driver_of(p?, *id));
        if came { there.or(here) } else { here.or(there) }
    }
    /// The notice in the status bar: how many updates wait. False while it is not known yet.
    fn count(&mut self, cx: &mut Cx) -> bool {
        let p = cx.ops.read::<Project>("drivers", "in_project", json!({}));
        let check = cx.ops.read::<data::Check>("drivers", "check_online", json!({}));
        let Some(l) = &p.value else { return p.error.is_some() };
        if check.value.is_none() && check.error.is_none() { return false }
        // The page counts the files that wait on the controller as well: the same number has to stand in both places.
        let held = cx.ops.read::<Held>("drivers", "controller_files", json!({}));
        if held.value.is_none() && held.error.is_none() { return false }
        match manage::updates(l, check.value.as_deref(), held.value.as_deref()).len() {
            0 => { cx.shared.notes.remove("drivers"); }
            n => { cx.shared.notes.insert("drivers", if n == 1 { "1 driver update is waiting".into() } else { format!("{n} driver updates are waiting") }); }
        }
        !p.busy && !check.busy && !held.busy
    }
    fn add(&mut self, n: Next, cx: &Cx) {
        let mut a = json!({ "room": n.room, "name": n.name, "file": n.file, "install": true });
        // A device that announced itself is tied to its address in the same go, as Composer does.
        if let Some(u) = &n.tie { a["found"] = json!(u) }
        else if let Some(i) = &n.at { a["address"] = json!(i) }
        self.jobs.start(Todo::Add(n), cx.run("drivers", "add_device", a))
    }
    fn agent(&mut self, file: String, name: String, put: Option<(Call, Call)>, sure: bool, cx: &Cx) {
        let mut a = json!({ "name": name, "file": file });
        if sure { a["confirm"] = json!(true) }
        self.jobs.start(Todo::Agent { file, name, put, sure }, cx.run("agents", "agent_add", a))
    }
    fn install(&mut self, args: Value, many: bool, cx: &Cx) { self.jobs.start(Todo::Install { args: args.clone(), many }, cx.run("drivers", "install", args)) }
    /// Several updates go one after the other: the controller tells its devices about one before the next one comes.
    fn next_update(&mut self, cx: &mut Cx) {
        if self.batch.is_none() || self.jobs.running(|t| matches!(t, Todo::Install { .. })) { return }
        let next = self.batch.as_mut().and_then(|b| b.wait.pop_front());
        if let Some(a) = next { return self.install(a, true, cx) }
        let Some(b) = self.batch.take() else { return };
        let bad: Vec<String> = b.failed.iter().map(|(f, why)| format!("{f} ({why})")).collect();
        // All of them are one step: one press takes back what one press did.
        let undo = !b.back.is_empty();
        if undo {
            let title = match &b.files[..] { [f] => format!("updating {f}"), l => format!("updating {} drivers", l.len()) };
            self.last = Some(Last { title: title.clone(), version: String::new(), many: b.files.len().max(2) });
            cx.undo.push(Step { title, back: b.back, again: b.again });
        }
        if bad.is_empty() { toast::info(cx.ctx, updated(b.done, &b.fixed)) } else { toast::error(cx.ctx, format!("{} updated. Not updated: {}.", b.done, bad.join(", "))) }
        if undo { toast::and(cx.ctx, if b.files.len() > 1 { "Undo all of them" } else { "Undo" }, "drivers.undo") }
    }
    /// Files came to this computer: where the project uses one, the controller is next. Where it does not, say so.
    fn what_next(&mut self, cx: &mut Cx) {
        let Some((list, bad)) = &self.came else { return };
        let project = cx.ops.read::<Project>("drivers", "in_project", json!({}));
        let (lib, held) = (cx.ops.read::<Library>("drivers", "library", json!({})).value, cx.ops.read::<Held>("drivers", "controller_files", json!({})).value);
        let n = list.iter().map(|c| c.file.to_ascii_lowercase()).collect::<std::collections::BTreeSet<_>>().len();
        let Some(p) = project.value else {
            if project.busy || project.error.is_none() { return }
            toast::warn(cx.ctx, format!("{} on this computer now. The project could not be read, so nothing was sent to the controller.", if n == 1 { "The driver file is".to_string() } else { format!("{n} driver files are") }));
            self.came = None;
            return
        };
        // The newest of each file the project uses. What is built into the controller has no number, and is not updated here.
        let mut used: Vec<(&Came, &data::Used)> = Vec::new();
        for c in list { if let Some(u) = find::used_of(Some(&p), &c.file).filter(|u| !u.controller_version.is_empty()) { match used.iter_mut().find(|(_, x)| x.file == u.file) { Some(x) => if data::newer(&c.version, &x.0.version) { x.0 = c }, None => used.push((c, u)) } } }
        match (&used[..], &bad[..], &list[..]) {
            ([(c, u)], [], _) if n == 1 => {
                let mut w = Updating::to(&u.file, Some(c.hash()));
                w.added = true;
                self.updating = Some(w);
                (self.tab, self.compare) = (Tab::Project, None);
                self.manage.look_at(file_key(&u.file));
            }
            ([], [], [c, ..]) if n == 1 => {
                (self.tab, self.compare) = (Tab::Find, None);
                self.find = Find::looking(c.file.clone());
                self.find.table.select(file_key(&c.file));
                let agent = cx.ops.read::<Library>("drivers", "library", json!({})).value.is_some_and(|l| l.drivers.iter().any(|e| e.agent && e.file.eq_ignore_ascii_case(&c.file)));
                let text = format!("{} version {} is on this computer. {}", c.file, c.version, if find::used_of(Some(&p), &c.file).is_some() { "On the controller it is built in." } else { "This project does not use it." });
                self.unused = Some((c.file.clone(), if c.name.is_empty() { c.file.clone() } else { c.name.clone() }));
                if agent { toast::ok_with(cx.ctx, text, "Add it to the project", "drivers.agent_add") } else { toast::ok_with(cx.ctx, text, "Add to a room...", "drivers.add") }
            }
            ([], [], _) => cx.ok(format!("{n} driver files are on this computer. This project uses none of them.")),
            _ => {
                let steps = used.iter().map(|(c, u)| dialogs::Step { name: u.name.clone(), from: u.controller_version.clone(), to: c.version.clone(), users: u.used_by.len(), on: data::newer(&c.version, &u.controller_version), args: dialogs::install(&u.file, &dialogs::Choice::Here(c.hash()), &[], None),
                    back: dialogs::way_back(&u.controller_version, held.as_ref().and_then(|h| h.of(&u.file)).map(|f| f.version.as_str()), &c.version, lib.as_ref().and_then(|l| l.drivers.iter().find(|e| e.file.eq_ignore_ascii_case(&u.file))).map_or(&[], |e| &e.versions[..])) }).collect();
                let top = match n { 0 => String::new(), 1 => "1 driver file is on this computer now. The controller is not changed yet.".into(), n => format!("{n} driver files are on this computer now. The controller is not changed yet.") };
                self.many = Some(Many::new(top, steps, bad.clone()));
            }
        }
        self.came = None;
    }
    fn import(&mut self, paths: Vec<String>, cx: &Cx) { self.jobs.start(Todo::Import { into: None }, cx.run("drivers", "import", json!({ "paths": paths }))) }

}

impl Drivers {
    /// The driver that is selected on the page.
    fn chosen(&self, cx: &Cx) -> Option<Row> {
        match self.tab {
            Tab::Find => self.find.table.one().and_then(|i| self.find.row(i)).cloned(),
            Tab::Project => { let id = self.manage.now().one()?; data::mark(data::merge(cx.ops.read::<Library>("drivers", "library", json!({})).value.as_deref(), cx.ops.read::<Project>("drivers", "in_project", json!({})).value.as_deref(), &[]), &data::mine(cx)).into_iter().find(|r| r.id == id) }
            _ => None,
        }
    }
}
const FIND: About = About {
    icon: Icon::Search, title: "Find a Driver", what: "Looks for a driver on this computer, in this house and in the online database at the same time.",
    when: "When something is put in that did not announce itself.", example: "Type the maker and the model, double-click the driver and choose the room.",
    get: "The device in its room, with the driver on the controller. A copy of the file stays on this computer.",
};
fn copy_ask(name: &str, path: String) -> Ask<Question> {
    Ask::text("Copy Existing Driver", "Name of the copy. It becomes a driver of its own, next to the original.", format!("My {name}"), "Copy", Question::EditCopy(path))
}
/// The driver file of a row in System Design. A device and its first part are one row there: the device's own driver is
/// meant, not the building block of the part.
fn driver_of(p: &Project, id: i64) -> Option<String> {
    let by = |f: &dyn Fn(&data::By) -> bool| p.drivers.iter().find(|d| !d.agent && d.used_by.iter().any(f)).map(|d| d.file.clone());
    by(&|b| b.shown == id && b.id != id).or_else(|| by(&|b| b.id == id))
}
/// The agent that keeps drivers up to date by itself, when the project has it.
fn auto_update(cx: &Cx) -> Option<i64> { find::used_of(cx.ops.read::<Project>("drivers", "in_project", json!({})).value.as_deref(), UPDATER)?.used_by.first().map(|b| b.id) }

impl Area for Drivers {
    fn key(&self) -> &'static str { "drivers" }
    fn name(&self) -> &'static str { "Drivers" }
    fn icon(&self) -> Icon { Icon::AreaDrivers }
    fn order(&self) -> i32 { 70 }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let now = cx.ctx.cumulative_pass_nr();
        // Opened, another tab, or somebody comes back from another program: a file copied into a folder by hand since is in the list then.
        let back = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true))));
        if now.saturating_sub(self.seen) > 2 { self.since = now }
        let other = std::mem::replace(&mut self.drawn, self.tab) != self.tab;
        if self.since == now || back || other { cx.ops.refresh("drivers/library") }
        self.seen = now;
        let library = cx.ops.read::<Library>("drivers", "library", json!({}));
        let project = cx.ops.read::<Project>("drivers", "in_project", json!({}));
        let (lib, pro): (Option<Arc<Library>>, Option<Arc<Project>>) = (library.value.clone(), project.value.clone());
        // What the controller holds, also of files that no device uses. Without its file service this stays unknown.
        // Asked only where it is shown: on the list of the project, and for a driver that is selected.
        let wanted = match self.tab { Tab::Project => true, Tab::Find => !self.find.table.selected.is_empty(), _ => false };
        let held: Option<Arc<Held>> = if wanted { cx.ops.read::<Held>("drivers", "controller_files", json!({})).value } else { None };
        // Files dropped on the window go the way of the ones that are picked.
        let dropped: Vec<String> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().into_owned()).filter(|p| !p.is_empty()).collect());
        if !dropped.is_empty() && self.picker.is_none() { self.import(dropped, cx) }
        // Said on every page, until this list finds nothing to update any more.
        if self.tab == Tab::Project { self.count(cx); }
        let mut run = None;
        controls::pane_title(ui, "Drivers", |ui| {
            if controls::button(ui, Icon::Open, "Add or Update Driver or Agent...").clicked() { run = Some("drivers.import") }
            if let Some(b) = &self.batch { controls::hint(ui, &format!("{} of {}", (b.total - b.wait.len()).max(1), b.total)); }
            // The controller takes some seconds for it: nobody presses twice when it is said.
            if cx.undo.busy() { states::busy(ui); controls::hint(ui, "Undo or Redo is running..."); }
            else if self.busy() { states::busy(ui); if let Some((d, n)) = self.progress { controls::hint(ui, &format!("{d} of {n}")); } }
        });
        if let Some(id) = run { self.run(id, cx) }
        if let Some(c) = &mut self.compare { if !c.show(ui, cx) { self.compare = None } return }
        kit::tabs(ui, "drivers", &mut self.tab, &[(Tab::Project, "Manage Drivers and Agents"), (Tab::Find, "Find a Driver"), (Tab::Discovered, "Discovered"), (Tab::Library, "Driver Library"), (Tab::Workshop, "Workshop")]);
        let busy = self.busy() || cx.undo.busy();
        let mut want = None;
        match self.tab {
            Tab::Find | Tab::Project => {
                // In a small window the list gets the room: its versions are what it is for.
                let small = ui.available_width() < 960.0;
                // The side with the driver is there when one is selected, and not before. The list is the same one either way:
                // the second click of a double-click, and a key, still reach it.
                let shut = if self.tab == Tab::Find { &self.find.table } else { self.manage.now() }.selected.is_empty();
                let [main, side] = if shut { let r = ui.available_rect_before_wrap(); ui.advance_cursor_after_rect(r); [r, egui::Rect::NOTHING] } else { split::columns(ui, if small { "drivers.find.small" } else { "drivers.find" }, [Size::Rest(420.0), Size::Fixed(if small { 292.0 } else { 402.0 }, 250.0)]) };
                let list = self.tab == Tab::Find;
                pane(ui, main, |ui| {
                    if list {
                        if self.copies { ui.horizontal(|ui| { ui.add_space(8.0); Icon::Copy.show_with(ui, kit::sizes().icon, kit::colors().accent); ui.label("Click the driver you want a copy of."); if controls::link(ui, "Not now").clicked() { self.copies = false } }); } else { FIND.line(ui) }
                        if lib.is_none() && let Some(e) = library.error.as_ref().filter(|_| !library.busy) { states::note(ui, Icon::Warning, &e.message) }
                        if pro.is_none() && let Some(e) = project.error.as_ref().filter(|_| !project.busy) {
                            states::note(ui, Icon::Warning, &format!("The project could not be read, so its drivers and rooms are missing here: {}", e.message));
                            ui.horizontal(|ui| { ui.add_space(8.0); if controls::button(ui, Icon::Refresh, "Try again").clicked() { cx.ops.refresh("drivers/in_project") } });
                        }
                        want = self.find.show(ui, cx, lib.as_ref(), pro.as_ref(), held.as_deref())
                    } else { want = self.manage.show(ui, cx, busy) }
                });
                if !shut { pane(ui, side, |ui| {
                    let table = if list { &self.find.table } else { self.manage.now() };
                    // A file that only the controller has is not in the library or the project: it is shown as the controller describes it.
                    let check = if list { None } else { cx.ops.read::<data::Check>("drivers", "check_online", json!({})).value };
                    let row = table.one().and_then(|id| if list { self.find.row(id).cloned() } else { data::mark(data::merge(lib.as_deref(), pro.as_deref(), &[]), &data::mine(cx)).into_iter().find(|r| r.id == id).map(|mut r| { r.online = manage::online(check.as_deref(), &r.e.file).entry().map(|e| e.version.clone()); r }).or_else(|| held.iter().flat_map(|h| &h.files).find(|f| file_key(&f.file) == id).map(data::held_row)) });
                    match row {
                        Some(r) => { let w = self.detail.show(ui, cx, &r, pro.as_deref(), held.as_deref(), busy, !list); want = want.take().or(w) }
                        None if table.selected.len() > 1 => {
                            let n = table.selected.len();
                            // The button stands with the words, in the middle: under them it was pushed out of the pane.
                            let l: Vec<(String, String)> = if list { self.find.rows.iter().filter(|r| self.find.table.selected.contains(&r.id) && r.can_add()).map(|r| (r.e.file.clone(), r.name().to_string())).collect() } else { vec![] };
                            let title = format!("{n} drivers selected");
                            if l.is_empty() { states::empty(ui, Icon::List, &title, if list { "These are agents. Add them one at a time." } else if self.manage.on_unused() { "Remove them from the controller with the button above the list." } else { "Update them with the button above the list, or copy them to this computer with the one under it." }) }
                            else if states::offer(ui, Icon::List, &title, "Drag them onto a room in System Design, or add them all here.", &[(Icon::Add, &format!("Add {} to a room", l.len()))]) == Some(0) {
                                let room = room_of(&cx.shared.items, pro.as_deref()).or(self.found.room);
                                self.adding = Some(Adding::new(l, room));
                            }
                        }
                        None => {}
                    }
                }); }
            }
            Tab::Discovered => { if self.found.room.is_none() { self.found.room = room_of(&cx.shared.items, pro.as_deref()) } want = self.found.show(ui, cx, busy) }
            Tab::Library => want = self.shelf.show(ui, cx),
            Tab::Workshop => want = self.bench.show(ui, cx, lib.as_deref()),
        }
        // Copy Existing Driver goes on by itself with the driver that was clicked.
        if self.copies && self.tab != Tab::Find { self.copies = false }
        if self.copies && !busy && let Some(r) = self.chosen(cx) { self.copies = false; self.copy(r, cx) }
        if let Some(w) = want { let rows = data::merge(lib.as_deref(), pro.as_deref(), &[]); self.act(w, cx, &rows, pro.as_deref()) }
    }
    /// What stands over the page: its windows, and what a finished job says. With nothing open it asks
    /// for the short list My Drivers only, which is one small file of this computer.
    /// It draws over any page, so that a window asked for from another page can open there (see `ask_update`).
    fn over(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        self.finish(cx);
        self.bench.save_form(cx);
        self.shelf.over(ctx, cx);
        // System Design shows My Drivers too: what an AI put on it is there before this page was ever opened.
        if let Some(p) = &cx.ops.read::<data::Pins>("drivers", "pins", json!({})).value { data::take_pins(cx.settings, &p.pins) }
        if let Some((f, n)) = &mut self.copying {
            *n += 1;
            let l = cx.ops.read::<Library>("drivers", "library", json!({}));
            let e = l.value.as_ref().and_then(|l| l.drivers.iter().find(|e| e.source == "file" && e.file.eq_ignore_ascii_case(f)));
            if let Some((e, v)) = e.and_then(|e| Some((e, e.versions.first()?))) {
                self.ask = Some(copy_ask(&e.name, v.path.clone()));
                self.copying = None;
            } else if *n > 600 { self.copying = None; toast::error(cx.ctx, "The driver is on this computer now. Choose Copy Existing Driver again.") }
        }
        if let Some(came) = self.editing {
            let p = cx.ops.read::<Project>("drivers", "in_project", json!({}));
            if p.value.is_some() || p.error.is_some() && !p.busy {
                self.editing = None;
                match self.meant(cx, came, p.value.as_deref()) { Some(f) => self.edit(f, cx), None => self.picker = Some(Files::open("Edit Existing Driver", "Edit", For::Edit).kind("Drivers", &["c4z", "c4i"]).help("Or select a driver or a device first. Drivers you made yourself are on the Workshop tab.")) }
            }
        }
        // A driver was updated, or that was taken back, from any page: the notice counts again.
        let now = (cx.undo.next_undo().map(str::to_string), cx.undo.next_redo().map(str::to_string));
        if now != self.steps && !cx.undo.busy() {
            let about = |s: &Option<String>| s.as_ref().is_some_and(|t| t.starts_with("updating "));
            self.recount |= [&now.0, &now.1, &self.steps.0, &self.steps.1].into_iter().any(about) && cx.shared.notes.contains_key("drivers");
            // The device added last was taken back, or is there again.
            if let Some((title, text)) = &self.also {
                let is = |s: &Option<String>| s.as_ref() == Some(title);
                if is(&self.steps.1) && is(&now.0) && !text.is_empty() { toast::info(cx.ctx, text.clone()) }
                // Taken back: "Show it" would lead to nothing, also after Redo, which makes a new device.
                if is(&self.steps.0) && is(&now.1) { toast::unlink(cx.ctx, "drivers.added") }
            }
            self.steps = now;
        }
        if self.recount && self.count(cx) { self.recount = false }
        if let Some(a) = &mut self.auto { let id = auto_update(cx); if !a.show(ctx, cx, id) { self.auto = None } }
        if let Some((args, fetch)) = Export::show(&mut self.export, ctx, cx) {
            if fetch { let f = args["file"].clone(); self.jobs.start(Todo::Fetch(Box::new(Then::Export(args))), cx.run("drivers", "save_from_controller", json!({ "files": [f] }))) } else { self.picker = Some(Files::folder("Export Driver As", "Export here", For::CopyOut(args))) }
        }
        if let Some(a) = Adding::show(&mut self.adding, ctx, cx) && let Some(room) = a.room.or_else(|| a.rooms.iter().flatten().next().copied()) {
            self.found.room = Some(room);
            let rooms = a.rooms;
            if a.found.is_empty() { self.queue.extend(a.list.into_iter().zip(rooms).map(|((f, n), r)| Next::new(r.unwrap_or(room), f, n.trim().to_string()))) }
            else { let list = a.found.into_iter().zip(a.list).zip(rooms).map(|((f, (_, n)), r)| Found { name: n.trim().to_string(), room: r, ..f }).collect(); self.act(Want::AddFound(list, room), cx, &[], None) }
        }
        let behind = self.picker.is_some() || self.ask.is_some();
        match Updating::show(&mut self.updating, ctx, cx, behind) {
            Some((Said::Go(args), ..)) => self.install(args, false, cx),
            Some((Said::UseFile, ..)) => if let Some(u) = &self.updating { self.picker = Some(Files::open(&format!("Use a file for {}", u.file), "Use this file", For::Use(u.file.clone())).kind("Drivers", &["c4z", "c4i"])) },
            Some((Said::Cancelled, have, to)) => if let Some(u) = self.updating.take() && u.added && !to.is_empty() { toast::info(cx.ctx, format!("Not updated. The controller still has version {have}. Version {to} is kept on this computer.")) },
            None => {}
        }
        if let Some(list) = Many::show(&mut self.many, ctx) { self.batch = Some(Batch { total: list.len(), wait: list.into(), ..Batch::default() }); self.next_update(cx) }
        if let Some((what, paths)) = Files::show(&mut self.picker, ctx) {
            let paths: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let first = paths[0].clone();
            match what {
                For::Import => self.import(paths, cx),
                For::Use(file) => {
                    let name = first.rsplit(['/', '\\']).next().unwrap_or(&first).to_string();
                    if name.eq_ignore_ascii_case(&file) { self.jobs.start(Todo::Import { into: Some(file) }, cx.run("drivers", "import", json!({ "paths": [first] }))) } else { toast::warn(cx.ctx, format!("{name} is another driver. This window updates {file}.")) }
                }
                For::Files => self.bench.add_files(&paths, cx),
                For::Backup => self.jobs.start(Todo::Backup, cx.run("drivers", "library_backup", json!({ "to": first }))),
                For::Library => self.jobs.start(Todo::FolderAdd, cx.run("drivers", "folder_add", json!({ "path": first }))),
                For::Workshop => self.jobs.start(Todo::OpenFolder, cx.run("drivers", "workshop_add", json!({ "folder": first }))),
                For::CopyOut(mut a) => { a["to"] = json!(first); self.jobs.start(Todo::CopyOut { args: a.clone() }, cx.run("drivers", "export_as", a)) }
                For::Edit => self.jobs.start(Todo::ImportEdit, cx.run("drivers", "import", json!({ "paths": [first] }))),
            }
        }
        if let Some((q, text)) = Ask::show(&mut self.ask, ctx) {
            match q {
                Question::Agent { file, name, put } => self.agent(file, name, put, true, cx),
                Question::Install { args } => self.install(args, false, cx),
                Question::Replace(a) => self.jobs.start(Todo::CopyOut { args: a.clone() }, cx.run("drivers", "export_as", a)),
                Question::EditCopy(path) => self.jobs.start(Todo::Copy, cx.run("drivers", "workshop_copy", json!({ "path": path, "name": text }))),
                Question::RemoveFile(n) => self.bench.remove_file(&n, cx),
                Question::NewFile => self.bench.add_empty(&text, cx),
                Question::Test => self.bench.test(cx),
                Question::TakeOff(files) => for f in files { self.jobs.start(Todo::TakeOff(f.clone()), cx.run("drivers", "uninstall", json!({ "file": f, "confirm": true }))) },
            }
        }
        if self.folders {
            let (mut add, mut gone, mut close) = (false, None, false);
            let library = cx.ops.read::<Library>("drivers", "library", json!({})).value;
            let mut again = false;
            let open = kit::dialog::show(ctx, "Driver Folders", 560.0, |ui| {
                controls::hint(ui, "Drivers are looked for in these folders. Removing one from this list deletes no file.");
                for r in library.iter().flat_map(|l| &l.roots) { controls::card(ui, "", |ui| ui.horizontal(|ui| {
                    ui.vertical(|ui| { ui.set_max_width(400.0); ui.label(&r.label); controls::hint(ui, &format!("{}  {}", r.path, if r.exists { data::count(r.count, "file", "files") } else { "not there yet".into() })); });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if controls::icon_button(ui, Icon::Close, &format!("Remove {} from the list", r.path)).clicked() { gone = Some(r.path.clone()) });
                })); ui.add_space(4.0); }
                for u in library.iter().flat_map(|l| &l.unreadable).take(20) { states::note(ui, Icon::Warning, &format!("{}: {}", u["file"].as_str().unwrap_or(""), u["error"].as_str().unwrap_or(""))) }
            }, |ui| { close = controls::primary(ui, Icon::None, "Done").clicked(); add = controls::button(ui, Icon::Add, "Add a folder...").clicked(); again = controls::button(ui, Icon::Refresh, "Read the folders again").clicked(); });
            if again { self.run("drivers.rescan", cx) }
            if let Some(p) = gone { self.jobs.start(Todo::FolderRemove, cx.run("drivers", "folder_remove", json!({ "path": p }))) }
            if add { self.picker = Some(Files::folder("Add a folder", "Look here too", For::Library)) }
            if add || close || !open { self.folders = false }
        }
    }

    fn commands(&self, _: &Cx) -> Vec<Command> {
        let mut v = driver_menu();
        v.extend([
            Command::new("drivers.auto_update", "Auto Update...", Icon::Sync).menu("Driver").about("The controller looks for newer drivers by itself: whether, when and for which drivers."),
            Command::new("drivers.backup", "Back Up the Drivers on This Computer...", Icon::Backup).menu("Driver"),
            Command::new("drivers.folders", "Driver Folders...", Icon::Folder).menu("Driver"),
            Command::new("drivers.rescan", "Read the Driver Folders Again", Icon::Refresh),
        ]);
        v
    }
    /// Composer has its Driver menu in every view: so have we, with its key.
    fn anywhere(&self) -> Vec<Command> { driver_menu() }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        let go = |s: &mut Self, t| { s.tab = t; s.compare = None };
        match id {
            "drivers.auto_update" => self.auto = Some(auto::Auto::default()),
            "drivers.new" => { go(self, Tab::Workshop); self.bench.start_new(cx) }
            // The selected driver is copied, one that only the controller has comes to this computer first. With none selected
            // the list is shown, and the driver that is clicked there is copied.
            "drivers.copy" => match self.chosen(cx) {
                Some(r) => self.copy(r, cx),
                None => { go(self, Tab::Find); self.find.table.selected.clear(); self.copies = true }
            },
            // Composer opens the selected driver, or asks for a file. The Workshop itself is one click away, as a tab.
            "drivers.workshop" => { let now = cx.ctx.cumulative_pass_nr(); self.editing = Some(now.saturating_sub(self.seen) > 2 || now.saturating_sub(self.since) < 12) }
            "drivers.import" => self.picker = Some(Files::many("Add or Update Driver or Agent", "Add or Update", For::Import).kind("Drivers", &["c4z", "c4i", "c4t"]).help("If this project uses the driver, you are asked next to update the controller.")),
            "drivers.import_folder" => self.picker = Some(Files::folder("Add Every Driver in a Folder", "Add to this computer", For::Import).help("Every driver file (.c4z, .c4i) in the folder is added. The list here shows folders only.")),
            "drivers.find" => go(self, Tab::Find),
            "drivers.discovered" => go(self, Tab::Discovered),
            "drivers.shelf" => go(self, Tab::Library),
            "drivers.bench" => go(self, Tab::Workshop),
            "drivers.manage" => go(self, Tab::Project),
            "drivers.backup" => self.picker = Some(Files::folder("Back Up the Drivers on This Computer", "Back up here", For::Backup)),
            "drivers.folders" => self.folders = true,
            "drivers.rescan" => { let j = cx.run("drivers", "library", json!({ "rescan": true })); drop(j); cx.ops.refresh("drivers/library") }
            _ => {}
        }
    }

    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::Other { to: "drivers", .. }) }
    fn receive(&mut self, m: Msg, cx: &mut Cx) {
        let Msg::Other { what, data, .. } = m else { return };
        match what {
            "add" => {
                let list: Vec<(String, String)> = area::c4_ctx::Args::new(data.clone()).parse_key("files").unwrap_or_default();
                match data["room"].as_i64() { Some(room) => self.queue.extend(list.into_iter().map(|(f, n)| Next::new(room, f, n))), None if !list.is_empty() => self.adding = Some(Adding::new(list, None)), None => {} }
            }
            "find" => { self.tab = Tab::Find; self.find = Find::looking(data["text"].as_str().unwrap_or("").into()) }
            "discovered" => self.tab = Tab::Discovered,
            // The Workshop, and the Driver Library.
            "workshop" => self.tab = Tab::Workshop,
            "library" => self.tab = Tab::Library,
            "update" => if let Some(f) = data["file"].as_str() { (self.tab, self.compare) = (Tab::Project, None); self.manage.look_at(file_key(f)) },
            // The window that updates a driver, over the page that asked for it.
            "ask_update" => if let Some(f) = data["file"].as_str() { self.updating = Some(Updating::new(f)) },
            "edit" => if let Some(f) = data["file"].as_str() { self.edit(f.into(), cx) },
            "export" => if let Some(f) = data["file"].as_str() { self.export = Some(Export::new(f.into(), None)) },
            _ => cx.error(&area::AreaError::bad_request(format!("Drivers does not know \"{what}\"."))),
        }
    }
    fn events(&self) -> &'static [&'static str] { &["drivers."] }
    fn on_event(&mut self, e: &LiveEvent, _: &mut Cx) { if e.name == "drivers.progress" { self.progress = Some((e.data["done"].as_u64().unwrap_or(0), e.data["total"].as_u64().unwrap_or(0))) } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn several_updates_say_what_undo_can_take_back() {
        let f = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!((updated(1, &[]).as_str(), updated(2, &[]).as_str()), ("1 driver updated.", "2 drivers updated. Undo takes all of them back together."));
        assert_eq!(updated(1, &f(&["a.c4z"])), "1 driver updated. This cannot be undone: the old version of a.c4z is not on this computer.");
        assert_eq!(updated(3, &f(&["a.c4z"])), "3 drivers updated. Undo takes them back together, but not a.c4z: its old version is not on this computer.");
    }
    #[test]
    fn a_row_of_system_design_means_the_driver_of_the_device() {
        let u = |file: &str, id, shown| data::Used { file: file.into(), used_by: vec![data::By { id, shown, ..Default::default() }], ..Default::default() };
        let p = Project { drivers: vec![u("light_v2.c4i", 41, 41), u("dimmer.c4z", 40, 41), u("relay.c4i", 50, 50)], ..Default::default() };
        assert_eq!([41, 40, 50, 9].map(|i| driver_of(&p, i)), [Some("dimmer.c4z".to_string()), Some("dimmer.c4z".into()), Some("relay.c4i".into()), None]);
    }
}
