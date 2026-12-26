//! The questions of this page that are more than one line.
use crate::data::*;
use crate::exchange::{Done, Replace};
use crate::fresh::{Fresh, Wish};
use crate::detail::{hex, lines, as_text, info, many_kind, pick, rgb, sent, settings, text};
use area::{Cx, Value, json};
use egui::{Context, Id, Key, Popup, Response, Ui};
use kit::controls::Tone;
use kit::props::Kind;
use kit::theme::{parse_hex, to_hex};
use kit::{Icon, colors, controls, dialog, pickers, states};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

pub enum Dialog {
    /// `keep`: save the whole project on this computer first.
    Remove { ids: Vec<i64>, keep: bool },
    /// Move or copy to a place picked from a list: for those who do not like dragging.
    Place { ids: Vec<i64>, copy: bool, icon: Icon, to: Option<i64>, name: String },
    /// Settings of one item to several others.
    Apply { id: i64, keys: BTreeSet<String>, to: BTreeSet<i64>, find: String },
    /// `eq`: whether this room hides the equalizer, when it can be told; the flag: that goes along.
    Menus { id: i64, menus: BTreeSet<String>, rooms: BTreeSet<i64>, find: String, eq: Option<bool>, with_eq: bool },
    Action { id: i64, name: String, command: String, params: Vec<Param>, values: HashMap<String, String>, list: VariableList },
    /// The variable a setting of a driver follows, as "device,variable". `kind`: only of this kind.
    Variable { id: i64, name: String, kind: String, was: String, to: String, list: VariableList },
    Preset { id: i64, name: String, level: i64 },
    /// `free`: the positions left, each with the largest button that fits there.
    Button { id: i64, at: i64, slots: i64, free: Vec<(i64, i64)>, name: String, /** Its engraving: the upper and the lower line. The upper one goes along with the name until somebody types in it. */ text: (String, String), own: bool },
    /// The devices a setting of a driver works with.
    Devices { id: i64, name: String, all: Vec<(i64, String, String)>, was: Vec<i64>, on: BTreeSet<i64>, find: String },
    /// The lights a load group works.
    Group { id: i64, was: BTreeSet<i64>, on: BTreeSet<i64>, find: String },
    /// Devices that get what the project gives to new ones, and which part of it.
    Defaults { on: BTreeSet<i64>, style: bool, leds: bool, backlight: bool, find: String },
    /// Composer's Driver Information.
    Info { id: i64, room: String },
    /// Another device takes the place of this one, and what came of it.
    Replace(Box<Replace>),
    Replaced(Done),
    /// What a device that was just added still needs.
    Fresh(Box<Fresh>),
    /// What a message had no room for: a title and its lines.
    More(String, Vec<String>),
}
/// What the answer was.
pub enum Answer {
    Remove(Vec<i64>, bool),
    Place { ids: Vec<i64>, copy: bool, to: i64, name: Option<String> },
    /// The items, and each setting as `apply_settings` takes it.
    Apply(Vec<i64>, Vec<Value>),
    Do(&'static str, Value, String),
    /// The same for several things: (op, arguments, its label)
    Many(&'static str, Value, String),
    /// (arguments, name of the old one)
    Replace(Value, String),
    /// The Replace window was closed without an answer: what was chosen in it, for when it is opened again.
    Kept(Box<Replace>),
    /// Let the device take its address, in Connections.
    Identify(i64),
    /// Something about the device that was just added. Its window stays until all of it is saved.
    Fresh(Wish),
    /// Ask whether to delete this one.
    Delete(i64),
    /// Something another area does: the call, its name in the undo list, what to say when it worked.
    Run(area::Call, String, String),
    /// Look for devices on the network.
    Scan,
    /// The driver of this file has a newer version: update it.
    Update(String),
}

fn buttons(ui: &mut Ui, yes: &str, tone: Tone, off: Option<&str>) -> (bool, bool) {
    let y = controls::button_with(ui, Icon::None, yes, tone, off.is_none(), off.unwrap_or("")).clicked();
    (y, controls::button_with(ui, Icon::None, "Cancel", Tone::Normal, true, "").clicked())
}
/// Whether the dialog was not there in the frame before.
fn fresh(ctx: &Context) -> bool {
    let now = ctx.cumulative_frame_nr();
    let last = ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or(Id::unique("system.dialog.seen"), 0u64), now));
    last + 1 < now
}
/// The field to type in first: it has the cursor when the dialog opens.
fn first(r: Response, fresh: bool) { if fresh { r.request_focus() } }
/// A list of things to tick, with a search and "all".
fn ticks(ui: &mut Ui, id: &str, all: &[(i64, String, String)], on: &mut BTreeSet<i64>, find: &mut String) {
    controls::search(ui, find, "Search", 0.0);
    let low = find.to_lowercase();
    let hits: Vec<&(i64, String, String)> = all.iter().filter(|(_, a, b)| low.split_whitespace().all(|w| format!("{a} {b}").to_lowercase().contains(w))).collect();
    ui.horizontal(|ui| {
        if controls::link(ui, "Select all").clicked() { on.extend(hits.iter().map(|h| h.0)) }
        if controls::link(ui, "Select none").clicked() { on.clear() }
        controls::hint(ui, &format!("{} of {} selected", on.len(), all.len()));
    });
    egui::ScrollArea::vertical().id_salt(id).max_height(240.0).auto_shrink([false, true]).show(ui, |ui| for (i, a, b) in hits {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| { let mut k = on.contains(i); if ui.checkbox(&mut k, a).changed() { if k { on.insert(*i); } else { on.remove(i); } } controls::hint(ui, b); });
    });
}
pub fn count(n: usize, one: &str, many: &str) -> String { if n == 1 { format!("1 {one}") } else { format!("{n} {many}") } }
/// What a removal takes with it, one line each.
pub fn lost(l: &Loss) -> Vec<String> {
    let mut out = vec![];
    // The title names what is deleted: here stands only what goes along. (The counts have the thing itself in them.)
    let rooms = if l.floors == 0 && l.names.len() == l.rooms { 0 } else { l.rooms };
    let devices = if l.floors + l.rooms == 0 && l.names.len() == l.devices { 0 } else { l.devices };
    for (n, a, b) in [(l.floors, "floor", "floors"), (rooms, "room", "rooms"), (devices, "device", "devices"), (l.connections - l.automatic.min(l.connections), "connection", "connections"), (l.automatic, "connection the controller made itself", "connections the controller made itself")] { if n > 0 { out.push(count(n, a, b)) } }
    if !l.scenes.is_empty() {
        let mut who: Vec<String> = l.scenes.iter().take(6).cloned().collect();
        if l.scenes.len() > 6 { who.push(format!("{} more", l.scenes.len() - 6)) }
        out.push(format!("its place in {}: {}", count(l.scenes.len(), "lighting scene", "lighting scenes"), who.join(", ")))
    }
    if l.scripts > 0 { out.push(format!("{} with {}", count(l.scripts, "script", "scripts"), count(l.steps, "step", "steps"))) }
    if l.lines_elsewhere > 0 {
        let mut who: Vec<String> = l.used_by.iter().take(4).map(|u| u.name.clone()).collect();
        if l.used_by.len() > 4 { who.push(format!("{} more", l.used_by.len() - 4)) }
        out.push(format!("{} in other scripts that use {}: {}", count(l.lines_elsewhere, "line", "lines"), if l.names.len() == 1 { "it" } else { "them" }, who.join(", ")))
    }
    out
}

impl Dialog {
    pub fn show(slot: &mut Option<Dialog>, ctx: &Context, cx: &mut Cx, rows: &[kit::Node]) -> Option<Answer> {
        let me = slot.as_mut()?;
        let (mut yes, mut no) = (false, false);
        let mut answer = None;
        // Enter means the main button, where nothing is lost by it and no list is open above. When it
        // is not ready yet the cursor stays in the field.
        let enter = !Popup::is_any_open(ctx) && ctx.input(|i| i.key_pressed(Key::Enter));
        let fresh = fresh(ctx) || enter;
        let name = |id: i64| rows.iter().find(|n| n.id == id).map(|n| n.label.clone()).unwrap_or_default();
        let named = |ids: &[i64]| if ids.len() == 1 { format!("\"{}\"", name(ids[0])) } else { format!("{} items", ids.len()) };
        let open = match me {
            Dialog::Remove { ids, keep } => {
                let l = cx.ops.read::<Loss>("system", "loss", json!({ "ids": ids }));
                let (value, error, busy) = (l.value.clone(), l.error.clone(), l.busy);
                let ready = value.is_some() && !busy || error.is_some();
                let title = if ids.len() == 1 { format!("Delete {}?", named(ids)) } else { format!("Delete {} items?", ids.len()) };
                let ok = dialog::show(ctx, &title, 460.0, |ui| {
                    if ids.len() > 1 { controls::hint(ui, &ids.iter().take(12).map(|i| name(*i)).chain((ids.len() > 12).then(|| format!("{} more", ids.len() - 12))).collect::<Vec<_>>().join(", ")); }
                    match (&value, &error) {
                        (Some(l), _) => {
                            let all = lost(l);
                            if all.is_empty() { ui.label("Nothing else goes with it. It has no devices, connections or scripts."); } else { ui.label("This goes with it:"); }
                            for t in all { ui.label(format!("-  {t}")); }
                        }
                        (None, Some(e)) => states::note(ui, Icon::Warning, &format!("What it is used by could not be read: {}", e.message)),
                        _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking up what goes with it..."); }); }
                    }
                    ui.add_space(6.0);
                    ui.label("Undo puts it back, with its settings, connections and programming.");
                    controls::hint(ui, "It is made again, so it gets a new number, and a password has to be entered again.");
                    ui.add_space(4.0);
                    ui.checkbox(keep, "Back up the project first");
                    controls::hint(ui, "A .c4p file on this computer. Undo works without it.");
                }, |ui| (yes, no) = buttons(ui, "Delete", Tone::Danger, (!ready).then_some("Still looking up what goes with it")));
                if yes { answer = Some(Answer::Remove(ids.clone(), *keep)) }
                ok
            }
            Dialog::Place { ids, copy, icon, to, name: new } => {
                let all = homes(rows, *icon);
                let one = ids.len() == 1;
                let off = to.is_none().then_some("Pick a place first").or((*copy && one && new.trim().is_empty()).then_some("Give it a name"));
                let ok = dialog::show(ctx, if *copy { "Copy To" } else { "Move To" }, 440.0, |ui| {
                    ui.label(format!("{} {} to:", if *copy { "Copy" } else { "Move" }, named(ids)));
                    pickers::pick(ui, "to", to, &all, "Pick a place", 0.0);
                    if *copy {
                        if one { ui.add_space(4.0); controls::row(ui, "New name", |ui| first(controls::named(controls::field(ui, new, "Name", 0.0), "New name"), fresh)); }
                        ui.add_space(4.0);
                        controls::hint(ui, "The driver and its settings are copied. Connections, addresses, passwords and programming are not.");
                    }
                }, |ui| (yes, no) = buttons(ui, if *copy { "Copy" } else { "Move" }, Tone::Primary, off));
                yes |= enter && off.is_none();
                if yes && let Some(to) = *to { answer = Some(Answer::Place { ids: ids.clone(), copy: *copy, to, name: (one && *copy).then(|| new.trim().to_string()) }) }
                ok
            }
            Dialog::Apply { id, keys, to, find } => {
                let item = cx.ops.read::<Item>("system", "item", json!({ "id": id })).value;
                let same = cx.ops.read::<Same>("system", "same_kind", json!({ "id": id }));
                let list: Vec<_> = item.iter().flat_map(|i| settings(i)).filter(|(p, _)| !matches!(p.kind, Kind::Read | Kind::Password(_))).collect();
                let leds = item.as_ref().is_some_and(|i| i.buttons.iter().any(|b| b.of == "keypad"));
                let off = keys.is_empty().then_some("Tick a setting first").or(to.is_empty().then_some("Tick an item first"));
                let ok = dialog::show(ctx, "Apply To", 640.0, |ui| ui.columns(2, |u| {
                    // A long name is cut and told when the pointer rests on it: it must not push the window wider.
                    for u in u.iter_mut() { u.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate) }
                    controls::heading(&mut u[0], "These settings");
                    u[0].horizontal(|ui| { if controls::link(ui, "All settings").clicked() { keys.extend(list.iter().map(|(p, _)| p.key.clone())) } if controls::link(ui, "None").clicked() { keys.clear() } });
                    egui::ScrollArea::vertical().id_salt("what").max_height(280.0).auto_shrink([false, true]).show(&mut u[0], |ui| for (p, _) in &list {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let v = match &p.kind { Kind::Choice(o) => o.iter().find(|(v, _)| *v == p.value).map_or(p.value.clone(), |(_, l)| l.clone()), Kind::Bool => if p.value.eq_ignore_ascii_case("true") { "On".into() } else { "Off".into() }, _ => format!("{} {}", p.value, p.unit) };
                        ui.horizontal(|ui| {
                            let wide = ui.painter().layout_no_wrap(v.clone(), kit::theme::small(), colors().muted).size().x.min(110.0);
                            let mut k = keys.contains(&p.key);
                            let tick = ui.scope(|ui| { ui.set_max_width(ui.available_width() - wide - 2.0 * ui.spacing().item_spacing.x); ui.checkbox(&mut k, &p.label).on_hover_text(&p.label).changed() }).inner;
                            if tick { if k { keys.insert(p.key.clone()); } else { keys.remove(&p.key); } }
                            controls::hint(ui, &v);
                        });
                    });
                    if leds { u[0].add_space(6.0); u[0].vertical(|ui| ui.add(egui::Label::new(egui::RichText::new("The LED colors of the buttons are not among these. To give many keypads the same: select the project, Lighting Defaults, Apply To...").font(kit::theme::small()).color(colors().muted)).wrap())); }
                    controls::heading(&mut u[1], "To these");
                    match &same.value {
                        Some(s) if s.items.is_empty() => { controls::hint(&mut u[1], "There is nothing else of this kind in the project."); }
                        Some(s) => { let all: Vec<_> = s.items.iter().map(|i| (i.id, i.name.clone(), format!("{}{}", i.room.clone().unwrap_or_default(), if i.same_driver { "" } else { ", other driver" }))).collect(); ticks(&mut u[1], "to", &all, to, find) }
                        None => states::busy(&mut u[1]),
                    }
                }), |ui| (yes, no) = buttons(ui, "Apply", Tone::Primary, off));
                if yes { answer = Some(Answer::Apply(to.iter().copied().collect(), list.iter().filter(|(p, _)| keys.contains(&p.key)).map(|(p, op)| json!({ "what": many_kind(op), "key": p.key, "value": sent(op, p, &p.value), "label": p.label })).collect())) }
                ok
            }
            Dialog::Info { id, room } => {
                let item = cx.ops.read::<Item>("system", "item", json!({ "id": id }));
                let rows: Vec<kit::Prop> = item.value.iter().flat_map(|i| { let mut all = info(i); if !room.is_empty() { all.insert(1, kit::Prop::read("Room", room.clone()).group("Item")) } all }).collect();
                let ok = dialog::show(ctx, if item.value.as_ref().is_some_and(|i| i.kind == "device") { "Driver Information" } else { "Info" }, 460.0, |ui| match &item.error {
                    Some(e) if rows.is_empty() => states::note(ui, Icon::Warning, &e.message),
                    _ if rows.is_empty() => states::busy(ui),
                    _ => { kit::Props::default().show(ui, "driver info", &rows); if let Some(f) = item.value.as_ref().and_then(|i| newer_driver(ui, cx, i)) { answer = Some(Answer::Update(f)); } }
                }, |ui| {
                    if controls::button(ui, Icon::None, "Close").clicked() { no = true }
                    if controls::button(ui, Icon::Copy, "Copy as text").clicked() { ui.ctx().copy_text(as_text(&rows)); cx.ok("Copied") }
                });
                no |= enter || answer.is_some();
                ok
            }
            Dialog::Menus { id, menus, rooms, find, eq, with_eq } => {
                let all: Vec<_> = rows.iter().filter(|n| n.icon == Icon::Room && n.id != *id).map(|n| (n.id, n.label.clone(), String::new())).collect();
                let have = cx.ops.read::<Menus>("system", "room_menus", json!({ "id": id })).value;
                let off = menus.is_empty().then_some("Tick a menu first").or(rooms.is_empty().then_some("Tick a room first"));
                let ok = dialog::show(ctx, "Apply To", 560.0, |ui| ui.columns(2, |u| {
                    controls::heading(&mut u[0], "These menus");
                    for m in have.iter().flat_map(|h| &h.menus) { let mut k = menus.contains(&m.menu); if u[0].checkbox(&mut k, &m.menu).changed() { if k { menus.insert(m.menu.clone()); } else { menus.remove(&m.menu); } } }
                    if eq.is_some() { u[0].add_space(8.0); controls::switch(&mut u[0], with_eq, "Also Show EQ in Navigator"); }
                    controls::heading(&mut u[1], "To these rooms");
                    ticks(&mut u[1], "rooms", &all, rooms, find);
                    u[1].vertical(|ui| controls::hint(ui, "Their own order and hidden devices in these menus are replaced."));
                }), |ui| (yes, no) = buttons(ui, "Apply", Tone::Danger, off));
                if yes { let mut args = json!({ "id": id, "menus": menus, "rooms": rooms }); if let Some(hidden) = eq.filter(|_| *with_eq) { args["eq_hidden"] = json!(hidden) } answer = Some(Answer::Do("copy_room_menus", args, format!("Applied to {}", count(rooms.len(), "room", "rooms")))) }
                ok
            }
            Dialog::Action { id, name, command, params, values, list } => {
                let bad = params.iter().find_map(|p| missing(p, values.get(&p.name).map(String::as_str).unwrap_or("")));
                let ok = dialog::show(ctx, name, 440.0, |ui| for (i, p) in params.iter().enumerate() {
                    let v = values.entry(p.name.clone()).or_insert_with(|| p.default.clone());
                    controls::row(ui, &p.name, |ui| ask(ui, cx, p, v, list, fresh && i == 0));
                }, |ui| (yes, no) = buttons(ui, "Run", Tone::Primary, bad.as_deref()));
                yes |= enter && bad.is_none();
                if yes { answer = Some(Answer::Do("run_action", json!({ "id": id, "command": command, "params": values }), format!("{name} sent"))) }
                ok
            }
            Dialog::Variable { id, name, kind, was, to, list } => {
                let off = (was == to).then_some("Nothing was changed");
                let ok = dialog::show(ctx, name, 460.0, |ui| {
                    list.pick(ui, cx, name, kind, to);
                    if !to.is_empty() && controls::link(ui, "None").clicked() { to.clear() }
                }, |ui| (yes, no) = buttons(ui, "Save", Tone::Primary, off));
                if yes { answer = Some(Answer::Do("set_property", json!({ "id": id, "name": name, "value": to }), format!("{name} saved"))) }
                ok
            }
            Dialog::Preset { id, name: new, level } => {
                let off = new.trim().is_empty().then_some("Give it a name first");
                let ok = dialog::show(ctx, "Add Preset", 380.0, |ui| {
                    controls::row(ui, "Name", |ui| first(controls::named(controls::field(ui, new, "Name of the preset", 0.0), "Name of the preset"), fresh));
                    controls::row(ui, "Level", |ui| controls::named(crate::pages::slider(ui, level, 160.0, true), "Level of the preset"));
                }, |ui| (yes, no) = buttons(ui, "Add", Tone::Primary, off));
                yes |= enter && off.is_none();
                if yes { answer = Some(Answer::Do("add_preset", json!({ "id": id, "name": new.trim(), "level": level }), format!("Added {}", new.trim()))) }
                ok
            }
            Dialog::Button { id, at, slots, free, name: new, text, own } => {
                let off = new.trim().is_empty().then_some("Give it a name first");
                // Whether its keys are engraved, the ones that are there say; without one it is not asked.
                let engraves = cx.ops.read::<Item>("system", "item", json!({ "id": id })).value.is_some_and(|i| i.buttons.iter().any(|b| b.of == "keypad" && b.engraving.is_some()));
                let ok = dialog::show(ctx, "Add a button", 380.0, |ui| {
                    controls::row(ui, "Name", |ui| first(controls::named(controls::field(ui, new, "Name of the button", 0.0), "Name of the button"), fresh));
                    let o: Vec<(i64, String)> = free.iter().map(|(p, _)| (*p, match p { 0 => "1 (top)".into(), 5 => "6 (bottom)".into(), p => format!("{}", p + 1) })).collect();
                    let o: Vec<(i64, &str)> = o.iter().map(|(p, t)| (*p, t.as_str())).collect();
                    controls::row(ui, "Position", |ui| controls::choice(ui, "Position", at, &o, 110.0));
                    let most = free.iter().find(|f| f.0 == *at).map_or(1, |f| f.1);
                    *slots = (*slots).clamp(1, most);
                    let o: Vec<(i64, &str)> = [(1, "1 Slot High"), (2, "2 Slots High"), (3, "3 Slots High")].into_iter().filter(|s| s.0 <= most).collect();
                    controls::row(ui, "Size", |ui| controls::choice(ui, "Size", slots, &o, 110.0));
                    if !engraves { return }
                    if !*own { text.0 = if crate::engraving::can_stand(new.trim(), "") { new.trim().to_string() } else { String::new() } }
                    controls::row(ui, "Engraving", |ui| {
                        let wide = if *slots > 1 { 128.0 } else { 0.0 };
                        *own |= controls::named(controls::field(ui, &mut text.0, "Upper line", wide), "Upper line of the engraving").changed();
                        if *slots > 1 { *own |= controls::named(controls::field(ui, &mut text.1, "Lower line", 0.0), "Lower line of the engraving").changed(); }
                    });
                    if let Some(why) = crate::engraving::wrong(&engraved(text, *slots), "", if *slots > 1 { "lines" } else { "line" }) { ui.horizontal(|ui| crate::engraving::mark(ui, &why)); }
                }, |ui| (yes, no) = buttons(ui, "Add", Tone::Primary, off));
                yes |= enter && off.is_none();
                if yes {
                    let mut a = json!({ "id": id, "button": at, "slots": slots, "name": new.trim() });
                    let text = engraved(text, *slots);
                    if engraves && !text.is_empty() { a["engraving"] = json!(text) }
                    answer = Some(Answer::Do("add_button", a, format!("Added {}", new.trim())))
                }
                ok
            }
            Dialog::Group { id, was, on, find } => {
                let l = cx.ops.read::<GroupLights>("system", "group_lights", json!({ "id": id }));
                let (value, error) = (l.value.clone(), l.error.clone());
                let off = value.is_none().then_some("The lights are still being read").or((was == on).then_some("Nothing was changed"));
                let ok = dialog::show(ctx, "Lights of this group", 460.0, |ui| match (&value, &error) {
                    (Some(v), _) => {
                        let mut all: Vec<_> = v.lights.iter().map(|l| (l.id, l.name.clone(), l.room.clone().unwrap_or_default())).collect();
                        // What is in it already is seen without scrolling.
                        all.sort_by_key(|l| !was.contains(&l.0));
                        ticks(ui, "lights", &all, on, find);
                        controls::hint(ui, "Only lights whose driver supports load groups are listed.");
                    }
                    (None, Some(e)) => states::note(ui, Icon::Warning, &format!("The lights could not be read: {}", e.message)),
                    _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the lights..."); }); }
                }, |ui| (yes, no) = buttons(ui, "Save", Tone::Primary, off));
                if yes { answer = Some(Answer::Do("set_group", json!({ "id": id, "lights": on }), "Lights of the group saved".into())) }
                ok
            }
            Dialog::Defaults { on, style, leds, backlight, find } => {
                let all = cx.ops.read::<Engraved>("system", "engraving", json!({}));
                let (value, error) = (all.value.clone(), all.error.clone());
                let off = value.is_none().then_some("The devices are still being read").or((!*style && !*leds && !*backlight).then_some("Tick what to give them")).or(on.is_empty().then_some("Tick a device first"));
                let ok = dialog::show(ctx, "Give devices the project's defaults", 640.0, |ui| match (&value, &error) {
                    (Some(v), _) => ui.columns(2, |u| {
                        controls::heading(&mut u[0], "These defaults");
                        let ui = &mut u[0];
                        ui.checkbox(style, "Button Finish, Engraving Size and Engraving Alignment");
                        for (own, of) in [(&v.defaults, ""), (&v.lux_defaults, "Lux: ")] { let words = v.words(own); if !words.is_empty() { controls::hint(ui, &format!("{of}{words}")); } }
                        let swatches = |ui: &mut Ui, what: &[(&str, &str)]| for (k, l) in what { if let Some(c) = v.colors.get(*k).and_then(|c| parse_hex(c)) { ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(28.0, 14.0), egui::Sense::hover());
                            ui.painter().rect(r, 3, c, egui::Stroke::new(1.0, colors().line), egui::StrokeKind::Inside);
                            controls::hint(ui, l);
                        }); } };
                        ui.checkbox(leds, "Status LED colors");
                        swatches(ui, &[("top_on", "Top/Scene - On Color"), ("top_off", "Top/Scene - Off Color"), ("bottom_on", "Bottom - On Color"), ("bottom_off", "Bottom - Off Color"), ("toggle_on", "Toggle - On Color"), ("toggle_off", "Toggle - Off Color")]);
                        ui.checkbox(backlight, "Backlight Color");
                        swatches(ui, &[("backlight", "Backlight")]);
                        controls::heading(&mut u[1], "To these devices");
                        let all: Vec<_> = v.devices.iter().map(|d| (d.id, d.name.clone(), d.room.clone().unwrap_or_default())).collect();
                        ticks(&mut u[1], "defaults", &all, on, find);
                        u[1].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| controls::hint(ui, "What was chosen for single devices and buttons is replaced."));
                    }),
                    (None, Some(e)) => states::note(ui, Icon::Warning, &format!("The devices could not be read: {}", e.message)),
                    _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the devices..."); }); }
                }, |ui| (yes, no) = buttons(ui, "Apply", Tone::Primary, off));
                if yes {
                    let what: Vec<&str> = [(*style, "style"), (*leds, "leds"), (*backlight, "backlight")].into_iter().filter(|w| w.0).map(|w| w.1).collect();
                    answer = Some(Answer::Many("apply_defaults", json!({ "ids": on, "what": what }), "Project defaults".into()))
                }
                ok
            }
            Dialog::Replace(r) => {
                let off = r.off(cx);
                let ok = dialog::show(ctx, "Replace Device", 620.0, |ui| r.ui(ui, cx), |ui| (yes, no) = buttons(ui, "Replace", Tone::Primary, off));
                // The scan goes on behind this window; anything else ends it.
                if let Some(a) = r.next.take() { no |= !matches!(a, Answer::Scan); answer = Some(a) }
                if yes { let (args, name) = r.args(); answer = Some(Answer::Replace(args, name)) }
                ok
            }
            Dialog::Replaced(d) => {
                let (mut next, mut said) = (None, None);
                let (was, new) = (d.old, d.new);
                let ok = dialog::show(ctx, "Replaced", 600.0, |ui| said = d.ui(ui, cx), |ui| {
                    yes = controls::button_with(ui, Icon::None, "Close", Tone::Primary, true, "").clicked();
                    if let Some(old) = was && controls::button(ui, Icon::None, "Delete the old one...").clicked() { next = Some(Answer::Delete(old)) }
                    if controls::button(ui, Icon::None, "Identify...").on_hover_text("Shows the new device in Connections, where it gets its address").clicked() { next = Some(Answer::Identify(new)) }
                });
                // An address was given, or a scan was started: the window stays, there is more in it.
                if next.is_some() { answer = next; yes = true } else { answer = said }
                ok
            }
            Dialog::More(title, all) => {
                let ok = dialog::show(ctx, title, 520.0, |ui| { egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| for l in all.iter() { ui.add(egui::Label::new(l.as_str()).wrap().selectable(true)); }); }, |ui| {
                    if controls::button(ui, Icon::None, "Close").clicked() { no = true }
                    if controls::button(ui, Icon::Copy, "Copy as text").clicked() { ui.ctx().copy_text(all.join("\n")); cx.ok("Copied") }
                });
                no |= enter;
                ok
            }
            Dialog::Fresh(f) => {
                let off = f.off();
                let (mut said, mut wish) = (None, None);
                let ok = dialog::show(ctx, "New Device", 460.0, |ui| said = f.ui(ui, cx, fresh && !enter), |ui| {
                    if controls::button_with(ui, Icon::None, "Done", Tone::Primary, off.is_none(), off.unwrap_or("")).clicked() { wish = Some(Wish::Save) }
                });
                wish = wish.or(said);
                if wish.is_none() && enter && off.is_none() { wish = Some(Wish::Save) }
                if matches!(wish, Some(Wish::Skip)) || !ok { no = true; wish = Some(Wish::Skip) }
                answer = wish.map(Answer::Fresh);
                ok
            }
            Dialog::Devices { id, name, all, was, on, find } => {
                let same = was.iter().copied().collect::<BTreeSet<_>>() == *on;
                let ok = dialog::show(ctx, name, 460.0, |ui| {
                    ticks(ui, "devices", all, on, find);
                    let gone = was.iter().filter(|w| on.contains(w) && !all.iter().any(|a| a.0 == **w)).count();
                    if gone > 0 { controls::hint(ui, "One or more of them are not in the project any more. Select none, then tick the right ones."); }
                }, |ui| (yes, no) = buttons(ui, "Save", Tone::Primary, same.then_some("Nothing was changed")));
                if yes {
                    // The order they had stays; new ones go behind them.
                    let mut ids: Vec<i64> = was.iter().copied().filter(|w| on.contains(w)).collect();
                    ids.extend(on.iter().copied().filter(|o| !was.contains(o)));
                    answer = Some(Answer::Do("set_property", json!({ "id": id, "name": name, "value": ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",") }), format!("{name} saved")))
                }
                ok
            }
        };
        if yes || no || !open {
            // Closed by a click beside it or by Esc: what was chosen is not thrown away.
            if let (Some(Dialog::Replace(r)), false, false) = (slot.take(), yes, no) { answer = Some(Answer::Kept(r)) }
        }
        answer
    }
}
/// Both lines of an engraving as one text. A key that is one position high has one line.
fn engraved(t: &(String, String), slots: i64) -> String { if slots > 1 { crate::engraving::whole(t.0.trim(), t.1.trim()) } else { t.0.trim().to_string() } }
/// Whether there is a newer version of the driver of this item, on this computer or online. Its file, when it is to be updated.
pub fn newer_driver(ui: &mut Ui, cx: &Cx, item: &Item) -> Option<String> {
    let file = item.info.as_ref()?.get("device_file").map(text).filter(|f| !f.is_empty())?;
    let v = cx.ops.read::<Value>("drivers", "in_project", json!({})).value?;
    let d = v["drivers"].as_array()?.iter().find(|d| d["file"].as_str().is_some_and(|f| f.eq_ignore_ascii_case(&file)))?.clone();
    let now = d["controller_version"].as_str().unwrap_or("").to_string();
    let parts = |v: &str| v.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<u64>().ok()).collect::<Vec<_>>();
    let newer = |v: &str| !now.is_empty() && !v.is_empty() && parts(v) > parts(&now);
    let id = egui::Id::unique(("newer driver", &file));
    let asked = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    let online = asked.then(|| cx.ops.read::<Value>("drivers", "check_online", json!({ "files": [file] })));
    let there = online.as_ref().and_then(|r| r.value.as_ref()).map(|v| v["files"][&file]["version"].as_str().unwrap_or("").to_string());
    let mut go = false;
    ui.horizontal_wrapped(|ui| {
        let best = [d["local_version"].as_str().unwrap_or("").to_string(), there.clone().unwrap_or_default()].into_iter().filter(|v| newer(v)).max_by_key(|v| parts(v));
        if let Some(v) = best {
            Icon::Download.show(ui);
            ui.label(format!("Version {v} is there. The project has {now}."));
            go = controls::button(ui, Icon::AreaDrivers, "Update Driver...").clicked();
        } else if let Some(r) = &online {
            if r.busy { states::busy(ui); controls::hint(ui, "Looking online..."); }
            else if let Some(e) = &r.error { controls::hint(ui, &e.message); }
            else { controls::hint(ui, if there.as_deref().is_some_and(str::is_empty) { "The online drivers do not have this file." } else { "This is the newest version." }); }
        } else if controls::link(ui, "Is there a newer version?").on_hover_text("Asks the online drivers").clicked() { ui.data_mut(|d| { d.insert_temp(id, true); }) }
    });
    go.then_some(file)
}
/// "Kitchen > Cans": a house has more than one light called Cans.
fn placed(f: &Value, room: &impl Fn(i64) -> String) -> String {
    let name = text(&f["name"]);
    match f["id"].as_i64().map(room) { Some(r) if !r.is_empty() && r != name => format!("{r} > {name}"), _ => name }
}
/// What came of giving `settings` settings to other items: one sentence, and a line for each that was left out.
pub fn applied(v: &Value, settings: usize, room: &impl Fn(i64) -> String) -> (String, Vec<String>) {
    let failed: Vec<&Value> = v["failed"].as_array().into_iter().flatten().collect();
    let (none, other): (Vec<&Value>, Vec<&Value>) = failed.into_iter().partition(|f| f["missing"] == true);
    // Two devices can have one name: they are told apart by their number.
    let mut lacks: Vec<(&Value, String, Vec<String>)> = vec![];
    for f in none { let s = text(&f["setting"]); match lacks.iter_mut().find(|l| l.0 == &f["id"]) { Some(l) => l.2.push(s), None => lacks.push((&f["id"], placed(f, room), vec![s])) } }
    // The same name twice in one room: then only the number tells which one it is.
    let twice: Vec<bool> = lacks.iter().map(|l| lacks.iter().filter(|m| m.1 == l.1).count() > 1).collect();
    for (l, two) in lacks.iter_mut().zip(twice) { if two { l.1 += &format!(" (ID {})", text(l.0)) } }
    let changed = v["changed"].as_u64().unwrap_or(0) as usize;
    let mut said = vec![match changed { 0 if other.is_empty() && lacks.is_empty() => "They all have these settings already".to_string(), 0 => "Nothing had to be changed".into(), n => format!("{} changed", count(n, "item", "items")) }];
    if v["changed"].is_null() { said[0] = "Nothing was changed".into() }
    match &lacks[..] {
        [] => {}
        [(_, name, all)] if all.len() >= settings => said.push(format!("{name} has none of these settings")),
        [(_, name, all)] => said.push(format!("{name} does not have {} of the {settings} settings, so {} left out", all.len(), if all.len() == 1 { "it was" } else { "they were" })),
        all if all.iter().all(|l| l.2.len() >= settings) => said.push(format!("{} have none of these settings", count(all.len(), "item", "items"))),
        all => said.push(format!("{} do not have all of these settings: what they do not have was left out", count(all.len(), "item", "items"))),
    }
    if !other.is_empty() { said.push(format!("{} refused", count(other.len(), "setting was", "settings were"))) }
    let mut lines: Vec<String> = lacks.iter().map(|(_, name, all)| format!("{name} does not have: {}", all.join(", "))).collect();
    lines.extend(other.iter().map(|f| format!("{}, {}: {}", placed(f, room), text(&f["setting"]), text(&f["why"]))));
    (if said.len() == 1 { said.remove(0) } else { format!("{}.", said.join(". ")) }, lines)
}
/// The values of what an action asks for, to begin with.
pub fn start(params: &[Param]) -> HashMap<String, String> {
    params.iter().map(|p| (p.name.clone(), if !p.default.is_empty() { p.default.clone() } else { match p.kind.as_str() {
        "COLOR_SELECTOR" => "255,255,255".into(),
        k if k.starts_with("RANGED") => p.min.map(|m| m.to_string()).unwrap_or_default(),
        _ => p.options.first().cloned().unwrap_or_default(),
    } })).collect()
}
/// Why an action cannot run with this value. A text may be empty.
fn missing(p: &Param, v: &str) -> Option<String> {
    if !p.kind.starts_with("RANGED") { return (v.is_empty() && p.kind != "STRING").then(|| format!("{} needs a value", p.name)) }
    let whole = p.kind == "RANGED_INTEGER";
    let ok = v.trim().parse::<f64>().is_ok_and(|n| p.min.is_none_or(|m| n >= m) && p.max.is_none_or(|m| n <= m) && (!whole || n.fract() == 0.0));
    (!ok).then(|| match (p.min, p.max) { (Some(a), Some(b)) => format!("{} is a {} from {a} to {b}", p.name, if whole { "whole number" } else { "number" }), _ => format!("{} needs a number", p.name) })
}
/// The right control for one value of an action.
fn ask(ui: &mut Ui, cx: &Cx, p: &Param, v: &mut String, list: &mut VariableList, focus: bool) {
    match p.kind.as_str() {
        "DEVICE_SELECTOR" if p.multiselect => {
            let at = ui.scope_id().with(("find", &p.name));
            let mut find: String = ui.data(|d| d.get_temp(at)).unwrap_or_default();
            let mut on: BTreeSet<i64> = v.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            let all: Vec<_> = p.choices.iter().filter_map(|c| Some((c.value.parse().ok()?, c.label.clone(), String::new()))).collect();
            ui.vertical(|ui| ticks(ui, &p.name, &all, &mut on, &mut find));
            *v = on.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
            ui.data_mut(|d| d.insert_temp(at, find));
        }
        "DEVICE_SELECTOR" => { let mut to = v.trim().parse().ok(); if pick(ui, &p.name, &mut to, &lines(&p.choices, false), "Pick one", 0.0) { *v = to.map(|t: i64| t.to_string()).unwrap_or_default() } }
        k if k.starts_with("VARIABLE_SELECTOR") => list.pick(ui, cx, &p.name, &p.variable_type, v),
        "COLOR_SELECTOR" => { let mut c = parse_hex(&hex(v)).unwrap_or_default(); if pickers::color(ui, &p.name, &mut c) { *v = rgb(&to_hex(c)) } }
        _ if !p.options.is_empty() => { let o: Vec<(String, &str)> = p.options.iter().map(|o| (o.clone(), o.as_str())).collect(); controls::choice(ui, &p.name, v, &o, 0.0); }
        _ => first(controls::named(controls::field(ui, v, &match (p.min, p.max) { (Some(a), Some(b)) => format!("{a} to {b}"), _ => String::new() }, 0.0), &p.name), focus),
    }
}
/// Every variable of the house, for picking one: read when a question needs it, made into lines once.
#[derive(Default)]
pub struct VariableList { from: Option<Arc<Variables>>, kind: String, lines: Vec<pickers::Item>, keys: Vec<String> }
impl VariableList {
    fn pick(&mut self, ui: &mut Ui, cx: &Cx, name: &str, kind: &str, to: &mut String) {
        let l = cx.ops.read::<Variables>("tools", "variables", json!({}));
        let Some(all) = l.value.clone() else {
            match &l.error { Some(e) => states::note(ui, Icon::Warning, &format!("The variables could not be read: {}", e.message)), None => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the variables of the house..."); }); } }
            return
        };
        if self.kind != kind || !self.from.as_ref().is_some_and(|f| Arc::ptr_eq(f, &all)) {
            // The words a driver uses for a kind of variable, and the numbers the controller has for them.
            let only = [("string", 1), ("number", 2), ("float", 3), ("boolean", 4), ("level", 5), ("media", 10), ("device", 14), ("color", 15)].iter().find(|k| k.0 == kind).map(|k| k.1);
            let mut list: Vec<&Variable> = all.variables.iter().filter(|v| only.is_none_or(|k| v.kind == k)).collect();
            list.sort_by_cached_key(|v| (v.room.as_deref().unwrap_or("").to_lowercase(), v.device.to_lowercase(), v.name.to_lowercase()));
            self.lines = list.iter().enumerate().map(|(i, v)| pickers::Item::new(i as i64, &v.name, [Some(v.device.as_str()), v.room.as_deref()].into_iter().flatten().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "), Icon::None)).collect();
            self.keys = list.iter().map(|v| format!("{},{}", v.device_id, v.variable_id)).collect();
            (self.kind, self.from) = (kind.to_string(), Some(all));
        }
        let mut at = self.keys.iter().position(|k| k == to).map(|i| i as i64);
        if pick(ui, name, &mut at, &self.lines, "Pick a variable", 0.0) && let Some(k) = at.and_then(|i| self.keys.get(i as usize)) { *to = k.clone() }
    }
}
/// "3 changed, 1 could not be: name (why)".
pub fn many_said(v: &Value, label: &str, room: &impl Fn(i64) -> String) -> (String, Option<String>) {
    let failed: Vec<String> = v["failed"].as_array().into_iter().flatten().map(|f| format!("{}: {}", placed(f, room), text(&f["why"]))).collect();
    let done = v["done"].as_array().map_or(&[][..], |d| d);
    // One device can stand there with several of its settings.
    let devices: BTreeSet<i64> = done.iter().filter(|d| d["unchanged"] != true).filter_map(|d| d["id"].as_i64()).collect();
    let texts = label == crate::engraving::TEXTS;
    let said = if done.is_empty() { if failed.is_empty() { "all of them have it already" } else { "nothing was changed" }.into() } else if texts { count(done.len(), "text saved", "texts saved") } else if devices.is_empty() { "all of them have it already".into() } else { count(devices.len(), "item changed", "items changed") };
    (said, (!failed.is_empty()).then(|| failed.join("\n")))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_lights_of_one_name_are_told_apart() {
        let f = |id: i64, s: &str| json!({ "id": id, "name": "Cans", "setting": s, "missing": true });
        let rooms = |id: i64| if id == 1 { "Entry" } else { "Kitchen" }.to_string();
        let (said, left) = applied(&json!({ "changed": 2, "failed": [f(1, "Max On"), f(2, "Max On"), f(2, "LED")] }), 5, &rooms);
        assert!(said.starts_with("2 items changed. 2 items do not have all"), "{said}");
        assert_eq!(left, ["Entry > Cans does not have: Max On", "Kitchen > Cans does not have: Max On, LED"]);
        let (_, left) = applied(&json!({ "changed": 2, "failed": [f(2, "Max On"), f(3, "Max On")] }), 5, &rooms);
        assert_eq!(left, ["Kitchen > Cans (ID 2) does not have: Max On", "Kitchen > Cans (ID 3) does not have: Max On"]);
    }
}
