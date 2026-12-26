//! Recorded sessions: the answers of a real controller with made-up names, so a screen can be
//! built, tested and photographed without one.
//!
//! Record: `composer --record file.json` (or `tools/app-record.sh`), use the screen, close it.
//! Names, addresses and numbers that belong to a real house are replaced before anything is
//! written; still read the file before you commit it.
use crate::log::{is_secret, redact};
use crate::{AreaError, AreaResult, Value, json};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, LazyLock};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Answer { pub area: String, pub op: String, #[serde(default)] pub args: Value, #[serde(default, skip_serializing_if = "Option::is_none")] pub ok: Option<Value>, #[serde(default, skip_serializing_if = "Option::is_none")] pub error: Option<(String, String)> }
type Fake = Arc<dyn Fn(&Value) -> AreaResult + Send + Sync>;

#[derive(Clone, Serialize, Deserialize)]
pub struct Recording {
    pub status: Value,
    pub answers: Vec<Answer>,
    /// Written by hand in tests: see [`Recording::on`].
    #[serde(skip)]
    fakes: BTreeMap<String, Fake>,
    /// Ops that do not answer before the test says so: see [`Recording::slow`].
    #[serde(skip)]
    slow: std::collections::BTreeSet<String>,
    /// Every op that was asked for, in order.
    #[serde(skip)]
    pub asked: Vec<(String, String, Value)>,
}
impl Default for Recording {
    fn default() -> Self { Recording { status: json!({ "state": "connected", "host": "192.0.2.10", "director": { "name": "Demo Project", "version": "3.4.2" } }), answers: vec![], fakes: BTreeMap::new(), slow: Default::default(), asked: vec![] } }
}
impl Recording {
    pub fn load(path: impl AsRef<Path>) -> std::io::Result<Recording> { serde_json::from_slice(&std::fs::read(path)?).map_err(std::io::Error::other) }
    pub fn save(&self, path: impl AsRef<Path>) -> std::io::Result<()> { std::fs::write(path, serde_json::to_vec_pretty(&self.scrubbed()).map_err(std::io::Error::other)?) }
    /// Answer an op yourself: writes, errors, answers that change.
    pub fn on(mut self, area: &str, op: &str, f: impl Fn(&Value) -> AreaResult + Send + Sync + 'static) -> Self { self.fakes.insert(format!("{area}/{op}"), Arc::new(f)); self }
    /// This op takes its time: it answers when the test calls [`crate::testing::Bench::answer`]. To see what a page shows
    /// meanwhile.
    pub fn slow(mut self, area: &str, op: &str) -> Self { self.slow.insert(format!("{area}/{op}")); self }
    pub(crate) fn is_slow(&self, area: &str, op: &str) -> bool { self.slow.contains(&format!("{area}/{op}")) }
    pub fn add(&mut self, area: &str, op: &str, args: &Value, r: &AreaResult) {
        self.answers.retain(|a| !(a.area == area && a.op == op && a.args == *args));
        self.answers.push(Answer { area: area.into(), op: op.into(), args: args.clone(), ok: r.as_ref().ok().cloned(), error: r.as_ref().err().map(|e| (e.code.clone(), e.message.clone())) });
    }
    pub(crate) fn answer(&mut self, area: &str, op: &str, args: &Value) -> AreaResult {
        self.asked.push((area.into(), op.into(), args.clone()));
        if let Some(f) = self.fakes.get(&format!("{area}/{op}")) { return f(args) }
        match self.answers.iter().find(|a| a.area == area && a.op == op && a.args == *args) {
            Some(Answer { ok: Some(v), .. }) => Ok(v.clone()),
            Some(Answer { error: Some((c, m)), .. }) => Err(AreaError::new(500, c.clone(), m.clone())),
            _ => Err(AreaError::new(404, "not_recorded", format!("{area}/{op} {args} is not in this recording. Record it, or answer it with Recording::on."))),
        }
    }

    /// The same session with made-up names. Items get names after what they are ("Kitchen",
    /// "Light 3"); addresses, serial numbers, mails and free text are replaced everywhere.
    pub fn scrubbed(&self) -> Recording {
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        let mut count: BTreeMap<String, usize> = BTreeMap::new();
        for a in &self.answers { if let Some(v) = &a.ok { collect(v, &mut names, &mut count) } }
        if let Some(n) = self.status["director"]["name"].as_str() { names.entry(n.into()).or_insert_with(|| "Demo Project".into()); }
        // Long names first, so that "Kitchen Table" is not half replaced by "Kitchen".
        let names: Vec<(Regex, String)> = { let mut v: Vec<_> = names.into_iter().filter(|(k, _)| k.trim().len() > 1).collect(); v.sort_by_key(|(k, _)| std::cmp::Reverse(k.len())); v.into_iter().map(|(k, v)| (Regex::new(&format!(r"(^|[^\w]){}($|[^\w])", regex::escape(&k))).unwrap(), format!("${{1}}{v}${{2}}"))).collect() };
        let mut out = self.clone();
        out.status = json!({ "state": "connected", "configured": true, "host": "192.0.2.10", "port": 5021, "director": { "name": "Demo Project", "version": self.status["director"]["version"] } });
        for a in &mut out.answers {
            a.args = clean(&a.args, "", &names);
            if let Some(v) = &a.ok { a.ok = Some(clean(v, "", &names)) }
            if let Some((_, m)) = &mut a.error { *m = clean_text(m, &names) }
        }
        out
    }
}

const ROOMS: &[&str] = &["Family Room", "Kitchen", "Theater", "Primary Bedroom", "Office", "Patio", "Garage", "Equipment Rack", "Dining Room", "Guest Room", "Hallway", "Laundry", "Gym", "Pool House"];
/// Every item of a tree gets a name after its kind.
fn collect(v: &Value, names: &mut BTreeMap<String, String>, count: &mut BTreeMap<String, usize>) {
    match v {
        Value::Object(o) => {
            if let (Some(name), true) = (o.get("name").and_then(Value::as_str), o.contains_key("id")) {
                let ty = o.get("type").and_then(Value::as_i64);
                let kind = o.get("kind").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| ty.map(c4_ctx::item_type_name).unwrap_or("thing").to_string());
                if !name.trim().is_empty() && !names.contains_key(name) && kind != "agent" {
                    let base = match o.get("icon").and_then(Value::as_str).filter(|i| !i.is_empty()).unwrap_or(&kind) { "device" | "driver" | "proxy" | "other" => "Device".to_string(), i => { let mut s = i.replace('-', " "); s[..1].make_ascii_uppercase(); s } };
                    let n = count.entry(base.clone()).or_default();
                    let new = match kind.as_str() { "project" => "Demo Project".into(), "site" => "Home".into(), "building" => "House".into(), "floor" => ["Main", "Upper", "Lower"][*n % 3].into(), "room" if *n < ROOMS.len() => ROOMS[*n].into(), _ => format!("{base} {}", *n + 1) };
                    *n += 1;
                    names.insert(name.into(), new);
                }
            }
            for v in o.values() { collect(v, names, count) }
        }
        Value::Array(a) => for v in a { collect(v, names, count) },
        _ => {}
    }
}
static NUMBERS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| [
    (r"\b\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b", "192.0.2.20"),
    (r"(?i)\b(?:[0-9a-f]{2}[:-]){5}(?:[0-9a-f]{2}[:-]?)*[0-9a-f]{2}\b", "00:00:5e:00:53:01"),
    (r"(?i)\b[\w.+-]+@[\w-]+\.[\w.-]+\b", "someone@example.com"),
    (r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b", "00000000-0000-0000-0000-000000000000"),
    (r"(?i)\b(?:https?|rtsp|wss?)://[^\s\x22'<>]+", "http://example.com/"),
    (r"(?i)\b[0-9a-f]{12,}\b", "0000000000000000"),
    (r"(?i)\b[\w-]+\.(?:local|lan|home)\b", "device.local"),
    (r"\+?\(?\d{3}\)?[ -]\d{3}[ -]\d{4}\b", "555-0100"),
].into_iter().map(|(r, t)| (Regex::new(r).expect("rule"), t)).collect());
fn clean_text(s: &str, names: &[(Regex, String)]) -> String {
    let mut s = redact(s);
    for (r, to) in names { if r.is_match(&s) { s = r.replace_all(&s, to.as_str()).into_owned() } }
    for (r, to) in NUMBERS.iter() { s = r.replace_all(&s, *to).into_owned() }
    s
}
/// Fields that only ever hold something about one house or one person.
const PRIVATE: &[&str] = &["city", "address", "address1", "address2", "phone", "email", "latitude", "longitude", "zipcode", "zip", "owner", "dealer", "notes", "ssid", "uuid", "mac", "serial", "servicetag", "service_tag", "firstname", "lastname", "username", "user", "location", "hostname"];
fn clean(v: &Value, key: &str, names: &[(Regex, String)]) -> Value {
    match v {
        Value::Object(o) => {
            let free = o.get("type").and_then(Value::as_str).is_some_and(|t| t == "STRING" || t == "PASSWORD");
            let secret = o.get("name").and_then(Value::as_str).is_some_and(is_secret);
            Value::Object(o.iter().map(|(k, v)| {
                let new = match v.as_str() {
                    Some(s) if secret && k == "value" && !s.is_empty() => json!(""),
                    // What somebody typed into a driver may be anything.
                    Some(s) if free && (k == "value" || k == "default") && s.parse::<f64>().is_err() && s.len() > 2 && !matches!(s, "true" | "false" | "True" | "False") => json!("Example text"),
                    _ => clean(v, k, names),
                };
                (k.clone(), new)
            }).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(|v| clean(v, key, names)).collect()),
        Value::String(s) if PRIVATE.contains(&key.to_lowercase().as_str()) => json!(if s.is_empty() { "" } else { "Example" }),
        // Who made a driver: only the big makers are nobody in particular.
        Value::String(s) if matches!(key, "creator" | "copyright") && !["Control4", "Snap One", "Wirepath"].iter().any(|m| s.contains(m)) => json!(if s.is_empty() { "" } else { "Example" }),
        Value::Number(_) if matches!(key.to_lowercase().as_str(), "latitude" | "longitude") => json!(0),
        Value::String(s) => Value::String(clean_text(s, names)),
        v => v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn planted_names_do_not_survive() {
        let mut r = Recording::default();
        r.status = json!({ "state": "connected", "host": "10.9.8.7", "director": { "name": "Zanzibar", "uuid": "x", "version": "3.4.2" } });
        r.add("system", "tree", &json!({}), &Ok(json!({ "tree": [{ "id": 1, "kind": "project", "name": "Zanzibar", "children": [{ "id": 8, "kind": "room", "name": "Quagga Den", "children": [{ "id": 31, "kind": "device", "icon": "light", "name": "Quagga Lamp", "file": "light_v2.c4i" }] }] }] })));
        r.add("system", "item", &json!({ "id": 31 }), &Ok(json!({ "path": "Zanzibar > Quagga Den > Quagga Lamp", "note": "ask quagga@zanzibar.example at 10.9.8.7 or 00:0f:ff:11:22:33 or 212-555-7788", "city": "Zembla", "properties": [{ "name": "Password", "type": "STRING", "value": "Zorilla" }, { "name": "Topic", "type": "STRING", "value": "Zorilla/house" }, { "name": "Log Level", "type": "LIST", "value": "5 - Trace" }], "script": "Turn on the Quagga Den->Quagga Lamp" })));
        let s = serde_json::to_string(&r.scrubbed()).unwrap();
        for bad in ["Zanzibar", "zanzibar", "Quagga", "quagga", "Zorilla", "Zembla", "10.9.8.7", "00:0f:ff", "7788"] { assert!(!s.contains(bad), "{bad} is still in {s}"); }
        for good in ["light_v2.c4i", "5 - Trace", "Light 1", "Turn on the Family Room->Light 1", "Demo Project > Family Room"] { assert!(s.contains(good), "{good} is missing in {s}"); }
    }
}
