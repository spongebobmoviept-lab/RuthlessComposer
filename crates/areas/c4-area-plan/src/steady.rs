//! When a plan is written anew, the cables somebody did not touch stay where they are plugged in.
//!
//! A cable that does not say which input or output it takes gets the first one that is free. So a cable that is taken
//! out before it, or one that is written in, would push it to another one. Before that happens the ends it has are
//! written into it.

use crate::{drivers::Drivers, writer::{draft, list, st, Joined, Stamp}};
use c4_ctx::Value;
use std::collections::HashMap;

/// The parts that decide where a cable goes.
const PARTS: [&str; 3] = ["devices", "cables", "rooms"];

/// Whether anything changes that can move a cable.
pub fn may_move(old: &Value, new: &Value) -> bool { !list(&old["cables"]).is_empty() && !list(&new["cables"]).is_empty() && PARTS.iter().any(|k| old[*k] != new[*k]) }

/// `new` takes the place of `old`: its cables that stand in both keep their ends. Answers with how many of them had to be told.
pub fn steady(old: &Value, new: &mut Value, dr: &Drivers, stamp: &Stamp) -> usize {
    if !may_move(old, new) { return 0 }
    let laid = |p: &Value| -> HashMap<usize, Joined> { draft(p, dr, stamp).0.joined.into_iter().filter_map(|j| Some((j.cable?, j))).collect() };
    let was = laid(old);
    let mut left: Vec<(usize, usize)> = same(list(&old["cables"]), list(&new["cables"])).into_iter().filter(|(o, _)| was.get(o).is_some_and(|j| j.named.is_some())).collect();
    let driver = |p: &Value, full: &str| list(&p["devices"]).iter().find(|d| full.eq_ignore_ascii_case(&format!("{}/{}", st(d, "room"), st(d, "name")))).map(|d| st(d, "driver"));
    let mut told = 0;
    // One that is held may push another: until nothing moves any more.
    while !left.is_empty() {
        let now = laid(new);
        let before = told;
        left.retain(|(o, n)| {
            let j = &was[o];
            let ends = |j: &Joined| (j.out.clone(), j.into.clone(), j.kind.clone());
            if now.get(n).is_some_and(|x| ends(x) == ends(j)) { return true }
            // Another driver has other connections, and a device that is gone has none.
            let (from, to) = now.get(n).map_or((&j.from, &j.to), |x| (&x.from, &x.to));
            let same = |a: &str, b: &str| driver(old, a).is_some_and(|d| driver(new, b).as_ref() == Some(&d));
            if !same(&j.from, from) || !same(&j.to, to) { return true }
            if let (Some(c), Some(ends)) = (new["cables"][*n].as_object_mut(), j.named.as_ref().and_then(Value::as_object)) { for (k, v) in ends { c.insert(k.clone(), v.clone()); } }
            told += 1;
            false
        });
        if told == before { break }
    }
    told
}

/// The cables that stand in both, by their places: the very same ones first, then those that only got another number for the papers.
fn same(old: &[Value], new: &[Value]) -> Vec<(usize, usize)> {
    let bare = |c: &Value| { let mut c = c.clone(); if let Some(o) = c.as_object_mut() { o.remove("key"); } c };
    let (mut out, mut free): (Vec<(usize, usize)>, Vec<usize>) = (vec![], (0..new.len()).collect());
    for exact in [true, false] {
        for (o, c) in old.iter().enumerate() {
            if out.iter().any(|x| x.0 == o) { continue }
            if let Some(at) = free.iter().position(|n| if exact { new[*n] == *c } else { bare(&new[*n]) == bare(c) }) { out.push((o, free.remove(at))) }
        }
    }
    out
}
