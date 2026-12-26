//! Pickers: colour, time, and one with a search field for devices, rooms, variables, macros.
use crate::controls::{field, search};
use crate::icon::Icon;
use crate::theme::{body, colors, parse_hex, sizes, small, to_hex};
use crate::tree::marked;
use egui::{Color32, CornerRadius, Popup, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// One line of a [`pick`] list.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub id: i64,
    pub label: String,
    pub detail: String,
    pub icon: Icon,
    /// When set, the row is shown greyed and cannot be picked; it says, in plain words, why.
    pub reason: Option<String>,
}
impl Item {
    pub fn new(id: i64, label: impl Into<String>, detail: impl Into<String>, icon: Icon) -> Item { Item { id, label: label.into(), detail: detail.into(), icon, reason: None } }
    /// Show this row greyed and not pickable; `why` says what to do instead.
    pub fn locked(mut self, why: impl Into<String>) -> Item { self.reason = Some(why.into()); self }
}

/// Where the keyboard highlight sits after a move of `dy` (−1 up, +1 down, 0 stays): it steps over rows
/// that cannot be picked (`can[j]` false), never lands on one, and holds its place at a wall of them.
fn step(can: &[bool], at: usize, dy: i64) -> usize {
    let n = can.len();
    if n == 0 { return 0 }
    let mut at = at.min(n - 1);
    if dy != 0 {
        let mut j = at as i64;
        loop { let nj = (j + dy).clamp(0, n as i64 - 1); if nj == j { break } j = nj; if can[j as usize] { break } }
        if can[j as usize] { at = j as usize }
    }
    // Keep the highlight off a locked row (the one chosen on open, or after the list is filtered).
    if !can[at] { at = (at..n).chain((0..at).rev()).find(|&k| can[k]).unwrap_or(at); }
    at
}

/// How well a name fits what is typed: the name itself, one that begins so, one with a word that does, one that has it
/// inside, and what only has it somewhere else.
pub fn fits(name: &str, typed: &str) -> u8 {
    let (name, typed) = (name.to_lowercase(), typed.trim().to_lowercase());
    if typed.is_empty() || name == typed { 0 } else if name.starts_with(&typed) { 1 } else if typed.split_whitespace().all(|w| name.split(|c: char| !c.is_alphanumeric()).any(|n| n.starts_with(w))) { 2 } else if name.contains(&typed) { 3 } else { 4 }
}

/// Open the list of a [`pick`] the next time it is drawn, with the cursor in its search: for a window that asks for just
/// this, so that nobody has to click before typing. Call it once, in the same `ui` as the field, before it.
pub fn open(ui: &Ui, id: &str) { let me = ui.scope_id().with(("pick", id)); ui.data_mut(|d| d.insert_temp(me.with("open"), true)); }

/// Pick one of many: a field that opens a list with a search. For devices put the room and the id
/// into `detail`, because names repeat. Returns true when another one was picked.
pub fn pick(ui: &mut Ui, id: &str, value: &mut Option<i64>, items: &[Item], hint: &str, width: f32) -> bool {
    let (c, z) = (colors(), sizes());
    let w = if width <= 0.0 { ui.available_width() } else { width };
    let me = ui.scope_id().with(("pick", id));
    let (r, _) = ui.allocate_exact_size(vec2(w, z.control), Sense::hover());
    let resp = ui.interact(r, me, Sense::click());
    let now = value.and_then(|v| items.iter().find(|i| i.id == v));
    let shown = match (now, *value) { (Some(i), _) => i.label.clone(), (None, Some(v)) => format!("Missing ({v})"), _ => String::new() };
    resp.widget_info(|| { let mut w = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, if shown.is_empty() { hint } else { &shown }); w.hint_text = Some(hint.into()); w });
    if ui.data_mut(|d| d.remove_temp::<bool>(me.with("open"))).is_some() {
        Popup::open_id(ui.ctx(), Popup::default_response_id(&resp));
        // Start the keyboard cursor on the row that is chosen now, if any.
        let ai = value.and_then(|v| items.iter().position(|i| i.id == v)).unwrap_or(0);
        ui.data_mut(|d| { d.insert_temp(me.with("at"), ai); d.insert_temp(me.with("prevfind"), String::new()); });
    }
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
    ui.painter().rect(r, CornerRadius::same(5), if resp.hovered() { c.hover } else { c.raised }, Stroke::new(1.0, if open || resp.has_focus() { c.accent } else { c.line_strong }), StrokeKind::Inside);
    let mut x = r.left() + 9.0;
    if let Some(i) = now && i.icon != Icon::None { i.icon.paint(ui.painter(), pos2(x + 8.0, r.center().y), z.icon, i.icon.hue()); x += 24.0 }
    let (text, ink) = if shown.is_empty() { (hint, c.faint) } else { (shown.as_str(), if now.is_none() { c.danger } else { c.text }) };
    let g = ui.painter().layout_job(marked(text, "", body(), ink, r.right() - x - 24.0));
    let (gw, mut cut) = (g.size().x, g.elided);
    ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, ink);
    if let Some(i) = now && !i.detail.is_empty() {
        let g = ui.painter().layout_job(marked(&i.detail, "", small(), c.faint, (r.right() - x - gw - 36.0).max(1.0)));
        cut |= g.elided || r.right() - x - gw <= 80.0;
        if r.right() - x - gw > 80.0 { ui.painter().galley(pos2(x + gw + 8.0, r.center().y - g.size().y / 2.0), g, c.faint); }
    }
    Icon::Collapse.paint(ui.painter(), pos2(r.right() - 14.0, r.center().y), 11.0, c.muted);
    // What does not fit is told when the pointer rests on it.
    let whole = |i: &Item| if i.detail.is_empty() { i.label.clone() } else { format!("{}\n{}", i.label, i.detail) };
    if let Some(i) = now && cut && !open { resp.clone().on_hover_text(whole(i)); }

    let mut picked = None;
    let mem = me.with("find");
    Popup::menu(&resp).width(w.max(260.0)).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        // Arrow keys move the highlighted row; take them before the search field reads them.
        let dy = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) as i64 - i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) as i64);
        let mut find: String = ui.data(|d| d.get_temp(mem)).unwrap_or_default();
        let s = search(ui, &mut find, "Search", 0.0);
        if !s.has_focus() && !s.lost_focus() { s.request_focus() }
        let low = find.to_lowercase();
        let words: Vec<&str> = low.split_whitespace().collect();
        let mut hits: Vec<&Item> = items.iter().filter(|i| { let t = format!("{} {} {}", i.label, i.detail, i.id).to_lowercase(); words.iter().all(|w| t.contains(w)) }).collect();
        // The name itself first, then names that begin so.
        if !words.is_empty() { hits.sort_by_cached_key(|i| fits(&i.label, &find)) }
        // The highlighted row (what Enter takes). Back to the top when the search text changes.
        let at_key = me.with("at");
        let mut at: usize = ui.data(|d| d.get_temp(at_key)).unwrap_or(0);
        if ui.data(|d| d.get_temp::<String>(me.with("prevfind"))).as_deref() != Some(find.as_str()) { at = 0 }
        let n = hits.len();
        let can: Vec<bool> = hits.iter().map(|i| i.reason.is_none()).collect();
        at = step(&can, at, dy);
        if s.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { picked = hits.get(at).filter(|i| i.reason.is_none()).map(|i| i.id) }
        let row_h = z.row - ui.spacing().item_spacing.y;
        let mut area = egui::ScrollArea::vertical().max_height(280.0).auto_shrink([false, true]);
        if dy != 0 { area = area.vertical_scroll_offset((at as f32 * row_h - 140.0 + row_h).max(0.0)) }
        area.show_rows(ui, row_h, n, |ui, range| {
            for (k, i) in hits[range.clone()].iter().enumerate() {
                let idx = range.start + k;
                let off = i.reason.is_some();
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, idx == at, &i.label));
                let r = r.expand2(vec2(0.0, 3.0));
                if idx == at { ui.painter().rect_filled(r, CornerRadius::same(4), c.accent_soft); } else if resp.hovered() && !off { ui.painter().rect_filled(r, CornerRadius::same(4), c.press); }
                let mut x = r.left() + 8.0;
                if i.icon != Icon::None { i.icon.paint(ui.painter(), pos2(x + 8.0, r.center().y), z.icon, if off { c.faint } else { i.icon.hue() }); x += 24.0 }
                let ink = if off { c.faint } else { c.text };
                // A locked row shows its reason where the detail would be.
                let side: &str = if off { i.reason.as_deref().unwrap_or_default() } else { i.detail.as_str() };
                let d = ui.painter().layout_job(marked(side, &find, small(), c.faint, r.width() * 0.45));
                let (dx, mut cut) = (d.size().x, d.elided);
                ui.painter().galley(pos2(r.right() - 8.0 - dx, r.center().y - d.size().y / 2.0), d, c.faint);
                let g = ui.painter().layout_job(marked(&i.label, &find, body(), ink, r.right() - x - dx - 18.0));
                cut |= g.elided;
                ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, ink);
                if resp.clicked() && !off { picked = Some(i.id) }
                if off { resp.on_hover_text(i.reason.clone().unwrap_or_default()); } else if cut { resp.on_hover_text(whole(i)); }
            }
        });
        ui.data_mut(|d| { d.insert_temp(at_key, at); d.insert_temp(me.with("prevfind"), find.clone()); });
        if hits.is_empty() { crate::controls::hint(ui, if items.is_empty() { "Nothing to pick" } else { "Nothing matches" }); }
        if picked.is_some() { find.clear(); ui.close() }
        ui.data_mut(|d| d.insert_temp(mem, find));
    });
    if picked.is_some() && picked != *value { *value = picked; return true }
    false
}

/// Hue, saturation and brightness from 0 to 1, as they look on the screen.
fn to_hsv(k: Color32) -> [f32; 3] {
    let [r, g, b] = [k.r(), k.g(), k.b()].map(|v| v as f32 / 255.0);
    let (top, low) = (r.max(g).max(b), r.min(g).min(b));
    let d = top - low;
    let h = if d <= 0.0 { 0.0 } else if top == r { ((g - b) / d).rem_euclid(6.0) } else if top == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h / 6.0, if top <= 0.0 { 0.0 } else { d / top }, top]
}
fn of_hsv([h, s, v]: [f32; 3]) -> Color32 {
    let [r, g, b] = [5.0f32, 3.0, 1.0].map(|n| { let k = (n + h * 6.0).rem_euclid(6.0); ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8 });
    Color32::from_rgb(r, g, b)
}
/// Where a color is chosen by eye: strong to the right, bright at the top, and the hue in the strip below. A click or a
/// drag picks, the arrow keys move.
fn ground(ui: &mut Ui, me: egui::Id, value: &mut Color32) {
    let c = colors();
    // Black and grey have no hue of their own: the one chosen last stays.
    let mem = me.with("hsv");
    let mut now = ui.data(|d| d.get_temp::<(Color32, [f32; 3])>(mem)).filter(|(k, _)| k == value).map_or_else(|| to_hsv(*value), |(_, h)| h);
    let was = now;
    let grid = |ui: &Ui, r: Rect, nx: u32, ny: u32, at: &dyn Fn(f32, f32) -> Color32| {
        let mut m = egui::Mesh::default();
        for y in 0..=ny { for x in 0..=nx { let (u, v) = (x as f32 / nx as f32, y as f32 / ny as f32); m.colored_vertex(pos2(egui::lerp(r.x_range(), u), egui::lerp(r.y_range(), v)), at(u, v)); } }
        for y in 0..ny { for x in 0..nx { let i = y * (nx + 1) + x; m.add_triangle(i, i + 1, i + nx + 1); m.add_triangle(i + 1, i + nx + 1, i + nx + 2) } }
        ui.painter().add(m);
    };
    let keys = |ui: &Ui, r: &egui::Response| {
        if !r.has_focus() { return (0.0, 0.0) }
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        let n = |k| ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, k)) as f32;
        (n(egui::Key::ArrowRight) - n(egui::Key::ArrowLeft), n(egui::Key::ArrowUp) - n(egui::Key::ArrowDown))
    };
    let held = |r: &egui::Response| { let p = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on()); if p.is_some() { r.request_focus() } p };
    let edge = |r: &egui::Response| Stroke::new(1.0, if r.has_focus() { c.focus } else { c.line_strong });

    let (r, resp) = ui.allocate_exact_size(vec2(214.0, 120.0), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, "Color field"));
    if let Some(p) = held(&resp) { now[1] = ((p.x - r.left()) / r.width()).clamp(0.0, 1.0); now[2] = ((r.bottom() - p.y) / r.height()).clamp(0.0, 1.0) }
    let (x, y) = keys(ui, &resp);
    (now[1], now[2]) = ((now[1] + x / 20.0).clamp(0.0, 1.0), (now[2] + y / 20.0).clamp(0.0, 1.0));
    grid(ui, r, 12, 12, &|u, v| of_hsv([now[0], u, 1.0 - v]));
    ui.painter().rect_stroke(r, CornerRadius::ZERO, edge(&resp), StrokeKind::Inside);
    let dot = pos2(r.left() + now[1] * r.width(), r.bottom() - now[2] * r.height());
    ui.painter().with_clip_rect(r).circle_stroke(dot, 6.0, Stroke::new(2.0, Color32::BLACK));
    ui.painter().with_clip_rect(r).circle_stroke(dot, 5.0, Stroke::new(1.0, Color32::WHITE));

    let (r, resp) = ui.allocate_exact_size(vec2(214.0, 18.0), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::slider(true, (was[0] * 360.0) as f64, "Hue"));
    if let Some(p) = held(&resp) { now[0] = ((p.x - r.left()) / r.width()).clamp(0.0, 0.999) }
    now[0] = (now[0] + keys(ui, &resp).0 / 36.0).rem_euclid(1.0);
    grid(ui, r, 24, 1, &|u, _| of_hsv([u, 1.0, 1.0]));
    ui.painter().rect_stroke(r, CornerRadius::ZERO, edge(&resp), StrokeKind::Inside);
    let x = (r.left() + now[0] * r.width()).clamp(r.left() + 3.0, r.right() - 3.0);
    ui.painter().rect(Rect::from_center_size(pos2(x, r.center().y), vec2(6.0, 18.0)), CornerRadius::same(2), Color32::WHITE, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);

    if now != was { *value = of_hsv(now) }
    ui.data_mut(|d| d.insert_temp(mem, (*value, now)));
}

/// A colour: a swatch that opens a picker with a hex field and the usual LED colours.
pub fn color(ui: &mut Ui, id: &str, value: &mut Color32) -> bool {
    let (c, z) = (colors(), sizes());
    let me = ui.scope_id().with(("color", id));
    let (r, _) = ui.allocate_exact_size(vec2(96.0, z.control), Sense::hover());
    let resp = ui.interact(r, me, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, id));
    ui.painter().rect(r, CornerRadius::same(5), if resp.hovered() { c.hover } else { c.raised }, Stroke::new(1.0, c.line_strong), StrokeKind::Inside);
    ui.painter().rect(Rect::from_min_size(r.min + vec2(5.0, 5.0), vec2(22.0, r.height() - 10.0)), CornerRadius::same(3), *value, Stroke::new(1.0, c.line_strong), StrokeKind::Inside);
    ui.painter().text(pos2(r.left() + 34.0, r.center().y), egui::Align2::LEFT_CENTER, to_hex(*value), crate::theme::mono(), c.text);
    let before = *value;
    Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(230.0);
        ui.spacing_mut().slider_width = 210.0;
        ground(ui, me, value);
        ui.horizontal(|ui| for (n, name) in ["Red", "Green", "Blue"].into_iter().enumerate() {
            let mut rgb = [value.r(), value.g(), value.b()];
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(egui::RichText::new(name).font(small()).color(c.muted));
            let f = crate::controls::named(ui.add(egui::DragValue::new(&mut rgb[n]).range(0..=255)), name);
            if f.changed() { *value = Color32::from_rgb(rgb[0], rgb[1], rgb[2]) }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for (name, hex) in [("White", 0xFFFFFF), ("Warm white", 0xFFD9A0), ("Red", 0xFF0000), ("Orange", 0xFF7A00), ("Yellow", 0xFFE600), ("Green", 0x00FF00), ("Cyan", 0x00FFFF), ("Blue", 0x0000FF), ("Purple", 0x8000FF), ("Off", 0x000000)] {
                let k = Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
                let (r, b) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                ui.painter().rect(r, CornerRadius::same(4), k, Stroke::new(1.0, if b.hovered() { c.strong } else { c.line_strong }), StrokeKind::Inside);
                if b.on_hover_text(name).clicked() { *value = k }
            }
        });
        let mem = me.with("hex");
        let mut t: String = ui.data(|d| d.get_temp::<(Color32, String)>(mem)).filter(|(k, _)| *k == *value).map_or_else(|| to_hex(*value), |(_, t)| t);
        if field(ui, &mut t, "#rrggbb", 100.0).changed() && let Some(k) = parse_hex(&t) { *value = k }
        ui.data_mut(|d| d.insert_temp(mem, (*value, t)));
    });
    before != *value
}

/// "7:30 PM", "19:30", "730p" to minutes after midnight.
pub fn parse_time(s: &str) -> Option<u32> {
    let s = s.trim().to_lowercase();
    let (body, half) = if let Some(b) = s.strip_suffix("am").or(s.strip_suffix('a')) { (b, Some(false)) } else if let Some(b) = s.strip_suffix("pm").or(s.strip_suffix('p')) { (b, Some(true)) } else { (s.as_str(), None) };
    let body = body.trim();
    let (h, m) = match body.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        Some(_) => return None,
        None if body.len() >= 3 && body.is_ascii() => { let (h, m) = body.split_at(body.len() - 2); (h.parse().ok()?, m.parse().ok()?) }
        None => (body.parse().ok()?, 0),
    };
    let h = match half { Some(p) if (1..=12).contains(&h) => h % 12 + if p { 12 } else { 0 }, Some(_) => return None, None => h };
    (h < 24 && m < 60).then_some(h * 60 + m)
}
pub fn show_time(minutes: u32) -> String { let (h, m) = (minutes / 60 % 24, minutes % 60); format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" }) }
/// A time of day, in minutes after midnight. Type it any usual way, or use Up and Down.
pub fn time(ui: &mut Ui, id: &str, minutes: &mut u32) -> bool {
    let me = ui.scope_id().with(("time", id));
    let mut t: String = ui.data(|d| d.get_temp(me)).unwrap_or_else(|| show_time(*minutes));
    let r = field(ui, &mut t, "7:30 PM", 92.0);
    let mut new = None;
    if r.has_focus() {
        let step = ui.input(|i| if i.key_pressed(egui::Key::ArrowUp) { 1 } else if i.key_pressed(egui::Key::ArrowDown) { -1 } else { 0 }) * if ui.input(|i| i.modifiers.shift) { 60 } else { 5 };
        if step != 0 { let v = (*minutes as i32 + step).rem_euclid(1440) as u32; new = Some(v); t = show_time(v) }
        ui.data_mut(|d| d.insert_temp(me, t.clone()));
    }
    if r.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(me));
        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            new = parse_time(&t);
            if new.is_none() { crate::toast::warn(ui.ctx(), format!("\"{}\" is not a time, so it stays {}. Write it as 11:00 PM or 23:00.", t.trim(), show_time(*minutes))) }
        }
    }
    else if !r.has_focus() { ui.data_mut(|d| d.remove::<String>(me)); }
    if parse_time(&t).is_none() { ui.painter().rect_stroke(r.rect, CornerRadius::same(5), Stroke::new(1.5, colors().danger), StrokeKind::Inside); }
    match new { Some(v) if v != *minutes => { *minutes = v; true } _ => false }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_color_survives_the_way_there_and_back() {
        for k in [0xFFFFFF, 0x000000, 0xFF7A00, 0x8000FF, 0x12AB56, 0x808080, 0x0001FF] { let k = Color32::from_rgb((k >> 16) as u8, (k >> 8) as u8, k as u8); assert_eq!(of_hsv(to_hsv(k)), k); }
        assert_eq!(of_hsv([1.0 / 3.0, 1.0, 1.0]), Color32::from_rgb(0, 255, 0));
    }
    #[test]
    fn reads_times_the_way_people_type_them() {
        for (s, m) in [("7:30 PM", 1170), ("19:30", 1170), ("730p", 1170), ("12 am", 0), ("12:05pm", 725), ("0:00", 0), ("6", 360)] { assert_eq!(parse_time(s), Some(m), "{s}"); }
        for s in ["", "25:00", "7:3", "13 pm", "noon", "7:60"] { assert_eq!(parse_time(s), None, "{s}"); }
        assert_eq!(show_time(0), "12:00 AM"); assert_eq!(show_time(1170), "7:30 PM");
    }
    #[test]
    fn the_highlight_skips_rows_that_cannot_be_picked() {
        let can = [true, false, false, true, false];
        assert_eq!(step(&can, 0, 1), 3, "Down from the top skips the two locked rows to the next pickable one");
        assert_eq!(step(&can, 3, -1), 0, "Up skips back over the locked rows");
        assert_eq!(step(&can, 3, 1), 3, "at the last pickable row, Down stays (only locked rows below)");
        assert_eq!(step(&can, 0, -1), 0, "at the top, Up stays");
        assert_eq!(step(&can, 1, 0), 3, "a locked starting row is nudged to the nearest pickable one");
        assert_eq!(step(&[false, false], 1, 1), 1, "when every row is locked the highlight holds its place");
        assert_eq!(step(&[], 0, 1), 0, "an empty list is safe");
    }
}
