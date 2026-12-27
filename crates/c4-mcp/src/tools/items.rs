//! The project tree: read items, add, rename, move and remove them.

use super::{canon, director, format_param, handler, name_arg, read_reply, tool, wants_xml, write_reply, Proof};
use crate::schema::{bool_, int, int_list, str_};
use crate::{Out, Server, Tool, ToolResult};
use c4_ctx::c4_core::{decode, item_type, Director, Element};
use super::back::through;
use c4_ctx::{item_type_name, json, AreaError, AreaResult, Args, Value};

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool!(
            "list_items",
            "items",
            Read,
            "List project items",
            "The project tree as rows: id, name, type (1 project, 2 site, 3 building, 4 floor, 6 device, 7 proxy, 8 room, 9 agent), driver file, proxy, parent id. Use the ids with every other tool. Narrow a large project with type, name_contains, parent, limit and offset. The device you control is usually the proxy row (type 7), not its driver row (type 6).",
            [
                str_("type", "Only this kind: project, site, building, floor, device, proxy, room, agent, or the type number"),
                str_("name_contains", "Only items whose name contains this text (case ignored)"),
                int("parent", "Only items under this item id (a room, a floor, ...), at any depth"),
                bool_("with_path", "Add `path`: the names from the project root down to the item").default(false),
                int("limit", "At most this many rows").default(2000),
                int("offset", "Skip this many rows first").default(0),
                bool_("composer_view", "true (default): the lighter list Composer itself loads, shared with the rest of the program. false: ask the Director for the full list now (slower; same rows)").default(true),
                str_("category", "Ignored by the Director; kept for compatibility with the Python server"),
            ],
            list_items
        ),
        tool!(
            "get_item",
            "items",
            Read,
            "One item in full",
            "One project item in full: name, type, itemdata, state, connections, the commands and events of its driver.",
            [int("iditem", "Item id").req(), format_param()],
            get_item
        ),
        tool!(
            "get_item_by_name",
            "items",
            Read,
            "One item by name",
            "One project item looked up by its exact name. An empty reply means no item has that name.",
            [str_("name", "The exact item name").req(), format_param()],
            get_item_by_name
        ),
        tool!(
            "get_items_by_ids",
            "items",
            Read,
            "Several items in full",
            "Several project items in one call.",
            [int_list("ids", "Item ids").req(), format_param()],
            get_items_by_ids
        ),
        tool!(
            "item_ids",
            "items",
            Read,
            "Ids under an item",
            "Ids of an item and everything under it (a room, a floor, the project = 1), as a JSON list.",
            [int("idparent", "Item id to start from").req()],
            item_ids
        ),
        tool!(
            "room_items",
            "items",
            Read,
            "Everything in a room",
            "Every item under one room (devices, end-points, bindings): Composer's room view.",
            [int("idroom", "Item id of the room").req(), format_param()],
            room_items
        ),
        tool!(
            "add_site",
            "items",
            Write,
            "Add a site",
            "Add a site under the project root; returns the new item id.",
            [
                str_("name", "Name of the new site").req(),
                int("id_project", "Item id of the project root").default(1),
            ],
            add_site
        ),
        tool!(
            "add_building",
            "items",
            Write,
            "Add a building",
            "Add a building under a site; returns the new item id.",
            [int("id_site", "Item id of the site").req(), str_("name", "Name of the new building").req()],
            add_building
        ),
        tool!(
            "add_floor",
            "items",
            Write,
            "Add a floor",
            "Add a floor under a building; returns the new item id.",
            [int("id_building", "Item id of the building").req(), str_("name", "Name of the new floor").req()],
            add_floor
        ),
        tool!(
            "add_room",
            "items",
            Write,
            "Add a room",
            "Add a room under a floor; returns the new item id.",
            [int("id_floor", "Item id of the floor").req(), str_("name", "Name of the new room").req()],
            add_room
        ),
        tool!(
            "add_device",
            "items",
            Write,
            "Add a device",
            "Add a device from a driver file that is already on the controller, under a room. c4i_name is the driver's full file name (for example 'light_v2.c4i' or 'some_driver.c4z'); devices_by_driver and driver_info show the files the project already uses. Returns the new device id. If the controller does not have the file, use add_device_smart.",
            [
                int("id_parent", "Item id of the room (or floor) the device goes in").req(),
                str_("name", "Name of the new device").req(),
                str_("c4i_name", "Full driver file name, with .c4i or .c4z").req(),
            ],
            add_device
        ),
        tool!(
            "edit_item_name",
            "items",
            Write,
            "Rename an item",
            "Rename a project item (room, device, agent, ...).",
            [int("id_item", "Item id").req(), str_("name", "The new name").req()],
            edit_item_name
        )
        .idempotent(),
        tool!(
            "edit_item_data",
            "items",
            Write,
            "Replace an item's itemdata",
            "Replace an item's <itemdata>. xml_data is the whole <itemdata>...</itemdata> element as get_item (format xml) returns it, with your change made. Anything you leave out of it is lost.",
            [
                int("id_item", "Item id").req(),
                str_("xml_data", "The whole <itemdata>...</itemdata> element").req(),
            ],
            edit_item_data
        )
        .destructive()
        .idempotent(),
        tool!(
            "remove_item",
            "items",
            Write,
            "Remove an item",
            "Delete a project item and everything it contains (a room with all its devices, a device with its programming and connections). c4_undo makes it again with new numbers; not_back in its answer says what did not come back. An agent does not come back.",
            [int("id_item", "Item id").req()],
            remove_item
        )
        .destructive()
        .preview(handler!(remove_item_preview)),
        tool!(
            "move_item",
            "items",
            Write,
            "Move an item",
            "Move an item under a new parent (a device to another room, a room to another floor).",
            [
                int("id_item", "Item id").req(),
                int("new_parent", "Item id of the new parent").req(),
                int("id_before", "Put it before this sibling id; -1 or 0 = last").default(-1),
            ],
            move_item
        )
        .idempotent(),
    ]
}

fn type_filter(word: &str) -> AreaResult<String> {
    let w = word.trim().to_ascii_lowercase();
    let n = match w.as_str() {
        "project" => item_type::PROJECT,
        "site" => item_type::SITE,
        "building" => item_type::BUILDING,
        "floor" => item_type::FLOOR,
        "device" | "driver" => item_type::DRIVER,
        "proxy" => item_type::PROXY,
        "room" => item_type::ROOM,
        "agent" => item_type::AGENT,
        other => other.parse::<i64>().map_err(|_| {
            AreaError::bad_request(
                "argument 'type' must be project, site, building, floor, device, proxy, room, agent or a type number",
            )
        })?,
    };
    Ok(n.to_string())
}

async fn list_items(s: &Server, a: &Args) -> ToolResult {
    let want_type = a.opt_str("type")?.filter(|t| !t.trim().is_empty()).map(type_filter).transpose()?;
    let needle = a.opt_str("name_contains")?.map(str::to_lowercase).filter(|n| !n.is_empty());
    let parent = a.opt_i64("parent")?;
    let with_path = a.bool_or("with_path", false)?;
    let limit = a.i64_or("limit", 2000)?.clamp(1, 100_000) as usize;
    let offset = a.i64_or("offset", 0)?.max(0) as usize;
    let composer_view = a.bool_or("composer_view", true)?;

    let items = s.ctx().items().await?;
    // The full list has the same rows; it is only asked for when the caller insists.
    let full_rows;
    let rows: &[decode::Item] = if composer_view {
        &items.flat
    } else {
        let r = director(s).await?.get_items(None).await?.check()?;
        full_rows = decode::items_flat(&r.root);
        &full_rows
    };
    let under: Option<std::collections::HashSet<String>> = match parent {
        None => None,
        Some(p) => {
            let node = items
                .by_id(p)
                .ok_or_else(|| AreaError::not_found(format!("There is no item {p}.")))?;
            Some(node.walk().iter().skip(1).map(|n| n.id.to_string()).collect())
        }
    };
    let matching: Vec<&decode::Item> = rows
        .iter()
        .filter(|i| want_type.as_ref().is_none_or(|t| i.item_type.as_deref() == Some(t.as_str())))
        .filter(|i| needle.as_ref().is_none_or(|n| i.name.to_lowercase().contains(n)))
        .filter(|i| under.as_ref().is_none_or(|u| u.contains(&i.id)))
        .collect();
    let total = matching.len();
    let out: Vec<Value> = matching
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|i| {
            let mut row = json!(i);
            if with_path {
                if let Ok(id) = i.id.parse::<i64>() {
                    let path: Vec<&str> = items.path(id).iter().map(|n| n.name.as_str()).collect();
                    row["path"] = json!(path.join(" / "));
                }
            }
            row
        })
        .collect();
    Ok(Out::Json(json!({
        "total": total,
        "offset": offset,
        "returned": out.len(),
        "more": offset + out.len() < total,
        "items": out,
    })))
}

async fn get_item(s: &Server, a: &Args) -> ToolResult {
    let (id, xml) = (a.i64("iditem")?, wants_xml(a)?);
    read_reply(director(s).await?.get_item(id).await?, xml)
}

async fn get_item_by_name(s: &Server, a: &Args) -> ToolResult {
    let (name, xml) = (name_arg(a, "name")?, wants_xml(a)?);
    read_reply(director(s).await?.get_item_by_name(name).await?, xml)
}

async fn get_items_by_ids(s: &Server, a: &Args) -> ToolResult {
    let (ids, xml) = (a.list_i64("ids")?, wants_xml(a)?);
    if ids.is_empty() {
        return Err(AreaError::bad_request("argument 'ids' may not be empty"));
    }
    read_reply(director(s).await?.get_multiple_items(&ids, None).await?, xml)
}

async fn item_ids(s: &Server, a: &Args) -> ToolResult {
    let parent = a.i64("idparent")?;
    Ok(Out::Json(json!(ids_under(&director(s).await?, parent).await?)))
}

async fn room_items(s: &Server, a: &Args) -> ToolResult {
    let (id, xml) = (a.i64("idroom")?, wants_xml(a)?);
    read_reply(director(s).await?.get_room_items(id).await?, xml)
}

// ---------------------------------------------------------------------------------------
// read-back helpers

/// Ids of an item and everything under it.
async fn ids_under(d: &Director, parent: i64) -> AreaResult<Vec<i64>> {
    let r = d.get_item_ids(Some(parent)).await?.check()?;
    Ok(r.root
        .iter("id")
        .filter_map(|e| e.text.trim().parse::<i64>().ok())
        .collect())
}

/// The row of one item read from the Director now, `None` when it does not exist.
async fn item_now(d: &Director, id: i64) -> AreaResult<Option<(decode::Item, Element)>> {
    let r = d.get_item(id).await?;
    if r.fault().is_some() {
        return Ok(None);
    }
    let want = id.to_string();
    let row = decode::items_flat(&r.root).into_iter().find(|i| i.id == want);
    Ok(row.map(|row| (row, r.root)))
}

fn kind_word(t: Option<&str>) -> &'static str {
    t.and_then(|t| t.parse::<i64>().ok()).map(item_type_name).unwrap_or("item")
}

/// The parent must exist and be of the right kind, or the Director files the new item in
/// a place Composer cannot show.
async fn need_parent(d: &Director, id: i64, kinds: &[i64], arg: &str) -> AreaResult<decode::Item> {
    let (row, _) = item_now(d, id)
        .await?
        .ok_or_else(|| AreaError::not_found(format!("There is no item {id} (argument '{arg}').")))?;
    let t = row.item_type.as_deref().and_then(|t| t.parse::<i64>().ok());
    if !t.is_some_and(|t| kinds.contains(&t)) {
        let want: Vec<&str> = kinds.iter().map(|k| item_type_name(*k)).collect();
        return Err(AreaError::bad_request(format!(
            "Item {id} '{}' is a {}, but argument '{arg}' needs a {}.",
            row.name,
            kind_word(row.item_type.as_deref()),
            want.join(" or ")
        )));
    }
    Ok(row)
}

async fn added(s: &Server, d: &Director, r: &c4_ctx::c4_core::Response, id: Option<i64>, name: &str, what: &str) -> ToolResult {
    super::items_changed(s);
    let proof = match id {
        None => Proof::no(format!(
            "The Director gave no id for the new {what}, so nothing was added."
        )),
        Some(id) => match item_now(d, id).await? {
            Some((row, _)) if row.name == name => Proof::yes(format!("Item {id} reads back as {what} '{name}'.")),
            Some((row, _)) => Proof::unknown(format!("Item {id} exists but is named '{}', not '{name}'.", row.name)),
            None => Proof::no(format!(
                "The Director answered id {id} for the new {what}, but there is no such item."
            )),
        },
    };
    write_reply(r, id, proof, json!({}))
}

async fn add_site(s: &Server, a: &Args) -> ToolResult {
    let (name, parent) = (name_arg(a, "name")?, a.i64_or("id_project", 1)?);
    let d = director(s).await?;
    need_parent(&d, parent, &[item_type::PROJECT], "id_project").await?;
    if let Some(v) = through(s, "system", "add_location", json!({ "kind": "site", "parent": parent, "name": name })).await? {
        return Ok(Out::Json(v));
    }
    let (r, id) = d.add_site(name, parent, None).await?;
    let r = r.check()?;
    added(s, &d, &r, id, name, "site").await
}

async fn add_building(s: &Server, a: &Args) -> ToolResult {
    let (parent, name) = (a.i64("id_site")?, name_arg(a, "name")?);
    let d = director(s).await?;
    need_parent(&d, parent, &[item_type::SITE], "id_site").await?;
    if let Some(v) = through(s, "system", "add_location", json!({ "kind": "building", "parent": parent, "name": name })).await? {
        return Ok(Out::Json(v));
    }
    let (r, id) = d.add_building(parent, name, None).await?;
    let r = r.check()?;
    added(s, &d, &r, id, name, "building").await
}

async fn add_floor(s: &Server, a: &Args) -> ToolResult {
    let (parent, name) = (a.i64("id_building")?, name_arg(a, "name")?);
    let d = director(s).await?;
    need_parent(&d, parent, &[item_type::BUILDING], "id_building").await?;
    if let Some(v) = through(s, "system", "add_location", json!({ "kind": "floor", "parent": parent, "name": name })).await? {
        return Ok(Out::Json(v));
    }
    let (r, id) = d.add_floor(parent, name, None).await?;
    let r = r.check()?;
    added(s, &d, &r, id, name, "floor").await
}

async fn add_room(s: &Server, a: &Args) -> ToolResult {
    let (parent, name) = (a.i64("id_floor")?, name_arg(a, "name")?);
    let d = director(s).await?;
    need_parent(&d, parent, &[item_type::FLOOR], "id_floor").await?;
    if let Some(v) = through(s, "system", "add_location", json!({ "kind": "room", "parent": parent, "name": name })).await? {
        return Ok(Out::Json(v));
    }
    let (r, id) = d.add_room(parent, name, None).await?;
    let r = r.check()?;
    added(s, &d, &r, id, name, "room").await
}

async fn add_device(s: &Server, a: &Args) -> ToolResult {
    let (parent, name) = (a.i64("id_parent")?, name_arg(a, "name")?);
    let file = match a.opt_str("c4i_name")? {
        Some(f) => f,
        None => a.str("driver_file").map_err(|_| AreaError::bad_request("missing argument 'c4i_name'"))?,
    };
    if file.trim().is_empty() || file.contains('/') || file.contains('\\') {
        return Err(AreaError::bad_request("argument 'c4i_name' must be a plain driver file name"));
    }
    let d = director(s).await?;
    let place = need_parent(&d, parent, &[item_type::ROOM, item_type::FLOOR], "id_parent").await?;
    if place.item_type.as_deref() == Some("8") {
        if let Some(mut v) = through(s, "system", "add_device", json!({ "parent": parent, "name": name, "driver": file.trim(), "install": false })).await? {
            v["new_id"] = v["result"]["deviceId"].clone();
            v["all_new_ids"] = v["result"]["ids"].clone();
            return Ok(Out::Json(v));
        }
    }
    let (r, id) = d.add_device(parent, name, file).await?;
    let r = r.check()?;
    let all = r.added_device_ids();
    super::items_changed(s);
    let proof = match id {
        None => Proof::no(format!(
            "The Director added nothing. It most likely does not have the driver file '{file}': use add_device_smart, which installs it first."
        )),
        Some(id) => match item_now(&d, id).await? {
            Some((row, _)) => Proof::yes(format!("Item {id} reads back as '{}'.", row.name)),
            None => Proof::no(format!("The Director answered id {id}, but there is no such item.")),
        },
    };
    write_reply(&r, id, proof, json!({ "all_new_ids": all }))
}

async fn edit_item_name(s: &Server, a: &Args) -> ToolResult {
    let (id, name) = (a.i64("id_item")?, name_arg(a, "name")?);
    let d = director(s).await?;
    let (before, _) = item_now(&d, id)
        .await?
        .ok_or_else(|| AreaError::not_found(format!("There is no item {id}.")))?;
    let r = d.edit_item_name(id, name).await?.check()?;
    super::items_changed(s);
    let after = item_now(&d, id).await?.map(|(row, _)| row.name).unwrap_or_default();
    let proof = Proof::compare(&format!("The name of item {id}"), &before.name, &after, name);
    write_reply(&r, None, proof, json!({ "old_name": before.name }))
}

async fn edit_item_data(s: &Server, a: &Args) -> ToolResult {
    let (id, data) = (a.i64("id_item")?, a.str("xml_data")?);
    let sent = Element::parse(data)
        .map_err(|e| AreaError::bad_request(format!("argument 'xml_data' is not valid XML: {e}")))?;
    if sent.name != "itemdata" {
        return Err(AreaError::bad_request(
            "argument 'xml_data' must be the whole <itemdata>...</itemdata> element, as get_item returns it",
        ));
    }
    let d = director(s).await?;
    if item_now(&d, id).await?.is_none() {
        return Err(AreaError::not_found(format!("There is no item {id}.")));
    }
    let r = d.edit_item_data(id, data).await?.check()?;
    super::items_changed(s);
    let proof = match item_now(&d, id).await? {
        None => Proof::no(format!("Item {id} cannot be read back after the edit.")),
        Some((_, root)) => match root.iter("itemdata").next() {
            Some(now) if canon(now) == canon(&sent) => Proof::yes(format!("The itemdata of item {id} reads back as sent.")),
            Some(_) => Proof::unknown(format!(
                "The itemdata of item {id} reads back in a different form than was sent. Read get_item and compare the fields you changed."
            )),
            None => Proof::unknown(format!("Item {id} shows no itemdata when read back.")),
        },
    };
    write_reply(&r, None, proof, json!({}))
}

async fn describe_removal(d: &Director, id: i64) -> AreaResult<(decode::Item, usize)> {
    let (row, _) = item_now(d, id)
        .await?
        .ok_or_else(|| AreaError::not_found(format!("There is no item {id}.")))?;
    if id == 1 || row.item_type.as_deref() == Some("1") {
        return Err(AreaError::bad_request(
            "The project root cannot be removed with this tool.",
        ));
    }
    let inside = ids_under(d, id).await.map(|ids| ids.iter().filter(|i| **i != id).count()).unwrap_or(0);
    Ok((row, inside))
}

async fn remove_item_preview(s: &Server, a: &Args) -> ToolResult {
    let id = a.i64("id_item")?;
    let (row, inside) = describe_removal(&director(s).await?, id).await?;
    Ok(Out::Text(format!(
        "This would remove the {} '{}' (item {id}){}, with its programming and connections.",
        kind_word(row.item_type.as_deref()),
        row.name,
        if inside > 0 {
            format!(" and the {inside} items inside it")
        } else {
            String::new()
        }
    )))
}

async fn remove_item(s: &Server, a: &Args) -> ToolResult {
    let id = a.i64("id_item")?;
    let d = director(s).await?;
    let (row, inside) = describe_removal(&d, id).await?;
    // Agents belong to the Agents area, which asks more before it takes one away.
    if row.item_type.as_deref() != Some("9") {
        if let Some(mut v) = through(s, "system", "remove", json!({ "id": id })).await? {
            v["removed"] = json!({ "id": id, "name": row.name, "type": kind_word(row.item_type.as_deref()), "items_inside": inside });
            return Ok(Out::Json(v));
        }
    }
    let r = d.remove_item(id).await?.check()?;
    super::items_changed(s);
    let proof = match item_now(&d, id).await? {
        None => Proof::yes(format!("Item {id} is gone.")),
        Some(_) => Proof::no(format!("The Director accepted the call, but item {id} is still there.")),
    };
    write_reply(
        &r,
        None,
        proof,
        json!({ "removed": { "id": id, "name": row.name, "type": kind_word(row.item_type.as_deref()), "items_inside": inside } }),
    )
}

async fn move_item(s: &Server, a: &Args) -> ToolResult {
    let (id, parent, before) = (a.i64("id_item")?, a.i64("new_parent")?, a.i64_or("id_before", -1)?);
    if id == parent {
        return Err(AreaError::bad_request("An item cannot be moved into itself."));
    }
    let d = director(s).await?;
    if item_now(&d, id).await?.is_none() {
        return Err(AreaError::not_found(format!("There is no item {id}.")));
    }
    if item_now(&d, parent).await?.is_none() {
        return Err(AreaError::not_found(format!("There is no item {parent} (argument 'new_parent').")));
    }
    if ids_under(&d, id).await?.contains(&parent) {
        return Err(AreaError::bad_request("An item cannot be moved under one of its own sub-items."));
    }
    let r = d.move_item(id, parent, before).await?.check()?;
    super::items_changed(s);
    // "Under the new parent" could already have been true before (a move up within the same
    // branch), so the proof is the item's own parent in a fresh read of the tree.
    let now = s.ctx().items_fresh().await?.by_id(id).map(|n| n.parent);
    let proof = match now {
        Some(p) if p == parent => Proof::yes(format!("Item {id} now sits directly under item {parent}.")),
        Some(p) => Proof::no(format!("The Director accepted the call, but item {id} sits under item {p}, not {parent}.")),
        None if ids_under(&d, parent).await?.contains(&id) => Proof::yes(format!("Item {id} is now under item {parent}.")),
        None => Proof::no(format!("The Director accepted the call, but item {id} is not under item {parent}.")),
    };
    write_reply(&r, None, proof, json!({}))
}
