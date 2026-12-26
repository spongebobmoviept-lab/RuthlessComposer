//! The part Cameras: pictures, pages, turning, recorders, bridges, and who may see them. The real engine is behind it, with its pretended OvrC.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::id;
use crate::house::ovrc::real::Real;
use area::{Msg, Value, json};
use base64::Engine as _;
use c4_area_ovrc::testing::{Answer, RECORDER_PASSWORD};
use egui::{PointerButton, vec2};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
fn start() -> (Real, Look) {
    let real = Real::new();
    real.stand.cameras();
    let mut l = Look::sized(IN, 1500.0, 2400.0, |r| real.behind(r));
    l.see("Front Gate");
    l.tab("ovrc");
    l.see("Rack Switch");
    l.page("Cameras");
    l.see("3 cameras and recorders.");
    (real, l)
}
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }
fn soon(l: &mut Look, text: &str) { l.wait(30, &format!("\"{text}\" does not come"), |l| l.has(text)) }
fn picture() -> Value {
    let mut b = vec![];
    image::RgbImage::from_pixel(64, 36, image::Rgb([40, 90, 60])).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
    json!({ "message": { "code": 200 }, "result": { "data": base64::engine::general_purpose::STANDARD.encode(b) } })
}

#[test]
fn one_picture_and_the_way_back() {
    let (real, mut l) = start();
    real.stand.instead("GET v1/luma/snapshot", Answer::Json(200, picture()), 1);
    l.press("Open Gate Camera");
    assert!(calls(&mut l, "camera_picture").is_empty(), "only when somebody asks for it");
    l.press("Show a picture");
    l.see("The picture of the camera");
    l.press("All cameras");
    l.press("Open Gate Camera");
    // It was not kept.
    l.see("Show a picture");
    assert!(!l.has("The picture of the camera"));
    // To the device itself, and from there back to the same place.
    l.press("Show it under Devices");
    l.press("Its picture and settings");
    l.see("Gate Camera");
    assert_eq!(calls(&mut l, "camera_picture"), [json!({ "device": id(0x106) })]);
    l.press("All cameras");
    l.press("In the house? See them live under Network");
    assert!(l.t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "net", data, .. } if data == "net.cameras")));
}

#[test]
fn a_setting_goes_out_alone_and_comes_back() {
    let (real, mut l) = start();
    l.press("Open Gate Camera");
    l.press("Picture");
    l.until("the page", |l| !l.find("Brightness").is_empty());
    assert!(l.find("Save...")[0].off, "nothing is different yet");
    // Pull the brightness somewhere else.
    let t = l.find("Brightness").remove(0);
    l.click_at(t.rect.left_center() + vec2(t.rect.width() * 0.9, 0.0), PointerButton::Primary);
    l.until("something to save", |l| !l.find("Save...")[0].off);
    l.press("Save...");
    l.see("Brightness to");
    l.press("Back to the form");
    // What was filled in is still there.
    l.press("Save...");
    l.press("Change them");
    l.wait(30, "it is saved", |l| l.find("Save...").first().is_some_and(|b| b.off) && !l.find("As before the last change...").is_empty());
    let (call, body) = real.last();
    assert!(call.contains("imagesettings") && body.as_object().unwrap().len() == 2 && body["brightness"].as_i64().unwrap() > 50, "{call} {body}");
    l.press("As before the last change...");
    l.press("Put it back");
    l.wait(30, "it is back", |_| real.last().1["brightness"] == 50);
}

#[test]
fn an_area_is_drawn_on_the_picture() {
    let (real, mut l) = start();
    l.press("Open Gate Camera");
    l.press("Areas");
    l.until("the page", |l| !l.find("Draw it: Area 2").is_empty() || !l.find("One more corner: Area 2").is_empty());
    if !l.find("Draw it: Area 2").is_empty() { l.press("Draw it: Area 2") }
    l.press("One more corner: Area 2");
    l.press("Save...");
    l.press("Change them");
    soon(&mut l, "As before the last change...");
    let body = real.last().1;
    assert!(body["intrusionArea2"].as_array().is_some_and(|p| p.len() >= 5), "{body}");
}

#[test]
fn a_camera_turns_for_a_moment() {
    let (real, mut l) = start();
    l.press("Open Gate Camera");
    l.press("Turn and zoom");
    l.see("2 Drive");
    l.press("Left...");
    l.press("Move it");
    l.wait(30, "it moved, and stopped", |_| real.last().1["action"] == "Stop");
    l.press("Go to Drive...");
    l.press("Yes, do it");
    l.wait(30, "it goes there", |_| real.last().0.contains("presets/run"));
    l.press("Make a path...");
    l.write("Name", "Night");
    l.press("Add a stop");
    l.press("Save...");
    l.press("Yes, do it");
    l.wait(30, "the path", |_| real.last().1["traceName"] == "Night");
    l.press("Delete the place Drive...");
    l.write("The name", "Gate Camera");
    l.press("Delete");
    l.wait(30, "it is deleted", |_| real.last().0.starts_with("DELETE"));
}

#[test]
fn a_recorder_its_disks_and_its_sign_in() {
    let (real, mut l) = start();
    l.press("Open Rack Recorder");
    l.press("Cameras and disks");
    l.see("recordings from 2026-11-20 00:00");
    let one = l.things().into_iter().map(|t| t.name).find(|n| n.starts_with("Rename ") && n.ends_with("...")).unwrap();
    l.press(&one);
    l.write("Name", "Pool Side");
    l.press("Save...");
    l.press("Rename it");
    l.wait(30, "the new name", |_| real.last().1.to_string().contains("Pool Side"));
    // Erasing wants the name, and a no sends nothing.
    let n = real.stand.changes().len();
    let erase = l.things().into_iter().map(|t| t.name).find(|n| n.starts_with("Prepare ")).unwrap();
    l.press(&erase);
    l.until("the question", |l| !l.find("Erase it").is_empty());
    assert!(l.find("Erase it")[0].off && real.stand.changes().len() == n);
    l.press("Cancel");
    assert!(!l.has(RECORDER_PASSWORD));
    l.press("Show the support sign-in");
    l.see(RECORDER_PASSWORD);
    l.press("Hide it");
    l.not(RECORDER_PASSWORD);
    l.press("Messages to the owner");
    l.press("Gate: somebody crosses a line");
    l.press("Save...");
    l.see("Tell him before");
    if !l.find("The name").is_empty() { l.write("The name", "Rack Recorder") }
    l.press("Change them");
    l.wait(30, "the messages", |_| !real.last().1["pushNotifications"].is_null());
    assert_eq!((calls(&mut l, "camera_messages").len(), calls(&mut l, "camera_set").len()), (1, 0));
}

#[test]
fn a_bridge_looks_for_a_package() {
    let (real, mut l) = start();
    l.press("Open Camera Bridge");
    l.press("Areas");
    l.press("Door");
    l.press("A package came");
    l.press("Save...");
    l.press("Change it");
    l.wait(30, "it went out", |_| real.last().1["packageDetection"] == true);
    // The corners stay where they were.
    assert_eq!(calls(&mut l, "bridge_area").last().unwrap()["set"], json!({ "package_came": true }));
}

#[test]
fn the_owner_gets_them_and_is_asked() {
    let (real, mut l) = start();
    l.press("Hand them over to the owner...");
    l.see("cannot take them back yourself");
    l.write("The name", "Main House");
    l.press("Hand them over");
    soon(&mut l, "Ask the owner...");
    l.take("How long", "for 24 hours");
    l.press("Ask the owner...");
    l.write("The name", "Main House");
    l.press("Send the mail");
    l.wait(30, "the mail", |_| real.last().1["duration"] == "24h");
    // Nothing can be opened there, and it says why.
    l.press("Open Gate Camera");
    l.see("belong to the owner alone now");
    assert!(l.find("Show a picture")[0].off);
}

/// Nothing is cut off, and nothing hangs out of a small window.
#[test]
fn it_fits_into_a_small_window() {
    let (_real, mut l) = start();
    l.size(1008.0, 640.0);
    let fits = |l: &Look, at: &str| {
        let w = l.t.h.ctx.content_rect();
        let bad: Vec<String> = l.things().iter().filter(|t| t.rect.right() > w.right() + 0.5 && t.rect.is_positive()).map(|t| t.name.clone()).chain(l.painted().iter().filter(|p| p.short && p.rect.left() > 330.0).map(|p| p.text.clone())).collect();
        assert!(bad.is_empty(), "{at}: {bad:?}");
    };
    fits(&l, "the list");
    l.press("Open Gate Camera");
    for (page, key) in [("Picture", "Brightness"), ("Lines", "Save..."), ("Movement", "Save..."), ("Movement: hours", "Save..."), ("Turn and zoom", "Left..."), ("What is on the card", "Show the support sign-in")] {
        if l.find(page).is_empty() { continue }
        l.press(page);
        l.until(page, |l| !l.find(key).is_empty());
        fits(&l, page);
    }
    l.press("All cameras");
    l.press("Open Rack Recorder");
    l.press("Cameras and disks");
    l.see("RAID");
    fits(&l, "the recorder");
}
