//! What a device keeps as a list: the lights of a load group, the zones of an alarm panel, the
//! touch screens that show a partition, and the week of a thermostat. The `item` op carries them;
//! every change is read back.

use std::sync::Arc;

use c4_ctx::c4_core::decode::ItemNode;
use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Items, Value};

use crate::detail::with_room;
use crate::model;
use crate::setup::{full, locate, sides, until};
use crate::write::back;
use crate::KEY;

fn yes(text: Option<&str>) -> bool {
    text.is_some_and(|v| matches!(v.trim(), "True" | "true" | "1"))
}
fn number(text: Option<&str>) -> Option<i64> {
    text?.trim().parse().ok()
}
fn told(ctx: &Ctx, id: i64) {
    ctx.invalidate("system:");
    ctx.emit(KEY, "changed", json!({ "what": "setup", "id": id }));
}
async fn state_of(ctx: &Ctx, id: i64) -> AreaResult<Element> {
    Ok(model::state_of(&full(ctx, id).await?).unwrap_or_default())
}
fn row(items: &Items, id: i64) -> Value {
    let node = items.by_id(id);
    let room = items.path(id).iter().rev().find(|p| p.item_type == t::ROOM).map(|p| p.name.clone());
    json!({ "id": id, "name": node.map_or_else(|| format!("{id} (gone)"), |n| n.name.clone()), "room": room })
}

/// The lists of one item, for the `item` op. `part` and `driver` are its two sides with their state.
pub(crate) fn of(items: &Items, part: Option<&Element>, driver: Option<&Element>, out: &mut Value) {
    if let Some(d) = driver.filter(|d| grouped(d)) {
        out["group"] = json!(members(d).into_iter().map(|id| row(items, id)).collect::<Vec<_>>());
    }
    let Some(s) = part else { return };
    if locate(s, "panel_setup").is_some() {
        out["zones"] = json!(zones(s));
        out["zone_types"] = json!(ZONE.iter().enumerate().map(|(i, l)| json!({ "value": i, "label": l })).collect::<Vec<_>>());
    }
    if locate(s, "device_associations").is_some() && locate(s, "allow_remote_disarming").is_some() {
        out["screens"] = json!(screens(items, s));
    }
    let week = week(s);
    if !week.is_empty() {
        out["schedule"] = json!({ "unit": if celsius(s) { "C" } else { "F" }, "entries": week });
    }
}

// ---------------------------------------------------------------------------- load groups

fn grouped(driver: &Element) -> bool {
    locate(driver, "ALL_MEMBERS").is_some() && locate(driver, "KEEP_SYNC").is_some()
}
/// The lights (their parts) a load group works.
pub(crate) fn members(driver: &Element) -> Vec<i64> {
    locate(driver, "ALL_MEMBERS").into_iter().flat_map(|l| l.iter("proxy_id")).filter_map(|e| number(Some(&e.text))).collect()
}

/// Every light that a load group can take: its driver says so (`load_group_support`, Composer's
/// rule). One item of each driver is asked, and that is remembered.
async fn can_join(ctx: &Ctx, items: &Items) -> AreaResult<Vec<(i64, i64)>> {
    let lights: Vec<&ItemNode> = items.all().into_iter().filter(|n| n.item_type == t::PROXY && n.driver_file.as_deref() == Some("light_v2.c4i")).collect();
    let mut out = Vec::new();
    for light in lights {
        let driver = items.by_id(light.parent).filter(|p| p.item_type == t::DRIVER).unwrap_or(light);
        let Some(file) = driver.driver_file.clone() else { continue };
        let fits: Arc<bool> = ctx
            .cached(&format!("joins:{file}"), std::time::Duration::from_secs(3600), || async {
                let item = crate::detail::get_item(ctx, driver.id).await?;
                Ok(yes(item.find_text("devicedata/capabilities/load_group_support")))
            })
            .await?;
        if *fits {
            out.push((light.id, driver.id));
        }
    }
    Ok(out)
}

/// `group_lights`: the lights a load group works, and every light it could.
pub async fn group_lights(ctx: &Ctx, id: i64) -> AreaResult {
    let (_, device) = sides(ctx, id).await?;
    let state = state_of(ctx, device).await?;
    if !grouped(&state) {
        return Err(AreaError::bad_request("This is not a load group."));
    }
    let items = crate::items(ctx).await?;
    let now = members(&state);
    let mut all: Vec<i64> = can_join(ctx, &items).await?.into_iter().map(|l| l.0).collect();
    all.extend(now.iter().copied().filter(|n| !all.contains(n)).collect::<Vec<_>>());
    let rows = all.into_iter().map(|l| {
        let mut r = row(&items, l);
        r["in"] = json!(now.contains(&l));
        r
    });
    Ok(json!({ "id": id, "lights": rows.collect::<Vec<_>>() }))
}

/// `set_group`: the lights a load group works, all of them at once as Composer sends them.
pub async fn set_group(ctx: &Ctx, id: i64, lights: &[i64]) -> AreaResult {
    let (_, device) = sides(ctx, id).await?;
    let state = state_of(ctx, device).await?;
    if !grouped(&state) {
        return Err(AreaError::bad_request("This is not a load group."));
    }
    let items = crate::items(ctx).await?;
    let before = members(&state);
    let can = can_join(ctx, &items).await?;
    let mut want: Vec<i64> = Vec::new();
    let mut xml = String::from("<all_members>");
    for l in lights {
        let Some((light, driver)) = can.iter().find(|(p, d)| p == l || d == l) else {
            let name = items.by_id(*l).map_or_else(|| l.to_string(), |n| with_room(&items, n));
            return Err(AreaError::bad_request(format!("\"{name}\" cannot be in a load group. Only lights whose driver supports it can.")));
        };
        if !want.contains(light) {
            want.push(*light);
            xml += &format!("<member><proxy_id>{light}</proxy_id><protocol_id>{driver}</protocol_id></member>");
        }
    }
    xml += "</all_members>";
    let sorted = |all: &[i64]| {
        let mut all = all.to_vec();
        all.sort_unstable();
        all
    };
    if sorted(&want) == sorted(&before) {
        return Ok(json!({ "id": id, "lights": want, "unchanged": true }));
    }
    crate::director(ctx).await?.agent_request(device, "SET_MEMBERS", &[("MEMBER_XML", &xml)]).await?.check()?;
    if !until(ctx, device, |i| model::state_of(i).is_some_and(|s| sorted(&members(&s)) == sorted(&want))).await? {
        return Err(AreaError::not_confirmed("The controller accepted the change but the group still has other lights."));
    }
    told(ctx, id);
    // One that is gone from the project cannot be put back.
    let old: Vec<i64> = before.iter().copied().filter(|b| can.iter().any(|c| c.0 == *b)).collect();
    Ok(json!({ "id": id, "lights": want, "before": before, "undo": back("set_group", json!({ "id": id, "lights": old })) }))
}

/// The lights of a load group and the certain one it goes by; nothing when it is no load group.
pub(crate) async fn group_of(ctx: &Ctx, id: i64) -> AreaResult<Option<(Vec<i64>, Option<i64>)>> {
    let state = state_of(ctx, sides(ctx, id).await?.1).await?;
    Ok(grouped(&state).then(|| (members(&state), locate(&state, "SPECIFIC_LOAD").and_then(|e| number(Some(&e.text))).filter(|n| *n > 0))))
}

/// The load groups that work a light: item, all its lights, and the certain one it goes by.
pub(crate) async fn groups_with(ctx: &Ctx, items: &Items, light: i64) -> AreaResult<Vec<(i64, Vec<i64>, Option<i64>)>> {
    let mut out = Vec::new();
    // All of Control4's are called so: `group_dimmer.c4i`, `group_switch.c4i`, `control4_lux_load_group.c4z`.
    let group = |n: &&ItemNode| n.item_type == t::DRIVER && n.driver_file.as_deref().is_some_and(|f| f.to_ascii_lowercase().contains("group"));
    for n in items.all().into_iter().filter(group) {
        if let Some((lights, certain)) = Box::pin(group_of(ctx, n.id)).await? {
            if lights.contains(&light) {
                out.push((model::shown(n).id, lights, certain));
            }
        }
    }
    Ok(out)
}

/// What a copy takes over of the lists: the week of a thermostat. The rest is named in words.
pub(crate) async fn carry(ctx: &Ctx, from: &Element, to: i64, look: bool, out: &mut crate::setup::Taken) {
    let week: Vec<Value> = entries(from).iter().map(|(e, _)| kept(e)).collect();
    match (week.is_empty(), look) {
        (true, _) => {}
        (_, true) => out.set.push("Schedule".into()),
        _ => out.note("Schedule", set_schedule(ctx, to, &week, true).await),
    }
    if !zone_elements(from).is_empty() {
        out.left.push("the names and kinds of its zones were not taken over, the panel tells its own".into());
    }
    if locate(from, "device_associations").is_some_and(|a| !a.children.is_empty()) {
        out.left.push("choose the touch screens that show it on its page".into());
    }
}

// ---------------------------------------------------------------------------- alarm panels

/// What a zone watches, by Composer's numbers.
const ZONE: &[&str] = &[
    "Unknown", "Contact sensor", "Exterior door", "Exterior window", "Interior door", "Motion sensor", "Fire", "Gas", "Carbon monoxide", "Heat", "Water", "Smoke", "Pressure", "Glass break", "Gate",
    "Garage door", "Cold",
];
/// (field of `set_zone`, tag it is stored under, its parameter)
const ZONE_FIELDS: &[(&str, &str, &str)] = &[
    ("name", "name", "NAME"),
    ("type", "type", "TYPE_ID"),
    ("controllable", "can_control", "CAN_CONTROL"),
    ("pulse", "pulse_control", "PULSE_CONTROL"),
    ("hidden", "hide_from_ui", "HIDE_FROM_UI"),
    ("chime", "is_chimeable", "IS_CHIMEABLE"),
];
fn zone_elements(state: &Element) -> Vec<&Element> {
    locate(state, "panel_setup").and_then(|p| p.child("all_zones")).map(|z| z.find_all("zone_info")).unwrap_or_default()
}
fn zones(state: &Element) -> Vec<Value> {
    zone_elements(state)
        .into_iter()
        .filter_map(|z| {
            let mut out = json!({ "zone": number(z.child_text("id"))?, "open": yes(z.child_text("open")) });
            for (field, tag, _) in ZONE_FIELDS {
                let text = z.child_text(tag).unwrap_or("").trim();
                out[*field] = match *field {
                    "name" => json!(text),
                    "type" => json!(number(Some(text)).unwrap_or(0)),
                    _ => json!(yes(Some(text))),
                };
            }
            Some(out)
        })
        .collect()
}

/// `set_zone`: one thing about one zone. The panel takes the zone as a whole, so the rest goes along
/// as it is.
pub async fn set_zone(ctx: &Ctx, id: i64, zone: i64, field: &str, value: &Value) -> AreaResult {
    let (shown, _) = sides(ctx, id).await?;
    let now = zones(&state_of(ctx, shown).await?);
    if now.is_empty() {
        return Err(AreaError::bad_request("This device has no zones. Select an alarm panel."));
    }
    let old = now.iter().find(|z| z["zone"] == zone).ok_or_else(|| AreaError::not_found(format!("This panel has no zone {zone}.")))?;
    let want = match field {
        "name" => json!(crate::write::clean_name(value.as_str().unwrap_or(""))?),
        "type" => {
            let n = value.as_i64().or_else(|| value.as_str().and_then(|s| s.trim().parse().ok().or_else(|| ZONE.iter().position(|z| z.eq_ignore_ascii_case(s.trim())).map(|i| i as i64))));
            json!(n.filter(|n| (0..ZONE.len() as i64).contains(n)).ok_or_else(|| AreaError::bad_request(format!("A zone is one of: {}.", ZONE.join(", "))))?)
        }
        f if ZONE_FIELDS.iter().any(|z| z.0 == f) => json!(value.as_bool().ok_or_else(|| AreaError::bad_request(format!("\"{field}\" is true or false.")))?),
        _ => return Err(AreaError::bad_request(format!("A zone has: {}.", ZONE_FIELDS.iter().map(|f| f.0).collect::<Vec<_>>().join(", ")))),
    };
    if old[field] == want {
        return Ok(json!({ "id": id, "zone": zone, "field": field, "value": want, "unchanged": true }));
    }
    let words = |v: &Value| match v {
        Value::Bool(b) => if *b { "True".to_string() } else { "False".to_string() },
        Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    let mut send: Vec<(&str, String)> = vec![("ZONE_ID", zone.to_string())];
    send.extend(ZONE_FIELDS.iter().map(|(f, _, param)| (*param, words(if *f == field { &want } else { &old[*f] }))));
    // Composer leaves the partitions out here; the panel knows them.
    send.extend([("PARTITIONS", String::new()), ("INTERFACE_ID", "composer".to_string())]);
    let send: Vec<(&str, &str)> = send.iter().map(|(k, v)| (*k, v.as_str())).collect();
    crate::director(ctx).await?.agent_request(shown, "SET_ZONE_INFO", &send).await?.check()?;
    let is = |i: &Element| model::state_of(i).is_some_and(|s| zones(&s).iter().any(|z| z["zone"] == zone && z[field] == want));
    if !until(ctx, shown, is).await? {
        return Err(AreaError::not_confirmed("The controller accepted the change but the zone still reads as before."));
    }
    told(ctx, id);
    Ok(json!({ "id": id, "zone": zone, "field": field, "value": want, "before": old[field],
        "undo": back("set_zone", json!({ "id": id, "zone": zone, "field": field, "value": old[field] })) }))
}

// ---------------------------------------------------------------------------- partitions on touch screens

/// (field of `set_panel_screen`, tag it is stored under, its parameter)
const SCREEN_FIELDS: &[(&str, &str, &str)] = &[("panel", "show_panel", "SHOW_PANEL"), ("entry_chime", "entry_exit_chime", "ENTRY_EXIT_CHIME"), ("chime", "panel_chime", "PANEL_CHIME")];

/// Every T4 and T5 touch screen, and what a partition does on it. Composer offers these models.
fn screens(items: &Items, state: &Element) -> Vec<Value> {
    let kept: Vec<&Element> = locate(state, "device_associations").map(|a| a.find_all("association")).unwrap_or_default();
    let screen = |d: &ItemNode| d.item_type == t::DRIVER && d.driver_file.as_deref().is_some_and(|f| f.starts_with("uidevice_ts_t4_") || f.starts_with("uidevice_ts_t5_"));
    let parts = items.all().into_iter().filter(|n| screen(n)).filter_map(|d| Some((d, d.children.iter().find(|c| c.driver_file.as_deref() == Some("uidevice.c4i"))?)));
    parts
        .map(|(device, part)| {
            let mut out = row(items, part.id);
            out["name"] = json!(device.name);
            let a = kept.iter().find(|a| number(a.child_text("device_id")) == Some(part.id));
            for (field, tag, _) in SCREEN_FIELDS {
                out[*field] = json!(yes(a.and_then(|a| a.child_text(tag))));
            }
            out
        })
        .collect()
}

/// `set_panel_screen`: whether a touch screen shows this partition, and which chimes it plays.
pub async fn set_panel_screen(ctx: &Ctx, id: i64, screen: i64, field: &str, value: bool) -> AreaResult {
    let (shown, _) = sides(ctx, id).await?;
    let items = crate::items(ctx).await?;
    let now = screens(&items, &state_of(ctx, shown).await?);
    let old = now.iter().find(|s| s["id"] == screen).ok_or_else(|| AreaError::not_found("This partition cannot be shown there. It has to be a T4 or T5 touch screen of this project."))?;
    if !SCREEN_FIELDS.iter().any(|f| f.0 == field) {
        return Err(AreaError::bad_request("A touch screen has: panel (show the partition), entry_chime, chime."));
    }
    if old[field] == value {
        return Ok(json!({ "id": id, "screen": screen, "field": field, "value": value, "unchanged": true }));
    }
    let number = screen.to_string();
    let mut send = vec![("DEVICE_ID", number.as_str())];
    send.extend(SCREEN_FIELDS.iter().map(|(f, _, param)| (*param, if if *f == field { value } else { old[*f] == true } { "True" } else { "False" })));
    crate::director(ctx).await?.agent_request(shown, "UI_ASSOCIATION", &send).await?.check()?;
    let is = |i: &Element| model::state_of(i).is_some_and(|s| screens(&items, &s).iter().any(|s| s["id"] == screen && s[field] == value));
    if !until(ctx, shown, is).await? {
        return Err(AreaError::not_confirmed("The controller accepted the change but the partition still keeps the old one."));
    }
    told(ctx, id);
    Ok(json!({ "id": id, "screen": screen, "field": field, "value": value, "before": !value,
        "undo": back("set_panel_screen", json!({ "id": id, "screen": screen, "field": field, "value": !value })) }))
}

// ---------------------------------------------------------------------------- the week of a thermostat

fn celsius(state: &Element) -> bool {
    locate(state, "scale").is_some_and(|s| s.text.trim().to_ascii_uppercase().starts_with('C'))
}
/// Tenths of a kelvin as degrees: whole ones in Fahrenheit, halves in Celsius.
pub fn warm(tenths: i64, celsius: bool) -> f64 {
    let c = tenths as f64 / 10.0 - 273.15;
    if celsius { (c * 2.0).round() / 2.0 } else { (c * 1.8 + 32.0).round() }
}
pub fn tenths(degrees: f64, celsius: bool) -> i64 {
    let c = if celsius { degrees } else { (degrees - 32.0) / 1.8 };
    ((c + 273.15) * 10.0).round() as i64
}
/// 375 as "06:15".
fn clock(minutes: i64) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}
/// "6:15", "06:15", "6:15 pm" or 375 as minutes.
pub fn minutes(value: &Value) -> Option<i64> {
    let n = match value {
        Value::Number(n) => n.as_i64()?,
        Value::String(s) => {
            let s = s.trim().to_ascii_lowercase();
            let (time, half) = match (s.strip_suffix("am"), s.strip_suffix("pm")) {
                (Some(t), _) => (t, Some(0)),
                (_, Some(t)) => (t, Some(12)),
                _ => (s.as_str(), None),
            };
            let (h, m) = time.trim().split_once(':').unwrap_or((time.trim(), "0"));
            let (h, m): (i64, i64) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
            let h = match half {
                Some(add) if (1..=12).contains(&h) => h % 12 + add,
                Some(_) => return None,
                None => h,
            };
            if !(0..24).contains(&h) || !(0..60).contains(&m) {
                return None;
            }
            h * 60 + m
        }
        _ => return None,
    };
    (0..1440).contains(&n).then_some(n)
}

/// One entry as the controller keeps it: (day from Sunday, entry, minutes, on, heat, cool).
type Entry = (i64, i64, i64, bool, i64, i64);
/// An entry for `set_schedule` with `kelvin: true`.
fn kept(e: &Entry) -> Value {
    json!({ "day": e.0, "entry": e.1, "time": e.2, "on": e.3, "heat": e.4, "cool": e.5 })
}
fn entries(state: &Element) -> Vec<(Entry, String)> {
    let mut out: Vec<(Entry, String)> = locate(state, "scheduleV2")
        .into_iter()
        .flat_map(|s| s.iter("schedule_entry"))
        .filter_map(|e| {
            let n = |a: &str| number(e.attr(a));
            let entry = (n("DayOfWeek")?, n("EntryIndex")?, n("EntryTime")?, yes(e.attr("IsEnabled")), n("HeatSetpoint")?, n("CoolSetpoint")?);
            Some((entry, e.attr("EntryName").unwrap_or("").to_string()))
        })
        .collect();
    out.sort_by_key(|e| (e.0 .0, e.0 .1));
    out
}
fn week(state: &Element) -> Vec<Value> {
    let c = celsius(state);
    entries(state)
        .into_iter()
        .map(|((day, entry, time, on, heat, cool), name)| json!({ "day": day, "entry": entry, "name": name, "time": clock(time), "on": on, "heat": warm(heat, c), "cool": warm(cool, c) }))
        .collect()
}
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// `set_schedule`: entries of a thermostat's week. What is not named stays. Temperatures are in the
/// thermostat's own degrees, or tenths of a kelvin with `kelvin: true` (how a change is taken back).
pub async fn set_schedule(ctx: &Ctx, id: i64, changes: &[Value], kelvin: bool) -> AreaResult {
    let (shown, _) = sides(ctx, id).await?;
    let state = state_of(ctx, shown).await?;
    let now = entries(&state);
    if now.is_empty() {
        return Err(AreaError::bad_request("This device keeps no schedule on the controller."));
    }
    let c = celsius(&state);
    let says = |tag: &str| locate(&state, tag).and_then(|e| e.text.trim().parse::<f64>().ok());
    let unit = if c { "c" } else { "f" };
    let gap = says(&format!("setpoint_heatcool_deadband_{unit}")).unwrap_or(0.0);
    let (mut next, mut old): (Vec<Entry>, Vec<Entry>) = Default::default();
    for change in changes {
        let (day, entry) = (change["day"].as_i64().unwrap_or(-1), change["entry"].as_i64().unwrap_or(-1));
        let (was, name) = now.iter().find(|e| e.0 .0 == day && e.0 .1 == entry).ok_or_else(|| AreaError::not_found(format!("The schedule has no entry {entry} on day {day}. Days count from Sunday, 0; the item op lists the entries.")))?;
        let mut to = *was;
        let place = format!("{} on {}", name, DAYS.get(day as usize).unwrap_or(&"that day"));
        if let Some(v) = change.get("time") {
            to.2 = minutes(v).ok_or_else(|| AreaError::bad_request(format!("{place}: a time is like 06:15 or 6:15 pm.")))?;
        }
        if let Some(v) = change.get("on") {
            to.3 = v.as_bool().ok_or_else(|| AreaError::bad_request(format!("{place}: \"on\" is true or false.")))?;
        }
        for (field, at) in [("heat", &mut to.4), ("cool", &mut to.5)] {
            let Some(v) = change.get(field) else { continue };
            let v = v.as_f64().ok_or_else(|| AreaError::bad_request(format!("{place}: \"{field}\" is a number of degrees.")))?;
            if kelvin {
                *at = v as i64;
                continue;
            }
            let (min, max) = (says(&format!("setpoint_{field}_min_{unit}")), says(&format!("setpoint_{field}_max_{unit}")));
            if min.is_some_and(|m| v < m) || max.is_some_and(|m| v > m) {
                return Err(AreaError::bad_request(format!("{place}: this thermostat can {field} to {} to {} degrees.", min.unwrap_or(0.0), max.unwrap_or(0.0))));
            }
            // The same degrees as before: the number stays as it is.
            if warm(*at, c) != v {
                *at = tenths(v, c);
            }
        }
        // It would move the other one by itself, without a word.
        if !kelvin && (change.get("heat").is_some() || change.get("cool").is_some()) && warm(to.5, c) - warm(to.4, c) < gap {
            return Err(AreaError::bad_request(format!("{place}: cooling has to start at least {gap} degrees above heating.")));
        }
        if to != *was {
            next.push(to);
            old.push(*was);
        }
    }
    if next.is_empty() {
        return Ok(json!({ "id": id, "changed": 0, "unchanged": true }));
    }
    let word = |b: bool| if b { "True" } else { "False" };
    let one = |e: &Entry| format!("<ScheduleEntryUpdate DayOfWeek=\"{}\" EntryIndex=\"{}\" EntryTime=\"{}\" IsEnabled=\"{}\" HeatSetpoint=\"{}\" CoolSetpoint=\"{}\" />", e.0, e.1, e.2, word(e.3), e.4, e.5);
    let xml = format!("<ScheduleUpdate>{}</ScheduleUpdate>", next.iter().map(one).collect::<String>());
    crate::director(ctx).await?.agent_request(shown, "UPDATE_SCHEDULE_ENTRIES", &[("ENTRIES", &xml)]).await?.check()?;
    let has = |i: &Element| model::state_of(i).is_some_and(|s| { let have = entries(&s); next.iter().all(|n| have.iter().any(|h| h.0 == *n)) });
    if !until(ctx, shown, has).await? {
        return Err(AreaError::not_confirmed("The controller accepted the change but the schedule still reads otherwise."));
    }
    told(ctx, id);
    let undo: Vec<Value> = old.iter().map(kept).collect();
    Ok(json!({ "id": id, "changed": next.len(), "undo": back("set_schedule", json!({ "id": id, "changes": undo, "kelvin": true })) }))
}
