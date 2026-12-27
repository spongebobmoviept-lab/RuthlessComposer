//! The tab Rack: what a person does there with the mouse and the keys, and what the plan says afterwards.
use area::record::Recording;
use area::testing::Bench;
use area::{Value, json};
use c4_area_plan::racks::{self, Fit, Gear};
use std::sync::{Arc, Mutex};

const ALL: [(&str, &str, &str, &str); 7] = [("Equipment", "Controller", "controller", "CORE 5"), ("Equipment", "Switch", "network", ""), ("Equipment", "Amplifier", "amplifier", "EA-RSP-12D-100"), ("Equipment", "Player", "media-player", ""), ("Equipment", "Cable Box", "satellite", ""), ("Den", "Receiver", "receiver", ""), ("Den", "TV", "tv", "")];
fn device((room, name, icon, model): (&str, &str, &str, &str)) -> Value {
    let mut d = json!({ "name": name, "room": room, "full": format!("{room}/{name}"), "driver": "x.c4i", "what": name, "icon": icon, "model": model });
    if let Some(f) = racks::fit(&d) { d["rack"] = json!(f) }
    d
}
/// The page with a house that has gear in two rooms. What is kept is read back.
fn page(more: Value) -> (Bench, Arc<Mutex<Value>>) {
    let mut plan = json!({ "floors": [{ "name": "Main Floor", "rooms": ["Equipment", "Den"] }], "devices": ALL.map(|(r, n, ..)| json!({ "name": n, "room": r })) });
    if !more.is_null() { plan["racks"] = more }
    let kept = Arc::new(Mutex::new(plan));
    let (a, b, c) = (kept.clone(), kept.clone(), kept.clone());
    let rec = Recording::default()
        .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 7, "rooms": 2 }], "example": "Example House", "folder": "" })))
        .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
        .on("plan", "open", move |v| Ok(json!({ "name": v["name"], "plan": *a.lock().unwrap(), "text": "{}" })))
        .on("plan", "keep", move |v| { *b.lock().unwrap() = v["plan"].clone(); Ok(json!({ "name": v["name"] })) })
        .on("plan", "look", move |_| {
            let all: Vec<Value> = ALL.map(device).into();
            let gear: Vec<Gear> = all.iter().filter_map(|d| Some(Gear { full: d["full"].as_str()?.into(), room: d["room"].as_str()?.into(), fit: serde_json::from_value::<Fit>(d["rack"].clone()).ok()? })).collect();
            let room = |r: &str| json!({ "name": r, "devices": all.iter().filter(|d| d["full"].as_str().unwrap().starts_with(r)).collect::<Vec<_>>() });
            Ok(json!({ "house": "Lake House", "ok": true, "counts": { "devices": 7 }, "floors": [{ "name": "Main Floor", "rooms": [room("Equipment"), room("Den")] }], "racks": racks::of(&c.lock().unwrap(), &gear) }))
        });
    let mut t = Bench::new(ui_plan::module(), rec);
    // A step of a test is longer than the two clicks of a person are apart.
    t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 2.0);
    t.settle();
    t.click("Lake House");
    t.click("Blueprints");
    t.click("Rack");
    (t, kept)
}
/// What stands in the first rack from the top down: "14 Controller", "5b Receiver x4" with its own height and at the back.
fn gear(kept: &Mutex<Value>) -> Vec<String> {
    kept.lock().unwrap()["racks"][0]["gear"].as_array().into_iter().flatten().map(|g| {
        let what = if let Some(h) = g["holds"].as_array() { h.iter().map(|h| h.as_str().unwrap().rsplit('/').next().unwrap()).collect::<Vec<_>>().join("+") } else { g["device"].as_str().or(g["is"].as_str()).unwrap().rsplit('/').next().unwrap().to_string() };
        format!("{}{} {what}{}", g["at"], if g["back"] == true { "b" } else { "" }, g["size"].as_i64().map_or(String::new(), |s| format!(" x{s}")))
    }).collect()
}

#[test]
fn a_rack_fills_itself_and_the_rest_is_dragged_in() {
    let (mut t, kept) = page(Value::Null);
    // Nobody has to have one.
    assert!(t.sees("No rack yet") && t.sees("Start with an empty one"), "{:?}", t.names());
    t.click("Fill one for me");
    assert_eq!(gear(&kept), ["16 Switch", "14 Controller", "11 Player+Cable Box", "1 Amplifier"]);
    let now = kept.lock().unwrap().clone();
    assert_eq!((&now["racks"][0]["name"], &now["racks"][0]["spaces"]), (&json!("Main Rack"), &json!(16)));
    // The receiver has its room elsewhere, and the TV hangs on a wall.
    assert!(t.sees("In other rooms") && t.sees("Den Receiver") && !t.sees("Den TV"), "{:?}", t.names());
    t.drag("Den Receiver", "Space 6", 0.5);
    assert_eq!(gear(&kept)[3], "5 Receiver");
    assert!(t.sees("Spaces 5 to 8 of Main Rack") && t.sees("A guess"), "{:?}", t.names());
    t.click("It is right");
    assert_eq!(gear(&kept)[3], "5 Receiver x4");
    assert!(!t.sees("A guess"));
    // One place up with the key, and around to the back.
    t.key(egui::Key::ArrowUp);
    assert_eq!(gear(&kept)[3], "6 Receiver x4");
    t.click("At the back");
    assert_eq!(gear(&kept)[3], "6b Receiver x4");
    assert!(t.sees("Back (1)") && !t.sees("Amplifier"), "{:?}", t.names());
    t.key(egui::Key::Delete);
    assert_eq!(gear(&kept).len(), 4);
    assert!(t.sees("Den Receiver") && t.sees("Nothing at the back"));
    assert!(t.world().undo.next_undo().is_some_and(|u| u.contains("Receiver out of Main Rack")), "{:?}", t.world().undo.next_undo());
}

#[test]
fn parts_by_clicking() {
    let (mut t, kept) = page(json!([{ "name": "Main Rack", "room": "Equipment", "spaces": 12, "gear": [{ "at": 12, "device": "Equipment/Switch" }, { "at": 5, "is": "shelf", "holds": ["Equipment/Player", "Modem"] }] }]));
    t.click("Vent plate");
    assert!(t.sees("Vent plate") && gear(&kept).len() == 2);
    t.click("Space 9");
    assert_eq!(gear(&kept), ["12 Switch", "9 vent", "5 Player+Modem"]);
    // A double click finds a place by itself: a plate on top, what is heavy at the bottom.
    t.double_click("Blank plate");
    t.double_click("Battery backup");
    assert_eq!(gear(&kept), ["12 Switch", "11 blank", "9 vent", "5 Player+Modem", "1 battery"]);
    // What is on the shelf can be taken from it. In the rack it brings a shelf of its own, for it has no ears.
    t.drag("Player", "Space 7", 0.5);
    assert_eq!(gear(&kept), ["12 Switch", "11 blank", "9 vent", "7 Player", "5 Modem", "1 battery"]);
    // And back onto the first one.
    t.drag("Player", "Modem", 0.5);
    assert_eq!(gear(&kept)[4], "5 Modem+Player");
    // Out of the rack: back into the list.
    t.drag("Player", "Fans", 0.5);
    assert_eq!(gear(&kept)[4], "5 Modem");
    assert!(t.sees("Player") && !gear(&kept).iter().any(|g| g.contains("Player")));
    // Those who would rather not drag take the menu of a free space.
    t.right_click("Space 3");
    t.click_nth("Power strip", 1);
    assert_eq!(gear(&kept)[5], "3 power", "{:?}", t.names());
    // Esc lets go of what waits for a click.
    t.key(egui::Key::Escape);
    t.click("Drawer");
    t.key(egui::Key::Escape);
    t.click("Space 10");
    assert!(!gear(&kept).iter().any(|g| g.contains("drawer")));
}

#[test]
fn the_rack_itself() {
    let (mut t, kept) = page(json!([{ "name": "Main Rack", "room": "Equipment", "spaces": 16, "gear": [{ "at": 16, "device": "Equipment/Switch" }, { "at": 9, "device": "Equipment/Amplifier" }, { "at": 10, "device": "Equipment/Controller" }, { "at": 3, "device": "Equipment/Old Thing" }] }]));
    // What stands in the way of something else, and what the plan does not have any more, is said.
    assert!(t.sees("Controller: Amplifier is there too") && t.sees("Old Thing: no such device in the plan"), "{:?}", t.names());
    t.click("Old Thing: no such device in the plan");
    t.click("Take it out of the rack");
    assert_eq!(gear(&kept), ["16 Switch", "10 Controller", "9 Amplifier"]);
    // A lower rack: what stood above its top comes down to the next free place.
    t.click("12");
    let spaces = kept.lock().unwrap()["racks"][0]["spaces"].clone();
    assert_eq!((spaces, gear(&kept)), (json!(12), vec!["12 Switch".to_string(), "10 Controller".into(), "9 Amplifier".into()]));
    // The switch is a guess, the others are known models.
    assert!(t.sees("Switch: 1 space") && !t.sees("Amplifier: 2 spaces"), "{:?}", t.names());
    t.click("Confirm All");
    assert_eq!(gear(&kept)[0], "12 Switch x1");
    t.click("One more rack");
    let count = kept.lock().unwrap()["racks"].as_array().unwrap().len();
    assert_eq!(count, 2);
    assert!(t.sees("Still empty") && t.sees("Rack 2"), "{:?}", t.names());
    // What stands in one of them is offered for no other.
    assert!(t.sees("Player") && !t.sees("Amplifier"));
}

#[test]
fn a_plan_that_never_had_one() {
    let mut plan = json!({ "devices": [] });
    use ui_plan::rack::{At, Put, change};
    assert!(!change(&mut plan, &[Put::Fill(0)], &[]) && !change(&mut plan, &[Put::Gone(0, At::default())], &[]) && !change(&mut plan, &[Put::Remove(3)], &[]));
    assert!(change(&mut plan, &[Put::New(true)], &[]) && plan["racks"][0]["name"] == "Main Rack");
    assert!(change(&mut plan, &[Put::Part(0, "vent", 3, false), Put::Copy(0, At { at: 3, back: false, what: "vent".into() }, 5, false)], &[]));
    assert_eq!(plan["racks"][0]["gear"], json!([{ "is": "vent", "at": 5 }, { "is": "vent", "at": 3 }]));
    // The last one takes the whole part with it.
    assert!(change(&mut plan, &[Put::Remove(0)], &[]));
    assert_eq!(plan, json!({ "devices": [] }));
}

/// #139: in the smallest window the part at the right was so narrow that its words stood one letter under the other.
#[test]
fn everything_has_room_in_the_smallest_window() {
    let (mut t, kept) = page(Value::Null);
    t.click("Fill one for me");
    for wide in [800.0, 900.0, 960.0, 1000.0, 1100.0, 1440.0] {
        t.h.set_size(egui::vec2(wide, 600.0));
        t.settle();
        for n in ["Add Blank Plates", "Height of the rack", "Den Receiver"] { let r = t.rect(n, 0); assert!(r.right() <= wide && r.width() >= 40.0 && r.height() < 60.0, "{wide}: {n} at {r:?}") }
    }
    t.h.set_size(egui::vec2(800.0, 600.0));
    t.settle();
    t.drag("Den Receiver", "Space 6", 0.5);
    assert_eq!(gear(&kept)[3], "5 Receiver", "what is in the list can still be dragged in");
}
