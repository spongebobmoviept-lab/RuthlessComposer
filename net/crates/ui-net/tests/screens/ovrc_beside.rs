//! The same house in the project and in OvrC: what differs stands side by side, and one click takes it over. And the time zone, which must never be
//! another one than the address has. On made-up answers.
use super::{calls, menu, put};
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::id;
use area::record::Recording;
use area::{AreaError, Msg, Value, json};

const OPEN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: true, takeover: false };
/// What the rule of the engine says about the made-up addresses of this file.
fn rule(r: Recording) -> Recording {
    r.on("ovrc", "place_find", |a| {
        let zone = match (a["postal"].as_str().unwrap_or(""), a["state"].as_str().unwrap_or("")) { ("33556", _) | (_, "FL") => "America/New_York", (_, "IL") => "America/Chicago", ("83702", _) => "America/Boise", _ => "" };
        if zone.is_empty() { return Ok(json!({ "timezone": null, "sure": false, "from": null, "says": "Give the postal code." })) }
        let middle = a["postal"] == "33556" && a["lat"].is_null();
        Ok(json!({ "timezone": zone, "sure": true, "from": "postal", "says": "The middle of Odessa, FL 33556. The house itself is somewhere near it.", "lat": if middle { json!(28.142) } else { Value::Null }, "lng": if middle { json!(-82.59) } else { Value::Null }, "exact": false }))
    }).on("ovrc", "timezones", |_| Ok(json!({ "timezones": [{ "id": "America/Boise", "name": "Mountain", "offset": -7 }, { "id": "Pacific/Guam", "name": "Chamorro", "offset": 10 }] })))
}
fn fact(key: &str, name: &str, project: &str, ovrc: &str, same: Value) -> Value { json!({ "key": key, "name": name, "project": project, "ovrc": ovrc, "same": same }) }
fn house(facts: Value, owner: Value) -> Value { json!({ "signed_in": true, "project": true, "found": { "customer": id(1), "location": id(0x11), "device": id(0x101) }, "facts": facts, "owner": owner }) }
fn project() -> Value { json!({ "data": { "city_name": "Odessa", "zipcode": "33556", "country_code": "US", "timezone": "America/Boise", "latitude": "28.19", "longitude": "-82.59" }, "information": { "owner": { "name": "Ann Sample", "phone": "555-0177", "email": "ann@example.com", "address": "1 Example Way\nOdessa, FL" } } }) }
fn open(f: impl FnOnce(Recording) -> Recording) -> Look { let mut l = Look::with(OPEN, |r| f(rule(r).on("system", "project", |_| Ok(project())))); l.see("Front Gate"); l.tab("ovrc"); l.see("Maple Lane"); l }
fn settings(l: &mut Look) { l.press("This house"); l.page("Location Settings"); l.see("The open project and OvrC"); }

#[test]
fn what_differs_is_taken_over_with_one_click() {
    let mut l = open(|r| r.on("ovrc", "house", |_| Ok(house(json!([fact("city", "City", "Odessa", "Odessa", json!(true)), fact("postal", "ZIP code", "33556", "00000", json!(false)), fact("timezone", "Timezone", "America/New_York", "America/Chicago", json!(false)), fact("position", "Latitude and longitude", "28.19, -82.59", "", Value::Null)]), json!([]))))
        .on("system", "set_project", |a| Ok(json!({ "field": a["field"], "undo": [{ "op": "set_project", "args": { "field": a["field"], "value": "33556" } }] }))));
    settings(&mut l);
    l.see("They do not agree in 2 lines.");
    l.see("Eastern");
    // Into the project: at once, because it can be undone.
    l.press("Use OvrC's postal code");
    l.see("Done. The project has it now.");
    assert_eq!(l.t.calls("system", "set_project").pop().unwrap(), json!({ "field": "zipcode", "value": "00000" }));
    l.not("Use OvrC's postal code");
    l.see("They do not agree in one line.");
    // The time zone restarts the controller: a question first.
    l.press("Use OvrC's time zone");
    l.see("The controller restarts when its time zone changes.");
    assert_eq!(l.t.calls("system", "set_project").len(), 1);
    l.press("Change and restart");
    l.until("it went", |l| l.t.calls("system", "set_project").len() == 2);
    assert_eq!(l.t.calls("system", "set_project").pop().unwrap(), json!({ "field": "timezone", "value": "America/Chicago", "confirm": true }));
    // Into OvrC: by the engine's own question.
    l.press("Use the project's place on the map");
    l.see("Change it");
    assert_eq!(calls(&mut l, "location_change").pop().unwrap(), json!({ "location": id(0x11), "place": { "lat": 28.19, "lng": -82.59 } }));
}

#[test]
fn the_owner_stands_beside_the_customer() {
    let mut l = open(|r| r.on("ovrc", "house", |_| Ok(house(json!([]), json!([fact("name", "Name", "Ann Sample", "Lake House", json!(false)), fact("phone", "Phone", "", "555-0100", Value::Null), fact("email", "Email", "ann@example.com", "ann@example.com", json!(true))]))))
        .on("system", "set_information", |_| Ok(json!({ "undo": [] }))));
    l.press("This house");
    l.page("Location Settings");
    l.see("The owner in the open project");
    l.press("Use OvrC's phone");
    l.until("it went", |l| !l.t.calls("system", "set_information").is_empty());
    assert_eq!(l.t.calls("system", "set_information").pop().unwrap(), json!({ "tab": "owner", "field": "phone", "value": "555-0100" }));
    l.press("Use the project's name");
    l.see("Change it");
    assert_eq!(calls(&mut l, "customer_change").pop().unwrap(), json!({ "customer": id(1), "first": "Ann", "last": "Sample" }));
}

/// The address of the house was changed in OvrC: the project is not forgotten.
#[test]
fn after_a_change_the_project_is_asked_about() {
    let mut l = open(|r| r.on("ovrc", "house", |_| Ok(house(json!([fact("city", "City", "Odessa", "Sampleton", json!(false)), fact("timezone", "Timezone", "America/Chicago", "America/Chicago", json!(true))]), json!([])))).on("system", "set_project", |_| Ok(json!({ "undo": [] }))));
    l.press("This house");
    l.page("Location Settings");
    l.press("Change... the location");
    put(&mut l, "City", "Sampleton");
    l.press("Save...");
    l.press("Change it");
    l.see("Change the open project, too?");
    l.see("City: Odessa becomes Sampleton.");
    l.press("Change the project");
    l.until("it went", |l| !l.t.calls("system", "set_project").is_empty());
    assert_eq!(l.t.calls("system", "set_project").pop().unwrap(), json!({ "field": "city_name", "value": "Sampleton" }));
}

/// Boise has a zone of its own, which this window has no short name for. A Save must not make Eastern of it.
#[test]
fn a_time_zone_without_a_name_here_stays() {
    let mut l = open(|r| r.on("ovrc", "location_details", |a| Ok(json!({ "location": { "id": a["location"] }, "place": { "address1": "8 Birch Street", "city": "Boise", "state": "ID", "postal": "83702", "country": "United States", "country_code": "US", "timezone": "America/Boise", "lat": 43.6, "lng": -116.2 }, "missing": [] }))));
    menu(&mut l, "Birch Corner", "Change the location...");
    l.press("Time zone: America/Boise. Change...");
    l.press("Save...");
    l.see("Change it");
    assert_eq!(calls(&mut l, "location_change").pop().unwrap()["place"]["timezone"], "America/Boise");
    // Another town: it says so before anybody saves the old zone.
    l.press("Back to the form");
    put(&mut l, "Postal code", "33556");
    l.see("This address is in the time zone Eastern, and America/Boise is chosen.");
    l.press("Use Eastern");
    l.press("Save...");
    l.until("it was asked again", |l| calls(l, "location_change").len() == 2);
    assert_eq!(calls(&mut l, "location_change").pop().unwrap()["place"]["timezone"], "America/New_York");
}

#[test]
fn a_new_customer_out_of_the_project() {
    let mut l = open(|r| r);
    l.press("New customer...");
    l.see("The open project belongs to another house: OvrC has it as Lake House, Main House.");
    l.press("Take it from the open project");
    l.until("it is there", |l| l.find("Phone").first().is_some_and(|t| t.value == "555-0177"));
    for (f, v) in [("First name", "Ann"), ("Last name", "Sample"), ("Email", "ann@example.com"), ("Street and number", "1 Example Way"), ("Postal code", "33556")] { assert_eq!(l.find(f)[0].value, v, "{f}") }
    l.press("Make the customer...");
    l.until("it was asked", |l| !calls(l, "customer_new").is_empty());
    let a = calls(&mut l, "customer_new").pop().unwrap();
    // The zone of the project, which is Boise, and not the first one of the country.
    assert_eq!((&a["place"]["timezone"], &a["place"]["lat"]), (&json!("America/Boise"), &json!(28.19)));
}

/// The zone follows the postal code also where the state alone would be wrong or was written out, and the map can wait.
#[test]
fn the_address_decides_the_time_zone_and_the_place() {
    let mut l = open(|r| r);
    menu(&mut l, "Birch Corner", "New location...");
    for (f, t) in [("Name of the location", "Beach House"), ("Street and number", "2 Sand Road"), ("City", "Odessa"), ("State", "Florida"), ("Postal code", "33556")] { put(&mut l, f, t) }
    l.reach("Use the middle of the town for now", 0);
    l.press("Use the middle of the town for now");
    l.see("This is the middle of the postal code or the town, not the house.");
    l.press("Make the location...");
    l.until("it was asked", |l| !calls(l, "location_new").is_empty());
    let p = calls(&mut l, "location_new").pop().unwrap()["place"].clone();
    assert_eq!((&p["timezone"], &p["lat"]), (&json!("America/New_York"), &json!(28.142)));
}

#[test]
fn a_project_that_does_not_answer_says_so() {
    let mut l = open(|r| r.on("system", "set_project", |_| Err(AreaError::new(409, "not_confirmed", "The controller kept the old one."))).on("ovrc", "house", |_| Ok(house(json!([fact("city", "City", "Odessa", "Sampleton", json!(false))]), json!([])))));
    settings(&mut l);
    l.press("Use OvrC's city");
    l.see("The project did not take this: change city of the project to Sampleton. The controller kept the old one.");
}

/// Tools > Account Services > "Open OvrC" with a controller OvrC did not tell about yet: it looks by itself, and goes on when it is found.
#[test]
fn the_house_is_looked_for_by_itself() {
    let look = |found: bool| move |r: Recording| r.on("ovrc", "this_house", move |a| { let n = if a["look"] == true { 5 } else { 0 }; Ok(json!({ "controller": { "mac": "000FFF000001", "name": "EA-5" }, "project": true, "found": if found && n > 0 { json!({ "customer": id(1), "location": id(0x12), "device": id(0x121) }) } else { Value::Null }, "several": [], "looked": n, "of": 5 })) });
    let wish = |l: &mut Look, what: &'static str| l.t.world().outbox.push(Msg::Other { to: "ovrc", what, data: Value::Null });
    let mut l = open(look(true));
    assert!(calls(&mut l, "this_house").iter().all(|a| a["look"] != true), "nobody wanted it yet");
    wish(&mut l, "control");
    l.see("Lake House, Boat House");
    // It is in no location: the window that puts it in opens, and the way there stands on the page, too.
    let mut l = open(look(false));
    wish(&mut l, "register");
    l.see("Take it from the open project");
    assert_eq!(calls(&mut l, "this_house").iter().filter(|a| a["look"] == true).count(), 1, "once is enough");
    l.t.key(egui::Key::Escape);
    l.see("OvrC does not have the controller you are connected to.");
    l.see("Add it to OvrC...");
}

/// The switch of OvrC, of the scan and of the project is one device: its MAC address says so, and one click leads there.
#[test]
fn a_device_is_shown_in_the_project_and_in_the_network() {
    let mut l = Look::sized(OPEN, 1700.0, 900.0, rule);
    l.see("Front Gate");
    l.tab("ovrc");
    l.see("Rack Switch");
    l.see("Equipment Rack › Network Switch");
    l.press("Rack Switch");
    l.press("Show in System Design");
    assert!(l.t.world().sent.iter().any(|m| matches!(m, Msg::OpenItem { area: "system", id: 105 })));
    l.press("Show in Network");
    assert!(l.t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "net", what: "device", data } if data["address"] == "10.77.0.2")));
}

const TAKE: Start = Start { newjob: false, takeover: true, ..OPEN };
/// OvrC says itself how it writes the name of his company. One he typed before is not thrown away, and the difference is shown.
#[test]
fn the_company_name_is_the_one_ovrc_has() {
    let ready = |r: Recording| r.on("ovrc", "takeover_ready", |_| Ok(json!({ "company": true, "company_name": "Example Sound & Light LLC", "certified": true, "certified_says": "" })));
    let mut l = Look::with(TAKE, ready);
    l.see("Front Gate");
    l.tab("ovrc");
    for t in ["Take over a system...", "No, another dealer has it", "Same owner", "Yes, Control4", "He chooses you in his Control4 app", "Begin"] { l.press(t) }
    l.see("Type this name exactly as it stands here: Example Sound & Light LLC");
    assert!(!l.find("Copy the steps")[0].off);
    l.write("Your company in OvrC", "Example Sound");
    l.see("OvrC writes it another way: Example Sound & Light LLC");
    l.press("Use OvrC's");
    l.see("Type this name exactly as it stands here: Example Sound & Light LLC");
}
/// The new owner lives in the same house: nobody types its address again.
#[test]
fn a_new_owner_has_the_address_of_the_house() {
    let old = |r: Recording| rule(r).on("ovrc", "location_details", |a| Ok(json!({ "location": { "id": a["location"] }, "place": { "address1": "3 Maple Lane", "city": "Exampleton", "state": "IL", "postal": "00000", "country": "United States", "country_code": "US", "timezone": "America/Chicago", "lat": 41.88, "lng": -87.63 }, "missing": [], "whole": true })));
    let mut l = Look::with(TAKE, old);
    l.see("Front Gate");
    l.tab("ovrc");
    for t in ["Take over a system...", "Yes, it is on my list"] { l.press(t) }
    l.write("Find one of your locations", "maple");
    l.settle();
    // The one in the window, not the one in the list behind it.
    let hit = l.things().into_iter().filter(|t| t.role == egui::accesskit::Role::RadioButton || t.role == egui::accesskit::Role::Button).find(|t| t.name.starts_with("Maple Lane")).unwrap_or_else(|| panic!("{:?}", l.words()));
    l.hit(&hit, egui::PointerButton::Primary);
    for t in ["New owner", "Yes, Control4", "Begin", "Next", "Take it off the account... Maple Controller"] { l.press(t) }
    l.write("The word", "Maple Controller");
    l.press("Take it off");
    l.see("It is not registered.");
    l.press("Next");
    l.see("The address stands here already");
    assert_eq!((l.find("City")[0].value.as_str(), l.find("Postal code")[0].value.as_str()), ("Exampleton", "00000"));
}
