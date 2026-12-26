//! Wi-Fi: who sends on which channel, how strong over time, and which Zigbee channel is free.
use crate::list::ago;
use crate::room;
use crate::rows::Rows;
use crate::scan::unsure;
use crate::words;
use area::{Cx, Job, json};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use kit::theme::{body_medium, semibold, small};
use kit::{Column, Icon, Size, Table, colors, controls, pane, scroll, split, states};
use serde::Deserialize;
use std::borrow::Cow;
use std::time::{Duration, Instant};

/// Between two looks: the radio leaves its own network for a moment each time.
const PAUSE: Duration = Duration::from_secs(5);
const COLS: &[Column] = &[Column::new("name", "Network", 180.0).grow(), Column::new("dbm", "Strength", 150.0), Column::new("channel", "Channel", 76.0), Column::new("width", "Width", 74.0), Column::new("load", "Busy", 62.0).right(), Column::new("security", "Security", 110.0), Column::new("standard", "Standard", 78.0), Column::new("maker", "Access point", 150.0)];
const NARROW: &[Column] = &[Column::new("name", "Network", 150.0).grow(), Column::new("dbm", "Strength", 150.0), Column::new("channel", "Channel", 76.0), Column::new("load", "Busy", 62.0).right()];
const LEAST: &[Column] = &[Column::new("name", "Network", 170.0).grow(), Column::new("dbm", "Strength", 142.0), Column::new("channel", "Channel", 70.0)];
/// Beside an open network in a small window: names that can be read, and the picture above tells the channel.
const LAST: &[Column] = &[Column::new("name", "Network", 150.0).grow(), Column::new("dbm", "Strength", 142.0)];
/// Weakest and strongest in the pictures, in dBm.
const LOW: f32 = -95.0;
const HIGH: f32 = -25.0;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Radio { id: String, bssid: String, ssid: String, band: String, channel: u32, mhz: u32, width: u32, middle: u32, dbm: i32, security: String, standard: String, load: Option<u32>, devices: Option<u32>, joined: bool, there: bool, seen: i64, maker: String }
impl Radio {
    fn name(&self) -> &str { if self.ssid.is_empty() { "Hidden network" } else { &self.ssid } }
    /// What a column says about it.
    fn says(&self, key: &str) -> Cow<'_, str> {
        match key {
            "name" => self.name().into(),
            "dbm" => format!("{} dBm", self.dbm).into(),
            "channel" => self.channel.to_string().into(),
            "width" => format!("{} MHz", self.width).into(),
            "load" => self.load.map_or("".into(), |l| format!("{l} %").into()),
            "security" => self.security.as_str().into(),
            "standard" => self.standard.as_str().into(),
            "maker" if !self.maker.is_empty() => self.maker.as_str().into(),
            _ => self.bssid.as_str().into(),
        }
    }
    fn row(&self) -> i64 { (self.id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)) >> 8) as i64 }
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Zigbee { channel: u32, mhz: u32, dbm: Option<f32>, level: String, by: Vec<String> }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Answer { adapters: Vec<String>, adapter: String, at: i64, exact: bool, note: String, networks: Vec<Radio>, cleanest: Vec<u32>, zigbee: Vec<Zigbee>, past: Option<Vec<(i64, f32)>> }

#[derive(Default)]
pub struct Wifi { data: Option<Answer>, error: Option<String>, reading: Option<Job>, asked: Option<Instant>, looked: bool, paused: bool, band: Option<&'static str>, adapter: String, table: Table, rows: Rows, order: Vec<String>, /** The network whose line was asked for. */ traced: Option<String>, /** The Zigbee channel of this house, 0: not known. */ house: u32, /** The Zigbee page is wanted. */ look: bool }

impl Wifi {
    pub fn count(&self) -> usize { self.data.as_ref().map_or(0, |d| d.networks.iter().filter(|r| r.there).count()) }
    fn chosen(&self) -> Option<&Radio> { let id = self.table.one()?; self.data.as_ref()?.networks.iter().find(|r| r.row() == id) }
    fn read(&mut self, cx: &Cx, again: bool) {
        self.asked = Some(Instant::now());
        let mut a = json!({ "again": again });
        if !self.adapter.is_empty() { a["adapter"] = json!(self.adapter) }
        if let Some(r) = self.chosen() { a["trace"] = json!(r.id) }
        self.reading = Some(cx.run("net", "wifi", a));
    }
    fn take(&mut self, mut d: Answer) {
        // The strengths move all the time; the rows only when it is worth it.
        let dbm = |id: &str| d.networks.iter().find(|r| r.id == id).map(|r| (r.there, r.dbm)).unwrap_or((false, -200));
        self.order.retain(|id| d.networks.iter().any(|r| r.id == *id));
        for r in &d.networks { if !self.order.contains(&r.id) { self.order.push(r.id.clone()) } }
        for _ in 0..self.order.len() { for i in 1..self.order.len() { let (a, b) = (dbm(&self.order[i - 1]), dbm(&self.order[i])); if (b.0, b.1 - 8) > (a.0, a.1) { self.order.swap(i - 1, i) } } }
        d.networks.sort_by_key(|r| self.order.iter().position(|o| *o == r.id));
        // First the band in use; then what the user picked stays.
        if self.band.is_none() && !d.networks.is_empty() { self.band = Some("2.4") }
        self.adapter = d.adapter.clone();
        self.data = Some(d);
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, job: &str) {
        if let Some(r) = self.reading.as_mut().and_then(|j| j.take()) {
            self.reading = None;
            match r { Ok(v) => { self.error = None; if let Ok(d) = serde_json::from_value(v) { self.take(d) } } Err(e) => self.error = Some(e.message) }
            // The first answer is what the system had heard already: look for real right after it.
            if !self.looked { self.looked = true; self.asked = None } else { self.asked = Some(Instant::now()) }
        }
        if self.reading.is_none() && !self.paused && self.error.is_none() && self.asked.is_none_or(|t| t.elapsed() > PAUSE) { self.read(cx, self.looked) }
        ui.ctx().request_repaint_after(Duration::from_millis(400));
        self.header(ui, cx);
        // Kept with the job: another house has another one.
        let key = format!("net.zigbee.{job}");
        let was = cx.settings.get(&key).and_then(area::Value::as_u64).unwrap_or(0) as u32;
        self.house = was;
        if let Some(e) = self.error.clone() { if states::error(ui, "Wi-Fi could not be read", &e) { self.error = None; self.asked = None } return }
        let Some(d) = self.data.take() else { states::loading(ui, "Listening..."); return };
        if d.networks.is_empty() {
            if self.reading.is_some() && d.note.is_empty() { states::loading(ui, "Listening...") } else { states::empty(ui, Icon::Wifi, if d.note.is_empty() { "No Wi-Fi network was heard" } else { "Wi-Fi is not known here" }, if d.note.is_empty() { "The radio listened and heard nothing. Come closer to an access point." } else { &d.note }) }
            self.data = Some(d);
            return;
        }
        if !d.note.is_empty() { unsure(ui, &d.note) }
        let chosen = self.table.one().and_then(|id| d.networks.iter().find(|r| r.row() == id)).cloned();
        if let Some(r) = chosen {
            let [left, right] = split::columns(ui, "net.wifi", [Size::Rest(340.0), Size::Fixed(344.0, 280.0)]);
            pane(ui, left, |ui| self.main(ui, &d));
            pane(ui, right, |ui| if one(ui, &r, &d) { self.table.selected.clear() });
        } else { self.main(ui, &d) }
        self.data = Some(d);
        if self.house != was { cx.settings.set(&key, self.house) }
        if std::mem::take(&mut self.look) { cx.publish(area::Msg::Show("tools")); cx.publish(area::Msg::Other { to: "tools", what: "open", data: json!("tools.zigbee") }) }
        // The engine knows how strong it was in the last minutes: do not wait for the next round.
        let now = self.chosen().map(|r| r.id.clone());
        if now != self.traced && self.reading.is_none() { let new = now.is_some(); self.traced = now; if new { self.read(cx, false) } }
    }

    fn header(&mut self, ui: &mut Ui, cx: &Cx) {
        let mut look = false;
        controls::pane_title(ui, "Wi-Fi", |ui| {
            if controls::icon_button(ui, if self.paused { Icon::Play } else { Icon::Pause }, if self.paused { "Go on listening" } else { "Stop listening" }).clicked() { self.paused ^= true; look = !self.paused }
            if self.reading.is_some() && self.looked { states::busy(ui) }
            if let Some(d) = &self.data && d.at > 0 { controls::hint(ui, &if self.paused { format!("Stopped. Heard {}", ago(d.at)) } else { "Listening".into() }); }
        });
        words::line(ui, &words::WIFI);
        let Some(d) = &self.data else { return };
        if d.networks.is_empty() { return }
        let n = |b: &str| d.networks.iter().filter(|r| r.band == b && r.there).count();
        let names = [("2.4", format!("2.4 GHz ({})", n("2.4"))), ("5", format!("5 GHz ({})", n("5"))), ("6", format!("6 GHz ({})", n("6")))];
        let mut band = self.band.unwrap_or("2.4");
        let mut other = false;
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut band, &names.each_ref().map(|(b, t)| (*b, t.as_str())));
            if d.adapters.len() > 1 { let all: Vec<(String, &str)> = d.adapters.iter().map(|a| (a.clone(), a.as_str())).collect(); other = controls::choice(ui, "Wi-Fi radio of this computer", &mut self.adapter, &all, 130.0) }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { room::search(ui, &mut self.rows.find, "Search name, maker, address", ui.available_width().min(240.0)); });
        });
        // What was picked in another band is not in the list any more.
        if self.band != Some(band) { self.table.selected.clear() }
        self.band = Some(band);
        if other { self.order.clear(); self.table.selected.clear(); look = true }
        if look { self.read(cx, true) }
    }

    /// Which of the channels is the one of the house, and what that means here.
    fn of_the_house(&mut self, ui: &mut Ui, d: &Answer) {
        let mut below = None;
        controls::toolbar(ui, |ui| {
            controls::hint(ui, "Zigbee channel of this house");
            let names: Vec<String> = d.zigbee.iter().map(|z| z.channel.to_string()).collect();
            let all: Vec<(u32, &str)> = std::iter::once((0, "Not known")).chain(d.zigbee.iter().map(|z| z.channel).zip(names.iter().map(String::as_str))).collect();
            controls::choice(ui, "Zigbee channel of this house", &mut self.house, &all, 100.0);
            if self.house == 0 { let fits = room::wide(ui, "Look it up", small()) + 50.0 <= ui.available_width(); self.look = if fits { controls::button(ui, Icon::Zigbee, "Look it up") } else { controls::icon_button(ui, Icon::Zigbee, "Look it up") }.on_hover_text("Opens the Zigbee page of the open system. Choose the channel here once you know it").clicked() }
            else if let Some((icon, t)) = verdict(d, self.house) { if room::wide(ui, &t, small()) + 24.0 <= ui.available_width() { icon.show(ui); controls::hint(ui, &t); } else { below = Some((icon, t)) } }
        });
        if let Some((icon, t)) = below { room::line(ui, Some((icon, colors().warn)), &t) }
    }
    fn main(&mut self, ui: &mut Ui, d: &Answer) {
        let band = self.band.unwrap_or("2.4");
        let shown: Vec<&Radio> = d.networks.iter().filter(|r| r.band == band).collect();
        let all = ui.available_rect_before_wrap();
        let zigbee = band == "2.4" && !d.zigbee.is_empty();
        let high = (all.height() * 0.36).clamp(150.0, 300.0);
        let (p, _) = ui.allocate_exact_size(vec2(all.width(), high), Sense::hover());
        let plot = Rect::from_min_max(p.min + vec2(room::scaled(58.0), 14.0), p.max - vec2(16.0, 24.0));
        let from_to = match band { "2.4" => (2399.0, 2484.0), "5" => (5160.0, 5895.0), _ => (5935.0, 7125.0) };
        let picked = self.table.one();
        let at = |mhz: f32| plot.left() + (mhz - from_to.0) / (from_to.1 - from_to.0) * plot.width();
        if let Some(id) = picture(ui, plot, &shown, picked, band, &at) { self.table.select(id) }
        if zigbee { strip(ui, d, plot, &at, self.house); self.of_the_house(ui, d) }
        ui.painter().hline(all.x_range(), ui.cursor().top() + 3.0, Stroke::new(1.0, colors().line));
        ui.add_space(4.0);
        let c = colors();
        let dim = |r: &Radio| !r.there;
        let cols = Rows::fit(ui.available_width(), &[COLS, NARROW, LEAST, LAST]);
        self.rows.arrange(&mut self.table, &cols, (0..shown.len()).collect(), &["name", "channel", "security", "standard", "maker", "address"], |i, k| shown[i].says(k));
        let (at, lit) = (&self.rows.order, &self.rows.lit);
        let shown = |r: usize| shown[at[r]];
        let out = self.table.view(&cols, at.len(), |r| shown(r).row())
            .icon(|r| (Icon::Wifi, Some(if dim(shown(r)) { c.faint } else if shown(r).joined { c.accent } else { c.muted })))
            .tone(|r| dim(shown(r)).then_some(c.muted))
            .text(|r, k| shown(r).says(cols[k].key))
            .cell(|ui, r, k| {
                let x = shown(r);
                // A selected row has its own background, and one ink for everything on it.
                let lit = lit.contains(&x.row());
                let ink = |usual: Color32| if lit { c.select_text } else { usual };
                match cols[k].key {
                    "name" if x.joined || dim(x) => { ui.spacing_mut().item_spacing.x = 7.0; ui.label(RichText::new(x.name()).color(ink(if dim(x) { c.muted } else { c.strong }))); if dim(x) { controls::badge(ui, "Not heard now", ink(c.warn)) } else { controls::badge(ui, "Joined", ink(c.info)) }; true }
                    "dbm" => { strength(ui, x.dbm, dim(x), lit); true }
                    _ => false,
                }
            })
            .single()
            .empty("No network was heard in this band")
            .show(ui);
        self.rows.after(&self.table, &out);
    }
}

/// What to say about the channel of the house, beside the best one here.
fn verdict(d: &Answer, house: u32) -> Option<(Icon, String)> {
    let z = d.zigbee.iter().find(|z| z.channel == house)?;
    let best = d.cleanest.first().copied();
    Some(match z.level.as_str() {
        "busy" => (Icon::Warning, format!("Much Wi-Fi falls into channel {house} of this house. {}", best.map_or(String::new(), |b| format!("{b} is free here. Try another channel for the Wi-Fi first.")))),
        "some" => (Icon::Info, format!("A little Wi-Fi reaches channel {house} of this house. That is mostly fine.")),
        _ => (Icon::Ok, format!("Channel {house} of this house is free of Wi-Fi here.")),
    })
}
fn word(dbm: i32) -> &'static str { match dbm { -55.. => "Excellent", -67.. => "Good", -75.. => "Fair", -82.. => "Weak", _ => "Very weak" } }
/// Four small bars and the number.
fn strength(ui: &mut Ui, dbm: i32, dim: bool, lit: bool) {
    let c = colors();
    let (r, _) = ui.allocate_exact_size(vec2(130.0, 16.0), Sense::hover());
    let on = match dbm { -55.. => 4, -67.. => 3, -75.. => 2, _ => 1 };
    let ink = if lit { c.select_text } else if dim { c.faint } else if on > 2 { c.ok } else if on == 2 { c.warn } else { c.danger };
    for i in 0..4 { let h = 4.0 + 3.0 * i as f32; ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + i as f32 * 5.0, r.bottom() - 2.0 - h), pos2(r.left() + i as f32 * 5.0 + 3.5, r.bottom() - 2.0)), CornerRadius::same(1), if i < on { ink } else { c.press }); }
    ui.painter().text(pos2(r.left() + 27.0, r.center().y), Align2::LEFT_CENTER, format!("{dbm} dBm"), kit::theme::body(), if lit { c.select_text } else if dim { c.muted } else { c.text });
}

/// Every network as a hump over its channels: your own coloured, the picked one white, the rest grey.
/// Gives the row that was clicked.
fn picture(ui: &mut Ui, g: Rect, all: &[&Radio], picked: Option<i64>, band: &str, at: &dyn Fn(f32) -> f32) -> Option<i64> {
    let c = colors();
    let resp = ui.interact(g, ui.scope_id().with("channels"), Sense::click());
    let y = |dbm: f32| g.bottom() - ((dbm - LOW) / (HIGH - LOW)).clamp(0.02, 1.0) * g.height();
    let p = ui.painter().clone();
    p.rect_filled(g, CornerRadius::same(4), c.input);
    for d in [-30.0, -50.0, -70.0, -90.0] { p.hline(g.x_range(), y(d), Stroke::new(1.0, c.line.gamma_multiply(0.6))); p.text(pos2(g.left() - 7.0, y(d)), Align2::RIGHT_CENTER, if d == -30.0 { "-30 dBm".into() } else { format!("{d}") }, small(), c.muted); }
    // The numbers of the channels, as many as fit.
    let (channels, base): (Vec<u32>, f32) = match band { "2.4" => ((1..=13).collect(), 2407.0), "5" => ((36..=64).step_by(4).chain((100..=144).step_by(4)).chain((149..=177).step_by(4)).collect(), 5000.0), _ => ((1..=233).step_by(4).collect(), 5950.0) };
    let mut last = g.left() - 40.0;
    for k in channels { let x = at(base + 5.0 * k as f32); if x - last < 27.0 || x > g.right() - 6.0 { continue } last = x; p.vline(x, g.bottom()..=g.bottom() + 4.0, Stroke::new(1.0, c.line_strong)); p.text(pos2(x, g.bottom() + 13.0), Align2::CENTER_CENTER, k.to_string(), small(), c.muted); }
    p.text(pos2(g.left() - 7.0, g.bottom() + 13.0), Align2::RIGHT_CENTER, "Channel", small(), c.muted);
    let span = |r: &Radio| { let half = r.width.max(20) as f32 / 2.0; (at(r.middle as f32 - half), at(r.middle as f32 + half)) };
    let under = resp.hover_pos().and_then(|m| all.iter().filter(|r| r.there).filter(|r| { let (a, b) = span(r); (a - 2.0..=b + 2.0).contains(&m.x) && m.y > y(r.dbm as f32) - 14.0 }).min_by(|a, b| (y(a.dbm as f32) - m.y).abs().total_cmp(&(y(b.dbm as f32) - m.y).abs())).copied());
    let mut order: Vec<&&Radio> = all.iter().filter(|r| r.there).collect();
    let rank = |r: &Radio| (Some(r.row()) == picked, r.joined, under.is_some_and(|u| u.id == r.id));
    order.sort_by_key(|r| (rank(r), r.dbm));
    let clip = p.with_clip_rect(g);
    for r in &order {
        let (a, b) = span(r);
        let top = y(r.dbm as f32);
        // Rounded shoulders, one eighth of the width each.
        let s = ((b - a) / 8.0).max(2.0);
        let ease = |t: f32| g.bottom() - (g.bottom() - top) * (1.0 - (1.0 - t) * (1.0 - t)).max(0.0).sqrt();
        let mut line: Vec<Pos2> = (0..=10).map(|i| { let t = i as f32 / 10.0; pos2(a + s * t, ease(t)) }).collect();
        line.extend((0..=10).map(|i| { let t = 1.0 - i as f32 / 10.0; pos2(b - s * t, ease(t)) }));
        let (ink, fill, wide) = if Some(r.row()) == picked { (c.strong, 0.16, 2.0) } else if r.joined { (c.accent, 0.20, 2.0) } else if under.is_some_and(|u| u.id == r.id) { (c.text, 0.14, 2.0) } else { (c.grey, 0.07, 1.2) };
        clip.add(Shape::convex_polygon(line.clone(), ink.gamma_multiply(fill), Stroke::NONE));
        clip.add(Shape::line(line, Stroke::new(wide, ink)));
    }
    // Names, the important ones first; one that has no room is left out (the table has them all).
    let mut taken: Vec<Rect> = vec![];
    for r in order.iter().rev() {
        let (a, b) = span(r);
        let own = Some(r.row()) == picked || r.joined;
        let t = p.layout_no_wrap(r.name().into(), if own { body_medium() } else { small() }, if own { c.strong } else { c.text });
        if !own && t.size().x > (b - a).max(70.0) + 30.0 { continue }
        let x = ((a + b) / 2.0 - t.size().x / 2.0).clamp(g.left() + 3.0, (g.right() - t.size().x - 3.0).max(g.left() + 3.0));
        let place = Rect::from_min_size(pos2(x, (y(r.dbm as f32) - t.size().y - 2.0).max(g.top() + 1.0)), t.size());
        if taken.iter().any(|o| o.expand(2.0).intersects(place)) { continue }
        taken.push(place);
        p.galley(place.min, t, c.text);
    }
    if let Some(r) = under {
        let more = format!("{}{}\nChannel {}, {} MHz wide\n{} dBm, {}", r.name(), if r.maker.is_empty() { String::new() } else { format!("  ({})", r.maker) }, r.channel, r.width, r.dbm, word(r.dbm).to_lowercase());
        let id = r.row();
        let clicked = resp.clicked();
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(more);
        return clicked.then_some(id);
    }
    None
}

/// The Zigbee channels under the picture, on the same scale: how much Wi-Fi falls into each.
fn strip(ui: &mut Ui, d: &Answer, plot: Rect, at: &dyn Fn(f32) -> f32, house: u32) {
    let c = colors();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 76.0), Sense::hover());
    let p = ui.painter().clone();
    let base = r.top() + 32.0;
    p.text(pos2(plot.left() - 7.0, r.top() + 41.0), Align2::RIGHT_CENTER, "Zigbee", small(), c.muted);
    let best = d.cleanest.first().copied();
    for z in &d.zigbee {
        let x = at(z.mhz as f32);
        let half = ((at(2407.0) - at(2405.0)) / 2.0).clamp(5.0, 14.0);
        let track = Rect::from_min_max(pos2(x - half, r.top() + 2.0), pos2(x + half, base));
        let part = z.dbm.map_or(0.0, |v| ((v + 100.0) / 55.0).clamp(0.05, 1.0));
        let ink = match z.level.as_str() { "busy" => c.danger, "some" => c.warn, _ => c.ok };
        p.rect_filled(track, CornerRadius::same(3), c.raised);
        if part > 0.0 { p.rect_filled(Rect::from_min_max(pos2(track.left(), base - track.height() * part), track.max), CornerRadius::same(3), ink); }
        let on = best == Some(z.channel);
        if on { p.rect_filled(Rect::from_center_size(pos2(x, base + 10.0), vec2(22.0, 15.0)), CornerRadius::same(7), c.ok_soft); }
        let own = house == z.channel;
        if own { p.rect_stroke(track.expand2(vec2(3.0, 1.0)).with_max_y(base + 18.0), CornerRadius::same(5), Stroke::new(2.0, c.accent), egui::StrokeKind::Middle); }
        p.text(pos2(x, base + 10.0), Align2::CENTER_CENTER, z.channel.to_string(), if on { egui::FontId::new(kit::sizes().small, semibold()) } else { small() }, if on { c.ok } else if z.channel == 26 { c.faint } else { c.text });
        let says = match z.level.as_str() { "busy" => "much Wi-Fi in it: Zigbee has to wait here", "some" => "a little Wi-Fi reaches it", _ => "free of Wi-Fi" };
        let more = format!("{}Zigbee channel {}: {says}{}{}{}", if own { "The channel of this house.\n" } else { "" }, z.channel, z.dbm.map_or(String::new(), |v| format!(" ({v:.0} dBm)")), if z.by.is_empty() { String::new() } else { format!("\nFrom {}", z.by.join(", ")) }, if z.channel == 26 { "\nControl4 does not use channel 26" } else { "" });
        let hit = ui.interact(track.expand2(vec2(3.0, 0.0)).with_max_y(base + 18.0), ui.scope_id().with(("zigbee", z.channel)), Sense::hover());
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Zigbee {} {}{}", z.channel, z.level, if own { ", this house" } else { "" })));
        hit.on_hover_text(more);
    }
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt("zigbee words").max_rect(Rect::from_min_max(pos2(plot.left(), base + 20.0), pos2(r.right() - 8.0, r.bottom()))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if let Some(b) = best {
        u.spacing_mut().item_spacing.x = 8.0;
        u.label(RichText::new(format!("Best Zigbee channel here: {b}")).font(body_medium()).color(c.strong));
        let rest: Vec<String> = d.cleanest.iter().skip(1).map(u32::to_string).collect();
        let rest = rest.join(", ");
        let words = [format!("Then {rest}. Measure near the Control4 controller."), format!("Then {rest}. Measure near the controller."), format!("Then {rest}.")];
        let fits = words.iter().find(|w| u.painter().layout_no_wrap(w.to_string(), small(), c.muted).size().x <= u.available_width()).unwrap_or(&words[2]);
        u.label(RichText::new(fits).font(small()).color(c.muted)).on_hover_text("This is how it looks where this computer stands. Only Wi-Fi is counted: other Zigbee, Bluetooth and cordless phones cannot be heard by this computer.");
    }
}

/// One network at the right. True when it should close.
fn one(ui: &mut Ui, r: &Radio, d: &Answer) -> bool {
    let c = colors();
    let mut close = false;
    controls::pane_title(ui, r.name(), |ui| close = controls::icon_button(ui, Icon::Close, "Close the details").clicked());
    scroll(ui, "wifi network", |ui| controls::padded(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(RichText::new(format!("{} dBm", r.dbm)).font(egui::FontId::new(24.0, semibold())).color(c.strong));
            controls::badge(ui, word(r.dbm), if r.dbm >= -67 { c.ok } else if r.dbm >= -75 { c.warn } else { c.danger });
            if r.joined { controls::badge(ui, "Joined", c.info); }
        });
        if !d.exact { controls::hint(ui, "Worked out from a percentage: this system does not give the measured strength."); }
        if !r.there { states::note(ui, Icon::Warning, &format!("Not heard any more. Last heard {}.", ago(r.seen))) }
        ui.add_space(4.0);
        let (g, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
        past(ui, Rect::from_min_max(g.min + vec2(room::scaled(30.0), 6.0), g.max - vec2(2.0, 18.0)), d.past.as_deref().unwrap_or(&[]));
        controls::hint(ui, "Walk around with this computer: the line shows where it is weak. Video and voice want -67 dBm or better.");
        ui.add_space(8.0);
        ui.spacing_mut().interact_size.y = 18.0;
        let half = r.width as i64 / 2;
        for (k, v) in [
            ("Channel", format!("{} ({} MHz wide)", r.channel, r.width)),
            ("Frequencies", format!("{} to {} MHz", r.middle as i64 - half, r.middle as i64 + half)),
            ("Security", r.security.clone()),
            ("Standard", r.standard.clone()),
            ("Channel is busy", r.load.map_or("Not told by the access point".into(), |l| format!("{l} % of the time"))),
            ("Devices on it", r.devices.map_or("Not told by the access point".into(), |n| n.to_string())),
            ("Access point", r.bssid.clone()),
            ("Maker", r.maker.clone()),
        ] {
            if v.is_empty() { continue }
            ui.horizontal(|ui| { ui.allocate_ui_with_layout(vec2(108.0, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.set_min_width(108.0); controls::hint(ui, k) }); ui.add(egui::Label::new(v).truncate().selectable(true)); });
        }
        if r.security == "Open" { ui.add_space(6.0); states::note(ui, Icon::Unlock, "Anybody can join this network, and read what is sent on it.") }
        if r.security == "WEP" || r.security == "WPA" { ui.add_space(6.0); states::note(ui, Icon::Unlock, "This protection is broken. WPA2 or WPA3 is needed.") }
    }));
    close
}

/// Strength over time.
fn past(ui: &mut Ui, g: Rect, points: &[(i64, f32)]) {
    let c = colors();
    let p = ui.painter_at(g.expand2(vec2(34.0, 20.0)));
    p.rect_filled(g, CornerRadius::same(4), c.input);
    let y = |v: f32| g.bottom() - 3.0 - ((v - LOW) / (HIGH - LOW)).clamp(0.0, 1.0) * (g.height() - 6.0);
    for d in [-30.0, -50.0, -67.0, -85.0] { p.hline(g.x_range(), y(d), Stroke::new(1.0, if d == -67.0 { c.ok.gamma_multiply(0.45) } else { c.line.gamma_multiply(0.6) })); p.text(pos2(g.left() - 5.0, y(d)), Align2::RIGHT_CENTER, format!("{d}"), small(), c.muted); }
    let now = chrono::Utc::now().timestamp_millis();
    // Three minutes at first, then as long as there is something to show, up to half an hour.
    let span = points.first().map_or(180_000, |f| now - f.0).clamp(180_000, 1_800_000) as f32;
    let x = |t: i64| g.right() - (now - t) as f32 / span * g.width();
    for (t, name) in [(1.0, format!("{} min ago", (span / 60_000.0).round())), (0.0, "now".to_string())] { p.text(pos2(g.right() - t * g.width(), g.bottom() + 10.0), if t > 0.5 { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER }, name, small(), c.muted); }
    let line: Vec<(i64, Pos2)> = points.iter().filter(|q| (now - q.0) as f32 <= span).map(|q| (q.0, pos2(x(q.0), y(q.1)))).collect();
    // Not heard for a while: a gap, not a line through what is not known.
    for part in line.chunk_by(|a, b| b.0 - a.0 < 45_000) { let l: Vec<Pos2> = part.iter().map(|q| q.1).collect(); if l.len() == 1 { p.circle_filled(l[0], 2.0, c.accent); } else { p.add(Shape::line(l, Stroke::new(2.0, c.accent))); } }
    if let Some(m) = ui.ctx().pointer_hover_pos().filter(|m| g.contains(*m)) && let Some(q) = points.iter().min_by(|a, b| (x(a.0) - m.x).abs().total_cmp(&(x(b.0) - m.x).abs())) {
        let at = pos2(x(q.0), y(q.1));
        p.vline(at.x, g.y_range(), Stroke::new(1.0, c.line_strong));
        p.circle(at, 4.0, c.accent, Stroke::new(2.0, c.input));
        tip(&p, g, at.x, &format!("{}  {} dBm", crate::list::clock(q.0), q.1));
    }
}
/// A line of text next to the pointer line of a graph.
pub fn tip(p: &egui::Painter, g: Rect, x: f32, text: &str) {
    let c = colors();
    let t = p.layout_no_wrap(text.into(), small(), c.strong);
    let at = pos2(if x > g.center().x { x - t.size().x - 10.0 } else { x + 10.0 }, g.top() + 4.0);
    p.rect_filled(Rect::from_min_size(at - vec2(4.0, 2.0), t.size() + vec2(8.0, 4.0)), CornerRadius::same(3), c.window);
    p.galley(at, t, Color32::PLACEHOLDER);
}
