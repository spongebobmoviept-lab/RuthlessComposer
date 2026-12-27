//! The page Plan on made-up answers: writing a plan with the AI, changing one, and what is still open.
use area::record::Recording;
use area::testing::Bench;
use egui_kittest::kittest::{NodeT, Queryable};
use area::{Value, json};
use std::sync::{Arc, Mutex};

fn house(name: &str, devices: Value) -> Value {
    json!({ "house": name, "ok": true, "counts": { "floors": 1, "rooms": 2, "devices": 2 }, "floors": [{ "name": "Main Floor", "rooms": [{ "name": "Kitchen", "devices": devices }, { "name": "Den", "devices": [] }] }] })
}
fn cans() -> Value { json!([{ "name": "Cans", "full": "Kitchen/Cans", "driver": "dimmer.c4i", "what": "Dimmer" }]) }

/// The page, with an AI that does what the test puts into `ai`, and everything that was asked of it.
struct Page { t: Bench, ai: Arc<Mutex<Value>>, plans: Arc<Mutex<Vec<&'static str>>>, asked: Arc<Mutex<Vec<(String, Value)>>>, kept: Arc<Mutex<Value>> }
impl Page {
    fn new(program: Option<&str>) -> Page { Page::after(program, None) }
    /// With what was left of a new plan when the program was closed the last time.
    fn after(program: Option<&str>, draft: Option<Value>) -> Page {
        let ai = Arc::new(Mutex::new(json!({ "program": program, "id": 0, "state": "idle" })));
        let plans: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(vec!["Lake House"]));
        let asked: Arc<Mutex<Vec<(String, Value)>>> = Default::default();
        let (a, b, c, p) = (ai.clone(), ai.clone(), asked.clone(), plans.clone());
        let note = |op: &'static str, answer: Value| { let asked = asked.clone(); move |v: &Value| { asked.lock().unwrap().push((op.into(), v.clone())); Ok(answer.clone()) } };
        let kept = Arc::new(Mutex::new(json!({ "house": "Lake House" })));
        let (k, l) = (kept.clone(), kept.clone());
        let rec = Recording::default()
            .on("plan", "plans", move |_| Ok(json!({ "plans": p.lock().unwrap().iter().map(|n| json!({ "name": n, "devices": 2, "rooms": 2 })).collect::<Vec<_>>(), "example": "Example House", "folder": "" })))
            .on("plan", "ai", move |_| Ok(a.lock().unwrap().clone()))
            .on("plan", "ai_start", move |v| {
                c.lock().unwrap().push(("ai_start".into(), v.clone()));
                *b.lock().unwrap() = json!({ "program": "Claude Code", "id": 1, "state": "running", "name": v["name"], "changes": v["name"].is_string(), "steps": [{ "at": 0, "text": "Claude reads it" }], "seconds": 3.0 });
                Ok(b.lock().unwrap().clone())
            })
            .on("plan", "ai_stop", note("ai_stop", json!({ "stopping": true })))
            .on("plan", "brief", note("brief", json!({ "text": "for an AI" })))
            .on("plan", "proposal", note("proposal", json!({ "text": "Words of the file", "pages": 0 })))
            .on("plan", "ai_draft", |_| Ok(house("Maple Lane", cans())))
            .on("plan", "open", move |v| Ok(json!({ "name": v["name"], "plan": k.lock().unwrap().clone(), "text": "{}" })))
            .on("plan", "keep", move |v| { *l.lock().unwrap() = v["plan"].clone(); Ok(json!({ "name": v["name"] })) })
            .on("plan", "look", |v| {
                let mut l = house(v["name"].as_str().unwrap(), cans());
                if v["name"] == "Lake House" { l["waiting"] = json!(["Kitchen/Access Point 1", "Den/Access Point 2", "Den/Alarm"]); l["notes"] = json!("The pool has no controls.") }
                Ok(l)
            });
        let mut t = Bench::begun(ui_plan::module(), rec, 1280.0, 800.0, |s| if let Some(d) = draft { s.set("plan.draft", d) });
        t.settle();
        *kept.lock().unwrap() = json!({ "house": "Lake House", "site": "Lake" });
        Page { t, ai, plans, asked, kept }
    }
    /// What the AI says of itself from now on.
    fn now(&mut self, v: Value) {
        let mut a = self.ai.lock().unwrap();
        for (k, v) in v.as_object().unwrap() { a[k] = v.clone() }
        drop(a);
        self.t.world().ops.refresh("plan");
        self.t.settle();
    }
    fn asked(&self, op: &str) -> Vec<Value> { self.asked.lock().unwrap().iter().filter(|a| a.0 == op).map(|a| a.1.clone()).collect() }
}

/// #101: what was begun for a new plan is there after the next start, until it is used.
#[test]
fn a_new_plan_that_was_begun_is_kept() {
    let mut p = Page::new(Some("Claude Code"));
    assert!(p.t.world().settings.get("plan.draft").is_none_or(Value::is_null));
    p.t.fill("What the house should have", "Two floors and a pool");
    p.t.settle();
    let draft = p.t.world().settings.get("plan.draft").cloned().unwrap();
    assert_eq!((draft["text"].as_str().unwrap().trim(), &draft["files"]), ("Two floors and a pool", &json!([])));
    // The next start. A file that is gone in the meantime is let go.
    let mut p = Page::after(Some("Claude Code"), Some(json!({ "text": draft["text"], "files": ["/nowhere/at-all.txt"] })));
    p.t.click("Write the plan with Claude Code");
    assert_eq!(p.asked("ai_start"), [json!({ "text": "Two floors and a pool", "files": [] })]);
}
#[test]
fn a_proposal_becomes_a_plan_while_somebody_watches() {
    let mut p = Page::new(Some("Claude Code"));
    assert!(p.t.sees("New plan") && p.t.sees("Write the plan with Claude Code"));
    p.t.fill("What the house should have", "A kitchen with cans, and a den.");
    p.t.click("Write the plan with Claude Code");
    assert_eq!(p.asked("ai_start"), [json!({ "text": "A kitchen with cans, and a den.", "files": [] })]);
    assert!(p.t.sees("Claude Code is writing the plan") && p.t.sees("Claude reads it"));

    // It grows before anything is kept.
    p.now(json!({ "steps": [{ "at": 0, "text": "Claude reads it" }, { "at": 5, "text": "Writes the house down" }], "grows": 3, "rooms": 2, "devices": 1, "seconds": 43 }));
    assert!(p.t.sees("Kitchen") && p.t.sees("Cans") && p.t.sees("2 rooms, 1 device so far") && p.t.sees("0:43"), "{:?}", p.t.names());
    p.t.click("Stop");
    assert_eq!(p.asked("ai_stop").len(), 1);

    // The first version is kept: it opens by itself, and the AI goes on.
    p.plans.lock().unwrap().insert(0, "Maple Lane");
    p.now(json!({ "name": "Maple Lane", "steps": [{ "at": 60, "text": "2 things to correct" }] }));
    assert!(p.t.sees("2 things to correct") && p.t.sees("To do") && !p.t.sees("Claude Code is writing the plan"));
    // Its last words stay until they are put away.
    p.now(json!({ "state": "done", "said": "The alarm needs a driver." }));
    assert!(p.t.sees("The alarm needs a driver.") && !p.t.sees("2 things to correct"));
    p.t.click("Put these words away");
    assert!(!p.t.sees("The alarm needs a driver."));
    // The page for the next one is empty again.
    p.t.click_nth("New plan", 0);
    assert!(p.t.sees("What should the house have?") && !p.t.sees("A kitchen with cans, and a den."));
}

#[test]
fn a_run_that_fails_keeps_the_words() {
    let mut p = Page::new(Some("Claude Code"));
    p.t.fill("What the house should have", "A den.");
    p.t.click("Write the plan with Claude Code");
    p.now(json!({ "state": "failed", "error": "Claude Code is not signed in on this computer." }));
    assert!(p.t.sees("What should the house have?") && p.t.sees("Write the plan with Claude Code"));
    p.t.click("Write the plan with Claude Code");
    assert_eq!(p.asked("ai_start")[1]["text"], "A den.");
}

#[test]
fn a_change_in_words_can_be_taken_back() {
    let mut p = Page::new(Some("Claude Code"));
    p.t.click("Lake House");
    p.t.click("Change with AI...");
    p.t.fill("What should be different", "The TV becomes a projector.");
    p.t.click("Change the plan");
    assert_eq!(p.asked("ai_start"), [json!({ "name": "Lake House", "text": "The TV becomes a projector.", "files": [] })]);
    assert!(p.t.sees("Claude reads it") && p.t.sees("Lake House"));
    // It wrote over the plan itself.
    let ops = p.t.world().ops.clone();
    let _ = ops.run("plan", "keep", json!({ "name": "Lake House", "plan": { "house": "Lake House", "site": "Projector" } }));
    p.now(json!({ "state": "done", "said": "Done." }));
    let w = p.t.world();
    assert_eq!(w.undo.next_undo(), Some("Claude Code's change of Lake House"));
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    p.t.settle();
    assert_eq!(p.t.world().undo.next_redo(), Some("Claude Code's change of Lake House"));
}

#[test]
fn without_an_ai_the_words_are_copied() {
    let mut p = Page::new(None);
    assert!(!p.t.sees("Write the plan with Claude Code") && p.t.sees("Copy for another AI") && p.t.names().iter().any(|n| n.starts_with("No AI is on this computer yet")));
    p.t.fill("What the house should have", "A den.");
    p.t.click("Other ways");
    p.t.click("Copy for an AI connected to this program");
    assert_eq!(p.asked("brief"), [json!({ "text": "A den.", "files": [], "joined": true })]);
}

/// The example stays the example: what somebody changes in it is a plan of its own, and Claude gets a copy too.
#[test]
fn a_change_of_the_example_is_a_copy() {
    let mut p = Page::new(Some("Claude Code"));
    p.t.click("Look at the example house");
    p.t.click("Change with AI...");
    p.t.fill("What should be different", "No fan.");
    p.t.click("Change the plan");
    p.t.settle();
    assert_eq!(p.asked("ai_start"), [json!({ "name": "My example house", "text": "No fan.", "files": [] })]);
    assert_eq!(p.kept.lock().unwrap()["house"], "My example house");
}

#[test]
fn what_waits_for_a_driver_is_no_mistake() {
    let mut p = Page::new(None);
    p.t.click("Lake House");
    assert!(!p.t.sees("Ready") && p.t.sees("3 without a driver"));
    // Two that are alike are one line, and the note of the writer is another one.
    p.t.click("To do (2)");
    assert!(p.t.sees("Kitchen Access Point 1, Den Access Point 2") && p.t.sees("Den Alarm") && p.t.sees("The pool has no controls."));
}

/// A computer that never had Composer misses Control4's own driver files. The controller that is connected has them.
#[test]
fn the_own_files_of_control4_come_from_the_controller() {
    let have = Arc::new(Mutex::new(false));
    let (a, b) = (have.clone(), have.clone());
    let rec = Recording::default()
        .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 2, "rooms": 2 }], "example": "Example House", "folder": "" })))
        .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
        .on("plan", "open", |v| Ok(json!({ "name": v["name"], "plan": {}, "text": "{}" })))
        .on("drivers", "save_from_controller", move |v| { *a.lock().unwrap() = true; Ok(json!({ "saved": v["files"].as_array().unwrap().iter().map(|f| json!({ "file": f })).collect::<Vec<_>>(), "failed": [], "left": [] })) })
        .on("plan", "look", move |_| {
            let mut l = house("Lake House", cans());
            if !*b.lock().unwrap() { l["ok"] = json!(false); l["problems"] = json!([{ "text": "Control4's own driver files are not on this computer yet: light_v2.c4i, tv.c4i", "parts": ["light_v2.c4i", "tv.c4i"] }, { "text": "Light Kitchen/Cans: Cans cannot do that.", "after": true }]) }
            Ok(l)
        });
    let mut t = Bench::new(ui_plan::module(), rec);
    t.settle();
    t.click("Lake House");
    // Nobody had to ask: it is connected, so they were copied, and the plan is read again.
    t.settle();
    assert_eq!(t.calls("drivers", "save_from_controller"), [json!({ "files": ["light_v2.c4i", "tv.c4i"] })]);
    assert!(t.sees("Load Project...") && !t.sees("2 to fix"), "{:?}", t.names());
}

// ------------------------------------------------------------------ blueprints

/// A plan whose floor plan is the one of the example house. What is kept is read back.
fn drawn(blueprints: Value) -> (Bench, Arc<Mutex<Value>>) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../crates/areas/c4-area-plan/example");
    let device = |r: &str, n: &str, i: &str| json!({ "name": n, "full": format!("{r}/{n}"), "driver": "x.c4i", "what": n, "icon": i });
    let kept = Arc::new(Mutex::new(json!({ "floors": [{ "name": "Main Floor", "rooms": ["Kitchen", "Entry"] }, { "name": "Upstairs", "rooms": ["Hall"] }],
        "devices": [{ "name": "Cans", "room": "Kitchen" }, { "name": "Pendants", "room": "Kitchen" }, { "name": "Keypad", "room": "Entry" }, { "name": "Cans", "room": "Hall" }], "blueprints": blueprints })));
    let (a, b, c) = (kept.clone(), kept.clone(), kept.clone());
    let rec = Recording::default()
        .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 4, "rooms": 3 }], "example": "Example House", "folder": "" })))
        .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
        .on("plan", "open", move |v| Ok(json!({ "name": v["name"], "plan": *a.lock().unwrap(), "text": "{}" })))
        .on("plan", "keep", move |v| { *b.lock().unwrap() = v["plan"].clone(); Ok(json!({ "name": v["name"] })) })
        .on("plan", "blueprint_file", move |_| Ok(json!({ "file": "example-house-plans.pdf", "name": "House plans", "path": format!("{dir}/example-house-plans.pdf"), "pages": [{ "wide": 1224, "high": 792 }, { "wide": 1224, "high": 792 }] })))
        .on("plan", "look", move |_| {
            let k = c.lock().unwrap().clone();
            Ok(json!({ "house": "Lake House", "ok": true, "counts": { "devices": 4 }, "drawings": dir, "blueprints": c4_area_plan::blueprint::of(&k, std::path::Path::new(dir)),
                "floors": [{ "name": "Main Floor", "rooms": [{ "name": "Kitchen", "devices": [device("Kitchen", "Cans", "light"), device("Kitchen", "Pendants", "light")] }, { "name": "Entry", "devices": [device("Entry", "Keypad", "keypad")] }] }, { "name": "Upstairs", "rooms": [{ "name": "Hall", "devices": [device("Hall", "Cans", "light")] }] }],
                "scenes": [{ "name": "Dinner" }], "keypads": keypads(&k) }))
        });
    let mut t = Bench::new(ui_plan::module(), rec);
    t.settle();
    t.click("Lake House");
    t.click("Blueprints");
    (t, kept)
}
/// The keypads of a plan as they are looked at. A plan without any gets the one that every test may count on.
fn keypads(plan: &Value) -> Value {
    let Some(all) = plan["keypads"].as_object() else { return json!([{ "name": "Keypad", "room": "Entry", "full": "Entry/Keypad", "key": "Entry/Keypad", "places": 1, "keys": [{ "name": "Welcome", "size": 1, "does": "Kitchen Cans to 60%", "how": "do", "lights": ["Kitchen/Cans"] }] }]) };
    all.iter().map(|(k, keys)| {
        let keys: Vec<Value> = keys.as_array().unwrap().iter().map(|b| {
            let (how, what) = ["toggle", "on", "off", "scene"].iter().find_map(|h| Some((*h, b[*h].as_str()?))).unwrap_or_default();
            let what = if how.is_empty() || how == "scene" || what.contains('/') { what.to_string() } else { format!("{}/{what}", k.split('/').next().unwrap()) };
            json!({ "name": b["name"], "size": b["size"].as_i64().unwrap_or(1), "engraving": b["engraving"].as_str().unwrap_or(""), "does": what, "how": how, "what": what, "lights": if how == "scene" || how.is_empty() { json!([]) } else { json!([what]) } })
        }).collect();
        json!({ "name": "Keypad", "room": k.split('/').next(), "full": k, "key": k, "places": keys.iter().map(|b| b["size"].as_i64().unwrap()).sum::<i64>(), "keys": keys })
    }).collect()
}
fn main_floor(places: Value) -> Value { json!([{ "name": "Main Floor", "file": "example-house-plans.pdf", "page": 1, "rooms": { "Kitchen": [0.302, 0.2323, 0.5078, 0.471], "Entry": [0.3637, 0.471, 0.5284, 0.821] }, "places": places }]) }
fn near(v: &Value, x: f64, y: f64) -> bool { matches!((v[0].as_f64(), v[1].as_f64()), (Some(a), Some(b)) if (a - x).abs() < 0.01 && (b - y).abs() < 0.01) }

/// The pane of a device opens when it is let go, not when it is taken up: else the drawing slides away under the mouse, and a nudge
/// lands in another room.
#[test]
fn the_drawing_stays_still_under_a_mark_in_the_hand() {
    let (mut t, kept) = drawn(main_floor(json!({ "Entry/Keypad": [0.4, 0.7], "Kitchen/Cans": [0.35, 0.3], "Kitchen/Pendants": [0.45, 0.3] })));
    t.wait_for("The drawing");
    for open in [false, true] {
        let was: Vec<f64> = serde_json::from_value(kept.lock().unwrap()["blueprints"][0]["places"]["Entry/Keypad"].clone()).unwrap();
        let (paper, from) = (t.rect("The drawing", 0), t.rect("Entry Keypad", 0).center());
        t.press(from, true);
        for n in 1..=10 { t.h.hover_at(from + egui::vec2(2.0 * n as f32, 0.0)); t.h.run_steps(2); }
        assert_eq!(t.rect("The drawing", 0), paper, "open: {open}");
        t.press(from + egui::vec2(20.0, 0.0), false);
        t.settle();
        let now: Vec<f64> = serde_json::from_value(kept.lock().unwrap()["blueprints"][0]["places"]["Entry/Keypad"].clone()).unwrap();
        assert!(now[0] > was[0] && now[0] - was[0] < 0.04 && (now[1] - was[1]).abs() < 0.001, "open: {open}, {was:?} -> {now:?}");
        assert!(t.sees("Its buttons"), "{:?}", t.names());
    }
}

/// Space on a pin opens the pane at the right. The keyboard stays on that pin, so that Tab goes on from there.
#[test]
fn the_keyboard_stays_on_a_pin_when_its_pane_opens() {
    let (mut t, _) = drawn(main_floor(json!({ "Entry/Keypad": [0.4, 0.7], "Kitchen/Cans": [0.35, 0.3] })));
    t.wait_for("The drawing");
    let on_it = |t: &Bench| t.h.query_all_by_label("Entry Keypad").any(|n| n.accesskit_node().is_focused());
    // #140: and it can be seen where the keyboard is.
    let rings = |t: &Bench| t.h.output().shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.color == kit::colors().focus && r.stroke.width == 2.0)).count();
    let before = rings(&t);
    t.h.query_all_by_label("Entry Keypad").next().unwrap().focus();
    t.settle();
    assert!(on_it(&t));
    assert_eq!(rings(&t), before + 1);
    t.key(egui::Key::Space);
    assert!(t.sees("Its buttons") && on_it(&t), "{:?}", t.names());
}

/// In the smallest window the buttons above the drawing used to lie on each other: a click on Layers zoomed out.
#[test]
fn the_buttons_above_a_drawing_never_lie_on_each_other() {
    let (mut t, _) = drawn(main_floor(json!({ "Entry/Keypad": [0.4, 0.7], "Kitchen/Cans": [0.35, 0.3] })));
    t.wait_for("The drawing");
    for wide in [780.0, 800.0, 840.0, 900.0, 1000.0, 1280.0] {
        t.h.set_size(egui::vec2(wide, 640.0));
        t.settle();
        let mut there: Vec<(&str, egui::Rect)> = ["Add a blueprint...", "Remove this blueprint...", "More for this blueprint", "Layers", "Rooms: see where they are, and mark one by drawing across it", "Dark paper", "Zoom Out", "Zoom In", "Zoom to Fit. Once more for the whole sheet"]
            .into_iter().filter(|n| t.sees(n)).map(|n| (n, t.rect(n, 0))).collect();
        there.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        assert!(there.len() >= 5, "{wide}: {there:?}");
        for w in there.windows(2) { assert!(w[0].1.right() <= w[1].1.left() + 0.5, "{wide}: {w:?}") }
        assert!(there.last().unwrap().1.right() <= wide, "{wide}: {there:?}");
    }
}

#[test]
fn things_get_their_place_on_a_drawing() {
    let (mut t, kept) = drawn(main_floor(json!({ "Entry/Keypad": [0.4, 0.7] })));
    t.wait_for("The drawing");
    assert!(t.sees("Not on a blueprint yet") && t.sees("Pendants") && t.sees("Entry Keypad"), "{:?}", t.names());
    // Dragged from the list: it lies where it was let go. The house fills what is free above the shelf.
    let middle = (0.4152, 0.6057);
    t.drag("Pendants", "The drawing", 0.5);
    let k = kept.lock().unwrap().clone();
    assert!(near(&k["blueprints"][0]["places"]["Kitchen/Pendants"], middle.0, middle.1), "{k}");
    assert!(k["blueprints"][0]["guessed"].is_null() && t.sees("Kitchen Pendants"));
    // A click on the device and one on the drawing do the same.
    t.click_nth("Cans", 0);
    assert!(t.names().iter().any(|n| n == "Its buttons") || t.sees("Kitchen Pendants"));
    t.click("The drawing");
    let k = kept.lock().unwrap().clone();
    // The pane of the picked device is open now, so the view is narrower.
    assert!(near(&k["blueprints"][0]["places"]["Kitchen/Cans"], middle.0, 0.6573), "{k}");
    // A mark that is moved.
    t.drag("Entry Keypad", "The drawing", 0.9);
    let k = kept.lock().unwrap().clone();
    assert!(k["blueprints"][0]["places"]["Entry/Keypad"][1].as_f64().unwrap() > 0.75 && k["blueprints"][0]["places"].as_object().unwrap().len() == 3, "{k}");
    // Each of them can be taken back.
    let w = t.world();
    assert_eq!(w.undo.next_undo(), Some("place of Entry Keypad"));
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    assert_eq!(kept.lock().unwrap()["blueprints"][0]["places"]["Entry/Keypad"], json!([0.4, 0.7]));
}

#[test]
fn a_keypad_shows_what_it_reaches() {
    let (mut t, kept) = drawn(main_floor(json!({ "Entry/Keypad": [0.4, 0.7], "Kitchen/Cans": [[0.35, 0.3], [0.45, 0.3]] })));
    t.wait_for("Entry Keypad");
    t.click("Entry Keypad");
    assert!(t.sees("Its buttons") && t.sees("Welcome: Kitchen Cans to 60%"));
    // One lamp of the group goes, the other one stays.
    t.right_click("Kitchen Cans");
    t.click("Take this mark away");
    assert_eq!(kept.lock().unwrap()["blueprints"][0]["places"]["Kitchen/Cans"], json!([0.45, 0.3]));
    // Hidden things are gone from the drawing, not from the plan.
    t.click("Lights");
    assert!(!t.sees("Kitchen Cans") && t.sees("Entry Keypad"));
}

#[test]
fn a_light_gets_its_button_on_the_drawing() {
    let (mut t, kept) = drawn(main_floor(json!({ "Entry/Keypad": [0.4, 0.7], "Kitchen/Cans": [0.35, 0.3], "Kitchen/Pendants": [0.45, 0.3] })));
    kept.lock().unwrap()["keypads"] = json!({ "Entry/Keypad": [{ "name": "Dinner", "scene": "Dinner" }] });
    t.world().ops.refresh("plan");
    t.wait_for("Entry Keypad");
    t.click("Entry Keypad");
    let keys = || kept.lock().unwrap()["keypads"]["Entry/Keypad"].clone();
    // One click for each button, one after the other.
    t.click("Add a button");
    t.click("Kitchen Cans");
    t.click("Kitchen Pendants");
    assert_eq!(keys(), json!([{ "name": "Dinner", "scene": "Dinner" }, { "name": "Kitchen Cans", "toggle": "Kitchen/Cans" }, { "name": "Kitchen Pendants", "toggle": "Kitchen/Pendants" }]));
    assert!(t.sees("Kitchen Cans: Kitchen/Cans on and off") && t.sees("Its buttons"), "the keypad stays the picked one: {:?}", t.names());
    t.click("Done");
    // One of them is meant for the other light, and has another name.
    t.click("Kitchen Cans: Kitchen/Cans on and off");
    t.click("Click the light on the drawing");
    t.click("Kitchen Pendants");
    assert_eq!(keys()[1], json!({ "name": "Kitchen Cans", "toggle": "Kitchen/Pendants" }));
    t.fill("Name of the button", "Island");
    assert_eq!(keys()[1]["name"], "Island");
    t.click("One place up");
    assert_eq!(keys()[0]["name"], "Island");
    t.click("Take this button away");
    assert_eq!(keys().as_array().unwrap().len(), 2);
    // From the light: the keypad is what is clicked.
    t.click("Kitchen Cans");
    assert!(t.sees("On these buttons") && t.sees("None. Not every light needs one."));
    t.click("Put it on a keypad...");
    t.click_nth("Entry Keypad", 0);
    assert_eq!(keys()[2], json!({ "name": "Kitchen Cans", "toggle": "Kitchen/Cans" }));
    assert_eq!(t.world().undo.next_undo(), Some("button Kitchen Cans of Entry Keypad"));
}

#[test]
fn the_buttons_on_their_own_tab() {
    let (mut t, kept) = drawn(json!([]));
    kept.lock().unwrap()["keypads"] = json!({ "Entry/Keypad": [{ "name": "Dinner", "scene": "Dinner" }] });
    t.world().ops.refresh("plan");
    t.click_nth("Keypads", 0);
    t.click("Dinner: Dinner");
    assert!(t.sees("Name of the button") && !t.sees("Click the light on the drawing"));
    t.click("Add a button");
    assert!(!t.sees("Scene Dinner"), "that one is on it already");
    t.click("One without a light");
    assert_eq!(kept.lock().unwrap()["keypads"]["Entry/Keypad"][1], json!({ "name": "Button 2" }));
}

/// What is engraved is not always the name: two lines, and one of them where the button has room for one.
#[test]
fn a_button_has_an_upper_and_a_lower_engraving() {
    let (mut t, kept) = drawn(json!([]));
    kept.lock().unwrap()["keypads"] = json!({ "Entry/Keypad": [{ "name": "Dinner", "scene": "Dinner", "size": 2 }] });
    t.world().ops.refresh("plan");
    t.click_nth("Keypads", 0);
    t.click("Dinner: Dinner");
    for (field, words) in [("Engraving, upper line", "Family"), ("Engraving, lower line", "Dinner")] { t.fill(field, words); t.key(egui::Key::Enter); t.settle(); }
    assert_eq!(kept.lock().unwrap()["keypads"]["Entry/Keypad"][0], json!({ "name": "Dinner", "scene": "Dinner", "size": 2, "engraving": "Family | Dinner" }));
}

/// A proposal goes to the AI as the file it is, whichever AI that is.
#[test]
fn a_file_goes_to_the_ai_that_was_chosen() {
    let mut p = Page::new(Some("Gemini CLI"));
    p.t.h.input_mut().dropped_files.push(Arc::new(Dropped("/nowhere/Offer.docx".into())));
    p.t.settle();
    assert!(p.t.sees("Offer.docx"), "{:?}", p.t.names());
    p.t.click("Write the plan with Gemini CLI");
    assert_eq!(p.asked("ai_start"), [json!({ "text": "", "files": ["/nowhere/Offer.docx"] })]);
}

#[test]
fn a_whole_room_is_a_guess() {
    let (mut t, kept) = drawn(main_floor(json!({})));
    t.wait_for("The drawing");
    t.click("Put them all into their rooms, as a guess");
    let b = kept.lock().unwrap()["blueprints"][0].clone();
    // The hall is on no drawing, so what is in it stays in the list.
    assert_eq!((b["places"].as_object().unwrap().len(), &b["guessed"]), (3, &json!(["Entry/Keypad", "Kitchen/Cans", "Kitchen/Pendants"])));
    let y = b["places"]["Kitchen/Cans"][1].as_f64().unwrap();
    assert!(y > 0.2323 && y < 0.471 && t.sees("Hall"));
    // Somebody looks at one of them, and then at the rest.
    t.click("Entry Keypad");
    t.click("It is right here");
    assert_eq!(kept.lock().unwrap()["blueprints"][0]["guessed"], json!(["Kitchen/Cans", "Kitchen/Pendants"]));
    assert!(t.sees("2 places are guesses. Move what is wrong"));
    t.click("Confirm All");
    assert!(kept.lock().unwrap()["blueprints"][0]["guessed"].is_null() && !t.sees("Confirm All"));
}

/// A light that is in no plan yet: two lamps, a name, and it is there, with its driver, its cable and its place.
#[test]
fn new_things_come_from_the_shelf() {
    let (mut t, kept) = drawn(main_floor(json!({ "Entry/Keypad": [0.4, 0.7] })));
    t.wait_for("The drawing");
    t.click("New light");
    assert!(t.sees("Click where the light goes. Esc stops"), "{:?}", t.names());
    // Both of them in the kitchen, so nobody has to say so.
    t.click_into("The drawing", 0.5, 0.22);
    t.click_into("The drawing", 0.55, 0.22);
    assert!(t.sees("2 lamps") && t.sees("Kitchen"), "{:?}", t.names());
    // The kitchen has its cans and pendants already.
    assert!(t.sees("Chandelier") && t.names().iter().filter(|n| *n == "Pendants").count() == 1);
    t.click("Sconces");
    t.click("Add");
    let k = kept.lock().unwrap().clone();
    let new = k["devices"].as_array().unwrap().last().unwrap().clone();
    assert_eq!((&new["name"], &new["room"]), (&json!("Sconces"), &json!("Kitchen")), "{k}");
    assert!(new["driver"].as_str().is_some_and(|d| !d.is_empty()) && new["kind"].is_null(), "{new}");
    let at = &k["blueprints"][0]["places"]["Kitchen/Sconces"];
    assert!(at.as_array().is_some_and(|a| a.len() == 2) && at[0][1] == at[1][1] && k["blueprints"][0]["guessed"].is_null(), "{at}");
    // It stands on the drawing at once, and the next one can follow.
    assert!(t.sees("Kitchen Sconces") && t.sees("Click where the light goes. Esc stops"), "{:?}", t.names());
    // A keypad where no room is marked asks for its room. The next click puts it somewhere else as long as that is open.
    t.click("New keypad");
    t.click_into("The drawing", 0.04, 0.3);
    assert!(t.sees("Which room is it in?"), "{:?}", t.names());
    t.click_into("The drawing", 0.5, 0.22);
    assert!(!t.sees("Which room is it in?"));
    // A click on the next place is enough: this one is done.
    t.click_into("The drawing", 0.5, 0.6);
    let k = kept.lock().unwrap().clone();
    assert_eq!(k["devices"].as_array().unwrap().last().unwrap()["room"], json!("Kitchen"), "{k}");
    // Esc: first the card goes, then the keypad in the hand.
    t.key(egui::Key::Escape);
    assert!(t.sees("Click where the keypad goes. Esc stops") && !t.sees("Name of the new device"));
    t.key(egui::Key::Escape);
    assert!(!t.sees("Click where the keypad goes. Esc stops"));
    assert_eq!(kept.lock().unwrap()["devices"].as_array().unwrap().len(), 6);
    // Speakers need no driver, and one that is dragged from the shelf stays the only one.
    t.drag("New speaker", "The drawing", 0.5);
    t.click("Add");
    let new = kept.lock().unwrap()["devices"].as_array().unwrap().last().unwrap().clone();
    assert_eq!((&new["driver"], &new["kind"], &new["name"]), (&json!("none"), &json!("speaker"), &json!("Speakers")));
    assert!(!t.sees("Click where the speaker goes. Esc stops"));
    let w = t.world();
    assert!(w.undo.next_undo().is_some_and(|u| u.starts_with("new device")), "{:?}", w.undo.next_undo());
}

/// Rooms can be made on the drawing as well, and a light on a module takes its next output.
#[test]
fn a_plan_can_begin_on_the_drawing() {
    use ui_plan::blueprint::{Put, change};
    use ui_plan::shelf::Added;
    let mut p = json!({ "blueprints": [{ "name": "Upstairs", "file": "a.pdf", "page": 1 }], "floors": [{ "name": "Main Floor", "rooms": ["Rack"] }] });
    assert!(change(&mut p, &[Put::NewRoom(0, "Office".into(), [0.1, 0.1, 0.4, 0.4])]));
    assert_eq!((&p["floors"][1], &p["blueprints"][0]["rooms"]["Office"]), (&json!({ "name": "Upstairs", "rooms": ["Office"] }), &json!([0.1, 0.1, 0.4, 0.4])));
    let light = Added { name: "Cans".into(), room: "Office".into(), is: "light".into(), driver: "panel_dimmable_light.c4i".into(), on: Some(("Rack/Module".into(), 3)), at: vec![[0.2, 0.2], [0.3, 0.2]] };
    // The closet is new too, and stands on the floor that this drawing shows.
    let tv = Added { name: "TV".into(), room: "Closet".into(), is: "tv".into(), at: vec![[0.5, 0.5]], ..Default::default() };
    assert!(change(&mut p, &[Put::Device(0, light), Put::Device(0, tv)]));
    assert_eq!(p["cables"], json!([{ "from": "Rack/Module:3", "to": "Office/Cans" }]));
    assert_eq!(p["devices"], json!([{ "name": "Cans", "room": "Office", "driver": "panel_dimmable_light.c4i" }, { "name": "TV", "room": "Closet", "kind": "tv" }]));
    assert_eq!((&p["floors"][1]["rooms"], &p["blueprints"][0]["places"]), (&json!(["Office", "Closet"]), &json!({ "Office/Cans": [[0.2, 0.2], [0.3, 0.2]], "Closet/TV": [0.5, 0.5] })));
}

/// A file let go over the window.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);
impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path { &self.0 }
    fn bytes(&self) -> Result<Vec<u8>, String> { Ok(vec![]) }
}

#[test]
fn pages_become_the_floors() {
    let (mut t, kept) = drawn(json!([]));
    assert!(t.sees("No blueprint yet") && t.sees("Add a blueprint..."));
    t.h.input_mut().dropped_files.push(Arc::new(Dropped("/nowhere/House plans.pdf".into())));
    t.settle();
    t.wait_for("Page 2");
    t.click("Page 1");
    t.click("Page 2");
    t.fill("Name of page 2", "Up");
    t.click("Add them");
    assert_eq!(kept.lock().unwrap()["blueprints"], json!([{ "name": "Main Floor", "file": "example-house-plans.pdf", "page": 1 }, { "name": "Up", "file": "example-house-plans.pdf", "page": 2 }]));
    t.wait_for("The drawing");
    assert!(t.sees("Up") && t.sees("Not on a blueprint yet"));
}

#[test]
fn the_papers_show_what_comes_out_of_the_printer() {
    let look = json!({ "house": "Lake House", "floors": [{ "name": "Main", "rooms": [{ "name": "Kitchen", "devices": [{ "name": "Cans", "full": "Kitchen/Cans", "icon": "light" }, { "name": "Keypad", "full": "Kitchen/Keypad", "icon": "keypad" }] }] }],
        "keypads": [{ "full": "Kitchen/Keypad", "places": 1, "keys": [{ "name": "Cans", "size": 1, "does": "Cans", "lights": ["Kitchen/Cans"] }] }] });
    let (pdf, pages) = c4_area_plan::papers::draw(&look, "US", "today", &c4_area_plan::papers::Numbers::of(&look));
    let file = std::env::temp_dir().join(format!("papers-{}.pdf", std::process::id()));
    std::fs::write(&file, pdf).unwrap();
    let (made, path) = (Arc::new(Mutex::new(0)), file.clone());
    let n = made.clone();
    let rec = Recording::default()
        .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 2, "rooms": 1 }], "example": "Example House", "folder": "" })))
        .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
        .on("plan", "open", |v| Ok(json!({ "name": v["name"], "plan": {}, "text": "{}" })))
        .on("plan", "papers", move |_| { *n.lock().unwrap() += 1; Ok(json!({ "file": path, "pages": pages.iter().map(|(t, n)| json!({ "title": t, "page": n })).collect::<Vec<_>>() })) })
        .on("plan", "look", move |_| Ok(look.clone()));
    let mut t = Bench::new(ui_plan::module(), rec);
    t.settle();
    t.click("Lake House");
    // Nobody makes papers before somebody wants to see them.
    assert_eq!(*made.lock().unwrap(), 0);
    t.click("Save or print");
    t.click("Installer printouts (PDF)");
    t.wait_for("Save as a PDF...");
    assert!(["Overview", "Lights", "Devices by room"].iter().all(|c| t.sees(c)), "{:?}", t.names());
    t.click("Devices by room");
    // Something in the plan changes: they are made again.
    t.world().ops.refresh("plan");
    t.settle();
    assert_eq!(*made.lock().unwrap(), 2);
    let _ = std::fs::remove_file(file);
}

#[test]
fn the_guide_for_the_client_has_what_one_ticks() {
    use c4_area_plan::{guide, papers::Numbers};
    let look = json!({ "house": "Lake House", "floors": [{ "name": "Main", "rooms": [{ "name": "Kitchen", "devices": [{ "name": "Cans", "full": "Kitchen/Cans", "icon": "light", "driver": "dimmer.c4z" }, { "name": "Keypad", "full": "Kitchen/Keypad", "icon": "keypad" }] }] }],
        "keypads": [{ "full": "Kitchen/Keypad", "room": "Kitchen", "places": 1, "keys": [{ "name": "Cans", "size": 1, "how": "toggle", "what": "Kitchen/Cans", "lights": ["Kitchen/Cans"], "lines": [], "says": [{ "is": "", "text": "Turns the Cans on and off. Hold to dim." }] }] }],
        "alone": [{ "when": "At sunset, every day", "text": "Turns the Cans on." }] });
    let numbers = Numbers::of(&look);
    let (files, asked) = (std::env::temp_dir().join(format!("guides-{}", std::process::id())), Arc::new(Mutex::new(vec![])));
    std::fs::create_dir_all(&files).unwrap();
    let (dir, all, shown) = (files.clone(), asked.clone(), look.clone());
    let rec = Recording::default()
        .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 2, "rooms": 1 }], "example": "Example House", "folder": "" })))
        .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
        .on("plan", "open", |v| Ok(json!({ "name": v["name"], "plan": {}, "text": "{}" })))
        .on("plan", "papers", move |v| {
            let parts: Vec<String> = v["parts"].as_array().into_iter().flatten().map(|p| p.as_str().unwrap().to_string()).collect();
            let there = guide::parts(&look);
            let m = guide::draw(&look, "US", "today", &numbers, &guide::Wish { parts, from: v["from"].as_str().unwrap_or("").into() });
            let n = { let mut a = all.lock().unwrap(); a.push(v.clone()); a.len() };
            let file = dir.join(format!("{n}.pdf"));
            std::fs::write(&file, m.pdf).unwrap();
            Ok(json!({ "file": file, "notes": m.notes, "pages": m.pages.iter().map(|(t, n)| json!({ "title": t, "page": n })).collect::<Vec<_>>(),
                "parts": guide::PARTS.iter().map(|p| json!({ "part": p.0, "title": p.1, "about": p.2, "there": there.contains(&p.0) })).collect::<Vec<_>>() }))
        })
        .on("plan", "look", move |_| Ok(shown.clone()));
    let mut t = Bench::new(ui_plan::module(), rec);
    t.settle();
    t.click("Lake House");
    t.click("Save or print");
    t.click("Customer home guide (PDF)");
    t.wait_for("What goes in it");
    let last = |k: &str| asked.lock().unwrap().last().unwrap()[k].clone();
    assert_eq!(last("parts"), json!(["plans", "keypads", "lights", "scenes", "rooms"]), "what happens by itself has to be asked for");
    // There is no drawing and no scene in this house, and it says so instead of showing an empty page.
    assert_eq!(t.names().iter().filter(|n| n.contains("This house has nothing for it yet")).count(), 2, "{:?}", t.names());
    t.click("By itself");
    t.settle();
    // What this house has nothing for yet stays wanted: a drawing may come tomorrow.
    assert_eq!(last("parts"), json!(["plans", "keypads", "lights", "scenes", "rooms", "alone"]));
    // The first one is the way to that page of the guide.
    t.click_nth("Rooms", 1);
    t.settle();
    assert_eq!(last("parts"), json!(["plans", "keypads", "lights", "scenes", "alone"]));
    t.fill("Your name and phone", "Ana, 555-0100");
    t.settle();
    assert_eq!(last("from"), "Ana, 555-0100");
    t.wait_for("Save as a PDF...");
    let _ = std::fs::remove_dir_all(files);
}
