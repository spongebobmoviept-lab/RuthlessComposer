//! Your own OvrC, and what is left of a house. `native/OVRC-FULL.md`, slice 12.
use super::control::{files, last, program, typed_yes};
use super::*;
use crate::KEY;
use c4_ctx::Run;

#[tokio::test]
async fn an_ai_touches_no_password_no_terms_and_no_company() {
    let d = Desk::on();
    let p = program(&d);
    d.stand.forget();
    for op in ["password_good", "password_change", "password_lost", "password_new", "code_sure", "terms_accept", "company_change", "company_logo", "company_logo_delete", "report_file", "house_link_delete", "lutron_remote"] {
        assert_eq!(p.run(KEY, op, json!({ "location": MAIN }), Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty());
}

#[tokio::test(start_paused = true)]
async fn what_ovrc_tells_you_about() {
    let d = Desk::on();
    let v = d.ok("my_settings", json!({})).await;
    assert_eq!((v["settings"].as_array().unwrap().len(), &v["settings"][2]["on"], &v["banners"][0]["title"]), (6, &json!(true), &json!("New")));
    let (q, v) = typed_yes(&d, "my_settings_set", json!({ "mail": false, "weak": true })).await;
    assert!(q["says"].as_str().unwrap().contains("\"by mail\" off") && v["done"] == true, "{q} {v}");
    // All six go back, and nothing that OvrC did not ask for.
    assert_eq!(last(&d).body, json!({ "notificationsEnabled": true, "deviceOnline": false, "deviceOffline": true, "deviceDegraded": true, "emailEnabled": false, "inAppEnabled": true }));
    assert_eq!(d.err("my_settings_set", json!({ "mail": false })).await.code, "bad_request");
    d.stand.change(|w| w.rest.choices["inAppEnabled"] = Value::Null);
    let n = d.stand.changes().len();
    assert_eq!(d.err("my_settings_set", json!({ "mail": true })).await.code, "strange_answer");
    assert_eq!(d.stand.changes().len(), n);
    typed_yes(&d, "banner_seen", json!({ "banner": "banner-1" })).await;
    assert_eq!(d.ok("my_settings", json!({ "again": true })).await["banners"], json!([]));
}

/// The password: changed here, so the program goes on with the new one, and neither of them is written anywhere but in the store.
#[tokio::test(start_paused = true)]
async fn a_new_password() {
    let d = Desk::on();
    assert_eq!(d.ok("password_good", json!({ "password_secret": "short" })).await["good"], false);
    assert_eq!(d.ok("password_good", json!({ "password_secret": "made-up-new-password" })).await["good"], true);
    let (q, v) = typed_yes(&d, "password_change", json!({ "old_secret": PASSWORD, "new_secret": "made-up-new-password" })).await;
    assert_eq!((&q["type"], &v["sent"]), (&json!(EMAIL), &json!(true)));
    assert!(!q.to_string().contains("made-up-new-password"));
    // The sign-in runs out: again by itself, with the new one.
    d.stand.runs_out();
    d.ok("customers", json!({ "again": true })).await;
    assert!(d.drawer.text().contains("made-up-new-password") && !files(d.dir.path()).contains("made-up-new-password"));
    // The old one was wrong: nothing is different here.
    let (_, e) = { let q = detail(&d.err("password_change", json!({ "old_secret": "nonsense", "new_secret": "made-up-third-one" })).await); let e = d.run("answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] })).await; (q, e) };
    assert!(e.is_err() && !d.drawer.text().contains("made-up-third-one"));
    typed_yes(&d, "code_sure", json!({ "code_secret": "123 456" })).await;
    assert_eq!(last(&d).body, json!({ "mfaCode": "123456" }));
}

/// Without a sign-in: the mail, the link in it, and the new password.
#[tokio::test(start_paused = true)]
async fn a_lost_password() {
    let d = Desk::off();
    d.ok("password_lost", json!({ "email": EMAIL })).await;
    assert_eq!((last(&d).body, last(&d).header("authorization").is_some()), (json!({ "username": EMAIL }), false));
    assert_eq!(d.err("password_lost", json!({ "email": "nobody" })).await.code, "bad_request");
    d.ok("password_new", json!({ "link_secret": "https://made-up.example.invalid/reset-password?id=made-up-mail-1", "new_secret": "made-up-new-password" })).await;
    let v = d.ok("sign_in", json!({ "email": EMAIL, "password": "made-up-new-password" })).await;
    assert_eq!(v["signed_in"], true);
    assert!(d.err("password_new", json!({ "link_secret": "https://made-up.example.invalid/x/made-up-old", "new_secret": "made-up-new-password" })).await.message.contains("no"));
}

/// New terms stand in the way of a sign-in: they are read here, and accepted by the person, with their numbers.
#[tokio::test(start_paused = true)]
async fn new_terms_are_read_and_accepted() {
    let d = Desk::off();
    let wants = Answer::Json(200, json!({ "nextActionType": "termsOfServiceUpdate", "nextActionId": "TERMS-1" }));
    d.stand.instead("POST v1/users/login", wants, 1);
    let v = d.ok("sign_in", json!({ "email": EMAIL, "password": PASSWORD })).await;
    assert_eq!((&v["signed_in"], &v["step"]), (&json!(false), &json!("terms")), "{v}");
    let t = d.ok("terms", json!({})).await;
    assert_eq!((&t["terms"]["says"], &t["privacy"]["says"], &t["wants_yes"]), (&json!("Terms\nMade up & short."), &json!("Made up, too."), &json!(true)));
    // Others than those that were read: nothing is sent.
    assert_eq!(d.err("terms_accept", json!({ "terms": "terms-0", "privacy": "privacy-1" })).await.status, 409);
    assert_eq!(d.stand.count("POST v1/users/accepttermsofservice"), 0);
    let v = d.ok("terms_accept", json!({ "terms": "terms-1", "privacy": "privacy-1" })).await;
    assert_eq!(v["signed_in"], true, "{v}");
    assert_eq!(d.err("terms_accept", json!({ "terms": "terms-1", "privacy": "privacy-1" })).await.status, 409, "nobody waits any more");
}

#[tokio::test(start_paused = true)]
async fn your_company_and_its_reports() {
    let d = Desk::on();
    d.stand.change(|w| w.companies = json!([{ "companyId": COMPANY, "name": "Example AV" }]));
    let v = d.ok("company_page", json!({})).await;
    assert_eq!((&v["name"], &v["help"][0]["phone"]), (&json!("Example AV"), &json!("555-0130")));
    let (q, _) = typed_yes(&d, "company_change", json!({ "name": "Example Audio" })).await;
    assert_eq!((&q["type"], last(&d).body), (&json!("Example Audio"), json!({ "companyId": COMPANY, "name": "Example Audio" })));
    typed_yes(&d, "company_change", json!({ "help2": { "phone": "555-0131", "email": "two@example.invalid" } })).await;
    assert_eq!(last(&d).body["supportProfile2"], json!({ "phone": "555-0131", "phoneExt": "", "email": "two@example.invalid" }));
    // Two things are two requests on OvrC's page, so they are two here.
    assert_eq!(d.err("company_change", json!({ "name": "A", "contact": "B" })).await.code, "bad_request");
    let logo = d.dir.path().join("logo.png");
    std::fs::write(&logo, b"\x89PNG\r\n\x1a\nmade up").unwrap();
    typed_yes(&d, "company_logo", json!({ "file": logo })).await;
    assert_eq!((&last(&d).body["type"], &last(&d).body["size"]), (&json!("image/png"), &json!(15)));
    std::fs::write(&logo, b"not a picture").unwrap();
    assert_eq!(d.err("company_logo", json!({ "file": logo })).await.code, "bad_request");
    typed_yes(&d, "company_logo_delete", json!({})).await;
    let v = d.ok("reports", json!({ "plan": "Assist", "month": 1, "year": 2026 })).await;
    assert_eq!((&v["plans"][0]["value"], &v["systems"][0]["system"]), (&json!("12"), &json!("system-1")));
    assert!(d.stand.asked().iter().any(|a| a.path.contains("plan=Assist&month=0&year=2026")), "January is 0 for OvrC");
    assert_eq!(d.ok("report_file", json!({ "system": "system-1", "month": 1, "year": 2026 })).await["url"], "https://made-up.example.invalid/report.pdf");
}

#[tokio::test(start_paused = true)]
async fn links_bulbs_lynk_and_lutron() {
    let d = Desk::on();
    d.stand.entertainment();
    let v = d.ok("house_links", json!({ "location": MAIN })).await;
    assert_eq!((&v["links"][0]["name"], &v["says"]), (&json!("Rack drawing"), &json!("1 link.")));
    let (_, v) = typed_yes(&d, "house_link_set", json!({ "location": MAIN, "name": "Photos", "url": "https://example.invalid/p" })).await;
    assert_eq!((&v["done"], last(&d).body), (&json!(true), json!({ "name": "Photos", "url": "https://example.invalid/p", "type": "link", "locationId": MAIN, "isFavorite": false })));
    typed_yes(&d, "house_link_set", json!({ "location": MAIN, "link": "link-1", "name": "Rack" })).await;
    assert_eq!(last(&d).body, json!({ "id": "link-1", "name": "Rack", "type": "file", "url": "https://made-up.example.invalid/rack.pdf", "locationId": MAIN, "isFavorite": true }));
    for u in ["javascript:x", "ftp://x", "https://a b"] {
        assert_eq!(d.err("house_link_set", json!({ "location": MAIN, "name": "X", "url": u })).await.code, "bad_request");
    }
    let (q, v) = typed_yes(&d, "house_link_delete", json!({ "location": MAIN, "link": "link-1" })).await;
    assert_eq!((&q["type"], &v["done"]), (&json!("Rack"), &json!(true)));

    assert_eq!(d.ok("bulbs", json!({ "location": MAIN })).await["groups"][0]["name"], "Porch lights");
    typed_yes(&d, "bulb_flash", json!({ "location": MAIN, "group": "bulbs-1" })).await;
    assert_eq!(last(&d).body, json!({ "locationId": MAIN, "bulb_or_group_ids": ["bulbs-1"], "duration": 40 }));

    let v = d.ok("lynk", json!({ "device": LYNK })).await;
    assert_eq!((&v["called"], &v["port"]), (&json!("Den Lynk"), &json!(80)));
    typed_yes(&d, "lynk_set", json!({ "device": LYNK, "port": 8080 })).await;
    let b = last(&d).body;
    assert_eq!((&b["webPagePort"], &b["deviceName"], b["interfaces"].as_array().unwrap().len()), (&json!(8080), &json!("Den Lynk"), 1));
    assert!(d.ok("lynk", json!({ "device": SWITCH })).await["says"].as_str().unwrap().contains("no Lynk speaker"));

    assert_eq!(d.ok("lutron", json!({ "device": LUTRON })).await["paired"][0]["value"], "x");
    let (q, v) = typed_yes(&d, "lutron_remote", json!({ "device": LUTRON })).await;
    assert_eq!((&q["type"], &v["code"]), (&json!("Lutron Bridge"), &json!(LUTRON_CODE)));
    assert!(!files(d.dir.path()).contains(LUTRON_CODE));
    assert_eq!(d.err("lutron", json!({ "device": SWITCH })).await.code, "bad_request");
}
