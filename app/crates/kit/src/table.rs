//! A table that draws only the rows on screen: sorting, column widths, selection, keyboard.
//!
//! ```ignore
//! const COLS: &[Column] = &[Column::new("name", "Name", 220.0).grow(), Column::new("level", "Level", 80.0).right()];
//! let out = self.table.view(COLS, rows.len(), |r| rows[r].id).text(|r, c| match c { 0 => rows[r].name.as_str().into(), _ => rows[r].level.to_string().into() }).show(ui);
//! ```
use crate::drag::{self, Held, Over};
use crate::icon::Icon;
use crate::scroll::Rows;
use crate::theme::{body, colors, medium, sizes};
use crate::tree::marked;
use egui::{Color32, CornerRadius, CursorIcon, FontId, Key, Layout, Modifiers, Rect, Response, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub struct Column { pub key: &'static str, pub title: &'static str, pub width: f32, pub right: bool, pub grow: bool, pub sort: bool, /** Told when the pointer rests on the head of the column. */ pub tip: &'static str }
impl Column {
    pub const fn new(key: &'static str, title: &'static str, width: f32) -> Column { Column { key, title, width, right: false, grow: false, sort: true, tip: "" } }
    /// Takes the space that is left over.
    pub const fn grow(mut self) -> Self { self.grow = true; self }
    /// Numbers line up at the right.
    pub const fn right(mut self) -> Self { self.right = true; self }
    /// One sentence about the column, shown when the pointer rests on its head.
    pub const fn tip(mut self, text: &'static str) -> Self { self.tip = text; self }
    pub const fn unsorted(mut self) -> Self { self.sort = false; self }
}

/// Widths on screen: the growing columns share what is left. When there is too little, each gives in proportion to
/// its width, so that a short column does not lose nearly everything. Before one gets so narrow that nothing can be read in
/// it, the other columns give a part of theirs.
fn on_screen(cols: &[Column], widths: &[f32], room: f32) -> Vec<f32> {
    let spare = room - widths.iter().sum::<f32>();
    let n = cols.iter().filter(|c| c.grow).count().max(1) as f32;
    let mut out = widths.to_vec();
    if spare >= 0.0 { for (w, c) in out.iter_mut().zip(cols) { if c.grow { *w += spare / n } } return out }
    let least = |c: &Column, w: f32| if c.grow { (w * 0.65).min(110.0) } else { (w * 0.7).max(56.0) }.min(w);
    let rest = give(&mut out, -spare, |i| if cols[i].grow { least(&cols[i], widths[i]) } else { f32::INFINITY });
    let rest = give(&mut out, rest, |i| if cols[i].grow { f32::INFINITY } else { least(&cols[i], widths[i]) });
    give(&mut out, rest, |i| if cols[i].grow { 60.0 } else { f32::INFINITY });
    out
}
/// Takes `lack` from these widths in proportion to them, from none more than down to its `least`. Returns what is still missing.
fn give(v: &mut [f32], mut lack: f32, least: impl Fn(usize) -> f32) -> f32 {
    while lack > 0.01 {
        let all: f32 = v.iter().enumerate().filter(|(i, w)| **w > least(*i) + 0.01).map(|(_, w)| w).sum();
        if all <= 0.0 { break }
        let mut got = 0.0;
        for (i, w) in v.iter_mut().enumerate() { if *w > least(i) + 0.01 { let to = (*w - lack * *w / all).max(least(i)); got += *w - to; *w = to } }
        lack -= got;
    }
    lack
}

/// The view of one table. Keep it in your area.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub selected: BTreeSet<i64>,
    pub cursor: Option<i64>,
    pub filter: String,
    /// Column and direction (`true`: smallest first).
    pub sort: Option<(usize, bool)>,
    pub rows: Rows,
    widths: Vec<f32>,
    /// The keys of the columns the widths and the sorting belong to.
    keys: Vec<&'static str>,
    /// The page wants the keyboard here. See [`Table::focus`].
    wants: bool,
    anchor: Option<i64>,
    order: (u64, Vec<usize>),
    /// The search the selection belongs to, and the row a page chose itself since then.
    searched: String,
    told: Option<i64>,
}
#[derive(Default)]
pub struct TableOut {
    pub changed: bool,
    /// Double click or Enter.
    pub activated: Option<i64>,
    /// It was Enter and not the mouse.
    pub entered: bool,
    /// The column that was double-clicked, as its number in the list of columns.
    pub column: Option<usize>,
    context: Option<(i64, Response)>,
    /// Something held over the table, and the row under it. See [`View::accept`].
    pub over: Option<(Over, Option<i64>)>,
    pub drawn: usize,
    pub focused: bool,
}
impl TableOut {
    pub fn menu(&self, add: impl FnOnce(&mut Ui, i64)) { if let Some((id, r)) = &self.context { crate::menu::context(r, |ui| add(ui, *id)); } }
    /// Dropped on the table in this frame: what, and on which row.
    pub fn dropped(&self) -> Option<(&Held, Option<i64>)> { self.over.as_ref().filter(|(o, _)| o.dropped).map(|(o, r)| (&*o.held, *r)) }
}

type Text<'a> = Box<dyn Fn(usize, usize) -> Cow<'a, str> + 'a>;
type Look<'a> = Box<dyn Fn(usize) -> (Icon, Option<Color32>) + 'a>;
type Mark<'a> = Box<dyn Fn(usize) -> Option<(Icon, &'static str)> + 'a>;
type Cell<'a> = Box<dyn FnMut(&mut Ui, usize, usize) -> bool + 'a>;
type Accept<'a> = Box<dyn FnMut(&Held, Option<i64>) -> Result<(), String> + 'a>;
type Number<'a> = Box<dyn Fn(usize, usize) -> Option<i64> + 'a>;
type Tip<'a> = Box<dyn Fn(usize) -> String + 'a>;
type CellTip<'a> = Box<dyn Fn(usize, usize) -> String + 'a>;
type Find<'a> = Box<dyn Fn(usize) -> Cow<'a, str> + 'a>;
pub struct View<'a> {
    table: &'a mut Table, cols: &'a [Column], count: usize, id: Box<dyn Fn(usize) -> i64 + 'a>, text: Text<'a>,
    icon: Option<Look<'a>>, mark: Option<Mark<'a>>, cell: Option<Cell<'a>>, tone: Option<Box<dyn Fn(usize) -> Option<Color32> + 'a>>, kind: Option<&'static str>, accept: Option<Accept<'a>>, multi: bool, empty: &'a str,
    number: Option<Number<'a>>, find: Option<Find<'a>>,
    tip: Option<Tip<'a>>, cell_tip: Option<CellTip<'a>>,
}

/// Compares the way people do: numbers by value, letters without case ("Zone 2" before "Zone 10").
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let num = |i: &mut std::iter::Peekable<std::str::Chars>| { let mut n = 0u128; while let Some(d) = i.peek().and_then(|c| c.to_digit(10)) { n = n.saturating_mul(10).saturating_add(d as u128); i.next(); } n };
                let o = num(&mut a).cmp(&num(&mut b));
                if o != Ordering::Equal { return o }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != Ordering::Equal { return o }
                a.next(); b.next();
            }
        }
    }
}

/// The column at this place; `xs` are the edges of all of them.
fn column_at(xs: &[f32], x: f32) -> Option<usize> { xs.windows(2).position(|e| (e[0]..e[1]).contains(&x)) }

impl Table {
    /// Choose a row from the page (what was just made, what another page wants to show). It stays chosen until the search
    /// changes, also when the search hides it.
    pub fn select(&mut self, id: i64) { self.selected = [id].into(); self.cursor = Some(id); self.anchor = Some(id); self.told = Some(id) }
    /// The keyboard goes back to the table, for example after a cell was typed in.
    pub fn focus(&mut self) { self.wants = true }
    /// Other columns than a moment ago: each has its own width, and the list stays sorted by the same one.
    fn columns(&mut self, cols: &[Column]) {
        let now: Vec<&'static str> = cols.iter().map(|c| c.key).collect();
        if self.widths.len() == cols.len() && self.keys == now { return }
        let was = std::mem::replace(&mut self.keys, now);
        self.widths = cols.iter().map(|c| c.width).collect();
        if let Some((n, up)) = self.sort { self.sort = match was.get(n) { Some(k) => self.keys.iter().position(|x| x == k).map(|n| (n, up)), None => Some((n, up)).filter(|_| was.is_empty() && n < cols.len()) } }
    }
    /// The key of the column the list is sorted by, and the direction. It holds also when other columns are shown for lack of room.
    pub fn sorted_by(&self) -> Option<(&'static str, bool)> { self.sort.and_then(|(n, up)| Some((*self.keys.get(n)?, up))) }
    pub fn one(&self) -> Option<i64> { if self.selected.len() == 1 { self.selected.first().copied() } else { None } }
    /// `id` gives each row its own number, whatever the sorting.
    pub fn view<'a>(&'a mut self, cols: &'a [Column], count: usize, id: impl Fn(usize) -> i64 + 'a) -> View<'a> {
        View { table: self, cols, count, id: Box::new(id), text: Box::new(|_, _| "".into()), icon: None, mark: None, cell: None, tone: None, kind: None, accept: None, multi: true, empty: "Nothing here", number: None, find: None, tip: None, cell_tip: None }
    }
    /// The rows on screen in their order, as numbers of the page's own list. As the last frame showed them.
    pub fn shown(&self) -> &[usize] { &self.order.1 }
    /// One row up or down among the rows shown, as the arrow keys do, for a page whose cursor is in the search box.
    /// True when another row is selected now.
    pub fn step(&mut self, down: bool, id: impl Fn(usize) -> i64) -> bool {
        let order = std::mem::take(&mut self.order.1);
        let at = self.cursor.and_then(|x| order.iter().position(|&r| id(r) == x));
        let to = match at { None => 0, Some(a) if down => (a + 1).min(order.len().saturating_sub(1)), Some(a) => a.saturating_sub(1) };
        let changed = order.get(to).is_some_and(|&r| self.click(id(r), &order, &id, Modifiers::NONE, false));
        self.rows.reveal(to);
        self.order.1 = order;
        changed
    }
    /// A row the search has taken off the screen is not selected any more: a button never acts on something nobody sees.
    /// Rows the list does not have (yet) are left alone.
    fn drop_hidden(&mut self, count: usize, key: &dyn Fn(usize) -> i64) -> bool {
        if self.searched != self.filter { self.searched = self.filter.clone(); self.told = None }
        if self.filter.trim().is_empty() || self.selected.is_empty() && self.cursor.is_none() { return false }
        let shown: BTreeSet<i64> = self.order.1.iter().map(|&r| key(r)).collect();
        let hidden = |id: &i64| !shown.contains(id) && self.told != Some(*id);
        let gone: BTreeSet<i64> = self.selected.iter().copied().chain(self.cursor).filter(hidden).collect();
        if gone.is_empty() { return false }
        let gone: BTreeSet<i64> = (0..count).map(key).filter(|id| gone.contains(id)).collect();
        if self.cursor.is_some_and(|id| gone.contains(&id)) { self.cursor = None }
        let before = self.selected.len();
        self.selected.retain(|id| !gone.contains(id));
        before != self.selected.len()
    }
    fn click(&mut self, id: i64, order: &[usize], key: &dyn Fn(usize) -> i64, m: Modifiers, multi: bool) -> bool {
        let before = self.selected.clone();
        self.cursor = Some(id);
        let at = |x| order.iter().position(|&r| key(r) == x);
        if multi && m.shift && let Some((a, b)) = self.anchor.and_then(at).zip(at(id)) { self.selected = order[a.min(b)..=a.max(b)].iter().map(|&r| key(r)).collect() }
        else if multi && m.command { if !self.selected.remove(&id) { self.selected.insert(id); } self.anchor = Some(id) }
        else { self.selected = [id].into(); self.anchor = Some(id) }
        before != self.selected
    }
    fn arrange<'t>(&mut self, count: usize, cols: usize, text: &dyn Fn(usize, usize) -> Cow<'t, str>, number: Option<&dyn Fn(usize, usize) -> Option<i64>>, find: Option<&dyn Fn(usize) -> Cow<'t, str>>) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (count, self.sort, &self.filter).hash(&mut h);
        let want = self.filter.trim().to_lowercase();
        let words: Vec<&str> = want.split_whitespace().collect();
        // Only what decides the order is read: the sorted column, or everything while filtering.
        let num = |r: usize, c: usize| number.and_then(|n| n(r, c));
        if let Some((c, _)) = self.sort { for r in 0..count { text(r, c).hash(&mut h); num(r, c).hash(&mut h) } }
        if !words.is_empty() { for r in 0..count { match find { Some(f) => f(r).hash(&mut h), None => for c in 0..cols { text(r, c).hash(&mut h) } } } }
        let h = h.finish();
        if h == self.order.0 && !(self.order.1.is_empty() && count > 0 && words.is_empty()) { return }
        let mut v: Vec<usize> = (0..count).filter(|&r| words.is_empty() || { let t = match find { Some(f) => f(r).to_lowercase(), None => (0..cols).map(|c| text(r, c).to_lowercase()).collect::<Vec<_>>().join(" ") }; words.iter().all(|w| t.contains(w)) }).collect();
        if let Some((c, up)) = self.sort {
            // A column of dates or sizes sorts by its number, not by how the number is written.
            v.sort_by(|&a, &b| match (num(a, c), num(b, c)) {
                (Some(x), Some(y)) => if up { x.cmp(&y) } else { y.cmp(&x) },
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => { let (x, y) = (text(a, c), text(b, c)); x.is_empty().cmp(&y.is_empty()).then_with(|| if up { natural(&x, &y) } else { natural(&y, &x) }) }
            });
        }
        self.order = (h, v);
    }
}

impl<'a> View<'a> {
    /// The text of a cell. Also what is sorted and searched.
    pub fn text(mut self, f: impl Fn(usize, usize) -> Cow<'a, str> + 'a) -> Self { self.text = Box::new(f); self }
    /// An icon in front of the first column; `None` uses the icon's hue.
    pub fn icon(mut self, f: impl Fn(usize) -> (Icon, Option<Color32>) + 'a) -> Self { self.icon = Some(Box::new(f)); self }
    /// How the thing of a row is (offline, an update waits), small beside its icon and never in its place. The words are told
    /// when the pointer rests on it.
    pub fn mark(mut self, f: impl Fn(usize) -> Option<(Icon, &'static str)> + 'a) -> Self { self.mark = Some(Box::new(f)); self }
    /// Draw a cell yourself (a slider, a badge). Return `false` to get the text.
    pub fn cell(mut self, f: impl FnMut(&mut Ui, usize, usize) -> bool + 'a) -> Self { self.cell = Some(Box::new(f)); self }
    /// Text colour of a whole row.
    pub fn tone(mut self, f: impl Fn(usize) -> Option<Color32> + 'a) -> Self { self.tone = Some(Box::new(f)); self }
    pub fn drag(mut self, kind: &'static str) -> Self { self.kind = Some(kind); self }
    /// What may be dropped on the table or on one of its rows.
    pub fn accept(mut self, f: impl FnMut(&Held, Option<i64>) -> Result<(), String> + 'a) -> Self { self.accept = Some(Box::new(f)); self }
    pub fn single(mut self) -> Self { self.multi = false; self }
    pub fn empty(mut self, text: &'a str) -> Self { self.empty = text; self }
    /// What a cell is worth when its column is sorted: a time, a size. `None`: sort by its text. Rows without a number
    /// come last.
    pub fn number(mut self, f: impl Fn(usize, usize) -> Option<i64> + 'a) -> Self { self.number = Some(Box::new(f)); self }
    /// What the search looks at in a row, when that is not every column (a "3" typed for a name also fits every date).
    pub fn find(mut self, f: impl Fn(usize) -> Cow<'a, str> + 'a) -> Self { self.find = Some(Box::new(f)); self }

    /// What is told when the pointer rests on a row. Empty: nothing, or the text that did not fit.
    pub fn tip(mut self, f: impl Fn(usize) -> String + 'a) -> Self { self.tip = Some(Box::new(f)); self }
    /// The same for one cell (row, column): why a state is what it is. It stands under what did not fit, before the row's own.
    pub fn cell_tip(mut self, f: impl Fn(usize, usize) -> String + 'a) -> Self { self.cell_tip = Some(Box::new(f)); self }

    pub fn show(self, ui: &mut Ui) -> TableOut {
        let View { table: t, cols, count, id, text, icon, mark, mut cell, tone, kind, accept, multi, empty, number, find, tip, cell_tip } = self;
        let (c, z) = (colors(), sizes());
        let whole = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(whole);
        let me = ui.scope_id().with("table");
        t.columns(cols);
        if std::mem::take(&mut t.wants) { ui.memory_mut(|m| m.request_focus(me)) }
        let mut out = TableOut::default();

        // Known before the columns get their widths: the bar has a place of its own, and lies on no number of the last one.
        t.arrange(count, cols.len(), &*text, number.as_deref(), find.as_deref());
        let sort = t.sort;
        let below = Rect::from_min_max(pos2(whole.left(), whole.top() + z.row), whole.max);
        let bar = Rows::bar_room(below, t.order.1.len(), z.row);
        let w = on_screen(cols, &t.widths, whole.width() - bar);
        let mut xs = vec![whole.left()];
        for w in &w { xs.push(xs.last().unwrap() + w) }

        let head = Rect::from_min_size(whole.min, vec2(whole.width(), z.row));
        let painter = ui.painter_at(whole);
        painter.rect_filled(head, CornerRadius::ZERO, c.raised);
        painter.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, c.line));
        for (i, col) in cols.iter().enumerate() {
            let r = Rect::from_min_max(pos2(xs[i], head.top()), pos2(xs[i + 1], head.bottom())).intersect(whole);
            if r.width() <= 0.0 { continue }
            let resp = ui.interact(r, me.with(("head", i)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColumnHeader, true, col.title));
            if resp.hovered() && col.sort { painter.rect_filled(r, CornerRadius::ZERO, c.hover); }
            if resp.clicked() && col.sort { t.sort = match t.sort { Some((k, true)) if k == i => Some((i, false)), Some((k, false)) if k == i => None, _ => Some((i, true)) } }
            let g = painter.layout_job(marked(col.title, "", FontId::new(z.small, medium()), c.muted, r.width() - 22.0));
            let x = if col.right { r.right() - 10.0 - g.size().x } else { r.left() + 10.0 };
            let told = if !g.elided { col.tip.to_string() } else if col.tip.is_empty() { col.title.to_string() } else { format!("{}\n{}", col.title, col.tip) };
            let end = if col.right { x - 9.0 } else { x + g.size().x + 9.0 };
            painter.galley(pos2(x, r.center().y - g.size().y / 2.0), g, c.muted);
            if let Some((k, up)) = t.sort && k == i { if up { Icon::Up } else { Icon::Down }.paint(&painter, pos2(end, r.center().y), 10.0, c.accent_hover) }
            let edge = Rect::from_center_size(pos2(xs[i + 1], head.center().y), vec2(8.0, z.row));
            let grip = ui.interact(edge, me.with(("grip", i)), Sense::click_and_drag());
            if grip.hovered() || grip.dragged() { ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal); painter.vline(xs[i + 1] - 0.5, head.y_range(), Stroke::new(2.0, c.accent)); }
            else if i + 1 < cols.len() { painter.vline(xs[i + 1] - 0.5, (head.top() + 6.0)..=(head.bottom() - 6.0), Stroke::new(1.0, c.line_strong)); }
            if grip.dragged() { t.widths[i] = (t.widths[i] + grip.drag_delta().x).max(36.0) }
            // After the grip, which lies over the end of the head and takes the clicks there.
            if !told.is_empty() { resp.on_hover_text(told); }
            if grip.double_clicked() { t.widths[i] = (0..count.min(2000)).map(|r| painter.layout_no_wrap(text(r, i).into_owned(), body(), c.text).size().x + 24.0).fold(36.0, f32::max) + if i == 0 && icon.is_some() { 24.0 } else { 0.0 } }
        }

        if t.sort != sort { t.arrange(count, cols.len(), &*text, number.as_deref(), find.as_deref()) }
        out.changed |= t.drop_hidden(count, &*id);
        let order = std::mem::take(&mut t.order.1);
        let area = Rect::from_min_max(pos2(whole.left(), head.bottom()), whole.max);
        let back = ui.interact(area, me, Sense::click());
        // A click with the mouse on the empty part. Enter and Space on the table that has the keyboard count as a click for egui too: that one is for the row.
        if back.clicked_by(egui::PointerButton::Primary) { ui.memory_mut(|m| m.request_focus(me)); if !t.selected.is_empty() { t.selected.clear(); out.changed = true } }
        out.focused = ui.memory(|m| m.has_focus(me));
        if out.focused && !order.is_empty() {
            ui.memory_mut(|m| m.set_focus_lock_filter(me, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
            let at = t.cursor.and_then(|x| order.iter().position(|&r| id(r) == x));
            let last = order.len() - 1;
            let here = at.unwrap_or(0);
            let key = |k| ui.input(|i| i.key_pressed(k) && !i.modifiers.alt && !i.modifiers.command);
            let go = if key(Key::ArrowDown) { Some(at.map_or(0, |a| (a + 1).min(last))) } else if key(Key::ArrowUp) { Some(here.saturating_sub(1)) } else if key(Key::PageDown) { Some((here + 12).min(last)) } else if key(Key::PageUp) { Some(here.saturating_sub(12)) } else if key(Key::Home) { Some(0) } else if key(Key::End) { Some(last) } else { None };
            if let Some(g) = go { let m = ui.input(|i| if i.modifiers.shift { Modifiers::SHIFT } else { Modifiers::NONE }); out.changed |= t.click(id(order[g]), &order, &*id, m, multi); t.rows.reveal(g) }
            if key(Key::Enter) { out.activated = at.and(t.cursor); out.entered = out.activated.is_some() }
            if multi && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) { t.selected = order.iter().map(|&r| id(r)).collect(); out.changed = true }
        }
        let painter = ui.painter_at(area);
        if order.is_empty() {
            let s = if t.filter.trim().is_empty() { empty.to_string() } else { format!("Nothing matches \"{}\"", t.filter.trim()) };
            crate::states::no_rows(&painter, area, s);
        }
        let carried = drag::held(ui.ctx());
        let mut under = None;
        for n in t.rows.begin(ui, area, order.len(), z.row) {
            let row = order[n];
            let key = id(row);
            let r = Rect::from_min_size(pos2(area.left(), t.rows.top(area, n, z.row)), vec2(area.width(), z.row));
            let shown = r.intersect(area);
            let resp = ui.interact(shown, me.with(("row", key)), if kind.is_some() { Sense::click_and_drag() } else { Sense::click() });
            out.drawn += 1;
            let on = t.selected.contains(&key);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Row, true, on, text(row, 0)));
            // The other cells too, for a screen reader and the click-through tool. Only worked out when one listens.
            ui.ctx().accesskit_node_builder(resp.id, |b| b.set_description((1..cols.len()).map(|c| text(row, c).to_string()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")));
            if on { painter.rect_filled(r, CornerRadius::ZERO, if out.focused { c.select } else { c.select_idle }); }
            else if resp.hovered() && carried.is_none() { painter.rect_filled(r, CornerRadius::ZERO, c.row_hover); }
            else if n % 2 == 1 { painter.rect_filled(r, CornerRadius::ZERO, c.row_alt); }
            if carried.is_some() && ui.rect_contains_pointer(shown) { under = Some((key, r)) }
            let lit = on && out.focused;
            let ink = if lit { c.select_text } else { tone.as_ref().and_then(|f| f(row)).unwrap_or(c.text) };
            // What does not fit into its cell is told when the pointer rests on it.
            let mut whole = None;
            let mut state = "";
            // A text that is too long for its cell goes on over the empty ones after it: the name of a room over its devices.
            let mut long: Option<(Cow<str>, Rect)> = None;
            let at = if resp.hovered() { ui.input(|i| i.pointer.hover_pos()) } else { None };
            let mut write = |s: Cow<str>, b: Rect, right: bool| {
                let g = painter.layout_job(marked(&s, &t.filter, body(), ink, b.width()));
                let x = if right { b.right() - g.size().x } else { b.left() };
                if g.elided && at.is_some_and(|p| b.x_range().contains(p.x)) { whole = Some(s.to_string()) }
                painter.galley(pos2(x, r.center().y - g.size().y / 2.0), g, ink);
            };
            for i in 0..cols.len() {
                let mut b = Rect::from_min_max(pos2(xs[i] + 10.0, r.top()), pos2(xs[i + 1] - 8.0, r.bottom()));
                if b.left() >= area.right() { break }
                if i == 0 && let Some(f) = &icon {
                    let (icon, tint) = f(row);
                    icon.paint(&painter, pos2(b.left() + z.icon / 2.0, r.center().y), z.icon, if lit { ink } else { tint.unwrap_or(icon.hue()) });
                    b.min.x += z.icon + 8.0;
                }
                if i == 0 && let Some(f) = &mark {
                    // Every row keeps the room, so that the names stay in one line.
                    let at = Rect::from_center_size(pos2(b.left() + 5.0, r.center().y), vec2(14.0, z.row));
                    if let Some((icon, words)) = f(row) {
                        icon.paint(&painter, at.center(), z.icon - 4.0, if lit { ink } else { icon.hue() });
                        if resp.hovered() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| at.contains(p)) { state = words }
                        ui.ctx().accesskit_node_builder(resp.id, |b| b.set_value(words));
                    }
                    b.min.x += 16.0;
                }
                if let Some(f) = &mut cell {
                    let mut sub = ui.new_child(UiBuilder::new().id_salt(("cell", key, i)).max_rect(b).layout(Layout::left_to_right(egui::Align::Center)));
                    sub.shrink_clip_rect(b.intersect(area));
                    if crate::controls::in_lit_row(lit, || f(&mut sub, row, i)) { if let Some((s, b)) = long.take() { write(s, b, false) } continue }
                }
                let s = text(row, i);
                if s.is_empty() { if let Some(l) = &mut long { l.1.max.x = b.right() } continue }
                if let Some((s, b)) = long.take() { write(s, b, false) }
                if cols[i].right { write(s, b, true) } else { long = Some((s, b)) }
            }
            if let Some((s, b)) = long { write(s, b, false) }
            if resp.hovered() && let Some(f) = &cell_tip && let Some(i) = ui.input(|i| i.pointer.hover_pos()).and_then(|p| column_at(&xs, p.x)) {
                let t = f(row, i);
                if !t.is_empty() { whole = Some(whole.map_or(t.clone(), |w| format!("{w}\n{t}"))) }
            }
            if resp.hovered() && let Some(t) = tip.as_ref().map(|f| f(row)).filter(|t| !t.is_empty()) { whole = Some(whole.map_or(t.clone(), |w| format!("{w}\n{t}"))) }
            if !state.is_empty() { whole = Some(whole.map_or(state.to_string(), |w| format!("{state}\n{w}"))) }
            if let Some(s) = whole && carried.is_none() { resp.clone().on_hover_text(s); }
            let m = ui.input(|i| i.modifiers);
            if resp.clicked() { ui.memory_mut(|m| m.request_focus(me)); out.changed |= t.click(key, &order, &*id, m, multi) }
            if crate::controls::twice(&resp) && !m.command && !m.shift { out.activated = Some(key); out.column = resp.interact_pointer_pos().and_then(|p| column_at(&xs, p.x)) }
            if resp.secondary_clicked() && !on { out.changed |= t.click(key, &order, &*id, Modifiers::NONE, false) }
            if resp.context_menu_opened() || resp.secondary_clicked() { out.context = Some((key, resp.clone())) }
            if let Some(kind) = kind && resp.drag_started_by(egui::PointerButton::Primary) {
                if !on { out.changed |= t.click(key, &order, &*id, Modifiers::NONE, false) }
                let look = icon.as_ref().map_or(Icon::List, |f| f(row).0);
                drag::lift(ui.ctx(), Held::new(kind, order.iter().map(|&r| id(r)).filter(|k| t.selected.contains(k)).collect(), &text(row, 0), look));
            }
        }
        if let Some(mut accept) = accept {
            let row = under.map(|(k, _)| k);
            if let Some(o) = drag::over(ui, area, |h| accept(h, row)) {
                painter.rect_stroke(under.map_or(area, |(_, r)| r).shrink(1.0), CornerRadius::same(3), Stroke::new(1.5, if o.ok { c.accent } else { c.danger }), egui::StrokeKind::Inside);
                out.over = Some((o, row));
            }
        }
        t.rows.bar(ui, area, order.len(), z.row);
        t.order.1 = order;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn other_columns_get_their_own_width_and_keep_the_order() {
        let (a, b) = ([Column::new("name", "Name", 100.0), Column::new("room", "Room", 50.0)], [Column::new("kind", "Kind", 30.0), Column::new("name", "Name", 100.0)]);
        let mut t = Table { sort: Some((0, false)), ..Default::default() };
        t.columns(&a);
        assert_eq!((t.sort, &t.widths[..]), (Some((0, false)), &[100.0, 50.0][..]), "a sorting set before the first picture holds");
        t.widths[1] = 80.0;
        t.columns(&a);
        assert_eq!(t.widths[1], 80.0);
        t.columns(&b);
        assert_eq!((t.sort, &t.widths[..]), (Some((1, false)), &[30.0, 100.0][..]));
        t.columns(&a[1..]);
        assert_eq!(t.sort, None);
    }
    #[test]
    fn growing_columns_share_what_there_is() {
        let cols = [Column::new("name", "Name", 100.0).grow(), Column::new("kind", "Kind", 80.0), Column::new("to", "To", 300.0).grow()];
        let of = |room| on_screen(&cols, &[100.0, 80.0, 300.0], room);
        assert_eq!(of(580.0), [150.0, 80.0, 350.0]);
        assert_eq!(of(400.0), [80.0, 80.0, 240.0], "a quarter of what is missing from the one, the rest from the other");
        let sum = |v: Vec<f32>| v.iter().sum::<f32>().round();
        assert_eq!(sum(of(200.0)), 200.0, "then the other column gives too, and nothing stands beyond the edge");
        assert!(of(200.0).iter().all(|w| *w >= 56.0), "{:?}", of(200.0));
        // The connections of one device in a small window: every name can still be read.
        let cols = [Column::new("name", "Name", 170.0).grow(), Column::new("kind", "Type", 76.0), Column::new("class", "Connection", 150.0), Column::new("side", "Input/Output", 104.0), Column::new("to", "Connected To", 230.0).grow()];
        let w = on_screen(&cols, &cols.map(|c| c.width), 490.0);
        assert!(w[0] >= 110.0 && w[4] >= 110.0 && w[2] >= 105.0 && w.iter().sum::<f32>() <= 490.5, "{w:?}");
    }
    #[test]
    fn sorts_like_people_do() {
        let mut v = vec!["Zone 10", "zone 2", "Attic", "Zone 1"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["Attic", "Zone 1", "zone 2", "Zone 10"]);
    }
    #[test]
    fn dates_sort_by_their_time_and_the_search_reads_what_it_is_given() {
        // Name, version, the date as written, and the time behind it.
        let rows = [("Cedar Villa 3", "3.4.2", "Apr 4, 2024", 400), ("Cedar Villa 1", "3.4.2", "Apr 1, 2026", 900), ("Birch House", "4.3.0", "Apr 2, 2025", 600), ("Never opened", "", "", 0)];
        let text = |r: usize, c: usize| -> Cow<str> { match c { 0 => rows[r].0, 1 => rows[r].1, _ => rows[r].2 }.into() };
        let number = |r: usize, c: usize| (c == 2 && rows[r].3 > 0).then_some(rows[r].3);
        let mut t = Table { sort: Some((2, true)), ..Default::default() };
        t.arrange(rows.len(), 3, &text, None, None);
        assert_eq!(t.order.1, [1, 2, 0, 3], "by the letters: the first of April 2026 before the fourth of April 2024");
        t.arrange(rows.len(), 3, &text, Some(&number), None);
        assert_eq!(t.order.1, [0, 2, 1, 3], "by the time, oldest first, and what has none last");
        t.sort = Some((2, false));
        t.arrange(rows.len(), 3, &text, Some(&number), None);
        assert_eq!(t.order.1, [1, 2, 0, 3]);
        // "3" is in every version; only the name is what the person means.
        t.sort = None;
        t.filter = "cedar 3".into();
        t.arrange(rows.len(), 3, &text, None, None);
        assert_eq!(t.order.1, [0, 1]);
        let name = |r: usize| -> Cow<str> { rows[r].0.into() };
        t.filter = "cedar  3".into();
        t.arrange(rows.len(), 3, &text, None, Some(&name));
        assert_eq!(t.order.1, [0]);
    }
}
