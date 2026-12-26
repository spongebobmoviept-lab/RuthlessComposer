//! How the touch screen looks: a 7-inch wall screen drawn by us, and the parts its pages are made of. All measures are
//! those of its own screen, 1024 by 640, and are made larger or smaller with it. It is dark in both themes, as the real
//! one is. OS 3: white 10 % over a wallpaper, square corners. OS 4: black 60 %, round corners, white icons.
use egui::epaint::{Mesh, PathShape};
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use kit::Icon;
use kit::theme::medium;

/// The screen inside the glass.
pub const W: f32 = 1024.0;
pub const H: f32 = 640.0;
/// The glass around it: at the sides and above, and below where Live and Practice stand.
const EDGE: f32 = 42.0;
const FOOT: f32 = 62.0;
pub const BODY: Vec2 = vec2(W + 2.0 * EDGE, H + EDGE + FOOT);
/// The line at the top of every page.
pub const HEAD: f32 = 62.0;

pub const SILVER: Color32 = Color32::from_rgb(220, 222, 224);
pub const DIM: Color32 = Color32::from_rgb(158, 163, 174);
pub const WATCH: Color32 = Color32::from_rgb(0, 194, 243);
pub const LISTEN: Color32 = Color32::from_rgb(126, 211, 33);
pub const LIGHTING: Color32 = Color32::from_rgb(255, 190, 112);
pub const SHADES: Color32 = Color32::from_rgb(157, 206, 255);
pub const ALARM: Color32 = Color32::from_rgb(214, 62, 78);
pub const HEAT: Color32 = Color32::from_rgb(245, 125, 27);
pub const COOL: Color32 = Color32::from_rgb(12, 201, 255);
pub const FOCUS: Color32 = Color32::from_rgb(50, 180, 229);
pub const PRACTICE: Color32 = Color32::from_rgb(255, 180, 60);
pub const LIVE: Color32 = Color32::from_rgb(92, 214, 110);

/// Where the screen stands, how large it is, and which look it has.
#[derive(Clone, Copy)]
pub struct Scr { pub at: Pos2, pub k: f32, pub os4: bool }
impl Scr {
    /// The largest one that fits into `room`, in its middle.
    pub fn fit(room: Rect, os4: bool) -> Scr {
        let k = ((room.width() - 20.0) / BODY.x).min((room.height() - 24.0) / BODY.y).max(0.05);
        Scr { at: room.center() - BODY * k / 2.0 + vec2(EDGE, EDGE) * k, k, os4 }
    }
    pub fn p(&self, x: f32, y: f32) -> Pos2 { self.at + vec2(x, y) * self.k }
    pub fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect { Rect::from_min_size(self.p(x, y), vec2(w, h) * self.k) }
    /// One of several tiles side by side: on whole points, so that the line between them is the same everywhere.
    pub fn cell(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let gap = vec2(self.gap(), self.gap());
        let r = self.r(x, y, w, h);
        let next = (r.max + gap * self.k).round();
        Rect::from_min_max(r.min.round(), next - (gap * self.k).max(Vec2::splat(1.0)).round())
    }
    pub fn all(&self) -> Rect { self.r(0.0, 0.0, W, H) }
    pub fn body(&self) -> Rect { self.r(-EDGE, -EDGE, BODY.x, BODY.y) }
    pub fn size(&self, u: f32) -> f32 { (u * self.k).max(7.5) }
    pub fn font(&self, u: f32) -> FontId { FontId::proportional(self.size(u)) }
    pub fn strong(&self, u: f32) -> FontId { FontId::new(self.size(u), medium()) }
    pub fn round(&self, u: f32) -> CornerRadius { CornerRadius::same((u * self.k).clamp(0.0, 250.0) as u8) }
    /// The corner of a tile or a row.
    pub fn corner(&self) -> CornerRadius { if self.os4 { self.round(16.0) } else { CornerRadius::ZERO } }
    /// Between two tiles.
    pub fn gap(&self) -> f32 { if self.os4 { 10.0 } else { 1.0 } }
    pub fn ink(&self) -> Color32 { if self.os4 { Color32::WHITE } else { SILVER } }
    /// What a tile or a row lies on.
    pub fn plate(&self, over: bool, down: bool) -> Color32 {
        if self.os4 { Color32::from_black_alpha(if down { 215 } else if over { 185 } else { 153 }) } else { Color32::from_white_alpha(if down { 51 } else if over { 36 } else { 25 }) }
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 { let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)) as u8; Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b())) }
/// A field with a color in every corner: left and right above, left and right below.
pub fn field(p: &Painter, r: Rect, c: [Color32; 4]) {
    let mut m = Mesh::default();
    for (at, c) in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()].into_iter().zip(c) { m.colored_vertex(at, c) }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    p.add(Shape::mesh(m));
}
/// One line of text that ends in dots when it does not fit. `to`: which point of it stands at `at`.
pub fn text(p: &Painter, at: Pos2, to: Align2, s: &str, f: FontId, ink: Color32, wide: f32) -> Rect {
    let g = p.layout_job(crate::clip(s, f, ink, wide));
    let r = to.anchor_size(at, g.size());
    p.galley(r.min, g, ink);
    r
}
/// The same in as many lines as `rows`, centered under `at`. How high it was.
pub fn words(p: &Painter, at: Pos2, s: &str, f: FontId, ink: Color32, wide: f32, rows: usize) -> f32 {
    let mut j = egui::text::LayoutJob::simple(s.into(), f, ink, wide.max(20.0));
    j.halign = egui::Align::Center;
    j.wrap.max_rows = rows;
    let g = p.layout_job(j);
    let h = g.size().y;
    p.galley(at, g, ink);
    h
}
/// A part of a ring. Angles from the right, clockwise.
pub fn arc(p: &Painter, c: Pos2, r: f32, a0: f32, a1: f32, width: f32, ink: Color32) {
    if (a1 - a0).abs() < 0.002 { return }
    let n = (((a1 - a0).abs() * r / 3.0) as usize).clamp(6, 160);
    p.add(Shape::line((0..=n).map(|i| c + Vec2::angled(a0 + (a1 - a0) * i as f32 / n as f32) * r).collect(), Stroke::new(width, ink)));
    for a in [a0, a1] { p.circle_filled(c + Vec2::angled(a) * r, width / 2.0, ink); }
}

/// A round-cornered field whose color goes with the place, from 0 to 1 in both directions.
fn shaded(p: &Painter, r: Rect, round: f32, ink: impl Fn(f32, f32) -> Color32) {
    let mut line = Vec::new();
    let i = r.shrink(round);
    for (n, c) in [i.left_top(), i.right_top(), i.right_bottom(), i.left_bottom()].into_iter().enumerate() {
        for a in 0..=10 { line.push(c + Vec2::angled((n as f32 + 2.0 + a as f32 / 10.0) * std::f32::consts::FRAC_PI_2) * round) }
        // Points along the straight side, for the color.
        let (from, to) = (line[line.len() - 1], [r.right_top() - vec2(round, 0.0), r.right_bottom() - vec2(0.0, round), r.left_bottom() + vec2(round, 0.0), r.left_top() + vec2(0.0, round)][n]);
        for t in 1..16 { line.push(from.lerp(to, t as f32 / 16.0)) }
    }
    let at = |q: Pos2| ink((q.x - r.left()) / r.width(), (q.y - r.top()) / r.height());
    let mut m = Mesh::default();
    m.colored_vertex(r.center(), at(r.center()));
    let n = line.len() as u32;
    for q in line { m.colored_vertex(q, at(q)) }
    for i in 0..n { m.add_triangle(0, 1 + i, 1 + (i + 1) % n) }
    p.add(Shape::mesh(m));
}

/// The body: a thin metal rim, black glass that catches a little light, the camera.
pub fn body(p: &Painter, s: &Scr) {
    let (b, k) = (s.body(), s.k);
    let round = 30.0 * k;
    let c = |g: f32| CornerRadius::same((round + g * k).clamp(0.0, 250.0) as u8);
    for (i, a) in [(16.0, 10), (10.0, 16), (5.0, 26), (2.0, 40)] { p.rect_filled(b.translate(vec2(0.0, 7.0 * k)).expand(i * k), c(i), Color32::from_black_alpha(a)); }
    // Metal that is lit from above, then the glass: a little brighter where the light comes from, above left.
    p.rect_filled(b, c(0.0), Color32::from_rgb(70, 72, 77));
    shaded(p, b.shrink(0.6), round, |_, y| mix(Color32::from_rgb(104, 106, 112), Color32::from_rgb(46, 48, 52), y));
    p.rect_filled(b.shrink(2.2 * k), c(-2.2), Color32::from_rgb(12, 12, 14));
    shaded(p, b.shrink(2.2 * k + 0.5), round - 2.2 * k, |x, y| mix(Color32::from_rgb(42, 43, 49), Color32::from_rgb(12, 12, 14), (y * 1.5 + x * 0.75).powf(0.7)));
    p.rect_stroke(b.shrink(2.6 * k), c(-2.6), Stroke::new((1.2 * k).max(0.8), Color32::from_white_alpha(20)), StrokeKind::Inside);
    // The camera, and the two small holes of the microphones.
    let eye = s.p(W / 2.0, -EDGE / 2.0);
    p.circle_filled(eye, 7.5 * k, Color32::from_rgb(5, 5, 7));
    p.circle_stroke(eye, 7.5 * k, Stroke::new((1.0 * k).max(0.6), Color32::from_rgb(52, 54, 60)));
    p.circle_filled(eye, 3.6 * k, Color32::from_rgb(18, 26, 46));
    p.circle_filled(eye + vec2(-1.3, -1.5) * k, 1.3 * k, Color32::from_rgb(120, 140, 190));
    for x in [-34.0, 34.0] { p.circle_filled(eye + vec2(x * k, 0.0), 1.7 * k, Color32::from_rgb(3, 3, 4)); }
    p.rect_filled(s.all().expand(2.0 * k), CornerRadius::ZERO, Color32::BLACK);
}

/// Behind everything. OS 3: a blue and violet one of our own, with soft bands; darker behind lists. OS 4: a gradient.
pub fn wallpaper(p: &Painter, s: &Scr, home: bool) {
    let r = s.all();
    if s.os4 {
        let mid = |a: Color32, b: Color32| mix(a, b, 0.5);
        let (a, b, c) = (Color32::from_rgb(8, 14, 30), Color32::from_rgb(58, 30, 67), Color32::from_rgb(10, 84, 98));
        return field(p, r, [a, b, mid(a, c), c]);
    }
    field(p, r, [Color32::from_rgb(46, 86, 170), Color32::from_rgb(120, 92, 186), Color32::from_rgb(26, 40, 108), Color32::from_rgb(74, 58, 150)]);
    for (y, h, bend, a) in [(0.30, 0.42, 0.22, 20u8), (0.52, 0.36, -0.20, 24), (0.72, 0.34, 0.16, 26)] { band(p, r, y, h, bend, Color32::from_rgba_unmultiplied(150, 190, 255, a)) }
    p.rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha(if home { 102 } else { 196 }));
}
/// A soft wave across the wallpaper: clear above, a little light at its crest, clear again below.
fn band(p: &Painter, r: Rect, y: f32, h: f32, bend: f32, ink: Color32) {
    let (mut m, n) = (Mesh::default(), 40u32);
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let x = egui::lerp(r.x_range(), t);
        let mid = r.top() + r.height() * (y + bend * (t * std::f32::consts::PI * 1.15 + y * 5.0).sin());
        for (d, c) in [(-h * 0.12, Color32::TRANSPARENT), (0.0, ink), (h, Color32::TRANSPARENT)] { m.colored_vertex(pos2(x, (mid + d * r.height()).clamp(r.top(), r.bottom())), c) }
        if i > 0 { let b = i * 3; for o in [0, 1] { m.add_triangle(b - 3 + o, b - 2 + o, b + o); m.add_triangle(b - 2 + o, b + o, b + 1 + o) } }
    }
    p.add(Shape::mesh(m));
}

/// What is on a tile.
pub struct Face<'a> { pub icon: Icon, pub ink: Color32, pub name: &'a str, pub sub: &'a str, pub on: bool, pub over: bool, pub down: bool, pub focus: bool, pub able: bool }
pub fn tile(p: &Painter, s: &Scr, r: Rect, f: Face) {
    let k = s.k;
    p.rect_filled(r, s.corner(), s.plate(f.over, f.down));
    let ink = if f.able { f.ink } else { f.ink.gamma_multiply(0.45) };
    let c = r.center_top() + vec2(0.0, r.height() * 0.38);
    let z = r.width().min(r.height());
    // A lit thing gives light.
    if f.on { for (g, a) in [(0.40, 10), (0.31, 14), (0.23, 18)] { p.circle_filled(c, z * g, Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), a)); } }
    if f.on { f.icon.paint_filled(p, c, z * 0.38, ink) } else { f.icon.paint(p, c, z * 0.38, ink) }
    let (big, small) = (s.font(z / k * 0.108), s.font(z / k * 0.082));
    let wide = r.width() - 14.0 * k;
    let white = if f.able { s.ink() } else { s.ink().gamma_multiply(0.5) };
    let top = r.top() + r.height() * 0.655;
    let sub = !f.sub.is_empty();
    let h = words(p, pos2(r.center().x, top), f.name, big, white, wide, if sub { 1 } else { 2 });
    if sub { words(p, pos2(r.center().x, top + h + 2.0 * k), f.sub, small, if f.on && f.able { mix(f.ink, Color32::WHITE, 0.25) } else { DIM }, wide, if r.height() > 150.0 * k { 2 } else { 1 }); }
    if f.focus { p.rect_stroke(r, s.corner(), Stroke::new((2.0 * k).max(1.5), FOCUS), StrokeKind::Inside); }
}
/// A round button with an icon.
pub struct Round { pub icon: Icon, pub ink: Color32, pub on: bool, pub over: bool, pub down: bool, pub focus: bool, pub able: bool, /** Without a ground of its own until it is pointed at. */ pub bare: bool }
pub fn round(p: &Painter, s: &Scr, r: Rect, f: Round) {
    let half = r.width() / 2.0;
    let fill = if !f.able { if f.bare { Color32::TRANSPARENT } else { Color32::from_white_alpha(10) } } else if f.down { Color32::from_white_alpha(80) } else if f.on { f.ink.gamma_multiply(0.30) } else if f.over { Color32::from_white_alpha(48) } else if f.bare { Color32::TRANSPARENT } else { Color32::from_white_alpha(26) };
    p.circle_filled(r.center(), half, fill);
    if f.on { p.circle_stroke(r.center(), half, Stroke::new((1.6 * s.k).max(1.0), f.ink)); }
    let ink = if f.able { f.ink } else { SILVER.gamma_multiply(0.32) };
    if matches!(f.icon, Icon::Play | Icon::Pause | Icon::Stop | Icon::Next | Icon::Previous) { f.icon.paint_filled(p, r.center(), half * 0.95, ink) } else { f.icon.paint(p, r.center(), half * if f.bare { 1.2 } else { 1.0 }, ink) }
    if f.focus { p.circle_stroke(r.center(), half + 2.0 * s.k, Stroke::new((2.0 * s.k).max(1.5), FOCUS)); }
}
/// A level: the part that is on is filled, and a white knob stands at its end.
pub fn pill(p: &Painter, s: &Scr, r: Rect, part: f32, ink: Color32, hot: bool, focus: bool) {
    let round = CornerRadius::same((r.height() / 2.0).min(250.0) as u8);
    p.rect_filled(r, round, Color32::from_white_alpha(if hot { 44 } else { 30 }));
    let half = r.height() / 2.0;
    let x = r.left() + half + (r.width() - r.height()) * part.clamp(0.0, 1.0);
    p.rect_filled(Rect::from_min_max(r.min, pos2(x + half, r.bottom())), round, ink.gamma_multiply(0.72));
    p.circle_filled(pos2(x, r.center().y), half - 2.0 * s.k, Color32::WHITE);
    if focus { p.rect_stroke(r.expand(2.0 * s.k), round, Stroke::new((2.0 * s.k).max(1.5), FOCUS), StrokeKind::Outside); }
}
/// The art of something that has no picture here: a field in the color of what plays, with its icon.
pub fn art(p: &Painter, s: &Scr, r: Rect, icon: Icon, ink: Color32) {
    let dark = Color32::from_rgb(18, 22, 34);
    field(p, r, [mix(dark, ink, 0.62), mix(dark, ink, 0.34), mix(dark, ink, 0.30), mix(dark, ink, 0.10)]);
    let c = r.center();
    for i in 1..=4 { p.with_clip_rect(r.intersect(p.clip_rect())).circle_stroke(c, r.width() * (0.18 + 0.13 * i as f32), Stroke::new((1.4 * s.k).max(0.7), Color32::from_white_alpha(26 - 5 * i as u8))); }
    icon.paint_filled(p, c, r.width() * 0.36, Color32::from_white_alpha(225));
}
/// What Practice shows for a camera: a house at dusk that nobody lives in.
pub fn scene(p: &Painter, r: Rect) {
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    let at = |x: f32, y: f32| r.min + vec2(r.width() * x, r.height() * y);
    let poly = |pts: &[(f32, f32)], c: Color32| { p.add(PathShape::convex_polygon(pts.iter().map(|&(x, y)| at(x, y)).collect(), c, Stroke::NONE)); };
    field(&p, r, [Color32::from_rgb(24, 34, 66), Color32::from_rgb(40, 46, 88), Color32::from_rgb(196, 122, 92), Color32::from_rgb(222, 150, 104)]);
    for (x, y, w, h, c) in [(-0.1, 0.52, 0.75, 0.6, 38u8), (0.45, 0.47, 0.8, 0.7, 30)] { p.add(egui::epaint::EllipseShape::filled(at(x + w / 2.0, y + h / 2.0), vec2(r.width() * w, r.height() * h) / 2.0, Color32::from_rgb(c, c + 12, c + 20))); }
    p.rect_filled(Rect::from_min_max(at(0.0, 0.74), at(1.0, 1.0)), CornerRadius::ZERO, Color32::from_rgb(26, 34, 36));
    poly(&[(0.42, 1.0), (0.80, 1.0), (0.60, 0.74), (0.55, 0.74)], Color32::from_rgb(58, 62, 70));
    p.rect_filled(Rect::from_min_max(at(0.30, 0.50), at(0.70, 0.76)), CornerRadius::ZERO, Color32::from_rgb(66, 62, 74));
    poly(&[(0.26, 0.51), (0.74, 0.51), (0.62, 0.32), (0.38, 0.32)], Color32::from_rgb(38, 36, 48));
    for x in [0.345, 0.60] { p.rect_filled(Rect::from_min_max(at(x, 0.56), at(x + 0.06, 0.65)), CornerRadius::ZERO, Color32::from_rgb(255, 214, 130)); }
    p.rect_filled(Rect::from_min_max(at(0.47, 0.58), at(0.53, 0.76)), CornerRadius::ZERO, Color32::from_rgb(120, 76, 52));
}
/// A key with a word on it.
pub fn key(p: &Painter, s: &Scr, r: Rect, word: &str, icon: Icon, tone: (Color32, Color32), look: (bool, bool, bool, bool)) {
    let (fill, ink) = tone;
    let (able, over, down, focus) = look;
    let c = s.round(if s.os4 { r.height() / s.k / 2.0 } else { 4.0 });
    let fill = if !able { fill.gamma_multiply(0.4) } else if down { mix_a(fill, 0.45) } else if over { mix_a(fill, 0.18) } else { fill };
    p.rect_filled(r, c, fill);
    let ink = if able { ink } else { ink.gamma_multiply(0.4) };
    let f = s.strong((r.height() / s.k * 0.36).clamp(15.0, 20.0));
    if icon == Icon::None { text(p, r.center(), Align2::CENTER_CENTER, word, f, ink, r.width() - 12.0 * s.k); }
    else {
        let g = p.layout_job(crate::clip(word, f.clone(), ink, r.width() - 48.0 * s.k));
        let x = r.center().x - (g.size().x + 28.0 * s.k) / 2.0;
        icon.paint(p, pos2(x + 9.0 * s.k, r.center().y), 21.0 * s.k, ink);
        p.galley(pos2(x + 28.0 * s.k, r.center().y - g.size().y / 2.0), g, ink);
    }
    if focus { p.rect_stroke(r.expand(2.0 * s.k), c, Stroke::new((2.0 * s.k).max(1.5), FOCUS), StrokeKind::Outside); }
}
fn mix_a(c: Color32, t: f32) -> Color32 { let [r, g, b, a] = c.to_array(); let f = |v: u8| (v as f32 + (a.max(90) as f32 - v as f32) * t) as u8; Color32::from_rgba_premultiplied(f(r), f(g), f(b), a.max((90.0 * t) as u8)) }
