//! After a restart or a reboot: follow the controller until it answers again, and say so. Nobody has to try by hand.
//!
//! The program reconnects by itself (`ui-shell/src/start.rs`), so for the connected controller only the connection is
//! watched. Another controller of the project is asked for in the list of them. One that gets a new address is looked for
//! there.
use area::{Cx, Job, json};
use egui::Ui;
use kit::{Icon, controls, states, theme};
use std::time::{Duration, Instant};

/// How long until something is said that it does not come back. One reboot took several minutes.
const LATE: Duration = Duration::from_secs(600);
/// Restarted, and yet always there: it was so quick that nobody saw it, or it never went.
const QUICK: Duration = Duration::from_secs(180);
const EACH: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seen { Wait, /** It was away and is there again. */ Back, /** It is away for too long. */ Late, /** It never went away. */ Still }
/// What the state of the line means. `gone`: it was away since.
pub fn see(there: bool, gone: &mut bool, since: Duration) -> Seen {
    if !there { *gone = true; return if since > LATE { Seen::Late } else { Seen::Wait } }
    if *gone { Seen::Back } else if since > QUICK { Seen::Still } else { Seen::Wait }
}
/// Its new address, and the one it had.
#[derive(Clone, PartialEq, Debug)]
pub struct Moves { pub to: String, pub from: String }
struct Follow { name: String, reboot: bool, other: Option<i64>, moves: Option<Moves>, since: Instant, next: Instant, gone: bool, seen: Seen, ask: Option<Job>, /** It answers at its new address; the old one still stands in the list of systems. */ done: bool }

#[derive(Default)]
pub struct Back { list: Vec<Follow>, forget: Option<(String, Job)> }
impl Back {
    /// `other`: the number of another controller; the connected one without it.
    pub fn follow(&mut self, name: &str, reboot: bool, other: Option<i64>, moves: Option<Moves>) {
        let now = Instant::now();
        self.list.retain(|f| f.other != other);
        self.list.push(Follow { name: name.into(), reboot, other, moves, since: now, next: now + EACH, gone: false, seen: Seen::Wait, ask: None, done: false });
    }

    /// Every picture, also while another area is open.
    pub fn over(&mut self, cx: &mut Cx) {
        if let Some((from, j)) = &mut self.forget && let Some(r) = j.take() {
            match r { Ok(_) => { cx.ok(format!("{from} is not in the list of systems any more")); cx.ops.refresh("shell/systems") } Err(e) => crate::oops::error(cx, &e) }
            self.forget = None;
        }
        let on = cx.ops.is_connected();
        let host = cx.ops.status()["host"].as_str().unwrap_or("").to_string();
        for f in self.list.iter_mut().filter(|f| !f.done) {
            cx.ctx.request_repaint_after(Duration::from_secs(1));
            let since = f.since.elapsed();
            let there = match (f.other, &f.moves) {
                // At its old address nobody waits for it: only the new one counts.
                (None, Some(m)) => {
                    if let Some(r) = f.ask.as_mut().and_then(Job::take) { f.ask = None; f.next = Instant::now() + EACH; let _ = r; }
                    if !on { f.gone = true }
                    let there = on && host == m.to;
                    if !there && f.gone && f.ask.is_none() && Instant::now() >= f.next { f.ask = Some(cx.run("shell", "connect", json!({ "host": m.to }))) }
                    there
                }
                (None, None) => on,
                (Some(id), _) => {
                    if f.ask.is_none() && Instant::now() >= f.next && on { f.ask = Some(cx.run("tools", "controllers_other", json!({}))) }
                    let Some(r) = f.ask.as_mut().and_then(Job::take) else { continue };
                    (f.ask, f.next) = (None, Instant::now() + EACH);
                    let Ok(v) = r else { continue };
                    let Some(online) = v["controllers"].as_array().into_iter().flatten().find(|c| c["id"] == id).and_then(|c| c["online"].as_bool()) else { continue };
                    online
                }
            };
            if f.moves.is_some() && there { f.gone = true }
            f.seen = see(there, &mut f.gone, since);
            let took = kit::when::lasts(since.as_secs_f64());
            match f.seen {
                Seen::Back => {
                    cx.ok(match &f.moves { Some(m) => format!("{} is back at {} after {took}.", f.name, m.to), None => format!("{} is back after {took}.", f.name) });
                    // The connected one has its values read again by the new connection.
                    if f.other.is_some() { for o in ["controllers_other", "sysman", "controller_health"] { cx.ops.refresh(&format!("tools/{o}")) } }
                    f.done = true;
                }
                Seen::Still if !f.reboot => f.done = true,
                _ => {}
            }
        }
        // One that moved keeps its line: the list of systems still has the old address.
        self.list.retain(|f| !f.done || f.moves.is_some());
    }

    /// The line on top of a page of Tools, for as long as something is on its way.
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let (mut away, mut connect, mut old) = (None, false, None);
        for (n, f) in self.list.iter().enumerate() {
            let took = kit::when::lasts(f.since.elapsed().as_secs_f64());
            let (name, what) = (&f.name, if f.reboot { "reboots" } else { "restarts" });
            controls::padded(ui, |ui| {
                if f.done && let Some(m) = &f.moves {
                    states::note(ui, Icon::Ok, &format!("{name} is at {} now. The list of systems still has it at {} too.", m.to, m.from));
                    ui.horizontal(|ui| {
                        if controls::button_with(ui, Icon::Delete, "Take the Old Address Away", controls::Tone::Normal, self.forget.is_none(), "One moment").on_hover_text("Only out of the list on this computer").clicked() { old = Some((n, m.from.clone())) }
                        if controls::button(ui, Icon::Close, "Leave It").clicked() { away = Some(n) }
                    });
                    return;
                }
                match f.seen {
                    Seen::Late => states::note(ui, Icon::Warning, &format!("{name} is not back after {took}. Look whether it has power and whether its light is on. The program goes on looking for it.")),
                    Seen::Still => states::note(ui, Icon::Warning, &format!("{name} was told to reboot {took} ago, but it never went away. It may not have done it.")),
                    _ => { ui.horizontal(|ui| { states::busy(ui); let where_ = f.moves.as_ref().map(|m| format!(" It comes back at {}.", m.to)).unwrap_or_default(); ui.add(egui::Label::new(format!("{name} {what}, {took} so far.{where_} {} The program connects again by itself: you can go on somewhere else.", if f.reboot { "A reboot takes a few minutes." } else { "This takes a minute or two." })).wrap()); }); }
                }
                if matches!(f.seen, Seen::Late | Seen::Still) {
                    ui.horizontal(|ui| {
                        if f.other.is_none() && !cx.ops.is_connected() && controls::button(ui, Icon::Connect, "Connect to a System").clicked() { connect = true }
                        if controls::button(ui, Icon::Close, "Stop Looking").clicked() { away = Some(n) }
                    });
                }
                ui.add_space(theme::sizes().pad / 2.0);
            });
        }
        if let Some((n, from)) = old { self.forget = Some((from.clone(), cx.run("shell", "forget_system", json!({ "host": from })))); self.list.remove(n); }
        if let Some(n) = away { self.list.remove(n); }
        if connect { cx.publish(area::Msg::Run(CONNECT.into())) }
    }
}
const CONNECT: &str = "shell.connect";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_reboot_is_followed_to_its_end() {
        let s = Duration::from_secs;
        let mut gone = false;
        assert_eq!(see(true, &mut gone, s(5)), Seen::Wait, "it has not gone yet");
        assert_eq!(see(false, &mut gone, s(20)), Seen::Wait);
        assert_eq!(see(true, &mut gone, s(105)), Seen::Back);
        assert_eq!(see(false, &mut false, s(700)), Seen::Late);
        assert_eq!(see(true, &mut false, s(200)), Seen::Still, "told to reboot, but it never went away");
    }
}
