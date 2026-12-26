//! The whole engine against the made-up house of `tools/house.sh`: real sockets, real protocols,
//! no real device. Without the house (C4NET_HOUSE) these tests do nothing, so that a plain
//! `cargo test` can never look at a real network.
mod common;
use c4_area_net::{Device, testing};
use c4_ctx::{Value, json};
use common::{Bench, dhcp_server, house};

fn row<'a>(v: &'a Value, ip: &str) -> &'a Value {
    v["devices"].as_array().unwrap().iter().find(|d| d["ip"] == ip).unwrap_or_else(|| panic!("{ip} was not found"))
}

#[tokio::test(flavor = "multi_thread")]
async fn finds_the_whole_house_once() {
    if !house() {
        return;
    }
    let b = Bench::new("scan");
    let n = b.ok("networks", json!({})).await;
    assert_eq!(n["networks"][0]["range"], "10.77.0.0/24", "{n}");
    let mut hub = b.ctx.hub();
    let started = std::time::Instant::now();
    b.ok("scan_start", json!({ "speed": "fast" })).await;
    let v = b.ok("devices", json!({ "wait": true })).await;
    eprintln!("scan took {:.1} s", started.elapsed().as_secs_f32());
    for d in v["devices"].as_array().unwrap() {
        eprintln!("{:15} {:17} {:12} {:22} {:18} {:14} {:?} {} {}", d["ip"].as_str().unwrap(), d["mac"].as_str().unwrap(), d["kind"].as_str().unwrap(), d["name"].as_str().unwrap(), d["maker"].as_str().unwrap(), d["model"].as_str().unwrap(), d["via"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>(), d["ports"], d["problems"]);
    }
    eprintln!("{}", serde_json::to_string_pretty(&v["status"]).unwrap());
    for (ip, name, kind) in [
        ("10.77.0.1", "Example Gateway", "router"),
        ("10.77.0.2", "rack-switch", "switch"),
        ("10.77.0.10", "core3-000FFF100010", "controller"),
        ("10.77.0.13", "ea1-000FFF100013", "controller"),
        ("10.77.0.12", "amp-000FFF100012", "amplifier"),
        ("10.77.0.20", "Front Gate", "camera"),
        ("10.77.0.23", "NVR 16 channel", "recorder"),
        ("10.77.0.30", "Kitchen", "speaker"),
        ("10.77.0.31", "Theater Apple TV", "media-player"),
        ("10.77.0.32", "Family Room Roku", "tv"),
        ("10.77.0.40", "RACK-PC", "computer"),
        ("10.77.0.41", "Office LaserJet", "printer"),
    ] {
        let d = row(&v, ip);
        assert_eq!((d["name"].as_str(), d["kind"].as_str()), (Some(name), Some(kind)), "{ip}: {d:#}");
        assert_eq!(d["mark"], "", "nothing is new in the first scan");
    }
    assert_eq!(row(&v, "10.77.0.10")["driver"], "control4_core3.c4i");
    assert_eq!(row(&v, "10.77.0.10")["ports"]["5021"], "");
    assert!(row(&v, "192.168.1.64")["problems"][0].as_str().unwrap().contains("Wrong subnet"));
    assert!(row(&v, "169.254.9.9")["problems"][0].as_str().unwrap().contains("gave itself"));
    // Two devices on one address, twice. The right to use the wire itself always brings both out.
    // Without it the second one only shows when it asks for this computer by itself, and that is
    // chance. Then the scan must say that it is not sure, and not that there is nothing.
    let plain = std::env::var("HOUSE_PLAIN").is_ok();
    let arp = v["status"]["sources"].as_array().unwrap().iter().find(|s| s["key"] == "arp").unwrap();
    if plain {
        assert_eq!(row(&v, "10.77.0.33")["problems"], json!([]));
        assert!(arp["note"].as_str().unwrap().contains("Not sure here"), "{arp}");
    } else {
        for ip in ["10.77.0.33", "10.77.0.34"] {
            assert!(row(&v, ip)["problems"][0].as_str().unwrap().contains("Two devices"), "{ip}");
        }
        assert_eq!(arp["note"], "");
    }
    assert_eq!(v["devices"].as_array().unwrap().len(), 25, "every device once");
    let mut events = 0;
    while let Ok(m) = hub.try_recv() {
        events += usize::from(m.name == "net.devices");
    }
    assert!((3..200).contains(&events), "{events} events");

    // Names, saved scans, lists.
    let id = row(&v, "10.77.0.40")["id"].as_i64().unwrap();
    b.ok("device_set", json!({ "id": id, "name": "Rack computer", "note": "Second shelf" })).await;
    assert_eq!(b.ok("device", json!({ "address": "3c:52:82:10:00:40" })).await["device"]["name"], "Rack computer");
    b.ok("list_set", json!({ "text": "Core,10.77.0.10\nOld camera,10.77.0.99\nTV,10.77.0.200,105932100032" })).await;
    let l = b.ok("list_check", json!({})).await;
    let got: Vec<&str> = l["lines"].as_array().unwrap().iter().map(|l| l["result"].as_str().unwrap()).collect();
    assert_eq!(got, ["same", "missing", "moved"], "asked, and nobody was there: that is known");
    b.ok("scan_start", json!({ "ranges": "10.77.0.1-20", "mode": "ping", "speed": "fast" })).await;
    let v = b.ok("devices", json!({ "wait": true })).await;
    assert_eq!(row(&v, "10.77.0.40")["mark"], "unchecked");
    assert_eq!(row(&v, "10.77.0.10")["mark"], "", "{:#}", row(&v, "10.77.0.10"));
    assert!(row(&v, "10.77.0.10")["ports"].get("5021").is_some(), "a ping does not forget the ports");
    assert_eq!(b.ok("scans", json!({})).await["scans"].as_array().unwrap().len(), 2);

    // Limits.
    assert_eq!(b.run("scan_start", json!({ "ranges": "8.8.8.8", "allow_outside": true })).await.unwrap_err().code, "public_address");
    assert_eq!(b.run("scan_start", json!({ "ranges": "10.99.0.0/24" })).await.unwrap_err().code, "outside_network");
    b.ok("scan_start", json!({ "speed": "gentle" })).await;
    let t = std::time::Instant::now();
    assert_eq!(b.ok("scan_stop", json!({})).await["stopped"], true);
    assert!(t.elapsed().as_millis() < 300);
    let v = b.ok("devices", json!({})).await;
    assert_eq!(v["status"]["running"], false);
    assert!(v["devices"].as_array().unwrap().iter().all(|d| d["mark"] != "gone"), "a stopped scan proves nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn signs_in_to_a_camera() {
    if !house() {
        return;
    }
    let b = Bench::new("camera");
    let c = b.ok("camera", json!({ "address": "10.77.0.22" })).await;
    assert_eq!(c["signed_in"], false);
    assert!((90..=100).contains(&c["clock_off"].as_i64().unwrap()));
    let e = b.run("camera_sign_in", json!({ "address": "10.77.0.22", "user": "viewer", "password": "not-this-one" })).await.unwrap_err();
    assert_eq!(e.code, "sign_in_refused");
    assert!(!format!("{e:?}").contains("not-this-one"));
    assert_eq!(b.run("camera_picture", json!({ "address": "10.77.0.22" })).await.unwrap_err().code, "sign_in_needed");
    let v = b.ok("camera_sign_in", json!({ "address": "10.77.0.22", "user": "viewer", "password": "made-up-word" })).await;
    let c = &v["camera"];
    assert_eq!((c["maker"].as_str(), c["name"].as_str(), c["ptz"].as_bool()), (Some("Axis"), Some("Pool"), Some(true)), "{v:#}");
    assert_eq!(c["profiles"][0]["stream"], "rtsp://10.77.0.22:554/main");
    assert_eq!((c["profiles"][1]["width"].as_i64(), c["presets"][1][1].as_str()), (Some(640), Some("Patio")));
    assert_eq!((c["network"][0]["gateway"].as_str(), c["missing"].as_array().unwrap().len()), (Some("10.77.0.1"), 0));
    assert!(!v.to_string().contains("made-up-word") && !b.ok("sign_ins", json!({})).await.to_string().contains("made-up-word"));
    let p = b.ok("camera_picture", json!({ "address": "10.77.0.22" })).await;
    assert!(p["type"] == "image/jpeg" && p["bytes"].as_u64().unwrap() > 5000);
    b.ok("camera_move", json!({ "address": "10.77.0.22", "go": "left" })).await;
    b.ok("camera_move", json!({ "address": "10.77.0.22", "go": "stop" })).await;
    assert_eq!(b.run("camera_move", json!({ "address": "10.77.0.22", "go": "sideways" })).await.unwrap_err().status, 400);

    let t = b.ok("stream_test", json!({ "url": "rtsp://10.77.0.22:554/main", "seconds": 2 })).await;
    assert_eq!((t["ok"].as_bool(), t["reached"].as_str(), t["tracks"][0]["codec"].as_str()), (Some(true), Some("picture"), Some("H264")), "{t:#}");
    assert!((10.0..20.0).contains(&t["fps"].as_f64().unwrap()), "{t:#}");
    let t = b.ok("stream_test", json!({ "url": "rtsp://10.77.0.22/wrong" })).await;
    assert_eq!((t["ok"].as_bool(), t["reached"].as_str()), (Some(false), Some("answer")), "{t:#}");
    let t = b.ok("stream_test", json!({ "url": "rtsp://10.77.0.21/main" })).await;
    assert!(t["verdict"].as_str().unwrap().contains("wants a user name"));
    // Live, by its address: with the kept sign-in, and what this camera sends is no picture. Before the sign-in and for a
    // stream it does not have that is said, and is no fault.
    let v = b.ok("camera_live", json!({ "address": "10.77.0.22", "seconds": 1 })).await;
    assert!(v["state"] == "starting" && v["codec"] == "H264" && v["stream"].is_u64(), "{v}");
    let v = b.ok("camera_live", json!({ "address": "10.77.0.22", "profile": "none" })).await;
    assert_eq!((v["state"].as_str(), v["code"].as_str()), (Some("stopped"), Some("unsupported")), "{v}");
    let v = b.ok("camera_live", json!({ "address": "10.77.0.21" })).await;
    assert_eq!((v["state"].as_str(), v["code"].as_str()), (Some("stopped"), Some("sign_in_needed")), "{v}");
    let t = b.ok("stream_test", json!({ "url": "rtsp://10.77.0.2/main" })).await;
    assert_eq!(t["reached"], "connect");
    b.ok("camera_sign_out", json!({ "address": "10.77.0.22" })).await;
    assert_eq!(b.run("camera_picture", json!({ "address": "10.77.0.22" })).await.unwrap_err().code, "sign_in_needed");
}

/// The list is of an earlier day, and here is another house with the same addresses: a kept
/// password goes only to the device that it belongs to.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_password_never_goes_to_a_stranger() {
    if !house() {
        return;
    }
    let b = Bench::new("strangers");
    let list = |l: &[(&str, &str, &str)]| {
        let all = l.iter().map(|(ip, mac, kind)| Device { ip: ip.to_string(), mac: mac.to_string(), key: mac.to_string(), kind: kind.to_string(), ..Default::default() }).collect();
        testing::scanned(&b.ctx, "10.77.0.50".parse().unwrap(), all, &json!({ "ranges": "10.77.0.0/24", "started": 1, "ended": 2 }));
    };
    let (camera, power, router) = (json!({ "address": "10.77.0.22" }), json!({ "address": "10.77.0.60" }), json!({ "router": "10.77.0.4" }));
    list(&[("10.77.0.22", "B8:A4:4F:99:00:22", "camera"), ("10.77.0.60", "D4:6A:91:99:00:60", "outlet"), ("10.77.0.4", "48:A9:8A:99:00:04", "router"), ("10.77.0.21", "BC:AD:28:10:00:21", "camera"), ("10.77.0.99", "BC:AD:28:10:00:99", "camera")]);
    for key in ["camera:B8:A4:4F:99:00:22", "wattbox:D4:6A:91:99:00:60", "router:48:A9:8A:99:00:04", "camera:BC:AD:28:10:00:21", "camera:BC:AD:28:10:00:99"] {
        testing::keep(&b.ctx, key, "viewer", "made-up-word").await;
    }
    // Each of them would take this password, and does not get it.
    let mv = json!({ "address": "10.77.0.22", "go": "home" });
    let play = json!({ "url": "rtsp://10.77.0.22:554/main" });
    for (op, a) in [("camera", &camera), ("camera_picture", &camera), ("camera_move", &mv), ("stream_test", &play), ("outlets", &power), ("leases", &router)] {
        let x = b.run(op, a.clone()).await.unwrap_err();
        assert_eq!((x.code.as_str(), x.message.contains("Another device has the address")), ("other_device", true), "{op}: {x:?}");
    }
    // The one that is still there gets its own. Where nobody answers, nothing is sent.
    assert_eq!(b.ok("camera", json!({ "address": "10.77.0.21" })).await["signed_in"], true);
    assert_eq!(testing::login(&b.ctx, "camera", "10.77.0.99").await.unwrap_err().code, "no_answer");
    // A person who types it for the device that is there now is right, also later.
    b.ok("camera_sign_in", json!({ "address": "10.77.0.22", "user": "viewer", "password": "made-up-word" })).await;
    testing::a_minute_later(&b.ctx);
    b.ok("camera_picture", camera.clone()).await;

    // The password was changed at the device: tried once, then thrown away, and asked for.
    list(&[("10.77.0.22", "B8:A4:4F:10:00:22", "camera"), ("10.77.0.60", "D4:6A:91:20:00:60", "outlet"), ("10.77.0.4", "48:A9:8A:10:00:04", "router")]);
    for key in ["camera:B8:A4:4F:10:00:22", "wattbox:D4:6A:91:20:00:60", "router:48:A9:8A:10:00:04"] {
        testing::keep(&b.ctx, key, "viewer", "an-older-word").await;
    }
    let c = b.ok("camera", camera.clone()).await;
    assert_eq!((c["signed_in"].as_bool(), c["note"].as_str()), (Some(false), Some("10.77.0.22 does not accept the kept user name and password any more. Type the new ones.")));
    assert_eq!(b.ok("camera", camera).await["note"], "", "the second time there is none to try");
    for (op, a) in [("outlets", power), ("leases", router)] {
        assert_eq!(b.run(op, a.clone()).await.unwrap_err().code, "sign_in_again", "{op}");
        assert_eq!(b.run(op, a).await.unwrap_err().code, "sign_in_needed", "{op}");
    }

    // Too far away to see its MAC address: then the router tells which house this is.
    list(&[("10.88.0.5", "BC:AD:28:10:00:05", "camera")]);
    testing::keep(&b.ctx, "camera:BC:AD:28:10:00:05", "viewer", "made-up-word").await;
    let x = testing::login(&b.ctx, "camera", "10.88.0.5").await.unwrap_err();
    assert_eq!((x.code.as_str(), x.message.contains("on another network than when")), ("sign_in_again", true));
    b.ok("scan_start", json!({ "ranges": "10.77.0.1", "mode": "ping", "speed": "fast" })).await;
    b.ok("devices", json!({ "wait": true })).await;
    assert_eq!(testing::login(&b.ctx, "camera", "10.88.0.5").await.unwrap(), Some("viewer".into()), "the router of this house is the one of the scan");
}

/// The networks, one device alone, a second scan, who hands out addresses, and a way that is measured on.
#[tokio::test(flavor = "multi_thread")]
async fn the_tools_around_the_scan() {
    if !house() {
        return;
    }
    let b = Bench::new("around");
    let known = |v: &Value| v["known"].as_array().unwrap().iter().map(|k| (k["range"].as_str().unwrap().to_string(), k["from"].as_str().unwrap().to_string(), k["scanned"] == true)).collect::<Vec<_>>();
    let n = b.ok("networks", json!({})).await;
    assert_eq!(known(&n), [("10.77.0.0/24".to_string(), "own".to_string(), false)]);
    b.ok("network_add", json!({ "range": "10.77.9.0/29" })).await;
    assert_eq!(b.run("network_add", json!({ "range": "8.8.8.0/24" })).await.unwrap_err().code, "public_address");

    // Stopped at the start: what the next one finds was there all along.
    b.ok("scan_start", json!({ "speed": "gentle" })).await;
    let e = b.run("scan_start", json!({ "ranges": "10.77.0.1-5" })).await.unwrap_err();
    assert_eq!((e.code.as_str(), e.detail.unwrap()["confirm"].as_str()), ("scan_running", Some("instead")));
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    b.ok("scan_stop", json!({})).await;
    // All known networks in one scan. The added one is behind the router, and that is said.
    b.ok("scan_start", json!({ "ranges": "all", "speed": "fast" })).await;
    let v = b.ok("devices", json!({ "wait": true })).await;
    assert!(v["devices"].as_array().unwrap().iter().all(|d| d["mark"] != "new"));
    assert_eq!(v["status"]["ranges"], "10.77.0.0/24, 10.77.9.0/29");
    assert!(v["status"]["notes"][0].as_str().unwrap().starts_with("10.77.9.0/29 is behind the router"), "{}", v["status"]["notes"]);
    let names = |v: &Value, ip: &str| row(v, ip)["answers"].as_array().unwrap().iter().map(|a| (a["name"].as_str().unwrap().to_string(), a["port"].as_u64())).collect::<Vec<_>>();
    assert!(names(&v, "10.77.0.10").contains(&("Control4 Director (secure)".to_string(), Some(5021))), "{:?}", names(&v, "10.77.0.10"));
    assert!(known(&b.ok("networks", json!({})).await).iter().all(|k| k.2 || k.1 == "stray"));

    // A quick look forgets nothing. (At two addresses two devices take turns: which one is heard is chance.)
    let kinds = |v: &Value| v["devices"].as_array().unwrap().iter().filter(|d| d["mark"] == "" && d["problems"].as_array().unwrap().is_empty() && d["ip"] != "10.77.0.33" && d["ip"] != "10.77.0.34").map(|d| (d["ip"].to_string(), d["kind"].to_string(), d["answers"].as_array().unwrap().len())).collect::<Vec<_>>();
    let before = kinds(&v);
    b.ok("scan_start", json!({ "mode": "ping", "speed": "fast" })).await;
    let v = b.ok("devices", json!({ "wait": true })).await;
    let after = kinds(&v);
    assert!(after.len() > 15 && after.iter().all(|k| before.contains(k)), "{before:?}\n{after:?}");

    // One device alone, with ports of my choice.
    let c = b.ok("port_check", json!({ "address": "10.77.0.10", "ports": "5020-5021, 40000", "wait": true })).await;
    assert_eq!((c["done"].as_u64(), c["open"].clone()), (Some(3), json!([5021])), "{c}");
    b.ok("port_check", json!({ "address": "10.77.0.10", "ports": "all" })).await;
    assert_eq!(b.run("port_check", json!({ "address": "10.77.0.2" })).await.unwrap_err().status, 409, "one at a time");
    assert_eq!(b.ok("port_check_stop", json!({})).await["stopped"], true);
    assert!(b.ok("device", json!({ "address": "10.77.0.10" })).await["device"]["ports"].get("5021").is_some());
    assert_eq!(b.run("port_check", json!({ "address": "10.77.0.250" })).await.unwrap_err().status, 404);

    // The own router says which other networks it has: here none, and the questions end at it.
    let f = b.ok("networks_find", json!({})).await;
    assert_eq!(f["found"], json!([]), "{f}");
    assert!(f["asked"].as_u64().unwrap() > 1000);

    b.ok("way_start", json!({ "target": "203.0.113.9" })).await;
    tokio::time::sleep(std::time::Duration::from_millis(3500)).await;
    let w = b.ok("way", json!({})).await;
    assert!(w["running"] == true && w["steps"].as_array().unwrap().len() > 2, "{w:#}");
    assert!(w["steps"][0]["sent"].as_u64().unwrap() >= 2 && w["steps"][0]["lost"] == 0 && w["steps"][0]["worst"].is_number(), "{w:#}");
    assert_eq!(b.ok("way_stop", json!({})).await["running"], false);
}

/// Two servers hand out addresses: made up here, on this computer.
#[tokio::test(flavor = "multi_thread")]
async fn finds_a_second_dhcp_server() {
    if !house() {
        return;
    }
    let b = Bench::new("dhcp");
    // As an ordinary user these ports are closed to us, and the tool says that it could not ask.
    let two = (dhcp_server(1), dhcp_server(9));
    let v = b.ok("dhcp_check", json!({})).await;
    if two.0.is_none() {
        assert_eq!((v["asked"].as_bool(), v["servers"].as_array().unwrap().len()), (Some(false), 0), "{v}");
        return;
    }
    let mut all: Vec<_> = v["servers"].as_array().unwrap().iter().map(|s| (s["address"].as_str().unwrap(), s["how"].as_str().unwrap(), s["router"].as_str().unwrap())).collect();
    all.sort();
    assert_eq!(all, [("10.77.0.1", "offer", "10.77.0.1"), ("10.77.0.9", "offer", "10.77.0.9")], "{v}");
}
