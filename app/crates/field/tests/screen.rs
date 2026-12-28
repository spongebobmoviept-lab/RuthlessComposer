//! Works the screen like a person, with the real service behind it and a GitHub on this computer.
#[path = "fake.rs"]
mod fake;
use area::record::Recording;
use area::testing::Bench;
use area::{Msg, json};
use egui_kittest::kittest::Queryable;
use fake::*;
use field::report::{Kind, Report};
use field::service::{OPS, Service};
use std::sync::Arc;
use std::time::Duration;

fn bench(s: &Arc<Service>) -> Bench {
    let mut r = Recording::default();
    for o in OPS { let s = s.clone(); r = r.on("field", o.name, move |a| s.call(o.name, a.clone())); }
    let mut t = Bench::sized(field::module_on(s.clone()), r, 1280.0, 1000.0);
    t.settle();
    t
}
fn type_in(t: &mut Bench, name: &str, text: &str) { t.h.get_all_by_label(name).last().unwrap().click(); t.settle(); t.h.event(egui::Event::Text(text.into())); t.settle(); }
fn tab(t: &mut Bench, name: &str) { t.h.get_all_by_label(name).next().unwrap().click(); t.settle() }
fn has(t: &Bench, part: &str) -> bool { t.h.query_all_by_label_contains(part).next().is_some() }

#[test]
fn write_look_send() {
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    s.know(vec![("Quagga Den".into(), "Room")], vec![], "3.4.2", true).unwrap();
    let mut t = bench(&s);
    t.click("See what will be sent");
    assert!(!t.asked("field", "report_prepare"), "off until something is written");
    type_in(&mut t, "Describe the problem", "Quagga Den does not open");
    t.click("See what will be sent");
    assert_eq!(t.calls("field", "report_prepare"), [json!({ "note": "Quagga Den does not open" })]);
    assert_eq!(f.count("POST", ""), 0);
    t.click("Log"); t.click("Text");
    t.click("Send");
    assert!(t.sees("Sent as issue 1"));
    assert_eq!(f.hub.lock().unwrap().issues[0]["title"], "Room 1 does not open");
    assert!(t.sees("Copy link") && t.sees("Room 1 does not open"));
}
#[test]
fn changing_the_note_takes_the_old_preview_away() {
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    let mut t = bench(&s);
    type_in(&mut t, "Describe the problem", "one");
    t.click("See what will be sent");
    assert!(t.sees("Send"));
    type_in(&mut t, "Describe the problem", " two");
    assert!(!t.sees("Send"));
}
#[test]
fn sign_in_with_a_code_and_choose_the_repository() {
    let (d, f) = (dir(), Fake::new());
    let s = service(&d, &f.url, &Chain::default());
    let mut t = bench(&s);
    t.click("Connect GitHub");
    t.click("Use this one");
    assert!(!t.asked("field", "github_repository"), "not before signing in");
    t.click("Connect with a code");
    assert!(t.sees("WDJB-MJHT") && has(&t, "github.com/login/device"));
    f.hub.lock().unwrap().approved = true;
    std::thread::sleep(Duration::from_millis(1100));
    s.tick();
    t.settle();
    assert!(t.sees("demo"));
    t.fill("owner/name", "demo/open");
    t.click("Use this one");
    assert!(has(&t, "is not private"));
    t.fill("owner/name", "demo/composer");
    t.click("Use this one");
    assert_eq!(s.status()["github"]["repository"], "demo/composer");
    t.click("Send crash reports by themselves");
    assert_eq!(s.status()["auto"], false);
    t.fill("Names, separated by commas", "Okapi, Mr Hoatzin");
    t.click("Save");
    assert_eq!(s.status()["hide"], json!(["Mr Hoatzin", "Okapi"]));
    t.click("Disconnect...");
    t.click("Cancel");
    assert!(!t.asked("field", "github_disconnect"));
    t.click("Disconnect...");
    t.click("Disconnect");
    assert_eq!(s.status()["github"]["state"], "none");
}
#[test]
fn a_key_is_typed_here_and_is_no_op() {
    let (d, f) = (dir(), Fake::new());
    let s = service(&d, &f.url, &Chain::default());
    let mut t = bench(&s);
    tab(&mut t, "Where Issues Are Sent");
    t.click("Use a key");
    t.click("How a key is made (for the owner of the repository)");
    assert!(has(&t, "Only select repositories") && t.sees("Open that page"));
    t.fill("GitHub key", "test-key-0001");
    t.click("Connect");
    for _ in 0..50 { std::thread::sleep(Duration::from_millis(40)); t.settle(); if s.status()["github"]["state"] == "connected" { break } }
    t.settle();
    assert_eq!(s.status()["github"]["state"], "connected");
    assert!(t.world().ops.asked().iter().all(|(_, _, a)| !a.to_string().contains("test-key")));
    assert!(area::log::log().find(&Default::default(), 20_000).iter().all(|e| !e.line().contains("test-key-0001")));
}
#[test]
fn a_waiting_crash_is_listed_sent_and_deleted() {
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    s.keep_crash(Report::new(Kind::Crash, "", "index out of bounds", "crates/kit/src/tree.rs:9", "a")).unwrap();
    let mut t = bench(&s);
    t.click("Sent Issues (1)");
    t.click("Crash at crates/kit/src/tree.rs:9");
    t.click("Send now");
    assert!(t.sees("Sent as issue 1"), "{:?}", s.status());
    t.click("Delete...");
    t.click("Cancel");
    assert_eq!(s.store.all().len(), 1);
    t.click("Delete...");
    t.click("Delete");
    assert!(t.sees("No issues sent") && s.store.all().is_empty());
}
/// #28: the notes are Markdown, and were shown with all of its signs.
#[test]
fn the_notes_of_a_version_are_laid_out() {
    let (d, f) = (dir(), Fake::new());
    f.release("9.1.0", "## Better plans\n\n- **Faster** tree\n- See [the list](https://example.com/a)", vec![1, 2, 3], None);
    f.release("9.0.0", "", vec![1, 2, 3], None);
    let s = ready(&d, &f);
    let mut t = bench(&s);
    tab(&mut t, "Program Updates");
    t.click("Check for Updates");
    assert!(has(&t, "Better plans") && has(&t, "Faster") && has(&t, "the list"));
    for sign in ["##", "**", "](", "- See"] { assert!(!has(&t, sign), "{sign} is on the screen") }
    assert!(has(&t, "No notes were written for this version."));
}
/// The message about a look that failed does not stay beside "This is the newest version".
#[test]
fn a_trouble_that_is_over_is_not_told_any_more() {
    let (d, f) = (dir(), Fake::new());
    let s = service(&d, &f.url, &Chain::default());
    s.open_to_all("maker/open");
    let mut t = bench(&s);
    tab(&mut t, "Program Updates");
    f.hub.lock().unwrap().down = true;
    let why = s.call("update_check", json!({})).unwrap_err().message;
    // The page says it in a line of its own, and the button moves down.
    t.settle();
    t.click("Check for Updates");
    // The answer comes beside the window.
    let red = |t: &mut Bench, want: bool| for i in 0.. { if kit::toast::stands(&t.h.ctx, &why) == want { break } assert!(i < 400, "{want}: {why}"); t.h.step(); std::thread::sleep(Duration::from_millis(5)) };
    red(&mut t, true);
    f.hub.lock().unwrap().down = false;
    t.click("Check for Updates");
    red(&mut t, false);
}
#[test]
fn updates_say_why_they_are_off() {
    let (d, f) = (dir(), Fake::new());
    f.release("9.1.0", "Faster tree", vec![1, 2, 3], None);
    let s = ready(&d, &f);
    let mut t = bench(&s);
    tab(&mut t, "Program Updates");
    t.click("Check for Updates");
    assert!(t.sees("Faster tree"));
    t.click("Install 9.1.0");
    assert!(!t.asked("field", "update_install"));
    assert!(has(&t, "started without its launcher"));
}
#[test]
fn other_screens_can_open_a_report() {
    let (d, f) = (dir(), Fake::new());
    let mut t = bench(&service(&d, &f.url, &Chain::default()));
    tab(&mut t, "Program Updates");
    t.world().outbox.push(Msg::Other { to: "field", what: "report", data: json!("The tree stopped") });
    t.settle();
    t.click("See what will be sent");
    assert_eq!(t.calls("field", "report_prepare"), [json!({ "note": "The tree stopped" })]);
}
/// Every op stands in the list with a text, and the ones that lose something ask first.
#[test]
fn ops_are_described_and_ask() {
    let (d, f) = (dir(), Fake::new());
    let s = service(&d, &f.url, &Chain::default());
    for o in OPS { assert!(o.summary.len() > 20); if o.args.contains("confirm") { assert!(s.call(o.name, json!({ "id": "x" })).unwrap_err().message.contains("confirm: true"), "{}", o.name) } }
}
/// As on Composer's first window: looking for a new version needs no controller.
#[test]
fn it_works_without_a_system() {
    let (d, f) = (dir(), Fake::new());
    let m = field::module_on(service(&d, &f.url, &Chain::default()));
    assert!(m.areas.iter().all(|a| a.alone()));
    let mut t = bench(&service(&d, &f.url, &Chain::default()));
    tab(&mut t, "Program Updates");
    assert!(has(&t, "Looked at every minute") && t.sees("Connect GitHub"));
    t.click("Check for Updates");
    assert!(t.asked("field", "update_check"), "it needs no GitHub");
    t.click("Get a new version ready by itself");
    assert_eq!(t.calls("field", "update_folder"), [json!({ "ready": false })]);
    // A build that cannot sign in with a code does not offer it, not even in grey.
    let d = dir();
    std::fs::write(d.0.join("field.json"), "{}").unwrap();
    let mut t = bench(&service(&d, &f.url, &Chain::default()));
    tab(&mut t, "Where Issues Are Sent");
    assert!(t.sees("Use a key") && !t.sees("Connect with a code"));
}

#[test]
fn a_tester_reports_reads_notices_and_updates_without_signing_in() {
    let (d, f) = (dir(), Fake::new());
    f.notice(5, "maker", "Scenes cannot be saved", "The next version repairs it.", &["notice", "important"]);
    f.release_open("9.1.0", "Faster tree", vec![1, 2, 3]);
    let s = service(&d, &f.url, &Chain::default());
    s.open_to_all("maker/open");
    s.tick();
    let mut t = bench(&s);
    assert!(has(&t, "public page of Composer") && !has(&t, "GitHub is not set up"));
    t.click("Notices (1)");
    assert!(t.sees("Scenes cannot be saved") && t.sees("The next version repairs it.") && has(&t, "Important"));
    tab(&mut t, "Program Updates (new)");
    assert!(t.sees("Faster tree") && t.sees("Look for new versions and notices every hour"));
    tab(&mut t, "Report Issue");
    type_in(&mut t, "Describe the problem", "The door does not open");
    t.click("See what will be sent");
    assert!(t.sees("Report on GitHub") && t.sees("Save as a File...") && !t.sees("Send"));
}

/// #29: the page says that the last look failed, why, and when the next one is.
#[test]
fn the_updates_page_tells_of_a_failed_look() {
    let (d, f) = (dir(), Fake::new());
    f.hub.lock().unwrap().limited = true;
    let s = service(&d, &f.url, &Chain::default());
    s.open_to_all("maker/open");
    s.tick();
    let mut t = bench(&s);
    tab(&mut t, "Program Updates");
    assert!(has(&t, "The last look for a new version did not work") && has(&t, "GitHub asks to wait 20 minutes") && t.sees("Next check"), "{}", t.names().join(" | "));
}
/// #27: only the newest version has a button to get it.
#[test]
fn only_the_newest_version_can_be_got() {
    let (d, f) = (dir(), Fake::new());
    f.release_open("9.1.0", "Faster tree", vec![1, 2, 3]);
    f.release_open("9.2.0", "Faster still", vec![1, 2, 3]);
    let s = service(&d, &f.url, &Chain::default());
    s.open_to_all("maker/open");
    s.tick();
    let mut t = bench(&s);
    tab(&mut t, "Program Updates (new)");
    assert!(t.sees("Faster tree") && t.sees("Faster still") && t.sees("Install 9.2.0") && !t.sees("Install 9.1.0"), "{}", t.names().join(" | "));
}

/// In the smallest window that is looked after everything with a name is whole.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let (d, f) = (dir(), Fake::new());
    let mut t = bench(&ready(&d, &f));
    t.h.set_size(area::testing::SMALL.into());
    t.settle();
    let cut = t.cut_anywhere(&[&[]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
