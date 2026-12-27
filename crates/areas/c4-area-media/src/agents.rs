//! The two media agents: Recently Played Manager and Media Sessions.
//!
//! Recently Played keeps its history in the agent item's `<state_values>` as plain JSON
//! (`InfoByKey`, `KeyByRoom`, `KeyByDriver`, `TimestampByKey`) and its settings in
//! `<state>` (`<lua_gen_persisting><properties>`). Both come back from `GetItem(agent)`.
//! Seen on the lab controller, Director 3.4.2, agent version 17.
//!
//! Media Sessions answers `GET_AGENT_INFO` (captured from Composer) with
//! `<media_sessions_agent_info>` and keeps its room groups in its `<state>`.

use crate::model::{self, item_ref};
use crate::room::item_state;
use c4_ctx::c4_core::Element;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Items, Value};
use std::collections::BTreeMap;

const RECENT_PROXY: &str = "recentlyplayed-agent";
const RECENT_NAME: &str = "Recently Played Manager";
const SESSIONS_FILE: &str = "control4_agent_media_sessions.c4i";

/// The settings of Recently Played a user may change, with the values each accepts.
const RECENT_SETTINGS: [(&str, [&str; 2]); 2] = [("Agent Enabled", ["On", "Off"]), ("Debug Mode", ["Off", "On"])];

/// A web address without its query string: signed links carry access tokens there.
pub fn strip_query(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or("").to_string()
}

/// `{":index:31": ..}` -> 31. The agent writes numeric table keys this way.
fn index_key(key: &str) -> Option<i64> {
    key.strip_prefix(":index:").unwrap_or(key).trim().parse().ok()
}

fn entry_row(items: &Items, key: &str, info: &Value, stamps: &Value) -> Value {
    let c = &info["container"];
    let text = |v: &Value| v.as_str().map(str::to_string);
    let driver_id = info["driverId"].as_i64();
    json!({
        "key": key,
        "title": text(&c["title"]),
        "subtitle": text(&c["subtitle"]),
        "item_type": text(&c["itemType"]),
        "image": c["image"].as_str().map(strip_query),
        "driver": driver_id.map(|id| item_ref(items, id)),
        "played_at": stamps[key].as_i64(),
    })
}

fn sorted_entries(items: &Items, table: &Value, stamps: &Value) -> Vec<Value> {
    let mut rows: Vec<Value> = table
        .as_object()
        .map(|o| o.iter().map(|(k, v)| entry_row(items, k, v, stamps)).collect())
        .unwrap_or_default();
    rows.sort_by_key(|r| std::cmp::Reverse(r["played_at"].as_i64().unwrap_or(0)));
    rows
}

/// The `<property>` rows of a `<lua_gen_persisting>` state.
fn state_properties(state: Option<&Element>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(st) = state {
        for p in st.iter("property") {
            if let Some(name) = p.child_text("name") {
                out.insert(name.trim().to_string(), p.child_text("value").unwrap_or("").trim().to_string());
            }
        }
    }
    out
}

/// The JSON tables of an item's `<state_values>`.
fn state_values(root: &Element) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    if let Some(sv) = root.iter("state_values").next() {
        for v in sv.children_named("value") {
            if let Some(name) = v.attr("name") {
                let parsed = serde_json::from_str::<Value>(v.text.trim()).unwrap_or(Value::Null);
                out.insert(name.to_string(), parsed);
            }
        }
    }
    out
}

/// Build the `recent` reply from a `GetItem(agent)` reply.
pub fn recent_from_item(items: &Items, agent_id: i64, agent_name: &str, root: &Element) -> Value {
    let state = item_state(root);
    let props = state_properties(state.as_ref());
    let values = state_values(root);
    let null = Value::Null;
    let stamps = values.get("TimestampByKey").unwrap_or(&null);
    let all = sorted_entries(items, values.get("InfoByKey").unwrap_or(&null), stamps);

    let mut rooms = Vec::new();
    if let Some(by_room) = values.get("KeyByRoom").and_then(Value::as_object) {
        for (k, table) in by_room {
            let Some(room_id) = index_key(k) else { continue };
            let mut row = item_ref(items, room_id);
            row["entries"] = json!(sorted_entries(items, table, stamps));
            rooms.push(row);
        }
    }
    let mut drivers = Vec::new();
    if let Some(by_driver) = values.get("KeyByDriver").and_then(Value::as_object) {
        for (k, table) in by_driver {
            let Some(driver_id) = index_key(k) else { continue };
            let mut row = item_ref(items, driver_id);
            row["entries"] = json!(sorted_entries(items, table, stamps));
            drivers.push(row);
        }
    }
    let enabled = values
        .get("AgentEnabled")
        .and_then(|v| v.get(":boolean:").and_then(Value::as_bool).or_else(|| v.as_bool()))
        .or_else(|| props.get("Agent Enabled").map(|v| v == "On"));
    json!({
        "installed": true,
        "agent": { "id": agent_id, "name": agent_name },
        "enabled": enabled,
        "version": props.get("Agent Version"),
        "history_size": props.get("History Size").and_then(|v| v.parse::<i64>().ok()),
        "settings": RECENT_SETTINGS.iter().map(|(name, options)| json!({
            "name": name,
            "value": props.get(*name),
            "options": options,
        })).collect::<Vec<_>>(),
        "entries": all,
        "rooms": rooms,
        "drivers": drivers,
    })
}

/// Op `recent`: what was played lately, by room and by service.
pub async fn recent(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let Some(agent) = model::agent_by_proxy(&items, RECENT_PROXY, RECENT_NAME) else {
        return Ok(json!({
            "installed": false,
            "reason": "This project has no Recently Played Manager agent.",
        }));
    };
    let d = ctx.director().await?;
    let item = d.get_item(agent.id).await?.check()?;
    Ok(recent_from_item(&items, agent.id, &agent.name, &item.root))
}

/// Op `recent_setting` (write): change one setting of Recently Played, then read it back.
///
/// `UPDATE_PROPERTY` with `Name` and `Value` (the shape of `c4_core`'s `update_property`).
/// **Untested live:** it edits an agent that already exists in the lab project.
pub async fn recent_setting(ctx: &Ctx, name: &str, value: &str) -> AreaResult {
    let Some((setting, options)) = RECENT_SETTINGS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) else {
        return Err(AreaError::bad_request(format!(
            "\"{name}\" is not a setting that can be changed here. Use Agent Enabled or Debug Mode."
        )));
    };
    let Some(value) = options.iter().find(|o| o.eq_ignore_ascii_case(value)) else {
        return Err(AreaError::bad_request(format!("{setting} takes {} or {}.", options[0], options[1])));
    };
    let items = ctx.items().await?;
    let agent = model::agent_by_proxy(&items, RECENT_PROXY, RECENT_NAME)
        .ok_or_else(|| AreaError::not_found("This project has no Recently Played Manager agent."))?;
    let d = ctx.director().await?;
    let was = state_properties(item_state(&d.get_item(agent.id).await?.check()?.root).as_ref()).get(*setting).cloned();
    if was.as_deref() == Some(*value) { return Ok(json!({ "name": setting, "value": value, "unchanged": true })) }
    // Only what can be set can be put back.
    let undo = match was.and_then(|w| options.iter().find(|o| o.eq_ignore_ascii_case(&w))) { Some(w) => json!([{ "op": "recent_setting", "args": { "name": setting, "value": w } }]), None => json!([]) };
    d.update_property(agent.id, setting, value).await?.check()?;
    // The driver applies the property on its own thread: give it a moment before reading back.
    let mut seen = None;
    for _ in 0..6 {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        let item = d.get_item(agent.id).await?.check()?;
        let props = state_properties(item_state(&item.root).as_ref());
        seen = props.get(*setting).cloned();
        if seen.as_deref() == Some(*value) {
            return Ok(json!({ "name": setting, "value": value, "undo": undo }));
        }
    }
    Err(AreaError::not_confirmed(format!(
        "The Director accepted the change, but {setting} still reads \"{}\".",
        seen.unwrap_or_default()
    )))
}

/// Op `recent_clear` (write): empty the history, then read it back.
///
/// The agent's own action "Clear History" (`<action><command>ClearHistory</command>` in
/// its driver data), sent as `LUA_ACTION` with `ACTION`, the shape Composer's driver
/// screens use (`coverage/device-commands.json`, screen `lua_gen`).
/// **Untested live:** it removes data that exists in the lab project.
pub async fn recent_clear(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let agent = model::agent_by_proxy(&items, RECENT_PROXY, RECENT_NAME)
        .ok_or_else(|| AreaError::not_found("This project has no Recently Played Manager agent."))?;
    let d = ctx.director().await?;
    d.device_request(agent.id, "LUA_ACTION", &[("ACTION", "ClearHistory")])
        .await?
        .check()?;
    let mut left = 0;
    for _ in 0..6 {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        let item = d.get_item(agent.id).await?.check()?;
        left = state_values(&item.root)
            .get("InfoByKey")
            .and_then(Value::as_object)
            .map(|o| o.len())
            .unwrap_or(0);
        if left == 0 {
            return Ok(json!({ "cleared": true }));
        }
    }
    Err(AreaError::not_confirmed(format!(
        "The Director accepted the request, but the history still has {left} entries."
    )))
}

/// `<media_sessions_agent_info>` -> JSON.
pub fn parse_sessions_info(root: &Element) -> Option<Value> {
    let info = root.iter("media_sessions_agent_info").next()?;
    let num = |n: &str| info.child_text(n).and_then(|t| t.trim().parse::<i64>().ok());
    Some(json!({
        "upper_volume_threshold": num("upper_volume_threshold"),
        "min": num("min_upper_volume_threshold"),
        "max": num("max_upper_volume_threshold"),
    }))
}

/// Op `sessions`: the Media Sessions agent (volume limit of the session slider, room groups).
pub async fn sessions(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let Some(agent) = model::agent_by_file(&items, SESSIONS_FILE) else {
        return Ok(json!({ "installed": false, "reason": "This project has no Media Sessions agent." }));
    };
    let d = ctx.director().await?;
    let info = parse_sessions_info(&d.get_agent_info(agent.id).await?.check()?.root);
    let item = d.get_item(agent.id).await?.check()?;
    let groups: Vec<Value> = item_state(&item.root)
        .and_then(|st| st.child("groups").map(|g| g.children.iter().map(|c| c.to_json()).collect()))
        .unwrap_or_default();
    Ok(json!({
        "installed": true,
        "agent": { "id": agent.id, "name": agent.name },
        "info": info,
        "groups": groups,
    }))
}

/// Op `sessions_threshold` (write): the highest volume the session slider may reach.
///
/// `SET_UPPER_VOLUME_THRESHOLD` with `upper_volume_threshold`, the command and parameter of
/// Composer's own Media Sessions screen (`coverage/device-commands.json`). Read back with
/// `GET_AGENT_INFO`. **Untested live** with a new value: it edits an agent that already
/// exists in the lab project.
pub async fn sessions_threshold(ctx: &Ctx, value: i64) -> AreaResult {
    let items = ctx.items().await?;
    let agent = model::agent_by_file(&items, SESSIONS_FILE)
        .ok_or_else(|| AreaError::not_found("This project has no Media Sessions agent."))?;
    let d = ctx.director().await?;
    let before = parse_sessions_info(&d.get_agent_info(agent.id).await?.check()?.root)
        .ok_or_else(|| AreaError::not_confirmed("The Media Sessions agent did not answer with its settings."))?;
    let (min, max) = (before["min"].as_i64().unwrap_or(0), before["max"].as_i64().unwrap_or(100));
    if value < min || value > max {
        return Err(AreaError::bad_request(format!("The limit must be between {min} and {max}.")));
    }
    d.device_request(agent.id, "SET_UPPER_VOLUME_THRESHOLD", &[("upper_volume_threshold", &value.to_string())])
        .await?
        .check()?;
    let after = parse_sessions_info(&d.get_agent_info(agent.id).await?.check()?.root);
    match after {
        Some(a) if a["upper_volume_threshold"] == json!(value) => {
            let was = &before["upper_volume_threshold"];
            let undo = if was.is_i64() && *was != json!(value) { json!([{ "op": "sessions_threshold", "args": { "value": was } }]) } else { json!([]) };
            Ok(json!({ "info": a, "unchanged": *was == json!(value), "undo": undo }))
        }
        Some(a) => Err(AreaError::not_confirmed(format!(
            "The Director accepted the change, but the limit still reads {}.",
            a["upper_volume_threshold"]
        ))),
        None => Err(AreaError::not_confirmed("The Media Sessions agent did not answer after the change.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_links_lose_their_tokens() {
        assert_eq!(
            strip_query("https://example.invalid/art/1.jpg?X-Token=abc&Sig=def"),
            "https://example.invalid/art/1.jpg"
        );
        assert_eq!(strip_query("https://example.invalid/a.png"), "https://example.invalid/a.png");
    }

    #[test]
    fn index_keys_are_numbers() {
        assert_eq!(index_key(":index:31"), Some(31));
        assert_eq!(index_key("54"), Some(54));
        assert_eq!(index_key("abc"), None);
    }

    #[test]
    fn media_sessions_info_is_read() {
        let xml = "<c4soap name=\"SendToDevice\" result=\"1\"><media_sessions_agent_info>\
                   <upper_volume_threshold>75</upper_volume_threshold>\
                   <min_upper_volume_threshold>10</min_upper_volume_threshold>\
                   <max_upper_volume_threshold>100</max_upper_volume_threshold>\
                   </media_sessions_agent_info></c4soap>";
        let v = parse_sessions_info(&Element::parse(xml).unwrap()).unwrap();
        assert_eq!(v, json!({ "upper_volume_threshold": 75, "min": 10, "max": 100 }));
    }

    #[test]
    fn state_values_are_json_tables() {
        let xml = "<c4soap name=\"GetItem\" result=\"1\"><item><id>12</id><state_values>\
                   <value name=\"TimestampByKey\">{\"k1\":1700000000}</value>\
                   <value name=\"Broken\">not json</value></state_values></item></c4soap>";
        let v = state_values(&Element::parse(xml).unwrap());
        assert_eq!(v["TimestampByKey"]["k1"], json!(1700000000));
        assert_eq!(v["Broken"], Value::Null);
    }
}
