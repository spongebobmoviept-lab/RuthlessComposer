//! Guest Services: the menu guests see on the screens of their room.
use crate::parts::{Choose, Side, Want, Words, delete, helped, options, value_of, whole};
use crate::work::{Plan, Then, Work, i, list, s};
use area::{Cx, Value, json};
use egui::Ui;
use kit::pickers::Item;
use kit::props::Kind;
use kit::{Icon, Prop, controls, pane, states};

#[derive(Default)]
pub struct Services { side: Side, add: Option<Choose> }

impl Services {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        if let Some(v) = work.take(Then::ShowRow) { self.side.made = Some(i(&v, "id")) }
        let Some(all) = cx.ops.read::<Value>("agents", "services", json!({})).show(ui, cx.ops, "Reading the services...") else { return };
        let rows = list(&all, "services");
        let at = self.side.table.one().and_then(|id| rows.iter().position(|r| i(r, "id") == id));
        let [left, main] = Side::panes(ui, "agents.services");
        let w = Words { icon: Icon::Users, one: "service", second: "", copies: false, own: &[0, 10_000] };
        let mut step = 0i64;
        let free: Vec<Item> = list(&all, "buttons").iter().filter(|b| !rows.iter().any(|r| r["button_id"] == b["id"])).map(|b| Item::new(i(b, "id"), s(b, "name"), "", Icon::Keypad)).collect();
        let mut button = false;
        let mut want = pane(ui, left, |ui| self.side.left_with(ui, cx, &w, agent, rows, |_| "".into(), |_| true, |ui| {
            // The order here is the order of the menu.
            if controls::icon_button(ui, Icon::Up, &kit::keys::named("Further up in the menu (Alt+Up)")).clicked() { step = -1 }
            if controls::icon_button(ui, Icon::Down, &kit::keys::named("Further down in the menu (Alt+Down)")).clicked() { step = 1 }
            // A button of the project can stand in the menu too.
            button = !free.is_empty() && controls::icon_button(ui, Icon::Keypad, "Add a button of the project").clicked();
        }));
        if button { self.add = Some(Choose { title: "Add a button to the menu", hint: "Choose a button", about: String::new(), items: free, one: None }) }
        if ui.input(|k| k.modifiers.alt && k.key_pressed(egui::Key::ArrowUp)) { step = -1 }
        if ui.input(|k| k.modifiers.alt && k.key_pressed(egui::Key::ArrowDown)) { step = 1 }
        if let Some(n) = at && step != 0 && (0..rows.len() as i64).contains(&(n as i64 + step)) {
            let old: Vec<i64> = rows.iter().map(|r| i(r, "id")).collect();
            let mut new = old.clone();
            new.swap(n, (n as i64 + step) as usize);
            work.go(cx, Plan::new("service_order", json!({ "ids": new }), "Order saved").back(json!({ "ids": old })));
        }
        pane(ui, main, |ui| match self.side.one(rows) {
            None => states::empty(ui, Icon::Users, "No services yet", "A service is something guests ask for on the screen of their room: towels, a cleaner, their car."),
            Some(x) => { let t = self.side.title(ui, cx, agent, x); if t != Want::Nothing { want = t } self.form(ui, cx, work, &all, x) }
        });
        match want {
            Want::Add => work.name("Add a service", "", "Add", "name", Plan::new("service_save", json!({}), "Added {}").then(Then::ShowRow)),
            Want::Delete(id) => if let Some(x) = rows.iter().find(|x| i(x, "id") == id) { delete(work, agent, x, if x["button_id"].is_null() { "Guests do not see this service any more." } else { "The button leaves the menu. It stays in its room." }, "service_remove", json!({ "id": id })) },
            _ => {}
        }
        if let Some(b) = Choose::show(&mut self.add, cx) { work.go(cx, Plan::new("service_save", json!({ "button_id": b }), "The button is in the menu").then(Then::ShowRow)) }
    }
    fn form(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, x: &Value) {
        if !x["button_id"].is_null() { controls::padded(ui, |ui| { states::note(ui, Icon::Keypad, "This is a button of the project. Change its name and picture where it stands in its room."); }); return }
        let pictures = list(all, "pictures").iter().enumerate().map(|(n, p)| (n.to_string(), p.as_str().unwrap_or("").to_string()));
        let p = [
            Prop::new("name", "Name", s(x, "name"), Kind::Text), Prop::new("about", "Description", s(x, "about"), Kind::Text),
            Prop::new("picture", "Image", i(x, "picture").to_string(), options(pictures)),
            helped(Prop::new("reset_minutes", "Reset Delay", i(x, "reset_minutes").to_string(), whole(0, 1440)).unit("min"), "It can be asked for again after this time. Until then the screen shows it as asked for"),
            helped(Prop::new("opera_request", "Opera Request", s(x, "opera_request"), Kind::Text), "Only for hotels with the Opera system: the request that is sent to it"),
        ];
        kit::scroll(ui, "service", |ui| controls::padded(ui, |ui| {
            let c = self.side.grid.show(ui, "service", &p);
            self.side.does(ui, cx, x, &[(0, "Service Is Requested"), (10_000, "Service Is Canceled")], "");
            let Some(c) = c else { return };
            let v = if c.key == "picture" { json!(c.value.parse::<i64>().unwrap_or(0)) } else { value_of(&p, &c) };
            work.go(cx, Plan::new("service_save", json!({ "id": i(x, "id"), &c.key: v }), format!("{} saved", s(x, "name"))));
        }));
    }
}
