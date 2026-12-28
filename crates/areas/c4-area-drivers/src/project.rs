//! Drivers in the project on the controller: which driver files it uses, the driver view
//! of one device, adding a device from a driver, and the controller's own driver files.
//!
//! Everything a device's driver declares arrives with the project item list: the Director
//! sends the whole `<devicedata>` of every device (the same XML as the driver file), the
//! property values in `<state>`, and the file name in `<itemdata>`. So the driver view of
//! a device needs no second source and is read with the same reader as a driver file.

use crate::{driverfile, library, online};
use c4_ctx::c4_core::{decode, Element, Param, RequestOptions};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

const FULL_KEY: &str = "drivers:items_full";

/// One project item that carries a driver.
#[derive(Debug, Clone)]
pub struct DriverItem<'a> {
    /// Item id.
    pub id: i64,
    /// Item name.
    pub name: String,
    /// Wire type: 6 device (protocol driver), 7 proxy, 9 agent.
    pub item_type: i64,
    /// Id of the item it sits under.
    pub parent: i64,
    /// Id and name of the room it is in (0 and empty when it is not in a room).
    pub room: (i64, String),
    /// Driver file name from `itemdata/config_data_file`.
    pub file: String,
    /// The raw `<item>`.
    pub el: &'a Element,
}

fn text<'a>(e: &'a Element, tag: &str) -> &'a str {
    e.child_text(tag).map(str::trim).unwrap_or("")
}

fn kind_name(t: i64) -> &'static str {
    match t {
        6 => "device",
        7 => "proxy",
        9 => "agent",
        8 => "room",
        _ => "other",
    }
}

/// Walk the `GetItems` reply: every room, and every item that carries a driver.
pub fn walk(root: &Element) -> (Vec<(i64, String, String)>, Vec<DriverItem<'_>>) {
    fn go<'a>(
        e: &'a Element,
        parent: i64,
        room: &(i64, String),
        path: &str,
        rooms: &mut Vec<(i64, String, String)>,
        out: &mut Vec<DriverItem<'a>>,
    ) {
        let id: i64 = text(e, "id").parse().unwrap_or(0);
        let name = text(e, "name").to_string();
        let item_type: i64 = text(e, "type").parse().unwrap_or(0);
        let mut room = room.clone();
        let here = if path.is_empty() { name.clone() } else { format!("{path} > {name}") };
        if item_type == 8 {
            room = (id, name.clone());
            rooms.push((id, name.clone(), path.to_string()));
        }
        if id > 0 && e.child("devicedata").is_some() {
            let file = e.child("itemdata").map(|d| text(d, "config_data_file")).unwrap_or("").to_string();
            out.push(DriverItem { id, name, item_type, parent, room: room.clone(), file, el: e });
        }
        if let Some(sub) = e.child("subitems") {
            // the project root is not part of a room's path
            let next = if item_type == 1 { "" } else { here.as_str() };
            for c in sub.children_named("item") {
                go(c, id, &room, if item_type >= 8 { path } else { next }, rooms, out);
            }
        }
    }
    let mut rooms = Vec::new();
    let mut out = Vec::new();
    let none = (0, String::new());
    let top: Vec<&Element> = match root.child("systemitems") {
        Some(s) => s.children_named("item").collect(),
        None => root.children_named("item").collect(),
    };
    for e in top {
        go(e, 0, &none, "", &mut rooms, &mut out);
    }
    (rooms, out)
}

fn dd_text<'a>(it: &DriverItem<'a>, tag: &str) -> &'a str {
    it.el.child("devicedata").map(|d| text(d, tag)).unwrap_or("")
}

fn dd_proxy(it: &DriverItem) -> String {
    let Some(dd) = it.el.child("devicedata") else { return String::new() };
    let direct = text(dd, "proxy");
    if !direct.is_empty() {
        return direct.to_string();
    }
    dd.child("proxies")
        .map(|p| p.children_named("proxy").map(|x| x.text.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

/// The row System Design has for this item: a device and its first proxy are one row there, with the number of the proxy.
fn shown_id(it: &DriverItem) -> i64 {
    if it.item_type != 6 { return it.id }
    let subs = it.el.child("subitems");
    subs.iter().flat_map(|s| s.children_named("item")).find(|c| text(c, "type") == "7").and_then(|c| text(c, "id").parse().ok()).unwrap_or(it.id)
}

fn item_row(it: &DriverItem) -> Value {
    json!({
        "id": it.id,
        "name": it.name,
        "kind": kind_name(it.item_type),
        "parent": it.parent,
        "room_id": it.room.0,
        "room": it.room.1,
        "file": it.file,
        "driver_name": dd_text(it, "name"),
        "manufacturer": dd_text(it, "manufacturer"),
        "model": dd_text(it, "model"),
        "version": dd_text(it, "version"),
        "proxy": dd_proxy(it),
        "control": dd_text(it, "control"),
    })
}

/// What a driver is called: by itself, else by the copy of this computer. What is built into the controller says
/// nothing: with one item it is called what that is called, with several their names would only mislead.
fn name_of(file: &str, own: &str, here: Option<&str>, used: &[&DriverItem]) -> String {
    let good = |n: &&str| !n.is_empty() && !n.eq_ignore_ascii_case(file);
    if let Some(n) = Some(own).filter(good).or(here.filter(good)) { return n.to_string() }
    if used.iter().all(|u| u.item_type == 8) { return "Room".into() }
    if let [one] = used { one.name.clone() } else { file.to_string() }
}

/// `in_project` from an item list: the devices, and one row per driver file with the
/// version on the controller next to the version in the library on this PC.
pub fn in_project_from(root: &Element, lib: Option<&library::Library>) -> Value {
    let (rooms, items) = walk(root);
    let mut by_file: BTreeMap<String, Vec<&DriverItem>> = BTreeMap::new();
    for it in &items {
        if !it.file.is_empty() {
            by_file.entry(it.file.clone()).or_default().push(it);
        }
    }
    let mut drivers = Vec::new();
    for (file, used) in &by_file {
        let first = used[0];
        // One device that is behind makes the driver one that needs an update.
        let controller_version = versions_of(used.iter().copied()).into_iter().next().unwrap_or_default();
        let local = lib.and_then(|l| library::find(l, file)).filter(|e| e.source == "file");
        let (status, detail) = match local {
            None => ("not_local", "No copy of this driver file is on this computer.".to_string()),
            Some(e) => match library::compare_versions(&e.latest.version, &controller_version) {
                std::cmp::Ordering::Equal if controller_version.is_empty() && e.latest.version.is_empty() => {
                    ("same", "Both copies carry no version number.".to_string())
                }
                std::cmp::Ordering::Equal => ("same", "The controller and this computer have the same version.".to_string()),
                std::cmp::Ordering::Greater => (
                    "local_newer",
                    format!("This computer has a newer version ({}) than the controller ({}).", e.latest.version, controller_version),
                ),
                std::cmp::Ordering::Less => (
                    "controller_newer",
                    format!("The controller has a newer version ({}) than this computer ({}).", controller_version, e.latest.version),
                ),
            },
        };
        drivers.push(json!({
            "file": file,
            "kind": if file.to_ascii_lowercase().ends_with(".c4z") { "c4z" } else { "c4i" },
            "name": name_of(file, dd_text(first, "name"), local.map(|e| e.latest.name.as_str()), used),
            "manufacturer": dd_text(first, "manufacturer"),
            "model": dd_text(first, "model"),
            "proxy": dd_proxy(first),
            "control": dd_text(first, "control"),
            "method": first.el.child("devicedata").map(|d| driverfile::method(d.find_all("connections/connection").into_iter().filter(|c| !text(c, "consumer").eq_ignore_ascii_case("false")).flat_map(|c| c.find_all("classes/class/classname")).map(|c| c.text.as_str()))).unwrap_or_default(),
            "agent": used.iter().any(|u| u.item_type == 9),
            "controller_version": controller_version,
            "local_version": local.map(|e| e.latest.version.clone()),
            "status": status,
            "status_detail": detail,
            "count": used.len(),
            "used_by": used.iter().map(|u| json!({ "id": u.id, "shown": shown_id(u), "name": u.name, "kind": kind_name(u.item_type), "room": u.room.1, "room_id": u.room.0 })).collect::<Vec<_>>(),
        }));
    }
    json!({
        "driver_count": drivers.len(),
        "item_count": items.len(),
        "drivers": drivers,
        "items": items.iter().map(item_row).collect::<Vec<_>>(),
        "rooms": rooms.iter().map(|(id, name, path)| json!({ "id": id, "name": name, "path": path })).collect::<Vec<_>>(),
    })
}

/// The whole item list with every driver description (`GetItems` without a filter, about
/// twice the size of the shared one). The list Composer's filter gives has no
/// `<devicedata>` for devices, so driver names and versions need this one. It is read at
/// most once per five minutes, and again when the shared item tree shows that an item was
/// added, removed or renamed.
async fn full_items(ctx: &Ctx) -> AreaResult<Arc<(c4_ctx::c4_core::Response, Vec<(i64, String)>)>> {
    let shared = ctx.items().await?;
    let now: Vec<(i64, String)> = shared.all().iter().map(|n| (n.id, n.name.clone())).collect();
    for attempt in 0..2 {
        let now2 = now.clone();
        let got = ctx
            .cached(FULL_KEY, Duration::from_secs(300), || async move {
                // `GetItems` with no filter, as c4-core's `get_items(None)` sends it. The
                // reply is a few megabytes, so it gets more time than an ordinary call.
                let d = ctx.director().await?;
                let opts = RequestOptions { timeout: Some(Duration::from_secs(90)), ..RequestOptions::default() };
                let r = d.call_with("GetItems", &[], &opts).await?.check()?;
                Ok((r, now2))
            })
            .await?;
        if got.1 == now || attempt == 1 {
            return Ok(got);
        }
        ctx.invalidate(FULL_KEY);
    }
    unreachable!("the loop returns on its second pass")
}

/// `in_project`.
pub async fn in_project(ctx: &Ctx) -> AreaResult {
    let full = full_items(ctx).await?;
    let lib = library::get(ctx).await.ok();
    Ok(in_project_from(&full.0.root, lib.as_deref()))
}

/// `rooms`: where a device can be added.
pub async fn rooms(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let rooms: Vec<Value> = items
        .rooms()
        .iter()
        .map(|r| {
            let path: Vec<String> = items
                .path(r.id)
                .iter()
                .filter(|n| n.id != r.id && n.item_type != 1)
                .map(|n| n.name.clone())
                .collect();
            json!({ "id": r.id, "name": r.name, "path": path.join(" > ") })
        })
        .collect();
    Ok(json!({ "rooms": rooms }))
}

/// Property values out of an item's `<state>` (a Lua driver keeps them in
/// `<lua_gen_persisting><properties>`). The state arrives as escaped XML text.
pub fn state_properties(item: &Element) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(state) = item.child("state") else { return out };
    // Either the state is text holding XML, or (already unescaped by a proxy) real children.
    let xml = if state.children.is_empty() { state.text.trim().to_string() } else { state.inner_xml() };
    if !xml.contains("<properties") {
        return out;
    }
    if let Ok(doc) = roxmltree::Document::parse(&xml) {
        for p in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "property") {
            let get = |tag: &str| {
                p.children()
                    .find(|c| c.is_element() && c.tag_name().name() == tag)
                    .map(|c| c.text().unwrap_or("").to_string())
            };
            if let Some(name) = get("name") {
                out.insert(name.trim().to_string(), get("value").unwrap_or_default());
            }
        }
    } else if let Ok(re) = regex::Regex::new(r"(?s)<property>\s*<name>([^<]*)</name>\s*<value>([^<]*)</value>") {
        for c in re.captures_iter(&xml) {
            out.insert(c4_ctx::c4_core::unescape(c[1].trim()), c4_ctx::c4_core::unescape(&c[2]));
        }
    }
    out
}

/// The driver view of one item out of a whole item list (no further calls).
pub fn device_from(root: &Element, id: i64) -> Result<Value, AreaError> {
    let (_, items) = walk(root);
    let it = items
        .iter()
        .find(|i| i.id == id)
        .ok_or_else(|| AreaError::not_found(format!("Item {id} is not a device with a driver in this project.")))?;
    let related: Vec<Value> = items
        .iter()
        .filter(|o| o.id != it.id && ((o.id == it.parent && o.item_type == 6) || (o.parent == it.id && it.item_type == 6)))
        .map(|o| related_row(o.id, &o.name, o.item_type, &o.file, o.id == it.parent))
        .collect();
    view_of(it.el, it.item_type, it.parent, &it.room, related)
}

fn related_row(id: i64, name: &str, item_type: i64, file: &str, is_parent: bool) -> Value {
    json!({
        "id": id,
        "name": name,
        "kind": kind_name(item_type),
        "file": file,
        "relation": if is_parent { "driver of this proxy" } else { "proxy of this driver" },
    })
}

/// The driver view of one `<item>` element (from `GetItems` or `GetItem`): what its driver
/// declares, with the property values out of its `<state>`.
pub fn view_of(el: &Element, item_type: i64, parent: i64, room: &(i64, String), related: Vec<Value>) -> Result<Value, AreaError> {
    let id: i64 = text(el, "id").parse().unwrap_or(0);
    let dd = el
        .child("devicedata")
        .ok_or_else(|| AreaError::not_found(format!("Item {id} is not a device with a driver in this project.")))?;
    let mut driver = driverfile::parse(&dd.to_xml()).map_err(AreaError::internal)?;

    // current property values
    let values = state_properties(el);
    let mut has_values = false;
    if let Some(props) = driver.get_mut("properties").and_then(|p| p.as_array_mut()) {
        for p in props.iter_mut() {
            let name = p["name"].as_str().unwrap_or("").to_string();
            let password = p["password"].as_bool().unwrap_or(false);
            match values.get(&name) {
                Some(_) if password => {
                    // A password reads back scrambled. Never show it, never send it back.
                    p["value"] = Value::Null;
                    p["hidden"] = json!(true);
                    has_values = true;
                }
                Some(v) => {
                    p["value"] = json!(v);
                    has_values = true;
                }
                None => p["value"] = Value::Null,
            }
        }
    }

    let state_value_names: Vec<&str> = el
        .child("state_values")
        .map(|s| s.children_named("value").filter_map(|v| v.attr("name")).collect())
        .unwrap_or_default();
    let itemdata = el.child("itemdata");

    Ok(json!({
        "id": id,
        "name": text(el, "name"),
        "kind": kind_name(item_type),
        "parent": parent,
        "room_id": room.0,
        "room": room.1,
        "file": itemdata.map(|d| text(d, "config_data_file")).unwrap_or(""),
        "created": text(el, "created_datetime"),
        "small_image": itemdata.map(|d| text(d, "small_image")).unwrap_or(""),
        "large_image": itemdata.map(|d| text(d, "large_image")).unwrap_or(""),
        "has_property_values": has_values,
        "state_values": state_value_names,
        "related": related,
        "driver": driver,
    }))
}

/// One device read fresh from the controller (`GetItem`, about 20 KB), placed in the
/// project with the shared item tree. The item list Composer's filter gives carries no
/// driver description for devices, and `GetItem` does.
pub async fn device_now(ctx: &Ctx, id: i64) -> Result<Value, AreaError> { device_live(ctx, id).await }
async fn device_live(ctx: &Ctx, id: i64) -> Result<Value, AreaError> {
    let items = ctx.items().await?;
    let node = items.by_id(id).ok_or_else(|| AreaError::not_found(format!("There is no item {id} in this project.")))?;
    let room = items
        .path(id)
        .iter()
        .rev()
        .find(|n| n.item_type == 8)
        .map(|n| (n.id, n.name.clone()))
        .unwrap_or((0, String::new()));
    let mut related = Vec::new();
    if let Some(p) = items.by_id(node.parent).filter(|p| p.item_type == 6) {
        related.push(related_row(p.id, &p.name, p.item_type, p.driver_file.as_deref().unwrap_or(""), true));
    }
    if node.item_type == 6 {
        for c in &node.children {
            related.push(related_row(c.id, &c.name, c.item_type, c.driver_file.as_deref().unwrap_or(""), false));
        }
    }
    let d = ctx.director().await?;
    let r = d.get_item(id).await?.check()?;
    let el = r
        .root
        .iter("item")
        .find(|e| text(e, "id") == id.to_string())
        .ok_or_else(|| AreaError::not_found(format!("The controller has no item {id}.")))?;
    view_of(el, node.item_type, node.parent, &room, related)
}

/// `device`: the driver view of one device: what its driver declares, the property values,
/// the live variables and connections, and documentation and Lua from the library copy of
/// its driver file when this PC has one.
pub async fn device(ctx: &Ctx, id: i64) -> AreaResult {
    let items = ctx.items().await?;
    let mut v = device_live(ctx, id).await?;
    let d = ctx.director().await?;

    // live: variables and bindings (reads)
    v["variables"] = match d.get_variables_by_device(id).await {
        Ok(r) => match r.check() {
            Ok(r) => json!(decode::variables(&r.root)),
            Err(e) => json!({ "error": e.to_string() }),
        },
        Err(e) => json!({ "error": e.to_string() }),
    };
    v["bindings"] = match d.get_bindings_by_device(id).await {
        Ok(r) => match r.check() {
            Ok(r) => {
                let names: HashMap<i64, String> = items.all().iter().map(|n| (n.id, n.name.clone())).collect();
                let mut b = json!(decode::bindings(&r.root));
                if let Some(rows) = b.as_array_mut() {
                    for row in rows {
                        if let Some(bound) = row.get_mut("bound").and_then(|x| x.as_array_mut()) {
                            for end in bound {
                                let dev = end.get("device_id").and_then(|x| x.as_i64()).unwrap_or(0);
                                end["device_name"] = json!(names.get(&dev).cloned().unwrap_or_default());
                            }
                        }
                    }
                }
                b
            }
            Err(e) => json!({ "error": e.to_string() }),
        },
        Err(e) => json!({ "error": e.to_string() }),
    };

    // documentation and Lua: from the library copy of the driver file
    let file = v["file"].as_str().unwrap_or("").to_string();
    let device_version = v["driver"]["version"].as_str().unwrap_or("").to_string();
    let mut library_copy = Value::Null;
    if !file.is_empty() {
        if let Ok(full) = library::file(ctx, None, Some(&file)).await {
            if full.get("catalog_only").is_none() {
                let lib_version = full["summary"]["version"].as_str().unwrap_or("").to_string();
                library_copy = json!({
                    "path": full["path"],
                    "version": lib_version,
                    "same_version": lib_version == device_version,
                    "members": full["members"],
                });
                v["documentation"] = full["documentation"].clone();
                v["lua"] = full["lua"].clone();
            }
        }
    }
    if v.get("documentation").map(|d| d.is_null()).unwrap_or(true) {
        // inline documentation travels with the item; a file inside a .c4z does not
        let doc = &v["driver"]["documentation"];
        let inline = doc.get("inline").and_then(|x| x.as_str()).unwrap_or("");
        let dfile = doc.get("file").and_then(|x| x.as_str()).unwrap_or("");
        v["documentation"] = if !inline.is_empty() {
            driverfile::shape_doc("sent by the controller", inline.as_bytes())
        } else if !dfile.is_empty() {
            json!({ "kind": "missing", "source": dfile, "html": Value::Null,
                "text": format!("The documentation is the file {dfile} inside {file}. That driver file is not on this computer, so it cannot be shown. Copy it from the controller to this computer on the Drivers page.") })
        } else {
            Value::Null
        };
    }
    v["library_copy"] = library_copy;
    Ok(v)
}

/// `item_xml`: one device exactly as the controller describes it (`GetItem`), for when the
/// tidy view is not enough. Property values that are passwords are not removed here: this
/// is the raw reply, shown only when asked for.
pub async fn item_xml(ctx: &Ctx, id: i64) -> AreaResult {
    let d = ctx.director().await?;
    let r = d.get_item(id).await?.check()?;
    if r.is_empty() {
        return Err(AreaError::not_found(format!("There is no item {id}.")));
    }
    Ok(json!({ "id": id, "xml": r.raw }))
}

/// `add_device`: add a device to a room from a driver file that is on the controller
/// (`AddDevice` with the full file name; `.c4z` goes as `c4z_name`, `.c4i` as `c4i_name`).
/// With `install` a file that the controller does not have is first copied to it, from the
/// library on this computer or the online database, through the controller's own file
/// service. Read back: the new item must be in the project under that room.
pub async fn add_device(ctx: &Ctx, room: i64, name: &str, file: &str, install: bool, dry_run: bool, found: Option<&str>, address: Option<&str>) -> AreaResult {
    let name = name.trim();
    let file = file.trim();
    if name.is_empty() {
        return Err(AreaError::bad_request("Give the new device a name."));
    }
    if !driverfile::is_driver_name(file) {
        return Err(AreaError::bad_request("The driver file name must end in .c4i or .c4z."));
    }
    if file.contains('/') || file.contains('\\') {
        return Err(AreaError::bad_request("Give the driver's file name, not a path."));
    }
    // One at a time: what is new in the project is found by comparing before and after.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let items = ctx.items().await?;
    match items.by_id(room) {
        Some(n) if n.item_type == 8 => {}
        Some(_) => return Err(AreaError::bad_request("A device is added to a room. Pick a room.")),
        None => return Err(AreaError::not_found(format!("There is no room {room}."))),
    }
    let before: std::collections::HashSet<i64> = items.all().iter().map(|n| n.id).collect();

    // The device that announced itself, asked before anything is added: one that is gone, or in the project already,
    // must not leave a second device behind.
    let seen = found.map(str::trim).filter(|u| !u.is_empty());
    let announced = match seen {
        Some(uuid) => Some(announced(ctx, uuid).await?),
        None => None,
    };
    if dry_run {
        let mut p = add_plan(ctx, file).await?;
        p["dry_run"] = json!(true);
        if let Some(why) = c4_ctx::c4_core::drivers::no_device_behind(file) { p["note"] = json!(why) }
        p["would"] = json!(match seen {
            Some(u) => format!("Add \"{name}\" from {file} and tie it to the device that announced itself as {u}."),
            None => format!("Add \"{name}\" from {file}."),
        });
        return Ok(p);
    }
    let mut installed = Value::Null;
    let mut put: Vec<String> = Vec::new();
    let mut trouble = String::new();
    if install {
        match ensure(ctx, file).await {
            Ok((how, files)) => { installed = json!(how); put = files }
            // Without its file service the controller may still have the file: try, and say why if not.
            Err(e) if e.code == "file_service" => trouble = format!(" {}", e.message),
            Err(e) => return Err(e),
        }
    }

    // The same call as c4-core's `add_device` (`c4i_name` for a .c4i, `c4z_name` for a
    // .c4z), with a longer wait: loading a .c4z took the lab controller more than 15 s.
    // It is sent ONCE. When no reply comes in time the device may still have been added,
    // so the project is read again instead of sending it a second time.
    let d = ctx.director().await?;
    let (param, wire_file) = c4_ctx::c4_core::add_device_param(file);
    let opts = RequestOptions { timeout: Some(Duration::from_secs(90)), ..RequestOptions::default() };
    let sent = d
        .call_with(
            "AddDevice",
            &[Param::number("idparent", room), Param::string("name", name), Param::string(param, wire_file)],
            &opts,
        )
        .await;
    let (ids, slow) = match sent {
        Ok(r) => match r.check() {
            Ok(r) => (r.added_device_ids(), false),
            Err(c4_ctx::c4_core::Error::Fault { message, .. }) => return Err(after_refusal(ctx, name, file, &before, &put, &message).await),
            Err(e) => return Err(e.into()),
        },
        Err(c4_ctx::c4_core::Error::Timeout { .. }) => (Vec::new(), true),
        Err(e) => return Err(e.into()),
    };
    ctx.invalidate_items();
    ctx.invalidate(FULL_KEY);
    let mut found = None;
    for attempt in 0..if slow { 3 } else { 1 } {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        let after = ctx.items_fresh().await?;
        let new_ids: Vec<i64> = after.all().iter().map(|n| n.id).filter(|i| !before.contains(i)).collect();
        let device_id = ids
            .iter()
            .copied()
            .find(|i| after.by_id(*i).is_some())
            .or_else(|| after.all().iter().find(|n| new_ids.contains(&n.id) && n.parent == room && n.name == name).map(|n| n.id));
        if let Some(n) = device_id.and_then(|i| after.by_id(i)) {
            found = Some(json!({
                "id": n.id,
                "name": n.name,
                "file": file,
                "room": room,
                "created": new_ids,
                "installed": installed,
                "slow": slow,
                "undo": [{ "op": "remove_device", "args": { "id": n.id } }],
            }));
            break;
        }
    }
    // The controller gives the name to the driver item and names the proxy (the device the
    // customer sees) after the driver, with a number when that name is taken. With one
    // proxy, give it the asked name too (`EditItemName`, read back).
    if let Some(v) = found.as_mut() {
        let device_id = v["id"].as_i64().unwrap_or(0);
        let now = ctx.items().await?;
        let proxies: Vec<(i64, String)> = now
            .by_id(device_id)
            .map(|n| n.children.iter().filter(|c| c.item_type == 7).map(|c| (c.id, c.name.clone())).collect())
            .unwrap_or_default();
        let mut shown = proxies.clone();
        if let [(pid, pname)] = proxies.as_slice() {
            if pname != name {
                d.edit_item_name(*pid, name).await?.check()?;
                ctx.invalidate_items();
                let again = ctx.items_fresh().await?;
                let read = again.by_id(*pid).map(|n| n.name.clone()).unwrap_or_default();
                v["proxy_renamed"] = json!(read == name);
                shown = vec![(*pid, read)];
            }
        }
        v["proxies"] = json!(shown.iter().map(|(i, n)| json!({ "id": i, "name": n })).collect::<Vec<_>>());
        if let Some(why) = c4_ctx::c4_core::drivers::no_device_behind(file).filter(|_| shown.is_empty()) { v["note"] = json!(why) }
        // The controller gives a thermostat to other rooms too when they have none. Only a hint: the device is added either way.
        let mut also: Vec<String> = Vec::new();
        for (pid, _) in &shown {
            let Ok(Ok(r)) = d.get_bindings_by_device(*pid).await.map(|r| r.check()) else { continue };
            for n in ends_in_rooms(&json!(decode::bindings(&r.root))).into_iter().filter(|i| *i != room).filter_map(|i| now.by_id(i)).filter(|n| n.item_type == 8) { if !also.contains(&n.name) { also.push(n.name.clone()) } }
        }
        if !also.is_empty() { v["also_used_for"] = json!(also) }
        // Everything the controller made for it goes with it when the add is taken back: a receiver brings its radios.
        let with: Vec<i64> = v["created"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|i| *i != device_id).collect();
        // System Design remembers it and takes it back: with the bands the controller gives the room ("Cable TV"), also when
        // those come later, and not when somebody has worked with it since.
        let now = ctx.items().await?;
        let outer = |i: &i64| now.by_id(*i).is_some_and(|n| !with.contains(&n.parent) && n.parent != device_id && !c4_area_system::is_room_band(n));
        let tops: Vec<i64> = std::iter::once(device_id).chain(with.iter().copied().filter(outer)).collect();
        v["undo"] = c4_area_system::made(ctx, &items, &now, &tops).await;
        v["undo"][0]["area"] = json!("system");
        if let (Some(uuid), Some(kind)) = (seen, announced.as_deref()) {
            let mut made = vec![device_id];
            made.extend(with.iter().copied());
            // The device is there: that is not taken back for the address.
            match tie(ctx, &made, uuid, kind).await {
                Ok(t) => v["address"] = t,
                // Without a network connection there is nothing to give an address to.
                Err(e) if e.message == NO_POINT => v["note"] = json!(format!("{name} is in the project. Its driver has no network connection, so it has no address to set. How it is connected is in its Properties.")),
                Err(e) => v["note"] = json!(format!("{name} is in the project, but it did not get its address: {} Give it one under Connections, Network.", e.message)),
            }
            ctx.invalidate_items();
        } else if let Some(ip) = address.map(str::trim).filter(|a| !a.is_empty()) {
            let mut made = vec![device_id];
            made.extend(with.iter().copied());
            match by_address(ctx, &made, ip).await {
                Ok(t) => v["address"] = t["address"].clone(),
                Err(e) => v["note"] = json!(format!("{name} is in the project, without its address {ip}: {}", e.message)),
            }
        }
        ctx.invalidate(FULL_KEY);
    }
    match found {
        Some(v) => Ok(v),
        None if slow => Err(AreaError::not_confirmed(format!(
            "The controller did not answer in time and \"{name}\" is not in the project yet. It may still appear: refresh before trying again, so it is not added twice."
        ))),
        None => Err(AreaError::not_confirmed(format!(
            "The controller did not add \"{name}\". Most often this means the driver file {file} is not on the controller yet.{trouble}"
        ))),
    }
}

/// Every item that connection points are bound to.
fn ends_in_rooms(bindings: &Value) -> Vec<i64> { bindings.as_array().into_iter().flatten().flat_map(|b| b["bound"].as_array().into_iter().flatten()).filter_map(|e| e["device_id"].as_i64()).collect() }

/// `remove_device`: remove one device (and its proxies) from the project. Read back: the
/// item must be gone. Refuses anything that is not a device.
pub async fn remove_device(ctx: &Ctx, id: i64, with: Vec<i64>) -> AreaResult {
    let items = ctx.items().await?;
    let n = items.by_id(id).ok_or_else(|| AreaError::not_found(format!("There is no item {id}.")))?;
    if n.item_type != 6 && n.item_type != 7 {
        return Err(AreaError::bad_request("Only a device can be removed here."));
    }
    // a proxy that sits under its driver is removed by removing the driver
    let top = |i: i64| match items.by_id(i).and_then(|x| items.by_id(x.parent)) {
        Some(p) if p.item_type == 6 => p.id,
        _ => i,
    };
    let target = top(id);
    let name = items.by_id(target).map(|x| x.name.clone()).unwrap_or_default();
    // What came with it (a receiver's radios): devices only, each once. A room or anything else that is named here is
    // left alone and said in the answer.
    let mut more: Vec<i64> = Vec::new();
    let mut left = Vec::new();
    for w in with {
        let Some(x) = items.by_id(w) else { continue };
        if x.item_type != 6 && x.item_type != 7 {
            left.push(json!({ "id": w, "name": x.name, "why": "It is not a device." }));
            continue;
        }
        let t = top(w);
        if t != target && !more.contains(&t) {
            more.push(t);
        }
    }
    let d = ctx.director().await?;
    d.remove_item(target).await?.check()?;
    ctx.invalidate_items();
    ctx.invalidate(FULL_KEY);
    let read = |e: AreaError| {
        AreaError::not_confirmed(format!(
            "The request to remove \"{name}\" was sent, but the project could not be read again to check it ({}). Refresh to see whether it is gone.",
            e.message
        ))
    };
    let mut after = ctx.items_fresh().await.map_err(read)?;
    if after.by_id(target).is_some() {
        return Err(AreaError::not_confirmed(format!("The controller accepted the request but \"{name}\" is still in the project.")));
    }
    // The controller takes some of them along by itself: only what is still there is asked for.
    let mut also = Vec::new();
    for m in more {
        let Some(x) = after.by_id(m) else { continue };
        let its = x.name.clone();
        d.remove_item(m).await?.check()?;
        ctx.invalidate_items();
        ctx.invalidate(FULL_KEY);
        after = ctx.items_fresh().await.map_err(read)?;
        if after.by_id(m).is_some() {
            return Err(AreaError::not_confirmed(format!("\"{name}\" is removed, but \"{its}\" that came with it is still in the project. Remove it in System Design.")));
        }
        also.push(json!({ "id": m, "name": its }));
    }
    Ok(json!({ "removed": target, "name": name, "also": also, "left": left }))
}

/// The type of a device that announces itself, by its unique id. Refused when it is gone or in the project already.
async fn announced(ctx: &Ctx, uuid: &str) -> AreaResult<String> {
    let d = ctx.director().await?;
    let r = d.get_discovered_devices().await?.check()?;
    let t = |e: &Element, k: &str| e.child_text(k).map(str::trim).unwrap_or("").to_string();
    let dev = r
        .root
        .iter("sddpdevice")
        .find(|e| t(e, "uuid") == uuid)
        .ok_or_else(|| AreaError::not_found("This device does not announce itself any more. Press Refresh, or add its driver from Find a Driver and give it its address under Connections."))?;
    if let Some(i) = t(dev, "deviceid").parse::<i64>().ok().filter(|i| *i > 0) {
        if let Some(n) = ctx.items().await?.by_id(i) {
            return Err(AreaError::conflict(format!("This device is in the project already, as \"{}\".", n.name)));
        }
    }
    Ok(t(dev, "devicetype"))
}

/// The network connection points in a `GetNetworkBindingsByDevice` reply: device, point, the type it looks for, and the
/// unique id or address it has now.
pub fn net_points(root: &Element, device: i64) -> Vec<(i64, i64, String, String)> {
    root.iter("networkbinding")
        .map(|n| {
            let t = |k: &str| n.child_text(k).map(str::trim).unwrap_or("").to_string();
            let has = if t("uuid").is_empty() { t("addr") } else { t("uuid") };
            (t("deviceid").parse().unwrap_or(device), t("networkbindingid").parse().unwrap_or(0), t("ssdptype"), has)
        })
        .collect()
}

/// The unique id each network connection point gets, Composer's own rule: one point takes the announced id as it is;
/// with several, each takes its own type in front of what follows the type in the announced id.
pub fn ids_for(points: &[(i64, i64, String, String)], uuid: &str, kind: &str) -> Vec<(i64, i64, String)> {
    let rest = if kind.is_empty() { None } else { uuid.strip_prefix(kind) };
    points
        .iter()
        .map(|(device, point, own, _)| {
            let id = match rest {
                Some(rest) if points.len() > 1 && !own.is_empty() => format!("{own}{rest}"),
                _ => uuid.to_string(),
            };
            (*device, *point, id)
        })
        .collect()
}

/// Every network connection point of these items, each once.
async fn points_of(d: &c4_ctx::c4_core::Director, made: &[i64]) -> AreaResult<Vec<(i64, i64, String, String)>> {
    let mut points: Vec<(i64, i64, String, String)> = Vec::new();
    for id in made {
        let r = d.get_network_bindings_by_device(*id).await?.check()?;
        for p in net_points(&r.root, *id) {
            if p.1 > 0 && !points.iter().any(|q| q.0 == p.0 && q.1 == p.1) {
                points.push(p);
            }
        }
    }
    Ok(points)
}

const NO_POINT: &str = "its driver has no network connection.";

/// Tie what was just added to the device that announced itself, as Composer does after its own add
/// (`AddNetworkBinding` with address type 1 and the unique id). Read back from the device's own network entries.
async fn tie(ctx: &Ctx, made: &[i64], uuid: &str, kind: &str) -> AreaResult {
    const BY_UNIQUE_ID: i64 = 1;
    let d = ctx.director().await?;
    // The connection points of a new device take a moment.
    let mut points = points_of(&d, made).await?;
    for _ in 0..5 {
        if !points.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        points = points_of(&d, made).await?;
    }
    if points.is_empty() {
        return Err(AreaError::conflict(NO_POINT));
    }
    let want = ids_for(&points, uuid, kind);
    for (device, point, id) in &want {
        d.add_network_binding(*device, *point, BY_UNIQUE_ID, id, kind).await?.check()?;
    }
    for attempt in 0..6 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        let now = points_of(&d, made).await?;
        let ok = want.iter().all(|(device, point, id)| now.iter().any(|p| p.0 == *device && p.1 == *point && p.3.eq_ignore_ascii_case(id)));
        if ok {
            return Ok(json!(want.iter().map(|(device, point, id)| json!({ "device": device, "connection": point, "unique_id": id })).collect::<Vec<_>>()));
        }
    }
    Err(AreaError::not_confirmed("the controller took the request, but the device does not show the address."))
}

/// The one network connection an IP address belongs to: the only one there is, or the only one that has no address yet.
fn point_for(points: &[(i64, i64, String, String)]) -> Result<(i64, i64), &'static str> {
    let free: Vec<_> = points.iter().filter(|p| p.3.is_empty()).collect();
    match (points, &free[..]) {
        ([], _) => Err(NO_POINT),
        ([p], _) => Ok((p.0, p.1)),
        (_, [p]) => Ok((p.0, p.1)),
        _ => Err("it has more than one network connection. Give it the address under Connections, Network."),
    }
}
/// Gives an address the way the Connections page does: checked before, read back after.
async fn by_address(ctx: &Ctx, items: &[i64], ip: &str) -> AreaResult {
    let d = ctx.director().await?;
    let mut points = points_of(&d, items).await?;
    for _ in 0..5 {
        if !points.is_empty() { break }
        tokio::time::sleep(Duration::from_millis(400)).await;
        points = points_of(&d, items).await?;
    }
    let (device, binding) = point_for(&points).map_err(AreaError::conflict)?;
    let r = Box::pin(c4_area_connections::dispatch("network_set", json!({ "device": device, "binding": binding, "address": ip }), ctx)).await?;
    Ok(json!({ "address": [{ "device": device, "connection": binding, "address": ip }], "undo": theirs(&r) }))
}
/// The way back of an op of the Connections page, for an answer of ours.
fn theirs(r: &Value) -> Vec<Value> { r["undo"].as_array().into_iter().flatten().map(|u| json!({ "area": "connections", "op": u["op"], "args": u["args"] })).collect() }

/// `this_is`: a device of the project is the one that was found on the network, so it gets its address: by its unique id
/// when the controller heard it, else by its IP address.
pub async fn this_is(ctx: &Ctx, id: i64, found: Option<&str>, address: Option<&str>) -> AreaResult {
    let items = ctx.items_fresh().await?;
    let n = items.by_id(id).ok_or_else(|| AreaError::not_found(format!("There is no item {id}.")))?;
    let top = if n.item_type == 7 { items.by_id(n.parent).unwrap_or(n) } else { n };
    let mut all = vec![top.id];
    all.extend(top.children.iter().map(|c| c.id));
    let name = top.name.clone();
    let some = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let mut out = match (some(found), some(address)) {
        (Some(uuid), _) => {
            let kind = announced(ctx, &uuid).await?;
            let points = points_of(&ctx.director().await?, &all).await?;
            if points.is_empty() { return Err(AreaError::conflict(format!("{name} cannot get an address: {NO_POINT}"))) }
            let (mut undo, mut done) = (vec![], vec![]);
            for (device, point, own) in ids_for(&points, &uuid, &kind) {
                let r = Box::pin(c4_area_connections::dispatch("network_set", json!({ "device": device, "binding": point, "address": own, "type": 1, "search_type": kind }), ctx)).await?;
                // Taken back in the other order.
                undo.splice(0..0, theirs(&r));
                done.push(json!({ "device": device, "connection": point, "unique_id": own }));
            }
            json!({ "address": done, "undo": undo })
        }
        (None, Some(ip)) => by_address(ctx, &all, &ip).await.map_err(|e| AreaError::new(e.status, &e.code, format!("{name}: {}", e.message)))?,
        _ => return Err(AreaError::bad_request("Say which device it is: found or address.")),
    };
    ctx.invalidate_items();
    ctx.invalidate(FULL_KEY);
    out["id"] = json!(id);
    out["name"] = json!(name);
    Ok(out)
}

/// `set_property`: change one driver property (`UPDATE_PROPERTY` with `Name` and `Value`,
/// the shape the Python engine uses). Read back from the item's stored property values.
pub async fn set_property(ctx: &Ctx, id: i64, name: &str, value: &str) -> AreaResult { set_property_looking(ctx, id, name, value, 4).await }
/// The same for a list of them: `looks` is how often it is read back before it counts as not taken. With 0 it is only sent, and
/// whoever sends it reads them all back together.
pub async fn set_property_looking(ctx: &Ctx, id: i64, name: &str, value: &str, looks: usize) -> AreaResult {
    let view = device_live(ctx, id).await?;
    let prop = view["driver"]["properties"]
        .as_array()
        .and_then(|a| a.iter().find(|p| p["name"] == name))
        .ok_or_else(|| AreaError::not_found(format!("This driver has no property named \"{name}\".")))?;
    if prop["readonly"].as_bool().unwrap_or(false) {
        return Err(AreaError::bad_request(format!("\"{name}\" is read-only.")));
    }
    if prop["type"].as_str().unwrap_or("").eq_ignore_ascii_case("LABEL") {
        return Err(AreaError::bad_request(format!("\"{name}\" is a heading, not a setting.")));
    }
    if let Some(list) = prop["items"].as_array() {
        if !list.is_empty() && !list.iter().any(|i| i == value) {
            return Err(AreaError::bad_request(format!("\"{value}\" is not one of the choices for \"{name}\".")));
        }
    }
    let password = prop["password"].as_bool().unwrap_or(false);
    let before = prop["value"].as_str().map(str::to_string);
    let d = ctx.director().await?;
    d.agent_request(id, "UPDATE_PROPERTY", &[("Name", name), ("Value", value)]).await?.check()?;
    if password {
        // A password reads back scrambled, so there is nothing to compare with.
        return Ok(json!({ "id": id, "name": name, "confirmed": false, "no_undo": "the old password cannot be read",
            "note": "Sent. A password reads back scrambled, so it cannot be checked here." }));
    }
    // The driver handles the change itself, so give it a moment, then read the item again.
    let mut last = String::new();
    for _ in 0..looks {
        tokio::time::sleep(Duration::from_millis(600)).await;
        let r = d.get_item(id).await?.check()?;
        let now = r
            .root
            .iter("item")
            .find(|e| text(e, "id") == id.to_string())
            .and_then(|el| state_properties(el).get(name).cloned());
        if let Some(v) = now {
            if v == value {
                ctx.invalidate(FULL_KEY);
                let same = before.as_deref() == Some(value);
                let undo = match before { Some(b) if !same => json!([{ "op": "set_property", "args": { "id": id, "name": name, "value": b } }]), _ => json!([]) };
                return Ok(json!({ "id": id, "name": name, "value": v, "confirmed": true, "unchanged": same, "undo": undo }));
            }
            last = v;
        }
    }
    Err(not_taken(name, &last))
}

pub fn not_taken(name: &str, still: &str) -> AreaError {
    AreaError::not_confirmed(format!("The controller took the change, but \"{name}\" still reads \"{still}\". The driver may have refused the value."))
}

/// `run_action`: press one button of the driver's Actions tab (`LUA_ACTION` with `ACTION`,
/// as the Python engine's driver workshop sends it). An action has no reply to read back;
/// its effect is whatever the driver does. Actions that take parameters are refused: how
/// Composer sends them has not been captured.
pub async fn run_action(ctx: &Ctx, id: i64, command: &str) -> AreaResult {
    let view = device_live(ctx, id).await?;
    let action = view["driver"]["actions"]
        .as_array()
        .and_then(|a| a.iter().find(|p| p["command"] == command))
        .ok_or_else(|| AreaError::not_found(format!("This driver has no action \"{command}\".")))?;
    if action["params"].as_array().map(|p| !p.is_empty()).unwrap_or(false) {
        return Err(AreaError::unsupported("This action asks for values. How Composer sends them has not been captured yet, so it cannot be run from here."));
    }
    let d = ctx.director().await?;
    d.agent_request(id, "LUA_ACTION", &[("ACTION", command)]).await?.check()?;
    Ok(json!({ "id": id, "command": command, "sent": true,
        "note": "Sent to the driver. An action gives no answer; look at the device or its properties for the result." }))
}

/// `discovered`: devices that announce themselves (SDDP). `here`: also listen on the network
/// of this computer for some seconds, for when it stands beside the controller.
pub async fn discovered(ctx: &Ctx, here: bool) -> AreaResult {
    let d = ctx.director().await?;
    let r = d.get_discovered_devices().await?.check()?;
    let lib = library::get(ctx).await.ok();
    let project = ctx.items().await?;
    let mut out: Vec<serde_json::Map<String, Value>> = Vec::new();
    for dev in r.root.iter("sddpdevice") {
        let mut row = serde_json::Map::new();
        for (k, v) in &dev.attrs {
            row.insert(k.clone(), json!(v));
        }
        for c in &dev.children {
            if c.children.is_empty() {
                row.insert(c.name.clone(), json!(c.text.trim()));
            }
        }
        for (ours, theirs) in [("type", "devicetype"), ("ip", "address"), ("proxy", "primary_proxy")] {
            if let Some(v) = row.remove(theirs) { row.insert(ours.into(), v); }
        }
        row.insert("seen_by".into(), json!("controller"));
        out.push(row);
    }
    let mut note = Value::Null;
    if here {
        match c4_ctx::c4_core::discovery::scan(Duration::from_secs(5)).await {
            Ok(found) => {
                for f in found {
                    let known = out.iter().any(|r| r.get("host").and_then(Value::as_str) == Some(&f.host));
                    if known { continue }
                    if let Value::Object(mut o) = json!(f) {
                        o.insert("seen_by".into(), json!("this computer"));
                        out.push(o);
                    }
                }
            }
            Err(e) => note = json!(listen_trouble(&e.to_string())),
        }
    }
    for row in &mut out {
        let driver = row.get("driver").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let in_lib = lib.as_deref().and_then(|l| library::find(l, &driver)).map(|e| e.source == "file").unwrap_or(false);
        let used: Vec<Value> = project.all().iter().filter(|n| !driver.is_empty() && n.driver_file.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(&driver))).map(|n| json!({ "id": n.id, "name": n.name })).collect();
        // The controller says which project item it already is.
        let item = row.get("deviceid").and_then(Value::as_str).and_then(|d| d.parse::<i64>().ok()).and_then(|d| project.by_id(d)).map(|n| json!({ "id": n.id, "name": n.name }));
        row.insert("in_library".into(), json!(in_lib));
        row.insert("item".into(), json!(item));
        row.insert("same_driver".into(), json!(used));
    }
    Ok(json!({ "count": out.len(), "devices": out, "note": note }))
}

/// Why this computer could not listen for devices, and what to do about it.
pub fn listen_trouble(error: &str) -> String {
    let low = error.to_ascii_lowercase();
    let what = if low.contains("in use") {
        "Another program on this computer is listening for devices already (Composer, or a second window of this program). Close it and look again."
    } else if low.contains("denied") || low.contains("not permitted") {
        "This computer does not let the program listen for devices. Allow it in the firewall, then look again."
    } else {
        "This computer could not listen for devices on its network. Check that it is connected, then look again."
    };
    format!("{what} The devices the controller hears are listed all the same.")
}

/// `match_driver`: the driver file for a device that announced itself. Its own answer wins,
/// then its type in the online database.
pub async fn match_driver(ctx: &Ctx, driver: &str, device_type: &str, model: &str, manufacturer: &str) -> AreaResult {
    if c4_ctx::c4_core::discovery::is_driver_file_name(driver) {
        let known = in_project_file(ctx, driver).await? || library::find(&*library::get(ctx).await?, driver).is_some_and(|e| e.source == "file");
        // Name the device and its driver: that is what somebody can look for when the database does not answer.
        let who = [manufacturer, model].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
        let found = known || online::lookup(ctx, driver, None).await.map_err(|e| AreaError::new(e.status, &e.code, format!("{} needs the driver file {driver}. It is not on this computer, and the online database could not be asked. Get the file, then use Driver > Add or Update Driver or Agent, and add the device again.", if who.is_empty() { "This device" } else { &who })))?.is_some();
        if found {
            return Ok(json!({ "file": driver, "how": "named by the device" }));
        }
    }
    let found = online::by_type(ctx, device_type, model, manufacturer).await.map_err(|e| {
        let who = [manufacturer, model].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
        AreaError::new(e.status, &e.code, format!("{} does not say which driver file it needs, and the online database could not be asked. Look for its driver under Find a Driver.", if who.is_empty() { "This device" } else { &who }))
    })?;
    match found {
        Some(f) => Ok(json!({ "file": f, "how": "matched by its type in the online database" })),
        None => Ok(json!({ "file": Value::Null, "how": "no driver found", "named": driver })),
    }
}

async fn in_project_file(ctx: &Ctx, file: &str) -> AreaResult<bool> {
    Ok(ctx.items().await?.all().iter().any(|n| n.driver_file.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(file))))
}

// ---------------------------------------------------------------------------- controller files

pub(crate) fn rest_error(e: c4_ctx::c4_core::Error) -> AreaError {
    let (raw, said) = (e.to_string(), c4_ctx::in_words(&e.to_string()));
    let why = if said == raw { format!("The controller's file service did not answer as expected ({raw}).") } else { said };
    AreaError::new(502, "file_service", format!("{why} Driver files on the controller cannot be listed or changed right now."))
}

/// A file that belongs to the controller's own software: written by Control4 (alone or with somebody), named as
/// Control4 names its own, a building block that other drivers are made of (a proxy), or an agent. Such a file is
/// never taken off. The controller does not say which files came with it, so this is told by what a file says of itself.
pub fn control4_own(filename: &str, raw: &Value) -> bool {
    let first = |t: &str| t.trim().split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").eq_ignore_ascii_case("control4");
    let name = filename.to_ascii_lowercase();
    first(raw["creator"].as_str().unwrap_or("")) || name.starts_with("control4_") || name.starts_with("c4_") || name.starts_with("c4-") || raw["isProxy"] == true || raw["isAgent"] == true
}

/// Where a copy on this computer came from says that a file was brought to the controller from outside: the online
/// database or our own workshop. A file somebody added by hand says nothing: it may be a copy out of a controller, and
/// a whole backup of driver files comes in that way. What was only ever saved from a controller says nothing either.
fn outside(source: &str) -> bool {
    matches!(source, "online" | "ours")
}

/// This computer knows this version of the file from outside the controller. Then it did not come with the controller's
/// software, whoever wrote it, and may go when nobody uses it. A proxy or an agent stays all the same.
pub fn brought(lib: Option<&library::Library>, filename: &str, raw: &Value) -> bool {
    if raw["isProxy"] == true || raw["isAgent"] == true {
        return false;
    }
    let version = match &raw["version"] { Value::String(v) => v.trim().to_string(), Value::Number(n) => n.to_string(), _ => String::new() };
    lib.and_then(|l| library::find(l, filename)).filter(|e| e.source == "file").map_or(false, |e| e.versions.iter().any(|v| outside(&v.source) && v.version == version))
}

/// One file of the controller as the list shows it: what it is, how many items of the project use it, and whether it
/// may be taken off. `brought`: this computer knows it from outside the controller, see [`brought`].
pub fn file_row(filename: &str, raw: &Value, used: usize, brought: bool) -> Value {
    let t = |k: &str| raw[k].as_str().unwrap_or("").trim().to_string();
    let own = control4_own(filename, raw) && !brought;
    let why = if used > 0 {
        format!("{used} {} of this project {} it. Remove {} first.", if used == 1 { "item" } else { "items" }, if used == 1 { "uses" } else { "use" }, if used == 1 { "it" } else { "them" })
    } else if own {
        "It is part of the controller's own software.".to_string()
    } else {
        String::new()
    };
    json!({
        "file": filename,
        "name": t("name"),
        "manufacturer": t("manufacturer"),
        "model": t("model"),
        "creator": t("creator"),
        "version": match &raw["version"] { Value::String(v) => v.trim().to_string(), Value::Number(n) => n.to_string(), _ => String::new() },
        "modified": t("modified"),
        "kind": if raw["isAgent"] == true { "agent" } else if raw["isProxy"] == true { "proxy" } else { "driver" },
        "used": used,
        "control4": own,
        "can_remove": used == 0 && !own,
        "why_not": why,
    })
}

/// `controller_files`: every driver file on the controller, from the controller's own file
/// service (HTTPS, port 443, the same client certificate), each with how many items of the
/// project use it and whether it may be taken off.
pub async fn controller_files(ctx: &Ctx) -> AreaResult {
    let rest = crate::files::Files::of(ctx).await?;
    let files = ctx
        .cached("drivers:controller_files", Duration::from_secs(60), || async move {
            // The service sometimes hangs up on the first try while the controller is busy: once more, a moment later.
            match rest.list().await {
                Ok(l) => Ok(l),
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(600)).await;
                    rest.list().await
                }
            }
        })
        .await?;
    let items = ctx.items().await?;
    let mut uses: HashMap<String, usize> = HashMap::new();
    for n in items.all() {
        if let Some(f) = n.driver_file.as_deref() {
            *uses.entry(f.to_ascii_lowercase()).or_default() += 1;
        }
    }
    let lib = library::get(ctx).await.ok();
    let (here, put) = (host(ctx), library::load_settings(ctx).put);
    let mine = |f: &str, raw: &Value| { let v = match &raw["version"] { Value::String(v) => v.trim().to_string(), Value::Number(n) => n.to_string(), _ => String::new() }; !building(raw) && put.iter().any(|p| p.host == here && p.version == v && p.file.eq_ignore_ascii_case(f)) };
    let rows: Vec<Value> = files.iter().map(|f| file_row(&f.filename, &f.raw, uses.get(&f.filename.to_ascii_lowercase()).copied().unwrap_or(0), brought(lib.as_deref(), &f.filename, &f.raw) || mine(&f.filename, &f.raw))).collect();
    let free = rows.iter().filter(|r| r["can_remove"] == true).count();
    Ok(json!({ "count": rows.len(), "can_remove": free, "files": rows }))
}

/// The building blocks (proxies) a driver is made of, as the files they are: a device whose own part is missing on the
/// controller is refused by it (`Unable to add device`).
pub fn parts_of(name: &str, bytes: &[u8]) -> Vec<String> {
    let Ok(d) = driverfile::load_bytes(name, bytes).and_then(|l| driverfile::parse(&l.xml)) else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for p in d["proxies"].as_array().into_iter().flatten().filter_map(|p| p["type"].as_str()).map(str::trim).filter(|p| !p.is_empty()) {
        let f = if driverfile::is_driver_name(p) { p.to_string() } else { format!("{p}.c4i") };
        if !f.contains(['/', '\\']) && !f.eq_ignore_ascii_case(name) && !out.iter().any(|o| o.eq_ignore_ascii_case(&f)) {
            out.push(f);
        }
    }
    out
}

/// What the user reads when the controller refuses a device: which one, why as far as it is known, and what to do.
/// `parts`: building blocks the controller does not have.
pub fn refused(name: &str, file: &str, parts: &[String], said: &str) -> String {
    if !parts.is_empty() {
        return format!("The controller did not add \"{name}\": its driver {file} also needs {}, and neither the controller nor this computer has {}. Add {} with Driver, Add or Update Driver or Agent, then try again.",
            parts.join(", "), if parts.len() == 1 { "it" } else { "them" }, if parts.len() == 1 { "that file" } else { "those files" });
    }
    let why = if said.contains("Unable to load driver") { "The controller cannot read its driver" } else { "The controller cannot use its driver" };
    format!("The controller did not add \"{name}\". {why}, {file}. It may be made for other hardware or another version. Look for another driver for this device under Find a Driver.")
}

/// Make sure the controller has a driver file: the controller itself, then this computer, then the online database.
/// The building blocks it is made of go along when this computer has them. Says in plain words how it went, and which
/// files were put on the controller for it.
async fn ensure(ctx: &Ctx, file: &str) -> Result<(String, Vec<String>), AreaError> {
    if in_project_file(ctx, file).await? {
        return Ok(("already on the controller".into(), Vec::new()));
    }
    let rest = crate::files::Files::of(ctx).await?;
    let on = rest.list().await?;
    let has = |f: &str| on.iter().find(|d| d.filename.eq_ignore_ascii_case(f));
    let mut put = Vec::new();
    let (name, bytes, how) = match has(file) {
        Some(d) => (d.filename.clone(), rest.get(&d.filename).await?, "already on the controller".to_string()),
        None => bytes_of(ctx, file, None, Take::Here).await?,
    };
    let lib = library::get(ctx).await?;
    for p in parts_of(&name, &bytes).iter().filter(|p| has(p).is_none()) {
        // One that this computer does not have either is told when the controller refuses the device.
        let Ok(v) = library::version_of(&lib, p, None) else { continue };
        let b = tokio::fs::read(&v.path).await?;
        rest.put(p, &b).await?;
        remember_put(ctx, p, &b, None);
        put.push(p.clone());
    }
    if has(file).is_none() {
        rest.put(&name, &bytes).await?;
        remember_put(ctx, &name, &bytes, None);
        put.push(name);
    }
    ctx.invalidate("drivers:controller_files");
    Ok((how, put))
}

/// The controller refused a device: take away what it left half made, and the files that were put there only for it, so
/// that everything is as before. Answers what the user reads.
async fn after_refusal(ctx: &Ctx, name: &str, file: &str, before: &std::collections::HashSet<i64>, put: &[String], said: &str) -> AreaError {
    ctx.invalidate_items();
    ctx.invalidate(FULL_KEY);
    let mut left = Vec::new();
    if let (Ok(d), Ok(after)) = (ctx.director().await, ctx.items_fresh().await) {
        for n in after.all().iter().filter(|n| !before.contains(&n.id) && (n.item_type == 6 || n.item_type == 7)) {
            if d.remove_item(n.id).await.is_err() { left.push(n.name.clone()) }
        }
        ctx.invalidate_items();
    }
    let mut parts = Vec::new();
    if let Ok(rest) = crate::files::Files::of(ctx).await {
        if let Ok(on) = rest.list().await {
            let has = |f: &str| on.iter().any(|d| d.filename.eq_ignore_ascii_case(f));
            if let Some(d) = on.iter().find(|d| d.filename.eq_ignore_ascii_case(file)) {
                if let Ok(b) = rest.get(&d.filename).await { parts = parts_of(&d.filename, &b).into_iter().filter(|p| !has(p)).collect() }
            }
        }
        for f in put { let _ = rest.delete(f).await; }
        ctx.invalidate("drivers:controller_files");
    }
    let mut text = refused(name, file, &parts, said);
    if !left.is_empty() { text += &format!(" The controller left \"{}\" half made: delete it in System Design.", left.join("\", \"")) }
    AreaError::new(409, "refused", text)
}

/// Which file `install` takes when no hash names one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Take {
    /// The one of this computer; the online one only when this computer has none.
    Here,
    /// The newest of both.
    Newest,
    /// Exactly the one of the online database, also when this computer has a newer one.
    Online,
    /// The one that lies on the controller already: only its devices are behind.
    Controller,
}

/// A driver file from this computer or from the online database.
async fn bytes_of(ctx: &Ctx, file: &str, sha: Option<&str>, take: Take) -> AreaResult<(String, Vec<u8>, String)> {
    let lib = library::get(ctx).await?;
    let have = library::version_of(&lib, file, sha);
    let (path, how) = match have {
        Ok(v) if take == Take::Here || sha.is_some() => (v.path, "copied from this computer"),
        have => {
            if let (Err(e), Some(_)) = (&have, sha) { return Err(e.clone()) }
            match online::fetch(ctx, file, None).await {
                // The library may hold something newer than the database (our own drivers).
                Ok(Some(a)) => match have { Ok(v) if take != Take::Online && library::compare_versions(&v.version, &a.version).is_ge() => (v.path, "copied from this computer"), _ => (a.path, "downloaded") },
                Ok(None) => match have { Ok(v) if take != Take::Online => (v.path, "copied from this computer"), Ok(_) => return Err(AreaError::not_found(format!("{file} is not in the online database any more. Nothing was sent to the controller."))), Err(_) => return Err(AreaError::not_found(format!("{file} is not on the controller, not on this computer, and not in the online database."))) },
                Err(e) => return Err(e),
            }
        }
    };
    let bytes = tokio::fs::read(&path).await?;
    let name = std::path::Path::new(&path).file_name().unwrap_or_default().to_string_lossy().to_string();
    Ok((name, bytes, how.into()))
}

fn on_controller(have: &str, here: Option<&str>) -> String {
    match (have, here) {
        ("", _) => "The controller has this driver.".into(),
        (h, Some(v)) if library::compare_versions(v, h).is_gt() => format!("The controller has version {h}, and the new device gets that one. This computer has version {v}: add it, then choose Update Driver."),
        (h, _) => format!("The controller has this driver, version {h}."),
    }
}
/// `add_plan`: where the driver file of a new device would come from, and which version it gets. Changes nothing.
pub async fn add_plan(ctx: &Ctx, file: &str) -> AreaResult {
    // What the controller has is what the new device gets, also when this computer has a newer one: say so before it is added.
    let used = in_project_file(ctx, file).await?;
    let there = match used {
        true => versions_run(ctx, file).await?.into_iter().last(),
        false => controller_files(ctx).await.ok().and_then(|v| v["files"].as_array()?.iter().find(|f| f["file"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(file)))?["version"].as_str().map(str::to_string)),
    };
    if used || there.is_some() {
        let have = there.unwrap_or_default();
        let here = library::version_of(&*library::get(ctx).await?, file, None).ok().map(|v| v.version);
        return Ok(json!({ "file": file, "from": "controller", "version": have, "text": on_controller(&have, here.as_deref()) }));
    }
    if let Ok(v) = library::version_of(&*library::get(ctx).await?, file, None) {
        return Ok(json!({ "file": file, "from": "library", "version": v.version, "text": format!("Version {} goes from this computer to the controller if it is not there yet.", v.version) }));
    }
    Ok(match online::lookup(ctx, file, None).await {
        Ok(r) => match r.as_ref() {
            Some(r) => json!({ "file": file, "from": "online", "version": r["version"], "text": format!("Version {} is downloaded first if the controller does not have it.", r["version"].as_str().unwrap_or("?")) }),
            None => json!({ "file": file, "from": "unknown", "text": "It is not on this computer and not online. It works only if the controller has it." }),
        },
        Err(e) => json!({ "file": file, "from": "unknown", "text": e.message }),
    })
}

/// `install`: put a driver file on the controller (a `PUT` to its file service, then read
/// back byte for byte). With `replace` it overwrites the controller's copy; that copy is
/// first kept in the library, so there is a way back. It ends when the devices of the project
/// run that version: also when the file was there already and only the devices are behind.
pub async fn install(ctx: &Ctx, file: &str, sha: Option<&str>, replace: bool, take: Take) -> AreaResult {
    if !driverfile::is_driver_name(file) || file.contains(['/', '\\']) {
        return Err(AreaError::bad_request("Give the driver's file name, ending in .c4i or .c4z."));
    }
    let rest = crate::files::Files::of(ctx).await?;
    let on = rest.list().await?;
    let there = on.iter().find(|d| d.filename.eq_ignore_ascii_case(file)).map(|d| d.filename.clone());
    if there.is_some() && !replace {
        return Ok(json!({ "file": file, "result": "already on the controller", "changed": false }));
    }
    let old = match &there {
        Some(t) => Some(rest.get(t).await?),
        None => None,
    };
    let from_there = matches!(take, Take::Controller);
    let (name, bytes, how) = match (take, &there, &old) {
        (Take::Controller, Some(t), Some(b)) => (t.clone(), b.clone(), "the file the controller had already".to_string()),
        (Take::Controller, ..) => return Err(AreaError::not_found(format!("{file} is not on the controller."))),
        _ => bytes_of(ctx, file, sha, take).await?,
    };
    let l = driverfile::load_bytes(&name, &bytes).map_err(AreaError::bad_request)?;
    let version = driverfile::parse(&l.xml).map_err(AreaError::bad_request)?["version"].as_str().unwrap_or("").to_string();
    // The controller keeps the name it knows, also when ours has other capitals.
    let to = there.clone().unwrap_or_else(|| name.clone());
    let used = in_project_file(ctx, file).await?;
    if old.as_ref() == Some(&bytes) {
        // The same file, but a device runs what it loaded, not what lies there: those that are behind are told.
        let was = if used { versions_run(ctx, file).await? } else { Vec::new() };
        let Some(before) = was.iter().find(|v| library::compare_versions(v, &version).is_ne()).cloned() else {
            return Ok(json!({ "file": file, "result": "the controller already has exactly this file", "changed": false }));
        };
        // Taking this back and doing it again needs the file itself: it is not on the controller in between.
        if from_there { library::add_bytes(ctx, &to, bytes.clone(), "controller").await?; }
        let left = tell_devices(ctx, &to, &version).await?;
        // The file they ran is not on the controller any more. This computer may have that version.
        let back = library::find(&*library::get(ctx).await?, file).and_then(|e| e.versions.iter().find(|v| library::compare_versions(&v.version, &before).is_eq() && v.sha.is_some()).and_then(|v| v.sha.clone()));
        let kept = back.as_deref().map(library::short);
        let said = match kept {
            Some(_) => "the file was on the controller already, now its devices run it".to_string(),
            None => format!("the file was on the controller already, now its devices run it. This cannot be undone: version {before} is not on this computer"),
        };
        return Ok(json!({ "file": file, "result": said, "changed": true, "added": false, "version": version, "sha": library::short(&library::sha256_hex(&bytes)),
            "kept_version": before, "kept_sha": kept, "devices_version": left.first().unwrap_or(&version), "running": left.is_empty(), "note": behind(&left),
            "undo": way_back(file, kept, false), "no_undo": format!("version {before} is not on this computer") }));
    }
    let kept = match (&there, &old) {
        (Some(t), Some(b)) => Some(library::add_bytes(ctx, t, b.clone(), "controller").await?),
        _ => None,
    };
    rest.put(&to, &bytes).await?;
    remember_put(ctx, &to, &bytes, old.as_deref());
    ctx.invalidate("drivers:controller_files");
    ctx.invalidate(FULL_KEY);
    // A new file alone changes nothing for the devices that use the old one: they are told, and then asked.
    let left = if used { tell_devices(ctx, &to, &version).await? } else { Vec::new() };
    // A file the controller did not have can be taken off again, as long as `uninstall` lets it go.
    let mut added = false;
    if there.is_none() && !used {
        if let Some(d) = rest.list().await?.iter().find(|d| d.filename.eq_ignore_ascii_case(&name)) {
            added = may_go(&*library::get(ctx).await?, &d.filename, &d.raw, &library::sha256_hex(&bytes)) || !building(&d.raw);
        }
    }
    let devices = if used { json!(left.first().unwrap_or(&version)) } else { Value::Null };
    Ok(json!({ "file": file, "result": how, "changed": true, "added": added, "version": version, "sha": library::short(&library::sha256_hex(&bytes)), "kept_version": kept.as_ref().map(|k| &k.version), "kept_sha": kept.as_ref().map(|k| library::short(&k.sha)),
        "devices_version": devices, "running": left.is_empty(), "note": behind(&left),
        "undo": way_back(file, kept.as_ref().map(|k| library::short(&k.sha)), added), "no_undo": "the program cannot take this file off the controller again" }))
}
/// How a file that was put on the controller goes off it again: the one that was there before, or none.
fn way_back(file: &str, kept: Option<&str>, added: bool) -> Value {
    match kept {
        _ if added => json!([{ "op": "uninstall", "args": { "file": file, "confirm": true } }]),
        Some(sha) => json!([{ "op": "install", "args": { "file": file, "sha": sha, "replace": true, "confirm": true } }]),
        None => json!([]),
    }
}

/// What is said when devices did not take the new file.
fn behind(left: &[String]) -> Value {
    if left.is_empty() { return Value::Null }
    json!(format!("The new file is on the controller, but its devices still run version {}. Choose Update Driver again. If that does not help, they take the new one when the controller starts again.", left.join(" and ")))
}

/// The versions the devices and agents of the project run of one driver file, each once: what they report, not what lies
/// on the controller's disk.
async fn versions_run(ctx: &Ctx, file: &str) -> AreaResult<Vec<String>> {
    let full = full_items(ctx).await?;
    let (_, items) = walk(&full.0.root);
    Ok(versions_of(items.iter().filter(|i| i.file.eq_ignore_ascii_case(file))))
}
/// Each version once, the oldest first. An item that reports none says nothing here.
fn versions_of<'a, 'b: 'a>(items: impl Iterator<Item = &'a DriverItem<'b>>) -> Vec<String> {
    let mut v: Vec<String> = items.map(|i| dd_text(i, "version").to_string()).filter(|v| !v.is_empty()).collect();
    v.sort_by(|a, b| library::compare_versions(a, b));
    v.dedup();
    v
}

/// Have every device of the project that uses this file run the version that is on the controller now, and read back
/// that they do. Answers the versions that are left behind: none is what it should be.
async fn tell_devices(ctx: &Ctx, file: &str, version: &str) -> AreaResult<Vec<String>> {
    ctx.call("UpdateProjectC4i", &[Param::string("name", file)]).await?;
    let mut left = Vec::new();
    for n in 0..8 {
        // They did not take it: ask the way Composer's Manage Drivers does.
        if n == 3 { ctx.director().await?.send_to_device_no_reply(DRIVER_UPDATE, "UPDATE_DRIVERS", &update_params(file))? }
        tokio::time::sleep(Duration::from_secs(2)).await;
        ctx.invalidate(FULL_KEY);
        left = versions_run(ctx, file).await?;
        left.retain(|v| library::compare_versions(v, version).is_ne());
        if left.is_empty() { break }
    }
    Ok(left)
}

/// Read the drivers of the project and of the controller again the next time.
pub(crate) fn forget(ctx: &Ctx) { ctx.invalidate(FULL_KEY); ctx.invalidate("drivers:controller_files"); }

/// The agent Driver Update.
const DRIVER_UPDATE: i64 = 100124;
/// What its command UPDATE_DRIVERS takes, as captured from Composer (FACTS-CAPTURED.md, C5). Proven on a sealed 3.4.2, to a
/// newer and to an older version.
fn update_params(file: &str) -> String {
    use c4_ctx::c4_core::payload::cmd_param;
    let list = format!("<driver_files><driver><driver_name>{}</driver_name><director_restart>false</director_restart></driver></driver_files>", c4_ctx::c4_core::xml::esc(file));
    cmd_param("driver_files", &list, "STRING") + &cmd_param("restart_director", "False", "STRING")
}

fn host(ctx: &Ctx) -> String { ctx.status().get("host").and_then(|h| h.as_str()).unwrap_or("").to_string() }
/// Remember a file that the controller did not have, or that took the place of one we had put there: it did not come
/// with the controller's software, whoever wrote it.
fn remember_put(ctx: &Ctx, file: &str, bytes: &[u8], old: Option<&[u8]>) {
    let mut s = library::load_settings(ctx);
    let (h, sha) = (host(ctx), library::sha256_hex(bytes));
    let ours = |s: &library::Settings, sha: &str| s.put.iter().any(|p| p.host == h && p.file.eq_ignore_ascii_case(file) && p.sha == sha);
    if h.is_empty() || ours(&s, &sha) || old.is_some_and(|o| !ours(&s, &library::sha256_hex(o))) { return }
    let version = driverfile::load_bytes(file, bytes).ok().and_then(|l| driverfile::parse(&l.xml).ok()).and_then(|d| d["version"].as_str().map(str::to_string)).unwrap_or_default();
    s.put.push(library::Put { host: h, file: file.into(), version, sha });
    let over = s.put.len().saturating_sub(500);
    s.put.drain(..over);
    if let Err(e) = library::save_settings(ctx, &s) { tracing::warn!("the list of files put on controllers was not saved: {}", e.message) }
}
/// This program put exactly this file on this controller, which did not have it.
fn was_put(ctx: &Ctx, file: &str, sha: &str) -> bool { let h = host(ctx); library::load_settings(ctx).put.iter().any(|p| p.host == h && p.file.eq_ignore_ascii_case(file) && p.sha == sha) }
fn building(raw: &Value) -> bool { raw["isProxy"] == true || raw["isAgent"] == true }

/// Whether a file that no device uses may be taken off the controller. One written by Control4 may only go when exactly
/// this file is one that this computer got from outside the controller (downloaded, or made here): compared byte for
/// byte, not by its version number.
pub fn may_go(lib: &library::Library, name: &str, raw: &Value, sha: &str) -> bool {
    !control4_own(name, raw)
        || raw["isProxy"] != true && raw["isAgent"] != true
            && library::find(lib, name).map_or(false, |e| e.versions.iter().any(|v| v.sha.as_deref() == Some(sha) && outside(&v.source)))
}

/// `uninstall`: take a driver file off the controller. The controller would do it even while a device uses the file, so
/// that is asked here. A copy is kept in the library first.
pub async fn uninstall(ctx: &Ctx, file: &str) -> AreaResult {
    if in_project_file(ctx, file).await? {
        return Err(AreaError::conflict(format!("A device in this project uses {file}. Remove the device first.")));
    }
    let rest = crate::files::Files::of(ctx).await?;
    let on = rest.list().await?;
    let Some(there) = on.iter().find(|d| d.filename.eq_ignore_ascii_case(file)) else {
        return Err(AreaError::not_found(format!("{file} is not on the controller.")));
    };
    let name = there.filename.clone();
    let bytes = rest.get(&name).await?;
    let sha = library::sha256_hex(&bytes);
    if !may_go(&*library::get(ctx).await?, &name, &there.raw, &sha) && (building(&there.raw) || !was_put(ctx, &name, &sha)) {
        return Err(AreaError::conflict(format!("{name} is part of the controller's own software. It stays on the controller.")));
    }
    let kept = library::add_bytes(ctx, &name, bytes, "controller").await?;
    rest.delete(&name).await?;
    ctx.invalidate("drivers:controller_files");
    for _ in 0..10 {
        if !rest.list().await?.iter().any(|d| d.filename == name) {
            // The copy that was kept goes back with exactly this.
            return Ok(json!({ "file": name, "removed": true, "kept_version": kept.version, "kept_sha": library::short(&kept.sha),
                "undo": [{ "op": "install", "args": { "file": name, "sha": library::short(&kept.sha) } }] }));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(AreaError::not_confirmed(format!("The controller still lists {name}.")))
}

/// `save_from_controller`: copy driver files of the controller into the library. Without
/// `files`: every one. Stops before the time runs out and says what is `left`.
pub async fn save_from_controller(ctx: &Ctx, files: Vec<String>) -> AreaResult {
    let rest = crate::files::Files::of(ctx).await?;
    let mut todo = if files.is_empty() { rest.list().await?.into_iter().map(|d| d.filename).collect() } else { files };
    todo.reverse();
    let (total, start) = (todo.len(), std::time::Instant::now());
    let (mut saved, mut failed) = (Vec::new(), Vec::new());
    while start.elapsed() < Duration::from_secs(75) {
        let Some(f) = todo.pop() else { break };
        let r = match rest.get(&f).await { Ok(b) => library::add_bytes(ctx, &f, b, "controller").await, Err(e) => Err(e) };
        match r {
            Ok(a) => saved.push(json!({ "file": a.file, "version": a.version, "already": a.already })),
            Err(e) => {
                failed.push(json!({ "file": f, "error": e.message }));
                // The service is not there at all: do not ask a hundred times.
                if saved.is_empty() && failed.len() >= 3 { return Err(e) }
            }
        }
        ctx.emit(crate::KEY, "progress", json!({ "done": total - todo.len(), "total": total }));
    }
    todo.reverse();
    Ok(json!({ "saved": saved, "failed": failed, "left": todo }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: &str = r#"<c4soap name="GetItems" result="1"><systemitems>
<item><id>1</id><name>Project</name><type>1</type><subitems>
 <item><id>2</id><name>Home</name><type>2</type><subitems>
  <item><id>3</id><name>House</name><type>3</type><subitems>
   <item><id>4</id><name>Main</name><type>4</type><subitems>
    <item><id>5</id><name>Living Room</name><type>8</type><subitems>
     <item><id>40</id><name>Lamp</name><type>6</type>
      <itemdata><config_data_file>sample_light.c4z</config_data_file></itemdata>
      <state>&lt;lua_gen_persisting&gt;&lt;properties&gt;&lt;property&gt;&lt;name&gt;Log Level&lt;/name&gt;&lt;value&gt;On&lt;/value&gt;&lt;/property&gt;&lt;property&gt;&lt;name&gt;Secret&lt;/name&gt;&lt;value&gt;xYz&lt;/value&gt;&lt;/property&gt;&lt;/properties&gt;&lt;/lua_gen_persisting&gt;</state>
      <devicedata><name>Sample Light</name><version>12</version><manufacturer>Acme</manufacturer>
       <proxies><proxy>light_v2</proxy></proxies>
       <config><properties>
        <property><name>Log Level</name><type>LIST</type><default>Off</default><items><item>Off</item><item>On</item></items></property>
        <property><name>Secret</name><type>STRING</type><password>true</password></property>
       </properties><actions><action><name>Test</name><command>TEST</command></action></actions></config>
      </devicedata>
      <subitems><item><id>41</id><name>Lamp</name><type>7</type>
       <itemdata><config_data_file>light_v2.c4i</config_data_file></itemdata>
       <devicedata><name>Light (v2)</name><version>8</version><proxy>light_v2</proxy></devicedata></item></subitems>
     </item>
    </subitems></item>
   </subitems></item>
  </subitems></item>
 </subitems></item>
 <item><id>100</id><name>Scheduler</name><type>9</type></item>
</subitems></item></systemitems></c4soap>"#;

    #[test]
    fn an_address_goes_to_the_one_connection_it_can_only_be_for() {
        let p = |point: i64, has: &str| (40, point, String::new(), has.to_string());
        assert_eq!(point_for(&[p(6001, "")]), Ok((40, 6001)));
        assert_eq!(point_for(&[p(6001, "192.0.2.4")]), Ok((40, 6001)), "the only one, also when it has another address now");
        assert_eq!(point_for(&[p(6001, "192.0.2.4"), p(6002, "")]), Ok((40, 6002)));
        assert_eq!(point_for(&[]), Err(NO_POINT));
        assert!(point_for(&[p(6001, ""), p(6002, "")]).unwrap_err().contains("more than one"));
        assert_eq!(theirs(&json!({ "undo": [{ "op": "network_clear", "args": { "device": 40, "binding": 6001 } }] })), [json!({ "area": "connections", "op": "network_clear", "args": { "device": 40, "binding": 6001 } })]);
    }
    #[test]
    fn walks_rooms_and_driver_items() {
        let root = Element::parse(ITEMS).unwrap();
        let (rooms, items) = walk(&root);
        assert_eq!(rooms, vec![(5, "Living Room".to_string(), "Home > House > Main".to_string())]);
        assert_eq!(items.iter().map(|i| i.id).collect::<Vec<_>>(), vec![40, 41]);
        assert_eq!(items[1].room.1, "Living Room");
        assert_eq!(items[1].parent, 40);
        let v = in_project_from(&root, None);
        assert_eq!(v["driver_count"], 2);
        assert_eq!(v["drivers"][1]["file"], "sample_light.c4z");
        assert_eq!(v["drivers"][1]["controller_version"], "12");
        assert_eq!(v["drivers"][1]["status"], "not_local");
        // Two rooms may have one name: the number says which one it is.
        assert_eq!((&v["drivers"][1]["used_by"][0]["room"], &v["drivers"][1]["used_by"][0]["room_id"]), (&json!("Living Room"), &json!(5)));
        // System Design has one row for a device and its first proxy, with the number of the proxy.
        assert_eq!((&v["drivers"][1]["used_by"][0]["id"], &v["drivers"][1]["used_by"][0]["shown"]), (&json!(40), &json!(41)));
    }

    #[test]
    fn device_view_has_values_and_hides_passwords() {
        let root = Element::parse(ITEMS).unwrap();
        let v = device_from(&root, 40).unwrap();
        assert_eq!(v["room"], "Living Room");
        assert_eq!(v["driver"]["properties"][0]["value"], "On");
        assert_eq!(v["driver"]["properties"][1]["value"], Value::Null);
        assert_eq!(v["driver"]["properties"][1]["hidden"], true);
        assert_eq!(v["related"][0]["id"], 41);
        assert!(device_from(&root, 100).is_err());
        assert!(!v.to_string().contains("xYz"));
    }

    #[test]
    fn an_update_is_asked_for_as_composer_does() {
        assert_eq!(c4_ctx::c4_core::payload::simple_command("UPDATE_DRIVERS", &update_params("example.c4z")),
            "<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>UPDATE_DRIVERS</command><params>\
             <param><name>driver_files</name><value type=\"STRING\"><static>&lt;driver_files&gt;&lt;driver&gt;&lt;driver_name&gt;example.c4z&lt;/driver_name&gt;&lt;director_restart&gt;false&lt;/director_restart&gt;&lt;/driver&gt;&lt;/driver_files&gt;</static></value></param>\
             <param><name>restart_director</name><value type=\"STRING\"><static>False</static></value></param></params></devicecommand>");
    }
    #[test]
    fn trouble_listening_says_what_to_do() {
        let t = listen_trouble("network error: Address already in use (os error 98)");
        assert!(t.starts_with("Another program on this computer is listening") && !t.contains("os error") && t.ends_with("listed all the same."));
        assert!(listen_trouble("network error: Permission denied (os error 13)").contains("firewall"));
        assert!(listen_trouble("something else").contains("Check that it is connected"));
    }

    #[test]
    fn control4s_own_files_and_used_ones_stay() {
        let ours = json!({ "creator": "Example Maker", "manufacturer": "Example Maker", "name": "Garden Fan", "version": 3, "isProxy": false, "isAgent": false });
        let r = file_row("garden_fan.c4z", &ours, 0, false);
        assert_eq!((r["can_remove"].as_bool(), r["why_not"].as_str(), r["version"].as_str(), r["kind"].as_str()), (Some(true), Some(""), Some("3"), Some("driver")));
        let r = file_row("garden_fan.c4z", &ours, 2, false);
        assert_eq!((r["can_remove"].as_bool(), r["why_not"].as_str()), (Some(false), Some("2 items of this project use it. Remove them first.")));
        // Written by Control4 for another maker: it came with the controller.
        let theirs = json!({ "creator": "Control4", "manufacturer": "Altinex", "name": "Switcher", "version": "10", "isProxy": false, "isAgent": false });
        let r = file_row("avswitch.c4i", &theirs, 0, false);
        assert_eq!((r["can_remove"].as_bool(), r["control4"].as_bool(), r["why_not"].as_str()), (Some(false), Some(true), Some("It is part of the controller's own software.")));
        // The same driver, downloaded by this computer: it did not come with the controller, so it may go. Not while a device uses it.
        let r = file_row("avswitch.c4i", &theirs, 0, true);
        assert_eq!((r["can_remove"].as_bool(), r["control4"].as_bool(), r["why_not"].as_str()), (Some(true), Some(false), Some("")));
        assert_eq!(file_row("avswitch.c4i", &theirs, 1, true)["can_remove"], false);
        // A proxy is never counted as brought, and without a library nothing is.
        assert!(!brought(None, "avswitch.c4i", &theirs) && !brought(None, "light.c4i", &json!({ "isProxy": true, "version": 1 })));
        assert!(outside("online") && outside("ours"));
        // A file added by hand, or a whole backup brought back: it may well be a copy of the controller's own.
        assert!(!outside("import") && !outside("controller") && !outside(""));
        let lib = library::Library::default();
        assert!(may_go(&lib, "garden_fan.c4z", &ours, "aa") && !may_go(&lib, "avswitch.c4i", &theirs, "aa") && !may_go(&lib, "a.c4i", &json!({ "creator": "Somebody", "isProxy": true }), "aa"));
        // A proxy and an agent stay whoever wrote them.
        assert!(control4_own("a.c4i", &json!({ "creator": "Somebody", "isProxy": true })) && control4_own("a.c4i", &json!({ "creator": "", "isAgent": true })));
        // Written together with another maker, or named the way Control4 names its own.
        assert!(control4_own("tv_x.c4i", &json!({ "creator": "Control4, Other Maker" })) && control4_own("Control4_door.c4i", &json!({ "creator": "Example Maker" })) && control4_own("c4_amp.c4i", &json!({})));
        assert!(!control4_own("garden_fan.c4z", &json!({ "creator": "Not Control4", "isProxy": false })));
        assert_eq!(file_row("x.c4i", &json!({ "isAgent": true }), 1, false)["kind"], "agent");
    }

    #[test]
    fn a_refused_device_is_told_by_name_with_what_to_do() {
        let xml = b"<devicedata><name>Porch Camera</name><version>1</version><control>lua_gen</control><proxies><proxy proxybindingid=\"5001\" name=\"A\">camera</proxy><proxy proxybindingid=\"5002\" name=\"B\">camera</proxy><proxy proxybindingid=\"5003\" name=\"C\">light_v2</proxy></proxies></devicedata>";
        assert_eq!(parts_of("porch_camera.c4i", xml), ["camera.c4i", "light_v2.c4i"]);
        // An old driver that is its own building block needs no other file.
        assert!(parts_of("pad_x.c4i", b"<devicedata><name>Pad</name><proxy>pad_x</proxy></devicedata>").is_empty());
        let t = refused("Porch", "porch_camera.c4i", &["camera.c4i".into()], "Unable to add device.");
        assert!(t.contains("\"Porch\"") && t.contains("also needs camera.c4i") && t.contains("Add that file"), "{t}");
        let t = refused("Pad", "pad_x.c4i", &[], "Unable to add device.");
        assert!(t.contains("\"Pad\"") && t.contains("pad_x.c4i") && t.contains("Find a Driver") && !t.contains("Director"), "{t}");
    }

    #[test]
    fn a_discovered_device_gets_its_unique_id() {
        let reply = Element::parse(r#"<c4soap name="GetNetworkBindingsByDevice" result="1"><networkbindings>
<networkbinding><deviceid>210</deviceid><networkbindingid>6001</networkbindingid><addresstype>0</addresstype><addr></addr><uuid></uuid><ssdptype>example:fan</ssdptype><status>unknown</status></networkbinding>
<networkbinding><networkbindingid>6002</networkbindingid><addr>192.0.2.9</addr><uuid></uuid><ssdptype>example:remote</ssdptype></networkbinding>
</networkbindings></c4soap>"#).unwrap();
        let points = net_points(&reply, 77);
        assert_eq!(points, vec![(210, 6001, "example:fan".to_string(), String::new()), (77, 6002, "example:remote".to_string(), "192.0.2.9".to_string())]);
        // One connection point: the announced id as it is.
        assert_eq!(ids_for(&points[..1], "example:fan-porch-01", "example:fan"), vec![(210, 6001, "example:fan-porch-01".to_string())]);
        // Several: each its own type in front of the rest.
        assert_eq!(ids_for(&points, "example:fan-porch-01", "example:fan"), vec![(210, 6001, "example:fan-porch-01".to_string()), (77, 6002, "example:remote-porch-01".to_string())]);
        // An id that does not begin with its type is given as it is.
        assert_eq!(ids_for(&points, "porch-01", "example:fan")[1].2, "porch-01");
    }

    /// Runs only when `C4_ITEMS_FIXTURE` points at a saved `GetItems` reply (kept outside
    /// the repo): every device of a real project must give a driver view.
    #[test]
    fn real_item_list_if_given() {
        let Ok(path) = std::env::var("C4_ITEMS_FIXTURE") else { return };
        let raw = std::fs::read_to_string(path).unwrap();
        let root = Element::parse(raw.trim_end_matches('\0')).unwrap();
        let (rooms, items) = walk(&root);
        assert!(!rooms.is_empty() && !items.is_empty());
        let mut with_values = 0;
        for it in &items {
            let v = device_from(&root, it.id).unwrap();
            assert_eq!(v["driver"]["loose"], false, "item {} did not parse", it.id);
            if v["has_property_values"] == true {
                with_values += 1;
            }
        }
        let p = in_project_from(&root, None);
        eprintln!(
            "rooms {} items {} driver files {} with property values {}",
            rooms.len(),
            items.len(),
            p["driver_count"],
            with_values
        );
        assert!(with_values > 0);
    }
    #[test]
    fn a_device_that_is_behind_counts() {
        // Two devices of one driver, one of them did not take the update.
        let item = |id: i64, v: &str| format!("<item><id>{id}</id><name>Fan {id}</name><type>6</type><itemdata><config_data_file>fan.c4z</config_data_file></itemdata><devicedata><version>{v}</version><name>Fan</name></devicedata></item>");
        let x = format!("<c4soap><systemitems>{}{}{}</systemitems></c4soap>", item(5, "10"), item(6, "9"), item(7, "10"));
        let root = Element::parse(&x).unwrap();
        let (_, items) = walk(&root);
        assert_eq!(versions_of(items.iter()), ["9", "10"]);
        assert_eq!(in_project_from(&root, None)["drivers"][0]["controller_version"], "9");
        assert_eq!(behind(&[]), Value::Null);
        assert!(behind(&["9".into()]).as_str().unwrap().contains("still run version 9"));
    }
    #[test]
    fn what_a_new_device_gets_is_said() {
        assert_eq!(on_controller("3", Some("3")), "The controller has this driver, version 3.");
        assert!(on_controller("3", Some("5")).starts_with("The controller has version 3, and the new device gets that one. This computer has version 5"));
        assert_eq!(on_controller("", Some("5")), "The controller has this driver.");
    }
}
