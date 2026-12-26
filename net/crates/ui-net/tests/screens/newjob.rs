//! "New customer..." and the road back on a controller's card, on made-up answers (`common/newjob.rs`). Nobody is asked, and nobody signs in.
use crate::Look;
use crate::house::ovrc::newjob::{BOX, PLACE, ask, mac};
use crate::house::ovrc::{DEALER, id, status_of, wants};
use crate::house::{self, Start};
use area::record::Recording;
use area::{AreaError, Msg, Value, json};
use egui::Key;

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: true, takeover: false };
/// Signed in, and no project is open.
const FREE: Start = Start { scanned: true, project: false, other: false, ovrc: true, believes: false, newjob: true, takeover: false };
const NEW: &str = "Make the customer...";
/// Every op here that changes something.
const CHANGES: &[&str] = &["customer_new", "location_new", "location_change", "hub_claim", "director_on", "register_new", "handoff_send", "handoff_cancel", "unregister", "account_move", "device_move", "customer_change", "customer_delete", "location_delete"];

fn with(start: Start, f: impl FnOnce(Recording) -> Recording) -> Look { let mut l = Look::with(start, f); l.see("Front Gate"); l.tab("ovrc"); l.see("Maple Lane"); l }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }
/// The yes that went out, each with what was typed.
fn yes(l: &mut Look) -> Vec<Value> { calls(l, "answer").into_iter().filter(|a| a["yes"] == true).map(|a| a["typed"].clone()).collect() }
fn state(is: &str) -> Value { json!({ "is": is, "says": "", "from": "OvrC", "at": house::now() }) }
/// One controller in Birch Corner, which has none in the made-up world.
fn one(director: &str, project: &str, registered: &str, more: Value) -> Value {
    let mut c = json!({ "id": id(BOX), "name": "Birch Controller", "model": "EA-1", "role": "primary", "online": state("yes"), "director": state(director), "project": state(project), "registered": state(registered), "believes": state("no"), "this_one": false });
    for (k, v) in more.as_object().unwrap() { c[k.as_str()] = v.clone() }
    c
}
fn birch(c: Value, f: impl FnOnce(Recording) -> Recording) -> Look {
    let mut l = with(FREE, move |r| f(r.on("ovrc", "controllers", move |_| Ok(json!({ "controllers": [c] })))));
    l.press("Birch Corner");
    l.page("Control");
    l.see("Birch Controller");
    l
}
/// A job is open for it: the window begins at the first open step.
fn job(c: Value, f: impl FnOnce(Recording) -> Recording) -> Look {
    let mut l = birch(c, f);
    l.t.world().settings.set("net.ovrc_jobs", json!([id(0x31)]));
    l.settle();
    l.press("Go on with the new customer");
    l.see("Customer and location");
    l
}
/// Scrolls to the field first, as a person does.
fn put(l: &mut Look, field: &str, text: &str) { l.reach(field, 0); l.write(field, text) }
fn fill(l: &mut Look) {
    for (f, t) in [("First name", "Hill"), ("Last name", "House"), ("Street and number", "5 Hill Road"), ("City", "Exampleton"), ("State", "IL"), ("Postal code", "00000")] { put(l, f, t) }
}
fn step(l: &mut Look, n: usize) { let t = l.things().into_iter().find(|t| t.name.starts_with(&format!("Step {n}:"))).unwrap(); l.press(&t.name) }
fn marks(l: &Look) -> Vec<String> { l.things().into_iter().filter_map(|t| t.name.strip_prefix("Step ").and_then(|t| t.rsplit_once(", ")).map(|t| t.1.to_string())).collect() }
fn control(l: &mut Look, place: &str, controller: &str) { l.press(place); l.page("Control"); l.see(controller) }

#[test]
fn a_new_job_from_the_name_to_the_mail() {
    let mut l = with(FREE, |r| r);
    l.press("New customer...");
    fill(&mut l);
    put(&mut l, "Place on the map", "41.88, -87.63");
    assert!(calls(&mut l, "customer_new").is_empty());
    l.press(NEW);
    l.see("Make the customer \"Hill House\" with the location \"Home\", 5 Hill Road, Exampleton?");
    let a = calls(&mut l, "customer_new").pop().unwrap();
    assert!(a.get("email").is_none(), "an empty email is no email");
    assert_eq!((&a["place"]["timezone"], &a["place"]["country_code"], &a["place"]["lat"]), (&json!("America/Chicago"), &json!("US"), &json!(41.88)), "the state picks the time zone");
    assert!(yes(&mut l).is_empty());
    l.press("Make the customer");
    l.see("Which controller belongs to this location?");
    l.write("Another one: MAC address, from its label", mac::FREE);
    l.press("Look it up");
    l.see("Nobody has claimed this controller in OvrC.");
    assert!(l.find("Add it to the location...")[0].off, "first the number on the label");
    l.write("Service tag or serial number, from its label", "SAMPLE-0001");
    l.press("Add it to the location...");
    l.see("Then it is claimed by your company.");
    assert_eq!(calls(&mut l, "hub_claim").pop().unwrap(), json!({ "mac": mac::FREE, "location": id(PLACE), "number": "SAMPLE-0001", "name": "CORE 1" }));
    l.press("Add it");
    l.see("Done. The controller is in the location.");
    l.press("Next");
    l.see("The Director is not running.");
    l.press("Switch the Director on...");
    l.press("Switch it on");
    l.see("The Director can take some minutes to start.");
    l.see("so the controller can be registered");
    l.press("Next");
    l.see("A new account for Hill House");
    l.press("Create the account and register...");
    l.see("Create a new Control4 account in the name of \"Hill House\"");
    l.press("Create it and register");
    l.see("Looking whether it is registered now");
    l.see("Registered. The program did not touch the project.");
    l.key(Key::Escape);
    l.see("registered to the Control4 account \"Hill House\"");
    l.press("Next");
    l.see("What he receives");
    assert_eq!(l.find("Email of the owner")[0].value, "owner@example.com", "nobody types it twice");
    l.press("Send the invitation...");
    l.see("Send the invitation to owner@example.com?");
    assert!(l.painted().iter().any(|p| p.text == "owner@example.com" && p.rect.height() > 18.0), "the address stands there by itself, large");
    assert!(l.find("The address").is_empty(), "nobody types it a third time");
    l.press("Send the mail");
    l.see("Done. The invitation went to owner@example.com.");
    l.see("The owner is invited at owner@example.com and has not answered yet.");
    step(&mut l, 6);
    l.see("Everything is there: OvrC was just asked, and it shows it.");
    assert_eq!(marks(&l), ["done", "done", "done", "done", "waits for the owner", "open"]);
    assert_eq!(yes(&mut l).len(), 5);
    assert_eq!(calls(&mut l, "register_new").len(), 1);
    l.press("Finish");
    l.see("Hill House, Home");
    l.not("Go on with the new customer");
}

#[test]
fn the_form_says_what_is_missing() {
    let mut l = with(FREE, |r| r);
    l.press("New customer...");
    l.press(NEW);
    for t in ["First name and last name are missing.", "The street and number are missing.", "City and postal code are missing."] { l.see(t) }
    fill(&mut l);
    put(&mut l, "Email", "owner@");
    l.see("The email is not an email address.");
    put(&mut l, "Email", "");
    put(&mut l, "Place on the map", "north");
    l.see("The place on the map is two numbers with a comma");
    // A name that is there already.
    put(&mut l, "Place on the map", "");
    put(&mut l, "First name", "Lake");
    l.see("You have a customer \"Lake House\" already.");
    l.press(NEW);
    l.settle();
    assert!(CHANGES.iter().all(|op| calls(&mut l, op).is_empty()), "nothing goes out with something missing");
    // Closed and opened again: what was typed is still there.
    l.key(Key::Escape);
    l.not("Street and number");
    l.press("New customer...");
    assert_eq!(l.find("City")[0].value, "Exampleton");
    l.press("Empty the form");
    assert_eq!(l.find("City")[0].value, "");
}

#[test]
fn a_no_sends_nothing_and_loses_nothing() {
    let mut l = with(FREE, |r| r);
    l.press("New customer...");
    fill(&mut l);
    l.press(NEW);
    l.see("Missing: the place on the map. Registering");
    l.press("Back to the form");
    l.see("Street and number");
    assert_eq!(l.find("City")[0].value, "Exampleton");
    assert_eq!(calls(&mut l, "answer").pop().unwrap()["yes"], false);
    l.press(NEW);
    l.see("Make this customer?");
    l.key(Key::Escape);
    l.see("Street and number");
    assert!(yes(&mut l).is_empty());
}

#[test]
fn a_location_for_a_customer_who_is_there() {
    let mut l = with(FREE, |r| r);
    l.press("New customer...");
    l.press("A customer you have");
    l.press("Make the location...");
    l.see("Choose the customer.");
    l.write("Customer to add a location to", "birch");
    let t = l.find("Birch Corner").into_iter().find(|t| t.role == egui::accesskit::Role::RadioButton).unwrap();
    l.hit(&t, egui::PointerButton::Primary);
    l.see("Choose another");
    for (f, t) in [("Name of the location", "Barn"), ("Street and number", "9 Birch Street"), ("City", "Exampleton"), ("Postal code", "00000")] { put(&mut l, f, t) }
    l.press("Make the location...");
    l.see("Make the location \"Barn\"");
    assert_eq!(calls(&mut l, "location_new")[0]["customer"], id(3));
    l.press("Make the location");
    l.see("Which controller belongs to this location?");
    assert!(calls(&mut l, "customer_new").is_empty());
}

/// OvrC does not register at a location without its place on the map. The road to put that right is in the job.
#[test]
fn an_address_that_is_not_whole() {
    let c = one("yes", "no", "no", json!({}));
    let mut l = with(FREE, move |r| r.on("ovrc", "controllers", move |_| Ok(json!({ "controllers": [c] }))));
    l.press("New customer...");
    fill(&mut l);
    l.press(NEW);
    l.press("Make the customer");
    l.see("Birch Controller");
    step(&mut l, 4);
    l.see("Missing: the place on the map.");
    assert!(l.find("Create the account and register...").iter().all(|t| t.off));
    l.press("Go to \"Customer and location\"");
    l.see("Missing: the place on the map.");
    assert_eq!(l.find("City")[0].value, "Exampleton", "what OvrC has stands there");
    put(&mut l, "Place on the map", "41.88, -87.63");
    l.press("Save the address...");
    l.see("Place on the map: 41.88, -87.63.");
    let a = calls(&mut l, "location_change").pop().unwrap();
    assert_eq!((&a["location"], a["place"].get("timezone")), (&json!(id(PLACE)), None), "only the address goes");
    l.press("Change it");
    l.see("Done. OvrC shows the new address.");
    step(&mut l, 4);
    l.see("A new account for Hill House");
}
/// What the program itself counted stands before what OvrC says.
#[test]
fn a_box_fresh_out_of_the_factory() {
    let mut l = job(one("yes", "no", "no", json!({ "this_one": true })), |r| r.on("ovrc", "box_state", |_| Ok(json!({ "empty": true, "connected": true, "says": "There is nothing in its project: no rooms, no devices, no agents. It is fresh out of the box, or somebody cleared it." }))));
    l.see("There is nothing in its project: no rooms, no devices, no agents.");
    l.not("Connect and look...");
    // Not connected: nobody counts.
    let mut l = job(one("yes", "no", "no", json!({})), |r| r);
    l.see("For a new one that is right, and there is nothing to do.");
    assert_eq!(l.painted().iter().filter(|p| p.text.contains("OvrC sees no project")).count(), 1, "it is said once");
    for n in [2, 3] { step(&mut l, n); l.not("OvrC sees no project") }
    step(&mut l, 4);
    l.press("Connect and look...");
    assert!(l.t.world().sent.iter().any(|m| matches!(m, Msg::Run(id) if id == "shell.connect")));
    assert!(calls(&mut l, "box_state").is_empty());
}
#[test]
fn a_free_account_with_his_name_comes_first() {
    let mut l = job(one("yes", "no", "no", json!({})), |r| r.on("ovrc", "register_new", |a| if a["another"] == true { Err(AreaError::new(409, "needs_yes", "?").with_detail(ask("q1", "register_new", a, "Birch Controller", "A second one?".into(), false, &[]))) } else { Err(AreaError::new(409, "account_there", "There is a Control4 account with the name of this customer already, and it has no controller.")) }));
    l.press("Create the account and register...");
    l.see("There is a Control4 account with the name of this customer already");
    l.see("Choose the account...");
    l.press("Make another new account all the same");
    l.press("Create the account and register...");
    l.see("A second one?");
}
#[test]
fn moving_wants_a_backup_first() {
    let mut l = with(FREE, |r| r.on("tools", "backup_start", |_| Ok(json!({ "started": true }))).on("tools", "backup_status", |_| Ok(json!({ "state": "done", "complete": true }))).on("ovrc", "account_move", |_| Err(AreaError::new(409, "needs_backup", "Make a backup first. It has to be complete, of this controller, and not older than an hour. Nothing was sent."))));
    control(&mut l, "Maple Lane", "Registered to Sample Family");
    l.press("Move to another account...");
    l.write("Dealer code", DEALER);
    l.press("Save");
    l.press("Lake House Holding");
    l.press("Go on...");
    l.see("Make a backup first.");
    // Right here: he does not have to go to another page and come back.
    l.press("Make a backup");
    l.see("The backup is done.");
    l.see("Now do it once more");
    assert!(l.find("Make a backup").is_empty());
    assert_eq!((yes(&mut l).len(), l.t.calls("tools", "backup_start").len()), (0, 1));
}

/// The answer got lost: the customer may be there. Nothing is sent twice.
#[test]
fn an_answer_that_got_lost_is_looked_for() {
    let mut l = with(FREE, |r| r.on("ovrc", "customer_new", |a| Err(AreaError::new(409, "needs_yes", "?").with_detail(ask("q1", "customer_new", a, "", "Make him?".into(), false, &[])))).on("ovrc", "answer", |_| Err(AreaError::new(504, "timeout", "No answer."))));
    l.press("New customer...");
    fill(&mut l);
    let before = calls(&mut l, "customers").len();
    l.press(NEW);
    l.press("Make the customer");
    l.see("It may have happened all the same.");
    l.see("Read the customers again");
    l.until("the list is read again", |l| calls(l, "customers").len() > before);
    assert_eq!(yes(&mut l).len(), 1);
}

#[test]
fn controllers_that_cannot_simply_be_added() {
    let mut l = with(FREE, |r| r);
    l.press("Birch Corner");
    l.page("Control");
    l.press("Add a controller...");
    let look = |l: &mut Look, m: &str| { if !l.find("Another one").is_empty() { l.press("Another one") } l.write("Another one: MAC address, from its label", m); l.press("Look it up") };
    look(&mut l, mac::SOMEONE);
    l.see("Another dealer has this controller in OvrC.");
    l.see("take the whole system over instead");
    assert!(l.find("Add it to the location...")[0].off);
    look(&mut l, "00:0F:FF:AA:00:09");
    l.see("OvrC does not know this MAC address.");
    look(&mut l, mac::BUTTON);
    l.see("The button was pressed.");
    assert!(!l.find("Add it to the location...")[0].off);
    look(&mut l, mac::INVENTORY);
    l.see("This controller is in your own inventory.");
    l.press("Add it to the location...");
    l.see("Then it is claimed by your company.");
    assert_eq!(calls(&mut l, "hub_claim")[0], json!({ "mac": mac::INVENTORY, "location": id(0x31) }), "no proof is wanted for his own");
}

#[test]
fn the_button_is_waited_for() {
    let mut l = with(FREE, |r| r.on("ovrc", "hub_button", |_| Ok(json!({ "ready": false }))));
    l.press("Birch Corner");
    l.page("Control");
    l.press("Add a controller...");
    l.write("Another one: MAC address, from its label", mac::BUTTON);
    l.press("Look it up");
    l.see("Press the ID button on the controller once.");
    assert!(l.find("Add it to the location...")[0].off);
    l.settle();
    assert_eq!(calls(&mut l, "hub_button"), [json!({ "mac": mac::BUTTON, "attempt": "try-1" })], "not more often than every 3 seconds");
}

#[test]
fn a_director_that_stays_off() {
    let refuses = |r: Recording| r.on("ovrc", "director_on", |a| Err(AreaError::new(409, "needs_yes", "?").with_detail(ask("q1", "director_on", a, "Birch Controller", "Switch it on?".into(), false, &[])))).on("ovrc", "answer", |_| Err(AreaError::new(409, "refused", "OvrC could not switch the Director on.").with_detail(json!({ "ovrc_says": "Device refused" }))));
    let mut l = job(one("no", "unknown", "no", json!({})), refuses);
    l.see("The Director is not running.");
    l.press("Switch the Director on...");
    l.press("Switch it on");
    l.see("OvrC could not switch the Director on. OvrC says: \"Device refused\"");
    l.see("start the Director in Tools > System Diagnostics");
    // The next step says what is missing, and leads back.
    step(&mut l, 4);
    l.see("First the Director has to run.");
    l.press("Go to \"Director\"");
    let n = calls(&mut l, "controllers").len();
    l.press("Look again");
    l.until("it is read again", |l| calls(l, "controllers").len() > n);
    // One that is not online cannot be switched on.
    let l = job(one("no", "unknown", "no", json!({ "online": state("no") })), |r| r);
    assert!(l.find("Switch the Director on...").is_empty());
}

#[test]
fn a_build_without_the_op_says_so() {
    let mut l = job(one("no", "unknown", "no", json!({})), |r| r.on("ovrc", "director_on", |_| Err(AreaError::new(404, "unknown_op", "area 'ovrc' has no op 'director_on'"))));
    l.press("Switch the Director on...");
    l.see("This build of the program cannot do this yet. Nothing was sent.");
}

/// A new account with a project on the controller waits until it was seen to work once.
#[test]
fn a_new_account_only_without_a_project_at_first() {
    let mut l = job(one("yes", "yes", "no", json!({})), |r| r);
    l.see("There is a project on this controller. Nothing here clears it.");
    l.see("For now a new account is made only for a controller without one");
    assert!(l.find("A new account for Birch Corner")[0].off);
    assert!(l.find("Go on...")[0].off, "nobody chose yet");
    l.press("An account that is there already");
    l.press("Choose the account...");
    l.see("Register this controller");
    assert!(calls(&mut l, "register_new").is_empty());
    let mut l = job(one("yes", "yes", "no", json!({})), |r| r);
    l.t.world().settings.set("net.ovrc_new_account_worked", true);
    l.settle();
    assert!(!l.find("A new account for Birch Corner")[0].off);
}
/// OvrC has an account for the location already: no second one.
#[test]
fn no_second_account() {
    let c = one("yes", "no", "no", json!({}));
    let with = { let mut c = c.clone(); c["registration"] = json!({ "account_name": "Birch Family" }); c };
    let mut l = job(c, move |r| r.on("ovrc", "controller", move |_| Ok(with.clone())));
    l.see("This location has a Control4 account already.");
    l.see("Choose the account...");
}
/// The registration went out and its answer got lost: only looking.
#[test]
fn a_registration_without_an_answer_is_only_looked_after() {
    let r = |r: Recording| r.on("ovrc", "register_new", |a| Err(AreaError::new(409, "needs_yes", "?").with_detail(ask("q1", "register_new", a, "Birch Controller", "Do it?".into(), false, &[])))).on("ovrc", "answer", |_| Err(AreaError::new(504, "timeout", "No answer."))).on("ovrc", "register_state", |_| Ok(json!({ "sent_at": 5, "registered": { "is": "no" }, "done": false })));
    let mut l = job(one("yes", "no", "no", json!({})), r);
    l.see("OvrC sees no project on this controller");
    l.press("Create the account and register...");
    l.press("Create it and register");
    l.see("Looking whether it is registered now");
    l.key(Key::Escape);
    assert_eq!((calls(&mut l, "register_new").len(), yes(&mut l).len()), (1, 1));
}

#[test]
fn a_registered_controller_goes_on_with_the_owner() {
    let mut l = job(one("yes", "yes", "yes", json!({})), |r| r.on("ovrc", "handoff_state", |_| Ok(json!({ "status": "EXPIRED", "can": ["cancel"] }))));
    step(&mut l, 5);
    l.see("The invitation ran out before the owner answered.");
    l.press("Withdraw the invitation...");
    l.see("Withdraw the invitation?");
    l.press("Cancel");
    l.press("Next");
    l.see("The invitation ran out");
    assert!(yes(&mut l).is_empty());
}

#[test]
fn a_sign_in_in_the_middle_loses_nothing() {
    let mut l = with(FREE, |r| r.on("ovrc", "customer_new", |_| Err(wants("password", "OvrC wants you to sign in again."))));
    l.press("New customer...");
    fill(&mut l);
    l.press(NEW);
    l.see("Sign in to OvrC");
    l.not("Street and number");
    assert!(yes(&mut l).is_empty());
}

#[test]
fn the_window_says_what_ends() {
    let mut l = with(FREE, |r| r);
    control(&mut l, "Maple Lane", "Registered to Sample Family");
    // Not before it is unregistered.
    assert!(l.find("Take it out of this location...").iter().any(|t| t.off));
    l.press("Unregister...");
    for t in ["Take \"Maple Controller\" off its Control4 account?", "for the customer's app when he is not at home", "the remotes, keypads and touch screens go on working"] { l.see(t) }
    assert!(l.find("Unregister")[0].off, "the name has to be typed");
    l.write("The name", "maple controller");
    l.press("Unregister");
    l.see("Done. The controller is not registered any more.");
    l.see("Register this controller...");
    assert_eq!(yes(&mut l), [json!("maple controller")]);
    assert_eq!(calls(&mut l, "unregister"), [json!({ "device": id(0x201), "location": id(0x21) })]);
}

#[test]
fn an_open_invitation_comes_first() {
    let mut l = with(FREE, |r| r.on("ovrc", "unregister", |_| Err(AreaError::new(409, "invited", "The owner is invited and has not answered. Withdraw the invitation first, then unregister."))));
    control(&mut l, "Maple Lane", "Registered to Sample Family");
    l.press("Unregister...");
    l.see("Withdraw the invitation first");
    l.press("Look at the invitation...");
    l.see("Hand over to the owner");
}

#[test]
fn to_another_account() {
    let mut l = with(FREE, |r| r);
    control(&mut l, "Maple Lane", "Registered to Sample Family");
    l.press("Move to another account...");
    l.write("Dealer code", DEALER);
    l.press("Save");
    l.see("Lake House Holding");
    assert!(l.find("Go on...")[0].off, "none is picked beforehand");
    l.press("Lake House Holding");
    l.press("Go on...");
    l.see("the controller stays unregistered until you register it.");
    l.write("The name", "Maple Controller");
    l.press("Move it");
    l.see("Looking whether it is registered now");
    l.see("Registered. The program did not touch the project.");
    l.key(Key::Escape);
    l.see("Registered to Lake House Holding");
    assert_eq!(calls(&mut l, "account_move").len(), 1);
}

#[test]
fn to_another_location_and_out_of_this_one() {
    let mut l = with(FREE, |r| r);
    l.press("Lake House");
    control(&mut l, "Boat House", "Boat Controller");
    l.press("Move to another location...");
    l.write("The right customer, location or street", "birch");
    l.see("8 Birch Street, Exampleton");
    let t = l.find("Birch Corner").into_iter().find(|t| t.role == egui::accesskit::Role::RadioButton).unwrap();
    l.hit(&t, egui::PointerButton::Primary);
    l.press("Go on...");
    l.see("Move \"Boat Controller\" to the other location?");
    l.press("Cancel");
    l.see("Which location is the right one?");
    l.press("Cancel");
    l.press("Take it out of this location...");
    l.see("It goes back to your own inventory in OvrC.");
    l.write("The name", "Boat Controller");
    l.press("Take it out");
    l.see("Done. The controller is in your inventory now.");
    l.see("No controller here");
    assert_eq!(calls(&mut l, "device_move"), [json!({ "device": id(0x121), "location": id(0x31) }), json!({ "device": id(0x121) })]);
}

/// Registered in Composer or with the code: nothing here can end that.
#[test]
fn one_that_was_registered_elsewhere() {
    let mut l = birch(one("yes", "yes", "no", json!({ "believes": state("yes") })), |r| r);
    l.see("Tools > Account Services is the place for that kind.");
    for t in ["Unregister...", "Move to another account...", "Take it out of this location..."] { assert!(l.find(t).is_empty(), "{t}") }
}

/// An AI may ask for one of these. The person answers, and only after a click.
#[test]
fn a_question_of_an_ai() {
    let mut l = with(FREE, |r| r.on("ovrc", "status", |_| Ok(status_of(true, json!({ "questions": [ask("ai7", "account_move", &json!({ "device": id(0x201), "location": id(0x21) }), "Maple Controller", "Move \"Maple Controller\" to the other account?".into(), true, &[])] })))));
    l.see("An AI asks: Move \"Maple Controller\" to the other account?");
    assert!(l.find("The name").is_empty(), "it does not open by itself");
    l.press("Answer...");
    assert!(l.find("Move it")[0].off);
    l.press("Cancel");
    l.not("An AI asks");
    assert_eq!(calls(&mut l, "answer"), [json!({ "ask": "ai7", "yes": false })]);
}

#[test]
fn from_elsewhere_in_the_program() {
    let mut l = with(IN, |r| r);
    l.t.world().outbox.push(Msg::Other { to: "ovrc", what: "control", data: Value::Null });
    l.see("Register this controller...");
    l.command("ovrc.new_customer");
    l.see("Take it from the open project");
}
/// Nothing in these windows offers to clear anything.
#[test]
fn clearing_is_not_offered() {
    let mut l = job(one("yes", "yes", "no", json!({ "this_one": true })), |r| r);
    for n in 1..=6 {
        step(&mut l, n);
        assert!(l.things().iter().all(|t| t.role != egui::accesskit::Role::Button || !t.name.to_lowercase().contains("clear")), "step {n}");
    }
}
/// The account cannot change while the address is not whole: the way to put that right stands beside it.
#[test]
fn moving_wants_a_whole_address() {
    let mut l = with(FREE, |r| r.on("ovrc", "account_move", |_| Err(AreaError::new(409, "needs_address", "OvrC registers a controller only at a location with a whole address. Missing: the city. Nothing was sent."))));
    control(&mut l, "Maple Lane", "Registered to Sample Family");
    l.press("Move to another account...");
    l.write("Dealer code", DEALER);
    l.press("Save");
    l.press("Lake House Holding");
    l.press("Go on...");
    l.press("Complete the address...");
    l.see("Change the address...");
}
