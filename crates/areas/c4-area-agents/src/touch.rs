//! UI Configuration, the tabs Screensaver, Device Settings and User: what the touch screens of the house do
//! when nobody uses them, and who each of them belongs to.
//!
//! These live in the screen itself (its `uidevice.c4i` part), not in the agent. The commands are the ones Composer's page
//! sends to every ticked screen: `SET_SCREENSAVER_CONFIG` (`MODE`, `CONFIG`, `GLOBAL_CONFIG`), `SET_SCREENSAVER_MODE`,
//! `SET_SCREENSAVER_START_TIME`, `SET_RETURN_HOME_TIMEOUT` and `SET_DEFAULT_UI_USER`. Composer cannot show what a screen
//! has; its item does, so every change is read back here. Tried on the sealed 4.3.0 with a T4 and a T5:
//! * `CONFIG` takes the place of everything the mode had, `GLOBAL_CONFIG` changes only what it names;
//! * `CONFIG` without `GLOBAL_CONFIG` is accepted and forgotten;
//! * an empty mode or time puts a screen back to never having been set; the user cannot be emptied again.

use crate::extra::changed;
use crate::state::{driver_base, truthy, Names};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::c4_core::item_type;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::BTreeMap;

/// The models Composer offers: for the screen saver, for "Return to Home After", for the user.
const T4: &str = "uidevice_ts_t4_";
const T5: &str = "uidevice_ts_t5_";
const CORES: &[&str] = &["control4_core1", "control4_core3", "control4_core5", "control4_corelite"];

pub const MODES: &[(&str, &str)] = &[("none", "None"), ("blank", "Blank"), ("dateandtime", "Date and Time"), ("media", "Current Media"), ("photos", "Photos"), ("custom", "Custom")];
/// What belongs to one mode: mode, the controller's word, Composer's label.
pub const OPTIONS: &[(&str, &str, &str)] = &[
    ("dateandtime", "nightmode", "Low Light Mode"), ("media", "usedateandtime", "Date and Time"), ("photos", "fittoscreen", "Fit To Screen"),
    ("custom", "usemedia", "Media"), ("custom", "usetime", "Time"), ("custom", "usedate", "Date"), ("custom", "usetemp", "Temperature"),
    ("custom", "showoutdoortemp", "Show Outdoor Temperature"), ("custom", "usephoto", "Photo"), ("custom", "fittoscreen", "Fit To Screen"),
];
/// For every mode: our field, the controller's word, whether it is a number, and Composer's start value.
const ALWAYS: &[(&str, &str, bool, &str)] = &[
    ("animate_text", "c4_animate_text", false, "true"), ("brightness_control", "c4_screensaver_show_brightness", false, "true"), ("night_mode", "c4_screen_off_enabled", false, "false"),
    ("turn_off", "c4_screen_off_start_hour", true, "24"), ("turn_on", "c4_screen_off_stop_hour", true, "6"),
];
/// Which of the two temperatures: it is only kept while the temperature is shown.
const INDOORS: &str = "custom.showoutdoortemp";
pub const AFTER: &[i64] = &[15, 30, 45, 60, 120, 180, 300, 600, 900, 1200, 1500, 1800, 2700, 3600];
pub const HOME: &[i64] = &[0, 60, 120, 180, 300, 600, 900, 1200, 1500, 1800, 2700, 3600];

struct Screen { id: i64, name: String, room: String, file: String }
impl Screen {
    fn saver(&self) -> bool { self.file.starts_with(T4) || CORES.contains(&self.file.as_str()) }
    fn home(&self) -> bool { self.file.starts_with(T4) }
    fn user(&self) -> bool { self.file.starts_with(T4) || self.file.starts_with(T5) }
}
async fn all(ctx: &Ctx) -> AreaResult<Vec<Screen>> {
    let items = ctx.items().await?;
    let names = Names::load(ctx).await?;
    Ok(items.of_type(item_type::DRIVER).iter().filter_map(|d| {
        let part = d.children.iter().find(|c| c.driver_file.as_deref() == Some("uidevice.c4i"))?;
        let s = Screen { id: part.id, name: part.name.clone(), room: names.room(d.id).to_string(), file: driver_base(d.driver_file.as_deref().unwrap_or("")) };
        (s.saver() || s.user()).then_some(s)
    }).collect())
}

/// The fields of a screen as text; one that was never set is not in it.
type Now = BTreeMap<String, String>;
/// What its item keeps. A value of the screen saver is a small JSON text with the word and what it is.
fn kept(state: &Element) -> Now {
    let mut now = Now::new();
    let mut put = |k: &str, v: &str| if !v.trim().is_empty() { now.insert(k.into(), v.trim().into()); };
    for (tag, field) in [("screensaver_mode", "mode"), ("screensaver_starttime", "begin_after"), ("return_home_starttime", "return_home")] { put(field, state.child_text(tag).unwrap_or("")) }
    let values = |tag: &str| -> Vec<(String, String)> {
        let v: Value = state.child_text(tag).and_then(|t| t.parse().ok()).unwrap_or(Value::Null);
        let of = |x: &Value| Some((x["property_key"].as_str()?.to_string(), match &x["current_value"] { Value::String(s) => s.clone(), v => v.to_string() }));
        v["component_configs"].as_array().into_iter().flatten().flat_map(|c| c["properties"].as_array().into_iter().flatten()).filter_map(of).collect()
    };
    for (field, word, ..) in ALWAYS { for (k, v) in values(word) { if k == *word { put(field, &v) } } }
    for (mode, _) in MODES { for (k, v) in values(mode) { if let Some(o) = k.rsplit('.').next().filter(|o| OPTIONS.iter().any(|x| x.0 == *mode && x.1 == *o)) { put(&format!("{mode}.{o}"), &v) } } }
    now
}
async fn now(ctx: &Ctx, s: &Screen) -> AreaResult<Now> {
    let d = ctx.director().await?;
    let r = d.get_item(s.id).await?.check()?;
    let text = r.root.descendants().find(|e| e.name == "state").map(|e| e.text.clone()).unwrap_or_default();
    let mut now = Element::parse(&text).map(|e| kept(&e)).unwrap_or_default();
    if s.user() {
        let r = d.agent_request(s.id, "GET_DEFAULT_UI_USER", &[]).await?.check()?;
        let u = crate::extra::first(&r.root, "default_ui_user").to_string();
        // Composer calls the user every house has "default".
        now.insert("user".into(), if u.is_empty() || u == "primaryuser" { "default".into() } else { u });
    }
    Ok(now)
}
fn json_of(s: &Screen, now: &Now) -> Value {
    let has = |k: &str| match k { "user" => s.user(), "return_home" => s.home(), _ => s.saver() };
    let now: Now = now.iter().filter(|(k, _)| has(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    json!({ "id": s.id, "name": s.name, "room": s.room, "screensaver": s.saver(), "return_home": s.home(), "user": s.user(), "now": now })
}

/// `touch_screens`: every touch screen with what it does now, and the users a screen can belong to.
pub async fn list(ctx: &Ctx) -> AreaResult {
    let mut out = vec![];
    for s in all(ctx).await? { out.push(json_of(&s, &now(ctx, &s).await?)) }
    // Composer lists only the users of type 2.
    let mut users = vec!["default".to_string()];
    if let Ok(agent) = crate::extra::find(ctx, "agent_identity", "Identity").await {
        let r = crate::extra::send(ctx, agent, "GET_USERS", &[]).await?;
        users.extend(r.iter("user").filter(|u| u.child_text("type").is_some_and(|t| t.trim() == "2")).filter_map(|u| u.child_text("username")).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()));
    }
    let pairs = |l: &[(&str, &str)]| l.iter().map(|(v, t)| json!({ "value": v, "label": t })).collect::<Vec<_>>();
    Ok(json!({ "screens": out, "users": users, "modes": pairs(MODES), "options": OPTIONS.iter().map(|(m, o, t)| json!({ "key": format!("{m}.{o}"), "mode": m, "label": t })).collect::<Vec<_>>() }))
}

/// The new value in the controller's writing, or why it cannot be. Null: as if it was never set.
fn checked(field: &str, v: &Value) -> Result<String, String> {
    let text = match v { Value::Null => return if matches!(field, "mode" | "begin_after" | "return_home") { Ok(String::new()) } else { Err(format!("{field} needs a value.")) }, Value::String(s) => s.trim().to_string(), v => v.to_string() };
    let number = |list: &dyn Fn(i64) -> bool, say: &str| text.parse::<i64>().ok().filter(|n| list(*n)).map(|n| n.to_string()).ok_or_else(|| say.to_string());
    match field {
        "mode" => MODES.iter().find(|m| m.0 == text).map(|m| m.0.to_string()).ok_or_else(|| format!("The screen saver is one of: {}.", MODES.iter().map(|m| m.0).collect::<Vec<_>>().join(", "))),
        "begin_after" => number(&|n| (1..=86_400).contains(&n), "It begins after 1 second to 24 hours."),
        "return_home" => number(&|n| (0..=86_400).contains(&n), "It goes home after 0 (never) to 86400 seconds."),
        "turn_off" | "turn_on" => number(&|n| (0..=24).contains(&n), "An hour is 1 to 24, where 24 is midnight.").map(|h| if h == "0" { "24".into() } else { h }),
        "user" => if text.is_empty() { Err("Give the name of the user, or default.".into()) } else { Ok(text) },
        f if ALWAYS.iter().any(|a| a.0 == f) || OPTIONS.iter().any(|(m, o, _)| f.split_once('.') == Some((m, o))) => match text.to_lowercase().as_str() { "true" | "1" => Ok("true".into()), "false" | "0" => Ok("false".into()), _ => Err(format!("{f} is true or false.")) },
        f => Err(format!("A touch screen has no setting \"{f}\".")),
    }
}
/// `CONFIG` for one mode: all of its options, because what is not named is lost.
fn config(mode: &str, want: &Now) -> String {
    let on = |o: &str| want.get(&format!("{mode}.{o}")).is_some_and(|v| truthy(v));
    let mut out: Vec<String> = OPTIONS.iter().filter(|x| x.0 == mode && x.1 != "showoutdoortemp").map(|(_, o, _)| format!("{o}:boolean:{}", on(o))).collect();
    // One of the two, and only with a temperature. Composer starts with outdoors.
    if mode == "custom" && on("usetemp") { let out_doors = want.get("custom.showoutdoortemp").is_none_or(|v| truthy(v)); out.extend([format!("showoutdoortemp:boolean:{out_doors}"), format!("showindoortemp:boolean:{}", !out_doors)]) }
    out.join(",")
}
fn globals(want: &Now) -> String { ALWAYS.iter().map(|(f, word, n, start)| format!("{word}:{}:{}", if *n { "integer" } else { "boolean" }, want.get(*f).map_or(*start, String::as_str))).collect::<Vec<_>>().join(",") }

/// `touch_screen_set`: change what one screen does. `set` names the fields as `touch_screens` gives them in `now`.
pub async fn set(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let given = args.get("set").and_then(Value::as_object).filter(|s| !s.is_empty()).ok_or_else(|| AreaError::bad_request("Say what to change, for example set: { \"mode\": \"photos\" }."))?;
    let s = all(ctx).await?.into_iter().find(|s| s.id == id).ok_or_else(|| AreaError::not_found(format!("There is no touch screen {id}.")))?;
    let mut new = Now::new();
    for (k, v) in given { new.insert(k.clone(), checked(k, v).map_err(AreaError::bad_request)?); }
    let old = now(ctx, &s).await?;
    // Composer switches these three off with a blank screen: there is nothing to dim, move or turn off.
    if new.get("mode").is_some_and(|m| m == "blank") { for f in ["animate_text", "brightness_control", "night_mode"] { new.entry(f.into()).or_insert("false".into()); } }
    let saver = new.keys().any(|k| !matches!(k.as_str(), "return_home" | "user"));
    if saver && !s.saver() { return Err(AreaError::conflict(format!("{} has its own page for the screen saver: its Properties in System Design.", s.name))) }
    if new.contains_key("return_home") && !s.home() { return Err(AreaError::conflict(format!("{} has this on its own Properties in System Design.", s.name))) }
    if new.contains_key("user") && !s.user() { return Err(AreaError::conflict(format!("{} belongs to no user.", s.name))) }
    let mut want = old.clone();
    want.extend(new.clone());
    let d = ctx.director().await?;
    let tell = |command: &'static str, params: Vec<(&'static str, String)>| { let d = &d; async move { d.agent_request(id, command, &params.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>()).await?.check().map(|_| ()) } };
    let mode = want.get("mode").cloned().unwrap_or_default();
    if saver {
        // Each mode whose options change is written whole; the present one is written with a change of the mode too.
        let mut modes: Vec<&str> = new.keys().filter_map(|k| k.split_once('.')).map(|x| x.0).collect();
        if modes.is_empty() { modes.push(if mode.is_empty() { "blank" } else { &mode }) }
        modes.dedup();
        for m in modes {
            let mut p = vec![("MODE", m.to_string())];
            let c = config(m, &want);
            if !c.is_empty() { p.push(("CONFIG", c)) }
            p.push(("GLOBAL_CONFIG", globals(&want)));
            tell("SET_SCREENSAVER_CONFIG", p).await?;
        }
        if new.contains_key("mode") { tell("SET_SCREENSAVER_MODE", vec![("MODE", mode.clone())]).await?; }
        // A saver that never got a time would never begin: one minute, as on Composer's page.
        if let Some(t) = new.get("begin_after").cloned().or_else(|| (new.contains_key("mode") && !matches!(mode.as_str(), "" | "none") && !old.contains_key("begin_after")).then(|| "60".into())) { new.insert("begin_after".into(), t.clone()); tell("SET_SCREENSAVER_START_TIME", vec![("TIME", t)]).await?; }
    }
    if let Some(t) = new.get("return_home") { tell("SET_RETURN_HOME_TIMEOUT", vec![("TIME", t.clone())]).await?; }
    if let Some(u) = new.get("user") { tell("SET_DEFAULT_UI_USER", vec![("USERNAME", if u == "default" { "primaryuser".into() } else { u.clone() })]).await?; }
    changed(ctx);
    let after = now(ctx, &s).await?;
    if let Some((k, _)) = new.iter().find(|(k, v)| after.get(*k).map_or("", String::as_str) != v.as_str() && !(*k == "return_home" && v.is_empty()) && !(*k == INDOORS && !want.get("custom.usetemp").is_some_and(|v| truthy(v)))) { return Err(AreaError::not_confirmed(format!("The controller accepted it, but {} still has its old value on {}.", k, s.name))) }
    // Back to what it had. What had no value of its own goes back to where the controller starts.
    let back: Vec<(String, Value)> = new.iter().filter(|(k, v)| old.get(*k) != Some(*v) && !(*k == INDOORS && !old.contains_key(INDOORS))).map(|(k, _)| (k.clone(), match old.get(k) {
        Some(v) => json!(v),
        None => match ALWAYS.iter().find(|a| a.0 == k) { Some(a) => json!(a.3), None if k.contains('.') => json!("false"), None => Value::Null },
    })).collect();
    let mut v = json_of(&s, &after);
    v["unchanged"] = json!(back.is_empty());
    v["undo"] = if back.is_empty() { json!([]) } else { json!([{ "op": "touch_screen_set", "args": { "id": id, "set": back.into_iter().collect::<Value>() } }]) };
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn now(p: &[(&str, &str)]) -> Now { p.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    #[test]
    fn a_mode_is_written_whole() {
        assert_eq!(config("custom", &now(&[("custom.usetime", "true")])), "usemedia:boolean:false,usetime:boolean:true,usedate:boolean:false,usetemp:boolean:false,usephoto:boolean:false,fittoscreen:boolean:false");
        assert!(config("custom", &now(&[("custom.usetemp", "true")])).ends_with("showoutdoortemp:boolean:true,showindoortemp:boolean:false"));
        assert!(config("custom", &now(&[("custom.usetemp", "true"), ("custom.showoutdoortemp", "false")])).ends_with("showoutdoortemp:boolean:false,showindoortemp:boolean:true"));
        assert_eq!((config("blank", &now(&[])).as_str(), config("photos", &now(&[("photos.fittoscreen", "true")])).as_str()), ("", "fittoscreen:boolean:true"));
    }
    #[test]
    fn a_screen_is_read_from_its_item() {
        let c = |id: &str, key: &str, v: &str| format!("{{\"component_configs\":[{{\"component_id\":\"{id}\",\"properties\":[{{\"current_value\":{v},\"property_key\":\"{key}\"}}]}}]}}");
        let x = format!("<uidevice_save><screensaver_mode>photos</screensaver_mode><photos>{}</photos><c4_screen_off_start_hour>{}</c4_screen_off_start_hour><screensaver_starttime/><return_home_starttime>600</return_home_starttime></uidevice_save>", c("photos", "com.control4.screensaver.photos.fittoscreen", "true"), c("c4_screen_off_start_hour", "c4_screen_off_start_hour", "23"));
        assert_eq!(kept(&Element::parse(&x).unwrap()), now(&[("mode", "photos"), ("photos.fittoscreen", "true"), ("return_home", "600"), ("turn_off", "23")]));
    }
    #[test]
    fn values_are_checked() {
        assert_eq!(checked("turn_off", &json!(0)).unwrap(), "24");
        assert_eq!(checked("begin_after", &Value::Null).unwrap(), "");
        for (f, v) in [("mode", json!("party")), ("turn_on", json!(25)), ("night_mode", json!("maybe")), ("color", json!(1)), ("custom.usefoo", json!(true)), ("user", json!(""))] { assert!(checked(f, &v).is_err(), "{f}") }
    }
}
