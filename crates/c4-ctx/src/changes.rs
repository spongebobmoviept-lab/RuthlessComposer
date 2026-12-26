//! What changed, as a list that can be asked for from a marker on: "what is new since I last
//! looked?" It is fed by the controller's own events and by every op that changed something, so
//! nobody has to read the whole project again.

use crate::log::now_ms;
use crate::{json, Value};
use c4_core::catalog::{event_kind, EventKind};
use c4_core::Event;
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

/// One change. The same thing changing again moves to the end and counts up.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Change {
    /// Its place in the list.
    pub seq: u64,
    /// When, milliseconds since 1970.
    pub ms: u64,
    /// `items`, `programming`, `variables`, `bindings`, `network`, `project`, `settings`,
    /// `devices`, `media`, or `op` for something done through this program.
    pub kind: String,
    /// The event (`OnItemNameChanged`), or `area/op`.
    pub what: String,
    /// The item, device or variable it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    /// The new value or name, when the event says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<String>,
    /// Who: `person` or `ai`, for an op.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<&'static str>,
    /// How often since it was first in the list.
    pub count: u32,
}

const KEEP: usize = 5000;

struct Inner {
    boot: String,
    seq: u64,
    /// Everything before this may be wrong: another session, or the list ran over.
    reset: u64,
    by_seq: BTreeMap<u64, Change>,
    by_key: HashMap<(String, Option<i64>), u64>,
}

/// The list. See [`Ctx::changes`](crate::Ctx::changes).
pub struct Changes(Mutex<Inner>);

impl Default for Changes {
    fn default() -> Self {
        Changes(Mutex::new(Inner {
            boot: format!("{:x}{:x}", std::process::id(), now_ms()),
            seq: 0,
            reset: 0,
            by_seq: BTreeMap::new(),
            by_key: HashMap::new(),
        }))
    }
}

impl Changes {
    fn add(&self, kind: &str, what: &str, id: Option<i64>, now: Option<String>, by: Option<&'static str>) {
        let mut i = self.0.lock().unwrap();
        i.seq += 1;
        let seq = i.seq;
        let key = (what.to_string(), id);
        let count = i
            .by_key
            .insert(key, seq)
            .and_then(|old| i.by_seq.remove(&old))
            .map_or(1, |c| c.count + 1);
        i.by_seq.insert(
            seq,
            Change {
                seq,
                ms: now_ms(),
                kind: kind.into(),
                what: what.into(),
                id,
                now,
                by,
                count,
            },
        );
        while i.by_seq.len() > KEEP {
            if let Some((s, c)) = i.by_seq.pop_first() {
                i.by_key.remove(&(c.what, c.id));
                i.reset = i.reset.max(s);
            }
        }
    }

    /// Something came from the controller.
    pub(crate) fn event(&self, ev: &Event) {
        let kind = match event_kind(&ev.name) {
            // Alive messages, device answers and scheduler ticks change nothing that is kept.
            EventKind::System | EventKind::DeviceData | EventKind::Schedule | EventKind::Other => return,
            k => serde_json::to_value(k)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
        };
        let id = ["iditem", "iddevice", "iddeviceprovider"]
            .iter()
            .find_map(|n| ev.param_i64(n));
        // A variable is a device and a number together.
        let var = ev
            .param_i64("idvariable")
            .filter(|_| ev.param_i64("iddevice").is_some());
        let what = match (var, ev.param_i64("idevent")) {
            (Some(v), _) => format!("{} {v}", ev.name),
            // Programming: which script of the device.
            (None, Some(e)) => format!("{} in event {e}", ev.name),
            // Each setting of the project is a change of its own.
            _ => match ev.param_text("name").filter(|_| ev.name == "OnProjectPropertyChanged") {
                Some(n) => format!("{} {n}", ev.name),
                None => ev.name.clone(),
            },
        };
        let now = ["name", "newname", "value"]
            .iter()
            .find_map(|n| ev.param_text(n))
            .map(|t| c4_core::redact::text(&t.chars().take(120).collect::<String>()))
            .filter(|t| !t.is_empty());
        self.add(&kind, &what, id, now, None);
    }

    /// An op changed something.
    pub fn op(&self, area: &str, op: &str, args: &Value, by: &'static str) {
        let id = ["id", "item", "device", "id_item", "iditem", "iddevice"]
            .iter()
            .find_map(|k| args.get(*k).and_then(Value::as_i64));
        self.add("op", &format!("{area}/{op}"), id, None, Some(by));
    }

    /// Another session: everything may be different.
    pub(crate) fn reset(&self) {
        let mut i = self.0.lock().unwrap();
        i.seq += 1;
        i.reset = i.seq;
        i.by_seq.clear();
        i.by_key.clear();
    }

    /// The marker for "now".
    pub fn marker(&self) -> String {
        let i = self.0.lock().unwrap();
        format!("{}-{}", i.boot, i.seq)
    }

    /// True when something of the project may be different since this marker: what an op changed, or what the controller
    /// said was changed (by another program too). Values that move by themselves do not count, nor what this program does
    /// for itself (its look, a backup, the session). In any doubt the answer is yes.
    pub fn changed_since(&self, marker: &str) -> bool {
        let i = self.0.lock().unwrap();
        let from = marker.trim().rsplit_once('-').filter(|(b, _)| *b == i.boot).and_then(|(_, n)| n.parse::<u64>().ok());
        let Some(from) = from.filter(|f| *f >= i.reset) else { return true };
        i.by_seq.range(from + 1..).any(|(_, c)| match c.kind.as_str() {
            "variables" | "devices" | "zigbee" => false,
            // A device tells its state this way as well.
            "items" => !matches!(c.what.as_str(), "OnItemDataChanged" | "OnDeviceDataChanged"),
            "op" => !["shell/", "session/", "field/", "net/", "docs/", "tools/backup"].iter().any(|o| c.what.starts_with(o)),
            // The counter that goes up when the navigators are refreshed.
            _ => c.what != "OnProjectPropertyChanged project_version",
        })
    }

    /// `{ marker, read_again, total, changes }` since a marker. `values`: also every variable that
    /// changed its value (many). `read_again` is true when the list cannot answer: the marker is
    /// from before this session, or too old.
    pub fn since(&self, marker: Option<&str>, values: bool, limit: usize) -> Value {
        let i = self.0.lock().unwrap();
        let now = format!("{}-{}", i.boot, i.seq);
        let Some(marker) = marker.filter(|m| !m.trim().is_empty()) else {
            return json!({ "marker": now, "read_again": false, "total": 0, "changes": [], "note": "This is the marker for now. Ask again with since = marker to get what changed after it." });
        };
        let from = marker
            .trim()
            .rsplit_once('-')
            .filter(|(b, _)| *b == i.boot)
            .and_then(|(_, n)| n.parse::<u64>().ok());
        let Some(from) = from.filter(|f| *f >= i.reset) else {
            return json!({ "marker": now, "read_again": true, "total": 0, "changes": [], "note": "That marker is from another session or too old: read what you need again." });
        };
        let hits: Vec<&Change> = i
            .by_seq
            .range(from + 1..)
            .map(|(_, c)| c)
            .filter(|c| values || !c.what.starts_with("OnVariableChanged"))
            .collect();
        let total = hits.len();
        let shown: Vec<&Change> = hits.into_iter().skip(total.saturating_sub(limit)).collect();
        json!({ "marker": now, "read_again": false, "total": total, "changes": shown })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_whether_the_project_was_changed() {
        let c = Changes::default();
        let m = c.marker();
        assert!(!c.changed_since(&m));
        c.op("shell", "connect", &json!({}), "person");
        c.op("tools", "backup_start", &json!({}), "person");
        c.add("variables", "OnVariableChanged 1000", Some(5), Some("1".into()), None);
        c.add("items", "OnDeviceDataChanged", Some(5), None, None);
        c.add("settings", "OnProjectPropertyChanged project_version", None, None, None);
        assert!(!c.changed_since(&m), "nothing of the project was changed");
        c.op("system", "rename", &json!({ "id": 5 }), "person");
        assert!(c.changed_since(&m) && !c.changed_since(&c.marker()));
        let m = c.marker();
        c.add("items", "OnItemNameChanged", Some(5), Some("Den".into()), None);
        assert!(c.changed_since(&m), "by another program too");
        let m = c.marker();
        c.reset();
        assert!(c.changed_since(&m) && c.changed_since("") && c.changed_since("other-5"), "in doubt: yes");
    }

    #[test]
    fn asks_from_a_marker_on() {
        let c = Changes::default();
        c.op("system", "rename", &json!({ "id": 5 }), "person");
        let m = c.marker();
        assert_eq!(c.since(Some(&m), false, 50)["total"], 0);
        c.add("items", "OnItemNameChanged", Some(5), Some("Den".into()), None);
        c.add("variables", "OnVariableChanged 1000", Some(5), Some("1".into()), None);
        c.add("variables", "OnVariableChanged 1000", Some(5), Some("2".into()), None);
        let r = c.since(Some(&m), false, 50);
        assert_eq!(
            (r["total"].as_u64(), r["changes"][0]["now"].as_str()),
            (Some(1), Some("Den"))
        );
        let r = c.since(Some(&m), true, 50);
        assert_eq!(
            (
                r["total"].as_u64(),
                r["changes"][1]["count"].as_u64(),
                r["changes"][1]["now"].as_str()
            ),
            (Some(2), Some(2), Some("2"))
        );
        c.reset();
        assert_eq!(c.since(Some(&m), false, 50)["read_again"], true);
        assert_eq!(c.since(Some("other-1"), false, 50)["read_again"], true);
        assert_eq!(c.since(None, false, 50)["read_again"], false);
        assert_eq!(c.since(Some(&c.marker()), false, 50)["read_again"], false);
    }

    #[test]
    fn running_over_says_read_again() {
        let c = Changes::default();
        let m = c.marker();
        for n in 0..KEEP as i64 + 10 {
            c.add("items", "OnItemAdded", Some(n), None, None);
        }
        assert_eq!(c.since(Some(&m), false, 5)["read_again"], true);
    }
}
