//! How fast: the internet line, or the way to another computer.
use crate::list::{List, ago, kind_icon, millis};
use crate::room::{self, Chip, chips, scaled, squeeze};
use crate::rows::{Rows, renew};
use crate::terminal::bytes;
use crate::wifi::tip;
use crate::{Go, words};
use area::{Cx, Job, Jobs, Value, json};
use egui::{Align2, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use kit::theme::{body, body_medium, medium, semibold, small};
use kit::{Column, Icon, Table, colors, controls, scroll, states};
use serde::Deserialize;
use std::time::{Duration, Instant};

const COLS: &[&[Column]] = {
    const AT: Column = Column::new("at", "When", 172.0).unsorted();
    const TO: Column = Column::new("to", "To", 180.0).grow();
    const DOWN: Column = Column::new("down", "Received", 110.0).right();
    const UP: Column = Column::new("up", "Sent", 110.0).right();
    &[&[AT, TO, DOWN, UP, Column::new("ping", "Answers in", 96.0).right(), Column::new("over", "Over", 190.0)], &[AT, TO, DOWN, UP]]
};
/// The most that goes each way in one test, in MB.
const MOST: u64 = 400;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Way { mbps: f64, bytes: u64, points: Vec<(f32, f32)> }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Outcome { at: i64, kind: String, to: String, down: Option<Way>, up: Option<Way>, ping: Option<f32>, loaded: Option<f32>, over: String, link: Option<u64>, note: String }
/// A test that runs now, as far as it is.
#[derive(Default)]
struct Live { phase: String, of: f32, down: Vec<(f32, f32)>, up: Vec<(f32, f32)> }
enum Todo { Test, Stop, Serve }

#[derive(Default)]
pub struct Speed { other: bool, to: String, jobs: Jobs<Todo>, all: Vec<Outcome>, loaded: bool, reading: Option<Job>, live: Option<Live>, error: Option<String>, table: Table, cols: Vec<&'static str>, serving: Value, asking: Option<Job>, asked: Option<Instant>, /** Which computers take a test now, and which do not. */ ready: Option<Value>, looking: Option<Job> }

/// "186 Mb/s", "1.24 Gb/s": number and unit apart, the number is drawn large.
fn rate(mbps: f64) -> (String, &'static str) { match mbps { ..10.0 => (format!("{mbps:.1}"), "Mb/s"), 10.0..1000.0 => (format!("{mbps:.0}"), "Mb/s"), 1000.0..10_000.0 => (format!("{:.2}", mbps / 1000.0), "Gb/s"), _ => (format!("{:.1}", mbps / 1000.0), "Gb/s") } }
fn ms(v: Option<f32>) -> String { v.map_or("Not known".into(), |v| millis(v)) }

impl Speed {
    pub fn count(&self) -> usize { self.service().is_some() as usize }
    fn service(&self) -> Option<&Value> { self.serving["services"].as_array()?.iter().find(|s| s["kind"] == "speed") }
    pub fn other_house(&mut self) { (self.all, self.loaded, self.reading, self.error) = Default::default(); self.ready = None; self.table.selected.clear() }
    pub fn to(&mut self, ip: &str) { (self.other, self.to) = (true, ip.into()) }
    pub fn step(&mut self, v: &Value) {
        let Some(l) = &mut self.live else { return };
        l.phase = v["phase"].as_str().unwrap_or("").into();
        l.of = v["of"].as_f64().unwrap_or(0.0) as f32;
        let p = (v["t"].as_f64().unwrap_or(0.0) as f32, v["mbps"].as_f64().unwrap_or(0.0) as f32);
        match l.phase.as_str() { "down" => l.down.push(p), "up" => l.up.push(p), _ => {} }
    }
    fn start(&mut self, cx: &Cx) {
        (self.error, self.live) = (None, Some(Live { phase: "ping".into(), ..Default::default() }));
        self.table.selected.clear();
        self.jobs.start(Todo::Test, cx.run("net", "speed_test", if self.other { json!({ "to": self.to.trim() }) } else { json!({ "to": "internet", "megabytes": MOST }) }));
    }

    /// The other computers are asked again.
    fn look(&mut self, cx: &Cx) { self.looking = Some(cx.run("net", "speed_partners", json!({}))) }
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        for (t, r) in self.jobs.done() {
            match (t, r) {
                (Todo::Test, Ok(v)) => { self.live = None; if let Ok(o) = serde_json::from_value(v) { self.all.insert(0, o) } }
                (Todo::Test, Err(e)) => { self.live = None; if e.code != "stopped" { self.error = Some(e.message) } }
                (Todo::Serve, r) => { self.asked = None; if let Err(e) = r { cx.error(&e) } }
                (Todo::Stop, _) => {}
            }
        }
        if let Some(r) = self.reading.as_mut().and_then(|j| j.take()) { self.reading = None; if let Ok(v) = r { self.all = serde_json::from_value(v["results"].clone()).unwrap_or_default() } }
        if !self.loaded { self.loaded = true; self.reading = Some(cx.run("net", "speeds", json!({}))) }
        if let Some(r) = self.asking.as_mut().and_then(|j| j.take()) { self.asking = None; if let Ok(v) = r { self.serving = v } }
        if self.other && self.asking.is_none() && self.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) { self.asked = Some(Instant::now()); self.asking = Some(cx.run("net", "services", json!({}))) }
        if let Some(r) = self.looking.as_mut().and_then(|j| j.take()) { self.looking = None; self.ready = r.ok() }
        if self.other && self.ready.is_none() && self.looking.is_none() && !list.status.running && list.loaded { self.look(cx) }
        if self.live.is_some() || self.other { ui.ctx().request_repaint_after(Duration::from_millis(250)) }

        controls::pane_title(ui, "Speed", |_| {});
        let about = if self.other { &words::BETWEEN } else { &words::SPEED };
        if self.live.is_some() || self.all.iter().any(|o| (o.kind == "computer") == self.other) { crate::words::line(ui, about) }
        // The line above comes and goes; the field in which somebody types stays the same field.
        crate::steady(ui, "speed", |ui| self.body(ui, cx, list, about, go));
    }
    fn body(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, about: &kit::About, go: &mut Option<Go>) {
        let running = self.live.is_some();
        let mut there = true;
        let mut help = String::new();
        controls::toolbar(ui, |ui| {
            if controls::segments(ui, &mut self.other, &[(false, "Internet"), (true, "Another computer")]) { self.error = None; self.table.selected.clear() }
            let mut go = false;
            help = if self.other { "Fills the network for about 20 seconds.".to_string() } else { format!("Moves up to {MOST} MB each way. It never runs by itself.") };
            if self.other { let w = 220.0 * squeeze(ui, 220.0, scaled(150.0)); let r = room::field(ui, &mut self.to, "Address of the other computer", "Its address", w); go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) }
            let ok = !self.other || !self.to.trim().is_empty();
            if running { if controls::danger(ui, Icon::Stop, "Stop").clicked() { self.jobs.start(Todo::Stop, cx.run("net", "speed_stop", json!({}))) } }
            else if controls::button_with(ui, Icon::Play, "Start the test", controls::Tone::Primary, ok, "Type the address of the other computer first").clicked() || go && ok { self.start(cx) }
            there = room::help(ui, &help);
        });
        if !there { room::line(ui, None, &help) }
        if self.other { self.other_side(ui, cx, list, go) }
        if let Some(e) = &self.error { let e = e.clone(); controls::padded(ui, |ui| states::note(ui, Icon::Error, &e)); }

        let kind = if self.other { "computer" } else { "internet" };
        let mine: Vec<usize> = (0..self.all.len()).filter(|i| self.all[*i].kind == kind).collect();
        let shown = self.table.one().and_then(|id| mine.iter().copied().find(|i| self.all[*i].at == id)).or(mine.first().copied());
        if self.live.is_none() && shown.is_none() {
            if self.error.is_none() { about.fill(ui, &[]); }
            return;
        }
        let o = shown.map(|i| self.all[i].clone()).unwrap_or_default();
        scroll(ui, "speed", |ui| {
            controls::padded(ui, |ui| {
                let names = if self.other { ("From the other computer", "To the other computer") } else { ("Download", "Upload") };
                let gap = 12.0;
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 236.0), Sense::hover());
                let half = (r.width() - gap) / 2.0;
                let boxes = [Rect::from_min_size(r.min, vec2(half, r.height())), Rect::from_min_size(pos2(r.left() + half + gap, r.top()), vec2(half, r.height()))];
                match &self.live {
                    Some(l) => { for (b, name, icon, p, phase) in [(boxes[0], names.0, Icon::Download, &l.down, "down"), (boxes[1], names.1, Icon::Upload, &l.up, "up")] { panel(ui, b, name, icon, p.last().map(|p| p.1 as f64), p, l.of, if l.phase == phase { State::Now } else if p.is_empty() { State::Later } else { State::Done }) } }
                    None => for (b, name, icon, w) in [(boxes[0], names.0, Icon::Download, &o.down), (boxes[1], names.1, Icon::Upload, &o.up)] { match w { Some(w) => panel(ui, b, name, icon, Some(w.mbps), &w.points, 0.0, State::Done), None => panel(ui, b, name, icon, None, &[], 0.0, State::Done) } },
                }
                ui.add_space(10.0);
                if let Some(l) = &self.live { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, match l.phase.as_str() { "down" => "Receiving...", "up" => "Sending...", _ => "Measuring how fast it answers..." }); }); return }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let moved = o.down.as_ref().map_or(0, |w| w.bytes) + o.up.as_ref().map_or(0, |w| w.bytes);
                    let mut facts = vec![("Answers in", ms(o.ping))];
                    if !self.other { facts.push(("while the line is full", ms(o.loaded))) }
                    facts.extend([("Moved", bytes(moved)), ("Over", if o.over.is_empty() { "Not known".into() } else { format!("{}{}", o.over, o.link.map_or(String::new(), |l| format!(", {} {}", rate(l as f64).0, rate(l as f64).1))) }), ("To", o.to.clone()), ("Measured", ago(o.at))]);
                    for (k, v) in facts {
                        // A word and its number stay together, and nothing reaches over the edge.
                        if ui.available_size_before_wrap().x < room::wide(ui, k, small()) + room::wide(ui, &v, body()) + 8.0 { ui.end_row() }
                        controls::hint(ui, k);
                        ui.label(RichText::new(v).color(colors().strong));
                        if ui.available_size_before_wrap().x > 20.0 { ui.add_space(12.0) }
                    }
                });
                for (icon, text) in says(&o) { ui.add_space(4.0); states::note(ui, icon, &text) }
                if mine.len() > 1 { ui.add_space(6.0); controls::heading(ui, "Tests of this job"); }
            });
            if self.live.is_some() || mine.len() < 2 { return }
            let all = &self.all;
            let way = |w: &Option<Way>| w.as_ref().map_or("Not measured".to_string(), |w| if w.mbps < 10.0 { format!("{:.1} Mb/s", w.mbps) } else { format!("{:.0} Mb/s", w.mbps) });
            let cols = Rows::fit(ui.available_width(), COLS);
            renew(&mut self.table, &mut self.cols, &cols);
            self.table.view(&cols, mine.len(), |r| all[mine[r]].at).icon(|_| (Icon::Gauge, Some(colors().muted)))
                .text(|r, k| { let o = &all[mine[r]]; match cols[k].key { "at" => ago(o.at).into(), "to" => o.to.as_str().into(), "down" => way(&o.down).into(), "up" => way(&o.up).into(), "ping" => ms(o.ping).into(), _ => o.over.as_str().into() } })
                .single().show(ui);
        });
    }

    fn other_side(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        // Only those that take a test right now: the others would only give an error.
        let names = |k: &str| self.ready.iter().flat_map(|v| v[k].as_array().into_iter().flatten()).filter_map(|d| Some((d["name"].as_str()?.to_string(), d["address"].as_str()?.to_string()))).collect::<Vec<_>>();
        let (ready, not) = (names("ready"), names("not"));
        if self.live.is_none() && let Some(v) = &self.ready {
            let mut again = false;
            let words = if v["asked"] == 0 { "No other computer is in the device list." } else { "No computer in the list takes a test right now." };
            controls::toolbar(ui, |ui| {
                if ready.is_empty() { Icon::Info.show_with(ui, 14.0, colors().info); controls::hint(ui, words); } else { controls::hint(ui, "Ready for a test"); }
                if self.looking.is_some() { states::busy(ui) } else if controls::button(ui, Icon::Refresh, "Look again").clicked() { again = true }
                if list.rows.is_empty() && controls::button(ui, Icon::Search, "Scan the network").clicked() { *go = Some(Go::Scan) }
                let all: Vec<Chip> = ready.iter().map(|(text, ip)| Chip { icon: kind_icon("computer"), text: text.clone(), count: 0, on: *ip == self.to, ink: colors().accent, hint: ip.clone() }).collect();
                if let Some(i) = chips(ui, &all, usize::MAX, 0.0) { self.to = all[i].hint.clone() }
            });
            if ready.is_empty() {
                let who = if not.is_empty() { "the other computer".to_string() } else { not.iter().take(4).map(|n| n.0.as_str()).collect::<Vec<_>>().join(" or ") };
                room::line(ui, None, &format!("To switch it on: on {who} open this program, Network, Speed, \"Another computer\", and switch on \"Let other computers test against this one\". Without this program there: start iperf3 -s."));
            }
            if again { self.look(cx) }
        } else if self.looking.is_some() { controls::toolbar(ui, |ui| { states::busy(ui); controls::hint(ui, "Asking which computers take a test..."); }) }
        let on = self.service().cloned();
        let mut below = None;
        controls::toolbar(ui, |ui| {
            let mut want = on.is_some();
            if controls::switch(ui, &mut want, "Let other computers test against this one").changed() { self.jobs.start(Todo::Serve, match &on { Some(s) => cx.run("net", "service_stop", json!({ "id": s["id"] })), None => cx.run("net", "speed_serve", json!({})) }) }
            if let Some(s) = &on {
                let here: Vec<&str> = s["addresses"].as_array().into_iter().flatten().filter_map(|a| a.as_str()?.split(':').next()).collect();
                let (text, here) = ("On the other computer, open this page and type", here.join("  or  "));
                let last = match s["count"].as_u64().unwrap_or(0) { 0 => String::new(), n => format!("{n} tests so far. Last: {}", s["heard"][0]["text"].as_str().unwrap_or("")) };
                if room::wide(ui, text, small()) + room::wide(ui, &here, body_medium()) + room::wide(ui, &last, small()) + 24.0 <= ui.available_width() {
                    controls::hint(ui, text);
                    ui.label(RichText::new(here).font(body_medium()).color(colors().strong));
                    controls::hint(ui, &last);
                } else { below = Some(format!("{text} {here}. {last}")) }
            }
        });
        if let Some(t) = below { room::line(ui, Some((Icon::Info, colors().info)), &t) }
    }
}

/// What the numbers mean, where they mean something.
fn says(o: &Outcome) -> Vec<(Icon, String)> {
    let mut all = vec![];
    if !o.note.is_empty() { all.push((Icon::Warning, o.note.clone())) }
    let best = [&o.down, &o.up].into_iter().flatten().map(|w| w.mbps).fold(0.0, f64::max);
    if let Some(l) = o.link && l > 0 && best > l as f64 * 0.8 { let (n, u) = rate(l as f64); all.push((Icon::Info, format!("The limit here is the link of this computer ({n} {u}). {}", if o.kind == "internet" { "The internet line may be faster." } else if l <= 100 { "A gigabit card with only 100 Mb/s mostly has a bad cable or plug." } else { "The way between the two computers is fine." }))) }
    if let (Some(q), Some(b)) = (o.ping, o.loaded) && b > q + 100.0 { all.push((Icon::Warning, format!("The line answers slowly while it is full: {} in place of {}. Calls and games will stutter while somebody downloads.", ms(Some(b)), ms(Some(q))))) }
    all
}

#[derive(PartialEq)]
enum State { Later, Now, Done }
/// One direction: the number large, and how it went under it.
fn panel(ui: &mut Ui, r: Rect, name: &str, icon: Icon, mbps: Option<f64>, points: &[(f32, f32)], of: f32, state: State) {
    let c = colors();
    let p = ui.painter().clone();
    p.rect(r, CornerRadius::same(7), c.raised, Stroke::new(1.0, if state == State::Now { c.accent } else { c.line }), egui::StrokeKind::Inside);
    icon.paint(&p, pos2(r.left() + 22.0, r.top() + 21.0), 15.0, c.muted);
    p.text(pos2(r.left() + 36.0, r.top() + 21.0), Align2::LEFT_CENTER, name, FontId::new(kit::sizes().font, medium()), c.text);
    let (n, unit) = match mbps { Some(m) => rate(m), None if state == State::Done => ("Not measured".into(), ""), None => ("...".into(), "") };
    let big = p.text(pos2(r.left() + 14.0, r.top() + 56.0), Align2::LEFT_CENTER, &n, FontId::new(if unit.is_empty() { 20.0 } else { 34.0 }, semibold()), if unit.is_empty() { c.muted } else { c.strong });
    p.text(pos2(big.right() + 6.0, big.bottom() - 7.0), Align2::LEFT_BOTTOM, unit, body_medium(), c.muted);
    ui.interact(r, ui.scope_id().with(name), Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name} {n} {unit}")));
    let g = Rect::from_min_max(pos2(r.left() + scaled(72.0), r.top() + 88.0), pos2(r.right() - 14.0, r.bottom() - 26.0));
    p.rect_filled(g, CornerRadius::same(4), c.input);
    let most = points.iter().map(|q| q.1).fold(0.0, f32::max);
    if points.is_empty() || most <= 0.0 { return }
    let step = 10f32.powf((most * 1.05).log10().floor());
    let top = [1.0, 2.0, 3.0, 5.0, 10.0].into_iter().map(|k| k * step).find(|t| *t >= most * 1.05).unwrap_or(most * 1.1);
    let span = of.max(points.last().map_or(1.0, |q| q.0)).max(0.5);
    let y = |v: f32| g.bottom() - 2.0 - (v / top).clamp(0.0, 1.0) * (g.height() - 8.0);
    let x = |t: f32| g.left() + (t / span).clamp(0.0, 1.0) * g.width();
    for v in [top, top / 2.0, 0.0] { if v > 0.0 { p.hline(g.x_range(), y(v), Stroke::new(1.0, c.line.gamma_multiply(0.6))); } let (n, u) = rate(v as f64); p.text(pos2(g.left() - 7.0, y(v).clamp(g.top() + 5.0, g.bottom() - 5.0)), Align2::RIGHT_CENTER, if v == 0.0 { "0".into() } else if v == top { format!("{} {u}", n.trim_end_matches(".00").trim_end_matches(".0")) } else { n.trim_end_matches(".00").trim_end_matches(".0").to_string() }, small(), c.muted); }
    for (t, side) in [(0.0, Align2::LEFT_CENTER), (span, Align2::RIGHT_CENTER)] { p.text(pos2(x(t), g.bottom() + 11.0), side, format!("{:.0} s", t), small(), c.muted); }
    let line: Vec<Pos2> = points.iter().map(|q| pos2(x(q.0), y(q.1))).collect();
    // The area under the line, in strips: the line goes up and down, so it is no convex shape.
    for w in line.windows(2) { p.add(Shape::convex_polygon(vec![w[0], w[1], pos2(w[1].x, g.bottom()), pos2(w[0].x, g.bottom())], c.accent.gamma_multiply(0.14), Stroke::NONE)); }
    p.add(Shape::line(line, Stroke::new(2.0, c.accent)));
    if let Some(m) = ui.ctx().pointer_hover_pos().filter(|m| g.contains(*m)) && let Some(q) = points.iter().min_by(|a, b| (x(a.0) - m.x).abs().total_cmp(&(x(b.0) - m.x).abs())) {
        let at = pos2(x(q.0), y(q.1));
        p.vline(at.x, g.y_range(), Stroke::new(1.0, c.line_strong));
        p.circle(at, 4.0, c.accent, Stroke::new(2.0, c.input));
        let (n, u) = rate(q.1 as f64);
        tip(&p, g, at.x, &format!("after {:.1} s  {n} {u}", q.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn out(kind: &str, down: f64, link: u64, ping: f32, loaded: f32) -> Outcome { Outcome { kind: kind.into(), down: Some(Way { mbps: down, ..Default::default() }), link: Some(link), ping: Some(ping), loaded: Some(loaded), ..Default::default() } }

    #[test]
    fn numbers_for_people() {
        assert_eq!(rate(8.44), ("8.4".into(), "Mb/s"));
        assert_eq!(rate(186.4), ("186".into(), "Mb/s"));
        assert_eq!(rate(1240.0), ("1.24".into(), "Gb/s"));
        assert_eq!(ms(None), "Not known", "no answer time is not 0 ms");
    }
    #[test]
    fn says_what_limits() {
        assert!(says(&out("internet", 186.0, 1000, 12.0, 40.0)).is_empty(), "nothing to say about a good line");
        assert!(says(&out("internet", 94.0, 100, 12.0, 40.0))[0].1.contains("may be faster"));
        assert!(says(&out("computer", 94.0, 100, 1.0, 1.0))[0].1.contains("cable"));
        assert!(says(&out("internet", 50.0, 1000, 12.0, 300.0))[0].1.contains("stutter"));
    }
}
