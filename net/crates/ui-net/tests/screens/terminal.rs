//! Terminals: connecting, typing, saved commands, the files of a device, earlier sessions.
use crate::Look;
use area::json;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use std::sync::{Arc, Mutex};
use crate::house::Start;

fn open() -> Look { let mut l = Look::new(Start::default()); l.see("Front Gate"); l.page("Terminal"); l.see("New terminal"); l }
/// Signed in at a device that is known already.
fn connected() -> Look { let mut l = open(); fill(&mut l, "10.77.0.12"); l.press("Connect"); l.press("Yes, connect"); l.see("made-up amplifier"); l }
fn fill(l: &mut Look, host: &str) { l.write("Address", host); l.write("User name", "admin"); l.write("Password", "made-up-word") }
/// Everything that was typed, as the device gets it.
fn typed(l: &mut Look) -> String { l.t.calls("net", "term_send").iter().map(|a| a["secret"].as_str().unwrap().to_string()).collect() }

#[test]
fn a_new_device_is_shown_first() {
    let mut l = open();
    assert!(l.find("Connect")[0].off, "no address yet");
    fill(&mut l, "10.77.0.40");
    l.press("Connect");
    l.see("A new device");
    l.see("SHA256:");
    l.press("Cancel");
    l.not("A new device");
    assert!(l.state.lock().unwrap().open_terms().is_empty());
    l.key(Key::Enter);
    l.press("Connect");
    l.press("Yes, connect");
    l.see("AMP-8>");
    assert!(l.last("term_open")["trust"].as_str().unwrap().starts_with("SHA256:"));
    // The next time it is known, and the password did not stay in the form.
    l.press("+ New");
    assert!(l.find("Password")[0].value.is_empty());
    l.write("Password", "made-up-word");
    l.press("Connect");
    // Two at one device can be told apart, and each tab opens its own.
    l.press("admin@10.77.0.40");
    let first = l.last("term_screen")["id"].clone();
    l.press("admin@10.77.0.40 (2)");
    assert_ne!(l.last("term_screen")["id"], first);
}

#[test]
fn another_device_than_last_time() {
    let mut l = open();
    fill(&mut l, "10.77.0.3");
    l.press("Connect");
    l.see("This device has changed");
    l.see("another device may be pretending to be it");
    l.press("Trust the new key");
    l.see("AMP-8>");
}

#[test]
fn typing() {
    let mut l = connected();
    // It can be typed at once, without a click.
    l.types("show ports");
    l.key(Key::Enter);
    l.key(Key::ArrowUp);
    l.key(Key::Tab);
    l.key(Key::Escape);
    assert_eq!(typed(&mut l), "show ports\r\x1b[A\t\x1b");
    // Ctrl+C stops the program there. Lines that are pasted end with Enter.
    // On a Mac that is the real Ctrl key, and the copy key (Command) sends nothing.
    l.t.h.event(Event::Copy);
    if cfg!(target_os = "macos") { l.t.h.event(Event::Key { key: Key::C, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers { ctrl: true, ..Default::default() } }) }
    l.t.h.event(Event::Paste("one\ntwo\n".into()));
    l.settle();
    assert!(typed(&mut l).ends_with("\x03one\rtwo\r"));
    // The device answers: the screen is read again.
    let n = l.times("term_screen");
    let id = l.last("term_send")["id"].clone();
    l.tell("net.term", json!({ "id": id }));
    assert!(l.times("term_screen") > n);
}

/// As it comes from a keyboard on Linux and Windows.
const CTRL: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
/// The keys that are left for the program: it looks at its shortcuts before any page is drawn.
#[derive(Clone, Default)]
struct Left(Arc<Mutex<Vec<Key>>>);
impl egui::Plugin for Left {
    fn debug_name(&self) -> &'static str { "left" }
    fn on_begin_pass(&mut self, ui: &mut egui::Ui) { self.0.lock().unwrap().extend(ui.input(|i| i.events.iter().filter_map(|e| if let Event::Key { key, pressed: true, .. } = e { Some(*key) } else { None }).collect::<Vec<_>>())) }
}

/// Ctrl+Z on a device must never take back the last change in the project.
#[test]
fn the_keys_belong_to_the_device() {
    let mut l = connected();
    let left = Left::default();
    l.t.h.ctx.add_plugin(left.clone());
    let press = |l: &mut Look, m: Modifiers, k: Key| {
        let before = typed(l).len();
        left.0.lock().unwrap().clear();
        l.t.h.key_press_modifiers(m, k);
        l.settle();
        (typed(l)[before..].to_string(), left.0.lock().unwrap().clone())
    };
    let (none, ctrl, both) = (Modifiers::NONE, CTRL, CTRL | Modifiers::SHIFT);
    for (m, k, text) in [
        (ctrl, Key::Z, "\x1a"), (ctrl, Key::Y, "\x19"), (ctrl, Key::Q, "\x11"), (ctrl, Key::S, "\x13"), (ctrl, Key::R, "\x12"), (ctrl, Key::K, "\x0b"), (ctrl, Key::O, "\x0f"), (ctrl, Key::F, "\x06"),
        (none, Key::F1, "\x1bOP"), (none, Key::F2, "\x1bOQ"), (none, Key::F5, "\x1b[15~"), (none, Key::Escape, "\x1b"), (none, Key::Delete, "\x1b[3~"), (none, Key::Backspace, "\x7f"), (none, Key::Enter, "\r"),
        // Stopping a ping on a switch, leaving Telnet.
        (both, Key::Num6, "\x1e"), (ctrl, Key::CloseBracket, "\x1d"), (ctrl, Key::Backslash, "\x1c"),
        // Letters come as text; the key itself is nobody else's. Redo is not meant either.
        (none, Key::A, ""), (both, Key::Z, ""),
    ] {
        assert_eq!(press(&mut l, m, k), (text.to_string(), vec![]), "{k:?}");
    }
    assert!(kit::keys::backspace_taken(&l.t.h.ctx), "on a Mac Backspace stays Backspace here");
    // What means nothing on a device: another screen, the settings, the live log.
    for (m, k) in [(ctrl, Key::Num1), (ctrl, Key::Comma), (both, Key::L)] { assert_eq!(press(&mut l, m, k), (String::new(), vec![k]), "{k:?}") }
    // In a field beside it, and on another page, the program has its keys again.
    l.press("Saved commands");
    let field = l.things().into_iter().find(|t| t.role == Role::MultilineTextInput).unwrap();
    l.hit(&field, egui::PointerButton::Primary);
    assert_eq!(press(&mut l, ctrl, Key::K), (String::new(), vec![Key::K]));
    l.command("net.wifi");
    assert_eq!(press(&mut l, ctrl, Key::Z), (String::new(), vec![Key::Z]));
    // Back here it has the keyboard at once. In front of it a question comes first.
    l.command("net.terminal");
    assert_eq!(press(&mut l, ctrl, Key::Z), ("\x1a".into(), vec![]));
}

/// As in the terminals that people know, beside Ctrl+C and Ctrl+V. The menu says so.
#[test]
fn copy_and_paste_with_shift() {
    let mut l = connected();
    // One event alone: what is copied is only known of the last frame.
    let down = |key: Key| Event::Key { key, pressed: true, modifiers: CTRL | Modifiers::SHIFT, repeat: false, physical_key: None };
    l.t.h.event(down(Key::C));
    l.settle();
    assert!(typed(&mut l).is_empty(), "nothing is marked: that does not stop the program there");
    let at = l.painted().into_iter().find(|p| p.text.contains("made-up amplifier")).unwrap().rect;
    l.t.h.hover_at(at.left_center());
    l.settle();
    l.button(at.left_center(), egui::PointerButton::Primary, true);
    for i in 1..=8 { l.t.h.hover_at(at.left_center().lerp(at.right_center(), i as f32 / 8.0)); l.settle(); }
    l.button(at.right_center(), egui::PointerButton::Primary, false);
    l.t.h.event(down(Key::C));
    l.settle();
    assert!(l.copied.last().is_some_and(|t| t.contains("made-up amplifier")), "{:?}", l.copied);
    l.t.h.event(down(Key::V));
    l.t.h.step();
    let asked = l.t.h.output().viewport_output.values().flat_map(|v| &v.commands).any(|c| matches!(c, egui::ViewportCommand::RequestPaste));
    assert!(asked, "the program is asked for what was copied");
}

#[test]
fn mark_and_copy() {
    let mut l = connected();
    l.press("Copy what is on the screen");
    assert!(l.copied[0].contains("AMP-8  made-up amplifier") && l.copied[0].contains("Kitchen"), "{:?}", l.copied);
    // Mark the second line with the mouse.
    let at = l.painted().into_iter().find(|p| p.text.contains("made-up amplifier")).unwrap().rect;
    let (from, to) = (egui::pos2(at.left() - 40.0, at.center().y), egui::pos2(at.right(), at.center().y));
    l.t.h.hover_at(from);
    l.settle();
    l.button(from, egui::PointerButton::Primary, true);
    for i in 1..=8 { l.t.h.hover_at(from.lerp(to, i as f32 / 8.0)); l.settle(); }
    l.button(to, egui::PointerButton::Primary, false);
    l.t.h.event(Event::Copy);
    l.settle();
    assert!(l.copied.len() == 2 && l.copied[1].contains("made-up amplifier"), "{:?}", l.copied);
    assert!(typed(&mut l).is_empty(), "with something marked Ctrl+C only copies");
}

#[test]
fn saved_commands() {
    let mut l = connected();
    l.press("Saved commands");
    l.see("Every device");
    l.press("Who are you");
    assert_eq!(typed(&mut l), "version\r");
    // A new one of two lines.
    assert!(l.find("Keep it...")[0].off);
    let field = l.things().into_iter().find(|t| t.role == Role::MultilineTextInput).unwrap();
    l.hit(&field, egui::PointerButton::Primary);
    l.types("config\nshow zones");
    l.press("Keep it...");
    l.see("Keep the command for every device");
    l.write("Name", "Zones");
    l.press("Keep");
    assert_eq!(l.last("command_set"), json!({ "model": "", "name": "Zones", "text": "config\nshow zones" }));
    l.press("Zones");
    assert!(typed(&mut l).ends_with("config\rshow zones\r"));
    l.press("Delete Zones");
    l.see("Delete the command");
    l.press("Delete");
    l.until("it is gone", |l| l.find("Zones").is_empty());
    assert_eq!(l.find("Who are you").len(), 1);
}

#[test]
fn commands_of_a_model() {
    // Opened from the list, the terminal knows the model: it brings its commands along.
    let mut l = Look::new(Start::default());
    l.see("Front Gate");
    l.choose("amp-000FFF100012", "Terminal (Telnet)");
    l.see("New terminal");
    assert_eq!(l.find("Address")[0].value, "10.77.0.12");
    l.press("Connect");
    l.see("AMP-8>");
    assert_eq!(l.last("term_open")["model"], "AMP-8");
    l.press("Saved commands");
    l.press("Status");
    assert_eq!(typed(&mut l), "status\r");
    assert_eq!(l.find("Restart").len(), 1);
}

#[test]
fn files_of_the_device() {
    let mut l = connected();
    l.press("Files on the device");
    l.see("/home/admin");
    l.see("firmware.bin");
    l.press("logs");
    l.see("today.log");
    l.not("firmware.bin");
    l.press("Up");
    l.see("firmware.bin");
    l.menu("config.txt", "Save in Downloads");
    let a = l.last("file_get");
    assert_eq!(a["from"], "/home/admin/config.txt");
    assert!(a["to"].as_str().unwrap().ends_with("/Downloads"));
    l.see("Saved as ");
    // Sent by dropping it here. One that is there already is only replaced after a question.
    l.drop_file("/tmp/example/new.cfg");
    assert_eq!(l.last("file_put")["to"], "/home/admin/");
    l.see("Sent to /home/admin/new.cfg");
    l.until("it is in the list", |l| l.find("new.cfg").len() == 1);
    l.drop_file("/tmp/example/config.txt");
    l.see("Replace the file");
    l.see("is on the device already");
    assert!(l.last("file_put")["replace"].is_null());
    l.press("Replace");
    assert_eq!(l.last("file_put")["replace"], true);
    l.see("Sent to /home/admin/config.txt");
    // A folder that may not be read says so.
    l.press("Up");
    l.see("admin");
    l.press("Up");
    l.see("Permission denied");
    l.press("Files on the device");
    l.not("Drop a file here to send it.");
}

#[test]
fn a_big_file_on_its_way() {
    let mut l = connected();
    let id = l.last("term_screen")["id"].clone();
    let way = |done: u64, more: area::Value| { let mut v = json!({ "id": 7, "terminal": id, "name": "firmware.bin", "put": true, "size": 40_000_000, "done": done }); for (k, x) in more.as_object().unwrap() { v[k.as_str()] = x.clone() } v };
    l.tell("net.file", way(4_000_000, json!({})));
    l.see("1 file is on its way");
    l.press("Files on the device");
    l.see("Sending firmware.bin");
    l.see("10 %");
    l.tell("net.file", way(30_000_000, json!({})));
    l.see("75 %");
    l.press("Stop firmware.bin");
    assert_eq!(l.last("file_stop"), json!({ "way": 7 }));
    // The end. When it took too long for an answer, the event is the answer.
    l.tell("net.file", way(40_000_000, json!({ "ended": true, "late": true, "path": "/home/admin/firmware.bin", "error": null })));
    l.see("Sent to /home/admin/firmware.bin");
    l.not("Sending firmware.bin");
    l.tell("net.file", way(1, json!({ "id": 8, "ended": true, "late": true, "path": null, "error": "firmware.bin stopped in the middle" })));
    l.see("firmware.bin stopped in the middle");
}

/// Everything that happened while another area of the program was open.
#[test]
fn coming_back_from_another_area() {
    let mut l = connected();
    let id = l.last("term_screen")["id"].clone();
    let way = |way: i64, name: &str, done: u64| json!({ "id": way, "terminal": id, "name": name, "put": true, "size": 40_000_000, "done": done });
    let late = |way: i64, path: Option<&str>, error: Option<&str>| json!({ "id": way, "ended": true, "late": true, "put": true, "path": path, "error": error });
    for (n, name) in [(7, "firmware.bin"), (8, "driver.bin"), (9, "sound.bin")] { l.tell("net.file", way(n, name, 4_000_000)) }
    l.press("Files on the device");
    l.see("Sending firmware.bin");
    let n = l.times("term_screen");
    l.away(|l| {
        // One arrived, one broke off, one is still on its way. An older one of somebody else is no news here.
        l.state.lock().unwrap().ways = (vec![way(9, "sound.bin", 30_000_000)], vec![late(3, Some("/home/admin/old.bin"), None), late(7, Some("/home/admin/firmware.bin"), None), late(8, None, Some("driver.bin stopped in the middle"))]);
        l.tell("net.file", way(7, "firmware.bin", 5));
    });
    assert!(l.times("term_screen") > n, "the device may have written something");
    l.see("Sent to /home/admin/firmware.bin");
    l.see("driver.bin stopped in the middle");
    l.not("old.bin");
    l.not("Sending firmware.bin");
    l.see("Sending sound.bin");
    l.see("75 %");
    // Told once.
    let told = |l: &Look| l.things().iter().filter(|t| t.name.contains("Sent to") || t.value.contains("Sent to")).count();
    let before = told(&l);
    l.away(|_| {});
    assert!(told(&l) <= before);
    // The last one ends here, while its answer is still counted among those on their way.
    l.tell("net.file", late(9, Some("/home/admin/sound.bin"), None));
    l.see("Sent to /home/admin/sound.bin");
    l.away(|_| {});
    l.not("Sending sound.bin");
    // The device ended the session.
    let term = id.clone();
    l.away(|l| l.state.lock().unwrap().end_term(&term, "The device closed the connection."));
    l.see("The device closed the connection.");
}

#[test]
fn earlier_sessions() {
    let mut l = open();
    l.press("2026-12-21 16-40-12 rack-switch");
    l.see("Port 3  100 Mb");
    l.press("Copy all");
    assert!(l.copied[0].contains("show ports"));
    l.press("Back to the logs");
    l.see("Earlier sessions");
    let mut l = Look::with(Start::default(), |r| r.on("net", "term_logs", |_| Ok(json!({ "logs": [] }))));
    l.page("Terminal");
    l.see("What a device says in a terminal is kept here.");
}

#[test]
fn a_serial_port() {
    let mut l = open();
    l.press("Serial");
    l.take("Speed", "115200");
    l.press("7E1");
    l.press("CR LF");
    assert_eq!(l.find("Port")[0].value, "ttyUSB0 (USB)", "the first adapter is chosen");
    let n = l.times("serial_ports");
    l.press("Look for ports again");
    assert_eq!(l.times("serial_ports"), n + 1);
    l.press("Connect");
    assert_eq!(l.last("term_open"), json!({ "kind": "serial", "model": "", "enter": "crlf", "path": "/dev/ttyUSB0", "baud": 115200, "data_bits": 7, "parity": "even", "stop_bits": 1 }));
    l.see("AMP-8>");
    assert!(l.find("Files on the device").is_empty(), "a serial port has no files");
}

#[test]
fn without_a_serial_port() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "serial_ports", |_| Ok(json!({ "ports": [] }))));
    l.page("Terminal");
    l.press("Serial");
    assert!(l.find("Connect")[0].off);
}

#[test]
fn telnet_and_plain_ports() {
    let mut l = open();
    l.press("Telnet");
    assert!(l.find("User name").is_empty(), "Telnet asks for it in the terminal");
    l.write("Address", "10.77.0.12");
    l.key(Key::Enter);
    assert_eq!(l.last("term_open"), json!({ "kind": "telnet", "model": "", "enter": "", "host": "10.77.0.12" }));
    l.see("AMP-8>");
    l.press("+ New");
    l.press("TCP");
    assert!(l.find("Connect")[0].off, "a port is needed");
    l.write("Port", "70000");
    l.press("Connect");
    l.see("The port is a number from 1 to 65535.");
    l.write("Port", "4998");
    l.press("CR");
    l.press("Connect");
    assert_eq!(l.last("term_open"), json!({ "kind": "tcp", "model": "", "enter": "cr", "host": "10.77.0.12", "port": 4998 }));
    l.press("+ New");
    l.press("UDP");
    l.press("Connect");
    assert_eq!(l.last("term_open")["kind"], "udp");
}

#[test]
fn a_key_file_and_the_devices_nearby() {
    let mut l = open();
    // Devices with SSH are one click away.
    l.press("rack-switch");
    assert_eq!(l.find("Address")[0].value, "10.77.0.2");
    l.write("User name", "admin");
    l.press("Use a key file");
    l.press("Remember it on this computer");
    l.press("Connect");
    let a = l.last("term_open");
    assert!(a["key_file"].as_str().unwrap().ends_with("/.ssh/") && a["remember"] == true && a["password"] == "", "{a}");
}

#[test]
fn it_ends_and_is_closed() {
    let mut l = connected();
    l.see("Terminal");
    let id = l.last("term_screen")["id"].clone();
    l.state.lock().unwrap().end_term(&id, "The device closed the connection");
    l.tell("net.term", json!({ "id": id, "ended": "The device closed the connection" }));
    l.see("admin@10.77.0.12 (ended)");
    l.see("The device closed the connection");
    // Nothing can be typed any more, but it can still be read.
    let before = typed(&mut l);
    l.types("status");
    assert_eq!(typed(&mut l), before);
    l.see("made-up amplifier");
    l.press("Close");
    assert_eq!(l.last("term_close")["id"], id);
    l.see("New terminal");
    assert!(l.find("+ New").is_empty(), "no tabs without a terminal");
}

#[test]
fn it_cannot_connect() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "term_open", |_| Err(area::AreaError::new(502, "sign_in", "The device did not accept this user name and password."))));
    l.page("Terminal");
    fill(&mut l, "10.77.0.12");
    l.press("Connect");
    l.see("The device did not accept this user name and password.");
    assert_eq!(l.find("User name")[0].value, "admin", "what was typed stays");
}
