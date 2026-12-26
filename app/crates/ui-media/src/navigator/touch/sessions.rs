//! What plays in the whole house, and which rooms play along. A room joins and leaves with one tap; one that cannot join
//! says why.
use super::board::{Board, Known, Page, Sure, Tone};
use super::glass::{self, H, HEAD, W};
use super::model::{Part, Seat, Session};
use crate::live::Room;
use crate::navigator::Want;
use area::{Value, json};
use egui::{Align2, Color32, CornerRadius, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use kit::Icon;

/// A card of a session, and how many stand side by side.
const CARD: f32 = 318.0;
const ROW: f32 = 74.0;

fn agents(op: &'static str, args: Value, title: String) -> Want { Want::Agents { op, args, said: String::new(), title } }

impl<'a> Board<'a> {
    /// Why there is no list of what plays. False: there is one.
    fn unknown(&mut self, ui: &mut Ui) -> bool {
        match self.f.known.clone() {
            Known::Yes => return false,
            Known::Reading => { self.note(ui, Icon::Pending, "Reading what plays", "", None); }
            Known::Locked => { self.note(ui, Icon::Lock, "Not while this system is look only", "What plays cannot be read then. Practice shows how it works.", None); }
            Known::Failed(why) => if self.note(ui, Icon::Warning, "What plays could not be read", &why, Some(("sessions:again", "Ask again"))) { self.again.push("agents/media_sessions") },
            Known::Missing => if self.note(ui, Icon::Music, "Media Sessions is missing", "The Media Sessions agent tells what plays where, and lets a room join. This project does not have it.", self.free().then_some(("sessions:agent", "Add the agent"))) {
                self.wants.push(agents("agent_add", json!({ "name": "Media Sessions", "file": "control4_agent_media_sessions.c4i" }), "adding the agent Media Sessions".into()))
            },
        }
        true
    }
    fn set(&mut self, id: i64, mut args: Value, what: String) { args["session_id"] = json!(id); self.wants.push(agents("session_set", args, what)) }
    /// A session ends in every room: asked first, as the program does.
    fn end_all(&mut self, x: &Session) {
        let (title, names) = (x.says().0, x.rooms.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", "));
        self.hand.sure = Some(Sure { title: format!("Turn {title} off?"), text: format!("It stops now in {names}. Undo cannot start it again."), yes: "Turn off".into(), then: agents("sessions_off", json!({ "session_id": x.id }), format!("{title}, turned off")) })
    }

    pub fn sessions_page(&mut self, ui: &mut Ui) {
        self.head(ui, "Sessions");
        if self.unknown(ui) { return }
        let all: Vec<&'a Session> = self.sessions().sessions.iter().collect();
        if all.is_empty() { self.note(ui, Icon::Music, "Nothing plays in the house", "Start something in a room, then it stands here with its rooms.", None); return }
        let (s, gap) = (self.s, 12.0);
        let wide = all.len() as f32 * (CARD + gap) - gap;
        let left = ((W - wide) / 2.0).max(24.0);
        let r = s.r(0.0, HEAD, W, H - HEAD);
        let mut u = ui.new_child(UiBuilder::new().id_salt("session cards").max_rect(r));
        u.set_clip_rect(r.intersect(ui.clip_rect()));
        u.spacing_mut().scroll = egui::style::ScrollStyle::floating();
        ScrollArea::horizontal().id_salt("touch sessions").auto_shrink([false, false]).scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() }).show(&mut u, |ui| {
            let (a, _) = ui.allocate_exact_size(vec2((left * 2.0 + wide).max(W) * s.k, r.height()), Sense::hover());
            for (i, x) in all.iter().enumerate() { self.card(ui, x, Rect::from_min_size(a.min + vec2(left + i as f32 * (CARD + gap), 6.0) * s.k, vec2(CARD, H - HEAD - 26.0) * s.k)) }
        });
    }
    fn card(&mut self, ui: &mut Ui, x: &'a Session, r: Rect) {
        let (s, free, id) = (self.s, self.free(), x.id);
        let at = glass::Scr { at: r.min, ..s };
        let p = ui.painter().clone();
        p.rect_filled(r, s.corner(), s.plate(false, false));
        let (title, sub) = x.says();
        let video = x.device_id.is_some_and(|d| self.h.rooms.rooms.iter().any(|r| r.av.video == Some(d) && x.has(r.id)));
        glass::art(&p, &s, at.r(14.0, 14.0, 68.0, 68.0), if video { Icon::Tv } else { Icon::Music }, if video { glass::WATCH } else { glass::LISTEN });
        glass::text(&p, at.p(96.0, 37.0), Align2::LEFT_CENTER, &title, s.strong(20.0), s.ink(), 152.0 * s.k);
        glass::text(&p, at.p(96.0, 62.0), Align2::LEFT_CENTER, &sub, s.font(15.5), glass::DIM, 152.0 * s.k);
        if self.round(ui, &format!("session:{id}:off"), &format!("Turn {title} off"), Icon::Power, Color32::from_rgb(240, 110, 104), at.p(CARD - 34.0, 48.0), 22.0, None, free, false).tapped() { self.end_all(x) }
        // The sound of all its rooms together.
        p.hline(r.x_range(), at.p(0.0, 96.0).y, egui::Stroke::new(1.0, Color32::from_white_alpha(30)));
        let what = format!("the sound of {title}");
        self.sound(ui, at, (14.0, 128.0, CARD - 28.0), &format!("session:{id}"), &title, (Part::Loud, id), (x.volume, x.takes_number, x.muted, self.sessions().limit.unwrap_or(100)), |b, a| b.set(id, a, what.clone()));
        // Its keys go to the first room, which passes them on to what plays.
        p.hline(r.x_range(), at.p(0.0, 160.0).y, egui::Stroke::new(1.0, Color32::from_white_alpha(30)));
        if let Some(room) = x.rooms.first() { for (i, (key, icon, name)) in [("skip_back", Icon::Previous, "Previous"), ("play", Icon::Play, "Play"), ("pause", Icon::Pause, "Pause"), ("skip_forward", Icon::Next, "Next")].into_iter().enumerate() {
            if self.round(ui, &format!("session:{id}:{key}"), &format!("{name} {title}"), icon, s.ink(), at.p(CARD / 2.0 + (i as f32 - 1.5) * 66.0, 194.0), 25.0, None, free, true).tapped() { self.press(room.id, key, name, "pulse") }
        } }
        p.hline(r.x_range(), at.p(0.0, 228.0).y, egui::Stroke::new(1.0, Color32::from_white_alpha(30)));
        let rows = Rect::from_min_max(at.p(0.0, 229.0), pos2(r.right(), r.bottom() - 62.0 * s.k));
        self.list(ui, &format!("session:{id}"), rows, x.rooms.len() as f32 * 54.0 + 4.0, |b, ui, at| for (i, seat) in x.rooms.iter().enumerate() {
            let y = i as f32 * 54.0 + 28.0;
            let p = ui.painter();
            Icon::Room.paint(p, at.p(28.0, y), 20.0 * at.k, glass::DIM);
            glass::text(p, at.p(48.0, y), Align2::LEFT_CENTER, &seat.name, at.font(18.0), b.s.ink(), 160.0 * at.k);
            glass::text(p, at.p(CARD - 62.0, y), Align2::RIGHT_CENTER, &if seat.muted == Some(true) { "muted".into() } else { b.loud(seat).map(|v| v.to_string()).unwrap_or_default() }, at.font(16.0), glass::DIM, 70.0 * at.k);
            if b.round(ui, &format!("session:{id}:leave:{}", seat.id), &format!("Take {} out", seat.name), Icon::Close, b.s.ink(), at.p(CARD - 34.0, y), 20.0, None, free, true).tapped() { b.leave(x, seat) }
        });
        let foot = Rect::from_min_max(pos2(r.left(), r.bottom() - 60.0 * s.k), r.max);
        let n = x.rooms.len();
        let h = self.hit(ui, &format!("session:{id}:rooms"), &format!("Rooms of {title}"), foot, None, true);
        let low = if s.os4 { CornerRadius { nw: 0, ne: 0, ..s.corner() } } else { CornerRadius::ZERO };
        ui.painter().rect_filled(foot, low, if h.down { Color32::from_rgb(58, 160, 206) } else if h.over { Color32::from_rgb(46, 142, 188) } else { Color32::from_rgb(38, 128, 172) });
        glass::text(ui.painter(), foot.center(), Align2::CENTER_CENTER, &format!("{n} room{}: add or remove", if n == 1 { "" } else { "s" }), s.strong(18.0), Color32::WHITE, foot.width() - 20.0 * s.k);
        if h.tapped() { self.hand.go(Page::Seats(id)) }
    }
    /// The room says its volume itself, and sooner than the session does.
    fn loud(&self, seat: &Seat) -> Option<i64> { self.h.rooms.rooms.iter().find(|r| r.id == seat.id).filter(|r| r.av.playing().is_some()).and_then(|r| r.av.level()).filter(|v| *v > 0 || seat.volume.is_none()).or(seat.volume) }
    fn leave(&mut self, x: &Session, seat: &Seat) {
        // The last room does not leave: that ends the session.
        if x.rooms.len() == 1 { return self.end_all(x) }
        self.set(x.id, json!({ "room_id": seat.id, "plays": false }), format!("{} in what plays", seat.name))
    }
    /// Mute, and a level, or only quieter and louder where the devices know no numbers.
    #[allow(clippy::too_many_arguments)]
    fn sound(&mut self, ui: &mut Ui, at: glass::Scr, (x, y, wide): (f32, f32, f32), id: &str, who: &str, key: super::model::Key, (volume, number, muted, top): (Option<i64>, bool, Option<bool>, i64), mut go: impl FnMut(&mut Self, Value)) {
        let (s, free) = (self.s, self.free());
        let off = muted == Some(true);
        if muted.is_some() && self.round(ui, &format!("{id}:mute"), &format!("{} {who}", if off { "Unmute" } else { "Mute" }), if off { Icon::Mute } else { Icon::Speaker }, if off { glass::HEAT } else { s.ink() }, at.p(x + 22.0, y), 22.0, Some(off), free, true).tapped() { go(self, json!({ "muted": !off })) }
        if self.round(ui, &format!("{id}:down"), &format!("{who}: quieter"), Icon::Remove, s.ink(), at.p(x + 70.0, y), 20.0, None, free, false).tapped() { go(self, json!({ "step": "down" })) }
        if self.round(ui, &format!("{id}:up"), &format!("{who}: louder"), Icon::Add, s.ink(), at.p(x + wide - 20.0, y), 20.0, None, free, false).tapped() { go(self, json!({ "step": "up" })) }
        let bar = at.r(x + 100.0, y - 8.0, wide - 190.0, 16.0);
        let shown = self.level(key, volume.unwrap_or(0) as f32);
        if number && let Some(v) = volume { if let Some(v) = self.slide(ui, &format!("{id}:level"), &format!("Volume of {who}"), key, bar, v as f32, top.clamp(1, 100) as f32, glass::FOCUS, free) { go(self, json!({ "volume": v })) } }
        else if volume.is_some() { glass::pill(ui.painter(), &s, bar, shown / 100.0, glass::DIM, false, false) }
        glass::text(ui.painter(), at.p(x + wide - 48.0, y), Align2::RIGHT_CENTER, &volume.map_or("--".into(), |_| format!("{shown:.0}")), s.strong(17.0), s.ink(), 38.0 * s.k);
    }

    /// The rooms of one session: those that play with their volume, below them those that can join, and then the rest.
    pub fn seats(&mut self, ui: &mut Ui, id: i64) {
        let Some(x) = self.sessions().sessions.iter().find(|x| x.id == id) else {
            self.head(ui, "Rooms");
            if !self.unknown(ui) && self.note(ui, Icon::Music, "This is not playing any more", "", Some(("sessions:all", "All sessions"))) { self.hand.back(); if self.hand.page() != Page::Sessions { self.hand.go(Page::Sessions) } }
            return
        };
        let (s, free, title) = (self.s, self.free(), x.says().0);
        self.head(ui, &title);
        let device = x.device_id.unwrap_or(0);
        let reaches = |r: i64| self.f.matrix.and_then(|m| m.reaches(device, r));
        let rest: Vec<&'a Room> = self.h.rooms.rooms.iter().filter(|r| !r.hidden && !x.has(r.id)).collect();
        // OS 3 often names nobody although the rooms can join, so the wiring of the project counts as well. In Practice
        // nobody names them at all.
        let named = |r: &Room| x.more.iter().any(|m| m.id == r.id);
        let (can, mut not): (Vec<&Room>, Vec<&Room>) = rest.into_iter().partition(|r| if self.f.practice { reaches(r.id) != Some(false) } else { named(r) || reaches(r.id) == Some(true) });
        not.sort_by_key(|r| reaches(r.id) == Some(false));
        let none = can.is_empty() && !not.is_empty();
        let why = |r: &Room| if reaches(r.id) == Some(false) { "Not connected to this source" } else { "Not offered by the controller" };
        let (cw, gap) = ((W - 48.0 - 2.0 * (s.gap() + 3.0)) / 3.0, s.gap() + 3.0);
        let grid = |n: usize| n.div_ceil(3) as f32 * (72.0 + gap);
        let head = 44.0;
        let high = head + x.rooms.len() as f32 * (ROW + gap) + if can.is_empty() { 0.0 } else { head + grid(can.len()) } + if none { 118.0 } else { 0.0 } + if not.is_empty() { head + grid(not.len()) } else { 0.0 } + 20.0;
        let label = |ui: &Ui, at: glass::Scr, y: f32, t: &str| { glass::text(ui.painter(), at.p(28.0, y + 24.0), Align2::LEFT_CENTER, t, at.strong(17.0), glass::DIM, 900.0 * at.k); };
        self.list(ui, "seats", s.r(0.0, HEAD, W, H - HEAD), high, |b, ui, at| {
            let mut y = 0.0;
            label(ui, at, y, "Plays in");
            y += head;
            for seat in &x.rooms {
                let r = at.r(24.0, y, W - 48.0, ROW);
                let leaves = b.f.busy && x.rooms.len() > 1;
                ui.painter().rect_filled(r, b.s.corner(), b.s.plate(false, false));
                let part = Rect::from_min_size(r.min, vec2(420.0 * at.k, r.height()));
                if b.cell(ui, &format!("seat:{}", seat.id), part, Icon::Check, glass::FOCUS, &seat.name, if x.rooms.len() == 1 { "The only room: a tap turns it off" } else if leaves { "Plays. One change at a time is made" } else { "Plays. A tap takes it out" }, true, free) { b.leave(x, seat) }
                let (room, loud) = (seat.id, b.loud(seat));
                let muted = b.h.rooms.rooms.iter().find(|r| r.id == room).and_then(|r| r.av.muted).or(seat.muted);
                b.sound(ui, at, (470.0, y + ROW / 2.0, 500.0), &format!("seat:{room}"), &seat.name, (Part::Volume, room), (loud, seat.takes_number, muted, 100), |b, a| match (a.get("volume"), a.get("step"), a.get("muted")) {
                    (Some(v), ..) => b.act("volume", json!({ "room": room, "level": v }), -room),
                    (_, Some(d), _) => b.act("volume", json!({ "room": room, "step": d }), -room),
                    (.., on) => b.act("mute", json!({ "room": room, "on": on }), -room),
                });
                y += ROW + gap;
            }
            if !can.is_empty() {
                label(ui, at, y, "Can play along: tap to add");
                y += head;
                for (i, r) in can.iter().enumerate() {
                    let on = r.av.playing().map(|d| format!("Leaves {}", b.live.name(d))).unwrap_or_else(|| if named(r) || b.f.practice { String::new() } else { "By its wiring".into() });
                    let c = at.r(24.0 + (i % 3) as f32 * (cw + gap), y + (i / 3) as f32 * (72.0 + gap), cw, 72.0);
                    if b.cell(ui, &format!("join:{}", r.id), c, Icon::Add, b.s.ink(), &format!("Add {}", r.name), &on, false, free) { b.join(id, r) }
                }
                y += grid(can.len());
            }
            if none {
                // Said in full: here the old screens only showed nothing.
                let wired = not.iter().all(|r| reaches(r.id) == Some(false));
                let text = if wired { "This source is connected to no other room of the project." } else { "No other room can join now: the controller names none. Just after the start it needs a moment for that." };
                glass::text(ui.painter(), at.p(28.0, y + 34.0), Align2::LEFT_CENTER, text, at.font(18.0), b.s.ink(), 960.0 * at.k);
                if !b.f.practice && !wired && b.key(ui, "seats:again", "Ask again", "Ask again", Icon::Refresh, at.r(24.0, y + 58.0, 210.0, 50.0), Tone::Plain, true) { b.again.push("agents/media_sessions") }
                y += 118.0;
            }
            if !not.is_empty() {
                label(ui, at, y, "Other rooms");
                y += head;
                for (i, r) in not.iter().enumerate() {
                    let c = at.r(24.0 + (i % 3) as f32 * (cw + gap), y + (i / 3) as f32 * (72.0 + gap), cw, 72.0);
                    let wired = reaches(r.id) != Some(false);
                    // One the controller does not name can be tried, asked first. One without a wire cannot.
                    if b.cell(ui, &format!("try:{}", r.id), c, if wired { Icon::Room } else { Icon::Blocked }, glass::DIM, &r.name, why(r), false, free && wired && !b.f.practice) {
                        b.hand.sure = Some(Sure { title: format!("Let {} play along?", r.name), text: format!("The controller does not name {} as a room that can join. If it cannot, this says so and nothing changes.", r.name), yes: "Try it".into(), then: agents("session_set", json!({ "session_id": id, "room_id": r.id, "plays": true }), format!("{} in what plays", r.name)) })
                    }
                }
            }
        });
    }
    fn join(&mut self, id: i64, r: &Room) { self.set(id, json!({ "room_id": r.id, "plays": true }), format!("{} in what plays", r.name)) }
}
