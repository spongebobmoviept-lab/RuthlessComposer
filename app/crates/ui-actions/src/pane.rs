//! The right pane, Device Actions: pick a device or a variable, pick what it can do, fill in the fields, put it
//! into the open script. Nothing here writes a script: that is the script editor, which gets
//! `Msg::Insert`. (Only the way around for "Execute Macro" goes straight to its op, the editor does not know it yet.)
use crate::data::{Act, Acts, Choice, Field, Icons, Project, Rows, Show, Target, VARIABLES};
use crate::make::{Make, What};
use crate::{form, remember};
use area::{Action, Area, Call, Command, Cx, EventRef, Jobs, LiveEvent, Msg, Place, StepKind, Value, json};
use egui::{Key, Modifiers, Ui};
use kit::{Held, Icon, Node, Tree, controls, drag, menu, pane, states, tree};
use std::collections::HashMap;
use std::sync::Arc;
use ui_script::shared::{self, Finder, Fold};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Tab { #[default] Commands, Conditions, Loops }

/// The step that is being changed.
struct Editing { event: EventRef, step: i64, title: String }
enum Todo { Macro(String), Made(What, String, Value, Option<(String, Value)>), Gone(String), /** An agent that the project did not have. */ Agent(String), /** The line a new timer does when it expires. */ Then(EventRef, String), /** The lines behind a Delay went to the new timer. */ Moved(String) }

/// What was just made, said at the foot of the tree. A message at the corner of the window would lie on the rows of this
/// pane. It goes when its thing is taken back with Undo, so no link leads to what is not there.
struct News { text: String, title: String, go: Option<&'static str>, until: f64 }

/// One row of the list: an action, of the selected thing or of a device in the selected room.
#[derive(Clone)]
struct Entry { act: Act, at: Target, /** The row is one entry of a dropdown: "Commands: Volume Up (pulse)". */ set: Option<(String, Value)> }
/// What the rows were made from. The same again: the same rows.
#[derive(PartialEq, Clone, Default)]
struct From { acts: usize, macros: usize, near: Vec<usize>, tab: Tab, find: String }

#[derive(Default)]
pub struct Actions {
    tree: Tree,
    rows: Rows,
    made: Option<(Arc<Project>, Option<Arc<Icons>>, Show)>,
    show: Option<Show>,
    tab: Tab,
    list: Tree,
    /// What the list was last made for: another device or tab starts at the top.
    top: Option<(Target, Tab)>,
    /// The rows of the list of actions, made once per answer.
    acts: Option<(From, Vec<Node>, HashMap<i64, Entry>)>,
    /// The answers those rows came from, held so that no other answer can stand at the same place.
    kept: Vec<Arc<Acts>>,
    /// Hits of the search in the other two tabs.
    others: Vec<(Tab, usize)>,
    /// What was typed last, for each action.
    values: HashMap<(Target, String), Value>,
    edit: Option<Editing>,
    /// The key to select when its list is there.
    want: Option<String>,
    jobs: Jobs<Todo>,
    make: Option<Make>,
    find: Finder,
    found: shared::Found,
    /// The entry that was picked last in each kind of list ("timer"), since the program was started.
    last: HashMap<String, Value>,
    /// A row to select as soon as the project has it.
    go: Option<i64>,
    /// The event whose room was opened here.
    seen: Option<(i64, i64)>,
    /// Variables that changed since the project was read: the controller says so by itself.
    live: HashMap<(i64, i64), String>,
    fresh: Vec<(i64, i64)>,
    /// A variable to delete.
    ask: Option<(String, i64)>,
    /// The script of what was just made.
    made_event: Option<EventRef>,
    /// The page of what was just made.
    made_agent: Option<i64>,
    /// What was just made, said in this pane.
    news: Option<News>,
    /// The pane under the tree, and the news, were there in the last frame.
    under: (bool, bool),
    /// The new timer is wanted for its own events.
    from_left: bool,
    /// Where the rows of the list stand.
    lines: crate::rows::Rows,
    /// The row that shall stand at the top of the tree.
    scroll: Option<usize>,
    /// Open the list of the entry that is still to be picked.
    open_pick: bool,
    /// The keyboard goes to "Find an action".
    to_find: bool,
}

/// The pane's own way to run a macro, for when the controller's list of actions has none ("macro.run" is an action like any other).
const MACRO: &str = "macro.step";
const SCRIPT: &str = "Open its script";
const AGENT: &str = "Open in Agents";
/// How high the line about what was just made is.
const NEWS: f32 = 70.0;

fn kind_of(a: &Act, looped: bool) -> StepKind {
    match a.key.as_str() {
        "flow.else" => StepKind::Else, "flow.break" => StepKind::Break, "flow.stop" => StepKind::Stop, "flow.delay" => StepKind::Delay,
        "flow.and" => StepKind::And, "flow.or" => StepKind::Or, "flow.comment" => StepKind::Comment,
        _ if a.kind != "conditional" => StepKind::Command,
        _ if looped => StepKind::While,
        _ => StepKind::If,
    }
}
fn tab_of(a: &Act) -> Tab {
    match a.key.as_str() { "flow.and" | "flow.or" => Tab::Conditions, _ if a.kind == "conditional" => Tab::Conditions, _ => Tab::Commands }
}
/// The driver's own name in front ("ON: Turn on the Lamp") says nothing new.
fn words_of(a: &Act) -> String { match a.label.split_once(": ") { Some((k, rest)) if a.key == format!("dw:{k}") && !rest.trim().is_empty() => rest.to_string(), _ => a.label.clone() } }

fn low(s: &str) -> String { s.trim().to_lowercase() }
fn has(words: &[&str], text: &str) -> bool { words.iter().all(|w| text.contains(w)) }
/// The entries of its dropdowns that fit the words, each as (field, value, label).
fn inside<'a>(a: &'a Act, words: &[&str]) -> Vec<(&'a str, &'a Choice)> {
    if words.is_empty() || a.disabled.is_some() { return vec![] }
    let name = low(&words_of(a));
    a.fields.iter().filter(|f| f.kind == "list").flat_map(|f| f.options.iter().map(move |o| (f.name.as_str(), o))).filter(|(_, o)| { let l = low(&o.label); words.iter().any(|w| l.contains(w)) && has(words, &format!("{name} {l}")) && (!of_variables(a) || l.rsplit("->").next().is_some_and(|v| v.split_whitespace().all(|x| words.contains(&x)))) }).take(12).collect()
}
/// Its list has every variable of the house: one of them is meant only by its whole name, not by a word in it.
fn of_variables(a: &Act) -> bool { a.fields.iter().any(|f| f.name == "source" && f.kind == "list") }
/// How well an action fits what was typed, the best first: its name, the start of it, whole words in it, parts of it, other
/// words for it, and last what only stands in one of its lists.
fn rank(a: &Act, find: &str) -> usize {
    let (name, words): (String, Vec<&str>) = (low(&words_of(a)), find.split_whitespace().collect());
    if words.is_empty() { return 0 }
    let own: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    if name == find { 0 } else if name.starts_with(find) { 1 } else if words.iter().all(|w| own.contains(w)) { 2 } else if has(&words, &name) { 3 } else if has(&words, &format!("{name} {} {}", low(&a.also), low(&a.key))) { 4 } else { 5 }
}
fn fits(a: &Act, words: &[&str]) -> bool { has(words, &format!("{} {} {}", low(&words_of(a)), low(&a.also), low(&a.key))) || !inside(a, words).is_empty() }

impl Actions {
    fn target(&self) -> Option<Target> { self.rows.target.get(&self.tree.one()?).copied() }
    fn entry(&self) -> Option<&Entry> { self.acts.as_ref()?.2.get(&self.list.one()?) }
    fn values_of(&self, t: Target, a: &Act) -> Value {
        let mut v = self.values.get(&(t, a.key.clone())).cloned().unwrap_or_else(|| a.defaults());
        // One that was picked or made here a moment ago, never simply the first of the list.
        for f in a.fields.iter().filter(|f| !f.pick.is_empty()) {
            if v[f.name.as_str()].is_null() && let Some(l) = self.last.get(&f.pick).filter(|l| f.options.iter().any(|o| o.value == **l)) { v[f.name.as_str()] = l.clone() }
        }
        v
    }
    fn action(&self, e: &Entry) -> Action {
        let (t, a) = (e.at, &e.act);
        let looped = self.tab == Tab::Loops && a.kind == "conditional";
        let flow = a.key.starts_with("flow.");
        Action { device: if flow { a.device } else { t.device }, variable: if flow { None } else { t.variable }, key: a.key.clone(), values: self.values_of(t, a), looped, kind: kind_of(a, looped), sentence: words_of(a) }
    }
    /// Remember what is set for an action, and the timer or macro in it for the next one.
    fn keep(&mut self, t: Target, a: &Act, v: Value) {
        for f in a.fields.iter().filter(|f| !f.pick.is_empty() && f.pick != "command" && !v[f.name.as_str()].is_null()) { self.last.insert(f.pick.clone(), v[f.name.as_str()].clone()); }
        self.values.insert((t, a.key.clone()), v);
    }

    fn read(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool {
        let Some(p) = cx.ops.read::<Project>("programming", "tree", json!({})).show(ui, cx.ops, "Reading the project...") else { return false };
        let pics = cx.ops.read::<Icons>("system", "tree", json!({})).value;
        let show = self.show.get_or_insert_with(|| Show { agents: !cx.settings.flag("actions.hide_agents"), variables: !cx.settings.flag("actions.hide_variables"), hidden: cx.settings.flag("actions.hidden_variables"), only: None, cat: None }).clone();
        let same = self.made.as_ref().is_some_and(|(a, b, s)| Arc::ptr_eq(a, &p) && *s == show && match (b, &pics) { (Some(a), Some(b)) => Arc::ptr_eq(a, b), (None, None) => true, _ => false });
        if !same {
            let first = self.made.is_none();
            self.rows = Rows::new(&p, pics.as_deref(), &show);
            if first { self.tree.open = self.rows.first_open() }
            self.made = Some((p, pics, show));
            // The rows that can get one more have a + at their end.
            for i in 0..self.rows.nodes.len() {
                let Some((_, text)) = self.rows.target.get(&self.rows.nodes[i].id).and_then(|t| self.adds(*t)) else { continue };
                self.rows.nodes[i].plus = text.into();
            }
            self.fresh = self.live.keys().copied().collect();
        }
        // The value beside a variable is the one it has now.
        for k in std::mem::take(&mut self.fresh) {
            let Some(v) = self.made.as_ref().and_then(|m| m.0.variables.iter().find(|v| (v.device, v.id) == k)) else { continue };
            let row = crate::data::var_row(k.0, k.1);
            if let (Some(x), Some(n)) = (self.live.get(&k), self.rows.nodes.iter_mut().find(|n| n.id == row)) { n.detail = crate::data::now(&crate::data::Var { value: x.clone(), ..v.clone() }) }
        }
        true
    }

    fn funnel(&mut self, ui: &mut Ui, cx: &mut Cx) {
        const NONE: Show = Show { agents: true, variables: true, hidden: false, only: None, cat: None };
        let Some(mut s) = self.show.clone() else { return };
        let icons = self.rows.icons.clone();
        // Blue only while it hides something.
        let r = controls::icon_toggle(ui, Icon::Filter, "Filter", s != NONE);
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_min_width(200.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            if menu::item(ui, Icon::Close, "Clear All Filters", "").clicked() { s = NONE; self.tree.filter.clear() }
            menu::separator(ui);
            let flip = |ui: &mut Ui, text: &str, on: &mut bool| if menu::item_with(ui, Icon::None, text, "", Some(*on), "").clicked() { *on = !*on };
            flip(ui, "Agents", &mut s.agents);
            flip(ui, "Device Variables", &mut s.variables);
            flip(ui, "Variables the driver hides", &mut s.hidden);
            menu::separator(ui);
            shared::category_menu(ui, cx.ops, &mut s.cat);
            menu::sub(ui, "Device Type", |ui| {
                if menu::item_with(ui, Icon::None, "All Device Types", "", Some(s.only.is_none()), "").clicked() { s.only = None }
                for i in icons { if menu::item_with(ui, i, &shared::kind_name(i), "", Some(s.only == Some(i)), "").clicked() { s.only = Some(i) } }
            });
        });
        if self.show.as_ref() != Some(&s) {
            cx.settings.set("actions.hide_agents", !s.agents);
            cx.settings.set("actions.hide_variables", !s.variables);
            cx.settings.set("actions.hidden_variables", s.hidden);
            self.show = Some(s);
        }
    }
    /// The room of the event that was just opened stands open here. Nothing is selected by that.
    fn follow(&mut self, cx: &Cx) {
        let now = cx.shared.event.as_ref().map(|e| (e.device, e.event));
        if now == self.seen || self.made.is_none() { return }
        self.seen = now;
        let Some(room) = now.and_then(|n| self.rows.room.get(&n.0).copied()).filter(|_| self.tree.filter.is_empty() && self.edit.is_none()) else { return };
        let Some(at) = self.rows.nodes.iter().position(|n| n.id == room) else { return };
        let mut depth = self.rows.nodes[at].depth;
        self.tree.open.insert(room);
        for n in self.rows.nodes[..at].iter().rev() { if n.depth < depth { depth = n.depth; self.tree.open.insert(n.id); } }
        // The room at the top of the pane with its devices under it.
        if let Some(row) = self.tree.visible(&self.rows.nodes).iter().position(|i| *i == at) { self.scroll = Some(row) }
    }

    /// The command that adds one more of what a row holds, and its name.
    fn adds(&self, t: Target) -> Option<(&'static str, &'static str)> {
        if t == (Target { device: VARIABLES, variable: None }) { Some(("actions.variable", "Add Variable...")) } else if self.is(t, "timer") { Some(("actions.timer", "Add Timer...")) } else if self.is(t, "macros") { Some(("actions.macro", "Add Macro...")) } else if self.is(t, "notification") { Some(("actions.push", "Add Push Notification...")) } else if self.is(t, "emailnotification") { Some(("actions.email", "Add Email...")) } else if self.is(t, "announcements") { Some(("actions.announcement", "Add Announcement...")) } else { None }
    }

    /// The tree. True when a row is selected, so there is something to show under it.
    fn top(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let before = self.tree.one();
        // An agent is looked for that the project does not have: its rooms' variables alone would say nothing about that.
        let want = low(&self.tree.filter);
        if want.chars().count() > 3 && let Some(known) = cx.ops.read::<Value>("agents", "known", json!({})).value {
            let words: Vec<&str> = want.split_whitespace().collect();
            if let Some(a) = known["agents"].as_array().into_iter().flatten().find(|a| a["in_project"] == false && a["warning"].as_str().unwrap_or("").is_empty() && { let n = low(a["name"].as_str().unwrap_or("")); words.iter().all(|w| n.contains(w)) }) {
                let name = a["name"].as_str().unwrap_or("").to_string();
                let look = shared::look_only(cx.ops);
                controls::toolbar(ui, |ui| {
                    controls::hint(ui, &format!("{name} is not in this project."));
                    if !look && !self.jobs.any() && controls::link(ui, "Add it").clicked() { self.jobs.start(Todo::Agent(name.clone()), cx.run("agents", "agent_add", json!({ "name": name, "file": a["file"] }))) }
                });
            }
        }
        if let Some(id) = self.go.filter(|i| self.rows.target.contains_key(i)) { self.go = None; self.tree.filter.clear(); self.tree.select(id) }
        let empty = "Nothing to show. Look at the filter.";
        let (devices, target) = (&self.rows.devices, &self.rows.target);
        let out = self.found.show(ui, &mut self.tree, &self.rows.nodes, empty, self.find.first(), |n| devices.contains(&n.id) || n.depth == 0 && n.icon != Icon::Project && target.contains_key(&n.id));
        shared::tree_has(cx.ctx, "right", out.focused);
        let (mut run, mut fold) = (None, None);
        if let Some((cmd, _)) = out.plus.and_then(|id| self.rows.target.get(&id)).and_then(|t| self.adds(*t)) { run = Some(cmd) }
        // Composer's keys for this tree, only while it has the keyboard: in the script the same keys move a line and find words.
        Fold::keys(ui, out.focused, &mut fold);
        out.menu(|ui, id| {
            Fold::menu(ui, &mut fold);
            menu::separator(ui);
            let Some(t) = self.rows.target.get(&id).copied() else { return };
            if let Some((cmd, text)) = self.adds(t) && menu::item(ui, Icon::Add, text, "").clicked() { run = Some(cmd) }
            if menu::item(ui, Icon::AreaFind, "Where Used", "").clicked() { run = Some("uses") }
            if t.device == VARIABLES && t.variable.is_some() && menu::item(ui, Icon::Delete, "Delete...", "").clicked() { run = Some("delete") }
            if t.variable.is_none() && (self.rows.devices.contains(&id) || self.rows.rooms.contains(&id)) {
                if menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id }) }
                if menu::item(ui, Icon::Info, "Info...", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id }); cx.publish(Msg::Run("system.info".into())) }
                if menu::item(ui, Icon::AreaProgramming, "Show its events", "").clicked() { cx.publish(Msg::OpenItem { area: "script", id }) }
                if menu::item(ui, Icon::Compare, "Replace or Copy...", "").clicked() { run = Some("swap") }
            }
        });
        if let Some(f) = fold { f.go(self.found.open(&mut self.tree), &self.rows.nodes, &self.rows.rooms, &self.rows.devices) }
        match run {
            Some("uses") => if let Some(t) = self.target() { cx.publish(Msg::Other { to: "find", what: "uses", data: json!({ "device": t.device, "variable": t.variable }) }); cx.publish(Msg::Show("find")) },
            Some("swap") => if let Some(t) = self.target() { cx.publish(Msg::Other { to: "find", what: "swap", data: json!({ "from": t.device }) }); cx.publish(Msg::Show("find")) },
            Some("delete") => if let Some(Target { variable: Some(v), .. }) = self.target() {
                let name = self.tree.one().and_then(|r| self.rows.node(r)).map_or(String::new(), |n| n.label.clone());
                self.ask = Some((name, v));
            },
            Some(x) => self.run(x, cx),
            None => {}
        }
        // Another thing: the word that was looked for in the actions of the last one says nothing about it.
        if (out.changed || before != self.tree.one()) && self.edit.is_none() { self.list.selected.clear(); self.list.filter.clear() }
    }
    fn is(&self, t: Target, agent: &str) -> bool {
        t.variable.is_none() && self.made.as_ref().is_some_and(|(p, ..)| { fn has(n: &[crate::data::Item], id: i64, f: &str) -> bool { n.iter().any(|x| x.id == id && x.driver.as_deref() == Some(f) || has(&x.children, id, f)) } has(&p.nodes, t.device, &format!("control4_agent_{agent}.c4i")) })
    }
    /// The devices of a room, for "In this room".
    fn in_room(&self, room: i64) -> Vec<i64> { self.rows.devices.iter().copied().filter(|d| self.rows.room.get(d) == Some(&room)).collect() }

    /// The rows of the list: groups, with what they can do under them.
    fn arrange(&mut self, a: Arc<Acts>, macros: Option<Arc<Value>>, near: Vec<(i64, Arc<Acts>)>, t: Target) {
        let from = From { acts: Arc::as_ptr(&a) as usize, macros: macros.as_ref().map_or(0, |m| Arc::as_ptr(m) as usize), near: near.iter().map(|n| Arc::as_ptr(&n.1) as usize).collect(), tab: self.tab, find: low(&self.list.filter) };
        if self.acts.as_ref().is_none_or(|x| x.0 != from) {
            let mut all = a.actions.clone();
            if let (Some(m), true) = (&macros, a.actions.is_empty() && self.is(t, "macros")) {
                let options: Vec<Choice> = m["macros"].as_array().into_iter().flatten().map(|x| Choice { value: x["id"].clone(), label: x["name"].as_str().unwrap_or("").into() }).collect();
                let off = options.is_empty().then(|| "There are no macros yet.".to_string());
                all.push(Act { key: MACRO.into(), label: "Execute Macro".into(), also: "run".into(), why: "no macros yet".into(), go: "macro".into(), group: "Macros".into(), kind: "command".into(), device: t.device, disabled: off, fields: vec![Field { name: "macro".into(), label: "Select Macro".into(), pick: "macro".into(), kind: "list".into(), options, ..Default::default() }] });
            }
            let tab = self.tab;
            // What a room lets do on the device of its volume acts on that device.
            let room = t.variable.is_none() && self.rows.rooms.contains(&t.device);
            let whose = |x: &Act| if room && x.device != 0 && x.device != t.device { Target { device: x.device, variable: None } } else { t };
            let here = |x: &Act, tab: Tab| tab_of(x) == tab || tab == Tab::Loops && x.kind == "conditional";
            let find = from.find.clone();
            let words: Vec<&str> = find.split_whitespace().collect();
            self.others = if words.is_empty() && all.iter().any(|x| here(x, tab)) { vec![] } else { [Tab::Commands, Tab::Conditions, Tab::Loops].into_iter().filter(|o| *o != tab).map(|o| (o, all.iter().filter(|x| here(x, o) && fits(x, &words)).count())).filter(|x| x.1 > 0).collect() };
            let mut groups: Vec<(String, Vec<Act>)> = Vec::new();
            for x in all.into_iter().filter(|x| here(x, tab)) { match groups.iter_mut().find(|g| g.0 == x.group) { Some(g) => g.1.push(x), None => groups.push((x.group.clone(), vec![x])) } }
            // What everybody uses first (on, off, toggle).
            groups.sort_by_key(|g| !matches!(g.0.as_str(), "Commands" | "Conditionals"));
            // What was looked for by its name comes before what only has the words somewhere.
            if !words.is_empty() {
                for g in &mut groups { g.1.sort_by_key(|x| rank(x, &find)) }
                groups.sort_by_key(|g| g.1.first().map_or(9, |x| rank(x, &find)));
            }
            let (mut nodes, mut by) = (Vec::new(), HashMap::new());
            let open = &mut self.list.open;
            let mut group = |nodes: &mut Vec<Node>, name: &str| { let id = tree::key(&("group", name)); nodes.push(Node::new(id, 0, name, Icon::None)); open.insert(id); };
            for (g, list) in groups {
                group(&mut nodes, &g);
                // What works stands first.
                let (on, off): (Vec<_>, Vec<_>) = list.into_iter().partition(|x| x.disabled.is_none());
                for x in on.into_iter().chain(off) {
                    let id = tree::key(&("act", &x.key, x.device));
                    let (name, icon) = (words_of(&x), kind_of(&x, tab == Tab::Loops).icon());
                    let why = if x.disabled.is_none() { "" } else if x.why.is_empty() { "not possible yet" } else { &x.why };
                    nodes.push(Node::new(id, 1, name.clone(), icon).muted(x.disabled.is_some()).detail(why).also(format!("{} {}", x.key, x.also)));
                    for (field, o) in inside(&x, &words) {
                        let k = tree::key(&("entry", &x.key, field, o.value.to_string()));
                        nodes.push(Node::new(k, 1, format!("{}: {}", name.split(" (").next().unwrap_or(&name), o.label), icon).also(name.clone()));
                        by.insert(k, Entry { act: x.clone(), at: whose(&x), set: Some((field.to_string(), o.value.clone())) });
                    }
                    by.insert(id, Entry { at: whose(&x), act: x, set: None });
                }
            }
            // A room has no volume of its own: what its devices can do with these words.
            let mut hits = vec![];
            for (d, acts) in &near {
                let name = self.rows.node(*d).map_or(String::new(), |n| n.label.clone());
                for x in acts.actions.iter().filter(|x| x.disabled.is_none() && here(x, tab) && has(&words, &format!("{} {}", low(&words_of(x)), low(&x.also)))).take(4) { hits.push((format!("{name}: {}", words_of(x)), *d, x.clone())) }
            }
            if !hits.is_empty() {
                group(&mut nodes, "In this room");
                for (text, d, x) in hits.into_iter().take(12) {
                    let id = tree::key(&("near", &x.key, d));
                    nodes.push(Node::new(id, 1, text, kind_of(&x, tab == Tab::Loops).icon()).also(x.also.clone()));
                    by.insert(id, Entry { act: x, at: Target { device: d, variable: None }, set: None });
                }
            }
            self.kept = near.into_iter().map(|n| n.1).chain([a]).collect();
            self.acts = Some((from, nodes, by));
        }
        if self.top != Some((t, self.tab)) { self.top = Some((t, self.tab)); self.lines.top() }
        if let Some(k) = self.want.clone() && let Some(id) = self.acts.as_ref().and_then(|x| x.2.iter().find(|(_, e)| e.act.key == k && e.at == t && e.set.is_none()).map(|x| *x.0)) { self.list.select(id); self.want = None }
    }

    fn bottom(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(row) = self.tree.one() else { return };
        let (label, full) = self.rows.node(row).map_or(Default::default(), |n| (n.label.clone(), self.rows.items.iter().find(|i| i.id == row && !i.detail.is_empty()).map(|i| format!("{}->{}", i.detail, i.label))));
        let t = self.target();
        let adds = t.and_then(|t| self.adds(t));
        let (mut run, mut busy) = (None, false);
        let answer = t.map(|t| { let mut args = json!({ "id": t.device }); if let Some(v) = t.variable { args["variable"] = json!(v) } cx.ops.read::<Acts>("programming", "actions", args) });
        if let Some(a) = &answer { busy = a.busy }
        let at = ui.cursor().min;
        let of_var = t.filter(|t| t.variable.is_some()).and_then(|_| self.rows.vars.iter().find(|v| v.id == row)).filter(|v| !v.detail.is_empty()).map(|v| format!("{}->{}", v.detail, v.label));
        let title = match &full { None if of_var.is_some() => format!("{} Actions", of_var.as_deref().unwrap_or("")), Some(f) if t.is_some_and(|t| t.variable.is_none()) => format!("{} Actions", f.rsplit("->").take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("->")), _ => format!("{label} Actions") };
        controls::pane_title(ui, &title, |ui| {
            if let Some((cmd, text)) = adds && controls::button(ui, Icon::Add, text).clicked() { run = Some(cmd) }
            if busy { states::busy(ui) }
        });
        if let Some(f) = full { ui.interact(egui::Rect::from_min_size(at, egui::vec2(ui.available_width() * 0.6, kit::sizes().bar)), ui.scope_id().with("path"), egui::Sense::hover()).on_hover_text(f); }
        if let Some(c) = run { self.run(c, cx) }
        let (Some(t), Some(answer)) = (t, answer) else {
            return states::empty(ui, Icon::Command, "There are no commands for the selected item.", "Pick a variable under it.");
        };
        let macros = if self.is(t, "macros") { cx.ops.read::<Value>("find", "lists", json!({})).value } else { None };
        let Some(acts) = answer.show(ui, cx.ops, "Asking what it can do...") else { return };
        // With a room and a word to look for, its devices are asked too.
        let find = low(&self.list.filter);
        let near: Vec<(i64, Arc<Acts>)> = if t.variable.is_none() && self.rows.rooms.contains(&t.device) && find.chars().count() > 2 { self.in_room(t.device).into_iter().filter_map(|d| Some((d, cx.ops.read::<Acts>("programming", "actions", json!({ "id": d })).value?))).collect() } else { vec![] };
        self.arrange(acts, macros, near, t);
        // The search may hide what was picked: then nothing is picked.
        if let (Some(id), Some((_, nodes, _))) = (self.list.one(), &self.acts) && !find.is_empty() && !self.list.visible(nodes).iter().any(|i| nodes[*i].id == id) { self.list.selected.clear(); }
        self.preview(ui, cx);
        let was = self.tab;
        kit::tabs(ui, "actions", &mut self.tab, &[(Tab::Commands, "Commands"), (Tab::Conditions, "Conditionals"), (Tab::Loops, "Loops")]);
        // The rows of the other tab are made in the next frame.
        if was != self.tab { self.list.selected.clear(); ui.ctx().request_repaint(); return }
        // A message does not cover what is clicked next.
        kit::toast::keep_clear(ui.ctx(), ui.max_rect());
        // The button has its place under the list all the time, so nothing moves when a row is picked.
        let all = ui.available_rect_before_wrap();
        let (list, low) = all.split_top_bottom_at_y(all.bottom() - kit::sizes().bar);
        pane(ui, list, |ui| self.pick(ui, cx));
        ui.painter().hline(low.x_range(), low.top(), egui::Stroke::new(1.0, kit::colors().line));
        pane(ui, low, |ui| self.button(ui, cx));
    }

    fn pick(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let mut enter = false;
        let was = self.list.one();
        let go = std::mem::take(&mut self.to_find);
        controls::toolbar(ui, |ui| {
            let r = controls::search(ui, &mut self.list.filter, "Find an action", 0.0);
            if go { r.request_focus() }
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.list.filter.trim().is_empty();
        });
        let Some((_, nodes, by)) = &self.acts else { return };
        let seen = self.list.visible(nodes);
        if enter && let Some(id) = seen.iter().map(|i| nodes[*i].id).find(|i| by.get(i).is_some_and(|e| e.act.disabled.is_none())) { self.list.select(id) }
        let empty = match self.tab { Tab::Commands => "There are no commands for the selected item.", Tab::Conditions => "There are no conditionals for the selected item.", Tab::Loops => "There are no loops for the selected item." };
        if seen.is_empty() && (!self.list.filter.trim().is_empty() || !self.others.is_empty()) {
            let what = self.list.filter.trim().to_string();
            controls::padded(ui, |ui| {
                controls::hint(ui, &if what.is_empty() { empty.to_string() } else { format!("Nothing here is called \"{what}\".") });
                for (tab, n) in self.others.clone() {
                    let name = match tab { Tab::Commands => "Commands", Tab::Conditions => "Conditionals", Tab::Loops => "Loops" };
                    if controls::link(ui, &format!("Look in: {name} ({n})")).clicked() { self.tab = tab }
                }
            });
            return
        }
        if seen.is_empty() { return controls::padded(ui, |ui| { controls::hint(ui, empty); }) }
        // What the picked row needs is drawn right under it.
        let e = self.entry().cloned();
        let mut values = e.as_ref().map_or(Value::Null, |e| self.values_of(e.at, &e.act));
        let bad = e.as_ref().and_then(|e| self.sentence(e, cx).err());
        let (mut changed, mut go) = (false, None);
        let open = std::mem::take(&mut self.open_pick);
        let Actions { lines, list, acts, rows, .. } = self;
        let out = lines.show(ui, list, &acts.as_ref().unwrap().1, &seen, |ui| {
            let Some(a) = e.as_ref().map(|e| &e.act) else { return };
            if let Some(w) = a.disabled.as_ref().or(bad.as_ref()) { states::note(ui, Icon::Info, w); }
            if a.disabled.is_some() {
                let way = match a.go.as_str() { "media" => "Go to Media", "connections" => "Go to Connections", "agents" => "Go to Agents", "scenes" => "Go to Advanced Lighting", "timer" => "Add Timer...", "macro" => "Add Macro...", "variable" => "Add Variable...", _ => "" };
                if !way.is_empty() && controls::button(ui, if way.starts_with("Add") { Icon::Add } else { Icon::Next }, way).clicked() { go = Some(a.go.clone()) }
            } else { changed = form::show(ui, cx.ops, a, &mut values, rows, open) }
        });
        if let Some(e) = e.filter(|_| changed) { self.keep(e.at, &e.act, values) }
        if self.list.one() != was { self.picked() }
        if out.lifted.is_some() { self.lift(cx) }
        if out.activated { self.add(cx) }
        if let Some(g) = go { self.go_to(&g, cx) }
    }
    /// The row that was picked up is held as the action it stands for.
    fn lift(&mut self, cx: &mut Cx) {
        let Some(e) = self.entry().filter(|e| e.act.disabled.is_none() && e.act.key != MACRO) else { return };
        let x = self.action(e);
        if let Some(w) = e.act.unpicked(&x.values) { kit::toast::info(cx.ctx, w) } else { drag::lift(cx.ctx, Held::new("action", vec![], &x.sentence, x.kind.icon()).with(x)) }
    }
    /// Where a grey row can be put right.
    fn go_to(&mut self, what: &str, cx: &mut Cx) {
        match what {
            "timer" => self.run("actions.timer", cx), "macro" => self.run("actions.macro", cx), "variable" => self.run("actions.variable", cx),
            "media" => cx.publish(Msg::Show("media")), "connections" => cx.publish(Msg::Show("connections")),
            "scenes" => match self.agent("adv_lighting") { Some(id) => cx.publish(Msg::OpenItem { area: "agents", id }), None => cx.publish(Msg::Show("agents")) },
            "agents" => if let Some(t) = self.target() { cx.publish(Msg::OpenItem { area: "agents", id: t.device }) },
            _ => {}
        }
    }
    /// A row of the list was selected. One that stands for an entry of a dropdown fills that in.
    fn picked(&mut self) {
        let Some(e) = self.entry().cloned() else { return };
        if let Some((f, v)) = e.set { let mut x = self.values_of(e.at, &e.act); x[f.as_str()] = v; self.keep(e.at, &e.act, x) }
    }

    /// Why this action cannot go into the script now, if so.
    fn off(&self, e: &Entry, cx: &Cx) -> Option<String> {
        if let Some(w) = &e.act.disabled { return Some(w.clone()) }
        if shared::look_only(cx.ops) { return Some(shared::LOOK.into()) }
        if self.edit.is_none() && cx.shared.event.is_none() { return Some("Pick an event at the left first.".into()) }
        e.act.unpicked(&self.values_of(e.at, &e.act))
    }
    /// The sentence the controller will show, or why there is none.
    fn sentence(&self, e: &Entry, cx: &Cx) -> Result<String, String> {
        let values = self.values_of(e.at, &e.act);
        if e.act.disabled.is_some() || e.act.unpicked(&values).is_some() { return Ok(words_of(&e.act)) }
        if e.act.key == MACRO { return Ok(format!("Execute macro '{}'", e.act.fields[0].options.iter().find(|o| o.value == values["macro"]).map_or("", |o| &o.label))) }
        let p = cx.ops.read::<Value>("programming", "preview", json!({ "action": self.action(e).to_json() }));
        if let Some(e) = p.error { return Err(e.message.clone()) }
        Ok(p.value.as_ref().and_then(|v| v["text"].as_str().map(str::to_string)).unwrap_or_else(|| words_of(&e.act)))
    }

    /// The line as the script will show it, where Composer has it: under the title. Drag it, or double-click it.
    fn preview(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let c = kit::colors();
        let e = self.entry().cloned();
        let said = e.as_ref().map(|e| self.sentence(e, cx));
        let on = e.as_ref().is_some_and(|e| e.act.disabled.is_none() && e.act.unpicked(&self.values_of(e.at, &e.act)).is_none()) && matches!(said, Some(Ok(_)));
        let text = match (&e, &said) { (None, _) => match self.tab { Tab::Commands => "Pick a command below, then drag this or double-click it.", Tab::Conditions => "Pick a conditional below, then drag this or double-click it.", Tab::Loops => "Pick a loop below, then drag this or double-click it." }.to_string(), (Some(_), Some(Ok(t))) => t.clone(), (Some(e), _) => words_of(&e.act) };
        let icon = match (&e, self.tab) { (Some(e), t) => kind_of(&e.act, t == Tab::Loops).icon(), (None, Tab::Commands) => StepKind::Command.icon(), (None, Tab::Conditions) => StepKind::If.icon(), (None, Tab::Loops) => StepKind::While.icon() };
        let mut cut = false;
        let r = egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 4 }).show(ui, |ui| egui::Frame::new().fill(c.raised).stroke(egui::Stroke::new(1.0, c.line)).corner_radius(6).inner_margin(egui::Margin::symmetric(9, 7)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            // Two lines always: a box that grows would push the list under the pointer away.
            ui.horizontal_top(|ui| {
                icon.show(ui);
                let mut job = egui::text::LayoutJob::simple(text.clone(), kit::theme::body(), if on { c.text } else { c.muted }, ui.available_width());
                job.wrap.max_rows = 2;
                let two = 2.0 * ui.fonts_mut(|f| f.row_height(&kit::theme::body()));
                let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), two), egui::Sense::hover());
                let g = ui.painter().layout_job(job);
                cut = g.elided;
                ui.painter().galley(r.min, g, c.text);
            });
        }).response).inner;
        let Some(e) = e else { return };
        let r = ui.interact(r.rect, ui.scope_id().with("line"), egui::Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, format!("Line: {text}")));
        if !on { return }
        if r.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::Grab) }
        if r.drag_started() && e.act.key != MACRO { let mut x = self.action(&e); x.sentence = text.clone(); drag::lift(ui.ctx(), Held::new("action", vec![], &text, icon).with(x)) }
        if controls::twice(&r) { self.add(cx) }
        r.on_hover_text(if cut { format!("{text}\n\nDrag it into the script, or double-click it") } else { "Drag it into the script, or double-click it".into() });
    }

    /// Add to Script, and beside it where the line will stand or what is still missing.
    fn button(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let e = self.entry().cloned();
        let bad = e.as_ref().and_then(|e| self.sentence(e, cx).err());
        let off = match &e { Some(e) => self.off(e, cx).or(bad.clone()), None => Some(match self.tab { Tab::Commands => "Pick a command first.", Tab::Conditions => "Pick a conditional first.", Tab::Loops => "Pick a loop first." }.to_string()) };
        let mut press = false;
        controls::toolbar(ui, |ui| {
            let why = off.clone().unwrap_or_default();
            let (icon, text) = if self.edit.is_some() { (Icon::Save, "Save Line") } else { (Icon::Add, "Add to Script") };
            if controls::button_with(ui, icon, text, controls::Tone::Primary, off.is_none(), &why).clicked() { press = true }
            // The long reasons stand under the row.
            let say = if e.as_ref().is_some_and(|e| e.act.disabled.is_some()) || bad.is_some() { String::new() } else if let Some(w) = &off { if w == shared::LOOK { shared::LOOK_SHORT.into() } else { w.clone() } } else if self.edit.is_some() { String::new() } else { shared::place(cx.ctx) };
            if !say.is_empty() { ui.add(egui::Label::new(egui::RichText::new(&say).font(kit::theme::small()).color(kit::colors().muted)).truncate()).on_hover_text(if off.as_deref() == Some(shared::LOOK) { shared::LOOK } else { &say }); }
        });
        if press { self.add(cx) }
    }

    /// Put the selected action into the script, or save the line that is being changed.
    fn add(&mut self, cx: &mut Cx) {
        let Some(e) = self.entry().cloned() else { return };
        let (t, a) = (e.at, e.act.clone());
        let values = self.values_of(t, &a);
        if let Some(w) = self.off(&e, cx) {
            // A double click on "Start Timer" asks which one.
            if a.disabled.is_none() && a.unpicked(&values).is_some() { self.open_pick = true; return }
            return kit::toast::info(cx.ctx, w)
        }
        let mut x = self.action(&e);
        self.keep(t, &a, values);
        if a.key == MACRO {
            if self.edit.is_some() { return kit::toast::info(cx.ctx, "This line cannot become a macro. Add the macro as a new line.") }
            let Some(e) = &cx.shared.event else { return };
            let p = cx.shared.position;
            let name = a.fields[0].options.iter().find(|o| o.value == x.values["macro"]).map_or(String::new(), |o| o.label.clone());
            return self.jobs.start(Todo::Macro(name), cx.run("find", "macro_step", p.put(json!({ "device": e.device, "event": e.event, "macro": x.values["macro"] }))));
        }
        let p = cx.ops.read::<Value>("programming", "preview", json!({ "action": x.to_json() }));
        if let Some(e) = p.error { return cx.error(&e) }
        if let Some(s) = p.value.as_ref().and_then(|v| v["text"].as_str()) { x.sentence = s.to_string() }
        match self.edit.take() { Some(e) => cx.publish(Msg::ReplaceStep { event: e.event, step: e.step, action: x }), None => {
            cx.publish(Msg::Insert(x));
            // After the question comes what shall happen: the commands again, also when it joined an If with And or Or.
            if self.tab != Tab::Commands && a.kind == "conditional" { self.tab = Tab::Commands; self.list.selected.clear(); self.list.filter.clear() }
        } }
    }
    fn agent(&self, agent: &str) -> Option<i64> {
        fn find(l: &[crate::data::Item], f: &str) -> Option<i64> { l.iter().find_map(|i| if i.driver.as_deref() == Some(f) { Some(i.id) } else { find(&i.children, f) }) }
        find(&self.made.as_ref()?.0.nodes, &format!("control4_agent_{agent}.c4i"))
    }

    fn finish(&mut self, cx: &mut Cx) {
        if self.news.as_ref().is_some_and(|n| cx.ctx.input(|i| i.time) > n.until || !cx.undo.titles().0.contains(&n.title.as_str())) { self.news = None }
        for (todo, r) in self.jobs.done() {
            let v = match r { Ok(v) => v, Err(e) => {
                if let Todo::Made(What::Macro { .. }, n, ..) = &todo && e.detail.as_ref().is_some_and(|d| d["add_agent"] == true) { self.make = Some(Make::with_agent(n.clone())); continue }
                cx.error(&e); continue
            } };
            let id = v["id"].as_i64();
            match todo {
                Todo::Macro(n) => { cx.ok(format!("Added: execute macro {n}")); remember(cx, format!("add execute macro {n}"), &v) }
                // What was just made is selected: in the tree, and in the list of timers or macros.
                Todo::Gone(n) => cx.ok(format!("Deleted {n}")),
                Todo::Agent(n) => { cx.ok(format!("{n} is in the project now")); cx.ops.refresh("programming"); if let Some(i) = id.or(v["agent"].as_i64()) { self.go = Some(i) } }
                Todo::Moved(n) => {
                    remember(cx, "use a timer instead of the Delay", &v);
                    self.say(format!("Timer {n} does it now, and can be stopped"), Some(SCRIPT), cx);
                    cx.ops.refresh("programming");
                }
                Todo::Then(event, text) => {
                    let at = |op: &str, k: &str, x: Value| { let mut a = json!({ "device": event.device, "event": event.event }); a[k] = x; Call::new("programming", op, a) };
                    cx.did(format!("add {text} to the timer"), at("remove_step", "steps", json!([v["added"]])), at("restore", "script", v["lines"].clone()));
                    self.say(format!("When it expires: {text}"), Some(SCRIPT), cx);
                    self.made_event = Some(event);
                }
                Todo::Made(what @ (What::Push | What::Email | What::Announcement), n, a, _) => {
                    let (one, agent, pick) = match what { What::Push => ("push notification", "notification", "push notification"), What::Email => ("email", "emailnotification", "email"), _ => ("announcement", "announcements", "announcement") };
                    crate::make::undoable(cx, what, &n, a, &v);
                    self.go = self.agent(agent);
                    self.made_agent = self.go;
                    if let Some(a) = self.go { self.values.retain(|k, _| k.0.device != a) }
                    if let Some(i) = id { self.last.insert(pick.into(), json!(i)); }
                    self.say(format!("Added {one} {n}"), Some(AGENT), cx);
                }
                Todo::Made(What::Variable, n, a, _) => { crate::make::undoable(cx, What::Variable, &n, a, &v); self.say(format!("Added variable {n}"), None, cx); if let Some(i) = v["variable_id"].as_i64() { self.go = Some(crate::data::var_row(VARIABLES, i)) } }
                Todo::Made(What::Timer, n, a, then) => { cx.publish(Msg::Other { to: "script", what: "timer", data: json!(true) }); crate::make::undoable(cx, What::Timer, &n, a, &v); self.say(format!("Added timer {n}"), Some(SCRIPT), cx); if std::mem::take(&mut self.from_left) && let (Some(i), Some(d)) = (id, self.agent("timer").or(v["agent_id"].as_i64())) { cx.publish(Msg::OpenScript { event: area::EventRef { device: d, event: 100_000 + i, variable: None, title: format!("When Timer '{n}' expires") }, step: None }) } if let Some(i) = id { self.last.insert("timer".into(), json!(i)); self.made_one("timer", json!(i)) } let agent = self.agent("timer").or(v["agent_id"].as_i64()); self.go = agent;
                    if let (Some(d), Some(i)) = (agent, id) {
                        let event = EventRef { device: d, event: 100_000 + i, variable: None, title: format!("When Timer '{n}' expires") };
                        if let Some(m) = then.as_ref().map(|t| &t.1["move"]).filter(|m| m.is_object()) {
                            let mut a = m.clone();
                            a["timer"] = json!(i);
                            self.jobs.start(Todo::Moved(n.clone()), cx.run("programming", "delay_to_timer", a));
                            self.made_event = Some(event)
                        } else if let Some((text, action)) = then {
                            // This script restarts it; what it does then goes into its own script.
                            if cx.shared.event.is_some() { cx.publish(Msg::Insert(Action { device: d, variable: None, key: "timer.RestartTimer".into(), values: json!({ "timer": i.to_string() }), looped: false, kind: StepKind::Command, sentence: format!("Restart Timer '{n}'") })) }
                            self.jobs.start(Todo::Then(event, text), cx.run("programming", "add_step", json!({ "device": d, "event": 100_000 + i, "parent": 0, "before": 0, "action": action })));
                        } else { self.made_event = Some(event) }
                    } }
                Todo::Made(What::Macro { .. }, n, ..) => { remember(cx, format!("add macro {n}"), &v); self.say(format!("Added macro {n}"), Some(SCRIPT), cx); if let Some(i) = id { self.made_one("macro", json!(i)) } self.go = v["agent"].as_i64().or_else(|| self.agent("macros")); if let (Some(d), Some(i)) = (self.go, id) { self.made_event = Some(EventRef { device: d, event: i, variable: None, title: format!("When macro '{n}' is executed") }) } }
            }
        }
        let asked = self.make.as_ref().is_some_and(|m| m.what == What::Timer);
        let known = crate::make::Known::read(self.make.as_ref(), cx);
        let made = Make::show(&mut self.make, cx.ctx, &known);
        // The words that asked for the timer stay in their field, to go on with.
        if asked && made.is_none() && self.make.is_none() { cx.publish(Msg::Other { to: "script", what: "timer", data: json!(false) }) }
        if let Some((what, name, (area, op, args), then)) = made { self.jobs.start(Todo::Made(what, name, args.clone(), then), cx.run(area, op, args)) }
        self.deleting(cx);
    }
    /// "Delete variable?", with every line that goes along. Nothing can be deleted before they are known.
    fn deleting(&mut self, cx: &mut Cx) {
        let Some((name, id)) = self.ask.clone() else { return };
        let uses = cx.ops.read::<Value>("find", "uses", json!({ "device": VARIABLES, "variable": id }));
        let rows = uses.value.as_ref().map(|v| v["scripts"].as_array().cloned().unwrap_or_default());
        let (mut yes, mut no, mut go) = (false, false, None);
        let open = kit::dialog::show(cx.ctx, &format!("Delete {name}?"), 520.0, |ui| {
            let Some(rows) = &rows else { if let Some(e) = &uses.error { states::note(ui, Icon::Warning, &format!("Nobody could look where it is used: {}", e.message)); } else { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking where it is used..."); }); } return };
            let (own, lines): (Vec<&Value>, Vec<&Value>) = rows.iter().partition(|r| r["how"] == "event");
            let mut list = |ui: &mut Ui, rows: &[&Value]| kit::scroll(ui, "lines that go", |ui| for r in rows {
                let title = r["title"].as_str().unwrap_or("");
                let text = r["text"].as_str().unwrap_or(title);
                if controls::link(ui, text.trim()).on_hover_text(format!("{title}\n\nOpen it")).clicked() { go = Some((*r).clone()) }
                if r["text"].is_string() { controls::hint(ui, title); }
            });
            if lines.is_empty() { ui.label("No line in a script uses it."); } else {
                ui.label(if lines.len() == 1 { "The controller also takes out this line, with what stands inside it:".to_string() } else { format!("The controller also takes out these {} lines, with what stands inside them:", lines.len()) });
                list(ui, &lines);
            }
            if !own.is_empty() { ui.add_space(4.0); states::note(ui, Icon::Warning, "Its own script, which runs when it changes, is lost too."); }
            ui.add_space(4.0);
            controls::hint(ui, "This cannot be undone.");
        }, |ui| {
            yes = controls::button_with(ui, Icon::Delete, "Delete", controls::Tone::Danger, !uses.busy || rows.is_some(), "Still looking where it is used").clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if let Some(r) = go { cx.publish(Msg::OpenScript { event: EventRef { device: r["device"].as_i64().unwrap_or(0), event: r["event"].as_i64().unwrap_or(0), variable: None, title: r["title"].as_str().unwrap_or("").into() }, step: r["step"].as_i64() }); no = true }
        if yes || no || !open { self.ask = None }
        if yes { self.jobs.start(Todo::Gone(name), cx.run("agents", "variable_remove", json!({ "variable_id": id }))) }
    }
    /// Say what was just made. Right after its step went into the undo list.
    fn say(&mut self, text: String, go: Option<&'static str>, cx: &Cx) {
        let title = cx.undo.next_undo().unwrap_or("").to_string();
        self.news = Some(News { text, title, go, until: cx.ctx.input(|i| i.time) + 20.0 });
    }
    /// The line at the foot of the tree, in a place of its own.
    fn news(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(n) = &self.news else { return };
        let (mut go, mut undo, mut close) = (None, false, false);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((n.until - ui.input(|i| i.time)).max(0.05)));
        kit::toast::keep_clear(ui.ctx(), ui.max_rect());
        ui.painter().rect_filled(ui.max_rect(), 0.0, kit::colors().raised);
        ui.painter().hline(ui.max_rect().x_range(), ui.max_rect().top(), egui::Stroke::new(1.0, kit::colors().line));
        controls::padded(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                Icon::Ok.show(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = controls::icon_button(ui, Icon::Close, "Close message").clicked();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(&n.text).truncate()));
                });
            });
            ui.horizontal(|ui| {
                ui.add_space(kit::sizes().icon + 2.0);
                ui.spacing_mut().item_spacing.x = 16.0;
                if cx.undo.next_undo() == Some(&n.title) && controls::link(ui, "Undo").clicked() { undo = true }
                if let Some(t) = n.go && controls::link(ui, t).clicked() { go = Some(t) }
            });
        });
        if undo { cx.undo.undo(cx.ops) }
        if go == Some(SCRIPT) && let Some(event) = self.made_event.take() { cx.publish(Msg::OpenScript { event, step: None }) }
        if go == Some(AGENT) && let Some(id) = self.made_agent.take() { cx.publish(Msg::OpenItem { area: "agents", id }) }
        if undo || close || go.is_some() { self.news = None }
    }
    /// A new timer is meant by the next "Start Timer", also where another one was picked before.
    fn made_one(&mut self, pick: &str, id: Value) {
        self.last.insert(pick.into(), id);
        if let Some(a) = self.agent(if pick == "timer" { "timer" } else { "macros" }) { self.values.retain(|k, _| k.0.device != a) }
    }
}

impl Area for Actions {
    fn key(&self) -> &'static str { "actions" }
    fn name(&self) -> &'static str { "Device Actions" }
    fn icon(&self) -> Icon { Icon::Command }
    fn place(&self) -> Place { Place::Beside("script") }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        // Every version of every script is kept, whoever changes it.
        cx.ops.read::<Value>("find", "history_note", json!({}));
        self.finish(cx);
        if let Some(e) = &self.edit {
            let t = e.title.clone();
            let mut stop = false;
            controls::toolbar(ui, |ui| { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                stop = controls::button(ui, Icon::Close, "Stop changing").on_hover_text("The line stays as it is").clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| { Icon::Edit.show(ui); ui.add(egui::Label::new(format!("Changing a line of: {t}")).truncate()); });
            }); });
            if stop { self.edit = None }
        }
        controls::pane_title(ui, "Device Actions", |ui| self.funnel(ui, cx));
        if !self.read(ui, cx) { return }
        self.follow(cx);
        let mut enter = None;
        // What is in the room of the event that is open comes before the same thing elsewhere.
        let near = cx.shared.event.as_ref().and_then(|e| self.rows.room.get(&e.device).copied());
        let Rows { nodes, target, rooms, room, .. } = &mut self.rows;
        // Device, room, agent, variable.
        let rank = |n: &Node| target.get(&n.id).map(|t| if t.variable.is_some() { 3 } else if rooms.contains(&n.id) { 1 } else if n.depth == 0 { 2 } else { 0 });
        let rank = |n: &Node| rank(n).map(|r| r * 2 + usize::from(near.is_none() || target.get(&n.id).and_then(|t| room.get(&t.device)) != near.as_ref()));
        controls::toolbar(ui, |ui| enter = self.find.show(ui, &mut self.tree, nodes, "Find a device, room or variable", rank));
        if let Some(id) = enter && self.tree.one() != Some(id) { self.tree.select(id); if self.edit.is_none() { self.list.selected.clear(); self.list.filter.clear() } }
        if self.find.tab && self.tree.one().is_some() { self.to_find = true }
        // The search leaves nothing: then what was picked before it is not offered under it either.
        let nothing = self.edit.is_none() && !self.tree.filter.trim().is_empty() && (self.find.count() == 0 || self.tree.one().is_some_and(|i| self.found.lacks(&self.rows.nodes, i)));
        let (top, bottom) = shared::with_low(ui, "actions.low", self.tree.one().is_some() && !nothing, 200.0);
        // They take room from the tree when they come: the picked row must not end up behind them.
        let under = (bottom.is_some(), self.news.is_some());
        if (under.0 && !self.under.0 || under.1 && !self.under.1) && let Some(r) = self.tree.one() { self.tree.select(r) }
        self.under = under;
        if let Some(row) = self.scroll.take() { self.tree.rows.offset = row as f32 * kit::sizes().row }
        // What was just made is said under the tree: the rows make room for it and nothing is covered.
        let (top, foot) = if self.news.is_some() { let (a, b) = top.split_top_bottom_at_y((top.bottom() - NEWS).max(top.top() + 80.0)); (a, Some(b)) } else { (top, None) };
        pane(ui, top, |ui| self.top(ui, cx));
        if let Some(f) = foot { pane(ui, f, |ui| self.news(ui, cx)) }
        // The pane under the tree comes with the first selection.
        if bottom.is_none() && !nothing && self.tree.one().is_some() { ui.ctx().request_repaint() }
        if let Some(b) = bottom { pane(ui, b, |ui| self.bottom(ui, cx)) }
    }

    fn commands(&self, cx: &Cx) -> Vec<Command> {
        let off = self.entry().map_or(Some("Pick an action at the right first".to_string()), |e| self.off(e, cx));
        // Collapse Rooms and the other two belong to the tree that has the keyboard: they are in its menu, with their keys.
        vec![
            { let mut c = Command::new("actions.add", if self.edit.is_some() { "Save Line" } else { "Add to Script" }, Icon::Add).menu("Edit").key(Modifiers::COMMAND, Key::Enter); c.off = off; c },
            Command::new("actions.variable", "Add Variable...", Icon::Variable).menu("Edit"),
            Command::new("actions.timer", "Add Timer...", Icon::Timer).menu("Edit"),
            Command::new("actions.macro", "Add Macro...", Icon::Macro).menu("Edit"),
            Command::new("actions.push", "Add Push Notification...", Icon::Notification),
            Command::new("actions.email", "Add Email...", Icon::Email),
            Command::new("actions.announcement", "Add Announcement...", Icon::Announcement),
            Command::new("actions.rooms", "Collapse Rooms", Icon::Collapse).menu("View"),
            Command::new("actions.devices", "Collapse Devices", Icon::Collapse).menu("View"),
            Command::new("actions.all", "Expand All", Icon::Expand).menu("View"),
        ]
    }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        if !matches!(id, "actions.rooms" | "actions.devices" | "actions.all") && shared::look_only(cx.ops) { return kit::toast::info(cx.ctx, shared::LOOK) }
        match id {
            "actions.push" => self.make = Some(Make::new(What::Push)),
            "actions.email" => self.make = Some(Make::new(What::Email)),
            "actions.announcement" => self.make = Some(Make::announcement(cx.shared.event.as_ref().and_then(|e| self.rows.room.get(&e.device).copied()))),
            "actions.add" => self.add(cx),
            "actions.variable" => self.make = Some(Make::new(What::Variable)),
            "actions.timer" => { self.make = Some(Make::new(What::Timer)); self.from_left = false },
            "actions.macro" => self.make = Some(Make::new(What::Macro { add_agent: false })),
            "actions.rooms" | "actions.devices" | "actions.all" => match id { "actions.rooms" => Fold::Rooms, "actions.devices" => Fold::Devices, _ => Fold::All }.go(self.found.open(&mut self.tree), &self.rows.nodes, &self.rows.rooms, &self.rows.devices),
            _ => {}
        }
    }
    fn events(&self) -> &'static [&'static str] { &["OnVariableChanged", "status"] }
    fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) {
        if e.name == "status" { if e.data["state"] != "connected" { self.live.clear() } return }
        let int = |ks: &[&str]| ks.iter().find_map(|k| e.data[*k].as_i64().or_else(|| e.data[*k].as_str()?.parse().ok()));
        let (Some(d), Some(v), Some(x)) = (int(&["device_id", "iddevice", "device"]), int(&["variable_id", "idvariable", "variable"]), e.data.get("value")) else { return };
        if self.live.len() > 5000 { self.live.clear() }
        self.live.insert((d, v), x.as_str().map_or_else(|| x.to_string(), str::to_string));
        self.fresh.push((d, v));
        cx.ctx.request_repaint();
    }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::EditStep { .. } | Msg::Other { to: "actions", .. }) }
    fn receive(&mut self, m: Msg, _: &mut Cx) {
        if let Msg::Other { what: "timer", data, .. } = &m { (self.make, self.from_left) = if data.is_object() { (Some(Make::timer(data)), false) } else { (Some(Make::new(What::Timer)), true) }; return }
        // The script waits for a condition (And, Or): show those.
        if let Msg::Other { what: "tab", data, .. } = &m { if data == "conditions" && self.tab != Tab::Conditions { self.tab = Tab::Conditions; self.list.selected.clear() } return }
        let Msg::EditStep { event, step, action: a } = m else { return };
        let row = match a.variable { Some(v) => crate::data::var_row(a.device, v), None => a.device };
        // Delay, Break, Stop and Else have a place of their own.
        self.tree.filter.clear();
        self.tree.select(if a.key.starts_with("flow.") { shared::CONTROL } else { row });
        self.tab = if a.looped { Tab::Loops } else { tab_of(&Act { key: a.key.clone(), kind: if matches!(a.kind, StepKind::If | StepKind::While) { "conditional" } else { "command" }.into(), ..Default::default() }) };
        let t = self.target().unwrap_or(Target { device: a.device, variable: a.variable });
        if a.values.is_object() { self.values.insert((t, a.key.clone()), a.values); }
        self.list.filter.clear();
        self.list.selected.clear();
        self.want = Some(a.key);
        self.acts = None;
        self.edit = Some(Editing { title: event.title.clone(), event, step });
    }
}
