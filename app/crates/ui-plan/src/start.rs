//! A new plan: a proposal, an idea in somebody's own words, or a plan an AI has written.
use crate::Todo;
use crate::write::Writer;
use area::{Cx, Jobs, json};
use egui::{FontId, Frame, Margin, Ui, vec2};
use kit::theme::{colors, semibold, sizes};
use kit::ask::AskLook;
use kit::{About, AskBox, Files, Icon, controls, states};
use std::path::PathBuf;

pub const ABOUT: About = About {
    icon: Icon::AreaPlan, title: "Plan", what: "A plan is a whole house on paper, on this computer: rooms, devices, cables, keypads and what happens by itself. Nothing reaches a controller until you say so.",
    when: "Before a new house is built, or to see and print what a house you already have is made of.",
    example: "Add the proposal as a PDF and let your AI write the plan. Look through it, then press \"Load Project\" once a controller is there.",
    get: "A finished Control4 project in one go, printouts for the installers, and a guide for the customer.",
};

#[derive(Default)]
pub struct Start {
    /// What was said, and the files that go with it. Any AI gets both.
    pub ask: AskBox,
    /// There is an AI on this computer to look at them.
    eyes: bool,
    /// The text is a plan itself; found out when it changes.
    plan: bool,
    /// A plan of that name is here already.
    twin: bool,
    seen: usize,
    pick: Option<Files<()>>,
}

/// What somebody pasted is a plan, not a proposal.
fn is_plan(t: &str) -> bool { t.contains('{') && ["\"floors\"", "\"devices\"", "\"house\""].iter().any(|k| t.contains(k)) && c4_area_plan::keep::read(t).is_ok() }

/// The house of a plan somebody pasted: that is the name it gets.
fn house(t: &str) -> Option<String> { c4_area_plan::keep::read(t).ok()?["house"].as_str().map(|h| h.trim().to_string()) }

/// Where somebody goes from here.
pub enum Go { Plan(String), Page(&'static str), /** A house without a room, to fill by hand. */ Empty, /** The list of AIs, to choose one or sign in. */ Ais }
/// The house that is connected: its name, and the plan that is of it already.
pub struct Running { pub name: String, pub plan: Option<String> }

impl Start {
    /// What was not used yet is still there after the next start. `first`: this is the first look since the start.
    pub fn keep(&mut self, cx: &mut Cx, first: bool) {
        const DRAFT: &str = "plan.draft";
        if first && self.ask.is_empty() && let Some(d) = cx.settings.get(DRAFT) {
            let text = d["text"].as_str().unwrap_or_default().to_string();
            let files: Vec<_> = d["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(std::path::PathBuf::from)).filter(|f| f.is_file()).collect();
            (self.ask.text, self.seen) = (text, usize::MAX);
            self.ask.add(files);
        }
        let now = if self.ask.is_empty() { area::Value::Null } else { area::json!({ "text": self.ask.text, "files": self.ask.files }) };
        if cx.settings.get(DRAFT).unwrap_or(&area::Value::Null) != &now { cx.settings.set(DRAFT, now) }
    }
    pub fn clear(&mut self) { *self = Start { eyes: self.eyes, ..Default::default() } }
    /// Words out of a file came in.
    pub fn add(&mut self, text: &str) {
        if !self.ask.text.trim().is_empty() { self.ask.text.push_str("\n\n") }
        self.ask.text.push_str(text);
    }

    /// `kept`: the names of the plans that are here. `house`: the one that is connected.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn show(&mut self, ui: &mut Ui, cx: &mut Cx, jobs: &mut Jobs<Todo>, writer: &mut Writer, example: &str, kept: &[String], running: Option<Running>) -> Option<Go> {
        self.eyes = writer.program().is_some();
        let c = colors();
        let mut go = None;
        controls::pane_title(ui, "New plan", |_| {});
        kit::scroll(ui, "plan.start", |ui| Frame::new().inner_margin(Margin::symmetric(22, 14)).show(ui, |ui| {
            { let w = ui.available_width().min(860.0); ui.set_max_width(w); }
            ABOUT.line(ui);
            ui.add_space(4.0);
            if let Some(h) = running { controls::card(ui, &format!("{} is connected", h.name), |ui| match &h.plan {
                Some(p) => { controls::hint(ui, "This house has a plan. Look at the two side by side, and let either one take over from the other."); if controls::primary(ui, Icon::AreaPlan, &format!("Open the plan {p}")).clicked() { go = Some(Go::Plan(p.clone())) } }
                None => {
                    controls::hint(ui, "It has no plan yet. One click makes one from the house as it is: rooms, devices, connections, keypads and scenes. Nothing on the controller changes.");
                    let busy = jobs.running(|t| matches!(t, Todo::House));
                    ui.horizontal(|ui| {
                        if controls::button_with(ui, Icon::Download, &format!("Make a plan from {}", h.name), controls::Tone::Primary, !busy, "It is being made").clicked() { jobs.start(Todo::House, cx.run("plan", "from_house", json!({}))) }
                        if busy { states::busy(ui); controls::hint(ui, "Reads the whole house. That can take half a minute."); }
                    });
                }
            }); ui.add_space(10.0) }
            ui.label(egui::RichText::new("What should the house have?").font(FontId::new(sizes().title + 5.0, semibold())).color(c.strong));
            controls::hint(ui, &format!("Say it in your own words, or add a proposal. {}: PDF, Word, Excel, text, a drawing, a photo.", if kit::files::drops() { "Files can be dropped here" } else { "\"Add files...\" takes" }));
            ui.add_space(3.0);
            steps(ui);
            ui.add_space(6.0);
            let busy = jobs.running(|t| matches!(t, Todo::Brief | Todo::New | Todo::Read(_)));
            let who = writer.program().map(str::to_string);
            let rows = ((ui.clip_rect().height() - 420.0) / 18.0).clamp(6.0, 22.0) as usize;
            let send = if self.plan { "Open this plan".to_string() } else { match &who { Some(w) => format!("Write the plan with {w}"), None => "Copy for another AI".into() } };
            let runs = format!("{} is still writing the other one", who.as_deref().unwrap_or("The AI"));
            let off = if busy { "One moment" } else if who.is_some() && !self.plan && writer.runs() { &runs } else { "" };
            let yes = self.ask.show(ui, &AskLook { name: "What the house should have", hint: "For example: three floors. The kitchen has pendants, cans and lights under the cabinets, all on dimmers, a keypad at the door and music. A TV in the living room and one in the main bedroom. Shades in the living room that close at sunset...", rows, send: &send, off, files: true });
            self.sort(cx, jobs);
            if self.seen != self.ask.text.len() {
                self.seen = self.ask.text.len();
                self.plan = is_plan(&self.ask.text);
                self.twin = self.plan && house(&self.ask.text).is_some_and(|h| kept.iter().any(|k| k.eq_ignore_ascii_case(&h)));
                // A finished plan opens at once. One that would take the place of another asks.
                if self.plan && !self.twin && !busy { jobs.start(Todo::New, cx.run("plan", "keep", json!({ "plan": self.ask.text }))) }
            }
            if yes { if self.plan { jobs.start(Todo::New, cx.run("plan", "keep", json!({ "plan": self.ask.text }))) } else if who.is_some() { writer.start(cx, self.ask.text.trim(), &self.files()) } else { self.copy(cx, jobs, false) } }
            let off = if self.ask.is_empty() { "Put something in first" } else if busy { "One moment" } else { "" };
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if controls::button(ui, Icon::Building, "Start with an empty house...").on_hover_text("Add the rooms, devices, scenes and scripts by hand").clicked() { go = Some(Go::Empty) }
                kit::menu::button(ui, Icon::More, "Other ways", |ui| {
                    if who.is_some() && kit::menu::item_with(ui, Icon::Copy, "Copy for another AI", "", None, off).on_hover_text("Copies your words together with how a plan is written and the drivers on this computer. Paste it into any AI, and paste its answer here.").clicked() { self.copy(cx, jobs, false) }
                    if kit::menu::item_with(ui, Icon::Ai, "Copy for an AI connected to this program", "", None, off).on_hover_text("Shorter, for an AI that already works with this program (Settings, AI). It looks up the drivers itself, and the plan grows here while it writes.").clicked() { self.copy(cx, jobs, true) }
                    if kit::menu::item(ui, Icon::Open, "Open a plan file (.json)...", "").clicked() { self.open() }
                });
                if busy { states::busy(ui) }
            });
            ui.add_space(6.0);
            if self.plan && self.twin { controls::hint(ui, "A plan with this name is here already. Opening this one replaces it; the older version is kept."); }
            else if who.is_none() { controls::hint(ui, "Paste it into any AI chat, then paste its answer here."); }
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 16.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, if who.is_some() { c.ok } else { c.faint });
                ui.vertical(|ui| {
                    match &who { Some(w) => controls::hint(ui, &format!("{w} is on this computer. It uses your own account and takes one or two minutes. Your words and files go to its maker.")),
                        None => controls::hint(ui, "No AI is on this computer yet. Claude Code, Codex and Gemini CLI can write the plan here; each needs an account of its own.") };
                    if controls::link(ui, if who.is_some() { "Take another AI, or sign in again" } else { "Choose an AI..." }).clicked() { go = Some(Go::Ais) }
                });
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                controls::hint(ui, "Want to see one first?");
                if controls::link(ui, "Look at the example house").clicked() { go = Some(Go::Plan(example.to_string())) }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                controls::hint(ui, "A house that is already programmed can be changed without a plan, in");
                for (page, name, after) in [("system", "System Design", ","), ("connections", "Connections", "and"), ("script", "Programming", "")] {
                    if controls::link(ui, name).clicked() { go = Some(Go::Page(page)) }
                    if after == "," { ui.add_space(-4.0) }
                    if !after.is_empty() { controls::hint(ui, after); }
                }
            });
        }));
        if let Some((_, paths)) = Files::show(&mut self.pick, ui.ctx()) { self.ask.add(paths) }
        self.ask.add(ui.input(|i| i.raw.dropped_files.clone()).iter().map(|f| PathBuf::from(f.path().to_string_lossy().to_string())));
        go
    }
    fn files(&self) -> Vec<String> { self.ask.files.iter().map(|f| f.to_string_lossy().to_string()).collect() }

    pub(crate) fn open(&mut self) { self.pick = Some(Files::many("Open a proposal, a drawing or a plan", "Open", ()).kind("Proposals, drawings and photos", kit::ask::KINDS).kind("Plans", &["json"])) }

    fn copy(&self, cx: &mut Cx, jobs: &mut Jobs<Todo>, joined: bool) { jobs.start(Todo::Brief, cx.run("plan", "brief", json!({ "text": self.ask.text.trim(), "files": self.files(), "joined": joined }))) }

    /// A plan is opened. Everything else goes to the AI as it is; without one, its words are read into the text.
    fn sort(&mut self, cx: &mut Cx, jobs: &mut Jobs<Todo>) {
        for f in std::mem::take(&mut self.ask.files) {
            let path = f.to_string_lossy().to_string();
            let kind = path.rsplit('.').next().unwrap_or("").to_lowercase();
            if kind == "json" { jobs.start(Todo::New, cx.run("plan", "keep", json!({ "path": path }))) } else if self.eyes { self.ask.files.push(f) } else { jobs.start(Todo::Read(path.clone()), cx.run("plan", "proposal", json!({ "path": path }))) }
        }
    }
}

/// How it goes, in three steps.
fn steps(ui: &mut Ui) {
    let c = colors();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for (i, t) in ["Say it", "Look through the plan", "Load Project"].iter().enumerate() {
            if i > 0 { ui.add_space(12.0) }
            ui.label(egui::RichText::new((i + 1).to_string()).font(FontId::new(sizes().small, semibold())).color(c.accent_hover));
            controls::hint(ui, t);
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_plan_or_a_proposal() {
        assert!(super::is_plan("Sure, here:\n```json\n{ \"house\": \"X\", \"floors\": [] }\n```") && !super::is_plan("The house has {two} floors") && !super::is_plan("{ \"house\": \"X\", "));
    }
}
