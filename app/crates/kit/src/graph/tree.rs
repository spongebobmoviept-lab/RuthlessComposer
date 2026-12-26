//! A script as a map: what hangs on a dot stands to the right of it, from top to bottom in the
//! order it runs. First where everything stands (all numbers in the map's own points), then what
//! the hands do: a box, a new line or something of the page opens a gap where it would land.
use super::{Body, Card, Event, FOOT, Graph, HEAD, Laid, Map, Put, ROW, bend};
use crate::theme::{colors, semibold, sizes};
use egui::text::{LayoutJob, TextWrapping};
use egui::{Color32, CornerRadius, FontFamily, FontId, Key, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use std::collections::HashSet;

/// How wide a box is, and where its writing begins.
pub const WIDE: f32 = 202.0;
pub const LEFT: f32 = 34.0;

/// Between two columns: room for the lines.
pub const SIDE: f32 = 48.0;
/// Between two boxes of a column, and between two that have nothing to do with each other.
pub const BELOW: f32 = 19.0;
pub const APART: f32 = 34.0;
/// How far below its upper edge a line comes into a box.
pub const ENTRY: f32 = 21.0;
/// How far from the left edge of a box the line runs that comes from the one above it.
pub const DROP: f32 = 19.0;

/// One box, and what hangs on each of its dots: how far down the dot is, and the boxes in order.
#[derive(Clone, Default, Debug)]
pub struct Branch { pub size: Vec2, pub dots: Vec<(f32, Vec<usize>)> }
/// Where a box stands, and how far down it goes with everything that hangs on it.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Seat { pub at: Pos2, pub low: f32 }

/// The places of all boxes. Each of the `roots` begins a tree of its own, one below the other.
pub fn place(all: &[Branch], roots: &[usize]) -> Vec<Seat> {
    fn put(all: &[Branch], i: usize, at: Pos2, out: &mut [Option<Seat>]) -> f32 {
        let b = &all[i];
        let mut low = at.y + b.size.y;
        out[i] = Some(Seat { at, low });
        let (x, mut next) = (at.x + b.size.x + SIDE, f32::NEG_INFINITY);
        for (y, kids) in &b.dots {
            let mut first = true;
            for &k in kids {
                if out[k].is_some() { continue } // a line in a circle is no tree
                let end = put(all, k, pos2(x, if first { next.max(at.y + y - ENTRY) } else { next }), out);
                (first, next, low) = (false, end + BELOW, low.max(end));
            }
        }
        out[i] = Some(Seat { at, low });
        low
    }
    let (mut out, mut y) = (vec![None; all.len()], 0.0);
    for &r in roots { if out[r].is_none() { y = put(all, r, pos2(0.0, y), &mut out) + APART } }
    out.into_iter().map(|s| s.unwrap_or(Seat { at: pos2(0.0, y), low: y })).collect()
}

/// Where something whose line comes in at `p` would hang: on which box, on which of its dots, and
/// how many stand before it there. `seats` are the places without it. `only`: on this dot.
/// `was`: where it would hang a moment ago; that is held on to a little, or it would flicker.
/// Nothing hangs farther away than `reach`.
pub fn aim(all: &[Branch], seats: &[Seat], p: Pos2, only: Option<(usize, usize)>, was: Option<(usize, usize, usize)>, reach: f32, may: impl Fn(usize) -> bool) -> Option<(usize, usize, usize)> {
    let mut best: Option<(f32, (usize, usize, usize))> = None;
    for (i, b) in all.iter().enumerate() {
        if !may(i) { continue }
        let (x, mut next) = (seats[i].at.x + b.size.x + SIDE, f32::NEG_INFINITY);
        for (d, (y, kids)) in b.dots.iter().enumerate() {
            let mut top = next.max(seats[i].at.y + y - ENTRY);
            for n in 0..=kids.len() {
                if let Some(k) = kids.get(n) { top = seats[*k].at.y } else if n > 0 { top = seats[kids[n - 1]].low + BELOW; next = top }
                if only.is_some_and(|o| o != (i, d)) { continue }
                // The end of one dot and the beginning of the next can be the same place: a little
                // above it is the end, a little below it the beginning.
                let lean = if n > 0 && n == kids.len() { -10.0 } else if n == 0 && next > seats[i].at.y + y - ENTRY { 6.0 } else { 0.0 };
                let far = (p.y - top - ENTRY - lean).abs() + if only.is_some() { 0.0 } else { (p.x - x).abs() * 0.8 } - if was == Some((i, d, n)) { 9.0 } else { 0.0 };
                if far < reach && best.is_none_or(|b| far < b.0) { best = Some((far, (i, d, n))) }
            }
        }
    }
    best.map(|b| b.1)
}


// ------------------------------------------------------------------ the boxes

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look { Title, Sub, Text }
/// One row of writing on a box.
#[derive(Clone, Debug)]
pub struct Row { pub text: String, pub y: f32, pub look: Look }
/// What is about to hang where. `card`: none for a new one. `said`: the page knows; it stays like
/// this until the next map is there.
#[derive(Clone, Copy, Debug)]
pub struct Hang { card: Option<i64>, dot: i64, index: usize, said: bool }

/// The writing on the boxes, broken into rows. Measured once, at full size.
pub fn write(ui: &Ui, map: &Map) -> Vec<Vec<Row>> {
    if !map.tree { return vec![] }
    let (p, s) = (ui.painter(), sizes());
    let broken = |t: &str, font: FontId, width: f32, most: usize| -> Vec<String> {
        let mut job = LayoutJob::simple(t.to_string(), font, Color32::WHITE, width);
        job.wrap = TextWrapping { max_width: width, max_rows: most, ..Default::default() };
        p.layout_job(job).rows.iter().map(|r| r.row.text().trim_end().to_string()).collect()
    };
    map.cards.iter().map(|c| {
        if c.hole { return vec![] }
        let room = WIDE - LEFT - 12.0 - if c.more > 0 || c.open { 18.0 } else { 0.0 };
        let plain = |size| FontId::new(size, FontFamily::Proportional);
        let mut all: Vec<(String, Look)> = broken(&c.title, FontId::new(s.font, semibold()), room, 4).into_iter().map(|t| (t, Look::Title)).collect();
        for t in &c.text { all.extend(broken(t, plain(s.font), WIDE - LEFT - 12.0, 2).into_iter().map(|t| (t, Look::Text))) }
        if !c.sub.is_empty() { all.extend(broken(&c.sub, plain(s.small), room, 1).into_iter().map(|t| (t, Look::Sub))) }
        let mut y = if all.len() < 2 { HEAD / 2.0 } else { 13.5 };
        all.into_iter().map(|(text, look)| { let r = Row { text, y, look }; y += 15.5; r }).collect()
    }).collect()
}
pub(super) fn lay(card: &Card, rows: Vec<Row>) -> Laid {
    let head = rows.last().map_or(HEAD, |r| (r.y + 13.0).max(HEAD));
    let mut n = [0usize; 2];
    let dots: Vec<Put> = card.dots.iter().map(|d| {
        if d.name.is_empty() { return Put { dot: d.clone(), y: ENTRY } }
        let k = &mut n[d.out as usize];
        *k += 1;
        Put { dot: d.clone(), y: head + ROW * (*k as f32 - 0.5) + 2.0 }
    }).collect();
    let named = n[0].max(n[1]);
    let both = card.dots.iter().any(|d| d.out && !d.name.is_empty()) && card.dots.iter().any(|d| !d.out && !d.name.is_empty());
    Laid { id: card.id, high: head + if named > 0 { ROW * named as f32 + FOOT } else { 0.0 }, slim: false, both, dots, head, rows }
}

impl Graph {
    /// The boxes and what hangs on their dots, and the ones that hang on nothing.
    fn branches(&self) -> (Vec<Branch>, Vec<usize>) {
        let mut all: Vec<Branch> = self.laid.iter().map(|l| Branch { size: vec2(WIDE, l.high), dots: l.dots.iter().filter(|d| d.dot.out).map(|d| (d.y, vec![])).collect() }).collect();
        let mut free = vec![true; all.len()];
        for (w, e) in self.map.wires.iter().zip(&self.ends) {
            let (Some((a, b)), Some((_, k))) = (*e, self.out(w.from)) else { continue };
            if a != b { all[a].dots[k].1.push(b); free[b] = false }
        }
        let roots = (0..all.len()).filter(|i| free[*i]).collect();
        (all, roots)
    }
    /// The box of a dot things leave from, and which of those dots it is.
    fn out(&self, key: i64) -> Option<(usize, usize)> {
        let (i, _) = *self.dots.get(&key)?;
        Some((i, self.laid[i].dots.iter().filter(|d| d.dot.out).position(|d| d.dot.key == key)?))
    }
    fn key(&self, i: usize, k: usize) -> i64 { self.laid[i].dots.iter().filter(|d| d.dot.out).nth(k).map_or(0, |d| d.dot.key) }
    /// The dot a box hangs on, and how many hang before it there.
    pub(super) fn hangs(&self, i: usize) -> Option<(i64, usize)> {
        let at = self.ends.iter().position(|e| e.is_some_and(|(a, b)| b == i && a != b))?;
        let dot = self.map.wires[at].from;
        Some((dot, self.map.wires[..at].iter().filter(|w| w.from == dot).count()))
    }
    /// Which box runs just before each one on the same dot. A gap for something new is no box.
    fn chain(&mut self, all: &[Branch]) {
        let n = self.laid.len();
        self.above = vec![None; n];
        for (_, kids) in all.iter().flat_map(|b| &b.dots) {
            let kids: Vec<usize> = kids.iter().copied().filter(|k| *k < n).collect();
            for w in kids.windows(2) { self.above[w[1]] = Some(w[0]) }
        }
    }
    /// A box and everything that hangs on it.
    fn below(all: &[Branch], i: usize) -> HashSet<usize> {
        let (mut out, mut todo) = (HashSet::new(), vec![i]);
        while let Some(k) = todo.pop() { if out.insert(k) { todo.extend(all[k].dots.iter().flat_map(|d| &d.1)) } }
        out
    }
    /// Another map: everything goes to its place, and what is new appears there.
    pub(super) fn plant(&mut self, view: Vec2, anew: bool) {
        (self.hang, self.gap) = (None, None);
        let first = self.body.is_empty();
        if anew { let ids: HashSet<i64> = self.laid.iter().map(|l| l.id).collect(); self.body.retain(|id, _| ids.contains(id)) }
        let (all, roots) = self.branches();
        self.chain(&all);
        for (l, s) in self.laid.iter().zip(place(&all, &roots)) {
            let b = self.body.entry(l.id).or_insert(Body { home: s.at, at: s.at, high: l.high, seen: 0.0 });
            b.home = s.at;
        }
        if anew { let cam = self.whole(view, 0.8); if first { self.cam = cam; self.goal = None } else { self.goal = Some(cam) } }
        self.forget();
    }

    /// One moment of a tree: what is in the hand opens its gap, everything else makes room.
    pub(super) fn grow(&mut self, ui: &Ui, area: Rect, dt: f32, events: &mut Vec<Event>) {
        let (mut all, roots) = self.branches();
        let hand = ui.input(|i| i.pointer.latest_pos()).map(|p| self.cam.map(area, p));
        if ui.input(|i| i.key_pressed(Key::Escape)) && self.held.is_some() { self.held = None; self.hang = None }
        let held = self.held.and_then(|(id, grab)| Some((*self.index.get(&id)?, id, grab)));
        self.along.clear();
        let mut lift = None;
        if let (Some((i, id, grab)), Some(p)) = (held, hand) {
            self.along = Graph::below(&all, i);
            let mut rest = all.clone();
            for b in &mut rest { for d in &mut b.dots { d.1.retain(|k| *k != i) } }
            let was = self.hang.filter(|h| h.card == Some(id)).and_then(|h| { let (a, k) = self.out(h.dot)?; Some((a, k, h.index)) });
            let hit = aim(&rest, &place(&rest, &roots), p - grab + vec2(0.0, ENTRY), None, was, 320.0, |k| !self.along.contains(&k)).map(|(a, k, n)| Hang { card: Some(id), dot: self.key(a, k), index: n, said: false });
            self.hang = hit;
            if ui.input(|i| i.pointer.primary_down()) { lift = Some((i, p - grab)) } else {
                (self.held, self.moved) = (None, true);
                self.along.clear();
                self.hang = hit.filter(|h| self.hangs(i) != Some((h.dot, h.index))).map(|h| Hang { said: true, ..h });
                if let Some(h) = self.hang { events.push(Event::Hang(Some(id), h.dot, h.index)) }
            }
        } else if let Some(p) = self.offer.take().map(|p| self.cam.map(area, p)) {
            let was = self.hang.filter(|h| h.card.is_none()).and_then(|h| { let (a, k) = self.out(h.dot)?; Some((a, k, h.index)) });
            // The pointer means the gap it is in: from the middle of one box to the middle of the next.
            self.hang = aim(&all, &place(&all, &roots), p + vec2(-WIDE / 2.0, ENTRY + BELOW / 2.0), None, was, 420.0, |_| true).map(|(a, k, n)| Hang { card: None, dot: self.key(a, k), index: n, said: false });
        } else if self.pull.is_none() { self.hang = self.hang.filter(|h| h.said) }

        // Everything stands as if it were done already.
        let mut gap = None;
        if let Some(h) = self.hang && let Some((a, k)) = self.out(h.dot) {
            let i = match h.card { Some(id) => self.index.get(&id).copied(), None => { all.push(Branch { size: vec2(WIDE, HEAD), dots: vec![] }); Some(all.len() - 1) } };
            if let Some(i) = i {
                for b in &mut all { for d in &mut b.dots { d.1.retain(|x| *x != i) } }
                let l = &mut all[a].dots[k].1;
                l.insert(h.index.min(l.len()), i);
                gap = Some(i);
            }
        }
        self.chain(&all);
        let seats = place(&all, &roots);
        self.gap = gap.filter(|_| self.hang.is_some_and(|h| h.card.is_none() || !h.said)).or(lift.map(|l| l.0)).map(|i| Rect::from_min_size(seats[i].at, all[i].size));

        let k = 1.0 - (-dt * 16.0).exp();
        let mut moving = lift.is_some();
        let mut near = |at: &mut f32, to: f32, least: f32| { *at += (to - *at) * k; if (to - *at).abs() < least { *at = to } else { moving = true } };
        for (i, l) in self.laid.iter().enumerate() {
            let Some(b) = self.body.get_mut(&l.id) else { continue };
            b.home = seats[i].at;
            match lift {
                Some((h, at)) if self.along.contains(&i) => b.at = at + (seats[i].at - seats[h].at),
                _ => { near(&mut b.at.x, b.home.x, 0.15); near(&mut b.at.y, b.home.y, 0.15) }
            }
            near(&mut b.high, l.high, 0.3);
            near(&mut b.seen, 1.0, 0.02);
        }
        if moving { ui.ctx().request_repaint() }
    }
    /// A line is pulled from a dot and is on none that fits. Says whether it was let go.
    pub(super) fn pulls(&mut self, area: Rect, from: i64, fits: bool, at: Pos2, done: bool, events: &mut Vec<Event>) -> bool {
        let was = self.hang.take().filter(|h| h.dot == from);
        // From the front of a box a line goes only onto a dot.
        let Some((a, k)) = self.out(from).filter(|_| !fits && area.contains(at)) else { return done && !fits };
        let (all, roots) = self.branches();
        let was = was.map(|h| (a, k, h.index));
        let n = aim(&all, &place(&all, &roots), self.cam.map(area, at) + vec2(0.0, ENTRY + BELOW / 2.0), Some((a, k)), was, f32::INFINITY, |_| true).map_or(0, |x| x.2);
        self.hang = Some(Hang { card: None, dot: from, index: n, said: done });
        if done { events.push(Event::Hang(None, from, n)) }
        done
    }
    /// The dot a line comes from. What is in the hand already has the line it would get.
    pub(super) fn source(&self, wire: (i64, i64)) -> i64 {
        match (self.hang, self.dots.get(&wire.1)) { (Some(Hang { card: Some(id), dot, .. }), Some((i, _))) if self.laid[*i].id == id => dot, _ => wire.0 }
    }
    /// The colour of a dot. The one a box hangs by has the colour of the line it gets, in the hand already.
    pub(super) fn ink(&self, card: i64, d: &Put) -> Color32 {
        let to = self.hang.filter(|h| h.card == Some(card) && !d.dot.out).and_then(|h| { let (i, k) = self.out(h.dot)?; self.laid[i].dots.iter().filter(|d| d.dot.out).nth(k) });
        to.unwrap_or(d).dot.color
    }
    /// A line of a tree: the first box of a dot gets it from the dot, every other one from the box above it, because they
    /// run one after the other. Only an If has two dots, so only there it parts.
    pub(super) fn rail(&self, wire: (i64, i64)) -> Option<Vec<Pos2>> {
        if let Some(up) = self.dots.get(&wire.1).and_then(|d| *self.above.get(d.0)?) {
            let (a, b) = (self.rect(up).left_bottom() + vec2(DROP, 0.0), self.dot(wire.1, false)?);
            if (a.x - b.x).abs() < 0.4 && b.y > a.y { return Some(vec![a, b]) }
            // On its way there: a soft bend from above to below.
            let reach = ((b.y - a.y).abs() * 0.5).clamp(12.0, 60.0);
            let (p, q) = (a + vec2(0.0, reach), b - vec2(0.0, reach));
            return Some((0..=16).map(|i| { let t = i as f32 / 16.0; let u = 1.0 - t; (a.to_vec2() * (u * u * u) + p.to_vec2() * (3.0 * u * u * t) + q.to_vec2() * (3.0 * u * t * t) + b.to_vec2() * (t * t * t)).to_pos2() }).collect());
        }
        let from = self.source(wire);
        let ((_, k), a, b) = (self.out(from)?, self.dot(from, false)?, self.dot(wire.1, false)?);
        let mut out = vec![a];
        let x = a.x + SIDE - 18.0 - 16.0 * k as f32;
        let (dy, r) = (b.y - a.y, ((b.y - a.y).abs() / 2.0).min(9.0));
        if dy.abs() < 0.4 && b.x > a.x { out.push(b); return Some(out) }
        if b.x < x + r + 2.0 || self.held.is_some_and(|h| self.dots.get(&wire.1).is_some_and(|d| self.laid[d.0].id == h.0)) { bend(&mut out, a, 1.0, b, 1.0, f32::INFINITY); return Some(out) }
        let s = dy.signum();
        let mut turn = |mid: Pos2, from: f32| for i in 0..=5 { let t = from + std::f32::consts::FRAC_PI_2 * i as f32 / 5.0; out.push(pos2(mid.x + r * t.sin(), mid.y - s * r * t.cos())) };
        turn(pos2(x - r, a.y + s * r), 0.0);
        // The second turn goes the other way round.
        for i in 0..=5 { let t = std::f32::consts::FRAC_PI_2 * i as f32 / 5.0; out.push(pos2(x + r - r * t.cos(), b.y - s * r + s * r * t.sin())) }
        out.push(b);
        Some(out)
    }
    pub(super) fn paint_gap(&self, p: &Painter, r: Rect) {
        let (c, z) = (colors(), self.cam.zoom);
        p.rect_filled(r, CornerRadius::same((7.0 * z).clamp(2.0, 12.0) as u8), c.accent_soft);
        let line = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        p.extend(Shape::dashed_line(&line, Stroke::new(1.4, c.accent), 6.0, 5.0));
    }

    // ------------------------------------------------------------ for the page
    /// Where [`Self::offer`] would hang: on which dot, after how many.
    pub fn target(&self) -> Option<(i64, usize)> { self.hang.filter(|h| h.card.is_none()).map(|h| (h.dot, h.index)) }
    /// It did not work out: everything back to where it hangs.
    pub fn put_back(&mut self) { self.hang = None }
    /// Where a box is on the screen now, and whether it can be seen.
    pub fn spot_of(&self, card: i64) -> Option<Rect> { Some(self.cam.rect(self.area?, self.rect(*self.index.get(&card)?))) }
    /// Move the map as little as needed to have this box in view, and so much beside and below it.
    pub fn reveal(&mut self, card: i64, more: Vec2) {
        let (Some(i), Some(area)) = (self.index.get(&card), self.area) else { return };
        let cam = self.goal.unwrap_or(self.cam);
        let (mut r, edge) = (cam.rect(area, self.home(*i)), area.shrink2(vec2(36.0, 30.0)));
        r.max += more;
        let by = |lo: f32, hi: f32, from: f32, to: f32| if hi - lo > to - from || lo < from { lo - from } else if hi > to { hi - to } else { 0.0 };
        let by = vec2(by(r.left(), r.right(), edge.left(), edge.right()), by(r.top(), r.bottom(), edge.top(), edge.bottom()));
        if by != Vec2::ZERO { self.goal = Some(super::Cam { at: cam.at + by / cam.zoom, zoom: cam.zoom }) }
    }
    /// The next box for an arrow key: up and down in the order they are read, left to what a box
    /// hangs on, right to what hangs on it.
    pub fn next_to(&self, card: i64, key: Key) -> Option<i64> {
        let i = *self.index.get(&card)?;
        let hang = |i: usize| self.ends.iter().flatten().find(|e| e.1 == i).map(|e| e.0);
        let there = |i: &usize| !self.map.cards[*i].hole;
        let to = match key {
            Key::ArrowLeft => hang(i)?,
            Key::ArrowRight => self.ends.iter().flatten().filter(|e| e.0 == i).map(|e| e.1).find(there)?,
            Key::ArrowDown => (i + 1..self.laid.len()).find(there)?,
            Key::ArrowUp => (0..i).rev().find(there)?,
            _ => return None,
        };
        Some(self.laid[to].id)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
        fn one(high: f32, dots: Vec<(f32, Vec<usize>)>) -> Branch { Branch { size: vec2(248.0, high), dots } }
    /// event > [a, if > yes [b, c], no [d], e]
    fn script() -> Vec<Branch> { vec![one(42.0, vec![(21.0, vec![1, 2, 6])]), one(42.0, vec![]), one(110.0, vec![(63.0, vec![3, 4]), (84.0, vec![5])]), one(42.0, vec![]), one(58.0, vec![]), one(42.0, vec![]), one(42.0, vec![])] }
    fn rects(all: &[Branch], s: &[Seat]) -> Vec<Rect> { all.iter().zip(s).map(|(b, s)| Rect::from_min_size(s.at, b.size)).collect() }
    #[test]
    fn it_reads_from_top_to_bottom() {
        let all = script();
        let s = place(&all, &[0]);
        let y = |i: usize| s[i].at.y;
        assert_eq!(y(0), y(1), "the first line is straight");
        assert!(y(1) < y(2) && y(3) < y(4) && y(4) < y(5) && y(5) < y(6));
        assert!(s[0].at.x < s[1].at.x && s[1].at.x == s[2].at.x && s[2].at.x < s[3].at.x && s[3].at.x == s[5].at.x);
        let r = rects(&all, &s);
        for i in 0..r.len() { for j in 0..i { let x = r[i].intersect(r[j]); assert!(x.width() <= 0.0 || x.height() <= 0.0, "{i} on {j}") } }
        assert!(y(6) > s[5].at.y + 42.0, "what comes after the If stands below everything in it");
    }
    #[test]
    fn a_box_in_the_hand_finds_its_place() {
        let all = script();
        let s = place(&all, &[0]);
        let at = |i: usize, dy: f32| aim(&all, &s, s[i].at + vec2(4.0, ENTRY + dy), None, None, 1e6, |_| true);
        assert_eq!(at(3, 0.0), Some((2, 0, 0)), "before the first one of yes");
        assert_eq!(at(4, 2.0), Some((2, 0, 1)));
        assert_eq!(at(5, 3.0), Some((2, 1, 0)), "before the first one of no");
        assert_eq!(at(5, 60.0), Some((2, 1, 1)), "at the end of no");
        assert_eq!(at(6, 60.0), Some((0, 0, 3)), "at the end of everything");
        assert_eq!(at(1, 0.0), Some((0, 0, 0)));
        assert_eq!(aim(&all, &s, s[4].at, Some((0, 0)), None, 1e6, |_| true).map(|a| (a.0, a.1)), Some((0, 0)), "a line stays on its dot");
        assert_eq!(aim(&all, &s, pos2(9000.0, 0.0), None, None, 300.0, |_| true), None, "far away is nowhere");
        assert_ne!(aim(&all, &s, s[3].at + vec2(0.0, ENTRY), None, None, 1e6, |i| i != 2).map(|a| a.0), Some(2), "not into itself");
    }
    #[test]
    fn an_empty_dot_can_be_hit() {
        let all = vec![one(42.0, vec![(21.0, vec![1])]), one(94.0, vec![(52.5, vec![]), (73.5, vec![])])];
        let s = place(&all, &[0]);
        let x = s[1].at.x + 248.0 + SIDE;
        assert_eq!(aim(&all, &s, pos2(x, 50.0), None, None, 1e6, |_| true), Some((1, 0, 0)));
        assert_eq!(aim(&all, &s, pos2(x, 80.0), None, None, 1e6, |_| true), Some((1, 1, 0)));
    }
    #[test]
    fn a_circle_does_not_hang() {
        let all = vec![one(42.0, vec![(21.0, vec![1])]), one(42.0, vec![(21.0, vec![0, 1])])];
        assert_eq!(place(&all, &[0]).len(), 2);
    }
    #[test]
    fn several_scripts_stand_below_each_other() {
        let all = vec![one(42.0, vec![(21.0, vec![1])]), one(42.0, vec![]), one(42.0, vec![(21.0, vec![])])];
        let s = place(&all, &[0, 2]);
        assert_eq!(s[2].at, pos2(0.0, 42.0 + APART));
    }
}
