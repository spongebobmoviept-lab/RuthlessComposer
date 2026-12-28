//! A room's Navigator menus: which devices stand in Watch, Listen, Lights and the others, in what
//! order, and which are hidden (Composer's room page, Navigator tab).
//!
//! The room itself is asked, as Composer does. What it stores (`OrderedLightList` and the others)
//! is not what it shows: a new light, a shade or a door contact stands in no stored list and is
//! shown in its room all the same, and a camera stands in the list of Security and is not shown there.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use c4_ctx::c4_core::decode::ItemNode;
use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Items, Value};

use crate::detail::not_found;
use crate::model::{self, Defs};
use crate::write::back;
use crate::KEY;

/// One menu. `name` is also what `SYNC_DEVICE_ORDER_TO_OTHER_ROOMS` calls it.
pub struct Menu {
    pub name: &'static str,
    /// What the room is asked, and what it is told.
    ask: &'static str,
    set: &'static str,
    /// Where the room stores it.
    list: &'static str,
    /// Every room offers the same devices there. In the others stands what is connected to the room.
    whole_house: bool,
    icon: &'static str,
}
const fn house(name: &'static str, ask: &'static str, set: &'static str, list: &'static str, icon: &'static str) -> Menu {
    Menu { name, ask, set, list, whole_house: true, icon }
}
const fn media(name: &'static str, ask: &'static str, set: &'static str, list: &'static str, icon: &'static str) -> Menu {
    Menu { name, ask, set, list, whole_house: false, icon }
}
pub const MENUS: &[Menu] = &[
    // In Composer's order: its Experience Menus, then its Submenu Filters.
    house("Comfort", "GET_COMFORT_DEVICES", "SET_COMFORT_DEVICE_ORDER", "OrderedComfortList", "thermostat"),
    house("Lights", "GET_LIGHT_DEVICES", "SET_LIGHT_DEVICE_ORDER", "OrderedLightList", "light"),
    media("Listen", "GET_LISTEN_DEVICES", "SET_LISTEN_DEVICE_ORDER", "OrderedListenList", "music"),
    house("Security", "GET_SECURITY_DEVICES", "SET_SECURITY_DEVICE_ORDER", "OrderedSecurityList", "security"),
    house("Shades", "GET_BLIND_DEVICES", "SET_BLIND_DEVICE_ORDER", "OrderedBlindList", "blinds"),
    media("Watch", "GET_WATCH_DEVICES", "SET_WATCH_DEVICE_ORDER", "OrderedWatchList", "tv"),
    house("Cameras", "GET_CAMERA_DEVICES", "SET_CAMERA_DEVICE_ORDER", "OrderedCameraList", "camera"),
    media("Channels", "GET_TV_DEVICES", "SET_TV_DEVICE_ORDER", "OrderedTVList", "tv"),
    house("Lighting Scenes", "GET_LIGHT_SCENES", "SET_LIGHT_SCENE_ORDER", "OrderedLightSceneList", "scene"),
    house("Locks & Sensors", "GET_CONTACTRELAY_DEVICES", "SET_CONTACTRELAY_DEVICE_ORDER", "OrderedContactRelayList", "lock"),
    media("Movies", "GET_MOVIE_DEVICES", "SET_MOVIE_DEVICE_ORDER", "OrderedMovieList", "film"),
    media("Music", "GET_MUSIC_DEVICES", "SET_MUSIC_DEVICE_ORDER", "OrderedMusicList", "music"),
    house("Pools", "GET_POOL_DEVICES", "SET_POOL_DEVICE_ORDER", "OrderedPoolList", "pool"),
    media("Stations", "GET_RADIO_DEVICES", "SET_RADIO_DEVICE_ORDER", "OrderedRadioList", "tuner"),
    house("MultiDisplay Manager", "GET_MEDIAWALL_DEVICES", "SET_MEDIAWALL_DEVICE_ORDER", "OrderedMediaWallDeviceList", "grid"),
];

/// One entry of a menu: a device, and whether it is hidden.
pub(crate) type Entry = (i64, bool);
/// An entry as the room tells it: scenes and video walls come with their name.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub id: i64,
    pub hidden: bool,
    pub name: Option<String>,
}

/// What a room answered: `<sources><source><id>`, `<items><item><id><name>` or `<wall><devId><hidden>`.
pub fn lines(answer: &Element, hidden: bool) -> Vec<Line> {
    answer
        .descendants()
        .filter_map(|e| {
            let id = e.child_text("id").or_else(|| e.child_text("devId"))?.trim().parse::<i64>().ok()?;
            let name = e.child_text("name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
            // Of the walls both answers name all.
            let is = e.child_text("hidden").map_or(hidden, |h| matches!(h.trim(), "1" | "true" | "True"));
            (is == hidden && id != i64::from(u32::MAX)).then_some(Line { id, hidden, name })
        })
        .collect()
}

/// One menu of a room: what is shown, in order, then what is hidden.
async fn menu_of(ctx: &Ctx, room: i64, m: &'static Menu) -> AreaResult<Arc<Vec<Line>>> {
    ctx.cached(&format!("system:menu:{room}:{}", m.name), Duration::from_secs(20), || async move {
        let mut out: Vec<Line> = Vec::new();
        for hidden in [false, true] {
            let mut send = Vec::new();
            if hidden {
                send.push(("hidden", "1"));
            }
            if !m.whole_house {
                send.push(("storage", "1"));
            }
            let r = crate::director(ctx).await?.agent_request(room, m.ask, &send).await?.check()?;
            for l in lines(&r.root, hidden) {
                if !out.iter().any(|o| o.id == l.id) {
                    out.push(l);
                }
            }
        }
        Ok(out)
    })
    .await
}
fn plain(all: &[Line]) -> Vec<Entry> {
    all.iter().map(|l| (l.id, l.hidden)).collect()
}
/// The same for who looks at the menu: what is shown in the same order, and the same is hidden.
fn same(a: &[Entry], b: &[Entry]) -> bool {
    let hidden = |e: &[Entry]| e.iter().filter(|e| e.1).map(|e| e.0).collect::<BTreeSet<_>>();
    a.iter().filter(|e| !e.1).eq(b.iter().filter(|e| !e.1)) && hidden(a) == hidden(b)
}
/// The room took the menu. Entries of its own ("Movies") come and go by themselves with the devices that have such
/// media (seen on 3.4.2 and 4.3.0), so one that only one side has is no difference.
fn taken(seen: &[Entry], want: &[Entry]) -> bool {
    let both = |of: &[Entry], other: &[Entry]| -> Vec<Entry> { of.iter().copied().filter(|e| built_in(e.0).is_none() || other.iter().any(|o| o.0 == e.0)).collect() };
    same(&both(seen, want), &both(want, seen))
}
/// The screens are told that the menus of a room are other ones.
fn told(ctx: &Ctx, room: i64) {
    ctx.emit(KEY, "changed", json!({ "what": "menu", "id": room }));
}

/// The block a room is sent: visible ones numbered first, the hidden ones after them.
pub fn block(entries: &[Entry]) -> String {
    let mut all: Vec<&Entry> = entries.iter().filter(|e| !e.1).collect();
    all.extend(entries.iter().filter(|e| e.1));
    let rows: String = all
        .iter()
        .enumerate()
        .map(|(i, (id, hidden))| {
            format!("<device><deviceid>{id}</deviceid><order>{}</order><hidden>{}</hidden></device>", i + 1, *hidden as u8)
        })
        .collect();
    format!("<devicedata>{rows}</devicedata>")
}

fn room_of(items: &Items, id: i64) -> AreaResult<()> {
    match items.by_id(id) {
        Some(n) if n.item_type == t::ROOM => Ok(()),
        Some(_) => Err(AreaError::bad_request("Menus belong to a room. Select a room.")),
        None => Err(not_found(id)),
    }
}

/// The entries every room has besides its devices, as Composer calls them.
fn built_in(id: i64) -> Option<&'static str> {
    const FIRST: i64 = 4_294_966_295;
    const NAMES: &[&str] = &[
        "Channels", "Movies", "Browse CDs", "Sessions", "Now Playing", "Stations", "Cameras", "Locks & Sensors", "Pools", "Wakeup", "Extras", "Weather",
        "Motorized Screens", "MultiDisplay Manager",
    ];
    usize::try_from(id - FIRST).ok().and_then(|n| NAMES.get(n).copied())
}

/// `room_menus`: every Navigator menu of a room, as the room itself tells it, or only the ones in `names`: each is two
/// questions, and all of them take 10 s on a big house over a remote connection.
pub async fn room_menus(ctx: &Ctx, id: i64, names: &[String]) -> AreaResult {
    for n in names { menu(n)?; }
    let items = crate::items(ctx).await?;
    room_of(&items, id)?;
    let defs = Defs::new(&items);
    let mut out = Vec::new();
    for m in MENUS.iter().filter(|m| names.is_empty() || names.iter().any(|n| m.name.eq_ignore_ascii_case(n))) {
        let all = menu_of(ctx, id, m).await?;
        let mut gone = 0;
        let devices: Vec<Value> = all
            .iter()
            .filter_map(|l| {
                let mut row = json!({ "id": l.id, "hidden": l.hidden });
                if let Some(name) = &l.name {
                    row["name"] = json!(name);
                    row["icon"] = json!(m.icon);
                } else if let Some(n) = items.by_id(l.id) {
                    let kind = model::proxy_kind(&items, &defs, n);
                    row["name"] = json!(n.name);
                    row["kind"] = json!(kind);
                    row["icon"] = json!(model::icon("device", &kind, &model::category(&defs, n, n)));
                    row["room"] = json!(items.path(l.id).iter().rev().find(|p| p.item_type == t::ROOM).map(|p| p.name.clone()));
                } else if l.id > i64::from(i32::MAX) {
                    // Very large numbers are the entries every room has, not devices.
                    row["name"] = json!(built_in(l.id).map_or_else(|| format!("Built-in entry {}", l.id), str::to_string));
                    row["icon"] = json!("grid");
                } else {
                    gone += 1;
                    return None;
                }
                Some(row)
            })
            .collect();
        out.push(json!({ "menu": m.name, "icon": m.icon, "visible": devices.iter().filter(|d| d["hidden"] == false).count(), "devices": devices, "gone": gone }));
    }
    Ok(json!({ "id": id, "menus": out }))
}

fn menu(name: &str) -> AreaResult<&'static Menu> {
    MENUS.iter().find(|m| m.name.eq_ignore_ascii_case(name)).ok_or_else(|| {
        let all: Vec<&str> = MENUS.iter().map(|m| m.name).collect();
        AreaError::bad_request(format!("There is no menu \"{name}\". Menus: {}.", all.join(", ")))
    })
}

/// The new entries of a menu: the devices named, in that order, then whatever was not named as
/// it was. `Err` names a device the room does not list yet.
pub fn arrange(now: &[Entry], want: &[Entry]) -> Result<Vec<Entry>, i64> {
    let known: HashSet<i64> = now.iter().map(|e| e.0).collect();
    if let Some(bad) = want.iter().find(|e| !known.contains(&e.0)) {
        return Err(bad.0);
    }
    let named: HashSet<i64> = want.iter().map(|e| e.0).collect();
    let mut out = want.to_vec();
    out.extend(now.iter().filter(|e| !named.contains(&e.0)));
    out.sort_by_key(|e| e.1);
    Ok(out)
}

fn as_json(all: &[Entry]) -> Value {
    json!(all.iter().map(|(d, h)| json!({ "id": d, "hidden": h })).collect::<Vec<_>>())
}

/// Write one menu of a room and see that the room says the same.
async fn put(ctx: &Ctx, room: i64, m: &'static Menu, next: &[Entry]) -> AreaResult<()> {
    crate::director(ctx).await?.agent_request(room, m.set, &[("DEVICE_DATA_XML", &block(next))]).await?.check()?;
    let mut ok = false;
    for attempt in 0..6u64 {
        tokio::time::sleep(Duration::from_millis(100 * attempt)).await;
        ctx.invalidate(&format!("system:menu:{room}:{}", m.name));
        let now = plain(&menu_of(ctx, room, m).await?);
        // The room needs a moment to put its own entries in or to take them out.
        ok = same(&now, next) || attempt > 2 && taken(&now, next);
        if ok {
            break;
        }
    }
    told(ctx, room);
    if ok { Ok(()) } else { Err(AreaError::not_confirmed(format!("The controller accepted the change but the {} menu still reads as before.", m.name))) }
}

/// The menu with one device shown or hidden: a shown one goes below the others that are shown.
pub fn flip(now: &[Entry], device: i64, hidden: bool) -> Vec<Entry> {
    let mut out: Vec<Entry> = now.iter().map(|e| if e.0 == device { (device, hidden) } else { *e }).collect();
    out.sort_by_key(|e| e.1);
    out
}

/// The menus where a device of this kind is looked for first.
fn likely(kind: &str) -> &'static [&'static str] {
    let k = kind.to_ascii_lowercase();
    let is = |all: &[&str]| all.iter().any(|a| k.starts_with(a));
    match () {
        _ if k == "uibutton" => &["Watch", "Listen", "Comfort", "Security"],
        _ if is(&["light", "fan", "outlet"]) => &["Lights"],
        _ if is(&["blind"]) => &["Shades"],
        _ if is(&["contact", "relay", "control4_contact", "control4_relay"]) => &["Locks & Sensors"],
        _ if is(&["camera"]) => &["Cameras"],
        _ if is(&["thermostat"]) => &["Comfort"],
        _ if is(&["security"]) => &["Security"],
        _ if is(&["pool"]) => &["Pools"],
        _ => &["Watch", "Listen", "Movies", "Channels", "Music", "Stations"],
    }
}
/// Which of these menus of a room have the device, and whether it is hidden there.
async fn stands(ctx: &Ctx, room: i64, id: i64, menus: impl Iterator<Item = &'static Menu>) -> AreaResult<Vec<(&'static Menu, bool)>> {
    let mut out = Vec::new();
    for m in menus {
        out.extend(menu_of(ctx, room, m).await?.iter().find(|l| l.id == id).map(|l| (m, l.hidden)));
    }
    Ok(out)
}
/// Whether a room stores a device as hidden in a menu; nothing when it does not store it at all.
fn stored(state: &Element, m: &Menu, id: i64) -> Option<bool> {
    let d = state.iter(m.list).next()?.children_named("device").find(|d| d.child_text("deviceid").and_then(|v| v.trim().parse().ok()) == Some(id))?;
    Some(d.child_text("hidden").is_some_and(|h| h.trim() == "1"))
}

/// Whether a room still has to make this menu: it stores nothing in it. To ask such a room for one of these four makes it,
/// and nothing takes that back (#49). The others are there from the beginning.
fn unmade(state: Option<&Element>, m: &Menu) -> bool {
    ["Channels", "Movies", "Music", "Stations"].contains(&m.name) && state.is_some_and(|s| s.iter(m.list).next().is_none_or(|l| l.children_named("device").next().is_none()))
}

/// What every room stores.
pub(crate) type Stored = HashMap<i64, Element>;
pub(crate) async fn stored_in(ctx: &Ctx, items: &Items) -> AreaResult<Stored> {
    let rooms: Vec<i64> = items.rooms().iter().map(|r| r.id).collect();
    if rooms.is_empty() {
        return Ok(HashMap::new());
    }
    let full = crate::director(ctx).await?.get_multiple_items(&rooms, None).await?.check()?;
    Ok(rooms.iter().filter_map(|r| Some((*r, model::item_in(&full.root, *r).and_then(model::state_of)?))).collect())
}

/// One row of `shown_in`: room, menu, hidden.
type Place = (i64, &'static Menu, bool);
/// The menus a device stands in, shown or hidden, and in which rooms.
///
/// To ask every room for every menu takes seconds in a large house. One room is asked in which
/// menus a device of this kind goes. For the others what they store is enough, with what holds for
/// the rest (proven by `live.rs` on 3.4.2 and 4.3.0): of the whole house a room does not store what
/// nobody touched. A new light it has hidden then, a new camera it shows, so one such room is asked
/// and speaks for the others. What is connected to it is stored under Watch or Listen, and there it is asked
/// once more: a room without speakers stores what it could play, and does not show it.
///
/// `quiet`: a menu that a room has not made yet is left out, and stays unmade. That is for a look before a delete.
async fn places(ctx: &Ctx, items: &Items, id: i64, quiet: bool, known: Option<&Stored>) -> AreaResult<(i64, Vec<Place>)> {
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let node = if node.item_type == t::DRIVER { model::shown(node) } else { node };
    let id = node.id;
    let rooms: Vec<i64> = items.rooms().iter().map(|r| r.id).collect();
    if rooms.is_empty() {
        return Ok((id, Vec::new()));
    }
    let own = items.path(id).iter().rev().find(|p| p.item_type == t::ROOM).map(|r| r.id);
    let first = likely(&model::proxy_kind(items, &Defs::new(items), node));
    let (first, rest): (Vec<&'static Menu>, Vec<&'static Menu>) = MENUS.iter().partition(|m| first.contains(&m.name));
    let read;
    let states = match known { Some(k) => k, None => { read = stored_in(ctx, items).await?; &read } };
    let connected = |r: &i64| states.get(r).is_some_and(|s| ["Watch", "Listen"].iter().any(|n| MENUS.iter().find(|m| m.name == *n).and_then(|m| stored(s, m, id)).is_some()));

    let ask = |r: i64, all: &[&'static Menu]| -> Vec<&'static Menu> { all.iter().copied().filter(|m| !(quiet && unmade(states.get(&r), m))).collect() };

    // The room that says where it goes: its own one, and for a player in a rack one it is connected to.
    let mut asked = own.or(rooms.iter().copied().find(connected)).unwrap_or(rooms[0]);
    let mut menus = stands(ctx, asked, id, ask(asked, &first).into_iter()).await?;
    if menus.is_empty() {
        menus = stands(ctx, asked, id, ask(asked, &rest).into_iter()).await?;
    }
    if let (true, Some(r)) = (menus.is_empty(), rooms.iter().copied().find(|r| Some(*r) != own && connected(r))) {
        asked = r;
        menus = stands(ctx, asked, id, ask(asked, &first).into_iter()).await?;
    }
    let everywhere = menus.iter().any(|m| m.0.whole_house);
    // What holds in the rooms that do not store it: one of them says it.
    let mut untouched: HashMap<&str, bool> = HashMap::new();
    if everywhere {
        for (m, _) in &menus {
            let one = rooms.iter().copied().find(|r| *r != asked && states.get(r).is_some_and(|s| stored(s, m, id).is_none()));
            let said = match one {
                Some(r) => stands(ctx, r, id, std::iter::once(*m)).await?.first().is_none_or(|s| s.1),
                None => true,
            };
            untouched.insert(m.name, said);
        }
    }
    let mut out: Vec<Place> = Vec::new();
    for r in &rooms {
        if *r == asked {
            out.extend(menus.iter().map(|(m, hidden)| (*r, *m, *hidden)));
        } else if everywhere || connected(r) && !stands(ctx, *r, id, ask(*r, &menus.iter().map(|m| m.0).collect::<Vec<_>>()).into_iter().take(1)).await?.is_empty() {
            out.extend(menus.iter().map(|(m, _)| (*r, *m, states.get(r).and_then(|s| stored(s, m, id)).unwrap_or_else(|| everywhere && untouched.get(m.name).copied().unwrap_or(true)))));
        }
    }
    if quiet {
        out.retain(|(r, m, _)| !unmade(states.get(r), m));
        // One that the room which was asked has not made, and another room has.
        for (r, s) in states {
            for m in first.iter().filter(|m| !unmade(Some(s), m) && unmade(states.get(&asked), m)) {
                if let Some(h) = stored(s, m, id).filter(|_| !out.iter().any(|o| (o.0, o.1.name) == (*r, m.name))) {
                    out.push((*r, *m, h));
                }
            }
        }
    }
    Ok((id, out))
}

/// The rooms whose Lights menu shows a light.
pub(crate) struct Lit {
    id: i64,
    own: Option<i64>,
    rooms: BTreeSet<i64>,
}
pub(crate) async fn lit(ctx: &Ctx, device: i64) -> AreaResult<Vec<Lit>> {
    let items = crate::items(ctx).await?;
    let own = items.path(device).iter().rev().find(|p| p.item_type == t::ROOM).map(|r| r.id);
    let Some(node) = items.by_id(device) else { return Ok(Vec::new()) };
    let light = |n: &&ItemNode| n.driver_file.as_deref() == Some("light_v2.c4i");
    let mut out = Vec::new();
    // A dual dimmer has two lights, and its keypad is not one.
    for n in std::iter::once(node).chain(node.children.iter()).filter(light) {
        let (_, all) = Box::pin(places(ctx, &items, n.id, true, None)).await?;
        out.push(Lit { id: n.id, own, rooms: all.iter().filter(|p| p.1.name == "Lights" && !p.2).map(|p| p.0).collect() });
    }
    Ok(out)
}
impl Lit {
    /// The steps that bring these rooms back after "Hide in the Navigator" was set to `hide`: on it
    /// hides the light everywhere, off it shows it in its own room and in no other.
    pub(crate) fn again(&self, hide: bool) -> Vec<Value> {
        let now: BTreeSet<i64> = self.own.filter(|_| !hide).into_iter().collect();
        [(self.rooms.difference(&now), false), (now.difference(&self.rooms), true)]
            .into_iter()
            .map(|(rooms, hidden)| (rooms.copied().collect::<Vec<i64>>(), hidden))
            .filter(|(rooms, _)| !rooms.is_empty())
            .map(|(rooms, hidden)| json!({ "op": "show_in", "args": { "id": self.id, "rooms": rooms, "hidden": hidden, "menu": "Lights" } }))
            .collect()
    }
}

/// The menus of rooms that show a device, as they are now: room, menu, everything in it.
pub(crate) async fn showing(ctx: &Ctx, id: i64) -> AreaResult<Vec<(i64, &'static str, Vec<Entry>)>> {
    let items = crate::items(ctx).await?;
    let (id, all) = Box::pin(places(ctx, &items, id, true, None)).await?;
    let mut out = Vec::new();
    for (room, m, _) in all.iter().filter(|p| !p.2) {
        let now = plain(&*menu_of(ctx, *room, m).await?);
        if now.contains(&(id, false)) {
            out.push((*room, m.name, now));
        }
    }
    Ok(out)
}

/// The menus of rooms that offer a device, shown or hidden there, as they are now: room, menu, everything in it. For what is
/// put back after it was removed.
///
/// A room that stores nothing about the device and hides it is left out: it hides the one that comes back by itself. To ask
/// those as well took 13 to 18 seconds in a house of 45 rooms over a remote connection (#156). `known` is what the rooms store.
pub(crate) async fn standing(ctx: &Ctx, items: &Items, id: i64, known: &Stored) -> AreaResult<Vec<(i64, &'static str, Vec<Entry>)>> {
    let (id, all) = Box::pin(places(ctx, items, id, true, Some(known))).await?;
    let mut out = Vec::new();
    for (room, m, hidden) in all {
        if !hidden || known.get(&room).is_none_or(|s| stored(s, m, id).is_some()) {
            out.push((room, m.name, plain(&*menu_of(ctx, room, m).await?)));
        }
    }
    Ok(out)
}

/// Every menu of a room that it has made, as it is now. For what is put back after the room was removed.
pub(crate) async fn whole(ctx: &Ctx, room: i64) -> AreaResult<Vec<(&'static str, Vec<Line>)>> {
    let mut out = Vec::new();
    let full = crate::director(ctx).await?.get_multiple_items(&[room], None).await?.check()?;
    let state = model::item_in(&full.root, room).and_then(model::state_of);
    for m in MENUS.iter().filter(|m| !unmade(state.as_ref(), m)) {
        out.push((m.name, menu_of(ctx, room, m).await?.to_vec()));
    }
    Ok(out)
}
/// A room gets this menu, as far as it offers what is in it. Answers what it does not offer. An entry of the room itself
/// comes and goes with the devices it is for, and is not missed.
pub(crate) async fn give(ctx: &Ctx, room: i64, name: &str, want: &[Entry]) -> AreaResult<Vec<i64>> {
    let m = menu(name)?;
    ctx.invalidate(&format!("system:menu:{room}:{name}"));
    let now = plain(&*menu_of(ctx, room, m).await?);
    let offers = |id: i64| now.iter().any(|n| n.0 == id);
    let next = arrange(&now, &want.iter().copied().filter(|w| offers(w.0)).collect::<Vec<_>>()).unwrap_or_else(|_| now.clone());
    if next != now {
        put(ctx, room, m, &next).await?;
    }
    Ok(want.iter().map(|w| w.0).filter(|id| !offers(*id) && built_in(*id).is_none()).collect())
}

/// In these menus (`showing`) one device stands where another one stood, and that one is hidden.
/// The answer is the way back. A room that does not offer the new one stays as it is.
pub(crate) async fn stand_in(ctx: &Ctx, menus: &[(i64, &'static str, Vec<Entry>)], old: i64, new: i64) -> AreaResult<Vec<Value>> {
    let mut undo = Vec::new();
    for (room, name, was) in menus {
        let m = menu(name)?;
        ctx.invalidate(&format!("system:menu:{room}:{name}"));
        let now = plain(&*menu_of(ctx, *room, m).await?);
        let next = in_place(was, &now, old, new);
        if !same(&next, &now) {
            put(ctx, *room, m, &next).await?;
            undo.push(json!({ "op": "set_room_menu", "args": { "id": room, "menu": name, "devices": as_json(&now) } }));
        }
    }
    undo.reverse();
    Ok(undo)
}
/// `was` with `new` at the place of `old`, as far as the room offers it `now`.
pub fn in_place(was: &[Entry], now: &[Entry], old: i64, new: i64) -> Vec<Entry> {
    let offers = |id: i64| now.iter().any(|n| n.0 == id);
    if !offers(new) {
        return now.to_vec();
    }
    let mut want: Vec<Entry> = was.iter().filter(|e| e.0 != new).map(|e| if e.0 == old { (new, e.1) } else { *e }).filter(|e| offers(e.0)).collect();
    if offers(old) {
        want.push((old, true));
    }
    arrange(now, &want).unwrap_or_else(|_| now.to_vec())
}

/// `shown_in`: the menus a device stands in, and for each the rooms that have it there, shown or hidden.
pub async fn shown_in(ctx: &Ctx, id: i64) -> AreaResult {
    let items = crate::items(ctx).await?;
    let (id, all) = Box::pin(places(ctx, &items, id, false, None)).await?;
    let floor = |r: &c4_ctx::c4_core::decode::ItemNode| items.by_id(r.parent).map(|p| p.name.clone());
    let mut rows = Vec::new();
    for r in items.rooms() {
        for (_, m, hidden) in all.iter().filter(|a| a.0 == r.id) {
            rows.push(json!({ "id": r.id, "name": r.name, "place": floor(r), "menu": m.name, "icon": m.icon, "hidden": hidden }));
        }
    }
    let menus: Vec<&str> = MENUS.iter().map(|m| m.name).filter(|n| all.iter().any(|a| a.1.name == *n)).collect();
    Ok(json!({ "id": id, "menus": menus, "rooms": rows }))
}

/// `show_in`: show or hide a device in one menu of several rooms. Without a menu: the one it stands in.
pub async fn show_in(ctx: &Ctx, id: i64, rooms: &[i64], hidden: bool, name: Option<&str>) -> AreaResult {
    let items = crate::items(ctx).await?;
    for r in rooms {
        room_of(&items, *r)?;
    }
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let id = if node.item_type == t::DRIVER { model::shown(node).id } else { node.id };
    let one = match name {
        Some(n) => menu(n)?,
        None => {
            let (_, all) = Box::pin(places(ctx, &items, id, false, None)).await?;
            let menus: Vec<&'static Menu> = MENUS.iter().filter(|m| all.iter().any(|a| a.1.name == m.name)).collect();
            match menus[..] {
                [] => return Err(AreaError::conflict("No room has this device in one of its menus.")),
                [one] => one,
                _ => return Err(AreaError::bad_request(format!("Say in which menu: {}.", menus.iter().map(|m| m.name).collect::<Vec<_>>().join(", ")))),
            }
        }
    };
    let (mut done, mut failed, mut undo) = (Vec::new(), Vec::new(), Vec::new());
    for r in rooms {
        let room = items.by_id(*r).map(|n| n.name.clone()).unwrap_or_default();
        let now = plain(&*menu_of(ctx, *r, one).await?);
        match now.iter().find(|e| e.0 == id).map(|e| e.1) {
            None => failed.push(json!({ "id": r, "name": room, "why": format!("The {} menu of this room does not offer it. A room offers the devices of its kind, and of the audio and video devices those that are connected to it.", one.name) })),
            Some(is) if is == hidden => {}
            Some(_) => match put(ctx, *r, one, &flip(&now, id, hidden)).await {
                Ok(()) => {
                    undo.push(json!({ "op": "set_room_menu", "args": { "id": r, "menu": one.name, "devices": as_json(&now) } }));
                    done.push(json!({ "id": r, "name": room, "menu": one.name }));
                }
                Err(e) => failed.push(json!({ "id": r, "name": room, "why": e.message })),
            },
        }
    }
    if done.is_empty() && !failed.is_empty() {
        return Err(AreaError::conflict(failed[0]["why"].as_str().unwrap_or("").to_string()).with_detail(json!({ "failed": failed })));
    }
    undo.reverse();
    Ok(json!({ "id": id, "menu": one.name, "hidden": hidden, "done": done, "failed": failed, "unchanged": done.is_empty(), "undo": undo }))
}

/// `set_room_menu`: the order of one menu and what is hidden in it.
pub async fn set_room_menu(ctx: &Ctx, id: i64, name: &str, devices: &Value) -> AreaResult {
    let items = crate::items(ctx).await?;
    room_of(&items, id)?;
    let m = menu(name)?;
    // What a person moved is compared with what the room says now, not some seconds ago.
    ctx.invalidate(&format!("system:menu:{id}:{}", m.name));
    let now = plain(&*menu_of(ctx, id, m).await?);
    let mut want: Vec<Entry> = Vec::new();
    for d in devices.as_array().ok_or_else(|| AreaError::bad_request("devices is a list of { id, hidden }."))? {
        let dev = d["id"].as_i64().or(d.as_i64()).ok_or_else(|| AreaError::bad_request("devices is a list of { id, hidden }."))?;
        let was = now.iter().find(|e| e.0 == dev).is_some_and(|e| e.1);
        if !want.iter().any(|e| e.0 == dev) {
            want.push((dev, d["hidden"].as_bool().unwrap_or(was)));
        }
    }
    // "Movies" is not there while no device with movies is shown: it comes back with the device, and then gets its place.
    let there = |now: &[Entry]| -> Vec<Entry> { want.iter().copied().filter(|w| built_in(w.0).is_none() || now.iter().any(|n| n.0 == w.0)).collect() };
    let missed = there(&now).len() < want.len();
    let mut next = arrange(&now, &there(&now)).map_err(|bad| AreaError::bad_request(format!("Item {bad} is not in the {} menu of this room.", m.name)))?;
    if same(&next, &now) {
        return Ok(json!({ "id": id, "menu": m.name, "unchanged": true }));
    }
    put(ctx, id, m, &next).await?;
    if missed {
        let after = plain(&*menu_of(ctx, id, m).await?);
        let again = arrange(&after, &there(&after)).unwrap_or_else(|_| after.clone());
        if !same(&again, &after) {
            put(ctx, id, m, &again).await?;
        }
        next = again;
    }
    let before = as_json(&now);
    Ok(json!({
        "id": id, "menu": m.name, "devices": as_json(&next), "before": before,
        "undo": back("set_room_menu", json!({ "id": id, "menu": m.name, "devices": before })),
    }))
}

/// What a room shows after it got the menu of another one: the same in the same order, as far as
/// the room offers it. The rest is hidden.
pub fn taken_over(from: &[Entry], now: &[Entry]) -> Vec<Entry> {
    let mut out: Vec<Entry> = from.iter().filter(|e| !e.1 && now.iter().any(|n| n.0 == e.0)).copied().collect();
    let rest: Vec<Entry> = now.iter().filter(|n| !out.iter().any(|o| o.0 == n.0)).map(|n| (n.0, true)).collect();
    out.extend(rest);
    out
}

/// `copy_room_menus`: give other rooms the same order and visibility.
pub async fn copy_room_menus(ctx: &Ctx, id: i64, names: &[String], rooms: &[i64], eq_hidden: Option<bool>) -> AreaResult {
    let items = crate::items(ctx).await?;
    room_of(&items, id)?;
    let rooms: Vec<i64> = rooms.iter().copied().filter(|r| *r != id).collect();
    for r in &rooms {
        room_of(&items, *r)?;
    }
    if names.is_empty() || rooms.is_empty() {
        return Err(AreaError::bad_request("Pick at least one menu and one other room."));
    }
    let menus = names.iter().map(|n| menu(n)).collect::<AreaResult<Vec<_>>>()?;
    let mut send: Vec<(String, String)> = menus.iter().enumerate().map(|(i, m)| (format!("category{i}"), m.name.to_string())).collect();
    send.extend(rooms.iter().enumerate().map(|(i, r)| (format!("roomId{i}"), r.to_string())));
    let send: Vec<(&str, &str)> = send.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    // The menus these rooms have now are replaced: keep them, so that can be taken back.
    let (mut undo, mut plan) = (Vec::new(), Vec::new());
    for m in &menus {
        let from = plain(&*menu_of(ctx, id, m).await?);
        for r in &rooms {
            let now = plain(&*menu_of(ctx, *r, m).await?);
            let next = taken_over(&from, &now);
            if !same(&next, &now) {
                undo.push(json!({ "op": "set_room_menu", "args": { "id": r, "menu": m.name, "devices": as_json(&now) } }));
            }
            plan.push((*r, *m, next));
        }
    }
    crate::director(ctx).await?.agent_request(id, "SYNC_DEVICE_ORDER_TO_OTHER_ROOMS", &send).await?.check()?;
    for (r, m, _) in &plan {
        ctx.invalidate(&format!("system:menu:{r}:{}", m.name));
        told(ctx, *r);
    }
    let mut missed = BTreeSet::new();
    for (r, m, next) in &plan {
        // That command passes on what the room stores. What it shows without storing it is said here.
        if !taken(&plain(&*menu_of(ctx, *r, m).await?), next) && put(ctx, *r, m, next).await.is_err() {
            missed.insert(items.by_id(*r).map(|n| n.name.clone()).unwrap_or_default());
        }
    }
    if !missed.is_empty() {
        return Err(AreaError::not_confirmed(format!("These rooms do not show the same menus afterwards: {}.", missed.into_iter().collect::<Vec<_>>().join(", "))));
    }
    // The switch of the equalizer goes along when that was asked for.
    if let Some(hidden) = eq_hidden {
        for r in &rooms {
            let v = Box::pin(crate::write::set_room(ctx, *r, "eq_hidden", &json!(hidden))).await?;
            if v["before"] != v["value"] {
                undo.extend(v["undo"].as_array().into_iter().flatten().cloned());
            }
        }
    }
    Ok(json!({ "id": id, "menus": names, "rooms": rooms, "unchanged": undo.is_empty(), "undo": undo }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_entry_of_the_room_itself_comes_and_goes() {
        const MOVIES: i64 = 4_294_966_296;
        let was = [(MOVIES, false), (72, false), (76, false)];
        assert!(taken(&[(72, false), (76, true)], &[(MOVIES, false), (72, false), (76, true)]), "the last player is hidden, and Movies went with it");
        assert!(!taken(&[(72, false), (76, false)], &[(MOVIES, false), (72, false), (76, true)]) && !taken(&[(76, false), (72, false)], &was));
        assert!(!taken(&[(72, false), (MOVIES, false), (76, false)], &was), "where both have it, its place counts");
    }
}
