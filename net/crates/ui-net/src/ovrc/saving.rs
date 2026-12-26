//! "Back up first", done where one stands: the backup of the connected controller runs behind the question or the card, and says there how it went.
use area::{Cx, Jobs, Value, json};
use egui::Ui;
use kit::{Icon, controls, states};
use std::time::{Duration, Instant};

enum Now { /** Look again then. The words: how far it is. */ Runs(Instant, String), /** When. OvrC's changes want one from the last hour. */ Done(Instant), Failed(String) }
enum Todo { Start, Look }

#[derive(Default)]
pub struct Saving { jobs: Jobs<Todo>, now: Option<Now> }
impl Saving {
    pub fn done(&self) -> bool { matches!(self.now, Some(Now::Done(_))) }
    pub fn runs(&self) -> bool { matches!(self.now, Some(Now::Runs(..))) }
    pub fn start(&mut self, cx: &Cx) {
        if self.runs() { return }
        self.now = Some(Now::Runs(Instant::now() + Duration::from_secs(1), String::new()));
        self.jobs.start(Todo::Start, cx.run("tools", "backup_start", json!({})));
    }
    /// Call it in every frame while it is on screen.
    pub fn work(&mut self, cx: &Cx) {
        for (todo, r) in self.jobs.done() {
            match (todo, r) {
                (Todo::Start, Ok(_)) => {}
                (Todo::Start, Err(e)) => self.now = Some(Now::Failed(format!("The backup did not start: {}", e.message))),
                (Todo::Look, r) => {
                    let v: Value = r.unwrap_or_default();
                    self.now = Some(match v["state"].as_str() {
                        Some("done") if v["complete"] != false => Now::Done(Instant::now()),
                        Some("done") => Now::Failed("The backup is not complete.".into()),
                        Some("failed") => Now::Failed(format!("The backup did not work: {}", v["error"].as_str().unwrap_or("no reason was given"))),
                        _ => Now::Runs(Instant::now() + Duration::from_secs(1), v["stage"].as_str().unwrap_or("").into()),
                    });
                }
            }
        }
        if let Some(Now::Runs(next, _)) = &self.now {
            if Instant::now() >= *next && !self.jobs.any() { self.jobs.start(Todo::Look, cx.run("tools", "backup_status", json!({}))) }
            cx.ctx.request_repaint_after(Duration::from_millis(300));
        }
    }
    /// How it goes. True: the backup window, to look at it.
    pub fn line(&self, ui: &mut Ui) -> bool {
        match &self.now {
            Some(Now::Runs(_, stage)) => { ui.horizontal(|ui| { states::busy(ui); ui.label(if stage.is_empty() { "The backup is being made...".into() } else { format!("The backup is being made. {stage}") }); }); false }
            Some(Now::Done(_)) => { states::note(ui, Icon::Ok, "The backup is done."); false }
            Some(Now::Failed(e)) => { states::note(ui, Icon::Error, e); controls::link(ui, "Open Backup and Restore").clicked() }
            None => false,
        }
    }
    /// The button, until there is a backup. True: it was clicked.
    pub fn button(&self, ui: &mut Ui, name: &str) -> bool { !matches!(self.now, Some(Now::Done(t)) if t.elapsed() < Duration::from_secs(3000)) && controls::button_with(ui, Icon::Backup, name, controls::Tone::Normal, !self.runs(), "The backup is being made...").on_hover_text("Saves the project of the controller you are connected to on this computer. You stay here.").clicked() }
}
/// The page of the program that has all backups.
pub fn page(cx: &mut Cx) { cx.publish(area::Msg::Show("tools")); cx.publish(area::Msg::Other { to: "tools", what: "open", data: json!("tools.backup") }) }
