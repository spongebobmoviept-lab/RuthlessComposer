//! A switch that shows what was asked for until the device says so itself, as the slider beside it does.
//!
//! A controller answers a switch at once and the light reports a moment later. Drawn from the reports alone the switch flips,
//! goes back and flips again.
//!
//! ```ignore
//! waits: Waits<i64, bool>,                                                   // in the area
//! if let Some(on) = self.waits.switch(ui, id, reported, "", "Lamp on") { start(on) }   // send this
//! Err(e) => { self.waits.drop(&id); cx.error(&e) }                           // it was refused: show what is so
//! ```
use crate::controls;
use egui::{Context, Ui};
use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;

/// How long a device has to report what it was asked for. After that the report counts, whatever it says.
pub const PATIENCE: f64 = 4.0;

struct Asked<V> { to: V, since: f64, /** The device has reported something else than what was asked: from here on a report that fits is the answer. */ other: bool }
/// What was asked for, by device. Keep it in your area.
pub struct Waits<K, V>(HashMap<K, Asked<V>>);
impl<K, V> Default for Waits<K, V> { fn default() -> Self { Waits(HashMap::new()) } }
impl<K: Eq + Hash + Clone, V: PartialEq + Clone> Waits<K, V> {
    /// Something was asked of the device just now, while it reported `now`.
    pub fn ask(&mut self, ctx: &Context, key: K, to: V, now: &V) {
        let since = ctx.input(|i| i.time);
        // Switched on and off again before the first report: "off" is no answer yet, the light will first say "on".
        let other = *now != to;
        self.0.insert(key, Asked { to, since, other });
    }
    /// What to draw: what was asked for until the device reports it, at most [`PATIENCE`]; then what it reports.
    pub fn now(&mut self, ctx: &Context, key: &K, reported: V) -> V {
        let Some(a) = self.0.get_mut(key) else { return reported };
        let left = PATIENCE - (ctx.input(|i| i.time) - a.since);
        if reported != a.to { a.other = true }
        if left <= 0.0 || a.other && reported == a.to { self.0.remove(key); return reported }
        ctx.request_repaint_after(Duration::from_secs_f64(left));
        a.to.clone()
    }
    /// It was refused, or did not work: what the device reports is shown at once.
    pub fn drop(&mut self, key: &K) { self.0.remove(key); }
    pub fn waiting(&self, key: &K) -> bool { self.0.contains_key(key) }
    pub fn clear(&mut self) { self.0.clear() }
}
impl<K: Eq + Hash + Clone> Waits<K, bool> {
    /// The pill switch. Answers what to send when somebody switched it.
    pub fn switch(&mut self, ui: &mut Ui, key: K, reported: bool, text: &str, name: &str) -> Option<bool> {
        let mut on = self.now(ui.ctx(), &key, reported);
        if !controls::switch_named(ui, &mut on, text, name).changed() { return None }
        self.ask(ui.ctx(), key, on, &reported);
        Some(on)
    }
}
