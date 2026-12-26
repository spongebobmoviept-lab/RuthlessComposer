//! The Control4 page: is a controller reachable, what do devices announce, and does the project
//! have the right addresses. Only against the made-up house.
mod common;
use c4_ctx::{Value, json};
use common::{Bench, house};
use std::time::Duration;

/// Port 1902 is there once for the whole computer, and a direct answer goes to only one of the
/// programs that listen on it. Each of these tests stands for a program: one at a time.
static PORT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Everything in the house that speaks the language of Control4, and the driver that it names.
const SPEAK: [(&str, &str); 4] = [("10.77.0.10", "control4_core3.c4i"), ("10.77.0.13", "control4_ea1.c4i"), ("10.77.0.11", "touch_example.c4z"), ("10.77.0.12", "amp_example.c4z")];

fn at<'a>(v: &'a Value, list: &str, ip: &str) -> Vec<&'a Value> { v[list].as_array().unwrap().iter().filter(|d| d["ip"] == ip).collect() }

#[tokio::test(flavor = "multi_thread")]
async fn checks_controllers() {
    if !house() { return }
    let b = Bench::new("controller");
    let step = |v: &Value, what: &str| v["steps"].as_array().unwrap().iter().find(|s| s["what"] == what).unwrap_or_else(|| panic!("{what}: {v:#}")).clone();
    // The main one. Its Director breaks the connection off, because no certificate is shown.
    let v = b.ok("controller_check", json!({ "address": "10.77.0.10" })).await;
    assert_eq!((v["good"].as_bool(), v["main"].as_bool()), (Some(true), Some(true)), "{v:#}");
    assert!(["Ping", "Director", "Files and apps", "System manager"].iter().all(|w| step(&v, w)["ok"] == true), "{v:#}");
    // A second controller of the same system.
    let v = b.ok("controller_check", json!({ "address": "10.77.0.13" })).await;
    assert_eq!((v["good"].as_bool(), v["main"].as_bool(), step(&v, "Director")["ok"].as_bool()), (Some(false), Some(false), Some(false)), "{v:#}");
    assert!(v["text"].as_str().unwrap().contains("not the main controller"));
    // Something else, and nothing at all: no answer is not "closed".
    let v = b.ok("controller_check", json!({ "address": "10.77.0.41" })).await;
    assert_eq!((v["good"].as_bool(), v["main"].is_null()), (Some(false), true), "{v:#}");
    let v = b.ok("controller_check", json!({ "address": "10.77.0.200" })).await;
    assert!(v["text"].as_str().unwrap().contains("Nothing answers") && step(&v, "Director")["ok"].is_null(), "{v:#}");
    assert_eq!(b.run("controller_check", json!({ "address": "8.8.8.8" })).await.unwrap_err().code, "public_address");
}

#[tokio::test(flavor = "multi_thread")]
async fn hears_announcements() {
    if !house() { return }
    let _one = PORT.lock().await;
    let b = Bench::new("said");
    let v = b.ok("announcements", json!({})).await;
    assert_eq!((v["on"].as_bool(), v["said"].as_array().unwrap().len()), (Some(false), 0), "it does not listen by itself");
    b.ok("announcements", json!({ "on": true, "search": true })).await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    let v = b.ok("announcements", json!({})).await;
    let all = v["said"].as_array().unwrap();
    let find = |how: &str, what: &str, ip: &str| all.iter().find(|s| s["how"] == how && s["what"] == what && s["ip"] == ip);
    let c = find("sddp", "answer", "10.77.0.10").unwrap_or_else(|| panic!("{v:#}"));
    assert_eq!((c["name"].as_str(), c["driver"].as_str(), c["times"].as_u64()), (Some("core3-000FFF100010"), Some("control4_core3.c4i"), Some(1)), "{c:#}");
    // Somebody pressed the button of the amplifier.
    assert_eq!(find("sddp", "identify", "10.77.0.12").unwrap_or_else(|| panic!("{v:#}"))["model"], "AMP-8");
    assert!(find("sddp", "here", "10.77.0.11").is_some());
    assert!(find("ssdp", "answer", "10.77.0.32").is_some(), "{v:#}");
    assert!(all.iter().all(|s| s["ip"] != "10.77.0.50"), "our own question is not shown");
    assert!(v["notes"].as_array().unwrap().is_empty(), "{}", v["notes"]);
    assert_eq!(b.ok("announcements", json!({ "on": false })).await["on"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn compares_with_a_project() {
    if !house() { return }
    let _one = PORT.lock().await;
    let b = Bench::new("project");
    b.ok("scan_start", json!({ "speed": "fast" })).await;
    b.ok("devices", json!({ "wait": true })).await;
    let e = |id: i64, name: &str, address: &str, more: Value| { let mut v = json!({ "device_id": id, "binding_id": 6001, "name": name, "address": address }); v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); v };
    let list = json!([
        e(10, "Rack › Controller", "10.77.0.10", json!({ "uuid": "c4:control4_core3-core3-000FFF100010" })),
        e(20, "Family Room › Television", "10.77.0.32", json!({})),
        e(22, "Kitchen › Speaker", "", json!({ "model": "Sonos One" })),
        e(23, "Garage › Amplifier", "10.77.0.99", json!({ "driver": "amp_example.c4z" })),
        e(24, "Hall › Touch screen", "10.77.0.98", json!({ "uuid": "example:touchscreen-touch-000FFF100011" })),
    ]);
    let v = b.ok("project_check", json!({ "project": "Demo Project", "entries": list })).await;
    let got: Vec<&str> = v["lines"].as_array().unwrap().iter().map(|l| l["result"].as_str().unwrap()).collect();
    assert_eq!(got, ["same", "same", "none", "missing", "same"], "asked, and nobody was there: {:#}", v["lines"]);
    let devices = b.ok("devices", json!({})).await;
    let at = |ip: &str| devices["devices"].as_array().unwrap().iter().find(|d| d["ip"] == ip).unwrap()["id"].clone();
    assert_eq!(v["lines"][2]["maybe"][0], at("10.77.0.30"), "a speaker without an address: the one that was found");
    assert_eq!(v["lines"][3]["maybe"][0], at("10.77.0.12"), "same driver");
    assert_eq!((v["lines"][4]["now"].as_str(), v["lines"][4]["follows"].as_bool()), (Some("10.77.0.11"), Some(true)));
    // Another project: that would compare two houses.
    let x = b.run("project_check", json!({ "project": "Other House", "entries": [] })).await.unwrap_err();
    assert_eq!((x.code.as_str(), x.detail.unwrap()["project"].as_str()), ("conflict", Some("Demo Project")));
    b.ok("project_check", json!({ "project": "Other House", "entries": [], "anyway": true })).await;
}

/// The live list stays open while somebody scans. A device answers straight to this computer, and
/// two sockets on one port would take each other's answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_scan_and_the_live_list_both_hear_everything() {
    if !house() { return }
    let _one = PORT.lock().await;
    let b = Bench::new("both");
    b.ok("announcements", json!({ "on": true })).await;
    b.ok("scan_start", json!({ "speed": "fast" })).await;
    let v = b.ok("devices", json!({ "wait": true })).await;
    let live = b.ok("announcements", json!({ "on": false })).await;
    for (ip, driver) in SPEAK {
        assert_eq!(at(&v, "devices", ip)[0]["driver"], driver, "the scan did not hear {ip}");
        assert!(at(&live, "said", ip).iter().any(|s| s["how"] == "sddp" && s["what"] == "answer"), "the live list did not hear {ip}: {live:#}");
    }
    // Both are over: now other programs can have the port, like the search for a controller at the start.
    take_the_port().await;
}

/// The test before this one is over, but its sockets are closed a moment later.
async fn take_the_port() -> std::net::UdpSocket {
    let start = std::time::Instant::now();
    loop {
        match std::net::UdpSocket::bind("0.0.0.0:1902") {
            Ok(s) => {
                eprintln!("the port was free after {} ms", start.elapsed().as_millis());
                return s;
            }
            Err(x) => assert!(start.elapsed() < Duration::from_secs(3), "the port stays taken after a scan: {x}"),
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Another program holds the port for itself, for example another copy of a finder.
#[tokio::test(flavor = "multi_thread")]
async fn another_program_has_the_port() {
    if !house() { return }
    let _one = PORT.lock().await;
    let _other = take_the_port().await;
    let b = Bench::new("taken");
    b.ok("scan_start", json!({ "speed": "fast" })).await;
    let v = b.ok("devices", json!({ "wait": true })).await;
    let s = v["status"]["sources"].as_array().unwrap().iter().find(|s| s["key"] == "sddp").unwrap();
    assert!(s["note"].as_str().unwrap().contains("Something else on this computer"), "{s}");
    // They are asked from another port, and answer there.
    for (ip, driver) in SPEAK { assert_eq!(at(&v, "devices", ip)[0]["driver"], driver, "{ip}"); }
    b.ok("announcements", json!({ "on": true, "search": true })).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let live = b.ok("announcements", json!({ "on": false })).await;
    assert!(live["notes"][0].as_str().unwrap().contains("Something else on this computer"), "{live:#}");
    for (ip, _) in SPEAK { assert!(at(&live, "said", ip).iter().any(|s| s["how"] == "sddp"), "{ip}: {live:#}"); }
}
