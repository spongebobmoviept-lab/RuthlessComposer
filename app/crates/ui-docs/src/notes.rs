//! What the person wrote about a model: one note for each, the same in every project, kept on this computer.
use area::{Cx, Jobs, Value, json};
use egui::{Margin, RichText, TextEdit, Ui};
use kit::controls;
use kit::theme::{body, colors};
use serde::Deserialize;

/// Written down this long after the last letter, in seconds.
const REST: f64 = 0.7;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Answer { text: String }

#[derive(Default)]
pub struct Notes {
    /// Which device or note, as the ops want to know it.
    about: Value,
    text: String,
    /// What is on the disk. Nothing: not read yet.
    kept: Option<String>,
    /// Every text it had since it was opened. An answer that is on its way still may bring one of them; it is not news.
    had: Vec<String>,
    typed: f64,
    jobs: Jobs<Value>,
}

impl Notes {
    /// The note about a device. `about`: its `id`, its model, or the `key` of a note. What was typed is saved by itself.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, about: &Value, rows: usize) {
        if self.about != *about { self.leave(cx); *self = Notes { about: about.clone(), jobs: std::mem::take(&mut self.jobs), ..Default::default() } }
        let now = ui.input(|i| i.time);
        for (what, r) in self.jobs.done() {
            let Err(e) = r else { continue };
            cx.error(&e);
            // It stays open, and is tried again when somebody types, or after a while.
            if what == self.about { (self.kept, self.typed) = (Some(String::new()), now + 20.0) }
        }
        if let Some(a) = &cx.ops.read::<Answer>("docs", "note_get", about.clone()).value && !self.is_open() && !self.had.contains(&a.text) { (self.text, self.kept) = (a.text.clone(), Some(a.text.clone())); self.had.push(a.text.clone()) }
        let e = ui.add_enabled(self.kept.is_some(), TextEdit::multiline(&mut self.text).font(body()).desired_rows(rows).desired_width(f32::INFINITY).margin(Margin::symmetric(9, 7)).hint_text(RichText::new("A setting, a wire, a trick: whatever is worth remembering about this model").color(colors().faint)));
        let e = controls::named(e, "Your notes on this model");
        if e.changed() { self.typed = now }
        if self.is_open() {
            // A click somewhere else may lead to another page: then this is the last chance.
            let leaves = e.lost_focus() || ui.input(|i| !i.focused || i.pointer.any_pressed()) && !e.hovered();
            if leaves || now - self.typed > REST { self.write(cx) } else { ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((REST - (now - self.typed)).clamp(0.02, 20.0))) }
        }
        controls::hint(ui, if self.is_open() || self.jobs.any() { "Saving..." } else { "Your notes stay on this computer. You see them for every device of this model, in every project." });
    }
    /// Something is typed that is not on the disk.
    fn is_open(&self) -> bool { self.kept.as_ref().is_some_and(|k| *k != self.text) }
    fn write(&mut self, cx: &Cx) {
        let mut args = self.about.clone();
        args["text"] = json!(self.text);
        self.jobs.start(self.about.clone(), cx.run("docs", "note_set", args));
        self.kept = Some(self.text.clone());
        self.had.push(self.text.clone());
    }
    /// Another page is shown: nothing that was typed gets lost.
    pub fn leave(&mut self, cx: &Cx) { if self.is_open() { self.write(cx) } }
}
