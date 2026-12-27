//! UI Configuration, with Composer's tabs. Screensaver, Device Settings and User change the touch screens that are selected
//! in the list, all at once; the list shows what each one does now.
use crate::parts::small;
use crate::small::Small;
use crate::work::{Batch, Part, Work, b, i, list, s};
use area::{Cx, Msg, Value, json};
use egui::Ui;
use kit::props::Kind;
use kit::{Column, Icon, Prop, Props, Size, Table, controls, pane, split, states, tabs};
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab { Wallpaper, #[default] Screensaver, Device, User, Favorites, History, Raw }
#[derive(Default)]
pub struct Touch { tab: Tab, table: Table, grid: Props }

/// Seconds the way Composer writes them.
fn time(secs: i64) -> String {
    match secs { 0 => "Never".into(), 3600 => "1 hour".into(), 60 => "1 minute".into(), n if n % 60 == 0 => format!("{} minutes", n / 60), n => format!("{n} seconds") }
}
fn times(all: &[i64]) -> Vec<(String, String)> { all.iter().map(|n| (n.to_string(), time(*n))).collect() }
/// 24 is midnight.
fn hours() -> Vec<(String, String)> { std::iter::once(24).chain(1..24).map(|h| (h.to_string(), format!("{} {}", if h % 12 == 0 { 12 } else { h % 12 }, if (12..24).contains(&h) { "PM" } else { "AM" }))).collect() }

/// The value the selected screens share. `None`: they differ. Empty: never set.
fn shared<'a>(rows: &[&'a Value], key: &str) -> Option<&'a str> { let now = |r: &'a Value| r["now"][key].as_str().unwrap_or(""); let first = now(rows.first()?); rows.iter().all(|r| now(r) == first).then_some(first) }
/// A line of the form. A value that is not one of the choices is one of them all the same: nobody has to guess what is there.
fn pick(rows: &[&Value], key: &str, label: &str, mut all: Vec<(String, String)>, unset: &str) -> Prop {
    let now = shared(rows, key);
    let value = now.unwrap_or("").to_string();
    if !all.iter().any(|o| o.0 == value) { all.insert(0, (value.clone(), match now { None => "They differ".into(), Some("") => unset.into(), Some(v) => v.parse().map(time).unwrap_or_else(|_| v.to_string()) })) }
    Prop::new(key, label, value, Kind::Choice(all))
}
/// A switch, or a choice with "They differ" for screens that do not agree.
fn tick(rows: &[&Value], key: &str, label: &str, start: bool) -> Prop {
    match shared(rows, key) {
        Some(v) => Prop::new(key, label, if v.is_empty() { start } else { v == "true" }.to_string(), Kind::Bool),
        None => pick(rows, key, label, vec![("true".into(), "On".into()), ("false".into(), "Off".into())], ""),
    }
}
fn form(tab: Tab, rows: &[&Value], all: &Value) -> Vec<Prop> {
    use c4_area_agents::touch::{AFTER, HOME};
    match tab {
        Tab::Device => return vec![pick(rows, "return_home", "Return to Home After", times(HOME), "Not set")],
        Tab::User => return vec![pick(rows, "user", "Assign user to device", list(all, "users").iter().filter_map(Value::as_str).map(|u| (u.to_string(), u.to_string())).collect(), "default")],
        _ => {}
    }
    let mode = shared(rows, "mode");
    let mut p = vec![pick(rows, "mode", "Mode", list(all, "modes").iter().map(|m| (s(m, "value").into(), s(m, "label").into())).collect(), "Not set")];
    if mode == Some("none") { return p }
    let on = |k: &str| shared(rows, k) == Some("true");
    for o in list(all, "options").iter().filter(|o| Some(s(o, "mode")) == mode) {
        // What hangs on another switch is there when that one is on.
        match s(o, "key") { "custom.showoutdoortemp" if !on("custom.usetemp") => continue, "custom.fittoscreen" if !on("custom.usephoto") => continue, _ => {} }
        p.push(tick(rows, s(o, "key"), s(o, "label"), s(o, "key") == "custom.showoutdoortemp"));
    }
    if let Some(o) = p.iter_mut().find(|p| p.key == "custom.showoutdoortemp") { o.says = "Off: the temperature inside.".into() }
    p.push(pick(rows, "begin_after", "Begin After", times(AFTER), "Not set"));
    // A blank screen has nothing to dim, to move or to turn off.
    if mode == Some("blank") { return p }
    p.extend([tick(rows, "brightness_control", "Brightness Control", true), tick(rows, "animate_text", "Animate Text", true), tick(rows, "night_mode", "Night Mode", false).says("With it on, the screen is off from one hour to another.")]);
    if shared(rows, "night_mode") != Some("") && shared(rows, "night_mode") != Some("false") { p.extend([pick(rows, "turn_off", "Turn Off Screen", hours(), "Not set"), pick(rows, "turn_on", "Turn On Screen", hours(), "Not set")]) }
    p
}

impl Touch {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, sm: &mut Small, id: i64) {
        if tabs(ui, "ui configuration", &mut self.tab, &[(Tab::Wallpaper, "Wallpaper"), (Tab::Screensaver, "Screensaver"), (Tab::Device, "Device Settings"), (Tab::User, "User"), (Tab::Favorites, "Favorites"), (Tab::History, "History"), (Tab::Raw, "Raw Data")]) { self.grid.reset() }
        match self.tab {
            Tab::Wallpaper => controls::padded(ui, |ui| states::note(ui, Icon::Info, "Not here yet. The controller keeps a wallpaper for each signed-in user and room, and there was no controller with users to build this against. Set it on the touch screen itself or in Composer Pro.")),
            Tab::Favorites => Small::page(ui, |ui| sm.favorites(ui, work)),
            Tab::History => Small::page(ui, |ui| sm.settings(ui, cx, work, id, &["ui.show_history"])),
            Tab::Raw => sm.raw(ui, cx, id),
            _ => self.screens(ui, cx, work, sm, id),
        }
    }
    fn screens(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, sm: &mut Small, id: i64) {
        let Some(all) = cx.ops.read::<Value>("agents", "touch_screens", json!({})).show(ui, cx.ops, "Reading the touch screens...") else { return };
        let what = match self.tab { Tab::Screensaver => "screensaver", Tab::Device => "return_home", _ => "user" };
        let (rows, others): (Vec<&Value>, Vec<&Value>) = list(&all, "screens").iter().partition(|r| b(r, what));
        let [top, bottom] = split::rows(ui, "agents.touch", [Size::Fixed(230.0, 110.0), Size::Rest(180.0)]);
        pane(ui, top, |ui| {
            if rows.is_empty() { states::empty(ui, Icon::Touchscreen, "No touch screen for this", if others.is_empty() { "Add a touch screen in System Design first." } else { "The touch screens of this project have this on their own Properties in System Design." }); return }
            let cols: &[Column] = match self.tab {
                Tab::Screensaver => &[Column::new("name", "Touch Screen", 200.0).grow(), Column::new("room", "Room", 140.0), Column::new("mode", "Mode", 120.0), Column::new("begin_after", "Begin After", 110.0), Column::new("night", "Night Mode", 130.0)],
                Tab::Device => &[Column::new("name", "Touch Screen", 200.0).grow(), Column::new("room", "Room", 160.0), Column::new("return_home", "Return to Home After", 170.0)],
                _ => &[Column::new("name", "Touch Screen", 200.0).grow(), Column::new("room", "Room", 160.0), Column::new("user", "Assigned User", 170.0)],
            };
            if !rows.iter().any(|r| self.table.selected.contains(&i(r, "id"))) { self.table.select(i(rows[0], "id")); self.grid.reset() }
            let hour = |v: &str| hours().into_iter().find(|h| h.0 == v).map(|h| h.1).unwrap_or_default();
            let out = self.table.view(cols, rows.len(), |r| i(rows[r], "id")).icon(|_| (Icon::Touchscreen, None)).text(|r, c| {
                let v = |k: &str| rows[r]["now"][k].as_str().unwrap_or("");
                match cols[c].key {
                    k @ ("name" | "room") => s(rows[r], k).into(),
                    "mode" => list(&all, "modes").iter().find(|m| s(m, "value") == v("mode")).map_or("Not set", |m| s(m, "label")).into(),
                    "night" => if v("mode") == "none" || v("night_mode") != "true" { "".into() } else { Cow::from(format!("{} to {}", hour(v("turn_off")), hour(v("turn_on")))) },
                    k @ ("begin_after" | "return_home") => v(k).parse().map_or(Cow::from("Not set"), |n| time(n).into()),
                    k => v(k).into(),
                }
            }).show(ui);
            if out.changed { self.grid.reset() }
        });
        pane(ui, bottom, |ui| {
            let picked: Vec<&Value> = rows.iter().filter(|r| self.table.selected.contains(&i(r, "id"))).copied().collect();
            if !picked.is_empty() { controls::pane_title(ui, &if let [one] = picked[..] { format!("{} in {}", s(one, "name"), s(one, "room")) } else { format!("{} touch screens: a change goes to all of them", picked.len()) }, |ui| if work.busy("touch_screen_set") { states::busy(ui) }); }
            kit::scroll(ui, "touch screen values", |ui| controls::padded(ui, |ui| {
                if !picked.is_empty() {
                    let p = form(self.tab, &picked, &all);
                    if let Some(c) = self.grid.show(ui, "touch screen", &p) && !c.value.is_empty() {
                        let label = p.iter().find(|x| x.key == c.key).map_or("", |x| x.label.as_str());
                        let parts = picked.iter().map(|r| Part { name: s(r, "name").into(), op: "touch_screen_set", args: json!({ "id": r["id"], "set": { &c.key: c.value } }), back: vec![] }).collect();
                        let mut b = Batch::new(parts, format!("{label} saved{}", if picked.len() > 1 { format!(" on {} touch screens", picked.len()) } else { String::new() }));
                        b.words = ("touch screen", "touch screens");
                        work.all(cx, b);
                    }
                    if self.tab == Tab::Screensaver && shared(&picked, "mode") == Some("photos") { ui.add_space(4.0); small(ui, "Where the photos are is set in the Screen Saver agent.");
                        match crate::parts::agent(cx, "agent_screensaver") {
                            Some(id) => if controls::link(ui, "Open the Screen Saver agent").clicked() { cx.publish(Msg::OpenItem { area: "agents", id }) },
                            None => small(ui, "This project does not have it yet. Add it in Agents."),
                        } }
                    if picked.len() == 1 && rows.len() > 1 { ui.add_space(6.0); small(ui, &kit::keys::named("Hold Ctrl or Shift to select several touch screens and change them together.")) }
                }
                if !others.is_empty() && self.tab != Tab::User {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        small(ui, &format!("{} {} on the Properties in System Design.", others.iter().map(|o| format!("{} in {}", s(o, "name"), s(o, "room"))).collect::<Vec<_>>().join(", "), if others.len() == 1 { "has this" } else { "have this" }));
                    });
                    if controls::link(ui, "Show in System Design").clicked() { cx.publish(Msg::OpenItem { area: "system", id: i(others[0], "id") }) }
                }
                if self.tab == Tab::Device { ui.add_space(12.0); controls::heading(ui, "All touch screens"); sm.settings(ui, cx, work, id, &["ui.display_logo"]) }
            }));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_read_as_in_composer() {
        assert_eq!([0, 15, 60, 120, 2700, 3600].map(time), ["Never", "15 seconds", "1 minute", "2 minutes", "45 minutes", "1 hour"]);
        let h = hours();
        assert_eq!((h.len(), h[0].1.as_str(), h[12].1.as_str(), h[23].1.as_str()), (24, "12 AM", "12 PM", "11 PM"));
    }
    #[test]
    fn screens_that_differ_say_so() {
        let all = json!({ "modes": [{ "value": "none", "label": "None" }, { "value": "photos", "label": "Photos" }], "options": [{ "key": "photos.fittoscreen", "mode": "photos", "label": "Fit To Screen" }] });
        let (x, y) = (json!({ "now": { "mode": "photos", "night_mode": "true" } }), json!({ "now": { "mode": "none" } }));
        let keys = |r: &[&Value]| form(Tab::Screensaver, r, &all).into_iter().map(|p| p.key).collect::<Vec<_>>();
        assert_eq!(keys(&[&x]), ["mode", "photos.fittoscreen", "begin_after", "brightness_control", "animate_text", "night_mode", "turn_off", "turn_on"]);
        assert_eq!(keys(&[&y]), ["mode"]);
        let p = &form(Tab::Screensaver, &[&x, &y], &all)[0];
        assert!(p.value.is_empty() && matches!(&p.kind, Kind::Choice(o) if o[0].1 == "They differ"));
    }
}
