//! The plan and the house side by side. Only what differs is shown, and each difference goes either way: into the house,
//! after a question that names it, or into the plan. What hangs on something else goes after it by itself.
use crate::data::{Diff, Differences, many};
use area::{Call, Cx, Job, Run, Step, Value, json};
use kit::progress::Stop;
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, Ui};
use kit::theme::{colors, small};
use kit::{About, Icon, controls, dialog, states};
use std::collections::{HashSet, VecDeque};

pub const ABOUT: About = About {
    icon: Icon::AreaConnections, title: "Plan and house", what: "The plan on this computer beside the house on the controller. Only what differs is shown.",
    when: "After you changed something in one of the two, and the other should have it as well.",
    example: "You renamed a keypad button in the plan: press \"To the house...\" beside it. Somebody added a TV in System Design: press \"Into the plan\".",
    get: "Both say the same again. The house changes only after a question that lists every change, and Undo takes it back.",
};
/// What the rows are grouped under, in this order.
const GROUPS: [(&str, &[&str], Icon); 11] = [
    ("The house", &["house", "place"], Icon::Building), ("Floors and rooms", &["floor", "room"], Icon::Building), ("Devices", &["device", "driver"], Icon::Driver), ("Addresses", &["address"], Icon::Network), ("Connections", &["connection"], Icon::AreaConnections),
    ("What each room uses", &["uses"], Icon::Music), ("Keypad buttons", &["button"], Icon::Keypad), ("Scenes", &["scene"], Icon::Scene), ("Schedules and variables", &["schedule", "variable"], Icon::AreaPlan), ("Announcements and button screens", &["agent"], Icon::Announcement), ("Programming", &["script"], Icon::AreaProgramming),
];
/// More than this many are found with the search field, not by scrolling.
const MOST: usize = 300;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way { House, Plan }
pub enum Want { Connect, /** What is wrong with the plan. */ Todo, Item(i64), Page(&'static str) }

/// What is on its way, one round after the other: a room first, then what stands in it.
struct Go {
    plan: String, way: Way,
    /// What was picked: the kind, and what the id says behind it.
    picked: Vec<(String, String)>,
    tried: HashSet<String>, left: VecDeque<Diff>,
    now: Option<(Vec<Diff>, usize, Call, Job)>,
    done: Vec<String>, failed: Vec<(String, String)>, back: Vec<Call>, again: Vec<Call>,
    /// The two are being held against each other again.
    reads: bool, round: usize, run: Run, stop: bool,
}
impl Go {
    /// Picked itself, or it hangs on something that was: the address of a TV that was only just added.
    fn means(&self, d: &Diff) -> bool {
        let tail = tail(&d.id);
        self.picked.iter().any(|(kind, t)| t == tail || !matches!(kind.as_str(), "floor" | "room" | "place" | "house") && tail.strip_prefix(t.as_str()).is_some_and(|r| r.starts_with('/')))
    }
    fn can(&self, d: &Diff) -> bool { match self.way { Way::House => !d.send.is_empty(), Way::Plan => d.takes } }
}
/// The question before something goes to the house.
struct Ask { plan: String, house: String, /** The controller holds another house than the one of the plan. */ other: bool, rows: Vec<Diff>, /** It came by itself, after a line was drawn. */ drawn: bool }
/// The setting that asks after each new connection whether it is made in the house too.
const DRAWN: &str = "plan.wires.house";
/// What a line on the tab Connections is in the house.
fn wire(d: &Diff) -> bool { matches!(d.kind.as_str(), "connection" | "uses" | "button") }
fn tail(id: &str) -> &str { id.split_once(':').map_or(id, |x| x.1) }

#[derive(Default)]
pub struct Sides { find: String, asks: Option<Ask>, /** A line was just drawn: what differed before it, to know what is new. */ before: Option<(String, std::sync::Arc<Differences>)>, go: Option<Go>, /** What did not go, and why. */ said: Vec<(String, String)> }

impl Sides {
    pub fn runs(&self) -> bool { self.go.is_some() }

    /// Once a frame, also while another tab is open.
    pub fn work(&mut self, cx: &mut Cx) {
        let Some(g) = &mut self.go else { return };
        cx.ctx.request_repaint_after(std::time::Duration::from_millis(200));
        if let Some((all, n, call, mut job)) = g.now.take() {
            let Some(r) = job.take() else { g.now = Some((all, n, call, job)); return };
            let undo = |v: &Value| -> Vec<Call> { v["undo"].as_array().into_iter().flatten().filter_map(|c| Some(Call::new(c["area"].as_str().unwrap_or(&call.area), c["op"].as_str()?, c["args"].clone()))).collect() };
            match r {
                Ok(v) => {
                    // The last change is taken back first.
                    if g.way == Way::House || g.back.is_empty() { let u = undo(&v); g.back.splice(0..0, u); }
                    g.again.push(call.clone());
                    if g.way == Way::Plan {
                        let took: Vec<&str> = v["taken"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                        g.done.extend(all.iter().filter(|d| took.contains(&d.id.as_str())).map(|d| d.name.clone()));
                        g.failed.extend(v["left"].as_array().into_iter().flatten().map(|l| (l["name"].as_str().unwrap_or("").to_string(), l["why"].as_str().unwrap_or("").to_string())));
                    } else if let Some(next) = all[0].send.get(n + 1).map(|c| Call::new(&c.area, &c.op, c.args.clone())) {
                        let job = cx.run(&next.area, &next.op, next.args.clone());
                        g.now = Some((all, n + 1, next, job));
                        return;
                    } else { g.done.push(all[0].name.clone()) }
                }
                Err(e) => {
                    // Half of it may be there: that is taken back with the rest.
                    if let Some(d) = &e.detail { let u = undo(d); g.back.splice(0..0, u); }
                    let who = if all.len() == 1 { all[0].name.clone() } else { many(all.len(), "difference") };
                    g.failed.push((who, e.message));
                }
            }
        }
        if g.reads {
            let r = cx.ops.read::<Differences>("plan", "differences", json!({ "name": g.plan }));
            if r.busy { return }
            g.reads = false;
            if let Some(v) = r.value.filter(|_| r.error.is_none()) { g.left = v.rows.iter().filter(|d| g.means(d) && g.can(d) && !g.tried.contains(&d.id)).cloned().collect() }
        }
        if !g.stop && g.now.is_none() {
            let total = (g.done.len() + g.failed.len() + g.left.len()) as u64;
            if g.way == Way::House && let Some(d) = g.left.pop_front() {
                g.tried.insert(d.id.clone());
                g.run.at((g.done.len() + g.failed.len()) as u64, total, &d.name);
                if let Some(c) = d.send.first() { let call = Call::new(&c.area, &c.op, c.args.clone()); let job = cx.run(&c.area, &c.op, c.args.clone()); g.now = Some((vec![d], 0, call, job)); }
                return;
            }
            if g.way == Way::Plan && !g.left.is_empty() {
                let all: Vec<Diff> = g.left.drain(..).collect();
                g.tried.extend(all.iter().map(|d| d.id.clone()));
                let call = Call::new("plan", "take", json!({ "name": g.plan, "rows": all.iter().map(|d| &d.id).collect::<Vec<_>>() }));
                let job = cx.run("plan", "take", call.args.clone());
                g.now = Some((all, 0, call, job));
                return;
            }
            // What waited for these can go now.
            if g.round < 6 && !g.done.is_empty() {
                g.round += 1;
                g.reads = true;
                g.run.at(total, total, "Looks at what is left");
                if g.way == Way::Plan { cx.ops.refresh("plan") } else { cx.ops.refresh("plan/differences") }
                let _ = cx.ops.read::<Differences>("plan", "differences", json!({ "name": g.plan }));
                return;
            }
        }
        let Some(g) = self.go.take() else { return };
        cx.ops.refresh("plan");
        let n = g.done.len();
        if n > 0 {
            let into = if g.way == Way::House { "the house" } else { "the plan" };
            let what = if n == 1 { g.done[0].clone() } else { many(n, "difference") };
            if !g.back.is_empty() { cx.undo.push(Step { title: format!("bring {what} into {into}"), back: g.back, again: g.again }) }
            cx.ok(format!("{what} {} in {into} now", if n == 1 { "is" } else { "are" }));
        }
        g.run.end(cx.settings, g.failed.is_empty());
        self.said = g.failed;
    }

    /// A line is about to change in the plan. When the change is written, what is new against the house is asked about.
    pub fn draws(&mut self, cx: &Cx, plan: &str) {
        if cx.settings.get(DRAWN) == Some(&json!(false)) || self.runs() { return }
        if self.before.as_ref().is_some_and(|b| b.0 == plan) { return }
        self.before = cx.ops.read::<Differences>("plan", "differences", json!({ "name": plan })).value.filter(|v| v.ok).map(|v| (plan.to_string(), v));
    }
    /// Once a frame on the tab Connections of a plan whose house is connected. `busy`: the change is still on its way.
    pub fn drawn(&mut self, cx: &Cx, plan: &str, busy: bool) {
        let r = cx.ops.read::<Differences>("plan", "differences", json!({ "name": plan }));
        let Some((of, was)) = self.before.as_ref().filter(|_| !busy && !r.busy && self.asks.is_none()) else { return };
        let Some(now) = r.value else { return };
        if of != plan { self.before = None; return }
        if std::sync::Arc::ptr_eq(was, &now) { return }
        let new: Vec<Diff> = now.rows.iter().filter(|d| wire(d) && !d.send.is_empty() && !was.rows.iter().any(|w| w.id == d.id && w.plan == d.plan)).cloned().collect();
        self.before = None;
        if !new.is_empty() { self.asks = Some(Ask { plan: plan.into(), house: now.house.name.clone(), other: false, rows: new, drawn: true }) }
    }
    /// One line above the connections: how many are not the same in the house. True: show them.
    pub fn strip(&mut self, ui: &mut Ui, cx: &mut Cx, plan: &str) -> bool {
        let Some(v) = cx.ops.read::<Differences>("plan", "differences", json!({ "name": plan })).value.filter(|v| v.ok) else { return false };
        let all: Vec<Diff> = v.rows.iter().filter(|d| wire(d)).cloned().collect();
        let mut show = false;
        if let Some(g) = &mut self.go { controls::padded(ui, |ui| if g.run.show(ui, Stop::Yes) { g.stop = true }); return false }
        if all.is_empty() { return false }
        controls::toolbar(ui, |ui| {
            Icon::Compare.show(ui);
            ui.label(format!("{} {} not the same in the house.", many(all.len(), "connection"), if all.len() == 1 { "is" } else { "are" }));
            show = controls::button(ui, Icon::Eye, "Show them").clicked();
            let can = all.iter().any(|d| !d.send.is_empty());
            if controls::button_with(ui, Icon::Upload, "Make them in the house...", controls::Tone::Normal, can, "None of them can be sent").on_hover_text("Every one is listed first").clicked() { self.asks = Some(Ask { plan: plan.into(), house: v.house.name.clone(), other: false, rows: all.iter().filter(|d| !d.send.is_empty() || d.send_waits).cloned().collect(), drawn: false }) }
        });
        show
    }

    fn begin(&mut self, cx: &mut Cx, plan: &str, way: Way, rows: &[Diff]) {
        let title = if way == Way::House { format!("Sends {} to the house", many(rows.len(), "difference")) } else { "Brings it into the plan".into() };
        let g = Go {
            plan: plan.into(), way, picked: rows.iter().map(|d| (d.kind.clone(), tail(&d.id).to_string())).collect(), tried: HashSet::new(), left: VecDeque::new(), now: None, done: vec![], failed: vec![], back: vec![], again: vec![], reads: false, round: 0,
            run: Run::start(cx.settings, if way == Way::House { "plan.send" } else { "plan.take" }, title), stop: false,
        };
        let left = rows.iter().filter(|d| g.can(d)).cloned().collect();
        self.go = Some(Go { left, ..g });
        self.said.clear();
        cx.ctx.request_repaint();
    }

    /// `other`: the controller holds another house than the one this plan belongs to. `busy`: a change of the plan is still on its way.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, plan: &str, other: Option<&str>, busy: bool) -> Option<Want> {
        if !cx.ops.is_connected() { return ABOUT.fill(ui, &[(Icon::Connect, "Connect to a system...")]).map(|_| Want::Connect) }
        let mut want = None;
        let read = cx.ops.read::<Differences>("plan", "differences", json!({ "name": plan }));
        let fresh = !read.busy;
        // The first time it reads the whole project: that takes a few seconds.
        let Some(v) = read.show(ui, cx.ops, "Reading the house and holding the plan against it...") else { return None };
        let off = if self.runs() || busy || !fresh { "One moment" } else { "" };
        let words = self.find.trim().to_lowercase();
        let rows: Vec<&Diff> = v.rows.iter().filter(|d| words.is_empty() || [&d.name, &d.plan, &d.house].iter().any(|t| t.to_lowercase().contains(&words))).collect();
        let (mut all_there, mut all_here) = (false, false);
        controls::padded(ui, |ui| ABOUT.line(ui));
        controls::toolbar(ui, |ui| {
            if controls::button_with(ui, Icon::Refresh, "Check again", controls::Tone::Normal, off.is_empty(), off).on_hover_text("Reads the house on the controller once more").clicked() { cx.ops.refresh("plan/differences") }
            if v.ok && !v.rows.is_empty() {
                let some = |f: fn(&Diff) -> bool| rows.iter().any(|d| f(d));
                let why = |ok: bool, no: &'static str| if off.is_empty() && !ok { no } else { off };
                let w = why(some(|d| !d.send.is_empty()), "Nothing here can be sent to the house");
                all_there = controls::button_with(ui, Icon::Upload, if words.is_empty() { "All to the house..." } else { "These to the house..." }, controls::Tone::Normal, w.is_empty(), w).on_hover_text("The house gets what the plan says. Every change is listed first").clicked();
                let w = why(some(|d| d.takes), "Nothing here can be taken into the plan");
                all_here = controls::button_with(ui, Icon::Download, if words.is_empty() { "All into the plan" } else { "These into the plan" }, controls::Tone::Normal, w.is_empty(), w).on_hover_text("The plan gets what the house has. Undo takes it back").clicked();
                controls::search(ui, &mut self.find, "Find in the differences", 220.0);
                controls::hint(ui, &many(rows.len(), "difference"));
            }
            if !fresh { states::busy(ui) }
        });
        if let Some(h) = other { controls::padded(ui, |ui| states::note(ui, Icon::Warning, &format!("This controller holds {h}, and the plan belongs to another house. Sending changes {h}."))) }
        if let Some(g) = &mut self.go { controls::padded(ui, |ui| if g.run.show(ui, Stop::Yes) { g.stop = true }); }
        if !self.said.is_empty() {
            let mut close = false;
            controls::padded(ui, |ui| {
                for (who, why) in self.said.iter().take(8) { states::note(ui, Icon::Warning, &format!("{who}: {why}")) }
                if self.said.len() > 8 { controls::hint(ui, &format!("and {} more", self.said.len() - 8)); }
                close = controls::button(ui, Icon::Close, "Put this away").clicked();
            });
            if close { self.said.clear() }
        }
        if !v.ok {
            controls::padded(ui, |ui| {
                states::note(ui, Icon::Warning, "The plan has to be right before the two can be compared.");
                for p in v.problems.iter().take(6) { controls::hint(ui, p); }
                if controls::button(ui, Icon::Eye, "Show what to fix").clicked() { want = Some(Want::Todo) }
            });
            return want;
        }
        if v.rows.is_empty() { states::empty(ui, Icon::Ok, "The plan and the house are the same", &format!("{} on the controller has everything this plan says, and nothing more.", if v.house.name.is_empty() { "The house" } else { &v.house.name })); }
        let mut one: Option<(Way, Diff)> = None;
        kit::scroll(ui, "plan.sides", |ui| controls::padded(ui, |ui| {
            ui.set_max_width(ui.available_width().min(1100.0));
            let mut shown = 0;
            for (title, kinds, icon) in GROUPS {
                let of: Vec<&Diff> = rows.iter().copied().filter(|d| kinds.contains(&d.kind.as_str())).collect();
                if of.is_empty() || shown >= MOST { continue }
                crate::grid::group(ui, title, &many(of.len(), "difference"));
                for d in of.into_iter().take(MOST - shown) {
                    shown += 1;
                    ui.push_id(&d.id, |ui| if let Some(w) = row(ui, d, icon, off, &mut want) { one = Some((w, d.clone())) });
                }
                ui.add_space(6.0);
            }
            if rows.len() > shown { controls::hint(ui, &format!("{} more. Type a name above to find them.", rows.len() - shown)); }
            if rows.is_empty() && !v.rows.is_empty() { controls::hint(ui, "No difference with these words."); }
        }));
        let ask = |rows: Vec<Diff>| Some(Ask { plan: plan.into(), house: v.house.name.clone(), other: other.is_some(), rows, drawn: false });
        match one { Some((Way::House, d)) => self.asks = ask(vec![d]), Some((Way::Plan, d)) => self.begin(cx, plan, Way::Plan, &[d]), None => {} }
        if all_there { self.asks = ask(rows.iter().filter(|d| !d.send.is_empty() || d.send_waits).map(|d| (*d).clone()).collect()) }
        if all_here { let all: Vec<Diff> = rows.iter().filter(|d| d.takes || d.take_waits).map(|d| (*d).clone()).collect(); self.begin(cx, plan, Way::Plan, &all) }
        want
    }

    /// The question, whichever tab asked it.
    pub fn question(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(Ask { house, other, rows, drawn, .. }) = &self.asks else { return };
        let mut on = cx.settings.get(DRAWN) != Some(&json!(false));
        let (mut yes, mut no) = (false, false);
        let open = dialog::show(ui.ctx(), &if *drawn { "Do the same in the house?".to_string() } else { format!("Send {} to the house?", many(rows.len(), "difference")) }, 620.0, |ui| {
            ui.label(format!("{} changes right away. Undo takes it back.", if house.is_empty() { "The house on the controller" } else { house }));
            if *other { states::note(ui, Icon::Warning, &format!("This plan belongs to another house, not to {house}.")) }
            ui.add_space(6.0);
            for d in rows {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(RichText::new(&d.name).font(kit::theme::body_medium()).color(colors().strong));
                    controls::hint(ui, &d.house);
                    Icon::Right.show(ui);
                    ui.label(&d.plan);
                });
                if !d.send_note.is_empty() { controls::hint(ui, &if d.send_waits { "As soon as the others are there".to_string() } else { d.send_note.clone() }); }
                ui.add_space(3.0);
            }
            if rows.iter().any(|d| matches!(d.kind.as_str(), "device" | "scene") && d.house == "Not there") { ui.add_space(4.0); controls::hint(ui, "What belongs to a new device or scene (its address, buttons, connections, lights) goes along."); }
            if *drawn { ui.add_space(6.0); controls::switch(ui, &mut on, "Ask this after every new connection"); }
        }, |ui| {
            yes = controls::primary(ui, Icon::Upload, "Send to the house").clicked();
            no = controls::button(ui, Icon::None, if *drawn { "Only in the plan" } else { "Cancel" }).clicked();
        });
        if *drawn && on != (cx.settings.get(DRAWN) != Some(&json!(false))) { cx.settings.set(DRAWN, json!(on)) }
        if yes { if let Some(a) = self.asks.take() { self.begin(cx, &a.plan, Way::House, &a.rows) } } else if no || !open { self.asks = None }
    }
}

/// One difference: its name, what the two say, and the two ways.
fn row(ui: &mut Ui, d: &Diff, icon: Icon, off: &str, want: &mut Option<Want>) -> Option<Way> {
    let c = colors();
    let mut way = None;
    Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            icon.show(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // A button that cannot be used says why.
                let why = |can: bool, note: &str, none: &str| if !off.is_empty() { off.to_string() } else if can { String::new() } else if note.is_empty() { none.into() } else { note.into() };
                let w = why(d.takes, &d.take_note, "The house has nothing here that a plan could hold");
                if controls::button_with(ui, Icon::Download, "Into the plan", controls::Tone::Normal, w.is_empty(), &w).clicked() { way = Some(Way::Plan) }
                let w = why(!d.send.is_empty(), &d.send_note, "This cannot be sent");
                if controls::button_with(ui, Icon::Upload, "To the house...", controls::Tone::Normal, w.is_empty(), &w).clicked() { way = Some(Way::House) }
                if d.kind == "script" { if controls::button(ui, Icon::AreaProgramming, "Open Programming").clicked() { *want = Some(Want::Page("script")) } }
                else if let Some(id) = d.item.as_ref().and_then(|i| i.parse().ok()) && controls::icon_button(ui, Icon::Eye, "Show it in the house").clicked() { *want = Some(Want::Item(id)) }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(&d.name).color(c.strong)).truncate()));
            });
        });
        ui.columns(2, |u| for (ui, (side, text)) in u.iter_mut().zip([("Plan", &d.plan), ("House", &d.house)]) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(RichText::new(side).font(small()).color(c.muted));
                ui.add(egui::Label::new(text.as_str()).wrap().selectable(true));
            });
        });
        let note = [(d.send.is_empty(), &d.send_note), (!d.takes, &d.take_note)].into_iter().filter(|x| x.0 && !x.1.is_empty()).map(|x| x.1.as_str()).collect::<Vec<_>>().join(". ");
        if !note.is_empty() { controls::hint(ui, &note); }
    });
    ui.add_space(4.0);
    way
}
