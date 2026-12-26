//! Ping with graphs, the route, and names.
use crate::{Look, house};
use area::json;
use egui::Key;
use house::{Start, now};

fn open() -> Look { let mut l = Look::new(Start::default()); l.see("Front Gate"); l.page("Ping"); l.see("Nothing is watched"); l }

#[test]
fn watch() {
    let mut l = open();
    assert!(l.find("Watch")[0].off);
    l.write("Address or name", "10.77.0.10");
    l.key(Key::Enter);
    assert_eq!(l.last("watch_start"), json!({ "targets": ["10.77.0.10"] }));
    // It has the name of the device.
    l.see("core3-000FFF100010");
    l.see("Average");
    // The next one can be typed right away.
    l.types("10.77.0.99");
    l.key(Key::Enter);
    assert_eq!(l.last("watch_start"), json!({ "targets": ["10.77.0.99"] }));
    l.see("Gone, ");
    assert!(l.find("Address or name")[0].value.is_empty(), "ready for the next one");
    // The usual ones are one click away, and go from the list when they are watched.
    l.press("Internet");
    assert_eq!(l.last("watch_start"), json!({ "targets": ["1.1.1.1"] }));
    l.until("the idea is used up", |l| l.find("Internet").is_empty());
    let ago = |l: &mut Look| l.last("watches")["minutes"].as_i64().unwrap();
    assert_eq!(ago(&mut l), 5);
    l.press("1 hour"); assert_eq!(ago(&mut l), 60);
    l.press("1 day"); assert_eq!(ago(&mut l), 1440);
    l.press("5 min"); assert_eq!(ago(&mut l), 5);
    // From the left: the short time first.
    let x = |l: &Look, n: &str| l.find(n)[0].rect.left();
    assert!(x(&l, "5 min") < x(&l, "1 hour") && x(&l, "1 hour") < x(&l, "1 day"));
}

#[test]
fn stop_and_go_on() {
    let mut l = open();
    for ip in ["10.77.0.10", "10.77.0.20"] { l.write("Address or name", ip); l.press("Watch"); }
    l.see("core3-000FFF100010");
    l.press_nth("Stop", 0);
    l.see("Stopped");
    assert!(l.last("watch_stop")["forget"].is_null());
    l.press("Go on");
    l.not("Stopped");
    l.press_nth("Take off the list", 1);
    l.until("one is left", |l| l.find("Take off the list").len() == 1);
    l.see("core3-000FFF100010");
    l.press("more");
    l.press("Stop all");
    l.see("Stopped");
    l.press("more");
    l.press("Clear the list");
    l.see("Nothing is watched");
}

#[test]
fn the_scale_can_be_read_beside_an_outage() {
    // The numbers of the scale stand left of the graph, where no red bar covers them.
    let mut l = open();
    l.write("Address or name", "10.77.0.99");
    l.press("Watch");
    l.see("Gone, ");
    let scale: Vec<_> = l.painted().into_iter().filter(|p| p.text.ends_with(" ms") && p.text.len() < 8 && p.rect.left() > 420.0).collect();
    assert!(!scale.is_empty());
    let mut graph = None;
    fn find(s: &egui::Shape, out: &mut Option<egui::Rect>) { match s { egui::Shape::Rect(r) if r.rect.width() > 400.0 && r.rect.height() > 40.0 && r.rect.height() < 90.0 => *out = Some(r.rect), egui::Shape::Vec(v) => v.iter().for_each(|s| find(s, out)), _ => {} } }
    for s in &l.t.h.output().shapes { find(&s.shape, &mut graph) }
    let graph = graph.expect("the graph");
    for p in scale.iter().filter(|p| p.rect.right() < graph.left() + 40.0) { assert!(p.rect.right() <= graph.left(), "{p:?} is in the graph {graph:?}") }
}

#[test]
fn the_route() {
    let mut l = open();
    l.press("Route");
    l.see("Every router on the way");
    l.write("Address or name", "203.0.113.9");
    // The steps come in one after the other, before the answer.
    l.press("Find the route");
    for t in ["Example Gateway", "street-1.provider.example", "Does not answer (that alone is not a fault)", "server.example", "It arrives after 4 steps."] { l.see(t) }
    l.write("Address or name", "203.0.113.70");
    l.key(Key::Enter);
    l.see("cannot get further");
    l.see("It does not arrive");
    l.not("It arrives after");
}

#[test]
fn a_route_without_steps_between() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "trace", |_| Ok(json!({ "target": "10.77.0.2", "address": "10.77.0.2", "arrived": true, "hops": [{ "hop": 1, "addresses": ["10.77.0.2"], "ms": [0.4, 0.5, 0.4], "name": "", "refused": false }] }))));
    l.see("Front Gate");
    l.choose("rack-switch", "Find the route to it");
    l.see("It is on this network: no router stands between.");
    l.see("rack-switch");
}

#[test]
fn a_route_that_cannot_be_asked() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "trace", |_| Err(area::AreaError::new(501, "unsupported", "This computer does not allow it."))));
    l.page("Ping");
    l.press("Route");
    l.write("Address or name", "10.77.0.2");
    l.press("Find the route");
    l.see("This computer does not allow it.");
}

#[test]
fn steps_while_it_looks() {
    let mut l = open();
    l.press("Route");
    l.write("Address or name", "203.0.113.9");
    for h in house::steps("trace") { l.tell("net.trace", h) }
    l.see("street-1.provider.example");
    // Those of another route do not belong here.
    l.tell("net.trace", json!({ "target": "10.77.0.77", "hop": { "hop": 1, "addresses": ["10.77.0.77"], "ms": [1.0], "name": "not-here.example" } }));
    assert!(!l.has("not-here.example"));
}

#[test]
fn names() {
    let mut l = open();
    l.press("Names (DNS)");
    l.see("Every name server is asked on its own");
    l.write("Name or address", "rack-switch.example");
    l.take("Kind", "Mail (MX)");
    l.write("Server (this computer's)", "10.77.0.1, 10.77.0.2");
    l.press("Look up");
    assert_eq!(l.last("dns"), json!({ "name": "rack-switch.example", "type": "MX", "servers": ["10.77.0.1", "10.77.0.2"] }));
    l.see("kept for 2 min");
    l.see("It did not answer.");
    l.write("Name or address", "not-there.example");
    l.key(Key::Enter);
    l.see("It says this name does not exist.");
    let _ = now();
}

/// The way measured on and on: loss, average and worst of every step, until it is stopped.
#[test]
fn the_way_is_kept_measured() {
    let mut l = Look::new(Start::default());
    l.page("Ping");
    l.press("Route");
    l.write("Address or name", "203.0.113.9");
    l.press("Keep measuring");
    assert_eq!(l.last("way_start")["target"], "203.0.113.9");
    l.see("Worst");
    l.see("street-1.provider.example");
    l.see("Hardly anything gets lost up to the target");
    l.press("Stop measuring");
    l.see("Stopped. Asked: 8 times");
    // Other steps lose nothing, the last two do.
    let mut l = Look::with(Start::default(), |r| r.on("net", "way", |_| { let mut v = house::ok("way", ""); v["running"] = json!(true); for i in [2, 3] { v["steps"][i]["lost"] = json!(4) } v["steps"][2]["addresses"] = json!(["198.51.100.7"]); Ok(v) }));
    l.page("Ping");
    l.press("Route");
    l.see("Answers get lost from step 3 on (198.51.100.7)");
}
