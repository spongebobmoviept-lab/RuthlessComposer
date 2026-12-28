//! Terminals side by side as tabs, with saved commands, logs and the files of the device.
use crate::list::List;
use crate::room;
use crate::scan::chip;
use area::{AreaError, Cx, Jobs, Value, json};
use egui::{Align, Color32, CornerRadius, Event, FontId, Key, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use kit::theme::{body_medium, mono, semibold, small};
use kit::{Ask, Icon, Size, colors, controls, menu, pane, scroll, sizes, split, states, tabs};
use std::collections::BTreeMap;

const KINDS: &[(&str, &str)] = &[("ssh", "SSH"), ("telnet", "Telnet"), ("serial", "Serial"), ("tcp", "TCP"), ("udp", "UDP")];
enum Todo { Open(Value), Send, Screen(i64), Size, Close, List, Ports, Commands, Logs, LogText(String), Files, Get, Put(Value), Stop }
enum Question { Trust(Value), Replace(Value), Command, Delete(String, String) }
#[derive(Clone, Copy, PartialEq, Default)]
enum Side { #[default] None, Commands, Files }

struct Form { kind: String, host: String, port: String, user: String, password: String, key: String, remember: bool, path: String, baud: i64, bits: String, enter: String, model: String }
impl Default for Form { fn default() -> Self { Form { kind: "ssh".into(), host: String::new(), port: String::new(), user: String::new(), password: String::new(), key: String::new(), remember: false, path: String::new(), baud: 9600, bits: "8N1".into(), enter: String::new(), model: String::new() } } }

#[derive(Default)]
pub struct Terminal {
    form: Form,
    open: Vec<Value>,
    now: i64,
    screen: Value,
    dirty: bool,
    reading: bool,
    back: usize,
    size: (u16, u16),
    jobs: Jobs<Todo>,
    ask: Option<Ask<Question>>,
    ports: Vec<Value>,
    commands: Value,
    logs: Option<Value>,
    log: Option<(String, String)>,
    asked: bool,
    side: Side,
    files: Option<Result<Value, String>>,
    /// Files on their way, as the engine said last.
    ways: Vec<Value>,
    /// Every one that was seen here, and whether its end was told.
    known: BTreeMap<i64, bool>,
    draft: String,
    select: Option<((usize, usize), (usize, usize))>,
}

impl Terminal {
    pub fn count(&self) -> usize { self.open.iter().filter(|t| t["ended"] == "").count() }
    /// Fill the form in for a device.
    pub fn prepare(&mut self, kind: &str, host: &str, model: &str, port: Option<u16>) { (self.now, self.form.kind, self.form.host, self.form.model) = (0, kind.into(), host.into(), model.into()); self.form.port = port.map_or(String::new(), |p| p.to_string()); self.form.password.clear() }
    pub fn event(&mut self, v: &Value) { if v["id"] == self.now { self.dirty = true } if v.get("ended").is_some() { self.asked = false } }
    /// Back from another area of the program: events only came to that one meanwhile.
    pub fn again(&mut self) { (self.asked, self.dirty) = (false, true) }
    /// How far a file on its way is.
    pub fn way(&mut self, v: &Value, cx: &Cx) {
        let id = v["id"].as_i64().unwrap_or(0);
        if v["ended"] == true { return self.end(id, v, cx) }
        if *self.known.entry(id).or_insert(false) { return }
        match self.ways.iter_mut().find(|w| w["id"] == id) { Some(w) => *w = v.clone(), None => self.ways.push(v.clone()) }
    }
    fn end(&mut self, id: i64, v: &Value, cx: &Cx) {
        self.ways.retain(|w| w["id"] != id);
        if self.known.insert(id, true) == Some(true) { return }
        // It took so long that nobody waited for the answer any more: this is the answer.
        if v["late"] == true { match v["error"].as_str() { Some(e) => kit::toast::error(cx.ctx, e), None => self.arrived(v, v["put"] == true, cx) } }
    }
    /// The files on their way as the engine has them now. Some may have ended while nobody listened.
    fn all_ways(&mut self, v: &Value, cx: &Cx) {
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        self.ways.clear();
        for w in list("ways") { self.way(&w, cx) }
        for w in list("late") { let id = w["id"].as_i64().unwrap_or(0); if self.known.get(&id) == Some(&false) { self.end(id, &w, cx) } }
    }
    fn arrived(&mut self, v: &Value, put: bool, cx: &Cx) {
        // Its end comes as an event.
        if v["running"] == true { self.known.entry(v["id"].as_i64().unwrap_or(0)).or_insert(false); return }
        cx.ok(format!("{} {}", if put { "Sent to" } else { "Saved as" }, v["path"].as_str().unwrap_or("")));
        if put && self.files.is_some() { self.files(cx, None) }
    }
    fn send(&mut self, cx: &Cx, text: String) { self.back = 0; self.jobs.start(Todo::Send, cx.run("net", "term_send", json!({ "id": self.now, "secret": text }))) }
    fn show(&mut self, id: i64) { if self.now != id { (self.now, self.screen, self.back, self.dirty, self.files, self.select) = (id, Value::Null, 0, true, None, None); if self.side == Side::Files { self.side = Side::None } } }
    fn connect(&mut self, cx: &Cx, args: Value) { self.jobs.start(Todo::Open(args.clone()), cx.run("net", "term_open", args)) }

    fn finish(&mut self, cx: &mut Cx) {
        for (t, r) in self.jobs.done() {
            match (t, r) {
                (Todo::Open(args), Err(e)) => self.refused(args, e, cx),
                (Todo::Put(args), Err(e)) if e.code == "exists" => self.ask = Some(Ask::danger("Replace the file", e.message, "Replace", Question::Replace(args))),
                (Todo::Screen(_), Err(_)) => { self.reading = false; self.asked = false }
                // Not asked again in every frame: without them the page works too.
                (Todo::Logs, Err(e)) => { self.logs = Some(Default::default()); cx.error(&e) }
                (Todo::Files, r) => self.files = Some(r.map_err(|e| e.message)),
                (Todo::Get | Todo::Put(_), Err(e)) if e.code == "stopped" => { kit::toast::info(cx.ctx, e.message); self.files(cx, None) }
                (_, Err(e)) => cx.error(&e),
                (Todo::Open(_), Ok(v)) => { self.form.password.clear(); self.asked = false; self.size = (0, 0); self.show(v["id"].as_i64().unwrap_or(0)) }
                (Todo::Screen(id), Ok(v)) => { self.reading = false; if id == self.now { self.screen = v } }
                (Todo::Close, Ok(_)) => self.asked = false,
                (Todo::List, Ok(v)) => { self.all_ways(&v, cx); self.open = v["terminals"].as_array().cloned().unwrap_or_default(); if self.now != 0 && !self.open.iter().any(|t| t["id"] == self.now) { self.now = 0; self.screen = Value::Null } }
                (Todo::Ports, Ok(v)) => { self.ports = v["ports"].as_array().cloned().unwrap_or_default(); if self.form.path.is_empty() { self.form.path = self.ports.first().and_then(|p| p["path"].as_str()).unwrap_or("").into() } }
                (Todo::Commands, Ok(v)) => self.commands = v["commands"].clone(),
                (Todo::Logs, Ok(v)) => self.logs = Some(v),
                (Todo::LogText(n), Ok(v)) => self.log = Some((n, v["text"].as_str().unwrap_or("").into())),
                (Todo::Get, Ok(v)) => self.arrived(&v, false, cx),
                (Todo::Put(_), Ok(v)) => self.arrived(&v, true, cx),
                (Todo::Send | Todo::Size | Todo::Stop, Ok(_)) => {}
            }
        }
    }
    fn refused(&mut self, mut args: Value, e: AreaError, cx: &Cx) {
        let print = e.detail.as_ref().and_then(|d| d["fingerprint"].as_str()).unwrap_or("").to_string();
        if e.code != "new_device" && e.code != "device_changed" { return cx.error(&e) }
        args["trust"] = json!(print);
        self.ask = Some(if e.code == "new_device" { Ask::new("A new device", e.message, "Yes, connect", Question::Trust(args)) } else { Ask::danger("This device has changed", e.message, "Trust the new key", Question::Trust(args)) });
    }
    fn files(&mut self, cx: &Cx, path: Option<String>) { let path = path.or_else(|| self.files.as_ref().and_then(|f| f.as_ref().ok()).and_then(|f| f["path"].as_str().map(str::to_string))).unwrap_or_default(); self.jobs.start(Todo::Files, cx.run("net", "files", json!({ "id": self.now, "path": path }))) }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List) {
        self.finish(cx);
        if !self.asked { self.asked = true; self.jobs.start(Todo::List, cx.run("net", "terms", json!({}))); self.jobs.start(Todo::Commands, cx.run("net", "commands", json!({}))); self.jobs.start(Todo::Ports, cx.run("net", "serial_ports", json!({}))); }
        if let Some((q, text)) = Ask::show(&mut self.ask, cx.ctx) {
            match q {
                Question::Trust(a) => self.connect(cx, a),
                Question::Replace(mut a) => { a["replace"] = json!(true); self.jobs.start(Todo::Put(a.clone()), cx.run("net", "file_put", a)) }
                Question::Command => { let model = self.model(); let t = std::mem::take(&mut self.draft); self.jobs.start(Todo::Commands, cx.run("net", "command_set", json!({ "model": model, "name": text, "text": t }))) }
                Question::Delete(model, name) => self.jobs.start(Todo::Commands, cx.run("net", "command_set", json!({ "model": model, "name": name }))),
            }
        }
        if self.now != 0 && (self.dirty || self.screen.is_null()) && !self.reading { (self.dirty, self.reading) = (false, true); self.jobs.start(Todo::Screen(self.now), cx.run("net", "term_screen", json!({ "id": self.now, "back": self.back }))) }
        if !self.open.is_empty() {
            let names: Vec<(i64, String)> = std::iter::once((0, "+ New".to_string())).chain(self.open.iter().map(|t| (t["id"].as_i64().unwrap_or(0), format!("{}{}", t["title"].as_str().unwrap_or(""), if t["ended"] == "" { "" } else { " (ended)" })))).collect();
            let all: Vec<(i64, &str)> = names.iter().map(|(i, n)| (*i, n.as_str())).collect();
            let mut now = self.now;
            if tabs(ui, "terms", &mut now, &all) { if now == 0 { self.now = 0 } else { self.show(now) } }
        }
        if self.now == 0 { self.start(ui, cx, list) } else { self.session(ui, cx) }
    }

    // ------------------------------------------------------------- a new one

    fn start(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List) {
        if self.logs.is_none() && !self.jobs.running(|t| matches!(t, Todo::Logs)) { self.jobs.start(Todo::Logs, cx.run("net", "term_logs", json!({}))) }
        let [left, right] = split::columns(ui, "net.terminal", [Size::Rest(420.0), Size::Fixed(330.0, 210.0)]);
        pane(ui, left, |ui| {
            controls::pane_title(ui, "New terminal", |_| {});
            scroll(ui, "form", |ui| controls::padded(ui, |ui| {
                ui.set_max_width(ui.available_width().min(480.0));
                controls::segments(ui, &mut self.form.kind, &KINDS.iter().map(|(k, n)| (k.to_string(), *n)).collect::<Vec<_>>());
                ui.add_space(8.0);
                let f = &mut self.form;
                let mut enter = false;
                let mut row = |ui: &mut Ui, label: &str, v: &mut String, hint: &str| { controls::row(ui, label, |ui| { let r = controls::named(controls::field(ui, v, hint, 0.0), label); let r = if label == "Address" { crate::room::first(r, v) } else { r }; enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)); }) };
                if f.kind == "serial" {
                    let names: Vec<(String, String)> = self.ports.iter().map(|p| (p["path"].as_str().unwrap_or("").to_string(), format!("{}{}", p["name"].as_str().unwrap_or(""), if p["usb"] == true { " (USB)" } else { "" }))).collect();
                    controls::row(ui, "Port", |ui| ui.horizontal(|ui| { controls::choice(ui, "Port", &mut f.path, &names.iter().map(|(p, n)| (p.clone(), n.as_str())).collect::<Vec<_>>(), 200.0); if controls::icon_button(ui, Icon::Refresh, "Look for ports again").clicked() { self.jobs.start(Todo::Ports, cx.run("net", "serial_ports", json!({}))) } }));
                    controls::row(ui, "Speed", |ui| controls::choice(ui, "Speed", &mut f.baud, &[(1200i64, "1200"), (2400, "2400"), (4800, "4800"), (9600, "9600"), (19200, "19200"), (38400, "38400"), (57600, "57600"), (115200, "115200"), (230400, "230400")], 130.0));
                    controls::row(ui, "Bits", |ui| controls::segments(ui, &mut f.bits, &[("8N1".to_string(), "8N1"), ("7E1".into(), "7E1"), ("7O1".into(), "7O1"), ("8E1".into(), "8E1"), ("8N2".into(), "8N2")]));
                } else {
                    row(ui, "Address", &mut f.host, "192.168.1.20 or a name");
                    let near: Vec<&crate::list::Device> = { let q = f.host.trim().to_lowercase(); let port = if f.kind == "ssh" { 22 } else { 23 }; list.here().filter(|d| if q.is_empty() { matches!(f.kind.as_str(), "ssh" | "telnet") && d.ports.contains_key(&port) } else { d.ip != q && (d.ip.contains(&q) || d.name.to_lowercase().contains(&q)) }).take(5).collect() };
                    if !near.is_empty() { controls::row(ui, "", |ui| ui.horizontal_wrapped(|ui| for d in near { if crate::scan::chip(ui, crate::list::kind_icon(&d.kind), &d.label(), 0, false, colors().accent).on_hover_text(&d.ip).clicked() { f.host = d.ip.clone(); f.model = d.model.clone() } })); }
                    row(ui, "Port", &mut f.port, match f.kind.as_str() { "ssh" => "22", "telnet" => "23", _ => "Number" });
                }
                if f.kind == "ssh" {
                    row(ui, "User name", &mut f.user, "");
                    controls::row(ui, "Password", |ui| { let r = controls::named(controls::password(ui, &mut f.password, "", 0.0), "Password"); if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { enter = true } });
                    if f.key.is_empty() { controls::row(ui, "", |ui| if controls::link(ui, "Use a key file").clicked() { f.key = dirs_ssh() }) } else { controls::row(ui, "Key file", |ui| { controls::field(ui, &mut f.key, "Empty for a password", 0.0); }) }
                    controls::row(ui, "", |ui| { controls::switch(ui, &mut f.remember, "Remember it on this computer"); });
                }
                if matches!(f.kind.as_str(), "tcp" | "udp" | "serial") { controls::row(ui, &kit::keys::named("Enter sends"), |ui| controls::segments(ui, &mut f.enter, &[(String::new(), "Usual"), ("cr".into(), "CR"), ("lf".into(), "LF"), ("crlf".into(), "CR LF")])); }
                ui.add_space(8.0);
                let busy = self.jobs.running(|t| matches!(t, Todo::Open(_)));
                let ok = !busy && if f.kind == "serial" { !f.path.is_empty() } else { !f.host.trim().is_empty() && (matches!(f.kind.as_str(), "ssh" | "telnet") || !f.port.trim().is_empty()) };
                let mut go = None;
                controls::row(ui, "", |ui| ui.horizontal(|ui| {
                    if (controls::button_with(ui, Icon::Connect, "Connect", controls::Tone::Primary, ok, if f.kind == "serial" { "Plug in the adapter and choose a port" } else { "Fill in the address and the port" }).clicked() || enter) && ok {
                        match f.port.trim().parse::<u16>() {
                            Err(_) if !f.port.trim().is_empty() => cx.error(&AreaError::bad_request("The port is a number from 1 to 65535.")),
                            port => {
                                let b = f.bits.as_bytes();
                                let mut a = json!({ "kind": f.kind, "model": f.model, "enter": f.enter });
                                if f.kind == "serial" { a["path"] = json!(f.path); a["baud"] = json!(f.baud); a["data_bits"] = json!(b[0] - b'0'); a["parity"] = json!(match b[1] { b'E' => "even", b'O' => "odd", _ => "none" }); a["stop_bits"] = json!(b[2] - b'0') }
                                else { a["host"] = json!(f.host.trim()); if let Ok(p) = port { a["port"] = json!(p) } }
                                if f.kind == "ssh" { a["user"] = json!(f.user.trim()); a["password"] = json!(f.password); a["key_file"] = json!(f.key.trim()); a["remember"] = json!(f.remember) }
                                go = Some(a);
                            }
                        }
                    }
                    if busy { states::busy(ui); controls::hint(ui, "Connecting...") } else { controls::hint(ui, "") }
                }));
                if let Some(a) = go { self.connect(cx, a) }
            }));
        });
        pane(ui, right, |ui| self.old_logs(ui, cx));
    }
    fn old_logs(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some((name, text)) = &self.log {
            let mut close = false;
            // "2026-12-21 16-40-12 rack-switch": who it was is the title, when it was stands below.
            let (when, who) = name.split_at_checked(20).unwrap_or(("", name));
            controls::pane_title(ui, room::fits(ui, &[who, "Session"], egui::FontId::new(sizes().title, semibold()), ui.available_width() - 90.0), |ui| { close = controls::icon_button(ui, Icon::Close, "Back to the logs").clicked(); if controls::icon_button(ui, Icon::Copy, "Copy all").clicked() { ui.ctx().copy_text(text.clone()); cx.ok("Copied") } });
            if !when.is_empty() { room::line(ui, None, &format!("Session of {}", moment(when))) }
            egui::ScrollArea::both().id_salt("log").auto_shrink(false).show(ui, |ui| controls::padded(ui, |ui| ui.add(egui::Label::new(RichText::new(text).font(mono())).selectable(true).extend())));
            if close { self.log = None }
            return;
        }
        controls::pane_title(ui, "Earlier sessions", |_| {});
        let all = self.logs.as_ref().and_then(|l| l["logs"].as_array().cloned()).unwrap_or_default();
        if all.is_empty() { controls::padded(ui, |ui| controls::hint(ui, "What a device says in a terminal is kept here. What you type is not, but a device may repeat it.")); return }
        scroll(ui, "logs", |ui| for l in &all {
            let name = l["name"].as_str().unwrap_or("");
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if resp.hovered() { ui.painter().rect_filled(r, 0, colors().row_hover); }
            let (when, who) = name.split_at_checked(20).unwrap_or(("", name));
            let p = ui.painter_at(r.shrink2(vec2(8.0, 0.0)));
            p.text(pos2(r.left() + 12.0, r.top() + 13.0), egui::Align2::LEFT_CENTER, who, body_medium(), colors().text);
            p.text(pos2(r.left() + 12.0, r.top() + 29.0), egui::Align2::LEFT_CENTER, format!("{}   {} KB", moment(when), l["size"].as_u64().unwrap_or(0).div_ceil(1024)), small(), colors().muted);
            if resp.clicked() { self.jobs.start(Todo::LogText(name.into()), cx.run("net", "term_logs", json!({ "name": name }))) }
        });
    }

    // ------------------------------------------------------------- a session

    fn model(&self) -> String { self.open.iter().find(|t| t["id"] == self.now).and_then(|t| t["model"].as_str()).unwrap_or("").into() }
    fn session(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let me = self.open.iter().find(|t| t["id"] == self.now).cloned().unwrap_or(Value::Null);
        let over = me["ended"].as_str().filter(|e| !e.is_empty()).map(str::to_string);
        controls::toolbar(ui, |ui| {
            if chip(ui, Icon::Command, "Saved commands", 0, self.side == Side::Commands, colors().accent).clicked() { self.side = if self.side == Side::Commands { Side::None } else { Side::Commands } }
            if me["files"] == true && chip(ui, Icon::Folder, "Files on the device", 0, self.side == Side::Files, colors().accent).clicked() { if self.side == Side::Files { self.side = Side::None } else { self.side = Side::Files; self.files(cx, None) } }
            if let Some(o) = &over { ui.label(RichText::new(o).color(colors().warn)); }
            let ways = self.ways.iter().filter(|w| w["terminal"] == self.now).count();
            if ways > 0 && self.side != Side::Files { states::busy(ui); controls::hint(ui, &if ways == 1 { "1 file is on its way".into() } else { format!("{ways} files are on their way") }); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if controls::button(ui, Icon::Close, "Close").clicked() { self.jobs.start(Todo::Close, cx.run("net", "term_close", json!({ "id": self.now }))) }
                if controls::icon_button(ui, Icon::Copy, "Copy what is on the screen").clicked() { let t: Vec<String> = self.lines(); ui.ctx().copy_text(t.join("\n").trim_end().into()); cx.ok("Copied") }
                if self.back > 0 { controls::badge(ui, &format!("{} lines back", self.back), colors().info); }
            });
        });
        if self.side == Side::None { self.paint(ui, cx, over.is_some()); return }
        let [a, b] = split::columns(ui, "net.terminal.side", [Size::Rest(380.0), Size::Fixed(290.0, 220.0)]);
        pane(ui, a, |ui| self.paint(ui, cx, over.is_some()));
        pane(ui, b, |ui| if self.side == Side::Commands { self.saved(ui, cx, over.is_none()) } else { self.device_files(ui, cx) });
    }
    fn lines(&self) -> Vec<String> { self.screen["rows"].as_array().into_iter().flatten().map(|r| r.as_array().into_iter().flatten().filter_map(|x| x[0].as_str()).collect::<String>()).collect() }

    fn paint(&mut self, ui: &mut Ui, cx: &mut Cx, over: bool) {
        let c = colors();
        let font = FontId::monospace(14.0);
        let (cw, ch) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font).ceil()));
        let all = ui.available_rect_before_wrap();
        let resp = ui.interact(all, ui.scope_id().with("terminal"), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Terminal, true, "Terminal"));
        ui.advance_cursor_after_rect(all);
        let area = all.shrink(8.0);
        let want = (((area.width() / cw) as u16).clamp(20, 400), ((area.height() / ch) as u16).clamp(5, 200));
        if want != self.size && !over { self.size = want; self.jobs.start(Todo::Size, cx.run("net", "term_size", json!({ "id": self.now, "cols": want.0, "rows": want.1 }))); self.dirty = true }
        if resp.clicked() || !ui.ctx().memory(|m| m.focused().is_some()) && ui.ctx().memory(|m| m.top_modal_layer().is_none()) && !over { resp.request_focus() }
        let p = ui.painter_at(all);
        p.rect_filled(all, CornerRadius::ZERO, c.input);
        // Text in a run may hold wide letters; each run starts at its own column.
        let rows = self.screen["rows"].as_array().cloned().unwrap_or_default();
        for (y, row) in rows.iter().enumerate() {
            let mut x = 0usize;
            for run in row.as_array().into_iter().flatten() {
                let text = run[0].as_str().unwrap_or("");
                let marks = run[3].as_u64().unwrap_or(0);
                let (mut ink, mut paper) = (ansi(&run[1], marks & 1 != 0).unwrap_or(c.text), ansi(&run[2], false));
                // "Black" letters on a colour: as dark, or as light, as the background here.
                if run[1] == 0 && paper.is_some() { ink = c.input }
                if marks & 16 != 0 { (ink, paper) = (paper.unwrap_or(c.input), Some(ink)) }
                if marks & 2 != 0 { ink = ink.gamma_multiply(0.65) }
                let at = pos2(area.left() + x as f32 * cw, area.top() + y as f32 * ch);
                let n = text.chars().count();
                if let Some(b) = paper { p.rect_filled(Rect::from_min_size(at, vec2(n as f32 * cw, ch)), 0, b); }
                let g = p.layout_no_wrap(text.into(), font.clone(), ink);
                let w = g.size().x;
                p.galley(at, g, ink);
                if marks & 1 != 0 { p.text(at + vec2(0.5, 0.0), egui::Align2::LEFT_TOP, text, font.clone(), ink); }
                if marks & 8 != 0 { p.hline(at.x..=at.x + w, at.y + ch - 2.0, Stroke::new(1.0, ink)); }
                x += (w / cw).round() as usize;
            }
        }
        let focus = resp.has_focus();
        if let Some(cur) = self.screen["cursor"].as_array().filter(|_| !over) {
            let r = Rect::from_min_size(pos2(area.left() + cur[0].as_f64().unwrap_or(0.0) as f32 * cw, area.top() + cur[1].as_f64().unwrap_or(0.0) as f32 * ch), vec2(cw, ch));
            if focus { p.rect_filled(r, CornerRadius::same(1), c.accent.gamma_multiply(0.75)); } else { p.rect_stroke(r, CornerRadius::same(1), Stroke::new(1.0, c.muted), egui::StrokeKind::Inside); }
        }
        // Mark text with the mouse.
        let cell = |at: egui::Pos2| ((((at.y - area.top()) / ch).max(0.0) as usize).min(rows.len().saturating_sub(1)), ((at.x - area.left()) / cw).round().max(0.0) as usize);
        if resp.drag_started() && let Some(at) = ui.input(|i| i.pointer.press_origin()) { self.select = Some((cell(at), cell(at))) }
        if resp.dragged() && let (Some(s), Some(at)) = (&mut self.select, resp.interact_pointer_pos()) { s.1 = cell(at) }
        if resp.clicked() { self.select = None }
        let marked = self.select.map(|(a, b)| if a <= b { (a, b) } else { (b, a) }).filter(|(a, b)| a != b);
        if let Some((a, b)) = marked { for y in a.0..=b.0 { let from = if y == a.0 { a.1 } else { 0 }; let to = if y == b.0 { b.1 } else { self.size.0 as usize }; p.rect_filled(Rect::from_min_size(pos2(area.left() + from as f32 * cw, area.top() + y as f32 * ch), vec2(to.saturating_sub(from) as f32 * cw, ch)), 0, c.accent.gamma_multiply(0.3)); } }
        let on_screen = if marked.is_some() { self.lines() } else { vec![] };
        let taken = || marked.map(|(a, b)| on_screen.iter().enumerate().filter(|(y, _)| (a.0..=b.0).contains(y)).map(|(y, l)| { let l: Vec<char> = l.chars().collect(); let from = if y == a.0 { a.1 } else { 0 }; let to = if y == b.0 { b.1 } else { l.len() }; l[from.min(l.len())..to.clamp(from.min(l.len()), l.len())].iter().collect::<String>() }).collect::<Vec<_>>().join("\n"));
        let mut paste = None;
        let shift = |ui: &Ui, k: Key| menu::keys(ui.ctx(), &egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, k));
        menu::context(&resp, |ui| { if menu::item_with(ui, Icon::Copy, "Copy", &shift(ui, Key::C), None, if marked.is_none() { "Mark some text first" } else { "" }).clicked() && let Some(t) = taken() { ui.ctx().copy_text(t) } if menu::item(ui, Icon::Paste, "Paste", &shift(ui, Key::V)).clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste); paste = Some(()) } });
        if paste.is_some() { resp.request_focus() }
        if !over { kit::keys::takes_backspace(ui.ctx(), resp.id) }
        let keys = if over { vec![] } else { let k = ui.ctx().plugin_or_default::<Keyboard>(); let mut k = k.lock(); k.terminal = Some(resp.id); std::mem::take(&mut k.keys) };
        if resp.hovered() {
            let d = ui.input(|i| i.smooth_scroll_delta().y);
            let most = self.screen["history"].as_u64().unwrap_or(0) as usize;
            if d.abs() > 0.5 { let to = (self.back as f32 + (d / ch).clamp(-20.0, 20.0) + d.signum() * 0.5).round().clamp(0.0, most as f32) as usize; if to != self.back { self.back = to; self.dirty = true; self.select = None } }
        }
        if !over && (focus || !keys.is_empty()) {
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
            let app = self.screen["keys"] == true;
            let wrap = self.screen["paste"] == true;
            let mut out = String::new();
            let mut copied = None;
            // In the first moment the keys are still where they always are.
            let more: Vec<Event> = ui.input(|i| i.events.iter().filter(|e| for_device(e)).cloned().collect());
            for e in keys.into_iter().chain(more) {
                match e {
                    Event::Text(t) => out.push_str(&t),
                    Event::Paste(t) => { let t = t.replace("\r\n", "\r").replace('\n', "\r"); if wrap { out += &format!("\x1b[200~{}\x1b[201~", t.replace('\x1b', "")) } else { out += &t } }
                    // With something marked Ctrl+C copies, else it stops the program there. On a Mac those are two keys.
                    Event::Copy => match taken() { Some(t) => copied = Some(t), None if cfg!(target_os = "macos") => {} None => out.push('\x03') },
                    Event::Cut => if !cfg!(target_os = "macos") { out.push('\x18') },
                    Event::Key { key: Key::C, modifiers, .. } if modifiers.command && modifiers.shift => copied = taken(),
                    Event::Key { key: Key::V, modifiers, .. } if modifiers.command && modifiers.shift => ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste),
                    Event::Key { key, pressed: true, modifiers, .. } => out.push_str(&key_text(key, modifiers, app)),
                    _ => {}
                }
            }
            if let Some(t) = copied { ui.ctx().copy_text(t); self.select = None }
            if !out.is_empty() { self.select = None; self.send(cx, out) }
        }
    }

    fn saved(&mut self, ui: &mut Ui, cx: &mut Cx, alive: bool) {
        let model = self.model();
        controls::pane_title(ui, "Saved commands", |_| {});
        scroll(ui, "commands", |ui| controls::padded(ui, |ui| {
            let groups: Vec<(String, String)> = if model.is_empty() { vec![(String::new(), "Every device".into())] } else { vec![(model.clone(), model.clone()), (String::new(), "Every device".into())] };
            for (key, title) in groups {
                controls::heading(ui, &title);
                let all = self.commands[&key].as_array().cloned().unwrap_or_default();
                if all.is_empty() { controls::hint(ui, "Nothing yet"); }
                for k in all {
                    let (name, text) = (k["name"].as_str().unwrap_or("").to_string(), k["text"].as_str().unwrap_or("").to_string());
                    ui.horizontal(|ui| {
                        if controls::button_with(ui, Icon::Play, &name, controls::Tone::Normal, alive, "The session has ended").on_hover_text(&text).clicked() { self.send(cx, format!("{}\r", text.replace("\r\n", "\r").replace('\n', "\r"))) }
                        if controls::icon_button(ui, Icon::Delete, &format!("Delete {name}")).clicked() { self.ask = Some(Ask::danger("Delete the command", format!("Delete \"{name}\"?"), "Delete", Question::Delete(key.clone(), name.clone()))) }
                    });
                }
                ui.add_space(6.0);
            }
            controls::heading(ui, "New command");
            controls::named(ui.add(egui::TextEdit::multiline(&mut self.draft).font(egui::TextStyle::Monospace).hint_text("One or more lines").desired_rows(2).desired_width(f32::INFINITY)), "The new command");
            if controls::button_with(ui, Icon::Save, "Keep it...", controls::Tone::Normal, !self.draft.trim().is_empty(), "Type the command first").clicked() { self.ask = Some(Ask::text(if model.is_empty() { "Keep the command for every device".to_string() } else { format!("Keep the command for {model}") }, "Name", "", "Keep", Question::Command)) }
        }));
    }

    fn device_files(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let path = self.files.as_ref().and_then(|f| f.as_ref().ok()).and_then(|f| f["path"].as_str()).unwrap_or("/").to_string();
        controls::pane_title(ui, "Files", |ui| {
            if controls::icon_button(ui, Icon::Refresh, "Read again").clicked() { self.files(cx, None) }
            if path != "/" && controls::icon_button(ui, Icon::Up, "Up").clicked() { let up = path.rsplit_once('/').map_or("/", |(a, _)| if a.is_empty() { "/" } else { a }).to_string(); self.files(cx, Some(up)) }
        });
        controls::padded(ui, |ui| { controls::hint(ui, &format!("{path}\nDrop a file here to send it. Double-click one to fetch it.")) });
        for w in self.ways.clone().iter().filter(|w| w["terminal"] == self.now) { if on_its_way(ui, w) { self.jobs.start(Todo::Stop, cx.run("net", "file_stop", json!({ "way": w["id"] }))) } }
        for f in ui.input(|i| i.raw.dropped_files.clone()) { { let p = f.path(); let a = json!({ "id": self.now, "from": p, "to": format!("{}/", path.trim_end_matches('/')) }); self.jobs.start(Todo::Put(a.clone()), cx.run("net", "file_put", a)) } }
        match self.files.clone() {
            None => states::loading(ui, "Reading..."),
            Some(Err(e)) => { controls::padded(ui, |ui| states::note(ui, Icon::Error, &e)); }
            Some(Ok(v)) => scroll(ui, "files", |ui| for f in v["files"].as_array().into_iter().flatten() {
                let (name, folder) = (f["name"].as_str().unwrap_or(""), f["folder"] == true);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), sizes().row), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                if resp.hovered() { ui.painter().rect_filled(r, 0, colors().row_hover); }
                let i = if folder { Icon::Folder } else { Icon::File };
                i.paint(ui.painter(), pos2(r.left() + 20.0, r.center().y), 15.0, i.hue());
                ui.painter_at(Rect::from_min_max(r.min, pos2(r.right() - 74.0, r.bottom()))).text(pos2(r.left() + 36.0, r.center().y), egui::Align2::LEFT_CENTER, name, kit::theme::body(), colors().text);
                if !folder { ui.painter().text(pos2(r.right() - 12.0, r.center().y), egui::Align2::RIGHT_CENTER, kit::say::size(f["size"].as_u64().unwrap_or(0)), small(), colors().muted); }
                let full = format!("{}/{name}", path.trim_end_matches('/'));
                if folder { if resp.clicked() { self.files(cx, Some(full)) } } else {
                    let resp = resp.on_hover_text("Double-click to save it in Downloads");
                    let mut get = resp.double_clicked();
                    menu::context(&resp, |ui| get |= menu::item(ui, Icon::Download, "Save in Downloads", "").clicked());
                    if get { let to = std::env::var("HOME").or(std::env::var("USERPROFILE")).unwrap_or_default() + "/Downloads"; self.jobs.start(Todo::Get, cx.run("net", "file_get", json!({ "id": self.now, "from": full, "to": to }))) }
                }
            }),
        }
    }
}
/// One file on its way: how far, and a button to stop it. True when that was pressed.
fn on_its_way(ui: &mut Ui, w: &Value) -> bool {
    let c = colors();
    let (done, size) = (w["done"].as_u64().unwrap_or(0), w["size"].as_u64().unwrap_or(0));
    let part = if size == 0 { 0.0 } else { (done as f32 / size as f32).min(1.0) };
    let name = w["name"].as_str().unwrap_or("");
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("way", w["id"].as_i64())).max_rect(Rect::from_min_max(r.min + vec2(12.0, 0.0), pos2(r.right() - 8.0, r.top() + 30.0))).layout(Layout::right_to_left(Align::Center)));
    let stop = controls::icon_button(&mut u, Icon::Stop, &format!("Stop {name}")).clicked();
    u.label(RichText::new(if size == 0 { kit::say::size(done) } else { format!("{:.0} %", part * 100.0) }).font(small()).color(c.muted));
    u.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(format!("{} {name}", if w["put"] == true { "Sending" } else { "Fetching" })).color(c.text)).truncate()));
    let b = Rect::from_min_max(pos2(r.left() + 12.0, r.top() + 32.0), pos2(r.right() - 12.0, r.top() + 36.0));
    ui.painter().rect_filled(b, CornerRadius::same(2), c.press);
    ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(b.width() * part, b.height())), CornerRadius::same(2), c.accent);
    stop
}
fn dirs_ssh() -> String { std::env::var("HOME").or(std::env::var("USERPROFILE")).unwrap_or_default() + "/.ssh/" }

/// The keyboard, while the terminal has it. The program looks at its shortcuts before any page is drawn: without
/// this, Ctrl+Z on a device would take back the last change in the project, and Ctrl+Q would close the program.
#[derive(Default)]
struct Keyboard { terminal: Option<egui::Id>, keys: Vec<Event> }
impl egui::Plugin for Keyboard {
    fn debug_name(&self) -> &'static str { "net.terminal" }
    fn on_begin_pass(&mut self, ui: &mut Ui) {
        self.keys.clear();
        // The terminal says it again in every frame. One that is not on the screen any more has no keyboard.
        let Some(id) = self.terminal.take() else { return };
        if ui.memory(|m| m.focused() == Some(id) && m.top_modal_layer().is_none()) { self.keys = ui.input_mut(|i| i.events.extract_if(.., |e| for_device(e)).collect()) }
    }
}
/// Is it for the device? For the program is what means nothing there: Ctrl and a number (another screen), Ctrl and
/// Shift. But never undo and redo: nobody means the project while typing here.
fn for_device(e: &Event) -> bool {
    match e {
        Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut => true,
        Event::Key { key: Key::Z, pressed: true, .. } => true,
        Event::Key { key: Key::C | Key::V, pressed: true, modifiers: m, .. } if m.command && m.shift => true,
        Event::Key { key, pressed: true, modifiers: m, .. } => !m.mac_cmd && (!m.command || !key_text(*key, *m, false).is_empty()),
        _ => false,
    }
}
/// What a key sends to a terminal of the kind "xterm".
fn key_text(k: Key, m: egui::Modifiers, app: bool) -> String {
    let arrow = |l: char| if m.ctrl { format!("\x1b[1;5{l}") } else if app { format!("\x1bO{l}") } else { format!("\x1b[{l}") };
    if m.ctrl && !m.alt && !m.shift && let Some(l) = k.name().chars().next().filter(|_| k.name().len() == 1) && l.is_ascii_uppercase() && !(m.command && matches!(l, 'C' | 'X' | 'V')) { return ((l as u8 - 64) as char).to_string() }
    // Ctrl+Shift+6 stops a ping on many switches, Ctrl+] leaves Telnet.
    if m.ctrl && !m.alt { match (k, m.shift) { (Key::Num6, true) => return "\x1e".into(), (Key::Minus, true) => return "\x1f".into(), (Key::CloseBracket, false) => return "\x1d".into(), (Key::Backslash, false) => return "\x1c".into(), (Key::OpenBracket, false) => return "\x1b".into(), (Key::Space, false) => return "\0".into(), _ => {} } }
    match k {
        Key::Enter => "\r".into(), Key::Tab if m.shift => "\x1b[Z".into(), Key::Tab => "\t".into(), Key::Backspace => "\x7f".into(), Key::Escape => "\x1b".into(),
        Key::ArrowUp => arrow('A'), Key::ArrowDown => arrow('B'), Key::ArrowRight => arrow('C'), Key::ArrowLeft => arrow('D'), Key::Home => arrow('H'), Key::End => arrow('F'),
        Key::Delete => "\x1b[3~".into(), Key::Insert => "\x1b[2~".into(), Key::PageUp => "\x1b[5~".into(), Key::PageDown => "\x1b[6~".into(),
        Key::F1 => "\x1bOP".into(), Key::F2 => "\x1bOQ".into(), Key::F3 => "\x1bOR".into(), Key::F4 => "\x1bOS".into(), Key::F5 => "\x1b[15~".into(), Key::F6 => "\x1b[17~".into(), Key::F7 => "\x1b[18~".into(), Key::F8 => "\x1b[19~".into(), Key::F9 => "\x1b[20~".into(), Key::F10 => "\x1b[21~".into(), Key::F11 => "\x1b[23~".into(), Key::F12 => "\x1b[24~".into(),
        _ => String::new(),
    }
}
/// The colours a device asks for, in shades that go with the theme.
fn ansi(v: &Value, bold: bool) -> Option<Color32> {
    let c = colors();
    if let Some(s) = v.as_str() { return kit::theme::parse_hex(s) }
    let n = v.as_u64()? as u8;
    let n = if bold && n < 8 { n + 8 } else { n };
    let base = [c.faint, c.red, c.green, c.amber, c.blue, c.purple, c.teal, c.text];
    Some(match n {
        0 => c.press,
        1..=7 => base[n as usize],
        8..=15 => base[n as usize - 8].lerp_to_gamma(c.strong, 0.25),
        16..=231 => { let n = n - 16; let s = |v: u8| if v == 0 { 0 } else { 55 + v * 40 }; let mut h = String::from("#"); for v in [n / 36, n / 6 % 6, n % 6] { h += &format!("{:02x}", s(v)) } kit::theme::parse_hex(&h)? }
        _ => { let g = 8 + (n - 232) * 10; kit::theme::parse_hex(&format!("#{g:02x}{g:02x}{g:02x}"))? }
    })
}

/// "2026-12-21 16-40-12 ", as it stands in the name of a file, to read.
fn moment(when: &str) -> String { let w = when.trim(); w.get(..16).unwrap_or(w).replace('-', ":").replacen(':', "-", 2) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_of_a_terminal() {
        let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        assert_eq!(key_text(Key::D, ctrl, false), "\x04");
        assert_eq!(key_text(Key::ArrowUp, Default::default(), true), "\x1bOA");
        assert_eq!(key_text(Key::A, Default::default(), false), "", "letters come as text");
        assert_eq!(key_text(Key::C, ctrl, false), "", "comes as Copy");
        assert_eq!(key_text(Key::C, egui::Modifiers { ctrl: true, ..Default::default() }, false), "\x03", "on a Mac Ctrl is not the key of the shortcuts");
        assert_eq!(key_text(Key::Num1, ctrl, false), "", "goes to another screen of the program");
        assert_eq!(key_text(Key::Num6, ctrl | egui::Modifiers::SHIFT, false), "\x1e");
    }
}
