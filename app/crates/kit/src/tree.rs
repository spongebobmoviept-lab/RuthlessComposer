//! A tree that draws only the rows on screen. It holds the view (open branches, selection,
//! scroll position); the rows are yours and stay yours.
//!
//! ```ignore
//! let out = self.tree.view(&self.rows).drag("item").accept(|held, to| allowed(held, to)).show(ui);
//! if out.changed { cx.publish(Msg::Selection(..)) }
//! if let Some(d) = out.dropped { move_them(d.held.ids.clone(), d.to, d.copy) }
//! out.menu(|ui, id| { if menu_item(ui, Icon::Rename, "Rename...", "F2").clicked() { .. } });
//! ```
use crate::drag::{self, Held};
use crate::icon::Icon;
use crate::scroll::Rows;
use crate::theme::{body, colors, medium, sizes, small};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, CornerRadius, FontId, Id, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// Where the first level begins, and how far each level under it stands to the right. A house is five levels deep: with
/// wide steps and lines the names began in the middle of the column (the owner, 2026-12-25).
const LEFT: f32 = 11.0;
const STEP: f32 = 9.0;

/// One row, in the order it is shown. What is under it follows it with a larger `depth`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    /// Unique in this tree. For things without an id of their own use [`key`].
    pub id: i64,
    pub depth: usize,
    pub label: String,
    pub icon: Icon,
    /// Instead of the icon's own hue.
    pub tint: Option<Color32>,
    /// Quiet text at the right: a room, an id, a count.
    pub detail: String,
    /// Written quietly: hidden, disabled, not loaded.
    pub muted: bool,
    /// Written in the danger colour: something is wrong with it.
    pub bad: bool,
    /// Things can be put into it even when it is empty (a room, an IF).
    pub holds: bool,
    /// Text the search looks at besides the label (driver file, id).
    pub also: String,
    /// So much at the start of the label is not drawn: what every row of the list begins with. It stays its name and its tooltip.
    pub skip: usize,
    /// Told when the pointer rests on the row, under what did not fit of its name.
    pub tip: String,
    /// A small + at the end of the row that makes something in it; the text says what. See [`TreeOut::plus`].
    pub plus: String,
    /// How the thing is (offline, an update waits): a small icon beside its own and the words for it. Never instead of its own.
    pub mark: Option<(Icon, &'static str)>,
}
impl Node {
    pub fn new(id: i64, depth: usize, label: impl Into<String>, icon: Icon) -> Node { Node { id, depth, label: label.into(), icon, ..Default::default() } }
    pub fn detail(mut self, d: impl Into<String>) -> Self { self.detail = d.into(); self }
    pub fn holds(mut self) -> Self { self.holds = true; self }
    pub fn muted(mut self, on: bool) -> Self { self.muted = on; self }
    pub fn also(mut self, s: impl Into<String>) -> Self { self.also = s.into(); self }
    pub fn tip(mut self, s: impl Into<String>) -> Self { self.tip = s.into(); self }
    pub fn mark(mut self, icon: Icon, words: &'static str) -> Self { self.mark = Some((icon, words)); self }
    pub fn plus(mut self, s: impl Into<String>) -> Self { self.plus = s.into(); self }
}
/// A stable row id for things that have none: `key(&("variable", device, var))`. Always negative,
/// so it never meets a project item id.
pub fn key(of: &impl std::hash::Hash) -> i64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut h = DefaultHasher::new(); of.hash(&mut h);
    -((h.finish() >> 2) as i64) - 1
}

/// Where something lands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place { Before(i64), Into(i64), After(i64) }

/// The view of one tree. Keep it in your area.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub open: HashSet<i64>,
    pub selected: BTreeSet<i64>,
    /// The row the keyboard is on.
    pub cursor: Option<i64>,
    /// Text to look for. Rows that match and what is above them stay.
    pub filter: String,
    pub rows: Rows,
    anchor: Option<i64>,
    typed: (String, f64),
    reveal: Option<i64>,
    /// The text the list was put in place for.
    searched: String,
    edit: Option<Edit>,
}
/// A name that is being written in its row.
#[derive(Clone, Debug)]
struct Edit { id: i64, was: String, text: String, fresh: bool }

pub struct Dropped { pub held: Arc<Held>, pub to: Place, pub copy: bool }
/// What happened in this frame.
#[derive(Default)]
pub struct TreeOut {
    /// The selection is different now.
    pub changed: bool,
    /// Double click or Enter.
    pub activated: Option<i64>,
    /// It was Enter and not the mouse.
    pub entered: bool,
    /// The + of this row was clicked. See [`Node::plus`].
    pub plus: Option<i64>,
    pub dropped: Option<Dropped>,
    /// A name was written in its row and is another one now. See [`Tree::rename`].
    pub renamed: Option<(i64, String)>,
    /// Right click: the row, and its response for [`TreeOut::menu`].
    context: Option<(i64, Response)>,
    /// The space of the whole list, for [`TreeOut::ground`].
    whole: Option<Response>,
    /// Rows drawn (for tests).
    pub drawn: usize,
    /// The tree has the keyboard.
    pub focused: bool,
}
impl TreeOut {
    /// The right-click menu of the row it was opened on.
    pub fn menu(&self, add: impl FnOnce(&mut Ui, i64)) {
        if let Some((id, r)) = &self.context { crate::menu::context(r, |ui| add(ui, *id)); }
    }
    /// The right-click menu of the empty space: under the last row, and everywhere while there is none.
    pub fn ground(&self, add: impl FnOnce(&mut Ui)) { if let Some(r) = &self.whole { crate::menu::context(r, add); } }
}

type Accept<'a> = Box<dyn FnMut(&Held, Place) -> Result<(), String> + 'a>;
pub struct View<'a> { tree: &'a mut Tree, nodes: &'a [Node], kind: Option<&'static str>, accept: Option<Accept<'a>>, multi: bool, empty: &'a str }

impl Edit {
    fn finished(self) -> Option<(i64, String)> { let t = self.text.trim(); (!t.is_empty() && t != self.was.trim()).then(|| (self.id, t.to_string())) }
}

impl Tree {
    /// Start with these branches open.
    pub fn opened(ids: impl IntoIterator<Item = i64>) -> Tree { Tree { open: ids.into_iter().collect(), ..Default::default() } }
    pub fn select(&mut self, id: i64) { self.selected = [id].into(); self.cursor = Some(id); self.anchor = Some(id); self.reveal = Some(id) }
    /// Write a name in the row itself, as in Composer: for F2, and for what was just added. `now` is the name it has; all
    /// of it is marked, so typing replaces it. Enter or a click elsewhere finishes, and [`TreeOut::renamed`] gives the new
    /// name once when it is another one; Escape leaves it as it was. The row shows its old name until your list has the new.
    pub fn rename(&mut self, id: i64, now: &str) { self.select(id); self.edit = Some(Edit { id, was: now.into(), text: now.into(), fresh: true }) }
    /// The row whose name is being written.
    pub fn renaming(&self) -> Option<i64> { self.edit.as_ref().map(|e| e.id) }
    pub fn one(&self) -> Option<i64> { if self.selected.len() == 1 { self.selected.first().copied() } else { None } }
    pub fn view<'a>(&'a mut self, nodes: &'a [Node]) -> View<'a> { View { tree: self, nodes, kind: None, accept: None, multi: true, empty: "Nothing here" } }

    /// Index of every row that is shown now: not inside something closed, and matching the filter.
    pub fn visible(&self, nodes: &[Node]) -> Vec<usize> {
        let want = self.filter.trim().to_lowercase();
        if want.is_empty() {
            let (mut out, mut hide) = (Vec::with_capacity(nodes.len()), usize::MAX);
            for (i, n) in nodes.iter().enumerate() {
                if n.depth > hide { continue }
                hide = if self.open.contains(&n.id) { usize::MAX } else { n.depth };
                out.push(i);
            }
            return out;
        }
        let words: Vec<&str> = want.split_whitespace().collect();
        let mut keep = vec![false; nodes.len()];
        let mut above: Vec<usize> = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            above.truncate(n.depth);
            let text = format!("{} {}", n.label, n.also).to_lowercase();
            // "kitchen keypad": one word is in the row itself, the others may be in what stands above it.
            let own = words.iter().filter(|w| text.contains(**w)).count();
            if own > 0 && (own == words.len() || words.iter().all(|w| text.contains(w) || above.iter().any(|&a| nodes[a].label.to_lowercase().contains(w)))) { keep[i] = true; for &a in &above { keep[a] = true } }
            while above.len() < n.depth { above.push(i) }
            above.push(i);
        }
        (0..nodes.len()).filter(|&i| keep[i]).collect()
    }
    /// The row that fits the search best: the very name, else the most of its words, with the least beside them.
    fn best(&self, nodes: &[Node], vis: &[usize]) -> Option<usize> {
        let want = self.filter.trim().to_lowercase();
        let words: Vec<&str> = want.split_whitespace().collect();
        let score = |n: &Node| {
            let name = n.label.to_lowercase();
            let hit: Vec<&&str> = words.iter().filter(|w| name.contains(**w)).collect();
            (name == want, hit.len(), hit.iter().map(|w| w.len()).sum::<usize>() * 100 / name.len().max(1), n.depth)
        };
        (0..vis.len()).map(|row| (score(&nodes[vis[row]]), std::cmp::Reverse(row))).filter(|s| s.0.1 > 0).max().map(|s| s.1.0)
    }
    fn click(&mut self, id: i64, nodes: &[Node], vis: &[usize], m: Modifiers, multi: bool) -> bool {
        let before = self.selected.clone();
        self.cursor = Some(id);
        let at = |x| vis.iter().position(|&i| nodes[i].id == x);
        if multi && m.shift && let Some((a, b)) = self.anchor.and_then(at).zip(at(id)) {
            self.selected = vis[a.min(b)..=a.max(b)].iter().map(|&i| nodes[i].id).collect();
        } else if multi && m.command {
            if !self.selected.remove(&id) { self.selected.insert(id); }
            self.anchor = Some(id);
        } else { self.selected = [id].into(); self.anchor = Some(id) }
        before != self.selected
    }
}

impl<'a> View<'a> {
    /// Rows can be picked up; the held thing has this kind and the ids of the outermost selected rows.
    pub fn drag(mut self, kind: &'static str) -> Self { self.kind = Some(kind); self }
    /// What may land where. The text of an `Err` is shown to the user next to the pointer.
    pub fn accept(mut self, f: impl FnMut(&Held, Place) -> Result<(), String> + 'a) -> Self { self.accept = Some(Box::new(f)); self }
    /// Only one row can be selected.
    pub fn single(mut self) -> Self { self.multi = false; self }
    /// Said when there are no rows.
    pub fn empty(mut self, text: &'a str) -> Self { self.empty = text; self }

    /// Fills the space that is left.
    pub fn show(self, ui: &mut Ui) -> TreeOut {
        let View { tree: t, nodes, kind, mut accept, multi, empty } = self;
        let (c, z) = (colors(), sizes());
        let area = ui.available_rect_before_wrap();
        let me = ui.scope_id().with("tree");
        // Claims the space, and takes the keyboard when a row is clicked.
        let whole = ui.interact(area, me, Sense::click());
        ui.advance_cursor_after_rect(area);
        ui.ctx().accesskit_node_builder(me, |b| b.set_role(egui::accesskit::Role::Tree));
        let mut out = TreeOut { focused: ui.memory(|m| m.has_focus(me)), ..Default::default() };
        let has_kids = |i: usize| nodes.get(i + 1).is_some_and(|n| n.depth > nodes[i].depth);

        if let Some(e) = &t.edit && e.fresh { t.reveal = Some(e.id) }
        if let Some(id) = t.reveal {
            // Open what is above it, then scroll to it.
            if let Some(i) = nodes.iter().position(|n| n.id == id) {
                let mut d = nodes[i].depth;
                for n in nodes[..i].iter().rev() { if n.depth < d { t.open.insert(n.id); d = n.depth } }
            }
        }
        let vis = t.visible(nodes);
        // Another search starts at its best hit, not where the list stood.
        if t.searched != t.filter {
            t.searched = t.filter.clone();
            if let Some(row) = t.best(nodes, &vis) { t.rows.offset = 0.0; t.rows.reveal(row) }
        }
        if let Some(id) = t.reveal.take() && let Some(row) = vis.iter().position(|&i| nodes[i].id == id) { t.rows.reveal(row) }
        if out.focused { Self::keys(t, nodes, &vis, ui, me, multi, &mut out) }
        if whole.clicked() { ui.memory_mut(|m| m.request_focus(me)) }
        let bar = crate::scroll::Rows::bar_room(area, vis.len(), z.row);
        let range = t.rows.begin(ui, area, vis.len(), z.row);
        let painter = ui.painter_at(area);
        if vis.is_empty() {
            let text = if t.filter.trim().is_empty() { empty.to_string() } else { format!("Nothing matches \"{}\"", t.filter.trim()) };
            crate::states::no_rows(&painter, area, text);
        }
        let filtering = !t.filter.trim().is_empty();
        let carried = drag::held(ui.ctx());
        let (mut toggle, mut lift) = (None, None);
        let mut written = false;
        for row in range {
            let i = vis[row];
            let n = &nodes[i];
            let r = Rect::from_min_size(pos2(area.left(), t.rows.top(area, row, z.row)), vec2(area.width(), z.row));
            let resp = ui.interact(r.intersect(area), row_id(me, n.id), Sense::click_and_drag());
            out.drawn += 1;
            let on = t.selected.contains(&n.id);
            let kids = has_kids(i);
            let open = kids && (filtering || t.open.contains(&n.id));
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::TreeItem, true, on, &n.label));
            ui.ctx().accesskit_node_builder(resp.id, |b| { b.set_level(n.depth + 1); if kids { b.set_expanded(open) } });
            if on { painter.rect_filled(r, CornerRadius::ZERO, if out.focused && carried.is_none() { c.select } else { c.select_idle }); }
            else if resp.hovered() && carried.is_none() { painter.rect_filled(r, CornerRadius::ZERO, c.row_hover); }
            if out.focused && t.cursor == Some(n.id) && !on { painter.rect_stroke(r.shrink(1.0), CornerRadius::same(2), Stroke::new(1.0, c.focus), StrokeKind::Inside); }
            let gone = carried.as_ref().is_some_and(|h| Some(h.kind) == kind && h.ids.contains(&n.id));
            let lit = on && out.focused;
            let ink = if gone { c.muted } else if lit { c.select_text } else if n.bad { c.danger } else if gone || n.muted { c.faint } else if n.depth == 0 { c.strong } else { c.text };
            let x = r.left() + LEFT + n.depth as f32 * STEP;
            if kids { if open { Icon::Collapse } else { Icon::Expand }.paint(&painter, pos2(x, r.center().y), 11.0, if lit { ink } else { c.muted }); }
            let tint = if lit && !gone { c.select_text } else if gone || n.muted { c.faint } else { n.tint.unwrap_or(n.icon.hue()) };
            let mut left = x + 11.0;
            if n.icon != Icon::None { n.icon.paint(&painter, pos2(left + z.icon / 2.0 + 1.0, r.center().y), z.icon, tint); left += z.icon + 9.0; }
            if let Some((icon, words)) = n.mark { icon.paint(&painter, pos2(left + 3.0, r.center().y), z.icon - 4.0, if lit { ink } else { icon.hue() }); left += z.icon + 1.0; ui.ctx().accesskit_node_builder(resp.id, |b| b.set_value(words)); }
            let mut right = r.right() - bar.max(4.0) - 10.0;
            if !n.plus.is_empty() && carried.is_none() {
                let b = Rect::from_center_size(pos2(right - 7.0, r.center().y), vec2(20.0, z.row - 2.0));
                let add = ui.interact(b.intersect(area), row_id(me, n.id).with("plus"), Sense::click());
                add.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &n.plus));
                if add.hovered() { painter.rect_filled(b, CornerRadius::same(4), c.hover); }
                Icon::Add.paint(&painter, b.center(), 12.0, if add.hovered() { c.strong } else if lit { ink } else { c.muted });
                if add.clicked() { out.plus = Some(n.id) }
                add.on_hover_text(&n.plus);
                right -= 24.0;
            }
            let mut short = false;
            if !n.detail.is_empty() {
                // The name keeps its room; what is left is for the hint, shortened when it is longer than that.
                let room = right - left - 90.0;
                if room >= 24.0 {
                    let g = painter.layout_job(marked(&n.detail, "", small(), if lit { c.select_text } else { c.faint }, room));
                    short = g.elided;
                    right -= g.size().x; let y = r.center().y - g.size().y / 2.0; painter.galley(pos2(right, y), g, c.faint); right -= 10.0
                } else { short = true }
            }
            let font = if n.depth == 0 { FontId::new(z.font, medium()) } else { body() };
            let g = painter.layout_job(marked(n.label.get(n.skip..).unwrap_or(&n.label), &t.filter, font, ink, right - left));
            let cut = g.elided || n.skip > 0;
            if let Some(e) = t.edit.as_mut().filter(|e| e.id == n.id) {
                written = true;
                let place = Rect::from_min_max(pos2(left - 5.0, r.top() + 1.0), pos2(right.max(left + 60.0), r.bottom() - 1.0));
                if let Some(yes) = Self::write(ui, area, place, me, e, &n.label) {
                    let e = t.edit.take();
                    if yes { out.renamed = e.and_then(Edit::finished) }
                }
                continue;
            }
            painter.galley(pos2(left, r.center().y - g.size().y / 2.0), g, ink);
            let mut tip: Vec<&str> = if short { vec![&n.label, &n.detail] } else if cut { vec![&n.label] } else { vec![] };
            if let Some((_, words)) = n.mark { tip.push(words) }
            if !n.tip.is_empty() { tip.push(&n.tip) }
            let resp = if carried.is_some() || tip.is_empty() { resp } else { resp.on_hover_text(tip.join("\n")) };

            let m = ui.input(|i| i.modifiers);
            if resp.clicked() {
                ui.memory_mut(|m| m.request_focus(me));
                if kids && resp.interact_pointer_pos().is_some_and(|p| (p.x - x).abs() < 10.0) { toggle = Some(n.id) }
                else { out.changed |= t.click(n.id, nodes, &vis, m, multi) }
            }
            if crate::controls::twice(&resp) && !ui.input(|i| i.modifiers.command || i.modifiers.shift) { out.activated = Some(n.id); if kids && !filtering { toggle = Some(n.id) } }
            if resp.secondary_clicked() && !on { out.changed |= t.click(n.id, nodes, &vis, Modifiers::NONE, false) }
            if resp.context_menu_opened() || resp.secondary_clicked() { out.context = Some((n.id, resp.clone())) }
            if resp.drag_started_by(egui::PointerButton::Primary) && kind.is_some() { lift = Some(i) }
        }
        // Scrolled away: what was written counts. A search hides it, or it was removed: there is nothing to name. What
        // was just added may not be in the list yet.
        if !written && let Some(e) = &t.edit {
            let there = nodes.iter().any(|n| n.id == e.id);
            if there || !e.fresh { let e = t.edit.take().filter(|_| there); out.renamed = e.and_then(Edit::finished) }
        }
        if let Some(id) = toggle && !t.open.remove(&id) { t.open.insert(id); }
        if let (Some(i), Some(kind)) = (lift, kind) {
            let n = &nodes[i];
            if !t.selected.contains(&n.id) { out.changed |= t.click(n.id, nodes, &vis, Modifiers::NONE, false) }
            // What is inside travels with it, so only the outermost of the selected rows are held.
            let (mut ids, mut inside) = (Vec::new(), None::<usize>);
            for n in nodes {
                if inside.is_some_and(|d| n.depth > d) { continue }
                inside = None;
                if t.selected.contains(&n.id) { ids.push(n.id); inside = Some(n.depth) }
            }
            drag::lift(ui.ctx(), Held::new(kind, ids, &n.label, n.icon));
        }
        if let (Some(accept), Some(h)) = (&mut accept, &carried) && !vis.is_empty() { Self::land(t, nodes, &vis, ui, area, me, h, accept, &mut out) }
        t.rows.bar(ui, area, vis.len(), z.row);
        out.whole = Some(whole);
        out
    }

    /// The field in the row. `Some(true)`: finished; `Some(false)`: left with Escape.
    fn write(ui: &mut Ui, area: Rect, place: Rect, me: Id, e: &mut Edit, label: &str) -> Option<bool> {
        let mut sub = ui.new_child(egui::UiBuilder::new().id_salt(("rename", e.id)).max_rect(place));
        sub.shrink_clip_rect(area);
        sub.spacing_mut().interact_size.y = place.height();
        let r = sub.put(place, egui::TextEdit::singleline(&mut e.text).font(body()).margin(egui::Margin::symmetric(4, 1)).align(egui::Align2::LEFT_CENTER).desired_width(place.width() - 8.0));
        r.ctx.accesskit_node_builder(r.id, |b| b.set_label(format!("Name of {label}")));
        if std::mem::take(&mut e.fresh) {
            r.request_focus();
            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(e.text.chars().count()))));
            st.store(ui.ctx(), r.id);
            return None;
        }
        if r.lost_focus() {
            let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            // The keyboard goes back to the tree, except when somebody clicked something else.
            if enter || esc { ui.memory_mut(|m| m.request_focus(me)) }
            return Some(!esc);
        }
        // The page was away for a moment (it read the project again): go on writing.
        if !r.has_focus() { r.request_focus() }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn land(t: &mut Tree, nodes: &[Node], vis: &[usize], ui: &mut Ui, area: Rect, me: Id, h: &Arc<Held>, accept: &mut Accept<'a>, out: &mut TreeOut) {
        // Held somewhere else: nobody is asked whether it may land here.
        if !ui.rect_contains_pointer(area) { return }
        let (c, z) = (colors(), sizes());
        let Some(p) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let y = (p.y.clamp(area.top(), area.bottom() - 1.0) - area.top() + t.rows.offset) / z.row;
        let row = (y as usize).min(vis.len() - 1);
        let i = vis[row];
        let n = &nodes[i];
        let kids = nodes.get(i + 1).is_some_and(|k| k.depth > n.depth);
        let open = kids && t.open.contains(&n.id);
        if kids && !open && drag::rests_on(ui, me.with(("open", n.id)), Rect::from_min_size(pos2(area.left(), t.rows.top(area, row, z.row)), vec2(area.width(), z.row))) { t.open.insert(n.id); }
        // Upper edge: before. Lower edge: after. The body of something that holds things: inside.
        let part = y - row as f32;
        let below = if open { Place::Before(nodes[i + 1].id) } else { Place::After(n.id) };
        let by_edge = if part < 0.5 { Place::Before(n.id) } else { below };
        let first = if (n.holds || kids) && (0.27..0.73).contains(&part) { Place::Into(n.id) } else { by_edge };
        // A place that is refused gives way to the next sensible one on the same row.
        let tries = if n.holds || kids { vec![first, Place::Into(n.id), by_edge] } else { vec![first, below, Place::Before(n.id)] };
        let to = tries.iter().copied().find(|&p| accept(h, p).is_ok()).unwrap_or(first);
        let Some(o) = drag::over(ui, area, |h| accept(h, to)) else { return };
        let ink = if o.ok { c.accent } else { c.danger };
        let painter = ui.painter_at(area);
        let line = |row: usize, depth: usize, lower: bool| {
            let y = t.rows.top(area, row, z.row) + if lower { z.row } else { 0.0 };
            let x = area.left() + LEFT + depth as f32 * STEP + 8.0;
            painter.hline(x..=area.right() - 14.0, y, Stroke::new(2.0, ink));
            painter.circle(pos2(x, y), 3.0, c.pane, Stroke::new(2.0, ink));
        };
        match to {
            Place::Into(_) => {
                let r = Rect::from_min_size(pos2(area.left(), t.rows.top(area, row, z.row)), vec2(area.width(), z.row)).shrink2(vec2(3.0, 1.0));
                if o.ok { painter.rect_filled(r, CornerRadius::same(4), c.accent_soft); }
                painter.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.5, ink), StrokeKind::Inside);
            }
            Place::Before(id) if id != n.id => line(row, n.depth + 1, true),
            Place::Before(_) => line(row, n.depth, false),
            Place::After(_) => line(row, n.depth, true),
        }
        if o.dropped { if let Place::Into(id) = to { t.open.insert(id); } out.dropped = Some(Dropped { held: o.held, to, copy: o.copy }) }
    }

    fn keys(t: &mut Tree, nodes: &[Node], vis: &[usize], ui: &Ui, me: Id, multi: bool, out: &mut TreeOut) {
        ui.memory_mut(|m| m.set_focus_lock_filter(me, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        if vis.is_empty() { return }
        let at = t.cursor.and_then(|id| vis.iter().position(|&i| nodes[i].id == id));
        let page = 12;
        let last = vis.len() - 1;
        let pressed = |k| ui.input(|i| i.key_pressed(k) && !i.modifiers.alt && !i.modifiers.command);
        let mut go = None;
        let here = at.unwrap_or(0);
        if pressed(Key::ArrowDown) { go = Some(at.map_or(0, |a| (a + 1).min(last))) }
        if pressed(Key::ArrowUp) { go = Some(here.saturating_sub(1)) }
        if pressed(Key::PageDown) { go = Some((here + page).min(last)) }
        if pressed(Key::PageUp) { go = Some(here.saturating_sub(page)) }
        if pressed(Key::Home) { go = Some(0) }
        if pressed(Key::End) { go = Some(last) }
        if let Some(a) = at {
            let n = &nodes[vis[a]];
            let kids = nodes.get(vis[a] + 1).is_some_and(|k| k.depth > n.depth);
            if pressed(Key::ArrowRight) { if kids && !t.open.contains(&n.id) { t.open.insert(n.id); } else if kids { go = Some((a + 1).min(last)) } }
            if pressed(Key::ArrowLeft) && !t.open.remove(&n.id) { go = vis[..a].iter().rposition(|&i| nodes[i].depth < n.depth) }
            if pressed(Key::Enter) { (out.activated, out.entered) = (Some(n.id), true) }
        }
        // Type the first letters of a name to go to it.
        let now = ui.input(|i| i.time);
        let text: String = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(s) = e { Some(s.as_str()) } else { None }).collect());
        if !text.trim().is_empty() || (!text.is_empty() && !t.typed.0.is_empty() && now - t.typed.1 < 0.9) {
            if now - t.typed.1 > 0.9 { t.typed.0.clear() }
            t.typed.0.push_str(&text.to_lowercase()); t.typed.1 = now;
            let from = if t.typed.0.chars().count() == 1 { here + 1 } else { here };
            go = (0..vis.len()).map(|k| (from + k) % vis.len()).find(|&k| nodes[vis[k]].label.to_lowercase().starts_with(&t.typed.0)).or(go);
        }
        if multi && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) { t.selected = vis.iter().map(|&i| nodes[i].id).collect(); out.changed = true }
        if let Some(row) = go {
            let m = ui.input(|i| if i.modifiers.shift { Modifiers::SHIFT } else { Modifiers::NONE });
            out.changed |= t.click(nodes[vis[row]].id, nodes, vis, m, multi);
            t.rows.reveal(row);
        }
    }
}

/// The id of a row's widget.
fn row_id(tree: Id, id: i64) -> Id { tree.with(("row", id)) }

/// Text on one line, cut with an ellipsis, with the found words marked.
pub(crate) fn marked(text: &str, find: &str, font: FontId, ink: Color32, width: f32) -> LayoutJob {
    let mut job = LayoutJob { wrap: TextWrapping::truncate_at_width(width.max(10.0)), ..Default::default() };
    let plain = TextFormat { font_id: font.clone(), color: ink, ..Default::default() };
    let find = find.trim();
    let low = text.to_lowercase();
    // Lower case can change the length of some letters; then nothing is marked.
    if find.is_empty() || low.len() != text.len() { job.append(text, 0.0, plain); return job }
    let mut hits: Vec<(usize, usize)> = find.to_lowercase().split_whitespace().flat_map(|w| low.match_indices(w).map(|(i, m)| (i, i + m.len())).collect::<Vec<_>>()).collect();
    hits.sort_unstable();
    let mark = TextFormat { background: colors().mark, ..plain.clone() };
    let mut at = 0;
    for (a, b) in hits {
        if b <= at || !text.is_char_boundary(a.max(at)) || !text.is_char_boundary(b) { continue }
        let a = a.max(at);
        if a > at { job.append(&text[at..a], 0.0, plain.clone()) }
        job.append(&text[a..b], 0.0, mark.clone());
        at = b;
    }
    if at < text.len() { job.append(&text[at..], 0.0, plain) }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_a_device_by_its_room_and_name() {
        let n = |id, depth, name: &str| Node::new(id, depth, name, Icon::None);
        let nodes = [n(1, 0, "Kitchen"), n(2, 1, "Keypad"), n(3, 1, "Cans"), n(4, 0, "Entry"), n(5, 1, "Keypad")];
        let seen = |f: &str| Tree { filter: f.into(), ..Default::default() }.visible(&nodes).into_iter().map(|i| nodes[i].id).collect::<Vec<_>>();
        assert_eq!(seen("kitchen keypad"), [1, 2]);
        assert_eq!(seen("Keypad"), [1, 2, 4, 5]);
        assert_eq!(seen("kitchen"), [1]);
        assert!(seen("kitchen entry").is_empty());
    }
    #[test]
    fn a_search_starts_at_its_best_hit() {
        let n = |id, depth, name: &str| Node::new(id, depth, name, Icon::None);
        let nodes = [n(1, 0, "Guest Room"), n(2, 1, "Mood Light"), n(3, 2, "LIGHT_STATE"), n(4, 0, "Backup"), n(5, 1, "LAST_MESSAGE"), n(6, 0, "Variables"), n(7, 1, "Last Message"), n(8, 0, "Kitchen"), n(9, 1, "Kitchen Cans"), n(10, 1, "Keypad")];
        let best = |f: &str| { let t = Tree { filter: f.into(), ..Default::default() }; let v = t.visible(&nodes); t.best(&nodes, &v).map(|r| nodes[v[r]].id) };
        assert_eq!(best("guest room mood light"), Some(2));
        assert_eq!(best("Last Message"), Some(7));
        assert_eq!(best("kitchen"), Some(8));
        assert_eq!(best("kitchen keypad"), Some(10));
        assert_eq!(best("nothing"), None);
    }
}
