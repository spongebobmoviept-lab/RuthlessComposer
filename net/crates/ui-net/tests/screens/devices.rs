//! Devices: the list, filters, scans, details, jobs, comparisons, export, and the open project.
use crate::{Look, house};
use area::{AreaError, Value, json};
use egui::Key;
use house::{Start, now};

fn open() -> Look { let mut l = Look::new(Start::default()); l.see("Front Gate"); l }
fn with_project() -> Look { let mut l = Look::new(Start { project: true, ..Default::default() }); l.see("Outside › Front Gate Camera"); l }
/// The engine tells how the scan is doing.
fn progress(l: &mut Look, status: Value) { let seq = 1 + l.numbers; l.tell("net.devices", json!({ "seq": seq, "changed": [], "removed": [], "status": status })) }

#[test]
fn first_look() {
    let mut l = Look::new(Start { scanned: false, ..Default::default() });
    l.see("Find everything on the network");
    l.see("Use one job for each house");
    assert!(l.rows().is_empty());
    l.press("Scan 10.77.0.0/24");
    assert_eq!(l.last("scan_start"), json!({ "ranges": "10.77.0.0/24", "mode": "normal" }));
}

#[test]
fn not_on_a_network() {
    let mut l = Look::with(Start { scanned: false, ..Default::default() }, |r| r.on("net", "networks", |_| Ok(json!({ "computer": "laptop", "networks": [] }))));
    l.see("This computer is not on a network");
    assert!(l.find("Scan")[0].off, "there is nothing to scan");
}

#[test]
fn filters_show_what_they_say() {
    let mut l = open();
    assert!(l.rows().len() > 20);
    l.press("New"); assert_eq!(l.rows(), ["Theater Apple TV", "Family Room Roku"]);
    l.press("Changed"); assert_eq!(l.rows(), ["STORAGE"]);
    l.press("Gone"); assert_eq!(l.rows(), ["Patio", "Office LaserJet"]);
    l.press("Address problems"); assert_eq!(l.rows(), ["bridge", "Bedroom TV", "dimmer-000FFF100099", "CAM-2MP"]);
    // A second click takes the filter away again.
    l.press("Address problems"); assert!(l.rows().len() > 20);
    l.press("Camera"); assert_eq!(l.rows(), ["Front Gate", "Driveway", "Pool", "CAM-2MP"]);
    l.press("Camera");
    // The kinds that have no room are in a menu; the one that was picked then stands in front.
    let more = l.things().into_iter().find(|t| t.name.ends_with(" more")).expect("not every kind fits").name;
    l.press(&more);
    l.press("Printer");
    assert_eq!(l.rows(), ["Office LaserJet"]);
    assert_eq!(l.find("Printer").len(), 1);
    l.press("Printer");
    l.write("Search name, address, service", "sonos"); assert_eq!(l.rows(), ["Kitchen", "Patio"]);
    l.write("Search name, address, service", "BC:AD:28:10:00:21"); assert_eq!(l.rows(), ["Driveway"], "also by MAC address");
    l.write("Search name, address, service", "nothing like this"); l.see("Nothing matches \"nothing like this\"");
    l.write("Search name, address, service", ""); assert!(l.rows().len() > 20);
}

/// Every device says what answers on it, in words, also with the details open and next to a project.
#[test]
fn what_answers_is_in_the_list() {
    let mut l = open();
    assert!(l.titles().iter().any(|t| t == "Services"));
    l.see("Web, Files");
    l.press("SSH");
    assert_eq!(l.rows(), ["Example Gateway", "rack-switch", "core3-000FFF100010"]);
    l.press("A web page");
    assert!(l.rows().len() > 8 && l.rows().contains(&"STORAGE".to_string()));
    l.press("A web page");
    assert!(l.rows().len() > 20);
    // Words and ports are searched. ":22" is the port, and not every address with 22 in it.
    let mut finds = |what: &str| { l.write("Search name, address, service", what); l.rows() };
    assert_eq!(finds("port 22"), ["Example Gateway", "rack-switch", "core3-000FFF100010"]);
    assert_eq!(finds(":3389"), ["RACK-PC"]);
    assert_eq!(finds("airplay"), ["Theater Apple TV", "Patio"]);
    assert_eq!(finds("rtsp"), ["Front Gate", "Driveway", "Pool", "NVR 16 channel", "CAM-2MP"]);
    finds("");
    l.pick("STORAGE");
    l.see("What answers on it");
    assert!(l.titles().iter().any(|t| t == "Services"), "{:?}", l.titles());
    let mut l = with_project();
    assert!(l.titles().iter().any(|t| t == "Services"));
    l.pick("RACK-PC");
    l.see("What answers on it");
    assert!(l.titles().iter().any(|t| t == "Services"), "{:?}", l.titles());
}

/// The details stand for a row: without the row they go.
#[test]
fn details_close_with_their_row() {
    let mut l = open();
    l.pick("Kitchen");
    l.see("Your name for it");
    l.write("Search name, address, service", "gate");
    l.not("Your name for it");
}

/// What can be opened has its button, at the port where it is.
#[test]
fn a_port_can_be_opened() {
    let mut l = Look::with(Start::default(), |r| r);
    l.pick("STORAGE");
    l.press("Open https://10.77.0.42/");
    assert_eq!(l.opened.last().unwrap(), "https://10.77.0.42/");
    l.press("Copy 10.77.0.42:445");
    assert_eq!(l.copied.last().unwrap(), "10.77.0.42:445");
    l.pick("Front Gate");
    l.press("Test the video on port 554");
    assert_eq!(l.last("stream_test")["url"], "rtsp://10.77.0.20:554/");
    l.see("The camera and its video address work");
    l.pick("core3-000FFF100010");
    l.press("Terminal (SSH) on port 22");
    l.see("User name");
    assert_eq!(l.find("Address")[0].value, "10.77.0.10");
}

#[test]
fn the_ports_of_one_device() {
    let mut l = open();
    l.pick("core3-000FFF100010");
    l.press("Check its ports");
    l.press("71 known ones");
    assert_eq!(l.last("port_check"), json!({ "address": "10.77.0.10", "ports": "more" }));
    let mut s = house::ok("port_check", "");
    (s["running"], s["done"]) = (json!(true), json!(30));
    l.tell("net.ports", s.clone());
    l.see("30 of 71 ports, 3 open");
    l.tell("net.ports", house::ok("port_check", ""));
    l.see("Checked 71 ports: 3 open");
    l.write("Ports to check", "80, 90000");
    l.key(Key::Enter);
    l.see("\"90000\" is not a port");
    assert_eq!(l.times("port_check"), 1, "nothing was asked");
    l.write("Ports to check", "80, 8000-8100");
    l.key(Key::Enter);
    assert_eq!(l.last("port_check")["ports"], "80, 8000-8100");
}

/// Every network that is known, to tick, or all of them.
#[test]
fn choosing_networks() {
    let mut l = open();
    l.see("Not scanned yet: 10.88.0.0/24");
    l.press("Networks");
    l.see("Networks to scan");
    l.see("You added it. Behind the router");
    l.see("Behind a router only ping and open ports work");
    l.press("All of them (2)");
    l.press("Scan 2 networks, 508 addresses");
    assert_eq!(l.last("scan_start"), json!({ "ranges": "10.77.0.0/24, 10.88.0.0/24", "mode": "normal" }));
    l.not("Networks to scan");
    // One more by hand, and what the router says.
    l.press("Networks");
    l.write("Another network, like 192.168.2.0/24", "8.8.8.0/24");
    l.press("Add");
    l.see("Only private networks can be scanned");
    l.write("Another network, like 192.168.2.0/24", "10.99.0.0/24");
    l.press("Add");
    l.see("Scan 3 networks, 762 addresses");
    l.press("Look for more");
    l.see("1 new. Tick what you want to scan.");
    l.press("10.66.0.0/24");
    l.see("Scan 4 networks, 1016 addresses");
    l.press("Take 10.99.0.0/24 off this list");
    l.see("Scan 3 networks, 762 addresses");
    l.key(Key::Escape);
    // From the line above the list, only what was missed.
    l.press("Scan them");
    assert_eq!(l.last("scan_start")["ranges"], "10.88.0.0/24, 10.66.0.0/24");
    l.press("Not now");
    l.not("Not scanned yet: 10.88");
}

/// After the first whole scan the router is asked once for its other networks, without a button.
#[test]
fn the_first_scan_looks_for_other_networks() {
    let mut l = open();
    let scan = |l: &mut Look, stopped: bool| for running in [true, false] {
        let seq = l.numbers + 1;
        l.tell("net.devices", json!({ "seq": seq, "changed": [], "removed": [], "status": { "running": running, "stopped": stopped && !running, "ended": now() } }));
    };
    scan(&mut l, true);
    assert_eq!(l.times("networks_find"), 0, "it was stopped, so he wants quiet");
    scan(&mut l, false);
    l.see("Not scanned yet: 10.88.0.0/24 and 10.66.0.0/24");
    scan(&mut l, false);
    assert_eq!(l.times("networks_find"), 1);
}

/// A mistake in the range is said once, under the field, and goes when it is corrected.
#[test]
fn a_wrong_range() {
    let mut l = open();
    for _ in 0..3 { l.write("Range, like 192.168.1.0/24", "10.77.0.300"); l.key(Key::Enter); }
    assert_eq!(l.times("scan_start"), 0);
    let red: Vec<_> = l.painted().into_iter().filter(|p| p.text.contains("10.77.0.300") && p.text.len() > 20).collect();
    assert_eq!(red.len(), 1, "{red:?}");
    l.write("Range, like 192.168.1.0/24", "10.77.0.30");
    l.not(&red[0].text);
}

/// Another scan runs already, from another window: nothing is stopped without a question.
#[test]
fn a_second_scan_asks() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "scan_start", |a| if a["instead"] == true { Ok(json!({ "ranges": "10.77.0.0/24", "addresses": 254 })) } else { Err(AreaError::new(409, "scan_running", "A scan of 10.77.0.0/24 is running.").with_detail(json!({ "confirm": "instead" }))) }));
    l.see("Front Gate");
    l.press("Scan");
    l.see("A scan of 10.77.0.0/24 is running.");
    l.press("Stop it and start this one");
    assert_eq!(l.last("scan_start")["instead"], true);
}

/// The details take room from the table, so some columns go. What was sorted and searched by them stays.
#[test]
fn the_order_stays_when_the_details_open() {
    let mut l = with_project();
    let by_address = l.rows();
    l.head("Kind");
    let by_kind = l.rows();
    assert_ne!(by_kind, by_address);
    l.pick("Kitchen");
    l.see("Sonos One");
    assert_eq!(l.rows(), by_kind);
    l.write("Search name, address, service", "sonos"); assert_eq!(l.rows(), ["Kitchen", "Patio"], "the maker has no column now, but it is still searched");
    l.write("Search name, address, service", "BC:AD:28:10:00:21"); assert_eq!(l.rows(), ["Driveway"]);
    l.not("Your name for it");
    l.write("Search name, address, service", "");
    assert_eq!(l.rows(), by_kind);
    // A third click on the title puts the order back.
    l.head("Kind"); assert_ne!(l.rows(), by_kind);
    l.head("Kind"); assert_eq!(l.rows(), by_address);
    // The fastest first: "<0.1 ms" is less than "0.1 ms". What has no time comes last.
    l.head("Answer");
    let times: Vec<String> = l.painted().into_iter().map(|p| p.text).filter(|t| t.ends_with(" ms")).collect();
    let fast = times.iter().filter(|t| *t == "<0.1 ms").count();
    assert!(fast > 0 && times[..fast].iter().all(|t| t == "<0.1 ms") && times[fast] == "0.1 ms", "{times:?}");
    let last: Vec<String> = l.rows().split_off(times.len());
    assert!(!last.is_empty() && last.iter().all(|r| ["Patio", "Office LaserJet", "dimmer-000FFF100099", "CAM-2MP"].contains(&r.as_str())), "{last:?}");
}

#[test]
fn starting_a_scan() {
    let mut l = open();
    l.press("Deep");
    l.write("Range, like 192.168.1.0/24", "10.77.0.1-40");
    l.key(Key::Enter);
    assert_eq!(l.last("scan_start"), json!({ "ranges": "10.77.0.1-40", "mode": "deep" }));
    // One of the known networks, by its tick.
    l.press("Networks");
    l.press("10.77.0.1-40");
    l.press("10.77.0.0/24");
    l.key(Key::Escape);
    l.press("Ping only");
    l.press("Scan");
    assert_eq!(l.last("scan_start"), json!({ "ranges": "10.77.0.0/24", "mode": "ping" }));
    // Without a range there is nothing to do.
    l.write("Range, like 192.168.1.0/24", "");
    assert!(l.find("Scan")[0].off);
}

#[test]
fn a_network_that_is_not_here() {
    let mut l = open();
    l.write("Range, like 192.168.1.0/24", "172.20.5.0/24");
    l.press("Scan");
    l.see("Scan another network");
    l.press("Cancel");
    assert_eq!(l.times("scan_start"), 1, "no is no");
    l.press("Scan");
    l.see("Scan another network");
    // The question covers the page: the button in it is the lower one.
    l.press_nth("Scan", 1);
    assert_eq!(l.last("scan_start")["allow_outside"], true);
    l.not("Scan another network");
    // The internet is not scanned, whatever is answered.
    l.write("Range, like 192.168.1.0/24", "192.0.2.0/24");
    l.press("Scan");
    l.see("Only private networks can be scanned");
    assert_eq!(l.find("Scan").len(), 1, "that is no question");
    assert_eq!(l.times("scan_start"), 3, "and nobody was asked");
}

#[test]
fn while_it_scans() {
    let mut l = open();
    let status = |more: Value| { let mut s = json!({ "running": true, "stopped": false, "ranges": "10.77.0.0/24", "mode": "normal", "started": now() - 3000, "ended": 0, "done": 40, "total": 254, "sources": [] }); s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); s };
    let first = l.numbers;
    progress(&mut l, status(json!({})));
    l.see("40 of 254 addresses");
    assert!(l.find("Scan").is_empty());
    progress(&mut l, status(json!({ "done": 254 })));
    l.see("Looking closer");
    // Another job cannot be opened meanwhile.
    l.press("Example House");
    assert!(l.find("Lake House")[0].off);
    l.key(Key::Escape);
    l.press("Stop");
    assert_eq!(l.times("scan_stop"), 1);
    // The list was read again, and its messages are counted from there.
    l.numbers = first;
    progress(&mut l, status(json!({ "running": false, "stopped": true, "ended": now() })));
    l.see("so what is missing is not known");
    // What it could not look at is said in words, once.
    let note = "Two devices with one address cannot be found without the right to use the network card itself.";
    progress(&mut l, status(json!({ "running": false, "ended": now(), "sources": [{ "key": "arp", "label": "Neighbours (ARP)", "state": "done", "found": 20, "note": note }, { "key": "x", "label": "Other", "state": "off", "found": 0, "note": note }] })));
    l.see(note);
    assert_eq!(l.painted().iter().filter(|p| p.text == note).count(), 1);
    // The most important one stands there, the others are one click away.
    progress(&mut l, status(json!({ "running": false, "ended": now(), "notes": ["10.88.0.0/24 is behind the router.", "The router answers on port 53."] })));
    l.see("10.88.0.0/24 is behind the router.");
    assert!(!l.has("The router answers on port 53."));
    l.press("1 more about this scan");
    l.see("The router answers on port 53.");
}

#[test]
fn a_missed_event_reads_the_list_again() {
    let mut l = open();
    let before = l.times("devices");
    let seq = l.numbers + 7;
    l.tell("net.devices", json!({ "seq": seq, "changed": [], "removed": [], "status": {} }));
    l.until("the list is read again", |l| l.times("devices") > before);
}

#[test]
fn everything_about_one_device() {
    let mut l = open();
    l.pick("Front Gate");
    for t in ["Hikvision CAM-4K", "BC:AD:28:10:00:20", "Reached over", "What answers on it", "Hikvision", "8000"] { l.see(t) }
    // Before a message can stand over it.
    l.press("Who said what");
    l.see("Hide who said what");
    l.write("Your name for it", "Gate, left");
    l.key(Key::Enter);
    l.see("Saved");
    l.row("Gate, left");
    l.write("Note", "Behind the hedge");
    l.key(Key::Enter);
    assert_eq!(l.last("device_set")["note"], "Behind the hedge");
    l.take("kind", "Door station");
    l.see("Door station, seen");
    l.press("Close the details");
    l.not("Your name for it");
    l.pick("Gate, left");
    l.see("Behind the hedge");
    // Problems and changes stand on top.
    l.pick("bridge"); l.see("Two devices use this address");
    l.pick("STORAGE"); l.see("Address was 10.77.0.142");
    l.pick("Office LaserJet"); l.see("Did not answer. Last seen yesterday");
    l.pick("laptop"); assert!(l.find("Always give it this address...").is_empty());
}

/// Nobody presses Enter after a name. They go on with the next device, or to another page.
#[test]
fn a_typed_name_is_never_lost() {
    let mut l = open();
    let named = |l: &mut Look| l.t.calls("net", "device_set").iter().filter_map(|a| a["name"].as_str().or(a["note"].as_str()).map(String::from)).collect::<Vec<_>>();
    // The next device.
    l.pick("Kitchen");
    l.write("Your name for it", "Kitchen speaker");
    l.pick("Front Gate");
    l.row("Kitchen speaker");
    l.see("Saved");
    assert!(l.find("Your name for it")[0].value.is_empty(), "this one has no name yet");
    // Another page.
    l.write("Note", "Behind the hedge");
    l.page("Speed");
    l.until("it is saved", |l| named(l).last().is_some_and(|n| n == "Behind the hedge"));
    l.page("Devices");
    l.until("the note is there", |l| l.find("Note")[0].value == "Behind the hedge");
    // A filter that takes the device out of the list.
    l.write("Your name for it", "Gate");
    l.press("New");
    l.press("All");
    l.row("Gate");
    // And without going anywhere: after a short rest.
    l.pick("Kitchen speaker");
    l.write("Your name for it", "Speaker");
    std::thread::sleep(std::time::Duration::from_millis(700));
    l.settle();
    l.row("Speaker");
    assert_eq!(named(&mut l), ["Kitchen speaker", "Behind the hedge", "Gate", "Speaker"], "each once");
}

/// Every job counts its devices from one, so two houses have the same numbers.
#[test]
fn the_details_belong_to_one_job() {
    let mut l = open();
    let go = |l: &mut Look, from: &str, to: &str| { l.press(from); l.press(to); l.until("the other list", |l| l.has(to) && !l.has(from)) };
    // The names of the numbers 1 to 3.
    let three = |l: &Look| { let mut all: Vec<c4_area_net::Device> = l.devices().into_iter().map(|d| serde_json::from_value(d).unwrap()).collect(); all.sort_by_key(|d| d.id); all[..3].iter().map(|d| (d.id, d.label())).collect::<Vec<_>>() };
    let first = three(&l);
    go(&mut l, "Example House", "Lake House");
    let other = three(&l);
    go(&mut l, "Lake House", "Example House");
    for ((n, a), (m, b)) in first.iter().zip(&other) {
        assert_eq!(n, m);
        l.pick(a);
        l.write("Note", "Of the first house");
        go(&mut l, "Example House", "Lake House");
        l.pick(b);
        assert!(l.find("Note")[0].value.is_empty(), "{b} has the note of {a}, which is in another house");
        go(&mut l, "Lake House", "Example House");
    }
}

#[test]
fn click_to_copy() {
    let mut l = open();
    l.pick("Kitchen");
    let t = l.things().into_iter().find(|t| t.value == "48:A6:B8:10:00:30").expect("the MAC address in the details");
    l.click_at(t.rect.center(), egui::PointerButton::Primary);
    assert_eq!(l.copied, ["48:A6:B8:10:00:30"]);
    l.choose("Kitchen", "Copy the address");
    assert_eq!(l.copied[1], "10.77.0.30");
    l.see("Copied 10.77.0.30");
    l.choose("Kitchen", "Copy the MAC address");
    assert_eq!(l.copied[2], "48:A6:B8:10:00:30");
}

#[test]
fn the_menu_leads_to_the_other_pages() {
    let mut l = open();
    l.choose("core3-000FFF100010", "Watch it with ping");
    l.see("Average");
    assert_eq!(l.last("watch_start"), json!({ "targets": ["10.77.0.10"] }));
    l.page("Devices");
    l.choose("core3-000FFF100010", "Find the route to it");
    assert_eq!(l.last("trace")["target"], "10.77.0.10");
    l.see("It arrives after 4 steps");
    l.page("Devices");
    l.choose("RACK-PC", "Speed test to it");
    l.see("How fast is the way to another computer?");
    assert_eq!(l.find("Address of the other computer")[0].value, "10.77.0.40");
    l.page("Devices");
    l.choose("rack-switch", "Terminal (SSH)");
    l.see("New terminal");
    assert_eq!(l.find("Address")[0].value, "10.77.0.2");
    l.page("Devices");
    l.choose("amp-000FFF100012", "Terminal (Telnet)");
    assert_eq!(l.find("Address")[0].value, "10.77.0.12");
    l.page("Devices");
    l.choose("rack-switch", "Ports and speeds");
    assert_eq!(l.find("Address of the switch")[0].value, "10.77.0.2");
    l.page("Devices");
    l.choose("WattBox", "Its power outlets");
    l.see("Sign in to the WattBox");
    l.page("Devices");
    l.choose("Kitchen", "Always give it this address...");
    l.see("48:A6:B8:10:00:30");
    assert_eq!(l.last("leases")["router"], "10.77.0.1", "the gateway first");
    l.page("Devices");
    l.choose("Front Gate", "Show the camera");
    l.see("Sign in to the camera");
    l.page("Devices");
    l.choose("STORAGE", "Open its web page");
    assert_eq!(l.opened, ["http://10.77.0.42/"]);
}

#[test]
fn the_buttons_of_a_device() {
    let mut l = open();
    for (row, button, then) in [("Front Gate", "Camera", "Sign in to the camera"), ("WattBox", "Outlets", "Sign in to the WattBox"), ("rack-switch", "Ports", "Which ports have a link"), ("rack-switch", "Terminal", "New terminal"), ("Kitchen", "Ping", "Average")] {
        l.pick(row);
        // "Camera" is also a filter and "Terminal" a page: the button is the one furthest right.
        let b = l.find(button).into_iter().max_by(|a, b| a.rect.left().total_cmp(&b.rect.left())).unwrap();
        l.hit(&b, egui::PointerButton::Primary);
        l.see(then);
        l.page("Devices");
    }
    l.pick("STORAGE");
    l.press("Web page");
    assert_eq!(l.opened, ["http://10.77.0.42/"]);
    // Not everything makes sense for every device.
    l.pick("Kitchen");
    for b in ["Web page", "Outlets", "Ports"] { assert!(l.find(b).is_empty(), "a speaker has no {b}") }
}

/// Tools asks and does it. Only the controller that is open: another one would be a guess.
#[test]
fn the_open_controller_can_be_restarted() {
    let mut l = Look::new(Start { project: true, ..Start::default() });
    l.see("Front Gate");
    l.pick("STORAGE");
    assert!(l.find("Restart...").is_empty());
    l.pick("core3-000FFF100010");
    l.press("Restart...");
    assert!(l.sent().iter().any(|m| m.contains("reboot") && m.contains("tools")), "{:?}", l.sent());
}

#[test]
fn double_click() {
    let mut l = open();
    l.twice("Pool");
    l.see("Sign in to the camera");
}

#[test]
fn wake_and_forget() {
    let mut l = open();
    l.choose("RACK-PC", "Wake it up");
    assert_eq!(l.last("wake"), json!({ "mac": "3C:52:82:10:00:40" }));
    l.see("Sent the wake-up call to RACK-PC");
    // Something that does not answer can be asleep, whatever it is.
    l.choose("Office LaserJet", "Wake it up");
    l.choose("Office LaserJet", "Take off the list");
    l.until("the printer is off the list", |l| !l.rows().contains(&"Office LaserJet".to_string()));
}

#[test]
fn jobs() {
    let mut l = open();
    l.press("Example House");
    l.see("26 devices");
    l.press("Lake House");
    l.until("the other list", |l| l.rows().len() < 5);
    l.see("Lake House");
    // A new one needs a name.
    l.press("Lake House");
    l.press("New job...");
    l.see("Name of the job or the house");
    assert!(l.find("Start")[0].off);
    l.write("Name of the job or the house", "Hill House");
    l.press("Start");
    l.see("Find everything on the network");
    l.see("Hill House");
    // Deleting asks, and says what is lost.
    l.press("Hill House");
    l.press("Delete a job");
    l.press("Delete Lake House");
    l.see("This cannot be undone");
    l.press("Delete");
    l.see("The job is deleted");
    l.press("Hill House");
    l.see("Example House");
    assert!(l.find("Lake House").is_empty());
}

#[test]
fn another_house_by_its_router() {
    let other = |job: Value| move |a: &Value| if a["same_site"] == true { Ok(json!({ "ranges": "10.77.0.0/24", "addresses": 254 })) } else { Err(AreaError::new(409, "other_site", "This is not the network of \"Example House\": there is another router here.").with_detail(json!({ "job": job, "confirm": "same_site" }))) };
    let mut l = Look::with(Start::default(), |r| r.on("net", "scan_start", other(json!("Lake House"))));
    l.see("Front Gate");
    l.press("Scan");
    l.press("Open \"Lake House\"");
    assert_eq!(l.last("job_open"), json!({ "name": "Lake House" }));
    l.until("the list of that house", |l| l.rows().len() < 5);
    let mut l = Look::with(Start::default(), |r| r.on("net", "scan_start", other(Value::Null)));
    l.see("Front Gate");
    l.press("Scan");
    l.see("there is another router here");
    l.press("New job");
    l.see("Name of the job or the house");
}

#[test]
fn compare_two_scans() {
    let mut l = open();
    l.press("more");
    l.press("Compare with an earlier scan...");
    for t in ["Compare scans", "New (2)", "Did not answer any more (2)", "Changed (1)", "Address was 10.77.0.142"] { l.see(t) }
    // The oldest one had even less.
    l.press("older");
    let all: Vec<_> = l.things().into_iter().filter(|t| t.name.contains(" devices, 10.77.0.0/24")).collect();
    assert_eq!(all.len(), 3, "{all:#?}");
    let oldest = all.iter().max_by(|a, b| a.rect.top().total_cmp(&b.rect.top())).unwrap().clone();
    l.hit(&oldest, egui::PointerButton::Primary);
    l.see("New (3)");
    l.key(Key::Escape);
    l.not("Compare scans");
    // One scan alone cannot be compared.
    l.press("Example House");
    l.press("Lake House");
    l.press("more");
    l.press("Compare with an earlier scan...");
    l.see("After the second one you can compare them here");
}

#[test]
fn compare_with_a_list() {
    let mut l = open();
    l.press("more");
    l.press("Compare with a list of addresses...");
    assert!(l.find("Compare")[0].off, "nothing is pasted yet");
    let field = l.things().into_iter().find(|t| t.role == egui::accesskit::Role::MultilineTextInput).expect("a place to paste");
    l.click_at(field.rect.center(), egui::PointerButton::Primary);
    l.t.h.event(egui::Event::Paste("Kitchen speaker, 10.77.0.30\nStorage; 10.77.0.142; 00-11-32-10-00-42\nOld player\t10.77.0.77\nPrinter 10.77.0.41".into()));
    l.settle();
    l.press("Compare");
    for t in ["as listed", "at another address", "no answer", "Kept for this job: 4 addresses", "Found, but not on the list"] { l.see(t) }
    l.key(Key::Escape);
    l.press("more");
    l.press("Compare with a list of addresses...");
    l.see("Kept for this job: 4 addresses");
    l.see("at another address");
}

#[test]
fn export() {
    let mut l = open();
    for (item, file) in [("Export to Excel", "list.xlsx"), ("Export to CSV", "list.csv")] {
        l.press("more");
        l.press(item);
        l.see(file);
        assert!(std::fs::metadata(l.dir.join("net").join(file)).unwrap().len() > 500);
    }
}

#[test]
fn the_list_cannot_be_read() {
    let broken = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let b = broken.clone();
    let mut l = Look::with(Start::default(), |r| r.on("net", "devices", move |_| if b.load(std::sync::atomic::Ordering::Relaxed) { Err(AreaError::internal("the disk is full")) } else { Ok(json!({ "seq": 1, "job": "Example House", "ranges": "10.77.0.0/24", "devices": [], "status": {} })) }));
    l.see("The device list could not be read");
    l.see("the disk is full");
    broken.store(false, std::sync::atomic::Ordering::Relaxed);
    l.press("Try again");
    l.see("Find everything on the network");
}

// ---------------------------------------------------------------- with a project

#[test]
fn an_old_address_in_the_project() {
    let mut l = with_project();
    l.press("Old address in the project");
    assert_eq!(l.rows(), ["STORAGE"]);
    l.pick("STORAGE");
    l.see("the project looks for it at 10.77.0.142");
    l.press("Update the address...");
    l.see("answers at 10.77.0.42 now. The project still has 10.77.0.142.");
    l.press("Cancel");
    assert!(!l.t.asked("connections", "network_set"));
    l.press("Update the address...");
    l.press("Update");
    let set = l.t.calls("connections", "network_set").pop().unwrap();
    assert_eq!((set["device"].as_i64(), set["address"].as_str(), set["type"].as_i64()), (Some(106), Some("10.77.0.42"), Some(2)));
    l.see("File Storage now has the address 10.77.0.42");
    l.not("the project looks for it at 10.77.0.142");
    // Taken back, and done again.
    l.undo();
    assert_eq!(l.t.calls("connections", "network_set").pop().unwrap()["address"], "10.77.0.142");
    l.see("the project looks for it at 10.77.0.142");
    l.redo();
    l.not("the project looks for it at 10.77.0.142");
}

#[test]
fn into_the_project_as_a_new_device() {
    let mut l = with_project();
    l.press("Not in the project");
    assert!(l.rows().contains(&"touch-000FFF100011".to_string()) && !l.rows().contains(&"Front Gate".to_string()) && !l.rows().contains(&"laptop".to_string()));
    l.pick("touch-000FFF100011");
    l.press("Add to the project...");
    let sent = l.sent().join("\n");
    assert!(sent.contains("Show(\"drivers\")") && sent.contains("touch_example.c4z") && sent.contains("touch-000FFF100011"), "{sent}");
    // No driver says it is for this one: then the driver list.
    l.pick("RACK-PC");
    l.press("Add to the project...");
    l.see("No driver was found");
    l.press("Open the driver list");
    assert!(l.sent().join("\n").contains("what: \"find\""));
}

#[test]
fn it_is_a_device_of_the_project() {
    let mut l = with_project();
    l.pick("Bedroom TV");
    l.see("It could be Primary Bedroom › Bedroom TV");
    l.press("Use it for...");
    l.see("Which device of the project is it?");
    // The best guess is chosen; it announces itself, so the project keeps its name, not its address.
    l.see("finds it at any address");
    l.press("Use it");
    let set = l.t.calls("connections", "network_set").pop().unwrap();
    assert_eq!((set["device"].as_i64(), set["address"].as_str(), set["type"].as_i64()), (Some(22), Some("example-tv-43"), Some(1)));
    l.see("Bedroom TV is now Bedroom TV");
    l.pick("Bedroom TV");
    l.not("It could be");
}

#[test]
fn a_working_device_is_replaced_only_after_a_question() {
    let mut l = with_project();
    l.choose("Driveway", "Use it for a device in the project...");
    l.write("Search name or room", "front gate");
    l.pick("Outside › Front Gate Camera");
    l.see("The project then has the address 10.77.0.21");
    l.press("Use it");
    l.see("Replace the device?");
    assert!(!l.t.asked("connections", "network_set"));
    l.press("Replace");
    assert_eq!(l.t.calls("connections", "network_set").pop().unwrap()["address"], "10.77.0.21");
}

#[test]
fn where_it_is_in_the_project() {
    let mut l = with_project();
    l.choose("Front Gate", "Show Front Gate Camera in the project");
    let sent = l.sent().join("\n");
    assert!(sent.contains("Show(\"connections\")") && sent.contains("101"), "{sent}");
    l.pick("Theater Apple TV");
    l.see("The project looks for Patio › Patio Speaker at this address, but this is another device.");
}

/// The details belong to a row in the list: a filter that hides the row closes them.
#[test]
fn a_filter_closes_the_details_of_what_it_hides() {
    let mut l = Look::new(Start::default());
    l.pick("RACK-PC");
    l.see("Kind: automatic");
    l.press("Computer");
    l.see("Kind: automatic");
    l.press("Address problems");
    l.not("Kind: automatic");
}

#[test]
fn the_list_is_of_another_house() {
    let mut l = Look::new(Start { project: true, other: true, ..Default::default() });
    assert!(!l.things().iter().any(|t| t.role == egui::accesskit::Role::ColumnHeader && t.name == "In the project"), "nothing to compare with");
    l.see("which belongs to the project \"Another House\"");
    assert!(l.find("Old address in the project").is_empty(), "nothing is compared");
    l.press("New job for this house");
    l.see("Name of the job or the house");
    l.press("Cancel");
    l.press("It is the same house");
    l.see("Outside › Front Gate Camera");
    l.not("which belongs to the project");
}

/// While a scan runs, the project is compared again and again. The question stays where it is
/// meanwhile: when it went away for a moment, a click just then was lost.
#[test]
fn the_question_about_the_other_house_does_not_flicker() {
    let mut l = Look::new(Start { project: true, other: true, ..Default::default() });
    l.see("It is the same house");
    for _ in 0..3 {
        let before = l.times("project_check");
        std::thread::sleep(std::time::Duration::from_millis(220));
        let seq = 1 + l.numbers;
        l.numbers = seq;
        l.t.world().ops.put(house::event("net.devices", &json!({ "seq": seq, "changed": [], "removed": [], "status": { "running": false, "ended": now() } })));
        for _ in 0..6 { l.step(); assert!(!l.find("It is the same house").is_empty(), "it went away for a moment") }
        assert!(l.times("project_check") > before, "it was compared again");
    }
}

#[test]
fn the_project_cannot_be_read() {
    let mut l = Look::with(Start { project: true, ..Default::default() }, |r| r.on("connections", "network", |_| Err(AreaError::new(504, "timeout", "The controller did not answer"))));
    l.pick("Front Gate");
    l.see("The project could not be read: The controller did not answer");
}

#[test]
fn a_filter_never_leaves_an_empty_list() {
    let mut l = open();
    let printer = |l: &mut Look| {
        if l.find("Printer").is_empty() { let more = l.things().into_iter().find(|t| t.name.ends_with(" more")).unwrap().name; l.press(&more) }
        l.press("Printer");
        assert_eq!(l.rows(), ["Office LaserJet"]);
    };
    // The other house has no printer, and so no button to take the filter away again.
    printer(&mut l);
    l.press("Example House");
    l.press("Lake House");
    l.until("the other list", |l| l.rows().iter().any(|r| r == "Front Gate"));
    l.press("Lake House");
    l.press("Example House");
    l.until("the first list", |l| l.rows().len() > 20);
    // The last one of its kind goes off the list.
    printer(&mut l);
    l.choose("Office LaserJet", "Take off the list");
    l.until("all the others", |l| l.rows().len() > 20);
}

#[test]
fn in_a_small_window_every_filter_is_there() {
    let mut l = Look::new(Start { project: true, ..Default::default() });
    l.see("Front Gate");
    l.see("Network Switch");
    // With room for it, a filter that is switched on stays where it is, under the mouse.
    let at = l.find("Address problems")[0].rect;
    l.press("Address problems");
    assert_eq!(l.find("Address problems")[0].rect, at);
    l.press("Address problems");
    l.size(808.0, 500.0);
    assert!(l.find("Not in the project").is_empty() && l.rows().contains(&"rack-switch".to_string()));
    l.more();
    l.press("Not in the project");
    assert!(!l.rows().contains(&"rack-switch".to_string()) && l.rows().contains(&"RouterOS".to_string()));
    // A kind on top of it: both are in sight.
    l.more();
    l.press("Camera");
    assert_eq!(l.rows(), ["Driveway", "Pool", "CAM-2MP"]);
    l.press("Camera");
    l.press("Not in the project");
    assert!(l.rows().contains(&"rack-switch".to_string()));
    // With the details open there is only room for the name and the address.
    l.pick("RouterOS");
    assert_eq!(l.titles(), ["Name", "Address"]);
    l.press("Close the details");
    assert!(l.titles().contains(&"In the project".to_string()));
}

/// The web button stands in the row of every device with a page, in a window of any width.
#[test]
fn a_web_page_is_one_click_away() {
    use egui_kittest::kittest::NodeT;
    for (w, h) in [(1280.0, 900.0), (820.0, 640.0)] {
        let mut l = Look::sized(Start::default(), w, h, |r| r);
        l.see("Example Gateway");
        let gate = l.find("Open the web page of Example Gateway");
        assert_eq!(gate.len(), 1, "at {w}");
        // A device without a page has none. This one only plays music.
        let page = |l: &Look, name: &str| !l.find(&format!("Open the web page of {name}")).is_empty();
        let with: Vec<String> = l.rows().into_iter().filter(|n| page(&l, n)).collect();
        assert!(!with.is_empty() && with.len() < l.rows().len());
        l.press("Open the web page of Example Gateway");
        assert_eq!(l.opened, ["http://10.77.0.1/"]);
        // The keyboard gets there, too.
        l.t.h.ctx.memory_mut(|m| m.surrender_focus(m.focused().unwrap_or(egui::Id::NULL)));
        let named = |l: &Look| l.t.h.root().children_recursive().find(|n| { let a = n.accesskit_node(); a.is_focused() && a.label().is_some_and(|t| t.starts_with("Open the web page of")) }).is_some();
        let mut found = false;
        for _ in 0..80 { l.key(egui::Key::Tab); if named(&l) { found = true; break } }
        assert!(found, "Tab never comes to a web button");
        let n = l.opened.len();
        // Only the way down: the frame of letting go would hide what was opened.
        l.t.h.event(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        l.settle();
        assert_eq!(l.opened.len(), n + 1);
    }
    let mut l = open();
    l.press("A web page");
    for n in l.rows() { assert!(!l.find(&format!("Open the web page of {n}")).is_empty(), "{n}") }
}

fn with_ovrc(name: &'static str) -> Look {
    let mut l = Look::with(Start { project: true, ..Default::default() }, move |r| {
        let of = |ip: &str| house::device(ip)["mac"].clone();
        let (cam, switch) = (of("10.77.0.20"), of("10.77.0.2"));
        r.on("ovrc", "house", move |_| Ok(json!({ "signed_in": true, "project": true, "found": { "location": "made-up" }, "customer": { "name": "Example Customer" }, "place": null, "devices": [{ "id": "a", "name": name, "kind": "CAMERA", "mac": cam, "address": "10.77.0.20" }, { "id": "b", "name": "Rack Switch", "kind": "SWITCH", "mac": switch, "address": "10.77.0.2" }], "seen": [] })))
            .on("ovrc", "ports", |_| Ok(json!({ "known": true, "says": "2 ports", "ports": [{ "label": "Uplink", "up": true, "speed": "1000", "on": [], "watts": 0.0 }, { "label": "Port 2", "up": true, "speed": "100", "watts": 6.5, "on": [{ "id": "c", "name": "Porch Access Point" }] }] })))
    });
    l.see("Outside › Front Gate Camera");
    l
}

/// OvrC beside the list: a filter for what it has, and its name one click away.
#[test]
fn what_ovrc_has_of_it() {
    let mut l = with_ovrc("Gate Cam North");
    while !l.has("Not in OvrC") { l.more(); }
    l.press_nth("In OvrC", 0);
    assert_eq!(l.rows(), ["rack-switch", "Front Gate"]);
    l.pick("Front Gate");
    l.press("Call it Gate Cam North");
    assert_eq!(l.last("device_set")["name"], "Gate Cam North");
    l.see("Gate Cam North");
    // The name of the project is offered in the same way.
    assert_eq!(l.find("Call it Front Gate Camera").len(), 1);
}

#[test]
fn the_ports_of_a_switch_that_ovrc_has() {
    let mut l = with_ovrc("Gate");
    l.page("Tools");
    l.page("Switch ports");
    l.write("Address of the switch", "10.77.0.2");
    l.see("From OvrC");
    l.see("Uplink 1 Gb");
    l.see("Port 2 100 Mb");
    assert_eq!(l.t.calls("ovrc", "ports").last().unwrap()["device"], "b");
}

/// The house has a name already: nobody types it a second time.
#[test]
fn a_new_job_has_the_name_of_the_project() {
    let mut l = Look::new(Start { project: true, other: true, ..Default::default() });
    l.press("New job for this house");
    assert_eq!(l.find("Name of the job or the house")[0].value, "Demo Project");
    l.press("Start");
    assert_eq!(l.last("job_open")["name"], "Demo Project");
}

/// "The device should always get this same address": the way there is a switch beside that sentence.
#[test]
fn the_router_keeps_the_address_of_a_replaced_device() {
    let mut l = with_project();
    l.choose("Driveway", "Use it for a device in the project...");
    l.write("Search name or room", "front gate");
    l.pick("Outside › Front Gate Camera");
    l.press("Then have the router always give it 10.77.0.21");
    l.press("Use it");
    // Nothing goes to the router before the address is in the project.
    assert!(!l.has("Give a device always the same address"));
    l.press("Replace");
    l.see("Type these two there");
    l.press("Copy Address");
    assert_eq!(l.copied.last().unwrap(), "10.77.0.21");
    assert_eq!(l.times("lease_fix"), 0, "a reservation is made with its own button");
}

/// What the router names shows up while it is still being asked.
#[test]
fn networks_come_one_after_the_other() {
    let mut l = open();
    l.press("Networks");
    let mut known = house::ok("networks", "scanned")["known"].clone();
    known.as_array_mut().unwrap().push(json!({ "range": "10.88.0.0/24", "name": "Another network", "why": "Your router has this network", "from": "found", "addresses": 254, "off": "" }));
    l.tell("net.nets", json!({ "known": known, "done": 300, "total": 1300 }));
    l.see("10.88.0.0/24");
}

/// The made-up house with its router, its switch and its WattBox in OvrC.
pub fn through_ovrc() -> Look {
    use house::ovrc::id;
    Look::with(Start { project: true, ovrc: true, ..Default::default() }, |r| {
        let of = |ip: &str| house::device(ip)["mac"].clone();
        let (router, switch) = (of("10.77.0.1"), of("10.77.0.2"));
        r.on("ovrc", "house", move |_| Ok(json!({ "signed_in": true, "project": true, "found": { "location": id(0x11) }, "customer": { "name": "Example Customer" }, "place": null, "seen": [], "devices": [
            { "id": id(0x102), "name": "Rack Router", "kind": "ROUTER_HUB", "mac": router, "address": "10.77.0.1" }, { "id": id(0x103), "name": "Rack Switch", "kind": "SWITCH", "mac": switch, "address": "10.77.0.2" }] })))
            .on("net", "leases", |_| Ok(json!({ "router": "10.77.0.1", "kind": "other", "web": "http://10.77.0.1/", "says": "", "leases": [] })))
    })
}
/// The outlets and the ports with power of the whole house, without a sign-in to any of them.
#[test]
fn outlets_and_ports_restart_through_ovrc() {
    use house::ovrc::id;
    let mut l = through_ovrc();
    l.page("Tools");
    l.press("OvrC");
    for t in ["Rack WattBox", "Rack TV", "Port 3: Porch Access Point"] { l.see(t) }
    // Nothing is switched by the click: the question of the engine comes first.
    l.press_nth("Restart...", 1);
    assert_eq!(l.t.calls("ovrc", "outlet_set"), [json!({ "device": id(0x104), "outlet": 2, "do": "restart" })]);
    assert!(!l.t.asked("ovrc", "answer"));
    l.press("Do it");
    assert_eq!(l.t.calls("ovrc", "answer").last().unwrap()["yes"], true);
    // What the house needs goes the way that wants its name typed.
    l.press_nth("Restart...", 0);
    assert_eq!(l.t.calls("ovrc", "outlet_network"), [json!({ "device": id(0x104), "outlet": 1, "do": "restart" })]);
    l.see("Type the name to go on:");
    l.press("Cancel");
    l.press_nth("Restart...", 3);
    assert_eq!(l.t.calls("ovrc", "port_restart"), [json!({ "device": id(0x103), "port": "lan-3" })]);
    l.press("Cancel");
    // The ports of one switch do the same with a click.
    l.page("Switch ports");
    l.write("Address of the switch", "10.77.0.2");
    l.press("Port 3 1 Gb");
    assert_eq!(l.t.calls("ovrc", "port_restart").len(), 2);
    l.press("Cancel");
}
/// The router of the house is one that only OvrC can change: its fixed addresses stand on the same page.
#[test]
fn a_fixed_address_through_ovrc() {
    use house::ovrc::id;
    let mut l = through_ovrc();
    l.page("Tools");
    l.page("Fixed addresses");
    l.see("Rack Router, from OvrC");
    l.see("Main Controller");
    l.press("Take the reservation of Main Controller away");
    assert_eq!(l.t.calls("ovrc", "reserve"), [json!({ "location": id(0x11), "device": id(0x102), "mac": "00:0F:FF:00:00:01", "remove": true })]);
    assert!(!l.t.asked("net", "lease_free"));
    l.press("Yes, do it");
    assert_eq!(l.t.calls("ovrc", "answer").last().unwrap()["yes"], true);
}

/// What a large network means stands there whole, also in a small window.
#[test]
fn the_note_about_a_large_network_is_whole_in_a_small_window() {
    let mut known = house::ok("networks", "")["known"].clone();
    known[0]["why"] = json!("This computer is 10.77.0.50 on Ethernet. Large network: only the 254 addresses around this computer");
    for scanned in [false, true] {
        let known = known.clone();
        let mut l = Look::sized(Start { scanned, ..Default::default() }, 800.0, 540.0, |r| r.on("net", "networks", move |_| { let mut v = house::ok("networks", ""); v["known"] = known.clone(); Ok(v) }));
        if scanned { l.press("Networks"); }
        l.see("only the 254 addresses");
        let p = l.painted().into_iter().find(|p| p.text.contains("only the 254")).unwrap();
        assert!(!p.short && p.rect.right() <= p.room.right() && p.rect.bottom() <= p.room.bottom(), "{:?} in {:?}", p.rect, p.room);
    }
}
