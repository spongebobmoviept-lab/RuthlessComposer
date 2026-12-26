//! The project as a whole: what is connected, what is programmed, what looks wrong, a report.
use crate::oops::{self, Tell};
use crate::{Made, Page, Saves, many, text, title};
use area::{Call, Cx, EventRef, Job, Jobs, Msg, Step, Value, json};
use egui::Ui;
use kit::{Column, Icon, Node, Size, Table, Tree, controls, menu, pane, split, states, theme};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Default)]
enum Which { #[default] Connected, Open, All }

/// Detective Programming, read two ways (Composer's Show Events / Show Actions), and whether events with
/// no programming are shown too (Show All).
#[derive(Clone, Copy, PartialEq, Default)]
enum Prog { #[default] Events, Actions, All }

#[derive(Default)]
pub struct Find {
    which: Which,
    links: Table,
    link_rows: Made<Value, Vec<Link>>,
    tree: Tree,
    code_rows: Made<Value, (Vec<Node>, HashMap<i64, (EventRef, Option<i64>)>)>,
    /// Detective Programming's by-action view (Show Actions) — its own cache, kept apart from `code_rows`
    /// so switching the view does not rebuild the other one from the same answer.
    act_rows: Made<Value, (Vec<Node>, HashMap<i64, (EventRef, Option<i64>)>)>,
    /// Detective Programming: Show Events, Show Actions or Show All.
    prog: Prog,
    /// All programming was seen once: what is open is up to the person from then on.
    looked: bool,
    /// All programming in words was read, so the quick look is not needed.
    whole: bool,
    found: Table,
    parts: Option<Vec<bool>>,
    open_too: bool,
    files_too: bool,
    job: Option<Job>,
    report: String,
    name: String,
    /// Reports: which one.
    paper: Paper,
    /// What was read for a lighting report has nothing in it: the sentence for that.
    nothing: String,
    /// Validate Project: which findings are shown, and the two answers they were made from.
    part: Part,
    open_foot: bool,
    all: Vec<Finding>,
    from: Vec<Option<Arc<Value>>>,
    /// What another part of the program knew better was taken over.
    uses: Jobs<Offer>,
}
/// What is known elsewhere about a finding, ready to be taken over with one click.
#[derive(Clone, PartialEq, Debug)]
struct Offer { says: String, title: String, call: Call }
#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Part { #[default] All, Project, Network, Programming }
/// Where a finding is put right.
#[derive(Clone, PartialEq, Debug)]
enum Fix { Network(Option<i64>), Connections, Item(i64), Script(EventRef, Option<i64>), Nowhere }
struct Finding { level: u8, part: Part, what: String, more: String, at: String, todo: String, fix: Fix, item: Option<i64>, code: String, offer: Option<Offer> }
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Paper { #[default] System, Panels, Modules, Loads, Engraving }
#[derive(Default)]
struct Link { device_id: i64, device: String, room: String, name: String, kind: &'static str, classes: String, side: &'static str, to: String, is_room: bool }

const PARTS: &[(&str, &str)] = &[("project", "Project Details"), ("information", "Owner, dealer and notes"), ("settings", "Project settings"), ("design", "System Design"), ("agents", "Agents"), ("connections", "Connections"), ("network", "Network"), ("programming", "Programming"), ("variables", "Variables")];

impl Find {
    pub fn connections(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) {
        let answer = cx.read("tools", "connections", json!({}));
        let mut save = false;
        title(ui, Page::Connections, |ui| {
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/connections") }
            answer.mark(ui, cx.ops);
            save = controls::icon_button(ui, Icon::Save, "Save To File...").clicked();
        });
        let Some(v) = answer.tell(ui, cx.ops, "tools/connections", "Reading every connection. A big house takes some seconds...") else { return };
        let rows = self.link_rows.get(&v, links);
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut self.which, &[(Which::Connected, "Connected"), (Which::Open, "Not Connected"), (Which::All, "All")]);
            controls::start_here(controls::search(ui, &mut self.links.filter, "Search a device, room or connection", 0.0));
        });
        let shown: Vec<&Link> = rows.iter().filter(|r| match self.which { Which::All => true, Which::Connected => !r.to.is_empty(), Which::Open => r.to.is_empty() }).collect();
        if save { saves.start(cx, "Connections.csv", csv(&["Device", "Room", "Name", "Type", "Connection", "Input/Output", "Connected To"], shown.iter().map(|r| vec![&*r.device, &*r.room, &*r.name, r.kind, &*r.classes, r.side, &*r.to]))) }
        const COLS: &[Column] = &[Column::new("device", "Device", 100.0).grow(), Column::new("room", "Room", 75.0).grow(), Column::new("name", "Name", 80.0).grow(), Column::new("kind", "Type", 60.0).grow(), Column::new("class", "Connection", 60.0).grow(), Column::new("side", "Input/Output", 60.0).grow(), Column::new("to", "Connected To", 150.0).grow()];
        let out = self.links.view(COLS, shown.len(), |r| r as i64).single().empty("No connection like that")
            .text(|r, k| { let l = shown[r]; [&l.device, &l.room, &l.name, l.kind, &l.classes, l.side, &l.to][k].into() })
            .tip(|r| { let l = shown[r]; let to = if l.to.is_empty() { "not connected" } else { &l.to }; if l.room.is_empty() { format!("{}->{}: {to}", l.device, l.name) } else { format!("{}->{}->{}: {to}", l.room, l.device, l.name) } })
            .icon(|r| (if shown[r].to.is_empty() { Icon::Unbind } else { Icon::Bind }, None)).show(ui);
        let open = |r: i64| shown.get(r as usize).map(|l| Msg::OpenItem { area: "connections", id: l.device_id });
        out.menu(|ui, r| if menu::item(ui, Icon::Jump, "Show in Connections", "").clicked() && let Some(m) = open(r) { cx.publish(m) });
        if let Some(m) = out.activated.and_then(open) { cx.publish(m) }
    }

    pub fn programming(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) {
        // The scripts first, as the controller keeps them: the names and the sentences take a question to every device in them.
        let mut first = if self.whole || self.prog == Prog::All { None } else { Some(cx.read("tools", "programming", json!({ "quick": true }))) };
        let waiting = first.as_ref().is_some_and(|f| f.value.is_none() && f.error.is_none());
        let mut answer = if waiting && let Some(f) = first.take() { f } else { cx.read("tools", "programming", json!({ "all": self.prog == Prog::All })) };
        self.whole = !waiting && answer.value.is_some();
        let early = !self.whole && !waiting && answer.error.is_none() && first.as_ref().is_some_and(|f| f.value.is_some());
        if early { answer.value = first.and_then(|f| f.value) }
        let by_action = self.prog == Prog::Actions;
        let rows = answer.value.as_ref().map(|v| if by_action { self.act_rows.get(v, actions) } else { self.code_rows.get(v, script) });
        title(ui, Page::Programming, |ui| {
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/programming") }
            answer.mark(ui, cx.ops);
            let Some((nodes, _)) = rows else { return };
            if controls::icon_button(ui, Icon::Save, "Save To File...").clicked() { saves.start(cx, "Programming.txt", nodes.iter().map(|n| format!("{}{}{}\n", "    ".repeat(n.depth), n.label, if n.muted { " (disabled)" } else { "" })).collect::<String>()) }
            if controls::button(ui, Icon::None, "Print...").on_hover_text("Opens this view in your web browser with its print window").clicked() {
                match printed("Programming", &tree_page(nodes)).and_then(|f| kit::outside::open(&f.to_string_lossy())) { Ok(()) => cx.ok("The programming opens in your web browser"), Err(e) => kit::toast::warn(cx.ctx, e) }
            }
            if controls::icon_button(ui, Icon::Expand, "Expand All").clicked() { self.tree.open = nodes.iter().map(|n| n.id).collect() }
            if controls::icon_button(ui, Icon::Collapse, "Collapse All").clicked() { self.tree.open.clear() }
        });
        let Some(v) = answer.tell(ui, cx.ops, "tools/programming", "Reading all programming. In a big house this takes a minute or two. What was read stays here; if you open another page, the reading stops.") else { return };
        let (nodes, at) = if by_action { self.act_rows.get(&v, actions) } else { self.code_rows.get(&v, script) };
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut self.prog, &[(Prog::Events, "Show Events"), (Prog::Actions, "Show Actions"), (Prog::All, "Show All")]);
            controls::hint(ui, &format!("{} with programming, {}", many(v["events_with_code"].as_u64().unwrap_or(0), "event"), many(v["steps"].as_u64().unwrap_or(0), "line")));
            controls::start_here(controls::search(ui, &mut self.tree.filter, "Search", 0.0));
        });
        if early { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Every script is here. The names of the events and the full sentences are still being read."); }); }
        if nodes.is_empty() { return states::empty(ui, Icon::Event, "No programming yet", "Events that do something are listed here.") }
        // A small house is read at a glance; a big one starts with its rooms.
        if !std::mem::replace(&mut self.looked, true) && nodes.len() <= 120 { self.tree.open = nodes.iter().map(|n| n.id).collect() }
        let out = self.tree.view(nodes).single().show(ui);
        let open = |id: i64| at.get(&id).map(|(e, step)| Msg::OpenScript { event: e.clone(), step: *step });
        out.menu(|ui, id| {
            if menu::item(ui, Icon::Jump, "Open in Programming", "").clicked() && let Some(m) = open(id) { cx.publish(m) }
            if menu::item(ui, Icon::Copy, "Copy", "").clicked() && let Some(n) = nodes.iter().find(|n| n.id == id) { ui.ctx().copy_text(n.label.clone()) }
        });
        if let Some(m) = out.activated.and_then(open) { cx.publish(m) }
    }

    /// One check with one answer: the project (`tools/check`) and the scripts (`find/problems`).
    pub fn check(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.took(cx);
        let (project, scripts) = (cx.read("tools", "check", json!({})), cx.read("find", "problems", json!({})));
        title(ui, Page::Check, |ui| if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { for o in ["tools/check", "find/problems", "connections/network", "tools/update_state"] { cx.ops.refresh(o) } });
        if project.value.is_none() && scripts.value.is_none() && project.error.is_none() && scripts.error.is_none() { return states::loading(ui, "Checking the project. It only reads: nothing in the house changes, and you can go to another page meanwhile.") }
        for (what, error) in [("The project", &project.error), ("The scripts", &scripts.error)] {
            if let Some(e) = error { oops::note(ui, &format!("{what} could not be checked."), e) }
        }
        // Rows come as they are read. What did not answer has none.
        let now = (project.value.clone().filter(|_| project.error.is_none()), scripts.value.clone().filter(|_| scripts.error.is_none()));
        let same = |a: &Option<Arc<Value>>, b: &Option<Arc<Value>>| match (a, b) { (Some(a), Some(b)) => Arc::ptr_eq(a, b), (None, None) => true, _ => false };
        // What the other parts know: which devices are offline, what the scan found, where OvrC says the house is.
        let side = if now.0.is_some() { Side::read(cx) } else { Side::default() };
        let from: Vec<Option<Arc<Value>>> = [now.0.clone(), now.1.clone()].into_iter().chain(side.0.iter().cloned()).collect();
        if from.len() != self.from.len() || from.iter().zip(&self.from).any(|(a, b)| !same(a, b)) {
            self.all = findings(now.0.as_deref(), now.1.as_deref());
            side.add(&mut self.all);
            self.from = from;
        }
        let offline = side.0[NETWORK].is_some();
        let list = &self.all;
        let number = |l: u8| list.iter().filter(|f| f.level == l).count() as u64;
        let (fix, look, notes) = (number(0), number(1), number(2));
        let whole = now.0.is_some() && now.1.is_some();
        let c = theme::colors();
        controls::toolbar(ui, |ui| {
            if whole {
                let mut said = vec![];
                if fix > 0 { said.push(format!("{} to fix", many(fix, "thing"))) }
                if look > 0 { said.push(if fix > 0 { format!("{look} to look at") } else { format!("{} to look at", many(look, "thing")) }) }
                if notes > 0 { said.push(many(notes, "note")) }
                let text = if said.is_empty() { "Nothing found in what was checked".to_string() } else { said.join(", ") };
                ui.label(egui::RichText::new(text).font(theme::body_medium()).color(if fix > 0 { c.danger } else if look > 0 { c.warn } else { c.ok }));
            } else if project.error.is_none() && scripts.error.is_none() { states::busy(ui); controls::hint(ui, if now.0.is_none() { "Checking the project..." } else { "Checking the scripts..." }); }
        });
        controls::toolbar(ui, |ui| {
            for (p, name) in [(Part::All, "All"), (Part::Project, "Project"), (Part::Network, "Connections and Network"), (Part::Programming, "Programming")] {
                let n = list.iter().filter(|f| p == Part::All || f.part == p).count();
                if controls::chip(ui, &format!("{name} ({n})"), self.part == p).clicked() { self.part = p }
            }
            controls::start_here(controls::search(ui, &mut self.found.filter, "Search", 0.0));
        });
        let shown: Vec<(usize, &Finding)> = list.iter().enumerate().filter(|(_, f)| self.part == Part::All || f.part == self.part).collect();
        let foot = checked(now.0.as_deref(), now.1.as_deref());
        let open_foot = list.is_empty() || self.open_foot;
        // What is known elsewhere about the line that is selected: one click takes it.
        if let Some(o) = self.found.one().and_then(|id| list.get(id as usize)).and_then(|f| f.offer.clone()) {
            let look = cx.ops.status()["read_only"] == true;
            let why = if look { "This system is marked Look Only" } else if self.uses.any() { "One moment" } else { "" };
            controls::padded(ui, |ui| ui.horizontal_wrapped(|ui| {
                Icon::Info.show(ui);
                ui.label(&o.says);
                if controls::button_with(ui, Icon::Ok, "Use It", controls::Tone::Primary, why.is_empty(), why).on_hover_text("Undo takes it back").clicked() { self.uses.start(o.clone(), cx.run(&o.call.area, &o.call.op, o.call.args.clone())) }
            }));
        }
        let [top, bottom] = split::rows(ui, "check", [Size::Rest(120.0), Size::Fixed(if open_foot { 170.0 } else { 34.0 }, 34.0)]);
        pane(ui, top, |ui| {
            if list.is_empty() { if whole { states::empty(ui, Icon::Ok, "Nothing found in what was checked", "What was looked at, and what not, stands below.") } return }
            const COLS: &[Column] = &[Column::new("what", "What", 300.0).grow(), Column::new("where", "Where", 260.0).grow(), Column::new("todo", "What to do", 250.0).grow()];
            let out = self.found.view(COLS, shown.len(), |r| shown[r].0 as i64).single().empty("Nothing found here").text(|r, k| { let f = shown[r].1; [&f.what, &f.at, &f.todo][k].as_str().into() })
                .tip(|r| shown[r].1.more.clone())
                .icon(|r| match shown[r].1.level { 0 => (Icon::Error, Some(c.danger)), 1 => (Icon::Warning, Some(c.warn)), _ => (Icon::Info, Some(c.accent)) }).show(ui);
            let at = |id: i64| list.get(id as usize);
            out.menu(|ui, id| {
                let Some(f) = at(id) else { return };
                let name = match f.fix { Fix::Network(_) => "Show in Connections > Network", Fix::Connections => "Show in Connections", Fix::Script(..) => "Open in Programming", _ => "" };
                if !name.is_empty() && menu::item(ui, Icon::Jump, name, "").clicked() { go(&f.fix, cx) }
                if let Some(id) = f.item && menu::item(ui, Icon::Jump, "Show in System Design", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id }) }
                if menu::item(ui, Icon::Copy, "Copy", "").clicked() { ui.ctx().copy_text(format!("{}\t{}\t{}", f.what, f.at, f.todo)) }
            });
            if let Some(f) = out.activated.and_then(at) { go(&f.fix, cx) }
        });
        pane(ui, bottom, |ui| {
            controls::toolbar(ui, |ui| if list.is_empty() { controls::heading(ui, "What was checked") } else if controls::link(ui, if self.open_foot { "Hide what was checked" } else { "What was checked" }).clicked() { self.open_foot = !self.open_foot });
            if !open_foot { return }
            kit::scroll(ui, "checked", |ui| controls::padded(ui, |ui| {
                for l in &foot { ui.add(egui::Label::new(l).wrap()); }
                ui.horizontal_wrapped(|ui| {
                    ui.label(if offline { "Not checked: keypad buttons that do nothing, cables, driver settings." } else { "Not checked: keypad buttons that do nothing, devices that are offline, cables, driver settings." });
                    if controls::link(ui, "Connections > Network shows what is offline").clicked() { go(&Fix::Network(None), cx) }
                });
            }));
        });
    }

    /// What was taken over: say so, with the way back.
    fn took(&mut self, cx: &mut Cx) {
        for (o, r) in self.uses.done() {
            match r {
                Ok(v) => {
                    let back: Vec<Call> = v["undo"].as_array().into_iter().flatten().filter_map(|c| Some(Call::new(c["area"].as_str().unwrap_or(&o.call.area), c["op"].as_str()?, c["args"].clone()))).collect();
                    cx.ok(o.title.clone());
                    if !back.is_empty() { cx.undo.push(Step { title: o.title.clone(), back, again: vec![o.call.clone()] }) }
                    for what in ["tools/check", "connections/network", "net/project_check"] { cx.ops.refresh(what) }
                }
                Err(e) => oops::error(cx, &e),
            }
        }
    }
    /// Reports with this one chosen.
    pub fn open(&mut self, paper: Paper) { if self.paper != paper { self.paper = paper; self.report.clear(); self.nothing.clear(); self.job = None } }
    pub fn report(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) {
        if let Some(r) = self.job.as_mut().and_then(Job::take) { self.job = None; match r { Ok(v) => {
            let none = v["empty"] == true;
            self.nothing = if none { text(&v["none"]) } else { String::new() };
            self.report = if none { String::new() } else { text(&v["text"]) };
            self.name = format!("{} {}.md", text(&v["title"]), v["report"].as_str().unwrap_or("report"));
        } Err(e) => oops::error(cx, &e) } }
        let parts = self.parts.get_or_insert_with(|| vec![true; PARTS.len()]);
        let (busy, some) = (self.job.is_some(), self.paper != Paper::System || parts.iter().any(|p| *p));
        title(ui, Page::Report, |ui| {
            // Keypad Engraving is read live, so it has no "Display Report" button; the rest do.
            if self.paper != Paper::Engraving {
                let off = if busy { "It is being made" } else if some { "" } else { "Choose at least one part" };
                if controls::button_with(ui, Icon::File, if busy { "Reading..." } else { "Display Report" }, controls::Tone::Primary, off.is_empty(), off).clicked() {
                    let kind = match self.paper { Paper::Panels => "panels", Paper::Modules => "modules", Paper::Loads => "loads", _ => "" };
                    if !kind.is_empty() { self.job = Some(cx.run("tools", "lighting_report", json!({ "kind": kind }))); return }
                    let want: Vec<&str> = PARTS.iter().zip(parts.iter()).filter(|(_, on)| **on).map(|((k, _), _)| *k).collect();
                    let mut args = json!({ "parts": want, "unconnected": self.open_too });
                    if self.files_too { args["driver_files"] = json!(true) }
                    self.job = Some(cx.run("tools", "report", args));
                }
            }
            if !self.report.is_empty() {
                if controls::icon_button(ui, Icon::Save, "Save To File...").clicked() { saves.start(cx, &self.name, self.report.clone()) }
                if controls::icon_button(ui, Icon::Copy, "Copy").clicked() { ui.ctx().copy_text(self.report.clone()) }
                if controls::button(ui, Icon::None, "Print...").on_hover_text("Opens the report in your web browser with its print window").clicked() {
                    match printed(&self.name, &self.report).and_then(|f| kit::outside::open(&f.to_string_lossy())) { Ok(()) => cx.ok("The report opens in your web browser"), Err(e) => kit::toast::warn(cx.ctx, e) }
                }
            }
        });
        let mut paper = self.paper;
        controls::toolbar(ui, |ui| { controls::segments(ui, &mut paper, &[(Paper::System, "System Report"), (Paper::Panels, "Panel Report"), (Paper::Modules, "Module Report"), (Paper::Loads, "Load Schedule"), (Paper::Engraving, "Keypad Engraving")]); });
        if self.paper != paper { self.paper = paper; self.report.clear(); self.nothing.clear(); self.job = None }
        if self.paper == Paper::Engraving {
            let house = cx.shared.project.trim().to_string();
            let Some(v) = cx.ops.read::<Value>("system", "engraving", json!({})).tell(ui, cx.ops, "system/engraving", "Reading the engraving...") else { return };
            let (report, empty) = engraving_report(&v, &house);
            self.report = if empty { String::new() } else { report.clone() };
            self.name = format!("{} Keypad Engraving.md", if house.is_empty() { "Project" } else { &house });
            // A second way: edit the engraving in System Design, where every keypad's text stands.
            controls::padded(ui, |ui| if controls::link(ui, "Open Engraving in System Design").clicked() {
                cx.publish(Msg::OpenItem { area: "system", id: 1 });
                cx.publish(Msg::Other { to: "system", what: "tab", data: json!("engraving") });
            });
            if empty { states::empty(ui, Icon::Keypad, "No engraving yet", "No keypad, light or fan in this project has engraving. You can add it in System Design.") } else { sheet(ui, &report) }
            return;
        }
        if self.paper == Paper::System { controls::padded(ui, |ui| ui.horizontal_wrapped(|ui| {
            for ((_, name), on) in PARTS.iter().zip(parts.iter_mut()) { controls::switch(ui, on, name); }
            if controls::link(ui, "Select All").clicked() { parts.fill(true) }
            if controls::link(ui, "Deselect All").clicked() { parts.fill(false) }
            controls::switch(ui, &mut self.open_too, "Include unbound connections");
            controls::switch(ui, &mut self.files_too, "Include driver files").on_hover_text("The file of its driver behind every device");
        })); }
        if self.report.is_empty() { return if busy { states::loading(ui, "Reading what the report needs. In a big house this takes a minute or two; you can go to another page meanwhile.") } else if !self.nothing.is_empty() { states::empty(ui, Icon::File, &self.nothing, "") } else if self.paper != Paper::System {
            let what = match self.paper { Paper::Panels => "Each lighting panel with the module in every slot.", Paper::Modules => "Each module with its breakers, terminal block and the lights on its channels.", _ => "Each light on a lighting panel with its load number, watts and where it is connected." };
            states::empty(ui, Icon::File, what, "Press Display Report. It can be copied, saved or printed.")
        } else { states::empty(ui, Icon::File, "No report yet", "Choose the parts and press Display Report. It can be copied or saved.") } }
        sheet(ui, &self.report);
    }
}

/// One line of a report: how deep it stands, what it is, and its words.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Kind { Title, Part, Event, Item(usize), Plain }
fn lines(report: &str) -> impl Iterator<Item = (Kind, &str)> {
    report.lines().filter(|l| !l.trim().is_empty()).map(|l| {
        let (bare, blanks) = (l.trim_start(), l.len() - l.trim_start().len());
        if let Some(t) = l.strip_prefix("### ") { (Kind::Event, t) } else if let Some(t) = l.strip_prefix("## ") { (Kind::Part, t) } else if let Some(t) = l.strip_prefix("# ") { (Kind::Title, t) }
        else if let Some(t) = bare.strip_prefix("- ") { (Kind::Item(blanks / 2), t) } else { (Kind::Plain, l) }
    })
}
/// The report as a page to read: headings and lists, not the marks they are saved with.
fn sheet(ui: &mut Ui, report: &str) {
    let (c, z) = (theme::colors(), theme::sizes());
    let all: Vec<(Kind, &str)> = lines(report).collect();
    let h = z.row.max(theme::body().size + 8.0);
    (ui.spacing_mut().interact_size.y, ui.spacing_mut().item_spacing.y) = (h, 0.0);
    egui::ScrollArea::both().id_salt("report").auto_shrink(false).show_rows(ui, h, all.len(), |ui, rows| {
        for (kind, t) in rows.map(|r| all[r]) {
            ui.horizontal(|ui| {
                ui.set_min_height(h);
                let (left, font, ink) = match kind {
                    Kind::Title => (0.0, egui::FontId::new(z.title, theme::semibold()), c.strong),
                    Kind::Part => (0.0, egui::FontId::new(theme::body().size + 2.0, theme::semibold()), c.accent),
                    Kind::Event => (0.0, egui::FontId::new(theme::body().size, theme::semibold()), c.strong),
                    Kind::Item(d) => (14.0 + d as f32 * 18.0, theme::body(), c.text),
                    Kind::Plain => (0.0, theme::body(), c.muted),
                };
                ui.add_space(z.pad * 2.0 + left);
                if matches!(kind, Kind::Item(_)) { let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, h), egui::Sense::hover()); ui.painter().circle_filled(egui::pos2(r.left() + 3.0, r.center().y), 2.0, c.muted); }
                ui.add(egui::Label::new(egui::RichText::new(t).font(font).color(ink)).selectable(true).extend());
            });
        }
    });
}
/// The report as a web page that asks to be printed.
fn page(report: &str) -> String {
    let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut out = String::from("<!doctype html><meta charset=\"utf-8\"><title>System report</title><style>body{font:11pt sans-serif;margin:2em}h1{font-size:18pt}h2{font-size:14pt;border-bottom:1px solid #999;margin-top:1.5em}h3{font-size:11pt;margin-bottom:.2em}div{margin:.15em 0}h2,h3{break-after:avoid}</style><body onload=\"print()\">\n");
    for (kind, t) in lines(report) {
        let t = esc(t);
        out += &match kind { Kind::Title => format!("<h1>{t}</h1>\n"), Kind::Part => format!("<h2>{t}</h2>\n"), Kind::Event => format!("<h3>{t}</h3>\n"), Kind::Item(d) => format!("<div style=\"margin-left:{}em\">&bull; {t}</div>\n", 1.0 + d as f32 * 1.5), Kind::Plain => format!("<p>{t}</p>\n") };
    }
    out
}
fn printed(name: &str, report: &str) -> Result<std::path::PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("composer-print-{}", std::process::id()));
    let clean: String = name.trim_end_matches(".md").chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    let file = dir.join(format!("{clean}.html"));
    let bad = |e: std::io::Error| format!("The page for printing could not be written: {e}");
    std::fs::create_dir_all(&dir).map_err(bad)?;
    // The names of somebody's house: for this user only.
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).map_err(bad)?; }
    std::fs::write(&file, page(report)).map_err(bad)?;
    Ok(file)
}

/// Composer's Keypad Engraving / Export Engraving Order as a report: every keypad, light and fan with
/// the text engraved on it, by room and device, so the order can be read, saved or printed. Built from
/// the `system`/`engraving` read (` | ` between two lines, [icon 12] an icon); here the lower line is named as such. Returns the text and
/// whether nothing is engraved.
fn engraving_report(v: &Value, house: &str) -> (String, bool) {
    let s = |x: &Value| x.as_str().unwrap_or("").to_string();
    // A finish/size/alignment value as its words, from the choices the read hands out.
    let label = |group: &str, val: &Value| v["choices"][group].as_array().into_iter().flatten().find(|c| c["value"] == *val).map(|c| s(&c["label"])).filter(|l| !l.is_empty()).unwrap_or_else(|| s(val));
    let mut body = String::new();
    let mut last_room: Option<String> = None;
    for d in v["devices"].as_array().into_iter().flatten() {
        let texts: Vec<&Value> = d["texts"].as_array().into_iter().flatten().filter(|t| !s(&t["text"]).trim().is_empty()).collect();
        if texts.is_empty() { continue }
        let room = s(&d["room"]);
        if last_room.as_deref() != Some(room.as_str()) { body += &format!("\n## {}\n", if room.is_empty() { "No room".to_string() } else { room.clone() }); last_room = Some(room); }
        body += &format!("\n### {}{}\n\n", s(&d["name"]), if d["lux"] == true { " (Lux)" } else { "" });
        for t in &texts {
            // A key has room for two lines; the bar between them is only how they are kept.
            let said = s(&t["text"]);
            let said = match said.split_once(" | ") { Some((upper, lower)) => format!("{upper} / {lower} (lower line)"), None => said };
            body += &format!("- {}\n", if t["button"].is_null() { said } else { format!("{}: {said}", s(&t["name"])) });
            if let Some(why) = t["problem"].as_str() { body += &format!("  - Check: {why}\n") }
        }
        let style = &d["style"];
        let bits: Vec<String> = [("FINISH", "Finish"), ("TEXT_SIZE", "Text size"), ("ENGRAVING_ALIGNMENT", "Alignment")].iter().filter_map(|(tag, lab)| { let val = &style[*tag]; (!val.is_null()).then(|| format!("{lab}: {}", label(tag, val))) }).collect();
        if !bits.is_empty() { body += &format!("  - {}\n", bits.join(", ")) }
    }
    let empty = body.trim().is_empty();
    let head = if house.trim().is_empty() { "Keypad Engraving" } else { house.trim() };
    let mut text = format!("# {head}\n\nKeypad Engraving, {}\n{body}", kit::when::now().full());
    let plates = v["keypads"].as_u64().unwrap_or(0);
    if plates > 0 { text += &format!("\n{} with no plate yet.\n", if plates == 1 { "1 keypad".to_string() } else { format!("{plates} keypads") }) }
    (text, empty)
}

fn go(fix: &Fix, cx: &mut Cx) {
    match fix {
        Fix::Network(id) => { cx.publish(Msg::Show("connections")); cx.publish(Msg::Other { to: "connections", what: "network", data: json!({ "id": id }) }) }
        Fix::Connections => cx.publish(Msg::Show("connections")),
        Fix::Item(id) => cx.publish(Msg::OpenItem { area: "system", id: *id }),
        Fix::Script(event, step) => cx.publish(Msg::OpenScript { event: event.clone(), step: *step }),
        Fix::Nowhere => {}
    }
}
/// The rows of both answers, the worst first. Both tell about scripts that use something that is gone: the answer about
/// the scripts knows the line, so the other one is left out as soon as it is there.
fn findings(project: Option<&Value>, scripts: Option<&Value>) -> Vec<Finding> {
    let mut out = vec![];
    for p in scripts.and_then(|v| v["problems"].as_array()).into_iter().flatten() {
        let (at, line) = (text(&p["title"]), text(&p["text"]));
        let event = EventRef { device: p["device"].as_i64().unwrap_or(0), event: p["event"].as_i64().unwrap_or(0), variable: (p["device"] == 100001).then(|| p["event"].as_i64().unwrap_or(0)), title: at.clone() };
        out.push(Finding { level: if p["level"] == "error" { 0 } else { 1 }, part: Part::Programming, what: text(&p["why"]), more: String::new(), at: if line.is_empty() { at } else { format!("{at}: {line}") }, todo: "Open the script".into(), fix: Fix::Script(event, p["step"].as_i64()), item: None, code: String::new(), offer: None });
    }
    for f in project.and_then(|v| v["findings"].as_array()).into_iter().flatten() {
        let code = f["code"].as_str().unwrap_or("");
        if scripts.is_some() && matches!(code, "step_gone" | "script_gone") { continue }
        let id = f["item_id"].as_i64().filter(|i| *i > 0);
        let item = |t: &str| (t.to_string(), id.map_or(Fix::Nowhere, Fix::Item));
        let (todo, fix) = match code {
            "no_address" => ("Identify it in Connections > Network".into(), Fix::Network(id)),
            "address_twice" => ("Correct one of them in Connections > Network".into(), Fix::Network(id)),
            "no_addresses" => ("Identify them in Connections > Network".into(), Fix::Network(None)),
            "no_connections" => ("Make the connections in Connections".into(), Fix::Connections),
            "no_controller" | "no_devices" => item("Add it in System Design"),
            "name_twice" => item("Rename one in System Design"),
            "left_over" => item("Remove it in System Design"),
            "no_position" => item("Set latitude and longitude in the project's settings"),
            _ => item("Open it in System Design"),
        };
        // What the title does not say: which devices share the address, how many schedules it is about.
        let (what, more) = (text(&f["title"]), text(&f["text"]));
        // The rest is told when the pointer rests on the row.
        let (what, more) = if matches!(code, "left_over" | "no_address" | "no_devices" | "no_controller" | "no_addresses" | "no_connections") || more.is_empty() { (what, more) } else { (format!("{what}: {more}"), String::new()) };
        out.push(Finding { level: match f["level"].as_str() { Some("alarm" | "error") => 0, Some("warning") => 1, _ => 2 }, part: match f["part"].as_str() { Some("programming") => Part::Programming, Some("network") => Part::Network, _ => Part::Project }, what, more, at: text(&f["where"]), todo, fix, item: id, code: code.into(), offer: None });
    }
    out.sort_by_key(|f| f.level);
    out
}
/// What the other parts of the program know about the same house. Nothing of it is needed: what does not answer is left out.
#[derive(Default)]
struct Side([Option<Arc<Value>>; 6]);
const NETWORK: usize = 0;
const HEARD: usize = 1;
const LINES: usize = 2;
const SCAN: usize = 3;
const HOUSE: usize = 4;
const UPDATES: usize = 5;
impl Side {
    fn read(cx: &mut Cx) -> Side {
        let mut out = Side::default();
        out.0[NETWORK] = cx.read("connections", "network", json!({})).value;
        out.0[UPDATES] = cx.read("tools", "update_state", json!({})).value;
        if cx.ops.has("ovrc") { out.0[HOUSE] = cx.read("ovrc", "house", json!({})).value }
        // The scan is compared with the project only when there is one, and in the words Connections > Network uses too.
        if let Some(rows) = out.0[NETWORK].clone() && cx.ops.has("net") {
            out.0[SCAN] = cx.read("net", "devices", json!({})).value.filter(|s| s["devices"].as_array().is_some_and(|d| !d.is_empty()));
            if out.0[SCAN].is_some() {
                out.0[HEARD] = cx.read("connections", "available", json!({})).value;
                let name = cx.ops.status()["director"]["name"].as_str().filter(|n| !n.is_empty() && *n != "Unknown").unwrap_or(&cx.shared.project).to_string();
                let entries = entries(&rows, out.0[HEARD].as_deref());
                out.0[LINES] = cx.read("net", "project_check", json!({ "project": name, "entries": entries })).value;
            }
        }
        out
    }
    fn at(&self, n: usize) -> &Value { self.0[n].as_deref().unwrap_or(&Value::Null) }
    fn add(&self, all: &mut Vec<Finding>) {
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let place = &self.at(HOUSE)["place"];
        for f in all.iter_mut() {
            match f.code.as_str() {
                "no_position" => if let (Some(lat), Some(lng)) = (place["lat"].as_f64(), place["lng"].as_f64()) && (lat, lng) != (0.0, 0.0) {
                    let v = format!("{lat}, {lng}");
                    f.offer = Some(Offer { says: format!("OvrC has {v} for this house{}.", self.at(HOUSE)["address"].as_str().map(|a| format!(" ({a})")).unwrap_or_default()), title: format!("Position of the house set to {v}"), call: Call::new("system", "set_project", json!({ "field": "position", "value": v })) });
                    f.todo = "Use the position from OvrC, or set your own".into();
                },
                // One single likely device: more than one is for the page that shows them side by side.
                "no_address" => {
                    let Some(l) = list(&self.at(LINES)["lines"]).into_iter().find(|l| l["device_id"].as_i64() == f.item && l["maybe"].as_array().is_some_and(|m| m.len() == 1)) else { continue };
                    let Some(d) = list(&self.at(SCAN)["devices"]).into_iter().find(|d| d["id"] == l["maybe"][0]) else { continue };
                    let Some(row) = list(&self.at(NETWORK)["rows"]).into_iter().find(|r| r["device_id"] == l["device_id"] && r["binding_id"] == l["binding_id"]) else { continue };
                    let ip = text(&d["ip"]);
                    if ip.is_empty() { continue }
                    // A device that announces itself is known by that name and followed to any address; else by its address.
                    let heard = list(&self.at(HEARD)["devices"]).into_iter().find(|h| h["address"] == ip.as_str() && !text(&h["uuid"]).is_empty() && !text(&row["driver"]).is_empty() && h["driver"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(row["driver"].as_str().unwrap_or(""))));
                    let mut args = json!({ "device": row["device_id"], "binding": row["binding_id"], "address": ip, "type": 2, "search_type": row["ssdp_type"] });
                    if let Some(h) = heard { (args["address"], args["type"], args["search_type"]) = (h["uuid"].clone(), json!(1), h["type"].clone()) }
                    let name = [&d["given"], &d["name"], &d["model"], &d["maker"]].into_iter().map(text).find(|t| !t.is_empty()).unwrap_or_else(|| "a device".into());
                    f.offer = Some(Offer { says: format!("Probably this one: {name} at {ip}, from the network scan."), title: format!("{} is at {ip}", f.at), call: Call::new("connections", "network_set", args) });
                    f.todo = format!("Probably {name} at {ip}");
                }
                _ => {}
            }
        }
        // Offline: what Director says about each connection, and the Update Manager about Control4's own devices.
        let told = list(&self.at(HOUSE)["devices"]);
        let mut had = std::collections::HashSet::new();
        let mut off: Vec<(i64, String, String)> = list(&self.at(NETWORK)["rows"]).iter().filter(|r| r["online"] == false).map(|r| (r["device_id"].as_i64().unwrap_or(0), place_of(&r["room"], &r["device_name"]), text(if text(&r["ip"]).is_empty() { &r["address"] } else { &r["ip"] }))).collect();
        off.extend(list(&self.at(UPDATES)["devices"]).iter().filter(|d| d["online"] == false).map(|d| (d["id"].as_i64().unwrap_or(0), place_of(&d["room"], &d["name"]), text(&d["address"]))));
        for (id, at, ip) in off.into_iter().filter(|(id, at, _)| *id > 0 && had.insert(at.to_lowercase()) ) {
            if all.iter().any(|f| f.code == "no_address" && f.item == Some(id)) { continue }
            let seen = !ip.is_empty() && told.iter().any(|t| t["address"] == ip.as_str() && t["state"] == "online");
            let todo = if seen { "OvrC says it is online: restart it, or identify it again" } else { "Look at its power and its network" };
            all.push(Finding { level: 1, part: Part::Network, what: "Offline".into(), more: if ip.is_empty() { String::new() } else { format!("Its address is {ip}") }, at, todo: todo.into(), fix: Fix::Network(Some(id)), item: Some(id), code: "offline".into(), offer: None });
        }
        all.sort_by_key(|f| f.level);
    }
}
fn place_of(room: &Value, name: &Value) -> String { match (text(room), text(name)) { (r, n) if r.is_empty() || r == n => n, (r, n) => format!("{r} > {n}") } }
/// The addresses of the project as the Network area takes them.
fn entries(rows: &Value, heard: Option<&Value>) -> Value {
    let heard_at = |uuid: &str| heard.and_then(|h| h["devices"].as_array()).into_iter().flatten().find(|h| !uuid.is_empty() && h["uuid"].as_str().is_some_and(|u| u.eq_ignore_ascii_case(uuid))).map(|h| text(&h["address"])).unwrap_or_default();
    rows["rows"].as_array().into_iter().flatten().filter(|r| r["network"] == "ip").map(|r| {
        let (own, uuid) = (r["address_type"] == 1, text(&r["uuid"]));
        let at = if !own { text(&r["address"]) } else if text(&r["ip"]).is_empty() { heard_at(&uuid) } else { text(&r["ip"]) };
        let name = match text(&r["room"]) { room if room.is_empty() => text(&r["device_name"]), room => format!("{room} \u{203a} {}", text(&r["device_name"])) };
        json!({ "name": name, "address": at, "uuid": if own { uuid } else { String::new() }, "model": text(&r["model"]), "driver": text(&r["driver"]), "device_id": r["device_id"], "binding_id": r["binding_id"] })
    }).collect()
}
/// What was looked at, only for what answered.
fn checked(project: Option<&Value>, scripts: Option<&Value>) -> Vec<String> {
    let mut out = vec![];
    if let Some(v) = scripts { out.push(format!("Scripts: {}. Lines that use something that is gone, empty If and While, loops without a delay, delays over a minute, lines that never run, scripts that start themselves.", v["scripts"].as_u64().unwrap_or(0))) }
    if let Some(v) = project {
        out.push(format!("Network devices: {}. No address, one address twice.", v["network_devices"].as_u64().unwrap_or(0)));
        out.push("Project: a controller, devices, connections, the position of the house, one name twice in a room, devices left over from a replacement.".into());
        if let Some(n) = v["steps_switched_off"].as_u64().filter(|n| *n > 0) { out.push(format!("Disabled in the scripts: {}.", many(n, "line"))) }
    }
    out
}

fn links(v: &Value) -> Vec<Link> {
    let mut out = vec![];
    for b in v["bindings"].as_array().into_iter().flatten() {
        let classes = b["classes"].as_array().into_iter().flatten().map(text).collect::<Vec<_>>().join(", ");
        let to = b["bound"].as_array().into_iter().flatten().map(|e| match (text(&e["device"]), text(&e["room"]), text(&e["name"])) { (d, r, n) if r.is_empty() || r == d => format!("{d}->{n}"), (d, r, n) => format!("{r}->{d}->{n}") }).collect::<Vec<_>>().join("; ");
        out.push(Link { device_id: b["device_id"].as_i64().unwrap_or(0), device: text(&b["device"]), room: text(&b["room"]), name: text(&b["name"]), kind: match b["type"].as_i64() { Some(1) => "Control", Some(5) => "Video", Some(6) => "Audio", Some(7) => "RoomControl", _ => "" }, classes, side: match b["provider"].as_bool() { Some(true) => "Output", Some(false) => "Input", None => "" }, to, is_room: b["kind"] == "room" });
    }
    // By room and device, the way a person looks one up; the controller answers in no order at all. What is in no room
    // (the agents) comes last.
    out.sort_by_cached_key(|l: &Link| { let of = if l.is_room { &l.device } else { &l.room }; (of.is_empty(), of.to_lowercase(), !l.is_room, l.device.to_lowercase(), l.name.to_lowercase()) });
    out
}
/// Room > event > steps, and where a double click on a row goes.
fn script(v: &Value) -> (Vec<Node>, HashMap<i64, (EventRef, Option<i64>)>) {
    fn steps(list: &Value, depth: usize, e: &EventRef, out: &mut Vec<Node>, at: &mut HashMap<i64, (EventRef, Option<i64>)>) {
        for s in list.as_array().into_iter().flatten() {
            let step = s["id"].as_i64().unwrap_or(0);
            let id = kit::tree::key(&(e.device, e.event, step));
            let icon = match s["kind"].as_str().unwrap_or("") { "if" => Icon::Conditional, "while" => Icon::Loop, "else" => Icon::Else, "note" => Icon::Comment, _ => match s["command"].as_str() { Some("DELAY") => Icon::Delay, Some("RETURN" | "STOP") => Icon::Halt, Some("BREAK") => Icon::Break, _ => Icon::Command } };
            let on = s["enabled"] != false;
            out.push(Node::new(id, depth, text(&s["display"]), icon).muted(!on).detail(if on { "" } else { "Disabled" }));
            at.insert(id, (e.clone(), Some(step)));
            steps(&s["children"], depth + 1, e, out, at);
        }
    }
    let (mut out, mut at) = (vec![], HashMap::new());
    let mut events: Vec<&Value> = v["events"].as_array().into_iter().flatten().collect();
    events.sort_by_cached_key(|e| (text(&e["room"]), text(&e["device"])));
    let mut room = None;
    for e in events {
        let r = text(&e["room"]);
        if room.as_ref() != Some(&r) { out.push(Node::new(kit::tree::key(&("room", &r)), 0, if r.is_empty() { "Agents and project" } else { &r }, Icon::Room)); room = Some(r) }
        let (device, event) = (e["device_id"].as_i64().unwrap_or(0), e["event_id"].as_i64().unwrap_or(0));
        let what = EventRef { device, event, variable: (device == 100001).then_some(event), title: text(&e["event"]) };
        let id = kit::tree::key(&(device, event));
        out.push(Node::new(id, 1, what.title.clone(), Icon::Event).detail(many(e["step_count"].as_u64().unwrap_or(0), "line")).also(text(&e["device"])));
        at.insert(id, (what.clone(), None));
        steps(&e["steps"], 2, &what, &mut out, &mut at);
    }
    (out, at)
}
/// "Show Actions": the same programming read the other way round — every command gathered under the
/// device it acts on, not under the event that runs it. What each device is told to do, and from where.
fn actions(v: &Value) -> (Vec<Node>, HashMap<i64, (EventRef, Option<i64>)>) {
    struct Act { line: String, on: bool, place: String, from: String, eref: EventRef, step: i64 }
    fn walk(list: &Value, eref: &EventRef, place: &str, from: &str, by: &mut std::collections::BTreeMap<(String, i64), Vec<Act>>) {
        for s in list.as_array().into_iter().flatten() {
            let dev = s["device_id"].as_i64().unwrap_or(0);
            if dev > 0 && s["command"].as_str().is_some() {
                by.entry((text(&s["device"]), dev)).or_default().push(Act {
                    line: text(&s["display"]), on: s["enabled"] != false,
                    place: place.to_string(), from: from.to_string(), eref: eref.clone(), step: s["id"].as_i64().unwrap_or(0),
                });
            }
            walk(&s["children"], eref, place, from, by);
        }
    }
    let mut by: std::collections::BTreeMap<(String, i64), Vec<Act>> = std::collections::BTreeMap::new();
    for e in v["events"].as_array().into_iter().flatten() {
        let (device, event) = (e["device_id"].as_i64().unwrap_or(0), e["event_id"].as_i64().unwrap_or(0));
        let eref = EventRef { device, event, variable: (device == 100001).then_some(event), title: text(&e["event"]) };
        let place = { let r = text(&e["room"]); if r.is_empty() { text(&e["device"]) } else { format!("{r} > {}", text(&e["device"])) } };
        walk(&e["steps"], &eref, &place, &eref.title.clone(), &mut by);
    }
    let (mut out, mut at) = (vec![], HashMap::new());
    for ((name, dev), acts) in by {
        out.push(Node::new(kit::tree::key(&("target", dev)), 0, name, Icon::Device).detail(many(acts.len() as u64, "action")));
        for (n, a) in acts.into_iter().enumerate() {
            let id = kit::tree::key(&("act", dev, a.eref.device, a.eref.event, a.step, n));
            out.push(Node::new(id, 1, a.line, Icon::Command).muted(!a.on).also(format!("from {} ({})", a.from, a.place)));
            at.insert(id, (a.eref, Some(a.step)));
        }
    }
    (out, at)
}
/// A programming tree as a web page that asks to be printed, the same way a report is.
fn tree_page(nodes: &[Node]) -> String {
    let mut out = String::from("# Programming\n\n");
    for n in nodes {
        let tail = if n.muted { " (disabled)" } else { "" };
        if n.depth == 0 {
            out.push_str(&format!("\n## {}{tail}\n\n", n.label));
        } else {
            out.push_str(&format!("{}- {}{tail}\n", "  ".repeat(n.depth - 1), n.label));
        }
    }
    out
}
fn csv<'a>(head: &[&'a str], rows: impl Iterator<Item = Vec<&'a str>>) -> String {
    std::iter::once(head.to_vec()).chain(rows).map(|r| r.iter().map(|c| format!("\"{}\"", c.replace('"', "\"\""))).collect::<Vec<_>>().join(",") + "\n").collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_report_is_read_as_a_page() {
        let r = "# House\n\nSystem report\n\n## Devices\n\n- Kitchen\n  - Cans <1>\n\n### When it opens\n";
        assert_eq!(lines(r).collect::<Vec<_>>(), [(Kind::Title, "House"), (Kind::Plain, "System report"), (Kind::Part, "Devices"), (Kind::Item(0), "Kitchen"), (Kind::Item(1), "Cans <1>"), (Kind::Event, "When it opens")]);
        let p = page(r);
        assert!(p.contains("<h2>Devices</h2>") && p.contains("Cans &lt;1&gt;") && !p.contains("## "), "{p}");
    }
}