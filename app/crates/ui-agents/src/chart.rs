//! "Graphs" of a scene, as in Composer: the level of each load over time, from its delays and rates.
//! Composer's SceneChart "Graph Scale:" and "Show as one chart" are here; our own "Fit" scale stays beside them.
use crate::parts::small;
use crate::work::{b, i, list, s};
use area::Value;
use egui::{Align2, Stroke, Ui, pos2, vec2};
use kit::{colors, controls};

/// What stays set while the window is open: the time scale and whether all loads share one chart.
#[derive(Default)]
pub struct View {
    /// Seconds between the time marks. 0 is our own "Fit": at most a handful of marks, chosen for the scene.
    scale: i64,
    /// All loads in one chart instead of one each (Composer's "Show as one chart").
    one: bool,
}

/// One stretch of a line: from when, how long, and the level at both ends. `waits`: it is a delay.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Part { from: f64, len: f64, a: f64, z: f64, waits: bool }
/// What a load does in a scene, in seconds and percent. The level it starts at is not known: a load whose first action
/// turns it off is drawn from full, any other from off, as Composer draws it.
fn parts(m: &Value) -> Vec<Part> {
    let steps: Vec<&Value> = list(m, "elements").iter().filter(|e| b(e, "level_enabled")).collect();
    let mut level = match steps.first() { Some(e) if i(e, "level") == 0 => 100.0, _ => 0.0 };
    let (mut at, mut out) = (0.0, vec![]);
    for e in steps {
        let wait = i(e, "delay").max(0) as f64 / 1000.0;
        if wait > 0.0 { out.push(Part { from: at, len: wait, a: level, z: level, waits: true }); at += wait }
        let (dims, to) = match s(m, "load") { "switch" => (false, if i(e, "level") > 0 { 100.0 } else { 0.0 }), "fan" => (false, i(e, "level") as f64 * 25.0), _ => (true, i(e, "level") as f64) };
        let ramp = if dims { i(e, "level_rate").max(0) as f64 / 1000.0 } else { 0.0 };
        out.push(Part { from: at, len: ramp, a: level, z: to, waits: false });
        (at, level) = (at + ramp, to);
    }
    out
}
fn end(p: &[Part]) -> f64 { p.last().map_or(0.0, |p| p.from + p.len) }
/// A round step for the marks of the time, so that there are at most seven.
fn step(most: f64) -> f64 { [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0, 7200.0, 21_600.0].into_iter().find(|s| most / s <= 6.0).unwrap_or(43_200.0) }
fn time(t: f64) -> String { if t >= 60.0 && t % 60.0 == 0.0 { if t >= 3600.0 && t % 3600.0 == 0.0 { format!("{} h", t / 3600.0) } else { format!("{} min", t / 60.0) } } else { format!("{t} s") } }
/// How wide the chart is in seconds, and the seconds between its marks, for the chosen scale.
/// Fit (0) picks the step so there are a handful of marks. A set scale marks at that many seconds and is at least one
/// mark wide, as Composer's XMax does.
fn span(rows: &[(String, Vec<Part>)], scale: i64) -> (f64, f64) {
    let dur = rows.iter().map(|r| end(&r.1)).fold(0.0, f64::max);
    if scale <= 0 { let most = dur.max(1.0); (most, step(most)) } else { let g = scale as f64; (dur.max(g), g) }
}
/// The marks, with a guard so a tiny scale over a long scene cannot draw thousands of lines.
fn marks(most: f64, g: f64) -> impl Iterator<Item = f64> { let n = ((most / g + 1e-9).floor() as i64).clamp(0, 400); (0..=n).map(move |k| k as f64 * g) }
/// What a line says in words, for the pointer and for who cannot see it.
fn words(p: &[Part]) -> String {
    if p.is_empty() { return "Its level stays as it is".into() }
    let round = |t: f64| (t * 100.0).round() / 100.0;
    p.iter().map(|p| if p.waits { format!("waits {} s", round(p.len)) } else if p.len > 0.0 { format!("to {} % in {} s", p.z, round(p.len)) } else { format!("to {} % at once", p.z) }).collect::<Vec<_>>().join(", then ")
}

/// The scales Composer offers (its bare 1/2/5/10/30/60/300 seconds), with our own "Fit" in front.
const SCALES: &[(i64, &str)] = &[(0, "Fit"), (1, "1 s"), (2, "2 s"), (5, "5 s"), (10, "10 s"), (30, "30 s"), (60, "1 min"), (300, "5 min")];

/// False when it is closed.
pub fn window(ctx: &egui::Context, scene: &Value, view: &mut View) -> bool {
    let rows: Vec<(String, Vec<Part>)> = list(scene, "members").iter().map(|m| (format!("{}{}{}", s(m, "room"), if s(m, "room").is_empty() { "" } else { " > " }, s(m, "name")), parts(m))).collect();
    let mut close = false;
    let open = crate::parts::window(ctx, &format!("Graphs of {}", s(scene, "name")), 760.0, |ui| {
        small(ui, "The level of each load after Activate. Grey is its delay. What it was before is not known: drawn from off, or from full when it is turned off.");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // The caption is painted, not a widget, so the one thing named "Graph Scale" is the list itself.
            let cap = ui.painter().layout_no_wrap("Graph Scale".to_string(), kit::theme::body(), colors().muted);
            let (lr, _) = ui.allocate_exact_size(vec2(cap.size().x + 8.0, 20.0), egui::Sense::hover());
            ui.painter().galley(pos2(lr.left(), lr.center().y - cap.size().y / 2.0), cap, colors().muted);
            controls::choice(ui, "Graph Scale", &mut view.scale, SCALES, 92.0);
            // Composer hides this when there is only one load.
            if rows.len() >= 2 { ui.add_space(14.0); controls::switch(ui, &mut view.one, "Show as one chart"); }
        });
        ui.add_space(6.0);
        let (most, g) = span(&rows, view.scale);
        if view.one && rows.len() >= 2 { combined(ui, &rows, most, g); } else {
            for (name, p) in &rows { line(ui, name, p, most, g); }
            axis(ui, most, g);
        }
    }, |ui, enter| close = controls::button(ui, kit::Icon::Close, "Close").clicked() || enter);
    open && !close
}
const NAME: f32 = 210.0;
const TALL: f32 = 46.0;
/// The end stands a little before the edge, so that the last level can be seen as a line.
fn x(r: egui::Rect, t: f64, most: f64) -> f32 { r.left() + NAME + (t / most) as f32 * (r.width() - NAME - 60.0) }
fn line(ui: &mut Ui, name: &str, p: &[Part], most: f64, g: f64) {
    let c = colors();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), TALL), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name}: {}", words(p))));
    let y = |l: f64| r.bottom() - 8.0 - (l / 100.0) as f32 * (TALL - 16.0);
    let mut job = egui::text::LayoutJob::simple(name.into(), kit::theme::body(), c.text, NAME - 14.0);
    job.wrap.max_rows = 2;
    let g2 = ui.painter().layout_job(job);
    ui.painter().galley(pos2(r.left(), r.center().y - g2.size().y / 2.0), g2, c.text);
    for t in marks(most, g) { ui.painter().vline(x(r, t, most), r.y_range(), Stroke::new(1.0, c.line)); }
    ui.painter().hline(x(r, 0.0, most)..=r.right() - 44.0, y(0.0), Stroke::new(1.0, c.line_strong));
    let stroke = |waits: bool| Stroke::new(2.0, if waits { c.muted } else { c.accent });
    for p in p { ui.painter().line_segment([pos2(x(r, p.from, most), y(p.a)), pos2(x(r, p.from + p.len, most), y(p.z))], stroke(p.waits)); }
    match p.last() {
        Some(l) => {
            let from = x(r, l.from + l.len, most);
            ui.painter().line_segment([pos2(from, y(l.z)), pos2(r.right() - 44.0, y(l.z))], stroke(false));
            ui.painter().text(pos2(r.right(), y(l.z).clamp(r.top() + 8.0, r.bottom() - 8.0)), Align2::RIGHT_CENTER, format!("{} %", l.z), kit::theme::small(), c.text);
        }
        None => { ui.painter().text(pos2(x(r, 0.0, most) + 8.0, r.center().y), Align2::LEFT_CENTER, words(p), kit::theme::small(), c.muted); }
    }
    resp.on_hover_text(words(p));
}
fn axis(ui: &mut Ui, most: f64, g: f64) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), egui::Sense::hover());
    for t in marks(most, g) { ui.painter().text(pos2(x(r, t, most), r.top()), Align2::CENTER_TOP, time((t * 100.0).round() / 100.0), kit::theme::small(), colors().muted); }
}
/// All loads in one chart, each its own colour, with a legend (Composer's "Show as one chart").
fn combined(ui: &mut Ui, rows: &[(String, Vec<Part>)], most: f64, g: f64) {
    let c = colors();
    let hues = [c.blue, c.orange, c.teal, c.purple, c.amber, c.green, c.red, c.sky, c.grey];
    const H: f32 = 230.0;
    const LEFT: f32 = 40.0;
    const RIGHT: f32 = 14.0;
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), H), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "All loads over time".to_string()));
    let x = |t: f64| r.left() + LEFT + (t / most) as f32 * (r.width() - LEFT - RIGHT);
    let y = |l: f64| r.bottom() - 20.0 - (l / 100.0) as f32 * (H - 34.0);
    // Level marks across, and the time marks down.
    for pct in [0.0, 25.0, 50.0, 75.0, 100.0] {
        ui.painter().hline(x(0.0)..=x(most), y(pct), Stroke::new(1.0, if pct == 0.0 { c.line_strong } else { c.line }));
        ui.painter().text(pos2(r.left() + LEFT - 6.0, y(pct)), Align2::RIGHT_CENTER, format!("{pct:.0}%"), kit::theme::small(), c.muted);
    }
    for t in marks(most, g) {
        ui.painter().vline(x(t), y(100.0)..=y(0.0), Stroke::new(1.0, c.line));
        ui.painter().text(pos2(x(t), r.bottom() - 16.0), Align2::CENTER_TOP, time((t * 100.0).round() / 100.0), kit::theme::small(), c.muted);
    }
    for (idx, (_, p)) in rows.iter().enumerate() {
        let col = hues[idx % hues.len()];
        for seg in p { ui.painter().line_segment([pos2(x(seg.from), y(seg.a)), pos2(x(seg.from + seg.len), y(seg.z))], Stroke::new(2.0, col)); }
        if let Some(l) = p.last() { ui.painter().line_segment([pos2(x(l.from + l.len), y(l.z)), pos2(x(most), y(l.z))], Stroke::new(2.0, col)); }
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for (idx, (name, p)) in rows.iter().enumerate() {
            let col = hues[idx % hues.len()];
            let galley = ui.painter().layout_no_wrap(name.clone(), kit::theme::small(), c.text);
            let (rr, rsp) = ui.allocate_exact_size(vec2(12.0 + 5.0 + galley.size().x + 14.0, 16.0), egui::Sense::hover());
            ui.painter().rect_filled(egui::Rect::from_min_size(pos2(rr.left(), rr.center().y - 6.0), vec2(12.0, 12.0)), 2.0, col);
            ui.painter().galley(pos2(rr.left() + 17.0, rr.center().y - galley.size().y / 2.0), galley, c.text);
            rsp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name.clone()));
            rsp.on_hover_text(words(p));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use area::json;
    #[test]
    fn a_load_waits_then_ramps_and_a_switch_jumps() {
        let e = |delay: i64, level: i64, rate: i64| json!({ "level_enabled": true, "delay": delay, "level": level, "level_rate": rate });
        let p = parts(&json!({ "load": "dimmer", "elements": [e(2000, 40, 750), e(0, 0, 1000)] }));
        assert_eq!(p, [Part { from: 0.0, len: 2.0, a: 0.0, z: 0.0, waits: true }, Part { from: 2.0, len: 0.75, a: 0.0, z: 40.0, waits: false }, Part { from: 2.75, len: 1.0, a: 40.0, z: 0.0, waits: false }]);
        assert_eq!((end(&p), words(&p).as_str()), (3.75, "waits 2 s, then to 40 % in 0.75 s, then to 0 % in 1 s"));
        // Turned off: from full. A switch takes no time, whatever is stored for it.
        let p = parts(&json!({ "load": "switch", "elements": [e(0, 0, 5000)] }));
        assert_eq!(p, [Part { from: 0.0, len: 0.0, a: 100.0, z: 0.0, waits: false }]);
        assert!(parts(&json!({ "load": "dimmer", "elements": [json!({ "level_enabled": false, "level": 0 })] })).is_empty());
        assert_eq!((step(1.0), step(6.0), step(90.0)), (0.25, 1.0, 15.0));
    }
    #[test]
    fn scale_sets_span_and_marks_are_capped() {
        let rows = vec![("A".to_string(), vec![Part { from: 0.0, len: 4.0, a: 0.0, z: 100.0, waits: false }])];
        // Fit: a handful of marks over the real duration.
        assert_eq!(span(&rows, 0), (4.0, 1.0));
        // A set scale marks every that-many seconds and is at least one mark wide.
        assert_eq!(span(&rows, 10), (10.0, 10.0));
        assert_eq!(span(&rows, 2), (4.0, 2.0));
        // A tiny scale over a long scene cannot draw thousands of marks.
        assert!(marks(100_000.0, 1.0).count() <= 402);
        assert_eq!(marks(4.0, 2.0).collect::<Vec<_>>(), vec![0.0, 2.0, 4.0]);
    }
}
