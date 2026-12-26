//! Tables whose columns depend on the room. The kit's table sorts and searches by the columns that it
//! shows, and knows the sorted one by its place. Here a column that has no room just now still counts:
//! the order stays when the details open, and "sonos" finds a speaker without the column "Maker".
use crate::room::scaled;
use kit::table::{TableOut, natural};
use kit::{Column, Table};
use std::borrow::Cow;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Rows {
    pub find: String,
    /// What the table shows: numbers of rows, searched and in order.
    pub order: Vec<usize>,
    /// Rows on the background of the selection: all that is painted on them wears its ink.
    pub lit: BTreeSet<i64>,
    by: Option<(&'static str, bool)>,
    cols: Vec<&'static str>,
    focused: bool,
}
impl Rows {
    /// The first of these that fits, or the last one, for the letters in use now.
    pub fn fit(room: f32, sets: &[&[Column]]) -> Vec<Column> {
        let set = sets.iter().find(|s| scaled(s.iter().map(|c| c.width).sum()) <= room).or(sets.last()).copied().unwrap_or(&[]);
        set.iter().map(|c| Column { width: scaled(c.width), ..*c }).collect()
    }
    /// Before the table is drawn. `says`: what the column with this key says about a row; `all`: every
    /// key that is searched.
    pub fn arrange<'t>(&mut self, table: &mut Table, cols: &[Column], mut rows: Vec<usize>, all: &[&str], says: impl Fn(usize, &str) -> Cow<'t, str>) {
        renew(table, &mut self.cols, cols);
        let find = self.find.trim().to_lowercase();
        let has = |r: usize, keys: &mut dyn Iterator<Item = &str>| { let t = keys.map(|k| says(r, k)).collect::<Vec<_>>().join(" ").to_lowercase(); find.split_whitespace().all(|w| t.contains(w)) };
        if !find.is_empty() { rows.retain(|r| has(*r, &mut all.iter().copied())) }
        if let Some((key, up)) = self.by {
            let mut v: Vec<(Cow<str>, usize)> = rows.iter().map(|r| (says(*r, key), *r)).collect();
            v.sort_by(|(a, _), (b, _)| a.is_empty().cmp(&b.is_empty()).then_with(|| if up { natural(a, b) } else { natural(b, a) }));
            rows = v.into_iter().map(|(_, r)| r).collect();
        }
        table.sort = self.by.and_then(|(k, up)| Some((cols.iter().position(|c| c.key == k)?, up)));
        // The table marks what was searched, but only if it would find the same rows.
        table.filter = if rows.iter().all(|r| has(*r, &mut cols.iter().map(|c| c.key))) { self.find.clone() } else { String::new() };
        self.lit = if self.focused { table.selected.clone() } else { BTreeSet::new() };
        self.order = rows;
    }
    /// After it was drawn: somebody may have clicked on a title.
    pub fn after(&mut self, table: &Table, out: &TableOut) {
        self.focused = out.focused;
        match table.sort {
            Some((i, up)) => self.by = self.cols.get(i).map(|k| (*k, up)),
            None if self.by.is_some_and(|(k, _)| self.cols.contains(&k)) => self.by = None,
            None => {}
        }
    }
}
/// Other columns than before: the table keeps the widths that somebody dragged and the sorted column
/// by their places, and those belong to the columns that were there.
pub fn renew(table: &mut Table, was: &mut Vec<&'static str>, cols: &[Column]) {
    let now: Vec<&'static str> = cols.iter().map(|c| c.key).collect();
    if *was == now { return }
    let old = std::mem::take(table);
    table.sort = old.sort.and_then(|(i, up)| { let k = was.get(i)?; Some((now.iter().position(|n| n == k)?, up)) });
    (table.selected, table.cursor, table.rows) = (old.selected, old.cursor, old.rows);
    *was = now;
}
