//! "Save all guides of this project", and every guide there is: for a job without internet.
use crate::data::{Status, Work, size};
use area::{Cx, Job, Loaded, Value, json};
use egui::{RichText, Ui};
use kit::theme::{colors, small};
use kit::{Ask, Icon, controls, states};

/// Nothing was heard for so long, in seconds: ask how far it is.
const QUIET: f64 = 3.0;

#[derive(Default)]
pub struct Save {
    job: Option<Job>,
    /// What the last event said. Before the first one the op `status` knows.
    work: Option<Work>,
    /// The time of that event, and whether it came after the click.
    heard: f64,
    told: bool,
    /// An event got lost: what `status` says next counts.
    unsure: bool,
    /// The end that somebody has read.
    read: Option<i64>,
    /// Every guide there is: that is asked first.
    ask: Option<Ask<()>>,
}

impl Save {
    pub fn event(&mut self, data: &Value, now: f64) { if let Ok(w) = serde_json::from_value(data.clone()) { (self.work, self.heard, self.told, self.unsure) = (Some(w), now, true, false) } }
    pub fn running(&self) -> bool { self.work.as_ref().is_some_and(|w| w.state == "running") }
    pub fn start(&mut self, cx: &Cx) { self.begin(cx, "save_for_project") }
    fn begin(&mut self, cx: &Cx, op: &'static str) { if self.job.is_none() && !self.running() { (self.job, self.told) = (Some(cx.run("docs", op, json!({}))), false) } }
    /// `all`: the button stands over the list of every guide; how many there are, and how many of them are here.
    fn button(&mut self, ui: &mut Ui, cx: &Cx, all: Option<(usize, usize)>) {
        let free = self.job.is_none();
        if let Some((n, here)) = all {
            let why = if n == 0 { "The maker's list is not here yet" } else if n == here { "All of them are here" } else { "It has just begun" };
            if controls::button_with(ui, Icon::Download, "Save them all...", controls::Tone::Normal, free && n > here, why).on_hover_text("Puts every guide of the list on this computer, for jobs without internet").clicked() {
                self.ask = Some(Ask::new("Save every guide?", format!("{} guides come to this computer, one after the other, because the maker's site is asked politely. That takes a long time, and how much room they need is only known at the end. You can go on working, stop it at any time, and it goes on with the rest the next time.", n - here), "Save them all", ()))
            }
            return
        }
        let on = cx.ops.is_connected();
        let r = controls::button_with(ui, Icon::Download, "Save all guides of this project", controls::Tone::Normal, on && free, "Connect to a system first");
        if on && r.on_hover_text("Puts every useful guide of these devices on this computer, for a job without internet").clicked() { self.start(cx) }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, status: &Loaded<Status>, all: Option<(usize, usize)>) {
        if Ask::show(&mut self.ask, ui.ctx()).is_some() { self.begin(cx, "save_all") }
        let now = ui.input(|i| i.time);
        if let Some(r) = self.job.as_mut().and_then(Job::take) {
            self.job = None;
            // Its events can be faster than this answer. Then they are the news.
            match r { Ok(v) => if !self.told { self.event(&v, now) }, Err(e) => cx.error(&e) }
        }
        if let (true, false, Some(s)) = (self.unsure, status.busy, &status.value) { (self.work, self.unsure) = (Some(s.job.clone()), false) }
        if self.running() {
            if now - self.heard > QUIET { (self.heard, self.unsure) = (now, true); cx.ops.refresh("docs/status") }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(QUIET + 0.1));
        }
        let c = colors();
        let w = match (&self.work, &status.value) { (Some(w), _) => w.clone(), (None, Some(s)) => s.job.clone(), _ => Work::default() };
        match w.state.as_str() {
            "running" => {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::button(ui, Icon::Stop, "Stop").on_hover_text("What is saved by then stays").clicked() { self.job = Some(cx.run("docs", "save_stop", json!({}))) }
                        let part = if w.total > 0 { w.done as f32 / w.total as f32 } else { 0.0 };
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.add(egui::Label::new(RichText::new(if w.total > 0 { format!("{} of {}   {}", (w.done + 1).min(w.total), w.total, w.stage) } else { w.stage.clone() }).font(small()).color(c.text)).truncate());
                            ui.add(egui::ProgressBar::new(part).desired_height(6.0));
                        });
                    });
                });
            }
            "done" | "stopped" | "failed" if self.read != Some(w.finished.unwrap_or(0)) => {
                ui.horizontal(|ui| {
                    let (icon, ink) = match (w.state.as_str(), w.failed.is_empty()) { ("done", true) => (Icon::Ok, c.ok), ("failed", _) => (Icon::Offline, c.danger), _ => (Icon::Warning, c.warn) };
                    icon.show_with(ui, 16.0, ink);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::icon_button(ui, Icon::Close, "Close this message").clicked() { self.read = Some(w.finished.unwrap_or(0)) }
                        ui.vertical(|ui| ui.add(egui::Label::new(RichText::new(&w.stage).color(c.text)).wrap()));
                    });
                });
                let mut says = vec![];
                if w.saved > 0 { says.push(format!("{} new, {}", w.saved, size(w.bytes))) }
                if w.had > 0 { says.push(if w.had == 1 { "1 was here already".into() } else { format!("{} were here already", w.had) }) }
                if !says.is_empty() { controls::hint(ui, &says.join(", ")); }
                if !w.failed.is_empty() {
                    egui::CollapsingHeader::new(RichText::new(format!("{} could not be saved", w.failed.len())).font(small()).color(c.warn)).id_salt("failed").show(ui, |ui| for (n, f) in w.failed.iter().enumerate().take(30) {
                        // The same reason is said once.
                        if n > 0 && w.failed[n - 1].why != f.why { controls::hint(ui, &w.failed[n - 1].why); ui.add_space(3.0); }
                        ui.add(egui::Label::new(RichText::new(&f.title).color(c.text)).wrap());
                        if n + 1 == w.failed.len().min(30) { controls::hint(ui, &f.why); }
                    });
                }
                let every = w.what == "all";
                let on = every || cx.ops.is_connected();
                if (w.state != "done" || !w.failed.is_empty()) && controls::button_with(ui, Icon::Refresh, if w.state == "stopped" && w.failed.is_empty() { "Go on" } else { "Try again" }, controls::Tone::Normal, on && self.job.is_none(), "Connect to a system first").clicked() { if every { self.begin(cx, "save_all") } else { self.start(cx) } }
            }
            _ => {
                self.button(ui, cx, all);
            }
        }
        if self.job.is_some() { states::busy(ui) }
    }
}
