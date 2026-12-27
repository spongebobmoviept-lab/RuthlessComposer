//! Whether an item tree that was read a moment ago is still the one of now.
//!
//! On a real house the tree is over a megabyte, and over a remote connection it takes seconds. So it is only read again
//! when something can have changed it. What can: a change of our own, and what the controller tells. Both are written
//! down here in the order they went over the wire, by the connection itself, before anybody who waits for an answer gets
//! it. A tree that was asked for after the last of them is the one of now.
//!
//! What the controller tells comes a little after the answer to the change itself, often when the new tree was asked for
//! already. A notice says which item it is about: when the tree has that new item, or no longer has the one that went, or
//! has that name, it says nothing new. Anything else makes the tree old, also when it is not known what it means.

use crate::response::Event;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

/// One thing that can have changed the tree.
#[derive(Debug, Clone, PartialEq)]
enum News {
    /// This item is there now.
    Added(i64),
    /// This item is gone.
    Removed(i64),
    /// This item has this name now.
    Named(i64, String),
    /// Something in the data of an item. Which items there are, where they stand and what they are called has notices of
    /// its own.
    Data,
    /// Anything else: a change of our own, a move, another project.
    Any,
}

/// How many are kept. A tree that is older than all of them is old.
const KEPT: usize = 1024;

#[derive(Debug, Default)]
struct Notes {
    /// How many there were so far.
    count: u64,
    last: VecDeque<News>,
}

/// What one connection knows about changes of the item tree.
#[derive(Debug, Default)]
pub struct Tree {
    notes: Mutex<Notes>,
    /// Calls that change anything at all, each counted when it goes out and when it ended.
    writes: AtomicU64,
    /// The controller was asked to tell what changes, and said yes.
    tells: AtomicBool,
}

/// A moment on a connection: what was asked after it has everything from before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mark {
    notes: u64,
    writes: u64,
}

impl Mark {
    /// The news up to `now` was looked at. Our own changes still count from before.
    pub fn seen(self, now: Mark) -> Mark {
        Mark { notes: self.notes.max(now.notes), ..self }
    }
}

impl Tree {
    fn note(&self, news: News) {
        let mut n = self.notes.lock().unwrap();
        n.count += 1;
        n.last.push_back(news);
        if n.last.len() > KEPT {
            n.last.pop_front();
        }
    }

    /// Now.
    pub fn mark(&self) -> Mark {
        Mark { writes: self.writes.load(Ordering::SeqCst), notes: self.notes.lock().unwrap().count }
    }

    /// A call that changes something goes out, or ended.
    pub(crate) fn wrote(&self, method: &str) {
        self.writes.fetch_add(1, Ordering::SeqCst);
        if !leaves_the_tree(method) {
            self.note(News::Any);
        }
    }

    /// The controller tells something.
    pub(crate) fn heard(&self, ev: &Event) {
        let id = ev.param_i64("iditem");
        self.note(match (ev.name.as_str(), id) {
            ("OnItemAdded", Some(id)) => News::Added(id),
            ("OnItemRemoved", Some(id)) => News::Removed(id),
            ("OnItemNameChanged", Some(id)) => match ev.param_text("name") {
                Some(name) => News::Named(id, name.to_string()),
                None => News::Any,
            },
            ("OnItemDataChanged" | "OnDeviceDataChanged", _) => News::Data,
            (n, _) if n.starts_with("OnItem") || n.starts_with("OnProject") && n != "OnProjectPropertyChanged" => News::Any,
            _ => return,
        });
    }

    /// It told something that could not be read.
    pub(crate) fn unread(&self) {
        self.note(News::Any);
    }

    /// The controller was asked to tell what changes (or not to any more).
    pub(crate) fn tell(&self, on: bool) {
        self.tells.store(on, Ordering::SeqCst);
    }

    /// Does the controller tell what changes?
    pub fn tells(&self) -> bool {
        self.tells.load(Ordering::SeqCst)
    }

    /// Is a tree that was asked for at `mark` still the one of now? `name`: what the tree calls this item, if it has it.
    pub fn same_since(&self, mark: Mark, name: impl Fn(i64) -> Option<String>) -> bool {
        self.same(mark, name, false)
    }

    /// Does it still say which items there are, where they stand and what they are called? What else it holds of them can be
    /// old.
    pub fn same_names_since(&self, mark: Mark, name: impl Fn(i64) -> Option<String>) -> bool {
        self.same(mark, name, true)
    }

    fn same(&self, mark: Mark, name: impl Fn(i64) -> Option<String>, only_names: bool) -> bool {
        let n = self.notes.lock().unwrap();
        let new = n.count.saturating_sub(mark.notes) as usize;
        new <= n.last.len()
            && n.last.iter().rev().take(new).all(|news| match news {
                News::Added(id) => name(*id).is_some(),
                News::Removed(id) => name(*id).is_none(),
                News::Named(id, called) => name(*id).as_ref() == Some(called),
                News::Data => only_names,
                News::Any => false,
            })
    }

    /// Was nothing at all changed over this connection since `mark`?
    pub fn no_writes_since(&self, mark: Mark) -> bool {
        self.writes.load(Ordering::SeqCst) == mark.writes
    }
}

/// Calls that change something, but never which items there are, where they stand or what they are called. By name: a
/// call that is not known here can change the tree.
fn leaves_the_tree(method: &str) -> bool {
    [
        "SendToDevice", "SendToDeviceAsync", "AddCodeItem", "AddCodeItemExp", "AddCodeItemToExpression", "EnableCodeItem",
        "MoveCodeItem", "RemoveCodeItem", "UpdateCodeItemCommand", "UpdateCodeItemCreator", "AddBinding", "RemoveBinding",
        "AddNetworkBinding", "RemoveNetworkBinding", "AddVariable", "ModifyVariable", "RemoveVariable", "RenameVariable",
        "ExecuteCommand",
    ]
    .iter()
    .any(|m| method.eq_ignore_ascii_case(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tells(name: &str, params: &str) -> Event {
        Event::parse(format!("<c4soap async=\"1\" name=\"{name}\">{params}</c4soap>")).unwrap()
    }
    fn id(n: i64) -> String {
        format!("<param name=\"iditem\" type=\"ulong\">{n}</param>")
    }
    /// A tree with one item, 5, the Kitchen.
    fn has(n: i64) -> Option<String> {
        (n == 5).then(|| "Kitchen".to_string())
    }

    #[test]
    fn what_the_tree_has_already_is_no_news() {
        let t = Tree::default();
        let m = t.mark();
        t.heard(&tells("OnItemAdded", &id(5)));
        t.heard(&tells("OnItemRemoved", &id(6)));
        t.heard(&tells("OnItemNameChanged", &(id(5) + "<param name=\"name\" type=\"string\">Kitchen</param>")));
        t.heard(&tells("OnVariableChanged", &id(5)));
        t.heard(&tells("OnAlive", ""));
        assert!(t.same_since(m, has));
    }

    #[test]
    fn anything_else_makes_it_old() {
        let old = |name: &str, params: &str| {
            let t = Tree::default();
            let m = t.mark();
            t.heard(&tells(name, params));
            let was = !t.same_since(m, has);
            // One that was asked for afterwards has it.
            assert!(t.same_since(t.mark(), has));
            was
        };
        assert!(old("OnItemAdded", &id(6)), "it is not in the tree yet");
        assert!(old("OnItemRemoved", &id(5)), "it is still in the tree");
        assert!(old("OnItemNameChanged", &(id(5) + "<param name=\"name\" type=\"string\">Den</param>")));
        assert!(old("OnItemNameChanged", &id(5)), "it does not say the name");
        assert!(old("OnItemMoved", &id(5)));
        assert!(old("OnItemDataChanged", &id(5)));
        assert!(old("OnDeviceDataChanged", &id(5)));
        assert!(old("OnItemAdded", ""), "it does not say which one");
        assert!(old("OnItemSomethingNew", &id(5)));
        assert!(old("OnProjectChanged", ""));
        assert!(old("OnProjectLoaded", ""));
    }

    #[test]
    fn added_and_gone_again_is_old_whatever_came_first() {
        let t = Tree::default();
        let m = t.mark();
        t.heard(&tells("OnItemAdded", &id(5)));
        t.heard(&tells("OnItemRemoved", &id(5)));
        assert!(!t.same_since(m, has));
    }

    #[test]
    fn our_own_changes_count_too() {
        let t = Tree::default();
        let m = t.mark();
        t.wrote("SendToDevice");
        t.wrote("RemoveBinding");
        assert!(t.same_since(m, has) && !t.no_writes_since(m), "neither touches the tree, but something was changed");
        for call in ["AddItem", "AddDevice", "RemoveItem", "EditItemName", "MoveItem", "EditItemData", "Download", "New", "SomethingNew"] {
            let m = t.mark();
            t.wrote(call);
            assert!(!t.same_since(m, has), "{call}");
        }
    }

    #[test]
    fn a_tree_older_than_all_that_is_kept_is_old() {
        let t = Tree::default();
        let m = t.mark();
        for _ in 0..KEPT {
            t.heard(&tells("OnItemAdded", &id(5)));
        }
        assert!(t.same_since(m, has));
        t.heard(&tells("OnItemAdded", &id(5)));
        assert!(!t.same_since(m, has), "what the first one said is not known any more");
    }
}
