//! Wi-Fi with a made-up radio, and the speed test: against a made-up server behind two routers,
//! against ourselves, and against the real iperf3 when HOUSE_IPERF names it.
mod common;
use c4_ctx::json;
use common::{Bench, house};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[tokio::test(flavor = "multi_thread")]
async fn wifi_of_the_house() {
    if !house() { return }
    let b = Bench::new("wifi");
    let v = b.ok("wifi", json!({})).await;
    let all = v["networks"].as_array().unwrap();
    assert_eq!(all.len(), 12, "{v:#}");
    let count = |band: &str| all.iter().filter(|n| n["band"] == band).count();
    assert_eq!((count("2.4"), count("5"), count("6")), (7, 4, 1));
    assert_eq!(all.iter().filter(|n| n["joined"] == true).count(), 1);
    assert_eq!(all.iter().filter(|n| n["ssid"] == "").count(), 1, "the hidden one is there, without a name");
    assert!(all.iter().any(|n| n["ssid"] == "Café Example"));
    assert!(all.iter().all(|n| n["there"] == true && n["dbm"].as_i64().is_some_and(|d| (-95..-20).contains(&d)) && n["security"] != ""), "{v:#}");
    // Channels 1, 6 and 11 are in use: 25 is free, 26 is never proposed.
    assert_eq!(v["cleanest"][0], 25, "{v:#}");
    assert_eq!(v["zigbee"].as_array().unwrap().len(), 16);
    assert!(!v["cleanest"].as_array().unwrap().iter().any(|c| c == 26));
    // One of them over time.
    let id = all[0]["id"].clone();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let v = b.ok("wifi", json!({ "trace": id })).await;
    assert!(v["past"].as_array().unwrap().len() >= 2, "{v:#}");
}

fn near(v: &c4_ctx::Value, low: f64, high: f64) {
    let m = v["mbps"].as_f64().unwrap_or(-1.0);
    assert!((low..high).contains(&m), "{m} Mb/s is not between {low} and {high}");
    assert!(v["points"].as_array().unwrap().len() >= 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn speed() {
    if !house() { return }
    let b = Bench::new("speed");
    let mut heard = b.ctx.hub();
    // The made-up server gives 200 Mb/s down and 40 up.
    let internet = json!({ "to": "internet", "server": "http://203.0.113.9", "seconds": 3 });
    let v = b.ok("speed_test", internet.clone()).await;
    near(&v["down"], 150.0, 230.0);
    near(&v["up"], 28.0, 60.0);
    assert!(v["ping"].as_f64().is_some_and(|p| p < 50.0) && v["loaded"].is_number(), "{v:#}");
    assert!(std::iter::from_fn(|| heard.try_recv().ok()).count() > 20, "it tells how far it is");
    // Not more data than allowed.
    let v = b.ok("speed_test", json!({ "to": "internet", "server": "http://203.0.113.9", "seconds": 10, "megabytes": 5 })).await;
    assert!(v["down"]["bytes"].as_u64().unwrap() < 20_000_000, "{v:#}");
    // One at a time, and it can be stopped.
    let start = Instant::now();
    let (first, second, _) = tokio::join!(b.run("speed_test", internet.clone()), async { tokio::time::sleep(Duration::from_millis(600)).await; b.run("speed_test", internet.clone()).await }, async { tokio::time::sleep(Duration::from_millis(1000)).await; b.ok("speed_stop", json!({})).await });
    assert_eq!(first.unwrap_err().code, "stopped");
    assert_eq!(second.unwrap_err().code, "conflict");
    assert!(start.elapsed() < Duration::from_secs(3));
    assert_eq!(b.ok("speeds", json!({})).await["results"].as_array().unwrap().len(), 2, "a stopped test is not kept");
    // Nobody there: said, not shown as 0 Mb/s.
    let e = b.run("speed_test", json!({ "to": "internet", "server": "http://203.0.113.10" })).await.unwrap_err();
    assert_eq!(e.code, "no_internet", "{e:?}");
    // A router answers, but not with a speed test.
    let e = b.run("speed_test", json!({ "to": "internet", "server": "http://10.77.0.1" })).await.unwrap_err();
    assert_eq!(e.code, "refused", "{e:?}");

    // To another computer: first ourselves.
    let e = b.run("speed_test", json!({ "to": "127.0.0.1", "port": 5301 })).await.unwrap_err();
    assert_eq!(e.code, "no_test", "{e:?}");
    let e = b.run("speed_test", json!({ "to": "203.0.113.9" })).await.unwrap_err();
    assert_eq!(e.code, "public_address", "{e:?}");
    let id = b.ok("speed_serve", json!({ "port": 5301 })).await["id"].clone();
    let v = b.ok("speed_test", json!({ "to": "127.0.0.1", "port": 5301, "seconds": 2 })).await;
    near(&v["down"], 200.0, 1e6);
    near(&v["up"], 200.0, 1e6);
    assert_eq!(v["note"], "");
    // The second test is written down when its line closes, a moment after the answer.
    let mut s = json!({});
    for _ in 0..40 {
        s = b.ok("services", json!({})).await;
        if s["services"][0]["count"] == 2 { break }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(s["services"][0]["count"], 2, "{s:#}");

    let Ok(iperf) = std::env::var("HOUSE_IPERF") else { return };
    // The real iperf3 asks us: sending, receiving, four at once, an amount in place of a time.
    for more in [&["-t", "2"][..], &["-t", "2", "-R"], &["-t", "2", "-P", "4"], &["-t", "2", "-P", "4", "-R"], &["-n", "200M"], &["-t", "2", "-O", "1"]] {
        let o = Command::new(&iperf).args(["-c", "127.0.0.1", "-p", "5301", "-J"]).args(more).output().unwrap();
        let v: c4_ctx::Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{more:?}: {e} {}", String::from_utf8_lossy(&o.stderr)));
        assert!(o.status.success() && v["error"].is_null(), "{more:?}: {v:#}");
        let (sent, got) = (v["end"]["sum_sent"]["bytes"].as_f64().unwrap(), v["end"]["sum_received"]["bytes"].as_f64().unwrap());
        println!("iperf3 {more:?}: sent {sent}, arrived {got}");
        // With a warm-up second each side starts to count by its own clock.
        let apart = if more.contains(&"-O") { 0.05 } else { 0.01 };
        assert!(sent > 1e7 && (got / sent - 1.0).abs() <= apart, "{more:?}: sent {sent}, arrived {got}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // UDP is not offered: it says so, and the next test works.
    let o = Command::new(&iperf).args(["-c", "127.0.0.1", "-p", "5301", "-u", "-t", "1"]).stdin(Stdio::null()).output().unwrap();
    assert!(!o.status.success());
    println!("iperf3 -u: {}", String::from_utf8_lossy(&o.stderr).trim());
    b.ok("service_stop", json!({ "id": id })).await;
    // And we ask the real iperf3 on another computer of the house.
    for streams in [1, 4] {
        let v = b.ok("speed_test", json!({ "to": "10.77.0.40", "seconds": 2, "streams": streams })).await;
        println!("to iperf3 with {streams}: down {} up {} ping {} note {:?}", v["down"]["mbps"], v["up"]["mbps"], v["ping"], v["note"]);
        near(&v["down"], 100.0, 1e6);
        near(&v["up"], 100.0, 1e6);
        assert_eq!(v["note"], "");
    }
}
