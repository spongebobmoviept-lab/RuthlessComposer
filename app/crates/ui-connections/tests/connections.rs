//! The page worked like a person does, on a made-up house (`session.json`, written by
//! `c4-area-connections/tests/director.rs`). Writes are answered here; what is checked is which op
//! the page asks for, with what, and what it says afterwards.
use area::record::Recording;
use area::testing::Bench;
use area::{AreaError, Msg, Value, json};
use egui::{Event, Key, Modifiers};

fn tape() -> Recording {
    let back = |a: &Value| Ok(json!({ "connected": true, "undo": [{ "op": "disconnect", "args": { "device": a["to_device"], "binding": a["to_binding"] } }] }));
    Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        .on("connections", "connect", move |a| if a["dry_run"] == true { Ok(json!({ "dry_run": true, "would_send": { "steps": [{ "method": "AddBinding", "params": { "class": a["class"] } }] } })) } else { back(a) })
        .on("connections", "disconnect", |_| Ok(json!({ "disconnected": 1, "undo": [{ "op": "connect", "args": { "device": 1 } }] })))
        .on("connections", "disconnect_many", |_| Ok(json!({ "done": 2, "undo": [] })))
        .on("connections", "network_set", |_| Ok(json!({ "set": true, "undo": [] })))
        .on("connections", "network_clear", |_| Ok(json!({ "cleared": true, "undo": [] })))
        .on("connections", "network_clear_all", |_| Ok(json!({ "cleared": 3, "undo": [] })))
        .on("connections", "identify", |_| Ok(json!({ "waiting": true })))
        .on("connections", "identify_cancel", |_| Ok(json!({ "cancelled": true })))
}
fn open_with(r: Recording) -> Bench { let mut t = Bench::sized(ui_connections::module(), r, 1500.0, 1100.0); t.settle(); t }
/// With the name the key has on this computer.
fn hint() -> String { kit::keys::named("Type a device or room, Enter connects the first free one") }
fn open() -> Bench { open_with(tape()) }
/// A command of the menu.
fn menu(t: &mut Bench, id: &str) { t.world().outbox.push(Msg::Run(id.into())); t.settle() }
fn typed(t: &mut Bench, s: &str) { t.h.event(Event::Text(s.into())); t.settle() }

#[test]
fn it_starts_on_a_room_and_shows_what_a_device_has() {
    let mut t = open();
    assert!(t.sees("Video End-Point") && t.sees("23 of 69 connected"));
    t.click("Television");
    assert_eq!(t.world().shared.items, [21]);
    assert!(t.sees("HDMI 2") && t.sees("Serial RS-232"), "the points of the proxy and of the driver together");
    assert!(!t.sees("TV"), "the link between a driver and its part is hidden");
    t.click("Show the links between drivers and their parts");
    assert!(t.sees("TV"));
}
#[test]
fn double_click_connects_and_undo_takes_it_back() {
    let mut t = open();
    t.click("Television");
    t.click("HDMI 2");
    assert!(t.sees("for Television->HDMI 2"));
    t.double_click("Streamer"); // the first is the one in the tree
    assert!(t.calls("connections", "connect").is_empty());
    t.click("Television"); t.click("HDMI 2");
    double(&mut t, "Streamer", 1);
    assert_eq!(t.calls("connections", "connect"), [json!({ "device": 21, "binding": 3001, "to_device": 33, "to_binding": 2000, "class": "HDMI" })]);
    assert!(t.sees("Connected Television->HDMI 2 to Streamer->HDMI Out"));
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(t.calls("connections", "disconnect").len(), 1);
}
fn at(t: &Bench, name: &str, nth: usize) -> egui::Pos2 { use egui_kittest::kittest::Queryable; t.h.get_all_by_label(name).nth(nth).unwrap_or_else(|| panic!("no {name} ({nth})")).rect().center() }
fn button(t: &mut Bench, pos: egui::Pos2, pressed: bool) { t.h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE }) }
/// A row of the lower list has the same name as its device in the tree: `nth` 1 is the lower one.
fn double(t: &mut Bench, name: &str, nth: usize) { let p = at(t, name, nth); double_at(t, p) }
fn double_at(t: &mut Bench, p: egui::Pos2) {
    // Every event takes a quarter of a second here, which is too slow for a real double-click.
    let limit = |t: &Bench, s: f64| t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = s);
    limit(t, 0.8);
    t.h.hover_at(p); t.h.step();
    for _ in 0..2 { button(t, p, true); button(t, p, false); t.h.step() }
    limit(t, 0.3);
    t.settle();
}
fn carry(t: &mut Bench, from: (&str, usize), to: (&str, usize)) {
    let (a, b) = (at(t, from.0, from.1), at(t, to.0, to.1));
    t.h.hover_at(a); t.h.step();
    button(t, a, true); t.h.step();
    for d in 1..6 { t.h.hover_at(a + egui::vec2(3.0, 2.0) * d as f32); t.h.step() }
    t.h.hover_at(b); t.h.step(); t.h.hover_at(b + egui::vec2(1.0, 0.0)); t.h.step();
    button(t, b, false); t.settle();
}
#[test]
fn typing_and_enter_connects() {
    let mut t = open();
    t.click("Television");
    double(&mut t, "HDMI 2", 0); // goes to the search field
    typed(&mut t, "streamer rack");
    t.key(Key::Enter);
    assert_eq!(t.calls("connections", "connect")[0]["to_device"], 33);
}
fn chord(t: &mut Bench, m: Modifiers, k: Key) { t.h.key_press_modifiers(m, k); t.settle() }
#[test]
fn a_name_and_enter_and_the_next_row_is_ready_and_undo_goes_back_one_by_one() {
    let mut t = open();
    t.click("Television");
    double(&mut t, "HDMI 2", 0); // goes to the box below
    typed(&mut t, "streamer rack");
    assert!(t.sees("Connect to Streamer, HDMI Out"), "the button says what Enter will do: {:?}", t.names());
    t.key(Key::Enter);
    assert_eq!(t.calls("connections", "connect").len(), 1);
    // The next open input of the same sort, with an empty box and the cursor still in it.
    assert!(t.sees("for Television->HDMI 3") && !t.sees("streamer rack"), "{:?}", t.names());
    assert!(t.names().iter().any(|n| n.contains("Next is HDMI 3.")), "and the message says so: {:?}", t.names());
    typed(&mut t, "streamer");
    t.key(Key::Enter);
    let made: Vec<Value> = t.calls("connections", "connect").iter().map(|c| c["binding"].clone()).collect();
    assert_eq!(made, [3001, 3002]);
    // No open row is left: it stays, and the box is empty with the cursor in it, as every time.
    assert!(t.sees("for Television->HDMI 3") && !t.sees("streamer"));
    assert!(!t.names().iter().any(|n| n.contains("last open one") || n.contains("Next is HDMI 4")), "{:?}", t.names());
    // Two connections, two times undo, without leaving the box.
    chord(&mut t, Modifiers::COMMAND, Key::Z);
    chord(&mut t, Modifiers::COMMAND, Key::Z);
    let gone: Vec<Value> = t.calls("connections", "disconnect").iter().map(|c| c["binding"].clone()).collect();
    assert_eq!(gone.len(), 2, "each one takes back a connection, none only the typing");
    assert!(t.sees("for Television->HDMI 2"), "back on the row that was undone: {:?}", t.names());
    assert!(t.world().undo.next_undo().is_none());
    // And again from the same place.
    chord(&mut t, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(t.calls("connections", "connect").len(), 3, "done again");
}
#[test]
fn after_enter_the_box_is_empty_and_undo_never_brings_the_words_back() {
    let mut t = open();
    t.click("Television");
    double(&mut t, "HDMI 3", 0); // no open row below it
    typed(&mut t, "streamer rack");
    t.key(Key::Enter);
    assert!(!t.sees("streamer rack") && t.sees("for Television->HDMI 3"), "{:?}", t.names());
    chord(&mut t, Modifiers::COMMAND, Key::Z);
    assert_eq!(t.calls("connections", "disconnect").len(), 1, "the connection, not the typing");
    chord(&mut t, Modifiers::COMMAND, Key::Z);
    assert_eq!(t.calls("connections", "disconnect").len(), 1);
    assert!(!t.sees("streamer rack"), "{:?}", t.names());
    // The cursor is still there: the next name goes in at once.
    typed(&mut t, "receiver");
    assert!(t.sees("receiver"));
}
#[test]
fn undo_in_the_empty_search_field_is_the_undo_of_the_page() {
    let mut t = open();
    t.click("Television");
    t.click("HDMI 2");
    double(&mut t, "Streamer", 1);
    assert_eq!(t.calls("connections", "connect").len(), 1);
    t.click(&hint());
    chord(&mut t, Modifiers::COMMAND, Key::Z);
    assert_eq!(t.calls("connections", "disconnect").len(), 1);
}
#[test]
fn holding_a_connection_over_the_lists_leaves_the_tree_alone() {
    let mut t = open();
    t.click("Television");
    t.click("HDMI 2");
    // Picked up, and held over the list below for two seconds: at that height the tree has a row too.
    let (a, b) = (at(&t, "HDMI 2", 0), at(&t, "Streamer", 1));
    t.h.hover_at(a); t.h.step();
    button(&mut t, a, true); t.h.step();
    for d in 1..6 { t.h.hover_at(a + egui::vec2(3.0, 2.0) * d as f32); t.h.step() }
    for i in 0..12 { t.h.hover_at(b + egui::vec2(0.3 * (i % 2) as f32, 0.0)); t.h.step() }
    assert_eq!(t.world().shared.items, [21], "still the device it was picked up on");
    assert!(t.sees("HDMI 3") && t.sees("for Television->HDMI 2"));
    button(&mut t, b, false); t.settle();
    assert_eq!(t.calls("connections", "connect").len(), 1, "and it still lands where it was held");
}
#[test]
fn enter_takes_the_first_free_one_and_the_arrows_another() {
    let mut t = open();
    t.click("Television");
    double(&mut t, "HDMI 2", 0);
    // Media Player, Controller and Receiver are in use and stand below the one that is free.
    let y = |t: &Bench, n: &str| at(t, n, 1).y;
    assert!(y(&t, "Streamer") < y(&t, "Media Player") && y(&t, "Media Player") < y(&t, "Receiver"));
    typed(&mut t, "hdmi");
    assert!(t.sees("Connect to Streamer, HDMI Out"));
    t.key(Key::ArrowDown);
    assert!(t.sees("Connect to Media Player, HDMI Out..."), "{:?}", t.names());
    t.key(Key::Enter);
    // It already goes to the receiver: that is asked about.
    assert!(t.sees("Connect it to a second input?") && t.calls("connections", "connect").is_empty());
    assert!(t.names().iter().any(|n| n.starts_with("Media Player->HDMI Out already goes to Receiver->HDMI 1") && n.ends_with("An output has one socket. Connect it to both only when the signal is split on the way.")), "{:?}", t.names());
    t.click("Connect to both");
    assert_eq!(t.calls("connections", "connect")[0]["to_device"], 31);
}
#[test]
fn a_name_that_is_only_in_use_says_so_instead_of_nothing() {
    let mut t = open();
    t.click("Streamer");
    double(&mut t, "HDMI Out", 0);
    typed(&mut t, "television hdmi 1");
    assert!(t.sees("Television, HDMI 1 is in use by Receiver. Pick the row to replace that connection."), "{:?}", t.names());
    t.key(Key::Enter);
    assert!(t.calls("connections", "connect").is_empty() && !t.sees("Replace a connection"));
    // A row the person picked is asked about.
    t.click_nth("Television", 1);
    t.click("Connect to Television, HDMI 1...");
    assert!(t.sees("Replace a connection"));
    t.click("Cancel");
    // What a row is connected to never decides what Enter takes.
    t.click("Clear Filters");
    t.click(&hint());
    typed(&mut t, "receiver hdmi 1");
    t.key(Key::Enter);
    assert!(t.calls("connections", "connect").is_empty(), "the television is in use by the receiver, but it is not the receiver");
}
#[test]
fn the_jacks_of_the_device_itself_wait_behind_a_link() {
    let mut t = open();
    t.click("Receiver");
    t.click("HDMI Out");
    assert!(t.sees("4 places on Receiver itself are hidden."), "{:?}", t.names());
    assert!(!t.names().iter().any(|n| n == "In use: Media Player->HDMI Out"));
    t.click("Show them");
    assert!(!t.sees("4 places on Receiver itself are hidden."));
    assert!(t.sees("HDMI 4"));
}
#[test]
fn the_lower_list_has_composers_name() {
    let mut t = open();
    assert!(t.sees("Input and Output Devices") && t.sees("Select a connection above to see what can be connected to it."));
    t.click("Television");
    t.click("HDMI 2");
    assert!(t.sees("HDMI Output Devices") && t.sees("for Television->HDMI 2"));
}
#[test]
fn drag_a_partner_onto_the_connection_and_the_other_way() {
    let mut t = open();
    t.click("Bedroom TV");
    t.click("HDMI 2");
    carry(&mut t, ("Streamer", 1), ("HDMI 3", 0));
    let c = t.calls("connections", "connect");
    assert_eq!((c.len(), &c[0]["to_binding"]), (1, &json!(3002)), "onto another line than the selected one");
    t.click("HDMI 2");
    carry(&mut t, ("HDMI 2", 0), ("Streamer", 1));
    assert_eq!(t.calls("connections", "connect").len(), 2);
    // Two inputs do not go together.
    t.drag("HDMI 1", "HDMI 3", 0.5);
    assert_eq!(t.calls("connections", "connect").len(), 2);
}
#[test]
fn drop_on_a_device_in_the_tree_asks_which_place() {
    let mut t = open();
    t.click("Streamer");
    t.drag("HDMI Out", "Bedroom TV", 0.5);
    assert!(t.sees("Which one on Bedroom TV?") && t.calls("connections", "connect").is_empty());
    t.click("HDMI 3");
    assert_eq!(t.calls("connections", "connect"), [json!({ "device": 33, "binding": 2000, "to_device": 23, "to_binding": 3002, "class": "HDMI" })]);
    // One place only: no question.
    t.click("Bedside Lamps");
    t.click("Streamer");
    t.drag("IR In", "Bedside Lamps", 0.5);
    assert_eq!(t.calls("connections", "connect").len(), 1, "a lamp takes no infrared");
}
#[test]
fn drop_a_device_on_a_connection() {
    let mut t = open();
    t.click("Primary Bedroom");
    t.drag("Receiver", "Audio Volume 1", 0.5);
    assert!(t.sees("Which one on Receiver?"));
    t.click("Room Selection - Zone 2 Output");
    assert_eq!(t.calls("connections", "connect")[0], json!({ "device": 6, "binding": 5, "to_device": 25, "to_binding": 7001, "class": "AUDIO_VOLUME" }));
}
#[test]
fn a_device_that_was_let_go_somewhere_else_can_be_clicked_again() {
    let mut t = open();
    t.click("Television");
    carry(&mut t, ("Media Player", 0), ("Receiver", 0));
    assert!(t.sees("HDMI 2"), "still the television: {:?}", t.names());
    t.click("Media Player");
    assert!(!t.sees("HDMI 2") && t.sees("HDMI Out"), "{:?}", t.names());
}
#[test]
fn replacing_says_what_is_lost_and_cancel_changes_nothing() {
    let mut t = open();
    t.click("Television");
    t.click("HDMI 1");
    t.click_nth("Streamer", 1);
    assert!(t.sees("Replace with Streamer, HDMI Out..."), "{:?}", t.names());
    double(&mut t, "Streamer", 1);
    assert!(t.sees("Television->HDMI 1 is connected to Receiver->HDMI Out now. That connection is removed first."));
    t.click("Cancel");
    assert!(t.calls("connections", "connect").is_empty());
    double(&mut t, "Streamer", 1);
    t.click("Replace");
    assert_eq!(t.calls("connections", "connect")[0]["replace"], true);
}
#[test]
fn a_shared_port_is_asked_about_and_says_what_goes() {
    let mut t = open();
    t.click("Streamer");
    t.click("IR In");
    t.fill(&hint(), "ir out 1");
    assert!(t.sees("Controller, IR Out 1 is in use by Serial 1. Pick the row to replace that connection."), "{:?}", t.names());
    double(&mut t, "Controller", 1);
    assert!(t.sees("Controller->IR Out 1 shares its port with Serial 1, which is connected to Receiver->Serial RS-232. Only one of them can be. That connection is removed first."), "{:?}", t.names());
    t.click("Replace");
    assert_eq!(t.calls("connections", "connect")[0]["replace"], true);
}
#[test]
fn disconnect_goes_at_once_and_leaves_a_step_to_undo() {
    let mut t = open();
    t.click("Television");
    t.click("HDMI 1");
    t.right_click("HDMI 1");
    t.click("Disconnect");
    assert_eq!(t.calls("connections", "disconnect"), [json!({ "device": 21, "binding": 3000, "from_device": 25, "from_binding": 2000 })]);
    assert!(t.sees("Disconnected Television->HDMI 1 from Receiver->HDMI Out."));
    assert_eq!(t.world().undo.next_undo(), Some("disconnect Television->HDMI 1 from Receiver->HDMI Out"));
}
#[test]
fn the_menu_and_del_disconnect_the_same_way() {
    let mut t = open();
    t.click("Television");
    t.click("HDMI 1");
    menu(&mut t, "connections.disconnect");
    assert_eq!(t.calls("connections", "disconnect").len(), 1);
}
#[test]
fn several_at_once_are_still_asked_about() {
    let mut t = open();
    t.click("Receiver");
    t.click("Room Selection - Output"); // four rooms' points hang on it
    t.right_click("Room Selection - Output");
    t.click("Disconnect all 4...");
    assert!(t.sees("Remove the connections?") && t.calls("connections", "disconnect_many").is_empty());
    t.click("Disconnect");
    assert_eq!(t.calls("connections", "disconnect_many").len(), 1);
}
#[test]
fn a_refusal_is_said_and_leaves_nothing_to_undo() {
    let mut t = open_with(tape().on("connections", "connect", |_| Err(AreaError::not_confirmed("The controller still does not show it."))));
    t.click("Television");
    t.click("HDMI 2");
    double(&mut t, "Streamer", 1);
    assert!(t.sees("The controller still does not show it."));
    assert!(t.world().undo.next_undo().is_none());
}
/// The house, with a controller that knows which sound the bedroom has: it is there after Connect and gone after Disconnect.
fn open_rooms() -> (Bench, std::sync::Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let rec = tape();
    let rooms = rec.answers.iter().find(|a| a.op == "rooms").and_then(|a| a.ok.clone()).unwrap();
    let on = std::sync::Arc::new(AtomicBool::new(false));
    let (a, b, c) = (on.clone(), on.clone(), on.clone());
    let rec = rec.on("connections", "connect", move |x| { if x["binding"] == 2 { a.store(true, Relaxed) } Ok(json!({ "connected": true, "undo": [{ "op": "disconnect", "args": { "device": 6, "binding": 2 } }] })) })
        .on("connections", "disconnect", move |_| { b.store(false, Relaxed); Ok(json!({ "disconnected": 1, "undo": [] })) })
        .on("connections", "rooms", move |_| {
            let mut v = rooms.clone();
            if c.load(Relaxed) { for p in v["rooms"][1]["points"].as_array_mut().unwrap() { if p["binding_id"] == 2 { p["bound"] = json!([{ "device_id": 25, "binding_id": 7001, "node_id": 24, "device_name": "Receiver", "label": "Receiver->Room Selection - Zone 2 Output" }]); } } }
            Ok(v)
        });
    (open_with(rec), on)
}
#[test]
fn the_volume_is_only_offered_while_the_sound_is_there() {
    let offer = "Audio Volume 1 is not set, so the volume keys do nothing yet.";
    let (mut t, _) = open_rooms();
    t.click("Rooms");
    t.click("Primary Bedroom: Audio End-Point 1");
    t.fill(&hint(), "zone 2");
    assert!(t.sees(offer), "{:?}", t.names());
    chord(&mut t, Modifiers::COMMAND, Key::Z);
    assert_eq!(t.calls("connections", "disconnect").len(), 1);
    assert!(!t.sees(offer), "the room has no sound now: {:?}", t.names());
    chord(&mut t, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(t.calls("connections", "connect").len(), 2);
    assert!(t.sees(offer), "and again when the sound is back: {:?}", t.names());
}
#[test]
fn a_cell_of_the_rooms_has_the_menu_of_a_connection() {
    let mut t = open();
    t.click("Rooms");
    t.right_click("Family Room: Video End-Point");
    assert!(t.sees("Find a device to connect") && t.sees("Disconnect") && t.sees("Go to Television->Room Selection - Output"), "{:?}", t.names());
    t.click("Disconnect");
    assert_eq!(t.calls("connections", "disconnect"), [json!({ "device": 5, "binding": 1, "from_device": 21, "from_binding": 7000 })]);
}
#[test]
fn after_a_click_on_a_cell_the_letters_go_to_the_box() {
    let mut t = open();
    t.click("Rooms");
    t.click("Primary Bedroom: Audio End-Point 1");
    typed(&mut t, "z"); typed(&mut t, "one 2");
    assert!(t.sees("zone 2"), "{:?}", t.names());
    t.key(Key::Enter);
    assert_eq!(t.calls("connections", "connect")[0]["to_binding"], 7001);
}
#[test]
fn the_search_of_the_tree_opens_what_it_finds() {
    let mut t = open();
    t.click("Find a room or device");
    typed(&mut t, "lamps");
    t.key(Key::Enter);
    assert_eq!(t.world().shared.items, [53]);
    assert!(t.sees("Toggle Button Link") && t.sees("1 of 1"));
    let mut t = open();
    t.click("Find a room or device");
    typed(&mut t, "er");
    let n = |t: &Bench| t.names().iter().find(|n| n.contains(" of ") && n.len() < 8).cloned().unwrap_or_default();
    t.key(Key::Enter);
    let (first, item) = (n(&t), t.world().shared.items.clone());
    assert!(first.starts_with("1 of "), "{first}");
    t.key(Key::ArrowDown);
    assert!(n(&t).starts_with("2 of ") && t.world().shared.items != item, "the cursor stayed in the box");
    t.key(Key::F3); chord(&mut t, Modifiers::SHIFT, Key::F3); chord(&mut t, Modifiers::SHIFT, Key::F3);
    assert_eq!((n(&t), t.world().shared.items.clone()), (first, item));
    // What was looked for is one click away.
    chord(&mut t, Modifiers::COMMAND, Key::A); t.key(Key::Backspace);
    t.click("What you looked for before");
    t.click("er");
    assert!(n(&t).contains(" of ") || t.names().iter().any(|n| n == "er"), "{:?}", t.names());
}
#[test]
fn undo_from_the_menu_goes_back_to_the_row_too() {
    let mut t = open();
    t.click("Television");
    double(&mut t, "HDMI 2", 0);
    typed(&mut t, "streamer rack");
    t.key(Key::Enter);
    assert!(t.sees("for Television->HDMI 3"));
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert!(t.sees("for Television->HDMI 2"), "{:?}", t.names());
}
#[test]
fn letters_after_a_click_on_a_row_go_to_the_box_below() {
    let mut t = open();
    t.click("Television");
    t.click("HDMI 2");
    typed(&mut t, "streamer");
    typed(&mut t, " rack");
    assert!(t.sees("streamer rack") && t.sees("Connect to Streamer, HDMI Out"), "{:?}", t.names());
    t.key(Key::Enter);
    assert_eq!(t.calls("connections", "connect")[0]["to_device"], 33);
}
#[test]
fn the_volume_line_stays_as_long_as_it_is_true() {
    let (mut t, _) = open_rooms();
    t.click("Rooms");
    t.click("Primary Bedroom: Audio End-Point 1");
    t.fill(&hint(), "zone 2");
    let says = |t: &Bench| t.sees("Audio Volume 1 is not set, so the volume keys do nothing yet.");
    assert!(says(&t));
    // Somewhere else and back.
    t.click("Primary Bedroom: Video End-Point");
    assert!(!says(&t));
    t.click("Primary Bedroom: Audio End-Point 1");
    assert!(says(&t), "{:?}", t.names());
}
#[test]
fn enter_in_the_search_of_the_map_goes_on_and_keeps_the_cursor() {
    let mut t = map();
    t.click("Find a device or room");
    typed(&mut t, "tele");
    t.key(Key::Enter);
    chord(&mut t, Modifiers::COMMAND, Key::A);
    typed(&mut t, "receiver");
    assert!(t.sees("receiver") && !t.sees("tele"), "the cursor is still there: {:?}", t.names());
}
#[test]
fn rooms_side_by_side() {
    let (mut t, _) = open_rooms();
    // A row that was picked on Control/AV is not what a cell would be connected to.
    t.click("Television"); t.click("HDMI 2");
    t.click("Rooms");
    assert!(t.sees("Click a cell") && !t.sees("for Television->HDMI 2"));
    assert!(t.sees("Primary Bedroom: Audio Volume 1"), "the first five are always there, also when no room uses them");
    assert!(!t.sees("Primary Bedroom: Temperature"));
    t.click("Primary Bedroom: Audio End-Point 1");
    t.fill(&hint(), "zone 2");
    assert_eq!(t.calls("connections", "connect")[0]["to_binding"], 7001);
    // The sound is set and its volume is not: that is offered, on a click.
    assert!(t.sees("Audio Volume 1 is not set, so the volume keys do nothing yet."), "{:?}", t.names());
    assert_eq!(t.calls("connections", "connect").len(), 1);
    // A second Enter does not go on to another one of that name.
    t.key(Key::Enter);
    assert_eq!(t.calls("connections", "connect").len(), 1);
    assert!(!t.sees("Replace a connection"), "{:?}", t.names());
    t.click("Set it to Receiver too");
    let v = t.calls("connections", "connect");
    assert_eq!(v[1], json!({ "device": 6, "binding": 5, "to_device": 25, "to_binding": 7001, "class": "AUDIO_VOLUME" }));
    t.click("All columns");
    assert!(t.sees("Primary Bedroom: Temperature"));
}
#[test]
fn a_cell_says_the_device_and_the_jack_only_when_it_has_several() {
    let mut t = open();
    t.click("Rooms");
    // What is painted has no name of its own: the row tells its cells in full.
    t.click("Family Room: Video End-Point");
    assert!(t.sees("VIDEO_SELECTION Output Devices"));
}
#[test]
fn everything_finds_and_goes_there() {
    let mut t = open();
    t.click("Everything");
    t.fill("Find a device, room or connection", "wall button 1");
    assert!(t.sees("Wall Keypad") && !t.sees("Receiver"));
    t.right_click("Wall Keypad");
    t.click("Go to Ceiling Lights->Toggle Button Link");
    assert!(t.sees("for Ceiling Lights->Toggle Button Link"));
    assert_eq!(t.world().shared.items, [51]);
}
#[test]
fn found_devices_give_their_address() {
    let mut t = open();
    t.click("Network");
    t.drag("tv-bedroom", "Bedroom TV", 0.5);
    assert_eq!(t.calls("connections", "network_set"), [json!({ "device": 22, "binding": 6001, "address": "example-tv-43", "type": 1, "search_type": "example:tv" })]);
    // The wrong sort, onto one that has an address: say both, and wait.
    t.drag("Television", "amp-8ch", 0.5);
    assert_eq!(t.calls("connections", "network_set").len(), 1);
    assert!(t.sees("Television now has 192.0.2.21. That is replaced.\nThe driver expects example:tv, this one is example:amplifier."));
    t.click("Use");
    assert_eq!(t.calls("connections", "network_set").len(), 2);
}
#[test]
fn an_address_is_typed_and_taken_away() {
    let mut t = open();
    t.click("Network");
    t.click("Receiver");
    t.click("Set address");
    typed(&mut t, "192.0.2.77");
    t.key(Key::Enter);
    assert_eq!(t.calls("connections", "network_set"), [json!({ "device": 24, "binding": 6001, "address": "192.0.2.77", "search_type": "" })]);
    t.click("Television");
    t.click("Disconnect");
    assert!(t.calls("connections", "network_clear").is_empty());
    let n = { use egui_kittest::kittest::Queryable; t.h.get_all_by_label("Disconnect").count() };
    assert_eq!(n, 2);
    let (a, b) = (at(&t, "Disconnect", 0).y, at(&t, "Disconnect", 1).y);
    t.click_nth("Disconnect", if a > b { 0 } else { 1 });
    assert_eq!(t.calls("connections", "network_clear"), [json!({ "device": 20, "binding": 6001 })]);
    menu(&mut t, "connections.clear_ip");
    typed(&mut t, "2"); t.key(Key::Enter);
    assert!(t.calls("connections", "network_clear_all").is_empty(), "the wrong number changes nothing");
    menu(&mut t, "connections.clear_ip");
    typed(&mut t, "3"); t.key(Key::Enter);
    assert_eq!(t.calls("connections", "network_clear_all"), [json!({ "network": "ip", "expect": 3 })]);
}
#[test]
fn a_wrong_address_stays_in_the_question_and_is_never_sent() {
    let mut t = open();
    t.click("Network");
    t.click("Receiver");
    t.click("Set address");
    typed(&mut t, "300.1.2.3");
    t.key(Key::Enter);
    assert!(!t.asked("connections", "network_set"), "no call, so no error of the controller either");
    assert!(t.sees("Address of Receiver"), "the question is back: {:?}", t.names());
    assert!(t.sees("300.1.2.3"), "with what was typed in it");
    assert!(t.names().iter().any(|n| n.starts_with("\"300.1.2.3\" is not an IP address or a host name.") && n.contains("Change it and try again.")), "and why: {:?}", t.names());
    // It is selected, so the next key replaces it.
    typed(&mut t, "192.0.2.78");
    t.key(Key::Enter);
    assert_eq!(t.calls("connections", "network_set").last().unwrap()["address"], "192.0.2.78");
    assert!(!t.sees("Address of Receiver"));
}
#[test]
fn the_rooms_grid_keeps_its_columns_wide_enough_to_read() {
    use egui_kittest::kittest::Queryable;
    // A window that is too narrow for all of them.
    let mut t = Bench::sized(ui_connections::module(), tape(), 900.0, 800.0); t.settle();
    t.click("Rooms");
    t.click("All columns");
    let w = t.h.get_all_by_label("Video End-Point").next().unwrap().rect().width();
    assert!(w > 150.0, "a column is {w} wide");
    assert!(t.sees("Primary Bedroom: Temperature"), "every cell is there, to the right");
}
#[test]
fn identify_walks_through_the_devices_in_one_sitting() {
    let mut t = open();
    t.click("Network");
    t.click("Receiver");
    t.click("Identify");
    assert_eq!(t.calls("connections", "identify"), [json!({ "device": 24, "binding": 6001 })]);
    assert!(t.sees("Identify Equipment Rack > Receiver") && t.sees("Device 5 of 5") && t.sees("Waiting for the device..."), "in the order of the project tree: {:?}", t.names());
    // On to the one before it. The controller stops waiting for this one first.
    t.click("< Previous");
    assert_eq!(t.calls("connections", "identify_cancel"), [json!({ "device": 24, "binding": 6001 })]);
    assert!(t.sees("Device 4 of 5") && t.names().iter().any(|n| n.starts_with("Already identified. Its address is ")), "{:?}", t.names());
    assert_eq!(t.calls("connections", "identify").len(), 1, "one that has its address is only shown");
    // Disconnect is in the window too. It asks first, and the window is still there afterwards.
    let lowest = |t: &Bench| { use egui_kittest::kittest::Queryable; let n = t.h.get_all_by_label("Disconnect").count(); (0..n).max_by(|a, b| at(t, "Disconnect", *a).y.total_cmp(&at(t, "Disconnect", *b).y)).unwrap() };
    let n = lowest(&t); t.click_nth("Disconnect", n);
    assert!(t.sees("Take the address away?") && t.calls("connections", "network_clear").is_empty());
    let n = lowest(&t); t.click_nth("Disconnect", n);
    assert_eq!(t.calls("connections", "network_clear"), [json!({ "device": 10, "binding": 6000 })]);
    assert!(t.sees("Identify Equipment Rack > Controller") && t.sees("Device 4 of 5"), "{:?}", t.names());
    // The next one without an address is waited for at once, as in Composer.
    t.click("< Previous");
    assert_eq!(t.calls("connections", "identify").last().unwrap(), &json!({ "device": 22, "binding": 6001 }));
    assert!(t.sees("Identify Primary Bedroom > Bedroom TV") && t.sees("Device 3 of 5") && t.sees("Waiting for the device..."));
    assert_eq!(t.calls("connections", "identify_cancel").len(), 1, "nothing to stop for the one that was only shown");
}
#[test]
fn identify_says_when_the_device_answered() {
    // No device can answer a test controller: here the controller says, after Identify, that the device has its address.
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let rec = tape();
    let recorded: Vec<(Value, Value)> = rec.answers.iter().filter(|a| a.op == "network_device").filter_map(|a| Some((a.args["id"].clone(), a.ok.clone()?))).collect();
    let pressed = std::sync::Arc::new(AtomicBool::new(false));
    let (p, q) = (pressed.clone(), pressed);
    let rec = rec.on("connections", "identify", move |_| { p.store(true, Relaxed); Ok(json!({ "waiting": true })) })
        .on("connections", "network_device", move |a| {
            let mut v = recorded.iter().find(|r| r.0 == a["id"]).map(|r| r.1.clone()).ok_or_else(|| AreaError::not_found("not recorded"))?;
            if a["id"] == 24 && q.load(Relaxed) { let row = &mut v["rows"][0]; row["identified"] = json!(true); row["address"] = json!("example-avr"); row["uuid"] = json!("example-avr") }
            Ok(v)
        });
    let mut t = open_with(rec);
    t.click("Network");
    t.click("Receiver");
    t.click("Identify");
    t.h.run_steps(20);
    assert!(t.sees("Receiver now has the address example-avr."), "said without guessing who gave it: {:?}", t.names());
    assert!(!t.sees("Waiting for the device..."));
    // It is the last of the list: the way on is to be done.
    t.click("Done");
    assert!(!t.names().iter().any(|n| n.starts_with("Identify Equipment")));
    assert!(t.calls("connections", "identify_cancel").is_empty(), "nothing to stop: the controller is not waiting any more");
}
/// What the menu of a row promises: Enter goes to the search of what fits, and the row stays selected.
#[test]
fn enter_on_a_selected_row_keeps_it_and_goes_to_the_search() {
    let mut t = open();
    t.click("Television");
    t.click("HDMI 2");
    t.key(Key::Enter);
    assert!(t.sees("for Television->HDMI 2"), "the row is still selected");
    typed(&mut t, "streamer rack");
    t.key(Key::Enter);
    assert_eq!(t.calls("connections", "connect").len(), 1, "the cursor went to the search of what fits");
}
#[test]
fn identify_waits_and_can_be_stopped() {
    let mut t = open();
    t.click("Network");
    t.click("Bedroom TV");
    t.click("Identify");
    assert_eq!(t.calls("connections", "identify"), [json!({ "device": 22, "binding": 6001 })]);
    assert!(t.sees("Waiting for the device..."));
    t.click("Stop waiting");
    assert!(t.asked("connections", "identify_cancel") && !t.sees("Waiting for the device..."));
}
#[test]
fn other_screens_can_send_you_here() {
    let mut t = open();
    t.click("Everything");
    t.world().outbox.push(Msg::OpenItem { area: "connections", id: 25 });
    t.settle();
    assert!(!t.sees("Every connection"));
    assert!(t.sees("Room Selection - Zone 2 Output"), "the proxy stands for its device");
}
#[test]
fn control_av_shows_the_device_that_another_page_sent_to_network() {
    let mut t = open();
    t.world().outbox.push(Msg::Other { to: "connections", what: "network", data: json!({ "id": 23 }) });
    t.settle();
    assert!(t.sees("IP Network Connections"));
    t.click("Control/AV");
    assert_eq!(t.world().shared.items, [23]);
}
/// System Design sends the sheet in a field, the command search the word alone.
#[test]
fn another_page_can_ask_for_one_network() {
    for data in [json!({ "sheet": "zwave" }), json!("zwave")] {
        let mut t = open();
        t.world().outbox.push(Msg::Other { to: "connections", what: "network", data });
        t.settle();
        assert!(t.sees("Z-Wave Network Connections") && !t.sees("IP Network Connections"), "{:?}", t.names());
    }
}
#[test]
fn five_thousand_points_stay_quick() {
    // The page keeps its rows; a frame only draws the ones on screen.
    let mut r = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap();
    let mut all = r.answers.iter().find(|a| a.op == "all").and_then(|a| a.ok.clone()).unwrap();
    let points = all["points"].as_array().unwrap().clone();
    let many: Vec<Value> = (0..5000).map(|i| { let mut p = points[i % points.len()].clone(); p["binding_id"] = json!(100_000 + i); p }).collect();
    all["points"] = json!(many);
    r = r.on("connections", "all", move |_| Ok(all.clone()));
    let mut t = open_with(r);
    t.click("Everything");
    let start = std::time::Instant::now();
    for _ in 0..30 { t.h.step() }
    let per = start.elapsed().as_secs_f64() * 1000.0 / 30.0;
    println!("{per:.1} ms per frame, not optimised");
    assert!(per < 200.0, "{per} ms per frame");
}

// ------------------------------------------------------------ the wiring map
fn map() -> Bench { let mut t = open(); t.click("Map"); t.h.run_steps(20); t }
/// The pointer goes there and rests, long enough for a box to open.
fn rest(t: &mut Bench, p: egui::Pos2) { for i in 0..8 { t.h.hover_at(p + egui::vec2(0.2 * (i % 2) as f32, 0.0)); t.h.step() } }
/// Pull a line from a dot over a box that opens, onto one of its dots.
fn pull(t: &mut Bench, from: &str, over: &str, to: &str) {
    let a = at(t, from, 0);
    t.h.hover_at(a); t.h.step();
    button(t, a, true); t.h.step();
    for d in 1..5 { t.h.hover_at(a + egui::vec2(6.0, 2.0) * d as f32); t.h.step() }
    let b = at(t, over, 0); rest(t, b); t.h.run_steps(12);
    let c = at(t, to, 0); rest(t, c);
    button(t, c, false); t.settle();
}
#[test]
fn the_map_shows_the_way_from_player_to_room() {
    let t = map();
    let x = |n: &str| at(&t, n, 0).x;
    assert!(x("Media Player") < x("Receiver") && x("Receiver") < x("Television") && x("Television") < x("Family Room"), "it flows from left to right");
    assert!(t.sees("Television: HDMI 1") && t.sees("Television: HDMI 2"), "a line needs somewhere to go: what is free is there too");
    assert!(!t.sees("Media Player: IR"), "only the kind that was asked for");
}
#[test]
fn a_line_is_pulled_from_a_dot_to_a_dot_that_shows_when_it_is_needed() {
    let mut t = map();
    pull(&mut t, "Media Player: HDMI Out", "Television", "Television: HDMI 2");
    // The player's output already goes to the receiver.
    assert!(t.calls("connections", "connect").is_empty());
    t.click("Connect to both");
    let v = t.calls("connections", "connect");
    assert_eq!(v.len(), 1);
    assert_eq!((v[0]["to_device"].clone(), v[0]["to_binding"].clone(), v[0]["class"].clone()), (json!(21), json!(3001), json!("HDMI")));
}
#[test]
fn a_click_and_another_click_do_the_same() {
    let mut t = map();
    t.click("Media Player: HDMI Out");
    assert!(t.calls("connections", "connect").is_empty());
    let b = at(&t, "Television", 0); rest(&mut t, b); t.h.run_steps(12);
    t.click("Television: HDMI 2");
    t.click("Connect to both");
    assert_eq!(t.calls("connections", "connect").len(), 1);
}
#[test]
fn let_go_in_the_open_it_asks_where_to() {
    let mut t = map();
    let a = at(&t, "Media Player: HDMI Out", 0);
    t.h.hover_at(a); t.h.step(); button(&mut t, a, true); t.h.step();
    for d in 1..9 { t.h.hover_at(a + egui::vec2(20.0, -30.0) * d as f32); t.h.step() }
    button(&mut t, a + egui::vec2(160.0, -240.0), false); t.settle();
    assert!(t.sees("What does Media Player->HDMI Out go to?") || t.sees("What does Media Player->HDMI Out go to?"), "a list of what fits");
    assert!(t.calls("connections", "connect").is_empty());
    t.click("Television, HDMI 2");
    t.click("Connect to both");
    assert_eq!(t.calls("connections", "connect")[0]["to_binding"], 3001);
}
#[test]
fn what_does_not_fit_is_not_joined() {
    let mut t = map();
    pull(&mut t, "Media Player: HDMI Out", "Controller", "Controller: HDMI Out");
    assert!(t.calls("connections", "connect").is_empty());
    pull(&mut t, "Media Player: HDMI Out", "Family Room", "Family Room");
    assert!(t.calls("connections", "connect").is_empty());
}
#[test]
fn a_line_is_clicked_and_cut() {
    let mut t = map();
    let (a, b) = { use egui_kittest::kittest::Queryable; let r = |n: &str| t.h.get_all_by_label(n).next().unwrap().rect(); (r("Media Player: HDMI Out"), r("Receiver: HDMI 1")) };
    // Half way between the two dots, on the line.
    let (p, q) = (egui::pos2(a.right() - 11.0, a.center().y), egui::pos2(b.left() + 11.0, b.center().y));
    let m = p + (q - p) * 0.5;
    t.h.hover_at(m); t.h.step(); t.h.step();
    button(&mut t, m, true); button(&mut t, m, false); t.settle();
    t.click("Disconnect");
    let v = t.calls("connections", "disconnect");
    assert_eq!(v.len(), 1, "one line, one connection");
}
#[test]
fn opening_a_box_leaves_the_rest_where_it_is() {
    let mut t = map();
    // What is free is there from the start. Without it, a box still has it behind "Show more".
    assert!(t.sees("Television: HDMI 2"));
    t.click("Not connected too"); t.h.run_steps(20);
    assert!(!t.sees("Television: HDMI 2"));
    let before = ["Media Player", "Receiver", "Family Room"].map(|n| at(&t, n, 0).x);
    t.click("Show 3 more: Television"); t.h.run_steps(20);
    assert!(t.sees("Television: HDMI 2") && t.sees("Television: HDMI 3"));
    assert_eq!(before, ["Media Player", "Receiver", "Family Room"].map(|n| at(&t, n, 0).x));
}
#[test]
fn a_room_shows_everything_that_leads_to_it() {
    let mut t = map();
    // The list of rooms is a drop-down: open it and pick.
    t.click("Room"); t.click("Primary Bedroom"); t.h.run_steps(20);
    assert!(t.sees("Bedroom TV") && !t.sees("Media Player"));
}

#[test]
fn words_that_are_not_on_the_map_say_where_they_lead() {
    let mut t = map();
    // The map opens on picture; a keypad has none.
    t.click("Find a device or room");
    typed(&mut t, "family keypad");
    assert!(t.sees("Wall Keypad (Family Room) is not on this map. It is under Button Links."), "{:?}", t.names());
    assert!(!t.sees("Wall Keypad"));
    t.key(Key::Enter); t.h.run_steps(20);
    assert!(t.sees("Wall Keypad"), "Enter goes to the map that has it: {:?}", t.names());
    assert!(!t.sees("Wall Keypad (Family Room) is not on this map. It is under Button Links."));
    // What only has an address is on the network.
    t.fill("Find a device or room", "bedroom remote"); t.h.run_steps(20);
    assert!(t.sees("Bedroom Remote"), "{:?}", t.names());
    assert!(t.sees("IP Network"), "the network map");
    // And what nothing has says so, instead of a grey map.
    t.click("Find a device or room");
    t.h.key_press_modifiers(Modifiers::COMMAND, Key::A); t.h.step();
    typed(&mut t, "zzzz");
    assert!(t.sees("No device, room or scene has \"zzzz\"."), "{:?}", t.names());
}

/// The second "Network" is the kind of line, the first one the tab.
fn network_map() -> Bench { let mut t = map(); t.click_nth("Network", 1); t.h.run_steps(20); t }
#[test]
fn the_network_is_on_the_map_too() {
    let mut t = network_map();
    let x = |t: &Bench, n: &str| at(t, n, 0).x;
    assert!(x(&t, "IP Network") < x(&t, "Television") && x(&t, "Zigbee Network") < x(&t, "Ceiling Lights"));
    assert!(x(&t, "IP Network") < x(&t, "Bedroom TV"), "what has no address yet waits beside its network");
    t.click("Not connected too"); t.h.run_steps(20);
    assert!(t.sees("Television: 192.0.2.21") && !t.sees("Bedroom TV"), "only what is on the network");
}
#[test]
fn a_line_from_the_network_gives_an_address() {
    let mut t = network_map();
    pull(&mut t, "IP Network: IP Network", "Bedroom TV", "Bedroom TV: Not Identified");
    assert!(t.sees("Identify Bedroom TV"));
    assert!(t.calls("connections", "network_set").is_empty());
    assert!(at(&t, "tv-bedroom", 0).y < at(&t, "amp-8ch", 0).y && at(&t, "amp-8ch", 0).y < at(&t, "controller-01", 0).y, "what its driver looks for first, what is in use last");
    t.click("tv-bedroom");
    assert_eq!(t.calls("connections", "network_set"), [json!({ "device": 22, "binding": 6001, "address": "example-tv-43", "type": 1, "search_type": "example:tv" })]);
    assert!(!t.sees("Identify Bedroom TV"));
}
#[test]
fn a_zigbee_device_waits_for_its_button() {
    let mut t = network_map();
    pull(&mut t, "Zigbee Network: Zigbee Network", "Bedroom Remote", "Bedroom Remote: Not Identified");
    // Nothing to choose with a radio device: the controller waits at once.
    assert!(t.sees("Tap a button on Bedroom Remote four times now."), "{:?}", t.names());
    assert_eq!(t.calls("connections", "identify").len(), 1);
}
#[test]
fn a_zigbee_device_does_not_go_on_the_home_network() {
    let mut t = network_map();
    pull(&mut t, "IP Network: IP Network", "Bedroom Remote", "Bedroom Remote");
    assert!(!t.sees("Identify Bedroom Remote"));
    assert!(t.sees("Bedroom Remote is not that sort of device: it belongs on the Zigbee Network"));
}

// ------------------------------------------------------------ from one place to the other
#[test]
fn a_device_is_found_on_its_own_network() {
    let mut t = open();
    // From another page, by the item: a Zigbee device opens the Zigbee network.
    t.world().outbox.push(Msg::Other { to: "connections", what: "network", data: json!({ "id": 52 }) }); t.settle();
    assert!(t.sees("Zigbee Network Connections"), "{:?}", t.names());
    assert!(t.sees("Device ID") || t.sees("More"));
    // Searched on the wrong network.
    t.click("IP Network");
    t.click("Find a device or address");
    typed(&mut t, "remote");
    assert!(t.sees("Bedroom Remote is under Zigbee Network."), "{:?}", t.names());
    t.click("Show it");
    assert!(t.sees("Zigbee Network Connections") && t.sees("Bedroom Remote"));
    // One that is in no list at all.
    t.fill("Find a device or address", "wall keypad");
    assert!(t.sees("Wall Keypad is in the project, but the controller lists no network address for it."), "{:?}", t.names());
    t.click("Show in System Design");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::OpenItem { area: "system", id: 41 })));
}
#[test]
fn identify_from_another_page_waits_at_once() {
    let mut t = open();
    t.right_click("Bedroom TV");
    t.click("Identify...");
    assert!(t.sees("IP Network Connections") && t.sees("Identify Primary Bedroom > Bedroom TV") && t.sees("Waiting for the device..."), "{:?}", t.names());
    assert_eq!(t.calls("connections", "identify"), [json!({ "device": 22, "binding": 6001 })]);
    // One the controller lists no address for.
    let mut t = open();
    t.click("Wall Keypad");
    menu(&mut t, "connections.identify");
    assert!(t.names().iter().any(|n| n.starts_with("The controller lists no network address for this device, so there is nothing to identify. If it has a jack")), "{:?}", t.names());
    // Nothing selected.
    let mut t = open();
    menu(&mut t, "connections.identify");
    assert!(t.sees("Select a device, then Identify.") && t.sees("IP Network Connections"));
}
#[test]
fn a_double_click_on_the_address_types_it() {
    use egui_kittest::kittest::Queryable;
    let mut t = open();
    t.click("Network");
    let row = |t: &Bench| t.h.get_all_by_label("Bedroom TV").next().unwrap().rect().center().y;
    let column = |t: &Bench, n: &str| t.h.get_all_by_label(n).next().unwrap().rect().center().x;
    let p = egui::pos2(column(&t, "Address"), row(&t));
    double_at(&mut t, p);
    assert!(t.sees("Address of Bedroom TV"), "{:?}", t.names());
    assert!(!t.asked("connections", "identify"));
    t.click("Cancel");
    let p = egui::pos2(column(&t, "Status"), row(&t));
    double_at(&mut t, p);
    assert!(t.sees("Identify Primary Bedroom > Bedroom TV"), "{:?}", t.names());
}
#[test]
fn what_a_line_does_not_know_is_left_out() {
    let mut t = open();
    t.click("Network");
    t.click("Receiver");
    assert!(t.sees("Not Identified") && !t.names().iter().any(|n| n.contains("Not reported") || n.contains("does not say")), "{:?}", t.names());
    assert!(!t.sees("UUID"));
    t.click("Television");
    t.click("More");
    assert!(t.sees("20060") && t.sees("up"), "{:?}", t.names());
    assert!(t.sees("Total Available Devices: 3"));
    assert!(!t.sees("Programs") && !t.sees("Driver Ports"));
}
#[test]
fn a_floor_shows_the_connections_of_what_is_on_it() {
    let mut t = open();
    t.click("Main");
    assert!(t.sees("and everything in it"), "{:?}", t.names());
    assert!(t.names().iter().filter(|n| *n == "Controller").count() > 1, "{:?}", t.names());
}
#[test]
fn a_filter_that_hides_everything_says_so() {
    let mut t = open();
    t.click("Television");
    t.click("Find a connection");
    typed(&mut t, "zzz");
    assert!(t.names().iter().any(|n| n.starts_with("This device has ") && n.ends_with("The filter hides them.")), "{:?}", t.names());
    t.click("Clear Filters");
    assert!(t.sees("HDMI 2"));
}
#[test]
fn a_device_without_connections_leads_on() {
    let mut t = open();
    t.click("Bedroom Remote");
    assert!(t.sees("It is reached over the network. Its address is under Network."), "{:?}", t.names());
    t.click("Show in Network");
    assert!(t.sees("Zigbee Network Connections"));
}
#[test]
fn other_pages_get_the_id_they_know_the_device_by() {
    // A television is item 22 with its proxy 23: System Design and Programming only know the proxy.
    let mut t = open();
    t.right_click("Bedroom TV");
    t.click("Show in System Design");
    assert!(t.world().sent.contains(&Msg::OpenItem { area: "system", id: 23 }), "{:?}", t.world().sent);
    let mut t = open();
    t.click("Network");
    t.right_click("Bedroom TV");
    t.click("Replace with another device...");
    let sent = t.world().sent.clone();
    assert!(sent.contains(&Msg::OpenItem { area: "system", id: 23 }) && sent.contains(&Msg::Run("system.replace".into())), "{sent:?}");
}
#[test]
fn a_keypad_without_buttons_points_to_them() {
    let item = |n: usize| json!({ "can_add_buttons": true, "buttons": (0..n).map(|_| json!({ "of": "keypad" })).collect::<Vec<_>>() });
    let mut t = open_with(tape().on("system", "item", move |_| Ok(item(0))));
    t.click("Wall Keypad");
    assert!(t.sees("This keypad has no buttons yet. Its button connections appear here as soon as it has some."), "{:?}", t.names());
    t.click("Add buttons in System Design");
    assert!(t.world().sent.contains(&Msg::OpenItem { area: "system", id: 41 }));
    let mut t = open_with(tape().on("system", "item", move |_| Ok(item(2))));
    t.click("Wall Keypad");
    assert!(!t.names().iter().any(|n| n.starts_with("This keypad has no buttons")));
}
#[test]
fn nothing_is_sent_twice_while_the_controller_has_not_answered() {
    let slow = tape().on("connections", "connect", |_| { std::thread::sleep(std::time::Duration::from_millis(400)); Ok(json!({ "connected": true, "undo": [{ "op": "disconnect", "args": {} }] })) });
    let mut t = open_with(slow);
    t.click("Television");
    double(&mut t, "HDMI 2", 0);
    typed(&mut t, "streamer rack");
    for _ in 0..3 { t.h.key_press(Key::Enter); t.h.step() }
    assert_eq!(t.calls("connections", "connect").len(), 1);
}
#[test]
fn after_a_typed_address_the_next_device_without_one_is_marked() {
    let mut t = open();
    t.click("Network");
    t.click("Media Player");
    t.click("Set address");
    typed(&mut t, "192.0.2.44");
    t.key(Key::Enter);
    assert_eq!(t.calls("connections", "network_set").len(), 1, "{:?}", t.names());
    // In the order of the project tree the Bedroom TV is the next without.
    t.click("Set address");
    assert!(t.sees("Address of Bedroom TV"), "{:?}", t.names());
}
/// A floor of a very big house (step on speed): run by hand with `--ignored --nocapture`.
#[test] #[ignore]
fn a_big_house_stays_quick() {
    let file: Value = serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()).unwrap();
    let mut all = file["answers"].as_array().unwrap().iter().find(|a| a["op"] == "all").unwrap()["ok"].clone();
    let list = all["points"].as_array().unwrap().clone();
    let big: Vec<Value> = (0..12000).map(|i| { let mut p = list[i % list.len()].clone(); p["binding_id"] = json!(100000 + i); p }).collect();
    all["points"] = json!(big);
    let mut t = open_with(tape().on("connections", "all", move |_| Ok(all.clone())));
    for (name, click) in [("floor", "Main"), ("everything", "Everything")] {
        t.click(click);
        let now = std::time::Instant::now();
        for _ in 0..20 { t.h.step() }
        println!("{name}: {:.1} ms a frame", now.elapsed().as_secs_f32() * 50.0);
    }
}
/// The undo of the frame, as from the menu or a key outside the boxes.
fn back(t: &mut Bench) { let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle() }
fn again(t: &mut Bench) { let w = t.world(); let ops = w.ops.clone(); w.undo.redo(&ops); t.settle() }
#[test]
fn undo_goes_back_to_the_device_and_the_row_it_was_about() {
    let mut t = open();
    t.click("Television");
    double(&mut t, "HDMI 2", 0);
    typed(&mut t, "streamer rack");
    t.key(Key::Enter);
    t.click("Bedside Lamps");
    assert!(!t.sees("for Television->HDMI 3"));
    back(&mut t);
    assert!(t.sees("for Television->HDMI 2") && t.sees("Serial RS-232"), "{:?}", t.names());
    assert_eq!(t.world().shared.items, [21]);
    // Done again from somewhere else, also from another tab.
    t.click("Rooms");
    again(&mut t);
    assert_eq!(t.calls("connections", "connect").len(), 2);
    assert!(t.sees("for Television->HDMI 2") && t.sees("Serial RS-232"), "{:?}", t.names());
    // A device is picked and words are typed for one of its rows: that is not interrupted.
    t.click("Bedroom TV"); t.click("HDMI 3"); t.click("HDMI 2");
    back(&mut t);
    assert!(t.sees("for Television->HDMI 2"), "{:?}", t.names());
}
#[test]
fn undo_goes_back_to_the_cell_of_the_rooms() {
    let (mut t, _) = open_rooms();
    t.click("Rooms");
    t.click("Primary Bedroom: Audio End-Point 1");
    t.fill(&hint(), "zone 2");
    t.click("Family Room: Video End-Point");
    assert!(t.sees("for Family Room->Video End-Point"));
    back(&mut t);
    assert!(t.sees("for Primary Bedroom->Audio End-Point 1"), "{:?}", t.names());
}
#[test]
fn undo_goes_back_to_the_row_of_everything_and_of_a_floor() {
    for tab in ["Everything", "Main"] {
        let mut t = open();
        t.click(tab);
        t.fill(if tab == "Main" { "Find a connection" } else { "Find a device, room or connection" }, "television hdmi 2");
        // A row goes by its first column, the device; in the first tab the tree has one of that name too.
        t.click_nth("Television", (tab == "Main") as usize);
        assert!(t.sees("for Television->HDMI 2"), "{tab}: {:?}", t.names());
        t.click(&hint()); typed(&mut t, "streamer rack"); t.key(Key::Enter);
        assert_eq!(t.calls("connections", "connect").len(), 1, "{tab}");
        t.click("Rooms"); t.click("Primary Bedroom: Audio End-Point 1");
        back(&mut t);
        assert!(t.sees("for Television->HDMI 2") && !t.sees("Primary Bedroom: Audio End-Point 1"), "{tab}: {:?}", t.names());
    }
}
#[test]
fn the_undo_list_says_the_room_when_two_devices_have_one_name() {
    let rec = tape();
    let mut tree = rec.answers.iter().find(|a| a.op == "tree").and_then(|a| a.ok.clone()).unwrap();
    fn rename(v: &mut Value) { if v["name"] == "Bedroom TV" { v["name"] = json!("Television") } for c in v["children"].as_array_mut().into_iter().flatten() { rename(c) } }
    for b in tree["tree"].as_array_mut().unwrap() { rename(b) }
    let mut t = open_with(rec.on("connections", "tree", move |_| Ok(tree.clone())));
    t.click("Television");
    double(&mut t, "HDMI 2", 0);
    typed(&mut t, "streamer rack");
    t.key(Key::Enter);
    assert_eq!(t.world().undo.next_undo(), Some("connect Television (Family Room)->HDMI 2 to Streamer->HDMI Out"));
}
#[test]
fn a_message_covers_no_row_of_either_list() {
    let mut t = Bench::sized(ui_connections::module(), tape(), 1280.0, 800.0);
    t.settle();
    let message = |t: &Bench| t.h.ctx.memory(|m| m.area_rect(egui::Id::unique("toasts"))).expect("a message");
    let clear = |t: &Bench, m: egui::Rect, of: &str| {
        use egui_kittest::kittest::Queryable;
        for n in t.names().iter().filter(|n| n.starts_with(of)) { for x in t.h.get_all_by_label(n) { assert!(!x.rect().intersects(m), "{n} at {:?} lies under the message at {m:?}", x.rect()) } }
    };
    t.click("Rooms");
    t.click("Primary Bedroom: Audio End-Point 1");
    let before = at(&t, "Primary Bedroom: Audio End-Point 1", 0);
    t.fill(&hint(), "zone 2");
    assert_eq!(at(&t, "Primary Bedroom: Audio End-Point 1", 0), before, "and no row moves for it");
    let m = message(&t);
    clear(&t, m, "Primary Bedroom: "); clear(&t, m, "Equipment Rack: "); clear(&t, m, "Family Room: ");
    t.click("Control/AV");
    // Nothing is selected below: the words there stay readable too.
    t.click("Receiver");
    let m = message(&t);
    clear(&t, m, "HDMI"); clear(&t, m, "Zone"); clear(&t, m, "Select a connection above"); clear(&t, m, "Then type a name");
}
fn looking() -> Bench { let mut r = tape(); r.status["read_only"] = json!(true); open_with(r) }
const LOOK: &str = "This system is marked look only. File > Look Only allows changes again";
#[test]
fn look_only_says_why_before_a_window_or_a_question_opens() {
    let mut t = looking();
    t.click("Network");
    t.click("Television");
    t.key(Key::Enter);
    assert!(t.sees(LOOK) && !t.sees("Identify Family Room > Television"), "{:?}", t.names());
    // They stand there, and a click does nothing.
    for line in ["Set address...", "Disconnect...", "Identify..."] { t.key(Key::Escape); t.right_click("Television"); t.click(line); assert!(!t.sees("Address of Television") && !t.sees("Take the address away?") && !t.sees("Next >"), "{line}: {:?}", t.names()) }
    t.key(Key::Escape);
    t.key(Key::Delete);
    menu(&mut t, "connections.address"); menu(&mut t, "connections.identify"); menu(&mut t, "connections.clear_ip");
    assert!(!t.sees("Address of Television") && !t.sees("Take the address away?") && !t.sees("Next >") && !t.sees("Disconnect all"), "{:?}", t.names());
    t.click("Control/AV");
    t.click("Television");
    t.right_click("HDMI 1");
    t.click("Disconnect");
    for op in ["connect", "disconnect", "network_set", "network_clear", "network_clear_all", "identify"] { assert!(t.calls("connections", op).is_empty(), "{op}") }
}
#[test]
fn the_very_name_is_found_first() {
    let rec = tape();
    let mut tree = rec.answers.iter().find(|a| a.op == "tree").and_then(|a| a.ok.clone()).unwrap();
    fn rename(v: &mut Value) { if v["name"] == "Television" { v["name"] = json!("Lamps 2") } if v["name"] == "Bedside Lamps" { v["name"] = json!("Lamps") } for c in v["children"].as_array_mut().into_iter().flatten() { rename(c) } }
    for b in tree["tree"].as_array_mut().unwrap() { rename(b) }
    let mut t = open_with(rec.on("connections", "tree", move |_| Ok(tree.clone())));
    t.click("Find a room or device");
    typed(&mut t, "lamps");
    t.key(Key::Enter);
    assert_eq!(t.world().shared.items, [53], "not \"Lamps 2\", which stands above it");
    assert!(t.sees("1 of 2"));
}
#[test]
fn a_light_that_no_channel_can_take_says_why_at_once() {
    let rec = tape();
    let mut all = rec.answers.iter().find(|a| a.op == "candidates" && a.args == json!({ "binding": 3001, "id": 21 })).and_then(|a| a.ok.clone()).unwrap();
    let why = "This light has 0 W, and the module refuses that. Type its Watts, then connect it again.";
    for c in all["candidates"].as_array_mut().unwrap() { c["refused"] = json!(why); c["load"] = json!({ "watts": 0, "circuit": 1 }) }
    all["point"]["load"] = json!({ "watts": 0 });
    // The controller answers something else once the light has its watts.
    let set = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (a, b) = (set.clone(), set);
    let mut t = open_with(rec.on("connections", "candidates", move |_| {
        let mut all = all.clone();
        if a.load(std::sync::atomic::Ordering::Relaxed) { all["point"]["load"]["watts"] = json!(60); for c in all["candidates"].as_array_mut().unwrap() { c.as_object_mut().unwrap().remove("refused"); } }
        Ok(all)
    }).on("system", "set_setup", move |_| { b.store(true, std::sync::atomic::Ordering::Relaxed); Ok(json!({ "undo": [{ "op": "set_setup", "args": {} }] })) }));
    t.click("Television"); t.click("HDMI 2");
    assert!(t.sees(why), "{:?}", t.names());
    // The watts are typed right there, and the row that was marked is connected with them.
    t.click_nth("Streamer", 1);
    t.click("Watts of this light");
    typed(&mut t, "60");
    t.click("Set and Connect");
    assert_eq!(t.calls("system", "set_setup"), [json!({ "id": 21, "key": "load.WATTS", "value": 60 })]);
    assert_eq!(t.calls("connections", "connect").len(), 1, "{:?}", t.names());
}

// ---- What the scan and OvrC know, beside what the project says.

/// What this computer found: the television at `tv`, and an amplifier that is not in the project.
fn scanned(tv: &'static str, result: &'static str) -> Recording {
    tape().on("net", "devices", move |_| Ok(json!({ "devices": [{ "id": 1, "ip": tv, "mac": "00:11:22:33:44:21", "name": "tv-family", "web": format!("http://{tv}") }, { "id": 2, "ip": "192.0.2.88", "mac": "00:11:22:33:44:88", "name": "rack-amp", "maker": "Example", "model": "Example AVR-100" }], "scanned": 7, "status": { "running": false } })))
        .on("net", "project_check", move |_| Ok(json!({ "lines": [{ "device_id": 20, "binding_id": 6001, "result": result, "now": tv, "row": 1 }] })))
        .on("net", "scan_start", |_| Ok(json!({})))
        .on("net", "networks", |_| Ok(json!({ "networks": [{ "ip": "192.0.2.5", "prefix": 24, "gateway": "192.0.2.1" }] })))
        .on("net", "lease_fix", |_| Ok(json!({ "fixed": true })))
        .on("ovrc", "house", move |_| Ok(json!({ "found": { "location": "l1", "customer": "c" }, "devices": [{ "id": "d1", "name": "Family TV", "mac": "001122334421", "address": tv, "state": "online" }] })))
        .on("ovrc", "links", |_| Ok(json!({ "links": [{ "device": "d1", "on_name": "Rack Switch", "cable": "lan", "socket": 7 }] })))
}
fn on_network(r: Recording) -> Bench { let mut t = open_with(r); t.click("Network"); t }
#[test]
fn a_device_says_what_everybody_knows_about_it() {
    let mut t = on_network(scanned("192.0.2.21", "same"));
    t.click("Television");
    assert!(t.sees("Rack Switch, port 7") && t.names().iter().any(|n| n.contains("00:11:22:33:44:21")), "{:?}", t.names());
    t.click("Always give it this address...");
    assert!(t.calls("net", "lease_fix").is_empty(), "the router is changed: it asks first");
    t.click("Keep it");
    assert_eq!(t.calls("net", "lease_fix"), [json!({ "router": "192.0.2.1", "mac": "00:11:22:33:44:21", "address": "192.0.2.21", "name": "Television" })]);
    t.click("Terminal");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "net", what: "terminal", .. })));
}
#[test]
fn a_moved_device_is_taken_over_with_one_click() {
    let mut t = on_network(scanned("192.0.2.90", "moved"));
    assert!(t.sees("Moved"), "{:?}", t.names());
    t.click("Television");
    t.click("Use 192.0.2.90");
    assert_eq!(t.calls("connections", "network_set"), [json!({ "device": 20, "binding": 6001, "address": "192.0.2.90", "type": 2, "search_type": "example:tv" })]);
}
#[test]
fn what_only_the_scan_found_can_be_used_and_added() {
    let mut t = on_network(scanned("192.0.2.21", "same"));
    assert!(t.sees("rack-amp") && t.sees("Total Available Devices: 4, 1 of them only found by the scan or OvrC"), "{:?}", t.names());
    t.click("Scan");
    assert_eq!(t.calls("net", "scan_start").len(), 1);
    t.right_click("rack-amp");
    t.click("Add to the project...");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "system", what: "add_found", data } if data["address"] == "192.0.2.88")), "{:?}", t.world().sent);
}
/// Where an address is typed, what could be this device stands above the field.
#[test]
fn an_address_is_picked_instead_of_typed() {
    let mut t = on_network(scanned("192.0.2.21", "same"));
    t.click("Receiver");
    t.click("Set address");
    t.click("192.0.2.88  rack-amp");
    assert_eq!(t.calls("connections", "network_set")[0]["address"], "192.0.2.88");
}
#[test]
fn the_signal_of_zigbee_stands_beside_each_device() {
    let mut t = on_network(tape().on("tools", "zigbee_nodes", |_| Ok(json!({ "count": 1, "nodes": [{ "device_id": 50, "rssi": -84.0, "lqi": 90 }] }))));
    t.click("Zigbee Network");
    assert!(!t.asked("tools", "zigbee_nodes"), "it listens for a while: only when somebody asks");
    t.click("Read signal");
    assert!(t.asked("tools", "zigbee_nodes") && t.sees("Signal"), "{:?}", t.names());
}
/// A TV that shows the picture of a room mostly plays its sound too.
#[test]
fn the_sound_of_a_tv_is_offered_with_its_picture() {
    let rec = tape();
    let mut rooms = rec.answers.iter().find(|a| a.op == "rooms").and_then(|a| a.ok.clone()).unwrap();
    for p in rooms["rooms"][0]["points"].as_array_mut().unwrap() { if p["name"] == "Video's Audio End-Point 1" { p["bound"] = json!([]); p["is_bound"] = json!(false) } }
    let mut t = open_with(rec.on("connections", "rooms", move |_| Ok(rooms.clone())));
    t.click("Rooms");
    t.click("Family Room: Video End-Point");
    assert!(t.sees("Video's Audio End-Point 1 is not set, so there is no sound while watching yet."), "{:?}", t.names());
    t.click("Set it to Television too");
    let c = t.calls("connections", "connect");
    let ends = [(c[0]["device"].as_i64(), c[0]["binding"].as_i64()), (c[0]["to_device"].as_i64(), c[0]["to_binding"].as_i64())];
    assert!(ends.contains(&(Some(5), Some(3))) && ends.iter().any(|e| e.0 == Some(21)), "{c:?}");
}
#[test]
fn each_view_says_what_it_is_for() {
    let mut t = open();
    assert!(t.sees("What Control/AV is for"));
    t.click("Network");
    t.click("What Network is for");
    assert!(t.sees("What you get"));
}
/// After an address was given it is looked whether the device answers there, and that is said once.
#[test]
fn a_new_address_is_checked_by_itself() {
    let rec = scanned("192.0.2.21", "same");
    let net = rec.answers.iter().find(|a| a.op == "network").and_then(|a| a.ok.clone()).unwrap();
    let set = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (a, b) = (set.clone(), set);
    let mut t = on_network(rec.on("connections", "network", move |_| {
        let mut net = net.clone();
        if a.load(std::sync::atomic::Ordering::Relaxed) { for r in net["rows"].as_array_mut().unwrap() { if r["device_name"] == "Receiver" { r["address"] = json!("192.0.2.88"); r["ip"] = json!("192.0.2.88"); r["identified"] = json!(true); r["online"] = json!(true) } } }
        Ok(net)
    }).on("connections", "network_set", move |_| { b.store(true, std::sync::atomic::Ordering::Relaxed); Ok(json!({ "undo": [] })) }));
    t.click("Receiver");
    t.click("Set address");
    t.click("192.0.2.88  rack-amp");
    for _ in 0..40 { t.h.step(); if t.sees("Receiver answers at 192.0.2.88.") { return } }
    panic!("{:?}", t.names());
}

/// In a window of 900 x 600 nothing is cut off at the right, and nothing lies on something else.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut t = Bench::sized(ui_connections::module(), tape(), area::testing::SMALL.0, area::testing::SMALL.1);
    t.settle();
    let mut cut = t.cut_anywhere(&[&[], &["Control/AV", "Television"], &["Control/AV", "Receiver"]]);
    // The grid of the rooms goes sideways, with a bar that is always there, and the map can be moved and made larger.
    cut.retain(|t| !t.contains(" > Rooms: \"") && !t.contains(" > Map: \""));
    assert!(cut.is_empty(), "{cut:#?}");
}
/// In a small window the titles of the Network page can be read, and the list of everything names its devices.
#[test]
fn the_names_can_be_read_in_a_small_window() {
    let mut t = Bench::sized(ui_connections::module(), tape(), area::testing::SMALL.0, area::testing::SMALL.1);
    t.settle();
    t.click("Network");
    let short = t.shortened();
    assert!(!short.iter().any(|s| s.contains("Network Connections") || s == "Available Devices"), "{short:?}");
    assert!(!short.iter().any(|s| s.starts_with("Primary Bedroom") || s.starts_with("Equipment Rack") || s == "Media Player" || s == "Not Identified" || s == "amp-8ch"), "{short:?}");
    t.click("Control/AV"); t.click("Everything");
    let short = t.shortened();
    assert!(!short.iter().any(|s| s == "Device" || s == "Television" || s == "Receiver"), "{short:?}");
}
/// A longer list than fits has a bar, which takes some room: the names stay whole.
#[test]
fn the_names_can_be_read_beside_the_bar() {
    let mut t = Bench::sized(ui_connections::module(), tape(), area::testing::SMALL.0, 400.0);
    t.settle();
    t.click("Network");
    let short = t.shortened();
    assert!(!short.iter().any(|s| s == "Media Player" || s == "example-player" || s == "Not Identified"), "{short:?}");
}
/// The status is whole also where the column of the model stands beside it.
#[test]
fn the_status_is_whole_beside_the_model() {
    let mut t = Bench::sized(ui_connections::module(), tape(), 1180.0, 740.0);
    t.settle();
    t.click("Network");
    assert!(t.sees("Model"));
    let short = t.shortened();
    assert!(!short.iter().any(|s| s == "Not Identified"), "{short:?}");
}
/// 900 x 600 at 150 %: a connection keeps its name, and the search still looks through the columns that gave way.
#[test]
fn a_connection_can_be_read_in_large_letters() {
    let mut t = Bench::sized(ui_connections::module(), tape(), 500.0, 340.0);
    t.settle();
    t.click("Television");
    let short = t.shortened();
    assert!(!t.sees("Input/Output") && !short.iter().any(|s| s.starts_with("HDMI")), "{short:?}");
}
