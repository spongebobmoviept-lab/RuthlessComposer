//! The pieces every page shares: a switch that does not jump, a typed name, what a page is for, the key of a button, the
//! box for a question to an AI.
use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use kit::ask::AskLook;
use kit::progress::Stop;
use kit::talk::{Ear, Talk};
use kit::{About, Ask, AskBox, Icon, Progress, Table, Waits, controls, keys};
use std::path::PathBuf;

fn harness<S: 'static>(state: S, f: impl FnMut(&mut egui::Ui, &mut S) + 'static) -> Harness<'static, S> { Harness::builder().with_step_dt(0.1).with_size(vec2(700.0, 500.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(f, state) }
fn sees<S>(h: &Harness<S>, text: &str) -> bool { h.query_all_by_label(text).next().is_some() || h.root().children_recursive().any(|n| n.accesskit_node().value().is_some_and(|v| v == text)) }

/// The light, what the page asked of it, and what the switch showed in every frame.
#[derive(Default)]
struct Light { on: bool, waits: Waits<i64, bool>, sent: Vec<bool>, shown: Vec<bool>, refuse: bool }
fn light() -> Harness<'static, Light> {
    harness(Light::default(), |ui, s: &mut Light| {
        if let Some(on) = s.waits.switch(ui, 7, s.on, "", "Lamp on") { s.sent.push(on) }
        if std::mem::take(&mut s.refuse) { s.waits.drop(&7) }
        s.shown.push(s.waits.now(ui.ctx(), &7, s.on));
    })
}
#[test]
fn a_switch_flips_once() {
    let mut h = light();
    h.run_steps(2);
    h.state_mut().shown.clear();
    h.get_by_label("Lamp on").click();
    // The light says nothing for a second, then it reports.
    h.run_steps(10);
    h.state_mut().on = true;
    h.run_steps(5);
    let shown = &h.state().shown;
    assert_eq!(shown.windows(2).filter(|w| w[0] != w[1]).count(), 1, "off, on, and never back: {shown:?}");
    assert_eq!(h.state().sent, [true]);
    // Switched off at the light itself: shown at once.
    h.state_mut().on = false;
    h.run_steps(1);
    assert_eq!(h.state().shown.last(), Some(&false));
}
#[test]
fn a_switch_nobody_answers_goes_back() {
    let mut h = light();
    h.run_steps(2);
    h.get_by_label("Lamp on").click();
    h.run_steps(35);
    assert_eq!(h.state().shown.last(), Some(&true), "it waits");
    h.run_steps(10);
    assert_eq!(h.state().shown.last(), Some(&false), "after four seconds the report counts");
    // Refused: back at once.
    h.get_by_label("Lamp on").click();
    h.run_steps(3);
    assert_eq!(h.state().shown.last(), Some(&true));
    h.state_mut().refuse = true;
    h.run_steps(2);
    assert_eq!(h.state().shown.last(), Some(&false));
}
#[test]
fn on_and_off_again_does_not_jump_when_the_first_report_comes() {
    let mut h = light();
    h.run_steps(2);
    h.get_by_label("Lamp on").click();
    h.run_steps(2);
    h.get_by_label("Lamp on").click();
    h.run_steps(2);
    h.state_mut().shown.clear();
    // The light tells of the first click only now, then of the second.
    h.state_mut().on = true;
    h.run_steps(4);
    h.state_mut().on = false;
    h.run_steps(4);
    assert_eq!(h.state().sent, [true, false]);
    assert!(h.state().shown.iter().all(|on| !on), "{:?}", h.state().shown);
}

#[test]
fn a_name_is_typed_before_it_is_gone() {
    let mut h = harness((Some(Ask::typed("Erase the controller", "Everything on it goes.", "Lake House", "Erase", 5)), None), |ui, s: &mut (Option<Ask<i32>>, Option<i32>)| if let Some((n, _)) = Ask::show(&mut s.0, ui.ctx()) { s.1 = Some(n) });
    h.run_steps(3);
    h.get_by_label("Erase").click();
    h.run_steps(3);
    assert_eq!(h.state().1, None, "nothing was typed");
    h.get_by_label("Its name").focus();
    h.run_steps(2);
    h.get_by_label("Its name").type_text("lake mouse");
    h.run_steps(3);
    assert!(sees(&h, "That is not its name."));
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("Its name").type_text("lake house ");
    h.run_steps(3);
    // Enter does not erase anything.
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().1, None);
    h.get_by_label("Erase").click();
    h.run_steps(3);
    assert_eq!(h.state().1, Some(5));
}

const PING: About = About { icon: Icon::Gauge, title: "Ping", what: "Asks a device again and again whether it is there.", when: "Something drops out now and then.", example: "Leave it running on the address of a TV.", get: "" };
#[test]
fn a_page_says_what_it_is_for() {
    let mut h = harness((), |ui, _| PING.line(ui));
    h.run_steps(2);
    assert!(!sees(&h, "Something drops out now and then."));
    h.get_by_label("What Ping is for").click();
    h.run_steps(3);
    assert!(sees(&h, "Something drops out now and then.") && sees(&h, "Example") && !sees(&h, "What you get"), "a part without words is left out");
    h.get_by_label("What Ping is for").click();
    h.run_steps(3);
    assert!(!sees(&h, "Something drops out now and then."));
    let mut h = harness(None, |ui, s: &mut Option<usize>| if let Some(i) = PING.fill(ui, &[(Icon::Play, "Start"), (Icon::Search, "Pick a device")]) { *s = Some(i) });
    h.run_steps(2);
    assert!(sees(&h, PING.what) && sees(&h, PING.when) && sees(&h, PING.example));
    h.get_by_label("Pick a device").click();
    h.run_steps(2);
    assert_eq!(*h.state(), Some(1));
}

#[test]
fn slow_work_can_be_stopped() {
    let mut h = harness(false, |ui, s: &mut bool| {
        let p = Progress { title: "Patches", now: "Reading the list", done: 1, total: 4, secs: 5.0, last: Some(12.0), ..Default::default() };
        p.show(ui);
        if (Progress { title: "Patches", stop: Stop::Yes, ..p }).show(ui) { *s = true }
    });
    h.run_steps(2);
    assert!(sees(&h, "Patches: Reading the list") && sees(&h, "1 of 4, 5 s so far, about 9 s left. Last time it took 12 s."));
    assert!(sees(&h, "You can leave this page. It goes on, and a message tells you when it is done."));
    // Only one of the two has the button.
    h.get_by_label("Stop").click();
    h.run_steps(2);
    assert!(*h.state());
}

#[test]
fn a_button_shows_its_key() {
    let mut h = harness((), |ui, _| {
        let key = |id: &str, title: &str, keys: &str| keys::Key { id: id.into(), title: title.into(), keys: keys.into() };
        keys::know(ui.ctx(), [key("page.rename", "Rename...", "F2"), key("page.add", "Add device", "Ctrl+N"), key("a.x", "Copy", "Ctrl+C"), key("b.x", "Copy", "Ctrl+D"), key("c.x", "Close", "")]);
        for t in ["Rename", "Copy", "Close"] { controls::button(ui, Icon::None, t); }
        controls::icon_button(ui, Icon::Add, "Add device");
    });
    let rest = |h: &mut Harness<()>, on: &str| { let p = h.get_all_by_label(on).next().unwrap().rect().center(); h.hover_at(p); h.run_steps(12) };
    rest(&mut h, "Rename");
    assert!(sees(&h, "F2"));
    rest(&mut h, "Add device");
    assert!(sees(&h, "Ctrl+N") && !sees(&h, "F2"));
    // Two commands of one name with other keys: better none than the wrong one.
    rest(&mut h, "Copy");
    assert!(!sees(&h, "Ctrl+C") && !sees(&h, "Ctrl+D") && !sees(&h, "Key"));
    assert_eq!((keys::of(&h.ctx, "a.x").as_deref(), keys::of(&h.ctx, "c.x")), (Some("Ctrl+C"), None));
}

#[test]
fn the_state_stands_beside_the_kind() {
    let mut h = harness(Table::default(), |ui, t: &mut Table| {
        const COLS: &[kit::Column] = &[kit::Column::new("name", "Name", 200.0)];
        let light = kit::Kind::named("dimmer").unwrap();
        t.view(COLS, 2, |r| r as i64 + 1).icon(|_| light.look()).mark(|r| (r == 1).then_some((Icon::Offline, "Offline"))).text(|r, _| ["Pendants", "Cans"][r].into()).show(ui);
    });
    h.run_steps(2);
    let value = |h: &Harness<Table>, n: &str| h.get_by_label(n).accesskit_node().value();
    assert_eq!((value(&h, "Pendants"), value(&h, "Cans").as_deref()), (None, Some("Offline")));
}

#[test]
fn a_question_takes_words_and_files_along() {
    let mut h = harness((AskBox::default(), Vec::new()), |ui, s: &mut (AskBox, Vec<(String, Vec<PathBuf>)>)| if s.0.show(ui, &AskLook { send: "Ask", ..Default::default() }) { s.1.push(s.0.take()) });
    h.run_steps(2);
    h.get_by_label("Ask").click();
    h.run_steps(2);
    assert!(h.state().1.is_empty(), "nothing to send yet");
    h.state_mut().0.add(["/x/Offer.pdf", "/x/Scope.docx", "/x/Offer.pdf"].map(PathBuf::from));
    h.get_by_label("Question").focus();
    h.run_steps(2);
    h.get_by_label("Question").type_text("Lights off at night");
    h.run_steps(2);
    h.get_by_label("Take Scope.docx out").click();
    h.run_steps(2);
    h.get_by_label("Question").focus();
    h.run_steps(1);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().1, [("Lights off at night".to_string(), vec![PathBuf::from("/x/Offer.pdf")])]);
    assert!(h.state().0.is_empty());
    h.get_by_label("Add files...").click();
    h.run_steps(3);
    assert!(sees(&h, "Add files to the question"));
}
#[test]
fn without_a_recognizer_the_button_says_what_is_missing() {
    let why = Ear::find_in(&[], None).unwrap_err();
    assert!(why.contains("whisper.cpp"), "{why}");
    let told = why.clone();
    let mut h = harness(AskBox::with(Talk::with(Err(why))), |ui, s: &mut AskBox| { s.show(ui, &AskLook::default()); kit::end_frame(ui.ctx()) });
    h.run_steps(2);
    h.get_by_label("Talk").click();
    h.run_steps(3);
    assert!(sees(&h, &told));
}
/// With stand-ins for the microphone and for whisper.cpp.
#[cfg(target_os = "linux")]
#[test]
fn what_is_said_stands_in_the_box() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("talk");
    let models = dir.join("home/.local/share/c4composer/speech");
    std::fs::create_dir_all(&models).unwrap();
    let tool = |name: &str, does: &str| { let p = dir.join(name); std::fs::write(&p, format!("#!/bin/sh\n{does}\n")).unwrap(); std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap() };
    // Records until it is stopped.
    tool("arecord", "head -c 64000 /dev/zero; exec sleep 60");
    // Takes the recording only when it is a whole sound file, and notes noise as the real one does.
    tool("whisper-cli", "[ \"$1\" = -m ] && [ -f \"$2\" ] && [ \"$3\" = -f ] && [ \"$(head -c 4 \"$4\")\" = RIFF ] && [ $(wc -c < \"$4\") -gt 16000 ] && echo ' [BLANK_AUDIO] dim the kitchen'");
    let home = dir.join("home");
    let _ = std::fs::remove_file(models.join("ggml-base.bin"));
    assert!(Ear::find_in(std::slice::from_ref(&dir), Some(&home)).unwrap_err().contains("language file"));
    std::fs::write(models.join("ggml-base.bin"), "x").unwrap();
    let ear = Ear::find_in(std::slice::from_ref(&dir), Some(&home)).unwrap();
    let mut h = harness({ let mut a = AskBox::with(Talk::with(Ok(ear))); a.text = "At night".into(); a }, |ui, s: &mut AskBox| { s.show(ui, &AskLook::default()); kit::end_frame(ui.ctx()) });
    h.run_steps(2);
    h.get_by_label("Talk").click();
    h.run_steps(2);
    assert!(h.state().talk.listens());
    std::thread::sleep(std::time::Duration::from_millis(300));
    h.get_by_label("Done talking").click();
    for _ in 0..200 { h.step(); if h.state().text != "At night" { break } std::thread::sleep(std::time::Duration::from_millis(10)) }
    assert_eq!(h.state().text, "At night dim the kitchen");
}
