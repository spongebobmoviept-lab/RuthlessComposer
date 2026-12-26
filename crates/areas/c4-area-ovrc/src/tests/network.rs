//! The router, the hub, the power of a port and the own address of a device. `native/OVRC-FULL.md`, slice 5.
use super::*;
use crate::KEY;
use c4_ctx::{OpSet, Program, Run};

const RESERVE: &str = "PUT v1/router/dhcpreservations";

fn program(d: &Desk) -> Program {
    Program::new(d.ctx.clone(), vec![OpSet { key: KEY, ops: OPS, dispatch: |op, args, ctx| Box::pin(async move { dispatch(&op, args, &ctx).await }) }])
}
async fn typed_yes(d: &Desk, op: &str, args: Value) -> (Value, Value) {
    let q = detail(&d.err(op, args).await);
    let v = d.ok("answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] })).await;
    (q, v)
}
fn last(d: &Desk) -> Value {
    d.stand.changes().last().unwrap().body.clone()
}

#[tokio::test(start_paused = true)]
async fn a_device_always_gets_the_address_it_has_now() {
    let d = Desk::on();
    let v = d.ok("reservations", json!({ "location": MAIN })).await;
    assert_eq!((&v["router"]["id"], v["reservations"].as_array().unwrap().len(), &v["reservations"][0]["device"], &v["can_go_back"]), (&json!(ROUTER), 2, &json!(EA1), &json!(false)));
    assert_eq!((&v["networks"][0]["from"], &v["networks"][0]["hands_out"], &v["networks"][1]["hands_out"]), (&json!("192.0.2.100"), &json!(true), &json!(false)));

    let (q, v) = typed_yes(&d, "reserve", json!({ "location": MAIN, "mac": "00-0f-ff-00-00-08" })).await;
    assert_eq!(q["says"], "Let the router \"Router\" at Lake House, Main House always give \"Printer\" (00:0F:FF:00:00:08) the address 192.0.2.17?");
    assert_eq!((&q["type"], &v["done"]), (&Value::Null, &json!(true)));
    // The whole list goes back, the new one first, only the four fields, and the empty row stays away.
    assert_eq!(last(&d), json!({ "deviceId": ROUTER, "reservations": [
        { "description": "Printer", "enabled": true, "ip": "192.0.2.17", "mac": "00:0F:FF:00:00:08" }, { "description": "EA-1", "enabled": true, "ip": "192.0.2.10", "mac": "00:0F:FF:00:00:01" }, { "description": "Old thing", "enabled": true, "ip": "192.0.2.50", "mac": "00:0F:FF:00:00:77" } ] }));
    assert_eq!(d.ok("reserve", json!({ "location": MAIN, "mac": "000FFF000008" })).await["sent"], false);
    // Another address: it says what it was, and when the device takes it.
    let (q, _) = typed_yes(&d, "reserve", json!({ "device": ROUTER, "mac": "000FFF000008", "address": "192.0.2.61", "name": "Office printer" })).await;
    assert!(q["says"].as_str().unwrap().ends_with("Until now it was 192.0.2.17.") && q["warnings"].to_string().contains("asks for an address the next time"), "{q}");
    assert_eq!(last(&d)["reservations"].as_array().unwrap().len(), 3);
    let (_, v) = typed_yes(&d, "reserve", json!({ "device": ROUTER, "mac": "000FFF000077", "remove": true })).await;
    assert_eq!((&v["done"], last(&d)["reservations"].as_array().unwrap().len()), (&json!(true), 2));
    let (_, v) = typed_yes(&d, "reservations_back", json!({ "device": ROUTER })).await;
    assert_eq!((&v["done"], last(&d)["reservations"].as_array().unwrap().len()), (&json!(true), 3));
}

#[tokio::test(start_paused = true)]
async fn an_address_that_cannot_work_is_not_given() {
    let d = Desk::on();
    for (a, word) in [
        (json!({ "location": MAIN, "mac": "000FFF000008", "address": "192.0.2.10" }), "for \"EA-1\" already"), (json!({ "location": MAIN, "mac": "000FFF000008", "address": "203.0.113.9" }), "none of the networks"),
        (json!({ "location": MAIN, "mac": "000FFF000008", "address": "192.0.2.1" }), "belongs to the router"), (json!({ "location": MAIN, "mac": "000FFF000008", "address": "192.0.2.255" }), "belongs to the router"),
        (json!({ "location": MAIN, "mac": "000FFF000002" }), "the router itself"), (json!({ "location": MAIN, "mac": "000FFF0000AB" }), "Give the address"), (json!({ "location": MAIN, "mac": "000FFF0000AB", "address": "192.0.2.70" }), "Give it a name"),
        (json!({ "location": MAIN, "mac": "hello" }), "not a MAC address"), (json!({ "device": SWITCH, "mac": "000FFF000008" }), "Only a router"),
    ] {
        let e = d.err("reserve", a.clone()).await;
        assert!(e.message.contains(word), "{a}: {}", e.message);
    }
    let q = detail(&d.err("reserve", json!({ "location": MAIN, "mac": "000FFF000008", "address": "192.0.2.12" })).await);
    assert!(q["warnings"].to_string().contains("\\\"Rack Switch\\\" has this address right now"), "{q}");
    // A list the program does not know whole is not written back.
    d.stand.change(|w| drop(w.pieces.get_mut("v1/router/dhcpreservations").unwrap()["reservations"][1].as_object_mut().unwrap().remove("enabled")));
    assert_eq!(d.err("reserve", json!({ "location": MAIN, "mac": "000FFF000008" })).await.status, 501);
    assert_eq!(d.ok("reservations", json!({ "location": MAIN, "again": true })).await["known"], false);
    assert!(d.changes().is_empty());
    // A house without a router of OvrC is no error: the pages Plan and Network ask for any house.
    let v = d.ok("reservations", json!({ "location": BOAT })).await;
    assert_eq!((&v["router"], &v["reservations"]), (&Value::Null, &json!([])));
}

#[tokio::test(start_paused = true)]
async fn ovrc_takes_it_and_does_nothing() {
    let d = Desk::on();
    d.stand.change(|w| w.piece_deaf = true);
    let (_, v) = typed_yes(&d, "reserve", json!({ "location": MAIN, "mac": "000FFF000008" })).await;
    assert_eq!((&v["done"], d.stand.count(RESERVE)), (&json!(false), 1));
    assert!(v["says"].as_str().unwrap().contains("Look again before you repeat it"));
}

#[tokio::test(start_paused = true)]
async fn a_range_goes_alone_and_with_the_address_it_had() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "range_change", json!({ "device": ROUTER, "network": "1", "from": "192.0.2.120", "to": "192.0.2.180" })).await;
    assert!(q["says"].as_str().unwrap().contains("hand out 192.0.2.120 to 192.0.2.180 in the network House (VLAN 1), and not 192.0.2.100 to 192.0.2.199"), "{q}");
    assert_eq!((&q["type"], &v["done"]), (&json!("Router"), &json!(true)));
    let s = last(&d)["subnets"].clone();
    assert_eq!((&s["oldGatewayIP"], &s["leaseTime"], &s["ipRangeLow"], &s["totalIPs"]), (&json!("192.0.2.1"), &json!(1440), &json!("192.0.2.120"), &json!(100)));
    typed_yes(&d, "range_change", json!({ "device": ROUTER, "network": "192.0.2.1", "dns1": "198.51.100.53", "dns2": "198.51.100.54" })).await;
    assert_eq!((&last(&d)["subnets"]["dnsServerMode"], &last(&d)["subnets"]["dns2"]), (&json!("Static"), &json!("198.51.100.54")));
    let (_, v) = typed_yes(&d, "network_back", json!({ "device": ROUTER, "what": "ranges" })).await;
    assert_eq!((&v["done"], &last(&d)["subnets"]["dnsServerMode"], &last(&d)["subnets"]["ipRangeLow"]), (&json!(true), &json!("Proxy"), &json!("192.0.2.120")));
    for (a, b) in [("192.0.2.180", "192.0.2.120"), ("192.0.2.0", "192.0.2.9"), ("192.0.2.1", "192.0.2.9"), ("198.51.100.4", "198.51.100.9")] {
        assert_eq!(d.err("range_change", json!({ "device": ROUTER, "network": "1", "from": a, "to": b })).await.status, 400, "{a} {b}");
    }
    assert!(d.err("range_change", json!({ "device": ROUTER, "network": "20", "from": "198.51.100.4", "to": "198.51.100.9" })).await.message.contains("hands out no addresses"));
}

/// VLANs, the firewall, the forwards: one thing changes, and everything else goes back as it came.
#[tokio::test(start_paused = true)]
async fn one_thing_changes_and_the_rest_goes_back_as_it_was() {
    let d = Desk::on();
    let read = d.ok("router", json!({ "device": ROUTER })).await;
    assert_eq!((&read["vlans"][1]["name"], &read["protocols"], &read["forwards"][0]["by_itself"], &read["internet"][0]["can_change"]), (&json!("Guests"), &json!(["tcp", "both"]), &json!(true), &json!(true)));
    assert_eq!(read["firewall"].as_array().unwrap().len(), 7, "a switch OvrC does not show is not made up");

    typed_yes(&d, "vlan_change", json!({ "device": ROUTER, "vlan": 20, "routing": true })).await;
    let v = last(&d)["vlanConfig"].clone();
    assert_eq!((&v[1]["interVLANRouting"], &v[1]["port"][0]["tagState"], &v[0]["description"]), (&json!(true), &json!("Tagged"), &json!("House")));

    let (q, _) = typed_yes(&d, "firewall_change", json!({ "device": ROUTER, "what": "blockWAN", "on": false })).await;
    assert!(q["warnings"].to_string().contains("more open to the internet"));
    let f = last(&d)["firewallConfig"].clone();
    assert_eq!((&f["blockWAN"], &f["made up"], &f["dmzIP"], &f["enableSPI"]), (&json!(false), &json!(7), &json!(""), &json!(true)));
    assert!(d.err("firewall_change", json!({ "device": ROUTER, "what": "remoteManagement", "on": true })).await.message.contains("at which port"));
    assert_eq!(d.err("firewall_change", json!({ "device": ROUTER, "what": "pptpPassthrough", "on": true })).await.status, 501);
    assert_eq!(d.err("firewall_change", json!({ "device": ROUTER, "what": "enableDMZ", "on": true })).await.status, 400);

    let (q, _) = typed_yes(&d, "forward_change", json!({ "device": ROUTER, "do": "add", "name": "Recorder", "address": "192.0.2.61", "port": 8000, "port_to": 8002, "inside": 9000, "protocol": "TCP" })).await;
    assert!(q["says"].as_str().unwrap().contains("Everybody on the internet"), "{q}");
    let b = last(&d);
    assert_eq!(b["rules"][0], json!({ "description": "Recorder", "enabled": true, "internalIP": "192.0.2.61", "internalPortRangeStart": 9000, "internalPortRangeEnd": 9002, "externalPortRangeStart": 8000, "externalPortRangeEnd": 8002, "protocol": "tcp", "wanPort": 0, "wanPortName": "WAN 1", "externalIp": "WAN 1" }));
    assert_eq!((b["rules"].as_array().unwrap().len(), &b["rules"][1]["source"]), (2, &json!("upnp")));
    assert!(d.err("forward_change", json!({ "device": ROUTER, "do": "add", "name": "B", "address": "192.0.2.61", "port": 8001 })).await.message.contains("used by \"Recorder\""));
    typed_yes(&d, "forward_change", json!({ "device": ROUTER, "do": "off", "name": "Recorder", "port": 8000 })).await;
    assert_eq!(last(&d)["rules"][0]["enabled"], false);
    let (_, v) = typed_yes(&d, "forward_change", json!({ "device": ROUTER, "do": "remove", "name": "Recorder", "port": 8000 })).await;
    assert_eq!((&v["done"], last(&d)["rules"].as_array().unwrap().len()), (&json!(true), 1));

    let (q, _) = typed_yes(&d, "auto_restart", json!({ "device": ROUTER, "on": true })).await;
    assert!(q["says"].as_str().unwrap().contains("at 03:00 on made-up-day"), "{q}");
    assert_eq!(last(&d), json!({ "deviceId": ROUTER, "enabled": true, "time": "03:00", "weekdays": ["made-up-day"] }));
}

#[tokio::test(start_paused = true)]
async fn the_line_to_the_internet_wants_the_name_of_the_house_and_no_password_goes_through() {
    let d = Desk::on();
    let a = json!({ "device": ROUTER, "dhcp": false, "address": "198.51.100.20", "mask": "255.255.255.0", "gateway": "198.51.100.1", "dns1": "198.51.100.53" });
    let (q, v) = typed_yes(&d, "internet_change", a.clone()).await;
    assert_eq!((&q["type"], &v["done"]), (&json!("Main House"), &json!(true)));
    let p = last(&d)["wanPorts"][0].clone();
    assert_eq!((&p["dnsMode"], &p["staticConnection"]["ip"], &p["name"], &p["mtu"], &p["vlanID"], &p["useStaticDNS"]), (&json!("STATIC"), &json!("198.51.100.20"), &json!("WAN 1"), &json!(1500), &json!(0), &json!(true)));
    let (_, v) = typed_yes(&d, "network_back", json!({ "device": ROUTER, "what": "internet" })).await;
    assert_eq!((&v["done"], &last(&d)["wanPorts"][0]["dnsMode"]), (&json!(true), &json!("DHCP")));
    let mut far = a.clone();
    far["gateway"] = json!("192.0.2.1");
    assert!(d.err("internet_change", far).await.message.contains("could not reach it"));
    // PPPoE: the read has the password of the provider.
    d.stand.forget();
    d.stand.change(|w| {
        let p = &mut w.pieces.get_mut("v2/router/wansettings").unwrap()["wanPorts"][0];
        (p["connection"], p["username"], p["password"]) = (json!("PPPOE"), json!("made-up-user"), json!("MADE-UP-PPP"));
    });
    assert!(d.err("internet_change", a).await.message.contains("PPPoE"));
    let v = d.ok("router", json!({ "device": ROUTER, "again": true })).await;
    assert!(v["internet"][0]["can_change"] == false && !v.to_string().contains("MADE-UP-PPP") && !v.to_string().contains("made-up-user"));
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_own_address_of_a_device_and_its_clock() {
    let d = Desk::on();
    let v = d.ok("device_net", json!({ "device": SWITCH })).await;
    assert_eq!((&v["networks"][0]["dhcp"], &v["networks"][0]["address"], &v["clock"]["zone"]), (&json!(true), &json!("192.0.2.12"), &json!("America/Chicago")));
    let a = json!({ "device": SWITCH, "dhcp": false, "address": "192.0.2.62", "mask": "255.255.255.0", "gateway": "192.0.2.1", "dns1": "192.0.2.1" });
    let (q, v) = typed_yes(&d, "address_change", a.clone()).await;
    assert_eq!((&q["type"], &v["done"]), (&json!("Rack Switch"), &json!(true)));
    let b = last(&d);
    assert_eq!((&b["deviceName"], &b["interfaces"][0]["name"], &b["interfaces"][0]["dhcpEnabled"], &b["interfaces"][0]["dnsServers"]), (&json!(""), &json!("eth0"), &json!(false), &json!(["192.0.2.1", ""])));
    let mut taken = a.clone();
    taken["address"] = json!("192.0.2.13");
    assert!(d.err("address_change", taken).await.message.contains("Rack WattBox"));
    d.stand.device(SWITCH, |v| v["platform"] = json!("AccessNetworksWAP"));
    assert_eq!(d.err("address_change", a).await.status, 501);
}

#[tokio::test(start_paused = true)]
async fn what_the_hub_looks_at() {
    let d = Desk::on();
    let v = d.ok("hub_care", json!({ "location": MAIN })).await;
    assert_eq!((&v["load"], &v["memory"], &v["auto_claim"], &v["filter"]["on"], &v["ports"][0]["port"]), (&json!(12.5), &json!(25.0), &json!(true), &json!(false), &json!(80)));
    assert_eq!((&v["clocks"][0]["what"], &v["clocks"][0]["every_says"], &v["clocks"][0]["by_name"], &v["clocks"][3]["can_by"]), (&json!("search"), &json!("once a day"), &json!("Router"), &json!(false)));

    typed_yes(&d, "hub_watch", json!({ "location": MAIN, "port": 8443, "name": "Recorder", "protocol": "https" })).await;
    assert_eq!(last(&d), json!({ "deviceId": ROUTER, "ports": [{ "desc": "Web", "port": 80, "protocol": "HTTP" }, { "desc": "Recorder", "port": 8443, "protocol": "HTTPS" }] }));
    assert_eq!(d.err("hub_watch", json!({ "location": MAIN, "port": 80, "name": "Web" })).await.status, 409);
    let (q, _) = typed_yes(&d, "hub_watch", json!({ "location": MAIN, "vlan": 20, "remove": true })).await;
    assert!(q["warnings"].to_string().contains("restarts the hub"));
    assert_eq!(last(&d)["vlans"], json!([]));

    let (_, v) = typed_yes(&d, "auto_claim", json!({ "location": MAIN, "on": false })).await;
    assert_eq!((&v["done"], last(&d)), (&json!(true), json!({ "disable": true })));
    let (_, v) = typed_yes(&d, "filter_change", json!({ "location": MAIN, "on": true, "level": "medium" })).await;
    assert_eq!((&v["done"], last(&d)), (&json!(true), json!({ "locationId": MAIN, "enableContentFiltering": true, "contentFilteringOption": "MEDIUM" })));
    let (q, v) = typed_yes(&d, "hub_clock", json!({ "location": MAIN, "what": "ping_internet", "every": 21600 })).await;
    assert_eq!((&q["type"], &v["done"], &last(&d)["wanPingTest"]["frequency"], &last(&d)["speedTest"]["frequency"]), (&json!("Main House"), &json!(true), &json!("21600"), &json!(86400)));
    assert_eq!(d.err("hub_clock", json!({ "location": MAIN, "what": "speed", "every": 60 })).await.status, 400);
    d.stand.change(|w| w.hub_online = json!(false));
    assert!(d.err("hub_watch", json!({ "location": MAIN, "port": 81, "name": "A" })).await.message.contains("does not answer"));
}

#[tokio::test(start_paused = true)]
async fn the_power_of_a_port() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "port_power", json!({ "device": SWITCH, "port": "lan-3", "on": false })).await;
    assert!(q["says"].as_str().unwrap().contains("stays off until somebody switches it on again"), "{q}");
    let sent = last(&d);
    assert_eq!((&v["done"], sent["settings"].as_array().unwrap().len(), &sent["settings"][2]["maxPowerAllocation"], &sent["settings"][3]["maxPowerAllocation"]), (&json!(true), 7, &json!("DISABLED"), &json!("AUTO")));
    let ports = d.ok("ports", json!({ "device": SWITCH })).await;
    let p = ports["ports"].as_array().unwrap().iter().find(|p| p["port"] == "lan-3").unwrap();
    assert_eq!((&p["powered"], &p["can_restart"], &p["can_power"]), (&json!(false), &json!(false), &json!(true)));
    typed_yes(&d, "port_power", json!({ "device": SWITCH, "port": "lan-3", "on": true })).await;
    assert_eq!(d.ok("port_power", json!({ "device": SWITCH, "port": "lan-3", "on": true })).await["sent"], false);
    // What the house needs, or nobody knows: a person, with the name typed.
    d.stand.forget();
    assert_eq!(d.err("port_power", json!({ "device": SWITCH, "port": "lan-5", "on": false })).await.code, "person_only");
    assert!(d.changes().is_empty());
    let (q, _) = typed_yes(&d, "port_network", json!({ "device": SWITCH, "port": "lan-5", "do": "off" })).await;
    assert!(!q["type"].is_null());
}

/// Rule 9 and 10 of `OVRC-FULL.md`, section 5.
#[tokio::test]
async fn an_ai_changes_nothing_that_can_cut_the_house_off() {
    let d = Desk::on();
    let p = program(&d);
    for (op, a) in [
        ("range_change", json!({ "device": ROUTER, "network": "1" })), ("vlan_change", json!({ "device": ROUTER, "vlan": 20, "name": "X" })), ("firewall_change", json!({ "device": ROUTER, "what": "blockWAN", "on": false })), ("forward_change", json!({ "device": ROUTER, "do": "off", "name": "Game", "port": 3074 })),
        ("internet_change", json!({ "device": ROUTER, "dhcp": true })), ("auto_restart", json!({ "device": ROUTER, "on": true })), ("network_back", json!({ "device": ROUTER, "what": "firewall" })), ("address_change", json!({ "device": SWITCH, "dhcp": true })), ("hub_clock", json!({ "location": MAIN, "what": "search", "every": 3600 })),
        ("port_network", json!({ "device": SWITCH, "port": "lan-5", "do": "off" })),
    ] {
        let mut a = a;
        a["yes"] = json!(true);
        assert_eq!(p.run(KEY, op, a, Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty(), "refused before anything is even read");
    // A fixed address may be asked for, and the yes stays a person's.
    let q = detail(&p.run(KEY, "reserve", json!({ "location": MAIN, "mac": "000FFF000008", "yes": true }), Run::ai(0)).await.unwrap_err());
    assert_eq!(p.run(KEY, "answer", json!({ "ask": q["ask"], "yes": true }), Run::ai(0)).await.unwrap_err().code, "person_only");
    assert!(d.changes().is_empty());
}
