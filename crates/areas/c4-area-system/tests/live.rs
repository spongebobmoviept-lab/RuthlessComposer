//! Works the ops on a real controller, only on rooms and devices this test adds itself, and
//! takes them away again. Off unless asked for:
//!   C4_HOST=.. C4_CERT=.. C4_KEY=.. cargo test -p c4-area-system --test live -- --ignored --nocapture
use c4_area_system::dispatch;
use c4_ctx::c4_core::Element;
use c4_ctx::{json, Ctx, Value};
use std::collections::BTreeMap;

/// Rooms made besides the two.
static MINE: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());
/// Only what goes wrong is printed.
static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn edges() -> bool { std::env::var("C4_EDGES").is_ok_and(|v| v == "1") }
fn quiet() -> bool { QUIET.load(std::sync::atomic::Ordering::Relaxed) }
struct Run { ctx: Ctx, bad: Vec<String> }
impl Run {
    async fn op(&mut self, op: &str, args: Value) -> Value {
        let told = args.clone();
        match Box::pin(dispatch(op, args, &self.ctx)).await {
            Ok(v) => { if !quiet() { println!("ok    {op}") } if let Some(n) = v["note"].as_str() { println!("NOTE  {op} {told}: {n}") } v }
            // What was sent last is what matters when the controller goes down: nothing after it says anything.
            Err(e) if e.code == "director_unreachable" => panic!("the controller is gone, at {op} {told}: {}", e.message),
            Err(e) => { println!("FAIL  {op} {}: {} {}", if quiet() { told.to_string() } else { String::new() }, e.code, e.message); self.bad.push(format!("{op} {}: {}", short(&told), e.message)); Value::Null }
        }
    }
    /// Take a change back the way its answer says.
    async fn back(&mut self, v: &Value) {
        for c in v["undo"].as_array().into_iter().flatten() {
            let (op, args) = (c["op"].as_str().unwrap_or("").to_string(), c["args"].clone());
            match c["area"].as_str() { Some(area) if area != "system" => self.of(area, &op, args).await, _ => self.op(&op, args).await };
        }
    }
    /// An op of another area, in a task of its own: all of them on one stack is too much for a debug build.
    async fn of(&mut self, area: &str, op: &str, args: Value) -> Value {
        let (ctx, area, op, told) = (self.ctx.clone(), area.to_string(), op.to_string(), args.clone());
        let name = format!("{area}/{op}");
        let done = tokio::spawn(async move { match area.as_str() {
            "programming" => Box::pin(c4_area_programming::dispatch(&op, args, &ctx)).await,
            "connections" => Box::pin(c4_area_connections::dispatch(&op, args, &ctx)).await,
            "agents" => Box::pin(c4_area_agents::dispatch(&op, args, &ctx)).await,
            _ => Box::pin(c4_area_find::dispatch(&op, args, &ctx)).await,
        } }).await;
        match done.expect("the op ends") {
            Ok(v) => v,
            Err(e) => { println!("FAIL  {name}: {} {}", e.code, e.message); self.bad.push(format!("{name} {}: {}", short(&told), e.message)); Value::Null }
        }
    }
    /// Write another value to every setting and every button of a device, and put each one back.
    /// The op reads each value back before it says that it worked.
    async fn sweep(&mut self, kind: &str, id: i64, back: bool) {
        let item = self.op("item", json!({ "id": id })).await;
        let other = |kind: &str, now: &Value, s: &Value| match kind {
            "bool" => Some(json!(now != &json!(true))),
            "number" => { let n = now.as_i64().unwrap_or(0); Some(json!(if s["max"].as_f64().is_some_and(|m| n as f64 >= m) { n - 1 } else { n + 1 })) }
            "color" => Some(json!("#102030")),
            "choice" => s["choices"].as_array()?.iter().map(|c| &c["value"]).find(|v| *v != now).cloned(),
            "password" | "read" => None,
            _ => Some(json!("Test")),
        };
        let (mut n, mut before) = (0, self.bad.len());
        for s in item["setup"].as_array().into_iter().flatten() {
            let Some(mut v) = other(s["kind"].as_str().unwrap_or(""), &s["value"], s) else { continue };
            if s["key"] == "ipcamera.basic_auth_username" { v = json!("viewer:example") }
            if !quiet() { print!("  {kind}: {} {} -> {v}  ", s["key"], s["value"]) }
            let r = self.op("set_setup", json!({ "id": id, "key": s["key"], "value": v })).await;
            if back { self.back(&r).await }
            n += 1;
            if edges() { n += self.edges(id, "set_setup", "key", s).await }
        }
        for l in item["light"].as_array().into_iter().flatten() {
            let v = l["value"].as_i64().unwrap_or(0);
            let r = self.op("set_light", json!({ "id": id, "field": l["key"], "value": if v >= l["max"].as_i64().unwrap_or(100) { v - 1 } else { v + 1 } })).await;
            if back { self.back(&r).await }
            n += 1;
            if edges() { n += self.edges(id, "set_light", "field", l).await }
        }
        for b in item["buttons"].as_array().into_iter().flatten() {
            for (f, v) in [("name", json!("ZZ Button")), ("engraving", json!("Test")), ("on_color", json!("#00ff00")), ("off_color", json!("#102030")), ("led", b["led_choices"].as_array().and_then(|c| c.iter().map(|c| &c["value"]).find(|v| **v != b["led"])).cloned().unwrap_or_default()), ("press", b["press_choices"].as_array().and_then(|c| c.iter().map(|c| &c["value"]).find(|v| **v != b["press"])).cloned().unwrap_or_default())] {
                let tag = match f { "led" => "LED_BEHAVIOR".to_string(), "press" => "BUTTON_BEHAVIOR".to_string(), "engraving" => "NAME".to_string(), f => f.to_uppercase() };
                if b[f].is_null() || v.is_null() || !b["can"].as_array().is_some_and(|c| c.iter().any(|c| *c == tag)) { continue }
                if !quiet() { print!("  {kind}: {} button {} {f} {} -> {v}  ", b["of"], b["button"], b[f]) }
                let r = self.op("set_button", json!({ "id": id, "of": b["of"], "button": b["button"], "field": f, "value": v })).await;
                if back { self.back(&r).await }
                n += 1;
            }
        }
        before = self.bad.len() - before;
        if quiet() { return }
        println!("== {kind}: {n} settings and buttons, {before} failed; actions {}, lua {}", item["actions"].as_array().map_or(0, Vec::len), item["lua"]);
    }
    /// The lowest and the highest number and every choice of a setting, then what it was: what the
    /// screen offers must not take a controller down.
    async fn edges(&mut self, id: i64, op: &str, key: &str, s: &Value) -> usize {
        let mut all: Vec<Value> = [&s["min"], &s["max"]].into_iter().filter_map(|n| n.as_f64()).map(|n| json!(n as i64)).collect();
        all.extend(s["choices"].as_array().into_iter().flatten().map(|c| c["value"].clone()));
        if s["kind"] == "bool" || all.is_empty() { return 0 }
        all.push(s["value"].clone());
        for v in &all {
            // An empty or unknown value that stood there cannot be written back.
            if v == &json!("") { continue }
            self.op(op, json!({ "id": id, key: s["key"], "value": v })).await;
        }
        all.len()
    }
    fn check(&mut self, what: &str, ok: bool) { println!("{}  {what}", if ok { "ok   " } else { "FAIL " }); if !ok { self.bad.push(what.into()) } }
}
fn short(v: &Value) -> String { v.to_string().chars().take(110).collect() }
/// What every item stores, without what moves by itself.
async fn picture(ctx: &Ctx) -> BTreeMap<i64, String> {
    let all = ctx.director().await.unwrap().get_items(None).await.unwrap().check().unwrap();
    let mut out = BTreeMap::new();
    fn walk(e: &Element, parent: i64, out: &mut BTreeMap<i64, String>) {
        for c in &e.children {
            let id = if c.name == "item" { c.child_text("id").and_then(|t| t.trim().parse().ok()).unwrap_or(0) } else { parent };
            if c.name == "item" {
                // What is stored, without what goes on by itself (values, times, temperatures).
                let stored: String = c.child("state").map(|s| s.to_xml()).unwrap_or_default();
                out.insert(id, format!("{}|{parent}|{stored}", c.child_text("name").unwrap_or("")));
            }
            if c.name != "state" && c.name != "itemdata" && c.name != "state_values" { walk(c, id, out) }
        }
    }
    walk(&all.root, 0, &mut out);
    // The list shows what a room stored some time ago; asked for by number, a room says what it stores now.
    let rooms: Vec<i64> = ctx.items_fresh().await.unwrap().rooms().iter().map(|r| r.id).collect();
    let now = ctx.director().await.unwrap().get_multiple_items(&rooms, None).await.unwrap().check().unwrap();
    let mut live = BTreeMap::new();
    walk(&now.root, 0, &mut live);
    for id in rooms { if let (Some(o), Some(n)) = (out.get_mut(&id), live.get(&id)) { *o = format!("{}|{}", o.split("|<state").next().unwrap_or(""), n.splitn(3, '|').nth(2).unwrap_or("")) } }
    assert!(out.values().any(|v| v.contains("<state")), "what is stored is in it");
    out
}
/// Which items store something else than before, and the first place where. A house goes on living
/// meanwhile, so this is for reading, not for failing.
fn differs(before: &BTreeMap<i64, String>, after: &BTreeMap<i64, String>) -> Vec<String> {
    let around = |s: &str, at: usize| s.chars().skip(at.saturating_sub(50)).take(130).collect::<String>();
    before.iter().filter_map(|(k, v)| after.get(k).filter(|w| *w != v).map(|w| {
        let at = v.chars().zip(w.chars()).position(|(a, b)| a != b).unwrap_or(v.chars().count().min(w.chars().count()));
        format!("{k} {}: {} => {}", v.split('|').next().unwrap_or(""), around(v, at), around(w, at))
    })).collect()
}
fn row<'a>(v: &'a Value, list: &str, key: &str, want: &Value) -> &'a Value { v[list].as_array().and_then(|a| a.iter().find(|r| &r[key] == want)).unwrap_or(&Value::Null) }

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn everything_on_items_of_our_own() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let before = picture(&ctx).await;
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let tree = r.op("tree", json!({})).await;
    fn first(v: &Value, kind: &str) -> Option<i64> { if v["kind"] == kind { return v["id"].as_i64() } v["children"].as_array()?.iter().find_map(|c| first(c, kind)) }
    let floor = tree["tree"].as_array().unwrap().iter().find_map(|n| first(n, "floor")).unwrap();
    let a = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Test A" })).await["id"].as_i64().unwrap();
    let b = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Test B" })).await["id"].as_i64().unwrap();
    // Whatever happens in there, what we added goes: by the ids we were given, never by name.
    let run = Run { ctx: ctx.clone(), bad: vec![] };
    match tokio::spawn(async move { let mut run = run; Box::pin(work(&mut run, a, b)).await; run }).await { Ok(done) => r.bad.extend(done.bad), Err(e) => r.bad.push(format!("the work stopped: {e}")) }
    let mut mine = vec![a, b];
    mine.extend(MINE.lock().unwrap().iter());
    let gone = r.op("remove", json!({ "ids": mine, "keep_copy": false })).await;
    println!("removed {gone}");
    let after = picture(&ctx).await;
    let new: Vec<_> = after.keys().filter(|k| !before.contains_key(k)).collect();
    let lost: Vec<_> = before.keys().filter(|k| !after.contains_key(k)).collect();
    let moved = differs(&before, &after);
    println!("left behind: {new:?}; lost: {lost:?}; stored state differs: {moved:?}");
    r.check("nothing of ours is left", new.is_empty());
    r.check("nothing else was lost", lost.is_empty());
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}

/// Undo of a removal (round 2): a light with a setting of its own and a line about it in the script of
/// another light is removed and put back by what the answer of `remove` says. It comes back under a new
/// number with its name, its setting and that line; then its own way back takes it away again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn what_was_removed_comes_back() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let tree = r.op("tree", json!({})).await;
    fn first(v: &Value, kind: &str) -> Option<i64> { if v["kind"] == kind { return v["id"].as_i64() } v["children"].as_array()?.iter().find_map(|c| first(c, kind)) }
    let floor = tree["tree"].as_array().unwrap().iter().find_map(|n| first(n, "floor")).unwrap();
    let room = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Undo" })).await["id"].as_i64().unwrap();
    let a = r.op("add_device", json!({ "parent": room, "driver": "adaptive_phase_dimmer.c4i", "name": "ZZ Undo A" })).await["id"].as_i64().unwrap_or(0);
    let b = r.op("add_device", json!({ "parent": room, "driver": "adaptive_phase_dimmer.c4i", "name": "ZZ Undo B" })).await["id"].as_i64().unwrap_or(0);
    r.op("set_light", json!({ "id": a, "field": "CLICK_RATE_UP", "value": 2000 })).await;
    r.of("programming", "add_step", json!({ "device": b, "event": 5000, "action": { "device": a, "key": "cmd:OFF", "values": {} } })).await;
    let before = r.of("programming", "export", json!({ "device": b, "event": 5000 })).await["text"].clone();
    r.check("the other light has a line about it", before.as_str().is_some_and(|t| t.contains("ZZ Undo A")));

    let gone = r.op("remove", json!({ "id": a, "keep_copy": false })).await;
    r.check("the removal says how it is taken back", gone["undo"][0]["op"] == "put_back");
    let back = r.op("put_back", gone["undo"][0]["args"].clone()).await;
    let new = back["id"].as_i64().unwrap_or(0);
    r.check("it is back under a new number", new > 0 && new != a);
    r.check("nothing was left out", back["notes"].as_array().is_some_and(|n| n.is_empty()));
    let item = r.op("item", json!({ "id": new })).await;
    r.check("it has its name", item["name"] == "ZZ Undo A");
    r.check("it has its setting", row(&item, "light", "key", &json!("CLICK_RATE_UP"))["value"] == 2000);
    let after = r.of("programming", "export", json!({ "device": b, "event": 5000 })).await["text"].clone();
    r.check("the line in the script of the other light is back", before == after);
    // What was put back once is not made a second time.
    let twice = Box::pin(dispatch("put_back", gone["undo"][0]["args"].clone(), &ctx)).await;
    r.check("a removal is taken back once", twice.is_err());

    // Its own way back (Redo) removes the new one.
    r.check("putting back says how it is undone", back["undo"][0]["op"] == "remove");
    r.back(&back).await;
    let tree = r.op("tree", json!({})).await;
    fn has(v: &Value, id: i64) -> bool { v["id"] == id || v["children"].as_array().is_some_and(|c| c.iter().any(|c| has(c, id))) }
    r.check("it is gone again", !tree["tree"].as_array().unwrap().iter().any(|n| has(n, new)));
    r.op("remove", json!({ "id": room, "keep_copy": false })).await;
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}

/// Adding a light or a thermostat is not undone by removing it: the controller puts a hidden entry
/// for it into that menu of every room, and leaves the entry there when the device goes (seen on
/// 3.4.2; every removed light leaves one). So these tests are not for a controller that has to stay
/// as it is. `rooms_and_a_keypad_of_our_own` is.
fn only_on_a_throwaway() {
    assert!(std::env::var("C4_THROWAWAY").is_ok(), "This leaves entries in the menus of every room. Set C4_THROWAWAY=1 only for a controller where that does not matter.");
}

/// Only rooms and a keypad, which get into no other room's menus. Everything that is stored is
/// compared before and after.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn rooms_and_a_keypad_of_our_own() {
    let ctx = Ctx::from_env();
    let before = picture(&ctx).await;
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let mut run = Run { ctx: ctx.clone(), bad: vec![] };
    let done = tokio::spawn(async move { Box::pin(rooms(&mut run, floor)).await; run }).await;
    match done { Ok(d) => r.bad.extend(d.bad), Err(e) => r.bad.push(format!("the work stopped: {e}")) }
    let now = ctx.items_fresh().await.unwrap();
    // Everything new that carries a name of this test goes, whatever happened above.
    let mine: Vec<i64> = now.all().iter().filter(|n| n.item_type == 8 && n.parent == floor && n.name.starts_with("ZZ Test R") && !before.contains_key(&n.id)).map(|n| n.id).collect();
    if !mine.is_empty() { r.op("remove", json!({ "ids": mine, "keep_copy": false })).await; }
    let after = picture(&ctx).await;
    let new: Vec<_> = after.keys().filter(|k| !before.contains_key(k)).collect();
    let lost: Vec<_> = before.keys().filter(|k| !after.contains_key(k)).collect();
    println!("left behind: {new:?}; lost: {lost:?}; stored state differs: {:#?}", differs(&before, &after));
    r.check("nothing of ours is left", new.is_empty());
    r.check("nothing else was lost", lost.is_empty());
    let kinds = ctx.items().await.unwrap();
    let others: Vec<_> = before.iter().filter(|(k, v)| kinds.by_id(**k).is_some_and(|n| n.item_type == 8) && after.get(k) != Some(v)).map(|(k, _)| *k).collect();
    r.check(&format!("no other room stores anything else {others:?}"), others.is_empty());
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}
/// Rooms as a person sees them: name, settings, and the order they stand in. What the controller puts
/// into the menus of a new room by itself, whenever it gets to it, is left out.
async fn look(ctx: &Ctx, ids: &[i64]) -> Vec<Value> {
    let items = ctx.items_fresh().await.unwrap();
    let mut out: Vec<Value> = items.all().iter().filter(|n| ids.contains(&n.id)).map(|n| json!([n.id, n.parent, n.name])).collect();
    for id in ids { out.push(dispatch("item", json!({ "id": id }), ctx).await.map_or(Value::Null, |v| v["room"].clone())); }
    out
}
async fn rooms(r: &mut Run, floor: i64) {
    let one = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Test R1" })).await;
    let two = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Test R2" })).await;
    let (Some(a), Some(b)) = (one["id"].as_i64(), two["id"].as_i64()) else { return };
    let k = r.op("add_device", json!({ "parent": a, "driver": "configurable_keypad.c4i", "name": "ZZ Keypad", "install": false })).await["id"].as_i64().unwrap_or(0);
    // Every change and its way back.
    for (op, args) in [
        ("rename", json!({ "id": a, "name": "ZZ Test R3" })),
        ("move", json!({ "id": b, "parent": floor, "before": a })),
        ("set_room", json!({ "id": a, "field": "default_audio_volume", "value": 35 })),
        ("set_many", json!({ "ids": [a, b], "what": "room", "key": "announcements_disabled", "value": true })),
    ] {
        let was = look(&r.ctx, &[a, b]).await;
        let v = r.op(op, args.clone()).await;
        if v.is_null() { continue }
        r.check(&format!("{op} changed something"), look(&r.ctx, &[a, b]).await != was);
        r.back(&v).await;
        let now = look(&r.ctx, &[a, b]).await;
        r.check(&format!("{op} was taken back: {was:?} => {now:?}"), now == was);
    }
    // The controller lists nothing in the menus of a new room until a light is added, and that would
    // go into every other room too: changing the menus is for a throwaway. Reading them is not.
    let light = r.ctx.items().await.unwrap().all().iter().find(|n| n.driver_file.as_deref().is_some_and(|f| f.starts_with("light_v2"))).map(|n| n.id);
    if let Some(light) = light {
        let s = r.op("shown_in", json!({ "id": light })).await;
        println!("  a light of the house stands in the menus of {} rooms, shown in {}", s["rooms"].as_array().map_or(0, Vec::len), s["rooms"].as_array().into_iter().flatten().filter(|x| x["hidden"] == false).count());
        r.check("a light stands in some room's menu", s["rooms"].as_array().is_some_and(|l| !l.is_empty()));
    }
    // A keypad, and the room copied with it.
    r.op("set_room", json!({ "id": a, "field": "default_audio_volume", "value": 35 })).await;
    for args in [json!({ "id": k, "name": "Movie", "slots": 2 }), json!({ "id": k, "name": "Off" }), json!({ "id": k, "kind": "up_down" })] { r.op("add_button", args).await; }
    r.op("set_button", json!({ "id": k, "button": 0, "field": "engraving", "value": "Movie time" })).await;
    r.op("set_button", json!({ "id": k, "button": 2, "field": "on_color", "value": "#00ff00" })).await;
    r.op("set_setup", json!({ "id": k, "key": "keypad.UP_DOWN_BEHAVIOR", "value": "1" })).await;
    let c = r.op("copy", json!({ "id": a, "parent": floor, "name": "ZZ Test R4" })).await;
    let (old, new) = (r.op("item", json!({ "id": k })).await, r.op("item", json!({ "id": c["id"] })).await);
    let twin = r.op("item", json!({ "id": new["children"][0]["id"] })).await;
    println!("  the copied room: volume {}, {} in it, notes {}", new["room"]["default_audio_volume"], new["children"].as_array().map_or(0, Vec::len), c["notes"]);
    let from = r.op("item", json!({ "id": a })).await;
    r.check("the copied room has the same settings", new["room"] == from["room"]);
    r.check("and the same keypad", twin["buttons"] == old["buttons"] && twin["setup"] == old["setup"] && old["buttons"].as_array().map_or(0, Vec::len) == 4);
    let ends = c4_ctx::c4_core::decode::bindings(&r.ctx.director().await.unwrap().get_bindings().await.unwrap().root);
    let made: Vec<i64> = c["undo"][0]["args"]["added"].as_array().into_iter().flatten().filter_map(|x| x.as_i64()).collect();
    let name = |id: i64| if made.contains(&id) { format!("new {id}") } else { id.to_string() };
    for e in ends.iter().filter(|e| made.contains(&e.device_id)) { println!("  {} {} {} {:?} -> {:?}", name(e.device_id), e.binding_id, e.name, e.classes, e.bound.iter().map(|b| format!("{} {}", name(b.device_id), b.binding_id)).collect::<Vec<_>>()); }
    println!("  loss of the copy: {}", r.op("loss", json!({ "id": c["id"] })).await);
    r.back(&c).await;
    let gone = r.ctx.items_fresh().await.unwrap().by_id(c["id"].as_i64().unwrap_or(0)).is_none();
    r.check("undoing the copy takes it all away", gone);
    // And the rooms themselves, the most common thing to take back.
    r.op("remove", json!({ "id": k, "keep_copy": false })).await;
    r.back(&two).await;
    r.back(&one).await;
    let left = r.ctx.items_fresh().await.unwrap();
    r.check("undoing the two rooms takes them away", left.by_id(a).is_none() && left.by_id(b).is_none());
}

/// The settings of the project itself: each one written, read back and put back. The time zone comes
/// last and only with `C4_TIMEZONE`, because a controller restarts when it changes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn the_project_itself() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let was = r.op("project", json!({})).await;
    println!("{}", serde_json::to_string_pretty(&was).unwrap());
    let now = |f: &str| was["data"][f].as_str().unwrap_or("").to_string();
    let mut undo = Vec::new();
    let mut fields: Vec<(String, Value)> = vec![("name".into(), json!({ "value": "ZZ Example House" })), ("latitude".into(), json!({ "value": "40.5" })), ("longitude".into(), json!({ "value": "-111.25" })), ("zipcode".into(), json!({ "value": "84000" }))];
    for f in was["editable"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if was["data"][f].is_null() { println!("  (not kept here: {f})"); continue }
        let v = match (f, now(f).to_lowercase().as_str()) { (_, "true") => "false", (_, "false") => "true", (_, "fahrenheit") => "celsius", (_, "celsius") => "fahrenheit", ("nominal_voltage", "230") => "120", ("nominal_voltage", _) => "230", ("city_name", _) => "Example & Sons <Town>", (f, _) if f.contains("finish") => "Midnight Black", (f, _) if f.ends_with("alignment") => "Left", ("lux_text_size", _) => "Large, Lux", (f, _) if f.ends_with("size") => "Large", _ => "#1a2b3c" };
        fields.push((f.into(), json!({ "value": v })));
    }
    for (f, mut args) in fields {
        args["field"] = json!(f);
        let v = r.op("set_project", args).await;
        println!("  {f}: {} => {}", v["before"], v["value"]);
        undo.push(v);
    }
    for v in undo.iter().rev() { r.back(v).await }
    let back = r.op("project", json!({})).await;
    for (k, v) in was["data"].as_object().into_iter().flatten() { if &back["data"][k] != v { println!("  {k}: {v} => {}", back["data"][k]) } }
    r.check("everything reads as before", back["data"] == was["data"] && back["name"] == was["name"]);
    for (f, a, b) in [("country", json!({ "value": "CA" }), json!({ "value": "US" })), ("locale", json!({ "value": "de-DE" }), json!({ "value": was["locale"]["locale"] }))] {
        for mut args in [a, b] { args["field"] = json!(f); let v = r.op("set_project", args).await; println!("  {f}: {v}") }
    }
    if std::env::var_os("C4_TIMEZONE").is_some() {
        let e = dispatch("set_project", json!({ "field": "timezone", "value": "America/Denver" }), &ctx).await.unwrap_err();
        r.check("the time zone asks first", e.code == "needs_confirmation");
        for zone in ["America/Denver", "America/New_York"] {
            let v = r.op("set_project", json!({ "field": "timezone", "value": zone, "confirm": true })).await;
            println!("  timezone: {v}");
            if v["before"].is_string() {
                r.check("a new time zone says that Undo leaves it alone", v["undo"].is_null() && v["note"].as_str().is_some_and(|n| n.contains("Undo leaves it")));
            }
            tokio::time::sleep(std::time::Duration::from_secs(8)).await;
            println!("  8 seconds later: {}", r.op("project", json!({})).await["data"]["timezone"]);
        }
    }
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}

async fn added(r: &mut Run, room: i64, file: &str, name: &str) -> i64 {
    let v = r.op("add_device", json!({ "parent": room, "driver": file, "name": name })).await;
    println!("  {file}: {} {}", v["how"], v["installed"]);
    v["id"].as_i64().unwrap_or(0)
}

/// What a dealer does now and then: try a light, engrave every name, take all buttons off, show an
/// experience button, give an intercom another camera, look at a driver's picture and manual.
/// Needs a library with `pretend_dimmer.c4z`, `pretend_camera.c4z` and `uibutton_hdmi.c4z`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn now_and_then() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let a = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Test N" })).await["id"].as_i64().expect("a room");
    // A light, tried from its page.
    let d = added(&mut r, a, "pretend_dimmer.c4z", "ZZ Lamp").await;
    let level = async || {
        let r = ctx.director().await.unwrap().get_variables_by_device(d).await.unwrap();
        let v = r.root.iter("variable").find(|v| v.attr("variableid") == Some("1001"));
        v.map_or("?".to_string(), |v| v.text_content().trim().to_string())
    };
    for (command, to, want) in [("SET_LEVEL", Some(40), "40"), ("OFF", None, "0"), ("ON", None, "100"), ("TOGGLE", None, "0")] {
        r.op("light_command", json!({ "id": d, "command": command, "level": to })).await;
        let mut now = String::new();
        for _ in 0..12 { tokio::time::sleep(std::time::Duration::from_millis(500)).await; now = level().await; if now == want { break } }
        r.check(&format!("{command} {to:?}: the light is at {now}"), now == want);
    }
    let v = r.op("set_light", json!({ "id": d, "field": "ON_LEVEL", "value": 65 })).await;
    r.op("light_command", json!({ "id": d, "command": "ON" })).await;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    println!("  comes on at 65: {}; {v}", level().await);
    r.back(&v).await;
    println!("  identify: {}", r.op("identify", json!({ "id": d })).await);
    // A keypad: every name engraved, then nothing on it.
    let k = added(&mut r, a, "configurable_keypad.c4i", "ZZ Keypad").await;
    for args in [json!({ "id": k, "name": "Movie & more", "slots": 2 }), json!({ "id": k, "name": "Off" }), json!({ "id": k, "kind": "up_down" })] { r.op("add_button", args).await; }
    let said = |v: &Value| v["buttons"].as_array().into_iter().flatten().map(|b| format!("{}/{}", b["name"].as_str().unwrap_or(""), b["engraving"].as_str().unwrap_or("?"))).collect::<Vec<_>>();
    let was = said(&r.op("item", json!({ "id": k })).await);
    let v = r.op("engrave_names", json!({ "id": k })).await;
    let now = said(&r.op("item", json!({ "id": k })).await);
    r.back(&v).await;
    let again = said(&r.op("item", json!({ "id": k })).await);
    println!("  engraved: {was:?} => {now:?} => {again:?}; {v}");
    r.check("every name is engraved, and undone", was == again && now == ["Movie & more/Movie & more", "Off/Off", "Up/Up", "Down/Down"]);
    r.op("remove_button", json!({ "id": k, "all": true })).await;
    let left = r.op("item", json!({ "id": k })).await;
    r.check("no button is left, and the keypad is", left["buttons"].as_array().is_some_and(Vec::is_empty) && left["can_add_buttons"] == true);
    r.op("add_button", json!({ "id": k, "kind": "rocker" })).await;
    println!("  a rocker: {:?}", said(&r.op("item", json!({ "id": k })).await));
    // An experience button is hidden everywhere until somebody shows it.
    let u = added(&mut r, a, "uibutton_hdmi.c4z", "ZZ HDMI").await;
    let of = |v: &Value| v["rooms"].as_array().into_iter().flatten().map(|x| format!("{} {} {}", if x["id"] == a { "its room" } else { "other" }, x["menu"].as_str().unwrap_or("?"), x["hidden"])).collect::<std::collections::BTreeSet<_>>();
    let was = of(&r.op("shown_in", json!({ "id": u })).await);
    let v = r.op("show_in", json!({ "id": u, "rooms": [a], "hidden": false, "menu": "Watch" })).await;
    let now = of(&r.op("shown_in", json!({ "id": u })).await);
    r.back(&v).await;
    let again = of(&r.op("shown_in", json!({ "id": u })).await);
    println!("  the button stands in {was:?}, shown {now:?}, undone {again:?}");
    r.check("shown in its room, and undone", !v["undo"].as_array().is_none_or(Vec::is_empty) && now.contains("its room Watch false") && again.contains("its room Watch true") && !now.contains("its room Listen false"));
    let p = r.op("picture", json!({ "file": "uibutton_hdmi.c4z" })).await;
    println!("  its picture: {} characters, {}", p["data"].as_str().map_or(0, str::len), p.as_object().map_or(String::new(), |o| o.keys().cloned().collect::<Vec<_>>().join(" ")));
    let t = r.op("driver_doc", json!({ "file": "uibutton_hdmi.c4z" })).await;
    println!("  its manual: {} characters", t["text"].as_str().or(t["html"].as_str()).map_or(0, str::len));
    // An intercom that shows another camera of the house.
    let c = added(&mut r, a, "pretend_camera.c4z", "ZZ Door Camera").await;
    let i = added(&mut r, a, "uidevice_ts_t4_inwall8.c4i", "ZZ Screen").await;
    let item = r.op("item", json!({ "id": i })).await;
    let mut call = 0;
    for x in item["children"].as_array().into_iter().flatten().chain([&json!({ "id": i })]) { let id = x["id"].as_i64().unwrap_or(0); let v = r.op("item", json!({ "id": id })).await; if v["setup"].as_array().is_some_and(|s| s.iter().any(|s| s["key"] == "intercom.altCameraProxyId")) { call = id; println!("  its cameras: {}", v["setup"].as_array().unwrap().iter().find(|s| s["key"] == "intercom.altCameraProxyId").unwrap()) } }
    r.check("the screen has an intercom", call > 0);
    let v = r.op("set_setup", json!({ "id": call, "key": "intercom.altCameraProxyId", "value": c.to_string() })).await;
    println!("  another camera: {v}");
    r.back(&v).await;
    let mine: Vec<i64> = vec![a];
    r.op("remove", json!({ "ids": mine, "keep_copy": false })).await;
    let now = ctx.items_fresh().await.unwrap();
    r.check("nothing of ours is left", now.by_id(a).is_none() && now.by_id(d).is_none());
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}

/// Reads only: what carries a name of these tests. A call that got no answer in time can still have
/// been done.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn what_carries_our_names() {
    let ctx = Ctx::from_env();
    let items = ctx.items_fresh().await.expect("the project");
    println!("{} items", items.all().len());
    for n in items.all().iter().filter(|n| n.name.starts_with("ZZ")) { println!("  {} \"{}\" type {} in {}, {} in it", n.id, n.name, n.item_type, n.parent, n.children.len()); }
    ctx.disconnect().await;
}
/// Reads only: where `shown_in` says that a device stands is what every room itself says.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn a_device_stands_where_the_rooms_say() {
    use std::collections::BTreeSet;
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    QUIET.store(true, std::sync::atomic::Ordering::Relaxed);
    let items = ctx.items_fresh().await.expect("the project");
    let line = |room: &str, menu: &Value, hidden: &Value| format!("{room} {} {}", menu.as_str().unwrap_or(""), if hidden == true { "hidden" } else { "shown" });
    let mut say: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
    for room in items.rooms() {
        let m = r.op("room_menus", json!({ "id": room.id })).await;
        for m in m["menus"].as_array().into_iter().flatten().filter(|m| m["menu"] != "Lighting Scenes") {
            for d in m["devices"].as_array().into_iter().flatten() { say.entry(d["id"].as_i64().unwrap()).or_default().insert(line(&room.id.to_string(), &m["menu"], &d["hidden"])); }
        }
    }
    let (mut n, mut kinds) = (0, BTreeMap::<String, usize>::new());
    // A part, or a device without parts.
    for d in items.all().iter().filter(|d| d.item_type == 7 || d.item_type == 6 && d.children.is_empty()) {
        let v = r.op("shown_in", json!({ "id": d.id })).await;
        let got: BTreeSet<String> = v["rooms"].as_array().into_iter().flatten().map(|r| line(&r["id"].to_string(), &r["menu"], &r["hidden"])).collect();
        let want = say.get(&d.id).cloned().unwrap_or_default();
        r.check(&format!("{} \"{}\" ({}): too many {:?}, missing {:?}", d.id, d.name, d.driver_file.as_deref().unwrap_or(""), got.difference(&want).take(4).collect::<Vec<_>>(), want.difference(&got).take(4).collect::<Vec<_>>()), got == want);
        n += 1;
        *kinds.entry(if want.is_empty() { "in no menu".into() } else { v["menus"].to_string() }).or_default() += 1;
    }
    println!("{n} devices in {} rooms: {kinds:?}", items.rooms().len());
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}
/// Reads only: what the kinds that keep nothing in their stored state say about themselves.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn what_devices_answer() {
    let ctx = Ctx::from_env();
    let items = ctx.items().await.expect("the project");
    // The page of one device of each kind, as a person gets it.
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    for file in ["tv.c4i", "fan.c4i", "thermostatV2.c4i", "doorstation.c4i", "amplifier.c4i", "receiver.c4i", "controller.c4i", "light_v2.c4i", "avswitch.c4i", "uibutton.c4i", "media_player.c4i", "dvd.c4i"] {
        let Some(n) = items.all().iter().find(|n| n.item_type == 7 && n.driver_file.as_deref() == Some(file)).copied() else { continue };
        let at = std::time::Instant::now();
        let v = r.op("item", json!({ "id": n.id })).await;
        println!("{file} {} in {:?}", n.id, at.elapsed());
        for s in v["setup"].as_array().into_iter().flatten().chain(v["light"].as_array().into_iter().flatten()) { println!("    {} = {} {} ({}){}", s["label"], s["value"], s["unit"].as_str().unwrap_or(""), s["key"].as_str().unwrap_or(""), s["choices"].as_array().map_or(String::new(), |c| format!(" of {}", c.iter().map(|c| c["label"].as_str().unwrap_or("")).collect::<Vec<_>>().join(", ")))); }
    }
    // Every script has the same sentence here as on the Programming page.
    let mut all = r.of("programming", "all", json!({})).await["events"].as_array().cloned().unwrap_or_default();
    all.retain(|e| items.by_id(e["device"].as_i64().unwrap_or(0)).is_some());
    let (mut same, mut other) = (0, vec![]);
    for e in all.iter().filter(|e| e["step_count"].as_i64() > Some(0)).take(40) {
        let own = r.op("programming", json!({ "id": e["device"] })).await["events"].clone();
        let name = own.as_array().into_iter().flatten().find(|o| o["event"] == e["event"]).map(|o| o["name"].clone()).unwrap_or_default();
        if name == e["title"] { same += 1 } else { other.push(format!("{} / {name}", e["title"])) }
    }
    r.check(&format!("{same} scripts are called the same on both pages {other:?}"), other.is_empty());
    let d = ctx.director().await.expect("a controller");
    for (proxy, ask) in [("thermostatV2", "GET_STATE"), ("tv", "GET_DEFAULT_INPUT")] {
        for n in items.all().iter().filter(|n| n.item_type == 7 && n.driver_file.as_deref().is_some_and(|f| f.strip_suffix(".c4i") == Some(proxy))).take(1) {
            match d.agent_request(n.id, ask, &[]).await {
                Ok(r) => println!("{proxy} {} {ask}: {}", n.id, r.root.to_xml().chars().take(6000).collect::<String>()),
                Err(e) => println!("{proxy} {} {ask}: {e}", n.id),
            }
        }
    }
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}
/// One device of each kind that has a page. `install: false`: nothing is put on the controller.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn every_page_on_devices_of_our_own() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let before = picture(&ctx).await;
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let at = std::time::Instant::now();
    let room = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Test P" })).await;
    println!("the first room took {:?}", at.elapsed());
    let Some(a) = room["id"].as_i64() else {
        let after = picture(&ctx).await;
        panic!("no room to work in; new in the project: {:?}", after.keys().filter(|k| !before.contains_key(k)).collect::<Vec<_>>());
    };
    let run = Run { ctx: ctx.clone(), bad: vec![] };
    let done = tokio::spawn(async move { let mut run = run; Box::pin(pages(&mut run, a)).await; run }).await;
    match done { Ok(d) => r.bad.extend(d.bad), Err(e) => r.bad.push(format!("the work stopped: {e}")) }
    let at = std::time::Instant::now();
    let gone = r.op("remove", json!({ "id": a })).await;
    println!("removed {} items in {:?}; the copy: {} bytes", gone["removed"], at.elapsed(), gone["copy"].as_str().and_then(|f| std::fs::metadata(f).ok()).map_or(0, |m| m.len()));
    let after = picture(&ctx).await;
    let new: Vec<_> = after.keys().filter(|k| !before.contains_key(k)).collect();
    let lost: Vec<_> = before.keys().filter(|k| !after.contains_key(k)).collect();
    let moved = differs(&before, &after);
    println!("left behind: {new:?}; lost: {lost:?}; stored state differs: {moved:?}");
    r.check("nothing of ours is left", new.is_empty());
    r.check("nothing else was lost", lost.is_empty());
    ctx.disconnect().await;
    // Two that refuse by themselves on both versions, and the op says so: this thermostat only takes
    // its scale from the hardware, and this alarm driver wants a panel at its serial port.
    r.bad.retain(|b| !(b.contains("thermostat.scale") && b.contains("still reads")) && !b.contains("securitysystem_232_dsc_powerit100.c4i"));
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}
/// The kinds a dealer meets less often, each in a room of our own: every setting changed, read back and
/// undone; then the lists: a load group, an alarm panel, a partition's screens, a thermostat's week.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn the_rarer_pages() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let room = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Rare" })).await;
    let a = room["id"].as_i64().expect("a room to work in");
    let run = Run { ctx: ctx.clone(), bad: vec![] };
    let done = tokio::spawn(async move { let mut run = run; Box::pin(rarer(&mut run, a)).await; run }).await;
    match done { Ok(d) => r.bad.extend(d.bad), Err(e) => r.bad.push(format!("the work stopped: {e}")) }
    r.op("remove", json!({ "id": a })).await;
    ctx.disconnect().await;
    // OS 3 has no T5 touch screen.
    r.bad.retain(|b| !b.contains("Unable to load driver uidevice_ts_t5_inwall8.c4i"));
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}
/// A room with a load group, its lights and a thermostat, copied: the new group works the new lights,
/// the new thermostat keeps the same week. A group copied alone works none and says so.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn a_copied_room_works_by_itself() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let mut rooms = vec![r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Copy" })).await["id"].as_i64().expect("a room to work in")];
    let run = Run { ctx: ctx.clone(), bad: vec![] };
    let a = rooms[0];
    let done = tokio::spawn(async move { let mut run = run; let made = Box::pin(copied(&mut run, a, floor)).await; (run, made) }).await;
    match done { Ok((d, made)) => { r.bad.extend(d.bad); rooms.extend(made) } Err(e) => r.bad.push(format!("the work stopped: {e}")) }
    r.op("remove", json!({ "ids": rooms })).await;
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}
async fn copied(r: &mut Run, a: i64, floor: i64) -> Option<i64> {
    let mut made = vec![];
    for file in ["wireless_dimmable_light", "control4_lights_gen3_split_dimmable_light", "group_dimmer", "control4_thermostat"] {
        made.push(r.op("add_device", json!({ "parent": a, "driver": format!("{file}.c4i"), "name": format!("ZZ {file}"), "install": false })).await["id"].as_i64()?);
    }
    let (x, y, g, t) = (made[0], made[1], made[2], made[3]);
    r.op("set_group", json!({ "id": g, "lights": [x, y] })).await;
    r.op("set_setup", json!({ "id": g, "key": "group.SPECIFIC_LOAD", "value": y.to_string() })).await;
    r.op("set_schedule", json!({ "id": t, "changes": [{ "day": 3, "entry": 1, "time": "8:45", "heat": 66 }] })).await;
    let v = r.op("copy", json!({ "id": a, "parent": floor, "name": "ZZ Copy 2" })).await;
    println!("  the copy says: {}", v["notes"]);
    let b = v["id"].as_i64()?;
    let items = r.ctx.items_fresh().await.unwrap();
    let find = |name: &str| items.by_id(b).unwrap().children.iter().flat_map(|d| std::iter::once(d).chain(d.children.iter())).find(|n| n.item_type == 7 && n.name == name).map(|n| n.id).unwrap_or(0);
    let (x2, y2, g2, t2) = (find("ZZ wireless_dimmable_light"), find("ZZ control4_lights_gen3_split_dimmable_light"), find("ZZ group_dimmer"), find("ZZ control4_thermostat"));
    let (one, two) = (r.op("item", json!({ "id": g })).await, r.op("item", json!({ "id": g2 })).await);
    let ids = |v: &Value| { let mut l: Vec<i64> = v["group"].as_array().into_iter().flatten().filter_map(|l| l["id"].as_i64()).collect(); l.sort(); l };
    let certain = |v: &Value| v["setup"].as_array().into_iter().flatten().find(|s| s["key"] == "group.SPECIFIC_LOAD").map(|s| s["value"].to_string().replace('"', ""));
    r.check(&format!("the first group still works its own: {:?}", ids(&one)), ids(&one) == [x, y] && certain(&one) == Some(y.to_string()));
    r.check(&format!("the new one works the new lights: {:?}, certain {:?}", ids(&two), certain(&two)), ids(&two) == { let mut l = vec![x2, y2]; l.sort(); l } && certain(&two) == Some(y2.to_string()));
    let (one, two) = (r.op("item", json!({ "id": t })).await["schedule"].clone(), r.op("item", json!({ "id": t2 })).await["schedule"].clone());
    r.check("the same week", one == two && one["entries"].as_array().is_some_and(|e| e.iter().any(|e| e["time"] == "08:45" && e["heat"] == 66.0)));
    let alone = r.op("copy", json!({ "id": g, "parent": a, "name": "ZZ alone" })).await;
    let item = r.op("item", json!({ "id": alone["id"] })).await;
    println!("  a group alone says: {}", alone["notes"]);
    r.check("a group copied alone works none, and says so", item["group"] == json!([]) && alone["notes"].to_string().contains("works no lights yet"));
    // The way back takes the whole copy away.
    r.back(&v).await;
    let left = r.ctx.items_fresh().await.unwrap().by_id(b).is_some();
    r.check("undo takes the copy away", !left);
    left.then_some(b)
}
/// One device takes the place of another: a light with everything that hangs on a light, then a
/// keypad. What the new one has afterwards is compared with what the old one had, the way back
/// with what was there before.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn a_device_takes_the_place_of_another() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let mut rooms = vec![];
    for n in ["ZZ Exchange", "ZZ Exchange 2"] { rooms.push(r.op("add_location", json!({ "kind": "room", "parent": floor, "name": n })).await["id"].as_i64().expect("a room to work in")) }
    let scene = r.of("agents", "scene_add", json!({ "name": "ZZ Exchange" })).await["scene_id"].as_i64().expect("a scene to work in");
    let (run, two) = (Run { ctx: ctx.clone(), bad: vec![] }, rooms.clone());
    match tokio::spawn(async move { let mut run = run; Box::pin(exchanged(&mut run, two[0], two[1], scene)).await; run }).await { Ok(d) => r.bad.extend(d.bad), Err(e) => r.bad.push(format!("the work stopped: {e}")) }
    r.of("agents", "scene_delete", json!({ "scene_id": scene, "confirm": true })).await;
    r.op("remove", json!({ "ids": rooms })).await;
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}
/// Everything that hangs on these devices, one line each. Items are written `#12;`.
async fn hangs_on(r: &mut Run, devices: &[i64], rooms: &[i64], scene: i64) -> Vec<String> {
    let items = r.ctx.items_fresh().await.unwrap();
    let mine: Vec<i64> = devices.iter().filter_map(|d| items.by_id(*d)).flat_map(|n| { let top = items.by_id(n.parent).filter(|p| p.item_type == 6).unwrap_or(n); top.walk().into_iter().map(|n| n.id).collect::<Vec<_>>() }).collect();
    let mut out = vec![];
    // A preset is known by its name: its number may be another one on another light.
    let (mut about, mut named) = (vec![], BTreeMap::new());
    for id in devices {
        let i = r.op("item", json!({ "id": id })).await;
        for p in i["presets"].as_array().into_iter().flatten() { named.insert((*id, p["id"].as_i64().unwrap_or(0)), p["name"].as_str().unwrap_or("").to_string()); }
        about.push((*id, i));
    }
    let d = r.ctx.director().await.unwrap();
    let code = d.get_code_items().await.unwrap().check().unwrap();
    for e in code.root.iter("event") {
        let n = |t: Option<&str>| t.and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
        let (of, event) = (n(e.child_text("deviceid")), n(e.child_text("eventid")));
        if !mine.contains(&of) { continue }
        for (i, c) in e.iter("codeitem").enumerate() { if let Some(x) = c.child("cmdcond") {
            let (on, mut x) = (n(c.child_text("device")), x.to_xml());
            for ((_, p), name) in named.iter().filter(|p| p.0.0 == on) { x = x.replace(&format!("PRESET_ID</name><value type=\"INTEGER\"><static>{p}<"), &format!("PRESET_ID</name><value type=\"INTEGER\"><static>{name}<")) }
            out.push(format!("script #{of}; {event} {i}: #{on}; {x}"))
        } }
    }
    for id in &mine {
        for b in c4_ctx::c4_core::decode::bindings(&d.get_bindings_by_device(*id).await.unwrap().check().unwrap().root) {
            for o in b.bound.iter().filter(|o| !mine.contains(&o.device_id) || o.classes.iter().any(|c| c == "BUTTON_LINK")) { out.push(format!("bound #{}; {} -> #{}; {}", b.device_id, b.binding_id, o.device_id, o.binding_id)) }
        }
    }
    let s = r.of("agents", "scene", json!({ "scene_id": scene })).await;
    for m in s["members"].as_array().into_iter().flatten() {
        let mut m = m.clone();
        let id = m["device_id"].take();
        for k in ["name", "room", "path", "text", "level_presets"] { if m.get(k).is_some() { m[k] = Value::Null } }
        for e in m["elements"].as_array_mut().into_iter().flatten() { if let Some(name) = named.get(&(id.as_i64().unwrap_or(0), e["level_preset_id"].as_i64().unwrap_or(0))) { e["level_preset_id"] = json!(name) } }
        out.push(format!("scene #{id}; {m}"));
    }
    for (id, i) in about {
        out.push(format!("name #{id}; {}", i["name"]));
        for k in ["light", "setup", "buttons", "presets"] { for (n, s) in i[k].as_array().into_iter().flatten().enumerate() { out.push(format!("{k} #{id}; {n} {} {} {}", s["key"], s["name"], if k == "buttons" { s.to_string() } else if s["key"] == "group.SPECIFIC_LOAD" { format!("#{};", s["value"].as_str().unwrap_or("")) } else { format!("{}{}", s["value"], s["level"]) })) } }
        if let Some(l) = i["group"].as_array() { let mut l: Vec<i64> = l.iter().filter_map(|l| l["id"].as_i64()).collect(); l.sort(); for l in l { out.push(format!("group #{id}; #{l};")) } }
    }
    for room in rooms {
        for m in r.op("room_menus", json!({ "id": room })).await["menus"].as_array().into_iter().flatten() {
            for d in m["devices"].as_array().into_iter().flatten().filter(|d| d["id"].as_i64().is_some_and(|d| mine.contains(&d))) { out.push(format!("menu {room} {} {} #{};", m["menu"], d["hidden"], d["id"])) }
        }
    }
    out
}
/// What differs, both ways.
fn other_lines(a: &[String], b: &[String]) -> Vec<String> {
    let only = |a: &[String], b: &[String], sign: &str| a.iter().filter(|l| !b.contains(l)).map(|l| format!("{sign} {}", l.chars().take(260).collect::<String>())).collect::<Vec<_>>();
    [only(a, b, "-"), only(b, a, "+")].concat()
}
async fn exchanged(r: &mut Run, a: i64, b: i64, scene: i64) {
    // A light with colour where there is one.
    let mut light = "pretend_color_light.c4z";
    if dispatch("add_device", json!({ "parent": b, "driver": light, "name": "ZZ try", "install": false }), &r.ctx).await.is_err() { light = "adaptive_phase_dimmer.c4i" }
    println!("== a light: {light}");
    let old = added(r, a, light, "ZZ Lamp").await;
    let other = added(r, a, "wireless_dimmable_light.c4i", "ZZ Other").await;
    let pad = added(r, a, "configurable_keypad.c4i", "ZZ Pad").await;
    let group = added(r, a, "group_dimmer.c4i", "ZZ Group").await;
    let mut all = vec![old, other, pad, group];
    for (at, name, slots) in [(0, "Evening", 2), (2, "Off", 1)] { r.op("add_button", json!({ "id": pad, "button": at, "name": name, "slots": slots })).await; }
    let of = r.op("item", json!({ "id": pad })).await["buttons"][0]["of"].clone();
    r.op("set_button", json!({ "id": pad, "of": of, "button": 0, "field": "on_color", "value": "#00ff00" })).await;
    let item = r.op("item", json!({ "id": old })).await;
    for f in item["light"].as_array().into_iter().flatten().take(6) {
        let v = f["value"].as_i64().unwrap_or(0);
        r.op("set_light", json!({ "id": old, "field": f["key"], "value": if v >= f["max"].as_i64().unwrap_or(100) { v - 1 } else { v + 1 } })).await;
    }
    // "Cozy" gets a number the new light does not give it.
    let gone = r.op("add_preset", json!({ "id": old, "name": "Not for long", "level": 20 })).await["preset"].clone();
    let cozy = r.op("add_preset", json!({ "id": old, "name": "Cozy", "level": 35 })).await["preset"].clone();
    r.op("remove_preset", json!({ "id": old, "preset": gone, "confirm": true })).await;
    r.op("set_group", json!({ "id": group, "lights": [old, other] })).await;
    r.op("set_setup", json!({ "id": group, "key": "group.SPECIFIC_LOAD", "value": old.to_string() })).await;
    r.op("show_in", json!({ "id": old, "rooms": [b], "hidden": false })).await;
    r.op("set_room_menu", json!({ "id": a, "menu": "Lights", "devices": [{ "id": other }, { "id": old }, { "id": group }] })).await;
    let step = |device: i64, event: i64, parent: i64, action: Value| json!({ "device": device, "event": event, "parent": parent, "action": action });
    r.of("programming", "add_step", step(pad, 5001, 0, json!({ "device": old, "key": "light.ramp", "values": { "percent": 40, "time": 1, "unit": "Seconds" } }))).await;
    r.of("programming", "add_step", step(pad, 5001, 0, json!({ "device": old, "key": "light.preset", "values": { "preset": cozy.to_string() } }))).await;
    r.of("programming", "add_step", step(pad, 5001, 0, json!({ "device": old, "key": "cond:LOAD_ON" }))).await;
    let lines = r.of("programming", "script", json!({ "device": pad, "event": 5001 })).await["lines"].clone();
    let inside = lines[2]["id"].as_i64().unwrap_or(0);
    r.check("three steps, one of them with a preset", inside > 0 && lines[1]["xml"].as_str().is_some_and(|x| x.contains(&format!("<static>{cozy}<"))));
    r.of("programming", "add_step", step(pad, 5001, inside, json!({ "device": other, "key": "cmd:OFF" }))).await;
    r.of("programming", "add_step", step(old, 5100, 0, json!({ "device": other, "key": "cmd:ON" }))).await;
    r.of("programming", "add_step", step(old, 5002, 0, json!({ "device": old, "key": "cmd:TOGGLE" }))).await;
    // The keypad's buttons work the lights, where they have connection points for it.
    let items = r.ctx.items_fresh().await.unwrap();
    let free = |v: Vec<c4_ctx::c4_core::decode::Binding>| v.into_iter().filter(|b| b.bound.is_empty() && b.classes.iter().any(|c| c.class == "BUTTON_LINK")).collect::<Vec<_>>();
    let mut wired = 0;
    for (light, at) in [(old, 0), (other, 1)] {
        let top = |id: i64| items.by_id(id).map(|n| if items.by_id(n.parent).is_some_and(|p| p.item_type == 6) { n.parent } else { id }).unwrap_or(id);
        let d = r.ctx.director().await.unwrap();
        let of = |id: i64| { let d = d.clone(); async move { c4_ctx::c4_core::decode::bindings(&d.get_bindings_by_device(id).await.unwrap().check().unwrap().root) } };
        let mut ends = free(of(top(light)).await);
        ends.extend(free(of(light).await));
        let keys = free(of(pad).await);
        let (Some(l), Some(k)) = (ends.iter().find(|e| e.provider != keys[0].provider), keys.get(if keys.len() > at { at } else { 0 })) else { println!("  no free button link on {light}"); continue };
        r.of("connections", "connect", json!({ "device": l.device_id, "binding": l.binding_id, "to_device": k.device_id, "to_binding": k.binding_id, "class": "BUTTON_LINK" })).await;
        wired += 1;
    }
    r.of("agents", "scene_members_add", json!({ "scene_id": scene, "device_ids": [old, other] })).await;
    let mut set = vec![("level", json!(30)), ("level_rate", json!(1500)), ("delay", json!(500))];
    if light.contains("color") { set.extend([("color_enabled", json!(true)), ("color", json!({ "x": 0.4, "y": 0.35 }))]) }
    for (f, v) in set { r.of("agents", "scene_element_set", json!({ "scene_id": scene, "device_id": old, "element": 0, "field": f, "value": v })).await; }
    // A second action in the scene, at the preset.
    r.of("agents", "scene_element_add", json!({ "scene_id": scene, "device_id": old })).await;
    for (f, v) in [("delay", json!(3000)), ("level_preset_id", cozy.clone())] { r.of("agents", "scene_element_set", json!({ "scene_id": scene, "device_id": old, "element": 1, "field": f, "value": v })).await; }

    for (who, what) in [(old, light), (pad, "configurable_keypad.c4i")] {
        let before = hangs_on(r, &all, &[a, b], scene).await;
        println!("== {what}: {} lines hang on them, {wired} button links", before.len());
        let asked = dispatch("replace", json!({ "id": who, "driver": what }), &r.ctx).await;
        r.check("it asks first", asked.is_err_and(|e| e.code == "needs_confirmation"));
        for remove in [false, true] {
            let t = std::time::Instant::now();
            let v = r.op("replace", json!({ "id": who, "driver": what, "remove": remove, "confirm": true })).await;
            println!("  {:.1} s, moved {}, notes {}, settings left {}", t.elapsed().as_secs_f32(), v["moved"], v["notes"], v["settings"]["left"]);
            println!("  settings: {}", v["settings"]["set"]);
            let Some(new) = v["id"].as_i64() else { continue };
            r.check(&format!("nothing stays behind: {}", v["left"]), v["left"] == json!([]) && v["notes"] == json!([]));
            let now: Vec<i64> = all.iter().map(|d| if *d == who { new } else { *d }).collect();
            let (top_old, top_new) = { let i = r.ctx.items_fresh().await.unwrap(); (items.by_id(who).map_or(0, |n| n.parent), i.by_id(new).map_or(0, |n| n.parent)) };
            let after = hangs_on(r, &now, &[a, b], scene).await;
            let mut want: Vec<String> = before.iter().map(|l| l.replace(&format!("#{who};"), &format!("#{new};")).replace(&format!("#{top_old};"), &format!("#{top_new};"))).collect();
            let mut after: Vec<String> = after;
            // Numbers in a scene or a group are sorted by device.
            want.sort(); after.sort();
            let differs = other_lines(&want, &after);
            for l in &differs { println!("    {l}") }
            r.check(&format!("the new one has all that the old one had ({} differ)", differs.len()), differs.is_empty());
            if remove {
                r.check("the old one is gone", v["old"].is_null() && r.ctx.items_fresh().await.unwrap().by_id(who).is_none());
                all = now;
                continue;
            }
            r.back(&v).await;
            let again = hangs_on(r, &all, &[a, b], scene).await;
            let differs = other_lines(&before, &again);
            for l in &differs { println!("    {l}") }
            r.check(&format!("the way back leads to what was ({} differ)", differs.len()), differs.is_empty() && r.ctx.items_fresh().await.unwrap().by_id(new).is_none());
        }
    }
    // Something in the house's own network keeps its address, when it is asked to.
    let file = "control4_contactrelayextender.c4i";
    let Ok(v) = dispatch("add_device", json!({ "parent": a, "driver": file, "name": "ZZ Contacts", "install": false }), &r.ctx).await else { println!("  no {file} here"); return };
    let old = v["id"].as_i64().unwrap_or(0);
    let of = |v: &Value| v["rows"].as_array().into_iter().flatten().find(|r| r["network"] == "ip").map(|r| (r["device_id"].clone(), r["binding_id"].clone(), r["address"].clone())).unwrap_or_default();
    let (device, binding, _) = of(&r.of("connections", "network_device", json!({ "id": v["deviceId"] })).await);
    r.of("connections", "network_set", json!({ "device": device, "binding": binding, "address": "192.0.2.50" })).await;
    let new = added(r, a, file, "ZZ Contacts new").await;
    let p = r.op("replace_plan", json!({ "id": old, "with": new })).await;
    r.check(&format!("the address can go along: {}", p["network"]), p["network"] == json!({ "address": "192.0.2.50", "can_take": true }));
    let v = r.op("replace", json!({ "id": old, "with": new, "address": true, "confirm": true })).await;
    let (x, y) = (of(&r.of("connections", "network_device", json!({ "id": device })).await), of(&r.of("connections", "network_device", json!({ "id": v["deviceId"] })).await));
    r.check(&format!("the new one has the address: {} {} {}", x.2, y.2, v["notes"]), x.2 == "" && y.2 == "192.0.2.50");
    r.back(&v).await;
    let (x, y) = (of(&r.of("connections", "network_device", json!({ "id": device })).await), of(&r.of("connections", "network_device", json!({ "id": v["deviceId"] })).await));
    r.check(&format!("and the old one has it again: {} {}", x.2, y.2), x.2 == "192.0.2.50" && y.2 == "");
}
async fn rarer(r: &mut Run, a: i64) {
    let mut made = BTreeMap::new();
    for file in ["puck_dimmer_gen3", "puck_switch_gen3", "combo_dual_dimmer", "control4_lights_gen3_split_dimmable_light", "control4_lights_gen3_split_non_dimmable_light", "wireless_dimmable_light", "0_10v_dimmer", "control4_wired_keypad", "fan_speed_controller", "control4_mechanical_switch", "blind", "blind_double_relay", "dvd", "control4_modulator", "tuner_ip_control4_AVM-TUN1-B", "control4_dry_contact", "discchanger_232_sony_cx777es", "pool", "pool_232_jandy_aqualink", "control4_thermostat", "group_dimmer", "uidevice_ts_t5_inwall8"] {
        let v = r.op("add_device", json!({ "parent": a, "driver": format!("{file}.c4i"), "name": format!("ZZ {file}"), "install": false })).await;
        let Some(id) = v["id"].as_i64() else { continue };
        made.insert(file, id);
        r.sweep(file, id, true).await;
        // These two are only taken by a thermostat that is really there.
        r.bad.retain(|b| !["\"Buttons Locked\" still", "\"Use Remote Temperature Sensor\" still"].iter().any(|t| b.contains(t)));
    }
    // The puck that only switches stores a way of dimming too. It is not offered there.
    if let (Some(x), Some(y)) = (made.get("puck_dimmer_gen3"), made.get("puck_switch_gen3")) {
        let mut asks = [false; 2];
        for (at, id) in [x, y].into_iter().enumerate() {
            asks[at] = r.op("item", json!({ "id": id })).await["setup"].as_array().into_iter().flatten().any(|s| s["key"] == "dimmer.DIMMING_MODE");
        }
        r.check("only the puck that dims has a way of dimming", asks == [true, false]);
    }
    let kept = |v: &Value, list: &str| v[list].clone();
    // A load group: two lights, then the certain one of them, and back.
    if let (Some(g), Some(x), Some(y)) = (made.get("group_dimmer"), made.get("wireless_dimmable_light"), made.get("control4_lights_gen3_split_dimmable_light")) {
        let can = r.op("group_lights", json!({ "id": g })).await;
        println!("  a load group can take: {}", can["lights"].as_array().map_or(0, Vec::len));
        let v = r.op("set_group", json!({ "id": g, "lights": [x, y] })).await;
        let item = r.op("item", json!({ "id": g })).await;
        r.check("the group works both lights", item["group"].as_array().map(Vec::len) == Some(2));
        let one = r.op("set_setup", json!({ "id": g, "key": "group.SPECIFIC_LOAD", "value": x.to_string() })).await;
        r.back(&one).await;
        r.back(&v).await;
        let item = r.op("item", json!({ "id": g })).await;
        r.check("and none again", item["group"] == json!([]));
        let no = dispatch("set_group", json!({ "id": g, "lights": [made["dvd"]] }), &r.ctx).await;
        r.check("a player cannot be in it", no.is_err_and(|e| e.code == "bad_request"));
    }
    // An alarm panel of our own; the driver is on the controller only when somebody put it there.
    let v = dispatch("add_device", json!({ "parent": a, "driver": "pretend_alarm.c4z", "name": "ZZ alarm 2", "install": false }), &r.ctx).await.unwrap_or_default();
    if let Some(id) = v["id"].as_i64() {
        let item = r.op("item", json!({ "id": id })).await;
        let part = item["children"][0]["id"].clone();
        let (panel, partition) = if item["zones"].is_array() { (json!(id), part) } else { (part, json!(id)) };
        let before = r.op("item", json!({ "id": panel })).await;
        println!("  zones: {}", before["zones"]);
        for (f, v) in [("name", json!("Pantry")), ("type", json!("Motion sensor")), ("hidden", json!(true)), ("chime", json!(true)), ("controllable", json!(true)), ("pulse", json!(false))] {
            let v = r.op("set_zone", json!({ "id": panel, "zone": 2, "field": f, "value": v })).await;
            if f != "name" { r.back(&v).await }
        }
        let now = r.op("item", json!({ "id": panel })).await;
        r.check("the zone kept its new name and nothing else", now["zones"][1]["name"] == "Pantry" && now["zones"][1]["type"] == before["zones"][1]["type"] && now["zones"][1]["hidden"] == before["zones"][1]["hidden"]);
        let item = r.op("item", json!({ "id": partition })).await;
        println!("  screens: {}", item["screens"]);
        let ours = item["screens"].as_array().into_iter().flatten().find(|s| s["name"] == "ZZ uidevice_ts_t5_inwall8").cloned().unwrap_or_default();
        r.check("the touch screen is offered", ours["id"].is_i64());
        for f in ["panel", "entry_chime", "chime"] {
            let v = r.op("set_panel_screen", json!({ "id": partition, "screen": ours["id"], "field": f, "value": true })).await;
            if f == "chime" { r.back(&v).await }
        }
        let item = r.op("item", json!({ "id": partition })).await;
        let ours = item["screens"].as_array().into_iter().flatten().find(|s| s["id"] == ours["id"]).cloned().unwrap_or_default();
        r.check(&format!("the screen shows it, with one chime: {ours}"), ours["panel"] == true && ours["entry_chime"] == true && ours["chime"] == false);
    } else { println!("NOTE  no pretend alarm on this controller") }
    // The week of a thermostat.
    if let Some(id) = made.get("control4_thermostat") {
        let before = kept(&r.op("item", json!({ "id": id })).await, "schedule");
        println!("  the week: {} entries, first {}", before["entries"].as_array().map_or(0, Vec::len), before["entries"][0]);
        let changes: Vec<Value> = (1..=5).map(|d| json!({ "day": d, "entry": 0, "time": "6:15 am", "heat": 71, "cool": 77 })).collect();
        let v = r.op("set_schedule", json!({ "id": id, "changes": changes })).await;
        let now = kept(&r.op("item", json!({ "id": id })).await, "schedule");
        let wake: Vec<String> = now["entries"].as_array().into_iter().flatten().filter(|e| e["entry"] == 0).map(|e| format!("{} {} {} {}", e["day"], e["time"], e["heat"], e["cool"])).collect();
        println!("  {wake:?}");
        r.check("five days were changed", wake.iter().filter(|w| w.contains("06:15") && w.contains("71")).count() == 5);
        let no = dispatch("set_schedule", json!({ "id": id, "changes": [{ "day": 1, "entry": 0, "heat": 76, "cool": 77 }] }), &r.ctx).await;
        println!("  too close: {:?}", no.as_ref().err().map(|e| e.message.clone()));
        r.back(&v).await;
        let after = kept(&r.op("item", json!({ "id": id })).await, "schedule");
        r.check("and the week is as it was", after == before);
    }
}
async fn pages(r: &mut Run, a: i64) {
    for (kind, file) in [("keypad", "configurable_keypad.c4i"), ("keypad dimmer", "combo_dimmer.c4i"), ("dimmer", "adaptive_phase_dimmer.c4i"), ("module", "din_rail_8_channel_dimmer_module.c4i"), ("panel light", "panel_dimmable_light.c4i"), ("touch screen", "uidevice_ts_t4_inwall8.c4i"), ("camera", "camera.c4i"), ("load controller", "load_controller.c4i"), ("television", "tv.c4i"), ("thermostat", "thermostatV2.c4i"), ("relay", "relaysingle_relay_c4.c4i"), ("contact sensor", "contactsingle_motionsensor_c4.c4i"), ("fan", "fan_speed_controller.c4i"), ("load group", "control4_lux_load_group.c4z"), ("security panel", "securitysystem_232_dsc_powerit100.c4i")] {
        let v = r.op("add_device", json!({ "parent": a, "driver": file, "name": format!("ZZ {kind}"), "install": true })).await;
        let Some(id) = v["id"].as_i64() else { continue };
        if kind == "keypad" { layout(r, id, a).await }
        r.sweep(kind, id, true).await;
        // Everything set to something else, and a copy of that.
        if matches!(kind, "keypad" | "keypad dimmer" | "dimmer" | "panel light" | "touch screen" | "camera") {
            r.sweep(kind, id, false).await;
            if kind == "dimmer" {
                r.op("add_preset", json!({ "id": id, "name": "ZZ Movie", "level": 20 })).await;
                r.op("set_light", json!({ "id": id, "field": "CLICK_RATE_UP", "value": 750 })).await;
            }
            // The keypad part of a keypad dimmer is a row of its own.
            let part = if kind == "keypad dimmer" { r.op("item", json!({ "id": id })).await["children"][0]["id"].as_i64() } else { None };
            if let Some(p) = part {
                r.op("add_button", json!({ "id": p, "name": "ZZ Movie", "slots": 2 })).await;
                r.op("rename", json!({ "id": p, "name": "ZZ Keys" })).await;
            }
            let c = r.op("copy", json!({ "id": id, "parent": a, "name": format!("ZZ {kind} copy") })).await;
            if let Some(p) = part {
                let q = r.op("item", json!({ "id": c["id"] })).await["children"][0].clone();
                let (one, two) = (r.op("item", json!({ "id": p })).await, r.op("item", json!({ "id": q["id"] })).await);
                println!("  the keypad part \"{}\": {} and {}", q["name"], one["buttons"], two["buttons"]);
                r.check("the keypad part was copied too", q["name"] == "ZZ Keys" && one["buttons"] == two["buttons"] && one["buttons"].as_array().is_some_and(|b| !b.is_empty()));
            }
            let (one, two) = (r.op("item", json!({ "id": id })).await, r.op("item", json!({ "id": c["id"] })).await);
            println!("  {kind} copy, left out: {}", c["notes"]);
            for part in ["setup", "buttons", "presets", "light"] {
                let differs: Vec<String> = one[part].as_array().into_iter().flatten().zip(two[part].as_array().into_iter().flatten()).filter(|(x, _)| !["camera.address", "camera.username", "load.LOAD_NUMBER"].contains(&x["key"].as_str().unwrap_or(""))).filter(|(x, y)| x["value"] != y["value"] || ["name", "level", "led", "press", "on_color", "off_color", "slots", "engraving"].iter().any(|k| x[*k] != y[*k])).map(|(x, y)| format!("{} {:?}", x["key"].as_str().or(x["name"].as_str()).unwrap_or(""), ["value", "name", "level", "led", "press", "on_color", "off_color", "slots", "engraving"].iter().filter(|k| x[**k] != y[**k]).map(|k| format!("{k} {} <> {}", x[*k], y[*k])).collect::<Vec<_>>())).collect();
                r.check(&format!("{kind} copy: the same {part} ({}) {differs:?}", one[part].as_array().map_or(0, Vec::len)), differs.is_empty() && one[part].as_array().map(Vec::len) == two[part].as_array().map(Vec::len));
            }
        }
        // Undone, done again, and undone again: the history keeps the first way back.
        if kind == "television" {
            r.back(&v).await;
            r.op("add_device", json!({ "parent": a, "driver": file, "name": format!("ZZ {kind}"), "install": true })).await;
            r.back(&v).await;
            let left = r.ctx.items_fresh().await.unwrap().all().iter().filter(|n| n.name == "ZZ television").count();
            r.check("adding was undone twice", left == 0);
        }
    }
    // A driver with Lua of its own.
    let v = r.op("add_device", json!({ "parent": a, "driver": "DriverWorks_inncom_thermostat.c4i", "name": "ZZ Lua", "install": true })).await;
    if v["id"].is_i64() {
        let i = r.op("item", json!({ "id": v["id"] })).await;
        println!("  lua {}; properties {}; actions {}", i["lua"], i["properties"].as_array().map_or(0, Vec::len), i["actions"]);
        println!("  answer {}", r.op("run_lua", json!({ "id": v["id"], "code": "print('ZZ ' .. 6 * 7)" })).await);
        println!("  documentation {}", short(&r.op("driver_doc", json!({ "file": "DriverWorks_inncom_thermostat.c4i" })).await));
    }
    // An experience button: which rooms show it.
    let v = r.op("add_device", json!({ "parent": a, "driver": "uibutton.c4i", "name": "ZZ Button", "install": true })).await;
    if let Some(id) = v["id"].as_i64() {
        let of = |v: &Value| v["rooms"].as_array().into_iter().flatten().filter(|x| x["id"] == a).map(|x| format!("{} {}", x["menu"], if x["hidden"] == true { "hidden" } else { "shown" })).collect::<Vec<_>>();
        let s = r.op("shown_in", json!({ "id": id })).await;
        println!("  the button: {} rooms list it; ours: {:?}", s["rooms"].as_array().map_or(0, Vec::len), of(&s));
        if !of(&s).is_empty() {
            let v = r.op("show_in", json!({ "id": id, "rooms": [a], "hidden": false, "menu": "Watch" })).await;
            println!("  after: {:?}", of(&r.op("shown_in", json!({ "id": id })).await));
            r.back(&v).await;
            println!("  undone: {:?}", of(&r.op("shown_in", json!({ "id": id })).await));
        }
        println!("  picture {}", r.op("picture", json!({ "id": id })).await["mime"]);
        r.op("identify", json!({ "id": id })).await;
    }
}

/// A new keypad: its first buttons, moved, taken back, and what the controller says of it.
async fn layout(r: &mut Run, id: i64, a: i64) {
    let look = |v: &Value| v["buttons"].as_array().into_iter().flatten().map(|b| format!("{}+{} {} led {} press {}", b["button"], b["slots"], b["name"], b["led"], b["press"])).collect::<Vec<_>>();
    let new = r.op("raw", json!({ "id": id })).await;
    println!("  a new keypad stores: {}", new["xml"].as_str().and_then(|x| x.split("<state").nth(1)).unwrap_or("nothing").chars().take(1200).collect::<String>());
    let mut undo = vec![];
    for args in [json!({ "id": id }), json!({ "id": id, "name": "ZZ Movie", "slots": 2 }), json!({ "id": id, "kind": "up_down" })] { undo.push(r.op("add_button", args).await); }
    let item = r.op("item", json!({ "id": id })).await;
    println!("  with buttons: {:?}", look(&item));
    println!("  as the page gets it: {item}");
    let ends = c4_ctx::c4_core::decode::bindings(&r.ctx.director().await.unwrap().get_bindings().await.unwrap().root);
    println!("  its connections: {:?}", ends.iter().filter(|b| b.device_id == id).map(|b| format!("{} {}", b.binding_id, b.name)).collect::<Vec<_>>());
    let v = r.op("arrange_buttons", json!({ "id": id, "buttons": [{ "button": 0, "to": 4 }, { "button": 1, "to": 0, "slots": 3 }] })).await;
    println!("  arranged: {:?}", look(&r.op("item", json!({ "id": id })).await));
    r.back(&v).await;
    println!("  undone: {:?}", look(&r.op("item", json!({ "id": id })).await));
    // A copy of a device with everything that was set on it.
    let c = r.op("copy", json!({ "id": id, "parent": a, "name": "ZZ keypad copy" })).await;
    if c["id"].is_i64() { println!("  the copy: {:?} {}", look(&r.op("item", json!({ "id": c["id"] })).await), c["notes"]); }
    for v in undo.iter().rev() { r.back(v).await; }
    println!("  every add undone: {:?}", look(&r.op("item", json!({ "id": id })).await));
    r.op("add_button", json!({ "id": id, "kind": "rocker" })).await;
    println!("  a rocker: {:?}", look(&r.op("item", json!({ "id": id })).await));
}

async fn work(r: &mut Run, a: i64, b: i64) {
    // rooms
    for (f, v) in [("mute_when_paused", json!(true)), ("mute_when_paused", json!(false)), ("room_hidden", json!(true)), ("room_hidden", json!(false)), ("use_default_volumes", json!(true)), ("default_audio_volume", json!(33)), ("announcements_disabled", json!(true)), ("eq_hidden", json!(false))] {
        r.op("set_room", json!({ "id": a, "field": f, "value": v })).await;
    }
    r.op("rename", json!({ "id": a, "name": "ZZ Test A2" })).await;
    // a dimmer
    let d = r.op("add_device", json!({ "parent": a, "driver": "adaptive_phase_dimmer.c4i", "name": "ZZ Dimmer", "install": true })).await["id"].as_i64().unwrap_or(0);
    if d > 0 {
        let item = r.op("item", json!({ "id": d })).await;
        println!("  setup: {}", item["setup"].as_array().map_or(0, Vec::len));
        for (k, v) in [("dimmer.DIMMING_MODE", json!("3")), ("dimmer.AUTO_OFF_TIME", json!(600)), ("dimmer.PREVIOUS_ON_LEVEL_ENABLED", json!(true)), ("dimmer.BACKLIGHT_COLOR", json!("#112233")), ("dimmer.BACKLIGHT_CURVE", json!(90)),
            ("dimmer.STATUS_LED_SETTINGS/MAX_BRIGHTNESS", json!(180)), ("dimmer.BACKLIGHT_LED_SETTINGS/MIN_LUX", json!(25)), ("dimmer.HIDE_FROM_NAV", json!(true)), ("dimmer.IGNORE_ONLINE", json!(true)), ("dimmer.ENGRAVING", json!("Test")),
            ("dimmer.ENGRAVING_ALIGNMENT", json!(1)), ("dimmer.TEXT_SIZE", json!(2)), ("dimmer.FINISH", json!(1)), ("dimmer.BUTTONS_CONTROL_LOAD", json!(true)), ("dimmer.LEDS_FOLLOW_LOAD", json!(true)), ("dimmer.ROCKER_AS_KEYPAD", json!(true)), ("dimmer.ROCKER_AS_KEYPAD", json!(false)),
            ("light.light_brightness_on_mode_preset_id", json!("2")), ("light.light_brightness_on_mode_preset_id", json!("1"))] {
            let has = item["setup"].as_array().is_some_and(|s| s.iter().any(|x| x["key"] == k));
            if !has { println!("  (not stored: {k})"); continue }
            println!("  {k} = {v}"); r.op("set_setup", json!({ "id": d, "key": k, "value": v })).await;
        }
        for (f, v) in [("MIN_ON_LEVEL", 12), ("CLICK_RATE_UP", 500)] { r.op("set_light", json!({ "id": d, "field": f, "value": v })).await; }
        r.op("set_setup", json!({ "id": d, "key": "dimmer.ROCKER_AS_KEYPAD", "value": true })).await;
        let again = r.op("item", json!({ "id": d })).await;
        for b in again["buttons"].as_array().unwrap() {
            println!("  button {b}");
            for (f, v) in [("on_color", json!("#00ff00")), ("led", json!(2))] { if !b[f].is_null() { r.op("set_button", json!({ "id": d, "of": b["of"], "button": b["button"], "field": f, "value": v })).await; } }
        }
        println!("  presets {}", item["presets"]);
        if item["presets"].as_array().is_some_and(|p| !p.is_empty()) {
            let p = r.op("add_preset", json!({ "id": d, "name": "Movie", "level": 15 })).await["preset"].as_i64().unwrap_or(0);
            r.op("set_preset", json!({ "id": d, "preset": p, "level": 20 })).await;
            r.op("remove_preset", json!({ "id": d, "preset": p })).await;
        }
        let c = r.op("copy", json!({ "id": d, "parent": b, "name": "ZZ Copy" })).await;
        println!("  copy {c}");
        let c = c["id"].as_i64().unwrap_or(0);
        r.op("same_kind", json!({ "id": d })).await;
        println!("  loss {}", r.op("loss", json!({ "ids": [d, c] })).await);
        println!("  many {}", r.op("set_many", json!({ "ids": [d, c, b], "what": "light", "key": "MAX_ON_LEVEL", "value": 90 })).await);
        // order in one place, and to the end of it
        r.op("move", json!({ "ids": [c], "parent": a, "before": d })).await;
        let v = r.op("move", json!({ "id": c, "parent": a })).await;
        r.check("moved to the end of the same room", v["placed"] == true);
        // menus
        let m = r.op("room_menus", json!({ "id": a })).await;
        let lights = row(&m, "menus", "menu", &json!("Lights"));
        println!("  lights in the menu: {}; the dimmer {}; its copy {}", lights["devices"].as_array().map_or(0, Vec::len), row(lights, "devices", "id", &json!(d)), row(lights, "devices", "id", &json!(c)));
        let mb = r.op("room_menus", json!({ "id": b })).await;
        let lb = row(&mb, "menus", "menu", &json!("Lights"));
        println!("  in the other room: {}; the dimmer {}; its copy {}", lb["devices"].as_array().map_or(0, Vec::len), row(lb, "devices", "id", &json!(d)), row(lb, "devices", "id", &json!(c)));
        // Which rooms show the dimmer, hidden and shown again.
        let of = |v: &Value| v["rooms"].as_array().into_iter().flatten().map(|x| format!("{} {}", if x["id"] == a { "a" } else if x["id"] == b { "b" } else { "other" }, x["hidden"])).collect::<Vec<_>>();
        let was = of(&r.op("shown_in", json!({ "id": d })).await);
        // A new light is shown in its room on one controller and hidden there on another.
        let hide = was.iter().any(|x| x == "a false");
        let v = r.op("show_in", json!({ "id": d, "rooms": [a], "hidden": hide })).await;
        let hid = of(&r.op("shown_in", json!({ "id": d })).await);
        r.back(&v).await;
        let again = of(&r.op("shown_in", json!({ "id": d })).await);
        println!("  shown in {was:?}, hidden {hid:?}, undone {again:?}");
        r.check("hidden in a room and shown again", was == again && hid != was);
        // "Hide in the Navigator" decides over every room at once. Taken back, what was chosen there is back too.
        r.op("set_setup", json!({ "id": d, "key": "dimmer.HIDE_FROM_NAV", "value": false })).await;
        r.op("show_in", json!({ "id": d, "rooms": [b], "hidden": false })).await;
        let was = of(&r.op("shown_in", json!({ "id": d })).await);
        let v = r.op("set_setup", json!({ "id": d, "key": "dimmer.HIDE_FROM_NAV", "value": true })).await;
        let hid = of(&r.op("shown_in", json!({ "id": d })).await);
        r.back(&v).await;
        let again = of(&r.op("shown_in", json!({ "id": d })).await);
        println!("  before {was:?}, hidden {hid:?}, undone {again:?}");
        r.check("hidden from the Navigator and back", was.contains(&"a false".to_string()) && was.contains(&"b false".to_string()) && hid.iter().all(|h| h.ends_with("true")) && was == again);
        if lights["devices"].as_array().is_some_and(|l| l.iter().any(|x| x["id"] == d)) {
            r.op("set_room_menu", json!({ "id": a, "menu": "Lights", "devices": [{ "id": d, "hidden": true }] })).await;
            r.op("copy_room_menus", json!({ "id": a, "menus": ["Lights"], "rooms": [b] })).await;
        }
    }
    // a camera
    let k = r.op("add_device", json!({ "parent": a, "driver": "camera.c4i", "name": "ZZ Camera", "install": false })).await["id"].as_i64().unwrap_or(0);
    if k > 0 {
        for (f, v) in [("address", json!("192.0.2.10")), ("http_port", json!(8080)), ("rtsp_port", json!(554)), ("use_https", json!(true)), ("authentication_required", json!(true)), ("authentication_type", json!("DIGEST")), ("username", json!("viewer")), ("password", json!("example")), ("snapshot_refresh_rate", json!(30)), ("aspect_ratio", json!("4x3")), ("publicly_accessible", json!(true))] {
            println!("  camera.{f}"); let v = r.op("set_setup", json!({ "id": k, "key": format!("camera.{f}"), "value": v })).await;
            if f == "password" { println!("  password changed: {}", v["confirmed"]) }
        }
    }
    // a remote
    let s = r.op("add_device", json!({ "parent": a, "driver": "control4_sr260.c4i", "name": "ZZ Remote", "install": false })).await["id"].as_i64().unwrap_or(0);
    if s > 0 { for (f, v) in [("ButtonBehavior", json!("SelectMRU")), ("ShowDiscreteVolumeBar", json!(false))] { println!("  remote.{f}"); r.op("set_setup", json!({ "id": s, "key": format!("remote.{f}"), "value": v })).await; } }
    // a room with what is in it
    let v = r.op("copy", json!({ "id": a, "parent": a })).await;
    if let Some(id) = v["id"].as_i64() { MINE.lock().unwrap().push(id) }
    println!("  copy of a room {v}");
}

/// A driver of ours with a setting of every kind, and actions that say what reached them
/// (`every_setting`). It gets onto the controller the way a person's own driver does: from the
/// library on this computer, through the web service.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn a_setting_of_every_kind() {
    only_on_a_throwaway();
    let lib = std::env::temp_dir().join(format!("c4-every-setting-{}", std::process::id()));
    std::fs::create_dir_all(lib.join("aa/1")).unwrap();
    let mut z = zip::ZipWriter::new(std::fs::File::create(lib.join("aa/1/every_setting.c4z")).unwrap());
    for (name, text) in [("driver.xml", include_str!("every_setting/driver.xml")), ("driver.lua", include_str!("every_setting/driver.lua"))] {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    std::env::set_var("C4_DRIVER_LIBRARY", &lib);
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let a = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Test S" })).await["id"].as_i64().expect("a room");
    let run = Run { ctx: ctx.clone(), bad: vec![] };
    match tokio::spawn(async move { let mut run = run; Box::pin(settings(&mut run, a)).await; run }).await { Ok(d) => r.bad.extend(d.bad), Err(e) => r.bad.push(format!("the work stopped: {e}")) }
    r.op("remove", json!({ "id": a, "keep_copy": false })).await;
    std::fs::remove_dir_all(&lib).ok();
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}
async fn settings(r: &mut Run, a: i64) {
    let light = r.op("add_device", json!({ "parent": a, "driver": "adaptive_phase_dimmer.c4i", "name": "ZZ Lamp", "install": false })).await["id"].as_i64().unwrap_or(0);
    let v = r.op("add_device", json!({ "parent": a, "driver": "every_setting.c4z", "name": "ZZ Settings" })).await;
    let Some(id) = v["id"].as_i64() else { return };
    println!("  the driver file was {}", v["how"]);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let item = r.op("item", json!({ "id": id })).await;
    for p in item["properties"].as_array().into_iter().flatten() { println!("  {}", short(p)) }
    let p = |v: &Value, name: &str| row(v, "properties", "name", &json!(name)).clone();
    r.check("a list that the driver fills has its choices", p(&item, "Found")["options"] == json!(["None", "Den TV", "Porch TV"]));
    r.check("what the driver hides is hidden", p(&item, "Tucked Away")["hidden"] == true && p(&item, "Words")["hidden"] == false);
    r.check("the lights can be picked, with their room", p(&item, "One Light")["choices"].as_array().is_some_and(|c| c.contains(&json!({ "value": light.to_string(), "label": "ZZ Lamp (ZZ Test S)" }))));
    r.check("and the rooms", p(&item, "Rooms")["choices"].as_array().is_some_and(|c| c.contains(&json!({ "value": a.to_string(), "label": "ZZ Test S" }))));
    let vars = c4_ctx::c4_core::decode::variables(&r.ctx.director().await.unwrap().get_variables_by_device(light).await.unwrap().root);
    let var = vars.first().map(|v| (v.variable_id, v.name.clone())).unwrap_or_default();
    // Each one changed: the op reads it back, and the driver says what it was told.
    for (name, value) in [("Words", "Größe <1> & \"2\"".to_string()), ("Secret Word", "open sesame".into()), ("Choice", "Two".into()), ("Found", "Porch TV".into()), ("Whole", "-5".into()), ("Part", "1.25".into()), ("Tint", "0,128,255".into()),
        ("One Light", light.to_string()), ("Lights", light.to_string()), ("Rooms", a.to_string()), ("Follow", format!("{light},{}", var.0)), ("Page", "http://192.0.2.11/x?a=1&b=2".into()), ("Slide", "100".into()), ("Scroll", "10".into())] {
        let v = r.op("set_property", json!({ "id": id, "name": name, "value": value })).await;
        let now = r.op("item", json!({ "id": id })).await;
        let want = if name == "Secret Word" { format!("{name} = {} letters", value.len()) } else { format!("{name} = {value}") };
        r.check(&format!("{name}: the driver heard {}", p(&now, "Heard")["value"]), p(&now, "Heard")["value"] == json!(want));
        if name == "Follow" { r.check(&format!("the variable has a name: {}", p(&now, name)["shown"]), p(&now, name)["shown"] == json!(format!("{} of ZZ Lamp (ZZ Test S)", var.1))) }
        if name == "Secret Word" { r.check("a password is not shown", p(&now, name)["value"] == "" && p(&now, name)["has_value"] == true && v["undo"].is_null()); }
        else if name == "Choice" { r.back(&v).await; let was = r.op("item", json!({ "id": id })).await; r.check("undone", p(&was, name)["value"] == "One"); r.op("set_property", json!({ "id": id, "name": name, "value": value })).await; }
    }
    // What cannot be is refused before it is sent.
    for (name, value) in [("Choice", "Three"), ("Found", "Attic TV"), ("Whole", "11"), ("Whole", "1.5"), ("Part", "2"), ("Tint", "blue"), ("One Light", "987654"), ("Follow", "12"), ("Follow", "5,987654"), ("Slide", "101"), ("Scroll", "9"), ("Heard", "x")] {
        let e = Box::pin(dispatch("set_property", json!({ "id": id, "name": name, "value": value }), &r.ctx)).await;
        r.check(&format!("{name} = {value}: {}", e.as_ref().err().map_or("taken", |e| e.message.as_str())), e.is_err_and(|e| e.code == "bad_request"));
    }
    // Its actions, with a value of every kind.
    let given = json!({ "Text": "a & b", "Pick": "Right", "Number": 7, "Lamp": light.to_string(), "Tint": "1,2,3", "Watch": format!("{light},{}", var.0) });
    for (command, params, want) in [("PLAIN", Value::Null, "PLAIN".to_string()), ("VALUES", given, format!("VALUES: Lamp={light}; Number=7; Pick=Right; Text=a & b; Tint=1,2,3; Watch={light},{}", var.0)), ("SHOW", Value::Null, "SHOW".into())] {
        r.op("run_action", json!({ "id": id, "command": command, "params": params })).await;
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        let now = r.op("item", json!({ "id": id })).await;
        r.check(&format!("{command}: the driver heard {}", p(&now, "Heard")["value"]), p(&now, "Heard")["value"] == json!(want));
        if command == "SHOW" { r.check("a setting comes out of hiding", p(&now, "Tucked Away")["hidden"] == false) }
    }
    let raw = r.op("raw", json!({ "id": id })).await.to_string();
    r.check("the password stands nowhere", !raw.contains("sesame"));
    println!("  its Lua says {}", r.op("run_lua", json!({ "id": id, "code": "print(C4:GetDeviceDisplayName(C4:GetDeviceID()))" })).await["output"]);
    // A copy with the same settings, but for the password.
    let c = r.op("copy", json!({ "id": id, "parent": a, "name": "ZZ Settings 2" })).await;
    println!("  the copy: {}", c["notes"]);
    let (one, two) = (r.op("item", json!({ "id": id })).await, r.op("item", json!({ "id": c["id"] })).await);
    for name in ["Words", "Choice", "Found", "Whole", "Part", "Tint", "One Light", "Lights", "Rooms", "Follow", "Page", "Slide", "Scroll"] {
        r.check(&format!("the copy has the same {name}: {}", p(&two, name)["value"]), p(&one, name)["value"] == p(&two, name)["value"]);
    }
    // In a copy of the room it works with the copy of the light.
    let c = r.op("copy", json!({ "id": a, "parent": item["path"][3]["id"], "name": "ZZ Test S2" })).await;
    let room = r.op("item", json!({ "id": c["id"] })).await;
    let kid = |name: &str| room["children"].as_array().into_iter().flatten().find(|k| k["name"] == name).and_then(|k| k["id"].as_i64()).unwrap_or(0);
    let two = r.op("item", json!({ "id": kid("ZZ Settings") })).await;
    let lamp = kid("ZZ Lamp").to_string();
    println!("  in the copied room: {:?}; {}", ["One Light", "Lights", "Rooms", "Follow"].map(|n| p(&two, n)["value"].clone()), c["notes"]);
    r.check("the copy works with what was copied with it", p(&two, "One Light")["value"] == json!(lamp) && p(&two, "Lights")["value"] == json!(lamp) && p(&two, "Rooms")["value"] == json!(c["id"].to_string()) && p(&two, "Follow")["value"] == json!(format!("{lamp},{}", var.0)));
    r.op("remove", json!({ "id": c["id"], "keep_copy": false })).await;
}

/// Every driver file in the list `C4_FILES`: added, looked at, each setting and button written and
/// put back, and taken away again. Says which stored values no page shows.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn every_driver_file() {
    only_on_a_throwaway();
    QUIET.store(true, std::sync::atomic::Ordering::Relaxed);
    let files = std::fs::read_to_string(std::env::var("C4_FILES").expect("C4_FILES: a file with one driver file per line")).unwrap();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let room = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Every" })).await["id"].as_i64().expect("a room");
    let (mut added, mut refused) = (0, Vec::new());
    for file in files.lines().map(str::trim).filter(|f| !f.is_empty()) {
        let v = match Box::pin(dispatch("add_device", json!({ "parent": room, "driver": file, "name": "ZZ Thing", "install": std::env::var_os("C4_INSTALL").is_some() }), &ctx)).await {
            Ok(v) => v,
            Err(e) => { refused.push(format!("{file}: {}", e.message)); continue }
        };
        if v["how"] == "installed" { println!("{file}: brought {}", v["installed"]) }
        added += 1;
        let (id, before) = (v["id"].as_i64().unwrap(), r.bad.len());
        let item = r.op("item", json!({ "id": id })).await;
        // Every part of it has a page of its own.
        let mut parts = vec![(id, item.clone())];
        for c in item["children"].as_array().into_iter().flatten() { let i = c["id"].as_i64().unwrap(); parts.push((i, r.op("item", json!({ "id": i })).await)) }
        for (id, item) in &parts {
            let n = |k: &str| item[k].as_array().map_or(0, Vec::len);
            let raw = r.op("raw", json!({ "id": id })).await;
            // Values it stores that stand in no setting, button or preset.
            let known = item["setup"].to_string() + &item["buttons"].to_string() + &item["presets"].to_string() + &item["light"].to_string();
            let mut loose = std::collections::BTreeSet::new();
            fn leaves(e: &Element, out: &mut std::collections::BTreeSet<String>) { if e.children.is_empty() { if !e.text.trim().is_empty() { out.insert(format!("{}={}", e.name, e.text.trim().chars().take(24).collect::<String>())); } } else { e.children.iter().for_each(|c| leaves(c, out)) } }
            if let Some(s) = Element::parse(raw["xml"].as_str().unwrap_or("<x/>")).ok().and_then(|x| x.child("state").cloned()) {
                if s.children.is_empty() { if let Ok(x) = Element::parse(&s.text) { leaves(&x, &mut loose) } } else { leaves(&s, &mut loose) }
            }
            loose.retain(|t| !known.contains(t.split('=').next().unwrap_or("")));
            println!("{file} {id}: {} ({}), {} settings, {} buttons, {} presets, {} properties, {} actions{}", item["type"].as_str().or(item["kind"].as_str()).unwrap_or("?"), item["icon"].as_str().unwrap_or("?"), n("setup"), n("buttons"), n("presets"), n("properties"), n("actions"), if loose.is_empty() { String::new() } else { format!("; not on a page: {}", loose.into_iter().take(40).collect::<Vec<_>>().join(", ")) });
            r.sweep(file, *id, true).await;
        }
        r.back(&v).await;
        if r.bad.len() > before { println!("  ^ {} failed", r.bad.len() - before) }
    }
    r.op("remove", json!({ "id": room, "keep_copy": false })).await;
    println!("{added} drivers added; the controller refused {}:", refused.len());
    for f in &refused { println!("  {f}") }
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{} things failed: {:#?}", r.bad.len(), r.bad);
}

/// One op of your choice, or several after each other: `C4_OP='remove_button {"id":214,"button":1}; item {"id":214}'`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs C4_HOST, C4_CERT, C4_KEY and C4_OP"]
async fn an_op_of_your_choice() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let ops = std::env::var("C4_OP").expect("C4_OP");
    for one in ops.split(';').map(str::trim).filter(|o| !o.is_empty()) {
        let (op, args) = one.split_once(' ').unwrap_or((one, "{}"));
        let start = std::time::Instant::now();
        let answer = Box::pin(dispatch(op, args.parse().expect("the arguments are JSON"), &ctx)).await;
        if std::env::var_os("C4_TIMES").is_some() {
            println!("{one}: {} ms, {}", start.elapsed().as_millis(), answer.as_ref().map_or_else(|e| e.message.clone(), |v| format!("{} characters", v.to_string().len())));
            continue;
        }
        match answer {
            Ok(v) => println!("{one}\n{v:#}"),
            Err(e) => println!("{one}\n{} {}", e.code, e.message),
        }
    }
    ctx.disconnect().await;
}

/// A device announces itself on the network, is added with one op, has its address, and keeps it when
/// the address changes. The announcing is done here, inside the closed network of a test controller.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn a_device_that_announces_itself() {
    only_on_a_throwaway();
    fn say(how: &str, from: &str) {
        let text = format!("NOTIFY {how} SDDP/1.0\r\nFrom: \"{from}:1902\"\r\nHost: \"zz-live-01\"\r\nMax-Age: 1800\r\nType: \"example:relay\"\r\nPrimary-Proxy: \"contact\"\r\nProxies: \"contact,relay\"\r\nManufacturer: \"Example\"\r\nModel: \"ZZ-1\"\r\nDriver: \"control4_contactrelayextender.c4i\"\r\n\r\n");
        let s = std::net::UdpSocket::bind((from, 0)).expect("a local address");
        s.send_to(text.as_bytes(), "127.0.0.1:1902").expect("sent");
    }
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let wait = || tokio::time::sleep(std::time::Duration::from_secs(2));
    say("ALIVE", "127.0.0.9");
    wait().await;
    let one = |v: &Value| v["devices"].as_array().into_iter().flatten().find(|d| d["host"] == "zz-live-01").cloned();
    let v = r.op("discovered", json!({})).await;
    println!("  {}", one(&v).unwrap_or_default());
    let f = one(&v).unwrap_or_default();
    r.check("it is found", f["address"] == "127.0.0.9" && f["device_id"].is_null() && f["proxies"] == json!(["contact", "relay"]));
    let room = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Found" })).await["id"].as_i64().expect("a room");
    let d = r.op("add_device", json!({ "parent": room, "found": f["uuid"], "name": "ZZ Announced" })).await;
    println!("  {d}");
    r.check("it was added with the driver it names, and has its address", d["name"] == "ZZ Announced" && d["address"] == "127.0.0.9" && d["note"].is_null());
    let v = r.op("discovered", json!({})).await;
    r.check("the list knows whose it is", one(&v).is_some_and(|f| f["device_id"] == d["deviceId"]));
    let again = Box::pin(dispatch("add_device", json!({ "parent": room, "found": f["uuid"] }), &ctx)).await;
    r.check("it is not added twice", again.is_err_and(|e| e.message.contains("in the project already: ZZ Announced")));
    say("ALIVE", "127.0.0.10");
    wait().await;
    let n = r.of("connections", "network_device", json!({ "id": d["deviceId"] })).await;
    r.check(&format!("a new address is followed: {} {}", n["rows"][0]["address"], n["rows"][0]["uuid"]), n["rows"][0]["address"] == "127.0.0.10");
    // Another device of the kind cannot take over a name that is this one's own.
    let other = r.op("add_device", json!({ "parent": room, "driver": "control4_contactrelayextender.c4i", "name": "ZZ Other" })).await;
    let p = r.op("replace_plan", json!({ "id": d["id"], "with": other["id"] })).await;
    r.check(&format!("its unique name stays its own: {}", p["network"]), p["network"]["can_take"] == false);
    r.back(&other).await;
    r.back(&d).await;
    say("OFFLINE", "127.0.0.10");
    wait().await;
    let v = r.op("discovered", json!({})).await;
    r.check("it is gone from the list", one(&v).is_none());
    let late = Box::pin(dispatch("add_device", json!({ "parent": room, "found": f["uuid"] }), &ctx)).await;
    r.check("and cannot be added any more", late.is_err_and(|e| e.message.contains("does not announce itself")));
    r.op("remove", json!({ "id": room, "keep_copy": false })).await;
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}

/// Settings and buttons of these devices.
async fn pages_of(ctx: &Ctx, ids: &[i64]) -> Vec<Value> {
    let mut out = vec![];
    for id in ids { out.push(dispatch("item", json!({ "id": id }), ctx).await.map_or(Value::Null, |v| json!([id, v["name"], v["setup"], v["buttons"]]))); }
    out
}
/// Every text of a house in one list, many written at once, and the project's own style and colours for
/// what is in it already.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a controller"]
async fn what_is_engraved() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let was = r.op("project", json!({})).await["data"].clone();
    // The project gives something else than usual to new ones.
    let own = [("top_on", "00ff00"), ("top_off", "101010"), ("bottom_off", "ff0000"), ("backlight", "220000"), ("keycap_finish", "3"), ("text_size", "1"), ("text_alignment", "1")];
    let room = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Engraving" })).await["id"].as_i64().expect("a room");
    let mut ids = vec![];
    for file in ["configurable_keypad.c4i", "adaptive_phase_dimmer.c4i", "combo_dimmer.c4i"] { ids.push(added(&mut r, room, file, &format!("ZZ {file}")).await) }
    for (f, v) in own { if !was[f].is_null() { r.op("set_project", json!({ "field": f, "value": v })).await; } }
    let list = |v: &Value| v["devices"].as_array().cloned().unwrap_or_default();
    let all = list(&r.op("engraving", json!({ "id": room })).await);
    for d in &all { println!("  {d}") }
    let house = list(&r.op("engraving", json!({})).await);
    r.check(&format!("{} here, {} in the house", all.len(), house.len()), all.len() == 3 && house.len() >= 3 && all.iter().all(|d| ids.iter().any(|i| d["row"] == *i)));
    // The parts: a keypad dimmer is a light and a keypad.
    let mut mine: Vec<i64> = ids.iter().copied().chain(all.iter().filter_map(|d| d["id"].as_i64())).collect();
    mine.sort();
    mine.dedup();
    let keys = all.iter().find(|d| d["row"] == ids[0]).map(|d| d["id"].as_i64().unwrap()).unwrap_or(0);
    r.op("add_button", json!({ "id": keys, "name": "Evening", "slots": 2 })).await;
    r.op("add_button", json!({ "id": keys, "name": "All off" })).await;
    let b = r.op("item", json!({ "id": keys })).await["buttons"].clone();
    r.check(&format!("a new button starts with the colours of the project {} {}", b[0]["on_color"], b[0]["off_color"]), b[0]["on_color"] == "#00ff00" && b[0]["off_color"] == "#101010");
    let lamp = ids[1];
    let v = r.op("set_engraving", json!({ "texts": [{ "id": keys, "button": 0, "text": "Evening & | Süd" }, { "id": keys, "button": 2, "text": "[icon 5] All off" }, { "id": lamp, "text": "Reading | Lamp" }, { "id": lamp, "button": 5, "text": "Nowhere" }, { "id": keys, "button": 2, "text": "a <3" }] })).await;
    println!("  {v}");
    let texts = |all: &[Value]| all.iter().flat_map(|d| d["texts"].as_array().into_iter().flatten()).filter_map(|t| t["text"].as_str()).filter(|t| !t.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let now = texts(&list(&r.op("engraving", json!({ "id": room })).await));
    r.check(&format!("two lines, an icon, a paddle; one has no such button, one no such letter {now:?}"), now.len() == 3 && ["Evening & | Süd", "[icon 5] All off", "Reading | Lamp"].iter().all(|t| now.iter().any(|n| n == t)) && v["failed"].as_array().is_some_and(|f| f.len() == 2));
    let d = ctx.director().await.unwrap();
    let stored = d.get_item(keys).await.unwrap().root.to_xml();
    r.check("the controller keeps them the way Composer writes them", ["Evening &", "&amp;lt;icon&amp;gt;5&amp;lt;/icon&amp;gt; All off", "<icon>5</icon> All off", "&lt;icon&gt;5&lt;/icon&gt; All off"].iter().filter(|t| stored.contains(**t)).count() >= 1);
    println!("  stored: {:?}", stored.match_indices("ENGRAVING").step_by(2).map(|(i, _)| stored[i..].chars().take(90).collect::<String>()).collect::<Vec<_>>());
    r.back(&v).await;
    let now = texts(&list(&r.op("engraving", json!({ "id": room })).await));
    r.check(&format!("and blank again {now:?}"), now.is_empty());
    // A copy takes them along, lines and icons.
    let v = r.op("set_engraving", json!({ "texts": [{ "id": keys, "button": 0, "text": "Evening | Mood" }, { "id": keys, "button": 2, "text": "[icon 5]" }] })).await;
    let c = r.op("copy", json!({ "id": keys, "parent": room, "name": "ZZ engraved copy" })).await;
    let copied = r.op("item", json!({ "id": c["id"] })).await["buttons"].clone();
    r.check(&format!("a copy has the same plate {} {}", copied[0]["engraving"], copied[1]["engraving"]), copied[0]["engraving"] == "Evening | Mood" && copied[1]["engraving"] == "[icon 5]");
    r.back(&c).await;
    r.back(&v).await;
    // A rocker on the keypad dimmer, and the arrows of a Lux keypad.
    let combo = all.iter().find(|d| d["row"] == ids[2]).map(|d| d["id"].as_i64().unwrap()).unwrap_or(0);
    r.op("add_button", json!({ "id": combo, "kind": "rocker" })).await;
    // OS 3 does not keep whether one is ordered blank.
    let can = r.op("item", json!({ "id": combo })).await["buttons"].as_array().is_some_and(|b| b.iter().any(|b| b["order_blank"] == false));
    println!("  a rocker can be ordered blank: {can}");
    let blank = if can { r.op("set_button", json!({ "id": combo, "button": 0, "field": "order_blank", "value": true })).await } else { json!({ "undo": [] }) };
    let v = r.op("set_button", json!({ "id": combo, "button": 0, "field": "engraving", "value": "Fan" })).await;
    let b = r.op("item", json!({ "id": combo })).await["buttons"].clone();
    let top = b.as_array().and_then(|b| b.iter().find(|b| b["name"] == "Rocker Top Button")).cloned().unwrap_or_default();
    println!("  the rocker {top}");
    r.check("a rocker is engraved above, and then not ordered blank", top["engraving"] == "Fan" && top["order_blank"] != true && b.as_array().is_some_and(|b| b.iter().any(|b| b["name"] == "Rocker Bottom Button" && b["engraving"].is_null())));
    r.back(&v).await;
    r.back(&blank).await;
    r.op("remove_button", json!({ "id": combo, "all": true })).await;
    let lux = added(&mut r, room, "control4_lux_wired_keypad.c4z", "ZZ Lux").await;
    r.op("add_button", json!({ "id": lux, "kind": "up_down" })).await;
    let b = r.op("item", json!({ "id": lux })).await["buttons"].clone();
    r.check(&format!("Up and Down on Lux have their arrows: {} {}", b[0]["engraving"], b[1]["engraving"]), b[0]["engraving"] == "[icon 109]" && b[1]["engraving"] == "[icon 110]");
    r.op("remove", json!({ "id": lux, "keep_copy": false })).await;
    // The style and colours of the project, for the three that were there before.
    let before = pages_of(&ctx, &mine).await;
    let what = json!(["style", "leds", "backlight"]);
    let v = r.op("apply_defaults", json!({ "ids": ids, "what": what })).await;
    println!("  {v}");
    let now = list(&r.op("engraving", json!({ "id": room })).await);
    r.check("all have the finish, the size and the alignment", v["failed"] == json!([]) && now.iter().all(|d| d["style"] == json!({ "FINISH": "3", "TEXT_SIZE": "1", "ENGRAVING_ALIGNMENT": "1" })));
    let light = r.op("item", json!({ "id": lamp })).await;
    let c = |n: usize| (light["buttons"][n]["on_color"].clone(), light["buttons"][n]["off_color"].clone());
    println!("  the dimmer: {:?} {:?} {:?}, backlight {}", c(0), c(1), c(2), light["setup"].as_array().and_then(|s| s.iter().find(|s| s["key"] == "dimmer.BACKLIGHT_COLOR")).map(|s| s["value"].clone()).unwrap_or_default());
    r.check("the LEDs of the dimmer too", light["buttons"].as_array().is_some_and(|b| b.iter().any(|b| b["on_color"] == "#00ff00") && b.iter().any(|b| b["off_color"] == "#ff0000")));
    let again = r.op("apply_defaults", json!({ "ids": ids, "what": what })).await;
    r.check(&format!("nothing left to do: {again}"), again["done"] == json!([]) && again["same"].as_array().is_some_and(|s| s.len() == 3));
    r.back(&v).await;
    let after = pages_of(&ctx, &mine).await;
    for (a, b) in before.iter().zip(&after).filter(|(a, b)| a != b) { println!("  was {a}\n  is  {b}") }
    r.check("taken back, every device is as before", before == after && before.iter().all(|b| b[2].as_array().is_some_and(|s| s.len() > 3)));
    for (f, _) in own { if let Some(v) = was[f].as_str() { r.op("set_project", json!({ "field": f, "value": v })).await; } }
    let end = r.op("project", json!({})).await["data"].clone();
    r.check("and the project", end == was);
    r.op("remove", json!({ "id": room, "keep_copy": false })).await;
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}

/// Keypads number their LED choices and their icons in their own way. What is set on an ordinary one
/// says the same on a Lux one that takes its place, and the other way round.
#[tokio::test]
#[ignore]
async fn a_lux_keypad_and_an_ordinary_one_change_places() {
    only_on_a_throwaway();
    let ctx = Ctx::from_env();
    let mut r = Run { ctx: ctx.clone(), bad: vec![] };
    let floor = ctx.items().await.unwrap().of_type(4)[0].id;
    let room = r.op("add_location", json!({ "kind": "room", "parent": floor, "name": "ZZ Change" })).await["id"].as_i64().expect("a room");
    let (lux, plain) = ("control4_lux_wired_keypad.c4z", "configurable_keypad.c4i");
    let v = r.op("add_device", json!({ "driver": lux, "parent": room, "name": "ZZ First" })).await;
    if ctx.status()["director"]["version"].as_str().is_some_and(|v| v.starts_with("3.")) {
        println!("  {}", v["note"]);
        r.check("OS 3 is too old for Lux, and that is said", v["note"].as_str().is_some_and(|n| n.contains("made for OS 4.0.0 or later")));
        r.op("remove", json!({ "id": room, "keep_copy": false })).await;
        ctx.disconnect().await;
        return assert!(r.bad.is_empty(), "{:#?}", r.bad);
    }
    r.check("OS 4 is new enough", v["note"].is_null());
    let word = |b: &Value| b["led_choices"].as_array().into_iter().flatten().find(|c| c["value"] == b["led"]).and_then(|c| c["label"].as_str()).unwrap_or("").to_string();
    let face = |v: &Value| v["buttons"].as_array().cloned().unwrap_or_default().iter().map(|b| json!([b["button"], b["name"], b["slots"], b["engraving"], word(b)])).collect::<Vec<_>>();
    for (from, to, icon) in [(plain, lux, "[icon 5] On"), (lux, plain, "[icon 12]")] {
        println!("\n{from} -> {to}");
        let old = added(&mut r, room, from, "ZZ Old").await;
        for args in [json!({ "id": old, "name": "Movie" }), json!({ "id": old, "name": "Evening", "slots": 2 }), json!({ "id": old, "name": "Icons" }), json!({ "id": old, "kind": "up_down" })] { r.op("add_button", args).await; }
        // The word is as good as the number.
        r.op("set_button", json!({ "id": old, "button": 0, "field": "led", "value": "programmed" })).await;
        r.op("set_button", json!({ "id": old, "button": 1, "field": "led", "value": "Follow Connection" })).await;
        r.op("set_engraving", json!({ "texts": [{ "id": old, "button": 0, "text": "Movie" }, { "id": old, "button": 1, "text": "Evening | Mood" }, { "id": old, "button": 3, "text": icon }] })).await;
        let was = r.op("item", json!({ "id": old })).await;
        println!("  the old one {}", json!(face(&was)));
        r.op("set_setup", json!({ "id": old, "key": "*.TEXT_SIZE", "value": if from == lux { "5" } else { "1" } })).await;
        let new = added(&mut r, room, to, "ZZ New").await;
        let plan = r.op("replace_plan", json!({ "id": old, "with": new, "settings": true })).await["settings"].clone();
        println!("  the plan {plan}");
        let v = r.op("replace", json!({ "id": old, "with": new, "settings": true, "confirm": true })).await;
        println!("  taken over {}\n  left {}", v["settings"]["set"], v["settings"]["left"]);
        r.check("the plan said what would stay behind", plan["left"] == v["settings"]["left"]);
        let now = r.op("item", json!({ "id": v["id"] })).await;
        println!("  the new one {}", json!(face(&now)));
        let of = |v: &Value, n: i64| v["buttons"].as_array().into_iter().flatten().find(|b| b["button"] == n).cloned().unwrap_or_default();
        r.check("the LEDs do the same", [0, 1, 3].iter().all(|n| word(&of(&was, *n)) == word(&of(&now, *n))) && word(&of(&now, 0)) == "Programmed" && word(&of(&now, 1)) == "Follow Connection" && word(&of(&now, 3)) == "Push and release");
        r.check("names, sizes and texts are the same", [0, 1].iter().all(|n| ["name", "slots", "engraving"].iter().all(|f| of(&was, *n)[*f] == of(&now, *n)[*f])) && of(&now, 1)["engraving"] == "Evening | Mood");
        r.check("its icons are not taken for others, and that is said", of(&now, 3)["engraving"] == "" && v["settings"]["left"].to_string().contains("its icons have other numbers"));
        let arrows = if to == lux { [json!("[icon 109]"), json!("[icon 110]")] } else { [Value::Null, Value::Null] };
        let size = r.op("engraving", json!({ "id": v["id"] })).await["devices"][0]["style"]["TEXT_SIZE"].clone();
        r.check(&format!("large stays large: {size}"), size == if to == lux { "5" } else { "1" });
        r.check("Up and Down have their arrows, or come with them", [of(&now, 5)["engraving"].clone(), of(&now, 6)["engraving"].clone()] == arrows);
        let gone = r.op("item", json!({ "id": old })).await;
        r.check("the old one is as it was", face(&gone) == face(&was));
        r.back(&v).await;
        r.op("remove", json!({ "ids": [old, new], "keep_copy": false })).await;
    }
    // Every number of a list is taken, and a word that is none is refused with the list.
    let k = added(&mut r, room, lux, "ZZ Lux").await;
    r.op("add_button", json!({ "id": k, "name": "One" })).await;
    let first = r.op("item", json!({ "id": k })).await["buttons"][0].clone();
    for c in first["led_choices"].as_array().cloned().unwrap_or_default() {
        let v = r.op("set_button", json!({ "id": k, "button": 0, "field": "led", "value": c["value"] })).await;
        r.check(&format!("{} is taken", c["label"]), v["value"] == c["value"]);
    }
    let e = dispatch("set_button", json!({ "id": k, "button": 0, "field": "led", "value": "Blinking" }), &ctx).await.unwrap_err();
    r.check(&format!("refused: {}", e.message), e.message.contains("Push/Release ("));
    // Undo goes back to a number of the list only. Up has none of them.
    r.op("add_button", json!({ "id": k, "kind": "up_down" })).await;
    let v = r.op("set_button", json!({ "id": k, "button": 5, "field": "led", "value": "Programmed" })).await;
    println!("  {v}");
    let listed = first["led_choices"].as_array().is_some_and(|l| l.iter().any(|c| c["value"] == v["before"]));
    r.check("no way back to a number that the keypad refuses", listed != (v["undo"] == json!([])) && listed != v["note"].as_str().is_some_and(|n| n.contains("cannot be undone")));
    r.op("remove", json!({ "id": room, "keep_copy": false })).await;
    ctx.disconnect().await;
    assert!(r.bad.is_empty(), "{:#?}", r.bad);
}
