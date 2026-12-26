//! The proposal a plan was written from, to read again. It lies beside the plan and goes nowhere else.
use crate::Todo;
use area::{Cx, Jobs, json};
use egui::text::{LayoutJob, TextFormat};
use egui::{Label, TextEdit, Ui};
use kit::theme::{body, colors};
use kit::{Files, Icon, controls};

#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct Words { pub files: Vec<String>, pub text: String }

#[derive(Default)]
pub struct Source { find: String, typed: String, pick: Option<Files<String>>, /** It goes to the first place that has these words. */ seek: bool }

/// Where these words stand in a text, upper and lower case alike.
fn found(text: &str, words: &str) -> Vec<(usize, usize)> {
    let want: Vec<char> = words.trim().to_lowercase().chars().collect();
    if want.is_empty() { return vec![] }
    let all: Vec<(usize, char)> = text.char_indices().map(|(i, c)| (i, c.to_lowercase().next().unwrap_or(c))).collect();
    let (mut out, mut i) = (vec![], 0);
    while i + want.len() <= all.len() {
        if all[i..i + want.len()].iter().map(|a| a.1).eq(want.iter().copied()) { out.push((all[i].0, all.get(i + want.len()).map_or(text.len(), |a| a.0))); i += want.len() } else { i += 1 }
    }
    out
}

impl Source {
    /// Answers true when the tab is closed.
    pub(crate) fn show(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str, jobs: &mut Jobs<Todo>) -> bool {
        let read = cx.ops.read::<Words>("plan", "source", json!({ "name": name }));
        let Some(w) = read.show(ui, cx.ops, "Reading the proposal...") else { return false };
        let c = colors();
        let busy = jobs.running(|t| matches!(t, Todo::Source));
        let mut close = false;
        if let Some((n, paths)) = Files::show(&mut self.pick, ui.ctx()) { jobs.start(Todo::Source, cx.run("plan", "source_add", json!({ "name": n, "files": paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>() }))) }
        let file = |s: &mut Source| s.pick = Some(Files::many("Attach a proposal", "Attach", name.to_string()).kind("Proposals", &["pdf", "docx", "xlsx", "txt", "md"]));
        if w.text.is_empty() {
            controls::padded(ui, |ui| {
                { let w = ui.available_width().min(720.0); ui.set_max_width(w); }
                ui.add_space(8.0);
                controls::heading(ui, "Attach the proposal of this house");
                controls::hint(ui, "It stays on this computer beside the plan. It never goes into the project or the printouts.");
                ui.add_space(6.0);
                controls::named(ui.add(TextEdit::multiline(&mut self.typed).hint_text("Paste its words here, or choose the file").desired_rows(10).desired_width(f32::INFINITY)), "Words of the proposal");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if controls::button_with(ui, Icon::Open, "Choose a file...", controls::Tone::Normal, !busy, "One moment").clicked() { file(self) }
                    if controls::button_with(ui, Icon::Ok, "Attach these words", controls::Tone::Primary, !busy && !self.typed.trim().is_empty(), "Paste some words first").clicked() { jobs.start(Todo::Source, cx.run("plan", "source_add", json!({ "name": name, "text": self.typed.trim() }))); self.typed.clear() }
                    close = controls::button(ui, Icon::None, "Close").clicked();
                });
            });
            return close;
        }
        let hits = found(&w.text, &self.find);
        controls::toolbar(ui, |ui| {
            close = controls::button(ui, Icon::Left, "Close").clicked();
            if controls::button_with(ui, Icon::Add, "Add a file...", controls::Tone::Normal, !busy, "One moment").clicked() { file(self) }
            let r = controls::search(ui, &mut self.find, "Find in the proposal", 240.0);
            if r.changed() { self.seek = true }
            if !self.find.trim().is_empty() { controls::hint(ui, &match hits.len() { 0 => "Not in it".into(), 1 => "In one place".into(), n => format!("In {n} places") }); }
            else { controls::hint(ui, &w.files.join(", ")); }
        });
        let mut seek = std::mem::take(&mut self.seek);
        kit::scroll(ui, "plan.source", |ui| controls::padded(ui, |ui| {
            { let w = ui.available_width().min(820.0); ui.set_max_width(w); }
            let mut at = 0;
            for line in w.text.split('\n') {
                let end = at + line.len();
                let title = line.starts_with("## ");
                let mut job = LayoutJob::default();
                let font = if title { egui::FontId::new(kit::theme::sizes().title, kit::theme::semibold()) } else { body() };
                let plain = TextFormat { font_id: font, color: if title { c.strong } else { c.text }, ..Default::default() };
                let mark = TextFormat { background: c.amber.gamma_multiply(0.45), color: c.strong, ..plain.clone() };
                let mut from = at + if title { 3 } else { 0 };
                let (mut here, first) = (false, from);
                for (a, b) in hits.iter().filter(|h| h.0 >= first && h.1 <= end) { job.append(&w.text[from..*a], 0.0, plain.clone()); job.append(&w.text[*a..*b], 0.0, mark.clone()); from = *b; here = true }
                job.append(&w.text[from.min(end)..end], 0.0, plain);
                if line.trim().is_empty() { ui.add_space(8.0) } else {
                    let r = ui.add(Label::new(job).wrap().selectable(true));
                    if here && std::mem::take(&mut seek) { r.scroll_to_me(Some(egui::Align::Center)) }
                }
                at = end + 1;
            }
            ui.add_space(20.0);
        }));
        close
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn words_are_found_whatever_their_case() {
        let t = "Two TVs, one tv.\nÉtage";
        let v: Vec<&str> = super::found(t, "tv").into_iter().map(|(a, b)| &t[a..b]).collect();
        assert_eq!(v, ["TV", "tv"]);
        assert!(super::found(t, "étage").len() == 1 && super::found(t, " ").is_empty() && super::found("", "a").is_empty());
    }
}
