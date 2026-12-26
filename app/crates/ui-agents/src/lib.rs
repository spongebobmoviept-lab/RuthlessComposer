//! Agents: the list of agents at the left, the screen of the selected one at the right.
//!
//! * [`work`]: running a change, asking first, undo. Every screen uses it. [`gone`] is the question
//!   before a deletion, [`does`] shows the scripts of a thing and what uses it, [`files`] picks a file, [`parts`] is what the pages with a list and a form share.
//! * [`scenes`] Advanced Lighting (and [`scene_file`]), [`schedule`] Scheduler, [`lists`] Timer,
//!   Variables, Macros and Custom Buttons, [`announcements`], [`wake`] Wake/Sleep, [`messages`] push and
//!   email, [`media`] Media Scenes, [`services`] Guest Services, [`touch`] UI Configuration, [`small`] the other agents and the
//!   general screen, [`add`] the add dialog, [`typed`] a cell of a table that is typed in.
mod add;
mod announcements;
mod chart;
mod color;
mod does;
mod gone;
mod lists;
mod intercom;
mod media;
mod messages;
mod daylight;
mod doorbells;
mod parts;
mod photos;
mod near;
mod place;
mod scene_file;
mod scenes;
mod schedule;
mod services;
mod sessions;
mod small;
mod touch;
mod typed;
mod wake;
mod work;

use area::{Area, Command, Cx, LiveEvent, Module, Msg, Value, json, op_set};
use egui::Ui;
use kit::{Column, Icon, Size, Table, controls, menu, pane, split, states};
use gone::Of;
use std::sync::Arc;
use work::{Plan, Then, Work, b, i, list, s};

// The system ops give the manual of a downloaded agent (`driver_doc`).
pub fn module() -> Module { Module::new().area(Agents::default()).ops(op_set!(c4_area_agents)).ops(op_set!(c4_area_drivers)).ops(op_set!(c4_area_find)).ops(op_set!(c4_area_system)) }

/// Which screen an agent gets.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Screen { Scenes, Schedule, Timers, Variables, Macros, Buttons, Backup, History, Identity, Sessions, Communication, Touch, Settings, Access, ScreenSaver, Announcements, Wake, Push, Email, Services, MediaScenes, Any }
fn screen(driver: &str, name: &str) -> Screen {
    const BY_FILE: &[(&str, Screen)] = &[
        ("adv_lighting", Screen::Scenes), ("agent_scheduler", Screen::Schedule), ("agent_timer", Screen::Timers), ("agent_macros", Screen::Macros), ("agent_custombuttons", Screen::Buttons), ("agent_backup", Screen::Backup), ("agent_history", Screen::History),
        ("agent_identity", Screen::Identity), ("agent_media_sessions", Screen::Sessions), ("agent_videointercom", Screen::Communication), ("agent_uiconfiguration", Screen::Touch), ("agent_screensaver", Screen::ScreenSaver), ("agent_driverupdate", Screen::Settings), ("agent_diagnostics", Screen::Settings),
        ("agent_access", Screen::Access), ("agent_announcements", Screen::Announcements), ("agent_emailnotification", Screen::Email), ("agent_notification", Screen::Push), ("agent_wakeup", Screen::Wake), ("agent_services", Screen::Services), ("agent_audioscenes", Screen::MediaScenes),
    ];
    let d = driver.to_lowercase();
    BY_FILE.iter().find(|(f, _)| d.contains(f)).map(|x| x.1).unwrap_or(match name { "Variables" => Screen::Variables, "Advanced Lighting" => Screen::Scenes, "Scheduler" => Screen::Schedule, "Timer" => Screen::Timers, _ => Screen::Any })
}
pub(crate) fn icon_of(driver: &str, name: &str) -> Icon { Icon::agent(driver, name) }

#[derive(Default)]
pub struct Agents {
    list: Table, system: bool, all: Option<Arc<Value>>, work: Work, keys: parts::Keys, add: Option<add::AddAgent>, /** Asked for by another screen, before the list was read. */ want: Option<i64>, /** The same, by a part of its driver file. */ later: Option<&'static str>,
    scenes: scenes::Scenes, schedule: schedule::Schedule, timers: lists::Timers, variables: lists::Variables, macros: lists::Macros, buttons: lists::Buttons, small: small::Small,
    announcements: announcements::Announcements, wake: wake::Wake, messages: messages::Messages, media: media::Media, services: services::Services, intercom: intercom::Intercom, sessions: sessions::Sessions, touch: touch::Touch,
}
impl Agents {
    fn agent(&self) -> Option<&Value> { let id = self.list.one()?; list(self.all.as_deref()?, "agents").iter().find(|a| i(a, "id") == id) }
    /// Why the selected agent cannot be removed.
    fn stays(&self) -> Option<&'static str> {
        let a = match self.agent() { None => return Some("Select an agent first"), Some(a) => a };
        (b(a, "builtin") || c4_area_agents::extra::stays(s(a, "name"), s(a, "driver"))).then_some("It belongs to the controller and stays")
    }
    /// How an agent is remembered on this computer: by its driver file, or its name when it has none.
    fn file(a: &Value) -> &str { if s(a, "driver").is_empty() { s(a, "name") } else { s(a, "driver") } }
    fn opened(&mut self, cx: &mut Cx) { self.small.reset(); if let Some(a) = self.agent() { let file = Self::file(a).to_string(); cx.settings.set("agents.last", file) } cx.shared.items = self.list.one().into_iter().collect() }

    fn left(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let stays = self.stays();
        controls::pane_title(ui, "Agents", |ui| {
            menu::button(ui, Icon::More, "More", |ui| if menu::item_with(ui, Icon::None, "Show System Agents", "", Some(self.system), "").clicked() { self.system = !self.system });
        });
        controls::toolbar(ui, |ui| {
            if controls::button(ui, Icon::Add, "Add...").clicked() { self.add = Some(Default::default()) }
            if controls::button_with(ui, Icon::Delete, "Remove...", controls::Tone::Quiet, stays.is_none(), stays.unwrap_or("")).clicked() { self.run("agents.remove", cx) }
        });
        let Some(all) = cx.ops.read::<Value>("agents", "list", json!({})).show(ui, cx.ops, "Reading the agents...") else { return };
        self.all = Some(all.clone());
        if let Some(f) = self.later.take() { self.want = self.find(f) }
        if let Some(id) = self.want.take() { if list(&all, "agents").iter().any(|a| i(a, "id") == id && b(a, "system")) { self.system = true } self.list.select(id); self.opened(cx) }
        controls::toolbar(ui, |ui| { controls::search(ui, &mut self.list.filter, "Find an agent", 0.0); });
        // Who looks for one finds it, hidden or not.
        let every = self.system || !self.list.filter.is_empty();
        let rows: Vec<&Value> = list(&all, "agents").iter().filter(|a| every || !b(a, "system")).collect();
        if self.list.one().is_none() {
            // The agent of the last time, the first time Advanced Lighting.
            let last = cx.settings.get("agents.last").and_then(Value::as_str).unwrap_or("adv_lighting").to_lowercase();
            let a = list(&all, "agents").iter().find(|a| Self::file(a).to_lowercase().contains(&last)).or(rows.first().copied());
            if let Some(a) = a { if b(a, "system") { self.system = true } self.list.select(i(a, "id")); self.opened(cx) }
        }
        let find = self.list.filter.clone();
        // Found by a word a dealer knows and not by its name: the row says by which.
        let why = |a: &Value| { let name = s(a, "name").to_lowercase(); if find.trim().is_empty() || find.to_lowercase().split_whitespace().all(|w| name.contains(w)) { None } else { c4_area_agents::words::reason(Self::file(a), &find) } };
        let reasons: Vec<Option<String>> = rows.iter().map(|a| why(a)).collect();
        let hit = |r: usize| find.trim().is_empty() || reasons[r].is_some() || find.to_lowercase().split_whitespace().all(|w| s(rows[r], "name").to_lowercase().contains(w));
        if !rows.is_empty() && !(0..rows.len()).any(hit) {
            controls::padded(ui, |ui| { controls::hint(ui, "No agent fits. Look in Add."); if controls::button(ui, Icon::Add, "Add...").clicked() { self.add = Some(Default::default()) } });
            return
        }
        // One hit or a few: by which word each was found stands in full over the list, a row would cut it.
        let told: Vec<String> = reasons.iter().enumerate().filter_map(|(r, w)| Some(format!("{}: {}", s(rows[r], "name"), w.as_ref()?))).collect();
        let one_line = told.len() <= 3;
        if one_line { for t in &told { controls::padded(ui, |ui| parts::small(ui, t)); } }
        let out = self.list.view(&[Column::new("name", "Agent", 180.0).grow()], rows.len(), |r| i(rows[r], "id")).single().empty("No agent fits.").icon(|r| (icon_of(s(rows[r], "driver"), s(rows[r], "name")), None))
            .text(|r, _| match &reasons[r] { Some(w) if !one_line => format!("{} - {w}", s(rows[r], "name")).into(), _ => s(rows[r], "name").into() })
            .find(|r| if hit(r) { find.clone().into() } else { "".into() })
            .tip(|r| c4_area_agents::extra::about(s(rows[r], "driver"), s(rows[r], "name")).into()).show(ui);
        if out.changed { self.opened(cx) }
        let mut remove = false;
        out.menu(|ui, id| {
            if menu::item(ui, Icon::AreaProgramming, does::OPEN, "").clicked() { cx.publish(Msg::OpenItem { area: "script", id }) }
            menu::separator(ui);
            if let Some(why) = stays { menu::item_with(ui, Icon::Delete, "Remove...", "", None, why); } else if menu::danger(ui, Icon::Delete, "Remove...", "").clicked() { remove = true }
        });
        if remove { self.run("agents.remove", cx) }
    }

    fn main(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(a) = self.agent().cloned() else { if self.all.is_some() { states::empty(ui, Icon::AreaAgents, "No agent selected", "Select an agent at the left.") } return };
        let (id, name) = (i(&a, "id"), s(&a, "name"));
        controls::pane_title(ui, name, |ui| {
            if self.work.any() { states::busy(ui) }
        });
        let about = c4_area_agents::extra::about(s(&a, "driver"), name);
        if !about.is_empty() { ui.horizontal(|ui| { ui.add_space(12.0); ui.add(egui::Label::new(egui::RichText::new(about).font(kit::theme::small()).color(kit::colors().muted)).truncate()) }); ui.add_space(3.0); }
        let (w, sm) = (&mut self.work, &mut self.small);
        ui.push_id(id, |ui| match screen(s(&a, "driver"), name) {
            Screen::Scenes => self.scenes.show(ui, cx, w, id),
            Screen::Schedule => self.schedule.show(ui, cx, w, id),
            Screen::Timers => self.timers.show(ui, cx, w, id),
            Screen::Variables => self.variables.show(ui, cx, w),
            Screen::Macros => self.macros.show(ui, cx, w, id),
            Screen::Buttons => self.buttons.show(ui, cx, w, id),
            Screen::Backup => sm.backup(ui, cx, w),
            Screen::History => sm.history(ui, cx, w),
            Screen::Identity => sm.identity(ui, cx, w),
            Screen::Sessions => self.sessions.show(ui, cx, w),
            Screen::Communication => self.intercom.show(ui, cx, w, id),
            Screen::Access => sm.access(ui, cx, w),
            Screen::ScreenSaver => sm.screensaver(ui, cx, w),
            Screen::Announcements => self.announcements.show(ui, cx, w, id),
            Screen::Wake => self.wake.show(ui, cx, w, id),
            Screen::Push => self.messages.show(ui, cx, w, id, "push"),
            Screen::Email => self.messages.show(ui, cx, w, id, "email"),
            Screen::Services => self.services.show(ui, cx, w, id),
            Screen::MediaScenes => self.media.show(ui, cx, w, id),
            Screen::Touch => self.touch.show(ui, cx, w, sm, id),
            Screen::Settings => sm.any(ui, cx, w, id, true),
            Screen::Any => sm.any(ui, cx, w, id, false),
        });
    }
}

impl Area for Agents {
    fn key(&self) -> &'static str { "agents" }
    fn name(&self) -> &'static str { "Agents" }
    fn icon(&self) -> Icon { Icon::AreaAgents }
    fn order(&self) -> i32 { 40 }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pressed = self.keys.look(cx.ctx);
        self.work.poll(cx);
        self.scenes.let_go(cx, &mut self.work);
        if let Some(v) = self.work.take(Then::ShowAgent) { self.want = Some(i(&v, "id")) }
        let [left, main] = split::columns(ui, "agents", [Size::Fixed(230.0, 170.0), Size::Rest(520.0)]);
        pane(ui, left, |ui| self.left(ui, cx));
        pane(ui, main, |ui| self.main(ui, cx));
        if let Some(mut a) = self.add.take() && a.show(cx, &mut self.work) { self.add = Some(a) }
        self.work.dialogs(cx);
        self.keys.done(cx.ctx, pressed);
    }

    fn commands(&self, _: &Cx) -> Vec<Command> {
        let stays = self.stays();
        vec![
            Command::new("agents.add", "Add agent...", Icon::Add).menu("Edit"),
            Command::new("agents.remove", "Remove agent...", Icon::Delete).menu("Edit").only_if(stays.is_none(), stays.unwrap_or("")),
            Command::new("agents.new_scene", "Add lighting scene...", Icon::Scene).menu("Edit").only_if(self.find("adv_lighting").is_some(), "The project has no Advanced Lighting agent"),
            Command::new("agents.new_event", "Add scheduled event...", Icon::Scheduler).menu("Edit").only_if(self.find("agent_scheduler").is_some(), "The agents are not read yet"),
        ]
    }
    /// For the command search: in no menu of another page.
    fn anywhere(&self) -> Vec<Command> { vec![Command::new("agents.add", "Add agent...", Icon::Add), Command::new("agents.new_scene", "Add lighting scene...", Icon::Scene), Command::new("agents.new_event", "Add scheduled event...", Icon::Scheduler)] }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        match id {
            "agents.add" => self.add = Some(Default::default()),
            "agents.remove" if self.stays().is_none() => if let Some(a) = self.agent().cloned() {
                let n = s(&a, "name");
                self.work.gone(format!("Remove {n}?"), format!("Everything set up in {n} is lost. This cannot be undone. {}", s(&a, "leaving")), "Remove", Of::Agent(i(&a, "id")), Plan::new("agent_remove", json!({ "id": i(&a, "id"), "confirm": true }), format!("Removed {n}")));
            },
            "agents.new_scene" => { self.later = Some("adv_lighting"); scenes::add_scene(&mut self.work) }
            "agents.new_event" => { self.later = Some("agent_scheduler"); self.schedule.new_event() }
            _ => {}
        }
        cx.ctx.request_repaint();
    }
    /// Besides an agent (`OpenItem`): the scene behind one of the three button links of Advanced Lighting, as a keypad button
    /// has it: `Other { to: "agents", what: "scene", data: { agent, binding } }`. Or a scene by its number, `{ scene_id }`, or its
    /// name, `{ name }`.
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::OpenItem { area: "agents", .. } | Msg::Other { to: "agents", what: "scene" | "announcement" | "schedule_all", .. }) }
    fn receive(&mut self, m: Msg, cx: &mut Cx) { 
        match m {
            Msg::OpenItem { id, .. } => self.want = Some(id),
            Msg::Other { what: "announcement", data, .. } => { self.want = data["agent"].as_i64(); self.announcements.go(i(&data, "id")) }
            // The whole Scheduler, with what other agents put there: the updates of drivers, for one.
            Msg::Other { what: "schedule_all", .. } => { self.later = Some("agent_scheduler"); self.schedule.show_others() }
            Msg::Other { data, .. } => {
                match data["agent"].as_i64() { Some(a) => self.want = Some(a), None => self.later = Some("adv_lighting") }
                match (data["scene_id"].as_i64(), data["name"].as_str()) { (Some(id), _) => self.scenes.go(id), (_, Some(n)) => self.scenes.go_to(n.into()), _ => self.scenes.go((i(&data, "binding") - 1) / 3) }
            }
            _ => return,
        }
        cx.ctx.request_repaint()
    }
    fn events(&self) -> &'static [&'static str] { &["OnVariableChanged", "OnMediaSession"] }
    fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) { if e.name.starts_with("OnMediaSession") { cx.ops.refresh("agents/media_sessions") } else { self.variables.on_event(e) } }
}
impl Agents { fn find(&self, file: &str) -> Option<i64> { list(self.all.as_deref()?, "agents").iter().find(|a| s(a, "driver").contains(file)).map(|a| i(a, "id")) } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_known_agent_has_its_own_screen() {
        // These two have nothing to set in Composer either.
        for (file, name, _) in c4_area_agents::extra::KNOWN.iter().filter(|k| !["Navigation", "Remote Access"].contains(&k.1)) { assert_ne!(screen(file, name), Screen::Any, "{name}") }
        assert_eq!(screen("", "Something Else"), Screen::Any);
        assert_eq!(screen("control4_agent_emailnotification.c4i", ""), Screen::Email);
    }
}
