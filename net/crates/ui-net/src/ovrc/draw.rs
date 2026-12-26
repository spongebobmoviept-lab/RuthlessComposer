//! What is drawn on the picture of a camera: areas with corners, lines, covered pieces, and the fields in which movement counts. The numbers are
//! those of OvrC; here they are shares of the picture, 0 to 1. Each has buttons too, so that nothing needs a steady hand.
use area::{Value, json};
use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, pos2, vec2};
use kit::theme::small;
use kit::pickers::{parse_time, show_time};
use kit::{Icon, colors, controls};

/// "18:30" the way the whole program shows a time.
pub fn shown(t: &str) -> String { parse_time(t).map_or_else(|| t.to_string(), show_time) }
/// A time typed in any usual way, as OvrC has it: "18:30".
pub fn typed(t: &str) -> Option<String> { parse_time(t).map(|m| format!("{:02}:{:02}", m / 60, m % 60)) }

type Points = Vec<(f32, f32)>;
/// An area whose sides cross has no inside.
pub fn crosses(p: &[(f32, f32)]) -> bool {
    let side = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| { let v = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0); if v.abs() < 1e-7 { 0.0 } else { v.signum() } };
    let n = p.len();
    (0..n).any(|i| ((i + 2)..n).filter(|j| (*j + 1) % n != i).any(|j| { let (a, b, c, d) = (p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]); side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0 }))
}
/// The picture, or a dark place of its shape.
pub fn canvas(ui: &mut Ui, picture: Option<&TextureHandle>, sense: Sense) -> (Rect, egui::Response) {
    let shape = picture.map_or(0.5625, |t| { let s = t.resolution_vec2(); if s.x > 0.0 { (s.y / s.x).clamp(0.3, 2.0) } else { 0.5625 } });
    let w = ui.available_width().min(crate::room::scaled(560.0)).min(crate::room::scaled(420.0) / shape);
    let (r, resp) = ui.allocate_exact_size(vec2(w, w * shape), sense);
    match picture {
        Some(t) => { ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
        None => {
            ui.painter().rect(r, CornerRadius::same(4), colors().press, Stroke::new(1.0, colors().line_strong), egui::StrokeKind::Inside);
            ui.painter().text(r.center_top() + vec2(0.0, 8.0), egui::Align2::CENTER_TOP, "No picture yet. Take one above to see where you draw", small(), colors().muted);
        }
    }
    (r, resp)
}
fn at(r: Rect, p: (f32, f32)) -> Pos2 { pos2(r.left() + p.0 * r.width(), r.top() + p.1 * r.height()) }
fn share(r: Rect, p: Pos2) -> (f32, f32) { (((p.x - r.left()) / r.width()).clamp(0.0, 1.0), ((p.y - r.top()) / r.height()).clamp(0.0, 1.0)) }
/// Handles to pull. True: one was moved.
fn handles(ui: &mut Ui, r: Rect, name: &str, p: &mut Points, on: bool) -> bool {
    let mut moved = false;
    for (i, x) in p.iter_mut().enumerate() {
        let c = at(r, *x);
        let h = ui.interact(Rect::from_center_size(c, vec2(18.0, 18.0)), ui.scope_id().with((name, i)), if on { Sense::drag() } else { Sense::hover() });
        if h.dragged() && let Some(q) = h.interact_pointer_pos() { *x = share(r, q); moved = true }
        ui.painter().circle(at(r, *x), if h.hovered() || h.dragged() { 7.0 } else { 5.5 }, colors().accent, Stroke::new(1.5, Color32::WHITE));
        if on { h.on_hover_cursor(egui::CursorIcon::Grab); }
    }
    moved
}
fn outline(ui: &Ui, r: Rect, p: &[(f32, f32)], closed: bool) {
    let all: Vec<Pos2> = p.iter().map(|x| at(r, *x)).collect();
    let line = Stroke::new(2.0, colors().accent);
    for w in all.windows(2) { ui.painter().line_segment([w[0], w[1]], line); }
    if closed && all.len() > 2 { ui.painter().line_segment([all[all.len() - 1], all[0]], line); }
}
/// A corner more, in the middle of the longest side.
fn more(p: &mut Points) {
    let far = |i: usize| { let (a, b) = (p[i], p[(i + 1) % p.len()]); (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) };
    let Some(i) = (0..p.len()).max_by(|a, b| far(*a).total_cmp(&far(*b))) else { return };
    let (a, b) = (p[i], p[(i + 1) % p.len()]);
    p.insert(i + 1, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
}
/// An area with corners, none at all when it is empty. `Some`: it is another one now.
pub fn area(ui: &mut Ui, name: &str, was: &Points, picture: Option<&TextureHandle>, (least, most): (usize, usize), on: bool) -> Option<Points> {
    let mut p = was.clone();
    let mut new = false;
    ui.push_id(name, |ui| {
        if !p.is_empty() { let (r, _) = canvas(ui, picture, Sense::hover()); outline(ui, r, &p, true); new = handles(ui, r, name, &mut p, on); }
        ui.horizontal_wrapped(|ui| {
            let b = |ui: &mut Ui, icon, t: &str, free: bool, why: &str| controls::named(controls::button_with(ui, icon, t, controls::Tone::Normal, on && free, why), &format!("{t}: {name}")).clicked();
            if p.is_empty() { if b(ui, Icon::Add, "Draw it", true, "") { p = vec![(0.25, 0.25), (0.75, 0.25), (0.75, 0.75), (0.25, 0.75)]; new = true } return }
            if b(ui, Icon::Add, "One more corner", p.len() < most, "It has as many corners as it can have") { more(&mut p); new = true }
            if b(ui, Icon::Remove, "One corner less", p.len() > least, "It has as few corners as it can have") { p.pop(); new = true }
            if b(ui, Icon::Delete, "Take it away", true, "") { p.clear(); new = true }
        });
        if !p.is_empty() { controls::hint(ui, "Pull the corners to where they belong."); }
    });
    new.then_some(p)
}
/// The corners of an area of a camera, 0 to 10000.
pub fn camera_area(ui: &mut Ui, name: &str, v: &Value, picture: Option<&TextureHandle>, on: bool) -> Option<Value> {
    let was: Points = v.as_array().into_iter().flatten().map(|p| (n(&p["x"]) / 10000.0, n(&p["y"]) / 10000.0)).collect();
    area(ui, name, &was, picture, (4, 6), on).map(|p| json!(p.iter().map(|(x, y)| json!({ "x": full(*x), "y": full(*y) })).collect::<Vec<_>>()))
}
fn n(v: &Value) -> f32 { v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).unwrap_or(0.0) as f32 }
fn full(x: f32) -> i64 { (x * 10000.0).round() as i64 }
/// The corners, shared 0 to 1. `None`: this is no area.
pub fn wrong_area(v: &Value) -> bool { let p: Points = v.as_array().into_iter().flatten().map(|p| (n(&p["x"]), n(&p["y"]))).collect(); !p.is_empty() && crosses(&p.iter().map(|(x, y)| (x / 10000.0, y / 10000.0)).collect::<Vec<_>>()) }
/// A line that somebody crosses, and in which direction it counts.
pub fn tripwire(ui: &mut Ui, name: &str, v: &Value, picture: Option<&TextureHandle>, on: bool) -> Option<Value> {
    let end = |k: &str| v[k].is_object().then(|| (n(&v[k]["x"]) / 10000.0, n(&v[k]["y"]) / 10000.0));
    let mut p: Points = end("startPoint").zip(end("endPoint")).filter(|(a, b)| a != b).map_or(vec![], |(a, b)| vec![a, b]);
    let mut way = v["direction"].as_str().unwrap_or("both").to_string();
    let mut new = false;
    ui.push_id(name, |ui| {
        if p.is_empty() { if controls::named(controls::button_with(ui, Icon::Add, "Draw it", controls::Tone::Normal, on, ""), &format!("Draw it: {name}")).clicked() { p = vec![(0.2, 0.5), (0.8, 0.5)]; new = true } return }
        let (r, _) = canvas(ui, picture, Sense::hover());
        outline(ui, r, &p, false);
        new = handles(ui, r, name, &mut p, on);
        // Which side is which.
        let (a, b) = (at(r, p[0]), at(r, p[1]));
        let across = (b - a).normalized().rot90() * 18.0;
        for (t, d) in [("A", across), ("B", -across)] { ui.painter().text(a.lerp(b, 0.5) + d, egui::Align2::CENTER_CENTER, t, small(), Color32::WHITE); }
        let all = [("both", "In both directions"), ("aToB", "Only from A to B"), ("bToA", "Only from B to A")].map(|(k, t)| (k.to_string(), t));
        ui.add_enabled_ui(on, |ui| new |= controls::choice(ui, &format!("It counts: {name}"), &mut way, &all, 200.0));
    });
    new.then(|| json!({ "startPoint": { "x": full(p[0].0), "y": full(p[0].1) }, "endPoint": { "x": full(p[1].0), "y": full(p[1].1) }, "direction": way }))
}
/// A covered piece: OvrC measures it on 640 by 480.
pub fn piece(ui: &mut Ui, name: &str, v: &Value, picture: Option<&TextureHandle>, on: bool) -> Option<Value> {
    let (x, y, w, h) = (n(&v["X"]) / 640.0, n(&v["Y"]) / 480.0, n(&v["width"]) / 640.0, n(&v["height"]) / 480.0);
    let mut p: Points = if w > 0.0 && h > 0.0 { vec![(x, y), (x + w, y + h)] } else { vec![] };
    let mut new = false;
    ui.push_id(name, |ui| {
        if !p.is_empty() {
            let (r, _) = canvas(ui, picture, Sense::hover());
            ui.painter().rect_filled(Rect::from_two_pos(at(r, p[0]), at(r, p[1])), CornerRadius::ZERO, Color32::from_black_alpha(210));
            new = handles(ui, r, name, &mut p, on);
        }
        ui.horizontal_wrapped(|ui| {
            let (icon, t) = if p.is_empty() { (Icon::Add, "Cover a piece") } else { (Icon::Delete, "Take it away") };
            if controls::named(controls::button_with(ui, icon, t, controls::Tone::Normal, on, ""), &format!("{t}: {name}")).clicked() { p = if p.is_empty() { vec![(0.35, 0.35), (0.65, 0.65)] } else { vec![] }; new = true }
        });
    });
    new.then(|| {
        let [a, b] = p[..] else { return json!({ "X": 0, "Y": 0, "width": 0, "height": 0 }) };
        let (l, r, t, u) = ((a.0.min(b.0) * 640.0).round() as i64, (a.0.max(b.0) * 640.0).round() as i64, (a.1.min(b.1) * 480.0).round() as i64, (a.1.max(b.1) * 480.0).round() as i64);
        json!({ "X": l, "Y": t, "width": r - l, "height": u - t })
    })
}
/// Where movement counts: 9 rows of 16 fields, each from 0 (never) to 8 (at once). `with`: what a click puts there.
pub fn grid(ui: &mut Ui, name: &str, v: &Value, picture: Option<&TextureHandle>, with: &mut i64, on: bool) -> Option<Value> {
    let mut g: Vec<Vec<i64>> = v.as_array().into_iter().flatten().map(|r| r.as_array().into_iter().flatten().map(|n| n.as_i64().unwrap_or(0)).collect()).collect();
    if g.len() != 9 || g.iter().any(|r| r.len() != 16) { controls::hint(ui, "The camera has other fields than the program knows."); return None }
    let was = g.clone();
    ui.push_id(name, |ui| {
        let words: Vec<(i64, String)> = (0..=8).map(|n| (n, match n { 0 => "0, never".into(), 8 => "8, at once".into(), n => n.to_string() })).collect();
        let words: Vec<(i64, &str)> = words.iter().map(|(n, t)| (*n, t.as_str())).collect();
        ui.horizontal_wrapped(|ui| {
            controls::hint(ui, "A click makes a field");
            controls::choice(ui, "How easily", with, &words, 120.0);
            for (t, n) in [("All of them", *with), ("None", 0)] { if controls::button_with(ui, Icon::None, t, controls::Tone::Quiet, on, "").clicked() { g.iter_mut().flatten().for_each(|x| *x = n) } }
        });
        let (r, resp) = canvas(ui, picture, if on { Sense::click_and_drag() } else { Sense::hover() });
        controls::named(resp.clone(), "The fields");
        if (resp.clicked() || resp.dragged()) && let Some(p) = resp.interact_pointer_pos().filter(|p| r.contains(*p)) { let (x, y) = share(r, p); g[((y * 9.0) as usize).min(8)][((x * 16.0) as usize).min(15)] = *with }
        for (y, row) in g.iter().enumerate() {
            for (x, n) in row.iter().enumerate() {
                let c = Rect::from_min_max(at(r, (x as f32 / 16.0, y as f32 / 9.0)), at(r, ((x + 1) as f32 / 16.0, (y + 1) as f32 / 9.0)));
                if *n > 0 { ui.painter().rect_filled(c, CornerRadius::ZERO, colors().accent.gamma_multiply(0.12 + 0.07 * *n as f32)); }
                ui.painter().rect_stroke(c, CornerRadius::ZERO, Stroke::new(0.5, colors().line_strong), egui::StrokeKind::Inside);
                if *n > 0 && c.height() > 12.0 { ui.painter().text(c.center(), egui::Align2::CENTER_CENTER, n.to_string(), small(), Color32::WHITE); }
            }
        }
        controls::hint(ui, &format!("{} of 144 fields count.", g.iter().flatten().filter(|n| **n > 0).count()));
    });
    (g != was).then(|| json!(g))
}

pub const DAYS: [(&str, &str); 7] = [("monday", "Monday"), ("tuesday", "Tuesday"), ("wednesday", "Wednesday"), ("thursday", "Thursday"), ("friday", "Friday"), ("saturday", "Saturday"), ("sunday", "Sunday")];
/// Days with from and to, in quarters of an hour.
pub fn times(ui: &mut Ui, v: &Value, on: bool) -> Option<Value> {
    let get = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
    let mut l: Vec<[String; 3]> = v.as_array().into_iter().flatten().map(|x| [get(x, "day"), get(x, "start"), get(x, "end")]).collect();
    let was = l.clone();
    let quarters: Vec<String> = (0..96).map(|q| format!("{:02}:{:02}", q / 4, q % 4 * 15)).chain(["23:59".into()]).collect();
    let days: Vec<(String, &str)> = DAYS.iter().map(|d| (d.0.to_string(), d.1)).collect();
    let mut gone = None;
    ui.add_enabled_ui(on, |ui| {
        for (i, x) in l.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                let line = i + 1;
                controls::choice(ui, &format!("Day {line}"), &mut x[0], &days, 110.0);
                for (k, t) in [(1, "from"), (2, "to")] {
                    controls::hint(ui, t);
                    let mut all: Vec<(String, String)> = quarters.iter().map(|q| (q.clone(), shown(q))).collect();
                    if !quarters.contains(&x[k]) { all.push((x[k].clone(), shown(&x[k]))) }
                    let all: Vec<(String, &str)> = all.iter().map(|(v, t)| (v.clone(), t.as_str())).collect();
                    controls::choice(ui, &format!("{} {line}", if k == 1 { "From" } else { "To" }), &mut x[k], &all, 100.0);
                }
                if controls::icon_button(ui, Icon::Delete, &format!("Take away line {line}")).clicked() { gone = Some(i) }
            });
        }
        if let Some(i) = gone { l.remove(i); }
        ui.horizontal_wrapped(|ui| {
            if controls::button(ui, Icon::Add, "Add a time").clicked() { let next = l.last().and_then(|x| DAYS.iter().position(|d| d.0 == x[0])).map_or(0, |i| (i + 1) % 7); let (a, b) = l.last().map_or(("08:00".into(), "17:00".into()), |x| (x[1].clone(), x[2].clone())); l.push([DAYS[next].0.into(), a, b]) }
            if controls::button(ui, Icon::Clock, "Always").on_hover_text("Every day, all day").clicked() { l = DAYS.iter().map(|d| [d.0.into(), "00:00".into(), "23:59".into()]).collect() }
        });
    });
    (l != was).then(|| json!(l.iter().map(|x| json!({ "day": x[0], "start": x[1], "end": x[2] })).collect::<Vec<_>>()))
}
pub fn wrong_times(v: &Value) -> Option<String> {
    let l = v.as_array()?;
    if l.is_empty() { return Some("Choose at least one day. To have it never, switch the thing itself off".into()) }
    l.iter().any(|x| x["start"].as_str() >= x["end"].as_str()).then(|| "Each time has to end after it begins. The day ends at 23:59".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_corner_more_goes_into_the_longest_side() {
        let mut p = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 0.2), (0.0, 0.2)];
        more(&mut p);
        assert_eq!((p.len(), p[3]), (5, (0.5, 0.2)));
        assert!(!crosses(&p) && crosses(&[(0.0, 0.0), (1.0, 1.0), (1.0, 0.0), (0.0, 1.0)]));
    }
    #[test]
    fn times_that_end_before_they_begin() {
        assert!(wrong_times(&json!([])).unwrap().contains("at least one"));
        assert!(wrong_times(&json!([{ "day": "monday", "start": "09:00", "end": "08:00" }])).is_some());
        assert!(wrong_times(&json!([{ "day": "monday", "start": "08:00", "end": "23:59" }])).is_none());
    }
}
