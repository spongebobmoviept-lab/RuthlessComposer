//! "What do you want it to do?": the easy way to begin. A person says what the house should do, the AI he chose finds the event
//! and the lines for it, and they stand here as they would stand in the script. Accept writes exactly these; until then
//! nothing is in the house. What the project still lacks for it gets a button.
use crate::data::{Project, lines};
use crate::shared;
use area::{Call, Cx, EventRef, Jobs, Msg, Step, json};
use egui::{CornerRadius, Margin, RichText, Ui};
use kit::ask::AskLook;
use kit::controls::Tone;
use kit::{About, AskBox, Icon, colors, controls, states};
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

pub const ABOUT: About = About {
    icon: Icon::Ai, title: "What do you want it to do?", what: "Say it in your own words, and the AI drafts the programming for it.",
    when: "When you know what the house should do, and not which event and which lines make it.",
    example: "\"When the front door is unlocked after sunset, turn on the hall lights and turn them off again after 5 minutes.\"",
    get: "The exact lines, for you to accept or refuse. Nothing is written before you accept, and Undo takes it out again.",
};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Now { id: u64, state: String, ai: Option<String>, steps: Vec<Text>, said: String, error: Option<String>, seconds: f64, talk: Vec<Said>, drafts: Vec<Draft>, needs: Vec<Need> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Text { text: String, depth: usize }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Said { who: String, text: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Draft { device: i64, event: i64, title: String, replace: bool, lines: Vec<Text>, xml: String, mark: String, has: usize, warnings: Vec<Warn> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Warn { line: String, level: String, text: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Need { kind: String, name: String, why: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Ais { ready: bool, says: String }

enum Todo { Ask(String, Vec<String>), Stop, New, Drop, Write(Draft) }
/// What was written of the drafts so far: the way back, and there again.
#[derive(Default)]
struct Written { back: Vec<Call>, again: Vec<Call>, first: Option<EventRef>, lines: usize }

#[derive(Default)]
pub struct Wish {
    /// It is shown although an event is open.
    pub open: bool,
    ask: AskBox,
    now: Now,
    jobs: Jobs<Todo>,
    /// The talk that is followed until it ends.
    follows: Option<u64>,
    /// Accept was pressed: these are written one after the other.
    left: Vec<Draft>,
    written: Written,
    /// Scripts of this talk that were written when a later one failed: they are not written a second time.
    done: HashSet<(i64, i64)>,
    /// How high the part under the talk was.
    tall: f32,
}

impl Wish {
    fn runs(&self) -> bool { self.now.state == "running" || self.follows.is_some() || self.jobs.running(|t| matches!(t, Todo::Ask(..))) }
    fn writes(&self) -> bool { !self.left.is_empty() || self.jobs.running(|t| matches!(t, Todo::Write(_))) }
    /// Lines wait for a yes, and it is not at work any more.
    pub fn waits(&self) -> bool { !self.now.drafts.is_empty() && !self.runs() }
    fn send(&mut self, text: String, files: Vec<String>, cx: &Cx) {
        let mut a = json!({ "text": text, "files": files, "more": !self.now.talk.is_empty() });
        if let Some(e) = &cx.shared.event { (a["device"], a["event"]) = (json!(e.device), json!(e.event)) }
        self.jobs.start(Todo::Ask(text, files), cx.run("programming", "ai_ask", a));
    }

    /// Once a frame, whatever is shown. Answers with the event to open: what was accepted stands there.
    pub fn follow(&mut self, cx: &mut Cx, shown: bool) -> Option<EventRef> {
        let mut go = None;
        for (t, r) in self.jobs.done() {
            match (t, r) {
                (Todo::Ask(..), Ok(v)) => { if let Ok(n) = serde_json::from_value::<Now>(v) { self.follows = Some(n.id); self.done.clear(); self.now = n } cx.ops.refresh("programming/ai ") }
                // What was written is not lost: it stands in the box again.
                (Todo::Ask(text, files), Err(e)) => { if self.ask.is_empty() { self.ask.text = text; self.ask.add(files.into_iter().map(Into::into)) } cx.error(&e) }
                (Todo::Write(d), Ok(v)) => {
                    let at = json!({ "device": d.device, "event": d.event });
                    for c in v["undo"].as_array().into_iter().flatten() { if let Some(op) = c["op"].as_str() { self.written.back.insert(0, Call::new("programming", op, c["args"].clone())) } }
                    let mut again = at;
                    (again["script"], again["expect"]) = (v["lines"].clone(), json!(d.mark));
                    self.written.again.push(Call::new("programming", "restore", again));
                    self.written.lines += d.lines.len();
                    self.written.first.get_or_insert_with(|| EventRef { device: d.device, event: d.event, variable: (d.device == crate::data::VARIABLES).then_some(d.event), title: d.title.clone() });
                    self.done.insert((d.device, d.event));
                    if self.left.is_empty() { go = self.finished(cx); self.now.drafts.clear(); self.now.needs.clear(); self.jobs.start(Todo::Drop, cx.run("programming", "ai_drop", json!({}))) }
                }
                (Todo::Write(d), Err(e)) => {
                    self.left.clear();
                    if self.written.first.is_some() { self.finished(cx); kit::toast::warn(cx.ctx, format!("Only a part was written. \"{}\" was not: {}", d.title, e.message)) } else { cx.error(&e) }
                }
                (Todo::Stop | Todo::New | Todo::Drop, Ok(v)) => { if let Ok(n) = serde_json::from_value::<Now>(v) && !n.state.is_empty() { self.now = n } cx.ops.refresh("programming/ai ") }
                (_, Err(e)) => cx.error(&e),
            }
        }
        if !cx.undo.busy() && !self.jobs.running(|t| matches!(t, Todo::Write(_))) && !self.left.is_empty() {
            let d = self.left.remove(0);
            let a = json!({ "device": d.device, "event": d.event, "parent": 0, "before": 0, "replace": d.replace, "xml": d.xml, "expect": d.mark });
            self.jobs.start(Todo::Write(d), cx.run("programming", "paste", a));
        }
        if shown || self.follows.is_some() {
            if let Some(v) = cx.ops.read::<Now>("programming", "ai", json!({})).value.filter(|v| v.id >= self.now.id && !v.state.is_empty() && !self.jobs.any() && !self.writes()) { self.now = (*v).clone() }
            if self.now.state == "running" { self.follows = Some(self.now.id); cx.ops.refresh("programming/ai "); cx.ctx.request_repaint_after(Duration::from_millis(400)) }
            else if self.follows == Some(self.now.id) && !self.now.state.is_empty() { self.follows = None }
        }
        go
    }
    fn finished(&mut self, cx: &mut Cx) -> Option<EventRef> {
        let w = std::mem::take(&mut self.written);
        cx.undo.push(Step { title: "put in what the AI drafted".into(), back: w.back, again: w.again });
        cx.ok(format!("{} written. Undo takes them out again.", lines(w.lines)));
        cx.ops.refresh("programming");
        w.first
    }

    /// `by_hand`: no event is open, so the other way to begin stands here too.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, by_hand: bool) {
        let ai = if cx.ops.has("ai") { cx.ops.read::<Ais>("ai", "list", json!({})).value } else { None };
        let off = ai.as_ref().filter(|a| !a.ready).map(|a| if a.says.is_empty() { "No AI is signed in on this computer.".to_string() } else { a.says.clone() });
        let (runs, fresh) = (self.runs(), self.now.talk.is_empty() && !self.jobs.running(|t| matches!(t, Todo::Ask(..))));
        if !fresh { controls::toolbar(ui, |ui| {
            controls::hint(ui, &self.now.ai.as_ref().map_or("The AI you chose drafts it.".to_string(), |n| format!("{n} drafts it. Nothing is in the house before you accept.")));
            if !runs && controls::link(ui, "Begin another").on_hover_text("Forgets this talk and its drafts").clicked() { self.jobs.start(Todo::New, cx.run("programming", "ai_new", json!({}))) }
        }); }
        let full = ui.available_rect_before_wrap();
        let foot = if self.tall > 0.0 { self.tall } else { 150.0 };
        let (talk, under) = full.split_top_bottom_at_y((full.bottom() - foot).max(full.top() + 60.0));
        let mut said = |me: &mut Wish, ui: &mut Ui| {
            if let Some(why) = &off { ui.horizontal_wrapped(|ui| { controls::hint(ui, why); if controls::link(ui, "Choose and sign in an AI").clicked() { cx.publish(Msg::Run("shell.sign_ins".into())) } }); }
            let why = if runs { "It is still at work".to_string() } else { off.clone().unwrap_or_default() };
            let hint = if fresh { "When we leave, turn off all lights and lock the doors" } else { "Answer it, or say what should be different" };
            if me.ask.show(ui, &AskLook { name: "Say what should happen", hint, rows: 3, send: if fresh { "Draft It" } else { "Send" }, off: &why, files: true }) {
                let (text, files) = me.ask.take();
                me.send(text, files.iter().map(|f| f.to_string_lossy().into_owned()).collect(), cx);
            }
        };
        if fresh {
            // Nothing was said yet: the box is what the page is about.
            egui::ScrollArea::vertical().id_salt("wish").auto_shrink([false, false]).show(ui, |ui| controls::padded(ui, |ui| {
                ui.add_space(8.0);
                ABOUT.line(ui);
                controls::hint(ui, &format!("For example: {}", ABOUT.example));
                ui.add_space(6.0);
                said(self, ui);
                if !by_hand { return }
                ui.add_space(22.0);
                controls::heading(ui, "Or by hand");
                for (icon, text) in [(Icon::Event, "1. Device Events: pick a device, then its event."), (Icon::Command, "2. Device Actions: pick a device, then what it should do."), (Icon::Add, "3. Add to Script, or drag it here.")] {
                    ui.horizontal(|ui| { icon.show(ui); ui.add(egui::Label::new(text).wrap()); });
                    ui.add_space(4.0);
                }
            }));
            return
        }
        let tall = kit::pane(ui, under, |ui| ui.scope(|ui| controls::padded(ui, |ui| said(self, ui))).response.rect.height());
        if (tall - self.tall).abs() > 0.5 { self.tall = tall; ui.ctx().request_repaint() }
        kit::pane(ui, talk, |ui| egui::ScrollArea::vertical().id_salt("wish talk").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| self.talk(ui, cx, off.is_none())));
    }

    fn talk(&mut self, ui: &mut Ui, cx: &mut Cx, ready: bool) {
        let c = colors();
        ui.spacing_mut().item_spacing.y = 6.0;
        for t in &self.now.talk {
            let me = t.who == "person";
            egui::Frame::new().fill(if me { c.accent_soft } else { c.raised }).corner_radius(CornerRadius::same(7)).inner_margin(Margin::symmetric(10, 7)).outer_margin(Margin { left: if me { 28 } else { 8 }, right: if me { 8 } else { 28 }, top: 2, bottom: 2 }).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(&t.text).color(c.strong)).selectable(true).wrap());
            });
        }
        let runs = self.runs();
        controls::padded(ui, |ui| {
            // While it works each step is told; afterwards only what came out counts.
            if runs {
                let n = self.now.steps.len();
                for (i, s) in self.now.steps.iter().enumerate() { ui.horizontal_wrapped(|ui| { if i + 1 == n { states::busy(ui) } else { Icon::Ok.show(ui); } ui.label(RichText::new(&s.text).color(if i + 1 == n { c.strong } else { c.muted })); }); }
                ui.horizontal(|ui| {
                    if n == 0 { states::busy(ui); ui.label("It begins..."); }
                    if self.now.seconds >= 1.0 { controls::hint(ui, &kit::when::lasts(self.now.seconds.floor())); }
                    if controls::button(ui, Icon::Stop, "Stop").clicked() { self.jobs.start(Todo::Stop, cx.run("programming", "ai_stop", json!({}))) }
                });
                return
            }
            let mut go_on = false;
            if matches!(self.now.state.as_str(), "failed" | "stopped") {
                let why = if self.now.state == "stopped" { "Stopped.".to_string() } else { self.now.error.clone().unwrap_or_else(|| "It could not go on.".into()) };
                states::note(ui, if self.now.state == "failed" { Icon::Warning } else { Icon::Info }, &why);
                go_on = true;
            }
            for n in &self.now.needs {
                ui.horizontal_wrapped(|ui| {
                    Icon::Add.show(ui);
                    ui.label(RichText::new(format!("First it needs {}", n.name)).color(c.strong));
                    controls::hint(ui, &n.why);
                });
                if controls::button(ui, Icon::Add, adds(&n.kind).0).clicked() { add(&n.kind, cx) }
            }
            go_on |= !self.now.needs.is_empty();
            if go_on && controls::button_with(ui, Icon::Play, "Go On", Tone::Normal, ready, "Choose and sign in an AI first").on_hover_text("It looks again what is there, and goes on").clicked() { self.send("Go on. Look again what is there now.".into(), vec![], cx) }
            if self.now.drafts.is_empty() { return }
            ui.add_space(4.0);
            for d in &self.now.drafts { draft(ui, d, self.done.contains(&(d.device, d.event))) }
            let look = shared::look_only(cx.ops);
            let writes = self.writes();
            ui.horizontal_wrapped(|ui| {
                let why = if look { shared::LOOK } else { "It is being written" };
                if controls::button_with(ui, Icon::Ok, "Accept", Tone::Primary, !look && !writes, why).on_hover_text("Writes exactly these lines. Undo takes them out again.").clicked() { self.left = self.now.drafts.iter().filter(|d| !self.done.contains(&(d.device, d.event))).cloned().collect() }
                if controls::button_with(ui, Icon::Close, "Refuse", Tone::Normal, !writes, why).on_hover_text("Nothing is written. Say below what should be different.").clicked() { self.now.drafts.clear(); self.now.needs.clear(); self.jobs.start(Todo::Drop, cx.run("programming", "ai_drop", json!({}))) }
                if writes { states::busy(ui) } else { controls::hint(ui, "Not in the house yet."); }
            });
        });
    }
}
/// The lines of one event, as they would stand there.
fn draft(ui: &mut Ui, d: &Draft, done: bool) {
    let c = colors();
    egui::Frame::new().stroke(egui::Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_top(|ui| { Icon::Event.show(ui); ui.add(egui::Label::new(RichText::new(&d.title).font(kit::theme::body_medium()).color(c.strong)).wrap()); });
        controls::hint(ui, &match (done, d.replace, d.has) {
            (true, ..) => "This one is written already.".to_string(), (_, _, 0) => "It has no script yet.".into(),
            (_, true, n) => format!("The whole script becomes this. {} that {} there now {}.", lines(n), if n == 1 { "is" } else { "are" }, if n == 1 { "goes" } else { "go" }),
            (_, _, n) => format!("Goes to the end, after the {} it has.", lines(n)),
        });
        for l in &d.lines {
            ui.horizontal_top(|ui| { ui.add_space(6.0 + 18.0 * l.depth as f32); if d.replace && d.has > 0 { ui.label(RichText::new("+").color(c.ok)); } ui.add(egui::Label::new(RichText::new(&l.text).color(c.text)).selectable(true).wrap()); });
        }
        for w in &d.warnings { states::note(ui, if w.level == "note" { Icon::Info } else { Icon::Warning }, &format!("{}: {}", w.line, w.text)) }
    });
}
/// The button for what is missing, and the command it stands for. Without one it is a page of the agents.
fn adds(kind: &str) -> (&'static str, Result<&'static str, &'static str>) {
    match kind {
        "variable" => ("Add Variable...", Ok("actions.variable")), "timer" => ("Add Timer...", Ok("actions.timer")), "macro" => ("Add Macro...", Ok("actions.macro")), "push" => ("Add Push Notification...", Ok("actions.push")),
        "email" => ("Add Email...", Ok("actions.email")), "announcement" => ("Add Announcement...", Ok("actions.announcement")), "schedule" => ("Open the Scheduler", Err("control4_agent_scheduler")), _ => ("Open Advanced Lighting", Err("control4_agent_adv_lighting")),
    }
}
fn add(kind: &str, cx: &mut Cx) {
    match adds(kind).1 {
        _ if shared::look_only(cx.ops) => kit::toast::info(cx.ctx, shared::LOOK),
        Ok(command) => cx.publish(Msg::Run(command.into())),
        Err(file) => {
            let of = |p: &Project| { fn find(l: &[crate::data::Item], f: &str) -> Option<i64> { l.iter().find_map(|i| if i.driver.as_deref().is_some_and(|d| d.starts_with(f)) { Some(i.id) } else { find(&i.children, f) }) } find(&p.nodes, file) };
            if let Some(id) = cx.ops.read::<Project>("programming", "tree", json!({})).value.and_then(|p| of(&p)) { cx.publish(Msg::OpenItem { area: "agents", id }) }
            cx.publish(Msg::Show("agents"));
        }
    }
}
