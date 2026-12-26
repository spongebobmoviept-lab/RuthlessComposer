//! Controller Migration: choose both, look at the plan, say yes once, and watch it. The engine is the area `migrate`.
//!
//! * Nothing is sent before the plan was shown and the question, which names both controllers, was answered with yes.
//! * In the middle of a move this program is connected to nothing for some minutes, and the start page covers every other
//!   one. `over` then shows the move in a window of its own, also after a crash: `UNFINISHED` in the settings remembers it.
use crate::oops;
use crate::{Page, Saves, many, title};
use area::{Cx, Jobs, LiveEvent, Msg, Value, json};
use egui::{RichText, Sense, Ui};
use kit::{Ask, Icon, controls, controls::Tone, dialog, states, theme};
use std::collections::HashSet;
use std::time::{Duration, Instant};

const UNFINISHED: &str = "tools.migrate.unfinished";
const LOOK_ONLY: &str = "This system is marked Look Only. File > Look Only allows changes again.";

enum Todo { Plan, Run, /** Go on, go back, stop, put away. */ Act, Report }
#[derive(Clone)]
enum Sure { Run, Back, Away }

#[derive(Default)]
pub struct Migrate {
    from: Option<i64>, to: Option<i64>,
    /// The person does not want these moved.
    no_wires: bool, no_zigbee: bool,
    plan: Option<Value>,
    /// Connections that stay, by their keys.
    stay: HashSet<String>,
    jobs: Jobs<Todo>,
    ask: Option<Ask<Sure>>,
    looked: Option<Instant>,
    /// The window over the start page was closed.
    later: bool,
}

fn t<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> { v[k].as_array().into_iter().flatten() }
fn wrap(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(text).wrap()); }
fn small(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(RichText::new(text).font(theme::small()).color(theme::colors().muted)).wrap()); }
fn who(v: &Value) -> String { [t(v, "model"), t(v, "room"), t(v, "address"), &if t(v, "version").is_empty() { String::new() } else { format!("version {}", t(v, "version")) }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ") }
/// Nothing is left to do with this move.
fn over(state: &str) -> bool { matches!(state, "none" | "done" | "back_done") }

/// One controller to pick. `why`: it cannot be. True: picked.
fn pick(ui: &mut Ui, c: &Value, on: bool, why: &str) -> bool {
    let (k, z) = (theme::colors(), theme::sizes());
    let off = !why.is_empty();
    let r = egui::Frame::new().fill(if on { k.accent_soft } else { k.pane }).stroke(egui::Stroke::new(1.0, if on { k.accent } else { k.line })).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_top(|ui| {
            Icon::Controller.show_with(ui, z.icon, if off { k.faint } else { Icon::Controller.hue() });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t(c, "name")).font(theme::body_medium()).color(if off { k.muted } else { k.strong }));
                    if c["main"] == true { controls::badge(ui, "Main", k.info); }
                });
                small(ui, &who(c));
                if off { ui.add(egui::Label::new(RichText::new(why).font(theme::small()).color(k.warn)).wrap()); }
            });
        });
    }).response;
    if off { return false }
    let r = ui.interact(r.rect, ui.scope_id().with(("pick", c["id"].as_i64())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("Choose {}", t(c, "name"))));
    if r.has_focus() { ui.painter().rect_stroke(r.rect, 6, egui::Stroke::new(1.5, k.focus), egui::StrokeKind::Inside); }
    r.clicked()
}
/// The steps, each with how it went. While it is only a plan: what each will do.
fn steps(ui: &mut Ui, all: &[&Value]) {
    let (k, z) = (theme::colors(), theme::sizes());
    for (n, s) in all.iter().enumerate() {
        let (icon, ink) = match t(s, "is") { "done" => (Icon::Ok, k.ok), "skipped" => (Icon::Ok, k.faint), "by_hand" | "asks" => (Icon::Warning, k.warn), "failed" => (Icon::Error, k.danger), _ => (Icon::None, k.faint) };
        ui.horizontal_top(|ui| {
            if t(s, "is") == "running" { states::busy(ui) } else if icon == Icon::None {
                let (r, _) = ui.allocate_exact_size(egui::vec2(z.icon, z.icon), Sense::hover());
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, (n + 1).to_string(), theme::small(), k.muted);
            } else { icon.show_with(ui, z.icon, ink); }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(t(s, "title")).font(theme::body_medium()).color(if matches!(t(s, "is"), "waiting" | "skipped") { k.muted } else { k.strong }));
                let more = if t(s, "said").is_empty() && t(s, "is").is_empty() { t(s, "does") } else { t(s, "said") };
                if matches!(t(s, "is"), "by_hand" | "asks" | "failed") { ui.add(egui::Label::new(more).wrap().selectable(true)); } else if !more.is_empty() { small(ui, more) }
            });
        });
    }
}

impl Migrate {
    fn busy(&self) -> bool { self.jobs.any() }
    fn act(&mut self, op: &str, args: Value, cx: &Cx) { if !self.busy() { self.jobs.start(Todo::Act, cx.run("migrate", op, args)) } }
    /// What came back.
    fn finish(&mut self, cx: &mut Cx, saves: &mut Saves) {
        for (what, r) in self.jobs.done() {
            match (what, r) {
                (Todo::Plan, Ok(v)) => { self.stay.clear(); self.plan = Some(v) }
                (Todo::Run, Ok(_)) => { self.plan = None; self.looked = None; cx.ops.refresh("migrate/status") }
                (Todo::Act, Ok(_)) => { self.looked = None; cx.ops.refresh("migrate/") }
                (Todo::Report, Ok(v)) => saves.start(cx, t(&v, "name"), t(&v, "text")),
                (_, Err(e)) => { oops::error(cx, &e); cx.ops.refresh("migrate/status") }
            }
        }
    }
    /// How the last move stands. While one runs it is asked again and again.
    fn status(&mut self, cx: &mut Cx) -> Option<std::sync::Arc<Value>> {
        let v = cx.read("migrate", "status", json!({})).value?;
        if v["running"] == true {
            if self.looked.is_none_or(|t| t.elapsed() > Duration::from_millis(700)) { self.looked = Some(Instant::now()); cx.ops.refresh("migrate/status") }
            cx.ctx.request_repaint_after(Duration::from_millis(750));
        }
        let open = !over(t(&v, "state"));
        if cx.settings.get(UNFINISHED).and_then(Value::as_bool).unwrap_or(false) != open { cx.settings.set(UNFINISHED, open) }
        Some(v)
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) -> Option<Page> {
        self.finish(cx, saves);
        let v = self.status(cx);
        let moving = v.as_ref().is_some_and(|v| t(v, "state") != "none");
        let there = cx.ops.is_connected();
        title(ui, Page::Migrate, |ui| {
            if !moving && self.plan.is_none() && controls::button_with(ui, Icon::Refresh, "Look Again", Tone::Normal, there && !self.busy(), if there { "One moment" } else { "Connect to the system first" }).clicked() { cx.ops.refresh("migrate/choices") }
            if self.busy() { states::busy(ui) }
        });
        let Some(v) = v else { states::loading(ui, "Looking for a move that was begun..."); return None };
        let mut go = None;
        kit::scroll(ui, "migrate", |ui| controls::padded(ui, |ui| {
            ui.set_max_width(ui.available_width().min(980.0));
            ui.spacing_mut().item_spacing.y = 6.0;
            if moving { go = self.moving(ui, &v, cx) } else if self.plan.is_some() { self.planned(ui, cx) } else { self.choose(ui, cx) }
        }));
        go
    }

    // ------------------------------------------------------------ 1. choose

    fn choose(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if !cx.ops.is_connected() {
            if states::offer(ui, Icon::Controller, "Connect to the old controller first", "Both controllers have to be in its project.", &[(Icon::Connect, "Connect...")]).is_some() { cx.publish(Msg::Run("shell.connect".into())) }
            return;
        }
        let read = cx.read("migrate", "choices", json!({}));
        let v = match (read.value, read.error) {
            (Some(v), _) => v,
            (_, Some(e)) => { if states::error(ui, "The controllers could not be read", &oops::plain(&e).0) { cx.ops.refresh("migrate/choices") } return }
            _ => return states::loading(ui, "Asking the controllers. Nothing is changed by this."),
        };
        if v["can"] != true { states::note(ui, Icon::Info, t(&v, "why_not")) }
        let all: Vec<&Value> = list(&v, "controllers").collect();
        let get = |id: Option<i64>| all.iter().copied().find(|c| c["id"].as_i64() == id);
        // The usual one: the main controller, and the only one that can follow it.
        if get(self.from).is_none_or(|c| c["can_be_old"] != true) { self.from = all.iter().find(|c| c["can_be_old"] == true && c["main"] == true).or_else(|| all.iter().find(|c| c["can_be_old"] == true)).and_then(|c| c["id"].as_i64()); self.to = None }
        let old = get(self.from).cloned();
        let fits: Vec<&Value> = old.iter().flat_map(|o| list(o, "to")).collect();
        let can = |id: Option<i64>| fits.iter().any(|f| f["id"].as_i64() == id && f["can"] == true);
        if !can(self.to) { let mut good = fits.iter().filter(|f| f["can"] == true); self.to = match (good.next(), good.next()) { (Some(f), None) => f["id"].as_i64(), _ => None } }

        let wide = (ui.available_width() - 14.0) / 2.0;
        let (mut from, mut to) = (self.from, self.to);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.allocate_ui_with_layout(egui::vec2(wide, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                controls::heading(ui, "The old controller");
                ui.push_id("old", |ui| for c in &all { if pick(ui, c, self.from.is_some() && c["id"].as_i64() == self.from, t(c, "why_not_old")) { from = c["id"].as_i64() } });
            });
            ui.allocate_ui_with_layout(egui::vec2(wide, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                controls::heading(ui, "The new controller");
                ui.push_id("new", |ui| for f in &fits { if let Some(c) = get(f["id"].as_i64()) && pick(ui, c, f["can"] == true && self.to == f["id"].as_i64(), t(f, "why_not")) { to = f["id"].as_i64() } });
                if fits.is_empty() { small(ui, "Add the new controller to the project and identify it. Then it stands here.") }
            });
        });
        (self.from, self.to) = (from, to);
        let Some(old) = old else { return };
        controls::heading(ui, "What moves");
        let main = old["main"] == true;
        if main { ui.horizontal(|ui| { Icon::Ok.show(ui); wrap(ui, "The whole project: rooms, devices, programming and settings") }); }
        let (mut wires, mut zigbee) = (!self.no_wires, !self.no_zigbee);
        controls::switch(ui, &mut wires, "Connections of the old controller");
        controls::switch(ui, &mut zigbee, "Zigbee network of the old controller");
        (self.no_wires, self.no_zigbee) = (!wires, !zigbee);
        ui.add_space(8.0);
        let off = if self.busy() { "One moment" } else if self.to.is_none() { "Choose the new controller first" } else if !main && !wires && !zigbee { "Choose what moves first" } else { "" };
        ui.horizontal(|ui| {
            if controls::button_with(ui, Icon::Eye, "Show the Plan", Tone::Primary, off.is_empty(), off).clicked() { self.jobs.start(Todo::Plan, cx.run("migrate", "plan", self.args())) }
            small(ui, "Only looks. Nothing is changed before you have seen the plan and said yes.");
        });
    }
    fn args(&self) -> Value { json!({ "from": self.from, "to": self.to, "wires": !self.no_wires, "zigbee": !self.no_zigbee }) }

    // ------------------------------------------------------------ 2. the plan

    fn planned(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(p) = &self.plan else { return };
        let (old, new) = (t(&p["from"], "name").to_string(), t(&p["to"], "name").to_string());
        let project = p["moves"]["project"] == true;
        let mut back = false;
        ui.label(RichText::new(format!("From {old} to {new}")).font(theme::title()).color(theme::colors().strong));
        small(ui, &format!("{}\n{}", who(&p["from"]), who(&p["to"])));
        if p["can"] != true { states::note(ui, Icon::Blocked, t(p, "why_not")) }
        let off = if p["can"] != true { "This move is not possible" } else if cx.ops.status()["read_only"] == true { LOOK_ONLY } else if self.jobs.any() { "One moment" } else { "" };
        let mut start = false;
        ui.horizontal(|ui| {
            start = controls::button_with(ui, Icon::Play, "Start the Move...", Tone::Primary, off.is_empty(), off).clicked();
            back = controls::button(ui, Icon::Left, "Choose Again").clicked();
        });
        for w in list(p, "warnings") { ui.horizontal_top(|ui| { Icon::Warning.show(ui); wrap(ui, w.as_str().unwrap_or("")) }); }
        controls::heading(ui, "What will happen");
        steps(ui, &list(p, "steps").collect::<Vec<_>>());
        let wires: Vec<&Value> = list(p, "wires").collect();
        if !wires.is_empty() {
            controls::heading(ui, &format!("Connections: {} of {} move", wires.iter().filter(|w| !self.stay.contains(t(w, "key"))).count(), wires.len()));
            small(ui, "Switch off what should stay on the old controller.");
            for w in &wires {
                let key = t(w, "key");
                let mut on = !self.stay.contains(key);
                ui.horizontal(|ui| {
                    if controls::switch_named(ui, &mut on, "", &format!("Move {}", t(w, "other_name"))).changed() { if on { self.stay.remove(key); } else { self.stay.insert(key.to_string()); } }
                    ui.add(egui::Label::new(t(w, "other_name")).truncate()).on_hover_text(t(w, "class"));
                    small(ui, &format!("{} to {}", t(w, "old_name"), t(w, "new_name")));
                });
            }
        }
        alone(ui, p, &old);
        if start {
            let n = wires.iter().filter(|w| !self.stay.contains(t(w, "key"))).count();
            let text = if project {
                format!("The project is taken off {old} ({}) and put on {new} ({}). What is on {new} now is replaced.\n\nThe house does not work meanwhile: no lights, scenes, remotes or apps. A backup is made first, and Go Back puts {old} in use again.\n\nLeave both controllers plugged in and this program open.", t(&p["from"], "address"), t(&p["to"], "address"))
            } else { format!("{} from {old} ({}) to {new} ({}){}. The project stays where it is. A backup is made first.", if n > 0 { format!("{} move", many(n as u64, "connection")) } else { "The Zigbee network moves".into() }, t(&p["from"], "address"), t(&p["to"], "address"), if n > 0 && p["moves"]["zigbee"] == true { ", and the Zigbee network" } else { "" }) };
            self.ask = Some(Ask::danger(format!("Move from {old} to {new}?"), text, "Start the Move", Sure::Run));
        }
        if back { self.plan = None }
    }

    // ------------------------------------------------------------ 3. the move

    fn moving(&mut self, ui: &mut Ui, v: &Value, cx: &mut Cx) -> Option<Page> {
        let (old, new) = (t(&v["from"], "name"), t(&v["to"], "name"));
        ui.label(RichText::new(format!("From {old} to {new}")).font(theme::title()).color(theme::colors().strong));
        let (icon, head) = match t(v, "state") {
            "running" => (Icon::Sync, "The move is running. Leave both controllers plugged in and this program open."),
            "going_back" => (Icon::Sync, "It goes back. Leave both controllers plugged in and this program open."),
            "asks" => (Icon::Warning, "The move waits for you."),
            "stopped" => (Icon::Warning, "The move was stopped."),
            "broken_off" => (Icon::Warning, "The move was broken off. It can go on where it was, or go back."),
            "failed" => (Icon::Error, "A step failed, and the move stopped there."),
            "back_failed" => (Icon::Error, "The way back is not finished."),
            "back_done" => (Icon::Ok, "It was taken back."),
            _ if list(v, "steps").any(|s| s["is"] == "by_hand") || list(v, "not_moved").next().is_some() => (Icon::Warning, "The move is finished. Something is left for you."),
            _ => (Icon::Ok, "The move is finished."),
        };
        states::note(ui, icon, head);
        let mut go = None;
        if v["running"] == true {
            ui.horizontal(|ui| {
                states::busy(ui);
                wrap(ui, if t(v, "now").is_empty() { "One moment..." } else { t(v, "now") });
            });
            if controls::button_with(ui, Icon::Stop, "Stop After This Step", Tone::Normal, !self.busy(), "One moment").clicked() { self.act("stop", json!({}), cx) }
        } else {
            for (i, k) in [(Icon::Controller, "old_is"), (Icon::Controller, "new_is")] { ui.horizontal_top(|ui| { i.show(ui); wrap(ui, t(v, k)) }); }
            // What a step says stands at the step already.
            if t(v, "state") != "asks" && !t(v, "next").is_empty() { wrap(ui, t(v, "next")) }
            go = self.ways(ui, v, cx);
        }
        controls::heading(ui, "Steps");
        steps(ui, &list(v, "steps").collect::<Vec<_>>());
        if list(v, "back").next().is_some() { controls::heading(ui, "The way back"); steps(ui, &list(v, "back").collect::<Vec<_>>()) }
        if t(v, "state") != "back_done" { alone(ui, v, old) }
        if !t(v, "backup").is_empty() { controls::heading(ui, "Backup"); small(ui, &format!("\"{}\" in Tools > Backup and Restore. As one file: {}", t(v, "backup"), t(v, "file"))) }
        go
    }
    /// The two places where a controller is registered and unregistered, and which one it was.
    fn account(&self, ui: &mut Ui, cx: &mut Cx) -> Option<Page> {
        let mut go = None;
        if cx.ops.is_connected() && controls::button(ui, Icon::Account, "Open Account Services").on_hover_text("With the 10-digit code").clicked() { go = Some(Page::Account) }
        if !cx.ops.has("ovrc") { return go }
        if controls::button(ui, Icon::Cloud, "Open in OvrC").on_hover_text("For a controller that was registered through OvrC").clicked() { cx.publish(Msg::Show("ovrc")); cx.publish(Msg::Other { to: "ovrc", what: "control", data: Value::Null }) }
        if let Some(says) = crate::account::way(cx) { small(ui, &says) }
        go
    }
    /// The buttons of a move that does not run.
    fn ways(&mut self, ui: &mut Ui, v: &Value, cx: &mut Cx) -> Option<Page> {
        let (state, mut go) = (t(v, "state"), None);
        let old = t(&v["from"], "name");
        let free = !self.busy();
        let waits = list(v, "back").chain(list(v, "steps")).find(|s| matches!(t(s, "is"), "asks" | "failed"));
        // Registering waits for nobody, so it stands here until it is done.
        if list(v, "back").chain(list(v, "steps")).any(|s| matches!(t(s, "key"), "register" | "back_register") && t(s, "is") == "by_hand") {
            ui.horizontal_wrapped(|ui| { wrap(ui, "Register the controller:"); if let Some(p) = self.account(ui, cx) { go = Some(p) } });
        }
        ui.horizontal_wrapped(|ui| {
            if !over(state) {
                // Unregistering the old one, and registering the new one: both ways stand here.
                let account = waits.is_some_and(|s| t(s, "key") == "unregister");
                if account { go = self.account(ui, cx) }
                if controls::button_with(ui, Icon::Play, "Continue", Tone::Primary, free, "One moment").on_hover_text(if state == "asks" { "Looks again whether it is done" } else { "Tries the step again and goes on" }).clicked() { self.act("resume", json!({ "confirm": true }), cx) }
                if waits.is_some_and(|s| t(s, "is") == "asks" || t(s, "key") == "zigbee") && controls::button_with(ui, Icon::Ok, "I Did It", Tone::Normal, free, "One moment").on_hover_text("You took care of it yourself: go on without looking").clicked() { self.act("resume", json!({ "confirm": true, "go_on": true }), cx) }
            } else if controls::button_with(ui, Icon::Ok, "Close This Move", Tone::Primary, free, "One moment").on_hover_text("The report and the backup stay").clicked() { self.act("put_away", json!({}), cx) }
            if controls::button_with(ui, Icon::Save, "Save the Report", Tone::Normal, free, "One moment").clicked() { self.jobs.start(Todo::Report, cx.run("migrate", "report", json!({}))) }
            if v["can_go_back"] == true && controls::button_with(ui, Icon::Undo, "Go Back...", Tone::Danger, free, "One moment").clicked() {
                let text = if v["moves"]["project"] == true { format!("{old} runs its project again, as it was before the move, and {} is switched off. {}The house does not work meanwhile.", t(&v["to"], "name"), if state == "done" { "What was changed in the project since then is lost. " } else { "" }) } else { format!("The connections go back to {old}. The project stays where it is.") };
                self.ask = Some(Ask::danger(format!("Go back to {old}?"), text, "Go Back", Sure::Back));
            }
            if !over(state) && controls::button_with(ui, Icon::Close, "Forget This Move...", Tone::Quiet, free, "One moment").clicked() {
                self.ask = Some(Ask::danger("Forget this move?", "It is not finished. After this it can neither go on nor go back from here. Both controllers stay as they are now, and the backup stays.", "Forget It", Sure::Away));
            }
        });
        go
    }

    /// The engine tells what it does, also when an AI began the move.
    pub fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) {
        if e.name != "migrate.done" { cx.settings.set(UNFINISHED, true) }
        // After a move nothing that any page holds is right any more.
        cx.ops.refresh(if e.name == "migrate.done" { "" } else { "migrate/status" })
    }
    /// The questions of the page. Without a connection `over` puts them.
    pub fn dialogs(&mut self, ctx: &egui::Context, cx: &mut Cx) { if cx.ops.is_connected() { self.questions(ctx, cx) } }
    fn questions(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        match Ask::show(&mut self.ask, ctx) {
            Some((Sure::Run, _)) if !self.busy() => {
                let mut a = self.args();
                (a["skip"], a["confirm"]) = (json!(self.stay), json!(true));
                self.later = false;
                self.jobs.start(Todo::Run, cx.run("migrate", "run", a));
            }
            Some((Sure::Back, _)) => self.act("rollback", json!({ "confirm": true }), cx),
            Some((Sure::Away, _)) => self.act("put_away", json!({ "confirm": true }), cx),
            _ => {}
        }
    }
    /// Without a connection the start page is on the screen: an unfinished move stands over it.
    pub fn over(&mut self, ctx: &egui::Context, cx: &mut Cx, saves: &mut Saves) {
        if cx.ops.is_connected() { self.later = false; return }
        if self.later || cx.settings.get(UNFINISHED).and_then(Value::as_bool) != Some(true) { return }
        self.finish(cx, saves);
        saves.finish(cx);
        let Some(v) = self.status(cx) else { return };
        // Finished meanwhile: nothing has to be done about it here.
        if over(t(&v, "state")) { return }
        let mut later = false;
        let open = self.ask.is_some() || dialog::show(ctx, "Controller Migration", 640.0, |ui| { self.moving(ui, &v, cx); }, |ui| { if v["running"] != true && controls::button(ui, Icon::Close, "Later").clicked() { later = true } });
        // While it runs the window stays: whoever connects to something else now stops the move.
        self.later = later || !open && v["running"] != true;
        self.questions(ctx, cx);
    }
}

fn alone(ui: &mut Ui, v: &Value, old: &str) {
    let all: Vec<&Value> = list(v, "not_moved").collect();
    if all.is_empty() { return }
    controls::heading(ui, "Connect these by hand afterwards");
    for a in all { ui.horizontal_top(|ui| { Icon::Bind.show(ui); ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 1.0; wrap(ui, t(a, "other_name")); small(ui, &format!("Now on {} of {old}. {}", t(a, "old_name"), t(a, "why"))) }); }); }
}
