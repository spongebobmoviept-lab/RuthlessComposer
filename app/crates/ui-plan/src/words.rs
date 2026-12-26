//! What happens in the house: scenes, keypads, schedules and scripts, the way somebody would tell it.
use crate::data::{Key, Keypad, Line, Look, Scene, Script, Variable, many};
use crate::levels::{self, Change, Edit, Spot};
use crate::grid::{HEAD, cut, grid, group, plate, put};
use crate::hand::{Hand, Hit};
use area::Value;
use egui::{UiBuilder, Color32, CornerRadius, FontId, Frame, Margin, Rect, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use kit::theme::{body_medium, colors, medium, parse_hex, semibold, sizes, small};
use kit::{Icon, controls, menu};

/// What is drawn and not made of widgets still has its words.
fn named(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, text: &str) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    resp
}

// ------------------------------------------------------------ scenes
const LIGHT: f32 = 25.0;

/// What a right click on a scene, a script or another entry offers.
fn offers(r: &egui::Response, at: &str, hit: &mut Option<Hit>) {
    menu::context(r, |ui| {
        if menu::item(ui, Icon::Edit, "Change...", "").clicked() { *hit = Some(Hit::Open(at.into())) }
        if menu::item(ui, Icon::Duplicate, "Duplicate", "").clicked() { *hit = Some(Hit::Copy(at.into())) }
        menu::separator(ui);
        if menu::danger(ui, Icon::Delete, "Delete", "").clicked() { *hit = Some(Hit::Delete(at.into())) }
    });
}
/// Answers with what was clicked, or typed. `hand`: what is open at the right.
pub fn scenes(ui: &mut Ui, all: &[Scene], edit: &mut Edit, hand: &Hand) -> Option<Hit> {
    let mut out = None;
    kit::scroll(ui, "plan.scenes", |ui| controls::padded(ui, |ui| grid(ui, all.iter().enumerate(), 290.0, |(_, s)| HEAD + 6.0 + LIGHT * s.lights.len().max(1) as f32 + if s.then.is_some() { 24.0 } else { 0.0 } + 6.0, |ui, r, (i, s)| { let at = format!("/scenes/{i}"); let mut hit = None; let c = scene(ui, r, s, i, edit, hand.open.as_ref() == Some(&at), &at, &mut hit); if let Some(h) = c.map(Hit::Change).or(hit) { out = Some(h) } })));
    out
}
#[allow(clippy::too_many_arguments)]
fn scene(ui: &mut Ui, at: Rect, s: &Scene, n: usize, edit: &mut Edit, on: bool, path: &str, hit: &mut Option<Hit>) -> Option<Change> {
    let c = colors();
    // The card itself comes first: the levels on it stay what they are.
    let card = ui.interact(at, ui.scope_id().with(("scene", n)), Sense::click());
    card.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("Scene {}", s.name)));
    if card.clicked() { *hit = Some(Hit::Open(path.into())) }
    offers(&card, path, hit);
    let card = card.on_hover_text("Click to change it").on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut out = None;
    // What the program takes when the plan does not say it.
    let time = s.seconds.as_f64().unwrap_or(0.75);
    let slow = if time == 1.0 { "over 1 second".into() } else { format!("over {time} seconds") };
    let spot = Spot::Seconds(n);
    let field = Rect::from_min_max(pos2(at.right() - 72.0, at.top() + 4.0), pos2(at.right() - 8.0, at.top() + HEAD - 5.0));
    plate(ui, at, Icon::Scene, &s.name, if edit.is(&spot) { "" } else { &slow });
    if edit.is(&spot) { out = edit.field(ui, field, &format!("Seconds of {}", s.name), "0 to 3600 seconds", levels::seconds).map(|v| Change::Seconds(n, v)) }
    else if click(ui, Rect::from_min_max(pos2(at.right() - 120.0, at.top()), pos2(at.right(), at.top() + HEAD - 1.0)), ("seconds", n), &format!("{}: {slow}", s.name), "How long the lights take, in seconds. Click to change it.") { edit.begin(spot, time.to_string()) }
    let mut y = at.top() + HEAD + 5.0;
    let line = |y: f32| Rect::from_min_size(pos2(at.left() + 14.0, y), vec2(at.width() - 28.0, LIGHT));
    if s.lights.is_empty() { put(ui, line(y), at.left() + 14.0, "No lights yet", c.faint, at.width() - 28.0); y += LIGHT }
    for (i, l) in s.lights.iter().enumerate() {
        let r = line(y);
        y += LIGHT;
        let level = l.to.as_f64();
        let said = match level { Some(0.0) => "off".into(), Some(n) => format!("{n}%"), None => match &l.to { Value::String(s) => s.clone(), v => v.to_string() } };
        named(ui, r, ("light", n, i), &format!("{} {said}", l.light));
        let spot = Spot::Level(n, i);
        if edit.is(&spot) {
            put(ui, r, r.left(), &l.light, c.text, r.width() - 128.0);
            if let Some(v) = edit.field(ui, Rect::from_min_max(pos2(r.right() - 62.0, r.top()), r.right_bottom()), &format!("Level of {} in {}", l.light, s.name), "0 to 100", levels::level) { out = Some(Change::Level(n, l.key.clone(), v)) }
            continue;
        }
        let touch = Rect::from_min_max(pos2(r.right() - 120.0, r.top()), r.right_bottom());
        if !l.key.is_empty() && click(ui, touch, ("level", n, i), &format!("{} in {}: {said}", l.light, s.name), "Click to change the level, 0 to 100") { edit.begin(spot, level.map_or(said.clone(), |v| v.to_string())) }
        let bar = Rect::from_min_size(pos2(r.right() - 116.0, r.center().y - 2.5), vec2(74.0, 5.0));
        put(ui, r, r.left(), &l.light, if level == Some(0.0) { c.muted } else { c.text }, r.width() - 128.0);
        if let Some(n) = level {
            ui.painter().rect_filled(bar, CornerRadius::same(3), c.press);
            if n > 0.0 { ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * (n as f32 / 100.0).clamp(0.04, 1.0)), CornerRadius::same(3), c.amber); }
        }
        let g = cut(ui, &said, small(), c.muted, 40.0);
        ui.painter().galley(pos2(r.right() - g.size().x, r.center().y - g.size().y / 2.0), g, c.muted);
    }
    if let Some(t) = &s.then { put(ui, line(y), at.left() + 14.0, &format!("The key goes on to {t}"), c.faint, at.width() - 28.0); }
    if on || card.has_focus() || card.hovered() { ui.painter().rect_stroke(at, CornerRadius::same(8), Stroke::new(if on { 1.5 } else { 1.0 }, if on || card.has_focus() { c.accent } else { c.line_strong }), StrokeKind::Inside); }
    out
}
/// A part of a card that can be clicked.
fn click(ui: &mut Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, name: &str, tip: &str) -> bool {
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if resp.hovered() || resp.has_focus() { ui.painter().rect_filled(r.shrink(1.0), CornerRadius::same(4), colors().row_hover); }
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

// ------------------------------------------------------------ keypads
/// The height of one of the six places, and the width of the plate.
const PLACE: f32 = 32.0;
const PLATE: f32 = 128.0;

/// What a click on a keypad card asks for: open it, open one of its buttons, or open it and start adding a button.
pub enum Pick { Pad, Button(usize), Add }
/// Answers with what was clicked: a keypad, or one of its buttons. `on`: the one that is open at the right.
pub fn keypads(ui: &mut Ui, all: &[Keypad], on: Option<(&str, Option<usize>)>) -> Option<(String, Pick)> {
    let mut hit = None;
    kit::scroll(ui, "plan.keypads", |ui| controls::padded(ui, |ui| grid(ui, all, 370.0, |k| HEAD + 24.0 + PLACE * k.places.max(1) as f32, |ui, r, k| if let Some(n) = keypad(ui, r, k, on.filter(|o| o.0 == k.full).map(|o| o.1)) { hit = Some((k.full.clone(), n)) })));
    hit
}
fn keypad(ui: &mut Ui, at: Rect, k: &Keypad, on: Option<Option<usize>>) -> Option<Pick> {
    let c = colors();
    let mut hit = None;
    let resp = ui.interact(at, ui.scope_id().with(("pad", &k.full)), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on.is_some(), format!("Keypad {}", k.full)));
    if resp.on_hover_text("Change its buttons").clicked() { hit = Some(Pick::Pad) }
    plate(ui, at, Icon::Keypad, &k.name, &many(k.keys.len(), "button"));
    // The keypad itself, the way it hangs on the wall.
    let wall = Rect::from_min_size(pos2(at.left() + 12.0, at.top() + HEAD + 8.0), vec2(PLATE, PLACE * k.places.max(1) as f32 + 8.0));
    ui.painter().rect(wall, CornerRadius::same(7), c.window, Stroke::new(1.0, c.line_strong), StrokeKind::Inside);
    let mut y = wall.top() + 4.0;
    for (i, b) in k.keys.iter().enumerate() {
        let key = Rect::from_min_size(pos2(wall.left() + 4.0, y), vec2(wall.width() - 8.0, PLACE * b.size.max(1) as f32));
        y += key.height();
        button(ui, key.shrink(1.5), b);
        let does = Rect::from_min_max(pos2(wall.right() + 14.0, key.top()), pos2(at.right() - 12.0, key.bottom()));
        let first = if b.when.is_empty() || b.when == "pressed" { b.does.clone() } else { format!("{}: {}", crate::house::kit_word(&b.when), b.does) };
        put(ui, does, does.left(), &first, if b.does == "Nothing yet" { c.faint } else { c.text }, does.width());
        if on == Some(Some(i)) { ui.painter().rect_stroke(key.shrink(1.5), CornerRadius::same(4), Stroke::new(1.5, c.accent), StrokeKind::Inside); }
        let mut tip = format!("{}: {}", b.name, b.does);
        if b.lines.len() > 1 { tip = std::iter::once(b.name.clone()).chain(b.lines.iter().map(|l| format!("{}{}", "    ".repeat(l.depth), l.text))).collect::<Vec<_>>().join("\n") }
        let resp = ui.interact(key.union(does), ui.scope_id().with(("key", &k.full, i)), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{}: {}", b.name, b.does)));
        if resp.hovered() { ui.painter().rect_stroke(key.shrink(1.5), CornerRadius::same(4), Stroke::new(1.0, c.accent), StrokeKind::Inside); }
        if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { hit = Some(Pick::Button(i)) }
    }
    // A keypad with no button yet: an "Add a button" right on the card, so the first one does not need a click into the editor to find.
    if k.keys.is_empty() {
        let b = Rect::from_center_size(wall.center(), vec2((wall.width() - 16.0).min(118.0), 26.0));
        let resp = ui.interact(b, ui.scope_id().with(("add button", &k.full)), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add a button"));
        let lit = resp.hovered() || resp.has_focus();
        ui.painter().rect(b, CornerRadius::same(6), if lit { c.row_hover } else { Color32::TRANSPARENT }, Stroke::new(1.0, c.line_strong), StrokeKind::Inside);
        Icon::Add.paint(ui.painter(), pos2(b.left() + 15.0, b.center().y), sizes().icon - 2.0, if lit { c.text } else { c.muted });
        put(ui, b, b.left() + 30.0, "Add a button", if lit { c.text } else { c.muted }, b.width() - 40.0);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { hit = Some(Pick::Add) }
    }
    if on.is_some() { ui.painter().rect_stroke(at, CornerRadius::same(8), Stroke::new(1.5, c.accent), StrokeKind::Inside); }
    hit
}
fn button(ui: &Ui, r: Rect, b: &Key) {
    let c = colors();
    let p = ui.painter();
    p.rect(r, CornerRadius::same(4), c.raised, Stroke::new(1.0, c.line_strong), StrokeKind::Inside);
    // The light of the key: lit, with the colour it has when it is off around it.
    let led = |h: &str| parse_hex(h).filter(|l| *l != Color32::BLACK);
    let at = pos2(r.right() - 11.0, r.center().y);
    if let Some(on) = led(&b.on) { p.circle_filled(at, 3.5, on.lerp_to_gamma(c.strong, 0.25)); }
    p.circle_stroke(at, 5.0, Stroke::new(1.0, led(&b.off).unwrap_or(c.line_strong)));
    // As it will be engraved: its own words on two lines, else its name.
    let (up, low) = crate::keys::lines(&b.engraving);
    let all: Vec<&str> = if up.is_empty() && low.is_empty() { vec![b.name.as_str()] } else { [up.as_str(), low.as_str()].into_iter().filter(|t| !t.is_empty()).collect() };
    let mut y = r.center().y - 7.5 * all.len() as f32;
    for t in all {
        let g = cut(ui, t, FontId::new(sizes().small + 0.5, medium()), c.strong, r.width() - 30.0);
        p.galley(pos2(r.left() + 9.0, y + 7.5 - g.size().y / 2.0), g, c.strong);
        y += 15.0;
    }
}

// ------------------------------------------------------------ schedules and scripts
/// `seek`: a script or a schedule by its place in the plan, "/scripts/2": it is brought into view.
pub fn programming(ui: &mut Ui, look: &Look, edit: &mut Edit, seek: &mut Option<String>, hand: &Hand) -> Option<Hit> {
    let mut out = None;
    let wrong: Vec<String> = look.problems.iter().filter_map(|p| p.line.as_ref()).map(|l| l.whole()).collect();
    // One that needs something that is gone has a frame, and is found.
    let mut found = false;
    let mut mark = |ui: &mut Ui, at: String, top: f32| {
        let r = Rect::from_min_max(pos2(ui.max_rect().left(), top), pos2(ui.max_rect().right(), ui.cursor().top() - 4.0 - ui.spacing().item_spacing.y));
        if wrong.contains(&at) { ui.painter().rect_stroke(r, CornerRadius::same(8), Stroke::new(1.5, colors().warn), StrokeKind::Inside); }
        if seek.as_ref() == Some(&at) {
            // The list is not as long as it will be in the very first picture: until the card is really in view.
            let seen = ui.clip_rect();
            found = true;
            if seen.top() <= r.top() && (r.bottom() <= seen.bottom() || r.height() > seen.height()) { *seek = None } else { ui.scroll_to_rect_animation(r, Some(egui::Align::Center), egui::style::ScrollAnimation::none()); ui.ctx().request_repaint(); }
        }
    };
    kit::scroll(ui, "plan.scripts", |ui| controls::padded(ui, |ui| {
        ui.set_max_width(ui.available_width().min(900.0));
        if !look.schedules.is_empty() { group(ui, "Schedules", ""); for (n, s) in look.schedules.iter().enumerate() { let y = ui.cursor().top(); let at = format!("/schedules/{n}"); if let Some(c) = schedule(ui, s, n, edit, &at, hand, &mut out) { out = Some(Hit::Change(c)) } mark(ui, at, y) } ui.add_space(6.0) }
        if !look.scripts.is_empty() { group(ui, "Scripts", "When something happens"); for (n, s) in look.scripts.iter().enumerate() { let y = ui.cursor().top(); let at = format!("/scripts/{n}"); script(ui, s, Icon::named(&s.icon), &at, hand, &mut out); mark(ui, at, y) } ui.add_space(6.0) }
        for g in &look.agents {
            group(ui, &g.title, &g.about);
            for (n, e) in g.rows.iter().enumerate() { let y = ui.cursor().top(); let at = format!("/{}/{n}", g.part); card(ui, Icon::named(&g.icon), &e.name, &e.what, &e.lines, &at, hand, &mut out); mark(ui, at, y) }
            ui.add_space(6.0);
        }
        if !look.variables.is_empty() { group(ui, "Variables", "What the house remembers"); variables(ui, &look.variables, hand, &mut out); ui.add_space(8.0) }
    }));
    if !found { *seek = None }
    out
}
/// A click on the time of a schedule makes it a field.
fn schedule(ui: &mut Ui, s: &Script, n: usize, edit: &mut Edit, at: &str, hand: &Hand, hit: &mut Option<Hit>) -> Option<Change> {
    let mut out = None;
    let spot = Spot::Time(n);
    // The days stay where they are, only the time is changed.
    let days = s.when.split_once(", ").map_or("", |x| x.1);
    let nothing = [Line { depth: 0, icon: String::new(), text: "Nothing happens yet".into(), at: String::new() }];
    frame(ui, &format!("Schedule {}", s.name), at, hand, hit, |ui, hit| {
        ui.horizontal(|ui| {
            Icon::Scheduler.show(ui);
            if edit.is(&spot) {
                let (r, _) = ui.allocate_exact_size(vec2(230.0, 26.0), Sense::hover());
                out = edit.field(ui, r, &format!("Time of {}", s.name), "A time like 6:45 AM, or 10 minutes after sunset", levels::time).map(|(at, m)| Change::Time(n, at, m));
                controls::hint(ui, &format!("{days}. A time like 6:45 AM, or 10 minutes after sunset"));
                return;
            }
            // The title opens the side panel, the same as a script's title. The time is changed right here by the pencil beside it.
            ui.label(RichText::new(&s.when).font(FontId::new(sizes().font, semibold())).color(colors().strong));
            if !s.at.is_empty() && controls::icon_button(ui, Icon::Edit, "Change the time").on_hover_text("Change the time here. A time like 6:45 AM, or 10 minutes after sunset").clicked() { edit.begin(spot, levels::said(&s.at, s.minutes)) }
            controls::hint(ui, &s.name);
        });
        rows(ui, if s.lines.is_empty() { &nothing } else { &s.lines }, at, hand, hit);
    });
    out
}
/// The type of a variable, by the name it has in Composer.
fn kind(k: &str) -> &str { match k { "yes/no" => "Boolean", "text" => "String", "decimal" => "Float", "number" => "Number", k => k } }
fn variables(ui: &mut Ui, all: &[Variable], hand: &Hand, hit: &mut Option<Hit>) {
    for (n, v) in all.iter().enumerate() {
        let at = format!("/variables/{n}");
        // A row of the list, with the click under it.
        let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), sizes().row));
        let resp = ui.interact(r, ui.scope_id().with(("variable", n)), Sense::click());
        let on = hand.open.as_ref() == Some(&at);
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("Variable {}", v.name)));
        if on || resp.hovered() || resp.has_focus() { ui.painter().rect_filled(r, CornerRadius::same(5), if on { colors().select } else { colors().row_hover }); }
        if resp.clicked() { *hit = Some(Hit::Open(at.clone())) }
        offers(&resp, &at, hit);
        resp.on_hover_text("Click to change it").on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.horizontal(|ui| {
            ui.set_min_height(sizes().row);
            ui.add_space(4.0);
            let icon = match v.kind.as_str() { "yes/no" => Icon::Bool, "text" => Icon::Text, _ => Icon::Number };
            let c = colors();
            icon.show_with(ui, sizes().icon, if on { c.select_text } else { icon.hue() });
            ui.label(RichText::new(&v.name).font(body_medium()).color(if on { c.select_text } else { c.text }));
            ui.label(RichText::new(format!("{}, {}{}", kind(&v.kind), if v.value.is_empty() { "starts empty".into() } else { format!("starts with {}", match (v.kind.as_str(), v.value.as_str()) { ("yes/no", "yes") => "True", ("yes/no", "no") => "False", (_, t) => t }) }, if v.note.is_empty() { String::new() } else { format!(". {}", v.note) })).font(small()).color(if on { c.select_text } else { c.muted }));
        });
    }
}
fn script(ui: &mut Ui, s: &Script, icon: Icon, at: &str, hand: &Hand, hit: &mut Option<Hit>) {
    let nothing = [Line { depth: 0, icon: String::new(), text: "Nothing happens yet".into(), at: String::new() }];
    card(ui, icon, &s.when, if s.name.is_empty() { &s.note } else { &s.name }, if s.lines.is_empty() { &nothing } else { &s.lines }, at, hand, hit);
}
/// Whether an entry of the plan can be changed by hand: "/scripts/2".
fn ours(at: &str) -> bool { crate::hand::spot(at).is_some_and(|(p, _)| c4_area_plan::hand::PARTS.iter().any(|x| x.0 == p)) }
/// A card. Where it can be changed by hand, a click opens it at the right.
fn frame(ui: &mut Ui, name: &str, at: &str, hand: &Hand, hit: &mut Option<Hit>, add: impl FnOnce(&mut Ui, &mut Option<Hit>)) {
    if !ours(at) { return plain(ui, colors().line, |ui| add(ui, hit)) }
    let on = hand.open.as_deref() == Some(at);
    let r = ui.scope_builder(UiBuilder::new().id_salt(at).sense(Sense::click()), |ui| {
        let c = colors();
        plain(ui, if on || ui.response().has_focus() { c.accent } else if ui.response().hovered() { c.line_strong } else { c.line }, |ui| add(ui, hit));
    }).response;
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    if r.clicked() { *hit = Some(Hit::Open(at.into())) }
    offers(&r, at, hit);
    r.on_hover_cursor(egui::CursorIcon::PointingHand);
}
fn plain(ui: &mut Ui, line: Color32, add: impl FnOnce(&mut Ui)) {
    let c = colors();
    ui.add_space(2.0);
    Frame::new().fill(c.raised).stroke(Stroke::new(1.0, line)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| { ui.set_min_width(ui.available_width()); add(ui) });
    ui.add_space(4.0);
}
fn rows(ui: &mut Ui, lines: &[Line], at: &str, hand: &Hand, hit: &mut Option<Hit>) {
    for l in lines {
        if l.icon.is_empty() { controls::hint(ui, &l.text); continue }
        let on = !l.at.is_empty() && hand.step.as_ref() == Some(&l.at);
        // The line is known by its place only after it was drawn: the colour comes behind it.
        let back = ui.painter().add(egui::Shape::Noop);
        let r = ui.scope(|ui| told(ui, l, on)).response.rect;
        if l.at.is_empty() || !ours(at) { continue }
        let r = Rect::from_min_max(r.min - vec2(0.0, 2.0), pos2(ui.max_rect().right(), r.bottom() + 2.0));
        let resp = ui.interact(r, ui.scope_id().with(&l.at), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &l.text));
        if on || resp.hovered() || resp.has_focus() { ui.painter().set(back, egui::Shape::rect_filled(r, CornerRadius::same(4), if on { colors().select } else { colors().row_hover })); }
        if resp.on_hover_text("Click to change it").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { *hit = Some(Hit::Step(at.into(), l.at.clone())) }
    }
}
#[allow(clippy::too_many_arguments)]
fn card(ui: &mut Ui, icon: Icon, title: &str, about: &str, lines: &[Line], at: &str, hand: &Hand, hit: &mut Option<Hit>) {
    let c = colors();
    frame(ui, title, at, hand, hit, |ui, hit| {
        ui.horizontal_wrapped(|ui| {
            icon.show(ui);
            ui.label(RichText::new(title).font(FontId::new(sizes().font, semibold())).color(c.strong));
            if !about.is_empty() { controls::hint(ui, about); }
        });
        rows(ui, lines, at, hand, hit);
    });
}
pub fn step(ui: &mut Ui, l: &Line) { told(ui, l, false) }
/// `on`: it is the open one, on the colour of what is picked.
fn told(ui: &mut Ui, l: &Line, on: bool) {
    let c = colors();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        ui.add_space(4.0 + 22.0 * l.depth as f32);
        let icon = Icon::named(&l.icon);
        icon.show_with(ui, sizes().icon - 2.0, if on { c.select_text } else { icon.hue() });
        ui.add(egui::Label::new(RichText::new(&l.text).color(if on { c.select_text } else if l.icon == "comment" { c.muted } else { c.text })).wrap());
    });
}
