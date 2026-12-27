//! What the things of an undo step were when the step was made, to see before it runs that they still are.
//!
//! A step names items by number. When another project is put on the same controller, by this program or behind its back,
//! the same number is something else there: undoing "Kitchen renamed" would rename a bedroom of another house, and doing a
//! removal again would delete it. So each step comes with a [`Known`]: name, kind, driver and place of every item it names,
//! and the numbers and names of the whole project. It is read again just before the step runs, and anything else than the
//! same is refused.
//!
//! The steps are taken back in the opposite order, so when a step has its turn everything is again as it was right after
//! it. Our own later renames, moves and removals need no bookkeeping for that. Only what was made again has another number;
//! [`crate::History::renumbered`] says which.

use crate::{Items, Value};
use c4_core::decode::ItemNode;
use c4_core::item_type::{DRIVER, PROJECT, PROXY};
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// One item as people and the controller know it.
#[derive(Clone, Debug, PartialEq)]
struct Thing {
    name: String,
    kind: (i64, String),
    /// The names of what it is in, outermost first, without the project.
    place: Vec<String>,
}

/// What a step was about when it was made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    /// Every item of the project: number, and a mark of its kind, driver and name.
    all: Arc<HashMap<i64, u64>>,
    /// The name of the project.
    project: String,
    /// The items the step names. `None`: that number was nobody's.
    named: BTreeMap<i64, Option<Thing>>,
}

/// Why a step must not run.
#[derive(Clone, Debug, PartialEq)]
pub enum Differs {
    /// Another project is on the controller.
    Project(String),
    /// Something the step names is something else now, or gone.
    Item(String),
}

/// The project by number, for a few lookups in a row.
struct Look<'a>(HashMap<i64, &'a ItemNode>);
impl<'a> Look<'a> {
    fn new(items: &'a Items) -> Look<'a> {
        Look(items.all().into_iter().map(|n| (n.id, n)).collect())
    }
    fn thing(&self, id: i64) -> Option<Thing> {
        let n = self.0.get(&id)?;
        let (mut place, mut up) = (Vec::new(), n.parent);
        while let Some(p) = self.0.get(&up).filter(|p| p.item_type != PROJECT && place.len() < 64) {
            if p.item_type != DRIVER {
                place.push(p.name.clone());
            }
            up = p.parent;
        }
        place.reverse();
        Some(Thing { name: shown(n).to_string(), kind: kind(n), place })
    }
    fn project(&self) -> String {
        self.0.values().filter(|n| n.item_type == PROJECT).min_by_key(|n| n.id).map(|n| n.name.clone()).unwrap_or_default()
    }
}
fn kind(n: &ItemNode) -> (i64, String) {
    (n.item_type, n.driver_file.clone().unwrap_or_default())
}
/// The name people see. The driver item under a device is not in the tree and has a name of its own, which is another one
/// when the device was made again: there the name of the device counts.
fn shown(n: &ItemNode) -> &str {
    let row = || n.children.iter().find(|c| c.item_type == PROXY);
    &if n.item_type == DRIVER { row().unwrap_or(n) } else { n }.name
}
fn mark(n: &ItemNode) -> u64 {
    let mut h = DefaultHasher::new();
    (kind(n), shown(n)).hash(&mut h);
    h.finish()
}
/// The number that stands for `id` now: the last one it was made again under. One that is in the project means itself.
fn now_of(map: &HashMap<i64, i64>, id: i64, there: impl Fn(i64) -> bool) -> i64 {
    let mut at = id;
    for _ in 0..=map.len() {
        if there(at) {
            return at;
        }
        let Some(next) = map.get(&at) else { break };
        at = *next;
    }
    id
}
/// Every whole number in the arguments with the name it stands under. What only looks like an item is no harm: that item
/// is then watched too.
fn numbers(key: &str, v: &Value, out: &mut Vec<(String, i64)>) {
    match v {
        Value::Number(n) => out.extend(n.as_i64().filter(|n| *n > 0).map(|n| (key.to_string(), n))),
        Value::Array(a) => a.iter().for_each(|v| numbers(key, v, out)),
        // A token, and the old numbers of what came back.
        Value::Object(o) => o.iter().filter(|(k, _)| !["moved", "what", "was", "known_as"].contains(&k.as_str())).for_each(|(k, v)| numbers(k, v, out)),
        _ => {}
    }
}

impl Known {
    /// The things these calls (area, op, arguments) name, as they are in the project now.
    pub fn of<'a>(items: &Items, calls: impl Iterator<Item = (&'a str, &'a str, &'a Value)>) -> Known {
        let look = Look::new(items);
        let mut named = BTreeMap::new();
        for (area, op, args) in calls {
            let mut ids = Vec::new();
            numbers("", args, &mut ids);
            for (key, id) in ids {
                // Of a number that is nobody's now: it has to be nobody's then too, or a removal hits a stranger.
                let own = area == "system" && ["id", "ids", "added", "under"].contains(&key.as_str());
                match look.thing(id) {
                    None if own => drop(named.entry(id).or_insert(None)),
                    None => {}
                    t => drop(named.insert(id, t)),
                }
                // What is taken away goes with everything in it.
                if own && op == "remove" {
                    for n in look.0.get(&id).into_iter().flat_map(|n| n.walk()) {
                        named.insert(n.id, look.thing(n.id));
                    }
                }
            }
        }
        Known { all: Arc::new(look.0.iter().map(|(id, n)| (*id, mark(n))).collect()), project: look.project(), named }
    }
    /// Keep one copy of a project that is the same in two steps.
    pub(crate) fn share(&mut self, with: &Known) {
        if self.all == with.all {
            self.all = with.all.clone();
        }
    }
    /// Is all of it still so? `moved`: what was made again since, old number to new.
    pub fn check(&self, items: &Items, moved: &HashMap<i64, i64>) -> Result<(), Differs> {
        let look = Look::new(items);
        let there = |id| look.0.contains_key(&id);
        let same = self.all.iter().filter(|(id, m)| look.0.get(&now_of(moved, **id, there)).is_some_and(|n| mark(n) == **m)).count();
        let project = look.project();
        if project != self.project || same * 2 < self.all.len() {
            let called = if project != self.project { format!(" It is called \"{project}\"; this was done in \"{}\".", self.project) } else { String::new() };
            return Err(Differs::Project(format!("Another project is on the controller now.{called}")));
        }
        for (id, was) in &self.named {
            let at = if was.is_some() { now_of(moved, *id, there) } else { *id };
            let say = |t: &Thing| if t.place.is_empty() { format!("\"{}\"", t.name) } else { format!("\"{}\" in {}", t.name, t.place.last().unwrap()) };
            let why = match (was, look.thing(at)) {
                (None, None) => continue,
                (Some(a), Some(b)) if *a == b => continue,
                (Some(a), None) => format!("{} is not in the project any more.", say(a)),
                (None, Some(b)) => format!("Number {id} was free when this was done, and is {} now.", say(&b)),
                (Some(a), Some(b)) if (&a.name, &a.place) == (&b.name, &b.place) => format!("{} has another driver now.", say(a)),
                (Some(a), Some(b)) => format!("What was {} when this was done is {} now.", say(a), say(&b)),
            };
            return Err(Differs::Item(why));
        }
        Ok(())
    }
}
