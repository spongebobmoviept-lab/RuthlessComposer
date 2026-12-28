//! Announcements: a sound in rooms and on touch screens, with a picture and words on the screens.
//!
//! The record and the commands (small letters) are measured on 4.3.0 and 3.4.2: F3 of
//! `FACTS-TESTED-AGENTS.md`. A change replaces the whole record, so every save starts from what is
//! stored. `<rooms>` is always sent: without it the Director of 3.4.2 goes down. The agent takes any
//! name and any room, so both are checked here.
//!
//! The sounds and pictures are files on the controller. Its web service lists, takes and deletes them
//! (`/api/v1/agents/announcements/files`, tried on both versions).

use crate::extra::{changed, find, flag, lost, os3, send};
use crate::state::{driver_base, truthy, Names};
use crate::variables::VARIABLES_DEVICE;
use c4_ctx::c4_core::item_type;
use c4_ctx::c4_core::xml::{esc, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// Composer's lists (`buttonAddFile_Click`, `buttonAddImage_Click`).
const SOUNDS: &[&str] = &["wav", "mp3", "aac", "m4a", "flac", "ogg", "wma", "aiff", "aif"];
const PICTURES: &[&str] = &["jpg", "png", "bmp", "gif"];
const BIGGEST: u64 = 100_000_000;
const FILES: &str = "agents/announcements/files";
/// Devices that can show a pop-up, and the touch screens that can play the sound themselves.
const CONTROLLERS: &[&str] = &["control4_hometheatercontroller", "control4_mediacontroller", "control4_minicontroller", "control4_minicontroller_v2", "sony_hcreceiver2800", "sony_hcreceiver5800", "sony_hcreceiver203", "control4_core1", "control4_core3", "control4_core5", "control4_corelite"];
const TOUCH: &str = "uidevice_ts_t";

#[derive(Debug, Clone, PartialEq, Default)]
struct Ann {
    id: i64, name: String, priority: i64, target_time: i64, play_after: i64, kill_after: i64,
    text: String, picture: String, picture_delay: i64, close_after: i64, ok_button: bool, var_device: i64, var_id: i64, var_name: String,
    sound: String, stream: bool, start_delay: i64, stop_delay: i64,
    /// Room and volume, -1: leave it as it is.
    rooms: Vec<(i64, i64)>,
    /// Screen, its room, and whether it is the picture on a TV.
    screens: Vec<(i64, i64, bool)>,
    /// Touch screens that play the sound: screen, room, volume.
    speakers: Vec<(i64, i64, i64)>,
}
fn num(e: Option<&Element>, k: &str) -> i64 { e.and_then(|e| e.attr(k)).and_then(|v| v.trim().parse().ok()).unwrap_or(0) }
fn word(e: Option<&Element>, k: &str) -> String { e.and_then(|e| e.attr(k)).unwrap_or("").trim().to_string() }
impl Ann {
    /// A new one, as Composer starts it.
    fn new() -> Ann { Ann { close_after: 30_000, ok_button: true, start_delay: 500, ..Ann::default() } }
    fn read(a: &Element) -> Ann {
        let (v, s, me) = (a.child("video"), a.child("audio"), Some(a));
        let volume = |r: &Element| r.attr("volume").and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        Ann {
            id: num(me, "id"), name: word(me, "name"), priority: num(me, "priority"), target_time: num(me, "targettime"), play_after: num(me, "playafter"), kill_after: num(me, "killafter"),
            text: word(v, "text"), picture: word(v, "file"), picture_delay: num(v, "delay"), close_after: num(v, "timeout"), ok_button: truthy(&word(v, "OKButton")),
            var_device: num(v, "displayID"), var_id: num(v, "variableID"), var_name: word(v, "variableName"),
            sound: word(s, "file"), stream: truthy(&word(s, "isurl")), start_delay: num(s, "delay"), stop_delay: num(s, "delayStop"),
            rooms: a.find_all("rooms/room").into_iter().map(|r| (num(Some(r), "id"), volume(r))).collect(),
            screens: a.find_all("navigators/navigator").into_iter().map(|n| (num(Some(n), "id"), num(Some(n), "room_id"), truthy(&word(Some(n), "onscreen")))).collect(),
            speakers: a.find_all("touchscreens/touchscreen").into_iter().map(|t| (num(Some(t), "id"), num(Some(t), "room_id"), volume(t))).collect(),
        }
    }
    fn xml(&self) -> String {
        let rooms: String = self.rooms.iter().map(|(id, v)| format!("<room id=\"{id}\" volume=\"{v}\"/>")).collect();
        let screens: String = self.screens.iter().map(|(id, room, tv)| format!("<navigator id=\"{id}\" room_id=\"{room}\" onscreen=\"{}\"/>", flag(*tv))).collect();
        let speakers: String = self.speakers.iter().map(|(id, room, v)| format!("<touchscreen id=\"{id}\" room_id=\"{room}\" volume=\"{v}\"/>")).collect();
        format!(
            "<announcement id=\"{}\" name=\"{}\" priority=\"{}\" targettime=\"{}\" playafter=\"{}\" killafter=\"{}\" dynamic=\"False\" advanced=\"{}\">\
             <video file=\"{}\" text=\"{}\" delay=\"{}\" timeout=\"{}\" displayID=\"{}\" variableID=\"{}\" variableName=\"{}\" OKButton=\"{}\"/>\
             <audio isurl=\"{}\" file=\"{}\" delay=\"{}\" delayStop=\"{}\"/><rooms>{rooms}</rooms><navigators>{screens}</navigators><touchscreens>{speakers}</touchscreens></announcement>",
            self.id, esc(&self.name), self.priority, self.target_time, self.play_after, self.kill_after, flag(!self.stream),
            esc(&self.picture), esc(&self.text), self.picture_delay, self.close_after, self.var_device, self.var_id, esc(&self.var_name), flag(self.ok_button),
            flag(self.stream), esc(&self.sound), self.start_delay, self.stop_delay,
        )
    }
    fn json(&self, names: &Look) -> Value {
        let volume = |v: i64| if v < 0 { Value::Null } else { json!(v) };
        json!({
            "id": self.id, "name": self.name, "priority": self.priority, "target_time_s": self.target_time, "force_after_s": self.play_after, "not_after_s": self.kill_after,
            "text": self.text, "picture": self.picture, "picture_delay_ms": self.picture_delay, "close_after_ms": self.close_after, "ok_button": self.ok_button,
            "variable_id": (self.var_id != 0).then_some(self.var_id), "variable_device": (self.var_id != 0).then_some(self.var_device), "variable": self.var_name,
            "sound": self.sound, "stream": self.stream, "start_delay_ms": self.start_delay, "stop_delay_ms": self.stop_delay,
            "rooms": self.rooms.iter().map(|(id, v)| json!({ "id": id, "name": names.names.label(*id), "volume": volume(*v) })).collect::<Vec<_>>(),
            "screens": self.screens.iter().map(|(id, room, tv)| json!({ "id": id, "name": names.screen(*id), "room_id": room, "tv": tv })).collect::<Vec<_>>(),
            "speakers": self.speakers.iter().map(|(id, room, v)| json!({ "id": id, "name": names.screen(*id), "room_id": room, "volume": volume(*v) })).collect::<Vec<_>>(),
        })
    }
    /// What the controller kept, next to what it was sent. The number is its own when it is new, OS 3
    /// has no priority and no times, and OS 4 puts the rooms in the order of their numbers.
    fn first_difference(&self, kept: &Ann, old: bool) -> Option<&'static str> {
        let (mut a, mut b) = (self.clone(), kept.clone());
        for x in [&mut a, &mut b] { x.rooms.sort(); x.screens.sort(); x.speakers.sort(); }
        b.id = a.id;
        if old { (b.priority, b.target_time, b.play_after, b.kill_after) = (a.priority, a.target_time, a.play_after, a.kill_after); }
        if a == b { return None }
        Some(if a.name != b.name { "name" } else if a.sound != b.sound || a.stream != b.stream { "sound" } else if a.rooms != b.rooms { "rooms" }
            else if a.screens != b.screens { "screens" } else if a.speakers != b.speakers { "touch screens that play" }
            else if (a.start_delay, a.stop_delay, a.picture_delay) != (b.start_delay, b.stop_delay, b.picture_delay) { "delay" }
            else if (a.priority, a.target_time, a.play_after, a.kill_after) != (b.priority, b.target_time, b.play_after, b.kill_after) { "priority or times" } else { "picture or text" })
    }
}

async fn all(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Ann>> { Ok(send(ctx, agent, "get_announcements", &[]).await?.iter("announcement").map(Ann::read).collect()) }
async fn agent(ctx: &Ctx) -> AreaResult<i64> { find(ctx, "agent_announcements", "Announcements").await }

/// Whether a device can show an announcement, by its driver file: the part the agent goes by, and whether it is the picture on a TV.
pub fn shows(driver: &str) -> Option<(&'static str, bool)> {
    let base = driver_base(driver);
    if CONTROLLERS.contains(&base.as_str()) { Some(("controller", true)) } else if base.starts_with(TOUCH) { Some(("uidevice", false)) } else { None }
}

/// A screen that can show a pop-up: its part the agent goes by, its room, a TV picture or not.
struct Screen { id: i64, name: String, room: i64, tv: bool }
struct Look { names: Names, screens: Vec<Screen> }
impl Look {
    fn screen(&self, id: i64) -> String {
        self.screens.iter().find(|s| s.id == id).map(|s| format!("{} > {}", self.names.label(s.room), s.name)).unwrap_or_else(|| self.names.label(id))
    }
}
async fn look(ctx: &Ctx) -> AreaResult<Look> {
    let items = ctx.items().await?;
    let names = Names::load(ctx).await?;
    let mut out = Vec::new();
    for d in items.of_type(item_type::DRIVER) {
        let Some((part, tv)) = shows(d.driver_file.as_deref().unwrap_or("")) else { continue };
        // The hardware itself is skipped by the agent without a word: only this part counts.
        let Some(p) = d.children.iter().find(|c| driver_base(c.driver_file.as_deref().unwrap_or("")) == part) else { continue };
        out.push(Screen { id: p.id, name: d.name.clone(), room: names.room_id(d.id), tv });
    }
    Ok(Look { names, screens: out })
}
/// Whether a room can play what the controller plays; unknown when it does not say.
async fn has_sound(ctx: &Ctx, room: i64) -> Option<bool> {
    let r = send(ctx, room, "IS_DIGITAL_AUDIO_ENABLED", &[("id", &room.to_string())]).await.ok()?;
    let v = r.descendants().find(|e| e.name == "digital_audio_enabled")?.text.trim().to_string();
    Some(truthy(&v))
}

pub async fn all_names(ctx: &Ctx) -> AreaResult<Vec<String>> { Ok(all(ctx, agent(ctx).await?).await?.into_iter().map(|a| a.name).collect()) }

/// `announcements`: the list, and what one can be made of. `ask`: also which rooms can play, a question to each of them.
pub async fn list(ctx: &Ctx, ask: bool) -> AreaResult {
    let id = agent(ctx).await?;
    let look = look(ctx).await?;
    let list: Vec<Value> = all(ctx, id).await?.iter().map(|a| a.json(&look)).collect();
    let items = ctx.items().await?;
    let mut rooms = Vec::new();
    for r in items.rooms() {
        let sound = if ask { *ctx.cached(&format!("agents:sound:{}", r.id), std::time::Duration::from_secs(60), || async { Ok(has_sound(ctx, r.id).await) }).await? } else { None };
        rooms.push(json!({ "id": r.id, "name": r.name, "sound": sound }));
    }
    rooms.sort_by_key(|r| r["name"].as_str().unwrap_or("").to_lowercase());
    let screens: Vec<Value> = look.screens.iter().map(|s| json!({ "id": s.id, "name": s.name, "room_id": s.room, "room": look.names.label(s.room), "tv": s.tv })).collect();
    Ok(json!({ "agent_id": id, "announcements": list, "rooms": rooms, "screens": screens, "priority": !os3(ctx) }))
}

fn change(a: &mut Ann, args: &Args) -> AreaResult<()> {
    if let Some(n) = args.opt_str("name")? { a.name = n.trim().to_string(); }
    if let Some(s) = args.opt_str("sound")? {
        a.sound = s.trim().to_string();
        let low = a.sound.to_ascii_lowercase();
        a.stream = low.starts_with("http://") || low.starts_with("https://");
    }
    if let Some(t) = args.opt_str("text")? { a.text = t.trim().to_string(); }
    if let Some(p) = args.opt_str("picture")? { a.picture = p.trim().to_string(); }
    if let Some(b) = args.opt_bool("ok_button")? { a.ok_button = b; }
    for (k, min, max, to) in [
        ("start_delay_ms", 0, 100_000, &mut a.start_delay), ("stop_delay_ms", 0, 100_000, &mut a.stop_delay), ("picture_delay_ms", 0, 100_000, &mut a.picture_delay), ("close_after_ms", 1000, 3_600_000, &mut a.close_after),
        ("priority", 0, 2, &mut a.priority), ("target_time_s", 0, 86_400, &mut a.target_time), ("force_after_s", 0, 86_400, &mut a.play_after), ("not_after_s", 0, 86_400, &mut a.kill_after),
    ] {
        if let Some(n) = args.opt_i64(k)?.filter(|n| n != to) {
            if !(min..=max).contains(&n) { return Err(AreaError::bad_request(format!("{k} goes from {min} to {max}."))) }
            *to = n;
        }
    }
    Ok(())
}
/// `[{ id, volume }]`; no volume: leave it as it is.
fn volumes(args: &Args, key: &str) -> AreaResult<Option<Vec<(i64, i64)>>> {
    let Some(v) = args.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let list = v.as_array().ok_or_else(|| AreaError::bad_request(format!("{key} is a list of {{ id, volume }}.")))?;
    let mut out: Vec<(i64, i64)> = Vec::new();
    for r in list {
        let id = r["id"].as_i64().or(r.as_i64()).ok_or_else(|| AreaError::bad_request(format!("{key} is a list of {{ id, volume }}.")))?;
        let volume = r["volume"].as_i64().unwrap_or(-1);
        if !(-1..=100).contains(&volume) { return Err(AreaError::bad_request("A volume goes from 0 to 100.")) }
        if !out.iter().any(|o| o.0 == id) { out.push((id, volume)); }
    }
    Ok(Some(out))
}

/// `announcement_save`: without `id` a new one, which starts like `copy_of`. What is not given stays.
pub async fn save(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = agent(ctx).await?;
    let there = all(ctx, agent).await?;
    let id = args.opt_i64("id")?;
    let one = |i: i64| there.iter().find(|a| a.id == i).cloned().ok_or_else(|| AreaError::not_found(format!("There is no announcement {i}.")));
    let old = id.map(one).transpose()?;
    let was = match args.opt_i64("copy_of")? { Some(i) if id.is_none() => Ann { id: Ann::new().id, name: String::new(), ..one(i)? }, _ => old.clone().unwrap_or_else(Ann::new) };
    let mut a = was.clone();
    change(&mut a, args)?;
    if a.name.is_empty() { return Err(AreaError::bad_request("An announcement needs a name.")) }
    if os3(ctx) && ["priority", "target_time_s", "force_after_s", "not_after_s"].iter().any(|k| args.get(k).and_then(Value::as_i64).unwrap_or(0) != 0) { return Err(AreaError::bad_request("OS 3 keeps no priority and no times to play by. They came with OS 4.")) }
    if there.iter().any(|o| Some(o.id) != id && o.name.eq_ignore_ascii_case(&a.name)) { return Err(AreaError::conflict(format!("There is already an announcement called \"{}\".", a.name))) }
    // The agent takes any file name, and then plays nothing.
    for (now, before, what) in [(&a.sound, &was.sound, "sound"), (&a.picture, &was.picture, "picture")] {
        if now.is_empty() || now == before || what == "sound" && a.stream { continue }
        if kind(now) != what { return Err(AreaError::bad_request(format!("{now} is not a {what}."))) }
        if names(ctx).await.is_ok_and(|files| !has(&files, now)) { return Err(AreaError::conflict(format!("{now} is not on the controller. Add the file first."))) }
    }
    let items = ctx.items().await?;
    if let Some(rooms) = volumes(args, "rooms")? {
        if let Some((r, _)) = rooms.iter().find(|(r, _)| !items.rooms().iter().any(|n| n.id == *r)) { return Err(AreaError::not_found(format!("There is no room {r}."))) }
        a.rooms = rooms;
    }
    let look = look(ctx).await?;
    let can = &look.screens;
    if let Some(want) = args.get("screens").filter(|v| !v.is_null()) {
        let ids: Vec<i64> = want.as_array().ok_or_else(|| AreaError::bad_request("screens is a list of numbers."))?.iter().filter_map(|v| v.as_i64().or(v["id"].as_i64())).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        let known = a.screens.clone();
        a.screens = ids.iter().map(|id| {
            can.iter().find(|s| s.id == *id).map(|s| (s.id, s.room, s.tv)).or_else(|| known.iter().find(|k| k.0 == *id).copied())
                .ok_or_else(|| AreaError::bad_request(format!("{id} is not a screen that can show an announcement.")))
        }).collect::<AreaResult<_>>()?;
    }
    if let Some(list) = volumes(args, "speakers")? {
        let known = a.speakers.clone();
        a.speakers = list.iter().map(|(id, v)| {
            can.iter().find(|s| s.id == *id && !s.tv).map(|s| (s.id, s.room, *v)).or_else(|| known.iter().find(|k| k.0 == *id).map(|k| (k.0, k.1, *v)))
                .ok_or_else(|| AreaError::bad_request(format!("{id} is not a touch screen that can play a sound.")))
        }).collect::<AreaResult<_>>()?;
    }
    // The value of a variable takes the place of the text.
    if let Some(v) = args.get("variable_id") {
        match v.as_i64().filter(|v| *v != 0) {
            None => (a.var_device, a.var_id, a.var_name) = (0, 0, String::new()),
            Some(v) => {
                let name = crate::variables::custom(ctx, v).await?.name;
                (a.var_device, a.var_id, a.var_name) = (VARIABLES_DEVICE, v, name);
            }
        }
    }
    let r = send(ctx, agent, if id.is_some() { "modify_announcement" } else { "add_announcement" }, &[("announcement", &a.xml())]).await?;
    changed(ctx);
    let new = match id { Some(i) => i, None => r.descendants().find(|e| e.name == "success").and_then(|e| e.text.trim().parse().ok()).or_else(|| r.text.trim().parse().ok()).unwrap_or(0) };
    let kept = all(ctx, agent).await?.into_iter().find(|k| k.id == new).ok_or_else(|| lost("the announcement is not in the list"))?;
    if let Some(what) = a.first_difference(&kept, os3(ctx)) { return Err(lost(&format!("the {what} is different from what was sent")).with_detail(kept.json(&look))) }
    let mut v = kept.json(&look);
    v["undo"] = match old { None => json!([{ "op": "announcement_remove", "args": { "id": new } }]), Some(o) => json!([{ "op": "announcement_save", "args": back(&o, &look) }]) };
    Ok(v)
}
/// The arguments that make an announcement what it was.
fn back(o: &Ann, look: &Look) -> Value {
    let mut v = o.json(look);
    let m = v.as_object_mut().unwrap();
    m.insert("variable_id".into(), json!(if o.var_device == VARIABLES_DEVICE { o.var_id } else { 0 }));
    for k in ["stream", "variable", "variable_device"] { m.remove(k); }
    v
}

pub async fn remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = agent(ctx).await?;
    let old = all(ctx, agent).await?.into_iter().find(|a| a.id == id).ok_or_else(|| AreaError::not_found(format!("There is no announcement {id}.")))?;
    let mut make = back(&old, &look(ctx).await?);
    make.as_object_mut().unwrap().remove("id");
    let gone = if old.var_id != 0 && old.var_device != VARIABLES_DEVICE { vec![format!("{}: the variable \"{}\" it shows. Pick it again.", old.name, old.var_name)] } else { vec![] };
    let kept = crate::back::keep(ctx, "announcement", agent, id, &old.name, make, gone).await;
    send(ctx, agent, "remove_announcement", &[("id", &id.to_string())]).await?;
    changed(ctx);
    if all(ctx, agent).await?.iter().any(|a| a.id == id) { return Err(lost("the announcement is still there")) }
    Ok(kept.answer(ctx, json!({ "id": id, "removed": true })).await)
}
/// Plays it now, in its rooms and on its screens. A missing file makes no sound and no complaint, so
/// the file is looked for first.
pub async fn run(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = agent(ctx).await?;
    let a = all(ctx, agent).await?.into_iter().find(|a| a.id == id).ok_or_else(|| AreaError::not_found(format!("There is no announcement {id}.")))?;
    if a.rooms.is_empty() && a.screens.is_empty() && a.speakers.is_empty() { return Err(AreaError::conflict(format!("\"{}\" has no rooms and no screens yet.", a.name))) }
    let files = names(ctx).await.unwrap_or_default();
    let gone: Vec<&str> = [(&a.sound, a.stream), (&a.picture, false)].into_iter().filter(|(f, url)| !f.is_empty() && !url && !files.is_empty() && !has(&files, f)).map(|(f, _)| f.as_str()).collect();
    if !gone.is_empty() { return Err(AreaError::conflict(format!("{} is not on the controller. Add the file first.", gone.join(" and ")))) }
    send(ctx, agent, "execute_announcement", &[("id", &id.to_string())]).await?;
    Ok(json!({ "id": id, "name": a.name, "sent": true, "note": "The controller does not say whether it was heard." }))
}

// ------------------------------------------------------------------ files

/// A sound without an ending is a .wav (Composer).
fn has(files: &[String], f: &str) -> bool { files.iter().any(|x| x.eq_ignore_ascii_case(f) || x.eq_ignore_ascii_case(&format!("{f}.wav"))) }
fn ending(f: &str) -> String { f.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default() }
fn kind(f: &str) -> &'static str { let e = ending(f); if PICTURES.contains(&e.as_str()) || e == "jpeg" { "picture" } else if SOUNDS.contains(&e.as_str()) || e.is_empty() { "sound" } else { "other" } }
fn path_of(name: &str) -> String {
    let coded: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("{FILES}/{coded}")
}
async fn virtual_one(ctx: &Ctx) -> bool { ctx.call("GetDirectorInfo", &[]).await.is_ok_and(|r| c4_ctx::c4_core::decode::director_info(&r.root).is_pc()) }
async fn names(ctx: &Ctx) -> AreaResult<Vec<String>> {
    let raw = match ctx.rest().await?.request("GET", FILES, None, true, None).await {
        Ok(r) => r,
        // A virtual controller on a computer mostly has no web service at all, and then no place for such files.
        Err(e) => return Err(if virtual_one(ctx).await { AreaError::unsupported("This is a virtual controller: Control4's controller software on a computer. It keeps no sound or picture files. On a real controller this works.") } else { e.into() }),
    };
    let v: Value = serde_json::from_slice(&raw).map_err(|_| AreaError::new(502, "bad_reply", "The controller's web service did not send a list of files."))?;
    Ok(v.as_array().into_iter().flatten().filter_map(|f| f.as_str().or(f["name"].as_str())).map(str::to_string).collect())
}
pub async fn files(ctx: &Ctx) -> AreaResult {
    let mut list = names(ctx).await?;
    list.sort_by_key(|f| f.to_lowercase());
    // Without the agent the files are still there, and nothing uses them.
    let used: Vec<Ann> = match agent(ctx).await { Ok(a) => all(ctx, a).await?, Err(_) => vec![] };
    let rows: Vec<Value> = list.iter().map(|f| json!({
        "name": f, "kind": kind(f),
        "used_by": used.iter().filter(|a| f.eq_ignore_ascii_case(&a.picture) || !a.stream && has(std::slice::from_ref(f), &a.sound)).map(|a| a.name.as_str()).collect::<Vec<_>>(),
    })).collect();
    Ok(json!({ "files": rows, "sounds": SOUNDS, "pictures": PICTURES }))
}
/// Right after the agent was added the controller can answer the first file with HTTP 500 and take the same one a moment
/// later. It said no by itself, and the name is the same, so a second try cannot make two. No other error is tried again.
async fn twice<T, E: std::fmt::Display, F: std::future::Future<Output = Result<T, E>>>(wait: std::time::Duration, send: impl Fn() -> F) -> Result<T, E> {
    match send().await {
        Err(e) if e.to_string().contains("HTTP 500") => { tokio::time::sleep(wait).await; send().await }
        r => r,
    }
}
/// Puts a sound or picture of this computer on the controller, and reads the list again.
pub async fn file_add(ctx: &Ctx, args: &Args) -> AreaResult {
    let path = std::path::PathBuf::from(args.str("path")?.trim());
    let own = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    let name = args.opt_str("name")?.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&own).to_string();
    if name.is_empty() || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) { return Err(AreaError::bad_request("That is not a file name.")) }
    if ending(&name).is_empty() || kind(&name) == "other" { return Err(AreaError::bad_request(format!("Only sounds ({}) and pictures ({}).", SOUNDS.join(", "), PICTURES.join(", ")))) }
    let size = std::fs::metadata(&path).map_err(|_| AreaError::not_found(format!("There is no file {}.", path.display())))?.len();
    if size == 0 { return Err(AreaError::bad_request("The file is empty.")) }
    if size > BIGGEST { return Err(AreaError::bad_request("The file is too big. 100 MB is the limit.")) }
    let before = names(ctx).await?;
    if has(&before, &name) && !args.bool_or("replace", false)? { return Err(AreaError::conflict(format!("{name} is already on the controller. Send replace: true to put this one in its place."))) }
    let data = std::fs::read(&path).map_err(|e| AreaError::bad_request(format!("The file cannot be read: {e}.")))?;
    let (rest, at) = (ctx.rest().await?, path_of(&name));
    twice(std::time::Duration::from_millis(1500), || rest.request("PUT", &at, Some(data.clone()), true, Some("application/octet-stream"))).await?;
    changed(ctx);
    if !names(ctx).await?.contains(&name) { return Err(lost("the file is not in the list")) }
    let undo = if has(&before, &name) { json!([]) } else { json!([{ "op": "announcement_file_remove", "args": { "name": name } }]) };
    Ok(json!({ "name": name, "bytes": size, "kind": kind(&name), "undo": undo, "no_undo": "the file that was there was replaced" }))
}
pub async fn file_remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = args.str("name")?;
    if !names(ctx).await?.iter().any(|f| f == name) { return Err(AreaError::not_found(format!("{name} is not on the controller."))) }
    ctx.rest().await?.request("DELETE", &path_of(name), None, true, None).await?;
    changed(ctx);
    if names(ctx).await?.iter().any(|f| f == name) { return Err(lost("the file is still there")) }
    Ok(json!({ "name": name, "removed": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What 4.3.0 gave back for a full record (F3): small letters, `audio` before `video`.
    const KEPT: &str = r#"<announcement id="4" name="Door &amp; bell" priority="1" targettime="10" playafter="20" killafter="30" dynamic="false" advanced="true"><audio isurl="false" file="chime.wav" delay="500" delayStop="250"/><video file="front.jpg" text="Someone is at the door" delay="0" timeout="10000" displayID="0" variableID="0" variableName="" OKButton="true"/><rooms><room id="5" volume="40"/><room id="6" volume="-1"/></rooms><navigators><navigator id="30" room_id="5" onscreen="false"/></navigators><touchscreens><touchscreen id="30" room_id="5" volume="-1"/></touchscreens></announcement>"#;

    #[tokio::test]
    async fn a_file_refused_with_500_goes_once_more_and_nothing_else_does() {
        for (says, fails, sent, ok) in [("HTTP 500", 1, 2, true), ("HTTP 500", 9, 2, false), ("HTTP 401", 1, 1, false), ("no answer in time", 1, 1, false)] {
            let n = std::cell::Cell::new(0);
            let r = twice(std::time::Duration::ZERO, || { n.set(n.get() + 1); let r = if n.get() <= fails { Err(says) } else { Ok(()) }; async move { r } }).await;
            assert_eq!((n.get(), r.is_ok()), (sent, ok), "{says}");
        }
    }
    #[test]
    fn a_record_survives_reading_and_writing() {
        let a = Ann::read(&Element::parse(KEPT).unwrap());
        assert_eq!((a.id, a.name.as_str(), a.rooms.as_slice()), (4, "Door & bell", [(5, 40), (6, -1)].as_slice()));
        let b = Ann::read(&Element::parse(&a.xml()).unwrap());
        assert_eq!(a, b);
        // The Director of 3.4.2 goes down without <rooms>.
        assert!(Ann::new().xml().contains("<rooms></rooms>"));
    }
    #[test]
    fn os3_keeps_no_priority_and_that_is_no_loss() {
        let a = Ann::read(&Element::parse(KEPT).unwrap());
        let mut old = a.clone();
        (old.id, old.priority, old.target_time, old.play_after, old.kill_after) = (9, 0, 0, 0, 0);
        assert_eq!(a.first_difference(&old, true), None);
        assert_eq!(a.first_difference(&old, false), Some("priority or times"));
        old.sound = "other.wav".into();
        assert_eq!(a.first_difference(&old, true), Some("sound"));
    }
    #[test]
    fn the_order_of_the_rooms_is_no_difference() {
        let a = Ann::read(&Element::parse(KEPT).unwrap());
        let mut b = a.clone();
        b.rooms.reverse();
        assert_eq!(a.first_difference(&b, false), None);
        b.rooms[0].1 = 77;
        assert_eq!(a.first_difference(&b, false), Some("rooms"));
    }
    #[test]
    fn a_web_address_is_a_stream() {
        let mut a = Ann::new();
        change(&mut a, &Args::new(json!({ "sound": "https://example.com/bell.mp3", "start_delay_ms": 0 }))).unwrap();
        assert!(a.stream && a.xml().contains("advanced=\"False\"") && a.start_delay == 0);
        change(&mut a, &Args::new(json!({ "sound": "bell" }))).unwrap();
        assert!(!a.stream && has(&["BELL.wav".to_string()], "bell"));
        assert!(change(&mut a, &Args::new(json!({ "priority": 3 }))).is_err());
        assert_eq!(path_of("my bell+1.wav"), "agents/announcements/files/my%20bell%2B1.wav");
    }
    #[test]
    fn a_room_without_a_volume_keeps_its_own() {
        let v = volumes(&Args::new(json!({ "rooms": [{ "id": 5 }, { "id": 6, "volume": 30 }, { "id": 5, "volume": 1 }] })), "rooms").unwrap().unwrap();
        assert_eq!(v, [(5, -1), (6, 30)]);
        assert!(volumes(&Args::new(json!({ "rooms": [{ "id": 5, "volume": 101 }] })), "rooms").is_err());
    }
}
