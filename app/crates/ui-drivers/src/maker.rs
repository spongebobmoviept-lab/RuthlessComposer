//! The AI of the Workshop. One says what the driver should do; it asks what it has to know, writes the files, checks and
//! tries them on this computer and mends them. Every step stands here in plain words. Onto a controller it goes with a
//! button of the person only, a test room offered first; then the AI reads what the driver printed there.
use crate::data::{Project, Used};
use crate::dialogs::room_items;
use area::{Call, Cx, Jobs, Msg, json};
use egui::{RichText, Ui};
use kit::ask::AskLook;
use kit::controls::Tone;
use kit::pickers::pick;
use kit::{About, AskBox, Icon, colors, controls, dialog, states, toast};
use serde::Deserialize;
use std::time::Duration;

pub const ABOUT: About = About {
    icon: Icon::Ai, title: "Workshop", what: "Makes a driver of your own: say what it should do, and the AI writes it.",
    when: "When there is no driver for a device or a service, or the one there is lacks something.",
    example: "Write \"I want to make a Spotify driver\". It asks what it has to know, writes the driver, checks it, tries it on this computer and mends it.",
    get: "A driver file of your own. It goes on a controller only when you press the button, and a test room is offered first.",
};
/// How long the driver runs on the controller before the AI reads what it printed.
const SETTLE: f64 = 8.0;
const READ: &str = "The driver is on the controller now. Read what it printed there and look at its settings. Tell me whether it works, and mend what is wrong.";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Now { id: u64, state: String, ai: Option<String>, steps: Vec<Step>, said: String, error: Option<String>, seconds: f64, talk: Vec<Said>, folder: Option<String>, device: Option<i64>, changed: Changed }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Step { text: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Said { who: String, text: String }
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Changed { when: String, made: bool, files: Vec<String> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Ais { ready: bool, says: String }

/// What is said to it next.
#[derive(Clone)]
struct Words { text: String, files: Vec<String>, more: bool, device: Option<i64> }
enum Todo { Ask(Words), Stop, New, Back { folder: String, when: String }, Place { folder: String, name: String, room: Option<i64> } }
/// The driver as it runs on the controller, put there from here.
#[derive(Clone)]
struct Placed { folder: String, id: i64, name: String, version: String }
/// The question where to try it.
struct Place { folder: String, file: String, name: String, test: bool, room: Option<i64> }

#[derive(Default)]
pub struct Maker {
    ask: AskBox,
    now: Now,
    jobs: Jobs<Todo>,
    /// The talk that is followed until it ends, and how many steps were seen of it.
    follows: Option<u64>,
    steps: usize,
    /// Waits until everything typed in the editor is saved.
    words: Option<Words>,
    place: Option<Place>,
    placed: Option<Placed>,
    /// When the AI reads what the driver printed.
    reads: Option<f64>,
    /// This change was taken back: the button brings it again.
    taken: Option<String>,
    /// The driver of this talk that was opened already: once is enough, then the person may look at another one.
    opened: Option<String>,
    /// No AI can be asked now.
    off: bool,
    /// How high the part under the talk was.
    tall: f32,
}

fn tried(name: &str) -> String { format!("trying {name} on the controller") }
/// What the Workshop has to do for it.
pub enum Act { /** Save what was typed, then [`Maker::go`]. */ Save, Open(String), Reread, /** Save, then [`Maker::put`]. */ Place }

impl Maker {
    pub fn runs(&self) -> bool { self.now.state == "running" || self.follows.is_some() || self.jobs.running(|t| matches!(t, Todo::Ask(_))) }
    /// Something typed could not be saved, so it does not begin: the words stand in the box again.
    pub fn hold(&mut self) { if let Some(w) = self.words.take() && w.text != READ && self.ask.is_empty() { self.ask.text = w.text; self.ask.add(w.files.into_iter().map(Into::into)) } }
    /// Everything typed is on the disk: now it may begin.
    pub fn go(&mut self, folder: Option<&str>, cx: &Cx) {
        let Some(w) = self.words.take() else { return };
        // With these it can look at the open system. It gets those only that read.
        if let Some(p) = cx.ops.program() { c4_area_drivers::ai::give(p) }
        let mut a = json!({ "text": w.text, "files": w.files, "more": w.more });
        if let Some(f) = folder { a["folder"] = json!(f) }
        if let Some(d) = w.device { a["device"] = json!(d) }
        self.taken = None;
        self.opened = folder.map(str::to_string);
        self.jobs.start(Todo::Ask(w), cx.run("drivers", "workshop_ai_ask", a))
    }
    fn say(&mut self, text: &str, device: Option<i64>) { self.words = Some(Words { text: text.into(), files: vec![], more: true, device }) }
    /// The question where the driver should be tried.
    pub fn put(&mut self, folder: &str, file: &str, name: &str) { self.place = Some(Place { folder: folder.into(), file: file.into(), name: name.into(), test: true, room: None }) }

    /// Once a frame while the Workshop is open.
    pub fn follow(&mut self, cx: &mut Cx, open: Option<&str>) -> Vec<Act> {
        let mut out = vec![];
        for (todo, r) in self.jobs.done() {
            match (todo, r) {
                (Todo::Ask(_), Ok(v)) => { if let Ok(n) = serde_json::from_value::<Now>(v) { self.follows = Some(n.id); self.steps = 0; self.now = n } cx.ops.refresh("drivers/workshop_ai ") }
                // What was written is not lost: it stands in the box again.
                (Todo::Ask(w), Err(e)) => { if self.ask.is_empty() && w.text != READ { self.ask.text = w.text; self.ask.add(w.files.into_iter().map(Into::into)) } cx.error(&e) }
                (Todo::Stop, Ok(_)) => cx.ops.refresh("drivers/workshop_ai "),
                (Todo::New, Ok(v)) => { self.now = serde_json::from_value(v).unwrap_or_default(); self.placed = None; self.reads = None; cx.ops.refresh("drivers/workshop_ai ") }
                (Todo::Back { folder, when }, Ok(_)) => {
                    let (a, again) = (json!({ "folder": folder, "when": when }), self.taken.as_ref() == Some(&when));
                    let call = || Call::new("drivers", "workshop_ai_back", a.clone());
                    cx.did(if again { "bringing the AI's change of the driver again" } else { "taking back the AI's change of the driver" }, call(), call());
                    cx.ok(if again { "The AI's change is there again." } else { "The driver is what it was before the AI changed it." });
                    self.taken = (!again).then_some(when);
                    out.push(Act::Reread);
                }
                (Todo::Place { folder, name, room }, Ok(v)) => {
                    let mut a = json!({ "folder": folder, "confirm": true });
                    if let Some(r) = room { a["room"] = json!(r) }
                    let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
                    let name = if t("name").is_empty() { name } else { t("name") };
                    crate::back_to(cx, &tried(&name), &v, vec![Call::new("drivers", "workshop_place", a)]);
                    cx.ok(if v["again"] == true { format!("{name} runs version {} on the controller now.", t("version")) } else { format!("{name} is on the controller, in {}. Undo takes it out again.", if room.is_some() { "the room you chose" } else { "the room Driver test" }) });
                    self.placed = v["id"].as_i64().map(|id| Placed { folder, id, name, version: t("version") });
                    self.reads = self.placed.as_ref().map(|_| cx.ctx.input(|i| i.time) + SETTLE);
                }
                (_, Err(e)) => cx.error(&e),
            }
        }
        let read = cx.ops.read::<Now>("drivers", "workshop_ai", json!({}));
        if let Some(v) = read.value.filter(|v| v.id >= self.now.id && !v.state.is_empty() && !self.jobs.running(|t| matches!(t, Todo::Ask(_)))) { self.now = (*v).clone() }
        // One that was running when this page was opened is followed too.
        if self.now.state == "running" { self.follows = Some(self.now.id) }
        if self.follows.is_some() && self.now.folder.is_some() && self.now.folder != self.opened { self.opened = self.now.folder.clone(); if let Some(f) = self.opened.as_deref().filter(|f| open != Some(f)) { out.push(Act::Open(f.into())) } }
        // Undo took it out of the project again.
        if self.placed.as_ref().is_some_and(|p| cx.undo.next_redo() == Some(tried(&p.name).as_str())) { self.placed = None; self.reads = None }
        if self.now.steps.len() != self.steps && self.follows.is_some() { self.steps = self.now.steps.len(); out.push(Act::Reread) }
        if self.now.state == "running" {
            cx.ops.refresh("drivers/workshop_ai ");
            cx.ctx.request_repaint_after(Duration::from_millis(400));
        } else if self.follows == Some(self.now.id) && !self.now.state.is_empty() { self.follows = None; out.push(Act::Reread) }
        if self.words.is_some() { out.push(Act::Save) }
        out
    }

    /// The talk, what it does now, and the box to answer it. `open`: the driver that is open, with its file and name.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, open: Option<(&str, &str, &str)>, busy: bool) -> Option<Act> {
        let mut act = None;
        let ai = if cx.ops.has("ai") { cx.ops.read::<Ais>("ai", "list", json!({})).value } else { None };
        let off = ai.as_ref().filter(|a| !a.ready).map(|a| if a.says.is_empty() { "No AI is signed in on this computer.".to_string() } else { a.says.clone() });
        self.off = off.is_some();
        let runs = self.runs();
        // The talk was about another driver than the one that is open: here a new one begins.
        let other = !runs && self.now.folder.is_some() && self.now.folder.as_deref() != open.map(|o| o.0);
        let fresh = self.now.talk.is_empty() || other;
        let title = match &self.now.ai { Some(n) if !fresh => format!("Make a driver with {n}"), _ => "Make a driver with the AI".into() };
        controls::pane_title(ui, &title, |ui| {
            if (!fresh || self.now.error.is_some() && !other) && controls::icon_button(ui, Icon::Add, "Begin another talk").on_hover_text("Forgets this talk. The driver stays.").clicked() {
                if runs { toast::info(cx.ctx, "It is still at work. Stop it first.") } else { self.jobs.start(Todo::New, cx.run("drivers", "workshop_ai_new", json!({}))) }
            }
        });
        // Under the talk stand what can be done now and the box: they take their room first.
        let full = ui.available_rect_before_wrap();
        let foot = if self.tall > 0.0 { self.tall } else { 190.0 };
        let (talk, under) = full.split_top_bottom_at_y((full.bottom() - foot).max(full.top() + 60.0));
        kit::pane(ui, talk, |ui| egui::ScrollArea::vertical().id_salt("talk").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| self.talk(ui, cx, other)));
        let tall = kit::pane(ui, under, |ui| ui.scope(|ui| controls::padded(ui, |ui| {
            if let Some((folder, ..)) = open { act = self.next(ui, cx, folder, busy) }
            if let Some(why) = &off {
                ui.horizontal_wrapped(|ui| { controls::hint(ui, why); if controls::link(ui, "Choose and sign in an AI").clicked() { cx.publish(Msg::Run("shell.sign_ins".into())) } });
            }
            let hint = if fresh { if open.is_some() { "What should be different? For example: add a command that mutes it" } else { "I want to make a Spotify driver" } } else { "Answer it, or say what should be different" };
            let why = if runs { "It is still at work".to_string() } else { off.clone().unwrap_or_default() };
            let look = AskLook { name: "What should the driver do?", hint, rows: 3, send: if fresh { "Start" } else { "Send" }, off: &why, files: true, ..Default::default() };
            if self.ask.show(ui, &look) {
                let (text, files) = self.ask.take();
                let device = self.placed.as_ref().filter(|p| open.is_some_and(|o| o.0 == p.folder)).map(|p| p.id);
                self.words = Some(Words { text, files: files.iter().map(|f| f.to_string_lossy().into_owned()).collect(), more: !fresh, device });
                act = Some(Act::Save);
            }
        })).response.rect.height());
        if (tall - self.tall).abs() > 0.5 { self.tall = tall; ui.ctx().request_repaint() }
        self.question(ui, cx);
        act
    }

    fn talk(&mut self, ui: &mut Ui, cx: &mut Cx, other: bool) {
        let off = self.off;
        let c = colors();
        ui.spacing_mut().item_spacing.y = 6.0;
        if other || self.now.talk.is_empty() && !self.runs() && self.now.error.is_none() {
            ui.add_space(6.0);
            controls::padded(ui, |ui| {
                ui.label(RichText::new(ABOUT.example).color(c.text));
                controls::hint(ui, "Pages, manuals and pictures can be added to the question. It looks at the open house to help you, but it never changes anything there.");
                if off { controls::hint(ui, "Without an AI the Workshop works too: begin a driver yourself, or copy one."); }
            });
            return
        }
        for t in &self.now.talk {
            let me = t.who == "person";
            egui::Frame::new().fill(if me { c.accent_soft } else { c.raised }).corner_radius(egui::CornerRadius::same(7)).inner_margin(egui::Margin::symmetric(10, 7)).outer_margin(egui::Margin { left: if me { 28 } else { 8 }, right: if me { 8 } else { 28 }, top: 2, bottom: 2 }).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(&t.text).color(c.strong)).selectable(true).wrap());
            });
        }
        let runs = self.now.state == "running" || self.jobs.running(|t| matches!(t, Todo::Ask(_)));
        controls::padded(ui, |ui| {
            let n = self.now.steps.len();
            for (i, s) in self.now.steps.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    if runs && i + 1 == n { states::busy(ui) } else { Icon::Ok.show_with(ui, kit::sizes().icon - 1.0, c.muted); }
                    ui.label(RichText::new(&s.text).color(if runs && i + 1 == n { c.strong } else { c.muted }));
                });
            }
            if runs {
                ui.horizontal(|ui| {
                    if n == 0 { states::busy(ui); ui.label("It begins..."); }
                    if self.now.seconds >= 1.0 { controls::hint(ui, &kit::when::lasts(self.now.seconds.floor())); }
                    if controls::button(ui, Icon::Stop, "Stop").on_hover_text("What it has written so far stays").clicked() { self.jobs.start(Todo::Stop, cx.run("drivers", "workshop_ai_stop", json!({}))) }
                });
            } else if matches!(self.now.state.as_str(), "failed" | "stopped") {
                let why = match self.now.state.as_str() { "stopped" => "Stopped. What it has written so far is there.".to_string(), _ => self.now.error.clone().unwrap_or_else(|| "It could not go on.".into()) };
                states::note(ui, if self.now.state == "failed" { Icon::Warning } else { Icon::Info }, &why);
                if controls::button_with(ui, Icon::Play, "Go On", Tone::Normal, !off, "Choose and sign in an AI first").clicked() { self.say("Go on where you were.", None) }
            }
        });
    }

    /// What can be done with the driver now: take the change back, try it on the controller, read what it printed there.
    fn next(&mut self, ui: &mut Ui, cx: &mut Cx, folder: &str, busy: bool) -> Option<Act> {
        let mut act = None;
        let runs = self.runs();
        let c = &self.now.changed;
        let mine = self.now.folder.as_deref() == Some(folder);
        ui.horizontal_wrapped(|ui| {
            let placing = self.jobs.running(|t| matches!(t, Todo::Place { .. }));
            let why = if runs { "The AI is still at work on it" } else { "Working on it" };
            if controls::button_with(ui, Icon::Upload, "Try It on the Controller...", Tone::Normal, !runs && !busy && !placing, why).on_hover_text("Asks where first. A test room is offered.").clicked() { act = Some(Act::Place) }
            if placing { states::busy(ui) }
            if mine && !c.made && !c.files.is_empty() && !c.when.is_empty() {
                let again = self.taken.as_ref() == Some(&c.when);
                if controls::button_with(ui, if again { Icon::Redo } else { Icon::Undo }, if again { "Bring Its Change Again" } else { "Take Its Change Back" }, Tone::Normal, !runs && !busy, why).on_hover_text(format!("It changed {}.", c.files.join(", "))).clicked() {
                    self.jobs.start(Todo::Back { folder: folder.into(), when: c.when.clone() }, cx.run("drivers", "workshop_ai_back", json!({ "folder": folder, "when": c.when })))
                }
            }
        });
        if let Some(p) = self.placed.clone().filter(|p| p.folder == folder) {
            let time = ui.input(|i| i.time);
            ui.horizontal_wrapped(|ui| {
                controls::hint(ui, &format!("On the controller: {}, version {}.", p.name, p.version));
                if controls::link(ui, "Show it").clicked() { cx.publish(Msg::OpenItem { area: "system", id: p.id }) }
                match self.reads {
                    Some(at) if !runs && !self.off => {
                        controls::hint(ui, "The AI reads next what it printed there.");
                        if controls::link(ui, "Not now").clicked() { self.reads = None }
                        else if time >= at { self.reads = None; self.say(READ, Some(p.id)) } else { ui.ctx().request_repaint_after(Duration::from_secs_f64((at - time).max(0.05))) }
                    }
                    _ => if !runs && !self.off && controls::link(ui, "Read what it printed and mend it").clicked() { self.say(READ, Some(p.id)) },
                }
            });
        }
        act
    }

    /// Where it should be tried.
    fn question(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(p) = &mut self.place else { return };
        let project = cx.ops.read::<Project>("drivers", "in_project", json!({}));
        let used: Option<&Used> = crate::find::used_of(project.value.as_deref(), &p.file).filter(|u| !u.used_by.is_empty());
        let rooms = room_items(project.value.as_deref());
        let (mut yes, mut no) = (false, false);
        let ready = project.value.is_some() && (used.is_some() || p.test || p.room.is_some());
        let open = dialog::show(ui.ctx(), "Try It on the Controller", 500.0, |ui| {
            match used {
                Some(u) => { ui.label(format!("{} is in this house already, as {}. It gets the version from the Workshop. The one it has now is kept on this computer, and Undo puts it back.", p.name, u.used_by.iter().take(3).map(|b| b.name.as_str()).collect::<Vec<_>>().join(", "))); }
                None if project.value.is_none() => { ui.label(if project.busy { "Reading the rooms of the project..." } else { "The project could not be read, so nothing can be put there." }); }
                None => {
                    ui.label(format!("{} is built, put on the controller and added to the open house once. Undo takes it out again.", p.name));
                    ui.add_space(6.0);
                    controls::segments(ui, &mut p.test, &[(true, "In a test room"), (false, "In a room of the house")]);
                    if p.test { controls::hint(ui, "A new room \"Driver test\" is made for it, away from the rooms the customer uses. Undo removes the room too."); }
                    else { controls::row(ui, "Room", |ui| pick(ui, "try-room", &mut p.room, &rooms, "Choose a room", 0.0)); }
                }
            }
        }, |ui| {
            yes = controls::button_with(ui, Icon::None, "Put It on the Controller", Tone::Primary, ready, "Choose a room first").clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if yes {
            let room = if p.test || used.is_some() { None } else { p.room };
            let mut a = json!({ "folder": p.folder, "confirm": true });
            if let Some(r) = room { a["room"] = json!(r) }
            self.jobs.start(Todo::Place { folder: p.folder.clone(), name: p.name.clone(), room }, cx.run("drivers", "workshop_place", a));
            cx.ops.refresh("drivers/workshop_list");
        }
        if yes || no || !open { self.place = None }
    }
}
