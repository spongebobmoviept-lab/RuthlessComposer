//! Writes down what the real engine says in the made-up house, for the screen tests:
//!
//!     C4NET_RECORD=$PWD/crates/ui-net/tests/house.json tools/house.sh cargo test -p c4-area-net --test record
//!
//! So the screens are tested with true answers, and nobody has to write them by hand. Everything
//! in the house is invented; the name of this computer is replaced, and no password is written.
mod common;
use c4_ctx::{Value, json};
use common::{Bench, dhcp_server, house};
use std::time::Duration;

/// The name of this computer becomes "laptop", also inside of texts.
fn hide(v: &mut Value, name: &str) {
    match v {
        Value::String(s) if s.contains(name) && !name.is_empty() => *s = s.replace(name, "laptop"),
        Value::Array(a) => a.iter_mut().for_each(|v| hide(v, name)),
        Value::Object(o) => o.values_mut().for_each(|v| hide(v, name)),
        _ => {}
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_house_says() {
    let Some(file) = std::env::var_os("C4NET_RECORD") else { return };
    assert!(house(), "only in the made-up house");
    let b = Bench::new("record");
    let nap = |ms| tokio::time::sleep(Duration::from_millis(ms));
    let said: std::cell::RefCell<Vec<Value>> = Default::default();
    // `key`: which one it is, without a sign-in or a word that opens something.
    let note = |op: &str, key: &str, ok: Value| said.borrow_mut().push(json!({ "op": op, "key": key, "ok": ok }));
    // What the engine says when it does not do it.
    let not = |op: &str, key: &str, r: Result<Value, c4_ctx::AreaError>| { let e = r.expect_err(op); said.borrow_mut().push(json!({ "op": op, "key": key, "error": [e.status, e.code, e.message, e.detail] })) };
    let sign = |ip: &str| json!({ "address": ip, "user": "viewer", "password": "made-up-word" });
    let wrong = |ip: &str| json!({ "address": ip, "user": "viewer", "password": "not-the-word" });

    note("networks", "", b.ok("networks", json!({})).await);
    b.ok("scan_start", json!({ "speed": "fast" })).await;
    let list = b.ok("devices", json!({ "wait": true })).await;
    let me = list["devices"].as_array().unwrap().iter().find(|d| d["facts"]["role"].to_string().contains("this computer")).map(|d| d["name"].as_str().unwrap().to_string()).unwrap_or_default();
    let mut found = json!({ "devices": list["devices"], "status": list["status"] });
    hide(&mut found, &me);
    // Everything that there is a sign of by now, and one that a person added.
    b.ok("network_add", json!({ "range": "10.88.0.0/24" })).await;
    note("networks", "scanned", b.ok("networks", json!({})).await);
    note("port_check", "", b.ok("port_check", json!({ "address": "10.77.0.10", "ports": "more", "wait": true })).await);
    note("dhcp_check", "", { let _two = (dhcp_server(1), dhcp_server(9)); b.ok("dhcp_check", json!({})).await });
    b.ok("way_start", json!({ "target": "203.0.113.9" })).await;
    nap(9000).await;
    note("way", "", b.ok("way_stop", json!({})).await);
    // Refused before anything is sent.
    not("scan_start", "public", b.run("scan_start", json!({ "ranges": "192.0.2.0/24" })).await);
    not("scan_start", "outside", b.run("scan_start", json!({ "ranges": "172.20.5.0/24" })).await);

    for ip in ["10.77.0.20", "10.77.0.21", "10.77.0.22"] {
        note("camera", ip, b.ok("camera", json!({ "address": ip })).await);
        note("camera_sign_in", ip, b.ok("camera_sign_in", sign(ip)).await);
    }
    not("camera_sign_in", "wrong", b.run("camera_sign_in", wrong("10.77.0.21")).await);
    note("camera_picture", "", b.ok("camera_picture", json!({ "address": "10.77.0.20" })).await);
    note("stream_test", "good", b.ok("stream_test", json!({ "url": "rtsp://10.77.0.22:554/main", "seconds": 2 })).await);
    note("stream_test", "bad", b.ok("stream_test", json!({ "url": "rtsp://10.77.0.22/wrong" })).await);

    b.ok("watch_start", json!({ "targets": ["10.77.0.10", "203.0.113.9", "10.77.0.99"], "every": 200 })).await;
    let mut hub = b.ctx.hub();
    let mut events = |name: &str| std::iter::from_fn(|| hub.try_recv().ok()).filter(|m| m.name == name).map(|m| m.data.clone()).collect::<Vec<_>>();
    note("trace", "", b.ok("trace", json!({ "target": "203.0.113.9" })).await);
    let steps = events("net.trace");
    note("trace", "refused", b.ok("trace", json!({ "target": "203.0.113.70" })).await);
    note("dns", "", b.ok("dns", json!({ "name": "rack-switch.example", "servers": ["10.77.0.1", "10.77.0.2"] })).await);
    note("dns", "nobody", b.ok("dns", json!({ "name": "not-there.example", "servers": ["10.77.0.1"] })).await);
    nap(5000).await;
    note("watches", "", b.ok("watches", json!({ "minutes": 5, "points": 700 })).await);
    b.ok("watch_stop", json!({ "forget": true })).await;

    let mut wifi = b.ok("wifi", json!({ "again": false })).await;
    let id = wifi["networks"].as_array().unwrap().iter().find(|n| n["joined"] == true).unwrap_or(&wifi["networks"][0])["id"].clone();
    for _ in 0..4 {
        wifi = b.ok("wifi", json!({ "again": true, "trace": id })).await;
        nap(700).await;
    }
    note("wifi", "", wifi);

    note("speed_test", "", b.ok("speed_test", json!({ "to": "internet", "megabytes": 60, "seconds": 4 })).await);
    let rates = events("net.speed");
    not("speed_test", "guest", b.run("speed_test", json!({ "to": "internet", "server": "http://10.77.0.1" })).await);

    note("listen", "", b.ok("listen", json!({ "kind": "udp", "port": 5514 })).await);
    note("speed_serve", "", b.ok("speed_serve", json!({})).await);
    let folder = std::env::temp_dir().join(format!("c4net-share-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("firmware.bin"), "made up").unwrap();
    note("share_folder", "", b.ok("share_folder", json!({ "kind": "web", "folder": folder, "port": 8099 })).await);
    let s = std::net::UdpSocket::bind("10.77.0.50:0").unwrap();
    s.send_to(b"<134>Dec 23 02:14:07 rack-switch port 7: link down", "10.77.0.50:5514").unwrap();
    s.send_to(&[2, 0xff, 0, 0x41, 3], "10.77.0.50:5514").unwrap();
    nap(300).await;
    let mut services = b.ok("services", json!({})).await;
    hide(&mut services, &folder.display().to_string());
    note("services", "", services);
    b.ok("service_stop", json!({})).await;
    let _ = std::fs::remove_dir_all(folder);

    b.ok("announcements", json!({ "on": true, "search": true })).await;
    nap(7000).await;
    note("announcements", "", b.ok("announcements", json!({})).await);
    b.ok("announcements", json!({ "on": false })).await;
    for ip in ["10.77.0.10", "10.77.0.13", "10.77.0.99"] {
        note("controller_check", ip, b.ok("controller_check", json!({ "address": ip })).await);
    }

    not("outlets", "sign in", b.run("outlets", json!({ "address": "10.77.0.60" })).await);
    not("outlet_sign_in", "wrong", b.run("outlet_sign_in", wrong("10.77.0.60")).await);
    b.ok("outlet_sign_in", sign("10.77.0.60")).await;
    note("outlets", "", b.ok("outlets", json!({ "address": "10.77.0.60" })).await);
    note("leases", "10.77.0.1", b.ok("leases", json!({ "router": "10.77.0.1" })).await);
    not("leases", "sign in", b.run("leases", json!({ "router": "10.77.0.4" })).await);
    not("leases", "plain", b.run("leases", json!({ "router": "10.77.0.2" })).await);
    not("router_sign_in", "wrong", b.run("router_sign_in", wrong("10.77.0.4")).await);
    b.ok("router_sign_in", sign("10.77.0.4")).await;
    note("leases", "10.77.0.4", b.ok("leases", json!({ "router": "10.77.0.4" })).await);
    for (user, password) in [("spare", "made-up-word"), ("door", "made-up-word"), ("spare", "wrong")] {
        let key = if password == "wrong" { "wrong" } else { user };
        note("sip_test", key, b.ok("sip_test", json!({ "server": "10.77.0.61", "user": user, "password": password })).await);
    }
    note("sip_call_test", "", b.ok("sip_call_test", json!({ "server": "10.77.0.61", "user": "spare", "password": "made-up-word" })).await);

    note("web_request", "", b.ok("web_request", json!({ "url": "https://10.77.0.42/" })).await);
    let ask = |more: Value| { let mut a = json!({ "address": "10.77.0.2", "community_secret": "example-word" }); a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); a };
    not("snmp_walk", "wrong", b.run("snmp_walk", json!({ "address": "10.77.0.2", "community_secret": "not-the-word" })).await);
    note("switch_ports", "", b.ok("switch_ports", ask(json!({}))).await);
    note("snmp_walk", "", b.ok("snmp_walk", ask(json!({ "root": "1.3.6.1.2.1.1" }))).await);

    let t = b.ok("term_open", json!({ "kind": "telnet", "host": "10.77.0.12", "cols": 90, "rows": 24 })).await;
    nap(400).await;
    b.ok("term_send", json!({ "id": t["id"], "secret": "status\r" })).await;
    nap(400).await;
    note("term_screen", "", b.ok("term_screen", json!({ "id": t["id"] })).await);
    note("terms", "", b.ok("terms", json!({})).await);
    b.ok("term_close", json!({ "id": t["id"] })).await;

    let mut said = said.into_inner();
    said.iter_mut().for_each(|v| hide(v, &me));
    let at = chrono::Utc::now().timestamp_millis();
    let text = serde_json::to_string(&json!({ "at": at, "said": said, "devices": found["devices"], "scan": found["status"], "trace": steps, "speed": rates })).unwrap();
    assert!(!text.contains("made-up-word") && !text.contains("not-the-word") && !text.contains("example-word"), "no password in the file");
    std::fs::write(file, text).unwrap();
}
