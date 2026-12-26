//! One device in the place of another, and the scripts of one device for others.
use crate::data::Rows;
use crate::find::{Found, Go, list, s};
use crate::{count, remember};
use area::{Cx, EventRef, Jobs, Value, json};
use egui::Ui;
use kit::{Ask, Icon, Node, controls, pickers, states, tree};
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Default)]
pub struct Swap {
    copy: bool,
    from: Option<i64>,
    to: Option<i64>,
    many: Vec<i64>,
    add: Option<i64>,
    off: [bool; 4],
    /// Replace only the parts that are switched on. Without it everything goes over, as with Replace in System Design.
    parts: bool,
    /// Of the whole: its settings stay, its name and room stay, its network address goes along.
    keep_settings: bool,
    keep_place: bool,
    address: bool,
    /// The things of the list, those like the picked one first. Made for this device and this answer.
    like: Option<(Option<i64>, usize, usize, Vec<pickers::Item>)>,
    replace: bool,
    /// Copy Programming To: the source events the person switched off, so one button can be left out.
    leave_out: HashSet<i64>,
    plan: Found,
    /// Why the last pick was not taken.
    no: Option<String>,
    ask: Option<Ask<Value>>,
    jobs: Jobs<bool>,
}
/// The other devices, those that are like the picked one first: only among those a replacement or a copy makes sense.
fn like_first(items: &[pickers::Item], from: Option<i64>, like: Option<&Value>) -> Vec<pickers::Item> {
    let of = |id: i64| like.and_then(|v| v["items"].as_array()?.iter().find(|x| x["id"].as_i64() == Some(id)));
    let mut out: Vec<(u8, pickers::Item)> = items.iter().filter(|i| Some(i.id) != from).map(|i| {
        let (rank, word) = match of(i.id) { Some(x) if x["same_driver"] == true => (0, "same kind"), Some(_) => (1, "similar"), None => (2, "") };
        let mut i = i.clone();
        if !word.is_empty() { i.detail = if i.detail.is_empty() { word.into() } else { format!("{}, {word}", i.detail) } }
        (rank, i)
    }).collect();
    // The order they came in stays inside each group.
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}
const PARTS: [(&str, &str); 4] = [("steps", "Lines in other scripts"), ("events", "Scripts on its own events"), ("connections", "Connections"), ("scenes", "Lighting scenes")];

impl Swap {
    pub fn from(&mut self, id: Option<i64>) { self.from = id; self.to = None; self.many.clear(); self.leave_out.clear() }
    pub fn finish(&mut self, cx: &mut Cx) {
        for (copy, r) in self.jobs.done() {
            match r {
                Err(e) => { if let Some(d) = &e.detail { remember(cx, "half done replace", d) } cx.error(&e) }
                Ok(v) => {
                    let n = v["scripts_changed"].as_u64().unwrap_or(0) as usize;
                    let what = if copy { format!("copy programming of {}", s(&v, "from")) } else { format!("replace {} with {}", s(&v, "from"), s(&v, "to")) };
                    // What a replace says itself also counts the connections and scenes.
                    if let Some(t) = v["summary"].as_str() { cx.ok(t.to_string()); remember(cx, what, &v); continue }
                    cx.ok(format!("{}{}", count(n, "script changed", "scripts changed"), if v["left"].as_u64().unwrap_or(0) > 0 { ". Some things had no match and stayed." } else { "" }));
                    remember(cx, what, &v);
                }
            }
        }
        if let Some((args, _)) = Ask::show(&mut self.ask, cx.ctx) { if args.get("with").is_some() { self.jobs.start(false, cx.run("system", "replace", args)); return }
            let copy = args.get("from").is_some() && args["to"].is_array(); self.jobs.start(copy, cx.run("find", if copy { "copy_events" } else { "swap" }, args))
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, rows: &Rows) {
        let label = |i: Option<i64>| i.and_then(|i| rows.items.iter().find(|x| x.id == i)).map(|x| x.label.clone()).unwrap_or_default();
        // The device with its room, so a question can say "Living Room > Keypad", not a bare "Keypad".
        // Two rooms can both have a "Keypad": the room stands with it.
        let placed = |i: i64| rows.items.iter().find(|x| x.id == i).map(|x| if x.detail.is_empty() { x.label.clone() } else { format!("{} > {}", x.detail, x.label) }).unwrap_or_default();
        let mut go = false;
        // A room has no driver to take the place of another one: for rooms the parts are all there is.
        let room = [self.from, self.to].into_iter().flatten().any(|i| rows.rooms.contains(&i));
        let whole = !self.copy && !self.parts && !room && cx.ops.has("system");
        let same = self.from.and_then(|i| cx.ops.read::<Value>("system", "same_kind", json!({ "id": i })).value);
        let key = (self.from, rows.items.as_ptr() as usize, same.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize));
        if self.like.as_ref().is_none_or(|l| (l.0, l.1, l.2) != key) { self.like = Some((key.0, key.1, key.2, like_first(&rows.items, self.from, same.as_deref()))) }
        let others = self.like.as_ref().map_or(vec![], |l| l.3.clone());
        // What replace_plan says about the pair, when everything goes over.
        let plan = match (self.from, self.to) { (Some(f), Some(t)) if whole => Some(cx.ops.read::<Value>("system", "replace_plan", json!({ "id": f, "with": t, "settings": !self.keep_settings }))), _ => None };
        controls::padded(ui, |ui| {
            controls::segments(ui, &mut self.copy, &[(false, "Replace Device"), (true, "Copy Programming To")]);
            ui.add_space(4.0);
            controls::row(ui, if self.copy { "Copy from" } else { "Old device" }, |ui| pickers::pick(ui, "from", &mut self.from, &rows.items, if self.copy { "Pick the device that has the scripts" } else { "Pick the old device" }, 0.0));
            if self.copy {
                controls::row(ui, "Copy to", |ui| if pickers::pick(ui, "to many", &mut self.add, &others, "Pick Devices to Copy To", 0.0) { if let Some(i) = self.add.take() {
                    self.no = if Some(i) == self.from { Some(format!("{} is the device the scripts are copied from. Pick another one to copy to.", label(Some(i)))) } else if self.many.contains(&i) { Some(format!("{} is in the list already.", label(Some(i)))) } else { self.many.push(i); None };
                } });
                if let Some(no) = &self.no { states::note(ui, Icon::Info, no) }
                let mut out = None;
                ui.horizontal_wrapped(|ui| for i in &self.many { if controls::button(ui, Icon::Close, &placed(*i)).on_hover_text("Do not copy to this one").clicked() { out = Some(*i) } });
                if let Some(i) = out { self.many.retain(|x| *x != i) }
                controls::switch(ui, &mut self.replace, "Replace existing scripts");
            } else {
                controls::row(ui, "New device", |ui| if pickers::pick(ui, "to", &mut self.to, &others, "Pick the new device", 0.0) { self.address = false });
                if !room && cx.ops.has("system") { controls::segments(ui, &mut self.parts, &[(false, "Everything"), (true, "Only some of it")]); ui.add_space(4.0); }
                if whole {
                    controls::hint(ui, "Lines, scripts, connections, lighting scenes, load groups and room menus go over, the same as with Replace in System Design.");
                    ui.horizontal_wrapped(|ui| {
                        let mut on = !self.keep_settings;
                        if controls::switch(ui, &mut on, "Its settings").changed() { self.keep_settings = !on }
                        let mut on = !self.keep_place;
                        if controls::switch(ui, &mut on, "Its name and room").changed() { self.keep_place = !on }
                        let net = plan.as_ref().and_then(|p| p.value.as_ref()).map(|v| v["network"].clone()).unwrap_or(Value::Null);
                        if net["can_take"] == true { controls::switch(ui, &mut self.address, &format!("Its network address {}", s(&net, "address"))); }
                    });
                } else { ui.horizontal_wrapped(|ui| for (i, (_, t)) in PARTS.iter().enumerate() { let mut on = !self.off[i]; if controls::switch(ui, &mut on, t).changed() { self.off[i] = !on } }); }
            }
        });
        let (Some(from), true) = (self.from, if self.copy { !self.many.is_empty() } else { self.to.is_some() }) else {
            return if self.copy { states::empty(ui, Icon::Duplicate, "Program one, copy to the rest", "The scripts on the events of one device, for example a keypad, go to others of the same kind.") }
                else { states::empty(ui, Icon::Compare, "Replace a device", "Everything the old device does in programming, connections and scenes moves to the new one. You see all of it here first.") };
        };
        let mut args = json!({ "from": from });
        if self.copy { args["to"] = json!(self.many); args["replace"] = json!(self.replace) } else { args["to"] = json!(self.to); for (i, (k, _)) in PARTS.iter().enumerate() { args[*k] = json!(!self.off[i]) } }
        let read = if self.copy { let mut a = args.clone(); a["dry_run"] = json!(true); cx.ops.read::<Value>("find", "copy_events", a) } else if let Some(p) = plan { p } else { cx.ops.read::<Value>("find", "swap_plan", args.clone()) };
        if whole { args = json!({ "id": from, "with": self.to, "settings": !self.keep_settings, "name": !self.keep_place, "room": !self.keep_place }); if self.address { args["address"] = json!(true) } }
        let Some(v) = read.show(ui, cx.ops, "Looking at what would change...") else { return };
        // Copy: one row per button that can go over; the person can switch any off to leave it out.
        // Replace: the backend's own counts; every change is shown together in the plan tree.
        let (ready, left) = if self.copy {
            let ready = list(&v, "rows").iter().filter(|r| r["ok"] == true && !self.leave_out.contains(&r["event"].as_i64().unwrap_or(0))).count();
            (ready, list(&v, "rows").len() - ready)
        } else {
            self.plan.fill(&v, |f, v| for (ok, head) in [(true, "Will change"), (false, "Stays as it is")] {
                let rows: Vec<&Value> = list(v, "rows").into_iter().filter(|r| r["ok"] == ok).collect();
                if !rows.is_empty() { f.head(format!("{head} ({})", rows.len())) }
                for (i, r) in rows.into_iter().enumerate() {
                    let icon = match r["kind"].as_str() { Some("step") => Icon::Command, Some("event") => Icon::Event, Some("connection") => Icon::Connect, Some("scene") => Icon::Scene, Some("group") => Icon::Light, _ => Icon::Agent };
                    let id = tree::key(&("plan", ok, i));
                    f.nodes.push(Node::new(id, 1, s(r, "text"), icon));
                    if let (Some(d), Some(e)) = (r["device"].as_i64(), r["event"].as_i64()) { f.go.insert(id, Go::Script(EventRef { device: d, event: e, variable: None, title: s(r, "text") }, r["step"].as_i64())); }
                    if !s(r, "note").is_empty() { f.nodes.push(Node::new(tree::key(&("note", ok, i)), 2, s(r, "note"), if ok { Icon::Info } else { Icon::Warning })) }
                }
                if ok {
                    let set = v["settings"]["set"].as_array().map_or(0, Vec::len);
                    if set > 0 {
                        f.head(format!("Settings it takes over ({set})"));
                        for (i, t) in v["settings"]["set"].as_array().into_iter().flatten().enumerate() { f.nodes.push(Node::new(tree::key(&("setting", i)), 1, t.as_str().unwrap_or(""), Icon::Settings)) }
                    }
                }
            });
            (v["ready"].as_u64().unwrap_or(0) as usize, v["left"].as_u64().unwrap_or(0) as usize)
        };
        let busy = self.jobs.any();
        controls::toolbar(ui, |ui| {
            let why = if busy { "It is running" } else if self.copy { "Switch on at least one script to copy" } else { "There is nothing that can change" };
            go = controls::button_with(ui, if self.copy { Icon::Duplicate } else { Icon::Compare }, if self.copy { "Copy Programming To..." } else { "Replace Device..." }, controls::Tone::Primary, (ready > 0 || whole && (!self.keep_place || v["settings"]["set"].as_array().is_some_and(|s| !s.is_empty()))) && !busy, why).clicked();
            if busy { states::busy(ui) }
            controls::hint(ui, &if self.copy { format!("{ready} will copy, {left} left out") } else { format!("{ready} will change, {left} stay as they are") });
        });
        if self.copy { self.copy_list(ui, &v) } else { self.plan.show(ui, cx, "It is not used anywhere, so there is nothing to change"); }
        if go {
            let text = if self.copy {
                let kept = |r: &&Value| r["ok"] == true && !self.leave_out.contains(&r["event"].as_i64().unwrap_or(0));
                let lost = list(&v, "rows").into_iter().filter(|r| kept(r) && s(r, "note").starts_with("Takes the place")).count();
                // Only copy the buttons left switched on.
                let keep: Vec<i64> = list(&v, "rows").into_iter().filter(|r| kept(r)).filter_map(|r| r["event"].as_i64()).collect();
                if !self.leave_out.is_empty() { args["events"] = json!(keep) }
                let to = self.many.iter().map(|i| placed(*i)).collect::<Vec<_>>().join(", ");
                format!("Copy {} from \"{}\" to \"{}\"?{} Undo takes it back.", count(ready, "script", "scripts"), placed(from), to, if lost > 0 { format!(" {} that are there now are lost.", count(lost, "script", "scripts")) } else { String::new() })
            } else {
                format!("Replace \"{}\" with \"{}\"? {ready} things change, {left} stay with the old device.{} Undo takes it back.", label(self.from), label(self.to), if whole { " The old one stays in the project until you delete it." } else { "" })
            };
            args["confirm"] = json!(true);
            let (title, yes) = if self.copy { ("Copy Programming To", "Copy") } else { ("Replace Device", "Replace") };
            self.ask = Some(Ask::danger(title, text, yes, args));
        }
    }

    /// The preview for Copy Programming To: one switch per button that can go over (on by default),
    /// so a single script can be left out, and the buttons that cannot go over, with the reason.
    fn copy_list(&mut self, ui: &mut Ui, v: &Value) {
        let rows = list(v, "rows");
        let ok: Vec<&Value> = rows.iter().copied().filter(|r| r["ok"] == true).collect();
        let no: Vec<&Value> = rows.iter().copied().filter(|r| r["ok"] != true).collect();
        if ok.is_empty() && no.is_empty() { return states::empty(ui, Icon::Duplicate, "Nothing to copy", "This device has no scripts that fit the ones you picked.") }
        kit::scroll(ui, "copy plan", |ui| controls::padded(ui, |ui| {
            if !ok.is_empty() {
                controls::hint(ui, "Every script that can go over is on. Switch one off to leave that button out.");
                ui.add_space(4.0);
                for r in &ok {
                    let ev = r["event"].as_i64().unwrap_or(0);
                    let mut on = !self.leave_out.contains(&ev);
                    if controls::switch(ui, &mut on, &s(r, "text")).changed() { if on { self.leave_out.remove(&ev); } else { self.leave_out.insert(ev); } }
                    if !s(r, "note").is_empty() { ui.indent(ev, |ui| { controls::hint(ui, &s(r, "note")); }); }
                }
            }
            if !no.is_empty() {
                ui.add_space(8.0);
                controls::heading(ui, &format!("Cannot copy ({})", no.len()));
                for r in &no { states::note(ui, Icon::Warning, &format!("{} — {}", s(r, "text"), s(r, "note"))) }
            }
        }));
    }
}
