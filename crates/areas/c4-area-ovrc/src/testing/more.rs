//! The rest of the WattBox and the Wi-Fi, as OvrC would answer: the names of the fields are the ones of its own page, everything
//! in them is made up. A body the page would not send is refused.
use super::{only, Answer, World, MAIN, WAP};
use c4_ctx::{json, Value};
use std::collections::HashMap;

/// Another access point, and one of a make that is only shown.
pub const WAP_2: &str = "aaaaaaaaaaaaaaaaaaaaaa21";
pub const WAP_OLD: &str = "aaaaaaaaaaaaaaaaaaaaaa22";
pub const NET: &str = "net-lake";
pub const NET_2: &str = "net-garage";
pub const GUEST_NET: &str = "net-guests";
pub const WIFI_PASSWORD: &str = "MADE-UP-WIFI-1";

/// The pieces of a WattBox.
pub(super) fn power_pieces() -> Vec<(&'static str, Value)> {
    let empty = json!({ "name": "", "host": "", "protocol": "UDP", "outlets": [] });
    vec![
        ("v1/wattbox/websiteconfig", json!({ "maxSupportedHosts": 5, "operators": ["AND", "AND", "OR", "AND", "AND", "AND", "AND"], "sites": [{ "name": "Example", "host": "example.com", "protocol": "TCP", "outlets": [3] }, { "name": "Another", "host": "198.51.100.9", "protocol": "UDP", "outlets": [3] }, empty.clone(), empty.clone(), empty] })),
        ("v1/wattbox/timeoutconfig", json!({ "timeoutBeforeReset": 10, "continuousTimeouts": 3, "pingDelay": 5, "rebootAttempts": 2 })),
        ("v1/wattbox/schedules", json!({ "schedules": [
            { "name": "Night", "action": "TURN_OFF", "targets": [1, 7], "recurring": true, "days": [1, 7], "date": "2025/12/01", "time": "23:30", "enabled": true, "made up": 1 },
            { "name": "Morning", "action": "TURN_ON", "targets": [1, 7], "recurring": true, "days": [1, 2, 3, 4, 5, 6, 7], "date": "2025/12/01", "time": "06:00", "enabled": true } ] })),
        ("v1/wattbox/upsconfig", json!({ "batteryHealthTest": true, "voltageRange": "N", "outlets": (1..=7).map(|n| json!({ "number": n, "disconnectOption": "NEVER", "made up": n })).collect::<Vec<_>>() })),
        ("v1/wattbox/upsalarmsettings", json!({ "enabled": true, "muted": false })),
        ("v1/wattbox/voltagerange", json!({ "voltageRange": "N" })),
        ("v1/wattbox/telnet", json!({ "unencryptedApi": true })),
        ("v1/wattbox/custombuttonconfig", json!({ "integrated": true, "trigger": "false", "metadata": {}, "attachedDevices": [], "buttons": [
            { "button": "button1", "name": "Movie", "actionType": "custom", "image": "none", "enabled": true, "defaultName": "Button 1", "outletsPerAction": [{ "outletAction": "TURN_ON", "outlets": [{ "number": 1, "name": "Receiver" }] }, { "outletAction": "RESET", "outlets": [{ "number": 3, "name": "Modem" }] }] },
            { "button": "button2", "name": "", "actionType": "none", "image": "none", "enabled": false, "defaultName": "Button 2", "outletsPerAction": [] },
            { "button": "button12", "name": "All", "actionType": "made-up", "image": "none", "enabled": true, "defaultName": "Both", "outletsPerAction": [] } ] })),
        ("v1/wattbox/sensordata", json!({ "displayUnits": "F", "sensor1": 245, "sensor2": -200, "nameSensor1": "Rack top", "nameSensor2": "" })),
        ("v2/wattbox/triggeralarms", json!({ "uuid": "made-up-uuid", "alarms": [{ "sensor": "sensor1", "name": "Too hot", "type": "TEMPERATURE", "threshold": 400, "activeThresholdTime": 1, "inactiveThresholdTime": 1, "enabled": true, "activeActionConfig": { "actionType": "custom", "outlets": [{ "number": 3, "outletAction": "TURN_OFF" }] }, "inactiveActionConfig": { "actionType": "none", "outlets": [] } }] })),
    ]
}
/// `None`: not one of these.
pub(super) fn good_piece(old: &Value, path: &str, body: &Value) -> Option<bool> {
    let all = |k: &str, f: &dyn Fn(&Value) -> bool| body[k].as_array().is_some_and(|l| l.iter().all(f));
    Some(match path {
        "v1/wattbox/websiteconfig" => only(body, &["deviceId", "operators", "sites"]) && all("sites", &|s| only(s, &["name", "host", "protocol", "outlets"])) && body["sites"].as_array().map(Vec::len) == old["maxSupportedHosts"].as_u64().map(|n| n as usize),
        "v1/wattbox/timeoutconfig" => only(body, &["deviceId", "timeoutBeforeReset", "continuousTimeouts", "pingDelay", "rebootAttempts"]) && body["pingDelay"].is_number(),
        "v1/wattbox/schedules" => only(body, &["deviceId", "schedules"]) && all("schedules", &|s| ["name", "action", "targets", "recurring", "days", "date", "time", "enabled"].iter().all(|k| s.get(*k).is_some())),
        "v1/wattbox/upsconfig" => only(body, &["deviceId", "batteryHealthTest", "outlets", "voltageRange"]) && all("outlets", &|s| only(s, &["number", "disconnectOption"])),
        "v1/wattbox/upsalarmsettings" => only(body, &["deviceId", "enabled", "muted"]),
        "v1/wattbox/voltagerange" => only(body, &["deviceId", "voltageRange"]),
        "v1/wattbox/telnet" => only(body, &["deviceId", "unencryptedApi"]),
        "v1/wattbox/custombuttonconfig" => only(body, &["deviceId", "buttons", "attachedDevices"]) && all("buttons", &|b| b["actionType"] == "custom" || b["outletsPerAction"] == json!([])),
        "v1/wattbox/sensordata" => only(body, &["deviceId", "nameSensor1", "nameSensor2", "displayUnits"]),
        "v2/wattbox/triggeralarms" => only(body, &["deviceId", "alarms", "uuid"]),
        _ => return None,
    })
}

/// The Wi-Fi of the house.
pub struct Wifi {
    pub radios: Value,
    pub nets: Value,
    pub guests: Value,
    /// The answer of `ssid/details`, by the number of the network.
    pub open: HashMap<String, Value>,
    pub state: Value,
    pub picking: bool,
    pub groups: Value,
    /// The answer of the WattBox to a ping, in milliseconds, by address.
    pub answers: HashMap<String, f64>,
}

fn row(id: &str, name: &str, family: &str, wifi7: bool) -> Value {
    let list = |all: &[(&str, &str)]| -> Value { all.iter().map(|x| json!({ "requestValue": x.0, "displayName": x.1 })).collect() };
    let numbers = |all: &[i64]| -> Value { all.iter().map(|n| json!({ "requestValue": n, "displayName": if *n == 0 { "Auto".to_string() } else { n.to_string() } })).collect() };
    let modes = |guest: bool| -> Value { [("OPEN", "Open", false, false), ("WPA2-PSK", "WPA2", true, false), ("WPA3-SAE", "WPA3", true, false), ("WPA2-ENTERPRISE", "WPA2 with a server", false, true)].iter().filter(|m| !guest || m.0 != "WPA3-SAE").map(|m| json!({ "requestValue": m.0, "displayName": m.1, "isPasswordRequired": m.2, "hasRadiusServer": m.3 })).collect() };
    let power = json!({ "US": { "STANDARD": [{ "requestValue": 23, "displayName": "High" }, { "requestValue": 17, "displayName": "Medium" }] } });
    let mut set = json!({
        "band24": { "channel": 6, "channelActual": "6", "channelWidth": "20", "transmitPower": 17, "wirelessMode": "ax", "dfs": false }, "band5": { "channel": 0, "channelActual": "44", "channelWidth": "80", "transmitPower": 23, "wirelessMode": "ax", "dfs": false },
        "country_code": "US", "enableLED": true, "fastRoamingEnabled": false,
    });
    if wifi7 {
        set["band6"] = json!({ "channel": 37, "channelActual": "37", "channelWidth": "160", "transmitPower": 23, "wirelessMode": "be", "psc": true });
    }
    let mut row = json!({
        "deviceId": id, "deviceName": name, "deviceFamily": family, "connected": true, "deviceState": "SYNCED", "cloudRadioTemplateId": format!("radio-{id}"),
        "metadata": {
            "wireless": { "wifi7": wifi7, "securityModes": { "privateSecurityModes": modes(false), "guestSecurityModes": modes(true) } },
            "band24": { "available_wirelessmodes": list(&[("ax", "Wi-Fi 6")]), "available_bandwidths": { "ax": list(&[("20", "20 MHz"), ("40", "40 MHz")]) }, "available_channels": { "20": { "US": { "STANDARD": numbers(&[0, 1, 6, 11]) } }, "40": { "US": { "STANDARD": numbers(&[0, 3]) } } }, "available_transmit_power": power, "custom_transmit_power": { "US": { "STANDARD": { "MIN": 4, "MAX": 23 } } } },
            "band5": { "available_wirelessmodes": list(&[("ax", "Wi-Fi 6")]), "available_bandwidths": { "ax": list(&[("80", "80 MHz")]) }, "available_channels": { "80": { "US": { "STANDARD": numbers(&[0, 36, 44, 149]), "DFS": numbers(&[0, 52, 100]) } } }, "available_transmit_power": power },
            "band6": { "available_wirelessmodes": list(&[("be", "Wi-Fi 7")]), "available_bandwidths": { "be": list(&[("160", "160 MHz")]) }, "available_channels": { "160": { "US": { "STANDARD": numbers(&[1, 33, 37]), "PSC": numbers(&[5, 37]) } } }, "available_transmit_power": power },
        },
    });
    row[if family == "AX7" { "currentSettingsAx7" } else { "currentSettingsAx" }] = set;
    row
}
fn net(id: &str, name: &str, points: usize) -> Value {
    json!({ "cloudSsidTemplateId": id, "name": name, "deviceFamily": "AXMIXED", "enabled": true, "encryption": "WPA2-PSK", "radios": ["2.4GHz", "5GHz"], "count": points, "connectedClients": 1, "vlan": null, "isGuest": false, "isPrimary": false, "isC4SharedSSID": false, "isPendingChanges": false, "isPendingDelete": false, "deviceFail": false })
}
fn details(name: &str, points: &[&str], primary: bool) -> Value {
    json!({ "devices": points.iter().map(|p| json!({ "deviceId": p, "isRemovable": true })).collect::<Vec<_>>(), "isPrimary": primary, "isC4SharedSSID": false, "currentSettingsAx": {
        "ssid": name, "password": WIFI_PASSWORD, "security": "WPA2-PSK", "enabled": true, "broadcastEnabled": true, "clientIsolation": false, "separationEnabled": false, "interfaces": ["2.4GHz", "5GHz"], "bandSteeringEnabled": true, "fastRoamingEnabled": false, "ofdm": false, "vlan": { "vlanEnable": false }, "networkIndex": 2, "wifi6": true, "made up": 7 } })
}

impl Default for Wifi {
    fn default() -> Wifi {
        let mut first = net(NET, "Lake", 2);
        first["isPrimary"] = json!(true);
        Wifi {
            radios: json!([row(WAP, "Hall Access Point", "AX", false), row(WAP_2, "Attic Access Point", "AX7", true),
                { "deviceId": WAP_OLD, "deviceName": "Barn Access Point", "deviceFamily": "ANU", "connected": true, "currentSettingsAnu": { "role": "master", "radio": [{ "channelUsed": 1 }, { "channelUsed": 149 }] }, "metadata": {} }]),
            nets: json!([first, net(NET_2, "Garage", 1)]),
            guests: json!([net(GUEST_NET, "Visitors", 1)]),
            open: HashMap::from([(NET.to_string(), details("Lake", &[WAP, WAP_2], true)), (NET_2.to_string(), details("Garage", &[WAP], false)), (GUEST_NET.to_string(), details("Visitors", &[WAP], false))]),
            state: json!({ "hasCapableDevices": true, "hasCompletedImport": true, "isImportInProgress": false, "isPendingChanges": false, "isPushInProgress": false }),
            picking: false,
            groups: json!([{ "wirelessProfileId": "group-1", "name": "Tablets", "status": "RESUMED", "devices": [{}, {}] }]),
            answers: HashMap::from([("192.0.2.99".to_string(), 10_001.0)]),
        }
    }
}
impl Wifi {
    fn rows(&mut self) -> Vec<&mut Value> {
        let (a, b) = (&mut self.nets, &mut self.guests);
        a.as_array_mut().unwrap().iter_mut().chain(b.as_array_mut().unwrap().iter_mut()).collect()
    }
    fn waits(&mut self) {
        self.state["isPendingChanges"] = json!(true);
    }
}

/// `None`: not one of these calls.
pub(super) fn answer(w: &mut World, method: &str, path: &str, query: &dyn Fn(&str) -> String, body: &Value) -> Option<Answer> {
    let ok = |mut v: Value| {
        v["message"] = super::message(200, "")["message"].clone();
        Some(Answer::Json(200, v))
    };
    let bad = |why: &str| Some(Answer::Json(400, super::message(400, why)));
    let here = |v: Value| if query("locationId") == MAIN { v } else { json!([]) };
    let f = &mut w.wifi;
    match (method, path) {
        ("POST", "v1/wattbox/autoreboot/enable" | "v1/wattbox/autoreboot/disable") if only(body, &["deviceId"]) => {
            w.outlets["autoReboot"] = json!(path.ends_with("enable"));
            ok(json!({}))
        }
        ("POST", "v1/wattbox/pinghosts") if only(body, &["deviceId", "timeout", "addresses"]) => {
            let all: Vec<Value> = body["addresses"].as_array().unwrap().iter().map(|a| json!({ "responseTime": f.answers.get(a["host"].as_str().unwrap()).copied().unwrap_or(12.0) })).collect();
            ok(json!({ "responses": all }))
        }
        ("PUT", "v1/wattbox/executebutton") if only(body, &["button", "deviceId", "version"]) => ok(json!({ "devicesResponse": [{ "deviceName": "Rack WattBox", "error": "" }] })),
        ("PUT", "v1/wattbox/webserver") if only(body, &["deviceId", "enabled"]) => ok(json!({})),
        ("GET", "v1/cloudsettings/radios") => ok(json!({ "items": here(f.radios.clone()) })),
        ("GET", "v1/cloudsettings/ssid") => ok(json!({ "items": here(f.nets.clone()), "isSSIDC4ShareEnabled": true })),
        ("GET", "v1/cloudsettings/guestssid") => ok(json!({ "items": here(f.guests.clone()) })),
        ("GET", "v1/cloudsettings/ssid/details") => match f.open.get(&query("cloudSsidTemplateId")) {
            Some(v) => ok(v.clone()),
            None => bad("network"),
        },
        ("GET", "v1/wap/job/status") => ok(json!({ "isChannelOptimizationInProgress": f.picking, "isProximityCheckInProgress": false, "isBridgeConfigInProgress": false })),
        ("POST", "v1/wap/channeloptimization") if only(body, &["locationId"]) => {
            f.picking = true;
            ok(json!({}))
        }
        ("PUT", "v2/cloudsettings/radios/ax") => {
            let whole = body["band24"]["channel"].is_i64() && body["band5"]["transmitPower"].is_i64() && body["band24"].get("dfs").is_none() && body["band5"]["dfs"].is_boolean() && body["hasPendingSettings"].is_boolean();
            let Some(r) = f.radios.as_array_mut().unwrap().iter_mut().find(|r| whole && r["cloudRadioTemplateId"] == body["cloudRadioTemplateId"] && r["deviceId"] == body["deviceId"]) else { return bad("radio") };
            if body.get("band6").is_some() != (r["metadata"]["wireless"]["wifi7"] == true) {
                return bad("band6");
            }
            r["pendingSettingsAx"] = body.clone();
            f.waits();
            ok(json!({}))
        }
        ("PUT" | "POST", "v2/cloudsettings/ssid/ax") => {
            let whole = ["ssid", "security", "devices", "enabled", "broadcastEnabled", "locationId", "interfaces", "isC4SharedSSID", "separationEnabled", "mlo", "isPrimary", "wifi6", "vlan"].iter().all(|k| body.get(*k).is_some()) && body["traffic_shaping"] == json!({ "enabled": false });
            let (new, points) = (method == "POST", body["devices"].as_array().cloned().unwrap_or_default());
            if !whole || points.is_empty() || new == body.get("cloudSsidTemplateId").is_some() {
                return bad("network");
            }
            let id = if new { "net-new".to_string() } else { body["cloudSsidTemplateId"].as_str().unwrap_or("").to_string() };
            if new {
                let row = net(&id, body["ssid"].as_str().unwrap(), points.len());
                if body["isGuestNetwork"] == true { &mut f.guests } else { &mut f.nets }.as_array_mut().unwrap().push(row);
                f.open.insert(id.clone(), json!({ "isPrimary": false, "isC4SharedSSID": false }));
            }
            let Some(open) = f.open.get_mut(&id) else { return bad("which network") };
            open["pendingSettingsAx"] = body.clone();
            open["devices"] = points.iter().map(|p| json!({ "deviceId": p })).collect();
            f.rows().into_iter().filter(|r| r["cloudSsidTemplateId"] == json!(id)).for_each(|r| r["isPendingChanges"] = json!(true));
            f.waits();
            ok(json!({}))
        }
        ("DELETE", "v1/cloudsettings/ssid") if only(body, &["cloudSsidTemplateId"]) => {
            f.rows().into_iter().filter(|r| r["cloudSsidTemplateId"] == body["cloudSsidTemplateId"]).for_each(|r| r["isPendingDelete"] = json!(true));
            f.waits();
            ok(json!({}))
        }
        ("POST", "v1/cloudsettings/ssid/push") if only(body, &["locationId"]) => {
            for l in [&mut f.nets, &mut f.guests] {
                l.as_array_mut().unwrap().retain(|r| r["isPendingDelete"] != true);
            }
            let names: Vec<(Value, Value)> = f.open.iter().map(|(k, v)| (json!(k), v["pendingSettingsAx"]["ssid"].clone())).collect();
            for r in f.rows() {
                r["isPendingChanges"] = json!(false);
                if let Some((_, n)) = names.iter().find(|n| n.0 == r["cloudSsidTemplateId"] && n.1.is_string()) {
                    r["name"] = n.clone();
                }
            }
            for v in f.open.values_mut().chain(f.radios.as_array_mut().unwrap().iter_mut()) {
                if let Some(p) = v.as_object_mut().unwrap().remove("pendingSettingsAx") {
                    let k = if v.get("currentSettingsAx7").is_some() { "currentSettingsAx7" } else { "currentSettingsAx" };
                    v[k] = p;
                }
            }
            f.state["isPendingChanges"] = json!(false);
            ok(json!({}))
        }
        ("PUT", "v1/cloudsettings/c4shared") if only(body, &["ssidId", "locationId", "deviceFamily"]) && body["deviceFamily"] != "AXMIXED" => {
            f.rows().into_iter().for_each(|r| r["isC4SharedSSID"] = json!(r["cloudSsidTemplateId"] == body["ssidId"]));
            ok(json!({}))
        }
        ("GET", "v1/wirelessprofiles") => ok(json!({ "items": f.groups })),
        ("POST", "v1/wirelessprofiles/runaction") if only(body, &["action", "wirelessProfileId"]) => {
            for g in f.groups.as_array_mut().unwrap().iter_mut().filter(|g| g["wirelessProfileId"] == body["wirelessProfileId"]) {
                g["status"] = json!(if body["action"] == "pause" { "PAUSED" } else { "RESUMED" });
            }
            ok(json!({}))
        }
        _ => None,
    }
}
