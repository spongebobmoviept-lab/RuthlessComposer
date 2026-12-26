//! Guides: the documentation of every device, inside the program.
//!
//! * `side.rs`: the left side: search, the devices of the project, every guide there is, the help, what is on this computer.
//! * `cover.rs`: the page of one device: its guides, why each is there, notes.
//! * `sheet.rs`: the guide that is open, in the reader (the crate `reader`).
//! * `notes.rs`: the person's own notes on a model.
//! * `save.rs`: "Save all guides of this project" and "Save them all".
//! * `tab.rs`: the same for the Documentation tab of a device in System Design.
//!
//! Other screens open something here with [`area::Msg::Show`]`("docs")` and one of these:
//! `OpenItem { area: "docs", id }` (a device of the project), or `Other { to: "docs", what, data }` with
//! `open` (`{id}` or `{link}`, and `page`, `find`), `model` (`{maker, model, name, file}`), `search` (`{text}`).
mod cover;
pub mod data;
mod notes;
mod rows;
mod save;
mod sheet;
mod side;
mod support;
mod tab;

pub use tab::DeviceGuides;

use area::{Area, Command, Cx, Job, LiveEvent, Module, Msg, OpSet, Value, json, op_set};
use data::{Device, Kind};
use egui::{Key, Modifiers, Ui};
use kit::{About, Icon, Size, controls, pane, split};
use side::{Pick, Side};

pub fn module() -> Module { Module::new().area(Guides::default()).ops(ops()) }
/// The ops behind it, for a part that shows [`DeviceGuides`] and may be built without this page.
pub fn ops() -> OpSet {
    // So that an AI can read the PDF files that are added to a question.
    c4_ai::read_pdf_with(|b| c4_area_docs::pdf::load(b).map(|p| c4_area_docs::pdf::words(&p)));
    op_set!(c4_area_docs)
}

const ABOUT: About = About { icon: Icon::File, title: "Guides for every device", what: "Pick a device at the left, or type what you are looking for. A guide stays on this computer once you have opened it, so you can read it without internet.", when: "When you stand in front of a device and need its wiring, its reset or its lights explained.", example: "Type \"reset\" and the model, and open the line that fits. Before a job without internet: Save all guides of this project.", get: "The maker's own guides, the manuals inside the drivers, the Composer Pro help, and your own notes." };

/// What the right side shows.
#[derive(Default, Clone, PartialEq)]
enum Show { #[default] Nothing, /** With the device it was opened from. */ Guide(sheet::Wanted, Option<Kind>), Device(Kind), Note(String, String) }

#[derive(Default)]
pub struct Guides {
    side: Side,
    sheet: sheet::Sheet,
    notes: notes::Notes,
    show: Show,
    /// What was shown before it, for Back.
    trail: Vec<Show>,
    refresh: Option<Job>,
    /// The guide of the last time was opened again.
    started: bool,
}

impl Guides {
    fn pick(&mut self, p: Pick, cx: &mut Cx) {
        self.notes.leave(cx);
        let to = match p {
            Pick::Device(k) => Show::Device(k),
            Pick::Note(k, t) => Show::Note(k, t),
            Pick::Guide(w, of) => { self.keep(&w, cx); self.sheet.open(w.clone()); Show::Guide(w, of) }
            Pick::Place(w, words, page) => { self.keep(&w, cx); self.sheet.open_at(w.clone(), &words, page); Show::Guide(w, None) }
        };
        self.turn(to);
        cx.ctx.request_repaint();
    }
    fn turn(&mut self, to: Show) {
        // The same guide from another list is the same place.
        let same = match (&to, &self.show) { (Show::Guide(a, _), Show::Guide(b, _)) => a.id == b.id, (a, b) => a == b };
        let before = std::mem::replace(&mut self.show, to);
        if !same { self.trail.push(before); if self.trail.len() > 50 { self.trail.remove(0); } }
    }
    fn back(&mut self, cx: &mut Cx) {
        let Some(s) = self.trail.pop() else { return };
        self.notes.leave(cx);
        if let Show::Guide(w, _) = &s { self.sheet.open(w.clone()) }
        self.show = s;
    }
    /// Back, and where one is: every step of it can be clicked.
    fn place(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.show == Show::Nothing && self.trail.is_empty() { return }
        let (mut back, mut to) = (false, None);
        controls::toolbar(ui, |ui| {
            back = ui.add_enabled_ui(!self.trail.is_empty(), |ui| controls::icon_button(ui, Icon::Left, "Back to the one before").clicked()).inner;
            let step = |ui: &mut Ui| { controls::hint(ui, ">"); };
            if self.show == Show::Nothing { controls::hint(ui, "Start"); return }
            if controls::link(ui, "Start").on_hover_text("The first page of Guides").clicked() { to = Some(Show::Nothing) }
            step(ui);
            let name = match &self.show {
                Show::Guide(w, of) => {
                    if let Some(k) = of { if controls::link(ui, device_name(k, cx).as_str()).on_hover_text("All about this device").clicked() { to = Some(Show::Device(k.clone())) } step(ui) }
                    else if w.id.starts_with("help/") { controls::hint(ui, "Composer Pro help"); step(ui) }
                    if w.title.is_empty() { w.id.clone() } else { w.title.clone() }
                }
                Show::Device(k) => { controls::hint(ui, if k.item.is_some() { "This project" } else { "Other devices" }); step(ui); device_name(k, cx) }
                Show::Note(_, t) => { controls::hint(ui, "My notes"); step(ui); t.trim_start_matches("My notes: ").to_string() }
                Show::Nothing => String::new(),
            };
            ui.add(egui::Label::new(egui::RichText::new(name).font(kit::theme::small()).color(kit::colors().text)).truncate());
        });
        if back { self.back(cx) } else if let Some(s) = to { self.notes.leave(cx); self.turn(s) }
    }
    /// The next start opens it again.
    fn keep(&self, w: &sheet::Wanted, cx: &mut Cx) { if w.outside.is_empty() { cx.settings.set("docs.open", json!({ "id": w.id, "title": w.title })) } }

    fn main(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.place(ui, cx);
        match &self.show {
            Show::Nothing => { ABOUT.fill(ui, &[]); }
            Show::Guide(_, of) if self.sheet.is_open() => { let of = of.clone(); if let Some(w) = self.sheet.show(ui, cx, true) { self.pick(Pick::Guide(w, of), cx) } }
            Show::Guide(..) => { ABOUT.fill(ui, &[]); }
            Show::Device(k) => {
                let k = k.clone();
                match cover::show(ui, cx, &k, &mut self.notes, &mut self.side.watch) {
                    Some(cover::Out::Open(g)) => self.pick(Pick::Guide((&g).into(), Some(k.clone())), cx),
                    Some(cover::Out::Search(t)) => self.side.search(&t),
                    Some(cover::Out::Item(id)) => cx.publish(Msg::OpenItem { area: "system", id }),
                    None => {}
                }
                if let Some(s) = cover::known(cx, &k).shelf { self.side.learn(&s) }
            }
            Show::Note(key, title) => {
                let (key, title) = (key.clone(), title.clone());
                controls::pane_title(ui, &format!("My notes: {}", title.trim_start_matches("My notes: ")), |_| {});
                controls::padded(ui, |ui| self.notes.show(ui, cx, &json!({ "key": key }), 18));
            }
        }
    }
}

/// What a device is called, as far as it was read.
fn device_name(k: &Kind, cx: &Cx) -> String {
    let d = &k.device;
    let own = [&d.name, &d.model, &d.file].into_iter().find(|t| !t.is_empty()).cloned();
    own.or_else(|| cover::known(cx, k).shelf.map(|s| s.name().to_string())).unwrap_or_else(|| "Device".into())
}

impl Area for Guides {
    fn key(&self) -> &'static str { "docs" }
    fn name(&self) -> &'static str { "Guides" }
    fn icon(&self) -> Icon { data::book() }
    fn order(&self) -> i32 { 75 }
    fn alone(&self) -> bool { true }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if !std::mem::replace(&mut self.started, true) && matches!(self.show, Show::Nothing) && let Some(v) = cx.settings.get("docs.open").cloned() && let Some(id) = v["id"].as_str() {
            let w = sheet::Wanted::new(id, v["title"].as_str().unwrap_or(""));
            self.sheet.open(w.clone());
            self.turn(Show::Guide(w, None));
        }
        if let Some(r) = self.refresh.as_mut().and_then(Job::take) { self.refresh = None; match r { Ok(v) => { cx.ok(format!("The list has {} guides", v["guides"])); cx.ops.refresh("docs") } Err(e) => cx.error(&e) } }
        let [left, main] = split::columns(ui, "docs", [Size::Fixed(330.0, 240.0), Size::Rest(420.0)]);
        let open = match &self.show { Show::Guide(..) => self.sheet.id().to_string(), Show::Note(k, _) => format!("note/{k}"), _ => String::new() };
        if let Some(p) = pane(ui, left, |ui| self.side.show(ui, cx, &open)) { self.pick(p, cx) }
        pane(ui, main, |ui| self.main(ui, cx));
    }

    fn commands(&self, cx: &Cx) -> Vec<Command> {
        let on = cx.ops.is_connected();
        vec![
            Command::new("docs.find", "Find in this guide", Icon::Search).menu("Edit").key(Modifiers::COMMAND, Key::F),
            Command::new("docs.search", "Search all guides", Icon::Search).menu("Edit").key(Modifiers::COMMAND | Modifiers::SHIFT, Key::F),
            Command::new("docs.back", "Back to the guide before", Icon::Left).menu("View").key(Modifiers::ALT, Key::ArrowLeft).only_if(!self.trail.is_empty(), "This is the first one"),
            Command::new("docs.save", "Save all guides of this project", Icon::Download).menu("Tools").only_if(on && !self.side.save.running(), if on { "It is running already" } else { "Connect to a system first" }),
            Command::new("docs.refresh", "Read the maker's list of guides again", Icon::Refresh).menu("Tools").only_if(self.refresh.is_none(), "It is on its way"),
        ]
    }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        match id {
            "docs.find" => if matches!(self.show, Show::Guide(..)) && self.sheet.reader.paper().is_some() { self.sheet.reader.start_find() } else { self.side.to_search = true },
            "docs.search" => self.side.to_search = true,
            "docs.back" => self.back(cx),
            "docs.save" => self.side.save.start(cx),
            "docs.refresh" if self.refresh.is_none() => { self.refresh = Some(cx.run("docs", "refresh", json!({}))); kit::toast::info(cx.ctx, "Reading the maker's list again...") },
            _ => {}
        }
        cx.ctx.request_repaint();
    }

    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::OpenItem { area: "docs", .. } | Msg::Other { to: "docs", .. }) }
    fn receive(&mut self, m: Msg, cx: &mut Cx) {
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        match m {
            Msg::OpenItem { id, .. } => { self.side.reveal(id); self.pick(Pick::Device(Kind { item: Some(id), device: Device::default() }), cx) }
            Msg::Other { what: "search", data, .. } => self.side.search(&text(&data, "text")),
            Msg::Other { what: "model", data, .. } => {
                let k = Kind { item: None, device: serde_json::from_value(data).unwrap_or_default() };
                self.side.add(k.clone());
                self.pick(Pick::Device(k), cx);
            }
            Msg::Other { what: "open", data, .. } => {
                let (link, title) = (text(&data, "link"), text(&data, "title"));
                let id = Some(text(&data, "id")).filter(|i| !i.is_empty()).or_else(|| c4_area_docs::links::id_of(&link));
                let Some(id) = id else { return };
                let title = if title.is_empty() { link.trim_start_matches("https://").to_string() } else { title };
                let w = sheet::Wanted { id, title, link, ..Default::default() };
                self.pick(Pick::Place(w, text(&data, "find"), data["page"].as_u64().unwrap_or(1) as usize), cx);
            }
            _ => {}
        }
    }

    fn events(&self) -> &'static [&'static str] { &["docs."] }
    fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) {
        match e.name.as_str() {
            "docs.save" => { self.side.save.event(&e.data, cx.ctx.input(|i| i.time)); if !self.side.save.running() { cx.ops.refresh("docs") } }
            // While a whole project is saved something changes every second; once at the end is enough.
            "docs.changed" if !self.side.save.running() => cx.ops.refresh("docs"),
            _ => {}
        }
    }
}
