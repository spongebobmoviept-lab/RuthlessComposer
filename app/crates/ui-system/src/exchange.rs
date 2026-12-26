//! "Replace Device...": another device takes the place of this one, with everything
//! that is programmed with it. For the day a dimmer is exchanged.
use crate::data::*;
use crate::dialogs::{Answer, count};
use area::{Cx, Value, json};
use egui::{ScrollArea, Ui};
use kit::{Icon, colors, controls, pickers, states};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use ui_connections::known::{self, Do, Knows, One, Watch};

pub struct Replace {
    pub id: i64,
    /// What it is called and where it is.
    name: String,
    room: String,
    /// The new one comes from a driver; otherwise it is in the project already.
    new: bool,
    with: Option<i64>,
    driver: Option<i64>,
    devices: Vec<pickers::Item>,
    /// The drivers to pick from, made once per answer: lines and files.
    drivers: (Option<Arc<Drivers>>, Vec<pickers::Item>, Vec<String>),
    file: String,
    category: String,
    /// The kind of device the old one is (`light_v2`, `tv`).
    proxy: String,
    /// Drivers of every kind are offered, not only those of the kind of the old one.
    every: bool,
    settings: bool,
    place: bool,
    address: bool,
    /// The button of the new keypad for each one of the old, when the user changed what was offered.
    pairs: Option<BTreeMap<i64, Option<i64>>>,
    /// What is found on the network, and what was pressed here that ends this window.
    watch: Watch,
    pub next: Option<Answer>,
}
/// The found devices that could stand at this address, each with a button. What was pressed, as an answer of the window.
fn places(ui: &mut Ui, knows: &Knows, one: &One, on: bool) -> Option<Answer> {
    let r = &one.row;
    let mut all = knows.candidates("", r.model.as_deref().unwrap_or(""), r.driver.as_deref().unwrap_or(""));
    // What its driver looks for on the network is the best sign there is.
    for c in &mut all { if !c.1.kind.is_empty() && c.1.kind.eq_ignore_ascii_case(r.sort()) { c.0 = 9 } }
    all.sort_by_key(|c| std::cmp::Reverse(c.0));
    let (pick, go) = known::offer(ui, knows, &all, on);
    if let Some(l) = pick { return Some(Answer::Run(known::give(r, &l.ip, knows), format!("address of {}", r.device_name), format!("{} is now {}", r.device_name, l.said()))) }
    (go == Some(Do::Scan)).then_some(Answer::Scan)
}
fn words(kind: &str) -> (&'static str, &'static str) {
    match kind { "step" => ("line in a script", "lines in scripts"), "event" => ("script on its events", "scripts on its events"), "connection" => ("connection", "connections"), "scene" => ("lighting scene", "lighting scenes"), "group" => ("load group", "load groups"), _ => ("other place", "other places") }
}
fn icon(kind: &str) -> Icon { match kind { "step" => Icon::Command, "event" => Icon::Event, "connection" => Icon::Bind, "scene" => Icon::Scene, "group" => Icon::Light, _ => Icon::Info } }
/// "3 lines in scripts, 1 connection".
fn sum(rows: &[&Move]) -> String {
    let n = |k: &str| rows.iter().filter(|r| r.kind == k).count();
    ["event", "step", "connection", "scene", "group", "agent"].iter().filter(|k| n(k) > 0).map(|k| { let w = words(k); count(n(k), w.0, w.1) }).collect::<Vec<_>>().join(", ")
}

impl Replace {
    pub fn new(id: i64, rows: &[kit::Node], facts: &HashMap<i64, Fact>) -> Replace {
        let f = facts.get(&id).cloned().unwrap_or_default();
        let mut all: Vec<(&kit::Node, &Fact)> = rows.iter().filter(|n| n.id != id && !part_of_device(rows, n.id)).filter_map(|n| facts.get(&n.id).filter(|f| f.kind == "device").map(|f| (n, f))).collect();
        // What fits best first: the same kind, the same room, the newest.
        all.sort_by_key(|(n, o)| (o.proxy != f.proxy, o.room != f.room, -n.id));
        Replace {
            id, name: rows.iter().find(|n| n.id == id).map(|n| n.label.clone()).unwrap_or_default(), room: f.room, new: true, with: None, driver: None,
            devices: all.iter().map(|(n, f)| pickers::Item::new(n.id, &n.label, [f.room.as_str(), &n.id.to_string()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "), n.icon)).collect(),
            drivers: Default::default(), file: f.file, category: c4_area_system::one_category(&f.category), proxy: f.proxy, every: false, settings: true, place: true, address: false, pairs: None, watch: Default::default(), next: None,
        }
    }
    fn buttons(&self) -> Option<Value> { self.pairs.as_ref().map(|p| p.iter().filter_map(|(o, n)| n.map(|n| json!({ "old": o, "new": n }))).collect()) }
    /// Why it cannot be done yet.
    pub fn off(&self, cx: &Cx) -> Option<&'static str> {
        if self.new { return self.driver.is_none().then_some("Pick the driver of the new one first") }
        if self.with.is_none() { return Some("Pick the new one first") }
        let p = self.plan(cx);
        (p.value.is_none() || p.busy).then_some("Still looking at what moves")
    }
    fn plan(&self, cx: &Cx) -> area::Loaded<Moves> {
        let mut a = json!({ "id": self.id, "with": self.with, "settings": self.settings });
        if let Some(b) = self.buttons() { a["buttons"] = b }
        cx.ops.read::<Moves>("system", "replace_plan", a)
    }
    /// The arguments of the op, and the name in the messages.
    pub fn args(&self) -> (Value, String) {
        let mut a = json!({ "id": self.id, "settings": self.settings, "name": self.place, "room": self.place, "remove": false, "confirm": true });
        if self.new { a["driver"] = json!(self.driver.and_then(|i| self.drivers.2.get(i as usize))); if self.address { a["address"] = json!(true) } } else {
            a["with"] = json!(self.with);
            if self.address { a["address"] = json!(true) }
            if let Some(b) = self.buttons() { a["buttons"] = b }
        }
        (a, self.name.clone())
    }
    /// Whether anything was chosen in it yet.
    pub fn chose(&self) -> bool { self.driver.is_some() || self.with.is_some() }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let knows = self.watch.read(cx);
        let old = knows.of(self.id).into_iter().find(|o| o.row.identified);
        ui.label(format!("Another device takes the place of \"{}\"{}: in the programming, the connections and the lighting scenes, with its settings.", self.name, if self.room.is_empty() { String::new() } else { format!(" in {}", self.room) }));
        ui.add_space(4.0);
        if controls::segments(ui, &mut self.new, &[(true, "A new one"), (false, "One that is in the project")]) { self.address = false }
        ui.add_space(4.0);
        let plan = if self.new {
            self.pick_driver(ui, cx);
            let file = self.driver.and_then(|i| self.drivers.2.get(i as usize));
            if file.is_some_and(|f| f.eq_ignore_ascii_case(&self.file)) {
                states::note(ui, Icon::Info, "The same model again? Then nothing has to be replaced: leave it in the project and identify the new device on it.");
                if let Some(o) = knows.of(self.id).first() { ui.add_space(4.0); if let Some(a) = places(ui, &knows, o, !crate::look_only(cx)) { self.next = Some(a) } }
                if controls::button(ui, Icon::Target, "Identify...").on_hover_text("Connections waits for the button on the new device").clicked() { self.next = Some(Answer::Identify(self.id)) }
            } else if file.is_some() { controls::hint(ui, "It is added in the same room and gets everything that fits it. What does not fit stays on the old one and is listed afterwards.");
                // An address that was typed belongs to the place. A unique id belongs to the old device itself.
                if let Some(o) = old.filter(|o| o.row.address_type == 2) { ui.checkbox(&mut self.address, format!("Keep the old address {} for the new one", o.row.shown())).on_hover_text("For when the new device was given the same address. Otherwise its address is asked for afterwards"); }
            }
            None
        } else {
            let before = self.with;
            pickers::pick(ui, "with", &mut self.with, &self.devices, "Pick the new device", 0.0);
            if self.with != before { self.pairs = None; self.address = false }
            if self.with.is_some() { let p = self.plan(cx); self.moves(ui, &p); p.value.clone() } else { None }
        };
        ui.add_space(6.0);
        let set = plan.as_ref().map(|p| p.settings.clone());
        let words = match &set { Some(s) if s.set.is_empty() && self.settings => "Copy its settings and buttons (there is nothing to copy)".to_string(), Some(s) if self.settings => format!("Copy its settings and buttons ({})", s.set.len()), _ => "Copy its settings and buttons".into() };
        let r = ui.checkbox(&mut self.settings, words);
        if let Some(s) = set.filter(|s| !s.set.is_empty()) { r.on_hover_text(s.set.join("\n")); }
        ui.checkbox(&mut self.place, "Give it the name and the place of the old one").on_hover_text(format!("The old one stays in the project and is then called \"{} (old)\"", self.name));
        if let Some(n) = plan.as_ref().map(|p| &p.network).filter(|n| n.can_take) { ui.checkbox(&mut self.address, format!("Take over the network address {}", n.address.as_deref().unwrap_or(""))); }
        controls::hint(ui, "The old one stays in the project until you delete it. Undo takes everything back.");
    }
    fn pick_driver(&mut self, ui: &mut Ui, cx: &Cx) {
        // The controller's own list takes a moment: until it is there, what is known without it.
        let mut d = cx.ops.read::<Drivers>("system", "drivers", json!({}));
        let waiting = d.value.is_none() && d.error.is_none();
        if d.value.is_none() { d = cx.ops.read::<Drivers>("system", "drivers", json!({ "source": "here" })) }
        if let Some(all) = &d.value && !self.drivers.0.as_ref().is_some_and(|k| Arc::ptr_eq(k, all)) {
            let was = self.driver.and_then(|i| self.drivers.2.get(i as usize).cloned());
            // A light is replaced by a light: the other kinds only when asked for, or when there is none of its kind.
            // The kind counts, not the category: Composer files panels and a network switch under Lighting too.
            let light = |p: &str| p.starts_with("light");
            let same = |d: &&Driver| d.file.eq_ignore_ascii_case(&self.file) || if self.proxy.is_empty() { d.category == self.category } else { d.proxies.iter().any(|p| *p == self.proxy || light(p) && light(&self.proxy)) };
            let narrow = !self.every && !(self.proxy.is_empty() && self.category.is_empty()) && all.drivers.iter().any(|d| same(&d) && !d.file.eq_ignore_ascii_case(&self.file));
            let mut l: Vec<&Driver> = all.drivers.iter().filter(|d| !narrow || same(d)).collect();
            l.sort_by_cached_key(|d| (!d.file.eq_ignore_ascii_case(&self.file), d.category != self.category, d.name.to_lowercase()));
            self.drivers.2 = l.iter().map(|d| d.file.clone()).collect();
            self.drivers.1 = l.iter().enumerate().map(|(i, d)| pickers::Item::new(i as i64, &d.name, if d.file.eq_ignore_ascii_case(&self.file) { "the same driver as now".to_string() } else { [&d.manufacturer, &d.model].into_iter().filter(|t| !t.is_empty()).map(String::as_str).collect::<Vec<_>>().join(", ") }, Icon::named(&d.icon))).collect();
            self.drivers.0 = Some(all.clone());
            // A longer list came in: the same driver, not the same line.
            self.driver = was.and_then(|f| self.drivers.2.iter().position(|x| *x == f)).map(|i| i as i64);
        }
        pickers::pick(ui, "driver", &mut self.driver, &self.drivers.1, "Pick its driver", 0.0);
        if !(self.proxy.is_empty() && self.category.is_empty()) && ui.checkbox(&mut self.every, "Other kinds of device too").on_hover_text("Without this only drivers for the same kind of device are offered").changed() { self.drivers.0 = None }
        if waiting { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the drivers of the controller..."); }); }
        if let (None, Some(e)) = (&d.value, &d.error) { states::note(ui, Icon::Warning, &format!("The drivers could not be read: {}", e.message)) }
    }
    /// What moves and what stays, and for old keypads which button takes the place of which.
    fn moves(&mut self, ui: &mut Ui, plan: &area::Loaded<Moves>) {
        ui.add_space(6.0);
        let Some(p) = &plan.value else {
            match &plan.error { Some(e) => states::note(ui, Icon::Warning, &e.message), None => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking at what moves..."); }); } }
            return
        };
        if let Some(b) = &p.buttons { self.keys(ui, b) }
        let (go, stay): (Vec<&Move>, Vec<&Move>) = p.rows.iter().partition(|r| r.ok);
        if p.rows.is_empty() { controls::hint(ui, "Nothing in the project uses the old one: no script, no connection, no lighting scene."); return }
        // What has no place on the new one first: that is what has to be looked at.
        ScrollArea::vertical().id_salt("moves").max_height(210.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for (rows, title) in [(&stay, "Stays on the old one"), (&go, "Moves to the new one")] {
                if rows.is_empty() { continue }
                controls::heading(ui, title);
                controls::hint(ui, &sum(rows));
                for r in rows { line(ui, r) }
            }
        });
        if stay.is_empty() { ui.horizontal(|ui| { ui.label(Icon::Ok.text().color(colors().ok)); ui.label("Everything has a place on the new one."); }); }
        if !p.settings.left.is_empty() { controls::hint(ui, &format!("Not taken over from its settings: {}", p.settings.left.join(", "))); }
    }
    fn keys(&mut self, ui: &mut Ui, b: &MoveButtons) {
        controls::heading(ui, "Buttons");
        if b.made { controls::hint(ui, "The new keypad has no buttons yet. It gets the ones of the old one."); }
        let now: BTreeMap<i64, Option<i64>> = self.pairs.clone().unwrap_or_else(|| b.old.iter().map(|o| (o.button, b.pairs.iter().find(|p| p.old == o.button).map(|p| p.new))).collect());
        let mut change = None;
        ScrollArea::vertical().id_salt("keys").max_height(150.0).auto_shrink([false, true]).show(ui, |ui| for o in &b.old {
            let mut to = now.get(&o.button).copied().flatten();
            let mut all: Vec<(Option<i64>, &str)> = b.new.iter().map(|n| (Some(n.button), n.name.as_str())).collect();
            all.push((None, "None"));
            controls::row(ui, &o.name, |ui| if controls::choice(ui, &o.name, &mut to, &all, 200.0) { change = Some((o.button, to)) });
        });
        if let Some((old, to)) = change {
            let mut p = now;
            // One button cannot stand for two.
            for v in p.values_mut() { if v.is_some() && *v == to { *v = None } }
            p.insert(old, to);
            self.pairs = Some(p);
        }
    }
}
fn line(ui: &mut Ui, r: &Move) {
    ui.horizontal_wrapped(|ui| {
        (ui.spacing_mut().item_spacing.x, ui.spacing_mut().interact_size.y) = (6.0, 0.0);
        ui.label(if r.ok { icon(&r.kind).text().color(colors().muted) } else { Icon::Warning.text().color(colors().warn) });
        ui.label(&r.text);
        if !r.note.is_empty() { controls::hint(ui, &r.note); }
    });
}

/// After a replacement: what moved, and what a person has to look at.
pub struct Done { pub old: Option<i64>, pub new: i64, name: String, said: String, left: Vec<Move>, notes: Vec<String>, copy: Option<String>, watch: Watch }
impl Done {
    pub fn new(name: &str, v: &Value) -> Done {
        let n = |k: &str| v["moved"][k].as_u64().unwrap_or(0) as usize;
        let said: Vec<String> = [("scripts", "script", "scripts"), ("connections", "connection", "connections"), ("scenes", "lighting scene", "lighting scenes")].iter().filter(|k| n(k.0) > 0).map(|k| count(n(k.0), k.1, k.2)).collect();
        let list = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect() };
        let mut notes = list(&v["notes"]);
        let set = list(&v["settings"]["left"]);
        if !set.is_empty() { notes.push(format!("Not taken over from its settings: {}", set.join(", "))) }
        Done {
            old: v["old"].as_i64(), new: v["id"].as_i64().unwrap_or(0), name: name.into(), notes,
            said: if said.is_empty() { "Nothing in the project used it.".into() } else { format!("{} now belong{} to the new one.", said.join(", "), if said.len() == 1 && said[0].starts_with("1 ") { "s" } else { "" }) },
            left: serde_json::from_value(v["left"].clone()).unwrap_or_default(), copy: v["copy"].as_str().map(String::from), watch: Default::default(),
        }
    }
    pub fn text(&self) -> String { format!("{} is replaced. {}{}", self.name, self.said, self.copy.as_ref().map(|c| format!(" The project from before is saved in {c}.")).unwrap_or_default()) }
    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx) -> Option<Answer> {
        ui.label(self.text());
        if !self.left.is_empty() {
            controls::heading(ui, if self.old.is_some() { "This stays on the old one" } else { "This is gone with the old one" });
            ScrollArea::vertical().id_salt("left").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| for r in &self.left { line(ui, &Move { ok: false, ..r.clone() }) });
        }
        for n in &self.notes { states::note(ui, Icon::Warning, n) }
        ui.add_space(4.0);
        let knows = self.watch.read(cx);
        let mut next = None;
        if let Some(o) = knows.of(self.new).into_iter().find(|o| !o.row.identified) {
            controls::heading(ui, "The new one has no address yet");
            next = places(ui, &knows, o, !crate::look_only(cx));
        }
        if self.old.is_some() { controls::hint(ui, "Next: identify the new device if it has no address yet, and delete the old one when you have looked at this."); }
        next
    }
}
