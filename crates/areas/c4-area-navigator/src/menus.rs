//! The menus of a room: which devices the homeowner sees, and in which order. This is what
//! Composer shows under Room > Navigator, "Device Visibility and Display Order".
//!
//! Wire shape, from `engine/device_setup.py` (`Setup.room`, which copies a room's own setup to
//! a live room): `SET_<MENU>_DEVICE_ORDER` to the room (`SET_LIGHT_SCENE_ORDER` for the
//! lighting scenes) with one parameter `DEVICE_DATA_XML`:
//! `<devicedata><device><deviceid/><order/><hidden/></device>...</devicedata>`, always the
//! whole list: what is shown first, numbered from 1, then what is hidden, numbered on.
//!
//! What a menu holds is asked of the room itself, the way Composer does it (`roomdevice`,
//! `GetLightDevices` and its neighbours): `GET_<MENU>_DEVICES` answers what the homeowner sees, in
//! order, and the same with the parameter `hidden` = 1 (INT) answers the rest; the media menus also
//! take `storage` = 1. The answer is `<sources><source><id/><type/></source></sources>`, for the
//! lighting scenes `<items><item><id/><name/></item></items>`. The room's saved `<state>` is NOT
//! the menu: a room saves a list only after its order was set once (Lights, Shades and Locks &
//! Sensors were empty there), and it keeps devices the menu itself leaves out (a receiver under
//! Music). Seen on a sealed 4.3.0, 2026-12-23. The state is only the fallback for a room that
//! does not know the question. `menu_set` and `menu_apply` are proven on a controller.
//!
//! The question with `hidden` = 1 is not always a look: for the menus with entries of their own (Now
//! Playing, Cameras, ...) the Director first puts the ones that are missing into the room's saved list, and so
//! changes the project. Seen on a sealed 4.3.0: a room's `<state>` before and after. So a look asks it only where
//! it has nothing left to put in, see [`look`]. Four menus (Channels, Movies, Music, Stations) have no saved list
//! until somebody asks for them, and then every question makes one: a look says that the menu is not made yet, and
//! `menu_make` makes it. (A list that is there gets a device that was connected since; that belongs to the connecting.)

use crate::model::{self, MenuEntry, Project, RoomSettings, MENUS};
use crate::{need_room, read_room_state};
use c4_ctx::c4_core::{cmd_param, item_type, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};
use std::collections::HashMap;
use std::time::Duration;

/// The number the Director uses for "no device": never an entry of a menu.
const NO_DEVICE: i64 = 4_294_967_295;

/// How the room is asked for each menu: `(list name, question, with storage = 1)`.
const ASK: &[(&str, &str, bool)] = &[
    ("Comfort", "GET_COMFORT_DEVICES", false),
    ("Light", "GET_LIGHT_DEVICES", false),
    ("Listen", "GET_LISTEN_DEVICES", true),
    ("Security", "GET_SECURITY_DEVICES", false),
    ("Blind", "GET_BLIND_DEVICES", false),
    ("Watch", "GET_WATCH_DEVICES", true),
    ("Camera", "GET_CAMERA_DEVICES", false),
    ("TV", "GET_TV_DEVICES", true),
    ("LightScene", "GET_LIGHT_SCENES", false),
    ("ContactRelay", "GET_CONTACTRELAY_DEVICES", false),
    ("Movie", "GET_MOVIE_DEVICES", true),
    ("Music", "GET_MUSIC_DEVICES", true),
    ("Pool", "GET_POOL_DEVICES", false),
    ("Radio", "GET_RADIO_DEVICES", true),
];

/// The ids in a room's answer to one of these questions, in the room's order. `None`: the room
/// did not know the question (it then answers an empty `<devicecommand/>`).
pub fn ids_in(root: &Element) -> Option<Vec<i64>> {
    let id = |e: &Element| e.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()).filter(|i| *i != NO_DEVICE);
    if let Some(list) = root.iter("sources").next() {
        return Some(list.children_named("source").filter_map(id).collect());
    }
    root.iter("items").next().map(|list| list.children_named("item").filter_map(id).collect())
}

/// A menu from its two answers: what is shown, numbered from 1, then what is hidden.
pub fn entries(shown: &[i64], hidden: &[i64]) -> Vec<MenuEntry> {
    let rest = hidden.iter().filter(|d| !shown.contains(d));
    shown
        .iter()
        .map(|d| (*d, false))
        .chain(rest.map(|d| (*d, true)))
        .enumerate()
        .map(|(i, (device, hidden))| MenuEntry { device, order: i as u64 + 1, hidden })
        .collect()
}

/// The entries the Director puts by itself into the saved list of a menu when it is asked for what is hidden.
/// The other menus have none, and asking them changes nothing.
fn put_in(list: &str) -> &'static [i64] {
    match list {
        "Comfort" => &[4_294_966_303, 4_294_966_304, 4_294_966_305, 4_294_966_306],
        "Security" => &[4_294_966_301, 4_294_966_302],
        "Watch" | "TV" | "Movie" => &[4_294_966_295, 4_294_966_296, 4_294_966_307, 4_294_966_308],
        "Listen" | "Music" | "Radio" => &[4_294_966_297, 4_294_966_298, 4_294_966_299, 4_294_966_300],
        _ => &[],
    }
}

/// How the hidden devices of a menu are found out.
#[derive(Debug, PartialEq)]
enum Hidden {
    /// Ask the room: it has nothing to put into its list.
    Ask,
    /// Asking would change the project: these are hidden in the list the room has saved.
    Known(Vec<i64>),
}

/// The menus without a saved list until the first question, and the menu their devices come from.
fn made_when_asked(list: &str) -> Option<&'static str> {
    match list {
        "TV" | "Movie" => Some("Watch"),
        "Music" | "Radio" => Some("Listen"),
        _ => None,
    }
}

/// Whether a room still has to make this menu: its saved list is not there, or is there with nothing in it (a new
/// room has it so). When it makes it, its own entries are in it at least.
fn unmade(list: &str, saved: &RoomSettings) -> bool {
    made_when_asked(list).is_some() && saved.menu(list).is_none_or(<[MenuEntry]>::is_empty)
}

/// The way to look at a menu without changing the project. `saved`: the list the room keeps, if it has one.
fn look(list: &str, saved: Option<&[MenuEntry]>) -> Hidden {
    let saved = saved.unwrap_or(&[]);
    if put_in(list).iter().all(|own| saved.iter().any(|e| e.device == *own)) {
        return Hidden::Ask;
    }
    let mut v: Vec<&MenuEntry> = saved.iter().filter(|e| e.hidden && e.device != NO_DEVICE).collect();
    v.sort_by_key(|e| e.order);
    Hidden::Known(v.iter().map(|e| e.device).collect())
}

/// One menu as the room tells it now, for a look: nothing in the project changes. `None`: the room does not know
/// the question. `saved` is what [`read_room_state`] gave.
pub async fn ask(ctx: &Ctx, room: i64, list: &str, saved: &RoomSettings) -> AreaResult<Option<Vec<MenuEntry>>> {
    ask_by(ctx, room, list, look(list, saved.menu(list))).await
}

async fn ask_by(ctx: &Ctx, room: i64, list: &str, way: Hidden) -> AreaResult<Option<Vec<MenuEntry>>> {
    let Some((_, question, storage)) = ASK.iter().find(|a| a.0 == list) else { return Ok(None) };
    let storage = if *storage { cmd_param("storage", 1, "INT") } else { String::new() };
    let d = ctx.director().await?;
    let Some(shown) = ids_in(&d.send_to_device(room, question, &storage).await?.check()?.root) else { return Ok(None) };
    let hidden = match way {
        Hidden::Known(v) => v,
        Hidden::Ask => {
            let rest = format!("{}{storage}", cmd_param("hidden", 1, "INT"));
            ids_in(&d.send_to_device(room, question, &rest).await?.check()?.root).unwrap_or_default()
        }
    };
    Ok(Some(entries(&shown, &hidden)))
}

/// How another page can look at a menu of a room without changing the project: see [`look_by`].
#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    /// To ask the room in full, hidden entries too, changes nothing here.
    Ask,
    /// The room has not made this menu yet. To ask for it in any way would make it.
    NotMade,
    /// To ask for what is hidden would change the room's saved list. These are the entries, each with whether it is
    /// hidden: what is shown first, in order.
    Is(Vec<(i64, bool)>),
}

/// For another page that shows the same menus: the way to look at one, by its question (`GET_TV_DEVICES`). Before a
/// change of the menu the room has to be asked in full.
pub async fn look_by(ctx: &Ctx, room: i64, question: &str) -> AreaResult<Look> {
    let Some((list, _, _)) = ASK.iter().find(|a| a.1 == question) else { return Ok(Look::Ask) };
    let saved = read_room_state(ctx, room).await?;
    if unmade(list, &saved) {
        // Nothing to watch: no channels and no movies either.
        let from = match made_when_asked(list) {
            Some(of) => ask(ctx, room, of, &saved).await?,
            None => None,
        };
        let empty = from.is_some_and(|m| m.iter().all(|e| model::own_entry(e.device).is_some()));
        return Ok(if empty { Look::Is(Vec::new()) } else { Look::NotMade });
    }
    let way = look(list, saved.menu(list));
    if way == Hidden::Ask {
        return Ok(Look::Ask);
    }
    Ok(ask_by(ctx, room, list, way).await?.map_or(Look::Ask, |m| Look::Is(m.iter().map(|e| (e.device, e.hidden)).collect())))
}

/// One menu, for a change of it: from the room itself, else from what the room has saved. The room may fill in its
/// own entries for this; the change writes the whole list anyway.
async fn menu_now(ctx: &Ctx, room: i64, list: &str) -> AreaResult<Option<Vec<MenuEntry>>> {
    match ask_by(ctx, room, list, Hidden::Ask).await? {
        Some(m) => Ok(Some(m)),
        None => Ok(read_room_state(ctx, room).await?.menu(list).map(<[MenuEntry]>::to_vec)),
    }
}

/// The Navigator settings of a room, with every menu as the room tells it now. Changes nothing: a menu the room has
/// not made yet is left out, unless it can only be empty.
pub async fn read(ctx: &Ctx, room: i64) -> AreaResult<RoomSettings> {
    let saved = read_room_state(ctx, room).await?;
    let mut s = saved.clone();
    for (_, list, _) in MENUS {
        if unmade(list, &saved) {
            s.menus.retain(|(n, _)| n != list);
            continue;
        }
        if let Some(live) = ask(ctx, room, list, &saved).await? {
            match s.menus.iter_mut().find(|(n, _)| n == list) {
                Some(m) => m.1 = live,
                None => s.menus.push((list.to_string(), live)),
            }
        }
    }
    // Nothing to watch: no channels and no movies either.
    for (_, list, _) in MENUS {
        let Some(of) = made_when_asked(list).filter(|_| s.menu(list).is_none()) else { continue };
        if s.menu(of).is_some_and(|m| m.iter().all(|e| model::own_entry(e.device).is_some())) {
            s.menus.push((list.to_string(), Vec::new()));
        }
    }
    Ok(s)
}

/// The same for a change of these menus: one that was not made yet is made, and is named. The others are not asked for,
/// because that would make them too.
async fn read_for(ctx: &Ctx, room: i64, lists: &[(&'static str, &'static str)]) -> AreaResult<(RoomSettings, Vec<&'static str>)> {
    let mut s = read_room_state(ctx, room).await?;
    let made = lists.iter().map(|l| l.0).filter(|l| unmade(l, &s)).collect();
    for (list, _) in lists {
        if let Some(live) = ask_by(ctx, room, list, Hidden::Ask).await? {
            match s.menus.iter_mut().find(|(n, _)| n == list) {
                Some(m) => m.1 = live,
                None => s.menus.push((list.to_string(), live)),
            }
        }
    }
    Ok((s, made))
}
/// The room made these menus because it was asked for them, and nothing takes that back.
fn stays_made(name: &str, menus: &[&str]) -> String {
    let menus: Vec<&str> = menus.iter().map(|l| MENUS.iter().find(|m| m.1 == *l).map_or(*l, |m| m.2)).collect();
    format!("\"{name}\" has an order of its own now for {}. Before it had none, and that cannot be put back", menus.join(", "))
}

/// Op `menu_make`: ask for a menu the room has not made yet, which makes the room save its first order.
pub async fn make(ctx: &Ctx, args: &Args) -> AreaResult {
    let room = args.i64("room")?;
    let (list, label) = menu_of(args.str("menu")?)?;
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    let node = need_room(&project, room)?;
    let makes = unmade(list, &read_room_state(ctx, room).await?);
    let Some(now) = ask_by(ctx, room, list, Hidden::Ask).await? else {
        return Err(AreaError::conflict(format!("\"{}\" has no {label} menu.", node.name)));
    };
    ctx.invalidate("navigator:");
    if unmade(list, &read_room_state(ctx, room).await?) && !now.is_empty() {
        return Err(AreaError::not_confirmed(format!("The room answered, but it did not save its {label} menu.")));
    }
    let one = RoomSettings { menus: vec![(list.to_string(), now)], ..RoomSettings::default() };
    let menu = model::menus_json(&project, &one, &scene_names(ctx, &items).await).as_array().and_then(|m| m.first().cloned());
    Ok(json!({ "room": room, "changed": makes, "confirmed": true, "menu": menu }))
}

/// What the caller wants for one device of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
pub struct Wish {
    /// Device (or lighting scene) id.
    pub id: i64,
    /// Not shown to the homeowner.
    #[serde(default)]
    pub hidden: bool,
}

/// `(list name in the room state, label)` of a menu key.
fn menu_of(key: &str) -> AreaResult<(&'static str, &'static str)> {
    MENUS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, list, label)| (*list, *label))
        .ok_or_else(|| {
            let all: Vec<&str> = MENUS.iter().map(|m| m.0).collect();
            AreaError::bad_request(format!("\"{key}\" is not a menu. The menus are {}.", all.join(", ")))
        })
}

fn command_of(list: &str) -> String {
    match list {
        "LightScene" => "SET_LIGHT_SCENE_ORDER".to_string(),
        other => format!("SET_{}_DEVICE_ORDER", other.to_ascii_uppercase()),
    }
}

/// The ids a homeowner sees, in order.
fn shown(entries: &[MenuEntry]) -> Vec<i64> {
    let mut v: Vec<&MenuEntry> = entries.iter().filter(|e| !e.hidden).collect();
    v.sort_by_key(|e| e.order);
    v.iter().map(|e| e.device).collect()
}

/// The new list: the named devices take the places the named devices had, in the order given.
/// What is not named stays where it is (the menu's own entries among them). Numbered the way
/// Composer numbers it: what is shown from 1, then what is hidden, the long-hidden ones first.
pub fn plan(now: &[MenuEntry], wishes: &[Wish]) -> Vec<MenuEntry> {
    let named: HashMap<i64, bool> = wishes.iter().map(|w| (w.id, w.hidden)).collect();
    let mut next = wishes.iter().filter(|w| !w.hidden).map(|w| w.id);
    let mut order = Vec::new();
    for id in shown(now) {
        if named.contains_key(&id) {
            order.extend(next.next());
        } else {
            order.push(id);
        }
    }
    order.extend(next);
    let mut rest: Vec<&MenuEntry> = now.iter().filter(|e| !order.contains(&e.device)).collect();
    rest.sort_by_key(|e| (!e.hidden, e.order));
    let hidden: Vec<i64> = rest.iter().map(|e| e.device).collect();
    entries(&order, &hidden)
}

/// The ids a homeowner does not see, in the order the room keeps them.
fn unseen(entries: &[MenuEntry]) -> Vec<i64> {
    let mut v: Vec<&MenuEntry> = entries.iter().filter(|e| e.hidden).collect();
    v.sort_by_key(|e| e.order);
    v.iter().map(|e| e.device).collect()
}

/// [`plan`] for the way back: the hidden devices take the order they are named in too. It is what the homeowner gets when
/// one of them is shown again, and Composer lists them so.
fn plan_back(now: &[MenuEntry], wishes: &[Wish]) -> Vec<MenuEntry> {
    let p = plan(now, wishes);
    let (seen, rest) = (shown(&p), unseen(&p));
    let mut hidden: Vec<i64> = wishes.iter().filter(|w| w.hidden && rest.contains(&w.id)).map(|w| w.id).collect();
    hidden.extend(rest.iter().filter(|d| !wishes.iter().any(|w| w.id == **d)));
    entries(&seen, &hidden)
}

fn xml(entries: &[MenuEntry]) -> String {
    let rows: String = entries
        .iter()
        .map(|e| {
            format!(
                "<device><deviceid>{}</deviceid><order>{}</order><hidden>{}</hidden></device>",
                e.device,
                e.order,
                i32::from(e.hidden)
            )
        })
        .collect();
    format!("<devicedata>{rows}</devicedata>")
}

/// The room took the list. Entries of its own ("Movies") come and go by themselves with the devices that have such media,
/// so one that only one side has is no difference.
fn taken(seen: &[i64], want: &[i64]) -> bool {
    let both = |of: &[i64], other: &[i64]| -> Vec<i64> { of.iter().copied().filter(|d| model::own_entry(*d).is_none() || other.contains(d)).collect() };
    both(seen, want) == both(want, seen)
}

/// Send one list and ask the room until it tells the same.
async fn write(ctx: &Ctx, room: i64, list: &str, want: &[MenuEntry]) -> AreaResult<Vec<MenuEntry>> {
    let d = ctx.director().await?;
    d.device_request(room, &command_of(list), &[("DEVICE_DATA_XML", &xml(want))]).await?.check()?;
    ctx.invalidate("navigator:");
    let mut seen = Vec::new();
    for (n, ms) in [100u64, 250, 500, 1000, 1500].into_iter().enumerate() {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        let got = menu_now(ctx, room, list).await?.unwrap_or_default();
        seen = shown(&got);
        // The room needs a moment to put its own entries in or to take them out.
        if seen == shown(want) || n > 0 && taken(&seen, &shown(want)) {
            return Ok(got);
        }
    }
    Err(AreaError::not_confirmed("The controller took the new menu, but the room still has another one.")
        .with_detail(json!({ "sent": shown(want), "read_back": seen })))
}

/// Names of the lighting scenes: the scenes menu holds scene numbers, not project items.
pub async fn scene_names(ctx: &Ctx, items: &Items) -> HashMap<i64, String> {
    let agent = items.of_type(item_type::AGENT).into_iter().find(|a| {
        a.driver_file.as_deref().is_some_and(|f| f.to_ascii_lowercase().contains("agent_adv_lighting"))
            || a.name.eq_ignore_ascii_case("Advanced Lighting")
    });
    let Some(agent) = agent else { return HashMap::new() };
    let Ok(d) = ctx.director().await else { return HashMap::new() };
    match d.get_scene_list(agent.id).await {
        Ok(r) => names_in(&r.root),
        Err(_) => HashMap::new(),
    }
}

fn names_in(root: &Element) -> HashMap<i64, String> {
    root.iter("scene_info")
        .filter_map(|s| {
            let id = s.child_text("scene_id")?.trim().parse().ok()?;
            Some((id, s.child_text("name").unwrap_or("").trim().to_string()))
        })
        .collect()
}

/// Op `menu_set`.
pub async fn set(ctx: &Ctx, args: &Args) -> AreaResult {
    let room = args.i64("room")?;
    let (list, label) = menu_of(args.str("menu")?)?;
    let wishes: Vec<Wish> = args.parse_key("devices")?;
    // Of an undo: the room had not made this menu before.
    let was_unmade = args.bool_or("was_unmade", false)?;
    if wishes.is_empty() && !was_unmade {
        return Err(AreaError::bad_request("Name at least one device."));
    }
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    let node = need_room(&project, room)?;
    let makes = unmade(list, &read_room_state(ctx, room).await?);
    let Some(now) = menu_now(ctx, room, list).await? else {
        return Err(AreaError::conflict(format!("\"{}\" has no {label} menu.", node.name)));
    };
    for (i, w) in wishes.iter().enumerate() {
        if !now.iter().any(|e| e.device == w.id) && model::own_entry(w.id).is_none() {
            return Err(AreaError::bad_request(format!("{} is not in the {label} menu of \"{}\".", w.id, node.name)));
        }
        if wishes[..i].iter().any(|o| o.id == w.id) {
            return Err(AreaError::bad_request(format!("{} is named twice.", w.id)));
        }
    }
    // "Movies" is not there while no device with movies is shown: it comes back with the device, and then gets its place.
    let there = |list: &[MenuEntry]| -> Vec<Wish> { wishes.iter().copied().filter(|w| list.iter().any(|e| e.device == w.id)).collect() };
    // The way back of a change: what is hidden has an order too.
    let whole = args.bool_or("hidden_order", false)?;
    let plan = if whole { plan_back } else { plan };
    let (was, want) = (as_it_was(&now), plan(&now, &there(&now)));
    let changed = shown(&now) != shown(&want) || whole && unseen(&now) != unseen(&want);
    let missed = there(&now).len() < wishes.len();
    let mut after = if changed { write(ctx, room, list, &want).await? } else { now };
    if changed && missed {
        let again = plan(&after, &there(&after));
        if shown(&again) != shown(&after) {
            after = write(ctx, room, list, &again).await?;
        }
    }
    let hidden_back = !whole || taken(&unseen(&after), &unseen(&plan(&after, &there(&after))));
    let one = RoomSettings { menus: vec![(list.to_string(), after)], ..RoomSettings::default() };
    let menu = model::menus_json(&project, &one, &scene_names(ctx, &items).await).as_array().and_then(|m| m.first().cloned());
    let mut out = json!({ "room": room, "changed": changed, "confirmed": true, "menu": menu });
    if changed {
        out["undo"] = json!([back(room, args.str("menu")?, was, makes)]);
    } else if makes {
        (out["changed"], out["undo"], out["no_undo"]) = (json!(true), json!([]), json!(stays_made(&node.name, &[list])));
    }
    let mut not_back = Vec::new();
    if !hidden_back {
        not_back.push(format!("The order of the hidden entries in the {label} menu of \"{}\"", node.name));
    }
    if was_unmade {
        not_back.push(stays_made(&node.name, &[list]));
    }
    if !not_back.is_empty() {
        out["not_back"] = json!(not_back);
    }
    Ok(out)
}

/// Op `menu_apply`: the same devices, order and visibility in other rooms. `not_in_this_room`
/// counts what the source shows and the other room does not have.
pub async fn apply(ctx: &Ctx, args: &Args) -> AreaResult {
    let from = args.i64("from")?;
    let to = args.list_i64("to")?;
    let keys: Vec<String> = if args.has("menus") { args.parse_key("menus")? } else { MENUS.iter().map(|m| m.0.to_string()).collect() };
    let lists = keys.iter().map(|k| menu_of(k)).collect::<AreaResult<Vec<_>>>()?;
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    need_room(&project, from)?;
    for r in &to {
        need_room(&project, *r)?;
    }
    if to.is_empty() || to.contains(&from) {
        return Err(AreaError::bad_request("Pick one or more other rooms."));
    }
    let (source, made) = read_for(ctx, from, &lists).await?;
    let (mut rooms, mut undo) = (Vec::new(), Vec::new());
    // Every menu that was made only by asking, with the call that names it when this is taken back.
    let mut named: Vec<(i64, &'static str, Value)> = Vec::new();
    let as_made = |room: i64, list: &'static str, s: &RoomSettings| {
        let key = MENUS.iter().find(|m| m.1 == list).map_or("", |m| m.0);
        (room, list, back(room, key, s.menu(list).map_or(json!([]), as_it_was), true))
    };
    named.extend(made.iter().map(|l| as_made(from, l, &source)));
    for room in to {
        let name = project.item(room).map(|n| n.name.clone()).unwrap_or_default();
        let (target, made) = read_for(ctx, room, &lists).await?;
        let (mut changed, mut same, mut failed, mut absent) = (Vec::new(), 0, Vec::new(), Vec::new());
        for (list, label) in &lists {
            let (Some(src), Some(now)) = (source.menu(list), target.menu(list)) else { continue };
            // A room only lists what it can use: a source that is not connected to it cannot be shown there.
            let n = absent_in(src, now);
            if n > 0 {
                absent.push(json!({ "menu": label, "devices": n }));
            }
            let want = plan(now, &wishes_from(src, now));
            if shown(now) == shown(&want) {
                same += 1;
                continue;
            }
            match write(ctx, room, list, &want).await {
                Ok(_) => {
                    changed.push(*label);
                    if let Some((key, _, _)) = MENUS.iter().find(|m| m.1 == *list) {
                        undo.push(back(room, key, as_it_was(now), made.contains(list)));
                    }
                }
                Err(e) => failed.push(json!({ "menu": label, "error": e.message })),
            }
        }
        named.extend(made.iter().filter(|l| !lists.iter().any(|(list, label)| list == *l && changed.contains(label))).map(|l| as_made(room, l, &target)));
        rooms.push(json!({ "room": room, "name": name, "changed": changed, "already_the_same": same, "not_in_this_room": absent, "failed": failed }));
    }
    let ok = rooms.iter().all(|r| r["failed"].as_array().is_none_or(Vec::is_empty));
    undo.reverse();
    let mut out = json!({ "from": from, "confirmed": ok, "rooms": rooms, "unchanged": undo.is_empty() && named.is_empty() });
    if undo.is_empty() && !named.is_empty() {
        let mut why: Vec<String> = Vec::new();
        for (room, _, _) in &named {
            let menus: Vec<&str> = named.iter().filter(|n| n.0 == *room).map(|n| n.1).collect();
            let said = stays_made(project.item(*room).map_or("", |n| n.name.as_str()), &menus);
            if !why.contains(&said) { why.push(said) }
        }
        out["no_undo"] = json!(why.join(". "));
    } else {
        undo.extend(named.into_iter().map(|n| n.2));
    }
    out["undo"] = json!(undo);
    Ok(out)
}

/// The call that gives a room a menu back, the order of what is hidden with it.
fn back(room: i64, menu: &str, devices: Value, was_unmade: bool) -> Value {
    let mut c = json!({ "op": "menu_set", "args": { "room": room, "menu": menu, "devices": devices, "hidden_order": true } });
    if was_unmade { c["args"]["was_unmade"] = json!(true) }
    c
}

/// A whole menu as the wishes that bring it back: what was shown in its order, then what was hidden.
fn as_it_was(now: &[MenuEntry]) -> Value {
    let mut v: Vec<&MenuEntry> = now.iter().collect();
    v.sort_by_key(|e| (e.hidden, e.order));
    v.iter().map(|e| json!({ "id": e.device, "hidden": e.hidden })).collect()
}

/// How many devices the source shows that the other room does not list at all.
fn absent_in(source: &[MenuEntry], now: &[MenuEntry]) -> usize {
    source.iter().filter(|e| !e.hidden && !now.iter().any(|n| n.device == e.device)).count()
}

/// The wishes that make `now` look like `source`, for the devices both rooms know.
fn wishes_from(source: &[MenuEntry], now: &[MenuEntry]) -> Vec<Wish> {
    let mut v: Vec<&MenuEntry> = source.iter().filter(|e| now.iter().any(|n| n.device == e.device)).collect();
    v.sort_by_key(|e| (e.hidden, e.order));
    v.iter().map(|e| Wish { id: e.device, hidden: e.hidden }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(device: i64, order: u64, hidden: bool) -> MenuEntry {
        MenuEntry { device, order, hidden }
    }
    fn w(id: i64, hidden: bool) -> Wish {
        Wish { id, hidden }
    }

    #[test]
    fn a_new_order_keeps_what_is_not_named_in_its_place() {
        // 900 is an entry of the Navigator itself, second in the menu.
        let now = [e(1, 1, false), e(900, 2, false), e(2, 3, false), e(3, 3294967296, false), e(4, 77, true)];
        let p = plan(&now, &[w(3, false), w(1, false), w(2, false)]);
        assert_eq!(shown(&p), [3, 900, 1, 2]);
        assert_eq!(p.iter().find(|x| x.device == 4), Some(&e(4, 5, true)), "hidden ones stay hidden, numbered after the shown ones");
        assert_eq!(p.len(), now.len(), "nothing gets lost");
    }

    #[test]
    fn entries_of_the_room_itself_come_and_go() {
        let movies = 4_294_966_296;
        assert!(taken(&[1, 2], &[1, movies, 2]), "it went with the last device that has movies");
        assert!(taken(&[1, 2, movies], &[1, 2]), "it came back");
        assert!(!taken(&[movies, 1], &[1, movies]), "its place counts when it is there");
        assert!(!taken(&[1], &[1, 2]) && !taken(&[2, 1], &[1, 2]));
    }

    #[test]
    fn hiding_and_showing() {
        let now = [e(1, 1, false), e(2, 2, false), e(4, 77, true)];
        let p = plan(&now, &[w(1, true), w(2, false), w(4, false)]);
        assert_eq!(shown(&p), [2, 4]);
        assert_eq!(p, [e(2, 1, false), e(4, 2, false), e(1, 3, true)], "numbered like Composer: shown from 1, hidden after");
    }

    #[test]
    fn another_room_only_gets_the_devices_it_knows() {
        let src = [e(1, 2, false), e(2, 1, false), e(5, 3, false), e(6, 4, true)];
        let now = [e(1, 1, false), e(2, 2, false), e(6, 3, false), e(9, 4, false)];
        let p = plan(&now, &wishes_from(&src, &now));
        assert_eq!(shown(&p), [2, 1, 9]);
        assert_eq!(absent_in(&src, &now), 1, "5 is shown in the source and unknown here");
    }

    #[test]
    fn a_menu_that_was_overwritten_comes_back_as_it_was() {
        let was = [e(1, 2, false), e(900, 1, false), e(2, 3, false), e(6, 4, true)];
        let src = [e(2, 1, false), e(1, 2, true), e(6, 3, false)];
        let after = plan(&was, &wishes_from(&src, &was));
        assert_ne!(shown(&after), shown(&was));
        let back: Vec<Wish> = Args::new(json!({ "devices": as_it_was(&was) })).parse_key("devices").unwrap();
        let again = plan(&after, &back);
        assert_eq!(shown(&again), [900, 1, 2]);
        assert!(again.iter().any(|x| x.device == 6 && x.hidden));
    }

    /// #49: what is hidden came back in another order, and nobody said so.
    #[test]
    fn what_is_hidden_comes_back_in_its_order_too() {
        let was = [e(1, 1, false), e(5, 2, true), e(3, 3, true), e(4, 4, true)];
        // Another room's menu came over it: 3 is shown now.
        let after = plan(&was, &[w(3, false), w(1, true)]);
        let back: Vec<Wish> = Args::new(json!({ "devices": as_it_was(&was) })).parse_key("devices").unwrap();
        assert_eq!(plan_back(&after, &back), was);
        assert_ne!(plan(&after, &back), was, "the plan for a click keeps the ones that were hidden longest first");
        // One that came since stands behind them.
        let more: Vec<MenuEntry> = after.iter().cloned().chain([e(9, 9, true)]).collect();
        assert_eq!(unseen(&plan_back(&more, &back)), [5, 3, 4, 9]);
    }

    #[test]
    fn a_menu_is_what_the_room_answers() {
        let root = |x: &str| Element::parse(&format!("<c4soap name=\"SendToDevice\" result=\"1\">{x}</c4soap>")).unwrap();
        let lights = root("<sources><source><id>38</id><type>light</type></source><source><id>40</id><type>light</type></source></sources>");
        assert_eq!(ids_in(&lights), Some(vec![38, 40]));
        // A menu's own entry has a number past the project's, and "no device" is left out.
        let own = root("<sources><source><id>4294966301</id><type>SPECIAL_SECURITY_CAMERAS</type></source><source><id>4294967295</id><type>x</type></source></sources>");
        assert_eq!(ids_in(&own), Some(vec![4294966301]));
        assert_eq!(ids_in(&root("<sources/>")), Some(vec![]), "an empty menu is still a menu");
        let scenes = root("<items><item><id>1</id><name>Goodnight</name><version>2</version></item><item><id>0</id><name>Welcome</name></item></items>");
        assert_eq!(ids_in(&scenes), Some(vec![1, 0]));
        assert_eq!(ids_in(&root("<devicecommand/>")), None, "a room that does not know the question");
        // Shown first, then hidden; a device named in both counts as shown.
        assert_eq!(entries(&[38, 40], &[30, 40]), [e(38, 1, false), e(40, 2, false), e(30, 3, true)]);
        for (_, list, _) in MENUS {
            assert!(ASK.iter().any(|a| a.0 == *list), "every menu has its question: {list}");
        }
    }

    #[test]
    fn a_look_does_not_let_the_room_write_its_list() {
        // The room has no list yet, or lacks entries of its own: asking for what is hidden would put them in.
        assert_eq!(look("Movie", None), Hidden::Known(vec![]));
        let some = [e(76, 2, true), e(4_294_966_295, 1, false), e(80, 1, true)];
        assert_eq!(look("Watch", Some(&some)), Hidden::Known(vec![80, 76]));
        // They are all there: the room is asked, it knows best.
        let all: Vec<MenuEntry> = put_in("Watch").iter().map(|d| e(*d, 1, false)).chain([e(76, 2, true)]).collect();
        assert_eq!(look("Watch", Some(&all)), Hidden::Ask);
        // Only these four wait for the first question; each says where its devices come from.
        let late: Vec<&str> = MENUS.iter().map(|m| m.1).filter(|l| made_when_asked(l).is_some()).collect();
        assert_eq!(late, ["TV", "Movie", "Music", "Radio"]);
        let saved = |v: Vec<MenuEntry>| RoomSettings { menus: vec![("TV".into(), v)], ..RoomSettings::default() };
        assert!(unmade("TV", &RoomSettings::default()) && unmade("TV", &saved(vec![])) && !unmade("TV", &saved(vec![e(72, 1, false)])), "a new room has the list, with nothing in it");
        assert!(!unmade("Pool", &RoomSettings::default()));
        // Menus without entries of their own are always asked.
        for list in ["Light", "Blind", "ContactRelay", "Pool", "Camera", "LightScene"] {
            assert_eq!(look(list, None), Hidden::Ask, "{list}");
        }
    }

    #[test]
    fn commands_and_xml() {
        assert_eq!(command_of("Watch"), "SET_WATCH_DEVICE_ORDER");
        assert_eq!(command_of("ContactRelay"), "SET_CONTACTRELAY_DEVICE_ORDER");
        assert_eq!(command_of("LightScene"), "SET_LIGHT_SCENE_ORDER");
        assert_eq!(xml(&[e(7, 1, true)]), "<devicedata><device><deviceid>7</deviceid><order>1</order><hidden>1</hidden></device></devicedata>");
        assert_eq!(MENUS.len(), 14);
        assert!(menu_of("nope").unwrap_err().message.contains("comfort"));
    }
}
