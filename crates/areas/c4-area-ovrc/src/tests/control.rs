//! Routines, programs, cloud backups and rooms. `native/OVRC-FULL.md`, slice 8.
use super::*;
use crate::takeover::command_line;
use crate::KEY;
use c4_ctx::{OpSet, Program, Run};

pub fn program(d: &Desk) -> Program {
    Program::new(d.ctx.clone(), vec![OpSet { key: KEY, ops: OPS, dispatch: |op, args, ctx| Box::pin(async move { dispatch(&op, args, &ctx).await }) }])
}
pub async fn typed_yes(d: &Desk, op: &str, args: Value) -> (Value, Value) {
    let q = detail(&d.err(op, args).await);
    let v = d.ok("answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] })).await;
    (q, v)
}
pub fn last(d: &Desk) -> Asked {
    d.stand.changes().last().unwrap().clone()
}
pub fn files(dir: &std::path::Path) -> String {
    std::fs::read_dir(dir).unwrap().flatten().map(|f| if f.path().is_dir() { files(&f.path()) } else { String::from_utf8_lossy(&std::fs::read(f.path()).unwrap()).into_owned() }).collect()
}

/// What erases, what a program could break the house with: an AI is refused before anything goes out.
#[tokio::test]
async fn an_ai_deletes_nothing_and_runs_no_command() {
    let d = Desk::on();
    let p = program(&d);
    d.stand.forget();
    for (op, a) in [
        ("routine_delete", json!({ "device": EA1, "routine": "4" })),
        ("director_stop", json!({ "device": EA1, "program": "Director" })),
        ("controller_logs", json!({ "device": EA1 })),
        ("controller_command", json!({ "device": EA1, "command": "df" })),
        ("cloud_backup_restore", json!({ "location": MAIN, "backup": "backup-1" })),
        ("room_delete", json!({ "location": MAIN, "room": "room-1" })),
    ] {
        assert_eq!(p.run(KEY, op, a, Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty());
    // The way around: the op that an AI may ask with does not stop Director either.
    let e = d.err("program_set", json!({ "device": EA1, "program": "Director", "on": false })).await;
    assert_eq!(e.code, "person_only");
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn routines_are_seen_with_their_settings_and_without_a_password() {
    let d = Desk::on();
    let v = d.ok("routines", json!({ "device": EA1 })).await;
    assert_eq!((&v["says"], &v["routines"][0]["name"], &v["routines"][1]["complete"], &v["gallery"][0]["file"], &v["history"][0]["says"]), (&json!("2 routines."), &json!("Good Night"), &json!(false), &json!("vacation.c4z"), &json!("Good Night ran")));
    let v = d.ok("routine", json!({ "device": EA1, "routine": "4" })).await;
    assert_eq!((&v["settings"][1]["label"], &v["settings"][1]["choices"][2]["label"], &v["settings"][2]["to"]), (&json!("Lights"), &json!("Porch"), &json!(100)));
    assert_eq!((&v["settings"][4]["secret"], &v["settings"][4]["value"]), (&json!(true), &Value::Null));
    assert!(!v.to_string().contains(ROUTINE_PASSWORD));
    // The two answers that say what to do.
    d.stand.change(|w| w.control.routines = None);
    let v = d.ok("routines", json!({ "device": EA1, "again": true })).await;
    assert!(v["known"] == false && v["says"].as_str().unwrap().contains("Add it in Agents"), "{v}");
    d.stand.instead(&format!("GET v1/control4/routines/{EA1}"), Answer::Json(405, message(405, "")), 1);
    assert!(d.ok("routines", json!({ "device": EA1, "again": true })).await["says"].as_str().unwrap().contains("too old"));
}

#[tokio::test(start_paused = true)]
async fn a_routine_is_added_changed_and_run_after_a_yes() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "routine_add", json!({ "device": EA1, "file": "vacation.c4z" })).await;
    assert!(q["says"].as_str().unwrap().contains("\"Vacation\"") && v["done"] == true && v["routine"] == "9", "{q}{v}");
    // Only what changes goes out.
    let (_, v) = typed_yes(&d, "routine_change", json!({ "device": EA1, "routine": 4, "name": "Good Night", "on": false })).await;
    assert_eq!((&v["done"], last(&d).body, last(&d).method.as_str()), (&json!(true), json!({ "enabled": false }), "PATCH"));
    // One that misses something is not switched on.
    assert_eq!(d.err("routine_change", json!({ "device": EA1, "routine": "5", "on": true })).await.code, "conflict");
    // The value goes in the shape it had, and the setting that belongs to it goes along.
    let (q, v) = typed_yes(&d, "routine_set", json!({ "device": EA1, "routine": "4", "object": 12, "value": ["103"] })).await;
    assert!(q["says"].as_str().unwrap().contains("set \"Lights\" to \"Porch\" instead of \"Hall, Kitchen\""), "{q}");
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "id": 12, "command": "SET_12", "value": "103", "extraParameters": [{ "name": "level", "value": 60 }] })));
    for (o, bad) in [(12, json!("999")), (13, json!(101)), (11, json!("2560")), (14, json!("x")), (99, json!(1))] {
        assert!(["bad_request", "not_found"].contains(&d.err("routine_set", json!({ "device": EA1, "routine": "4", "object": o, "value": bad })).await.code.as_str()), "{o}");
    }
    // The only way to run one is its own button.
    let (q, _) = typed_yes(&d, "routine_set", json!({ "device": EA1, "routine": "4", "object": 14 })).await;
    assert!(q["says"].as_str().unwrap().starts_with("Press \"Run it now\""));
    let (q, v) = typed_yes(&d, "routine_set", json!({ "device": EA1, "routine": "4", "object": 15, "value": "NEW-MADE-UP" })).await;
    assert!(!format!("{q}{v}").contains("MADE-UP"), "{q}{v}");
}

#[tokio::test(start_paused = true)]
async fn a_routine_goes_by_its_number_and_its_settings_are_kept() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "routine_delete", json!({ "device": EA1, "routine": "4" })).await;
    assert_eq!((&q["type"], &v["done"]), (&json!("Good Night"), &json!(true)));
    assert_eq!((last(&d).path, last(&d).body), (format!("/v1/control4/routines/{EA1}/4"), Value::Null));
    let kept = files(d.dir.path());
    assert!(kept.contains("Kitchen") && !kept.contains(ROUTINE_PASSWORD));
}

#[tokio::test(start_paused = true)]
async fn the_programs_of_a_controller() {
    let d = Desk::on();
    let v = d.ok("programs", json!({ "device": EA1 })).await;
    assert_eq!((v["programs"].as_array().unwrap().len(), &v["says"], &v["programs"][0]["director"], &v["programs"][1]["has_log"]), (3, &json!("3 programs, 1 of them off."), &json!(true), &json!(false)));
    assert_eq!(d.ok("program_log", json!({ "device": EA1, "program": "Director" })).await["log"], "line one\nline two");
    assert_eq!(d.err("program_log", json!({ "device": EA1, "program": "alerts" })).await.code, "conflict");
    let (_, v) = typed_yes(&d, "program_set", json!({ "device": EA1, "program": "broker", "on": true })).await;
    assert_eq!((&v["says"], last(&d).body["status"].clone()), (&json!("It runs."), json!("enabled")));
    let (q, v) = typed_yes(&d, "director_stop", json!({ "device": EA1, "program": "Director" })).await;
    assert!(q["type"] == "Director" && q["warnings"][0].as_str().unwrap().contains("whole house stands still") && v["done"] == true, "{q}");
    let (_, v) = typed_yes(&d, "program_log_level", json!({ "device": EA1, "program": "alerts", "level": "alert" })).await;
    assert_eq!((&v["done"], &v["old"]), (&json!(true), &json!("error")));
    // "alert" is a word of that one program only.
    assert_eq!(d.err("program_log_level", json!({ "device": EA1, "program": "Director", "level": "alert" })).await.code, "bad_request");
}

#[tokio::test(start_paused = true)]
async fn hdmi_control_and_the_three_that_make_it_work() {
    let d = Desk::on();
    assert_eq!(d.err("cec_set", json!({ "device": EA1, "on": true })).await.code, "unsupported");
    d.stand.change(|w| w.director["cecDriverState"] = json!({ "supported": true, "enabled": false }));
    let (_, v) = typed_yes(&d, "cec_set", json!({ "device": EA1, "on": true })).await;
    assert_eq!((&v["says"], last(&d).body), (&json!("HDMI control is on."), json!({ "enable": true })));
    let v = d.ok("control", json!({ "device": EA1 })).await;
    assert_eq!((&v["cec"]["on"], &v["zigbee"], &v["director"]["version"], &v["director"]["state"]), (&json!(true), &json!(2), &json!("3.4.3.700000"), &json!("Running")));
    // They look like reads. Nothing but a yes sends them.
    for (op, path) in [("controller_check_in", "checkin"), ("controller_sync", "refresh"), ("controller_logs", "snapshot")] {
        let before = d.changes().len();
        let (_, v) = typed_yes(&d, op, json!({ "device": EA1 })).await;
        assert!(v["sent"] == true && d.changes().len() == before + 1 && last(&d).path.contains(path), "{op} {v}");
    }
}

/// `dman` can clear a project, `dpkg` can put software on, and both are commands of OvrC's page.
#[test]
fn a_command_only_looks_and_is_one_command() {
    for (c, a, line) in [("df", "", "df -h"), ("dpkg", "", "dpkg -l"), ("ping", "example.com", "ping -c 4 example.com"), ("ls", "/mnt", "ls -l /mnt"), ("tail", "/var/log/messages", "tail -f /var/log/messages"), ("traceroute", "192.168.1.1", "traceroute 192.168.1.1")] {
        assert_eq!(command_line(c, a).unwrap(), line);
    }
    for (c, a) in [
        ("dman", "project clear"), ("rm", "/x"), ("sh", ""), ("dpkg", "-i /tmp/x.deb"), ("df", "; reboot"), ("", ""), ("cat", "/etc/shadow"), ("cat", "/var/log/../../etc/shadow"), ("cat", "/var/log/"), ("tail", "/mnt/x"),
        ("ping", "1.1.1.1; reboot"), ("ping", "1.1.1.1 && reboot"), ("ping", "`reboot`"), ("ping", "$(reboot)"), ("ping", "a|b"), ("ping", "a>b"), ("ping", "-f"), ("ping", ""), ("ls", "/a\nreboot"), ("ls", "/a b"), ("ls", "x"), ("pgrep", "a;b"),
    ] {
        assert!(command_line(c, a).is_err(), "{c} {a}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_command_that_goes_on_is_always_stopped() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "controller_command", json!({ "device": EA1, "command": "df" })).await;
    assert!(q["says"].as_str().unwrap().contains("Run \"df -h\"") && v["output"] == "said df -h", "{q}{v}");
    let (_, v) = typed_yes(&d, "controller_command", json!({ "device": EA1, "command": "traceroute", "about": "example.com" })).await;
    assert_eq!(v["output"], "1  192.168.1.1  1 ms\n2  203.0.113.1  9 ms");
    // It ended by itself, so it is not stopped once more.
    assert!(d.stand.going().0 == 0 && d.stand.count("DELETE v1/control4/terminalcommand/subscription/cancel") == 0);
    typed_yes(&d, "controller_command", json!({ "device": EA1, "command": "tail", "about": "/var/log/messages" })).await;
    assert_eq!((d.stand.going().0, d.stand.count("DELETE v1/control4/terminalcommand/subscription/cancel")), (0, 1));
    // Also when nobody can be asked any more.
    d.stand.instead("GET v1/control4/terminalcommand/subscription/poll", Answer::Nothing, 9);
    typed_yes(&d, "controller_command", json!({ "device": EA1, "command": "tail", "about": "/var/log/messages" })).await;
    assert_eq!(d.stand.going().0, 0);
}

#[tokio::test(start_paused = true)]
async fn cloud_backups_old_and_new() {
    let d = Desk::on();
    let v = d.ok("cloud_backups", json!({ "location": MAIN })).await;
    assert_eq!((&v["can_now"], &v["clock"]["days"], &v["last"]["good"], v["with"].as_array().unwrap().len()), (&json!(false), &json!(["monday", "friday"]), &json!(true), 4));
    assert_eq!(d.err("cloud_backup_now", json!({ "location": MAIN })).await.code, "conflict");
    let (_, v) = typed_yes(&d, "cloud_backup_clock", json!({ "location": MAIN, "on": true, "hour": 4 })).await;
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "deviceId": EA1, "enabled": true, "schedule": { "days": "mon,fri", "hour": 4, "minute": 0, "second": 0 }, "includeOptions": { "personalInfo": false, "media": true, "announcements": false, "wallpaper": false } })));
    let d = Desk::on();
    d.stand.os_four();
    let v = d.ok("cloud_backups", json!({ "location": MAIN })).await;
    assert_eq!((&v["backups"][0]["backup"], &v["says"], &v["clock"]["says"]), (&json!("backup-1"), &json!("1 cloud backup."), &json!("Sunday at 2:00 AM, with personal details")));
    let (_, v) = typed_yes(&d, "cloud_backup_now", json!({ "location": MAIN, "with": ["media"] })).await;
    assert!(v["done"] != true && last(&d).body["hasDrivers"] == true && last(&d).body["hasMediainfo"] == true && last(&d).body["hasPersonalInfo"] == false, "{v}");
    let (_, v) = typed_yes(&d, "cloud_backup_clock", json!({ "location": MAIN, "days": ["monday", "sunday"] })).await;
    assert_eq!((&v["done"], &last(&d).body["backupSettings"]["backupTime"], &last(&d).body["backupSettings"]["backupOptions"]["hasPersonalInfo"]), (&json!(true), &json!("2:00:00"), &json!(true)));
}

/// An old project comes over the running one. So today's has to lie here first, and that is looked at, not believed.
#[tokio::test(start_paused = true)]
async fn a_backup_comes_back_only_with_todays_project_saved() {
    let d = Desk::on();
    d.stand.os_four();
    let a = json!({ "location": MAIN, "backup": "backup-1" });
    assert_eq!(d.err("cloud_backup_restore", a.clone()).await.code, "not_connected");
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    assert_eq!(d.err("cloud_backup_restore", a.clone()).await.code, "needs_backup");
    backup(&d.ctx, 90);
    assert_eq!(d.err("cloud_backup_restore", a.clone()).await.code, "needs_backup");
    backup(&d.ctx, 5);
    let q = detail(&d.err("cloud_backup_restore", a.clone()).await);
    assert!(q["type"] == "Main House" && q["says"].as_str().unwrap().contains("2026-12-20 02:00"), "{q}");
    assert!(d.run("answer", json!({ "ask": q["ask"], "yes": true })).await.is_err() && d.changes().is_empty());
    // The backup got too old while the question stood there.
    let q = detail(&d.err("cloud_backup_restore", a.clone()).await);
    backup(&d.ctx, 90);
    assert_eq!(d.err("answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] })).await.code, "needs_backup");
    assert!(d.changes().is_empty());
    backup(&d.ctx, 5);
    typed_yes(&d, "cloud_backup_restore", a).await;
    assert_eq!(last(&d).body, json!({ "locationId": MAIN, "backupId": "backup-1" }));
}

#[tokio::test(start_paused = true)]
async fn the_rooms_beside_the_project() {
    let d = Desk::on();
    d.stand.change(|w| w.rooms = json!([{ "id": "room-1", "name": "Rack", "isDefault": true }, { "id": "room-2", "name": "Hall", "order": 1, "isDefault": false, "hideFromNavigator": true }]));
    let v = d.ok("room_setup", json!({ "location": MAIN })).await;
    assert!(v["project"].is_null() && v["says"].as_str().unwrap().contains("Connect to the controller"), "{v}");
    assert_eq!(d.err("rooms_take", json!({ "location": MAIN })).await.code, "not_connected");
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    project_rooms(&d.ctx, &["hall", "Kitchen", "Porch"]);
    let v = d.ok("room_setup", json!({ "location": MAIN, "again": true })).await;
    assert_eq!((&v["missing"], &v["rooms"][1]["in_project"], &v["rooms"][0]["can_change"]), (&json!(["Kitchen", "Porch"]), &json!(true), &json!(false)));
    let (q, v) = typed_yes(&d, "rooms_take", json!({ "location": MAIN })).await;
    assert!(q["says"].as_str().unwrap().contains("\"Kitchen\", \"Porch\"") && v["done"] == true, "{q}{v}");
    assert_eq!((d.changes().len(), last(&d).body), (2, json!({ "locationId": MAIN, "room": { "name": "Porch", "order": 4, "isDefault": false } })));
    assert_eq!(d.ok("rooms_take", json!({ "location": MAIN })).await["sent"], false);
    // The whole room goes back, with the one name changed.
    let (_, v) = typed_yes(&d, "room_rename", json!({ "location": MAIN, "room": "room-2", "name": "Entry" })).await;
    assert_eq!((&v["done"], &last(&d).body["room"]), (&json!(true), &json!({ "id": "room-2", "name": "Entry", "order": 1, "isDefault": false, "hideFromNavigator": true })));
    assert_eq!(d.err("room_rename", json!({ "location": MAIN, "room": "room-1", "name": "X" })).await.code, "conflict");
    d.stand.device(SWITCH, |v| v["roomId"] = json!("room-2"));
    let (q, v) = typed_yes(&d, "room_delete", json!({ "location": MAIN, "room": "room-2" })).await;
    assert!(q["type"] == "Entry" && q["says"].as_str().unwrap().contains("Rack Switch") && v["done"] == true, "{q}{v}");
    // One that the project does not have. The same name twice is not sent.
    let (_, v) = typed_yes(&d, "room_add", json!({ "location": MAIN, "name": "Cellar" })).await;
    assert_eq!((&v["done"], &last(&d).body["room"]["name"]), (&json!(true), &json!("Cellar")));
    let n = d.changes().len();
    assert_eq!((&d.ok("room_add", json!({ "location": MAIN, "name": "Cellar" })).await["sent"], d.changes().len()), (&json!(false), n));
}

#[tokio::test(start_paused = true)]
async fn nothing_goes_out_to_what_does_not_answer() {
    let d = Desk::on();
    d.stand.device(EA1, |v| v["connectionState"] = json!("STATE4"));
    for (op, a) in [("controller_check_in", json!({})), ("program_set", json!({ "program": "broker", "on": true })), ("routine_change", json!({ "routine": "4", "on": false }))] {
        let mut b = json!({ "device": EA1 });
        a.as_object().unwrap().iter().for_each(|(k, v)| b[k] = v.clone());
        assert_eq!(d.err(op, b).await.code, "conflict", "{op}");
    }
    assert_eq!(d.err("programs", json!({ "device": SWITCH })).await.code, "bad_request");
    assert!(d.changes().is_empty());
}
