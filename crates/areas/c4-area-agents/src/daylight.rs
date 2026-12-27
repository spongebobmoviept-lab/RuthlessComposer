//! The Daylight agent: programs that move the brightness and the white of lights through the day. What is sent is
//! what the agent's own Settings page sends (its driver file has that page); its answers and the reading of the
//! programs (`GET_DAYLIGHT_PROGRAMS`) are measured on 4.3.0. The agent answers `status` 0, or 502 for a program
//! it does not have, 504 for a name that is taken, 700 for values it cannot use.

use crate::extra::{changed, find, send};
use crate::state::{truthy, Names};
use c4_ctx::c4_core::item_type;
use c4_ctx::c4_core::xml::{esc, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

const PARTS: [&str; 3] = ["morning", "midday", "evening"];
const BRIGHT: (i64, i64) = (1, 100);
const WHITE: (i64, i64) = (1000, 7000);
/// Sunrise and sunset stand at least this many minutes from each other, both ways round.
const APART: i64 = 180;

/// What to do before a program can follow the sun.
pub const PLACE_FIRST: &str = "Set Latitude and Longitude of the project in System Design";
/// Whether the project says where the house is. Without it a program that follows the sun silences the agent for good: no
/// answer to anything, until the position is set and the controller was restarted (4.3.0; 0, 0 is a position to it).
async fn placed(ctx: &Ctx) -> bool { place(ctx).await.is_none_or(|(a, b)| is_number(&a) && is_number(&b)) }
/// Latitude and longitude of the project as it has them; `None` when the controller does not say.
async fn place(ctx: &Ctx) -> Option<(String, String)> {
    let d = ctx.director().await.ok()?;
    let said = |r: c4_ctx::c4_core::Result<c4_ctx::c4_core::Response>| r.ok().map(|r| r.root.text_content().trim().to_string());
    Some((said(d.get_latitude().await)?, said(d.get_longitude().await)?))
}
/// A program that keeps a place of its own, and how many kilometres that is from the project. `None`: it has none, or the same.
fn elsewhere(program: &Value, home: &(String, String)) -> Option<i64> {
    let at = |v: &Value| v.as_str().and_then(|t| t.trim().parse::<f64>().ok());
    let (a, b) = (at(&program["latitude"])?, at(&program["longitude"])?);
    let (c, d) = (home.0.parse::<f64>().ok()?, home.1.parse::<f64>().ok()?);
    // Flat is good enough here: the question is whether it is the same town. 0, 0 is what nobody set.
    if (a, b) == (0.0, 0.0) { return None }
    let km = (((a - c) * 111.2).powi(2) + ((b - d) * 111.2 * c.to_radians().cos()).powi(2)).sqrt();
    (km > 5.0).then_some(km.round() as i64)
}
fn is_number(t: &str) -> bool { t.trim().parse::<f64>().is_ok() }
async fn ask(ctx: &Ctx, agent: i64, command: &str, params: &[(&str, &str)]) -> AreaResult<Element> {
    let r = send(ctx, agent, command, params).await?;
    let status = r.iter("status").next().map(|s| s.text_content().trim().to_string()).unwrap_or_default();
    match status.as_str() {
        "0" => Ok(r),
        "502" => Err(AreaError::not_found("The agent has no such program.")),
        "504" => Err(AreaError::conflict("There is already a program with this name.")),
        "700" => Err(AreaError::bad_request("The agent cannot use these values.")),
        "" if !placed(ctx).await => Err(AreaError::not_confirmed(format!("The Daylight agent does not answer. It has a program that follows the sun, and the project does not say where the house is. {PLACE_FIRST}, then restart the controller."))),
        "" => Err(AreaError::not_confirmed("The Daylight agent did not answer. It starts a moment after the controller; try again.")),
        s => Err(AreaError::fault(command, format!("the agent answered {s}"))),
    }
}
fn text<'a>(e: &'a Element, k: &str) -> &'a str { e.child_text(k).map(str::trim).unwrap_or("") }
fn num(e: &Element, k: &str) -> i64 { text(e, k).parse::<f64>().map(|n| n.round() as i64).unwrap_or(0) }
fn ids(t: &str) -> Vec<i64> { t.split(',').filter_map(|n| n.trim().parse().ok()).collect() }
/// "7:00" or "19:30" in minutes.
fn minutes(t: &str) -> Option<i64> { let (h, m) = t.trim().split_once(':')?; let (h, m) = (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?); ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m) }
fn clock(m: i64) -> String { format!("{:02}:{:02}", m / 60, m % 60) }

fn program(p: &Element) -> Value {
    let three = |k: &str| json!({ "morning": num(p, &format!("{k}_morning")), "midday": num(p, &format!("{k}_midday")), "evening": num(p, &format!("{k}_evening")) });
    let custom = text(p, "type") == "1";
    let mut v = json!({
        "id": num(p, "id"), "name": text(p, "name"), "custom": custom, "active": truthy(text(p, "active")), "devices": ids(text(p, "devices")), "following": ids(text(p, "active_devices")),
        "led_on": text(p, "active_led_color"), "led_off": text(p, "inactive_led_color"), "brightness_now": num(p, "brightness"), "white_now": num(p, "color_correlated_temperature"),
    });
    if custom {
        v["steps"] = p.child("events").into_iter().flat_map(|e| e.iter("event")).map(|e| json!({ "time": text(e, "time"), "brightness": num(e, "brightness"), "white": num(e, "color_correlated_temperature") })).collect();
    } else {
        v["follow_sun"] = json!(!truthy(text(p, "use_virtual_times")));
        v["sunrise"] = json!(text(p, "virtual_sunrise_time"));
        v["sunset"] = json!(text(p, "virtual_sunset_time"));
        v["brightness"] = three("brightness");
        v["white"] = three("color_correlated_temperature");
        for k in ["latitude", "longitude", "address"] { v[k] = json!(text(p, k)) }
    }
    v
}
/// The first program of a project gets number 0 (4.3.0). A block without a number is none.
fn read(r: &Element) -> Vec<Value> { r.iter("program").filter(|p| text(p, "id").parse::<i64>().is_ok()).map(program).collect() }
async fn programs(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Value>> { Ok(read(&ask(ctx, agent, "GET_DAYLIGHT_PROGRAMS", &[]).await?)) }

pub async fn list(ctx: &Ctx) -> AreaResult {
    let agent = find(ctx, "agent_daylight", "Daylight").await?;
    let mut all = programs(ctx, agent).await?;
    let home = place(ctx).await;
    if let Some(h) = &home { for p in &mut all { if let Some(km) = elsewhere(p, h) { p["elsewhere_km"] = json!(km) } } }
    let can = ask(ctx, agent, "GET_SUPPORTED_DEVICE_IDS", &[]).await?;
    let mut can: Vec<i64> = can.iter("devices").next().map(|d| ids(&d.text_content())).unwrap_or_default();
    for p in &all { for d in p["devices"].as_array().into_iter().flatten().filter_map(Value::as_i64) { if !can.contains(&d) { can.push(d) } } }
    let names = Names::load(ctx).await?;
    Ok(json!({ "agent_id": agent, "placed": home.as_ref().is_none_or(|(a, b)| is_number(a) && is_number(b)), "place": home.map(|(a, b)| json!({ "latitude": a, "longitude": b })), "programs": all, "lights": can.iter().map(|d| json!({ "id": d, "name": names.label(*d) })).collect::<Vec<_>>() }))
}

/// What a program is before it is changed: the agent's own values for a new one, two steps for a custom one.
async fn start(ctx: &Ctx, agent: i64, custom: bool) -> AreaResult<Value> {
    let r = ask(ctx, agent, "GET_DEFAULTS", &[]).await?;
    let d = r.iter("defaults").next().cloned().ok_or_else(|| AreaError::not_confirmed("The Daylight agent did not say its values for a new program."))?;
    let three = |k: &str| json!({ "morning": num(&d, &format!("{k}_morning")), "midday": num(&d, &format!("{k}_midday")), "evening": num(&d, &format!("{k}_evening")) });
    let (b, w) = (three("brightness"), three("color_correlated_temperature"));
    let mut v = json!({ "name": "", "custom": custom, "devices": [], "led_on": "#00FF00", "led_off": "#FF0000", "follow_sun": true, "sunrise": text(&d, "sunrise_time"), "sunset": text(&d, "sunset_time"), "latitude": "", "longitude": "", "address": "" });
    if custom {
        v["steps"] = json!([{ "time": text(&d, "sunrise_time"), "brightness": b["morning"], "white": w["morning"] }, { "time": "13:00", "brightness": b["midday"], "white": w["midday"] }, { "time": text(&d, "sunset_time"), "brightness": b["evening"], "white": w["evening"] }]);
    }
    v["brightness"] = b;
    v["white"] = w;
    Ok(v)
}
fn between(v: &Value, (a, b): (i64, i64), what: &str) -> AreaResult<i64> { v.as_i64().filter(|n| (a..=b).contains(n)).ok_or_else(|| AreaError::bad_request(format!("{what} goes from {a} to {b}."))) }

/// The values of `new` as the agent takes them, or what is wrong with them.
fn wire(new: &Value) -> AreaResult<Vec<(String, String)>> {
    let s = |k: &str| new[k].as_str().unwrap_or("").trim().to_string();
    if s("name").is_empty() { return Err(AreaError::bad_request("Give the program a name.")) }
    let mut out: Vec<(String, String)> = vec![("NAME".into(), s("name")), ("TYPE".into(), if new["custom"] == true { "1" } else { "0" }.into())];
    if new["custom"] == true {
        let mut steps = vec![];
        for e in new["steps"].as_array().into_iter().flatten() {
            let m = e["time"].as_str().and_then(minutes).ok_or_else(|| AreaError::bad_request("Write the time of a step as 19:30."))?;
            steps.push((m, between(&e["brightness"], BRIGHT, "The brightness")?, between(&e["white"], WHITE, "The color temperature")?));
        }
        steps.sort();
        if steps.len() < 2 { return Err(AreaError::bad_request("A custom program needs at least two steps.")) }
        if steps.windows(2).any(|w| w[0].0 == w[1].0) { return Err(AreaError::bad_request("Two steps have the same time.")) }
        out.push(("EVENTS".into(), format!("<events>{}</events>", steps.iter().map(|(m, b, w)| format!("<event><time>{}</time><color_correlated_temperature>{w}</color_correlated_temperature><brightness>{b}</brightness></event>", esc(&clock(*m)))).collect::<String>())));
    } else {
        let sun = new["follow_sun"] == true;
        let at = |k: &str| new[k].as_str().and_then(minutes).ok_or_else(|| AreaError::bad_request("Write sunrise and sunset as 7:00 and 19:30."));
        let (up, down) = (at("sunrise")?, at("sunset")?);
        if !sun && !(APART..=1440 - APART).contains(&(down - up)) { return Err(AreaError::bad_request("Sunset has to be 3 to 21 hours after sunrise.")) }
        out.extend([("VIRTUAL_SUNRISE_TIME".into(), clock(up)), ("VIRTUAL_SUNSET_TIME".into(), clock(down)), ("USE_VIRTUAL_TIMES".into(), (!sun).to_string())]);
        for p in PARTS { out.push((format!("BRIGHTNESS_{}", p.to_uppercase()), between(&new["brightness"][p], BRIGHT, "The brightness")?.to_string())) }
        for p in PARTS { out.push((format!("COLOR_CORRELATED_TEMPERATURE_{}", p.to_uppercase()), between(&new["white"][p], WHITE, "The color temperature")?.to_string())) }
        for k in ["latitude", "longitude", "address"] { out.push((k.to_uppercase(), s(k))) }
    }
    for k in ["led_on", "led_off"] {
        let c = s(k);
        if c.len() != 7 || !c.starts_with('#') || !c[1..].bytes().all(|b| b.is_ascii_hexdigit()) { return Err(AreaError::bad_request("A button color is written as #00FF00.")) }
        out.push((if k == "led_on" { "ACTIVE_LED_COLOR" } else { "INACTIVE_LED_COLOR" }.into(), c.to_uppercase()));
    }
    out.push(("DEVICE_IDS".into(), new["devices"].as_array().into_iter().flatten().filter_map(Value::as_i64).map(|d| d.to_string()).collect::<Vec<_>>().join(",")));
    Ok(out)
}
const KEYS: &[&str] = &["name", "steps", "follow_sun", "sunrise", "sunset", "brightness", "white", "led_on", "led_off", "devices", "latitude", "longitude", "address"];
/// What of the wish did not arrive. With the sun the agent sets the two times itself.
fn missed(want: &Value, got: &Value) -> Option<&'static str> {
    // The name of the place is only for people: the agent may write its own.
    KEYS.iter().copied().filter(|k| *k != "address").find(|k| !(want[*k].is_null() || got[*k].is_null() || got["follow_sun"] == true && ["sunrise", "sunset"].contains(k)) && {
        let plain = |v: &Value| match *k { "led_on" | "led_off" => json!(v.as_str().unwrap_or("").to_uppercase()), "sunrise" | "sunset" => json!(v.as_str().and_then(minutes)), "latitude" | "longitude" => json!(v.as_str().and_then(|t| t.trim().parse::<f64>().ok()).map(|n| (n * 1000.0).round())), "devices" => { let mut d: Vec<i64> = v.as_array().into_iter().flatten().filter_map(Value::as_i64).collect(); d.sort(); json!(d) }
            "steps" => { let mut s: Vec<_> = v.as_array().into_iter().flatten().map(|e| (e["time"].as_str().and_then(minutes), e["brightness"].as_i64(), e["white"].as_i64())).collect(); s.sort(); json!(s) } _ => v.clone() };
        plain(&want[*k]) != plain(&got[*k])
    })
}
/// `daylight_save`: a new program (no id) or a changed one; what is not given stays.
pub async fn save(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find(ctx, "agent_daylight", "Daylight").await?;
    let id = args.opt_i64("id")?;
    let old = match id { Some(id) => Some(one(ctx, agent, id).await?), None => None };
    let mut new = match &old { Some(o) => o.clone(), None => start(ctx, agent, args.bool_or("custom", false)?).await? };
    for k in KEYS {
        let Some(v) = args.get(k) else { continue };
        if ["brightness", "white"].contains(k) { for p in PARTS { if !v[p].is_null() { new[*k][p] = v[p].clone() } } } else { new[*k] = v.clone() }
    }
    // The controller itself takes it, and then the agent is silent for good.
    let mut note = String::new();
    if new["custom"] != true && new["follow_sun"] == true && !placed(ctx).await {
        if id.is_some() || args.get("follow_sun").is_some() { return Err(AreaError::bad_request(format!("The project does not say where the house is, so no program can follow the sun yet. {PLACE_FIRST} first."))) }
        new["follow_sun"] = json!(false);
        note = format!("It goes by specific times: the project does not say where the house is. {PLACE_FIRST}, then it can follow the sun.");
    }
    for (k, most) in [("latitude", 90.0), ("longitude", 180.0)] { if args.get(k).and_then(Value::as_str).is_some_and(|v| !v.trim().is_empty() && !v.trim().parse::<f64>().is_ok_and(|n| n.abs() <= most)) { return Err(AreaError::bad_request(format!("The {k} is a number from -{most} to {most}."))) } }
    // A light of the project that the agent can move.
    if let Some(d) = args.get("devices") { for d in d.as_array().into_iter().flatten().filter_map(Value::as_i64) { if !ctx.items().await?.by_id(d).is_some_and(|n| n.item_type == item_type::PROXY) { return Err(AreaError::not_found(format!("There is no light {d}."))) } } }
    let mut w = wire(&new)?;
    if let Some(id) = id { w.insert(0, ("PROGRAM_ID".into(), id.to_string())) }
    let params: Vec<(&str, &str)> = w.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let said = ask(ctx, agent, if id.is_some() { "EDIT_DAYLIGHT_PROGRAM" } else { "ADD_DAYLIGHT_PROGRAM" }, &params).await?;
    let id = id.or_else(|| said.iter("id").next().and_then(|i| i.text_content().trim().parse().ok())).ok_or_else(|| AreaError::not_confirmed("The agent did not say which number the program got."))?;
    changed(ctx);
    let got = one(ctx, agent, id).await?;
    if let Some(k) = missed(&new, &got) {
        return Err(AreaError::conflict(if k == "devices" { "The agent did not take every light: it only moves lights with a white that can be changed.".to_string() } else { format!("The agent kept another value for {}.", k.replace('_', " ")) }))
    }
    let mut v = got;
    if !note.is_empty() { v["note"] = json!(note) }
    v["undo"] = match old {
        None => json!([{ "op": "daylight_remove", "args": { "id": id } }]),
        Some(o) => { let mut a = json!({ "id": id }); for k in KEYS { if args.get(k).is_some() && !o[*k].is_null() { a[*k] = o[*k].clone() } } json!([{ "op": "daylight_save", "args": a }]) }
    };
    Ok(v)
}
async fn one(ctx: &Ctx, agent: i64, id: i64) -> AreaResult { programs(ctx, agent).await?.into_iter().find(|p| p["id"] == id).ok_or_else(|| AreaError::not_found(format!("There is no Daylight program {id}."))) }
pub async fn remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find(ctx, "agent_daylight", "Daylight").await?;
    let id = args.i64("id")?;
    let old = one(ctx, agent, id).await?;
    let mut make = json!({ "custom": old["custom"] });
    for k in KEYS { if !old[*k].is_null() { make[*k] = old[*k].clone() } }
    let name = old["name"].as_str().unwrap_or("").to_string();
    // Lines about a program carry its number and no owner: nobody has seen what the controller does with them.
    let lines = crate::uses::uses(ctx, &Args::new(json!({ "agent": agent, "id": id, "name": name }))).await.ok().and_then(|u| u["lines"].as_array().map(Vec::len));
    let mut lost = match lines { Some(0) => vec![], Some(n) => vec![format!("{n} script lines are about {name}. Look at them: whether they still work is not known.")], None => vec![format!("Whether a script is about {name} could not be read.")] };
    if old["active"] == true { lost.push(format!("{name} was running. Start it again.")) }
    let kept = crate::back::keep(ctx, "daylight", agent, id, &name, make, lost).await;
    ask(ctx, agent, "DELETE_DAYLIGHT_PROGRAM", &[("PROGRAM_ID", &id.to_string())]).await?;
    changed(ctx);
    if one(ctx, agent, id).await.is_ok() { return Err(AreaError::conflict("The program is still there.")) }
    Ok(kept.answer(ctx, json!({ "id": id, "name": old["name"], "removed": true })).await)
}
/// Every program: number and name.
pub(crate) async fn names(ctx: &Ctx) -> AreaResult<Vec<(i64, String)>> {
    let agent = find(ctx, "agent_daylight", "Daylight").await?;
    Ok(programs(ctx, agent).await?.iter().filter_map(|p| Some((p["id"].as_i64()?, p["name"].as_str()?.to_string()))).collect())
}
/// `daylight_run`: start or stop a program, or show its whole day in about a minute.
pub async fn run(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find(ctx, "agent_daylight", "Daylight").await?;
    let (id, action) = (args.i64("id")?, args.str("action")?);
    one(ctx, agent, id).await?;
    let n = id.to_string();
    match action {
        "start" => ask(ctx, agent, "ACTIVATE_DAYLIGHT_PROGRAM", &[("PROGRAM_ID", &n)]).await?,
        "stop" => ask(ctx, agent, "DEACTIVATE_DAYLIGHT_PROGRAM", &[("PROGRAM_ID", &n)]).await?,
        "review" => ask(ctx, agent, "START_PROGRAM_REVIEW", &[("PROGRAM_ID", &n)]).await?,
        "review_stop" => ask(ctx, agent, "STOP_PROGRAM_REVIEW", &[]).await?,
        _ => return Err(AreaError::bad_request("action is start, stop, review or review_stop.")),
    };
    changed(ctx);
    let got = one(ctx, agent, id).await?;
    if action == "start" && got["active"] != true || action == "stop" && got["active"] == true { return Err(AreaError::conflict(format!("The program did not {action}."))) }
    Ok(got)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn made() -> Value { json!({ "name": "Living", "custom": false, "follow_sun": false, "sunrise": "7:00", "sunset": "19:00", "brightness": { "morning": 40, "midday": 100, "evening": 30 }, "white": { "morning": 2700, "midday": 5000, "evening": 2400 }, "latitude": "", "longitude": "", "address": "", "led_on": "#00ff00", "led_off": "#FF0000", "devices": [31, 44] }) }
    #[test]
    fn a_program_goes_out_as_the_agents_own_page_sends_it() {
        let w = wire(&made()).unwrap();
        let at = |k: &str| w.iter().find(|x| x.0 == k).map(|x| x.1.as_str()).unwrap_or("-");
        assert_eq!([at("NAME"), at("TYPE"), at("VIRTUAL_SUNRISE_TIME"), at("USE_VIRTUAL_TIMES"), at("BRIGHTNESS_MIDDAY"), at("COLOR_CORRELATED_TEMPERATURE_EVENING"), at("ACTIVE_LED_COLOR"), at("DEVICE_IDS")], ["Living", "0", "07:00", "true", "100", "2400", "#00FF00", "31,44"]);
        let mut c = made();
        c["custom"] = json!(true);
        c["steps"] = json!([{ "time": "19:00", "brightness": 40, "white": 3000 }, { "time": "7:00", "brightness": 80, "white": 2700 }]);
        let w = wire(&c).unwrap();
        assert!(w.iter().find(|x| x.0 == "EVENTS").unwrap().1.starts_with("<events><event><time>07:00</time><color_correlated_temperature>2700</color_correlated_temperature><brightness>80</brightness></event>"), "in order of the day");
    }
    #[test]
    fn what_the_agent_would_swallow_is_refused_here() {
        for (k, v) in [("name", json!(" ")), ("brightness", json!({ "morning": 400, "midday": 1, "evening": 1 })), ("white", json!({ "morning": 200, "midday": 2000, "evening": 2000 })), ("sunset", json!("8:00")), ("sunset", json!("late")), ("led_on", json!("green"))] {
            let mut p = made();
            p[k] = v;
            assert!(wire(&p).is_err(), "{k}");
        }
        let mut p = made();
        (p["custom"], p["steps"]) = (json!(true), json!([{ "time": "7:00", "brightness": 40, "white": 3000 }]));
        assert!(wire(&p).is_err());
    }
    #[test]
    fn a_program_that_kept_the_place_of_another_town_is_seen() {
        let home = ("28.19".to_string(), "-82.59".to_string());
        let at = |a: &str, b: &str| elsewhere(&json!({ "latitude": a, "longitude": b }), &home);
        assert_eq!((at("", ""), at("28.2", "-82.6"), at("0", "0")), (None, None, None), "none of its own, the same town, never set");
        assert_eq!(at("40.71", "-74.01").map(|km| km > 1500 && km < 1800), Some(true));
        let (mut want, mut got) = (made(), made());
        (want["latitude"], got["latitude"]) = (json!("28.1900"), json!("28.19"));
        assert_eq!(missed(&want, &got), None);
        got["latitude"] = json!("40.71");
        assert_eq!(missed(&want, &got), Some("latitude"));
    }
    #[test]
    fn a_house_without_a_position_is_seen() {
        assert!(!is_number("") && !is_number(" ") && is_number("0") && is_number(" -100.5 "));
    }
    #[test]
    fn the_first_program_has_number_0() {
        let r = Element::parse("<response><status>0</status><programs><program><id>0</id><name>First Day</name><type>0</type></program><program><id>1</id><name>Second</name><type>1</type><events/></program><program/></programs></response>").unwrap();
        assert_eq!(read(&r).iter().map(|p| (p["id"].as_i64(), p["name"].as_str())).collect::<Vec<_>>(), [(Some(0), Some("First Day")), (Some(1), Some("Second"))]);
        assert!(read(&Element::parse("<response><status>0</status><programs/></response>").unwrap()).is_empty());
    }
    #[test]
    fn its_answer_is_read() {
        let e = Element::parse("<program><id>1</id><name>Living</name><type>0</type><devices>31,44</devices><active_led_color>#00FF00</active_led_color><inactive_led_color>#FF0000</inactive_led_color><virtual_sunrise_time>07:00</virtual_sunrise_time><virtual_sunset_time>19:00</virtual_sunset_time><use_virtual_times>true</use_virtual_times><brightness_morning>40</brightness_morning><brightness_midday>100</brightness_midday><brightness_evening>30</brightness_evening><color_correlated_temperature_morning>2700</color_correlated_temperature_morning><color_correlated_temperature_midday>5000</color_correlated_temperature_midday><color_correlated_temperature_evening>2400</color_correlated_temperature_evening><active>true</active></program>").unwrap();
        let p = program(&e);
        assert_eq!(missed(&made(), &p), None, "{p}");
        assert_eq!((p["active"].clone(), p["custom"].clone()), (json!(true), json!(false)));
        let mut other = made();
        other["devices"] = json!([31]);
        assert_eq!(missed(&other, &p), Some("devices"));
    }
}
