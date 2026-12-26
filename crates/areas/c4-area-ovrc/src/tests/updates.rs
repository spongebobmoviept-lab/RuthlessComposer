//! Updates of a device and of a controller. `native/OVRC-FULL.md`, slice 4: no way back, a person only, one at a time.
use super::*;
use crate::KEY;
use c4_ctx::{OpSet, Program, Run};
use std::time::Duration;

const START: &str = "POST v1/devices/firmwareupdate";

fn program(d: &Desk) -> Program {
    Program::new(d.ctx.clone(), vec![OpSet { key: KEY, ops: OPS, dispatch: |op, args, ctx| Box::pin(async move { dispatch(&op, args, &ctx).await }) }])
}
async fn typed_yes(d: &Desk, op: &str, args: Value) -> (Value, Value) {
    let q = detail(&d.err(op, args).await);
    let v = d.ok("answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] })).await;
    (q, v)
}
fn newer(d: &Desk, id: &str) {
    d.stand.device(id, |v| v["isFirmwareUpdateAvailable"] = json!(true));
}
/// A controller OvrC would update, connected here, with a backup from just now.
fn ready() -> Desk {
    let d = Desk::on();
    newer(&d, EA1);
    d.stand.device(EA1, |v| v["osUpdateFlow"] = json!("v2"));
    d.stand.change(|w| w.controller["registered"] = json!(true));
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    backup(&d.ctx, 5);
    d
}

#[tokio::test(start_paused = true)]
async fn what_is_out_of_date_stands_in_the_order_it_is_done() {
    let d = Desk::on();
    assert!(d.ok("updates", json!({ "location": MAIN })).await["says"].as_str().unwrap().contains("newest version"));
    for id in [EA1, ROUTER, SWITCH, WATTBOX, AMP] {
        newer(&d, id);
    }
    let v = d.ok("updates", json!({ "location": MAIN, "again": true })).await;
    let names: Vec<&str> = v["updates"].as_array().unwrap().iter().map(|u| u["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Patio Amplifier", "Rack WattBox", "Rack Switch", "Router", "EA-1"], "what the house hangs on last, the controller at the very end");
    assert_eq!((&v["updates"][0]["answers"], &v["updates"][3]["last"], &v["updates"][4]["os"]), (&json!(false), &json!(true), &json!(true)));
    let v = d.ok("update", json!({ "device": SWITCH })).await;
    assert_eq!((&v["now"], &v["new"], &v["notes"], &v["can"], &v["why_not"]), (&json!("1.2.3"), &json!("1.3.0"), &json!("Made up"), &json!(true), &Value::Null));
    let v = d.ok("update", json!({ "device": WAP })).await;
    assert_eq!((&v["new"], &v["can"]), (&Value::Null, &json!(false)));
}

#[tokio::test(start_paused = true)]
async fn one_device_and_none_after_it_while_it_is_not_back() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "update_start", json!({ "device": SWITCH })).await;
    let says = q["says"].as_str().unwrap();
    assert!(says.contains("from 1.2.3 to 1.3.0") && says.contains("up to ten minutes") && says.contains("may not go back") && says.contains("cut off from the internet"), "{says}");
    assert_eq!((&q["type"], &v["done"], &v["running"]), (&json!("Rack Switch"), &Value::Null, &json!(true)));
    assert_eq!(d.stand.changes()[0].body, json!({ "deviceId": SWITCH, "url": "https://made-up.example.invalid/new.bin" }));

    // It runs: no second one, no restart, and nothing to stop.
    assert_eq!(d.err("update_start", json!({ "device": SWITCH })).await.status, 409);
    assert!(d.err("update_stop", json!({ "device": SWITCH })).await.message.contains("begun already"));
    assert!(d.err("restart", json!({ "device": SWITCH })).await.message.contains("An update runs on it"));
    let fw = |w: &mut World, id: &str| drop(w.firmware.insert(id.into(), json!({ "current": { "version": "1.2.3" }, "upgrade": { "version": "2.0", "url": "https://made-up.example.invalid/w.bin" } })));
    d.stand.change(|w| { fw(w, WATTBOX); fw(w, "aaaaaaaaaaaaaaaaaaaaaa11") });
    // Not here, and not in another house either.
    for id in [WATTBOX, "aaaaaaaaaaaaaaaaaaaaaa11"] {
        let e = d.err("update_start", json!({ "device": id })).await;
        assert_eq!((e.code.as_str(), &detail(&e)["name"]), ("one_at_a_time", &json!("Rack Switch")));
    }
    assert_eq!(d.stand.count(START), 1);
    // It is back with the new version.
    d.stand.device(SWITCH, |v| { v["firmwareUpdateStatus"] = Value::Null; v["firmware"] = json!("1.3.0") });
    typed_yes(&d, "update_start", json!({ "device": WATTBOX })).await;
    assert_eq!(d.stand.count(START), 2);
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_got_lost_is_not_followed_by_a_second_start() {
    let d = Desk::on();
    d.stand.lose(START);
    let (_, v) = typed_yes(&d, "update_start", json!({ "device": SWITCH })).await;
    assert_eq!((&v["clear"], &v["done"]), (&json!(false), &Value::Null));
    assert_eq!(d.stand.count(START), 1);
    d.stand.device(SWITCH, |v| v["firmwareUpdateStatus"] = Value::Null);
    d.stand.change(|w| drop(w.firmware.insert(WATTBOX.into(), json!({ "upgrade": { "version": "2.0", "url": "x" } }))));
    assert_eq!(d.err("update_start", json!({ "device": WATTBOX })).await.code, "one_at_a_time");
    // After twenty minutes nobody is waited for any more.
    tokio::time::sleep(Duration::from_secs(21 * 60)).await;
    assert_eq!(d.err("update_start", json!({ "device": WATTBOX })).await.code, "needs_yes");
}

#[tokio::test(start_paused = true)]
async fn an_update_that_waits_can_be_stopped_and_what_does_not_answer_is_left_alone() {
    let d = Desk::on();
    assert!(d.err("update_stop", json!({ "device": SWITCH })).await.message.contains("No update waits"));
    d.stand.device(SWITCH, |v| v["firmwareUpdateStatus"] = json!("WAITING"));
    let (_, v) = typed_yes(&d, "update_stop", json!({ "device": SWITCH })).await;
    assert_eq!((&v["done"], d.changes()), (&json!(true), vec!["DELETE v1/devices/firmwareupdate".to_string()]));
    d.stand.device(SWITCH, |v| v["connectionState"] = json!("STATE2"));
    assert!(d.err("update_start", json!({ "device": SWITCH })).await.message.contains("not fully online"));
    assert!(d.err("update_start", json!({ "device": EA1 })).await.message.contains("os_update"));
}

/// Everything that has to be there before a controller gets a new OS, taken away one by one.
#[tokio::test(start_paused = true)]
async fn a_controller_is_not_updated_while_anything_is_missing() {
    type Break = fn(&Desk);
    let all: [(&str, Break); 8] = [
        ("newest", |d| d.stand.change(|w| drop(w.firmware.remove(EA1)))),
        ("offline", |d| d.stand.device(EA1, |v| v["connectionState"] = json!("STATE3"))),
        ("not_registered", |d| d.stand.change(|w| w.controller["registered"] = json!(false))),
        ("restricted", |d| d.stand.change(|w| w.os_limits["restrictions"] = json!(["Update the Example driver first"]))),
        ("restricted", |d| d.stand.change(|w| w.os_limits["restrictions"] = json!([7]))),
        ("not_asked", |d| d.stand.instead("GET v2/control4/updaterestrictions", Answer::Json(500, message(2500, "")), 99)),
        ("not_connected", |d| connected(&d.ctx, Some(("control4_ea3_000FFF0000EE", "Elsewhere", 9)))),
        ("runs", |d| d.stand.change(|w| w.os_run = json!({ "update": { "id": "run-1", "final": false, "stage": "INSTALLING", "canCancel": false } }))),
    ];
    for (code, f) in all {
        let d = ready();
        f(&d);
        let e = d.err("os_update", json!({ "device": EA1 })).await;
        assert_eq!(e.code, code, "{e:?}");
        assert!(d.changes().is_empty() && e.message.ends_with("Nothing was sent."));
        let s = d.ok("os_state", json!({ "device": EA1, "again": true })).await;
        assert_eq!((&s["can"], &s["why"]), (&json!(false), &json!(code)));
    }
    // An old backup is none.
    let d = Desk::on();
    newer(&d, EA1);
    d.stand.change(|w| w.controller["registered"] = json!(true));
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    backup(&d.ctx, 90);
    assert_eq!(d.err("os_update", json!({ "device": EA1 })).await.code, "needs_backup");
}

#[tokio::test(start_paused = true)]
async fn the_os_goes_on_and_says_how_far_it_is() {
    let d = ready();
    let s = d.ok("os_state", json!({ "device": EA1 })).await;
    assert_eq!((&s["now"], &s["new"], &s["can"], &s["others"][0]["name"], &s["run"]), (&json!("3.4.3.1000"), &json!("4.0.0.2000"), &json!(true), &json!("Kitchen Screen"), &Value::Null));
    assert_eq!((&s["notes"], &s["notes_link"]), (&Value::Null, &json!("https://made-up.example.invalid/notes")));
    let (q, v) = typed_yes(&d, "os_update", json!({ "device": EA1 })).await;
    assert!(q["says"].as_str().unwrap().contains("There is no way back") && q["warnings"].to_string().contains("cloud backup of its own"), "{q}");
    assert_eq!((&q["type"], &v["done"]), (&json!("EA-1"), &Value::Null));
    let sent = &d.stand.changes()[0];
    assert_eq!((sent.call(), &sent.body), (format!("POST v1/control4/{EA1}/osupdates"), &json!({ "targetVersion": "4.0.0.2000", "backup": true, "includeSecondaries": false })));

    let s = d.ok("os_state", json!({ "device": EA1, "again": true })).await;
    assert_eq!((&s["why"], &s["run"]["can_stop"], &s["run"]["devices"][0]["state"]), (&json!("runs"), &json!(true), &json!("Waits")));
    // Nothing else for this controller, and for no other house.
    assert_eq!(d.err("restart", json!({ "device": EA1 })).await.status, 409);
    assert_eq!(d.err("update_start", json!({ "device": SWITCH })).await.code, "one_at_a_time");
    let (_, v) = typed_yes(&d, "os_stop", json!({ "device": EA1 })).await;
    assert_eq!((&v["done"], d.changes()[1].as_str()), (&Value::Null, format!("POST v1/control4/{EA1}/osupdates/run-1/cancel").as_str()));
    // OvrC does not offer it any more.
    assert!(d.err("os_stop", json!({ "device": EA1 })).await.message.contains("does not offer"));
    d.stand.change(|w| w.os_run = json!({ "update": { "id": "run-1", "final": true, "stage": "DONE", "canCancel": true, "outcome": { "result": "FAILED", "cause": { "message": "The disk is full.", "nextStep": "Free some room." } } } }));
    let s = d.ok("os_state", json!({ "device": EA1, "again": true })).await;
    assert_eq!((&s["run"]["over"], &s["run"]["can_stop"], &s["run"]["says"], &s["run"]["good"]), (&json!(true), &json!(false), &json!("The update did not work. The disk is full. Free some room."), &json!(false)));
}

/// No room for another cloud backup: OvrC's page deletes the oldest one for it. This program deletes nothing.
#[tokio::test(start_paused = true)]
async fn an_old_cloud_backup_is_not_deleted_for_an_update_and_the_older_way_has_its_own_call() {
    let d = ready();
    d.stand.change(|w| w.os_limits["full"] = json!(true));
    d.stand.device(EA1, |v| drop(v.as_object_mut().unwrap().remove("osUpdateFlow")));
    let (q, _) = typed_yes(&d, "os_update", json!({ "device": EA1 })).await;
    assert!(q["warnings"].to_string().contains("deletes none"), "{q}");
    assert_eq!(d.changes(), ["POST v1/control4/update"]);
    assert_eq!(d.stand.changes()[0].body, json!({ "deviceId": EA1, "backupProject": false, "osVersion": "4.0.0.2000", "url": "https://made-up.example.invalid/os?a=1&b=2" }));
    let s = d.ok("os_state", json!({ "device": EA1, "again": true })).await;
    assert_eq!((&s["run"]["says"], &s["run"]["can_stop"]), (&json!("It waits to begin."), &json!(true)));
    typed_yes(&d, "os_stop", json!({ "device": EA1 })).await;
    assert_eq!(d.changes()[1], "DELETE v1/control4/update");
}

#[tokio::test]
async fn an_ai_starts_and_stops_no_update() {
    let d = Desk::on();
    let p = program(&d);
    for (op, id) in [("update_start", SWITCH), ("update_stop", SWITCH), ("os_update", EA1), ("os_stop", EA1)] {
        assert_eq!(p.run(KEY, op, json!({ "device": id, "yes": true }), Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty(), "refused before anything is even read");
}
