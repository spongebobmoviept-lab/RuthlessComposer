//! UniFi consoles, only against the made-up one (`src/unifi_stand_in.rs`). Nothing here leaves this computer.
mod common;
use c4_area_net::unifi_stand_in::{self as stand_in, HOUSE, KEY, READ_ONLY, SWITCH};
use c4_ctx::{Value, json};
use common::Bench;

async fn open(name: &str) -> (Bench, stand_in::Console) {
    let b = Bench::new(name);
    let c = stand_in::start(&b.ctx).await;
    b.ok("unifi_sign_in", json!({ "key_secret": KEY })).await;
    (b, c)
}
fn find<'a>(v: &'a Value, list: &str, key: &str, is: Value) -> &'a Value {
    v[list].as_array().unwrap().iter().find(|x| x[key] == is).unwrap_or_else(|| panic!("no {key} {is}: {v:#}"))
}

/// Found on a real account with 20 consoles: an AI got their long ids hidden, as if they were passwords, and reached two.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_id_gets_through_to_an_ai() {
    let b = Bench::new("unifi-long");
    let c = stand_in::start(&b.ctx).await;
    let long = format!("{}:123456789", "70A7410000000000".repeat(5));
    c.0.lock().unwrap().hosts.extend([json!({ "id": long, "reportedState": { "name": "Shop" } }), json!({ "id": "CCCC0003:3", "reportedState": { "name": "Twin" } }), json!({ "id": "DDDD0004:4", "reportedState": { "name": "Twin" } })]);
    b.ok("unifi_sign_in", json!({ "key_secret": KEY })).await;
    let v = b.ok("unifi_consoles", json!({})).await;
    assert_eq!(c4_ctx::log::redact_json(&v), v, "nothing of it is hidden");
    assert_ne!(c4_ctx::log::redact_json(&json!({ "id": long })), json!({ "id": long }), "the long one would be");
    let id = find(&v, "consoles", "name", json!("Shop"))["id"].as_str().unwrap().to_string();
    // The made-up service only knows one house, so the others are asked for and not found there: that is another answer than "no such console".
    for by in [id.as_str(), long.as_str(), "shop"] {
        let _ = b.run("unifi_devices", json!({ "console": by })).await;
        assert!(c.times(&format!("consoles/{}", long.replace(':', "%3A"))) + c.times(&format!("consoles/{long}")) > 0, "{by}");
    }
    let x = b.run("unifi_devices", json!({ "console": "Twin" })).await.unwrap_err();
    assert_eq!(x.code, "not_found", "two are called that: nobody guesses which");
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_and_out() {
    let b = Bench::new("unifi-sign");
    let c = stand_in::start(&b.ctx).await;
    assert_eq!(b.ok("unifi_consoles", json!({})).await, json!({ "signed_in": false, "consoles": [] }));
    assert_eq!(b.run("unifi_devices", json!({})).await.unwrap_err().code, "sign_in_needed");
    assert_eq!(c.times(""), 0, "signed out, nobody is asked");
    assert_eq!(b.run("unifi_sign_in", json!({ "key_secret": "two words" })).await.unwrap_err().code, "bad_request");
    let x = b.run("unifi_sign_in", json!({ "key_secret": "wrong-made-up-key" })).await.unwrap_err();
    assert!(x.code == "sign_in_refused" && !format!("{x:?}").contains("wrong-made-up-key"), "{x:?}");
    assert_eq!(b.ok("unifi_consoles", json!({})).await["signed_in"], false, "a refused key is not kept");
    // The consoles come in pages.
    c.0.lock().unwrap().hosts.push(json!({ "id": "BBBB0002:2", "reportedState": null }));
    let v = b.ok("unifi_sign_in", json!({ "key_secret": format!(" {KEY}\n") })).await;
    assert_eq!((v["consoles"].as_i64(), v["kept"].as_str()), (Some(2), Some("until the program closes")));
    let v = b.ok("unifi_consoles", json!({})).await;
    assert_eq!(v["consoles"], json!([{ "id": HOUSE, "name": "Example House" }, { "id": "BBBB0002:2", "name": "UniFi console" }]));
    // Two consoles: which one has to be said, and only one of this key.
    assert_eq!(b.run("unifi_devices", json!({})).await.unwrap_err().code, "bad_request");
    assert_eq!(b.run("unifi_devices", json!({ "console": "../../hosts" })).await.unwrap_err().code, "not_found");
    b.ok("unifi_devices", json!({ "console": HOUSE })).await;
    let v = b.ok("sign_ins", json!({})).await.to_string();
    assert!(v.contains("unifi:api.ui.com") && !v.contains(KEY));
    b.ok("unifi_sign_out", json!({})).await;
    assert_eq!(b.ok("unifi_consoles", json!({})).await["signed_in"], false);
    // A key that somebody took away at UniFi is thrown away, with the reason.
    b.ok("unifi_sign_in", json!({ "key_secret": KEY })).await;
    c.0.lock().unwrap().dead = true;
    let v = b.ok("unifi_consoles", json!({ "again": true })).await;
    assert!(v["signed_in"] == false && v["why"].as_str().unwrap().contains("Paste a new one"), "{v}");
    let n = c.times("");
    assert_eq!(b.ok("unifi_consoles", json!({ "again": true })).await["signed_in"], false);
    assert_eq!(c.times(""), n, "it is not tried twice");
    let mut files = vec![];
    fn all(d: &std::path::Path, out: &mut Vec<String>) { for f in std::fs::read_dir(d).into_iter().flatten().flatten() { if f.path().is_dir() { all(&f.path(), out) } else { out.push(String::from_utf8_lossy(&std::fs::read(f.path()).unwrap()).into_owned()) } } }
    all(&b.dir, &mut files);
    assert!(files.iter().all(|f| !f.contains(KEY)), "the key is in no file");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_plugged_in_where() {
    let (b, c) = open("unifi-ports").await;
    let v = b.ok("unifi_devices", json!({})).await;
    assert_eq!(v["devices"].as_array().unwrap().len(), 3, "both pages: {v:#}");
    let sw = find(&v, "devices", "mac", json!(SWITCH));
    assert_eq!((sw["kind"].as_str(), sw["ports"].as_i64(), sw["only_person"].as_bool()), (Some("switch"), Some(8), Some(true)));
    let ap = find(&v, "devices", "name", json!("Hall Wi-Fi"));
    assert_eq!((ap["kind"].as_str(), ap["wifi"].as_i64(), ap["only_person"].as_bool()), (Some("access-point"), Some(1), Some(false)), "{ap:#}");
    let v = b.ok("unifi_ports", json!({ "device": "245a4c100005" })).await;
    let p = |n: i64| find(&v, "ports", "port", json!(n)).clone();
    // The camera: a name from the official list, its power, and an AI may restart it.
    assert_eq!((p(1)["on"][0]["name"].as_str(), p(1)["on"][0]["mac"].as_str(), p(1)["watts"].as_f64(), p(1)["speed"].as_i64(), p(1)["only_person"].as_bool()), (Some("cam-20"), Some("BC:AD:28:10:00:20"), Some(6.4), Some(1000), Some(false)), "{v:#}");
    // An access point is no client: it is known by the port's own memory.
    assert!(p(2)["on"][0]["name"] == "Hall Wi-Fi" && p(2)["network"] == true);
    assert!(p(3)["only_person"] == true && p(3)["why_person"].as_str().unwrap().contains("controller"), "{v:#}");
    assert_eq!((p(4)["slow"].as_bool(), p(1)["slow"].as_bool()), (Some(true), Some(false)));
    // No link: what was there last, and that nobody knows more.
    assert_eq!((p(5)["up"].as_bool(), p(5)["speed"].is_null(), p(5)["last"].as_str(), p(5)["only_person"].as_bool()), (Some(false), true, Some("cam-21"), Some(true)));
    assert!(p(6)["on"] == json!([]) && p(6)["why_person"].as_str().unwrap().contains("nobody knows"));
    assert_eq!((p(7)["can_restart"].as_bool(), p(8)["why_network"].as_str()), (Some(false), Some("it is this device's own line to the network")));

    let v = b.ok("unifi_links", json!({})).await;
    let mut l = find(&v, "links", "device", json!("BC:AD:28:10:00:20")).clone();
    l.as_object_mut().unwrap().remove("says");
    assert_eq!(l, json!({ "device": "BC:AD:28:10:00:20", "name": "cam-20", "on": SWITCH, "on_name": "Rack Pro 8", "cable": "network", "socket": 1 }));
    assert_eq!(find(&v, "links", "name", json!("Hall Wi-Fi"))["socket"], 2);
    assert!(v["known"] == true && v["links"].as_array().unwrap().len() == 5, "the switch is not plugged into its own access point: {v:#}");

    let v = b.ok("unifi_outlets", json!({})).await;
    assert_eq!(v["devices"][0]["outlets"], json!([{ "outlet": 1, "name": "Modem", "on": true, "watts": 9.5, "amps": null, "volts": null }, { "outlet": 2, "name": "Fan", "on": false, "watts": null, "amps": null, "volts": null }]));
    assert_eq!(c.times("stat/device"), 1, "four questions, one look");
    b.ok("unifi_links", json!({ "again": true })).await;
    assert_eq!(c.times("stat/device"), 2);
    assert!(c.changes().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn fixed_addresses() {
    let (b, c) = open("unifi-addresses").await;
    let v = b.ok("unifi_addresses", json!({})).await;
    let line = |v: &Value, mac: &str| find(v, "leases", "mac", json!(mac)).clone();
    assert_eq!((line(&v, "00:0F:FF:10:00:10")["fixed"].as_bool(), line(&v, "BC:AD:28:10:00:20")["fixed"].as_bool(), line(&v, "00:11:22:33:44:66")["active"].as_bool()), (Some(true), Some(false), Some(false)));
    assert!(v["router"] == false && v["says"].as_str().unwrap().contains("no router of its own"));
    let fix = |mac: &str, ip: &str, yes: bool| b.run("unifi_address_fix", json!({ "mac": mac, "address": ip, "confirm": yes }));
    let x = fix("BC:AD:28:10:00:20", "10.77.0.25", false).await.unwrap_err();
    assert!(x.code == "conflict" && x.message.contains("It has 10.77.0.20 now") && x.detail.unwrap()["confirm"] == "confirm");
    assert!(c.changes().is_empty(), "nothing without a yes");
    // Another device has it: reserved, connected, or a UniFi device.
    for (ip, who) in [("10.77.0.10", "core3"), ("10.77.0.32", "roku"), ("10.77.0.6", "Hall Wi-Fi")] {
        let x = fix("BC:AD:28:10:00:20", ip, true).await.unwrap_err();
        assert!(x.message.contains(who), "{x:?}");
    }
    assert_eq!(fix("BC:AD:28:10:00:20", "8.8.8.8", true).await.unwrap_err().code, "bad_request");
    assert_eq!(fix("BC:AD:28:10:00:99", "10.77.0.99", true).await.unwrap_err().code, "not_found");
    assert!(c.changes().is_empty());
    // Without an address: the one it has. Only what is different is sent.
    let v = b.ok("unifi_address_fix", json!({ "mac": "bcad28100020", "confirm": true })).await;
    assert_eq!((v["lease"]["ip"].as_str(), v["lease"]["fixed"].as_bool(), v["was"].is_null()), (Some("10.77.0.20"), Some(true), true));
    let put = c.changes().remove(0);
    assert_eq!((put.0.as_str(), &put.2), ("PUT", &json!({ "use_fixedip": true, "fixed_ip": "10.77.0.20", "network_id": "net1" })));
    assert!(put.1.ends_with("/proxy/network/api/s/default/rest/user/u1"));
    assert_eq!(fix("BC:AD:28:10:00:20", "10.77.0.20", true).await.unwrap()["already"], true);
    let v = fix("BC:AD:28:10:00:20", "10.77.0.25", true).await.unwrap();
    assert_eq!((v["was"]["ip"].as_str(), &c.changes()[1].2), (Some("10.77.0.20"), &json!({ "fixed_ip": "10.77.0.25" })));
    // Free again.
    let free = |yes: bool| b.run("unifi_address_free", json!({ "mac": "BC:AD:28:10:00:20", "confirm": yes }));
    assert!(free(false).await.unwrap_err().message.contains("cam-20"));
    free(true).await.unwrap();
    assert_eq!(c.changes()[2].2, json!({ "use_fixedip": false }));
    assert_eq!(line(&b.ok("unifi_addresses", json!({})).await, "BC:AD:28:10:00:20")["fixed"], false, "read anew after a change");
    assert_eq!(free(true).await.unwrap_err().code, "bad_request");
    // A console that says yes and does nothing.
    c.0.lock().unwrap().lazy = true;
    assert_eq!(fix("BC:AD:28:10:00:20", "10.77.0.20", true).await.unwrap_err().code, "not_confirmed");
}

#[tokio::test(flavor = "multi_thread")]
async fn restarting() {
    let (b, c) = open("unifi-restart").await;
    let go = |op: &'static str, device: &str, port: Option<i64>, yes: bool| b.run(op, json!({ "device": device, "port": port, "confirm": yes }));
    let x = go("unifi_restart", SWITCH, Some(1), false).await.unwrap_err();
    assert!(x.code == "conflict" && x.message.contains("\"cam-20\" loses its power"), "{x:?}");
    // The controller, an access point, one nobody knows, and one without a link: only a person.
    for n in [2, 3, 5, 6] {
        assert_eq!(go("unifi_restart", SWITCH, Some(n), true).await.unwrap_err().code, "person_only", "port {n}");
    }
    let x = go("unifi_network_restart", SWITCH, Some(5), false).await.unwrap_err();
    assert!(x.message.contains("Nothing takes power from it right now") && x.message.contains("Seen there last: \"cam-21\"") && x.detail.unwrap()["type_name"] == true);
    // No power there, or the official service does not see it.
    assert_eq!(go("unifi_network_restart", SWITCH, Some(7), true).await.unwrap_err().code, "conflict");
    assert_eq!(go("unifi_restart", SWITCH, Some(4), true).await.unwrap_err().status, 501);
    assert_eq!(go("unifi_restart", SWITCH, Some(9), true).await.unwrap_err().code, "not_found");
    // Whole devices: the switch carries the controller; the access point only a telephone.
    assert_eq!(go("unifi_restart", SWITCH, None, true).await.unwrap_err().code, "person_only");
    let x = go("unifi_restart", "24:5A:4C:10:00:06", None, false).await.unwrap_err();
    assert!(x.message.contains("Phone of Sam"), "{x:?}");
    assert!(c.changes().is_empty(), "nothing went out so far");
    assert_eq!(go("unifi_restart", SWITCH, Some(1), true).await.unwrap()["sent"], true);
    go("unifi_restart", "24:5A:4C:10:00:06", None, true).await.unwrap();
    go("unifi_network_restart", SWITCH, None, true).await.unwrap();
    let sent: Vec<_> = c.changes().into_iter().map(|(m, p, v)| (m, p.split("integration/v1/").nth(1).unwrap().to_string(), v["action"].as_str().unwrap().to_string())).collect();
    let line = |p: &str, a: &str| ("POST".to_string(), p.to_string(), a.to_string());
    assert_eq!(sent, [line("sites/s1/devices/d-sw/interfaces/ports/1/actions", "POWER_CYCLE"), line("sites/s1/devices/d-ap/actions", "RESTART"), line("sites/s1/devices/d-sw/actions", "RESTART")]);
    c.0.lock().unwrap().devices[1]["state"] = json!("OFFLINE");
    assert!(go("unifi_restart", "24:5A:4C:10:00:06", None, true).await.unwrap_err().message.contains("does not answer"));
    // The answer to a change got lost: it says that it may have happened.
    c.0.lock().unwrap().lost = true;
    let x = go("unifi_restart", SWITCH, Some(1), true).await.unwrap_err();
    assert!(x.code == "no_clear_answer" && x.message.contains("may have happened all the same"), "{x:?}");
    c.0.lock().unwrap().lost = false;
    // A key that may only read says so.
    b.ok("unifi_sign_in", json!({ "key_secret": READ_ONLY })).await;
    assert!(go("unifi_restart", SWITCH, Some(1), true).await.unwrap_err().message.contains("may only read"));
    // Only a person has the other one.
    assert!(c4_area_net::OPS.iter().find(|o| o.name == "unifi_network_restart").unwrap().person);
    assert!(c4_area_net::OPS.iter().filter(|o| ["unifi_restart", "unifi_network_restart", "unifi_address_fix", "unifi_address_free"].contains(&o.name)).all(|o| o.write));
}

/// Somebody in between with a certificate of his own does not get to see the key.
#[tokio::test(flavor = "multi_thread")]
async fn a_false_certificate_gets_no_key() {
    use openssl::{asn1::Asn1Time, hash::MessageDigest, pkey::PKey, rsa::Rsa, ssl::{Ssl, SslAcceptor, SslMethod}, x509::{X509, X509NameBuilder}};
    use tokio::io::AsyncReadExt;
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut name = X509NameBuilder::new().unwrap();
    name.append_entry_by_text("CN", "localhost").unwrap();
    let name = name.build();
    let mut x = X509::builder().unwrap();
    x.set_version(2).unwrap();
    x.set_subject_name(&name).unwrap();
    x.set_issuer_name(&name).unwrap();
    x.set_pubkey(&key).unwrap();
    x.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
    x.set_not_after(&Asn1Time::days_from_now(9).unwrap()).unwrap();
    x.sign(&key, MessageDigest::sha256()).unwrap();
    let mut a = SslAcceptor::mozilla_intermediate(SslMethod::tls()).unwrap();
    a.set_private_key(&key).unwrap();
    a.set_certificate(&x.build()).unwrap();
    let a = a.build();
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = door.local_addr().unwrap().port();
    let got = tokio::spawn(async move {
        let (s, _) = door.accept().await.unwrap();
        let mut s = tokio_openssl::SslStream::new(Ssl::new(a.context()).unwrap(), s).unwrap();
        let _ = std::pin::Pin::new(&mut s).accept().await;
        let mut b = vec![];
        let _ = s.read_to_end(&mut b).await;
        b
    });
    let b = Bench::new("unifi-false");
    stand_in::ask_at(&b.ctx, &format!("https://localhost:{at}"));
    let x = b.run("unifi_sign_in", json!({ "key_secret": KEY })).await.unwrap_err();
    assert_eq!(x.code, "not_trusted", "{x:?}");
    assert!(got.await.unwrap().is_empty(), "not a letter was sent");
    assert_eq!(b.ok("unifi_consoles", json!({})).await["signed_in"], false);
}
