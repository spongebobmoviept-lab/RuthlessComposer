//! Devices: scan, the list, what is new, changed, gone or wrong, jobs and saved scans.
use crate::Go;
use crate::device::Detail;
use crate::list::{Device, List, KINDS, ago, kind_icon, kind_name, millis};
use crate::known::Known;
use crate::nets::Nets;
use crate::project::{Mark, Project, State};
use crate::room::{self, Chip, chips, line};
use crate::rows::Rows;
use area::{AreaError, Cx, Jobs, Value, json};
use egui::{Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, Ui, vec2};
use kit::theme::{body_medium, semibold, small};
use kit::{Ask, Column, Icon, Size, Table, colors, controls, dialog, menu, pane, sizes, split, states};
use c4_area_net::services;
use std::borrow::Cow;

/// Which columns there is room for. What has none is in the details, and is searched all the same.
fn columns(room: f32, project: bool, ovrc: bool) -> Vec<Column> {
    const OVRC: Column = Column::new("ovrc", "In OvrC", 78.0);
    // Beside a list that is wide enough for it. The filter for it is always there.
    if ovrc && room > 900.0 { let mut c = columns(room - 78.0, project, false); c.insert(if project { 3 } else { 2 }, OVRC); return c }
    const NAME: Column = Column::new("name", "Name", 190.0).grow();
    const IP: Column = Column::new("ip", "Address", 116.0);
    const IN: Column = Column::new("in", "In the project", 190.0).grow();
    const SHORT: Column = Column::new("name", "Name", 165.0).grow();
    const TIGHT: Column = Column::new("in", "In the project", 150.0).grow();
    const KIND: Column = Column::new("kind", "Kind", 112.0);
    const MAKER: Column = Column::new("maker", "Maker", 110.0);
    const MODEL: Column = Column::new("model", "Model", 110.0);
    const MAC: Column = Column::new("mac", "MAC address", 150.0);
    const SERVICES: Column = Column::new("services", "Services", 150.0);
    const FEW: Column = Column::new("services", "Services", 105.0);
    const MS: Column = Column::new("ms", "Answer", 66.0).right();
    if project { Rows::fit(room, &[&[NAME, IP, IN, KIND, SERVICES, MAKER, MODEL, MAC, MS], &[NAME, IP, IN, KIND, SERVICES, MAKER, MS], &[NAME, IP, IN, KIND, SERVICES], &[SHORT, IP, TIGHT, FEW], &[SHORT, IP, TIGHT], &[NAME, IP]]) }
    else { Rows::fit(room, &[&[NAME, IP, KIND, SERVICES, MAKER, MODEL, MAC, MS], &[NAME, IP, KIND, SERVICES, MAKER, MODEL, MS], &[NAME, IP, KIND, SERVICES, MAKER], &[NAME, IP, KIND, SERVICES], &[SHORT, IP, FEW], &[NAME, IP]]) }
}
/// What is searched.
const FACTS: &[&str] = &["name", "names", "ip", "also", "in", "kind", "maker", "model", "mac", "services", "answers", "serial", "note"];
/// What a column says about a device.
fn says<'d>(d: &'d Device, key: &str, project: &Project, known: &Known) -> Cow<'d, str> {
    match key {
        "name" if !d.name.is_empty() => d.name.as_str().into(),
        "name" if !d.model.is_empty() => d.model.as_str().into(),
        "name" if !d.maker.is_empty() => format!("{} device", d.maker).into(),
        "name" | "ip" => d.ip.as_str().into(),
        // Every name that anyone told, also when a person gave it another one.
        "names" => d.facts.get("name").map(|n| n.values().cloned().collect::<Vec<_>>().join(" ")).unwrap_or_default().into(),
        "also" => d.also.join(" ").into(),
        "in" => place(d, project).into(),
        "ovrc" => if d.is_me() || !known.ready { "" } else if known.of(&d.mac).is_some() { "Yes" } else if d.mac.is_empty() { "Not known" } else { "No" }.into(),
        "kind" => if d.kind.is_empty() { "" } else { kind_name(&d.kind) }.into(),
        "maker" => d.maker.as_str().into(),
        "model" => d.model.as_str().into(),
        "mac" => d.mac.as_str().into(),
        "services" => services::short(&d.answers).join(", ").into(),
        // Every word and number that somebody may look for.
        "answers" => d.answers.iter().map(|s| format!("{} {} {}", s.name, services::words(s), s.port.map_or(String::new(), |p| p.to_string()))).collect::<Vec<_>>().join(" ").into(),
        "serial" => d.serial.as_str().into(),
        "note" => d.note.as_str().into(),
        // To sort by: its cell is painted here.
        _ => d.ms.map_or("".into(), |m| format!("{m:.4}").into()),
    }
}
fn place(d: &Device, project: &Project) -> String {
    match project.mark(d.id) { Mark::Wait => "...".into(), Mark::In(l) | Mark::Moved(l) => l.name.clone(), Mark::Took(l) => format!("No, has the address of {}", l.short()), Mark::Perhaps(l) => format!("No, perhaps {}", l.short()), Mark::Not => if d.is_me() { String::new() } else { "No".into() } }
}

/// "port 22" and ":22" ask for one port, and not for everything with these numbers in its address.
fn asked_port(find: &str) -> Option<u16> {
    let t = find.trim().to_lowercase();
    t.strip_prefix("port").or(t.strip_prefix(':'))?.trim().parse().ok()
}

enum Todo { Start(Value), Stop, Jobs, Open, Export, Scans, Compare, SetList, Check, Delete }
enum Question { Start(Value), OtherSite(Option<String>), NewJob, Delete(String) }
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Show { #[default] All, New, Changed, Gone, Unchecked, Problems, NotIn, Moved, Lost, InOvrc, NotInOvrc }
/// A dialog that is open.
enum Open { History { scans: Vec<Value>, older: usize, newer: usize, result: Option<Value> }, Compare { text: String, result: Option<Value> } }

pub struct Scan {
    table: Table,
    rows: Rows,
    pub detail: Detail,
    range: String,
    mode: String,
    kind: Option<String>,
    show: Show,
    jobs: Jobs<Todo>,
    ask: Option<Ask<Question>>,
    pub nets: Nets,
    /// Only devices with this kind of service.
    service: Option<&'static str>,
    /// What is wrong with the range, until it is corrected.
    wrong: Option<String>,
    /// All notes about the scan, and not only the first.
    all_notes: bool,
    asked: bool,
    /// It ran in the frame before.
    scanning: bool,
    names: Vec<Value>,
    open: Option<Open>,
    /// Scan as soon as it is known which network this is.
    begin: bool,
}
impl Default for Scan {
    fn default() -> Self { Scan { table: Table::default(), rows: Rows::default(), detail: Detail::default(), range: String::new(), mode: "normal".into(), kind: None, show: Show::All, jobs: Jobs::default(), ask: None, nets: Nets::default(), service: None, wrong: None, all_notes: false, asked: false, scanning: false, names: vec![], open: None, begin: false } }
}

impl Scan {
    pub fn select(&mut self, id: i64) { self.table.select(id); (self.kind, self.service, self.show) = (None, None, Show::All); self.rows.find.clear() }
    /// Every job counts its devices from one.
    pub fn other_house(&mut self) { self.detail = Default::default(); self.nets.other_house() }
    pub fn start(&mut self, cx: &mut Cx, range: Option<String>) {
        if let Some(r) = range { self.range = r }
        // Said here, once, and not by a message for each try.
        self.wrong = if self.range.trim().is_empty() { None } else { c4_area_net::range(&self.range).err() };
        if self.wrong.is_some() { return }
        let args = json!({ "ranges": self.range.trim(), "mode": self.mode });
        self.jobs.start(Todo::Start(args.clone()), cx.run("net", "scan_start", args));
    }
    /// Scan what was scanned before, or else the own network.
    pub fn begin(&mut self, cx: &mut Cx) { if self.range.trim().is_empty() { self.begin = true } else { self.start(cx, None) } }
    pub fn stop(&mut self, cx: &mut Cx) { self.jobs.start(Todo::Stop, cx.run("net", "scan_stop", json!({}))) }
    pub fn export(&mut self, cx: &mut Cx, format: &str) { self.jobs.start(Todo::Export, cx.run("net", "export", json!({ "format": format }))) }

    fn finish(&mut self, cx: &mut Cx, list: &mut List) {
        for (todo, r) in self.jobs.done() {
            match (todo, r) {
                (Todo::Start(args), Err(e)) => self.refused(args, e, cx),
                (_, Err(e)) => cx.error(&e),
                (Todo::Start(_), Ok(v)) => { if let Some(r) = v["ranges"].as_str() { self.range = r.into() } list.reload() }
                (Todo::Stop, Ok(_)) => list.reload(),
                (Todo::Jobs, Ok(v)) => self.names = v["jobs"].as_array().cloned().unwrap_or_default(),
                (Todo::Open, Ok(v)) => { list.take(&v); self.table.selected.clear(); (self.kind, self.service, self.show) = (None, None, Show::All); self.rows.find.clear(); self.range = if list.ranges.is_empty() { self.nets.own() } else { list.ranges.clone() }; self.wrong = None; self.nets.read(cx); self.jobs.start(Todo::Jobs, cx.run("net", "jobs", json!({}))) }
                (Todo::Delete, Ok(_)) => { cx.ok("The job is deleted"); self.jobs.start(Todo::Jobs, cx.run("net", "jobs", json!({}))) }
                (Todo::Export, Ok(v)) => cx.ok(format!("Saved as {}", v["path"].as_str().unwrap_or(""))),
                (Todo::Scans, Ok(v)) => { let scans = v["scans"].as_array().cloned().unwrap_or_default(); let older = 1.min(scans.len().saturating_sub(1)); self.open = Some(Open::History { scans, older, newer: 0, result: None }); self.compare(cx) }
                (Todo::Compare, Ok(v)) => if let Some(Open::History { result, .. }) = &mut self.open { *result = Some(v) },
                (Todo::SetList, Ok(_)) => { list.reload(); self.jobs.start(Todo::Check, cx.run("net", "list_check", json!({}))) }
                (Todo::Check, Ok(v)) => if let Some(Open::Compare { result, .. }) = &mut self.open { *result = Some(v) },
            }
        }
    }
    /// Some refusals are questions.
    fn refused(&mut self, mut args: Value, e: AreaError, cx: &Cx) {
        let confirm = e.detail.as_ref().and_then(|d| d["confirm"].as_str()).unwrap_or("").to_string();
        if confirm.is_empty() { if e.status == 400 { self.wrong = Some(e.message) } else { cx.error(&e) } return }
        args[confirm.as_str()] = json!(true);
        self.ask = Some(if e.code == "other_site" {
            let other = e.detail.and_then(|d| d["job"].as_str().map(str::to_string));
            let yes = if let Some(o) = &other { format!("Open \"{o}\"") } else { "New job".into() };
            Ask::new("Another network", e.message, yes, Question::OtherSite(other))
        } else if e.code == "scan_running" { Ask::new("A scan is running", e.message, "Stop it and start this one", Question::Start(args))
        } else { Ask::new("Scan another network", e.message, "Scan", Question::Start(args)) });
    }
    fn answer(&mut self, cx: &mut Cx, list: &List, project: &Project) {
        let Some((q, text)) = Ask::show(&mut self.ask, cx.ctx) else { return };
        match q {
            Question::Start(args) => self.jobs.start(Todo::Start(args.clone()), cx.run("net", "scan_start", args)),
            Question::OtherSite(Some(job)) => self.jobs.start(Todo::Open, cx.run("net", "job_open", json!({ "name": job }))),
            Question::OtherSite(None) => self.new_job(list, project),
            Question::NewJob => self.jobs.start(Todo::Open, cx.run("net", "job_open", json!({ "name": text }))),
            Question::Delete(name) => self.jobs.start(Todo::Delete, cx.run("net", "job_delete", json!({ "name": name, "confirm": true }))),
        }
    }
    /// The name is there already when the project or OvrC has one for this house.
    pub fn new_job(&mut self, list: &List, project: &Project) {
        let name = [project.name(), &list.known.house].into_iter().find(|n| !n.is_empty() && *n != list.job).unwrap_or("");
        self.ask = Some(Ask::text("New job", "Name of the job or the house", name, "Start", Question::NewJob));
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &mut List, project: &mut Project, ovrc: &crate::ovrc::Shared, go: &mut Option<Go>) {
        self.finish(cx, list);
        if !self.asked && list.loaded { self.asked = true; self.jobs.start(Todo::Jobs, cx.run("net", "jobs", json!({}))) }
        if list.loaded && self.nets.poll(cx, &mut self.range) && self.range.is_empty() { self.range = if list.ranges.is_empty() { self.nets.own() } else { list.ranges.clone() } }
        // After a scan there may be signs of other networks.
        if std::mem::replace(&mut self.scanning, list.status.running) && !list.status.running { self.nets.scan_over(cx, !list.status.stopped) }
        self.answer(cx, list, project);
        if self.begin && !self.range.trim().is_empty() { self.begin = false; self.start(cx, None) }
        self.dialogs(cx, list);
        if self.nets.dialog(cx, &mut self.range, list.status.running) { self.start(cx, None) }
        self.header(ui, cx, list, project);
        if !list.loaded {
            match list.error.take() { Some(e) => { if states::error(ui, "The device list could not be read", &e) { list.reload() } else { list.error = Some(e) } } None => states::loading(ui, "Reading the device list...") }
            return;
        }
        if list.rows.is_empty() && !list.status.running { self.first(ui, cx, list); return }
        self.filters(ui, list, project);
        // Whether two devices share an address matters to who looks for that; for the others it stands below, at Neighbours.
        if let Some(more) = self.nets.hint(ui, list) { self.start(cx, Some(more)) }
        let notes: Vec<&str> = list.unsure().into_iter().filter(|n| self.show == Show::Problems || !n.contains("share one address")).collect();
        for n in notes.iter().take(if self.all_notes { usize::MAX } else { 1 }) { unsure(ui, n) }
        if notes.len() > 1 { controls::toolbar(ui, |ui| if controls::link(ui, &if self.all_notes { "Fewer notes".to_string() } else { format!("{} more about this scan", notes.len() - 1) }).clicked() { self.all_notes ^= true }) }
        if let State::OtherJob { text, .. } = &project.state { self.other_job(ui, &text.clone(), list, project) }
        let one = self.table.one().and_then(|id| list.get(id)).cloned();
        let all = ui.available_rect_before_wrap();
        let foot = Rect::from_min_max(egui::pos2(all.left(), all.bottom() - 30.0), all.max);
        let mut body = ui.new_child(egui::UiBuilder::new().id_salt("scan body").max_rect(Rect::from_min_max(all.min, egui::pos2(all.right(), foot.top()))));
        ui.advance_cursor_after_rect(all);
        if let Some(d) = one {
            let [left, right] = split::columns(&mut body, "net.scan", [Size::Rest(300.0), Size::Fixed(344.0, 280.0)]);
            pane(&mut body, left, |ui| self.table(ui, cx, list, project, go));
            pane(&mut body, right, |ui| if self.detail.ui(ui, cx, &d, &list.known, &list.unifi, project, ovrc, &list.check, list.status.running, go) { self.table.selected.clear() });
        } else { self.detail.save(cx); self.table(&mut body, cx, list, project, go) }
        footer(ui, foot, list);
    }

    fn header(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, project: &Project) {
        let running = list.status.running;
        controls::pane_title(ui, "Devices", |ui| {
            if running { if controls::danger(ui, Icon::Stop, "Stop").clicked() { self.stop(cx) } }
            else if controls::button_with(ui, Icon::Search, "Scan", controls::Tone::Primary, list.loaded && !self.range.trim().is_empty(), "Type a range first").clicked() { self.start(cx, None) }
            ui.add_space(6.0);
            menu::button(ui, Icon::More, "", |ui| {
                if menu::item(ui, Icon::Export, "Export to Excel", "").clicked() { self.export(cx, "xlsx") }
                if menu::item(ui, Icon::Table, "Export to CSV", "").clicked() { self.export(cx, "csv") }
                menu::separator(ui);
                if menu::item(ui, Icon::History, "Compare with an earlier scan...", "").clicked() { self.jobs.start(Todo::Scans, cx.run("net", "scans", json!({}))) }
                if menu::item(ui, Icon::Compare, "Compare with a list of addresses...", "").clicked() { self.open = Some(Open::Compare { text: String::new(), result: None }); if list.compare_with.0 > 0 { self.jobs.start(Todo::Check, cx.run("net", "list_check", json!({}))) } }
            });
            self.job_menu(ui, cx, list, project);
        });
        controls::toolbar(ui, |ui| {
            let wide = ui.available_width() > 760.0;
            let r = controls::field(ui, &mut self.range, "Range, like 192.168.1.0/24", if wide { 230.0 } else { 160.0 });
            // Several networks are longer than the field.
            let all = crate::nets::parts(&self.range);
            let r = if all.len() > 1 && !r.has_focus() { r.on_hover_text(all.join("\n")) } else { r };
            if r.changed() && self.wrong.is_some() { self.wrong = c4_area_net::range(&self.range).err().filter(|_| !self.range.trim().is_empty()) }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !running { self.start(cx, None) }
            let n = self.nets.all.len();
            if controls::named(controls::button(ui, Icon::Network, &if n > 1 && wide { format!("Networks ({n})") } else { "Networks".into() }), "Networks").on_hover_text("Choose which networks to scan, or all of them").clicked() { self.nets.open = true; self.nets.read(cx) }
            controls::segments(ui, &mut self.mode, &[("ping".to_string(), "Ping only"), ("normal".into(), "Normal"), ("deep".into(), "Deep")]);
            let ports = match self.mode.as_str() { "ping" => "no ports".to_string(), "deep" => format!("{} ports each", self.nets.ports.1), _ => format!("{} ports each", self.nets.ports.0) };
            if self.nets.ports.0 > 0 && ui.available_width() > 260.0 + room::wide(ui, &ports, small()) + 12.0 { controls::hint(ui, &ports).on_hover_text("How many ports of every device a scan asks. Deep takes a little longer and finds more services."); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| { room::search(ui, &mut self.rows.find, "Search name, address, service", ui.available_width().min(260.0)); });
        });
        if let Some(e) = &self.wrong { line(ui, Some((Icon::Error, colors().danger)), e) }
    }
    fn job_menu(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, project: &Project) {
        let mut ask = false;
        menu::button(ui, Icon::Folder, &list.job, |ui| {
            for j in &self.names {
                let name = j["name"].as_str().unwrap_or("");
                let on = name == list.job;
                let n = j["devices"].as_u64().unwrap_or(0);
                if menu::item_with(ui, Icon::Folder, name, &format!("{n} devices"), on.then_some(true), if list.status.running && !on { "Stop the scan first" } else { "" }).clicked() && !on { self.jobs.start(Todo::Open, cx.run("net", "job_open", json!({ "name": name }))) }
            }
            menu::separator(ui);
            ask = menu::item(ui, Icon::Add, "New job...", "").clicked();
            menu::sub(ui, "Delete a job", |ui| for j in self.names.iter().filter(|j| j["name"] != list.job.as_str()) {
                let name = j["name"].as_str().unwrap_or("").to_string();
                if controls::named(menu::danger(ui, Icon::Delete, &name, ""), &format!("Delete {name}")).clicked() { self.ask = Some(Ask::danger("Delete the job", format!("Delete \"{name}\" with its device list and saved scans? This cannot be undone."), "Delete", Question::Delete(name))) }
            });
        });
        if ask { self.new_job(list, project) }
    }

    /// Nothing scanned yet: the networks of this computer, one click each.
    fn first(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List) {
        let c = colors();
        let r = ui.available_rect_before_wrap();
        let w = (r.width() - 40.0).min(520.0);
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt("first").max_rect(Rect::from_min_size(egui::pos2(r.center().x - w / 2.0, r.top() + (r.height() * 0.12).min(80.0)), vec2(w, r.height()))));
        let ui = &mut u;
        ui.label(RichText::new("Find everything on the network").font(egui::FontId::new(21.0, semibold())).color(c.strong));
        ui.label(RichText::new("Cameras, Control4 devices, switches, TVs, speakers and computers, in one list. It only asks who is there and changes nothing.").color(c.muted));
        ui.add_space(12.0);
        let mut start = None;
        let can = self.nets.all.iter().filter(|k| k.off.is_empty()).count();
        let mut choose = false;
        // The own ones and the first others; the rest is one click away.
        for n in self.nets.all.iter().filter(|k| k.off.is_empty()).take(5) {
            // What it says can be two lines long: the card is as high as that.
            let room = ui.available_width() - 56.0 - 66.0;
            let why = ui.painter().layout(n.why.clone(), small(), c.muted, room);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (why.size().y + 42.0).max(58.0)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Scan {}", n.range)));
            ui.painter().rect(r, CornerRadius::same(7), if resp.hovered() { c.hover } else { c.raised }, Stroke::new(1.0, if resp.hovered() { c.accent } else { c.line }), egui::StrokeKind::Inside);
            let icon = if n.name.starts_with("Wi-Fi") { Icon::Wifi } else if n.near { Icon::Network } else { Icon::Hub };
            icon.paint(ui.painter(), egui::pos2(r.left() + 28.0, r.center().y), 22.0, if n.virtual_net { c.faint } else { c.accent });
            let p = ui.painter().with_clip_rect(r.with_max_x(r.right() - 60.0));
            p.text(egui::pos2(r.left() + 56.0, r.top() + 19.0), egui::Align2::LEFT_CENTER, controls::shortened(ui, &format!("{}, {}", n.name, n.range), body_medium(), room), body_medium(), c.strong);
            p.galley(egui::pos2(r.left() + 56.0, r.top() + 31.0), why, c.muted);
            ui.painter().text(egui::pos2(r.right() - 16.0, r.center().y), egui::Align2::RIGHT_CENTER, "Scan", body_medium(), c.accent_hover);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { start = Some(n.range.clone()) }
        }
        if can > 0 { ui.add_space(4.0); ui.horizontal(|ui| {
            if can > 1 && controls::primary(ui, Icon::Search, &format!("Scan all {can} networks")).clicked() { start = Some(self.nets.whole()) }
            choose = controls::button(ui, Icon::Network, "Choose or add networks...").clicked();
        }); }
        if choose { self.nets.open = true }
        if self.nets.all.is_empty() && !self.nets.busy() { states::note(ui, Icon::Warning, "This computer is not on a network. Plug in a cable or join a Wi-Fi network, then come back here."); }
        if !list.job.is_empty() { ui.add_space(6.0); controls::hint(ui, &format!("The list is kept in the job \"{}\". Use one job for each house.", list.job)); }
        if start.is_some() { self.start(cx, start) }
    }

    /// The list and the open project are of two houses.
    fn other_job(&mut self, ui: &mut Ui, text: &str, list: &List, project: &mut Project) {
        controls::padded(ui, |ui| { states::note(ui, Icon::Warning, text); ui.horizontal(|ui| {
            if controls::primary(ui, Icon::Add, "New job for this house").clicked() { self.new_job(list, project) }
            if controls::button(ui, Icon::None, "It is the same house").clicked() { project.go_on() }
        }); });
    }
    fn filters(&mut self, ui: &mut Ui, list: &List, project: &Project) {
        let before = (self.show, self.kind.clone(), self.service);
        self.buttons(ui, list, project);
        // The details belong to a row in the list. One that only changed meanwhile stays open.
        if before != (self.show, self.kind.clone(), self.service) && let Some(d) = self.table.one().and_then(|id| list.get(id)) && !self.wants(d, project, &list.known) { self.table.selected.clear() }
    }
    fn buttons(&mut self, ui: &mut Ui, list: &List, project: &Project) {
        let n = |f: fn(&Device) -> bool| list.rows.iter().filter(|d| f(d)).count();
        let of = |s: Show| if project.ready() { list.rows.iter().filter(|d| fits(project, &list.known, d, s)).count() } else { 0 };
        let there = |s: Show| if list.known.ready { list.rows.iter().filter(|d| fits(project, &list.known, d, s)).count() } else { 0 };
        let counts = [(Show::All, "All", list.rows.len(), colors().accent), (Show::Lost, "Control4 lost it, but it answers here", of(Show::Lost), colors().warn), (Show::New, "New", n(|d| d.mark == "new"), colors().ok), (Show::Changed, "Changed", n(|d| d.mark == "changed"), colors().info), (Show::Gone, "Gone", n(|d| d.mark == "gone"), colors().warn), (Show::Unchecked, "Not checked", n(|d| d.mark == "unchecked"), colors().grey), (Show::Problems, "Address problems", n(|d| !d.problems.is_empty()), colors().danger), (Show::Moved, "Old address in the project", of(Show::Moved), colors().warn), (Show::NotIn, "Not in the project", of(Show::NotIn), colors().grey), (Show::InOvrc, "In OvrC", there(Show::InOvrc), colors().info), (Show::NotInOvrc, "Not in OvrC", there(Show::NotInOvrc), colors().grey)];
        
        let kinds = list.kinds();
        // The last one of its kind is gone: without its button nobody could take the filter away.
        if self.kind.as_ref().is_some_and(|k| !kinds.iter().any(|(x, _)| x == k)) { self.kind = None }
        let shows: Vec<_> = counts.into_iter().filter(|(s, _, k, _)| *s == Show::All || *k > 0 || self.show == *s).collect();
        let mut all: Vec<Chip> = shows.iter().map(|(s, name, count, ink)| Chip { icon: Icon::None, text: name.to_string(), count: *count, on: self.show == *s, ink: *ink, hint: String::new() }).collect();
        all.extend(kinds.iter().map(|(k, n)| Chip { icon: kind_icon(k), text: kind_name(k).into(), count: *n, on: self.kind.as_ref() == Some(k), ink: colors().accent, hint: String::new() }));
        controls::toolbar(ui, |ui| match chips(ui, &all, shows.len(), 0.0) {
            None => {}
            Some(i) if i < shows.len() => self.show = if all[i].on { Show::All } else { shows[i].0 },
            Some(i) => self.kind = if all[i].on { None } else { Some(kinds[i - shows.len()].0.clone()) },
        });
        // What answers on them: the same groups as in the column.
        let groups: Vec<(&'static str, usize)> = services::GROUPS.iter().map(|g| (g.0, list.rows.iter().filter(|d| has(d, g.0)).count())).filter(|g| g.1 > 0).collect();
        if self.service.is_some_and(|s| !groups.iter().any(|g| g.0 == s)) { self.service = None }
        if groups.is_empty() { return }
        let all: Vec<Chip> = groups.iter().map(|(g, n)| Chip { icon: Icon::None, text: if *g == "web" { "A web page" } else { services::group_short(g) }.into(), count: *n, on: self.service == Some(*g), ink: colors().info, hint: String::new() }).collect();
        controls::toolbar(ui, |ui| {
            controls::hint(ui, "Has");
            if let Some(i) = chips(ui, &all, usize::MAX, 0.0) { self.service = if all[i].on { None } else { Some(groups[i].0) } }
        });
    }
    fn wants(&self, d: &Device, project: &Project, known: &Known) -> bool {
        self.kind.as_ref().is_none_or(|k| *k == d.kind) && self.service.is_none_or(|g| has(d, g)) && match self.show { Show::All => true, Show::New => d.mark == "new", Show::Changed => d.mark == "changed", Show::Gone => d.mark == "gone", Show::Unchecked => d.mark == "unchecked", Show::Problems => !d.problems.is_empty(), s => fits(project, known, d, s) }
    }

    fn table(&mut self, ui: &mut Ui, cx: &mut Cx, list: &mut List, project: &mut Project, go: &mut Option<Go>) {
        let c = colors();
        let (rows, known) = (&list.rows, &list.known);
        let ok: Vec<usize> = (0..rows.len()).filter(|i| self.wants(&rows[*i], project, known)).collect();
        let port = asked_port(&self.rows.find);
        let ok: Vec<usize> = ok.into_iter().filter(|i| port.is_none_or(|p| rows[*i].ports.contains_key(&p))).collect();
        let typed = port.map(|_| std::mem::take(&mut self.rows.find));
        // With the project of another house there is nothing to compare.
        let cols = columns(ui.available_width(), project.open() && !matches!(project.state, State::OtherJob { .. }), known.ready);
        self.rows.arrange(&mut self.table, &cols, ok, FACTS, |i, k| says(&rows[i], k, project, known));
        if let Some(t) = typed { self.rows.find = t }
        // Without its row, the details would be of nobody that is on the screen.
        if self.table.one().is_some_and(|id| rows.iter().position(|d| d.id == id).is_some_and(|i| self.wants(&rows[i], project, known) && !self.rows.order.contains(&i))) { self.table.selected.clear() }
        let (at, lit) = (&self.rows.order, &self.rows.lit);
        let dim = |d: &Device| matches!(d.mark.as_str(), "gone" | "unchecked");
        // The same place for egui with and without the details: a right click opens both, and the
        // menu belongs to its row.
        let r = ui.available_rect_before_wrap();
        let mut ui = ui.new_child(egui::UiBuilder::new().scope_id(egui::Id::unique("net.devices")).max_rect(r));
        let ui = &mut ui;
        let out = self.table.view(&cols, at.len(), |r| rows[at[r]].id)
            .icon(|r| { let d = &rows[at[r]]; (kind_icon(&d.kind), Some(if dim(d) { c.faint } else { kind_icon(&d.kind).hue() })) })
            .tone(|r| dim(&rows[at[r]]).then_some(c.muted))
            .text(|r, k| says(&rows[at[r]], cols[k].key, project, known))
            .cell(|ui, r, k| {
                let d = &rows[at[r]];
                let me = d.is_me();
                // A selected row has its own background, and one ink for everything on it.
                let ink = |usual: egui::Color32| if lit.contains(&d.id) { c.select_text } else { usual };
                if cols[k].key == "in" {
                    let (icon, tint, text) = match project.mark(d.id) { Mark::In(l) if project.lost(l) => (Icon::Offline, c.warn, c.text), Mark::In(_) => (Icon::Ok, c.ok, c.text), Mark::Moved(_) => (Icon::Warning, c.warn, c.text), Mark::Took(_) => (Icon::Error, c.danger, c.text), Mark::Perhaps(_) => (Icon::Help, c.info, c.muted), _ => return false };
                    ui.spacing_mut().item_spacing.x = 6.0;
                    icon.show_with(ui, 14.0, ink(tint));
                    // Without its room when there is not enough space for both: the name says more.
                    let all = place(d, project);
                    let wide = |t: &str| ui.painter().layout_no_wrap(t.into(), kit::theme::body(), c.text).size().x > ui.available_width();
                    let short = match project.mark(d.id) { Mark::In(l) | Mark::Moved(l) if wide(&all) => l.short(), Mark::Perhaps(l) if wide(&all) => &format!("Perhaps {}", l.short()), _ => &all };
                    let r = ui.add(egui::Label::new(RichText::new(short).color(ink(text))).truncate());
                    let why = match project.mark(d.id) { Mark::In(l) | Mark::Moved(l) => project.apart(l), _ => None };
                    match why { Some(w) => { r.on_hover_text(format!("{all}\n{w}")); } None => if short != all { r.on_hover_text(&all); } }
                    return true;
                }
                if cols[k].key == "services" {
                    // As many as there is room for, and how many more. Half a word says little.
                    let all = services::short(&d.answers);
                    let short = |n: usize| if n == all.len() { all.join(", ") } else { format!("{} +{}", all[..n].join(", "), all.len() - n) };
                    let wide = |n: usize| ui.painter().layout_no_wrap(short(n), kit::theme::body(), c.text).size().x;
                    let n = (0..=all.len()).rev().find(|n| wide(*n) <= ui.available_width()).unwrap_or(0);
                    let r = ui.label(RichText::new(short(n)).color(ink(if dim(d) { c.muted } else { c.text })));
                    if !d.answers.is_empty() { r.on_hover_text(services::long(&d.answers)); }
                    return true;
                }
                if cols[k].key == "ms" {
                    let Some(ms) = d.ms else { return true };
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(millis(ms)).color(ink(if dim(d) { c.muted } else { c.text }))));
                    return true;
                }
                if k == 0 && (page(d).is_some() || !d.mark.is_empty() || !d.problems.is_empty() || d.lock || me) {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let mark = match d.mark.as_str() { "new" => Some(("New", c.ok)), "changed" => Some(("Changed", c.info)), "gone" => Some(("No answer", c.warn)), "unchecked" => Some(("Not checked", c.grey)), _ if me => Some(("This computer", c.grey)), _ => None };
                    let wide = |t: &str| ui.painter().layout_no_wrap(t.into(), egui::FontId::new(sizes().small, kit::theme::medium()), c.text).size().x;
                    let room = ui.available_width() - mark.map_or(0.0, |(t, _)| wide(t) + 22.0) - if d.problems.is_empty() { 0.0 } else { 24.0 } - if d.lock { 24.0 } else { 0.0 } - if page(d).is_some() { 26.0 } else { 0.0 };
                    let name = says(d, "name", project, known);
                    ui.scope(|ui| { ui.set_max_width(room.max(20.0)); ui.add(egui::Label::new(RichText::new(name).color(ink(if dim(d) { c.muted } else { c.text }))).truncate()) });
                    if !d.problems.is_empty() { Icon::Warning.show_with(ui, 14.0, ink(c.danger)); }
                    if let Some((t, tint)) = mark { controls::badge(ui, t, ink(tint)); }
                    if d.lock { Icon::Lock.show_with(ui, 13.0, ink(c.faint)); }
                    // Always at the same place, at the end of the name, and so in a window of any width.
                    if let Some(url) = page(d) { ui.with_layout(Layout::right_to_left(Align::Center), |ui| web_button(ui, &d.label(), url, ink(c.muted))); }
                    return true;
                }
                false
            })
            .empty(if list.status.running { "Looking..." } else { "Nothing here" })
            .show(ui);
        self.rows.after(&self.table, &out);
        let mut act = None;
        let ours = crate::device::ours(cx);
        out.menu(|ui, id| if let Some(d) = list.get(id) { act = crate::device::menu(ui, d, project, &ours).map(|a| (id, a)) });
        if let Some(id) = out.activated && let Some(d) = list.get(id) { act = Some((id, if crate::cameras::is_camera(d) { crate::device::Act::Camera } else { crate::device::Act::Web })) }
        if let Some((id, a)) = act && let Some(d) = list.get(id).cloned() { self.detail.act(a, &d, cx, project, go) }
    }

    // ---------------------------------------------------------------- dialogs

    fn compare(&mut self, cx: &mut Cx) {
        if let Some(Open::History { scans, older, newer, result }) = &mut self.open && scans.len() > 1 {
            *result = None;
            self.jobs.start(Todo::Compare, cx.run("net", "scan_compare", json!({ "older": scans[*older]["at"], "newer": scans[*newer]["at"] })));
        }
    }
    fn dialogs(&mut self, cx: &mut Cx, list: &List) {
        let Some(open) = &mut self.open else { return };
        let stay;
        let (mut again, mut set) = (false, None);
        match open {
            Open::History { scans, older, newer, result } => {
                stay = dialog::show(cx.ctx, "Compare scans", 620.0, |ui| {
                    if scans.len() < 2 { ui.label("Every finished scan of this job is saved. After the second one you can compare them here."); return }
                    let name = |s: &Value| format!("{}, {}, {} devices, {}", ago(s["at"].as_i64().unwrap_or(0)), mode_name(s["mode"].as_str().unwrap_or("")), s["devices"], s["ranges"].as_str().unwrap_or(""));
                    let names: Vec<String> = scans.iter().map(name).collect();
                    let all: Vec<(usize, &str)> = names.iter().enumerate().map(|(i, s)| (i, s.as_str())).collect();
                    controls::row(ui, "Before", |ui| again |= controls::choice(ui, "older", older, &all, 0.0));
                    controls::row(ui, "After", |ui| again |= controls::choice(ui, "newer", newer, &all, 0.0));
                    ui.add_space(6.0);
                    let Some(r) = result else { ui.horizontal(|ui| states::busy(ui)); return };
                    let line = |ui: &mut Ui, d: &Value, more: &str| { let s = |k: &str| d[k].as_str().unwrap_or(""); ui.horizontal(|ui| { kind_icon(s("kind")).show(ui); ui.label(if s("name").is_empty() { s("ip") } else { s("name") }); controls::hint(ui, &format!("{}  {}", s("ip"), s("maker"))); });
                        // Long, so on lines of its own: beside the name it would push the window wider.
                        if !more.is_empty() { ui.horizontal(|ui| { ui.add_space(24.0); ui.add(egui::Label::new(RichText::new(more).font(small()).color(colors().muted)).wrap()); }); } };
                    let mut none = true;
                    for (key, title) in [("added", "New"), ("gone", "Did not answer any more"), ("not_asked", "Not part of the later scan, so not known")] {
                        let Some(v) = r[key].as_array().filter(|v| !v.is_empty()) else { continue };
                        none = false;
                        controls::heading(ui, &format!("{title} ({})", v.len()));
                        for d in v { line(ui, d, "") }
                    }
                    if let Some(v) = r["changed"].as_array().filter(|v| !v.is_empty()) {
                        none = false;
                        controls::heading(ui, &format!("Changed ({})", v.len()));
                        for d in v { line(ui, &d["device"], &d["changes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(". ")) }
                    }
                    if none { states::note(ui, Icon::Ok, "Nothing is different between these two scans."); }
                }, |ui| { controls::hint(ui, &match scans.len() { 1 => "1 scan of this job is saved".to_string(), n => format!("{n} scans of this job are saved") }); });
            }
            Open::Compare { text, result } => {
                let text = std::cell::RefCell::new(text);
                stay = dialog::show(cx.ctx, "Compare with a list of addresses", 700.0, |ui| {
                    controls::hint(ui, "Paste any list: from Excel, a CSV file or notes. Each line needs an IP address; a name and a MAC address help.");
                    // With an answer below it the scroll bar comes, and takes its room at the right.
                    let w = ui.available_width() - if result.is_some() { 12.0 } else { 0.0 };
                    controls::named(ui.add(egui::TextEdit::multiline(&mut **text.borrow_mut()).hint_text("Kitchen TV, 192.168.1.20, 10:59:32:00:00:01").desired_rows(5).desired_width(w)), "Addresses to compare with");
                    ui.add_space(4.0);
                    let Some(r) = result else { return };
                    let count = |k: &str| r["count"][k].as_u64().unwrap_or(0);
                    ui.horizontal(|ui| for (k, t, ink) in [("same", "as listed", colors().ok), ("moved", "at another address", colors().info), ("other", "taken by another device", colors().danger), ("missing", "no answer", colors().warn), ("unknown", "not known", colors().grey)] { if count(k) > 0 { controls::badge(ui, &format!("{} {t}", count(k)), ink); } });
                    ui.add_space(4.0);
                    for l in r["lines"].as_array().into_iter().flatten() {
                        let s = |k: &str| l[k].as_str().unwrap_or("");
                        let (icon, ink) = match s("result") { "same" => (Icon::Ok, colors().ok), "moved" => (Icon::Command, colors().info), "other" => (Icon::Error, colors().danger), "missing" => (Icon::Offline, colors().warn), _ => (Icon::Help, colors().grey) };
                        ui.horizontal(|ui| { icon.show_with(ui, sizes().icon, ink); cell(ui, 190.0, if s("name").is_empty() { "No name" } else { s("name") }); cell(ui, 110.0, s("address")); controls::hint(ui, s("why")); });
                    }
                    let extra: Vec<&Device> = r["extra"].as_array().into_iter().flatten().filter_map(|i| list.get(i.as_i64()?)).collect();
                    if !extra.is_empty() { controls::heading(ui, &format!("Found, but not on the list ({})", extra.len())); for d in extra { ui.horizontal(|ui| { kind_icon(&d.kind).show(ui); ui.label(d.label()); controls::hint(ui, &format!("{}  {}", d.ip, d.maker)); }); } }
                }, |ui| {
                    if controls::button_with(ui, Icon::Compare, "Compare", controls::Tone::Primary, !text.borrow().trim().is_empty(), "Paste a list first").clicked() { set = Some(text.borrow().to_string()) }
                    if list.compare_with.0 > 0 { controls::hint(ui, &format!("Kept for this job: {} addresses", list.compare_with.0)); }
                });
            }
        }
        if !stay { self.open = None }
        if again { self.compare(cx) }
        if let Some(t) = set { self.jobs.start(Todo::SetList, cx.run("net", "list_set", json!({ "text": t }))) }
    }
}

/// A text in a list without a table: from the left, in a place of this width.
fn cell(ui: &mut Ui, w: f32, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center))).add(egui::Label::new(text).truncate());
}
fn mode_name(m: &str) -> &'static str { match m { "ping" => "ping only", "deep" => "deep", _ => "normal" } }
/// The rows for a filter that asks the project.
fn fits(p: &Project, known: &Known, d: &Device, s: Show) -> bool {
    match (p.mark(d.id), s) { (_, Show::InOvrc) => known.of(&d.mac).is_some(), (_, Show::NotInOvrc) => !d.is_me() && !d.mac.is_empty() && d.mark != "gone" && known.of(&d.mac).is_none(), (Mark::In(l) | Mark::Moved(l), Show::Lost) => p.lost(l), (Mark::Moved(_), Show::Moved) => true, (Mark::Not | Mark::Took(_) | Mark::Perhaps(_), Show::NotIn) => !d.is_me() && d.mark != "gone", _ => false }
}
/// Its web page, when one was found.
pub fn page(d: &Device) -> Option<&str> { Some(d.web.as_str()).filter(|w| !w.is_empty()).or_else(|| d.answers.iter().find(|s| s.open == services::Open::Web && !s.url.is_empty()).map(|s| s.url.as_str())) }
/// Something of this group answers on it.
fn has(d: &Device, group: &str) -> bool { if group == "web" { page(d).is_some() } else { d.answers.iter().any(|s| s.group == group) } }
/// Opens the web page of a device, in its row. The keyboard gets there, too.
fn web_button(ui: &mut Ui, name: &str, url: &str, ink: Color32) {
    let c = colors();
    let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0_f32.min(ui.available_height())), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open the web page of {name}")));
    if resp.hovered() { ui.painter().rect_filled(r, CornerRadius::same(4), c.press); }
    if resp.has_focus() { ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.5, c.focus), egui::StrokeKind::Inside); }
    Icon::Jump.paint(ui.painter(), r.center(), 14.0, if resp.hovered() || resp.has_focus() { c.accent_hover } else { ink });
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(url).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(url)) }
}
/// A small button that filters: text, a count, on or off.
pub fn chip(ui: &mut Ui, icon: Icon, text: &str, count: usize, on: bool, ink: Color32) -> egui::Response {
    let c = colors();
    let g = ui.painter().layout_no_wrap(text.into(), small(), if on { c.strong } else { c.text });
    let n = ui.painter().layout_no_wrap(if count == 0 { String::new() } else { count.to_string() }, small(), if on { c.strong } else { c.muted });
    let pre = if icon == Icon::None { 0.0 } else { 17.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(pre + g.size().x + n.size().x + if count == 0 { 18.0 } else { 24.0 }, 23.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    ui.painter().rect(r, CornerRadius::same(11), if on { ink.gamma_multiply(0.25) } else if resp.hovered() { c.hover } else { c.raised }, Stroke::new(1.0, if on { ink } else { c.line }), egui::StrokeKind::Inside);
    if pre > 0.0 { icon.paint(ui.painter(), egui::pos2(r.left() + 15.0, r.center().y), 13.0, if on { c.strong } else { icon.hue() }); }
    ui.painter().galley(egui::pos2(r.left() + 9.0 + pre, r.center().y - g.size().y / 2.0), g.clone(), c.text);
    ui.painter().galley(egui::pos2(r.left() + 15.0 + pre + g.size().x, r.center().y - n.size().y / 2.0), n, c.text);
    resp
}

/// One line about something that was not looked at. What is not known must not look like "none".
pub fn unsure(ui: &mut Ui, text: &str) { line(ui, Some((Icon::Help, colors().warn)), text) }

/// How the scan is doing, or when it was; every source with what it found.
fn footer(ui: &mut Ui, r: Rect, list: &List) {
    let c = colors();
    let s = &list.status;
    ui.painter().rect_filled(r, CornerRadius::ZERO, c.raised);
    ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, c.line));
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt("scan foot").max_rect(r.shrink2(vec2(12.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
    let ui = &mut u;
    ui.spacing_mut().item_spacing.x = 7.0;
    if s.running {
        let part = if s.total == 0 { 0.0 } else { s.done as f32 / s.total as f32 };
        let (b, _) = ui.allocate_exact_size(vec2(120.0, 6.0), Sense::hover());
        ui.painter().rect_filled(b, CornerRadius::same(3), c.press);
        ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(b.width() * part, b.height())), CornerRadius::same(3), c.accent);
        ui.label(RichText::new(if s.done < s.total { format!("{} of {} addresses", s.done, s.total) } else { "Looking closer".into() }).font(small()).color(c.text));
    } else if s.ended > 0 || list.scanned > 0 {
        let took = if s.ended > s.started && s.started > 0 { format!(" in {} s", (s.ended - s.started + 500) / 1000) } else { String::new() };
        ui.label(RichText::new(format!("{} {}{took}{}", if s.stopped { "Stopped" } else { "Scanned" }, ago(if s.ended > 0 { s.ended } else { list.scanned }), if s.stopped { ", so what is missing is not known" } else { "" })).font(small()).color(c.text));
    } else { controls::hint(ui, "Not scanned yet"); }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        for x in s.sources.iter().rev().filter(|x| x.state != "off" || !x.note.is_empty()) {
            let (ink, icon) = match x.state.as_str() { "failed" => (c.warn, Icon::Warning), "running" => (c.accent_hover, Icon::None), _ if !x.note.is_empty() => (c.muted, Icon::Info), _ => (c.muted, Icon::None) };
            let g = ui.painter().layout_no_wrap(format!("{} {}", x.label.split(" (").next().unwrap_or(""), if x.state == "failed" { "?".into() } else { x.found.to_string() }), small(), ink);
            let pre = if icon == Icon::None { 0.0 } else { 15.0 };
            if ui.available_width() < g.size().x + pre + 10.0 { break }
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + pre, 18.0), Sense::hover());
            if pre > 0.0 { icon.paint(ui.painter(), egui::pos2(r.left() + 6.0, r.center().y), 12.0, ink) }
            ui.painter().galley(egui::pos2(r.left() + pre, r.center().y - g.size().y / 2.0), g, ink);
            resp.on_hover_text(if x.note.is_empty() { format!("{}: {} devices", x.label, x.found) } else { format!("{}: {}", x.label, x.note) });
        }
    });
}

/// The choices for the kind of a device.
pub fn kind_choices() -> Vec<(String, &'static str)> { std::iter::once((String::new(), "Kind: automatic")).chain(KINDS.iter().map(|k| (k.to_string(), kind_name(k)))).collect() }
