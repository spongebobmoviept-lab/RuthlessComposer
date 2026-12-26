//! The left side: one search over everything; the devices of the open project with their guides, and those that OvrC or a
//! scan of the network knows beside them; every guide of the maker by brand; the contents of the help; and what is on this
//! computer.
use crate::data::{Device, Every, Found, Guide, Help, Kind, Project, Saved, Shelf, Status, day, icon_of, size};
use crate::rows::{Row, head, piece, row};
use crate::save::Save;
use crate::sheet::{self, Wanted};
use crate::support::{self, Hits, Watch};
use area::{Cx, Value, json};
use c4_area_docs::links;
use egui::{Key, Modifiers, Ui};
use kit::{Icon, Node, Tree, controls, menu, states, tree};
use std::collections::HashMap;
use std::sync::Arc;

/// Looks this long after the last letter, in seconds.
const REST: f64 = 0.2;
/// The support page is asked later: only for what somebody has finished typing.
const REST_THERE: f64 = 0.9;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Hash)]
pub enum Tab { #[default] Project, Help, Saved, All }

/// What a row of a list is.
#[derive(Clone, Debug)]
enum What { Device(Kind), Guide(Box<Guide>), Topic(String, String), Note(String, String), All, /** Opens and closes only. */ Fold }

/// What somebody chose here.
pub enum Pick {
    Device(Kind),
    /// A guide, and the device it stood under.
    Guide(Wanted, Option<Kind>),
    /// A guide at the words that were searched for, from this page on.
    Place(Wanted, String, usize),
    /// A note, by its name.
    Note(String, String),
}

/// A list and what its rows stand for, made again only when what it shows has changed.
struct List<S> { tree: Tree, nodes: Vec<Node>, what: HashMap<i64, What>, from: Option<S> }
impl<S> Default for List<S> { fn default() -> Self { List { tree: Tree::default(), nodes: vec![], what: HashMap::new(), from: None } } }
impl<S> List<S> {
    fn put(&mut self, node: Node, w: What) { self.what.insert(node.id, w); self.nodes.push(node) }
    fn clear(&mut self) { self.nodes.clear(); self.what.clear() }
}
/// What the list of the project was made from.
#[derive(Clone)]
struct Made { project: Option<Arc<Project>>, others: Option<Arc<Project>>, looked: usize, all: bool }
/// Devices that OvrC or a scan of the network knows and the project does not have, each with where it was seen.
#[derive(Default)]
struct Others { from: Option<Sources>, list: Vec<(Device, String)> }
type Sources = [Option<usize>; 3];
impl Others {
    /// Nothing is searched for it: OvrC answers when somebody is signed in, the network with its last scan.
    fn read(&mut self, cx: &Cx, project: &Option<Arc<Project>>) {
        let get = |area: &str, op: &str| if cx.ops.has(area) { cx.ops.read::<Value>(area, op, json!({})).value } else { None };
        let (cloud, net) = (get("ovrc", "house"), get("net", "devices"));
        let at = |v: &Option<Arc<Value>>| v.as_ref().map(|v| Arc::as_ptr(v) as usize);
        let from = [at(&cloud), at(&net), project.as_ref().map(|p| Arc::as_ptr(p) as usize)];
        if self.from == Some(from) { return }
        self.from = Some(from);
        let empty = vec![];
        let rows = |v: &Option<Arc<Value>>| v.as_ref().and_then(|v| v["devices"].as_array().cloned()).unwrap_or_default();
        let same = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        let mut seen: Vec<String> = project.as_ref().map_or(&empty, |p| &p.devices).iter().map(|s| same(&s.device.model)).collect();
        self.list.clear();
        for (v, maker, place) in rows(&cloud).iter().map(|v| (v, "brand", "in OvrC")).chain(rows(&net).iter().map(|v| (v, "maker", "on the network"))) {
            let text = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
            // Without a model nobody can say which guide is the right one.
            let model = text("model");
            if model.is_empty() || v["mark"] == "gone" || seen.contains(&same(&model)) { continue }
            seen.push(same(&model));
            self.list.push((Device { maker: text(maker), model, ..Default::default() }, place.into()));
        }
        self.list.truncate(500);
    }
    /// The guides of them, by the list this computer has.
    fn shelves(&self, cx: &Cx) -> Option<Arc<Project>> {
        if self.list.is_empty() { return None }
        let models: Vec<Value> = self.list.iter().map(|(d, _)| json!({ "maker": d.maker, "model": d.model })).collect();
        cx.ops.read::<Project>("docs", "for_models", json!({ "models": models })).value
    }
}

#[derive(Default)]
pub struct Side {
    text: String,
    /// What is searched for: the text, a moment after the last letter.
    asked: String,
    typed: f64,
    pub to_search: bool,
    field: Option<egui::Id>,
    /// The row of the results the keyboard is on.
    at: Option<usize>,
    /// The one that was brought into view last.
    shown: Option<usize>,
    found: Option<Arc<Found>>,
    tab: Option<Tab>,
    project: List<Made>,
    help: List<Arc<Help>>,
    saved: List<Arc<Saved>>,
    every: List<(Arc<Every>, bool)>,
    others: Others,
    /// Devices that were opened: with what the maker's site had beside its list.
    looked: HashMap<String, Arc<Shelf>>,
    looks: usize,
    /// Devices from elsewhere, for example a driver that is not in the project.
    extra: Vec<Kind>,
    /// Show this device in the list as soon as the list is here.
    reveal: Option<i64>,
    pub save: Save,
    pub watch: Watch,
    /// What the support page is asked for, and what it had.
    there: String,
    hits: Option<Arc<Hits>>,
    /// Only the support page is searched.
    only: bool,
}

impl Side {
    pub fn search(&mut self, text: &str) { self.text = text.into(); self.typed = 0.0; self.to_search = true }
    pub fn is_searching(&self) -> bool { !self.asked.is_empty() }
    /// A device that is not in the project.
    pub fn add(&mut self, k: Kind) { self.text.clear(); self.tab = Some(Tab::Project); if !self.extra.contains(&k) { self.extra.insert(0, k.clone()); self.extra.truncate(12); self.looks += 1 } self.project.tree.select(device_row(&k)) }
    pub fn reveal(&mut self, item: i64) { self.text.clear(); self.tab = Some(Tab::Project); self.reveal = Some(item) }
    /// What was found out about a device since the list was made.
    pub fn learn(&mut self, s: &Arc<Shelf>) {
        let key = Kind { item: None, device: s.device.clone() }.key();
        if self.looked.get(&key).is_none_or(|o| !Arc::ptr_eq(o, s)) { self.looked.insert(key, s.clone()); self.looks += 1 }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, open: &str) -> Option<Pick> {
        let status = cx.ops.read::<Status>("docs", "status", json!({}));
        controls::pane_title(ui, "Guides", |ui| self.more(ui, cx, status.value.as_deref()));
        let tab = *self.tab.get_or_insert_with(|| match cx.settings.get("docs.tab").and_then(Value::as_i64) { Some(1) => Tab::Help, Some(2) => Tab::Saved, Some(3) => Tab::All, _ => Tab::Project });
        let mut out = None;
        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 9, bottom: 8 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if self.field(ui) { out = self.enter() }
            if self.is_searching() { return }
            let mut t = tab;
            if controls::segments(ui, &mut t, &[(Tab::Project, "This project"), (Tab::All, "All"), (Tab::Help, "Help"), (Tab::Saved, "Saved")]) { self.tab = Some(t); cx.settings.set("docs.tab", t as i64) }
            match t {
                Tab::Project => self.save.show(ui, cx, &status, None),
                Tab::All => {
                    let n = self.every.from.as_ref().map_or((0, 0), |(e, _)| (e.guides.iter().filter(|g| g.guide.here).count(), e.guides.iter().filter(|g| g.guide.here && g.guide.saved).count()));
                    self.save.show(ui, cx, &status, Some(n));
                    ui.horizontal(|ui| for (key, text, tip) in [("docs.by_kind", "By kind", "Installation guides together, data sheets together. Off: by product"), ("docs.papers", "Also declarations and brochures", "The papers of the authorities, brochures and the like")] {
                        let on = cx.settings.flag(key);
                        if controls::chip(ui, text, on).on_hover_text(tip).clicked() { cx.settings.set(key, !on) }
                    });
                }
                _ => {}
            }
        });
        if out.is_some() { return out }
        if self.is_searching() { return self.results(ui, cx, open) }
        match self.tab.unwrap_or_default() { Tab::Project => self.project(ui, cx, open), Tab::Help => self.help(ui, cx, open), Tab::Saved => self.saved(ui, cx, open), Tab::All => self.all(ui, cx, open) }
    }

    fn more(&mut self, ui: &mut Ui, cx: &mut Cx, s: Option<&Status>) {
        let r = controls::icon_button(ui, Icon::More, "More");
        egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(230.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            let all = cx.settings.flag("docs.all");
            if menu::item_with(ui, Icon::None, "Show devices without guides", "", Some(all), "").clicked() { cx.settings.set("docs.all", !all) }
            menu::separator(ui);
            let old = s.and_then(|s| s.list.as_ref()).map(|l| format!("{} guides, read {}", l.guides, day(l.read_on))).unwrap_or_else(|| "The list was not read yet".into());
            if menu::item(ui, Icon::Refresh, "Read the maker's list again", "").on_hover_text(old).clicked() { cx.publish(area::Msg::Run("docs.refresh".into())) }
            if menu::item(ui, Icon::Jump, "Open the support site", "").on_hover_text(SUPPORT).clicked() { support(ui, "") }
            if let Some(s) = s && !s.saved.folder.is_empty() && menu::item(ui, Icon::Folder, "Open the folder with the guides", "").clicked() && let Err(e) = reader::outside::open(&s.saved.folder) { kit::toast::error(ui.ctx(), e) }
        });
    }

    // ------------------------------------------------------------ search

    /// The search field. True: Enter.
    fn field(&mut self, ui: &mut Ui) -> bool {
        let now = ui.input(|i| i.time);
        if self.field.is_some_and(|id| ui.memory(|m| m.has_focus(id))) && self.is_searching() {
            let rows = self.near().map_or(0, |f| f.guides.len() + f.inside.len() + f.help.len()) + self.hits.as_ref().map_or(0, |h| h.guides.len());
            let (up, down) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown)));
            if down && rows > 0 { self.at = Some(self.at.map_or(0, |n| (n + 1).min(rows - 1))) }
            if up { self.at = self.at.and_then(|n| n.checked_sub(1)) }
        }
        let r = kit::search(ui, &mut self.text, "Search guides, devices and the help", 0.0);
        self.field = Some(r.id);
        if std::mem::take(&mut self.to_search) { r.request_focus(); }
        // Escape takes the cursor out of the field, and empties it.
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) { self.text.clear() }
        if r.changed() { (self.typed, self.at) = (now, None) }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if enter { r.request_focus() }
        let want = self.text.trim();
        if want != self.asked {
            if enter || want.is_empty() || now - self.typed > REST { self.asked = want.into(); if want.is_empty() { (self.found, self.hits) = (None, None) } } else { ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((REST - (now - self.typed)).clamp(0.01, REST))) }
        }
        // Words that are not finished yet are no question for the support page.
        if self.asked != self.there {
            let rest = REST_THERE - (now - self.typed);
            if enter || rest <= 0.0 || self.asked.is_empty() { self.there = self.asked.clone() } else { ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(rest)) }
        }
        enter
    }
    /// What was found outside the support page.
    fn near(&self) -> Option<Arc<Found>> { if self.only { Some(Arc::new(Found { help_complete: true, ..Default::default() })) } else { self.found.clone() } }
    /// Enter opens the row the keyboard is on, or the first.
    fn enter(&mut self) -> Option<Pick> {
        if let Some(w) = address(&self.asked) { return Some(Pick::Guide(w, None)) }
        let f = self.near()?;
        let n = self.at.unwrap_or(0);
        self.at = Some(n);
        self.row_of(&f, n)
    }
    fn row_of(&self, f: &Found, n: usize) -> Option<Pick> {
        let (g, i) = (f.guides.len(), f.inside.len());
        if n < g { return Some(Pick::Guide((&f.guides[n]).into(), None)) }
        if let Some(x) = f.inside.get(n - g) {
            if let Some(key) = x.id.strip_prefix("note/") { return Some(Pick::Note(key.into(), x.title.clone())) }
            return Some(Pick::Place(Wanted::new(&x.id, &x.title), piece(&x.line, &self.asked), x.page));
        }
        let Some(t) = f.help.get(n - g - i) else { return self.hits.as_ref()?.guides.get(n - g - i - f.help.len()).map(|h| Pick::Guide((&h.guide).into(), None)) };
        Some(Pick::Place(Wanted::new(&t.id, &t.title), if t.line.is_empty() { String::new() } else { self.asked.clone() }, 1))
    }
    fn results(&mut self, ui: &mut Ui, cx: &mut Cx, open: &str) -> Option<Pick> {
        let r = cx.ops.read::<Found>("docs", "search", json!({ "text": self.asked, "limit": 60 }));
        // The old answer stays until the new one is here: nothing flickers while one types.
        if let Some(f) = &r.value { self.found = Some(f.clone()) }
        let door = self.watch.look(ui, cx);
        let inside = door.as_ref().is_some_and(|d| d.signed_in);
        if door.is_none() { self.only = false }
        else {
            // Its rows stand below all others: how many there are is said up here.
            let there = match self.hits.as_ref().map_or(0, |h| h.total) { 0 => "Support page".into(), n => format!("Support page ({n})") };
            let bar = egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 0, bottom: 6 });
            bar.show(ui, |ui| if controls::segments(ui, &mut self.only, &[(false, "Everywhere"), (true, &there)]) { self.at = None });
        }
        if !inside { self.hits = None }
        let asking = inside && !self.there.is_empty() && address(&self.there).is_none();
        let beyond = asking.then(|| support::search(cx, &self.there));
        if let Some(h) = beyond.as_ref().and_then(|b| b.value.as_ref()) { self.hits = Some(h.clone()) }
        let waits = asking && (self.there != self.asked || beyond.as_ref().is_some_and(|b| b.busy));
        let short = address(&self.asked);
        let Some(f) = self.near() else {
            if let Some(w) = &short { if self.address_row(ui, w) { return short.map(|w| Pick::Guide(w, None)) } }
            match r.error { Some(e) if !r.busy => { if states::error(ui, "The search did not work", &e.message) { cx.ops.refresh("docs/search") } } _ => states::loading(ui, "Searching...") }
            return None;
        };
        let mut out = None;
        if let Some(p) = &f.problem { unread(ui, cx, p) }
        let (at, mut shown) = (self.at, self.shown);
        kit::scroll(ui, "found", |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            if let Some(w) = &short && self.address_row(ui, w) { out = Some(Pick::Guide(w.clone(), None)) }
            let words = &self.asked;
            let count = |shown: usize, all: usize| if all > shown { format!("{shown} of {all}") } else { all.to_string() };
            let mut n = 0;
            let mut put = |ui: &mut Ui, r: Row| {
                let on = at == Some(n);
                let resp = row(ui, &Row { on: on || r.on, ..r });
                if on && at != shown { resp.scroll_to_me(None); shown = at }
                n += 1;
                resp.clicked().then_some(n - 1)
            };
            let mut hit = None;
            if !f.guides.is_empty() { head(ui, "Guides", &count(f.guides.len(), f.total.guides)) }
            for g in &f.guides { hit = hit.or(put(ui, Row { icon: icon_of(&g.kind), away: !g.saved, title: &g.title, right: if g.saved { "saved" } else { "" }, line: &g.says(), words, on: g.id == open })) }
            if !f.inside.is_empty() { head(ui, "Inside saved guides", &count(f.inside.len(), f.total.inside)) }
            for g in &f.inside { hit = hit.or(put(ui, Row { icon: icon_of(&g.kind), title: &g.title, right: &if g.pages > 1 { format!("page {}", g.page) } else { String::new() }, line: &g.line, words, ..Default::default() })) }
            if !f.help.is_empty() { head(ui, "Composer Pro help", &count(f.help.len(), f.total.help)) }
            for t in &f.help { hit = hit.or(put(ui, Row { icon: Icon::Help, away: !t.saved, title: &t.title, line: &t.line, words, on: t.id == open, ..Default::default() })) }
            if let Some(door) = &door {
                let hits = self.hits.clone().unwrap_or_default();
                head(ui, "From the support page", &if inside && !waits { count(hits.guides.len(), hits.total) } else { String::new() });
                for g in &hits.guides { hit = hit.or(put(ui, support::as_row(g, &g.says(), words, open))) }
                egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| {
                    if !inside { support::signed_out(ui, cx, door) }
                    else if waits { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking the support page..."); }); }
                    else if let Some(e) = beyond.as_ref().and_then(|b| b.error.as_ref()) { states::note(ui, Icon::Offline, &e.message) }
                    else {
                        if hits.guides.is_empty() && hits.problem.is_none() { controls::hint(ui, "Nothing with these words."); }
                        support::missing(ui, &hits);
                    }
                });
            }
            if let Some(h) = hit { self.at = Some(h); out = self.row_of(&f, h) }
            const SITE: &str = "Look on the support site";
            if n == 0 && short.is_none() && !r.busy && !waits && !self.only {
                if states::offer(ui, Icon::Search, "Nothing found", &format!("Try fewer words, or only the model number. {SUPPORT}"), &[(Icon::Jump, SITE)]).is_some() { support(ui, words) }
            } else {
                ui.add_space(6.0);
                egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| if controls::button(ui, Icon::Jump, SITE).on_hover_text(SUPPORT).clicked() { support(ui, words) });
            }
            if f.problem.is_none() && !f.help_complete { egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| controls::hint(ui, "The words of the help are still being read. Until then only its titles are searched.")); }
        });
        self.shown = shown;
        out
    }
    /// A short address as it is printed on the leaflet in the box.
    fn address_row(&self, ui: &mut Ui, w: &Wanted) -> bool { row(ui, &Row { icon: Icon::Jump, title: &format!("Open {}", w.title), line: "The guide at this address", ..Default::default() }).clicked() }

    // ------------------------------------------------------------ the project

    fn project(&mut self, ui: &mut Ui, cx: &mut Cx, open: &str) -> Option<Pick> {
        let all = cx.settings.flag("docs.all");
        let loaded = cx.ops.read::<Project>("docs", "for_project", json!({}));
        let project = loaded.value.clone();
        self.others.read(cx, &project);
        let others = self.others.shelves(cx);
        let beside = others.as_ref().is_some_and(|o| o.devices.iter().any(|s| !s.guides.is_empty()));
        if project.is_none() && self.extra.is_empty() && !beside {
            match &loaded.error {
                Some(e) if e.code == "not_connected" => states::empty(ui, Icon::Project, "No project is open", "The devices of a project and their guides stand here once you are connected. The search, the help and what you saved work without it."),
                Some(e) if !loaded.busy => { if states::error(ui, "The devices could not be read", &e.message) { cx.ops.refresh("docs/for_project") } }
                _ => states::loading(ui, "Looking up the guides of this project..."),
            }
            return None;
        }
        for k in self.extra.clone() { if let Some(s) = crate::cover::known(cx, &k).shelf { self.learn(&s) } }
        let same = self.project.from.as_ref().is_some_and(|m| m.all == all && m.looked == self.looks && match (&m.project, &project) { (Some(a), Some(b)) => Arc::ptr_eq(a, b), (None, None) => true, _ => false } && match (&m.others, &others) { (Some(a), Some(b)) => Arc::ptr_eq(a, b), (None, None) => true, _ => false });
        if !same { self.make_project(project.clone(), others, all) }
        if let (Some(id), Some(p)) = (self.reveal, &project) {
            self.reveal = None;
            let first = p.devices.iter().find(|s| s.items.iter().any(|i| i.id == id || i.device == id)).and_then(|s| s.items.first()).map(|i| i.id);
            if let Some(row) = self.project.what.iter().find(|(_, w)| first.is_some() && matches!(w, What::Device(k) if k.item == first)).map(|(r, _)| *r) { self.project.tree.select(row); self.project.tree.open.insert(row); }
        }
        if let Some(p) = project.as_ref().and_then(|p| p.problem.as_deref()) { unread(ui, cx, p) }
        if self.project.nodes.is_empty() { states::empty(ui, Icon::Device, "No guides for these devices", "No device of this project has a guide that is surely for it. \"Show devices without guides\" in the menu above lists them all."); return None }
        let out = self.project.tree.view(&self.project.nodes).single().show(ui);
        let list = &self.project;
        let mut todo = None;
        out.menu(|ui, id| match list.what.get(&id) {
            Some(What::Device(k)) => { if let Some(i) = k.item && menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked() { todo = Some(area::Msg::OpenItem { area: "system", id: i }) } }
            Some(What::Guide(g)) => if !g.link.is_empty() && menu::item(ui, Icon::Copy, "Copy its address", "").clicked() { ui.ctx().copy_text(g.link.clone()) },
            _ => {}
        });
        if let Some(m) = todo { cx.publish(m) }
        if !out.changed && out.activated.is_none() { self.follow(open, |s| &mut s.project); return None }
        let id = self.project.tree.one()?;
        match self.project.what.get(&id)?.clone() {
            What::Device(k) => { self.project.tree.open.insert(id); Some(Pick::Device(k)) }
            What::Guide(g) => {
                let l = &self.project;
                let at = l.nodes.iter().position(|n| n.id == id).unwrap_or(0);
                let of = l.nodes[..at].iter().rev().find_map(|n| match l.what.get(&n.id) { Some(What::Device(k)) => Some(k.clone()), _ => None });
                Some(Pick::Guide((&*g).into(), of))
            }
            What::Note(key, title) => Some(Pick::Note(key, title)),
            What::Fold => { let o = &mut self.project.tree.open; if !o.remove(&id) { o.insert(id); } None }
            What::All => { cx.settings.set("docs.all", true); None }
            What::Topic(..) => None,
        }
    }
    fn make_project(&mut self, project: Option<Arc<Project>>, others: Option<Arc<Project>>, all: bool) {
        self.project.clear();
        let mut hidden = 0;
        let none = vec![];
        let extra: Vec<(Kind, Arc<Shelf>)> = self.extra.iter().map(|k| { let key = k.key(); let s = self.looked.iter().find(|(n, s)| **n == key || s.device.file == k.device.file && !k.device.file.is_empty()).map(|(_, s)| s.clone()); (k.clone(), s.unwrap_or_else(|| Arc::new(Shelf { device: k.device.clone(), ..Default::default() }))) }).collect();
        for (k, s) in &extra { device(&mut self.project, k.clone(), s, "looked up", 0) }
        let of_project: Vec<Shelf> = project.as_ref().map_or(&none, |p| &p.devices).clone();
        for s in &of_project {
            let k = Kind { item: s.items.first().map(|i| i.id), device: s.device.clone() };
            // What was found when the device was opened is more than the list knows.
            let s = &match self.looked.get(&Kind { item: None, device: s.device.clone() }.key()) { Some(l) => Shelf { items: s.items.clone(), ..(**l).clone() }, None => s.clone() };
            if s.is_empty() && !all { hidden += 1; continue }
            let place = match s.items.as_slice() { [one] => one.room.clone(), many => many.len().to_string() };
            device(&mut self.project, k, s, &place, 0);
        }
        // Without the maker's list nobody knows whether there is one.
        let unread = project.as_ref().is_some_and(|p| p.problem.is_some());
        let says = match (hidden, unread) { (1, false) => "1 device without a guide".into(), (n, false) => format!("{n} devices without guides"), (1, true) => "1 more device".into(), (n, true) => format!("{n} more devices") };
        if hidden > 0 { self.project.put(Node::new(tree::key(&"hidden"), 0, says, Icon::None).muted(true), What::All) }
        // What stands in the house beside the project: a switch, an access point, a camera.
        let beside: Vec<(&Shelf, &str)> = others.iter().flat_map(|o| &o.devices).zip(self.others.list.iter().map(|o| o.1.as_str())).filter(|(s, _)| all || !s.guides.is_empty()).collect();
        if !beside.is_empty() {
            let row = tree::key(&"beside");
            if self.project.from.as_ref().is_none_or(|m| m.others.is_none()) { self.project.tree.open.insert(row); }
            self.project.put(Node::new(row, 0, "Also in OvrC and on the network", Icon::Network).detail(beside.len().to_string()), What::Fold);
            for (s, place) in beside {
                let k = Kind { item: None, device: s.device.clone() };
                let more = self.looked.get(&k.key()).cloned();
                device(&mut self.project, k, more.as_deref().unwrap_or(s), place, 1);
            }
        }
        self.project.from = Some(Made { project, others, looked: self.looks, all });
    }
    /// The row of the guide that is open is marked, also when it was opened from somewhere else.
    fn follow<S>(&mut self, open: &str, of: impl Fn(&mut Side) -> &mut List<S>) {
        let l = of(self);
        if open.is_empty() || l.tree.one().and_then(|r| l.what.get(&r)).is_some_and(|w| is(w, open)) { return }
        let mut hits = l.what.iter().filter(|(_, w)| is(w, open)).map(|(r, _)| *r);
        if let (Some(r), None) = (hits.next(), hits.next()) && l.tree.selected.iter().next() != Some(&r) { l.tree.selected = [r].into(); l.tree.cursor = Some(r) }
    }

    // ------------------------------------------------------------ the help, and what is here

    fn help(&mut self, ui: &mut Ui, cx: &mut Cx, open: &str) -> Option<Pick> {
        let h = cx.ops.read::<Help>("docs", "help", json!({})).show(ui, cx.ops, "Reading the contents of the help...")?;
        if self.help.from.as_ref().is_none_or(|o| !Arc::ptr_eq(o, &h)) {
            self.help.clear();
            for (n, t) in h.topics.iter().enumerate() {
                let under = h.topics.get(n + 1).is_some_and(|x| x.depth > t.depth);
                let id = tree::key(&("topic", n, &t.id));
                self.help.put(Node::new(id, t.depth, t.title.clone(), if under { Icon::Folder } else { Icon::Help }).detail(if t.saved { "saved" } else { "" }), What::Topic(t.id.clone(), t.title.clone()));
            }
            self.help.from = Some(h);
        }
        let out = self.help.tree.view(&self.help.nodes).single().empty("The help has no contents").show(ui);
        if !out.changed && out.activated.is_none() { self.follow(open, |s| &mut s.help); return None }
        let row = self.help.tree.one()?;
        let What::Topic(id, title) = self.help.what.get(&row)?.clone() else { return None };
        // A heading without a page only opens.
        if id.is_empty() || out.activated.is_some() { let o = &mut self.help.tree.open; if !o.remove(&row) { o.insert(row); } }
        (!id.is_empty()).then(|| Pick::Guide(Wanted::new(&id, &title), None))
    }

    /// Every guide of the maker: by brand, and in it by product or by kind.
    fn all(&mut self, ui: &mut Ui, cx: &mut Cx, open: &str) -> Option<Pick> {
        let (papers, kinds) = (cx.settings.flag("docs.papers"), cx.settings.flag("docs.by_kind"));
        let r = cx.ops.read::<Every>("docs", "all", json!({ "papers": papers }));
        let Some(e) = r.value else {
            match &r.error { Some(e) if !r.busy => unread(ui, cx, &e.message), _ => states::loading(ui, "Reading the maker's list of all guides...") }
            return None;
        };
        if self.every.from.as_ref().is_none_or(|(o, k)| !Arc::ptr_eq(o, &e) || *k != kinds) {
            self.every.clear();
            let mut list: Vec<_> = e.guides.iter().collect();
            if kinds { list.sort_by_key(|o| (o.brand != "Control4", &o.brand, &o.guide.kind, &o.guide.title)) }
            let (mut brand, mut part) = ("", "");
            for (n, o) in list.iter().enumerate() {
                let of = |o: &crate::data::Of| if kinds { o.guide.kind.clone() } else { o.product.clone() };
                if n == 0 || o.brand != brand {
                    (brand, part) = (&o.brand, "");
                    self.every.put(Node::new(tree::key(&("brand", brand)), 0, brand, Icon::Folder).detail(list.iter().filter(|x| x.brand == o.brand).count().to_string()), What::Fold);
                }
                let here = if kinds { &o.guide.kind } else { &o.product };
                if part != here || part.is_empty() {
                    part = here;
                    let title = if part.is_empty() { "Without a product" } else { part };
                    self.every.put(Node::new(tree::key(&("part", kinds, brand, part)), 1, title, if kinds { icon_of(part) } else { Icon::Device }).detail(list[n..].iter().take_while(|x| x.brand == o.brand && of(x) == *part).count().to_string()), What::Fold);
                }
                let g = &o.guide;
                let mut node = Node::new(tree::key(&("every", &g.id)), 2, if kinds { g.title.clone() } else { g.kind.clone() }, icon_of(&g.kind)).detail(if g.saved { "saved" } else { "" }).also(format!("{} {}", g.title, g.kind));
                if !g.saved { node.tint = Some(kit::colors().faint) }
                self.every.put(node, What::Guide(Box::new(g.clone())));
            }
            self.every.from = Some((e.clone(), kinds));
        }
        if e.hidden > 0 { egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 10, top: 0, bottom: 4 }).show(ui, |ui| controls::hint(ui, &format!("{} guides. {} declarations and brochures are left out.", e.guides.len(), e.hidden))); }
        let out = self.every.tree.view(&self.every.nodes).single().empty("The maker's list is empty").show(ui);
        if !out.changed && out.activated.is_none() { self.follow(open, |s| &mut s.every); return None }
        let row = self.every.tree.one()?;
        match self.every.what.get(&row)?.clone() {
            What::Guide(g) => Some(Pick::Guide((&*g).into(), None)),
            _ => { let o = &mut self.every.tree.open; if !o.remove(&row) { o.insert(row); } None }
        }
    }

    fn saved(&mut self, ui: &mut Ui, cx: &mut Cx, open: &str) -> Option<Pick> {
        let s = cx.ops.read::<Saved>("docs", "saved", json!({})).show(ui, cx.ops, "Looking what is here...")?;
        if self.saved.from.as_ref().is_none_or(|o| !Arc::ptr_eq(o, &s)) {
            self.saved.clear();
            for o in &s.guides {
                let g = Guide { id: o.id.clone(), title: o.title.clone(), kind: o.kind.clone(), link: o.link.clone(), saved: true, here: true, ..Default::default() };
                self.saved.put(Node::new(tree::key(&("saved", &o.id)), 0, o.title.clone(), sheet::icon(o)).detail(size(o.bytes)).also(o.kind.clone()), What::Guide(Box::new(g)));
            }
            for n in &s.notes { self.saved.put(Node::new(tree::key(&("note", &n.id)), 0, format!("My notes: {}", n.title), Icon::Edit), What::Note(n.id.trim_start_matches("note/").into(), n.title.clone())) }
            self.saved.from = Some(s);
        }
        if self.saved.nodes.is_empty() { states::empty(ui, Icon::Download, "Nothing is saved yet", "Every guide you open stays on this computer. \"Save all guides of this project\" gets them all at once."); return None }
        let out = self.saved.tree.view(&self.saved.nodes).single().show(ui);
        if !out.changed && out.activated.is_none() { self.follow(open, |s| &mut s.saved); return None }
        match self.saved.what.get(&self.saved.tree.one()?)?.clone() { What::Guide(g) => Some(Pick::Guide((&*g).into(), None)), What::Note(k, t) => Some(Pick::Note(k, t)), _ => None }
    }
}

/// What the button to the support site is for.
const SUPPORT: &str = "Articles, resets, patches and driver documentation of tech.control4.com need your dealer sign-in. Signed in, you find them in this search too. The button opens the site in the browser, with the words copied for its search field.";
fn support(ui: &Ui, words: &str) {
    if !words.trim().is_empty() { ui.ctx().copy_text(words.trim().to_string()); kit::toast::info(ui.ctx(), format!("\"{}\" is copied: paste it into the search of the support site", words.trim())) }
    ui.ctx().open_url(egui::OpenUrl::new_tab("https://tech.control4.com/"));
}
/// The maker's list could not be read: what stands below is only what this computer knows.
fn unread(ui: &mut Ui, cx: &mut Cx, why: &str) {
    egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 2, bottom: 6 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        states::note(ui, Icon::Offline, why);
        if controls::button(ui, Icon::Refresh, "Try again").clicked() { cx.publish(area::Msg::Run("docs.refresh".into())) }
    });
}
fn device_row(k: &Kind) -> i64 { tree::key(&("device", k.item, k.key())) }
fn is(w: &What, open: &str) -> bool { match w { What::Guide(g) => g.id == open, What::Topic(id, _) => id == open, What::Note(k, _) => open.strip_prefix("note/") == Some(k), _ => false } }

/// The rows of a device: its guides under it.
fn device(l: &mut List<Made>, k: Kind, s: &Shelf, place: &str, depth: usize) {
    let (row, key) = (device_row(&k), k.key());
    let d = &s.device;
    l.put(Node::new(row, depth, s.name(), s.icon()).detail(place).muted(s.is_empty()).also(format!("{} {} {} {}", d.maker, d.model, d.file, s.product.as_deref().unwrap_or(""))), What::Device(k));
    // Under its device a guide is named by its kind; two of a kind by their titles.
    for g in &s.guides {
        let twice = s.guides.iter().filter(|o| o.kind == g.kind).count() > 1;
        let mut n = Node::new(tree::key(&("guide", &key, &g.id)), depth + 1, if twice || g.kind == "Guide" { g.title.clone() } else { g.kind.clone() }, icon_of(&g.kind)).detail(if g.saved && !g.is_manual() { "saved" } else { "" }).also(g.title.clone());
        if !g.saved { n.tint = Some(kit::colors().faint) }
        l.put(n, What::Guide(Box::new(g.clone())));
    }
}

/// `ctrl4.co/abc-ig`, typed by hand.
fn address(text: &str) -> Option<Wanted> {
    let t = text.trim().trim_start_matches("https://").trim_start_matches("http://");
    if t.contains(' ') || !t.contains('/') || !t.contains('.') { return None }
    let link = format!("https://{t}");
    links::here(&link).then(|| links::id_of(&link)).flatten().map(|id| Wanted { id, title: t.into(), link, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_address_from_the_leaflet() {
        for (t, yes) in [("ctrl4.co/abc-ig", true), (" https://ctrl4.co/abc-ig ", true), ("ctrl4.co", false), ("reset the lamp", false), ("120/277", false), ("example.com/abc-ig", false), ("C4-L-KCB", false)] { assert_eq!(address(t).is_some(), yes, "{t}") }
    }
}
