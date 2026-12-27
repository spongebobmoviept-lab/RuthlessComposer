//! The tab Connections of a plan: lines are pulled, picked and removed by hand, and the plan says the same afterwards.
//! The same connections are a list too, where they are made by dragging: what is done in one view shows in the other.
//!
//! Nothing is made up between the hand and the plan: every change is kept, the plan is written again with the
//! drivers of a small house (they are made here), and the page shows what that says.
use area::record::Recording;
use area::testing::Bench;
use area::{Value, json};
use c4_area_plan::example::Here;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn conn(id: i64, name: &str, kind: i64, takes: bool, classes: &[&str]) -> String {
    format!("<connection><id>{id}</id><connectionname>{name}</connectionname><type>{kind}</type><consumer>{}</consumer><classes>{}</classes></connection>", if takes { "True" } else { "False" }, classes.iter().map(|c| format!("<class><classname>{c}</classname></class>")).collect::<String>())
}
fn driver(more: &str, conns: &[String]) -> String { format!("<devicedata><name>x</name>{more}<connections>{}</connections></devicedata>", conns.concat()) }

/// The drivers of a den with a TV, a receiver, two players, two lights and a keypad.
fn drivers(dir: &Path) {
    let put = |f: &str, t: String| std::fs::write(dir.join(f), t).unwrap();
    let own = |class: &str| conn(5001, "Its device", 2, true, &[class]);
    put("roomdevice.c4i", driver("", &[conn(1, "Video End-Point", 7, true, &["VIDEO_SELECTION"]), conn(2, "Audio End-Point", 7, true, &["AUDIO_SELECTION"]), conn(3, "Video's Audio", 7, true, &["AUDIO_SELECTION"]), conn(4, "Video Volume", 7, true, &["AUDIO_VOLUME"]), conn(5, "Audio Volume", 7, true, &["AUDIO_VOLUME"])]));
    put("box.c4i", driver("", &[own("BOX")]));
    put("light_v2.c4i", driver("", &[own("LIGHT_V2")]));
    put("keypad_proxy.c4i", driver("", &[own("KEYPAD")]));
    put("player.c4i", driver("<proxy>box</proxy>", &[conn(5001, "Player", 2, false, &["BOX"]), conn(2000, "HDMI Out", 5, false, &["HDMI"]), conn(4000, "Sound Out", 6, false, &["DIGITAL_OPTICAL", "STEREO"]), conn(7000, "Room Selection - Output", 7, false, &["VIDEO_SELECTION", "AUDIO_SELECTION"])]));
    put("receiver.c4i", driver("<proxy>box</proxy>", &[
        conn(5001, "Receiver", 2, false, &["BOX"]), conn(1000, "HDMI 1", 5, true, &["HDMI"]), conn(1001, "HDMI 2", 5, true, &["HDMI"]), conn(3000, "Music In", 6, true, &["STEREO", "DIGITAL_OPTICAL"]),
        conn(2000, "HDMI Out", 5, false, &["HDMI"]), conn(7000, "Output End-Point", 7, false, &["VIDEO_SELECTION", "AUDIO_SELECTION", "AUDIO_VOLUME"]),
    ]));
    put("screen.c4i", driver("<proxy>box</proxy>", &[conn(5001, "TV", 2, false, &["BOX"]), conn(1000, "HDMI 1", 5, true, &["HDMI"]), conn(1001, "HDMI 2", 5, true, &["HDMI"]), conn(7000, "Room Selection - Output", 7, false, &["VIDEO_SELECTION", "AUDIO_SELECTION", "AUDIO_VOLUME"])]));
    put("lamp.c4i", driver("<proxy>light_v2</proxy>", &[conn(5001, "Lamp", 2, false, &["LIGHT_V2"]), conn(200, "Top Button Link", 1, false, &["BUTTON_LINK"]), conn(201, "Bottom Button Link", 1, false, &["BUTTON_LINK"]), conn(202, "Toggle Button Link", 1, false, &["BUTTON_LINK"])]));
    put("control4_pad.c4i", driver("<proxies><proxy proxybindingid=\"5001\" name=\"Pad\">keypad_proxy</proxy></proxies>", &[conn(5001, "Pad", 2, false, &["KEYPAD"])]));
}

fn plan() -> Value {
    let d = |room: &str, name: &str, driver: &str| json!({ "name": name, "room": room, "driver": driver });
    json!({
        "house": "Lake House", "floors": [{ "name": "Main", "rooms": ["Den", "Rack"] }],
        "devices": [d("Rack", "Player", "player.c4i"), d("Rack", "Streamer", "player.c4i"), d("Den", "Receiver", "receiver.c4i"), d("Den", "TV", "screen.c4i"), d("Den", "Lamp", "lamp.c4i"), d("Den", "Cans", "lamp.c4i"), d("Den", "Keypad", "control4_pad.c4i")],
        "cables": [{ "from": "Player:HDMI Out", "to": "Receiver:HDMI 1" }, { "from": "Receiver:HDMI Out", "to": "TV:HDMI 1" }],
        "rooms": { "Den": { "watch": "TV" } },
        "scenes": [{ "name": "Movie", "lights": { "Cans": 20 } }],
        "keypads": { "Den/Keypad": [{ "name": "Cans", "toggle": "Cans" }, { "name": "Later" }] },
    })
}

/// The page on the tab Connections, the plan as it is kept, and how the program reads it.
struct House { t: Bench, kept: Arc<Mutex<Value>>, dir: PathBuf }
impl Drop for House { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
impl House {
    fn new(test: &str) -> House { House::with(test, plan()) }
    fn with(test: &str, plan: Value) -> House { House::begun(test, plan, None) }
    /// The list of the connections, not the map.
    fn list(test: &str) -> House { let mut h = House::new(test); h.view("Control/AV"); h }
    /// `view`: what the program remembers from the last time.
    fn begun(test: &str, plan: Value, view: Option<&str>) -> House { House::joined(test, plan, view, |r, _| r) }
    /// `more`: what the house says that is connected; it gets the plan as it is kept.
    fn joined(test: &str, plan: Value, view: Option<&str>, more: impl FnOnce(Recording, Arc<Mutex<Value>>) -> Recording) -> House {
        let dir = std::env::temp_dir().join(format!("wires-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        drivers(&dir);
        let (kept, here) = (Arc::new(Mutex::new(plan)), Here::of_folder(&dir));
        let (a, b, c) = (kept.clone(), kept.clone(), kept.clone());
        let rec = Recording::default()
            .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 7, "rooms": 2 }], "example": "Example House", "folder": "" })))
            .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
            .on("plan", "open", move |v| Ok(json!({ "name": v["name"], "plan": *a.lock().unwrap(), "text": "{}" })))
            .on("plan", "keep", move |v| { *b.lock().unwrap() = v["plan"].clone(); Ok(json!({ "name": v["name"] })) })
            .on("plan", "look", move |_| Ok(c4_area_plan::shown(&c.lock().unwrap(), &here, Path::new("/"))));
        let mut t = Bench::sized(ui_plan::module(), more(rec, kept.clone()), 1500.0, 1000.0);
        t.world().shared.project = "Lake House".into();
        t.settle();
        if let Some(v) = view { t.world().settings.set("plan.wires.view", v) }
        t.click("Lake House");
        t.click("Connections");
        t.h.run_steps(30);
        House { t, kept, dir }
    }
    /// Somewhere on the page these words stand.
    fn says(&self, words: &str) -> bool { self.t.names().iter().any(|n| n.contains(words)) }
    fn kept(&self) -> Value { self.kept.lock().unwrap().clone() }
    /// What the program says about the plan as it is kept now: nothing may be wrong with it, ever.
    fn look(&self) -> Value {
        let l = c4_area_plan::shown(&self.kept(), &Here::of_folder(&self.dir), Path::new("/"));
        assert_eq!((&l["ok"], &l["problems"]), (&json!(true), &json!([])), "the plan stays right");
        l
    }
    /// The lines the program reads out of the plan: "Rack/Player HDMI Out > Den/Receiver HDMI 1".
    fn lines(&self) -> Vec<String> { House::told(&self.look()) }
    /// The same while a driver is missing.
    fn lines_so_far(&self) -> Vec<String> { House::told(&c4_area_plan::shown(&self.kept(), &Here::of_folder(&self.dir), Path::new("/"))) }
    fn told(l: &Value) -> Vec<String> { l["joined"].as_array().unwrap().iter().map(|j| format!("{} {} > {} {}", j["from"].as_str().unwrap(), j["out"].as_str().unwrap(), j["to"].as_str().unwrap(), j["into"].as_str().unwrap())).collect() }
    fn at(&self, name: &str) -> egui::Rect { use egui_kittest::kittest::Queryable; self.t.h.get_all_by_label(name).next().unwrap_or_else(|| panic!("no {name}: {:?}", self.t.names())).rect() }
    fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) { self.t.h.event(Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }) }
    /// The pointer goes there and rests, long enough for a box to open.
    fn rest(&mut self, p: Pos2) { for i in 0..8 { self.t.h.hover_at(p + vec2(0.2 * (i % 2) as f32, 0.0)); self.t.h.step() } }
    /// Take the line at a dot and go away from it with the button held.
    fn take(&mut self, from: &str) {
        let a = self.at(from).center();
        self.t.h.hover_at(a); self.t.h.step();
        self.button(a, PointerButton::Primary, true); self.t.h.step();
        for d in 1..5 { self.t.h.hover_at(a + vec2(6.0, 2.0) * d as f32); self.t.h.step() }
    }
    fn let_go(&mut self, p: Pos2) { self.rest(p); self.button(p, PointerButton::Primary, false); self.t.h.run_steps(12) }
    /// Pull a line from a dot to a dot of another box, which may only show while the line rests on that box.
    fn pull(&mut self, from: &str, over: &str, to: &str) {
        self.take(from);
        let b = self.head(over); self.rest(b); self.t.h.run_steps(12);
        let c = self.at(to).center(); self.let_go(c);
    }
    /// Pull a line from a dot and let it go on a box, on none of its dots.
    fn pull_onto(&mut self, from: &str, onto: &str) {
        self.take(from);
        let b = self.head(onto); self.rest(b); self.t.h.run_steps(12);
        let b = self.head(onto); self.let_go(b);
    }
    /// Where a box has its name: no dot is there.
    fn head(&self, name: &str) -> Pos2 { let r = self.at(name); r.center_top() + vec2(0.0, 12.0) }
    /// Half way along the line between two dots.
    fn middle(&self, from: &str, to: &str) -> Pos2 { let (a, b) = (self.at(from), self.at(to)); let (p, q) = (egui::pos2(a.right() - 11.0, a.center().y), egui::pos2(b.left() + 11.0, b.center().y)); p + (q - p) * 0.5 }
    fn click_at(&mut self, p: Pos2, button: PointerButton) { self.t.h.hover_at(p); self.t.h.step(); self.t.h.step(); self.button(p, button, true); self.button(p, button, false); self.t.settle() }
    /// The pointer leaves the map, so that the words below it are about all of it.
    fn away(&mut self) { let p = self.at("Connections").center(); self.t.h.hover_at(p); self.t.h.run_steps(3) }
    fn undo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); self.t.h.run_steps(12) }
    fn redo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.redo(&ops); self.t.h.run_steps(12) }

    // ------------------------------------------------------------ the list
    /// The other view of the same tab: "Control/AV" is the list, "Map" the lines.
    fn view(&mut self, name: &str) { self.t.click(name); self.t.h.run_steps(30) }
    /// The rows of the tree at the left that are called so.
    fn in_tree(&self, name: &str) -> Vec<egui::Rect> { use egui_kittest::kittest::Queryable; self.t.h.query_all_by_role_and_label(Role::TreeItem, name).map(|n| n.rect()).collect() }
    /// Choose a device, a room or a scene in the tree.
    fn choose(&mut self, name: &str) { let p = self.in_tree(name).first().unwrap_or_else(|| panic!("{name} is not in the tree: {:?}", self.t.names())).center(); self.click_at(p, PointerButton::Primary) }
    /// The rows of both lists that are called so, from the top down, each with what its other cells say.
    fn rows(&self, name: &str) -> Vec<(egui::Rect, String)> {
        use egui_kittest::kittest::{NodeT, Queryable};
        let mut v: Vec<(egui::Rect, String)> = self.t.h.query_all_by_role_and_label(Role::Row, name).map(|n| (n.rect(), n.accesskit_node().description().unwrap_or_default())).collect();
        v.sort_by(|a, b| a.0.top().total_cmp(&b.0.top()));
        v
    }
    /// Where the list of what fits begins: the connections of the chosen device stand above it.
    fn below(&self) -> f32 { use egui_kittest::kittest::Queryable; self.t.h.query_all_by_label_contains(" Devices").map(|n| n.rect().top()).fold(f32::MAX, f32::min) }
    /// A connection of the chosen device: where its row is, and what the rest of the row says.
    fn point(&self, name: &str) -> (Pos2, String) { let y = self.below(); self.rows(name).into_iter().find(|r| r.0.top() < y).map(|r| (r.0.center(), r.1)).unwrap_or_else(|| panic!("no connection {name}: {:?}", self.t.names())) }
    /// A row of what fits, by its device and the name of its connection.
    fn fit(&self, device: &str, name: &str) -> (Pos2, String) {
        let y = self.below();
        self.rows(device).into_iter().find(|r| r.0.top() > y && (r.1 == name || r.1.starts_with(&format!("{name}, ")))).map(|r| (r.0.center(), r.1)).unwrap_or_else(|| panic!("{device}, {name} is not among what fits: {:?}", self.rows(device)))
    }
    fn pick(&mut self, name: &str) { let p = self.point(name).0; self.click_at(p, PointerButton::Primary) }
    fn double_at(&mut self, p: Pos2) {
        // Every event takes a while here, which is too slow for a real double click.
        self.t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.8);
        self.t.h.hover_at(p); self.t.h.step();
        for _ in 0..2 { self.button(p, PointerButton::Primary, true); self.button(p, PointerButton::Primary, false); self.t.h.step() }
        self.t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.3);
        self.t.h.run_steps(12);
    }
    /// Pick something up, carry it over and put it down.
    fn carry(&mut self, a: Pos2, b: Pos2) {
        self.t.h.hover_at(a); self.t.h.step();
        self.button(a, PointerButton::Primary, true); self.t.h.step();
        for d in 1..6 { self.t.h.hover_at(a + vec2(3.0, 2.0) * d as f32); self.t.h.step() }
        self.t.h.hover_at(b); self.t.h.step(); self.t.h.hover_at(b + vec2(1.0, 0.0)); self.t.h.step();
        self.button(b, PointerButton::Primary, false); self.t.h.run_steps(12);
    }
    fn keeps(&mut self) -> usize { self.t.calls("plan", "keep").len() }
}

#[test]
fn every_box_shows_where_a_line_can_still_go() {
    let mut h = House::new("free");
    let t = &mut h.t;
    // What is joined, and what waits for a line: inputs, outputs, what the rooms use, buttons.
    assert!(t.sees("Player: HDMI Out") && t.sees("Receiver: HDMI 1") && t.sees("Receiver: HDMI 2") && t.sees("Receiver: Music In") && t.sees("TV: HDMI 2"), "{:?}", t.names());
    assert!(t.sees("Den: Video End-Point") && t.sees("Den: Audio End-Point 1") && t.sees("Rack: Video End-Point") && t.sees("Keypad: Later") && t.sees("Keypad: New button") && t.sees("Lamp: Toggle") && t.sees("Movie: On"), "{:?}", t.names());
    // A device without a line stands there too, after the joined ones.
    assert!(t.sees("Streamer: HDMI Out") && h.at("Streamer").top() > h.at("Player").top());
    let t = &mut h.t;
    assert!(t.sees("5 connections. Drag from one dot to another to connect them. Click a connection and press Delete to disconnect it."), "{:?}", t.names());
    // What a button seldom does waits behind the caret, and nothing else moves when it comes out.
    assert!(!t.sees("Lamp: On") && !t.sees("Den: Temperature"), "nothing in this house gives a temperature");
    let before = h.at("Receiver").min;
    h.t.click("Show 2 more: Lamp"); h.t.h.run_steps(20);
    assert!(h.t.sees("Lamp: On") && h.t.sees("Lamp: Off") && h.at("Receiver").min == before);
    // The kind on top limits what is shown.
    h.t.click("Video 3"); h.t.h.run_steps(30);
    let t = &mut h.t;
    assert!(t.sees("Receiver: HDMI 2") && t.sees("Den: Video End-Point") && t.sees("Rack: Video End-Point") && !t.sees("Receiver: Music In") && !t.sees("Keypad: Later") && !t.sees("Den: Audio End-Point 1"), "{:?}", t.names());
    assert!(t.sees("3 connections. Drag from one dot to another to connect them. Click a connection and press Delete to disconnect it."));
    // Nothing tells anybody to go and change the text any more.
    h.t.right_click("Receiver: HDMI 2");
    assert!(h.t.sees("Drag from this dot to connect it") && h.t.sees("Show this device") && !h.t.names().iter().any(|n| n.contains("under Text")), "{:?}", h.t.names());
}

#[test]
fn a_line_is_pulled_from_a_player_to_a_receiver_and_taken_back() {
    let mut h = House::new("pull");
    h.pull("Streamer: HDMI Out", "Receiver", "Receiver: HDMI 2");
    // A cable with both names and its kind: the writer takes exactly these two.
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Streamer:HDMI Out", "to": "Den/Receiver:HDMI 2", "kind": "HDMI" }));
    assert!(h.lines().contains(&"Rack/Streamer HDMI Out > Den/Receiver HDMI 2".to_string()), "{:?}", h.lines());
    h.away();
    assert!(h.t.sees("6 connections. Drag from one dot to another to connect them. Click a connection and press Delete to disconnect it."), "the screen says what the plan says: {:?}", h.t.names());
    assert_eq!(h.t.world().undo.next_undo(), Some("connect Rack Streamer to Den Receiver"));
    h.undo();
    assert_eq!(h.kept()["cables"].as_array().unwrap().len(), 2);
    assert!(h.t.sees("5 connections. Drag from one dot to another to connect them. Click a connection and press Delete to disconnect it."));
    h.redo();
    assert_eq!(h.lines().len(), 6);
    // The other way round is the same line: from the input back to an output.
    h.pull("TV: HDMI 2", "Player", "Player: HDMI Out");
    assert_eq!(h.kept()["cables"][3], json!({ "from": "Rack/Player:HDMI Out", "to": "Den/TV:HDMI 2", "kind": "HDMI" }));
    assert_eq!(h.t.world().undo.next_undo(), Some("connect Rack Player to Den TV"));
}

#[test]
fn let_go_on_a_box_takes_its_one_free_end_and_in_the_open_nothing_happens() {
    let mut h = House::new("onto");
    // The receiver has one input for sound, and it is free.
    h.pull_onto("Player: Sound Out", "Receiver");
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Player:Sound Out", "to": "Den/Receiver:Music In", "kind": "STEREO" }));
    h.look();
    // Two inputs fit a picture, and one of them is free.
    h.pull_onto("Streamer: HDMI Out", "TV");
    assert_eq!(h.kept()["cables"][3], json!({ "from": "Rack/Streamer:HDMI Out", "to": "Den/TV:HDMI 2", "kind": "HDMI" }));
    // Nothing on a player takes a picture.
    h.pull_onto("Receiver: HDMI Out", "Streamer");
    assert!(h.says("Nothing on Streamer takes HDMI Out"), "{:?}", h.t.names());
    // In the open: no line, and no words about it.
    h.take("Streamer: Sound Out");
    let far = h.at("Streamer: Sound Out").center() + vec2(60.0, 130.0);
    h.let_go(far);
    assert_eq!(h.t.calls("plan", "keep").len(), 2);
    h.look();
}

#[test]
fn an_input_that_is_taken_gives_up_its_line() {
    let mut h = House::new("replace");
    h.pull("Streamer: HDMI Out", "Receiver", "Receiver: HDMI 1");
    // The old cable is gone and the new one stands in its place, in one step.
    assert_eq!(h.kept()["cables"], json!([{ "from": "Rack/Streamer:HDMI Out", "to": "Den/Receiver:HDMI 1", "kind": "HDMI" }, { "from": "Receiver:HDMI Out", "to": "TV:HDMI 1" }]));
    assert!(h.t.sees("This replaced the connection from Rack Player to Den Receiver"), "{:?}", h.t.names());
    assert_eq!(h.lines().iter().filter(|l| l.ends_with("Den/Receiver HDMI 1")).collect::<Vec<_>>(), ["Rack/Streamer HDMI Out > Den/Receiver HDMI 1"]);
    assert_eq!(h.t.calls("plan", "keep").len(), 1);
    h.undo();
    assert_eq!(h.kept()["cables"], plan()["cables"]);
    // An output goes to as many inputs as somebody wants: nothing is replaced.
    h.pull("Player: HDMI Out", "TV", "TV: HDMI 2");
    assert_eq!(h.kept()["cables"].as_array().unwrap().len(), 3);
    h.look();
}

/// The end of a line is pulled to another dot: the cable is plugged in there, and stays the same cable in the plan.
#[test]
fn the_plug_of_a_cable_is_pulled_to_another_input() {
    let mut h = House::new("move");
    h.pull("Receiver: HDMI 1", "Receiver", "Receiver: HDMI 2");
    assert_eq!(h.kept()["cables"], json!([{ "from": "Rack/Player:HDMI Out", "to": "Den/Receiver:HDMI 2", "kind": "HDMI" }, { "from": "Receiver:HDMI Out", "to": "TV:HDMI 1" }]));
    assert_eq!(h.t.world().undo.next_undo(), Some("connect Rack Player to Den Receiver"));
    assert!(h.lines().contains(&"Rack/Player HDMI Out > Den/Receiver HDMI 2".to_string()) && h.lines().len() == 5, "{:?}", h.lines());
    // Over to another device, into an input that is taken: that cable goes, and it is said.
    h.pull("Receiver: HDMI 2", "TV", "TV: HDMI 1");
    assert_eq!(h.kept()["cables"], json!([{ "from": "Rack/Player:HDMI Out", "to": "Den/TV:HDMI 1", "kind": "HDMI" }]));
    assert!(h.t.sees("This replaced the connection from Receiver to TV"), "{:?}", h.t.names());
    h.look();
    h.undo();
    assert_eq!(h.kept()["cables"].as_array().unwrap().len(), 2);
}

/// Two plugs that take more than one kind of cable: the line says which one is pulled there.
#[test]
fn the_kind_of_a_cable_is_chosen_on_its_line() {
    let mut h = House::new("kind");
    h.pull_onto("Player: Sound Out", "Receiver");
    assert_eq!(h.kept()["cables"][2]["kind"], "STEREO");
    let m = h.middle("Player: Sound Out", "Receiver: Music In");
    h.click_at(m, PointerButton::Secondary);
    h.t.click("Which cable");
    h.t.click("Digital audio, optical");
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Player:Sound Out", "to": "Den/Receiver:Music In", "kind": "DIGITAL_OPTICAL" }));
    assert_eq!(h.t.world().undo.next_undo(), Some("kind of the connection from Rack Player to Den Receiver"));
    assert!(h.look()["joined"].as_array().unwrap().iter().any(|j| j["into"] == "Music In" && j["kind"] == "DIGITAL_OPTICAL"));
    // HDMI is HDMI: nothing to choose.
    let m = h.middle("Player: HDMI Out", "Receiver: HDMI 1");
    h.click_at(m, PointerButton::Secondary);
    assert!(h.t.sees("Disconnect") && !h.t.sees("Which cable"), "{:?}", h.t.names());
}

/// A cable that says no input takes the first one that is free. It must not get another one because a cable before it changed.
#[test]
fn the_other_cables_keep_their_ends() {
    let mut p = plan();
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Disc", "room": "Rack", "driver": "player.c4i" }));
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Streamer", "to": "Receiver", "kind": "HDMI" }));
    let mut h = House::with("order", p);
    assert!(h.lines().contains(&"Rack/Streamer HDMI Out > Den/Receiver HDMI 2".to_string()));
    h.pull("Disc: HDMI Out", "Receiver", "Receiver: HDMI 1");
    assert_eq!(h.kept()["cables"][0], json!({ "from": "Rack/Disc:HDMI Out", "to": "Den/Receiver:HDMI 1", "kind": "HDMI" }));
    let lines = h.lines();
    assert!(lines.contains(&"Rack/Disc HDMI Out > Den/Receiver HDMI 1".to_string()) && lines.contains(&"Rack/Streamer HDMI Out > Den/Receiver HDMI 2".to_string()), "{lines:?}");
}

#[test]
fn a_line_is_picked_and_removed() {
    let mut h = House::new("cut");
    let m = h.middle("Player: HDMI Out", "Receiver: HDMI 1");
    h.click_at(m, PointerButton::Primary);
    assert!(h.t.sees("Disconnect") && h.t.sees("Player, HDMI Out goes to Receiver, HDMI 1. Delete disconnects it, Esc lets go."), "{:?}", h.t.names());
    // Esc lets it go again.
    h.t.key(Key::Escape);
    assert!(!h.t.sees("Disconnect"));
    h.t.key(Key::Delete);
    assert!(h.t.calls("plan", "keep").is_empty(), "nothing is picked");
    h.click_at(m, PointerButton::Primary);
    h.t.key(Key::Delete);
    assert_eq!(h.kept()["cables"], json!([{ "from": "Receiver:HDMI Out", "to": "TV:HDMI 1" }]));
    assert_eq!(h.t.world().undo.next_undo(), Some("disconnect Rack Player from Den Receiver"));
    assert!(h.t.sees("Receiver: HDMI 1") && h.t.sees("4 connections. Drag from one dot to another to connect them. Click a connection and press Delete to disconnect it."), "its ends are free again: {:?}", h.t.names());
    h.look();
    h.undo();
    assert_eq!(h.kept()["cables"], plan()["cables"]);
    // The right mouse button, and Backspace, do the same.
    let m = h.middle("Receiver: HDMI Out", "TV: HDMI 1");
    h.click_at(m, PointerButton::Secondary);
    h.t.click("Disconnect");
    assert_eq!(h.kept()["cables"], json!([{ "from": "Player:HDMI Out", "to": "Receiver:HDMI 1" }]));
    let m = h.middle("Player: HDMI Out", "Receiver: HDMI 1");
    h.click_at(m, PointerButton::Primary);
    h.t.key(Key::Backspace);
    assert!(h.kept().get("cables").is_none());
    h.look();
}

#[test]
fn a_device_pulled_to_a_room_is_what_the_room_uses() {
    let mut h = House::new("room");
    h.pull("Receiver: Output", "Den", "Den: Audio End-Point 1");
    assert_eq!(h.kept()["rooms"]["Den"], json!({ "watch": "TV", "listen": "Den/Receiver:Output End-Point" }));
    assert_eq!(h.t.world().undo.next_undo(), Some("connect Receiver to Den"));
    assert!(h.lines().contains(&"Den/Receiver Output End-Point > Den listen".to_string()));
    // The room hears the TV it watches by itself: that line is not in the plan, so it cannot be taken out.
    h.t.right_click("Den: Video's Audio End-Point 1");
    h.t.click("Disconnect");
    assert!(h.says("Den hears what it watches from TV. Connect a receiver to \"Video's Audio End-Point 1\" to hear it there, or disconnect \"Video End-Point\""), "{:?}", h.t.names());
    assert_eq!(h.t.calls("plan", "keep").len(), 1);
    // Another one takes its place.
    h.pull("Receiver: Output", "Den", "Den: Video's Audio End-Point 1");
    assert_eq!(h.kept()["rooms"]["Den"]["watch sound"], "Den/Receiver:Output End-Point");
    // What a room watches is changed from the room, too: the old line goes.
    h.pull("Den: Video End-Point", "Receiver", "Receiver: Output");
    assert_eq!(h.kept()["rooms"]["Den"]["watch"], "Den/Receiver:Output End-Point");
    assert!(h.t.sees("This replaced the connection from TV to Den"), "{:?}", h.t.names());
    // And taken away with the right mouse button on its dot.
    h.t.right_click("Den: Audio End-Point 1");
    h.t.click("Disconnect");
    assert_eq!(h.kept()["rooms"]["Den"], json!({ "watch": "Den/Receiver:Output End-Point", "watch sound": "Den/Receiver:Output End-Point" }));
    assert_eq!(h.t.world().undo.next_undo(), Some("disconnect Receiver from Den"));
    h.look();
}

#[test]
fn a_button_pulled_to_a_light_switches_it() {
    let mut h = House::new("button");
    h.t.click("Button Links 1"); h.t.h.run_steps(30);
    // A button that did nothing yet, let go on the light: it toggles it.
    h.pull_onto("Keypad: Later", "Lamp");
    assert_eq!(h.kept()["keypads"]["Den/Keypad"], json!([{ "name": "Cans", "toggle": "Cans" }, { "name": "Later", "toggle": "Lamp" }]));
    assert_eq!(h.t.world().undo.next_undo(), Some("connect Keypad to Lamp"));
    assert!(h.lines().contains(&"Den/Keypad Later > Den/Lamp Toggle".to_string()), "{:?}", h.lines());
    // A keypad that has room gets a new button for what the line goes to, here a scene.
    h.pull_onto("Keypad: New button", "Movie");
    assert_eq!(h.kept()["keypads"]["Den/Keypad"][2], json!({ "name": "Movie", "scene": "Movie" }));
    // A button does one thing: pulled to another light, it lets go of the first.
    h.pull_onto("Keypad: Cans", "Lamp");
    assert_eq!(h.kept()["keypads"]["Den/Keypad"][0], json!({ "name": "Cans", "toggle": "Lamp" }));
    assert!(h.t.sees("This replaced the connection from Keypad to Cans"), "{:?}", h.t.names());
    // From the light to the keypad is the same, and a line that is taken out leaves the button where it is.
    h.pull_onto("Cans: Toggle", "Keypad");
    assert_eq!(h.kept()["keypads"]["Den/Keypad"][3], json!({ "name": "Cans", "toggle": "Cans" }));
    // The line bends round what is in its way: somewhere around its middle the pointer is on it.
    let m = h.middle("Keypad: Later", "Lamp: Toggle");
    let on = (0..200).map(|i| m + vec2((i % 10) as f32 * 8.0 - 40.0, (i / 10) as f32 * 8.0 - 80.0)).find(|p| { h.t.h.hover_at(*p); h.t.h.run_steps(2); h.says("Keypad, Later goes to Lamp") });
    h.click_at(on.unwrap_or_else(|| panic!("the line is nowhere: {:?}", h.t.names())), PointerButton::Primary);
    h.t.key(Key::Delete);
    assert_eq!(h.kept()["keypads"]["Den/Keypad"][1], json!({ "name": "Later" }));
    h.look();
}

#[test]
fn what_does_not_fit_is_refused_with_the_reason() {
    let mut h = House::new("refuse");
    // A cable is not what a room watches.
    h.pull("Player: HDMI Out", "Den", "Den: Audio End-Point 1");
    assert!(h.says("Player, HDMI Out gives HDMI; Den, Audio End-Point 1 takes the sound for a room. Use Room Selection on Player."), "{:?}", h.t.names());
    // It stays until something else is done.
    h.t.key(Key::Escape); h.t.h.run_steps(5);
    assert!(!h.says("Not connected."), "{:?}", h.t.names());
    h.pull("Player: HDMI Out", "Receiver", "Receiver: HDMI Out");
    assert!(h.says("Both are outputs. An output goes to an input"), "{:?}", h.t.names());
    h.pull("Keypad: Later", "Receiver", "Receiver: HDMI 2");
    assert!(h.says("A button goes to a light or a scene. Receiver, HDMI 2 is neither"), "{:?}", h.t.names());
    // Only the plug of a cable is moved from one input to another. What a room watches is changed from the room.
    h.pull("Den: Video End-Point", "Rack: Video End-Point", "Rack: Video End-Point");
    assert!(h.says("Both are rooms. A room uses a device"), "{:?}", h.t.names());
    assert!(h.t.calls("plan", "keep").is_empty());
    assert_eq!(h.kept(), plan());
}

// ====================================================================== the list, beside the lines

/// The switch says what the page Connections says for its list and for its map, in the same order.
#[test]
fn the_two_views_are_called_as_on_the_page_connections() {
    let theirs = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui-connections/src/lib.rs")).expect("the page Connections");
    let [(_, list), (_, map), _] = ui_plan::connections::VIEWS;
    let at = (theirs.find(&format!("(View::Devices, \"{list}\"")), theirs.find(&format!("(View::Map, \"{map}\"")));
    assert!(matches!(at, (Some(a), Some(b)) if a < b), "the page Connections calls its list and its map something else than \"{list}\" and \"{map}\" now");
    let h = House::new("words");
    assert!(h.at(list).right() <= h.at(map).left() && h.at(map).right() <= h.at("Everything").left(), "at the left of the bar, the list first");
}

#[test]
fn the_list_shows_the_house_and_every_connection_of_the_one_that_is_chosen() {
    let mut h = House::list("list");
    // The house at the left with its rooms, devices and scenes, and a quiet word where something is still free.
    assert!(h.t.sees("5 connections") && h.t.sees("Input and Output Devices"), "{:?}", h.t.names());
    for n in ["Main", "Den", "Rack", "Player", "Streamer", "Receiver", "TV", "Lamp", "Cans", "Keypad", "Scenes", "Movie"] { assert_eq!(h.in_tree(n).len(), 1, "{n}: {:?}", h.t.names()) }
    // It begins where there is something to see, not on an empty page.
    assert!(h.t.sees("Select a connection above to see what can be connected to it.") && !h.t.sees("Nothing selected"), "{:?}", h.t.names());
    h.choose("Receiver");
    assert_eq!(h.point("HDMI 1").1, "Video, HDMI, Input, Player (Rack), HDMI Out");
    assert_eq!(h.point("HDMI 2").1, "Video, HDMI, Input, Free");
    assert_eq!(h.point("Music In").1, "Audio, Stereo audio, Digital audio, optical, Input, Free");
    assert_eq!(h.point("HDMI Out").1, "Video, HDMI, Output, TV, HDMI 1");
    assert_eq!(h.point("Output").1, "Video, The picture for a room, the sound for a room, Output, Free");
    // The connection that is picked: what fits it stands below, from the whole house. What it is joined with comes first.
    h.pick("HDMI 1");
    assert!(h.t.sees("for Receiver -> HDMI 1"), "{:?}", h.t.names());
    assert_eq!(h.fit("Player", "HDMI Out").1, "HDMI Out, Rack, HDMI, Connected");
    assert_eq!(h.fit("Streamer", "HDMI Out").1, "HDMI Out, Rack, HDMI, Free");
    assert!(h.fit("Player", "HDMI Out").0.y < h.fit("Streamer", "HDMI Out").0.y);
    // Only what fits: no input, no sound, and not the output of the receiver itself.
    assert!(h.rows("TV").iter().all(|r| r.0.top() < h.below()) && h.rows("Receiver").is_empty(), "{:?}", h.t.names());
    assert!(h.keeps() == 0);
}

#[test]
fn what_is_joined_in_the_list_is_a_line_on_the_map() {
    let mut h = House::list("list-join");
    h.choose("Receiver");
    h.pick("HDMI 2");
    let f = h.fit("Streamer", "HDMI Out").0;
    h.double_at(f);
    // The very cable that a line pulled on the map writes.
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Streamer:HDMI Out", "to": "Den/Receiver:HDMI 2", "kind": "HDMI" }));
    assert!(h.lines().contains(&"Rack/Streamer HDMI Out > Den/Receiver HDMI 2".to_string()), "{:?}", h.lines());
    // The list says so at once.
    assert_eq!(h.point("HDMI 2").1, "Video, HDMI, Input, Streamer (Rack), HDMI Out");
    assert_eq!(h.fit("Streamer", "HDMI Out").1, "HDMI Out, Rack, HDMI, Connected");
    assert!(h.t.sees("6 connections"), "{:?}", h.t.names());
    assert_eq!(h.t.world().undo.next_undo(), Some("connect Rack Streamer to Den Receiver"));
    // And on the map the line is there, to be picked like any other.
    h.view("Map");
    assert!(h.t.sees("Streamer: HDMI Out") && h.t.sees("Receiver: HDMI 2"), "{:?}", h.t.names());
    // Its middle may lie under another box, which then takes the click. Somewhere between the two it is free.
    let (a, b) = (h.at("Streamer: HDMI Out"), h.at("Receiver: HDMI 2"));
    let y = b.bottom() + (h.at("Cans").top() - b.bottom()) * 0.5;
    let mut x = b.left() - 60.0;
    while x < a.right() + 60.0 && !h.t.sees("Streamer, HDMI Out goes to Receiver, HDMI 2. Delete disconnects it, Esc lets go.") { h.click_at(egui::pos2(x, y), PointerButton::Primary); x += 6.0 }
    assert!(h.t.sees("Streamer, HDMI Out goes to Receiver, HDMI 2. Delete disconnects it, Esc lets go."), "{:?}", h.t.names());
    // One step back, and it is gone from both.
    h.undo();
    assert_eq!(h.kept()["cables"], plan()["cables"]);
    h.t.key(Key::Escape); h.away();
    assert!(h.t.sees("5 connections. Drag from one dot to another to connect them. Click a connection and press Delete to disconnect it."), "{:?}", h.t.names());
    h.view("Control/AV");
    assert_eq!(h.point("HDMI 2").1, "Video, HDMI, Input, Free");
    assert!(h.t.sees("5 connections"));
    h.redo();
    assert_eq!(h.point("HDMI 2").1, "Video, HDMI, Input, Streamer (Rack), HDMI Out");
    h.look();
}

#[test]
fn a_line_removed_on_the_map_is_free_in_the_list() {
    let mut h = House::new("map-cut");
    let m = h.middle("Player: HDMI Out", "Receiver: HDMI 1");
    h.click_at(m, PointerButton::Primary);
    h.t.key(Key::Delete);
    assert_eq!(h.kept()["cables"], json!([{ "from": "Receiver:HDMI Out", "to": "TV:HDMI 1" }]));
    // The list is where the map was: at the receiver, on the input the line went to.
    h.view("Control/AV");
    assert!(h.t.sees("for Receiver -> HDMI 1") && h.t.sees("4 connections"), "{:?}", h.t.names());
    assert_eq!(h.point("HDMI 1").1, "Video, HDMI, Input, Free");
    assert_eq!(h.fit("Player", "HDMI Out").1, "HDMI Out, Rack, HDMI, Free");
    // A line pulled on the map is in the list.
    h.view("Map");
    h.pull("Streamer: HDMI Out", "Receiver", "Receiver: HDMI 1");
    h.view("Control/AV");
    assert_eq!(h.point("HDMI 1").1, "Video, HDMI, Input, Streamer (Rack), HDMI Out");
    h.look();
}

#[test]
fn what_fits_is_dragged_onto_the_connection_and_the_other_way() {
    let mut h = House::list("list-drag");
    h.choose("TV");
    h.pick("HDMI 2");
    let (a, b) = (h.fit("Streamer", "HDMI Out").0, h.point("HDMI 2").0);
    h.carry(a, b);
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Streamer:HDMI Out", "to": "Den/TV:HDMI 2", "kind": "HDMI" }));
    assert_eq!(h.point("HDMI 2").1, "Video, HDMI, Input, Streamer (Rack), HDMI Out");
    // The other way round, onto an input that is taken: the old one goes, in the same step, and it is said.
    h.pick("HDMI 1");
    let (a, b) = (h.point("HDMI 1").0, h.fit("Player", "HDMI Out").0);
    h.carry(a, b);
    assert_eq!(h.kept()["cables"][1], json!({ "from": "Rack/Player:HDMI Out", "to": "Den/TV:HDMI 1", "kind": "HDMI" }));
    assert!(h.t.sees("This replaced the connection from Receiver to TV"), "{:?}", h.t.names());
    assert_eq!((h.keeps(), h.point("HDMI 1").1), (2, "Video, HDMI, Input, Player (Rack), HDMI Out".to_string()));
    h.look();
    // Onto another row than the one that is picked: that row takes it.
    h.choose("Receiver");
    h.pick("HDMI 1");
    let (a, b) = (h.fit("Streamer", "HDMI Out").0, h.point("HDMI 2").0);
    h.carry(a, b);
    assert_eq!(h.kept()["cables"][3], json!({ "from": "Rack/Streamer:HDMI Out", "to": "Den/Receiver:HDMI 2", "kind": "HDMI" }));
    // What does not fit is not taken: an output on an output, a picture into the sound.
    h.choose("Player");
    let (a, b) = (h.point("HDMI Out").0, h.point("Sound Out").0);
    h.carry(a, b);
    h.choose("Receiver");
    h.pick("Music In");
    assert!(h.rows("Streamer").iter().all(|r| !r.1.starts_with("HDMI Out")), "a picture is not among what fits the sound");
    assert_eq!(h.keeps(), 3);
    h.look();
}

#[test]
fn a_connection_is_taken_away_in_the_list_by_the_menu_and_by_delete() {
    let mut h = House::list("list-cut");
    h.choose("Receiver");
    let p = h.point("HDMI 1").0;
    h.click_at(p, PointerButton::Secondary);
    assert!(h.t.sees("Find a device to connect") && h.t.sees("Go to Player (Rack), HDMI Out") && h.t.sees("Show on the map"), "{:?}", h.t.names());
    h.t.click("Disconnect");
    assert_eq!(h.kept()["cables"], json!([{ "from": "Receiver:HDMI Out", "to": "TV:HDMI 1" }]));
    assert_eq!(h.t.world().undo.next_undo(), Some("disconnect Rack Player from Den Receiver"));
    assert_eq!(h.point("HDMI 1").1, "Video, HDMI, Input, Free");
    // Delete, for the one that is picked.
    h.pick("HDMI Out");
    h.t.key(Key::Delete);
    assert!(h.kept().get("cables").is_none(), "{}", h.kept());
    assert_eq!(h.point("HDMI Out").1, "Video, HDMI, Output, Free");
    // Nothing is on it any more: nothing happens.
    h.t.key(Key::Delete);
    assert_eq!(h.keeps(), 2);
    h.look();
    h.undo(); h.undo();
    assert_eq!(h.kept()["cables"], plan()["cables"]);
    // Below, the one it is joined with can be taken away too, and only that one.
    h.pick("HDMI 1");
    let f = h.fit("Player", "HDMI Out").0;
    h.click_at(f, PointerButton::Secondary);
    h.t.click("Disconnect");
    assert_eq!(h.kept()["cables"], json!([{ "from": "Receiver:HDMI Out", "to": "TV:HDMI 1" }]));
    // The menu of one that fits joins it.
    let f = h.fit("Streamer", "HDMI Out").0;
    h.click_at(f, PointerButton::Secondary);
    h.t.click("Connect");
    assert_eq!(h.kept()["cables"][1], json!({ "from": "Rack/Streamer:HDMI Out", "to": "Den/Receiver:HDMI 1", "kind": "HDMI" }));
    // And so does the button above the list, for the row that is picked there.
    h.pick("HDMI 2");
    let f = h.fit("Player", "HDMI Out").0;
    h.click_at(f, PointerButton::Primary);
    h.t.click("Connect");
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Player:HDMI Out", "to": "Den/Receiver:HDMI 2", "kind": "HDMI" }));
    h.look();
}

#[test]
fn rooms_keypads_and_scenes_are_in_the_list_too() {
    let mut h = House::list("list-room");
    // A room, with what it watches and listens to.
    h.choose("Den");
    assert_eq!(h.point("Video End-Point").1, "Video, The picture for a room, Input, TV, Room Selection");
    assert_eq!(h.point("Video's Audio End-Point 1").1, "Audio, The sound for a room, Input, TV, Room Selection");
    assert_eq!(h.point("Audio End-Point 1").1, "Audio, The sound for a room, Input, Free");
    h.pick("Audio End-Point 1");
    let f = h.fit("Receiver", "Output").0;
    h.double_at(f);
    assert_eq!(h.kept()["rooms"]["Den"], json!({ "watch": "TV", "listen": "Den/Receiver:Output End-Point" }));
    assert_eq!(h.point("Audio End-Point 1").1, "Audio, The sound for a room, Input, Receiver, Output");
    // The sound that comes with the picture is not in the plan by itself: why, and what to do, in the words of the list.
    h.pick("Video's Audio End-Point 1");
    h.t.key(Key::Delete);
    assert!(h.says("Den hears what it watches from TV. Connect a receiver to \"Video's Audio End-Point 1\" to hear it there, or disconnect \"Video End-Point\""), "{:?}", h.t.names());
    assert_eq!(h.keeps(), 1);
    // A keypad, with its buttons.
    h.choose("Keypad");
    assert_eq!(h.point("Cans").1, "Button Links, A keypad button, Button, Cans, Toggle");
    assert_eq!(h.point("Later").1, "Button Links, A keypad button, Button, Free");
    h.pick("Later");
    // What a button mostly does comes before what it seldom does.
    assert!(h.fit("Lamp", "Toggle").0.y < h.fit("Scene Movie", "On").0.y && h.fit("Scene Movie", "On").0.y < h.fit("Lamp", "On").0.y, "{:?}", h.t.names());
    let f = h.fit("Lamp", "Toggle").0;
    h.double_at(f);
    assert_eq!(h.kept()["keypads"]["Den/Keypad"][1], json!({ "name": "Later", "toggle": "Lamp" }));
    // A new button, for a scene.
    h.pick("New button");
    let f = h.fit("Scene Movie", "On").0;
    h.double_at(f);
    assert_eq!(h.kept()["keypads"]["Den/Keypad"][2], json!({ "name": "Movie", "scene": "Movie" }));
    // And from the scene: which buttons start it.
    h.choose("Movie");
    assert_eq!(h.point("On").1, "Button Links, A keypad button, Scene, Keypad (Den), Movie");
    // One button does one thing: joined to another light, it lets go of the first.
    h.choose("Lamp");
    h.pick("Toggle");
    let f = h.fit("Keypad", "Cans").0;
    h.double_at(f);
    assert_eq!(h.kept()["keypads"]["Den/Keypad"][0], json!({ "name": "Cans", "toggle": "Lamp" }));
    assert!(h.t.sees("This replaced the connection from Keypad to Cans"), "{:?}", h.t.names());
    h.look();
}

#[test]
fn a_connection_dropped_on_a_device_takes_its_one_free_place() {
    let mut h = House::list("list-tree");
    h.choose("Player");
    // The receiver has one input for sound, and it is free.
    let (a, b) = (h.point("Sound Out").0, h.in_tree("Receiver")[0].center());
    h.carry(a, b);
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Player:Sound Out", "to": "Den/Receiver:Music In", "kind": "STEREO" }));
    assert_eq!(h.t.world().undo.next_undo(), Some("connect Rack Player to Den Receiver"));
    // A room takes what it can watch: here nothing of a player's picture cable.
    let (a, b) = (h.point("HDMI Out").0, h.in_tree("Den")[0].center());
    h.carry(a, b);
    // And a lamp takes no picture.
    let (a, b) = (h.point("HDMI Out").0, h.in_tree("Lamp")[0].center());
    h.carry(a, b);
    assert_eq!(h.keeps(), 1);
    // Held over a device for a moment, its connections show, with the drag still going: then it goes onto the very one.
    let (a, b) = (h.point("HDMI Out").0, h.in_tree("TV")[0].center());
    h.t.h.hover_at(a); h.t.h.step();
    h.button(a, PointerButton::Primary, true); h.t.h.step();
    for d in 1..6 { h.t.h.hover_at(a + vec2(3.0, 2.0) * d as f32); h.t.h.step() }
    for i in 0..80 { h.t.h.hover_at(b + vec2(0.2 * (i % 2) as f32, 0.0)); h.t.h.step() }
    let to = h.point("HDMI 2").0;
    h.t.h.hover_at(to); h.t.h.step(); h.t.h.hover_at(to + vec2(1.0, 0.0)); h.t.h.step();
    h.button(to, PointerButton::Primary, false); h.t.h.run_steps(12);
    assert_eq!(h.kept()["cables"][3], json!({ "from": "Rack/Player:HDMI Out", "to": "Den/TV:HDMI 2", "kind": "HDMI" }));
    h.look();
}

#[test]
fn the_two_views_follow_each_other() {
    let mut h = House::list("follow");
    // What is chosen in the list is where the map goes.
    h.choose("Streamer");
    h.view("Map");
    h.away();
    assert!(h.t.sees("Rack Streamer: x"), "the map is on the box of the streamer: {:?}", h.t.names());
    // What is picked on the map is what the list shows.
    let p = h.head("TV");
    h.click_at(p, PointerButton::Primary);
    h.view("Control/AV");
    assert_eq!(h.point("HDMI 1").1, "Video, HDMI, Input, Receiver, HDMI Out");
    // A dot: its device, and the connection itself is picked.
    h.view("Map");
    h.t.right_click("Receiver: HDMI 2");
    h.t.click("Show it in the list");
    h.t.h.run_steps(20);
    assert!(h.t.sees("for Receiver -> HDMI 2") && h.point("HDMI 2").1.ends_with("Free"), "{:?}", h.t.names());
    assert_eq!(h.t.world().settings.get("plan.wires.view"), Some(&json!("list")));
    // And back from the tree.
    let p = h.in_tree("Lamp")[0].center();
    h.click_at(p, PointerButton::Secondary);
    h.t.click("Show on the map");
    h.t.h.run_steps(30);
    h.away();
    assert!(h.t.sees("Den Lamp: x") && h.t.sees("Lamp: Toggle"), "{:?}", h.t.names());
}

#[test]
fn the_search_on_top_is_for_both_views() {
    let mut h = House::new("search");
    // On the map Enter goes to the box that has the words.
    h.t.fill("Find a device or room", "stream");
    h.t.h.run_steps(20);
    h.away();
    assert!(h.t.sees("Rack Streamer: x"), "{:?}", h.t.names());
    // The same words in the list: the house shows what has them, and that one was chosen.
    h.view("Control/AV");
    assert!(h.in_tree("Streamer").len() == 1 && h.in_tree("Rack").len() == 1 && h.in_tree("Receiver").is_empty() && h.in_tree("Den").is_empty(), "{:?}", h.t.names());
    assert!(h.point("HDMI Out").1.ends_with("Free"));
    // Enter in the list chooses the first one that has the words.
    h.t.fill("Find a device or room", "lamp");
    h.t.h.run_steps(20);
    assert_eq!(h.point("Toggle").1, "Button Links, A keypad button, Light, Free");
    // Words that nothing has.
    h.t.fill("Find a device or room", "sauna");
    assert!(h.t.sees("Nothing in this plan has these words"), "{:?}", h.t.names());
}

#[test]
fn the_view_that_was_open_last_opens_again() {
    let mut h = House::new("remember");
    assert!(h.t.world().settings.get("plan.wires.view").is_none() && h.t.sees("Everything"), "it begins with the lines");
    h.view("Control/AV");
    assert_eq!(h.t.world().settings.get("plan.wires.view"), Some(&json!("list")));
    h.view("Map");
    assert_eq!(h.t.world().settings.get("plan.wires.view"), Some(&json!("map")));
    // The next time the program runs.
    let h = House::begun("remember-2", plan(), Some("list"));
    assert!(h.t.sees("Input and Output Devices") && !h.t.sees("Everything"), "{:?}", h.t.names());
}

#[test]
fn an_output_with_several_lines_names_each_and_delete_takes_them_all() {
    let mut p = plan();
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Player:HDMI Out", "to": "TV:HDMI 2" }));
    let mut h = House::with("list-many", p);
    h.view("Control/AV");
    h.choose("Player");
    assert_eq!(h.point("HDMI Out").1, "Video, HDMI, Output, Receiver (Den), HDMI 1 and TV (Den), HDMI 2");
    let at = h.point("HDMI Out").0;
    h.click_at(at, PointerButton::Secondary);
    assert!(h.t.sees("Disconnect Receiver (Den), HDMI 1") && h.t.sees("Disconnect all 2") && h.t.sees("Go to TV (Den), HDMI 2"), "{:?}", h.t.names());
    h.t.click("Disconnect TV (Den), HDMI 2");
    assert_eq!(h.kept()["cables"], plan()["cables"]);
    h.undo();
    // Delete takes away everything the picked connection is joined with, as one step.
    h.pick("HDMI Out");
    h.t.key(Key::Delete);
    assert_eq!(h.kept()["cables"], json!([{ "from": "Receiver:HDMI Out", "to": "TV:HDMI 1" }]));
    assert_eq!(h.t.world().undo.next_undo(), Some("disconnect all 2 of Player, HDMI Out"));
    assert_eq!(h.point("HDMI Out").1, "Video, HDMI, Output, Free");
    h.look();
    h.undo();
    assert_eq!(h.kept()["cables"].as_array().unwrap().len(), 3);
    // "Go to" is the other end of it, in the list.
    let at = h.point("HDMI Out").0;
    h.click_at(at, PointerButton::Secondary);
    h.t.click("Go to TV (Den), HDMI 2");
    assert!(h.t.sees("for TV -> HDMI 2"), "{:?}", h.t.names());
    assert_eq!(h.point("HDMI 2").1, "Video, HDMI, Input, Player (Rack), HDMI Out");
}

/// Two plugs that take more than one kind of cable: the list says which one is pulled there, as the map does.
#[test]
fn the_kind_of_a_cable_is_chosen_in_the_list_too() {
    let mut h = House::list("list-kind");
    h.choose("Receiver");
    h.pick("Music In");
    let f = h.fit("Player", "Sound Out");
    assert_eq!(f.1, "Sound Out, Rack, Stereo audio, Free");
    h.double_at(f.0);
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Player:Sound Out", "to": "Den/Receiver:Music In", "kind": "STEREO" }));
    let at = h.point("Music In").0;
    h.click_at(at, PointerButton::Secondary);
    h.t.click("Which cable");
    h.t.click("Digital audio, optical");
    assert_eq!(h.kept()["cables"][2]["kind"], "DIGITAL_OPTICAL");
    assert_eq!(h.t.world().undo.next_undo(), Some("kind of the connection from Rack Player to Den Receiver"));
    // HDMI is HDMI: nothing to choose.
    let at = h.point("HDMI 1").0;
    h.click_at(at, PointerButton::Secondary);
    assert!(h.t.sees("Disconnect") && !h.t.sees("Which cable"), "{:?}", h.t.names());
}

/// The third way, without the mouse: Enter on a connection, a few letters, Enter.
#[test]
fn typing_and_enter_connects() {
    let mut h = House::list("list-type");
    h.choose("Receiver");
    h.pick("HDMI 2");
    h.t.key(Key::Enter);
    h.t.h.event(Event::Text("out".into())); h.t.settle();
    // Several are left: the first that is free, and it says so.
    assert!(h.t.sees(&kit::keys::named("Enter connects Streamer, HDMI Out")), "{:?}", h.t.names());
    h.t.key(Key::Enter);
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Streamer:HDMI Out", "to": "Den/Receiver:HDMI 2", "kind": "HDMI" }));
    // Only a taken one has the words: a line says so, and Enter does nothing.
    h.choose("Player"); h.pick("HDMI Out");
    h.t.key(Key::Enter);
    h.t.h.event(Event::Text("receiver hdmi 2".into())); h.t.settle();
    let n = h.keeps();
    assert!(h.t.sees("Receiver, HDMI 2 is in use by Streamer (Rack), HDMI Out. Pick the row to replace that connection."), "{:?}", h.t.names());
    h.t.key(Key::Enter);
    assert_eq!(h.keeps(), n);
    h.choose("Receiver");
    // One is left: Enter takes it at once.
    h.pick("Music In");
    h.t.key(Key::Enter);
    h.t.h.event(Event::Text("stream".into())); h.t.settle();
    assert!(h.t.sees(&kit::keys::named("Enter connects Streamer, Sound Out")), "{:?}", h.t.names());
    h.t.key(Key::Enter);
    assert_eq!(h.kept()["cables"][3], json!({ "from": "Rack/Streamer:Sound Out", "to": "Den/Receiver:Music In", "kind": "STEREO" }));
    h.look();
}

/// Ctrl+F on this tab is the search of this tab, not the one of the tab House.
#[test]
fn find_goes_to_the_search_of_the_connections() {
    let mut h = House::list("list-find");
    {
        let ctx = h.t.h.ctx.clone();
        let area::testing::World { areas, show, ops, shared, settings, undo, outbox, .. } = h.t.world();
        let mut cx = area::Cx { ctx: &ctx, ops, shared, settings, undo, outbox };
        areas[*show].run("plan.find", &mut cx);
    }
    h.t.settle();
    h.t.h.event(Event::Text("keypad".into())); h.t.settle();
    assert!(h.t.sees("Input and Output Devices") && h.in_tree("Keypad").len() == 1 && h.in_tree("Receiver").is_empty(), "{:?}", h.t.names());
}

// ====================================================================== what a plan may have in it

/// The driver files of two devices are not on this computer: nothing of what the plan says goes away without a word.
#[test]
fn a_missing_driver_is_said_and_its_connections_stay() {
    let mut p = plan();
    for d in p["devices"].as_array_mut().unwrap() { if d["name"] == "TV" || d["name"] == "Receiver" { d["driver"] = json!("gone_pretend.c4z") } }
    let mut h = House::begun("missing", p, None);
    let words = "The drivers of 2 devices are missing. Their connections stay, and more fits once the drivers are here.";
    h.away();
    assert!(h.t.sees(words) && h.t.sees("Receiver: HDMI 1") && h.t.sees("TV: HDMI 1") && h.t.sees("4 connections. Drag from one dot to another to connect them. Click a connection and press Delete to disconnect it."), "{:?}", h.t.names());
    h.view("Control/AV");
    h.choose("Receiver");
    assert!(h.t.sees(words) && h.t.names().iter().any(|n| n.starts_with("The driver of Receiver is missing on this computer.")), "{:?}", h.t.names());
    assert_eq!(h.point("HDMI 1").1, "Video, HDMI, Input, Player (Rack), HDMI Out");
    h.choose("Player");
    assert_eq!(h.point("HDMI Out").1, "Video, HDMI, Output, Receiver (Den), HDMI 1");
    // It can still be taken out, and the way to the missing drivers is one click.
    h.pick("HDMI Out");
    h.t.key(Key::Delete);
    assert_eq!(h.kept()["cables"], json!([{ "from": "Receiver:HDMI Out", "to": "TV:HDMI 1" }]));
    h.t.click("To do");
    assert!(!h.t.sees("Input and Output Devices"), "{:?}", h.t.names());
}

/// Back from the map the list shows what was just done there. Back from the list the map stays as it was left.
#[test]
fn the_list_opens_on_what_was_done_on_the_map_and_the_map_stays() {
    let mut h = House::new("last");
    h.pull("Streamer: HDMI Out", "Receiver", "Receiver: HDMI 2");
    let before = h.at("Receiver");
    h.view("Control/AV");
    assert!(h.t.sees("for Receiver -> HDMI 2"), "{:?}", h.t.names());
    h.view("Map");
    assert_eq!(h.at("Receiver"), before);
    let m = h.middle("Player: HDMI Out", "Receiver: HDMI 1");
    h.click_at(m, PointerButton::Primary);
    h.t.key(Key::Delete);
    h.t.h.run_steps(20);
    h.view("Control/AV");
    assert!(h.t.names().iter().any(|n| n == "for Receiver -> HDMI 1" || n == "for Player -> HDMI Out"), "{:?}", h.t.names());
}

/// A button with steps of its own is there in both views, takes no line, and says where it is changed.
#[test]
fn a_button_with_its_own_steps_is_shown() {
    let mut p = plan();
    p["keypads"]["Den/Keypad"].as_array_mut().unwrap().push(json!({ "name": "TV Off", "do": ["turn off Den"] }));
    let mut h = House::with("steps", p.clone());
    assert!(h.t.sees("Keypad: TV Off (own steps)"), "{:?}", h.t.names());
    h.pull("Keypad: TV Off (own steps)", "Lamp", "Lamp: Toggle");
    assert!(h.says("Keypad, TV Off runs its own steps. Change it on the tab Keypads"), "{:?}", h.t.names());
    h.view("Control/AV");
    h.choose("Keypad");
    assert!(h.point("TV Off").1.ends_with("Runs its own steps, see Keypads"), "{}", h.point("TV Off").1);
    let at = h.point("TV Off").0;
    h.click_at(at, PointerButton::Secondary);
    assert!(h.t.sees("Change it under Keypads") && !h.t.sees("Disconnect"), "{:?}", h.t.names());
    assert_eq!((h.keeps(), h.kept()), (0, p));
}

/// A full keypad has a place for one more only because a tall button gives one away, and that is said, in both views.
#[test]
fn a_new_button_that_shrinks_another_says_so() {
    let mut p = plan();
    p["keypads"]["Den/Keypad"] = json!([{ "name": "A" }, { "name": "B" }, { "name": "C" }, { "name": "D" }, { "name": "Tall", "size": 2 }]);
    let words = "Tall is now one place high, to make room";
    let mut h = House::with("shrink", p.clone());
    h.pull_onto("Keypad: New button", "Lamp");
    assert!(h.t.sees(words), "{:?}", h.t.names());
    let mut l = House::with("shrink-list", p);
    l.view("Control/AV");
    l.choose("Keypad");
    l.pick("New button");
    let f = l.fit("Lamp", "Toggle").0;
    l.double_at(f);
    assert!(l.t.sees(words), "{:?}", l.t.names());
    assert_eq!(h.kept(), l.kept());
}

/// Cables that do not say which input they take: only the one somebody touched changes.
#[test]
fn taking_one_line_out_leaves_the_others_where_they_are() {
    let mut p = plan();
    p["cables"] = json!([{ "from": "Player:HDMI Out", "to": "Receiver", "key": "W-1" }, { "from": "Streamer", "to": "Receiver", "key": "W-2" }, { "from": "Receiver:HDMI Out", "to": "TV" }]);
    let mut h = House::with("steady", p.clone());
    let before = h.lines();
    assert!(before.contains(&"Rack/Streamer HDMI Out > Den/Receiver HDMI 2".to_string()), "{before:?}");
    let m = h.middle("Player: HDMI Out", "Receiver: HDMI 1");
    h.click_at(m, PointerButton::Primary);
    h.t.key(Key::Delete); h.t.h.run_steps(12);
    let left: Vec<String> = before.iter().filter(|l| *l != "Rack/Player HDMI Out > Den/Receiver HDMI 1").cloned().collect();
    assert_eq!(h.lines(), left);
    assert_eq!((h.kept()["cables"].as_array().unwrap().len(), &h.kept()["cables"][0]["key"]), (2, &json!("W-2")));
    // One step back, and the plan says again what it said.
    h.undo();
    assert_eq!(h.kept(), p);
    // The same in the list.
    let mut l = House::with("steady-list", p);
    l.view("Control/AV");
    l.choose("Receiver");
    l.pick("HDMI 1");
    l.t.key(Key::Delete); l.t.h.run_steps(12);
    assert_eq!(l.lines(), left);
}

/// The same while the driver of the players is missing. And Delete works at once on what was picked on the map.
#[test]
fn delete_right_after_the_map_and_with_a_missing_driver() {
    let mut p = plan();
    for d in p["devices"].as_array_mut().unwrap() { if d["driver"] == "player.c4i" { d["driver"] = json!("gone_pretend.c4z") } }
    p["cables"] = json!([{ "from": "Player", "to": "Receiver", "kind": "HDMI" }, { "from": "Streamer", "to": "Receiver", "kind": "HDMI" }, { "from": "Receiver:HDMI Out", "to": "TV" }]);
    let mut h = House::with("missing-steady", p.clone());
    let before = h.lines_so_far();
    assert_eq!(before[2..5], ["Rack/Player  > Den/Receiver HDMI 1", "Rack/Streamer  > Den/Receiver HDMI 2", "Den/Receiver HDMI Out > Den/TV HDMI 1"].map(String::from), "{before:?}");
    let m = h.middle("Player: HDMI", "Receiver: HDMI 1");
    h.click_at(m, PointerButton::Primary);
    h.view("Control/AV");
    assert!(h.t.sees("for Receiver -> HDMI 1"), "{:?}", h.t.names());
    h.t.key(Key::Delete); h.t.h.run_steps(12);
    let left: Vec<String> = before.iter().filter(|l| !l.contains("Rack/Player")).cloned().collect();
    assert_eq!(h.lines_so_far(), left);
    h.undo();
    assert_eq!(h.kept(), p);
}

/// Refused, and the one place on that box where it fits is one click away. In the list a drop says why as well.
#[test]
fn the_way_out_of_a_refusal() {
    let mut h = House::new("way-out");
    h.pull("Player: HDMI Out", "TV", "TV: Room Selection");
    assert!(h.says("Not connected. Both are outputs. An output goes to an input.") && h.says("It fits: ") && h.t.sees("Use HDMI 2 instead"), "{:?}", h.t.names());
    h.t.click("Use HDMI 2 instead"); h.t.h.run_steps(12);
    assert_eq!(h.kept()["cables"][2], json!({ "from": "Rack/Player:HDMI Out", "to": "Den/TV:HDMI 2", "kind": "HDMI" }));
    assert!(!h.says("Not connected."), "{:?}", h.t.names());
    h.look();
}

/// The plug of a cable goes into another input: it is still the same cable, with its number.
#[test]
fn a_moved_plug_keeps_the_number_of_its_cable() {
    let mut p = plan();
    p["cables"][0]["key"] = json!("W-1");
    let mut h = House::with("number", p);
    h.pull("Receiver: HDMI 1", "TV", "TV: HDMI 2");
    let c = h.kept()["cables"][0].clone();
    assert_eq!((&c["key"], &c["from"], &c["to"]), (&json!("W-1"), &json!("Rack/Player:HDMI Out"), &json!("Den/TV:HDMI 2")), "{c}");
    h.look();
}

/// A colon in the name of a device, and a slash in the name of a room, a device or a scene.
#[test]
fn names_with_a_colon_or_a_slash() {
    let mut p = plan();
    p["floors"][0]["rooms"].as_array_mut().unwrap().push(json!("Laundry/Mud Room"));
    let d = |room: &str, name: &str, driver: &str| json!({ "name": name, "room": room, "driver": driver });
    p["devices"].as_array_mut().unwrap().extend([d("Den", "TV: Big", "screen.c4i"), d("Laundry/Mud Room", "Sink", "lamp.c4i"), d("Laundry/Mud Room", "Pad", "control4_pad.c4i")]);
    p["scenes"][0]["name"] = json!("Day/Night");
    p["keypads"]["Laundry/Mud Room/Pad"] = json!([{ "name": "One", "scene": "Day/Night" }, { "name": "Two" }]);
    let mut h = House::with("names", p);
    h.view("Control/AV");
    for n in ["TV: Big", "Laundry/Mud Room", "Sink", "Day/Night"] { assert_eq!(h.in_tree(n).len(), 1, "{n}: {:?}", h.t.names()) }
    h.choose("TV: Big");
    h.pick("HDMI 1");
    let f = h.fit("Streamer", "HDMI Out").0;
    h.double_at(f);
    assert_eq!(h.kept()["cables"][2]["to"], "Den/TV: Big:HDMI 1");
    assert!(h.lines().contains(&"Rack/Streamer HDMI Out > Den/TV: Big HDMI 1".to_string()), "{:?}", h.lines());
    h.choose("Pad");
    assert!(h.point("One").1.ends_with("Scene Day/Night, On"), "{}", h.point("One").1);
    h.pick("Two");
    let f = h.fit("Sink", "Toggle").0;
    h.double_at(f);
    assert_eq!(h.kept()["keypads"]["Laundry/Mud Room/Pad"][1], json!({ "name": "Two", "toggle": "Sink" }));
    assert!(h.lines().contains(&"Laundry/Mud Room/Pad Two > Laundry/Mud Room/Sink Toggle".to_string()), "{:?}", h.lines());
}

/// Only what somebody would join is "Free", so many are counted beside its device. The others say why they are not.
#[test]
fn a_connection_that_is_not_free_says_why() {
    // A house with one player, and nothing that it goes to but a receiver that is itself the only one with outputs for a TV.
    let mut p = plan();
    p["devices"] = json!([p["devices"][2], p["devices"][4], p["devices"][6]]);
    (p["cables"], p["rooms"], p["scenes"], p["keypads"]["Den/Keypad"]) = (json!([]), json!({}), json!([]), json!([{ "name": "Later" }]));
    let mut h = House::with("why", p);
    h.view("Control/AV");
    h.choose("Receiver");
    // Its own output is no partner for its own input.
    for n in ["HDMI 1", "HDMI 2", "Music In", "HDMI Out"] { assert!(h.point(n).1.ends_with("Nothing fits yet"), "{n}: {}", h.point(n).1) }
    h.choose("Lamp");
    assert!(h.point("Toggle").1.ends_with("Free") && h.point("On").1.ends_with("Not used"), "{} / {}", h.point("Toggle").1, h.point("On").1);
}

/// However big the house is, the map begins with all of it.
#[test]
fn a_big_house_is_all_in_view_at_first() {
    let mut p = plan();
    for i in 0..40 { p["devices"].as_array_mut().unwrap().push(json!({ "name": format!("Box {i}"), "room": if i % 2 == 0 { "Den" } else { "Rack" }, "driver": "receiver.c4i" })) }
    let h = House::with("big", p);
    use egui_kittest::kittest::Queryable;
    let all: Vec<egui::Rect> = (0..40).filter_map(|i| h.t.h.query_all_by_label(&format!("Box {i}")).next().map(|n| n.rect())).collect();
    assert_eq!(all.len(), 40);
    assert!(all.iter().all(|r| r.left() >= 0.0 && r.right() <= 1500.0 && r.top() >= 0.0 && r.bottom() <= 1000.0), "{all:?}");
}

/// Letting go on a room at the left where it does not fit: it says why, like the map does.
#[test]
fn a_drop_on_a_row_of_the_list_that_does_not_fit_says_why() {
    let mut h = House::list("row-refuse");
    h.t.click("Player"); h.t.h.run_steps(8);
    let before = h.kept();
    h.t.drag("HDMI Out", "Den", 0.5); h.t.h.run_steps(12);
    assert!(h.says("Not connected. Nothing on Den takes HDMI Out. It fits: Receiver (Den), HDMI 2"), "{:?}", h.t.names());
    assert_eq!(h.kept(), before);
    // Dropped where it fits, nobody says anything.
    h.t.drag("Sound Out", "Receiver", 0.5); h.t.h.run_steps(12);
    assert!(!h.says("Not connected. ") && h.kept() != before, "{:?}", h.t.names());
}

/// The same in the table on top: letting go on a connection of the chosen device that does not fit says why.
#[test]
fn a_drop_on_a_connection_on_top_that_does_not_fit_says_why() {
    let mut h = House::list("top-refuse");
    let before = h.kept();
    h.choose("Player");
    let from = h.point("HDMI Out").0;
    // Over the receiver in the tree, until its connections show, and down on the one for music.
    let over = h.in_tree("Receiver")[0].center();
    h.t.h.hover_at(from); h.t.h.step();
    h.button(from, PointerButton::Primary, true); h.t.h.step();
    for d in 1..6 { h.t.h.hover_at(from + vec2(3.0, 2.0) * d as f32); h.t.h.step() }
    for i in 0..80 { h.t.h.hover_at(over + vec2(0.2 * (i % 2) as f32, 0.0)); h.t.h.step() }
    let to = h.point("Music In").0;
    h.t.h.hover_at(to); h.t.h.step(); h.t.h.hover_at(to + vec2(1.0, 0.0)); h.t.h.step();
    h.button(to, PointerButton::Primary, false); h.t.h.run_steps(12);
    assert!(h.says("Not connected. ") && h.says("It fits: ") || h.says("Use HDMI 2 instead"), "{:?}", h.t.names());
    assert_eq!(h.kept(), before);
    // Among the connections of one device too, and put back on itself nobody says anything.
    h.t.key(Key::Escape); h.t.h.run_steps(5);
    h.choose("Player");
    let (a, b) = (h.point("HDMI Out").0, h.point("Sound Out").0);
    h.carry(a, b);
    assert!(h.says("Not connected. "), "{:?}", h.t.names());
    h.t.key(Key::Escape); h.t.h.run_steps(5);
    h.carry(a, a + vec2(4.0, 2.0));
    assert!(!h.says("Not connected. "), "{:?}", h.t.names());
}

/// Searching a room shows what is in it.
#[test]
fn a_room_that_is_searched_keeps_its_devices() {
    let mut h = House::list("room-search");
    h.t.click("Find a device or room"); h.t.h.event(Event::Text("rack".into())); h.t.h.run_steps(8);
    assert!(["Rack", "Player", "Streamer"].iter().all(|n| h.in_tree(n).len() == 1) && h.in_tree("TV").is_empty(), "{:?}", h.t.names());
    h.t.key(Key::Enter); h.t.h.run_steps(8);
    assert!(h.says("Video End-Point"), "Enter goes to the room itself: {:?}", h.t.names());
}

/// The house of this plan is connected: a line that is drawn can be made there too, after a question.
#[test]
fn a_line_on_the_map_becomes_a_real_connection_when_somebody_says_yes() {
    let at = |n: usize| json!({ "ok": true, "house": { "name": "Lake House" }, "rows": if n > 2 { json!([{ "id": "connection:Den/Receiver HDMI 2", "kind": "connection", "name": "Receiver, HDMI 2", "plan": "Streamer, HDMI Out", "house": "Nothing", "takes": true, "send": [{ "area": "connections", "op": "connect", "args": { "from": 7, "to": 12 } }] }]) } else { json!([]) } });
    let begin = |test: &str| House::joined(test, plan(), None, move |r, kept| {
        let own = kept.clone();
        // It was loaded on this very controller.
        let r = r.on("plan", "open", move |v| Ok(json!({ "name": v["name"], "plan": *own.lock().unwrap(), "text": "{}", "loaded": { "when": "Dec 23, 16:10", "project": "Lake House", "controller": "000FFF11", "same": false } })));
        let mut r = r.on("plan", "differences", move |_| Ok(at(kept.lock().unwrap()["cables"].as_array().map_or(0, Vec::len)))).on("connections", "connect", |_| Ok(json!({ "undo": { "area": "connections", "op": "disconnect", "args": { "from": 7, "to": 12 } } })));
        r.status["director"] = json!({ "name": "Lake House", "uuid": "000FFF11" });
        r
    });
    let mut h = begin("real");
    assert!(!h.says("not the same in the house"));
    h.pull("Streamer: HDMI Out", "Receiver", "Receiver: HDMI 2");
    h.t.wait_for("Do the same in the house?");
    assert!(!h.t.asked("connections", "connect"), "only a yes changes the house");
    h.t.click("Only in the plan");
    assert!(h.says("1 connection is not the same in the house.") && !h.t.asked("connections", "connect"), "{:?}", h.t.names());
    // Later is as good as now.
    h.t.click("Make them in the house...");
    h.t.click("Send to the house");
    h.t.h.run_steps(20);
    assert_eq!(h.t.calls("connections", "connect")[0], json!({ "from": 7, "to": 12 }));
    // Whoever does not want to be asked is not asked again.
    let mut h = begin("silent");
    h.t.world().settings.set("plan.wires.house", false);
    h.pull("Streamer: HDMI Out", "Receiver", "Receiver: HDMI 2");
    h.t.h.run_steps(30);
    assert!(!h.t.sees("Do the same in the house?") && h.says("1 connection is not the same in the house."));
}
