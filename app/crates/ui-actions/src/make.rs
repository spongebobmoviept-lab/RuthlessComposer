//! Add Variable, Add Timer, Add Macro and what a script can send or play: made where they are needed, without leaving the page.
use area::{Call, Cx, Value, json};
use egui::{Context, Key, Ui};
use kit::{Icon, Item, controls, dialog, pickers};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What { Variable, Timer, Macro { add_agent: bool }, Push, Email, Announcement }
pub struct Make { pub what: What, name: String, kind: i64, value: String, on: bool, time: [u32; 3], repeat: bool, to: String, text: String, sound: Option<i64>, rooms: Vec<i64>, screens: Vec<i64>, /** "turn off the cans after 5 minutes": the line that the timer does when it expires, and its action. */ pub then: Option<(String, Value)>, fresh: bool }
/// Composer's words for the types of a variable.
pub const TYPES: [(i64, &str); 4] = [(4, "Boolean"), (2, "Number"), (3, "Float"), (1, "String")];

/// What the project knows already, so that nobody types it.
#[derive(Default)]
pub struct Known { /** An address, and who it is. */ addresses: Vec<(String, String)>, sounds: Vec<Item>, rooms: Vec<Item>, screens: Vec<Item>, /** It is still being read. */ busy: bool }
impl Known {
    /// Only what the open window needs is read.
    pub fn read(make: Option<&Make>, cx: &Cx) -> Known {
        let mut k = Known::default();
        let mut get = |area: &str, op: &str, a: Value| { if !cx.ops.has(area) { return Value::Null } let r = cx.ops.read::<Value>(area, op, a); k.busy |= r.value.is_none() && r.error.is_none(); r.value.map_or(Value::Null, |v| (*v).clone()) };
        let t = |v: &Value, key: &str| v[key].as_str().unwrap_or("").to_string();
        match make.map(|m| m.what) {
            Some(What::Email) => {
                (k.addresses, k.busy) = ui_script::shared::addresses(cx.ops, make.map_or("", |m| &m.to));
                return k;
            }
            Some(What::Announcement) => {
                let (files, all) = (get("agents", "announcement_files", json!({})), get("agents", "announcements", json!({})));
                let list = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
                k.sounds = list(&files, "files").iter().filter(|f| f["kind"] == "sound").enumerate().map(|(i, f)| Item::new(i as i64, t(f, "name"), "", Icon::Play)).collect();
                k.rooms = list(&all, "rooms").iter().map(|r| { let i = Item::new(r["id"].as_i64().unwrap_or(0), t(r, "name"), "", Icon::Room); if r["sound"] == false { i.locked("This room has nothing that plays sound from the controller") } else { i } }).collect();
                k.screens = list(&all, "screens").iter().map(|s| Item::new(s["id"].as_i64().unwrap_or(0), t(s, "name"), t(s, "room"), if s["tv"] == true { Icon::Tv } else { Icon::Touchscreen })).collect();
            }
            _ => {}
        }
        k
    }
}
/// The way back of something that was made in this window, and the way there again.
pub fn undoable(cx: &mut Cx, what: What, name: &str, args: Value, answer: &Value) {
    let (one, back, again) = match what {
        What::Variable => ("variable", ("variable_remove", json!({ "variable_id": answer["variable_id"] })), "variable_add"),
        What::Timer => ("timer", ("timer_delete", json!({ "id": answer["id"] })), "timer_add"),
        What::Push => ("push notification", ("message_remove", json!({ "kind": "push", "id": answer["id"] })), "message_save"),
        What::Email => ("email", ("message_remove", json!({ "kind": "email", "id": answer["id"] })), "message_save"),
        What::Announcement => ("announcement", ("announcement_remove", json!({ "id": answer["id"] })), "announcement_save"),
        What::Macro { .. } => return crate::remember(cx, format!("add macro {name}"), answer),
    };
    cx.did(area::said("add", &format!("{one} {name}"), "", ""), Call::new("agents", back.0, back.1), Call::new("agents", again, args));
}
/// Several of a list, one after the other. The picked ones can be taken out again.
fn several(ui: &mut Ui, name: &str, now: &mut Vec<i64>, all: &[Item], hint: &str) {
    ui.vertical(|ui| {
        now.retain(|id| {
            let label = all.iter().find(|x| x.id == *id).map_or_else(|| format!("{name} {id}"), |x| if x.detail.is_empty() { x.label.clone() } else { format!("{} > {}", x.detail, x.label) });
            ui.horizontal(|ui| { let out = controls::icon_button(ui, Icon::Close, &format!("Take out {label}")).clicked(); ui.label(label); !out }).inner
        });
        let left: Vec<Item> = all.iter().filter(|x| !now.contains(&x.id)).cloned().collect();
        let mut add = None;
        if pickers::pick(ui, name, &mut add, &left, hint, 0.0) && let Some(i) = add { now.push(i) }
    });
}

impl Make {
    /// An announcement that begins in a room: that of the event it is made for.
    pub fn announcement(room: Option<i64>) -> Make { Make { rooms: room.into_iter().collect(), ..Make::new(What::Announcement) } }
    pub fn new(what: What) -> Make { Make { what, name: String::new(), kind: 4, value: String::new(), on: false, time: [0, 10, 0], repeat: false, to: String::new(), text: String::new(), sound: None, rooms: vec![], screens: vec![], then: None, fresh: true } }
    /// What is known already from a typed line: how long, a name, and what it does then.
    pub fn timer(v: &Value) -> Make {
        let s = v["ms"].as_u64().unwrap_or(600_000).div_ceil(1000).min(359_999) as u32;
        Make { name: v["name"].as_str().unwrap_or("").into(), time: [s / 3600, s / 60 % 60, s % 60], then: v["action"].is_object().then(|| (v["text"].as_str().unwrap_or("").to_string(), v["action"].clone())), ..Make::new(What::Timer) }
    }
    /// The project has no Macros agent: the name that was typed stays.
    pub fn with_agent(name: String) -> Make { Make { name, ..Make::new(What::Macro { add_agent: true }) } }
    fn ms(&self) -> u64 { let [h, m, s] = self.time.map(u64::from); ((h * 60 + m) * 60 + s) * 1000 }
    /// Why it cannot be added yet.
    fn off(&self) -> Option<&'static str> {
        if self.name.trim().is_empty() { return Some("Type a name first") }
        let v = self.value.trim();
        match (self.what, self.kind) {
            (What::Timer, _) if self.ms() == 0 => Some("The interval is empty"),
            (What::Email, _) if !self.to.split(',').all(|a| a.trim().split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.'))) => Some("Give it an address"),
            (What::Variable, 2) if !v.is_empty() && v.parse::<i64>().is_err() => Some("The value is a whole number"),
            (What::Variable, 3) if !v.is_empty() && !v.parse::<f64>().is_ok_and(f64::is_finite) => Some("The value is a number"),
            _ => None,
        }
    }
    /// The area, the op and what it is given.
    fn call(&self, known: &Known) -> (&'static str, &'static str, Value) {
        let name = self.name.trim();
        match self.what {
            What::Variable => {
                let v = self.value.trim();
                let v = match self.kind { 4 => if self.on { "1" } else { "0" }, 1 => &self.value, _ if v.is_empty() => "0", _ => v };
                ("agents", "variable_add", json!({ "name": name, "type": self.kind, "value": v }))
            }
            What::Timer => ("agents", "timer_add", json!({ "name": name, "interval_ms": self.ms(), "repeating": self.repeat })),
            What::Push => ("agents", "message_save", json!({ "kind": "push", "name": name, "text": self.text.trim() })),
            What::Email => ("agents", "message_save", json!({ "kind": "email", "name": name, "to": self.to.trim(), "text": self.text.trim() })),
            What::Announcement => ("agents", "announcement_save", {
                let mut a = json!({ "name": name, "text": self.text.trim() });
                if let Some(s) = self.sound.and_then(|i| known.sounds.iter().find(|x| x.id == i)) { a["sound"] = json!(s.label) }
                if !self.rooms.is_empty() { a["rooms"] = self.rooms.iter().map(|r| json!({ "id": r })).collect() }
                if !self.screens.is_empty() { a["screens"] = json!(self.screens) }
                a
            }),
            What::Macro { add_agent } => ("find", "macro_add", json!({ "name": name, "add_agent": add_agent })),
        }
    }
    /// What an announcement lacks to do anything at all.
    fn silent(&self) -> Option<&'static str> {
        let text = !self.text.trim().is_empty();
        match (self.sound.is_some(), text) {
            (false, false) => Some("Without a sound and without a text it does nothing yet."),
            (true, _) if self.rooms.is_empty() => Some("Pick a room, or its sound plays nowhere."),
            (_, true) if self.screens.is_empty() => Some("Pick a screen, or its text shows nowhere."),
            _ => None,
        }
    }
    fn body(&mut self, ui: &mut Ui, known: &Known) {
        if self.what == (What::Macro { add_agent: true }) { ui.label("The project has no Macros agent yet. It will be added too."); ui.add_space(4.0); }
        controls::row(ui, "Name", |ui| { let r = controls::named(controls::field(ui, &mut self.name, "", 0.0), "Name"); if self.fresh { r.request_focus() } });
        match self.what {
            What::Variable => {
                controls::row(ui, "Type", |ui| controls::segments(ui, &mut self.kind, &TYPES));
                controls::row(ui, "Value", |ui| if self.kind == 4 { controls::segments(ui, &mut self.on, &[(true, "True"), (false, "False")]); } else { controls::named(controls::field(ui, &mut self.value, if self.kind == 1 { "" } else { "0" }, 0.0), "Value"); });
            }
            What::Timer => { controls::row(ui, "Interval", |ui| {
                for (i, (name, max, unit)) in [("Hours", 99, "h"), ("Minutes", 59, "m"), ("Seconds", 59, "s")].into_iter().enumerate() { ui.spacing_mut().interact_size.x = 64.0; controls::named(ui.add(egui::DragValue::new(&mut self.time[i]).range(0..=max).suffix(format!(" {unit}"))), name); }
            });
                // A timer that repeats would do it again and again.
                if self.then.is_none() { controls::row(ui, "Repeating", |ui| controls::segments(ui, &mut self.repeat, &[(false, "No"), (true, "Yes")])); }
                if let Some((t, _)) = &self.then {
                    ui.add_space(4.0);
                    controls::hint(ui, "This script restarts it. When it expires:");
                    ui.add(egui::Label::new(t).wrap());
                }
            }
            What::Push | What::Email | What::Announcement => {
                if self.what == What::Email { controls::row(ui, "To", |ui| controls::named(controls::field(ui, &mut self.to, "name@example.com", 0.0), "To"));
                    if !known.addresses.is_empty() { controls::row(ui, " ", |ui| ui_script::shared::known_address(ui, &known.addresses, &mut self.to)); }
                }
                let (label, hint) = if self.what == What::Announcement { ("Text on screens", "Can stay empty when it only plays a sound") } else { ("Message", "") };
                controls::row(ui, label, |ui| controls::named(controls::field(ui, &mut self.text, hint, 0.0), label));
                if self.what == What::Announcement {
                    let none = if known.busy { "Reading..." } else { "No sound is on the controller yet" };
                    controls::row(ui, "Sound", |ui| pickers::pick(ui, "Sound", &mut self.sound, &known.sounds, if known.sounds.is_empty() { none } else { "Pick a sound" }, 0.0));
                    controls::row(ui, "Rooms", |ui| several(ui, "Rooms", &mut self.rooms, &known.rooms, "Add a room"));
                    if !self.text.trim().is_empty() { controls::row(ui, "Screens", |ui| several(ui, "Screens", &mut self.screens, &known.screens, "Add a screen")); }
                    controls::hint(ui, self.silent().unwrap_or("A picture, the volume and the order are set in Agents."));
                }
            }
            What::Macro { .. } => {}
        }
    }
    /// Some once, when Add was pressed.
    pub fn show(slot: &mut Option<Make>, ctx: &Context, known: &Known) -> Option<(What, String, (&'static str, &'static str, Value), Option<(String, Value)>)> {
        let me = slot.as_mut()?;
        let (mut yes, mut no) = (false, false);
        let off = me.off();
        ui_script::shared::enter_presses_the_ring(ctx);
        let title = match me.what { What::Variable => "Add Variable", What::Timer => "Add Timer", What::Macro { .. } => "Add Macro", What::Push => "Add Push Notification", What::Email => "Add Email", What::Announcement => "Add Announcement" };
        // Enter in any field adds; in a list that is open it picks.
        let enter = !me.fresh && off.is_none() && !egui::Popup::is_any_open(ctx) && ctx.input(|i| i.key_pressed(Key::Enter));
        let open = dialog::show(ctx, title, 420.0, |ui| me.body(ui, known), |ui| {
            yes = controls::button_with(ui, Icon::None, "Add", controls::Tone::Primary, off.is_none(), off.unwrap_or("")).clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        me.fresh = false;
        if (yes || enter) && me.off().is_none() { let m = slot.take()?; let c = m.call(known); return Some((m.what, m.name.trim().to_string(), c, m.then)) }
        if no || !open { *slot = None }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_sent() {
        let mut m = Make { name: " Loop Count ".into(), kind: 2, ..Make::new(What::Variable) };
        assert_eq!(m.call(&Known::default()).2, json!({ "name": "Loop Count", "type": 2, "value": "0" }));
        m.value = "x".into();
        assert!(m.off().is_some());
        let t = Make { name: "Fan Off".into(), time: [0, 2, 0], ..Make::new(What::Timer) };
        assert_eq!(t.call(&Known::default()).2, json!({ "name": "Fan Off", "interval_ms": 120_000, "repeating": false }));
        let from = Make::timer(&json!({ "ms": 3_905_000, "name": "Hall Cans Off", "text": "Turn off the Hall->Cans", "action": { "device": 4, "key": "cmd:OFF" } }));
        assert_eq!((from.call(&Known::default()).2, from.then.as_ref().map(|t| t.0.as_str())), (json!({ "name": "Hall Cans Off", "interval_ms": 3_905_000, "repeating": false }), Some("Turn off the Hall->Cans")));
        let mail = Make { name: "Late".into(), to: "a@example.com, b".into(), ..Make::new(What::Email) };
        assert_eq!(mail.off(), Some("Give it an address"));
        assert!(Make { to: "a@example.com, b@example.com".into(), ..mail }.off().is_none());
        assert!(Make { time: [0, 0, 0], ..t }.off().is_some());
    }
}
