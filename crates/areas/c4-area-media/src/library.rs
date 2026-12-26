//! Media devices, the scanning schedule and the stored media lists.

use crate::model::{self, classify, device_row, proxy_stem, DeviceData, Group};
use crate::room;
use c4_ctx::c4_core::{decode, item_type, Element};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};

/// The driver file real Composer needs in the project before it offers playlists
/// (`NavigationPanel.AddDevice`: `ConfigDataFile == "MyMusic.c4z"`).
const PLAYLIST_DRIVER: &str = "MyMusic.c4z";

/// Op `overview`: rooms, media devices by group and the media agents. Costs the Director
/// nothing beyond the cached project tree.
pub async fn overview(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let devices = model::media_devices(&items);
    let data = DeviceData::new(&items);
    let rows: Vec<Value> = devices
        .iter()
        .map(|n| {
            let mut row = device_row(&items, n);
            let (part_of, bands) = model::hangs(&items, &data, n);
            row["part_of"] = json!(part_of);
            row["bands"] = json!(bands);
            row
        })
        .collect();

    let groups: Vec<Value> = Group::ALL
        .iter()
        .map(|g| {
            let count = devices
                .iter()
                .filter(|n| n.driver_file.as_deref().and_then(classify).map(|c| c.0) == Some(*g))
                .count();
            json!({ "key": g.key(), "label": g.label(), "count": count })
        })
        .collect();

    let rooms: Vec<Value> = items
        .rooms()
        .into_iter()
        .map(|r| {
            let in_room = devices
                .iter()
                .filter(|n| model::room_of(&items, n.id).map(|x| x.id) == Some(r.id))
                .count();
            json!({
                "id": r.id,
                "name": r.name,
                "location": model::location_of(&items, r.id),
                "devices": in_room,
            })
        })
        .collect();

    let playlist_driver = items
        .all()
        .into_iter()
        .find(|n| n.driver_file.as_deref().map(|f| f.eq_ignore_ascii_case(PLAYLIST_DRIVER)).unwrap_or(false));
    let recent = model::agent_by_proxy(&items, "recentlyplayed-agent", "Recently Played Manager");
    let sessions = model::agent_by_file(&items, "control4_agent_media_sessions.c4i");
    let project = items.of_type(item_type::PROJECT).first().map(|p| p.name.clone());

    Ok(json!({
        "project": project,
        "rooms": rooms,
        "groups": groups,
        "devices": rows,
        "agents": {
            "recently_played": recent.map(|a| json!({ "id": a.id, "name": a.name })),
            "media_sessions": sessions.map(|a| json!({ "id": a.id, "name": a.name })),
        },
        "playlists": {
            "supported": playlist_driver.is_some(),
            "driver": playlist_driver.map(|d| json!({ "id": d.id, "name": d.name })),
            "reason": if playlist_driver.is_some() { Value::Null } else {
                json!("Playlists need the My Music driver in the project.")
            },
        },
    }))
}

fn simple_children(e: Option<&Element>) -> Vec<Value> {
    e.map(|caps| {
        caps.children
            .iter()
            .filter(|c| c.name != "UI" && c.name != "navigator_display_option")
            .map(|c| {
                if c.children.is_empty() {
                    json!({ "name": c.name, "value": c.text_trim() })
                } else {
                    json!({ "name": c.name, "value": format!("{} entries", c.children.len()) })
                }
            })
            .collect()
    })
    .unwrap_or_default()
}

fn connections(dd: Option<&Element>) -> Vec<Value> {
    let Some(list) = dd.and_then(|d| d.child("connections")) else { return Vec::new() };
    list.children_named("connection")
        .map(|c| {
            let truthy = |n: &str| c.child_text(n).map(|t| t.trim().eq_ignore_ascii_case("true")).unwrap_or(false);
            json!({
                "id": c.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()),
                "name": c.child_text("connectionname").unwrap_or("").trim(),
                "direction": if truthy("consumer") { "Input" } else { "Output" },
                "classes": c.iter("classname").map(|n| n.text_trim().to_string()).collect::<Vec<_>>(),
                "hidden": truthy("hidden"),
            })
        })
        .collect()
}

fn named_list(dd: Option<&Element>, list: &str, item: &str) -> Vec<Value> {
    let Some(l) = dd.and_then(|d| d.child(list)) else { return Vec::new() };
    l.children_named(item)
        .map(|c| {
            json!({
                "id": c.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()),
                "name": c.child_text("name").map(str::trim),
                "description": c.child_text("description").map(str::trim),
            })
        })
        .collect()
}

/// Op `device`: one media device, read from the project tree, with the rooms that can use
/// it (from the cached room table) and how it is wired (`GetBindingsByDevice`).
pub async fn device(ctx: &Ctx, id: i64) -> AreaResult {
    let items = ctx.items().await?;
    let node = items
        .by_id(id)
        .ok_or_else(|| AreaError::not_found(format!("There is no item {id} in this project.")))?;
    let data = DeviceData::new(&items);
    let dd = data.of(&items, node);
    let driver = model::driver_of(&items, node);
    let driver_dd = driver.and_then(|d| data.of(&items, d));
    let text = |e: Option<&Element>, n: &str| e.and_then(|d| d.child_text(n)).map(|t| t.trim().to_string());

    let d = ctx.director().await?;
    let bindings = decode::bindings(&d.get_bindings_by_device(id).await?.check()?.root);
    // Every connection, also what is free: the table of the page is Composer's.
    let points: Vec<Value> = bindings
        .iter()
        .map(|b| {
            json!({
                "name": b.name,
                "type": match b.binding_type { 1 => "Control", 5 => "Video", 6 => "Audio", 7 => "Room", _ => "" },
                "direction": if b.provider { "Output" } else { "Input" },
                "class": b.bound.first().and_then(|e| e.classes.first().cloned())
                    .or_else(|| b.classes.first().map(|c| c.class.clone())),
                "to": b.bound.iter().map(|e| {
                    let mut row = model::item_ref(&items, e.device_id);
                    row["binding"] = json!(e.name);
                    row
                }).collect::<Vec<_>>(),
            })
        })
        .collect();
    let wired: Vec<&Value> = points.iter().filter(|p| p["to"].as_array().is_some_and(|t| !t.is_empty())).collect();

    let matrix = room::matrix(ctx, false).await?;
    let used_by: Vec<Value> = matrix["sources"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["id"] == json!(id)))
        .and_then(|s| s["rooms"].as_object())
        .map(|rooms| {
            rooms
                .iter()
                .filter_map(|(room_id, cell)| {
                    let rid = room_id.parse::<i64>().ok()?;
                    let mut row = model::item_ref(&items, rid);
                    row["listen"] = cell["listen"].clone();
                    row["watch"] = cell["watch"].clone();
                    Some(row)
                })
                .collect()
        })
        .unwrap_or_default();

    let mut row = device_row(&items, node);
    row["type"] = json!(c4_ctx::item_type_name(node.item_type));
    row["proxy_file"] = json!(node.driver_file);
    row["driver_info"] = json!({
        "name": text(driver_dd, "name"),
        "manufacturer": text(driver_dd, "manufacturer"),
        "model": text(driver_dd, "model"),
        "creator": text(driver_dd, "creator"),
        "version": text(driver_dd, "version"),
        "modified": text(driver_dd, "modified"),
        "control": text(driver_dd, "control"),
    });
    row["capabilities"] = json!(simple_children(dd.and_then(|d| d.child("capabilities"))));
    row["connections"] = json!(connections(dd));
    row["commands"] = json!(named_list(dd, "commands", "command"));
    row["events"] = json!(named_list(dd, "events", "event"));
    row["wired"] = json!(wired);
    row["points"] = json!(points);
    row["used_by"] = json!(used_by);
    Ok(row)
}

/// Op `scan`: the media scanning set-up.
///
/// `GetScanSchedule` (no params) is what Composer sends when its Media view opens; it is in
/// `coverage/wire-dictionary.json`. On the lab it answers an empty reply, which Composer
/// shows as "Never". The shape of a reply that holds a schedule has not been seen, so it is
/// passed on as it comes. `GetVersionInfo` names the file scanner and the media manager.
/// `scanner` is false on a controller that has no media scanner.
pub async fn scan(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let d = ctx.director().await?;
    // A virtual controller has no media scanner and does not know the question (sealed 4.3.0).
    let (scanner, schedule) = match ctx.call("GetScanSchedule", &[]).await {
        Ok(reply) => (true, reply.body().map(|b| b.to_json())),
        Err(e) if e.message.contains("Unknown or invalid method") => (false, None),
        Err(e) => return Err(e),
    };
    let versions: Vec<Value> = decode::versions(&d.version_info().await?.check()?.root)
        .into_iter()
        .filter(|v| matches!(v.name.as_str(), "FileScanner" | "MediaManager"))
        .map(|v| json!({ "name": v.name, "version": v.version, "built": v.builddate }))
        .collect();
    let storage: Vec<Value> = model::media_devices(&items)
        .into_iter()
        .filter(|n| {
            let stem = n.driver_file.as_deref().map(proxy_stem).unwrap_or("").to_ascii_lowercase();
            stem.contains("mediastorage")
        })
        .map(|n| device_row(&items, n))
        .collect();
    Ok(json!({
        "scanner": scanner,
        "schedule": schedule,
        "schedule_set": schedule.is_some(),
        "storage": storage,
        "versions": versions,
    }))
}

/// The lists of a room's stored and broadcast media, as `(key, label, command, type)`.
const LISTS: [(&str, &str, &str, &str); 4] = [
    ("albums", "Albums", "GET_AUDIO_MEDIA", "ALBUM"),
    ("movies", "Movies", "GET_VIDEO_MEDIA", "MOVIE"),
    ("stations", "Stations", "GET_AUDIO_MEDIA", "BROADCAST_AUDIO"),
    ("channels", "Channels", "GET_VIDEO_MEDIA", "BROADCAST_VIDEO"),
];

/// Op `library`: the stored and broadcast media a room can reach.
///
/// `GET_AUDIO_MEDIA` and `GET_VIDEO_MEDIA` with a `type` parameter are room commands of
/// Composer's own screens (`coverage/device-commands.json`, screen `roomdevice`). The type
/// words are the ones Composer's Media view uses for its lists.
///
/// Confirmed live on the lab (Director 3.4.2), read-only: a room with sources answers
/// `ALBUM` with `<media><albums/></media>`, `MOVIE` with `<media><movies/></media>`, and
/// both broadcast types with `<media><broadcasts/></media>`; a type it does not know
/// (`SONG`, a nonsense word) gets a bare `<media/>`, and so does a room with no sources.
/// So the types are understood. Entries were seen on a sealed 4.3.0 (2026-12-23) and are passed on as they come.
pub async fn library(ctx: &Ctx, room_id: i64) -> AreaResult {
    let items = ctx.items().await?;
    match items.by_id(room_id) {
        Some(n) if n.item_type == item_type::ROOM => {}
        _ => return Err(AreaError::not_found(format!("There is no room {room_id} in this project."))),
    }
    let d = ctx.director().await?;
    let mut lists = Vec::new();
    for (key, label, command, kind) in LISTS {
        let r = d.device_request(room_id, command, &[("type", kind)]).await?.check()?;
        let (understood, rows) = media_rows(&r.root);
        let raw: String = r.body_raw().chars().take(4000).collect();
        lists.push(json!({
            "key": key, "label": label, "command": command, "type": kind,
            "understood": understood, "rows": rows, "raw": raw,
        }));
    }
    Ok(json!({ "room": room_id, "lists": lists }))
}

/// `<media><albums>..</albums></media>` -> (the room named a list, its entries as JSON).
pub fn media_rows(root: &Element) -> (bool, Vec<Value>) {
    match root.iter("media").next().and_then(|m| m.children.first()) {
        Some(list) => (true, list.children.iter().map(|c| c.to_json()).collect()),
        None => (false, Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_lists_are_read() {
        let named = Element::parse("<c4soap name=\"SendToDevice\" result=\"1\"><media><albums/></media></c4soap>").unwrap();
        assert_eq!(media_rows(&named), (true, vec![]));
        let bare = Element::parse("<c4soap name=\"SendToDevice\" result=\"1\"><media/></c4soap>").unwrap();
        assert_eq!(media_rows(&bare), (false, vec![]));
        let rows = Element::parse(
            "<c4soap name=\"SendToDevice\" result=\"1\"><media><albums><album><id>7</id></album></albums></media></c4soap>",
        )
        .unwrap();
        let (ok, list) = media_rows(&rows);
        assert!(ok);
        assert_eq!(list.len(), 1);
    }
}
