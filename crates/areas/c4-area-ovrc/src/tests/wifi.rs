//! The Wi-Fi of a house. `native/OVRC-FULL.md`, slice 6.
use super::*;
use crate::KEY;
use c4_ctx::{OpSet, Program, Run};

const PUT_NET: &str = "PUT v2/cloudsettings/ssid/ax";
const NEW_PASSWORD: &str = "MADE-UP-WIFI-2";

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
/// Everything this program wrote on the disk.
fn files(dir: &std::path::Path) -> String {
    std::fs::read_dir(dir).unwrap().flatten().map(|f| if f.path().is_dir() { files(&f.path()) } else { String::from_utf8_lossy(&std::fs::read(f.path()).unwrap()).into_owned() }).collect()
}

#[tokio::test(start_paused = true)]
async fn the_look_at_the_wifi_has_no_password_and_no_guests() {
    let d = Desk::on();
    let v = d.ok("wifi", json!({ "location": MAIN })).await;
    assert_eq!((&v["says"], &v["waits"], &v["why_not"]), (&json!("2 networks, 3 access points."), &json!(false), &Value::Null));
    assert_eq!((&v["networks"][0]["name"], &v["networks"][0]["bands"], &v["networks"][0]["can_delete"], &v["networks"][1]["can_delete"]), (&json!("Lake"), &json!(["2.4", "5"]), &json!(false), &json!(true)));
    let hall = &v["points"][0];
    assert_eq!((&hall["radios"][0]["channel"], &hall["radios"][1]["auto"], &hall["radios"][1]["now"], &hall["radios"][0]["power_name"], &hall["radios"][0]["widths"][1]["channels"]), (&json!("6"), &json!(true), &json!("44"), &json!("Medium"), &json!([{ "value": "0", "label": "Auto" }, { "value": "3", "label": "3" }])));
    // The securities that need a server are not offered.
    assert_eq!(hall["securities"].as_array().unwrap().len(), 3);
    assert_eq!((&v["points"][1]["radios"][2]["band"], &v["points"][1]["radios"][2]["widths"][0]["channels"][0]["value"]), (&json!("6"), &json!("5")));
    assert_eq!((&v["points"][2]["family"], &v["points"][2]["can_change"], &v["points"][2]["radios"][1]["now"]), (&json!("Access Networks"), &json!(false), &json!("149")));
    assert!(!v.to_string().contains(WIFI_PASSWORD) && !v.to_string().contains("Visitors"));
    assert_eq!((d.stand.count("GET v1/cloudsettings/ssid/details"), d.stand.count("GET v1/cloudsettings/guestssid")), (0, 0));
    let v = d.ok("wifi", json!({ "location": BOAT })).await;
    assert!(v["says"].as_str().unwrap().contains("no access point of its own"));
}

/// What shows a password, and what takes the Wi-Fi away: an AI is refused before anything goes out.
#[tokio::test]
async fn an_ai_sees_no_password_and_touches_no_network() {
    let d = Desk::on();
    let p = program(&d);
    d.stand.forget();
    for (op, a) in [
        ("wifi_net", json!({ "location": MAIN, "network": NET })), ("wifi_net", json!({ "location": MAIN })), ("wifi_net_change", json!({ "location": MAIN, "network": NET, "on": false })), ("wifi_net_new", json!({ "location": MAIN, "name": "X", "security": "OPEN", "bands": ["5"], "points": [WAP] })),
        ("wifi_net_delete", json!({ "location": MAIN, "network": NET_2 })), ("wifi_net_back", json!({ "location": MAIN })), ("wifi_apply", json!({ "location": MAIN })), ("wifi_share", json!({ "location": MAIN, "network": NET })), ("wifi_groups", json!({ "location": MAIN })), ("wifi_group_pause", json!({ "location": MAIN, "group": "group-1", "on": true })),
    ] {
        assert_eq!(p.run(KEY, op, a, Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_password_is_shown_to_a_person_and_written_nowhere() {
    let d = Desk::on();
    let v = d.ok("wifi_net", json!({ "location": MAIN, "network": NET })).await;
    assert_eq!((&v["password_secret"], &v["security"], v["on_points"].as_array().unwrap().len(), &v["on_points"][1]["name"], &v["vlan"]), (&json!(WIFI_PASSWORD), &json!("WPA2-PSK"), 2, &json!("Attic Access Point"), &json!(0)));
    let v = d.ok("wifi_net", json!({ "location": MAIN })).await;
    assert_eq!((&v["guests"][0]["name"], &v["guests"][0]["guest"], &v["kept"]), (&json!("Visitors"), &json!(true), &Value::Null));
    let (q, v) = typed_yes(&d, "wifi_net_change", json!({ "location": MAIN, "network": NET, "password_secret": NEW_PASSWORD })).await;
    assert_eq!((&v["done"], &last(&d)["password"]), (&json!(true), &json!(NEW_PASSWORD)));
    // Not in the question, not in the answer, not in any file. The old one lies where the sign-in lies.
    let all = format!("{q}{v}{}", files(d.dir.path()));
    assert!(!all.contains(WIFI_PASSWORD) && !all.contains(NEW_PASSWORD));
    assert!(d.drawer.text().contains(WIFI_PASSWORD));
    d.ok("sign_out", json!({})).await;
    assert!(!d.drawer.text().contains(WIFI_PASSWORD));
}

#[tokio::test(start_paused = true)]
async fn a_network_changes_waits_for_apply_and_goes_back() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "wifi_net_change", json!({ "location": MAIN, "network": NET, "name": "Lake House", "shown": false })).await;
    assert!(says(&q).contains("its name becomes \"Lake House\"; phones do not show it") && says(&q).contains("Nothing changes in the house yet"), "{q}");
    assert!(q["type"] == "Lake" && q["warnings"].to_string().contains("On it now: Phone."), "{q}");
    assert_eq!((&v["done"], &v["waits"]), (&json!(true), &json!(true)));
    // The whole network goes back over the second way, with what the program does not know in it.
    let b = last(&d);
    assert_eq!(d.changes(), [PUT_NET]);
    assert_eq!((&b["ssid"], &b["password"], &b["made up"], &b["devices"], &b["isPrimary"], &b["broadcastEnabled"], &b["mlo"], &b["locationId"]), (&json!("Lake House"), &json!(WIFI_PASSWORD), &json!(7), &json!([WAP, WAP_2]), &json!(true), &json!(false), &json!(false), &json!(MAIN)));

    typed_yes(&d, "wifi_radio", json!({ "location": MAIN, "device": WAP, "band": "2.4", "channel": 11 })).await;
    let v = d.ok("wifi", json!({ "location": MAIN })).await;
    assert_eq!(v["waiting"], json!(["the network \"Lake\" changes", "the channels or the power of \"Hall Access Point\" change"]));
    // Apply names all of it, and the house is typed.
    let (q, v) = typed_yes(&d, "wifi_apply", json!({ "location": MAIN })).await;
    assert!(says(&q).contains("the network \"Lake\" changes; the channels or the power of \"Hall Access Point\" change") && says(&q).contains("gone for about a minute") && q["type"] == "Main House", "{q}");
    assert_eq!((&v["done"], d.changes().last().unwrap().as_str()), (&json!(true), "POST v1/cloudsettings/ssid/push"));
    assert_eq!(d.ok("wifi_apply", json!({ "location": MAIN })).await["sent"], false);
    let v = d.ok("wifi", json!({ "location": MAIN, "again": true })).await;
    assert_eq!((&v["networks"][0]["name"], &v["can_go_back"]), (&json!("Lake House"), &json!(true)));

    let (q, v) = typed_yes(&d, "wifi_net_back", json!({ "location": MAIN })).await;
    assert!(says(&q).contains("its old name \"Lake\""), "{q}");
    assert_eq!((&v["done"], &last(&d)["ssid"], &last(&d)["broadcastEnabled"]), (&json!(true), &json!("Lake"), &json!(true)));
}

#[tokio::test(start_paused = true)]
async fn what_a_network_cannot_be_is_said_before() {
    let d = Desk::on();
    for (a, word) in [
        (json!({ "network": NET, "name": "Garage" }), "There is a network"), (json!({ "network": NET, "bands": ["2.4", "5", "6"] }), "On 6 GHz a network needs WPA3"), (json!({ "network": NET, "points": [WAP] }), "does not let an access point leave it"), (json!({ "network": NET, "points": [WAP, WAP_OLD, WAP_2] }), "only shows this make"),
        (json!({ "network": NET, "security": "WEP" }), "takes only: OPEN, WPA2-PSK, WPA3-SAE"), (json!({ "network": NET, "password_secret": "short" }), "8 to 63"), (json!({ "network": NET, "name": "123456789012345678901234567890123" }), "1 to 32"), (json!({ "network": NET, "vlan": 1 }), "2 to 4092"), (json!({ "network": NET, "points": [] }), "At least one access point"), (json!({ "network": "gone" , "on": true }), "does not have this network"), (json!({ "network": NET }), "Give what changes"),
    ] {
        let mut a = a;
        a["location"] = json!(MAIN);
        let e = d.err("wifi_net_change", a.clone()).await;
        assert!(e.message.contains(word), "{a}: {}", e.message);
    }
    // Settings the program does not know whole are not sent back.
    d.stand.change(|w| drop(w.wifi.open.get_mut(NET).unwrap()["currentSettingsAx"].as_object_mut().unwrap().remove("broadcastEnabled")));
    assert_eq!(d.err("wifi_net_change", json!({ "location": MAIN, "network": NET, "on": false })).await.status, 501);
    // While OvrC sends, or before it has taken the networks over, nothing goes out.
    for k in [("isPushInProgress", json!(true)), ("isImportInProgress", json!(true)), ("hasCompletedImport", json!(false))] {
        let d = Desk::on();
        d.stand.change(|w| w.wifi.state[k.0] = k.1.clone());
        for (op, a) in [("wifi_net_change", json!({ "location": MAIN, "network": NET_2, "on": false })), ("wifi_apply", json!({ "location": MAIN })), ("wifi_radio", json!({ "location": MAIN, "device": WAP, "band": "5", "channel": "36" }))] {
            assert_eq!(d.err(op, a).await.code, "conflict", "{op} {}", k.0);
        }
        assert!(d.changes().is_empty());
        assert!(d.ok("wifi", json!({ "location": MAIN })).await["why_not"].is_string());
    }
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_new_network_a_guest_network_and_one_less() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "wifi_net_new", json!({ "location": MAIN, "name": "Attic", "password_secret": NEW_PASSWORD, "security": "WPA3-SAE", "bands": ["6", "5"], "points": [WAP_2] })).await;
    assert!(says(&q).contains("with WPA3-SAE, on 5 GHz and 6 GHz, sent by \"Attic Access Point\"?") && !q.to_string().contains(NEW_PASSWORD), "{q}");
    let b = last(&d);
    assert_eq!((&v["done"], &b["interfaces"], &b["isC4SharedSSID"], b.get("isGuestNetwork"), &d.changes()[0]), (&json!(true), &json!(["5GHz", "6GHz"]), &json!(false), None, &"POST v2/cloudsettings/ssid/ax".to_string()));
    let guest = json!({ "gateway": "198.51.100.1", "mask": "255.255.255.0", "from": "198.51.100.10", "to": "198.51.100.99" });
    let a = json!({ "location": MAIN, "name": "Guests", "security": "OPEN", "bands": ["2.4"], "points": [WAP], "guest": guest });
    let (q, v) = typed_yes(&d, "wifi_net_new", a.clone()).await;
    assert!(says(&q).starts_with("Make the guest Wi-Fi network") && q["warnings"].to_string().contains("Without a password everybody"), "{q}");
    let b = last(&d);
    assert_eq!((&v["done"], &b["isGuestNetwork"], &b["endingIp"], &b["clientIsolation"], b.get("password")), (&json!(true), &json!(true), &json!("198.51.100.99"), &json!(true), None));
    for (k, x) in [("from", "198.51.100.1"), ("to", "192.0.2.4"), ("mask", "255.0.255.0"), ("gateway", "hello")] {
        let mut a = a.clone();
        a["guest"][k] = json!(x);
        assert_eq!(d.err("wifi_net_new", a).await.status, 400, "{k}");
    }
    assert!(d.err("wifi_net_new", json!({ "location": MAIN, "name": "B", "security": "WPA2-PSK", "bands": ["5"], "points": [WAP] })).await.message.contains("needs a password"));

    // The first network of a house stays. Another one goes at the next Apply, and can be made again as it was.
    assert!(d.err("wifi_net_delete", json!({ "location": MAIN, "network": NET })).await.message.contains("does not delete that one"));
    let (q, v) = typed_yes(&d, "wifi_net_delete", json!({ "location": MAIN, "network": NET_2 })).await;
    assert_eq!((&q["type"], &v["done"], last(&d)), (&json!("Garage"), &json!(true), json!({ "cloudSsidTemplateId": NET_2 })));
    typed_yes(&d, "wifi_apply", json!({ "location": MAIN })).await;
    let (_, v) = typed_yes(&d, "wifi_net_back", json!({ "location": MAIN })).await;
    let b = last(&d);
    assert_eq!((&v["done"], &b["ssid"], &b["password"], b.get("cloudSsidTemplateId")), (&json!(true), &json!("Garage"), &json!(WIFI_PASSWORD), None));
}

#[tokio::test(start_paused = true)]
async fn a_channel_and_the_power_of_one_radio() {
    let d = Desk::on();
    let (q, v) = typed_yes(&d, "wifi_radio", json!({ "location": MAIN, "device": WAP_2, "band": "6", "channel": 5, "power": 17 })).await;
    assert_eq!(says(&q), "Set the 6 GHz radio of \"Attic Access Point\" at Lake House, Main House to channel 5 instead of channel 37, and Medium instead of High? Nothing changes in the house yet. It waits until somebody presses Apply.");
    let b = last(&d);
    assert_eq!((&v["done"], &b["band6"]["channel"], &b["band6"]["psc"], &b["band5"]["dfs"], b["band24"].get("dfs"), &b["deviceId"], &b["enableLED"]), (&json!(true), &json!(5), &json!(true), &json!(false), None, &json!(WAP_2), &json!(true)));
    let (_, v) = typed_yes(&d, "wifi_radio_back", json!({ "location": MAIN, "device": WAP_2 })).await;
    assert_eq!((&v["done"], &last(&d)["band6"]["channel"], &last(&d)["band6"]["transmitPower"]), (&json!(true), &json!(37), &json!(23)));
    for (a, word) in [
        (json!({ "device": WAP, "band": "2.4", "channel": 3 }), "only these channels: Auto, 1, 6, 11"), (json!({ "device": WAP, "band": "2.4", "width": "40" }), "only these channels: Auto, 3"), (json!({ "device": WAP, "band": "2.4", "width": "80" }), "only these widths: 20 MHz, 40 MHz"), (json!({ "device": WAP, "band": "5", "power": 99 }), "only these powers"),
        (json!({ "device": WAP, "band": "6", "channel": 5 }), "no 6 GHz radio"), (json!({ "device": WAP_OLD, "band": "5", "channel": 36 }), "only shows this make"), (json!({ "device": WAP, "band": "7", "channel": 5 }), "2.4, 5 or 6"),
    ] {
        let mut a = a;
        a["location"] = json!(MAIN);
        let e = d.err("wifi_radio", a.clone()).await;
        assert!(e.message.contains(word), "{a}: {}", e.message);
    }
    // Any power between the ends is good where OvrC gives them.
    typed_yes(&d, "wifi_radio", json!({ "location": MAIN, "device": WAP, "band": "2.4", "power": 9 })).await;
    assert_eq!(last(&d)["band24"]["transmitPower"], 9);
}

#[tokio::test(start_paused = true)]
async fn best_channels_the_owners_app_and_a_group_that_pauses() {
    let d = Desk::on();
    let (_, v) = typed_yes(&d, "wifi_best", json!({ "location": MAIN })).await;
    assert_eq!((&v["done"], &v["runs"]), (&Value::Null, &json!(true)));
    assert_eq!(d.ok("wifi", json!({ "location": MAIN })).await["picking"], true);
    let (q, v) = typed_yes(&d, "wifi_share", json!({ "location": MAIN, "network": NET_2 })).await;
    assert!(q["warnings"].to_string().contains("sees the password"));
    assert_eq!((&v["done"], last(&d)), (&json!(true), json!({ "ssidId": NET_2, "locationId": MAIN, "deviceFamily": "AX" })));
    let v = d.ok("wifi_groups", json!({ "location": MAIN })).await;
    assert_eq!(v["groups"][0], json!({ "group": "group-1", "name": "Tablets", "paused": false, "devices": 2 }));
    let (q, v) = typed_yes(&d, "wifi_group_pause", json!({ "location": MAIN, "group": "group-1", "on": true })).await;
    assert_eq!((&v["done"], says(&q)), (&json!(true), "Pause the group \"Tablets\" of Lake House? Its 2 devices have no Wi-Fi until somebody lets them again."));
}
