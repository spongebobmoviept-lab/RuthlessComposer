//! The rest of a WattBox: what it does by itself. `native/OVRC-FULL.md`, slice 7.
use super::*;
use crate::KEY;
use c4_ctx::{OpSet, Program, Run};

const HOSTS: &str = "v1/wattbox/websiteconfig";
const TIMERS: &str = "v1/wattbox/schedules";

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
fn says(q: &Value) -> &str {
    q["says"].as_str().unwrap()
}
fn with_battery(d: &Desk) {
    d.stand.device(WATTBOX, |v| v["hasUps"] = json!(true));
    d.stand.change(|w| w.outlets["autoReboot"] = json!(false));
}

#[tokio::test(start_paused = true)]
async fn one_page_shows_what_a_wattbox_does_by_itself() {
    let d = Desk::on();
    with_battery(&d);
    let v = d.ok("watt_care", json!({ "device": WATTBOX })).await;
    assert_eq!((&v["missing"], &v["self_restart"], &v["hosts_most"], v["hosts"].as_array().unwrap().len()), (&json!([]), &json!(false), &json!(5), 2));
    assert_eq!(v["outlets"][2]["rule"], "When any of \"Another\", \"Example\" do not answer.");
    assert_eq!((&v["outlets"][2]["when"], &v["outlets"][0]["when"], &v["outlets"][2]["network"], &v["outlets"][0]["battery"]), (&json!("any"), &json!("never"), &json!(true), &json!("never")));
    assert_eq!(v["timers"][0]["says"], "every Sunday and Saturday at 23:30 it switches off outlet 1, \"Receiver\"; outlet 7, \"Subwoofer\"");
    assert_eq!((&v["times"]["tries"], &v["voltage"], &v["telnet"], &v["battery"]["alarm"]["on"], &v["today"]), (&json!(2), &json!("normal"), &json!(true), &json!(true), &json!("2026-01-02")));
    // Nothing is plugged in: that is not minus twenty degrees.
    assert_eq!((&v["sensors"]["list"][0]["celsius"], &v["sensors"]["list"][1]["celsius"]), (&json!(24.5), &Value::Null));
    assert_eq!((&v["alarms"][0]["does"], &v["alarms"][0]["network"], &v["alarms"][0]["celsius"]), (&json!("when it begins: switch off outlet 3"), &json!(true), &json!(40.0)));
    // What a button does that the program cannot read counts as dangerous.
    assert_eq!((&v["buttons"][0]["does"], &v["buttons"][1]["set"], &v["buttons"][2]["does"], &v["buttons"][2]["network"]), (&json!("Switch on: outlet 1, \"Receiver\". Restart: outlet 3, \"Modem\""), &json!(false), &Value::Null, &json!(true)));

    // A model without some of it, and one without a battery.
    let d = Desk::on();
    d.stand.instead("GET v1/wattbox/sensordata", Answer::Json(500, message(2000, "")), 9);
    d.stand.change(|w| w.pieces.get_mut(HOSTS).unwrap()["operators"][0] = json!("XOR"));
    let v = d.ok("watt_care", json!({ "device": WATTBOX })).await;
    assert_eq!((&v["missing"], &v["sensors"], &v["hosts"], &v["battery"]), (&json!(["what it pings", "its sensors"]), &Value::Null, &Value::Null, &Value::Null));
    assert_eq!(d.stand.count("GET v1/wattbox/upsconfig"), 0);
    assert_eq!(d.err("self_restart_rule", json!({ "device": WATTBOX, "outlet": 3, "when": "never" })).await.status, 501);
    assert_eq!(d.err("watt_care", json!({ "device": SWITCH })).await.status, 400);
    assert!(d.changes().is_empty());
}

/// What can switch an outlet with nobody there: an AI is refused before anything is asked of OvrC.
#[tokio::test]
async fn an_ai_cannot_even_ask_for_what_switches_by_itself() {
    let d = Desk::on();
    let p = program(&d);
    d.stand.forget();
    for (op, a) in [
        ("self_restart", json!({ "device": WATTBOX, "on": true })), ("self_restart_host", json!({ "device": WATTBOX, "name": "X", "host": "example.com" })), ("self_restart_rule", json!({ "device": WATTBOX, "outlet": 1, "when": "any", "hosts": ["Example"] })), ("self_restart_times", json!({ "device": WATTBOX, "tries": 0 })),
        ("timer_set", json!({ "device": WATTBOX, "timer": 1, "on": false })), ("battery_change", json!({ "device": WATTBOX, "outlet": 1, "at": "50" })), ("alarm_change", json!({ "device": WATTBOX, "alarm": 1, "on": false })), ("button_empty", json!({ "device": WATTBOX, "button": "button1" })), ("button_press", json!({ "device": WATTBOX, "button": "button1" })), ("power_back", json!({ "device": WATTBOX, "what": "timers" })),
    ] {
        assert_eq!(p.run(KEY, op, a, Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty());
    assert_eq!(p.run(KEY, "voltage_range", json!({ "device": WATTBOX, "range": "wide" }), Run::ai(0)).await.unwrap_err().code, "needs_yes");
}

#[tokio::test(start_paused = true)]
async fn it_restarts_an_outlet_when_an_address_does_not_answer() {
    let d = Desk::on();
    with_battery(&d);
    // A new address goes in by name, the empty places stay as many as they have to, and nothing hangs on it yet.
    let (q, v) = typed_yes(&d, "self_restart_host", json!({ "device": WATTBOX, "name": "Bank", "host": "bank.example.com" })).await;
    assert!(q["warnings"].to_string().contains("answers the WattBox after 12 ms") && says(&q).contains("restarts nothing until an outlet is set to it"), "{q}");
    assert_eq!((&v["done"], d.stand.count("POST v1/wattbox/pinghosts")), (&json!(true), 1));
    let names: Vec<String> = last(&d)["sites"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Another", "Bank", "Example", "", ""]);
    // One that does not answer is said before, because the outlets would go off again and again.
    let q = detail(&d.err("self_restart_host", json!({ "device": WATTBOX, "name": "example", "host": "192.0.2.99", "protocol": "udp" })).await);
    assert!(q["warnings"].to_string().contains("did not answer the WattBox just now") && says(&q).contains("outlet 3, \"Modem\""), "{q}");

    let (q, v) = typed_yes(&d, "self_restart_rule", json!({ "device": WATTBOX, "outlet": 1, "when": "all", "hosts": ["bank", "Example"] })).await;
    assert_eq!(says(&q), "Let \"Rack WattBox\" at Lake House, Main House restart outlet 1, \"Receiver\" by itself, when all of \"bank\", \"Example\" do not answer? Type \"Rack WattBox\" to go on.");
    assert!(q["warnings"].to_string().contains("switched off for the whole WattBox now"), "{q}");
    let b = last(&d);
    assert_eq!((&v["done"], &b["operators"][0], &b["operators"][2], &b["sites"][1]["outlets"], &b["sites"][2]["outlets"], &b["sites"][0]["outlets"]), (&json!(true), &json!("AND"), &json!("OR"), &json!([1]), &json!([1, 3]), &json!([3])));
    assert_eq!(d.err("self_restart_rule", json!({ "device": WATTBOX, "outlet": 1, "when": "any", "hosts": ["Nobody"] })).await.status, 404);
    assert_eq!(d.err("self_restart_rule", json!({ "device": WATTBOX, "outlet": 9, "when": "never" })).await.status, 404);

    // Switched on, the question names every outlet it can touch.
    let (q, v) = typed_yes(&d, "self_restart", json!({ "device": WATTBOX, "on": true })).await;
    assert!(says(&q).contains("outlet 1, \"Receiver\", when all of \"Bank\", \"Example\" do not answer; and outlet 3, \"Modem\", when any of"), "{q}");
    assert!(q["warnings"].to_string().contains("The house needs outlet 3"), "{q}");
    assert_eq!((&v["done"], d.changes().last().unwrap().as_str()), (&json!(true), "POST v1/wattbox/autoreboot/enable"));

    let (q, _) = typed_yes(&d, "self_restart_times", json!({ "device": WATTBOX, "tries": 0, "every": 1 })).await;
    assert!(q["warnings"].to_string().contains("without end") && says(&q).contains("it pings every 1 minute") && says(&q).contains("Until now: it pings every 5 minutes, waits 10 seconds"), "{q}");
    assert_eq!(last(&d), json!({ "deviceId": WATTBOX, "timeoutBeforeReset": 10, "continuousTimeouts": 3, "pingDelay": 1, "rebootAttempts": 0 }));
    for (k, n) in [("every", 31), ("wait", 0), ("misses", 11), ("tries", 11)] {
        assert_eq!(d.err("self_restart_times", json!({ "device": WATTBOX, k: n })).await.status, 400, "{k}");
    }
    let (q, _) = typed_yes(&d, "self_restart_host", json!({ "device": WATTBOX, "name": "Bank", "remove": true })).await;
    assert!(q["warnings"].to_string().contains("outlet 1"), "{q}");
    // Back as it was before the last change.
    let (_, v) = typed_yes(&d, "power_back", json!({ "device": WATTBOX, "what": "hosts" })).await;
    assert_eq!((&v["done"], &last(&d)["sites"][1]["name"]), (&json!(true), &json!("Bank")));
    assert_eq!(d.err("power_back", json!({ "device": WATTBOX, "what": "vlans" })).await.status, 400);
    let v = d.ok("hosts_try", json!({ "device": WATTBOX })).await;
    assert_eq!((v["hosts"].as_array().unwrap().len(), &v["says"]), (3, &json!("All of them answer.")));
}

#[tokio::test(start_paused = true)]
async fn an_outlet_by_the_clock() {
    let d = Desk::on();
    let new = json!({ "device": WATTBOX, "name": "Modem weekly", "do": "restart", "outlets": [3], "time": "4:05", "days": [1] });
    let (q, v) = typed_yes(&d, "timer_set", new).await;
    assert_eq!(says(&q), "Make the timer \"Modem weekly\" on \"Rack WattBox\" at Lake House, Main House: every Sunday at 04:05 it restarts outlet 3, \"Modem\"? Type \"Rack WattBox\" to go on.");
    assert!(q["warnings"].to_string().contains("The house needs outlet 3") && q["warnings"].to_string().contains("somebody switched the outlet by hand"), "{q}");
    let b = last(&d);
    assert_eq!((&v["done"], b["schedules"].as_array().unwrap().len(), &b["schedules"][0]["made up"]), (&json!(true), 3, &json!(1)), "the others go back as they came");
    assert_eq!(b["schedules"][2], json!({ "name": "Modem weekly", "action": "RESET", "targets": [3], "recurring": true, "days": [1], "date": "2026/01/02", "time": "04:05", "enabled": true }));

    // Only what is given changes, and a timer that can meet another one says so.
    let (q, _) = typed_yes(&d, "timer_set", json!({ "device": WATTBOX, "timer": 3, "time": "06:00", "outlets": [6] })).await;
    assert!(q["warnings"].to_string().contains("\\\"Morning\\\" runs at the same time") && says(&q).contains("Until now: every Sunday at 04:05"), "{q}");
    let (q, _) = typed_yes(&d, "timer_set", json!({ "device": WATTBOX, "timer": 1, "on": false })).await;
    assert!(says(&q).starts_with("Switch the timer \"Night\" on \"Rack WattBox\" at Lake House, Main House off?"), "{q}");
    // Once, on a day that is still to come there.
    assert!(d.err("timer_set", json!({ "device": WATTBOX, "timer": 3, "date": "2026-01-01" })).await.message.contains("That day is over"));
    typed_yes(&d, "timer_set", json!({ "device": WATTBOX, "timer": 3, "date": "2026-02-28" })).await;
    let b = last(&d);
    assert_eq!((&b["schedules"][2]["recurring"], &b["schedules"][2]["days"], &b["schedules"][2]["date"]), (&json!(false), &json!([]), &json!("2026/02/28")));
    let (_, v) = typed_yes(&d, "timer_set", json!({ "device": WATTBOX, "timer": 3, "remove": true })).await;
    assert_eq!((&v["done"], last(&d)["schedules"].as_array().unwrap().len()), (&json!(true), 2));
    let (_, v) = typed_yes(&d, "power_back", json!({ "device": WATTBOX, "what": "timers" })).await;
    assert_eq!((&v["done"], last(&d)["schedules"].as_array().unwrap().len()), (&json!(true), 3));

    for (a, status) in [
        (json!({ "name": "X" }), 400), (json!({ "timer": 1 }), 400), (json!({ "timer": 9, "on": true }), 404), (json!({ "timer": 1, "time": "25:00" }), 400), (json!({ "timer": 1, "date": "2026-02-30" }), 400), (json!({ "timer": 1, "outlets": [] }), 400), (json!({ "timer": 1, "outlets": [44] }), 404),
        (json!({ "timer": 1, "days": [1], "date": "2026-03-01" }), 400), (json!({ "timer": 1, "days": [8] }), 400), (json!({ "remove": true }), 400),
    ] {
        let mut a = a;
        a["device"] = json!(WATTBOX);
        assert_eq!(d.err("timer_set", a.clone()).await.status, status, "{a}");
    }
    // OvrC takes it and does nothing: that is said, and it is not sent twice.
    d.stand.change(|w| w.piece_deaf = true);
    let before = d.stand.count(&format!("PUT {TIMERS}"));
    let (_, v) = typed_yes(&d, "timer_set", json!({ "device": WATTBOX, "timer": 2, "on": false })).await;
    assert_eq!((&v["done"], d.stand.count(&format!("PUT {TIMERS}"))), (&json!(false), before + 1));
}

#[tokio::test(start_paused = true)]
async fn battery_voltage_doors_sensors_and_alarms() {
    let d = Desk::on();
    with_battery(&d);
    let (q, _) = typed_yes(&d, "battery_change", json!({ "device": WATTBOX, "outlet": 3, "at": "50" })).await;
    assert!(q["warnings"].to_string().contains("The house needs outlet 3") && says(&q).contains("down to 50%"), "{q}");
    let b = last(&d);
    assert_eq!((&b["outlets"][2], &b["voltageRange"], &b["batteryHealthTest"]), (&json!({ "number": 3, "disconnectOption": "50%" }), &json!("N"), &json!(true)));
    typed_yes(&d, "battery_alarm", json!({ "device": WATTBOX, "muted": true })).await;
    assert_eq!(last(&d), json!({ "deviceId": WATTBOX, "enabled": true, "muted": true }));
    typed_yes(&d, "voltage_range", json!({ "device": WATTBOX, "range": "generator" })).await;
    assert_eq!(last(&d), json!({ "deviceId": WATTBOX, "voltageRange": "G" }));
    // Closing it can stop a driver, and the WattBox starts anew for it.
    let (q, v) = typed_yes(&d, "local_control", json!({ "device": WATTBOX, "what": "telnet", "on": false })).await;
    assert!(q["warnings"].to_string().contains("driver in the Control4 project") && q["warnings"].to_string().contains("up to 3 minutes"), "{q}");
    assert_eq!((&v["done"], last(&d)), (&json!(true), json!({ "deviceId": WATTBOX, "unencryptedApi": false })));
    // Nothing of OvrC shows whether the page is on, so nobody says it is.
    let (_, v) = typed_yes(&d, "local_control", json!({ "device": WATTBOX, "what": "page", "on": false })).await;
    assert_eq!((&v["done"], &v["sent"]), (&Value::Null, &json!(true)));

    typed_yes(&d, "sensor_change", json!({ "device": WATTBOX, "sensor": 2, "name": "Closet", "units": "C" })).await;
    assert_eq!(last(&d), json!({ "deviceId": WATTBOX, "nameSensor1": "Rack top", "nameSensor2": "Closet", "displayUnits": "C" }));
    assert_eq!(d.err("sensor_change", json!({ "device": WATTBOX, "sensor": 1, "name": "a/b" })).await.status, 400);

    let (q, _) = typed_yes(&d, "alarm_change", json!({ "device": WATTBOX, "alarm": 1, "degrees": 45.5 })).await;
    assert!(says(&q).contains("at 45.5 °C, and not at 40.0 °C? What it does: when it begins: switch off outlet 3") && q["warnings"].to_string().contains("The house needs"), "{q}");
    assert_eq!((&last(&d)["alarms"][0]["threshold"], &last(&d)["uuid"]), (&json!(455), &json!("made-up-uuid")));
    let (_, v) = typed_yes(&d, "alarm_change", json!({ "device": WATTBOX, "alarm": 1, "remove": true })).await;
    assert_eq!((&v["done"], &last(&d)["alarms"]), (&json!(true), &json!([])));
}

#[tokio::test(start_paused = true)]
async fn a_button_is_pressed_only_with_what_it_does_before_the_eyes() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "button_press", json!({ "device": WATTBOX, "button": "button1" })).await;
    assert_eq!((&q["type"], &v["done"]), (&json!("Movie"), &Value::Null));
    assert!(says(&q).contains("Restart: outlet 3, \"Modem\"") && q["warnings"].to_string().contains("The house needs outlet 3"), "{q}");
    assert_eq!(last(&d), json!({ "button": "button1", "deviceId": WATTBOX, "version": "1" }));
    let q = detail(&d.err("button_press", json!({ "device": WATTBOX, "button": "button12" })).await);
    assert!(says(&q).contains("cannot read what it does"), "{q}");
    assert_eq!(d.err("button_press", json!({ "device": WATTBOX, "button": "button2" })).await.status, 409);
    d.stand.instead("PUT v1/wattbox/executebutton", Answer::Json(200, json!({ "devicesResponse": [{ "deviceName": "Rack WattBox", "error": "made up" }] })), 1);
    let (_, v) = typed_yes(&d, "button_press", json!({ "device": WATTBOX, "button": "button1" })).await;
    assert_eq!(v["done"], false);

    let (_, v) = typed_yes(&d, "button_name", json!({ "device": WATTBOX, "button": "button1", "name": "Film" })).await;
    assert_eq!((&v["done"], &last(&d)["buttons"][0]["name"], &last(&d)["buttons"][0]["outletsPerAction"][1]["outlets"][0]["number"]), (&json!(true), &json!("Film"), &json!(3)));
    let (q, _) = typed_yes(&d, "button_empty", json!({ "device": WATTBOX, "button": "button1" })).await;
    assert_eq!(q["type"], "Rack WattBox");
    assert_eq!(last(&d)["buttons"][0], json!({ "button": "button1", "name": "", "actionType": "none", "outletsPerAction": [], "image": "none", "enabled": false, "defaultName": "Button 1" }));
    let (_, v) = typed_yes(&d, "power_back", json!({ "device": WATTBOX, "what": "buttons" })).await;
    assert_eq!((&v["done"], &last(&d)["buttons"][0]["name"]), (&json!(true), &json!("Film")));
}

#[tokio::test(start_paused = true)]
async fn several_outlets_one_after_the_other_and_never_the_way_to_the_house() {
    let d = Desk::on();
    let e = d.err("outlets_restart", json!({ "device": WATTBOX, "outlets": [1, 3] })).await;
    assert!(e.code == "person_only" && e.message.contains("Leave it out"), "{e:?}");
    assert!(d.err("outlets_restart", json!({ "device": WATTBOX, "outlets": [1, 6] })).await.message.contains("Outlet 6 cannot be restarted"));
    let (q, v) = typed_yes(&d, "outlets_restart", json!({ "device": WATTBOX, "outlets": [5, 1] })).await;
    assert!(says(&q).contains("outlet 1, \"Receiver\"; outlet 5, \"Amplifier\""), "{q}");
    assert_eq!((&v["done"], &v["outlets"], d.stand.count("POST v1/wattbox/outlet/reset")), (&json!(true), &json!([1, 5]), 2));
    // At the first one without a clear answer it stops.
    d.stand.instead("POST v1/wattbox/outlet/reset", Answer::Nothing, 1);
    let (_, v) = typed_yes(&d, "outlets_restart", json!({ "device": WATTBOX, "outlets": [1, 5] })).await;
    assert!(v["done"] == false && v["says"].as_str().unwrap().contains("It stopped at outlet 1"), "{v}");
    assert_eq!(d.stand.count("POST v1/wattbox/outlet/reset"), 3);
}

/// His row 48: every outlet the network can switch, whatever the box is.
#[tokio::test(start_paused = true)]
async fn every_socket_of_a_house_in_one_list() {
    let d = Desk::on();
    let v = d.ok("sockets", json!({ "location": MAIN })).await;
    let all = v["sockets"].as_array().unwrap();
    let of = |k: &str| all.iter().filter(|s| s["kind"] == k).count();
    assert_eq!((of("outlet"), of("port"), v["silent"].as_array().unwrap().len()), (7, 14, 0), "{v}");
    let ap = all.iter().find(|s| s["at"] == "lan-3" && s["device"] == SWITCH).unwrap();
    assert_eq!((&ap["name"], &ap["device_name"], &ap["plugged"][0]["name"], &ap["on"], &ap["can_restart"]), (&json!("Hall AP"), &json!("Rack Switch"), &json!("Hall Access Point"), &json!(true), &json!(true)));
    let modem = all.iter().find(|s| s["at"] == 3).unwrap();
    assert_eq!((&modem["name"], &modem["network"], &modem["by_name"]), (&json!("Modem"), &json!(true), &json!(true)));
    // A house without any of it says where the other makes are.
    let v = d.ok("sockets", json!({ "location": HOME })).await;
    assert!(v["sockets"].as_array().unwrap().is_empty() && v["says"].as_str().unwrap().contains("Tools > Power outlets"), "{v}");
}
