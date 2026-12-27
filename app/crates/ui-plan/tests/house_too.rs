//! The plan beside the house that is connected: what the two and OvrC know about the same thing stands together, and goes
//! from one to the other with a click. Whatever changes the house asks first.
use area::record::Recording;
use area::testing::Bench;
use area::{Msg, Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The page with answers that a test can change, by "area/op", and the plan as it is kept.
struct Page { t: Bench, says: Arc<Mutex<HashMap<String, Value>>>, kept: Arc<Mutex<Value>> }
const OPS: &[(&str, &str)] = &[
    ("plan", "differences"), ("plan", "take"), ("plan", "from_house"), ("plan", "place"), ("plan", "extras_state"), ("plan", "extras_take"), ("plan", "push_extras"), ("plan", "lost"), ("plan", "compare"), ("plan", "load"), ("plan", "load_status"), ("plan", "remove"), ("plan", "blueprint_file"), ("plan", "papers"), ("plan", "trash"),
    ("connections", "connect"), ("connections", "disconnect"), ("system", "set_button"), ("system", "tree"), ("system", "project"), ("ovrc", "house"), ("place", "find"), ("place", "check"), ("net", "devices"),
];
impl Page {
    fn new(open: Value, says: &[(&str, Value)]) -> Page { Page::with(open, says, json!([{ "name": "Lake House", "devices": 1, "rooms": 1 }])) }
    fn with(open: Value, says: &[(&str, Value)], plans: Value) -> Page {
        let kept = Arc::new(Mutex::new(open["plan"].clone()));
        let says: Arc<Mutex<HashMap<String, Value>>> = Arc::new(Mutex::new(says.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()));
        let (a, b, c) = (kept.clone(), kept.clone(), kept.clone());
        let mut rec = Recording::default()
            .on("plan", "plans", move |_| Ok(json!({ "plans": plans, "example": "Example House", "folder": "" })))
            .on("plan", "ai", |_| Ok(json!({ "program": "Codex", "id": 0, "state": "idle" })))
            .on("plan", "ai_start", |v| Ok(json!({ "program": "Codex", "id": 1, "state": "running", "name": v["name"], "changes": true })))
            .on("plan", "open", move |v| { let mut o = open.clone(); o["name"] = v["name"].clone(); o["plan"] = a.lock().unwrap().clone(); o["text"] = json!("{}"); Ok(o) })
            .on("plan", "keep", move |v| { *b.lock().unwrap() = v["plan"].clone(); Ok(json!({ "name": v["name"] })) })
            .on("plan", "look", move |_| Ok(c.lock().unwrap()["look"].clone()));
        for (area, op) in OPS {
            let (s, key) = (says.clone(), format!("{area}/{op}"));
            rec = rec.on(area, op, move |_| s.lock().unwrap().get(&key).cloned().ok_or_else(|| area::AreaError::bad_request("Nothing is known about it")));
        }
        rec.status["director"] = json!({ "name": "Lake House", "uuid": "000FFF11", "version": "3.4.2" });
        let mut t = Bench::sized(ui_plan::module(), rec, 1500.0, 1000.0);
        t.world().shared.project = "Lake House".into();
        t.settle();
        Page { t, says, kept }
    }
    /// The same with the plan open.
    fn open(open: Value, says: &[(&str, Value)]) -> Page { let mut p = Page::new(open, says); p.t.click("Lake House"); p.t.settle(); p }
    fn now(&self, op: &str, v: Value) { self.says.lock().unwrap().insert(op.into(), v); }
    fn says(&self, words: &str) -> bool { self.t.names().iter().any(|n| n.contains(words)) }
    #[track_caller]
    fn told(&self, words: &str) { assert!(self.says(words), "no \"{words}\": {:#?}", self.t.names()) }
    fn undo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); self.t.settle() }
    fn sent(&mut self) -> Vec<Msg> { self.t.world().sent.clone() }
}
fn look() -> Value { json!({ "house": "Lake House", "city": "Tampa", "ok": true, "counts": { "floors": 1, "rooms": 1, "devices": 1 }, "floors": [{ "name": "Main Floor", "rooms": [{ "name": "Den", "devices": [{ "name": "TV", "full": "Den/TV", "driver": "tv.c4z", "what": "TV" }] }] }] }) }
fn plan() -> Value { json!({ "house": "Lake House", "look": look() }) }
fn loaded() -> Value { json!({ "plan": plan(), "loaded": { "when": "Dec 23, 16:10", "project": "Lake House", "controller": "000FFF11", "same": true } }) }
fn hdmi() -> Value {
    json!({ "id": "connection:Den/TV HDMI 1", "kind": "connection", "name": "TV, HDMI 1", "plan": "Player, HDMI Out", "house": "Nothing", "takes": true, "item": "12",
        "send": [{ "area": "connections", "op": "connect", "args": { "from": 7, "to": 12 } }] })
}
fn button() -> Value { json!({ "id": "button:Den/Keypad 2/name", "kind": "button", "name": "Keypad, button 2", "plan": "Called Movie", "house": "Called Two", "takes": true, "send": [{ "area": "system", "op": "set_button", "args": { "id": 5, "button": 2, "field": "name", "value": "Movie" } }] }) }
fn two() -> Value { json!({ "ok": true, "house": { "name": "Lake House" }, "rows": [hdmi(), button()] }) }

#[test]
fn a_difference_goes_to_the_house_after_a_question_and_undo_takes_it_back() {
    let mut p = Page::open(loaded(), &[("plan/differences", two()), ("connections/connect", json!({ "undo": [{ "area": "connections", "op": "disconnect", "args": { "from": 7, "to": 12 } }] })), ("connections/disconnect", json!({}))]);
    p.t.click("Plan and house");
    p.told("Player, HDMI Out"); p.told("Called Two");
    p.t.click_nth("To the house...", 0);
    p.told("Send 1 difference to the house?"); p.told("Lake House changes right away");
    assert!(!p.t.asked("connections", "connect"), "nothing goes before the answer");
    p.t.click("Cancel");
    assert!(!p.t.asked("connections", "connect"));
    p.t.click_nth("To the house...", 0);
    p.now("plan/differences", json!({ "ok": true, "house": { "name": "Lake House" }, "rows": [button()] }));
    p.t.click("Send to the house");
    p.t.wait_for("TV, HDMI 1 is in the house now");
    // Only what was asked for: the button stays as it is there.
    assert_eq!(p.t.calls("connections", "connect"), [json!({ "from": 7, "to": 12 })]);
    assert!(!p.t.asked("system", "set_button") && !p.says("Player, HDMI Out"));
    p.undo();
    assert_eq!(p.t.calls("connections", "disconnect"), [json!({ "from": 7, "to": 12 })]);
}

#[test]
fn what_the_house_has_comes_into_the_plan() {
    let mut p = Page::open(loaded(), &[("plan/differences", two()), ("plan/take", json!({ "taken": ["connection:Den/TV HDMI 1", "button:Den/Keypad 2/name"], "left": [], "undo": [{ "op": "keep", "args": { "name": "Lake House", "plan": plan() } }] }))]);
    p.t.click("Plan and house");
    p.now("plan/differences", json!({ "ok": true, "house": { "name": "Lake House" }, "rows": [] }));
    p.t.click("All into the plan");
    p.t.wait_for("The plan and the house are the same");
    assert_eq!(p.t.calls("plan", "take"), [json!({ "name": "Lake House", "rows": ["connection:Den/TV HDMI 1", "button:Den/Keypad 2/name"] })]);
    assert!(!p.t.asked("connections", "connect"), "the house stays as it is");
    p.undo();
    assert_eq!(p.t.calls("plan", "keep").len(), 1);
}

/// Loaded on one controller, and another one with a house of the same name is connected.
#[test]
fn another_controller_with_the_same_name_is_not_this_house() {
    let mut o = loaded();
    o["loaded"]["controller"] = json!("000FFF99");
    let mut p = Page::open(o, &[("plan/differences", two()), ("plan/extras_state", json!({ "found": true, "own": true, "has": true, "differs": ["rack"], "newer": "system" }))]);
    p.told("on another controller"); p.told("This one also holds a house called Lake House.");
    assert!(!p.says("The system has a newer version"), "that is another house");
    p.t.click("Plan and house");
    p.told("the plan belongs to another house");
}

#[test]
fn the_house_that_is_connected_becomes_a_plan() {
    let mut p = Page::with(json!({ "plan": plan() }), &[("plan/from_house", json!({ "name": "Lake House" }))], json!([]));
    p.told("Lake House is connected"); p.told("Nothing on the controller changes");
    p.t.click("Make a plan from Lake House");
    p.t.settle();
    assert_eq!(p.t.calls("plan", "from_house"), [json!({})]);
    p.told("Main Floor");
    // A house that has one is not offered a second.
    let mut p = Page::with(json!({ "plan": plan() }), &[], json!([{ "name": "Lake House", "project": "Lake House", "controller": "000FFF11", "made": true, "devices": 1, "rooms": 1 }]));
    assert!(!p.t.sees("Make a plan from Lake House"));
    p.t.click("Open the plan Lake House");
    p.told("Main Floor");
}

/// Sunset needs a place. It is taken from who knows it, not written into a file.
#[test]
fn the_place_comes_from_ovrc_when_the_project_has_none() {
    let mut v = plan();
    v["look"]["placeless"] = json!(["place on the map"]);
    v["look"]["problems"] = json!([{ "text": "A schedule at sunset needs latitude and longitude" }]);
    v["look"]["ok"] = json!(false);
    let mut p = Page::open(json!({ "plan": v }), &[("plan/place", json!({ "plan": { "city": "Tampa" }, "house": { "city": "Tampa", "postal": "33601", "lat": 0, "lng": 0, "timezone": "America/New_York" }, "missing": ["Zip code"] })), ("place/check", json!({ "wrong": [] })),
        ("ovrc/house", json!({ "signed_in": true, "place": { "city": "Tampa", "postal": "33601", "country_code": "US", "timezone": "America/New_York", "lat": 27.95, "lng": -82.46 } }))]);
    p.told("Where is it?");
    p.t.click("To do (1)");
    p.t.click("Set the place...");
    p.told("Where is Lake House?"); p.told("27.9500, -82.4600");
    p.t.click("Take it from OvrC");
    let k = p.kept.lock().unwrap().clone();
    assert_eq!((&k["zip"], &k["timezone"], &k["latitude"], &k["longitude"]), (&json!("33601"), &json!("America/New_York"), &json!("27.95"), &json!("-82.46")));
}

#[test]
fn the_question_before_loading_names_what_is_filled_in_and_what_is_put_back() {
    let place = json!({ "plan": {}, "fill": [{ "key": "zip", "what": "Zip code", "value": "33601", "from": "the project on the controller" }], "missing": [], "information": ["Owner", "Notes"] });
    let mut p = Page::open(loaded(), &[("plan/place", place), ("system/tree", json!({ "devices": 9, "agents": 2 })), ("plan/lost", json!({ "known": true, "names": ["Den Fan"], "items": [{ "id": 44, "name": "Den Fan" }] })), ("plan/load_status", json!({ "id": 0, "state": "idle" })), ("plan/load", json!({})), ("plan/take", json!({ "taken": ["Den Fan"] }))]);
    p.t.click("Load Project...");
    p.t.settle();
    p.told("Filled in for you: zip code 33601 from the project on the controller.");
    p.told("Put back the Information of this project: Owner, Notes");
    // What was added there since goes, or comes into the plan first.
    p.t.click("Add it to the plan");
    assert_eq!(p.t.calls("plan", "take"), [json!({ "name": "Lake House", "items": [44] })]);
    p.t.click("Put back the Information of this project: Owner, Notes");
    p.t.fill("Name of the project that is replaced", "Lake House");
    p.t.click("Load Project");
    assert_eq!(p.t.calls("plan", "load"), [json!({ "name": "Lake House", "keep_information": false, "confirm": true })]);
}

/// Made from a house: loading it would take away what no plan can hold, so only the differences are offered.
#[test]
fn a_plan_made_from_a_house_warns_before_it_replaces_it() {
    let o = json!({ "plan": plan(), "loaded": { "when": "Dec 25, 9:00", "project": "Lake House", "controller": "000FFF11", "same": true, "made": true, "scripts": 12 } });
    let mut p = Page::open(o, &[("plan/differences", two()), ("system/tree", json!({ "devices": 9, "agents": 2 })), ("plan/lost", json!({ "known": true, "names": [], "items": [] }))]);
    p.told("Made from Lake House on Dec 25, 9:00.");
    // The blue button is the way that takes nothing away.
    assert!(!p.t.sees("Load Project...") && p.t.sees("Plan and house..."));
    p.t.world().outbox.push(Msg::Run("plan.load".into()));
    p.t.settle();
    p.told("12 scripts of it are not in the plan");
    p.t.click("Send only the differences");
    p.told("Player, HDMI Out");
    assert!(!p.t.asked("plan", "load"));
}

#[test]
fn a_newer_drawing_on_the_system_is_said_and_taken() {
    let mut p = Page::open(loaded(), &[("plan/extras_state", json!({ "found": true, "own": true, "same": false, "has": true, "differs": ["rack"], "newer": "system" })), ("plan/extras_take", json!({})), ("plan/push_extras", json!({}))]);
    p.told("The system has a newer version of this: rack.");
    p.t.click("Take the system's into the plan...");
    assert!(!p.t.asked("plan", "extras_take"));
    p.t.click("Take them");
    assert_eq!(p.t.calls("plan", "extras_take"), [json!({ "name": "Lake House" })]);
    p.t.click("Send mine to the system");
    assert_eq!(p.t.calls("plan", "push_extras").len(), 1);
}

#[test]
fn what_the_comparison_finds_can_be_shown_and_added() {
    let mut p = Page::open(loaded(), &[("plan/compare", json!({ "right": true, "compare": {} })), ("plan/lost", json!({ "known": true, "names": ["Den Fan", "Attic"], "items": [{ "id": 44, "name": "Den Fan" }, { "id": 45, "name": "Attic" }] })), ("plan/take", json!({ "taken": ["Den Fan"] }))]);
    p.t.click("Compare with the controller");
    p.t.click("Add Den Fan to the plan");
    assert_eq!(p.t.calls("plan", "take"), [json!({ "name": "Lake House", "items": [44] })]);
    p.t.click("Show Attic");
    assert!(p.sent().iter().any(|m| matches!(m, Msg::OpenItem { area: "system", id: 45 })));
}

/// A plan goes with a button in plain sight. It asks, and Undo is offered at once.
#[test]
fn a_plan_is_deleted_and_comes_back() {
    let mut p = Page::open(json!({ "plan": plan() }), &[("plan/remove", json!({ "undo": [{ "op": "keep", "args": { "name": "Lake House", "plan": plan() } }] }))]);
    p.t.click("Delete this plan...");
    p.told("Delete this plan?");
    assert!(!p.t.asked("plan", "remove"));
    p.t.click("Delete");
    assert_eq!(p.t.calls("plan", "remove"), [json!({ "name": "Lake House" })]);
    p.t.click("Undo");
    p.t.settle();
    assert_eq!(p.t.calls("plan", "keep").len(), 1);
}

#[test]
fn a_blueprint_is_added_and_removed_in_plain_sight() {
    let mut v = plan();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../crates/areas/c4-area-plan/example");
    v["blueprints"] = json!([{ "name": "Main Floor", "file": "example-house-plans.pdf", "page": 1 }]);
    v["look"]["drawings"] = json!(dir);
    v["look"]["blueprints"] = json!(c4_area_plan::blueprint::of(&v, std::path::Path::new(dir)));
    let mut p = Page::open(json!({ "plan": v }), &[]);
    p.t.click("Blueprints");
    p.t.wait_for("The drawing");
    assert!(p.t.sees("Add a blueprint..."), "{:?}", p.t.names());
    p.t.click("Remove this blueprint...");
    p.t.click("Remove");
    p.t.settle();
    assert_eq!(p.kept.lock().unwrap()["blueprints"].as_array().map_or(0, Vec::len), 0);
    p.t.click("Undo");
    p.t.settle();
    assert_eq!(p.kept.lock().unwrap()["blueprints"].as_array().map_or(0, Vec::len), 1);
}

#[test]
fn what_is_left_in_the_house_leads_to_its_page() {
    let mut v = plan();
    v["look"]["todo"] = json!([{ "kind": "address", "what": "Give them an address", "with": ["Den/TV"] }, { "kind": "sound", "what": "Record the announcements", "with": [] }]);
    v["look"]["guessed"] = json!(["Den/TV: port 80"]);
    v["look"]["not_known"] = json!(["Den/TV: \"adress\""]);
    let mut p = Page::open(json!({ "plan": v }), &[]);
    p.t.click("To do");
    assert!(p.t.sees("Not understood") && p.t.sees("Den/TV: \"adress\""), "{:?}", p.t.names());
    p.t.click("Open Network");
    assert!(p.sent().iter().any(|m| matches!(m, Msg::Other { to: "connections", what: "network", .. })));
    p.t.click("Open Agents");
    assert!(p.sent().iter().any(|m| matches!(m, Msg::Show("agents"))));
    p.t.click("Fill in here");
    assert!(p.t.sees("Close this device"), "the TV is open: {:?}", p.t.names());
    p.t.click("To do");
    p.t.click("Show");
    assert!(p.t.sees("Close this device"));
}

/// Any AI: its own name stands on the page, and it is told in one's own words what the house should do.
#[test]
fn the_programming_is_said_in_ones_own_words() {
    let mut p = Page::open(json!({ "plan": plan() }), &[]);
    p.t.click("Programming");
    p.told("What do you want it to do?");
    p.t.click("All lights off at 11 PM");
    p.t.click("Write it into the plan");
    let c = p.t.calls("plan", "ai_start");
    assert_eq!(c, [json!({ "name": "Lake House", "text": "Programming: All lights off at 11 PM", "files": [] })]);
}

/// Every tab says itself what it is for, and Connections says how it differs from the page of the same name.
#[test]
fn every_tab_explains_itself() {
    let mut p = Page::open(json!({ "plan": plan() }), &[]);
    assert!(p.t.sees("What House is for"));
    for (tab, title) in [("Connections", "Connections of the plan"), ("Ports and Outlets", "Ports and Outlets"), ("Programming", "Programming")] {
        p.t.click(tab);
        assert!(p.t.sees(&format!("What {title} is for")), "{tab}: {:?}", p.t.names());
        // A click tells the rest of it.
        if tab == "Connections" { p.t.click("What Connections of the plan is for"); p.told("each new line can be made there too: you are asked first"); }
    }
}

/// The address of a device is chosen from what answers in the house: the one that fits comes first.
#[test]
fn an_address_is_taken_from_what_answers() {
    let mut v = plan();
    v["look"]["floors"][0]["rooms"][0]["devices"][0]["model"] = json!("OLED65C3");
    v["devices"] = json!([{ "name": "TV", "room": "Den", "driver": "tv.c4z", "model": "OLED65C3" }]);
    v["floors"] = json!([{ "name": "Main Floor", "rooms": ["Den"] }]);
    let mut p = Page::open(json!({ "plan": v }), &[("net/devices", json!({ "devices": [{ "id": 1, "ip": "192.0.2.20", "mac": "00:11:22:33:44:55", "name": "Printer", "maker": "HP" }, { "id": 2, "ip": "192.0.2.31", "mac": "00:11:22:33:44:66", "name": "webOS", "maker": "LG", "model": "OLED65C3PUA" }] })),
        ("ovrc/house", json!({ "signed_in": true, "devices": [{ "id": "a", "name": "Den TV", "address": "192.0.2.31", "brand": "LG", "model": "OLED65C3" }] }))]);
    p.t.click("TV");
    p.t.settle();
    p.t.click("Use 192.0.2.31");
    p.t.settle();
    assert_eq!(p.kept.lock().unwrap()["devices"][0]["address"], "192.0.2.31");
}

/// The first page of the printouts and the last word of the guide: whoever knows the name is one click away.
#[test]
fn the_papers_get_the_names_from_who_has_them() {
    let made = json!({ "file": "", "pages": [], "notes": [], "parts": [] });
    let owner = json!({ "information": { "owner": {}, "dealer": { "name": "Bay Smart Homes", "phone": "555 0100" } } });
    let mut p = Page::open(json!({ "plan": plan() }), &[("plan/papers", made), ("system/project", owner), ("ovrc/house", json!({ "signed_in": true, "address": "1 Lake Road, Tampa", "customer": { "display": "Pat Example", "phone": "555 0101" } }))]);
    p.t.click("Save or print");
    p.t.click("Installer printouts (PDF)");
    p.told("On the first page"); p.told("Pat Example, 1 Lake Road, Tampa, 555 0101");
    p.t.click("Take it from OvrC");
    assert_eq!(p.t.calls("plan", "papers").last().unwrap(), &json!({ "name": "Lake House", "customer": "Pat Example", "address": "1 Lake Road, Tampa", "phone": "555 0101" }));
    p.t.click("For the customer");
    p.t.click("Use Bay Smart Homes, 555 0100");
    assert_eq!(p.t.calls("plan", "papers").last().unwrap()["from"], "Bay Smart Homes, 555 0100");
}

/// What did not come back after a load is said, with the way to the page where it is typed.
#[test]
fn what_was_not_put_back_after_a_load_is_said() {
    let mut p = Page::open(loaded(), &[("system/tree", json!({ "devices": 0, "agents": 0 })), ("plan/lost", json!({ "known": true, "names": [], "items": [] })), ("plan/load_status", json!({ "id": 0, "state": "idle" })), ("plan/load", json!({}))]);
    p.t.click("Load Project...");
    p.now("plan/load_status", json!({ "id": 1, "state": "done", "result": { "right": true, "compare": {}, "beside": { "information": { "kept": false, "why": "No answer." }, "labels": { "kept": true } } } }));
    p.t.click_nth("Load Project", 0);
    p.t.settle();
    p.told("The owner, the dealer and the notes were not put back: No answer.");
    assert!(!p.says("The drawings, racks and labels are not on the system"));
    p.t.click("Open Information");
    assert!(p.sent().iter().any(|m| matches!(m, Msg::Other { to: "system", what: "tab", .. })));
}
