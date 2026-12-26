//! Every page and dialog in a small and in a big window, dark, light and black: nothing is cut
//! off, nothing lies on something else, and every word can be read.
use crate::house::Start;
use crate::walks::WALKS;
use crate::{Look, Thing};
use egui::accesskit::Role;
use egui::{Color32, Rect, Shape};
use kit::theme::{Density, Preset, Theme};

/// One line of text that can be seen, with its colours. `at`: when it was painted.
#[derive(Clone)]
struct Word { text: String, rect: Rect, room: Rect, short: bool, ink: Color32, paper: Color32, icon: bool, at: usize, /** Something lies on a part of it. */ part: bool }

fn over(top: Color32, below: Color32) -> Color32 {
    let a = top.a() as f32 / 255.0;
    let f = |t: u8, b: u8| (t as f32 + b as f32 * (1.0 - a)).round().min(255.0) as u8;
    Color32::from_rgb(f(top.r(), below.r()), f(top.g(), below.g()), f(top.b(), below.b()))
}
fn contrast(a: Color32, b: Color32) -> f32 {
    fn l(c: Color32) -> f32 { let f = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }; 0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b()) }
    let (a, b) = (l(a), l(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
/// What is drawn, in order: areas with a colour, and texts.
enum Part { Area(Rect, Color32), Text(Box<Word>) }
fn parts(l: &Look) -> Vec<Part> {
    fn walk(s: &Shape, room: Rect, out: &mut Vec<Part>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, room, out)),
            Shape::Rect(r) if r.fill != Color32::TRANSPARENT && r.blur_width == 0.0 && r.rect.intersect(room).is_positive() => out.push(Part::Area(r.rect.intersect(room), r.fill)),
            Shape::Text(t) if !t.galley.job.text.trim().is_empty() => {
                // The section with the most letters says which colour it has.
                let Some(s) = t.galley.job.sections.iter().max_by_key(|s| s.byte_range.end.0 - s.byte_range.start.0) else { return };
                let ink = t.override_text_color.unwrap_or(if s.format.color == Color32::PLACEHOLDER { t.fallback_color } else { s.format.color }).gamma_multiply(t.opacity_factor);
                for r in &t.galley.rows {
                    let (text, rect) = (r.text(), r.rect_without_leading_space().translate(t.pos.to_vec2()));
                    if text.trim().is_empty() || !rect.intersect(room).is_positive() { continue }
                    let icon = text.chars().all(|c| ('\u{e000}'..='\u{f8ff}').contains(&c));
                    out.push(Part::Text(Box::new(Word { text, rect, room, short: t.galley.elided, ink, paper: Color32::BLACK, icon, at: 0, part: false })));
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for s in &l.t.h.output().shapes { walk(&s.shape, s.clip_rect, &mut out) }
    out
}
/// What is left of `r` when `by` lies on it: nothing, all, or the bigger piece beside it.
fn uncovered(r: Rect, by: Rect) -> Rect {
    if !by.shrink(0.5).intersects(r) { return r }
    let pieces = [Rect::from_min_max(r.min, egui::pos2(by.left(), r.bottom())), Rect::from_min_max(egui::pos2(by.right(), r.top()), r.max), Rect::from_min_max(r.min, egui::pos2(r.right(), by.top())), Rect::from_min_max(egui::pos2(r.left(), by.bottom()), r.max)];
    pieces.into_iter().filter(|p| p.is_positive()).max_by(|a, b| a.area().total_cmp(&b.area())).unwrap_or(Rect::NOTHING)
}
/// The texts that nothing covers. (A dialog hides what is under it.)
fn words(all: &[Part]) -> Vec<Word> {
    let mut out = vec![];
    for (i, p) in all.iter().enumerate() {
        let Part::Text(w) = p else { continue };
        let mut seen = w.rect.intersect(w.room);
        for p in &all[i..] { if let Part::Area(r, c) = p && c.a() == 255 && seen.is_positive() { seen = uncovered(seen, *r) } }
        if !seen.is_positive() || seen.height() < 3.0 || seen.width() < 2.0 { continue }
        let at = seen.center();
        // Everything under it, and what dims it.
        let mut paper = Color32::BLACK;
        for p in &all[..i] { if let Part::Area(r, c) = p && r.contains(at) { paper = over(*c, paper) } }
        let mut ink = over(w.ink, paper);
        for p in &all[i..] { if let Part::Area(r, c) = p && r.contains(at) { (paper, ink) = (over(*c, paper), over(*c, ink)) } }
        let part = seen != w.rect.intersect(w.room);
        out.push(Word { room: if part { seen } else { w.room }, ink, paper, at: i, part, ..(**w).clone() });
    }
    out
}

fn works(t: &Thing) -> bool { matches!(t.role, Role::Button | Role::CheckBox | Role::Switch | Role::RadioButton | Role::TextInput | Role::PasswordInput | Role::MultilineTextInput | Role::ComboBox | Role::Tab | Role::Link | Role::MenuItem | Role::MenuItemCheckBox) }

/// Everything that is wrong with this picture.
fn faults(l: &Look) -> Vec<String> {
    let mut bad = vec![];
    let window = l.t.h.ctx.content_rect();
    let c = kit::colors();
    let all = parts(l);
    let words = words(&all);
    let things = l.things();
    let rows: Vec<&Thing> = things.iter().filter(|t| t.role == Role::Row).collect();
    let dialog = l.t.h.ctx.memory(|m| m.top_modal_layer().is_some());
    for w in &words {
        let t = w.text.trim();
        // A table shows the rest of a cell when the mouse rests on it.
        let cell = rows.iter().any(|r| r.rect.expand(1.0).contains(w.rect.intersect(w.room).center()));
        // A name in a table may be shortened. Half a date or half an address says something wrong.
        let whole = t.split(' ').next().is_some_and(|a| a.parse::<std::net::Ipv4Addr>().is_ok());
        if w.short && !t.starts_with("rtsp://") && (!cell || t.starts_with(|c: char| c.is_ascii_digit()) && !whole) { bad.push(format!("shortened: \"{t}\" {:?}", w.rect)) }
        // What stands in a field or in a terminal moves inside of its own frame.
        let framed = things.iter().any(|x| matches!(x.role, Role::TextInput | Role::PasswordInput | Role::MultilineTextInput | Role::Terminal) && x.rect.expand(1.0).contains(w.rect.intersect(w.room).center()));
        if !cell && !framed && !w.part && (w.rect.left() < w.room.left() - 1.5 || w.rect.right() > w.room.right() + 1.5) { bad.push(format!("cut off: \"{t}\" {:?} in {:?}", w.rect, w.room)) }
        if w.rect.bottom() > window.bottom() - 4.0 && w.rect.bottom() <= window.bottom() + 1.0 && !w.part && w.room.bottom() >= window.bottom() - 1.0 { bad.push(format!("at the very edge: \"{t}\" {:?}", w.rect)) }
        let off = things.iter().any(|x| x.off && x.rect.expand(2.0).contains(w.rect.center()));
        // What the kit promises for its colours, and a bit more for everything else.
        let least = if off || w.icon { 2.0 } else if w.ink == c.accent { 3.0 } else if w.ink == c.faint || w.paper == c.accent { 3.3 } else { 3.5 };
        let n = contrast(w.ink, w.paper);
        if n < least && !dialog { bad.push(format!("hard to read ({n:.1}): \"{t}\" {:?} on {:?}", w.ink, w.paper)) }
    }
    // One long name in a table may be shortened. A column in which nothing fits is too narrow.
    let mut columns: std::collections::BTreeMap<i32, Vec<&Word>> = Default::default();
    for w in words.iter().filter(|w| !w.icon && !w.part && rows.iter().any(|r| r.rect.expand(1.0).contains(w.rect.center()))) { columns.entry(w.rect.left().round() as i32).or_default().push(w) }
    for w in columns.values().filter(|w| w.len() > 2 && w.iter().all(|w| w.short)) { bad.push(format!("nothing fits in this column: {:?}", w.iter().take(3).map(|w| w.text.trim()).collect::<Vec<_>>())) }
    for (i, a) in words.iter().enumerate() {
        for b in &words[i + 1..] {
            let r = a.rect.intersect(a.room).shrink(1.5).intersect(b.rect.intersect(b.room).shrink(1.5));
            // The terminal draws bold letters twice.
            if r.is_positive() && r.height() > 3.0 && a.text != b.text { bad.push(format!("on top of each other: \"{}\" and \"{}\" at {r:?}", a.text.trim(), b.text.trim())) }
        }
    }
    // What can be used, and can be seen, and when it was painted.
    let live: Vec<(Thing, usize)> = things.iter().filter(|t| works(t)).filter_map(|t| {
        // Most of its name. (Under what was scrolled away stand words of others.)
        let own = |text: &str| { let text = text.trim(); let most = |s: &str| s.contains(text) && text.len() * 2 >= s.len(); most(&t.name) || most(&t.value) };
        let on_it = |w: &Word| t.rect.expand(2.0).contains_rect(w.rect.intersect(w.room));
        // The rest of it may be scrolled out of its pane.
        let there = |w: &Word| { let mut t = (*t).clone(); if !w.part { t.rect = t.rect.intersect(w.room) } (t, w.at) };
        // Its own words, or a button with only an icon. What is covered completely is not there.
        if all.iter().any(|p| matches!(p, Part::Text(w) if !w.icon && own(&w.text) && on_it(w))) { return words.iter().rev().find(|w| !w.icon && own(&w.text) && on_it(w)).map(there) }
        if t.rect.width() > 44.0 { return None }
        words.iter().rev().find(|w| w.icon && on_it(w)).map(there)
    }).collect();
    for (t, _) in &live { if t.rect.left() < window.left() - 0.5 || t.rect.right() > window.right() + 0.5 { bad.push(format!("outside of the window: {} {:?}", t.name, t.rect)) } }
    for (i, (a, first)) in live.iter().enumerate() {
        for (b, second) in &live[i + 1..] {
            let r = a.rect.shrink(1.0).intersect(b.rect.shrink(1.0));
            // The later one can stand on a menu or a dialog, above everything here.
            let upper = if first > second { a } else { b };
            let layer = all[*first.min(second)..*first.max(second)].iter().any(|p| matches!(p, Part::Area(x, c) if c.a() == 255 && x.contains_rect(upper.rect.expand(1.0))));
            if r.is_positive() && !layer && !a.rect.contains_rect(b.rect) && !b.rect.contains_rect(a.rect) { bad.push(format!("two at one place: \"{}\" {:?} and \"{}\" {:?}", a.name, a.rect, b.name, b.rect)) }
        }
    }
    bad
}

fn look(w: f32, h: f32, preset: Preset) { look_at(w, h, preset, Density::Normal) }
fn look_at(w: f32, h: f32, preset: Preset, density: Density) {
    let mut all = String::new();
    for (walk, start, steps) in WALKS {
        if std::env::var("C4NET_WALK").is_ok_and(|only| only != *walk) { continue }
        let mut l = Look::sized(Start::named(start).unwrap(), w, h, |r| r);
        kit::theme::setup(&l.t.h.ctx, &Theme { preset, density, ..Default::default() });
        for _ in 0..4 { l.settle() }
        // The first row of a table is further down when everything is bigger.
        let steps = if density == Density::Roomy { &steps.replace("at:400,205", "at:400,246") } else { *steps };
        l.walk(steps, |l, name| for f in faults(l) { all += &format!("{walk}/{name}: {f}\n") });
    }
    assert!(all.is_empty(), "{w} x {h}, {}, {density:?}:\n{all}", preset.name());
}
/// The outlets, the ports and the fixed addresses of a house that go through OvrC, and their questions.
#[test]
fn the_pages_that_go_through_ovrc() {
    let mut all = String::new();
    for (w, h, preset) in [(1600.0, 1000.0, Preset::Dark), (1008.0, 640.0, Preset::Light), (808.0, 500.0, Preset::Black)] {
        let mut l = crate::devices::through_ovrc();
        kit::theme::setup(&l.t.h.ctx, &Theme { preset, ..Default::default() });
        l.size(w, h);
        let mut look = |l: &Look, name: &str| for f in faults(l) { all += &format!("{name} at {w} x {h}: {f}\n") };
        l.page("Tools");
        l.press("OvrC");
        look(&l, "outlets");
        l.press_nth("Restart...", 0);
        look(&l, "the question for one that wants its name");
        l.press("Cancel");
        l.page("Fixed addresses");
        l.see("Rack Router, from OvrC");
        look(&l, "fixed addresses");
        l.press("Take the reservation of Main Controller away");
        look(&l, "the question for an address");
        l.press("Cancel");
    }
    assert!(all.is_empty(), "{all}");
}
#[test]
fn small_dark() { look(1100.0, 700.0, Preset::Dark) }
#[test]
fn small_light() { look(1100.0, 700.0, Preset::Light) }
#[test]
fn small_black() { look(1100.0, 700.0, Preset::Black) }
#[test]
fn big_dark() { look(1600.0, 1000.0, Preset::Dark) }
#[test]
fn big_light() { look(1600.0, 1000.0, Preset::Light) }
#[test]
fn big_black() { look(1600.0, 1000.0, Preset::Black) }
// In Composer its bars take 92 points of the width and 60 of the height. This is what a window of 1100 x 700, a
// screen of 1366 x 768 and the smallest window (900 x 560) leave for these pages.
#[test]
fn in_a_small_window_of_the_program() { look(1008.0, 640.0, Preset::Dark) }
#[test]
fn on_a_small_laptop() { look(1274.0, 708.0, Preset::Light) }
#[test]
fn in_the_smallest_window() { look(808.0, 500.0, Preset::Dark) }
#[test]
fn rows_close_together() { look_at(1008.0, 640.0, Preset::Dark, Density::Compact) }
#[test]
fn everything_bigger() { look_at(1008.0, 640.0, Preset::Light, Density::Roomy) }
