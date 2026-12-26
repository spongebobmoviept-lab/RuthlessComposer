//! Power outlets, address reservations and the SIP test, only against the made-up house.
mod common;
use c4_ctx::{Value, json};
use common::{Bench, house};
use std::time::Duration;

fn step(v: &Value, what: &str) -> Value {
    v["steps"].as_array().unwrap().iter().find(|s| s["what"] == what).unwrap_or_else(|| panic!("no step {what}: {v:#}")).clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn power_outlets() {
    if !house() { return }
    let b = Bench::new("wattbox");
    let at = "10.77.0.60";
    assert_eq!(b.run("outlets", json!({ "address": at })).await.unwrap_err().code, "sign_in_needed", "nothing is guessed");
    let x = b.run("outlet_sign_in", json!({ "address": at, "user": "viewer", "password": "wrong" })).await.unwrap_err();
    assert_eq!(x.code, "sign_in_refused");
    assert!(!format!("{x:?}").contains("wrong word"), "no password in an error");
    assert_eq!(b.run("outlets", json!({ "address": at })).await.unwrap_err().code, "sign_in_needed", "a refused sign-in is not kept");
    b.ok("outlet_sign_in", json!({ "address": at, "user": "viewer", "password": "made-up-word" })).await;
    let v = b.ok("outlets", json!({ "address": at })).await;
    assert_eq!((v["model"].as_str(), v["outlets"].as_array().unwrap().len(), v["ups"]["charge"].as_i64(), v["power"]["volts"].as_f64()), (Some("WB-800VPS-IPVM-8"), 8, Some(96), Some(118.4)), "{v:#}");
    let o = |v: &Value, n: usize| v["outlets"][n - 1].clone();
    assert_eq!((o(&v, 4)["name"].as_str(), o(&v, 5)["watts"].as_f64(), o(&v, 7)["on"].as_bool(), o(&v, 8)["name"].is_null()), (Some("NAS, large"), Some(118.7), Some(false), true), "{v:#}");
    // Nothing is switched without a yes.
    let set = |n: i64, what: &str, yes: bool| b.run("outlet_set", json!({ "address": at, "outlet": n, "do": what, "confirm": yes }));
    let x = set(4, "restart", false).await.unwrap_err();
    assert!(x.code == "conflict" && x.message.contains("NAS, large") && x.detail.unwrap()["confirm"] == "confirm");
    assert_eq!(o(&b.ok("outlets", json!({ "address": at })).await, 4)["on"], true);
    // Never all of them.
    assert_eq!(set(0, "restart", true).await.unwrap_err().code, "bad_request");
    assert_eq!(set(9, "off", true).await.unwrap_err().code, "not_found");
    set(4, "restart", true).await.unwrap();
    assert_eq!(o(&b.ok("outlets", json!({ "address": at })).await, 4)["on"], false, "off for a moment");
    tokio::time::sleep(Duration::from_millis(3300)).await;
    assert_eq!(o(&b.ok("outlets", json!({ "address": at })).await, 4)["on"], true, "and on again by itself");
    set(7, "on", true).await.unwrap();
    set(7, "off", true).await.unwrap();
    // The box refuses to switch the controller off.
    assert_eq!(set(3, "off", true).await.unwrap_err().code, "refused");
    assert_eq!(b.run("outlets", json!({ "address": "8.8.8.8" })).await.unwrap_err().code, "public_address");
    // The amplifier has a Telnet port too, but no sign-in.
    let x = b.run("outlet_sign_in", json!({ "address": "10.77.0.12", "user": "viewer", "password": "made-up-word" })).await.unwrap_err();
    assert_eq!(x.code, "not_a_wattbox", "{x:?}");
    assert!(!b.ok("sign_ins", json!({})).await.to_string().contains("made-up-word"));
    b.ok("sign_out", json!({ "device": format!("wattbox:{at}") })).await;
    assert_eq!(b.run("outlets", json!({ "address": at })).await.unwrap_err().code, "sign_in_needed");
}

#[tokio::test(flavor = "multi_thread")]
async fn address_reservations() {
    if !house() { return }
    let b = Bench::new("leases");
    // The router of this house has only its web page: that is said, not "no reservations".
    let v = b.ok("leases", json!({ "router": "10.77.0.1" })).await;
    assert_eq!((v["kind"].as_str(), v["web"].as_str()), (Some("other"), Some("http://10.77.0.1/")));
    let at = "10.77.0.4";
    assert_eq!(b.run("leases", json!({ "router": at })).await.unwrap_err().code, "sign_in_needed");
    assert_eq!(b.run("router_sign_in", json!({ "address": at, "user": "viewer", "password": "wrong" })).await.unwrap_err().code, "sign_in_refused");
    b.ok("router_sign_in", json!({ "address": at, "user": "viewer", "password": "made-up-word" })).await;
    let v = b.ok("leases", json!({ "router": at })).await;
    let find = |v: &Value, ip: &str| v["leases"].as_array().unwrap().iter().find(|l| l["ip"] == ip).cloned();
    assert_eq!((v["kind"].as_str(), v["model"].as_str(), v["leases"].as_array().unwrap().len()), (Some("mikrotik"), Some("Example hEX"), 5), "{v:#}");
    assert_eq!((find(&v, "10.77.0.10").unwrap()["fixed"].as_bool(), find(&v, "10.77.0.32").unwrap()["fixed"].as_bool()), (Some(true), Some(false)));
    let fix = |mac: &str, ip: &str| b.run("lease_fix", json!({ "router": at, "mac": mac, "address": ip, "name": "Made up" }));
    // One that has the address now, one at another address, and one the router never saw.
    fix("10:59:32:10:00:32", "10.77.0.32").await.unwrap();
    assert_eq!(fix("10:59:32:10:00:32", "10.77.0.32").await.unwrap()["already"], true);
    fix("3C:52:82:10:00:40", "10.77.0.45").await.unwrap();
    let new = fix("BC:AD:28:10:00:20", "10.77.0.20").await.unwrap();
    assert_eq!((new["created"].as_bool(), new["lease"]["note"].as_str()), (Some(true), Some("Made up")));
    let v = b.ok("leases", json!({ "router": at })).await;
    assert!(["10.77.0.32", "10.77.0.45", "10.77.0.20"].iter().all(|ip| find(&v, ip).unwrap()["fixed"] == true), "{v:#}");
    assert!(find(&v, "10.77.0.40").is_none());
    // Another device has this one.
    let x = fix("BC:AD:28:10:00:21", "10.77.0.10").await.unwrap_err();
    assert!(x.code == "conflict" && x.message.contains("Controller"), "{x:?}");
    // Take one away, only with a yes.
    let id = find(&v, "10.77.0.70").unwrap()["id"].clone();
    let free = |yes: bool| b.run("lease_free", json!({ "router": at, "id": id, "confirm": yes }));
    assert!(free(false).await.unwrap_err().message.contains("Old camera"));
    free(true).await.unwrap();
    assert!(find(&b.ok("leases", json!({ "router": at })).await, "10.77.0.70").is_none());
    // One without encryption: the password is only sent after a yes.
    let x = b.run("router_sign_in", json!({ "address": "10.77.0.2", "user": "viewer", "password": "made-up-word" })).await.unwrap_err();
    assert_eq!(x.detail.unwrap()["confirm"], "plain");
    b.ok("router_sign_in", json!({ "address": "10.77.0.2", "user": "viewer", "password": "made-up-word", "plain": true })).await;
    assert_eq!(b.ok("leases", json!({ "router": "10.77.0.2", "plain": true })).await["leases"].as_array().unwrap().len(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn telephone_server() {
    if !house() { return }
    let b = Bench::new("sip");
    let ask = |op: &'static str, user: &str, password: &str, by: &str| b.run(op, json!({ "server": "10.77.0.61", "user": user, "password": password, "transport": by }));
    for by in ["udp", "tcp"] {
        let v = ask("sip_test", "", "", by).await.unwrap();
        assert!(step(&v, "Server")["ok"] == true && step(&v, "Server")["says"].as_str().unwrap().contains("Example PBX"), "{by}: {v:#}");
        let v = ask("sip_test", "spare", "made-up-word", by).await.unwrap();
        assert!(v["good"] == true && step(&v, "Sign-in")["ok"] == true, "{by}: {v:#}");
        let v = ask("sip_test", "spare", "wrong", by).await.unwrap();
        assert!(v["good"] == false && v["text"].as_str().unwrap().contains("wrong"), "{by}: {v:#}");
        assert!(ask("sip_test", "nobody", "made-up-word", by).await.unwrap()["text"].as_str().unwrap().contains("404"));
        // A call to ourselves, both ways through the server.
        let v = ask("sip_call_test", "spare", "made-up-word", by).await.unwrap();
        assert!(step(&v, "Test call")["ok"] == true && step(&v, "Signed out")["ok"] == true, "{by}: {v:#}");
    }
    // A door station is signed in: the test must not ring there.
    let v = ask("sip_call_test", "door", "made-up-word", "udp").await.unwrap();
    assert!(step(&v, "Test call")["ok"].is_null() && step(&v, "Test call")["says"].as_str().unwrap().starts_with("Not made"), "{v:#}");
    assert_eq!(v["signed_in"].as_array().unwrap().len(), 1, "it is still signed in, and we never were");
    // The server takes the call, but it never comes back.
    let v = ask("sip_call_test", "lost", "made-up-word", "udp").await.unwrap();
    assert!(step(&v, "Test call")["ok"] == false && step(&v, "Test call")["says"].as_str().unwrap().contains("never came back"), "{v:#}");
    // A mailbox picks up: hang up at once.
    let v = ask("sip_call_test", "box", "made-up-word", "udp").await.unwrap();
    assert!(step(&v, "Test call")["says"].as_str().unwrap().contains("hung up"), "{v:#}");
    // Nothing there.
    let v = b.ok("sip_test", json!({ "server": "10.77.0.41" })).await;
    assert_eq!(step(&v, "Server")["ok"], false);
    assert_eq!(b.run("sip_test", json!({ "server": "10.77.0.41", "transport": "tcp" })).await.unwrap_err().code, "closed");
    assert_eq!(b.run("sip_test", json!({ "server": "sip:a b" })).await.unwrap_err().code, "bad_request");
}
