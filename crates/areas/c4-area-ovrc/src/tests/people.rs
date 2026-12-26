//! The app of a customer, his plan, and the people of the company. `native/OVRC-FULL.md`, slice 11.
use super::control::{files, last, program, typed_yes};
use super::*;
use crate::KEY;
use c4_ctx::Run;

/// Everything here that writes to somebody, costs money, lets somebody in or puts him out.
#[tokio::test]
async fn an_ai_writes_to_nobody_and_lets_nobody_in_or_out() {
    let d = Desk::on();
    let p = program(&d);
    d.stand.forget();
    for op in ["client_invite", "client_invite_again", "client_reach", "client_change", "client_delete", "button_delete", "button_run", "plan_new", "plan_mail_again", "plan_four", "customer_data", "group_new", "group_change", "group_delete", "colleague_free", "colleague_link", "colleague_change", "colleague_mail_again", "colleague_delete", "company_owner", "dealer_link", "dealer_unlink"] {
        assert_eq!(p.run(KEY, op, json!({ "customer": LAKE, "location": MAIN, "person": APP_PERSON }), Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty());
}

#[tokio::test(start_paused = true)]
async fn who_has_the_app_and_what_he_sees() {
    let d = Desk::on();
    let v = d.ok("client", json!({ "customer": LAKE })).await;
    assert_eq!((&v["people"][0]["name"], &v["people"][0]["locations"][0]["name"], &v["people"][0]["cameras"], v["locations"].as_array().unwrap().len()), (&json!("Reed Lake"), &json!("Main House"), &json!(false), 2));
    assert!(d.ok("client", json!({ "customer": MAPLE })).await["says"].as_str().unwrap().contains("Nobody"));
    // Invited, after the address was typed.
    let a = json!({ "customer": LAKE, "email": "new@example.invalid", "locations": [BOAT], "cameras": true });
    let (q, v) = typed_yes(&d, "client_invite", a).await;
    assert!(q["type"] == "new@example.invalid" && q["says"].as_str().unwrap().contains("\"Boat House\", with the cameras"), "{q}");
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "username": "new@example.invalid", "applications": "connect+luma", "customerId": LAKE, "locationsAccess": { "allLocations": false, "locations": [BOAT] } })));
    for a in [json!({ "customer": LAKE, "email": "reed@example.invalid", "all": true }), json!({ "customer": LAKE, "email": "nobody", "all": true }), json!({ "customer": LAKE, "email": "a@example.invalid" }), json!({ "customer": LAKE, "email": "a@example.invalid", "locations": [HOME] })] {
        assert_eq!(d.err("client_invite", a).await.code, "bad_request");
    }
    let (_, v) = typed_yes(&d, "client_invite_again", json!({ "customer": LAKE, "person": APP_PERSON })).await;
    assert!(v["sent"] == true && last(&d).body == json!({ "ovrcConnectUserId": APP_PERSON }));
    typed_yes(&d, "client_reach", json!({ "customer": LAKE, "person": APP_PERSON, "all": true })).await;
    assert_eq!(last(&d).body, json!({ "connectUserId": APP_PERSON, "allLocations": true, "locations": [], "applications": "connect" }));
    // Closed for now: his password is not touched.
    typed_yes(&d, "client_change", json!({ "customer": LAKE, "person": APP_PERSON, "on": false })).await;
    let b = last(&d).body;
    assert_eq!((&b["status"], &b["password"], &b["name"]), (&json!("DISABLED"), &Value::Null, &json!("Reed Lake")));
    typed_yes(&d, "client_buttons", json!({ "customer": LAKE, "on": true })).await;
    assert_eq!(last(&d).body, json!({ "items": [{ "customerId": LAKE, "hasCommandsEnabled": true }] }));
    let (q, v) = typed_yes(&d, "client_delete", json!({ "customer": LAKE, "person": APP_PERSON })).await;
    assert_eq!((&q["type"], &v["done"]), (&json!("Reed Lake"), &json!(true)));
}

#[tokio::test(start_paused = true)]
async fn the_buttons_of_a_customer() {
    let d = Desk::on();
    let v = d.ok("client_page", json!({ "location": MAIN })).await;
    assert_eq!((&v["buttons"][0]["name"], &v["buttons"][0]["steps"][0]["name"], &v["devices"][1]["can"], &v["history"][0]["who"]), (&json!("TV is stuck"), &json!("Rack WattBox"), &json!(["REBOOT"]), &json!("Reed Lake")));
    let step = json!([{ "device": SWITCH, "do": "REBOOT", "wait": 5 }]);
    let (q, v) = typed_yes(&d, "button_new", json!({ "location": MAIN, "name": "Network", "steps": step })).await;
    assert!(q["says"].as_str().unwrap().contains("REBOOT \"Rack Switch\"") && v["done"] == true, "{q} {v}");
    assert_eq!(last(&d).body, json!({ "locationId": MAIN, "name": "Network", "icon": "reset", "delayAfterRun": 60, "steps": [{ "action": "REBOOT", "continueOnFail": true, "delay": 5, "deviceId": SWITCH }], "replaceIfExists": false }));
    // Changed: a picture the program does not know stays.
    typed_yes(&d, "button_change", json!({ "location": MAIN, "button": BUTTON, "name": "TV", "icon": "sofa", "rest": 120, "steps": step })).await;
    let b = last(&d).body;
    assert_eq!((&b["icon"], &b["commandId"], &b["replaceIfExists"], &b["delayAfterRun"]), (&json!("sofa"), &json!(BUTTON), &json!(true), &json!(120)));
    typed_yes(&d, "button_place", json!({ "location": MAIN, "button": BUTTON, "place": 1 })).await;
    assert_eq!(last(&d).body, json!({ "commandId": BUTTON, "displayOrder": 1 }));
    typed_yes(&d, "button_run", json!({ "location": MAIN, "button": BUTTON })).await;
    assert_eq!(last(&d).call(), "POST v1/connect/commands/run");
    let (q, v) = typed_yes(&d, "button_delete", json!({ "location": MAIN, "button": BUTTON })).await;
    assert_eq!((&q["type"], &v["done"]), (&json!("TV"), &json!(true)));
    for a in [json!([]), json!([{ "device": SWITCH, "do": "EXPLODE" }]), json!([{ "device": CAMERA, "do": "REBOOT" }]), json!([{ "device": SWITCH, "do": "REBOOT", "wait": 9999 }])] {
        assert_eq!(d.err("button_new", json!({ "location": MAIN, "name": "X", "steps": a })).await.code, "bad_request");
    }
}

/// A plan: it can cost money, so the name of the house is typed, and what is on its way is changed instead of sent twice.
#[tokio::test(start_paused = true)]
async fn the_plan_of_a_house() {
    let d = Desk::on();
    let v = d.ok("plan", json!({ "location": MAIN })).await;
    assert!(v["plan"][0].to_string().contains("Made-up plan"), "{v}");
    let (q, _) = typed_yes(&d, "plan_new", json!({ "location": MAIN, "plan": "C4-ASSIST" })).await;
    assert!(q["type"] == "Main House" && q["warnings"].to_string().contains("cost"), "{q}");
    assert_eq!((last(&d).call().as_str(), last(&d).body), ("POST v1/accounts/automation/legacy-upgrades", json!({ "locationId": MAIN, "excludeAssist": false, "preselectedSubscription": "C4-ASSIST" })));
    typed_yes(&d, "plan_new", json!({ "location": MAIN, "no_assist": true })).await;
    let a = last(&d);
    assert_eq!((a.method.as_str(), a.body), ("PATCH", json!({ "excludeAssist": true, "preselectedSubscription": null, "resendInvite": false })));
    typed_yes(&d, "plan_mail_again", json!({ "location": MAIN })).await;
    assert_eq!(last(&d).body, json!({ "resendInvite": true }));
    typed_yes(&d, "plan_four", json!({ "location": MAIN, "plan": "C4-ASSIST-PREMIUM" })).await;
    assert_eq!(last(&d).body, json!({ "locationId": MAIN, "preselectedSubscription": "C4-ASSIST-PREMIUM" }));
    assert_eq!(d.err("plan_new", json!({ "location": MAIN, "plan": "FREE" })).await.code, "bad_request");
    let (q, _) = typed_yes(&d, "customer_data", json!({ "customer": LAKE })).await;
    assert_eq!((&q["type"], last(&d).body), (&json!("Lake House"), json!({ "customerId": LAKE })));
}

#[tokio::test(start_paused = true)]
async fn the_people_and_groups_of_the_company() {
    let d = Desk::on();
    let v = d.ok("people", json!({})).await;
    assert_eq!((&v["people"][0]["me"], &v["people"][1]["name"], &v["groups"][1]["reaches"][0]["name"], &v["groups"][0]["may"]), (&json!(true), &json!("Ash Hill"), &json!("Lake House"), &json!(["admin", "delete", "cameras", "firmware"])));
    d.stand.forget();
    let _ = d.ok("people", json!({})).await;
    assert!(d.stand.asked().is_empty(), "who reaches what is never asked by itself");
    d.ok("group_reach", json!({ "groups": [GROUP] })).await;
    assert_eq!(last(&d).body, json!({ "groupIds": [GROUP] }));
    // One thing is different, and the whole group goes back.
    let (q, _) = typed_yes(&d, "group_change", json!({ "group": GROUP, "delete": true })).await;
    assert_eq!(q["type"], "Lake only");
    assert_eq!(last(&d).body, json!({ "groupId": GROUP, "name": "Lake only", "description": "Made up", "hasAdministrationActions": false, "hasDeleteActions": true, "hasSurveillanceActions": false, "hasFirmwareUpdates": true, "hasAllCustomers": false, "userIds": [COLLEAGUE], "customerIds": [LAKE], "locationIds": [] }));
    // The way out of the company is not closed by accident.
    let q = detail(&d.err("group_change", json!({ "group": "made-up-group-1", "people": [COLLEAGUE] })).await);
    assert!(q["warnings"][0].as_str().unwrap().contains("You are in this group yourself"), "{q}");
    let (_, v) = typed_yes(&d, "group_new", json!({ "name": "Cameras", "cameras": true, "people": [COLLEAGUE] })).await;
    assert_eq!((&v["done"], &last(&d).body["hasAllCustomers"], &last(&d).body["companyId"]), (&json!(true), &json!(true), &json!(COMPANY)));
    for a in [json!({ "name": "Cameras", "all": true }), json!({ "name": "X" }), json!({ "name": "X", "all": true, "people": ["made-up-stranger"] })] {
        assert_eq!(d.err("group_new", a).await.code, "bad_request");
    }
    typed_yes(&d, "group_delete", json!({ "group": GROUP })).await;
    assert_eq!(last(&d).call(), "DELETE v1/groups");
}

#[tokio::test(start_paused = true)]
async fn a_colleague_and_the_way_in() {
    let d = Desk::on();
    let calls = |d: &Desk| d.stand.changes().iter().map(|a| a.call()).collect::<Vec<_>>();
    d.stand.forget();
    let v = d.ok("colleague_free", json!({ "email": "fern@example.invalid" })).await;
    assert_eq!(v["rows"][0]["value"], "yes");
    // Never about a customer: he would become one of the people.
    assert_eq!(d.err("colleague_free", json!({ "email": "owner@example.invalid" })).await.status, 409);
    let v = d.ok("colleague_link", json!({ "email": "ash@example.invalid" })).await;
    assert_eq!(v["link"], WAY_IN);
    assert_eq!(d.err("colleague_link", json!({ "email": "fern@example.invalid" })).await.code, "not_found");
    assert!(!files(d.dir.path()).contains("way-in-1"));
    let (_, v) = typed_yes(&d, "colleague_change", json!({ "person": COLLEAGUE, "first": "Ash", "last": "Hills" })).await;
    assert_eq!(v["done"], true);
    let (q, _) = typed_yes(&d, "colleague_mail_again", json!({ "person": COLLEAGUE })).await;
    assert_eq!(q["type"], "ash@example.invalid");
    let (q, _) = typed_yes(&d, "company_owner", json!({ "person": COLLEAGUE, "groups": ["made-up-group-1"] })).await;
    assert!(q["says"].as_str().unwrap().contains("the group Everybody") && q["warnings"].to_string().contains("Only he can give it back"), "{q}");
    assert_eq!(d.err("company_owner", json!({ "person": "made-up-colleague-1" })).await.status, 409);
    assert_eq!(d.err("colleague_delete", json!({ "person": "made-up-colleague-1" })).await.status, 409, "not oneself");
    let (_, v) = typed_yes(&d, "colleague_delete", json!({ "person": COLLEAGUE })).await;
    assert_eq!(v["done"], true);
    typed_yes(&d, "dealer_link", json!({ "user": "dealer2", "password_secret": "MADE-UP-DEALER-PW" })).await;
    typed_yes(&d, "dealer_unlink", json!({ "user": "dealer2" })).await;
    assert_eq!(last(&d).body, json!({ "username": "dealer2" }));
    assert!(!files(d.dir.path()).contains("MADE-UP-DEALER-PW"));
    assert_eq!(calls(&d), ["POST v1/users/addusercheck", "PUT v1/users", "POST v1/users/resendinvite", "POST v1/users/transferownership", "DELETE v1/users", "POST v1/accounts/dealermapping", "DELETE v1/accounts/dealermapping"]);
}
