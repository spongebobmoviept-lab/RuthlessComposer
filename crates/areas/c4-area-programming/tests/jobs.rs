//! Everyday jobs on real drivers, on a controller where anything may be done. Without
//! `C4_SCRIPT_LIVE=sealed` it passes without doing anything. It makes its own room and variables,
//! prints no name of the project, and removes what it made.
use c4_area_programming::dispatch;
use c4_ctx::c4_core::decode;
use c4_ctx::{Ctx, Value, json};
use std::time::Duration;

const V: i64 = 100_001;
async fn op(ctx: &Ctx, op: &str, a: Value) -> Result<Value, String> { Box::pin(dispatch(op, a, ctx)).await.map_err(|e| e.message) }
async fn var(ctx: &Ctx, name: &str, ty: i64) -> i64 {
    use c4_ctx::c4_core::Param;
    ctx.call("AddVariable", &[Param::string("name", name), Param::string("value", "0"), Param::number("type", ty), Param::number("readonly", 0), Param::number("hidden", 0)]).await.unwrap().ret_id().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn everyday_jobs_on_real_drivers() {
    if std::env::var("C4_SCRIPT_LIVE").as_deref() != Ok("sealed") { return }
    let ctx = Ctx::from_env();
    let d = ctx.director().await.unwrap();
    let floor = ctx.items().await.unwrap().of_type(4).first().map(|i| i.id).unwrap();
    let room = d.add_room(floor, "SJ Room", None).await.unwrap().1.unwrap();
    let mut r = Box::pin(jobs(&ctx, room)).await;
    if r.is_ok() { r = Box::pin(macros(&ctx)).await }
    if r.is_ok() { r = Box::pin(clock(&ctx)).await }
    d.remove_item(room).await.unwrap();
    let left: Vec<i64> = d.get_variables(false).await.map(|r| decode::variables(&r.root)).unwrap().into_iter().filter(|v| v.device_id == V && v.name.starts_with("SJ ")).map(|v| v.variable_id).collect();
    for v in left {
        let _ = op(&ctx, "clear_event", json!({ "device": V, "event": v })).await;
        d.remove_variable(v).await.unwrap();
    }
    ctx.invalidate_items();
    let gone = ctx.items_fresh().await.unwrap().by_id(room).is_none();
    println!("cleaned up: {gone}");
    if let Err(e) = r { panic!("{e}") }
    assert!(gone);
}

async fn jobs(ctx: &Ctx, room: i64) -> Result<(), String> {
    let d = ctx.director().await.unwrap();
    let mut dev = vec![];
    for (name, file) in [("SJ Light", "wireless_dimmable_light.c4i"), ("SJ Keypad", "configurable_keypad.c4i"), ("SJ Motion", "contactsingle_motionsensor_c4.c4i"), ("SJ Lock", "relaysingle_doorlock_c4.c4i"), ("SJ Garage", "relaysingle_garagedoor_c4.c4i"), ("SJ Heat", "control4_thermostat.c4i"), ("SJ Heat 2", "thermostatV2.c4i"), ("SJ Fan", "fan.c4i"), ("SJ Blind", "blindV2.c4i"), ("SJ Alarm", "security.c4i"), ("SJ Real Lock", "lock.c4i")] {
        match d.add_device(room, name, file).await { Ok((_, Some(id))) => dev.push((name, id)), Ok((r, None)) => println!("{name}: not added ({})", r.raw.chars().take(120).collect::<String>()), Err(e) => println!("{name}: {e}") }
    }
    // Buttons on the keypad, the way Composer's keypad designer adds them.
    if let Some((_, kp)) = dev.iter().find(|x| x.0 == "SJ Keypad") {
        for (i, name) in ["Top", "Away"].iter().enumerate() {
            let p = |n: &str, v: &str| c4_ctx::c4_core::cmd_param(n, v, "STRING");
            let ps = [p("BUTTON_ID", &i.to_string()), p("NAME", name), p("ON_COLOR", "0000ff"), p("OFF_COLOR", "000000"), p("BUTTON_BEHAVIOR", "0"), p("LED_BEHAVIOR", "10"), p("SLOTS", "2")].concat();
            for id in [*kp, kp + 1] { let _ = d.send_to_device(id, "NEW_KEYPAD_BUTTON", &ps).await; }
        }
    }
    let (go, n) = (var(ctx, "SJ Go", 4).await, var(ctx, "SJ Count", 2).await);
    ctx.invalidate_items();
    ctx.invalidate("programming");
    // Every event listed, and every action, written with its first values, read back, still the same action.
    let at = |more: Value| { let mut a = json!({ "device": V, "event": go }); for (k, v) in more.as_object().unwrap() { a[k] = v.clone() } a };
    let (mut wrote, mut bad) = (0, vec![]);
    let mut off = std::collections::BTreeMap::<String, i32>::new();
    for (name, id) in dev.iter().copied().chain([("SJ Room", room)]) {
        let ev = op(ctx, "events", json!({ "id": id })).await?;
        let acts = op(ctx, "actions", json!({ "id": id })).await?;
        let acts = acts["actions"].as_array().cloned().unwrap_or_default();
        println!("{name}: {} events, {} actions", ev["events"].as_array().map_or(0, Vec::len), acts.len());
        for a in acts {
            if let Some(w) = a["disabled"].as_str() { *off.entry(w.to_string()).or_insert(0) += 1; continue }
            let mut v = json!({});
            for f in a["fields"].as_array().into_iter().flatten() { let x = if !f["default"].is_null() { f["default"].clone() } else if let Some(o) = f["options"].as_array().and_then(|o| o.first()) { o["value"].clone() } else { match f["type"].as_str() { Some("int" | "float") => json!(f["min"].as_f64().unwrap_or(1.0) as i64), Some("time") => json!("18:00"), _ => json!("x") } }; v[f["name"].as_str().unwrap()] = x }
            let act = json!({ "device": a["device"], "key": a["key"], "values": v });
            match op(ctx, "add_step", at(json!({ "action": act }))).await {
                Ok(r) => { wrote += 1; let s = r["steps"].as_array().unwrap().last().unwrap().clone(); if s["action"]["key"] != a["key"] { bad.push(format!("{name} {} came back as {}", a["key"], s["action"]["key"])) } }
                Err(e) => bad.push(format!("{name} {}: {e}", a["key"])),
            }
        }
    }
    println!("{wrote} real actions written and read back; {} not:", bad.len());
    for b in bad.iter().take(12) { println!("  {b}") }
    for (w, n) in &off { println!("  {n} not offered: {w}") }
    let before = op(ctx, "script", at(json!({}))).await?;
    let fresh = Ctx::from_env();
    let after = op(&fresh, "script", at(json!({}))).await?;
    if before["mark"] != after["mark"] { return Err("different after a reconnect".into()) }
    println!("{} lines the same after a reconnect", after["step_count"]);

    // Every event of the devices takes a script, and keeps it.
    let mut events = 0;
    let add = json!({ "device": V, "variable": n, "key": "var.math", "values": { "op": "+", "value": 1 } });
    let acts = op(ctx, "actions", json!({ "id": V, "variable": n })).await?;
    let plus = acts["actions"].as_array().unwrap().iter().find(|a| a["key"] == "var.set").map(|_| json!({ "device": V, "variable": n, "key": "var.set", "values": { "value": 5 } })).unwrap_or(add);
    let mut first = None;
    for (_, id) in &dev {
        let ev = op(ctx, "events", json!({ "id": id })).await?;
        for e in ev["events"].as_array().into_iter().flatten().filter(|e| e["disabled"].is_null()).take(6) {
            let w = json!({ "device": e["device"], "event": e["id"], "action": plus });
            let r = op(ctx, "add_step", w).await?;
            if r["step_count"] != 1 { return Err(format!("event {}: {} lines", e["raw"], r["step_count"])) }
            first.get_or_insert((e["device"].clone(), e["id"].clone()));
            events += 1;
        }
    }
    println!("{events} events of real devices took a script");
    if let Some((dv, ev)) = first {
        d.modify_variable(n, Some("0"), None).await.unwrap();
        op(ctx, "execute", json!({ "device": dv, "event": ev })).await?;
        tokio::time::sleep(Duration::from_millis(400)).await;
        let v = decode::variables(&d.get_variables(false).await.unwrap().root).into_iter().find(|v| v.device_id == V && v.variable_id == n).unwrap().value;
        println!("a device event run: count is {v}");
        if v.trim() != "5" { return Err("the script of the device event did not run".into()) }
    }
    // Real behaviour: a line presses a keypad button, and the script of that button runs. A line
    // moves the garage door, and the next line sees it.
    let read = async |v: i64| decode::variables(&d.get_variables(false).await.unwrap().root).into_iter().find(|x| x.device_id == V && x.variable_id == v).unwrap().value.trim().to_string();
    let to = |x: i64| json!({ "device": V, "variable": n, "key": "var.set", "values": { "value": x } });
    if let Some((_, kp)) = dev.iter().find(|x| x.0 == "SJ Keypad") {
        let ev = op(ctx, "events", json!({ "id": kp })).await?;
        let ev = ev["events"].as_array().unwrap();
        println!("keypad events: {:?}", ev.iter().take(4).map(|e| format!("{} {}", e["id"], e["text"].as_str().unwrap().rsplit("->").next().unwrap())).collect::<Vec<_>>());
        let acts = op(ctx, "actions", json!({ "id": kp })).await?;
        if let (Some(e), Some(a)) = (ev.iter().find(|e| e["id"] == 5001), acts["actions"].as_array().unwrap().iter().find(|a| a["key"] == "px:KEYPAD_BUTTON_ACTION")) {
            op(ctx, "clear_event", json!({ "device": e["device"], "event": e["id"] })).await?;
            op(ctx, "add_step", json!({ "device": e["device"], "event": e["id"], "action": to(41) })).await?;
            op(ctx, "clear_event", at(json!({}))).await?;
            let r = op(ctx, "add_step", at(json!({ "action": { "device": a["device"], "key": a["key"], "values": { "BUTTON_ID": "0" } } }))).await?;
            op(ctx, "execute", at(json!({}))).await?;
            tokio::time::sleep(Duration::from_millis(500)).await;
            println!("\"{}\" ran the button's script: {}", r["text"].as_str().unwrap(), read(n).await == "41");
        }
    }
    if let Some((_, g)) = dev.iter().find(|x| x.0 == "SJ Garage") {
        for (go_to, sees) in [("OPEN", "IS_OPEN"), ("CLOSE", "IS_CLOSED"), ("OPEN", "IS_CLOSED")] {
            op(ctx, "clear_event", at(json!({}))).await?;
            d.modify_variable(n, Some("0"), None).await.unwrap();
            op(ctx, "add_step", at(json!({ "action": { "device": g, "key": format!("px:{go_to}") } }))).await?;
            op(ctx, "add_step", at(json!({ "action": { "device": 0, "key": "flow.delay", "values": { "amount": 400, "unit": "milliseconds" } } }))).await?;
            let r = op(ctx, "add_step", at(json!({ "action": { "device": g, "key": format!("pxc:{sees}") } }))).await?;
            op(ctx, "add_step", at(json!({ "parent": r["added"], "action": to(7) }))).await?;
            op(ctx, "execute", at(json!({}))).await?;
            tokio::time::sleep(Duration::from_millis(1100)).await;
            println!("garage {go_to}, then {sees}: {}", read(n).await == "7");
        }
    }
    // A light: the script turns it on, the light says so.
    if let Some((_, id)) = dev.iter().find(|x| x.0 == "SJ Light") {
        op(ctx, "clear_event", at(json!({}))).await?;
        let s = op(ctx, "suggest", json!({ "text": "turn on sj light" })).await?;
        let a = s["lines"][0]["action"].clone();
        op(ctx, "add_step", at(json!({ "action": a }))).await?;
        d.modify_variable(go, Some("1"), None).await.unwrap();
        tokio::time::sleep(Duration::from_millis(900)).await;
        let l: Vec<String> = decode::variables(&d.get_variables(false).await.unwrap().root).into_iter().filter(|v| (v.device_id == *id || v.device_id == id + 1) && (v.name.contains("LEVEL") || v.name.contains("STATE"))).map(|v| format!("{} {}", v.name, v.value)).collect();
        println!("light after \"{}\": {l:?}", s["lines"][0]["text"]);
        // Deleting a device its script uses: the line says so.
        d.remove_item(*id).await.unwrap();
        ctx.invalidate_items(); ctx.invalidate("programming");
        let r = op(ctx, "script", at(json!({}))).await?;
        println!("after deleting the light: {} lines, warnings {:?}", r["step_count"], r["warnings"].as_array().unwrap().iter().map(|w| w["short"].clone()).collect::<Vec<_>>());
    }
    Ok(())
}

/// A macro with its own script, run by a line of another one.
async fn macros(ctx: &Ctx) -> Result<(), String> {
    let d = ctx.director().await.unwrap();
    let find = |i: &c4_ctx::Items| i.of_type(9).into_iter().find(|x| x.name == "Macros").map(|x| x.id);
    if find(&ctx.items_fresh().await.unwrap()).is_some() { println!("macros: the project has its own, left alone"); return Ok(()) }
    let xml = "<item><itemdata><config_data_file>control4_agent_macros.c4i</config_data_file><large_image>devices_lg\\c4.gif</large_image><small_image>devices_sm\\c4.gif</small_image></itemdata></item>";
    d.add_agent_item(1, "Macros", xml).await.unwrap();
    let Some(agent) = find(&ctx.items_fresh().await.unwrap()) else { println!("macros: this controller has no Macros agent file"); return Ok(()) };
    let r = Box::pin(async {
        d.send_to_device(agent, "ADD_MACRO", &c4_ctx::c4_core::cmd_param("name", "SJ Macro", "STRING")).await.map_err(|e| e.to_string())?;
        ctx.invalidate("programming");
        let (go, n) = (var(ctx, "SJ Start", 4).await, var(ctx, "SJ Ran", 2).await);
        ctx.invalidate("programming");
        let ev = op(ctx, "events", json!({ "id": agent })).await?;
        let id = ev["events"].as_array().and_then(|l| l.iter().find(|e| e["text"].as_str().is_some_and(|t| t.contains("SJ Macro")))).map(|e| e["id"].clone()).ok_or(format!("the macro is not listed: {ev}"))?;
        op(ctx, "add_step", json!({ "device": agent, "event": id, "action": { "device": V, "variable": n, "key": "var.set", "values": { "value": 9 } } })).await?;
        let r = op(ctx, "add_step", json!({ "device": V, "event": go, "action": { "device": agent, "key": "macro.run", "values": { "id": id } } })).await?;
        d.modify_variable(go, Some("1"), None).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let v = decode::variables(&d.get_variables(false).await.unwrap().root).into_iter().find(|v| v.device_id == V && v.variable_id == n).unwrap().value;
        println!("macro by \"{}\": {v}", r["text"].as_str().unwrap_or(""));
        if v.trim() == "9" { Ok(()) } else { Err("the macro did not run".into()) }
    }).await;
    d.remove_item(agent).await.unwrap();
    println!("Macros agent gone: {}", find(&ctx.items_fresh().await.unwrap()).is_none());
    r
}

/// Calendar and timer tests, each run by the controller.
async fn clock(ctx: &Ctx) -> Result<(), String> {
    let d = ctx.director().await.unwrap();
    let items = ctx.items().await.unwrap();
    let agent = |f: &str| items.all().into_iter().find(|n| n.driver_file.as_deref() == Some(f)).map(|n| n.id);
    let (go, n) = (var(ctx, "SJ Clock", 4).await, var(ctx, "SJ Said", 2).await);
    ctx.invalidate("programming");
    let test = async |action: Value| -> Result<bool, String> {
        let at = |more: Value| { let mut a = json!({ "device": V, "event": go }); for (k, v) in more.as_object().unwrap() { a[k] = v.clone() } a };
        op(ctx, "clear_event", at(json!({}))).await?;
        let r = op(ctx, "add_step", at(json!({ "action": action }))).await?;
        op(ctx, "add_step", at(json!({ "parent": r["added"], "action": { "device": V, "variable": n, "key": "var.set", "values": { "value": 1 } } }))).await?;
        d.modify_variable(n, Some("0"), None).await.unwrap();
        op(ctx, "execute", at(json!({}))).await?;
        tokio::time::sleep(Duration::from_millis(350)).await;
        Ok(decode::variables(&d.get_variables(false).await.unwrap().root).into_iter().find(|v| v.device_id == V && v.variable_id == n).unwrap().value.trim() == "1")
    };
    if let Some(s) = agent("control4_agent_scheduler.c4i") {
        let mut hits = vec![];
        for day in 1..=7 { if test(json!({ "device": s, "key": "sched.weekday", "values": { "op": "=", "days": day.to_string() } })).await? { hits.push(day) } }
        println!("today is weekday {hits:?} (1 is Sunday)");
        for (key, yes, no) in [
            ("sched.date", json!({ "op": ">", "date": "2026-01-01" }), json!({ "op": "<", "date": "2026-01-01" })), ("sched.year", json!({ "op": ">", "year": 2025 }), json!({ "op": "=", "year": 2001 })),
            ("sched.between", json!({ "from": "00:00", "to": "23:59" }), json!({ "from": "", "to": "" })), ("sched.compare", json!({ "op": ">=", "time": "00:00" }), json!({ "op": "<", "time": "00:00" })),
        ] {
            let a = test(json!({ "device": s, "key": key, "values": yes })).await?;
            let b = if key == "sched.between" { None } else { Some(test(json!({ "device": s, "key": key, "values": no })).await?) };
            println!("{key}: {a} / {b:?}");
        }
    }
    if let Some(t) = agent("control4_agent_timer.c4i") {
        let ps = |l: &[(&str, &str)]| l.iter().map(|(n, v)| c4_ctx::c4_core::cmd_param(n, v, "STRING")).collect::<String>();
        d.send_to_device(t, "AddTimer", &ps(&[("name", "SJ Timer"), ("timeval", "20000"), ("repeating", "0")])).await.unwrap();
        let r = d.send_to_device(t, "GetTimers", "").await.unwrap();
        let id = r.root.iter("timer").find(|e| e.attr("name") == Some("SJ Timer")).and_then(|e| e.attr("id")).unwrap().to_string();
        ctx.invalidate("programming");
        let mut out = vec![];
        for (cmd, wait) in [("StartTimer", 100), ("PauseTimer", 100), ("ResumeTimer", 100), ("", 22000)] {
            if !cmd.is_empty() { d.send_to_device(t, cmd, &ps(&[("id", &id)])).await.unwrap(); }
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let mut is = vec![];
            for state in ["RUNNING", "STOPPED", "PAUSED", "EXPIRED"] { if test(json!({ "device": t, "key": "timer.is", "values": { "timer": id, "state": state } })).await? { is.push(state) } }
            out.push(format!("after {}: {is:?}", if cmd.is_empty() { "the end" } else { cmd }));
        }
        println!("timer {}", out.join("; "));
        d.send_to_device(t, "DeleteTimer", &ps(&[("id", &id)])).await.unwrap();
    }
    Ok(())
}
