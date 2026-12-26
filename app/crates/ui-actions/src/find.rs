//! Find in Project: search, where something is used, replace and copy, earlier versions of scripts, what nothing uses.
//! What looks like a mistake stands in Tools > Validate Project.
use crate::data::{Icons, Project, Rows, Show, var_row};
use crate::{history::History, lists::Lists, swap::Swap};
use area::{Area, Command, Cx, EventRef, Msg, Value, json};
use egui::{Key, Modifiers, Ui};
use kit::{Icon, Node, Tree, controls, menu, pickers, states, tree};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab { #[default] Search, Uses, Swap, History, Lists }
/// The tabs: their command, their name, and what each is for.
const TABS: &[(Tab, &str, Icon, &str, &str)] = &[
    (Tab::Search, "find.search", Icon::Search, "Search", "Searches every script and the name of every device, variable, timer, scene, schedule, macro, message and announcement."),
    (Tab::Uses, "find.uses", Icon::AreaFind, "Where Used", "Everything that needs one item, before you change or delete it."),
    (Tab::Swap, "find.swap", Icon::Compare, "Replace and Copy", "Move what a device does to another one, or copy its scripts. You see the list before anything changes."),
    (Tab::History, "find.history", Icon::History, "Script Changes", "Earlier versions of every script, kept on this computer. Renames and removed devices are not in it: Edit > Undo History."),
    (Tab::Lists, "find.lists", Icon::Variable, "Unused", "Variables, timers, macros, scenes, schedules, messages and announcements that nothing uses."),
];

/// Where a row leads.
#[derive(Clone)]
pub enum Go { Script(EventRef, Option<i64>), Uses(Value), Connections(i64), Agents(i64) }

/// A list of answers as rows, made once per answer.
#[derive(Default)]
pub struct Found { pub tree: Tree, made: Option<Arc<Value>>, pub nodes: Vec<Node>, pub go: HashMap<i64, Go> }
impl Found {
    pub fn fill(&mut self, v: &Arc<Value>, make: impl FnOnce(&mut Self, &Value)) {
        if self.made.as_ref().is_some_and(|m| Arc::ptr_eq(m, v)) { return }
        self.nodes.clear();
        self.go.clear();
        make(self, v);
        // All open: this is a list to read.
        self.tree.open = self.nodes.iter().map(|n| n.id).collect();
        self.made = Some(v.clone());
    }
    pub fn head(&mut self, text: String) { self.nodes.push(Node::new(tree::key(&("head", &text)), 0, text, Icon::None)) }
    /// Rows about scripts: the event once, its lines under it.
    pub fn scripts(&mut self, rows: &[&Value], depth: usize) {
        let mut last = None;
        for r in rows {
            let e = EventRef { device: r["device"].as_i64().unwrap_or(0), event: r["event"].as_i64().unwrap_or(0), variable: None, title: s(r, "title") };
            let at = (e.device, e.event);
            if last != Some(at) {
                let id = tree::key(&("event", depth, at, self.nodes.len()));
                self.nodes.push(Node::new(id, depth, e.title.clone(), Icon::Event));
                self.go.insert(id, Go::Script(e.clone(), None));
                last = Some(at);
            }
            if let Some(step) = r["step"].as_i64() {
                let id = tree::key(&("step", at, step, self.nodes.len()));
                let icon = match r["kind"].as_str() { Some("if") => Icon::Conditional, Some("while") => Icon::Loop, Some("else") => Icon::Else, _ => Icon::Command };
                self.nodes.push(Node::new(id, depth + 1, s(r, "text"), icon).muted(r["enabled"] == false).detail(if r["enabled"] == false { "disabled".into() } else { String::new() }));
                self.go.insert(id, Go::Script(e, Some(step)));
            }
        }
    }
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, empty: &str) -> Option<Go> {
        let out = self.tree.view(&self.nodes).single().empty(empty).show(ui);
        let mut go = out.activated;
        out.menu(|ui, id| if let Some(g) = self.go.get(&id) {
            let (i, t) = match g { Go::Script(..) => (Icon::AreaProgramming, "Open in Programming"), Go::Uses(_) => (Icon::AreaFind, "Where Used"), Go::Connections(_) => (Icon::AreaConnections, "Show in Connections"), Go::Agents(_) => (Icon::AreaAgents, "Open the agent") };
            if menu::item(ui, i, t, "Enter").clicked() { go = Some(id) }
            if menu::item(ui, Icon::Copy, "Copy text", "").clicked() { if let Some(n) = self.nodes.iter().find(|n| n.id == id) { ui.ctx().copy_text(n.label.clone()) } }
        });
        let g = self.go.get(&go?).cloned()?;
        match g {
            Go::Script(event, step) => { cx.publish(Msg::OpenScript { event, step }); None }
            Go::Connections(id) => { cx.publish(Msg::OpenItem { area: "connections", id }); None }
            Go::Agents(id) => { cx.publish(Msg::OpenItem { area: "agents", id }); None }
            g => Some(g),
        }
    }
}
/// Without the fields that say nothing.
fn whole(mut a: Value) -> Value { if let Some(o) = a.as_object_mut() { o.retain(|_, v| !v.is_null()) } a }
pub fn s(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or("").to_string() }
pub fn list<'a>(v: &'a Value, k: &str) -> Vec<&'a Value> { v[k].as_array().into_iter().flatten().collect() }

#[derive(Default)]
pub struct Find {
    tab: Tab,
    text: String,
    hits: Found,
    what: Option<Value>,
    uses: Found,
    /// The hit the other tabs were told about. What is picked there by hand afterwards stays.
    told: Option<i64>,
    swap: Swap,
    history: History,
    lists: Lists,
    /// Devices and variables to pick from.
    rows: Rows,
    made: Option<(Arc<Project>, Option<Arc<Icons>>, Option<Arc<Value>>)>,
    picks: Vec<pickers::Item>,
    pick_args: HashMap<i64, Value>,
}

impl Find {
    fn read(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool {
        let Some(p) = cx.ops.read::<Project>("programming", "tree", json!({})).show(ui, cx.ops, "Reading the project...") else { return false };
        let pics = cx.ops.read::<Icons>("system", "tree", json!({})).value;
        let lists = cx.ops.read::<Value>("find", "lists", json!({})).value;
        fn eq<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool { match (a, b) { (Some(a), Some(b)) => Arc::ptr_eq(a, b), (None, None) => true, _ => false } }
        if self.made.as_ref().is_some_and(|(a, b, c)| Arc::ptr_eq(a, &p) && eq(b, &pics) && eq(c, &lists)) { return true }
        self.rows = Rows::new(&p, pics.as_deref(), &Show { agents: true, variables: true, hidden: false, only: None, cat: None });
        self.picks.clear();
        self.pick_args.clear();
        for i in &self.rows.items { let mut i = i.clone(); i.detail = format!("{} {}", i.detail, i.id).trim().to_string(); self.pick_args.insert(i.id, json!({ "device": i.id })); self.picks.push(i) }
        if let Some(l) = &lists {
            for (k, one, icon) in [("macros", "macro", Icon::Macro), ("timers", "timer", Icon::Timer), ("scenes", "scene", Icon::Scene), ("schedules", "schedule", Icon::Scheduler), ("pushes", "push", Icon::Notification), ("emails", "email", Icon::Email), ("announcements", "announcement", Icon::Announcement)] {
                for x in list(l, k) { let id = tree::key(&(one, x["id"].as_i64())); self.pick_args.insert(id, json!({ one: x["id"] })); self.picks.push(pickers::Item::new(id, s(x, "name"), if one == "push" { "push notification" } else { one }, icon)) }
            }
        }
        for v in &self.rows.vars { if let Some(t) = self.rows.target.get(&v.id) { self.pick_args.insert(v.id, json!({ "device": t.device, "variable": t.variable })); } self.picks.push(v.clone()) }
        self.made = Some((p, pics, lists));
        true
    }

    fn search(&mut self, ui: &mut Ui, cx: &mut Cx) {
        // Opening the tab is asking to type.
        controls::toolbar(ui, |ui| { controls::start_here(controls::search(ui, &mut self.text, "Words in any order: a device, a command, a sentence", 0.0)); });
        if self.text.trim().chars().count() < 2 { 
            let ways = [(Icon::AreaFind, "Where is a device used?"), (Icon::Ok, "Look for mistakes"), (Icon::Variable, "What does nothing use?")];
            match states::offer(ui, Icon::Search, "What are you looking for?", "Type a device, a room, a command or part of a script line. Example: cans off", &ways) { Some(0) => self.turn(Tab::Uses, cx), Some(1) => cx.publish(Msg::Run("tools.check".into())), Some(2) => self.turn(Tab::Lists, cx), _ => {} }
            return
        }
        let Some(v) = cx.ops.read::<Value>("find", "search", json!({ "text": self.text.trim() })).show(ui, cx.ops, "Searching...") else { return };
        self.hits.fill(&v, |f, v| {
            let n = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
            let rows = list(v, "scripts");
            if !rows.is_empty() { let shown = if n("script_count") > rows.len() { format!(", the first {}", rows.len()) } else { String::new() }; f.head(format!("In Programming ({}{shown})", n("script_count"))); f.scripts(&rows, 1) }
            let things = list(v, "things");
            if !things.is_empty() { f.head(format!("Devices and Variables ({})", n("thing_count"))) }
            for t in things {
                let kind = match s(t, "kind") { k if k == "proxy" => "device".into(), k => k };
                let args = if matches!(kind.as_str(), "timer" | "scene" | "schedule" | "macro" | "push" | "email" | "announcement") { json!({ kind.as_str(): t[kind.as_str()] }) } else { json!({ "device": t["device"], "variable": t["variable"] }) };
                let id = tree::key(&("thing", args.to_string()));
                let icon = match Icon::named(&kind) { Icon::Unknown => match kind.as_str() { "schedule" => Icon::Scheduler, "push" => Icon::Notification, _ => Icon::Device }, i => i };
                f.nodes.push(Node::new(id, 1, s(t, "name"), icon).detail(if kind == "push" { "push notification".into() } else { kind }));
                f.go.insert(id, Go::Uses(args));
            }
        });
        let none = format!("Nothing in this project has all of these words: {}. Try fewer words.", self.text.trim());
        let go = self.hits.show(ui, cx, &none);
        // What was found stays selected on the other tabs.
        let now = self.hits.tree.one();
        if now.is_some() && now != self.told && let Some(Go::Uses(a)) = now.and_then(|id| self.hits.go.get(&id)).cloned() {
            if a["variable"].is_null() && let Some(d) = a["device"].as_i64() { self.swap.from(Some(d)) }
            self.what = Some(whole(a));
        }
        self.told = now;
        if let Some(Go::Uses(a)) = go { self.open(a) }
    }
    fn open(&mut self, a: Value) { self.what = Some(whole(a)); self.tab = Tab::Uses }
    /// Another tab. Where Used begins with the device that was selected on the page before, when nothing was picked yet.
    fn turn(&mut self, tab: Tab, cx: &Cx) {
        self.tab = tab;
        if tab == Tab::Uses && self.what.is_none() && let [id] = cx.shared.items[..] { self.what = Some(json!({ "device": id })) }
    }

    fn uses(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let mut now = self.what.as_ref().and_then(|w| if let Some(v) = w["variable"].as_i64() { Some(var_row(w["device"].as_i64()?, v)) } else if let Some(d) = w["device"].as_i64() { Some(d) } else { ["macro", "timer", "scene", "schedule", "push", "email", "announcement"].iter().find_map(|k| Some(tree::key(&(*k, Some(w[k].as_i64()?))))) });
        let mut inside = self.what.as_ref().is_some_and(|w| w["inside"] == true);
        let room = now.is_some_and(|n| self.rows.rooms.contains(&n));
        let mut changed = false;
        controls::toolbar(ui, |ui| {
            changed |= pickers::pick(ui, "Where Used", &mut now, &self.picks, "Pick a device, room, variable, timer, scene, schedule, macro, message or announcement", if room { ui.available_width() - 210.0 } else { 0.0 });
            if room { changed |= controls::switch(ui, &mut inside, "And all in this room").changed() }
        });
        if changed && let Some(mut a) = now.and_then(|n| self.pick_args.get(&n)).cloned() { if inside && room { a["inside"] = json!(true) } self.what = Some(a) }
        let Some(w) = self.what.clone() else { return states::empty(ui, Icon::AreaFind, "Where Used", "Pick something above. You see every script, connection and scene that needs it, before you change or remove it.") };
        let Some(v) = cx.ops.read::<Value>("find", "uses", w).show(ui, cx.ops, "Looking everywhere...") else { return };
        self.uses.fill(&v, |f, v| {
            let rows = list(v, "scripts");
            let own: Vec<&Value> = rows.iter().copied().filter(|r| r["how"] == "event").collect();
            let steps: Vec<&Value> = rows.iter().copied().filter(|r| r["how"] != "event").collect();
            if !own.is_empty() { f.head(format!("Scripts on its own events ({})", own.len())); f.scripts(&own, 1) }
            if !steps.is_empty() { f.head(format!("Lines that use it ({})", steps.len())); f.scripts(&steps, 1) }
            let c = list(v, "connections");
            if !c.is_empty() { f.head(format!("Connections ({})", c.len())) }
            for x in c { let id = tree::key(&("conn", x.to_string())); f.nodes.push(Node::new(id, 1, format!("{} {} {}->{}", s(x, "name"), if x["provider"] == true { "to" } else { "from" }, s(x, "to"), s(x, "to_name")), Icon::Connect).detail(s(x, "class"))); f.go.insert(id, Go::Connections(x["device"].as_i64().unwrap_or(0))); }
            let c = list(v, "scenes");
            if !c.is_empty() { f.head(format!("Lighting scenes ({})", c.len())) }
            for x in c { let id = tree::key(&("scene of", x.to_string())); f.nodes.push(Node::new(id, 1, s(x, "name"), Icon::Scene)); f.go.insert(id, Go::Uses(json!({ "scene": x["scene"] }))); }
            let c = list(v, "agents");
            if !c.is_empty() { f.head(format!("Agents that name it in their settings ({})", c.len())) }
            for x in c { let id = tree::key(&("agent of", x.to_string())); f.nodes.push(Node::new(id, 1, s(x, "name"), Icon::Agent)); f.go.insert(id, Go::Agents(x["agent"].as_i64().unwrap_or(0))); }
        });
        let lose: Vec<String> = list(&v, "lose").iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        controls::padded(ui, |ui| if lose.is_empty() { states::note(ui, Icon::Ok, &format!("{} is not used anywhere.", s(&v, "name"))) } else { states::note(ui, Icon::Info, &format!("Without {} you lose: {}.", s(&v, "name"), lose.join(", "))) });
        if let Some(Go::Uses(a)) = self.uses.show(ui, cx, "Not used anywhere") { self.open(a) }
    }
}

impl Area for Find {
    fn key(&self) -> &'static str { "find" }
    fn name(&self) -> &'static str { "Find in Project" }
    fn icon(&self) -> Icon { Icon::AreaFind }
    fn order(&self) -> i32 { 55 }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        cx.ops.read::<Value>("find", "history_note", json!({}));
        self.swap.finish(cx);
        self.history.finish(cx);
        self.lists.finish(cx);
        controls::pane_title(ui, "Find in Project", |_| {});
        let mut tab = self.tab;
        if kit::tabs(ui, "find", &mut tab, &TABS.iter().map(|t| (t.0, t.3)).collect::<Vec<_>>()) { self.turn(tab, cx) }
        if let Some(t) = TABS.iter().find(|t| t.0 == self.tab) { controls::padded(ui, |ui| { controls::hint(ui, t.4); }) }
        if matches!(self.tab, Tab::Uses | Tab::Swap | Tab::Lists) && !self.read(ui, cx) { return }
        match self.tab {
            Tab::Search => self.search(ui, cx),
            Tab::Uses => self.uses(ui, cx),
            Tab::Swap => self.swap.ui(ui, cx, &self.rows),
            Tab::History => self.history.ui(ui, cx),
            Tab::Lists => if let Some(a) = self.lists.ui(ui, cx) { self.open(a) },
        }
    }
    fn commands(&self, _: &Cx) -> Vec<Command> { let mut v = self.anywhere(); v[0] = Command::new("find.search", "Find in Programming", Icon::Search).menu("Edit").key(Modifiers::COMMAND, Key::F); v }
    fn anywhere(&self) -> Vec<Command> {
        let mut v: Vec<Command> = TABS.iter().map(|t| Command::new(t.1, if t.0 == Tab::Search { "Find in Programming" } else { t.3 }, t.2)).collect();
        v.push(Command::new("find.problems", "Validate Programming", Icon::Warning));
        v
    }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        // The mistakes in scripts stand with all others in Tools.
        if id == "find.problems" { return cx.publish(Msg::Run("tools.check".into())) }
        if let Some(t) = TABS.iter().find(|t| t.1 == id) { self.turn(t.0, cx) }
    }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::Find(_)) }
    fn receive(&mut self, m: Msg, _: &mut Cx) {
        match m {
            Msg::Find(t) => { self.text = t; self.tab = Tab::Search }
            Msg::Other { what: "uses", data, .. } => self.open(data),
            Msg::Other { what: "swap", data, .. } => { self.swap.from(data["from"].as_i64()); self.tab = Tab::Swap }
            _ => {}
        }
    }
}
