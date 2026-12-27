//! A plan that is on a controller, and the proposal it was written from.
use area::record::Recording;
use area::testing::Bench;
use area::{Value, json};
use std::sync::{Arc, Mutex};

fn page(loaded: Value, from: bool) -> (Bench, Arc<Mutex<Vec<Value>>>) { page_with(loaded, from, json!({ "right": true, "compare": { "scripts": { "want": 4, "right": 4, "wrong": [] } } })) }
fn page_with(loaded: Value, from: bool, compared: Value) -> (Bench, Arc<Mutex<Vec<Value>>>) {
    let asked: Arc<Mutex<Vec<Value>>> = Default::default();
    let (a, b) = (asked.clone(), asked.clone());
    let words = Arc::new(Mutex::new(json!({ "files": if from { json!(["offer.pdf"]) } else { json!([]) }, "text": if from { "## offer.pdf\n\nTwo TVs, and a tv outside." } else { "" } })));
    let w = words.clone();
    let rec = Recording::default()
        .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 1, "rooms": 1 }], "example": "", "folder": "" })))
        .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
        .on("plan", "open", move |v| Ok(json!({ "name": v["name"], "plan": { "house": "Lake House" }, "text": "{}", "loaded": loaded, "from": from })))
        .on("plan", "look", |_| Ok(json!({ "house": "Lake House", "ok": true, "counts": { "floors": 1, "rooms": 1 }, "floors": [{ "name": "Main Floor", "rooms": [{ "name": "Den" }] }] })))
        .on("plan", "source", move |_| Ok(w.lock().unwrap().clone()))
        .on("plan", "source_add", move |v| { b.lock().unwrap().push(v.clone()); *words.lock().unwrap() = json!({ "files": [], "text": v["text"] }); Ok(json!({})) })
        .on("plan", "compare", move |_| Ok(compared.clone()))
        .on("plan", "lost", |_| Ok(json!({ "known": true, "names": ["Den Fan"] })))
        .on("plan", "load_status", |_| Ok(json!({ "id": 0, "state": "idle" })))
        .on("system", "tree", |_| Ok(json!({ "devices": 9, "agents": 2 })));
    let mut t = Bench::sized(ui_plan::module(), rec, 1500.0, 1000.0);
    t.settle();
    t.click("Lake House");
    t.settle();
    (t, a)
}
/// A plan of a house, not loaded there: the keys are compared too, and the answer goes by name (#73 and what came with it).
#[test]
fn an_answer_by_name_says_so_and_names_the_keys() {
    let (mut t, _) = page_with(json!({ "when": "Dec 23, 16:10", "project": "Lake House", "same": true }), false, json!({ "right": false, "by": "name", "compare": { "keys": { "want": 12, "right": 11, "wrong": ["Den/Keypad: \"All Off\" is on place 2, in the plan on place 1"] } } }));
    t.world().shared.project = "Lake House".into();
    t.settle();
    t.click("Compare with the controller");
    t.settle();
    assert!(says(&t, "everything is compared by its name") && says(&t, "Keys of keypads") && says(&t, "Different: Den/Keypad: \"All Off\" is on place 2"), "{:?}", t.names());
}
fn says(t: &Bench, w: &str) -> bool { t.names().iter().any(|n| n.contains(w)) }

#[test]
fn it_says_where_the_plan_is() {
    let (t, _) = page(Value::Null, false);
    assert!(says(&t, "1 floor, 1 room") && t.sees("Plan on this computer"), "{:?}", t.names());
    let (mut t, _) = page(json!({ "when": "Dec 23, 16:10", "project": "Lake House", "same": true }), false);
    assert!(!says(&t, "Not on a controller"));
    t.world().shared.project = "Lake House".into();
    t.settle();
    assert!(says(&t, "Loaded on Dec 23, 16:10. From here on, work in"), "{:?}", t.names());
    t.click("Compare with the controller");
    t.settle();
    assert!(says(&t, "Everything in this plan is on the controller.") && says(&t, "On the controller but not in this plan: Den Fan."), "{:?}", t.names());
    t.click("Close");
    // Before it is loaded again, what goes has a name.
    t.click("Load Project...");
    t.settle();
    assert!(says(&t, "so it goes: Den Fan."), "{:?}", t.names());
    t.click("Cancel");
    t.world().shared.project = "Cabin".into();
    t.settle();
    assert!(says(&t, "Loaded on Dec 23, 16:10 into Lake House. This controller holds Cabin."), "{:?}", t.names());
    t.click("Load Project...");
    t.settle();
    assert!(!says(&t, "Den Fan"), "{:?}", t.names());
}

/// What the drivers did not get when it was loaded is still said on the page of the plan.
#[test]
fn what_was_not_set_stays_to_be_read() {
    let l = json!({ "when": "Dec 27, 9:10", "project": "Lake House", "same": true, "right": false, "settings_refused": [], "not_put_on_the_controller": [{ "device": "Den/Pad", "properties": [], "parts": ["Second Screen"] }],
        "properties": { "want": 2, "given": 1, "already": 0, "refused": [{ "device": "Den/TV", "property": "Range", "why": "99 is more than 60" }], "changed_again": [] } });
    let (t, _) = page(l, false);
    assert!(says(&t, "Not set: Den/TV (Range). Reason: 99 is more than 60.") && says(&t, "Den/Pad (Second Screen)"), "{:?}", t.names());
}

/// The controller holds a house of the same name, and the plan was never loaded: nobody may take one for the other.
#[test]
fn a_house_of_the_same_name_is_not_the_plan() {
    let (mut t, _) = page(Value::Null, false);
    t.world().shared.project = "lake house".into();
    t.settle();
    assert!(says(&t, "nothing here changes the controller until you press Load Project"), "{:?}", t.names());
    t.world().shared.project = "Cabin".into();
    t.settle();
    assert!(!says(&t, "nothing here changes the controller"));
}

#[test]
fn the_proposal_can_be_read_again() {
    let (mut t, _) = page(Value::Null, true);
    t.click("More for this plan");
    t.click("Show my proposal");
    t.settle();
    assert!(t.sees("My proposal") && says(&t, "Two TVs, and a tv outside."), "{:?}", t.names());
    t.fill("Find in the proposal", "tv");
    t.settle();
    assert!(t.sees("In 2 places"), "{:?}", t.names());
    t.click("Close");
    t.settle();
    assert!(!t.sees("My proposal"));
    let (mut t, asked) = page(Value::Null, false);
    t.click("More for this plan");
    t.click("Attach a proposal...");
    t.settle();
    t.fill("Words of the proposal", "Three rooms.");
    t.click("Attach these words");
    t.settle();
    assert_eq!(asked.lock().unwrap()[0], json!({ "name": "Lake House", "text": "Three rooms." }));
    assert!(says(&t, "Three rooms."), "{:?}", t.names());
}
