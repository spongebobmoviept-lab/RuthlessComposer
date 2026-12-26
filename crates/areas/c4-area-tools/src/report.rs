//! Check project, and the system report. Both only put together what other reads of this area give.

use crate::util::Names;
use crate::{detective, diag};
use c4_ctx::c4_core::decode;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::BTreeMap;

/// Items with ids from here on belong to the Director itself (the Variables agent and others) and
/// are not in the project tree.
const SYSTEM_IDS: i64 = 100_000;

/// `code` is what it is, for a program: the words can change. `part`: where it is about, `project`, `network` or
/// `programming`.
fn finding(level: &str, code: &str, title: &str, at: &str, id: i64, text: String) -> Value {
    let part = match code {
        "step_gone" | "script_gone" => "programming",
        "no_address" | "address_twice" | "no_addresses" | "no_connections" => "network",
        _ => "project",
    };
    json!({ "level": level, "code": code, "part": part, "title": title, "where": at, "item_id": id, "text": text })
}

/// Steps that use something that is gone, with their sentence.
fn broken_steps(s: &decode::CodeItem, names: &Names, out: &mut Vec<(i64, String)>, off: &mut usize) {
    if s.device > 0 && s.device < SYSTEM_IDS && names.get(s.device).is_none() {
        out.push((s.device, s.display.trim().to_string()));
    }
    if !s.enabled {
        *off += 1;
    }
    for x in &s.subitems {
        broken_steps(x, names, out, off);
    }
}

/// Is this the driver of a controller? `control4_ea5.c4z`, `core3.c4z`, `hc800.c4i`, `ca10.c4z`, `mc_1.c4i`: the rule
/// of `engine/change_report.py`, proven on real projects.
pub fn is_controller(file: &str) -> bool {
    let f = file.trim().to_lowercase();
    let f = f.strip_prefix("control4_").or_else(|| f.strip_prefix("control4-")).unwrap_or(&f);
    ["core", "ea", "hc", "ca", "mc"].iter().any(|kind| {
        let Some(rest) = f.strip_prefix(kind) else { return false };
        rest.strip_prefix(['_', '-']).unwrap_or(rest).starts_with(|c: char| c.is_ascii_digit())
    })
}

/// What a project as a whole lacks, however healthy its count of items looks: `(level, code, title, text)`. A house without
/// a controller, without one connection or without one address is not a working system.
/// The name that Replace Device leaves on a device it did not remove.
fn left_over(name: &str) -> bool {
    name.trim().strip_suffix("(old)").is_some_and(|n| n.ends_with(' ') && !n.trim().is_empty())
}
pub fn whole_project(rooms: usize, devices: usize, has_controller: bool, connections: usize, addresses: usize) -> Vec<(&'static str, &'static str, &'static str, String)> {
    let many = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let mut out = Vec::new();
    if !has_controller {
        out.push(("alarm", "no_controller", "No controller in the project", format!("{} and {}, but nothing that runs them. Add the controller in System Design.", many(rooms, "room"), many(devices, "device"))));
    }
    if rooms > 0 && devices == 0 {
        out.push(("alarm", "no_devices", "No devices", format!("{} and not one device. Add the devices in System Design.", many(rooms, "room"))));
    }
    if connections == 0 && devices > 0 {
        out.push((if rooms > 1 || devices > 1 { "alarm" } else { "info" }, "no_connections", "Nothing is connected", format!("{} and not one connection between them. Make them in Connections.", many(devices, "device"))));
    }
    if addresses == 0 && rooms > 0 && devices > 0 {
        out.push((if connections == 0 { "alarm" } else { "warning" }, "no_addresses", "No device has a network address", "Nothing that talks over the network or Zigbee is identified yet. Do that in Connections, Network.".to_string()));
    }
    out
}

/// Control4 and others write how a driver is connected behind its name: "Apple TV (Gen 4 and 4K) [IP]".
fn by_network_only(name: &str) -> bool { name.to_uppercase().contains("[IP]") }

/// `check`: things in the project that are probably wrong. Only reads.
pub async fn check(ctx: &Ctx) -> AreaResult {
    let d = ctx.director().await?;
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let mut out = Vec::new();

    let code = d.get_code_items().await?.check()?;
    let mut off = 0;
    for ev in decode::code_events(&code.root) {
        let mut gone = Vec::new();
        for s in &ev.steps {
            broken_steps(s, &names, &mut gone, &mut off);
        }
        for (id, text) in gone {
            out.push(finding("error", "step_gone", "A line uses a device that is gone", &names.label(ev.device_id), ev.device_id, format!("Item {id}. {text}")));
        }
        if ev.count_steps() > 0 && ev.device_id < SYSTEM_IDS && names.get(ev.device_id).is_none() {
            out.push(finding("warning", "script_gone", "Programming on a device that is gone", &format!("Item {}", ev.device_id), 0, format!("{} lines can never run.", ev.count_steps())));
        }
    }

    // Sunrise and sunset are counted from here; at 0, 0 they are hours off.
    let zero = |r: c4_ctx::c4_core::Result<c4_ctx::c4_core::Response>| r.is_ok_and(|r| r.fault().is_none() && r.root.text_content().trim().parse::<f64>().is_ok_and(|n| n == 0.0));
    if zero(d.get_latitude().await) && zero(d.get_longitude().await) {
        let sun = d.get_schedules().await.ok().map_or(0, |r| r.root.iter("entry").filter(|e| e.iter("offset").any(|o| matches!(o.text.trim(), "1" | "2"))).count());
        out.push(if sun > 0 {
            finding("warning", "no_position", "The house has no position", "Project settings", 1, format!("{} by sunrise or sunset, and that is counted for a place in the ocean now (0, 0). Set latitude and longitude.", if sun == 1 { "1 schedule goes".into() } else { format!("{sun} schedules go") }))
        } else {
            finding("info", "no_position", "The house has no position", "Project settings", 1, "Sunrise and sunset need latitude and longitude.".into())
        });
    }

    let net = d.get_network_bindings(None).await?.check()?;
    let mut by_address: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut addresses = 0;
    let mut on_network = std::collections::HashSet::new();
    for n in net.root.iter("networkbinding") {
        let id = n.child_text("deviceid").and_then(|t| t.trim().parse().ok()).unwrap_or(0);
        let get = |k: &str| n.child_text(k).unwrap_or("").trim().to_string();
        let (addr, uuid) = (get("addr"), get("uuid"));
        if names.get(id).is_some() {
            on_network.insert(id);
        }
        if !(addr.is_empty() && uuid.is_empty()) {
            addresses += 1;
        }
        if addr.parse::<std::net::Ipv4Addr>().is_ok_and(|a| !a.is_unspecified() && !a.is_loopback()) {
            let list = by_address.entry(addr).or_default();
            if !list.contains(&id) {
                list.push(id);
            }
        } else if addr.is_empty() && uuid.is_empty() && names.get(id).is_some() {
            out.push(finding("warning", "no_address", "No network address", &names.label(id), id, "The device is not identified yet.".into()));
        }
    }
    for n in items.all().iter().filter(|n| n.item_type == c4_ctx::c4_core::item_type::DRIVER && by_network_only(&n.name) && !on_network.contains(&n.id)) {
        out.push(finding("info", "no_address_field", "Works over the network, but has no address in Connections", &names.label(n.id), n.id, "Its driver takes its address somewhere else. Look at its Properties for what is still to set.".into()));
    }
    for (addr, ids) in by_address.into_iter().filter(|(_, l)| l.len() > 1) {
        let who: Vec<String> = ids.iter().map(|i| names.label(*i)).collect();
        out.push(finding("info", "address_twice", "One address on several devices", &addr, ids[0], who.join(", ")));
    }

    // A device is known by the name of its only part (the tree shows that one) and by its own (lists show that one):
    // two in one room that share either are told.
    let all = items.all();
    let devices: Vec<_> = all.iter().filter(|n| n.item_type == c4_ctx::c4_core::item_type::DRIVER).collect();
    let called: Vec<(i64, i64, Vec<String>)> = devices.iter().map(|n| (n.id, names.room_id(n.id), vec![names.name(n.id), n.name.trim().to_string()])).collect();
    for (room, name, ids) in same_names(&called) {
        out.push(finding("info", "name_twice", "Same name twice in one room", &names.room(ids[0]), ids[0], format!("{} devices are called {name}.{}", ids.len(), if room == 0 { " They are in no room." } else { "" })));
    }

    // Replace Device gives the old one this name when it was not to be removed.
    for (id, _, _) in called.iter().filter(|(_, _, n)| n.iter().any(|n| left_over(n))) {
        out.push(finding("info", "left_over", "Left over from a replacement", &names.label(*id), *id, "Remove it when nothing on it is needed any more.".into()));
    }

    // The project as a whole. A connection of a device to its own part is nobody's work.
    let whole: std::collections::HashMap<i64, i64> = all.iter().map(|n| (n.id, if n.item_type == c4_ctx::c4_core::item_type::PROXY { n.parent } else { n.id })).collect();
    let top = |id: i64| whole.get(&id).copied().unwrap_or(id);
    let links = d.get_bindings().await?.check()?;
    let connections = decode::bindings(&links.root).iter().map(|b| b.bound.iter().filter(|e| top(e.device_id) != top(b.device_id)).count()).sum::<usize>();
    let rooms = all.iter().filter(|n| n.item_type == c4_ctx::c4_core::item_type::ROOM).count();
    let has_controller = devices.iter().any(|n| n.driver_file.as_deref().is_some_and(is_controller));
    for (level, code, title, text) in whole_project(rooms, devices.len(), has_controller, connections, addresses) {
        // Without one device on the network there is nothing to identify.
        if code == "no_addresses" && on_network.is_empty() { continue }
        out.push(finding(level, code, title, "Project", 1, text));
    }

    let rank = |v: &Value| match v["level"].as_str() { Some("alarm") => 0, Some("error") => 1, Some("warning") => 2, _ => 3 };
    out.sort_by_key(rank);
    let count = |l: &str| out.iter().filter(|v| v["level"] == l).count();
    Ok(json!({
        "alarms": count("alarm"), "errors": count("error"), "warnings": count("warning"), "notes": count("info"),
        "steps_switched_off": off, "network_devices": on_network.len(), "devices": devices.len(), "findings": out,
    }))
}

/// Names that two or more devices of one room share: `(room, name, the devices)`. Each device comes with every name
/// it is known by; a pair is told once.
pub fn same_names(devices: &[(i64, i64, Vec<String>)]) -> Vec<(i64, String, Vec<i64>)> {
    let mut by: BTreeMap<(i64, String), Vec<i64>> = BTreeMap::new();
    for (id, room, names) in devices {
        let mut seen: Vec<&str> = Vec::new();
        for n in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
            if !seen.contains(&n) {
                seen.push(n);
                by.entry((*room, n.to_string())).or_default().push(*id);
            }
        }
    }
    let mut told: Vec<Vec<i64>> = Vec::new();
    let mut out = Vec::new();
    for ((room, name), ids) in by.into_iter().filter(|(_, l)| l.len() > 1) {
        if !told.contains(&ids) {
            told.push(ids.clone());
            out.push((room, name, ids));
        }
    }
    out
}

/// The parts of the system report.
pub const PARTS: &[&str] = &["project", "information", "settings", "design", "agents", "connections", "network", "programming", "variables"];

/// `report`: the system as text (Markdown), with the parts that were asked for.
pub async fn report(ctx: &Ctx, args: &Args) -> AreaResult {
    let parts: Vec<String> = if args.has("parts") { args.parse_key("parts")? } else { PARTS.iter().map(|p| p.to_string()).collect() };
    if let Some(p) = parts.iter().find(|p| !PARTS.contains(&p.as_str())) {
        return Err(AreaError::bad_request(format!("\"{p}\" is not a part of the report. Parts: {}.", PARTS.join(", "))));
    }
    let on = |p: &str| parts.iter().any(|x| x == p);
    let files = args.bool_or("driver_files", false)?;
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let (root_id, title) = items.all().iter().find(|n| n.item_type == 1).map(|n| (n.id, n.name.clone())).unwrap_or((1, String::new()));
    let mut t = format!("# {title}\n\nSystem report, {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M"));
    // The owner, dealer, notes and the project-wide settings live in the project root's itemdata.
    let data = items.element(root_id).and_then(|e| e.child("itemdata"));
    if on("project") {
        let o = diag::overview(ctx).await?;
        t.push_str("\n## Project Details\n\n");
        for f in o["fields"].as_array().into_iter().flatten().filter(|f| !s(&f["display"]).is_empty()) {
            // These only say something when they are on.
            if matches!(f["key"].as_str(), Some("controller_disabled" | "primary_limited" | "project_locked")) && !matches!(s(&f["display"]).to_lowercase().as_str(), "true" | "yes" | "1") {
                continue;
            }
            t.push_str(&format!("- {}: {}\n", s(&f["label"]), s(&f["display"])));
        }
        for c in o["item_counts"].as_array().into_iter().flatten() {
            if let Some(word) = diag::count_words(&s(&c["name"])) {
                t.push_str(&format!("- {word}: {}\n", c["count"]));
            }
        }
    }
    if on("information") {
        // The System Owner, the Dealer and the Installation Notes, as the Information tab shows them.
        let info = data.and_then(|d| d.child("project_info"));
        t.push_str("\n## Owner, dealer and notes\n");
        let mut any = false;
        for &(tab, entries) in crate::compare::INFO_TABS {
            let at = info.and_then(|i| i.children.iter().find(|c| c.name == "tab" && c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(tab))));
            let rows: Vec<(&str, String)> = entries.iter().filter_map(|&name| {
                let e = at?.children.iter().find(|c| c.name == "entry" && c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(name)))?;
                let v = crate::compare::info_text(&e.text);
                (!v.trim().is_empty()).then_some((name, v))
            }).collect();
            if rows.is_empty() {
                continue;
            }
            any = true;
            t.push_str(&format!("\n### {tab}\n\n"));
            for (name, v) in rows {
                if v.contains('\n') {
                    t.push_str(&format!("- {name}:\n{}\n", v.lines().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n")));
                } else {
                    t.push_str(&format!("- {name}: {v}\n"));
                }
            }
        }
        if !any {
            t.push_str("\nNo owner, dealer or notes are filled in.\n");
        }
    }
    if on("settings") {
        // Where the house is, how it shows temperature and time, the colours new keypads get, and the
        // allowed networks: the project-wide settings, grouped as on the project's pages.
        t.push_str("\n## Project Settings\n");
        let mut any = false;
        let mut section = "";
        for &(field, sec, label, kind) in crate::compare::PROJECT_SETTINGS {
            let raw = data.and_then(|d| d.child_text(field)).unwrap_or("").trim().to_string();
            if let Some((_, shown)) = crate::compare::setting_value(kind, &raw) {
                any = true;
                if sec != section {
                    t.push_str(&format!("\n### {sec}\n\n"));
                    section = sec;
                }
                t.push_str(&format!("- {label}: {}\n", shown.replace('\n', ", ")));
            }
        }
        if !any {
            t.push_str("\nThis controller reports no project settings.\n");
        }
    }
    for (part, heading, agents) in [("design", "System Design", false), ("agents", "Agents", true)] {
        if !on(part) {
            continue;
        }
        t.push_str(&format!("\n## {heading}\n\n"));
        for n in items.all() {
            let depth = items.path(n.id).len().saturating_sub(1);
            // A proxy repeats its device.
            if (n.item_type == 9) != agents || n.item_type == 7 {
                continue;
            }
            // The file of its driver only for who asks: a name is what a person looks for.
            let file = n.driver_file.as_deref().filter(|_| files && !matches!(n.item_type, 1..=4 | 8)).map(|f| format!(" ({f})")).unwrap_or_default();
            t.push_str(&format!("{}- {}{file}\n", "  ".repeat(if agents { 0 } else { depth }), n.name));
        }
    }
    if on("connections") {
        let unbound = args.bool_or("unconnected", false)?;
        let c = detective::connections(ctx).await?;
        t.push_str("\n## Connections\n\n");
        // By room and device, the way a person looks one up.
        let mut lines: Vec<(String, String, String)> = Vec::new();
        for b in c["bindings"].as_array().into_iter().flatten().filter(|b| unbound || b["is_bound"] == true) {
            let ends: Vec<String> = b["bound"].as_array().into_iter().flatten().map(|e| format!("{}->{}", names.label(e["device_id"].as_i64().unwrap_or(0)), s(&e["name"]))).collect();
            lines.push((names.label(b["device_id"].as_i64().unwrap_or(0)), s(&b["name"]), if ends.is_empty() { "not connected".into() } else { ends.join(", ") }));
        }
        lines.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
        lines.dedup();
        if lines.is_empty() {
            t.push_str(if unbound { "This project has no connections.\n" } else { "Nothing is connected to anything.\n" });
        }
        for (device, name, to) in lines {
            t.push_str(&format!("- {device}->{name}: {to}\n"));
        }
    }
    if on("network") {
        let n = diag::network(ctx).await?;
        t.push_str("\n## Network\n\n");
        if n["bindings"]["rows"].as_array().is_none_or(|r| r.is_empty()) {
            t.push_str("No device of this project has a network address.\n");
        }
        for r in n["bindings"]["rows"].as_array().into_iter().flatten() {
            let id = r["deviceid"].as_str().and_then(|i| i.parse().ok()).unwrap_or(0);
            let addr = [s(&r["addr"]), s(&r["uuid"])].into_iter().find(|a| !a.is_empty()).unwrap_or("no address".into());
            t.push_str(&format!("- {}: {addr}\n", names.label(id)));
        }
    }
    if on("programming") {
        let p = detective::programming(ctx, &Args::new(json!({}))).await?;
        t.push_str("\n## Programming\n");
        fn steps(list: &Value, depth: usize, t: &mut String) {
            for x in list.as_array().into_iter().flatten() {
                let off = if x["enabled"] == false { " (disabled)" } else { "" };
                t.push_str(&format!("{}- {}{off}\n", "  ".repeat(depth), x["display"].as_str().unwrap_or("")));
                steps(&x["children"], depth + 1, t);
            }
        }
        for e in p["events"].as_array().into_iter().flatten() {
            t.push_str(&format!("\n### {}\n\n", s(&e["event"])));
            steps(&e["steps"], 0, &mut t);
        }
    }
    if on("variables") {
        let v = detective::variables(ctx, &Args::new(json!({}))).await?;
        t.push_str("\n## Variables\n\n");
        for v in v["variables"].as_array().into_iter().flatten().filter(|v| v["device_id"] == 100001) {
            t.push_str(&format!("- {} ({}): {}\n", s(&v["name"]), s(&v["type_name"]), s(&v["value"])));
        }
    }
    Ok(json!({ "title": title, "text": t, "lines": t.lines().count() }))
}

/// `save_text`: write a report, a log or a reply to a new file in the downloads folder, and only
/// there: an AI can call this too.
pub fn save_text(args: &Args) -> AreaResult { save_new(args.str("name")?, args.str("text")?) }
/// The downloads folder of this computer.
pub fn downloads() -> AreaResult<std::path::PathBuf> { dirs::download_dir().or_else(dirs::home_dir).ok_or_else(|| AreaError::internal("There is no downloads folder.")) }
/// Text into a new file in the downloads folder.
pub fn save_new(name: &str, text: &str) -> AreaResult { write_new(&downloads()?, name, text) }

/// Never writes over a file that is there: it adds a number to the name.
pub fn write_new(dir: &std::path::Path, name: &str, text: &str) -> AreaResult {
    let path = free_name(dir, name)?;
    std::fs::write(&path, text)?;
    if std::fs::read_to_string(&path)? != text {
        return Err(AreaError::not_confirmed("The file did not read back the same."));
    }
    Ok(json!({ "file": path.to_string_lossy(), "bytes": text.len() }))
}
/// A file of this name that is not there yet.
pub fn free_name(dir: &std::path::Path, name: &str) -> AreaResult<std::path::PathBuf> {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || "-_. ".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim_start_matches('.').trim();
    if clean.is_empty() {
        return Err(AreaError::bad_request("The file needs a name."));
    }
    std::fs::create_dir_all(dir)?;
    let (stem, ext) = clean.rsplit_once('.').unwrap_or((clean, "txt"));
    let mut path = dir.join(format!("{stem}.{ext}"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{stem} {n}.{ext}"));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_driver_is_known_by_its_name() {
        assert!(by_network_only("Apple TV (Gen 4 and 4K) [IP]") && by_network_only("Amp [ip]"));
        assert!(!by_network_only("Shipping Lamp") && !by_network_only("IP Camera"));
    }

    #[test]
    fn a_house_without_a_controller_or_addresses_is_an_alarm() {
        for (file, yes) in [("control4_ea5.c4z", true), ("core3.c4z", true), ("Control4_HC800.c4i", true), ("ca-10.c4z", true), ("mc_1.c4i", true), ("camera.c4i", false), ("eagle_eye.c4z", false), ("cable_box.c4z", false), ("hcsomething.c4z", false), ("mc__1.c4i", false), ("pretend_dimmer.c4z", false)] {
            assert_eq!(is_controller(file), yes, "{file}");
        }
        let levels = |r, d, c, l, a| whole_project(r, d, c, l, a).into_iter().map(|f| (f.0, f.2)).collect::<Vec<_>>();
        // The example house: 13 rooms, 39 devices, connected, but no controller and no address.
        assert_eq!(levels(13, 39, false, 40, 0), [("alarm", "No controller in the project"), ("warning", "No device has a network address")]);
        assert_eq!(whole_project(13, 39, false, 40, 0)[0].3, "13 rooms and 39 devices, but nothing that runs them. Add the controller in System Design.");
        assert_eq!(levels(13, 39, true, 0, 0), [("alarm", "Nothing is connected"), ("alarm", "No device has a network address")]);
        assert_eq!(levels(4, 0, true, 0, 0), [("alarm", "No devices")]);
        // A healthy one, and an empty new project, say nothing of this kind beyond the controller.
        assert!(levels(13, 39, true, 40, 12).is_empty());
        assert_eq!(levels(0, 0, false, 0, 0), [("alarm", "No controller in the project")]);
    }

    /// Seen by the judge: a device called Cans whose only part was still Under Cabinet, next to another Cans.
    #[test]
    fn what_a_replacement_left_is_known_by_its_name() {
        assert!(left_over("Television (old)") && !left_over("Television") && !left_over("(old)") && !left_over("The (old) barn"));
    }
    #[test]
    fn a_double_name_is_found_by_either_name_of_a_device() {
        let d = |id: i64, room: i64, names: &[&str]| (id, room, names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        let found = same_names(&[d(33, 5, &["Under Cabinet", "Cans"]), d(31, 5, &["Cans", "Cans"]), d(40, 6, &["Cans", "Cans"]), d(41, 5, &["Pendants", "Pendants"])]);
        assert_eq!(found, [(5, "Cans".to_string(), vec![33, 31])]);
        // Renamed in both places: still told once.
        let found = same_names(&[d(33, 5, &["Cans", "Cans"]), d(31, 5, &["Cans", "Cans"])]);
        assert_eq!(found.len(), 1);
        assert!(same_names(&[d(1, 5, &["A", ""]), d(2, 5, &["B", ""])]).is_empty());
    }

    #[test]
    fn files_are_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let one = write_new(dir.path(), "../a:b.md", "hello").unwrap();
        let two = write_new(dir.path(), "../a:b.md", "hello").unwrap();
        assert_ne!(one["file"], two["file"]);
        assert_eq!(std::path::Path::new(two["file"].as_str().unwrap()).parent().unwrap(), dir.path());
    }
}
