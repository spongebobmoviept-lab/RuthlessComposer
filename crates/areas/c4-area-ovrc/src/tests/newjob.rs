//! A new job from nothing, and the road back: slice 1 of `native/OVRC-FULL.md`, and section 4 of `native/OVRC-RULES-2.md`.
use super::takeover::{place, program};
use super::*;
use c4_ctx::Run;

const POST: &str = "POST v2/accounts/automation/registration";
const DELETE: &str = "DELETE v2/accounts/automation/registration";
const ON: &str = "POST v1/control4/enabledirector";
const WHO: &str = "PUT v3/customers";
const WHERE: &str = "PUT v2/locations";
/// The other free account of the stand-in.
const MAPLES: &str = "7003";

fn dev() -> Value {
    json!({ "device": EA1, "location": MAIN })
}
fn to(account: &str) -> Value {
    json!({ "device": EA1, "location": MAIN, "account": account })
}
fn off(d: &Desk) {
    d.stand.change(|w| {
        w.director["director"] = json!("disabled");
        w.controller["directorStatus"] = json!("disabled");
    });
}
/// Registered through OvrC on the account 7001, connected on the house's own network, with a backup.
fn registered() -> Desk {
    let d = Desk::on();
    d.stand.change(|w| {
        w.controller["registered"] = json!(true);
        w.account = json!({ "accountName": "Lake House", "commonName": EA1_NAME, "hasRegisteredController": true, "inviteStatus": "NOT_SENT", "projectType": "C4" });
        for a in w.accounts["data"].as_array_mut().unwrap().iter_mut().filter(|a| a["csAccountId"] == 7001) {
            a["commonName"] = json!(EA1_NAME);
        }
    });
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    backup(&d.ctx, 10);
    d
}
/// Nothing in its project, and OvrC says so too.
fn empty(d: &Desk) {
    d.stand.device(EA1, |v| v["c4"] = json!({ "hasProject": false, "status": "OK" }));
    d.stand.change(|w| w.controller["hasProject"] = json!(false));
}

// ------------------------------------------------------------------- the records

#[tokio::test(start_paused = true)]
async fn a_customer_is_changed_whole_and_read_again() {
    let d = Desk::on();
    let c = json!({ "customer": LAKE });
    let v = d.ok("customer_details", c.clone()).await;
    assert_eq!((&v["first"], &v["last"], &v["display"], &v["shared"]), (&json!("Lake"), &json!("House"), &json!("Lake House"), &json!(false)));
    let (email, phone) = (v["email"].clone(), v["phone"].clone());
    let q = d.question("customer_change", json!({ "customer": LAKE, "last": "Cabin" })).await;
    let says = q["says"].as_str().unwrap();
    assert!(says.contains("Last name: \"House\" becomes \"Cabin\".") && says.contains("Shown as: \"Lake House\" becomes \"Lake Cabin\"."), "{says}");
    assert!(d.changes().is_empty());
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["done"], &v["changed"], &v["different"]), (&json!(true), &json!(["last", "display"]), &json!([])));
    // The whole record, with what nobody touched as it was.
    let b = d.body(WHO);
    assert_eq!((&b["customerId"], &b["firstName"], &b["lastName"]), (&json!(LAKE), &json!("Lake"), &json!("Cabin")));
    assert_eq!((b["email"].as_str().unwrap_or(""), b["phone"].as_str().unwrap_or("")), (email.as_str().unwrap(), phone.as_str().unwrap()));
    // What was there before lies in a file only its owner can read.
    let file = d.dir.path().join("ovrc/before-changes.json");
    let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((&kept[0]["what"], &kept[0]["record"]["lastName"]), (&json!("customer"), &json!("House")));
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
    // The same once more: nothing goes out, nobody is asked.
    d.stand.forget();
    let v = d.ok("customer_change", json!({ "customer": LAKE, "last": "Cabin" })).await;
    assert_eq!((&v["sent"], &v["done"]), (&json!(false), &json!(true)));
    // What is no change, and what cannot be one.
    assert_eq!(d.err("customer_change", c).await.status, 400);
    assert_eq!(d.err("customer_change", json!({ "customer": LAKE, "email": "nobody" })).await.status, 400);
    for (k, code) in [("last", 400), ("first", 400)] {
        assert_eq!(d.err("customer_change", json!({ "customer": LAKE, k: "" })).await.status, code);
    }
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_change_that_did_not_take_is_not_called_done() {
    let d = Desk::on();
    // OvrC says yes and leaves the phone as it was.
    d.stand.change(|w| w.drops = Some("phone"));
    let v = d.yes("customer_change", json!({ "customer": LAKE, "phone": "555-0177", "business": "Example Business" })).await;
    assert_eq!((&v["done"], &v["different"]), (&json!(false), &json!(["phone"])));
    assert!(v["says"].as_str().unwrap().contains("Phone"), "{v}");
    // No answer, and it took all the same.
    d.stand.change(|w| w.drops = None);
    d.stand.lose(WHO);
    let v = d.yes("customer_change", json!({ "customer": LAKE, "phone": "555-0177" })).await;
    assert_eq!((&v["done"], &v["clear"]), (&json!(true), &json!(false)));
    // No answer, and it did not. It is never sent a second time by itself.
    d.stand.forget();
    d.stand.instead(WHERE, Answer::Nothing, 1);
    let v = d.yes("location_change", json!({ "location": MAIN, "place": { "job_code": "J-9" } })).await;
    assert_eq!((&v["done"], &v["different"]), (&json!(false), &json!(["job_code"])));
    assert_eq!(d.stand.count(WHERE), 1);
    // OvrC says no.
    d.stand.instead(WHERE, Answer::Json(400, message(1000, "bad")), 1);
    let q = d.question("location_change", json!({ "location": MAIN, "place": { "job_code": "J-9" } })).await;
    assert!(d.says(&q).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn somebody_else_changed_it_meanwhile() {
    let d = Desk::on();
    let q = d.question("location_change", json!({ "location": MAIN, "place": { "name": "Big House" } })).await;
    // The same field: the sentence is another one, so the old yes does not count.
    d.stand.change(|w| w.places.get_mut(MAIN).unwrap()["name"] = json!("Other"));
    assert_eq!(d.says(&q).await.unwrap_err().code, "needs_yes");
    assert!(d.changes().is_empty());
    // Another field: it is read again right before, so that the other change is not undone.
    let q = d.question("location_change", json!({ "location": MAIN, "place": { "name": "Big House" } })).await;
    d.stand.change(|w| w.places.get_mut(MAIN).unwrap()["jobCode"] = json!("J-77"));
    assert_eq!(d.says(&q).await.unwrap()["done"], true);
    assert_eq!(d.body(WHERE)["jobCode"], "J-77");
}

#[tokio::test(start_paused = true)]
async fn a_location_is_changed_whole_and_read_again() {
    let d = Desk::on();
    let v = d.ok("location_details", json!({ "location": MAIN })).await;
    assert_eq!((&v["whole"], &v["missing"], &v["place"]["state"], &v["place"]["timezone"]), (&json!(true), &json!([]), &json!(""), &json!("America/Chicago")));
    let q = d.question("location_change", json!({ "location": MAIN, "place": { "address1": "4 Example Street", "commercial": true } })).await;
    assert!(q["warnings"].to_string().contains("The place on the map stays the old one"), "{q}");
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["done"], &v["changed"]), (&json!(true), &json!(["address1", "commercial"])));
    let b = d.body(WHERE);
    assert_eq!((&b["addressV2"]["address1"], &b["addressV2"]["state"], &b["rescom"], &b["notifyMe"], &b["jobCode"], &b["geometry"]), (&json!("4 Example Street"), &json!("-"), &json!("commercial"), &json!(true), &json!("J-1"), &json!({ "lat": 1.5, "lng": 2.5 })));
    // A field nobody knows, and half a place on the map.
    for p in [json!({ "street": "x" }), json!({ "lat": 1.0 }), json!({ "timezone": "here" }), json!("x")] {
        assert_eq!(d.err("location_change", json!({ "location": MAIN, "place": p })).await.status, 400, "{p}");
    }
    // A record that is not whole is never sent back.
    d.stand.change(|w| drop(w.places.remove(MAIN)));
    d.stand.forget();
    assert_eq!(d.err("location_change", json!({ "location": MAIN, "place": { "name": "X" } })).await.code, "strange_answer");
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn what_can_be_picked_for_a_location() {
    let d = Desk::on();
    let v = d.ok("timezones", json!({})).await;
    let ids: Vec<&str> = v["timezones"].as_array().unwrap().iter().map(|z| z["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["America/Los_Angeles", "America/Denver", "America/Chicago"]);
    assert_eq!(d.ok("providers", json!({ "search": "cable" })).await["providers"], json!(["Made-up Cable"]));
}

// ------------------------------------------------------------------- the Director

#[tokio::test(start_paused = true)]
async fn the_director_is_switched_on_and_watched() {
    let d = Desk::on();
    assert_eq!(d.ok("director_state", dev()).await["on"], true);
    let v = d.ok("director_on", dev()).await;
    assert_eq!((&v["sent"], &v["done"]), (&json!(false), &json!(true)), "it runs already");
    off(&d);
    assert_eq!(d.ok("director_state", dev()).await["on"], false);
    let q = d.question("director_on", dev()).await;
    assert!(q["warnings"].to_string().contains("EA-1 with OS 3.4.3 refused it"));
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["sent"], &v["done"], &v["director"]["on"]), (&json!(true), &Value::Null, &Value::Null), "it is starting, and that is not done");
    assert_eq!(d.body(ON), json!({ "deviceId": EA1 }));
    let mut on = Value::Null;
    for _ in 0..4 {
        on = d.ok("director_state", dev()).await["on"].clone();
    }
    assert_eq!(on, true);
    assert_eq!(d.stand.count(ON), 1);
}

#[tokio::test(start_paused = true)]
async fn a_director_that_cannot_be_switched_on() {
    let d = Desk::on();
    off(&d);
    d.stand.change(|w| w.can_enable = false);
    let q = d.question("director_on", dev()).await;
    let e = d.says(&q).await.unwrap_err();
    assert_eq!(e.code, "device_cannot", "{e:?}");
    assert!(e.message.contains("System Manager"), "it says what to do next: {}", e.message);
    // It is starting already: not a second time.
    d.stand.change(|w| (w.can_enable, w.director["director"], w.starts) = (true, json!("initializing"), 9));
    d.stand.forget();
    assert_eq!(d.err("director_on", dev()).await.status, 409);
    // In another location.
    assert_eq!(d.err("director_on", json!({ "device": EA1, "location": HOME })).await.status, 409);
    assert!(d.changes().is_empty());
}

// ------------------------------------------------------------------- fresh out of the box

#[tokio::test(start_paused = true)]
async fn only_the_program_itself_calls_a_controller_empty() {
    let d = Desk::on();
    empty(&d);
    // OvrC says there is no project. That decides nothing.
    let v = d.ok("box_state", dev()).await;
    assert_eq!((&v["empty"], &v["connected"], &v["ovrc_says"]["is"], &v["clear"]["question"]), (&Value::Null, &json!(false), &json!("no"), &Value::Null));
    for (devices, rooms, agents, is) in [(9, 3, 0, json!(false)), (0, 1, 0, json!(false)), (0, 0, 2, Value::Null), (0, 0, 0, json!(true))] {
        connected(&d.ctx, Some((EA1_NAME, "Lake House", devices)));
        counted(&d.ctx, rooms, agents);
        let v = d.ok("box_state", dev()).await;
        assert_eq!(v["empty"], is, "{devices} {rooms} {agents}: {v}");
        assert_eq!(v["counts"], json!({ "rooms": rooms, "devices": devices, "agents": agents }));
        // It never can, and only for an empty one the question is shown.
        assert_eq!((&v["clear"]["can"], v["clear"]["question"].is_string()), (&json!(false), is == true), "{v}");
        assert!(v["clear"]["why_not"].is_string());
    }
    // As a Remote System, or registered another way: no question.
    remotely(&d.ctx);
    assert_eq!(d.ok("box_state", dev()).await["clear"]["question"], Value::Null);
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 0)));
    d.stand.change(|w| w.controller["registered"] = json!(true));
    let v = d.ok("box_state", dev()).await;
    assert!(v["clear"]["question"].is_null() && v["clear"]["why_not"].as_str().unwrap().contains("Account Services"), "{v}");
    // Another controller is connected.
    connected(&d.ctx, Some(("control4_ea5_000FFF0000AA", "Other", 0)));
    assert_eq!(d.ok("box_state", dev()).await["empty"], Value::Null);
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn clearing_is_refused_at_the_gate_and_no_op_does_it() {
    let d = Desk::on();
    d.status().await;
    for (m, p) in [("POST", "v1/control4/clearproject"), ("POST", "v1/accounts/automation/fixproject"), ("POST", "v2/control4/bootstrapcontroller"), ("POST", "v1/hub/takeover"), ("POST", "v1/wattbox/resetalloutlets")] {
        assert_eq!(crate::wire::gate(m, p).unwrap_err().code, "never_sent", "{p}");
    }
    // Switching the Director on goes one way only.
    assert!(crate::wire::gate("POST", "v1/control4/enabledirector").is_ok());
    for (m, p) in [("PUT", "v1/control4/enabledirector"), ("POST", "v1/control4/enabledirector/"), ("POST", "v1/control4/enabledirector/x"), ("POST", "V1/control4/enabledirector"), ("POST", "v1/control4/enabledirector?x=1"), ("PUT", "v2/locations?x=1"), ("PUT", "v2/locations/patch")] {
        assert_eq!(crate::wire::gate(m, p).unwrap_err().code, "never_sent", "{m} {p}");
    }
    assert!(OPS.iter().all(|o| !o.name.contains("clear") && !o.name.contains("bootstrap")));
}

// ------------------------------------------------------------------- the account

#[tokio::test(start_paused = true)]
async fn all_accounts_without_the_dealer_code() {
    let d = Desk::new(Start { signed_in: true, dealer_code: false });
    assert_eq!(d.ok("account_list", json!({})).await["of"], 0);
    d.stand.change(|w| {
        let row = |name: &str, place: &str, id: &str| json!({ "externalAccountId": id, "accountName": name, "active": true, "projectType": "C4", "locationId": place, "locationName": "Main House", "customerId": LAKE, "registeredController": { "commonName": EA1_NAME }, "requiredAction": { "type": "LINK_LOCATION_TO_ACCOUNT" } });
        w.control4 = vec![row("Maple Lane", HOME, "9001"), row("Lake House", MAIN, "9002")];
    });
    let v = d.ok("account_list", json!({})).await;
    let n = v["accounts"].as_array().unwrap().len();
    assert!(n > 0 && v["of"] == n, "{v}");
    assert_eq!((&v["accounts"][0]["name"], &v["accounts"][0]["need"], &v["accounts"][0]["controller"], &v["accounts"][0]["location"]["id"]), (&json!("Lake House"), &json!("LINK_LOCATION_TO_ACCOUNT"), &json!(EA1_NAME), &json!(MAIN)));
    assert_eq!(d.ok("account_list", json!({ "search": "nobody has this" })).await["accounts"], json!([]));
}

#[tokio::test(start_paused = true)]
async fn moving_to_another_account_is_one_step() {
    let d = registered();
    let q = d.question("account_move", to(MAPLES)).await;
    let says = q["says"].as_str().unwrap();
    assert!(says.contains("off the Control4 account \"Lake House\"") && says.contains("register it to \"Maple Lane\"") && says.contains("Remote access stops"), "{says}");
    assert_eq!(q["type"], "EA-1");
    assert_eq!(d.run("answer", json!({ "ask": q["ask"], "yes": true, "typed": "Maple Lane" })).await.unwrap_err().code, "wrong_name");
    d.stand.forget();
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["sent"], &v["done"], &v["account"]["name"]), (&json!(true), &Value::Null, &json!("Maple Lane")));
    assert_eq!(d.changes(), [DELETE, POST]);
    assert_eq!(d.body(POST), json!({ "projectType": "C4", "deviceId": EA1, "csAccountId": MAPLES }));
    let s = d.ok("register_state", dev()).await;
    assert_eq!(s["done"], true, "{s}");
    // To an account that has a controller.
    let e = d.err("account_move", to("7002")).await;
    assert_eq!(e.code, "account_taken", "{e:?}");
}

#[tokio::test(start_paused = true)]
async fn a_move_is_proven_by_the_list_of_accounts() {
    let d = registered();
    // OvrC takes both, and the controller stays on the old account.
    let q = d.question("account_move", to(MAPLES)).await;
    d.stand.instead(POST, Answer::Json(200, json!({ "data": {} })), 1);
    d.stand.instead(DELETE, Answer::Json(200, json!({ "data": {} })), 1);
    d.says(&q).await.unwrap();
    let s = d.ok("register_state", dev()).await;
    assert_eq!(s["done"], false, "registered, but where: {s}");
    assert!(s["says"].as_str().unwrap().contains("does not show it on the account you picked"), "{s}");
}

#[tokio::test(start_paused = true)]
async fn registering_again_to_the_same_account() {
    let d = registered();
    let q = d.question("account_move", dev()).await;
    assert!(q["says"].as_str().unwrap().contains("to the same one again"), "{q}");
    d.stand.forget();
    d.says(&q).await.unwrap();
    assert_eq!(d.changes(), [DELETE, POST]);
    assert_eq!(d.body(POST)["csAccountId"], "7001");
    assert_eq!(d.ok("register_state", dev()).await["done"], true);
}

#[tokio::test(start_paused = true)]
async fn what_a_move_needs() {
    type Do = fn(&Desk);
    let bad: [(&str, Do); 8] = [
        ("not_via_ovrc", |d| d.stand.change(|w| w.account = json!({ "accountName": "Lake House", "commonName": null, "hasRegisteredController": false, "projectType": "C4" }))),
        ("not_registered", |d| d.stand.change(|w| {
            w.account = json!({ "accountName": "Lake House", "commonName": null, "hasRegisteredController": false, "projectType": "C4" });
            w.controller["registered"] = json!(false);
        })),
        ("invited", |d| d.stand.change(|w| w.account["inviteStatus"] = json!("PENDING"))),
        ("not_connected", |d| connected(&d.ctx, None)),
        ("remote", |d| remotely(&d.ctx)),
        ("needs_backup", |d| backup(&d.ctx, 61)),
        ("needs_address", |d| d.stand.change(|w| w.places.get_mut(MAIN).unwrap()["geometry"] = json!({ "lat": 0, "lng": 0 }))),
        ("cannot_register", |d| off(d)),
    ];
    for (code, f) in bad {
        let d = registered();
        f(&d);
        if code == "cannot_register" {
            connected(&d.ctx, None);
        }
        let e = d.err("account_move", to(MAPLES)).await;
        assert_eq!(e.code, code, "{e:?}");
        assert!(e.message.ends_with("Nothing was sent."), "{}", e.message);
        assert!(d.changes().is_empty());
    }
    // And no dealer code.
    let d = Desk::new(Start { signed_in: true, dealer_code: false });
    d.stand.change(|w| {
        w.controller["registered"] = json!(true);
        w.account = json!({ "accountName": "Lake House", "commonName": EA1_NAME, "hasRegisteredController": true, "inviteStatus": "NOT_SENT", "projectType": "C4" });
    });
    assert_eq!(d.err("account_move", to(MAPLES)).await.code, "needs_dealer_code");
}

#[tokio::test(start_paused = true)]
async fn a_move_that_stops_half_way() {
    // The first step is refused: nothing else goes out.
    let d = registered();
    let q = d.question("account_move", to(MAPLES)).await;
    d.stand.forget();
    d.stand.instead(DELETE, Answer::Json(403, message(403, "")), 1);
    assert!(d.says(&q).await.is_err());
    assert_eq!(d.changes(), [DELETE]);
    // No answer to the first, "registered already" to the second, and the account still has the controller: nothing was moved.
    let d = registered();
    let q = d.question("account_move", to(MAPLES)).await;
    d.stand.forget();
    d.stand.change(|w| w.already = true);
    d.stand.instead(DELETE, Answer::Nothing, 1);
    let e = d.says(&q).await.unwrap_err();
    assert_eq!(e.code, "not_clear", "{e:?}");
    assert!(e.message.contains("still on the account it was on"), "{e:?}");
    assert_eq!(d.changes(), [DELETE, POST], "the second goes out all the same, or the house could stay without remote access");
    // The second is refused: it is unregistered now, and that is said, also after the program was closed.
    let d = registered();
    let q = d.question("account_move", to(MAPLES)).await;
    d.stand.instead(POST, Answer::Json(400, message(1000, "bad")), 9);
    let e = d.says(&q).await.unwrap_err();
    assert_eq!(e.code, "unregistered_only", "{e:?}");
    assert!(e.message.contains("Remote access is off"), "{e:?}");
    d.opened_again();
    assert!(d.status().await["unfinished"].is_object(), "the note stays");
}

#[tokio::test(start_paused = true)]
async fn a_new_account_only_where_it_can_do_no_harm() {
    // With a project on it: not before it was seen to work once.
    let d = Desk::on();
    d.stand.change(|w| w.account = Value::Null);
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    // The free account with the name of this customer comes first.
    let e = d.err("register_new", dev()).await;
    assert_eq!((e.code.as_str(), &detail(&e)["accounts"][0]["id"]), ("account_there", &json!("7001")));
    let mut a = dev();
    a["another"] = json!(true);
    assert_eq!(d.err("register_new", a.clone()).await.code, "only_empty");
    assert_eq!(d.ok("controller", dev()).await["new_account"]["can"], false);
    empty(&d);
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 0)));
    assert_eq!(d.ok("controller", dev()).await["new_account"], json!({ "can": true, "why_not": null }));
    // Without a whole address OvrC does not register.
    d.stand.change(|w| w.places.get_mut(MAIN).unwrap()["addressV2"]["postalCode"] = json!("-"));
    let e = d.err("register_new", a.clone()).await;
    assert_eq!((e.code.as_str(), &detail(&e)["missing"]), ("needs_address", &json!(["postal"])));
    d.stand.change(|w| w.places.get_mut(MAIN).unwrap()["addressV2"]["postalCode"] = json!("00000"));
    let q = d.question("register_new", a.clone()).await;
    // Registered in Composer meanwhile: that is not OvrC's.
    d.stand.change(|w| w.controller["registered"] = json!(true));
    let e = d.says(&q).await.unwrap_err();
    assert_eq!(e.code, "not_via_ovrc");
    assert!(e.message.contains("Account Services"));
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_controller_that_is_not_ovrcs_is_left_alone() {
    let d = Desk::on();
    d.stand.change(|w| w.controller["registered"] = json!(true));
    for op in ["unregister", "account_move", "register_new"] {
        let e = d.err(op, dev()).await;
        assert_eq!(e.code, "not_via_ovrc", "{op}");
        assert!(e.message.contains("Account Services"), "{op}: {}", e.message);
    }
    // Moving it to another location of his does not touch that registration, and says so.
    let q = d.question("device_move", json!({ "device": EA1, "location": HOME })).await;
    assert!(q["warnings"].to_string().contains("not through OvrC"), "{q}");
    assert!(d.changes().is_empty());
}

// ------------------------------------------------------------------- the whole road, and who may walk it

#[tokio::test(start_paused = true)]
async fn from_nothing_to_the_owner_and_back() {
    let d = Desk::on();
    // The customer, the controller by hand, the account, the owner.
    let v = d.yes("customer_new", json!({ "first": "New", "last": "Owner", "email": "owner@example.invalid", "place": place("Home") })).await;
    assert_eq!(v["done"], true);
    let here = |device: &str| json!({ "device": device, "location": NEW_LOCATION });
    assert_eq!(d.ok("location_details", json!({ "location": NEW_LOCATION })).await["whole"], true);
    // By its MAC, with the ID button pressed.
    let attempt = d.ok("hub_find", json!({ "mac": EA5_MAC })).await["attempt"].clone();
    d.stand.change(|w| w.button = true);
    assert_eq!(d.ok("hub_button", json!({ "mac": EA5_MAC, "attempt": attempt })).await["ready"], true);
    let v = d.yes("hub_claim", json!({ "mac": EA5_MAC, "location": NEW_LOCATION, "attempt": attempt })).await;
    assert_eq!(v["done"], true, "{v}");
    let id = v["device"]["id"].as_str().or(v["device"].as_str()).unwrap_or_else(|| panic!("{v}")).to_string();
    assert_eq!(d.ok("controller", here(&id)).await["new_account"]["can"], true);
    let q = d.question("register_new", here(&id)).await;
    assert!(q["warnings"].to_string().contains("First time from this program"));
    d.says(&q).await.unwrap();
    assert_eq!(d.body(POST), json!({ "projectType": "C4", "deviceId": id }));
    let s = d.ok("register_state", here(&id)).await;
    assert_eq!(s["done"], true, "{s}");
    assert!(d.dir.path().join("ovrc/registered-new-once").exists(), "from now on it is known to work");
    // And back: off the account, and out of the location.
    assert_eq!(d.err("device_move", json!({ "device": id })).await.code, "still_registered");
    let q = d.question("unregister", here(&id)).await;
    assert!(q["says"].as_str().unwrap().contains("the customer's app when he is not at home"), "{q}");
    assert!(q["type"].is_string());
    assert_eq!(d.says(&q).await.unwrap()["done"], true);
    assert_eq!(d.yes("device_move", json!({ "device": id })).await["done"], true, "into the inventory");
}

#[tokio::test(start_paused = true)]
async fn the_mail_to_the_owner_is_said_before_it_goes() {
    let d = Desk::on();
    let q = d.question("handoff_send", json!({ "location": MAIN, "email": "owner@example.invalid", "no_assist": true })).await;
    assert!(q["says"].as_str().unwrap().contains("owner@example.invalid") && q["says"].as_str().unwrap().contains("mail"), "{q}");
    assert!(q["warnings"].to_string().contains("Assist is left out"));
}

// The program works on threads of its own, so the clock is the real one.
#[tokio::test]
async fn an_ai_can_ask_and_never_answer() {
    let d = registered();
    let p = program(&d);
    let all = [
        ("customer_change", json!({ "customer": LAKE, "phone": "555-0177" })),
        ("location_change", json!({ "location": MAIN, "place": { "name": "Big House" } })),
        ("account_move", to(MAPLES)),
        ("unregister", dev()),
        ("director_on", dev()),
        ("register_new", json!({ "device": EA1, "location": MAIN, "another": true })),
    ];
    for (op, args) in &all {
        if *op == "register_new" {
            empty(&d);
            d.stand.change(|w| {
                (w.account, w.controller["registered"]) = (Value::Null, json!(false));
                (w.director["director"], w.controller["directorStatus"]) = (json!("connected"), json!("connected"));
            });
        }
        if *op == "director_on" {
            off(&d);
            connected(&d.ctx, None);
        }
        assert!(OPS.iter().any(|o| o.name == *op && o.write), "{op}");
        let e = p.run("ovrc", op, args.clone(), Run::ai(0)).await.unwrap_err();
        assert_eq!(e.code, "needs_yes", "{op}: {e:?}");
        let q = detail(&e);
        assert_eq!(q["op"], *op);
        let mut a = args.clone();
        for k in ["yes", "ask", "confirm", "said"] {
            a[k] = q["ask"].clone();
        }
        a["typed"] = q["type"].clone();
        assert_eq!(p.run("ovrc", op, a, Run::ai(0)).await.unwrap_err().code, "needs_yes", "{op}");
        for who in [Run::ai(0), Run::ai(0).practice(true)] {
            let r = p.run("ovrc", "answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] }), who).await;
            assert_eq!(r.unwrap_err().code, "person_only");
        }
        let v = p.run("ovrc", op, args.clone(), Run::person(0).practice(true)).await.unwrap();
        assert!(!v["first_change"].is_null(), "{op}: {v}");
    }
    assert!(d.changes().is_empty(), "{:?}", d.changes());
    // The reads ask nobody.
    for (op, a) in [("customer_details", json!({ "customer": LAKE })), ("location_details", json!({ "location": MAIN })), ("timezones", json!({})), ("providers", json!({})), ("director_state", dev()), ("box_state", dev()), ("account_list", json!({}))] {
        assert!(OPS.iter().any(|o| o.name == op && !o.write), "{op}");
        p.run("ovrc", op, a, Run::ai(0)).await.unwrap_or_else(|e| panic!("{op}: {e:?}"));
    }
    assert!(d.changes().is_empty());
}

/// Names of fields only, and a new account is a first use of its own.
#[test]
fn the_first_use_of_the_new_calls_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("first-use.json");
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
    rt.block_on(async {
        let d = Desk::on();
        crate::Engine::of(&d.ctx).way.remember_in(file.clone());
        d.yes("customer_change", json!({ "customer": LAKE, "phone": "555-0177" })).await;
        d.yes("location_change", json!({ "location": MAIN, "place": { "name": "Big House" } })).await;
        d.ok("timezones", json!({})).await;
        d.ok("providers", json!({})).await;
        off(&d);
        d.yes("director_on", dev()).await;
        d.stand.change(|w| (w.director["director"], w.controller["directorStatus"]) = (json!("connected"), json!("connected")));
        empty(&d);
        d.stand.change(|w| w.account = Value::Null);
        d.yes("register_new", json!({ "device": EA1, "location": MAIN, "another": true })).await;
    });
    let text = std::fs::read_to_string(file).unwrap();
    for s in ["PUT v3/customers", "PUT v2/locations", "GET v1/timezones", "GET v1/isp", "v1/control4/enabledirector", "v2/accounts/automation/registration (new account)"] {
        assert!(text.contains(s), "{s}: {text}");
    }
    for s in ["555-", "Lake", "Big House", EA1, LAKE] {
        assert!(!text.contains(s), "{s}");
    }
}
