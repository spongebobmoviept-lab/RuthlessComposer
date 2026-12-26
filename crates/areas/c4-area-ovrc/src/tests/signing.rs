//! Signing in, staying signed in, and never twice in a row by itself.
use super::*;
use crate::account::{key_in, pasted, scripts};
use crate::store;
use crate::wire::Secret;
use std::sync::atomic::Ordering;
use std::time::Duration;

fn bodies(d: &Desk, call: &str) -> Vec<Value> {
    d.stand.asked().iter().filter(|a| a.call() == call).map(|a| a.body.clone()).collect()
}

#[tokio::test(start_paused = true)]
async fn email_and_password() {
    let d = Desk::off();
    let s = d.status().await;
    assert_eq!(s, json!({ "signed_in": false, "signing": false, "questions": [], "user": null, "since": null, "step": null, "why": null, "browser_only": false, "keep": true, "kept_in": null, "store": true, "store_is": "keyring", "dealer_code": false, "takeovers": [], "unfinished": null, "password_way": true, "second_step": false }));
    let e = d.err("customers", json!({})).await;
    assert_eq!((e.status, e.code.as_str(), detail(&e)), (401, "not_signed_in", json!({ "step": null })));
    assert!(e.message.contains("Nobody is signed in to OvrC"));
    assert!(d.stand.asked().is_empty());

    let s = d.sign_in().await.unwrap();
    assert_eq!((&s["signed_in"], &s["user"], &s["kept_in"], &s["step"], &s["keep"]), (&json!(true), &json!(EMAIL), &json!("keyring"), &Value::Null, &json!(true)));
    assert!(s["since"].as_u64().unwrap() > 1_700_000_000_000);
    assert_eq!(bodies(&d, "POST v1/users/login"), [json!({ "username": EMAIL, "password": PASSWORD })]);
    d.ok("customers", json!({})).await;
    assert_eq!(d.stand.asked().last().unwrap().header("Authorization"), Some("Bearer MADE-UP-TOKEN-2"));
    // A nothing-typed is not sent.
    for a in [json!({}), json!({ "email": EMAIL }), json!({ "password": "x" }), json!({ "email": " ", "password": "x" })] {
        assert_eq!(d.err("sign_in", a).await.status, 400);
    }
    assert_eq!(d.logins(), 1);
}

#[tokio::test(start_paused = true)]
async fn codes_until_there_is_no_next_step() {
    let d = Desk::off();
    d.stand.change(|w| w.codes = 2);
    let s = d.sign_in().await.unwrap();
    assert_eq!((&s["signed_in"], &s["step"], &s["second_step"], &s["user"]), (&json!(false), &json!("code"), &json!(true), &json!(EMAIL)));
    assert_eq!(s["how"], "OvrC sent a code to the phone that ends in 0112.");
    assert_eq!(d.drawer.text(), "", "nothing is kept before it is finished");
    // The token beside a next step is not used.
    let e = d.err("customers", json!({})).await;
    assert_eq!((e.code.as_str(), &detail(&e)["step"]), ("not_signed_in", &json!("code")));

    let e = d.err("sign_in_code", json!({ "code_secret": "999999" })).await;
    assert_eq!((e.status, e.code.as_str(), &detail(&e)["ovrc_says"]), (401, "sign_in_refused", &json!("Wrong, says the made-up OvrC")));
    assert_eq!(d.status().await["step"], "code");
    let s = d.ok("sign_in_code", json!({ "code_secret": " 123 456 " })).await;
    assert_eq!((&s["signed_in"], &s["step"]), (&json!(false), &json!("code")), "one more code");
    let s = d.ok("sign_in_code", json!({ "code_secret": CODE })).await;
    assert_eq!((&s["signed_in"], &s["step"], &s["kept_in"]), (&json!(true), &Value::Null, &json!("keyring")));

    assert_eq!(bodies(&d, "POST v1/users/mfasendtoken"), [json!({ "nextActionId": "NEXT-1" }), json!({ "nextActionId": "NEXT-2" })]);
    assert_eq!(bodies(&d, "POST v1/users/mfaverifytoken").last().unwrap(), &json!({ "nextActionId": "NEXT-2", "mfaCode": CODE, "rememberDevice": true }));
    assert_eq!(d.logins(), 1);
    d.ok("customers", json!({})).await;
    assert_eq!(d.stand.asked().last().unwrap().header("x-Device-Token"), Some(DEVICE_TOKEN));

    // The next sign-in sends the device token along, and no code is wanted.
    d.runs_out_later();
    d.ok("customers", json!({ "again": true })).await;
    let login = d.stand.asked().into_iter().rfind(|a| a.call() == "POST v1/users/login").unwrap();
    assert_eq!(login.header("x-Device-Token"), Some(DEVICE_TOKEN));
    assert_eq!(d.logins(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_new_code_and_a_step_that_never_ends() {
    let d = Desk::off();
    d.stand.change(|w| w.codes = 90);
    d.sign_in().await.unwrap();
    d.ok("sign_in_code", json!({ "again": true })).await;
    assert_eq!((d.logins(), d.stand.count("POST v1/users/mfasendtoken")), (1, 2));
    let mut n = 0;
    while d.run("sign_in_code", json!({ "code_secret": CODE })).await.is_ok() {
        n += 1;
        assert!(n < 9);
    }
    assert_eq!(n, 4, "five rounds in one sign-in");
}

#[tokio::test(start_paused = true)]
async fn a_next_step_counts_whatever_the_status_says() {
    for http in [200, 400, 401, 403] {
        let d = Desk::off();
        d.stand.instead("POST v1/users/login", Answer::Json(http, json!({ "nextActionId": "NEXT-1", "nextActionType": "mfa" })), 1);
        let s = d.sign_in().await.unwrap();
        assert_eq!((&s["step"], &s["how"]), (&json!("code"), &json!("OvrC sent a code.")), "{http}");
    }
}

#[tokio::test(start_paused = true)]
async fn terms_and_unknown_steps_are_for_a_person_on_ovrcs_page() {
    for (kind, step) in [("termsOfServiceUpdate", "terms"), ("somethingNew", "other")] {
        let d = Desk::off();
        d.stand.instead("POST v1/users/login", Answer::Json(200, json!({ "accessToken": "NOT-THIS", "nextActionId": "NEXT-1", "nextActionType": kind })), 1);
        let s = d.sign_in().await.unwrap();
        assert_eq!((&s["signed_in"], &s["step"]), (&json!(false), &json!(step)));
        assert!(s["why"].as_str().unwrap().contains("OvrC's own page"));
        // "Sign in again": with what is still held, nothing is typed.
        let s = d.ok("sign_in", json!({ "again": true })).await;
        assert_eq!((&s["signed_in"], &s["step"], d.logins()), (&json!(true), &Value::Null, 2));
        assert_eq!(d.stand.count("POST v1/users/accepttermsofservice"), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn ovrc_wants_a_browser() {
    let turnstile = json!({ "message": { "code": 400, "title": "x", "description": "Turnstile check is missing" } });
    for a in [Answer::Text(403, "<!DOCTYPE html>".into()), Answer::Json(400, turnstile)] {
        let d = Desk::off();
        d.stand.instead("POST v1/users/login", a, 1);
        let e = d.sign_in().await.unwrap_err();
        assert_eq!((e.status, e.code.as_str()), (502, "browser_wanted"));
        assert!(e.message.contains("use OvrC in the browser") && !e.message.contains("cURL"));
        assert_eq!((d.logins(), d.drawer.text()), (1, String::new()));
    }
    let d = Desk::off();
    d.stand.instead("POST v1/users/login", Answer::Json(200, json!({ "hello": 1 })), 1);
    assert_eq!(d.sign_in().await.unwrap_err().code, "strange_answer");
}

/// The network of a hotel, a server that is down, files that do not come: never "OvrC wants a browser", and never
/// "the web page changed".
#[tokio::test(start_paused = true)]
async fn trouble_with_the_network_is_called_that() {
    let html = || "<html><form>Welcome to the Example Hotel</form></html>".to_string();
    for a in [Answer::Text(503, html()), Answer::Text(200, html()), Answer::Text(404, html()), Answer::Text(502, html()), Answer::Nothing] {
        let d = Desk::off();
        d.stand.instead("POST v1/users/login", a, 1);
        let e = d.sign_in().await.unwrap_err();
        assert_eq!((e.status, e.code.as_str()), (504, "no_answer"), "{e:?}");
    }
    let cases = [("GET /", Answer::Text(200, html())), ("GET /", Answer::Nothing), ("GET /", Answer::Text(503, html())), ("GET /index-2.js", Answer::Nothing), ("GET /index-2.js", Answer::Text(200, html())), ("GET /index-2.js", Answer::Text(504, String::new()))];
    for (call, a) in cases {
        let d = Desk::off();
        d.stand.instead(call, a, 9);
        let e = d.sign_in().await.unwrap_err();
        assert_eq!((e.status, e.code.as_str(), d.logins()), (502, "cannot_reach", 0), "{call}: {e:?}");
    }
}

/// One stray answer signs nobody out: not a login that got none, not one call that says no.
#[tokio::test(start_paused = true)]
async fn one_stray_answer_signs_nobody_out() {
    for a in [Answer::Text(503, "<html>".into()), Answer::Nothing, Answer::Json(429, json!({})), Answer::Text(200, "<html>".into())] {
        let d = Desk::on();
        d.stand.runs_out();
        d.stand.instead("POST v1/users/login", a.clone(), 1);
        for _ in 0..3 {
            let e = d.err("customers", json!({})).await;
            assert_eq!((e.status, e.code.as_str()), (504, "no_answer"), "{e:?}");
        }
        assert_eq!((d.logins(), d.status().await["signed_in"].clone()), (1, json!(true)), "not again at once");
        // A minute later it goes on by itself.
        tokio::time::sleep(Duration::from_secs(61)).await;
        d.ok("customers", json!({})).await;
        assert_eq!(d.logins(), 2);
        // Twice in a row: a person has to press the button. Nothing of that outlasts the program.
        let d = Desk::on();
        d.stand.runs_out();
        d.stand.instead("POST v1/users/login", a, 2);
        d.err("customers", json!({})).await;
        tokio::time::sleep(Duration::from_secs(61)).await;
        for _ in 0..5 {
            let e = d.err("customers", json!({})).await;
            assert_eq!((e.code.as_str(), &detail(&e)["step"]), ("not_signed_in", &json!("again")));
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
        assert_eq!(d.logins(), 2, "and no third one by itself");
        assert!(!d.drawer.text().contains("again"));
        d.opened_again();
        d.ok("customers", json!({})).await;
        assert_eq!((d.logins(), d.status().await["signed_in"].clone()), (3, json!(true)));
    }
    // One call says no, with an old sign-in and with a new one. The rest goes on.
    for fresh in [false, true] {
        for no in [Answer::Json(401, message(401, "")), Answer::Json(403, json!({ "message": "Forbidden" })), Answer::Text(403, "<html>".into())] {
            let d = Desk::on();
            if fresh {
                d.sign_in().await.unwrap();
            }
            d.stand.forget();
            for call in ["GET v1/control4/status", "GET v1/control4/registrationinfo"] {
                d.stand.instead(call, no.clone(), 99);
            }
            for _ in 0..3 {
                let c = d.ok("controller", json!({ "device": EA1, "location": MAIN })).await;
                assert_eq!(c["director"]["is"], "unknown", "{c}");
                d.ctx.invalidate("");
            }
            d.stand.instead("GET v2/users/notifications", no.clone(), 99);
            assert_eq!(d.err("notifications", json!({})).await.code, "refused_here");
            d.ok("customers", json!({ "again": true })).await;
            assert_eq!((d.logins(), d.status().await["signed_in"].clone()), (0, json!(true)));
        }
    }
    // Refused everywhere, right after a new sign-in: that is the end, as before.
    let d = Desk::on();
    d.sign_in().await.unwrap();
    d.stand.runs_out();
    assert_eq!(detail(&d.err("customers", json!({})).await)["step"], "again");
    assert_eq!(d.logins(), 1);
    // What an earlier build wrote down does not keep anybody out.
    let d = Desk::on();
    let who = json!({ "email": EMAIL, "password": PASSWORD, "since": 5, "stopped": { "step": "again", "why": "OvrC did not answer when the program signed in again." } });
    d.drawer.has.lock().unwrap().insert(store::ACCOUNT.into(), who.to_string().into_bytes());
    d.ok("customers", json!({})).await;
}

#[tokio::test(start_paused = true)]
async fn the_status_says_that_it_signs_in_again() {
    let d = Desk::on();
    d.status().await;
    d.stand.runs_out();
    d.stand.change(|w| w.slow = Duration::from_secs(1));
    let look = async {
        let mut seen = Vec::new();
        for _ in 0..14 {
            seen.push(d.status().await["signing"] == true);
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        seen
    };
    let (r, seen) = tokio::join!(d.run("customers", json!({})), look);
    assert!(r.is_ok() && !seen[0] && seen.contains(&true) && !seen[13], "{seen:?}");
}

#[tokio::test(start_paused = true)]
async fn a_wrong_password_is_tried_once_and_not_kept() {
    let d = Desk::off();
    let e = d.err("sign_in", json!({ "email": EMAIL, "password": "wrong-one" })).await;
    assert_eq!((e.status, e.code.as_str(), detail(&e)), (401, "sign_in_refused", json!({ "ovrc_says": "Wrong, says the made-up OvrC" })));
    assert_eq!((d.logins(), d.drawer.text()), (1, String::new()));
    assert_eq!(d.status().await["signed_in"], false);
    // What OvrC says is left out when a secret or the email stands in it.
    for s in [format!("no user {EMAIL}"), "bad password wrong-one".into()] {
        d.stand.instead("POST v1/users/login", Answer::Json(401, json!({ "message": { "description": s } })), 1);
        assert_eq!(detail(&d.err("sign_in", json!({ "email": EMAIL, "password": "wrong-one" })).await), json!({ "ovrc_says": null }));
    }
    d.stand.instead("POST v1/users/login", Answer::Json(401, json!({ "message": { "description": "x".repeat(900) } })), 1);
    assert_eq!(detail(&d.err("sign_in", json!({ "email": EMAIL, "password": "wrong-one" })).await)["ovrc_says"].as_str().unwrap().len(), 200);
    // Somebody who is signed in stays so when he mistypes another one.
    let d = Desk::on();
    d.err("sign_in", json!({ "email": "other@example.invalid", "password": "wrong-one" })).await;
    assert_eq!(d.status().await["user"], EMAIL);
    d.ok("customers", json!({})).await;
}

fn files(dir: &std::path::Path, out: &mut String) {
    for f in std::fs::read_dir(dir).unwrap().flatten() {
        if f.path().is_dir() { files(&f.path(), out) } else { *out += &String::from_utf8_lossy(&std::fs::read(f.path()).unwrap()) }
    }
}

#[tokio::test(start_paused = true)]
async fn where_it_is_kept() {
    // On: in the store, in three entries, and nowhere else.
    let d = Desk::off();
    d.stand.change(|w| w.codes = 1);
    d.sign_in().await.unwrap();
    d.ok("sign_in_code", json!({ "code_secret": CODE })).await;
    let mut names: Vec<_> = d.drawer.has.lock().unwrap().keys().cloned().collect();
    names.sort();
    assert_eq!(names, [store::ACCOUNT, store::DEVICE, store::TOKEN]);
    assert!([EMAIL, PASSWORD, "MADE-UP-TOKEN-2", APP_KEY, DEVICE_TOKEN].iter().all(|s| d.drawer.text().contains(s)));
    let mut disk = String::new();
    files(d.dir.path(), &mut disk);
    assert_eq!(disk, "", "nothing in a file");

    // Off: nothing is written, and what an earlier sign-in left goes too.
    let s = d.ok("sign_in", json!({ "email": EMAIL, "password": PASSWORD, "keep": false })).await;
    assert_eq!((&s["keep"], &s["kept_in"], &s["signed_in"]), (&json!(false), &json!("memory"), &json!(true)));
    assert_eq!(d.drawer.text(), "");
    d.ok("customers", json!({})).await;
    // Its token runs out: the window comes back. The password was only for the one sign-in.
    d.stand.runs_out();
    let n = d.logins();
    let e = d.err("notifications", json!({})).await;
    assert_eq!((e.code.as_str(), &detail(&e)["step"], d.logins()), ("not_signed_in", &json!("password"), n));
    assert_eq!((d.status().await["user"].clone(), d.drawer.text()), (json!(EMAIL), String::new()));
    d.opened_again();
    assert_eq!(d.status().await["user"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn a_computer_without_a_password_store() {
    // It answers, and has no keyring to put anything in: said before anybody signs in.
    let d = Desk::off();
    d.drawer.nowhere.store(true, Ordering::SeqCst);
    assert_eq!(d.status().await["store"], false);
    let s = d.sign_in().await.unwrap();
    assert_eq!((&s["kept_in"], &s["store"], &s["keep"]), (&json!("memory"), &json!(false), &json!(true)));
    d.ok("sign_out", json!({})).await;

    let d = Desk::off();
    d.drawer.closed.store(true, Ordering::SeqCst);
    assert_eq!(d.status().await["store"], false);
    let s = d.sign_in().await.unwrap();
    assert_eq!((&s["signed_in"], &s["kept_in"], &s["store"], &s["keep"]), (&json!(true), &json!("memory"), &json!(false), &json!(true)));
    // It goes on by itself all the same, until the program closes.
    d.runs_out_later();
    d.ok("customers", json!({})).await;
    assert_eq!(d.logins(), 2);
    let mut disk = String::new();
    files(d.dir.path(), &mut disk);
    assert_eq!(disk, "");
    d.ok("sign_out", json!({})).await;
    d.sign_in().await.unwrap();
    d.opened_again();
    assert_eq!(d.status().await["signed_in"], false);
}

#[tokio::test(start_paused = true)]
async fn a_token_too_long_for_the_store() {
    let d = Desk::off();
    d.drawer.most.store(200, Ordering::SeqCst);
    d.stand.instead("POST v1/users/login", Answer::Json(200, json!({ "accessToken": "L".repeat(300) })), 1);
    d.stand.change(|w| w.token = "L".repeat(300));
    let s = d.sign_in().await.unwrap();
    assert_eq!(s["kept_in"], "keyring");
    assert!(!d.drawer.text().contains("LLLL") && d.drawer.text().contains(PASSWORD));
    d.ok("customers", json!({})).await;
    d.opened_again();
    assert_eq!(d.status().await["signed_in"], true);
    d.ok("customers", json!({})).await;
    assert_eq!(d.logins(), 2, "the rest is enough to sign in again");
}

#[tokio::test(start_paused = true)]
async fn the_program_starts_again() {
    let d = Desk::on();
    let s = d.status().await;
    assert_eq!((&s["signed_in"], &s["user"], &s["since"]), (&json!(true), &json!(EMAIL), &json!(1_767_323_045_000u64)));
    assert!(d.stand.asked().is_empty(), "status asks nobody");
    d.ok("customers", json!({})).await;
    assert_eq!(d.logins(), 0);
    // No token, but the rest: one sign-in.
    d.drawer.has.lock().unwrap().remove(store::TOKEN);
    d.opened_again();
    d.ok("customers", json!({})).await;
    assert_eq!(d.logins(), 1);
}

#[tokio::test(start_paused = true)]
async fn it_runs_out_in_the_middle_of_three_and_nobody_notices() {
    let d = Desk::on();
    d.stand.change(|w| w.slow = Duration::from_millis(500));
    d.stand.runs_out();
    let (a, b, c) = tokio::join!(d.run("customers", json!({})), d.run("notifications", json!({})), d.run("customers", json!({ "search": "maple" })));
    assert!(a.is_ok() && b.is_ok() && c.is_ok());
    assert_eq!(d.logins(), 1);
    let login = d.stand.asked().into_iter().find(|a| a.call() == "POST v1/users/login").unwrap();
    assert_eq!((login.header("x-Device-Token"), login.header("Authorization")), (Some(DEVICE_TOKEN), None));
    assert!(d.drawer.text().contains("MADE-UP-TOKEN-2"), "the new one is kept");
    let s = d.status().await;
    assert_eq!((&s["signed_in"], &s["since"]), (&json!(true), &json!(1_767_323_045_000u64)));
    // An old key looks like that too.
    d.stand.instead("GET v2/users/notifications", Answer::Json(403, json!({ "message": "Forbidden" })), 1);
    d.drawer.has.lock().unwrap().insert(store::TOKEN.into(), json!({ "token": TOKEN, "key": "old", "at": 5 }).to_string().into_bytes());
    d.opened_again();
    d.ok("notifications", json!({})).await;
    assert_eq!(d.logins(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_change_after_a_401_goes_out_once_more_and_only_once() {
    let d = Desk::on();
    d.ok("device", json!({ "id": SWITCH })).await;
    d.stand.instead("POST v1/devices/reset", Answer::Json(401, message(401, "")), 1);
    d.with_yes("restart", json!({ "device": SWITCH })).await.unwrap();
    assert_eq!((d.changes().len(), d.logins()), (2, 0));
    // The sign-in runs out just then.
    let d = Desk::on();
    let ask = d.asks("restart", json!({ "device": SWITCH })).await;
    d.stand.instead("GET v1/devices/details", Answer::Json(200, json!({ "deviceId": "x" })), 0);
    d.stand.instead("POST v1/devices/reset", Answer::Json(401, message(401, "")), 1);
    d.stand.instead("GET v1/users/me", Answer::Json(401, message(401, "")), 1);
    d.run("answer", json!({ "ask": ask, "yes": true })).await.unwrap();
    assert_eq!((d.changes().len(), d.logins()), (2, 1));

    let d = Desk::on();
    d.stand.instead("POST v1/devices/reset", Answer::Json(401, message(401, "")), 9);
    let e = d.with_yes("restart", json!({ "device": SWITCH })).await.unwrap_err();
    assert_eq!((e.code.as_str(), d.status().await["signed_in"].clone()), ("refused_here", json!(true)));
    assert_eq!((d.changes().len(), d.logins()), (2, 0), "no again, with a sign-in that is good: the end");
}

/// After a quiet sign-in that did not work, none runs before a person did something.
#[tokio::test(start_paused = true)]
async fn no_loop() {
    let refusal = Answer::Json(401, json!({ "message": { "description": "no" } }));
    let next = |t: &str| Answer::Json(200, json!({ "nextActionId": "NEXT-1", "nextActionType": t }));
    let cases = [
        (refusal, "password", false),
        (next("mfa"), "code", true),
        (next("termsOfServiceUpdate"), "terms", true),
        (next("news"), "other", true),
        (Answer::Text(403, "<html>".into()), "again", true),
    ];
    for (answer, step, keeps) in cases {
        let d = Desk::on();
        d.stand.runs_out();
        d.stand.change(|w| w.codes = 1);
        d.stand.change(|w| w.knows_device = false);
        d.stand.instead("POST v1/users/login", answer, 1);
        for _ in 0..10 {
            let e = d.err("customers", json!({})).await;
            assert_eq!((e.status, e.code.as_str(), &detail(&e)["step"]), (401, "not_signed_in", &json!(step)));
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        let s = d.status().await;
        assert_eq!((&s["signed_in"], &s["step"], &s["user"]), (&json!(false), &json!(step), &json!(EMAIL)));
        assert!(!s["why"].as_str().unwrap().is_empty());
        d.opened_again();
        d.err("customers", json!({})).await;
        assert_eq!(d.status().await["step"], step, "also after the program was closed");
        d.beside().err("customers", json!({})).await;
        assert_eq!((d.logins(), d.stand.count("POST v1/users/mfasendtoken")), (1, 0), "{step}: one login, no code sent");
        assert_eq!(d.drawer.text().contains(PASSWORD), keeps, "{step}");
        assert!(d.drawer.text().contains(EMAIL));

        // A person goes on, and never types the password unless it was refused.
        d.stand.change(|w| w.codes = if step == "code" { 1 } else { 0 });
        let s = match step {
            "password" => {
                assert_eq!(d.err("sign_in", json!({ "again": true })).await.status, 400);
                d.sign_in().await.unwrap()
            }
            "code" => {
                let s = d.ok("sign_in_code", json!({ "again": true })).await;
                assert_eq!((&s["step"], &s["how"]), (&json!("code"), &json!("OvrC sent a code to the phone that ends in 0112.")));
                d.ok("sign_in_code", json!({ "code_secret": CODE })).await
            }
            _ => d.ok("sign_in", json!({ "again": true })).await,
        };
        assert_eq!((&s["signed_in"], &s["step"], &s["why"]), (&json!(true), &Value::Null, &Value::Null), "{step}");
        d.ok("customers", json!({})).await;
        // From here on it goes on by itself again.
        d.stand.change(|w| w.codes = 0);
        d.runs_out_later();
        d.ok("notifications", json!({})).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_code_card_after_a_quiet_stop_uses_the_step_that_waits() {
    let d = Desk::on();
    d.stand.runs_out();
    d.stand.change(|w| (w.codes, w.knows_device) = (1, false));
    d.err("customers", json!({})).await;
    d.ok("sign_in_code", json!({ "again": true })).await;
    assert_eq!((d.logins(), d.stand.count("POST v1/users/mfasendtoken")), (1, 1));
    // Ten minutes later it is over: from the start, and nobody asks for the password.
    tokio::time::sleep(Duration::from_secs(601)).await;
    let e = d.err("sign_in_code", json!({ "code_secret": CODE })).await;
    assert_eq!(e.status, 409);
    assert_eq!(d.status().await["step"], "code");
    d.ok("sign_in_code", json!({ "again": true })).await;
    assert_eq!(d.logins(), 2);
    assert_eq!(d.ok("sign_in_code", json!({ "code_secret": CODE })).await["signed_in"], true);
}

#[tokio::test(start_paused = true)]
async fn another_window_signed_in_or_out() {
    let (a, d) = { let a = Desk::on(); let d = a.beside(); (a, d) };
    d.status().await;
    a.stand.runs_out();
    a.ok("customers", json!({})).await;
    assert_eq!(a.logins(), 1);
    d.ok("customers", json!({})).await;
    assert_eq!(a.logins(), 1, "its token is used");
    a.ok("sign_out", json!({})).await;
    d.stand.runs_out();
    assert_eq!(detail(&d.err("notifications", json!({})).await)["step"], Value::Null);
    assert_eq!((d.logins(), d.status().await["user"].clone()), (1, Value::Null));
    // And in again: seen after a moment, without pressing anything.
    a.sign_in().await.unwrap();
    tokio::time::sleep(Duration::from_secs(11)).await;
    assert_eq!(d.status().await["signed_in"], true);
}

#[tokio::test(start_paused = true)]
async fn not_allowed_is_not_signed_out() {
    let d = Desk::on();
    d.stand.instead("GET v2/users/notifications", Answer::Json(403, message(1060, "")), 9);
    for _ in 0..3 {
        let e = d.err("notifications", json!({})).await;
        assert_eq!((e.status, e.code.as_str()), (403, "not_allowed"));
    }
    assert_eq!((d.logins(), d.stand.count("GET v2/users/notifications")), (0, 1), "not asked again");
    assert_eq!(d.status().await["signed_in"], true);
}

#[tokio::test(start_paused = true)]
async fn sign_out_forgets_all_of_it() {
    let d = Desk::on();
    d.ok("customers", json!({})).await;
    d.stand.forget();
    assert_eq!(d.ok("sign_out", json!({})).await, json!({ "signed_in": false }));
    assert_eq!(d.drawer.text(), "");
    let s = d.status().await;
    assert_eq!((&s["signed_in"], &s["user"], &s["dealer_code"]), (&json!(false), &Value::Null, &json!(true)), "the dealer code is a setting");
    assert_eq!(d.err("customers", json!({})).await.code, "not_signed_in");
    assert_eq!(d.err("sign_in", json!({ "again": true })).await.status, 400);
    // OvrC is told once, with the old sign-in, and nothing else goes out.
    let out = d.stand.asked();
    assert_eq!((out.len(), out[0].call().as_str(), &out[0].body, out[0].header("authorization").is_some()), (1, "POST v1/users/logout", &json!({}), true));
    // In the middle of a quiet sign-in: what comes out of it is not written down any more.
    let d = Desk::on();
    d.stand.runs_out();
    d.stand.change(|w| w.slow = Duration::from_secs(1));
    let (read, out) = tokio::join!(d.run("customers", json!({})), async { tokio::time::sleep(Duration::from_millis(4000)).await; d.run("sign_out", json!({})).await });
    assert!(read.is_err() && out.is_ok());
    assert_eq!((d.drawer.text(), d.status().await["signed_in"].clone()), (String::new(), json!(false)));
    assert_eq!(d.logins(), 1, "the sign-out came while it ran");
    // A store that does not let go.
    let d = Desk::on();
    d.status().await;
    d.drawer.closed.store(true, Ordering::SeqCst);
    assert!(d.err("sign_out", json!({})).await.message.contains("did not let go"));
}

#[tokio::test(start_paused = true)]
async fn the_key_of_the_web_app() {
    let k = |c: char| c.to_string().repeat(40);
    let url = r#"VITE_API_URL:"https://api.ovrc.com""#;
    let pair = |k: &str| format!(r#"VITE_X_API_KEY:"{k}""#);
    let header = |k: &str| format!(r#"a.defaults.headers.common["X-API-KEY"]="{k}""#);
    assert_eq!(key_in(&main_script(APP_KEY)).as_deref(), Some(APP_KEY));
    assert_eq!(key_in(&format!("{url};{}", header(&k('b')))), Some(k('b')), "the second anchor only");
    assert_eq!(key_in(&format!("{};{};{url}", header(&k('b')), pair(&k('a')))), Some(k('a')));
    assert_eq!(key_in(&pair(&k('a'))), None, "a file without the address of the API is another file");
    assert_eq!(key_in(&format!("{url},{}", pair("tooshort"))), None);
    assert_eq!(key_in(&format!(r#"{url},VITE_INTEROP_X_API_KEY:"{}""#, k('c'))), None);
    assert_eq!(key_in(&format!("{},{}{url}", pair(&k('a')), pair(&k('b')))), Some(k('b')), "the nearest");
    assert_eq!(key_in(&format!("{};{url}{}", header(&k('a')), header(&k('b')))), None, "two different ones");
    assert_eq!(scripts(r#"<script src="a.js"></script><link rel="stylesheet" href="x.css"><link href='/b.js' rel=modulepreload><SCRIPT type=module crossorigin src="https://app.ovrc.com/m.js"></SCRIPT><script src="//evil.example/z.js"></script><script src="/a.js"></script>"#), ["/m.js", "/a.js", "/b.js"]);
    assert_eq!(scripts(&(0..40).map(|n| format!("<script src=/{n}.js></script>")).collect::<String>()).len(), 12);

    // Not found and none from before: no password goes out.
    let d = Desk::off();
    d.stand.instead("GET /index-2.js", Answer::Text(200, "var nothing;".into()), 9);
    let e = d.sign_in().await.unwrap_err();
    assert_eq!((e.status, e.code.as_str(), d.logins()), (502, "key_not_found", 0));
    assert!(d.stand.asked().iter().all(|a| a.host == "app.ovrc.com"));
    // With one from before: that one.
    let d = Desk::on();
    d.stand.instead("GET /", Answer::Nothing, 9);
    d.stand.runs_out();
    d.ok("customers", json!({})).await;
    assert_eq!(d.logins(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_way_out_over_the_browser() {
    let bash = format!("curl 'https://api.ovrc.com/v2/customers?limit=1' -H 'accept: */*' -H 'authorization: Bearer {TOKEN}' -H 'x-api-key: {APP_KEY}' -H 'x-device-token: {DEVICE_TOKEN}' --compressed");
    let cmd = format!("curl ^\"https://api.ovrc.com/v1/x^\" ^\r\n  -H ^\"Authorization: Bearer {TOKEN}^\" ^\r\n  -H ^\"X-API-KEY: {APP_KEY}^\"");
    let ps = format!("Invoke-WebRequest -UseBasicParsing -Uri \"https://api.ovrc.com/v1/x\" `\n-Headers @{{\n\"Authorization\"=\"Bearer {TOKEN}\"\n  \"X-API-KEY\"=\"{APP_KEY}\"\n}}");
    for (t, device) in [(&bash, true), (&cmd, false), (&ps, false)] {
        let k = pasted(t).unwrap();
        assert_eq!((k.token.as_str(), k.key.as_str(), k.device.is_some()), (TOKEN, APP_KEY, device));
    }
    assert!(pasted(&bash.replace("api.ovrc.com", "api.ovrc.com.evil.example")).unwrap_err().message.contains("not a request to api.ovrc.com"));
    assert!(pasted(&bash.replace("x-api-key", "x-other")).unwrap_err().message.contains("no sign-in in it"));
    assert!(pasted("hello").is_err());

    let d = Desk::off();
    let s = d.ok("sign_in_paste", json!({ "text_secret": bash })).await;
    assert_eq!((&s["signed_in"], &s["user"], &s["kept_in"]), (&json!(true), &json!(EMAIL), &json!("keyring")));
    assert_eq!(d.stand.count("GET v1/users/me"), 1);
    assert!(d.drawer.text().contains(TOKEN) && d.drawer.text().contains(DEVICE_TOKEN));
    d.opened_again();
    d.ok("customers", json!({})).await;
    // No password in it: when it runs out, the window comes back.
    d.stand.runs_out();
    assert_eq!(detail(&d.err("notifications", json!({})).await)["step"], "password");
    assert_eq!(d.logins(), 0);
    let d = Desk::off();
    let e = d.err("sign_in_paste", json!({ "text_secret": bash.replace(TOKEN, "OLD") })).await;
    assert_eq!((e.code.as_str(), d.drawer.text()), ("sign_in_refused", String::new()));
}

#[test]
fn a_secret_cannot_be_printed() {
    let s = Secret::new(PASSWORD);
    let k = crate::way::Keys { token: s.clone(), key: s.clone(), device: Some(s.clone()) };
    let kept = store::Kept { who: store::Who { password: Some(s.clone()), ..Default::default() }, token: store::Token { token: s.clone(), key: s.clone(), at: 0 }, device: Some(s) };
    assert!(!format!("{k:?} {kept:?}").contains(PASSWORD));
}
