//! What every page of the touch screen is made with: it draws a part, and says whether it was tapped. A page only pushes
//! what it wants ([`Want`]); where that goes, to the house or into Practice, is decided in one place in `touch.rs`.
use super::glass::{self, Face, HEAD, Round, Scr, W};
use super::guide::Guide;
use super::model::{House, Key, Part, Sessions};
use crate::live::{Live, Room};
use crate::navigator::menus::Reply;
use crate::navigator::remote::Press;
use crate::navigator::room::{Library, Playing};
use crate::navigator::{Sources, Want, camera};
use egui::scroll_area::{DragScroll, ScrollSource};
use egui::{Align, Align2, Color32, Pos2, Rect, Response, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use kit::Icon;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Debug, Default)]
pub enum Page { #[default] Home, Rooms, Watch, Listen, /** The channels, stations, albums or movies of the room, by their key. */ Shelf(String), Playing, Sessions, /** The rooms of a session. */ Seats(i64), Lights, Scenes, Light(i64), Comfort, Climate(i64), Shades, Security, Alarm(i64), Locks, Cameras, Camera(i64, String), Buttons }

/// A question over the page. The same words as the program asks it with.
pub struct Sure { pub title: String, pub text: String, pub yes: String, pub then: Want }
/// A setpoint that is being turned: it is sent when the finger rests.
pub struct Turn { pub id: i64, pub part: Part, pub value: f64, pub at: Instant }
/// A volume key that is down.
pub struct Hold { pub room: i64, pub key: &'static str, pub since: Instant, pub going: bool }
pub struct Spot { pub id: String, pub name: String, pub rect: Rect }

/// Where the hand is: the way through the pages, and what is half done.
#[derive(Default)]
pub struct Hand {
    pages: Vec<Page>, pub sheet: usize, pub sliding: Option<(Key, f32)>, pub turn: Option<Turn>, pub sure: Option<Sure>, pub said: Option<(String, Instant)>, pub hold: Option<Hold>,
    /// The code typed on the alarm page. It is forgotten when it is sent, and when the page is left.
    pub code: String, pub bypass: bool,
    /// The color that is being picked: the light, hue, how much of it, and Kelvin.
    pub hue: Option<(i64, f32, f32, i64)>,
    pub spots: Vec<Spot>, pub tapped: Option<String>, pub guide: Option<Guide>, pub rings: Vec<(Pos2, Instant)>,
}
const SAID: Duration = Duration::from_secs(5);
impl Hand {
    pub fn page(&self) -> Page { self.pages.last().cloned().unwrap_or_default() }
    fn leave(&mut self) { self.code.clear(); (self.bypass, self.hue, self.sliding) = (false, None, None) }
    pub fn go(&mut self, p: Page) { self.leave(); if p == Page::Home { self.pages.clear() } else if self.page() != p { self.pages.push(p) } }
    pub fn back(&mut self) { self.leave(); self.pages.pop(); }
    /// The page is about something that is gone.
    pub fn home(&mut self) { self.leave(); self.pages.clear(); self.sheet = 0 }
    pub fn say(&mut self, text: impl Into<String>) { self.said = Some((text.into(), Instant::now())) }
    pub fn word(&mut self) -> Option<(String, Duration)> { self.said.take_if(|s| s.1.elapsed() >= SAID); self.said.as_ref().map(|s| (s.0.clone(), SAID.saturating_sub(s.1.elapsed()))) }
}

/// The way of a source to the rooms (`media/matrix`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Matrix { pub sources: Vec<Reach> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Reach { pub id: i64, pub rooms: HashMap<String, Ways> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ways { pub watch: bool, pub listen: bool }
impl Matrix {
    /// Whether the wiring brings the sound of this source into the room. `None`: the program does not know the source.
    pub fn reaches(&self, device: i64, room: i64) -> Option<bool> { self.sources.iter().find(|s| s.id == device).map(|s| s.rooms.get(&room.to_string()).is_some_and(|w| w.listen || w.watch)) }
}
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Favorites { pub favorites: Vec<Favorite> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Favorite { pub name: String, pub path: String }
/// The screens of the Custom Buttons agent. Room 0: every room.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Screens { pub agent_id: i64, pub screens: Vec<Custom> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Custom { pub room_id: i64, pub name: String, pub buttons: Vec<Push> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Push { pub id: i64, pub name: String }

/// How far the sessions are known.
#[derive(Clone, PartialEq, Debug)]
pub enum Known { Yes, Reading, /** The project has no Media Sessions agent. */ Missing, /** Not while the system is look only. */ Locked, Failed(String) }

/// What was read for the page that is open.
pub struct Facts<'a> { pub id: i64, pub sources: Option<&'a Sources>, pub menus: Option<&'a Reply>, /** The menus are still on their way. */ pub reading: bool, /** The menus or the sources did not come. */ pub trouble: bool, pub library: Option<&'a Library>, pub media: Option<Playing>, pub known: Known, pub matrix: Option<&'a Matrix>, pub favorites: Option<&'a Favorites>, pub custom: Option<&'a Screens>, pub colors: Option<(bool, Option<(i64, i64)>)>, pub camera: Option<&'a camera::Look>, pub practice: bool, pub locked: bool, pub paused: bool, pub pressed: &'a HashSet<i64>, pub version: &'a str, /** A change of the sessions is on its way. */ pub busy: bool }

pub struct Hit { pub resp: Response, pub down: bool, pub over: bool, pub focus: bool }
impl Hit { pub fn tapped(&self) -> bool { self.resp.clicked() } }

/// The look of a key with a word.
#[derive(Clone, Copy, PartialEq)]
pub enum Tone { Plain, On, Danger, Go }

pub struct Board<'a> { pub s: Scr, pub h: &'a House, pub live: &'a Live, pub f: &'a Facts<'a>, pub hand: &'a mut Hand, pub wants: &'a mut Vec<Want>, /** A question stands over it. */ pub covered: bool, /** The clock on the wall. */ pub now: String, pub again: &'a mut Vec<&'static str> }

/// The name of a part for a screen reader and for the tests: the same thing stands in the room beside it too.
pub fn said(name: &str) -> String { format!("{name} on the touch screen") }

impl<'a> Board<'a> {
    pub fn room(&self) -> Option<&'a Room> { self.h.rooms.rooms.iter().find(|r| r.id == self.f.id) }
    pub fn sessions(&self) -> &'a Sessions { &self.h.sessions }
    pub fn act(&mut self, op: &'static str, args: area::Value, on: i64) { self.wants.push(Want::Do { op, args, on, done: String::new() }) }
    pub fn press(&mut self, room: i64, key: &str, label: &str, action: &'static str) { self.wants.push(Want::Key(Press { room, key: key.into(), label: label.into(), action })) }

    pub fn hit(&mut self, ui: &mut Ui, id: &str, name: &str, r: Rect, on: Option<bool>, able: bool) -> Hit { self.touch(ui, id, name, r, on, able, Sense::click()) }
    #[allow(clippy::too_many_arguments)]
    fn touch(&mut self, ui: &mut Ui, id: &str, name: &str, r: Rect, on: Option<bool>, able: bool, sense: Sense) -> Hit {
        let able = able && !self.covered;
        let resp = ui.interact(r, egui::Id::unique(("touch screen", id)), if able { sense } else { Sense::hover() });
        let label = said(name);
        resp.widget_info(|| match on { Some(on) => egui::WidgetInfo::selected(egui::Role::Button, able, on, &label), None => egui::WidgetInfo::labeled(egui::Role::Button, able, &label) });
        self.spot(ui, id, name, r);
        if resp.clicked() { self.hand.tapped = Some(id.into()) }
        Hit { down: able && resp.is_pointer_button_down_on(), over: able && resp.hovered(), focus: resp.has_focus(), resp }
    }
    /// Remembers where it stands: "Show me" points at it, and brings it into view first.
    fn spot(&mut self, ui: &mut Ui, id: &str, name: &str, r: Rect) {
        let seen = r.intersect(ui.clip_rect());
        let whole = seen.is_positive() && seen.height() > r.height() * 0.7;
        if !whole && self.hand.guide.as_ref().is_some_and(|g| g.points_at(id)) { ui.scroll_to_rect(r, Some(Align::Center)); ui.ctx().request_repaint() }
        if whole { self.hand.spots.push(Spot { id: id.into(), name: name.into(), rect: seen }) }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn tile(&mut self, ui: &mut Ui, id: &str, r: Rect, icon: Icon, ink: Color32, name: &str, sub: &str, on: bool, able: bool) -> bool {
        let h = self.hit(ui, id, name, r, Some(on), able);
        let ink = if !self.s.os4 { ink } else { Color32::WHITE };
        glass::tile(ui.painter(), &self.s, r, Face { icon, ink, name, sub, on, over: h.over, down: h.down, focus: h.focus, able });
        h.tapped()
    }
    /// A round button around `at`.
    #[allow(clippy::too_many_arguments)]
    pub fn round(&mut self, ui: &mut Ui, id: &str, name: &str, icon: Icon, ink: Color32, at: Pos2, half: f32, on: Option<bool>, able: bool, bare: bool) -> Hit {
        let r = Rect::from_center_size(at, vec2(half, half) * 2.0 * self.s.k);
        let h = self.hit(ui, id, name, r, on, able);
        glass::round(ui.painter(), &self.s, r, Round { icon, ink, on: on == Some(true), over: h.over, down: h.down, focus: h.focus, able, bare });
        h
    }
    #[allow(clippy::too_many_arguments)]
    pub fn key(&mut self, ui: &mut Ui, id: &str, name: &str, word: &str, icon: Icon, r: Rect, tone: Tone, able: bool) -> bool {
        let h = self.hit(ui, id, name, r, (tone == Tone::On).then_some(true), able);
        let look = match tone { Tone::Plain => (Color32::from_white_alpha(26), self.s.ink()), Tone::On => (glass::FOCUS, Color32::WHITE), Tone::Danger => (Color32::from_rgb(168, 40, 52), Color32::WHITE), Tone::Go => (Color32::from_rgb(38, 128, 172), Color32::WHITE) };
        glass::key(ui.painter(), &self.s, r, word, icon, look, (able, h.over, h.down, h.focus));
        h.tapped()
    }
    /// A level from 0 to `top`. The value comes once, when the finger is lifted; meanwhile it moves with it.
    #[allow(clippy::too_many_arguments)]
    pub fn slide(&mut self, ui: &mut Ui, id: &str, name: &str, key: Key, r: Rect, now: f32, top: f32, ink: Color32, able: bool) -> Option<i64> {
        // As high as a finger, whatever is drawn.
        let grab = r.expand2(vec2(0.0, (46.0 * self.s.k - r.height()).max(0.0) / 2.0));
        let h = self.touch(ui, id, name, grab, None, able, Sense::click_and_drag());
        let half = r.height() / 2.0;
        let mut out = None;
        if h.down && let Some(p) = h.resp.interact_pointer_pos() { self.hand.sliding = Some((key, ((p.x - r.left() - half) / (r.width() - 2.0 * half) * top).clamp(0.0, top).round())) }
        else if let Some((_, v)) = self.hand.sliding.take_if(|s| s.0 == key) { out = Some(v) }
        if h.focus {
            ui.memory_mut(|m| m.set_focus_lock_filter(h.resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            let step = ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) as f32 - i.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) as f32);
            if step != 0.0 { out = Some((now + step * 5.0).clamp(0.0, top)) }
        }
        let v = self.level(key, now);
        let label = said(name);
        h.resp.widget_info(|| egui::WidgetInfo::slider(able, v as f64, &label));
        glass::pill(ui.painter(), &self.s, r, v / top, if able { ink } else { glass::DIM }, h.over || h.down, h.focus);
        out.filter(|v| (v - now).abs() >= 0.5).map(|v| v as i64)
    }
    /// The level the finger is on, else the one that is so.
    pub fn level(&self, key: Key, now: f32) -> f32 { self.hand.sliding.filter(|s| s.0 == key).map_or(now, |s| s.1) }

    /// A part of the page that scrolls under the finger when it is higher than its place. `add` gets the upper left corner.
    pub fn list(&mut self, ui: &mut Ui, id: &str, r: Rect, high: f32, add: impl FnOnce(&mut Self, &mut Ui, Scr)) {
        let mut u = ui.new_child(UiBuilder::new().id_salt(("list", id)).max_rect(r));
        u.set_clip_rect(r.intersect(ui.clip_rect()));
        u.spacing_mut().scroll = egui::style::ScrollStyle::floating();
        ScrollArea::vertical().id_salt(("touch list", id)).auto_shrink([false, false]).scroll_source(ScrollSource { drag: DragScroll::Always, ..Default::default() }).show(&mut u, |ui| {
            let (a, _) = ui.allocate_exact_size(vec2(r.width(), high * self.s.k), Sense::hover());
            let at = Scr { at: a.min, ..self.s };
            add(self, ui, at)
        });
    }
    /// In the middle of the page: what is so instead of a list. `true`: its button was tapped.
    pub fn note(&mut self, ui: &mut Ui, icon: Icon, title: &str, text: &str, button: Option<(&str, &str)>) -> bool {
        let (s, p) = (self.s, ui.painter().clone());
        let y = if button.is_some() { 190.0 } else { 220.0 };
        icon.paint(&p, s.p(W / 2.0, y), 58.0 * s.k, glass::DIM);
        let h = glass::words(&p, s.p(W / 2.0, y + 48.0), title, s.strong(25.0), s.ink(), 760.0 * s.k, 2);
        let t = glass::words(&p, s.p(W / 2.0, y + 58.0) + vec2(0.0, h), text, s.font(18.0), glass::DIM, 700.0 * s.k, 5);
        let Some((id, word)) = button else { return false };
        let r = Rect::from_center_size(s.p(W / 2.0, y + 106.0) + vec2(0.0, h + t), vec2(300.0, 56.0) * s.k);
        self.key(ui, id, word, word, Icon::None, r, Tone::Go, true)
    }
    /// The line above a page: the way back, its name, the way home, and the clock.
    pub fn head(&mut self, ui: &mut Ui, title: &str) {
        let s = self.s;
        if self.round(ui, "nav:back", "Back", Icon::Left, s.ink(), s.p(36.0, HEAD / 2.0), 25.0, None, true, true).tapped() { self.hand.back() }
        let room = self.room().map(|r| r.name.clone()).unwrap_or_default();
        let t = glass::text(ui.painter(), s.p(74.0, HEAD / 2.0), Align2::LEFT_CENTER, title, s.strong(25.0), s.ink(), 440.0 * s.k);
        if room != title { glass::text(ui.painter(), pos2(t.right() + 14.0 * s.k, s.p(0.0, HEAD / 2.0 + 2.0).y), Align2::LEFT_CENTER, &room, s.font(18.0), glass::DIM, 240.0 * s.k); }
        self.clock(ui);
        if self.round(ui, "nav:home", "Home", Icon::Building, s.ink(), s.p(856.0, HEAD / 2.0), 25.0, None, true, true).tapped() { self.hand.home() }
    }
    pub fn clock(&mut self, ui: &mut Ui) { let s = self.s; glass::text(ui.painter(), s.p(W - 30.0, HEAD / 2.0), Align2::RIGHT_CENTER, &self.now, s.font(20.0), s.ink(), 130.0 * s.k); }
    /// Look only: it can be seen, and what a tap would do is not done. In Practice nothing is real, so all of it works.
    pub fn free(&self) -> bool { self.f.practice || !self.f.locked }
}
