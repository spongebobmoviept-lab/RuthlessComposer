//! The real screens on the real engine, in the pretend house of `tools/house.sh`. This is what a
//! recording cannot show, because it answers at once: work that takes time and can be stopped, and
//! that the screens and the engine mean the same thing.
//!
//! Outside of that house these tests do nothing: a test never looks at a real network.
use crate::Look;
use egui::Key;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

type Kept = Vec<(PathBuf, Vec<u8>)>;

/// The house is there once, and so are some ports of this computer: one test at a time.
fn house() -> Option<MutexGuard<'static, ()>> {
    static ONE: Mutex<()> = Mutex::new(());
    std::env::var("C4NET_HOUSE").ok().map(|_| ONE.lock().unwrap_or_else(|e| e.into_inner()))
}
fn files(d: &Path, from: &Path) -> Kept {
    std::fs::read_dir(d).unwrap().flatten().flat_map(|f| if f.path().is_dir() { files(&f.path(), from) } else { vec![(f.path().strip_prefix(from).unwrap().to_path_buf(), std::fs::read(f.path()).unwrap())] }).collect()
}
fn done(l: &mut Look) { l.wait(60, "the scan does not end", |l| l.has("Scanned ")) }
/// The program is opened again, after a scan.
fn scanned() -> Look {
    static KEPT: LazyLock<Kept> = LazyLock::new(|| {
        let mut l = Look::live(&[]);
        l.press("Scan 10.77.0.0/24");
        done(&mut l);
        files(&l.dir, &l.dir)
    });
    let mut l = Look::live(&KEPT);
    l.see("Front Gate");
    l
}

#[test]
fn a_scan_that_is_stopped_and_one_to_the_end() {
    let Some(_one) = house() else { return };
    let mut l = Look::live(&[]);
    l.see("Find everything on the network");
    l.press("Scan 10.77.0.0/24");
    // The first ones are there while it runs.
    l.wait(20, "nothing is found", |l| !l.rows().is_empty());
    l.press("Stop");
    l.see("so what is missing is not known");
    l.press("Scan");
    l.see("Stop");
    l.wait(30, "the speaker is not found", |l| l.rows().iter().any(|r| r == "Kitchen"));
    // A name of our own, typed while the scan still brings news.
    l.pick("Kitchen");
    l.write("Your name for it", "Kitchen spea");
    for c in ["k", "e", "r"] { l.types(c); std::thread::sleep(std::time::Duration::from_millis(300)); l.settle() }
    done(&mut l);
    l.row("Kitchen speaker");
    assert_eq!(l.devices().len(), 25, "every device once");
    for r in ["core3-000FFF100010", "amp-000FFF100012", "Front Gate", "rack-switch"] { l.row(r); }
    l.see("Sonos One");
}

#[test]
fn speed_runs_stops_and_measures() {
    let Some(_one) = house() else { return };
    let mut l = Look::live(&[]);
    l.page("Speed");
    l.see("How fast is the internet here?");
    l.press("Start the test");
    l.wait(15, "it does not begin", |l| l.has("Receiving..."));
    // A number comes long before the end, and the button is there to stop it.
    let number = |l: &Look, way: &str| l.things().iter().any(|t| [&t.name, &t.value].iter().any(|n| n.starts_with(way) && n.ends_with("Mb/s")));
    l.wait(10, "no number while it runs", |l| number(l, "Download "));
    assert!(l.find("Start the test").is_empty());
    l.press("Stop");
    // Nothing was measured, and that is no error.
    l.see("How fast is the internet here?");
    l.press("Start the test");
    l.wait(30, "it does not send", |l| l.has("Sending..."));
    l.wait(40, "it does not end", |l| l.has("Measured"));
    assert!(number(&l, "Download ") && number(&l, "Upload "), "both ways");
}

#[test]
fn ping_route_and_names() {
    let Some(_one) = house() else { return };
    let mut l = scanned();
    l.page("Ping");
    for a in ["10.77.0.10", "10.77.0.99"] { l.write("Address or name", a); l.key(Key::Enter); l.see(a) }
    l.see("core3-000FFF100010");
    l.wait(20, "the silent one is not gone", |l| l.has("Gone, "));
    l.see("Average");
    l.press("Route");
    l.write("Address or name", "203.0.113.9");
    l.press("Find the route");
    // The steps come one after the other.
    for t in ["street-1.provider.example", "Does not answer (that alone is not a fault)", "It arrives after 4 steps."] { l.wait(40, t, |l| l.has(t)) }
    l.press("Names (DNS)");
    l.write("Name or address", "core.example");
    // The name server of this computer is of another place. The one of the house knows it.
    l.write("Server (this computer's)", "10.77.0.1");
    l.press("Look up");
    l.wait(15, "no answer", |l| l.has("10.77.0.10"));
}

#[test]
fn a_camera_and_its_picture() {
    let Some(_one) = house() else { return };
    let mut l = scanned();
    l.page("Cameras");
    l.press("Camera Pool");
    for (word, says) in [("not-the-word", "did not accept this user name and password"), ("made-up-word", "Signed in as viewer.")] {
        l.write("User name", "viewer");
        l.write("Password", word);
        l.press("Sign in");
        l.wait(20, says, |l| l.has(says));
    }
    l.wait(20, "no picture", |l| l.t.h.output().shapes.iter().any(|s| crate::cameras::has_picture(&s.shape)));
    l.press_nth("Test", 0);
    l.wait(20, "no answer from the stream", |l| l.has("pictures a second"));
}

#[test]
fn a_terminal() {
    let Some(_one) = house() else { return };
    let mut l = scanned();
    l.page("Terminal");
    l.press("Telnet");
    l.write("Address", "10.77.0.12");
    l.press("Connect");
    l.wait(15, "it does not connect", |l| l.has("made-up amplifier"));
    l.types("status");
    l.key(Key::Enter);
    l.wait(10, "no answer", |l| l.has("short circuit"));
    l.press("Close");
    l.see("New terminal");
    // What was said is kept.
    l.see("Earlier sessions");
    l.not("Nothing yet");
}

#[test]
fn power_addresses_ports_and_phones() {
    let Some(_one) = house() else { return };
    let mut l = scanned();
    let sign_in = |l: &mut Look, button: &str| { l.write("User name", "viewer"); l.write("Password", "made-up-word"); l.press(button) };
    l.page("Tools");
    sign_in(&mut l, "Sign in");
    l.wait(15, "no outlets", |l| l.has("Rack WattBox"));
    l.press_nth("Restart...", 0);
    l.press("Restart");
    l.see("Restarting");
    l.wait(30, "it does not come back", |l| !l.has("Restarting"));
    l.press("Fixed addresses");
    l.press("RouterOS");
    sign_in(&mut l, "Sign in");
    l.wait(15, "no addresses", |l| l.rows().iter().any(|r| r == "Family Room Roku"));
    l.press("Switch ports");
    l.write("Address of the switch", "10.77.0.2");
    l.write("Community word", "example-word");
    l.press("Read the ports");
    l.wait(15, "no ports", |l| l.has("Port 3 only runs at 100 Mb."));
    l.press("Phone sign-in");
    l.write("Server", "10.77.0.61");
    l.write("User name", "spare");
    l.write("Password", "made-up-word");
    l.press("Test the sign-in");
    l.wait(15, "no answer", |l| l.has("The server is there and the sign-in works."));
    l.press("Test a call, too");
    l.wait(20, "no call", |l| l.has("Nothing rang."));
}

#[test]
fn control4_and_what_devices_say() {
    let Some(_one) = house() else { return };
    let mut l = scanned();
    l.page("Control4");
    l.press_nth("Can I reach it?", 0);
    l.wait(20, "no answer", |l| l.has("This is the main controller, and its Director answers."));
    l.press("Announcements");
    l.see("Listening since");
    l.press("Ask everyone to answer");
    for n in ["core3-000FFF100010", "ea1-000FFF100013", "touch-000FFF100011"] { l.wait(15, n, |l| l.rows().iter().any(|r| r.contains(n)) || l.has(n)) }
    l.press("Stop");
    l.see("Not listening now");
}

#[test]
fn wifi_as_it_comes() {
    let Some(_one) = house() else { return };
    let mut l = Look::live(&[]);
    l.page("Wi-Fi");
    l.wait(15, "no networks", |l| l.rows().iter().any(|r| r == "Example Devices"));
    l.pick("Example Devices");
    l.press("5 GHz (4)");
    l.see("Example Theater");
    l.until("those of 2.4 GHz are gone", |l| !l.rows().iter().any(|r| r == "Example Devices"));
}
