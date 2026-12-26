//! The rest of the house in a room: shades, doors and locks, sensors, the alarm. Each says how it is and
//! has the one or two buttons that make sense now.
use super::reach::Reach;
use super::{Want, room::line};
use crate::live::{self, Mood, Other, Room};
use area::json;
use egui::{Align, Color32, FontId, Layout, RichText, Ui};
use kit::controls::{self, Tone};
use kit::theme::{medium, semibold, small};
use kit::{Icon, Waits, colors, sizes, states};

/// What is typed on the alarm card. It is forgotten as soon as it is sent.
#[derive(Default)]
pub struct Keypad { code: String, bypass: bool, /** A command went to this panel; the answer is not here yet. */ asked: Option<i64>, /** What the panel did not take: the panel, how it was then, and why. It goes with the next try, or when the panel changes. */ no: Option<(i64, String, String)>, /** Put the cursor back into the field. */ again: bool }
impl Keypad {
    /// The panel did not take it: the field is ready for the next try.
    /// True when the card of this panel says so itself.
    pub fn refused(&mut self, panel: i64, state: &str, why: &str) -> bool {
        if self.asked.take_if(|a| *a == panel).is_none() { return false }
        self.again = true;
        self.no = Some((panel, state.into(), why.into()));
        true
    }
    pub fn taken(&mut self, panel: i64) { self.asked.take_if(|a| *a == panel); }
}

pub fn ink(m: Mood) -> Color32 { let c = colors(); match m { Mood::Quiet => c.muted, Mood::On => c.accent_hover, Mood::Look => c.warn, Mood::Danger => c.danger } }
pub(super) fn act(o: &Other, op: &'static str, key: &str, v: area::Value) -> Want { Want::Do { op, args: { let mut a = json!({ "id": o.id }); a[key] = v; a }, on: o.id, done: String::new() } }
/// Asked first: afterwards somebody can come in.
pub(super) fn sure(o: &Other, verb: &str, then: Want) -> Want { Want::Sure { title: format!("{verb} {}", o.name), text: format!("{verb} \"{}\" now? Somebody can come in then.", o.name), yes: verb.into(), then: Box::new(then) } }

/// The state, right-aligned at the end of a line. A thing without one says why, and a click goes where that is put right.
fn state(ui: &mut Ui, o: &Other, net: &Reach, wants: &mut Vec<Want>) {
    let (mut text, mood) = o.says();
    if o.silent() {
        let ids = [o.driver, o.id];
        let seen = net.seen(ids);
        let (text, why) = if net.never(ids) { ("Not identified yet", "Give it its address in Connections, then it tells how it is.") } else { (live::SILENT, seen.as_ref().map_or("It has not told the controller how it is. It may be offline or without power.", |s| s.why.as_str())) };
        let link = ui.add(egui::Button::new(RichText::new(text).font(small()).color(colors().accent_hover)).frame(false).small()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if link.on_hover_text(format!("{why} Click: its connections and address")).clicked() { wants.push(Want::Connections(if o.driver > 0 { o.driver } else { o.id })) }
        if let Some(s) = seen { ui.label(RichText::new(&s.text).font(small()).color(if s.here { colors().ok } else { colors().warn })).on_hover_text(&s.why); }
        return;
    }
    // A lock tells who: "Unlocked by Control4", "Locked manually".
    if !o.last.is_empty() && o.last != "Initial State" { text = if o.last.to_lowercase().starts_with(&text.to_lowercase()) { o.last.clone() } else { format!("{text}, {}", o.last) } }
    ui.label(RichText::new(text).font(FontId::new(sizes().font, if mood == Mood::Quiet { kit::theme::body().family } else { medium() })).color(ink(mood)));
}

/// Shades and blinds. `level` draws the slider: it belongs to the room's page.
pub fn shades(ui: &mut Ui, r: &Room, net: &Reach, busy: &dyn Fn(i64) -> bool, wants: &mut Vec<Want>, mut level: impl FnMut(&mut Ui, &Other, f32) -> Option<i64>) {
    let list: Vec<&Other> = r.others.iter().filter(|o| o.kind == "shade").collect();
    if list.is_empty() { return }
    controls::card(ui, "Shades", |ui| {
        if list.len() > 1 {
            ui.horizontal(|ui| {
                controls::hint(ui, &format!("{} of {} open", list.iter().filter(|o| o.says().1 == Mood::On).count(), list.len()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| for (icon, text, what) in [(Icon::Down, "Close all", "close"), (Icon::Up, "Open all", "open")] {
                    if controls::button(ui, icon, text).clicked() { wants.push(Want::Do { op: "shades_all", args: json!({ "room": r.id, "move": what }), on: r.id, done: String::new() }) }
                });
            });
        }
        for o in list {
            let mood = o.says().1;
            line(ui, &o.name, |ui, at| Icon::Blinds.paint(ui.painter(), at, 18.0, if mood == Mood::On { colors().teal } else { colors().faint }), |ui, name| {
                if controls::icon_button(ui, Icon::Down, &format!("Close {name}")).clicked() { wants.push(act(o, "shade", "move", json!("close"))) }
                if o.can.stop && controls::icon_button(ui, Icon::Stop, &format!("Stop {name}")).clicked() { wants.push(act(o, "shade", "move", json!("stop"))) }
                if controls::icon_button(ui, Icon::Up, &format!("Open {name}")).clicked() { wants.push(act(o, "shade", "move", json!("open"))) }
                if o.can.level && let Some(v) = level(ui, o, o.target.or(o.level).unwrap_or(0.0) as f32) { wants.push(act(o, "shade", "level", json!(v))) }
                state(ui, o, net, wants);
                if busy(o.id) { states::busy(ui) }
            });
        }
    });
}

/// Locks, doors, gates, relays, and below them what only reports.
pub fn doors(ui: &mut Ui, r: &Room, net: &Reach, waits: &mut Waits<i64, bool>, busy: &dyn Fn(i64) -> bool, wants: &mut Vec<Want>) {
    let works: Vec<&Other> = r.others.iter().filter(|o| matches!(o.kind.as_str(), "lock" | "relay")).collect();
    let sees: Vec<&Other> = r.others.iter().filter(|o| o.kind == "sensor").collect();
    if works.is_empty() && sees.is_empty() { return }
    controls::card(ui, "Locks & Sensors", |ui| {
        for o in works {
            let (mood, lock) = (o.says().1, o.kind == "lock");
            let icon = if lock { if mood == Mood::Quiet { Icon::Lock } else { Icon::Unlock } } else { live::icon(&o.kind, &o.proxy) };
            line(ui, &o.name, |ui, at| icon.paint(ui.painter(), at, 18.0, if mood == Mood::Quiet { colors().faint } else { ink(mood) }), |ui, name| {
                if lock {
                    let locked = o.lock.eq_ignore_ascii_case("locked");
                    if locked { if controls::button(ui, Icon::Unlock, "Unlock...").on_hover_text(format!("Unlock {name}")).clicked() { wants.push(sure(o, "Unlock", act(o, "lock", "locked", json!(false)))) } }
                    else if controls::button(ui, Icon::Lock, "Lock").on_hover_text(format!("Lock {name}")).clicked() { wants.push(act(o, "lock", "locked", json!(true))) }
                } else if o.is_switch() {
                    if let Some(on) = waits.switch(ui, o.id, o.closed == Some(true), "", name) { wants.push(act(o, "relay", "move", json!(if on { "close" } else { "open" }))) }
                } else {
                    // Only the way it can go now; both while it says nothing.
                    let w = &o.words;
                    for (to, verb, side, icon) in [("close", &w.to_close, "closed", Icon::Down), ("open", &w.to_open, "open", Icon::Up)] {
                        if o.closed == Some(to == "close") { continue }
                        // A lock on a relay is unlocked when it is closed: the side that stands out is the way in.
                        let asks = w.way_in && w.tells == side;
                        let icon = match verb.as_str() { "Lock" => Icon::Lock, "Unlock" => Icon::Unlock, _ => icon };
                        if controls::button(ui, icon, &if asks { format!("{verb}...") } else { verb.clone() }).on_hover_text(format!("{verb} {name}")).clicked() {
                            let go = act(o, "relay", "move", json!(to));
                            wants.push(if asks { sure(o, verb, go) } else { go })
                        }
                    }
                }
                state(ui, o, net, wants);
                if o.battery_low() { Icon::Battery.show_with(ui, 18.0, colors().warn).on_hover_text(format!("Its battery is low ({})", o.battery)); }
                if busy(o.id) { states::busy(ui) }
            });
        }
        for o in sees {
            let (_, mood) = o.says();
            let icon = live::icon(&o.kind, &o.proxy);
            line(ui, &o.name, |ui, at| icon.paint(ui.painter(), at, 18.0, if mood == Mood::Quiet { colors().faint } else { ink(mood) }), |ui, _| state(ui, o, net, wants));
        }
    });
}

/// The alarm: how it is, and arm and disarm with the code.
pub fn alarm(ui: &mut Ui, r: &Room, pad: &mut Keypad, busy: &dyn Fn(i64) -> bool, wants: &mut Vec<Want>) {
    let c = colors();
    for o in r.others.iter().filter(|o| o.kind == "security" && !o.state.is_empty()) {
        let (text, mood) = o.says();
        let off = o.state.to_uppercase().starts_with("DISARMED");
        ui.push_id(o.id, |ui| controls::card(ui, &o.name, |ui| {
            ui.horizontal(|ui| {
                Icon::Security.show_with(ui, 22.0, if mood == Mood::Quiet { c.muted } else { ink(mood) });
                ui.label(RichText::new(text).font(FontId::new(sizes().title, semibold())).color(if mood == Mood::Quiet { c.strong } else { ink(mood) }));
                if busy(o.id) { states::busy(ui) }
            });
            if !o.trouble.is_empty() { states::note(ui, Icon::Warning, &o.trouble) }
            pad.no.take_if(|n| n.0 == o.id && n.1 != o.state);
            if let Some(n) = pad.no.as_ref().filter(|n| n.0 == o.id) { states::note(ui, Icon::Warning, &n.2) }
            if off && !o.arm_failed.is_empty() { ui.label(RichText::new("The last try to arm it failed.").font(small()).color(c.warn)); }
            ui.horizontal_wrapped(|ui| {
                let code = controls::password(ui, &mut pad.code, "Code", 96.0);
                if std::mem::take(&mut pad.again) { code.request_focus() }
                let send = |pad: &mut Keypad, mut a: area::Value| { a["id"] = json!(o.id); pad.asked = Some(o.id); pad.no = None; let code = std::mem::take(&mut pad.code); if !code.trim().is_empty() { a["user_code"] = json!(code.trim()) } Want::Do { op: "alarm", args: a, on: o.id, done: String::new() } };
                let typed = !pad.code.trim().is_empty();
                if off {
                    let why = if o.can.code_to_arm && !typed { "Type the code first: this alarm asks for it" } else { "" };
                    if o.can.arm.is_empty() { controls::hint(ui, "This panel does not say how it can be armed."); }
                    for k in &o.can.arm { if controls::button_with(ui, Icon::Security, &format!("Arm {k}"), Tone::Normal, why.is_empty(), why).clicked() { let a = json!({ "arm": k, "bypass": pad.bypass }); pad.bypass = false; wants.push(send(pad, a)) } }
                    if !why.is_empty() { controls::hint(ui, "Type the code first."); }
                    if o.open_zones.unwrap_or(0) > 0 { controls::switch(ui, &mut pad.bypass, "Leave the open zones out"); }
                } else {
                    let enter = typed && code.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if controls::button_with(ui, Icon::Unlock, "Disarm", Tone::Normal, typed, "Type the code first").clicked() || enter { wants.push(send(pad, json!({ "disarm": true }))) }
                    if !typed { controls::hint(ui, "Type the code first."); }
                }
            });
        }));
    }
}
