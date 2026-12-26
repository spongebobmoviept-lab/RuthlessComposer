//! Cameras: the tiles, signing in, everything about one, moving it, the stream test.
use crate::{Look, house};
use area::{AreaError, json};
use egui::PointerButton::Primary;
use house::{PASSWORD, Start, USER};

fn open() -> Look { let mut l = Look::new(Start::default()); l.see("Front Gate"); l.page("Cameras"); l.see("Sign in to see it"); l }
fn sign_in(l: &mut Look, password: &str) { l.write("User name", USER); l.write("Password", password); l.press("Sign in") }

/// Something other than letters and lines: a picture of a camera.
pub fn has_picture(s: &egui::Shape) -> bool { match s { egui::Shape::Vec(v) => v.iter().any(has_picture), egui::Shape::Rect(r) => r.brush.is_some(), egui::Shape::Mesh(m) => m.texture_id != egui::TextureId::default(), _ => false } }

#[test]
fn none_yet() {
    let mut l = Look::new(Start { scanned: false, ..Default::default() });
    l.page("Cameras");
    l.see("No cameras yet");
    l.press("Scan the network");
    l.until("the scan begins", |l| l.times("scan_start") == 1);
}

#[test]
fn every_camera_has_a_tile() {
    let mut l = open();
    for c in ["Camera Front Gate", "Camera Driveway", "Camera Pool", "Camera CAM-2MP"] { assert_eq!(l.find(c).len(), 1, "{c}") }
    // One with an address of another network says so. It is not asked: the question could end at
    // the router, or in another house.
    l.see("Wrong subnet: it is on this cable");
    assert!(!l.t.calls("net", "camera").iter().any(|a| a["address"] == "192.168.1.64"));
    assert_eq!(l.times("camera_picture"), 0, "no picture without a sign-in");
}

#[test]
fn sign_in_and_look() {
    let mut l = open();
    l.press("Camera Front Gate");
    assert!(l.find("Sign in")[0].off, "nothing is filled in, and nothing is guessed");
    l.see("Its clock is 94 seconds ahead");
    sign_in(&mut l, "not-the-word");
    l.see("10.77.0.20 did not accept this user name and password");
    l.see("Sign in to the camera");
    sign_in(&mut l, PASSWORD);
    l.see("Signed in as viewer.");
    assert_eq!(l.last("camera_sign_in")["remember"], false);
    for t in ["Video streams", "H264", "Hikvision", "V5.7.3 build 230101", "10.77.0.20/24"] { l.see(t) }
    l.until("a picture comes", |l| l.t.h.output().shapes.iter().any(|s| has_picture(&s.shape)));
    // Another one is not signed in by that.
    l.press("Camera Driveway");
    l.see("Sign in to the camera");
    assert!(l.find("Password")[0].value.is_empty(), "the password does not stay in the field");
    l.press("Close");
    l.not("Sign in to the camera");
}

#[test]
fn one_sign_in_for_all() {
    let mut l = open();
    l.press("Camera Front Gate");
    l.press("Use it for the other 2 cameras too");
    l.press("Remember it on this computer");
    sign_in(&mut l, PASSWORD);
    let to: Vec<String> = l.t.calls("net", "camera_sign_in").iter().map(|a| a["address"].as_str().unwrap().to_string()).collect();
    assert_eq!(to, ["10.77.0.20", "10.77.0.21", "10.77.0.22"], "never the one of another network");
    assert_eq!(l.last("camera_sign_in")["remember"], true);
    // The fake computer has no keychain, and that is said.
    l.see("It is kept until the program closes, because this computer has no keychain that answers");
    l.not("Sign in to see it");
}

#[test]
fn the_stream() {
    let mut l = open();
    l.press("Camera Front Gate");
    sign_in(&mut l, PASSWORD);
    l.see("Video streams");
    l.press_nth("Copy the video address", 0);
    assert!(l.copied[0].starts_with("rtsp://10.77.0.20") && !l.copied[0].contains(PASSWORD), "{:?}", l.copied);
    l.see("Copied, without the sign-in");
    l.press_nth("Test", 0);
    l.see(&format!("{:.0} pictures a second, the first one at once", house::ok("stream_test", "good")["fps"].as_f64().unwrap()));
    l.press("Camera Driveway");
    sign_in(&mut l, PASSWORD);
    l.see("Video streams");
    l.not("first one after");
    l.press_nth("Test", 0);
    l.see("the video address is not right");
}

#[test]
fn hold_to_move() {
    let mut l = open();
    l.press("Camera Pool");
    sign_in(&mut l, PASSWORD);
    l.see("Zoom");
    for (name, go) in [("Move left", "left"), ("Move right", "right"), ("Move up", "up"), ("Move down", "down"), ("Zoom in", "in"), ("Zoom out", "out")] {
        let at = l.find(name)[0].rect.center();
        let before = l.times("camera_move");
        l.t.h.hover_at(at);
        l.settle();
        l.button(at, Primary, true);
        l.settle();
        assert_eq!(l.last("camera_move"), json!({ "address": "10.77.0.22", "go": go }));
        l.settle();
        assert_eq!(l.times("camera_move"), before + 1, "one order, however long it is held");
        l.button(at, Primary, false);
        l.settle();
        assert_eq!(l.last("camera_move")["go"], "stop");
    }
    l.press("Home");
    assert_eq!(l.last("camera_move")["go"], "home");
    let preset = l.things().into_iter().find(|t| t.name == "Slide" || t.name == "Gate" || t.name == "Deck");
    if let Some(p) = preset { l.hit(&p, Primary); assert_eq!(l.last("camera_move")["go"], "preset") }
    // A camera that cannot move has no such buttons.
    l.press("Camera Front Gate");
    assert!(l.find("Move left").is_empty());
}

#[test]
fn hold_the_pictures() {
    let mut l = open();
    l.press("Camera Front Gate");
    sign_in(&mut l, PASSWORD);
    l.until("pictures come", |l| l.times("camera_picture") > 1);
    l.press("Hold the pictures");
    let n = l.times("camera_picture");
    std::thread::sleep(std::time::Duration::from_millis(900));
    l.settle();
    assert_eq!(l.times("camera_picture"), n);
    l.press("Let the pictures run");
    l.until("they go on", |l| l.times("camera_picture") > n);
}

#[test]
fn the_other_buttons_of_a_camera() {
    let mut l = open();
    l.press("Camera Pool");
    let n = l.times("camera");
    l.press("Read it again");
    assert_eq!(l.times("camera"), n + 1);
    sign_in(&mut l, PASSWORD);
    l.see("Signed in as");
    l.press("Sign out");
    l.see("Sign in to the camera");
    l.press("Show it in the device list");
    l.see("Your name for it");
    l.see("Axis DOME-3");
}

/// Another job of the list at the left top, by its name.
fn other_job(l: &mut Look, from: &str, to: &str) { l.page("Devices"); l.press(from); l.press(to); l.until("the other list", |l| l.has(to) && !l.has(from)); }

#[test]
fn another_house_with_the_same_addresses() {
    let mut l = open();
    l.press("Camera Front Gate");
    sign_in(&mut l, PASSWORD);
    let pictures = |l: &Look| l.t.h.output().shapes.iter().any(|s| has_picture(&s.shape));
    l.until("a picture comes", |l| pictures(l));
    other_job(&mut l, "Example House", "Lake House");
    l.page("Cameras");
    // That list is weeks old. Its camera has the same address, and is not asked by itself.
    l.see("Not checked now");
    assert!(!pictures(&l), "a picture of the other house");
    l.see("From the scan of ");
    let n = l.times("camera");
    for _ in 0..10 { l.settle() }
    assert_eq!(l.times("camera"), n);
    // Somebody wants to see this one: now it is asked.
    l.press("Camera Front Gate");
    l.until("it is asked", |l| l.times("camera") == n + 1);
    l.not("Not checked now");
    // The kept sign-in was not sent, and the page says why.
    l.see("so the kept sign-in was not sent");
    l.see("Sign in to the camera");
    assert!(!pictures(&l));
    l.press("Close");
    l.press("Scan again");
    l.see("Lake House");
    assert_eq!(l.times("scan_start"), 1);
}

#[test]
fn a_kept_sign_in_that_is_refused() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "camera", |a| {
        let mut v = house::ok("camera", a["address"].as_str().unwrap());
        if a["address"] == "10.77.0.20" { v["note"] = json!("10.77.0.20 does not accept the kept user name and password any more. Type the new ones.") }
        Ok(v)
    }));
    l.see("Front Gate");
    l.page("Cameras");
    l.press("Camera Front Gate");
    l.see("10.77.0.20 does not accept the kept user name and password any more.");
    sign_in(&mut l, PASSWORD);
    l.see("Signed in as viewer.");
    l.not("any more. Type the new ones");
}

/// Some cameras lock after a few wrong tries. A picture is asked every second, so one refusal is enough.
#[test]
fn a_refused_picture_is_not_asked_again() {
    let no = "10.77.0.20 did not accept this user name and password. Too many wrong tries can lock some devices for a while.";
    let mut l = Look::with(Start::default(), |r| r.on("net", "camera_picture", move |_| Err(AreaError::new(401, "sign_in_refused", no))));
    l.see("Front Gate");
    l.page("Cameras");
    l.press("Camera Front Gate");
    sign_in(&mut l, PASSWORD);
    l.see("Sign in again");
    l.see("10.77.0.20 did not accept");
    let end = std::time::Instant::now() + std::time::Duration::from_millis(10_400);
    while std::time::Instant::now() < end { std::thread::sleep(std::time::Duration::from_millis(200)); l.settle() }
    assert_eq!(l.times("camera_picture"), 1);
    // The way out of it.
    l.press("Sign in again");
    assert_eq!(l.last("camera_sign_out"), json!({ "address": "10.77.0.20" }));
    l.see("Sign in to the camera");
}

#[test]
fn on_hold_before_the_first_picture() {
    let mut l = open();
    l.press("Hold the pictures");
    l.press("Camera Front Gate");
    sign_in(&mut l, PASSWORD);
    l.see("On hold");
    assert_eq!(l.times("camera_picture"), 0);
    l.press("Let the pictures run");
    l.until("a picture comes", |l| l.t.h.output().shapes.iter().any(|s| has_picture(&s.shape)));
    l.not("On hold");
}

#[test]
fn another_device_has_the_address() {
    let no = "Another device has the address 10.77.0.20 now, so the kept sign-in was not sent to it. Scan again to see what it is.";
    let mut l = Look::with(Start::default(), |r| r.on("net", "camera", move |_| Err(AreaError::new(409, "other_device", no))));
    l.see("Front Gate");
    l.page("Cameras");
    l.press("Camera Front Gate");
    l.see("Another device has the address 10.77.0.20 now");
    assert_eq!(l.times("camera_picture"), 0);
    l.press("Scan again");
    l.until("it scans", |l| l.times("scan_start") == 1);
    l.see("Example House");
}

/// A UniFi camera shows its picture only to its console: nobody is asked for a sign-in that cannot work.
#[test]
fn a_unifi_camera_says_where_its_picture_is() {
    let mut l = open();
    let d = json!({ "id": 990, "key": "68:D7:9A:00:00:09", "ip": "10.77.0.99", "mac": "68:D7:9A:00:00:09", "name": "Front Porch", "kind": "camera", "maker": "Ubiquiti", "model": "UVC G5", "firmware": "5.6.27.67" });
    let seq = 1 + l.numbers;
    l.tell("net.devices", json!({ "seq": seq, "changed": [d], "removed": [], "status": { "running": false, "ended": house::now() } }));
    l.see("In UniFi Protect");
    l.press("Camera Front Porch");
    l.see("A UniFi camera gives its picture only to the UniFi console");
    l.see("5.6.27.67");
    assert!(!l.t.calls("net", "camera").iter().any(|a| a["address"] == "10.77.0.99"));
}

fn with_project() -> Look { let mut l = Look::new(Start { project: true, ..Default::default() }); l.see("Front Gate"); l.page("Cameras"); l.see("The project has the sign-in"); l }

/// The driver has the sign-in already: one click, and the password never comes to the screen.
#[test]
fn the_sign_in_of_the_project() {
    let mut l = with_project();
    l.press("Camera Front Gate");
    l.see("The driver has a sign-in: viewer.");
    l.see("rtsp://10.77.0.20:554/Streaming/Channels/101");
    l.press("Use the sign-in of the project");
    assert_eq!(l.last("camera_sign_in_project"), json!({ "address": "10.77.0.20", "id": 201, "remember": false }));
    l.see("Signed in as viewer.");
    l.press_nth("Test", 0);
    assert_eq!(l.last("project_camera_test"), json!({ "id": 201 }));
    // One of the project that no scan found stands there, too.
    l.press("Close");
    l.see("In the project, not found here (2)");
    l.see("Barn Camera");
}

/// A UniFi camera behind its console: the driver of the project knows the way to its picture.
#[test]
fn a_unifi_camera_through_the_project() {
    let mut l = with_project();
    let d = json!({ "id": 990, "key": "68:D7:9A:00:00:09", "ip": "10.77.0.99", "mac": "68:D7:9A:00:00:09", "name": "Front Porch", "kind": "camera", "maker": "Ubiquiti", "model": "UVC G5" });
    let seq = 1 + l.numbers;
    l.tell("net.devices", json!({ "seq": seq, "changed": [d], "removed": [], "status": { "running": false, "ended": house::now() } }));
    l.press("Camera Front Porch");
    l.see("The driver takes the picture from 10.77.0.4, the console.");
    l.press("Show the picture of the project");
    l.until("it is asked through its driver", |l| l.times("project_camera_picture") > 0);
    assert_eq!(l.last("project_camera_picture"), json!({ "id": 202 }));
    l.until("and its video, the same way", |l| l.times("camera_live") == 1);
    assert_eq!(l.last("camera_live"), json!({ "id": 202 }));
    l.until("a picture comes", |l| l.t.h.output().shapes.iter().any(|s| has_picture(&s.shape)));
}

/// Without a scan the cameras of the project stand there all the same.
#[test]
fn cameras_of_the_project_before_a_scan() {
    let mut l = Look::new(Start { scanned: false, project: true, ..Default::default() });
    l.page("Cameras");
    l.see("In the project, not found here (3)");
    l.see("Front Porch Camera");
}

/// The chosen camera plays; the others keep their single pictures.
#[test]
fn the_chosen_camera_plays_live() {
    use c4_area_net::video::made_up;
    let stream = made_up::start();
    let mut l = Look::with(Start::default(), |r| r.on("net", "camera_live", move |_| Ok(json!({ "state": "starting", "stream": stream }))));
    l.see("Front Gate");
    l.page("Cameras");
    l.press("Camera Front Gate");
    l.press("Use it for the other 2 cameras too");
    sign_in(&mut l, PASSWORD);
    l.see("Single pictures, about one every second.");
    made_up::picture(stream, 640, 360);
    l.see("Live video, 640 x 360");
    assert_eq!(l.t.calls("net", "camera_live"), [json!({ "address": "10.77.0.20" })]);
    let of = |l: &mut Look, ip: &str| l.t.calls("net", "camera_picture").iter().filter(|a| a["address"] == ip).count();
    let (own, other) = (of(&mut l, "10.77.0.20"), of(&mut l, "10.77.0.21"));
    l.until("another one gets its next picture", |l| of(l, "10.77.0.21") > other);
    assert!(of(&mut l, "10.77.0.20") <= own + 1);
    assert_eq!(l.times("camera_live"), 1);
    // On hold the video is let go as well.
    l.press("Hold the pictures");
    std::thread::sleep(std::time::Duration::from_millis(300));
    l.settle();
    assert!(made_up::asked(stream) >= std::time::Duration::from_millis(300), "nobody asks for pictures any more");
    l.press("Let the pictures run");
    l.until("it is started again", |l| l.times("camera_live") == 2);
    made_up::stop(stream, "codec", "The camera sends this video as H.265.");
    l.see("No live video now. The camera sends this video as H.265.");
    // Somebody changed the camera and reads it again.
    l.press("Read it again");
    l.until("the video is tried again", |l| l.times("camera_live") == 3);
    assert_eq!(l.last("camera_live"), json!({ "address": "10.77.0.20", "again": true }));
    l.press("Close");
    l.not("No live video now");
}
