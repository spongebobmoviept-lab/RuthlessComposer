//! Find drivers: this computer, the project and the online database in one list.
use crate::Want;
use crate::data::{self, By, Entry, Held, Library, Online, Project, Row, Used};
use area::{Cx, json};
use egui::Ui;
use kit::controls::Tone;
use kit::pickers::{Item, pick};
use kit::{Column, Icon, Table, colors, controls, menu, states, tree};
use std::collections::{BTreeMap, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

const PAGE: usize = 100;
const COLS: &[Column] = &[Column::new("name", "Name", 230.0).grow(), Column::new("maker", "Manufacturer", 115.0), Column::new("model", "Model", 115.0), Column::new("kind", "Device Type", 125.0), Column::new("version", "Version", 112.0).right(), Column::new("place", "Where", 190.0), Column::new("changed", "Modified", 100.0)];

/// Where drivers are looked for.
#[derive(Clone, Copy, PartialEq, Default, Hash)]
enum From { #[default] All, Here, Project, Online, Mine }
/// The order of the list, in Composer's words.
#[derive(Clone, Copy, PartialEq, Default, Hash, Debug)]
enum Order { #[default] Relevance, Name, Model, New, Old }
/// Which of two comes first. The day is empty when nobody knows it: those come last both ways.
fn order(o: Order, a: (i32, &Row), b: (i32, &Row)) -> std::cmp::Ordering {
    let name = || kit::table::natural(a.1.name(), b.1.name());
    let (x, y) = (data::day(&a.1.e.modified), data::day(&b.1.e.modified));
    match o {
        Order::Relevance => b.0.cmp(&a.0).then_with(name),
        Order::Name => name(),
        Order::Model => a.1.e.model.is_empty().cmp(&b.1.e.model.is_empty()).then_with(|| kit::table::natural(&a.1.e.model, &b.1.e.model)).then_with(name),
        Order::New => x.is_none().cmp(&y.is_none()).then_with(|| y.cmp(&x)).then_with(name),
        Order::Old => x.is_none().cmp(&y.is_none()).then_with(|| x.cmp(&y)).then_with(name),
    }
}

pub struct Find {
    pub text: String,
    /// The words the database was asked for, and when typing stopped.
    asked: String, typed: f64,
    from: From, order: Order, certified: bool, agents: bool, /// The second row of filters is open.
    more: bool,
    /// The word looked for in place of the typed one, which no driver has.
    instead: Option<&'static str>,
    kind: Option<i64>, maker: Option<i64>, category: Option<i64>, control: Option<i64>,
    pages: usize,
    pub table: Table,
    pub rows: Vec<Row>,
    /// My Drivers, as it is now.
    pub mine: Vec<String>,
    key: u64,
    facets: [Vec<(Item, String)>; 4],
    total: usize, busy: bool, trouble: String,
}
impl Default for Find {
    fn default() -> Self { Find { text: String::new(), asked: String::new(), typed: 0.0, from: From::All, order: Order::Relevance, certified: false, agents: false, more: false, instead: None, kind: None, maker: None, category: None, control: None, pages: 1, table: Table::default(), rows: vec![], mine: vec![], key: 0, facets: Default::default(), total: 0, busy: false, trouble: String::new() } }
}

impl Find {
    /// Start over with these words.
    pub fn looking(text: String) -> Find { Find { text, ..Find::default() } }
    pub fn row(&self, id: i64) -> Option<&Row> { self.rows.iter().find(|r| r.id == id) }
    fn wire(&self, facet: usize, v: Option<i64>) -> Option<&str> { let v = v?; self.facets[facet].iter().find(|(i, _)| i.id == v).map(|(_, s)| s.as_str()).filter(|s| !s.is_empty()) }
    fn filtered(&self) -> bool { !self.text.is_empty() || self.kind.is_some() || self.maker.is_some() || self.category.is_some() || self.control.is_some() || self.from != From::All || self.certified || self.agents }
    fn has_filters(&self) -> bool { self.kind.is_some() || self.maker.is_some() || self.category.is_some() || self.control.is_some() || self.certified || self.agents }
    /// The online database is one of the places.
    fn online(&self) -> bool { matches!(self.from, From::All | From::Online) }
    fn clear(&mut self) { let t = std::mem::take(&mut self.table); *self = Find { table: t, more: self.more, order: self.order, ..Find::default() } }

    /// Ask the database, page by page. It is asked only when there is something to look for.
    fn net(&mut self, cx: &Cx) -> Vec<Arc<Online>> {
        (self.busy, self.trouble) = (false, String::new());
        let (maker, kind) = (self.wire(1, self.maker).map(str::to_string), self.wire(0, self.kind).map(str::to_string));
        let agents = self.agents;
        let asked = self.instead.unwrap_or(self.asked.trim()).to_string();
        // Only the database knows which drivers are certified, so that switch alone is something to ask for.
        if !self.online() || asked.is_empty() && maker.is_none() && kind.is_none() && !agents && !self.certified { self.total = 0; return vec![] }
        let mut out = Vec::new();
        for p in 0..self.pages {
            let mut a = json!({ "q": asked, "from": p * PAGE, "size": PAGE });
            if let Some(m) = &maker { a["manufacturer"] = json!(m) }
            if let Some(k) = &kind { a["proxy"] = json!(k) }
            if self.certified { a["certified"] = json!(true) }
            if agents { a["agents"] = json!(true) }
            let r = cx.ops.read::<Online>("drivers", "online_search", a);
            self.busy |= r.busy;
            if let Some(e) = &r.error && !r.busy { self.trouble = e.message.clone() }
            if let Some(v) = r.value { self.total = v.total; let last = v.results.len() < PAGE; out.push(v); if last { break } } else { break }
        }
        out
    }

    fn build(&mut self, lib: Option<&Arc<Library>>, project: Option<&Arc<Project>>, net: &[Arc<Online>]) {
        let mut h = DefaultHasher::new();
        (lib.map(|a| Arc::as_ptr(a) as usize), project.map(|a| Arc::as_ptr(a) as usize), net.iter().map(|a| Arc::as_ptr(a) as usize).collect::<Vec<_>>(), &self.text, self.instead, (self.from, self.order), (self.certified, self.agents), (self.kind, self.maker, self.category, self.control), &self.mine).hash(&mut h);
        let key = h.finish();
        if key == self.key { return }
        self.key = key;
        let all: Vec<&Entry> = net.iter().flat_map(|o| &o.results).collect();
        let rows = data::mark(data::merge(lib.map(|a| &**a), project.map(|a| &**a), &all), &self.mine);
        // Lists for the filters: what there is, with how many.
        let (mut kinds, mut makers, mut cats, mut ctl): (BTreeMap<String, usize>, BTreeMap<String, usize>, BTreeMap<String, usize>, BTreeMap<String, usize>) = Default::default();
        for r in &rows { for p in &r.e.proxies { *kinds.entry(p.clone()).or_default() += 1 } for c in &r.e.categories { *cats.entry(c.clone()).or_default() += 1 } if !r.e.manufacturer.is_empty() { *makers.entry(r.e.manufacturer.clone()).or_default() += 1 } let m = data::method(&r.e); if !m.is_empty() { *ctl.entry(m).or_default() += 1 } }
        // One line for each name on screen: several code names can mean the same thing ("avswitch", "avswitch_232_altinex").
        // The code name that is used most stands for the line, for the database.
        let list = |m: BTreeMap<String, usize>, all: &str, name: &dyn Fn(&str) -> String| {
            let mut by: BTreeMap<String, (usize, usize, String)> = BTreeMap::new();
            for (k, n) in m { let e = by.entry(name(&k)).or_default(); e.0 += n; if n > e.1 { (e.1, e.2) = (n, k) } }
            let mut v: Vec<(Item, String)> = by.into_iter().map(|(label, (n, _, k))| (Item::new(tree::key(&label), label, n.to_string(), Icon::None), k)).collect();
            v.sort_by(|a, b| a.0.label.to_lowercase().cmp(&b.0.label.to_lowercase()));
            v.insert(0, (Item::new(0, all, "", Icon::None), String::new()));
            v
        };
        self.facets = [list(kinds, "All", &data::kind_name), list(makers, "All", &|s| s.into()), list(cats, "All", &|s| s.into()), list(ctl, "All", &|s| s.into())];
        let want = |f: usize, v: Option<i64>| self.wire(f, v).map(str::to_string);
        let (kind, maker, cat, control) = (want(0, self.kind), want(1, self.maker), want(2, self.category), want(3, self.control));
        let low = self.instead.map_or(self.text.to_lowercase(), str::to_string);
        let words: Vec<&str> = low.split_whitespace().collect();
        let mut hits: Vec<(i32, Row)> = rows.into_iter().filter_map(|r| {
            if self.certified && !r.e.certified || self.agents && !r.e.agent { return None }
            if match self.from { From::All => false, From::Here => r.here.is_none(), From::Project => r.used.is_none(), From::Online => r.online.is_none(), From::Mine => !r.pinned } { return None }
            if kind.as_ref().is_some_and(|k| !r.e.proxies.iter().any(|p| p == k || data::kind_name(p) == data::kind_name(k))) || maker.as_ref().is_some_and(|m| !m.eq_ignore_ascii_case(&r.e.manufacturer)) || cat.as_ref().is_some_and(|c| !r.e.categories.contains(c)) || control.as_ref().is_some_and(|c| *c != data::method(&r.e)) { return None }
            // The database looks at more than we show, so its hits always count.
            let s = data::score(&r, &words).max(r.online.is_some() as i32);
            (s > 0).then_some((s, r))
        }).collect();
        let by = self.order;
        hits.sort_by(|a, b| order(by, (a.0, &a.1), (b.0, &b.1)));
        self.rows = hits.into_iter().map(|(_, r)| r).collect();
    }

    /// The filters that are on, as they are read.
    fn filters(&self) -> Vec<String> {
        let mut v: Vec<String> = [(2, "Category", self.category), (1, "Manufacturer", self.maker), (0, "Device Type", self.kind), (3, "Control Method", self.control)].into_iter()
            .filter_map(|(f, name, now)| Some(format!("{name} {}", self.facets[f].iter().find(|(i, _)| Some(i.id) == now)?.0.label))).collect();
        if self.certified { v.push("Certified".into()) }
        if self.agents { v.push("Agents".into()) }
        v
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, lib: Option<&Arc<Library>>, project: Option<&Arc<Project>>, held: Option<&Held>) -> Option<Want> {
        let mut want = None;
        // Bars touch each other, also when one of them has ids of its own.
        let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
        // Its own ids: with those of the find box of the other tab the cursor would not come here.
        ui.push_id("find a driver", |ui| controls::toolbar(ui, |ui| {
            let r = controls::start_here(controls::search(ui, &mut self.text, "Name, model, manufacturer or device type", (ui.available_width() - 178.0).max(140.0)));
            let now = ui.input(|i| i.time);
            if r.changed() { self.typed = now; self.pages = 1; self.instead = None }
            if self.asked != self.text {
                // Ask when typing stops, or at once with Enter.
                if now - self.typed > 0.4 || r.lost_focus() || self.text.is_empty() { self.asked = self.text.clone() } else { ui.ctx().request_repaint_after(std::time::Duration::from_millis(120)) }
            }
            controls::hint(ui, "Sort");
            // A click on the head of a column sorts by that one; the list here takes over again.
            if controls::choice(ui, "Sort", &mut self.order, &[(Order::Relevance, "Relevance"), (Order::Name, "Name"), (Order::Model, "Model"), (Order::New, "New to Old"), (Order::Old, "Old to New")], 124.0) { self.table.sort = None }
        }));
        let facet = |s: &mut Self, ui: &mut Ui, f: usize, name: &str, w: f32| {
            let items: Vec<Item> = s.facets[f].iter().map(|(i, _)| i.clone()).collect();
            let v = match f { 0 => &mut s.kind, 1 => &mut s.maker, 2 => &mut s.category, _ => &mut s.control };
            if pick(ui, name, v, &items, name, w) { if *v == Some(0) { *v = None } s.pages = 1 }
        };
        // A narrow list has room for two of them in the first row with their names readable.
        let narrow = ui.available_width() < 640.0;
        ui.push_id("filters", |ui| controls::toolbar(ui, |ui| {
            let w = if narrow { (ui.available_width() - 190.0) / 2.0 } else { (ui.available_width() - 210.0) / 3.0 }.clamp(68.0, 190.0);
            if controls::choice(ui, "Where from", &mut self.from, &[(From::All, "All drivers"), (From::Here, "On this computer"), (From::Project, "In this project"), (From::Online, "Online"), (From::Mine, "My Drivers")], w - 8.0) { self.pages = 1 }
            facet(self, ui, 2, "Category", w);
            if !narrow { facet(self, ui, 1, "Manufacturer", w) }
            // The filters that are used less stand in a row of their own, and the button says when one of them is on.
            let n = [self.kind.is_some(), self.control.is_some(), self.certified, self.agents, narrow && self.maker.is_some()].into_iter().filter(|b| *b).count();
            if controls::button(ui, if self.more { Icon::Collapse } else { Icon::Expand }, &if n > 0 { format!("More filters ({n})") } else { "More filters".into() }).clicked() { self.more = !self.more }
            let clear = if narrow { self.filtered() && controls::icon_button(ui, Icon::Close, "Clear the filters").clicked() } else { controls::button_with(ui, Icon::None, "Clear", Tone::Quiet, self.filtered(), "No filter is on").clicked() };
            if clear { self.clear() }
        }));
        if self.more {
            let switches = |s: &mut Self, ui: &mut Ui| {
                if controls::switch(ui, &mut s.certified, "Certified").on_hover_text("Only drivers the online database lists as certified by Control4.").changed() { s.pages = 1 }
                if controls::switch(ui, &mut s.agents, "Agents").on_hover_text("Only agents.").changed() { s.pages = 1 }
            };
            ui.push_id("more filters", |ui| controls::toolbar(ui, |ui| {
                let w = if narrow { (ui.available_width() - 16.0) / 3.0 } else { (ui.available_width() - 230.0) / 2.0 }.clamp(68.0, 190.0);
                if narrow { facet(self, ui, 1, "Manufacturer", w) }
                facet(self, ui, 0, "Device Type", w);
                facet(self, ui, 3, "Control Method", w);
                if !narrow { switches(self, ui) }
            }));
            if narrow { ui.push_id("switches", |ui| controls::toolbar(ui, |ui| switches(self, ui))); }
        }
        ui.spacing_mut().item_spacing.y = gap;
        self.mine = data::mine(cx);
        let net = self.net(cx);
        self.build(lib, project, &net);
        // Nothing at all has that name: a word people say for it may be the one the drivers use.
        if self.rows.is_empty() && !self.busy && self.instead.is_none() && self.asked == self.text && lib.is_some() && !self.has_filters() && let Some(w) = trade(&self.text) { self.instead = Some(w); ui.ctx().request_repaint() }

        let bar = kit::sizes().bar;
        let all = ui.available_rect_before_wrap();
        // Without the online database the list is still right for this computer: one quiet line, as on the other tab.
        let trouble = !self.trouble.is_empty() && !self.rows.is_empty();
        let (list, foot) = all.split_top_bottom_at_y(all.bottom() - bar * (1 + trouble as usize) as f32);
        if self.rows.is_empty() && !self.busy && lib.is_some() { kit::pane(ui, list, |ui| want = self.nothing(ui, cx)) }
        let rows = &self.rows;
        if !rows.is_empty() || self.busy || lib.is_none() { kit::pane(ui, list, |ui| {
            // A narrow window keeps the name readable and drops what the pane at the right shows too.
            let wide = ui.available_width();
            // With room for it the day a driver was changed is a column too: a click on its head puts the newest first.
            let show: &[usize] = if wide < 520.0 { &[0, 5] } else if wide < 680.0 { &[0, 4, 5] } else if wide < 890.0 { &[0, 1, 4, 5] } else if wide < 990.0 { &[0, 1, 2, 3, 4, 5] } else { &[0, 1, 2, 3, 4, 6, 5] };
            // Sorted by day: the day is there to see, also where it is narrow.
            let show: &[usize] = if !matches!(self.order, Order::New | Order::Old) || wide >= 990.0 { show } else if wide < 520.0 { &[0, 6] } else if wide < 680.0 { &[0, 6, 5] } else { &[0, 1, 4, 6, 5] };
            let cols: Vec<Column> = show.iter().map(|&i| COLS[i]).collect();
            let out = self.table.view(&cols, rows.len(), |r| rows[r].id).drag("driver")
                .icon(|r| (data::icon_of(&rows[r].e), None))
                .number(|r, c| if show[c] == 6 { data::day(&rows[r].e.modified) } else { None })
                .tone(|r| (rows[r].place() == "No file yet").then(|| colors().muted))
                .text(|r, c| { let d = &rows[r]; match show[c] { 0 => d.title().into(), 1 => d.e.manufacturer.as_str().into(), 2 => d.e.model.as_str().into(), 3 => d.kinds.as_str().into(), 4 => d.version().into(), 5 => d.place().into(), _ => kit::when::written(&d.e.modified).into() } })
                .empty("Looking...").show(ui);
            // What is dragged from here carries its file names, for the project tree.
            if let Some(h) = kit::drag::held(ui.ctx()) && h.kind == "driver" && h.data.is_none() {
                let files: Vec<(String, String)> = h.ids.iter().filter_map(|i| rows.iter().find(|r| r.id == *i)).map(|r| (r.e.file.clone(), r.name().to_string())).collect();
                kit::drag::lift(ui.ctx(), (*h).clone().with(files));
            }
            if let Some(r) = out.activated.and_then(|id| rows.iter().find(|r| r.id == id)) { want = Some(if r.can_add() || r.used.is_none() { add(r) } else { Want::Info }) }
            let marked = &self.table.selected;
            out.menu(|ui, id| if marked.len() > 1 && marked.contains(&id) {
                // Several are selected: the menu is for all of them, and says how many.
                let l: Vec<(String, String)> = rows.iter().filter(|r| marked.contains(&r.id) && r.can_add()).map(|r| (r.e.file.clone(), r.name().to_string())).collect();
                if menu::item_with(ui, Icon::Add, &if l.is_empty() { "Add to a room...".to_string() } else { format!("Add {} to a room...", l.len()) }, "", None, if l.is_empty() { "These are agents. Add them one at a time" } else { "" }).clicked() { want = Some(Want::AddMany(l)) }
            } else if let Some(r) = rows.iter().find(|r| r.id == id) { if let Some(w) = row_menu(ui, r, &Around { held, used: used_of(project.map(|p| &**p), &r.e.file), manage: false, beside: &[] }) { want = Some(w) } });
        }) }
        let n = self.rows.len();
        kit::pane(ui, foot, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if trouble { ui.push_id("trouble", |ui| controls::toolbar(ui, |ui| {
                Icon::Offline.show_with(ui, kit::sizes().icon, colors().muted);
                controls::hint(ui, if crate::manage::no_internet(&self.trouble) { "Only this computer and the project were searched: no internet." } else { "Only this computer and the project were searched. The online database could not be asked." }).on_hover_text(&self.trouble);
                if controls::link(ui, "Try again").clicked() { cx.ops.refresh("drivers/online_search") }
            })); }
            controls::toolbar(ui, |ui| {
            if self.busy { states::busy(ui) }
            controls::hint(ui, &if self.total > 0 { format!("{n} shown, {} online", self.total) } else { data::count(n, "driver", "drivers") });
            if let Some(w) = self.instead && n > 0 { controls::hint(ui, &format!("Nothing is called \"{}\". Showing drivers for \"{w}\".", self.text.trim())); }
            if self.total > self.pages * PAGE && controls::button(ui, Icon::Down, "Show more").clicked() { self.pages += 1 }
            if self.text.is_empty() && self.online() && self.total == 0 { controls::hint(ui, "Type a word to search the online database too."); }
            });
        });
        want
    }

    /// The list is empty: why, and what to do next.
    fn nothing(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Want> {
        let word = self.text.trim().to_string();
        let named = |place: &str| if word.is_empty() { format!("No driver {place}") } else { format!("No driver for \"{word}\" {place}") };
        const ADD: (Icon, &str) = (Icon::Open, "Add or Update Driver or Agent...");
        let filters = self.filters();
        let clear = |s: &mut Self| { let (text, asked) = (s.text.clone(), s.asked.clone()); s.clear(); (s.text, s.asked) = (text, asked) };
        // A filter leaves nothing over: that is why, also without the online database.
        if !self.trouble.is_empty() && !filters.is_empty() {
            let (title, text) = if self.certified { ("Certified drivers are only known online".to_string(), "The online database could not be asked. Without this filter, the drivers on this computer are shown.") } else { (format!("Nothing fits with these filters: {}", filters.join(", ")), "Only this computer and the project were searched. The online database could not be asked.") };
            match states::offer(ui, Icon::Offline, &title, text, &[(Icon::Close, "Clear the filters"), (Icon::Refresh, "Try again")]) { Some(0) => clear(self), Some(_) => cx.ops.refresh("drivers/online_search"), None => {} }
            return None
        }
        if !self.trouble.is_empty() {
            return match states::offer(ui, Icon::Offline, &named("on this computer"), "The online database could not be asked. If you have the driver file, add it.", &[(Icon::Refresh, "Try again"), ADD])? { 0 => { cx.ops.refresh("drivers/online_search"); None } _ => Some(Want::Run("drivers.import")) }
        }
        if self.from == From::Online && word.is_empty() && filters.is_empty() { states::empty(ui, Icon::Search, "Type a word", "The online database is searched for a name, a model or a manufacturer."); return None }
        // Only the database knows which drivers are certified.
        let online = !self.online();
        if !filters.is_empty() && !(online && self.certified) {
            if states::offer(ui, Icon::Search, &format!("Nothing fits with these filters: {}", filters.join(", ")), "", &[(Icon::Close, "Clear the filters")]).is_some() { clear(self) }
            return None
        }
        if online {
            let (title, text) = match self.from {
                From::Mine if word.is_empty() => ("No drivers here yet".to_string(), "Select a driver, then More, Add to My Drivers. The ones you use often are found here."),
                From::Mine => (named("in My Drivers"), ""), From::Project => (named("in this project"), ""), _ => (named("on this computer"), ""),
            };
            if self.certified { if states::offer(ui, Icon::Search, &title, "Only the online database knows which drivers are certified.", &[(Icon::Search, "Search online too")]).is_some() { self.from = From::All } return None }
            if states::offer(ui, Icon::Search, &title, text, &[(Icon::Search, "Search online too")]).is_some() { self.from = From::All }
            return None
        }
        match states::offer(ui, Icon::Search, &named(if self.from == From::Online { "online" } else { "on this computer or online" }), "Try the manufacturer, the model number or the kind of device.", &[ADD, (Icon::Network, "Discovered Devices")])? { 0 => Some(Want::Run("drivers.import")), _ => Some(Want::Run("drivers.discovered")) }
    }
}

/// Words people say for a thing whose drivers use another one. Whole words, one direction, and only tried when nothing
/// has the word itself.
pub fn trade(text: &str) -> Option<&'static str> {
    let low = text.trim().to_lowercase();
    let low = low.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(match low.as_str() { "shades" | "shade" | "drapes" => "blind", "tstat" | "stat" => "thermostat", "avr" => "receiver", "stb" | "set-top box" | "cable box" => "cable", "cctv" => "camera", _ => return None })
}

/// A device goes to a room, an agent into the project.
pub fn add(r: &Row) -> Want { if r.can_add() { Want::Add(r.e.file.clone(), r.name().into()) } else { Want::AddAgent(r.e.file.clone(), r.name().into()) } }
/// The words of the button that adds it, and why it cannot be pressed.
pub fn add_words(r: &Row) -> (&'static str, &'static str) { if r.can_add() { ("Add to a room...", "") } else { ("Add to the project", if r.used.is_some() { "This agent is in the project already" } else { "" }) } }

/// The devices and agents of the project that use this file.
pub fn used_of<'a>(p: Option<&'a Project>, file: &str) -> Option<&'a Used> { p?.drivers.iter().find(|u| u.file.eq_ignore_ascii_case(file)) }

/// What the menu of a driver needs to know besides the driver.
pub struct Around<'a> {
    pub held: Option<&'a Held>, pub used: Option<&'a Used>,
    /// On the list of the project: the driver of a device can be replaced from there.
    pub manage: bool,
    /// These stand as buttons beside the menu.
    pub beside: &'a [&'a str],
}

/// The one menu of a driver: right-click in both lists, and "More" in the pane at the right.
pub fn row_menu(ui: &mut Ui, r: &Row, a: &Around) -> Option<Want> {
    let mut w = None;
    let e = &r.e;
    let mut line = |ui: &mut Ui, icon, text: &str, why: &str, tip: &str, f: &dyn Fn() -> Want| if !a.beside.contains(&text) {
        let l = menu::item_with(ui, icon, text, "", None, why);
        if l.clicked() { w = Some(f()) }
        if why.is_empty() && !tip.is_empty() { l.on_hover_text(tip); }
    };
    let head = |ui: &mut Ui, text: &str| { menu::separator(ui); ui.horizontal(|ui| { ui.add_space(8.0); controls::hint(ui, text); }); };
    const LOCAL: &str = "The controller is not changed.";
    let here = if r.here.is_some() { "" } else { "Download it to this computer first" };
    let (text, why) = add_words(r);
    line(ui, Icon::Add, text, why, "", &|| add(r));
    line(ui, if r.pinned { Icon::Close } else { Icon::Pin }, if r.pinned { "Remove from My Drivers" } else { "Add to My Drivers" }, "", "", &|| Want::Pin(e.file.clone(), !r.pinned));
    head(ui, "On the controller");
    if r.used.is_some() { line(ui, Icon::Upload, "Update Driver...", r.built_in(), "", &|| Want::Update(e.file.clone())) }
    else { line(ui, Icon::Upload, "Put on the controller...", if r.online.is_some() { "" } else { here }, "", &|| Want::Install { file: e.file.clone(), sha: None }) }
    // Only a file that no device uses and that is not part of the controller's own software can go.
    let off = match a.held.map(|h| h.of(&e.file)) { None => "The files on the controller are not read yet", Some(None) => "The controller does not have this file", Some(Some(f)) => f.why_not.as_str() };
    line(ui, Icon::Delete, "Remove from the Controller...", off, "", &|| Want::TakeOff(vec![e.file.clone()]));
    if a.manage && let Some(u) = a.used {
        // The swap itself is System Design's: it moves programming, connections and scenes to the new device.
        let devices: Vec<&By> = u.used_by.iter().filter(|b| b.kind != "agent").collect();
        match devices.as_slice() {
            [] => line(ui, Icon::Sync, "Replace a device's driver...", if u.agent { "An agent has no other driver" } else { "No device uses it" }, "", &|| Want::Info),
            [b] => line(ui, Icon::Sync, &format!("Replace the driver of {}...", b.name), "", "", &|| Want::Replace(b.id)),
            many => { let mut hit = None; menu::sub(ui, "Replace the driver of", |ui| for b in many.iter().take(40) { if menu::item(ui, Icon::Sync, &if b.room.is_empty() { format!("{}...", b.name) } else { format!("{}, {}...", b.name, b.room) }, "").clicked() { hit = Some(b.id) } }); if hit.is_some() { return hit.map(Want::Replace) } }
        }
    }
    head(ui, "On this computer");
    line(ui, Icon::Download, "Download the newest to this computer", "", LOCAL, &|| Want::Download(e.file.clone()));
    let there = r.used.is_some() || a.held.is_some_and(|h| h.of(&e.file).is_some());
    line(ui, Icon::Backup, "Copy from the controller to this computer", if there { "" } else { "The controller does not have this file" }, LOCAL, &|| Want::SaveHere(vec![e.file.clone()]));
    let have = if r.here.is_some() || there { "" } else { "Download it to this computer first" };
    line(ui, Icon::Edit, "Edit Driver", have, "Opens it in the Workshop. It stays the same driver, and the next build gets the next version.", &|| Want::Edit(e.file.clone()));
    line(ui, Icon::Copy, "Export Driver...", have, "Copies the driver file to a folder.", &|| Want::CopyOut(e.file.clone(), None));
    line(ui, Icon::Edit, "Copy Existing Driver...", here, "Makes your own copy of it, to edit in the Workshop.", &|| Want::EditCopy(e.file.clone(), None));
    if let Some(u) = a.used.filter(|u| !u.used_by.is_empty()) {
        menu::separator(ui);
        for b in u.used_by.iter().take(12) { line(ui, Icon::Jump, &format!("Show {}", b.name), "", "", &|| Want::Item(b.id, b.kind == "agent")) }
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sorted_by_day_model_and_name() {
        let r = |n: &str, m: &str, d: &str| Row { e: Entry { name: n.into(), model: m.into(), modified: d.into(), ..Default::default() }, ..Default::default() };
        let l = [r("Fan 10", "", "3/6/2018"), r("Fan 9", "B2", ""), r("Lamp", "A1", "2026-09-29T10:00:00Z")];
        let by = |o: Order| { let mut v: Vec<(i32, &Row)> = l.iter().enumerate().map(|(i, r)| (i as i32, r)).collect(); v.sort_by(|a, b| order(o, *a, *b)); v.iter().map(|x| x.1.name().to_string()).collect::<Vec<_>>().join(",") };
        assert_eq!([by(Order::Relevance), by(Order::Name), by(Order::Model), by(Order::New), by(Order::Old)], ["Lamp,Fan 9,Fan 10", "Fan 9,Fan 10,Lamp", "Lamp,Fan 9,Fan 10", "Lamp,Fan 10,Fan 9", "Fan 10,Lamp,Fan 9"]);
    }
    #[test]
    fn trade_words_go_one_way_and_only_as_whole_words() {
        assert_eq!((trade("Shades"), trade(" set-top  box "), trade("AVR"), trade("cctv")), (Some("blind"), Some("cable"), Some("receiver"), Some("camera")));
        // Different things keep their own word: a receiver never leads to satellite boxes.
        for w in ["receiver", "blind", "switch", "relay", "amp", "alarm", "remote", "avrx", "shadesmart", ""] { assert_eq!(trade(w), None, "{w}") }
    }
}
