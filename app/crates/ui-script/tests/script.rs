//! The page worked like a person would, on a made-up house. The house answers with the area's own
//! edit logic (`c4_area_programming::sample`), so a test sees what the controller would keep.
use area::record::Recording;
use area::testing::Bench;
use area::{Action, AreaError, EventRef, Msg, StepKind, Value, json};
use c4_area_programming::sample::Sample;
use egui::{Event, Key, Modifiers};
use std::sync::{Arc, Mutex};

const OPS: [&str; 26] = ["replace_list", "replace_device", "tree", "events", "actions", "script", "suggest", "export", "check_paste", "history", "execute", "run_steps", "add_step", "update_step", "join_condition", "set_condition", "set_kind", "enable_step", "move_step", "remove_step", "clear_event", "copy_steps", "paste", "restore", "param_list", "preview"];
const LOCK: &str = "Lock the Hall->Front Door";
const AWAY: (i64, i64) = (100_001, 324);

struct T { b: Bench, house: Arc<Mutex<Sample>> }
impl std::ops::Deref for T { type Target = Bench; fn deref(&self) -> &Bench { &self.b } }
impl std::ops::DerefMut for T { fn deref_mut(&mut self) -> &mut Bench { &mut self.b } }
impl T {
    fn new() -> T { T::with(|r| r) }
    /// With more that answers: other areas, or an AI.
    fn with(more: impl FnOnce(Recording) -> Recording) -> T { T::sized(more, (1200.0, 900.0)) }
    fn small() -> T { T::sized(|r| r, area::testing::SMALL) }
    fn sized(more: impl FnOnce(Recording) -> Recording, (w, h): (f32, f32)) -> T {
        let house = Arc::new(Mutex::new(Sample::default()));
        let mut r = Recording::default();
        for op in OPS { let h = house.clone(); r = r.on("programming", op, move |a| h.lock().unwrap().run(op, a)); }
        let mut t = T { b: Bench::sized(ui_script::module(), more(r), w, h), house };
        t.settle();
        t
    }
    /// With the event "Away changes" open.
    fn away() -> T { T::new().to_away() }
    fn to_away(self) -> T { let mut t = self; t.click("Variables"); t.key(Key::ArrowRight); t.click("Away"); t.wait(); t }
    fn wait(&mut self) { for _ in 0..4 { self.settle() } }
    fn ask(&self, op: &str, a: Value) -> Value { self.house.lock().unwrap().run(op, &a).unwrap() }
    fn text(&self) -> String { self.ask("script", json!({ "device": AWAY.0, "event": AWAY.1 }))["text"].as_str().unwrap().to_string() }
    fn write(&mut self, s: &str) {
        for w in s.split_inclusive(' ') { self.b.h.event(Event::Text(w.into())); self.b.h.run_steps(1) }
        self.h.run_steps(12);
        self.key(Key::Enter);
        self.wait();
    }
    fn count(&self, name: &str) -> usize { use egui_kittest::kittest::Queryable; self.h.query_all_by_label(name).count() }
    fn send(&mut self, m: Msg) { self.world().outbox.push(m); self.wait() }
    fn mods(&mut self, m: Modifiers, k: Key) { self.h.key_press_modifiers(m, k); self.wait() }
    /// Click into the field and type a line.
    fn line(&mut self, s: &str) { self.click("Type a line"); self.write(s) }
    fn steps(&self) -> Value { self.ask("script", json!({ "device": AWAY.0, "event": AWAY.1 }))["steps"].clone() }
}
fn outline(v: &Value) -> String { v.as_array().unwrap().iter().map(|s| { let k = s["kind"].as_str().unwrap(); let i = outline(&s["steps"]); if i.is_empty() { k.to_string() } else { format!("{k}({i})") } }).collect::<Vec<_>>().join(" ") }

#[test]
fn typing_builds_a_nested_script_without_the_mouse() {
    let mut t = T::away();
    t.line("if front door is locked");
    assert_eq!(outline(&t.steps()), "if");
    // The If is selected, so the next line goes into it; the field kept the keyboard.
    t.write("turn on hall lights");
    t.write("delay 10 s");
    assert_eq!(outline(&t.steps()), "if(action action)", "{}", t.text());
    t.click("Else");
    t.line("turn off hall lights");
    assert_eq!(outline(&t.steps()), "if(action action) else(action)", "{}", t.text());
}
#[test]
fn undo_works_from_the_empty_field() {
    for lines in [false, true] {
        let mut t = T::away();
        if lines { t.click("Chart") }
        t.line("delay 5 s");
        t.write("stop");
        assert_eq!(outline(&t.steps()), "action action");
        t.mods(Modifiers::COMMAND, Key::Z);
        assert_eq!(outline(&t.steps()), "action", "the field had the keyboard, and nothing in it");
        t.mods(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
        assert_eq!(outline(&t.steps()), "action action");
    }
}
#[test]
fn letters_typed_in_the_script_go_to_the_field() {
    let mut t = T::away();
    t.line("delay 5 s");
    let row = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(&row);
    t.write("stop");
    assert_eq!(t.steps().as_array().unwrap().len(), 2, "{}", t.text());
}
/// One letter in every frame, as fast as they can come: none is lost, whatever had the keyboard before.
#[test]
fn no_letter_is_lost_at_the_start() {
    let mut t = T::away();
    let slow = |t: &mut T, s: &str| { for c in s.chars() { t.b.h.event(Event::Text(c.to_string())); t.b.h.run_steps(1) } t.h.run_steps(12); };
    t.line("if front door is locked");
    let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(&iff);
    slow(&mut t, "turn on hall lights");
    assert!(t.sees("turn on hall lights"), "{:?}", t.names());
    t.key(Key::Enter);
    t.wait();
    assert_eq!(outline(&t.steps()), "if(action)");
    t.click(&iff);
    // After a button nothing has the keyboard: the letters still find the field.
    t.click("Else");
    slow(&mut t, "turn off hall lights");
    t.key(Key::Enter);
    t.wait();
    assert_eq!(outline(&t.steps()), "if(action) else(action)", "{}", t.text());
}
/// Two lines typed faster than the controller answers stand in the order they were typed.
#[test]
fn quick_lines_keep_their_order() {
    let mut t = T::away();
    t.line("delay 1 s");
    for s in ["delay 2 s", "delay 3 s", "delay 4 s"] { t.b.h.event(Event::Text(s.into())); t.b.h.run_steps(10); t.b.h.key_press(Key::Enter); t.b.h.run_steps(1) }
    t.wait(); t.wait();
    let l: Vec<String> = t.steps().as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap().to_string()).collect();
    assert_eq!(l, ["delay 1 second", "delay 2 seconds", "delay 3 seconds", "delay 4 seconds"]);
}
/// Enter right behind the last letter, and the next line right behind the Enter: every line is one, inside what it belongs to.
#[test]
fn enter_is_never_lost() {
    let lines = ["if front door is locked", "turn on hall lights", "else", "turn off hall lights", "delay 5 s"];
    let want = ["if front door is locked", "turn on hall lights", "turn off hall lights"];
    let enter = |t: &mut T| { for pressed in [true, false] { t.b.h.event(Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }) } };
    for (all_at_once, chart) in [(false, false), (true, false), (false, true)] {
        let mut t = T::away();
        if chart { t.click("Chart") }
        t.click("Type a line");
        for l in lines {
            for c in l.chars() { t.b.h.event(Event::Text(c.to_string())); if !all_at_once { t.b.h.run_steps(1) } }
            enter(&mut t);
            if !all_at_once { t.b.h.run_steps(1) }
        }
        t.h.run_steps(60);
        t.wait();
        assert_eq!(outline(&t.steps()), "if(action) else(action action)", "{all_at_once} {chart} {want:?}: {} {:?}", t.text(), labels(&t));
    }
}
/// A line that is not clear comes back into the field, and what was typed behind it waits: it may belong into it.
#[test]
fn an_unclear_line_stops_those_behind_it() {
    let mut t = T::away();
    t.click("Type a line");
    for l in ["delay 1 s", "purple", "delay 2 s", "delay 3 s"] {
        for c in l.chars() { t.b.h.event(Event::Text(c.to_string())); t.b.h.run_steps(1) }
        t.b.h.key_press(Key::Enter);
        t.b.h.run_steps(1);
    }
    for c in "sto".chars() { t.b.h.event(Event::Text(c.to_string())); t.b.h.run_steps(1) }
    t.h.run_steps(20);
    t.wait();
    assert_eq!(outline(&t.steps()), "action", "{}", t.text());
    assert!(t.sees("purple") && t.sees("Then: \"delay 2 s\", \"delay 3 s\""), "{:?}", labels(&t));
    // Given up: the next one stands there and is looked at first.
    t.key(Key::Escape);
    t.wait();
    assert!(t.sees("delay 2 s") && t.steps().as_array().unwrap().len() == 1, "{:?}", labels(&t));
    t.key(Key::Enter);
    t.h.run_steps(20);
    t.wait();
    // The rest goes on by itself, and what was half typed is there again.
    assert_eq!(t.steps().as_array().unwrap().len(), 3, "{}", t.text());
    assert!(t.sees("sto"), "{:?}", labels(&t));
}
/// Undo took the timer back whose script is open: nothing can be typed there any more.
#[test]
fn an_event_that_is_gone_has_no_script() {
    let mut t = T::away();
    t.send(Msg::OpenScript { event: EventRef { device: 72, event: 3, variable: None, title: "When macro 'Old' is executed".into() }, step: None });
    t.wait();
    assert!(!t.sees("Type a line") && t.sees("This script was closed because its event was taken out of the project: When macro 'Old' is executed"), "{:?}", t.names());
    assert!(t.world().shared.event.is_none());
    t.click("Away");
    t.wait();
    assert!(t.sees("Type a line"));
}
/// The words that asked for a timer stay until there is one.
#[test]
fn the_words_stay_until_the_timer_is_there() {
    let mut t = T::away();
    t.line("turn off sink light after 5 minutes");
    t.click("Add Timer...");
    t.wait();
    assert!(t.sees("turn off sink light after 5 minutes"), "{:?}", labels(&t));
    let says = |made: bool| Msg::Other { to: "script", what: "timer", data: json!(made) };
    t.send(says(false));
    assert!(t.sees("turn off sink light after 5 minutes"));
    t.click("Add Timer...");
    t.send(says(true));
    assert!(!t.sees("turn off sink light after 5 minutes"), "{:?}", labels(&t));
}
/// Escape takes back the Or that waits, and the line stays selected.
#[test]
fn escape_cancels_the_or_and_keeps_the_line() {
    let mut t = T::away();
    t.line("if away");
    let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(&iff);
    t.click("Or");
    t.wait();
    assert!(t.sees("The next conditional joins the selected one."));
    t.key(Key::Escape);
    t.wait();
    assert!(!t.sees("The next conditional joins the selected one."));
    assert!(t.sees(&format!("The next line goes inside \"{iff}\"")), "{:?}", t.names());
}
/// A compound If (And / Or) cannot be turned into a While: And / Or is ignored on a While, so the switch is refused.
#[test]
fn a_compound_if_is_not_turned_into_a_while() {
    let mut t = T::away();
    t.line("if away");
    let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(&iff);
    t.click("Or");
    t.wait();
    t.write("front door is locked");
    t.wait();
    assert_eq!(outline(&t.steps()), "if", "one compound If: {}", t.text());
    assert!(t.steps()[0]["test"]["any"].is_array() || t.steps()[0]["test"]["all"].is_array(), "has And / Or: {}", t.text());
    let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(&iff);
    t.click("While");
    t.wait();
    assert_eq!(t.steps()[0]["kind"], "if", "it stays an If: {}", t.text());
    assert!(t.sees("A While tests one condition only. Make this one condition first (remove the And / Or), or keep it an If with a Break inside a While."), "{:?}", t.names());
}
/// Undo brings the lines back, so Enter answers the question, and the next Delete works at once.
#[test]
fn enter_deletes_an_if_with_lines_in_it() {
    let mut t = T::away();
    t.line("if away");
    t.write("delay 5 s");
    let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(&iff);
    t.click("After");
    t.write("delay 6 s");
    assert_eq!(outline(&t.steps()), "if(action) action");
    t.click(&iff);
    t.key(Key::Delete);
    assert!(t.sees("Delete these lines"), "{:?}", t.names());
    t.key(Key::Enter);
    t.wait();
    assert_eq!(outline(&t.steps()), "action");
    t.key(Key::Delete);
    t.wait();
    assert_eq!(outline(&t.steps()), "");
}
/// The ring stands on another button: Enter presses that one.
#[test]
fn enter_presses_the_marked_button() {
    for (tabs, gone) in [(0, true), (1, false), (2, true), (3, false)] {
        let mut t = T::away();
        t.line("if front door is locked");
        t.write("turn on hall lights");
        let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
        t.click(&iff);
        t.key(Key::Delete);
        t.wait();
        assert!(t.sees("Delete these lines"), "{:?}", labels(&t));
        for _ in 0..tabs { t.key(Key::Tab) }
        t.key(Key::Enter);
        t.wait();
        assert!(!t.sees("Delete these lines"), "{tabs}");
        assert_eq!(t.steps().as_array().unwrap().is_empty(), gone, "{tabs} times Tab: {}", t.text());
    }
}
#[test]
fn tab_nests_and_shift_tab_takes_out() {
    let mut t = T::away();
    t.line("if away");
    let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click("After");
    t.line("lock front door");
    assert_eq!(outline(&t.steps()), "if action");
    t.click(LOCK);
    t.key(Key::Tab);
    t.wait();
    assert_eq!(outline(&t.steps()), "if(action)", "{iff}");
    t.mods(Modifiers::SHIFT, Key::Tab);
    assert_eq!(outline(&t.steps()), "if action");
    t.mods(Modifiers::COMMAND, Key::U);
    assert_eq!(outline(&t.steps()), "if(action)", "up goes into the If above");
    t.mods(Modifiers::COMMAND, Key::U);
    assert_eq!(outline(&t.steps()), "action if");
}
#[test]
fn drag_puts_a_line_before_inside_and_after() {
    let mut t = T::away();
    t.line("if away");
    let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click("After");
    t.line("lock front door");
    t.drag(LOCK, &iff, 0.5);
    t.wait();
    assert_eq!(outline(&t.steps()), "if(action)");
    t.drag(LOCK, &iff, 0.05);
    t.wait();
    assert_eq!(outline(&t.steps()), "action if");
    assert_eq!(t.calls("programming", "move_step").len(), 2);
}
#[test]
fn and_or_make_one_condition() {
    let mut t = T::away();
    t.line("if away");
    t.click("And");
    t.write("front door is locked");
    assert_eq!(t.calls("programming", "join_condition").len(), 1);
    assert_eq!(outline(&t.steps()), "if");
    assert!(t.steps()[0]["test"]["all"].as_array().is_some_and(|l| l.len() == 2), "{}", t.text());
    // The dialog: another group, then save.
    t.click("Edit Expression...");
    assert!(t.sees("All of these"));
    t.click("Any of these");
    t.click("Save");
    t.wait();
    assert!(t.steps()[0]["test"]["any"].is_array(), "{}", t.text());
}
#[test]
fn a_value_is_saved_when_it_is_finished_and_undo_brings_it_back() {
    let mut t = T::away();
    t.click("Delay");
    t.wait();
    let first = t.text();
    let l = t.ask("actions", json!({ "id": AWAY.0 }))["flow"].as_array().unwrap().iter().find(|a| a["key"] == "flow.delay").unwrap()["fields"][0]["label"].as_str().unwrap().to_string();
    let row = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(&row);
    t.fill(&l, "42");
    t.wait();
    assert!(t.text().contains("42"), "{} / {:?}", t.text(), t.calls("programming", "update_step"));
    assert_eq!(t.calls("programming", "update_step").len(), 1);
    let ops = t.world().ops.clone();
    t.world().undo.undo(&ops);
    t.wait();
    assert_eq!(t.text(), first);
    t.world().undo.redo(&ops);
    t.wait();
    assert!(t.text().contains("42"));
}
/// Composer's keys for a line: Ctrl+D moves it down and Ctrl+U up, while the lines have the keyboard.
#[test]
fn ctrl_d_moves_the_selected_line_down() {
    let mut t = T::away();
    t.line("lock front door");
    t.line("# a note");
    assert_eq!(outline(&t.steps()), "action comment");
    t.click(LOCK);
    t.mods(Modifiers::COMMAND, Key::D);
    assert_eq!(outline(&t.steps()), "comment action");
    assert_eq!(t.calls("programming", "move_step").len(), 1);
    t.mods(Modifiers::COMMAND, Key::U);
    assert_eq!(outline(&t.steps()), "action comment");
}
/// The Comment button asks for the words; it does not say that nothing fits before one is typed.
#[test]
fn the_comment_button_asks_for_its_words() {
    let mut t = T::away();
    t.click("Comment");
    t.wait();
    assert!(t.sees(&kit::keys::named("Write the comment behind the #, then press Enter.")) && !t.sees("Nothing fits these words. Name the device and what it should do, for example \"turn on kitchen lights\", \"delay 10 s\" or \"if night\"."));
}
#[test]
fn copy_cut_and_paste_with_the_keys() {
    let mut t = T::away();
    t.line("lock front door");
    t.click(LOCK);
    let xml = t.ask("export", json!({ "device": AWAY.0, "event": AWAY.1 }))["xml"].as_str().unwrap().to_string();
    let up = |t: &mut T, key: Key| { t.h.event(Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::COMMAND }); t.wait() };
    t.h.event(Event::Copy);
    t.wait();
    assert_eq!(t.calls("programming", "export").len(), 1);
    up(&mut t, Key::C);
    // A key that is held repeats: one press is one paste.
    for _ in 0..3 { t.h.event(Event::Paste(xml.clone())); t.h.run_steps(2); }
    t.wait();
    assert_eq!(outline(&t.steps()), "action action");
    up(&mut t, Key::V);
    t.h.event(Event::Paste(xml));
    t.wait();
    assert_eq!(outline(&t.steps()), "action action action");
    up(&mut t, Key::V);
    t.h.event(Event::Cut);
    t.wait();
    assert_eq!(outline(&t.steps()), "action action");
    up(&mut t, Key::X);
    t.h.event(Event::Cut);
    t.wait();
    assert_eq!(outline(&t.steps()), "action");
    t.h.event(Event::Paste("delay 5 s".into()));
    t.wait();
    assert!(t.sees("delay 5 s"), "a sentence goes to the field");
}
#[test]
fn pasting_from_another_project_asks_what_stands_for_what() {
    let mut t = T::away();
    t.line("lock front door");
    let xml = t.ask("export", json!({ "device": AWAY.0, "event": AWAY.1 }))["xml"].as_str().unwrap().replace("Front Door", "Cellar Door").replace(">50<", ">950<").replace("\"50\"", "\"950\"").replace("item:50", "item:950");
    t.click(LOCK);
    t.h.event(Event::Paste(xml.clone()));
    t.wait();
    assert!(t.sees("Paste into this project"), "{}", t.text());
    let name = t.ask("check_paste", json!({ "xml": xml }))["missing"][0]["name"].as_str().unwrap().to_string();
    assert!(name.contains("Cellar Door"));
    // Paste is off until every row has an answer; the picker offers the locks of this project.
    t.click("Paste");
    assert!(t.sees("Paste into this project"));
    t.click("Pick a device");
    let n = t.count("Front Door");
    t.click_nth("Front Door", n - 1);
    t.click("Paste");
    t.wait();
    assert_eq!(outline(&t.steps()), "action action", "{}", t.text());
}
#[test]
fn warnings_show_while_editing() {
    let mut t = T::away();
    t.line("break");
    t.wait();
    assert!(t.steps().as_array().is_some_and(|l| !l.is_empty()));
    let w = t.ask("script", json!({ "device": AWAY.0, "event": AWAY.1 }))["warnings"][0]["text"].as_str().unwrap().to_string();
    assert!(t.sees(&w), "{w}");
}
#[test]
fn delete_asks_only_when_more_goes_than_was_picked() {
    let mut t = T::away();
    t.line("if away");
    t.write("lock front door");
    let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(LOCK);
    t.key(Key::Delete);
    t.wait();
    assert_eq!(outline(&t.steps()), "if");
    t.click(&iff);
    t.write("lock front door");
    t.click(&iff);
    t.key(Key::Delete);
    assert!(t.sees("Delete these lines"));
    t.click("Delete");
    t.wait();
    assert_eq!(outline(&t.steps()), "");
}
#[test]
fn an_action_from_the_right_goes_where_the_script_says() {
    let mut t = T::away();
    t.line("if away");
    let p = t.world().shared.position;
    assert!(p.parent != 0 && p.before == 0, "{p:?}");
    let a = Action { device: 50, key: "cmd:LOCK".into(), kind: StepKind::Command, sentence: String::new(), values: json!({}), ..Default::default() };
    let key = t.ask("suggest", json!({ "text": "lock front door" }))["lines"][0]["action"]["key"].as_str().unwrap().to_string();
    t.send(Msg::Insert(Action { key, ..a }));
    assert_eq!(outline(&t.steps()), "if(action)", "{}", t.text());
    t.send(Msg::OpenScript { event: EventRef { device: 100_001, event: 325, variable: Some(325), title: "Counter".into() }, step: None });
    t.wait();
    assert_eq!(t.world().shared.event.as_ref().unwrap().event, 325);
}
/// Escape in the field: first the words go and the keyboard stays, then the line is no longer selected.
#[test]
fn escape_empties_the_field_and_the_typing_goes_on() {
    let mut t = T::away();
    for bad in ["turn on blarg", "turn on hall lights"] {
        t.b.h.event(Event::Text(bad.into()));
        t.b.h.run_steps(12);
        t.wait();
        t.key(Key::Escape);
        t.wait();
        assert!(!t.sees(&kit::keys::named("Enter adds this")) && !t.sees("Nothing here is called \"blarg\"."), "{bad}: {:?}", labels(&t));
        t.write("delay 10 s");
        assert!(t.steps().as_array().unwrap().last().unwrap()["text"] == "delay 10 seconds", "{bad}: {}", t.text());
    }
}
/// From a device on another page to a script: its lines are found, also inside a joined conditional.
#[test]
fn a_link_from_a_device_lands_on_its_line() {
    let mut t = T::away();
    for l in ["turn on hall lights", "if front door is locked", "lock front door"] { t.line(l) }
    let door = t.steps()[1]["device"].as_i64().unwrap();
    let id = |s: &Value| s["id"].as_i64().unwrap();
    let open = |step| Msg::OpenScript { event: EventRef { device: AWAY.0, event: AWAY.1, variable: None, title: String::new() }, step };
    t.world().shared.items = vec![door];
    t.send(open(None));
    assert!(t.sees("2 lines use Hall->Front Door"), "{:?}", labels(&t));
    let test = id(&t.steps()[1]);
    assert_eq!(t.world().shared.position.parent, test, "the If is selected");
    t.click("Next");
    assert!(t.sees("The next line goes after \"Lock the Hall->Front Door\""), "{:?}", labels(&t));
    // A link that names its line needs no help.
    t.send(open(Some(id(&t.steps()[0]))));
    assert!(!t.sees("2 lines use Hall->Front Door"));
}
#[test]
fn what_somebody_else_changed_is_not_lost() {
    let mut t = T::away();
    t.line("lock front door");
    let a = t.ask("suggest", json!({ "text": "delay 3 s" }))["lines"][0]["action"].clone();
    t.ask("add_step", json!({ "device": AWAY.0, "event": AWAY.1, "action": a }));
    t.click("Stop");
    t.wait();
    assert_eq!(outline(&t.steps()), "action action", "nothing was written over it");
    assert!(t.sees(&AreaError::conflict("Somebody else changed this script in the meantime, so nothing was done. Look at it as it is now and try again.").message));
    t.click("Stop");
    t.wait();
    assert_eq!(outline(&t.steps()), "action action action", "{}", t.text());
}
#[test]
fn two_hundred_lines_draw_quickly() {
    let mut t = T::away();
    let a = t.ask("suggest", json!({ "text": "lock front door" }))["lines"][0]["action"].clone();
    let i = t.ask("suggest", json!({ "text": "if away" }))["lines"][0]["action"].clone();
    for n in 0..200 {
        let parent = if n % 10 == 0 { 0 } else { t.steps().as_array().unwrap().last().unwrap()["id"].as_i64().unwrap() };
        t.ask("add_step", json!({ "device": AWAY.0, "event": AWAY.1, "parent": parent, "action": if n % 10 == 0 { &i } else { &a } }));
    }
    t.world().ops.clone().refresh("programming");
    t.wait();
    assert!(t.sees(LOCK));
    let s = std::time::Instant::now();
    for _ in 0..30 { t.h.step() }
    let ms = s.elapsed().as_secs_f64() * 1000.0 / 30.0;
    eprintln!("one frame with 200 lines: {ms:.1} ms");
    assert!(ms < 60.0, "{ms} ms (debug build)");
}
/// A click on an event is enough to go on: paste, letters and the keys mean its script. With nothing copied it says so.
#[test]
fn after_a_click_on_an_event_the_script_has_the_keyboard() {
    let mut t = T::away();
    t.write("lock front door");
    assert_eq!(outline(&t.steps()), "action", "letters go to the field at once");
    t.h.event(Event::Copy);
    t.settle();
    assert!(!t.asked("programming", "export"), "in the field it is the text of the field");
    // The device on the left has the keyboard: copy still means the script.
    t.click("Away");
    t.h.event(Event::Copy);
    t.settle();
    assert!(t.sees("1 selected line copied"), "{:?}", t.names());
    let v = |pressed| Event::Key { key: Key::V, physical_key: None, pressed, repeat: false, modifiers: Modifiers::COMMAND };
    t.h.event(v(false));
    t.settle();
    assert!(t.sees("Nothing to paste. Copy lines in a script first."));
}
/// What Execute got as an answer stays beside it, until the script is another one.
#[test]
fn execute_says_when_it_was_sent() {
    let mut t = T::away();
    t.line("if away");
    t.click("Execute");
    t.wait();
    assert!(t.names().iter().any(|n| n.starts_with("Sent ")) && t.sees("Lines inside an If run only when it is true."), "{:?}", t.names());
    t.write("stop");
    assert!(!t.names().iter().any(|n| n.starts_with("Sent ")), "it was another script");
}
/// Delay, 30, Enter: three things to do for a delay of 30 seconds.
#[test]
fn the_delay_button_asks_for_its_number() {
    let mut t = T::away();
    t.click("Delay");
    t.wait();
    t.h.event(Event::Text("30".into()));
    t.h.run_steps(2);
    t.key(Key::Enter);
    t.wait();
    assert_eq!(t.steps()[0]["text"], "delay 30 seconds", "{}", t.text());
}
/// The menu of a line and Edit have the same entries, in Composer's order.
#[test]
fn both_menus_are_the_same() {
    use area::{Area, Cx};
    let mut t = T::away();
    t.line("lock front door");
    t.right_click(LOCK);
    let names = t.names();
    let w = t.b.h.state_mut();
    let ctx = egui::Context::default();
    let cx = Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo: &mut w.undo, outbox: &mut w.outbox };
    let page: &dyn Area = &*w.areas[0];
    let edit: Vec<String> = page.commands(&cx).into_iter().filter(|c| c.menu == "Edit" && c.id != "script.condition").map(|c| c.title).collect();
    let at: Vec<usize> = edit.iter().map(|e| names.iter().rposition(|n| n == e).unwrap_or_else(|| panic!("{e} is not in the menu of a line"))).collect();
    assert!(at.is_sorted(), "{edit:?} {at:?}");
    assert_eq!(edit[..4], ["Move Up", "Move Down", "Disable Event", "Disable Item"]);
    assert!(page.commands(&cx).iter().filter(|c| c.id.starts_with("script.run")).all(|c| c.shortcut.is_none()), "one slip would run things in a real house");
}
/// Break is for a While only, and what is only good to know is no warning.
#[test]
fn break_is_grey_outside_a_while() {
    let mut t = T::away();
    t.click("Break");
    t.wait();
    assert_eq!(outline(&t.steps()), "");
    t.line("while away");
    t.click("Break");
    t.wait();
    assert_eq!(outline(&t.steps()), "while(action)", "{}", t.text());
}
/// `session.json`, the tape for pictures of this page: `WRITE_SESSION=1 cargo test -p ui-script session`.
#[test]
fn the_session_still_opens() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json");
    if std::env::var("WRITE_SESSION").is_ok() {
        let mut s = Sample::default();
        let at = |s: &mut Sample, e: (i64, i64), text: &str, parent: i64, before: i64| -> i64 {
            let l = s.run("suggest", &json!({ "text": text })).unwrap();
            let a = l["lines"][0]["action"].clone();
            assert!(!a.is_null(), "{text}");
            s.run("add_step", &json!({ "device": e.0, "event": e.1, "parent": parent, "before": before, "action": a })).unwrap()["added"].as_i64().unwrap()
        };
        let i = at(&mut s, AWAY, "if away", 0, 0);
        at(&mut s, AWAY, "lock front door", i, 0);
        at(&mut s, AWAY, "turn off hall lights", i, 0);
        let k = at(&mut s, AWAY, "if front door is locked", i, 0);
        at(&mut s, AWAY, "turn off kitchen sink light", k, 0);
        let els = json!({ "device": AWAY.0, "event": AWAY.1, "action": { "device": 0, "key": "flow.else" } });
        let e = s.run("add_step", &els).unwrap()["added"].as_i64().unwrap();
        at(&mut s, AWAY, "delay 5 s", e, 0);
        at(&mut s, AWAY, "turn on hall lights", e, 0);
        let c = at(&mut s, AWAY, "# the porch stays on", e, 0);
        assert!(c > 0);
        let w = at(&mut s, AWAY, "while counter > 3", 0, 0);
        at(&mut s, AWAY, "turn on kitchen lights", w, 0);
        at(&mut s, AWAY, "break", 0, 0);
        at(&mut s, AWAY, "stop", 0, 0);
        at(&mut s, AWAY, "lock front door", 0, 0);
        let (j1, j2) = ("if front door is locked", "if counter > 3");
        for (j, t) in [("and", j1), ("or", j2)] { let a = s.run("suggest", &json!({ "text": t })).unwrap()["lines"][0]["action"].clone(); s.run("join_condition", &json!({ "device": AWAY.0, "event": AWAY.1, "step": i, "join": j, "action": a })).unwrap(); }
        let mut r = Recording::default();
        let mut keep = |s: &mut Sample, op: &str, a: Value| { let v = s.run(op, &a); r.add("programming", op, &a, &v) };
        keep(&mut s, "tree", json!({}));
        for id in [0, 1, 10, 11, 20, 21, 30, 31, 40, 41, 50, 60, 70, 71, 72, 73, 74, 75, 76, 100_001] { keep(&mut s, "events", json!({ "id": id })); keep(&mut s, "actions", json!({ "id": id })); }
        for v in 324..330 { keep(&mut s, "events", json!({ "id": 100_001, "variable": v })); keep(&mut s, "actions", json!({ "id": 100_001, "variable": v })); keep(&mut s, "script", json!({ "device": 100_001, "event": v })); keep(&mut s, "history", json!({ "device": 100_001, "event": v })); }
        for t in ["turn on kitchen", "if front door is locked", "hall lights", "xyzzy", "if hall lights on"] { keep(&mut s, "suggest", json!({ "text": t })) }
        keep(&mut s, "export", json!({ "device": AWAY.0, "event": AWAY.1 }));
        std::fs::write(path, serde_json::to_vec(&r).unwrap()).unwrap(); // every name in it is made up already
    }
    let mut t = Bench::new(ui_script::module(), Recording::load(path).unwrap());
    t.settle();
    t.click("Variables");
    t.key(Key::ArrowRight);
    t.click("Away");
    t.settle();
    t.settle();
    assert!(t.sees(LOCK), "the script is on screen");
}

// ------------------------------------------------------------------------------ as boxes and lines

/// A box by its name, or by its name behind its number ("2. Stop").
fn at(t: &T, name: &str) -> egui::Rect {
    use egui_kittest::kittest::Queryable;
    let nth = labels(t).into_iter().find(|l| l.split_once(". ").is_some_and(|(n, rest)| n.parse::<u32>().is_ok() && rest == name));
    nth.as_deref().into_iter().flat_map(|l| t.h.query_all_by_label(l)).chain(t.h.query_all_by_label(name)).next().map(|n| n.rect()).unwrap_or_else(|| panic!("no {name}: {:?}", labels(t)))
}
fn labels(t: &T) -> Vec<String> { use egui_kittest::kittest::NodeT; t.h.root().children_recursive().filter_map(|n| n.accesskit_node().label()).collect() }
fn button(t: &mut T, pos: egui::Pos2, pressed: bool) { t.b.h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE }); t.b.h.step() }
/// Take hold of something and let it go somewhere else, slowly enough for the others to make room.
fn carry(t: &mut T, from: egui::Pos2, to: egui::Pos2) {
    t.b.h.hover_at(from); t.b.h.step();
    button(t, from, true);
    for i in 1..=8 { t.b.h.hover_at(from + (to - from) * (i as f32 / 8.0)); t.b.h.step() }
    t.b.h.run_steps(8);
    button(t, to, false);
    t.wait();
    t.b.h.run_steps(20);
}
const IF: &str = "If Front Door is locked";
/// The script "if locked (lights on)" as lines, with the field behind the last one.
fn lined() -> T {
    let mut t = T::away();
    t.click("Chart");
    t.line("if front door is locked");
    t.write("turn on hall lights");
    t
}
#[test]
fn a_script_grows_box_by_box_from_the_keyboard() {
    let mut t = lined();
    assert_eq!(outline(&t.steps()), "if(action)", "{:?}", labels(&t));
    // The box for the next line went on behind the new one; the room stands below the sentence.
    assert!(at(&t, "New line").top() > at(&t, "Turn on the Lights").top() && at(&t, "New line").left() == at(&t, "Turn on the Lights").left());
    t.write("delay 10 s");
    assert_eq!(outline(&t.steps()), "if(action action)");
    // Which of the two comes first is written on them.
    for n in ["1. Turn on the Lights", "2. delay 10 seconds"] { assert!(labels(&t).iter().any(|l| l == n), "{n}: {:?}", labels(&t)) }
    // Its No: one click on the dot, and the Else is made with the line.
    t.click(&format!("{IF}: No"));
    t.write("turn off hall lights");
    assert_eq!(outline(&t.steps()), "if(action action) else(action)", "{}", t.text());
    let last = t.calls("programming", "add_step").pop().unwrap();
    assert_eq!((last["otherwise"].as_bool(), t.calls("programming", "add_step").len()), (Some(true), 4), "one change, one undo");
    t.key(Key::Escape);
    assert!(!t.sees("New line"), "Escape puts the field away");
    let y = |n: &str| at(&t, n).top();
    assert!(y("Turn on the Lights") < y("delay 10 seconds") && y("delay 10 seconds") < y("Turn off the Lights"), "{:?}", labels(&t));
}
#[test]
fn a_box_in_the_hand_lands_in_the_gap() {
    let mut t = lined();
    t.write("delay 10 s");
    t.key(Key::Escape);
    // Before the first one: up over it.
    let (a, b) = (at(&t, "delay 10 seconds"), at(&t, "Turn on the Lights"));
    carry(&mut t, a.center(), b.center() - egui::vec2(0.0, 12.0));
    assert_eq!(t.steps()[0]["steps"][0]["text"], "delay 10 seconds", "{}", t.text());
    assert!(at(&t, "delay 10 seconds").top() < at(&t, "Turn on the Lights").top());
    // Out of the If, to the end of everything: one column to the left and below.
    let (a, x) = (at(&t, "delay 10 seconds"), at(&t, IF));
    carry(&mut t, a.center(), egui::pos2(x.center().x, x.bottom() + 130.0));
    assert_eq!(outline(&t.steps()), "if(action) action", "{}", t.text());
    // Into No, which has no Else yet.
    let (a, no) = (at(&t, "delay 10 seconds"), at(&t, &format!("{IF}: No")));
    let to = egui::pos2(at(&t, "Turn on the Lights").center().x, no.center().y + 60.0);
    carry(&mut t, a.center(), to);
    assert_eq!(outline(&t.steps()), "if(action) else(action)", "{}", t.text());
    // An If takes all of it along, and never lands in itself.
    let n = t.calls("programming", "move_step").len();
    let x = at(&t, IF);
    let to = at(&t, "Turn on the Lights").center();
    carry(&mut t, x.center(), to);
    assert_eq!(outline(&t.steps()), "if(action) else(action)");
    assert_eq!(t.calls("programming", "move_step").len(), n, "back where it was: nothing to do");
}
#[test]
fn the_keyboard_is_with_the_boxes_after_a_click() {
    let mut t = lined();
    // A line for No, and the next one goes there too: the Else made for it is nothing to select.
    t.click(&format!("{IF}: No"));
    t.write("turn off hall lights");
    assert_eq!(t.count("Pick another action"), 1, "the new line is selected, not its Else: {:?}", labels(&t));
    t.write("stop");
    assert_eq!(outline(&t.steps()), "if(action) else(action action)", "{}", t.text());
    t.key(Key::Escape);
    let p = at(&t, "Turn off the Lights").center();
    t.b.h.hover_at(p); t.b.h.step();
    button(&mut t, p, true);
    button(&mut t, p, false);
    t.key(Key::ArrowUp);
    t.key(Key::ArrowUp);
    t.key(Key::ArrowDown);
    t.key(Key::Delete);
    t.wait();
    assert_eq!(outline(&t.steps()), "if else(action action)", "up to the If, down to its first line, gone: {}", t.text());
    // Enter asks for the next line, and Escape puts that away again.
    t.key(Key::Enter);
    assert!(t.sees("New line"));
    t.key(Key::Escape);
    assert!(!t.sees("New line"));
}
#[test]
fn escape_puts_a_box_back() {
    let mut t = lined();
    t.key(Key::Escape);
    let (a, x) = (at(&t, "Turn on the Lights"), at(&t, IF));
    t.b.h.hover_at(a.center()); t.b.h.step();
    button(&mut t, a.center(), true);
    for i in 1..=6 { t.b.h.hover_at(a.center() + (egui::pos2(x.center().x, x.bottom() + 130.0) - a.center()) * (i as f32 / 6.0)); t.b.h.step() }
    t.key(Key::Escape);
    button(&mut t, x.center(), false);
    t.wait();
    assert_eq!(outline(&t.steps()), "if(action)");
    assert!(t.calls("programming", "move_step").is_empty());
}
#[test]
fn a_line_is_cut_and_pulled_again() {
    let mut t = lined();
    t.key(Key::Escape);
    let on = |t: &T| t.steps()[0]["steps"][0]["enabled"].as_bool().unwrap();
    // The line comes in at the left of its box.
    let b = at(&t, "Turn on the Lights");
    let p = b.left_top() + egui::vec2(-20.0, 21.0);
    t.b.h.hover_at(p); t.b.h.step();
    button(&mut t, p, true);
    button(&mut t, p, false);
    t.key(Key::Delete);
    t.wait();
    assert!(!on(&t), "cut is switched off, not deleted: {}", t.text());
    t.key(Key::Delete);
    t.wait();
    assert_eq!(outline(&t.steps()), "if(action)", "still there");
    let (yes, b) = (at(&t, &format!("{IF}: Yes")).right_center() - egui::vec2(8.0, 0.0), at(&t, "Turn on the Lights"));
    carry(&mut t, yes, b.center());
    assert!(on(&t), "pulled again it is on: {}", t.text());
    assert!(t.calls("programming", "move_step").is_empty());
}
#[test]
fn a_line_let_go_in_the_open_asks_what_happens() {
    let mut t = lined();
    t.write("delay 10 s");
    t.key(Key::Escape);
    // Between the two boxes of Yes.
    let (yes, a, b) = (at(&t, &format!("{IF}: Yes")).right_center() - egui::vec2(8.0, 0.0), at(&t, "Turn on the Lights"), at(&t, "delay 10 seconds"));
    carry(&mut t, yes, egui::pos2(a.left() - 12.0, (a.bottom() + b.top()) / 2.0));
    assert!(t.sees("New line"), "{:?}", labels(&t));
    t.write("lock front door");
    let l: Vec<String> = t.steps()[0]["steps"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap().to_string()).collect();
    assert_eq!(l[1], LOCK, "{l:?}");
    // A line onto a box that hangs somewhere else brings it here.
    t.key(Key::Escape);
    let (out, b) = (at(&t, "When Away changes: out").right_center() - egui::vec2(8.0, 0.0), at(&t, "Lock the Front Door"));
    carry(&mut t, out, b.center());
    assert_eq!(outline(&t.steps()), "if(action action) action", "{}", t.text());
    // Nothing is asked twice, and Undo goes back one hand at a time.
    let ops = t.world().ops.clone();
    t.world().undo.undo(&ops);
    t.wait();
    assert_eq!(outline(&t.steps()), "if(action action action)");
}
#[test]
fn an_action_from_the_right_lands_where_the_gap_is() {
    let mut t = lined();
    t.key(Key::Escape);
    let a = Action { device: 0, key: "flow.stop".into(), values: json!({}), kind: StepKind::Stop, sentence: "Stop".into(), ..Default::default() };
    let b = at(&t, "Turn on the Lights");
    let p = b.left_top() + egui::vec2(10.0, -6.0);
    t.b.h.hover_at(p + egui::vec2(200.0, 300.0)); t.b.h.step();
    button(&mut t, p + egui::vec2(200.0, 300.0), true);
    kit::drag::lift(&t.b.h.ctx, kit::drag::Held::new("action", vec![], "Stop", StepKind::Stop.icon()).with(a));
    for i in 0..10 { t.b.h.hover_at(p + egui::vec2(200.0, 300.0) * (1.0 - i as f32 / 9.0)); t.b.h.step() }
    button(&mut t, p, false);
    t.wait();
    let l: Vec<String> = t.steps()[0]["steps"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap().to_string()).collect();
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(l[1].contains("Lights"), "the Stop came first: {l:?}");
}
/// Composer: with Shift held, what comes from the right takes the place of the line it is dropped on.
#[test]
fn shift_and_drag_replaces_a_line() {
    let mut t = T::away();
    t.line("if away");
    t.click("After");
    t.line("lock front door");
    t.write("delay 5 s");
    let stop = || Action { device: 0, key: "flow.stop".into(), values: json!({}), kind: StepKind::Stop, sentence: "Stop".into(), ..Default::default() };
    let iff = t.steps()[0]["text"].as_str().unwrap().to_string();
    let drop = |t: &mut T, on: &str| {
        let p = at(t, on).center();
        t.b.h.hover_at(p + egui::vec2(100.0, 300.0)); t.b.h.step();
        button(t, p + egui::vec2(100.0, 300.0), true);
        kit::drag::lift(&t.b.h.ctx, kit::drag::Held::new("action", vec![], "Stop", StepKind::Stop.icon()).with(stop()));
        t.b.h.event(Event::ModifiersChanged(Modifiers::SHIFT));
        for i in 0..10 { t.b.h.hover_at(p + egui::vec2(100.0, 300.0) * (1.0 - i as f32 / 9.0)); t.b.h.step() }
        button(t, p, false);
        t.b.h.event(Event::ModifiersChanged(Modifiers::NONE));
        t.wait();
    };
    drop(&mut t, LOCK);
    assert_eq!(t.calls("programming", "update_step").len(), 1);
    assert_eq!((outline(&t.steps()).as_str(), t.steps()[1]["text"].as_str().unwrap().contains("top")), ("if action action", true), "{}", t.text());
    // A command is no conditional: nothing changes.
    drop(&mut t, &iff);
    assert_eq!(t.calls("programming", "update_step").len(), 1);
    assert_eq!(outline(&t.steps()), "if action action");
}
/// Find Next goes from line to line, Replace changes the one that stands there, Replace All the rest.
#[test]
fn find_and_replace_goes_line_by_line() {
    let mut t = T::away();
    t.line("turn on hall lights");
    t.write("turn off hall lights");
    let first = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(&first);
    t.mods(Modifiers::COMMAND, Key::R);
    assert!(t.sees(&format!("1 of 2: {first}")), "{:?}", labels(&t));
    t.click("Another one of the same type");
    t.b.h.run_steps(4);
    t.click("Sink Light");
    t.wait();
    t.click("Replace");
    t.wait();
    assert!(t.text().contains("Turn on the Kitchen->Sink Light") && t.text().contains("Turn off the Hall->Lights"), "{}", t.text());
    t.click("Find Next");
    assert!(t.sees("1 of 1: Turn off the Hall->Lights"), "{:?}", labels(&t));
    t.click("Replace All");
    t.wait();
    assert!(!t.text().contains("Hall->Lights"), "{}", t.text());
    t.click("Close");
    let ops = t.world().ops.clone();
    t.world().undo.undo(&ops);
    t.wait();
    assert!(t.text().contains("Turn off the Hall->Lights"), "{}", t.text());
}
/// Opened from another page, one after the other: the marked event is the one whose script is shown.
#[test]
fn the_marked_event_is_the_open_one() {
    use egui_kittest::kittest::NodeT;
    let mut t = T::new();
    let l = [70, 60, 50, 21, 10].iter().map(|i| t.ask("events", json!({ "id": i }))["events"].as_array().unwrap().clone()).find(|l| l.len() > 1).unwrap();
    for e in [&l[0], &l[1], &l[0]] {
        let (id, short) = (e["id"].as_i64().unwrap(), e["short"].as_str().unwrap());
        t.send(Msg::OpenScript { event: EventRef { device: e["device"].as_i64().unwrap(), event: id, variable: None, title: e["text"].as_str().unwrap().into() }, step: None });
        let on: Vec<String> = t.h.root().children_recursive().filter(|n| n.accesskit_node().toggled().is_some_and(|t| format!("{t:?}") == "True")).filter_map(|n| n.accesskit_node().label()).collect();
        assert!(on.iter().any(|x| x == short), "{short}: {on:?}");
        assert!(l.iter().take(2).filter(|x| x["short"] != short).all(|x| !on.iter().any(|o| *o == x["short"].as_str().unwrap())), "{short}: {on:?}");
    }
}
/// An Else goes with its If, and says so.
#[test]
fn an_else_does_not_move_alone() {
    let mut t = T::away();
    t.line("if away");
    t.write("stop");
    t.click("Else");
    let was = t.text();
    t.click("Else");
    t.mods(Modifiers::COMMAND, Key::U);
    assert_eq!((t.text(), t.calls("programming", "move_step").len()), (was, 0));
}
#[test]
fn and_or_open_at_the_if_and_contents_can_be_put_away() {
    let mut t = lined();
    t.key(Key::Escape);
    t.click(IF);
    t.click("And");
    t.write("away");
    assert!(t.steps()[0]["test"]["all"].is_array(), "{}", t.text());
    let name = labels(&t).into_iter().find(|l| l.starts_with("If ") && !l.contains(':')).unwrap();
    t.click(&format!("Show less: {name}"));
    t.b.h.run_steps(10);
    assert!(!t.sees("Turn on the Lights"));
    // Going to a line that is put away opens it again.
    let step = t.steps()[0]["steps"][0]["id"].as_i64().unwrap();
    t.send(Msg::OpenScript { event: EventRef { device: AWAY.0, event: AWAY.1, variable: None, title: String::new() }, step: Some(step) });
    t.b.h.run_steps(10);
}

// ------------------------------------------------------------------------------ what do you want it to do

/// One lock line, as the AI would draft it: the XML, and what the script of "Away changes" is before.
fn drafted() -> (Value, Value) {
    let mut h = Sample::default();
    let mark = h.run("script", &json!({ "device": AWAY.0, "event": AWAY.1 })).unwrap()["mark"].clone();
    h.run("add_step", &json!({ "device": AWAY.0, "event": AWAY.1, "parent": 0, "before": 0, "action": { "device": 50, "key": "cmd:LOCK" } })).unwrap();
    (h.run("export", &json!({ "device": AWAY.0, "event": AWAY.1 })).unwrap()["xml"].clone(), mark)
}
/// An AI that is ready, and has drafted one line for the event "Away changes".
fn with_ai(needs: Value) -> T {
    let (xml, mark) = drafted();
    let done = json!({ "id": 1, "state": "done", "ai": "Claude", "said": "It locks the door.", "talk": [{ "who": "person", "text": "Lock up when we leave" }, { "who": "ai", "text": "It locks the door." }], "needs": needs,
        "drafts": [{ "device": AWAY.0, "event": AWAY.1, "title": "When Away changes", "replace": false, "lines": [{ "text": LOCK, "depth": 0 }], "xml": xml, "mark": mark, "has": 0, "warnings": [] }] });
    let idle = json!({ "id": 0, "state": "idle" });
    let now = Arc::new(Mutex::new(idle.clone()));
    let (a, b, c) = (now.clone(), now.clone(), now);
    T::with(|r| r.on("ai", "list", |_| Ok(json!({ "ready": true, "says": "" })))
        .on("programming", "ai", move |_| Ok(a.lock().unwrap().clone()))
        .on("programming", "ai_ask", move |_| { *b.lock().unwrap() = done.clone(); Ok(done.clone()) })
        .on("programming", "ai_drop", move |_| { let mut v = c.lock().unwrap(); (v["drafts"], v["needs"]) = (json!([]), json!([])); Ok(v.clone()) }))
}
fn wish(t: &mut T) {
    t.click("Say what should happen");
    t.b.h.event(Event::Text("Lock up when we leave".into()));
    t.settle();
    t.click("Draft It");
    t.wait();
}
/// A window beside another one: the pane keeps its name, and no line of the way by hand is cut off.
#[test]
fn a_narrow_window_cuts_no_title_and_no_step() {
    let mut t = with_ai(json!([]));
    t.h.set_size(egui::vec2(640.0, 760.0));
    t.wait();
    assert!(t.sees("Device Events") && t.sees("Has a script"), "the switch keeps its name for a screen reader: {:?}", t.names());
    let cut = t.shortened();
    assert!(!cut.iter().any(|c| c == "Device Events" || c.starts_with("2. ")), "{cut:?}");
    let (step, wide) = (t.rect("2. Device Actions: pick a device, then what it should do.", 0), t.h.ctx.content_rect());
    assert!(step.right() <= wide.right(), "{step:?} in {wide:?}");
}
/// The easy way to begin: said in plain words, seen line by line, and only then written.
#[test]
fn a_wish_is_shown_first_and_written_only_on_accept() {
    let mut t = with_ai(json!([]));
    assert!(t.sees("Or by hand") && t.sees("1. Device Events: pick a device, then its event."), "{:?}", t.names());
    wish(&mut t);
    assert_eq!(t.calls("programming", "ai_ask")[0], json!({ "text": "Lock up when we leave", "files": [], "more": false }));
    assert!(t.sees("When Away changes") && t.sees(LOCK) && t.sees("Not in the house yet."), "{:?}", t.names());
    assert!(!t.asked("programming", "paste") && t.text().is_empty(), "nothing before the yes");
    t.click("Accept");
    t.wait();
    assert_eq!(t.text(), LOCK);
    assert_eq!(t.world().shared.event.as_ref().map(|e| (e.device, e.event)), Some(AWAY), "what was accepted is open");
    assert!(t.sees("Type a line"), "{:?}", t.names());
    let ops = t.world().ops.clone();
    t.world().undo.undo(&ops);
    t.wait();
    assert_eq!(t.text(), "", "one step takes it out");
    t.world().undo.redo(&ops);
    t.wait();
    assert_eq!(t.text(), LOCK);
}
#[test]
fn a_wish_that_is_refused_leaves_nothing() {
    let mut t = with_ai(json!([]));
    wish(&mut t);
    t.click("Refuse");
    t.wait();
    assert!(t.asked("programming", "ai_drop") && !t.asked("programming", "paste") && t.text().is_empty());
    assert!(!t.sees(LOCK) && t.sees("It locks the door."), "the talk stays, to say what should be different: {:?}", t.names());
}
/// What the AI cannot make is a button and not a sentence.
#[test]
fn what_a_wish_needs_first_has_a_button() {
    let mut t = with_ai(json!([{ "kind": "timer", "name": "Porch Off", "why": "To turn it off later" }]));
    wish(&mut t);
    t.click("Add Timer...");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Run(c) if c == "actions.timer")));
    t.click("Go On");
    t.wait();
    assert_eq!(t.calls("programming", "ai_ask")[1]["more"], true);
}
/// The script was changed after it was drafted: what is written would not be what was shown.
#[test]
fn a_draft_for_a_script_that_changed_is_not_written() {
    let mut t = with_ai(json!([]));
    wish(&mut t);
    t.house.lock().unwrap().run("add_step", &json!({ "device": AWAY.0, "event": AWAY.1, "parent": 0, "before": 0, "action": { "device": 0, "key": "flow.stop" } })).unwrap();
    let was = t.text();
    t.click("Accept");
    t.wait();
    assert_eq!(t.text(), was);
    assert!(t.names().iter().any(|n| n.contains("Somebody else changed this script")) && t.sees(LOCK), "{:?}", t.names());
}

// ------------------------------------------------------------------------------ ways out of a warning

/// The rows of the script with this in their text.
fn row_with(t: &T, part: &str) -> String { t.names().into_iter().find(|n| n.contains(part)).unwrap_or_else(|| panic!("{part}: {:?}", t.names())) }
#[test]
fn a_line_of_a_gone_device_leads_to_a_new_one() {
    let mut t = T::away();
    t.line("lock front door");
    let mut l = t.ask("script", json!({ "device": AWAY.0, "event": AWAY.1 }))["lines"].clone();
    l[0]["device"] = json!(999);
    t.house.lock().unwrap().run("restore", &json!({ "device": AWAY.0, "event": AWAY.1, "script": l })).unwrap();
    t.world().ops.refresh("programming");
    t.wait();
    let row = t.steps()[0]["text"].as_str().unwrap().to_string();
    t.click(&row);
    t.click("Point it at another one...");
    t.wait();
    assert!(t.sees("Find and Replace") && t.names().iter().any(|n| n.starts_with("The project no longer has it.")), "{:?}", t.names());
    t.click("What takes its place");
    t.click("Front Door");
    t.click("Replace All");
    t.wait();
    assert_eq!(t.text(), LOCK);
}
#[test]
fn a_long_delay_offers_a_timer() {
    let mut t = T::away();
    t.line("delay 5 minutes");
    t.write("lock front door");
    let delay = row_with(&t, "5 minutes");
    t.click(&delay);
    t.click("Use a timer instead...");
    let sent = t.world().sent.iter().find_map(|m| if let Msg::Other { to: "actions", what: "timer", data } = m { Some(data.clone()) } else { None }).expect("the window for a timer");
    let step = t.steps()[0]["id"].clone();
    assert_eq!((&sent["ms"], &sent["name"], &sent["action"]["move"]["step"], &sent["action"]["move"]["device"]), (&json!(300_000), &json!("After Away changes"), &step, &json!(AWAY.0)));
    assert!(sent["text"].as_str().unwrap().starts_with("1 line"));
}
/// "Day time" alone says nothing about this house.
#[test]
fn night_says_when_it_is_here_today() {
    let mut t = T::with(|r| r.on("agents", "sun", |_| Ok(json!({ "sunrise": { "hour": 7, "min": 12 }, "sunset": { "hour": 17, "min": 14 } })))).to_away();
    t.line("if night time");
    t.wait();
    assert!(t.sees("Night is from sunset to sunrise, today until 7:12 AM and from 5:14 PM."), "{} {:?}", t.text(), t.names());
}
/// View > Script Changes and Find > Script Changes were two lists: now it is one, with what other programs changed.
#[test]
fn earlier_versions_are_those_of_the_whole_history() {
    let mut t = T::with(|r| r.on("find", "history", |a| Ok(json!({ "history": [{ "at": 1_700_000_100_000u64, "device": a["device"], "event": a["event"], "version": "new", "steps": 3, "what": "changed" }, { "at": 1_700_000_000_000u64, "device": a["device"], "event": a["event"], "version": "old", "steps": 1, "what": "first seen" }] })))
        .on("find", "compare", |a| Ok(json!({ "lines": if a["before"] == a["after"] { json!([{ "mark": "", "text": "Stop" }]) } else { json!([{ "mark": "-", "text": "Lock it" }, { "mark": "", "text": "Stop" }]) } })))
        .on("find", "restore", |a| Ok(json!({ "changed": 1, "undo": [{ "area": "find", "op": "restore", "args": { "scripts": [{ "device": 1, "event": 1, "version": "new" }] } }], "redo": [{ "area": "find", "op": "restore", "args": a }] })))).to_away();
    t.world().outbox.push(Msg::Run("script.versions".into()));
    t.wait();
    let old = row_with(&t, "As it was when the history began");
    assert!(old.contains(", 2023"), "a date, not \"800 days ago\": {old}");
    t.click(&old);
    assert!(t.sees("- Lock it"), "{:?}", t.names());
    t.click("Restore This Version");
    t.wait();
    assert_eq!(t.calls("find", "restore"), [json!({ "scripts": [{ "device": AWAY.0, "event": AWAY.1, "version": "old" }] })]);
    assert_eq!(t.world().undo.next_undo(), Some("restore an earlier version"));
}
/// When it is written on a controller that only lets look, there is nothing to press.
#[test]
fn a_draft_cannot_be_accepted_when_only_looking() {
    let (xml, mark) = drafted();
    let now = json!({ "id": 1, "state": "done", "ai": "Claude", "talk": [{ "who": "person", "text": "x" }], "drafts": [{ "device": AWAY.0, "event": AWAY.1, "title": "When Away changes", "lines": [{ "text": LOCK, "depth": 0 }], "xml": xml, "mark": mark }] });
    let mut t = T::with(|mut r| { r.status["read_only"] = json!(true); r.on("programming", "ai", move |_| Ok(now.clone())) });
    t.wait();
    assert!(t.sees(LOCK), "{:?}", t.names());
    t.click("Accept");
    t.wait();
    assert!(!t.asked("programming", "paste") && t.text().is_empty());
}

/// In a window of 900 x 600 nothing is cut off at the right, and nothing lies on something else.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut t = T::small();
    t.wait();
    let cut = t.cut_anywhere(&[&[], &["Has a script"]]);
    assert!(cut.is_empty(), "{cut:#?}");
    let mut t = T::small().to_away();
    let cut = t.cut_anywhere(&[&[]]);
    assert!(cut.is_empty(), "{cut:#?}");
}

/// The selected device was deleted: the title under the tree says what stands there, without the gap where the name was.
#[test]
fn the_events_of_a_deleted_device_have_a_plain_title() {
    let gone = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let g = gone.clone();
    fn without(v: &mut Value) { match v { Value::Array(a) => { a.retain(|x| x["name"] != "Front Door"); a.iter_mut().for_each(without) } Value::Object(o) => o.values_mut().for_each(without), _ => {} } }
    let mut t = T::with(|r| r.on("programming", "tree", move |a| { let mut v = Sample::default().run("tree", a)?; if g.load(std::sync::atomic::Ordering::Relaxed) { without(&mut v) } Ok(v) }));
    if !t.sees("Front Door") { t.click("Hall"); t.key(Key::ArrowRight); }
    t.click("Front Door"); t.wait();
    assert!(t.names().iter().any(|n| n.ends_with("Front Door Events")), "{:?}", t.names());
    gone.store(true, std::sync::atomic::Ordering::Relaxed);
    t.world().ops.refresh("programming"); t.wait();
    let names = t.names();
    assert!(!names.iter().any(|n| n.starts_with(" Events")) && !names.iter().any(|n| n.contains("Front Door Events")), "{names:?}");
}
