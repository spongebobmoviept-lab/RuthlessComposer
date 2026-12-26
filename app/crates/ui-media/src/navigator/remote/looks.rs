//! How the remotes look: drawn by us after the front of the real Halo, Halo Touch and SR-260, in their own measure
//! (a unit is about a tenth of a millimetre and a bit). A remote is dark in both themes, as the real one is.
use super::pages::{self, Go, Line, Page};
use super::{Pad, Remote, select};
use crate::live::Live;
use crate::navigator::Want;
use area::json;
use egui::epaint::{Mesh, PathShape};
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use kit::theme::{medium, semibold};
use kit::{Icon, colors};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Halo, Touch, Sr260 }
impl Kind {
    /// Width and height of the body.
    pub fn size(self) -> (f32, f32) { match self { Kind::Halo => (325.0, 1450.0), Kind::Touch => (378.0, 1489.0), Kind::Sr260 => (410.0, 1594.0) } }
}
/// Above the body: the Halo's room off key sits on its top edge.
pub const HEAD: f32 = 30.0;

const INK: Color32 = Color32::from_rgb(226, 226, 228);
const DIM: Color32 = Color32::from_rgb(112, 112, 116);
const KEY: Color32 = Color32::from_rgb(41, 41, 43);
const CYAN: Color32 = Color32::from_rgb(92, 190, 226);

/// How a key is cut.
#[derive(Clone, Copy, PartialEq)]
enum Cut { Pill, /** The three parts of a joined key. */ Left, Middle, Right, /** SR-260. */ Block, Oval, /** No key of its own is seen: a part of a plate or a ring. */ Zone }
/// What is on a key.
#[derive(Clone, Copy)]
enum Sign<'a> {
    Text(&'a str, f32), Bold(&'a str, f32), Pair(&'a str, &'a str), Glyph(Icon, f32), None,
    Dash, Screen, Rewind, Forward, Back, Play, Next, Record, Pause, Stop, Page(bool), Dots, Points(usize), Bar(Color32), Glow(&'a str, Color32),
    Solid(&'a str), PageWord(bool),
}

struct Pen<'a> { p: &'a Painter, k: f32, /** How wide a word may be: it gets smaller rather than run over its key. */ wide: f32 }
impl Pen<'_> {
    fn text(&self, at: Pos2, s: &str, size: f32, family: FontFamily, ink: Color32) { self.word(at, Align2::CENTER_CENTER, s, size, family, ink, self.wide) }
    #[allow(clippy::too_many_arguments)]
    fn word(&self, at: Pos2, to: Align2, s: &str, size: f32, family: FontFamily, ink: Color32, wide: f32) {
        let size = (size * self.k).max(8.0);
        let is = self.p.layout_no_wrap(s.to_string(), FontId::new(size, family.clone()), ink).size().x;
        self.p.text(at, to, s, FontId::new(if is > wide { (size * wide / is).max(6.0) } else { size }, family), ink);
    }
    fn line(&self, at: Pos2, pts: &[(f32, f32)], ink: Color32) { self.p.add(Shape::line(pts.iter().map(|&(x, y)| at + vec2(x, y) * self.k).collect(), Stroke::new((1.9 * self.k).max(1.1), ink))); }
    fn closed(&self, at: Pos2, pts: &[(f32, f32)], ink: Color32) { self.p.add(Shape::closed_line(pts.iter().map(|&(x, y)| at + vec2(x, y) * self.k).collect(), Stroke::new((1.9 * self.k).max(1.1), ink))); }
    fn solid(&self, at: Pos2, pts: &[(f32, f32)], ink: Color32) { self.p.add(PathShape::convex_polygon(pts.iter().map(|&(x, y)| at + vec2(x, y) * self.k).collect(), ink, Stroke::NONE)); }
    fn dot(&self, at: Pos2, x: f32, y: f32, r: f32, ink: Color32) { self.p.circle_filled(at + vec2(x, y) * self.k, r * self.k, ink); }
    /// The SR-260 has no plus and minus on VOL: three waves for louder, one for softer.
    fn waves(&self, at: Pos2, loud: bool, ink: Color32) {
        for r in if loud { &[8.0, 15.0, 22.0][..] } else { &[13.0] } {
            let arc = (0..=10).map(|i| at + (vec2(0.0, if loud { 12.0 } else { 9.0 }) + egui::Vec2::angled(-2.3 + 1.46 * i as f32 / 10.0) * *r) * self.k).collect();
            self.p.add(Shape::line(arc, Stroke::new((2.6 * self.k).max(1.2), ink)));
        }
    }
    fn sign(&self, at: Pos2, s: Sign, ink: Color32) {
        match s {
            Sign::None => {}
            Sign::Text(t, z) => self.text(at, t, z, FontFamily::Proportional, ink),
            Sign::Bold(t, z) => self.text(at, t, z, semibold(), ink),
            Sign::Pair(a, b) => {
                self.word(at + vec2(-35.0, 0.0) * self.k, Align2::LEFT_CENTER, a, 20.0, semibold(), ink, self.wide);
                self.word(at + vec2(38.0, 0.0) * self.k, Align2::RIGHT_CENTER, b, 17.0, semibold(), ink, 50.0 * self.k)
            }
            Sign::Glyph(i, z) => i.paint(self.p, at, z * self.k, ink),
            Sign::Glow(t, col) => self.text(at, t, 26.0, medium(), col),
            Sign::Dash => self.line(at, &[(-7.0, 0.0), (7.0, 0.0)], ink),
            Sign::Screen => { self.closed(at + vec2(0.0, -2.0) * self.k, &[(-10.0, -7.0), (10.0, -7.0), (10.0, 7.0), (-10.0, 7.0)], ink); self.line(at, &[(-4.0, 10.0), (4.0, 10.0)], ink) }
            Sign::Rewind => for x in [-8.0, 0.0] { self.line(at, &[(x + 7.0, -8.0), (x, 0.0), (x + 7.0, 8.0)], ink) },
            Sign::Forward => for x in [8.0, 0.0] { self.line(at, &[(x - 7.0, -8.0), (x, 0.0), (x - 7.0, 8.0)], ink) },
            Sign::Back => { self.line(at, &[(-7.0, -8.0), (-7.0, 8.0)], ink); self.line(at, &[(7.0, -8.0), (-2.0, 0.0), (7.0, 8.0)], ink) }
            Sign::Next => { self.line(at, &[(7.0, -8.0), (7.0, 8.0)], ink); self.line(at, &[(-7.0, -8.0), (2.0, 0.0), (-7.0, 8.0)], ink) }
            Sign::Play => self.closed(at, &[(-6.0, -9.0), (9.0, 0.0), (-6.0, 9.0)], ink),
            Sign::Record => { self.p.circle_stroke(at, 7.0 * self.k, Stroke::new((1.9 * self.k).max(1.1), ink)); }
            Sign::Pause => for x in [-4.0, 4.0] { self.line(at, &[(x, -7.0), (x, 7.0)], ink) },
            Sign::Stop => self.closed(at, &[(-6.5, -6.5), (6.5, -6.5), (6.5, 6.5), (-6.5, 6.5)], ink),
            Sign::Page(up) => { self.text(at - vec2(8.0, 0.0) * self.k, "PG", 18.0, FontFamily::Proportional, ink); let d = if up { 1.0 } else { -1.0 }; self.line(at, &[(7.0, 3.0 * d), (13.0, -3.5 * d), (19.0, 3.0 * d)], ink) }
            Sign::Dots => for (x, y, col) in [(0.0, -7.0, Color32::from_rgb(52, 178, 82)), (-7.0, 0.0, Color32::from_rgb(222, 62, 58)), (7.0, 0.0, Color32::from_rgb(66, 120, 232)), (0.0, 7.0, Color32::from_rgb(236, 190, 52))] { self.dot(at, x, y, 3.6, if ink == INK { col } else { col.gamma_multiply(0.4) }) },
            Sign::Points(n) => for i in 0..n { self.dot(at, (i as f32 - (n as f32 - 1.0) / 2.0) * 14.0, 0.0, 3.4, ink) },
            Sign::Bar(col) => { self.p.rect_filled(Rect::from_center_size(at, vec2(42.0, 4.5) * self.k), CornerRadius::same(1), if ink == INK { col } else { col.gamma_multiply(0.4) }); }
            Sign::PageWord(up) => {
                let (tx, wx) = if up { (-22.0, 6.0) } else { (22.0, -6.0) };
                self.word(at + vec2(wx, 0.0) * self.k, Align2::CENTER_CENTER, "PAGE", 16.0, semibold(), ink, 44.0 * self.k);
                let d = if up { -1.0 } else { 1.0 };
                self.solid(at + vec2(tx, 0.0) * self.k, &[(-5.0, -5.0 * d), (5.0, -5.0 * d), (0.0, 6.0 * d)], ink)
            }
            Sign::Solid(what) => match what {
                "rewind" => for x in [-12.0, 0.0] { self.solid(at, &[(x + 12.0, -8.0), (x + 12.0, 8.0), (x, 0.0)], ink) },
                "forward" => for x in [-12.0, 0.0] { self.solid(at, &[(x, -8.0), (x + 12.0, 0.0), (x, 8.0)], ink) },
                "back" => { self.solid(at, &[(-8.0, -9.0), (-4.5, -9.0), (-4.5, 9.0), (-8.0, 9.0)], ink); self.solid(at, &[(8.0, -9.0), (8.0, 9.0), (-4.0, 0.0)], ink) }
                "next" => { self.solid(at, &[(4.5, -9.0), (8.0, -9.0), (8.0, 9.0), (4.5, 9.0)], ink); self.solid(at, &[(-8.0, -9.0), (4.0, 0.0), (-8.0, 9.0)], ink) }
                "play" => self.solid(at, &[(-12.0, -13.0), (15.0, 0.0), (-12.0, 13.0)], ink),
                "pause" => for x in [-9.0, 3.0] { self.solid(at, &[(x, -11.0), (x + 5.5, -11.0), (x + 5.5, 11.0), (x, 11.0)], ink) },
                "stop" => self.solid(at, &[(-9.0, -9.0), (9.0, -9.0), (9.0, 9.0), (-9.0, 9.0)], ink),
                "record" => self.dot(at, 0.0, 0.0, 9.0, if ink == INK { Color32::from_rgb(226, 48, 44) } else { DIM }),
                "up" => self.solid(at, &[(-8.0, 6.0), (0.0, -8.0), (8.0, 6.0)], ink),
                "down" => self.solid(at, &[(-8.0, -6.0), (8.0, -6.0), (0.0, 8.0)], ink),
                "left" => self.solid(at, &[(6.0, -8.0), (6.0, 8.0), (-8.0, 0.0)], ink),
                _ => self.solid(at, &[(-6.0, -8.0), (8.0, 0.0), (-6.0, 8.0)], ink),
            },
        }
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 { let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)) as u8; Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b())) }
/// A ring whose color goes round with the angle, as light does on turned metal. Angles from the right, clockwise.
fn turned(p: &Painter, at: Pos2, from: f32, to: f32, a0: f32, a1: f32, col: impl Fn(f32) -> Color32) {
    let n = 120;
    let mut m = Mesh::default();
    for i in 0..=n {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        let d = egui::Vec2::angled(a);
        m.colored_vertex(at + d * from, col(a)); m.colored_vertex(at + d * to, col(a));
        if i > 0 { let b = i as u32 * 2; m.add_triangle(b - 2, b - 1, b); m.add_triangle(b - 1, b, b + 1) }
    }
    p.add(Shape::mesh(m));
}
/// A field with a color in every corner: left and right above, left and right below.
fn field(p: &Painter, r: Rect, c: [Color32; 4]) {
    let mut m = Mesh::default();
    for (at, c) in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()].into_iter().zip(c) { m.colored_vertex(at, c) }
    m.add_triangle(0, 1, 2); m.add_triangle(1, 2, 3);
    p.add(Shape::mesh(m));
}

/// One key under construction: where it is, and how it feels right now.
struct Touch { r: Rect, resp: Response, on: bool, lit: bool }

impl Remote {
    fn spot(&self, ui: &Ui, pad: &Pad, id: &str, at: (f32, f32, f32, f32)) -> Touch {
        let r = Rect::from_center_size(pad.origin + vec2(at.0, at.1) * pad.k, vec2(at.2, at.3) * pad.k);
        let known = pad.find(id);
        let on = known.is_some() && (pad.room.is_some() && !pad.locked || self.lists(pad.kind, id));
        let label = known.map_or(id.to_string(), |k| k.label);
        let resp = ui.interact(r, ui.scope_id().with(("key", id)), if on { Sense::click() } else { Sense::hover() });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, &label));
        let lit = self.flash.as_ref().is_some_and(|(k, _)| k == id) || resp.is_pointer_button_down_on();
        Touch { r, resp, on, lit }
    }
    fn after(&mut self, t: Touch, pad: &Pad, id: &str, wants: &mut Vec<Want>) {
        if !t.on { t.resp.on_hover_text(if pad.locked { crate::LOOK_ONLY } else if pad.room.is_none() { "Select a room first" } else { "This key is not in the controller's list" }); return }
        let Some(key) = pad.find(id) else { return };
        self.hands(&t.resp, pad, &key, wants);
        if self.in_list(pad.kind) && let Some(does) = match id { "up" => Some("moves up in the list"), "down" => Some("moves down in the list"), "select" => Some("picks the marked line"), _ => None } { t.resp.on_hover_text(format!("{}: {does}. Without a list it sends {}", key.label, key.command)); return }
        if let Some(h) = pad.halo.filter(|_| pad.button(id).is_some()) {
            let what = if key.command.is_empty() { "sends nothing to the room".to_string() } else { format!("sends {}", key.command) };
            t.resp.on_hover_text(format!("{}: {what}. As set on {}{}, under Properties", key.label, h.name, h.room_name.as_ref().map_or(String::new(), |r| format!(" ({r})"))));
            return;
        }
        t.resp.on_hover_text(format!("{}: sends {}{}", key.label, key.command, if key.holdable { ". Can be held" } else { "" }));
    }
    #[allow(clippy::too_many_arguments)]
    fn key(&mut self, ui: &Ui, pad: &Pad, id: &str, at: (f32, f32, f32, f32), cut: Cut, sign: Sign, wants: &mut Vec<Want>) {
        let t = self.spot(ui, pad, id, at);
        cap(ui, pad.k, t.r, cut, t.lit, t.on && t.resp.hovered(), t.resp.has_focus());
        Pen { p: ui.painter(), k: pad.k, wide: t.r.width() - 3.0 }.sign(t.r.center(), sign, if t.on { INK } else { DIM });
        self.after(t, pad, id, wants);
    }
    /// A key of the remote itself: it changes what its screen shows and sends nothing.
    #[allow(clippy::too_many_arguments)]
    fn own(&self, ui: &Ui, pad: &Pad, name: &str, at: (f32, f32, f32, f32), cut: Cut, sign: Sign, on: bool, tip: &str) -> bool {
        let r = Rect::from_center_size(pad.origin + vec2(at.0, at.1) * pad.k, vec2(at.2, at.3) * pad.k);
        let resp = ui.interact(r, ui.scope_id().with(("own", name)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
        cap(ui, pad.k, r, cut, resp.is_pointer_button_down_on(), resp.hovered(), resp.has_focus());
        Pen { p: ui.painter(), k: pad.k, wide: r.width() - 3.0 }.sign(r.center(), sign, INK);
        resp.on_hover_text(tip).clicked()
    }
    fn off(&self, ui: &Ui, live: &Live, pad: &Pad, at: (f32, f32, f32, f32), cut: Cut, word: bool, wants: &mut Vec<Want>) {
        let on = pad.room.and_then(|id| live.room(id)).filter(|_| !pad.locked);
        let r = Rect::from_center_size(pad.origin + vec2(at.0, at.1) * pad.k, vec2(at.2, at.3) * pad.k);
        let resp = ui.interact(r, ui.scope_id().with("off"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on.is_some(), "Turn the Room Off"));
        cap(ui, pad.k, r, cut, resp.is_pointer_button_down_on(), on.is_some() && resp.hovered(), resp.has_focus());
        let ink = if on.is_some() { INK } else { DIM };
        let pen = Pen { p: ui.painter(), k: pad.k, wide: r.width() - 3.0 };
        if word { pen.sign(r.center(), Sign::Bold("ROOM OFF", 15.5), ink) } else { pen.sign(r.center(), Sign::Glyph(Icon::Power, 17.0), if on.is_some() { Color32::from_rgb(236, 92, 84) } else { DIM }) }
        if let Some(room) = on && resp.clicked() { wants.push(crate::navigator::room::turn_off(room)) }
        resp.on_hover_text(match on { Some(r) if r.av.playing().is_some() => crate::navigator::room::OFF_DOES, Some(_) => "Sends Room Off, also now that nothing is playing", None if pad.locked => crate::LOOK_ONLY, None => "Select a room first" });
    }

    /// What the room does, in a few words.
    fn doing(live: &Live, pad: &Pad) -> (String, bool) {
        let Some(r) = pad.room.and_then(|id| live.room(id)) else { return ("Pick a room to use the remote".into(), false) };
        let Some(d) = r.av.playing() else { return ("Nothing is on".into(), false) };
        let quiet = r.av.muted == Some(true);
        (match (r.av.level(), quiet) { (Some(v), true) => format!("{}, volume {v}, muted", live.name(d)), (Some(v), _) => format!("{}, volume {v}", live.name(d)), (_, true) => format!("{}, muted", live.name(d)), _ => live.name(d) }, quiet)
    }

    /// What the page that is open lists, and what to say when that is nothing.
    fn lines(&self, live: &Live, pad: &Pad) -> (Vec<Line>, &'static str) {
        let room = pad.room.and_then(|id| live.room(id));
        let (sr, menus) = (pad.kind == Kind::Sr260, pad.menus.as_deref());
        let empty = "This room's menu shows nothing here";
        match &self.page {
            Page::Home | Page::List => (pages::start(sr, room, live, pad.sources.map(|s| &**s), menus), ""),
            Page::Floors => (pages::places(live, pad.room), "There are no rooms yet"),
            Page::Rooms(floor) => (pages::rooms(live, floor.as_deref(), pad.room), "There are no rooms yet"),
            page @ (Page::Watch | Page::Listen) => match (room, pad.sources) {
                (None, _) => (vec![], "Select a room first"),
                (_, None) => (vec![], "Reading the menu..."),
                (Some(room), Some(s)) => { let watch = *page == Page::Watch; (pages::sources(room, if watch { &s.watch } else { &s.listen }, watch), empty) }
            },
            Page::Menu(key) => (pages::menu(key, live, menus), if menus.is_some() { empty } else if pad.no_menus { "This room did not give its menus" } else { "Reading the menu..." }),
        }
    }
    fn go(&mut self, go: Go, pad: &Pad, wants: &mut Vec<Want>) {
        let sr = pad.kind == Kind::Sr260;
        match go {
            Go::Page(p) => self.turn(p),
            Go::Room(id) => { wants.push(Want::Aim(id)); self.turn(Page::Home) }
            // The SR-260 goes back to the room, and its arrows to what was picked.
            Go::Watch(d) | Go::Listen(d) => { if let Some(room) = pad.room { wants.push(select(room, d, matches!(go, Go::Watch(_)))) } if sr { self.turn(Page::Home) } }
            Go::Light(id, on) => wants.push(Want::Do { op: "light", args: json!({ "id": id, "on": on }), on: id, done: String::new() }),
            Go::Camera(id, name) => wants.push(Want::Camera(id, name)),
            Go::Controls => if let Some(id) = pad.room { wants.push(Want::Controls(id)) },
        }
    }

    /// The screen: the start, what to watch or listen to, the rooms, or a menu of the room.
    fn screen(&mut self, ui: &mut Ui, live: &Live, pad: &Pad, r: Rect, wants: &mut Vec<Want>) {
        let (k, kind) = (pad.k, pad.kind);
        let sr = kind == Kind::Sr260;
        let home = self.page == Page::Home && !sr;
        let p = ui.painter_at(r);
        if home { field(&p, r, [Color32::from_rgb(58, 74, 158), Color32::from_rgb(150, 108, 196), Color32::from_rgb(56, 104, 186), Color32::from_rgb(92, 172, 236)]) }
        else if sr { field(&p, r, [Color32::from_rgb(8, 9, 12), Color32::from_rgb(14, 16, 20), Color32::from_rgb(44, 47, 56), Color32::from_rgb(10, 11, 14)]) }
        else { p.rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(9, 9, 11)); }
        let room = pad.room.and_then(|id| live.room(id));
        let size = |u: f32| (u * k).max(10.5);
        let write = |at: Pos2, s: &str, f: FontId, ink: Color32, wide: f32, mid: bool| { let g = p.layout_job(crate::clip(s, f, ink, wide)); let x = if mid { at.x - g.size().x / 2.0 } else { at.x }; p.galley(pos2(x, at.y - g.size().y / 2.0), g, ink); };
        let ink = if sr { CYAN } else { Color32::WHITE };
        let title = match &self.page { Page::Home => room.map_or("No room".to_string(), |r| r.name.clone()), page => page.title(pad.menus.as_deref()) };
        let floors = pages::floors(live).len();
        // The line at the top: the time. A list of the SR-260 has its title there, and the way back.
        let bar = r.top() + (15.0 * k).max(8.0);
        let under = r.top() + (30.0 * k).max(17.0);
        if sr && self.page != Page::Home {
            let area = Rect::from_min_max(r.min, pos2(r.right(), under));
            let resp = ui.interact(area, ui.scope_id().with("up"), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Back in the list"));
            Pen { p: &p, k: k.max(0.6), wide: f32::INFINITY }.line(pos2(r.left() + 9.0, bar), &[(4.0, -6.0), (-2.0, 0.0), (4.0, 6.0)], ink);
            write(pos2(r.center().x, bar), &title, FontId::new(size(16.0), medium()), if resp.hovered() { Color32::WHITE } else { ink }, r.width() - 34.0, true);
            if resp.has_focus() { p.rect_stroke(area, CornerRadius::ZERO, Stroke::new(1.5, colors().focus), StrokeKind::Inside); }
            if resp.on_hover_text("One step back").clicked() { self.turn(self.page.up(true, floors)) }
        } else { write(pos2(r.center().x, bar), &chrono::Local::now().format("%-I:%M %p").to_string(), FontId::proportional(size(15.0)), if sr { INK } else { ink }, r.width(), true) }
        if sr { p.hline(r.x_range(), under, Stroke::new(1.0, Color32::from_gray(70))); }
        let (doing, quiet) = Self::doing(live, pad);
        if sr && self.page == Page::Home {
            // The name of the room and what it does, whole: in two lines each if they are long.
            let lines = |s: String, f: FontId, ink: Color32| { let mut j = egui::text::LayoutJob::simple(s, f, ink, r.width() - 10.0); j.halign = egui::Align::Center; j.wrap.max_rows = 2; p.layout_job(j) };
            let a = lines(title, FontId::new(size(26.0), medium()), ink);
            let b = lines(doing, FontId::proportional(size(16.0)), if quiet { Color32::from_rgb(240, 190, 90) } else { ink });
            let gap = 8.0 * k;
            let y = (under + r.bottom()) / 2.0 - (a.size().y + gap + b.size().y) / 2.0 - 6.0 * k;
            let below = y + a.size().y + gap;
            p.galley(pos2(r.center().x, y), a, ink); p.galley(pos2(r.center().x, below), b, ink);
            return self.message(ui, r, sr, k);
        }
        let mut top = under + 2.0;
        if !sr {
            let wide = r.width() - 28.0 * k;
            let fit = |s: &str, u: f32, least: f32| { let is = p.layout_no_wrap(s.to_string(), FontId::proportional(size(u)), ink).size().x; FontId::proportional((size(u) * (wide / is.max(1.0)).min(1.0)).max(least)) };
            let head = Rect::from_min_max(pos2(r.left(), r.top() + 32.0 * k), pos2(r.right(), r.top() + 88.0 * k));
            ui.interact(head, ui.scope_id().with("head"), Sense::hover()).on_hover_text(format!("{title}\n{doing}"));
            write(pos2(r.left() + 20.0 * k, r.top() + 48.0 * k), &title, fit(&title, 27.0, 10.5), ink, wide, false);
            write(pos2(r.left() + 20.0 * k, r.top() + 75.0 * k), &doing, fit(&doing, 15.0, 8.5), if quiet { Color32::from_rgb(255, 205, 120) } else { Color32::from_rgb(214, 222, 240) }, wide, false);
            top = r.top() + 91.0 * k;
        }
        // Below: the names of the three custom buttons, or the way back of the Touch.
        let foot = match kind { Kind::Halo => 32.0, Kind::Touch => 46.0, Kind::Sr260 => 0.0 } * k;
        let list = Rect::from_min_max(pos2(r.left(), top), pos2(r.right(), r.bottom() - foot));
        let (lines, none) = self.lines(live, pad);
        self.line = self.line.min(lines.len().saturating_sub(1));
        let (at, picked) = (self.line, std::mem::take(&mut self.pick));
        let mut chosen = None;
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("screen", format!("{:?}", self.page))).max_rect(list.shrink2(vec2(if home { 14.0 * k } else { 6.0 * k }, 2.0))));
        u.shrink_clip_rect(list);
        kit::scroll(&mut u, "list", |ui| {
            ui.spacing_mut().item_spacing.y = if home { 7.0 * k } else { 1.0 };
            let look = if sr { Row::Line } else if home { Row::Card } else { Row::Plain };
            let note = |ui: &mut Ui, s: &str| { ui.add_space(4.0); ui.label(egui::RichText::new(s).size(size(15.0)).color(if sr { CYAN } else if home { Color32::from_rgb(226, 232, 246) } else { Color32::from_gray(190) })); };
            for (i, l) in lines.iter().enumerate() {
                let able = !(pad.locked && l.go.acts());
                let marked = sr && i == at;
                let resp = row(ui, k, look, l, marked, able);
                if marked && self.flash.as_ref().is_some_and(|(id, _)| matches!(id.as_str(), "up" | "down")) { resp.scroll_to_me(None) }
                if able && (resp.clicked() || marked && picked) { chosen = Some(l.go.clone()) }
                let tip = if !able { crate::LOOK_ONLY.to_string() } else { match &l.go {
                    Go::Page(_) if l.state.is_empty() => continue, Go::Page(_) => format!("{}: {}", l.name, l.state),
                    Go::Light(_, true) => format!("Turns {} on", l.name), Go::Light(_, false) => format!("Turns {} off", l.name),
                    Go::Controls => format!("{}{}. Opens the room, its controls are there", l.name, if l.state.is_empty() { String::new() } else { format!(": {}", l.state) }),
                    Go::Camera(..) => "Shows the picture".into(),
                    // Only a name that may be cut is said again.
                    _ if l.name.chars().count() < 18 => continue, _ => l.name.clone(),
                } };
                resp.on_hover_text(tip);
            }
            if lines.is_empty() { note(ui, none) }
            if home && pad.no_menus { note(ui, "This room did not give its menus") }
            // The controller has no answer that says which Favorites a room has.
            if home && kind == Kind::Touch { note(ui, "Favorites are only on the real remote") }
        });
        if let Some(go) = chosen { self.go(go, pad, wants) }
        if kind == Kind::Halo {
            let strip = Rect::from_min_max(pos2(r.left(), r.bottom() - foot), r.max);
            p.rect_filled(strip, CornerRadius::ZERO, Color32::from_rgb(10, 10, 12));
            let names = ["custom_1", "custom_2", "custom_3"].map(|id| pad.find(id).map_or(String::new(), |k| k.label).to_uppercase());
            let (wide, want) = (strip.width() / 3.0 - 5.0, (15.0 * k).max(9.0));
            // All three in one size, smaller rather than cut.
            let widest = names.iter().map(|n| p.layout_no_wrap(n.clone(), FontId::proportional(want), INK).size().x).fold(1.0, f32::max);
            let font = FontId::proportional(want * (wide / widest).min(1.0));
            for (i, name) in names.iter().enumerate() { write(pos2(strip.left() + strip.width() * (i as f32 + 0.5) / 3.0, strip.center().y), name, font.clone(), INK, wide + 4.0, true) }
        }
        if kind == Kind::Touch {
            let strip = Rect::from_min_max(pos2(r.left(), r.bottom() - foot), r.max);
            p.rect_filled(strip, CornerRadius::ZERO, Color32::from_rgb(10, 10, 12));
            for (x, name, icon, tip) in [(0.38, "Back on the screen", Icon::Undo, "One step back"), (0.62, "Start of the screen", Icon::Grid, "The menus of this room")] {
                let b = Rect::from_center_size(pos2(strip.left() + strip.width() * x, strip.center().y), vec2(44.0, 40.0) * k);
                let resp = ui.interact(b, ui.scope_id().with(name), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                icon.paint(ui.painter(), b.center(), 22.0 * k, if resp.hovered() { Color32::WHITE } else { Color32::from_gray(170) });
                if resp.has_focus() { ui.painter().rect_stroke(b, CornerRadius::same(4), Stroke::new(1.5, colors().focus), StrokeKind::Inside); }
                if resp.on_hover_text(tip).clicked() { let to = if icon == Icon::Undo { self.page.up(false, floors) } else { Page::Home }; self.turn(to) }
            }
        }
        self.message(ui, r, sr, k)
    }
    /// What was sent, or why not, whole, in as many lines as it takes: over the time at the top, or at the bottom of a
    /// list of the SR-260, which has its title and the way back at the top.
    fn message(&self, ui: &Ui, r: Rect, sr: bool, k: f32) {
        let Some(w) = &self.said else { return };
        let p = ui.painter_at(r);
        let ink = if !w.ok { Color32::from_rgb(255, 150, 140) } else if sr { CYAN } else { Color32::WHITE };
        let mut job = egui::text::LayoutJob::simple(w.text.clone(), FontId::new((15.0 * k).max(10.5), medium()), ink, r.width() - 10.0);
        job.halign = egui::Align::Center;
        let g = p.layout_job(job);
        let high = (g.size().y + 2.0).max((30.0 * k).max(17.0));
        let top = if self.in_list(if sr { Kind::Sr260 } else { Kind::Halo }) { r.bottom() - high } else { r.top() };
        let band = Rect::from_min_size(pos2(r.left(), top), vec2(r.width(), high));
        ui.interact(band, ui.scope_id().with("said"), Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &w.text));
        p.rect_filled(band, CornerRadius::ZERO, if w.ok { Color32::from_rgb(14, 18, 30) } else { Color32::from_rgb(52, 16, 16) });
        p.galley(pos2(r.center().x, top + (high - g.size().y) / 2.0), g, ink);
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, live: &Live, pad: &Pad, wants: &mut Vec<Want>) {
        // A page of another remote is not carried over.
        if matches!(self.page, Page::List | Page::Floors) && pad.kind != Kind::Sr260 { self.turn(Page::Home) }
        if pad.kind == Kind::Sr260 { self.sr260(ui, live, pad, wants) } else { self.halo(ui, live, pad, wants) }
    }

    fn halo(&mut self, ui: &mut Ui, live: &Live, pad: &Pad, wants: &mut Vec<Want>) {
        let (k, kind) = (pad.k, pad.kind);
        let (w, h) = kind.size();
        let touch = kind == Kind::Touch;
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pad.origin + vec2(x0, y0) * k, pad.origin + vec2(x1, y1) * k);
        // Columns, the size of a key, the rows from "Back" down, the plate and the ring.
        let (x, key, part) = if touch { ([79.0, 186.0, 292.0], (98.0, 50.0), 103.0) } else { ([66.0, 164.0, 262.0], (84.0, 43.0), 94.0) };
        self.off(ui, live, pad, (w * 0.79, -7.0, 66.0, 22.0), Cut::Block, false, wants);
        body(ui, r(0.0, 0.0, w, h), 9.0 * k);
        // The glass over the screen, and the seam under it.
        let (glass, seam) = if touch { (r(11.0, 6.0, w - 11.0, 592.0), 604.0) } else { (r(6.0, 6.0, w - 6.0, 432.0), 438.0) };
        ui.painter().rect_filled(glass, CornerRadius::same((6.0 * k) as u8), Color32::from_rgb(17, 17, 19));
        if !touch { ui.painter().hline(r(0.0, 0.0, w, h).x_range(), pad.origin.y + seam * k, Stroke::new(1.0, Color32::from_rgb(20, 20, 21))); }
        self.screen(ui, live, pad, if touch { r(24.0, 14.0, 354.0, 582.0) } else { r(23.0, 32.0, 310.0, 407.0) }, wants);
        let size = |x: f32, y: f32| (x, y, key.0, key.1);
        let three = |x: [f32; 3], i: usize, y: f32| (x[1] + (i as f32 - 1.0) * part, y, part, key.1);
        const CUTS: [Cut; 3] = [Cut::Left, Cut::Middle, Cut::Right];
        let word = if touch { 20.0 } else { 18.5 };
        if !touch {
            for (i, id) in ["custom_1", "custom_2", "custom_3"].into_iter().enumerate() { self.key(ui, pad, id, size(x[i], 488.0), Cut::Pill, Sign::Dash, wants) }
            for (i, (name, page, tip)) in [("Watch", Page::Watch, "What this room can watch"), ("Home", Page::Home, "Back to the start: rooms, Watch, Listen and the menus of this room"), ("Listen", Page::Listen, "What this room can listen to")].into_iter().enumerate() {
                if self.own(ui, pad, name, three(x, i, 542.0), CUTS[i], Sign::Text(["WATCH", "HOME", "LISTEN"][i], word), self.page == page, tip) { self.turn(page) }
            }
        }
        let y = if touch { [636.0, 913.0, 974.0, 1076.0, 1137.0, 1196.0] } else { [596.0, 833.0, 888.0, 956.0, 1013.0, 1067.0] };
        self.key(ui, pad, "back", size(x[0], y[0]), Cut::Pill, Sign::Text("BACK", word), wants);
        self.key(ui, pad, "control4", size(x[1], y[0]), Cut::Pill, Sign::Screen, wants);
        self.key(ui, pad, "menu", size(x[2], y[0]), Cut::Pill, Sign::Text("MENU", word), wants);
        // The plate that rocks: volume at the left, channel at the right; the metal ring lies on it.
        let (plate, mid, out, inner) = if touch { ((26.0, 696.0, 346.0, 862.0), 779.0, 98.0, 42.0) } else { ((24.0, 645.0, 306.0, 786.0), 715.0, 85.0, 38.0) };
        cap(ui, k, r(plate.0, plate.1, plate.2, plate.3), Cut::Block, false, false, false);
        let half = (plate.3 - plate.1) / 2.0;
        let side = x[1] - out - plate.0 + 14.0;
        for (at, label, up, down) in [(plate.0 + side / 2.0, "VOL", "vol_up", "vol_down"), (plate.2 - side / 2.0, "CH", "ch_up", "ch_down")] {
            self.zone(ui, pad, up, (at, mid - half / 2.0, side, half), Sign::Text("+", 24.0), wants);
            self.zone(ui, pad, down, (at, mid + half / 2.0, side, half), Sign::Text("\u{2212}", 24.0), wants);
            let x = if label == "VOL" { plate.0 + 32.0 } else { plate.2 - 30.0 };
            Pen { p: ui.painter(), k, wide: f32::INFINITY }.text(pad.origin + vec2(x, mid) * k, label, word, FontFamily::Proportional, INK);
        }
        let c = pad.origin + vec2(x[1], mid) * k;
        ui.painter().circle_filled(c, (out + 3.0) * k, Color32::from_rgb(20, 20, 21));
        let (dark, bright) = (Color32::from_rgb(50, 45, 45), Color32::from_rgb(170, 158, 154));
        turned(ui.painter(), c, inner * k, out * k, 0.0, std::f32::consts::TAU, |a| { let s = (a * 2.0 + 0.9).cos() * 0.5 + 0.5; mix(dark, bright, s.powi(3) * 0.85 + 0.08 * ((a * 7.0).sin() * 0.5 + 0.5)) });
        for i in 1..9 { ui.painter().circle_stroke(c, (inner + (out - inner) * i as f32 / 9.0) * k, Stroke::new(0.6, Color32::from_black_alpha(34))); }
        ui.painter().circle_stroke(c, out * k, Stroke::new(1.0, Color32::from_rgb(120, 112, 110)));
        self.ring(ui, pad, (x[1], mid), inner, out, wants);
        self.key(ui, pad, "select", (x[1], mid, inner * 2.0, inner * 2.0), Cut::Oval, Sign::None, wants);
        self.key(ui, pad, "mute", size(x[0], y[1]), Cut::Pill, Sign::Text("MUTE", word), wants);
        self.voice(ui, pad, size(x[1], y[1]));
        self.key(ui, pad, "recall", size(x[2], y[1]), Cut::Pill, Sign::Text("PREV", word), wants);
        for (i, (id, s)) in [("page_up", Sign::Page(true)), ("guide", Sign::Text("GUIDE", word)), ("page_down", Sign::Page(false))].into_iter().enumerate() { self.key(ui, pad, id, three(x, i, y[2]), CUTS[i], s, wants) }
        for (i, (id, s)) in [("rewind", Sign::Rewind), ("dvr", Sign::Text("DVR", word)), ("forward", Sign::Forward)].into_iter().enumerate() { self.key(ui, pad, id, size(x[i], y[3]), Cut::Pill, s, wants) }
        for (i, (id, s)) in [("skip_back", Sign::Back), ("play", Sign::Play), ("skip_forward", Sign::Next)].into_iter().enumerate() { self.key(ui, pad, id, three(x, i, y[4]), CUTS[i], s, wants) }
        for (i, (id, s)) in [("record", Sign::Record), ("pause", Sign::Pause), ("stop", Sign::Stop)].into_iter().enumerate() { self.key(ui, pad, id, size(x[i], y[5]), Cut::Pill, s, wants) }
        four(ui.painter(), pad.origin + vec2(x[1], if touch { 1405.0 } else { 1398.0 }) * k, 15.0 * k, Color32::from_rgb(20, 20, 21));
        if touch { return }
        // The digits. After the colour key 2, 4, 6 and 8 glow and are the coloured keys, for one press.
        let glow = |d: &str| match d { "2" => Some(("green", Color32::from_rgb(70, 206, 104))), "4" => Some(("red", Color32::from_rgb(244, 84, 78))), "6" => Some(("blue", Color32::from_rgb(92, 150, 255))), "8" => Some(("yellow", Color32::from_rgb(244, 204, 74))), _ => None };
        let before = wants.len();
        for (n, d) in ["1", "2", "3", "4", "5", "6", "7", "8", "9"].into_iter().enumerate() {
            let at = size(x[n % 3], [1137.0, 1192.0, 1247.0][n / 3]);
            match glow(d).filter(|_| self.glow) { Some((id, ink)) => self.key(ui, pad, id, at, Cut::Pill, Sign::Glow(d, ink), wants), None => self.key(ui, pad, d, at, Cut::Pill, Sign::Text(d, 26.0), wants) }
        }
        if wants[before..].iter().any(|w| matches!(w, Want::Key(p) if p.action == "pulse")) { self.glow = false }
        self.key(ui, pad, "info", size(x[0], 1304.0), Cut::Pill, Sign::Glyph(Icon::Info, 24.0), wants);
        self.key(ui, pad, "0", size(x[1], 1304.0), Cut::Pill, Sign::Text("0", 26.0), wants);
        if self.own(ui, pad, "Colors", size(x[2], 1304.0), Cut::Pill, Sign::Dots, self.glow, "Makes 2, 4, 6 and 8 the green, red, blue and yellow keys") { self.glow = !self.glow }
    }
    /// Up, down, left and right on a ring. They light up under the pointer.
    fn ring(&mut self, ui: &Ui, pad: &Pad, at: (f32, f32), inner: f32, out: f32, wants: &mut Vec<Want>) {
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
        let (m, d) = ((inner + out) / 2.0, out - inner);
        for (id, dx, dy, a) in [("right", m, 0.0, 0.0), ("down", 0.0, m, FRAC_PI_2), ("left", -m, 0.0, PI), ("up", 0.0, -m, -FRAC_PI_2)] {
            let long = out * 1.1;
            let t = self.spot(ui, pad, id, (at.0 + dx, at.1 + dy, if dx == 0.0 { long } else { d }, if dx == 0.0 { d } else { long }));
            if t.on && (t.lit || t.resp.hovered() || t.resp.has_focus()) {
                let c = pad.origin + vec2(at.0, at.1) * pad.k;
                turned(ui.painter(), c, inner * pad.k, out * pad.k, a - FRAC_PI_4, a + FRAC_PI_4, |_| Color32::from_white_alpha(if t.lit { 90 } else { 34 }));
                Pen { p: ui.painter(), k: pad.k, wide: f32::INFINITY }.sign(c + vec2(dx, dy) * pad.k, Sign::Solid(id), Color32::WHITE);
            }
            if t.resp.has_focus() {
                let c = pad.origin + vec2(at.0, at.1) * pad.k;
                let arc = |r: f32| (0..=16).map(move |i| c + egui::Vec2::angled(a - FRAC_PI_4 + FRAC_PI_2 * i as f32 / 16.0) * r * pad.k);
                ui.painter().add(Shape::closed_line(arc(out).chain(arc(inner).collect::<Vec<_>>().into_iter().rev()).collect(), Stroke::new(1.5, colors().focus)));
            }
            self.after(t, pad, id, wants);
        }
    }
    /// A part of a plate: its sign shows under the pointer, the real one has none.
    fn zone(&mut self, ui: &Ui, pad: &Pad, id: &str, at: (f32, f32, f32, f32), sign: Sign, wants: &mut Vec<Want>) {
        let t = self.spot(ui, pad, id, at);
        cap(ui, pad.k, t.r.shrink(4.0 * pad.k), Cut::Zone, t.lit, t.on && t.resp.hovered(), t.resp.has_focus());
        Pen { p: ui.painter(), k: pad.k, wide: f32::INFINITY }.sign(t.r.center(), sign, if t.on && (t.lit || t.resp.hovered()) { INK } else { Color32::from_gray(92) });
        self.after(t, pad, id, wants);
    }
    /// The key to talk stands where it is on the real one, and cannot do anything here.
    fn voice(&self, ui: &Ui, pad: &Pad, at: (f32, f32, f32, f32)) {
        let r = Rect::from_center_size(pad.origin + vec2(at.0, at.1) * pad.k, vec2(at.2, at.3) * pad.k);
        let resp = ui.interact(r, ui.scope_id().with("voice"), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, false, "Voice"));
        cap(ui, pad.k, r, Cut::Pill, false, false, false);
        Pen { p: ui.painter(), k: pad.k, wide: f32::INFINITY }.sign(r.center(), Sign::Glyph(Icon::Voice, 23.0), INK);
        resp.on_hover_text("Push to talk only works on the real remote");
    }

    fn sr260(&mut self, ui: &mut Ui, live: &Live, pad: &Pad, wants: &mut Vec<Want>) {
        let k = pad.k;
        let (w, h) = Kind::Sr260.size();
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pad.origin + vec2(x0, y0) * k, pad.origin + vec2(x1, y1) * k);
        body(ui, r(0.0, 0.0, w, h), 20.0 * k);
        // The glossy middle between two seams, a little narrower than the cap and the grip.
        let shine = r(4.0, 128.0, w - 4.0, 546.0);
        field(ui.painter(), shine, [Color32::from_rgb(30, 30, 33), Color32::from_rgb(12, 12, 13), Color32::from_rgb(14, 14, 15), Color32::from_rgb(20, 20, 22)]);
        ui.painter().rect_filled(r(40.0, 134.0, w - 40.0, 546.0), CornerRadius::same((8.0 * k) as u8), Color32::from_rgb(5, 5, 6));
        for y in [127.0, 547.0] { ui.painter().hline(r(0.0, 0.0, w, h).x_range(), pad.origin.y + y * k, Stroke::new(1.4, Color32::from_rgb(4, 4, 5))); ui.painter().hline(r(0.0, 0.0, w, h).x_range(), pad.origin.y + (y + 2.5) * k, Stroke::new(1.0, Color32::from_rgb(58, 58, 62))); }
        self.off(ui, live, pad, (323.0, 67.0, 92.0, 42.0), Cut::Block, true, wants);
        self.screen(ui, live, pad, r(69.0, 147.0, 344.0, 369.0), wants);
        for (name, x, page, tip) in [("Watch", 88.0, Page::Watch, "What this room can watch"), ("Listen", 321.0, Page::Listen, "What this room can listen to")] {
            if self.own(ui, pad, name, (x, 433.0, 92.0, 42.0), Cut::Block, Sign::Bold(if page == Page::Watch { "WATCH" } else { "LISTEN" }, 18.0), self.page == page, tip) { self.turn(if self.page == page { Page::Home } else { page }) }
        }
        // The red 4.
        let t = self.spot(ui, pad, "control4", (205.0, 434.0, 74.0, 74.0));
        let c = t.r.center();
        let red = if t.on { Color32::from_rgb(186, 26, 34) } else { Color32::from_rgb(110, 26, 30) };
        ui.painter().circle_filled(c, 37.0 * k, Color32::from_rgb(70, 10, 14));
        ui.painter().circle_filled(c, 35.0 * k, if t.lit { mix(red, Color32::WHITE, 0.35) } else if t.on && t.resp.hovered() { mix(red, Color32::WHITE, 0.15) } else { red });
        turned(ui.painter(), c, 0.0, 34.0 * k, std::f32::consts::PI, std::f32::consts::TAU, |_| Color32::from_white_alpha(18));
        four(ui.painter(), c, 21.0 * k, Color32::WHITE);
        if t.resp.has_focus() { ui.painter().circle_stroke(c, 40.0 * k, Stroke::new(1.5, colors().focus)); }
        self.after(t, pad, "control4", wants);
        const X: [f32; 4] = [73.0, 161.0, 249.0, 337.0];
        if self.own(ui, pad, "List", (X[0], 512.0, 60.0, 30.0), Cut::Block, Sign::Bold("LIST", 16.0), self.page == Page::List, "The menu of the remote: rooms, Watch, Listen and the menus of this room") { self.turn(if self.page == Page::Home { Page::List } else { Page::Home }) }
        for (i, id) in ["custom_1", "custom_2", "custom_3"].into_iter().enumerate() { self.key(ui, pad, id, (X[i + 1], 512.0, 60.0, 30.0), Cut::Block, Sign::Points(i + 1), wants) }
        for (i, (id, s)) in [("guide", Sign::Bold("GUIDE", 17.0)), ("page_up", Sign::PageWord(true)), ("page_down", Sign::PageWord(false)), ("recall", Sign::Bold("PREV", 17.0))].into_iter().enumerate() { self.key(ui, pad, id, (X[i], 593.0, 66.0, 42.0), Cut::Block, s, wants) }
        // The two long rockers and the ring.
        for (x, word, up, down) in [(67.0, "VOL", "vol_up", "vol_down"), (343.0, "CH", "ch_up", "ch_down")] {
            cap(ui, k, r(x - 27.0, 644.0, x + 27.0, 826.0), Cut::Block, false, false, false);
            for (id, y, s) in [(up, 690.0, "+"), (down, 780.0, "\u{2212}")] {
                let t = self.spot(ui, pad, id, (x, y, 54.0, 90.0));
                cap(ui, k, t.r.shrink(3.0 * k), Cut::Zone, t.lit, t.on && t.resp.hovered(), t.resp.has_focus());
                let ink = if t.on { INK } else { DIM };
                let (a, b) = if s == "+" { (-26.0, -7.0) } else { (24.0, 6.0) };
                let pen = Pen { p: ui.painter(), k, wide: f32::INFINITY };
                if word == "CH" { pen.text(t.r.center() + vec2(0.0, a) * k, s, 24.0, semibold(), ink) } else { pen.waves(t.r.center() + vec2(0.0, a) * k, id == "vol_up", ink) }
                pen.text(t.r.center() + vec2(0.0, b) * k, word, 17.0, semibold(), ink);
                self.after(t, pad, id, wants);
            }
        }
        let c = pad.origin + vec2(205.0, 734.0) * k;
        ui.painter().circle_filled(c, 93.0 * k, Color32::from_rgb(6, 6, 7));
        turned(ui.painter(), c, 38.0 * k, 88.0 * k, 0.0, std::f32::consts::TAU, |a| mix(Color32::from_rgb(28, 28, 30), Color32::from_rgb(62, 62, 66), (-a.sin()) * 0.5 + 0.5));
        for i in 0..4 { let d = egui::Vec2::angled(std::f32::consts::FRAC_PI_4 + i as f32 * std::f32::consts::FRAC_PI_2); ui.painter().line_segment([c + d * 40.0 * k, c + d * 88.0 * k], Stroke::new(1.6, Color32::from_rgb(8, 8, 9))); }
        for (id, dx, dy) in [("up", 0.0, -68.0), ("down", 0.0, 68.0), ("left", -69.0, 0.0), ("right", 69.0, 0.0)] { Pen { p: ui.painter(), k, wide: f32::INFINITY }.sign(c + vec2(dx, dy) * k, Sign::Solid(id), if pad.room.is_some() && !pad.locked || self.lists(pad.kind, id) { INK } else { DIM }) }
        self.ring(ui, pad, (205.0, 734.0), 38.0, 88.0, wants);
        self.key(ui, pad, "select", (205.0, 734.0, 76.0, 76.0), Cut::Oval, Sign::Bold("SELECT", 16.5), wants);
        for (i, (id, s)) in [("mute", "MUTE"), ("info", "INFO"), ("menu", "MENU"), ("cancel", "BACK")].into_iter().enumerate() { self.key(ui, pad, id, (X[i], 875.0, 66.0, 42.0), Cut::Block, Sign::Bold(s, 17.0), wants) }
        // Playing: play and pause are one piece, wide above and narrow below.
        Pen { p: ui.painter(), k, wide: f32::INFINITY }.solid(pad.origin + vec2(205.0, 1054.0) * k, &[(-48.0, 0.0), (48.0, 0.0), (35.0, 103.0), (-35.0, 103.0)], Color32::from_rgb(26, 26, 28));
        self.key(ui, pad, "dvr", (205.0, 955.0, 70.0, 50.0), Cut::Oval, Sign::Bold("DVR", 16.0), wants);
        for (id, x, y, w, h) in [("rewind", 116.0, 984.0, 70.0, 52.0), ("forward", 293.0, 984.0, 70.0, 52.0), ("skip_back", 75.0, 1055.0, 70.0, 52.0), ("skip_forward", 335.0, 1055.0, 70.0, 52.0), ("record", 115.0, 1127.0, 70.0, 52.0), ("stop", 294.0, 1127.0, 70.0, 52.0), ("play", 205.0, 1054.0, 98.0, 74.0), ("pause", 205.0, 1157.0, 72.0, 52.0)] {
            self.key(ui, pad, id, (x, y, w, h), Cut::Oval, Sign::Solid(match id { "skip_back" => "back", "skip_forward" => "next", o => o }), wants)
        }
        for (i, (id, col)) in [("red", Color32::from_rgb(232, 48, 48)), ("green", Color32::from_rgb(46, 190, 104)), ("yellow", Color32::from_rgb(238, 208, 92)), ("blue", Color32::from_rgb(52, 150, 236))].into_iter().enumerate() { self.key(ui, pad, id, (X[i], 1225.0, 62.0, 24.0), Cut::Block, Sign::Bar(col), wants) }
        for (i, (id, a, b)) in [("1", "1", "@"), ("2", "2", "ABC"), ("3", "3", "DEF"), ("4", "4", "GHI"), ("5", "5", "JKL"), ("6", "6", "MNO"), ("7", "7", "PQRS"), ("8", "8", "TUV"), ("9", "9", "WXYZ"), ("star", "*", ""), ("0", "0", ""), ("pound", "#", "")].into_iter().enumerate() {
            self.key(ui, pad, id, ([87.0, 205.0, 322.0][i % 3], [1285.0, 1352.0, 1419.0, 1487.0][i / 3], 90.0, 43.0), Cut::Block, Sign::Pair(a, b), wants)
        }
    }
}

/// The body: charcoal, lit from the left, with a fine bright edge.
fn body(ui: &Ui, r: Rect, round: f32) {
    let p = ui.painter();
    let c = CornerRadius::same(round as u8);
    p.rect_filled(r.translate(vec2(2.0, 4.0)).expand(1.5), c, Color32::from_black_alpha(70));
    p.rect_filled(r, c, Color32::from_rgb(35, 35, 37));
    // The light at the left and the shade at the right come and go softly at both ends, or a step shows below the round corners.
    let inner = r.shrink2(vec2(1.0, round));
    let (base, soft) = (Color32::from_rgb(35, 35, 37), r.width() * 0.3);
    for (x0, x1, left, right) in [(inner.left(), inner.left() + inner.width() * 0.3, Color32::from_rgb(46, 46, 49), base), (inner.right() - inner.width() * 0.12, inner.right(), base, Color32::from_rgb(24, 24, 26))] {
        for (y0, y1, a, b) in [(inner.top(), inner.top() + soft, 0.0, 1.0), (inner.top() + soft, inner.bottom() - soft, 1.0, 1.0), (inner.bottom() - soft, inner.bottom(), 1.0, 0.0)] {
            field(p, Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)), [mix(base, left, a), mix(base, right, a), mix(base, left, b), mix(base, right, b)]);
        }
    }
    p.rect_stroke(r, c, Stroke::new(1.0, Color32::from_rgb(76, 76, 80)), StrokeKind::Inside);
}
/// A key cap: a dark gap round it, a lit upper edge, and its top.
fn cap(ui: &Ui, k: f32, r: Rect, cut: Cut, down: bool, over: bool, focus: bool) {
    let p = ui.painter();
    let fill = if down { Color32::from_rgb(78, 104, 140) } else if over { Color32::from_rgb(62, 62, 66) } else { KEY };
    if cut == Cut::Zone { if down || over { p.rect_filled(r, CornerRadius::same((8.0 * k) as u8), fill.gamma_multiply(0.7)); } if focus { p.rect_stroke(r, CornerRadius::same(6), Stroke::new(1.5, colors().focus), StrokeKind::Outside); } return }
    let gap = Color32::from_rgb(14, 14, 15);
    let light = Color32::from_rgb(72, 72, 76);
    if cut == Cut::Oval {
        let half = r.size() / 2.0;
        for (grow, dy, col) in [(2.4, 0.0, gap), (0.0, -0.9, light), (0.0, 0.4, fill)] { p.add(egui::epaint::EllipseShape::filled(r.center() + vec2(0.0, dy * k), half + vec2(grow, grow) * k, col)); }
        if focus { p.add(egui::epaint::EllipseShape::stroke(r.center(), half + vec2(3.0, 3.0) * k, Stroke::new(1.5, colors().focus))); }
        return;
    }
    let full = (r.height() / 2.0).min(120.0) as u8;
    let c = match cut { Cut::Left => CornerRadius { nw: full, sw: full, ne: 0, se: 0 }, Cut::Right => CornerRadius { ne: full, se: full, nw: 0, sw: 0 }, Cut::Middle => CornerRadius::ZERO, Cut::Block => CornerRadius::same((if r.height() > 100.0 * k { 14.0 } else { 5.0 } * k) as u8), _ => CornerRadius::same(full) };
    let r = match cut { Cut::Left | Cut::Middle => Rect::from_min_max(r.min, pos2(r.right() - 1.2, r.bottom())), _ => r };
    p.rect_filled(r.expand(2.4 * k), c, gap);
    p.rect_filled(r.translate(vec2(0.0, -0.8 * k)), c, light);
    p.rect_filled(r.translate(vec2(0.0, 0.5 * k)), c, fill);
    if focus { p.rect_stroke(r.expand(2.0 * k), c, Stroke::new(1.5, colors().focus), StrokeKind::Outside); }
}
/// The 4 in its open circle.
fn four(p: &Painter, c: Pos2, r: f32, ink: Color32) {
    let s = Stroke::new((r * 0.2).max(1.2), ink);
    let arc: Vec<Pos2> = (0..=40).map(|i| c + egui::Vec2::angled(0.75 + i as f32 / 40.0 * 4.6) * r).collect();
    p.add(Shape::line(arc, s));
    let at = |x: f32, y: f32| c + vec2(x, y) * r;
    p.add(Shape::line(vec![at(0.42, -0.95), at(-0.42, 0.22), at(0.86, 0.22)], s));
    p.line_segment([at(0.36, -0.2), at(0.36, 0.72)], s);
}
/// How an entry on a screen looks.
#[derive(Clone, Copy, PartialEq)]
enum Row { Card, Plain, Line }
fn row(ui: &mut Ui, k: f32, look: Row, l: &Line, marked: bool, able: bool) -> Response {
    let h = match look { Row::Card => (62.0 * k).max(26.0), Row::Plain => (50.0 * k).max(24.0), Row::Line => (30.0 * k).max(17.0) };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), if able { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, able, l.on, &l.said));
    if resp.gained_focus() { resp.scroll_to_me(None) }
    let p = ui.painter();
    let over = able && resp.hovered();
    let ink = match look { Row::Line => CYAN, _ => Color32::WHITE };
    let ink = if able { ink } else { ink.gamma_multiply(0.45) };
    match look {
        Row::Card => { p.rect_filled(r, CornerRadius::same((14.0 * k) as u8), Color32::from_rgba_unmultiplied(28, 44, 92, if over { 215 } else { 150 })); }
        _ => { if l.on || over || marked { p.rect_filled(r, CornerRadius::same(3), if marked { Color32::from_rgb(28, 74, 96) } else if l.on { Color32::from_rgb(40, 62, 96) } else { Color32::from_gray(38) }); } if look == Row::Plain { p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, Color32::from_gray(46))); } }
    }
    if resp.has_focus() { p.rect_stroke(r, CornerRadius::same(4), Stroke::new(2.0, colors().focus), StrokeKind::Inside); }
    // The screen is dark in both themes: the colors of the light one are too deep for it.
    let hue = if ui.visuals().dark_mode { l.icon.hue() } else { mix(l.icon.hue(), Color32::WHITE, 0.4) };
    let left = if look == Row::Line { 8.0 } else { 58.0 } * k;
    if look != Row::Line { l.icon.paint(p, pos2(r.left() + 32.0 * k, r.center().y), 28.0 * k, if look == Row::Card { Color32::WHITE } else { hue.gamma_multiply(if able { 1.0 } else { 0.45 }) }) }
    // A line that leads on has an arrow at its end; what is on in a list of the SR-260 has a dot.
    let leads = matches!(l.go, Go::Page(_));
    let end = if leads { Pen { p, k: k.max(0.45), wide: f32::INFINITY }.line(pos2(r.right() - (16.0 * k).max(7.0), r.center().y), &[(-3.0, -7.0), (3.0, 0.0), (-3.0, 7.0)], ink.gamma_multiply(0.7)); (26.0 * k).max(13.0) }
        else if look == Row::Line && l.on { p.circle_filled(pos2(r.right() - 7.0, r.center().y), 2.4, ink); 13.0 } else { 5.0 };
    let room = r.width() - left - end;
    // A long name gets a little smaller before it is cut.
    let size = match look { Row::Line => (20.0 * k).max(10.5), _ => (21.0 * k).max(11.5) };
    let is = p.layout_no_wrap(l.name.clone(), FontId::proportional(size), ink).size().x;
    let font = FontId::proportional((size * (room / is.max(1.0)).min(1.0)).max(size.min(9.5)));
    let g = p.layout_job(crate::clip(&l.name, font.clone(), ink, room));
    // How it is now, where it fits whole; pointing at the line says it in any case.
    let s = p.layout_no_wrap(l.state.clone(), FontId::proportional((font.size * 0.82).max(9.5)), ink.gamma_multiply(0.75));
    if !l.state.is_empty() && s.size().x <= room - g.size().x - 6.0 {
        p.galley(pos2(r.right() - end - s.size().x, r.center().y - s.size().y / 2.0), s, ink);
    }
    p.galley(pos2(r.left() + left, r.center().y - g.size().y / 2.0), g, ink);
    resp
}
