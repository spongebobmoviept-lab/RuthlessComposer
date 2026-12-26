//! Account Services against a made-up engine: the shapes of `account.rs` in the area `tools`, invented names.
use area::record::Recording;
use area::testing::Bench;
use area::{AreaError, AreaResult, LiveEvent, Msg, Value, json};
use std::sync::{Arc, Mutex};

const NAME: &str = "control4_ea1_example";
const CODE: &str = "0123456789";
const CODE_WINDOW: &str = "Register with a code (Manual Registration)";

/// The engine, as far as the window sees it.
struct Engine { state: Value, questions: Vec<Value>, ask: Option<AreaError>, answer: Option<AreaResult>, n: usize, adds: bool }
type Shared = Arc<Mutex<Engine>>;

fn state(registered: &str) -> Value {
    let (yes, no) = (registered == "yes", registered == "no");
    let mut why = json!({});
    if yes { why["register"] = json!("It is registered already. Unregister it first.") }
    if no { for k in ["check_in", "unregister"] { why[k] = json!("It is not registered.") } }
    if !yes && !no { for k in ["register", "check_in", "unregister"] { why[k] = json!("The controller did not say how it stands. Press Look Again.") } }
    json!({ "controller": NAME, "project": "Lake House", "os": "3.4.2", "virtual": false, "route": "local", "look_only": false, "agent": true, "answered": true,
        "registered": registered, "servers": if yes { "yes" } else { "no" }, "remote_access": yes.then_some(true), "services": [], "service_connections": null,
        "said": if yes { "Connected" } else { "Disconnected" }, "read_at_ms": 1_766_500_000_000u64, "can": { "register": no, "check_in": yes, "unregister": yes }, "why_not": why, "running": null, "note": "", "code_worked_before": false })
}
fn question(n: usize, what: &str) -> Value { json!({ "ask": format!("word-{n}"), "do": what, "controller": NAME, "project": "Lake House", "type": (what == "unregister").then_some(NAME) }) }

fn start(first: Value) -> (Bench, Shared) {
    let e: Shared = Arc::new(Mutex::new(Engine { state: first, questions: vec![], ask: None, answer: None, n: 0, adds: false }));
    let (a, b, c, d, g) = (e.clone(), e.clone(), e.clone(), e.clone(), e.clone());
    let rec = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        .on("ovrc", "house", |_| Ok(json!({ "signed_in": true, "found": { "customer": "c", "location": "l1", "device": "d1", "names": { "customer": "Lake Family", "location": "Lake House" } } })))
        .on("ovrc", "controllers", |_| Ok(json!({ "controllers": [{ "id": "d1", "this_one": true, "registered": { "is": true }, "believes": { "is": true } }] })))
        .on("ovrc", "controller", |_| Ok(json!({ "id": "d1", "registration": { "account_name": "lake@example.com" } })))
        .on("tools", "account_state", move |_| Ok(a.lock().unwrap().state.clone()))
        .on("agents", "agent_add", move |_| if g.lock().unwrap().adds { Ok(json!({ "id": 100117 })) } else { Err(AreaError::new(409, "not_confirmed", "The agent was not added.")) })
        .on("tools", "account_questions", move |_| Ok(json!({ "questions": b.lock().unwrap().questions })))
        .on("tools", "account_ask", move |v| {
            let mut e = c.lock().unwrap();
            if let Some(no) = &e.ask { return Err(no.clone()) }
            let what = v["do"].as_str().unwrap().to_string();
            if !e.questions.iter().any(|q| q["do"] == what) { e.n += 1; let q = question(e.n, &what); e.questions.push(q) }
            Ok(json!({ "asked": true, "sent": false, "do": what, "says": "Nothing was sent. A person has to answer in Tools > Account Services." }))
        })
        .on("tools", "account_answer", move |v| {
            let mut e = d.lock().unwrap();
            let r = if v["yes"] == true { e.answer.clone().expect("a yes was not expected") } else { Ok(json!({ "sent": false, "says": "Nothing was sent." })) };
            // Good once, except when nothing was sent.
            if r.is_ok() { e.questions.retain(|q| q["ask"] != v["ask"]); }
            if let Ok(a) = &r && a["state"].is_object() { e.state = a["state"].clone() }
            r
        });
    let mut t = Bench::sized(ui_tools::module(), rec, 1280.0, 900.0);
    t.settle();
    t.click("Account Services");
    (t, e)
}
fn done(what: &str, outcome: &str, says: &str, after: &str) -> Option<AreaResult> { Some(Ok(json!({ "sent": true, "do": what, "outcome": outcome, "said": "", "says": says, "state": state(after) }))) }
/// All the ways a text can be on the screen.
fn has(t: &Bench, part: &str) -> bool { use egui_kittest::kittest::NodeT; t.h.root().children_recursive().any(|n| { let n = n.accesskit_node(); n.label().is_some_and(|l| l.contains(part)) || n.value().is_some_and(|v| v.contains(part)) }) }
fn yeses(t: &mut Bench) -> Vec<Value> { t.calls("tools", "account_answer").into_iter().filter(|a| a["yes"] == true).collect() }
fn nos(t: &mut Bench) -> Vec<Value> { t.calls("tools", "account_answer").into_iter().filter(|a| a["yes"] == false).collect() }
/// An AI puts a question while the page stands there.
fn ai(t: &mut Bench, e: &Shared, what: &str) {
    { let mut e = e.lock().unwrap(); e.n += 1; let q = question(e.n, what); e.questions.push(q) }
    t.world().ops.put(LiveEvent { kind: "event", name: "tools.account".into(), data: json!({ "do": what, "stage": "question" }) });
    t.settle();
}
fn type_code(t: &mut Bench, code: &str) { t.click("Register with a code..."); t.fill("Registration code", code) }

#[test]
fn it_says_how_the_controller_stands_and_what_fits() {
    let (mut t, _) = start(state("no"));
    for s in [NAME, "Lake House", "3.4.2", "Registered", "No", "Not connected, because it is not registered yet", "Has the customer given you a 10-digit code? Use it here.", "No code? This is the way for a new system or a new customer.", "Check In and Unregister are for a controller that is registered. This one is not."] { assert!(t.sees(s), "{s}: {:?}", t.names()) }
    assert!(!t.sees("Remote access"));
    assert!(has(&t, "Swapping a controller? Unregister the old one first"));
    // Opening it only reads.
    assert!(!t.asked("tools", "account_ask") && !t.asked("tools", "account_answer"));
    t.click("Check In...");
    t.click("Unregister...");
    assert!(!t.asked("tools", "account_ask"), "what does not fit cannot be pressed");
    t.click("Register through OvrC...");
    assert!(t.world().sent.contains(&Msg::Run("ovrc.account_services".into())));

    let (mut t, _) = start(state("yes"));
    for s in ["Yes", "Connected", "Remote access", "On", "The controller does not say how it was registered. If OvrC did it, unregister it in OvrC, not here.", "Open OvrC...", "It is registered already. To use a new code, unregister it first."] { assert!(t.sees(s), "{s}") }
    assert!(has(&t, "In the controller's words: \"Connected\", read at "));
    t.click("Register with a code...");
    assert!(!t.asked("tools", "account_ask"));

    let mut s = state("yes");
    (s["servers"], s["said"], s["service_connections"], s["remote_access"]) = (json!("no"), json!("No response to check-in request."), json!(false), json!(false));
    let (t, _) = start(s);
    for s in ["It is registered but does not reach Control4's servers. Check the internet at the house, then press Check In.", "Not listed", "Not allowed"] { assert!(t.sees(s), "{s}") }

    // On a controller that was never registered this row would only look like something to repair.
    let mut s = state("no");
    s["service_connections"] = json!(true);
    assert!(!start(s).0.sees("Service connections"));

    let mut s = state("no");
    s["os"] = json!("3.2.1");
    let (t, _) = start(s);
    assert!(t.sees("Use the code. We have not tried it on this version of the controller.") && t.sees("Registering through OvrC needs OS 3.4.2 or newer."));
}
#[test]
fn a_state_nobody_knows_is_not_made_up() {
    let (mut t, _) = start(state("unknown"));
    assert!(t.sees("Not known") && t.sees("The controller did not say how it stands. Press Look Again.") && !t.sees("Yes") && !t.sees("No"));
    for b in ["Register with a code...", "Check In...", "Unregister..."] { t.click(b) }
    assert!(!t.asked("tools", "account_ask"));

    let mut s = state("unknown");
    (s["answered"], s["note"], s["read_at_ms"]) = (json!(false), json!("The controller did not answer. Nothing was changed."), Value::Null);
    let (mut t, e) = start(s);
    assert!(t.sees("The controller did not answer. Nothing was changed."));
    e.lock().unwrap().state = state("yes");
    t.click("Look Again");
    assert!(t.sees("Yes") && !t.sees("The controller did not answer. Nothing was changed."));
}
#[test]
fn without_the_agent_one_button_adds_it() {
    let mut s = state("unknown");
    (s["agent"], s["answered"], s["note"]) = (json!(false), json!(false), json!("This project has no Remote Access agent, so the controller cannot be registered from here."));
    let (mut t, e) = start(s.clone());
    assert!(t.sees("This project has no Remote Access agent, so the controller cannot be registered from here."));
    assert!(!t.sees("Register with a code...") && !t.sees("Unregister..."));
    // It did not work: the reason stands there, and the button too.
    t.click("Add Remote Access");
    assert!(t.sees("The agent was not added.") && t.sees("Add Remote Access"));
    e.lock().unwrap().state = state("no");
    e.lock().unwrap().adds = true;
    t.click("Add Remote Access");
    assert_eq!(t.calls("agents", "agent_add").last(), Some(&json!({ "name": "Remote Access", "file": "control4_agent_remoteaccess.c4i" })));
    assert!(t.sees("Register with a code...") && !t.sees("Add Remote Access"), "{:?}", t.names());

    s["look_only"] = json!(true);
    let (mut t, _) = start(s);
    t.click("Add Remote Access");
    assert!(!t.asked("agents", "agent_add"));
}
#[test]
fn nothing_is_offered_on_a_look_only_system_or_far_away() {
    let mut s = state("yes");
    s["look_only"] = json!(true);
    let (mut t, e) = start(s);
    assert!(has(&t, "This system is marked Look Only, so nothing can be changed here."));
    ai(&mut t, &e, "unregister");
    for b in ["Register with a code...", "Check In...", "Unregister...", "Look at It"] { t.click(b) }
    assert!(!t.asked("tools", "account_ask") && !t.sees("Unregister this controller?"));

    let mut s = state("yes");
    s["route"] = json!("remote");
    for k in ["register", "check_in", "unregister"] { s["can"][k] = json!(false); s["why_not"][k] = json!("You are connected as a Remote System. Do this on the house's own network.") }
    let (mut t, _) = start(s);
    assert!(t.sees("You are connected as a Remote System. Do this on the house's own network."));
    t.click("Unregister...");
    assert!(!t.asked("tools", "account_ask"));
}
#[test]
fn registering_asks_for_the_code_then_asks_once_more_and_forgets_it() {
    let (mut t, e) = start(state("no"));
    e.lock().unwrap().answer = done("register", "registered", "Registered. The controller has checked in with Control4.", "yes");
    type_code(&mut t, " 012-345-6789 ");
    assert!(t.sees("Register this controller?"), "{:?}", t.names());
    assert!(t.sees(NAME) && t.sees("Project Lake House") && has(&t, "This program has not registered a real controller yet"));
    assert!(yeses(&mut t).is_empty(), "nothing goes out before the second yes");
    assert!(t.sees("Registration code: 0123 4567 89"), "to read it back to the customer");
    // Enter does not answer: only a click does.
    t.key(egui::Key::Enter);
    assert!(yeses(&mut t).is_empty());
    t.click("Register");
    assert_eq!(yeses(&mut t), [json!({ "ask": "word-1", "yes": true, "code_secret": CODE })]);
    assert!(t.sees("Registered. The controller has checked in with Control4.") && t.sees("Yes"));
    assert!(!has(&t, CODE) && !has(&t, "0123 4567") && !has(&t, "Registration code:"), "it is gone with the click");
    assert!(!t.world().settings.all.values().any(|v| v.to_string().contains(CODE)));
    let log = area::log::log().find(&area::log::Filter::default(), 100_000);
    assert!(log.iter().any(|e| e.op == "account_answer") && log.iter().all(|e| !e.line().contains(CODE)), "the code is in the log");
    assert!(!has(&t, "An AI asks"));
}
#[test]
fn the_code_has_ten_digits() {
    let (mut t, _) = start(state("no"));
    type_code(&mut t, "12345");
    assert!(t.sees("5 of 10 digits") && t.sees(CODE_WINDOW));
    t.click("Next");
    assert!(t.sees(CODE_WINDOW), "Next is off");
    t.fill("Registration code", "12345678901");
    assert!(t.sees("The code has 10 digits. These are 11.") && t.sees(CODE_WINDOW));
    t.fill("Registration code", "12345O7890");
    assert!(t.sees("The code has only digits.") && t.sees(CODE_WINDOW));
    t.fill("Registration code", CODE);
    assert!(t.sees("Register this controller?"));
    t.click("Back");
    assert!(t.sees(CODE_WINDOW) && t.sees(CODE), "a slip can be mended");
}
#[test]
fn closing_the_window_forgets_the_code() {
    for how in ["Cancel", "Close", "Escape"] {
        let (mut t, _) = start(state("no"));
        type_code(&mut t, "012345678");
        if how == "Escape" { t.key(egui::Key::Escape) } else { t.click(how) }
        assert!(!t.sees(CODE_WINDOW));
        assert_eq!(nos(&mut t), [json!({ "ask": "word-1", "yes": false })], "{how}");
        t.click("Register with a code...");
        assert!(t.sees("0 of 10 digits"), "{how}");
        // Nor does Ctrl+Z bring it back.
        t.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        t.settle();
        assert!(t.sees("0 of 10 digits") && !has(&t, "012345678"), "{how}: {:?}", t.names());
        assert!(yeses(&mut t).is_empty());
    }
}
#[test]
fn every_ending_is_told_in_the_engines_words() {
    for (outcome, says) in [
        ("bad_code", "Control4 did not take the code: it is wrong or too old. Get a new one and try again. It is still not registered."),
        ("other_account", "This controller still belongs to another Control4 account."),
        ("no_way", "The controller could not reach Control4."),
        ("not_ready", "The controller is still setting up its connections and did not take the code."),
        ("refused", "The controller refused: \"no\". It is still not registered."),
        ("not_known", "It is not known whether it took. Press Look Again before you try another code."),
    ] {
        let (mut t, e) = start(state("no"));
        e.lock().unwrap().answer = done("register", outcome, says, "no");
        type_code(&mut t, CODE);
        t.click("Register");
        assert!(t.sees(says) && t.sees("No"), "{outcome}");
        assert!(!has(&t, "Registered."), "{outcome}");
        t.click("Look Again");
        assert!(!t.sees(says), "{outcome}: the state was read anew");
        // Trying again means typing it again.
        t.click("Register with a code...");
        assert!(t.sees("0 of 10 digits"));
    }
}
/// What Control4 answers to a wrong code is known to nobody yet: its words have to be there to be read.
#[test]
fn a_refusal_shows_the_controllers_own_words() {
    let own = "Generation of certificate failed. Please re-identify the controller.";
    for (what, outcome, before) in [("register", "not_ready", "no"), ("register", "bad_code", "no"), ("register", "no_way", "no"), ("check_in", "not_checked_in", "yes")] {
        let (mut t, e) = start(state(before));
        let mut a = done(what, outcome, "It did not work.", before).unwrap().unwrap();
        a["said"] = json!(own);
        e.lock().unwrap().answer = Some(Ok(a));
        if what == "register" { type_code(&mut t, CODE); t.click("Register") } else { t.click("Check In..."); t.click("Check In") }
        assert!(t.sees(&format!("The controller says: \"{own}\"")), "{outcome}: {:?}", t.names());
    }
    // Not twice when our sentence has them, and not when all went well.
    let (mut t, e) = start(state("no"));
    let mut a = done("register", "refused", &format!("The controller refused: \"{own}\"."), "no").unwrap().unwrap();
    a["said"] = json!(own);
    e.lock().unwrap().answer = Some(Ok(a));
    type_code(&mut t, CODE);
    t.click("Register");
    assert!(has(&t, own) && !has(&t, "The controller says:"));
}
#[test]
fn an_error_means_nothing_was_sent_and_leaves_no_question_behind() {
    let (mut t, e) = start(state("no"));
    e.lock().unwrap().answer = Some(Err(AreaError::new(409, "no_answer", "The controller did not answer. Nothing was changed.")));
    type_code(&mut t, CODE);
    t.click("Register");
    assert!(t.sees("The controller did not answer. Nothing was changed. The code was not kept: type it again when you try again."), "{:?}", t.names());
    assert_eq!(nos(&mut t).len(), 1, "the question that stayed open is closed");
    assert!(!has(&t, "An AI asks"));
    // The question itself can be refused as well.
    e.lock().unwrap().ask = Some(AreaError::new(409, "conflict", "Wait until the first one is finished. Nothing was sent."));
    t.click("Register with a code...");
    assert!(t.sees("Wait until the first one is finished. Nothing was sent.") && !t.sees(CODE_WINDOW));
    // The program's own time limit: then it may have happened, and nothing claims otherwise.
    let (mut t, e) = start(state("yes"));
    e.lock().unwrap().answer = Some(Err(AreaError::new(504, "timeout", "The controller did not finish in time.")));
    t.click("Check In...");
    t.click("Check In");
    assert!(!has(&t, "Nothing was sent") && nos(&mut t).is_empty());
}
#[test]
fn check_in_asks_first() {
    let (mut t, e) = start(state("yes"));
    e.lock().unwrap().answer = done("check_in", "registration_ended", "Control4 ended the registration. The controller is not registered any more. It needs a new code.", "no");
    t.click("Check In...");
    assert!(t.sees("Check in with Control4 now?") && has(&t, "Control4 can end its registration now."));
    assert!(yeses(&mut t).is_empty());
    t.click("Check In");
    assert_eq!(yeses(&mut t), [json!({ "ask": "word-1", "yes": true })]);
    assert!(has(&t, "Control4 ended the registration.") && t.sees("No"));
}
#[test]
fn unregistering_wants_the_name_and_says_what_is_left() {
    let (mut t, e) = start(state("yes"));
    let left = "One thing is left: the customer should also press Unregister at customer.control4.com, or the account may still show it.";
    e.lock().unwrap().answer = done("unregister", "unregistered", &format!("The controller is unregistered. {left}"), "no");
    t.click("Unregister...");
    assert!(has(&t, "These stop for the customer: remote access, the app away from home") && has(&t, "Only a new code from the customer's account brings them back."));
    // Whose it is, and that OvrC registered it: the place to undo that is one click away, and nothing is sent.
    assert!(has(&t, "Customer in OvrC: Lake Family, Lake House. Control4 account: lake@example.com. It was registered through OvrC"));
    t.click("Open in OvrC");
    assert!(t.world().sent.contains(&Msg::Other { to: "ovrc", what: "control", data: Value::Null }) && yeses(&mut t).is_empty() && !t.sees("Unregister this controller?"));
    t.click("Unregister...");
    t.click("Unregister");
    t.fill("Its name", "Lake House");
    assert!(t.sees("That is not its name."));
    t.click("Unregister");
    assert!(yeses(&mut t).is_empty() && t.sees("Unregister this controller?"));
    // Enter is not enough for this.
    t.fill("Its name", " Control4_EA1_example ");
    assert!(yeses(&mut t).is_empty());
    t.click("Unregister");
    assert_eq!(yeses(&mut t), [json!({ "ask": "word-2", "yes": true, "typed": "Control4_EA1_example" })]);
    assert!(t.sees("The controller is unregistered.") && t.sees(left) && t.sees("No"));
    t.click("Look Again");
    assert!(t.sees(left), "it stays until it is closed");
    t.click("Close this message");
    assert!(!t.sees(left));

    let (mut t, e) = start(state("yes"));
    e.lock().unwrap().answer = done("unregister", "still_registered", "It did not work: the controller is still registered.", "yes");
    t.click("Unregister...");
    t.fill("Its name", NAME);
    t.click("Unregister");
    assert!(t.sees("It did not work: the controller is still registered.") && t.sees("Yes"));
}
#[test]
fn what_an_ai_asks_waits_for_a_click() {
    let (mut t, e) = start(state("yes"));
    ai(&mut t, &e, "unregister");
    assert!(t.sees("An AI asks: unregister control4_ea1_example.") && !t.sees("Unregister this controller?"), "it stands there and opens nothing by itself");
    t.click("No");
    assert_eq!(nos(&mut t), [json!({ "ask": "word-1", "yes": false })]);
    assert!(!has(&t, "An AI asks"));

    ai(&mut t, &e, "unregister");
    t.click("Look at It");
    assert!(t.sees("An AI asks for this. Only you can say yes.") && t.sees("Unregister this controller?"));
    t.click("Unregister");
    assert!(yeses(&mut t).is_empty(), "the name is wanted here too");
    t.click("Cancel");
    assert!(!has(&t, "An AI asks") && nos(&mut t).len() == 2);

    // Only the person has the code.
    let (mut t, e) = start(state("no"));
    ai(&mut t, &e, "register");
    assert!(t.sees("An AI asks: register control4_ea1_example with a code."));
    t.click("Look at It");
    assert!(t.sees(CODE_WINDOW) && t.sees("0 of 10 digits"));
    // One about another controller cannot be answered with yes.
    let (mut t, e) = start(state("yes"));
    { let mut e = e.lock().unwrap(); let mut q = question(7, "check_in"); q["controller"] = json!("control4_core1_other"); e.questions.push(q) }
    t.click("Look Again");
    assert!(t.sees("An AI asks: check in control4_core1_other.") && t.sees("You are connected to another controller now."));
    t.click("Look at It");
    assert!(!t.sees("Check in with Control4 now?"));
}
#[test]
fn an_ai_is_heard_on_every_other_tool() {
    let (mut t, e) = start(state("yes"));
    t.click("Reports");
    assert!(!has(&t, "An AI asks"));
    ai(&mut t, &e, "check_in");
    assert!(t.sees("An AI asks: check in control4_ea1_example."));
    assert_eq!(t.world().shared.notes.get("tools").map(String::as_str), Some("An AI asks: check in control4_ea1_example."), "and in the status bar of every page");
    t.click("Open Account Services");
    t.click("No");
    assert!(t.world().shared.notes.is_empty());
}
/// The page is one command, with the words a dealer looks for it by.
#[test]
fn it_stands_in_the_menu_as_in_composer() {
    let (mut t, _) = start(state("no"));
    let c = t.world().areas[0].anywhere().into_iter().find(|c| c.id == "tools.account_services").unwrap();
    assert_eq!((c.title.as_str(), c.menu), ("Account Services...", "Tools"), "Composer's name and place");
    for w in ["10-digit registration code", "Register", "checks it in", "unregister"] { assert!(c.about.contains(w), "{w}") }
    t.click("Reports");
    t.world().outbox.push(Msg::Run("tools.account_services".into()));
    t.settle();
    assert!(t.sees("Register with a code..."));
}
#[test]
fn without_a_controller_it_says_so() {
    let (mut t, _) = start(state("no"));
    let mut r = Recording::default().on("tools", "events_recent", |_| Ok(json!({ "events": [] })));
    r.status = json!({ "state": "disconnected" });
    t = { drop(t); let mut b = Bench::new(ui_tools::module(), r); b.settle(); b };
    t.click("Account Services");
    assert!(t.sees("Connect to a controller first"));
    t.click("Connect...");
    assert!(t.world().sent.contains(&Msg::Run("shell.connect".into())) && !t.asked("tools", "account_state"));
}
