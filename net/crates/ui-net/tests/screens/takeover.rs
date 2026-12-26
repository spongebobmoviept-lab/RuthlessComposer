//! The job "Take over a system": every road and every wrong turn, on made-up answers (`common/takeover.rs`).
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::{self, id, takeover as made};
use egui::accesskit::Role;
use area::record::Recording;
use area::{AreaError, Msg, Value, json};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
/// Two customers wait, and Control4 wants something for the Lake House.
const BUSY: Start = Start { takeover: true, ..IN };

fn with(start: Start, f: impl FnOnce(Recording) -> Recording) -> Look { let mut l = Look::with(start, f); l.see("Front Gate"); l.tab("ovrc"); l.see("Take over a system..."); l }
fn open(f: impl FnOnce(Recording) -> Recording) -> Look { with(IN, f) }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }
/// Every yes a person gave.
fn yeses(l: &mut Look) -> Vec<Value> { calls(l, "answer").into_iter().filter(|a| a["yes"] == true).collect() }
fn off(l: &Look, name: &str) -> bool { let b = l.find(name); assert!(!b.is_empty(), "there is no \"{name}\""); b[0].off }
/// A card in the window: the same name can stand in the list at the left.
fn pick(l: &mut Look, name: &str) {
    let of = |l: &Look| l.find(name).into_iter().find(|t| matches!(t.role, Role::Button | Role::RadioButton));
    l.until(&format!("no card is called \"{name}\""), |l| of(l).is_some());
    l.settle();
    let t = of(l).unwrap();
    l.hit(&t, egui::PointerButton::Primary)
}
/// The questions, answered.
fn answers(l: &mut Look, all: &[&str]) { l.press("Take over a system..."); for a in all { l.see(a); l.press(a) } }
const SITE: &[&str] = &["No, another dealer has it", "Same owner", "Yes, Control4", "At the house, with my hub"];
fn yes(l: &mut Look, button: &str, word: &str) {
    l.see("Cancel");
    if !word.is_empty() { assert!(off(l, button), "{button} before the word is typed"); l.write(if word.contains('@') { "The address" } else { "The word" }, word) }
    l.press(button);
}
/// To the step "Your Pro device".
fn placed(l: &mut Look) {
    answers(l, SITE);
    l.see("You do it at the house");
    l.press("Begin");
    l.see("Do not plug it in at the house yet.");
    l.see("OvrC knows your Control4 certification.");
    l.press("Next");
    l.write("Name of the house", "Cedar House");
    l.press("Make it...");
    yes(l, "Make it", "");
    l.see("Which Pro device do you bring?");
}
fn plugged(l: &mut Look) { placed(l); l.press("OvrC-300"); yes(l, "Yes, use it", ""); l.see("Now plug it in at the customer's house") }
fn asked_where(l: &mut Look) { plugged(l); l.press("Look now"); l.see("Is it plugged in at the customer's house now?") }
fn ready(l: &mut Look) { asked_where(l); l.press("Yes, it is at the customer's house"); l.see("From here on it cannot be undone.") }
fn searching(l: &mut Look) { ready(l); l.press("Search the house..."); yes(l, "Search the house", "Takeover, Cedar House"); l.see("Found so far") }
fn found(l: &mut Look) { searching(l); l.press("Look now"); l.see("Which location do you take over?") }
fn taken(l: &mut Look) { found(l); pick(l, "Main House"); l.press("Take it over..."); yes(l, "Take it over", "main house"); l.see("Main House is yours") }
/// The state of a takeover that was begun, as the engine would say it.
fn begun(step: &'static str, says: &'static str, more: Value) -> impl FnOnce(Recording) -> Recording {
    move |r| r.on("ovrc", "takeover_state", move |a| {
        if a["job"].is_null() { return Ok(json!({ "jobs": [{ "job": "job-1", "at": crate::house::now(), "temporary": true, "place": { "id": id(0x71), "name": "Temporary", "customer": "Takeover, Cedar House" }, "searched_at": more["searched_at"], "finished_at": more["finished_at"], "proven": false, "waits": step == "searching" || step == "finishing" }] })) }
        let mut s = json!({ "job": "job-1", "at": 1, "temporary": true, "step": step, "says": says, "place": { "id": id(0x71), "name": "Temporary", "customer": "Takeover, Cedar House" }, "device": id(made::HUB), "running": false, "searched_at": null, "slow": false, "found": [], "total": null, "house": null, "tidy": { "device": false, "scan": false, "location": false, "customer": false } });
        for (k, v) in more.as_object().unwrap() { s[k.as_str()] = v.clone() }
        Ok(s)
    })
}
fn go_on(l: &mut Look) { l.press("Go on with \"Cedar House\"") }

#[test]
fn an_engine_without_the_job_shows_nothing_of_it() {
    let mut l = Look::with(IN, |r| r.on("ovrc", "takeover_state", |_| Err(AreaError::new(404, "unknown_op", "no such op"))));
    l.tab("ovrc");
    l.see("Lake House");
    l.not("Take over a system...");
    assert!(calls(&mut l, "pending").is_empty());
    l.command("ovrc.takeover");
    l.see("cannot take over a system yet");
}

#[test]
fn on_site_from_the_first_question_to_the_last_delete() {
    let mut l = open(|r| r);
    taken(&mut l);
    let sent = |l: &mut Look| yeses(l).len();
    assert_eq!(sent(&mut l), 4, "the customer, the device, the search and the house");
    assert_eq!(calls(&mut l, "takeover_finish"), vec![json!({ "job": made::JOB, "location": id(made::HOUSE.1) })]);
    assert_eq!(calls(&mut l, "customer_new")[0]["temporary"], true);
    assert!(calls(&mut l, "customer_new")[0].get("email").is_none(), "nobody gets a mail");
    // What is left, and what Control4 wants.
    l.see("with 20 devices");
    l.see("Control4 still has another dealer for it.");
    l.see("Notifications: choose again whether OvrC tells you");
    l.press("Put it right...");
    yes(&mut l, "Put it right", "resolve");
    l.see("Control4 wants nothing more for this location.");
    l.press("Next: tidy up");
    // In the order of the plan: what is not free yet cannot be pressed.
    assert!(off(&l, "Delete... the temporary location") && off(&l, "Delete... the temporary customer") && off(&l, "Done"));
    l.not("Search the network once more");
    l.press("Back into my inventory...");
    yes(&mut l, "Put it into my inventory", "");
    l.until("the location is free", |l| !l.find("Delete... the temporary location").is_empty() && !off(l, "Delete... the temporary location"));
    assert!(off(&l, "Delete... the temporary customer") && off(&l, "Done"));
    l.press("Delete... the temporary location");
    yes(&mut l, "Delete", "");
    l.until("the customer is free", |l| !l.find("Delete... the temporary customer").is_empty() && !off(l, "Delete... the temporary customer"));
    l.press("Delete... the temporary customer");
    yes(&mut l, "Delete", "");
    l.until("all is put away", |l| !l.find("Done").is_empty() && !off(l, "Done"));
    let did: Vec<Value> = calls(&mut l, "takeover_cleanup").into_iter().map(|a| a["do"].clone()).collect();
    assert_eq!(did, ["device", "location", "customer"]);
    l.press("Done");
    l.see("Cedar House, Main House");
    assert_eq!(calls(&mut l, "takeover_forget"), vec![json!({ "job": made::JOB })]);
    l.not("Taking over");
}

/// OvrC knows that it is online, and never where. In his office the search would take the wrong network.
#[test]
fn it_asks_where_the_pro_device_is_before_the_search_opens() {
    let mut l = open(|r| r);
    asked_where(&mut l);
    l.see("OvrC sees it at the internet address 198.51.100.7, and 192.0.2.77 in its network.");
    l.see("In your office, or at another customer's, that would be the wrong one.");
    assert!(l.find("Search the house...").is_empty());
    l.press("Yes, it is at the customer's house");
    l.see("you said that it is at the customer's house");
    // Back: it says who said so, and it can be taken back.
    l.press("Back");
    l.see("It is online, and you said that it is plugged in there.");
    l.press("No, it is not there yet");
    l.see("Is it plugged in at the customer's house now?");
    // After a restart of the program nobody said it.
    let mut l = open(begun("ready", "Your Pro device is online.", json!({})));
    go_on(&mut l);
    l.see("OvrC does not say in which house.");
    assert!(l.find("Search the house...").is_empty());
}
/// Who gives it up has not taken a house over: these steps get no tick.
#[test]
fn giving_up_ticks_nothing_that_was_not_done() {
    let mut l = open(begun("found", "Choose the location you take over.", json!({ "searched_at": 1, "found": [made::found("Main House", 14, 20)] })));
    go_on(&mut l);
    l.see("Which location do you take over?");
    let ticks = |l: &Look| { let g = kit::Icon::Check.glyph(); let x = l.painted().iter().find(|p| p.text == "Take it over").unwrap().rect.left(); l.painted().iter().filter(|p| p.text == g && p.rect.left() < x).count() };
    let before = ticks(&l);
    assert_eq!(before, 5, "up to the search");
    l.press("Give this takeover up");
    l.see("No house was taken over with it.");
    assert_eq!(ticks(&l), before);
}
/// The Pro device that stays is the one that can look, so that comes after it.
#[test]
fn the_network_is_searched_once_more_only_where_something_can_search() {
    let mut l = open(|r| r);
    taken(&mut l);
    l.press("Next: tidy up");
    l.see("Your Pro device");
    l.not("Search the network once more");
    l.press("It stays here...");
    yes(&mut l, "Move it", "OvrC-300");
    l.see("Your Pro device stays in the house");
    l.see("Search the network once more");
    l.press("Look...");
    yes(&mut l, "Look", "");
    l.until("it was done", |l| l.find("Look...").is_empty());
}
/// What OvrC tells him afterwards is chosen in the program, and the takeover waits behind that window.
#[test]
fn notifications_are_chosen_from_the_job() {
    let mut l = Look::with(Start { newjob: false, ..IN }, |r| r.on("ovrc", "location_details", |_| Ok(json!({ "place": { "name": "Main House", "address1": "1 Trail", "notify": false, "country": "United States", "country_code": "US", "timezone": "America/Chicago" }, "missing": [] }))).on("ovrc", "customer_details", |_| Ok(json!({ "first": "Cedar" }))));
    l.tab("ovrc");
    l.see("Take over a system...");
    taken(&mut l);
    l.see("Notifications: OvrC does not tell you when something goes down here.");
    l.press("Change it...");
    l.see("Change the location");
    l.see("Tell me when something goes down here");
    l.not("What did not come over");
    l.press("Cancel");
    l.see("What did not come over");
}
/// OvrC's page says that the search moves devices when it offers no choice: then the temporary location is the house.
#[test]
fn a_search_that_took_the_gear_itself() {
    let more = json!({ "searched_at": 1, "moved": [{ "id": id(0x801), "name": "Rack Switch" }], "house": { "id": id(0x71), "name": "Temporary", "temporary": true, "customer": { "id": id(0x70), "name": "Takeover, Cedar House" } }, "tidy": { "device": true, "scan": false, "can_scan": true, "location": false, "customer": false } });
    let mut l = open(begun("moved", "The search put the gear into your temporary location.", more));
    go_on(&mut l);
    l.see("The name of the customer");
    assert!(l.find("Delete... the temporary location").is_empty(), "it is the house now");
    assert!(!off(&l, "Done"));
}

#[test]
fn both_questions_say_whose_house_it_is_and_a_no_sends_nothing() {
    let mut l = open(|r| r);
    ready(&mut l);
    let before = yeses(&mut l).len();
    l.press("Search the house...");
    l.see("Customer: Takeover, Cedar House.");
    l.see("We cannot undo this.");
    l.see("Is this the network of another customer of yours?");
    l.write("The word", "Takeover, Oak");
    assert!(off(&l, "Search the house"), "another name is no yes");
    l.press("Cancel");
    l.see("From here on it cannot be undone.");
    assert_eq!(yeses(&mut l).len(), before);
    l.press("Search the house...");
    yes(&mut l, "Search the house", "Takeover, Cedar House");
    l.see("Found so far");
    l.press("Look now");
    l.see("Which location do you take over?");
    assert!(off(&l, "Take it over..."), "first one has to be chosen");
    pick(&mut l, "Main House");
    l.press("Take it over...");
    for t in ["Your customer for now", "Takeover, Cedar House", "Location: Main House.", "14 found of 20", "We cannot undo this."] { l.see(t) }
    l.press("Cancel");
    l.see("Which location do you take over?");
    assert_eq!(yeses(&mut l).len(), before + 1);
}

#[test]
fn what_was_found_under_thirty_percent_cannot_be_chosen() {
    let mut l = open(|r| r);
    found(&mut l);
    l.see("Only 3 of 20 found.");
    l.see("switch more of its devices on");
    assert!(off(&l, "Guest House"));
    l.press("Show 14 devices of Main House");
    l.see("EX-1, 00:0F:FF:00:09:00");
    l.press("Something is missing. Search again...");
    l.see("Search this house?");
    // None is good enough: then the way on is another search.
    let low = json!({ "found": [made::found("Guest House", 3, 20)] });
    let mut l = open(begun("found", "Choose the location you take over.", low));
    go_on(&mut l);
    l.see("None of these can be taken over yet");
    assert!(l.find("Take it over...").is_empty());
    l.press("Search again...");
    l.see("Search this house?");
}

#[test]
fn the_search_goes_on_with_the_window_closed_and_after_a_restart() {
    let mut l = open(|r| r);
    searching(&mut l);
    l.see("This can take up to 20 minutes.");
    l.see("14 of 20 devices found (70%)");
    l.press("Close, go on later");
    l.see("Taking over Cedar House: The house is being searched.");
    go_on(&mut l);
    l.see("Which location do you take over?");
    // A new program knows nothing but what the engine tells.
    let mut l = open(begun("searching", "Looking through the house. This can take up to 20 minutes.", json!({ "searched_at": crate::house::now() - 7 * 60_000 - 5000, "running": true })));
    l.see("The house is being searched");
    assert_eq!(calls(&mut l, "takeover_state").last().unwrap(), &json!({ "job": "job-1" }), "it is followed without a click");
    go_on(&mut l);
    l.see("7 of up to 20 minutes.");
    assert!(l.find("Give this takeover up").is_empty(), "nothing is given up while it searches");
}

#[test]
fn a_search_that_finds_nothing_says_what_to_look_at() {
    let mut l = open(begun("nothing", "Nothing of another dealer found on this network.", json!({ "searched_at": 1 })));
    go_on(&mut l);
    l.see("Nothing was found");
    l.see("not in a guest network");
    l.press("Search again...");
    l.see("Search this house?");
    l.press("Cancel");
    // And out again: with the same questions as at the end.
    l.press("Give this takeover up");
    l.see("No house was taken over with it.");
    l.see("Giving it up does not bring them back.");
    l.press("Back");
    l.see("Nothing was found");
}

#[test]
fn the_house_was_asked_for_and_is_not_there_yet() {
    let more = |minutes: i64| json!({ "searched_at": 1, "finished_at": crate::house::now() - minutes * 60_000, "chosen": id(0x81), "found": [made::found("Guest House", 9, 20), made::found("Main House", 14, 20)] });
    let mut l = open(begun("finishing", "OvrC took it. The house is not on your list yet.", more(2)));
    go_on(&mut l);
    l.see("The house is not on your list yet.");
    assert!(l.find("Ask for it again...").is_empty() && l.find("Give this takeover up").is_empty());
    l.not("is yours");
    let mut l = open(begun("finishing", "OvrC took it. The house is not on your list yet.", more(12)));
    go_on(&mut l);
    l.see("It takes longer than it should.");
    l.press("Ask for it again...");
    l.see("Make this house yours?");
    assert_eq!(calls(&mut l, "takeover_finish").last().unwrap()["location"], json!(id(0x81)), "the one that was asked for, not the first of the list");
}

#[test]
fn a_temporary_customer_who_keeps_the_house_gets_his_real_name() {
    let house = |name: &str| json!({ "device": null, "house": { "id": id(0x81), "name": "Main House", "temporary": true, "customer": { "id": id(0x70), "name": name } }, "tidy": { "device": true, "scan": false, "location": false, "customer": false } });
    let mut l = open(begun("finished", "Main House is on your list.", house("Takeover, Cedar House")));
    go_on(&mut l);
    l.see("The name of the customer");
    assert!(l.find("Delete... the temporary customer").is_empty(), "he has the house now");
    assert!(off(&l, "Save his name..."));
    // It can be left, but not by accident.
    let mut m = open(begun("finished", "Main House is on your list.", { let mut h = house("Takeover, Cedar House"); h["tidy"]["location"] = json!(true); h }));
    go_on(&mut m);
    m.press("Done");
    m.see("The customer is still called \"Takeover, Cedar House\" on your list.");
    m.press("Cancel");
    m.see("The name of the customer");
    m.press("Done");
    m.press("Leave it like this");
    m.not("Tidy up");
    assert_eq!(calls(&mut m, "takeover_forget").len(), 1);
    l.write("First name", "Cedar");
    l.write("Last name", "Owner");
    l.write("Phone", "555-0100");
    l.press("Save his name...");
    assert_eq!(calls(&mut l, "customer_change"), vec![json!({ "customer": id(0x70), "first": "Cedar", "last": "Owner", "display": "Cedar Owner", "phone": "555-0100" })]);
    let mut l = open(begun("finished", "Main House is on your list.", house("Cedar Owner")));
    go_on(&mut l);
    l.see("The customer is called \"Cedar Owner\"");
    assert!(l.find("Save his name...").is_empty());
}

#[test]
fn a_no_of_ovrc_is_shown_in_its_words_and_nothing_goes_on() {
    let no = |r: Recording| r.on("ovrc", "takeover_start", |_| Err(AreaError::new(422, "refused", "OvrC did not start the search.").with_detail(json!({ "ovrc_says": "Made-up reason" }))));
    let mut l = open(no);
    ready(&mut l);
    l.press("Search the house...");
    l.see("OvrC did not start the search. OvrC says: \"Made-up reason\"");
    l.see("From here on it cannot be undone.");
    // Nobody knows whether it went out: it says so and does not send it again.
    let mut l = open(|r| r.on("ovrc", "answer", |a| if a["yes"] == true { Err(AreaError::new(504, "timeout", "x")) } else { Ok(json!({ "sent": false })) }));
    answers(&mut l, SITE);
    l.press("Begin");
    l.press("Next");
    l.write("Name of the house", "Cedar House");
    l.press("Make it...");
    yes(&mut l, "Make it", "");
    l.see("It may have been sent all the same.");
    assert_eq!(yeses(&mut l).len(), 1);
}

#[test]
fn a_device_by_its_label() {
    let mut l = open(|r| r);
    placed(&mut l);
    l.see("1 other device in your inventory cannot do it");
    l.press("Another one: type its MAC address");
    let look = |l: &mut Look, mac: &str| { l.write("MAC address", mac); l.press("Look it up") };
    l.write("MAC address", "00:0F");
    assert!(off(&l, "Look it up"));
    for (mac, says) in [("00:0F:FF:00:00:99", "Look at the label again."), ("00:0F:FF:00:00:05", "It belongs to somebody else, so it cannot be used."), ("00:0F:FF:00:00:06", "This is no Pro device"), ("00:0F:FF:00:00:04", "Birch Corner. If it still works there, that house loses it.")] {
        look(&mut l, mac);
        l.see(says);
        assert_eq!(l.find("Use this device...").is_empty(), !mac.ends_with("04"), "{mac}");
    }
    // The button of a controller: it is watched for.
    look(&mut l, "00:0F:FF:00:00:03");
    l.see("The button was pressed.");
    assert_eq!(calls(&mut l, "hub_button")[0]["attempt"], "try-1");
    look(&mut l, "00:0F:FF:00:00:02");
    l.see("Show that it is yours, with the number on its label:");
    assert!(off(&l, "Use this device..."));
    l.write("Service tag or serial", "MADEUP-7");
    l.press("Use this device...");
    yes(&mut l, "Yes, use it", "");
    l.see("Now plug it in at the customer's house");
    let a = calls(&mut l, "hub_claim").pop().unwrap();
    assert_eq!((&a["mac"], &a["number"], &a["job"]), (&json!("00:0F:FF:00:00:02"), &json!("MADEUP-7"), &json!(made::JOB)));
}

#[test]
fn an_empty_location_of_his_own_does_too() {
    let mut l = open(|r| r);
    answers(&mut l, SITE);
    l.press("Begin");
    l.press("Next");
    l.press("I have an empty location for it already");
    l.see("Take a location with nothing in it.");
    l.write("Find one of your locations", "harbor");
    pick(&mut l, "Harbor Loft");
    l.see("Which Pro device do you bring?");
    assert_eq!(calls(&mut l, "takeover_use").len(), 1);
    assert!(calls(&mut l, "customer_new").is_empty());
}

#[test]
fn the_questions_lead_to_one_road_and_back_again() {
    // Without Control4 nobody asks about a Control4 login.
    let mut l = open(|r| r);
    answers(&mut l, &["No, another dealer has it", "Same owner", "No Control4"]);
    l.see("You do it at the house");
    l.see("Taking it over cannot be undone from here.");
    for p in ["Is there a Control4 controller?", "Is the owner still the same?", "Is this system already on your OvrC list?"] { l.press("Back"); l.see(p) }
    // It is his and nothing changed: nothing to do.
    l.press("I'm not sure. Look for it");
    l.write("Find one of your locations", "lake main");
    l.press("Lake House, Main House");
    l.press("Same owner");
    l.press("Yes, Control4");
    l.see("There is nothing to take over");
    assert!(l.find("Begin").is_empty());
    l.press("Look what Control4 still wants");
    l.see("Control4 wants nothing more for this location.");
    l.key(egui::Key::Escape);
    // A new owner and another dealer: first the house, then the account.
    answers(&mut l, &["No, another dealer has it", "New owner", "Yes, Control4"]);
    l.see("After that come the steps for the new owner.");
    assert!(yeses(&mut l).is_empty() && calls(&mut l, "customer_new").is_empty(), "questions change nothing");
}

#[test]
fn from_anywhere_the_customer_gets_the_steps() {
    let mut l = open(|r| r);
    answers(&mut l, &["No, another dealer has it", "Same owner", "Yes, Control4", "He chooses you in his Control4 app"]);
    l.see("The customer chooses you");
    l.press("Begin");
    l.see("customer.control4.com");
    assert!(off(&l, "Copy the steps"));
    l.write("Your company in OvrC", "Example Sound & Light");
    l.see("Type this name exactly as it stands here: Example Sound & Light");
    l.press("Copy the steps");
    l.press("Next: who chose you");
    l.see("Nobody yet.");
}

#[test]
fn who_chose_him_stands_above_the_customers() {
    let mut l = with(BUSY, |r| r);
    l.see("Chose you as dealer (2)");
    l.see("Ann Sample");
    l.press("Accept... Ann Sample");
    l.see("You become the dealer for Main House.");
    l.press("Accept...");
    l.see("Accept Ann Sample as the new customer \"Ann Sample\"?");
    yes(&mut l, "Yes, accept", "");
    l.see("You are the dealer of Ann Sample");
    assert_eq!(calls(&mut l, "pending_accept")[0], json!({ "who": "made-up-1", "first": "Ann", "last": "Sample", "display": "Ann Sample", "notify": false }));
    l.key(egui::Key::Escape);
    l.see("Chose you as dealer (1)");
    // Into a customer that is there already.
    l.press("Accept... Ben Example");
    l.press("One I have already");
    assert!(off(&l, "Accept..."));
    l.write("Search by name", "maple");
    pick(&mut l, "Maple Lane");
    l.press("Accept...");
    yes(&mut l, "Yes, accept", "");
    l.until("into the customer", |l| calls(l, "pending_accept").len() == 2);
    assert_eq!(calls(&mut l, "pending_accept")[1], json!({ "who": "made-up-2", "customer": id(2) }));
    l.not("Chose you as dealer");
}

#[test]
fn a_no_to_a_customer_says_that_he_gets_a_mail() {
    let mut l = with(BUSY, |r| r);
    l.press("Decline... Ben Example");
    l.see("He gets a mail that he has to choose another dealer.");
    l.see("You can't take that back.");
    l.press("Cancel");
    l.see("Chose you as dealer (2)");
    assert!(yeses(&mut l).is_empty());
    l.press("Decline... Ben Example");
    yes(&mut l, "Decline", "Ben Example");
    l.see("Chose you as dealer (1)");
}

/// To the step "Move the gear".
fn new_owner(l: &mut Look) {
    answers(l, &["Yes, it is on my list"]);
    l.write("Find one of your locations", "maple");
    pick(l, "Maple Lane");
    l.press("New owner");
    l.press("Yes, Control4");
    l.press("Begin");
    l.see("It never clears the project.");
    l.press("Next");
}
fn made_new(l: &mut Look) {
    l.press("Take it off the account... Maple Controller");
    yes(l, "Take it off", "Maple Controller");
    l.see("It is not registered.");
    l.press("Next");
    for (f, t) in [("First name", "Ann"), ("Last name", "Sample"), ("Name of the location", "Main House"), ("City", "Exampleton"), ("Postal code", "00000")] { l.write(f, t) }
    assert!(off(l, "Make the customer..."), "without the place on the map nothing can be registered");
    l.write("Place on the map", "41.881, -87.623");
    l.press("Make the customer...");
    yes(l, "Make it", "");
    l.see("The new customer and his location are there.");
    l.press("Next");
}
#[test]
fn a_new_homeowner() {
    let mut l = open(|r| r);
    new_owner(&mut l);
    assert!(off(&l, "Next"), "first the controller has to be off the account");
    made_new(&mut l);
    let a = calls(&mut l, "customer_new").pop().unwrap();
    assert_eq!((&a["temporary"], &a["place"]["lat"]), (&json!(false), &json!(41.881)));
    // One after the other, and the next question comes by itself.
    l.see("Still to move:");
    l.press("Move Maple Controller...");
    // The yes to one brings the question for the next.
    for n in ["Maple Controller", "Den Controller", "Hall Access Point"] { l.see(&format!("Move \"{n}\" from Maple Lane to Ann Sample, Main House?")); yes(&mut l, "Move it", n) }
    l.see("All devices are moved.");
    assert_eq!(calls(&mut l, "device_move")[0]["location"], id(made::NEW.1));
    l.press("Next");
    l.press("Delete the old location...");
    yes(&mut l, "Delete", "Maple Lane");
    l.see("The old location is deleted.");
    let before = calls(&mut l, "devices").iter().filter(|a| a["location"] == id(0x21)).count();
    l.press("Look...");
    yes(&mut l, "Look", "");
    l.see("The hub looked over the network.");
    assert_eq!(calls(&mut l, "devices").iter().filter(|a| a["location"] == id(0x21)).count(), before, "nobody asks for the devices of a location that is gone");
    l.press("Next");
    l.see("The programming stays on the controller.");
    l.press("Register...");
    yes(&mut l, "Register", "");
    l.see("is registered.");
    l.press("Next");
    assert_eq!(l.find("His email address")[0].value, "ann@example.com", "nobody types it twice");
    l.press("Send the invitation...");
    l.see("Send the invitation for Ann Sample, Main House to ann@example.com?");
    yes(&mut l, "Send it", "");
    l.see("He is invited and has not answered.");
    l.press("Withdraw the invitation...");
    yes(&mut l, "Withdraw it", "");
    l.see("Not handed over yet.");
    l.press("Done");
    l.not("A house gets a new owner, and that is not done yet.");
}
#[test]
fn a_device_that_does_not_go_stops_it_and_it_can_be_gone_on_with() {
    let mut l = open(|r| r.on("ovrc", "device_move", |_| Err(AreaError::new(409, "still_registered", "The controller is still registered."))));
    new_owner(&mut l);
    made_new(&mut l);
    l.press("Move Maple Controller...");
    l.see("It stopped at \"Maple Controller\".");
    l.see("The controller is still registered.");
    assert!(l.find("Next").is_empty(), "there is no way around it");
    l.press("Close, go on later");
    l.see("A house gets a new owner, and that is not done yet.");
    l.press("Go on with the new homeowner");
    l.see("Move the gear to Ann Sample, Main House");
}

#[test]
fn a_location_says_that_something_is_to_do_at_control4() {
    let mut l = with(BUSY, |r| r);
    l.see("Control4 still has another dealer for it.");
    l.press("Put it right...");
    yes(&mut l, "Put it right", "RESOLVE");
    l.not("Something is to do at Control4 for this location");
    // Another dealer has the whole system: the job begins with what is known.
    let mut l = open(|r| r.on("ovrc", "account_needs", |a| Ok(json!({ "at": 1, "location": { "id": a["location"] }, "needs": if a["location"] == id(0x11) { json!([made::need("TAKEOVER", "It belongs to another dealer.", "takeover_advice")]) } else { json!([]) }, "tied": null, "tied_says": "", "says": "" }))));
    l.see("Control4 says this system belongs to another dealer.");
    l.press("Take it over...");
    l.see("Is the owner still the same?");
}

#[test]
fn what_control4_wants_for_all() {
    let mut l = open(|r| r);
    answers(&mut l, &["Look what Control4 still wants for my customers"]);
    l.see("Something is still to do for 2 of 9 Control4 accounts.");
    l.press("Put it right...");
    l.see("Put this right at Control4?");
    assert_eq!(calls(&mut l, "account_resolve"), vec![json!({ "location": id(0x11), "type": "DEALER_OF_RECORD_CHANGE" })], "by the location where there is one");
    l.press("Cancel");
    l.press("Take it over...");
    l.see("Is the owner still the same?");
}

#[test]
fn single_devices_are_shown_and_not_moved() {
    let mut l = open(|r| r);
    answers(&mut l, &["Only one or two devices belong to somebody else"]);
    l.write("Find one of your locations", "maple");
    pick(&mut l, "Maple Lane");
    l.see("does not move them yet");
    l.see("AN-310");
}

#[test]
fn an_ai_can_ask_and_only_a_person_answers() {
    let q = json!({ "ask": "ai-1", "op": "takeover_finish", "name": "Main House", "says": "Make Main House yours? We cannot undo this.", "warnings": [], "type": "Main House" });
    let mut l = open(move |r| r.on("ovrc", "status", move |_| Ok(ovrc::status_of(true, json!({ "questions": [q] })))));
    l.press("Answer...");
    l.see("An AI asked for this. Only you can answer.");
    assert!(off(&l, "Take it over"));
    l.press("Cancel");
    l.until("the no is told", |l| calls(l, "answer") == vec![json!({ "ask": "ai-1", "yes": false })]);
}

#[test]
fn signed_out_in_the_middle_nothing_is_sent_twice() {
    let mut l = open(|r| r.on("ovrc", "takeover_ready", |_| Err(AreaError::new(401, "not_signed_in", "Sign in to OvrC first."))));
    answers(&mut l, SITE);
    l.press("Begin");
    l.see("Password");
    assert!(yeses(&mut l).is_empty());
}

#[test]
fn another_window_can_open_it() {
    let mut l = open(|r| r);
    l.t.world().outbox.push(Msg::Other { to: "ovrc", what: "takeover", data: Value::Null });
    l.settle();
    l.see("Is this system already on your OvrC list?");
}

/// The controller has a project: a new account is not made for it, so the way on is the tab.
#[test]
fn where_no_new_account_can_be_made_the_tab_takes_over() {
    let mut l = open(|r| r.on("ovrc", "register_new", |a| Err(if a["another"] == true { AreaError::new(409, "only_empty", "There is a project on this controller. Nothing was sent.") } else { AreaError::new(409, "account_there", "There is a free account with this name. Nothing was sent.") })));
    new_owner(&mut l);
    made_new(&mut l);
    l.press("Move Maple Controller...");
    for n in ["Maple Controller", "Den Controller", "Hall Access Point"] { l.see(&format!("Move \"{n}\"")); yes(&mut l, "Move it", n) }
    l.see("All devices are moved.");
    l.press("Next");
    l.press("Next");
    l.press("Register...");
    l.see("There is a free account with this name.");
    l.press("Make another account all the same...");
    l.see("There is a project on this controller.");
    l.press("Open the location");
    l.see("Ann Sample, Main House");
    l.see("A house gets a new owner, and that is not done yet.");
}

/// The start window knows which controller it is, and that another dealer has it: that is not asked again.
#[test]
fn a_takeover_that_another_page_begins_knows_what_stood_there() {
    let mut l = open(|r| r);
    l.t.world().outbox.push(Msg::Other { to: "ovrc", what: "takeover", data: json!({ "address": "192.0.2.77", "name": "Lake Cabin", "mac": "000FFF000000" }) });
    l.settle();
    l.see("Is the owner still the same?");
    l.see("This is about \"Lake Cabin\", the controller at 192.0.2.77, MAC address 00:0F:FF:00:00:00.");
    for t in ["Same owner", "At the house, with my hub"] { l.see(t); l.press(t) }
    l.see("You do it at the house");
    l.press("Begin");
    l.see("OvrC knows your Control4 certification.");
    l.press("Next");
    l.see("He will stand on your list as \"Takeover, Lake Cabin\".");
    // From the tab itself nothing is known, and it begins with the first question.
    l.press_nth("Close", 0);
    l.press("Take over a system...");
    l.see("Is this system already on your OvrC list?");
    l.not("Lake Cabin");
}
