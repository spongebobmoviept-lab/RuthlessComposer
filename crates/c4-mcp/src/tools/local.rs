//! Tools that work on this computer or the local network: the offline project reader,
//! device discovery, the driver library, smart add, full backup and the driver workshop.
//!
//! The driver library, the driver install and the backup belong to the `drivers` and
//! `tools` areas of the native program. The tools here hand the work to those areas when
//! this build has them, and say so plainly when it does not.

use super::{director, name_arg, tool};
use crate::schema::{bool_, int, num, str_};
use crate::{model, sddp, workshop, Out, Server, Tool, ToolResult};
use c4_ctx::{json, AreaError, AreaResult, Args, Value, OpInfo};
use std::time::Duration;

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool!(
            "decode_c4p",
            "offline",
            Local,
            "Read an offline project file",
            "Summarize an OFFLINE .c4p project file (a ZIP) without touching any controller: its events and steps and what its agents hold (scenes, timers, other). The file is treated as untrusted: one member is read by name, nothing is unpacked to disk, nothing in it is run.",
            [str_("path", "Path of the .c4p file on this computer").req()],
            decode_c4p
        ),
        tool!(
            "discover_devices",
            "drivers",
            Local,
            "Find devices on this network",
            "Find Control4-ready devices on the network this computer is on (SDDP) and the driver file each one names for itself. It only asks 'who is there' and listens; nothing on any device changes. discovered_devices is the controller's own list.",
            [num("seconds", "How long to listen, 2 to 30").default(6)],
            discover_devices
        ),
        tool!(
            "find_driver",
            "drivers",
            Local,
            "Search for a driver",
            "Search the driver library on this computer by words (name, model, manufacturer). With online=true also Control4's public online driver database, when this build can reach it.",
            [
                str_("words", "What to look for").req(),
                bool_("online", "Also search the online database").default(true),
            ],
            find_driver
        ),
        tool!(
            "add_device_smart",
            "drivers",
            Write,
            "Add a device, installing its driver if needed",
            "Add a device to a room. If the controller does not have the driver file it is installed first, from the driver library on this computer. The driver may create helper items of its own; they are left in place.",
            [
                int("id_room", "Item id of the room").req(),
                str_("name", "Name of the new device").req(),
                str_("driver_file", "Full driver file name, with .c4i or .c4z").req(),
            ],
            add_device_smart
        ),
        tool!(
            "full_backup",
            "drivers",
            Local,
            "Full backup to this computer",
            "Read-only full backup: the whole project plus every driver file, checksummed and marked complete or INCOMPLETE. It makes no lasting change on the controller: to pack the archive it writes one temporary file there and deletes it after downloading. The backup holds private data of the home and stays on this computer.",
            [
                str_("out_folder", "Kept for compatibility: the native program keeps backups in its own data folder and returns the path"),
                bool_("drivers", "Also save every driver file. Without them the backup is the project only").default(true),
            ],
            full_backup
        ),
        tool!(
            "driver_new",
            "drivers",
            Local,
            "Start a driver",
            "Start our own driver from a working starter (driver.xml, driver.lua, documentation) in a new or empty folder on this computer.",
            [
                str_("folder", "Folder to create the driver in").req(),
                str_("name", "Name of the driver").req(),
                bool_("needs_address", "Give the driver an IP Address property").default(false),
                str_("maker", "Creator and manufacturer written into driver.xml").default("Custom"),
            ],
            driver_new
        ),
        tool!(
            "driver_check",
            "drivers",
            Local,
            "Check a driver",
            "Check a driver folder or .c4z file for mistakes before a controller does: missing fields, files that are pointed to but not there, ids used twice, Lua syntax (when LuaJIT is installed), events fired but not declared, passwords written in the code.",
            [str_("path", "Driver folder or .c4z file").req()],
            driver_check
        ),
        tool!(
            "driver_release",
            "drivers",
            Local,
            "Check and pack a driver",
            "Check a driver folder and pack it into a .c4z next to its files. The version goes up by itself when the contents changed, because a controller only takes an update with a higher number. Refuses to pack a driver that has mistakes.",
            [str_("folder", "Driver folder").req()],
            driver_release
        ),
    ]
}

async fn decode_c4p(_s: &Server, a: &Args) -> ToolResult {
    let path = workshop::expand_home(name_arg(a, "path")?);
    // Unpacking is plain CPU and disk work: keep it off the async threads.
    let res = tokio::task::spawn_blocking(move || model::read_c4p(&path))
        .await
        .map_err(|e| AreaError::internal(format!("reading the file failed: {e}")))??;
    Ok(Out::Json(res))
}

async fn discover_devices(_s: &Server, a: &Args) -> ToolResult {
    let seconds = match a.get("seconds") {
        None => 6.0,
        Some(_) => a.f64("seconds")?,
    }
    .clamp(2.0, 30.0);
    let found = sddp::scan(seconds)
        .await
        .map_err(|e| AreaError::internal(format!("Cannot search the network: {e}")))?;
    Ok(Out::Json(json!({
        "seconds": seconds,
        "total": found.len(),
        "devices": found.iter().map(sddp::Found::to_json).collect::<Vec<_>>(),
        "note": "driver is the file the device names for itself. find_driver looks a driver up by words when a device names none.",
    })))
}

fn not_in_build(what: &str, needs: &str) -> AreaError {
    AreaError::unsupported(format!(
        "{what} is not available in this build of c4-mcp: it needs {needs} of the native program, which was not compiled in."
    ))
}

/// Run an area op for a tool, with the write already confirmed by the tool's own rule.
async fn area(s: &Server, area: &'static str, op: &'static str, args: Value) -> AreaResult {
    s.program().run(area, op, args, s.op_run()).await
}

/// The first of these `(area, op)` pairs this build has.
fn first_op(s: &Server, candidates: &[(&'static str, &'static str)]) -> Option<(&'static str, &'static str, OpInfo)> {
    candidates.iter().find_map(|(a, o)| s.program().find(a, o).ok().map(|(_, info)| (*a, *o, info)))
}

async fn find_driver(s: &Server, a: &Args) -> ToolResult {
    let words = name_arg(a, "words")?.trim().to_string();
    let online = a.bool_or("online", true)?;
    let Some((ar, op, _)) = first_op(s, &[("drivers", "search")]) else {
        return Err(not_in_build("The driver library", "the Drivers area"));
    };
    let library = area(s, ar, op, json!({ "q": words, "size": 50 })).await?;
    let online_part = if !online {
        json!({ "asked": false })
    } else {
        match first_op(s, &[("drivers", "online_search"), ("drivers", "search_online"), ("drivers", "online")]) {
            Some((ar, op, _)) => match area(s, ar, op, json!({ "q": words, "size": 50 })).await {
                Ok(v) => json!({ "asked": true, "result": v }),
                Err(e) => json!({ "asked": true, "error": e.message }),
            },
            None => json!({
                "asked": true,
                "available": false,
                "reason": "This build cannot search Control4's online driver database yet. Only the library on this computer was searched.",
            }),
        }
    };
    Ok(Out::Json(json!({ "library": library, "online": online_part })))
}

async fn add_device_smart(s: &Server, a: &Args) -> ToolResult {
    let (room, name, file) = (a.i64("id_room")?, name_arg(a, "name")?, name_arg(a, "driver_file")?.trim());
    if file.contains('/') || file.contains('\\') {
        return Err(AreaError::bad_request("argument 'driver_file' must be a plain file name"));
    }
    let lower = file.to_ascii_lowercase();
    if !(lower.ends_with(".c4i") || lower.ends_with(".c4z")) {
        return Err(AreaError::bad_request("argument 'driver_file' must be the full file name, ending in .c4i or .c4z"));
    }
    if let Some((ar, op, _)) = first_op(s, &[("drivers", "add_device")]) {
        let made = area(s, ar, op, json!({ "room": room, "name": name, "file": file, "install": true })).await?;
        super::items_changed(s);
        return Ok(Out::Json(json!({ "ok": true, "by": "drivers/add_device", "result": made, "note": super::SAVE_NOTE })));
    }
    // Without the Drivers area nothing here can install a file. A driver the project
    // already uses is on the controller for sure, and then a plain add is enough.
    let d = director(s).await?;
    if d.get_project_c4i(Some(file)).await?.check()?.is_empty() {
        return Err(not_in_build(
            &format!("Installing '{file}' on the controller (the project does not use that driver yet)"),
            "the Drivers area",
        ));
    }
    let (r, id) = d.add_device(room, name, file).await?;
    let r = r.check()?;
    super::items_changed(s);
    let id = id.ok_or_else(|| {
        AreaError::not_confirmed(format!("The controller has '{file}', but would not add the device."))
    })?;
    if d.get_item(id).await?.check()?.is_empty() {
        return Err(AreaError::not_confirmed(format!(
            "The Director answered id {id} for the new device, but there is no such item."
        )));
    }
    Ok(Out::Json(json!({
        "ok": true,
        "verified": true,
        "new_id": id,
        "all_new_ids": r.added_device_ids(),
        "driver": "already there",
        "note": super::SAVE_NOTE,
    })))
}

async fn full_backup(s: &Server, a: &Args) -> ToolResult {
    let asked_folder = a.opt_str("out_folder")?.map(str::to_string);
    let (Some((ar, start, _)), Some((_, status, _))) = (
        first_op(s, &[("tools", "backup_start")]),
        first_op(s, &[("tools", "backup_status")]),
    ) else {
        return Err(not_in_build("The full backup", "the Tools area"));
    };
    let drivers = a.bool_or("drivers", true)?;
    let started = area(s, ar, start, json!({ "drivers": drivers })).await?;
    // The job runs in the Tools area; wait for it here so the answer is the result.
    let patience = s.options().call_timeout.saturating_sub(Duration::from_secs(10));
    let begun = std::time::Instant::now();
    let last = loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let last = area(s, ar, status, json!({})).await?;
        let state = last
            .pointer("/job/state")
            .or_else(|| last.get("state"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if state != "running" {
            break last;
        }
        if begun.elapsed() >= patience {
            return Ok(Out::Json(json!({
                "finished": false,
                "started": started,
                "status": last,
                "note": "The backup is still running. Ask for its state with c4_call { area: 'tools', op: 'backup_status' }.",
            })));
        }
    };
    let mut out = json!({ "finished": true, "status": last });
    if asked_folder.is_some() {
        out["note"] = json!("out_folder was not used: the native program keeps backups in its own data folder (see the folder in the status).");
    }
    Ok(Out::Json(out))
}

async fn driver_new(_s: &Server, a: &Args) -> ToolResult {
    let folder = workshop::expand_home(name_arg(a, "folder")?);
    let name = name_arg(a, "name")?.to_string();
    let address = a.bool_or("needs_address", false)?;
    let maker = a.str_or("maker", "Custom")?.to_string();
    let made = tokio::task::spawn_blocking(move || workshop::new_driver(&folder, &name, &maker, address))
        .await
        .map_err(|e| AreaError::internal(format!("making the driver failed: {e}")))??;
    Ok(Out::Json(json!({
        "folder": made.display().to_string(),
        "files": ["driver.xml", "driver.lua", "www/documentation.html"],
        "next": "Edit driver.lua and driver.xml, then driver_check and driver_release.",
    })))
}

async fn driver_check(_s: &Server, a: &Args) -> ToolResult {
    let path = workshop::expand_home(name_arg(a, "path")?);
    if !path.exists() {
        return Err(AreaError::not_found(format!("There is nothing at {}.", path.display())));
    }
    let (bad, warn, lua_checked) = tokio::task::spawn_blocking(move || workshop::check(&path))
        .await
        .map_err(|e| AreaError::internal(format!("checking the driver failed: {e}")))??;
    Ok(Out::Json(json!({
        "ready": bad.is_empty(),
        "mistakes": bad,
        "worth_a_look": warn,
        "lua_syntax_checked": lua_checked,
        "note": if lua_checked { Value::Null } else { json!("LuaJIT is not installed on this computer, so the Lua syntax was not checked.") },
    })))
}

async fn driver_release(s: &Server, a: &Args) -> ToolResult {
    let folder = workshop::expand_home(name_arg(a, "folder")?);
    if !folder.is_dir() {
        return Err(AreaError::not_found(format!("{} is not a folder.", folder.display())));
    }
    let (file, version, warn) = tokio::task::spawn_blocking(move || -> AreaResult<_> {
        let (bad, warn, _) = workshop::check(&folder)?;
        if !bad.is_empty() {
            return Err(AreaError::conflict(format!("Not released. Fix these first: {}", bad.join("; "))));
        }
        let (file, version) = workshop::pack(&folder)?;
        Ok((file, version, warn))
    })
    .await
    .map_err(|e| AreaError::internal(format!("packing the driver failed: {e}")))??;
    let in_library = first_op(s, &[("drivers", "library_add"), ("drivers", "import")]).is_some();
    Ok(Out::Json(json!({
        "file": file.display().to_string(),
        "version": version,
        "worth_a_look": warn,
        "in_library": false,
        "note": if in_library {
            "Packed. Add the file to the driver library with c4_call (drivers area) to use it with add_device_smart."
        } else {
            "Packed. This build cannot file it in the driver library by itself: add the folder that holds the .c4z to the library folders (c4_call drivers/folder_add) to use it with add_device_smart."
        },
    })))
}
