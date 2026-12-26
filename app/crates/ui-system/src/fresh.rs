//! What a new device still needs: its name, its address, the names of its buttons. One window right after it was added,
//! the same for every device: type the name, press Enter.
use crate::data::*;
use crate::detail::text;
use area::{Call, Cx, Value, json};
use egui::Ui;
use kit::{Icon, controls, states};
use ui_connections::known::{self, Do, Loose, Watch};

#[derive(Default)]
pub struct Fresh {
    pub id: i64,
    was: String,
    name: String,
    /// The connection that takes its address, when it has one and no address yet.
    net: Option<(i64, i64)>,
    /// The setting of its driver that takes its address: a device an app talks to has no address in Connections.
    own: Option<String>,
    /// It is reached over the network, and neither of the two is there: how it gets its address is up to its driver.
    asks: bool,
    /// A Zigbee or Z-Wave device that has not joined yet: it gets its address by a press on its own button.
    joins: bool,
    had: String,
    address: String,
    /// The buttons that can be named, from top to bottom: number, the name it has, the one that was typed.
    keys: Vec<(i64, String, String)>,
    can_add: bool,
    /// Buttons were just put on it: the cursor goes to the name of the first one.
    jump: bool,
    pub waiting: usize,
    pub failed: Vec<String>,
    /// Afterwards the device is to take its address by itself.
    pub identify: bool,
    /// It came out of the driver search: the cursor goes back there.
    pub back: bool,
    /// What was found on the network, the one of them that was taken, and what is known about this device to find it there.
    watch: Watch,
    took: Option<Loose>,
    is: (String, String, String),
}
/// Which part of it a call saves.
#[derive(Clone, Debug, PartialEq)]
pub enum Part { Name(String), Address(String), Key(i64, String), Buttons }
pub enum Wish { Save, Skip, Identify, Six, One, /** Look on the network for it. */ Scan }

fn takes_address(setting: &str) -> bool { let s = setting.trim().to_lowercase(); matches!(s.as_str(), "ip" | "address" | "host" | "hostname" | "host name") || s.contains("ip address") && !s.contains("controller") }
fn nameable(item: &Item) -> Vec<(i64, String)> {
    let mut all: Vec<_> = item.buttons.iter().filter(|b| b.of == "keypad" && b.slots > 0 && b.can.iter().any(|c| c == "NAME")).map(|b| (b.button, b.name.clone())).collect();
    all.sort();
    all
}

impl Fresh {
    /// The same window for every device: its name is always asked for, the rest where the device needs it.
    pub fn new(name: &str, item: &Item, net: Option<&Network>, back: bool) -> Fresh {
        let joins = net.is_some_and(|n| n.rows.iter().any(|r| r.network != "ip" && !r.identified));
        let net = net.and_then(|n| n.rows.iter().find(|r| r.network == "ip" && !r.identified)).map(|r| (r.device_id, r.binding_id));
        let own = if net.is_some() { None } else { item.properties.iter().find(|p| !p.readonly && !p.hidden && text(&p.value).trim().is_empty() && takes_address(&p.name)).map(|p| p.name.clone()) };
        let asks = !joins && net.is_none() && own.is_none() && item.info.iter().any(|i| ["name", "model"].iter().any(|k| i.get(*k).and_then(Value::as_str).is_some_and(|t| t.contains("[IP]"))));
        let mut f = Fresh { id: item.id, asks, joins, was: name.into(), name: name.into(), net, own, back, ..Default::default() };
        let info = |k: &str| item.info.iter().find_map(|i| i.get(k)).map(text).unwrap_or_default();
        f.is = (info("manufacturer"), info("model"), info("device_file"));
        f.read(item);
        f
    }
    /// It was added from what was found on the network: that is where it stands.
    pub fn found(mut self, at: Option<Loose>) -> Fresh { if let Some(l) = at.filter(|l| !l.ip.is_empty()) { self.address = l.ip.clone(); self.took = Some(l) } self }
    /// The buttons as they are now. What was typed stays.
    fn read(&mut self, item: &Item) {
        let now = nameable(item);
        self.keys.retain(|k| now.iter().any(|n| n.0 == k.0));
        for (b, name) in now {
            match self.keys.iter_mut().find(|k| k.0 == b) { Some(k) => { if k.2 == k.1 { k.2 = name.clone() } k.1 = name } None => self.keys.push((b, name.clone(), name)) }
        }
        self.keys.sort_by_key(|k| k.0);
        self.can_add = item.can_add_buttons && item.buttons.is_empty();
    }
    /// What was typed and is not saved yet, each with its line for Undo.
    pub fn calls(&self) -> Vec<(Part, Call, String)> {
        let (mut out, name) = (vec![], self.name.trim());
        if !name.is_empty() && name != self.was { out.push((Part::Name(name.into()), Call::new("system", "rename", json!({ "id": self.id, "name": name })), format!("rename {}", self.was))) }
        let address = self.address.trim();
        if let Some((d, b)) = self.net && !address.is_empty() && address != self.had {
            // One that says its unique id is found by that, wherever it goes.
            let args = match self.took.as_ref().filter(|l| l.ip == address && !l.uuid.is_empty()) { Some(l) => json!({ "device": d, "binding": b, "address": l.uuid, "type": 1, "search_type": l.kind }), None => json!({ "device": d, "binding": b, "address": address }) };
            out.push((Part::Address(address.into()), Call::new("connections", "network_set", args), format!("address of {name}")))
        }
        if let Some(p) = &self.own && !address.is_empty() && address != self.had { out.push((Part::Address(address.into()), Call::new("system", "set_property", json!({ "id": self.id, "name": p, "value": address })), format!("address of {name}"))) }
        for (b, was, now) in &self.keys {
            let now = now.trim();
            if !now.is_empty() && now != was { out.push((Part::Key(*b, now.into()), Call::new("system", "set_button", json!({ "id": self.id, "of": "keypad", "button": b, "field": "name", "value": now })), format!("name of button {}", b + 1))) }
        }
        out
    }
    /// One of them is through. True when nothing is left to wait for and everything was saved.
    pub fn done(&mut self, part: Part, went: Result<(), String>) -> bool {
        self.waiting = self.waiting.saturating_sub(1);
        match (part, went) {
            (Part::Buttons, Ok(())) => { self.jump = true; return false }
            (Part::Name(n), Ok(())) => self.was = n,
            (Part::Address(a), Ok(())) => self.had = a,
            (Part::Key(b, n), Ok(())) => if let Some(k) = self.keys.iter_mut().find(|k| k.0 == b) { k.1 = n },
            (p, Err(why)) => self.failed.push(format!("{}: {why}", match p { Part::Name(_) => "The name is not saved".to_string(), Part::Address(_) => "The address is not saved".into(), Part::Key(b, _) => format!("The name of button {} is not saved", b + 1), Part::Buttons => "The buttons were not added".into() })),
        }
        self.waiting == 0 && self.failed.is_empty()
    }
    /// What was done, once its window is through.
    pub fn said(&self) -> String { let n = self.name.trim(); if self.had.is_empty() { format!("Named {n}") } else { format!("Named {n}, at {}", self.had) } }
    pub fn off(&self) -> Option<&'static str> { if self.waiting > 0 { Some("Saving") } else if self.name.trim().is_empty() { Some("Give it a name first") } else { None } }
    /// Nothing to ask for but the name: no address, no buttons, no joining. Then the window adds nothing
    /// over renaming the row in place, so it is skipped.
    pub fn only_name(&self) -> bool { self.net.is_none() && self.own.is_none() && !self.joins && !self.asks && !self.can_add && self.keys.is_empty() }

    /// What was found on the network and could be this device.
    fn offer(&mut self, ui: &mut Ui, cx: &Cx) -> Option<Wish> {
        if let Some(l) = self.took.as_ref().filter(|l| l.ip == self.address.trim()) { controls::hint(ui, &l.about()); return None }
        let knows = self.watch.read(cx);
        let (pick, go) = known::offer(ui, &knows, &knows.candidates(&self.is.0, &self.is.1, &self.is.2), self.waiting == 0);
        if let Some(l) = pick { self.address = l.ip.clone(); self.took = Some(l) }
        (go == Some(Do::Scan)).then_some(Wish::Scan)
    }
    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx, first: bool) -> Option<Wish> {
        if let Some(item) = cx.ops.read::<Item>("system", "item", json!({ "id": self.id })).value { self.read(&item) }
        let mut wish = None;
        controls::row(ui, "Name", |ui| { let r = controls::named(controls::field(ui, &mut self.name, "Name", 0.0), "Name of the device"); if first { crate::add::mark_all(ui, &r, &self.name) } });
        if self.net.is_some() {
            controls::row(ui, "Address", |ui| {
                let wide = (ui.available_width() - 110.0).max(120.0);
                controls::named(controls::field(ui, &mut self.address, "IP address or host name", wide), "Address of the device");
                if controls::button(ui, Icon::None, "Identify...").on_hover_text("Saves this and opens Connections, where the device takes its address by itself").clicked() { wish = Some(Wish::Identify) }
            });
            controls::hint(ui, "It may stay empty. The address can be given later in Connections, Network.");
            wish = self.offer(ui, cx).or(wish);
        }
        if let Some(p) = &self.own {
            controls::row(ui, "Address", |ui| controls::named(controls::field(ui, &mut self.address, "IP address or host name", 0.0), "Address of the device"));
            controls::hint(ui, &format!("It may stay empty. It is the setting \"{p}\" on its page."));
            wish = self.offer(ui, cx).or(wish);
        }
        if self.joins && self.net.is_none() {
            controls::row(ui, "Address", |ui| {
                controls::hint(ui, "Not identified yet");
                if controls::button(ui, Icon::None, "Identify...").on_hover_text("Saves this and opens Connections, which waits for a press on the button of the device").clicked() { wish = Some(Wish::Identify) }
            });
        }
        if self.asks { controls::hint(ui, "This device has no address in Connections. Its driver finds the device or asks for it: look at its Properties when this window is closed."); }
        if self.can_add {
            ui.add_space(6.0);
            ui.label("This keypad has no buttons yet.");
            ui.horizontal(|ui| {
                if controls::button_with(ui, Icon::Add, "Six buttons", controls::Tone::Normal, self.waiting == 0, "Saving").clicked() { wish = Some(Wish::Six) }
                if controls::button_with(ui, Icon::Add, "Add button", controls::Tone::Normal, self.waiting == 0, "Saving").clicked() { wish = Some(Wish::One) }
            });
        }
        if !self.keys.is_empty() {
            ui.add_space(6.0);
            controls::heading(ui, "Buttons, from top to bottom");
            let jump = &mut self.jump;
            egui::ScrollArea::vertical().id_salt("new keys").max_height(230.0).auto_shrink([false, true]).show(ui, |ui| for (b, _, now) in &mut self.keys {
                let label = format!("Button {}", *b + 1);
                controls::row(ui, &label, |ui| { let r = controls::named(controls::field(ui, now, "Name", 0.0), &format!("Name of button {}", *b + 1)); if std::mem::take(jump) { crate::add::mark_all(ui, &r, now) } });
            });
        }
        for f in &self.failed { states::note(ui, Icon::Warning, f) }
        if self.waiting > 0 { states::busy(ui) }
        wish
    }
}
/// The arguments that put buttons on it.
pub fn buttons(id: i64, six: bool) -> Value { if six { json!({ "id": id, "kind": "full" }) } else { json!({ "id": id }) } }
