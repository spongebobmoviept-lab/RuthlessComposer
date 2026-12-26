//! What is different between two versions of a driver.

use crate::{driverfile, library, workshop};
use c4_ctx::{json, AreaError, AreaResult, Value};
use similar::{ChangeTag, TextDiff};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Longest list of changed lines sent for one file.
const MAX_LINES: usize = 3000;

struct Side { head: Value, driver: Value, files: BTreeMap<String, Vec<u8>> }

fn load(p: &Path) -> Result<Side, AreaError> {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    let files = if p.is_dir() || name.to_ascii_lowercase().ends_with(".c4z") {
        workshop::files(p)?
    } else {
        BTreeMap::from([("driver.xml".to_string(), std::fs::read(p)?)])
    };
    let xml = files.iter().find(|(n, _)| n.eq_ignore_ascii_case("driver.xml")).map(|(_, b)| driverfile::decode_text(b))
        .ok_or_else(|| AreaError::bad_request(format!("{name} has no driver.xml.")))?;
    let driver = driverfile::parse(&xml).map_err(AreaError::bad_request)?;
    let head = json!({ "file": name, "path": p.to_string_lossy(), "version": driver["version"], "size": files.values().map(Vec::len).sum::<usize>() });
    Ok(Side { head, driver, files })
}

const HEAD: &[(&str, &str)] = &[("name", "Name"), ("manufacturer", "Manufacturer"), ("model", "Model"), ("version", "Version"), ("creator", "Made by"), ("control", "Controlled by"), ("modified", "Changed on"), ("min_os", "Needs system version")];
const LISTS: &[(&str, &str, &str)] = &[("properties", "Setting", "name"), ("actions", "Action", "name"), ("commands", "Command", "name"), ("conditionals", "Conditional", "name"), ("events", "Event", "name"), ("variables", "Variable", "name"), ("connections", "Connection", "name"), ("proxies", "Device type", "type"), ("capabilities", "Capability", "name")];

/// The parts of an entry worth reading, in one line.
fn say(v: &Value) -> String {
    let Some(o) = v.as_object() else { return v.to_string() };
    let mut out = Vec::new();
    for (k, v) in o {
        if k == "name" || k == "source" { continue }
        let t = match v {
            Value::String(s) if s.is_empty() => continue,
            Value::String(s) => s.clone(),
            Value::Null => continue,
            Value::Bool(false) => continue,
            Value::Array(a) if a.is_empty() => continue,
            v => v.to_string(),
        };
        out.push(format!("{}: {t}", k.replace('_', " ")));
    }
    out.join(", ")
}

fn changes(a: &Value, b: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for (k, label) in HEAD {
        let (x, y) = (a[k].as_str().unwrap_or(""), b[k].as_str().unwrap_or(""));
        if x != y { out.push(json!({ "group": "Driver", "kind": "changed", "name": label, "from": x, "to": y })) }
    }
    for (k, label, by) in LISTS {
        // A name can come back (two connections called "Input"): the second gets its number.
        let index = |v: &Value| {
            let mut m: BTreeMap<String, Value> = BTreeMap::new();
            for e in v[k].as_array().into_iter().flatten() {
                let n = e[by].as_str().unwrap_or("").to_string();
                let key = (1..).map(|i| if i == 1 { n.clone() } else { format!("{n} ({i})") }).find(|x| !m.contains_key(x)).unwrap_or(n);
                m.insert(key, e.clone());
            }
            m
        };
        let (x, y) = (index(a), index(b));
        for (n, e) in &x {
            match y.get(n) {
                None => out.push(json!({ "group": label, "kind": "removed", "name": n, "from": say(e), "to": "" })),
                Some(f) if f != e => out.push(json!({ "group": label, "kind": "changed", "name": n, "from": say(e), "to": say(f) })),
                _ => {}
            }
        }
        for (n, e) in y.iter().filter(|(n, _)| !x.contains_key(*n)) {
            out.push(json!({ "group": label, "kind": "added", "name": n, "from": "", "to": say(e) }));
        }
    }
    out
}

fn is_text(n: &str, b: &[u8]) -> bool {
    let n = n.to_ascii_lowercase();
    [".lua", ".xml", ".json", ".md", ".txt", ".html", ".css", ".js"].iter().any(|e| n.ends_with(e)) && !b.iter().take(4000).any(|c| *c == 0)
}

fn lines(a: &str, b: &str) -> Value {
    let d = TextDiff::configure().timeout(std::time::Duration::from_secs(3)).diff_lines(a, b);
    let (mut out, mut added, mut removed, mut cut) = (Vec::new(), 0, 0, false);
    for (i, group) in d.grouped_ops(3).iter().enumerate() {
        if i > 0 && !cut { out.push(json!({ "tag": "~", "text": "" })) }
        for c in group.iter().flat_map(|op| d.iter_changes(op)) {
            let tag = match c.tag() { ChangeTag::Equal => " ", ChangeTag::Insert => { added += 1; "+" } ChangeTag::Delete => { removed += 1; "-" } };
            if out.len() >= MAX_LINES { cut = true; continue }
            let text: String = c.value().trim_end_matches(['\r', '\n']).chars().take(400).collect();
            out.push(json!({ "tag": tag, "a": c.old_index().map(|n| n + 1), "b": c.new_index().map(|n| n + 1), "text": text }));
        }
    }
    json!({ "lines": out, "added": added, "removed": removed, "cut": cut })
}

/// Compare two driver files, or a driver folder with a file.
pub fn compare_paths(a: &Path, b: &Path) -> AreaResult {
    let (x, y) = (load(a)?, load(b)?);
    let mut files = Vec::new();
    let mut text = Vec::new();
    let names: std::collections::BTreeSet<&String> = x.files.keys().chain(y.files.keys()).collect();
    for n in names {
        let (p, q) = (x.files.get(n), y.files.get(n));
        if p == q { continue }
        let kind = match (p, q) { (None, _) => "added", (_, None) => "removed", _ => "changed" };
        files.push(json!({ "name": n, "kind": kind, "from": p.map(Vec::len), "to": q.map(Vec::len) }));
        let (p, q) = (p.map_or(&[][..], |v| v), q.map_or(&[][..], |v| v));
        if is_text(n, p) && is_text(n, q) && p.len().max(q.len()) < 4_000_000 {
            let mut t = lines(&driverfile::decode_text(p), &driverfile::decode_text(q));
            t["name"] = json!(n);
            text.push(t);
        }
    }
    Ok(json!({ "a": x.head, "b": y.head, "same": files.is_empty(), "changes": changes(&x.driver, &y.driver), "files": files, "text": text }))
}

/// `compare`: `a` and `b` are full paths of driver files or driver folders.
pub async fn compare(a: &str, b: &str) -> AreaResult {
    let check = |p: &str| -> AreaResult<PathBuf> {
        let q = PathBuf::from(p);
        if q.is_absolute() && q.is_dir() { Ok(q) } else { library::check_driver_path(p) }
    };
    let (a, b) = (check(a)?, check(b)?);
    tokio::task::spawn_blocking(move || compare_paths(&a, &b)).await.map_err(|e| AreaError::internal(format!("The comparison stopped unexpectedly ({e}).")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_changed() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        for p in [&a, &b] { workshop::new_driver(p, "Porch Lamp", "Example", false).unwrap(); }
        assert!(compare_paths(&a, &b).unwrap()["changes"].as_array().unwrap().iter().all(|c| c["name"] == "Changed on"));
        let xml = std::fs::read_to_string(b.join("driver.xml")).unwrap();
        std::fs::write(b.join("driver.xml"), xml.replace("<version>1<", "<version>2<").replace("<default>Off</default>", "<default>On</default>").replace("Said Hello", "Waved")).unwrap();
        let lua = std::fs::read_to_string(b.join("driver.lua")).unwrap();
        std::fs::write(b.join("driver.lua"), lua + "-- more\n").unwrap();
        let v = compare_paths(&a, &b).unwrap();
        let has = |g: &str, k: &str, n: &str| v["changes"].as_array().unwrap().iter().any(|c| c["group"] == g && c["kind"] == k && c["name"] == n);
        assert!(has("Driver", "changed", "Version") && has("Setting", "changed", "Debug") && has("Event", "removed", "Said Hello") && has("Event", "added", "Waved"), "{v:#}");
        let t = v["text"].as_array().unwrap().iter().find(|t| t["name"] == "driver.lua").unwrap();
        assert_eq!((t["added"].as_i64(), t["removed"].as_i64()), (Some(1), Some(0)));
    }
}
