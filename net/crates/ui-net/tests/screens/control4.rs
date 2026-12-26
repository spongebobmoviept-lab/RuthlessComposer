//! The Control4 page: controllers, the addresses of the project, announcements.
use crate::{Look, house};
use area::{AreaError, json};
use egui::Key;
use house::Start;

fn open(project: bool) -> Look { let mut l = Look::new(Start { project, ..Default::default() }); l.see("Front Gate"); l.page("Control4"); l }
fn addresses() -> Look { let mut l = open(true); l.see("Project addresses (2)"); l.press("Project addresses (2)"); l.see("Compared with the scan"); l }
fn show(l: &mut Look, filter: &str) -> Vec<String> { l.press(filter); let r = l.rows(); l.press(filter); r }

#[test]
fn can_i_reach_it() {
    let mut l = open(true);
    l.see("core3-000FFF100010");
    l.see("Connected now");
    assert_eq!(l.times("controller_check"), 0, "it asks only when told to");
    l.press_nth("Can I reach it?", 0);
    assert_eq!(l.last("controller_check"), json!({ "address": "10.77.0.10" }));
    for t in ["This is the main controller, and its Director answers.", "port 5021", "Needed for driver files, the phone app and touch screens.", "Checked just now"] { l.see(t) }
    l.press("Can I reach it?");
    l.see("Connect to the main one.");
    l.see("Closed: nothing runs there.");
    assert_eq!(l.find("Check again").len(), 2);
    // One that is not in the list. No answer is not the same as closed.
    assert!(l.find("Check")[0].off);
    l.write("Address of a controller", "10.77.0.99");
    l.key(Key::Enter);
    l.see("Controller at 10.77.0.99");
    l.see("Nothing answers at this address.");
    l.write("Address of a controller", "not an address");
    assert!(l.find("Check")[0].off);
}

/// Its answer comes where one can see it, also in a small window with other controllers.
#[test]
fn a_typed_address_is_answered_in_sight() {
    let mut l = Look::sized(Start { project: true, ..Default::default() }, 1100.0, 700.0, |r| r);
    l.page("Control4");
    for _ in 0..2 { l.press_nth("Can I reach it?", 0); }
    l.write("Address of a controller", "10.77.0.99");
    l.key(Key::Enter);
    l.see("Controller at 10.77.0.99");
    let p = l.painted().into_iter().find(|p| p.text == "Controller at 10.77.0.99").unwrap();
    assert!(p.room.contains_rect(p.rect), "{:?} in {:?}", p.rect, p.room);
}

#[test]
fn from_a_controller_to_other_pages() {
    let mut l = open(true);
    l.press_nth("Show it in the device list", 0);
    l.see("Your name for it");
    l.page("Control4");
    l.press("Find a free channel");
    l.see("Zigbee");
    l.page("Control4");
    l.press("Zigbee of this project");
    let sent = l.sent().join("\n");
    assert!(sent.contains("Show(\"tools\")") && sent.contains("tools.zigbee"), "{sent}");
}

#[test]
fn a_check_that_fails() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "controller_check", |_| Err(AreaError::new(403, "public_address", "Only a controller on a private network can be checked."))));
    l.see("Front Gate");
    l.page("Control4");
    l.write("Address of a controller", "192.0.2.9");
    l.press("Check");
    l.see("Only a controller on a private network can be checked.");
}

#[test]
fn no_controller_yet() {
    let mut l = Look::new(Start { scanned: false, ..Default::default() });
    l.page("Control4");
    l.see("No controller was found yet");
    l.press("Scan the network");
    l.until("the scan begins", |l| l.times("scan_start") == 1);
    assert_eq!(l.last("scan_start")["ranges"], "10.77.0.0/24");
}

#[test]
fn every_address_of_the_project() {
    let mut l = addresses();
    assert_eq!(show(&mut l, "At another address"), ["Equipment Rack › File Storage"]);
    assert_eq!(show(&mut l, "Another device there"), ["Patio › Patio Speaker"]);
    assert_eq!(show(&mut l, "No answer"), ["Outside › Pool Camera", "Office › Office Printer"]);
    let same = show(&mut l, "As in the project");
    assert!(same.contains(&"Outside › Front Gate Camera".to_string()) && same.contains(&"Kitchen › Kitchen Speaker".to_string()), "{same:?}");
    let none = show(&mut l, "No address yet");
    assert!(none.contains(&"Primary Bedroom › Bedroom TV".to_string()), "{none:?}");
    // Nothing was heard of it, and that is not "gone".
    assert!(show(&mut l, "Not known").contains(&"Family Room › Media Player".to_string()));
}

#[test]
fn update_one_address() {
    let mut l = addresses();
    l.pick("Equipment Rack › File Storage");
    l.press("Update to 10.77.0.42...");
    l.see("The project still has 10.77.0.142.");
    l.press("Update");
    l.see("File Storage now has the address 10.77.0.42");
    l.see("Project addresses (1)");
    l.undo();
    l.see("Project addresses (2)");
    // The same from the menu of the row. It is the upper one: the button stands in the details.
    let row = l.row("Equipment Rack › File Storage");
    l.hit(&row, egui::PointerButton::Secondary);
    let item = l.find("Update to 10.77.0.42...").into_iter().find(|t| t.role == egui::accesskit::Role::MenuItem).unwrap();
    l.hit(&item, egui::PointerButton::Primary);
    l.see("Update the address?");
    l.press("Cancel");
    l.not("Update the address?");
}

#[test]
fn update_many_at_once() {
    let mut l = two_moved();
    l.press("Update 2 addresses...");
    l.see("Update 2 addresses?");
    l.see("Kitchen › Kitchen Speaker: 10.77.0.30 to 10.77.0.130");
    l.press("Update all");
    l.see("2 addresses updated in the project");
    let to: Vec<_> = l.t.calls("connections", "network_set").iter().map(|a| (a["device"].as_i64().unwrap(), a["address"].as_str().unwrap().to_string())).collect();
    assert_eq!(to, [(102, "10.77.0.130".into()), (106, "10.77.0.42".into())]);
    // One undo takes both back, the last one first.
    l.undo();
    let back: Vec<_> = l.t.calls("connections", "network_set").iter().skip(2).map(|a| a["address"].as_str().unwrap().to_string()).collect();
    assert_eq!(back, ["10.77.0.142", "10.77.0.30"]);
}
fn two_moved() -> Look {
    let mut l = Look::with(Start { project: true, ..Default::default() }, |r| {
        r.on("net", "project_check", |_| Ok(json!({ "project": "Demo Project", "job": "Example House", "scanned": house::now(), "count": { "moved": 2 }, "lines": [
            { "name": "Kitchen › Kitchen Speaker", "address": "10.77.0.30", "device_id": 102, "binding_id": 6001, "result": "moved", "now": "10.77.0.130", "why": "Its MAC address is known", "maybe": [] },
            { "name": "Equipment Rack › File Storage", "address": "10.77.0.142", "device_id": 106, "binding_id": 6001, "result": "moved", "now": "10.77.0.42", "maybe": [] }] })))
    });
    l.page("Control4");
    l.press("Project addresses (2)");
    l
}
#[test]
fn some_of_many_are_refused() {
    let mut l = Look::with(Start { project: true, ..Default::default() }, |r| {
        r.on("net", "project_check", |_| Ok(json!({ "lines": [
            { "name": "Kitchen › Kitchen Speaker", "address": "10.77.0.30", "device_id": 102, "binding_id": 6001, "result": "moved", "now": "10.77.0.130", "maybe": [] },
            { "name": "Equipment Rack › File Storage", "address": "10.77.0.142", "device_id": 106, "binding_id": 6001, "result": "moved", "now": "10.77.0.42", "maybe": [] }] })))
            .on("connections", "network_set", |a| if a["device"] == 102 { Err(AreaError::new(502, "not_confirmed", "The controller kept the old address")) } else { Ok(json!({ "set": true, "undo": [] })) })
    });
    l.page("Control4");
    l.press("Project addresses (2)");
    l.press("Update 2 addresses...");
    l.press("Update all");
    l.see("1 address updated in the project");
    l.see("Kitchen Speaker: The controller kept the old address");
}

#[test]
fn another_device_at_its_address() {
    let mut l = addresses();
    l.pick("Patio › Patio Speaker");
    l.see("Theater Apple TV");
    l.press("Show in the device list");
    l.see("The project looks for Patio › Patio Speaker at this address, but this is another device.");
    l.page("Control4");
    l.pick("Patio › Patio Speaker");
    // It was replaced on site: then it is right, and stays so.
    l.press("It was replaced, this is right");
    assert_eq!(l.last("project_accept"), json!({ "device_id": 108, "binding_id": 6001, "address": "10.77.0.31" }));
    l.see("Project addresses (1)");
}

#[test]
fn an_empty_place_gets_its_device() {
    let mut l = addresses();
    l.pick("Primary Bedroom › Bedroom TV");
    l.press("Use Bedroom TV, 10.77.0.34");
    l.see("Bedroom TV is now Bedroom TV");
    let set = l.t.calls("connections", "network_set").pop().unwrap();
    assert_eq!((set["address"].as_str(), set["type"].as_i64()), (Some("example-tv-43"), Some(1)));
    l.pick("Office › Office Printer");
    l.press("Show in Connections");
    let sent = l.sent().join("\n");
    assert!(sent.contains("Show(\"connections\")") && sent.contains("107"), "{sent}");
}

#[test]
fn without_a_project_or_a_scan() {
    let mut l = open(false);
    l.press("Project addresses");
    l.see("No project is open");
    let mut l = Look::new(Start { scanned: false, project: true, ..Default::default() });
    l.page("Control4");
    l.press("Project addresses");
    l.see("The network was not scanned yet");
    l.press("Scan the network");
    l.until("the scan begins", |l| l.times("scan_start") == 1);
    assert_eq!(l.last("scan_start")["ranges"], "10.77.0.0/24");
    let mut l = Look::new(Start { project: true, other: true, ..Default::default() });
    l.page("Control4");
    l.press("Project addresses");
    l.see("which belongs to the project \"Another House\"");
    l.press("Choose another job");
    l.page("Control4");
    l.press("It is the same house");
    l.see("Compared with the scan");
}

#[test]
fn the_project_cannot_be_compared() {
    let mut l = Look::with(Start { project: true, ..Default::default() }, |r| r.on("connections", "network", |_| Err(AreaError::new(504, "timeout", "The controller did not answer"))));
    l.page("Control4");
    l.press("Project addresses");
    l.see("The project could not be compared");
    let n = l.t.calls("connections", "network").len();
    l.press("Try again");
    l.until("it reads the project again", |l| l.t.calls("connections", "network").len() > n);
}

#[test]
fn announcements() {
    let mut l = open(false);
    assert_eq!(l.times("announcements"), 0, "it listens only when somebody looks");
    l.press("Announcements");
    l.see("Listening since");
    assert_eq!(l.last("announcements"), json!({ "on": true }));
    let all = l.rows().len();
    l.press("Bonjour");
    let bonjour = l.rows().len();
    assert!(bonjour > 0 && bonjour < all);
    // "Control4" is a page as well: the one in the bar.
    l.press_nth("Control4", 1);
    assert!(!l.rows().is_empty() && l.rows().len() < all);
    l.press("All");
    l.press("Ask everyone to answer");
    assert_eq!(l.last("announcements"), json!({ "on": true, "search": true }));
    // One message, in full.
    let row = l.rows()[0].clone();
    l.pick(&row);
    l.see("The message");
    l.press("Close the details");
    l.press("Stop");
    l.see("Not listening now");
    assert_eq!(l.last("announcements"), json!({ "on": false }));
    l.press("Listen");
    l.see("Listening since");
}

#[test]
fn announcements_in_order_beside_the_details() {
    let mut l = Look::sized(Start { project: true, ..Default::default() }, 1366.0, 768.0, |r| r);
    l.page("Control4");
    l.press("Announcements");
    l.see("Listening since");
    l.head("By");
    let by_way = l.rows();
    let first = l.things().into_iter().find(|t| t.role == crate::Role::Row).unwrap();
    l.hit(&first, egui::PointerButton::Primary);
    l.see("Close the details");
    assert_eq!(l.rows(), by_way);
}

#[test]
fn a_button_pressed_on_a_device() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "announcements", |_| Ok(json!({ "on": true, "since": house::now(), "notes": ["Bonjour cannot be heard: another program has its port."], "said": [{ "id": 1, "at": house::now() - 2000, "times": 1, "how": "sddp", "what": "identify", "ip": "10.77.0.12", "name": "amp-000FFF100012", "kind": "example:amplifier", "model": "AMP-8" }] }))));
    l.see("Front Gate");
    l.page("Control4");
    l.press("Announcements");
    l.see("The identify button was pressed at");
    l.see("on amp-000FFF100012 (10.77.0.12)");
    l.see("Button pressed");
    l.see("Bonjour cannot be heard: another program has its port.");
    let row = l.rows()[0].clone();
    l.pick(&row);
    l.press("Show in the device list");
    l.see("Your name for it");
}

#[test]
fn it_cannot_listen() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "announcements", |_| Err(AreaError::new(502, "listen", "No network card can listen"))));
    l.page("Control4");
    l.press("Announcements");
    l.see("It cannot listen");
    let n = l.times("announcements");
    l.press("Try again");
    l.until("it tries again", |l| l.times("announcements") > n);
}

#[test]
fn a_check_belongs_to_its_house() {
    let mut l = Look::new(Start::default());
    l.see("Front Gate");
    l.page("Control4");
    l.press_nth("Can I reach it?", 0);
    l.see("This is the main controller, and its Director answers.");
    for (from, to) in [("Example House", "Lake House"), ("Lake House", "Example House")] { l.page("Devices"); l.press(from); l.press(to); l.until("the other list", |l| l.has(to) && !l.has(from)); }
    l.page("Control4");
    l.see("Can I reach it?");
    assert!(!l.has("This is the main controller, and its Director answers."));
}

#[test]
fn a_smaller_window_while_it_is_sorted() {
    let mut l = addresses();
    let last = "What is there";
    l.head(last);
    l.size(808.0, 500.0);
    // This column has no room any more. The others stay, in the usual order.
    assert!(!l.titles().contains(&last.to_string()), "{:?}", l.titles());
    assert!(l.rows().contains(&"Equipment Rack › Controller".to_string()));
    l.head("This computer finds");
    let sorted = l.rows();
    assert!(sorted.len() > 4 && sorted != { l.head("Device in the project"); l.rows() });
    l.head("This computer finds");
    l.size(1280.0, 800.0);
    assert!(l.titles().contains(&last.to_string()));
    assert_eq!(l.rows()[..sorted.len()], sorted[..], "it is still sorted by what is there now");
}
#[test]
fn filters_without_room_are_in_a_menu() {
    let mut l = addresses();
    l.size(808.0, 500.0);
    let name = "Not known";
    assert!(l.find(name).is_empty(), "it has room, so this proves nothing");
    l.more();
    l.press(name);
    // The one in use is in sight, and takes itself away again.
    assert_eq!(l.rows(), ["Family Room › Media Player"]);
    l.press(name);
    assert!(l.rows().len() > 4 && l.find(name).is_empty());
}

/// A controller that was found is one click away from being open.
#[test]
fn connect_to_a_found_controller() {
    // The program itself opens it: with the question whether the open one can be left, and with this address filled in.
    let to = |l: &mut Look| l.t.world().sent.iter().find_map(|m| match m { area::Msg::Other { to: "shell", what: "connect", data } => data["address"].as_str().map(str::to_string), _ => None });
    let mut l = Look::new(Start::default());
    l.page("Control4");
    l.press_nth("Connect", 0);
    let at = to(&mut l).expect("the program is asked to open it");
    assert!(["10.77.0.10", "10.77.0.13"].contains(&at.as_str()), "{at}");
    let mut l = Look::new(Start { project: true, ..Default::default() });
    l.page("Control4");
    l.press("Connect");
    assert!(to(&mut l).is_some() && !l.t.asked("shell", "connect"));
}

/// "What answers there?" of the start page.
#[test]
fn another_page_asks_what_answers() {
    let mut l = Look::new(Start::default());
    l.mail("reach", json!({ "address": "10.77.0.99" }));
    l.see("Controller at 10.77.0.99");
    assert_eq!(l.last("controller_check"), json!({ "address": "10.77.0.99" }));
}

/// Control4 says offline, the network says it is there: both stand side by side.
#[test]
fn what_control4_says_beside_what_is_found() {
    let mut l = Look::with(Start { project: true, ..Default::default() }, |r| house::with_offline(r, "Front Gate Camera"));
    l.see("Outside › Front Gate Camera");
    l.press("Control4 lost it, but it answers here");
    assert_eq!(l.rows(), ["Front Gate"]);
    l.pick("Front Gate");
    l.see("Control4 says: offline. This computer: it answers.");
    l.see("Control4 lost it, but it answers on the network.");
    l.page("Control4");
    l.press("Project addresses (2)");
    assert!(l.titles().contains(&"Control4 says".to_string()) && l.titles().contains(&"This computer finds".to_string()), "{:?}", l.titles());
    l.press("Control4 lost it, but it answers here");
    assert_eq!(l.rows(), ["Outside › Front Gate Camera"]);
    l.pick("Outside › Front Gate Camera");
    l.press("Watch it with ping");
    assert_eq!(l.last("watch_start")["targets"], json!(["10.77.0.20"]));
}
