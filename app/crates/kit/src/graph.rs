//! A map: boxes with dots, and lines between the dots. For everybody who would rather see how
//! things hang together than read it in lists.
//!
//! * Pull a line from a dot to another one, or click the one and then the other. Only what fits
//!   lights up, and a box the line rests on opens to show what fits.
//! * Nothing lies on anything: move a box, and the other boxes and the lines slide out of its way
//!   and back again. See [`arrange`].
//! * Point at a line and its whole way lights up, on through the boxes marked `through`.
//! * The wheel goes closer and farther, dragging the ground or two fingers move the map. All of it
//!   works while a line is being pulled, too.
//! * With [`Map::tree`] it is a script: what hangs on a dot stands to the right of it in the order it
//!   runs, each on a short line from the one above it, and a box in the hand opens a gap where it would land. See [`tree`].
//!
//! The page builds a [`Map`], shows it with [`Graph::show`] and does what the [`Event`]s say.
pub mod arrange;
pub mod tree;

use crate::icon::Icon;
use crate::theme::{colors, medium, semibold, sizes};
use arrange::{LANE, Link, back, detour, settle, way_back};
use egui::text::{LayoutJob, TextWrapping};
use egui::{Color32, CornerRadius, CursorIcon, FontFamily, FontId, Key, Mesh, Painter, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A place on a box where lines end. `out`: on the right side, where things leave.
#[derive(Clone, Debug, Default)]
pub struct Dot { pub key: i64, pub name: String, pub tip: String, pub out: bool, pub color: Color32, pub on: bool }
#[derive(Clone, Debug, Default)]
pub struct Card {
    pub id: i64, pub title: String, pub sub: String, pub icon: Icon, pub dots: Vec<Dot>,
    /// Other words the search finds this box by, besides what is written on it: "watch" for a Video End-Point.
    pub also: String,
    /// With one dot on a side its name is not worth a row.
    pub slim: bool,
    /// Dots that are not shown, and whether the rest of them is.
    pub more: usize, pub open: bool,
    /// What comes in at one side goes out at the other: a line lights up on through it.
    pub through: bool,
    /// In a tree: rows under the title.
    pub text: Vec<String>,
    /// In a tree: switched off.
    pub off: bool,
    /// In a tree: only a remark, drawn lighter than what is done.
    pub quiet: bool,
    /// In a tree: an empty frame. The page puts something there itself, at [`Graph::spot_of`].
    pub hole: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Wire {
    pub from: i64, pub to: i64, pub color: Color32,
    /// Lines of one group belong together: a way goes on from one to the next.
    pub group: u8,
    /// Cut: nothing goes this way.
    pub off: bool,
}
#[derive(Default, Debug)]
pub struct Map {
    pub cards: Vec<Card>, pub wires: Vec<Wire>,
    /// Dots that could be joined, from and to: their boxes are placed as if they were.
    pub near: Vec<(i64, i64)>,
    /// A script and not a wiring map: one line goes into every box, and the lines of a dot run from
    /// top to bottom. Dots without a name sit beside the title.
    pub tree: bool,
}
impl Map { fn wide(&self) -> f32 { if self.tree { tree::WIDE } else { WIDE } } }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Spot { Ground, Card(i64), Dot(i64), Wire(i64, i64) }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    /// A line is being pulled from this dot: answer with [`Graph::fits`].
    Pull(i64),
    /// Join these two dots. The page says so when they do not fit.
    Join(i64, i64),
    /// The line was let go on this box, on none of its dots.
    Onto(i64, i64),
    /// The line was let go in the open.
    Loose(i64),
    /// Show or hide the free dots of this box.
    Unfold(i64),
    /// Double-clicked.
    Open(Spot),
    /// In a tree: this box, or a new one, belongs on this dot now, after so many others.
    Hang(Option<i64>, i64, usize),
    /// Something else is selected.
    Picked,
}

const WIDE: f32 = 260.0;
const HEAD: f32 = 42.0;
const ROW: f32 = 21.0;
const FOOT: f32 = 7.0;
/// More of them do not help while a line is being pulled.
const OFFERED: usize = 12;

struct Put { dot: Dot, y: f32 }
struct Laid { id: i64, high: f32, slim: bool, both: bool, dots: Vec<Put>, head: f32, rows: Vec<tree::Row> }
fn lay(card: &Card, extra: &[Dot]) -> Laid {
    let count = |out| card.dots.iter().chain(extra).filter(|d| d.out == out).count();
    let (ins, outs) = (count(false), count(true));
    let slim = card.slim && ins <= 1 && outs <= 1;
    let mut n = [0usize; 2];
    let dots = card.dots.iter().chain(extra).map(|d| { let k = &mut n[d.out as usize]; *k += 1; Put { dot: d.clone(), y: if slim { HEAD / 2.0 } else { HEAD + ROW * (*k as f32 - 0.5) } } }).collect();
    Laid { id: card.id, high: if slim || ins + outs == 0 { HEAD } else { HEAD + ROW * ins.max(outs) as f32 + FOOT }, slim, both: ins > 0 && outs > 0, dots, head: HEAD, rows: vec![] }
}

#[derive(Clone, Copy)]
struct Body { home: Pos2, at: Pos2, high: f32, seen: f32 }
/// Where a line passes one column.
struct Way { wire: (i64, i64), x0: f32, x1: f32, home: f32, at: f32 }
#[derive(Clone, Copy)]
struct Cam { at: Pos2, zoom: f32 }
impl Default for Cam { fn default() -> Self { Cam { at: Pos2::ZERO, zoom: 1.0 } } }
impl Cam {
    fn screen(&self, area: Rect, p: Pos2) -> Pos2 { area.center() + (p - self.at) * self.zoom }
    fn map(&self, area: Rect, p: Pos2) -> Pos2 { self.at + (p - area.center()) / self.zoom }
    fn rect(&self, area: Rect, r: Rect) -> Rect { Rect::from_min_max(self.screen(area, r.min), self.screen(area, r.max)) }
}
struct Pull {
    from: i64, out: bool, color: Color32,
    /// Begun with a click: the next click ends it.
    sticky: bool,
    /// What fits, box by box. Unknown until the page has said so.
    fits: HashMap<i64, Vec<Dot>>, keys: HashSet<i64>,
    /// The box the line is on, since when; the one that is open for it.
    over: Option<(i64, f64)>, open: Option<i64>, snap: Option<i64>,
}

#[derive(Default)]
pub struct Graph {
    pub selected: Option<Spot>,
    /// Boxes without these words fade.
    pub find: String,
    map: Rc<Map>, picture: Option<u64>,
    laid: Vec<Laid>, index: HashMap<i64, usize>, dots: HashMap<i64, (usize, usize)>,
    /// The boxes at both ends of every line.
    ends: Vec<Option<(usize, usize)>>,
    body: HashMap<i64, Body>, lanes: Vec<Way>,
    cam: Cam, goal: Option<Cam>, wheel: crate::pan::Wheel,
    pull: Option<Pull>, held: Option<(i64, Vec2)>,
    hover: Option<Spot>, menu: Option<Spot>,
    lit: HashSet<usize>, dim: f32,
    /// A box was put somewhere by hand: from then on only the hand arranges anew.
    moved: bool,
    /// The place on the screen, and the size of writing the rows were made for.
    area: Option<Rect>, font: f32,
    rows: Vec<Vec<tree::Row>>,
    /// In a tree: what is about to hang where, the gap for it, and what comes along in the hand.
    hang: Option<tree::Hang>, gap: Option<Rect>, along: HashSet<usize>,
    /// In a tree: the box that runs just before this one on the same dot. Its line comes from there and not from the dot.
    above: Vec<Option<usize>>,
    /// In a tree: something the page itself has in hand is held here.
    pub offer: Option<Pos2>,
}

impl Graph {
    /// Arrange everything again, forgetting what was moved by hand.
    pub fn tidy(&mut self) { self.picture = None }
    /// Everything in view.
    pub fn fit(&mut self, view: Vec2) { self.goal = Some(self.whole(view, 0.15)) }
    pub fn zoom_by(&mut self, f: f32) { let now = self.goal.unwrap_or(self.cam); self.goal = Some(Cam { at: now.at, zoom: (now.zoom * f).clamp(0.15, 2.5) }) }
    pub fn zoom(&self) -> f32 { self.cam.zoom }
    /// Bring a box into the middle and select it.
    pub fn go_to(&mut self, card: i64) {
        if let Some(b) = self.body.get(&card) { self.goal = Some(Cam { at: b.home + vec2(self.map.wide(), b.high) / 2.0, zoom: self.cam.zoom.max(0.85) }); self.selected = Some(Spot::Card(card)) }
    }
    pub fn has(&self, card: i64) -> bool { self.index.contains_key(&card) }
    /// Answer to [`Event::Pull`]: the dots that take this line, box by box.
    pub fn fits(&mut self, all: HashMap<i64, Vec<Dot>>) { if let Some(p) = &mut self.pull { p.keys = all.values().flatten().map(|d| d.key).collect(); p.fits = all } }
    /// The dot a line is being pulled from.
    pub fn pulling(&self) -> Option<i64> { self.pull.as_ref().map(|p| p.from) }
    pub fn let_go(&mut self) { self.pull = None; self.lay() }
    /// What the pointer is on, else what is selected.
    pub fn about(&self) -> Option<Spot> { self.hover.or(self.selected) }
    /// The boxes that have these words, from left to right.
    pub fn found(&self) -> Vec<i64> {
        let mut v: Vec<(f32, f32, i64)> = (0..self.laid.len()).filter(|i| self.says(*i)).map(|i| { let p = self.body[&self.laid[i].id].home; (p.y, p.x, self.laid[i].id) }).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        v.into_iter().map(|x| x.2).collect()
    }
    fn says(&self, i: usize) -> bool {
        let c = &self.map.cards[i];
        let t = format!("{} {} {} {} {}", c.title, c.sub, c.also, c.text.join(" "), c.dots.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(" ")).to_lowercase();
        self.find.to_lowercase().split_whitespace().all(|w| t.contains(w))
    }

    // ------------------------------------------------------------ places
    fn whole(&self, view: Vec2, least: f32) -> Cam {
        let mut r = Rect::NOTHING;
        for l in &self.laid { let b = &self.body[&l.id]; r |= Rect::from_min_size(b.home, vec2(self.map.wide(), l.high)) }
        if !r.is_positive() { return Cam::default() }
        // A line that turns round runs outside the boxes: it belongs to the picture too.
        if !self.map.tree { for w in &self.map.wires { for p in self.path((w.from, w.to), true).into_iter().flatten() { r.extend_with(p) } } }
        let room = view - vec2(56.0, 48.0);
        let zoom = (room.x / r.width()).min(room.y / r.height()).clamp(least, 1.0);
        // A script begins at the upper left, like a page, and grows to the right and down.
        if self.map.tree { return Cam { at: r.min + (view / 2.0 - vec2(28.0, 24.0)) / zoom, zoom } }
        // Too big to be read at once: begin at the upper left.
        let along = |from: f32, size: f32, room: f32| if size * zoom > room + 1.0 { from + room / 2.0 / zoom } else { from + size / 2.0 };
        Cam { at: pos2(along(r.left(), r.width(), room.x), along(r.top(), r.height(), room.y)), zoom }
    }
    /// The boxes and their dots, with what a pulled line has opened.
    fn lay(&mut self) {
        let (map, pull) = (self.map.clone(), self.pull.as_ref());
        self.laid = map.cards.iter().enumerate().map(|(i, c)| {
            if map.tree { return tree::lay(c, self.rows.get(i).cloned().unwrap_or_default()) }
            let extra: Vec<Dot> = match pull { Some(p) if p.open == Some(c.id) => p.fits.get(&c.id).into_iter().flatten().filter(|d| !c.dots.iter().any(|h| h.key == d.key)).take(OFFERED).cloned().collect(), _ => vec![] };
            lay(c, &extra)
        }).collect();
        self.index = self.laid.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
        self.dots = self.laid.iter().enumerate().flat_map(|(i, l)| l.dots.iter().enumerate().map(move |(k, d)| (d.dot.key, (i, k)))).collect();
        self.ends = map.wires.iter().map(|w| Some((self.dots.get(&w.from)?.0, self.dots.get(&w.to)?.0))).collect();
    }
    fn home(&self, i: usize) -> Rect { let l = &self.laid[i]; Rect::from_min_size(self.body[&l.id].home, vec2(self.map.wide(), l.high)) }
    fn rect(&self, i: usize) -> Rect { let b = &self.body[&self.laid[i].id]; Rect::from_min_size(b.at, vec2(self.map.wide(), b.high)) }
    /// Boxes first, in the order of `laid`, then the lanes.
    fn items(&self) -> Vec<(Rect, bool)> {
        (0..self.laid.len()).map(|i| (self.home(i), false)).chain(self.lanes.iter().map(|w| (Rect::from_min_max(pos2(w.x0, w.home - LANE / 2.0), pos2(w.x1, w.home + LANE / 2.0)), true))).collect()
    }
    fn keep(&mut self, items: &[(Rect, bool)]) {
        for (l, r) in self.laid.iter().zip(items) { if let Some(b) = self.body.get_mut(&l.id) { b.home = r.0.min } }
        for (w, r) in self.lanes.iter_mut().zip(&items[self.laid.len()..]) { w.home = r.0.center().y }
    }
    /// A dot in the map, where it is now or where it belongs.
    fn dot(&self, key: i64, home: bool) -> Option<Pos2> {
        let (i, k) = *self.dots.get(&key)?;
        let d = &self.laid[i].dots[k];
        let r = if home { self.home(i) } else { self.rect(i) };
        if self.on_top(i, d) { return Some(r.left_top() + vec2(tree::DROP, 0.0)) }
        Some(pos2(if d.dot.out { r.right() } else { r.left() }, r.top() + d.y.min(r.height() - 4.0)))
    }
    /// The line of this dot comes in from above.
    fn on_top(&self, i: usize, d: &Put) -> bool { self.map.tree && !d.dot.out && self.above.get(i).is_some_and(Option::is_some) }

    /// Another picture: everything finds its place anew.
    fn start(&mut self, map: &Rc<Map>, view: Vec2) {
        self.map = map.clone();
        (self.pull, self.held, self.moved) = (None, None, false);
        self.lay();
        if map.tree { return self.plant(view, true) }
        let size: Vec<Vec2> = self.laid.iter().map(|l| vec2(WIDE, l.high)).collect();
        let mut which = vec![];
        let links: Vec<Link> = map.wires.iter().map(|w| (w.from, w.to, true)).chain(map.near.iter().map(|n| (n.0, n.1, false))).filter_map(|(from, to, line)| {
            let ((a, i), (b, k)) = (*self.dots.get(&from)?, *self.dots.get(&to)?);
            which.push(line.then_some((from, to)));
            Some(Link { from: a, out: self.laid[a].dots[i].y, to: b, into: self.laid[b].dots[k].y })
        }).collect();
        let plan = arrange::arrange(&size, &links, view - vec2(56.0, 48.0));
        let old = std::mem::take(&mut self.body);
        self.body = self.laid.iter().zip(&plan.at).map(|(l, &home)| (l.id, old.get(&l.id).map_or(Body { home, at: home, high: l.high, seen: 0.0 }, |b| Body { home, ..*b }))).collect();
        self.lanes = plan.lanes.iter().filter_map(|l| Some(Way { wire: which[l.link]?, x0: l.x0, x1: l.x1, home: l.y, at: l.y })).collect();
        let cam = self.whole(view, 0.5);
        if old.is_empty() { self.cam = cam } else { self.goal = Some(cam) }
        self.forget();
    }
    /// The same picture after a change: what was there stays where it is, also when a new line has
    /// to turn round.
    fn follow(&mut self, map: &Rc<Map>, view: Vec2) {
        let had: HashSet<(i64, i64)> = self.map.wires.iter().map(|w| (w.from, w.to)).collect();
        self.map = map.clone();
        self.lay();
        let ids: HashSet<i64> = self.laid.iter().map(|l| l.id).collect();
        self.body.retain(|id, _| ids.contains(id));
        if map.tree { return self.plant(view, false) }
        let new: Vec<usize> = (0..self.laid.len()).filter(|i| !self.body.contains_key(&self.laid[*i].id)).collect();
        for &i in &new {
            // Next to what it is joined to, else below everything.
            let mate = map.wires.iter().zip(&self.ends).find_map(|(w, e)| { let (a, b) = (*e)?; if a == i && self.body.contains_key(&self.laid[b].id) { Some((b, w, true)) } else if b == i && self.body.contains_key(&self.laid[a].id) { Some((a, w, false)) } else { None } });
            let home = match mate {
                Some((m, w, before)) => { let (r, mine, theirs) = (self.home(m), if before { w.from } else { w.to }, if before { w.to } else { w.from }); let y = |k: i64| self.dots.get(&k).map_or(0.0, |(c, d)| self.laid[*c].dots[*d].y); pos2(if before { r.left() - WIDE - 90.0 } else { r.right() + 90.0 }, r.top() + y(theirs) - y(mine)) }
                None => pos2(0.0, self.body.values().map(|b| b.home.y + b.high).fold(0.0, f32::max) + arrange::GAP),
            };
            self.body.insert(self.laid[i].id, Body { home, at: home, high: self.laid[i].high, seen: 0.0 });
        }
        let now: HashSet<(i64, i64)> = map.wires.iter().map(|w| (w.from, w.to)).collect();
        self.lanes.retain(|w| now.contains(&w.wire));
        let mut items = self.items();
        for i in new { settle(&mut items, Some(i)) }
        settle(&mut items, None);
        self.keep(&items);
        let fresh: Vec<(i64, i64)> = now.difference(&had).copied().collect();
        self.route(&fresh);
        self.forget();
    }
    fn forget(&mut self) {
        let there = |s: &Spot| match s { Spot::Ground => true, Spot::Card(c) => self.index.contains_key(c), Spot::Dot(k) => self.dots.contains_key(k), Spot::Wire(a, b) => self.map.wires.iter().any(|w| (w.from, w.to) == (*a, *b)) };
        (self.selected, self.hover, self.menu) = (self.selected.filter(there), self.hover.filter(there), self.menu.filter(there));
        self.lit.clear();
    }
    /// New ways for these lines, round the boxes between their ends. The line finds the nearest free level: nothing
    /// that stands there moves for it, so taking it away again leaves the picture as it was.
    fn route(&mut self, wires: &[(i64, i64)]) {
        self.lanes.retain(|w| !wires.contains(&w.wire));
        for &(a, b) in wires {
            let (Some(p), Some(q), Some(&(from, _)), Some(&(to, _))) = (self.dot(a, true), self.dot(b, true), self.dots.get(&a), self.dots.get(&b)) else { continue };
            let boxes: Vec<Rect> = (0..self.laid.len()).filter(|i| *i != from && *i != to).map(|i| self.home(i)).collect();
            let ways = if from == to { vec![] } else if back(p, q) { vec![way_back(self.home(from), self.home(to), p, q)] } else { detour(&boxes, p, q) };
            for (x0, x1, y) in ways {
                let y = arrange::free_level(&self.items(), x0, x1, y);
                self.lanes.push(Way { wire: (a, b), x0, x1, home: y, at: y });
            }
        }
    }

    // ------------------------------------------------------------ the way of a line
    fn course(&self, wire: (i64, i64)) -> Option<Vec<Pos2>> {
        if self.map.tree { return self.rail(wire) }
        self.path(wire, false)
    }
    /// The same in a wiring map, as it is now or, with `home`, as it will be when everything has come to its place.
    fn path(&self, wire: (i64, i64), home: bool) -> Option<Vec<Pos2>> {
        let (a, b) = (self.dot(wire.0, home)?, self.dot(wire.1, home)?);
        let back = back(a, b);
        let mut ways: Vec<&Way> = self.lanes.iter().filter(|w| w.wire == wire && (back || w.x0 > a.x - 4.0 && w.x1 < b.x + 4.0)).collect();
        ways.sort_by(|p, q| if back { q.x0.total_cmp(&p.x0) } else { p.x0.total_cmp(&q.x0) });
        let mut out = vec![a];
        let (mut at, mut dir) = (a, 1.0);
        for w in ways {
            let (x, end, d) = if back { (w.x1, w.x0, -1.0) } else { (w.x0, w.x1, 1.0) };
            let y = if home { w.home } else { w.at };
            bend(&mut out, at, dir, pos2(x, y), d, if d == dir { f32::INFINITY } else { self.beside(at, y, dir, home) });
            at = pos2(end, y);
            out.push(at);
            dir = d;
        }
        bend(&mut out, at, dir, b, 1.0, if dir == 1.0 { f32::INFINITY } else { self.beside(b, at.y, dir, home) });
        Some(out)
    }
    /// How much room a line has to turn round beside `p` on its way to the level `y`, before it runs over another box.
    fn beside(&self, p: Pos2, y: f32, dir: f32, home: bool) -> f32 {
        let (top, low) = (p.y.min(y), p.y.max(y));
        (0..self.laid.len()).map(|i| if home { self.home(i) } else { self.rect(i) }).filter(|r| r.top() < low && r.bottom() > top)
            .map(|r| if dir > 0.0 { r.left() - p.x } else { p.x - r.right() }).filter(|d| *d > 1.0).fold(f32::INFINITY, f32::min)
    }
    /// The lines that belong to the whole way through this spot.
    fn trace(&self, spot: Spot) -> HashSet<usize> {
        // Where to go on: a box, and the group to stay in. The first box of all takes every group.
        let mut set = HashSet::new();
        let (mut up, mut down): (Vec<(usize, Option<u8>)>, Vec<(usize, Option<u8>)>) = (vec![], vec![]);
        match spot {
            Spot::Ground => {}
            Spot::Card(c) => if let Some(&i) = self.index.get(&c) { up.push((i, None)); down.push((i, None)) },
            Spot::Wire(..) | Spot::Dot(_) => for (n, w) in self.map.wires.iter().enumerate() {
                let mine = match spot { Spot::Wire(a, b) => (w.from, w.to) == (a, b), Spot::Dot(k) => w.from == k || w.to == k, _ => false };
                if mine && let Some((f, t)) = self.ends[n] { set.insert(n); up.push((f, Some(w.group))); down.push((t, Some(w.group))) }
            },
        }
        // In a script only what leads here: everything after an event would be all of it.
        if self.map.tree { down.clear() }
        for (mut todo, ahead) in [(up, false), (down, true)] {
            let mut been = HashSet::new();
            while let Some((c, group)) = todo.pop() {
                if !been.insert((c, group)) || group.is_some() && !self.map.cards[c].through { continue }
                for (n, e) in self.ends.iter().enumerate() {
                    let (Some((f, t)), w) = (e, &self.map.wires[n]) else { continue };
                    let (here, there) = if ahead { (*f, *t) } else { (*t, *f) };
                    if here == c && group.is_none_or(|g| g == w.group) { set.insert(n); todo.push((there, Some(w.group))) }
                }
            }
        }
        // In a script what runs before it on the same dot leads here too: the way comes down through it.
        if self.map.tree && !matches!(spot, Spot::Dot(_)) {
            let last: HashMap<i64, usize> = set.iter().fold(HashMap::new(), |mut m, n| { let k = m.entry(self.map.wires[*n].from).or_insert(*n); *k = (*k).max(*n); m });
            set.extend(self.map.wires.iter().enumerate().filter(|(n, w)| last.get(&w.from).is_some_and(|l| n < l)).map(|(n, _)| n));
        }
        set
    }
    /// The whole way through this spot, from left to right.
    pub fn way(&self, spot: Spot) -> Vec<(i64, i64)> {
        let mut v: Vec<(f32, (i64, i64))> = self.trace(spot).into_iter().filter_map(|n| { let w = &self.map.wires[n]; Some((self.dot(w.from, true)?.x, (w.from, w.to))) }).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|x| x.1).collect()
    }

    // ------------------------------------------------------------ hands
    fn zoom_at(&mut self, area: Rect, p: Pos2, f: f32) {
        let under = self.cam.map(area, p);
        self.cam.zoom = (self.cam.zoom * f).clamp(0.15, 2.5);
        self.cam.at = under - (p - area.center()) / self.cam.zoom;
        self.goal = None;
    }
    fn steer(&mut self, ui: &Ui, area: Rect, ground: &Response, dt: f32) {
        let busy = self.held.is_some() || self.pull.as_ref().is_some_and(|p| !p.sticky);
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if let Some(p) = pointer.filter(|_| ui.rect_contains_pointer(area) || busy) {
            let (slide, f) = self.wheel.turn(ui, area, busy);
            if (f - 1.0).abs() > 1e-4 { self.zoom_at(area, p, f) }
            if slide != Vec2::ZERO { self.cam.at -= slide / self.cam.zoom; self.goal = None }
            if busy {
                // With something in hand the map comes along at its edges.
                let by = crate::pan::edge(ui, area);
                if by != Vec2::ZERO { self.cam.at += by / self.cam.zoom; self.goal = None }
            }
        }
        if ground.dragged() { self.cam.at -= ground.drag_delta() / self.cam.zoom; self.goal = None; ui.ctx().set_cursor_icon(CursorIcon::Grabbing) }
        if let Some(g) = self.goal {
            let k = 1.0 - (-dt * 11.0).exp();
            self.cam.at += (g.at - self.cam.at) * k;
            self.cam.zoom *= (g.zoom / self.cam.zoom).powf(k);
            if (g.at - self.cam.at).length() * self.cam.zoom < 0.4 && (g.zoom / self.cam.zoom - 1.0).abs() < 0.002 { self.cam = g; self.goal = None }
            ui.ctx().request_repaint();
        }
    }
    /// Everything moves towards its place; what is held is where the hand is.
    fn glide(&mut self, ui: &Ui, area: Rect, dt: f32) {
        let mut items = self.items();
        let held = self.held.and_then(|(id, grab)| Some((*self.index.get(&id)?, id, grab)));
        if let (Some((i, _, grab)), Some(p)) = (held, ui.input(|i| i.pointer.latest_pos())) {
            items[i].0 = Rect::from_min_size(self.cam.map(area, p) - grab, items[i].0.size());
            settle(&mut items, Some(i));
        } else if self.pull.as_ref().is_some_and(|p| p.open.is_some()) { settle(&mut items, None) }
        if let Some((i, id, _)) = held && !ui.input(|i| i.pointer.primary_down()) {
            (self.held, self.moved) = (None, true);
            self.keep(&items);
            if let Some(b) = self.body.get_mut(&id) { b.at = items[i].0.min }
            let mine: Vec<(i64, i64)> = self.map.wires.iter().zip(&self.ends).filter(|(_, e)| e.is_some_and(|(a, b)| a == i || b == i)).map(|(w, _)| (w.from, w.to)).collect();
            self.route(&mine);
            items = self.items();
        }
        let k = 1.0 - (-dt * 15.0).exp();
        let mut moving = false;
        let mut near = |at: &mut f32, to: f32, k: f32, least: f32| { *at += (to - *at) * k; if (to - *at).abs() < least { *at = to } else { moving = true } };
        for (i, l) in self.laid.iter().enumerate() {
            let Some(b) = self.body.get_mut(&l.id) else { continue };
            let k = if self.held.is_some_and(|h| h.0 == l.id) { 1.0 } else { k };
            near(&mut b.at.x, items[i].0.left(), k, 0.15);
            near(&mut b.at.y, items[i].0.top(), k, 0.15);
            near(&mut b.high, l.high, k, 0.3);
            near(&mut b.seen, 1.0, k, 0.02);
        }
        for (w, r) in self.lanes.iter_mut().zip(&items[self.laid.len()..]) { near(&mut w.at, r.0.center().y, k, 0.15) }
        if moving { ui.ctx().request_repaint() }
    }

    /// Draw the map and take part in it. The same `picture` keeps everything in its place when the
    /// map changes; another one arranges it anew. `menu` fills the menu of what was right-clicked.
    pub fn show(&mut self, ui: &mut Ui, map: &Rc<Map>, picture: u64, mut menu: impl FnMut(&mut Ui, Spot)) -> Vec<Event> {
        let area = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(area);
        self.area = Some(area);
        let (id, now, dt) = (ui.scope_id().with("map"), ui.input(|i| i.time), ui.input(|i| i.stable_dt).min(0.05));
        let (other, bigger) = (self.picture != Some(picture), map.tree && self.font != sizes().font);
        if other || bigger || !Rc::ptr_eq(&self.map, map) {
            (self.rows, self.font) = (tree::write(ui, map), sizes().font);
            if other { self.start(map, area.size()); self.picture = Some(picture) } else { self.follow(map, area.size()) }
        }
        let mut events = vec![];
        let ground = ui.interact(area, id, Sense::click_and_drag());
        self.steer(ui, area, &ground, dt);
        if map.tree { self.grow(ui, area, dt, &mut events) } else { self.glide(ui, area, dt) }
        let (cam, map) = (self.cam, self.map.clone());
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let inside = pointer.filter(|_| ui.rect_contains_pointer(area));
        let courses: Vec<Option<Vec<Pos2>>> = map.wires.iter().map(|w| Some(self.course((w.from, w.to))?.into_iter().map(|p| cam.screen(area, p)).collect())).collect();

        // What the hands do with boxes and dots.
        let had = self.selected;
        let pulled = self.pull.is_some();
        // While a line is pulled, egui says of nothing else that the pointer is on it.
        let on = |r: &Response| if pulled { r.contains_pointer() } else { r.hovered() };
        let (mut hover, mut lift, mut begin) = (None, None, None);
        for (i, l) in self.laid.iter().enumerate() {
            let r = cam.rect(area, self.rect(i));
            if !r.expand(14.0).intersects(area) { continue }
            let card = &map.cards[i];
            let resp = ui.interact(r.intersect(area), id.with(l.id), Sense::click_and_drag());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &card.title));
            if on(&resp) { hover = Some(Spot::Card(l.id)); if !pulled { ui.ctx().set_cursor_icon(CursorIcon::Grab) } }
            if !pulled {
                if resp.drag_started_by(egui::PointerButton::Primary) && !(map.tree && (card.hole || self.hangs(i).is_none())) && let Some(p) = ui.input(|i| i.pointer.press_origin()) { lift = Some((l.id, cam.map(area, p) - self.rect(i).min)) }
                if resp.clicked() || resp.secondary_clicked() { self.selected = Some(Spot::Card(l.id)) }
                if crate::controls::twice(&resp) { events.push(Event::Open(Spot::Card(l.id))) }
                crate::menu::context(&resp, |ui| menu(ui, Spot::Card(l.id)));
            }
            // A name that does not fit is told whole.
            if !map.tree && !pulled && on(&resp) {
                let font = FontId::new(sizes().font, semibold());
                let room = map.wide() - 38.0 - if card.more > 0 || card.open { 28.0 } else { 10.0 };
                let small = cam.zoom < 0.42;
                if small || matches!(cut(ui.painter(), &card.title, &font, room), Cow::Owned(_)) { resp.on_hover_text(if card.sub.is_empty() { card.title.clone() } else { format!("{}\n{}", card.title, card.sub) }); }
            }
            if cam.zoom < 0.34 { continue }
            if card.more > 0 || card.open {
                let b = Rect::from_center_size(r.right_top() + vec2(-15.0, HEAD / 2.0) * cam.zoom, Vec2::splat(22.0) * cam.zoom);
                let more = ui.interact(b, id.with((l.id, "more")), Sense::click());
                let says = if card.open { "Show less".to_string() } else { format!("Show {} more", card.more) };
                more.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{says}: {}", card.title)));
                if on(&more) { hover = Some(Spot::Card(l.id)) }
                if more.clicked() { events.push(Event::Unfold(l.id)) }
                more.on_hover_text(says).on_hover_cursor(CursorIcon::PointingHand);
            }
            for d in &l.dots {
                let y = r.top() + d.y * cam.zoom;
                if y > r.bottom() + 1.0 { continue }
                let beside = l.slim || map.tree && d.dot.name.is_empty();
                let (w, out) = (if beside { 26.0 } else if l.both || map.tree { map.wide() / 2.0 } else { map.wide() } * cam.zoom, 11.0 * cam.zoom.max(0.7));
                let (x0, x1) = if d.dot.out { (r.right() - w, r.right() + out) } else { (r.left() - out, r.left() + w) };
                let high = if beside { HEAD - 6.0 } else { ROW } * cam.zoom / 2.0;
                let mut row = Rect::from_min_max(pos2(x0, y - high), pos2(x1, y + high));
                if self.on_top(i, d) { row.min.y = r.top() - 7.0 * cam.zoom }
                let resp = ui.interact(row, id.with((l.id, d.dot.key)), Sense::click_and_drag());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{}: {}", card.title, if !d.dot.name.is_empty() { &d.dot.name } else if d.dot.out { "out" } else { "in" })));
                if on(&resp) { hover = Some(Spot::Dot(d.dot.key)); if !pulled { ui.ctx().set_cursor_icon(CursorIcon::Crosshair) } }
                if pulled { continue }
                if resp.drag_started_by(egui::PointerButton::Primary) { begin = Some((d.dot.key, d.dot.out, d.dot.color, false)) }
                if resp.clicked() {
                    if !map.tree { begin = Some((d.dot.key, d.dot.out, d.dot.color, true)); self.selected = Some(Spot::Dot(d.dot.key)) }
                    // A new box: the last one on this dot, or the one before this box.
                    else if d.dot.out { events.push(Event::Hang(None, d.dot.key, map.wires.iter().filter(|w| w.from == d.dot.key).count())) }
                    else if let Some((dot, n)) = self.hangs(i) { events.push(Event::Hang(None, dot, n)) }
                }
                if resp.secondary_clicked() { self.selected = Some(Spot::Dot(d.dot.key)) }
                if crate::controls::twice(&resp) { events.push(Event::Open(Spot::Dot(d.dot.key))) }
                crate::menu::context(&resp, |ui| menu(ui, Spot::Dot(d.dot.key)));
                if !d.dot.tip.is_empty() { resp.on_hover_text(&d.dot.tip); }
            }
        }
        if hover.is_none() && !pulled && !ground.dragged() && let Some(p) = inside.filter(|_| ground.hovered()) {
            let near = courses.iter().zip(&map.wires).filter_map(|(c, w)| Some((away(c.as_ref()?, p), w))).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, w)) = near.filter(|n| n.0 < 7.0) { hover = Some(Spot::Wire(w.from, w.to)); ui.ctx().set_cursor_icon(CursorIcon::PointingHand) }
        }
        if !pulled {
            if ground.clicked() || ground.secondary_clicked() { self.selected = hover }
            if ground.secondary_clicked() { self.menu = Some(hover.unwrap_or(Spot::Ground)) }
            if crate::controls::twice(&ground) && let Some(s) = hover { events.push(Event::Open(s)) }
            let spot = self.menu.unwrap_or(Spot::Ground);
            crate::menu::context(&ground, |ui| menu(ui, spot));
        }
        if let Some(h) = lift { self.held = Some(h) }
        if self.held.is_some() { ui.ctx().set_cursor_icon(CursorIcon::Grabbing) }
        if pulled { self.pulled(ui, area, pointer, hover, now, &mut events) }
        else if let Some((from, out, color, sticky)) = begin {
            self.pull = Some(Pull { from, out, color, sticky, fits: HashMap::new(), keys: HashSet::new(), over: None, open: None, snap: None });
            events.push(Event::Pull(from));
        }
        self.hover = hover;
        if self.selected != had { events.push(Event::Picked) }

        self.paint(ui, area, &map, &courses, pointer, dt);
        events
    }

    /// A line is in hand: what it is on, and what happens when it is let go.
    fn pulled(&mut self, ui: &Ui, area: Rect, pointer: Option<Pos2>, hover: Option<Spot>, now: f64, events: &mut Vec<Event>) {
        let Some(p) = &self.pull else { return };
        if ui.input(|i| i.key_pressed(Key::Escape) || i.pointer.secondary_pressed()) { return self.let_go() }
        let Some(at) = pointer else { return };
        let own = self.dots.get(&p.from).map(|d| self.laid[d.0].id);
        // A dot that fits draws the line to itself.
        let mut snap = p.keys.iter().filter_map(|k| { let d = self.cam.screen(area, self.dot(*k, false)?).distance(at); (d < 26.0 || hover == Some(Spot::Dot(*k))).then_some((if hover == Some(Spot::Dot(*k)) { 0.0 } else { d }, *k)) }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1);
        let card = match hover { Some(Spot::Card(c)) => Some(c), Some(Spot::Dot(k)) => self.dots.get(&k).map(|d| self.laid[d.0].id), _ => None };
        if self.map.tree { snap = snap.or(card.and_then(|c| p.fits.get(&c).filter(|f| f.len() == 1)?.first()).map(|d| d.key)) }
        let over = match (p.over, card) { (Some((c, t)), Some(n)) if c == n => Some((c, t)), (_, Some(n)) => Some((n, now)), _ => None };
        // Resting on a box opens it; leaving it closes it again.
        let open = match over { Some((c, t)) if Some(c) != own && p.fits.contains_key(&c) && now - t > 0.16 => Some(c), Some((c, _)) if p.open == Some(c) => Some(c), Some(_) => None, None if snap.is_some() => p.open, None => None };
        let (from, sticky, was) = (p.from, p.sticky, p.open);
        let done = if sticky { ui.input(|i| i.pointer.primary_clicked()) } else { ui.input(|i| !i.pointer.primary_down()) };
        if let Some(p) = &mut self.pull { (p.over, p.open, p.snap) = (over, open, snap) }
        if open != was && !self.map.tree { self.lay() }
        ui.ctx().request_repaint();
        if self.map.tree && self.pulls(area, from, snap.is_some(), at, done, events) { return self.let_go() }
        if !done { return }
        let to = match (snap, hover) { (Some(k), _) => Some(k), (None, Some(Spot::Dot(k))) => Some(k), _ => None };
        match (to, card) {
            (Some(k), _) if k == from => {}
            (Some(k), _) => events.push(Event::Join(from, k)),
            (None, Some(c)) if Some(c) == own => {}
            (None, Some(c)) => events.push(Event::Onto(from, c)),
            (None, None) if ui.rect_contains_pointer(area) => events.push(Event::Loose(from)),
            _ => {}
        }
        self.let_go();
    }

    // ------------------------------------------------------------ looks
    fn paint(&mut self, ui: &Ui, area: Rect, map: &Map, courses: &[Option<Vec<Pos2>>], pointer: Option<Pos2>, dt: f32) {
        let (c, z) = (colors(), self.cam.zoom);
        let p = ui.painter_at(area);
        // Dots on the ground, so that moving and zooming can be seen.
        let step = 27.0 * z * if z < 0.5 { 4.0 } else { 1.0 };
        let from = self.cam.screen(area, Pos2::ZERO);
        let (mut mesh, ink) = (Mesh::default(), c.line.gamma_multiply(0.55));
        let mut y = area.top() + (from.y - area.top()).rem_euclid(step);
        while y < area.bottom() { let mut x = area.left() + (from.x - area.left()).rem_euclid(step); while x < area.right() { mesh.add_colored_rect(Rect::from_center_size(pos2(x, y), Vec2::splat(1.6)), ink); x += step } y += step }
        p.add(mesh);

        // What is lit: the way of the line under the pointer or of what is selected.
        let spot = if self.pull.is_some() || self.held.is_some() { None } else { match self.hover { Some(s @ (Spot::Wire(..) | Spot::Dot(_))) => Some(s), _ => self.selected } };
        let lit = spot.map(|s| self.trace(s)).unwrap_or_default();
        let shows = !lit.is_empty();
        if shows { self.lit = lit }
        let to = if shows { 1.0 } else { 0.0 };
        self.dim += (to - self.dim) * (1.0 - (-dt * 16.0).exp());
        if (to - self.dim).abs() < 0.01 { self.dim = to; if !shows { self.lit.clear() } } else { ui.ctx().request_repaint() }
        let mut bright: HashSet<usize> = self.lit.iter().filter_map(|n| self.ends[*n]).flat_map(|(a, b)| [a, b]).collect();
        if let Some(Spot::Card(k)) = self.selected && let Some(i) = self.index.get(&k) { bright.insert(*i); }
        let near = match self.hover { Some(Spot::Card(k)) if self.pull.is_none() => self.index.get(&k).copied(), _ => None };

        let words = !self.find.trim().is_empty();
        let said: Vec<bool> = (0..self.laid.len()).map(|i| !words || self.says(i)).collect();
        let wide = (2.0 * z).clamp(1.2, 3.2);
        for strong in [false, true] {
            for (n, course) in courses.iter().enumerate() {
                let Some(pts) = course else { continue };
                if self.lit.contains(&n) != strong || !Rect::from_points(pts).expand(4.0).intersects(area) { continue }
                let seen = self.ends[n].map_or(1.0, |(a, b)| self.body[&self.laid[a].id].seen.min(self.body[&self.laid[b].id].seen));
                let mut ink = map.wires[n].color;
                if map.tree && self.hang.is_some() && let Some((i, k)) = self.dots.get(&self.source((map.wires[n].from, map.wires[n].to))) { ink = self.laid[*i].dots[*k].dot.color }
                if map.wires[n].off {
                    let ink = if strong { c.muted } else { c.faint };
                    p.extend(Shape::dashed_line(pts, Stroke::new(wide * 0.8, ink.gamma_multiply(seen)), 5.0 * z.max(0.6), 5.0 * z.max(0.6)));
                } else if strong {
                    let glow = self.dim * seen;
                    p.line(pts.clone(), Stroke::new(wide + 7.0 * z.clamp(0.6, 1.4), ink.gamma_multiply(0.22 * glow)));
                    p.line(pts.clone(), Stroke::new(wide + 1.2 * self.dim, ink.gamma_multiply(seen)));
                } else {
                    let own = near.is_some_and(|i| self.ends[n].is_some_and(|(a, b)| a == i || b == i));
                    let fade = seen * if self.pull.is_some() && !map.tree { 0.3 } else if self.ends[n].is_some_and(|(a, b)| !said[a] && !said[b]) { 0.25 } else { 1.0 - if map.tree { 0.3 } else { 0.8 } * self.dim };
                    // A dark edge shows which of two crossing lines is on top. In a script none do.
                    if fade > 0.6 && !map.tree { p.line(pts.clone(), Stroke::new(wide + 3.0, c.pane.gamma_multiply(fade))); }
                    p.line(pts.clone(), Stroke::new(if own { wide + 1.0 } else { wide }, ink.gamma_multiply(fade * if own || map.tree { 1.0 } else { 0.85 })));
                }
            }
        }
        // Which way it goes: beads on the lit lines, as long as somebody is there to see them.
        if self.dim > 0.5 && z > 0.3 {
            let (time, idle) = ui.input(|i| (i.time, i.pointer.time_since_last_movement()));
            for n in &self.lit { if let Some(Some(pts)) = courses.get(*n) { beads(&p, pts, time as f32 * 46.0 % 40.0 * z.max(0.6), 40.0 * z.max(0.6), wide * 0.95, c.strong.gamma_multiply(self.dim * 0.9)) } }
            if idle < 5.0 { ui.ctx().request_repaint() }
        }

        if let Some(g) = self.gap { self.paint_gap(&p, self.cam.rect(area, g)) }
        let mut order: Vec<usize> = (0..self.laid.len()).filter(|i| self.cam.rect(area, self.rect(*i)).expand(16.0).intersects(area)).collect();
        let top = |i: &usize| { let id = self.laid[*i].id; self.along.contains(i) || self.held.is_some_and(|h| h.0 == id) || self.pull.as_ref().is_some_and(|p| p.open == Some(id)) };
        order.sort_by_key(top);
        for i in order {
            let id = self.laid[i].id;
            let mut fade = self.body[&id].seen;
            if let Some(q) = &self.pull { if !q.fits.contains_key(&id) && self.dots.get(&q.from).is_none_or(|d| d.0 != i) { fade *= 0.35 } }
            else if words { if !said[i] { fade *= 0.3 } }
            else if !map.tree && !bright.contains(&i) { fade *= 1.0 - 0.6 * self.dim }
            if map.cards[i].off { fade *= 0.5 }
            let mut p = p.clone();
            p.multiply_opacity(fade);
            self.paint_card(&p, area, &map.cards[i], i);
        }
        if self.pull.is_none() { return }
        let (Some(q), Some(at)) = (&self.pull, pointer) else { return };
        let Some(a) = self.dot(q.from, false) else { return };
        let to = q.snap.and_then(|k| self.dot(k, false));
        let b = to.unwrap_or(self.cam.map(area, at));
        let dir = if q.out { 1.0 } else { -1.0 };
        let mut pts = vec![a];
        bend(&mut pts, a, dir, b, dir, f32::INFINITY);
        let pts: Vec<Pos2> = pts.into_iter().map(|x| self.cam.screen(area, x)).collect();
        p.line(pts.clone(), Stroke::new(wide + 8.0, q.color.gamma_multiply(0.18)));
        p.line(pts, Stroke::new(wide + 1.0, q.color));
        let end = self.cam.screen(area, b);
        if to.is_some() { p.circle_stroke(end, 11.0 * z.clamp(0.7, 1.4), Stroke::new(2.0, c.strong)); } else { p.circle_filled(end, 4.5, q.color); }
    }
    fn paint_card(&self, p: &Painter, area: Rect, card: &Card, i: usize) {
        let (c, z, s, l, wide) = (colors(), self.cam.zoom, sizes(), &self.laid[i], self.map.wide());
        let r = self.cam.rect(area, self.rect(i));
        if card.hole { p.rect(r, CornerRadius::same((7.0 * z).clamp(2.0, 12.0) as u8), c.raised, Stroke::new(1.5, c.accent), StrokeKind::Outside); return }
        let on = self.selected == Some(Spot::Card(l.id));
        let hot = self.hover == Some(Spot::Card(l.id)) || self.held.is_some_and(|h| h.0 == l.id);
        let takes = self.pull.as_ref().is_some_and(|q| q.fits.contains_key(&l.id));
        let line = if on { Stroke::new(2.0, c.accent) } else if takes { Stroke::new(if hot { 2.0 } else { 1.2 }, self.pull.as_ref().map_or(c.line, |q| q.color)) } else { Stroke::new(1.0, if hot { c.line_strong } else { c.line }) };
        p.rect(r, CornerRadius::same((7.0 * z).clamp(2.0, 12.0) as u8), if hot { c.hover } else if card.quiet { c.pane } else { c.raised }, line, StrokeKind::Outside);
        let at = |x: f32, y: f32| r.min + vec2(x, y) * z;
        let px = |v: f32| (v * z * 2.0).round() / 2.0;
        // A box says at all times that something in it is put away.
        let more = card.more > 0 || card.open && (hot || on || !self.map.tree);
        let room = (wide - 38.0 - if more { 28.0 } else { 10.0 }) * z;
        if z < 0.42 {
            card.icon.paint(p, r.left_center() + vec2(24.0 * z, 0.0), 26.0 * z, card.icon.hue());
            if z > 0.27 { let font = FontId::new((s.font * 1.5 * z * 2.0).round() / 2.0, semibold()); text(p, pos2(r.left() + 42.0 * z, r.top() + r.height().min(HEAD * z) / 2.0), false, &cut(p, &card.title, &font, (wide - 48.0) * z), font, c.strong, (wide - 46.0) * z) }
            for d in &l.dots { let at = if self.on_top(i, d) { at(tree::DROP, 0.0) } else { pos2(if d.dot.out { r.right() } else { r.left() }, r.top() + d.y * z) }; p.circle_filled(at, 2.2, d.dot.color); }
            return;
        }
        card.icon.paint(p, at(19.0, HEAD / 2.0), 18.0 * z, card.icon.hue());
        let title = FontId::new(px(s.font), semibold());
        let name = if self.map.tree { "".into() } else { cut(p, &card.title, &title, room) };
        if self.map.tree {
            for row in &l.rows {
                let (font, ink) = match row.look { tree::Look::Title if card.quiet => (FontId::new(px(s.font), FontFamily::Proportional), c.muted), tree::Look::Title => (title.clone(), c.strong), tree::Look::Text => (FontId::new(px(s.font), FontFamily::Proportional), c.text), tree::Look::Sub => (FontId::new(px(s.small), FontFamily::Proportional), c.muted) };
                text(p, at(tree::LEFT, row.y), false, &row.text, font, ink, (wide - tree::LEFT - 4.0) * z);
            }
        } else if card.sub.is_empty() { text(p, at(34.0, HEAD / 2.0), false, &name, title, c.strong, room + 2.0) } else {
            text(p, at(34.0, HEAD / 2.0 - 7.5), false, &name, title, c.strong, room + 2.0);
            text(p, at(34.0, HEAD / 2.0 + 8.0), false, &card.sub, FontId::new(px(s.small), FontFamily::Proportional), c.muted, room);
        }
        if more { (if card.open { Icon::Collapse } else { Icon::Expand }).paint(p, at(wide - 15.0, HEAD / 2.0), 14.0 * z, c.muted) }
        if !l.slim && l.high > l.head { p.hline(r.x_range(), r.top() + l.head * z, Stroke::new(1.0, c.line)); }
        // Two names share a row: each gets what the other leaves, and at least half.
        let plain = FontId::new(px(s.small + 0.5), FontFamily::Proportional);
        let long = |d: &Put| p.layout_no_wrap(d.dot.name.clone(), plain.clone(), c.text).size().x;
        let whole = (wide - 36.0) * z;
        for d in &l.dots {
            let y = r.top() + d.y * z;
            if y > r.bottom() + 1.0 { continue }
            let room = if l.slim || !l.both { whole } else { l.dots.iter().find(|o| o.dot.out != d.dot.out && o.y == d.y).map_or(whole, |o| (whole - long(o)).max(whole / 2.0)) };
            let (x, k) = (if d.dot.out { r.right() } else { r.left() }, d.dot.key);
            let fits = self.pull.as_ref().is_some_and(|q| q.keys.contains(&k));
            let from = self.pull.as_ref().is_some_and(|q| q.from == k);
            let hot = self.hover == Some(Spot::Dot(k)) || self.selected == Some(Spot::Dot(k));
            let color = if self.map.tree { self.ink(l.id, d) } else { d.dot.color };
            if !l.slim && !d.dot.name.is_empty() {
                let ink = if fits || from || hot { c.strong } else if self.pull.is_some() { c.faint } else if d.dot.on { c.text } else { c.muted };
                if hot || fits { let w = if l.both || self.map.tree { r.width() / 2.0 } else { r.width() }; p.rect_filled(Rect::from_min_max(pos2(if d.dot.out { r.right() - w } else { r.left() }, y - ROW * z / 2.0), pos2(if d.dot.out { r.right() } else { r.left() + w }, y + ROW * z / 2.0)).shrink(1.0), CornerRadius::same(3), if fits { d.dot.color.gamma_multiply(0.16) } else { c.row_hover }); }
                let font = FontId::new(px(s.small + 0.5), if hot || fits { medium() } else { FontFamily::Proportional });
                let name = cut(p, &d.dot.name, &font, room);
                text(p, pos2(if d.dot.out { x - 13.0 * z } else { x + 13.0 * z }, y), d.dot.out, &name, font, ink, room + 2.0);
            }
            let big = (if fits || from || hot { 6.0 } else { 4.6 }) * z.max(0.55);
            let at = if self.on_top(i, d) { at(tree::DROP, 0.0) } else { pos2(x, y) };
            if fits { p.circle_filled(at, big + 5.0 * z, color.gamma_multiply(0.28)); }
            p.circle_filled(at, big + 1.8 * z, c.pane);
            if d.dot.on || from { p.circle_filled(at, big, color); } else { p.circle(at, big - 0.8 * z, c.pane, Stroke::new(1.6 * z.max(0.6), color)); }
        }
    }
}

fn text(p: &Painter, at: Pos2, right: bool, s: &str, font: FontId, ink: Color32, width: f32) {
    let mut job = LayoutJob::simple_singleline(s.to_string(), font, ink);
    job.wrap = TextWrapping::truncate_at_width(width.max(4.0));
    let g = p.layout_job(job);
    p.galley(pos2(if right { at.x - g.size().x } else { at.x }, at.y - g.size().y / 2.0), g, ink);
}
/// A name that is too long loses its middle: what tells it from the others is mostly at its end.
fn cut<'a>(p: &Painter, s: &'a str, font: &FontId, width: f32) -> Cow<'a, str> {
    let wide = |t: &str| p.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x;
    let all: Vec<char> = s.chars().collect();
    if all.len() < 8 || wide(s) <= width { return s.into() }
    let tail: String = all[all.len() - 4..].iter().collect();
    let (mut lo, mut hi) = (1, all.len() - 5);
    while lo < hi { let mid = (lo + hi).div_ceil(2); if wide(&format!("{}\u{2026}{tail}", all[..mid].iter().collect::<String>())) <= width { lo = mid } else { hi = mid - 1 } }
    format!("{}\u{2026}{tail}", all[..lo].iter().collect::<String>().trim_end()).into()
}
/// A soft bend from `a`, leaving to the right (1) or left (-1), to `b`, arriving in direction `db`.
/// `room`: how far it may go out where it turns round.
fn bend(out: &mut Vec<Pos2>, a: Pos2, da: f32, b: Pos2, db: f32, room: f32) {
    let ahead = da == db && (b.x - a.x) * da > 0.0;
    if ahead && (a.y - b.y).abs() < 0.3 { return out.push(b) }
    let reach = if ahead { ((b.x - a.x).abs() * 0.5).clamp(16.0, 150.0) } else { 40.0 + (b.y - a.y).abs().min(200.0) * 0.25 + if da == db { (b.x - a.x).abs().min(400.0) * 0.25 } else { 0.0 } };
    // A curve goes out three quarters of its reach.
    let reach = reach.min(((room - 5.0) / 0.75).max(8.0));
    let (p, q) = (a + vec2(da * reach, 0.0), b - vec2(db * reach, 0.0));
    let steps = ((a.distance(b) / 9.0) as usize).clamp(10, 44);
    for i in 1..=steps {
        let (t, u) = (i as f32 / steps as f32, 1.0 - i as f32 / steps as f32);
        out.push(pos2(u * u * u * a.x + 3.0 * u * u * t * p.x + 3.0 * u * t * t * q.x + t * t * t * b.x, u * u * u * a.y + 3.0 * u * u * t * p.y + 3.0 * u * t * t * q.y + t * t * t * b.y));
    }
}
/// How far a point is from a line of points.
fn away(pts: &[Pos2], p: Pos2) -> f32 {
    pts.windows(2).map(|w| { let d = w[1] - w[0]; let t = if d.length_sq() > 0.0 { ((p - w[0]).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 }; (w[0] + d * t).distance(p) }).fold(f32::INFINITY, f32::min)
}
fn beads(p: &Painter, pts: &[Pos2], from: f32, gap: f32, size: f32, ink: Color32) {
    let mut next = from;
    let mut all = vec![];
    for w in pts.windows(2) {
        let long = w[0].distance(w[1]);
        while next <= long { all.push(Shape::circle_filled(w[0] + (w[1] - w[0]) * (next / long.max(0.001)), size, ink)); next += gap }
        next -= long;
    }
    p.extend(all);
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A line that goes backwards turns round on its own way: no box moves for it.
    #[test]
    fn a_line_backwards_moves_no_box() {
        let dot = |key, out| Dot { key, name: format!("dot {key}"), out, ..Default::default() };
        let card = |id: i64| Card { id, title: format!("Box {id}"), dots: vec![dot(id * 10, false), dot(id * 10 + 1, true)], ..Default::default() };
        let wire = |from, to| Wire { from, to, ..Default::default() };
        let map = |wires: Vec<Wire>| Rc::new(Map { cards: (1..=4).map(card).collect(), wires, ..Default::default() });
        let view = vec2(1200.0, 700.0);
        let mut g = Graph::default();
        g.start(&map(vec![wire(11, 20), wire(21, 30), wire(31, 40)]), view);
        let places = |g: &Graph| (1..=4).map(|id| g.body[&id].home).collect::<Vec<_>>();
        let before = places(&g);
        g.follow(&map(vec![wire(11, 20), wire(21, 30), wire(31, 40), wire(41, 10)]), view);
        assert_eq!(places(&g), before);
        assert!(g.course((41, 10)).is_some_and(|c| c.len() > 2), "and the line is there");
    }
    /// In a picture that is packed full a new line moves nothing, passes between the boxes, and is gone without a trace.
    #[test]
    fn a_new_line_moves_nothing_in_a_full_picture() {
        let dot = |key, out| Dot { key, name: format!("dot {key}"), out, ..Default::default() };
        let card = |id: i64| Card { id, title: format!("Box {id}"), dots: (0..1 + id % 4).map(|n| dot(id * 100 + n, false)).chain([dot(id * 100 + 50, true)]).collect(), ..Default::default() };
        let wire = |from: i64, to: i64| Wire { from: from * 100 + 50, to: to * 100, ..Default::default() };
        let map = |wires: Vec<Wire>| Rc::new(Map { cards: (1..=16).map(card).collect(), wires, ..Default::default() });
        let base = || vec![wire(1, 2), wire(2, 3), wire(4, 5), wire(5, 6)];
        let view = vec2(1180.0, 630.0);
        for (from, to) in (1..=16).flat_map(|a| (1..=16).map(move |b| (a, b))).filter(|(a, b)| a != b && !base().iter().any(|w| (w.from / 100, w.to / 100) == (*a, *b))) {
            let mut g = Graph::default();
            g.start(&map(base()), view);
            let places = |g: &Graph| (1..=16).map(|id| g.body[&id].home).collect::<Vec<_>>();
            let before = places(&g);
            g.follow(&map([base(), vec![wire(from, to)]].concat()), view);
            assert_eq!(places(&g), before, "{from} to {to}");
            for w in &g.lanes { for i in 0..g.laid.len() { assert!(!g.home(i).intersects(Rect::from_min_max(pos2(w.x0 + 1.0, w.home - 1.0), pos2(w.x1 - 1.0, w.home + 1.0))), "{from} to {to} runs over box {}", g.laid[i].id) } }
            // Where it turns round it does not run behind the box beside it.
            let line = (from * 100 + 50, to * 100);
            let (a, b) = (g.dot(line.0, true).unwrap(), g.dot(line.1, true).unwrap());
            if back(a, b) {
                for p in g.path(line, true).unwrap() { for i in (0..g.laid.len()).filter(|i| g.home(*i).left() > a.x || g.home(*i).right() < b.x) { assert!(!g.home(i).shrink(1.0).contains(p), "{from} to {to} runs behind box {} at {p:?}", g.laid[i].id) } }
            }
            g.follow(&map(base()), view);
            assert_eq!(places(&g), before, "{from} to {to} taken away");
        }
    }
    /// Zoom to Fit shows the lines that run round the boxes whole, not only the boxes.
    #[test]
    fn everything_in_view_means_the_lines_too() {
        let dot = |key, out| Dot { key, name: format!("dot {key}"), out, ..Default::default() };
        let card = |id: i64| Card { id, title: format!("Box {id}"), dots: vec![dot(id * 10, false), dot(id * 10 + 1, true)], ..Default::default() };
        let wire = |from, to| Wire { from, to, ..Default::default() };
        let map = Rc::new(Map { cards: (1..=3).map(card).collect(), wires: vec![wire(11, 20), wire(21, 30), wire(31, 10)], ..Default::default() });
        for view in [vec2(1200.0, 700.0), vec2(700.0, 260.0)] {
            let mut g = Graph::default();
            g.start(&map, view);
            let (cam, area) = (g.whole(view, 0.15), Rect::from_min_size(Pos2::ZERO, view));
            for w in &map.wires { for p in g.path((w.from, w.to), true).unwrap() { let p = cam.screen(area, p); assert!(area.contains(p), "{w:?} leaves the picture at {p:?} in {view:?}") } }
        }
    }
    /// Lines of a script that follow each other hang one under the other; only an If has two ways.
    #[test]
    fn a_script_runs_down_one_line() {
        let card = |id: i64, outs: &[&str]| Card { id, title: format!("Line {id}"), dots: std::iter::once(Dot { key: id * 10, on: true, ..Default::default() }).chain(outs.iter().enumerate().map(|(n, o)| Dot { key: id * 10 + 1 + n as i64, name: o.to_string(), out: true, ..Default::default() })).collect(), ..Default::default() };
        let wire = |from, to| Wire { from, to, ..Default::default() };
        // The event does 2, 3 (an If: yes 4, 5, no 6), 7.
        let cards = vec![card(1, &[""]), card(2, &[]), card(3, &["Yes", "No"]), card(4, &[]), card(5, &[]), card(6, &[]), card(7, &[])];
        let map = Rc::new(Map { cards, wires: vec![wire(11, 20), wire(11, 30), wire(31, 40), wire(31, 50), wire(32, 60), wire(11, 70)], tree: true, ..Default::default() });
        let mut g = Graph::default();
        g.start(&map, vec2(1200.0, 800.0));
        let up = |id: i64| g.above[g.index[&id]].map(|i| g.laid[i].id);
        assert_eq!([2, 3, 4, 5, 6, 7].map(up), [None, Some(2), None, Some(4), None, Some(3)], "yes and no each begin at the If, and 7 comes after all of it");
        let r = |id: i64| g.rect(g.index[&id]);
        for (above, id) in [(2, 3), (4, 5), (3, 7)] {
            let line = g.course((if id == 5 { 31 } else { 11 }, id * 10)).unwrap();
            assert_eq!((line[0].y, line.last().unwrap().y), (r(above).bottom(), r(id).top()), "{above} to {id}");
            assert!(line.iter().all(|p| p.x == r(id).left() + tree::DROP), "straight down");
            // Nothing stands in its way.
            for l in &g.laid { assert!(!r(l.id).shrink(0.5).intersects(Rect::from_two_pos(line[0], *line.last().unwrap())), "{} is on the line to {id}", l.id) }
        }
        // The way to 7 lights up all that runs before it on its line, and not what is inside the If.
        let mut way = g.way(Spot::Card(7));
        way.sort_unstable();
        assert_eq!(way, [(11, 20), (11, 30), (11, 70)]);
    }
    #[test]
    fn a_box_is_found_by_its_other_words() {
        let card = |id, title: &str, also: &str| Card { id, title: title.into(), also: also.into(), ..Default::default() };
        let mut g = Graph::default();
        g.start(&Rc::new(Map { cards: vec![card(1, "Den", "watch Video End-Point"), card(2, "Porch", "")], ..Default::default() }), vec2(800.0, 600.0));
        g.find = "den Watch".into();
        assert_eq!(g.found(), [1]);
        g.find = "porch watch".into();
        assert!(g.found().is_empty());
    }
}
