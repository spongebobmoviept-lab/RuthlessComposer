//! Add an agent: the ones that come with the controller, the ones in the library on this
//! computer, and the ones in the online database.
use crate::work::{Plan, Then, Work, b, i, list, s};
use area::{Cx, Value, json};
use kit::{Column, Icon, Table, controls, states, tabs};
use std::hash::{Hash, Hasher};

#[derive(Default)]
pub struct AddAgent { tab: usize, /** The other tab was opened from the line under the list. */ over: bool, find: String, table: Table, /** What was searched for online: nothing is sent before Search is pressed. */ asked: Option<(String, i64)> }

const TABS: [(usize, &str); 3] = [(0, "Control4"), (1, "Local"), (2, "Online")];
/// The agents of the first two tabs that fit `find`, or what to say while there are none yet.
fn found(cx: &mut Cx, tab: usize, find: &str) -> (Vec<Value>, Option<String>) {
    let words = find.to_lowercase();
    let r = if tab == 0 { cx.ops.read::<Value>("agents", "known", json!({})) } else { cx.ops.read::<Value>("drivers", "search", json!({ "q": find, "agents": true, "size": 200 })) };
    let wait = match &r.error { Some(e) => Some(e.message.clone()), None if r.value.is_none() => Some(if tab == 0 { "Reading..." } else { "Looking through the library..." }.to_string()), None => None };
    let rows = r.value.iter().flat_map(|v| match tab {
        0 => list(v, "agents").iter().filter(|a| words.is_empty() || s(a, "name").to_lowercase().contains(&words) || s(a, "about").to_lowercase().contains(&words)).cloned().collect::<Vec<_>>(),
        _ => if v["results"].is_array() { list(v, "results") } else { list(v, "drivers") }.iter().map(row).collect(),
    }).collect();
    (rows, wait)
}
impl AddAgent {
    /// Returns false when it should close.
    pub fn show(&mut self, cx: &mut Cx, work: &mut Work) -> bool {
        // Enter in a new word searches online; with nothing new to search for it adds.
        let (mut add, mut twice, mut close, mut asked, mut entered) = (false, false, false, false, false);
        let mut rows: Vec<Value> = vec![];
        let have: Vec<String> = cx.ops.read::<Value>("agents", "list", json!({})).value.iter().flat_map(|v| list(v, "agents")).map(|a| s(a, "driver").to_lowercase()).collect();
        let (mut wait, mut also, mut over): (_, Vec<String>, _) = (None, vec![], false);
        let words = self.find.to_lowercase();
        match self.tab {
            0 | 1 => {
                let (here, why) = found(cx, self.tab, &self.find);
                (rows, wait) = (here, why);
                // What the other tab has for these words is said under the list: nobody knows beforehand where an agent stands.
                if !words.trim().is_empty() && wait.is_none() { also = found(cx, 1 - self.tab, &self.find).0.iter().filter(|a| !rows.iter().any(|r| s(r, "name") == s(a, "name"))).map(|a| s(a, "name").to_string()).collect() }
            }
            _ => match &self.asked {
                None => wait = Some("Type a word and press Search. It asks the public driver database on the internet.".into()),
                Some((q, from)) => {
                    let r = cx.ops.read::<Value>("drivers", "online_search", json!({ "q": q, "agents": true, "from": from, "size": 50 }));
                    if let Some(e) = &r.error { wait = Some(e.message.clone()) } else if r.value.is_none() { wait = Some("Searching...".into()) }
                    rows.extend(r.value.iter().flat_map(|v| list(v, "results")).map(row));
                }
            },
        }
        for r in &mut rows { if have.contains(&s(r, "file").to_lowercase()) { r["in_project"] = json!(true) } }
        // What can still be added comes first.
        if self.tab < 2 { rows.sort_by_key(|r| b(r, "in_project")) }
        // The only agent left that can be added is the one that is meant.
        let mut free = rows.iter().filter(|r| !b(r, "in_project"));
        if !words.is_empty() && !self.table.one().is_some_and(|k| rows.iter().any(|r| key(r) == k)) && let (Some(r), None) = (free.next(), free.next()) { self.table.select(key(r)) }
        let one = self.table.one().and_then(|k| rows.iter().find(|r| key(r) == k)).cloned();
        let open = crate::parts::window(cx.ctx, "Available Agents", 720.0, |ui| {
            let turned = tabs(ui, "add agent", &mut self.tab, &TABS) | std::mem::take(&mut self.over);
            if turned { self.table.selected.clear() }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let find = controls::start_here(controls::search(ui, &mut self.find, "Find an agent", if self.tab == 2 { 420.0 } else { 0.0 }));
                // Typing goes on in the find box on every tab.
                if turned { find.request_focus() }
                if self.tab == 2 && (controls::button(ui, Icon::Search, "Search").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) && self.asked.as_ref().is_none_or(|a| a.0 != self.find)) { asked = true; self.asked = Some((self.find.clone(), 0)); self.table.selected.clear() }
            });
            ui.add_space(4.0);
            ui.allocate_ui(egui::vec2(ui.available_width(), 330.0), |ui| {
                ui.set_min_height(330.0);
                if let Some(t) = &wait { states::empty(ui, Icon::Agent, "", t); return }
                let cols = [Column::new("name", "Agent", 180.0), Column::new("about", if self.tab == 0 { "Description" } else { "Made by" }, 280.0).grow(), Column::new("note", "", 90.0)];
                let out = self.table.view(&cols, rows.len(), |r| key(&rows[r])).single().empty("No agent fits.").icon(|r| (crate::icon_of(s(&rows[r], "file"), s(&rows[r], "name")), None))
                    .tone(|r| b(&rows[r], "in_project").then(|| kit::colors().faint)).text(|r, c| match c { 0 => s(&rows[r], "name").into(), 1 => s(&rows[r], "about").into(), _ => if b(&rows[r], "in_project") { "In project" } else { s(&rows[r], "note") }.into() }).show(ui);
                twice = out.activated.is_some();
            });
            if let (2, Some((_, from))) = (self.tab, &mut self.asked) && (rows.len() == 50 || *from > 0) {
                ui.horizontal(|ui| {
                    if controls::button_with(ui, Icon::Left, "Before", controls::Tone::Quiet, *from > 0, "This is the first page").clicked() { *from -= 50 }
                    if controls::button_with(ui, Icon::Right, "More", controls::Tone::Quiet, rows.len() == 50, "This is the last page").clicked() { *from += 50 }
                });
            }
            if !also.is_empty() {
                let more = if also.len() > 3 { format!(" and {} more", also.len() - 3) } else { String::new() };
                over = controls::link(ui, &format!("Also under {}: {}{more}", TABS[1 - self.tab].1, also[..also.len().min(3)].join(", "))).clicked();
            }
            if self.tab > 0 { controls::hint(ui, "The driver file is put on the controller first, if it is not there."); }
            if let Some(a) = one.as_ref().filter(|a| !s(a, "warning").is_empty() && !b(a, "in_project")) { states::note(ui, Icon::Warning, s(a, "warning")); }
        }, |ui, enter| {
            let why = match &one { None => "Select an agent first", Some(a) if b(a, "in_project") => "The project has it already", _ => "" };
            add = controls::button_with(ui, Icon::Add, "Add", controls::Tone::Primary, why.is_empty(), why).clicked();
            entered = enter && why.is_empty();
            close = controls::button(ui, Icon::Close, "Cancel").clicked();
        });
        if over { (self.tab, self.over) = (1 - self.tab, true); cx.ctx.request_repaint(); return true }
        if (add || twice || entered && !asked) && let Some(a) = one.as_ref().filter(|a| !b(a, "in_project")) {
            let mut args = json!({ "name": s(a, "name"), "file": s(a, "file") });
            // The warning was on the screen.
            if !s(a, "warning").is_empty() { args["confirm"] = json!(true) }
            if self.tab == 0 { work.go(cx, Plan::new("agent_add", args, format!("{} added", s(a, "name"))).then(Then::ShowAgent)) }
            else { work.go(cx, Plan::new("install", json!({ "file": s(a, "file"), "then": args }), "").of("drivers").then(Then::Installed)) }
            return false;
        }
        open && !close
    }
}
fn key(r: &Value) -> i64 { let mut h = std::hash::DefaultHasher::new(); s(r, "file").hash(&mut h); h.finish() as i64 }
/// A driver row of the library or the online database, as this list shows it.
fn row(r: &Value) -> Value {
    let maker = s(r, "manufacturer");
    let v = crate::work::plain(&r["version"]);
    json!({ "file": s(r, "file"), "name": s(r, "name"), "about": if maker.is_empty() { s(r, "creator") } else { maker }, "note": if v.is_empty() { String::new() } else { format!("v{v}") }, "in_project": false, "n": i(r, "n") })
}
