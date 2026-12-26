//! The Control4 page: the controllers and whether they can be reached, the addresses of the open
//! project against what is really there, and what devices announce.
use crate::list::{Device, List, ago, clock, kind_icon, maker_model};
use crate::project::{Line, Project, State, now};
use crate::room::{self, Chip, chips, scaled};
use crate::rows::{Rows, renew};
use crate::{Go, Page};
use kit::About;
use area::{Cx, Jobs, Msg, Value, json};
use egui::{Align, FontId, Layout, Rect, RichText, Ui, vec2};
use kit::theme::{body, body_medium, mono, semibold, small};
use kit::{Column, Icon, Size, Table, colors, controls, menu, pane, scroll, sizes, split, states, tabs};
use serde::Deserialize;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tab { #[default] Controllers, Addresses, Said }
enum Todo { Check(String), Said, Connect }
/// The filter for what the controller lost and this computer finds.
const LOST: &str = "lost";
const CONTROLLERS: About = About { icon: Icon::Controller, title: "Controllers", what: "Every Control4 controller on this network, whether it can be reached, and one click to connect to it.", when: "When this program or Composer does not get through to a controller.", example: "Type 192.168.1.10 and press Check. It shows which port answers and which one does not.", get: "Each port with what it is needed for. For the logs, services and restart of a controller, open Tools > System Diagnostics." };
const ADDRESSES: About = About { icon: Icon::Compare, title: "Project addresses", what: "Every network device of the open project: what Control4 says about it, and what this computer finds.", when: "When a device shows offline, or after a router or a device was replaced.", example: "A camera got a new address. It stands here with the old and the new one, and one click updates the project.", get: "One list with what to do about each. Changes can be undone." };
const SAID_ABOUT: About = About { icon: Icon::Announcement, title: "Announcements", what: "What devices call out on the network by themselves. Composer calls this the SDDP Trace.", when: "When you want to know which of several equal devices is which: press its identify button and it shows up here.", example: "Hold the identify button of a keypad or amplifier. Its line says \"Button pressed\".", get: "Name, address, model and the driver that the device asks for." };

#[derive(Default, Deserialize)]
#[serde(default)]
struct Said { id: u64, at: i64, times: u64, how: String, what: String, ip: String, name: String, maker: String, model: String, driver: String, kind: String, text: String }
#[derive(Default, Deserialize)]
#[serde(default)]
struct Heard { on: bool, since: i64, notes: Vec<String>, said: Vec<Said> }

#[derive(Default)]
pub struct Control4 {
    pub tab: Tab,
    jobs: Jobs<Todo>,
    /// The address that was typed, and every check by address.
    host: String,
    checks: HashMap<String, Result<Value, String>>,
    lines: Table,
    lines_cols: Vec<&'static str>,
    /// Only the lines with this result.
    only: Option<&'static str>,
    heard: Option<Heard>,
    error: Option<String>,
    read: Option<Instant>,
    fresh: bool,
    search: bool,
    stop: bool,
    how: String,
    table: Table,
    order: Rows,
    /// The controller whose answer just came.
    bring: Option<String>,
}

const LINES: &[&[Column]] = {
    const NAME: Column = Column::new("name", "Device in the project", 230.0).grow();
    const ADDRESS: Column = Column::new("address", "Address in the project", 160.0);
    const NOW: Column = Column::new("now", "This computer finds", 230.0).grow();
    const SAYS: Column = Column::new("says", "Control4 says", 112.0);
    &[&[NAME, ADDRESS, SAYS, NOW, Column::new("found", "What is there", 190.0).grow()], &[NAME, ADDRESS, SAYS, NOW], &[NAME, SAYS, NOW], &[NAME, NOW]]
};
const SAID: &[Column] = &[Column::new("at", "Time", 124.0), Column::new("what", "What", 116.0), Column::new("name", "Name", 170.0).grow(), Column::new("ip", "Address", 112.0), Column::new("kind", "Type", 150.0).grow(), Column::new("model", "Maker and model", 150.0).grow(), Column::new("driver", "Driver", 150.0).grow(), Column::new("times", "Times", 56.0).right(), Column::new("how", "By", 78.0)];
/// Beside the details, and in a small window.
const SAID_SMALL: &[Column] = &[Column::new("at", "Time", 124.0), Column::new("what", "What", 116.0), Column::new("name", "Name", 150.0).grow(), Column::new("ip", "Address", 112.0), Column::new("kind", "Type", 130.0).grow()];
const SAID_LESS: &[Column] = &[Column::new("at", "Time", 124.0), Column::new("what", "What", 112.0), Column::new("name", "Name", 130.0).grow(), Column::new("ip", "Address", 112.0)];
const SAID_LEAST: &[Column] = &[Column::new("at", "Time", 124.0), Column::new("what", "What", 112.0), Column::new("name", "Name", 120.0).grow()];
/// Result, how it is called on the filter.
const RESULTS: &[(&str, &str)] = &[("moved", "At another address"), ("other", "Another device there"), ("missing", "No answer"), ("none", "No address yet"), ("unknown", "Not known"), ("same", "As in the project")];

fn result_icon(r: &str) -> (Icon, egui::Color32) {
    let c = colors();
    match r { "same" => (Icon::Ok, c.ok), "moved" => (Icon::Warning, c.warn), "other" => (Icon::Error, c.danger), "missing" => (Icon::Offline, c.warn), "none" => (Icon::Bind, c.muted), _ => (Icon::Help, c.muted) }
}

impl Control4 {
    pub fn heard(&mut self) { self.fresh = true }
    pub fn other_house(&mut self) { (self.checks, self.host, self.jobs) = Default::default() }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, project: &mut Project, go: &mut Option<Go>) {
        for (todo, r) in self.jobs.done() { match (todo, r) {
            (Todo::Check(ip), r) => { self.checks.insert(ip.clone(), r.map_err(|e| e.message)); self.bring = Some(ip) }
            (Todo::Connect, Ok(_)) => {}
            (Todo::Connect, Err(e)) => cx.error(&e),
            (Todo::Said, Ok(v)) => { self.heard = serde_json::from_value(v).ok(); self.error = None }
            (Todo::Said, Err(e)) => self.error = Some(e.message),
        } }
        let bad = project.lines.iter().filter(|l| matches!(l.result.as_str(), "moved" | "other")).count();
        let addresses = if bad > 0 { format!("Project addresses ({bad})") } else { "Project addresses".into() };
        tabs(ui, "net.control4", &mut self.tab, &[(Tab::Controllers, "Controllers"), (Tab::Addresses, &addresses), (Tab::Said, "Announcements")]);
        match self.tab { Tab::Controllers => self.controllers(ui, cx, list, go), Tab::Addresses => self.addresses(ui, cx, list, project, go), Tab::Said => self.said(ui, cx, list, go) }
    }

    // ------------------------------------------------------------ controllers

    /// Another page wants to know whether a controller answers at this address.
    pub fn reach(&mut self, cx: &mut Cx, ip: &str) { (self.tab, self.host) = (Tab::Controllers, ip.into()); if !ip.is_empty() { self.check(cx, ip) } }
    /// Open this system. When another one is open, the program asks first whether that one can be left.
    fn connect(&mut self, cx: &mut Cx, ip: &str) {
        if cx.ops.is_connected() { cx.publish(Msg::Run("shell.connect".into())) } else { self.jobs.start(Todo::Connect, cx.run("shell", "connect", json!({ "host": ip }))) }
    }
    fn check(&mut self, cx: &mut Cx, ip: &str) { self.checks.remove(ip); self.jobs.start(Todo::Check(ip.into()), cx.run("net", "controller_check", json!({ "address": ip }))) }
    fn controllers(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        // Composer's Ctrl+Shift+S (System Manager) opens here, and the rest of what it holds lives on other pages.
        crate::words::line(ui, &CONTROLLERS);
        let status = cx.ops.status();
        let host = if cx.ops.is_connected() { status["host"].as_str().unwrap_or("").to_string() } else { String::new() };
        // First what was typed and the connected one, if the scan did not find them. Then all that it found.
        let found: Vec<(String, Option<Device>)> = list.rows.iter().filter(|d| d.kind == "controller").map(|d| (d.ip.clone(), Some(d.clone()))).collect();
        let more: std::collections::BTreeSet<&String> = self.checks.keys().chain((!host.is_empty()).then_some(&host)).filter(|ip| !found.iter().any(|a| a.0 == **ip)).collect();
        let all: Vec<(String, Option<Device>)> = more.into_iter().map(|ip| (ip.clone(), list.at(ip).cloned())).chain(found.iter().cloned()).collect();
        let bring = self.bring.take();
        const HELP: &str = "Asks only whether it is there. It does not sign in and changes nothing.";
        let (mut check, mut there, mut connect) = (None, true, None);
        let opening = self.jobs.running(|t| matches!(t, Todo::Connect)) || status["state"] == "connecting";
        controls::toolbar(ui, |ui| {
            let r = controls::field(ui, &mut self.host, "Address of a controller", 200.0);
            let ok = self.host.trim().parse::<std::net::Ipv4Addr>().is_ok();
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if controls::button_with(ui, Icon::Check, "Check", controls::Tone::Normal, ok, "Type an address like 192.168.1.10 first").clicked() || enter && ok { check = Some(self.host.trim().to_string()) }
            there = room::help(ui, HELP);
        });
        if !there { room::line(ui, None, HELP) }
        if all.is_empty() && check.is_none() {
            let text = if list.scanned > 0 { "The last scan found none on this network. Type its address above if it is on another one." } else { "Scan the network and every Control4 controller shows up here." };
            if crate::nothing(ui, Icon::Controller, "No controller was found yet", text, (Icon::Search, "Scan the network")) { *go = Some(Go::Scan) }
            return;
        }
        let first = all.iter().position(|a| !self.checks.contains_key(&a.0));
        scroll(ui, "controllers", |ui| controls::padded(ui, |ui| {
            for (i, (ip, d)) in all.iter().enumerate() {
                let busy = self.jobs.running(|t| matches!(t, Todo::Check(x) if x == ip));
                let top = ui.cursor().min;
                controls::card(ui, "", |ui| {
                    ui.horizontal(|ui| {
                        Icon::Controller.show_with(ui, 30.0, Icon::Controller.hue());
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(d.as_ref().map_or(format!("Controller at {ip}"), Device::label)).font(FontId::new(sizes().font + 1.0, semibold())).color(colors().strong));
                                if *ip == host { controls::badge(ui, "Connected now", colors().ok); }
                            });
                            let facts: Vec<String> = match d { Some(d) => [d.model.clone(), ip.clone(), if d.serial.is_empty() { d.mac.clone() } else { format!("serial {}", d.serial) }, if d.firmware.is_empty() { String::new() } else { format!("version {}", d.firmware) }].into_iter().filter(|s| !s.is_empty()).collect(), None => vec![ip.clone()] };
                            controls::hint(ui, &facts.join("   "));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let tone = if first == Some(i) { controls::Tone::Primary } else { controls::Tone::Normal };
                            if busy { controls::hint(ui, "Checking..."); states::busy(ui) }
                            else if controls::button_with(ui, Icon::Check, if self.checks.contains_key(ip) { "Check again" } else { "Can I reach it?" }, tone, true, "").clicked() { check = Some(ip.clone()) }
                            if *ip != host && cx.ops.has("shell") && controls::button_with(ui, Icon::Online, "Connect", controls::Tone::Normal, !opening, "It is connecting").on_hover_text(if cx.ops.is_connected() { "Another system is open. This opens the list of systems" } else { "Open this system" }).clicked() { connect = Some(ip.clone()) }
                            if let Some(d) = d && controls::icon_button(ui, Icon::List, "Show it in the device list").clicked() { *go = Some(Go::Device(d.id)) }
                            if *ip == host && controls::icon_button(ui, Icon::Cloud, "Show in OvrC").clicked() { *go = Some(Go::OvrcHouse) }
                        });
                    });
                    match self.checks.get(ip) { Some(Ok(v)) => { ui.add_space(6.0); steps(ui, v) } Some(Err(e)) => { ui.add_space(4.0); states::note(ui, Icon::Error, e) } None => {} }
                });
                // The answer that just came is not left below the edge.
                if bring.as_ref() == Some(ip) { ui.scroll_to_rect(Rect::from_min_max(top, egui::pos2(ui.min_rect().right(), ui.cursor().top())), None) }
                ui.add_space(8.0);
            }
            ui.add_space(6.0);
            controls::heading(ui, "Zigbee");
            ui.horizontal(|ui| { if controls::button(ui, Icon::Wifi, "Find a free channel").clicked() { *go = Some(Go::Page(Page::Wifi)) } controls::hint(ui, "Which Zigbee channel the Wi-Fi around here leaves free."); });
            if !host.is_empty() { ui.horizontal(|ui| { if controls::button(ui, Icon::Zigbee, "Zigbee of this project").clicked() { cx.publish(Msg::Show("tools")); cx.publish(Msg::Other { to: "tools", what: "open", data: json!("tools.zigbee") }) } controls::hint(ui, "How well each Zigbee device is connected."); }); }
        }));
        if let Some(ip) = check { self.check(cx, &ip) }
        if let Some(ip) = connect { self.connect(cx, &ip) }
    }

    // ------------------------------------------------------------ project addresses

    fn addresses(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, project: &mut Project, go: &mut Option<Go>) {
        if project.open() { crate::words::line(ui, &ADDRESSES) }
        match project.state.clone() {
            State::NoProject => { if crate::nothing(ui, Icon::Controller, "No project is open", "Connect to a system, and every address in its project is compared with what is really on the network.", (Icon::Online, "Connect to a system")) { cx.publish(Msg::Run("shell.connect".into())) } return }
            State::Reading => return states::loading(ui, "Comparing the project with the network..."),
            State::Failed(e) => { if states::error(ui, "The project could not be compared", &e) { cx.ops.refresh("connections"); project.again() } return }
            State::OtherJob { text, .. } => { controls::padded(ui, |ui| {
                states::note(ui, Icon::Warning, &text);
                ui.add_space(4.0);
                ui.horizontal(|ui| { if controls::primary(ui, Icon::Add, "New job for this house").clicked() { *go = Some(Go::NewJob) } if controls::button(ui, Icon::Folder, "Choose another job").clicked() { *go = Some(Go::Page(Page::Scan)) } if controls::button(ui, Icon::None, "It is the same house").clicked() { project.go_on() } });
            }); return }
            State::Ready => {}
        }
        if list.scanned == 0 && !list.status.running {
            if crate::nothing(ui, Icon::Search, "The network was not scanned yet", "So nothing is known about these addresses. Scan once, then every address of the project is checked here.", (Icon::Search, "Scan the network")) { *go = Some(Go::Scan) }
            return;
        }
        if project.lines.is_empty() { return states::empty(ui, Icon::Controller, "This project has no network devices", "Devices that get a network address show up here.") }
        let moved: Vec<Line> = project.moved().into_iter().cloned().collect();
        controls::toolbar(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let mut of = vec![None];
            let mut all = vec![Chip { icon: Icon::None, text: "All".into(), count: project.lines.len(), on: self.only.is_none(), ink: colors().accent, hint: String::new() }];
            for (r, name) in RESULTS {
                let count = project.lines.iter().filter(|l| l.result == *r).count();
                if count == 0 && self.only != Some(r) { continue }
                let (icon, ink) = result_icon(r);
                of.push(Some(*r));
                all.push(Chip { icon, text: name.to_string(), count, on: self.only == Some(r), ink, hint: String::new() });
            }
            let lost = project.lines.iter().filter(|l| project.lost(l)).count();
            if lost > 0 || self.only == Some(LOST) { of.insert(1, Some(LOST)); all.insert(1, Chip { icon: Icon::Offline, text: "Control4 lost it, but it answers here".into(), count: lost, on: self.only == Some(LOST), ink: colors().warn, hint: String::new() }) }
            if let Some(i) = chips(ui, &all, usize::MAX, if moved.len() > 1 { scaled(200.0) } else { 0.0 }) { self.only = if self.only == of[i] { None } else { of[i] } }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if moved.len() > 1 && controls::button_with(ui, Icon::Refresh, &format!("Update {} addresses...", moved.len()), controls::Tone::Primary, !project.looking(), "Working...").clicked() { project.ask_update(&moved) });
        });
        let shown: Vec<usize> = (0..project.lines.len()).filter(|i| self.only.is_none_or(|o| if o == LOST { project.lost(&project.lines[*i]) } else { project.lines[*i].result == o })).collect();
        let all = ui.available_rect_before_wrap();
        let pick = self.lines.one().and_then(|i| project.lines.get(i as usize)).cloned();
        let foot = Rect::from_min_max(egui::pos2(all.left(), all.bottom() - if pick.is_some() { sizes().control * 2.0 + if pick.as_ref().is_some_and(|l| project.apart(l).is_some()) { 42.0 } else { 20.0 } } else { 30.0 }), all.max);
        let mut top = ui.new_child(egui::UiBuilder::new().id_salt("addresses").max_rect(Rect::from_min_max(all.min, egui::pos2(all.right(), foot.top()))));
        ui.advance_cursor_after_rect(all);
        let lines = &project.lines;
        let what = |l: &Line| l.row.and_then(|id| list.get(id)).map_or(String::new(), |d| d.label());
        let cols = Rows::fit(all.width(), LINES);
        renew(&mut self.lines, &mut self.lines_cols, &cols);
        let out = self.lines.view(&cols, shown.len(), |r| shown[r] as i64)
            .icon(|r| { let (i, c) = result_icon(&lines[shown[r]].result); (i, Some(c)) })
            .text(|r, k| { let l = &lines[shown[r]]; match cols[k].key { "name" => l.name.as_str().into(), "address" => if l.address.is_empty() { if l.follows { "Finds it by name" } else { "" }.into() } else { l.address.as_str().into() }, "now" => now(l), "says" => match project.online(l) { Some(true) => "Online", Some(false) => "Offline", None => "Does not say" }.into(), _ => if l.row.is_none() && let Some(d) = l.maybe.iter().find_map(|id| list.get(*id)) { if d.label() == d.ip { format!("Perhaps {}", d.ip) } else { format!("Perhaps {}, {}", d.label(), d.ip) } } else { what(l) }.into() } })
            .single().empty("Nothing here").show(&mut top);
        let mut act: Option<(i64, Do)> = None;
        out.menu(|ui, i| if let Some(l) = lines.get(i as usize) { act = line_menu(ui, l, list).map(|a| (i, a)) });
        if let Some(i) = out.activated && let Some(l) = lines.get(i as usize) { act = Some((i, best(l, list))) }
        // What to do about the selected one.
        ui.painter().rect_filled(foot, 0, colors().raised);
        ui.painter().hline(foot.x_range(), foot.top() + 0.5, egui::Stroke::new(1.0, colors().line));
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt("line").max_rect(foot.shrink2(vec2(12.0, 6.0))).layout(Layout::top_down(Align::LEFT)));
        match &pick {
            None => { ui.new_child(egui::UiBuilder::new().max_rect(foot.shrink2(vec2(12.0, 0.0))).layout(Layout::left_to_right(Align::Center))).add(egui::Label::new(RichText::new(format!("Compared with the scan {}. Select a device to see what can be done.", ago(list.scanned))).font(kit::theme::small()).color(colors().muted)).truncate()); }
            Some(l) => {
                let i = self.lines.one().unwrap_or(0);
                u.horizontal(|ui| { let (icon, ink) = result_icon(&l.result); icon.show_with(ui, 15.0, ink); ui.label(RichText::new(&l.name).font(body_medium()).color(colors().strong)); controls::hint(ui, &if l.why.is_empty() { now(l).to_string() } else { format!("{}.", l.why.trim_end_matches('.')) }); });
                if let Some(t) = project.apart(l) { u.add(egui::Label::new(RichText::new(t).font(small()).color(colors().warn)).truncate()); }
                u.horizontal(|ui| {
                    let b = best(l, list);
                    if b != Do::Show { let (icon, text) = b.words(l, list); if controls::button_with(ui, icon, &text, controls::Tone::Primary, !project.looking(), "Working...").clicked() { act = Some((i, b)) } }
                    if l.result == "other" && controls::button(ui, Icon::Check, "It was replaced, this is right").clicked() { act = Some((i, Do::Accept)) }
                    // In a small window the two ways out are only pictures.
                    let way = |ui: &mut Ui, icon, text: &str| if all.width() < scaled(700.0) { controls::icon_button(ui, icon, text) } else { controls::button(ui, icon, text) };
                    if l.row.is_some() && way(ui, Icon::List, "Show in the device list").clicked() { act = Some((i, Do::Found)) }
                    if way(ui, Icon::Jump, "Show in Connections").clicked() { act = Some((i, Do::Show)) }
                    for d in [Do::Ping, Do::Web, Do::Terminal].into_iter().filter(|d| d.can(l, list)) { let (icon, text) = d.words(l, list); if controls::icon_button(ui, icon, &text).clicked() { act = Some((i, d)) } }
                });
            }
        }
        if let Some((i, a)) = act && let Some(l) = project.lines.get(i as usize).cloned() {
            match a {
                Do::Update => project.ask_update(&[l]),
                Do::Use(id) => if let Some(d) = list.get(id) { project.ask_use(cx, &l, d) },
                Do::Accept => project.accept(cx, &l),
                Do::Found => if let Some(id) = l.row { *go = Some(Go::Device(id)) },
                Do::Show => { cx.publish(Msg::Show("connections")); cx.publish(Msg::Other { to: "connections", what: "network", data: json!({ "id": l.device_id }) }) }
                Do::Ping => *go = Some(Go::Watch(address(&l).into())),
                Do::Web => if let Some(url) = l.row.and_then(|id| list.get(id)).and_then(crate::scan::page) { cx.ctx.open_url(egui::OpenUrl::new_tab(url)) },
                Do::Terminal => *go = Some(Go::Terminal { kind: "ssh", host: address(&l).into(), model: l.row.and_then(|id| list.get(id)).map(|d| d.model.clone()).unwrap_or_default(), port: None }),
            }
        }
    }

    // ------------------------------------------------------------ announcements

    fn said(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        crate::words::line(ui, &SAID_ABOUT);
        let on = self.heard.as_ref().is_some_and(|h| h.on);
        if !self.jobs.running(|t| matches!(t, Todo::Said)) && (self.search || self.stop || self.read.is_none_or(|t| t.elapsed() > Duration::from_millis(if self.fresh { 400 } else { 2000 }))) {
            // Looking at it starts it; "Stop" stops it until "Listen".
            let args = if self.stop { json!({ "on": false }) } else if self.search { json!({ "on": true, "search": true }) } else if self.heard.is_none() { json!({ "on": true }) } else { json!({}) };
            (self.search, self.stop, self.fresh, self.read) = (false, false, false, Some(Instant::now()));
            self.jobs.start(Todo::Said, cx.run("net", "announcements", args));
        }
        ui.ctx().request_repaint_after(Duration::from_millis(700));
        if let Some(e) = &self.error { if states::error(ui, "It cannot listen", e) { (self.heard, self.error, self.read) = (None, None, None) } return }
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut self.how, &[(String::new(), "All"), ("sddp".into(), "Control4"), ("ssdp".into(), "UPnP"), ("mdns".into(), "Bonjour")]);
            if controls::button_with(ui, Icon::Announcement, "Ask everyone to answer", controls::Tone::Primary, on, "Listen first").clicked() { self.search = true }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if on { if controls::button(ui, Icon::Pause, "Stop").clicked() { self.stop = true } } else if self.heard.is_some() && controls::button(ui, Icon::Play, "Listen").clicked() { (self.heard, self.read) = (None, None) }
                if let Some(h) = &self.heard { let since = format!("Listening since {}", clock(h.since)); let words = if h.on { [since.as_str(), "Listening", ""] } else { ["Not listening now", "", ""] }; controls::hint(ui, room::fits(ui, &words, small(), ui.available_width() - 8.0)); }
            });
        });
        let Some(h) = &self.heard else { return states::loading(ui, "Starting to listen...") };
        for n in &h.notes { crate::scan::unsure(ui, n) }
        // Somebody pressed the button on a device to see which one it is. The last one stays here with
        // its time: if the line went away, the table would jump under the mouse.
        if let Some(s) = h.said.iter().filter(|s| s.what == "identify").max_by_key(|s| s.at) {
            let who = [&s.name, &s.model, &s.kind].into_iter().find(|n| !n.is_empty()).cloned().unwrap_or_default();
            controls::padded(ui, |ui| states::note(ui, Icon::Target, &format!("The identify button was pressed at {} on {who} ({}).", clock(s.at), s.ip)));
        }
        let mut rows: Vec<&Said> = h.said.iter().filter(|s| self.how.is_empty() || s.how == self.how).collect();
        rows.sort_by_key(|s| std::cmp::Reverse((s.at, s.id)));
        let one = self.table.one().and_then(|id| h.said.iter().find(|s| s.id as i64 == id));
        let r = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(r);
        let mut body = ui.new_child(egui::UiBuilder::new().id_salt("said").max_rect(r));
        let (left, right) = if one.is_some() { let [a, b] = split::columns(&mut body, "net.said", [Size::Rest(340.0), Size::Fixed(360.0, 280.0)]); (a, Some(b)) } else { (r, None) };
        let mut close = false;
        if let (Some(right), Some(s)) = (right, one) {
            pane(&mut body, right, |ui| {
                controls::pane_title(ui, if s.name.is_empty() { &s.ip } else { &s.name }, |ui| close = controls::icon_button(ui, Icon::Close, "Close the details").clicked());
                scroll(ui, "said one", |ui| controls::padded(ui, |ui| {
                    ui.horizontal(|ui| { controls::hint(ui, what(&s.what)); controls::hint(ui, &ago(s.at)); });
                    if let Some(d) = list.at(&s.ip) && controls::button(ui, kind_icon(&d.kind), "Show in the device list").clicked() { *go = Some(Go::Device(d.id)) }
                    ui.add_space(4.0);
                    for (k, v) in [("Address", &s.ip), ("Type", &s.kind), ("Maker", &s.maker), ("Model", &s.model), ("Driver", &s.driver)] { if !v.is_empty() { controls::row(ui, k, |ui| controls::value(ui, v)); } }
                    if !s.text.is_empty() { ui.add_space(6.0); controls::heading(ui, "The message"); ui.add(egui::Label::new(RichText::new(&s.text).font(mono())).selectable(true).wrap()); }
                }));
            });
        }
        let c = colors();
        pane(&mut body, left, |ui| {
            let cols = Rows::fit(ui.available_width(), &[SAID, SAID_SMALL, SAID_LESS, SAID_LEAST]);
            let says = |s: &'_ Said, key: &str| -> String { match key { "at" => clock(s.at), "what" => what(&s.what).into(), "name" => if !s.name.is_empty() { s.name.clone() } else if s.what == "asks" { String::new() } else { list.at(&s.ip).map(|d| d.label()).filter(|l| *l != s.ip).unwrap_or_default() }, "kind" => kind(&s.kind).into(), "ip" => s.ip.clone(), "model" => if s.maker.is_empty() && s.model.is_empty() { String::new() } else { maker_model(&s.maker, &s.model) }, "driver" => s.driver.clone(), "times" => s.times.to_string(), _ => way(&s.how).into() } };
            self.order.arrange(&mut self.table, &cols, (0..rows.len()).collect(), &[], |i, k| says(rows[i], k).into());
            let rows: Vec<&Said> = self.order.order.iter().map(|i| rows[*i]).collect();
            let out = self.table.view(&cols, rows.len(), |r| rows[r].id as i64)
                .icon(|r| match rows[r].what.as_str() { "identify" => (Icon::Target, Some(c.accent)), "leaving" => (Icon::Offline, Some(c.warn)), "asks" => (Icon::Search, Some(c.faint)), _ => (Icon::Announcement, Some(c.muted)) })
                .tone(|r| match rows[r].what.as_str() { "identify" => Some(c.accent_hover), "asks" => Some(c.muted), _ => None })
                .text(|r, k| says(rows[r], cols[k].key).into())
                .single().empty(if h.on { "Nothing said anything yet. Most devices speak up every few minutes." } else { "Nothing was heard" }).show(ui);
            self.order.after(&self.table, &out);
        });
        if close { self.table.selected.clear() }
    }
}

fn what(w: &str) -> &'static str { match w { "identify" => "Button pressed", "here" => "Is there", "answer" => "Answers", "leaving" => "Goes away", _ => "Looks for" } }
/// "urn:schemas-upnp-org:device:MediaRenderer:1" is a "MediaRenderer", "_airplay._tcp" is "airplay".
fn kind(k: &str) -> String {
    let short = |t: &str| {
        let t = t.trim();
        if let Some(d) = t.split_once(":device:").or_else(|| t.split_once(":service:")).map(|x| x.1) { return d.split(':').next().unwrap_or(d).to_string() }
        let t = t.trim_start_matches('_').trim_end_matches("._tcp").trim_end_matches("._udp");
        match t { "ssdp:all" => "everything".into(), "upnp:rootdevice" => "any device".into(), t if t.starts_with("uuid:") => "one device".into(), t => t.to_string() }
    };
    k.split(',').map(short).collect::<Vec<_>>().join(", ")
}
fn way(h: &str) -> &'static str { match h { "sddp" => "Control4", "ssdp" => "UPnP", _ => "Bonjour" } }

/// What can be done about an address of the project.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Do { Update, Use(i64), Accept, Found, Show, Ping, Web, Terminal }
/// Where it is now, or where the project looks for it.
fn address(l: &Line) -> &str { l.now.as_deref().unwrap_or(&l.address) }
impl Do {
    fn can(self, l: &Line, list: &List) -> bool { match self { Do::Ping | Do::Terminal => !address(l).is_empty(), Do::Web => l.row.and_then(|id| list.get(id)).and_then(crate::scan::page).is_some(), _ => true } }
    fn words(self, l: &Line, list: &List) -> (Icon, String) {
        match self {
            Do::Update => (Icon::Refresh, format!("Update to {}...", l.now.as_deref().unwrap_or(""))),
            Do::Use(id) => (Icon::Bind, list.get(id).map_or("Use it".into(), |d| if d.label() == d.ip { format!("Use {}", d.ip) } else { format!("Use {}, {}", d.label(), d.ip) })),
            Do::Accept => (Icon::Check, "It was replaced, this is right".into()),
            Do::Found => (Icon::List, "Show in the device list".into()),
            Do::Show => (Icon::Bind, "Show in Connections".into()),
            Do::Ping => (Icon::Sensor, "Watch it with ping".into()),
            Do::Web => (Icon::Jump, "Open its web page".into()),
            Do::Terminal => (Icon::Serial, "Terminal (SSH)".into()),
        }
    }
}
/// The one thing that helps most.
fn best(l: &Line, list: &List) -> Do {
    if l.result == "moved" && l.now.is_some() { return Do::Update }
    match l.maybe.iter().find(|id| list.get(**id).is_some()) { Some(id) => Do::Use(*id), None => Do::Show }
}
fn line_menu(ui: &mut Ui, l: &Line, list: &List) -> Option<Do> {
    let mut a = None;
    let mut item = |ui: &mut Ui, d: Do| { let (icon, text) = d.words(l, list); if menu::item(ui, icon, &text, "").clicked() { a = Some(d) } };
    if l.result == "moved" { item(ui, Do::Update) }
    for id in l.maybe.iter().filter(|id| list.get(**id).is_some()) { item(ui, Do::Use(*id)) }
    if l.result == "other" { item(ui, Do::Accept) }
    if l.row.is_some() { item(ui, Do::Found) }
    item(ui, Do::Show);
    for d in [Do::Ping, Do::Web, Do::Terminal].into_iter().filter(|d| d.can(l, list)) { item(ui, d) }
    a
}

/// The answer of a check: one sentence, then every step of it.
pub fn steps(ui: &mut Ui, v: &Value) {
    let c = colors();
    let there = v["steps"].as_array().is_some_and(|s| s.iter().any(|s| s["ok"] == true));
    let ports = v["steps"].as_array().is_some_and(|s| s.iter().any(|s| s["port"].is_u64()));
    states::note(ui, if v["good"] == true { Icon::Ok } else if there { Icon::Warning } else { Icon::Error }, v["text"].as_str().unwrap_or(""));
    ui.add_space(4.0);
    for s in v["steps"].as_array().into_iter().flatten() {
        let t = |k: &str| s[k].as_str().unwrap_or("");
        ui.horizontal(|ui| {
            // No answer is not "closed".
            let (icon, ink) = match s["ok"].as_bool() { Some(true) => (Icon::Ok, c.ok), Some(false) => (Icon::Error, c.danger), None if s["info"] == true => (Icon::Info, c.muted), None => (Icon::Help, c.warn) };
            icon.show_with(ui, 14.0, ink);
            let cell = |ui: &mut Ui, w: f32, t: RichText| { ui.allocate_ui_with_layout(vec2(w, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(w); ui.label(t) }); };
            cell(ui, scaled(112.0), RichText::new(t("what")).font(body_medium()));
            if let Some(p) = s["port"].as_u64() { cell(ui, scaled(64.0), RichText::new(format!("port {p}")).font(kit::theme::small()).color(c.muted)) } else if ports { ui.add_space(scaled(64.0) + ui.spacing().item_spacing.x) }
            // One text, so that it goes on in the next line where there is little room.
            let mut job = egui::text::LayoutJob::simple(t("says").into(), body(), c.text, 0.0);
            if !t("why").is_empty() { job.append(&format!("Needed for {}.", t("why").replace("Composer and this program work through it", "Composer and this program")), ui.spacing().item_spacing.x, egui::TextFormat::simple(small(), c.muted)) }
            ui.add(egui::Label::new(job).wrap());
        });
    }
    controls::hint(ui, &format!("Checked {}", ago(v["at"].as_i64().unwrap_or(0))));
}
/// How many controllers are in the list.
pub fn found(list: &List) -> usize { list.here().filter(|d| d.kind == "controller").count() }

#[cfg(test)]
mod tests {
    #[test]
    fn types_for_people() {
        for (k, want) in [("urn:schemas-upnp-org:device:MediaRenderer:1", "MediaRenderer"), ("_airplay._tcp, _raop._tcp", "airplay, raop"), ("c4:control4_core3", "c4:control4_core3"), ("ssdp:all", "everything"), ("", "")] { assert_eq!(super::kind(k), want) }
    }
}
