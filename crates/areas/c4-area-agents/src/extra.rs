//! The agents besides lighting, scheduler, timers and variables: adding and removing agents,
//! Macros, Custom Buttons, Backup, History, Identity, Media Sessions, Communication, Access,
//! Screen Saver, UI Configuration, Driver Update. And what the other agent files share: [`send`],
//! [`ask`], [`find`].
//!
//! Command and parameter names are the ones of Composer's own setup screens, sent on the
//! agent-request channel. The records and answers are measured on the real software (4.3.0 and
//! 3.4.2): `native/FACTS-TESTED-AGENTS.md`. Never send what stands in its part 3.
//!
//! Every write is read back.

use crate::generic::xml_sections;
use crate::state::{agent_failure, agent_item, child_i64, driver_base, is_system_agent, truthy, Names};
use c4_ctx::c4_core::{decode, item_type};
use c4_ctx::c4_core::xml::{esc, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// Agents that come with the controller software: file, name, what it is for. The controller goes
/// by the exact name and ignores the file (F2).
pub const KNOWN: &[(&str, &str, &str)] = &[
    ("control4_agent_access.c4i", "Access", "Codes and locks for parts of the touch screens"),
    ("control4_agent_adv_lighting.c4i", "Advanced Lighting", "Lighting scenes: several lights set together, started by a button, a script or a screen"),
    ("control4_agent_announcements.c4i", "Announcements", "A sound in rooms and words on screens, started by a script"),
    ("control4_agent_backup.c4i", "Backup", "Automatic project backups"),
    ("control4_agent_videointercom.c4i", "Communication", "Intercom between touch screens, door stations and phones"),
    ("control4_agent_custombuttons.c4i", "Custom Buttons", "Menus of your own buttons, in the app and on touch screens"),
    ("control4_agent_driverupdate.c4i", "Driver Update", "Keeps downloaded drivers up to date"),
    ("control4_agent_emailnotification.c4i", "Email Notification", "Emails sent by a script"),
    ("control4_agent_services.c4i", "Guest Services", "A menu of services for guests"),
    ("control4_agent_history.c4i", "History", "A record of what happened in the system"),
    ("control4_agent_identity.c4i", "Identity", "The users of the system and their favorites"),
    ("control4_agent_macros.c4i", "Macros", "One script with a name, run from many places"),
    ("control4_agent_audioscenes.c4i", "Media Scenes", "Groups of rooms that play together"),
    ("control4_agent_media_sessions.c4i", "Media Sessions", "What plays where, and the volume limit of a group"),
    ("control4_agent_navigation.c4i", "Navigation", "Show a page on a touch screen from programming"),
    ("control4_agent_notification.c4i", "Push Notification", "Messages to the owner's phones, sent by a script"),
    ("control4_agent_remoteaccess.c4i", "Remote Access", "The connection to the Control4 servers"),
    ("control4_agent_scheduler.c4i", "Scheduler", "Runs a script at a time of day, or at sunrise or sunset"),
    ("control4_agent_screensaver.c4i", "Screen Saver", "Photos on idle screens"),
    ("control4_agent_diagnostics.c4i", "System Diagnostics", "Trouble reports to Control4"),
    ("control4_agent_timer.c4i", "Timer", "Counts down, then runs a script. Scripts start and stop it"),
    ("control4_agent_uiconfiguration.c4i", "UI Configuration", "The screen savers, the logo and the favorites of the touch screens"),
    ("control4_agent_wakeup_goodnight.c4i", "Wake/Sleep", "Wake a room in the morning and let it fall asleep"),
];
/// What an agent is for, in one line. Variables come with the controller and are not in [`KNOWN`]. Empty for one that is not known.
pub fn about(driver: &str, name: &str) -> &'static str {
    let base = driver_base(driver);
    match KNOWN.iter().find(|k| !base.is_empty() && base.contains(&driver_base(k.0)) || base.is_empty() && k.1 == name) { Some(k) => k.2, None if name == "Variables" => "Values of your own that scripts read and set", None => "" }
}
/// What to know before an agent is removed.
pub fn leaving(ctx: &Ctx, base: &str) -> Option<&'static str> { KNOWN.iter().find(|k| driver_base(k.0) == base).and_then(|k| warning(k.1, false, os3(ctx))) }
/// What to know before adding or removing one of them: what the Director does otherwise is stop (F2).
pub fn warning(name: &str, adding: bool, os3: bool) -> Option<&'static str> {
    Some(match (name, adding) {
        ("History", true) => "If History was removed since the controller last started, restart the controller first. Added back without a restart, it stops the controller until somebody restarts it.",
        ("History", false) => "To add History again later, restart the controller first. Added back without a restart, it stops the controller.",
        ("Communication", false) if os3 => "On this version, removing Communication makes the controller restart. The house does not react until it is back.",
        _ => return None,
    })
}
pub(crate) fn os3(ctx: &Ctx) -> bool { ctx.status()["director"]["version"].as_str().is_some_and(|v| v.starts_with('3')) }

pub(crate) async fn send(ctx: &Ctx, agent: i64, command: &str, params: &[(&str, &str)]) -> AreaResult<Element> {
    let d = ctx.director().await?;
    let r = d.agent_request(agent, command, params).await?.check()?;
    match agent_failure(&r.root) {
        Some(why) => Err(AreaError::fault(command, why)),
        None => Ok(r.root),
    }
}
/// Sends, and waits for what the agent says about it a moment later: the first notice with one of
/// these names. `None`: it said nothing.
pub(crate) async fn ask(ctx: &Ctx, agent: i64, command: &str, params: &[(&str, &str)], names: &[&str]) -> AreaResult<(Element, Option<Element>)> {
    let mut rx = ctx.events();
    let answer = send(ctx, agent, command, params).await?;
    let end = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match tokio::time::timeout_at(end, rx.recv()).await {
            Ok(Ok(e)) if e.name == "OnDataToUI" && e.device_id() == Some(agent) => if let Some(n) = notice(&e.root).filter(|n| names.contains(&n.name.as_str())) { return Ok((answer, Some(n))) },
            Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            _ => return Ok((answer, None)),
        }
    }
}
fn notice(root: &Element) -> Option<Element> {
    let data = root.children.iter().find(|p| p.attr("name") == Some("data"))?;
    data.children.first().cloned().or_else(|| Element::parse(data.text.trim()).ok())
}
/// A read that some versions do not know: nothing instead of an error.
pub(crate) async fn try_send(ctx: &Ctx, agent: i64, command: &str) -> AreaResult<Element> {
    match send(ctx, agent, command, &[]).await {
        Err(e) if e.code == "fault" => Ok(Element::new("none")),
        r => r,
    }
}
pub(crate) fn changed(ctx: &Ctx) {
    ctx.invalidate("agents:item:");
    ctx.invalidate("programming:agents");
    ctx.emit(crate::KEY, "changed", json!({}));
}
/// The agent whose driver file contains `part`.
pub(crate) async fn find(ctx: &Ctx, part: &str, label: &str) -> AreaResult<i64> {
    let items = ctx.items().await?;
    items
        .of_type(item_type::AGENT)
        .iter()
        .find(|n| driver_base(n.driver_file.as_deref().unwrap_or("")).contains(part))
        .map(|n| n.id)
        .ok_or_else(|| AreaError::not_found(format!("This project has no {label} agent. Add it first.")))
}
pub(crate) fn named<'a>(args: &'a Args, what: &str) -> AreaResult<&'a str> {
    let n = args.str("name")?.trim();
    if n.is_empty() { Err(AreaError::bad_request(format!("{what} needs a name."))) } else { Ok(n) }
}
pub(crate) fn text(e: &Element, path: &str) -> String { e.find_text(path).unwrap_or("").trim().to_string() }
pub(crate) fn first<'a>(e: &'a Element, tag: &str) -> &'a str { e.descendants().find(|x| x.name == tag).map(|x| x.text.trim()).unwrap_or("") }
pub(crate) fn flag(on: bool) -> &'static str { if on { "True" } else { "False" } }
pub(crate) fn lost(what: &str) -> AreaError { AreaError::not_confirmed(format!("The controller accepted it, but {what}.")) }

// ------------------------------------------------------------------ the project's agents

/// `known`: what can be added without a download, and what is there already.
pub async fn known(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let have: Vec<(String, String)> = items.of_type(item_type::AGENT).iter().map(|n| (driver_base(n.driver_file.as_deref().unwrap_or("")), n.name.clone())).collect();
    let old = os3(ctx);
    let rows: Vec<Value> = KNOWN.iter().filter(|k| old || k.1 != "Communication").map(|(file, name, about)| {
        let inside = have.iter().any(|(f, n)| *f == driver_base(file) || n == name);
        json!({ "file": file, "name": name, "about": about, "in_project": inside, "warning": warning(name, true, old) })
    }).collect();
    Ok(json!({ "agents": rows }))
}

/// `agent_add`: `AddItem` of type 9 with the agent's driver file, then read back. The controller
/// answers with an id even when it does not have the file, so only the item itself is proof.
pub async fn add(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = named(args, "The agent")?;
    let file = args.str("file")?.trim();
    let low = file.to_ascii_lowercase();
    if !(low.ends_with(".c4i") || low.ends_with(".c4z")) || file.contains(['/', '\\', '<', '&']) {
        return Err(AreaError::bad_request("Give the agent's driver file, ending in .c4i or .c4z."));
    }
    // For the agents that come with the controller only the exact name counts, not the file.
    let ours = KNOWN.iter().find(|k| driver_base(k.0) == driver_base(file));
    let name = ours.map(|k| k.1).unwrap_or(name);
    if low.ends_with(".c4i") && ours.is_none() { return Err(AreaError::bad_request(format!("The controller has no agent {file}. See known for the ones it has."))) }
    let items = ctx.items_fresh().await?;
    if let Some(n) = items.of_type(item_type::AGENT).iter().find(|n| driver_base(n.driver_file.as_deref().unwrap_or("")) == driver_base(file) || n.name.eq_ignore_ascii_case(name)) {
        return Err(AreaError::conflict(format!("{} is already in the project.", n.name)));
    }
    if let Some(w) = warning(name, true, os3(ctx)).filter(|_| ours.is_some()) {
        if !args.bool_or("confirm", false)? { return Err(AreaError::conflict(format!("{w} Send confirm: true to add it."))) }
    }
    let before: std::collections::HashSet<i64> = items.all().iter().map(|n| n.id).collect();
    let root = items.of_type(item_type::PROJECT).first().map(|n| n.id).unwrap_or(1);
    let xml = format!("<item><itemdata><config_data_file>{}</config_data_file><large_image>devices_lg\\c4.gif</large_image><small_image>devices_sm\\c4.gif</small_image></itemdata></item>", esc(file));
    let d = ctx.director().await?;
    // A late answer is not a failure: the project is read either way.
    let answer = d.add_agent_item(root, name, &xml).await;
    ctx.invalidate_items();
    let after = ctx.items_fresh().await?;
    let new = after.of_type(item_type::AGENT).iter().find(|n| !before.contains(&n.id) && n.name == name).map(|n| n.id);
    match (new, answer) {
        (Some(id), _) => {
            changed(ctx);
            let made: Vec<Value> = after.all().iter().filter(|n| !before.contains(&n.id) && n.id != id).map(|n| json!({ "id": n.id, "name": n.name })).collect();
            // Taking History away again and doing it once more would stop the controller.
            let undo = if warning(name, true, os3(ctx)).is_some() || warning(name, false, os3(ctx)).is_some() { json!([]) } else { json!([{ "op": "agent_remove", "args": { "id": id, "confirm": true } }]) };
            Ok(json!({ "id": id, "name": name, "file": file, "also_added": made, "undo": undo, "no_undo": "taking this agent away again would stop the controller" }))
        }
        (None, Err(e)) => Err(e.into()),
        (None, Ok((r, _))) => { r.check()?; Err(AreaError::not_confirmed(if ours.is_some() { format!("The agent was not added. This controller does not have {name}.") } else { format!("The agent was not added. This controller probably does not have {file}. Put the file on it first.") })) }
    }
}

/// Agents every project has from the start, and the controller's own: they are never removed.
pub fn stays(name: &str, driver: &str) -> bool {
    const CORE: &[&str] = &["Color", "Data Analytics Agent", "Daylight", "Identity", "Media Sessions", "Navigation", "Recently Played Manager", "Scheduler", "UI Configuration", "Voice Coordinator"];
    const FILES: &[&str] = &["agent_color", "agent_daylight", "agent_voicecoordinator", "agent_identity", "agent_media_sessions", "agent_navigation", "agent_scheduler", "agent_uiconfiguration"];
    is_system_agent(driver) || CORE.contains(&name) || FILES.iter().any(|f| driver.contains(f))
}
/// `agent_remove`: `RemoveItem`, then read back. Agents the controller itself needs are refused.
pub async fn remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let items = ctx.items_fresh().await?;
    let node = items.by_id(id).ok_or_else(|| AreaError::not_found(format!("There is no agent {id}.")))?;
    if node.item_type != item_type::AGENT { return Err(AreaError::bad_request(format!("{} is not an agent.", node.name))) }
    let name = node.name.clone();
    let base = driver_base(node.driver_file.as_deref().unwrap_or(""));
    if stays(&name, &base) {
        return Err(AreaError::conflict(format!("{name} belongs to the controller and stays.")));
    }
    let warn = leaving(ctx, &base);
    if !args.bool_or("confirm", false)? {
        return Err(AreaError::conflict(format!("This removes {name} with everything set up in it. The controller also takes every line that uses it out of all scripts, and the scripts on its own events never run again. {}Send confirm: true to do it.", warn.map(|w| format!("{w} ")).unwrap_or_default())));
    }
    let d = ctx.director().await?;
    d.remove_item(id).await?.check()?;
    ctx.invalidate_items();
    changed(ctx);
    if ctx.items_fresh().await?.by_id(id).is_some() { return Err(lost("the agent is still in the project")) }
    Ok(json!({ "id": id, "name": name, "removed": true, "note": warn }))
}

// ------------------------------------------------------------------ Macros

async fn macro_list(ctx: &Ctx, agent: i64) -> AreaResult<Vec<(i64, String)>> {
    let r = send(ctx, agent, "GET_MACROS", &[]).await?;
    Ok(r.iter("macro").filter_map(|m| Some((child_i64(m, "id")?, text(m, "name")))).collect())
}
pub async fn macros(ctx: &Ctx) -> AreaResult {
    let agent = find(ctx, "agent_macros", "Macros").await?;
    let list: Vec<Value> = macro_list(ctx, agent).await?.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
    Ok(json!({ "agent_id": agent, "macros": list }))
}
pub async fn macro_add(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = named(args, "A macro")?;
    let agent = find(ctx, "agent_macros", "Macros").await?;
    let before = macro_list(ctx, agent).await?;
    if before.iter().any(|(_, n)| n.eq_ignore_ascii_case(name)) { return Err(AreaError::conflict(format!("There is already a macro called \"{name}\"."))) }
    send(ctx, agent, "ADD_MACRO", &[("name", name)]).await?;
    changed(ctx);
    match macro_list(ctx, agent).await?.into_iter().find(|(id, n)| n == name && !before.iter().any(|(b, _)| b == id)) {
        Some((id, name)) => Ok(json!({ "agent_id": agent, "id": id, "name": name, "undo": [{ "op": "macro_delete", "args": { "id": id } }] })),
        None => Err(lost("the macro is not in the list")),
    }
}
pub async fn macro_delete(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = find(ctx, "agent_macros", "Macros").await?;
    let name = macro_list(ctx, agent).await?.into_iter().find(|(m, _)| *m == id).ok_or_else(|| AreaError::not_found(format!("There is no macro {id}.")))?.1;
    let kept = crate::back::keep(ctx, "macro", agent, id, &name, json!({ "name": name }), vec![]).await;
    send(ctx, agent, "DELETE_MACRO", &[("id", &id.to_string())]).await?;
    changed(ctx);
    if macro_list(ctx, agent).await?.iter().any(|(m, _)| *m == id) { return Err(lost("the macro is still there")) }
    Ok(kept.answer(ctx, json!({ "id": id, "deleted": true })).await)
}
pub async fn macro_run(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = find(ctx, "agent_macros", "Macros").await?;
    if !macro_list(ctx, agent).await?.iter().any(|(m, _)| *m == id) { return Err(AreaError::not_found(format!("There is no macro {id}."))) }
    send(ctx, agent, "EXECUTE_MACRO", &[("id", &id.to_string())]).await?;
    Ok(json!({ "id": id, "sent": true, "note": "The controller does not report what the macro did." }))
}

// ------------------------------------------------------------------ Custom Buttons

const BUTTONS: usize = 6;
fn screen_json(s: &Element, names: &Names) -> Value {
    let room = s.attr("roomid").and_then(|r| r.trim().parse::<i64>().ok()).unwrap_or(0);
    let mut buttons: Vec<Value> = s.find_all("buttons/button").into_iter().map(|b| {
        let slot = text(b, "title").trim_start_matches("button").parse::<i64>().unwrap_or(0);
        json!({ "id": child_i64(b, "id"), "slot": slot, "name": text(b, "name") })
    }).collect();
    buttons.sort_by_key(|b| b["slot"].as_i64());
    json!({ "id": child_i64(s, "id"), "room_id": room, "room": if room == 0 { "Every room".to_string() } else { names.label(room) }, "name": text(s, "name"), "buttons": buttons })
}
async fn screens(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Element>> { Ok(send(ctx, agent, "GET_ALL_SCREENS", &[]).await?.iter("screen").cloned().collect()) }
fn room_of(s: &Element) -> i64 { s.attr("roomid").and_then(|r| r.trim().parse().ok()).unwrap_or(0) }
pub async fn button_screens(ctx: &Ctx) -> AreaResult {
    let agent = find(ctx, "agent_custombuttons", "Custom Buttons").await?;
    let names = Names::load(ctx).await?;
    let list: Vec<Value> = screens(ctx, agent).await?.iter().map(|s| screen_json(s, &names)).collect();
    let mut rooms: Vec<Value> = ctx.items().await?.rooms().iter().map(|r| json!({ "id": r.id, "name": r.name })).collect();
    rooms.sort_by_key(|r| r["name"].as_str().unwrap_or("").to_lowercase());
    Ok(json!({ "agent_id": agent, "screens": list, "rooms": rooms, "buttons_per_screen": BUTTONS }))
}
/// The names by place, `""` for an empty place.
fn button_names(args: &Args) -> AreaResult<Vec<String>> {
    let v = args.value("buttons")?.as_array().cloned().ok_or_else(|| AreaError::bad_request("buttons is a list of names."))?;
    let v: Vec<String> = v.iter().map(|b| b.as_str().unwrap_or("").trim().to_string()).collect();
    if v.len() > BUTTONS { return Err(AreaError::bad_request("A screen has six buttons at most.")) }
    if v.iter().all(String::is_empty) { return Err(AreaError::bad_request("Give at least one button a name.")) }
    Ok(v)
}
/// The first button id of a screen, as Composer numbers them: room, screen, place * 2.
fn button_id(room: i64, screen: i64, place: usize) -> i64 { room * 1000 + screen * 100 + 2 * (place as i64 + 1) }
/// A number for a new screen. The agent does not give one: a screen sent with id 0 is stored as 0
/// without its buttons (seen on the lab). Button ids are the event numbers of the programming, so
/// they must not meet the ones of any other screen.
fn free_screen_id(all: &[Element], room: i64) -> i64 {
    let used: std::collections::HashSet<i64> = all.iter().flat_map(|s| s.find_all("buttons/button")).filter_map(|b| child_i64(b, "id")).collect();
    (1..).find(|id| !all.iter().any(|s| child_i64(s, "id") == Some(*id)) && (0..BUTTONS).all(|p| !used.contains(&button_id(room, *id, p)))).unwrap_or(1)
}
/// The screen as the agent stores it; `old` gives the buttons that exist their ids back.
pub fn screen_xml(room: i64, id: i64, name: &str, buttons: &[String], old: Option<&Element>) -> String {
    let id_of = |title: &str| old.and_then(|o| o.find_all("buttons/button").into_iter().find(|b| text(b, "title") == title).and_then(|b| child_i64(b, "id")));
    let b: String = buttons.iter().enumerate().filter(|(_, n)| !n.is_empty()).map(|(i, n)| {
        let title = format!("button{}", i + 1);
        format!("<button><id>{}</id><name>{}</name><title>{title}</title></button>", id_of(&title).unwrap_or_else(|| button_id(room, id, i)), esc(n))
    }).collect();
    format!("<screen roomid=\"{room}\"><id>{id}</id><name>{}</name><buttons>{b}</buttons></screen>", esc(name))
}
fn screen_is(s: &Element, name: &str, buttons: &[String]) -> bool {
    let have = |i: usize| s.find_all("buttons/button").into_iter().find(|b| text(b, "title") == format!("button{}", i + 1)).map(|b| text(b, "name")).unwrap_or_default();
    text(s, "name") == name && (0..BUTTONS).all(|i| have(i) == buttons.get(i).cloned().unwrap_or_default())
}
/// The names of all its places; empty: no button there.
fn names_on(s: &Element) -> Vec<String> {
    let mut buttons = vec![String::new(); BUTTONS];
    for b in s.find_all("buttons/button") { if let Some(at) = text(b, "title").trim_start_matches("button").parse::<usize>().ok().filter(|n| (1..=BUTTONS).contains(n)) { buttons[at - 1] = text(b, "name") } }
    buttons
}
pub async fn button_screen_add(ctx: &Ctx, args: &Args) -> AreaResult {
    let (room, name, buttons) = (args.i64_or("room_id", 0)?, named(args, "A screen")?, button_names(args)?);
    let agent = find(ctx, "agent_custombuttons", "Custom Buttons").await?;
    if room != 0 && !ctx.items().await?.rooms().iter().any(|r| r.id == room) { return Err(AreaError::not_found(format!("There is no room {room}."))) }
    let id = free_screen_id(&screens(ctx, agent).await?, room);
    send(ctx, agent, "ADD_SCREEN", &[("SCREEN_XML", &screen_xml(room, id, name, &buttons, None))]).await?;
    changed(ctx);
    let names = Names::load(ctx).await?;
    match one_screen(ctx, agent, room, id).await? {
        Some(s) if screen_is(&s, name, &buttons) => { let mut v = screen_json(&s, &names); v["undo"] = json!([{ "op": "button_screen_remove", "args": { "room_id": room, "id": id } }]); Ok(v) }
        Some(s) => Err(lost("the screen was stored differently").with_detail(screen_json(&s, &names))),
        None => Err(lost("the new screen is not there")),
    }
}
async fn one_screen(ctx: &Ctx, agent: i64, room: i64, id: i64) -> AreaResult<Option<Element>> { Ok(screens(ctx, agent).await?.into_iter().find(|s| room_of(s) == room && child_i64(s, "id") == Some(id))) }
pub async fn button_screen_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let (room, id, name, buttons) = (args.i64("room_id")?, args.i64("id")?, named(args, "A screen")?, button_names(args)?);
    let agent = find(ctx, "agent_custombuttons", "Custom Buttons").await?;
    let old = one_screen(ctx, agent, room, id).await?.ok_or_else(|| AreaError::not_found("That screen is not there any more."))?;
    if screen_is(&old, name, &buttons) { let mut v = screen_json(&old, &Names::load(ctx).await?); v["unchanged"] = json!(true); return Ok(v) }
    let undo = json!([{ "op": "button_screen_set", "args": { "room_id": room, "id": id, "name": text(&old, "name"), "buttons": names_on(&old) } }]);
    send(ctx, agent, "EDIT_SCREEN", &[("SCREEN_XML", &screen_xml(room, id, name, &buttons, Some(&old)))]).await?;
    changed(ctx);
    let names = Names::load(ctx).await?;
    // Its script stays under the number of its place, and runs again when a button is there (seen on 4.3.0).
    let mut gone: Vec<&Element> = old.find_all("buttons/button").into_iter().filter(|b| (0..BUTTONS).any(|i| text(b, "title") == format!("button{}", i + 1) && buttons.get(i).is_none_or(|n| n.is_empty()))).collect();
    if !gone.is_empty() { let have = crate::uses::scripts_of(ctx, agent).await?; gone.retain(|b| have.iter().any(|e| child_i64(b, "id").is_some_and(|b| *e == b || *e == b + 1))) }
    let gone: Vec<String> = gone.into_iter().map(|b| format!("\"{}\"", text(b, "name"))).collect();
    match one_screen(ctx, agent, room, id).await? {
        Some(s) if screen_is(&s, name, &buttons) => { let mut v = screen_json(&s, &names); if !gone.is_empty() { v["note"] = json!(format!("What {} did is kept: a new button in the same place does it again.", gone.join(" and "))) } v["undo"] = undo; Ok(v) }
        Some(s) => Err(lost("the screen still shows something else").with_detail(screen_json(&s, &names))),
        None => Err(lost("the screen is gone")),
    }
}
pub async fn button_screen_remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let (room, id) = (args.i64("room_id")?, args.i64("id")?);
    let agent = find(ctx, "agent_custombuttons", "Custom Buttons").await?;
    let old = one_screen(ctx, agent, room, id).await?.ok_or_else(|| AreaError::not_found("That screen is not there any more."))?;
    let name = text(&old, "name");
    let buttons = names_on(&old);
    let kept = crate::back::keep(ctx, &format!("button_screen:{room}"), agent, id, &name, json!({ "room_id": room, "name": name, "buttons": buttons }), vec![]).await;
    send(ctx, agent, "REMOVE_SCREEN", &[("ROOM_ID", &room.to_string()), ("SCREEN_ID", &id.to_string())]).await?;
    changed(ctx);
    if one_screen(ctx, agent, room, id).await?.is_some() { return Err(lost("the screen is still there")) }
    // The agent empties the scripts of its buttons, but not of a button that was taken away before (seen on both versions).
    crate::uses::empty(ctx, agent, |e| e / 100 == room * 10 + id).await?;
    Ok(kept.answer(ctx, json!({ "room_id": room, "id": id, "removed": true })).await)
}

// ------------------------------------------------------------------ Backup

pub const BACKUP_OPTIONS: &[(&str, &str)] = &[
    ("INCLUDE_PROJECT_DATA", "Project Data"), ("INCLUDE_PERSONAL_INFO", "Personal Data"), ("INCLUDE_DRIVERS", "Drivers"), ("INCLUDE_MEDIA", "Media database"),
    ("INCLUDE_COVER_ART", "Media Artwork (cover art)"), ("INCLUDE_SCREEN_SAVER", "Screen saver pictures"), ("INCLUDE_ANNOUNCEMENTS", "Announcements"), ("INCLUDE_WALLPAPER", "Wallpaper"),
];
pub const DAYS: &[&str] = &["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
pub async fn backup(ctx: &Ctx) -> AreaResult {
    let agent = find(ctx, "agent_backup", "Backup").await?;
    let setup = send(ctx, agent, "GET_SETUP", &[]).await?;
    let state = try_send(ctx, agent, "GET_STATE").await?;
    let list = try_send(ctx, agent, "GET_BACKUP_LIST").await?;
    let st = state.iter("state").next().cloned().unwrap_or_else(|| Element::new("state"));
    let options: Vec<Value> = BACKUP_OPTIONS.iter().map(|(k, l)| json!({ "key": k, "label": l, "on": truthy(first(&setup, k)) })).collect();
    let when = |s: String| s.parse::<i64>().ok().filter(|t| *t > 0);
    let names = Names::default();
    Ok(json!({
        "agent_id": agent, "enabled": truthy(first(&setup, "backups_enabled")), "days": first(&setup, "days").split(',').filter(|d| !d.is_empty()).collect::<Vec<_>>(),
        "hour": first(&setup, "hour").parse::<i64>().unwrap_or(0), "minute": first(&setup, "minute").parse::<i64>().unwrap_or(0), "options": options,
        "now": text(&st, "current_operation/name"), "progress": text(&st, "current_operation/progress"),
        "last_ok": truthy(&text(&st, "previous_operation/success")), "last_message": text(&st, "previous_operation/message"), "last_name": text(&st, "previous_operation/name"),
        "last_time": when(text(&st, "previous_operation/end_time")), "next_time": when(text(&st, "next_scheduled_backup")), "license": text(&st, "license"),
        "backups": list.iter("backup_list").next().map(|l| l.children.len()).unwrap_or(0),
        "backup_sections": list.iter("backup_list").next().map(|l| xml_sections(l, "Backups", &names)).unwrap_or_default(),
    }))
}
/// The days of a schedule, in week order, however the controller writes them.
fn days_of(setup: &Element) -> Vec<&'static str> {
    let has: Vec<String> = first(setup, "days").split(',').map(|d| d.trim().to_ascii_lowercase()).collect();
    DAYS.iter().copied().filter(|d| has.iter().any(|h| h == d)).collect()
}
/// What brings this schedule back. One without a day is none.
fn keep_schedule(now: &Element, back: &mut serde_json::Map<String, Value>) {
    for k in ["hour", "minute"] { back.insert(k.into(), json!(first(now, k).trim().parse::<i64>().unwrap_or(0))); }
    let days = days_of(now);
    if days.is_empty() { back.insert("no_schedule".into(), json!(true)); } else { back.insert("days".into(), json!(days)); }
}
pub async fn backup_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find(ctx, "agent_backup", "Backup").await?;
    let now = send(ctx, agent, "GET_SETUP", &[]).await?;
    let mut want: Vec<(String, String)> = Vec::new();
    let mut back = serde_json::Map::new();
    if let Some(on) = args.opt_bool("enabled")? {
        send(ctx, agent, "ENABLE_BACKUPS", &[("backups_enabled", flag(on))]).await?;
        want.push(("backups_enabled".into(), flag(on).into()));
        back.insert("enabled".into(), json!(truthy(first(&now, "backups_enabled"))));
    }
    let mut not_back: Vec<String> = Vec::new();
    // Of an undo: there was no schedule before.
    if args.bool_or("no_schedule", false)? {
        let (hour, minute) = (args.i64_or("hour", 0)?.to_string(), args.i64_or("minute", 0)?.to_string());
        let sent = send(ctx, agent, "SET_BACKUP_SCHEDULE", &[("hour", &hour), ("minute", &minute), ("days", "")]).await;
        let left = days_of(&send(ctx, agent, "GET_SETUP", &[]).await?);
        if sent.is_err() || !left.is_empty() { not_back.push(format!("The automatic backup had no days before. The controller does not take that back: it stays set to {}.", left.join(", "))) }
        keep_schedule(&now, &mut back);
    } else if args.has("days") || args.has("hour") || args.has("minute") {
        let days = match args.get("days") {
            None => first(&now, "days").to_string(),
            Some(d) => {
                let d: Vec<&str> = d.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                if d.is_empty() || d.iter().any(|d| !DAYS.contains(d)) { return Err(AreaError::bad_request("days is a list of at least one of sun, mon, tue, wed, thu, fri, sat.")) }
                DAYS.iter().copied().filter(|x| d.contains(x)).collect::<Vec<_>>().join(",")
            }
        };
        let hour = args.i64_or("hour", first(&now, "hour").parse().unwrap_or(0))?;
        let minute = args.i64_or("minute", first(&now, "minute").parse().unwrap_or(0))?;
        if !(0..24).contains(&hour) || !(0..60).contains(&minute) { return Err(AreaError::bad_request("That is not a time of day.")) }
        send(ctx, agent, "SET_BACKUP_SCHEDULE", &[("hour", &hour.to_string()), ("minute", &minute.to_string()), ("days", &days)]).await?;
        keep_schedule(&now, &mut back);
        want.extend([("days".to_string(), days), ("hour".into(), hour.to_string()), ("minute".into(), minute.to_string())]);
    }
    if let Some(o) = args.get("options") {
        let o = o.as_object().ok_or_else(|| AreaError::bad_request("options is { INCLUDE_DRIVERS: true, .. }."))?;
        if let Some(k) = o.keys().find(|k| !BACKUP_OPTIONS.iter().any(|(b, _)| b == k)) { return Err(AreaError::bad_request(format!("\"{k}\" is not a part of a backup."))) }
        // The command takes all eight at once: the others keep what they are.
        let all: Vec<(&str, String)> = BACKUP_OPTIONS.iter().map(|(k, _)| (*k, flag(o.get(*k).and_then(Value::as_bool).unwrap_or_else(|| truthy(first(&now, k)))).to_string())).collect();
        let d = ctx.director().await?;
        let params: String = all.iter().map(|(k, v)| c4_ctx::c4_core::cmd_param(k, v, "BOOL")).collect();
        d.send_to_device(agent, "SET_BACKUP_OPTIONS", &params).await?.check()?;
        back.insert("options".into(), BACKUP_OPTIONS.iter().map(|(k, _)| (k.to_string(), json!(truthy(first(&now, k))))).collect());
        want.extend(all.into_iter().map(|(k, v)| (k.to_string(), v)));
    }
    if want.is_empty() && !args.bool_or("no_schedule", false)? { return Err(AreaError::bad_request("Say what to change: enabled, days, hour, minute or options.")) }
    changed(ctx);
    let after = send(ctx, agent, "GET_SETUP", &[]).await?;
    if let Some((k, v)) = want.iter().find(|(k, v)| !first(&after, k).eq_ignore_ascii_case(v)) { return Err(lost(&format!("{k} is \"{}\" instead of \"{v}\"", first(&after, k)))) }
    let mut v = backup(ctx).await?;
    let same = after.to_xml() == now.to_xml() && not_back.is_empty();
    if same { v["unchanged"] = json!(true) }
    v["undo"] = if back.is_empty() || same { json!([]) } else { json!([{ "op": "backup_set", "args": back }]) };
    if !not_back.is_empty() { v["not_back"] = json!(not_back) }
    Ok(v)
}

// ------------------------------------------------------------------ History

const HISTORY: &[(&str, &str, &str, i64, i64)] = &[
    ("storage_days", "SET_STORAGE_DAYS", "COUNT", 1, 365), ("storage_max_records", "SET_STORAGE_MAX_RECORDS", "COUNT", 1, 10_000_000),
    ("max_result_set_size", "SET_MAX_RESULT_SIZE", "SIZE", 1, 100_000), ("max_concurrent_queries", "SET_MAX_CONCURRENT_QUERIES", "COUNT", 1, 100),
];
pub async fn history(ctx: &Ctx) -> AreaResult {
    let agent = find(ctx, "agent_history", "History").await?;
    let p = send(ctx, agent, "GET_PROPERTIES", &[]).await?;
    let c = try_send(ctx, agent, "GET_CATEGORIES").await?;
    let cats: Vec<Value> = c.iter("category").map(|c| json!({ "name": c.attr("name").unwrap_or(""), "sub": c.iter("subcategory").map(|s| json!({ "name": s.attr("name").unwrap_or(""), "types": s.iter("type").filter_map(|t| t.attr("name")).collect::<Vec<_>>() })).collect::<Vec<_>>() })).collect();
    let mut v = json!({ "agent_id": agent, "categories": cats, "record_system_events": truthy(first(&p, "record_system_events")) });
    for (k, ..) in HISTORY { v[*k] = json!(first(&p, k).parse::<i64>().ok()) }
    Ok(v)
}
pub async fn history_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let field = args.str("field")?;
    let agent = find(ctx, "agent_history", "History").await?;
    let before = send(ctx, agent, "GET_PROPERTIES", &[]).await?;
    let want = if field == "record_system_events" {
        let on = args.bool("value")?;
        send(ctx, agent, "SET_RECORD_SYSTEM_EVENTS", &[("RECORD_EVENTS", flag(on))]).await?;
        flag(on).to_string()
    } else {
        let (_, cmd, param, min, max) = HISTORY.iter().find(|h| h.0 == field).ok_or_else(|| AreaError::bad_request(format!("\"{field}\" is not a History setting.")))?;
        let n = args.i64("value")?;
        if n < *min || n > *max { return Err(AreaError::bad_request(format!("The value goes from {min} to {max}."))) }
        send(ctx, agent, cmd, &[(param, &n.to_string())]).await?;
        n.to_string()
    };
    changed(ctx);
    let after = send(ctx, agent, "GET_PROPERTIES", &[]).await?;
    if !first(&after, field).eq_ignore_ascii_case(&want) { return Err(lost(&format!("the setting is still \"{}\"", first(&after, field)))) }
    let was = first(&before, field);
    let was = if field == "record_system_events" { json!(truthy(was)) } else { json!(was.parse::<i64>().unwrap_or(0)) };
    Ok(json!({ "field": field, "value": want, "undo": [{ "op": "history_set", "args": { "field": field, "value": was } }] }))
}
fn millis(e: &Element) -> i64 { child_i64(e, "time_stamp").unwrap_or(0) }
/// `history_query`: `BEGIN_QUERY_EVENTS`, the notice, `GET_NEXT_EVENTS`, and always `END_QUERY`: an
/// unfinished search blocks the next ones. Only reads.
///
/// `BEGIN_TS` is the **newest** moment and `END_TS` the oldest, in milliseconds (F11). The number of the
/// search is empty on some controllers and works like that.
pub async fn history_query(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find(ctx, "agent_history", "History").await?;
    let (from, to) = (args.i64("from")?, args.i64("to")?);
    if to <= from { return Err(AreaError::bad_request("The end is before the beginning.")) }
    let limit = args.i64_or("limit", 200)?.clamp(1, 1000);
    let skip = args.i64_or("offset", 0)?.max(0);
    let mut q: Vec<(&str, String)> = vec![("BEGIN_TS", (to * 1000 + 999).to_string()), ("END_TS", (from * 1000).to_string())];
    // Several severities: Critical:Warning.
    for (arg, wire) in [("severity", "SEVERITY"), ("name", "FULLY_QUALIFIED_NAME"), ("category", "CATEGORY"), ("subcategory", "SUBCATEGORY"), ("event", "TYPE")] {
        if let Some(v) = args.opt_str(arg)?.map(str::trim).filter(|v| !v.is_empty()) { q.push((wire, v.to_string())); }
    }
    if let Some(d) = args.opt_i64("device_id")? { q.push(("DEVICE_ID", d.to_string())); }
    let q: Vec<(&str, &str)> = q.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let (answer, ready) = ask(ctx, agent, "BEGIN_QUERY_EVENTS", &q, &["result_set_ready", "query_events_failed"]).await?;
    let id = first(&answer, "query_id").to_string();
    let got = events(ctx, agent, &id, skip, limit).await;
    let _ = send(ctx, agent, "END_QUERY", &[("QUERY_ID", &id)]).await;
    let got = got?;
    let names = Names::load(ctx).await?;
    let rows: Vec<Value> = got.iter().map(|e| json!({
        "time": millis(e) / 1000, "severity": text(e, "severity"), "name": text(e, "fully_qualified_name"), "device_id": child_i64(e, "device_id"),
        // What the device is called now; the record keeps the name of then.
        "device": child_i64(e, "device_id").filter(|d| names.name(*d).is_some()).map(|d| names.label(d)),
        "category": text(e, "category"), "subcategory": text(e, "subcategory"), "event": text(e, "type"), "about": text(e, "description"),
    })).collect();
    let total = ready.and_then(|r| child_i64(&r, "result_set_size"));
    let next = skip + rows.len() as i64;
    Ok(json!({ "total": total, "more": total.map_or(rows.len() as i64 == limit, |t| next < t), "next_offset": next, "events": rows }))
}
/// One page, the newest first. A big search answers "still searching" for a while; past the end there is nothing.
async fn events(ctx: &Ctx, agent: i64, id: &str, offset: i64, length: i64) -> AreaResult<Vec<Element>> {
    let (o, n) = (offset.to_string(), length.to_string());
    for _ in 0..60 {
        match send(ctx, agent, "GET_NEXT_EVENTS", &[("QUERY_ID", id), ("OFFSET", &o), ("LENGTH", &n)]).await {
            Ok(r) => match first(&r, "error_code") {
                "-5" => {}
                "-3" => return Ok(vec![]),
                "" | "0" => return Ok(r.iter("event").cloned().collect()),
                _ => return Err(AreaError::fault("GET_NEXT_EVENTS", first(&r, "error_message"))),
            },
            Err(e) if e.message.contains("pending") => {}
            Err(e) if e.message.contains("Out of range") => return Ok(vec![]),
            Err(e) => return Err(e),
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    Err(AreaError::new(504, "timeout", "The History agent is still searching. Narrow the search or try again."))
}

// ------------------------------------------------------------------ Identity and Access

async fn user_list(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Value>> {
    let r = send(ctx, agent, "GET_USERS", &[]).await?;
    Ok(r.iter("user").map(|u| json!({
        "username": text(u, "username"), "name": text(u, "display_name"), "email": text(u, "email"), "type": child_i64(u, "type"),
        "active": truthy(&text(u, "active")), "pin_required": truthy(&text(u, "pin_required")), "superuser": truthy(&text(u, "superuser")),
    })).collect())
}
pub async fn users(ctx: &Ctx) -> AreaResult {
    let agent = find(ctx, "agent_identity", "Identity").await?;
    Ok(json!({ "agent_id": agent, "users": user_list(ctx, agent).await? }))
}
fn has_user(list: &[Value], name: &str) -> bool { list.iter().any(|u| u["username"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))) }
/// Untested live. The password goes to the controller and is never returned or logged.
pub async fn user_add(ctx: &Ctx, args: &Args) -> AreaResult {
    let (user, pw) = (args.str("username")?.trim(), args.str("password")?);
    if user.is_empty() || pw.is_empty() { return Err(AreaError::bad_request("A user needs a name and a password.")) }
    let agent = find(ctx, "agent_identity", "Identity").await?;
    if has_user(&user_list(ctx, agent).await?, user) { return Err(AreaError::conflict(format!("There is already a user \"{user}\"."))) }
    send(ctx, agent, "ADD_USER", &[("USERNAME", user), ("PASSWORD", pw)]).await?;
    changed(ctx);
    // Seen on the test controllers, which are registered to nobody: the command is taken and no user is kept.
    if !has_user(&user_list(ctx, agent).await?, user) { return Err(AreaError::not_confirmed("The controller took the command, but the user is not in its list. A controller that is not registered to a customer account keeps no users, and that is the only kind this was tried on. On a registered controller: read the list again before you add the user a second time.")) }
    Ok(json!({ "username": user, "undo": [{ "op": "user_remove", "args": { "username": user } }] }))
}
pub async fn user_password(ctx: &Ctx, args: &Args) -> AreaResult {
    let (user, pw) = (args.str("username")?, args.str("password")?);
    if pw.is_empty() { return Err(AreaError::bad_request("Type a password.")) }
    let agent = find(ctx, "agent_identity", "Identity").await?;
    if !has_user(&user_list(ctx, agent).await?, user) { return Err(AreaError::not_found(format!("There is no user \"{user}\"."))) }
    send(ctx, agent, "UPDATE_USER", &[("USERNAME", user), ("PASSWORD", pw)]).await?;
    Ok(json!({ "username": user, "sent": true, "note": "A password cannot be read back. Try it once." }))
}
pub async fn user_remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let user = args.str("username")?;
    let agent = find(ctx, "agent_identity", "Identity").await?;
    if !has_user(&user_list(ctx, agent).await?, user) { return Err(AreaError::not_found(format!("There is no user \"{user}\"."))) }
    send(ctx, agent, "REMOVE_USER", &[("USERNAME", user)]).await?;
    changed(ctx);
    if has_user(&user_list(ctx, agent).await?, user) { return Err(lost("the user is still there")) }
    Ok(json!({ "username": user, "removed": true }))
}
/// What Composer's Access page locks: tag in the answer, command, label, and whether it can be hidden too.
const LOCKS: &[(&str, &str, &str, bool)] = &[
    ("home_screen_x4", "SET_HOME_SCREEN_X4", "Home screen", true), ("favorites", "SET_FAVORITES", "Favorites/Widgets", true), ("routines", "SET_ROUTINES", "Routines", true),
    ("room_selector", "SET_ROOM_SELECTOR", "Room selector", true), ("all_option", "SET_ALL_OPTION", "Room/All Filter", true), ("experience_menu", "SET_EXPERIENCE_MENU", "Experience Menu/Chips", false),
    ("back_button", "SET_BACK_BUTTON", "Back button", false), ("control4_home", "SET_CONTROL4_HOME", "Return to room", false),
    ("session_icon", "SET_SESSION_ICON", "Sessions", true), ("media_sharing", "SET_MEDIA_SHARING", "Media sharing", true), ("equalizer", "SET_EQUALIZER", "EQ/DSP Control", true), ("mixers", "SET_MIXERS", "Mix Control", true),
    ("intercom", "SET_INTERCOM", "Intercom", false), ("settings", "SET_SETTINGS", "Settings", false), ("edit_lighting_scenes", "SET_EDIT_LIGHTING_SCENES", "Edit lighting scenes", true),
    ("thermostat_schedule", "SET_THERMOSTAT_SCHEDULE", "Thermostat schedule", true), ("thermostat_presets", "SET_THERMOSTAT_PRESETS", "Thermostat presets", true),
];
/// The Access agent keeps one set of settings for each user; this is the one of the house.
const HOUSE: &str = "primaryuser";
/// The settings as fields. The code itself is never given out, only whether there is one.
fn access_json(agent: i64, s: &Element, code: bool) -> Value {
    let have = |t: &str| s.descendants().find(|e| e.name == t).map(|e| e.text.trim().to_string());
    let locks: Vec<Value> = LOCKS.iter().filter_map(|(tag, _, label, hide)| Some(json!({ "key": tag, "label": label, "value": have(tag)?, "can_hide": hide }))).collect();
    // Of the lock screen "Locked" is what Composer calls Auto, and "Hidden" Manual.
    json!({
        "agent_id": agent, "active": have("is_active").is_some_and(|v| truthy(&v)), "hide_digits": have("hide_digits").is_some_and(|v| truthy(&v)), "lock_screen": have("lock_screen"),
        "lock_minutes": have("lock_timeout").and_then(|v| v.parse::<i64>().ok()), "has_code": code, "locks": locks,
    })
}
async fn access_now(ctx: &Ctx, agent: i64) -> AreaResult {
    let s = send(ctx, agent, "QUERY_CURRENT_SETTINGS", &[("username", HOUSE)]).await?;
    let code = try_send(ctx, agent, "QUERY_ACCESS_CODE").await?;
    Ok(access_json(agent, &s, !first(&code, "access_code").is_empty()))
}
pub async fn access(ctx: &Ctx) -> AreaResult { access_now(ctx, find(ctx, "agent_access", "Access").await?).await }
/// `access_set`: one setting, sent the way Composer's page sends it, always with the user's name: an
/// empty one made the lab's Director stop answering for a minute. A controller without the owner's
/// account keeps none of them, so every one is read back.
pub async fn access_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let key = args.str("key")?;
    let agent = find(ctx, "agent_access", "Access").await?;
    let word = |ok: &[&str]| -> AreaResult<String> {
        let v = args.str("value")?;
        ok.iter().find(|o| o.eq_ignore_ascii_case(v)).map(|o| o.to_string()).ok_or_else(|| AreaError::bad_request(format!("The value is one of: {}.", ok.join(", "))))
    };
    let (command, param, value) = match key {
        "active" => ("SET_IS_ACTIVE", "is_active", flag(args.bool("value")?).to_string()),
        "hide_digits" => ("SET_HIDE_DIGITS", "hide", flag(args.bool("value")?).to_string()),
        "lock_screen" => ("SET_LOCK_SCREEN", "Value", word(&["Unlocked", "Locked", "Hidden"])?),
        "lock_minutes" => { let n = args.i64("value")?; if !(1..=60).contains(&n) { return Err(AreaError::bad_request("The time goes from 1 to 60 minutes.")) } ("SET_LOCK_SCREEN_TIMEOUT", "Value", n.to_string()) }
        _ => { let l = LOCKS.iter().find(|l| l.0 == key).ok_or_else(|| AreaError::bad_request(format!("\"{key}\" is not a setting of the Access agent.")))?; (l.1, "Value", word(if l.3 { &["Unlocked", "Locked", "Hidden"] } else { &["Unlocked", "Locked"] })?) }
    };
    let before = access_now(ctx, agent).await?;
    let now = |v: &Value| match key { "active" | "hide_digits" | "lock_screen" | "lock_minutes" => v[key].clone(), _ => v["locks"].as_array().into_iter().flatten().find(|l| l["key"] == key).map(|l| l["value"].clone()).unwrap_or(Value::Null) };
    if now(&before).is_null() { return Err(AreaError::unsupported("This version of the controller does not have this setting.")) }
    send(ctx, agent, command, &[("username", HOUSE), (param, &value)]).await?;
    changed(ctx);
    let after = access_now(ctx, agent).await?;
    let same = match now(&after) { Value::Bool(b) => flag(b) == value, Value::Number(n) => n.to_string() == value, v => v.as_str() == Some(&value) };
    if !same { return Err(lost("it kept its old setting. A controller that is not registered to an owner has no user to keep it for")) }
    let mut after = after;
    after["undo"] = json!([{ "op": "access_set", "args": { "key": key, "value": now(&before) } }]);
    Ok(after)
}
/// The code people type to open what is locked. It goes to the controller and is never given out again.
pub async fn access_code(ctx: &Ctx, args: &Args) -> AreaResult {
    let code = args.str("code")?.trim();
    if code.len() != 4 || !code.bytes().all(|b| b.is_ascii_digit()) { return Err(AreaError::bad_request("The code has four digits.")) }
    let agent = find(ctx, "agent_access", "Access").await?;
    send(ctx, agent, "SET_ACCESS_CODE", &[("username", HOUSE), ("code", code)]).await?;
    changed(ctx);
    let kept = send(ctx, agent, "QUERY_ACCESS_CODE", &[("username", HOUSE)]).await?;
    if first(&kept, "access_code") != code { return Err(lost("it kept its old code. A controller that is not registered to an owner has no user to keep it for")) }
    Ok(json!({ "has_code": true }))
}

// ------------------------------------------------------------------ settings of the small agents

/// One setting that is a plain value: agent file, command, parameter, where it is read back.
struct Plain { key: &'static str, file: &'static str, label: &'static str, command: &'static str, param: &'static str, bool_: bool, read: &'static str, tag: &'static str }
const PLAIN: &[Plain] = &[
    Plain { key: "ui.display_logo", file: "agent_uiconfiguration", label: "UI Configuration", command: "SET_DISPLAY_LOGO", param: "DISPLAY_LOGO", bool_: true, read: "GET_STATE", tag: "display_logo" },
    Plain { key: "ui.show_history", file: "agent_uiconfiguration", label: "UI Configuration", command: "SET_SHOW_HISTORY", param: "SHOW_HISTORY", bool_: true, read: "GET_STATE", tag: "show_history" },
    Plain { key: "driver_update.enabled", file: "agent_driverupdate", label: "Driver Update", command: "SET_STATE", param: "auto_update_enabled", bool_: true, read: "GET_STATE", tag: "auto_update_enabled" },
    Plain { key: "diagnostics.trouble_reports", file: "agent_diagnostics", label: "System Diagnostics", command: "SET_TROUBLE_REPORTING", param: "ENABLED", bool_: true, read: "IS_TROUBLE_REPORTING_ENABLED", tag: "is_trouble_reporting_enabled" },
];
async fn plain_now(ctx: &Ctx, agent: i64, p: &Plain) -> AreaResult<String> { Ok(first(&send(ctx, agent, p.read, &[]).await?, p.tag).to_string()) }
/// `setting`: the plain settings of one agent with their values.
pub async fn settings(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let a = agent_item(ctx, id).await?;
    let mut out = Vec::new();
    for p in PLAIN.iter().filter(|p| a.driver.contains(p.file)) {
        let v = plain_now(ctx, id, p).await?;
        out.push(json!({ "key": p.key, "bool": p.bool_, "value": if p.bool_ { json!(truthy(&v)) } else { json!(v.parse::<i64>().ok()) } }));
    }
    Ok(json!({ "id": id, "settings": out }))
}
pub async fn setting_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let key = args.str("key")?;
    let p = PLAIN.iter().find(|p| p.key == key).ok_or_else(|| AreaError::bad_request(format!("\"{key}\" is not a setting. Known: {}.", PLAIN.iter().map(|p| p.key).collect::<Vec<_>>().join(", "))))?;
    let agent = find(ctx, p.file, p.label).await?;
    let want = if p.bool_ { flag(args.bool("value")?).to_string() } else {
        let n = args.i64("value")?;
        if !(0..=86_400).contains(&n) { return Err(AreaError::bad_request("That number is out of range.")) }
        n.to_string()
    };
    let was = plain_now(ctx, agent, p).await?;
    let before = if p.bool_ { json!(truthy(&was)) } else { json!(was.trim().parse::<i64>().ok()) };
    if !was.trim().is_empty() && Some(&before) == args.get("value") { return Ok(json!({ "key": key, "value": before, "unchanged": true })) }
    send(ctx, agent, p.command, &[(p.param, &want)]).await?;
    changed(ctx);
    let got = plain_now(ctx, agent, p).await?;
    if !got.eq_ignore_ascii_case(&want) { return Err(lost(&format!("the setting is still \"{got}\""))) }
    let undo = if was.trim().is_empty() || before.is_null() { json!([]) } else { json!([{ "op": "setting_set", "args": { "key": key, "value": before } }]) };
    Ok(json!({ "key": key, "value": args.get("value"), "undo": undo }))
}

// ------------------------------------------------------------------ Screen Saver

/// Devices whose storage can hold the photos (Composer: `GetStorageDevices`).
pub(crate) const STORES: &[&str] = &["control4_mediacontroller", "control4_network_mediastorage", "control4_usb_mediastorage", "control4_esata_mediastorage", "control4_hc500", "control4_hc1000", "control4_hc1000_v2"];
/// The folder Composer uses.
pub const PHOTO_FOLDER: &str = "control4_pictures";
/// By its driver file, never by the type of the item: Network File Storage stands in the project as 7, a disk as 6.
pub(crate) fn store(n: &decode::ItemNode) -> bool { STORES.contains(&driver_base(n.driver_file.as_deref().unwrap_or("")).as_str()) }
/// What to do when there is nothing to pick.
pub const STORE_FIRST: &str = "Photos need a storage device: add Network File Storage in System Design (or a USB or eSATA one), then pick it here.";
pub(crate) async fn photos(ctx: &Ctx, agent: i64) -> AreaResult<(i64, String, bool, i64)> {
    let one = |r: Element, t: &str| first(&r, t).to_string();
    Ok((
        one(send(ctx, agent, "GET_DEVICE_ID", &[]).await?, "device_id").parse().unwrap_or(0), one(send(ctx, agent, "GET_PICTURE_PATH_XML", &[]).await?, "picture_path"),
        truthy(&one(send(ctx, agent, "GET_LETTERBOX_BACKGROUND", &[]).await?, "letterbox_background")), one(send(ctx, agent, "GET_PHOTO_TIMEOUT", &[]).await?, "photo_timeout").parse().unwrap_or(0),
    ))
}
pub async fn screen_saver(ctx: &Ctx) -> AreaResult {
    let agent = find(ctx, "agent_screensaver", "Screen Saver").await?;
    let names = Names::load(ctx).await?;
    let (device, folder, gray, seconds) = photos(ctx, agent).await?;
    let items = ctx.items().await?;
    let stores: Vec<Value> = items.all().into_iter().filter(|n| store(n)).map(|n| json!({ "id": n.id, "name": names.label(n.id) })).collect();
    Ok(json!({ "agent_id": agent, "device_id": (device > 0).then_some(device), "device": if device > 0 { names.label(device) } else { String::new() }, "folder": folder, "gray": gray, "seconds": seconds, "stores": stores }))
}
/// What the controller made of it: nothing to say, a remark, or that it did not take it. On a disk or a network share the
/// folder is the controller's own (4.3.0 answers "Test" for a share that is not connected, whatever it was sent), as in
/// Composer, which takes it from the share: with a newly chosen one that is no error.
fn kept(want: &(i64, String, bool, i64), got: &(i64, String, bool, i64), chosen: bool, disk: bool) -> AreaResult<Option<String>> {
    if (got.0, got.2, got.3) != (want.0, want.2, want.3) { return Err(lost("the screen saver kept something else")) }
    if got.1 == want.1 { return Ok(None) }
    if !disk { return Err(lost(&format!("the folder is \"{}\"", got.1))) }
    if chosen { return Ok(Some(format!("The controller set the folder itself: {}.", got.1))) }
    Err(AreaError::conflict(format!("On this device the controller sets the folder itself. It is still \"{}\".", got.1)))
}
/// `screensaver_set`: where the photos are, how long each stays, and gray instead of black beside them.
pub async fn screen_saver_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find(ctx, "agent_screensaver", "Screen Saver").await?;
    let old = photos(ctx, agent).await?;
    let mut new = old.clone();
    if let Some(n) = args.opt_i64("seconds")? { if !(1..=86_400).contains(&n) { return Err(AreaError::bad_request("A photo stays 1 second to 24 hours.")) } new.3 = n; }
    // 0 is none, as before one was ever chosen: Undo of the first choice goes back there.
    if let Some(d) = args.opt_i64("device_id")? { if d > 0 { let items = ctx.items().await?;
        let n = items.by_id(d).ok_or_else(|| AreaError::not_found(format!("There is no device {d}.")))?;
        // The controller itself takes any device and then has no photos.
        if d != old.0 && !store(n) { return Err(AreaError::bad_request(format!("{} cannot hold photos. {STORE_FIRST}", n.name))) } }
        new.0 = d.max(0); }
    if let Some(f) = args.opt_str("folder")? { new.1 = f.trim().trim_matches('/').to_string(); }
    if let Some(g) = args.opt_bool("gray")? { new.2 = g; }
    if new.0 > 0 && new.1.is_empty() { new.1 = PHOTO_FOLDER.into() }
    if (new.0, &new.1, new.2) != (old.0, &old.1, old.2) {
        if new.0 <= 0 && old.0 <= 0 { return Err(AreaError::bad_request("Pick the device the photos are on.")) }
        send(ctx, agent, "SAVE_SCREENSAVER", &[("STORAGE_DEVICE_ID", &new.0.to_string()), ("PICTURE_PATH", &new.1), ("LETTERBOX_BACKGROUND", flag(new.2))]).await?;
    }
    if new.3 != old.3 { send(ctx, agent, "SET_PHOTO_TIMEOUT", &[("PHOTO_TIMEOUT", &new.3.to_string())]).await?; }
    changed(ctx);
    let got = photos(ctx, agent).await?;
    let disk = ctx.items().await?.by_id(new.0).is_some_and(|n| driver_base(n.driver_file.as_deref().unwrap_or("")).contains("mediastorage"));
    let note = kept(&new, &got, old.0 != new.0, disk)?;
    let mut v = screen_saver(ctx).await?;
    if let Some(n) = note { v["note"] = json!(n) }
    // Without a device nothing but the time could have been changed, unless the device is what was changed.
    v["undo"] = json!([{ "op": "screensaver_set", "args": if old.0 > 0 || new.0 > 0 { json!({ "seconds": old.3, "device_id": old.0, "folder": old.1, "gray": old.2 }) } else { json!({ "seconds": old.3 }) } }]);
    Ok(v)
}

// ------------------------------------------------------------------ favorites

/// What UI Configuration can put on every room's favorites: the agent's word, Composer's label.
pub const FAVORITES: &[(&str, &str)] = &[
    ("watch", "Watch"), ("listen", "Listen"), ("lights", "Lighting"), ("shades", "Shades"), ("comfort", "Comfort"), ("security", "Security"), ("intercom", "Intercom"),
    ("wakeup", "Wake"), ("goodnight", "Sleep"), ("history", "History"), ("services", "Guest Services"), ("custom_buttons", "Custom Buttons"),
];
/// `favorites`: put things on the favorites of every room they apply to, or take away everything people
/// have picked. The agent says nothing about either.
pub async fn favorites(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find(ctx, "agent_uiconfiguration", "UI Configuration").await?;
    let add: Vec<&str> = args.get("add").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    if let Some(x) = add.iter().find(|a| !FAVORITES.iter().any(|f| f.0 == **a)) { return Err(AreaError::bad_request(format!("\"{x}\" cannot be a favorite. Known: {}.", FAVORITES.iter().map(|f| f.0).collect::<Vec<_>>().join(", ")))) }
    if !add.is_empty() { send(ctx, agent, "UPDATE_FAVORITES", &[("FILTER", &add.join(","))]).await?; }
    else if args.bool_or("clear", false)? { send(ctx, agent, "RESET_FAVORITES", &[]).await?; }
    else { return Err(AreaError::bad_request("Say what to add, or clear: true.")) }
    Ok(json!({ "sent": true, "note": "Sent. The controller does not report this: look at a touch screen." }))
}

/// Run an action of a downloaded agent (a button of its Actions tab), if the driver declares it.
pub async fn action_run(ctx: &Ctx, args: &Args) -> AreaResult {
    let (id, command) = (args.i64("id")?, args.str("command")?);
    let a = agent_item(ctx, id).await?;
    let all = crate::generic::actions_json(&a);
    let Some(action) = all.iter().find(|x| x["command"] == command) else { return Err(AreaError::not_found(format!("{} has no action \"{command}\".", a.name))) };
    let values = crate::generic::action_values(action, args.get("params")).map_err(AreaError::bad_request)?;
    // The shape Composer's Actions tab sends: `ACTION`, then each value under its own name (lua_gen.cs, SendLuaAction).
    let mut send = vec![("ACTION", command)];
    send.extend(values.iter().map(|(n, v)| (n.as_str(), v.as_str())));
    let d = ctx.director().await?;
    let mut events = ctx.events();
    d.agent_request(id, "LUA_ACTION", &send).await?.check()?;
    ctx.invalidate("agents:item:");
    // What the driver prints is its only answer (Composer shows it on the Lua tab). It comes as notices, for a moment.
    let output = lua_output(&mut events, id).await;
    // It took the request and said no: nothing has changed then (seen: 502 for a preset that is not there).
    if let Some(n) = crate::generic::refusal(&output) {
        let what = action["name"].as_str().unwrap_or(command);
        return Err(AreaError::new(502, "director_fault", format!("{what}: {} refused it (its answer is {n}). Nothing was changed. Check the values, for a preset its number and its category, then try again.", a.name)).with_detail(json!({ "output": output })));
    }
    // A preset the Color agent has added is told by its number: deleting that one takes it back.
    let undo = if command.starts_with("ADD_PRESET_") { crate::generic::added(&output) } else { None }
        .map(|n| json!([{ "op": "agent_action", "args": { "id": id, "command": "DELETE_PRESET", "params": { "ID": n.to_string(), "CATEGORY": values.iter().find(|v| v.0 == "CATEGORY").map(|v| v.1.as_str()) } } }])).unwrap_or(json!([]));
    let sent: serde_json::Map<String, Value> = values.into_iter().map(|(n, v)| (n, json!(v))).collect();
    Ok(json!({ "undo": undo, "id": id, "command": command, "name": action["name"], "params": sent, "sent": true, "output": output, "note": if output.is_empty() { "Sent. The driver said nothing back." } else { "Sent. The driver answered." } }))
}
/// `color_presets`: the presets of the Color agent, as the agent itself lists them (action `LIST_PRESETS`; proven on
/// 4.3.0: add, rename, change and delete with their values all show in this list right after).
pub async fn color_presets(ctx: &Ctx) -> AreaResult {
    // A lighting scene asks too: a project without that agent has none, and that is no mistake.
    let id = match find(ctx, "agent_color", "Color").await {
        Err(e) if e.code == "not_found" => return Ok(json!({ "agent_id": null, "presets": [], "note": e.message })),
        id => id?,
    };
    let d = ctx.director().await?;
    let mut events = ctx.events();
    d.agent_request(id, "LUA_ACTION", &[("ACTION", "LIST_PRESETS")]).await?.check()?;
    let text = lua_output(&mut events, id).await;
    let mut rows = crate::generic::presets_table(&text);
    // That list cuts the names; the answer to the agent's own page has them whole.
    if let Ok(r) = send(ctx, id, "GET_PRESETS", &[]).await {
        for p in r.iter("preset") { let n = child_i64(p, "id").unwrap_or(0); if let Some(row) = rows.iter_mut().find(|r| r["id"] == n) { row["name"] = json!(p.child_text("name").unwrap_or("").trim()); row["cut"] = json!(false) } }
    }
    if rows.is_empty() && !text.contains("PRESETS") { return Err(AreaError::not_confirmed("The Color agent did not answer when asked for its presets. Read it again; if it stays silent, look at its Lua tab.")) }
    Ok(json!({ "agent_id": id, "presets": rows, "note": if rows.iter().any(|r| r["cut"] == true) { "Names are cut after 11 letters by the agent's own list." } else { "" } }))
}
async fn presets(ctx: &Ctx) -> AreaResult<(i64, Element)> {
    let id = find(ctx, "agent_color", "Color").await?;
    let r = send(ctx, id, "GET_PRESETS", &[]).await?;
    let p = r.iter("presets").next().cloned().ok_or_else(|| AreaError::not_confirmed("The Color agent did not answer when asked for its presets."))?;
    Ok((id, p))
}
/// Whether the Color agent has this preset; `None` when it does not say.
pub(crate) async fn has_preset(ctx: &Ctx, id: i64) -> Option<bool> { presets(ctx).await.ok().map(|(_, p)| numbers(&p).contains(&id)) }
fn numbers(p: &Element) -> Vec<i64> { p.iter("preset").filter_map(|p| child_i64(p, "id")).collect() }
/// `color_order`: the numbers of all presets, first to last.
pub async fn color_order(ctx: &Ctx, args: &Args) -> AreaResult {
    let (agent, now) = presets(ctx).await?;
    let old = numbers(&now);
    let new: Vec<i64> = args.get("ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_i64).collect();
    let (mut a, mut b) = (old.clone(), new.clone());
    a.sort(); b.sort();
    if a != b { return Err(AreaError::bad_request("Give the number of every preset once.")) }
    // The agent's page sends the names with commas between; it has the same with numbers, which a comma in a name cannot break.
    let list = new.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    send(ctx, agent, "LUA_ACTION", &[("ACTION", "REORDER_PRESETS_BY_IDS"), ("IDS", &list)]).await?;
    changed(ctx);
    let got = numbers(&presets(ctx).await?.1);
    if got != new { return Err(lost("the presets stand in another order")) }
    Ok(json!({ "ids": got, "undo": [{ "op": "color_order", "args": { "ids": old } }] }))
}
/// `color_export`: the file that Export Presets of the agent's page makes.
pub async fn color_export(ctx: &Ctx, args: &Args) -> AreaResult {
    let path = args.str("path")?.trim().to_string();
    let (_, p) = presets(ctx).await?;
    let text = p.to_xml();
    std::fs::write(&path, &text).map_err(|e| AreaError::bad_request(format!("The file cannot be written: {e}.")))?;
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) { return Err(lost("the file does not hold the presets")) }
    Ok(json!({ "path": path, "count": numbers(&p).len() }))
}
/// `color_import`: the presets of such a file in place of those the agent has, as Import Presets does.
pub async fn color_import(ctx: &Ctx, args: &Args) -> AreaResult {
    let path = args.str("path")?.trim().to_string();
    let text = std::fs::read_to_string(&path).map_err(|e| AreaError::bad_request(format!("The file cannot be read: {e}.")))?;
    let file = Element::parse(&text).ok().filter(|r| r.name == "presets" && r.iter("preset").next().is_some() && r.iter("preset").all(|p| p.child_text("name").is_some_and(|n| !n.trim().is_empty()))).ok_or_else(|| AreaError::bad_request("This file has no Color presets. Export Presets makes one."))?;
    let (agent, _) = presets(ctx).await?;
    send(ctx, agent, "IMPORT_PRESETS", &[("XML", &file.to_xml()), ("KEEP_PREVIOUS_PRESETS", "false"), ("CATEGORY", "1")]).await?;
    changed(ctx);
    let names = |e: &Element| e.iter("preset").map(|p| p.child_text("name").unwrap_or("").trim().to_string()).collect::<Vec<_>>();
    let got = names(&presets(ctx).await?.1);
    let gone: Vec<String> = names(&file).into_iter().filter(|n| !got.contains(n)).collect();
    if !gone.is_empty() { return Err(lost(&format!("these presets are missing: {}", gone.join(", ")))) }
    Ok(json!({ "count": names(&file).len(), "presets": got }))
}
/// The lines a driver prints, collected until it has been quiet for a moment (`OnDataToUI` with `LUA_OUTPUT`).
async fn lua_output(events: &mut tokio::sync::broadcast::Receiver<c4_ctx::c4_core::Event>, id: i64) -> String {
    use std::time::Duration;
    let mut out = String::new();
    let mut end = tokio::time::Instant::now() + Duration::from_millis(1500);
    while let Ok(r) = tokio::time::timeout_at(end, events.recv()).await {
        let e = match r { Ok(e) => e, Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue, Err(_) => break };
        if e.name != "OnDataToUI" || e.device_id() != Some(id) { continue }
        for c in e.root.iter("devicecommand").filter(|c| c.child_text("command").is_some_and(|c| c.trim() == "LUA_OUTPUT")) {
            for p in c.iter("param") { if let Some(v) = p.child("value") { out.push_str(&v.text_content()) } }
            // More may follow at once; after the first line a short pause is the end.
            end = tokio::time::Instant::now() + Duration::from_millis(400);
        }
        if out.len() > 60_000 { break }
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AgentItem;

    #[test]
    fn a_share_keeps_the_folder_of_the_controller() {
        let at = |d: i64, f: &str| (d, f.to_string(), false, 15);
        assert_eq!(kept(&at(203, "a"), &at(203, "a"), true, true).unwrap(), None);
        assert!(kept(&at(203, "a"), &at(203, "Test"), true, true).unwrap().unwrap().contains("Test"));
        assert!(kept(&at(203, "a"), &at(203, "Test"), false, true).is_err(), "a folder that was typed and not taken is told");
        assert!(kept(&at(44, "a"), &at(44, "Test"), true, false).is_err());
        assert!(kept(&at(203, "a"), &at(0, "a"), true, true).is_err());
    }
    #[test]
    fn a_photo_store_is_known_by_its_driver_and_not_by_its_type() {
        let one = |id: i64, kind: i64, file: &str| format!("<item><id>{id}</id><name>x</name><type>{kind}</type><itemdata><config_data_file>{file}</config_data_file></itemdata></item>");
        // 7 is what Network File Storage gets in a real project (4.3.0).
        let r = Element::parse(&format!("<c4soap><systemitems>{}{}{}</systemitems></c4soap>", one(203, 7, "control4_network_mediastorage.c4i"), one(44, 6, "control4_hc1000.c4i"), one(31, 7, "light_v2.c4i"))).unwrap();
        assert_eq!(decode::item_tree(&r).iter().filter(|n| store(n)).map(|n| n.id).collect::<Vec<_>>(), [203, 44]);
    }

    #[test]
    fn a_button_screen_keeps_the_ids_of_its_buttons() {
        let old = Element::parse("<screen roomid=\"21\"><id>2</id><name>Moods</name><buttons><button><id>21202</id><name>Party</name><title>button1</title></button><button><id>21206</id><name>Calm</name><title>button3</title></button></buttons></screen>").unwrap();
        let want = ["Party & Fun".to_string(), "New".into(), "Calm".into()];
        let x = Element::parse(&screen_xml(21, 2, "Moods", &want, Some(&old))).unwrap();
        let ids: Vec<Option<i64>> = x.find_all("buttons/button").iter().map(|b| child_i64(b, "id")).collect();
        assert_eq!(ids, [Some(21202), Some(21204), Some(21206)]);
        assert_eq!(free_screen_id(&[old.clone()], 21), 1);
        // Room 20 with screen 12 would give 21202 too.
        let many: Vec<Element> = (1..12).map(|i| Element::parse(&screen_xml(5, i, "x", &["a".into()], None)).unwrap()).chain([old.clone()]).collect();
        assert_eq!(free_screen_id(&many, 20), 13);
        assert!(screen_is(&x, "Moods", &want) && !screen_is(&old, "Moods", &want));
        let names = Names::from_pairs(&[(21, "Den", 21, "Den")]);
        assert_eq!(screen_json(&x, &names)["buttons"][0]["name"], "Party & Fun");
    }
    #[test]
    fn the_access_code_never_comes_out() {
        let item = Element::parse("<item><id>613</id><name>Access</name><type>9</type><itemdata><config_data_file>control4_agent_access.c4i</config_data_file></itemdata><state>&lt;control4_agent_access&gt;&lt;code&gt;4711&lt;/code&gt;&lt;is_active&gt;True&lt;/is_active&gt;&lt;settings&gt;Locked&lt;/settings&gt;&lt;/control4_agent_access&gt;</state></item>").unwrap();
        let out = crate::generic::view(&AgentItem::from_element(&item), &Names::default()).to_string();
        assert!(!out.contains("4711"), "{out}");
        let s = Element::parse("<control4_agent_access><hide_digits>True</hide_digits><is_active>True</is_active><access_code>4711</access_code><favorites>Hidden</favorites><settings>Locked</settings><lock_screen>Hidden</lock_screen><lock_timeout>5</lock_timeout></control4_agent_access>").unwrap();
        let v = access_json(613, &s, true);
        assert!(!v.to_string().contains("4711"), "{v}");
        assert_eq!((v["active"].as_bool(), v["lock_screen"].as_str(), v["lock_minutes"].as_i64(), v["has_code"].as_bool()), (Some(true), Some("Hidden"), Some(5), Some(true)));
        let lock = |k: &str| v["locks"].as_array().unwrap().iter().find(|l| l["key"] == k).cloned();
        assert_eq!(lock("favorites").unwrap()["value"], "Hidden");
        assert!(lock("routines").is_none(), "3.4.2 has no routines");
    }
    #[test]
    fn the_controllers_own_agents_stay() {
        assert!(stays("Color", "") && stays("House colors", "control4_agent_color") && stays("My schedule", "control4_agent_scheduler") && stays("Z-Wave", "control4_agent_zwave"));
        assert!(!stays("Macros", "control4_agent_macros") && !stays("Weather", ""));
    }
    #[test]
    fn known_agents_are_files_and_unique() {
        for (i, k) in KNOWN.iter().enumerate() { assert!(k.0.ends_with(".c4i") && !KNOWN[..i].iter().any(|o| o.0 == k.0)); }
    }
}
