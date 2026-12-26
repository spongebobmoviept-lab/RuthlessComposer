//! The Driver Library: every driver of the online database as a list on this computer. Here one sees which are on this
//! computer, gets the others one by one or all of them, and says in which folder they are kept.
use crate::Want;
use crate::data::{self, count, kind_name};
use area::{Call, Cx, Jobs, Value, json};
use egui::Ui;
use kit::controls::Tone;
use kit::pickers::{Item, pick};
use kit::progress::{Progress, Stop};
use kit::{About, Ask, Column, Files, Icon, Table, colors, controls, menu, states, toast, tree};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const ABOUT: About = About {
    icon: Icon::Folder, title: "Driver Library", what: "All drivers of the online database, and which of them are on this computer.",
    when: "To have every driver with you at a house without internet, and so that the AI in the Workshop can look how others did it.",
    example: "Press Download all in the evening and let it run. Stop it when you like: it goes on later where it was.",
    get: "The driver files, in the folder you choose. The controller is not touched.",
};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct List { folder: String, usual: bool, exists: bool, listed_at: Option<i64>, known: usize, here: usize, newer: usize, bytes: u64, about: Option<u64>, left: usize, results: Vec<Line> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Line { sha: String, file: String, name: String, manufacturer: String, model: String, creator: String, proxy: String, version: String, state: String, modified: String, size: Option<u64>, agent: bool }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Work { id: u64, what: String, state: String, now: String, done: u64, total: u64, bytes: u64, seconds: f64, failed: Vec<Bad>, note: String, error: Option<String> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Bad { file: String, why: String }

#[derive(Clone, Copy, PartialEq, Eq, Default, Hash)]
enum Show { #[default] All, Here, Missing, Newer }
enum Todo { Start, Remove, Folder, Stop }
enum Question { All(Vec<String>), Remove(Vec<String>), Look }

#[derive(Default)]
pub struct Shelf {
    pub table: Table,
    show: Show,
    kind: Option<i64>,
    maker: Option<i64>,
    /// The list as it was read, and which of its lines fit the filters.
    all: Option<Arc<List>>,
    rows: Vec<usize>,
    built: Option<(Show, Option<i64>, Option<i64>)>,
    kinds: Vec<Item>,
    makers: Vec<Item>,
    jobs: Jobs<Todo>,
    ask: Option<Ask<Question>>,
    picker: Option<Files<()>>,
    /// Work that is followed, also when another page is open.
    follows: Option<u64>,
    /// What could not be downloaded is open.
    failed: bool,
}

/// All of it at once: then the list sorts and finds without asking again for each letter.
fn whole() -> Value { json!({ "size": 100_000 }) }
fn id(l: &Line) -> i64 { tree::key(&l.sha) }
fn status(s: &str) -> &'static str { match s { "here" => "On this computer", "newer" => "Older one here", _ => "Not downloaded" } }

impl Shelf {
    fn build(&mut self, list: &Arc<List>) {
        let key = (self.show, self.kind, self.maker);
        let same = self.all.as_ref().is_some_and(|a| Arc::ptr_eq(a, list));
        if same && self.built == Some(key) { return }
        if !same {
            let (mut kinds, mut makers): (BTreeMap<String, usize>, BTreeMap<&str, usize>) = Default::default();
            for l in &list.results { *kinds.entry(kind_of(l)).or_default() += 1; if !l.manufacturer.is_empty() { *makers.entry(&l.manufacturer).or_default() += 1 } }
            let all = || vec![Item::new(0, "All", "", Icon::None)];
            self.kinds = all().into_iter().chain(kinds.iter().map(|(k, n)| Item::new(tree::key(&k.as_str()), k, n.to_string(), Icon::None))).collect();
            self.makers = all().into_iter().chain(makers.iter().map(|(k, n)| Item::new(tree::key(k), *k, n.to_string(), Icon::None))).collect();
            self.all = Some(list.clone());
        }
        self.built = Some(key);
        self.rows = (0..list.results.len()).filter(|&i| {
            let l = &list.results[i];
            (match self.show { Show::All => true, Show::Here => l.state == "here", Show::Missing => l.state != "here", Show::Newer => l.state == "newer" })
                && self.kind.is_none_or(|k| k == tree::key(&kind_of(l).as_str())) && self.maker.is_none_or(|k| k == tree::key(&l.manufacturer.as_str()))
        }).collect();
    }
    fn get(&mut self, shas: Vec<String>, cx: &Cx) { self.jobs.start(Todo::Start, cx.run("drivers", "shelf_get", json!({ "shas": shas }))) }

    /// Runs on every page: the work goes on when another one is open, and its end is said there.
    pub fn over(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        for (todo, r) in self.jobs.done() {
            match (todo, r) {
                (Todo::Start, Ok(v)) => { self.follows = Some(v["id"].as_u64().unwrap_or(0)); self.failed = false; cx.ops.refresh("drivers/shelf_work ") }
                (Todo::Stop, Ok(_)) => cx.ops.refresh("drivers/shelf_work "),
                (Todo::Remove, Ok(v)) => {
                    self.table.selected.clear();
                    let (n, bad) = (v["removed"].as_u64().unwrap_or(0) as usize, v["failed"].as_array().map_or(0, Vec::len));
                    let t = format!("{} removed from this computer, {} free.", count(n, "driver", "drivers"), kit::say::size(v["bytes"].as_u64().unwrap_or(0)));
                    if bad > 0 { toast::warn(ctx, format!("{t} {bad} could not be removed.")) } else { cx.ok(t) }
                    cx.ops.refresh("drivers/shelf");
                }
                (Todo::Folder, Ok(v)) => {
                    cx.ok(format!("The library is in {} now. No file was moved.", v["folder"].as_str().unwrap_or("the usual folder")));
                    crate::back_to(cx, "choosing the folder of the Driver Library", &v, vec![Call::new("drivers", "shelf_folder", json!({ "path": v["folder"] }))]);
                    cx.ops.refresh("drivers/shelf");
                }
                (_, Err(e)) => cx.error(&e),
            }
        }
        if self.follows.is_some() {
            let w = cx.ops.read::<Work>("drivers", "shelf_work", json!({}));
            match w.value.as_deref().filter(|w| !w.state.is_empty() && Some(w.id) >= self.follows) {
                Some(w) if w.state != "running" => {
                    self.follows = None;
                    let n = count(w.done as usize, "driver", "drivers");
                    match (w.state.as_str(), w.what.as_str()) {
                        ("failed", _) => toast::error(ctx, w.error.clone().unwrap_or_else(|| "The Driver Library could not go on.".into())),
                        ("stopped", "get") => toast::info(ctx, format!("Stopped. {} of {} are done. It goes on where it was when you want.", w.done, w.total)),
                        ("stopped", _) => toast::info(ctx, "Stopped. The list stays as it was."),
                        (_, "get") if !w.failed.is_empty() => toast::warn(ctx, format!("{n} downloaded, {} not. The Driver Library says which and why.", w.failed.len())),
                        (_, "get") => toast::ok(ctx, format!("{n} downloaded.")),
                        _ => toast::ok(ctx, if w.note.is_empty() { "The list is up to date.".to_string() } else { w.note.clone() }),
                    }
                    cx.ops.refresh("drivers/shelf");
                    cx.ops.refresh("drivers/library");
                }
                _ => { cx.ops.refresh("drivers/shelf_work "); ctx.request_repaint_after(Duration::from_millis(500)) }
            }
        }
        if let Some((q, _)) = Ask::show(&mut self.ask, ctx) {
            match q {
                Question::All(shas) => self.get(shas, cx),
                Question::Remove(shas) => self.jobs.start(Todo::Remove, cx.run("drivers", "shelf_remove", json!({ "shas": shas, "confirm": true }))),
                Question::Look => self.jobs.start(Todo::Start, cx.run("drivers", "shelf_look", json!({}))),
            }
        }
        if let Some(((), p)) = Files::show(&mut self.picker, ctx) && let Some(p) = p.first() { self.folder(&p.to_string_lossy(), cx) }
    }
    fn folder(&mut self, path: &str, cx: &Cx) { self.jobs.start(Todo::Folder, cx.run("drivers", "shelf_folder", json!({ "path": path }))) }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Want> {
        let mut want = None;
        ABOUT.line(ui);
        let work = cx.ops.read::<Work>("drivers", "shelf_work", json!({})).value;
        let running = work.as_ref().is_some_and(|w| w.state == "running");
        // One that somebody else began, an AI for example, is followed as well.
        if running && self.follows.is_none() { self.follows = work.as_ref().map(|w| w.id) }
        let busy = running || self.follows.is_some() || self.jobs.running(|_| true);
        let answer = cx.ops.read::<List>("drivers", "shelf", whole());
        let Some(l) = answer.value.clone() else { answer.show(ui, cx.ops, "Reading the library..."); return None };
        self.build(&l);
        let pick_folder = |s: &mut Self| s.picker = Some(Files::folder("Folder of the Driver Library", "Use this folder", ()).at(&l.folder).help("A folder that was filled before is used as it is. Nothing is moved."));

        // ---- where it is, and how much
        controls::toolbar(ui, |ui| {
            Icon::Folder.show_with(ui, kit::sizes().icon, colors().muted);
            let say = format!("{} of {} are on this computer ({}). Folder: {}", l.here, l.known, kit::say::size(l.bytes), l.folder);
            ui.add(egui::Label::new(egui::RichText::new(&say).color(colors().muted)).truncate()).on_hover_text(&say);
        });
        controls::toolbar(ui, |ui| {
            if controls::button_with(ui, Icon::Open, "Choose the folder...", Tone::Normal, !busy, "The library is at work. Stop it first").clicked() { pick_folder(self) }
            if !l.usual && controls::button_with(ui, Icon::None, "Use the usual folder", Tone::Quiet, !busy, "The library is at work. Stop it first").clicked() { self.folder("", cx) }
            if l.known > 0 && controls::button_with(ui, Icon::Refresh, "Look for newer ones", Tone::Normal, !busy, "The library is at work. Stop it first").on_hover_text("Reads the whole list of the online database again. It takes some minutes and goes on by itself.").clicked() { self.jobs.start(Todo::Start, cx.run("drivers", "shelf_look", json!({}))) }
            if let Some(t) = l.listed_at { controls::hint(ui, &format!("List of {}", kit::when::secs(t).date())); }
        });
        if let Some(w) = work.as_ref().filter(|_| running) {
            let (now, title) = (if w.what == "get" && w.bytes > 0 { format!("{} ({} so far)", w.now, kit::say::size(w.bytes)) } else { w.now.clone() }, if w.what == "get" { "Downloading" } else { "Reading the online list" });
            if (Progress { title, now: &now, done: w.done, total: w.total, secs: w.seconds, stop: Stop::Yes, ..Default::default() }).show(ui) { self.jobs.start(Todo::Stop, cx.run("drivers", "shelf_stop", json!({}))) }
        } else if let Some(w) = work.as_ref().filter(|w| !w.failed.is_empty()) {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                controls::hint(ui, &format!("{} could not be downloaded the last time.", count(w.failed.len(), "driver", "drivers")));
                if controls::link(ui, if self.failed { "Hide them" } else { "Show which and why" }).clicked() { self.failed = !self.failed }
            });
            if self.failed { egui::ScrollArea::vertical().id_salt("not downloaded").max_height(120.0).show(ui, |ui| for b in &w.failed { controls::hint(ui, &format!("{}: {}", b.file, b.why)); }); }
        }
        if l.known == 0 {
            let title = if l.exists { "There is no list in this folder yet" } else { "This folder is not there" };
            match states::offer(ui, Icon::Folder, title, "Read the list of the online database first (some minutes, only the names), or choose a folder that has a library already.", &[(Icon::Download, "Read the list"), (Icon::Open, "Choose the folder...")]) {
                Some(0) if !busy => self.ask = Some(Ask::new("Read the list", format!("The names of all drivers are read from the online database, slowly so that it does not refuse. They are kept in {}. No driver is downloaded yet.", l.folder), "Read the list", Question::Look)),
                Some(1) => pick_folder(self),
                _ => {}
            }
            return want
        }

        // ---- find and get
        let marked: Vec<&Line> = self.rows.iter().map(|&i| &l.results[i]).filter(|x| self.table.selected.contains(&id(x))).collect();
        let shas = |v: &mut dyn Iterator<Item = &Line>| v.map(|x| x.sha.clone()).collect::<Vec<_>>();
        controls::toolbar(ui, |ui| {
            controls::start_here(controls::search(ui, &mut self.table.filter, "Name, model, manufacturer or file", (ui.available_width() - 560.0).clamp(140.0, 380.0)));
            let (a, b, c, d) = (format!("All ({})", l.known), format!("On this computer ({})", l.here), format!("Not downloaded ({})", l.known.saturating_sub(l.here)), format!("Newer online ({})", l.newer));
            if controls::choice(ui, "Show", &mut self.show, &[(Show::All, a.as_str()), (Show::Here, &b), (Show::Missing, &c), (Show::Newer, &d)], 190.0) { self.table.selected.clear() }
            for (name, v, items) in [("Kind", &mut self.kind, &self.kinds), ("Manufacturer", &mut self.maker, &self.makers)] { if pick(ui, name, v, items, name, 160.0) && *v == Some(0) { *v = None } }
        });
        controls::toolbar(ui, |ui| {
            let why = if busy { "The library is at work already" } else { "Select drivers that are not on this computer yet" };
            let get = shas(&mut marked.iter().copied().filter(|x| x.state != "here"));
            let gone = shas(&mut marked.iter().copied().filter(|x| x.state == "here"));
            let text = if get.len() > 1 { format!("Download {}", get.len()) } else { "Download".into() };
            if controls::button_with(ui, Icon::Download, &text, Tone::Primary, !get.is_empty() && !busy, why).clicked() { self.jobs.start(Todo::Start, cx.run("drivers", "shelf_get", json!({ "shas": get }))) }
            // Everything that is on the list now and not here: with a filter on, only what it lets through.
            let shown: Vec<usize> = if self.table.filter.trim().is_empty() { self.rows.clone() } else { self.table.shown().iter().filter_map(|&i| self.rows.get(i).copied()).collect() };
            let rest = shas(&mut shown.iter().map(|&i| &l.results[i]).filter(|x| x.state != "here"));
            let some = !self.table.filter.trim().is_empty() || self.show != Show::All || self.kind.is_some() || self.maker.is_some();
            let text = if some { format!("Download all {} shown...", rest.len()) } else { "Download all...".into() };
            if controls::button_with(ui, Icon::Download, &text, Tone::Normal, !rest.is_empty() && !busy, if busy { why } else { "All of these are on this computer already" }).clicked() {
                let size = match l.about { Some(b) => format!("That is about {}, judged by the ones that are here.", kit::say::size(b * rest.len() as u64)), None => "How large they are together the database does not say.".into() };
                self.ask = Some(Ask::new("Download all", format!("Download {} into {}? {size} They come one after the other, slowly so that the database does not refuse. You can go on working, stop it, and go on later.", count(rest.len(), "driver", "drivers"), l.folder), "Download", Question::All(rest)));
            }
            if l.left > 0 && !running && controls::button_with(ui, Icon::Play, &format!("Go on with {}", l.left), Tone::Normal, !busy, why).on_hover_text("What was left the last time").clicked() { self.jobs.start(Todo::Start, cx.run("drivers", "shelf_get", json!({ "go_on": true }))) }
            if controls::button_with(ui, Icon::Delete, "Remove from this computer...", Tone::Normal, !gone.is_empty() && !busy, if busy { why } else { "Select drivers that are on this computer" }).clicked() { self.ask = Some(remove(gone)) }
        });
        const COLS: &[Column] = &[Column::new("name", "Name", 210.0).grow(), Column::new("maker", "Manufacturer", 140.0), Column::new("model", "Model", 130.0), Column::new("kind", "Kind", 130.0), Column::new("version", "Version", 74.0).right(), Column::new("state", "Status", 134.0), Column::new("size", "Size", 74.0).right(), Column::new("day", "Modified", 100.0), Column::new("file", "Filename", 190.0).grow()];
        let wide = ui.available_width();
        let show: &[usize] = if wide < 620.0 { &[0, 4, 5] } else if wide < 860.0 { &[0, 1, 4, 5, 6] } else if wide < 1100.0 { &[0, 1, 2, 4, 5, 6, 7] } else { &[0, 1, 2, 3, 4, 5, 6, 7, 8] };
        let cols: Vec<Column> = show.iter().map(|&i| COLS[i]).collect();
        let (rows, all) = (&self.rows, &l.results);
        let at = |r: usize| &all[rows[r]];
        let out = self.table.view(&cols, rows.len(), |r| id(at(r)))
            .icon(|r| { let x = at(r); kit::Kind::of(&data::facts(&x.proxy, "", &x.name, &x.file, x.agent)).look() })
            .mark(|r| match at(r).state.as_str() { "here" => Some((Icon::Ok, "On this computer")), "newer" => Some((Icon::Upload, "An older one is here")), _ => None })
            .number(|r, c| match show[c] { 6 => at(r).size.map(|n| n as i64), 7 => data::day(&at(r).modified), _ => None })
            .text(|r, c| { let x = at(r); match show[c] { 0 => x.name.as_str().into(), 1 => x.manufacturer.as_str().into(), 2 => x.model.as_str().into(), 3 => kind_of(x).into(), 4 => x.version.as_str().into(), 5 => status(&x.state).into(), 6 => x.size.map_or(String::new(), kit::say::size).into(), 7 => kit::when::written(&x.modified).into(), _ => x.file.as_str().into() } })
            .find(|r| { let x = at(r); format!("{} {} {} {} {}", x.name, x.manufacturer, x.model, x.file, x.creator).into() })
            .empty("Nothing on the list fits.").show(ui);
        if let Some(x) = out.activated.and_then(|k| all.iter().find(|x| id(x) == k)) { want = Some(Want::Look(x.file.clone())) }
        let mut start = None;
        out.menu(|ui, k| if let Some(x) = all.iter().find(|x| id(x) == k) {
            if menu::item_with(ui, Icon::Download, "Download", "", None, if busy { "The library is at work already" } else if x.state == "here" { "It is on this computer already" } else { "" }).clicked() { start = Some(x.sha.clone()) }
            if menu::item(ui, Icon::Search, "Show it in Find a Driver", "").on_hover_text("There it can be added to a room, copied and compared.").clicked() { want = Some(Want::Look(x.file.clone())) }
            if menu::item_with(ui, Icon::Delete, "Remove from this computer...", "", None, if busy { "The library is at work. Stop it first" } else if x.state != "here" { "It is not on this computer" } else { "" }).clicked() { self.ask = Some(remove(vec![x.sha.clone()])) }
        });
        if let Some(s) = start { self.get(vec![s], cx) }
        want
    }
}
fn kind_of(l: &Line) -> String { if l.agent { "Agent".into() } else { kind_name(&l.proxy) } }
fn remove(shas: Vec<String>) -> Ask<Question> { Ask::danger("Remove from this computer", format!("Remove {} from the Driver Library on this computer? They stay on the list and can be downloaded again. No house is changed.", count(shas.len(), "driver", "drivers")), "Remove", Question::Remove(shas)) }
