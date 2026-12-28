//! What a person does on the page Guides and in the Documentation tab, with made-up devices and guides.
use area::testing::Bench;
use area::record::Recording;
use area::{Area, AreaError, Cx, LiveEvent, Module, Msg, Value, json};
use c4_area_docs::sample;
use egui::{Event, Key, Modifiers, OutputCommand};
use egui_kittest::kittest::NodeT;
use kit::Icon;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PAGES: &[&[&str]] = &[&["Before you begin", "Read this first. The lamp needs a neutral wire.", "Page two has the button [to 2]"], &["Wiring", "Black\tLine", "Hold the reset button for nine seconds."]];

/// A folder with a made-up guide, gone at the end.
struct Files(PathBuf);
impl Files {
    fn new() -> Files {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!("ui-docs-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("lamp.pdf"), sample::pdf(PAGES)).unwrap();
        std::fs::write(d.join("lamp.md"), "# Lamp driver\n\nUse the [Guide](https://ctrl4.co/lamp-ig). Reset it with **ID**.\n").unwrap();
        std::fs::write(d.join("topic.html"), "<h1>Setting up lamps</h1><p>Pick the load type.</p><p>See <a href='https://docs.control4.com/help/c4/software/cpro/dealer-composer-help/content/a/keypads.htm'>Keypads</a>.</p>").unwrap();
        Files(d)
    }
}
impl Drop for Files { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

fn guide(id: &str, title: &str, kind: &str, saved: bool) -> Value { json!({ "id": id, "title": title, "kind": kind, "why": "same model", "link": null, "format": "pdf", "revision": "B", "saved": saved, "newer": false, "pages": if saved { json!(2) } else { json!(null) }, "sign_in": false, "here": true }) }
fn lamp() -> Value {
    json!({ "device": { "maker": "Example", "model": "EX-5", "name": "Lamp 5", "file": "lamp5.c4z" }, "product": "Lamp 5", "driver_here": true, "note": false, "problem": null,
        "guides": [{ "id": "driver/lamp5.c4z", "title": "Lamp 5", "kind": "Driver manual", "why": "inside the driver", "format": "markdown", "saved": true, "here": true }, guide("guide/lamp-5/installation-guide", "Lamp 5 Installation Guide", "Installation guide", true), guide("guide/lamp-5/data-sheet", "Lamp 5 Data Sheet", "Data sheet", false)],
        "more": [guide("guide/lamp-5/brochure", "Lamp 5 Brochure", "Brochure", false)] })
}
fn with_items(mut v: Value) -> Value { v["items"] = json!([{ "id": 31, "device": 30, "name": "Desk lamp", "room": "Office", "icon": "dimmer" }, { "id": 41, "device": 40, "name": "Floor lamp", "room": "Hallway", "icon": "dimmer" }]); v }
fn opened(d: &std::path::Path, id: &str) -> Value {
    let (title, kind, format, file, pages) = match id { "driver/lamp5.c4z" => ("Lamp 5", "Driver manual", "markdown", "lamp.md", 1), i if i.starts_with("help/") => ("Setting up lamps", "Help", "html", "topic.html", 1), _ => ("Lamp 5 Installation Guide", "Installation guide", "pdf", "lamp.pdf", 2) };
    json!({ "id": id, "title": title, "kind": kind, "format": format, "revision": "B", "pages": pages, "bytes": 2400, "saved_on": 1_790_000_000, "path": d.join(file), "link": "https://docs.control4.com/docs/product/lamp-5/installation-guide/english/latest", "pictures_left": 0 })
}
/// The answers of a small project: a lamp that is there twice, and a relay without guides.
fn answers(f: &Files) -> Recording {
    let d = f.0.clone();
    let none = json!({ "device": { "maker": "Example", "model": "EX-R", "name": "Relay", "file": "relay.c4i" }, "product": null, "guides": [], "more": [], "items": [{ "id": 51, "device": 50, "name": "Relay 1", "room": "Garage", "icon": "relay" }] });
    let all = json!({ "devices": [with_items(lamp()), none], "problem": null });
    Recording::default()
        .on("docs", "status", |_| Ok(json!({ "list": { "guides": 1760, "products": 700, "read_on": 1_790_000_000, "old": false }, "help": null, "saved": { "count": 1, "bytes": 2400, "folder": "" }, "job": { "state": "idle" } })))
        .on("docs", "for_project", move |_| Ok(all.clone()))
        .on("docs", "for_item", |a| Ok(match a["id"].as_i64() { Some(31 | 41) => with_items(lamp()), _ => json!({ "device": { "model": "EX-R", "name": "Relay" }, "guides": [], "more": [] }) }))
        .on("docs", "for_model", |a| { let mut v = lamp(); v["device"]["name"] = a["name"].clone(); v["device"]["file"] = a["file"].clone(); Ok(v) })
        .on("docs", "note_get", |_| Ok(json!({ "key": "ex-5", "device": "Lamp 5", "text": "", "changed_on": null })))
        .on("docs", "note_set", |_| Ok(json!({ "key": "ex-5", "saved": true })))
        .on("docs", "help", |_| Ok(json!({ "read_on": 1_790_000_000, "words": true, "topics": [{ "id": "help/a/welcome.htm", "title": "Welcome", "depth": 0 }, { "id": "", "title": "Lighting", "depth": 0 }, { "id": "help/a/lamps.htm", "title": "Setting up lamps", "depth": 1, "saved": true }] })))
        .on("docs", "saved", move |_| Ok(json!({ "guides": [], "notes": [{ "id": "note/ex-5", "title": "Lamp 5", "text": "The screw is behind the plate" }], "folder": "" })))
        .on("docs", "search", |a| Ok(if a["text"] == "nothing" { json!({ "guides": [], "inside": [], "help": [], "help_complete": true }) } else { json!({ "guides": [guide("guide/lamp-5/data-sheet", "Lamp 5 Data Sheet", "Data sheet", false)], "inside": [{ "id": "guide/lamp-5/installation-guide", "title": "Lamp 5 Installation Guide", "kind": "Installation guide", "page": 2, "pages": 2, "line": "Hold the reset button for nine seconds." }], "help": [{ "id": "help/a/lamps.htm", "title": "Setting up lamps", "line": "Pick the load type." }], "total": { "guides": 80, "inside": 1, "help": 1 }, "help_complete": true, "problem": null }) }))
        .on("docs", "open", move |a| Ok(opened(&d, a["id"].as_str().unwrap_or(""))))
}

struct T { b: Bench, _files: Files }
impl std::ops::Deref for T { type Target = Bench; fn deref(&self) -> &Bench { &self.b } }
impl std::ops::DerefMut for T { fn deref_mut(&mut self) -> &mut Bench { &mut self.b } }
impl T {
    fn new() -> T { Self::with(|r| r) }
    fn with(more: impl FnOnce(Recording) -> Recording) -> T { Self::of(ui_docs::module(), more) }
    fn of(m: Module, more: impl FnOnce(Recording) -> Recording) -> T {
        let files = Files::new();
        let mut b = Bench::new(m, more(answers(&files)));
        b.settle();
        T { b, _files: files }
    }
    fn names(&self) -> Vec<String> { self.b.h.root().children_recursive().flat_map(|n| { let n = n.accesskit_node(); [n.label(), n.value(), n.description()] }).flatten().collect() }
    /// Somewhere on the screen stands this.
    fn reads(&self, part: &str) -> bool { self.names().iter().any(|n| n.contains(part)) }
    /// Guides are read on other threads: wait for it, not for a time.
    fn until(&mut self, part: &str) {
        let t = Instant::now();
        while !self.reads(part) { assert!(t.elapsed() < Duration::from_secs(20), "waited too long for {part:?}\non screen: {}", self.names().join(" | ")); self.b.h.step(); std::thread::sleep(Duration::from_millis(3)) }
        self.b.settle();
    }
    fn ids(&mut self, op: &str) -> Vec<String> { self.b.calls("docs", op).iter().map(|a| a["id"].as_str().unwrap_or("").to_string()).collect() }
    fn event(&mut self, name: &str, data: Value) { self.b.world().ops.put(LiveEvent { kind: "area", name: name.into(), data }); self.b.settle() }
    fn send(&mut self, m: Msg) { self.b.world().outbox.push(m); self.b.settle() }
    fn typed(&mut self, field: &str, text: &str) { self.b.click(field); self.b.h.event(Event::Text(text.into())); self.b.settle(); self.b.settle() }
}

#[test]
fn a_device_and_its_guide() {
    let mut t = T::new();
    assert!(t.sees("Lamp 5") && t.sees("1 device without a guide") && !t.sees("Relay"), "{:?}", t.names());
    t.click("Lamp 5");
    // The page of the device says why each guide is there and where the device is.
    assert!(t.reads("Same model, 2 pages") && t.sees("Desk lamp (Office)") && t.sees("Floor lamp (Hallway)") && t.reads("Declarations, brochures and the like (1)"), "{:?}", t.names());
    t.click("Floor lamp (Hallway)");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::OpenItem { area: "system", id: 41 })));
    t.click("Installation guide");
    t.until("of 2");
    assert_eq!(t.ids("open").last().unwrap(), "guide/lamp-5/installation-guide");
    assert!(t.reads("Revision B") && t.sees("Lamp 5 Installation Guide"));
    // The device without a guide, on request.
    t.click("1 device without a guide");
    assert!(t.sees("Relay"));
    t.click("Relay");
    assert!(t.reads("No guide was found that is surely for this model") && t.sees("Search for EX-R"), "{:?}", t.names());
}

#[test]
fn searching_and_the_keyboard() {
    let mut t = T::new();
    t.typed("Search guides, devices and the help", "reset button");
    t.until("Inside saved guides");
    assert_eq!(t.calls("docs", "search").last().unwrap()["text"], "reset button");
    assert!(t.reads("Composer Pro help") && t.sees("Lamp 5 Data Sheet"));
    assert!(t.ids("open").is_empty(), "nothing is fetched while somebody types");
    t.key(Key::ArrowDown);
    t.key(Key::ArrowDown);
    t.key(Key::Enter);
    // The reader stands at the words, on their page.
    t.until("1 of 1");
    assert_eq!(t.ids("open"), ["guide/lamp-5/installation-guide"]);
    assert!(t.names().iter().any(|n| n == "2"), "{:?}", t.names());
    t.typed("Search guides, devices and the help", " x");
    t.key(Key::Escape);
    assert!(t.sees("This project"), "{:?}", t.names());
    t.typed("Search guides, devices and the help", "nothing");
    t.until("Nothing found");
    t.key(Key::Escape);
    // The short address from the leaflet in the box.
    t.typed("Search guides, devices and the help", "ctrl4.co/lamp-ig");
    t.until("Open ctrl4.co/lamp-ig");
    t.key(Key::Enter);
    assert_eq!(t.ids("open").last().unwrap(), "link/ctrl4.co/lamp-ig");
}

#[test]
fn the_help_and_what_is_saved() {
    let mut t = T::new();
    t.click("Help");
    assert!(t.sees("Welcome") && !t.sees("Setting up lamps"));
    // A heading without a page opens only.
    t.click("Lighting");
    assert!(t.ids("open").is_empty());
    t.click("Setting up lamps");
    t.until("Pick the load type.");
    assert_eq!(t.ids("open"), ["help/a/lamps.htm"]);
    // A link in it leads to the next topic, and back.
    t.click("Keypads");
    assert_eq!(t.ids("open").last().unwrap(), "help/a/keypads.htm");
    t.click("Back to the one before");
    t.settle();
    t.click("Saved");
    assert!(t.sees("My notes: Lamp 5"), "{:?}", t.names());
    t.click("My notes: Lamp 5");
    assert_eq!(t.calls("docs", "note_get").last().unwrap()["key"], "ex-5");
}

#[test]
fn no_internet_and_a_page_behind_a_sign_in() {
    let say = Arc::new(Mutex::new("offline"));
    let s = say.clone();
    let mut t = T::with(|r| r.on("docs", "open", move |_| Err(AreaError::new(502, *s.lock().unwrap(), "The maker's own words"))));
    t.click("Lamp 5");
    t.click("Data sheet");
    assert!(t.sees("No internet"), "{:?}", t.names());
    let n = t.ids("open").len();
    *say.lock().unwrap() = "not_found";
    t.click("Try again");
    assert!(t.ids("open").len() > n && t.sees("Not there any more"), "{:?}", t.names());
    *say.lock().unwrap() = "sign_in";
    t.click("Try again");
    assert!(t.sees("Open in the browser") && t.reads("https://docs.control4.com/docs/product/lamp-5/data-sheet"), "{:?}", t.names());
    t.b.h.get_by_label_click("Open in the browser");
}

#[test]
fn saving_a_whole_project() {
    let now = Arc::new(Mutex::new(json!({ "state": "idle" })));
    let (n1, n2) = (now.clone(), now.clone());
    let mut t = T::with(|r| r.on("docs", "status", move |_| Ok(json!({ "job": *n1.lock().unwrap() }))).on("docs", "save_for_project", move |_| { *n2.lock().unwrap() = json!({ "state": "running", "stage": "Lamp 5 Data Sheet", "done": 1, "total": 5 }); Ok(json!({ "state": "running", "stage": "Looking", "done": 0, "total": 0 })) }).on("docs", "save_stop", |_| Ok(json!({ "state": "running" }))));
    t.click("Save all guides of this project");
    assert_eq!(t.calls("docs", "save_for_project").len(), 1);
    t.event("docs.save", json!({ "state": "running", "stage": "Lamp 5 Data Sheet", "done": 1, "total": 5 }));
    assert!(t.reads("2 of 5   Lamp 5 Data Sheet"), "{:?}", t.names());
    // What is saved meanwhile does not make the page read everything again and again.
    let n = t.calls("docs", "for_project").len();
    t.event("docs.changed", json!({}));
    assert_eq!(t.calls("docs", "for_project").len(), n);
    t.click("Stop");
    assert!(t.asked("docs", "save_stop"));
    t.event("docs.save", json!({ "state": "stopped", "stage": "Stopped", "done": 3, "total": 5, "saved": 2, "had": 1, "bytes": 2_500_000, "finished": 1_790_000_100, "failed": [{ "id": "x", "title": "Lamp 5 Brochure", "why": "The page is gone" }] }));
    assert!(t.reads("2 new, 2.5 MB") && t.reads("1 was here already") && t.sees("Try again") && t.reads("1 could not be saved"), "{:?}", t.names());
    assert!(t.calls("docs", "for_project").len() > n, "at the end the list is read again");
    t.click("Close this message");
    assert!(t.sees("Save all guides of this project"));
}

/// Without internet the end comes before the answer to the click.
#[test]
fn the_end_can_be_faster_than_the_answer() {
    use egui_kittest::kittest::Queryable;
    let running = json!({ "state": "running", "stage": "Looking which devices the project has" });
    let (first, asks) = (running.clone(), running.clone());
    let mut t = T::with(|r| r.on("docs", "save_for_project", move |_| Ok(first.clone())).on("docs", "status", move |_| Ok(json!({ "saved": { "count": 0 }, "job": asks }))));
    t.event("docs.save", running.clone());
    t.event("docs.save", json!({ "state": "failed", "stage": "Another end", "finished": 5 }));
    t.click("Close this message");
    t.b.h.get_by_label("Save all guides of this project").click();
    for _ in 0..4 { t.b.world().ops.put(LiveEvent { kind: "area", name: "docs.save".into(), data: json!({ "state": "failed", "stage": "The internet is gone.", "finished": 9 }) }); t.b.h.step() }
    t.settle();
    assert!(t.sees("The internet is gone.") && !t.reads("Looking which devices"), "{:?}", t.names());
    // An event that got lost: the page asks by itself.
    let mut t = T::with(|r| r.on("docs", "status", |_| Ok(json!({ "job": { "state": "done", "stage": "Every guide of this project is on this computer", "had": 3, "finished": 9 } }))));
    t.event("docs.save", running);
    t.until("3 were here already");
}

#[test]
fn a_note_is_saved_by_itself() {
    let mut t = T::new();
    t.click("Lamp 5");
    t.typed("Your notes on this model", "The screw is behind the plate");
    t.until("Your notes stay on this computer");
    let v = t.calls("docs", "note_set");
    assert_eq!(v.last().unwrap()["text"], "The screw is behind the plate");
    assert_eq!(v.last().unwrap()["id"], 31);
    // Leaving at once loses nothing.
    t.b.h.event(Event::Text(" 2".into()));
    t.b.h.step();
    t.click("Data sheet");
    assert!(t.calls("docs", "note_set").last().unwrap()["text"].as_str().unwrap().ends_with("plate 2"), "{:?}", t.calls("docs", "note_set"));
}

#[test]
fn works_before_a_controller_is_connected() {
    let mut t = T::with(|r| { let mut r = r.on("docs", "for_project", |_| Err(AreaError::new(409, "not_connected", "Connect to a controller first."))); r.status = json!({ "state": "disconnected" }); r });
    assert!(t.sees("No project is open"), "{:?}", t.names());
    t.click("Save all guides of this project");
    assert!(!t.asked("docs", "save_for_project"));
    t.typed("Search guides, devices and the help", "lamp");
    t.until("Lamp 5 Data Sheet");
    t.click("Lamp 5 Data Sheet");
    t.until("of 2");
}

#[test]
fn a_new_computer_without_internet() {
    let why = "There is no way to the makers' site right now.";
    let mut t = T::with(|r| r.on("docs", "for_project", move |_| Ok(json!({ "problem": why, "devices": [{ "device": { "name": "Lamp 5" }, "guides": [], "more": [], "items": [{ "id": 31, "name": "Desk lamp", "room": "Office", "icon": "dimmer" }] }, { "device": { "name": "Fan" }, "guides": [guide("driver/fan.c4z", "Fan", "Driver manual", true)], "more": [], "items": [] }] }))).on("docs", "refresh", |_| Err(AreaError::new(502, "offline", "Still no way"))));
    // It is not said that the lamp has no guide: nobody knows.
    assert!(t.sees(why) && t.sees("Fan") && t.sees("1 more device") && !t.reads("without a guide"), "{:?}", t.names());
    t.click("Try again");
    let sent = t.b.world().sent.clone();
    assert!(sent.iter().any(|m| matches!(m, Msg::Run(id) if id == "docs.refresh")), "{sent:?}");
}

#[test]
fn opened_from_other_pages() {
    let mut t = T::new();
    t.send(Msg::OpenItem { area: "docs", id: 41 });
    assert!(t.sees("Floor lamp (Hallway)") && t.sees("Data sheet"), "{:?}", t.names());
    t.send(Msg::Other { to: "docs", what: "model", data: json!({ "maker": "Example", "model": "EX-9", "name": "Lamp 9", "file": "lamp9.c4z" }) });
    assert_eq!(t.calls("docs", "for_model").last().unwrap()["file"], "lamp9.c4z");
    assert!(t.names().iter().filter(|n| *n == "Lamp 9").count() >= 2, "in the list and as the title: {:?}", t.names());
    t.send(Msg::Other { to: "docs", what: "search", data: json!({ "text": "reset" }) });
    t.until("Inside saved guides");
    t.send(Msg::Other { to: "docs", what: "open", data: json!({ "link": "https://ctrl4.co/lamp-ig", "find": "nine seconds", "page": 2 }) });
    t.until("1 of 1");
    assert_eq!(t.ids("open").last().unwrap(), "link/ctrl4.co/lamp-ig");
}

#[test]
fn removes_a_guide_and_gets_it_again() {
    let mut t = T::with(|r| r.on("docs", "forget", |_| Ok(json!({ "forgotten": true }))));
    t.click("Lamp 5");
    t.click("Installation guide");
    t.until("of 2");
    t.click("More for this document");
    t.click("Get it again from the maker's site");
    assert_eq!(t.calls("docs", "open").iter().filter(|a| a["again"] == true).count(), 1);
    assert!(t.reads("This is the newest one"), "{:?}", t.names());
    t.click("More for this document");
    t.click("Remove it from this computer...");
    assert!(!t.asked("docs", "forget") && t.reads("needs internet"), "{:?}", t.names());
    t.click("Remove");
    assert_eq!(t.ids("forget"), ["guide/lamp-5/installation-guide"]);
    let n = t.ids("open").len();
    t.settle();
    assert_eq!(t.ids("open").len(), n, "it is not fetched again at once");
}

#[test]
fn an_old_copy_is_not_called_the_newest_one() {
    let f = Files::new();
    let d = f.0.clone();
    let mut t = T::with(move |r| r.on("docs", "open", move |a| { let mut v = opened(&d, a["id"].as_str().unwrap_or("")); if a["again"] == true { v["problem"] = json!("There is no way to the makers' site right now.") } Ok(v) }));
    t.click("Lamp 5");
    t.click("Installation guide");
    t.until("of 2");
    t.click("More for this document");
    t.click("Get it again from the maker's site");
    t.settle();
    assert!(t.reads("could not be fetched again") && !t.reads("newest"), "{:?}", t.names());
    // What is here can still be read.
    assert!(t.sees("of 2"), "{:?}", t.names());
}

#[test]
fn starts_where_it_was() {
    let files = Files::new();
    let mut b = Bench::new(ui_docs::module(), answers(&files));
    b.world().settings.set("docs.open", json!({ "id": "guide/lamp-5/installation-guide", "title": "Lamp 5 Installation Guide" }));
    // As if the program was started with these settings.
    b.world().areas = ui_docs::module().areas;
    let mut t = T { b, _files: files };
    t.until("of 2");
    // The shortcut looks inside the guide that is open.
    t.b.world().sent.clear();
    let mut c = 0;
    let w = t.b.world();
    { let ctx = egui::Context::default(); let cx = Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo: &mut w.undo, outbox: &mut w.outbox }; for k in w.areas[0].commands(&cx) { if k.id == "docs.find" { c += 1; assert_eq!(k.shortcut.unwrap().logical_key, Key::F) } } }
    assert_eq!(c, 1);
}

/// The Documentation tab, as System Design shows it.
#[derive(Default)]
struct Tab { it: ui_docs::DeviceGuides, id: i64 }
impl Area for Tab {
    fn key(&self) -> &'static str { "system" }
    fn name(&self) -> &'static str { "Tab" }
    fn icon(&self) -> Icon { Icon::Device }
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) { self.it.show(ui, cx, self.id) }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::OpenItem { area: "system", .. }) }
    fn receive(&mut self, m: Msg, _: &mut Cx) { if let Msg::OpenItem { id, .. } = m { self.id = id } }
}

#[test]
fn the_documentation_tab_of_a_device() {
    let mut t = T::of(Module::new().area(Tab { id: 31, ..Default::default() }), |r| r);
    // What is here opens at once: the manual in the driver.
    t.until("Lamp driver");
    assert_eq!(t.ids("open"), ["driver/lamp5.c4z"]);
    t.click("Installation guide");
    t.until("of 2");
    // One that has to be fetched: afterwards the row is read again, once for the quick look and once for the whole one.
    let n = t.calls("docs", "for_item").len();
    t.click("Data sheet");
    t.until("of 2");
    t.settle();
    assert_eq!((t.calls("docs", "for_item").len(), t.ids("open").iter().filter(|i| i.ends_with("data-sheet")).count()), (n + 2, 1));
    t.click("Add a note");
    assert!(t.reads("Your notes stay on this computer"), "{:?}", t.names());
    // Each device remembers what was open.
    t.send(Msg::OpenItem { area: "system", id: 41 });
    t.until("Lamp driver");
    t.click("Guide");
    assert_eq!(t.ids("open").last().unwrap(), "link/ctrl4.co/lamp-ig", "a link in the manual opens here");
    t.send(Msg::OpenItem { area: "system", id: 31 });
    assert!(t.reads("Your notes stay on this computer"));
    t.send(Msg::OpenItem { area: "system", id: 99 });
    t.until("No guide for this device");
}

/// Clicks that ask the system to open something.
trait Outside {
    fn get_by_label_click(&mut self, name: &str) { self.asks_for(name, "https://docs.control4.com/") }
    fn asks_for(&mut self, name: &str, site: &str);
}
impl Outside for egui_kittest::Harness<'static, area::testing::World> {
    fn asks_for(&mut self, name: &str, site: &str) {
        use egui_kittest::kittest::Queryable;
        self.get_by_label(name).click();
        let mut seen = false;
        for _ in 0..4 { self.step(); seen |= self.output().platform_output.commands.iter().any(|c| matches!(c, OutputCommand::OpenUrl(u) if u.url.starts_with(site))) }
        assert!(seen, "the browser was not asked");
        let _ = Modifiers::NONE;
    }
}

#[test]
fn a_guide_on_its_way_says_how_far_it_is() {
    let mut t = T::with(|r| r.slow("docs", "open").on("docs", "opening", |_| Ok(json!({ "opening": true, "stage": "Asking docs.control4.com", "bytes": 1_200_000, "total": 5_000_000, "secs": 8 }))));
    t.click("Lamp 5");
    t.click("Installation guide");
    t.until("1.2 MB of 5.0 MB, 8 s so far");
    assert!(t.reads("Asking docs.control4.com") && t.reads("It goes before everything else"), "{:?}", t.names());
    assert_eq!(t.ids("opening")[0], "guide/lamp-5/installation-guide");
    t.answer("docs", "open");
    t.until("of 2");
    assert!(!t.reads("so far"), "{:?}", t.names());
}

#[test]
fn always_a_way_back_and_the_place_where_one_is() {
    let mut t = T::new();
    assert!(!t.sees("Start") && !t.sees("Back to the one before"));
    t.click("Lamp 5");
    assert!(t.sees("Start") && t.reads("This project"));
    t.click("Installation guide");
    t.until("of 2");
    // The guide stands under its device; a click on that name leads there.
    t.click("Back to the one before");
    assert!(t.sees("Desk lamp (Office)"), "{:?}", t.names());
    t.click("Back to the one before");
    assert!(t.reads("Guides for every device") && !t.sees("Desk lamp (Office)"));
    // An opened guide of the search has no device, and Start leads to the first page.
    t.typed("Search guides, devices and the help", "ctrl4.co/lamp-ig");
    t.until("Open ctrl4.co/lamp-ig");
    t.key(Key::Enter);
    t.until("of 2");
    t.click("Start");
    assert!(t.reads("Guides for every device"));
}

#[test]
fn every_guide_by_brand_and_saving_them_all() {
    let of = |brand: &str, product: &str, id: &str, kind: &str, saved: bool| { let mut g = guide(id, &format!("{product} {kind}"), kind, saved); g["brand"] = json!(brand); g["product"] = json!(product); g };
    let list = json!({ "guides": [of("Control4", "Lamp 5", "guide/lamp-5/installation-guide", "Installation guide", true), of("Control4", "Lamp 5", "guide/lamp-5/data-sheet", "Data sheet", false), of("Luma", "Eye 3", "guide/eye-3/installation-guide", "Installation guide", false)], "hidden": 12 });
    let mut t = T::with(move |r| r.on("docs", "all", move |_| Ok(list.clone())).on("docs", "save_all", |_| Ok(json!({ "state": "running", "what": "all" }))));
    t.click("All");
    assert!(t.sees("Control4") && t.sees("Luma") && t.reads("3 guides. 12 declarations and brochures are left out."), "{:?}", t.names());
    t.click("Luma");
    t.click("Eye 3");
    t.click("Installation guide");
    t.until("of 2");
    assert_eq!(t.ids("open"), ["guide/eye-3/installation-guide"]);
    // Together with the papers, when somebody wants them.
    t.click("Also declarations and brochures");
    assert_eq!(t.calls("docs", "all").last().unwrap()["papers"], true);
    // Nothing is fetched before the question is answered; what is here is not counted.
    t.click("Save them all...");
    assert!(t.reads("2 guides come to this computer") && !t.asked("docs", "save_all"), "{:?}", t.names());
    t.click("Save them all");
    assert_eq!(t.calls("docs", "save_all").len(), 1);
    assert!(!t.asked("docs", "save_for_project"));
}

#[test]
fn devices_of_ovrc_and_the_network_stand_beside_the_project() {
    let mut t = T::with(|r| r
        .on("ovrc", "house", |_| Ok(json!({ "devices": [{ "id": "a", "name": "Rack switch", "brand": "Araknis", "model": "AN-9" }, { "id": "b", "name": "The lamp again", "brand": "Example", "model": "EX 5" }, { "id": "c", "name": "No model" }] })))
        .on("net", "devices", |_| Ok(json!({ "devices": [{ "id": "1", "maker": "Araknis", "model": "AN-9" }, { "id": "2", "maker": "Luma", "model": "L-3" }] })))
        .on("docs", "for_models", |a| Ok(json!({ "devices": a["models"].as_array().unwrap().iter().map(|m| json!({ "device": m, "guides": [guide(&format!("guide/{}/installation-guide", m["model"].as_str().unwrap()), "Its guide", "Installation guide", false)], "more": [] })).collect::<Vec<_>>() }))));
    t.wait_for("Also in OvrC and on the network");
    // Each model once, and not what the project has already.
    assert_eq!(t.calls("docs", "for_models").last().unwrap()["models"], json!([{ "maker": "Araknis", "model": "AN-9" }, { "maker": "Luma", "model": "L-3" }]));
    assert!(t.reads("in OvrC") && t.reads("on the network"), "{:?}", t.names());
    t.click("AN-9");
    assert_eq!(t.calls("docs", "for_model").last().unwrap()["model"], "AN-9");
}

#[test]
fn the_support_site_opens_with_the_words() {
    let mut t = T::new();
    t.typed("Search guides, devices and the help", "nothing");
    t.until("Nothing found");
    t.b.h.asks_for("Look on the support site", "https://tech.control4.com/");
    assert!(t.reads("is copied"), "{:?}", t.names());
}

#[test]
fn a_device_without_a_guide_leads_to_the_search() {
    let mut t = T::of(Module::new().area(Tab { id: 99, ..Default::default() }), |r| r);
    t.until("No guide for this device");
    t.click("Search for EX-R");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Show("docs"))));
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "docs", what: "search", data } if data["text"] == "EX-R")));
    // The manual has the same name here as on the page Guides.
    t.send(Msg::OpenItem { area: "system", id: 31 });
    t.until("Lamp driver");
    assert!(t.reads("Driver manual") && !t.reads("Manual of the driver"));
}

fn there(id: &str, title: &str, kind: &str, date: &str) -> Value { json!({ "id": format!("link/tech.control4.com/s/{id}"), "title": title, "kind": kind, "date": date, "line": "", "link": format!("https://tech.control4.com/s/{id}"), "format": "html", "saved": false, "here": true }) }
fn signed_in(r: Recording) -> Recording {
    let hits = |v: Vec<Value>| json!({ "signed_in": true, "total": v.len(), "guides": v, "missing": [], "problem": null });
    r.on("docs", "support_status", |_| Ok(json!({ "signed_in": true, "user": "example-dealer", "why": null })))
        .on("docs", "support_search", move |a| Ok(if a["text"] == "nothing" { hits(vec![]) } else { hits(vec![there("article/Reset-the-EX-5", "Reset the EX-5", "Known Issue", "2026-03-04"), there("detail/a0B000000000001AAA", "Lamp patch", "Patch", "")]) }))
        .on("docs", "support_for_device", move |_| Ok(hits(vec![there("article/Example-Lamp-EX-5", "Example Lamp EX-5 driver", "Driver documentation", "")])))
}

#[test]
fn the_support_page_is_searched_too() {
    let mut t = T::with(signed_in);
    t.typed("Search guides, devices and the help", "reset");
    t.until("Reset the EX-5");
    assert_eq!(t.calls("docs", "support_search"), [json!({ "text": "reset", "limit": 60 })], "asked once, when the typing is over");
    assert!(t.reads("Known Issue, Mar 4, 2026") && t.sees("Lamp 5 Data Sheet") && t.sees("Lamp patch"), "{:?}", t.names());
    // Only there. The keyboard goes through these rows too.
    t.click("Support page (2)");
    assert!(!t.sees("Lamp 5 Data Sheet") && t.sees("Reset the EX-5"), "{:?}", t.names());
    t.click("Search guides, devices and the help");
    t.key(Key::ArrowDown);
    t.key(Key::ArrowDown);
    t.key(Key::Enter);
    assert_eq!(t.ids("open").last().unwrap(), "link/tech.control4.com/s/detail/a0B000000000001AAA");
    t.click("Reset the EX-5");
    assert_eq!(t.ids("open").last().unwrap(), "link/tech.control4.com/s/article/Reset-the-EX-5");
}

#[test]
fn a_device_shows_what_the_support_page_has() {
    let mut t = T::with(signed_in);
    t.click("Lamp 5");
    t.until("Example Lamp EX-5 driver");
    assert!(t.sees("From the support page"));
    assert_eq!(t.calls("docs", "support_for_device").last().unwrap()["id"], 31);
    t.click("Example Lamp EX-5 driver");
    assert_eq!(t.ids("open").last().unwrap(), "link/tech.control4.com/s/article/Example-Lamp-EX-5");
}

#[test]
fn signed_out_one_button_leads_to_the_sign_in_of_the_program() {
    let mut t = T::with(|r| r.on("docs", "support_status", |_| Ok(json!({ "signed_in": false, "user": null, "why": null }))).on("docs", "open", |_| Err(AreaError::new(403, "sign_in", "Sign in with your dealer account to read it here."))));
    t.click("Lamp 5");
    t.until("From the support page");
    assert!(t.reads("Sign in with your dealer account to see"), "{:?}", t.names());
    t.click("Sign in with the dealer account");
    assert_eq!(t.world().sent.iter().filter(|m| matches!(m, Msg::Run(c) if c == "shell.remote")).count(), 1);
    assert!(t.calls("docs", "support_for_device").is_empty() && t.calls("docs", "support_search").is_empty());
    // An article that somebody was sent to.
    t.send(Msg::Other { to: "docs", what: "open", data: json!({ "link": "https://tech.control4.com/s/article/Example" }) });
    t.until("Sign in to read this");
    assert!(t.sees("Sign in with the dealer account") && !t.sees("Open in the browser"), "{:?}", t.names());
}

#[test]
fn the_documentation_tab_has_them_too() {
    let mut t = T::of(Module::new().area(Tab { id: 31, ..Default::default() }), signed_in);
    t.until("Lamp driver");
    t.click("From the support page");
    t.click("Example Lamp EX-5 driver");
    assert_eq!(t.ids("open").last().unwrap(), "link/tech.control4.com/s/article/Example-Lamp-EX-5");
    assert!(t.sees("Example Lamp EX-5 driver"), "{:?}", t.names());
}

/// In the smallest window that is looked after everything with a name is whole.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let f = Files::new();
    let mut t = Bench::sized(ui_docs::module(), answers(&f), area::testing::SMALL.0, area::testing::SMALL.1);
    t.settle();
    let cut = t.cut_anywhere(&[&[]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
