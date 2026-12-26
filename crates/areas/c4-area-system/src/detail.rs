//! Everything the Properties pane shows for one item: where it is, its driver information,
//! the driver's properties with their current values, its actions, the stored settings of a
//! room or a light, and the programming that belongs to it.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use c4_ctx::c4_core::decode::{self, CodeItem, ItemNode};
use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Items, Value};

use crate::model::{self, Defs};

fn txt<'e>(e: Option<&'e Element>, name: &str) -> &'e str {
    e.and_then(|e| e.child_text(name)).map(str::trim).unwrap_or("")
}

pub(crate) fn truthy(s: &str) -> bool {
    matches!(s.trim(), "1" | "True" | "true" | "TRUE")
}

pub(crate) fn not_found(id: i64) -> AreaError {
    AreaError::not_found(format!("There is no item {id} in the project. It may have been removed; read the project again."))
}

/// One item read fresh from the Director with `GetItem` (state and driver definition included).
pub(crate) async fn get_item(ctx: &Ctx, id: i64) -> AreaResult<Element> {
    let d = crate::director(ctx).await?;
    let r = d.get_item(id).await?.check()?;
    model::item_in(&r.root, id)
        .cloned()
        .ok_or_else(|| not_found(id))
}

/// The settings a room keeps in its stored state (Miscellaneous and Navigator tabs).
pub(crate) const ROOM_FIELDS: &[(&str, &str, &str, &str, &str)] = &[
    // (key, state tag, command, command parameter, kind)
    ("use_default_volumes", "UseDefaultVolumes", "SET_USE_DEFAULT_VOLUMES", "USE_DEFAULTS", "bool"),
    ("default_audio_volume", "DefaultAudioVolume", "SET_DEFAULT_AUDIO_VOLUME", "DEFAULT_VAL", "percent"),
    ("default_video_volume", "DefaultVideoVolume", "SET_DEFAULT_VIDEO_VOLUME", "DEFAULT_VAL", "percent"),
    ("mute_when_paused", "MuteWhenPaused", "SET_MUTE_WHEN_PAUSED", "ENABLED", "bool"),
    ("announcements_disabled", "AnnouncementDisabled", "SET_ANNOUNCEMENT_DISABLED", "disabled", "bool"),
    ("room_hidden", "RoomHidden", "SET_HIDE_ROOM", "HIDDEN", "bool"),
    ("temperature_hidden", "TempHidden", "SET_TEMP_HIDDEN", "HIDDEN", "bool"),
    ("eq_hidden", "EqHidden", "SET_EQ_HIDDEN", "HIDDEN", "bool"),
];

/// The settings a light keeps in its stored state (Brightness and Rates tabs).
pub(crate) const LIGHT_FIELDS: &[(&str, &str, &str, &str)] = &[
    // (key and state tag, command parameter, unit, label)
    ("MIN_ON_LEVEL", "LEVEL", "%", "Min On"),
    ("MAX_ON_LEVEL", "LEVEL", "%", "Max On"),
    ("CLICK_RATE_UP", "RATE", "ms", "Click Rate Up"),
    ("CLICK_RATE_DOWN", "RATE", "ms", "Click Rate Down"),
    ("HOLD_RATE_UP", "RATE", "ms", "Hold Ramp Rate Up"),
    ("HOLD_RATE_DOWN", "RATE", "ms", "Hold Ramp Rate Down"),
    ("COLD_START_LEVEL", "LEVEL", "%", "Cold Start Level"),
    ("COLD_START_TIME", "TIME", "ms", "Cold Start Time"),
];

pub(crate) fn room_values(state: Option<&Element>) -> Value {
    let mut out = serde_json::Map::new();
    for (key, tag, _, _, kind) in ROOM_FIELDS {
        let v = state.and_then(|s| s.child_text(tag)).map(str::trim);
        let value = match (v, *kind) {
            (None, _) => Value::Null,
            (Some(v), "bool") => Value::Bool(truthy(v)),
            (Some(v), _) => v.parse::<i64>().map(Value::from).unwrap_or(Value::Null),
        };
        out.insert((*key).to_string(), value);
    }
    Value::Object(out)
}

/// The longest a light can take when it does not say so itself: a day, in ms.
pub(crate) const LONGEST_RATE: i64 = 86_400_000;

/// What a light can be set to, as it says itself (`can`) or its driver file does. `None` when it
/// does not have this setting: a switch stores the ramp rates of a dimmer too.
pub(crate) fn light_limits(state: &Element, tag: &str) -> Option<(i64, i64)> {
    let says = |t: &str| crate::setup::locate(state, t).map(|e| e.text.trim().to_string());
    // Without a word about it, it is taken as it is stored.
    let has = |t: &str| says(t).map_or_else(|| crate::setup::locate(state, "capabilities").is_none(), |v| truthy(&v));
    let number = |tags: [&str; 2], other: i64| tags.iter().find_map(|t| says(t).as_deref().and_then(crate::setup::whole)).unwrap_or(other);
    if says("can/dimmer").or_else(|| says("capabilities/dimmer")).is_some_and(|v| !truthy(&v)) {
        return None;
    }
    match tag {
        "MIN_ON_LEVEL" | "MAX_ON_LEVEL" => has("capabilities/min_max").then_some((1, 100)),
        "CLICK_RATE_UP" | "CLICK_RATE_DOWN" => has("capabilities/click_rates")
            .then(|| (number(["can/CLICK_RATE_MIN", "capabilities/click_rate_min"], 0), number(["can/CLICK_RATE_MAX", "capabilities/click_rate_max"], LONGEST_RATE))),
        "HOLD_RATE_UP" | "HOLD_RATE_DOWN" => has("capabilities/hold_rates")
            .then(|| (number(["can/HOLD_RATE_MIN", "capabilities/hold_rate_min"], 0), number(["can/HOLD_RATE_MAX", "capabilities/hold_rate_max"], LONGEST_RATE))),
        _ => (says("can/cold_start").map_or_else(|| has("capabilities/cold_start"), |v| truthy(&v))).then_some((0, if tag == "COLD_START_TIME" { 15_000 } else { 100 })),
    }
}
/// The level a light goes to when it is switched on, where that is its preset "On". A light that
/// can be told which preset to use has that choice on its page instead.
pub(crate) const ON_LEVEL: &str = "ON_LEVEL";
pub(crate) fn on_level(state: &Element, item: &Element) -> Option<Value> {
    let says = |t: &str| crate::setup::locate(state, t).map(|e| truthy(&e.text));
    if says("can/dimmer") != Some(true) || says("can/brightness_on_mode_preset") == Some(true) || says("can/brightness_on_mode_previous") == Some(true) {
        return None;
    }
    let on = crate::setup::presets(item, "Level").into_iter().find(|p| p["id"] == 1)?;
    Some(json!({ "key": ON_LEVEL, "label": "Default On Brightness", "value": on["level"], "unit": "%", "min": 1, "max": 100 }))
}

/// What a light stores of its brightness and its speed, as rows.
pub(crate) fn light_values(state: Option<&Element>) -> Vec<Value> {
    let Some(state) = state else { return Vec::new() };
    let mut out = Vec::new();
    for (tag, _, unit, label) in LIGHT_FIELDS {
        let now = crate::setup::locate(state, tag).and_then(|e| crate::setup::whole(&e.text));
        if let (Some(n), Some((min, max))) = (now, light_limits(state, tag)) {
            out.push(json!({ "key": tag, "label": label, "value": n, "unit": unit, "min": min, "max": max }));
        }
    }
    out
}

/// `Sink Light (Kitchen)`: a name that can be told from the same name in another room.
pub(crate) fn with_room(items: &Items, n: &ItemNode) -> String {
    let room = items.path(n.id).iter().rev().find(|p| p.item_type == t::ROOM && p.id != n.id).map(|p| p.name.clone());
    room.map_or_else(|| n.name.clone(), |r| format!("{} ({r})", n.name))
}

/// What a driver says about its settings right now (`GET_PROPERTIES_SYNC`, as Composer asks when
/// its page opens): the values, which ones it hides, and the choices of a list it fills itself.
/// None when it does not answer; what is stored has to do then.
pub(crate) async fn said(ctx: &Ctx, owner: i64, dd: Option<&Element>) -> Option<Element> {
    dd?.find("config/properties/property")?;
    let d = crate::director(ctx).await.ok()?;
    let answer = tokio::time::timeout(Duration::from_secs(4), d.agent_request(owner, "GET_PROPERTIES_SYNC", &[])).await.ok()?;
    answer.ok()?.check().ok().map(|r| r.root)
}

/// The items a setting of a driver can hold, by the files it names. Composer's rule:
/// `roomdevice.c4i` stands for the rooms; anything else is the file of a part or of its driver,
/// and what is kept is the part. A driver without parts goes by itself. Without a file: any part.
fn choices(items: &Items, files: &[String]) -> Vec<Value> {
    let files: HashSet<String> = files.iter().map(|f| f.to_ascii_lowercase()).collect();
    let named = |n: &ItemNode| n.driver_file.as_ref().is_some_and(|f| files.contains(&f.to_ascii_lowercase()));
    let fits = |n: &ItemNode| match n.item_type {
        t::ROOM => files.contains("roomdevice.c4i"),
        t::PROXY => files.is_empty() || named(n) || items.by_id(n.parent).is_some_and(|p| p.item_type == t::DRIVER && named(p)),
        t::DRIVER => named(n) && !n.children.iter().any(|c| c.item_type == t::PROXY),
        _ => false,
    };
    // Names repeat, so each carries its room.
    items.all().into_iter().filter(|n| fits(n)).map(|n| json!({ "value": n.id.to_string(), "label": with_room(items, n) })).collect()
}

/// The definition of a driver's properties merged with their current values. `said` is the
/// driver's own answer about them.
pub(crate) fn properties(items: &Items, dd: Option<&Element>, state: Option<&Element>, said: Option<&Element>) -> Vec<Value> {
    let mut values = model::property_values(state);
    values.extend(model::property_values(said));
    let now: HashMap<&str, &Element> = said.into_iter().flat_map(|s| s.iter("property")).filter_map(|p| Some((p.child_text("name")?, p))).collect();
    let mut out = Vec::new();
    let Some(dd) = dd else { return out };
    for p in dd.find_all("config/properties/property") {
        let name = p.child_text("name").unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let ty = txt(Some(p), "type").to_ascii_uppercase();
        // Flagged by the driver, or named like a key or a token: hidden either way.
        let password = truthy(txt(Some(p), "password")) || ty == "PASSWORD" || model::is_secret_name(&name);
        let default = p.child_text("default").unwrap_or("");
        let current = values.get(&name).map(String::as_str);
        let now = now.get(name.as_str());
        let mut options: Vec<String> = p
            .find_all("items/item")
            .iter()
            .map(|i| i.text.trim().to_string())
            .collect();
        // The driver can fill a list while it runs, and hide a setting that has no use now.
        if let Some(list) = now.and_then(|n| n.child_text("list")) {
            options = list.split(',').map(str::to_string).collect();
        }
        let hidden = now.and_then(|n| n.child_text("attribs")?.trim().parse::<i64>().ok()).map_or_else(|| truthy(txt(Some(p), "hidden")), |a| a & 1 != 0);
        let mut row = json!({
            "name": name,
            "type": if ty.is_empty() { "STRING".to_string() } else { ty.clone() },
            "readonly": truthy(txt(Some(p), "readonly")),
            "hidden": hidden,
            "password": password,
            "multiselect": truthy(txt(Some(p), "multiselect")),
            "description": p.child_text("description").or(p.child_text("tooltip")).unwrap_or("").trim(),
            "stored": current.is_some(),
        });
        if password {
            // A password reads back scrambled: never show it, never send it back.
            row["value"] = json!("");
            row["has_value"] = json!(current.is_some_and(|v| !v.is_empty()));
        } else {
            row["value"] = json!(current.unwrap_or(default));
            row["default"] = json!(default);
        }
        if let Some(min) = p.child_text("minimum").and_then(|v| v.trim().parse::<f64>().ok()) {
            row["min"] = json!(min);
        }
        if let Some(max) = p.child_text("maximum").and_then(|v| v.trim().parse::<f64>().ok()) {
            row["max"] = json!(max);
        }
        if ty == "DEVICE_SELECTOR" {
            row["choices"] = json!(choices(items, &options));
            row["files"] = json!(options);
        } else if ty == "VARIABLE_SELECTOR" {
            // Stored as "device,variable"; the driver can ask for one kind of them.
            row["variable_type"] = json!(txt(Some(p), "variabletype").to_ascii_lowercase());
        } else if !options.is_empty() {
            row["options"] = json!(options);
        }
        out.push(row);
    }
    out
}

/// The buttons of the Actions tab.
pub(crate) fn actions(items: &Items, dd: Option<&Element>) -> Vec<Value> {
    let Some(dd) = dd else { return Vec::new() };
    dd.find_all("config/actions/action")
        .iter()
        .filter_map(|a| {
            let command = a.child_text("command")?.trim().to_string();
            if command.is_empty() {
                return None;
            }
            let params: Vec<Value> = a
                .find_all("params/param")
                .iter()
                .map(|p| {
                    let ty = txt(Some(p), "type").to_ascii_uppercase();
                    let listed: Vec<String> = p.find_all("items/item").iter().map(|i| i.text.trim().to_string()).collect();
                    let devices = ty == "DEVICE_SELECTOR";
                    json!({
                        "name": txt(Some(p), "name"),
                        "type": ty,
                        "default": txt(Some(p), "default"),
                        "min": p.child_text("minimum").and_then(|v| v.trim().parse::<f64>().ok()),
                        "max": p.child_text("maximum").and_then(|v| v.trim().parse::<f64>().ok()),
                        "choices": if devices { json!(choices(items, &listed)) } else { json!([]) },
                        "options": if devices { Vec::new() } else { listed },
                        "multiselect": truthy(txt(Some(p), "multiselect")),
                        "variable_type": txt(Some(p), "variabletype").to_ascii_lowercase(),
                    })
                })
                .collect();
            Some(json!({ "name": a.child_text("name").unwrap_or(&command).trim(), "command": command, "params": params }))
        })
        .collect()
}

fn info(items: &Items, defs: &Defs, device: &ItemNode, shown: &ItemNode, dd: Option<&Element>) -> Value {
    let proxy = model::proxy_kind(items, defs, shown);
    let proxy_file = if shown.id != device.id { shown.driver_file.clone() } else { None };
    let control = {
        let c = txt(dd, "controlmethod");
        if c.is_empty() { txt(dd, "control") } else { c }
    };
    let driver_name = {
        let n = txt(dd, "name");
        if n.is_empty() { device.name.as_str() } else { n }
    };
    json!({
        "name": driver_name,
        "proxy": proxy,
        "manufacturer": txt(dd, "manufacturer"),
        "model": txt(dd, "model"),
        "creator": txt(dd, "creator"),
        "control_method": control,
        "created": txt(dd, "created"),
        "modified": txt(dd, "modified"),
        "version": txt(dd, "version"),
        "copyright": txt(dd, "copyright"),
        "minimum_os_version": txt(dd, "minimum_os_version"),
        "category": model::category(defs, device, shown),
        "device_id": device.id,
        "proxy_id": if shown.id != device.id { json!(shown.id) } else { Value::Null },
        "device_file": model::driver_file(items, device),
        "proxy_file": proxy_file,
    })
}

fn child_rows(items: &Items, defs: &Defs, n: &ItemNode) -> Vec<Value> {
    n.children
        .iter()
        .filter(|c| c.item_type != t::AGENT)
        .map(|c| {
            let s = model::shown(c);
            let kind = model::kind(s);
            let proxy = model::proxy_kind(items, defs, s);
            let cat = model::category(defs, c, s);
            json!({ "id": s.id, "name": s.name, "kind": kind, "icon": model::icon(kind, &proxy, &cat), "proxy": proxy })
        })
        .collect()
}

/// `item`: all the Properties pane needs for one item.
pub async fn item(ctx: &Ctx, id: i64) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let defs = Defs::new(&items);
    let r = model::resolve(&items, node);
    // A driver item is shown as its first proxy.
    let shown = if node.item_type == t::DRIVER { model::shown(node) } else { node };
    let kind = model::kind(shown);
    let path: Vec<Value> = items
        .path(shown.id)
        .iter()
        .filter(|n| n.item_type != t::DRIVER || n.id == shown.id)
        .map(|n| json!({ "id": n.id, "name": n.name, "kind": model::kind(n) }))
        .collect();
    let element = items.element(shown.id);
    let mut out = json!({
        "id": shown.id,
        "deviceId": r.device.id,
        "name": shown.name,
        "type": shown.item_type,
        "kind": kind,
        "path": path,
        "created": element.and_then(|e| e.child_text("created_datetime")).unwrap_or("").trim(),
        "image": shown.small_image,
        "children": Value::Null,
    });
    out["children"] = if matches!(shown.item_type, t::DRIVER | t::PROXY) {
        // A device lists its other parts (a receiver its tuners, a controller its screen).
        json!(r
            .proxies
            .iter()
            .filter(|p| p.id != shown.id)
            .map(|p| {
                let proxy = model::proxy_kind(&items, &defs, p);
                let cat = model::category(&defs, r.device, p);
                json!({ "id": p.id, "name": p.name, "kind": "device", "icon": model::icon("device", &proxy, &cat), "proxy": proxy })
            })
            .collect::<Vec<_>>())
    } else {
        json!(child_rows(&items, &defs, shown))
    };

    match shown.item_type {
        t::PROJECT | t::SITE | t::BUILDING | t::FLOOR => {
            let all = shown.walk();
            out["counts"] = json!({
                "rooms": all.iter().filter(|n| n.item_type == t::ROOM).count(),
                "devices": crate::tree::devices_in(&items, &defs, shown),
            });
            out["icon"] = json!(model::icon(kind, "", ""));
        }
        t::ROOM => {
            let full = get_item(ctx, shown.id).await?;
            let state = model::state_of(&full);
            out["room"] = room_values(state.as_ref());
            out["icon"] = json!("room");
            out["counts"] = json!({ "devices": crate::tree::devices_in(&items, &defs, shown) });
        }
        _ => {
            // The driver item holds the driver's properties; a proxy holds its own state.
            let device_full = crate::setup::full(ctx, r.device.id).await?;
            let proxy_full = if shown.id != r.device.id { Some(crate::setup::full(ctx, shown.id).await?) } else { None };
            let dd_live = device_full.child("devicedata").filter(|d| d.child("config").is_some());
            let dd = dd_live.or_else(|| defs.of(r.device));
            let device_state = model::state_of(&device_full);
            let proxy_state = proxy_full.as_ref().and_then(model::state_of);
            let proxy = model::proxy_kind(&items, &defs, shown);
            let cat = model::category(&defs, r.device, shown);
            out["icon"] = json!(model::icon(kind, &proxy, &cat));
            out["proxy"] = json!(proxy);
            out["category"] = json!(cat);
            out["info"] = info(&items, &defs, r.device, shown, dd);
            let mut rows = properties(&items, dd, device_state.as_ref(), said(ctx, r.device.id, dd).await.as_ref());
            for row in rows.iter_mut().filter(|r| r["type"] == "VARIABLE_SELECTOR") {
                row["shown"] = json!(variable_name(ctx, &items, row["value"].as_str().unwrap_or("")).await);
            }
            out["properties"] = json!(rows);
            out["actions"] = json!(actions(&items, dd));
            let doc = dd.and_then(|d| d.find("config/documentation"));
            out["documentation"] = match doc {
                Some(d) => json!({ "file": d.attr("file").unwrap_or(""), "text": d.text.trim() }),
                None => Value::Null,
            };
            out["proxies"] = json!(r
                .proxies
                .iter()
                .map(|p| json!({ "id": p.id, "name": p.name, "proxy": model::proxy_kind(&items, &defs, p) }))
                .collect::<Vec<_>>());
            // Composer's own pages: what the shown part stores, then what the driver item stores.
            let on = crate::setup::On::Shown;
            let mut setup = crate::setup::rows(on, proxy_full.as_ref().unwrap_or(&device_full));
            setup.extend(crate::setup::rows(crate::setup::On::Driver, &device_full));
            out["setup"] = json!(setup);
            let part = proxy_full.as_ref().unwrap_or(&device_full);
            out["buttons"] = json!(crate::setup::buttons(part, Some(&device_full)));
            out["can_add_buttons"] = json!(proxy.starts_with("keypad") && crate::setup::keypad_kind(dd).0);
            out["lua"] = json!(dd.is_some_and(|d| d.find("config/script").is_some() || txt(Some(d), "control") == "lua_gen"));
            if proxy.starts_with("light") {
                out["presets"] = json!(crate::setup::presets(part, "Level"));
                out["color_presets"] = json!(crate::setup::presets(part, "Color"));
                let st = proxy_state.as_ref().or(device_state.as_ref());
                let mut rows = light_values(st);
                // A light that only switches has no way of dimming to choose, though some of them store one.
                if let (true, Some(all)) = (rows.is_empty(), out["setup"].as_array_mut()) {
                    all.retain(|r| r["key"] != "dimmer.DIMMING_MODE");
                }
                if let Some(on) = st.and_then(|s| on_level(s, part)) {
                    rows.insert(0, on);
                }
                if !rows.is_empty() {
                    out["light"] = json!(rows);
                }
            }
            crate::lists::of(&items, proxy_state.as_ref().or(device_state.as_ref()), device_state.as_ref(), &mut out);
            let mut state = proxy_state.or(device_state).unwrap_or_default();
            state.children.retain(|c| !crate::setup::ABOUT.contains(&c.name.as_str()) && !c.name.starts_with("schedule"));
            out["state"] = json!(model::state_rows(&state, 300));
        }
    }
    Ok(out)
}

/// The name of a variable that is kept as "device,variable".
pub(crate) async fn variable(ctx: &Ctx, kept: &str) -> Option<String> {
    let (device, id) = kept.split_once(',')?;
    let (device, id): (i64, i64) = (device.trim().parse().ok()?, id.trim().parse().ok()?);
    let reply = crate::director(ctx).await.ok()?.get_variable(device, id).await.ok()?.check().ok()?;
    decode::variables(&reply.root).into_iter().find(|v| v.variable_id == id && v.device_id == device).map(|v| v.name)
}

/// A variable that a setting holds, in words: its name and whose it is.
async fn variable_name(ctx: &Ctx, items: &Items, kept: &str) -> Option<String> {
    let whose = kept.split_once(',')?.0.trim().parse().ok().and_then(|id| items.by_id(id));
    Some(match (variable(ctx, kept).await, whose) {
        (Some(name), Some(n)) => format!("{name} of {}", with_room(items, n)),
        (Some(name), None) => name,
        _ => format!("One that is gone ({kept})"),
    })
}

/// `raw`: one item as the Director describes it (`GetItem`), with secrets blanked.
pub async fn raw(ctx: &Ctx, id: i64) -> AreaResult {
    let full = get_item(ctx, id).await?;
    let secret: HashSet<String> = full
        .find_all("devicedata/config/properties/property")
        .iter()
        .filter(|p| truthy(txt(Some(p), "password")) || txt(Some(p), "type").eq_ignore_ascii_case("PASSWORD"))
        .filter_map(|p| p.child_text("name").map(str::to_string))
        .collect();
    let masked = model::masked(&full, &|name| secret.contains(name) || model::is_secret_name(name));
    Ok(json!({ "id": id, "item": masked.to_json(), "xml": masked.to_xml() }))
}

/// `Room->Device`, the way Composer names the target of a script line.
fn target_name(items: &Items, id: i64) -> Option<String> {
    let n = items.by_id(id)?;
    let room = items.path(id).into_iter().rev().find(|p| p.item_type == t::ROOM && p.id != id);
    Some(match room {
        Some(r) => format!("{}->{}", r.name, n.name),
        None => n.name.clone(),
    })
}

/// Lines whose stored text is a pattern and no sentence: a variable (`#!"{VNAME} = True";VNAME=..`), a scene or a button by its number.
pub(crate) fn is_pattern(display: &str) -> bool {
    display.trim_start().starts_with("#!") || display.contains("SCENE_ID=") || display.contains("BTN_ID=")
}
/// The sentences of the lines of a script, by the number of the line, as the Programming page says them.
pub(crate) fn sentences(steps: &Value, out: &mut HashMap<i64, String>) {
    for s in steps.as_array().into_iter().flatten() {
        if let (Some(id), Some(t)) = (s["id"].as_i64(), s["text"].as_str().filter(|t| !t.is_empty())) {
            out.insert(id, t.to_string());
        }
        sentences(&s["steps"], out);
    }
}

/// The label of a script line with the driver's `NAME` placeholder filled in. `said`: the sentences of its script, when it
/// has a line that needs them.
fn display_of(items: &Items, s: &CodeItem, said: &HashMap<i64, String>) -> String {
    if is_pattern(&s.display) {
        return said.get(&s.id).cloned().unwrap_or_else(|| s.display.clone());
    }
    if !s.display.contains("NAME") {
        return s.display.clone();
    }
    match target_name(items, s.device) {
        Some(name) => s.display.replace("NAME", &name),
        None => s.display.clone(),
    }
}

fn step_json(items: &Items, s: &CodeItem, said: &HashMap<i64, String>) -> Value {
    json!({
        "id": s.id,
        "type": s.kind,
        "kind": match s.kind { 1 => "command", 2 => "if", 3 => "while", 4 => "else", _ => "other" },
        "display": display_of(items, s, said),
        "device": s.device,
        "enabled": s.enabled,
        "children": s.subitems.iter().map(|c| step_json(items, c, said)).collect::<Vec<_>>(),
    })
}

fn event_name(items: &Items, defs: &Defs, device_id: i64, event_id: i64) -> String {
    let Some(n) = items.by_id(device_id) else { return format!("Event {event_id}") };
    let want = event_id.to_string();
    for holder in [Some(n), items.by_id(n.parent)].into_iter().flatten() {
        if let Some(dd) = defs.of(holder) {
            if let Some(ev) = dd.find_all("events/event").into_iter().find(|e| txt(Some(e), "id") == want) {
                let d = txt(Some(ev), "description");
                let name = txt(Some(ev), "name");
                let text = if d.is_empty() { name.to_string() } else { d.replace("NAME", &n.name) };
                if !text.is_empty() {
                    return text;
                }
            }
        }
    }
    format!("Event {event_id}")
}

fn uses(items: &Items, step: &CodeItem, ids: &HashSet<i64>, said: &HashMap<i64, String>, out: &mut Vec<String>) {
    if ids.contains(&step.device) && !step.display.trim().is_empty() {
        out.push(display_of(items, step, said));
    }
    for s in &step.subitems {
        uses(items, s, ids, said, out);
    }
}

/// The number under which the project's variables have their scripts. No item has it.
const VARIABLES: i64 = 100_001;

/// Whose script it is. None when that device is gone: OS 4 keeps its scripts until it restarts.
pub(crate) fn owner_of(items: &Items, device: i64) -> Option<String> {
    if device == VARIABLES { Some("Variables".into()) } else { items.by_id(device).map(|n| n.name.clone()) }
}

/// Every script of the project, read at most every 20 seconds.
pub(crate) async fn code(ctx: &Ctx) -> AreaResult<std::sync::Arc<Vec<decode::CodeEvent>>> {
    let ctx2 = ctx.clone();
    ctx.cached("system:code", Duration::from_secs(20), move || async move {
        let d = ctx2.director().await?;
        let reply = d.get_code_items().await?.check()?;
        Ok(decode::code_events(&reply.root))
    })
    .await
}

/// `programming`: the scripts that belong to an item (its events) and the scripts elsewhere
/// that act on it, for the Summary tab.
pub async fn programming(ctx: &Ctx, id: i64) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    // Its number is 1, and that also stands in lines that belong to no device at all ("Else").
    if node.item_type == t::PROJECT {
        return Ok(json!({ "id": id, "events": [], "used_by": [] }));
    }
    let defs = Defs::new(&items);
    let r = model::resolve(&items, node);
    let mut ids: HashSet<i64> = HashSet::from([node.id]);
    if matches!(node.item_type, t::DRIVER | t::PROXY) {
        ids.insert(r.device.id);
        ids.extend(r.proxies.iter().map(|p| p.id));
    }
    let events = code(ctx).await?;
    // The sentences of the Programming page: it also knows the buttons of a keypad.
    let mut words: HashMap<(i64, i64), String> = HashMap::new();
    let none = HashMap::new();
    let uses_it = |ev: &decode::CodeEvent| {
        let said = &none;
        let mut lines = Vec::new();
        ev.steps.iter().for_each(|s| uses(&items, s, &ids, said, &mut lines));
        !lines.is_empty()
    };
    let there = |e: &&decode::CodeEvent| !e.steps.is_empty() && owner_of(&items, e.device_id).is_some();
    let who: HashSet<i64> = events.iter().filter(there).filter(|e| ids.contains(&e.device_id) || uses_it(e)).map(|e| e.device_id).collect();
    for device in who {
        let Ok(v) = crate::replace::ask(ctx, "programming", "events", json!({ "id": device })).await else { continue };
        let rows = v["events"].as_array().into_iter().flatten();
        words.extend(rows.filter_map(|e| Some(((device, e["id"].as_i64()?), e["text"].as_str().filter(|t| !t.is_empty())?.to_string()))));
    }
    // A line about a variable, a scene or a button is stored as a pattern: only those scripts are asked for their sentences.
    fn patterns(s: &CodeItem) -> bool { is_pattern(&s.display) || s.subitems.iter().any(patterns) }
    let mut spoken: HashMap<(i64, i64), HashMap<i64, String>> = HashMap::new();
    for ev in events.iter().filter(there).filter(|e| e.steps.iter().any(patterns)).filter(|e| ids.contains(&e.device_id) || uses_it(e)) {
        let at = (ev.device_id, ev.event_id);
        let Ok(v) = crate::replace::ask(ctx, "programming", "script", json!({ "device": at.0, "event": at.1 })).await else { continue };
        sentences(&v["steps"], spoken.entry(at).or_default());
    }
    let name = |device: i64, event: i64| words.get(&(device, event)).cloned().unwrap_or_else(|| event_name(&items, &defs, device, event));
    let mut own = Vec::new();
    let mut used = Vec::new();
    for ev in events.iter().filter(there) {
        let said = spoken.get(&(ev.device_id, ev.event_id)).unwrap_or(&none);
        if ids.contains(&ev.device_id) {
            own.push(json!({
                "device": ev.device_id,
                "event": ev.event_id,
                "name": name(ev.device_id, ev.event_id),
                "steps": ev.steps.iter().map(|s| step_json(&items, s, said)).collect::<Vec<_>>(),
                "count": ev.count_steps(),
            }));
        } else {
            let mut lines = Vec::new();
            for s in &ev.steps {
                uses(&items, s, &ids, said, &mut lines);
            }
            if !lines.is_empty() {
                let owner = owner_of(&items, ev.device_id).unwrap_or_default();
                used.push(json!({
                    "device": ev.device_id,
                    "event": ev.event_id,
                    "owner": owner,
                    "name": name(ev.device_id, ev.event_id),
                    "lines": lines,
                }));
            }
        }
    }
    Ok(json!({ "id": id, "events": own, "used_by": used }))
}
