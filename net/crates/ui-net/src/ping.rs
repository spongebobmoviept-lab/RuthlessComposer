//! Ping with graphs, the way to an address, and names.
use crate::Go;
use crate::list::{List, clock, kind_icon, millis};
use crate::room::{self, Chip, chips, scaled, squeeze};
use area::{Cx, Job, Jobs, Value, json};
use egui::{Align, Align2, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use kit::theme::{body_medium, mono, semibold, small};
use kit::{Icon, colors, controls, menu, scroll, sizes, states, tabs};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab { #[default] Ping, Way, Names }
enum Todo { Change, Trace, Dns, Keep, Kept }
/// Room for the numbers left of a graph.
const SCALE: f32 = 52.0;

#[derive(Default)]
pub struct Ping {
    tab: Tab,
    target: String,
    minutes: i64,
    data: Value,
    reading: Option<Job>,
    read_at: Option<Instant>,
    jobs: Jobs<Todo>,
    way: Option<Result<Value, String>>,
    steps: Vec<Value>,
    way_to: String,
    /// The way that is measured on and on, as the engine said last.
    kept: Value,
    keep_at: Option<Instant>,
    name: String,
    kind: String,
    server: String,
    names: Option<Result<Value, String>>,
}

impl Ping {
    pub fn count(&self) -> usize { (self.kept["running"] == true) as usize + self.data["watches"].as_array().map_or(0, |w| w.iter().filter(|w| w["running"] == true).count()) }
    pub fn watch(&mut self, cx: &Cx, to: &str) { self.tab = Tab::Ping; self.jobs.start(Todo::Change, cx.run("net", "watch_start", json!({ "targets": [to] }))) }
    pub fn trace(&mut self, cx: &Cx, to: &str) { self.tab = Tab::Way; self.way_to = to.into(); self.start_trace(cx) }
    fn start_trace(&mut self, cx: &Cx) { if self.kept["running"] == true { self.jobs.start(Todo::Keep, cx.run("net", "way_stop", json!({}))) } (self.way, self.steps, self.kept) = (None, vec![], Value::Null); self.jobs.start(Todo::Trace, cx.run("net", "trace", json!({ "target": self.way_to.trim() }))) }
    pub fn step(&mut self, v: &Value) { if v["target"] == self.way_to.trim() { self.steps.push(v["hop"].clone()) } }
    fn read(&mut self, cx: &Cx) { if self.reading.is_none() { self.read_at = Some(Instant::now()); self.reading = Some(cx.run("net", "watches", json!({ "minutes": self.minutes.max(5), "points": 700 }))) } }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        for (t, r) in self.jobs.done() {
            match (t, r) {
                (Todo::Change, Ok(_)) => self.read_at = None,
                (Todo::Change, Err(e)) => cx.error(&e),
                (Todo::Keep, Ok(v)) => { if v["steps"].as_array().is_some_and(|s| !s.is_empty()) { self.way_to = v["target"].as_str().unwrap_or("").into(); self.kept = v } }
                (Todo::Kept, Ok(v)) => { if v["target"] == self.kept["target"] || self.way_to.is_empty() && v["running"] == true { if self.way_to.is_empty() { self.way_to = v["target"].as_str().unwrap_or("").into() } self.kept = v } }
                (Todo::Keep, Err(e)) => cx.error(&e),
                (Todo::Kept, Err(_)) => {}
                (Todo::Trace, r) => self.way = Some(r.map_err(|e| e.message)),
                (Todo::Dns, r) => self.names = Some(r.map_err(|e| e.message)),
            }
        }
        if let Some(r) = self.reading.as_mut().and_then(|j| j.take()) { self.reading = None; if let Ok(v) = r { self.data = v } }
        // A new picture every second is enough for the eye.
        if self.read_at.is_none_or(|t| t.elapsed() > Duration::from_millis(950)) { self.read(cx) }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        tabs(ui, "ping", &mut self.tab, &[(Tab::Ping, "Ping"), (Tab::Way, "Route"), (Tab::Names, "Names (DNS)")]);
        match self.tab { Tab::Ping => self.ping(ui, cx, list, go), Tab::Way => self.route(ui, cx, list), Tab::Names => self.dns(ui, cx) }
    }

    fn ping(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        controls::toolbar(ui, |ui| {
            let r = room::first(controls::field(ui, &mut self.target, "Address or name", 220.0), &self.target);
            let ok = !self.target.trim().is_empty();
            if (controls::button_with(ui, Icon::Add, "Watch", controls::Tone::Primary, ok, "Type an address first").clicked() || r.lost_focus() && ok && ui.input(|i| i.key_pressed(egui::Key::Enter))) && ok { let t = std::mem::take(&mut self.target); self.watch(cx, t.trim()); r.request_focus() }
            if self.minutes == 0 { self.minutes = 5 }
            ui.add_space(10.0);
            if controls::segments(ui, &mut self.minutes, &[(5i64, "5 min"), (60, "1 hour"), (1440, "1 day")]) { self.read_at = None }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                menu::button(ui, Icon::More, "", |ui| {
                    if menu::item(ui, Icon::Stop, "Stop all", "").clicked() { self.jobs.start(Todo::Change, cx.run("net", "watch_stop", json!({}))) }
                    if menu::item(ui, Icon::Remove, "Clear the list", "").clicked() { self.jobs.start(Todo::Change, cx.run("net", "watch_stop", json!({ "forget": true }))) }
                });
            });
        });
        let watches = self.data["watches"].as_array().cloned().unwrap_or_default();
        let has = |t: &str| watches.iter().any(|w| w["target"] == t);
        let mut ideas: Vec<(Icon, String, String)> = vec![];
        for (k, n) in [("router", "Router"), ("controller", "Controller"), ("switch", "Switch"), ("access-point", "Access point")] { for d in list.here().filter(|d| d.kind == k).take(2) { ideas.push((kind_icon(k), if d.name.is_empty() { n.into() } else { d.name.clone() }, d.ip.clone())) } }
        ideas.push((Icon::Cloud, "Internet".into(), "1.1.1.1".into()));
        ideas.retain(|i| !has(&i.2));
        if !ideas.is_empty() { controls::toolbar(ui, |ui| { controls::hint(ui, "Watch"); let all: Vec<Chip> = ideas.into_iter().map(|(icon, text, hint)| Chip { icon, text, count: 0, on: false, ink: colors().accent, hint }).collect(); if let Some(i) = chips(ui, &all, usize::MAX, 0.0) { self.watch(cx, &all[i].hint) } }) }
        if watches.is_empty() { states::empty(ui, Icon::Sensor, "Nothing is watched", "Add an address to see its answer times and every time it was gone."); return }
        scroll(ui, "watches", |ui| controls::padded(ui, |ui| for w in &watches { self.card(ui, cx, list, w, go); ui.add_space(8.0) }));
    }

    fn card(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, w: &Value, go: &mut Option<Go>) {
        let c = colors();
        let (id, running, down) = (w["id"].as_i64().unwrap_or(0), w["running"] == true, w["down"] == true);
        let ip = w["ip"].as_str().unwrap_or("");
        let target = w["target"].as_str().unwrap_or("");
        let name = if target == ip { list.label(ip) } else { target.into() };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), scaled(116.0)), Sense::hover());
        ui.painter().rect(r, CornerRadius::same(7), c.raised, Stroke::new(1.0, if down && running { c.danger } else { c.line }), egui::StrokeKind::Inside);
        // Left: who and how fast now.
        let left = Rect::from_min_size(r.min + vec2(14.0, 10.0), vec2(200.0, r.height() - 20.0));
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("watch", id)).max_rect(left).layout(Layout::top_down(Align::LEFT)));
        u.spacing_mut().item_spacing.y = 2.0;
        u.horizontal(|ui| { let (b, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover()); ui.painter().circle_filled(b.center(), 4.5, if !running { c.grey } else if down { c.danger } else { c.ok }); ui.add(egui::Label::new(RichText::new(&name).font(body_medium()).color(c.strong)).truncate()) });
        controls::hint(&mut u, if name == ip { "" } else { ip });
        let now = if !running { ("Stopped".into(), c.muted) } else if down { (w["outages"][0][0].as_i64().map_or("No answer".into(), |t| format!("Gone, {}", since(t))), c.danger) } else { match w["last"]["ms"].as_f64() { Some(m) => (millis(m as f32), c.strong), None if w["last"].is_null() => ("...".into(), c.muted), None => ("Lost one".into(), c.warn) } };
        u.label(RichText::new(now.0).font(FontId::new(20.0, semibold())).color(now.1));
        // Right: buttons.
        let tools = sizes().control * 2.0 + 18.0;
        let mut b = ui.new_child(egui::UiBuilder::new().id_salt(("watch tools", id)).max_rect(Rect::from_min_max(pos2(r.right() - tools, r.top() + 8.0), pos2(r.right() - 8.0, r.top() + 12.0 + sizes().control))).layout(Layout::right_to_left(Align::Center)));
        if controls::icon_button(&mut b, Icon::Close, "Take off the list").clicked() { self.jobs.start(Todo::Change, cx.run("net", "watch_stop", json!({ "id": id, "forget": true }))) }
        if controls::icon_button(&mut b, if running { Icon::Pause } else { Icon::Play }, if running { "Stop" } else { "Go on" }).clicked() { self.jobs.start(Todo::Change, if running { cx.run("net", "watch_stop", json!({ "id": id })) } else { cx.run("net", "watch_start", json!({ "targets": [target] })) }) }
        // The graph.
        let g = Rect::from_min_max(pos2(left.right() + 16.0 + scaled(SCALE), r.top() + 12.0), pos2(r.right() - tools - 10.0, r.bottom() - 30.0));
        self.graph(ui, g, w);
        // Below it: the numbers.
        let s = &w["stats"];
        let n = |k: &str| s[k].as_f64().map_or("?".into(), |v| millis(v as f32));
        let lost = s["percent"].as_f64();
        let y = r.bottom() - 15.0;
        let out = w["outages"].as_array().map_or(0, Vec::len);
        let facts = [("Average ", n("middle"), c.text), ("Worst ", n("high"), c.text), ("Jitter ", n("jitter"), c.text), ("Lost ", match lost { None => "?".into(), Some(l) if l > 0.0 && l < 0.1 => "<0.1 %".into(), Some(l) => format!("{l:.1} %") }, match lost { Some(l) if l > 1.0 => c.danger, Some(l) if l > 0.0 => c.warn, _ => c.text }), ("Times gone ", out.to_string(), if out > 0 { c.warn } else { c.text })];
        // Under the graph, or from the left edge where that is not wide enough.
        let all: f32 = facts.iter().map(|f| room::wide(ui, f.0, small()) + room::wide(ui, &f.1, small()) + 18.0).sum();
        let start = if g.left() + all - 18.0 <= r.right() - 10.0 { g.left() } else { left.left() };
        let mut x = start;
        for (label, v, ink) in facts {
            let a = ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, label, small(), c.muted);
            let b = ui.painter().text(pos2(a.right(), y), Align2::LEFT_CENTER, v, small(), ink);
            x = b.right() + 18.0;
        }
        if out > 0 {
            let rest = Rect::from_min_max(pos2(start, y - 9.0), pos2(x, y + 9.0));
            ui.interact(rest, ui.scope_id().with(("outages", id)), Sense::hover()).on_hover_ui(|ui| for o in w["outages"].as_array().into_iter().flatten().take(12) { let a = o[0].as_i64().unwrap_or(0); ui.label(match o[1].as_i64() { Some(b) => format!("{}, for {}", clock(a), length(b - a)), None => format!("{}, and still gone", clock(a)) }); });
        }
        let _ = go;
    }
    fn graph(&self, ui: &mut Ui, g: Rect, w: &Value) {
        let c = colors();
        let p = ui.painter_at(g.expand2(vec2(1.0, 1.0)));
        p.rect_filled(g, CornerRadius::same(4), c.input);
        let points = w["points"].as_array().cloned().unwrap_or_default();
        let since = self.data["since"].as_i64().unwrap_or(0);
        let span = (self.minutes.max(5) * 60_000) as f32;
        let x = |t: i64| g.left() + ((t - since) as f32 / span).clamp(0.0, 1.0) * g.width();
        let top = points.iter().filter_map(|p| p[1].as_f64()).fold(0.0, f64::max) as f32;
        // A round number a bit above the worst answer.
        let top = [2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 3000.0].into_iter().find(|t| *t >= top * 1.1).unwrap_or(5000.0);
        let y = |ms: f32| g.bottom() - 3.0 - (ms / top).min(1.0) * (g.height() - 8.0);
        p.hline(g.x_range(), y(top / 2.0), Stroke::new(1.0, c.line.gamma_multiply(0.6)));
        // The scale stands beside the graph: inside it a line or a red bar would cover it.
        for (ms, text) in [(top, format!("{top:.0} ms")), (top / 2.0, format!("{}", top / 2.0)), (0.0, "0".into())] { ui.painter().text(pos2(g.left() - 7.0, y(ms).clamp(g.top() + 5.0, g.bottom() - 5.0)), Align2::RIGHT_CENTER, text, small(), c.muted); }
        let every = w["every"].as_f64().unwrap_or(1000.0) as f32;
        let gap = gap(every, span);
        for (from, to, all) in bars(&points, every, gap, &x, g.width() / span) {
            p.rect_filled(Rect::from_min_max(pos2(from, g.top()), pos2(to.min(g.right()), g.bottom())), 0, c.danger.gamma_multiply(if all { 0.55 } else { 0.25 }));
        }
        let mut line: Vec<Pos2> = vec![];
        let mut last = 0;
        let flush = |line: &mut Vec<Pos2>| { let l = std::mem::take(line); match l.len() { 0 => {} 1 => { p.circle_filled(l[0], 1.5, c.accent); } _ => { p.add(Shape::line(l, Stroke::new(1.5, c.accent))); } } };
        for q in &points {
            let t = q[0].as_i64().unwrap_or(0);
            if t - last > gap { flush(&mut line) }
            last = t;
            match q[1].as_f64() { Some(m) => line.push(pos2(x(t), y(m as f32))), None => flush(&mut line) }
        }
        flush(&mut line);
        if let Some(at) = ui.ctx().pointer_hover_pos().filter(|p| g.contains(*p)) {
            let t = since + ((at.x - g.left()) / g.width() * span) as i64;
            if let Some(q) = points.iter().min_by_key(|q| (q[0].as_i64().unwrap_or(0) - t).abs()).filter(|q| (q[0].as_i64().unwrap_or(0) - t).abs() < gap.max(3000)) {
                p.vline(at.x, g.y_range(), Stroke::new(1.0, c.line_strong));
                let text = format!("{}  {}", clock(q[0].as_i64().unwrap_or(0)), q[1].as_f64().map_or("no answer".into(), |m| millis(m as f32)));
                let right = at.x > g.center().x;
                let t = p.layout_no_wrap(text, small(), c.strong);
                let at = pos2(if right { at.x - t.size().x - 10.0 } else { at.x + 10.0 }, g.top() + 4.0);
                p.rect_filled(Rect::from_min_size(at - vec2(4.0, 2.0), t.size() + vec2(8.0, 4.0)), CornerRadius::same(3), c.window);
                p.galley(at, t, c.strong);
            }
        }
    }

    fn route(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List) {
        let busy = self.jobs.running(|t| matches!(t, Todo::Trace));
        let starting = self.jobs.running(|t| matches!(t, Todo::Keep));
        let keeps = self.kept["running"] == true;
        // Once at the start, too: it may run since this page was open before.
        if self.keep_at.is_none_or(|t| keeps && t.elapsed() > Duration::from_millis(950)) && !starting && !busy { self.keep_at = Some(Instant::now()); self.jobs.start(Todo::Kept, cx.run("net", "way", json!({}))) }
        let mut keep = None;
        controls::toolbar(ui, |ui| {
            let r = room::first(controls::field(ui, &mut self.way_to, "Address or name", 220.0), &self.way_to);
            let ok = !self.way_to.trim().is_empty() && !busy;
            if (controls::button_with(ui, Icon::Play, "Find the route", controls::Tone::Primary, ok, "Type an address first").clicked() || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) && ok { self.start_trace(cx) }
            if keeps { if controls::button(ui, Icon::Stop, "Stop measuring").clicked() { keep = Some(false) } }
            else if controls::button_with(ui, Icon::Refresh, "Keep measuring", controls::Tone::Normal, ok && !starting, "Type an address first").on_hover_text("Asks every step once a second, and shows where answers get lost").clicked() { keep = Some(true) }
            if busy || starting { states::busy(ui) }
        });
        if let Some(on) = keep { self.jobs.start(Todo::Keep, if on { cx.run("net", "way_start", json!({ "target": self.way_to.trim() })) } else { cx.run("net", "way_stop", json!({})) }) }
        if self.kept["steps"].as_array().is_some_and(|s| !s.is_empty()) { return self.measured(ui, list) }
        if hops_wait(starting, &self.way, &self.steps) { return states::loading(ui, "Finding the way...") }
        let hops = match &self.way { Some(Ok(v)) => v["hops"].as_array().cloned().unwrap_or_default(), _ => self.steps.clone() };
        if hops.is_empty() && !busy { if let Some(Err(e)) = &self.way { controls::padded(ui, |ui| states::note(ui, Icon::Error, e)); } else { states::empty(ui, Icon::Hub, "The route to an address", "Every router on the way, with its answer time. It shows where a connection stops.") } return }
        let way = self.way.clone();
        scroll(ui, "route", |ui| controls::padded(ui, |ui| {
            let c = colors();
            let worst = hops.iter().flat_map(|h| h["ms"].as_array().cloned().unwrap_or_default()).filter_map(|m| m.as_f64()).fold(1.0, f64::max);
            for (i, h) in hops.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
                // The steps hang together: no space between the rows.
                ui.add_space(-ui.spacing().item_spacing.y);
                let p = ui.painter();
                let who = h["addresses"][0].as_str();
                let x = r.left() + 16.0;
                if i > 0 { p.vline(x, r.top()..=r.center().y - 11.0, Stroke::new(1.5, c.line_strong)); }
                if i + 1 < hops.len() { p.vline(x, r.center().y + 11.0..=r.bottom(), Stroke::new(1.5, c.line_strong)); }
                p.circle(pos2(x, r.center().y), 11.0, c.raised, Stroke::new(1.0, if who.is_some() { c.accent } else { c.line_strong }));
                p.text(pos2(x, r.center().y), Align2::CENTER_CENTER, h["hop"].to_string(), small(), c.text);
                let name = h["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string).or_else(|| who.and_then(|w| list.at(w)).map(|d| d.label()));
                let main = match (who, &name) { (None, _) => "Does not answer (that alone is not a fault)".to_string(), (Some(w), None) => w.into(), (_, Some(n)) => n.clone() };
                p.text(pos2(x + 26.0, r.center().y - if name.is_some() { 8.0 } else { 0.0 }), Align2::LEFT_CENTER, main, body_medium(), if who.is_some() { c.strong } else { c.muted });
                if name.is_some() { p.text(pos2(x + 26.0, r.center().y + 9.0), Align2::LEFT_CENTER, who.unwrap_or(""), mono(), c.muted); }
                let ms: Vec<f64> = h["ms"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
                if !ms.is_empty() {
                    let mid = ms.iter().sum::<f64>() / ms.len() as f64;
                    let bar = Rect::from_min_size(pos2(r.right() - 260.0, r.center().y - 3.0), vec2(170.0, 6.0));
                    p.rect_filled(bar, CornerRadius::same(3), c.raised);
                    p.rect_filled(Rect::from_min_size(bar.min, vec2((mid / worst) as f32 * 170.0, 6.0).max(vec2(3.0, 6.0))), CornerRadius::same(3), c.accent);
                    p.text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, millis(mid as f32), kit::theme::body(), c.text);
                }
                if h["refused"] == true { p.text(pos2(r.right() - 280.0, r.center().y), Align2::RIGHT_CENTER, "cannot get further", small(), c.danger); }
            }
            ui.add_space(16.0);
            match &way { Some(Ok(v)) if v["arrived"] == true => states::note(ui, Icon::Ok, &arrives(hops.len())), Some(Ok(_)) => states::note(ui, Icon::Warning, "It does not arrive, or the target does not answer a ping. Everything after the last step here is not known."), Some(Err(e)) => states::note(ui, Icon::Error, e), None => {} }
        }));
    }

    /// Every step with its loss: a step in the middle that loses some while the ones after it lose none is only lazy.
    fn measured(&mut self, ui: &mut Ui, list: &List) {
        let c = colors();
        let steps = self.kept["steps"].as_array().cloned().unwrap_or_default();
        let rounds = self.kept["rounds"].as_u64().unwrap_or(0);
        scroll(ui, "way", |ui| controls::padded(ui, |ui| {
            controls::hint(ui, &format!("{} {} times, every step", if self.kept["running"] == true { "Asked so far:" } else { "Stopped. Asked:" }, rounds));
            ui.add_space(4.0);
            egui::Grid::new("way steps").striped(true).num_columns(7).spacing(vec2(18.0, 8.0)).show(ui, |ui| {
                for t in ["Step", "Who", "Lost", "Last", "Average", "Worst"] { ui.label(RichText::new(t).font(small()).color(c.muted)); }
                ui.end_row();
                for s in &steps {
                    let who = s["addresses"][0].as_str().unwrap_or("");
                    let name = s["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string).or_else(|| list.at(who).map(|d| d.label())).unwrap_or_default();
                    let (sent, lost) = (s["sent"].as_u64().unwrap_or(0), s["lost"].as_u64().unwrap_or(0));
                    let silent = sent > 0 && sent == lost;
                    ui.label(RichText::new(s["hop"].to_string()).color(c.muted));
                    ui.set_min_width(200.0);
                    ui.label(RichText::new(if who.is_empty() { "Does not answer (that alone is not a fault)".into() } else if name.is_empty() || name == who { who.to_string() } else { format!("{name}  {who}") }).color(if silent { c.muted } else { c.strong }));
                    let part = if sent == 0 { 0.0 } else { lost as f64 * 100.0 / sent as f64 };
                    ui.label(RichText::new(if sent == 0 { "...".into() } else if silent { "all".into() } else { format!("{part:.0} %") }).color(if silent || sent == 0 { c.muted } else if part >= 5.0 { c.danger } else if lost > 0 { c.warn } else { c.ok }));
                    for k in ["last", "average", "worst"] { ui.label(s[k].as_f64().map_or(String::new(), |m| millis(m as f32))); }
                    ui.end_row();
                }
            });
            ui.add_space(12.0);
            let lossy = |s: &Value| s["lost"].as_u64().unwrap_or(0) * 20 >= s["sent"].as_u64().unwrap_or(0).max(1);
            let end = steps.last().is_some_and(lossy);
            if rounds < 5 { controls::hint(ui, "After some seconds it says here where answers get lost."); }
            else if self.kept["arrived"] != true { states::note(ui, Icon::Warning, "The target itself does not answer a ping, so loss at the end is not known.") }
            else if !end { states::note(ui, Icon::Ok, "Hardly anything gets lost up to the target. A step in the middle that loses some only answers when it has time.") }
            else {
                // The first step from where all the later ones lose, too.
                let from = steps.len() - steps.iter().rev().take_while(|s| lossy(s)).count();
                let at = steps[from]["addresses"][0].as_str().unwrap_or("a step that does not answer").to_string();
                states::note(ui, Icon::Error, &format!("Answers get lost from step {} on ({at}). The fault is there or just before it.", from + 1))
            }
        }));
    }

    fn dns(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.kind.is_empty() { self.kind = "A".into() }
        let busy = self.jobs.running(|t| matches!(t, Todo::Dns));
        controls::toolbar(ui, |ui| {
            let k = squeeze(ui, 550.0, 140.0);
            let r = room::first(controls::field(ui, &mut self.name, "Name or address", 220.0 * k), &self.name);
            controls::choice(ui, "Kind", &mut self.kind, &[("A".to_string(), "Address (A)"), ("AAAA".into(), "IPv6 (AAAA)"), ("CNAME".into(), "Alias (CNAME)"), ("MX".into(), "Mail (MX)"), ("TXT".into(), "Text (TXT)"), ("NS".into(), "Name server (NS)"), ("SRV".into(), "Service (SRV)"), ("SOA".into(), "Zone (SOA)")], 150.0 * k);
            room::field(ui, &mut self.server, "Server (this computer's)", "Server", 180.0 * k);
            let ok = !self.name.trim().is_empty() && !busy;
            if (controls::button_with(ui, Icon::Search, "Look up", controls::Tone::Primary, ok, "Type a name first").clicked() || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) && ok {
                let servers: Vec<&str> = self.server.split([',', ' ']).filter(|s| !s.is_empty()).collect();
                self.names = None;
                self.jobs.start(Todo::Dns, cx.run("net", "dns", json!({ "name": self.name.trim(), "type": self.kind, "servers": servers })));
            }
            if busy { states::busy(ui) }
        });
        match &self.names {
            None => if !busy { states::empty(ui, Icon::Search, "Look a name up", "Every name server is asked on its own, so a wrong or slow one shows. An address gives its name.") },
            Some(Err(e)) => { controls::padded(ui, |ui| states::note(ui, Icon::Error, e)); }
            Some(Ok(v)) => scroll(ui, "names", |ui| controls::padded(ui, |ui| { if let Some(n) = v["note"].as_str() { states::note(ui, Icon::Warning, n); ui.add_space(8.0) } for a in v["answers"].as_array().into_iter().flatten() {
                let server = a["server"].as_str().unwrap_or("");
                let who = a["who"].as_str().filter(|w| !w.is_empty()).map_or(String::new(), |w| format!("   {w}"));
                controls::card(ui, &format!("{server}{who}{}", a["ms"].as_f64().map_or(String::new(), |m| format!("   {}", crate::list::whole(m)))), |ui| {
                    if let Some(e) = a["error"].as_str() { ui.label(RichText::new(e).color(colors().warn)); return }
                    let all = a["records"].as_array().cloned().unwrap_or_default();
                    if all.is_empty() { ui.label(RichText::new(if a["code"].as_str().unwrap_or("").contains("Non-Existent") { "It says this name does not exist." } else { "It has no answer of this kind." }).color(colors().muted)); }
                    for r in all { ui.horizontal(|ui| { controls::badge(ui, r["type"].as_str().unwrap_or(""), colors().info); controls::code(ui, r["value"].as_str().unwrap_or("")); controls::hint(ui, &format!("kept for {}", length(r["ttl"].as_i64().unwrap_or(0) * 1000))); }); }
                });
                ui.add_space(8.0);
            } })),
        }
    }
}

/// Two points with more time than this between them do not belong together: nobody asked then.
/// A ping without an answer takes a second, however often the others are asked.
fn gap(every: f32, span: f32) -> i64 { (every.max(1000.0) * 3.5).max(span / 700.0 * 3.0) as i64 }
/// The times without an answer, each as one bar: from, to, and whether nothing at all came.
/// `per_ms` is how wide a millisecond is.
fn bars(points: &[Value], every: f32, gap: i64, x: &impl Fn(i64) -> f32, per_ms: f32) -> Vec<(f32, f32, bool)> {
    let at = |q: &Value| q[0].as_i64().unwrap_or(0);
    let lost = |q: &Value| q[2].as_i64().unwrap_or(0) > 0;
    let mut v: Vec<(f32, f32, bool)> = vec![];
    for (i, q) in points.iter().enumerate().filter(|(_, q)| lost(q)) {
        let (from, all) = (x(at(q)), q[1].is_null());
        // Up to the next one, or a long time without an answer would be many stripes.
        let to = match points.get(i + 1).filter(|n| at(n) - at(q) <= gap) {
            Some(n) if lost(n) => x(at(n)),
            Some(n) => x(at(n)).max(from + 2.0),
            None => from + (every.max(1000.0) * q[3].as_f64().unwrap_or(1.0) as f32 * per_ms).max(2.0),
        };
        match v.last_mut() { Some(b) if b.2 == all && b.1 >= from - 0.01 => b.1 = to, _ => v.push((from, to, all)) }
    }
    v
}

fn hops_wait(starting: bool, way: &Option<Result<Value, String>>, steps: &[Value]) -> bool { starting && way.is_none() && steps.is_empty() }
fn arrives(steps: usize) -> String { if steps < 2 { "It is on this network: no router stands between.".into() } else { format!("It arrives after {steps} steps.") } }
pub fn length(ms: i64) -> String { match ms / 1000 { s @ ..120 => format!("{s} s"), s @ 120..7200 => format!("{} min", s / 60), s @ 7200..172_800 => format!("{} h", s / 3600), s => format!("{} days", s / 86400) } }
fn since(t: i64) -> String { length(chrono::Utc::now().timestamp_millis() - t) }

#[cfg(test)]
mod tests {
    use super::*;
    const SPAN: f32 = 300_000.0;
    /// One pixel is a third of a second.
    fn drawn(points: &[Value], every: f32) -> Vec<(f32, f32, bool)> { bars(points, every, gap(every, SPAN), &|t| t as f32 * 0.003, 0.003) }

    #[test]
    fn a_time_without_an_answer_is_one_bar() {
        // Asked every second: each one is a little late, and the last one is not over yet.
        let mut p: Vec<Value> = (0..40).map(|i| json!([i * 1003, null, 1, 1])).collect();
        let one = drawn(&p, 1000.0);
        assert_eq!((one.len(), one[0].0, one[0].2), (1, 0.0, true));
        assert!((one[0].1 - 40.0 * 3.0).abs() < 1.0, "{one:?}");
        // It answers again: the bar ends there.
        p.push(json!([40 * 1003, 2.5, 0, 1]));
        assert_eq!(drawn(&p, 1000.0), [(0.0, 40.0 * 1003.0 * 0.003, true)]);
        // Asked five times a second. Waiting for an answer that does not come still takes a whole one.
        let p: Vec<Value> = (0..40).map(|i| json!([i * 1001, null, 1, 1])).collect();
        assert_eq!(drawn(&p, 200.0).len(), 1);
    }
    #[test]
    fn what_does_not_belong_together_stays_apart() {
        // A single one can be seen, also where a second is much less than a pixel.
        let day = bars(&[json!([0, 1.0, 0, 1]), json!([1000, null, 1, 1]), json!([2000, 1.0, 0, 1])], 1000.0, gap(1000.0, 86_400_000.0), &|t| t as f32 * 0.00001, 0.00001);
        assert_eq!(day.len(), 1);
        assert!(day[0].1 - day[0].0 >= 2.0);
        // Some answers of a part were lost: that is not the same as all of them, and neither is over the other.
        let some = drawn(&[json!([0, null, 6, 6]), json!([3000, 4.0, 2, 6]), json!([6000, 4.0, 0, 6])], 1000.0);
        assert_eq!(some, [(0.0, 9.0, true), (9.0, 18.0, false)]);
        // Nobody asked for a minute: not known, so no bar.
        let two = drawn(&[json!([0, null, 1, 1]), json!([60_000, null, 1, 1])], 1000.0);
        assert_eq!(two, [(0.0, 3.0, true), (180.0, 183.0, true)]);
    }
}
