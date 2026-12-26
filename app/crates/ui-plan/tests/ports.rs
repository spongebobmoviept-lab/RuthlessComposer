//! The view "Ports and Outlets": what a person does there with the mouse and the keys, and what the plan says afterwards.
use area::record::Recording;
use area::testing::Bench;
use area::{Value, json};
use egui::Key;
use std::sync::{Arc, Mutex};

/// The program itself reads the plan, without a driver on this computer.
fn look(plan: &Value) -> Value { c4_area_plan::shown(plan, &c4_area_plan::example::Here::of_folder(std::path::Path::new("/nowhere")), std::path::Path::new("/")) }

fn plan() -> Value {
    let d = |room: &str, name: &str, kind: &str, more: Value| { let mut d = json!({ "name": name, "room": room, "driver": "none", "kind": kind }); for (k, v) in more.as_object().into_iter().flatten() { d[k] = v.clone() } d };
    json!({
        "house": "Lake House", "floors": [{ "name": "Main", "rooms": ["Rack", "Office", "Kitchen"] }],
        "devices": [
            d("Rack", "Modem", "modem", json!({})),
            d("Rack", "Router", "router", json!({ "ports": ["WAN", "LAN 1", "LAN 2", "LAN 3", "LAN 4"] })),
            d("Rack", "Switch", "network switch", json!({ "maker": "Araknis", "model": "AN-310-SW-24-POE", "labels": { "23": "Spare for the gate" } })),
            d("Rack", "WattBox", "power", json!({ "maker": "WattBox", "model": "WB-800-IPVM-12", "outlets": 12 })),
            d("Rack", "Receiver", "receiver", json!({})),
            d("Office", "Access Point", "access point", json!({})),
            d("Kitchen", "TV", "tv", json!({})),
            d("Kitchen", "Lamp", "lamp", json!({})),
        ],
        "cables": [
            { "from": "Rack/Router:LAN 1", "to": "Rack/Switch:24", "kind": "network" },
            { "from": "Rack/Switch:5", "to": "Kitchen/TV", "kind": "network", "label": "Kitchen wall", "note": "Behind the TV", "key": "W7" },
        ],
    })
}
struct House { t: Bench, kept: Arc<Mutex<Value>> }
impl House {
    fn new() -> House { House::with(plan(), 1500.0, 1000.0) }
    fn with(plan: Value, w: f32, h: f32) -> House { House::told(plan, w, h, |r| r) }
    /// `more`: what the network and OvrC say.
    fn told(plan: Value, w: f32, h: f32, more: impl FnOnce(Recording) -> Recording) -> House {
        let kept = Arc::new(Mutex::new(plan));
        let (a, b, c) = (kept.clone(), kept.clone(), kept.clone());
        let rec = Recording::default()
            .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 8, "rooms": 3 }], "example": "Example House", "folder": "" })))
            .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
            .on("plan", "open", move |v| Ok(json!({ "name": v["name"], "plan": *a.lock().unwrap(), "text": "{}" })))
            .on("plan", "keep", move |v| { *b.lock().unwrap() = v["plan"].clone(); Ok(json!({ "name": v["name"] })) })
            .on("plan", "look", move |_| Ok(look(&c.lock().unwrap())));
        let mut t = Bench::sized(ui_plan::module(), more(rec), w, h);
        t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 2.0);
        t.settle();
        t.click("Lake House");
        t.click("Connections");
        t.click("Ports and Outlets");
        t.h.run_steps(20);
        House { t, kept }
    }
    fn kept(&self) -> Value { self.kept.lock().unwrap().clone() }
    /// The cables as the plan has them: "Rack/Switch:5 > Kitchen/TV".
    fn cables(&self) -> Vec<String> { self.kept()["cables"].as_array().into_iter().flatten().map(|c| format!("{} > {}", c["from"].as_str().unwrap(), c["to"].as_str().unwrap())).collect() }
    fn cable(&self, to: &str) -> Value { self.kept()["cables"].as_array().into_iter().flatten().find(|c| c["to"] == to || c["from"] == to).cloned().unwrap_or_default() }
    fn device(&self, name: &str) -> Value { self.kept()["devices"].as_array().unwrap().iter().find(|d| d["name"] == name).cloned().unwrap() }
    fn says(&self, words: &str) -> bool { self.t.names().iter().any(|n| n.contains(words)) }
    #[track_caller]
    fn sees(&self, name: &str) { assert!(self.t.sees(name), "no {name}: {:#?}", self.t.names()) }
    #[track_caller]
    fn next_undo(&mut self) -> String { self.t.world().undo.next_undo().unwrap_or_default().to_string() }
    fn undo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); self.t.h.run_steps(12) }
    fn redo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.redo(&ops); self.t.h.run_steps(12) }
    fn view(&mut self, name: &str) { self.t.click(name); self.t.h.run_steps(30) }
}

#[test]
fn the_gear_with_what_is_plugged_in() {
    let mut h = House::new();
    for n in ["Router, WAN: free", "Router, LAN 1: SW1 Switch", "Switch, Port 5: TV1 Kitchen", "Switch, Port 6: free", "Switch, Port 24: RT1-LAN1", "WattBox, Outlet 1: free", "Access Point, Network port: Not plugged in"] { let n = n.replace("SW1 Switch", "SW1-24"); h.sees(&n) }
    h.sees("Everything");
    h.sees("Network 2");
    // What waits, and what one would not miss only when somebody asks for it.
    h.sees("Office Access Point");
    assert!(!h.t.sees("Kitchen Lamp"));
    h.t.click("1 more in the house");
    h.sees("Kitchen Lamp");
    h.t.click("Show less");
    // One kind at a time.
    h.t.click("Power");
    assert!(h.t.sees("WattBox, Outlet 1: free") && !h.t.sees("Switch, Port 6: free") && !h.t.sees("Access Point, Network port: Not plugged in"), "{:?}", h.t.names());
}

#[test]
fn plugged_in_by_every_hand() {
    let mut h = House::new();
    // Dragged onto a port.
    h.t.drag("Office Access Point", "Switch, Port 7: free", 0.5);
    assert_eq!(h.cables().last().unwrap(), "Rack/Switch:7 > Office/Access Point");
    assert_eq!(h.next_undo(), "Office Access Point on Switch, port 7");
    assert_eq!(h.cable("Office/Access Point")["kind"], "network");
    h.sees("Switch, Port 7: AP1 Office");
    h.sees("Access Point, Network port: SW1-7");
    // What was done is what is shown at the right.
    h.sees("Port 7 of Switch");
    h.undo();
    assert_eq!(h.cables().len(), 2);
    h.redo();
    assert_eq!(h.cables().len(), 3);
    h.undo();
    // On the head of the card: the next free one.
    h.t.drag("Office Access Point", "SW1 Switch", 0.5);
    assert_eq!(h.cables().last().unwrap(), "Rack/Switch:1 > Office/Access Point");
    h.undo();
    // A click, and a click on the port. Esc lets go first.
    h.t.click("Office Access Point");
    h.t.key(Key::Escape);
    h.t.click("Switch, Port 9: free");
    assert_eq!(h.cables().len(), 2);
    // Esc puts the port out of the hand, and once more: nothing is picked.
    h.t.key(Key::Escape);
    h.t.key(Key::Escape);
    h.t.click("Office Access Point");
    h.t.click("Switch, Port 9: free");
    assert_eq!(h.cables().last().unwrap(), "Rack/Switch:9 > Office/Access Point");
    h.undo();
    // From the menu of a free port, and from the links at the right.
    h.t.right_click("Switch, Port 3: free");
    h.t.click_nth("Office Access Point", 1);
    assert_eq!(h.cables().last().unwrap(), "Rack/Switch:3 > Office/Access Point", "{:?}", h.t.names());
    h.undo();
    // A lamp has no plug in the plan. Somebody who wants it there gets it there.
    h.t.click("1 more in the house");
    h.t.drag("Kitchen Lamp", "Switch, Port 2: free", 0.5);
    assert_eq!(h.cables().last().unwrap(), "Rack/Switch:2 > Kitchen/Lamp");
    // Power.
    h.from_power("Rack Receiver", "WattBox, Outlet 4: free");
    let c = h.cable("Rack/Receiver");
    assert_eq!((&c["from"], &c["kind"]), (&json!("Rack/WattBox:4"), &json!("power")), "{:?}", h.t.names());
}

#[test]
fn moved_traded_and_pulled_out() {
    let mut h = House::new();
    // To another port: it is the same cable, with its number, its label and its note.
    h.t.drag("Switch, Port 5: TV1 Kitchen", "Switch, Port 8: free", 0.5);
    assert_eq!(h.cable("Kitchen/TV"), json!({ "from": "Rack/Switch:8", "to": "Kitchen/TV", "kind": "network", "label": "Kitchen wall", "note": "Behind the TV", "key": "W7" }));
    // The arrow goes to the next free one.
    h.t.key(Key::ArrowRight);
    assert_eq!(h.cable("Kitchen/TV")["from"], "Rack/Switch:9");
    h.t.key(Key::ArrowLeft);
    assert_eq!(h.cable("Kitchen/TV")["from"], "Rack/Switch:8");
    // Two trade places, also when one of them is the cable that comes in.
    h.t.drag("Switch, Port 8: TV1 Kitchen", "Switch, Port 24: RT1-LAN1", 0.5);
    assert_eq!(h.cables(), ["Rack/Router:LAN 1 > Rack/Switch:8", "Rack/Switch:24 > Kitchen/TV"]);
    assert_eq!(h.cable("Kitchen/TV")["label"], "Kitchen wall");
    h.undo();
    assert_eq!(h.cables(), ["Rack/Router:LAN 1 > Rack/Switch:24", "Rack/Switch:8 > Kitchen/TV"]);
    // Something new onto a taken one takes its place, and that is told.
    h.t.drag("Office Access Point", "Switch, Port 8: TV1 Kitchen", 0.5);
    assert_eq!(h.cables(), ["Rack/Router:LAN 1 > Rack/Switch:24", "Rack/Switch:8 > Office/Access Point"]);
    h.sees("Kitchen TV");
    h.undo();
    // Delete, the menu, the button, and dropped at the left: four ways out.
    h.t.click("Switch, Port 8: TV1 Kitchen");
    h.t.key(Key::Delete);
    assert_eq!(h.cables().len(), 1);
    assert_eq!(h.next_undo(), "unplug Kitchen TV from Rack Switch, port 8");
    h.undo();
    h.t.click("Switch, Port 8: TV1 Kitchen");
    h.t.click("Unplug");
    assert_eq!(h.cables().len(), 1);
    h.undo();
    h.t.right_click("Switch, Port 8: TV1 Kitchen");
    h.t.click("Unplug");
    assert_eq!(h.cables().len(), 1);
    h.undo();
    h.t.drag("Switch, Port 8: TV1 Kitchen", "Office Access Point", 0.5);
    assert_eq!(h.cables().len(), 1);
    // A free port to a free port: router to switch, whichever is held.
    h.t.click("Switch, Port 24: RT1-LAN1");
    h.t.key(Key::Backspace);
    assert!(h.cables().is_empty());
    h.t.drag("Switch, Port 22: free", "Router, LAN 3: free", 0.5);
    assert_eq!(h.cables(), ["Rack/Router:LAN 3 > Rack/Switch:22"]);
    assert_eq!(h.next_undo(), "Switch on Router, LAN 3");
}

#[test]
fn what_does_not_fit_says_why() {
    let mut h = House::new();
    h.t.drag("Office Access Point", "WattBox, Outlet 2: free", 0.5);
    assert!(h.says("An outlet gives power. Office Access Point needs a port here"), "{:?}", h.t.names());
    h.t.drag("Rack Receiver", "Switch, Port 2: free", 0.5);
    h.t.key(Key::Escape);
    // The receiver waits for both; its row under Power is the second.
    h.undo();
    h.t.click_nth("Rack Receiver", 1);
    h.t.click("Switch, Port 2: free");
    assert!(h.says("This is a network port. It gives no outlet power"), "{:?}", h.t.names());
    h.t.key(Key::Escape);
    h.t.key(Key::Escape);
    h.t.drag("Switch, Port 1: free", "Switch, Port 2: free", 0.5);
    assert!(h.says("Both are on Switch. That would be a loop"), "{:?}", h.t.names());
    h.t.drag("WattBox, Outlet 1: free", "WattBox, Outlet 2: free", 0.5);
    assert!(h.says("cannot feed itself"), "{:?}", h.t.names());
    assert_eq!(h.cables().len(), 2);
}

#[test]
fn labels_are_typed_and_taken_back() {
    let mut h = House::new();
    h.t.drag("Office Access Point", "Switch, Port 7: free", 0.5);
    h.write("Label on the port", "Office ceiling");
    assert_eq!(h.cable("Office/Access Point")["label"], "Office ceiling");
    assert_eq!(h.next_undo(), "label of port 7 of Switch");
    h.write("Label at the other end", "Closet 7");
    assert_eq!(h.cable("Office/Access Point")["label"], json!(["Office ceiling", "Closet 7"]));
    h.write("Note", "Ladder needed");
    assert_eq!(h.cable("Office/Access Point")["note"], "Ladder needed");
    // Emptied: the made one is back.
    h.write("Label on the port", "");
    assert_eq!(h.cable("Office/Access Point")["label"], json!(["", "Closet 7"]));
    h.write("Label at the other end", "");
    assert!(h.cable("Office/Access Point").get("label").is_none());
    // Typed right on the port, with a double click.
    h.t.double_click("Switch, Port 7: AP1 Office");
    h.write("Label on port 7 of Switch", "Ceiling");
    assert_eq!(h.cable("Office/Access Point")["label"], "Ceiling");
    // On a port with nothing in it the device has it, until a cable comes.
    h.t.click("Switch, Port 2: free");
    h.write("Label on the port", "Spare");
    assert_eq!(h.device("Switch")["labels"], json!({ "23": "Spare for the gate", "2": "Spare" }));
    h.t.drag("Rack Receiver", "Switch, Port 23: Spare for the gate", 0.5);
    assert_eq!(h.device("Switch")["labels"], json!({ "2": "Spare" }));
    assert_eq!(h.cables().last().unwrap(), "Rack/Switch:23 > Rack/Receiver");
    h.t.click("WattBox, Outlet 3: free");
    h.write("Label on the outlet", "Fan");
    assert_eq!(h.device("WattBox")["labels"], json!({ "outlet 3": "Fan" }));
}

#[test]
fn how_many_there_are() {
    let mut h = House::new();
    h.sees("Switch: 24 ports");
    h.reach("SW1 Switch");
    h.t.click("SW1 Switch");
    h.sees("A guess");
    h.t.click("It is right");
    assert_eq!((&h.device("Switch")["ports"], &h.device("Switch")["poe"]), (&json!(24), &json!(true)));
    assert!(!h.t.sees("A guess"), "{:?}", h.t.names());
    h.t.click("No");
    assert_eq!(h.device("Switch")["poe"], json!(false));
    h.t.click("Not known");
    assert!(h.device("Switch").get("poe").is_none());
    h.t.fill("Number of ports", "26");
    assert_eq!(h.device("Switch")["ports"], json!(26));
    // Never below one that is in use.
    h.t.fill("Number of ports", "10");
    assert_eq!(h.device("Switch")["ports"], json!(26));
    h.t.click("Name them...");
    h.t.fill("Names of the ports", "24, SFP 1, SFP 2");
    assert_eq!(h.device("Switch")["ports"], json!([24, "SFP 1", "SFP 2"]));
    h.sees("Switch, SFP 1: free");
    h.t.click("Close this");
    h.t.click("Confirm All");
    assert_eq!(h.device("WattBox")["ports"], json!(1));
    assert!(!h.t.sees("Confirm All"), "{:?}", h.t.names());
}

#[test]
fn it_fills_itself_in_one_step() {
    let mut h = House::new();
    let was = h.kept();
    h.t.click_nth("Fill it for me", 0);
    assert!(h.cables().len() > 6, "{:?}", h.cables());
    h.sees("Everything is plugged in.");
    assert!(h.cables().contains(&"Rack/Switch:5 > Kitchen/TV".to_string()), "nothing is moved: {:?}", h.cables());
    assert_eq!(h.next_undo(), "filling the ports");
    h.undo();
    assert_eq!(h.kept(), was);
    // A double click at the left: only this one.
    h.t.double_click("Office Access Point");
    assert_eq!(h.cables().len(), 3);
    assert_eq!(h.cable("Office/Access Point")["from"], "Rack/Switch:1");
}

#[test]
fn the_other_two_views_show_the_same() {
    let mut h = House::new();
    h.t.right_click("Switch, Port 5: TV1 Kitchen");
    h.t.click("Show it in the list");
    h.t.h.run_steps(20);
    use egui_kittest::kittest::{NodeT, Queryable};
    let row = |h: &House, n: &str| h.t.h.query_all_by_role_and_label(egui::accesskit::Role::Row, n).next().map(|r| r.accesskit_node().description().unwrap_or_default()).unwrap_or_else(|| panic!("no row {n}: {:?}", h.t.names()));
    let r = row(&h, "Port 5");
    assert!(r.contains("Network") && r.contains("Port") && r.contains("Kitchen TV"), "{r}");
    // Taken out here, it is out there.
    h.t.key(Key::Delete);
    assert_eq!(h.cables().len(), 1);
    h.view("Ports and Outlets");
    h.sees("Switch, Port 5: free");
    h.sees("Kitchen TV");
    h.undo();
    h.sees("Switch, Port 5: TV1 Kitchen");
    // The map has the two kinds, and under everything no free ports.
    h.view("Map");
    assert!(h.says("goes to") || h.t.sees("Network 2"), "{:?}", h.t.names());
    assert!(!h.t.sees("Switch: Port 6"), "{:?}", h.t.names());
    h.t.click("Network 2");
    h.t.h.run_steps(30);
    h.sees("Switch: Port 5");
    h.sees("Switch: Port 6");
}

#[test]
fn a_plan_without_gear_is_never_asked_for_it() {
    let mut p = plan();
    p["devices"].as_array_mut().unwrap().retain(|d| d["name"] == "Lamp");
    p.as_object_mut().unwrap().remove("cables");
    let mut h = House::with(p, 1024.0, 700.0);
    h.sees("No network or power gear yet");
    h.t.click("WattBox");
    h.t.h.run_steps(20);
    assert_eq!(h.device("WattBox")["kind"], "wattbox");
    h.sees("WattBox, Outlet 8: free");
}

#[test]
fn a_small_window_has_all_of_it() {
    let mut h = House::with(plan(), 900.0, 560.0);
    h.sees("Switch, Port 24: RT1-LAN1");
    h.reach("SW1 Switch");
    h.t.click("SW1 Switch");
    h.sees("A guess");
}

// ------------------------------------------------------------------ saying it as quickly as he says it

/// The house with a patch panel, a second access point port and the TV behind the panel.
fn with_panel() -> Value {
    let mut p = plan();
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Patch Panel", "room": "Rack", "driver": "none", "kind": "patch panel", "ports": 24 }));
    p["cables"] = json!([
        { "from": "Rack/Router:LAN 1", "to": "Rack/Switch:24", "kind": "network" },
        { "from": "Rack/Switch:8", "to": "Rack/Patch Panel:12", "kind": "network" },
        { "from": "Rack/Patch Panel:12", "to": "Kitchen/TV", "kind": "network" },
        { "from": "Rack/Patch Panel:14", "to": "Office/Access Point", "kind": "network" },
    ]);
    p
}
impl House {
    /// Into the field of this name: the words above it are called the same.
    fn write(&mut self, name: &str, text: &str) {
        use egui_kittest::kittest::Queryable;
        let n = self.t.h.query_all_by_label(name).count();
        assert!(n > 0, "no field {name}: {:?}", self.t.names());
        self.t.click_nth(name, n - 1);
        self.t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        self.t.h.step();
        if text.is_empty() { self.t.h.key_press(Key::Backspace) } else { self.t.h.event(egui::Event::Text(text.into())) }
        self.t.h.step();
        self.t.key(Key::Enter);
    }
    /// Turns the wheel until it can be seen.
    fn reach(&mut self, name: &str) { use egui_kittest::kittest::Queryable; self.t.h.get_by_label(name).scroll_to_me(); self.t.h.run_steps(20); }
    /// The quiet word at the right of a row that was found.
    fn beside(&self, name: &str) -> String {
        use egui_kittest::kittest::{NodeT, Queryable};
        self.t.h.query_all_by_label(name).filter_map(|n| n.accesskit_node().description()).next_back().unwrap_or_default()
    }
    /// Letters, wherever the cursor is.
    fn types(&mut self, text: &str) { self.t.h.event(egui::Event::Text(text.into())); self.t.settle() }
    /// The row of a device under Power, which stands under Network too.
    fn from_power(&mut self, name: &str, to: &str) { self.t.click("Power"); self.t.drag(name, to, 0.5); self.t.click("Everything"); }
}

#[test]
fn an_outlet_is_said_in_two_clicks_or_a_few_letters() {
    let mut h = House::new();
    h.t.click("WattBox, Outlet 3: free");
    h.sees("Outlet 3 of WattBox: click the device it controls, or type its name. Esc stops");
    h.sees("Which device does it control?");
    h.types("rou");
    h.t.key(Key::Enter);
    let c = h.cable("Rack/Router");
    assert_eq!((&c["from"], &c["kind"]), (&json!("Rack/WattBox:3"), &json!("power")), "{:?}", h.t.names());
    assert_eq!(h.next_undo(), "Rack Router on WattBox, outlet 3");
    assert!(h.says("Outlet 3 of WattBox controls Router"), "{:?}", h.t.names());
    // On to the next one without a click.
    h.sees("Outlet 4 of WattBox: click the device it controls, or type its name. Esc stops");
    h.types("swi");
    h.t.key(Key::Enter);
    assert_eq!(h.cable("Rack/WattBox:4")["to"], "Rack/Switch");
    // The head of a card, and a device at the left.
    h.t.click("N1 Modem");
    assert_eq!(h.cable("Rack/WattBox:5")["to"], "Rack/Modem", "{:?}", h.cables());
    h.sees("Outlet 5 of WattBox");
    h.sees("Controls");
    h.t.click("WattBox, Outlet 6: free");
    h.t.click("Power 3");
    h.t.click("WattBox, Outlet 6: free");
    h.t.click("Rack Receiver");
    assert_eq!(h.cable("Rack/WattBox:6")["to"], "Rack/Receiver");
    // The message has the way back.
    h.t.click("Undo");
    assert_eq!(h.cable("Rack/WattBox:6"), Value::Null);
}

#[test]
fn a_port_into_a_port() {
    let mut h = House::new();
    h.t.click("Switch, Port 1: free");
    h.sees("Port 1 of Switch: click the port or the device it goes to, or type its name. Esc stops");
    let was = h.cables();
    // A taken one only shows what it has.
    h.t.click("Switch, Port 5: TV1 Kitchen");
    h.sees("Port 5 of Switch");
    h.sees("Goes to");
    // Where it can never go it says why, and the port stays in the hand.
    h.t.click("Switch, Port 1: free");
    let one = "Port 1 of Switch: click the port or the device it goes to, or type its name. Esc stops";
    for (n, why) in [("Switch, Port 2: free", "Not connected. Both are on Switch. That would be a loop."), ("SW1 Switch", "Not connected. Both are on Switch. That would be a loop."), ("WattBox, Outlet 2: free", "Not connected. An outlet gives power, and a port does not.")] {
        h.t.click(n);
        assert!(h.says(why), "{n}: {:?}", h.t.names());
        h.sees(one);
    }
    h.t.key(Key::Escape);
    h.t.key(Key::Escape);
    h.t.click("WattBox, Outlet 1: free");
    for (n, why) in [("PW1 WattBox", "WattBox cannot feed itself."), ("WattBox, Outlet 2: free", "WattBox cannot feed itself."), ("Router, LAN 3: free", "An outlet gives power, and a port does not."), ("Office Access Point", "An outlet gives power. Office Access Point needs a port here.")] {
        h.t.click(n);
        assert!(h.says(why), "{n}: {:?}", h.t.names());
        h.sees("Outlet 1 of WattBox: click the device it controls, or type its name. Esc stops");
    }
    assert_eq!(h.cables(), was);
    // The first click after that still connects it.
    h.t.click("RT1 Router");
    assert_eq!(h.cable("Rack/WattBox:1")["to"], "Rack/Router", "{:?}", h.cables());
    h.undo();
    // Esc: out of the hand, then nothing picked.
    h.t.click("WattBox, Outlet 2: free");
    h.t.key(Key::Escape);
    h.sees("Outlet 2 of WattBox");
    h.sees("Click a free port or outlet, then the port or device it goes to");
    h.t.key(Key::Escape);
    assert!(!h.t.sees("Outlet 2 of WattBox"));
    // Port, port.
    h.t.click("Switch, Port 1: free");
    h.t.click("Router, LAN 2: free");
    assert!(h.cables().contains(&"Rack/Router:LAN 2 > Rack/Switch:1".to_string()), "{:?}", h.cables());
    assert!(h.says("Port 1 of Switch comes from LAN 2 of Router"), "{:?}", h.t.names());
    h.sees("Port 1 of Switch");
    h.undo();
    // By its name, and the port of the piece that is open under the field.
    h.t.click("Switch, Port 1: free");
    h.types("router 3");
    h.t.key(Key::Enter);
    assert!(h.cables().contains(&"Rack/Router:LAN 3 > Rack/Switch:1".to_string()), "{:?}", h.cables());
    h.undo();
    h.t.click("Switch, Port 1: free");
    h.t.click("Router");
    h.t.click("LAN 4 of Router");
    assert!(h.cables().contains(&"Rack/Router:LAN 4 > Rack/Switch:1".to_string()), "{:?}", h.cables());
    h.undo();
    // The head of a card takes the next free one. The WAN asks where it comes from.
    h.t.click("Switch, Port 1: free");
    h.t.click("RT1 Router");
    assert!(h.cables().contains(&"Rack/Router:LAN 2 > Rack/Switch:1".to_string()), "{:?}", h.cables());
    h.t.click("Router, WAN: free");
    h.sees("Where does it come from?");
    h.types("mod");
    h.t.key(Key::Enter);
    assert!(h.cables().iter().any(|c| c.starts_with("Rack/Modem") && c.ends_with("Rack/Router:WAN")), "{:?}", h.cables());
}

#[test]
fn the_field_finds_it() {
    let mut h = House::new();
    h.t.click("Switch, Port 1: free");
    // First Esc empties it, then it lets go.
    h.types("zzz");
    h.sees("Write \"zzz\" on it");
    h.t.key(Key::Escape);
    assert!(!h.says("Write"));
    h.sees("Port 1 of Switch: click the port or the device it goes to, or type its name. Esc stops");
    // Something the plan does not have is written on it.
    h.types("Fan");
    h.t.click("Write \"Fan\" on it");
    assert_eq!(h.device("Switch")["labels"]["1"], "Fan");
    // One that is plugged in already says where, and moves with its label and its note.
    h.t.click("Switch, Port 3: free");
    h.types("kit tv");
    assert_eq!(h.beside("Kitchen TV"), "now on Port 5 of Switch");
    h.t.key(Key::Enter);
    let c = h.cable("Kitchen/TV");
    assert_eq!((&c["from"], &c["label"], &c["note"]), (&json!("Rack/Switch:3"), &json!("Kitchen wall"), &json!("Behind the TV")));
    // The arrows choose a row.
    h.t.click("Router, LAN 3: free");
    h.types("switch");
    h.t.key(Key::ArrowDown);
    h.t.key(Key::ArrowDown);
    h.t.key(Key::Enter);
    assert!(h.cables().iter().any(|c| c.starts_with("Rack/Router:LAN 3 > Rack/Switch:")), "{:?}", h.cables());
}

#[test]
fn through_a_patch_panel() {
    let mut h = House::with(with_panel(), 1500.0, 1400.0);
    h.sees("Patch Panel, Port 12: TV2 Kitchen".replace("TV2", "TV1").as_str());
    h.t.click("Switch, Port 8: TV1 Kitchen");
    h.sees("Kitchen TV");
    h.sees("Patch Panel 12");
    h.t.click("Patch Panel 12");
    h.sees("Port 12 of Patch Panel");
    h.sees("Comes from");
    h.sees("Port 8 of Switch");
    h.sees("Goes to");
    // The one behind port 14 lacks its patch cord: on a switch it is the cord that goes in.
    h.t.drag("Office Access Point", "Switch, Port 2: free", 0.5);
    assert!(h.cables().contains(&"Rack/Switch:2 > Rack/Patch Panel:14".to_string()) && h.cables().contains(&"Rack/Patch Panel:14 > Office/Access Point".to_string()), "{:?}", h.cables());
    h.sees("Switch, Port 2: AP1 Office");
    h.undo();
    // The same by asking the panel's port what feeds it.
    h.t.click("Patch Panel, Port 14: AP1 Office");
    h.sees("Which port feeds it?");
    h.t.click("Switch, Port 3: free");
    assert!(h.cables().contains(&"Rack/Switch:3 > Rack/Patch Panel:14".to_string()), "{:?}", h.cables());
    // Delete takes the patch cord first, then the cable behind it.
    h.t.click("Patch Panel, Port 12: TV1 Kitchen");
    h.t.key(Key::Delete);
    assert!(!h.cables().iter().any(|c| c.starts_with("Rack/Switch:8")) && h.cables().contains(&"Rack/Patch Panel:12 > Kitchen/TV".to_string()), "{:?}", h.cables());
    h.t.key(Key::Delete);
    assert!(!h.cables().iter().any(|c| c.contains("Panel:12")), "{:?}", h.cables());
    h.undo();
    h.undo();
    // All of a port goes to another one.
    h.t.drag("Patch Panel, Port 12: TV1 Kitchen", "Patch Panel, Port 20: free", 0.5);
    assert!(h.cables().contains(&"Rack/Switch:8 > Rack/Patch Panel:20".to_string()) && h.cables().contains(&"Rack/Patch Panel:20 > Kitchen/TV".to_string()), "{:?}", h.cables());
    assert_eq!(h.next_undo(), "move port 12 to port 20 on Patch Panel");
    // A free one: a device goes behind it, and then the switch feeds it.
    h.t.click("Patch Panel, Port 1: free");
    h.types("rec");
    h.t.click("Receiver");
    assert!(h.cables().contains(&"Rack/Patch Panel:1 > Rack/Receiver".to_string()), "{:?} {:?}", h.cables(), h.t.names());
    h.t.click("Switch, Port 6: free");
    let n = h.t.names().into_iter().find(|n| n.starts_with("Patch Panel, Port 1: ") && n.ends_with("Receiver")).unwrap_or_default();
    h.t.click(&n);
    assert!(h.cables().contains(&"Rack/Switch:6 > Rack/Patch Panel:1".to_string()), "{:?}", h.cables());
}

#[test]
fn gear_is_added_and_named_here() {
    let mut p = plan();
    p["devices"].as_array_mut().unwrap().retain(|d| d["name"] == "Lamp");
    p.as_object_mut().unwrap().remove("cables");
    let mut h = House::with(p, 1300.0, 800.0);
    h.t.click("Network switch");
    h.t.h.run_steps(20);
    let d = h.device("Switch");
    assert_eq!((&d["driver"], &d["kind"], &d["room"]), (&json!("none"), &json!("network switch"), &json!("Rack")));
    h.sees("SW1 Switch");
    // It is the one that is picked: its model makes the guess better.
    h.write("Model", "AN-310-SW-16-POE");
    assert_eq!(h.device("Switch")["model"], "AN-310-SW-16-POE");
    h.sees("Switch, Port 16: free");
    h.write("Name", "Main Switch");
    h.t.h.run_steps(20);
    h.sees("Main Switch, Port 16: free");
    h.sees("Number of ports");
    for (n, name) in [("Patch panel", "Patch Panel"), ("WattBox", "WattBox"), ("Access point", "Access Point"), ("Modem", "Modem"), ("Router", "Router"), ("Power strip", "Power Strip"), ("Battery backup", "Battery Backup")] {
        h.t.click("Add");
        h.t.click(n);
        h.t.h.run_steps(20);
        assert_eq!(h.device(name)["driver"], "none");
        assert!(look(&h.kept())["ports"]["gear"].as_array().unwrap().iter().any(|g| g["name"] == name && g["role"] != ""), "{name} has a place here");
    }
}

#[test]
fn house_and_rack_know_the_way() {
    let mut p = with_panel();
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Rack/WattBox:3", "to": "Rack/Router", "kind": "power" }));
    p["devices"].as_array_mut().unwrap().retain(|d| d["name"] != "Patch Panel");
    p["cables"].as_array_mut().unwrap().retain(|c| !c.to_string().contains("Panel"));
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Rack/Switch:5", "to": "Kitchen/TV", "kind": "network" }));
    p["racks"] = json!([{ "name": "Main Rack", "room": "Rack", "spaces": 20, "gear": [{ "at": 20, "is": "patch panel" }, { "at": 18, "device": "Rack/Switch" }] }]);
    let mut h = House::with(p, 1500.0, 1000.0);
    h.t.click("House");
    h.t.click("Router");
    h.t.click("Outlet 3 of WattBox");
    h.t.h.run_steps(20);
    h.sees("Outlet 3 of WattBox");
    h.sees("Controls");
    // The part that is only drawn gets its ports where it stands.
    h.t.click("Blueprints");
    h.t.click("Rack");
    h.t.h.run_steps(20);
    h.t.click_nth("Patch panel", 1);
    h.t.click("Give it ports");
    h.t.h.run_steps(20);
    assert_eq!(h.kept()["racks"][0]["gear"][0], json!({ "at": 20, "device": "Rack/Patch Panel" }));
    assert_eq!(h.device("Patch Panel")["kind"], "patch panel");
    assert_eq!(h.next_undo(), "ports for the patch panel");
    h.t.click("Show its ports");
    h.t.h.run_steps(20);
    h.sees("Patch Panel, Port 24: free");
}

#[test]
fn many_ports_in_a_small_window() {
    let mut p = plan();
    p["devices"][2]["ports"] = json!([48, "SFP 1", "SFP 2", "SFP 3", "SFP 4"]);
    let mut h = House::with(p, 900.0, 560.0);
    h.sees("Switch, SFP 4: free");
    h.sees("Add");
    h.reach("Switch, Port 1: free");
    h.t.click("Switch, Port 1: free");
    h.types("office");
    h.t.key(Key::Enter);
    
    assert_eq!(h.cable("Office/Access Point")["from"], "Rack/Switch:1");
}

#[test]
fn what_nobody_finds_is_said_and_not_written() {
    let mut h = House::new();
    let was = h.kept();
    for (port, typed, why) in [
        ("Switch, Port 1: free", "router lan 9", "Router has no LAN 9. It has WAN, LAN 1, LAN 2, LAN 3, LAN 4."),
        ("Router, LAN 2: free", "switch 31", "Switch has no port 31. It has 24."),
        ("Switch, Port 1: free", "zzz", "Nothing in this plan is called \"zzz\"."),
        ("WattBox, Outlet 1: free", "wattbox", "WattBox cannot feed itself."),
        ("WattBox, Outlet 1: free", "router lan 2", "An outlet controls a whole device, not a port of it. Type only Router."),
        ("Router, WAN: free", "kitchen tv", "Kitchen TV gives no cable. This one comes from a modem, a router or a switch."),
    ] {
        h.t.click(port);
        h.types(typed);
        h.sees(why);
        h.t.key(Key::Enter);
        // Nothing was written, and the words are still there to be put right.
        assert_eq!(h.kept(), was, "{typed}");
        h.sees(why);
        for _ in 0..3 { h.t.key(Key::Escape) }
    }
    // Chosen with the arrow, it is written.
    h.t.click("Switch, Port 1: free");
    h.types("Fan");
    h.t.key(Key::ArrowDown);
    h.t.key(Key::Enter);
    assert_eq!(h.device("Switch")["labels"]["1"], "Fan");
}

#[test]
fn a_switch_with_fewer_ports_says_who_lost_his() {
    let mut p = plan();
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Rack/Switch:9", "to": "Rack/Receiver", "kind": "network", "label": "Amp" }));
    p["devices"][2]["labels"] = Value::Null;
    p["cables"][0]["to"] = json!("Rack/Switch:8");
    let mut h = House::with(p, 1500.0, 1200.0);
    h.t.click("SW1 Switch");
    h.write("Model", "AN-110-SW-8");
    h.t.h.run_steps(20);
    h.sees("Receiver is on port 9 of Switch, and it has only 8");
    // It waits at the left, and says where it was.
    let all: Vec<String> = { use egui_kittest::kittest::{NodeT, Queryable}; h.t.h.query_all_by_label("Rack Receiver").filter_map(|n| n.accesskit_node().description()).collect() };
    assert!(all.iter().any(|t| t == "was on port 9"), "{all:?}");
    h.t.click("Move to port 1");
    h.t.h.run_steps(20);
    let c = h.cable("Rack/Receiver");
    assert_eq!((&c["from"], &c["label"]), (&json!("Rack/Switch:1"), &json!("Amp")), "{:?}", h.t.names());
    assert!(!h.says("it has only 8"));
    h.undo();
    // The gear is still the one that is shown, with the way to unplug it.
    h.sees("Receiver is on port 9 of Switch, and it has only 8");
    h.t.click("Unplug");
    assert_eq!(h.cables().len(), 2);
    h.undo();
    // From the left onto a port, or where it goes best: the same cable, and never a second one.
    h.t.drag("Rack Receiver", "Switch, Port 3: free", 0.5);
    assert_eq!((h.cable("Rack/Receiver")["from"].clone(), h.cables().len()), (json!("Rack/Switch:3"), 3));
    h.undo();
    h.t.double_click("Rack Receiver");
    assert_eq!((h.cable("Rack/Receiver")["label"].clone(), h.cables().len()), (json!("Amp"), 3), "{:?}", h.cables());
}

#[test]
fn what_was_done_lies_over_no_port() {
    use egui_kittest::kittest::Queryable;
    let mut h = House::with(plan(), 1440.0, 700.0);
    h.t.click("Power");
    for (n, words) in [(1, "rou"), (2, "swi"), (3, "mod")] {
        if n == 1 { h.t.click("WattBox, Outlet 1: free") }
        h.types(words);
        h.t.key(Key::Enter);
        h.t.h.run_steps(20);
        let next = format!("WattBox, Outlet {}: free", n + 1);
        let port = h.t.h.get_by_label(&next).rect();
        let said = h.t.names().into_iter().find(|t| t.starts_with(&format!("Outlet {n} of WattBox controls"))).unwrap_or_else(|| panic!("{:?}", h.t.names()));
        let text = h.t.h.get_by_label(&said).rect();
        assert!(!port.intersects(text) && text.top() > port.bottom(), "{port:?} {text:?}");
    }
    h.t.click("Undo");
    assert_eq!(h.cables().len(), 4);
    assert!(!h.says("controls Modem"));
}

#[test]
fn the_head_stays_in_a_small_window() {
    let mut p = plan();
    p["devices"][2]["ports"] = json!(48);
    let mut h = House::with(p, 900.0, 560.0);
    assert!(!h.t.sees("SW1 Switch, whose ports are below"));
    h.reach("Switch, Port 40: free");
    h.sees("SW1 Switch, whose ports are below");
    h.t.click("SW1 Switch, whose ports are below");
    h.sees("Number of ports");
    // What waits is there again as soon as nothing is picked.
    h.t.click("Close this");
    h.sees("Office Access Point");
    h.sees("Fill it for me");
}

#[test]
fn the_map_goes_from_left_to_right() {
    use egui_kittest::kittest::Queryable;
    let mut p = plan();
    p["devices"].as_array_mut().unwrap().insert(0, json!({ "name": "Patch Panel", "room": "Rack", "driver": "none", "kind": "patch panel", "ports": 24 }));
    for cables in [json!([]), json!([{ "from": "Rack/Switch:1", "to": "Rack/Patch Panel:1", "kind": "network" }])] {
        p["cables"] = cables;
        let mut h = House::with(p.clone(), 1600.0, 1000.0);
        h.view("Map");
        let net = h.t.names().into_iter().find(|n| n == "Network" || n.starts_with("Network ")).unwrap();
        h.view(&net);
        h.t.h.run_steps(30);
        let at = ["Router: LAN 1", "Switch: Port 1", "Patch Panel: Port 1 out", "TV: Network port"].map(|n| h.t.h.query_all_by_label(n).next().unwrap_or_else(|| panic!("{n}: {:?}", h.t.names())).rect().center().x);
        assert!(at.windows(2).all(|w| w[0] + 40.0 < w[1]), "{at:?} {:?}", h.t.names());
    }
}

/// Nobody knows how many ports this model has: the maker's data sheet is one click away.
#[test]
fn a_guess_leads_to_the_guides() {
    let mut p = plan();
    p["devices"][2]["model"] = json!("XY-99");
    p["devices"][2]["maker"] = json!("Nobody");
    let mut h = House::with(p, 1500.0, 1000.0);
    h.t.click("SW1 Switch");
    h.t.click("Guides");
    assert!(h.t.world().sent.iter().any(|m| matches!(m, area::Msg::Other { to: "docs", what: "model", .. })));
}

/// What OvrC knows about the house beside the plan: what is the same, what is missing, and what the plan has another way.
#[test]
fn what_is_really_plugged_in_goes_into_the_plan() {
    let mut p = plan();
    p["devices"][3]["address"] = json!("192.0.2.40");
    let link = |id: &str, name: &str, on: &str, on_name: &str, cable: &str, socket: i64| json!({ "device": id, "name": name, "on": on, "on_name": on_name, "cable": cable, "socket": socket });
    let links = json!({ "known": true, "links": [link("tv", "Kitchen TV", "sw", "Switch", "network", 5), link("ap", "Access Point", "sw", "Switch", "network", 7), link("cam", "Front Camera", "sw", "Switch", "network", 9), link("rec", "Receiver", "wb", "Rack power", "power", 3)] });
    let mut h = House::told(p, 1500.0, 1000.0, move |r| r
        .on("ovrc", "house", |_| Ok(json!({ "signed_in": true, "found": { "location": "77" }, "devices": [{ "id": "sw", "name": "Switch" }, { "id": "wb", "name": "Rack power", "address": "192.0.2.40" }] })))
        .on("ovrc", "links", move |v| { assert_eq!(v["location"], "77"); Ok(links.clone()) })
        .on("ovrc", "ports", |_| Ok(json!({ "known": true, "ports": (1..=26).map(|n| json!({ "port": n })).collect::<Vec<_>>() })))
        .on("ovrc", "outlets", |_| Ok(json!({ "known": true, "outlets": [{ "outlet": 1, "name": "Outlet 1" }, { "outlet": 4, "name": "Lamp" }] }))));
    assert!(h.says("5 cables known in the house, 4 not like that in the plan."), "{:#?}", h.t.names());
    // The device was asked how many ports it has.
    h.t.click("SW1 Switch");
    h.sees("It has 26: take that");
    h.t.click("What is really plugged in...");
    assert!(h.says("The plan says the same") && h.says("Which device of the plan is it?"), "{:#?}", h.t.names());
    h.t.click("Port 7 of Switch into the plan");
    h.t.h.run_steps(20);
    assert_eq!(h.cables().last().unwrap(), "Rack/Switch:7 > Office/Access Point");
    // The rest that is free, one after the other: the outlet by its address, and the one that only has a name.
    h.t.click("Take all 2 that are free in the plan");
    h.t.h.run_steps(60);
    let c = h.cables();
    assert!(c.contains(&"Rack/WattBox:3 > Rack/Receiver".to_string()) && c.contains(&"Rack/WattBox:4 > Kitchen/Lamp".to_string()) && c.len() == 5, "{c:?}");
    h.undo();
    assert_eq!(h.cables().len(), 4);
}

/// The names of the plan go onto the WattBox and the switch: seen beside the old ones, asked once, and put back again.
#[test]
fn the_names_of_the_plan_are_written_to_the_gear() {
    let no = |code: &'static str, more: Value| area::AreaError::new(if code == "person_only" { 403 } else { 409 }, code, "Nothing was sent.").with_detail(more);
    let mut h = House::told(plan(), 1500.0, 1000.0, move |r| r
        .on("ovrc", "house", |_| Ok(json!({ "signed_in": true, "found": { "location": "77" }, "devices": [{ "id": "sw", "name": "Switch" }] })))
        .on("ovrc", "links", |_| Ok(json!({ "known": true, "links": [] })))
        .on("ovrc", "ports", |_| Ok(json!({ "known": true, "can_go_back": true, "ports": (1..=26).map(|n| json!({ "port": format!("lan-{n}"), "number": n, "name": if n == 5 { json!("Old TV") } else { Value::Null } })).collect::<Vec<_>>() })))
        .on("ovrc", "names_write", move |_| Err(no("person_only", Value::Null)))
        .on("ovrc", "names_network", move |_| Err(no("needs_yes", json!({ "ask": "q1", "says": "Write 1 name on \"Switch\"?", "warnings": [], "type": "Switch" }))))
        .on("ovrc", "ports_back", move |_| Err(no("needs_yes", json!({ "ask": "q2", "says": "Put the names back?", "warnings": [] }))))
        .on("ovrc", "answer", |_| Ok(json!({ "sent": true, "done": true, "says": "The names are there." }))));
    h.t.click("Write the names to the device...");
    h.sees("Port 5: Kitchen TV");
    h.sees("Now it is called Old TV");
    // The one that goes to the router is left alone.
    h.t.click("Port 24: Rack Router");
    h.t.click("Write 1 name...");
    let one = json!({ "device": "sw", "names": [{ "at": "lan-5", "name": "Kitchen TV" }] });
    assert_eq!((h.t.calls("ovrc", "names_write"), h.t.calls("ovrc", "names_network")), (vec![one.clone()], vec![one]), "the house needs a port of it: the way for a person");
    assert!(!h.t.asked("ovrc", "answer"), "nothing goes out before the yes");
    h.t.h.event(egui::Event::Text("switch".into()));
    h.t.settle();
    h.t.click("Write them");
    assert_eq!(h.t.calls("ovrc", "answer"), [json!({ "ask": "q1", "yes": true, "typed": "switch" })]);
    h.t.click("Write the names to the device...");
    h.t.click("Put the old names back...");
    h.t.click("Put them back");
    assert_eq!(h.t.calls("ovrc", "answer")[1], json!({ "ask": "q2", "yes": true }));
}
