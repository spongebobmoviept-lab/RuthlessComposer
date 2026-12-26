//! A 7-inch touch screen of the wall, drawn by us and worked like the real one. It stands beside the remotes, or fills the
//! window for showing a client.
//!
//! Two ways, on its lower edge. *Live*: a tap goes to the house, with the same calls the remotes and the page of the room
//! make. *Practice*: a tap changes a copy of the house inside this program (`practice.rs`). The pages do not know which
//! one it is: they only say what is wanted, and [`Touch::hand_over`] is the one place that decides where it goes.
//!
//! * `glass.rs`: how it looks.  `board.rs`: the parts of a page, and what a finger does.
//! * `home.rs`, `sessions.rs`, `house.rs`: the pages.
//! * `model.rs`: the values a tap changes, shown at once.  `guide.rs`: rings and "Show me".
mod board;
mod glass;
mod guide;
mod home;
mod house;
mod model;
mod practice;
mod sessions;

use super::menus::Reply;
use super::room::{Library, Path};
use super::{Sources, Want, camera};
use crate::live::Live;
use area::{Cx, Value, json};
use board::{Board, Facts, Favorites, Hand, Known, Matrix, Page, Screens, Tone};
use egui::{Align2, Color32, CornerRadius, Key, Modifiers, Order, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use glass::{H, PRACTICE, Scr, W};
use guide::{Guide, Way};
use kit::{Icon, colors, controls, menu};
use model::{Asked, House, Part, Scenes, Sessions};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What `navigator.remote` says when the touch screen is picked. The remotes keep their own word in `navigator.remote_was`.
const PICKED: &str = "touchscreen";
/// How often the controller is asked again who can join, before the page says that it names nobody.
const ASKS: u8 = 4;

#[derive(Default)]
pub struct Touch {
    hand: Hand,
    asked: Asked,
    practice: practice::Practice,
    /// Changes of the sessions and scenes, one after the other: the first is on its way when `sent` says so.
    line: VecDeque<Want>,
    sent: bool,
    large: bool,
    room: Option<i64>,
    live: bool,
    /// The camera that is on the page.
    camera: Option<camera::Look>,
    /// What was read last, to compare with when a change is done.
    sessions: Option<Arc<Sessions>>,
    /// The session whose rooms were asked for again: how often, and when last.
    named: (i64, u8, Option<Instant>),
}

/// The touch screen stands where the remotes do.
pub fn picked(cx: &Cx) -> bool { cx.settings.get("navigator.remote").and_then(|v| v.as_str()) == Some(PICKED) }
/// The choice above the remotes.
pub fn choice(ui: &mut Ui, cx: &mut Cx) {
    controls::toolbar(ui, |ui| {
        if controls::button(ui, Icon::Touchscreen, "Touchscreen").on_hover_text("A 7-inch wall screen instead of the remote: to work this room, or to show a client what to press").clicked() {
            let was = cx.settings.get("navigator.remote").and_then(|v| v.as_str()).unwrap_or("sr260").to_string();
            cx.settings.set("navigator.remote_was", was);
            cx.settings.set("navigator.remote", PICKED);
        }
    });
}
fn put_back(cx: &mut Cx) { let was = cx.settings.get("navigator.remote_was").and_then(|v| v.as_str()).filter(|w| *w != PICKED).unwrap_or("sr260").to_string(); cx.settings.set("navigator.remote", was) }

impl Touch {
    /// It fills the window: nothing else of the tab is drawn under it.
    pub fn large(&self) -> bool { self.large }
    /// The house refused something of the row `on`: what it reports is shown again, and the screen says why.
    pub fn failed(&mut self, on: i64, why: &str) { self.asked.failed(on); if self.live { self.hand.say(why) } }
    /// A change of the agents is done. `why`: it was refused.
    pub fn agents(&mut self, ctx: &egui::Context, live: &Live, op: &str, args: &Value, why: Option<&str>) {
        if !self.sent || !matches!(self.line.front(), Some(Want::Agents { op: o, args: a, .. }) if *o == op && a == args) { return }
        self.sent = false;
        let Some(w) = self.line.pop_front() else { return };
        let real = model::copy(live, &self.sessions.as_deref().cloned().unwrap_or_default(), &[]);
        self.asked.done(ctx, &w, &real, why.is_none());
        if let Some(why) = why { self.hand.say(why) }
        self.named = (0, 0, None);
    }
    /// The page was left, or another way was picked. A key that is held is let go, a setpoint that was turned goes out
    /// now, and nothing else that is half done is done later by itself. The reads of the page end.
    pub fn leave(&mut self, cx: &Cx, wants: &mut Vec<Want>) {
        self.finish(cx, wants);
        self.camera = None;
        (self.hand.sure, self.hand.sliding, self.hand.hue) = (None, None, None);
        self.hand.code.clear();
        for op in ["navigator/settings", "navigator/sources", "navigator/favorites", "navigator/light_colors", "agents/button_screens", "agents/scenes", "agents/media_sessions", "media/library", "media/matrix", "media/now"] { cx.ops.leave(op) }
    }
    fn finish(&mut self, cx: &Cx, wants: &mut Vec<Want>) {
        let mut mine = Vec::new();
        self.let_go(&mut mine);
        mine.extend(self.turned(true));
        if self.live && !crate::look_only(cx.ops) { wants.extend(mine) }
    }
    fn let_go(&mut self, out: &mut Vec<Want>) {
        let Some(h) = self.hand.hold.take_if(|h| h.going) else { return };
        out.push(Want::Key(super::remote::Press { room: h.room, key: h.key.into(), label: if h.key == "vol_up" { "Volume up" } else { "Volume down" }.into(), action: "stop" }))
    }
    /// The setpoint, once the finger rests.
    fn turned(&mut self, now: bool) -> Option<Want> {
        let t = self.hand.turn.take_if(|t| now || t.at.elapsed() >= house::REST)?;
        let key = match t.part { Part::Heat => "heat_setpoint", Part::Cool => "cool_setpoint", _ => "single_setpoint" };
        let mut a = json!({ "id": t.id });
        a[key] = if t.value.fract() == 0.0 { json!(t.value as i64) } else { json!(t.value) };
        Some(Want::Do { op: "climate", args: a, on: t.id, done: String::new() })
    }
    /// The only way out of the pages. In Practice nothing but another room to look at gets past here.
    #[allow(clippy::too_many_arguments)]
    fn hand_over(&mut self, mine: Vec<Want>, ctx: &egui::Context, live: &Live, house: &House, library: Option<&Library>, locked: bool, wants: &mut Vec<Want>) {
        for w in mine {
            if matches!(w, Want::Aim(_)) { wants.push(w); continue }
            if !self.live { self.practice.take(&w, live, library); continue }
            if locked { self.hand.say(crate::LOOK_ONLY); continue }
            self.asked.ask(ctx, &w, house);
            if matches!(w, Want::Agents { .. }) { self.line.push_back(w) } else { wants.push(w) }
        }
    }

    /// The pane, and the large screen over the window. `busy`: another change of the agents is on its way.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, live: &Live, room: Option<i64>, sources: Option<&Arc<Sources>>, cx: &mut Cx, busy: bool, wants: &mut Vec<Want>) {
        let ctx = ui.ctx().clone();
        let mut close = false;
        // A menu that is open is closed by Esc first.
        let open = egui::Popup::is_any_open(&ctx);
        controls::pane_title(ui, "Touchscreen", |ui| {
            if controls::icon_button(ui, Icon::Close, "Close the touch screen (F8 brings it back)").clicked() { cx.settings.set("navigator.no_remote", true) }
            if controls::button(ui, Icon::Jump, "Large").on_hover_text("Fills the window, to show a client. Esc leaves").clicked() { self.large = true }
            if controls::button(ui, Icon::Remote, "Remotes").on_hover_text("Halo, Halo Touch and SR-260").clicked() { put_back(cx); close = true }
        });
        if self.large {
            kit::states::empty(ui, Icon::Touchscreen, "The touch screen is large now", "Esc brings it back here.");
            let all = ctx.content_rect();
            let mut leave = false;
            egui::Area::new(egui::Id::unique("touch screen large")).order(Order::Middle).fixed_pos(all.min).constrain(false).show(&ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(all.size(), Sense::click_and_drag());
                ui.painter().rect_filled(r, CornerRadius::ZERO, colors().pane);
                let mut u = ui.new_child(UiBuilder::new().max_rect(r));
                controls::pane_title(&mut u, "Touchscreen", |ui| if controls::button(ui, Icon::Close, "Leave (Esc)").clicked() { leave = true });
                self.body(&mut u, live, room, sources, cx, busy, wants);
            });
            if leave || !open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { self.large = false }
        } else { self.body(ui, live, room, sources, cx, busy, wants) }
        if close { self.large = false; self.leave(cx, wants) }
    }

    #[allow(clippy::too_many_arguments)]
    fn body(&mut self, ui: &mut Ui, live: &Live, room: Option<i64>, sources: Option<&Arc<Sources>>, cx: &mut Cx, busy: bool, wants: &mut Vec<Want>) {
        let ctx = ui.ctx().clone();
        let way = !cx.settings.flag("navigator.touch_practice");
        if way != self.live { self.turn_to(way, cx, wants) }
        if self.room != room { self.room = room; self.finish(cx, wants); self.hand.home(); self.hand.sure = None; self.camera = None }
        let locked = crate::look_only(cx.ops);
        let status = cx.ops.status();
        let version = status["director"]["version"].as_str().unwrap_or("").to_string();
        let mut rings = cx.settings.flag("navigator.touch_rings");

        // What the open page needs is read now, and nothing else.
        let (id, some) = (room.unwrap_or(0), room.is_some());
        let page = self.hand.page();
        let menus = some.then(|| cx.ops.read::<Reply>("navigator", "settings", json!({ "room": id })));
        let reading = menus.as_ref().is_some_and(|m| m.value.is_none() && m.error.is_none());
        let trouble = menus.as_ref().is_some_and(|m| m.error.is_some() && m.value.is_none()) || some && sources.is_none() && cx.ops.read::<Sources>("navigator", "sources", json!({ "room": id })).error.is_some();
        let menus = menus.and_then(|m| m.value).filter(|m| m.settings_read);
        let now = cx.ops.read::<Sessions>("agents", "media_sessions", json!({}));
        // Practice has sessions of its own, whatever the controller says about its own.
        let known = match (&now.value, &now.error) { _ if !self.live => Known::Yes, (Some(v), _) if v.seen == Some(false) => Known::Locked, (Some(_), _) => Known::Yes, (None, Some(e)) if e.code == "not_found" => Known::Missing, (None, Some(e)) if !now.busy => Known::Failed(e.message.clone()), _ => Known::Reading };
        self.sessions = now.value.clone();
        let has_scenes = menus.as_ref().is_some_and(|m| m.menus.iter().any(|m| m.key == "scenes" && (m.unmade || m.devices.iter().any(|d| !d.hidden))));
        let scenes = has_scenes.then(|| cx.ops.read::<Scenes>("agents", "scenes", json!({})).value).flatten();
        let playing = live.room(id).and_then(|r| r.av.playing()).is_some();
        let library = (some && matches!(page, Page::Watch | Page::Listen | Page::Shelf(_))).then(|| cx.ops.read::<Library>("media", "library", json!({ "room": id })).value).flatten();
        let path = (self.live && playing).then(|| cx.ops.read::<Path>("media", "now", json!({ "id": id })).value).flatten();
        let matrix = (matches!(page, Page::Seats(_)) || page == Page::Home && playing).then(|| cx.ops.read::<Matrix>("media", "matrix", json!({})).value).flatten();
        let favorites = (some && page == Page::Home).then(|| cx.ops.read::<Favorites>("navigator", "favorites", json!({ "room": id })).value).flatten();
        let custom = matches!(page, Page::Home | Page::Buttons).then(|| cx.ops.read::<Screens>("agents", "button_screens", json!({})).value).flatten();
        let can = if let Page::Light(l) = page { cx.ops.read::<super::hue::Can>("navigator", "light_colors", json!({ "id": l })).value.map(|c| (c.colors, c.whites)) } else { None };
        // A camera is asked while its picture is on the page, and never in Practice.
        match &page {
            Page::Camera(c, name) if self.live => { if self.camera.as_ref().is_none_or(|x| x.id() != *c) { self.camera = Some(camera::Look::new(*c, name.clone())) } if let Some(l) = &mut self.camera { l.frame(&ctx, cx) } }
            _ => self.camera = None,
        }

        // The house as it stands on the screen.
        let none = Sessions::default();
        let real = self.sessions.clone();
        let real = real.as_deref().unwrap_or(&none);
        let list = scenes.as_ref().map_or(&[][..], |s| &s.scenes);
        let house = if self.live { let mut h = model::copy(live, real, list); if self.asked.any() { self.asked.over(&ctx, &mut h) } h } else {
            self.practice.follow(live, real, list);
            if self.practice.house.scenes.is_empty() { self.practice.house.scenes = list.to_vec() }
            self.practice.house.clone()
        };
        if self.live { self.ask_again(&page, &house, cx) }
        let facts = Facts {
            id, sources: sources.map(|s| &**s), menus: menus.as_deref(), reading, trouble, library: library.as_deref(), known, matrix: matrix.as_deref(), favorites: favorites.as_deref(), custom: custom.as_deref(), colors: can, camera: self.camera.as_ref(), practice: !self.live, locked, version: &version,
            media: if self.live { path.and_then(|p| p.media.clone()) } else { self.practice.media.get(&id).cloned() }, paused: !self.live && self.practice.paused.contains(&id), pressed: &self.practice.pressed.clone(), busy: busy || !self.line.is_empty(),
        };

        let mut over = false;
        controls::toolbar(ui, |ui| {
            menu::button(ui, Icon::Help, "Show me", |ui| {
                controls::hint(ui, "Marks what to tap, one step after the other");
                let ways = tours(&house, live, &facts);
                for w in &ways { if menu::item(ui, Icon::Target, &w.title, "").clicked() { self.hand.guide = Some(Guide::new(w.clone())) } }
                if ways.is_empty() { controls::hint(ui, "Open a room first"); }
            });
            if controls::switch(ui, &mut rings, "Mark every tap").changed() { cx.settings.set("navigator.touch_rings", rings) }
            if let Some(g) = &self.hand.guide { over = controls::button_with(ui, Icon::Close, &format!("Stop: {}", g.title()), controls::Tone::Quiet, true, "").clicked() }
        });
        if over { self.hand.guide = None }

        let place = ui.available_rect_before_wrap();
        ui.allocate_rect(place, Sense::hover());
        let s = Scr::fit(place, version.starts_with('4'));
        let mut u = ui.new_child(UiBuilder::new().id_salt("touch glass").max_rect(place));
        // It is a dark thing in a light program, too.
        *u.visuals_mut() = egui::Visuals::dark();
        let ui = &mut u;
        glass::body(ui.painter(), &s);
        ui.interact(s.body(), egui::Id::unique("touch screen body"), Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, "Touch screen"));
        let restart = foot(ui, &s, self.live, locked, self.practice.touched, cx);

        let (mut mine, mut again) = (Vec::new(), Vec::new());
        self.hand.spots.clear();
        {
            let mut u = ui.new_child(UiBuilder::new().id_salt("touch page").max_rect(s.all()));
            u.set_clip_rect(s.all().intersect(ui.clip_rect()));
            let ui = &mut u;
            glass::wallpaper(ui.painter(), &s, page == Page::Home);
            let sure = self.hand.sure.take();
            let mut b = Board { s, h: &house, live, f: &facts, hand: &mut self.hand, wants: &mut mine, covered: sure.is_some(), now: chrono::Local::now().format("%-I:%M %p").to_string(), again: &mut again };
            draw(&mut b, ui, &page);
            if let Some(q) = sure { b.covered = false; b.hand.sure = question(&mut b, ui, q) }
            guide::word(ui, &s, &mut self.hand);
            guide::show(ui, &s, &mut self.hand);
            guide::rings(ui, &s, &mut self.hand, rings);
        }
        if !ui.input(|i| i.pointer.primary_down()) { self.let_go(&mut mine) }
        mine.extend(self.turned(false));
        if let Some(t) = &self.hand.turn { ctx.request_repaint_after(house::REST.saturating_sub(t.at.elapsed())) }
        for w in again { cx.ops.refresh(w); self.named = (0, 0, None) }
        // The clock goes on.
        ctx.request_repaint_after(Duration::from_secs(15));
        if !mine.is_empty() { ctx.request_repaint() }
        self.hand_over(mine, &ctx, live, &house, library.as_deref(), locked, wants);
        if restart { self.practice.over(); self.hand.home(); ctx.request_repaint() }
        if self.live && !self.sent && !busy && let Some(w) = self.line.front() { self.sent = true; wants.push(w.clone()) }
    }

    /// From one way to the other. What waits for the house does not go there later, and what was practiced never does.
    fn turn_to(&mut self, live: bool, cx: &Cx, wants: &mut Vec<Want>) {
        self.finish(cx, wants);
        self.live = live;
        (self.hand.hold, self.hand.turn, self.hand.sure, self.hand.sliding, self.hand.hue, self.hand.said) = (None, None, None, None, None, None);
        self.hand.code.clear();
        self.asked.clear();
        self.line.clear();
        self.sent = false;
        self.practice.over();
        // The sessions of Practice have other numbers.
        if matches!(self.hand.page(), Page::Seats(_)) { self.hand.home() }
    }
    /// OS 3 names no room that can join for a while after something starts. It is asked a few times by itself, so that
    /// the page is right without a tap.
    fn ask_again(&mut self, page: &Page, house: &House, cx: &mut Cx) {
        const WAIT: Duration = Duration::from_secs(2);
        let Page::Seats(id) = *page else { self.named = (0, 0, None); return };
        if !house.sessions.sessions.iter().any(|s| s.id == id && s.more.is_empty()) { return }
        if self.named.0 != id { self.named = (id, 0, Some(Instant::now())) }
        if self.named.1 >= ASKS { return }
        if self.named.2.is_none_or(|t| t.elapsed() >= WAIT) { self.named = (id, self.named.1 + 1, Some(Instant::now())); cx.ops.refresh("agents/media_sessions") }
        cx.ctx.request_repaint_after(WAIT)
    }
}
/// The lower edge of the glass: which way it works, in a word that cannot be missed. True: Practice starts over.
fn foot(ui: &mut Ui, s: &Scr, is_live: bool, locked: bool, touched: bool, cx: &mut Cx) -> bool {
    let y = H + 31.0;
    let mut x = 0.0;
    for (live, word, ink, tip) in [(true, "Live", glass::LIVE, "Taps go to the house"), (false, "Practice", PRACTICE, "Nothing reaches the house: the taps change a made-up state in this program")] {
        let on = is_live == live;
        let r = s.r(x, y - 19.0, if live { 96.0 } else { 128.0 }, 38.0);
        let resp = ui.interact(r, egui::Id::unique(("touch screen way", live)), Sense::click()).on_hover_text(tip);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, word));
        let p = ui.painter();
        p.rect(r, s.round(19.0), if on { ink.gamma_multiply(0.24) } else if resp.hovered() { Color32::from_white_alpha(24) } else { Color32::from_white_alpha(8) }, Stroke::new((1.4 * s.k).max(1.0), if on { ink } else if resp.has_focus() { glass::FOCUS } else { Color32::from_white_alpha(40) }), StrokeKind::Inside);
        p.circle_filled(pos2(r.left() + 20.0 * s.k, r.center().y), 5.0 * s.k, if on { ink } else { glass::DIM.gamma_multiply(0.6) });
        glass::text(p, pos2(r.left() + 33.0 * s.k, r.center().y), Align2::LEFT_CENTER, word, s.strong(17.0), if on { Color32::WHITE } else { glass::DIM }, r.width() - 36.0 * s.k);
        if resp.clicked() && !on { cx.settings.set("navigator.touch_practice", !live) }
        x += if live { 104.0 } else { 146.0 };
    }
    let (text, ink) = match (is_live, locked) { (true, true) => ("Look only: it shows the house, and taps change nothing", glass::DIM), (true, false) => ("Taps go to the house", glass::DIM), _ => ("Nothing reaches the house", PRACTICE) };
    glass::text(ui.painter(), s.p(x + 4.0, y), Align2::LEFT_CENTER, text, s.font(16.5), ink, 480.0 * s.k);
    if is_live { return false }
    // A line in the color of Practice all around the picture.
    ui.painter().rect_stroke(s.all(), CornerRadius::ZERO, Stroke::new((3.0 * s.k).max(1.5), PRACTICE), StrokeKind::Outside);
    if !touched { return false }
    let r = s.r(W - 126.0, y - 19.0, 126.0, 38.0);
    let resp = ui.interact(r, egui::Id::unique("touch screen over"), Sense::click()).on_hover_text("Shows the house as it is again");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Start over"));
    ui.painter().rect_filled(r, s.round(19.0), Color32::from_white_alpha(if resp.hovered() { 44 } else { 20 }));
    glass::text(ui.painter(), r.center(), Align2::CENTER_CENTER, "Start over", s.strong(16.5), glass::SILVER, r.width());
    resp.clicked()
}

fn draw(b: &mut Board, ui: &mut Ui, page: &Page) {
    if b.f.id == 0 { return b.home(ui) }
    match page {
        Page::Home => b.home(ui),
        Page::Rooms => b.rooms(ui),
        Page::Watch => b.choose(ui, true),
        Page::Listen => b.choose(ui, false),
        Page::Shelf(k) => b.shelf(ui, k),
        Page::Playing => b.now(ui),
        Page::Sessions => b.sessions_page(ui),
        Page::Seats(id) => b.seats(ui, *id),
        Page::Lights => b.lights(ui),
        Page::Scenes => b.scenes(ui),
        Page::Light(id) => b.light(ui, *id),
        Page::Comfort => b.comfort(ui),
        Page::Climate(id) => b.climate(ui, *id),
        Page::Shades => b.shades(ui),
        Page::Security => b.security(ui),
        Page::Alarm(id) => b.alarm(ui, *id),
        Page::Locks => b.locks(ui),
        Page::Cameras => b.cameras(ui),
        Page::Camera(_, name) => b.camera(ui, name),
        Page::Buttons => b.custom(ui),
    }
}
/// A question stands over the page until it is answered. It comes back while it is not.
fn question(b: &mut Board, ui: &mut Ui, q: board::Sure) -> Option<board::Sure> {
    let s = b.s;
    let p = ui.painter().clone();
    p.rect_filled(s.all(), CornerRadius::ZERO, Color32::from_black_alpha(170));
    let g = p.layout(q.text.clone(), s.font(19.0), glass::DIM, 520.0 * s.k);
    let r = Rect::from_center_size(s.p(W / 2.0, H / 2.0 - 10.0), vec2(600.0 * s.k, g.size().y + 200.0 * s.k));
    p.rect_filled(r, s.round(if s.os4 { 18.0 } else { 4.0 }), Color32::from_rgb(32, 38, 54));
    glass::text(&p, r.min + vec2(40.0, 48.0) * s.k, Align2::LEFT_CENTER, &q.title, s.strong(25.0), s.ink(), 520.0 * s.k);
    p.galley(r.min + vec2(40.0, 80.0) * s.k, g, glass::DIM);
    let y = r.bottom() - 82.0 * s.k;
    let at = |x: f32, w: f32| Rect::from_min_size(pos2(r.right() - x * s.k, y), vec2(w, 54.0) * s.k);
    if b.key(ui, "sure:yes", &q.yes, &q.yes, Icon::None, at(220.0, 180.0), Tone::Go, true) { b.wants.push(q.then); return None }
    (!b.key(ui, "sure:no", "Cancel", "Cancel", Icon::None, at(410.0, 180.0), Tone::Plain, true)).then_some(q)
}

/// The things clients ask about, each as the taps that lead there: the first of each kind that the menus of the room show.
fn tours(h: &House, live: &Live, f: &Facts) -> Vec<Way> {
    let Some(r) = h.rooms.rooms.iter().find(|r| r.id == f.id) else { return vec![] };
    let (mut hand, mut wants, mut again) = (Hand::default(), vec![], vec![]);
    let b = Board { s: Scr { at: pos2(0.0, 0.0), k: 1.0, os4: false }, h, live, f, hand: &mut hand, wants: &mut wants, covered: false, now: String::new(), again: &mut again };
    let way = |title: String, steps: &[&str]| Way { title, steps: steps.iter().map(|s| s.to_string()).collect() };
    let mut out = Vec::new();
    if let Some(d) = b.shown("lights").first() && let Some(l) = model::light(&h.rooms, d.id) {
        out.push(way(format!("Turn {} {}", if l.on == Some(true) { "off" } else { "on" }, d.name), &["home:lights", &format!("light:{}", d.id)]));
        if l.dimmable { out.push(way(format!("Dim {}", d.name), &["home:lights", &format!("light:{}:level", d.id)])) }
        out.push(way(format!("Turn all lights in {} off", r.name), &["home:lights", "lights:all:false"]));
    }
    for (watch, home, verb) in [(true, "home:watch", "Watch"), (false, "home:listen", "Listen to")] { if let Some(s) = b.sources(watch).first() { out.push(way(format!("{verb} {}", s.name), &[home, &format!("source:{}", s.id)])) } }
    if r.av.playing().is_some() {
        out.push(way("Make it louder".into(), &["volume:vol_up"]));
        if let Some(s) = h.sessions.sessions.iter().find(|s| s.has(r.id)) && let Some(x) = h.rooms.rooms.iter().find(|x| !x.hidden && !s.has(x.id) && (s.more.iter().any(|m| m.id == x.id) || f.matrix.and_then(|m| m.reaches(s.device_id.unwrap_or(0), x.id)) == Some(true))) {
            out.push(way(format!("Hear it in {} too", x.name), &["bar:playing", "playing:rooms", &format!("join:{}", x.id)]))
        }
        out.push(way(format!("Turn {} off", r.name), &["playing:off", "bar:off"]));
    }
    let comfort = b.shown("comfort");
    if let Some((d, t)) = comfort.iter().find_map(|d| Some((d, model::climate(&h.rooms, d.id)?))) {
        let part = if t.heat_setpoint.is_none() && t.cool_setpoint.is_none() { "Single" } else if t.hvac_mode.eq_ignore_ascii_case("cool") { "Cool" } else { "Heat" };
        if !t.hvac_mode.eq_ignore_ascii_case("off") { out.push(way("Make it warmer".into(), &["home:comfort", &format!("climate:{}", d.id), &format!("climate:{part}:higher")])) }
    }
    if let Some(d) = b.shown("shades").first() { out.push(way(format!("Close {}", d.name), &["home:shades", &format!("shade:{}:close", d.id)])) }
    if let Some((d, o)) = b.shown("locks").iter().find_map(|d| Some((d.clone(), model::other(&h.rooms, d.id).filter(|o| o.kind == "lock")?))) {
        let word = if o.lock.eq_ignore_ascii_case("locked") { "Unlock" } else { "Lock" };
        let step = format!("lock:{}:{word}", o.id);
        out.push(way(format!("{word} {}", d.name), &["home:locks", &step, "sure:yes"][..if word == "Lock" { 2 } else { 3 }]))
    }
    if let Some(d) = b.shown("cameras").first() { out.push(way(format!("See {}", d.name), &["home:cameras", &format!("camera:{}", d.id)])) }
    if let Some(x) = h.rooms.rooms.iter().find(|x| !x.hidden && x.id != r.id) { out.push(way(format!("Go to {}", x.name), &["nav:rooms", &format!("room:{}", x.id)])) }
    out
}
