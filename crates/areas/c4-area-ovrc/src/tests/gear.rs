//! The gear itself: names, rooms, the bell, outlets, ports, the tests of the internet. `native/OVRC-FULL.md`, slices 2 and 3.
use super::*;
use crate::KEY;
use c4_ctx::{OpSet, Program, Run};

fn program(d: &Desk) -> Program {
    Program::new(d.ctx.clone(), vec![OpSet { key: KEY, ops: OPS, dispatch: |op, args, ctx| Box::pin(async move { dispatch(&op, args, &ctx).await }) }])
}
fn port<'a>(v: &'a Value, key: &str) -> &'a Value {
    v["ports"].as_array().unwrap().iter().find(|p| p["port"] == key).unwrap()
}
/// Ask, look at the question, say yes with what it wants typed.
async fn typed_yes(d: &Desk, op: &str, args: Value) -> (Value, Value) {
    let q = detail(&d.err(op, args).await);
    let v = d.ok("answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] })).await;
    (q, v)
}

#[tokio::test(start_paused = true)]
async fn a_device_gets_a_name_a_note_a_room_and_its_bell() {
    let d = Desk::on();
    let v = d.ok("device", json!({ "id": SWITCH })).await;
    assert_eq!((&v["note"], &v["bell"], &v["location"], v["rooms"].as_array().unwrap().len()), (&Value::Null, &json!(true), &json!(MAIN), 2));
    assert_eq!(v["web"], json!([{ "port": 80, "protocol": "HTTP" }, { "port": 443, "protocol": "HTTPS" }]), "Telnet is no web page");

    let (q, v) = typed_yes(&d, "device_change", json!({ "device": SWITCH, "name": " Rack Switch 24 " })).await;
    assert_eq!(q["says"], "Rename \"Rack Switch\" at Lake House, Main House to \"Rack Switch 24\" in OvrC?");
    assert_eq!((&v["done"], &v["old"]), (&json!(true), &json!("Rack Switch")));
    typed_yes(&d, "device_change", json!({ "device": SWITCH, "note": "Behind the door" })).await;
    assert_eq!(d.ok("device", json!({ "id": SWITCH })).await["note"], "Behind the door");
    let (q, _) = typed_yes(&d, "device_change", json!({ "device": SWITCH, "note": "" })).await;
    assert!(q["says"].as_str().unwrap().starts_with("Take the note off"));

    typed_yes(&d, "device_room", json!({ "location": MAIN, "devices": [SWITCH, CAMERA], "room": "room-2" })).await;
    typed_yes(&d, "device_bell", json!({ "devices": [SWITCH, CAMERA], "on": false })).await;
    let v = d.ok("device", json!({ "id": CAMERA })).await;
    assert_eq!((&v["device"]["room"], &v["bell"]), (&json!("Hall"), &json!(false)));
    assert_eq!(d.changes(), ["PUT v1/devices", "PUT v1/devices", "PUT v1/devices", "PUT v1/devices/room", "PUT v2/devices/notifications"]);

    // What is so already is not sent, and what cannot be is refused.
    d.stand.forget();
    assert_eq!(d.ok("device_change", json!({ "device": SWITCH, "name": "Rack Switch 24" })).await["sent"], false);
    assert_eq!(d.ok("device_room", json!({ "location": MAIN, "devices": [SWITCH], "room": "room-2" })).await["sent"], false);
    assert_eq!(d.ok("device_bell", json!({ "devices": [SWITCH], "on": false })).await["sent"], false);
    for a in [json!({ "device": SWITCH, "name": "x".repeat(31) }), json!({ "device": SWITCH, "name": " " }), json!({ "device": SWITCH }), json!({ "device": SWITCH, "name": "a", "note": "b" })] {
        assert_eq!(d.err("device_change", a).await.status, 400);
    }
    assert_eq!(d.err("device_room", json!({ "location": MAIN, "devices": [SWITCH], "room": "room-9" })).await.status, 404);
    d.stand.device(CAMERA, |v| v["name"] = Value::Null);
    assert!(d.err("device_bell", json!({ "devices": [CAMERA], "on": true })).await.message.contains("has no name yet"));
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_bell_of_a_house_says_how_many_devices_it_is() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "house_bell", json!({ "customer": LAKE, "on": false })).await;
    assert!(q["says"].as_str().unwrap().contains("this customer, 2 houses with 8 devices"), "{q}");
    assert_eq!(v["done"], true);
    let (q, v) = typed_yes(&d, "house_bell", json!({ "location": MAIN, "on": true })).await;
    assert!(q["says"].as_str().unwrap().contains("this house with 7 devices"), "{q}");
    assert_eq!(v["done"], true);
    assert_eq!(d.changes(), ["PUT v1/customers/notifications", "PUT v1/locations/notifications"]);
}

#[tokio::test(start_paused = true)]
async fn all_outlets_go_back_whole_and_the_old_ones_are_kept() {
    let d = Desk::on();
    let v = d.ok("outlets", json!({ "device": WATTBOX })).await;
    assert_eq!((&v["can_go_back"], &v["outlets"][1]["delay"], &v["outlets"][1]["plugged"][0]["name"]), (&json!(false), &json!(4), &json!("EA-1")));
    let (q, v) = typed_yes(&d, "outlet_change", json!({ "device": WATTBOX, "outlet": 4, "name": "Turntable", "delay": 30 })).await;
    assert!(q["says"].as_str().unwrap().contains("its name from \"\" to \"Turntable\", its wait before it comes on from 8 to 30 seconds? The power stays as it is."), "{q}");
    assert_eq!((&v["done"], &v["different"]), (&json!(true), &json!([])));
    let sent = d.stand.changes()[0].body.clone();
    assert_eq!(sent["outlets"].as_array().unwrap().len(), 7);
    assert_eq!(sent["outlets"][3], json!({ "number": 4, "name": "Turntable", "powerOnDelay": 30, "outletMethod": "NORMAL" }));
    assert_eq!(sent["outlets"][4], json!({ "number": 5, "name": "Amplifier", "powerOnDelay": 10, "outletMethod": "RESET_ONLY" }), "the others as they were");
    assert_eq!(d.ok("outlets", json!({ "device": WATTBOX })).await["can_go_back"], true);
    let (q, v) = typed_yes(&d, "outlets_back", json!({ "device": WATTBOX })).await;
    assert!(q["says"].as_str().unwrap().contains("outlet 4: its name from \"Turntable\" to \"\""), "{q}");
    assert_eq!(v["done"], true);

    d.stand.forget();
    // The rules of OvrC's own page.
    for (a, says) in [
        (json!({ "outlet": 1, "name": "A/B" }), "cannot have"),
        (json!({ "outlet": 1, "delay": 0 }), "1 to 600"),
        (json!({ "outlet": 1, "delay": 4 }), "Outlet 2 waits 4 seconds already"),
        (json!({ "outlet": 1, "mode": "ENABLED" }), "cannot be set to Enabled"),
        (json!({ "outlet": 2, "mode": "reset_only" }), "is off"),
        (json!({ "outlet": 3, "mode": "DISABLED" }), "the way to this house"),
        (json!({ "outlet": 9, "name": "A" }), "no such outlet"),
    ] {
        let mut a = a;
        a["device"] = json!(WATTBOX);
        let e = d.err("outlet_change", a.clone()).await;
        assert!(e.message.contains(says), "{a}: {}", e.message);
    }
    // A setting nobody can read is not sent back half empty.
    d.stand.change(|w| drop(w.outlet_names["outlets"][6].as_object_mut().unwrap().remove("powerOnDelay")));
    assert_eq!(d.err("outlet_change", json!({ "device": WATTBOX, "outlet": 1, "name": "A" })).await.status, 501);
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_port_has_a_name_and_what_hangs_on_it() {
    let d = Desk::on();
    let v = d.ok("ports", json!({ "device": SWITCH })).await;
    assert_eq!(v["ports"].as_array().unwrap().len(), 8);
    let (up, ap, ea1, amp, seven, sfp) = (port(&v, "lan-1"), port(&v, "lan-3"), port(&v, "lan-5"), port(&v, "lan-6"), port(&v, "lan-7"), port(&v, "lan-8"));
    assert_eq!((&up["network"], &up["why_network"]), (&json!(true), &json!("it is this device's own line to the network")));
    assert_eq!((&ap["network"], &ap["on"][0]["name"], &ap["watts"], &ap["restart_by_name"]), (&json!(false), &json!("Hall Access Point"), &json!(6.5), &json!(false)));
    assert_eq!((&ea1["network"], &ea1["label"]), (&json!(true), &json!("Port 5")), "the controller");
    assert_eq!((&amp["network"], &amp["up"]), (&json!(false), &json!(true)));
    assert_eq!((&seven["restart_by_name"], &seven["up"], &seven["network"]), (&json!(true), &json!(false), &json!(false)), "nobody knows what hangs on it");
    assert_eq!(sfp["can_restart"], false);

    let (q, v) = typed_yes(&d, "port_change", json!({ "device": SWITCH, "port": "lan-6", "name": "Patio amp" })).await;
    assert_eq!((&q["type"], &v["done"]), (&Value::Null, &json!(true)));
    let sent = d.stand.changes()[0].body.clone();
    assert_eq!((&sent["lanPorts"][5], &sent["lanPorts"][2]), (&json!({ "name": "Patio amp", "setSpeed": "AUTO", "duplex": "FULL" }), &json!({ "name": "Hall AP", "setSpeed": "AUTO", "duplex": "FULL" })));
    let (q, v) = typed_yes(&d, "port_restart", json!({ "device": SWITCH, "port": "lan-3" })).await;
    assert!(q["says"].as_str().unwrap().contains("Take the power off Hall AP of \"Rack Switch\" at Lake House, Main House for a moment? \"Hall Access Point\" loses its power"), "{q}");
    assert_eq!((&v["done"], &d.stand.changes()[1].body), (&Value::Null, &json!({ "deviceId": SWITCH, "ports": [3] })));
    assert!(d.err("port_restart", json!({ "device": SWITCH, "port": "lan-8" })).await.message.contains("gives no power"));
    assert_eq!(d.err("ports", json!({ "device": WATTBOX })).await.status, 400);
    // Speed and duplex are not made up.
    d.stand.change(|w| drop(w.ports["lanPorts"][6].as_object_mut().unwrap().remove("duplex")));
    assert_eq!(d.err("port_change", json!({ "device": SWITCH, "port": "lan-6", "name": "X" })).await.status, 501);
}

/// The names of the plan go on in one change, and come off in one.
#[tokio::test(start_paused = true)]
async fn the_names_of_the_map_go_onto_the_gear() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "names_write", json!({ "device": WATTBOX, "names": [{ "at": 4, "name": "Turntable" }, { "at": "2", "name": "Rack fan" }, { "at": 1, "name": "Receiver" }] })).await;
    assert!(q["says"].as_str().unwrap().starts_with("Write 2 names of the outlets of \"Rack WattBox\" at Lake House, Main House? outlet 2: \"Fan\" becomes \"Rack fan\"; outlet 4: no name becomes \"Turntable\"."), "{q}");
    assert_eq!((&v["done"], d.changes().len()), (&json!(true), 1));
    assert!(d.err("names_write", json!({ "device": WATTBOX, "names": [{ "at": 1, "name": "A;B" }] })).await.message.contains("cannot have"));
    assert!(d.err("names_write", json!({ "device": WATTBOX, "names": [{ "at": 12, "name": "A" }] })).await.message.contains("no outlet 12"));

    assert_eq!(d.err("ports_back", json!({ "device": SWITCH })).await.status, 404);
    let list = json!([{ "at": "lan-6", "name": "Patio amp" }, { "at": "lan-7", "name": "Office" }]);
    let (q, v) = typed_yes(&d, "names_write", json!({ "device": SWITCH, "names": list })).await;
    assert_eq!((&q["type"], &v["done"]), (&Value::Null, &json!(true)));
    let ports = d.ok("ports", json!({ "device": SWITCH })).await;
    assert_eq!((&ports["can_go_back"], &port(&ports, "lan-7")["name"], &port(&ports, "lan-3")["name"]), (&json!(true), &json!("Office"), &json!("Hall AP")));
    let (q, v) = typed_yes(&d, "ports_back", json!({ "device": SWITCH })).await;
    assert!(q["says"].as_str().unwrap().contains("port 7: \"Office\" becomes no name"), "{q}");
    assert_eq!(v["done"], true);

    // With a port of the house in the list: a person, and the name of the switch.
    let list = json!([{ "at": "lan-6", "name": "Amp" }, { "at": "lan-1", "name": "Router" }]);
    d.stand.forget();
    assert_eq!(d.err("names_write", json!({ "device": SWITCH, "names": list })).await.code, "person_only");
    assert_eq!(program(&d).run(KEY, "names_network", json!({ "device": SWITCH, "names": list }), Run::ai(0)).await.unwrap_err().code, "person_only");
    assert!(d.changes().is_empty());
    let (q, v) = typed_yes(&d, "names_network", json!({ "device": SWITCH, "names": list })).await;
    assert_eq!((&q["type"], &v["done"]), (&json!("Rack Switch"), &json!(true)));
    let (q, _) = typed_yes(&d, "names_network", json!({ "device": SWITCH })).await;
    assert!(q["says"].as_str().unwrap().contains("Put the old names"));
}

/// Rule 9 and 10 of `OVRC-FULL.md`, section 5: what cuts the house off is refused to an AI before anything goes out, also with
/// a word it made up, and the plain op says where a person does it.
#[tokio::test]
async fn what_cuts_the_house_off_is_for_a_person_only() {
    let d = Desk::on();
    d.stand.device(AMP, |v| v["class"] = json!("PROXY"));
    let p = program(&d);
    let plain = [
        ("outlet_set", json!({ "device": WATTBOX, "outlet": 3, "do": "off" })),
        ("outlet_set", json!({ "device": WATTBOX, "outlet": 3, "do": "restart" })),
        ("port_change", json!({ "device": SWITCH, "port": "lan-5", "name": "EA-1" })),
        ("port_restart", json!({ "device": SWITCH, "port": "lan-5" })),
        ("port_restart", json!({ "device": SWITCH, "port": "lan-7" })),
    ];
    for (op, a) in &plain {
        let e = p.run(KEY, op, a.clone(), Run::ai(0)).await.unwrap_err();
        assert!(e.code == "person_only" && e.message.contains("Nothing was sent"), "{op} {a}: {e:?}");
    }
    let own = [
        ("outlet_network", json!({ "device": WATTBOX, "outlet": 3, "do": "off" }), "Modem"),
        ("port_network", json!({ "device": SWITCH, "port": "lan-5", "do": "name", "name": "EA-1" }), "Port 5"),
        ("port_network", json!({ "device": SWITCH, "port": "lan-5", "do": "restart" }), "EA-1"),
        ("unit_restart", json!({ "device": AMP }), "Patio Amplifier"),
    ];
    d.stand.forget();
    for (op, a, _) in &own {
        let mut a = a.clone();
        a["yes"] = json!(true);
        assert_eq!(p.run(KEY, op, a, Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty(), "refused before anything is even read");
    for (op, a, name) in own {
        let q = detail(&p.run(KEY, op, a, Run::person(0)).await.unwrap_err());
        assert_eq!(q["type"], name, "{op}");
        assert_eq!(d.err("answer", json!({ "ask": q["ask"], "yes": true, "typed": "something" })).await.code, "wrong_name");
        d.ok("answer", json!({ "ask": q["ask"], "yes": true, "typed": name })).await;
    }
    assert_eq!(d.changes(), ["POST v1/wattbox/outlet/off", "PUT v1/networking/portconfig", "POST v1/networking/cycleportpower", "POST v1/moip/rebootdevice"]);
    // A device of the map counts too, not only the name of the outlet.
    let d = Desk::on();
    d.stand.change(|w| w.links[0]["relationships"]["power"] = json!({ "parent": { "device_id": WATTBOX, "details": { "outlet": 1 } } }));
    assert_eq!(d.err("outlet_set", json!({ "device": WATTBOX, "outlet": 1, "do": "off" })).await.code, "person_only");
    assert_eq!(d.ok("outlets", json!({ "device": WATTBOX })).await["outlets"][0]["network"], true);
}

#[tokio::test(start_paused = true)]
async fn the_tests_of_a_house_and_its_numbers() {
    let d = Desk::on();
    let v = d.ok("overview", json!({ "location": MAIN })).await;
    assert_eq!((&v["online"], &v["speed"]["down"], &v["ping_house"], &v["ping_internet"]["ms"]), (&json!(8), &json!(410.0), &Value::Null, &json!(18.0)));
    let v = d.ok("totals", json!({})).await;
    assert_eq!((&v["customers"], &v["attention"], &v["unseen"]), (&json!(2), &json!(1), &json!(3)));
    assert!(d.changes().is_empty());

    let (q, v) = typed_yes(&d, "line_test", json!({ "location": MAIN, "do": "speed" })).await;
    assert!(q["says"].as_str().unwrap().contains("The line is full"));
    assert_eq!((&v["says"], &v["provider"]), (&json!("412 Mbps down, 22 Mbps up."), &json!("Example Net")));
    let (_, v) = typed_yes(&d, "line_test", json!({ "location": MAIN, "do": "ping" })).await;
    assert_eq!(v["says"], "In the house: 1 ms (192.0.2.1). Internet: 17 ms (example.com).");
    typed_yes(&d, "notices_seen", json!({})).await;
    assert_eq!(d.ok("totals", json!({})).await["unseen"], 0);
    typed_yes(&d, "map_look", json!({ "location": MAIN })).await;
    typed_yes(&d, "hub_log", json!({ "location": MAIN })).await;
    assert_eq!(d.changes(), ["POST v1/locations/speedtest", "POST v1/locations/pingtest", "PUT v2/users/notifications/ack", &format!("POST v1/locations/{MAIN}/relationship-sync"), "GET v1/hub/getlogs"]);
    d.stand.change(|w| w.hub_online = json!(false));
    for (op, a) in [("line_test", json!({ "location": MAIN, "do": "speed" })), ("hub_log", json!({ "location": MAIN }))] {
        assert!(d.err(op, a).await.message.contains("does not answer"), "{op}");
    }
}

#[tokio::test(start_paused = true)]
async fn what_happened_who_is_there_and_what_hangs_where() {
    let d = Desk::on();
    let v = d.ok("activities", json!({ "device": SWITCH })).await;
    assert_eq!((&v["items"][0]["says"], &v["items"][0]["by_person"], &v["items"][1]["by_person"]), (&json!("was renamed"), &json!(true), &json!(false)));
    assert_eq!(d.ok("activities", json!({ "location": MAIN, "of": "power" })).await["items"][0]["says"], "power changed");
    let v = d.ok("clients", json!({ "location": MAIN })).await;
    assert_eq!((&v["says"], &v["clients"][0]["name"], &v["clients"][0]["signal"], &v["clients"][1]["wifi"]), (&json!("2 on the network"), &json!("Phone"), &json!(-55), &json!(false)));
    let v = d.ok("links", json!({ "location": MAIN })).await;
    let says: Vec<&str> = v["links"].as_array().unwrap().iter().map(|l| l["says"].as_str().unwrap()).collect();
    assert!(says.contains(&"EA-1 is plugged into Rack WattBox, outlet 2") && says.contains(&"Rack Switch is plugged into Router, port 2"), "{says:?}");
    let v = d.ok("reach", json!({ "location": MAIN, "host": "192.0.2.12" })).await;
    assert_eq!((&v["there"], &v["from"]["name"]), (&json!(true), &json!("Router")));
    assert_eq!(d.ok("reach", json!({ "location": MAIN, "host": "192.0.2.99" })).await["there"], false);
    assert_eq!(d.ok("reach", json!({ "device": ROUTER, "host": "example.com", "trace": true })).await["lines"].as_array().unwrap().len(), 2);
    for host in ["", "a b", "-f", "x;reboot"] {
        assert_eq!(d.err("reach", json!({ "location": MAIN, "host": host })).await.status, 400);
    }
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn its_own_web_page_and_a_device_that_is_gone() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "device_web", json!({ "device": ROUTER })).await;
    assert!(q["says"].as_str().unwrap().contains("(port 443)"), "the safe one first");
    assert_eq!((&v["link"], &d.stand.changes()[0].body["proxyDeviceId"]), (&json!("https://made-up.example.invalid:1234"), &json!(ROUTER)));
    assert!(d.err("device_web", json!({ "device": CAMERA })).await.message.contains("no web page"));

    let printer = "aaaaaaaaaaaaaaaaaaaaaa08";
    let (q, v) = typed_yes(&d, "device_forget", json!({ "device": printer })).await;
    assert!(q["warnings"][0].as_str().unwrap().contains("The hub sees it right now"));
    assert_eq!(v["done"], true);
    assert!(d.err("device_forget", json!({ "device": SWITCH })).await.message.contains("OvrC's own gear"));
}

/// No clear answer: it is said, and the read afterwards tells what is true.
#[tokio::test(start_paused = true)]
async fn an_answer_that_gets_lost_is_looked_up() {
    let d = Desk::on();
    d.stand.lose("PUT v1/devices");
    let v = d.with_yes("device_change", json!({ "device": SWITCH, "name": "New" })).await.unwrap();
    assert_eq!((&v["clear"], &v["done"]), (&json!(false), &json!(true)));
    d.stand.instead("PUT v1/devices", Answer::Json(200, json!({})), 1);
    let v = d.with_yes("device_change", json!({ "device": SWITCH, "name": "Newer" })).await.unwrap();
    assert_eq!((&v["clear"], &v["done"]), (&json!(true), &json!(false)), "taken, and the read shows the old name");
    assert_eq!(d.changes().len(), 2);
}
