//! What the two columns of devices (Device Events at the left, Device Actions at the right) do in the same way: the
//! order of the tree, what Enter in the search takes, folding, and what the columns know of each other.
use area::{Value, json};
use egui::{Context, Id, Key, Modifiers, Rect, Ui};
use kit::{Icon, Node, Size, Tree, controls, menu, split};
use std::collections::HashSet;

/// Composer's item for Delay, Break and Stop. The controller has no row for it in its tree.
pub const CONTROL: i64 = 100_000;
pub const CONTROL_NAME: &str = "Programming Control";

/// A row of the outermost level.
pub enum Top<'a, T> { Item(&'a T), Variables, Control }
/// The house first, then every agent from A to Z, with Variables and Programming Control in their places.
/// `of`: the number, the kind, the name of an item and what is in it. The controller keeps the agents inside the project:
/// who draws an item leaves the ones in it out (kind 9), they are here.
pub fn top<'a, T>(l: &'a [T], of: impl Fn(&'a T) -> (i64, i64, &'a str, &'a [T])) -> Vec<Top<'a, T>> {
    let mut agents: Vec<(String, Top<'a, T>)> = vec![("variables".into(), Top::Variables), (CONTROL_NAME.to_lowercase(), Top::Control)];
    let mut out = vec![];
    let mut look: Vec<(&'a T, bool)> = l.iter().map(|x| (x, true)).collect();
    while let Some((x, outer)) = look.pop() {
        let (id, kind, name, kids) = of(x);
        if matches!(id, CONTROL | crate::data::VARIABLES) { continue }
        if kind == 9 { agents.push((name.to_lowercase(), Top::Item(x))); continue }
        if outer { out.insert(0, Top::Item(x)) }
        look.extend(kids.iter().map(|x| (x, false)));
    }
    agents.sort_by(|a, b| a.0.cmp(&b.0));
    out.extend(agents.into_iter().map(|a| a.1));
    out
}

/// An agent is also looked for by the word for many: "timers".
pub fn many(kind: i64, name: &str) -> String { if kind == 9 && !name.ends_with('s') { format!("{name}s") } else { String::new() } }

/// A kind of device in the words of its icon, for the filters.
pub fn kind_name(i: Icon) -> String { if i == Icon::Tv { return "TV".into() } let n = i.key().replace('-', " "); format!("{}{}", n[..1].to_uppercase(), &n[1..]) }

/// The devices of one category of drivers ("Lighting"), as System Design files them.
#[derive(Clone, Debug, PartialEq)]
pub struct Category { pub name: String, pub ids: std::sync::Arc<HashSet<i64>> }
pub fn categories(tree: &area::Value) -> Vec<Category> {
    fn walk(l: &area::Value, out: &mut std::collections::BTreeMap<String, HashSet<i64>>) {
        for b in l.as_array().into_iter().flatten() {
            if let Some(c) = b["category"].as_str().filter(|c| !c.is_empty() && b["kind"] == "device") { out.entry(c.into()).or_default().extend([&b["id"], &b["deviceId"]].into_iter().filter_map(|i| i.as_i64())) }
            walk(&b["children"], out);
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(&tree["tree"], &mut out);
    out.into_iter().map(|(name, ids)| Category { name, ids: ids.into() }).collect()
}
/// The part "Category" of both funnels.
pub fn category_menu(ui: &mut Ui, ops: &area::Ops, now: &mut Option<Category>) {
    let all = ops.read::<area::Value>("system", "tree", area::json!({})).value.map(|t| categories(&t)).unwrap_or_default();
    if all.is_empty() { return }
    menu::sub(ui, "Category", |ui| {
        if menu::item_with(ui, Icon::None, "All Categories", "", Some(now.is_none()), "").clicked() { *now = None }
        for c in all { let on = now.as_ref().is_some_and(|n| n.name == c.name); if menu::item_with(ui, Icon::None, &c.name, "", Some(on), "").clicked() { *now = Some(c) } }
    });
}

/// The search over a tree: Enter takes the row that is meant, Enter again the next one, Shift+Enter goes back.
#[derive(Default)]
pub struct Finder { id: Option<Id>, text: String, made: usize, hits: Vec<i64>, taken: Option<usize>, was: Option<(i64, String)>, /** Tab was pressed in it. */ pub tab: bool }
impl Finder {
    /// `rank`: what is meant before what (0 first); None: a row nobody can mean.
    fn look(&mut self, nodes: &[Node], rank: &impl Fn(&Node) -> Option<usize>) {
        let want = self.text.clone();
        let words: Vec<&str> = want.split_whitespace().collect();
        let mut above: Vec<(usize, String)> = vec![];
        let mut hits = vec![];
        for (i, n) in nodes.iter().enumerate() {
            above.retain(|a| a.0 < n.depth);
            let (label, also) = (n.label.to_lowercase(), n.also.to_lowercase());
            let fits = |w: &str| label.contains(w) || also.contains(w) || above.iter().any(|a| a.1.contains(w));
            let own = words.iter().any(|w| label.contains(w));
            if !words.is_empty() && words.iter().all(|w| fits(w)) && (own || words.iter().any(|w| also.contains(w))) && let Some(r) = rank(n) {
                // "living room tv" is the TV of the living room, not its TV Glow: a name that was typed whole is meant first.
                let whole = label.split_whitespace().all(|l| words.contains(&l));
                hits.push(((label != want, !whole, !own, r, i), n.id))
            }
            above.push((n.depth, label));
        }
        hits.sort_unstable();
        self.hits = hits.into_iter().map(|h| h.1).collect();
        self.taken = None;
    }
    /// The keyboard is in the field.
    pub fn typing(&self, ui: &Ui) -> bool { self.id.is_some_and(|i| ui.memory(|m| m.has_focus(i))) }
    fn next(&self, back: bool) -> Option<usize> {
        let n = self.hits.len();
        if n == 0 { return None }
        Some(match (self.taken, back) { (None, false) => 0, (None, true) => n - 1, (Some(t), false) => (t + 1) % n, (Some(t), true) => (t + n - 1) % n })
    }
    /// The field. Answers the row that Enter took; the keyboard stays in the field.
    pub fn show(&mut self, ui: &mut Ui, tree: &mut Tree, nodes: &mut [Node], hint: &str, rank: impl Fn(&Node) -> Option<usize>) -> Option<i64> {
        let has = self.id.is_some_and(|i| ui.memory(|m| m.has_focus(i)));
        let (mut back, mut on) = (false, false);
        if has { ui.input_mut(|i| { back = i.consume_key(Modifiers::SHIFT, Key::Enter); on = i.consume_key(Modifiers::NONE, Key::Enter); }) }
        self.tab = has && ui.input(|i| i.key_pressed(Key::Tab) && !i.modifiers.shift);
        let r = controls::search(ui, &mut tree.filter, hint, 0.0);
        self.id = Some(r.id);
        // New rows were never marked.
        if let Some((id, d)) = self.was.take().filter(|_| self.made == nodes.as_ptr() as usize) && let Some(n) = nodes.iter_mut().find(|n| n.id == id) { n.detail = d }
        let now = tree.filter.trim().to_lowercase();
        if now != self.text || self.made != nodes.as_ptr() as usize { self.text = now; self.made = nodes.as_ptr() as usize; self.look(nodes, &rank) }
        let mut take = None;
        if (on || back) && let Some(t) = self.next(back) { self.taken = Some(t); take = Some(self.hits[t]) }
        // The row that Enter would take says so.
        if self.typing(ui) && self.taken.is_none() && let Some(t) = self.next(false) && let Some(n) = nodes.iter_mut().find(|n| n.id == self.hits[t]) { self.was = Some((n.id, n.detail.clone())); n.detail = with_enter(&n.detail) }
        take
    }
    /// The row that is meant most.
    pub fn first(&self) -> Option<i64> { self.hits.first().copied() }
    /// How many rows fit what is typed.
    pub fn count(&self) -> usize { self.hits.len() }
    /// The same words looked for in other rows.
    pub fn elsewhere(&self, nodes: &[Node]) -> usize { let mut f = Finder { text: self.text.clone(), ..Default::default() }; f.look(nodes, &|_| Some(0)); f.hits.len() }
}

/// The row that Enter takes says so, beside what it says anyway.
pub fn with_enter(detail: &str) -> String { let enter = kit::keys::named("Enter"); if detail.is_empty() { enter } else { format!("{detail}   {enter}") } }

/// The rows a search leaves, as a tree of its own: what was found opens and closes as it does without a search, and
/// what is in it can be reached.
#[derive(Default)]
pub struct Found { of: Option<(String, usize, usize)>, rows: Vec<usize>, open: HashSet<i64> }
impl Found {
    /// `things`: rows that stand closed when they are found, with everything in them.
    fn look(&mut self, tree: &Tree, nodes: &[Node], things: &impl Fn(&Node) -> bool) {
        let mut keep = vec![false; nodes.len()];
        for i in tree.visible(nodes) { keep[i] = true }
        let words: Vec<String> = tree.filter.to_lowercase().split_whitespace().map(str::to_string).collect();
        self.open.clear();
        self.rows.clear();
        let mut above: Vec<usize> = vec![];
        // The depth of a found thing: everything deeper comes along, closed.
        let mut inside: Option<usize> = None;
        for (i, n) in nodes.iter().enumerate() {
            above.retain(|a| nodes[*a].depth < n.depth);
            if inside.is_some_and(|d| n.depth <= d) { inside = None }
            if inside.is_some() { self.rows.push(i); above.push(i); continue }
            if keep[i] {
                self.rows.push(i);
                let text = format!("{} {}", n.label, n.also).to_lowercase();
                let hit = words.iter().any(|w| text.contains(w.as_str())) && words.iter().all(|w| text.contains(w.as_str()) || above.iter().any(|a| nodes[*a].label.to_lowercase().contains(w.as_str())));
                let more = nodes[i + 1..].iter().zip(i + 1..).take_while(|(x, _)| x.depth > n.depth).any(|(_, k)| keep[k]);
                // A room that was found itself keeps all of its devices; one of them that was looked for stands out of them.
                if hit && (things(n) || !more) { inside = Some(n.depth) } else { self.open.insert(n.id); }
            }
            above.push(i);
        }
    }
    /// Draw the tree. While something is looked for: what was found.
    pub fn show(&mut self, ui: &mut Ui, tree: &mut Tree, nodes: &[Node], empty: &str, best: Option<i64>, things: impl Fn(&Node) -> bool) -> kit::tree::TreeOut {
        let want = tree.filter.trim().to_string();
        if want.is_empty() {
            // What was picked in the search stays in sight.
            if self.of.take().is_some() && let Some(id) = tree.one() { tree.select(id) }
            return tree.view(nodes).single().empty(empty).show(ui)
        }
        let of = (want.clone(), nodes.as_ptr() as usize, nodes.len());
        let fresh = self.of.as_ref() != Some(&of);
        let typed = self.of.as_ref().is_none_or(|o| o.0 != want);
        if fresh { self.look(tree, nodes, &things); self.of = Some(of) }
        let rows: Vec<Node> = self.rows.iter().map(|i| nodes[*i].clone()).collect();
        let filter = std::mem::take(&mut tree.filter);
        std::mem::swap(&mut tree.open, &mut self.open);
        // Another word starts at its best hit, not where the tree stood.
        if typed { tree.rows.offset = 0.0; if let Some(b) = best && let Some(row) = tree.visible(&rows).iter().position(|i| rows[*i].id == b) { tree.rows.reveal(row) } }
        let out = tree.view(&rows).single().empty(&format!("Nothing matches \"{want}\"")).show(ui);
        std::mem::swap(&mut tree.open, &mut self.open);
        tree.filter = filter;
        out
    }
    /// Something is looked for, and this row is not among what was found.
    pub fn lacks(&self, nodes: &[Node], id: i64) -> bool { self.of.as_ref().is_some_and(|o| o.1 == nodes.as_ptr() as usize && o.2 == nodes.len()) && !self.rows.iter().any(|i| nodes[*i].id == id) }
    /// The branches that stand open in what is drawn now.
    pub fn open<'a>(&'a mut self, tree: &'a mut Tree) -> &'a mut HashSet<i64> { if self.of.is_some() { &mut self.open } else { &mut tree.open } }
}

/// Composer's three ways to fold a tree of devices.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fold { Rooms, Devices, All }
const FOLD: [(Fold, Key, Icon, &str); 3] = [(Fold::Rooms, Key::R, Icon::Collapse, "Collapse Rooms"), (Fold::Devices, Key::D, Icon::Collapse, "Collapse Devices"), (Fold::All, Key::E, Icon::Expand, "Expand All")];
impl Fold {
    pub fn menu(ui: &mut Ui, out: &mut Option<Fold>) {
        for (f, k, icon, text) in FOLD { let keys = menu::keys(ui.ctx(), &egui::KeyboardShortcut::new(Modifiers::COMMAND, k)); if menu::item(ui, icon, text, &keys).clicked() { *out = Some(f) } }
    }
    /// Only while the tree has the keyboard: in the script the same keys mean something else.
    pub fn keys(ui: &Ui, focused: bool, out: &mut Option<Fold>) { if focused { ui.input_mut(|i| for (f, k, ..) in FOLD { if i.consume_key(Modifiers::COMMAND, k) { *out = Some(f) } }) } }
    pub fn go(self, open: &mut HashSet<i64>, nodes: &[Node], rooms: &[i64], devices: &[i64]) {
        match self { Fold::All => *open = nodes.iter().map(|n| n.id).collect(), Fold::Rooms => for r in rooms { open.remove(r); }, Fold::Devices => for d in devices { open.remove(d); } }
    }
}

/// A field for a number from `lo` to `hi`. Who types more than that is told, when the field is done: it takes the nearest it can.
pub fn number(ui: &mut Ui, d: egui::DragValue, lo: f64, hi: f64, unit: &str) -> egui::Response {
    let over = std::cell::Cell::new(None);
    let r = ui.add(d.custom_parser(|s| { let n = s.trim().trim_end_matches('%').trim().replace(',', ".").parse::<f64>().ok()?; over.set(Some(n < lo || n > hi)); Some(n) }));
    let id = r.id.with("over");
    if let Some(o) = over.get() { ui.data_mut(|d| d.insert_temp(id, o)); }
    if r.lost_focus() && ui.data_mut(|d| d.remove_temp::<bool>(id)) == Some(true) && lo > f64::MIN && hi < f64::MAX {
        // A field that is being left says so in two frames.
        let now = ui.input(|i| i.time);
        if ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or(id.with("said"), -9.0), now)) > now - 1.0 { return r }
        let unit = if unit.is_empty() || unit == "%" { unit.to_string() } else { format!(" {unit}") };
        kit::toast::info(ui.ctx(), format!("It goes from {lo} to {hi}{unit}."))
    }
    r
}

/// Enter presses the button that has the ring, never the main one of the window beside it. To be called before a window
/// is drawn that takes Enter for its main button: there the key becomes a Space, which presses what has the ring only.
pub fn enter_presses_the_ring(ctx: &Context) {
    let Some(top) = ctx.memory(|m| m.top_modal_layer()) else { return };
    if ctx.text_edit_focused() || !ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)).is_some_and(|r| r.layer_id == top) { return }
    ctx.input_mut(|i| for e in &mut i.events { if let egui::Event::Key { key, .. } = e && *key == Key::Enter { *key = Key::Space } });
}

/// Nothing on this system can be changed: why, for everything that would.
pub const LOOK: &str = "This system is marked look only. File > Look Only allows changes again.";
/// The same where there is little room.
pub const LOOK_SHORT: &str = "Look only. See the File menu.";
pub fn look_only(ops: &area::Ops) -> bool { ops.status()["read_only"] == true }

fn note(what: &str) -> Id { Id::unique(("programming", what)) }
/// One of the two trees has the keyboard, or not any more.
pub fn tree_has(ctx: &Context, which: &str, on: bool) { ctx.data_mut(|d| d.insert_temp(note(which), on)); }
pub fn trees_have(ctx: &Context) -> bool { ["left", "right"].iter().any(|w| ctx.data(|d| d.get_temp::<bool>(note(w))).unwrap_or(false)) }
/// Where the next line goes ("after ..."), and whether And or Or waits for a conditional.
pub fn say_place(ctx: &Context, place: String, waits: bool) { ctx.data_mut(|d| { d.insert_temp(note("place"), place); d.insert_temp(note("waits"), waits); }) }
pub fn place(ctx: &Context) -> String { ctx.data(|d| d.get_temp(note("place"))).unwrap_or_default() }
pub fn waits(ctx: &Context) -> bool { ctx.data(|d| d.get_temp(note("waits"))).unwrap_or(false) }

/// A tree and, once something is selected in it, a pane under it: a little more than half of the column. It begins under
/// the middle of the window, so messages, which end there, do not cover its title and its button.
pub fn with_low(ui: &mut Ui, name: &str, on: bool, least: f32) -> (Rect, Option<Rect>) {
    if on {
        let h = (ui.available_height() * 0.55).min(500.0);
        let [a, b] = split::rows(ui, name, [Size::Rest(120.0), Size::Fixed(h, least)]);
        return (a, Some(b))
    }
    let r = ui.available_rect_before_wrap();
    // As the divided column does it, so the tree keeps its id and the keyboard.
    ui.advance_cursor_after_rect(r);
    (r, None)
}

// ------------------------------------------------------------------------------ what the house knows

/// Sunrise and sunset of today, by the calendar of the house, as the controller computes them.
pub fn sun(ops: &area::Ops) -> Option<std::sync::Arc<Value>> {
    let d = kit::when::today();
    ops.read::<Value>("agents", "sun", json!({ "year": chrono::Datelike::year(&d), "month": chrono::Datelike::month(&d), "day": chrono::Datelike::day(&d) })).value
}
/// When something at the sun happens today: "5:14 PM". `offset`: 1 sunrise, 2 sunset; `minutes` after it.
pub fn at_sun(sun: &Value, offset: i64, minutes: i64) -> Option<String> {
    let v = &sun[match offset { 1 => "sunrise", 2 => "sunset", _ => return None }];
    Some(kit::when::clock((v["hour"].as_i64()? * 60 + v["min"].as_i64()? + minutes).rem_euclid(1440) as u32))
}
/// What day, night, sunrise and sunset mean at this house today, for the actions that ask for them.
pub fn sun_hint(ops: &area::Ops, key: &str) -> Option<String> {
    if !matches!(key, "sched.day" | "sched.night" | "sched.within") { return None }
    let v = sun(ops)?;
    let (rise, set) = (at_sun(&v, 1, 0)?, at_sun(&v, 2, 0)?);
    Some(match key { "sched.day" => format!("Day is from sunrise to sunset, today from {rise} to {set}."), "sched.night" => format!("Night is from sunset to sunrise, today until {rise} and from {set}."), _ => format!("Today the sun rises at {rise} and sets at {set}.") })
}
/// The email addresses somebody typed already, with who it is: the users, other emails, the customer in OvrC. And whether
/// they are still being read.
pub fn addresses(ops: &area::Ops, now: &str) -> (Vec<(String, String)>, bool) {
    let mut busy = false;
    let mut get = |area: &str, op: &str, a: Value| { if !ops.has(area) { return Value::Null } let r = ops.read::<Value>(area, op, a); busy |= r.value.is_none() && r.error.is_none(); r.value.map_or(Value::Null, |v| (*v).clone()) };
    let (users, emails, house) = (get("agents", "users", json!({})), get("agents", "messages", json!({ "kind": "email" })), get("ovrc", "house", json!({})));
    (c4_area_agents::messages::known_addresses(&users, &emails, &house, now), busy)
}
/// The field for whom an email goes to: one that is known is picked, not typed from memory. True: one was added.
pub fn known_address(ui: &mut Ui, known: &[(String, String)], to: &mut String) -> bool {
    if known.is_empty() { return false }
    let items: Vec<kit::Item> = known.iter().enumerate().map(|(i, (a, who))| kit::Item::new(i as i64, a, who, Icon::Email)).collect();
    let mut one = None;
    if !kit::pickers::pick(ui, "Add a known address", &mut one, &items, "Add a known address", 0.0) { return false }
    let Some((a, _)) = one.and_then(|i| known.get(i as usize)) else { return false };
    let now = to.trim().trim_end_matches(',');
    *to = if now.is_empty() { a.clone() } else { format!("{now}, {a}") };
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn nodes() -> Vec<Node> {
        vec![Node::new(1, 0, "Home", Icon::Project), Node::new(10, 1, "Kitchen", Icon::Room), Node::new(11, 2, "Cans", Icon::Light).also("11 Kitchen"), Node::new(-5, 3, "LIGHT_STATE", Icon::Bool), Node::new(12, 2, "Kitchen Keypad", Icon::Keypad).also("12 Kitchen"), Node::new(20, 1, "Office", Icon::Room), Node::new(21, 2, "Cans", Icon::Light).also("21 Office")]
    }
    #[test]
    fn enter_takes_the_device_that_is_meant() {
        let rank = |n: &Node| Some(if n.id < 0 { 3 } else if n.icon == Icon::Room { 1 } else { 0 });
        let hits = |t: &str| { let mut f = Finder { text: t.into(), ..Default::default() }; f.look(&nodes(), &rank); f.hits };
        assert_eq!(hits("kitchen cans")[0], 11, "not the variable under it");
        assert_eq!(hits("cans")[..2], [11, 21]);
        assert_eq!(hits("kitchen")[0], 10, "its very name");
        assert_eq!(hits("21"), [21], "a number still finds its device");
        let mut f = Finder { text: "cans".into(), ..Default::default() };
        f.look(&nodes(), &rank);
        f.taken = f.next(false); assert_eq!(f.taken, Some(0));
        f.taken = f.next(false); assert_eq!(f.taken, Some(1));
        f.taken = f.next(true); assert_eq!(f.taken, Some(0));
    }
    /// What was found is a thing like any other: it stands closed, and what is in it is there when it is opened.
    #[test]
    fn a_found_device_opens() {
        let n = nodes();
        let mut t = Tree::default();
        t.filter = "kitchen cans".into();
        let mut f = Found::default();
        let device = |n: &Node| n.icon == Icon::Light || n.icon == Icon::Keypad;
        let seen = |f: &Found, t: &Tree| { let rows: Vec<Node> = f.rows.iter().map(|i| n[*i].clone()).collect(); let mut t = t.clone(); t.open = f.open.clone(); t.filter.clear(); t.visible(&rows).into_iter().map(|i| rows[i].id).collect::<Vec<_>>() };
        f.look(&t, &n, &device);
        assert_eq!(seen(&f, &t), [1, 10, 11]);
        f.open.insert(11);
        assert_eq!(seen(&f, &t), [1, 10, 11, -5]);
        t.filter = "light_state".into();
        f.look(&t, &n, &device);
        assert_eq!(seen(&f, &t), [1, 10, 11, -5], "a variable that was looked for is there at once");
        t.filter = "nothing".into();
        f.look(&t, &n, &device);
        assert!(f.rows.is_empty());
    }
    #[test]
    fn the_house_comes_first_then_the_agents_from_a_to_z() {
        struct I(i64, i64, &'static str, Vec<I>);
        let l = [I(5, 9, "Timer", vec![]), I(1, 1, "Home", vec![I(6, 9, "Macros", vec![]), I(2, 2, "Site", vec![])]), I(7, 9, "Wakeup", vec![])];
        let t: Vec<&str> = top(&l, |x| (x.0, x.1, x.2, &x.3)).into_iter().map(|t| match t { Top::Item(x) => x.2, Top::Variables => "Variables", Top::Control => CONTROL_NAME }).collect();
        assert_eq!(t, ["Home", "Macros", CONTROL_NAME, "Timer", "Variables", "Wakeup"]);
    }
}
