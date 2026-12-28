//! Small shared pieces: a name index over the project tree, and a generic "rows out of any
//! reply" reader so a diagnostics page shows whatever the Director sends, whatever its
//! version calls the fields.

use c4_ctx::c4_core::{decode::ItemNode, item_type, Element};
use c4_ctx::{item_type_name, json, Items, Value};
use std::collections::HashMap;

pub use c4_ctx::in_words;

/// What the pages need to know about one project item.
#[derive(Debug, Clone, Default)]
pub struct Who {
    pub name: String,
    pub item_type: i64,
    /// The room the item is in (0 when it is not inside a room).
    pub room_id: i64,
    pub room: String,
}

/// Every item by id, with its room worked out once.
pub struct Names {
    map: HashMap<i64, Who>,
}

impl Names {
    pub fn new(items: &Items) -> Names {
        /// A driver with one part is that part to a person: the tree shows the part, and that is what gets renamed.
        fn called(n: &ItemNode) -> &ItemNode {
            let mut parts = n.children.iter().filter(|c| c.item_type == item_type::PROXY);
            match (n.item_type == item_type::DRIVER, parts.next(), parts.next()) { (true, Some(one), None) => one, _ => n }
        }
        fn go(n: &ItemNode, room: (i64, &str), map: &mut HashMap<i64, Who>) {
            let room = if n.item_type == item_type::ROOM { (n.id, n.name.as_str()) } else { room };
            map.insert(
                n.id,
                Who {
                    name: c4_area_programming::shown_name(called(n)).to_string(),
                    item_type: n.item_type,
                    room_id: if n.item_type == item_type::ROOM { 0 } else { room.0 },
                    room: if n.item_type == item_type::ROOM { String::new() } else { room.1.to_string() },
                },
            );
            for c in &n.children {
                go(c, room, map);
            }
        }
        let mut map = HashMap::new();
        for n in &items.tree {
            go(n, (0, ""), &mut map);
        }
        Names { map }
    }

    pub fn get(&self, id: i64) -> Option<&Who> {
        self.map.get(&id)
    }

    /// The item's name, or `#id` when the project tree does not have it.
    pub fn name(&self, id: i64) -> String {
        match self.map.get(&id) {
            Some(w) if !w.name.is_empty() => w.name.clone(),
            // The Variables agent owns every variable made by hand and is not in the tree.
            _ if id == 100001 => "Variables agent".to_string(),
            _ => format!("#{id}"),
        }
    }

    pub fn room(&self, id: i64) -> String {
        self.map.get(&id).map(|w| w.room.clone()).unwrap_or_default()
    }

    pub fn room_id(&self, id: i64) -> i64 {
        self.map.get(&id).map(|w| w.room_id).unwrap_or(0)
    }

    pub fn kind(&self, id: i64) -> &'static str {
        self.map.get(&id).map(|w| item_type_name(w.item_type)).unwrap_or("other")
    }

    /// `Room->Name`, the way Composer writes a device in a sentence.
    pub fn label(&self, id: i64) -> String {
        match self.map.get(&id) {
            Some(w) if !w.room.is_empty() => format!("{}->{}", w.room, w.name),
            Some(w) => w.name.clone(),
            None => format!("#{id}"),
        }
    }
}

/// A table read out of a reply without knowing its field names in advance.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Rows {
    /// Column keys in the order they first appear.
    pub columns: Vec<String>,
    /// One object per record.
    pub rows: Vec<Value>,
}

fn leaf_value(e: &Element) -> Value {
    if e.children.is_empty() {
        Value::String(e.text.trim().to_string())
    } else {
        e.to_json()
    }
}

/// One record element as a flat object: its attributes, then each child (leaf: its text;
/// nested: compact JSON). A repeated child name becomes an array.
pub fn record(e: &Element) -> (Vec<String>, Value) {
    let mut keys: Vec<String> = Vec::new();
    let mut map = serde_json::Map::new();
    for (k, v) in &e.attrs {
        keys.push(k.clone());
        map.insert(k.clone(), Value::String(v.clone()));
    }
    for c in &e.children {
        let v = leaf_value(c);
        match map.get_mut(&c.name) {
            Some(Value::Array(a)) if e.children.iter().filter(|x| x.name == c.name).count() > 1 => a.push(v),
            Some(existing) => {
                let first = existing.take();
                *existing = Value::Array(vec![first, v]);
            }
            None => {
                keys.push(c.name.clone());
                map.insert(c.name.clone(), v);
            }
        }
    }
    if e.children.is_empty() && !e.text.trim().is_empty() {
        keys.push("value".to_string());
        map.insert("value".to_string(), Value::String(e.text.trim().to_string()));
    }
    (keys, Value::Object(map))
}

/// Every element named `name` anywhere in `root`, as rows.
pub fn rows_named(root: &Element, name: &str) -> Rows {
    let mut out = Rows::default();
    for e in root.iter(name) {
        let (keys, row) = record(e);
        for k in keys {
            if !out.columns.contains(&k) {
                out.columns.push(k);
            }
        }
        out.rows.push(row);
    }
    out
}

/// Rows out of a reply whose record name we do not want to hard-code: the records are the
/// children of the first container under the root (`<servers><server/>..</servers>`), or
/// the children of the root when there is no container.
pub fn rows_auto(root: &Element) -> (String, Rows) {
    let container = match root.children.as_slice() {
        [only] if !only.children.is_empty() => only,
        _ => root,
    };
    let mut out = Rows::default();
    let mut record_name = String::new();
    for e in &container.children {
        if e.name == "param" {
            continue;
        }
        if record_name.is_empty() {
            record_name = e.name.clone();
        }
        let (keys, mut row) = record(e);
        if e.name != record_name {
            // Mixed record kinds: say which one each row is.
            if let Some(m) = row.as_object_mut() {
                m.insert("kind".to_string(), json!(e.name));
            }
            if !out.columns.contains(&"kind".to_string()) {
                out.columns.insert(0, "kind".to_string());
            }
        }
        for k in keys {
            if !out.columns.contains(&k) {
                out.columns.push(k);
            }
        }
        out.rows.push(row);
    }
    (record_name, out)
}

/// The first integer found under any of these keys of a row.
pub fn row_i64(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|k| match row.get(*k) {
        Some(Value::String(s)) => s.trim().parse().ok(),
        Some(Value::Number(n)) => n.as_i64(),
        _ => None,
    })
}

/// Add `device` (name) and `room` to every row that carries a device id under one of the
/// usual keys, so a person does not have to look ids up.
pub fn join_names(rows: &mut Rows, names: &Names) {
    const KEYS: &[&str] = &["iddevice", "deviceid", "idDevice", "deviceId", "device_id", "id"];
    let mut any = false;
    for row in rows.rows.iter_mut() {
        let Some(id) = row_i64(row, KEYS) else { continue };
        let Some(w) = names.get(id) else { continue };
        if let Some(m) = row.as_object_mut() {
            m.insert("device".to_string(), json!(w.name));
            m.insert("room".to_string(), json!(w.room));
            any = true;
        }
    }
    if any {
        for k in ["room", "device"] {
            if !rows.columns.iter().any(|c| c == k) {
                rows.columns.insert(0, k.to_string());
            }
        }
    }
}

/// Scalar text of a reply: the body text, or the XML of the body when it is a tree.
pub fn scalar(root: &Element) -> String {
    let t = root.text.trim();
    if !t.is_empty() || root.children.is_empty() {
        return t.to_string();
    }
    if let [only] = root.children.as_slice() {
        if only.children.is_empty() {
            return only.text.trim().to_string();
        }
    }
    root.inner_xml()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_from_unknown_shapes() {
        let root = Element::parse(
            r#"<c4soap name="X" result="1"><servers><server id="1"><name>A</name><port>80</port></server><server id="2"><name>B</name><tls>1</tls></server></servers></c4soap>"#,
        )
        .unwrap();
        let (name, rows) = rows_auto(&root);
        assert_eq!(name, "server");
        assert_eq!(rows.columns, vec!["id", "name", "port", "tls"]);
        assert_eq!(rows.rows.len(), 2);
        assert_eq!(rows.rows[1]["name"], "B");
        assert_eq!(row_i64(&rows.rows[1], &["id"]), Some(2));

        let named = rows_named(&root, "server");
        assert_eq!(named.rows.len(), 2);
    }

    #[test]
    fn record_keeps_repeats_and_text() {
        let e = Element::parse(r#"<d a="1"><x>1</x><x>2</x><y><z>3</z></y></d>"#).unwrap();
        let (keys, row) = record(&e);
        assert_eq!(keys, vec!["a", "x", "y"]);
        assert_eq!(row["x"], json!(["1", "2"]));
        assert_eq!(row["y"]["z"], "3");
        let leaf = Element::parse(r#"<v name="n">hello</v>"#).unwrap();
        assert_eq!(record(&leaf).1["value"], "hello");
    }

    #[test]
    fn scalar_text() {
        assert_eq!(scalar(&Element::parse("<c4soap>  5 </c4soap>").unwrap()), "5");
        assert_eq!(scalar(&Element::parse("<c4soap><v>x</v></c4soap>").unwrap()), "x");
        assert_eq!(scalar(&Element::parse("<c4soap/>").unwrap()), "");
    }
}
