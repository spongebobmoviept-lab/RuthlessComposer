//! The part Entertainment, and a Lynk speaker and a Lutron bridge at the device itself. The real engine is behind it, with its pretended OvrC.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::id;
use crate::house::ovrc::real::Real;
use area::record::Recording;
use area::{Value, json};
use base64::Engine as _;
use c4_area_ovrc::testing::{Answer, LUTRON, LUTRON_CODE, LYNK, MIXER_KEY, MIXER_PASSWORD};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
fn with(more: impl FnOnce(Recording) -> Recording) -> (Real, Look) {
    let real = Real::new();
    real.stand.entertainment();
    let mut l = Look::sized(IN, 1500.0, 2400.0, |r| more(real.behind(r)));
    l.see("Front Gate");
    l.tab("ovrc");
    l.see("Rack Switch");
    (real, l)
}
fn start() -> (Real, Look) { let (real, mut l) = with(|r| r); l.page("Entertainment"); l.see("4 devices for sound and pictures."); (real, l) }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }

#[test]
fn a_volume_waits_for_its_button_and_can_be_put_back() {
    let (real, mut l) = start();
    let n = real.stand.changes().len();
    l.press("Open Den Amplifier");
    l.see("Volume now of Den");
    let t = l.find("Volume now of Den").remove(0);
    l.click_at(t.rect.left_center() + egui::vec2(t.rect.width() * 0.3, 0.0), egui::PointerButton::Primary);
    l.see("Set Volume now of Den");
    assert_eq!(real.stand.changes().len(), n, "pulling alone changes nothing in a house");
    l.press("Set Volume now of Den");
    l.press("Change it");
    l.wait(30, "it went out", |_| real.stand.changes().len() > n);
    l.wait(30, "nothing waits any more", |l| l.find("Set Volume now of Den").is_empty() && !l.find("As before the last change...").is_empty());
    let set = real.stand.sound("outputsV2")["outputs"][0]["volume"].clone();
    assert!(set != 30, "{set}");
    l.press("As before the last change...");
    l.press("Put it back");
    l.wait(30, "it is back", |_| real.stand.sound("outputsV2")["outputs"][0]["volume"] == 30);
}

#[test]
fn a_switch_asks_at_once_and_a_no_leaves_it() {
    let (real, mut l) = start();
    let n = real.stand.changes().len();
    l.press("Open Den Amplifier");
    l.press("Muted of Den");
    l.press("Cancel");
    l.see("Muted of Den");
    assert_eq!(real.stand.changes().len(), n);
}

#[test]
fn what_an_ai_may_not_do_goes_the_way_of_a_person() {
    let (_real, mut l) = start();
    l.press("Open Patio Amplifier");
    l.press("Scenes");
    l.press("Party: Delete this scene...");
    l.until("the question", |l| !l.find("Delete").is_empty());
    assert!(l.find("Delete")[0].off, "it wants the name first");
    l.write("The name", "Party");
    l.press("Delete");
    l.wait(30, "it is gone", |l| l.find("Party: Delete this scene...").is_empty());
    assert_eq!((calls(&mut l, "av_delete").len(), calls(&mut l, "av_do").len()), (1, 0));
}

#[test]
fn the_sign_in_of_a_mixer_is_shown_and_gone() {
    let (_real, mut l) = start();
    l.press("Open Patio Amplifier");
    assert!(!l.has(MIXER_PASSWORD));
    l.press("Show its sign-in");
    l.see(MIXER_PASSWORD);
    l.see(MIXER_KEY);
    l.press("All of them");
    l.press("Open Patio Amplifier");
    l.see("Show its sign-in");
    assert!(!l.has(MIXER_PASSWORD));
    l.press("Another sign-in...");
    l.write("User", "boss");
    l.write("New password", "MADE-UP-NEW-2");
    l.press("Save...");
    let typed = calls(&mut l, "av_sign_in_set");
    assert_eq!(typed[0]["password_secret"], "MADE-UP-NEW-2");
    l.until("the question", |l| !l.find("The name").is_empty());
    assert!(!l.has("MADE-UP-NEW-2"), "no question shows a password");
}

#[test]
fn a_wall_of_two_tvs_and_what_a_source_shows() {
    let (real, mut l) = start();
    let mut b = vec![];
    image::RgbImage::from_pixel(32, 18, image::Rgb([20, 30, 90])).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
    real.stand.instead("GET v1/moip/video_tx/preview", Answer::Json(200, json!({ "image": base64::engine::general_purpose::STANDARD.encode(b) })), 1);
    l.press("Open Picture Rack");
    l.press("Video walls");
    l.press("New video wall...");
    l.write("Name", "Two");
    l.press("Bar TV");
    assert!(l.find("Save...")[0].off, "one TV is no wall");
    l.press("Den TV");
    l.press("Save...");
    l.press("Make it");
    l.wait(30, "the wall", |_| real.stand.changes().iter().any(|c| c.body.to_string().contains("\"Two\"")));
    assert_eq!(calls(&mut l, "av_wall_new").last().unwrap()["tvs"], json!([22, 21]), "in the order in which they were clicked");
    l.press("Sources");
    l.see("Cable box");
    assert!(calls(&mut l, "av_picture").is_empty(), "only when somebody asks for it");
    l.press("Show what Cable box shows");
    l.see("What the source shows now");
}

#[test]
fn what_is_long_is_read_when_it_is_opened() {
    let (_real, mut l) = start();
    l.press("Open Patio Amplifier");
    l.press("Tuning");
    let open = l.until_some();
    l.press(&open);
    l.wait(30, "its bands", |l| l.has("Band 1") || l.has("band 1"));
    l.press("Show it under Devices");
    l.press("Its sound and pictures");
    l.see("Patio Amplifier");
}
impl Look {
    /// The first part of a page that waits to be opened.
    fn until_some(&mut self) -> String {
        self.until("something to open", |l| l.things().iter().any(|t| t.name.starts_with("Open ") && t.name != "Open Patio Amplifier"));
        self.things().into_iter().map(|t| t.name).find(|n| n.starts_with("Open ")).unwrap()
    }
}

/// The house on the screen gets the two that OvrC pretends to have.
fn devices(r: Recording) -> Recording {
    let row = |d: &str, name: &str, kind: &str| json!({ "id": d, "name": name, "kind": kind, "kind_name": "Other", "brand": "Example", "model": "EX", "room": "Rack", "address": "192.0.2.70", "mac": "000FFF0000AA", "firmware": "1.0", "update": false, "state": "online", "state_says": "Connected", "last_seen": 0, "mine": true });
    let all = [row(LYNK, "Den Lynk", "OTHER"), row(LUTRON, "Lutron Bridge", "LUTRON_BRIDGE"), row(&id(0x103), "Rack Switch", "SWITCH")];
    let one = all.clone();
    r.on("ovrc", "devices", move |a| Ok(json!({ "at": crate::house::now(), "location": { "id": a["location"] }, "hub": { "is": "yes", "says": "", "from": "OvrC", "at": 1 }, "devices": all, "found": [] })))
        .on("ovrc", "device", move |a| Ok(json!({ "device": one.iter().find(|d| d["id"] == a["id"]), "serial": "", "macs": [], "hub": { "id": id(0x101), "name": "Main Controller" }, "location": id(0x11), "note": "", "bell": true, "rooms": [], "web": [], "restart": true, "why_not": {}, "unit": false })))
}
#[test]
fn a_lynk_speaker_and_a_lutron_bridge_say_it_themselves() {
    let (real, mut l) = with(devices);
    l.pick("Den Lynk");
    l.press("What it says about itself, its network and its music services");
    l.press("Name and port...");
    l.write("Port of its web page", "8080");
    l.press("Save...");
    l.press("Change it");
    l.wait(30, "the port", |_| real.last().1["webPagePort"] == 8080);
    // The code of the bridge is there once, and only at this bridge.
    l.pick("Lutron Bridge");
    l.press("Is it paired, and open it for the Lutron app");
    l.press("Open it for the Lutron app...");
    l.write("The name", "Lutron Bridge");
    l.press("Give me the code");
    l.wait(30, "the code", |l| l.has(LUTRON_CODE));
    l.pick("Den Lynk");
    l.see("What it says about itself, its network and its music services");
    l.pick("Lutron Bridge");
    l.see("Is it paired, and open it for the Lutron app");
    assert!(!l.has(LUTRON_CODE));
}

/// Nothing is cut off, and nothing hangs out of a small window.
#[test]
fn it_fits_into_a_small_window() {
    let (_real, mut l) = start();
    l.size(1008.0, 640.0);
    super::fits(&l, "the list");
    for (device, page) in [("Den Amplifier", "Rooms"), ("Patio Amplifier", "Zones"), ("Picture Rack", "TVs")] {
        l.press(&format!("Open {device}"));
        l.see(page);
        l.wait(30, "the page", |l| !l.has("Reading the settings..."));
        super::fits(&l, device);
        l.press("All of them");
    }
}

#[test]
fn a_sound_file_and_an_announcement_of_it() {
    let (real, mut l) = start();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("welcome.wav");
    // One channel, 48 kHz, 16 bit.
    std::fs::write(&file, b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x02\0\0\0\0\0").unwrap();
    l.press("Open Patio Amplifier");
    l.press("Announcements");
    l.press("Put a sound file on it...");
    l.write("Folder or file", &file.to_string_lossy());
    l.key(egui::Key::Enter);
    l.see("Put this sound file on the mixer?");
    assert!(real.stand.changes().is_empty(), "nothing goes before the yes");
    l.press("Put it there");
    l.see("Sound file: welcome.wav");
    l.press("New announcement...");
    assert!(l.find("Save...")[0].off, "it has no name yet");
    l.write("Name", "Welcome");
    l.press("Patio");
    l.press("Save...");
    l.press("Make it");
    l.wait(30, "the announcement", |_| real.stand.changes().iter().any(|c| c.body.to_string().contains("\"Welcome\"")));
    let a = calls(&mut l, "av_message_new").remove(0);
    assert_eq!((&a["name"], &a["file"], &a["zones"]), (&json!("Welcome"), &json!(5), &json!([1])), "the first file, and every zone but the one that was taken out");
}

#[test]
fn a_moip_amplifier_gets_one_more_zone() {
    let (real, mut l) = start();
    l.press("Open Picture Rack");
    l.press("Amplifier zones");
    l.see("4 of 6 speaker outputs, 2 of 3 subwoofer outputs");
    l.press("Zones of EA-MOIP-AMP-6D-50");
    l.press("one more: stereo");
    l.see("The amplifier restarts");
    assert!(real.stand.changes().is_empty());
    l.press("Change it");
    l.wait(30, "it went out", |_| real.stand.changes().iter().any(|c| c.body["settings"]["zoneconfig"] == json!(["2p1", "2p0"])));
    assert_eq!(calls(&mut l, "av_set_own").len(), 1, "it cuts the sound of a house, so it is a person's own");
}
