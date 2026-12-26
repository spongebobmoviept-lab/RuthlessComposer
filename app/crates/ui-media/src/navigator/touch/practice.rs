//! Practice: a copy of the house inside this program. A tap changes the copy and nothing else. There is no way from here to
//! the controller: this file knows neither [`area::Ops`] nor [`area::Cx`].
use super::model::{self, House, Part, Scene, Seat, Session, Sessions, changes, set};
use crate::live::Live;
use crate::navigator::Want;
use crate::navigator::room::{Library, Playing};
use area::{Value, json};
use std::collections::{HashMap, HashSet};

/// As loud as a room starts here.
const LOUD: i64 = 30;
/// One press of a volume key.
const STEP: i64 = 2;

#[derive(Default)]
pub struct Practice { pub house: House, /** Of which house, and how it was when it was copied. */ from: (u64, u64, usize), /** Something was tapped: from now on it goes its own way. */ pub touched: bool, /** Rooms where the music pauses. */ pub paused: HashSet<i64>, /** The station or album of a room. */ pub media: HashMap<i64, Playing>, /** Home screen buttons that were pressed. */ pub pressed: HashSet<i64>, next: i64 }

impl Practice {
    pub fn over(&mut self) { *self = Practice::default() }
    /// Until the first tap it shows the house as it is; later only when the house got other rooms or devices.
    pub fn follow(&mut self, live: &Live, sessions: &Sessions, scenes: &[Scene]) {
        let same = shape(live);
        if self.touched && self.from.0 == same { return }
        let now = (same, live.version, sessions.sessions.len() * 1000 + scenes.len());
        if self.from == now { return }
        *self = Practice { house: model::copy(live, sessions, scenes), from: now, next: -1, ..Practice::default() };
        // A room can play before the controller names it as a session, or without the agent that knows them.
        let rooms: Vec<(i64, i64)> = self.house.rooms.rooms.iter().filter_map(|r| Some((r.id, r.av.playing()?))).filter(|(r, _)| !self.house.sessions.sessions.iter().any(|s| s.has(*r))).collect();
        for (room, device) in rooms { self.sit(room, device, live.name(device)) }
    }
    /// The room plays along with what this source plays already, or it is the first.
    fn sit(&mut self, room: i64, device: i64, name: String) {
        let Some(r) = self.house.rooms.rooms.iter_mut().find(|r| r.id == room) else { return };
        r.av.discrete_volume = Some(true);
        if r.av.level().unwrap_or(0) == 0 { r.av.volume = Some(LOUD) }
        r.av.muted = Some(false);
        let seat = Seat { id: room, name: r.name.clone(), volume: r.av.level(), takes_number: true, muted: Some(false) };
        match self.house.sessions.sessions.iter_mut().find(|s| s.device_id == Some(device)) {
            Some(s) => { s.more.retain(|r| r.id != room); if !s.has(room) { s.rooms.push(seat) } }
            None => { self.house.sessions.sessions.push(Session { id: self.next, device_id: Some(device), device: Some(name), volume: Some(LOUD), takes_number: true, muted: Some(false), rooms: vec![seat], ..Session::default() }); self.next -= 1 }
        }
    }
    fn stand(&mut self, room: i64) {
        for s in &mut self.house.sessions.sessions { s.rooms.retain(|r| r.id != room) }
        self.house.sessions.sessions.retain(|s| !s.rooms.is_empty());
        self.paused.remove(&room);
        self.media.remove(&room);
    }
    fn quiet(&mut self, room: i64) { set(&mut self.house, (Part::Plays, room), &json!([0, 0, 0])); self.stand(room) }

    /// A tap.
    pub fn take(&mut self, w: &Want, live: &Live, library: Option<&Library>) {
        self.touched = true;
        let before = self.house.clone();
        for (k, v) in changes(w, &before) { set(&mut self.house, k, &v) }
        match w {
            Want::Do { op, args: a, .. } => self.op(op, a, &before, live, library),
            Want::Key(p) => self.key(p.room, &p.key, p.action),
            Want::Press { id, .. } => if !self.pressed.remove(id) { self.pressed.insert(*id); },
            Want::Agents { op: "session_set", args: a, .. } => {
                let id = a["session_id"].as_i64().unwrap_or(0);
                let Some(s) = self.house.sessions.sessions.iter().find(|s| s.id == id).cloned() else { return };
                let rooms: Vec<i64> = s.rooms.iter().map(|r| r.id).collect();
                match (a["room_id"].as_i64(), a["volume"].as_i64(), a["muted"].as_bool()) {
                    (Some(room), ..) if a["plays"] == true => {
                        // It left what it played before.
                        for x in &mut self.house.sessions.sessions { if x.id != id { x.rooms.retain(|r| r.id != room) } }
                        self.house.sessions.sessions.retain(|x| !x.rooms.is_empty());
                        let d = s.device_id.unwrap_or(0);
                        set(&mut self.house, (Part::Plays, room), &json!([d, 0, d]));
                        self.sit(room, d, s.device.unwrap_or_default());
                    }
                    (Some(room), ..) => { set(&mut self.house, (Part::Plays, room), &json!([0, 0, 0])); self.paused.remove(&room); self.media.remove(&room); }
                    (_, Some(v), _) => for r in rooms { self.loud(r, v) },
                    (.., Some(on)) => for r in rooms { set(&mut self.house, (Part::Muted, r), &json!(on)) },
                    _ => if let Some(up) = a["step"].as_str() { for r in rooms { self.louder(r, up == "up") } },
                }
            }
            Want::Agents { op: "sessions_off", args: a, .. } => for r in before.sessions.sessions.iter().filter(|s| Some(s.id) == a["session_id"].as_i64()).flat_map(|s| &s.rooms) { self.quiet(r.id) },
            Want::Agents { op: "scene_run", args: a, .. } => {
                let of = self.house.scenes.iter().find(|s| Some(s.scene_id) == a["scene_id"].as_i64()).map(|s| s.member_ids.clone()).unwrap_or_default();
                for l in of { self.lit(l, a["action"] == "activate") }
            }
            _ => {}
        }
        self.tell();
    }
    fn op(&mut self, op: &str, a: &Value, before: &House, live: &Live, library: Option<&Library>) {
        let id = a["id"].as_i64().or(a["room"].as_i64()).unwrap_or(0);
        match op {
            // On again at the level it had; one that never had one goes to full.
            "light" if a["level"].is_null() => self.lit(id, a["on"] == true),
            "lights_all" => for l in before.rooms.rooms.iter().filter(|r| r.id == id).flat_map(|r| &r.lights) { self.lit(l.id, a["on"] == true) },
            "shade" | "shades_all" => for o in self.house.rooms.rooms.iter_mut().flat_map(|r| &mut r.others).filter(|o| o.kind == "shade") { if let Some(t) = o.target { o.level = Some(t); (o.opening, o.closing) = (Some(false), Some(false)) } },
            "volume" => match a["step"].as_str() { Some(s) => self.louder(id, s == "up"), None => self.loud(id, a["level"].as_i64().unwrap_or(0)) },
            "select" => { let d = a["device"].as_i64().unwrap_or(0); self.stand(id); self.sit(id, d, live.name(d)) }
            "room_off" => self.quiet(id),
            "play" => {
                let Some((row, name)) = library.and_then(|l| l.find(a["kind"].as_str()?, a["id"].as_i64()?)) else { return };
                let device = row["device_id"].as_i64().unwrap_or(0);
                set(&mut self.house, (Part::Plays, id), &json!([device, if a["kind"] == "movie" || a["kind"] == "channel" { device } else { 0 }, device]));
                self.stand(id);
                self.sit(id, device, live.name(device));
                self.media.insert(id, Playing { kind: a["kind"].as_str().unwrap_or("").into(), id: a["id"].as_i64().unwrap_or(0), name: name.clone(), location: String::new() });
                if let Some(s) = self.house.sessions.sessions.iter_mut().find(|s| s.has(id)) { s.title = Some(name) }
            }
            // Every code is right here, and none is kept.
            "alarm" => if let Some(o) = self.house.rooms.rooms.iter_mut().flat_map(|r| &mut r.others).find(|o| o.id == id) {
                (o.delay, o.alarm, o.arm_failed) = (None, String::new(), String::new());
                match a["arm"].as_str() { Some(k) => { o.state = "ARMED".into(); o.armed = k.into() } None => { o.state = "DISARMED_READY".into(); o.armed.clear() } }
            },
            "fan" if a["on"] == true => if let Some(f) = self.house.rooms.rooms.iter_mut().flat_map(|r| &mut r.fans).find(|f| f.id == id) && f.speed.unwrap_or(0.0) < 1.0 { f.speed = Some(1.0) },
            _ => {}
        }
    }
    fn lit(&mut self, id: i64, on: bool) {
        if let Some(l) = self.house.rooms.rooms.iter_mut().flat_map(|r| &mut r.lights).find(|l| l.id == id) {
            l.on = Some(on);
            if l.dimmable && on && l.level.unwrap_or(0.0) < 1.0 { l.level = Some(100.0) }
        }
    }
    fn loud(&mut self, room: i64, v: i64) { set(&mut self.house, (Part::Volume, room), &json!(v.clamp(0, 100))) }
    fn louder(&mut self, room: i64, up: bool) { let now = self.house.rooms.rooms.iter().find(|r| r.id == room).and_then(|r| r.av.level()).unwrap_or(0); self.loud(room, now + if up { STEP } else { -STEP }) }
    fn key(&mut self, room: i64, key: &str, action: &str) {
        match key {
            "vol_up" | "vol_down" if action != "stop" => self.louder(room, key == "vol_up"),
            "play" => { self.paused.remove(&room); }
            "pause" | "stop" => { self.paused.insert(room); }
            _ => {}
        }
    }
    /// The sessions say about their rooms what the rooms say.
    fn tell(&mut self) {
        let House { rooms, sessions, .. } = &mut self.house;
        for s in &mut sessions.sessions {
            for r in &mut s.rooms { if let Some(x) = rooms.rooms.iter().find(|x| x.id == r.id) { (r.volume, r.muted) = (x.av.level(), x.av.muted) } }
            s.muted = Some(!s.rooms.is_empty() && s.rooms.iter().all(|r| r.muted == Some(true)));
            let all: Vec<i64> = s.rooms.iter().filter_map(|r| r.volume).collect();
            if !all.is_empty() { s.volume = Some(all.iter().sum::<i64>() / all.len() as i64) }
        }
        sessions.sessions.retain(|s| !s.rooms.is_empty());
    }
}
/// Which rooms and devices the house has, as one number.
fn shape(live: &Live) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    for r in &live.now.rooms { r.id.hash(&mut h); for i in r.lights.iter().map(|l| l.id).chain(r.climate.iter().map(|l| l.id)).chain(r.fans.iter().map(|l| l.id)).chain(r.others.iter().map(|l| l.id)) { i.hash(&mut h) } }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{Av, Light, Other, Room, Rooms};
    use std::sync::Arc;

    fn started() -> (Live, Practice) {
        let room = |id: i64, name: &str| Room { id, name: name.into(), ..Room::default() };
        let mut den = room(5, "Den");
        den.av = Av { selected: Some(9), audio: Some(9), volume: Some(20), ..Av::default() };
        den.lights = vec![Light { id: 1, on: Some(false), level: Some(0.0), dimmable: true, ..Light::default() }];
        den.others = vec![Other { id: 9, name: "Player".into(), kind: "av".into(), ..Other::default() }, Other { id: 10, name: "Tuner".into(), kind: "av".into(), ..Other::default() }, Other { id: 11, kind: "security".into(), state: "DISARMED_READY".into(), ..Other::default() }];
        let mut l = Live::default();
        l.take(&Arc::new(Rooms { rooms: vec![den, room(6, "Bath"), room(7, "Attic")], ..Rooms::default() }));
        let mut p = Practice::default();
        p.follow(&l, &Sessions::default(), &[]);
        (l, p)
    }
    fn act(op: &'static str, args: Value) -> Want { Want::Do { op, args, on: 0, done: String::new() } }
    fn seat(session: i64, room: i64, plays: bool) -> Want { Want::Agents { op: "session_set", args: json!({ "session_id": session, "room_id": room, "plays": plays }), said: String::new(), title: String::new() } }
    fn rooms(p: &Practice) -> Vec<(Option<i64>, Vec<i64>)> { p.house.sessions.sessions.iter().map(|s| (s.device_id, s.rooms.iter().map(|r| r.id).collect())).collect() }
    fn plays(p: &Practice, room: i64) -> Option<i64> { p.house.rooms.rooms.iter().find(|r| r.id == room).unwrap().av.playing() }

    #[test]
    fn rooms_join_and_leave_what_plays() {
        let (l, mut p) = started();
        assert_eq!(rooms(&p), [(Some(9), vec![5])], "what plays is a session, also when the controller names none");
        let id = p.house.sessions.sessions[0].id;
        p.take(&seat(id, 6, true), &l, None);
        assert_eq!((rooms(&p), plays(&p, 6)), (vec![(Some(9), vec![5, 6])], Some(9)));
        // The bath starts something of its own and leaves; then it comes back, and its own session is gone.
        p.take(&act("select", json!({ "room": 6, "device": 10, "kind": "listen" })), &l, None);
        assert_eq!(rooms(&p), [(Some(9), vec![5]), (Some(10), vec![6])]);
        p.take(&seat(id, 6, true), &l, None);
        assert_eq!(rooms(&p), [(Some(9), vec![5, 6])]);
        p.take(&seat(id, 5, false), &l, None);
        assert_eq!((rooms(&p), plays(&p, 5)), (vec![(Some(9), vec![6])], None));
        p.take(&act("room_off", json!({ "room": 6 })), &l, None);
        assert!(rooms(&p).is_empty());
    }
    #[test]
    fn it_is_a_house_of_its_own_after_the_first_tap() {
        let (mut l, mut p) = started();
        p.take(&act("light", json!({ "id": 1, "on": true })), &l, None);
        assert_eq!(p.house.rooms.rooms[0].lights[0].level, Some(100.0));
        assert_eq!(l.now.rooms[0].lights[0].on, Some(false), "the real one is as it was");
        l.version += 1;
        p.follow(&l, &Sessions::default(), &[]);
        assert_eq!(p.house.rooms.rooms[0].lights[0].on, Some(true));
        p.take(&act("alarm", json!({ "id": 11, "arm": "Away", "user_code": "1234" })), &l, None);
        assert_eq!(p.house.rooms.rooms[0].others[2].says().0, "Armed: Away");
        // Other rooms: another house.
        l.now.rooms.pop();
        p.follow(&l, &Sessions::default(), &[]);
        assert!(!p.touched && p.house.rooms.rooms[0].lights[0].on == Some(false));
    }
    #[test]
    fn the_volume_of_a_session_is_that_of_its_rooms() {
        let (l, mut p) = started();
        let id = p.house.sessions.sessions[0].id;
        p.take(&seat(id, 6, true), &l, None);
        p.take(&Want::Agents { op: "session_set", args: json!({ "session_id": id, "volume": 44 }), said: String::new(), title: String::new() }, &l, None);
        assert_eq!(p.house.rooms.rooms.iter().map(|r| r.av.volume).collect::<Vec<_>>()[..2], [Some(44), Some(44)]);
        p.take(&act("volume", json!({ "room": 5, "level": 20 })), &l, None);
        assert_eq!((p.house.sessions.sessions[0].volume, p.house.sessions.sessions[0].rooms[0].volume), (Some(32), Some(20)));
    }
}
