//! What a dealer who came to it cold did not find: customers and locations that can be changed and deleted, the other house of a customer, and
//! the right page beside the list. On made-up answers (`common/newjob.rs`).
#[path = "ovrc_beside.rs"]
mod beside;

use crate::Look;
use crate::house::Start;
use crate::house::ovrc::newjob::{PLACE, mac};
use crate::house::ovrc::id;
use area::record::Recording;
use area::{AreaError, Value, json};
use egui::accesskit::Role;

const FREE: Start = Start { scanned: true, project: false, other: false, ovrc: true, believes: false, newjob: true, takeover: false };

pub fn with(f: impl FnOnce(Recording) -> Recording) -> Look { let mut l = Look::with(FREE, f); l.see("Front Gate"); l.tab("ovrc"); l.see("Maple Lane"); l }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }
/// A row of the list at the left. The name can stand on the page as well.
fn row(l: &Look, name: &str) -> crate::Thing { l.find(name).into_iter().min_by(|a, b| a.rect.left().total_cmp(&b.rect.left())).unwrap_or_else(|| panic!("no row {name}")) }
fn menu(l: &mut Look, name: &str, item: &str) { let t = row(l, name); l.hit(&t, egui::PointerButton::Secondary); l.press(item) }
fn put(l: &mut Look, field: &str, text: &str) { l.reach(field, 0); l.write(field, text) }

/// He had one house open and clicked another customer: the right side may not go on with the first one.
#[test]
fn another_customer_takes_the_page_with_him() {
    let mut l = with(|r| r);
    l.press("Birch Corner");
    l.page("Control");
    l.see("Add a controller...");
    l.press("Lake House");
    l.see("Choose a location of Lake House");
    l.not("Add a controller...");
    l.see("lake@example.com");
    l.press("Open Boat House");
    l.see("Lake House, Boat House");
    l.see("Boat Controller");
}

#[test]
fn a_customer_is_changed() {
    let mut l = with(|r| r);
    menu(&mut l, "Lake House", "Change the customer...");
    l.see("Company, if there is one");
    assert_eq!(l.find("Phone")[0].value, "555-0100", "what OvrC has stands there");
    put(&mut l, "Email", "lake@");
    assert!(l.find("Save...")[0].off);
    l.see("The email is not an email address");
    put(&mut l, "Email", "lake@example.com");
    put(&mut l, "Phone", "555-0199");
    l.press("Save...");
    l.see("Phone: \"555-0100\" becomes \"555-0199\".");
    l.press("Back to the form");
    assert_eq!(l.find("Phone")[0].value, "555-0199", "a no loses nothing");
    l.press("Save...");
    l.press("Change it");
    l.see("Done. OvrC shows it.");
    l.see("555-0199");
    assert_eq!(calls(&mut l, "customer_change").pop().unwrap(), json!({ "customer": id(1), "phone": "555-0199" }), "only what is new goes");
}

/// OvrC did not show the record: nothing is changed, and it can be asked again.
#[test]
fn a_location_that_cannot_be_read() {
    let mut l = with(|r| r.on("ovrc", "location_details", |_| Err(AreaError::new(502, "strange_answer", "OvrC did not show the whole record of this location."))));
    menu(&mut l, "Birch Corner", "Change the location...");
    l.see("OvrC did not show the whole record of this location.");
    assert!(l.find("Save...")[0].off);
    let n = calls(&mut l, "location_details").len();
    let t = l.find("Try again").into_iter().last().unwrap();
    l.hit(&t, egui::PointerButton::Primary);
    l.until("it is asked again", |l| calls(l, "location_details").len() > n);
}
/// The part has OvrC's own name. A location is renamed there, and it is chosen whether OvrC tells him.
#[test]
fn a_location_is_changed() {
    let mut l = with(|r| r);
    l.press("Birch Corner");
    l.page("Location Settings");
    l.see("8 Birch Street, Exampleton");
    l.see("OvrC does not tell you when something goes down here");
    l.press("Change... the location");
    put(&mut l, "Name of the location", "Barn");
    l.reach("Tell me when something goes down here", 0);
    l.press("Tell me when something goes down here");
    l.press("Save...");
    let a = calls(&mut l, "location_change").pop().unwrap();
    assert_eq!((&a["location"], &a["place"]["name"], &a["place"]["notify"], a["place"].get("timezone")), (&json!(id(0x31)), &json!("Barn"), &json!(true), None));
    l.press("Change it");
    l.see("Birch Corner, Barn");
    l.see("OvrC tells you when something goes down here");
    // From the list of what went down it is one click.
    l.page("Notifications");
    l.press("Choose whether OvrC tells you...");
    l.see("Change the location");
}

#[test]
fn a_wrong_location_and_a_wrong_customer_go_away() {
    let mut l = with(|r| r);
    // What still has something in it stays, and it says why.
    l.press("Maple Lane");
    l.page("Location Settings");
    l.see("Delete: there are still 3 devices in it. Take them out first.");
    assert!(l.find("Delete... the location")[0].off && l.find("Delete... the customer")[0].off);
    menu(&mut l, "Birch Corner", "Delete the location...");
    l.see("It cannot be brought back.");
    assert!(l.find("Delete")[0].off, "the name has to be typed");
    l.write("The name", "Barn");
    l.press("Delete");
    l.see("Birch Corner has no location");
    l.press("Delete... the customer");
    l.write("The name", "Birch Corner");
    l.press("Delete");
    l.not("Birch Corner has no location");
    l.until("he is off the list", |l| l.find("Birch Corner").is_empty());
    assert_eq!((calls(&mut l, "location_delete"), calls(&mut l, "customer_delete")), (vec![json!({ "location": id(0x31) })], vec![json!({ "customer": id(3) })]));
}
#[test]
fn with_one_location_left_he_is_one_page_again() {
    let mut l = with(|r| r);
    menu(&mut l, "Birch Corner", "New location...");
    for (f, t) in [("Name of the location", "Beach House"), ("Street and number", "2 Sand Road"), ("City", "Exampleton"), ("Postal code", "00000")] { put(&mut l, f, t) }
    l.press("Make the location...");
    l.press("Make the location");
    l.see("Birch Corner, Beach House");
    menu(&mut l, "Beach House", "Delete the location...");
    l.write("The name", "Barn");
    l.press("Delete");
    l.see("Done. It is not on your list any more.");
    l.see("8 Birch Street, Exampleton");
}
/// OvrC takes the customer away with his only location.
#[test]
fn the_only_location_takes_the_customer_with_it() {
    let mut l = with(|r| r.on("ovrc", "location_delete", |_| Ok(json!({ "sent": true, "done": true, "says": "Done. Both are gone.", "customer": { "id": id(3), "name": "Birch Corner" } }))));
    menu(&mut l, "Birch Corner", "Delete the location...");
    l.see("Choose a customer at the left.");
}
#[test]
fn what_belongs_to_another_dealer_is_not_changed_here() {
    let mut l = with(|r| r);
    l.press("Harbor Loft");
    l.page("Location Settings");
    l.see("belongs to another dealer, who only lets you in");
    for b in ["Change... the location", "Delete... the location", "Change... the customer", "Delete... the customer"] { assert!(l.find(b)[0].off, "{b}") }
}

/// "It was meant for his other house", and that one is not in OvrC yet.
#[test]
fn a_controller_goes_to_a_house_that_is_made_on_the_way() {
    let mut l = with(|r| r);
    l.press("Lake House");
    l.press("Boat House");
    l.page("Control");
    l.press("Move to another location...");
    l.press("Lake House's other house is not here yet: make it...");
    l.see("For Lake House");
    for (f, t) in [("Name of the location", "Beach House"), ("Street and number", "2 Sand Road"), ("City", "Exampleton"), ("Postal code", "00000")] { put(&mut l, f, t) }
    l.press("Make the location...");
    l.press("Make the location");
    // Back where he was, with the new one chosen.
    l.see("Which location is the right one?");
    l.see("Lake House, Beach House");
    l.press("Go on...");
    l.write("The name", "Boat Controller");
    l.press("Move it");
    l.see("Done. The controller is in Lake House, Beach House now.");
    assert_eq!(calls(&mut l, "device_move"), [json!({ "device": id(0x121), "location": id(PLACE) })]);
    l.press("Show it there");
    l.see("Lake House, Beach House");
}
#[test]
fn one_more_location_from_the_customer() {
    let mut l = with(|r| r);
    menu(&mut l, "Birch Corner", "New location...");
    l.see("For Birch Corner");
    assert!(l.find("Make the location...")[0].off, "and it says what is missing");
    for (f, t) in [("Street and number", "2 Sand Road"), ("City", "Exampleton"), ("Postal code", "00000")] { put(&mut l, f, t) }
    l.see("Still missing for registering a controller here: the place on the map.");
    // The map opens in the browser, and its whole link can be pasted.
    l.press("Find it on the map");
    l.until("the map opens", |l| l.opened == ["https://maps.example/hill"]);
    put(&mut l, "Place on the map", "https://maps.example/@41.9,-87.7,17z");
    l.until("the two numbers", |l| l.find("Place on the map")[0].value == "41.9, -87.7");
    l.press("Make the location...");
    l.press("Make the location");
    l.see("Birch Corner, Home");
    assert_eq!(calls(&mut l, "location_new")[0]["place"]["lat"], 41.9);
}

/// A new account needs no code. He is led there, where the code would have stopped him.
#[test]
fn without_the_dealer_code_there_is_still_a_way() {
    let c = json!({ "id": id(0x501), "name": "Birch Controller", "model": "EA-1", "role": "primary", "online": { "is": "yes" }, "director": { "is": "yes" }, "project": { "is": "no" }, "registered": { "is": "no" }, "believes": { "is": "no" }, "this_one": false });
    let d = c.clone();
    let mut l = with(move |r| r.on("ovrc", "controllers", move |_| Ok(json!({ "controllers": [c] }))).on("ovrc", "register_check", move |_| Ok(json!({ "can": false, "needs": "dealer_code", "controller": d }))));
    l.press("Birch Corner");
    l.page("Control");
    l.not("OvrC sees no project");
    l.press("Register this controller...");
    l.see("the number of your company's account at Snap One and Control4");
    l.press("Make a new account instead...");
    l.see("A new account for Birch Corner");
    l.press("Create the account and register...");
    l.see("New Control4 account?");
}

#[test]
fn a_hub_is_no_controller() {
    let mut l = with(|r| r);
    l.press("Birch Corner");
    l.page("Control");
    l.press("Add a controller...");
    l.write("Another one: MAC address, from its label", mac::HUB);
    l.press("Look it up");
    l.see("This is a hub, not a controller.");
    assert!(l.find("Add it to the location...")[0].off);
    assert!(!l.things().iter().any(|t| t.role == Role::TextInput && t.name.starts_with("Service tag")), "nobody asks for its number");
}

/// The card knows that he is invited, and withdrawing leads on to what it stood in the way of.
#[test]
fn an_invitation_that_stands_in_the_way() {
    let open = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (a, b, c) = (open.clone(), open.clone(), open);
    use std::sync::atomic::Ordering::Relaxed;
    let mut l = with(move |r| r
        .on("ovrc", "handoff_state", move |_| Ok(if a.load(Relaxed) { json!({ "status": "PENDING", "can": ["cancel"], "email": "ben@example.com" }) } else { json!({ "status": "NOT_SENT", "can": ["send"] }) }))
        .on("ovrc", "handoff_cancel", move |_| { b.store(false, Relaxed); Ok(json!({ "sent": true, "done": true, "says": "Done. No invitation is open." })) })
        .on("ovrc", "unregister", move |_| Err(if c.load(Relaxed) { AreaError::new(409, "invited", "An invitation to the homeowner is still open. Withdraw it first.") } else { AreaError::new(409, "needs_yes", "?").with_detail(json!({ "ask": "q1", "op": "unregister", "says": "Take it off?", "warnings": [], "type": "Maple Controller" })) })));
    l.press("Maple Lane");
    l.page("Control");
    l.see("The owner is invited at ben@example.com and has not answered yet.");
    assert!(l.find("Hand over to the owner...").is_empty(), "he is invited already");
    l.press("Unregister...");
    l.press("Look at the invitation...");
    l.press("Withdraw the invitation...");
    l.press("Go on: unregister...");
    l.see("Unregister this controller?");
}
