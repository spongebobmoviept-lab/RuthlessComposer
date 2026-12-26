//! Names, rooms and kinds of project items, looked up once per op.
//!
//! In the project a device is two or more items: the driver item (type 6, named after the
//! model, "Example AVR-100") and under it one item per proxy (type 7, carrying the name the
//! user gave, "Receiver"). Composer shows the driver and its first proxy as ONE entry under
//! the proxy's name, and further proxies ("tuner", "dock") as its children. Connections are
//! spread over both items (control ports on the driver, audio and video on the proxy), so
//! everything here treats the pair as one device.

use std::collections::HashMap;

use c4_ctx::c4_core::decode::ItemNode;
use c4_ctx::c4_core::item_type;
use c4_ctx::{item_type_name, json, Items, Value};

/// An index over the project tree.
pub struct Names<'a> {
    by_id: HashMap<i64, &'a ItemNode>,
    /// Which one an item is when the tree is read from top to bottom.
    place: HashMap<i64, usize>,
}

fn first_proxy(n: &ItemNode) -> Option<&ItemNode> {
    if n.item_type != item_type::DRIVER {
        return None;
    }
    n.children.iter().find(|c| c.item_type == item_type::PROXY)
}

fn file(n: &ItemNode) -> Option<String> {
    n.driver_file.clone().or_else(|| n.driver_ref.clone())
}

impl<'a> Names<'a> {
    /// Index every item of the tree.
    pub fn new(items: &'a Items) -> Names<'a> {
        Names {
            by_id: items.all().into_iter().map(|n| (n.id, n)).collect(),
            place: items.all().into_iter().enumerate().map(|(i, n)| (n.id, i)).collect(),
        }
    }

    /// The item, if the project has it.
    pub fn get(&self, id: i64) -> Option<&'a ItemNode> {
        self.by_id.get(&id).copied()
    }

    /// The name to show: a driver item goes by its first proxy's name (what the user called
    /// the device). "Item 12" when the project tree does not list the id.
    pub fn name(&self, id: i64) -> String {
        match self.get(id) {
            Some(n) => {
                let shown = first_proxy(n).unwrap_or(n);
                if shown.name.trim().is_empty() {
                    format!("Item {id}")
                } else {
                    shown.name.clone()
                }
            }
            None => format!("Item {id}"),
        }
    }

    /// Which one the item is when the project tree is read from top to bottom.
    pub fn place(&self, id: i64) -> Option<usize> {
        self.place.get(&id).copied()
    }

    /// The driver item a device belongs to: itself, or the one a proxy sits under.
    pub fn driver_item(&self, id: i64) -> i64 {
        match self.get(id) {
            Some(n) if n.item_type == item_type::PROXY => self.get(n.parent).filter(|p| p.item_type == item_type::DRIVER).map_or(id, |p| p.id),
            _ => id,
        }
    }

    /// The model: the name of the driver item the device belongs to ("Example AVR-100"), when
    /// the device goes by another name.
    pub fn model(&self, id: i64) -> Option<String> {
        let n = self.get(id)?;
        let driver = if n.item_type == item_type::DRIVER { n } else { self.get(n.parent).filter(|p| p.item_type == item_type::DRIVER)? };
        Some(driver.name.trim().to_string()).filter(|m| !m.is_empty() && *m != self.name(id))
    }

    /// "room", "device", "proxy", ... or "other" when the tree does not list the item.
    pub fn kind(&self, id: i64) -> &'static str {
        self.get(id).map(|n| item_type_name(n.item_type)).unwrap_or("other")
    }

    /// The room the item is in (the item itself when it is a room).
    pub fn room(&self, id: i64) -> Option<&'a ItemNode> {
        let mut cur = self.get(id);
        let mut hops = 0;
        while let Some(n) = cur {
            if n.item_type == item_type::ROOM {
                return Some(n);
            }
            hops += 1;
            if n.parent <= 0 || hops > 64 {
                return None;
            }
            cur = self.get(n.parent);
        }
        None
    }

    /// The entry of the tree that stands for this item: the driver item for a driver or its
    /// first proxy, the item itself otherwise.
    pub fn node_id(&self, id: i64) -> i64 {
        match self.get(id) {
            Some(n) if n.item_type == item_type::PROXY => match self.get(n.parent) {
                Some(p) if first_proxy(p).map(|f| f.id) == Some(id) => p.id,
                _ => id,
            },
            _ => id,
        }
    }

    /// The items one tree entry stands for: a driver with its first proxy (asked by either
    /// id), or the item alone.
    pub fn group(&self, id: i64) -> Vec<i64> {
        let node = self.node_id(id);
        match self.get(node).and_then(first_proxy) {
            Some(p) => vec![node, p.id],
            None => vec![id],
        }
    }

    /// The file that says what kind of thing this is, for the icon: the proxy file of a
    /// device (`light_v2.c4i`, `tv.c4i`), else the item's own driver file.
    pub fn kind_file(&self, id: i64) -> Option<String> {
        let n = self.get(id)?;
        match first_proxy(n) {
            Some(p) => file(p),
            None => file(n),
        }
    }

    /// `{ id, node_id, name, kind, room_id, room, driver, model }` of one item.
    pub fn describe(&self, id: i64) -> Value {
        let room = self.room(id);
        let node = self.get(id);
        json!({
            "id": id,
            "node_id": self.node_id(id),
            "name": self.name(id),
            "kind": self.kind(id),
            "in_project": node.is_some(),
            "room_id": room.map(|r| r.id),
            "room": room.map(|r| r.name.clone()),
            "driver": self.kind_file(id),
            // The driver item's own name is the model ("Example AVR-100").
            "model": node.filter(|n| n.item_type == item_type::DRIVER).map(|n| n.name.clone()),
        })
    }
}

/// Counts of connection points of one item.
#[derive(Default, Clone, Copy)]
pub struct Count {
    /// Connection points (driver links left out).
    pub points: usize,
    /// How many of them are connected.
    pub bound: usize,
}

impl std::ops::Add for Count {
    type Output = Count;
    fn add(self, o: Count) -> Count {
        Count {
            points: self.points + o.points,
            bound: self.bound + o.bound,
        }
    }
}

/// The tree as Connections shows it: a driver and its first proxy are one entry under the
/// proxy's name, agents without connection points are left out.
pub fn display_tree(nodes: &[ItemNode], counts: &HashMap<i64, Count>) -> Vec<Value> {
    let count = |id: i64| counts.get(&id).copied().unwrap_or_default();
    let mut out = Vec::new();
    for n in nodes {
        if n.item_type == item_type::AGENT && count(n.id).points == 0 {
            continue;
        }
        match first_proxy(n) {
            Some(first) => {
                let c = count(n.id) + count(first.id);
                let rest: Vec<ItemNode> = n.children.iter().filter(|c| c.id != first.id).cloned().collect();
                out.push(json!({
                    "id": n.id,
                    "ids": [n.id, first.id],
                    "name": if first.name.trim().is_empty() { n.name.clone() } else { first.name.clone() },
                    "model": n.name,
                    "kind": "device",
                    "driver": file(first),
                    "points": c.points,
                    "bound": c.bound,
                    "children": display_tree(&rest, counts),
                }));
            }
            None => {
                let c = count(n.id);
                out.push(json!({
                    "id": n.id,
                    "ids": [n.id],
                    "name": n.name,
                    "model": Value::Null,
                    "kind": item_type_name(n.item_type),
                    "driver": file(n),
                    "points": c.points,
                    "bound": c.bound,
                    "children": display_tree(&n.children, counts),
                }));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: i64, name: &str, t: i64, parent: i64, file: &str, children: Vec<ItemNode>) -> ItemNode {
        ItemNode {
            id,
            name: name.to_string(),
            item_type: t,
            parent,
            driver_file: if file.is_empty() { None } else { Some(file.to_string()) },
            children,
            ..Default::default()
        }
    }

    fn sample() -> Vec<ItemNode> {
        vec![node(
            1,
            "Project",
            item_type::PROJECT,
            0,
            "",
            vec![
                node(2, "Scheduler", item_type::AGENT, 1, "agent.c4i", vec![]),
                node(
                    8,
                    "Living Room",
                    item_type::ROOM,
                    1,
                    "roomdevice.c4i",
                    vec![
                        node(
                            10,
                            "Example AVR-100",
                            item_type::DRIVER,
                            8,
                            "avr.c4i",
                            vec![
                                node(11, "Receiver", item_type::PROXY, 10, "receiver.c4i", vec![]),
                                node(12, "tuner", item_type::PROXY, 10, "tuner.c4i", vec![]),
                            ],
                        ),
                        node(20, "Remote", item_type::PROXY, 8, "remote.c4i", vec![]),
                    ],
                ),
            ],
        )]
    }

    #[test]
    fn a_driver_and_its_first_proxy_are_one_entry() {
        let mut counts = HashMap::new();
        counts.insert(10, Count { points: 1, bound: 1 });
        counts.insert(11, Count { points: 5, bound: 2 });
        counts.insert(12, Count { points: 3, bound: 0 });
        let tree = display_tree(&sample(), &counts);
        // The agent without connection points is left out.
        let project = &tree[0];
        assert_eq!(project["children"].as_array().unwrap().len(), 1);
        let room = &project["children"][0];
        let avr = &room["children"][0];
        assert_eq!(avr["name"], "Receiver");
        assert_eq!(avr["model"], "Example AVR-100");
        assert_eq!(avr["ids"], json!([10, 11]));
        assert_eq!((avr["points"].as_u64(), avr["bound"].as_u64()), (Some(6), Some(3)));
        assert_eq!(avr["driver"], "receiver.c4i");
        // The second proxy is its own entry under the device.
        assert_eq!(avr["children"][0]["name"], "tuner");
        assert_eq!(avr["children"][0]["ids"], json!([12]));
        assert_eq!(room["children"][1]["name"], "Remote");
    }
}
