//! Controller Migration against a made-up engine: the shapes of the area `migrate`, invented names.
use area::record::Recording;
use area::testing::Bench;
use area::{AreaResult, LiveEvent, Value, json};
use std::sync::{Arc, Mutex};

const PAGE: &str = "Controller Migration";
type Shared = Arc<Mutex<Value>>;

fn choices() -> Value {
    json!({ "project": "Lake House", "version": "4.3.0", "can": true, "why_not": "", "controllers": [
        { "id": 11, "name": "Old EA-3", "room": "Rack", "model": "EA-3", "address": "192.0.2.10", "main": true, "version": "4.3.0", "can_be_old": true, "why_not_old": "",
          "to": [{ "id": 12, "can": true, "why_not": "" }, { "id": 13, "can": false, "why_not": "It does not answer. Is it plugged in?" }] },
        { "id": 12, "name": "New CORE 5", "room": "Rack", "model": "CORE 5", "address": "192.0.2.20", "main": false, "version": "4.3.0", "can_be_old": true, "why_not_old": "", "to": [] },
        { "id": 13, "name": "Attic CORE 1", "room": "Attic", "model": "CORE 1", "address": "192.0.2.30", "main": false, "version": "", "can_be_old": false, "why_not_old": "It does not answer. Is it plugged in?", "to": [] }] })
}
fn plan() -> Value {
    json!({ "can": true, "why_not": "", "project": "Lake House", "changed": false, "registered": "no", "zigbee": "classic",
        "from": { "id": 11, "name": "Old EA-3", "model": "EA-3", "address": "192.0.2.10", "version": "4.3.0" }, "to": { "id": 12, "name": "New CORE 5", "model": "CORE 5", "address": "192.0.2.20", "version": "4.3.0" },
        "moves": { "project": true, "wires": true, "zigbee": true },
        "steps": [{ "key": "backup", "title": "Make a backup", "does": "The project is saved on this computer." }, { "key": "stop_old", "title": "Switch off the old controller", "does": "Its Director stops." }, { "key": "proof", "title": "Prove it", "does": "Everything is read back." }],
        "wires": [{ "key": "a", "old_name": "IR OUT 1", "new_name": "IR OUT 1", "other_name": "Living Room TV", "class": "IR_OUT" }, { "key": "b", "old_name": "RELAY 1", "new_name": "RELAY 2", "other_name": "Garage Door", "class": "RELAY" }],
        "not_moved": [{ "old_name": "SERIAL 4", "other_name": "Pool Pump", "class": "RS_232", "why": "The new controller has no free serial port." }],
        "warnings": ["The remotes have to be told about the new controller."] })
}
fn move_(state: &str, running: bool, is: [&str; 3], back: bool) -> Value {
    let mut p = plan();
    for (s, is) in p["steps"].as_array_mut().unwrap().iter_mut().zip(is) { s["is"] = json!(is); s["said"] = json!(if is == "failed" { "The old controller did not stop." } else { "" }) }
    for (k, v) in [("there", json!(true)), ("state", json!(state)), ("running", json!(running)), ("now", json!("Sending the project")), ("back", json!([])), ("backup", json!("Lake House before the move")), ("file", json!("/tmp/a.c4p")),
        ("old_is", json!("Old EA-3 still runs the project.")), ("new_is", json!("New CORE 5 is empty.")), ("next", json!("Press Continue to try again.")), ("can_go_on", json!(!running)), ("can_go_back", json!(back))] { p[k] = v }
    p
}
fn none() -> Value { json!({ "there": false, "state": "none", "running": false }) }
fn start(first: Value) -> (Bench, Shared) {
    let s: Shared = Arc::new(Mutex::new(first));
    let (a, b, c, d) = (s.clone(), s.clone(), s.clone(), s.clone());
    let rec = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        .on("migrate", "choices", |_| Ok(choices()))
        .on("migrate", "plan", |_| Ok(plan()))
        .on("migrate", "status", move |_| Ok(a.lock().unwrap().clone()))
        .on("migrate", "run", move |_| -> AreaResult { *b.lock().unwrap() = move_("running", true, ["done", "running", "waiting"], true); Ok(json!({ "started": true })) })
        .on("migrate", "rollback", move |_| -> AreaResult { *c.lock().unwrap() = move_("back_done", false, ["done", "done", "done"], false); Ok(json!({ "started": true })) })
        .on("migrate", "put_away", move |_| -> AreaResult { *d.lock().unwrap() = none(); Ok(json!({})) })
        .on("migrate", "resume", |_| Ok(json!({ "started": true })))
        .on("migrate", "stop", |_| Ok(json!({})))
        .on("migrate", "report", |_| Ok(json!({ "name": "Move.txt", "text": "All of it" })))
        .on("tools", "save_text", |_| Ok(json!({ "file": "/tmp/Move.txt" })));
    let mut t = Bench::sized(ui_tools::module(), rec, 1280.0, 800.0);
    t.settle();
    t.click(PAGE);
    (t, s)
}
fn has(t: &Bench, part: &str) -> bool { use egui_kittest::kittest::NodeT; t.h.root().children_recursive().any(|n| { let n = n.accesskit_node(); n.label().is_some_and(|l| l.contains(part)) || n.value().is_some_and(|v| v.contains(part)) }) }
fn news(t: &mut Bench) { t.world().ops.put(LiveEvent { kind: "area", name: "migrate.step".into(), data: json!({}) }); t.settle() }

#[test]
fn nothing_is_sent_before_the_plan_was_seen_and_the_question_answered() {
    let (mut t, _) = start(none());
    // The one that cannot be chosen says why; the only one that fits is chosen already.
    assert!(has(&t, "It does not answer. Is it plugged in?"));
    assert!(!t.sees("Choose Attic CORE 1"));
    t.click("Show the Plan");
    let asked = t.calls("migrate", "plan");
    assert_eq!(asked, [json!({ "from": 11, "to": 12, "wires": true, "zigbee": true })]);
    for s in ["Living Room TV", "Pool Pump", "The remotes have to be told"] { assert!(has(&t, s), "{s}"); }
    t.click("Move Garage Door");
    assert!(has(&t, "Connections: 1 of 2 move"));
    t.click("Start the Move...");
    for s in ["Move from Old EA-3 to New CORE 5?", "192.0.2.10", "192.0.2.20"] { assert!(has(&t, s), "{s}"); }
    assert!(!t.asked("migrate", "run"));
    t.click("Cancel");
    assert!(!t.asked("migrate", "run"));
    t.click("Start the Move...");
    t.click("Start the Move");
    assert_eq!(t.calls("migrate", "run"), [json!({ "from": 11, "to": 12, "wires": true, "zigbee": true, "skip": ["b"], "confirm": true })]);
    assert!(has(&t, "Sending the project") && has(&t, "Leave both controllers plugged in"));
    // While it runs there is one button.
    assert!(t.sees("Stop After This Step") && !t.sees("Continue") && !t.sees("Go Back..."));
    t.click("Stop After This Step");
    assert!(t.asked("migrate", "stop"));
}
#[test]
fn a_failed_move_says_where_it_stands_and_goes_back_after_a_question() {
    let (mut t, s) = start(move_("failed", false, ["done", "failed", "waiting"], true));
    for x in ["The old controller did not stop.", "Old EA-3 still runs the project.", "New CORE 5 is empty.", "Press Continue to try again."] { assert!(has(&t, x), "{x}"); }
    assert!(!t.sees("I Did It"));
    t.click("Continue");
    assert_eq!(t.calls("migrate", "resume"), [json!({ "confirm": true })]);
    t.click("Go Back...");
    assert!(!t.asked("migrate", "rollback"));
    t.click("Go Back");
    assert_eq!(t.calls("migrate", "rollback"), [json!({ "confirm": true })]);
    assert!(has(&t, "It was taken back."));
    t.click("Save the Report");
    assert_eq!(t.calls("tools", "save_text")[0]["text"], "All of it");
    t.click("Close This Move");
    assert_eq!(s.lock().unwrap()["state"], "none");
    assert!(t.sees("Show the Plan"));
}
#[test]
fn what_a_person_has_to_do_waits_for_the_person() {
    let (mut t, s) = start(move_("asks", false, ["done", "asks", "waiting"], true));
    t.click("I Did It");
    assert_eq!(t.calls("migrate", "resume"), [json!({ "confirm": true, "go_on": true })]);
    let mut done = move_("done", false, ["done", "done", "done"], true);
    done["steps"][1]["is"] = json!("by_hand");
    *s.lock().unwrap() = done;
    news(&mut t);
    assert!(has(&t, "Something is left for you") && has(&t, "Pool Pump"));
    assert!(!t.sees("Continue") && t.sees("Go Back..."));
}
/// Registering waits for nobody. Both places where it is done stand beside it until it is.
#[test]
fn unregistering_and_registering_lead_to_both_places() {
    let mut asks = move_("asks", false, ["done", "asks", "waiting"], true);
    asks["steps"][1]["key"] = json!("unregister");
    let (mut t, s) = start(asks);
    t.click("Open in OvrC");
    assert!(t.world().sent.contains(&area::Msg::Other { to: "ovrc", what: "control", data: Value::Null }));
    let mut done = move_("done", false, ["done", "done", "done"], true);
    done["steps"][1]["is"] = json!("by_hand");
    done["steps"][1]["key"] = json!("register");
    *s.lock().unwrap() = done;
    news(&mut t);
    assert!(has(&t, "Register the controller:") && t.sees("Open in OvrC"));
    t.click("Open Account Services");
    assert!(!has(&t, "Register the controller:"));
}
/// The program is connected to nothing in the middle of a move: the move stands over whatever is there then.
#[test]
fn it_stays_on_the_screen_without_a_connection() {
    let mut rec = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap().on("migrate", "status", |_| Ok(move_("broken_off", false, ["done", "running", "waiting"], true)));
    rec.status = json!({ "state": "disconnected" });
    let mut t = Bench::sized(ui_tools::module(), rec, 1280.0, 800.0);
    t.settle();
    assert!(!has(&t, "The move was broken off") && !t.asked("migrate", "status"));
    t.world().settings.set("tools.migrate.unfinished", true);
    t.settle();
    assert!(has(&t, "The move was broken off") && t.sees("Continue"));
    t.click("Go Back...");
    assert!(has(&t, "Go back to Old EA-3?"));
    t.click("Cancel");
    t.click("Later");
    assert!(!has(&t, "The move was broken off"));
}
