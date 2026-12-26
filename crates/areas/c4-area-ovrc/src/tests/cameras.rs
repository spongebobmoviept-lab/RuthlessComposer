//! Cameras and recorders. `native/OVRC-FULL.md`, slice 9.
use super::control::{files, last, program, typed_yes};
use super::*;
use crate::KEY;
use c4_ctx::Run;

fn on() -> Desk {
    let d = Desk::on();
    d.stand.cameras();
    d
}
async fn page(d: &Desk, id: &str, p: &str) -> Value {
    d.ok("camera_page", json!({ "device": id, "page": p, "again": true })).await
}
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v["fields"].as_array().unwrap().iter().find(|f| f["key"] == k).unwrap_or(&Value::Null)
}
async fn set(d: &Desk, id: &str, p: &str, set: Value) -> (Value, Value) {
    typed_yes(d, "camera_set", json!({ "device": id, "page": p, "set": set })).await
}

#[tokio::test]
async fn an_ai_sees_no_picture_and_no_password_and_erases_nothing() {
    let d = on();
    let p = program(&d);
    d.stand.forget();
    for (op, a) in [
        ("camera_picture", json!({ "device": CAMERA })),
        ("recorder_sign_in", json!({ "device": RECORDER })),
        ("recorder_erase", json!({ "device": RECORDER, "disk": "d1" })),
        ("recorder_raid", json!({ "device": RECORDER, "on": false })),
        ("recorder_raid_new", json!({ "device": RECORDER, "name": "x", "kind": "1", "disks": [1, 2] })),
        ("recorder_raid_delete", json!({ "device": RECORDER, "raid": "7" })),
        ("recorder_users", json!({ "device": RECORDER })),
        ("camera_delete", json!({ "device": CAMERA, "what": "spot", "number": 1 })),
        ("camera_messages", json!({ "device": RECORDER, "set": { "1.lineCrossing": true } })),
        ("cameras_hand_over", json!({ "location": MAIN })),
        ("cameras_ask_access", json!({ "location": MAIN, "how_long": "24h" })),
    ] {
        assert_eq!(p.run(KEY, op, a, Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty());
    // And not by the ops it may ask with.
    for (op, a) in [("camera_do", json!({ "device": CAMERA, "what": "spot", "number": 1 })), ("camera_set", json!({ "device": RECORDER, "page": "messages", "set": { "1.lineCrossing": true } }))] {
        assert_eq!(d.err(op, a).await.code, "person_only", "{op}");
    }
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_cameras_of_a_house_and_their_pages() {
    let d = on();
    let v = d.ok("cameras", json!({ "location": MAIN })).await;
    let is: Vec<&str> = v["devices"].as_array().unwrap().iter().map(|x| x["is"].as_str().unwrap()).collect();
    assert_eq!((is, &v["given"], &v["says"]), (vec!["camera", "recorder", "bridge"], &json!(false), &json!("3 cameras and recorders.")));
    let keys = |v: &Value| v["pages"].as_array().unwrap().iter().map(|p| p["page"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(keys(&d.ok("camera", json!({ "device": RECORDER })).await), ["recording", "clock", "messages"]);
    assert_eq!(keys(&d.ok("camera", json!({ "device": BRIDGE })).await), ["bridge_sees"]);
    assert_eq!(keys(&d.ok("camera", json!({ "device": CAMERA })).await).len(), 23);
    assert_eq!(d.err("camera", json!({ "device": SWITCH })).await.code, "bad_request");
    // What the camera does not say, or says it cannot, is not there.
    let v = page(&d, CAMERA, "picture").await;
    assert!(field(&v, "mirror").is_null() && field(&v, "hue").is_null());
    assert_eq!((&field(&v, "shutterValue")["words"], &field(&v, "dayNightMode")["choices"][2]["value"], &field(&v, "brightness")["to"]), (&json!("1/100"), &json!("night"), &json!(100)));
    let v = page(&d, CAMERA, "flash").await;
    assert_eq!((&v["known"], v["says"].as_str().unwrap().contains("cannot do this")), (&json!(false), true));
}

/// One field alone, as OvrC's page sends it, and the old value can be put back.
#[tokio::test(start_paused = true)]
async fn a_picture_is_set_and_put_back() {
    let d = on();
    let (q, v) = set(&d, CAMERA, "picture", json!({ "brightness": 60, "shutterValue": 3, "rotation": "180" })).await;
    let says = q["says"].as_str().unwrap();
    assert!(says.contains("Brightness to 60, now 50") && says.contains("Shutter time to 1/250, now 1/100") && q["warnings"].to_string().contains("no longer fit"), "{q}");
    assert_eq!((&v["done"], d.changes().len()), (&json!(true), 3));
    assert!(d.stand.changes().iter().all(|a| a.body.as_object().unwrap().len() == 2 && a.body["deviceId"] == CAMERA));
    assert_eq!(d.ok("camera", json!({ "device": CAMERA })).await["pages"][0]["back"], true);
    let (_, v) = typed_yes(&d, "camera_back", json!({ "device": CAMERA, "page": "picture" })).await;
    assert_eq!(v["done"], true);
    let v = page(&d, CAMERA, "picture").await;
    assert_eq!((&field(&v, "brightness")["value"], &field(&v, "rotation")["value"]), (&json!(50), &json!("0")));
    // To the factory, and back again.
    d.stand.page(CAMERA, "v1/luma/imagesettings", |p| p["contrast"] = json!(33));
    typed_yes(&d, "camera_picture_reset", json!({ "device": CAMERA })).await;
    d.stand.page(CAMERA, "v1/luma/imagesettings", |p| p["contrast"] = json!(50));
    typed_yes(&d, "camera_back", json!({ "device": CAMERA, "page": "picture" })).await;
    assert_eq!(field(&page(&d, CAMERA, "picture").await, "contrast")["value"], 33);
    for bad in [json!({ "brightness": 101 }), json!({ "mirror": true }), json!({ "shutterValue": 4 }), json!({ "frequency": "70HZ" }), json!({ "nonsense": 1 }), json!({ "dayNightMode": "x" })] {
        assert_eq!(d.err("camera_set", json!({ "device": CAMERA, "page": "picture", "set": bad })).await.code, "bad_request");
    }
}

#[tokio::test(start_paused = true)]
async fn what_goes_out_whole_goes_out_whole() {
    let d = on();
    let (_, v) = set(&d, CAMERA, "words", json!({ "name.value": "Front Gate" })).await;
    let b = last(&d).body;
    assert_eq!((&v["done"], &b["channelId"], &b["deviceName"]), (&json!(true), &json!("1"), &json!({ "enabled": true, "value": "Front Gate", "x": 0, "y": 0, "position": "Top Left" })));
    assert_eq!(b["timeFormat"]["value"], "month-day-year");
    assert_eq!(d.err("camera_set", json!({ "device": CAMERA, "page": "words", "set": { "name.corner": "Top Right" } })).await.code, "bad_request");
    set(&d, CAMERA, "words", json!({ "name.corner": "Bottom Right" })).await;
    assert_eq!((last(&d).body["deviceName"]["x"].clone(), last(&d).body["deviceName"]["y"].clone()), (json!(9000), json!(9500)));

    let (_, v) = set(&d, CAMERA, "covered", json!({ "2": { "X": 5, "Y": 5, "width": 50, "height": 50 } })).await;
    let b = last(&d).body;
    assert_eq!((&v["done"], &b["videoMask1"]["rectangle"]["width"], &b["videoMask2"]["rectangle"]["X"], &b["videoMask4"]["switch"]), (&json!(true), &json!(100), &json!(5), &json!(true)));

    let (_, v) = set(&d, CAMERA, "video", json!({ "1.frameRate": 20, "1.videoCompression": "h265" })).await;
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "deviceId": CAMERA, "channelId": 1, "streams": [{ "streamId": 1, "videoCompression": "h265" }] })));

    let (_, v) = set(&d, CAMERA, "stream", json!({ "maxBitRate": 1024 })).await;
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "deviceId": CAMERA, "resolution": "640x480", "frameRate": "15", "encodeType": "H.264", "bitRateType": "CBR", "maxBitRate": 1024 })));

    let (_, v) = set(&d, RECORDER, "recording", json!({ "overwriteHardDrive": false })).await;
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "deviceId": RECORDER, "enableRecording": true, "overwriteHardDrive": false })));
    // A clock from the internet takes no time along, and the zone is one of those the camera knows.
    let (_, v) = set(&d, CAMERA, "clock", json!({ "name": "UTC-5" })).await;
    assert!(v["done"] == true && last(&d).body.get("currentTime").is_none() && last(&d).body["ntpServer"] == "time.example.invalid", "{v}");
    assert_eq!(d.err("camera_set", json!({ "device": CAMERA, "page": "clock", "set": { "name": "Mars" } })).await.code, "bad_request");
}

#[tokio::test(start_paused = true)]
async fn where_a_camera_watches() {
    let d = on();
    // A field inside of another goes out with the whole of it.
    let (_, v) = set(&d, CAMERA, "area", json!({ "vehicleDetection.switch": true })).await;
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "deviceId": CAMERA, "vehicleDetection": { "sensitivity": 50, "switch": true } })));
    let corners = json!([{ "x": 0, "y": 0 }, { "x": 9000, "y": 0 }, { "x": 9000, "y": 9000 }, { "x": 0, "y": 9000 }]);
    let (_, v) = set(&d, CAMERA, "area", json!({ "intrusionArea2": corners })).await;
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "deviceId": CAMERA, "intrusionArea2": corners })));
    let crossed = json!([{ "x": 0, "y": 0 }, { "x": 9000, "y": 9000 }, { "x": 9000, "y": 0 }, { "x": 0, "y": 9000 }]);
    for bad in [crossed, json!([{ "x": 0, "y": 0 }, { "x": 1, "y": 1 }]), json!([{ "x": 0, "y": 0 }, { "x": 10001, "y": 0 }, { "x": 1, "y": 1 }, { "x": 0, "y": 1 }])] {
        assert_eq!(d.err("camera_set", json!({ "device": CAMERA, "page": "area", "set": { "intrusionArea1": bad } })).await.code, "bad_request");
    }
    // Lines and areas are never on together.
    let on_ = json!({ "device": CAMERA, "page": "line", "set": { "lineCrossingDetectionEnabled": true } });
    assert!(d.err("camera_set", on_.clone()).await.message.contains("Switch the areas off first"));
    set(&d, CAMERA, "area", json!({ "intrusionDetectionEnabled": false })).await;
    assert_eq!(typed_yes(&d, "camera_set", on_).await.1["done"], true);

    let mut grid = vec![vec![0; 16]; 9];
    grid[4][8] = 6;
    let (q, v) = set(&d, CAMERA, "motion", json!({ "sensitivities": grid })).await;
    assert!(v["done"] == true && q["says"].as_str().unwrap().contains("1 of 144 fields"), "{q}");
    let times = json!([{ "day": "monday", "start": "08:00", "end": "17:15" }]);
    let (_, v) = set(&d, CAMERA, "motion_times", json!({ "items": times })).await;
    assert_eq!((&v["done"], last(&d).body, last(&d).method.as_str()), (&json!(true), json!({ "deviceId": CAMERA, "items": times }), "POST"));
    for bad in [json!([]), json!([{ "day": "monday", "start": "08:10", "end": "09:00" }]), json!([{ "day": "Monday", "start": "08:00", "end": "09:00" }]), json!([{ "day": "monday", "start": "09:00", "end": "08:00" }])] {
        assert_eq!(d.err("camera_set", json!({ "device": CAMERA, "page": "motion_times", "set": { "items": bad } })).await.code, "bad_request");
    }
}

#[tokio::test(start_paused = true)]
async fn a_camera_moves_and_always_stops() {
    let d = on();
    let (q, v) = typed_yes(&d, "camera_move", json!({ "device": CAMERA, "to": "Left", "ms": 1000 })).await;
    assert!(q["says"].as_str().unwrap().contains("to the left, for 1 seconds") && v["stopped"] == true, "{q}{v}");
    let all = d.stand.changes();
    assert_eq!((&all[0].body["speed"], &all[1].body["action"], d.stand.going().1), (&json!(4), &json!("Stop"), 0));
    // OvrC does not say yes to the first stop, so it goes out once more.
    let ask = d.asks("camera_move", json!({ "device": CAMERA, "to": "Up", "ms": 5000 })).await;
    d.stand.forget();
    let (stand, went) = (d.stand.clone(), async { d.ok("answer", json!({ "ask": ask, "yes": true })).await });
    let lost = async {
        while stand.going().1 == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        stand.instead("PUT v1/luma/pantilt", Answer::Nothing, 1);
    };
    let (v, ()) = tokio::join!(went, lost);
    assert_eq!((&v["stopped"], d.changes().len(), d.stand.going().1), (&json!(true), 3, 0));
    // A camera that does not turn takes zoom by the other call.
    d.stand.page(CAMERA, "v1/luma/imagesettings", |p| p["panTiltSupported"] = json!(false));
    d.ok("camera_page", json!({ "device": CAMERA, "page": "picture", "again": true })).await;
    typed_yes(&d, "camera_move", json!({ "device": CAMERA, "to": "ZoomIn" })).await;
    assert_eq!((last(&d).path.as_str(), last(&d).body), ("/v1/luma/zoomfocus", json!({ "deviceId": CAMERA, "action": "Stop" })));
}

#[tokio::test(start_paused = true)]
async fn places_paths_and_tours() {
    let d = on();
    let v = d.ok("camera_ptz", json!({ "device": CAMERA })).await;
    assert_eq!((&v["turns"], &v["spots"][1]["name"], &v["paths"][0]["stops"][0]["seconds"], &v["tasks_on"], &v["follow_home"]), (&json!(true), &json!("Drive"), &json!(15), &json!(true), &json!(false)));
    let act = |a: Value| { let mut b = json!({ "device": CAMERA }); a.as_object().unwrap().iter().for_each(|(k, v)| b[k] = v.clone()); b };
    let (q, _) = typed_yes(&d, "camera_do", act(json!({ "what": "spot_go", "number": 2 }))).await;
    assert!(q["says"].as_str().unwrap().contains("\"Drive\""));
    assert_eq!((last(&d).path.as_str(), last(&d).body), ("/v1/luma/presets/run", json!({ "deviceId": CAMERA, "presetId": 2 })));
    let (q, _) = typed_yes(&d, "camera_do", act(json!({ "what": "spot_save", "number": 1, "name": "New" }))).await;
    assert!(q["warnings"].to_string().contains("\\\"Gate\\\" now. That place is lost"), "{q}");
    typed_yes(&d, "camera_do", act(json!({ "what": "path_set", "number": 2, "name": "Night", "stops": [{ "spot": 1, "seconds": 15 }, { "spot": 2, "seconds": 60 }] }))).await;
    assert_eq!((last(&d).method.as_str(), last(&d).path.as_str(), &last(&d).body["presets"][1]), ("POST", "/v2/luma/trace", &json!({ "presetId": 2, "presetHoldTime": 60, "presetSpeed": 1 })));
    typed_yes(&d, "camera_do", act(json!({ "what": "path_set", "number": 1, "name": "Round", "stops": [{ "spot": 2, "seconds": 15 }] }))).await;
    assert_eq!(last(&d).method, "PUT");
    typed_yes(&d, "camera_do", act(json!({ "what": "tasks_set", "tasks": [{ "from": "20:00", "to": "21:00", "do": "Patrol", "number": 1 }] }))).await;
    assert_eq!(last(&d).body["tasks"], json!([{ "startTime": "20:00", "endTime": "21:00", "ptzFunction": "Patrol", "ptzFunctionId": 1 }]));
    // Three calls in the order of the page.
    d.stand.forget();
    typed_yes(&d, "camera_do", act(json!({ "what": "follow_home", "on": true }))).await;
    assert_eq!(d.changes(), ["PUT v1/luma/trackguardinfo", "PUT v1/luma/ptzlock", "POST v1/luma/presets"]);
    assert_eq!(last(&d).body, json!({ "deviceId": CAMERA, "presetId": 89, "presetName": "SmartTrack" }));
    for bad in [json!({ "what": "spot_go", "number": 9 }), json!({ "what": "path_go", "number": 9 }), json!({ "what": "path_set", "number": 9, "name": "x", "stops": [{ "spot": 1, "seconds": 15 }] }), json!({ "what": "path_set", "number": 1, "name": "x", "stops": [{ "spot": 1, "seconds": 16 }] }), json!({ "what": "x" })] {
        assert!(["bad_request", "not_found"].contains(&d.err("camera_do", act(bad.clone())).await.code.as_str()), "{bad}");
    }
    let (q, _) = typed_yes(&d, "camera_delete", act(json!({ "what": "path", "number": 1 }))).await;
    assert!(q["type"] == "Gate Camera" && last(&d).method == "DELETE" && files(d.dir.path()).contains("presetHoldTime"), "{q}");
}

#[tokio::test(start_paused = true)]
async fn a_recorder_and_what_erases() {
    let d = on();
    let v = d.ok("recorder", json!({ "device": RECORDER })).await;
    assert_eq!((v["channels"].as_array().unwrap().len(), &v["disks"][0]["free"], &v["raid"]["sets"][0]["name"], &v["connected"], &v["ports"][1]["name"]), (3, &json!(100.0), &json!("Main"), &json!(true), &json!("Video (RTSP)")));
    let (_, v) = typed_yes(&d, "camera_name", json!({ "device": RECORDER, "channel": 2, "name": "Pool Side" })).await;
    // Of all that answer, not of the one that does not.
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "deviceId": RECORDER, "channels": [{ "number": 1, "cameraName": "Gate" }, { "number": 2, "cameraName": "Pool Side" }] })));
    assert_eq!(d.err("camera_name", json!({ "device": RECORDER, "channel": 3, "name": "X" })).await.code, "conflict");

    let q = detail(&d.err("recorder_erase", json!({ "device": RECORDER, "disk": "d1" })).await);
    assert!(q["type"] == "Rack Recorder" && q["says"].as_str().unwrap().contains("recordings from 2026-11-20 00:00 to 2026-12-25 10:00"), "{q}");
    let n = d.changes().len();
    assert!(d.run("answer", json!({ "ask": q["ask"], "yes": true, "typed": "wrong" })).await.is_err() && d.changes().len() == n);
    typed_yes(&d, "recorder_erase", json!({ "device": RECORDER, "disk": "d1" })).await;
    assert_eq!(last(&d).body, json!({ "deviceId": RECORDER, "diskId": "d1" }));
    let (q, _) = typed_yes(&d, "recorder_erase", json!({ "device": CAMERA })).await;
    assert!(q["says"].as_str().unwrap().contains("Erase the card") && last(&d).path == "/v1/luma/formatsdcard", "{q}");
    let (q, _) = typed_yes(&d, "recorder_raid_new", json!({ "device": RECORDER, "name": "Big", "kind": "5", "disks": [3, 1, 2] })).await;
    assert!(q["warnings"].to_string().contains("Everything on these disks is lost"));
    assert_eq!((&last(&d).body["raidType"], &last(&d).body["diskList"][0]), (&json!("RAID_TYPE_5"), &json!({ "slotIndex": 1, "raidDiskType": "normal" })));
    for (k, disks) in [("5", json!([1, 2])), ("1", json!([1, 9])), ("7", json!([1, 2]))] {
        assert!(["bad_request", "not_found"].contains(&d.err("recorder_raid_new", json!({ "device": RECORDER, "name": "x", "kind": k, "disks": disks })).await.code.as_str()));
    }
    typed_yes(&d, "recorder_raid_delete", json!({ "device": RECORDER, "raid": "7" })).await;
    assert_eq!((last(&d).method.as_str(), last(&d).body), ("DELETE", json!({ "deviceId": RECORDER, "raidId": 7 })));
    let (q, _) = typed_yes(&d, "recorder_raid", json!({ "device": RECORDER, "on": false })).await;
    assert!(q["says"].as_str().unwrap().contains("restarts"));
}

/// Shown to the person who asked, and in no file, no log and no memory of the program.
#[tokio::test(start_paused = true)]
async fn the_support_sign_in_and_a_picture_are_kept_nowhere() {
    let d = on();
    for _ in 0..2 {
        let v = d.ok("recorder_sign_in", json!({ "device": RECORDER })).await;
        assert_eq!((v["sign_ins"].as_array().unwrap().len(), &v["sign_ins"][0]["password"]), (2, &json!(RECORDER_PASSWORD)));
        assert_eq!(d.ok("camera_picture", json!({ "device": CAMERA })).await["data"], "bWFkZSB1cA==");
    }
    // Asked for anew each time.
    assert_eq!((d.stand.count("GET v1/luma/exposecredentials"), d.stand.count("GET v1/luma/snapshot")), (2, 2));
    let (q, v) = typed_yes(&d, "recorder_users", json!({ "device": RECORDER, "again": "control4" })).await;
    assert_eq!(last(&d).body, json!({ "deviceId": RECORDER, "locationId": MAIN, "username": "SystemConnect" }));
    assert!(!format!("{q}{v}{}{}", files(d.dir.path()), d.drawer.text()).contains(RECORDER_PASSWORD));
    assert_eq!(d.err("recorder_users", json!({ "device": RECORDER, "again": "onvif" })).await.code, "conflict");
}

#[tokio::test(start_paused = true)]
async fn the_owner_gets_his_cameras_and_is_asked_for_them() {
    let d = on();
    assert_eq!(d.ok("cameras_ask_access", json!({ "location": MAIN, "how_long": "24h" })).await["sent"], false);
    let (q, v) = typed_yes(&d, "cameras_hand_over", json!({ "location": MAIN })).await;
    assert!(q["type"] == "Main House" && q["warnings"].to_string().contains("cannot take them back yourself") && v["done"] == true, "{q}{v}");
    assert!(chrono::DateTime::parse_from_rfc3339(last(&d).body["handoffStartDate"].as_str().unwrap()).is_ok());
    // From here on nothing is changed there, and no picture is taken.
    let n = d.changes().len();
    assert_eq!(d.err("camera_set", json!({ "device": CAMERA, "page": "picture", "set": { "brightness": 1 } })).await.code, "cameras_given");
    assert_eq!(d.err("camera_picture", json!({ "device": CAMERA })).await.code, "cameras_given");
    assert_eq!(d.err("camera_move", json!({ "device": CAMERA, "to": "Up" })).await.code, "cameras_given");
    assert_eq!((d.changes().len(), &d.ok("cameras", json!({ "location": MAIN, "again": true })).await["given"]), (n, &json!(true)));
    typed_yes(&d, "cameras_ask_access", json!({ "location": MAIN, "how_long": "PERMANENT ACCESS" })).await;
    assert_eq!(last(&d).body, json!({ "locationId": MAIN, "duration": "PERMANENT ACCESS" }));
}

#[tokio::test(start_paused = true)]
async fn messages_the_siren_and_a_bridge() {
    let d = on();
    let v = page(&d, RECORDER, "messages").await;
    // The one that does not answer is not in it.
    assert_eq!((v["fields"].as_array().unwrap().len(), &v["fields"][0]["label"], &v["person"]), (2, &json!("Gate: somebody crosses a line"), &json!(true)));
    let (q, v) = typed_yes(&d, "camera_messages", json!({ "device": RECORDER, "set": { "1.lineCrossing": true } })).await;
    assert!(v["done"] == true && q["warnings"].to_string().contains("Tell him before"), "{q}{v}");
    assert_eq!(last(&d).body["pushNotifications"], json!([{ "channelId": 1, "lineCrossing": true, "intrusionZone": true }]));
    typed_yes(&d, "camera_siren", json!({ "device": CAMERA, "on": true })).await;
    assert_eq!(last(&d).body, json!({ "deviceId": CAMERA, "voice": "Hello, Welcome", "repeat": 1, "volume": 60 }));
    typed_yes(&d, "camera_siren", json!({ "device": CAMERA, "on": false })).await;
    assert_eq!(last(&d).path, "/v1/luma/audioalarmcancel");

    let v = d.ok("bridge_areas", json!({ "device": BRIDGE, "stream": 0 })).await;
    assert_eq!((&v["areas"][0]["name"], v["areas"][0]["points"].as_array().unwrap().len()), (&json!("Door"), 3));
    assert_eq!(d.ok("bridge_areas", json!({ "device": BRIDGE, "area": 0 })).await["area"]["people"], true);
    let (_, v) = typed_yes(&d, "bridge_area", json!({ "device": BRIDGE, "stream": 0, "area": 0, "set": { "package_came": true } })).await;
    // What it looked for before stays.
    assert_eq!((&v["done"], &last(&d).body["personDetection"], &last(&d).body["packageDetection"], &last(&d).body["points"][0]["x"]), (&json!(true), &json!(true), &json!(true), &json!(0.1)));
    assert_eq!(d.err("bridge_area", json!({ "device": BRIDGE, "stream": 0, "area": 0, "set": { "animals": true } })).await.code, "unsupported");
    typed_yes(&d, "bridge_area", json!({ "device": BRIDGE, "stream": 0, "area": 0, "set": { "points": [] } })).await;
    assert_eq!(last(&d).body, json!({ "deviceId": BRIDGE, "streamIndex": 0, "regionId": 0, "points": [] }));
}
