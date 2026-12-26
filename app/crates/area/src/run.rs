//! Slow work of a page: it measures itself, knows how long it took the last time, and says so.
//!
//! ```ignore
//! run: Option<Run>,                                                                // in the area
//! self.run = Some(Run::start(cx.settings, "tools.normal", "Back to Normal"));      // on the click, beside the job
//! if let Some(r) = &mut self.run { r.at(done, total, "Restarting Zigbee"); if r.show(ui, Stop::Yes) { self.jobs.stop(|_| true) } }
//! if let Some(r) = self.run.take() { r.end(cx.settings, true) }                    // when the job is over
//! ```
use crate::Settings;
use kit::progress::{Progress, Stop};
use std::time::Instant;

pub struct Run { key: String, pub title: String, now: String, done: u64, total: u64, since: Instant, last: Option<f64>, stay: bool }
fn place(key: &str) -> String { format!("took.{key}") }
impl Run {
    /// It begins now. `key` names the work and never changes; its time is kept under it, on this computer.
    pub fn start(settings: &Settings, key: &str, title: impl Into<String>) -> Run {
        Run { key: key.into(), title: title.into(), now: String::new(), done: 0, total: 0, since: Instant::now(), last: Run::last(settings, key), stay: false }
    }
    /// How long it took the last time, in seconds. Also for a button: "Takes about 1 min 19 s".
    pub fn last(settings: &Settings, key: &str) -> Option<f64> { settings.get(&place(key))?.as_f64().filter(|s| *s > 0.0) }
    /// It does not go on when the page is left.
    pub fn stay(mut self) -> Run { self.stay = true; self }
    /// How far it is, and what it does now. `total` 0: not known.
    pub fn at(&mut self, done: u64, total: u64, now: &str) { (self.done, self.total) = (done, total); if self.now != now { self.now = now.into() } }
    pub fn secs(&self) -> f64 { self.since.elapsed().as_secs_f64() }
    /// Draws it. True when Stop was pressed.
    pub fn show(&self, ui: &mut egui::Ui, stop: Stop) -> bool { Progress { title: &self.title, now: &self.now, done: self.done, total: self.total, secs: self.secs(), last: self.last, stay: self.stay, stop }.show(ui) }
    /// It is over. Only the time of one that ran to its end is worth keeping: `whole` is false for one that failed or was
    /// stopped. Answers how long it took, for the message: "Back to Normal, done in 1 min 19 s".
    pub fn end(self, settings: &mut Settings, whole: bool) -> String {
        let secs = self.secs();
        if whole { settings.set(&place(&self.key), (secs * 10.0).round().max(1.0) / 10.0) }
        kit::when::lasts(secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_whole_run_is_remembered() {
        let mut s = Settings::default();
        let mut r = Run::start(&s, "tools.normal", "Back to Normal");
        assert_eq!(r.last, None);
        r.since = Instant::now().checked_sub(std::time::Duration::from_secs(79)).unwrap();
        assert_eq!(r.end(&mut s, true), "1 min 19 s");
        assert_eq!(Run::last(&s, "tools.normal"), Some(79.0));
        // Stopped after a moment: that says nothing about how long it takes.
        Run::start(&s, "tools.normal", "Back to Normal").end(&mut s, false);
        assert_eq!(Run::start(&s, "tools.normal", "Back to Normal").last, Some(79.0));
    }
}
