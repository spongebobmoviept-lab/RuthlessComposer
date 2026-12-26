//! What a tap asks for, as single values: "light 201: on". The same table serves both ways of the screen. Live shows the
//! values over what the house reports, until it reports them; Practice writes them into its own copy of the house.
use crate::live::{Climate, Fan, Light, Live, Other, Room, Rooms};
use crate::navigator::Want;
use area::{Value, json};
use egui::Context;
use kit::Waits;
use serde::Deserialize;
use std::collections::HashMap;

/// What plays in the house (`agents/media_sessions`).
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Sessions { /** The top of the slider for all rooms. */ pub limit: Option<i64>, pub seen: Option<bool>, pub sessions: Vec<Session> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Session { pub id: i64, pub device_id: Option<i64>, pub device: Option<String>, pub title: Option<String>, pub artist: Option<String>, pub volume: Option<i64>, pub takes_number: bool, pub muted: Option<bool>, pub rooms: Vec<Seat>, /** Who could join, as far as the controller names them. */ pub more: Vec<Seat> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Seat { pub id: i64, pub name: String, pub volume: Option<i64>, pub takes_number: bool, pub muted: Option<bool> }
impl Session {
    pub fn has(&self, room: i64) -> bool { self.rooms.iter().any(|r| r.id == room) }
    /// The title and what stands under it.
    pub fn says(&self) -> (String, String) {
        let t = |s: &Option<String>| s.as_deref().unwrap_or("").trim().to_string();
        let (title, artist, device) = (t(&self.title), t(&self.artist), t(&self.device));
        let head = [&title, &device].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_else(|| "Something".into());
        let sub: Vec<String> = [artist, device].into_iter().filter(|s| !s.is_empty() && *s != head).collect();
        (head, sub.join(", "))
    }
}
/// The lighting scenes of the house (`agents/scenes`).
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Scenes { pub scenes: Vec<Scene> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Scene { pub scene_id: i64, pub name: String, pub is_active: Option<bool>, pub member_ids: Vec<i64>, pub room_ids: Vec<i64> }

/// All that a tap can change.
#[derive(Default, Clone)]
pub struct House { pub rooms: Rooms, pub sessions: Sessions, pub scenes: Vec<Scene> }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Part { On, Level, Chroma, Kelvin, FanOn, Speed, Heat, Cool, Single, Mode, FanMode, HoldMode, /** Where a shade goes. */ Goes, Lock, Closed, Volume, Muted, /** What a room watches and listens to. */ Plays, /** The room sits in this session. */ Seat(i64), /** The sound of a whole session. */ Loud, Hush, Gone, Scene }
pub type Key = (Part, i64);

pub fn light(r: &Rooms, id: i64) -> Option<&Light> { r.rooms.iter().flat_map(|r| &r.lights).find(|l| l.id == id) }
pub fn climate(r: &Rooms, id: i64) -> Option<&Climate> { r.rooms.iter().flat_map(|r| &r.climate).find(|l| l.id == id) }
pub fn fan(r: &Rooms, id: i64) -> Option<&Fan> { r.rooms.iter().flat_map(|r| &r.fans).find(|l| l.id == id) }
pub fn other(r: &Rooms, id: i64) -> Option<&Other> { r.rooms.iter().flat_map(|r| &r.others).find(|l| l.id == id) }
fn other_mut(r: &mut Rooms, id: i64) -> Option<&mut Other> { r.rooms.iter_mut().flat_map(|r| &mut r.others).find(|l| l.id == id) }
fn room(r: &Rooms, id: i64) -> Option<&Room> { r.rooms.iter().find(|r| r.id == id) }
fn session(s: &Sessions, id: i64) -> Option<&Session> { s.sessions.iter().find(|s| s.id == id) }

/// What is so now.
pub fn get(h: &House, (part, id): Key) -> Value {
    let (r, s) = (&h.rooms, &h.sessions);
    match part {
        Part::On => json!(light(r, id).and_then(|l| l.on)),
        Part::Level => json!(light(r, id).and_then(|l| l.level).map(|v| v.round())),
        Part::Chroma => json!(light(r, id).map(|l| &l.chroma)),
        Part::Kelvin => json!(light(r, id).and_then(|l| l.kelvin).map(|v| v.round())),
        Part::FanOn => json!(fan(r, id).and_then(|f| f.on)),
        Part::Speed => json!(fan(r, id).and_then(|f| f.speed)),
        Part::Heat => json!(climate(r, id).and_then(|c| c.heat_setpoint)),
        Part::Cool => json!(climate(r, id).and_then(|c| c.cool_setpoint)),
        Part::Single => json!(climate(r, id).and_then(|c| c.single_setpoint)),
        Part::Mode => json!(climate(r, id).map(|c| &c.hvac_mode)),
        Part::FanMode => json!(climate(r, id).map(|c| &c.fan_mode)),
        Part::HoldMode => json!(climate(r, id).map(|c| &c.hold_mode)),
        Part::Goes => json!(other(r, id).and_then(|o| o.target.or(o.level)).map(|v| v.round())),
        Part::Lock => json!(other(r, id).map(|o| o.lock.to_lowercase())),
        Part::Closed => json!(other(r, id).and_then(|o| o.closed)),
        Part::Volume => json!(room(r, id).and_then(|r| r.av.volume)),
        Part::Muted => json!(room(r, id).and_then(|r| r.av.muted)),
        Part::Plays => json!(room(r, id).map(|r| [r.av.selected.unwrap_or(0), r.av.video.unwrap_or(0), r.av.audio.unwrap_or(0)])),
        Part::Seat(of) => json!(session(s, of).is_some_and(|s| s.has(id))),
        Part::Loud => json!(session(s, id).and_then(|s| s.volume)),
        Part::Hush => json!(session(s, id).and_then(|s| s.muted)),
        Part::Gone => json!(session(s, id).is_none()),
        Part::Scene => json!(h.scenes.iter().find(|s| s.scene_id == id).and_then(|s| s.is_active)),
    }
}
/// Make it so.
pub fn set(h: &mut House, (part, id): Key, v: &Value) {
    let (yes, num, text) = (v.as_bool(), v.as_f64(), v.as_str().unwrap_or("").to_string());
    let House { rooms: r, sessions: s, scenes } = h;
    let one = |s: &mut Sessions, f: &dyn Fn(&mut Session)| if let Some(x) = s.sessions.iter_mut().find(|x| x.id == id) { f(x) };
    match part {
        Part::On | Part::Level | Part::Chroma | Part::Kelvin => if let Some(l) = r.rooms.iter_mut().flat_map(|r| &mut r.lights).find(|l| l.id == id) { match part { Part::On => l.on = yes, Part::Level => l.level = num, Part::Chroma => l.chroma = text, _ => l.kelvin = num } },
        Part::FanOn | Part::Speed => if let Some(f) = r.rooms.iter_mut().flat_map(|r| &mut r.fans).find(|f| f.id == id) { if part == Part::FanOn { f.on = yes } else { f.speed = num } },
        Part::Heat | Part::Cool | Part::Single | Part::Mode | Part::FanMode | Part::HoldMode => if let Some(c) = r.rooms.iter_mut().flat_map(|r| &mut r.climate).find(|c| c.id == id) { match part { Part::Heat => c.heat_setpoint = num, Part::Cool => c.cool_setpoint = num, Part::Single => c.single_setpoint = num, Part::Mode => c.hvac_mode = text, Part::FanMode => c.fan_mode = text, _ => c.hold_mode = text } },
        Part::Goes => if let Some(o) = other_mut(r, id) { o.target = num },
        Part::Lock => if let Some(o) = other_mut(r, id) { o.lock = text; o.last.clear() },
        Part::Closed => if let Some(o) = other_mut(r, id) { o.closed = yes },
        Part::Volume | Part::Muted | Part::Plays => if let Some(r) = r.rooms.iter_mut().find(|r| r.id == id) { match part {
            Part::Volume => r.av.volume = v.as_i64(),
            Part::Muted => r.av.muted = yes,
            _ => { let n = |i: usize| v[i].as_i64(); (r.av.selected, r.av.video, r.av.audio) = (n(0), n(1), n(2)); r.av.power = Some(n(0) != Some(0)) }
        } },
        Part::Seat(of) => {
            let named = room(r, id).map(|r| Seat { id, name: r.name.clone(), volume: r.av.level(), takes_number: r.av.discrete_volume == Some(true), muted: r.av.muted });
            if let Some(x) = s.sessions.iter_mut().find(|x| x.id == of) {
                let (from, to) = if yes == Some(true) { (&mut x.more, &mut x.rooms) } else { (&mut x.rooms, &mut x.more) };
                let seat = from.iter().position(|r| r.id == id).map(|i| from.remove(i)).or(named);
                if let Some(seat) = seat && !to.iter().any(|r| r.id == id) { to.push(seat) }
            }
        }
        Part::Loud => one(s, &|x| x.volume = v.as_i64()),
        Part::Hush => one(s, &|x| x.muted = yes),
        Part::Gone => if yes == Some(true) { s.sessions.retain(|x| x.id != id) },
        Part::Scene => if let Some(x) = scenes.iter_mut().find(|s| s.scene_id == id) { x.is_active = yes },
    }
}

/// The values a tap asks for. Empty: nothing that can be told before the house answers, like one step louder.
pub fn changes(w: &Want, h: &House) -> Vec<(Key, Value)> {
    let r = &h.rooms;
    match w {
        Want::Do { op, args: a, .. } => {
            let id = a["id"].as_i64().or(a["room"].as_i64()).unwrap_or(0);
            match *op {
                "light" => match a["level"].as_f64() { Some(v) => vec![((Part::Level, id), json!(v)), ((Part::On, id), json!(v > 0.0))], None => vec![((Part::On, id), a["on"].clone())] },
                "lights_all" => room(r, id).map(|r| r.lights.iter().map(|l| ((Part::On, l.id), a["on"].clone())).collect()).unwrap_or_default(),
                "light_color" => match a["kelvin"].as_f64() { Some(k) => vec![((Part::Kelvin, id), json!(k)), ((Part::Chroma, id), json!("0.45,0.41,1"))], None => vec![((Part::Chroma, id), json!(format!("{},{},0", a["x"], a["y"])))] },
                "climate" => [("heat_setpoint", Part::Heat), ("cool_setpoint", Part::Cool), ("single_setpoint", Part::Single), ("hvac_mode", Part::Mode), ("fan_mode", Part::FanMode), ("hold_mode", Part::HoldMode)].into_iter().filter(|(k, _)| !a[*k].is_null()).map(|(k, p)| ((p, id), a[k].clone())).collect(),
                "fan" => {
                    let now = fan(r, id).and_then(|f| f.runs()).unwrap_or(0);
                    let to = a["speed"].as_i64().or(match a["step"].as_str() { Some("up") => Some(now + 1), Some("down") => Some((now - 1).max(0)), _ => None });
                    match to { Some(n) => vec![((Part::FanOn, id), json!(n > 0)), ((Part::Speed, id), json!(n as f64))], None => vec![((Part::FanOn, id), a["on"].clone())] }
                }
                "shade" => other(r, id).and_then(|o| goes(o, a)).into_iter().collect(),
                "shades_all" => room(r, id).map(|r| r.others.iter().filter(|o| o.kind == "shade").filter_map(|o| goes(o, a)).collect()).unwrap_or_default(),
                "lock" => vec![((Part::Lock, id), json!(if a["locked"] == true { "locked" } else { "unlocked" }))],
                "relay" => vec![((Part::Closed, id), json!(a["move"] == "close"))],
                "volume" => a["level"].as_i64().map(|v| ((Part::Volume, id), json!(v))).into_iter().collect(),
                "mute" => vec![((Part::Muted, id), a["on"].clone())],
                "select" => { let d = a["device"].as_i64().unwrap_or(0); vec![((Part::Plays, id), json!([d, if a["kind"] == "watch" { d } else { 0 }, d]))] }
                "room_off" => vec![((Part::Plays, id), json!([0, 0, 0]))],
                _ => vec![],
            }
        }
        Want::Key(p) if p.key == "mute" => vec![((Part::Muted, p.room), json!(!room(r, p.room).is_some_and(|r| r.av.muted == Some(true))))],
        Want::Agents { op, args: a, .. } => {
            let id = a["session_id"].as_i64().unwrap_or(0);
            match *op {
                "session_set" => match (a["room_id"].as_i64(), a["volume"].as_i64(), a["muted"].as_bool()) { (Some(room), ..) => vec![((Part::Seat(id), room), a["plays"].clone())], (_, Some(v), _) => vec![((Part::Loud, id), json!(v))], (.., Some(on)) => vec![((Part::Hush, id), json!(on))], _ => vec![] },
                "sessions_off" => vec![((Part::Gone, id), json!(true))],
                "scene_run" => vec![((Part::Scene, a["scene_id"].as_i64().unwrap_or(0)), json!(a["action"] == "activate"))],
                _ => vec![],
            }
        }
        _ => vec![],
    }
}
fn goes(o: &Other, a: &Value) -> Option<(Key, Value)> {
    let to = a["level"].as_f64().or(match a["move"].as_str() { Some("open") => Some(o.can.high.max(1.0)), Some("close") => Some(o.can.low), _ => None })?;
    Some(((Part::Goes, o.id), json!(to.round())))
}
/// Two volumes and setpoints are the same number whether they came as 30 or 30.0.
fn plain(v: Value) -> Value { match v.as_f64() { Some(n) if v.is_number() => json!(n), _ => v } }

/// What was asked of the house and is not reported yet: it is on the screen at once.
#[derive(Default)]
pub struct Asked { waits: Waits<Key, Value>, /** Each with the row it belongs to, as the program counts them. */ keys: Vec<(Key, i64)>, /** Of a change that is still being made: it stays until that says how it went. */ held: HashMap<Key, Value> }
impl Asked {
    pub fn ask(&mut self, ctx: &Context, w: &Want, h: &House) {
        let on = match w { Want::Do { on, .. } => *on, Want::Key(p) => p.room, _ => 0 };
        for (k, v) in changes(w, h) {
            let v = plain(v);
            if matches!(w, Want::Agents { .. }) { self.held.insert(k, v.clone()); }
            self.waits.ask(ctx, k, v, &plain(get(h, k)));
            self.keys.retain(|x| x.0 != k);
            self.keys.push((k, on));
        }
    }
    pub fn any(&self) -> bool { !self.keys.is_empty() }
    pub fn over(&mut self, ctx: &Context, h: &mut House) {
        let Asked { waits, keys, held } = self;
        keys.retain(|(k, _)| {
            if let Some(v) = held.get(k) { set(h, *k, v); return true }
            let v = waits.now(ctx, k, plain(get(h, *k)));
            let waiting = waits.waiting(k);
            if waiting { set(h, *k, &v) }
            waiting
        });
    }
    /// The house refused it: what it reports is shown at once.
    pub fn failed(&mut self, on: i64) { let Asked { waits, keys, .. } = self; keys.retain(|(k, o)| { if *o == on { waits.drop(k) } *o != on }) }
    /// A change that was held is done, well or not. When well, its report may still take a moment.
    pub fn done(&mut self, ctx: &Context, w: &Want, h: &House, ok: bool) {
        for (k, v) in changes(w, h) {
            // The next tap on the same thing waits behind this one, and it is what counts then.
            if self.held.get(&k).is_some_and(|x| *x != plain(v.clone())) { continue }
            self.held.remove(&k);
            if ok { self.waits.ask(ctx, k, plain(v), &plain(get(h, k))) } else { self.waits.drop(&k); self.keys.retain(|x| x.0 != k) }
        }
    }
    pub fn clear(&mut self) { *self = Asked::default() }
}
/// A copy of the house that belongs to nobody else.
pub fn copy(live: &Live, sessions: &Sessions, scenes: &[Scene]) -> House { House { rooms: live.now.clone(), sessions: sessions.clone(), scenes: scenes.to_vec() } }

#[cfg(test)]
mod tests {
    use super::*;
    fn house() -> House {
        let r = Room { id: 5, name: "Den".into(), lights: vec![Light { id: 1, on: Some(false), level: Some(0.0), dimmable: true, ..Light::default() }], ..Room::default() };
        House { rooms: Rooms { rooms: vec![r, Room { id: 6, name: "Bath".into(), ..Room::default() }], ..Rooms::default() }, sessions: Sessions { sessions: vec![Session { id: 9, rooms: vec![Seat { id: 5, name: "Den".into(), ..Seat::default() }], more: vec![Seat { id: 6, name: "Bath".into(), ..Seat::default() }], ..Session::default() }], ..Sessions::default() }, scenes: vec![] }
    }
    fn act(op: &'static str, args: Value) -> Want { Want::Do { op, args, on: 1, done: String::new() } }
    fn join(plays: bool) -> Want { Want::Agents { op: "session_set", args: json!({ "session_id": 9, "room_id": 6, "plays": plays }), said: String::new(), title: String::new() } }
    #[test]
    fn every_change_can_be_made_and_read_back() {
        let mut h = house();
        for w in [act("light", json!({ "id": 1, "level": 40 })), act("mute", json!({ "room": 5, "on": true })), act("select", json!({ "room": 5, "device": 101, "kind": "listen" })), join(true), join(false)] {
            let all = changes(&w, &h);
            assert!(!all.is_empty(), "{w:?}");
            for (k, v) in all { set(&mut h, k, &v); assert_eq!(plain(get(&h, k)), plain(v), "{k:?}") }
        }
        assert_eq!((h.sessions.sessions[0].rooms.len(), h.sessions.sessions[0].more.len()), (1, 1), "the room went back to those that can join");
    }
    #[test]
    fn what_was_asked_stands_until_it_fails() {
        let (ctx, real, mut a) = (Context::default(), house(), Asked::default());
        a.ask(&ctx, &act("light", json!({ "id": 1, "on": true })), &real);
        let mut seen = real.clone();
        a.over(&ctx, &mut seen);
        assert_eq!(light(&seen.rooms, 1).unwrap().on, Some(true));
        a.failed(1);
        let mut seen = real.clone();
        a.over(&ctx, &mut seen);
        assert_eq!((light(&seen.rooms, 1).unwrap().on, a.any()), (Some(false), false));
        // A room that joins stands there as long as the controller works on it.
        a.ask(&ctx, &join(true), &real);
        let mut seen = real.clone();
        a.over(&ctx, &mut seen);
        assert!(seen.sessions.sessions[0].has(6) && a.held.contains_key(&(Part::Seat(9), 6)));
        a.done(&ctx, &join(true), &real, false);
        let mut seen = real.clone();
        a.over(&ctx, &mut seen);
        assert!(!seen.sessions.sessions[0].has(6));
    }
}
