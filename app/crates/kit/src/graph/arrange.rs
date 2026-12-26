//! Where the boxes of a map go: in columns from left to right, in the order things flow, with few
//! crossings, lines as straight as they can be, and a free lane past the boxes for every line that
//! has to go by. Nothing is drawn here; all numbers are in the map's own points.
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use std::collections::{BTreeMap, HashMap};

/// Between two boxes of a column. One lane fits in without moving anything.
pub const GAP: f32 = 22.0;
/// How high a lane is.
pub const LANE: f32 = 10.0;
/// Between two groups that have nothing to do with each other.
const APART: f32 = 56.0;

/// A line between two boxes. `out` and `into` are how far its dots are below the upper edges.
#[derive(Clone, Copy, Debug)]
pub struct Link { pub from: usize, pub out: f32, pub to: usize, pub into: f32 }
/// The way of line `link` past one column, at height `y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane { pub link: usize, pub x0: f32, pub x1: f32, pub y: f32 }
#[derive(Default, Debug)]
pub struct Plan { pub at: Vec<Pos2>, pub lanes: Vec<Lane>, pub size: Vec2 }

/// A place for every box, so that as much as possible can be seen at once in `view`.
pub fn arrange(size: &[Vec2], links: &[Link], view: Vec2) -> Plan {
    let mut root: Vec<usize> = (0..size.len()).collect();
    fn find(r: &mut [usize], mut i: usize) -> usize { while r[i] != i { r[i] = r[r[i]]; i = r[i] } i }
    for l in links { let (a, b) = (find(&mut root, l.from), find(&mut root, l.to)); root[a.max(b)] = a.min(b) }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..size.len() { let r = find(&mut root, i); groups.entry(r).or_default().push(i) }
    let (loose, tied): (Vec<_>, Vec<_>) = groups.into_values().partition(|g| g.len() == 1);
    let loose: Vec<usize> = loose.into_iter().flatten().collect();
    let mut parts: Vec<Island> = tied.iter().map(|g| folded(g, size, links, view)).collect();
    parts.sort_by(|a, b| b.size.y.total_cmp(&a.size.y));

    let boxes: Vec<Vec2> = parts.iter().map(|p| p.size).collect();
    let singles: Vec<Vec2> = loose.iter().map(|i| size[*i]).collect();
    let widest = boxes.iter().chain(&singles).map(|s| s.x).fold(0.0, f32::max);
    let all = boxes.iter().map(|s| s.x + APART).sum::<f32>().max(singles.iter().map(|s| s.x + GAP).sum());
    // The width that shows the most at once.
    let mut best: Option<(f32, Vec<Pos2>, Vec<Pos2>, Vec2)> = None;
    for k in 0..24 {
        let w = widest + (all - widest).max(0.0) * (k as f32 / 23.0).powi(2);
        let (at, a) = pack(&boxes, w, APART);
        let (below, b) = pack(&singles, w, GAP);
        let drop = if boxes.is_empty() { 0.0 } else { a.y + APART };
        let whole = vec2(a.x.max(b.x), if singles.is_empty() { a.y } else { drop + b.y });
        let fit = (view.x / whole.x.max(1.0)).min(view.y / whole.y.max(1.0));
        if best.as_ref().is_none_or(|b| fit > b.0 * 1.001) { best = Some((fit, at, below.into_iter().map(|p| p + vec2(0.0, drop)).collect(), whole)) }
    }
    let Some((_, tops, below, whole)) = best else { return Plan::default() };
    let mut plan = Plan { at: vec![Pos2::ZERO; size.len()], lanes: vec![], size: whole };
    for (p, top) in parts.iter().zip(tops) {
        for (i, at) in p.cards.iter().zip(&p.at) { plan.at[*i] = *at + top.to_vec2() }
        plan.lanes.extend(p.lanes.iter().map(|l| Lane { x0: l.x0 + top.x, x1: l.x1 + top.x, y: l.y + top.y, ..*l }));
    }
    for (i, at) in loose.iter().zip(below) { plan.at[*i] = at }
    plan
}

/// Puts boxes beside and below each other in a strip of this width, each as high up as it goes.
fn pack(sizes: &[Vec2], width: f32, gap: f32) -> (Vec<Pos2>, Vec2) {
    // From x on, the strip is filled down to y.
    let mut line: Vec<(f32, f32)> = vec![(0.0, 0.0)];
    let (mut out, mut total) = (Vec::with_capacity(sizes.len()), Vec2::ZERO);
    for s in sizes {
        let mut best = (f32::INFINITY, 0.0);
        for &(x, _) in &line {
            if x > 0.0 && x + s.x > width + 0.5 { continue }
            let y = line.iter().enumerate().filter(|(i, l)| l.0 < x + s.x && line.get(i + 1).is_none_or(|n| n.0 > x)).map(|(_, l)| l.1).fold(0.0, f32::max);
            if y < best.0 { best = (y, x) }
        }
        let (y, x) = best;
        out.push(pos2(x, y));
        total = total.max(vec2(x + s.x, y + s.y));
        let end = x + s.x + gap;
        let after = line.iter().rev().find(|l| l.0 <= end).map_or(0.0, |l| l.1);
        let starts = line.iter().any(|l| l.0 == end);
        line.retain(|l| l.0 < x || l.0 >= end);
        line.push((x, y + s.y + gap));
        if !starts { line.push((end, after)) }
        line.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    (out, total)
}

struct Island { cards: Vec<usize>, at: Vec<Pos2>, lanes: Vec<Lane>, size: Vec2 }
/// What stands in a column: a box, or the lane of a line that goes by.
struct Spot { lane: Option<usize>, h: f32, col: usize }
/// The other end of a piece of line: which spot, how far down it, and how far down this one.
#[derive(Clone, Copy)]
struct Tie { spot: usize, there: f32, here: f32 }

/// The room between two neighbours of a column.
fn between(a: bool, b: bool) -> f32 { match (a, b) { (false, false) => GAP, (true, true) => 4.0, _ => (GAP - LANE) / 2.0 } }

/// One group, and when it is much too tall: boxes with lines on one side only stand in two or
/// three columns, and the lines of the outer ones pass between the inner ones.
fn folded(group: &[usize], size: &[Vec2], links: &[Link], view: Vec2) -> Island {
    let plain = island(group, size, links, &vec![0; group.len()]);
    let fit = |s: Vec2| (view.x / s.x).min(view.y / s.y);
    if fit(plain.size) > 0.7 { return plain }
    let (mut from, mut into) = (vec![false; group.len()], vec![false; group.len()]);
    let here: HashMap<usize, usize> = group.iter().enumerate().map(|(i, c)| (*c, i)).collect();
    for l in links { if let (Some(a), Some(b)) = (here.get(&l.from), here.get(&l.to)) && a != b { from[*a] = true; into[*b] = true } }
    let mut order: Vec<usize> = (0..group.len()).filter(|i| from[*i] != into[*i]).collect();
    order.sort_by(|a, b| plain.at[*a].x.total_cmp(&plain.at[*b].x).then(plain.at[*a].y.total_cmp(&plain.at[*b].y)));
    let tries: Vec<Island> = [2, 3].into_iter().filter_map(|n| {
        let mut nudge = vec![0i32; group.len()];
        for column in order.chunk_by(|a, b| plain.at[*a].x == plain.at[*b].x) {
            if column.iter().map(|i| size[group[*i]].y + GAP).sum::<f32>() < view.y { continue }
            for side in [true, false] { for (k, i) in column.iter().filter(|i| from[**i] == side).enumerate() { nudge[*i] = (k % n) as i32 * if side { -1 } else { 1 } } }
        }
        nudge.iter().any(|n| *n != 0).then(|| island(group, size, links, &nudge))
    }).collect();
    // Only when it helps: straight columns are easier to read.
    let mut best = plain;
    for t in tries { if fit(t.size) > fit(best.size) * 1.12 { best = t } }
    best
}

/// One group of boxes that hang together. `nudge` moves a box this many columns to the right.
fn island(group: &[usize], size: &[Vec2], links: &[Link], nudge: &[i32]) -> Island {
    let here: HashMap<usize, usize> = group.iter().enumerate().map(|(i, c)| (*c, i)).collect();
    let n = group.len();
    let mine: Vec<(usize, usize, usize, Link)> = links.iter().enumerate().filter(|(_, l)| l.from != l.to).filter_map(|(k, l)| Some((k, *here.get(&l.from)?, *here.get(&l.to)?, *l))).collect();

    // A line that closes a circle counts as going the other way.
    let (mut next, mut fed) = (vec![vec![]; n], vec![0usize; n]);
    for (m, &(_, a, b, _)) in mine.iter().enumerate() { next[a].push((b, m)); fed[b] += 1 }
    let mut start: Vec<usize> = (0..n).collect();
    start.sort_by_key(|i| fed[*i]);
    let (mut back, mut state, mut order) = (vec![false; mine.len()], vec![0u8; n], Vec::with_capacity(n));
    for s in start {
        if state[s] != 0 { continue }
        state[s] = 1;
        let mut stack = vec![(s, 0usize)];
        while let Some((u, k)) = stack.last_mut() {
            let (u, at) = (*u, *k);
            *k += 1;
            match next[u].get(at) {
                Some(&(v, m)) => match state[v] { 0 => { state[v] = 1; stack.push((v, 0)) } 1 => back[m] = true, _ => {} },
                None => { state[u] = 2; order.push(u); stack.pop(); }
            }
        }
    }
    order.reverse();

    let (mut outs, mut ins, mut col) = (vec![vec![]; n], vec![0usize; n], vec![0usize; n]);
    for (m, &(_, a, b, _)) in mine.iter().enumerate() { let (a, b) = if back[m] { (b, a) } else { (a, b) }; outs[a].push(b); ins[b] += 1 }
    for &u in &order { for &v in &outs[u] { col[v] = col[v].max(col[u] + 1) } }
    // What nothing runs into stands right in front of what it feeds.
    for &u in &order { if ins[u] == 0 && let Some(c) = outs[u].iter().map(|v| col[*v]).min() { col[u] = c - 1 } }
    let moved: Vec<i32> = col.iter().zip(nudge).map(|(c, n)| *c as i32 + n).collect();
    let first = moved.iter().copied().min().unwrap_or(0);
    let mut col: Vec<usize> = moved.into_iter().map(|c| (c - first) as usize).collect();
    // A column that nobody is left in is no column.
    let mut used: Vec<usize> = col.clone();
    used.sort_unstable();
    used.dedup();
    for c in &mut col { *c = used.binary_search(c).unwrap_or(0) }
    let cols = col.iter().copied().max().unwrap_or(0) + 1;

    let mut spots: Vec<Spot> = (0..n).map(|i| Spot { lane: None, h: size[group[i]].y, col: col[i] }).collect();
    let (mut left, mut right): (Vec<Vec<Tie>>, Vec<Vec<Tie>>) = (vec![vec![]; n], vec![vec![]; n]);
    // The end of a line that runs back has its box beside it, not in the next column.
    let mut beside: Vec<Option<usize>> = vec![None; n];
    let half = LANE / 2.0;
    for (m, &(link, a, b, l)) in mine.iter().enumerate() {
        let mut lane = |c: usize, near: Option<usize>, left: &mut Vec<Vec<Tie>>, right: &mut Vec<Vec<Tie>>| { spots.push(Spot { lane: Some(link), h: LANE, col: c }); left.push(vec![]); right.push(vec![]); beside.push(near); left.len() - 1 };
        let tie = |p: (usize, f32), q: (usize, f32), left: &mut Vec<Vec<Tie>>, right: &mut Vec<Vec<Tie>>| { right[p.0].push(Tie { spot: q.0, there: q.1, here: p.1 }); left[q.0].push(Tie { spot: p.0, there: p.1, here: q.1 }) };
        if back[m] {
            let mut last = None;
            for c in col[b]..=col[a] {
                let me = lane(c, if c == col[a] { Some(a) } else if c == col[b] { Some(b) } else { None }, &mut left, &mut right);
                if let Some(p) = last { tie((p, half), (me, half), &mut left, &mut right) }
                last = Some(me);
            }
        } else {
            let mut last = (a, l.out);
            for c in col[a] + 1..col[b] { let me = lane(c, None, &mut left, &mut right); tie(last, (me, half), &mut left, &mut right); last = (me, half) }
            tie(last, (b, l.into), &mut left, &mut right);
        }
    }

    // The order inside the columns: first along the lines, then to and fro until few of them cross.
    let mut rows: Vec<Vec<usize>> = vec![vec![]; cols];
    let mut seen = vec![false; spots.len()];
    let mut begin: Vec<usize> = (0..spots.len()).collect();
    begin.sort_by_key(|s| spots[*s].col);
    for s in begin {
        let mut stack = vec![s];
        while let Some(u) = stack.pop() {
            if std::mem::replace(&mut seen[u], true) { continue }
            rows[spots[u].col].push(u);
            stack.extend(left[u].iter().rev().chain(right[u].iter().rev()).map(|t| t.spot).filter(|v| !seen[*v]));
        }
    }
    let share = |t: &Tie, spots: &[Spot]| t.there / spots[t.spot].h.max(1.0);
    let mut place = vec![0.0f32; spots.len()];
    let put = |row: &[usize], place: &mut [f32]| for (i, s) in row.iter().enumerate() { place[*s] = i as f32 };
    for r in &rows { put(r, &mut place) }
    let crossings = |rows: &[Vec<usize>], place: &[f32]| -> usize {
        rows.iter().map(|r| {
            let mut v: Vec<(f32, f32)> = r.iter().flat_map(|s| right[*s].iter().map(|t| (place[*s] + t.here / spots[*s].h.max(1.0) * 0.98, place[t.spot] + share(t, &spots) * 0.98))).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            turned(&mut v.into_iter().map(|p| p.1).collect::<Vec<_>>())
        }).sum()
    };
    let mut best = (crossings(&rows, &place), rows.clone());
    for round in 0..28 {
        if best.0 == 0 { break }
        let ahead = round % 2 == 0;
        let turn: Vec<usize> = if ahead { (0..cols).collect() } else { (0..cols).rev().collect() };
        for c in turn {
            let len = rows[c].len() as f32;
            let mut keyed: Vec<(f32, usize)> = rows[c].iter().map(|&s| {
                let ties = if ahead { &left[s] } else { &right[s] };
                let near = beside[s].map(|b| (place[b] + 0.9) / len);
                let v = if ties.is_empty() { near.unwrap_or((place[s] + 0.5) / len) } else { ties.iter().map(|t| (place[t.spot] + share(t, &spots)) / rows[spots[t.spot].col].len() as f32).sum::<f32>() / ties.len() as f32 };
                (v, s)
            }).collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
            rows[c] = keyed.into_iter().map(|k| k.1).collect();
            put(&rows[c], &mut place);
        }
        let x = crossings(&rows, &place);
        if x < best.0 { best = (x, rows.clone()) }
    }
    let rows = best.1;

    // Heights: every box as near as it gets to level with what it is tied to.
    let mut y = vec![0.0f32; spots.len()];
    for r in &rows { let mut at = 0.0; for (i, s) in r.iter().enumerate() { if i > 0 { at += between(spots[r[i - 1]].lane.is_some(), spots[*s].lane.is_some()) } y[*s] = at; at += spots[*s].h } }
    for round in 0..40 {
        let (ahead, both) = (round % 2 == 0, round >= 24);
        let turn: Vec<usize> = if ahead { (0..cols).collect() } else { (0..cols).rev().collect() };
        for c in turn {
            let want: Vec<(f32, f32)> = rows[c].iter().map(|&s| {
                let (mut sum, mut w) = (0.0, 0.0);
                if ahead || both { for t in &left[s] { sum += y[t.spot] + t.there - t.here; w += 1.0 } }
                if !ahead || both { for t in &right[s] { sum += y[t.spot] + t.there - t.here; w += 1.0 } }
                if let Some(b) = beside[s] { sum += y[b] + spots[b].h + 6.0; w += 1.0 }
                if w == 0.0 { (y[s], 0.05) } else { (sum / w, w) }
            }).collect();
            spread(&rows[c], &want, &spots, &mut y);
        }
    }
    let top = y.iter().copied().fold(f32::INFINITY, f32::min);
    for v in &mut y { *v -= top }

    let wide: Vec<f32> = (0..cols).map(|c| (0..n).filter(|i| col[*i] == c).map(|i| size[group[i]].x).fold(0.0, f32::max)).collect();
    let mut x = vec![0.0f32; cols];
    for c in 1..cols {
        // Steep lines need more room to turn.
        let steep = rows[c - 1].iter().flat_map(|s| right[*s].iter().map(|t| (y[*s] + t.here - y[t.spot] - t.there).abs())).fold(0.0, f32::max);
        x[c] = x[c - 1] + wide[c - 1] + (60.0 + steep * 0.14).min(150.0);
    }
    Island {
        cards: group.to_vec(),
        at: (0..n).map(|i| pos2(x[col[i]], y[i])).collect(),
        lanes: spots.iter().enumerate().filter_map(|(i, s)| Some(Lane { link: s.lane?, x0: x[s.col], x1: x[s.col] + wide[s.col], y: y[i] + half })).collect(),
        size: vec2(x[cols - 1] + wide[cols - 1], spots.iter().zip(&y).map(|(s, y)| y + s.h).fold(0.0, f32::max)),
    }
}

/// How many pairs stand in the wrong order: that is how many lines cross. Sorts them on the way.
fn turned(v: &mut Vec<f32>) -> usize {
    if v.len() < 2 { return 0 }
    let mut b = v.split_off(v.len() / 2);
    let mut n = turned(v) + turned(&mut b);
    let (mut i, mut j, mut out) = (0, 0, Vec::with_capacity(v.len() + b.len()));
    while i < v.len() && j < b.len() { if v[i] <= b[j] { out.push(v[i]); i += 1 } else { out.push(b[j]); j += 1; n += v.len() - i } }
    out.extend_from_slice(&v[i..]);
    out.extend_from_slice(&b[j..]);
    *v = out;
    n
}

/// Moves the spots of one column as near as possible to where each wants to be, in this order and
/// without overlap: neighbours that push each other move together.
fn spread(row: &[usize], want: &[(f32, f32)], spots: &[Spot], y: &mut [f32]) {
    let mut down = 0.0; // how far this one is below the first when they all touch
    let mut groups: Vec<(f32, f32, usize)> = vec![]; // sum, weight, how many
    let mut offs = Vec::with_capacity(row.len());
    for (i, s) in row.iter().enumerate() {
        if i > 0 { down += spots[row[i - 1]].h + between(spots[row[i - 1]].lane.is_some(), spots[*s].lane.is_some()) }
        offs.push(down);
        let (v, w) = want[i];
        groups.push(((v - down) * w, w, 1));
        while let [.., a, b] = groups.as_slice() && a.0 / a.1 > b.0 / b.1 { let (a, b) = (*a, *b); groups.truncate(groups.len() - 2); groups.push((a.0 + b.0, a.1 + b.1, a.2 + b.2)) }
    }
    let mut i = 0;
    for (sum, w, n) in groups { for _ in 0..n { y[row[i]] = sum / w + offs[i]; i += 1 } }
}

/// Makes room: everything that `pivot` lies on moves up or down, and pushes on what is in its way.
/// Call it with the places they belong to: what was pushed comes back when the pivot has passed.
/// Without a pivot all make way downwards.
pub fn settle(items: &mut [(Rect, bool)], pivot: Option<usize>) {
    let middle = pivot.map_or(f32::NEG_INFINITY, |p| items[p].0.center().y);
    let mut order: Vec<usize> = (0..items.len()).filter(|i| Some(*i) != pivot).collect();
    order.sort_by(|a, b| items[*a].0.top().total_cmp(&items[*b].0.top()));
    let (up, down): (Vec<usize>, Vec<usize>) = order.into_iter().partition(|i| items[*i].0.center().y < middle);
    let beside = |a: &Rect, b: &Rect| a.left() < b.right() - 0.5 && b.left() < a.right() - 0.5;
    let mut put: Vec<usize> = pivot.into_iter().collect();
    for i in down {
        let (r, lane) = items[i];
        let y = put.iter().filter(|j| beside(&items[**j].0, &r)).map(|j| items[*j].0.bottom() + between(items[*j].1, lane)).fold(r.top(), f32::max);
        items[i].0 = r.translate(vec2(0.0, y - r.top()));
        put.push(i);
    }
    let mut put: Vec<usize> = pivot.into_iter().collect();
    for i in up.into_iter().rev() {
        let (r, lane) = items[i];
        let y = put.iter().filter(|j| beside(&items[**j].0, &r)).map(|j| items[*j].0.top() - between(items[*j].1, lane)).fold(r.bottom(), f32::min);
        items[i].0 = r.translate(vec2(0.0, y - r.bottom()));
        put.push(i);
    }
}

/// The level nearest to `y` where a line can pass from `x0` to `x1` with nothing in its way.
pub fn free_level(items: &[(Rect, bool)], x0: f32, x1: f32, y: f32) -> f32 {
    // What stands there, with the room it keeps to a line: the middle of the line stays out of it.
    let mut no: Vec<(f32, f32)> = items.iter().filter(|(r, _)| x0 < r.right() - 0.5 && r.left() < x1 - 0.5).map(|(r, lane)| { let room = between(*lane, true) + LANE / 2.0; (r.top() - room, r.bottom() + room) }).collect();
    no.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut one: Vec<(f32, f32)> = vec![];
    for (top, low) in no { match one.last_mut() { Some(l) if top < l.1 - 0.01 => l.1 = l.1.max(low), _ => one.push((top, low)) } }
    match one.iter().find(|(top, low)| y > *top && y < *low) { Some((top, low)) => if y - top < low - y { *top } else { *low }, None => y }
}

/// Does a line from `a` to `b` have to turn round? Lines leave to the right and arrive from the left.
pub fn back(a: Pos2, b: Pos2) -> bool { b.x < a.x + 12.0 }
/// The way of a line that has to turn round: between its two boxes when there is room, else above
/// or below both, whichever is nearer.
pub fn way_back(from: Rect, to: Rect, a: Pos2, b: Pos2) -> (f32, f32, f32) {
    let room = GAP / 2.0;
    let y = if from.bottom() + 2.0 * room <= to.top() { (from.bottom() + to.top()) / 2.0 } else if to.bottom() + 2.0 * room <= from.top() { (to.bottom() + from.top()) / 2.0 } else {
        let (over, under, middle) = (from.top().min(to.top()) - room, from.bottom().max(to.bottom()) + room, (a.y + b.y) / 2.0);
        if middle - over < under - middle { over } else { under }
    };
    (b.x.min(a.x - 1.0), a.x, y)
}
/// The ways round the boxes that a line from `a` to `b` would run through, from left to right.
pub fn detour(boxes: &[Rect], a: Pos2, b: Pos2) -> Vec<(f32, f32, f32)> {
    let wide = b.x - a.x;
    if wide < 40.0 { return vec![] }
    let level = |x: f32| { let t = ((x - a.x) / wide).clamp(0.0, 1.0); a.y + (b.y - a.y) * t * t * (3.0 - 2.0 * t) };
    let mut hit: Vec<(f32, f32, f32)> = vec![];
    let mut inside: Vec<&Rect> = boxes.iter().filter(|r| r.left() > a.x - 2.0 && r.right() < b.x + 2.0).collect();
    inside.sort_by(|p, q| p.left().total_cmp(&q.left()));
    let room = (GAP - LANE) / 2.0 + LANE / 2.0;
    for r in inside {
        let y = level(r.center().x);
        if y < r.top() - 3.0 || y > r.bottom() + 3.0 { continue }
        let way = if y - r.top() < r.bottom() - y { r.top() - room } else { r.bottom() + room };
        match hit.last_mut() { Some(h) if h.1 > r.left() => { h.1 = h.1.max(r.right()); h.2 = way } _ => hit.push((r.left(), r.right(), way)) }
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Numbers that look random and are the same every time.
    struct Dice(u64);
    impl Dice { fn roll(&mut self, n: usize) -> usize { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (self.0 >> 33) as usize % n.max(1) } }
    fn made(seed: u64, n: usize, lines: usize) -> (Vec<Vec2>, Vec<Link>) {
        let mut d = Dice(seed);
        let size: Vec<Vec2> = (0..n).map(|_| vec2(216.0, 42.0 + 21.0 * d.roll(6) as f32)).collect();
        let links = (0..lines).map(|_| { let (from, to) = (d.roll(n), d.roll(n)); Link { from, out: d.roll(size[from].y as usize) as f32, to, into: d.roll(size[to].y as usize) as f32 } }).collect();
        (size, links)
    }
    fn overlaps(items: &[(Rect, bool)]) -> usize {
        let mut n = 0;
        for i in 0..items.len() { for j in 0..i { let r = items[i].0.intersect(items[j].0); if r.width() > 0.6 && r.height() > 0.6 { n += 1 } } }
        n
    }
    fn items(size: &[Vec2], p: &Plan) -> Vec<(Rect, bool)> {
        size.iter().zip(&p.at).map(|(s, a)| (Rect::from_min_size(*a, *s), false)).chain(p.lanes.iter().map(|l| (Rect::from_min_max(pos2(l.x0, l.y - LANE / 2.0), pos2(l.x1, l.y + LANE / 2.0)), true))).collect()
    }
    #[test]
    fn nothing_lies_on_anything_and_every_line_has_its_way() {
        for seed in 1..60 {
            let (size, links) = made(seed, 3 + seed as usize, seed as usize + 4);
            let p = arrange(&size, &links, vec2(1200.0, 700.0));
            assert_eq!(overlaps(&items(&size, &p)), 0, "seed {seed}");
            assert!(p.at.iter().all(|a| a.x >= -0.1 && a.y >= -0.1 && a.is_finite()), "seed {seed}");
        }
    }
    #[test]
    fn things_flow_from_left_to_right() {
        // two players into a matrix, the matrix into two rooms, one player also straight into the second room
        let size = vec![vec2(216.0, 42.0); 5];
        let l = |from, to| Link { from, out: 21.0, to, into: 21.0 };
        let p = arrange(&size, &[l(0, 2), l(1, 2), l(2, 3), l(2, 4), l(1, 4)], vec2(1200.0, 700.0));
        assert!(p.at[0].x < p.at[2].x && p.at[1].x < p.at[2].x && p.at[2].x < p.at[3].x);
        assert_eq!(p.at[3].x, p.at[4].x);
        assert_eq!(p.lanes.len(), 1, "one line goes past the matrix");
        assert_eq!(p.lanes[0].link, 4);
    }
    #[test]
    fn a_hub_with_very_many_folds() {
        let n = 60;
        let size = vec![vec2(216.0, 42.0); n + 1];
        let links: Vec<Link> = (1..=n).map(|i| Link { from: 0, out: 21.0, to: i, into: 21.0 }).collect();
        let p = arrange(&size, &links, vec2(1300.0, 700.0));
        assert!(p.size.y < 60.0 * 64.0 * 0.75, "{:?}", p.size);
        assert_eq!(overlaps(&items(&size, &p)), 0);
    }
    #[test]
    fn one_line_between_two_is_straight() {
        let p = arrange(&[vec2(216.0, 105.0), vec2(216.0, 42.0)], &[Link { from: 0, out: 73.0, to: 1, into: 21.0 }], vec2(900.0, 600.0));
        assert!((p.at[0].y + 73.0 - p.at[1].y - 21.0).abs() < 0.5);
    }
    #[test]
    fn a_circle_does_not_hang() {
        let size = vec![vec2(216.0, 63.0); 3];
        let l = |from, to| Link { from, out: 30.0, to, into: 30.0 };
        let p = arrange(&size, &[l(0, 1), l(1, 2), l(2, 0), l(1, 0), l(2, 2)], vec2(900.0, 600.0));
        assert_eq!(overlaps(&items(&size, &p)), 0);
    }
    #[test]
    fn boxes_give_way_and_come_back() {
        for seed in 1..40 {
            let (size, links) = made(seed * 7, 30, 34);
            let p = arrange(&size, &links, vec2(1200.0, 700.0));
            let home = items(&size, &p);
            let mut d = Dice(seed);
            for _ in 0..6 {
                let mut v = home.clone();
                let held = d.roll(size.len());
                v[held].0 = Rect::from_min_size(pos2(d.roll(900) as f32, d.roll(900) as f32), size[held]);
                settle(&mut v, Some(held));
                assert_eq!(overlaps(&v), 0, "seed {seed}");
            }
            let mut v = home.clone();
            settle(&mut v, None);
            assert!(v.iter().zip(&home).all(|(a, b)| (a.0.top() - b.0.top()).abs() < 0.1), "what lies well stays, seed {seed}");
        }
    }
    #[test]
    fn a_line_that_turns_round_keeps_clear_of_its_boxes() {
        let at = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(216.0, 60.0));
        for (from, to) in [(at(400.0, 100.0), at(100.0, 110.0)), (at(400.0, 100.0), at(100.0, 400.0)), (at(400.0, 400.0), at(300.0, 100.0)), (at(100.0, 100.0), at(110.0, 200.0))] {
            let (a, b) = (from.right_center(), to.left_center());
            assert!(back(a, b));
            let (x0, x1, y) = way_back(from, to, a, b);
            assert!(x0 < x1);
            assert!([from, to].iter().all(|r| y < r.top() || y > r.bottom()), "{y}");
        }
        // One above the other: the way is between them.
        assert_eq!(way_back(at(100.0, 100.0), at(110.0, 300.0), at(100.0, 100.0).right_center(), at(110.0, 300.0).left_center()).2, 230.0);
    }
    #[test]
    fn a_line_goes_round_a_box() {
        let r = Rect::from_min_size(pos2(300.0, 80.0), vec2(216.0, 60.0));
        let way = detour(&[r], pos2(200.0, 100.0), pos2(700.0, 100.0));
        assert_eq!(way.len(), 1);
        assert!(way[0].2 < 80.0, "above is nearer");
        assert!(detour(&[r], pos2(200.0, 300.0), pos2(700.0, 300.0)).is_empty());
    }
}
