//! What a deleted scene, timer, macro, announcement, message, media scene, button screen, scheduled event, wake-up, guest
//! service or Daylight program was, so that Undo can make it again.
//!
//! The controller has no way back. It gives a new one the lowest free number, and while it deletes it takes every script
//! line about it out of all scripts, empties the scripts on its own events, lets go of the buttons wired to a scene and
//! drops it from the menus of the rooms. So [`keep`] writes all of that down first, and [`again`] makes the thing anew,
//! gives everything back with the new number in place of the old one, reads it back, and names what is not as it was.
//!
//! It is kept in memory only, like what a removal in System Design took (`c4_area_system`): scripts and messages hold what
//! a house is about, and nothing of it is written to a file.

use crate::extra::os3;
use crate::scenes::{changed, read_scene_element, request, scene_ids, scene_json, NO_SCENE};
use crate::state::{child_i64, Names};
use crate::{announcements, daylight, extra, media_scenes, messages, scene_file, scene_rooms, scene_toggle, scheduler, services, timers, wake};
use c4_area_programming::again::{self, driver_of, lines_about, own_event, Entry, Swap, Was};
use c4_ctx::c4_core::decode;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// A button on a connection of the scene: which of the three, and which side of it the agent is.
#[derive(Clone, Debug, PartialEq)]
struct Wire { slot: i64, agent_gives: bool, device: i64, point: i64, class: String }
#[derive(Clone)]
pub(crate) struct Kept {
    token: i64,
    system: String,
    family: String,
    agent: i64,
    was: i64,
    name: String,
    /// The arguments of the op that makes one, with everything it had.
    make: Value,
    scripts: Vec<Was>,
    wires: Vec<Wire>,
    /// Scenes that went to this one on a second press.
    toggles: Vec<(i64, String)>,
    /// The scenes every room showed and hid.
    menus: Vec<(i64, Vec<i64>, Vec<i64>)>,
    /// What will not come back, known before it is deleted.
    lost: Vec<String>,
}
static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
/// The undo list is longer, and says so when one is too old.
const MOST: usize = 100;
/// The controller takes script lines out a moment after it answered. What is given back before that can go again.
const SETTLE: Duration = Duration::from_millis(600);

fn system(ctx: &Ctx) -> String { ctx.project_key() }
fn kind(family: &str) -> &str { family.split(':').next().unwrap_or("") }
fn room_of(family: &str) -> i64 { family.split_once(':').and_then(|f| f.1.parse().ok()).unwrap_or(0) }

/// Write down what is about to be deleted. Never stops a delete: what cannot be read is named in its answer.
pub(crate) async fn keep(ctx: &Ctx, family: &str, agent: i64, was: i64, name: &str, make: Value, mut lost: Vec<String>) -> Kept {
    static NEXT: AtomicI64 = AtomicI64::new(1);
    let scripts = match again::all(ctx).await {
        Ok(all) => all.into_iter().filter(|s| s.device == agent && own_event(family, s.event, was, was).is_some() || lines_about(&s.script, agent, was, family) > 0).collect(),
        Err(e) => { lost.push(format!("The scripts about {name} could not be read ({}), so they do not come back.", e.message)); vec![] }
    };
    let mut k = Kept { token: NEXT.fetch_add(1, Ordering::Relaxed), system: system(ctx), family: family.into(), agent, was, name: name.into(), make, scripts, wires: vec![], toggles: vec![], menus: vec![], lost };
    if family == "scene" {
        match wires(ctx, agent, was).await { Ok(w) => k.wires = w, Err(e) => k.lost.push(format!("The buttons wired to {name} could not be read ({}): wire them again.", e.message)) }
        // Each scene is asked: the stored list can be from a moment ago, and then a second press would be lost in silence.
        match entries(ctx, "scene").await {
            Ok(all) => for (id, other) in all.into_iter().filter(|e| e.0 != was) {
                match read_scene_element(ctx, agent, id).await {
                    Ok(e) => if child_i64(&e, "toggle_id") == Some(was) { k.toggles.push((id, other)) },
                    Err(e) => k.lost.push(format!("Whether the second press of {other} goes to {name} could not be read ({}).", e.message)),
                }
            },
            Err(e) => k.lost.push(format!("The scenes that go to {name} on a second press could not be read ({}).", e.message)),
        }
        match scene_rooms::menus(ctx).await { Ok(m) => k.menus = m, Err(e) => k.lost.push(format!("Which rooms show {name} could not be read ({}).", e.message)) }
    }
    k
}
impl Kept {
    /// It is deleted: Undo can bring it back from now on. Puts that into the answer, what will not come back, and what the
    /// controller took along.
    pub(crate) async fn answer(self, ctx: &Ctx, mut out: Value) -> Value {
        let names = Names::load(ctx).await.unwrap_or_default();
        let on = |d: i64| if d == crate::variables::VARIABLES_DEVICE { "Variables".to_string() } else { names.label(d) };
        let mut took: Vec<String> = self.scripts.iter().map(|s| if s.device == self.agent && own_event(&self.family, s.event, self.was, self.was).is_some() { format!("its own script (event {})", s.event) } else { let n = lines_about(&s.script, self.agent, self.was, &self.family); format!("{n} {} in a script of {} (event {})", if n == 1 { "line" } else { "lines" }, on(s.device), s.event) }).collect();
        if self.family == "message:email" { took.retain(|t| t.starts_with("its own")) }
        took.extend(self.wires.iter().map(|w| format!("the wire to {}", on(w.device))));
        out["took"] = json!(took);
        out["name"] = json!(self.name);
        out["not_back"] = json!(self.lost);
        out["undo"] = json!([{ "op": "entry_back", "args": { "what": self.token, "family": self.family, "was": self.was, "name": self.name } }]);
        let mut l = KEPT.lock().unwrap();
        if l.len() >= MOST { l.remove(0); }
        l.push(self);
        out
    }
}

async fn wires(ctx: &Ctx, agent: i64, scene: i64) -> AreaResult<Vec<Wire>> {
    let r = ctx.director().await?.get_bindings_by_device(agent).await?.check()?;
    Ok(decode::bindings(&r.root).iter().filter(|b| (3 * scene + 1..=3 * scene + 3).contains(&b.binding_id)).flat_map(|b| b.bound.iter().map(|o| Wire {
        slot: b.binding_id - 3 * scene, agent_gives: b.provider, device: o.device_id, point: o.binding_id,
        class: o.classes.first().cloned().or_else(|| b.classes.first().map(|c| c.class.clone())).unwrap_or_default(),
    }).collect::<Vec<_>>()).collect())
}
/// Everything of this kind there is: number and name.
async fn entries(ctx: &Ctx, family: &str) -> AreaResult<Vec<(i64, String)>> {
    let pairs = |v: &Value, list: &str| -> Vec<(i64, String)> { v[list].as_array().into_iter().flatten().filter_map(|x| Some((x["id"].as_i64()?, x["name"].as_str()?.to_string()))).collect() };
    Ok(match kind(family) {
        "scene" => scene_ids(&request(ctx, crate::state::find_agent(ctx, "lighting").await?, "GET_SCENE_LIST", &[]).await?),
        "timer" => pairs(&timers::list(ctx).await?, "timers"),
        "macro" => pairs(&extra::macros(ctx).await?, "macros"),
        "announcement" => pairs(&announcements::list(ctx, false).await?, "announcements"),
        "media_scene" => pairs(&media_scenes::list(ctx).await?, "scenes"),
        "schedule" => scheduler::names(ctx).await?,
        "wake" => wake::list(ctx).await?["wakes"].as_array().into_iter().flatten().filter_map(|w| Some((w["id"].as_i64()?, w["room"].as_str()?.to_string()))).collect(),
        "service" => pairs(&services::list(ctx).await?, "services"),
        "daylight" => daylight::names(ctx).await?,
        "message" => pairs(&messages::list(ctx, &Args::new(json!({ "kind": if family.ends_with("email") { "email" } else { "push" } }))).await?, "messages"),
        _ => { let mut v = extra::button_screens(ctx).await?; v["screens"].as_array_mut().into_iter().for_each(|s| s.retain(|s| s["room_id"] == room_of(family))); pairs(&v, "screens") }
    })
}
/// The numbers of items in what is made: the new ones, and without those that are not in the project any more.
async fn follow(ctx: &Ctx, k: &Kept, swap: &Swap, not_back: &mut Vec<String>) -> AreaResult<Value> {
    let items = ctx.items().await?;
    let mut make = k.make.clone();
    for (list, key) in [("members", "device_id"), ("rooms", "id"), ("screens", "id"), ("speakers", "id"), ("attachments", "owner")] {
        let Some(all) = make[list].as_array_mut() else { continue };
        all.retain_mut(|x| {
            let Some(old) = x[key].as_i64() else { return true };
            x[key] = json!(swap.item(old));
            let there = items.by_id(swap.item(old)).is_some();
            if !there { not_back.push(format!("{}: {} is not in the project any more.", k.name, x["name"].as_str().map_or_else(|| format!("item {old}"), str::to_string))) }
            there
        });
    }
    if let Some(old) = make["room_id"].as_i64() { make["room_id"] = json!(swap.item(old)) }
    // Lights, shades, sources and buttons that stand alone; 0 is all of them, or none.
    for key in ["light_id", "shade_id", "source_id", "button_id"] { if let Some(old) = make[key].as_i64().filter(|n| *n > 0) { make[key] = json!(swap.item(old)) } }
    if let Some(all) = make["devices"].as_array_mut() {
        all.retain_mut(|d| {
            let Some(old) = d.as_i64() else { return false };
            *d = json!(swap.item(old));
            let there = items.by_id(swap.item(old)).is_some();
            if !there { not_back.push(format!("{}: item {old} is not in the project any more.", k.name)) }
            there
        });
    }
    Ok(make)
}
async fn make(ctx: &Ctx, k: &Kept, make: &Value, swap: &Swap, not_back: &mut Vec<String>) -> AreaResult<i64> {
    let a = Args::new(make.clone());
    let r = match kind(&k.family) {
        "scene" => {
            let mut s = make.clone();
            // The scene of a second press, by the number it has now.
            if let Some(t) = make["toggle_id"].as_i64() {
                let now = swap.entries.iter().find(|e| e.family == "scene" && e.was == t && t != k.was).map_or(t, |e| e.is);
                match entries(ctx, "scene").await?.into_iter().find(|e| e.0 == now) { Some(e) => s["toggle"] = json!(e.1), None => not_back.push(format!("{}: the scene of its second press is not there any more.", k.name)) }
            }
            if s["off_toggle"] == true && os3(ctx) { not_back.push(format!("{}: a second press does nothing yet. OS 3 does not turn the lights off by itself.", k.name)) }
            let id = scene_file::again(ctx, &k.name, &s).await?;
            Ok(json!({ "id": id }))
        }
        "timer" => timers::add(ctx, &a).await,
        "macro" => extra::macro_add(ctx, &a).await,
        "announcement" => announcements::save(ctx, &a).await,
        "media_scene" => media_scenes::save(ctx, &a).await,
        "message" => messages::save(ctx, &a).await,
        "schedule" => scheduler::save(ctx, &a).await.map(|v| json!({ "id": v["entry"]["event_id"] })),
        "wake" => {
            let v = wake::save(ctx, &a).await?;
            if let Some(on) = make["on"].as_bool() { if let Err(e) = wake::switch(ctx, &Args::new(json!({ "id": v["id"], "on": on }))).await { not_back.push(format!("{}: whether it is switched on: {}", k.name, e.message)) } }
            Ok(v)
        }
        "service" => {
            let v = services::save(ctx, &a).await?;
            if let Some(id) = v["id"].as_i64() { if let Err(e) = services::stand(ctx, &make["order"], k.was, id).await { not_back.push(format!("The place of {} in the menu: {}", k.name, e.message)) } }
            Ok(v)
        }
        "daylight" => daylight::save(ctx, &a).await,
        _ => extra::button_screen_add(ctx, &a).await,
    };
    r?["id"].as_i64().ok_or_else(|| AreaError::not_confirmed(format!("The controller did not say which number {} has now.", k.name)))
}

/// `entry_back`: make it again and give it back what was about it.
pub async fn again(ctx: &Ctx, args: &Args) -> AreaResult {
    let token = args.i64("what")?;
    // Taken out while it is made, so that it is never made twice at once; looked for and taken in one go, because others come
    // and go in this list too.
    let k = {
        let mut list = KEPT.lock().unwrap();
        let Some(at) = list.iter().position(|k| k.token == token) else {
            return Err(AreaError::conflict("This cannot be taken back: it was put back already, the program was started again since, or too much was deleted after it."));
        };
        if list[at].system != system(ctx) { return Err(AreaError::conflict("This was deleted from another project than the one that is open now, so it is not put back here.")) }
        list.remove(at)
    };
    let part = driver_of(&k.family).unwrap_or("");
    let mut swap = Swap::of(ctx, args.get("moved")).await?;
    let mut not_back = k.lost.clone();
    let before: HashSet<i64> = match entries(ctx, &k.family).await { Ok(l) => l.into_iter().map(|e| e.0).collect(), Err(e) => { KEPT.lock().unwrap().push(k); return Err(e) } };
    let want = follow(ctx, &k, &swap, &mut not_back).await?;
    let new = match Box::pin(make(ctx, &k, &want, &swap, &mut not_back)).await {
        Ok(id) => id,
        Err(e) => match entries(ctx, &k.family).await.unwrap_or_default().into_iter().find(|n| n.1 == k.name && !before.contains(&n.0)) {
            // It was made, but not everything was taken.
            Some((id, _)) => { not_back.push(format!("{} is not in every setting what it was: {}", k.name, e.message)); id }
            None => { KEPT.lock().unwrap().push(k); return Err(e) }
        },
    };
    let agent = extra::find(ctx, part, &k.name).await?;
    // Its lines name the agent by the number that had then. Its own number wins over what else had it.
    swap.entries.retain(|e| !(e.family == k.family && e.was == k.was));
    if agent != k.agent { swap.items.insert(k.agent, agent); for e in &mut swap.entries { if e.agent == agent { e.agent = k.agent } } }
    swap.entries.push(Entry { family: k.family.clone(), agent: k.agent, was: k.was, is: new });
    let names = Names::load(ctx).await?;

    for w in &k.wires { if let Err(e) = wire(ctx, agent, new, w, &swap).await { not_back.push(format!("The wire between {} and {}: {}", names.label(swap.item(w.device)), k.name, e.message)) } }
    ctx.invalidate("connections:");
    for (scene, name) in &k.toggles {
        let id = swap.entries.iter().find(|e| e.family == "scene" && e.was == *scene).map_or(*scene, |e| e.is);
        if let Err(e) = scene_toggle::set(ctx, &Args::new(json!({ "scene_id": id, "to": new }))).await { not_back.push(format!("The second press of {name} does not go to {} again: {}", k.name, e.message)) }
    }
    let scene = |s: i64| swap.entries.iter().find(|e| e.family == "scene" && e.was == s).map_or(s, |e| e.is);
    for (room, on, off) in &k.menus {
        let room = swap.item(*room);
        if names.name(room).is_none() { continue }
        let (on, off): (Vec<i64>, Vec<i64>) = (on.iter().map(|s| scene(*s)).collect(), off.iter().map(|s| scene(*s)).collect());
        if let Err(e) = scene_rooms::stand(ctx, room, &on, &off, new).await { not_back.push(format!("The place of {} in the menu of {}: {}", k.name, names.label(room), e.message)) }
    }
    let scripts = Box::pin(scripts(ctx, &k, &swap, &names, &mut not_back)).await;
    changed(ctx);
    let undo = match kind(&k.family) {
        "scene" => json!([{ "op": "scene_delete", "args": { "scene_id": new } }]),
        "timer" => json!([{ "op": "timer_delete", "args": { "id": new } }]),
        "macro" => json!([{ "op": "macro_delete", "args": { "id": new } }]),
        "announcement" => json!([{ "op": "announcement_remove", "args": { "id": new } }]),
        "media_scene" => json!([{ "op": "media_scene_remove", "args": { "id": new } }]),
        "message" => json!([{ "op": "message_remove", "args": { "kind": want["kind"], "id": new } }]),
        "schedule" => json!([{ "op": "schedule_delete", "args": { "event_id": new } }]),
        family @ ("wake" | "service" | "daylight") => json!([{ "op": format!("{family}_remove"), "args": { "id": new } }]),
        _ => json!([{ "op": "button_screen_remove", "args": { "room_id": want["room_id"], "id": new } }]),
    };
    let mut out = json!({ "id": new, "name": k.name, "scripts": scripts, "not_back": not_back, "renumbered": [{ "family": k.family, "was": k.was, "is": new }], "undo": undo });
    if k.family == "scene" { out["scene_id"] = json!(new) }
    Ok(out)
}

/// Every script as it was, and read again once the controller has had its moment. Answers how many are.
async fn scripts(ctx: &Ctx, k: &Kept, swap: &Swap, names: &Names, not_back: &mut Vec<String>) -> usize {
    if k.scripts.is_empty() { return 0 }
    let mut why: Vec<String> = vec![String::new(); k.scripts.len()];
    for turn in 0..3 {
        if turn > 0 { tokio::time::sleep(SETTLE).await }
        let now = match again::all(ctx).await { Ok(a) => a, Err(e) => { why.iter_mut().for_each(|w| *w = e.message.clone()); break } };
        let mut left = 0;
        for (w, why) in k.scripts.iter().zip(&mut why) {
            let to = swap.place(w.device, w.event);
            let is = now.iter().find(|n| (n.device, n.event) == to);
            if again::as_before(w, is, swap).unwrap_or(false) { why.clear(); continue }
            left += 1;
            *why = "it is not as it was".into();
            // The last look only looks.
            if turn < 2 { if let Err(e) = again::give_back(ctx, w, to, swap).await { *why = e.message } }
        }
        if left == 0 && turn > 0 { break }
    }
    let on = |d: i64| if d == crate::variables::VARIABLES_DEVICE { "Variables".to_string() } else { names.label(d) };
    for (w, why) in k.scripts.iter().zip(&why).filter(|x| !x.1.is_empty()) {
        let (d, e) = swap.place(w.device, w.event);
        not_back.push(format!("The script of {} (event {e}): {why}", if d == k.agent { k.name.clone() } else { on(d) }));
    }
    why.iter().filter(|w| w.is_empty()).count()
}

async fn wire(ctx: &Ctx, agent: i64, scene: i64, w: &Wire, swap: &Swap) -> AreaResult<()> {
    let now = Wire { device: swap.item(w.device), ..w.clone() };
    if wires(ctx, agent, scene).await?.contains(&now) { return Ok(()) }
    let d = ctx.director().await?;
    let there = decode::bindings(&d.get_bindings_by_device(now.device).await?.check()?.root);
    let Some(point) = there.iter().find(|b| (b.device_id, b.binding_id) == (now.device, now.point)) else { return Err(AreaError::not_found("that button is not there any more.")) };
    // A provider can have several, an input has one.
    if !point.provider && !point.bound.is_empty() { return Err(AreaError::conflict("something else was wired to it since, which stays.")) }
    let mine = (agent, 3 * scene + now.slot);
    let ((p, pb), (c, cb)) = if now.agent_gives { (mine, (now.device, now.point)) } else { ((now.device, now.point), mine) };
    d.add_binding(p, pb, c, cb, &now.class).await?.check()?;
    if wires(ctx, agent, scene).await?.contains(&now) { Ok(()) } else { Err(AreaError::not_confirmed("the controller took it, and still it is not there.")) }
}

// ------------------------------------------------------------------ what each of them was

/// A lighting scene, whole.
pub(crate) async fn scene(ctx: &Ctx, agent: i64, id: i64) -> AreaResult<(String, Value)> {
    let e = read_scene_element(ctx, agent, id).await?;
    let mut s = scene_json(&e, &Names::load(ctx).await?);
    if child_i64(&e, "toggle_id").is_none_or(|t| t == NO_SCENE) { s["toggle_id"] = Value::Null }
    Ok((s["name"].as_str().unwrap_or("").to_string(), s))
}
