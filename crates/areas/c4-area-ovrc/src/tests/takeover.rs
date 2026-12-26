//! Taking a system over. The list is `native/OVRC-TAKEOVER.md`, 4.3, and section 4 of `native/OVRC-RULES-2.md`.
use super::*;
use c4_ctx::{OpSet, Program, Run};

const EA5: &str = FREE_EA5;

pub(super) fn place(name: &str) -> Value {
    json!({ "name": name, "address1": "9 Example Street", "city": "Example", "postal": "00000", "country": "United States", "country_code": "us", "timezone": "America/Chicago", "lat": 1.5, "lng": 2.5 })
}
fn temporary() -> Value {
    json!({ "first": "Takeover", "last": "Example", "temporary": true, "place": place("Search") })
}
const TEMP_NAME: &str = "Takeover Example";

impl Desk {
    /// The question of an op, whole.
    pub(super) async fn question(&self, op: &str, a: Value) -> Value {
        let e = self.err(op, a).await;
        assert_eq!((e.status, e.code.as_str()), (409, "needs_yes"), "{e:?}");
        assert!(!e.message.contains("Example"), "names stand in detail: {}", e.message);
        detail(&e)
    }
    pub(super) async fn says(&self, q: &Value) -> AreaResult {
        self.run("answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] })).await
    }
    /// Ask, and the person says yes and types what the question wants.
    pub(super) async fn yes(&self, op: &str, a: Value) -> Value {
        let q = self.question(op, a).await;
        self.says(&q).await.unwrap_or_else(|e| panic!("{op}: {e:?}"))
    }
    /// A temporary customer with the hub in it.
    pub(super) async fn ready_job(&self) -> String {
        let v = self.yes("customer_new", temporary()).await;
        let job = v["job"].as_str().unwrap().to_string();
        assert_eq!(self.yes("hub_claim", json!({ "mac": HUB_MAC, "job": job })).await["done"], true);
        job
    }
    /// And a search that found something.
    pub(super) async fn searched(&self) -> String {
        let job = self.ready_job().await;
        self.yes("takeover_start", json!({ "job": job })).await;
        self.until_over(&job).await;
        job
    }
    pub(super) async fn until_over(&self, job: &str) -> Value {
        for _ in 0..10 {
            let s = self.ok("takeover_state", json!({ "job": job })).await;
            if s["step"] != "searching" {
                return s;
            }
        }
        panic!("the search does not end")
    }
    fn file(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("ovrc/takeover.json")).unwrap_or_default()
    }
    /// The note of the only job, changed by hand.
    pub(super) fn note(&self, f: impl FnOnce(&mut Value)) {
        let mut v: Value = serde_json::from_str(&self.file()).unwrap();
        f(&mut v["jobs"][0]);
        std::fs::write(self.dir.path().join("ovrc/takeover.json"), v.to_string()).unwrap();
    }
    pub(super) fn body(&self, call: &str) -> Value {
        self.stand.asked().iter().rev().find(|a| a.call() == call).unwrap_or_else(|| panic!("{call} was not sent")).body.clone()
    }
}

#[tokio::test(start_paused = true)]
async fn the_road_follows_ovrcs_own_table_and_asks_nobody() {
    let d = Desk::off();
    for (mine, new, c4, can, road) in [
        (false, false, true, false, "site"), (false, false, false, false, "site"), (false, false, true, true, "anywhere"), (false, true, false, false, "site"),
        (false, true, true, false, "site_then_owner"), (true, true, true, false, "owner"), (true, true, false, false, "details"), (true, false, true, false, "nothing"),
    ] {
        let v = d.ok("takeover_advice", json!({ "mine": mine, "new_owner": new, "control4": c4, "customer_can": can })).await;
        assert_eq!(v["road"], road);
        for s in v["steps"].as_array().unwrap() {
            assert!(OPS.iter().any(|o| o.name == s["op"]), "{s}");
        }
    }
    assert!(d.stand.asked().is_empty());
}

/// The whole road on site, and every body as the plan has it.
#[tokio::test(start_paused = true)]
async fn on_site_from_the_first_step_to_the_last() {
    let d = Desk::on();
    let q = d.question("customer_new", temporary()).await;
    assert!(q["says"].as_str().unwrap().contains("Nobody gets a mail") && q["type"].is_null(), "{q}");
    assert!(d.changes().is_empty());
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["done"], &v["clear"], &v["note"], &v["customer"]["id"], &v["location"]["id"]), (&json!(true), &json!(true), &Value::Null, &json!(NEW_CUSTOMER), &json!(NEW_LOCATION)));
    let b = d.body("POST v3/customers");
    assert!(b.get("email").is_none(), "no email, so nobody can be mailed: {b}");
    assert_eq!((&b["dealerId"], &b["displayAs"], &b["location"]["addressV2"]["state"], &b["location"]["addressV2"]["countryShortCode"], &b["location"]["geometry"]), (&json!(COMPANY), &json!(TEMP_NAME), &json!("-"), &json!("US"), &json!({ "lat": 1.5, "lng": 2.5 })));
    let job = v["job"].clone();

    // The device.
    d.stand.change(|w| w.plugged_in = false);
    assert_eq!(d.ok("takeover_state", json!({ "job": job })).await["step"], "device");
    let inv = d.ok("inventory", json!({})).await;
    assert_eq!((inv["devices"].as_array().unwrap().len(), &inv["devices"][0]["id"], &inv["devices"][0]["pro"]), (1, &json!(HUB), &Value::Null), "OvrC's list has no kind");
    let v = d.yes("hub_claim", json!({ "mac": "00:0f:ff:00:00:31", "job": job })).await;
    assert_eq!((&v["done"], &v["device"]["id"]), (&json!(true), &json!(HUB)));
    assert_eq!(d.body("POST v1/devices/transfer"), json!({ "deviceId": HUB, "locationId": NEW_LOCATION }));
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!(s["step"], "plug_in", "{s}");
    assert_eq!(d.err("takeover_start", json!({ "job": job })).await.code, "not_ready");
    d.stand.change(|w| w.plugged_in = true);
    let r = d.ok("takeover_ready", json!({ "job": job })).await;
    assert_eq!((&r["ready"], &r["step"], &r["certified"], &r["company"]), (&json!(true), &json!("ready"), &json!(true), &json!(true)), "{r}");
    // The customer has to type the name of the company as OvrC writes it. Without one there is none, and never a guess.
    assert_eq!(r["company_name"], Value::Null);

    // The first question: what it says, what has to be typed, and a wrong word.
    d.stand.forget();
    let q = d.question("takeover_start", json!({ "job": job })).await;
    for w in ["We cannot undo this", TEMP_NAME, "OvrC-300", "may start moving them during the search", "the owner asked you"] {
        assert!(q["says"].as_str().unwrap().contains(w), "{w}: {q}");
    }
    assert_eq!((&q["type"], &q["job"]), (&json!(TEMP_NAME), &job));
    for typed in [Value::Null, json!("TAKEOVER"), json!("")] {
        assert_eq!(d.err("answer", json!({ "ask": q["ask"], "yes": true, "typed": typed })).await.code, "wrong_name");
    }
    assert!(d.changes().is_empty());
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["sent"], &v["done"], &v["state"]["step"]), (&json!(true), &json!(true), &json!("searching")), "{v}");
    assert_eq!(d.body("PUT v1/devices/takeover"), json!({ "deviceId": HUB, "locationId": NEW_LOCATION }));
    // While it runs: no second one, and no finish.
    assert_eq!(d.err("takeover_start", json!({ "job": job })).await.code, "running");
    assert_eq!(d.stand.count("PUT v1/devices/takeover"), 1);

    let s = d.until_over(job.as_str().unwrap()).await;
    assert_eq!((&s["step"], &s["total"]), (&json!("found"), &json!(17)));
    let (a, b) = (&s["found"][0], &s["found"][1]);
    assert_eq!((&a["found"], &a["of"], &a["share"], &a["can"]), (&json!(14), &json!(20), &json!(70), &json!(true)));
    assert_eq!((&b["share"], &b["can"]), (&json!(15), &json!(false)));
    assert!(b["why_not"].as_str().unwrap().contains("Only 3 of 20 found"));

    // The second question.
    d.stand.forget();
    let e = d.err("takeover_finish", json!({ "job": job, "location": FEW })).await;
    assert_eq!(e.code, "too_few");
    let q = d.question("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    for w in ["Make Old House yours?", "Your customer for now: ", "14 found of 20", "All 20 should come over", "We cannot undo this"] {
        assert!(q["says"].as_str().unwrap().contains(w), "{w}: {q}");
    }
    assert_eq!(q["type"], "Old House");
    assert_eq!(d.err("answer", json!({ "ask": q["ask"], "yes": true, "typed": TEMP_NAME })).await.code, "wrong_name");
    assert!(d.changes().is_empty());
    d.stand.change(|w| drop(w.needs.insert(HOUSE.into(), need("DEALER_OF_RECORD_CHANGE", json!({})))));
    let v = d.says(&q).await.unwrap();
    assert_eq!(d.body("PUT v1/locations/takeoverfinish"), json!({ "locationId": NEW_LOCATION, "fromLocationIds": [HOUSE] }));
    // It looks up under whom it landed, and what is in it, and what Control4 wants.
    assert_eq!((&v["done"], &v["house"]["customer"]["id"], &v["devices"], &v["needs"][0]["type"]), (&json!(true), &json!(NEW_CUSTOMER), &json!(20), &json!("DEALER_OF_RECORD_CHANGE")), "{v}");
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!((&s["step"], &s["house"]["id"], &s["found"][0]["found"], &s["place"]["customer"]), (&json!("finished"), &json!(HOUSE), &json!(14), &json!(TEMP_NAME)));
    assert_eq!(s["house"]["temporary"], true, "his customer was only made for this, and has to get his real name");
    assert_eq!(d.ok("takeover_finish", json!({ "job": job, "location": HOUSE })).await["sent"], false);

    // Tidying up, in its order only.
    let tidy = |what: &str| json!({ "job": job, "do": what });
    assert_eq!(d.err("takeover_cleanup", tidy("customer")).await.status, 409);
    assert_eq!(d.err("takeover_cleanup", tidy("location")).await.code, "not_empty");
    assert_eq!(d.err("location_delete", json!({ "location": HOUSE })).await.code, "taken_over");
    let q = d.question("takeover_cleanup", tidy("device")).await;
    assert!(q["warnings"] == json!([]) && q["type"].is_null(), "the temporary location goes next: {q}");
    assert_eq!(d.says(&q).await.unwrap()["done"], true);
    assert_eq!(d.body("POST v1/devices/transfer"), json!({ "deviceId": HUB }));
    let v = d.yes("takeover_cleanup", tidy("location")).await;
    assert_eq!(v["done"], true);
    let gone = d.stand.asked().iter().find(|a| a.method == "DELETE").unwrap().path.clone();
    assert!(gone.ends_with(&format!("v2/locations?locationId={NEW_LOCATION}&unclaimDevices=false&confirmDelete=DELETE+LOCATION")), "{gone}");
    // The house landed under the temporary customer: he is not deleted, whoever asks.
    for (op, a) in [("takeover_cleanup", tidy("customer")), ("customer_delete", json!({ "customer": NEW_CUSTOMER }))] {
        assert_eq!(d.err(op, a).await.code, "taken_over");
    }
    assert_eq!(d.stand.count("DELETE v2/customers"), 0);
}

#[tokio::test(start_paused = true)]
async fn the_house_can_land_under_a_customer_of_its_own() {
    let d = Desk::on();
    d.stand.change(|w| w.lands_alone = true);
    let job = d.searched().await;
    let v = d.yes("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    assert_eq!(v["house"]["customer"]["name"], "Old Customer");
    assert_eq!(d.ok("takeover_state", json!({ "job": job })).await["house"]["temporary"], false);
    for step in ["device", "location"] {
        assert_eq!(d.yes("takeover_cleanup", json!({ "job": job, "do": step })).await["done"], true, "{step}");
    }
    // The temporary customer had this one location, so he went with it, and his own step has nothing left to do.
    assert_eq!((d.stand.count("DELETE v2/locations"), d.stand.count("DELETE v2/customers")), (0, 1));
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!((&s["tidy"]["location"], &s["tidy"]["customer"]), (&json!(true), &json!(true)));
    assert_eq!(d.ok("takeover_cleanup", json!({ "job": job, "do": "customer" })).await["sent"], false);
    assert!(!d.ok("customers", json!({})).await.to_string().contains(TEMP_NAME));
    d.ok("takeover_forget", json!({ "job": job })).await;
    assert_eq!(d.ok("takeover_state", json!({})).await["jobs"], json!([]));
}

#[tokio::test(start_paused = true)]
async fn under_thirty_percent_nothing_found_and_no_count() {
    use crate::takeover::found_share;
    assert_eq!([found_share(3, Some(10)), found_share(5, Some(17)), found_share(1, Some(0)), found_share(1, None)], [Some(30), Some(29), None, None]);
    for (found, step, can) in [
        (json!({ "locations": [house(FEW, "Pool House", 3, json!(20))], "deviceTotal": 3 }), "found", false),
        (json!({ "locations": [house(HOUSE, "Old House", 6, json!(20))], "deviceTotal": 6 }), "found", true),
        (json!({ "locations": [house(HOUSE, "Old House", 6, Value::Null)], "deviceTotal": 6 }), "found", false),
        (json!({ "locations": [], "deviceTotal": 0 }), "nothing", false),
        (json!({ "locations": [], "deviceTotal": 2 }), "nothing", false),
    ] {
        let d = Desk::on();
        d.stand.change(|w| w.found = found.clone());
        let job = d.searched().await;
        let s = d.ok("takeover_state", json!({ "job": job })).await;
        assert_eq!(s["step"], step, "{s}");
        assert_eq!(s["found"].as_array().unwrap().iter().any(|f| f["can"] == true), can);
        d.stand.forget();
        let r = d.err("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
        assert_eq!(r.code == "needs_yes", can, "{r:?}");
        assert!(d.changes().is_empty());
        // Nothing can be chosen: with more devices on, it may be searched again, after a question.
        let q = d.question("takeover_start", json!({ "job": job })).await;
        assert!(q["warnings"].to_string().contains("new search"));
    }
}

#[tokio::test(start_paused = true)]
async fn a_search_that_never_ends_is_said_and_survives_a_closed_program() {
    let d = Desk::on();
    d.stand.change(|w| w.search_takes = usize::MAX);
    let job = d.ready_job().await;
    d.yes("takeover_start", json!({ "job": job })).await;
    // Ids and steps, nothing else.
    let kept = d.file();
    for s in ["Example", "OvrC-300", "Search", "000FFF", TOKEN] {
        assert!(!kept.contains(s), "{s} in {kept}");
    }
    d.opened_again();
    let all = d.ok("takeover_state", json!({})).await;
    assert_eq!((&all["jobs"][0]["job"], &all["jobs"][0]["waits"]), (&json!(job), &json!(true)));
    assert_eq!(d.status().await["takeovers"][0]["searching"], true);
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!((&s["step"], &s["slow"], &s["running"]), (&json!("searching"), &json!(false), &json!(true)));
    // Half an hour later.
    d.note(|j| j["search"] = json!(j["search"].as_u64().unwrap() - 30 * 60_000));
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!((&s["step"], &s["slow"]), (&json!("searching"), &json!(true)));
    assert!(s["says"].as_str().unwrap().contains("longer than the 20 minutes"));
    // The device stays where it is as long as that.
    assert_eq!(d.err("takeover_cleanup", json!({ "job": job, "do": "device" })).await.status, 409);
    assert_eq!(d.err("takeover_start", json!({ "job": job })).await.code, "running");
    assert_eq!(d.stand.count("PUT v1/devices/takeover"), 1);
}

/// The answer to the start gets lost: once with the search running, once with nothing.
#[tokio::test(start_paused = true)]
async fn a_lost_answer_to_the_search_is_never_sent_again() {
    let d = Desk::on();
    let job = d.ready_job().await;
    d.stand.lose("PUT v1/devices/takeover");
    let v = d.yes("takeover_start", json!({ "job": job })).await;
    assert_eq!((&v["sent"], &v["clear"], &v["done"]), (&json!(true), &json!(false), &json!(true)), "the read shows it: {v}");
    assert!(v["note"].as_str().unwrap().contains("PUT v1/devices/takeover with deviceId, locationId"));

    let d = Desk::on();
    let job = d.ready_job().await;
    d.stand.instead("PUT v1/devices/takeover", Answer::Nothing, 1);
    let v = d.yes("takeover_start", json!({ "job": job })).await;
    assert_eq!((&v["clear"], &v["done"]), (&json!(false), &Value::Null));
    assert_eq!(d.err("takeover_start", json!({ "job": job })).await.code, "too_early");
    // Some minutes later OvrC still shows nothing: the person may do it again, with a new question.
    d.note(|j| j["search"] = json!(j["search"].as_u64().unwrap() - 3 * 60_000));
    d.question("takeover_start", json!({ "job": job })).await;
    assert_eq!(d.stand.count("PUT v1/devices/takeover"), 1);
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_to_the_finish_is_read_and_never_sent_again() {
    // It took.
    let d = Desk::on();
    let job = d.searched().await;
    d.stand.lose("PUT v1/locations/takeoverfinish");
    let v = d.yes("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    assert_eq!((&v["clear"], &v["done"], &v["house"]["id"]), (&json!(false), &json!(true), &json!(HOUSE)));
    // It did not.
    let d = Desk::on();
    let job = d.searched().await;
    d.stand.instead("PUT v1/locations/takeoverfinish", Answer::Nothing, 1);
    let v = d.yes("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    assert_eq!((&v["clear"], &v["done"]), (&json!(false), &json!(false)));
    assert_eq!(d.err("takeover_finish", json!({ "job": job, "location": HOUSE })).await.code, "too_early");
    // Which house it was is known after a restart too: "ask for it again" must never mean another one.
    d.opened_again();
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!((&s["step"], &s["chosen"], &s["found"]), (&json!("finishing"), &json!(HOUSE), &json!([])));
    // And nothing is deleted before the house was seen.
    d.yes("takeover_cleanup", json!({ "job": job, "do": "device" })).await;
    assert_eq!(d.err("takeover_cleanup", json!({ "job": job, "do": "location" })).await.code, "not_proven");
    // OvrC says yes, and the list cannot be read: not known, never "done".
    let d = Desk::on();
    let job = d.searched().await;
    let q = d.question("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    let list = json!({ "items": [] });
    d.stand.instead("PUT v1/locations/takeoverfinish", Answer::Json(200, json!({})), 1);
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["clear"], &v["done"]), (&json!(true), &json!(false)), "{v} {list}");
    assert!(v["says"].as_str().unwrap().contains("I don't see the house on your list yet"));
    assert_eq!(d.stand.count("PUT v1/locations/takeoverfinish"), 1);
}

/// A clear no, and an answer with fields nobody expected: both are told, with what was sent.
#[tokio::test(start_paused = true)]
async fn a_refusal_and_a_strange_answer_show() {
    let d = Desk::on();
    let job = d.ready_job().await;
    d.stand.instead("PUT v1/devices/takeover", Answer::Json(400, message(400, "takeover is not possible here")), 1);
    let q = d.question("takeover_start", json!({ "job": job })).await;
    let e = d.says(&q).await.unwrap_err();
    let x = detail(&e);
    assert_eq!((e.code.as_str(), &x["http"], &x["ovrc_says"], &x["call"]), ("bad_question", &json!(400), &json!("takeover is not possible here"), &json!({ "call": "PUT v1/devices/takeover", "fields": ["deviceId", "locationId"] })), "{e:?}");
    // A clear no is no search: it can be asked again at once.
    assert_eq!(d.ok("takeover_state", json!({ "job": job })).await["step"], "ready");
    d.stand.instead("PUT v1/devices/takeover", Answer::Json(200, json!({ "jobNumber": "SECRET-VALUE", "message": { "code": 200 } })), 1);
    let v = d.yes("takeover_start", json!({ "job": job })).await;
    assert_eq!((&v["answer"], &v["done"]), (&json!(["jobNumber"]), &Value::Null), "nothing shows that it runs: {v}");
    assert!(v["note"].as_str().unwrap().contains("new to the program: jobNumber") && !v.to_string().contains("SECRET-VALUE"));
    // Fields that are missing.
    let d = Desk::on();
    d.stand.instead("POST v3/customers", Answer::Json(200, json!({ "id": "x" })), 1);
    let v = d.yes("customer_new", temporary()).await;
    assert_eq!(v["done"], false);
    assert!(v["note"].as_str().unwrap().contains("customerId, locationId is missing"), "{v}");
    // The status has another shape.
    let d = Desk::on();
    let job = d.searched().await;
    d.stand.change(|w| w.plugged_in = false);
    d.stand.instead("GET v1/locations/takeoverstatus", Answer::Json(200, json!({ "phase": "x" })), 1);
    d.stand.instead("GET v1/locations/header", Answer::Json(200, json!({ "hub": "x" })), 1);
    let s = d.ok("takeover_state", json!({ "job": job })).await;
    assert_eq!((&s["step"], &s["new_shape"], &s["running"]), (&json!("unclear"), &json!(["phase"]), &Value::Null));
}

#[tokio::test(start_paused = true)]
async fn claiming_by_hand() {
    let d = Desk::on();
    let job = d.yes("customer_new", temporary()).await["job"].clone();
    // On the label.
    let f = d.ok("hub_find", json!({ "mac": "00-0F-FF-00-00-32", "job": job })).await;
    assert_eq!((&f["whose"], &f["ways"], &f["pro"]), (&json!("free"), &json!(["number"]), &json!(true)));
    assert_eq!(d.err("hub_claim", json!({ "mac": FREE_MAC, "job": job })).await.code, "needs_proof");
    let q = d.question("hub_claim", json!({ "mac": FREE_MAC, "job": job, "number": "example0032 " })).await;
    assert!(!q.to_string().contains(FREE_NUMBER), "the number is not shown again: {q}");
    d.stand.forget();
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["done"], &v["device"]["id"]), (&json!(true), &json!(FREE_HUB)));
    assert_eq!(d.changes(), ["POST v1/devices/confirm", "POST v1/devices/claim"], "first the proof, then the claim");
    assert_eq!(d.body("POST v1/devices/claim")["items"][0]["forceClaim"], false);
    // A wrong number: the claim does not go out.
    let d = Desk::on();
    let job = d.yes("customer_new", temporary()).await["job"].clone();
    let q = d.question("hub_claim", json!({ "mac": FREE_MAC, "job": job, "number": "WRONG" })).await;
    assert_eq!(d.says(&q).await.unwrap_err().code, "bad_question");
    assert_eq!(d.stand.count("POST v1/devices/claim"), 0);
    // The ID button, and an answer to the proof that gets lost.
    let f = d.ok("hub_find", json!({ "mac": EA5_MAC, "job": job })).await;
    assert_eq!((&f["ways"], &f["attempt"], &f["timeout"]), (&json!(["button"]), &json!(ATTEMPT), &json!(120)));
    let press = json!({ "mac": EA5_MAC, "attempt": ATTEMPT });
    assert_eq!(d.ok("hub_button", press.clone()).await["ready"], false);
    d.stand.change(|w| w.button = true);
    assert_eq!(d.ok("hub_button", press).await["ready"], true);
    let a = json!({ "mac": EA5_MAC, "job": job, "attempt": ATTEMPT });
    d.stand.lose("POST v1/devices/confirm");
    let v = d.yes("hub_claim", a.clone()).await;
    assert_eq!((&v["clear"], &v["done"], d.stand.count("POST v1/devices/claim")), (&json!(false), &Value::Null, 0));
    let v = d.yes("hub_claim", a).await;
    assert_eq!((&v["done"], &v["device"]["id"]), (&json!(true), &json!(EA5)));
    assert_eq!(d.stand.count("GET v3/devices/find"), 3, "the last answer is kept for the button");
    // Somebody else's, one of another customer of his, an unknown one, no MAC, and an unknown claim.
    d.stand.forget();
    assert_eq!(d.err("hub_claim", json!({ "mac": FOREIGN_MAC, "job": job, "number": "1" })).await.code, "someone_else");
    assert!(!d.ok("hub_find", json!({ "mac": FOREIGN_MAC })).await.to_string().contains("Not for your eyes"));
    let q = d.question("hub_claim", json!({ "mac": "000FFF000002", "job": job })).await;
    assert!(q["says"].as_str().unwrap().contains("from Lake House, Main House"), "{q}");
    assert_eq!(d.err("hub_find", json!({ "mac": "000FFF0000FE" })).await.code, "not_found");
    assert_eq!(d.err("hub_find", json!({ "mac": "12" })).await.status, 400);
    d.stand.instead("GET v3/devices/find", Answer::Json(200, json!({ "deviceId": HUB, "claimInfo": [{ "type": "smoke" }] })), 1);
    assert_eq!(d.ok("hub_find", json!({ "mac": HUB_MAC })).await["other"], json!(["smoke"]));
    d.stand.instead("GET v3/devices/find", Answer::Json(400, message(2000, "dealer mapping does not exist")), 1);
    assert_eq!(d.err("hub_find", json!({ "mac": HUB_MAC })).await.code, "no_dealer_mapping");
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn from_anywhere() {
    let d = Desk::on();
    let v = d.ok("pending", json!({})).await;
    assert_eq!((v["waiting"].as_array().unwrap().len(), &v["waiting"][0]["name"], &v["waiting"][0]["location"]), (2, &json!("Cedar Court"), &json!("Cedar House")));
    // Into one he has.
    let q = d.question("pending_accept", json!({ "who": WAITING, "customer": MAPLE })).await;
    assert!(q["says"].as_str().unwrap().contains("into your customer \"Maple Lane\"") && d.changes().is_empty());
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["done"], &v["customer"]["id"], &v["location"]["name"]), (&json!(true), &json!(MAPLE), &json!("Cedar House")));
    assert_eq!(d.body("POST v1/pending-customers"), json!({ "externalId": WAITING, "customer": { "id": MAPLE, "firstName": "", "lastName": "", "displayAs": "" } }));
    // A second time: he does not wait any more, and nothing is sent.
    assert_eq!(d.err("pending_accept", json!({ "who": WAITING })).await.code, "not_waiting");
    assert_eq!(d.changes().len(), 1);
    // The no: his name has to be typed.
    let q = d.question("pending_deny", json!({ "who": WAITING_2 })).await;
    assert_eq!(q["type"], "Birch Road");
    assert!(q["says"].as_str().unwrap().contains("He gets a mail"));
    assert_eq!(d.err("answer", json!({ "ask": q["ask"], "yes": true })).await.code, "wrong_name");
    assert_eq!(d.says(&q).await.unwrap()["done"], true);
    assert_eq!(d.changes()[1], format!("DELETE v1/pending-customers/{WAITING_2}"));
    assert_eq!(d.ok("pending", json!({})).await["says"], "Nobody yet.");

    // As a new one, and the answer gets lost.
    let d = Desk::on();
    d.stand.lose("POST v1/pending-customers");
    let v = d.yes("pending_accept", json!({ "who": WAITING })).await;
    assert_eq!((&v["clear"], &v["done"], &v["customer"]["id"]), (&json!(false), &json!(true), &json!(NEW_CUSTOMER)));
    assert_eq!(d.body("POST v1/pending-customers")["customer"], json!({ "id": "", "firstName": "Cedar", "lastName": "Court", "displayAs": "Cedar Court" }));
    // OvrC says yes, and he waits all the same: not done.
    d.stand.instead("POST v1/pending-customers", Answer::Json(200, json!({})), 1);
    let v = d.yes("pending_accept", json!({ "who": WAITING_2 })).await;
    assert_eq!((&v["clear"], &v["done"]), (&json!(true), &json!(false)));
    // A number that could lead somewhere else in the path.
    d.stand.change(|w| w.waiting[0]["externalId"] = json!("../v2/customers"));
    assert_eq!(d.err("pending_deny", json!({ "who": "../v2/customers" })).await.code, "strange_answer");
}

#[tokio::test(start_paused = true)]
async fn a_new_homeowner() {
    let d = Desk::on();
    d.stand.change(|w| {
        w.controller["registered"] = json!(true);
        w.account = json!({ "accountName": "Lake House", "commonName": EA1_NAME, "hasRegisteredController": true, "inviteStatus": "PENDING", "projectType": "C4" });
    });
    let dev = json!({ "device": EA1, "location": MAIN });
    // Registered: it does not move.
    assert_eq!(d.err("device_move", json!({ "device": EA1, "location": HOME })).await.code, "still_registered");
    // An open invitation first.
    assert_eq!(d.err("unregister", dev.clone()).await.code, "invited");
    d.stand.change(|w| w.account["inviteStatus"] = json!("COMPLETE"));
    let q = d.question("unregister", dev.clone()).await;
    assert!(q["says"].as_str().unwrap().contains("Remote access stops for everybody") && q["type"] == "EA-1");
    assert_eq!(d.says(&q).await.unwrap()["done"], true);
    assert_eq!(d.changes(), ["DELETE v2/accounts/automation/registration"], "and nothing registers it by itself");
    assert_eq!(d.body("DELETE v2/accounts/automation/registration"), json!({ "deviceId": EA1 }));
    assert_eq!(d.err("unregister", dev).await.status, 409);
    // The new one, the gear, the old place.
    let v = d.yes("customer_new", json!({ "first": "New", "last": "Owner", "email": "owner@example.invalid", "place": place("Home") })).await;
    assert_eq!((&v["done"], &v["job"]), (&json!(true), &Value::Null));
    let q = d.question("device_move", json!({ "device": EA1, "location": NEW_LOCATION })).await;
    assert_eq!((&q["type"], q["says"].as_str().unwrap()), (&json!("EA-1"), "Move \"EA-1\" from Lake House, Main House to New Owner, Home?"));
    assert_eq!(d.says(&q).await.unwrap()["done"], true);
    assert_eq!(d.err("device_move", json!({ "device": "aaaaaaaaaaaaaaaaaaaaaa08", "location": HOME })).await.status, 409, "only seen, not claimed");
    assert_eq!(d.err("location_delete", json!({ "location": MAIN })).await.code, "not_empty");
    assert_eq!(d.ok("device_move", json!({ "device": EA1, "location": NEW_LOCATION })).await["sent"], false);
    // Nobody has seen a new account work: not on a controller with a project.
    assert_eq!(d.err("register_new", json!({ "device": EA1, "location": NEW_LOCATION })).await.code, "only_empty");
    d.stand.device(EA1, |v| v["c4"]["hasProject"] = json!(false));
    d.stand.change(|w| w.controller["hasProject"] = json!(false));
    // A new account: its own question, and a body without an account on purpose.
    let q = d.question("register_new", json!({ "device": EA1, "location": NEW_LOCATION })).await;
    assert!(q["says"].as_str().unwrap().contains("new Control4 account in the name of \"New Owner\""));
    d.stand.forget();
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["sent"], &v["done"]), (&json!(true), &Value::Null), "only register_state proves it");
    assert_eq!(d.body("POST v2/accounts/automation/registration"), json!({ "projectType": "C4", "deviceId": EA1 }));
    assert_eq!(d.changes().len(), 1);
    // The scan.
    assert_eq!(d.yes("location_scan", json!({ "location": NEW_LOCATION })).await["done"], true);
    // A house with an account gets no second one.
    d.stand.change(|w| (w.account["hasRegisteredController"], w.controller["registered"]) = (json!(false), json!(false)));
    d.stand.device(EA1, |v| v["locationId"] = json!(MAIN));
    d.stand.change(|w| w.account["commonName"] = Value::Null);
    let d2 = Desk::on();
    assert_eq!(d2.err("register_new", json!({ "device": EA1, "location": MAIN })).await.code, "has_account");
}

#[tokio::test(start_paused = true)]
async fn handing_the_account_over() {
    let d = Desk::on();
    let l = json!({ "location": MAIN });
    assert_eq!(d.ok("handoff_state", l.clone()).await["can"], json!(["send"]));
    let send = json!({ "location": MAIN, "email": "owner@example.invalid" });
    let q = d.question("handoff_send", send.clone()).await;
    // As on OvrC's page nothing is typed, and the address stands in the question.
    assert!(q["type"].is_null() && q["says"].as_str().unwrap().contains("to owner@example.invalid?"), "{q}");
    assert_eq!(d.says(&q).await.unwrap()["done"], true);
    assert_eq!(d.body("POST v1/accounts/automation/handoff"), json!({ "locationId": MAIN, "email": "owner@example.invalid", "excludeAssist": false }));
    // Invited: withdraw first.
    assert_eq!(d.err("handoff_send", send.clone()).await.code, "cannot_send");
    assert_eq!(d.yes("handoff_cancel", l.clone()).await["done"], true);
    assert_eq!(d.body("DELETE v2/accounts/automation/handoff"), json!({ "locationId": MAIN }));
    assert_eq!(d.err("handoff_send", json!({ "location": MAIN, "email": EMAIL })).await.status, 400, "his own address");
    assert_eq!(d.err("handoff_send", json!({ "location": MAIN, "email": "nobody" })).await.status, 400);
    for (status, ready, code) in [(json!("COMPLETE"), json!(true), "cannot_send"), (json!("SMOKE"), json!(true), "cannot_send"), (Value::Null, json!(true), "cannot_send"), (json!("NOT_SENT"), json!(false), "cannot_send")] {
        d.stand.change(|w| w.hand_off = json!({ "inviteStatus": status, "readyForHandoff": ready }));
        assert_eq!(d.err("handoff_send", send.clone()).await.code, code);
        assert_eq!(d.err("handoff_cancel", json!({ "location": MAIN })).await.code, "cannot_cancel");
    }
    // The mail may have gone out, and nobody knows.
    d.stand.change(|w| w.hand_off = json!({ "inviteStatus": "NOT_SENT", "readyForHandoff": true }));
    let q = d.question("handoff_send", send).await;
    d.stand.instead("POST v1/accounts/automation/handoff", Answer::Nothing, 1);
    let v = d.says(&q).await.unwrap();
    assert_eq!((&v["clear"], &v["done"]), (&json!(false), &json!(false)));
}

/// One of each kind of need: its plain words, and only the four with a call can be put right.
#[tokio::test(start_paused = true)]
async fn what_control4_wants() {
    let d = Desk::on();
    let kinds = ["LINK_ACCOUNT_TO_LOCATION", "LINK_LOCATION_TO_ACCOUNT", "DEALER_OF_RECORD_CHANGE", "TRANSFER_CONTROLLER_TO_LOCATION", "CLAIM_CONTROLLER_EXISTING", "REGISTER_CONTROLLER_NEW", "REDUCE_NUMBER_OF_DIRECTORS", "TAKEOVER", "TAKEOVER_OR_DEALER_OF_RECORD_CHANGE",
        "CONTROLLER_UPGRADE_THROUGH_OVRC", "CONTROLLER_UPGRADE_THROUGH_COMPOSER", "ACCOUNT_INACTIVE", "CONTROLLER_OFFLINE", "CONTROLLER_INCOMPATIBLE_HARDWARE", "PARTNER_NEED_CERTIFICATION", "UNKNOWN", "SMOKE"];
    let sides = json!({ "currentCustomerName": "Lake House", "currentLocationName": "Main House", "targetCustomerName": "Maple Lane", "targetLocationName": "Home", "controller": { "name": "EA-1" } });
    d.stand.change(|w| w.control4 = kinds.iter().enumerate().map(|(i, k)| json!({ "externalAccountId": format!("made-up-9{i:03}"), "accountName": format!("Account {i}"), "projectType": "C4", "active": true, "requiredAction": need(k, sides.clone()) })).chain([json!({ "externalAccountId": "made-up-9999", "accountName": "Good", "requiredAction": null })]).collect());
    let v = d.ok("account_needs", json!({})).await;
    assert_eq!((&v["accounts"], v["needs"].as_array().unwrap().len()), (&json!(18), 17));
    for (i, k) in kinds.iter().enumerate() {
        let n = &v["needs"][i]["need"];
        assert_eq!(n["type"], *k);
        assert!(!n["says"].as_str().unwrap().is_empty() && n["ovrc_says"] == "Made up, says OvrC");
        let r = d.err("account_resolve", json!({ "account": format!("made-up-9{i:03}"), "type": k })).await;
        assert_eq!(r.code == "needs_yes", ["LINK_ACCOUNT_TO_LOCATION", "TRANSFER_CONTROLLER_TO_LOCATION"].contains(k), "{k}: {r:?}");
        assert_eq!(n["op"] == "account_resolve", i < 4, "{k}");
    }
    assert!(d.changes().is_empty());
    // By the account.
    let a = json!({ "account": "made-up-9003", "type": "TRANSFER_CONTROLLER_TO_LOCATION" });
    let q = d.question("account_resolve", a).await;
    assert_eq!((&q["type"], q["says"].as_str().unwrap()), (&json!("TRANSFER"), "Move the controller \"EA-1\" from Lake House, Main House to Maple Lane, Home?"));
    assert_eq!(d.says(&q).await.unwrap()["done"], true);
    assert_eq!(d.body("POST v1/control4/customers/made-up-9003/required-action"), json!({ "projectType": "C4", "resolutionType": "TRANSFER_CONTROLLER_TO_LOCATION" }));
    // By the location, with the typed word.
    d.stand.change(|w| drop(w.needs.insert(MAIN.into(), need("DEALER_OF_RECORD_CHANGE", json!({})))));
    let a = json!({ "location": MAIN, "type": "DEALER_OF_RECORD_CHANGE" });
    let q = d.question("account_resolve", a.clone()).await;
    assert_eq!(q["type"], "RESOLVE");
    assert_eq!(d.says(&q).await.unwrap()["done"], true);
    assert_eq!(d.body(&format!("POST v1/locations/{MAIN}/account/required-action")), json!({ "requiredActionType": "DEALER_OF_RECORD_CHANGE" }));
    assert_eq!(d.err("account_resolve", a).await.code, "not_wanted");
    let v = d.ok("account_needs", json!({ "location": MAIN })).await;
    assert_eq!((&v["needs"], &v["tied"]), (&json!([]), &json!("LOCATION_MAPPED")));
    // An answer without the field is not "nothing to do".
    d.stand.instead(&format!("GET v1/locations/{MAIN}/account/required-action"), Answer::Json(200, json!({ "smoke": 1 })), 1);
    assert_eq!(d.err("account_needs", json!({ "location": MAIN })).await.code, "strange_answer");
}

#[tokio::test(start_paused = true)]
async fn nothing_is_deleted_that_is_not_seen_empty() {
    let d = Desk::on();
    d.yes("customer_new", json!({ "first": "New", "last": "Owner", "place": place("Home") })).await;
    let l = json!({ "location": NEW_LOCATION });
    // Each read on its own that does not answer stops it.
    for call in ["GET v2/customers", "GET v1/locations/header", "GET v1/devices", "GET v1/automation/controllers", "GET v2/accounts/automation"] {
        d.stand.instead(call, Answer::Json(500, message(2500, "")), 1);
        let e = d.err("location_delete", l.clone()).await;
        assert_ne!(e.code, "needs_yes", "{call}");
    }
    // Whose it is, said in two ways.
    d.stand.instead("GET v2/locations", Answer::Json(200, json!({ "customerId": LAKE })), 1);
    assert_eq!(d.err("location_delete", l.clone()).await.status, 409);
    d.stand.instead("GET v2/accounts/automation", Answer::Json(200, json!({ "account": { "hasRegisteredController": true } })), 1);
    assert_eq!(d.err("location_delete", l.clone()).await.code, "still_registered");
    // Something comes into it between the question and the yes.
    let q = d.question("location_delete", l.clone()).await;
    assert!(q["type"] == "New Owner" && q["says"].as_str().unwrap().contains("with his only location \"Home\""), "{q}");
    d.stand.device(HUB, |v| v["locationId"] = json!(NEW_LOCATION));
    assert_eq!(d.says(&q).await.unwrap_err().code, "not_empty");
    assert_eq!(d.err("customer_delete", json!({ "customer": NEW_CUSTOMER })).await.code, "not_empty");
    d.stand.device(HUB, |v| v["locationId"] = Value::Null);
    // One of two goes alone.
    let garage = d.yes("location_new", json!({ "customer": NEW_CUSTOMER, "place": place("Garage") })).await["location"]["id"].clone();
    assert!(garage != NEW_LOCATION, "a number of its own");
    assert_eq!(d.err("customer_delete", json!({ "customer": NEW_CUSTOMER })).await.code, "not_empty");
    assert!(d.stand.asked().iter().all(|a| a.method != "DELETE"));
    let v = d.yes("location_delete", json!({ "location": garage })).await;
    assert_eq!((&v["done"], &v["customer"]), (&json!(true), &Value::Null));
    // The last one goes with its customer: OvrC's page never sends anything else.
    let v = d.yes("location_delete", l).await;
    assert_eq!((&v["done"], &v["customer"]["id"]), (&json!(true), &json!(NEW_CUSTOMER)));
    assert_eq!((d.stand.count("DELETE v2/locations"), d.stand.count("DELETE v2/customers")), (1, 1));
    // No list of locations at all says nothing.
    d.yes("customer_new", json!({ "first": "New", "last": "Owner", "place": place("Home") })).await;
    d.stand.change(|w| drop(w.customers.as_array_mut().unwrap().last_mut().unwrap().as_object_mut().unwrap().remove("locations")));
    assert_eq!(d.err("customer_delete", json!({ "customer": NEW_CUSTOMER })).await.status, 409);
    d.stand.change(|w| w.customers.as_array_mut().unwrap().last_mut().unwrap()["locations"] = json!([]));
    d.stand.change(|w| w.customers.as_array_mut().unwrap().last_mut().unwrap()["totalLocations"] = json!(0));
    assert_eq!(d.yes("customer_delete", json!({ "customer": NEW_CUSTOMER })).await["done"], true);
    // A location more, and a scan of a hub that is off.
    assert_eq!(d.yes("location_new", json!({ "customer": MAPLE, "place": place("Garage") })).await["location"]["id"], NEW_LOCATION);
    assert_eq!(d.err("location_scan", json!({ "location": NEW_LOCATION })).await.status, 409);
    assert_eq!(d.ok("other_devices", json!({ "location": MAIN })).await["devices"][0]["claimed"], true);
}

pub(super) fn program(d: &Desk) -> Program {
    Program::new(d.ctx.clone(), vec![OpSet { key: crate::KEY, ops: OPS, dispatch: |op, args, ctx| Box::pin(async move { dispatch(&op, args, &ctx).await }) }])
}

/// Every change of this road: an AI puts the question and gets no further, whatever it sends along. And a practice run
/// ends before the call. In real time: the ops run on the program's own threads.
#[tokio::test]
async fn an_ai_can_ask_for_all_of_it_and_answer_none() {
    let d = Desk::on();
    let job = d.searched().await;
    d.stand.change(|w| {
        w.needs.insert(MAIN.into(), need("LINK_LOCATION_TO_ACCOUNT", json!({})));
        w.controller["registered"] = json!(true);
        w.account = json!({ "accountName": "Lake House", "commonName": EA1_NAME, "hasRegisteredController": true, "inviteStatus": "NOT_SENT", "projectType": "C4" });
    });
    let all = [
        ("takeover_finish", json!({ "job": job, "location": HOUSE })),
        ("takeover_start", json!({ "job": job })),
        ("takeover_cleanup", json!({ "job": job, "do": "device" })),
        ("customer_new", json!({ "first": "A", "last": "B", "place": place("C") })),
        ("location_new", json!({ "customer": LAKE, "place": place("C") })),
        ("location_scan", json!({ "location": NEW_LOCATION })),
        ("device_move", json!({ "device": SWITCH, "location": HOME })),
        ("hub_claim", json!({ "mac": FREE_MAC, "location": HOME, "number": FREE_NUMBER })),
        ("pending_accept", json!({ "who": WAITING })),
        ("pending_deny", json!({ "who": WAITING })),
        ("account_resolve", json!({ "location": MAIN, "type": "LINK_LOCATION_TO_ACCOUNT" })),
        ("unregister", json!({ "device": EA1, "location": MAIN })),
        ("handoff_send", json!({ "location": MAIN, "email": "owner@example.invalid" })),
    ];
    let p = program(&d);
    d.stand.forget();
    for (op, args) in &all {
        assert!(OPS.iter().any(|o| o.name == *op && o.write), "{op}");
        let q = detail(&p.run("ovrc", op, args.clone(), Run::ai(0)).await.unwrap_err());
        assert_eq!(q["op"], *op, "{q}");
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
    assert_eq!(p.run("ovrc", "takeover_forget", json!({ "job": job }), Run::ai(0)).await.unwrap_err().code, "person_only");
    assert!(d.changes().is_empty(), "{:?}", d.changes());
    // A no is a no.
    let q = d.question("pending_deny", json!({ "who": WAITING })).await;
    assert_eq!(d.run("answer", json!({ "ask": q["ask"], "yes": false })).await.unwrap(), json!({ "sent": false }));
    assert_eq!(d.says(&q).await.unwrap_err().code, "question_over");
    // What changed in between makes a new question.
    let q = d.question("takeover_finish", json!({ "job": job, "location": HOUSE })).await;
    d.stand.change(|w| w.result = json!({ "locations": [house(HOUSE, "Old House", 13, json!(20))], "deviceTotal": 13 }));
    assert_eq!(d.says(&q).await.unwrap_err().code, "needs_yes");
    assert!(d.changes().is_empty());
}

/// The log of the first use has names of fields and never a value, once for each call and status, also after a restart.
#[test]
fn the_first_use_of_a_call_is_written_down() {
    // Alone in a process: which places log at all is decided once for the whole process.
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", "tests::takeover::the_first_use_alone"]).output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success() && text.contains("1 passed"), "{text}");
}
#[test]
#[ignore = "run by the test above"]
fn the_first_use_alone() {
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
    let sub = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_ansi(false).with_writer(move || to.clone()).finish();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
    tracing::subscriber::with_default(sub, || {
        rt.block_on(async {
            let d = Desk::on();
            let job = d.searched().await;
            d.ok("pending", json!({})).await;
            d.ok("hub_find", json!({ "mac": FREE_MAC, "job": job })).await;
            for (op, a) in [
                ("takeover_finish", json!({ "job": job, "location": HOUSE })),
                ("pending_deny", json!({ "who": WAITING })),
                ("pending_accept", json!({ "who": WAITING_2, "customer": MAPLE })),
                ("handoff_send", json!({ "location": MAIN, "email": "owner@example.invalid" })),
                ("hub_claim", json!({ "mac": FREE_MAC, "location": HOME, "number": FREE_NUMBER })),
            ] {
                let v = d.yes(op, a).await;
                assert_eq!(v["done"], true, "{op}: {v}");
            }
        })
    });
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    let once = |s: &str| assert_eq!(log.matches(s).count(), 1, "{s}: {log}");
    once("first use: PUT v1/devices/takeover | sent: deviceId, locationId | status: 200 | came back:");
    once("first use: PUT v1/locations/takeoverfinish | sent: fromLocationIds, locationId | status: 200");
    once("first use: DELETE v1/pending-customers/{ext} | sent:  | status: 200");
    once("first use: GET v1/pending-customers | sent: limit | status: 200 | came back: items[].");
    once("first use: GET v3/devices/find | sent: macAddress, searchOrigin | status: 200");
    once("first use: POST v3/customers | sent: ");
    assert!(log.contains("found.locations[].transferredDevices[].macAddress") && log.contains("location.addressV2.city"));
    for s in ["Example Street", TEMP_NAME, "Old House", "Cedar", "Birch", "Maple", "Lake", "OvrC-300", "000FFF", "owner@", FREE_NUMBER, WAITING, WAITING_2, "555-", ATTEMPT] {
        assert!(!log.contains(s), "the log holds {s}");
    }
}

/// Remembered over a restart, and shown nobody anything but names of calls.
#[test]
fn the_first_use_is_remembered_in_a_file_without_names() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("first-use.json");
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
    rt.block_on(async {
        let d = Desk::on();
        crate::Engine::of(&d.ctx).way.remember_in(file.clone());
        d.ok("pending", json!({})).await;
        d.ok("hub_find", json!({ "mac": HUB_MAC })).await;
    });
    let v: std::collections::BTreeMap<String, Vec<String>> = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert!(v["GET v1/pending-customers 200"].contains(&"items[].externalId".to_string()) && !format!("{v:?}").contains("Cedar"));
    assert_eq!(v.into_keys().collect::<Vec<_>>(), ["GET v1/pending-customers 200", "GET v3/devices/find 409"]);
}

/// The program writes the arguments of an op into the log, unless the op is a quiet one.
#[test]
fn an_op_that_takes_a_name_an_address_or_a_number_is_quiet() {
    for o in OPS {
        let private = ["mac:", "first:", "email", "phone", "number?:", "address1", "who:", "place: object"].iter().any(|w| o.args.contains(w));
        // The email of the sign-in is taken out of the log by its name.
        assert!(!private || o.quiet || o.name == "sign_in", "{}", o.name);
    }
}

#[test]
fn a_number_for_a_path_is_checked() {
    use crate::wire::{gate, Ext};
    for good in ["made-up-0001", "7001", "a1b2c3d4-0000-4000-8000-000000000000"] {
        assert!(Ext::new(good).is_ok());
    }
    for bad in ["", "a/b", "..", "a b", "%2e", "a?b", "a#b", &"a".repeat(65)] {
        assert!(Ext::new(bad).is_err(), "{bad}");
        assert!(gate("DELETE", &format!("v1/pending-customers/{bad}")).is_err(), "{bad}");
    }
}

/// He types it on Control4's page, and one letter wrong finds nobody.
#[tokio::test(start_paused = true)]
async fn the_name_of_the_company_comes_from_ovrc() {
    for (all, name) in [
        (json!([{ "companyId": COMPANY, "name": "Example Sound & Light" }]), json!("Example Sound & Light")),
        (json!([{ "companyId": "other", "name": "Somebody Else" }, { "companyId": COMPANY, "name": "Example Sound & Light" }]), json!("Example Sound & Light")),
        (json!([{ "companyId": "a", "name": "One" }, { "companyId": "b", "name": "Two" }]), Value::Null),
    ] {
        let d = Desk::on();
        d.stand.change(|w| w.companies = all);
        assert_eq!(d.ok("takeover_ready", json!({})).await["company_name"], name);
    }
    let d = Desk::on();
    d.stand.instead("GET v1/companies", Answer::Json(403, json!({})), 9);
    assert_eq!(d.ok("takeover_ready", json!({})).await["company_name"], Value::Null, "a no takes nothing else away");
}
