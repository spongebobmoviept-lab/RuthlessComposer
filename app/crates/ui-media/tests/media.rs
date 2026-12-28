//! The Media page, used the way a person does, on an invented house (`session.json`).
use area::record::Recording;
use area::testing::Bench;
use area::{Msg, Value, json};
use egui_kittest::kittest::{NodeT, Queryable};
use std::sync::{Arc, Mutex};

fn tape() -> Recording {
    let mut r = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap();
    for op in ["room_volumes", "sessions_threshold", "recent_setting", "recent_clear"] { r = r.on("media", op, |a| Ok(a.clone())) }
    r
}
fn open() -> Bench { let mut t = Bench::sized(ui_media::module(), tape(), 1440.0, 1000.0); t.settle(); t }

#[test]
fn the_grid_says_who_can_play_what_and_opens_it() {
    let mut t = open();
    assert!(t.sees("Theater can watch and listen to Disc Player") && t.sees("Kitchen can listen to FM Tuner") && !t.sees("Kitchen can watch Disc Player"));
    t.click("Watch");
    assert!(!t.sees("Kitchen can listen to FM Tuner"), "the tuner has no picture");
    t.click("All");
    t.click("Theater can watch and listen to Disc Player");
    assert_eq!(t.world().shared.items, [22]);
    assert!(t.sees("Available Video Sources (4)") && t.sees("Theater Receiver->Volume"), "{:?}", t.names());
}
#[test]
fn a_start_volume_is_saved_once_and_can_be_undone() {
    let mut t = open();
    // The rooms are one click further down the tree now; another page's "Show in Media" opens one just the same.
    t.world().outbox.push(Msg::OpenItem { area: "media", id: 22 });
    t.settle();
    t.settle();
    t.click("Volume Control");
    t.fill("Audio Volume", "25");
    assert_eq!(t.calls("media", "room_volumes"), [json!({ "room": 22, "audio": 25 })]);
    assert!(t.sees("Audio Volume saved"));
    let ops = t.world().ops.clone();
    t.world().undo.undo(&ops);
    t.settle();
    assert_eq!(t.calls("media", "room_volumes").last().unwrap(), &json!({ "room": 22, "audio": 20 }));
    t.click("Mute When Paused");
    assert_eq!(t.calls("media", "room_volumes").last().unwrap(), &json!({ "room": 22, "mute_when_paused": true }));
}
#[test]
fn emptying_the_history_says_what_is_lost_first() {
    let mut t = open();
    t.click("Recently Played Manager");
    assert!(t.sees("Evening Jazz") && t.sees("Morning News"));
    t.click("Empty the history...");
    assert!(!t.asked("media", "recent_clear") && t.sees("Remove all 2 entries of Recently Played, in every room? The homeowner loses these shortcuts. This cannot be undone."));
    t.click("Cancel");
    assert!(!t.asked("media", "recent_clear"));
    t.click("Empty the history...");
    t.click("Empty");
    assert_eq!(t.calls("media", "recent_clear").len(), 1);
    t.click("Keep a history");
    assert_eq!(t.calls("media", "recent_setting"), [json!({ "name": "Agent Enabled", "value": "Off" })]);
}
#[test]
fn the_limit_of_the_session_slider() {
    let mut t = open();
    t.click("Media Sessions");
    t.fill("Session Master Volume Slider: upper threshold", "60");
    assert_eq!(t.calls("media", "sessions_threshold"), [json!({ "value": 60 })]);
}
/// A box or a tuner that keeps what is added to it and says how it is taken back, the way the controller and the op do.
fn keeping(r: Recording, kept: Arc<Mutex<Vec<Value>>>) -> Recording {
    let (a, b, c, d, e) = (kept.clone(), kept.clone(), kept.clone(), kept.clone(), kept);
    let name = |e: &Value| json!({ "kind": e["kind"], "name": e["name"], "location": e["location"] });
    r.on("media", "media_list", move |x| Ok(json!({ "name": if x["device"] == 106 { "FM Tuner" } else { "Cable Box" }, "kinds": [{ "key": "channel", "label": "Channel" }, { "key": "station", "label": "Station" }], "entries": *a.lock().unwrap() })))
        .on("media", "media_add", move |x| { let mut e = x.clone(); let mut all = b.lock().unwrap(); e["id"] = json!(all.len() + 10); all.push(e.clone()); Ok(json!({ "confirmed": true, "entry": e, "undo": [{ "op": "media_remove", "args": { "device": x["device"], "entries": [name(x)] } }] })) })
        .on("media", "media_remove", move |x| {
            let mut all = c.lock().unwrap();
            let (gone, left): (Vec<Value>, Vec<Value>) = all.drain(..).partition(|e| x["entries"].as_array().unwrap().iter().any(|w| w["name"] == e["name"]));
            *all = left;
            Ok(json!({ "confirmed": true, "undo": [{ "op": "media_import", "args": { "device": x["device"], "entries": gone, "playlists": [] } }] }))
        })
        .on("media", "media_import", move |x| {
            let new = x["entries"].as_array().unwrap().clone();
            let mut all = d.lock().unwrap();
            for e in &new { let mut e = e.clone(); e["id"] = json!(all.len() + 30); all.push(e) }
            Ok(json!({ "added": new.len(), "already_there": 0, "failed": [], "undo": [{ "op": "media_remove", "args": { "device": x["device"], "entries": new.iter().map(name).collect::<Vec<_>>() } }] }))
        })
        .on("media", "media_edit", |x| Ok(json!({ "undo": [{ "op": "media_edit", "args": { "device": x["device"], "kind": x["kind"], "was": x["was"], "genre": "News" } }] })))
        .on("media", "media_clear", move |x| { let gone = std::mem::take(&mut *e.lock().unwrap()); Ok(json!({ "undo": [{ "op": "media_import", "args": { "device": x["device"], "entries": gone } }] })) })
}
/// Fill a field of the form that is open. A column of the list behind it can have the same name (Name, Genre), and
/// a click there would be a click beside the form: the field of the form is the last one of that name.
fn fill_in(t: &mut Bench, name: &str, text: &str) {
    let at = t.h.get_all_by_label(name).last().unwrap_or_else(|| panic!("no field \"{name}\"")).rect().center();
    for pressed in [true, false] { t.h.hover_at(at); t.h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }); t.h.step() }
    t.settle();
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A); t.h.step();
    t.h.event(egui::Event::Text(text.into())); t.h.step();
    t.key(egui::Key::Enter);
}
/// Type into the question that just opened (its field has the focus) and say yes.
fn typed(t: &mut Bench, text: &str) { t.h.event(egui::Event::Text(text.into())); t.h.step(); t.key(egui::Key::Enter) }
fn undo(t: &mut Bench) { let ops = t.world().ops.clone(); t.world().undo.undo(&ops); t.settle() }
fn last(t: &Bench, name: &str) -> usize { t.h.get_all_by_label(name).count() - 1 }

#[test]
fn a_channel_is_added_checked_deleted_and_undo_brings_it_back() {
    let kept = Arc::new(Mutex::new(vec![json!({ "id": 1, "kind": "channel", "location": "5", "name": "News Five", "genre": "News", "description": "" })]));
    let mut t = Bench::sized(ui_media::module(), keeping(tape(), kept), 1440.0, 1000.0);
    t.settle();
    t.click("Cable Box");
    assert!(t.sees("News Five") && t.sees("New...") && t.sees("Channel #"), "{:?}", t.names());
    t.click("New...");
    assert!(t.sees("New Broadcast") && t.sees("On: a station, under Listen. Off: a channel, under Watch."));
    fill_in(&mut t, "Channel", "5");
    assert!(t.sees("Type a name.") && !t.asked("media", "media_add"));
    fill_in(&mut t, "Name", "news five");
    assert!(t.sees("Cable Box already has \"news five\" at channel 5. Change the name or the channel.") && !t.asked("media", "media_add"));
    fill_in(&mut t, "Name", "Seven");
    assert_eq!(t.calls("media", "media_add"), [json!({ "device": 102, "kind": "channel", "location": "5", "name": "Seven" })]);
    assert!(t.sees("\"Seven\" added") && !t.sees("New Broadcast"), "the form is closed");
    // The new row is there, because the list was read again. Deleting asks first and names it.
    t.click("Seven");
    t.click("Delete...");
    assert!(t.sees("Delete the channel \"Seven\" from Cable Box? The homeowner no longer finds it there. Undo brings it back.") && !t.asked("media", "media_remove"));
    t.click("Delete");
    assert_eq!(t.calls("media", "media_remove"), [json!({ "device": 102, "entries": [{ "kind": "channel", "name": "Seven", "location": "5" }] })]);
    assert!(!t.sees("Seven"));
    undo(&mut t);
    assert_eq!(t.calls("media", "media_import").len(), 1, "undo sends what the answer said: the whole entry, and its playlists");
    assert!(t.sees("Seven"));
}
#[test]
fn a_change_sends_what_changed_and_clear_asks_first() {
    let kept = Arc::new(Mutex::new(vec![json!({ "id": 1, "kind": "channel", "location": "5", "name": "News Five", "genre": "News", "description": "" })]));
    let mut t = Bench::sized(ui_media::module(), keeping(tape(), kept), 1440.0, 1000.0);
    t.settle();
    t.click("Cable Box");
    assert!(t.h.get_by_label("Edit...").accesskit_node().is_disabled(), "nothing is selected yet");
    t.click("News Five");
    t.click("Edit...");
    fill_in(&mut t, "Genre", "Local");
    assert_eq!(t.calls("media", "media_edit"), [json!({ "device": 102, "kind": "channel", "was": { "name": "News Five", "location": "5" }, "genre": "Local" })]);
    undo(&mut t);
    assert_eq!(t.calls("media", "media_edit").last().unwrap(), &json!({ "device": 102, "kind": "channel", "was": { "name": "News Five", "location": "5" }, "genre": "News" }));
    // Composer's Clear Media List, here from the list's own menu (it is in the Media menu and on the device's right-click too).
    t.click("Media list");
    t.click("Clear Media List...");
    assert!(t.sees("Remove the one entry that Cable Box keeps? Undo brings everything back.") && !t.asked("media", "media_clear"), "{:?}", t.names());
    t.click("Clear");
    assert_eq!(t.calls("media", "media_clear"), [json!({ "device": 102 })]);
}
#[test]
fn enter_opens_the_entry_and_the_next_one_saves_it() {
    let kept = Arc::new(Mutex::new(vec![json!({ "id": 1, "kind": "channel", "location": "5", "name": "News Five", "genre": "News", "description": "" })]));
    let mut t = Bench::sized(ui_media::module(), keeping(tape(), kept), 1440.0, 1000.0);
    t.settle();
    t.click("Cable Box");
    t.click("News Five");
    t.key(egui::Key::Enter);
    assert!(t.sees("Edit \"News Five\""), "it stays open: {:?}", t.names());
    assert!(!t.asked("media", "media_edit"));
    fill_in(&mut t, "Genre", "Local");
    assert_eq!(t.calls("media", "media_edit").len(), 1, "Enter in the form saves");
    assert!(!t.sees("Edit \"News Five\""));
}
#[test]
fn a_channel_gets_a_logo_and_loses_it() {
    let kept = Arc::new(Mutex::new(vec![json!({ "id": 1, "kind": "channel", "location": "5", "name": "News Five", "genre": "News", "description": "", "art": "d8/d826" })]));
    let mut t = Bench::sized(ui_media::module(), keeping(tape(), kept), 1440.0, 1000.0);
    t.settle();
    t.click("Cable Box");
    assert!(t.sees("Art"));
    t.click("News Five");
    t.click("Edit...");
    assert!(t.sees("Find Art File...") && t.sees("Paste From Clipboard") && t.sees("Remove Art"), "{:?}", t.names());
    t.click("Remove Art");
    t.click("Save");
    assert_eq!(t.calls("media", "media_edit")[0]["art"], "");
}
#[test]
fn stations_are_typed_in_a_row_or_pasted_all_at_once() {
    let line = kit::keys::named("Type 101.1 Jazz FM and press Enter");
    let kept = Arc::new(Mutex::new(vec![]));
    let mut t = Bench::sized(ui_media::module(), keeping(tape(), kept), 1440.0, 1000.0);
    t.settle();
    t.click("FM Tuner");
    assert!(t.sees("New Broadcast...") && t.sees("Import Media List..."), "an empty page has its buttons: {:?}", t.names());
    t.click(&line);
    typed(&mut t, "Jazz FM");
    assert!(t.sees("Start with the frequency, then the name.") && !t.asked("media", "media_add"));
    t.fill(&line, "101.1 Jazz FM");
    assert_eq!(t.calls("media", "media_add"), [json!({ "device": 106, "kind": "station", "name": "Jazz FM", "location": "101.1" })]);
    assert!(t.names().iter().any(|n| n.starts_with("Rooms that can listen to FM Tuner:")), "{:?}", t.names());
    // The cursor is back in the line: the next one is typed without a click.
    typed(&mut t, "101.1 jazz fm");
    assert_eq!(t.calls("media", "media_add").len(), 1, "it is there already");
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A); t.h.step();
    t.h.event(egui::Event::Paste("101.1 Jazz FM\r\n1010 News Ten\r\n88.5 Classics\r\n".into())); t.settle();
    assert!(t.sees("Adds 2 stations. 1 is there already."), "{:?}", t.names());
    t.key(egui::Key::Enter);
    assert_eq!(t.calls("media", "media_import"), [json!({ "device": 106, "entries": [{ "kind": "station", "name": "News Ten", "location": "1010" }, { "kind": "station", "name": "Classics", "location": "88.5" }] })]);
    // Ctrl+Z in the empty line is the undo of the program, not of the field.
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z); t.h.step();
    t.settle();
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Run(id) if id == "app.undo")) && !t.sees("Adds 2 stations. 1 is there already."), "{:?}", t.names());
    undo(&mut t);
    assert!(!t.sees("News Ten") && t.sees("Jazz FM"), "one undo takes the pasted lines back, and only those");
}
#[test]
fn a_tuner_asks_for_a_frequency_and_starts_as_a_station() {
    let mut t = Bench::sized(ui_media::module(), keeping(tape(), Arc::new(Mutex::new(vec![]))), 1440.0, 1000.0);
    t.settle();
    t.click("FM Tuner");
    t.click("New Broadcast...");
    fill_in(&mut t, "Name", "Jazz FM");
    assert!(t.sees("Type the frequency."));
    fill_in(&mut t, "Frequency", "101.1");
    assert_eq!(t.calls("media", "media_add"), [json!({ "device": 106, "kind": "station", "name": "Jazz FM", "location": "101.1" })]);
}
#[test]
fn playlists_are_made_renamed_filled_and_deleted() {
    let lists = json!({ "supported": true, "playlists": [{ "id": 1, "name": "Party", "songs": [{ "id": 2, "name": "Second Song", "album": "Blue Train", "artist": "The Example Band", "genre": "Jazz" }] }],
        "songs": [{ "id": 2, "name": "Second Song", "album": "Blue Train" }, { "id": 3, "name": "Dusk", "album": "Evening" }] });
    // The invented house has no My Music driver; this one has.
    let tape = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap();
    let mut house = serde_json::from_str::<Value>(&tape).unwrap()["answers"].as_array().unwrap().iter().find(|a| a["op"] == "overview").unwrap()["ok"].clone();
    house["playlists"]["supported"] = json!(true);
    let mut r = self::tape().on("media", "playlists", move |_| Ok(lists.clone())).on("media", "overview", move |_| Ok(house.clone()));
    r = r.on("media", "playlist_add", |a| Ok(json!({ "id": 9, "undo": [{ "op": "playlist_remove", "args": { "was": a["name"] } }] })))
        .on("media", "playlist_rename", |a| Ok(json!({ "undo": [{ "op": "playlist_rename", "args": { "was": a["name"], "name": a["was"] } }] })))
        .on("media", "playlist_remove", |a| Ok(json!({ "undo": [{ "op": "playlist_add", "args": { "name": a["was"], "songs": [2] } }] })))
        .on("media", "playlist_songs", |a| Ok(json!({ "undo": [{ "op": "playlist_songs", "args": { "was": a["was"], "set": [2] } }] })));
    let mut t = Bench::sized(ui_media::module(), r, 1440.0, 1000.0);
    t.settle();
    t.click("Playlists");
    assert!(t.sees("Playlist: Party") && !t.h.get_by_label("Rename").accesskit_node().is_disabled(), "the first one is open from the start");
    t.click("New");
    typed(&mut t, "Dinner");
    assert_eq!(t.calls("media", "playlist_add"), [json!({ "name": "Dinner" })]);
    assert_eq!(t.h.get_all_by_label("Party").count(), 2, "it stands in the tree and in the list");
    t.click_nth("Party", 0);
    assert!(t.sees("Playlist: Party") && t.sees("Second Song"));
    t.click("Rename");
    typed(&mut t, "Party Two");
    assert_eq!(t.calls("media", "playlist_rename"), [json!({ "was": "Party", "name": "Party Two" })]);
    undo(&mut t);
    assert_eq!(t.calls("media", "playlist_rename").last().unwrap(), &json!({ "was": "Party Two", "name": "Party" }));
    // Only the songs that are not in it yet are offered.
    t.click("Add songs...");
    assert!(t.sees("Dusk"));
    t.click("Dusk");
    t.click("Add");
    assert_eq!(t.calls("media", "playlist_songs"), [json!({ "was": "Party", "add": [3] })]);
    t.click("Second Song");
    t.click("Remove from playlist");
    assert_eq!(t.calls("media", "playlist_songs").last().unwrap(), &json!({ "was": "Party", "remove": [2] }));
    t.click("Delete");
    assert!(t.sees("Delete the playlist \"Party\" with its one song? The songs stay in their albums. Undo brings the playlist back.") && !t.asked("media", "playlist_remove"));
    let n = last(&t, "Delete");
    t.click_nth("Delete", n);
    assert_eq!(t.calls("media", "playlist_remove"), [json!({ "was": "Party" })]);
    undo(&mut t);
    assert_eq!(t.calls("media", "playlist_add").last().unwrap(), &json!({ "name": "Party", "songs": [2] }), "undo makes it again with its songs");
}
#[test]
fn what_cannot_be_done_is_dim_and_says_why() {
    let mut t = Bench::sized(ui_media::module(), tape().on("media", "playlists", |_| Ok(json!({ "supported": false, "reason": "Playlists need the My Music driver in the project." }))), 1440.0, 1000.0);
    t.settle();
    t.click("Playlists");
    assert!(t.sees("Playlists need the My Music driver in the project.") && t.sees("Add the My Music driver..."));
    assert!(t.h.get_by_label("New").accesskit_node().is_disabled());
    let before = t.world().ops.asked().len();
    t.click("New");
    assert_eq!(t.world().ops.asked().len(), before);
    t.click("Media Scanning Options");
    assert!(t.sees("Scanning Schedule") && t.sees("Files To Scan") && t.sees("Never (no schedule is set)") && t.h.get_by_label("Scan...").accesskit_node().is_disabled());
}
#[test]
fn another_page_can_open_a_device_here() {
    let mut t = Bench::sized(ui_media::module(), keeping(tape(), Arc::new(Mutex::new(vec![]))), 1440.0, 1000.0);
    t.settle();
    t.world().outbox.push(Msg::OpenItem { area: "media", id: 102 });
    t.settle();
    t.settle();
    // A cable box opens on its channels; what it is and who uses it is one tab further.
    assert!(t.sees("Cable Box") && t.sees("New Broadcast..."));
    t.click("Device");
    assert!(t.sees("Input/Output") && t.sees("Connected To") && t.sees("Digital Audio Out") && t.sees("Rooms that can use it") && t.sees("Kitchen: listen"), "{:?}", t.names());
    t.click("Kitchen: listen");
    assert_eq!(t.world().shared.items, [21]);
}
fn cable(kept: Vec<Value>, more: impl FnOnce(Recording) -> Recording) -> Bench {
    let mut t = Bench::sized(ui_media::module(), more(keeping(tape(), Arc::new(Mutex::new(kept)))), 1440.0, 1000.0);
    t.settle();
    t.click("Cable Box");
    t
}
fn two() -> Vec<Value> { vec![json!({ "id": 1, "kind": "channel", "location": "5", "name": "News Five", "genre": "News" }), json!({ "id": 2, "kind": "channel", "location": "7", "name": "Seven", "genre": "" })] }
#[test]
fn after_a_save_and_an_undo_the_list_still_takes_the_keys() {
    let mut t = cable(two(), |r| r);
    t.click("News Five");
    t.key(egui::Key::Enter);
    fill_in(&mut t, "Genre", "Local");
    assert_eq!(t.calls("media", "media_edit").len(), 1);
    t.key(egui::Key::Delete);
    assert!(t.sees("Delete the channel \"News Five\" from Cable Box? The homeowner no longer finds it there. Undo brings it back."), "{:?}", t.names());
    t.click("Cancel");
    undo(&mut t);
    t.settle();
    t.key(egui::Key::Enter);
    assert!(t.sees("Edit \"News Five\""), "{:?}", t.names());
}
#[test]
fn a_line_that_is_not_right_keeps_the_cursor() {
    let mut t = cable(two(), |r| r);
    t.click(&kit::keys::named("Type 505 News Five and press Enter"));
    typed(&mut t, "abc");
    assert!(!t.asked("media", "media_add"));
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A); t.h.step();
    typed(&mut t, "9 Nine");
    assert_eq!(t.calls("media", "media_add"), [json!({ "device": 102, "kind": "channel", "name": "Nine", "location": "9" })]);
}
#[test]
fn audio_only_can_be_changed_on_an_entry() {
    let mut t = cable(two(), |r| r);
    t.click("Seven");
    t.key(egui::Key::Enter);
    let n = last(&t, "Audio Only");
    t.click_nth("Audio Only", n);
    assert!(t.sees("It gets under Listen. Scripts that play it listen to it from now on."), "the op gives the scripts the new number and kind");
    t.click("Save");
    assert_eq!(t.calls("media", "media_edit"), [json!({ "device": 102, "kind": "channel", "to_kind": "station", "was": { "name": "Seven", "location": "7" } })]);
}
#[test]
fn an_entry_plays_in_a_room_from_its_right_click() {
    let mut t = cable(two(), |r| r.on("navigator", "play", |_| Ok(json!({ "confirmed": true, "undo": [{ "op": "room_off", "args": { "room": 20 } }] }))).on("navigator", "room_off", |_| Ok(json!({ "confirmed": true }))));
    t.right_click("Seven");
    assert!(t.sees("Play in") && t.sees("Show in Programming"), "{:?}", t.names());
    // By the key of that page: with another word nothing opened, and nothing was said.
    t.click("Show in Programming");
    let sent = &t.world().sent;
    assert!(sent.iter().any(|m| matches!(m, Msg::OpenItem { area: "script", id: 102 })) && sent.iter().any(|m| matches!(m, Msg::Show("script"))), "{:?}", sent.len());
}
#[test]
fn a_delete_names_the_scripts_that_play_the_entry() {
    let mut t = cable(two(), |r| r.on("media", "media_played", |_| Ok(json!({ "played": [{ "kind": "channel", "id": 2, "lines": 2, "scripts": ["Entry: When the room turns off", "Den: Button 1 pushed"] }, { "kind": "album", "id": 1, "lines": 1, "scripts": ["Attic: Other"] }] }))));
    t.click("News Five");
    t.key(egui::Key::Delete);
    assert!(t.sees("Delete the channel \"News Five\" from Cable Box? The homeowner no longer finds it there. Undo brings it back."), "an album has numbers of its own: {:?}", t.names());
    t.click("Cancel");
    t.click("Seven");
    t.click("Delete...");
    assert!(t.sees("Delete the channel \"Seven\" from Cable Box? The homeowner no longer finds it there. 2 scripts play it and will not any more: \"Entry: When the room turns off\", \"Den: Button 1 pushed\". Undo brings it back, and the scripts play again."), "{:?}", t.names());
    t.click("Cancel");
    t.click("Media list");
    t.click("Clear Media List...");
    assert!(t.sees("Remove all 2 entries that Cable Box keeps? 2 scripts play some of them and will not any more: \"Entry: When the room turns off\", \"Den: Button 1 pushed\". Undo brings everything back, and the scripts play again."), "{:?}", t.names());
    assert!(!t.asked("media", "media_remove") && !t.asked("media", "media_clear"));
}
#[test]
fn a_look_only_system_shows_the_playlists_and_takes_nothing() {
    const WHY: &str = "This system is marked look only. File > Look Only allows changes again.";
    let lists = json!({ "supported": true, "playlists": [{ "id": 1, "name": "Party", "songs": [{ "id": 2, "name": "Second Song", "album": "Blue Train" }] }], "songs": [{ "id": 2, "name": "Second Song", "album": "Blue Train" }] });
    let tape = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap();
    let mut house = serde_json::from_str::<Value>(&tape).unwrap()["answers"].as_array().unwrap().iter().find(|a| a["op"] == "overview").unwrap()["ok"].clone();
    house["playlists"]["supported"] = json!(true);
    let r = self::tape().on("media", "playlists", move |_| Ok(lists.clone())).on("media", "overview", move |_| Ok(house.clone()));
    let mut t = Bench::sized(ui_media::module(), looking(r), 1440.0, 1000.0);
    t.settle();
    t.click("Playlists");
    assert!(t.sees("Playlist: Party") && t.sees(WHY), "{:?}", t.names());
    // The key on a song says why, and sends nothing.
    t.click("Second Song");
    t.key(egui::Key::Delete);
    assert!(!t.asked("media", "playlist_songs"));
    // The right-click in the tree: only writing them to a file is left.
    t.right_click("Party");
    for (name, off) in [("New Playlist", true), ("Delete Playlist", true), ("Rename Playlist", true), ("Import Playlists...", true), ("Export Playlists...", false)] { assert_eq!(t.h.get_by_label(name).accesskit_node().is_disabled(), off, "{name}") }
    t.click("Delete Playlist");
    assert!(!t.sees("Delete the playlist \"Party\" with its one song? The songs stay in their albums. Undo brings the playlist back.") && !t.asked("media", "playlist_remove"));
}
#[test]
fn enter_says_yes_to_a_delete_that_undo_brings_back() {
    let mut t = cable(two(), |r| r);
    t.click("Seven");
    t.key(egui::Key::Delete);
    assert!(!t.asked("media", "media_remove"));
    t.key(egui::Key::Enter);
    assert_eq!(t.calls("media", "media_remove").len(), 1);
    // Everything at once is another matter.
    t.click("Media list");
    t.click("Clear Media List...");
    t.key(egui::Key::Enter);
    assert!(!t.asked("media", "media_clear"));
}
/// The same system, marked look only.
fn looking(mut r: Recording) -> Recording { r.status["read_only"] = json!(true); r }
#[test]
fn a_look_only_system_shows_the_list_and_takes_nothing() {
    let mut t = cable(two(), looking);
    const WHY: &str = "This system is marked look only. File > Look Only allows changes again.";
    assert!(t.sees("Seven") && t.sees(WHY) && !t.sees(&kit::keys::named("Type 505 News Five and press Enter")), "{:?}", t.names());
    assert!(t.h.get_by_label("New...").accesskit_node().is_disabled());
    t.click("Seven");
    assert!(t.h.get_by_label("Delete...").accesskit_node().is_disabled());
    t.key(egui::Key::Delete);
    assert!(!t.sees("Delete channel"));
}
#[test]
fn an_entry_that_undo_brings_back_is_still_selected() {
    let mut t = cable(two(), |r| r);
    t.click("Seven");
    t.key(egui::Key::Delete);
    t.key(egui::Key::Enter);
    assert!(!t.sees("Seven"));
    undo(&mut t);
    t.settle();
    t.key(egui::Key::Enter);
    assert!(t.sees("Edit \"Seven\""), "{:?}", t.names());
}

#[test]
fn a_second_box_takes_the_channels_of_the_first() {
    // 102 is the cable box, 106 the tuner beside it: the only other device that keeps channels or stations.
    let mut t = cable(vec![], |r| r.on("media", "media_list", |x| Ok(if x["device"] == 106 { json!({ "name": "FM Tuner", "kinds": [], "entries": [{ "id": 4, "kind": "channel", "location": "5", "name": "News Five", "genre": "News" }, { "id": 5, "kind": "channel", "location": "7", "name": "Seven", "genre": "" }] }) } else { json!({ "name": "Cable Box", "kinds": [{ "key": "channel", "label": "Channel" }], "entries": [{ "id": 1, "kind": "channel", "location": "7", "name": "Seven", "genre": "" }] }) })));
    t.click("Media list");
    t.click("Copy from another device...");
    assert!(t.sees("1 to copy from FM Tuner. The other 1 are here already."), "{:?}", t.names());
    assert!(!t.asked("media", "media_import"));
    t.click("Copy");
    assert_eq!(t.calls("media", "media_import"), [json!({ "device": 102, "entries": [{ "id": 4, "kind": "channel", "location": "5", "name": "News Five", "genre": "News" }] })]);
    undo(&mut t);
    assert_eq!(t.calls("media", "media_remove")[0]["entries"][0]["name"], "News Five");
}
#[test]
fn a_script_that_stayed_behind_is_named() {
    let mut t = cable(two(), |r| r.on("media", "media_edit", |_| Ok(json!({ "scripts_left": "This one could not be changed: Entry: Button 1.", "undo": [] }))));
    t.click("Seven");
    t.key(egui::Key::Enter);
    let n = last(&t, "Audio Only");
    t.click_nth("Audio Only", n);
    t.click("Save");
    assert!(t.names().iter().any(|n| n.contains("Entry: Button 1.")), "{:?}", t.names());
}
#[test]
fn an_empty_room_and_an_empty_group_lead_on() {
    let shows = |t: &mut Bench, page: &'static str| t.world().sent.iter().any(|m| matches!(m, Msg::Show(p) if *p == page));
    let mut t = open();
    let at = last(&t, "Wiring Closet");
    t.click_nth("Wiring Closet", 0);
    assert!(t.sees("This room has no video source") && t.sees("This room has no audio source"), "{:?}", t.names());
    t.click("Connect one...");
    assert!(shows(&mut t, "connections"));
    // A project without anything to play.
    for (group, button, word) in [("Services", "Add a service...", "music"), ("Players", "Add a media player...", "media player"), ("Displays", "Add a TV or projector...", "tv"), ("Audio", "Add a receiver or amplifier...", "receiver")] {
        let groups: Vec<Value> = [("stored", "Stored"), ("broadcast", "Broadcast"), ("services", "Services"), ("players", "Players"), ("displays", "Displays"), ("audio", "Audio")].iter().map(|(k, l)| json!({ "key": k, "label": l })).collect();
        let mut t = Bench::sized(ui_media::module(), tape().on("media", "overview", move |_| Ok(json!({ "rooms": [], "groups": groups, "devices": [] }))), 1440.0, 1000.0);
        t.settle();
        t.click(group);
        t.click(button);
        assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "system", what: "add_driver", data } if data["text"] == word)), "{group}");
    }
    let mut t = Bench::sized(ui_media::module(), tape().on("media", "scan", |_| Ok(json!({ "scanner": true, "storage": [], "versions": [] }))), 1440.0, 1000.0);
    t.settle();
    t.click("Media Scanning Options");
    t.click("Add network file storage...");
    assert!(shows(&mut t, "system"));
}

/// In a window of 900 x 600 nothing is cut off at the right, and nothing lies on something else.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut t = Bench::sized(ui_media::module(), tape(), area::testing::SMALL.0, area::testing::SMALL.1);
    t.settle();
    assert!(t.sees("Rooms shown"), "{:?}", t.names());
    let cut = t.cut_anywhere(&[&[], &["Media Scanning Options"], &["Cable Box"], &["What each room can play", "Watch"]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
