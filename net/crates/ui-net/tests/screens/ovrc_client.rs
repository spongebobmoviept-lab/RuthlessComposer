//! The part "Client Services": the app of the customer, his buttons, the plan, the links and the lights. The real engine is behind it.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::id;
use crate::house::ovrc::real::Real;
use area::{Value, json};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
fn start() -> (Real, Look) {
    let real = Real::new();
    let mut l = Look::sized(IN, 1500.0, 1800.0, |r| real.behind(r));
    l.see("Front Gate");
    l.tab("ovrc");
    l.see("Rack Switch");
    l.page("Client Services");
    l.see("1 person of this customer has the OvrC app.");
    (real, l)
}
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }

#[test]
fn somebody_is_invited_and_nobody_by_a_slip() {
    let (real, mut l) = start();
    let n = real.stand.changes().len();
    l.press("Invite somebody...");
    l.write("His email", "new@example.invalid");
    l.press("He sees all locations");
    assert!(l.find("Save...")[0].off, "he would see nothing");
    // The other one is in the list of customers.
    l.press_nth("Boat House", 1);
    l.press("Save...");
    l.until("the question", |l| !l.find("Send the mail").is_empty());
    assert!(l.find("Send the mail")[0].off && real.stand.changes().len() == n, "the address has to be typed once more");
    // Back, and what was filled in is still there.
    l.press("Back to the form");
    l.press("Save...");
    l.write("The address", "new@example.invalid");
    l.press("Send the mail");
    l.see("He is invited.");
    assert_eq!(real.last().1["locationsAccess"], json!({ "allLocations": false, "locations": [id(0x12)] }));
    l.see("new@example.invalid");
}

#[test]
fn somebody_with_the_app_is_closed_and_put_out() {
    let (real, mut l) = start();
    l.press("Close it for now Reed Lake...");
    l.press("Change it");
    l.wait(30, "closed", |_| real.last().1["status"] == "DISABLED");
    l.press("Take it away Reed Lake...");
    l.write("The name", "Reed Lake");
    l.press("Take it away");
    l.see("Nobody of this customer has the OvrC app yet.");
}

#[test]
fn a_button_for_the_customer() {
    let (real, mut l) = start();
    l.press("Buttons");
    l.see("TV is stuck");
    l.press("New button...");
    l.write("Name", "Network");
    assert!(l.find("Save...")[0].off);
    let device = calls(&mut l, "client_page").len();
    assert_eq!(device, 1, "read once");
    l.take("Device of step 1", "Rack WattBox");
    l.until("what it does", |l| !l.find("What step 1 does").is_empty());
    if !l.find("Outlets of step 1").is_empty() { l.write("Outlets of step 1", "1") }
    l.press("Save...");
    l.press("Make it");
    l.see("Change Network...");
    let b = calls(&mut l, "button_new").pop().unwrap();
    assert_eq!((&b["name"], b["steps"].as_array().unwrap().len()), (&json!("Network"), 1));
    // Its own steps come back as they were.
    l.press("Change TV is stuck...");
    assert!(l.find("Save...")[0].off, "nothing is different yet");
    l.write("Name", "TV");
    l.press("Save...");
    l.press("Change it");
    l.wait(30, "it is changed", |_| real.last().1["name"] == "TV");
    l.press("Delete TV...");
    l.write("The name", "TV");
    l.press("Delete");
    l.wait(30, "it is gone", |l| l.find("Change TV...").is_empty());
    l.press("Press it now Network...");
    l.press("Press it");
    l.wait(30, "it is pressed", |l| calls(l, "button_run").len() == 1);
}

#[test]
fn the_plan_says_that_it_can_cost_money() {
    let (real, mut l) = start();
    l.press("Plan");
    l.press("Move to a newer plan...");
    l.see("It can cost the customer or you money");
    l.take("Already ticked", "Premium");
    l.press("Save...");
    let n = real.stand.changes().len();
    l.until("the question", |l| !l.find("The name").is_empty());
    assert!(l.find("Send it")[0].off && real.stand.changes().len() == n);
    l.write("The name", "Main House");
    l.press("Send it");
    l.wait(30, "it went out", |_| real.last().1["preselectedSubscription"] == "C4-ASSIST-PREMIUM");
}

#[test]
fn a_link_is_kept_with_the_house() {
    let (_real, mut l) = start();
    l.press("Links");
    l.see("Rack drawing");
    l.press("New link...");
    l.write("Name", "Photos");
    l.write("Address of the link", "https://made-up.example.invalid/photos");
    l.press("Save...");
    l.press("Keep it");
    l.see("Open Photos");
    l.press("Open Photos");
    assert_eq!(l.opened.last().map(String::as_str), Some("https://made-up.example.invalid/photos"));
    l.press("Delete Photos...");
    l.write("The name", "Photos");
    l.press("Delete");
    l.wait(30, "it is gone", |l| l.find("Open Photos").is_empty());
    l.press("Lights");
    l.see("Light bulbs that OvrC knows here");
}

#[test]
fn the_page_of_a_customer_leads_there_and_it_fits() {
    let (_real, mut l) = start();
    l.size(1008.0, 640.0);
    for p in ["Buttons", "Plan", "Links", "Lights", "His app"] { l.press(p); l.wait(30, p, |l| !l.words().iter().any(|w| w.ends_with("..."))|| !l.has("Reading the")); super::fits(&l, p) }
    l.press("Lake House");
    l.press("His app and its buttons");
    l.see("With the OvrC app the customer sees");
}
