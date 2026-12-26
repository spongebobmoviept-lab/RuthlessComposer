//! The first page of a room, the other rooms, and everything that plays: sources, stations, Now Playing.
use super::board::{Board, Custom, Page, Tone};
use super::glass::{self, H, HEAD, W};
use super::model::{self, Part};
use crate::live::{self, Room};
use crate::navigator::menus::{Entry, Menu};
use crate::navigator::room::turn_off;
use crate::navigator::{NOW_PLAYING, SESSIONS, Source, Want, remote};
use area::{Value, json};
use egui::{Align2, Color32, CornerRadius, Rect, Ui, pos2, vec2};
use kit::Icon;
use std::time::{Duration, Instant};

/// How large a tile of the first page is, and where the pages of tiles end.
const TILE: f32 = 164.0;
const ACROSS: usize = 5;
const DOWN: usize = 3;
/// Where the bar with what plays begins.
pub const BAR: f32 = 578.0;
/// Longer than this is holding a volume key, not pressing it.
const HOLD: Duration = Duration::from_millis(400);
/// What is on no page of this program: said where it is tapped.
const REAL_ONLY: &str = "only works on the real screen: this program cannot press it yet.";

#[derive(Clone, Debug)]
pub enum Go { Page(Page), Light(i64, bool), Watch(i64), Listen(i64), Press(i64, String, Vec<Value>), Say(String) }
pub struct Tile { pub id: String, pub icon: Icon, pub ink: Color32, pub name: String, pub sub: String, pub on: bool, pub go: Go }

impl<'a> Board<'a> {
    fn menu(&self, key: &str) -> Option<&'a Menu> { self.f.menus?.menus.iter().find(|m| m.key == key).filter(|m| !m.unmade) }
    /// The devices a menu of this room shows, in its order. A menu that is not known shows what the room has itself.
    pub fn shown(&self, key: &str) -> Vec<Entry> {
        if let Some(m) = self.menu(key) { return m.devices.iter().filter(|d| !d.hidden).cloned().collect() }
        // Not while they are still read: then something hidden would stand there for a moment.
        let Some(r) = self.room().filter(|_| !self.f.reading) else { return vec![] };
        let e = |id: i64, name: &str, kind: &str, proxy: &str| Entry { id, name: name.into(), kind: kind.into(), proxy: proxy.into(), ..Entry::default() };
        let of = |kinds: &[&str]| r.others.iter().filter(|o| kinds.contains(&o.kind.as_str()) && (o.kind != "security" || !o.state.is_empty())).map(|o| e(o.id, &o.name, &o.kind, &o.proxy)).collect::<Vec<_>>();
        match key {
            "lights" => r.lights.iter().map(|l| e(l.id, &l.name, "light", "light_v2")).collect(),
            "comfort" => r.climate.iter().filter(|_| !r.temp_hidden).map(|c| e(c.id, &c.name, "thermostat", "thermostatV2")).chain(r.fans.iter().map(|f| e(f.id, &f.name, "fan", "fan"))).collect(),
            "shades" => of(&["shade"]),
            "security" => of(&["security"]),
            "cameras" => of(&["camera"]),
            "locks" => of(&["lock", "relay", "sensor"]),
            "scenes" => self.h.scenes.iter().filter(|s| s.room_ids.contains(&r.id)).map(|s| e(s.scene_id, &s.name, "scene", "")).collect(),
            _ => vec![],
        }
    }
    pub fn sources(&self, watch: bool) -> Vec<&'a Source> { self.f.sources.map(|s| if watch { &s.watch } else { &s.listen }).into_iter().flatten().filter(|s| !s.hidden).collect() }
    /// The own entries of the two menus, as far as this room shows them.
    fn own(&self, watch: bool, id: i64) -> bool { self.f.sources.is_some_and(|s| if watch { &s.watch_own } else { &s.listen_own }.iter().any(|o| o.id == id)) }
    /// The experience buttons that stand in a menu of this room. The real screen has them there, not on its first page.
    pub fn buttons(&self, menu: &str) -> Vec<Tile> { self.shown(menu).iter().filter(|d| d.kind == "button").map(|d| self.button(d.id, &d.name)).collect() }
    /// One of them. A tap is what programming calls "Select".
    pub fn button(&self, id: i64, name: &str) -> Tile {
        let call = json!({ "device_id": id, "command": "Select", "confirm": true });
        Tile { id: format!("button:{id}"), icon: Icon::Target, ink: self.s.ink(), name: name.into(), sub: String::new(), on: self.f.pressed.contains(&id), go: Go::Press(id, name.into(), vec![call]) }
    }
    pub fn customs(&self) -> Vec<&'a Custom> { self.f.custom.into_iter().flat_map(|c| &c.screens).filter(|s| (s.room_id == 0 || s.room_id == self.f.id) && !s.buttons.is_empty()).collect() }

    /// What this room has on its first page: the favorites its people picked, then everything its menus show.
    pub fn tiles(&self) -> Vec<Tile> {
        let Some(r) = self.room() else { return vec![] };
        let (s, rooms) = (self.s, &self.h.rooms);
        let t = |id: &str, icon: Icon, ink: Color32, name: &str, sub: String, on: bool, p: Page| Tile { id: format!("home:{id}"), icon, ink, name: name.into(), sub, on, go: Go::Page(p) };
        let mut out = Vec::new();
        let playing = r.av.playing();
        for (watch, id, icon, ink, name, p) in [(true, "watch", Icon::Tv, glass::WATCH, "Watch", Page::Watch), (false, "listen", Icon::Music, glass::LISTEN, "Listen", Page::Listen)] {
            let own = self.f.sources.is_some_and(|s| !if watch { &s.watch_own } else { &s.listen_own }.is_empty());
            if self.sources(watch).is_empty() && !own && self.buttons(id).is_empty() { continue }
            let now = playing.filter(|_| (r.av.video.unwrap_or(0) > 0) == watch);
            out.push(t(id, icon, ink, name, now.map(|d| self.live.name(d)).unwrap_or_default(), now.is_some(), p));
        }
        let lights = self.shown("lights");
        if !lights.is_empty() {
            let on = lights.iter().filter(|l| model::light(rooms, l.id).is_some_and(|l| l.on == Some(true))).count();
            out.push(t("lights", Icon::Light, glass::LIGHTING, "Lighting", if on > 0 { format!("{on} on") } else { "All off".into() }, on > 0, Page::Lights));
        } else if !self.shown("scenes").is_empty() { out.push(t("lights", Icon::Scene, glass::LIGHTING, "Lighting Scenes", String::new(), false, Page::Scenes)) }
        let comfort = self.shown("comfort");
        if !comfort.is_empty() {
            let warm = comfort.iter().filter_map(|d| model::climate(rooms, d.id)).find_map(|c| c.reading().map(|v| live::degrees(v, &c.scale)));
            out.push(t("comfort", Icon::Thermostat, glass::HEAT, "Comfort", warm.unwrap_or_default(), false, Page::Comfort));
        }
        let shades = self.shown("shades");
        if !shades.is_empty() {
            let open = shades.iter().filter(|d| model::other(rooms, d.id).is_some_and(|o| goes(o) > o.can.low)).count();
            out.push(t("shades", Icon::Blinds, glass::SHADES, "Shades", if open > 0 { format!("{open} open") } else { "All closed".into() }, open > 0, Page::Shades));
        }
        let alarm: Vec<Entry> = self.shown("security").into_iter().filter(|d| d.kind != "menu").collect();
        if !alarm.is_empty() { out.push(t("security", Icon::Security, glass::ALARM, "Security", alarm.iter().find_map(|d| model::other(rooms, d.id)).map(|o| o.says().0).unwrap_or_default(), false, Page::Security)) }
        let locks = self.shown("locks");
        if !locks.is_empty() {
            let open = locks.iter().filter(|d| model::other(rooms, d.id).is_some_and(|o| o.open_now())).count();
            out.push(t("locks", if open > 0 { Icon::Unlock } else { Icon::Lock }, Color32::from_rgb(120, 214, 198), "Locks & Sensors", if open > 0 { format!("{open} open") } else { String::new() }, open > 0, Page::Locks));
        }
        if !self.shown("cameras").is_empty() { out.push(t("cameras", Icon::Camera, Color32::from_rgb(170, 190, 220), "Cameras", String::new(), false, Page::Cameras)) }
        if !self.customs().is_empty() { out.push(t("custom", Icon::Grid, s.ink(), "Custom Buttons", String::new(), false, Page::Buttons)) }
        self.favorites(out)
    }
    /// The favorites stand first. One that is a whole menu moves that tile to the front.
    fn favorites(&self, mut all: Vec<Tile>) -> Vec<Tile> {
        let mut first = Vec::new();
        for f in self.f.favorites.into_iter().flat_map(|f| &f.favorites) {
            let parts: Vec<&str> = f.path.trim_matches('/').split('/').collect();
            let last = parts.last().copied().unwrap_or("").to_lowercase();
            let key = match last.as_str() { "watch" => "watch", "listen" => "listen", "lighting" | "lights" => "lights", "comfort" | "thermostats" => "comfort", "shades" | "blinds" => "shades", "security" => "security", "cameras" => "cameras", "locks" => "locks", _ => "" };
            if !key.is_empty() { if let Some(i) = all.iter().position(|t| t.id == format!("home:{key}")) { first.push(all.remove(i)) } continue }
            let item = parts.iter().rev().find_map(|p| p.parse::<i64>().ok());
            let (icon, ink, sub, on, go) = match item.and_then(|id| self.thing(id)) { Some(x) => x, None => (Icon::Star, self.s.ink(), "Favorite".into(), false, Go::Say(format!("{} {REAL_ONLY}", f.name))) };
            if first.iter().any(|t: &Tile| t.id == format!("home:favorite:{}", f.path)) { continue }
            first.push(Tile { id: format!("home:favorite:{}", f.path), icon, ink, name: f.name.clone(), sub, on, go })
        }
        first.extend(all);
        first
    }
    /// A favorite that is one device: how it is, and what a tap does.
    fn thing(&self, id: i64) -> Option<(Icon, Color32, String, bool, Go)> {
        let rooms = &self.h.rooms;
        if let Some(l) = model::light(rooms, id) { let on = l.on == Some(true); return Some((Icon::Light, glass::LIGHTING, if on { "On" } else { "Off" }.into(), on, Go::Light(id, !on))) }
        if let Some(c) = model::climate(rooms, id) { return Some((Icon::Thermostat, glass::HEAT, c.reading().map(|v| live::degrees(v, &c.scale)).unwrap_or_default(), false, Go::Page(Page::Climate(id)))) }
        for watch in [true, false] { if let Some(s) = self.sources(watch).into_iter().find(|s| s.id == id) { return Some((live::icon(&s.kind, &s.proxy), if watch { glass::WATCH } else { glass::LISTEN }, String::new(), self.room().is_some_and(|r| r.av.playing() == Some(id)), if watch { Go::Watch(id) } else { Go::Listen(id) })) } }
        if let Some(d) = self.f.menus.into_iter().flat_map(|m| &m.menus).flat_map(|m| &m.devices).find(|d| d.id == id && d.kind == "button") { let t = self.button(id, &d.name); return Some((t.icon, t.ink, String::new(), t.on, t.go)) }
        let o = model::other(rooms, id)?;
        let page = match o.kind.as_str() { "shade" => Page::Shades, "lock" | "relay" | "sensor" => Page::Locks, "security" => Page::Alarm(id), "camera" => Page::Camera(id, o.name.clone()), _ => return None };
        Some((live::icon(&o.kind, &o.proxy), self.s.ink(), o.says().0, false, Go::Page(page)))
    }
    pub fn follow(&mut self, go: Go) {
        match go {
            Go::Page(p) => self.hand.go(p),
            Go::Light(id, on) => self.act("light", json!({ "id": id, "on": on }), id),
            Go::Watch(id) => self.select(id, true),
            Go::Listen(id) => self.select(id, false),
            Go::Press(id, name, calls) => { if self.f.practice { self.hand.say(format!("{name}: what it does is programmed in the house.")) } self.wants.push(Want::Press { id, name, calls }) }
            Go::Say(text) => self.hand.say(text),
        }
    }
    /// The room plays it, and the page of what plays opens.
    fn select(&mut self, device: i64, watch: bool) {
        self.wants.push(remote::select(self.f.id, device, watch));
        if self.free() { self.hand.go(Page::Playing) }
        let service = self.sources(watch).iter().any(|s| s.id == device && s.proxy == "media_service");
        if service { let name = self.live.name(device); self.hand.say(format!("{name} is on. Its own lists of music open on the real screen only.")) }
    }

    pub fn home(&mut self, ui: &mut Ui) {
        let (s, f) = (self.s, self.f);
        let Some(r) = self.room() else { self.note(ui, Icon::Room, "No room is open", "Pick a room at the left.", None); return };
        // The name of the room is the way to the other rooms.
        let g = ui.painter().layout_job(crate::clip(&r.name, s.strong(28.0), s.ink(), 480.0 * s.k));
        let at = Rect::from_min_size(s.p(14.0, 7.0), vec2(g.size().x + 64.0 * s.k, 48.0 * s.k));
        let h = self.hit(ui, "nav:rooms", "Change Rooms", at, None, true);
        if h.over || h.focus { ui.painter().rect_filled(at, s.round(if s.os4 { 24.0 } else { 0.0 }), Color32::from_white_alpha(if h.down { 60 } else { 30 })); }
        ui.painter().galley(pos2(at.left() + 16.0 * s.k, at.center().y - g.size().y / 2.0), g.clone(), s.ink());
        Icon::Collapse.paint(ui.painter(), pos2(at.left() + g.size().x + 36.0 * s.k, at.center().y + 1.0), 17.0 * s.k, glass::DIM);
        if h.tapped() { self.hand.go(Page::Rooms) }
        self.clock(ui);
        let many = self.sessions().sessions.len();
        if many > 0 {
            let at = s.p(842.0, HEAD / 2.0);
            if self.round(ui, "nav:sessions", "Sessions", Icon::Speaker, s.ink(), at, 25.0, None, true, true).tapped() { self.hand.go(Page::Sessions) }
            let dot = at + vec2(15.0, -14.0) * s.k;
            ui.painter().circle_filled(dot, 10.0 * s.k, glass::FOCUS);
            glass::text(ui.painter(), dot, Align2::CENTER_CENTER, &many.to_string(), s.strong(13.0), Color32::WHITE, 20.0 * s.k);
        }

        if f.trouble { glass::text(ui.painter(), s.p(600.0, HEAD / 2.0), Align2::CENTER_CENTER, "Not all of its menus could be read", s.font(16.0), glass::PRACTICE, 330.0 * s.k); }

        let tiles = self.tiles();
        if tiles.is_empty() {
            if f.reading { self.note(ui, Icon::Pending, "Reading the room", "Its menus are on their way.", None); }
            else { self.note(ui, Icon::Room, "Nothing stands here yet", "The menus of this room show nothing. Give it lights, music or shades, then they stand here as on the real screen.", None); }
            return self.bar(ui);
        }
        let per = ACROSS * DOWN;
        let sheets = tiles.len().div_ceil(per);
        self.hand.sheet = self.hand.sheet.min(sheets - 1);
        // "Show me" turns to the page that has it.
        if let Some(i) = self.hand.guide.as_ref().and_then(|g| tiles.iter().position(|t| g.points_at(&t.id))) { self.hand.sheet = i / per }
        let here: Vec<Tile> = tiles.into_iter().skip(self.hand.sheet * per).take(per).collect();
        let (cols, gap) = (match here.len() { n @ 1..=4 => n, 5 | 6 if sheets == 1 => 3, 7 | 8 if sheets == 1 => 4, _ => ACROSS }, s.gap());
        let rows = here.len().div_ceil(cols);
        let side = if sheets == 1 && rows < 3 { TILE + 26.0 } else { TILE - if s.os4 { 6.0 } else { 0.0 } };
        let left = (W - cols as f32 * side - (cols - 1) as f32 * gap) / 2.0;
        let top = if sheets > 1 { HEAD + 6.0 } else { HEAD + (BAR - HEAD - rows as f32 * side - (rows - 1) as f32 * gap) / 2.0 };
        for (i, t) in here.into_iter().enumerate() {
            let at = s.cell(left + (i % cols) as f32 * (side + gap), top + (i / cols) as f32 * (side + gap), side, side);
            if self.tile(ui, &t.id, at, t.icon, t.ink, &t.name, &t.sub, t.on, true) { self.follow(t.go) }
        }
        if sheets > 1 {
            for (way, id, name, icon, x) in [(-1i32, "nav:before", "Page before", Icon::Left, 40.0), (1, "nav:next", "Next page", Icon::Right, W - 40.0)] {
                let to = self.hand.sheet as i32 + way;
                if (0..sheets as i32).contains(&to) && self.round(ui, id, name, icon, s.ink(), s.p(x, (HEAD + BAR) / 2.0), 28.0, None, true, true).tapped() { self.hand.sheet = to as usize }
            }
            for i in 0..sheets { ui.painter().circle_filled(s.p(W / 2.0 + (i as f32 - (sheets - 1) as f32 / 2.0) * 20.0, BAR - 8.0), 4.0 * s.k, Color32::from_white_alpha(if i == self.hand.sheet { 230 } else { 80 })); }
        }
        self.bar(ui);
    }

    /// Mute, quieter, the level, louder: for the room that is open.
    pub fn volume(&mut self, ui: &mut Ui, r: &Room, x: f32, y: f32, wide: f32) {
        let (s, free) = (self.s, self.free());
        let muted = r.av.muted == Some(true);
        if self.round(ui, "volume:mute", if muted { "Unmute" } else { "Mute" }, if muted { Icon::Mute } else { Icon::Speaker }, if muted { glass::HEAT } else { s.ink() }, s.p(x + 25.0, y), 25.0, Some(muted), free, true).tapped() { self.press(r.id, "mute", "Mute", "pulse") }
        let ends = [("vol_down", "Volume down", Icon::Remove, x + 82.0), ("vol_up", "Volume up", Icon::Add, x + wide - 25.0)];
        for (key, name, icon, x) in ends { let h = self.round(ui, &format!("volume:{key}"), name, icon, s.ink(), s.p(x, y), 25.0, None, free, false); self.held(ui, h, r.id, key, name) }
        let (from, to) = (x + 122.0, x + wide - 65.0);
        match r.av.level() {
            Some(v) if to - from > 150.0 => {
                let key = (Part::Volume, r.id);
                let shown = self.level(key, v as f32);
                let bar = s.r(from, y - 9.0, to - from - 56.0, 18.0);
                if r.av.discrete_volume == Some(true) { if let Some(v) = self.slide(ui, "volume:level", "Volume", key, bar, v as f32, 100.0, glass::FOCUS, free) { self.act("volume", json!({ "room": r.id, "level": v }), -r.id) } }
                else { glass::pill(ui.painter(), &s, bar, shown / 100.0, glass::DIM, false, false) }
                glass::text(ui.painter(), s.p(to - 4.0, y), Align2::RIGHT_CENTER, &format!("{shown:.0}"), s.strong(20.0), s.ink(), 54.0 * s.k);
            }
            Some(v) => { glass::text(ui.painter(), s.p((from + to) / 2.0, y), Align2::CENTER_CENTER, &v.to_string(), s.strong(20.0), s.ink(), 60.0 * s.k); }
            None => { glass::text(ui.painter(), s.p((from + to) / 2.0, y), Align2::CENTER_CENTER, if to - from > 150.0 { "This room reports no volume" } else { "--" }, s.font(17.0), glass::DIM, (to - from) * s.k); }
        }
    }
    /// A key that goes on while it is held, as on the remotes: start, and stop when it is let go.
    fn held(&mut self, ui: &Ui, h: super::board::Hit, room: i64, key: &'static str, name: &str) {
        if h.down {
            match &mut self.hand.hold {
                Some(d) if d.key == key => if !d.going && d.since.elapsed() >= HOLD { d.going = true; self.press(room, key, name, "start") } else if !d.going { ui.ctx().request_repaint_after(Duration::from_millis(40)) },
                _ => { self.hand.hold = Some(super::board::Hold { room, key, since: Instant::now(), going: false }); ui.ctx().request_repaint_after(HOLD) }
            }
            return;
        }
        // Held keys are let go in `touch.rs`, wherever the finger is by then.
        if self.hand.hold.as_ref().is_some_and(|d| d.key == key && !d.going) { let on = self.hand.hold.take().is_some() && (h.tapped() || h.resp.contains_pointer()); if on { self.press(room, key, name, "pulse") } }
        else if h.tapped() && self.hand.hold.is_none() { self.press(room, key, name, "pulse") }
    }
    /// What this room plays, on every page of it.
    pub fn bar(&mut self, ui: &mut Ui) {
        let (s, free) = (self.s, self.free());
        let Some((r, d)) = self.room().and_then(|r| Some((r, r.av.playing()?))) else { return };
        let all = s.r(if s.os4 { 14.0 } else { 0.0 }, BAR, W - if s.os4 { 28.0 } else { 0.0 }, H - BAR - if s.os4 { 8.0 } else { 0.0 });
        ui.painter().rect_filled(all, s.corner(), if s.os4 { Color32::from_black_alpha(170) } else { Color32::from_rgba_unmultiplied(16, 20, 34, 205) });
        let y = (BAR + H - if s.os4 { 8.0 } else { 0.0 }) / 2.0;
        let (title, sub) = self.playing(r, d);
        let part = Rect::from_min_max(all.min, pos2(s.p(560.0, 0.0).x, all.bottom()));
        let h = self.hit(ui, "bar:playing", "Now Playing", part, None, true);
        if h.over || h.focus { ui.painter().rect_filled(part, s.corner(), Color32::from_white_alpha(16)); }
        let (icon, ink) = self.face(r, d);
        glass::art(ui.painter(), &s, Rect::from_center_size(s.p(44.0, y), vec2(46.0, 46.0) * s.k), icon, ink);
        let g = glass::text(ui.painter(), s.p(82.0, y - 10.0), Align2::LEFT_CENTER, &title, s.strong(19.0), s.ink(), 450.0 * s.k);
        glass::text(ui.painter(), pos2(g.left(), s.p(0.0, y + 13.0).y), Align2::LEFT_CENTER, &sub, s.font(15.5), glass::DIM, 450.0 * s.k);
        if h.tapped() { self.hand.go(Page::Playing) }
        self.volume(ui, r, 580.0, y, 330.0);
        if self.round(ui, "bar:off", "Room Off", Icon::Power, Color32::from_rgb(240, 110, 104), s.p(W - 44.0, y), 25.0, None, free, false).tapped() { self.wants.push(turn_off(r)) }
    }
    /// What it is called, and where it comes from.
    pub fn playing(&self, r: &Room, device: i64) -> (String, String) {
        let name = self.live.name(device);
        let at = self.sessions().sessions.iter().find(|x| x.has(r.id));
        let (title, sub) = at.map(|x| x.says()).unwrap_or_default();
        let title = if title.is_empty() || title == "Something" { self.f.media.as_ref().map(|m| m.name.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| name.clone()) } else { title };
        let others = at.map_or(0, |x| x.rooms.len().saturating_sub(1));
        let mut sub = if sub.is_empty() && title != name { name } else { sub };
        if self.f.paused { sub = "Paused".into() }
        if others > 0 { sub = [sub, format!("also in {others} other room{}", if others == 1 { "" } else { "s" })].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ") }
        (title, if sub.is_empty() { "Now playing".into() } else { sub })
    }
    fn face(&self, r: &Room, device: i64) -> (Icon, Color32) {
        let video = r.av.video.unwrap_or(0) > 0;
        let s = self.sources(true).into_iter().chain(self.sources(false)).find(|s| s.id == device);
        (s.map_or(if video { Icon::Tv } else { Icon::Music }, |s| live::icon(&s.kind, &s.proxy)), if video { glass::WATCH } else { glass::LISTEN })
    }

    /// Every room that is not hidden, floor by floor.
    pub fn rooms(&mut self, ui: &mut Ui) {
        self.head(ui, "Rooms");
        let mut floors: Vec<(String, Vec<&'a Room>)> = Vec::new();
        for r in self.h.rooms.rooms.iter().filter(|r| !r.hidden || r.id == self.f.id) {
            let f = r.floor.clone().unwrap_or_default();
            match floors.iter_mut().find(|x| x.0 == f) { Some(x) => x.1.push(r), None => floors.push((f, vec![r])) }
        }
        let s = self.s;
        let (many, gap) = (floors.len() > 1, s.gap() + 3.0);
        let wide = (W - 48.0 - 2.0 * gap) / 3.0;
        let high: f32 = floors.iter().map(|f| f.1.len().div_ceil(3) as f32 * (76.0 + gap) + if many { 46.0 } else { 6.0 }).sum::<f32>() + 16.0;
        let id = self.f.id;
        self.list(ui, "rooms", s.r(0.0, HEAD, W, H - HEAD), high, |b, ui, at| {
            let mut y = 0.0;
            for (floor, rooms) in floors {
                if many { glass::text(ui.painter(), at.p(28.0, y + 26.0), Align2::LEFT_CENTER, if floor.is_empty() { "Rooms" } else { &floor }, at.strong(17.0), glass::DIM, 600.0 * at.k); y += 46.0 } else { y += 6.0 }
                for (i, r) in rooms.iter().enumerate() {
                    let on = r.av.playing().map(|d| b.live.name(d));
                    let lights = match r.lights_on() { 0 => String::new(), 1 => "1 light on".into(), n => format!("{n} lights on") };
                    let sub = [on.clone().unwrap_or_default(), lights].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
                    let c = at.r(24.0 + (i % 3) as f32 * (wide + gap), y + (i / 3) as f32 * (76.0 + gap), wide, 76.0);
                    if b.cell(ui, &format!("room:{}", r.id), c, if on.is_some() { Icon::Music } else { Icon::Room }, if on.is_some() { glass::LISTEN } else { b.s.ink() }, &r.name, &sub, r.id == id, true) {
                        b.hand.home();
                        if r.id != id { b.wants.push(Want::Aim(r.id)) }
                    }
                }
                y += rooms.len().div_ceil(3) as f32 * (76.0 + gap);
            }
        });
    }
    /// A flat field with an icon, a name and a line under it.
    #[allow(clippy::too_many_arguments)]
    pub fn cell(&mut self, ui: &mut Ui, id: &str, r: Rect, icon: Icon, ink: Color32, name: &str, sub: &str, on: bool, able: bool) -> bool {
        let s = self.s;
        let h = self.hit(ui, id, name, r, Some(on), able);
        let p = ui.painter();
        p.rect_filled(r, s.corner(), if able { s.plate(h.over, h.down) } else { Color32::from_white_alpha(12) });
        if on && s.os4 { p.rect_stroke(r, s.corner(), egui::Stroke::new((2.0 * s.k).max(1.2), glass::FOCUS), egui::StrokeKind::Inside); } else if on { p.rect_filled(Rect::from_min_size(r.min, vec2(5.0 * s.k, r.height())), CornerRadius::ZERO, glass::FOCUS); }
        let white = if able { s.ink() } else { glass::DIM.gamma_multiply(0.7) };
        let ink = if able { ink } else { white };
        if on { icon.paint_filled(p, pos2(r.left() + 38.0 * s.k, r.center().y), 30.0 * s.k, ink) } else { icon.paint(p, pos2(r.left() + 38.0 * s.k, r.center().y), 30.0 * s.k, ink) }
        let x = r.left() + 72.0 * s.k;
        let wide = r.right() - x - 10.0 * s.k;
        if sub.is_empty() { glass::text(p, pos2(x, r.center().y), Align2::LEFT_CENTER, name, s.font(20.0), white, wide); }
        else {
            glass::text(p, pos2(x, r.center().y - 11.0 * s.k), Align2::LEFT_CENTER, name, s.font(20.0), white, wide);
            glass::text(p, pos2(x, r.center().y + 14.0 * s.k), Align2::LEFT_CENTER, sub, s.font(15.5), glass::DIM, wide);
        }
        if h.focus { p.rect_stroke(r, s.corner(), egui::Stroke::new((2.0 * s.k).max(1.5), glass::FOCUS), egui::StrokeKind::Inside); }
        h.tapped()
    }

    /// Tiles in rows from the left, as many as there are.
    pub fn grid(&mut self, ui: &mut Ui, id: &str, end: f32, tiles: Vec<Tile>) {
        let (s, gap) = (self.s, self.s.gap());
        let side = (W - 48.0 - 5.0 * gap) / 6.0;
        let high = tiles.len().div_ceil(6) as f32 * (side + gap) + 14.0;
        self.list(ui, id, s.r(0.0, HEAD, W, end - HEAD), high, |b, ui, at| for (i, t) in tiles.into_iter().enumerate() {
            let r = at.cell(24.0 + (i % 6) as f32 * (side + gap), 4.0 + (i / 6) as f32 * (side + gap), side, side);
            if b.tile(ui, &t.id, r, t.icon, t.ink, &t.name, &t.sub, t.on, true) { b.follow(t.go) }
        });
    }
    /// Where a list ends: above the bar, when something plays.
    pub fn end(&self) -> f32 { if self.room().is_some_and(|r| r.av.playing().is_some()) { BAR } else { H } }

    /// Watch or Listen: its sources, then the lists of the room.
    pub fn choose(&mut self, ui: &mut Ui, watch: bool) {
        self.head(ui, if watch { "Watch" } else { "Listen" });
        let Some(r) = self.room() else { return };
        let ink = if watch { glass::WATCH } else { glass::LISTEN };
        let now = r.av.playing().and(if watch { r.av.video } else { r.av.audio }).filter(|d| *d > 0);
        let mut out = Vec::new();
        if self.own(watch, NOW_PLAYING) { out.push(Tile { id: "own:playing".into(), icon: Icon::Play, ink, name: "Now Playing".into(), sub: r.av.playing().map(|d| self.live.name(d)).unwrap_or_default(), on: false, go: Go::Page(Page::Playing) }) }
        if self.own(watch, SESSIONS) { out.push(Tile { id: "own:sessions".into(), icon: Icon::Speaker, ink, name: "Sessions".into(), sub: "Whole house".into(), on: false, go: Go::Page(Page::Sessions) }) }
        for s in self.sources(watch) { out.push(Tile { id: format!("source:{}", s.id), icon: live::icon(&s.kind, &s.proxy), ink, name: s.name.clone(), sub: String::new(), on: now == Some(s.id), go: if watch { Go::Watch(s.id) } else { Go::Listen(s.id) } }) }
        out.extend(self.buttons(if watch { "watch" } else { "listen" }));
        for shelf in self.f.library.into_iter().flat_map(|l| &l.lists).filter(|l| !l.rows.is_empty()) {
            let (icon, here) = match shelf.kind() { "channel" => (Icon::Satellite, watch), "movie" => (Icon::Film, watch), "station" => (Icon::Tuner, !watch), _ => (Icon::Album, !watch) };
            if here { out.push(Tile { id: format!("shelf:{}", shelf.key), icon, ink, name: shelf.label.clone(), sub: shelf.rows.len().to_string(), on: false, go: Go::Page(Page::Shelf(shelf.key.clone())) }) }
        }
        let end = self.end();
        if out.is_empty() {
            if self.f.sources.is_none() { self.note(ui, Icon::Pending, "Reading the menu", "", None); } else { self.note(ui, if watch { Icon::Tv } else { Icon::Music }, "Nothing here", "This room has nothing to show in this menu.", None); }
        } else { self.grid(ui, "sources", end, out) }
        self.bar(ui);
    }
    /// The channels, stations, albums or movies that can be picked by name.
    pub fn shelf(&mut self, ui: &mut Ui, key: &str) {
        let Some(shelf) = self.f.library.and_then(|l| l.lists.iter().find(|s| s.key == key)) else { self.head(ui, "List"); self.note(ui, Icon::Pending, "Reading the list", "", None); return };
        self.head(ui, &shelf.label);
        let (s, gap, kind) = (self.s, self.s.gap() + 3.0, shelf.kind());
        let wide = (W - 48.0 - gap) / 2.0;
        let word = |e: &Value, k: &str| match &e[k] { Value::String(s) => s.trim().to_string(), Value::Number(n) => n.to_string(), _ => String::new() };
        let mut rows: Vec<(i64, String, String)> = shelf.rows.iter().map(|e| { let t = word(e, "title"); let sub = if matches!(kind, "channel" | "station") { word(e, "location") } else { word(e, "artist") }; (word(e, "id").parse().unwrap_or(0), if t.is_empty() { word(e, "name") } else { t }, sub) }).collect();
        rows.sort_by(|a, b| { let k = |r: &(i64, String, String)| (if matches!(kind, "channel" | "station") { r.2.parse::<f64>().unwrap_or(f64::MAX) } else { 0.0 }, r.1.to_lowercase()); k(a).partial_cmp(&k(b)).unwrap_or(std::cmp::Ordering::Equal) });
        let (icon, ink) = match kind { "channel" => (Icon::Satellite, glass::WATCH), "movie" => (Icon::Film, glass::WATCH), "station" => (Icon::Tuner, glass::LISTEN), _ => (Icon::Album, glass::LISTEN) };
        let (room, end) = (self.f.id, self.end());
        let now = self.f.media.clone().filter(|m| m.kind == kind).map(|m| m.id);
        self.list(ui, key, s.r(0.0, HEAD, W, end - HEAD), rows.len().div_ceil(2) as f32 * (72.0 + gap) + 14.0, |b, ui, at| for (i, (id, name, sub)) in rows.iter().enumerate() {
            let r = at.r(24.0 + (i % 2) as f32 * (wide + gap), 4.0 + (i / 2) as f32 * (72.0 + gap), wide, 72.0);
            if b.cell(ui, &format!("play:{kind}:{id}"), r, icon, ink, name, sub, now == Some(*id), true) { b.act("play", json!({ "room": room, "kind": kind, "id": id }), room); if b.free() { b.hand.go(Page::Playing) } }
        });
        self.bar(ui);
    }

    /// What plays here: the picture at the left, everything that works it at the right.
    pub fn now(&mut self, ui: &mut Ui) {
        self.head(ui, "Now Playing");
        let (s, free) = (self.s, self.free());
        let Some(r) = self.room() else { return };
        let Some(d) = r.av.playing() else {
            let many = self.sessions().sessions.len();
            let text = match many { 0 => "Pick something under Watch or Listen.".to_string(), 1 => "Something plays in another room. This room can join it.".into(), n => format!("{n} things play in other rooms. This room can join one of them.") };
            if self.note(ui, Icon::Music, "Nothing plays in this room", &text, (many > 0).then_some(("playing:sessions", "Sessions"))) { self.hand.go(Page::Sessions) }
            return;
        };
        let video = r.av.video.unwrap_or(0) > 0;
        let (icon, ink) = self.face(r, d);
        glass::art(ui.painter(), &s, s.r(28.0, 82.0, 340.0, 340.0), icon, ink);
        let (title, sub) = self.playing(r, d);
        let p = ui.painter().clone();
        glass::text(&p, s.p(28.0, 456.0), Align2::LEFT_CENTER, &title, s.strong(25.0), s.ink(), 340.0 * s.k);
        let mut two = egui::text::LayoutJob::simple(sub, s.font(17.0), glass::DIM, 340.0 * s.k);
        two.wrap.max_rows = 2;
        p.galley(s.p(28.0, 477.0), p.layout_job(two), glass::DIM);

        // The keys: what the remotes send, too. Whether it plays or pauses the controller does not tell, so both are there.
        let mid = 696.0;
        let send = |b: &mut Self, ui: &mut Ui, id: &str, name: &str, icon: Icon, x: f32, y: f32, half: f32, on: bool| if b.round(ui, &format!("key:{id}"), name, icon, b.s.ink(), s.p(x, y), half, on.then_some(true), free, false).tapped() { b.press(r.id, id, name, "pulse") };
        let (going, paused) = (self.f.practice && !self.f.paused, self.f.practice && self.f.paused);
        let low = if video {
            for (id, name, icon, x, y) in [("up", "Up", Icon::Up, mid, 116.0), ("down", "Down", Icon::Down, mid, 264.0), ("left", "Left", Icon::Left, mid - 84.0, 190.0), ("right", "Right", Icon::Right, mid + 84.0, 190.0)] { send(self, ui, id, name, icon, x, y, 34.0, false) }
            if self.key(ui, "key:select", "OK", "OK", Icon::None, s.r(mid - 40.0, 162.0, 80.0, 56.0), Tone::Plain, free) { self.press(r.id, "select", "Select", "pulse") }
            for (i, (id, word)) in [("menu", "Menu"), ("guide", "Guide"), ("info", "Info"), ("cancel", "Back")].into_iter().enumerate() {
                let at = s.r(if i % 2 == 0 { 424.0 } else { 848.0 }, if i < 2 { 104.0 } else { 220.0 }, 120.0, 52.0);
                if self.key(ui, &format!("key:{id}"), &format!("{word} key"), word, Icon::None, at, Tone::Plain, free) { self.press(r.id, id, word, "pulse") }
            }
            350.0
        } else { 220.0 };
        send(self, ui, "skip_back", "Previous", Icon::Previous, mid - 176.0, low, 34.0, false);
        send(self, ui, "play", "Play", Icon::Play, mid - 60.0, low, 46.0, going);
        send(self, ui, "pause", "Pause", Icon::Pause, mid + 60.0, low, 46.0, paused);
        send(self, ui, "skip_forward", "Next", Icon::Next, mid + 176.0, low, 34.0, false);
        if video { for (id, name, word, x) in [("rewind", "Rewind", "<<", 424.0), ("forward", "Fast Forward", ">>", 908.0)] { if self.key(ui, &format!("key:{id}"), name, word, Icon::None, s.r(x, low - 26.0, 60.0, 52.0), Tone::Plain, free) { self.press(r.id, id, name, "pulse") } } }
        self.volume(ui, r, 420.0, if video { 462.0 } else { 370.0 }, 560.0);
        let y = 552.0;
        let seat = self.sessions().sessions.iter().find(|x| x.has(r.id)).map(|x| (x.id, x.rooms.len()));
        let word = match seat { Some((_, n)) if n > 1 => format!("Add rooms ({n})"), _ => "Add rooms".into() };
        if self.key(ui, "playing:rooms", "Add rooms", &word, Icon::Room, s.r(28.0, y, 210.0, 60.0), Tone::Plain, true) { self.hand.go(match seat { Some((id, _)) => Page::Seats(id), None => Page::Sessions }) }
        if self.key(ui, "playing:sessions", "Sessions", "Sessions", Icon::Speaker, s.r(252.0, y, 190.0, 60.0), Tone::Plain, true) { self.hand.go(Page::Sessions) }
        if self.key(ui, "playing:off", "Room Off", "Room Off", Icon::Power, s.r(786.0, y, 210.0, 60.0), Tone::Danger, free) { self.wants.push(turn_off(r)) }
    }
    /// The buttons of the Custom Buttons agent for this room.
    pub fn custom(&mut self, ui: &mut Ui) {
        self.head(ui, "Custom Buttons");
        let (pressed, agent) = (self.f.pressed, self.f.custom.map_or(0, |c| c.agent_id));
        let calls = |id: i64| ["PRESS_BUTTON", "RELEASE_BUTTON"].map(|c| json!({ "device_id": agent, "command": c, "params": [{ "name": "ID", "value": id, "type": "INTEGER" }], "confirm": true })).to_vec();
        let out: Vec<Tile> = self.customs().into_iter().flat_map(|c| c.buttons.iter().map(move |b| Tile { id: format!("custom:{}", b.id), icon: Icon::Target, ink: glass::SILVER, name: b.name.clone(), sub: c.name.clone(), on: pressed.contains(&b.id), go: Go::Press(b.id, b.name.clone(), calls(b.id)) })).collect();
        let end = self.end();
        self.grid(ui, "custom", end, out);
        self.bar(ui);
    }
}
/// Where a shade is, or where it goes now.
pub fn goes(o: &live::Other) -> f64 { o.target.or(o.level).unwrap_or(0.0) }
