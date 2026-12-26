//! Slow work: how far it is, how long it took the last time, whether one may leave, and Stop.
//!
//! ```ignore
//! let stop = Progress { title: "Back to Normal", now: "Restarting the 12th program", done: 12, total: 47, secs: since.elapsed().as_secs_f64(), last: Some(79.0), stop: Stop::Yes, ..Default::default() }.show(ui);
//! ```
//! In an area use `area::Run`, which measures and remembers the times.
use crate::controls::{self, Tone, hint};
use crate::theme::{body_medium, colors, small};
use crate::when::lasts;
use crate::{Icon, states};
use egui::{CornerRadius, Rect, RichText, Sense, Ui, vec2};

/// Whether it can be stopped.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stop<'a> {
    /// There is no such button.
    #[default]
    Never,
    Yes,
    /// Not now, and why: "The controller is writing the update".
    No(&'a str),
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Progress<'a> {
    pub title: &'a str,
    /// What it does at this moment. Empty: nothing is known.
    pub now: &'a str,
    /// `total` 0: nobody knows how much it is. Then the time of the last time says how far it is.
    pub done: u64,
    pub total: u64,
    /// How long it has been running, in seconds.
    pub secs: f64,
    /// How long it took the last time.
    pub last: Option<f64>,
    /// It does not go on without this page. The usual case is that one may leave, and that is said.
    pub stay: bool,
    pub stop: Stop<'a>,
}
impl Progress<'_> {
    /// How far it is, from 0 to 1. Judged by the last time it never says it is done before it is.
    pub fn part(&self) -> Option<f32> {
        if self.total > 0 { return Some((self.done.min(self.total) as f64 / self.total as f64) as f32) }
        self.last.filter(|l| *l > 0.0).map(|l| (self.secs / l).min(0.95) as f32)
    }
    /// What is left, in seconds, when that can be said honestly: from the last time, or from the pace of now.
    fn left(&self) -> Option<f64> {
        if let Some(l) = self.last.filter(|l| *l > 0.0) { let part = if self.total > 0 { self.done.min(self.total) as f64 / self.total as f64 } else { self.secs / l }; return (part < 0.95).then(|| (l * (1.0 - part)).max(1.0)) }
        (self.total > 0 && self.done > 0 && self.done < self.total && self.secs >= 3.0).then(|| self.secs / self.done as f64 * (self.total - self.done) as f64)
    }
    /// "12 of 47, 20 s so far, about 1 min left. Last time it took 1 min 19 s."
    pub fn says(&self) -> String {
        let mut v = Vec::new();
        if self.total > 0 { v.push(format!("{} of {}", self.done.min(self.total), self.total)) }
        v.push(format!("{} so far", lasts(self.secs.floor())));
        if let Some(l) = self.left() { v.push(format!("about {} left", lasts(if l > 90.0 { (l / 30.0).round() * 30.0 } else { l.ceil() }))) }
        v.join(", ") + "." + &self.last.map(|l| format!(" Last time it took {}.", lasts(l))).unwrap_or_default()
    }
    /// Draws it. True when Stop was pressed.
    pub fn show(&self, ui: &mut Ui) -> bool {
        let c = colors();
        let mut stop = false;
        egui::Frame::new().fill(c.raised).stroke(egui::Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(7)).inner_margin(egui::Margin::symmetric(12, 9)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                states::busy(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match self.stop { Stop::Never => {} Stop::Yes => stop = controls::button(ui, Icon::Stop, "Stop").clicked(), Stop::No(why) => { controls::button_with(ui, Icon::Stop, "Stop", Tone::Normal, false, why); } }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(RichText::new(if self.now.is_empty() { self.title.to_string() } else { format!("{}: {}", self.title, self.now) }).font(body_medium()).color(c.strong)).truncate()));
                });
            });
            let (r, bar) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
            let part = self.part();
            bar.widget_info(|| { let mut w = egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, format!("{}, how far", self.title)); w.value = part.map(|p| f64::from(p) * 100.0); w });
            ui.painter().rect_filled(r, CornerRadius::same(3), c.press);
            if let Some(p) = part { ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * p, r.height())), CornerRadius::same(3), c.accent); }
            ui.add(egui::Label::new(RichText::new(self.says()).font(small()).color(c.muted)).wrap());
            hint(ui, if self.stay { "Stay on this page until it is done." } else { "You can leave this page. It goes on, and a message tells you when it is done." });
        });
        // The seconds go on. Nothing is asked of the controller for it.
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        stop
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_says_how_far_it_is() {
        let p = Progress { title: "Back to Normal", done: 12, total: 47, secs: 20.4, last: Some(79.0), ..Default::default() };
        assert_eq!(p.says(), "12 of 47, 20 s so far, about 59 s left. Last time it took 1 min 19 s.");
        // The first time: by the pace of now, and not in the first moments.
        assert_eq!(Progress { last: None, ..p }.says(), "12 of 47, 20 s so far, about 1 min left.");
        assert_eq!(Progress { last: None, secs: 1.0, done: 1, ..p }.says(), "1 of 47, 1 s so far.");
        // Nobody knows how much it is: only the last time says something, and it is never "done" before it is.
        let p = Progress { secs: 60.0, last: Some(79.0), ..Default::default() };
        assert_eq!((p.says().as_str(), p.part().map(|x| (x * 100.0) as i32)), ("1 min so far, about 19 s left. Last time it took 1 min 19 s.", Some(75)));
        let long = Progress { secs: 300.0, ..p };
        assert_eq!((long.says().as_str(), long.part()), ("5 min so far. Last time it took 1 min 19 s.", Some(0.95)));
        assert_eq!((Progress { last: None, ..p }.says().as_str(), Progress { last: None, ..p }.part()), ("1 min so far.", None));
    }
}
