//! The windows on top of everything: status chips, questions before leaving, the command palette and
//! the list of shortcuts.
use crate::desk::Access;
use crate::settings::Tab;
use crate::{After, Leaving, Parts, Todo, Tone, Window, button_with, chip, wrap};
use area::log::{Filter, Level, log};
use area::{Msg, Cx, Value, json};
use egui::{Context, Id, RichText, Ui};
use kit::{Icon, colors, controls, dialog, states};
use std::time::Duration;

/// Files the person asked for go where downloads go. A copy with its own settings keeps its own.
pub fn save_file(name: &str, text: &str) -> std::io::Result<String> {
    let dir = match std::env::var_os("COMPOSER_CONFIG") { Some(d) => d.into(), None => { let h = crate::setup::home(); let d = h.join("Downloads"); if d.is_dir() { d } else { h } } };
    let p = dir.join(name);
    std::fs::write(&p, text)?;
    Ok(p.display().to_string())
}

/// One thing that went wrong is written down in more than one place (the call, the message, the connection): count it once.
fn once(all: Vec<area::log::Entry>) -> Vec<area::log::Entry> {
    let mut out: Vec<area::log::Entry> = vec![];
    for e in all {
        // The call also notes its code and what it was called with: only the sentence before that is the same everywhere.
        let said = |t: &str| t.split(" [").next().unwrap_or(t).to_string();
        let (a, near) = (said(&e.text), |o: &area::log::Entry| o.ms.abs_diff(e.ms) < 3000);
        let same = |o: &area::log::Entry| o.cause != 0 && o.cause == e.cause || near(o) && { let b = said(&o.text); a.contains(&b) || b.contains(&a) };
        if e.text.is_empty() || !out.iter().any(same) { out.push(e) }
    }
    out
}

impl Parts {
    /// The controller runs out of memory: said here, on every page, because it makes everything slow and looks like many other faults.
    fn memory_chip(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if !cx.ops.is_connected() || !cx.ops.has("tools") { return }
        const EVERY: Duration = Duration::from_secs(300);
        let l = cx.read("tools", "memory_left", json!({}));
        if l.at.is_some_and(|t| t.elapsed() > EVERY) && !l.busy { cx.ops.refresh("tools/memory_left") }
        let Some(v) = l.value.filter(|v| v["state"] == "bad") else { return };
        ui.ctx().request_repaint_after(EVERY);
        if chip(ui, Icon::Error, "Controller almost out of memory", colors().danger, &format!("{} Click to see which driver takes it, and to restart it.", v["says"].as_str().unwrap_or(""))).clicked() {
            self.window = None;
            cx.publish(Msg::Show("tools"));
            cx.publish(Msg::Other { to: "tools", what: "open", data: json!("tools.memory") });
        }
    }
    pub(crate) fn status_ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let c = colors();
        let (demo, ai, clients, last, user, open, door) = { let d = self.desk.get(); (d.keep.demo, d.keep.ai, d.ai.clients.clone(), d.ai.last.clone(), d.cloud.as_ref().filter(|c| c.is_signed_in()).and_then(|c| c.user().map(str::to_string)), d.keep.log_open, d.ai.door.clone()) };
        self.chips.clear();
        let r = chip(ui, Icon::Account, user.as_deref().unwrap_or("Dealer Account"), if user.is_some() { c.text } else { c.muted }, if user.is_some() { "Signed in. Click for the account" } else { "No account is signed in. Click to sign in" });
        self.chips.push((r.rect, Tab::Account));
        if r.clicked() { self.open(Tab::Account); self.opened = true }
        self.house_chip(ui, cx);
        self.memory_chip(ui, cx);
        let (text, ink, tip) = match (&clients[..], ai) {
            (_, Access::Off) => ("AI off".into(), c.muted, "An AI cannot join".to_string()),
            ([], _) if matches!(door, Some(Err(_))) => ("AI".into(), c.warn, door.and_then(Result::err).unwrap_or_default()),
            ([], _) => ("AI".into(), c.muted, "No AI is connected. Click to connect one".into()),
            (all, a) => (all.iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(", "), c.accent_hover, format!("{}. {}", if a == Access::Change { "It can look and change things" } else { "It can only look" }, last.map_or("It has done nothing yet".into(), |(_, _, what, ok)| format!("Last: {what}{}", if ok { "" } else { " (refused or failed)" })))),
        };
        let r = chip(ui, Icon::Ai, &text, ink, &tip);
        self.chips.push((r.rect, Tab::Ai));
        if r.clicked() { self.open(Tab::Ai); self.opened = true }
        if demo && chip(ui, Icon::Hidden, "Demo Mode", c.warn, "Real names are hidden. Click to show them again").clicked() { let mut d = self.desk.get(); d.keep.demo = false; d.changed() }
        // Every error since the start, and those that nobody saw yet.
        let every = once(log().find(&Filter { level: Some(Level::Error), ..Default::default() }, 99));
        let errors: Vec<&area::log::Entry> = every.iter().filter(|e| !open && e.seq > self.seen_error).collect();
        let bad = errors.len();
        // The newest one is told right here; the click shows them all, and only them.
        let tip = errors.last().map_or(String::new(), |e| format!("{}{}\nClick to read {} in the Composer Logs.", if e.area.is_empty() { String::new() } else { format!("{}: ", e.area) }, e.text.chars().take(300).collect::<String>(), if bad == 1 { "it" } else { "all of them" }));
        if bad > 0 && chip(ui, Icon::Error, &format!("{bad} error{}", if bad == 1 { "" } else { "s" }), c.danger, &tip).clicked() { self.log.errors(errors.first().map(|e| e.seq)); let mut d = self.desk.get(); d.keep.log_open = true; d.changed() }
        // Read and closed: the button stays, quiet, and opens the same errors again.
        else if bad == 0 && !every.is_empty() && chip(ui, Icon::Error, "Errors", c.muted, &format!("{} since the program was started, all of them seen. Click to read {} again", if every.len() == 1 { "1 error".into() } else { format!("{} errors", every.len()) }, if every.len() == 1 { "it" } else { "them" })).clicked() { self.log.errors(every.last().map(|e| e.seq)); let mut d = self.desk.get(); d.keep.log_open = true; d.changed() }
        // Always there: who closed the log finds it again in the same place.
        if chip(ui, Icon::Log, "Log", if open { c.text } else { c.muted }, if open { "Click to close the Composer Logs" } else { "What this program, the controller and an AI just did. Click to open the Composer Logs" }).clicked() { let mut d = self.desk.get(); d.keep.log_open = !open; d.changed() }
        // What goes on without a window of its own.
        let work = area::c4_ctx::work::now();
        if !work.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(700));
            let backup = work.iter().any(|w| w.contains("backup"));
            if chip(ui, Icon::Sync, &format!("Working: {}", work.join(", ")), c.accent_hover, if backup { "Not finished yet. Click to see how far it is" } else { "Not finished yet. Closing the program now would cut it off" }).clicked() && backup && self.leaving.is_none() { self.leaving = Some(Leaving::Saving { then: After::Stay, job: None, asked: std::time::Instant::now() }) }
        }
        let s = cx.ops.status();
        let why = s["untested"].as_str().map_or("This system is marked look only: nothing on it can be changed from this program. Click to allow changes again".into(), |v| format!("Composer was not tested with version {v} of the controller yet, so nothing on it can be changed. Click to allow changes"));
        if s["read_only"] == true && chip(ui, Icon::Lock, Self::LOOK_ONLY, c.warn, &why).clicked() { self.look_only(cx) }
    }

    pub(crate) fn windows(&mut self, ctx: &Context, cx: &mut Cx) {
        match self.window {
            Some(Window::Settings) => self.settings_ui(ctx, cx),
            Some(Window::Palette) => self.palette_ui(ctx, cx),
            Some(Window::Shortcuts) => self.shortcuts_ui(ctx, cx),
            Some(Window::History) => self.history_ui(ctx, cx),
            Some(Window::Connect) => self.switch_ui(ctx, cx),
            Some(Window::Coming) => self.coming_ui(ctx, cx),
            None => {}
        }
        if self.window != Some(Window::Settings) { let mut d = self.desk.get(); d.preview = None }
        self.leaving_ui(ctx, cx);
    }

    fn leaving_ui(&mut self, ctx: &Context, cx: &mut Cx) {
        match &mut self.leaving {
            None => {}
            Some(Leaving::Ask(then)) => {
                let then = *then;
                let name = if cx.shared.project.is_empty() { "this system".to_string() } else { format!("\"{}\"", cx.shared.project) };
                let (title, go) = if then == After::Exit { (format!("{} Composer?", kit::keys::quit()), format!("{} without a backup", kit::keys::quit())) } else { (format!("Disconnect from {name}?"), "Disconnect without a backup".to_string()) };
                let steps = cx.undo.stay().iter().filter(|s| !**s).count();
                let (mut pick, mut cancel, mut history) = (None, false, false);
                let mut ask = self.desk.get().keep.ask_backup;
                let was = ask;
                let open = dialog::show(ctx, &title, 520.0, |ui| {
                    ui.label("Make a backup first?");
                    controls::hint(ui, "Your changes are already in the controller. The backup is a copy on this computer.");
                    if steps > 0 { ui.horizontal_wrapped(|ui| {
                        controls::hint(ui, &format!("{} can still be undone. That list is gone once you leave.", if steps == 1 { "1 change".to_string() } else { format!("{steps} changes") }));
                        history = controls::link(ui, "Show Undo History").clicked();
                    }); }
                    controls::switch(ui, &mut ask, "Ask this every time");
                    if !ask { controls::hint(ui, "You can turn this on again in Settings, General."); }
                }, |ui| {
                    if button_with(ui, Icon::Backup, "Back up first", Tone::Primary, true, "").clicked() { pick = Some(true) }
                    if button_with(ui, Icon::None, &go, Tone::Normal, true, "").clicked() { pick = Some(false) }
                    cancel = button_with(ui, Icon::None, "Cancel", Tone::Quiet, true, "").clicked();
                });
                if ask != was { let mut d = self.desk.get(); d.keep.ask_backup = ask; d.changed() }
                match pick {
                    Some(true) => self.backup(then, cx),
                    Some(false) => self.leave(then, cx),
                    None => if cancel || history || !open { self.leaving = None; self.next = None; if history { self.window = Some(Window::History) } }
                }
            }
            Some(Leaving::Saving { then, job, asked }) => {
                let then = *then;
                if asked.elapsed() > Duration::from_millis(400) && job.as_ref().is_none_or(|j| j["state"] == "running") && !self.jobs.running(|t| matches!(t, Todo::Progress | Todo::Backup)) {
                    *asked = std::time::Instant::now();
                    self.jobs.start(Todo::Progress, cx.run("tools", "backup_status", json!({})));
                }
                let j = job.clone().unwrap_or(Value::Null);
                let over = j["state"] == "failed" || j["state"] == "done";
                if !over { ctx.request_repaint_after(Duration::from_millis(400)) }
                let (mut close, mut go) = (false, false);
                let open = dialog::show(ctx, "Back up", 460.0, |ui| {
                    if over {
                        states::note(ui, Icon::Warning, if j["state"] == "failed" { "The backup did not work. Nothing on the controller was changed." } else { "The backup is not complete. Some parts could not be read." });
                        if let Some(e) = j["error"].as_str() { controls::value(ui, e); }
                    } else {
                        ui.horizontal(|ui| { states::busy(ui); ui.label(j["stage"].as_str().filter(|s| !s.is_empty()).unwrap_or("Starting the backup")); });
                        let (d, t) = (j["done"].as_f64().unwrap_or(0.0), j["total"].as_f64().unwrap_or(0.0));
                        if t > 0.0 { ui.add(egui::ProgressBar::new((d / t) as f32).desired_height(6.0)); }
                    }
                    if let Some(f) = j["folder"].as_str() { controls::hint(ui, f); }
                }, |ui| {
                    if over { close = button_with(ui, Icon::None, "Close", Tone::Primary, true, "").clicked(); if then != After::Stay { go = button_with(ui, Icon::None, &if then == After::Exit { format!("{} anyway", kit::keys::quit()) } else { "Disconnect anyway".to_string() }, Tone::Danger, true, "").clicked() } }
                    else { close = button_with(ui, Icon::None, "Go on in the background", Tone::Normal, true, "").clicked() }
                });
                if go { self.leave(then, cx) } else if close || !open { self.leaving = None; self.next = None; if !over { self.background = Some(std::time::Instant::now()) } }
            }
        }
    }

    /// Another house answered than the one that was chosen.
    fn wrong_ui(&mut self, ctx: &Context, cx: &mut Cx) {
        let Some((now, want, sure)) = self.wrong.clone() else { return };
        if !cx.ops.is_connected() { self.wrong = None; return }
        let (mut right, mut off) = (false, false);
        let now = if now.is_empty() { "another system" } else { &now };
        let open = dialog::show(ctx, &format!("This is \"{now}\", not \"{want}\""), 440.0, |ui| {
            ui.label(if sure { "Another controller answered at this address than the last time. It is another house, or this house got a new controller." } else { "Another system answered at this address, or the project was renamed." });
            if sure { controls::hint(ui, &format!("Both stay in the list. Nothing you do here goes to \"{want}\".")); }
        }, |ui| {
            right = button_with(ui, Icon::None, "It is right", Tone::Primary, true, "").clicked();
            off = button_with(ui, Icon::Disconnect, "Disconnect", Tone::Normal, true, "").clicked();
        });
        if right || off || !open { self.wrong = None }
        if off { self.want(After::Disconnect, cx) }
    }

    /// Control4 brought out a version nobody tried this program on yet.
    fn untested_ui(&mut self, ctx: &Context, cx: &mut Cx) {
        let Some(v) = self.untested.clone().filter(|_| self.wrong.is_none()) else { return };
        if !cx.ops.is_connected() { self.untested = None; return }
        let (mut look, mut change) = (false, false);
        let open = dialog::show(ctx, "Not tested with this version yet", 460.0, |ui| {
            ui.label(format!("This controller runs version {v}. Composer was tested up to version {}.", area::c4_ctx::tested::NEWEST));
            ui.label("You can look at everything. Changes are switched off, so that nothing in the house breaks.");
            controls::hint(ui, "A newer Composer may already know this version: Help > Check for Updates.");
        }, |ui| {
            look = button_with(ui, Icon::Lock, "Look only", Tone::Primary, true, "").clicked();
            change = button_with(ui, Icon::None, "Allow changes...", Tone::Normal, true, "").clicked();
        });
        if look || change || !open { self.untested = None }
        if change { self.look_only(cx) }
    }

    /// Questions that stand over every screen, and work that goes on from frame to frame.
    pub(crate) fn questions(&mut self, ctx: &Context, cx: &mut Cx) {
        if let Some((what, _)) = kit::Ask::show(&mut self.lift, ctx) { match what {
            crate::Lift::Open => self.jobs.start(Todo::Mark(false), cx.run("session", "allow_changes", json!({}))),
            crate::Lift::Known(uuid, host) => match cx.ops.session().map(|s| s.systems().mark(&uuid, &host, false)) {
                Some(Ok(())) => { self.start.look_only = false; self.start.marks = None; cx.ok("Changes are allowed on that system again") }
                Some(Err(e)) => cx.error(&e),
                None => {}
            },
        } }
        // Leaving while something is unfinished. When it ends while the question stands, nothing is cut off any more.
        if self.cut.is_some() && area::c4_ctx::work::now().is_empty() { self.cut = None; let then = self.cut_then; self.want(then, cx) }
        let asked = self.cut.is_some();
        let answer = kit::Ask::show(&mut self.cut, ctx);
        if asked && self.cut.is_none() && answer.is_none() { self.next = None }
        self.wrong_ui(ctx, cx);
        self.untested_ui(ctx, cx);
        if let Some((_, paths)) = kit::Files::show(&mut self.save_as, ctx) && let Some(p) = paths.first() {
            let mut p = p.clone();
            if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("c4p")) { let mut n = p.into_os_string(); n.push(".c4p"); p = n.into() }
            self.copy_to = Some(p);
            self.backup(After::Stay, cx);
        }
        self.ai_elsewhere(ctx, cx);
        if kit::toast::pressed(ctx, crate::NAME_IT) { cx.publish(area::Msg::Show("tools")); cx.publish(area::Msg::Other { to: "tools", what: "name_backup", data: json!(self.new_backup) }) }
        if kit::toast::pressed(ctx, crate::PLAN) { cx.publish(Msg::Show("plan")); cx.publish(Msg::Other { to: "plan", what: "open", data: json!({ "name": self.newer }) }) }
        if kit::toast::pressed(ctx, crate::FOLDER) && let Some(f) = &self.folder && let Err(e) = kit::outside::open(&f.to_string_lossy()) { cx.error(&area::AreaError::internal(e)) }
        if let Some((then, _)) = answer {
            if then == After::Exit { ctx.data_mut(|d| { d.insert_temp(Id::unique(crate::SURE), true); }) }
            self.leave(then, cx)
        }
        // A backup without its window: ask how far it is now and then.
        if let Some(at) = self.background && self.leaving.is_none() && at.elapsed() > Duration::from_millis(900) && !self.jobs.running(|t| matches!(t, Todo::Progress | Todo::Backup)) {
            self.background = Some(std::time::Instant::now());
            self.jobs.start(Todo::Progress, cx.run("tools", "backup_status", json!({})));
        }
        if self.background.is_some() { ctx.request_repaint_after(Duration::from_millis(500)) }
        // Undo History: one step after the other, and stop at the first that does not work.
        if let Some((undo, left, before)) = self.unwind && !cx.undo.busy() {
            let now = { let (d, u) = cx.undo.titles(); if undo { d.len() } else { u.len() } };
            if now <= left || now >= before { self.unwind = None } else { self.unwind = Some((undo, left, now)); if undo { cx.undo.undo(cx.ops) } else { cx.undo.redo(cx.ops) } }
            ctx.request_repaint();
        }
    }

    /// Edit > Undo History: every step that can be taken back, newest first. A click takes back up to there.
    fn history_ui(&mut self, ctx: &Context, cx: &mut Cx) {
        let (done, undone): (Vec<String>, Vec<String>) = { let (d, u) = cx.undo.titles(); (d.into_iter().map(str::to_string).collect(), u.into_iter().map(str::to_string).collect()) };
        let stay = cx.undo.stay();
        let busy = cx.undo.busy() || self.unwind.is_some();
        let (mut close, mut pick) = (false, None);
        let open = dialog::show(ctx, "Undo History", 460.0, |ui| {
            if done.is_empty() && undone.is_empty() { controls::hint(ui, "Nothing was changed yet. Every change you or an AI make to this project is listed here, and can be taken back."); return }
            controls::hint(ui, "Newest first. Click a step to take back everything down to it. This list lasts until you disconnect or exit.");
            // A long name does not make the window wider than its title: it is told whole when the pointer rests on it.
            let room = ui.available_width() - kit::sizes().icon - 32.0;
            let line = |ui: &mut Ui, icon, t: &str, tone, on, why: &str, does: String| {
                let short = controls::shortened(ui, t, kit::theme::body_medium(), room);
                let does = if short == t { does } else { format!("{t}\n{does}") };
                let r = button_with(ui, icon, &short, tone, on, why);
                if does.is_empty() { r } else { r.on_hover_text(does) }.clicked()
            };
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                // What was taken back stands on top, the next to do again nearest to the line.
                for (i, t) in undone.iter().enumerate().rev() { ui.push_id(("redo", i), |ui| { if line(ui, Icon::Redo, &format!("Do again: {t}"), Tone::Quiet, !busy, "One moment", String::new()) { pick = Some((false, i + 1)) } }); }
                if !undone.is_empty() { kit::menu::separator(ui) }
                for (i, t) in done.iter().enumerate() { ui.push_id(("undo", i), |ui| { if line(ui, if stay[i] { Icon::Info } else { Icon::Undo }, t, if i == 0 { Tone::Normal } else { Tone::Quiet }, !busy && !stay[i], if stay[i] { "This stays" } else { "One moment" }, match (i, stay[..i].iter().filter(|s| **s).count()) { (0, _) => "Take this back".to_string(), (_, 0) => format!("Take back this and the {i} after it"), (_, n) => format!("Take back this and the {i} after it. {n} of those cannot be undone and {}", if n == 1 { "stays" } else { "stay" }) }) { pick = Some((true, i + 1)) } }); }
            });
            if busy { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Working..."); }); }
        }, |ui| close = button_with(ui, Icon::None, "Close", Tone::Primary, true, "").clicked());
        if let Some((undo, n)) = pick { self.unwind = Some((undo, (if undo { &done } else { &undone }).len() - n, usize::MAX)) }
        if close || !open { self.window = None }
    }

    fn shortcuts_ui(&mut self, ctx: &Context, cx: &mut Cx) {
        if self.practice.is_some() { return self.practice_ui(ctx, cx) }
        let learned = cx.settings.get("keys.learned").cloned().unwrap_or(Value::Null);
        let mut practice = false;
        let all: Vec<(String, String)> = Self::everything(cx).into_iter().filter_map(|(k, _)| k.shortcut.map(|s| (match &k.also_key { Some(b) => format!("{} or {}", kit::menu::keys(ctx, &s), kit::menu::keys(ctx, b)), None => kit::menu::keys(ctx, &s) }, k.title))).collect();
        // The screens, each with its own key (the first five as in Composer).
        let go: Vec<(String, String)> = cx.shared.go.iter().map(|(s, name)| (kit::menu::keys(ctx, s), format!("Go to {name}"))).collect();
        const LISTS: [(&str, &str); 7] = [("Up, Down", "Move in a tree or list"), ("Left, Right", "Close or open a branch"), ("Ctrl+click", "Select one more"), ("Shift+click", "Select everything between"), ("Enter", "Open"), ("Right click", "What can be done with it"), ("Esc", "Close a window")];
        let mut done = false;
        let open = dialog::show(ctx, "Keyboard Shortcuts", 500.0, |ui| {
            controls::hint(ui, "Point at a button to see its key. When you use the mouse for something that has a key, the bar at the bottom tells it.");
            ui.horizontal(|ui| {
                practice = button_with(ui, Icon::Keyboard, "Practice", Tone::Normal, true, "").on_hover_text("It names a page or a command, you press its key. Nothing is done with the project").clicked();
                let n = |k: &str| learned[k].as_u64().unwrap_or(0);
                if n("used") > 0 { controls::hint(ui, &format!("{} by key so far. Longest run without the mouse: {}.", n("used"), n("best"))); }
            });
            ui.add_space(4.0);
            // Wide enough for two keys: "Ctrl+Shift+L or Ctrl+Shift+J".
            let line = |ui: &mut Ui, k: &str, t: &str| { ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(205.0, kit::sizes().control), egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.set_min_width(205.0); ui.label(RichText::new(kit::keys::named(k)).color(colors().muted)); });
                ui.label(t);
            }); };
            for (k, t) in &all { line(ui, k, t) }
            if !go.is_empty() { controls::heading(ui, "Views"); for (k, t) in &go { line(ui, k, t) } }
            controls::heading(ui, "In trees and lists");
            for (k, t) in LISTS { line(ui, k, t) }
            controls::hint(ui, "This is what works in the open view. Other views have more.");
        }, |ui| done = button_with(ui, Icon::None, "Close", Tone::Primary, true, "").clicked());
        if practice { self.practice = Some(Practice::default()); ctx.request_repaint() }
        if done || !open { self.window = None }
    }
    /// One name after the other, and the key for it is pressed. No key does anything else while this is open.
    fn practice_ui(&mut self, ctx: &Context, cx: &mut Cx) {
        let mut all: Vec<(String, egui::KeyboardShortcut)> = cx.shared.go.iter().map(|(s, name)| (format!("Go to {name}"), *s)).collect();
        // Esc and Enter belong to the window.
        all.extend(Self::everything(cx).into_iter().filter(|(k, page)| page.is_empty() && k.id != "app.go").filter_map(|(k, _)| Some((k.title.trim_end_matches('.').to_string(), k.shortcut?))).filter(|(_, s)| !matches!(s.logical_key, egui::Key::Escape | egui::Key::Enter)));
        let (Some(p), false) = (&mut self.practice, all.is_empty()) else { return };
        // Not in the order of the list, and every one once before one comes again.
        let step = (3..).step_by(2).find(|s| (2..=*s).all(|d| s % d != 0 || !all.len().is_multiple_of(d))).unwrap_or(1);
        let (name, key) = &all[(p.round * step) % all.len()];
        let wanted = kit::menu::keys(ctx, key);
        let pressed = ctx.input_mut(|i| {
            let hit = i.consume_shortcut(key);
            let other = i.events.iter().find_map(|e| match e { egui::Event::Key { key, pressed: true, modifiers, .. } if !matches!(key, egui::Key::Escape | egui::Key::Tab) => Some(egui::KeyboardShortcut::new(*modifiers, *key)), _ => None });
            i.events.retain(|e| !matches!(e, egui::Event::Key { key, .. } if !matches!(key, egui::Key::Escape | egui::Key::Tab)));
            if hit { Some(None) } else { other.map(Some) }
        });
        match pressed {
            Some(None) => { if !p.shown { p.right += 1; p.row += 1 } p.said = format!("Right: {name} is {wanted}"); (p.round, p.shown) = (p.round + 1, false); ctx.request_repaint() }
            Some(Some(s)) => { (p.row, p.shown) = (0, true); p.said = format!("That was {}.", kit::menu::keys(ctx, &s)) }
            None => {}
        }
        let (mut show, mut done) = (false, false);
        let (said, right, row, shown) = (p.said.clone(), p.right, p.row, p.shown);
        let open = dialog::show(ctx, "Practice the keys", 420.0, |ui| {
            controls::hint(ui, "Press the key for this. Nothing else happens.");
            ui.add_space(6.0);
            ui.label(RichText::new(name).font(kit::theme::title()).color(colors().strong));
            if shown { ui.label(RichText::new(format!("It is {wanted}")).color(colors().accent_hover)); }
            ui.add_space(6.0);
            if !said.is_empty() { controls::hint(ui, &said); }
            controls::hint(ui, &format!("{right} right, {row} in a row"));
        }, |ui| {
            done = button_with(ui, Icon::None, "Done", Tone::Primary, true, "").clicked();
            show = button_with(ui, Icon::None, "Show me", Tone::Normal, !shown, "It stands there").clicked();
        });
        if show && let Some(p) = &mut self.practice { (p.shown, p.row) = (true, 0) }
        if done || !open { self.practice = None }
    }
}
/// The little game with the keys: which one is asked, and how it goes.
#[derive(Default)]
pub(crate) struct Practice { round: usize, right: u32, row: u32, shown: bool, said: String }
/// A line of a title and a short text under it.
pub(crate) fn about(ui: &mut Ui, title: &str, text: &str) { ui.label(RichText::new(title).color(colors().strong)); wrap(ui, text) }

#[cfg(test)]
mod tests {
    use super::*;
    use area::log::{Entry, Source};
    #[test]
    fn one_failure_is_one_error() {
        let at = |ms: u64, source: Source, text: &str| Entry { ms, ..Entry::new(Level::Error, source, "connect", text) };
        let refused = "network error: Connection refused (os error 111)";
        let call = at(1000, Source::Op, &format!("{refused} [director_unreachable] {{\"host\":\"127.0.0.1\"}}"));
        let shown = at(1008, Source::Ui, &format!("127.0.0.1: {refused}"));
        assert_eq!(once(vec![shown.clone(), call.clone()]).len(), 1);
        assert_eq!(once(vec![call.clone(), shown]).len(), 1);
        // The same again later is a second failure, and another text is another error.
        assert_eq!(once(vec![call.clone(), at(9000, Source::Op, &call.text), at(1002, Source::Op, "There is no item 12. [not_found]")]).len(), 3);
    }
}
