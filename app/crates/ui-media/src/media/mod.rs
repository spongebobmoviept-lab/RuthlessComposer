//! Media: what every room can watch and listen to, the media devices, scanning, playlists, and the two
//! media agents. The left tree has Composer's own four entries and the things a dealer looks for.
//!
//! * `art.rs`: the pictures of albums and movies and the logos of channels.
//! * `data.rs`: the shapes of the answers.
//! * `grid.rs`: every source against every room.
//! * `panes.rs`: a room, a device, a group, scanning, recently played, sessions.
//! * `store.rs`: the channels, stations, albums and movies a device keeps, and the playlists.
mod art;
pub(crate) mod data;
mod grid;
mod panes;
mod store;

use area::{Area, Call, Command, Cx, Jobs, LiveEvent, Msg, Step, Value, json};
use data::{Counts, Overview};
use store::Lists;
use egui::{Key, Modifiers, Ui};
use kit::{About, Ask, Icon, Node, Size, Tree, controls, menu, pane, split};
use std::sync::Arc;
use std::time::{Duration, Instant};


const ABOUT: About = About { icon: Icon::AreaMedia, title: "Media", what: "What every room can watch and listen to, and the channels, stations, albums and playlists the homeowner finds there.", when: "When a room misses a source, or a cable box needs its channels.", example: "Open a cable box and type 505 News Five, or take over the channels of the box next to it.", get: "The lists as the screens of the house show them." };

/// Rows under a playlist or a group are told apart by their own number; a playlist gets one from its number.
fn list_row(id: i64) -> i64 { kit::tree::key(&("playlist", id)) }

const GROUPS: [(&str, Icon); 6] = [("stored", Icon::Database), ("broadcast", Icon::Tuner), ("services", Icon::Music), ("players", Icon::MediaPlayer), ("displays", Icon::Tv), ("audio", Icon::Receiver)];

/// What is selected in the tree.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum At { Grid, Room(i64), Device(i64), Group(usize), Scan, Playlists, Recent, Sessions }
const GRID: i64 = -1;
const ROOMS: i64 = -2;
const SCAN: i64 = -3;
const LISTS: i64 = -4;
const RECENT: i64 = -5;
const SESSIONS: i64 = -6;
/// Groups are -10, -11, ...
const GROUP: i64 = -10;

pub enum Want {
    Open(i64),
    Go { area: &'static str, id: i64 },
    Volumes { room: i64, field: &'static str, label: &'static str, from: Value, to: Value },
    Threshold { from: i64, to: i64 },
    Recent { name: String, from: String, to: String },
    ClearRecent(usize),
    Copy { text: String, said: String },
    /// Run a media op. `said`: what to say when it worked (empty: the answer says it). `undo`: what the step is called; how it is
    /// taken back is in the answer.
    Run { op: &'static str, args: Value, said: String, undo: String },
    /// The same after a question.
    Sure { title: String, text: String, yes: String, /** Undo cannot make it good quickly enough to say yes with Enter. */ grave: bool, then: Vec<Want> },
    /// Ask for a playlist's name: a new one, or the new name of `rename`.
    Type { title: String, label: String, start: String, yes: String, rename: Option<String> },
    /// Write a list to a file the user picks.
    Save { name: String, text: String },
    /// Open a list from a file: a media list for this device (`kind` says channel or station for a broadcast
    /// device, so an XML `<broadcast>` lands as the right one), or playlists (`device` and `kind` both `None`).
    Load { device: Option<i64>, kind: Option<&'static str> },
    /// The same for the discs of a changer: a CSV file.
    Discs(i64),
    /// Play an entry of a list in a room.
    Play { room: i64, room_name: String, kind: String, id: i64, name: String },
    Say(String),
    /// Another screen.
    Show(&'static str),
    /// A command of the program, by its id.
    Command(&'static str),
    /// System Design with its list of drivers, searched for this.
    Driver(&'static str),
}
enum Sure { Do(Vec<Want>), Name(Option<String>) }
enum FileFor { Save(String), Load { device: Option<i64>, kind: Option<&'static str> }, Discs(i64) }
enum Todo { Play { said: String, title: String, again: Call }, Run { said: String, undo: String, again: Call }, Volumes { room: i64, field: &'static str, label: &'static str, from: Value, to: Value }, Threshold { from: i64, to: i64 }, Recent { name: String, from: String, to: String }, Clear }

/// What the rows of the tree were made from. The playlists and the numbers of entries come later than the project.
#[derive(Clone)]
struct Made { o: Arc<Overview>, lists: Option<Arc<Lists>>, counts: Option<Arc<Counts>> }
impl Made {
    fn same(&self, b: &Made) -> bool { let eq = |a: bool, b: bool, p: bool| a == b && (!a || p); Arc::ptr_eq(&self.o, &b.o) && eq(self.lists.is_some(), b.lists.is_some(), self.lists.as_ref().zip(b.lists.as_ref()).is_some_and(|(a, b)| Arc::ptr_eq(a, b))) && eq(self.counts.is_some(), b.counts.is_some(), self.counts.as_ref().zip(b.counts.as_ref()).is_some_and(|(a, b)| Arc::ptr_eq(a, b))) }
}

#[derive(Default)]
pub struct Media { tree: Tree, rows: (Option<Made>, Vec<Node>), jobs: Jobs<Todo>, ask: Option<Ask<()>>, sure: Option<Ask<Sure>>, files: Option<kit::Files<FileFor>>, grid: grid::Grid, panes: panes::Panes, store: store::Store, /** The device page instead of its media list. */ about: bool, copy: bool, /** The project changed; since when. */ stale: Option<Instant> }

impl Media {
    fn at(&self) -> At {
        let Some(id) = self.tree.one() else { return At::Grid };
        match id {
            SCAN => At::Scan, LISTS => At::Playlists, RECENT => At::Recent, SESSIONS => At::Sessions, GRID | ROOMS => At::Grid,
            g if (GROUP - 5..=GROUP).contains(&g) => At::Group((GROUP - g) as usize),
            id if self.playlist(id).is_some() => At::Playlists,
            id => match self.rows.0.as_ref().map(|f| &f.o) { Some(o) if o.rooms.iter().any(|r| r.id == id) => At::Room(id), Some(o) if o.devices.iter().any(|d| d.id == id) => At::Device(id), _ => At::Grid },
        }
    }
    fn name(&self, id: i64) -> String { self.rows.0.as_ref().and_then(|f| f.o.devices.iter().find(|d| d.id == id)).map_or("the device".into(), |d| d.name.clone()) }
    /// The playlist of a tree row: its number.
    fn playlist(&self, row: i64) -> Option<i64> { self.rows.0.as_ref()?.lists.as_ref()?.playlists.iter().find(|l| list_row(l.id) == row).map(|l| l.id) }
    fn left(&mut self, ui: &mut Ui, cx: &mut Cx, o: &Arc<Overview>) {
        controls::pane_title(ui, "Media", |ui| { if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("media") } ABOUT.tip(controls::icon_button(ui, Icon::Help, "What this page is for")); });
        controls::toolbar(ui, |ui| { controls::search(ui, &mut self.tree.filter, "Find a room or device", 0.0); });
        let from = Made { o: o.clone(), lists: if o.playlists.supported { cx.ops.read::<Lists>("media", "playlists", json!({})).value } else { None }, counts: cx.ops.read::<Counts>("media", "media_counts", json!({})).value };
        if !self.rows.0.as_ref().is_some_and(|r| r.same(&from)) {
            // Composer's own entries are open from the start, ours are one click further.
            if self.rows.0.is_none() { self.tree.open.extend([GROUP, GROUP - 1, LISTS]); }
            // The second part of a tuner is not hidden behind the first one.
            let known = self.rows.0.as_ref().map(|f| f.o.clone());
            self.tree.open.extend(o.devices.iter().filter_map(|d| d.part_of).filter(|p| known.as_ref().is_none_or(|k| !k.devices.iter().any(|d| d.part_of == Some(*p)))));
            self.rows = (Some(from.clone()), rows(&from));
            if self.tree.selected.is_empty() { self.tree.select(GRID) }
        }
        let before = self.tree.one();
        let playlists: Vec<store::Playlist> = self.rows.0.as_ref().and_then(|f| f.lists.as_ref()).map(|l| l.playlists.clone()).unwrap_or_default();
        let locked = crate::look_only(cx.ops);
        let list_at = |row: i64| playlists.iter().find(|l| list_row(l.id) == row);
        // As in Composer: a song or an album is dropped on a playlist.
        let out = self.tree.view(&self.rows.1).accept(|h, to| match to {
            _ if locked => Err(crate::LOOK_ONLY.into()),
            kit::Place::Into(row) if list_at(row).is_some() => store::may(h),
            _ if h.kind == store::SONGS_HELD => Err("Drop it on a playlist".into()),
            _ => store::may(h),
        }).show(ui);
        if let Some(d) = &out.dropped && let kit::Place::Into(row) = d.to && let (Some(l), Some(songs)) = (list_at(row), d.held.data::<Vec<i64>>()) { let w = store::into(l, songs); self.act(w, cx) }
        if out.changed {
            if before != self.tree.one() { self.store.left() }
            if let At::Room(id) | At::Device(id) = self.at() { cx.shared.items = vec![id] }
            if let Some(l) = self.tree.one().and_then(|r| self.playlist(r)) { self.store.lists.select(l) }
        }
        let mut wish = None;
        if out.focused && matches!(self.at(), At::Playlists) {
            let on = self.tree.one().is_some_and(|r| self.playlist(r).is_some());
            ui.input(|i| for (k, w, any) in [(Key::Insert, store::Wish::NewPlaylist, true), (Key::F2, store::Wish::RenamePlaylist, false), (Key::Delete, store::Wish::DeletePlaylist, false)] { if i.key_pressed(k) && (any || on) && o.playlists.supported { wish = Some((None, w)) } });
        }
        out.menu(|ui, id| {
            let (kept, device, list, room) = (keeps(o, id), keeps(o, id).is_some(), self.playlist(id).is_some(), o.rooms.iter().any(|r| r.id == id));
            // The same list as the Media menu, on everything Composer has it on.
            if device || list || matches!(id, SCAN | LISTS) || (GROUP - 1..=GROUP).contains(&id) {
                for (n, group) in MENU.iter().enumerate() {
                    if n > 0 { menu::separator(ui) }
                    for (cmd, title, icon, key) in *group {
                        let why = why_not(cmd, kept, list, locked, o);
                        if menu::item_with(ui, *icon, title, key, None, &why).clicked() && let Some(w) = wish_of(cmd) { wish = Some((Some(id), w)) }
                    }
                }
                if !device { return }
                menu::separator(ui);
            } else if id <= 0 { controls::hint(ui, "Right-click a room or a device for its actions"); return }
            if menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked() { go(cx, "system", id) }
            if menu::item(ui, Icon::AreaConnections, "Show in Connections", "").clicked() { go(cx, "connections", id) }
            if room && menu::item(ui, Icon::AreaNavigator, "Show in Navigator", "").clicked() { go(cx, "navigator", id) }
        });
        if let Some((id, w)) = wish {
            if let Some(id) = id { self.tree.select(id); if let Some(l) = self.playlist(id) { self.store.lists.select(l) } }
            self.wish(w);
        }
    }
    /// The pane that has the list does it: a device's own page, or Playlists.
    fn wish(&mut self, w: store::Wish) {
        if matches!(w, store::Wish::Clear | store::Wish::Export | store::Wish::Import | store::Wish::Dvd) { self.about = false } else if self.at() != At::Playlists { self.tree.select(LISTS) }
        self.store.wish = Some(w);
    }
    fn finish(&mut self, cx: &mut Cx) {
        for (todo, r) in self.jobs.done() {
            let v = match r { Ok(v) => v, Err(e) => { cx.error(&e); self.panes.reset(); if let Todo::Run { again, .. } = &todo { self.store.answered(&again.op, &again.args, Err(&e.message)) } continue } };
            match todo {
                Todo::Play { said, title, again } => {
                    match v["note"].as_str() { Some(n) => kit::toast::info(cx.ctx, n), None => cx.ok(said) }
                    let back: Vec<Call> = v["undo"].as_array().into_iter().flatten().filter_map(|u| Some(Call::new("navigator", u["op"].as_str()?, u["args"].clone()))).collect();
                    if !back.is_empty() { cx.undo.push(Step { title, back, again: vec![again] }) }
                }
                Todo::Run { said, undo, again } => {
                    self.store.answered(&again.op, &again.args, Ok(&v));
                    // An import says what it found.
                    let said = match (v["added"].as_u64(), v["already_there"].as_u64()) { (Some(a), Some(t)) if said.is_empty() => format!("{a} added{}", if t > 0 { format!(", {t} were there already") } else { String::new() }), _ => said };
                    if v["no_picture"] == true { kit::toast::warn(cx.ctx, format!("{said}, but the controller did not take the picture. Open it and try another one.")) }
                    else if let Some(left) = v["scripts_left"].as_str() { kit::toast::warn(cx.ctx, format!("{said}. {left}")) }
                    else if v["failed"].as_array().is_some_and(|f| !f.is_empty()) { kit::toast::warn(cx.ctx, format!("{said}. Not taken by the controller: {}", v["failed"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))) } else if !said.is_empty() { cx.ok(said) }
                    // Without a way back in the answer nothing was changed.
                    let back: Vec<Call> = v["undo"].as_array().into_iter().flatten().filter_map(|u| Some(Call::new("media", u["op"].as_str()?, u["args"].clone()))).collect();
                    if !back.is_empty() { cx.undo.push(Step { title: undo, back, again: vec![again] }) }
                }
                Todo::Volumes { room, field, label, from, to } => {
                    cx.ok(format!("{label} saved"));
                    let call = |v: &Value| Call::new("media", "room_volumes", json!({ "room": room, field: v }));
                    if !from.is_null() { cx.did(area::said("change", &label, &plain(&from), &plain(&to)), call(&from), call(&to)) }
                }
                Todo::Threshold { from, to } => { cx.ok(format!("Session Master Volume Slider: upper threshold {to}%")); let call = |v: i64| Call::new("media", "sessions_threshold", json!({ "value": v })); cx.did(area::said("change", "the upper threshold", &format!("{from}%"), &format!("{to}%")), call(from), call(to)) }
                Todo::Recent { name, from, to } => { cx.ok(format!("{name}: {to}")); let call = |v: &str| Call::new("media", "recent_setting", json!({ "name": name, "value": v })); if !from.is_empty() { cx.did(area::said("change", &name, &from, &to), call(&from), call(&to)) } }
                Todo::Clear => cx.ok("History emptied"),
            }
        }
    }
    fn act(&mut self, w: Want, cx: &mut Cx) {
        match w {
            Want::Show(area) => cx.publish(Msg::Show(area)),
            Want::Command(id) => cx.publish(Msg::Run(id.into())),
            Want::Driver(text) => { cx.publish(Msg::Show("system")); cx.publish(Msg::Other { to: "system", what: "add_driver", data: json!({ "text": text }) }) }
            Want::Open(id) => { self.store.left(); self.tree.select(id); if id > 0 { cx.shared.items = vec![id] } }
            Want::Go { area, id } => go(cx, area, id),
            Want::Volumes { room, field, label, from, to } => { let job = cx.run("media", "room_volumes", json!({ "room": room, field: to })); self.jobs.start(Todo::Volumes { room, field, label, from, to }, job) }
            Want::Threshold { from, to } => self.jobs.start(Todo::Threshold { from, to }, cx.run("media", "sessions_threshold", json!({ "value": to }))),
            Want::Recent { name, from, to } => { let job = cx.run("media", "recent_setting", json!({ "name": name, "value": to })); self.jobs.start(Todo::Recent { name, from, to }, job) }
            Want::ClearRecent(n) => self.ask = Some(Ask::danger("Empty the history", format!("Remove all {n} entries of Recently Played, in every room? The homeowner loses these shortcuts. This cannot be undone."), "Empty", ())),
            Want::Copy { text, said } => { cx.ctx.copy_text(text); cx.ok(said) }
            Want::Run { op, args, said, undo } => { let again = Call::new("media", op, args.clone()); self.jobs.start(Todo::Run { said, undo, again }, cx.run("media", op, args)) }
            Want::Sure { title, text, yes, grave, then } => self.sure = Some(if grave { Ask::danger(title, text, yes, Sure::Do(then)) } else { Ask::new(title, text, yes, Sure::Do(then)) }),
            Want::Type { title, label, start, yes, rename } => self.sure = Some(Ask::text(title, label, start, yes, Sure::Name(rename))),
            Want::Save { name, text } => { let ext = if name.ends_with(".xml") { "xml" } else { "json" }; self.files = Some(kit::Files::save("Save the list", &name, FileFor::Save(text)).kind("List", &[ext])) }
            // A media list reads Composer's XML as well as our own older JSON; playlists stay JSON.
            Want::Load { device, kind } => { let exts: &[&str] = if device.is_some() { &["xml", "json"] } else { &["json"] }; self.files = Some(kit::Files::open(if device.is_some() { "Open a media list" } else { "Open playlists" }, "Open", FileFor::Load { device, kind }).kind("List", exts)) }
            Want::Discs(device) => self.files = Some(kit::Files::open("Import DVD List from File", "Open", FileFor::Discs(device)).kind("CSV Files", &["csv", "txt"])),
            Want::Play { room, room_name, kind, id, name } => {
                let args = json!({ "room": room, "kind": kind, "id": id });
                self.jobs.start(Todo::Play { said: format!("{name} plays in {room_name}"), title: format!("{name} in {room_name}"), again: Call::new("navigator", "play", args.clone()) }, cx.run("navigator", "play", args))
            }
            Want::Say(text) => kit::toast::info(cx.ctx, text),
        }
    }
    /// What was found in the file, before anything is added: the columns were read by what stands in them.
    fn discs(&mut self, device: i64, (list, left): &(Vec<(String, String)>, Vec<String>), cx: &mut Cx) {
        if list.is_empty() { return kit::toast::error(cx.ctx, "No discs were found in this file. Each line needs the place in the changer and the title, such as: 12, Casablanca") }
        let first = list.iter().take(3).map(|(at, t)| format!("{at}: {t}")).collect::<Vec<_>>().join("\n");
        let more = if list.len() > 3 { format!("\nand {} more", list.len() - 3) } else { String::new() };
        let skipped = match left.len() { 0 => String::new(), 1 => format!("\n\nOne line has no place or no title and is left out: {}", left[0]), n => format!("\n\n{n} lines have no place or no title and are left out. The first: {}", left[0]) };
        let n = if list.len() == 1 { "one disc".to_string() } else { format!("{} discs", list.len()) };
        let entries: Vec<Value> = list.iter().map(|(at, t)| json!({ "kind": "movie", "name": t, "location": at })).collect();
        self.sure = Some(Ask::new("Import DVD List from File", format!("Add {n} to {}, with place and title?\n\n{first}{more}{skipped}", self.name(device)), "Add", Sure::Do(vec![Want::Run { op: "media_import", args: json!({ "device": device, "entries": entries }), said: String::new(), undo: format!("import a DVD list into {}", self.name(device)) }])))
    }
    /// The answers to a question and to the file window.
    fn answers(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some((q, typed)) = Ask::show(&mut self.sure, ui.ctx()) {
            let name = typed.trim().to_string();
            match q {
                Sure::Do(list) => for w in list { self.act(w, cx) },
                Sure::Name(None) => self.act(Want::Run { op: "playlist_add", args: json!({ "name": name }), said: format!("Playlist \"{name}\" made"), undo: area::said("add", &format!("the playlist {name}"), "", "") }, cx),
                Sure::Name(Some(old)) if old != name => self.act(Want::Run { op: "playlist_rename", args: json!({ "was": old, "name": name }), said: format!("Renamed to \"{name}\""), undo: area::said("rename", &format!("the playlist {old}"), "", &name) }, cx),
                Sure::Name(Some(_)) => {}
            }
        }
        let Some((what, paths)) = kit::Files::show(&mut self.files, ui.ctx()) else { return };
        let Some(path) = paths.first() else { return };
        match what {
            FileFor::Save(text) => match std::fs::write(path, text) { Ok(()) => cx.ok(format!("Saved as {}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())), Err(e) => kit::toast::error(cx.ctx, format!("The file could not be written ({e}). Pick another folder.")) },
            FileFor::Discs(device) => match std::fs::read(path) {
                Err(e) => kit::toast::error(cx.ctx, format!("The file could not be read ({e}).")),
                // Excel writes its CSV files in the letters of Windows, not in UTF-8.
                Ok(bytes) => {
                    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect());
                    self.discs(device, &store::discs(&text), cx)
                }
            },
            FileFor::Load { device, kind } => match (std::fs::read_to_string(path), device) {
                (Err(e), _) => kit::toast::error(cx.ctx, format!("The file could not be read ({e}).")),
                (Ok(text), None) => { if self.at() != At::Playlists { self.tree.select(LISTS) } self.store.incoming = Some(text) }
                (Ok(text), Some(device)) => {
                    // Composer writes XML; our own older export is JSON. Read either.
                    let entries = if text.trim_start().starts_with('<') {
                        c4_area_media::list_from_xml(&text, kind.unwrap_or("channel"))
                    } else {
                        serde_json::from_str::<Value>(&text).ok().and_then(|f| f.get("entries").and_then(Value::as_array).cloned()).unwrap_or_default()
                    };
                    match (!entries.is_empty()).then_some(entries) {
                        Some(entries) => self.act(Want::Run { op: "media_import", args: json!({ "device": device, "entries": entries }), said: String::new(), undo: format!("import a media list into {}", self.name(device)) }, cx),
                        None => kit::toast::error(cx.ctx, "This file is not a media list. \"Export Media List\" makes such a file."),
                    }
                }
            },
        }
    }
}
/// The device, when it is one that keeps a media list: `true` for channels and stations.
fn keeps(o: &Overview, id: i64) -> Option<bool> { o.devices.iter().find(|d| d.id == id).and_then(|d| match d.group.as_deref() { Some("broadcast") => Some(true), Some("stored") => Some(false), _ => None }) }

/// A value of a setting as the title of an undo step says it.
fn plain(v: &Value) -> String { v.as_str().map_or_else(|| v.to_string(), str::to_string) }
fn go(cx: &mut Cx, area: &'static str, id: i64) { cx.publish(Msg::OpenItem { area, id }); cx.publish(Msg::Show(area)) }

/// Composer's four entries in its order, then ours.
fn rows(f: &Made) -> Vec<Node> {
    let o = &f.o;
    let mut out = vec![Node::new(SCAN, 0, "Media Scanning Options", Icon::Search)];
    let group = |out: &mut Vec<Node>, k: usize| {
        let (key, icon) = GROUPS[k];
        let list: Vec<_> = o.devices.iter().filter(|d| d.group.as_deref() == Some(key)).collect();
        let name = o.groups.iter().find(|g| g.key == key).map_or(key, |g| g.label.as_str());
        out.push(Node::new(GROUP - k as i64, 0, name, icon).detail(list.len().to_string()).muted(list.is_empty()));
        let row = |d: &data::Item, depth| Node::new(d.id, depth, d.name.clone(), d.icon()).also(format!("{} {}", d.kind.as_deref().unwrap_or(""), d.at()))
            .detail(match f.counts.as_ref().and_then(|c| c.say(d.id)) { Some(n) if d.at().is_empty() => n, Some(n) => format!("{n}, {}", d.at()), None => d.at().to_string() });
        // As in System Design: a driver and its first part are one row, its other parts hang under it.
        let above = |d: &data::Item| d.part_of.filter(|p| list.iter().any(|x| x.id == *p));
        for d in list.iter().filter(|d| above(d).is_none()) {
            out.push(row(d, 1));
            out.extend(list.iter().filter(|x| above(x) == Some(d.id)).map(|x| row(x, 2)));
        }
    };
    group(&mut out, 0);
    group(&mut out, 1);
    let lists = f.lists.as_ref().map(|l| l.playlists.as_slice()).unwrap_or_default();
    out.push(Node::new(LISTS, 0, "Playlists", Icon::Playlist).muted(!o.playlists.supported).detail(if o.playlists.supported { lists.len().to_string() } else { String::new() }));
    out.extend(lists.iter().map(|l| Node::new(list_row(l.id), 1, l.name.clone(), Icon::Playlist).detail(match l.songs.len() { 1 => "1 song".into(), n => format!("{n} songs") }).holds()));
    out.push(Node::new(GRID, 0, "What each room can play", Icon::Grid));
    out.push(Node::new(ROOMS, 0, "Rooms", Icon::Floor).detail(o.rooms.len().to_string()));
    out.extend(o.rooms.iter().map(|r| Node::new(r.id, 1, r.name.clone(), Icon::Room).also(r.location.clone())));
    for k in 2..GROUPS.len() { group(&mut out, k) }
    out.push(Node::new(RECENT, 0, "Recently Played Manager", Icon::Clock).muted(o.agents.recently_played.is_none()));
    out.push(Node::new(SESSIONS, 0, "Media Sessions", Icon::Music).muted(o.agents.media_sessions.is_none()));
    out
}

type Line = (&'static str, &'static str, Icon, &'static str);
/// Composer's Media menu, in its order; a line is drawn between the groups. The right-click menus are the same list. The
/// key is only written there: it works where the list is, not on the whole page.
const MENU: &[&[Line]] = &[
    &[("media.clear", "Clear Media List...", Icon::Delete, "")],
    &[("media.export_list", "Export Media List...", Icon::Export, ""), ("media.import_list", "Import Media List...", Icon::Open, ""), ("media.export_playlists", "Export Playlists...", Icon::Export, ""), ("media.import_playlists", "Import Playlists...", Icon::Open, ""), ("media.import_dvd", "Import DVD List from File...", Icon::Disc, "")],
    &[("media.new_playlist", "New Playlist", Icon::Add, "Ins"), ("media.delete_playlist", "Delete Playlist", Icon::Delete, "Del"), ("media.rename_playlist", "Rename Playlist", Icon::Rename, "F2")],
];
/// Why a line of the menu cannot be used now; empty: it can. `device`: one that keeps a media list is meant.
/// `list`: a playlist is.
fn why_not(id: &str, keeps: Option<bool>, list: bool, locked: bool, o: &Overview) -> String {
    // Look only: a list can still be written to a file.
    if locked && !matches!(id, "media.export_list" | "media.export_playlists") { return crate::LOOK_ONLY.into() }
    let device = keeps.is_some();
    match id {
        "media.clear" | "media.export_list" | "media.import_list" => if device { "" } else { "Select a device under Stored or Broadcast first" }.into(),
        "media.import_dvd" => if keeps == Some(false) { "" } else { "Select a disc changer or storage device under Stored first" }.into(),
        "media.delete_playlist" | "media.rename_playlist" if o.playlists.supported && !list => "Select a playlist first".into(),
        _ if o.playlists.supported => String::new(),
        _ => store::NO_LISTS.into(),
    }
}
fn wish_of(id: &str) -> Option<store::Wish> {
    use store::Wish;
    Some(match id {
        "media.clear" => Wish::Clear, "media.export_list" => Wish::Export, "media.import_list" => Wish::Import, "media.import_dvd" => Wish::Dvd,
        "media.new_playlist" => Wish::NewPlaylist, "media.delete_playlist" => Wish::DeletePlaylist, "media.rename_playlist" => Wish::RenamePlaylist,
        "media.export_playlists" => Wish::ExportPlaylists, "media.import_playlists" => Wish::ImportPlaylists,
        _ => return None,
    })
}
impl Area for Media {
    fn key(&self) -> &'static str { "media" }
    fn name(&self) -> &'static str { "Media" }
    fn icon(&self) -> Icon { Icon::AreaMedia }
    fn order(&self) -> i32 { 30 }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.finish(cx);
        // Changes come in bursts, and the grid asks every room: read once, when it is quiet.
        const QUIET: Duration = Duration::from_secs(1);
        if let Some(at) = self.stale { if at.elapsed() >= QUIET { self.stale = None; cx.ops.refresh("media") } else { cx.ctx.request_repaint_after(QUIET) } }
        let Some(o) = cx.ops.read::<Overview>("media", "overview", json!({})).show(ui, cx.ops, "Reading the project...") else { return };
        let [left, main] = split::columns(ui, "media", [Size::Fixed(300.0, 200.0), Size::Rest(420.0)]);
        pane(ui, left, |ui| self.left(ui, cx, &o));
        let mut wants = Vec::new();
        let at = self.at();
        pane(ui, main, |ui| ui.push_id(format!("{at:?}"), |ui| match at {
            At::Grid => self.grid.show(ui, cx, &mut self.copy, &mut wants),
            At::Room(id) => { let busy = self.jobs.running(|t| matches!(t, Todo::Volumes { .. })); self.panes.room(ui, cx, id, busy, &mut wants) }
            At::Device(id) => match keeps(&o, id) {
                None => self.panes.device(ui, cx, id, true, &mut wants),
                Some(broadcast) => {
                    let Some(d) = o.devices.iter().find(|d| d.id == id) else { return };
                    controls::pane_title(ui, &d.name, |ui| { panes::go(ui, id, false, &mut wants); if d.proxy.as_deref() == Some("tuner") && !d.bands.is_empty() { controls::hint(ui, &format!("Takes {}", d.bands.join(" and "))); } });
                    kit::tabs(ui, "media.device", &mut self.about, &[(false, if broadcast { "Broadcast" } else { "Stored" }), (true, "Device")]);
                    let busy = self.jobs.running(|t| matches!(t, Todo::Run { .. }));
                    if self.about { self.panes.device(ui, cx, id, false, &mut wants) } else { self.store.list(ui, cx, d, broadcast, busy, &mut wants) }
                }
            },
            At::Group(k) => self.panes.group(ui, cx, &o, GROUPS[k].0, GROUPS[k].1, &mut wants),
            At::Scan => self.panes.scan(ui, cx, &mut wants),
            At::Playlists => {
                let busy = self.jobs.running(|t| matches!(t, Todo::Run { .. }));
                self.store.playlists(ui, cx, busy, &mut wants);
                // The row of the tree follows the list that is open.
                if self.tree.one().is_some_and(|r| r != LISTS) && let Some(row) = self.store.lists.one().filter(|l| self.playlist(list_row(*l)).is_some()).map(list_row) && self.tree.one() != Some(row) { self.tree.select(row) }
            }
            At::Recent => { let busy = self.jobs.running(|t| matches!(t, Todo::Recent { .. } | Todo::Clear)); self.panes.recent(ui, cx, busy, &mut wants) }
            At::Sessions => { let busy = self.jobs.running(|t| matches!(t, Todo::Threshold { .. })); self.panes.sessions(ui, cx, busy, &mut wants) }
        }));
        for w in wants { self.act(w, cx) }
        if Ask::show(&mut self.ask, ui.ctx()).is_some() { self.jobs.start(Todo::Clear, cx.run("media", "recent_clear", json!({}))) }
        self.answers(ui, cx);
    }

    fn commands(&self, cx: &Cx) -> Vec<Command> {
        // Composer has no such page, so it is not in its menu: the button on the page, the key and the command search do it.
        let mut out = vec![Command::new("media.copy_grid", "Copy What Each Room Can Play", Icon::Copy).key(Modifiers::COMMAND | Modifiers::SHIFT, Key::C)];
        let Some(o) = self.rows.0.as_ref().map(|f| &f.o) else { return out };
        let locked = crate::look_only(cx.ops);
        let device = match self.at() { At::Device(id) => keeps(o, id), _ => None };
        let list = matches!(self.at(), At::Playlists) && self.store.lists.one().is_some();
        out.extend(MENU.iter().copied().flatten().map(|(id, title, icon, key)| { let why = why_not(id, device, list, locked, o); Command::new(id, *title, *icon).menu("Media").shows_key(key).only_if(why.is_empty(), &why) }));
        out
    }
    /// The menu is there on every page, so the bar never changes its shape.
    fn anywhere(&self) -> Vec<Command> { MENU.iter().copied().flatten().map(|(id, title, icon, key)| Command::new(id, *title, *icon).menu("Media").shows_key(key).only_if(false, "Open Media first")).collect() }
    fn run(&mut self, id: &str, _: &mut Cx) {
        if id == "media.copy_grid" { self.store.left(); self.tree.select(GRID); self.copy = true } else if let Some(w) = wish_of(id) { self.wish(w) }
    }
    fn events(&self) -> &'static [&'static str] { &["OnItem", "OnBindingAdded", "OnBindingRemoved"] }
    fn on_event(&mut self, _: &LiveEvent, _: &mut Cx) { self.stale = Some(Instant::now()) }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::OpenItem { area, .. } if *area == "media") }
    fn receive(&mut self, m: Msg, _: &mut Cx) { if let Msg::OpenItem { id, .. } = m { self.store.left(); self.tree.select(id); self.panes.reset() } }
}
