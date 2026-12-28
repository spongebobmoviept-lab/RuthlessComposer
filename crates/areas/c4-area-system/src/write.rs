//! Everything in System Design that changes the project. Each op uses a wire shape that is
//! in the Python engine or the protocol docs, checks the reply for a fault, then reads the
//! change back before it says it worked.

use std::time::Duration;

use c4_ctx::c4_core::decode::ItemNode;
use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::rest::ControllerRest;
use c4_ctx::c4_core::{cmd_param, new_tag, room_item_data, xml::esc, Response};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};

use crate::bulk;
use crate::catalog;
use crate::detail::{self, not_found, LIGHT_FIELDS, ROOM_FIELDS};
use crate::model::{self, Defs};
use crate::replace;
use crate::KEY;

pub(crate) fn clean_name(name: &str) -> AreaResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AreaError::bad_request("A name is needed."));
    }
    if name.chars().count() > 120 {
        return Err(AreaError::bad_request("That name is too long (120 characters at most)."));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err(AreaError::bad_request("A name cannot contain line breaks or control characters."));
    }
    Ok(name.to_string())
}

pub(crate) fn changed(ctx: &Ctx, what: &str, id: i64) {
    ctx.invalidate_items();
    told(ctx, what, id);
}
/// The same when the project was read after the change already: that reading holds until the next change, ours or one that the
/// controller tells of. A big project takes a controller a second to send, and it was asked twice for every device (#41).
pub(crate) fn told(ctx: &Ctx, what: &str, id: i64) {
    ctx.invalidate("system:");
    // What all the other devices can do is the longest answer there is, and it stays the same when one comes, goes or moves.
    // Programming asks only the new one then.
    let same = matches!(what, "added" | "removed" | "moved" | "renamed" | "addressed");
    if same { ctx.invalidate_but("programming:", "programming:told") }
    others_look_again(ctx, !same);
    ctx.emit(KEY, "changed", json!({ "what": what, "id": id }));
}

/// Other areas keep for minutes what the items are and can do: commands, events, buttons,
/// presets, connection points. A device or a button that was just added has to be there at once.
pub(crate) fn others_look_again(ctx: &Ctx, programming: bool) {
    if programming { ctx.invalidate("programming:") }
    for kept in ["find:", "connections:", "agents:", "media:", "navigator:", "drivers:items", "tools:items", "mcp:"] {
        ctx.invalidate(kept);
    }
}

/// The way back of a change, as the whole program understands it (`undo` in an answer): ops to
/// run, in order.
pub(crate) fn back(op: &str, args: Value) -> Value {
    json!([{ "op": op, "args": args }])
}

/// The nearest item of `want` type at or above `start`.
fn ancestor_of_type<'a>(items: &'a Items, start: i64, want: i64) -> Option<&'a ItemNode> {
    items.path(start).into_iter().rev().find(|n| n.item_type == want)
}

fn kind_type(kind: &str) -> AreaResult<(i64, i64, &'static str)> {
    // (type of the new item, type its parent must have, plain name of that parent)
    match kind {
        "site" => Ok((t::SITE, t::PROJECT, "the project")),
        "building" => Ok((t::BUILDING, t::SITE, "a site")),
        "floor" => Ok((t::FLOOR, t::BUILDING, "a building")),
        "room" => Ok((t::ROOM, t::FLOOR, "a floor")),
        other => Err(AreaError::bad_request(format!(
            "'{other}' is not a kind of location. Use site, building, floor or room."
        ))),
    }
}

/// `add_location`: add a site, building, floor or room. `parent` is the selected item; the
/// new item goes under the nearest item of the right kind at or above it (a room added
/// while a room is selected lands on that room's floor).
///
/// Wire: `AddItem(idparent, name, type, data, idagent)` with the captured item template
/// (confirmed live by the Python engine for all four kinds).
///
/// `undo`: not for a part of something bigger that is taken back as a whole.
pub async fn add_location(ctx: &Ctx, args: &Args, undo: bool) -> AreaResult {
    let kind = args.str("kind")?;
    let (item_type, parent_type, parent_words) = kind_type(kind)?;
    let tpl = catalog::template(kind, args.opt_str("template")?)
        .ok_or_else(|| AreaError::bad_request("There is no such template."))?;
    let name = clean_name(args.opt_str("name")?.unwrap_or(tpl.name))?;
    let items = crate::items(ctx).await?;
    let selected = match args.opt_i64("parent")? {
        Some(id) => id,
        None => items.of_type(t::PROJECT).first().map(|p| p.id).unwrap_or(1),
    };
    if items.by_id(selected).is_none() {
        return Err(not_found(selected));
    }
    let parent = ancestor_of_type(&items, selected, parent_type).ok_or_else(|| {
        AreaError::bad_request(format!("A {kind} goes under {parent_words}. Select {parent_words} in the tree first."))
    })?;
    let parent_id = parent.id;
    let tag = new_tag();
    let images = format!(
        "<large_image>locations_lg\\{0}</large_image><small_image>locations_sm\\{0}</small_image>",
        tpl.image
    );
    let data = if item_type == t::ROOM {
        // The captured room template with the template's pictures first, as Composer sends it.
        room_item_data(Some(&tag)).replacen("<itemdata>", &format!("<itemdata>{images}"), 1)
    } else {
        format!("<item><itemdata>{images}<tag>{tag}</tag></itemdata></item>")
    };
    let d = crate::director(ctx).await?;
    let new_id = match answered(d.add_item(parent_id, &name, item_type, &data, 0).await)? {
        Some((reply, id)) => {
            reply.check()?;
            id
        }
        None => Some(came(ctx, &items, parent_id, item_type, &name, None).await?),
    };
    changed(ctx, "added", new_id.unwrap_or(0));
    let fresh = crate::items_fresh(ctx).await?;
    let found = new_id.and_then(|id| fresh.by_id(id)).filter(|n| n.parent == parent_id && n.item_type == item_type);
    match found {
        Some(n) => Ok(json!({
            "id": n.id, "name": n.name, "kind": kind, "parent": parent_id, "undo_title": format!("Add the {kind} \"{}\"", n.name),
            "undo": if undo { Box::pin(bulk::made(ctx, &items, &fresh, &[n.id])).await } else { json!([]) },
        })),
        None => Err(AreaError::not_confirmed(format!(
            "The controller accepted the new {kind} but it is not in the project. Nothing was added."
        ))),
    }
}

/// A busy controller can do a thing and answer too late (seen on the lab: a room that was "not
/// answered in time" was there). `None` is no answer in time: look before saying that it failed.
pub(crate) fn answered<T>(r: Result<T, c4_core::Error>) -> AreaResult<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(c4_core::Error::Timeout { .. }) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
/// The project, once the controller answers again.
pub(crate) async fn once_it_answers(ctx: &Ctx) -> AreaResult<std::sync::Arc<Items>> {
    for _ in 0..3 {
        if let Ok(i) = crate::items_fresh(ctx).await {
            return Ok(i);
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    crate::items_fresh(ctx).await
}
/// What was to be added, when there was no answer in time: a number that is new, in the right place,
/// with the right name or, for a device (its parts can be named after the driver), the right file.
async fn came(ctx: &Ctx, before: &Items, parent: i64, item_type: i64, name: &str, file: Option<&str>) -> AreaResult<i64> {
    for turn in 0..4 {
        if turn > 0 {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        let now = once_it_answers(ctx).await?;
        let right = |n: &ItemNode| match file {
            Some(f) => model::driver_file(&now, n).is_some_and(|have| have.eq_ignore_ascii_case(f)),
            None => n.name == name,
        };
        let new = now.all().into_iter().filter(|n| n.parent == parent && n.item_type == item_type && before.by_id(n.id).is_none() && right(n));
        if let Some(id) = new.map(|n| n.id).max() {
            return Ok(id);
        }
    }
    Err(AreaError::new(504, "timeout", format!("The controller did not answer in time and \"{name}\" is not in the project. It may be busy: look again in a minute before you repeat it.")))
}

/// A controller that cannot finish a device says "Unable to add device" and leaves the half-made one
/// in the project (seen on OS 4.3.0, when a part that the driver needs is not on it). It goes away
/// again here. True when there was one.
async fn half_made(ctx: &Ctx, before: &Items, room: i64, name: &str, file: &str) -> AreaResult<bool> {
    let now = crate::items_fresh(ctx).await?;
    let ours = |n: &&ItemNode| n.parent == room && n.name == name && before.by_id(n.id).is_none() && model::driver_file(&now, n).is_some_and(|f| f.eq_ignore_ascii_case(file));
    let half: Vec<i64> = now.all().into_iter().filter(ours).map(|n| n.id).collect();
    for id in &half {
        crate::director(ctx).await?.remove_item(*id).await?.check()?;
    }
    if !half.is_empty() {
        changed(ctx, "removed", half[0]);
    }
    Ok(!half.is_empty())
}

/// With the certificate and the way of the session that is open.
pub(crate) async fn rest_for(ctx: &Ctx) -> Option<ControllerRest> {
    ctx.rest().await.ok()
}

/// Copy a driver file to the controller. The web service has the last word on nothing here: its
/// `info` says 404 for some seconds after an upload (3.4.2), and for good when `driver.xml` begins
/// with an XML declaration (4.3.0), although the driver is there and works. What counts is that the
/// file reads back the same and that the Director knows the driver.
async fn put_file(ctx: &Ctx, rest: &ControllerRest, file: &str, bytes: &[u8]) -> AreaResult<()> {
    if let Err(e) = rest.put_driver(file, bytes).await {
        if !e.to_string().contains("HTTP 404") {
            return Err(e.into());
        }
    }
    let d = crate::director(ctx).await?;
    for _ in 0..20 {
        let there = rest.get_driver(file).await.is_ok_and(|b| b == bytes);
        if there && d.get_project_c4i(Some(file)).await?.check()?.root.iter("devicedata").next().is_some() {
            ctx.invalidate(catalog::ON_CONTROLLER);
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(AreaError::not_confirmed(format!("{file} was sent, and the controller still does not know it.")))
}

/// What a driver needs and the controller does not have: its own file and one for each of its
/// parts (`camera` is `camera.c4i`). The library on this computer brings what it has when `install`
/// is true. Returns what was copied and what is still missing.
async fn bring(ctx: &Ctx, file: &str, install: bool) -> AreaResult<(Vec<String>, Vec<String>)> {
    let d = crate::director(ctx).await?;
    let on_it = |f: String| {
        let d = d.clone();
        async move { Ok::<_, AreaError>(d.get_project_c4i(Some(&f)).await?.check()?.root.iter("devicedata").next().cloned()) }
    };
    let lib = Box::pin(catalog::library(ctx)).await?;
    let ours = |f: &str| lib.iter().find(|l| l.driver.file.eq_ignore_ascii_case(f));
    let mut absent = Vec::new();
    let parts = match on_it(file.to_string()).await? {
        Some(dd) => catalog::parts(&dd),
        None => {
            absent.push(file.to_string());
            ours(file).map(|l| l.driver.proxies.clone()).unwrap_or_default()
        }
    };
    // A driver that is its own part names itself.
    for part in parts.iter().filter(|p| !p.eq_ignore_ascii_case(model::stem(file))) {
        let f = format!("{part}.c4i");
        if !absent.contains(&f) && on_it(f.clone()).await?.is_none() {
            absent.push(f);
        }
    }
    let (have, missing): (Vec<String>, Vec<String>) = absent.into_iter().partition(|f| install && ours(f).is_some());
    if have.is_empty() || !missing.is_empty() {
        return Ok((Vec::new(), missing.into_iter().chain(have).collect()));
    }
    let rest = rest_for(ctx).await.ok_or_else(|| AreaError::conflict("The driver file is not on the controller, and there is no certificate to install it with."))?;
    // Its own file comes last: a driver without its parts is of no use there.
    for f in have.iter().rev() {
        let bytes = Box::pin(catalog::library_bytes(ctx, f)).await?.ok_or_else(|| AreaError::not_found(format!("{f} is no longer in the library on this computer.")))?;
        Box::pin(put_file(ctx, &rest, f, &bytes)).await.map_err(|e| {
            let why = match e.code.as_str() {
                "director_unreachable" | "timeout" => "failed: the part of the controller that takes driver files does not answer. After a restart it needs a minute or two; try again then.".to_string(),
                _ => format!("failed: {}", e.message),
            };
            AreaError::new(502, "install_failed", format!("The controller does not have {f}, and copying it there from the library on this computer {why}")).with_detail(json!({ "answer": e.message }))
        })?;
    }
    Ok((have, missing))
}

/// `add_device`: add a device from a driver file to a room. `parent` is the selected item;
/// the device goes into the room at or above it.
///
/// Wire: `AddDevice(idparent, name, c4i_name | c4z_name)`, confirmed live by the Python
/// engine. When the controller does not have the file, or that of a part it needs, and the local
/// library does, it is installed first through the controller's own HTTPS service
/// (`install: false` turns that off).
pub async fn add_device(ctx: &Ctx, args: &Args, undo: bool) -> AreaResult {
    let file = args.str("driver")?.trim().to_string();
    let lower = file.to_ascii_lowercase();
    if !(lower.ends_with(".c4i") || lower.ends_with(".c4z")) || file.contains('/') || file.contains('\\') {
        return Err(AreaError::bad_request("A driver is named by its file: something.c4z or something.c4i."));
    }
    let install = args.bool_or("install", true)?;
    let items = crate::items(ctx).await?;
    let selected = args.i64("parent")?;
    if items.by_id(selected).is_none() {
        return Err(not_found(selected));
    }
    let room = ancestor_of_type(&items, selected, t::ROOM)
        .ok_or_else(|| AreaError::bad_request("A device goes into a room. Select a room (or a device in it) in the tree first."))?;
    let room_id = room.id;
    let known = Box::pin(catalog::all_drivers(ctx, &[])).await.unwrap_or_default();
    let known_driver = known.iter().find(|d| d.file.eq_ignore_ascii_case(&file));
    let asked = args.opt_str("name")?.map(str::trim).filter(|n| !n.is_empty());
    let name = match asked {
        Some(n) => clean_name(n)?,
        None => clean_name(known_driver.map(|d| d.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(model::stem(&file)))?,
    };
    let d = crate::director(ctx).await?;
    let mut installed: Vec<String> = Vec::new();
    // Without an answer in time the device may be there all the same; it is not sent a second time.
    let (mut reply, mut new_id) = match answered(d.add_device(room_id, &name, &file).await)? {
        Some((r, id)) => (Some(r), id),
        None => (None, Some(came(ctx, &items, room_id, t::DRIVER, &name, Some(&file)).await?)),
    };
    let fault = |r: &Option<Response>| r.as_ref().and_then(|r| r.fault().map(str::to_string));
    let mut fresh = None;
    let mut ok = fault(&reply).is_none() && new_id.is_some();
    if let (true, Some(id), Some(name)) = (ok, new_id, asked.map(|_| &name)) {
        name_part(&d, id, name).await;
    }
    if ok {
        ctx.invalidate_items();
        let f = crate::items_fresh(ctx).await?;
        ok = new_id.and_then(|id| f.by_id(id)).is_some();
        fresh = Some(f);
    }
    if !ok {
        half_made(ctx, &items, room_id, &name, &file).await?;
        let (brought, missing) = Box::pin(bring(ctx, &file, install)).await?;
        if !brought.is_empty() {
            installed = brought;
            (reply, new_id) = match answered(d.add_device(room_id, &name, &file).await)? {
                Some((r, id)) => (Some(r), id),
                None => (None, Some(came(ctx, &items, room_id, t::DRIVER, &name, Some(&file)).await?)),
            };
            ctx.invalidate_items();
            let f = crate::items_fresh(ctx).await?;
            ok = fault(&reply).is_none() && new_id.and_then(|id| f.by_id(id)).is_some();
            fresh = Some(f);
        }
        if !ok {
            half_made(ctx, &items, room_id, &name, &file).await?;
            let why = fault(&reply).unwrap_or_else(|| "it did not create the device".into());
            let why = why.trim().trim_end_matches('.');
            let hint = match missing.as_slice() {
                [] => "It has every file that this driver needs and still cannot use it. Nothing was added.".to_string(),
                files => format!("It does not have {}{}. Install the driver in Drivers, then add it again.", files.join(" and "), if install { ", and neither does the library on this computer" } else { "" }),
            };
            return Err(AreaError::new(502, "director_fault", format!("The controller could not add {file}: {why}. {hint}")));
        }
    }
    let mut fresh = fresh.expect("read after a successful add");
    let new_id = new_id.expect("checked above");
    told(ctx, "added", new_id);
    // The row a dealer sees is the device's first part. When a name was asked for and the
    // controller named that part after the driver instead, rename it (a verified call). Mostly `name_part` did that already.
    if asked.is_some() {
        let shown_id = fresh.by_id(new_id).map(model::shown).filter(|s| s.name != name).map(|s| s.id);
        if let Some(shown_id) = shown_id {
            d.edit_item_name(shown_id, &name).await?.check()?;
            ctx.invalidate_items();
            fresh = crate::items_fresh(ctx).await?;
        }
    }
    let node = fresh.by_id(new_id).ok_or_else(|| not_found(new_id))?;
    let shown = model::shown(node);
    let mut out = json!({
        "id": shown.id,
        "deviceId": node.id,
        "name": shown.name,
        "room": room_id,
        "ids": reply.as_ref().map(|r| r.added_device_ids()).unwrap_or_else(|| vec![new_id]),
        "how": if installed.is_empty() { "present" } else { "installed" },
        "installed": installed,
        "undo": if undo { Box::pin(bulk::made(ctx, &items, &fresh, &[shown.id])).await } else { json!([]) },
    });
    if let Some(os) = catalog::too_new(ctx, model::Defs::new(&fresh).of(node)) {
        out["note"] = json!(format!("This driver is made for OS {os} or later. The controller has an older one, so it may not work."));
    }
    if let Some(why) = c4_ctx::c4_core::drivers::no_device_behind(&file).filter(|_| !node.children.iter().any(|c| c.item_type == t::PROXY)) {
        out["note"] = json!(why);
    }
    Ok(out)
}

/// A new device got a name, and its part is often called after the driver: that is asked with one small question and set
/// right before the project is read, so that it is read once and not twice. Only a device with one part; and whatever does
/// not work here is left to who reads the project afterwards.
async fn name_part(d: &c4_core::Director, device: i64, name: &str) {
    let Ok(r) = d.get_proxy_ids(&[device]).await.and_then(|r| r.check()) else { return };
    let parts: Vec<(i64, &str)> = r.root.iter("iditem").filter(|i| i.attr("id").and_then(|t| t.trim().parse().ok()) == Some(device)).flat_map(|i| i.children_named("proxy")).filter_map(|p| Some((p.text.trim().parse().ok()?, p.attr("name")?))).collect();
    if let [(part, now)] = parts[..] {
        if now != name {
            let _ = d.edit_item_name(part, name).await;
        }
    }
}

/// `add_device` with `found`, the unique name of a device that announces itself on the network: it
/// gets its address too, as in Composer. The driver is the one it names, when none is given.
pub async fn add_found(ctx: &Ctx, args: &Args) -> AreaResult {
    let Some(uuid) = args.opt_str("found")?.map(str::trim).filter(|u| !u.is_empty()) else { return with_rooms(ctx, Box::pin(add_device(ctx, args, true)).await?).await };
    let near = Box::pin(catalog::discovered(ctx)).await?;
    let f = near["devices"].as_array().into_iter().flatten().find(|f| f["uuid"] == uuid).cloned();
    let f = f.ok_or_else(|| AreaError::not_found("This device does not announce itself on the network any more. Press Refresh, or add its driver without it."))?;
    if let Some(id) = f["device_id"].as_i64() {
        let items = crate::items(ctx).await?;
        return Err(AreaError::conflict(format!("This device is in the project already: {}.", items.by_id(id).map(|n| detail::with_room(&items, n)).unwrap_or_else(|| format!("item {id}")))));
    }
    let mut all = args.raw().clone();
    if !args.has("driver") {
        all["driver"] = f["driver"].clone();
        if f["driver"].as_str().unwrap_or("").is_empty() {
            return Err(AreaError::bad_request("This device does not say which driver it needs. Give the driver."));
        }
    }
    let mut v = Box::pin(add_device(ctx, &Args::new(all), true)).await?;
    match Box::pin(announced(ctx, v["deviceId"].as_i64().unwrap_or(0), uuid, f["type"].as_str().unwrap_or(""))).await {
        Ok(address) => v["address"] = address,
        // The device is there: that is not taken back for the address.
        Err(e) => v["note"] = json!(format!("It did not get its address: {} Set it in Connections, Network.", e.message)),
    }
    changed(ctx, "addressed", v["id"].as_i64().unwrap_or(0));
    with_rooms(ctx, v).await
}
/// The controller connects a new thermostat by itself to every room that has none (seen on 3.4.2). The answer says so.
async fn with_rooms(ctx: &Ctx, mut v: Value) -> AreaResult {
    let id = v["id"].as_i64().unwrap_or(0);
    let items = crate::items(ctx).await?;
    let warm = |n: &ItemNode| n.driver_file.as_deref().is_some_and(|f| f.to_ascii_lowercase().contains("thermostat"));
    if !items.by_id(v["deviceId"].as_i64().unwrap_or(id)).is_some_and(|n| warm(n) || n.children.iter().any(warm)) {
        return Ok(v);
    }
    for _ in 0..3 {
        // The device is there: what cannot be read here is no reason to say it failed.
        let Ok(b) = replace::ask(ctx, "connections", "bindings", json!({ "id": id })).await else { break };
        let rooms = other_rooms(&b, v["room"].as_i64().unwrap_or(0));
        if !rooms.is_empty() {
            v["also"] = json!(also_for(&rooms));
            v["also_rooms"] = json!(rooms);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    Ok(v)
}
fn other_rooms(bindings: &Value, own: i64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in bindings["points"].as_array().into_iter().flatten().flat_map(|p| p["bound"].as_array().into_iter().flatten()) {
        let name = r["device_name"].as_str().unwrap_or("");
        if r["device_kind"] == "room" && r["device_id"] != own && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    out
}
/// "Also used for Living Room and Main Bedroom."
fn also_for(rooms: &[String]) -> String {
    match rooms {
        [one] => format!("Also used for {one}."),
        [a, b] => format!("Also used for {a} and {b}."),
        [a, b, rest @ ..] => format!("Also used for {a}, {b} and {} more room{}.", rest.len(), if rest.len() == 1 { "" } else { "s" }),
        [] => String::new(),
    }
}
/// Ties a device to one that announces itself, by its unique name: the controller fills in the address
/// and follows every change of it. Answers the address.
async fn announced(ctx: &Ctx, id: i64, uuid: &str, kind: &str) -> AreaResult {
    let look = || async {
        let v = replace::ask(ctx, "connections", "network_device", json!({ "id": id })).await?;
        let rows: Vec<Value> = v["rows"].as_array().into_iter().flatten().filter(|r| r["network"] == "ip").cloned().collect();
        Ok::<_, AreaError>(rows.iter().find(|r| r["ssdp_type"] == kind).or(rows.first()).cloned())
    };
    // The connection points of a new device take a moment.
    let mut at = look().await?;
    for _ in 0..5 {
        if at.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        at = look().await?;
    }
    let at = at.ok_or_else(|| AreaError::conflict("its driver has no network connection."))?;
    replace::ask(ctx, "connections", "network_set", json!({ "device": at["device_id"], "binding": at["binding_id"], "address": uuid, "type": 1, "search_type": kind })).await?;
    Ok(look().await?.map_or(Value::Null, |r| r["address"].clone()))
}

/// `rename`: rename an item (`EditItemName`), then read the name back.
pub async fn rename(ctx: &Ctx, id: i64, name: &str) -> AreaResult {
    let name = clean_name(name)?;
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    if node.item_type == t::AGENT {
        // Seen on 3.4.2 and 4.3.0: it goes on until the controller restarts, then it is dead.
        return Err(AreaError::bad_request("An agent keeps its name: a renamed one stops working at the next restart of the controller, and what is in it is lost."));
    }
    if node.name == name {
        return Ok(json!({ "id": id, "name": name, "unchanged": true }));
    }
    let before = node.name.clone();
    let d = crate::director(ctx).await?;
    d.edit_item_name(id, &name).await?.check()?;
    changed(ctx, "renamed", id);
    let fresh = crate::items_fresh(ctx).await?;
    match fresh.by_id(id) {
        Some(n) if n.name == name => {
            Ok(json!({ "id": id, "name": n.name, "before": before, "undo": back("rename", json!({ "id": id, "name": before })) }))
        }
        Some(n) => Err(AreaError::not_confirmed(format!(
            "The controller accepted the rename but the item is still called \"{}\".",
            n.name
        ))),
        None => Err(not_found(id)),
    }
}

/// The item that really moves or goes away when a tree row is moved or deleted: the
/// driver item for a device row.
pub(crate) fn whole_item<'a>(items: &'a Items, id: i64) -> AreaResult<&'a ItemNode> {
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let r = model::resolve(items, node);
    if node.item_type == t::PROXY && r.device.id != node.id {
        let first = r.proxies.first().map(|p| p.id);
        if first != Some(node.id) {
            return Err(AreaError::bad_request(format!(
                "\"{}\" is a part of \"{}\". Move or remove the device itself.",
                node.name,
                model::shown(r.device).name
            )));
        }
    }
    Ok(r.device)
}

pub(crate) fn parent_type_for(item_type: i64) -> Option<(i64, &'static str)> {
    match item_type {
        t::SITE => Some((t::PROJECT, "the project")),
        t::BUILDING => Some((t::SITE, "a site")),
        t::FLOOR => Some((t::BUILDING, "a building")),
        t::ROOM => Some((t::FLOOR, "a floor")),
        t::DRIVER | t::PROXY => Some((t::ROOM, "a room")),
        _ => None,
    }
}

/// Where an item goes that is put on `asked`: there, when it can hold it. A device on another device goes into the room of that
/// one. Anything else is no place for it: a floor put on a room does not quietly go to the building.
pub(crate) fn place_for<'a>(items: &'a Items, item: &ItemNode, asked: &'a ItemNode, want: i64) -> Option<&'a ItemNode> {
    let device = |n: &ItemNode| [t::DRIVER, t::PROXY].contains(&n.item_type);
    if asked.item_type == want { return Some(asked) }
    ancestor_of_type(items, asked.id, want).filter(|_| device(item) && device(asked))
}

/// `move`: put an item under another parent (a device into another room, a room onto
/// another floor), optionally before one of its new siblings.
///
/// Wire: `MoveItem(iditem, idparent, idbeforeitem)`, confirmed live by the Python engine
/// (`idbeforeitem` -1 appends).
///
/// It goes where it was asked to go, or not at all: a place that cannot hold it is refused, and the answer is what the
/// project says afterwards. A device may be put on another device of a room: that is the room, as the tree shows it.
pub async fn move_item(ctx: &Ctx, args: &Args) -> AreaResult {
    let v = moved(ctx, args).await?;
    // The controller put it into the right place, but not before the one that was named.
    if v["placed"] == false && args.opt_i64("before")?.is_some_and(|b| b > 0) {
        return Err(AreaError::not_confirmed("The controller moved it there, but not to the position that was asked for.").with_detail(json!({ "undo": v["undo"], "parent": v["parent"] })));
    }
    Ok(v)
}
/// The same for a part of something bigger, that goes on when only the position is another one: `placed` says so.
pub(crate) async fn moved(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let target = args.i64("parent")?;
    let items = crate::items(ctx).await?;
    let item = whole_item(&items, id)?;
    let (want, words) = parent_type_for(item.item_type)
        .ok_or_else(|| AreaError::bad_request("This item cannot be moved."))?;
    let asked = items.by_id(target).ok_or_else(|| not_found(target))?;
    if item.find(target).is_some() {
        return Err(AreaError::bad_request("An item cannot be moved into itself."));
    }
    let parent = place_for(&items, item, asked, want).ok_or_else(|| {
        AreaError::bad_request(format!("\"{}\" can only be moved to {words}, and \"{}\" is not one. Nothing was moved.", model::shown(item).name, model::shown(asked).name))
    })?;
    let before = match args.opt_i64("before")? {
        Some(b) if b > 0 => {
            let sib = whole_item(&items, b)?;
            if sib.parent != parent.id || sib.id == item.id {
                return Err(AreaError::bad_request("The item to put it before is not in that place."));
            }
            sib.id
        }
        _ => -1,
    };
    // To the end of the place it is in: nothing to do only when it is the last one already.
    if item.parent == parent.id && before == -1 && parent.children.iter().rfind(|c| c.item_type != t::AGENT).is_some_and(|c| c.id == item.id) {
        return Ok(json!({ "id": id, "parent": parent.id, "unchanged": true }));
    }
    let (item_id, parent_id) = (item.id, parent.id);
    // Asked for a device: say that it is in the room of it, not in the device.
    let note = (asked.id != parent.id).then(|| format!("\"{}\" was put into \"{}\": \"{}\" stands there, and a device goes into a room.", model::shown(item).name, parent.name, model::shown(asked).name));
    // Where it stands now: before the next of its neighbours, or last.
    let next = items.by_id(item.parent).and_then(|p| {
        let at = p.children.iter().position(|c| c.id == item_id)?;
        p.children[at + 1..].iter().find(|c| c.item_type != t::AGENT).map(|c| c.id)
    });
    let was = json!({ "id": id, "parent": item.parent, "before": next });
    let d = crate::director(ctx).await?;
    match answered(d.move_item(item_id, parent_id, before).await)? {
        Some(r) => r.check().map(|_| ())?,
        None => once_it_answers(ctx).await.map(|_| ())?,
    };
    changed(ctx, "moved", item_id);
    let fresh = crate::items_fresh(ctx).await?;
    match fresh.by_id(item_id) {
        Some(n) if n.parent == parent_id => {
            let sibs: Vec<i64> = fresh.by_id(parent_id).map(|p| p.children.iter().map(|c| c.id).collect()).unwrap_or_default();
            let placed = if before > 0 {
                let (a, b) = (sibs.iter().position(|s| *s == item_id), sibs.iter().position(|s| *s == before));
                matches!((a, b), (Some(a), Some(b)) if a + 1 == b)
            } else {
                sibs.last() == Some(&item_id)
            };
            Ok(json!({ "id": id, "item": item_id, "note": note, "placed": placed, "parent": parent_id, "placed_before": if before > 0 && placed { json!(before) } else { Value::Null }, "undo": back("move", was) }))
        }
        Some(n) if n.parent == item.parent => Err(AreaError::not_confirmed("The controller accepted the move but the item is still where it was.")),
        Some(n) => Err(AreaError::not_confirmed(format!("The controller accepted the move but put the item into {}, not where it was asked to go.", fresh.by_id(n.parent).map_or("another place".into(), |p| format!("\"{}\"", p.name)))).with_detail(json!({ "undo": back("move", was), "parent": n.parent }))),
        None => Err(not_found(item_id)),
    }
}

/// `set_property`: change one driver property (Advanced Properties > Properties).
///
/// Wire: `SendToDevice(<driver item>, UPDATE_PROPERTY { Name, Value })`, the command the
/// Python engine's template builder sends. The value is read back from the driver's
/// stored state; a driver may take a moment to store it, so the read is repeated briefly.
pub async fn set_property(ctx: &Ctx, id: i64, name: &str, value: &str) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let owner = model::resolve(&items, node).device.id;
    let defs = Defs::new(&items);
    let full = detail::get_item(ctx, owner).await?;
    let dd = full
        .child("devicedata")
        .filter(|d| d.child("config").is_some())
        .or_else(|| items.by_id(owner).and_then(|n| defs.of(n)));
    let state = model::state_of(&full);
    let rows = detail::properties(&items, dd, state.as_ref(), detail::said(ctx, owner, dd).await.as_ref());
    let row = rows
        .iter()
        .find(|r| r["name"] == name)
        .ok_or_else(|| AreaError::not_found(format!("This driver has no property called \"{name}\".")))?;
    if row["readonly"] == true || row["type"] == "LABEL" {
        return Err(AreaError::bad_request(format!("\"{name}\" is read-only.")));
    }
    let ty = row["type"].as_str().unwrap_or("STRING");
    // A list that the driver fills itself can be unknown: then the driver decides.
    if ty == "LIST" || ty == "DYNAMIC_LIST" && row["options"].is_array() {
        let ok = row["options"].as_array().is_some_and(|o| o.iter().any(|x| x == value));
        if !ok {
            return Err(AreaError::bad_request(format!("\"{value}\" is not one of the choices of \"{name}\".")));
        }
    }
    let ids: Vec<&str> = value.split(',').map(str::trim).filter(|v| !v.is_empty()).collect();
    let numbers = || ids.iter().all(|v| v.parse::<i64>().is_ok());
    if ty == "DEVICE_SELECTOR" {
        if let Some(gone) = ids.iter().find(|v| v.parse().ok().and_then(|id| items.by_id(id)).is_none()) {
            return Err(AreaError::bad_request(format!("\"{name}\" holds the ids of devices, and there is no {gone} in the project.")));
        }
        if ids.len() > 1 && row["multiselect"] != true {
            return Err(AreaError::bad_request(format!("\"{name}\" holds one device.")));
        }
    }
    if ty == "VARIABLE_SELECTOR" && !ids.is_empty() {
        if ids.len() != 2 || !numbers() {
            return Err(AreaError::bad_request(format!("\"{name}\" holds one variable: the id of its device, a comma, and the id of the variable.")));
        }
        if detail::variable(ctx, value).await.is_none() {
            return Err(AreaError::bad_request(format!("\"{name}\" holds one variable, and there is no {value} on the controller.")));
        }
    }
    if ty == "COLOR_SELECTOR" && !(ids.len() == 3 && ids.iter().all(|v| v.parse::<u8>().is_ok())) {
        return Err(AreaError::bad_request(format!("\"{name}\" is a color: red, green and blue from 0 to 255, like 255,160,60.")));
    }
    if matches!(ty, "RANGED_INTEGER" | "RANGED_FLOAT" | "SCROLL" | "TRACK") {
        let n: f64 = value
            .trim()
            .parse()
            .map_err(|_| AreaError::bad_request(format!("\"{name}\" needs a number.")))?;
        if ty != "RANGED_FLOAT" && n.fract() != 0.0 {
            return Err(AreaError::bad_request(format!("\"{name}\" needs a whole number.")));
        }
        let (min, max) = (row["min"].as_f64(), row["max"].as_f64());
        if min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
            return Err(AreaError::bad_request(format!(
                "\"{name}\" must be between {} and {}.",
                min.map(|m| m.to_string()).unwrap_or_default(),
                max.map(|m| m.to_string()).unwrap_or_default()
            )));
        }
    }
    let password = row["password"] == true;
    let shown_before = row["value"].clone();
    let before = model::property_values(state.as_ref()).get(name).cloned();
    let d = crate::director(ctx).await?;
    d.agent_request(owner, "UPDATE_PROPERTY", &[("Name", name), ("Value", value)])
        .await?
        .check()?;
    ctx.invalidate("system:");
    let mut last = before.clone();
    for attempt in 0..5 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
        let again = detail::get_item(ctx, owner).await?;
        last = model::property_values(model::state_of(&again).as_ref()).get(name).cloned();
        let done = if password { last != before } else { last.as_deref() == Some(value) };
        if done {
            ctx.emit(KEY, "changed", json!({ "what": "property", "id": id }));
            let mut out = json!({ "id": id, "owner": owner, "name": name, "value": if password { "" } else { value }, "confirmed": true });
            // An old password is not known, so there is no way back to it.
            if !password {
                out["undo"] = back("set_property", json!({ "id": id, "name": name, "value": shown_before }));
                out["before"] = shown_before;
            }
            return Ok(out);
        }
    }
    if password {
        // A password reads back scrambled, so an unchanged scramble can also mean "same password".
        return Ok(json!({ "id": id, "owner": owner, "name": name, "value": "", "confirmed": false }));
    }
    if let Some(made) = last.as_ref().filter(|_| last != before) {
        ctx.emit(KEY, "changed", json!({ "what": "property", "id": id }));
        let undo = back("set_property", json!({ "id": id, "name": name, "value": shown_before }));
        return Ok(json!({ "id": id, "owner": owner, "name": name, "value": made, "confirmed": true, "before": shown_before, "undo": undo, "note": another(name, made, value) }));
    }
    Err(AreaError::not_confirmed(format!(
        "The controller accepted the change but \"{name}\" still reads \"{}\". The driver may have refused the value.",
        last.unwrap_or_default()
    )))
}

/// A device can make something else of a value, such as the most that it can do.
pub(crate) fn another(label: &str, made: &str, wanted: &str) -> String {
    format!("\"{label}\" is {made} now: the device did not take {wanted}.")
}

/// The values an action asks for, checked against what the driver says about them.
pub(crate) fn action_values(params: &[Value], given: Option<&Value>) -> AreaResult<Vec<(String, String)>> {
    let mut out = Vec::new();
    for p in params {
        let name = p["name"].as_str().unwrap_or("");
        let v = given.and_then(|g| g.get(name)).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
        let v = v.or_else(|| p["default"].as_str().filter(|d| !d.is_empty()).map(str::to_string));
        let v = v.ok_or_else(|| AreaError::bad_request(format!("This action asks for \"{name}\". Give it in params.")))?;
        let options: Vec<&str> = p["options"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !options.is_empty() && !options.contains(&v.as_str()) {
            return Err(AreaError::bad_request(format!("\"{name}\" is one of: {}.", options.join(", "))));
        }
        if p["type"].as_str().is_some_and(|t| t.to_ascii_uppercase().starts_with("RANGED")) {
            let n: f64 = v.trim().parse().map_err(|_| AreaError::bad_request(format!("\"{name}\" needs a number.")))?;
            if p["min"].as_f64().is_some_and(|m| n < m) || p["max"].as_f64().is_some_and(|m| n > m) {
                return Err(AreaError::bad_request(format!("\"{name}\" is out of range.")));
            }
        }
        out.push((name.to_string(), v));
    }
    Ok(out)
}

/// `run_action`: press one button of the Actions tab, with the values it asks for.
///
/// Wire: `SendToDevice(<driver item>, LUA_ACTION { ACTION, <each value under its own name> })`,
/// as Composer's driver page sends it. An action has nothing to read back, so the reply only
/// says it was sent.
pub async fn run_action(ctx: &Ctx, id: i64, command: &str, given: Option<&Value>) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let owner = model::resolve(&items, node).device.id;
    let defs = Defs::new(&items);
    let dd = items.by_id(owner).and_then(|n| defs.of(n));
    let list = detail::actions(&items, dd);
    let action = list
        .iter()
        .find(|a| a["command"] == command)
        .ok_or_else(|| AreaError::not_found(format!("This driver has no action \"{command}\".")))?;
    let values = action_values(action["params"].as_array().map(Vec::as_slice).unwrap_or_default(), given)?;
    let mut send = vec![("ACTION", command)];
    send.extend(values.iter().map(|(n, v)| (n.as_str(), v.as_str())));
    let d = crate::director(ctx).await?;
    d.agent_request(owner, "LUA_ACTION", &send).await?.check()?;
    ctx.invalidate("system:");
    Ok(json!({ "id": id, "owner": owner, "command": command, "name": action["name"], "sent": true }))
}

/// Whether Lua can be run inside a driver: `GET_STATUS`, as Composer's Lua tab asks. The maker of an encrypted driver can
/// forbid it. `None`: no answer, or one that does not say.
async fn lua_allowed(ctx: &Ctx, owner: i64) -> Option<bool> {
    let d = crate::director(ctx).await.ok()?;
    let r = tokio::time::timeout(Duration::from_secs(4), d.agent_request(owner, "GET_STATUS", &[])).await.ok()?.ok()?;
    let s = r.root.iter("status").find(|s| s.child_text("name").is_some_and(|n| n.trim() == "Allow Execute"))?;
    s.child_text("value").map(|v| v.trim() == "true")
}
/// `lua_allowed`: for the Lua tab, before anything is typed.
pub async fn lua_status(ctx: &Ctx, id: i64) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let owner = model::resolve(&items, node).device.id;
    Ok(json!({ "id": id, "owner": owner, "allowed": lua_allowed(ctx, owner).await }))
}

/// `run_lua`: run Lua in a driver, as the Lua tab does (`LUA_COMMANDS { COMMANDS }`), and
/// collect what it prints for a moment. The output arrives as events.
pub async fn run_lua(ctx: &Ctx, id: i64, code: &str) -> AreaResult {
    if code.trim().is_empty() {
        return Err(AreaError::bad_request("There is no Lua to run."));
    }
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let owner = model::resolve(&items, node).device.id;
    let defs = Defs::new(&items);
    // The project keeps no definition of an agent. One that comes as a .c4z has its Lua in it; the .c4i ones are part of the controller.
    let agent = node.item_type == t::AGENT && node.driver_file.as_deref().is_some_and(|f| f.to_ascii_lowercase().ends_with(".c4z"));
    let lua = agent || items.by_id(owner).and_then(|n| defs.of(n)).is_some_and(|dd| dd.find("config/script").is_some() || dd.child_text("control").is_some_and(|c| c.trim() == "lua_gen"));
    if !lua {
        return Err(AreaError::bad_request("This driver has no Lua in it."));
    }
    if lua_allowed(ctx, owner).await == Some(false) {
        return Err(AreaError::conflict("The maker of this driver locked its Lua. No code can be run in it."));
    }
    let mut events = ctx.events();
    crate::director(ctx).await?.agent_request(owner, "LUA_COMMANDS", &[("COMMANDS", code)]).await?.check()?;
    let mut out = String::new();
    let end = tokio::time::Instant::now() + Duration::from_millis(1500);
    while let Ok(r) = tokio::time::timeout_at(end, events.recv()).await {
        let Ok(e) = r else { break };
        if e.name == "OnDataToUI" && e.device_id() == Some(owner) {
            for c in e.root.iter("devicecommand").filter(|c| c.child_text("command").is_some_and(|c| c.trim() == "LUA_OUTPUT")) {
                for p in c.iter("param") {
                    if let Some(v) = p.child("value") {
                        out.push_str(&v.text_content());
                    }
                }
            }
        }
    }
    Ok(json!({ "id": id, "owner": owner, "sent": true, "output": out }))
}

/// `set_room`: change one room setting (Miscellaneous tab and the Navigator hide flags).
///
/// Wire: the room commands of the Python engine (`device_setup.py`): `SET_DEFAULT_AUDIO_VOLUME
/// { DEFAULT_VAL }`, `SET_MUTE_WHEN_PAUSED { ENABLED }` and so on, sent to the room. Read back
/// from the room's stored state.
pub async fn set_room(ctx: &Ctx, id: i64, field: &str, value: &Value) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    if node.item_type != t::ROOM {
        return Err(AreaError::bad_request("These settings belong to a room. Select a room."));
    }
    let (key, _tag, command, param, kind) = ROOM_FIELDS
        .iter()
        .find(|f| f.0 == field)
        .ok_or_else(|| AreaError::bad_request(format!("A room has no setting called \"{field}\".")))?;
    let (text, want) = if *kind == "bool" {
        let b = value.as_bool().ok_or_else(|| AreaError::bad_request("This setting is on or off (true or false)."))?;
        // Rooms want 1 or 0: the word False counts as yes.
        (if b { "1" } else { "0" }.to_string(), json!(b))
    } else {
        let n = value
            .as_i64()
            .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
            .filter(|n| (0..=100).contains(n))
            .ok_or_else(|| AreaError::bad_request("A volume is a whole number from 0 to 100."))?;
        (n.to_string(), json!(n))
    };
    let before = detail::room_values(model::state_of(&detail::get_item(ctx, id).await?).as_ref())[*key].clone();
    let d = crate::director(ctx).await?;
    d.agent_request(id, command, &[(param, text.as_str())]).await?.check()?;
    let mut now = Value::Null;
    for attempt in 0..4 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        let full = detail::get_item(ctx, id).await?;
        now = detail::room_values(model::state_of(&full).as_ref())[*key].clone();
        if now == want {
            ctx.emit(KEY, "changed", json!({ "what": "room", "id": id }));
            let undo = if before.is_null() { json!([]) } else { back("set_room", json!({ "id": id, "field": key, "value": before })) };
            return Ok(json!({ "id": id, "field": key, "value": now, "before": before, "undo": undo }));
        }
    }
    Err(AreaError::not_confirmed(format!(
        "The controller accepted the change but the room still reports {now} for this setting."
    )))
}

/// Why a light has no single on-brightness to copy or set, in plain words with no internal key or op
/// name: a dimmer whose on level is chosen by its "Brightness On Mode" (a preset, or the level it had
/// before), or a plain switch that is only off or on. The switch wording contains "has no setting" so
/// Apply To lists it among the settings a device simply does not have, instead of as an error.
pub(crate) fn no_on_level(is_dimmer: bool) -> &'static str {
    if is_dimmer {
        "This light's on brightness is set by its \"Brightness On Mode\", on the light's own page, not as a single percent here."
    } else {
        "A switch has no setting for an on brightness: it is off or fully on."
    }
}
/// `set_light`: change one stored light setting (levels and rates).
///
/// Wire: `SET_<FIELD> { LEVEL | RATE | TIME }` to the light proxy, the commands the Python
/// engine's `device_setup.py` sends. Read back from the light's stored state.
pub async fn set_light(ctx: &Ctx, id: i64, field: &str, value: i64) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let shown = if node.item_type == t::DRIVER { model::shown(node) } else { node };
    let defs = Defs::new(&items);
    if !model::proxy_kind(&items, &defs, shown).starts_with("light") {
        return Err(AreaError::bad_request("These settings belong to a light. Select a light."));
    }
    if field == detail::ON_LEVEL {
        let item = crate::setup::full(ctx, shown.id).await?;
        let state = model::state_of(&item);
        if state.as_ref().and_then(|s| detail::on_level(s, &item)).is_none() {
            let is_dimmer = state.as_ref().and_then(|s| crate::setup::locate(s, "can/dimmer")).is_some_and(|e| detail::truthy(&e.text));
            return Err(AreaError::bad_request(no_on_level(is_dimmer)));
        }
        if !(1..=100).contains(&value) {
            return Err(AreaError::bad_request("A light comes on at 1 to 100 %."));
        }
        let v = crate::setup::set_preset(ctx, id, 1, value).await?;
        return Ok(json!({ "id": id, "field": field, "value": value, "before": v["before"]["level"], "undo": v["undo"] }));
    }
    let (tag, param, unit, label) = LIGHT_FIELDS
        .iter()
        .find(|f| f.0 == field)
        .ok_or_else(|| AreaError::bad_request(format!("A light has no setting called \"{field}\".")))?;
    let proxy_id = shown.id;
    let state = model::state_of(&crate::setup::full(ctx, proxy_id).await?).unwrap_or_default();
    let (min, max) = detail::light_limits(&state, tag).ok_or_else(|| AreaError::bad_request(format!("This light has no setting \"{label}\".")))?;
    if !(min..=max).contains(&value) {
        return Err(AreaError::bad_request(format!("{label} is from {min} to {max} {unit} on this light.")));
    }
    let before = state.child_text(tag).and_then(crate::setup::whole);
    let d = crate::director(ctx).await?;
    d.agent_request(proxy_id, &format!("SET_{tag}"), &[(param, value.to_string().as_str())])
        .await?
        .check()?;
    let mut now = None;
    for attempt in 0..4 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        let full = detail::get_item(ctx, proxy_id).await?;
        now = model::state_of(&full)
            .as_ref()
            .and_then(|s| s.child_text(tag))
            .and_then(crate::setup::whole);
        if now == Some(value) {
            break;
        }
    }
    if let Some(made) = now.filter(|n| *n == value || now != before) {
        ctx.emit(KEY, "changed", json!({ "what": "light", "id": id }));
        let undo = before.map_or(json!([]), |b| back("set_light", json!({ "id": id, "field": tag, "value": b })));
        let mut out = json!({ "id": id, "field": tag, "value": made, "before": before, "undo": undo });
        if made != value {
            out["note"] = json!(another(label, &format!("{made} {unit}"), &format!("{value} {unit}")));
        }
        return Ok(out);
    }
    Err(AreaError::not_confirmed(format!(
        "The controller accepted the change but the light still reports {} for {label}.",
        now.map(|n| n.to_string()).unwrap_or_else(|| "nothing".to_string())
    )))
}

/// `identify`: ask the controller to identify a device (Composer's Identify).
///
/// The op of Connections does it: the controller waits only when it is told the kind of device and the
/// connection too, and says so itself.
pub async fn identify(ctx: &Ctx, id: i64) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    if !matches!(node.item_type, t::DRIVER | t::PROXY) {
        return Err(AreaError::bad_request("Only a device can be identified. Select a device."));
    }
    let device = model::resolve(&items, node).device.id;
    let v = crate::replace::ask(ctx, "connections", "identify", json!({ "device": device })).await?;
    Ok(json!({ "id": id, "device": device, "sent": true, "waiting": v["waiting"] }))
}

/// `light_command`: switch or dim a light from the List View.
///
/// Wire: `SendToDevice(<light proxy>, ON | OFF | TOGGLE | SET_LEVEL { LEVEL })`, the
/// commands the Python engine's navigator sends, proven on 3.4.2 by the level of the light. The
/// reply only says the command was sent; the level arrives later as a variable change.
pub async fn light_command(ctx: &Ctx, id: i64, command: &str, level: Option<i64>) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let shown = if node.item_type == t::DRIVER { model::shown(node) } else { node };
    let defs = Defs::new(&items);
    if !model::proxy_kind(&items, &defs, shown).starts_with("light") {
        return Err(AreaError::bad_request("Only a light can be switched here."));
    }
    let params = match command {
        "ON" | "OFF" | "TOGGLE" => String::new(),
        "SET_LEVEL" => {
            let l = level
                .filter(|l| (0..=100).contains(l))
                .ok_or_else(|| AreaError::bad_request("A level is a whole number from 0 to 100."))?;
            cmd_param("LEVEL", l, "INTEGER")
        }
        other => return Err(AreaError::bad_request(format!("\"{}\" is not a light command.", esc(other)))),
    };
    let d = crate::director(ctx).await?;
    let (id, name) = (shown.id, detail::with_room(&items, shown));
    let before = light_now(ctx, id).await.unwrap_or_default();
    d.send_to_device(id, command, &params).await?.check()?;
    ctx.invalidate("system:variables");
    // A light that reports nothing about itself cannot be asked.
    if before == (None, None) {
        return Ok(json!({ "id": id, "command": command, "level": level, "sent": true, "confirmed": Value::Null }));
    }
    // Sent is not done: the light says what it did. A dimmer takes its ramp time to get there.
    let mut now = before;
    let mut confirmed = false;
    for attempt in 0..7 {
        tokio::time::sleep(Duration::from_millis(if attempt == 0 { 150 } else { 400 })).await;
        now = light_now(ctx, id).await.unwrap_or(now);
        if light_did(command, level, before, now) {
            confirmed = true;
            break;
        }
    }
    ctx.invalidate("system:variables");
    let mut out = json!({ "id": id, "command": command, "level": level, "sent": true, "confirmed": confirmed, "now": { "level": now.0, "on": is_on(now) }, "before": { "level": before.0, "on": is_on(before) } });
    if !confirmed {
        out["note"] = json!(light_note(&name, command, level, now));
    }
    Ok(out)
}

type Reading = (Option<i64>, Option<bool>);
fn is_on(r: Reading) -> Option<bool> {
    r.1.or(r.0.map(|l| l > 0))
}
/// Level and state of one light, asked now.
async fn light_now(ctx: &Ctx, id: i64) -> AreaResult<Reading> {
    let r = crate::director(ctx).await?.get_variables_by_device(id).await?.check()?;
    Ok(crate::tree::light_readings(&c4_ctx::c4_core::decode::variables(&r.root)).get(&id).copied().unwrap_or_default())
}
/// Whether a light did what the command asked, by what it reported before and reports now.
pub(crate) fn light_did(command: &str, level: Option<i64>, before: Reading, now: Reading) -> bool {
    match command {
        "ON" => is_on(now) == Some(true),
        "OFF" => is_on(now) == Some(false),
        "TOGGLE" => is_on(now).is_some() && is_on(now) != is_on(before),
        _ => now.0.is_some() && now.0 == level,
    }
}
/// What to tell when a light did not do it.
pub(crate) fn light_note(name: &str, command: &str, level: Option<i64>, now: Reading) -> String {
    let reports = match (now.0, is_on(now)) {
        (Some(l), _) => format!("it reports {l}%"),
        (None, Some(true)) => "it reports on".to_string(),
        _ => "it reports off".to_string(),
    };
    let why = "A light that is not identified yet, or has no power, does not answer.";
    match command {
        "ON" => format!("{name} did not come on: {reports}. {why}"),
        "OFF" => format!("{name} did not go off: {reports}. {why}"),
        "TOGGLE" => format!("{name} did not change: {reports}. {why}"),
        _ => format!("{name} is not at {}%: {reports}. {why}", level.unwrap_or(0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_thermostat_says_which_other_rooms_took_it() {
        let end = |id: i64, name: &str| json!({ "device_kind": "room", "device_id": id, "device_name": name });
        let b = json!({ "points": [{ "bound": [end(17, "Den"), end(18, "Hall"), end(18, "Hall"), end(19, "Bath")] }, { "bound": [{ "device_kind": "device", "device_id": 5, "device_name": "Itself" }] }, {}] });
        let rooms = other_rooms(&b, 17);
        assert_eq!(also_for(&rooms), "Also used for Hall and Bath.");
        assert_eq!(also_for(&rooms[..1]), "Also used for Hall.");
        assert_eq!(also_for(&["A", "B", "C", "D"].map(String::from)), "Also used for A, B and 2 more rooms.");
    }
}
