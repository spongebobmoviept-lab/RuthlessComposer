//! The AI on this computer that writes a plan or changes one: what it is doing, the house growing meanwhile,
//! what it said at the end, and asking it for a change.
use crate::data::{Ai, Look, Opened, many};
use crate::house::House;
use area::{Call, Cx, Job, Value, json};
use egui::{Align, Layout, RichText, Ui};
use kit::theme::{colors, sizes, small};
use kit::{Icon, controls, dialog, states};
use std::time::Duration;

/// Where the last words of the AI are kept, until somebody has read them: `{ plan, text }`.
const SAID: &str = "plan.said";

/// Words about a plan that stay above it until somebody has read them.
pub fn say(cx: &mut Cx, plan: &str, text: &str) { cx.settings.set(SAID, json!({ "plan": plan, "text": text })) }

/// What came out of a run.
pub enum End {
    /// It is written, under this name.
    Done(String),
    /// Stopped or gone wrong. The first version may be there all the same.
    Off(Option<String>),
}

#[derive(Default)]
pub struct Writer {
    ai: Ai,
    /// The run that is followed. Its end is told once.
    follows: Option<u64>,
    starts: Option<Job>,
    /// The house that grows, to look at.
    house: House,
    /// The run whose plan was opened as soon as there was one.
    opened: u64,
    /// The plan as it was before a change, and the same when the change is done: for Undo.
    before: Option<(String, Value)>,
    after: Option<(String, Value)>,
    /// Asking for a change: the plan it is about, and the words.
    asks: Option<String>,
    words: kit::AskBox,
}

impl Writer {
    /// The AI that is chosen under Sign-ins, when its program is on this computer ("Claude Code").
    pub fn program(&self) -> Option<&str> { self.ai.program.as_deref() }
    fn who(&self) -> &str { self.program().unwrap_or("The AI") }
    pub fn runs(&self) -> bool { self.starts.is_some() || self.ai.state == "running" }
    /// A whole new house is being written, and nothing of it is kept yet.
    pub fn begins(&self) -> bool { self.runs() && !self.ai.changes && self.ai.name.is_none() }
    /// It works on this plan.
    pub fn at(&self, plan: &str) -> bool { self.runs() && self.ai.name.as_deref() == Some(plan) }

    /// The first version of a new plan is kept: its name, once.
    pub fn first(&mut self) -> Option<String> {
        if self.ai.state != "running" || self.ai.changes || self.opened == self.ai.id { return None }
        let n = self.ai.name.clone()?;
        self.opened = self.ai.id;
        Some(n)
    }

    pub fn start(&mut self, cx: &mut Cx, text: &str, files: &[String]) {
        self.ai.steps.clear();
        self.starts = Some(cx.run("plan", "ai_start", json!({ "text": text, "files": files })));
    }
    pub fn ask(&mut self, plan: &str) { self.ask_with(plan, "") }
    /// The same with words that are there already; they can be changed.
    pub fn ask_with(&mut self, plan: &str, words: &str) { self.asks = Some(plan.into()); self.words = kit::AskBox::default(); self.words.text = words.into() }

    /// Once a frame. Tells how a run ended.
    pub fn follow(&mut self, cx: &mut Cx) -> Option<End> {
        if let Some(r) = self.starts.as_mut().and_then(Job::take) {
            self.starts = None;
            match r {
                Ok(v) => { if let Ok(a) = serde_json::from_value::<Ai>(v) { self.ai = a } self.follows = Some(self.ai.id) }
                Err(e) => { (self.before, self.ai) = (None, Ai { program: self.ai.program.take(), ..Ai::default() }); cx.error(&e) }
            }
            cx.ops.refresh("plan/ai");
        }
        let now = cx.ops.read::<Ai>("plan", "ai", json!({}));
        if let Some(v) = now.value.filter(|v| v.id >= self.ai.id && self.starts.is_none()) {
            if v.grows != self.ai.grows { cx.ops.refresh("plan/ai_draft") }
            self.ai = (*v).clone();
        }
        if self.runs() {
            // One that an AI over MCP began is followed as well.
            if self.ai.state == "running" { self.follows = Some(self.ai.id) }
            cx.ops.refresh("plan/ai ");
            cx.ctx.request_repaint_after(Duration::from_millis(400));
            return None;
        }
        // What it made of the plan is read first, so that Redo has it.
        if let Some((n, old)) = &self.after {
            let now = cx.ops.read::<Opened>("plan", "open", json!({ "name": n }));
            if !now.busy && let Some(o) = now.value {
                let keep = |p: &Value| Call::new("plan", "keep", json!({ "name": n, "plan": p }));
                if o.plan != *old { cx.did(format!("{}'s change of {n}", self.who()), keep(old), keep(&o.plan)) }
                self.after = None;
            }
        }
        if self.follows != Some(self.ai.id) || self.ai.state.is_empty() || self.ai.state == "idle" { return None }
        self.follows = None;
        cx.ops.refresh("plan");
        let name = self.ai.name.clone();
        self.after = self.before.take();
        Some(match (self.ai.state.as_str(), name) {
            ("done", Some(n)) => {
                if !self.ai.said.is_empty() { cx.settings.set(SAID, json!({ "plan": n, "text": self.ai.said })) }
                End::Done(n)
            }
            (s, n) => {
                if s == "failed" { cx.error(&area::AreaError::new(502, "ai", self.ai.error.clone().unwrap_or_else(|| "The plan was not written.".into()))) }
                End::Off(n)
            }
        })
    }

    /// The page while a new house is being written.
    pub fn growing(&mut self, ui: &mut Ui, cx: &mut Cx) {
        controls::pane_title(ui, &format!("{} is writing the plan", self.who()), |_| {});
        self.strip(ui, cx, true);
        let look = if self.ai.rooms == 0 { None } else { cx.ops.read::<Look>("plan", "ai_draft", json!({})).value.filter(|l| !l.floors.is_empty()) };
        self.house.draft = true;
        match look { Some(l) => { self.house.show(ui, &l); } None => states::empty(ui, Icon::AreaPlan, "The house shows up here", "Room by room, while it is being written.") }
    }

    /// What it does right now. `all`: with what it has done before.
    pub fn strip(&mut self, ui: &mut Ui, cx: &mut Cx, all: bool) {
        let c = colors();
        egui::Frame::new().fill(c.accent_soft).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let steps = &self.ai.steps;
            let last = steps.len().saturating_sub(1);
            let shown = if all { steps.len().saturating_sub(4) } else { last };
            for (i, s) in steps.iter().enumerate().skip(shown) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if i < last { Icon::Ok.show_with(ui, sizes().icon - 1.0, c.ok); ui.label(RichText::new(&s.text).color(c.muted)); return }
                    states::busy(ui);
                    ui.label(RichText::new(&s.text).color(c.strong));
                    if self.ai.devices > 0 { controls::hint(ui, &format!("{}, {} so far", many(self.ai.rooms, "room"), many(self.ai.devices, "device"))); }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if controls::button(ui, Icon::Stop, "Stop").on_hover_text("What it has kept so far stays").clicked() { cx.run("plan", "ai_stop", json!({})); }
                        ui.label(RichText::new(clock(self.ai.seconds)).font(small()).color(c.muted));
                    });
                });
            }
            if steps.is_empty() { ui.horizontal(|ui| {
                states::busy(ui);
                ui.label(format!("{} begins...", self.who()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if controls::button(ui, Icon::Stop, "Stop").clicked() { cx.run("plan", "ai_stop", json!({})); });
            }); }
        });
    }

    /// Its last words about this plan, until they are put away.
    pub fn said(&self, ui: &mut Ui, cx: &mut Cx, plan: &str) {
        let text = match cx.settings.get(SAID) { Some(s) if s["plan"] == plan => s["text"].as_str().unwrap_or("").to_string(), _ => return };
        let c = colors();
        let mut close = false;
        egui::Frame::new().fill(c.accent_soft).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                Icon::Ai.show_with(ui, sizes().icon, c.accent_hover);
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    close = controls::icon_button(ui, Icon::Close, "Put these words away").clicked();
                    ui.with_layout(Layout::top_down(Align::LEFT), |ui| egui::ScrollArea::vertical().id_salt("plan.said").max_height(110.0).show(ui, |ui| { { let w = ui.available_width().min(900.0); ui.set_max_width(w); } controls::value(ui, &text) }));
                });
            });
        });
        if close { cx.settings.set(SAID, Value::Null) }
    }

    /// "What should be different?"
    pub fn dialog(&mut self, ui: &mut Ui) -> Option<(String, String, Vec<String>)> {
        let plan = self.asks.clone()?;
        let (mut yes, mut no) = (false, false);
        let who = self.who().to_string();
        let words = &mut self.words;
        let open = dialog::show(ui.ctx(), &format!("Change {plan} with {who}"), 600.0, |ui| {
            controls::hint(ui, &format!("Say what should be different, or add the new proposal. {who} changes only that, and Undo takes it back."));
            ui.add_space(4.0);
            yes = words.show(ui, &kit::ask::AskLook { name: "What should be different", hint: "For example: put a keypad beside the bed that turns everything off. The TV in the den becomes a 65 inch LG. All outside lights go on at sunset.", rows: 6, send: "Change the plan", ..Default::default() });
        }, |ui| no = controls::button(ui, Icon::None, "Cancel").clicked());
        if yes || no || !open { self.asks = None }
        yes.then(|| { let (text, files) = self.words.take(); (plan, text, files.iter().map(|f| f.to_string_lossy().to_string()).collect()) })
    }
    /// The AI changes this plan as the words and the files say.
    pub fn change(&mut self, cx: &mut Cx, plan: &str, words: &str, files: &[String]) {
        self.before = cx.ops.read::<Opened>("plan", "open", json!({ "name": plan })).value.map(|o| (plan.to_string(), o.plan.clone()));
        self.ai.steps.clear();
        (self.ai.name, self.ai.changes) = (Some(plan.to_string()), true);
        self.starts = Some(cx.run("plan", "ai_start", json!({ "name": plan, "text": words, "files": files })));
    }
}

/// "0:43".
fn clock(s: f32) -> String { format!("{}:{:02}", s as u32 / 60, s as u32 % 60) }
