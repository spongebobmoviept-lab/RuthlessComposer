//! Communication, the intercom of OS 3: its devices, devices of other makers, groups that ring together.
use crate::gone::Of;
use crate::near::{self, Near};
use crate::parts::{Side, small, Want, Words, cell, choice, delete, helped, options, value_of};
use crate::work::{Plan, Then, Work, b, count, i, list, s};
use area::{Cx, Msg, Value, json};
use egui::Ui;
use kit::pickers::{Item, pick};
use kit::props::Kind;
use kit::{Column, Icon, Prop, Props, Table, controls, menu, pane, states, tabs};

#[derive(Default)]
pub struct Intercom { tab: usize, table: Table, groups: Side, others: Side, server: Props, /** The external device whose sign-in is being tried. */ test: Option<i64>, new: Option<New> }
/// The device of another maker that is being added.
#[derive(Default)]
struct New { name: String, address: String, password: String, phone: bool, /** The sign-in is being tried. */ test: bool }

fn icon(d: &Value) -> Icon { match s(d, "kind") { "Phone" => Icon::Phone, "Door station" => Icon::Doorstation, _ => Icon::Touchscreen } }

/// A device that has no connection: where it should be, and whether it answers there.
fn silent(near: &Near, id: i64) -> String {
    let Some(ip) = near.ip(id) else { return "Not connected".into() };
    match near.says(ip) { Some((_, t)) => format!("Not connected; {ip} {t}"), None => format!("Not connected; its address is {ip}") }
}
/// The devices of the last scan, to take the address of one.
fn pick_found(ui: &mut Ui, cx: &Cx, hint: &str) -> Option<String> {
    let near = Near::read(cx);
    let found = near.found();
    let items: Vec<Item> = found.iter().enumerate().map(|(n, (ip, words))| Item::new(n as i64, words.as_str(), *ip, Icon::Doorstation)).collect();
    let mut one = None;
    (!items.is_empty() && pick(ui, hint, &mut one, &items, hint, 262.0)).then(|| one.and_then(|n| found.get(n as usize)).map(|f| f.0.to_string())).flatten()
}
/// "Try the sign-in", and what came of it. It calls nobody and changes nothing. Without a password only the server is looked for.
fn tried(ui: &mut Ui, cx: &Cx, ip: &str, user: &str, password: &str, on: &mut Option<i64>, id: i64) {
    if ip.is_empty() || !cx.ops.has("net") { return }
    let args = if password.is_empty() || user.is_empty() { json!({ "server": ip }) } else { json!({ "server": ip, "user": user, "password": password }) };
    ui.horizontal(|ui| {
        if controls::button(ui, Icon::Search, if password.is_empty() { "Does it speak SIP?" } else { "Try the sign-in" }).on_hover_text("Asks the device itself. Nobody is called and nothing changes").clicked() { *on = Some(id); cx.ops.refresh("net/sip_test") }
        if *on != Some(id) { return }
        let r = cx.ops.read::<Value>("net", "sip_test", args);
        if r.busy { states::busy(ui); } else if let Some(v) = &r.value { if v["good"] == false && list(v, "steps").iter().any(|s| s["ok"] == false) { Icon::Warning } else { Icon::Check }.show(ui); small(ui, s(v, "text")) } else if let Some(e) = &r.error { Icon::Warning.show(ui); small(ui, &e.message) }
    });
}

impl Intercom {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        if let Some(v) = work.take(Then::ShowRow) { if self.tab == 1 { &mut self.groups } else { &mut self.others }.made = Some(i(&v, "id")) }
        let Some(all) = cx.ops.read::<Value>("agents", "communication", json!({})).show(ui, cx.ops, "Reading the intercom...") else { return };
        tabs(ui, "communication", &mut self.tab, &[(0, "Local Devices"), (1, "Intercom Groups"), (2, "External Devices"), (3, "Communication Server")]);
        match self.tab {
            0 => self.devices(ui, cx, work, &all),
            1 => self.group_list(ui, cx, work, &all, agent),
            2 => self.other_list(ui, cx, work, &all, agent),
            _ => self.server(ui, work, &all, agent),
        }
        self.adding(cx, work);
    }

    fn devices(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value) {
        const COLS: &[Column] = &[Column::new("name", "Name", 220.0).grow(), Column::new("room", "Room", 160.0), Column::new("kind", "Kind", 110.0), Column::new("online", "Now", 330.0)];
        let rows = list(all, "devices");
        let near = Near::read(cx);
        controls::toolbar(ui, |ui| {
            controls::search(ui, &mut self.table.filter, "Find a device", 200.0);
            ui.separator();
            controls::hint(ui, "Answer Timeout").on_hover_text("How long a call rings");
            let now = all["ring_seconds"].as_i64().map(|n| n.to_string()).unwrap_or_default();
            if let Some(t) = controls::typed(ui, "Answer Timeout", &now, "", 54.0) { match t.trim().parse::<i64>() { Ok(n) if (10..=120).contains(&n) => work.go(cx, Plan::new("intercom_ring_set", json!({ "seconds": n }), format!("A call rings for {n} seconds"))), _ => crate::parts::wrong(cx.ctx, "A call rings 10 to 120 seconds.") } }
            controls::hint(ui, "seconds");
        });
        let out = self.table.view(COLS, rows.len(), |r| i(&rows[r], "id")).empty("No touch screen or door station of this project has an intercom.").icon(|r| (icon(&rows[r]), None))
            .text(|r, c| if c == 3 { if b(&rows[r], "busy") { "In a call" } else if b(&rows[r], "online") { "Ready" } else { return silent(&near, i(&rows[r], "id")).into() }.into() } else { s(&rows[r], COLS[c].key).into() }).show(ui);
        out.menu(|ui, id| { let there = rows.iter().any(|d| i(d, "id") == id && b(d, "in_project")); if menu::item_with(ui, Icon::AreaSystem, "Show in System Design", "", None, if there { "" } else { "This phone is not a device of the project" }).clicked() { cx.publish(Msg::OpenItem { area: "system", id }) } });
    }

    // ------------------------------------------------------------ Groups
    fn group_list(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, agent: i64) {
        let rows = list(all, "groups");
        let [left, main] = Side::panes(ui, "agents.intercom");
        let w = Words { icon: Icon::Users, one: "group", second: "Devices", copies: false, own: &[] };
        let mut want = pane(ui, left, |ui| self.groups.left(ui, cx, &w, agent, rows, |x| list(x, "members").len().to_string().into(), |_| true));
        pane(ui, main, |ui| if let Some(x) = self.groups.one(rows) {
            if i(x, "id") == 0 { controls::pane_title(ui, s(x, "name"), |_| {}) } else { let t = self.groups.title(ui, cx, agent, x); if t != Want::Nothing { want = t } }
            self.group(ui, cx, work, all, x)
        });
        match want {
            Want::Add => work.name("Add a group", "", "Add", "name", Plan::new("intercom_group_save", json!({}), "Added {}. Now choose its devices").then(Then::ShowRow)),
            Want::Delete(0) => kit::toast::error(cx.ctx, "The group All always has every device. It cannot be deleted."),
            // It comes back with Ctrl+Z, but a script that calls it does not look for it: those are named first.
            Want::Delete(id) => { let n = rows.iter().find(|x| i(x, "id") == id).map_or("the group", |x| s(x, "name")); work.gone(format!("Delete {n}?"), &kit::keys::named("The devices stay, only the group goes. Ctrl+Z brings it back."), "Delete", Of::Named(agent, Some(id), n.into()), Plan::new("intercom_group_remove", json!({ "id": id }), format!("Deleted {n}"))) }
            _ => {}
        }
    }
    fn group(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, x: &Value) {
        let (id, name, members) = (i(x, "id"), s(x, "name"), list(x, "members"));
        let ids: Vec<i64> = members.iter().map(|m| i(m, "id")).collect();
        let save = |k: &str, v: Value| { let mut p = json!({ "id": id }); p[k] = v; Plan::new("intercom_group_save", p, format!("{name} saved")) };
        let p = [Prop::new("name", "Name", name, Kind::Text), Prop::new("in_turn", "They ring", b(x, "in_turn").to_string(), choice(&[("false", "All at the same time"), ("true", "One after the other")]))];
        kit::scroll(ui, "intercom group", |ui| controls::padded(ui, |ui| {
            if id == 0 { states::note(ui, Icon::Info, "This group always has every device. It cannot be changed.") }
            else if let Some(c) = self.groups.grid.show(ui, "intercom group", &p) { work.go(cx, save(&c.key, if c.key == "in_turn" { json!(c.value == "true") } else { json!(c.value) })) }
            ui.add_space(12.0);
            controls::heading(ui, &if members.is_empty() { "Devices".to_string() } else { count(members.len(), "device", "devices") });
            if members.is_empty() { controls::hint(ui, "Nobody is in this group yet, so it does not ring anywhere.") ; }
            for (n, m) in members.iter().enumerate() {
                let who = s(m, "name");
                ui.push_id(i(m, "id"), |ui| ui.horizontal(|ui| {
                    icon(m).show(ui);
                    cell(ui, who, 210.0);
                    cell(ui, s(m, "room"), 130.0);
                    if id == 0 { return }
                    let mut to = |a: usize, b: usize| { let mut new = ids.clone(); new.swap(a, b); work.go(cx, save("members", json!(new))) };
                    ui.add_enabled_ui(n > 0, |ui| if controls::icon_button(ui, Icon::Up, &format!("{who} earlier")).clicked() { to(n, n - 1) });
                    ui.add_enabled_ui(n + 1 < ids.len(), |ui| if controls::icon_button(ui, Icon::Down, &format!("{who} later")).clicked() { to(n, n + 1) });
                    if controls::icon_button(ui, Icon::Close, &format!("Take {who} out")).clicked() { work.go(cx, save("members", json!(ids.iter().filter(|m| **m != ids[n]).collect::<Vec<_>>()))) }
                }));
            }
            let free: Vec<Item> = list(all, "devices").iter().filter(|d| !ids.contains(&i(d, "id"))).map(|d| Item::new(i(d, "id"), s(d, "name"), s(d, "room"), icon(d))).collect();
            let mut new = None;
            if id != 0 && !free.is_empty() && pick(ui, "Add a device", &mut new, &free, "Add a device", 262.0) && let Some(n) = new { let mut to = ids.clone(); to.push(n); work.go(cx, save("members", json!(to))) }
        }));
    }

    // ------------------------------------------------------------ Devices of other makers
    fn other_list(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, agent: i64) {
        let rows = list(all, "others");
        let [left, main] = Side::panes(ui, "agents.intercom");
        let w = Words { icon: Icon::Doorstation, one: "device", second: "", copies: false, own: &[] };
        let mut want = pane(ui, left, |ui| self.others.left(ui, cx, &w, agent, rows, |_| "".into(), |_| true));
        pane(ui, main, |ui| match self.others.one(rows) {
            None => states::empty(ui, Icon::Doorstation, "No external devices", "A door station or phone that speaks SIP can be called and call from the touch screens. Its user name and its IP address are needed."),
            Some(x) => { let t = self.others.title(ui, cx, agent, x); if t != Want::Nothing { want = t } self.other(ui, cx, work, all, x) }
        });
        match want {
            Want::Add => self.new = Some(New::default()),
            Want::Delete(id) => if let Some(x) = rows.iter().find(|x| i(x, "id") == id) { delete(work, agent, x, "The touch screens cannot call it any more, and its password is lost.", "intercom_device_remove", json!({ "id": id })) },
            _ => {}
        }
    }
    fn other(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, x: &Value) {
        if b(x, "phone") { controls::padded(ui, |ui| states::note(ui, Icon::Phone, "This phone signed in by itself. Here it can only be deleted.")); return }
        let door = b(x, "door_station");
        let cameras = std::iter::once(("0".to_string(), "No camera".to_string())).chain(list(all, "cameras").iter().map(|c| (i(c, "id").to_string(), s(c, "name").to_string())));
        let mut p = vec![
            Prop::new("name", "Name", s(x, "name"), Kind::Text), helped(Prop::new("address", "SIP address", s(x, "address"), Kind::Text), "Its user name, @, its IP address: gate@192.168.1.20"),
            Prop::new("password", "Password", "", Kind::Password(b(x, "has_password"))), Prop::new("door_station", "It is a door station", door.to_string(), Kind::Bool),
            helped(Prop::new("camera_id", "Picture from", i(x, "camera_id").to_string(), options(cameras)), "For a device that sends no picture of its own"),
            helped(Prop::new("hidden", "Leave it off the screens", b(x, "hidden").to_string(), Kind::Bool), "The touch screens do not list it then"),
        ];
        if door { for (k, t) in [("button_1", "First button"), ("button_2", "Second button")] { p.push(helped(Prop::new(k, t, s(x, k), Kind::Text).group("Buttons on the screen during a call"), "Its words, for example Open gate. Empty: no button")) } }
        kit::scroll(ui, "intercom other", |ui| controls::padded(ui, |ui| if let Some(c) = self.others.grid.show(ui, "intercom other", &p) {
            let v = if c.key == "camera_id" { json!(c.value.parse::<i64>().unwrap_or(0)) } else { value_of(&p, &c) };
            work.go(cx, Plan::new("intercom_device_save", json!({ "id": i(x, "id"), &c.key: v }), format!("{} saved", s(x, "name"))));
        } else {
            let (id, sip) = (i(x, "id"), s(x, "address"));
            let (user, ip) = near::parts(sip);
            let to = |ip: &str| Plan::new("intercom_device_save", json!({ "id": id, "address": format!("{user}@{ip}") }), format!("{} saved", s(x, "name"))).back(json!({ "id": id, "address": sip }));
            ui.add_space(8.0);
            if let Some(now) = near::moved(cx, id, s(x, "name"), ip) {
                states::note(ui, Icon::Warning, &format!("The network scan found it at {now}, not at {ip}. Calls go to the old address."));
                if controls::button_with(ui, Icon::Check, &format!("Use {now}"), controls::Tone::Primary, !work.any(), "Something is being saved").clicked() { work.go(cx, to(&now)) }
            } else if let Some((here, t)) = Near::read(cx).says(ip) { ui.horizontal(|ui| { if here { Icon::Check } else { Icon::Warning }.show(ui); small(ui, &format!("{ip} {t}.")) }); }
            if let Some(new) = pick_found(ui, cx, "Another address") && new != ip { work.go(cx, to(&new)) }
            tried(ui, cx, ip, user, "", &mut self.test, id);
        }));
    }
    fn adding(&mut self, cx: &mut Cx, work: &mut Work) {
        let Some(n) = &mut self.new else { return };
        let (mut yes, mut no) = (false, false);
        let ready = !n.name.trim().is_empty() && !n.address.trim().is_empty();
        let mut test = n.test.then_some(0);
        let open = crate::parts::window(cx.ctx, "Add an external device", 460.0, |ui| {
            controls::row(ui, "Name", |ui| { controls::start_here(controls::named(controls::field(ui, &mut n.name, "", 260.0), "Name")) });
            controls::row(ui, "SIP address", |ui| { controls::named(controls::field(ui, &mut n.address, "user name@IP address", 260.0), "SIP address") });
            controls::row(ui, "Found on the network", |ui| if let Some(ip) = pick_found(ui, cx, "Choose from the network scan") { let user = near::parts(&n.address).0; let user = if user.is_empty() && !n.address.contains('.') { n.address.trim() } else { user }; n.address = format!("{user}@{ip}") } else if cx.ops.read::<Value>("net", "devices", json!({})).value.is_none_or(|v| list(&v, "devices").is_empty()) { small(ui, "Nothing yet: scan in Network to choose it here.") });
            controls::row(ui, "Password", |ui| { controls::named(controls::password(ui, &mut n.password, "", 260.0), "Password") });
            controls::row(ui, "Kind", |ui| { controls::choice(ui, "Kind", &mut n.phone, &[(false, "Door station"), (true, "Phone")], 160.0) });
            let (user, ip) = near::parts(&n.address);
            tried(ui, cx, ip, user, &n.password, &mut test, 0);
        }, |ui, enter| {
            yes = controls::button_with(ui, Icon::Add, "Add", controls::Tone::Primary, ready, "It needs a name and an address").clicked() || enter && ready;
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        n.test = test.is_some();
        if yes {
            work.go(cx, Plan::new("intercom_device_save", json!({ "name": n.name.trim(), "address": n.address.trim(), "password": n.password, "door_station": !n.phone }), format!("Added {}", n.name.trim())).then(Then::ShowRow));
            self.new = None;
        } else if no || !open { self.new = None }
    }

    // ------------------------------------------------------------ Communication server
    fn server(&mut self, ui: &mut Ui, work: &mut Work, all: &Value, agent: i64) {
        kit::scroll(ui, "intercom server", |ui| controls::padded(ui, |ui| {
            let show = |t: &str, x: &str| Prop::read(t, if x.is_empty() || x == "Not Set" { "Not set" } else { x });
            self.server.show(ui, "server", &[show("Communication server", s(all, "server_mode")), show("Address", s(all, "server_address"))]);
            controls::hint(ui, "For large buildings where several controllers share one intercom. It is set up in Composer.");
            ui.add_space(10.0);
            controls::heading(ui, "Events the server can send");
            let events = list(all, "server_events");
            if events.is_empty() { controls::hint(ui, "None yet. An event added here can be used in programming."); }
            for e in events {
                let e = e.as_str().unwrap_or("");
                ui.horizontal(|ui| {
                    Icon::Event.show(ui);
                    controls::value(ui, e);
                    if controls::icon_button(ui, Icon::Rename, &format!("Rename {e}")).clicked() { work.name("Rename the event", e, "Rename", "new_name", Plan::new("server_event", json!({ "name": e }), "Renamed to {}")) }
                    if controls::icon_button(ui, Icon::Delete, &format!("Delete {e}")).clicked() { work.gone(format!("Delete {e}?"), "Programming on this event stops working. This cannot be undone.", "Delete", Of::Named(agent, None, e.into()), Plan::new("server_event", json!({ "name": e, "remove": true }), format!("Deleted {e}"))) }
                });
            }
            ui.add_space(6.0);
            if controls::button(ui, Icon::Add, "Add event").clicked() { work.name("Add an event", "", "Add", "name", Plan::new("server_event", json!({}), "Added {}")) }
        }));
    }
}
