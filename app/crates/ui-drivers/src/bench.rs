//! The workshop: our own drivers. Files at the left, the editor, and what a check or a try-out
//! found under it. Text is saved by itself a moment after typing stops.
use crate::Want;
use crate::maker::{ABOUT, Act, Maker};
use crate::data::{self, Library, Project};
use area::{Cx, Jobs, Value, json};
use egui::Ui;
use kit::code::{Lang, editor};
use kit::controls::Tone;
use kit::{Column, Icon, Node, Size, Table, Tree, colors, controls, dialog, menu, pane, split, states, toast, tree};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct List { home: String, drivers: Vec<Head> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Head { folder: String, file: String, name: String, version: Value, released: Option<String>, encrypted: bool, /** Made of infrared or serial codes: ir or serial. */ codes: Option<String> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Opened { files: Vec<File> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct File { name: String, size: usize, text: bool }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Text { text: String, sha: String }

/// One text file that was opened. What is typed lives here until it is on the disk.
#[derive(Default)]
struct Buf { text: String, sha: String, saved: String, edited: f64, saving: bool, conflict: String, seen: Option<Arc<Text>> }
impl Buf { fn dirty(&self) -> bool { self.text != self.saved } }

enum Todo { Save { at: (String, String), text: String }, Check, Try, Pack, Release, Test, Part, FileAdd(String), FileRemove(String), New, Forget }
/// What waits until everything typed is saved.
#[derive(Clone, Copy, PartialEq, Debug)]
enum After { Check, Try, Pack, Release, Put, Test, Part, /** The AI goes on. */ Ask, /** The question where to try it. */ Place }
#[derive(Clone, Default)]
struct Line { icon: Option<Icon>, file: String, line: u32, text: String, tone: u8 }
/// The form for a new setting, action, command or event.
struct Part { kind: &'static str, name: String, ty: &'static str, choices: String, default: String }
/// The form for a new driver.
struct New { name: String, maker: String, model: String, control: &'static str, kind: Option<i64>, address: bool, fresh: bool, /** Enter was pressed with something missing. */ asked: bool }

#[derive(Default)]
pub struct Bench {
    pub folder: Option<String>,
    pub name: String,
    /// File and name of the driver that is open.
    head: (String, String),
    tree: Tree,
    bufs: HashMap<(String, String), Buf>,
    jobs: Jobs<Todo>,
    after: Option<After>,
    results: Option<(String, Vec<Line>)>,
    table: Table,
    part: Option<Part>,
    new: Option<New>,
    codes: crate::codes::Codes,
    jump: Option<u32>,
    settle: Option<egui::Key>,
    pub maker: Maker,
    /// The side with the AI. Not said: there where it has room.
    side: Option<bool>,
}

fn lang(n: &str) -> Lang { match n.rsplit('.').next().unwrap_or("").to_lowercase().as_str() { "lua" => Lang::Lua, "xml" | "html" | "htm" | "svg" => Lang::Xml, "json" => Lang::Json, _ => Lang::Text } }
fn icon(n: &str) -> Icon { match n.rsplit('.').next().unwrap_or("").to_lowercase().as_str() { "lua" => Icon::Lua, "xml" => Icon::Xml, "png" | "jpg" | "gif" | "svg" => Icon::Image, _ => Icon::File } }

impl Bench {
    pub fn start_new(&mut self, cx: &Cx) { self.new = Some(New { name: String::new(), maker: cx.settings.get("drivers.maker").and_then(Value::as_str).unwrap_or("").into(), control: "network", model: String::new(), kind: None, address: false, fresh: true, asked: false }) }
    /// Which file is shown first is decided when the files are known: an infrared or serial driver has no driver.lua.
    pub fn open(&mut self, folder: &str) { self.folder = Some(folder.into()); self.name.clear(); self.results = None; self.after = None; self.tree.open = [tree::key(&folder)].into(); self.tree.select(tree::key(&folder)) }
    /// Open this file of the driver, and mark its row at the left.
    fn show_file(&mut self, name: String) { if let Some(f) = &self.folder { self.tree.select(tree::key(&(f.as_str(), name.as_str()))) } self.name = name }
    /// Something typed is not on the disk yet.
    /// Runs on every page: what was typed into the form of a driver is saved wherever somebody goes next.
    pub fn save_form(&mut self, cx: &mut Cx) { self.codes.finish(cx) }
    pub fn unsaved(&self) -> bool { self.codes.waiting() || self.bufs.values().any(|b| b.dirty() || b.saving) }

    fn save(&mut self, cx: &Cx, all: bool) {
        for (at, b) in &mut self.bufs {
            if !b.dirty() || b.saving || !b.conflict.is_empty() || !all && cx.ctx.input(|i| i.time) - b.edited < 1.2 { continue }
            b.saving = true;
            self.jobs.start(Todo::Save { at: at.clone(), text: b.text.clone() }, cx.run("drivers", "workshop_save", json!({ "folder": at.0, "name": at.1, "text": b.text, "was": b.sha })));
        }
    }
    fn then(&mut self, a: After, cx: &Cx) { self.after = Some(a); self.save(cx, true) }

    fn finish(&mut self, cx: &mut Cx) -> Option<Want> {
        let mut want = None;
        if self.after.is_some() && !self.codes.settle() { self.after = None; self.maker.hold(); toast::warn(cx.ctx, "The code that is open has a mistake and is not saved. Repair it or empty the field first.") }
        for (todo, r) in self.jobs.done() {
            match (todo, r) {
                (Todo::Save { at, text }, Ok(v)) => if let Some(b) = self.bufs.get_mut(&at) { b.saving = false; b.saved = text; b.sha = v["sha"].as_str().unwrap_or("").into(); if b.dirty() { cx.ctx.request_repaint_after(std::time::Duration::from_millis(1300)) } },
                (Todo::Save { at, .. }, Err(e)) => { if let Some(b) = self.bufs.get_mut(&at) { b.saving = false; b.conflict = e.message.clone() } self.after = None; self.maker.hold(); cx.error(&e) }
                (Todo::Check, Ok(v)) => {
                    let l: Vec<Line> = v["issues"].as_array().into_iter().flatten().map(|i| { let bad = i["bad"] == true; Line { icon: Some(if bad { Icon::Error } else { Icon::Warning }), file: s(i, "file"), line: i["line"].as_u64().unwrap_or(0) as u32, text: s(i, "text"), tone: if bad { 2 } else { 1 } } }).collect();
                    let bad = l.iter().filter(|l| l.tone == 2).count();
                    let title = match (bad, l.len()) { (0, 0) => "Check: no mistakes found".into(), (0, n) => format!("Check: it will work, {n} to look at"), (b, _) => format!("Check: {b} {} to repair", if b == 1 { "mistake" } else { "mistakes" }) };
                    self.results = Some((title, l));
                }
                (Todo::Try, Ok(v)) => { let n = v["errors"].as_u64().unwrap_or(0); self.results = Some((if n == 0 { "Tried here: everything ran".into() } else { format!("Tried here: {n} {} failed", if n == 1 { "step" } else { "steps" }) }, tried(&v))) }
                (Todo::Pack, Ok(v)) => cx.ok(format!("Built version {} as {}", v["version"], s(&v, "path"))),
                (Todo::Release, Ok(v)) => cx.ok(if v["already"] == true { format!("Version {} was on this computer already; nothing changed", s(&v, "version")) } else { match v["note"].as_str() { Some(n) => format!("{n} The controller is not changed."), None => format!("{} version {} is on this computer. The controller is not changed.", s(&v, "file"), s(&v, "version")) } }),
                (Todo::Test, Ok(v)) => {
                    let mut l: Vec<Line> = v["ran"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|t| Line { icon: Some(Icon::Ok), text: format!("Ran {t}"), ..Default::default() }).collect();
                    if let Some(o) = v["settings"].as_object() { l.extend(o.iter().map(|(k, v)| Line { text: format!("{k} = {}", v.as_str().unwrap_or("")), ..Default::default() })) }
                    l.push(Line { icon: Some(Icon::Info), text: s(&v, "note"), ..Default::default() });
                    if v["cleaned_up"] != true { l.insert(0, Line { icon: Some(Icon::Warning), text: "The room \"Driver test\" could not be removed again. Delete it in System Design.".into(), tone: 1, ..Default::default() }) }
                    self.results = Some(("Tested on the controller".into(), l));
                }
                (Todo::Part, Ok(v)) => { self.show_file("driver.xml".into()); cx.ctx.copy_text(s(&v, "lua")); self.part = None; toast::info(cx.ctx, format!("Added \"{}\". The Lua for it is copied: paste it into driver.lua.", s(&v, "added"))) }
                (Todo::FileAdd(n), Ok(v)) => { self.show_file(v["name"].as_str().unwrap_or(&n).to_string()); cx.ok(format!("Added {n}")) }
                (Todo::FileRemove(n), Ok(_)) => { if let Some(f) = &self.folder { self.bufs.remove(&(f.clone(), n.clone())); } self.name.clear(); cx.ok(format!("{n} is no longer in the driver. It is kept in the folder .removed.")) }
                (Todo::New, Ok(v)) => { self.new = None; self.open(&s(&v, "folder")); cx.ok(format!("Made {}", s(&v, "name"))) }
                (Todo::Forget, Ok(_)) => { self.folder = None; cx.ok("Off the list. Its files are still there.") }
                (Todo::Release, Err(e)) => { cx.error(&e); if e.code == "not_ready" { self.then(After::Check, cx) } }
                (_, Err(e)) => cx.error(&e),
            }
        }
        for a in self.maker.follow(cx, self.folder.as_deref()) { self.does(a, cx) }
        // Everything typed is on the disk: go on. The AI can begin with no driver open.
        if self.after == Some(After::Ask) && !self.unsaved() { self.after = None; self.maker.go(self.folder.as_deref(), cx) }
        if let Some(a) = self.after && !self.unsaved() && let Some(f) = self.folder.clone() {
            self.after = None;
            let args = json!({ "folder": f });
            match a {
                After::Check => self.jobs.start(Todo::Check, cx.run("drivers", "workshop_check", args)),
                After::Try => self.jobs.start(Todo::Try, cx.run("drivers", "workshop_try", args)),
                After::Pack => self.jobs.start(Todo::Pack, cx.run("drivers", "workshop_pack", args)),
                After::Release => self.jobs.start(Todo::Release, cx.run("drivers", "workshop_release", args)),
                After::Test => self.jobs.start(Todo::Test, cx.run("drivers", "workshop_test", json!({ "folder": f, "confirm": true }))),
                After::Put => want = Some(Want::Put(f)),
                After::Ask => {}
                After::Place => { let (file, name) = self.head.clone(); self.maker.put(&f, &file, &name) }
                After::Part => if let Some(p) = &self.part { self.jobs.start(Todo::Part, cx.run("drivers", "workshop_part", json!({ "folder": f, "kind": p.kind, "name": p.name.trim(), "type": p.ty, "choices": p.choices, "default": p.default }))) },
            }
        }
        want
    }

    /// What the AI's side wants of the page.
    fn does(&mut self, a: Act, cx: &mut Cx) {
        match a {
            Act::Save => if self.after.is_none() { self.then(After::Ask, cx) },
            Act::Place => self.then(After::Place, cx),
            Act::Open(f) => { self.open(&f); cx.ops.refresh("drivers/workshop_list") }
            Act::Reread => for o in ["workshop_list", "workshop_open", "workshop_read", "workshop_codes"] { cx.ops.refresh(&format!("drivers/{o}")) },
        }
    }
    /// Answers of the questions the page asks for us.
    pub fn test(&mut self, cx: &Cx) { self.then(After::Test, cx) }
    pub fn remove_file(&mut self, n: &str, cx: &Cx) { if let Some(f) = &self.folder { self.jobs.start(Todo::FileRemove(n.into()), cx.run("drivers", "workshop_file_remove", json!({ "folder": f, "name": n }))) } }
    pub fn add_files(&mut self, from: &[String], cx: &Cx) {
        let Some(f) = &self.folder else { return };
        for p in from { let n = p.rsplit(['/', '\\']).next().unwrap_or(p); let to = if matches!(icon(n), Icon::Image) { format!("www/{n}") } else { n.to_string() }; self.jobs.start(Todo::FileAdd(to.clone()), cx.run("drivers", "workshop_file_add", json!({ "folder": f, "name": to, "from": p }))) }
    }
    pub fn add_empty(&mut self, n: &str, cx: &Cx) { if let Some(f) = &self.folder { self.jobs.start(Todo::FileAdd(n.into()), cx.run("drivers", "workshop_file_add", json!({ "folder": f, "name": n }))) } }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, library: Option<&Library>) -> Option<Want> {
        let mut want = self.finish(cx);
        // Saved a moment after typing stops, and at once when the pointer or a shortcut goes
        // elsewhere: a page that is left is not drawn any more.
        let away = ui.input(|i| i.pointer.any_pressed() || i.modifiers.command);
        self.save(cx, away);
        ABOUT.line(ui);
        let [left, main] = split::columns(ui, "drivers.workshop", [Size::Fixed(270.0, 190.0), Size::Rest(420.0)]);
        let answer = cx.ops.read::<List>("drivers", "workshop_list", json!({}));
        let list = answer.value.clone();
        pane(ui, left, |ui| {
            controls::toolbar(ui, |ui| {
                if controls::button(ui, Icon::Add, "Create New Driver...").on_hover_text("Start a driver from a working starter").clicked() { self.start_new(cx) }
                if controls::icon_button(ui, Icon::Copy, "Copy Existing Driver...").clicked() { want = Some(Want::Run("drivers.copy")) }
                if controls::icon_button(ui, Icon::Open, "Open a driver folder...").clicked() { want = Some(Want::OpenFolder) }
            });
            let Some(l) = answer.show(ui, cx.ops, "Reading the workshop...") else { return };
            if l.drivers.is_empty() { return states::empty(ui, Icon::Edit, "No drivers of your own yet", &format!("Create one, or copy any driver. They are kept in {}.", l.home)) }
            let mut rows = Vec::new();
            let mut names: HashMap<i64, (String, Option<String>)> = HashMap::new();
            let opened = self.folder.as_ref().and_then(|f| cx.ops.read::<Opened>("drivers", "workshop_open", json!({ "folder": f })).value);
            if self.name.is_empty() && let Some(o) = &opened && let Some(f) = self.folder.clone() && let Some(n) = first_file(&o.files) { self.tree.select(tree::key(&(f.as_str(), n.as_str()))); self.name = n }
            for d in &l.drivers {
                let k = tree::key(&d.folder.as_str());
                names.insert(k, (d.folder.clone(), None));
                let v = d.version.as_str().unwrap_or("");
                // Two copies of one driver have the same name: then their folders tell them apart.
                let twin = l.drivers.iter().filter(|x| x.name == d.name).count() > 1;
                let name = if twin { format!("{} ({})", d.name, place_of(&d.folder)) } else { d.name.clone() };
                rows.push(Node::new(k, 0, &name, if d.encrypted { Icon::Lock } else { Icon::Driver }).detail(match &d.released { Some(r) if r == v => format!("v{v}, released"), Some(r) => format!("v{v}, released v{r}"), None => format!("v{v}") }).holds());
                if self.folder.as_ref() == Some(&d.folder) && let Some(o) = &opened { for f in &o.files { let k = tree::key(&(d.folder.as_str(), f.name.as_str())); names.insert(k, (d.folder.clone(), Some(f.name.clone()))); rows.push(Node::new(k, 1, &f.name, icon(&f.name)).detail(kit::say::size(f.size as u64)).muted(!f.text)) } }
            }
            let out = self.tree.view(&rows).single().show(ui);
            if out.changed && let Some((f, n)) = self.tree.one().and_then(|i| names.get(&i)).cloned() {
                match n { Some(n) => self.name = n, None => if self.folder.as_ref() != Some(&f) { self.open(&f) } }
            }
            out.menu(|ui, id| match names.get(&id) {
                Some((_, Some(n))) => if menu::item_with(ui, Icon::Delete, "Delete from Driver...", "", None, if n == "driver.xml" { "A driver needs its driver.xml" } else { "" }).clicked() { want = Some(Want::RemoveFile(n.clone())) },
                Some((f, None)) => {
                    if menu::item(ui, Icon::Copy, "Copy the folder's path", "").clicked() { ui.ctx().copy_text(f.clone()); cx.ok("Copied") }
                    if menu::item_with(ui, Icon::Close, "Remove from List", "", None, if f.starts_with(&l.home) { "Folders in the workshop are always listed" } else { "" }).clicked() { self.jobs.start(Todo::Forget, cx.run("drivers", "workshop_forget", json!({ "folder": f }))) }
                }
                None => {}
            });
        });
        let head = self.folder.as_ref().and_then(|f| list.as_ref()?.drivers.iter().find(|d| d.folder == *f).cloned());
        let Some(head) = head else {
            // No driver is open: what it should do is the first question. The other ways stand under it, and need no AI.
            let mut act = None;
            let [top, under] = pane(ui, main, |ui| split::rows(ui, "drivers.begin", [Size::Rest(260.0), Size::Fixed(150.0, 110.0)]));
            pane(ui, top, |ui| act = self.maker.show(ui, cx, None, self.after.is_some()));
            if let Some(a) = act { self.does(a, cx) }
            pane(ui, under, |ui| {
                controls::pane_title(ui, "Other ways", |_| {});
                controls::padded(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if controls::button(ui, Icon::Add, "Begin one yourself...").on_hover_text("From a small driver that works, or from infrared or serial codes").clicked() { self.start_new(cx) }
                        if controls::button(ui, Icon::Copy, "Copy one there is...").clicked() { want = Some(Want::Run("drivers.copy")) }
                        if controls::button(ui, Icon::Open, "Open a folder...").clicked() { want = Some(Want::OpenFolder) }
                    });
                    controls::hint(ui, "A device with infrared or serial codes needs no code of its own: begin one yourself and fill in its codes.");
                });
            });
            self.forms(ui, cx);
            return want
        };
        self.head = (head.file.clone(), head.name.clone());
        let wide = main.width() >= 860.0;
        let side = self.side.unwrap_or(wide);
        // In a small window the AI stands in the place of the code, not beside it.
        let (main, beside) = if side && wide { let [a, b] = pane(ui, main, |ui| split::columns(ui, "drivers.workshop.ai", [Size::Rest(420.0), Size::Fixed(360.0, 280.0)])); (a, Some(b)) } else if side { (egui::Rect::NOTHING, Some(main)) } else { (main, None) };
        if let Some(r) = beside {
            let mut act = None;
            let busy = self.after.is_some() || self.jobs.running(|t| !matches!(t, Todo::Save { .. }));
            pane(ui, r, |ui| {
                if !wide { controls::toolbar(ui, |ui| if controls::button(ui, Icon::Lua, "Show the files").clicked() { self.side = Some(false) }) }
                act = self.maker.show(ui, cx, Some((&head.folder, &head.file, &head.name)), busy)
            });
            if let Some(a) = act { self.does(a, cx) }
            if !wide { self.forms(ui, cx); return want }
        }
        let found = self.results.is_some();
        pane(ui, main, |ui| {
            let [top, under] = if found { split::rows(ui, "drivers.results", [Size::Rest(160.0), Size::Fixed(210.0, 90.0)]) } else { [ui.available_rect_before_wrap(), egui::Rect::NOTHING] };
            pane(ui, top, |ui| {
            let busy = self.after.is_some() || self.jobs.running(|t| !matches!(t, Todo::Save { .. }));
            controls::toolbar(ui, |ui| {
                let on = |ui: &mut Ui, i, t: &str, tone, tip: &str| controls::button_with(ui, i, t, tone, !busy, "Working on it").on_hover_text(tip).clicked();
                if on(ui, Icon::Check, "Check", Tone::Normal, "Find mistakes") { self.then(After::Check, cx) }
                // A driver made of codes has no Lua code: nothing to run here, and nothing to insert.
                let lua = head.codes.is_none();
                if lua && on(ui, Icon::Play, "Try here", Tone::Normal, "Run it on this computer with a stand-in for the controller. Nothing is sent anywhere.") { self.then(After::Try, cx) }
                if on(ui, Icon::Save, "Release", Tone::Primary, "Checks and builds it and keeps it with the drivers on this computer. The controller is not changed.") { self.then(After::Release, cx) }
                if !lua && on(ui, Icon::Upload, "Put on the controller...", Tone::Normal, "Releases it, then asks before the controller is changed.") { self.then(After::Put, cx) }
                if lua { menu::button(ui, Icon::Add, "Insert", |ui| for (kind, icon, t) in [("setting", Icon::Settings, "Property..."), ("action", Icon::Play, "Action (a button)..."), ("command", Icon::Command, "Command for programming..."), ("event", Icon::Event, "Event for programming...")] { if menu::item(ui, icon, t, "").clicked() { self.part = Some(Part { kind, name: String::new(), ty: "STRING", choices: String::new(), default: String::new() }) } }); }
                menu::button(ui, Icon::More, "More", |ui| {
                    if menu::item(ui, Icon::File, "New empty file...", "").clicked() { want = Some(Want::NewFile) }
                    if menu::item(ui, Icon::Open, "Add files from this computer...", "").clicked() { want = Some(Want::AddFiles) }
                    menu::separator(ui);
                    if menu::item(ui, Icon::Driver, "Only build the file", "").clicked() { self.then(After::Pack, cx) }
                    if menu::item(ui, Icon::Upload, "Release and put on the controller...", "").clicked() { self.then(After::Put, cx) }
                    let full = cx.ops.read::<Project>("drivers", "in_project", json!({})).value.is_some_and(|p| !p.rooms.is_empty() || !p.drivers.is_empty());
                    if menu::item_with(ui, Icon::Target, "Test on an empty controller...", "", None, if full { "The project that is open has rooms or devices. Connect to an empty virtual controller first" } else { "" }).clicked() { want = Some(Want::Test) }
                    let e = library.and_then(|l| l.drivers.iter().find(|e| e.source == "file" && e.file.eq_ignore_ascii_case(&head.file)));
                    if menu::item_with(ui, Icon::Compare, "Compare with the released one...", "", None, if e.is_some() { "" } else { "It was never released" }).clicked() && let Some(e) = e {
                        let mut v = vec![("being edited".to_string(), head.folder.clone())];
                        v.extend(e.versions.iter().map(|v| (v.version.clone(), v.path.clone())));
                        want = Some(Want::Compare { versions: v, a: 1, b: 0 });
                    }
                });
                if busy { states::busy(ui) }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if controls::icon_button(ui, Icon::Ai, if side { "Hide the AI" } else { "Show the AI" }).clicked() { self.side = Some(!side) } let u = self.unsaved(); controls::hint(ui, if u { "Saving..." } else { "Saved" }); ui.add(egui::Label::new(&self.name).truncate()); });
            });
            if head.codes.is_some() && self.name == "driver.xml" {
                use crate::codes::Tab;
                kit::tabs(ui, "codes", &mut self.codes.tab, &[(Tab::Info, "Device Info"), (Tab::Codes, "Codes"), (Tab::Links, "Input/Output"), (Tab::Macros, "Macros"), (Tab::Text, "Text")]);
                if self.codes.tab != Tab::Text { return self.codes.show(ui, cx, &head.folder) }
            }
            self.edit(ui, cx, &head.folder);
            });
            if found { pane(ui, under, |ui| self.found(ui)) }
        });
        self.forms(ui, cx);
        want
    }

    fn edit(&mut self, ui: &mut Ui, cx: &mut Cx, folder: &str) {
        if self.name.is_empty() { states::loading(ui, "Opening the driver..."); return }
        let at = (folder.to_string(), self.name.clone());
        let r = cx.ops.read::<Text>("drivers", "workshop_read", json!({ "folder": folder, "name": self.name }));
        let b = self.bufs.entry(at).or_default();
        // The file on the disk is newer than what is shown, and nothing typed would be lost.
        if let Some(v) = &r.value && !b.seen.as_ref().is_some_and(|s| Arc::ptr_eq(s, v)) && !b.dirty() && !b.saving { b.seen = Some(v.clone()); if v.sha != b.sha { b.text = v.text.clone(); b.saved = v.text.clone(); b.sha = v.sha.clone() } }
        if b.seen.is_none() { r.show(ui, cx.ops, "Opening the file..."); return }
        if !b.conflict.is_empty() {
            states::note(ui, Icon::Warning, &b.conflict);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                if controls::button(ui, Icon::None, "Keep what I typed").clicked() { b.conflict.clear(); if let Some(v) = &r.value { b.sha = v.sha.clone() } b.edited = 0.0 }
                if controls::button(ui, Icon::None, "Take the file from the disk").clicked() { b.conflict.clear(); if let Some(v) = &r.value { b.text = v.text.clone(); b.saved = v.text.clone(); b.sha = v.sha.clone(); b.seen = Some(v.clone()) } }
            });
        }
        let (jump, name) = (self.jump.take(), self.name.clone());
        // The editor scrolls to its cursor when a key moves it. So the cursor was put one place
        // beside the line a frame ago, and this key takes it to the start of the line.
        if let Some(key) = self.settle.take() { ui.input_mut(|i| i.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE })) }
        let resp = ui.push_id(&name, |ui| {
            editor(ui, "code", &mut b.text, lang(&name), true)
        }).inner;
        if let Some(line) = jump {
            let n = line.saturating_sub(1) as usize;
            let a: usize = b.text.split_inclusive('\n').take(n).map(|l| l.chars().count()).sum();
            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), resp.id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(if a > 0 { a - 1 } else { 1 }))));
            st.store(ui.ctx(), resp.id);
            resp.request_focus();
            self.settle = Some(if a > 0 { egui::Key::ArrowRight } else { egui::Key::ArrowLeft });
            ui.ctx().request_repaint();
        }
        if resp.changed() { b.edited = ui.input(|i| i.time); ui.ctx().request_repaint_after(std::time::Duration::from_millis(1300)) }
        kit::named(resp, "Code");
    }

    fn found(&mut self, ui: &mut Ui) {
        const COLS: &[Column] = &[Column::new("text", "What", 500.0).grow().unsorted(), Column::new("at", "Where", 220.0).unsorted()];
        let Some((title, lines)) = &self.results else { return };
        let mut close = false;
        controls::pane_title(ui, title, |ui| close = controls::icon_button(ui, Icon::Close, "Close the results").clicked());
        let c = colors();
        let out = self.table.view(COLS, lines.len(), |r| r as i64).single().icon(|r| (lines[r].icon.unwrap_or(Icon::None), None)).tone(|r| match lines[r].tone { 2 => Some(c.danger), 1 => Some(c.amber), 3 => Some(c.muted), _ => None })
            .text(|r, i| if i == 0 { lines[r].text.as_str().into() } else if lines[r].line > 0 { format!("{}, line {}", lines[r].file, lines[r].line).into() } else { lines[r].file.as_str().into() }).empty("Nothing to repair.").show(ui);
        if (out.changed || out.activated.is_some()) && let Some(l) = self.table.one().and_then(|r| lines.get(r as usize)) && l.line > 0 { let (file, line) = (l.file.clone(), l.line); self.jump = Some(line); self.codes.tab = crate::codes::Tab::Text; self.show_file(file) }
        if close { self.results = None }
    }

    fn forms(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some(p) = &mut self.part {
            let (mut yes, mut no) = (false, false);
            let what = match p.kind { "setting" => "A new property", "action" => "A new action", "command" => "A new command", _ => "A new event" };
            let ready = !p.name.trim().is_empty() && !(matches!(p.ty, "LIST" | "RANGED_INTEGER") && p.choices.trim().is_empty());
            let open = dialog::show(ui.ctx(), what, 460.0, |ui| {
                controls::hint(ui, match p.kind { "setting" => "The dealer sees and changes it under Properties.", "action" => "A button on the driver's Actions tab.", "command" => "Can be picked in programming.", _ => "Programming can start when this happens." });
                controls::row(ui, "Name", |ui| controls::field(ui, &mut p.name, "Name", 0.0));
                if p.kind == "setting" {
                    controls::row(ui, "Type", |ui| controls::choice(ui, "Type", &mut p.ty, &[("STRING", "Text"), ("LIST", "One of a list"), ("RANGED_INTEGER", "Number"), ("PASSWORD", "Password"), ("LABEL", "Heading")], 0.0));
                    match p.ty { "LIST" => { controls::row(ui, "Choices", |ui| controls::field(ui, &mut p.choices, "Off, Low, High", 0.0)); } "RANGED_INTEGER" => { controls::row(ui, "From, to", |ui| controls::field(ui, &mut p.choices, "0, 100", 0.0)); } _ => {} }
                    if !matches!(p.ty, "LABEL" | "PASSWORD") { controls::row(ui, "Default", |ui| controls::field(ui, &mut p.default, "Default value", 0.0)); }
                }
            }, |ui| { yes = controls::button_with(ui, Icon::None, "Insert", Tone::Primary, ready, "Fill in the name (and the choices) first").clicked(); no = controls::button(ui, Icon::None, "Cancel").clicked(); });
            if yes { self.then(After::Part, cx) } else if no || !open { self.part = None }
        }
        let making = self.jobs.running(|t| matches!(t, Todo::New));
        if let Some(n) = &mut self.new {
            // The device types, plain ones first, then the combos (a TV that is also a VCR, and so on).
            let dts = c4_area_drivers::codes::device_types();
            let (mut yes, mut no, mut enter) = (false, false, false);
            let missing = if n.name.trim().is_empty() { "Type the name of the driver." } else if n.maker.trim().is_empty() { "Type the manufacturer." } else if n.control != "network" && n.kind.is_none() { "Choose the type of device." } else { "" };
            let before = (n.control, n.kind, n.address);
            // The list of types was open when the key came: it was for the list.
            let list_open = egui::Popup::is_any_open(ui.ctx());
            let open = dialog::show(ui.ctx(), "Create New Driver", 520.0, |ui| {
                let name = controls::row(ui, "Name", |ui| controls::field(ui, &mut n.name, "Name of the driver", 0.0));
                // The name is the first thing to type: the cursor is there when the window opens.
                if std::mem::take(&mut n.fresh) { name.request_focus() }
                let maker = controls::row(ui, "Manufacturer", |ui| controls::field(ui, &mut n.maker, "Who makes the device, or your company", 0.0));
                if controls::row(ui, "Control Method", |ui| controls::segments(ui, &mut n.control, &[("network", "Network or other"), ("ir", "IR"), ("serial", "Serial")])) { n.asked = false }
                let mut model = None;
                if n.control == "network" {
                    controls::switch(ui, &mut n.address, "It talks to a device on the network (adds an address property)");
                    controls::hint(ui, "It starts as a small driver with Lua code that works: one property, one action, one command and one event.");
                } else {
                    let types: Vec<kit::pickers::Item> = dts.iter().enumerate().map(|(i, (name, proxy, combo))| { let k = data::kind_name(proxy); kit::pickers::Item::new(i as i64, *name, if *combo { "Two or three devices in one".into() } else if k.eq_ignore_ascii_case(name) { String::new() } else { k }, kit::kind::icon_of(&data::facts(proxy, "", name, "", false))) }).collect();
                    controls::row(ui, "Device Type", |ui| kit::pickers::pick(ui, "Device Type", &mut n.kind, &types, "Choose what it is", 0.0));
                    model = Some(controls::row(ui, "Model", |ui| controls::field(ui, &mut n.model, "Model number, if there is one", 0.0)));
                    controls::hint(ui, "Next you fill in the codes that are sent, the inputs, and the macros.");
                }
                // The type is chosen: the next thing to type is the model, and Enter goes on from there.
                if n.kind.is_some() && n.kind != before.1 && let Some(m) = &model { m.request_focus() }
                // Enter creates it wherever the cursor is, or says what is missing and goes there. An Enter that chose a type or
                // turned a switch did only that.
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !list_open && !egui::Popup::is_any_open(ui.ctx()) && before == (n.control, n.kind, n.address) {
                    if missing.is_empty() { enter = true } else { n.asked = true; if n.name.trim().is_empty() { name.request_focus() } else if n.maker.trim().is_empty() { maker.request_focus() } }
                }
                if !missing.is_empty() { ui.label(egui::RichText::new(missing).color(if n.asked { colors().danger } else { colors().muted })); }
            }, |ui| { yes = controls::button_with(ui, Icon::None, "Create", Tone::Primary, missing.is_empty() && !making, if making { "Working on it" } else { missing }).clicked(); no = controls::button(ui, Icon::None, "Cancel").clicked(); });
            if (yes || enter && !no && open) && !making {
                cx.settings.set("drivers.maker", n.maker.trim());
                self.jobs.start(Todo::New, cx.run("drivers", "workshop_new", json!({ "name": n.name.trim(), "maker": n.maker.trim(), "address": n.address, "control": n.control, "type": n.kind.and_then(|i| dts.get(i as usize)).map_or("", |t| t.0), "model": n.model.trim() })))
            } else if no || !open { self.new = None }
        }
    }
}

/// The folder a driver's own folder stands in, and its name: "Workshop/porch_lamp".
fn place_of(folder: &str) -> String { let p: Vec<&str> = folder.split(['/', '\\']).filter(|p| !p.is_empty()).collect(); p[p.len().saturating_sub(2)..].join("/") }

fn s(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or("").into() }

/// The file a driver opens with: its code, else its description, else the first text there is.
fn first_file(files: &[File]) -> Option<String> {
    ["driver.lua", "driver.xml"].iter().find(|n| files.iter().any(|f| f.name == **n)).map(|n| n.to_string()).or_else(|| files.iter().find(|f| f.text).map(|f| f.name.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_copies_of_a_driver_are_told_apart_by_their_folders() { assert_eq!((place_of("/home/demo/Workshop/porch_lamp"), place_of("C:\\Work\\porch_lamp"), place_of("lamp")), ("Workshop/porch_lamp".into(), "Work/porch_lamp".into(), "lamp".into())) }
    #[test]
    fn an_infrared_driver_opens_with_its_description() {
        let f = |n: &str, text: bool| File { name: n.into(), size: 1, text };
        assert_eq!(first_file(&[f("driver.xml", true), f("driver.lua", true)]).as_deref(), Some("driver.lua"));
        // A copy of a .c4i has only its description.
        assert_eq!(first_file(&[f("icon.png", false), f("driver.xml", true)]).as_deref(), Some("driver.xml"));
        assert_eq!(first_file(&[f("icon.png", false), f("notes.txt", true)]).as_deref(), Some("notes.txt"));
        assert_eq!(first_file(&[f("icon.png", false)]), None);
    }
}

/// A try-out as lines: each step, what it did under it.
fn tried(v: &Value) -> Vec<Line> {
    let mut out = Vec::new();
    for st in v["steps"].as_array().into_iter().flatten() {
        let e = &st["error"];
        if e.is_null() { out.push(Line { icon: Some(Icon::Ok), text: s(st, "what"), ..Default::default() }) }
        else { out.push(Line { icon: Some(Icon::Error), file: s(e, "file"), line: e["line"].as_u64().unwrap_or(0) as u32, text: format!("{}: {}{}", s(st, "what"), s(e, "text"), if e["maybe_not_real"] == true { " (it used something the stand-in does not have, so it may be fine on a controller)" } else { "" }), tone: 2 }) }
        for l in st["log"].as_array().into_iter().flatten() { let k = s(l, "kind"); out.push(Line { icon: Some(match k.as_str() { "event" => Icon::Event, "setting" => Icon::Settings, "sent" => Icon::Up, "timer" => Icon::Timer, "web" => Icon::Network, "variable" => Icon::Variable, "problem" => Icon::Warning, _ => Icon::Comment }), text: s(l, "text"), tone: if k == "problem" { 1 } else { 3 }, ..Default::default() }) }
    }
    for p in v["settings"].as_array().into_iter().flatten().filter(|p| p["before"] != p["after"]) { out.push(Line { icon: Some(Icon::Settings), text: format!("At the end, {} is {}", s(p, "name"), s(p, "after")), ..Default::default() }) }
    out
}
