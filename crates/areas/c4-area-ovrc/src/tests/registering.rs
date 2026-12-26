//! Registering a controller: one call, after a yes for this controller and this account.
use super::*;
use crate::way::Way;
use std::time::Duration;

fn at(account: &str) -> Value {
    json!({ "device": EA1, "location": MAIN, "account": account })
}
const POST: &str = "POST v2/accounts/automation/registration";
const DELETE: &str = "DELETE v2/accounts/automation/registration";

impl Desk {
    /// The program saw this controller on its OvrC account once.
    pub(super) fn was_through_ovrc(&self) {
        crate::write_private(&self.dir.path().join("ovrc/through-ovrc.json"), json!([EA1]).to_string().as_bytes()).unwrap();
    }
    async fn check(&self) -> Value {
        self.ok("register_check", at(ACCOUNT)).await
    }
    async fn register(&self) -> AreaResult {
        let mut a = at(ACCOUNT);
        a["yes"] = self.check().await["yes"].clone();
        self.run("register", a).await
    }
    /// Everything "Register again" needs, up to the answer that opens the way to it.
    async fn already() -> Desk {
        let d = Desk::on();
        d.stand.change(|w| { w.already = true; w.controller["registered"] = json!(true) });
        d.was_through_ovrc();
        connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
        backup(&d.ctx, 10);
        let e = d.register().await.unwrap_err();
        assert_eq!((e.status, e.code.as_str(), detail(&e)), (409, "already_registered", json!({ "again": true })));
        d.stand.forget();
        d
    }
    async fn again(&self, typed: &str) -> AreaResult {
        let mut a = at(ACCOUNT);
        a["yes"] = self.ok("register_again_check", a.clone()).await["yes"].clone();
        a["typed"] = json!(typed);
        self.run("register_again", a).await
    }
}

#[tokio::test(start_paused = true)]
async fn one_call_with_three_fields() {
    let d = Desk::on();
    let c = d.check().await;
    assert_eq!((&c["can"], &c["why_not"], &c["needs"], &c["again"]), (&json!(true), &Value::Null, &Value::Null, &json!(false)));
    assert_eq!(c["account"], json!({ "id": ACCOUNT, "name": "Lake House", "common_name": null, "taken": false, "of_house": true }));
    assert_eq!(c["warnings"], json!(["This has worked once, on an EA-1. Make a backup first."]));
    let r = d.register().await.unwrap();
    assert_eq!(r["sent"], true);
    let s = d.ok("register_state", json!({ "device": EA1, "location": MAIN })).await;
    assert_eq!((&s["done"], &s["says"], &s["sent_at"], &s["registered"]["from"]), (&json!(true), &json!("Registered."), &r["sent_at"], &json!("the Control4 account")));
    let c = d.check().await;
    assert_eq!((&c["can"], &c["why_not"], &c["yes"]), (&json!(false), &json!("It is registered already."), &Value::Null));
    // All of it: one request that is not a read.
    assert_eq!(d.stand.changes().len(), 1);
    assert_eq!(d.changes(), [POST]);
    assert_eq!(d.stand.changes()[0].body, json!({ "projectType": "C4", "deviceId": EA1, "csAccountId": "7001" }), "the account as a text");
    // It was seen to work by itself: that warning goes.
    d.stand.change(|w| w.account["hasRegisteredController"] = json!(false));
    tokio::time::sleep(Duration::from_secs(601)).await;
    assert_eq!(d.check().await["warnings"], json!([]));
}

#[tokio::test(start_paused = true)]
async fn what_stands_in_the_way() {
    type Change = Box<dyn Fn(&mut World)>;
    fn ea1(w: &mut World) -> &mut Value {
        w.devices.iter_mut().find(|d| d["deviceId"] == EA1).unwrap()
    }
    let cases: Vec<(&str, Change)> = vec![
        ("Director is not running", Box::new(|w| w.director["director"] = json!("disabled"))),
        ("Director is not running", Box::new(|w| w.director["director"] = json!("disconnected"))),
        ("whether Director is running", Box::new(|w| w.director = json!({}))),
        ("whether Director is running", Box::new(|w| w.director["director"] = json!("news"))),
        ("secondary", Box::new(|w| w.director["role"] = json!("secondary"))),
        ("too old", Box::new(|w| ea1(w)["firmware"] = json!("3.2.4.1"))),
        ("not online", Box::new(|w| ea1(w)["connectionState"] = json!("STATE3"))),
        ("not online", Box::new(|w| ea1(w)["connectionState"] = json!("STATE4"))),
        ("does not have this controller", Box::new(|w| w.controller = json!({}))),
        ("registered already", Box::new(|w| { w.account["hasRegisteredController"] = json!(true); w.account["commonName"] = json!(EA1_NAME) })),
        ("does not say clearly", Box::new(|w| w.account = json!({ "accountName": "x" }))),
    ];
    for (why, change) in cases {
        let d = Desk::on();
        // A yes from before does not help either.
        let yes = d.check().await["yes"].clone();
        assert!(yes.is_string());
        d.stand.change(|w| change(w));
        let c = d.check().await;
        assert!(c["can"] == false && c["yes"].is_null() && c["why_not"].as_str().unwrap().contains(why), "{why}: {c}");
        let mut a = at(ACCOUNT);
        a["yes"] = yes;
        assert_eq!(d.err("register", a).await.status, 409);
        assert!(d.changes().is_empty());
    }
    let d = Desk::on();
    d.stand.device(EA1, |v| v["firmware"] = json!("3.3.2"));
    assert!(d.check().await["warnings"].to_string().contains("before OS 3.4.0"));
}

#[tokio::test(start_paused = true)]
async fn the_account_is_picked_by_a_person() {
    let d = Desk::new(Start { signed_in: true, dealer_code: false });
    let v = d.ok("accounts", json!({ "location": MAIN })).await;
    // OvrC was asked for the code, and does not have it here.
    assert_eq!((&v["dealer_code"], &v["accounts"], d.stand.count("GET v1/accounts")), (&json!(false), &json!([]), 0));
    let c = d.ok("register_check", at(ACCOUNT)).await;
    assert_eq!((&c["can"], &c["needs"]), (&json!(false), &json!("dealer_code")));
    let mut a = at(ACCOUNT);
    a["yes"] = json!("x");
    assert_eq!(d.err("register", a).await.code, "needs_dealer_code");
    // Tried with one read before it is kept.
    assert_eq!(d.err("dealer_code", json!({ "code_secret": "WRONG" })).await.status, 409);
    assert_eq!(d.status().await["dealer_code"], false);
    assert_eq!(d.ok("dealer_code", json!({ "code_secret": DEALER_CODE })).await, json!({ "dealer_code": true, "accounts": 3 }));
    assert_eq!(d.status().await["dealer_code"], true);

    let v = d.ok("accounts", json!({ "location": MAIN })).await;
    let ids: Vec<&str> = v["accounts"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [ACCOUNT, TAKEN, OTHER], "as texts, the ones of the house first");
    assert_eq!(v["accounts"][1], json!({ "id": TAKEN, "name": "Lake House", "common_name": "control4_ea5_000FFF0000AA", "taken": true, "of_house": true }));
    // One is left, and it is not picked.
    assert_eq!(d.ok("accounts", json!({ "search": "LANE maple" })).await["accounts"].as_array().unwrap().len(), 1);
    let c = d.ok("register_check", json!({ "device": EA1, "location": MAIN })).await;
    assert_eq!((&c["can"], &c["needs"], &c["account"], &c["yes"]), (&json!(false), &json!("account"), &Value::Null, &Value::Null));
    assert_eq!(d.err("register", json!({ "device": EA1, "location": MAIN, "yes": "x" })).await.status, 400);
    for (account, why) in [(TAKEN, "has a controller already"), ("9999", "not in OvrC's list")] {
        let c = d.ok("register_check", at(account)).await;
        assert!(c["can"] == false && c["why_not"].as_str().unwrap().contains(why));
    }
    // The yes is for this controller and this account.
    let yes = d.check().await["yes"].clone();
    let mut a = at(OTHER);
    a["yes"] = yes.clone();
    assert_eq!(d.err("register", a).await.code, "needs_yes");
    // An old one.
    tokio::time::sleep(Duration::from_secs(121)).await;
    let mut a = at(ACCOUNT);
    a["yes"] = yes;
    assert_eq!(d.err("register", a).await.code, "needs_yes");
    // Taken in the meantime.
    let mut a = at(ACCOUNT);
    a["yes"] = d.check().await["yes"].clone();
    d.stand.change(|w| w.accounts["data"][2]["commonName"] = json!("control4_ea1_000FFF0000BB"));
    assert_eq!(d.err("register", a).await.code, "account_taken");
    assert!(d.changes().is_empty());
    assert_eq!(d.ok("dealer_code", json!({ "code_secret": "" })).await, json!({ "dealer_code": false }));
    assert_eq!(d.status().await["dealer_code"], false);
}

#[tokio::test(start_paused = true)]
async fn what_ovrc_answers() {
    let cases = [
        (Answer::Json(500, message(2500, "error communicating with device")), 502, "device_unreachable", "Usually Director is not running"),
        (Answer::Json(500, message(2000, "something else")), 501, "device_cannot", "cannot be registered this way"),
        (Answer::Json(500, message(2004, "failed with status code 403")), 502, "controller_refused", "refused"),
        (Answer::Json(500, message(2000, "CONTROLLER_REGISTERED_TO_ANOTHER_ACCOUNT")), 409, "other_account", "customer.control4.com"),
        (Answer::Json(403, message(1060, "")), 403, "not_allowed", "may not register"),
        (Answer::Json(400, message(3000, "")), 502, "account_refused", "3000"),
        (Answer::Nothing, 504, "no_clear_answer", "may have been registered"),
        (Answer::Text(200, "<html>".into()), 502, "no_clear_answer", "may have happened"),
    ];
    for (a, status, code, says) in cases {
        let d = Desk::on();
        d.stand.instead(POST, a, 9);
        let e = d.register().await.unwrap_err();
        assert_eq!((e.status, e.code.as_str()), (status, code), "{e:?}");
        assert!(e.message.contains(says), "{}", e.message);
        assert_eq!(d.changes(), [POST]);
        // Not clear: no second one. A clear no: the person may.
        assert_eq!(d.check().await["can"], code != "no_clear_answer", "{code}");
        assert_eq!(d.changes().len(), 1);
    }
    // The controller believes it, and the account does not say a clear no any more.
    let d = Desk::on();
    d.stand.instead(POST, Answer::Json(500, message(2000, "is already registered")), 1);
    let mut a = at(ACCOUNT);
    a["yes"] = d.check().await["yes"].clone();
    d.stand.instead("GET v2/accounts/automation", Answer::Json(200, json!({ "account": { "hasRegisteredController": false, "accountName": "Lake House" } })), 1);
    d.stand.instead("GET v2/accounts/automation", Answer::Json(200, json!({ "account": {} })), 1);
    let e = d.run("register", a).await.unwrap_err();
    assert_eq!((e.code.as_str(), detail(&e)), ("already_registered", json!({ "again": false })));
    assert!(e.message.contains("Look again"));
}

#[tokio::test(start_paused = true)]
async fn twice_at_once_is_one() {
    let d = Desk::on();
    let mut a = at(ACCOUNT);
    a["yes"] = d.check().await["yes"].clone();
    let (x, y) = tokio::join!(d.run("register", a.clone()), d.run("register", a));
    assert_eq!((x.is_ok(), y.is_ok()), (true, false));
    assert_eq!(d.changes(), [POST]);
}

#[tokio::test(start_paused = true)]
async fn only_the_account_says_registered() {
    let mac = |n: &str| format!("control4_ea1_000FFF{n}");
    let yes = |more: Value| { let mut a = json!({ "accountName": "x", "hasRegisteredController": true }); a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); json!({ "account": a }) };
    let table: Vec<(Answer, &str)> = vec![
        (Answer::Json(200, yes(json!({ "commonName": mac("000001") }))), "yes"),
        (Answer::Json(200, yes(json!({ "controllerId": EA1 }))), "yes"),
        (Answer::Json(200, yes(json!({ "commonName": mac("0000CC") }))), "no"),
        (Answer::Json(200, yes(json!({}))), "unknown"),
        (Answer::Json(200, json!({ "account": { "hasRegisteredController": false } })), "no"),
        (Answer::Json(200, json!({})), "no"),
        (Answer::Json(200, json!({ "account": { "accountName": "x" } })), "unknown"),
        (Answer::Json(500, message(2500, "")), "unknown"),
    ];
    for (a, want) in table {
        for believes in [true, false] {
            let d = Desk::on();
            d.stand.change(|w| w.controller["registered"] = json!(believes));
            d.stand.instead("GET v2/accounts/automation", a.clone(), 9);
            let c = d.ok("controllers", json!({ "location": MAIN })).await["controllers"][0].clone();
            assert_eq!((&c["registered"]["is"], &c["believes"]["is"]), (&json!(want), &json!(if believes { "yes" } else { "no" })));
            let differ = (want == "yes" && !believes) || (want == "no" && believes);
            assert_eq!(c["disagree"].is_string(), differ, "{c}");
        }
    }
    // It names none, and one was sent from here: that is it.
    let d = Desk::on();
    d.register().await.unwrap();
    d.stand.change(|w| w.account["commonName"] = Value::Null);
    assert_eq!(d.ok("register_state", json!({ "device": EA1, "location": MAIN })).await["done"], true);
    // Not yet, then too long.
    let d = Desk::on();
    d.stand.change(|w| w.registers = false);
    d.register().await.unwrap();
    let s = |d: Value| (d["done"].clone(), d["says"].as_str().unwrap().contains("Waiting"));
    assert_eq!(s(d.ok("register_state", json!({ "device": EA1, "location": MAIN })).await), (json!(false), true));
    tokio::time::sleep(Duration::from_secs(181)).await;
    assert_eq!(s(d.ok("register_state", json!({ "device": EA1, "location": MAIN })).await), (json!(false), false));
}

#[tokio::test(start_paused = true)]
async fn while_director_is_off_the_project_is_not_known() {
    let d = Desk::on();
    d.stand.change(|w| { w.director["director"] = json!("disabled"); w.controller["hasProject"] = json!(false) });
    d.stand.device(EA1, |v| v["c4"]["hasProject"] = json!(false));
    let c = d.ok("controller", json!({ "device": EA1, "location": MAIN })).await;
    assert_eq!((&c["project"]["is"], &c["director"]["is"], &c["role"]), (&json!("unknown"), &json!("no"), &json!("primary")));
    assert_eq!((&c["registration"]["account_name"], &c["registration"]["certificate"]["is"]), (&json!("Lake House"), &json!("unknown")));
    // The connected one speaks for itself.
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    let c = d.ok("device", json!({ "id": EA1 })).await;
    assert_eq!((&c["controller"]["project"]["says"], &c["controller"]["director"]["from"], &c["controller"]["this_one"], &c["can"]["register"]), (&json!("Yes, 9 devices"), &json!("This program"), &json!(true), &json!(true)));
}

// ------------------------------------------------------------------- register again

#[tokio::test(start_paused = true)]
async fn register_again_is_two_calls_and_nothing_between() {
    let d = Desk::already().await;
    let c = d.check().await;
    assert_eq!((&c["again"], &c["can"]), (&json!(true), &json!(true)));
    let c = d.ok("register_again_check", at(ACCOUNT)).await;
    assert_eq!((&c["can"], &c["type"], &c["backup"]["name"]), (&json!(true), &json!("EA-1"), &json!("example")));
    d.stand.forget();
    // Others wait in the line meanwhile.
    let (r, n) = tokio::join!(d.again(" ea-1 "), d.run("notifications", json!({})));
    assert!(n.is_ok());
    assert_eq!(r.unwrap()["sent"], true);
    let all: Vec<String> = d.stand.asked().iter().map(Asked::call).collect();
    let i = all.iter().position(|c| c == DELETE).unwrap();
    assert_eq!((all[i + 1].as_str(), d.changes().len()), (POST, 2));
    assert_eq!(d.stand.changes()[0].body, json!({ "deviceId": EA1 }));
    assert_eq!(d.stand.changes()[1].body, json!({ "projectType": "C4", "deviceId": EA1, "csAccountId": "7001" }));
    assert_eq!(d.status().await["unfinished"], json!({ "device": EA1, "location": MAIN }));
    let kept = std::fs::read_to_string(d.dir.path().join("ovrc/unfinished.json")).unwrap();
    assert!(!kept.contains("Lake") && !kept.contains("EA-1"), "ids only");
    assert_eq!(d.ok("register_state", json!({ "device": EA1, "location": MAIN })).await["done"], true);
    assert_eq!(d.status().await["unfinished"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn what_register_again_needs() {
    // Never just in case.
    let d = Desk::on();
    d.was_through_ovrc();
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    backup(&d.ctx, 10);
    let c = d.ok("register_again_check", at(ACCOUNT)).await;
    assert!(c["can"] == false && c["why_not"].as_str().unwrap().contains("Press \"Register\" first"));
    for typed in ["EA-1", ""] {
        assert!(d.again(typed).await.is_err());
    }
    assert!(d.changes().is_empty());

    type Do = Box<dyn Fn(&Desk)>;
    let cases: Vec<(&str, &str, Do)> = vec![
        ("Connect to this controller", "cannot_register", Box::new(|d| connected(&d.ctx, None))),
        ("Connect to this controller", "cannot_register", Box::new(|d| connected(&d.ctx, Some(("control4_ea1_000FFF0000DD", "x", 1))))),
        ("Remote System", "cannot_register", Box::new(|d| remotely(&d.ctx))),
        ("Make a backup first", "needs_backup", Box::new(|d| backup(&d.ctx, 61))),
        ("registered already", "cannot_register", Box::new(|d| d.stand.change(|w| { w.account["hasRegisteredController"] = json!(true); w.account["commonName"] = json!(EA1_NAME) }))),
        ("has a controller already", "account_taken", Box::new(|d| d.stand.change(|w| w.accounts["data"][2]["commonName"] = json!("control4_ea1_000FFF0000BB")))),
    ];
    for (why, code, change) in cases {
        let d = Desk::already().await;
        let yes = d.ok("register_again_check", at(ACCOUNT)).await["yes"].clone();
        assert!(yes.is_string());
        change(&d);
        let c = d.ok("register_again_check", at(ACCOUNT)).await;
        assert!(c["can"] == false && c["yes"].is_null() && c["why_not"].as_str().unwrap().contains(why), "{why}: {c}");
        let mut a = at(ACCOUNT);
        (a["yes"], a["typed"]) = (yes, json!("EA-1"));
        assert_eq!(d.err("register_again", a).await.code, code, "{why}");
        assert!(d.changes().is_empty());
        assert_eq!(d.status().await["unfinished"], Value::Null);
    }
    let d = Desk::already().await;
    for typed in ["", "EA-3"] {
        assert_eq!(d.again(typed).await.unwrap_err().code, "wrong_name");
    }
    // Without a yes, with the yes of the plain registration, for another account.
    let mut a = at(ACCOUNT);
    a["typed"] = json!("EA-1");
    assert_eq!(d.err("register_again", a.clone()).await.status, 400);
    a["yes"] = d.check().await["yes"].clone();
    assert_eq!(d.err("register_again", a).await.code, "needs_yes");
    assert!(d.ok("register_again_check", at(OTHER)).await["can"] == false);
    // Ten minutes later the way is shut.
    tokio::time::sleep(Duration::from_secs(601)).await;
    assert_eq!(d.ok("register_again_check", at(ACCOUNT)).await["can"], false);
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn register_again_when_something_goes_wrong() {
    // A clear no to the first: nothing changed, nothing more is sent.
    let d = Desk::already().await;
    d.stand.instead(DELETE, Answer::Json(500, message(2500, "")), 1);
    let e = d.again("EA-1").await.unwrap_err();
    assert!(e.message.contains("Nothing was changed"), "{e:?}");
    assert_eq!((d.changes(), d.status().await["unfinished"].clone()), (vec![DELETE.to_string()], Value::Null));

    // No clear answer to the first: the second follows all the same.
    for a in [Answer::Nothing, Answer::Text(502, "<html>".into())] {
        let d = Desk::already().await;
        d.stand.instead(DELETE, a, 1);
        d.stand.change(|w| w.already = false);
        d.again("EA-1").await.unwrap();
        assert_eq!(d.changes(), [DELETE, POST]);
    }
    // No answer to the first, and "registered already" to the second: nobody knows, and that is what it says.
    let d = Desk::already().await;
    d.stand.instead(DELETE, Answer::Nothing, 1);
    let e = d.again("EA-1").await.unwrap_err();
    assert_eq!((e.status, e.code.as_str()), (502, "not_clear"));
    assert!(e.message.contains("not clear whether the controller was unregistered") && e.message.contains("still says not registered") && !e.message.contains("as it was before"), "{e:?}");
    assert!(d.status().await["unfinished"].is_object(), "the note stays");
    let asked: Vec<String> = d.stand.asked().iter().map(Asked::call).collect();
    let last = asked.iter().rposition(|c| c == POST).unwrap();
    assert!(asked[last..].contains(&"GET v2/accounts/automation".to_string()), "the account was read again");
    // The account says registered after all.
    let d = Desk::already().await;
    d.stand.instead(DELETE, Answer::Nothing, 1);
    let mut a = at(ACCOUNT);
    (a["yes"], a["typed"]) = (d.ok("register_again_check", a.clone()).await["yes"].clone(), json!("EA-1"));
    let no = json!({ "account": { "hasRegisteredController": false, "accountName": "Lake House" } });
    d.stand.instead("GET v2/accounts/automation", Answer::Json(200, no), 1);
    d.stand.change(|w| (w.account["hasRegisteredController"], w.account["commonName"]) = (json!(true), json!(EA1_NAME)));
    let e = d.err("register_again", a).await;
    assert!(e.message.contains("is registered now"), "{e:?}");
    assert_eq!(d.status().await["unfinished"], Value::Null);

    // A clear no to the second.
    let d = Desk::already().await;
    d.stand.instead(POST, Answer::Json(500, message(2500, "")), 1);
    let e = d.again("EA-1").await.unwrap_err();
    assert_eq!((e.status, e.code.as_str()), (502, "unregistered_only"));
    assert!(e.message.contains("is unregistered now") && e.message.contains("Your project was not touched"));
    assert!(!e.message.contains("Nothing was changed"), "{}", e.message);
    for a in [Answer::Json(429, json!({})), Answer::Json(500, message(2004, "status code 403")), Answer::Json(403, message(1060, "")), Answer::Json(500, message(2000, "x"))] {
        let d = Desk::already().await;
        d.stand.instead(POST, a, 1);
        let e = d.again("EA-1").await.unwrap_err();
        assert!(e.code == "unregistered_only" && !e.message.contains("Nothing was"), "{}", e.message);
    }
    assert!(d.status().await["unfinished"].is_object());
    d.opened_again();
    assert!(d.status().await["unfinished"].is_object(), "also after the program was closed");
    // The plain registration is the way now.
    d.register().await.unwrap();
    assert_eq!(d.ok("register_state", json!({ "device": EA1, "location": MAIN })).await["done"], true);
    assert_eq!(d.status().await["unfinished"], Value::Null);
    assert_eq!(d.changes(), [DELETE, POST, POST]);

    // No answer to the second: the account will say.
    let d = Desk::already().await;
    d.stand.instead(POST, Answer::Nothing, 1);
    assert_eq!(d.again("EA-1").await.unwrap()["sent"], true);
    assert_eq!(d.changes(), [DELETE, POST]);

    // The sign-in runs out between the two.
    let d = Desk::already().await;
    d.stand.instead(POST, Answer::Json(401, message(401, "")), 1);
    d.stand.instead("GET v1/users/me", Answer::Json(401, message(401, "")), 1);
    d.again("EA-1").await.unwrap();
    assert_eq!((d.changes(), d.logins()), (vec![DELETE.to_string(), POST.into(), POST.into()], 1));
    // ... and a code is wanted.
    let d = Desk::already().await;
    d.stand.instead(POST, Answer::Json(401, message(401, "")), 1);
    d.stand.instead("GET v1/users/me", Answer::Json(401, message(401, "")), 1);
    d.stand.change(|w| (w.codes, w.knows_device) = (1, false));
    let e = d.again("EA-1").await.unwrap_err();
    assert_eq!((e.code.as_str(), d.status().await["step"].clone()), ("unregistered_only", json!("code")));
    assert!(e.message.contains("wants a code"), "{}", e.message);
    // It runs out before the first: once more from there.
    let d = Desk::already().await;
    d.stand.instead(DELETE, Answer::Json(401, message(401, "")), 1);
    d.again("EA-1").await.unwrap();
    assert_eq!(d.changes(), [DELETE, DELETE, POST]);
    // And a no to this call alone, with a sign-in that is good.
    let d = Desk::already().await;
    d.stand.instead(DELETE, Answer::Json(401, message(401, "")), 9);
    let e = d.again("EA-1").await.unwrap_err();
    assert!(e.code == "refused_here" && e.message.contains("Nothing was changed"), "{e:?}");
    assert_eq!((d.changes().len(), d.status().await["signed_in"].clone()), (2, json!(true)));
}

/// What goes wrong before the registration goes out is not a registration that may have happened.
#[tokio::test(start_paused = true)]
async fn one_that_was_never_sent_says_so() {
    for call in ["GET v1/devices/details", "GET v1/automation/controllers", "GET v2/accounts/automation", "GET v1/accounts", "GET v1/control4/status"] {
        let d = Desk::on();
        let mut a = at(ACCOUNT);
        a["yes"] = d.check().await["yes"].clone();
        d.stand.instead(call, Answer::Nothing, 9);
        let e = d.err("register", a).await;
        assert_eq!((e.status, e.code.as_str()), (502, "not_sent"), "{call}: {e:?}");
        assert!(e.message.contains("Nothing was sent"));
        assert!(d.changes().is_empty());
        let s = d.run("register_state", json!({ "device": EA1, "location": MAIN })).await;
        assert!(s.is_err() || s.unwrap()["sent_at"].is_null());
    }
    // Refused with the old sign-in, and no answer to the new one.
    let d = Desk::on();
    d.stand.instead(POST, Answer::Json(401, message(401, "")), 1);
    d.stand.instead("GET v1/users/me", Answer::Json(401, message(401, "")), 1);
    d.stand.instead("POST v1/users/login", Answer::Nothing, 1);
    let e = d.register().await.unwrap_err();
    assert_eq!(e.code, "not_sent", "{e:?}");
    // "Registered already", and then the account does not answer: still that answer, and no other.
    let d = Desk::on();
    d.stand.change(|w| w.already = true);
    let mut a = at(ACCOUNT);
    a["yes"] = d.check().await["yes"].clone();
    d.stand.instead("GET v2/accounts/automation", Answer::Json(200, json!({ "account": { "hasRegisteredController": false, "accountName": "Lake House" } })), 1);
    d.stand.instead("GET v2/accounts/automation", Answer::Nothing, 9);
    let e = d.err("register", a).await;
    assert_eq!((e.code.as_str(), detail(&e)), ("already_registered", json!({ "again": false })));
}

/// Whoever looks meanwhile (an AI, another window) does not use up the yes of the person.
#[tokio::test(start_paused = true)]
async fn a_second_look_leaves_the_yes_of_the_first() {
    let d = Desk::on();
    let mut a = at(ACCOUNT);
    a["yes"] = d.check().await["yes"].clone();
    for _ in 0..3 {
        d.check().await;
    }
    d.ok("register", a.clone()).await;
    assert_eq!(d.changes(), [POST]);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(d.run("register", a).await.is_err(), "and it works once");
}

#[tokio::test(start_paused = true)]
async fn nobody_who_goes_away_stops_it_between_the_two() {
    let d = Desk::already().await;
    let mut a = at(ACCOUNT);
    a["yes"] = d.ok("register_again_check", a.clone()).await["yes"].clone();
    a["typed"] = json!("EA-1");
    d.stand.change(|w| w.slow = Duration::from_secs(3));
    let ctx = d.ctx.clone();
    let op = tokio::spawn(async move { dispatch("register_again", a, &ctx).await });
    while !d.changes().contains(&DELETE.to_string()) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    op.abort();
    assert!(op.await.is_err());
    assert_eq!(d.changes(), [DELETE]);
    // Not even a sign-out.
    let out = d.run("sign_out", json!({})).await;
    assert!(out.is_ok());
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(d.changes(), [DELETE, POST]);
}

/// A change of a practice run stops at the one line before the call; nothing of it is written down.
#[tokio::test]
async fn a_practice_run_of_register_again() {
    let d = Desk::already().await;
    let run = Arc::new(c4_ctx::c4_core::guard::Practice::default());
    let e = dispatch("register_again", at(ACCOUNT), &d.ctx.practice(run)).await.unwrap_err();
    assert_eq!(e.code, "practice", "{e:?}");
    assert!(d.changes().is_empty());
    assert_eq!(d.status().await["unfinished"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn the_ten_digit_code_is_the_second_stage() {
    let d = Desk::off();
    assert_eq!(d.err("register_code", json!({ "code_secret": "12345" })).await.status, 400);
    assert_eq!(d.err("register_code", json!({ "code_secret": "12345 67890" })).await.status, 501);
    assert!(d.stand.asked().is_empty());
    let _ = Way::real();
}

/// No answer of any op and no line of the log holds a secret, and the log no name of a customer.
/// In a process of its own: beside other tests the log of one thread misses lines.
#[test]
fn nothing_gives_a_secret_away() {
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", "tests::registering::nothing_gives_a_secret_away_alone"]).output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success() && text.contains("1 passed"), "{text}");
}
#[test]
#[ignore = "run by the test above"]
fn nothing_gives_a_secret_away_alone() {
    use std::io::Write;
    use std::sync::Mutex;
    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<u8>>>);
    impl Write for Log {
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
    let sub = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_writer(move || to.clone()).finish();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
    let mut said = String::new();
    tracing::subscriber::with_default(sub, || {
        rt.block_on(async {
            let d = Desk::off();
            d.stand.change(|w| w.codes = 1);
            let mut told = |r: AreaResult| said += &format!("{r:?}\n");
            told(d.run("sign_in", json!({ "email": EMAIL, "password": "wrong-password" })).await);
            told(d.sign_in().await);
            told(d.run("sign_in_code", json!({ "code_secret": "999999" })).await);
            told(d.run("sign_in_code", json!({ "code_secret": CODE })).await);
            told(d.run("dealer_code", json!({ "code_secret": DEALER_CODE })).await);
            for o in OPS.iter().filter(|o| !o.write) {
                told(d.run(o.name, json!({ "device": EA1, "id": EA1, "location": MAIN, "customer": LAKE, "account": ACCOUNT })).await);
            }
            told(d.with_yes("restart", json!({ "device": SWITCH })).await);
            told(d.with_yes("outlet_set", json!({ "device": WATTBOX, "outlet": 1, "do": "off" })).await);
            told(d.register().await);
            d.stand.runs_out();
            told(d.run("customers", json!({ "again": true })).await);
            told(d.run("sign_out", json!({})).await);
        })
    });
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("POST v1/devices/reset") && log.contains("POST v2/accounts/automation/registration") && log.contains("wattbox/outlet/off"), "changes are written down: {log}");
    for s in [PASSWORD, "wrong-password", TOKEN, DEVICE_TOKEN, APP_KEY, CODE, DEALER_CODE, "NEXT-1", "***-***"] {
        assert!(!said.contains(s), "an answer holds {s}");
        assert!(!log.contains(s), "the log holds {s}");
    }
    for s in ["Lake", "Maple", "Rack Switch", "Example Street", EMAIL] {
        assert!(!log.contains(s), "the log holds {s}");
    }
}
