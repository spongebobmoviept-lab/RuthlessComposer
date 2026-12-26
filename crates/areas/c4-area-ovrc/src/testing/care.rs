//! Control of a house, its cameras and its recorders for the stand-in: `native/OVRC-FULL.md`, slices 8 and 9. All made up.
use super::{device, message, only, Answer, Stand, World, CAMERA, EA1, MAIN};
use c4_ctx::{json, Value};
use std::collections::BTreeMap;

/// A recorder in Main House. It is there after [`Stand::cameras`].
pub const RECORDER: &str = "aaaaaaaaaaaaaaaaaaaaaa41";
/// A bridge in Main House, the same way.
pub const BRIDGE: &str = "aaaaaaaaaaaaaaaaaaaaaa42";
/// The support password of the recorder. It may stand in one answer, and nowhere else.
pub const RECORDER_PASSWORD: &str = "MADE-UP-RECORDER-1";
/// A password in a setting of a routine.
pub const ROUTINE_PASSWORD: &str = "MADE-UP-ROUTINE-1";

/// Slice 8.
pub struct Control {
    /// `None`: there is no Routines agent.
    pub routines: Option<Vec<Value>>,
    /// The answer about each routine, by its number.
    pub routine: BTreeMap<String, Value>,
    pub programs: Vec<Value>,
    pub backups: Vec<Value>,
    pub clock: Value,
    pub old_clock: Value,
    /// What a command that goes on says, one answer after the other.
    pub says: Vec<Value>,
    /// Commands that go on now.
    pub running: usize,
}
impl Default for Control {
    fn default() -> Self {
        let object = |id: i64, kind: &str, label: &str, value: Value| json!({ "id": id, "type": kind, "label": label, "value": value, "command": format!("SET_{id}"), "hidden": false, "readonly": false, "incomplete": false });
        let mut lights = object(12, "list", "Lights", json!("101,102"));
        lights["list"] = json!({ "items": [{ "text": "Hall", "value": "101" }, { "text": "Kitchen", "value": "102" }, { "text": "Porch", "value": "103" }], "minSelections": 1, "maxSelections": 3 });
        lights["extraParameters"] = json!([{ "name": "level", "objectLinkId": 13 }]);
        let mut level = object(13, "slider", "Level", json!(60));
        (level["min"], level["max"]) = (json!(0), json!(100));
        let mut password = object(15, "textfield", "Password", json!(ROUTINE_PASSWORD));
        password["mode"] = json!("password");
        let one = json!({ "name": "Good Night", "description": "Everything off at night.", "routineName": "Goodnight", "enabled": true, "configuration": { "sections": [
            { "label": "When", "hidden": false, "objects": [object(11, "time", "Starts at", json!("2230"))] },
            { "label": "What", "hidden": false, "objects": [lights, level, object(14, "button", "Run it now", json!("")), password] },
        ] } });
        let mut two = one.clone();
        (two["name"], two["enabled"], two["configuration"]["sections"][0]["objects"][0]["incomplete"]) = (json!("Wake Up"), json!(false), json!(true));
        Control {
            routines: Some(vec![json!({ "id": 4, "name": "Good Night", "enabled": true, "category": "Lighting", "eventTrigger": "Time of day", "configComplete": true, "devices": "Hall, Kitchen", "routineName": "Goodnight" }), json!({ "id": 5, "name": "Wake Up", "enabled": false, "category": "Lighting", "configComplete": false, "routineName": "Goodnight" })]),
            routine: [("4".to_string(), one), ("5".to_string(), two)].into(),
            programs: vec![
                json!({ "name": "deviceId", "status": "none" }),
                json!({ "name": "Director", "status": "enabled", "logger": { "level": "info", "type": "x", "destination": "/var/log/director.log" } }),
                json!({ "name": "alerts", "status": "enabled", "logger": { "level": "error", "type": "x", "destination": "" } }),
                json!({ "name": "broker", "status": "disabled", "logger": {} }),
            ],
            backups: vec![json!({ "backupId": "backup-1", "createdAt": "2026-12-20T02:00:00Z", "metadata": { "Backuptype": "Scheduled" } })],
            clock: json!({ "backupSettings": { "backupDays": { "sunday": true, "monday": false, "tuesday": false, "wednesday": false, "thursday": false, "friday": false, "saturday": false }, "backupEnabled": true, "backupOptions": { "hasDrivers": true, "hasPersonalInfo": true, "hasMediainfo": false, "hasAnnouncements": false, "hasWallpaper": false, "hasScreensaver": false, "hasCoverArt": false }, "backupTime": "2:00:00" } }),
            old_clock: json!({ "enabled": false, "schedule": { "days": "mon,fri", "hour": 3 }, "includeOptions": { "personalInfo": false, "media": true, "announcements": false, "wallpaper": false } }),
            says: vec![json!({ "data": ["1  192.168.1.1  1 ms"], "status": "running" }), json!({ "data": ["2  203.0.113.1  9 ms"], "status": "completed" })],
            running: 0,
        }
    }
}

/// Slice 9: what each path answers, by the number of the device, and how often a camera was told to move and to stop.
pub struct Cameras {
    pub pages: BTreeMap<(&'static str, &'static str), Value>,
    pub moving: i64,
    /// `surveillance` of the header of the house.
    pub given: Value,
}
impl Default for Cameras {
    fn default() -> Self {
        let mut p: BTreeMap<(&'static str, &'static str), Value> = BTreeMap::new();
        let mut cam = |k: &'static str, v: Value| _ = p.insert((CAMERA, k), v);
        cam("v1/luma/imagesettings", json!({ "brightness": 50, "contrast": 50, "sharpness": 128, "rotation": "0", "rotationSupported": true, "mirror": false, "mirrorSupported": false, "frequency": "60HZ", "dayNightMode": "auto", "dayNightModeValuesSupported": ["auto", "day", "night"], "shutterMode": 0, "shutterValue": 2, "shutterValuesSupported": ["1/30", "1/60", "1/100", "1/250"], "panTiltSupported": true, "zoomSupported": true, "focusSupported": true }));
        cam("v1/luma/imageosdconfig", json!({ "deviceName": { "enabled": true, "value": "Gate", "x": 0, "y": 0 }, "timeFormat": { "enabled": true, "value": "month-day-year", "x": 9500, "y": 0 } }));
        cam("v1/luma/videomask", json!({ "videoMask1": { "rectangle": { "X": 10, "Y": 20, "width": 100, "height": 50 }, "switch": true }, "videoMask2": { "rectangle": { "X": 0, "Y": 0, "width": 0, "height": 0 }, "switch": true }, "videoMask3": { "rectangle": { "X": 0, "Y": 0, "width": 0, "height": 0 }, "switch": true }, "videoMask4": { "rectangle": { "X": 0, "Y": 0, "width": 0, "height": 0 }, "switch": true } }));
        cam("v1/luma/videoquality", json!({ "channelId": 1, "streams": [{ "streamId": 1, "resolution": "2560x1440", "resolutionList": ["1920x1080", "2560x1440"], "videoQuality": "higher", "frameRate": 15, "frameRateLimit": 30, "frameInterval": 30, "bitrateType": "VBR", "bitrate": 4096, "bitrateList": [2048, 4096], "videoCompression": "h264", "videoCompressionList": ["h264", "h265"] }, { "streamId": 3, "resolution": "x" }] }));
        cam("v1/luma/cameraconfigintchan", json!({ "options": [{ "name": "resolution", "values": ["640x480", "1280x720"] }, { "name": "encodeType", "values": ["H.264", "MJPEG"] }, { "name": "bitRateType", "values": ["CBR", "VBR"] }, { "name": "bitRateList", "values": [512, 1024] }], "stream": { "resolution": "640x480", "frameRate": "15", "encodeType": "H.264", "bitRateType": "CBR", "maxBitRate": 512 } }));
        cam("v1/luma/cameraconfiguration", json!({ "microphoneEnabled": true, "microphoneSupported": true, "microphoneSensitivity": 40, "speakerSupported": false, "speakerVolume": 10, "videoQuality": "high" }));
        cam("v1/luma/activityzone", json!({ "enabled": true, "sensitivities": vec![vec![0; 16]; 9], "triggerSdRecording": false }));
        cam("v1/luma/activityzoneschedule", json!({ "items": [{ "day": "monday", "start": "00:00", "end": "23:59" }] }));
        let sees = |on: bool| json!({ "sensitivity": 50, "switch": on });
        cam("v1/luma/intrusionzone", json!({ "intrusionDetectionEnabled": true, "intrusionArea1": [{ "x": 0, "y": 0 }, { "x": 5000, "y": 0 }, { "x": 5000, "y": 5000 }, { "x": 0, "y": 5000 }], "humanDetection": sees(true), "vehicleDetection": sees(false), "audioAlarm": false }));
        cam("v1/luma/linecrossing", json!({ "lineCrossingDetectionEnabled": false, "line1": { "startPoint": { "x": 100, "y": 5000 }, "endPoint": { "x": 9000, "y": 5000 }, "direction": "both" }, "humanDetection": sees(true) }));
        cam("v1/luma/audioalarm", json!({ "voice": "Hello, Welcome", "availableVoices": ["Hello, Welcome", "Go away"], "repeat": 1, "volume": 60, "hasAudioAlarmTest": true }));
        cam("v1/luma/floodlight", json!({ "mode": "manual", "brightness": 70, "temperature": 3000, "scheduleStart": "18:00", "scheduleEnd": "06:00" }));
        cam("v1/luma/sdcardsettings", json!({ "enableRecording": true, "overwriteDisk": true, "recordingStream": 1, "preRecordingTime": 3 }));
        cam("v1/luma/diskmanagement", json!({ "disks": [{ "id": 1, "name": "Card", "status": "Normal", "freeSpace": 10, "totalSpace": 64, "recordPeriodStart": "2026-12-01T08:00:00", "recordPeriodEnd": "2026-12-24T18:30:00" }] }));
        cam("v1/luma/homeposition", json!({ "waitTime": 30, "run": false, "location": "Preset", "number": 70 }));
        cam("v1/luma/presets", json!({ "presets": [{ "id": 1, "presetName": "Gate" }, { "id": 2, "presetName": "Drive" }, { "id": 70, "presetName": "Home" }] }));
        cam("v1/luma/groups", json!({ "groups": [{ "index": 1, "traceId": 1, "traceName": "Round" }, { "index": 2, "traceId": 0, "traceName": "" }] }));
        cam("v1/luma/patrol", json!({ "patrols": [{ "patrolId": 1, "patrolName": "PATROL1" }] }));
        cam("v2/luma/traces", json!({ "traces": [{ "traceId": 1, "traceName": "Round", "presets": [{ "presetId": 1, "presetHoldTime": 15, "presetSpeed": 1 }] }] }));
        cam("v1/luma/tasks", json!({ "tasks": [{ "id": 1, "startTime": "08:00", "endTime": "09:00", "ptzFunction": "Preset", "ptzFunctionId": 1 }] }));
        cam("v1/luma/taskstatus", json!({ "status": true }));
        cam("v1/luma/ptzlock", json!({ "ptzLock": false, "smartTrackingHomePositionTime": 15 }));
        cam("v1/luma/timesettings", json!({ "name": "UTC-6", "daylightSavingTimeEnabled": true, "synchronizeType": "NTP", "ntpServer": "time.example.invalid", "ntpSyncInterval": 60, "timeFormat": "12h", "currentTime": "2026-12-25 10:00" }));
        let mut rec = |k: &'static str, v: Value| _ = p.insert((RECORDER, k), v);
        rec("v1/luma/channelsettings", json!({ "channels": [{ "number": 1, "cameraName": "Gate", "status": "online" }, { "number": 2, "cameraName": "Pool", "status": "online" }, { "number": 3, "cameraName": "Old", "status": "offline" }] }));
        rec("v1/luma/devicestatus", json!({ "nvrConnected": true }));
        rec("v1/luma/diskmanagement", json!({ "disks": [{ "id": "d1", "name": "Disk 1", "status": "Normal", "freeSpace": "100", "capacity": 4000, "recordPeriodStart": "2026-11-20T00:00:00", "recordPeriodEnd": "2026-12-25T10:00:00" }] }));
        rec("v1/luma/raid", json!({ "raidEnabled": true }));
        rec("v1/luma/raidarray", json!({ "raidArrays": [{ "raidId": 7, "index": 1, "name": "Main", "totalSpace": 4000, "diskList": [1, 2], "status": "Normal", "raidType": "RAID_TYPE_1" }] }));
        rec("v1/luma/raidphysicaldisk", json!({ "diskInfo": [{ "slotIndex": 1, "totalSpace": 4000, "status": "Normal", "model": "X" }, { "slotIndex": 2, "totalSpace": 4000, "status": "Normal", "model": "X" }, { "slotIndex": 3, "totalSpace": 4000, "status": "Normal", "model": "X" }] }));
        rec("v1/luma/raiddiskmanagement", json!({ "diskList": [{ "diskName": "Main", "freeSpace": 100, "totalSpace": 4000, "status": "Normal" }] }));
        rec("v1/luma/recordersettings", json!({ "enableRecording": true, "overwriteHardDrive": true }));
        rec("v1/luma/portconfig", json!({ "httpPort": 80, "rtspPort": 554, "wsPort": 7681 }));
        rec("v1/luma/pushnotifications", json!({ "pushNotifications": [{ "channelId": 1, "channelStatus": "online", "cameraName": "Gate", "lineCrossing": false, "intrusionZone": true }, { "channelId": 3, "channelStatus": "offline", "cameraName": "Old", "lineCrossing": false, "intrusionZone": false }] }));
        p.insert((BRIDGE, "v1/lumabridge/detectionconfig"), json!({ "personDetection": true, "vehicleDetection": false }));
        p.insert((BRIDGE, "v1/lumabridge/regionsofinterest"), json!({ "regionsOfInterest": [{ "id": 0, "name": "Door", "points": [{ "x": 0.1, "y": 0.1 }, { "x": 0.5, "y": 0.1 }, { "x": 0.5, "y": 0.5 }] }] }));
        p.insert((BRIDGE, "v1/lumabridge/regionofinterest"), json!({ "regionName": "Door", "personDetection": true, "vehicleDetection": false, "animalDetectionEnabled": false, "identifyPackageDetected": false, "identifyPackageRemoved": false }));
        Cameras { pages: p, moving: 0, given: json!({ "isHandoffComplete": false }) }
    }
}

impl Stand {
    /// The camera of Main House answers, and there are a recorder and a bridge.
    pub fn cameras(&self) {
        self.change(|w| {
            w.devices.iter_mut().filter(|d| d["deviceId"] == CAMERA).for_each(|d| {
                d["connectionState"] = json!("STATE1");
                d["widgets"] = json!([{ "type": "X", "widgets": [{ "type": "LUMA_CONFIGURE_TIME_SETTINGS", "options": [{ "id": "UTC-6", "label": "Central" }, { "id": "UTC-5", "label": "Eastern" }] }] }]);
            });
            w.devices.push(device(RECORDER, 0x41, "Rack Recorder", "NVR", "EX-NVR-8", "STATE1"));
            w.devices.push(device(BRIDGE, 0x42, "Camera Bridge", "OTHER", "EX-BRIDGE", "STATE1"));
        });
    }
    /// The controller has Control4 OS 4.
    pub fn os_four(&self) {
        self.device(EA1, |d| d["firmware"] = json!("4.0.1.700000-res"));
    }
    /// Commands that go on now, and movements that nobody stopped.
    pub fn going(&self) -> (usize, i64) {
        let mut out = (0, 0);
        self.change(|w| out = (w.control.running, w.cameras.moving));
        out
    }
    /// One page of a camera or a recorder.
    pub fn page(&self, id: &'static str, path: &'static str, f: impl FnOnce(&mut Value)) {
        self.change(|w| f(w.cameras.pages.get_mut(&(id, path)).unwrap()));
    }
}

/// `None`: not one of these calls.
pub(super) fn answer(w: &mut World, method: &str, path: &str, query: &dyn Fn(&str) -> String, body: &Value) -> Option<Answer> {
    let ok = |mut v: Value| {
        v["message"] = message(200, "")["message"].clone();
        Some(Answer::Json(200, v))
    };
    let bad = |why: &str| Some(Answer::Json(400, message(400, why)));
    let parts: Vec<&str> = path.split('/').collect();
    if path.starts_with("v1/luma/") || path.starts_with("v2/luma/") || path.starts_with("v1/lumabridge/") {
        return cameras(&mut w.cameras, method, path, query, body, &ok, &bad);
    }
    let c = &mut w.control;
    match (method, parts.as_slice()) {
        (_, ["v1", "control4", "routines", ..]) if c.routines.is_none() => Some(Answer::Json(404, message(404, ""))),
        ("GET", ["v1", "control4", "routines", _]) => ok(json!({ "data": c.routines })),
        ("GET", ["v1", "control4", "routines", _, "gallery"]) => ok(json!({ "data": [{ "fileName": "vacation.c4z", "displayName": "Vacation", "description": "Lights as if somebody were at home.", "category": "Safety" }] })),
        ("POST", ["v1", "control4", "routines", _]) if only(body, &["routines"]) && body["routines"][0]["fileName"] == "vacation.c4z" => {
            c.routines.as_mut().unwrap().push(json!({ "id": 9, "name": "Vacation", "enabled": false, "configComplete": false, "routineName": "Vacation" }));
            ok(json!({ "installed": [{ "routineId": 9 }] }))
        }
        ("GET", ["v1", "control4", "routines", _, id]) => match c.routine.get(*id) {
            Some(r) => ok(json!({ "data": r })),
            None => Some(Answer::Json(404, message(404, ""))),
        },
        ("PATCH", ["v1", "control4", "routines", _, id]) if body.as_object().is_some_and(|m| !m.is_empty() && m.keys().all(|k| ["name", "enabled"].contains(&k.as_str()))) => {
            for (k, v) in body.as_object().unwrap() {
                c.routine.get_mut(*id).unwrap()[k] = v.clone();
            }
            ok(json!({}))
        }
        ("POST", ["v1", "control4", "routines", _, id]) if only(body, &["id", "command", "value", "extraParameters"]) => {
            for s in c.routine.get_mut(*id).unwrap()["configuration"]["sections"].as_array_mut().unwrap() {
                s["objects"].as_array_mut().unwrap().iter_mut().filter(|o| o["id"] == body["id"]).for_each(|o| o["value"] = body["value"].clone());
            }
            ok(json!({}))
        }
        ("DELETE", ["v1", "control4", "routines", _, id]) if body.is_null() => {
            c.routines.as_mut().unwrap().retain(|r| r["id"].to_string() != *id);
            ok(json!({}))
        }
        ("GET", ["v1", "control4", _, "history"]) => ok(json!({ "items": [{ "key": "1", "eventTime": "2026-12-24T22:30:00Z", "subcategory": "Routines", "description": "Good Night ran" }] })),
        ("PUT", ["v1", "control4", _, "cec-enable"]) if only(body, &["enable"]) => {
            w.director["cecDriverState"]["enabled"] = body["enable"].clone();
            ok(json!({}))
        }
        ("GET", ["v1", "control4", "info"]) => ok(json!({ "general": { "directorState": "Running", "role": "PRIMARY" }, "zigbeeDevices": [{}, {}], "zWaveDevices": [{}] })),
        ("GET", ["v1", "control4", "directorinfo"]) => ok(json!({ "directorInfo": { "osVersion": "3.4.3.700000" } })),
        ("GET", ["v1", "control4", "services"]) => ok(json!({ "services": c.programs })),
        ("GET", ["v1", "control4", "servicelog"]) => ok(json!({ "log": ["line one", "line two"] })),
        ("POST", ["v1", "control4", "services"]) if only(body, &["deviceId", "serviceName", "status"]) => {
            c.programs.iter_mut().filter(|p| p["name"] == body["serviceName"]).for_each(|p| p["status"] = body["status"].clone());
            ok(json!({}))
        }
        ("POST", ["v1", "control4", "servicelog"]) if only(body, &["deviceId", "serviceName", "logLevel"]) => {
            c.programs.iter_mut().filter(|p| p["name"] == body["serviceName"]).for_each(|p| p["logger"]["level"] = body["logLevel"].clone());
            ok(json!({}))
        }
        ("GET", ["v1", "control4", "checkin" | "refresh" | "snapshot"]) => ok(json!({})),
        ("POST", ["v1", "control4", "terminalcommand"]) if only(body, &["deviceId", "command", "param"]) => ok(json!({ "result": format!("said {} {}", body["command"].as_str().unwrap(), body["param"].as_str().unwrap()) })),
        ("POST", ["v1", "control4", "terminalcommand", "subscription", "start"]) if only(body, &["deviceId", "command", "param"]) => {
            c.running += 1;
            ok(json!({ "subscriptionId": "run-1" }))
        }
        ("GET", ["v1", "control4", "terminalcommand", "subscription", "poll"]) => {
            let v = if c.says.is_empty() { json!({ "data": [], "status": "running" }) } else { c.says.remove(0) };
            if v["status"] == "completed" {
                c.running -= 1;
            }
            ok(v)
        }
        ("DELETE", ["v1", "control4", "terminalcommand", "subscription", "cancel"]) if only(body, &["subscriptionId", "deviceId"]) => {
            c.running -= 1;
            ok(json!({}))
        }
        ("GET", ["v1", "control4", "backupinfo"]) => ok(json!({ "backupInfo": { "lastBackupStatus": "success", "lastBackupTime": "2026-12-20T02:00:00Z" } })),
        ("GET", ["v1", "control4", "backupschedule"]) => ok(c.old_clock.clone()),
        ("POST", ["v1", "control4", "backupschedule"]) if only(body, &["deviceId", "enabled", "schedule", "includeOptions"]) && body["deviceId"] == EA1 => {
            c.old_clock = body.clone();
            ok(json!({}))
        }
        ("GET", ["v1", "control4", "location-backup"]) if query("locationId") == MAIN => ok(json!({ "backups": c.backups })),
        ("POST", ["v1", "control4", "location-backup"]) if only(body, &["locationId", "hasPersonalInfo", "hasDrivers", "hasMediainfo", "hasAnnouncements", "hasWallpaper", "hasScreensaver", "hasCoverArt"]) => ok(json!({})),
        ("GET", ["v1", "control4", "location-backup", "scheduled"]) => ok(c.clock.clone()),
        ("POST", ["v1", "control4", "location-backup", "scheduled"]) if only(body, &["locationId", "backupSettings"]) => {
            c.clock = json!({ "backupSettings": body["backupSettings"] });
            ok(json!({}))
        }
        ("POST", ["v1", "control4", "location-backup", "restore"]) if only(body, &["locationId", "backupId"]) => ok(json!({})),
        ("POST", ["v1", "locations", "rooms"]) if only(body, &["locationId", "room"]) && only(&body["room"], &["name", "order", "isDefault"]) => {
            let id = format!("room-new-{}", body["room"]["order"]);
            let mut r = body["room"].clone();
            r["id"] = json!(id);
            w.rooms.as_array_mut().unwrap().push(r);
            ok(json!({ "id": id }))
        }
        ("PUT", ["v1", "locations", "rooms"]) if only(body, &["locationId", "room"]) => {
            w.rooms.as_array_mut().unwrap().iter_mut().filter(|r| r["id"] == body["room"]["id"]).for_each(|r| *r = body["room"].clone());
            ok(json!({}))
        }
        ("DELETE", ["v1", "locations", "rooms"]) if only(body, &["locationId", "roomId"]) => {
            w.rooms.as_array_mut().unwrap().retain(|r| r["id"] != body["roomId"]);
            ok(json!({}))
        }
        _ => None,
    }
}

type Says<'a> = &'a dyn Fn(Value) -> Option<Answer>;
fn cameras(c: &mut Cameras, method: &str, path: &str, query: &dyn Fn(&str) -> String, body: &Value, ok: Says, bad: &dyn Fn(&str) -> Option<Answer>) -> Option<Answer> {
    let id = if method == "GET" { query("deviceId") } else { body["deviceId"].as_str().unwrap_or("").to_string() };
    let key = c.pages.keys().find(|k| k.0 == id && k.1 == path).copied();
    match (method, path) {
        ("GET", "v1/luma/snapshot" | "v1/lumabridge/snapshot") => return ok(json!({ "result": { "data": "bWFkZSB1cA==", "mime": "image/jpeg" } })),
        ("GET", "v1/luma/exposecredentials") => return ok(json!({ "supportAdminUsername": "SupportAdmin", "supportAdminPassword": RECORDER_PASSWORD, "systemConnectUsername": "SystemConnect", "systemConnectPassword": RECORDER_PASSWORD })),
        ("GET", _) => return match key { Some(k) => ok(c.pages[&k].clone()), None => Some(Answer::Json(501, message(501, ""))) },
        ("PUT", "v1/luma/handoff") if only(body, &["locationId", "handoffStartDate"]) => {
            c.given = json!({ "isHandoffComplete": true, "handoffStartDate": body["handoffStartDate"] });
            return ok(json!({}));
        }
        ("PUT", "v1/luma/reversehandoff") if only(body, &["locationId", "duration"]) => return ok(json!({})),
        ("PUT", "v1/luma/pantilt" | "v1/luma/zoomfocus") => {
            c.moving = if body["action"] == "Stop" { 0 } else { c.moving + 1 };
            return ok(json!({}));
        }
        _ if id.is_empty() => return bad("whose"),
        _ => {}
    }
    let Some(page) = key.map(|k| c.pages.get_mut(&k).unwrap()) else { return ok(json!({})) };
    match path {
        "v1/luma/videoquality" => {
            for n in body["streams"].as_array()? {
                // One field at a time, as the page does it.
                if n.as_object()?.len() != 2 {
                    return bad("one field");
                }
                page["streams"].as_array_mut()?.iter_mut().filter(|s| s["streamId"] == n["streamId"]).for_each(|s| n.as_object().unwrap().iter().for_each(|(k, v)| s[k] = v.clone()));
            }
        }
        "v1/luma/cameraconfigintchan" => {
            if !only(body, &["deviceId", "resolution", "frameRate", "encodeType", "bitRateType", "maxBitRate"]) {
                return bad("stream");
            }
            body.as_object()?.iter().filter(|(k, _)| *k != "deviceId").for_each(|(k, v)| page["stream"][k] = v.clone());
        }
        "v1/luma/pushnotifications" => {
            for n in body["pushNotifications"].as_array()? {
                page["pushNotifications"].as_array_mut()?.iter_mut().filter(|s| s["channelId"] == n["channelId"]).for_each(|s| n.as_object().unwrap().iter().for_each(|(k, v)| s[k] = v.clone()));
            }
        }
        "v1/luma/channelsettings" => {
            for n in body["channels"].as_array()? {
                page["channels"].as_array_mut()?.iter_mut().filter(|s| s["number"] == n["number"]).for_each(|s| s["cameraName"] = n["cameraName"].clone());
            }
        }
        "v1/luma/presets" | "v1/luma/groups" | "v1/luma/patrol" => {}
        "v1/lumabridge/regionofinterest" => {
            if body["points"].as_array()?.is_empty() != only(body, &["deviceId", "streamIndex", "regionId", "points"]) {
                return bad("area");
            }
            let k = (BRIDGE, "v1/lumabridge/regionsofinterest");
            let l = c.pages.get_mut(&k)?["regionsOfInterest"].as_array_mut()?;
            l.retain(|r| r["id"] != body["regionId"]);
            l.push(json!({ "id": body["regionId"], "name": body["regionName"], "points": body["points"] }));
        }
        _ => body.as_object()?.iter().filter(|(k, _)| !["deviceId", "channelId"].contains(&k.as_str())).for_each(|(k, v)| page[k] = v.clone()),
    }
    ok(json!({}))
}
