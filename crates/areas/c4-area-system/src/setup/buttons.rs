//! What hangs together with a button of a keypad: its light follows what it is connected to, and its
//! connections and scripts go when it is deleted.
//!
//! The controller changes the LED of a button by itself when the button is connected to a light: the
//! behavior becomes "Follow Connection" and the colors become those of the light, and none of it goes
//! back when the connection is taken away (read on 3.4.2 and 4.3.0). So `link` compares the buttons
//! before and after and its way back puts them right, and `remove_button` tells how the buttons are
//! made again.

use c4_ctx::c4_core::decode;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::HashSet;

use super::{button_rows, buttons_are, ends_of, keypad, told, Buttons};
use crate::replace::{self, ask};
use crate::write::back;
use crate::{gone, model};

/// The fields of a button that a connection changes, in the order in which they are put back: the
/// colors can be set only after the LED does not follow the connection any more.
const FOLLOW: [&str; 3] = ["led", "on_color", "off_color"];

/// The calls that make the buttons of `id` what they were.
pub(crate) fn led_back(id: i64, was: &[Value], now: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for w in was {
        let Some(n) = now.iter().find(|n| n["button"] == w["button"] && n["of"] == w["of"]) else { continue };
        for f in FOLLOW.iter().filter(|f| !w[**f].is_null() && n[**f] != w[**f]) {
            // Colors that came from another connection come back with that one.
            if f.ends_with("_color") && w["colors_locked"] == true {
                continue;
            }
            out.push(json!({ "area": crate::KEY, "op": "set_button", "args": { "id": id, "of": w["of"], "button": w["button"], "field": f, "value": w[*f], "if_possible": true } }));
        }
        // A row says only that its colors are locked. One without the word can have them changed.
        if w["colors_locked"] != true && n["colors_locked"] == true && !(w["on_color"].is_null() && w["off_color"].is_null()) {
            out.push(json!({ "area": crate::KEY, "op": "set_button", "args": { "id": id, "of": w["of"], "button": w["button"], "field": "colors_locked", "value": false, "if_possible": true } }));
        }
    }
    out
}

/// The buttons of an item as they are now; none when it has no buttons.
async fn rows_of(ctx: &Ctx, id: i64) -> Vec<Value> {
    let Ok((shown, device)) = super::sides(ctx, id).await else { return Vec::new() };
    let (Ok(a), Ok(b)) = (super::full(ctx, shown).await, super::full(ctx, device).await) else { return Vec::new() };
    super::buttons(&a, Some(&b))
}

/// `link`: connect a point or take its connection away, as the Connections area does, and say how the
/// LEDs of the buttons on both ends get back what they had.
pub async fn link(ctx: &Ctx, args: &Args) -> AreaResult {
    let join = args.bool("join")?;
    let mut send = json!({});
    for k in ["device", "binding", "to_device", "to_binding"] {
        if let Some(v) = args.opt_i64(k)? {
            // What is taken away is taken away from there.
            send[if join { k } else { k.strip_prefix("to_").map_or(k, |k| if k == "device" { "from_device" } else { "from_binding" }) }] = json!(v);
        }
    }
    if !join {
        // Without the other end every connection of the point goes.
        if !args.has("to_device") {
            send["all"] = json!(true);
        }
    } else {
        for k in ["class", "replace"] {
            if args.has(k) {
                send[k] = args.value(k)?.clone();
            }
        }
    }
    let mut ends = vec![args.i64("device")?];
    ends.extend(args.opt_i64("to_device")?);
    let mut was = Vec::new();
    for id in ends {
        was.push((id, rows_of(ctx, id).await));
    }
    let mut v = ask(ctx, "connections", if join { "connect" } else { "disconnect" }, send).await?;
    let mut undo: Vec<Value> = v["undo"].as_array().cloned().unwrap_or_default();
    for c in undo.iter_mut().filter(|c| c["area"].is_null()) {
        c["area"] = json!("connections");
    }
    // The controller changes the LED a moment after the connection.
    let mut led = Vec::new();
    for _ in 0..4 {
        led.clear();
        for (id, rows) in was.iter().filter(|w| !w.1.is_empty()) {
            led.extend(led_back(*id, rows, &rows_of(ctx, *id).await));
        }
        if !led.is_empty() || was.iter().all(|w| w.1.is_empty()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    if !led.is_empty() {
        told(ctx, "button", args.i64("device")?);
    }
    undo.extend(led);
    v["undo"] = json!(c4_area_connections::lamps_last(undo));
    Ok(v)
}

/// `set_button` with `if_possible`: how the way back of a connection asks for the lamp of a button. The connection is what
/// counts: a lamp that cannot be put back is no reason to stop, and is named in `not_back`. A button that follows its
/// connection has its colors locked, whatever it had before.
async fn lamp(ctx: &Ctx, id: i64, of: Option<&str>, button: i64, field: &str, value: &Value, args_quiet: bool) -> AreaResult {
    let mut now = Value::Null;
    // A lock that goes with the LED goes a moment later.
    for turn in 0..if field == "colors_locked" { 5 } else { 1 } {
        if turn > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        now = super::button_side(ctx, id, of).await.ok().and_then(|(_, _, rows)| rows.into_iter().find(|r| r["button"] == button)).unwrap_or_default();
        if now["colors_locked"] != true {
            break;
        }
    }
    if field == "colors_locked" && now["colors_locked"] != true && !now.is_null() {
        return Ok(json!({ "id": id, "button": button, "field": field, "value": value, "unchanged": true }));
    }
    let same = |a: &Value, b: &Value| a == b || a.as_str().zip(b.as_str()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    let quiet = |mut v: Value| { if args_quiet { v.as_object_mut().unwrap().remove("not_back"); } v };
    if same(&now[field], value) {
        return Ok(json!({ "id": id, "button": button, "field": field, "value": value, "unchanged": true }));
    }
    let items = crate::items(ctx).await?;
    let name = items.by_id(id).map_or_else(|| format!("item {id}"), |n| crate::detail::with_room(&items, n));
    let key = now["name"].as_str().filter(|n| !n.is_empty()).map_or_else(|| format!("button {button}"), |n| format!("button \"{n}\""));
    if field == "colors_locked" {
        return Ok(quiet(json!({ "id": id, "button": button, "field": field, "unchanged": true, "not_back": [format!("{name}, {key}: its colors are locked now, they come from its connection. Before they could be changed, and no way back to that is known.")] })));
    }
    let e = match Box::pin(super::set_button(ctx, id, of, button, field, value)).await {
        Ok(v) => return Ok(v),
        Err(e) => e,
    };
    let what = match field { "led" => "what its lamp does", "on_color" => "its color when on", _ => "its color when off" };
    let was = match field { "led" => String::new(), _ => format!(" was {} and", value.as_str().unwrap_or("")) };
    let why = if now["colors_locked"] == true && field != "led" { "a button that follows its connection takes no color of its own".to_string() } else { e.message.trim_end_matches('.').to_string() };
    Ok(quiet(json!({ "id": id, "button": button, "field": field, "unchanged": true, "not_back": [format!("{name}, {key}: {what}{was} was not put back: {why}.")] })))
}

/// What has to be known to make deleted buttons again. Read before they go.
pub(super) struct Kept {
    rows: Vec<Value>,
    links: Vec<Value>,
    scripts: Vec<Value>,
}
pub(super) async fn keep(ctx: &Ctx, id: i64, target: i64, go: &[&Value]) -> AreaResult<Kept> {
    let numbers: Vec<i64> = go.iter().filter_map(|r| r["button"].as_i64()).collect();
    let ends = decode::bindings(&crate::director(ctx).await?.get_bindings_by_device(target).await?.check()?.root);
    let mut links = Vec::new();
    for e in ends.iter().filter(|e| e.device_id == target && numbers.iter().any(|b| ends_of(*b).contains(&e.binding_id))) {
        for o in &e.bound {
            let mut a = json!({ "device": target, "binding": e.binding_id, "to_device": o.device_id, "to_binding": o.binding_id });
            if let Some(class) = o.classes.first().cloned().or_else(|| e.classes.first().map(|c| c.class.clone())) {
                a["class"] = json!(class);
            }
            links.push(a);
        }
    }
    let mut scripts = Vec::new();
    for (device, event) in replace::scripts(ctx, &HashSet::from([id, target])).await? {
        let s = ask(ctx, "programming", "export", json!({ "device": device, "event": event })).await?;
        scripts.push(json!({ "device": device, "event": event, "xml": s["xml"], "text": s["text"] }));
    }
    let state = model::state_of(&super::full(ctx, target).await?).unwrap_or_default();
    let raw = |n: &Value| state.iter("KEYPAD_BUTTON_INFO").find(|e| e.child_text("BUTTON_ID").is_some_and(|t| t.trim() == n.to_string()));
    let rows = go
        .iter()
        .map(|r| {
            let e = raw(&r["button"]);
            let mut out = json!({ "button": r["button"], "engraving": r["engraving"], "engraving_plain": r["engraving_plain"], "order_blank": r["order_blank"] });
            for tag in MADE_WITH {
                out[tag] = json!(e.and_then(|e| e.child_text(tag)).map(str::trim).unwrap_or(""));
            }
            if r["engraving_plain"] == false {
                out["engraving_raw"] = json!(e.and_then(|e| e.child("ENGRAVING")).map(crate::engrave::raw));
            }
            out
        })
        .collect();
    Ok(Kept { rows, links, scripts })
}
/// What a button is made with, all of it: the controller refuses half a button.
const MADE_WITH: [&str; 6] = ["NAME", "ON_COLOR", "OFF_COLOR", "BUTTON_BEHAVIOR", "LED_BEHAVIOR", "SLOTS"];

/// The way back, once the buttons are gone: only the scripts that lost something by it.
pub(super) async fn way_back(ctx: &Ctx, id: i64, kept: Kept) -> Value {
    let mut scripts = Vec::new();
    for s in kept.scripts {
        let (Some(device), Some(event)) = (s["device"].as_i64(), s["event"].as_i64()) else { continue };
        let own = kept.rows.iter().filter_map(|r| r["button"].as_i64()).any(|b| device == id && (event - 5000).div_euclid(100) == b);
        if own || gone::reads(ctx, device, event).await != s["text"].as_str().unwrap_or("") {
            scripts.push(s);
        }
    }
    back("put_back_buttons", json!({ "id": id, "buttons": kept.rows, "links": kept.links, "scripts": scripts }))
}

/// The text of a button, right after something else was done to it: both are one change with one way back. When the text is
/// refused, the change before it stands and the error has its way back.
async fn engrave_too(ctx: &Ctx, id: i64, of: Option<&str>, button: i64, text: &Value, mut done: Value, back_too: bool) -> AreaResult {
    match Box::pin(super::set_button(ctx, id, of, button, "engraving", text)).await {
        Ok(v) => {
            if back_too {
                let first = done["undo"].as_array().cloned().unwrap_or_default();
                done["undo"] = v["undo"].as_array().cloned().unwrap_or_default().into_iter().chain(first).collect();
            }
            done["engraving"] = v["value"].clone();
            Ok(done)
        }
        Err(mut e) => {
            e.message = format!("The name is saved, but not the engraving: {}", e.message);
            Err(e.with_detail(json!({ "undo": done["undo"] })))
        }
    }
}
/// `set_button`, and with `engrave` the new name on the key as well.
pub async fn set(ctx: &Ctx, args: &Args) -> AreaResult {
    let (id, of, button, field, value) = (args.i64("id")?, args.opt_str("of")?, args.i64("button")?, args.str("field")?, args.value("value")?);
    if args.bool_or("if_possible", false)? { return lamp(ctx, id, of, button, field, value, args.bool_or("quiet", false)?).await }
    let v = Box::pin(super::set_button(ctx, id, of, button, field, value)).await?;
    if field == "name" && args.bool_or("engrave", false)? { engrave_too(ctx, id, of, button, value, v, true).await } else { Ok(v) }
}
/// `add_button`, and with `engraving` its text. Undo takes the whole button away again.
pub async fn add(ctx: &Ctx, args: &Args) -> AreaResult {
    let (id, button) = (args.i64("id")?, args.opt_i64("button")?);
    let text = args.opt_str("engraving")?.map(str::trim).filter(|t| !t.is_empty());
    if text.is_some() && button.is_none() {
        return Err(AreaError::bad_request("The engraving is for one button: say which with button."));
    }
    let v = Box::pin(super::add_button(ctx, id, args.opt_str("kind")?.unwrap_or("button"), button, args.opt_str("name")?, args.opt_i64("slots")?.unwrap_or(1))).await?;
    match (text, button) { (Some(t), Some(b)) => engrave_too(ctx, id, Some("keypad"), b, &json!(t), v, false).await, _ => Ok(v) }
}

/// `put_back_buttons`: make deleted buttons again, with their connections and their programming.
pub async fn put_back(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let (target, b, there, _) = keypad(ctx, id).await?;
    let list = |k: &str| -> AreaResult<Vec<Value>> { Ok(args.value(k)?.as_array().cloned().unwrap_or_default()) };
    let (rows, links, scripts) = (list("buttons")?, list("links")?, list("scripts")?);
    let slots = |r: &Value| r["SLOTS"].as_str().and_then(|s| s.parse::<f64>().ok()).map_or(1, |s| s as i64);
    let mut all = super::placed(&there);
    all.extend(rows.iter().map(|r| (r["button"].as_i64().unwrap_or(-1), slots(r))));
    super::fits(&all).map_err(|e| AreaError::conflict(format!("The keypad was changed since. {e}")))?;
    let d = crate::director(ctx).await?;
    for r in &rows {
        let n = r["button"].to_string();
        let mut send = vec![("BUTTON_ID", n.as_str())];
        send.extend(MADE_WITH.iter().map(|t| (*t, r[*t].as_str().unwrap_or(""))));
        d.agent_request(target, "NEW_KEYPAD_BUTTON", &send).await?.check()?;
        if let Some(raw) = r["engraving_raw"].as_str().filter(|t| !t.is_empty()) {
            d.agent_request(target, "KEYPAD_BUTTON_INFO", &[("BUTTON_ID", &n), ("ENGRAVING", raw)]).await?.check()?;
        }
    }
    if !buttons_are(ctx, target, b, |now| rows.iter().all(|r| now.iter().any(|n| n["button"] == r["button"] && n["name"] == r["NAME"]))).await? {
        return Err(AreaError::not_confirmed("The controller accepted the buttons but the keypad does not have them all."));
    }
    told(ctx, "button", id);
    let mut notes = Vec::new();
    for r in &rows {
        let (n, name) = (r["button"].as_i64().unwrap_or(-1), r["NAME"].as_str().unwrap_or(""));
        for f in ["engraving", "order_blank"] {
            let odd = f == "engraving" && r["engraving_plain"] == false;
            if r[f].is_null() || r[f] == "" || r[f] == false || odd {
                continue;
            }
            if let Err(e) = Box::pin(super::set_button(ctx, id, Some(b.of), n, f, &r[f])).await {
                notes.push(format!("{name}: what is engraved on it was not put back ({}).", e.message));
            }
        }
    }
    for l in links {
        if let Err(e) = ask(ctx, "connections", "connect", l).await {
            // The controller gives some back by itself.
            if !e.message.contains("is already connected to") {
                notes.push(format!("A connection was not made again: {}", e.message));
            }
        }
    }
    for s in scripts {
        let xml = s["xml"].as_str().unwrap_or("");
        let (device, event) = (s["device"].as_i64().unwrap_or(0), s["event"].as_i64().unwrap_or(0));
        if !gone::only_less(s["text"].as_str().unwrap_or(""), &gone::reads(ctx, device, event).await) {
            notes.push("A script was changed since, so its lines were not put back.".into());
            continue;
        }
        if let Err(e) = ask(ctx, "programming", "paste", json!({ "device": device, "event": event, "replace": true, "xml": xml })).await {
            notes.push(format!("A script was not put back: {}", e.message));
        }
    }
    let now = look(ctx, target, b).await?;
    told(ctx, "button", id);
    let mut out = json!({ "id": id, "buttons": now.len(), "notes": notes });
    if !notes.is_empty() {
        out["note"] = json!(notes.join(" "));
    }
    Ok(out)
}
async fn look(ctx: &Ctx, target: i64, b: &Buttons) -> AreaResult<Vec<Value>> {
    Ok(model::state_of(&super::full(ctx, target).await?).map(|s| button_rows(b, &s)).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_led_gets_back_what_the_connection_took_and_the_behavior_goes_first() {
        let was = [json!({ "of": "keypad", "button": 0, "led": 2, "on_color": "#00ff00", "off_color": "#330000" }), json!({ "of": "keypad", "button": 1, "led": 2 })];
        let now = [json!({ "of": "keypad", "button": 0, "led": 0, "on_color": "#0000ff", "off_color": "#000000", "colors_locked": true }), json!({ "of": "keypad", "button": 1, "led": 2 })];
        let all = led_back(7, &was, &now);
        let fields: Vec<_> = all.iter().map(|c| c["args"]["field"].as_str().unwrap()).collect();
        assert_eq!(fields, ["led", "on_color", "off_color", "colors_locked"], "whether they stay locked is looked at last");
        assert_eq!(all[1]["args"], json!({ "id": 7, "of": "keypad", "button": 0, "field": "on_color", "value": "#00ff00", "if_possible": true }));
        assert!(led_back(7, &was, &was).is_empty());
    }
    #[test]
    fn colors_of_the_connection_before_are_not_written() {
        let was = [json!({ "of": "keypad", "button": 0, "led": 0, "on_color": "#00ff00", "colors_locked": true })];
        let now = [json!({ "of": "keypad", "button": 0, "led": 0, "on_color": "#0000ff", "colors_locked": true })];
        assert!(led_back(7, &was, &now).is_empty());
    }
}
