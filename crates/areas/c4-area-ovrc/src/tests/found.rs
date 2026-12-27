//! What three checkers found in the night of Dec 24, each with the test that would have caught it.
use super::takeover::place;
use super::*;
use crate::store::{Best, Closed, Vault};
use std::time::Duration;

const SEARCH: &str = "PUT v1/devices/takeover";
const FINISH: &str = "PUT v1/locations/takeoverfinish";
const LAKE_EA1: fn() -> Value = || json!({ "device": EA1, "location": MAIN });

fn says(v: &Value) -> &str {
    v["says"].as_str().unwrap_or("")
}

// ------------------------------------------------------------------- an error is not a no

/// OvrC takes the search and answers with an error: the note stays, and the result can be used.
#[tokio::test(start_paused = true)]
async fn a_search_that_was_answered_with_an_error_is_not_forgotten() {
    for a in [Answer::Json(500, message(2500, "error communicating with device")), Answer::Json(500, message(2004, "")), Answer::Json(500, message(2000, "")), Answer::Json(429, json!({})), Answer::Json(500, message(7777, "")), Answer::Json(400, message(2500, "")), Answer::Json(404, message(404, ""))] {
        let d = Desk::on();
        let job = d.ready_job().await;
        d.stand.mask(SEARCH, a);
        let v = d.yes("takeover_start", json!({ "job": job })).await;
        assert_eq!((&v["sent"], &v["clear"], &v["done"]), (&json!(true), &json!(false), &json!(true)), "the read shows it: {v}");
        assert!(!v.to_string().contains("Nothing was changed"), "{v}");
        assert_eq!(d.until_over(&job).await["step"], "found");
        assert_eq!(d.yes("takeover_finish", json!({ "job": job, "location": HOUSE })).await["done"], true);
    }
    // And one that was not taken: nobody knows, so no second one at once.
    let d = Desk::on();
    let job = d.ready_job().await;
    d.stand.instead(SEARCH, Answer::Json(500, message(2500, "")), 1);
    let v = d.yes("takeover_start", json!({ "job": job })).await;
    assert!(v["done"].is_null() && says(&v).contains("It is not known whether it took"), "{v}");
    assert_eq!(d.err("takeover_start", json!({ "job": job })).await.code, "too_early");
    // What proves that nothing was done is still a no.
    for a in [Answer::Json(403, message(1060, "")), Answer::Json(400, message(3000, ""))] {
        let d = Desk::on();
        let job = d.ready_job().await;
        d.stand.instead(SEARCH, a, 1);
        let q = d.question("takeover_start", json!({ "job": job })).await;
        assert!(d.says(&q).await.is_err());
        assert_eq!(d.ok("takeover_state", json!({ "job": job })).await["step"], "ready");
    }
}

#[tokio::test(start_paused = true)]
async fn a_finish_that_was_answered_with_an_error_keeps_every_guard() {
    // Taken, and the house is there at once.
    let d = Desk::on();
    let job = d.searched().await;
    d.stand.mask(FINISH, Answer::Json(500, message(2500, "")));
    let v = d.yes("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    assert_eq!((&v["done"], &v["house"]["id"]), (&json!(true), &json!(HOUSE)), "{v}");
    assert_eq!(d.ok("takeover_state", json!({ "job": job })).await["step"], "finished");
    // The house is not there yet: no second finish, and nothing of the temporary things is deleted.
    let d = Desk::on();
    let job = d.searched().await;
    d.stand.instead(FINISH, Answer::Json(500, message(2500, "")), 1);
    let v = d.yes("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    assert!(v["done"] == false && says(&v).contains("It is not known whether it took") && !v.to_string().contains("Nothing was changed"), "{v}");
    assert_eq!(d.ok("takeover_state", json!({ "job": job })).await["step"], "finishing");
    assert_eq!(d.err("takeover_finish", json!({ "job": job, "location": HOUSE })).await.code, "too_early");
    d.yes("takeover_cleanup", json!({ "job": job, "do": "device" })).await;
    for (op, a) in [("takeover_cleanup", json!({ "job": job, "do": "location" })), ("location_delete", json!({ "location": NEW_LOCATION })), ("customer_delete", json!({ "customer": NEW_CUSTOMER }))] {
        assert_eq!(d.err(op, a).await.code, "not_proven", "{op}");
    }
    assert_eq!(d.stand.count(FINISH), 1);
    assert!(d.stand.asked().iter().all(|a| a.method != "DELETE"));
}

// ------------------------------------------------------------------- the house of another dealer

/// Every change there is, tried at a customer whom another dealer only shares.
#[tokio::test(start_paused = true)]
async fn nothing_is_changed_at_a_customer_of_another_dealer() {
    let d = Desk::on();
    let job = d.ready_job().await;
    d.stand.change(|w| {
        w.controller["registered"] = json!(true);
        w.account = json!({ "accountName": "Lake House", "commonName": EA1_NAME, "hasRegisteredController": true, "inviteStatus": "NOT_SENT", "projectType": "C4" });
        w.needs.insert(MAIN.into(), need("LINK_LOCATION_TO_ACCOUNT", json!({})));
        w.control4 = vec![json!({ "externalAccountId": "made-up-1", "accountName": "Lake House", "projectType": "C4", "locationId": MAIN, "requiredAction": need("LINK_ACCOUNT_TO_LOCATION", json!({})) })];
        for c in w.customers.as_array_mut().unwrap() {
            c["isSharedIn"] = json!(true);
        }
    });
    d.ctx.invalidate("");
    d.stand.forget();
    let all = [
        ("takeover_use", json!({ "location": HOME })), ("takeover_start", json!({ "job": job })), ("takeover_finish", json!({ "job": job, "location": HOUSE })), ("takeover_cleanup", json!({ "job": job, "do": "device" })), ("takeover_cleanup", json!({ "job": job, "do": "location" })),
        ("location_new", json!({ "customer": LAKE, "place": place("Garage") })), ("location_scan", json!({ "location": MAIN })), ("location_delete", json!({ "location": HOME })), ("customer_delete", json!({ "customer": MAPLE })),
        ("device_move", json!({ "device": SWITCH })), ("device_move", json!({ "device": SWITCH, "location": HOME })), ("hub_claim", json!({ "mac": FREE_MAC, "location": MAIN, "number": FREE_NUMBER })),
        ("pending_accept", json!({ "who": WAITING, "customer": LAKE })), ("account_resolve", json!({ "location": MAIN, "type": "LINK_LOCATION_TO_ACCOUNT" })), ("account_resolve", json!({ "account": "made-up-1", "type": "LINK_ACCOUNT_TO_LOCATION" })),
        ("unregister", LAKE_EA1()), ("register_new", LAKE_EA1()), ("account_move", json!({ "device": EA1, "location": MAIN, "account": OTHER })), ("director_on", LAKE_EA1()),
        ("customer_change", json!({ "customer": LAKE, "phone": "555-0177" })), ("location_change", json!({ "location": MAIN, "place": { "name": "Big House" } })),
        ("handoff_send", json!({ "location": MAIN, "email": "owner@example.invalid" })), ("handoff_cancel", json!({ "location": MAIN })),
        ("device_change", json!({ "device": SWITCH, "name": "X" })), ("device_room", json!({ "location": MAIN, "devices": [SWITCH], "room": "room-2" })), ("device_bell", json!({ "devices": [SWITCH], "on": false })),
        ("house_bell", json!({ "customer": LAKE, "on": false })), ("house_bell", json!({ "location": MAIN, "on": false })), ("device_web", json!({ "device": SWITCH })), ("device_forget", json!({ "device": SWITCH })),
        ("outlet_change", json!({ "device": WATTBOX, "outlet": 1, "name": "A" })), ("outlets_back", json!({ "device": WATTBOX })), ("port_change", json!({ "device": SWITCH, "port": "lan-6", "name": "X" })), ("port_restart", json!({ "device": SWITCH, "port": "lan-6" })),
        ("names_write", json!({ "device": SWITCH, "names": [{ "at": "lan-6", "name": "X" }] })), ("ports_back", json!({ "device": SWITCH })), ("line_test", json!({ "location": MAIN, "do": "speed" })), ("hub_log", json!({ "location": MAIN })), ("map_look", json!({ "location": MAIN })),
        ("port_power", json!({ "device": SWITCH, "port": "lan-6", "on": false })), ("reserve", json!({ "location": MAIN, "mac": "000FFF000008" })), ("reserve", json!({ "device": ROUTER, "mac": "000FFF000001", "remove": true })), ("reservations_back", json!({ "device": ROUTER })),
        ("hub_watch", json!({ "location": MAIN, "port": 81, "name": "X" })), ("auto_claim", json!({ "location": MAIN, "on": false })), ("filter_change", json!({ "location": MAIN, "on": true })),
        // Those for a person only, too.
        ("update_start", json!({ "device": SWITCH })), ("update_stop", json!({ "device": SWITCH })), ("os_update", json!({ "device": EA1 })), ("os_stop", json!({ "device": EA1 })), ("network_back", json!({ "device": ROUTER, "what": "firewall" })),
        ("range_change", json!({ "device": ROUTER, "network": "1" })), ("vlan_change", json!({ "device": ROUTER, "vlan": 20, "name": "X" })), ("firewall_change", json!({ "device": ROUTER, "what": "blockWAN", "on": false })), ("forward_change", json!({ "device": ROUTER, "do": "off", "name": "Game", "port": 3074 })),
        ("internet_change", json!({ "device": ROUTER, "dhcp": true })), ("auto_restart", json!({ "device": ROUTER, "on": true })), ("address_change", json!({ "device": SWITCH, "dhcp": true })), ("hub_clock", json!({ "location": MAIN, "what": "search", "every": 3600 })),
        ("outlets_restart", json!({ "device": WATTBOX, "outlets": [1, 5] })), ("battery_alarm", json!({ "device": WATTBOX, "muted": true })), ("voltage_range", json!({ "device": WATTBOX, "range": "wide" })), ("local_control", json!({ "device": WATTBOX, "what": "telnet", "on": false })),
        ("sensor_change", json!({ "device": WATTBOX, "sensor": 1, "name": "X" })), ("button_name", json!({ "device": WATTBOX, "button": "button1", "name": "X" })), ("self_restart", json!({ "device": WATTBOX, "on": true })), ("timer_set", json!({ "device": WATTBOX, "timer": 1, "on": false })), ("button_press", json!({ "device": WATTBOX, "button": "button1" })),
        ("wifi_radio", json!({ "location": MAIN, "device": WAP, "band": "5", "channel": 36 })), ("wifi_radio_back", json!({ "location": MAIN, "device": WAP })), ("wifi_best", json!({ "location": MAIN })),
        ("wifi_net_change", json!({ "location": MAIN, "network": NET, "on": false })), ("wifi_net_new", json!({ "location": MAIN, "name": "X", "security": "OPEN", "bands": ["5"], "points": [WAP] })), ("wifi_net_delete", json!({ "location": MAIN, "network": NET_2 })), ("wifi_apply", json!({ "location": MAIN })), ("wifi_share", json!({ "location": MAIN, "network": NET })), ("wifi_group_pause", json!({ "location": MAIN, "group": "group-1", "on": true })),
        ("routine_add", json!({ "device": EA1, "file": "x" })), ("routine_change", json!({ "device": EA1, "routine": "4", "on": false })), ("routine_set", json!({ "device": EA1, "routine": "4", "object": 11, "value": "1000" })), ("routine_delete", json!({ "device": EA1, "routine": "4" })),
        ("cec_set", json!({ "device": EA1, "on": true })), ("program_set", json!({ "device": EA1, "program": "broker", "on": true })), ("director_stop", json!({ "device": EA1, "program": "Director" })), ("program_log_level", json!({ "device": EA1, "program": "Director", "level": "debug" })),
        ("controller_check_in", json!({ "device": EA1 })), ("controller_sync", json!({ "device": EA1 })), ("controller_logs", json!({ "device": EA1 })), ("controller_command", json!({ "device": EA1, "command": "df" })),
        ("cloud_backup_now", json!({ "location": MAIN })), ("cloud_backup_clock", json!({ "location": MAIN, "on": false })), ("cloud_backup_restore", json!({ "location": MAIN, "backup": "backup-1" })),
        ("room_add", json!({ "location": MAIN, "name": "X" })), ("room_rename", json!({ "location": MAIN, "room": "room-2", "name": "X" })), ("room_delete", json!({ "location": MAIN, "room": "room-2" })), ("rooms_take", json!({ "location": MAIN })),
        ("camera_set", json!({ "device": CAMERA, "page": "picture", "set": { "brightness": 1 } })), ("camera_picture_reset", json!({ "device": CAMERA })), ("camera_move", json!({ "device": CAMERA, "to": "Up" })), ("camera_do", json!({ "device": CAMERA, "what": "row_go" })), ("camera_siren", json!({ "device": CAMERA, "on": true })),
        ("camera_name", json!({ "device": CAMERA, "channel": 1, "name": "X" })), ("recorder_erase", json!({ "device": CAMERA })), ("bridge_area", json!({ "device": CAMERA, "stream": 0, "area": 0, "set": { "people": true } })), ("cameras_hand_over", json!({ "location": MAIN })), ("cameras_ask_access", json!({ "location": MAIN, "how_long": "24h" })),
        ("av_set", json!({ "device": AMP, "page": "zones", "item": "0", "key": "gain", "value": -10 })), ("av_do", json!({ "device": AMP, "page": "scenes", "item": "0", "do": "run" })), ("av_delete", json!({ "device": AMP, "page": "scenes", "item": "0", "do": "delete" })), ("av_wall_new", json!({ "device": AMP, "name": "X", "tvs": [21, 22], "wide": 2, "high": 1 })),
        ("av_profile_new", json!({ "device": AMP, "name": "X", "from": "51" })), ("av_message_new", json!({ "device": AMP, "name": "X", "file": 5, "zones": [0] })), ("av_sound_new", json!({ "device": AMP, "file": "/x.wav" })), ("av_sign_in_set", json!({ "device": AMP, "user": "x", "password_secret": "x" })), ("av_key_set", json!({ "device": AMP, "key_secret": "x" })),
        ("client_buttons", json!({ "customer": LAKE, "on": false })), ("client_invite", json!({ "customer": LAKE, "email": "x@example.invalid", "all": true })), ("client_reach", json!({ "customer": LAKE, "person": APP_PERSON, "all": true })), ("client_delete", json!({ "customer": LAKE, "person": APP_PERSON })), ("customer_data", json!({ "customer": LAKE })),
        ("button_new", json!({ "location": MAIN, "name": "X", "steps": [{ "device": WATTBOX, "do": "REBOOT_OUTLET", "outlets": [1] }] })), ("button_change", json!({ "location": MAIN, "button": BUTTON, "name": "X", "steps": [{ "device": WATTBOX, "do": "REBOOT_OUTLET", "outlets": [1] }] })), ("button_place", json!({ "location": MAIN, "button": BUTTON, "place": 1 })),
        ("button_delete", json!({ "location": MAIN, "button": BUTTON })), ("button_run", json!({ "location": MAIN, "button": BUTTON })), ("plan_new", json!({ "location": MAIN })), ("plan_mail_again", json!({ "location": MAIN })), ("plan_four", json!({ "location": MAIN })),
        ("house_link_set", json!({ "location": MAIN, "name": "X", "url": "https://example.invalid" })), ("house_link_delete", json!({ "location": MAIN, "link": "link-1" })), ("bulb_flash", json!({ "location": MAIN, "group": "bulbs-1" })), ("lynk_set", json!({ "device": AMP, "port": 81 })), ("lutron_remote", json!({ "device": AMP })),
    ];
    for (op, a) in &all {
        let e = d.err(op, a.clone()).await;
        assert_eq!(e.code, "shared", "{op}: {e:?}");
        assert!(e.message.contains("another dealer") && e.message.ends_with("Nothing was sent."), "{op}: {}", e.message);
    }
    // Every op that puts a question is in the list, but the ones that are not about a customer he has, the two on one device, and what puts back a change that was refused already.
    let free = ["restart", "outlet_set", "takeover_forget", "customer_new", "pending_deny", "notices_seen", "camera_back", "av_back", "my_settings_set", "banner_seen"];
    for o in OPS.iter().filter(|o| o.write && !o.person && !free.contains(&o.name)) {
        assert!(all.iter().any(|a| a.0 == o.name), "{} is not tried", o.name);
    }
    // Registering is a person's own op and has its own way.
    let c = d.ok("register_check", json!({ "device": EA1, "location": MAIN, "account": ACCOUNT })).await;
    assert!(c["can"] == false && c["yes"].is_null() && c["why_not"].as_str().unwrap().contains("another dealer"), "{c}");
    assert_eq!(d.err("register", json!({ "device": EA1, "location": MAIN, "account": ACCOUNT, "yes": "x" })).await.status, 409);
    assert_eq!(d.ok("handoff_state", json!({ "location": MAIN })).await["can"], json!([]));
    assert_eq!(d.ok("customers", json!({})).await["customers"][0]["shared"], true);
    assert!(d.changes().is_empty(), "{:?}", d.changes());
}

/// He is shared only since the question.
#[tokio::test(start_paused = true)]
async fn a_customer_that_became_shared_meanwhile() {
    let d = Desk::on();
    let q = d.question("device_move", json!({ "device": SWITCH })).await;
    d.stand.change(|w| w.customers[0]["isSharedIn"] = json!(true));
    assert_eq!(d.says(&q).await.unwrap_err().code, "shared");
    assert!(d.changes().is_empty());
}

// ------------------------------------------------------------------- as OvrC's page has it

#[tokio::test(start_paused = true)]
async fn a_mac_address_goes_out_with_colons() {
    assert_eq!(crate::wire::colons("000FFF000031"), "00:0F:FF:00:00:31");
    let d = Desk::on();
    d.stand.change(|w| w.button = true);
    d.ok("hub_find", json!({ "mac": "000fff000034", "location": HOME })).await;
    d.ok("hub_button", json!({ "mac": "00-0f-ff-00-00-34", "attempt": ATTEMPT })).await;
    d.yes("hub_claim", json!({ "mac": "000FFF000034", "location": HOME, "attempt": ATTEMPT })).await;
    d.yes("hub_claim", json!({ "mac": "000FFF000032", "location": HOME, "number": FREE_NUMBER })).await;
    let sent: Vec<String> = d.stand.asked().iter().filter(|a| a.path.contains("macAddress") || a.body["macAddress"].is_string()).map(|a| format!("{}{}", a.path, a.body["macAddress"].as_str().unwrap_or("")).replace("%3A", ":")).collect();
    assert_eq!(sent.len(), 6, "{sent:?}");
    assert!(sent.iter().all(|s| s.contains("00:0F:FF:00:00:3")), "{sent:?}");
}

#[tokio::test(start_paused = true)]
async fn only_location_mapped_is_good() {
    for (state, ok, word) in [
        ("LOCATION_MAPPED", json!(true), "tied together."), ("ACCOUNT_MAPPED", json!(false), "another location"), ("NO_CONTROL4_ACCOUNT", json!(false), "cannot find"), ("DEALER_MISMATCH", json!(false), "another dealer"),
        ("UNSUPPORTED_DIRECTOR", json!(false), "does not work with"), ("ELIGIBLE", json!(false), "not tied together yet"), ("DIRECTOR_OFFLINE", Value::Null, "offline"), ("SMOKE", Value::Null, "new to the program"),
    ] {
        let d = Desk::on();
        d.stand.change(|w| drop(w.states.insert(MAIN.into(), json!(state))));
        let v = d.ok("account_needs", json!({ "location": MAIN })).await;
        assert_eq!((&v["tied"], &v["tied_ok"]), (&json!(state), &ok));
        assert!(v["tied_says"].as_str().unwrap().contains(word), "{state}: {v}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_inventory_is_read_as_the_page_reads_it() {
    let d = Desk::on();
    let v = d.ok("inventory", json!({})).await;
    assert_eq!((&v["devices"][0]["name"], &v["devices"][0]["brand"], &v["devices"][0]["pro"], &v["more"]), (&json!("OvrC-300"), &json!("Example"), &Value::Null, &json!(false)));
    let asked = d.stand.asked().into_iter().find(|a| a.path.contains("inventory")).unwrap().path;
    assert!(asked.contains("offset=0") && asked.contains("limit=1000") && asked.contains("sort=name"), "{asked}");
    // A list that is not whole does not prove that something is not in it.
    d.stand.instead("GET v1/devices/inventory", Answer::Json(200, json!({ "items": [], "totalCount": 3 })), 9);
    assert_eq!(d.ok("inventory", json!({})).await["more"], true);
    let v = d.yes("device_move", json!({ "device": SWITCH })).await;
    assert_eq!(v["done"], Value::Null, "{v}");
}

#[tokio::test(start_paused = true)]
async fn a_device_that_ovrc_keeps_where_it_is() {
    let d = Desk::on();
    let mut v = json!({ "deviceId": HUB, "claimInfo": [{ "type": "inventory", "deviceId": HUB, "deviceName": "OvrC-300", "canTransfer": false, "canTransferDisabledDescription": "Made-up reason" }] });
    v["message"] = message(2000, "device is claimed")["message"].clone();
    d.stand.instead("GET v3/devices/find", Answer::Json(409, v), 2);
    let f = d.ok("hub_find", json!({ "mac": HUB_MAC, "location": HOME })).await;
    assert!(f["can_move"] == false && f["why_not"].as_str().unwrap().contains("Made-up reason") && says(&f).contains("Made-up reason"), "{f}");
    let e = d.err("hub_claim", json!({ "mac": HUB_MAC, "location": HOME })).await;
    assert!(e.code == "cannot_move" && detail(&e)["found"]["why_not"].as_str().unwrap().contains("Made-up reason") && !e.message.contains("Made-up"), "OvrC's words stand in detail, the message goes into the log: {e:?}");
    assert!(d.changes().is_empty());
}

/// Whose a device is comes inside of an error. Its status is no word about what the account may do.
#[tokio::test(start_paused = true)]
async fn a_403_with_the_answer_in_it_does_not_block_the_next_step() {
    let d = Desk::on();
    let mut v = json!({ "claimInfo": [{ "type": "inventory", "deviceId": HUB, "deviceName": "OvrC-300", "canTransfer": true }] });
    v["message"] = message(1060, "device is claimed")["message"].clone();
    d.stand.instead("GET v3/devices/find", Answer::Json(403, v), 9);
    let a = json!({ "mac": HUB_MAC, "location": HOME });
    assert_eq!(d.ok("hub_find", a.clone()).await["whose"], "inventory");
    assert_eq!(d.yes("hub_claim", a).await["done"], true);
}

#[tokio::test(start_paused = true)]
async fn a_hub_is_no_controller() {
    let d = Desk::on();
    for (mac, is) in [(FREE_MAC, json!(false)), (EA5_MAC, json!(true)), (HUB_MAC, Value::Null)] {
        assert_eq!(d.ok("hub_find", json!({ "mac": mac })).await["controller"], is, "{mac}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_change_is_said_the_way_a_person_says_it() {
    let d = Desk::on();
    d.stand.change(|w| w.customers[0]["businessName"] = json!(""));
    let q = d.question("customer_change", json!({ "customer": LAKE, "phone": "", "business": "Lake & Co", "email": "new@example.invalid" })).await;
    for w in ["Business: \"Lake & Co\".", "Phone: \"555-0100\" is taken away.", "Email: \"owner@example.invalid\" becomes \"new@example.invalid\"."] {
        assert!(says(&q).contains(w), "{w}: {q}");
    }
    assert!(says(&d.question("pending_deny", json!({ "who": WAITING })).await).starts_with("Decline Cedar Court?"));
}

/// The last Pro device of a house that stays is worth a warning. A controller is not there for that.
#[tokio::test(start_paused = true)]
async fn the_last_pro_device_of_a_house() {
    let d = Desk::on();
    d.yes("device_move", json!({ "device": HUB, "location": HOME })).await;
    assert!(d.question("device_move", json!({ "device": HUB })).await["warnings"].to_string().contains("no other Pro device"));
    d.yes("device_move", json!({ "device": HUB })).await;
    d.yes("device_move", json!({ "device": EA1, "location": HOME })).await;
    assert_eq!(d.question("device_move", json!({ "device": EA1 })).await["warnings"], json!([]));
}

/// What OvrC's record does not say is asked for, and never sent back as a no.
#[tokio::test(start_paused = true)]
async fn a_field_that_is_missing_in_the_record_is_not_made_up() {
    let job = json!({ "location": MAIN, "place": { "job_code": "J-9" } });
    for (gone, field, give) in [("hasNotificationsEnabled", "notify", json!(true)), ("rescom", "commercial", json!(true))] {
        let d = Desk::on();
        d.stand.change(|w| drop(w.places.get_mut(MAIN).unwrap().as_object_mut().unwrap().remove(gone)));
        assert!(d.ok("location_details", json!({ "location": MAIN })).await["place"][field].is_null());
        let e = d.err("location_change", job.clone()).await;
        assert_eq!((e.code.as_str(), &detail(&e)["missing"]), ("needs_more", &json!(field)), "{e:?}");
        assert!(d.changes().is_empty());
        let mut a = job.clone();
        a["place"][field] = give;
        assert_eq!(d.yes("location_change", a).await["done"], true);
    }
    // The ones the page only leaves out: they are not in the call either.
    let d = Desk::on();
    d.stand.change(|w| {
        let r = w.places.get_mut(MAIN).unwrap().as_object_mut().unwrap();
        for k in ["postalCodeOnly", "geometry", "ispName"] {
            r.remove(k);
        }
    });
    assert_eq!(d.yes("location_change", job).await["done"], true);
    let b = d.body("PUT v2/locations");
    assert!(["postalCodeOnly", "geometry", "ispName"].iter().all(|k| b.get(*k).is_none()) && b["notifyMe"] == true && b["rescom"] == "residential", "{b}");
}

#[tokio::test(start_paused = true)]
async fn a_new_place_without_a_point_says_so_as_the_page_does() {
    let d = Desk::on();
    let mut p = place("Home");
    (p["lat"], p["lng"]) = (Value::Null, Value::Null);
    d.yes("customer_new", json!({ "first": "Takeover", "last": "Example", "temporary": true, "place": p })).await;
    assert_eq!(d.body("POST v3/customers")["location"]["geometry"], json!({ "lat": 0.0, "lng": 0.0 }));
    let v = d.ok("location_details", json!({ "location": NEW_LOCATION })).await;
    assert_eq!((&v["missing"], &v["place"]["lat"]), (&json!(["map"]), &Value::Null), "0, 0 is no place");
    assert!(v["map_link"].as_str().unwrap().contains("9+Example+Street"));
    p["name"] = json!("Garage");
    // Only what is missing is named.
    let q = d.question("location_new", json!({ "customer": MAPLE, "place": p })).await;
    assert_eq!(q["warnings"], json!(["Missing: the place on the map. Registering a Control4 controller there needs that."]));
    d.yes("location_new", json!({ "customer": MAPLE, "place": p })).await;
    assert_eq!(d.body("POST v3/locations")["geometry"], json!({ "lat": 0.0, "lng": 0.0 }));
}

#[tokio::test(start_paused = true)]
async fn the_time_zones_are_in_hours_and_west_first() {
    let v = Desk::on().ok("timezones", json!({})).await;
    let all: Vec<f64> = v["timezones"].as_array().unwrap().iter().map(|z| z["offset"].as_f64().unwrap()).collect();
    assert_eq!(all, [-8.0, -7.0, -6.0]);
}

#[tokio::test(start_paused = true)]
async fn names_are_as_long_as_ovrcs_page_lets_them_be() {
    let d = Desk::on();
    let claim = |n: usize| json!({ "mac": FREE_MAC, "location": HOME, "number": FREE_NUMBER, "name": "x".repeat(n) });
    assert_eq!(d.err("hub_claim", claim(32)).await.status, 400);
    d.question("hub_claim", claim(31)).await;
    let shown = |n: usize| json!({ "first": "A", "last": "B", "display": "x".repeat(n), "place": place("Home") });
    assert_eq!(d.err("customer_new", shown(41)).await.status, 400);
    d.question("customer_new", shown(40)).await;
    // Put together out of two names that are fine alone.
    assert_eq!(d.err("customer_new", json!({ "first": "x".repeat(30), "last": "y".repeat(30), "place": place("Home") })).await.status, 400);
    assert_eq!(d.err("pending_accept", json!({ "who": WAITING, "display": "x".repeat(41) })).await.status, 400);
}

#[tokio::test(start_paused = true)]
async fn the_reason_why_it_is_not_ready_is_said() {
    let d = Desk::on();
    for (reason, own, word) in [("not_registered", Value::Null, "Register it first"), ("firmware_restricted", json!("Made-up words"), "Made-up words"), ("no_project", Value::Null, "no project"), ("smoke", Value::Null, "smoke")] {
        d.stand.change(|w| w.hand_off = json!({ "readyForHandoff": false, "inviteStatus": "NOT_SENT", "data": { "readyForHandoff": false, "inviteStatus": "NOT_SENT", "reason": reason, "message": own } }));
        let v = d.ok("handoff_state", json!({ "location": MAIN })).await;
        assert!(v["reason"] == reason && says(&v).contains(word), "{v}");
        let e = d.err("handoff_send", json!({ "location": MAIN, "email": "owner@example.invalid" })).await;
        assert!(detail(&e)["says"].as_str().unwrap().contains(word) && !e.message.contains("Made-up words"), "{e:?}");
    }
    // The address he gave once is there to be filled in, and where an open invitation went.
    assert_eq!(d.ok("handoff_state", json!({ "location": MAIN })).await["customer_email"], "owner@example.invalid");
    d.stand.change(|w| (w.hand_off, w.account["inviteInfo"]) = (json!({ "inviteStatus": "PENDING" }), json!({ "invitedEmail": "new@example.invalid" })));
    d.ctx.invalidate("");
    assert_eq!(d.ok("handoff_state", json!({ "location": MAIN })).await["email"], "new@example.invalid");
}

#[tokio::test(start_paused = true)]
async fn linking_an_account_names_the_location() {
    let d = Desk::on();
    let row = |id: &str, data: Value| json!({ "externalAccountId": id, "accountName": "Lake House", "projectType": "C4", "requiredAction": need("LINK_ACCOUNT_TO_LOCATION", data) });
    d.stand.change(|w| w.control4 = vec![row("made-up-1", json!({ "customerName": "Lake House", "locationName": "Main House" })), row("made-up-2", json!({}))]);
    let q = d.question("account_resolve", json!({ "account": "made-up-1", "type": "LINK_ACCOUNT_TO_LOCATION" })).await;
    assert!(says(&q).contains("to the location Lake House, Main House?"), "{q}");
    let q = d.question("account_resolve", json!({ "account": "made-up-2", "type": "LINK_ACCOUNT_TO_LOCATION" })).await;
    assert!(q["warnings"].to_string().contains("does not say which location"), "{q}");
}

// ------------------------------------------------------------------- what a search leaves behind

#[tokio::test(start_paused = true)]
async fn a_search_that_moves_the_gear_by_itself_is_seen() {
    let d = Desk::on();
    d.stand.change(|w| w.old_way = true);
    let job = d.searched().await;
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!((&s["step"], s["moved"].as_array().unwrap().len(), &s["house"]["id"], &s["house"]["temporary"]), (&json!("moved"), 5, &json!(NEW_LOCATION), &json!(true)), "{s}");
    assert!(says(&s).contains("5 devices") && says(&s).contains("nothing to choose"));
    assert_eq!(d.ok("takeover_state", json!({})).await["jobs"][0]["waits"], false);
    // It is the house now: tidying up does not take it away.
    d.yes("takeover_cleanup", json!({ "job": job, "do": "device" })).await;
    assert_eq!(d.err("takeover_cleanup", json!({ "job": job, "do": "location" })).await.code, "not_empty");
    // Nothing came: then it is as before.
    let d = Desk::on();
    d.stand.change(|w| w.found = json!({ "locations": [], "deviceTotal": 0 }));
    let job = d.searched().await;
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!((&s["step"], &s["moved"]), (&json!("nothing"), &json!([])));
}

#[tokio::test(start_paused = true)]
async fn a_house_under_a_new_number_is_known_by_its_name() {
    let d = Desk::on();
    d.stand.change(|w| w.new_number = true);
    let job = d.searched().await;
    let v = d.yes("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    let id = v["house"]["id"].as_str().unwrap().to_string();
    assert!(v["done"] == true && id != HOUSE && v["devices"] == 20, "{v}");
    assert_eq!(d.ok("takeover_state", json!({ "job": job })).await["step"], "finished");
    // It is never asked for again, and never deleted.
    assert_eq!(d.ok("takeover_finish", json!({ "job": job, "location": HOUSE })).await["sent"], false);
    assert_eq!(d.err("location_delete", json!({ "location": id })).await.code, "taken_over");
    assert_eq!(d.stand.count(FINISH), 1);
    // Another name: it is shown, and it proves nothing.
    let d = Desk::on();
    let job = d.searched().await;
    d.stand.instead(FINISH, Answer::Json(200, json!({})), 1);
    d.yes("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    d.yes("location_new", json!({ "customer": MAPLE, "place": place("Something else") })).await;
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!((&s["step"], &s["arrived"][0]["name"]), (&json!("finishing"), &json!("Something else")), "{s}");
    d.yes("takeover_cleanup", json!({ "job": job, "do": "device" })).await;
    assert_eq!(d.err("takeover_cleanup", json!({ "job": job, "do": "location" })).await.code, "not_proven");
}

/// It is online. Where, only a person knows.
#[tokio::test(start_paused = true)]
async fn online_is_not_at_the_house() {
    let d = Desk::on();
    let job = d.ready_job().await;
    for op in ["takeover_state", "takeover_ready"] {
        let v = d.ok(op, json!({ "job": job })).await;
        assert!(says(&v).contains("Is it plugged in at the customer's house now?"), "{v}");
        assert!(v["online_at"]["public"].is_string() && v["online_at"]["lan"].is_string() && v["network"].as_str().unwrap().contains("198.51.100.7"), "{v}");
    }
    let q = d.question("takeover_start", json!({ "job": job })).await;
    assert!(q["warnings"][0].as_str().unwrap().contains("198.51.100.7"), "{q}");
}

#[tokio::test(start_paused = true)]
async fn looking_once_more_only_where_something_can_look() {
    for on in [true, false] {
        let d = Desk::on();
        let job = d.searched().await;
        d.yes("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
        if on {
            d.yes("device_move", json!({ "device": HUB, "location": HOUSE })).await;
        }
        assert_eq!(d.ok("takeover_state", json!({ "job": job })).await["tidy"]["can_scan"], on);
        if !on {
            let e = d.err("takeover_cleanup", json!({ "job": job, "do": "scan" })).await;
            assert!(e.message.contains("You can leave this step out"), "{}", e.message);
        }
    }
}

// ------------------------------------------------------------------- what a question has to say

#[tokio::test(start_paused = true)]
async fn a_question_names_everything_that_goes_along() {
    let d = Desk::on();
    let mut p = place("Oak House");
    (p["notify"], p["job_code"]) = (json!(true), json!("J-5"));
    let q = d.question("customer_new", json!({ "first": "Oak", "last": "Hill", "email": "oak@example.invalid", "phone": "555-0133", "business": "Oak & Co", "place": p })).await;
    for w in ["oak@example.invalid", "555-0133", "Oak & Co", "9 Example Street", "Example", "00000", "United States", "America/Chicago", "J-5", "notifications to you: on"] {
        assert!(says(&q).contains(w), "{w}: {q}");
    }
    assert!(q["warnings"].to_string().contains("mail to oak@example.invalid"));
    let q = d.question("location_new", json!({ "customer": LAKE, "place": p })).await;
    assert!(says(&q).contains("9 Example Street") && says(&q).contains("America/Chicago") && says(&q).contains("notifications to you: on"), "{q}");
    let q = d.question("pending_accept", json!({ "who": WAITING, "notify": true })).await;
    assert!(says(&q).contains("notifications to you about him: on"), "{q}");
}

/// The first time is said once, with what to do when it does not work, and not after it worked.
#[tokio::test(start_paused = true)]
async fn the_first_time_says_what_to_do_then() {
    let d = Desk::on();
    let job = d.ready_job().await;
    let q = d.question("takeover_start", json!({ "job": job })).await;
    let w = q["warnings"].to_string();
    assert!(w.matches("First time from this program").count() == 1 && w.contains("OvrC's own site") && !w.contains("Nobody has"), "{w}");
    d.says(&q).await.unwrap();
    d.until_over(&job).await;
    assert!(!d.question("takeover_start", json!({ "job": job })).await["warnings"].to_string().contains("First time"));
}

#[test]
fn a_call_counts_as_worked_whatever_kind_of_yes_came() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("first-use.json");
    let way = crate::way::Way::real();
    for (had, is) in [("POST v3/customers 201", true), ("POST v3/customers 200", true), ("POST v3/customers 500", false), ("POST v3/customers no answer", false), ("POST v3/locations 200", false)] {
        std::fs::write(&file, json!({ had: [] }).to_string()).unwrap();
        way.remember_in(file.clone());
        assert_eq!(way.worked("POST", "v3/customers"), is, "{had}");
    }
}

// ------------------------------------------------------------------- deleting

#[tokio::test(start_paused = true)]
async fn only_a_clear_no_makes_a_location_empty() {
    let made = || async {
        let d = Desk::on();
        d.yes("location_new", json!({ "customer": MAPLE, "place": place("Garage") })).await;
        d
    };
    let l = json!({ "location": NEW_LOCATION });
    for account in [json!({ "account": {} }), json!({ "account": { "accountName": "x" } }), json!({ "account": { "hasRegisteredController": "true" } }), json!({ "account": { "hasRegisteredController": null } }), json!({}), json!({ "account": "x" })] {
        let d = made().await;
        d.stand.instead("GET v2/accounts/automation", Answer::Json(200, account.clone()), 1);
        let e = d.err("location_delete", l.clone()).await;
        assert!(e.code != "needs_yes" && e.message.contains("does not say clearly"), "{account}: {e:?}");
    }
    for call in ["GET v1/devices", "GET v1/automation/controllers"] {
        let d = made().await;
        d.stand.instead(call, Answer::Json(200, json!({ "items": [], "totalCount": 12 })), 1);
        assert_ne!(d.err("location_delete", l.clone()).await.code, "needs_yes", "{call}");
    }
    for account in [json!({ "account": null }), json!({ "account": { "hasRegisteredController": false } })] {
        let d = made().await;
        d.stand.instead("GET v2/accounts/automation", Answer::Json(200, account), 1);
        d.question("location_delete", l.clone()).await;
    }
    // The other sentence OvrC has for it.
    let d = made().await;
    let q = d.question("location_delete", l).await;
    d.stand.instead("DELETE v2/locations", Answer::Json(400, message(1000, "one or more locations has a registered control4 controller")), 1);
    assert_eq!(d.says(&q).await.unwrap_err().code, "still_registered");
}

// ------------------------------------------------------------------- registering

/// Registered in Composer or with the 10-digit code: OvrC's unregister call never goes out for it.
#[tokio::test(start_paused = true)]
async fn register_again_never_touches_a_registration_that_is_not_ovrcs() {
    let at = json!({ "device": EA1, "location": MAIN, "account": ACCOUNT });
    let d = Desk::on();
    d.stand.change(|w| (w.already, w.controller["registered"]) = (true, json!(true)));
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    backup(&d.ctx, 10);
    for op in ["register_check", "register_again_check"] {
        let c = d.ok(op, at.clone()).await;
        assert!(c["can"] == false && c["yes"].is_null() && c["why_not"].as_str().unwrap().contains("Account Services"), "{op}: {c}");
    }
    let mut a = at.clone();
    (a["yes"], a["typed"]) = (json!("x"), json!("EA-1"));
    for op in ["register", "register_again"] {
        assert_eq!(d.err(op, a.clone()).await.status, 409, "{op}");
    }
    assert!(d.changes().is_empty());
    // OvrC says it only when it is asked to register: the way to "Register again" stays shut too.
    let d = Desk::on();
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    backup(&d.ctx, 10);
    d.stand.change(|w| w.already = true);
    let mut a = at.clone();
    a["yes"] = d.ok("register_check", at.clone()).await["yes"].clone();
    let e = d.err("register", a).await;
    assert!(detail(&e)["again"] == false && e.message.contains("Account Services"), "{e:?}");
    assert_eq!(d.ok("register_again_check", at.clone()).await["can"], false);
    assert_eq!(d.stand.count("DELETE v2/accounts/automation/registration"), 0);
}

/// One that the program saw on its OvrC account is remembered, by its id alone.
#[tokio::test(start_paused = true)]
async fn a_registration_through_ovrc_is_remembered() {
    let d = Desk::on();
    d.stand.change(|w| {
        w.controller["registered"] = json!(true);
        w.account = json!({ "accountName": "Lake House", "commonName": EA1_NAME, "hasRegisteredController": true, "projectType": "C4" });
    });
    d.ok("controller", LAKE_EA1()).await;
    assert_eq!(std::fs::read_to_string(d.dir.path().join("ovrc/through-ovrc.json")).unwrap(), json!([EA1]).to_string());
    // The account loses it: now OvrC may repair what came from OvrC.
    d.stand.change(|w| (w.already, w.account["hasRegisteredController"], w.account["commonName"]) = (true, json!(false), Value::Null));
    d.opened_again();
    assert_eq!(d.ok("register_check", json!({ "device": EA1, "location": MAIN, "account": ACCOUNT })).await["can"], true);
}

#[tokio::test(start_paused = true)]
async fn the_dealer_code_comes_from_the_sign_in() {
    let on = || Desk::new(Start { signed_in: true, dealer_code: false });
    let a = json!({ "location": MAIN });
    for set in [(|w: &mut World| w.dealer = json!({ "name": "Example", "dCode": DEALER_CODE })) as fn(&mut World), |w| w.companies = json!([{ "accountNum": DEALER_CODE }])] {
        let d = on();
        d.stand.change(set);
        let v = d.ok("accounts", a.clone()).await;
        assert_eq!((&v["dealer_code"], v["accounts"].as_array().unwrap().len()), (&json!(true), 3));
        assert_eq!(d.status().await["dealer_code"], true, "it is kept");
        // Taken away by a person: it does not come back by itself.
        d.ok("dealer_code", json!({ "code_secret": "" })).await;
        assert_eq!(d.ok("accounts", a.clone()).await["dealer_code"], false);
    }
    // One that does not work, more than one company, and OvrC saying no: the person types it, and it is asked once.
    for set in [(|w: &mut World| w.dealer = json!({ "dCode": "WRONG" })) as fn(&mut World), |w| w.companies = json!([{ "accountNum": DEALER_CODE }, { "accountNum": "X" }])] {
        let d = on();
        d.stand.change(set);
        for _ in 0..3 {
            assert_eq!(d.ok("accounts", a.clone()).await["dealer_code"], false);
        }
        assert_eq!(d.stand.count("GET v1/users/me/dealer"), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn the_connected_controller_is_offered_before_ovrc_knows_it() {
    let d = Desk::on();
    assert!(d.ok("this_house", json!({})).await["controller"].is_null());
    connected(&d.ctx, Some(("control4_ea5_000FFF0000AB", "New House", 0)));
    let v = d.ok("this_house", json!({ "look": true })).await;
    assert_eq!((&v["found"], &v["controller"]), (&Value::Null, &json!({ "mac": "000FFF0000AB", "name": "control4_ea5_000FFF0000AB", "project": "New House" })));
}

// ------------------------------------------------------------------- the rest

#[tokio::test(start_paused = true)]
async fn a_proof_that_was_taken_is_not_nothing() {
    let d = Desk::on();
    let a = json!({ "mac": FREE_MAC, "location": HOME, "number": FREE_NUMBER });
    let q = d.question("hub_claim", a.clone()).await;
    d.stand.instead("POST v1/devices/claim", Answer::Json(500, message(2500, "")), 1);
    let e = d.says(&q).await.unwrap_err();
    assert!(e.message.contains("OvrC took the proof") && !e.message.contains("Nothing was") && detail(&e)["proof_taken"] == true && detail(&e)["code"] == 2500, "{e:?}");
    assert_eq!(d.yes("hub_claim", a).await["done"], true);
}

#[tokio::test(start_paused = true)]
async fn only_names_and_numbers_of_a_need_are_passed_on() {
    let d = Desk::on();
    d.stand.change(|w| drop(w.needs.insert(MAIN.into(), need("TRANSFER_CONTROLLER_TO_LOCATION", json!({ "currentCustomerName": "Lake House", "targetLocationId": HOME, "key": "SEEDED", "controller": { "name": "EA-1", "key": "SEEDED" }, "more": { "token": "SEEDED" } })))));
    let v = d.ok("account_needs", json!({ "location": MAIN })).await;
    assert!(!v.to_string().contains("SEEDED"), "{v}");
    assert_eq!(v["needs"][0]["data"], json!({ "currentCustomerName": "Lake House", "targetLocationId": HOME, "controller": { "name": "EA-1", "deviceId": null } }));
}

/// The names of fields and never a value, also for the two calls of a move; and each form of a call is a first use of its own.
#[test]
fn the_log_of_a_change_has_no_value() {
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", "tests::found::the_log_of_a_change_alone"]).output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success() && text.contains("1 passed"), "{text}");
}
#[test]
#[ignore = "run by the test above"]
fn the_log_of_a_change_alone() {
    #[derive(Clone, Default)]
    struct Log(Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Log {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let log = Log::default();
    let to = log.clone();
    // Without the time: its digits can be any number, also one that must not be in here.
    let sub = tracing_subscriber::fmt().without_time().with_max_level(tracing::Level::TRACE).with_ansi(false).with_writer(move || to.clone()).finish();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
    tracing::subscriber::with_default(sub, || {
        rt.block_on(async {
            let d = Desk::on();
            d.stand.change(|w| {
                w.controller["registered"] = json!(true);
                w.account = json!({ "accountName": "Lake House", "commonName": EA1_NAME, "hasRegisteredController": true, "inviteStatus": "NOT_SENT", "projectType": "C4" });
                w.accounts["data"][2]["commonName"] = json!(EA1_NAME);
                w.button = true;
            });
            connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
            backup(&d.ctx, 10);
            d.yes("account_move", json!({ "device": EA1, "location": MAIN, "account": OTHER })).await;
            d.yes("device_move", json!({ "device": SWITCH, "location": HOME })).await;
            d.yes("device_move", json!({ "device": SWITCH })).await;
            d.yes("hub_claim", json!({ "mac": FREE_MAC, "location": HOME, "number": FREE_NUMBER })).await;
            let f = d.ok("hub_find", json!({ "mac": EA5_MAC, "location": HOME })).await;
            d.yes("hub_claim", json!({ "mac": EA5_MAC, "location": HOME, "attempt": f["attempt"] })).await;
            d.yes("pending_accept", json!({ "who": WAITING, "customer": MAPLE })).await;
            d.yes("pending_accept", json!({ "who": WAITING_2 })).await;
        })
    });
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("sent DELETE v2/accounts/automation/registration (deviceId): taken") && log.contains("sent POST v2/accounts/automation/registration (csAccountId, deviceId, projectType): taken"), "{log}");
    for s in ["7003", EA1, "\"deviceId\":"] {
        assert!(!log.contains(s), "the log holds {s}: {log}");
    }
    for first in ["POST v1/devices/transfer |", "POST v1/devices/transfer (to the inventory) |", "POST v1/devices/confirm |", "POST v1/devices/confirm (ID button) |", "POST v1/pending-customers |", "POST v1/pending-customers (new customer) |"] {
        assert_eq!(log.matches(&format!("first use: {first}")).count(), 1, "{first}: {log}");
    }
}

/// Whoever starts the program with a folder of its own never meets the password store of the computer.
#[test]
fn a_folder_of_its_own_keeps_the_password_store_out() {
    let ring = Arc::<Drawer>::default();
    ring.set("ovrc-token", b"of the person").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let own = Best::over(ring.clone(), dir.path().join("kept"), true);
    assert_eq!((own.get("ovrc-token"), own.place()), (Ok(None), "file"));
    own.set("ovrc-token", b"of the helper").unwrap();
    own.delete("ovrc-token").unwrap();
    assert!(ring.text().contains("of the person") && !ring.text().contains("helper"));
    // Without one it is as it was: the store first.
    let usual = Best::over(ring, dir.path().join("kept"), false);
    assert_eq!((usual.get("ovrc-token"), usual.place()), (Ok::<_, Closed>(Some(b"of the person".to_vec())), "keyring"));
}

/// His second house: a number of its own, an account of its own, and everything asked for the right one.
#[tokio::test(start_paused = true)]
async fn a_second_house_is_another_place() {
    let d = Desk::on();
    let v = d.yes("customer_new", json!({ "first": "Oak", "last": "Hill", "place": place("Home") })).await;
    let (c, first) = (v["customer"]["id"].clone(), v["location"]["id"].clone());
    let second = d.yes("location_new", json!({ "customer": c, "place": place("Beach house") })).await["location"]["id"].clone();
    assert_ne!(first, second);
    d.yes("hub_claim", json!({ "mac": HUB_MAC, "location": first })).await;
    d.yes("device_move", json!({ "device": HUB, "location": second })).await;
    assert_eq!(d.ok("devices", json!({ "location": first })).await["devices"], json!([]));
    assert_eq!(d.ok("devices", json!({ "location": second })).await["devices"][0]["id"], HUB);
    assert_eq!(d.ok("location_details", json!({ "location": second })).await["location"]["name"], "Beach house");
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(d.yes("location_delete", json!({ "location": first })).await["done"], true);
}
