//! The undo list of the window on a stand-in controller: a step made in one project never does anything in another one.
#[path = "../../../../crates/c4-ctx/tests/house/mod.rs"]
mod house;
use area::{Call, Live, Ops, Step, Undo, Value, json};
use house::{Bench, House};
use std::time::Duration;

struct Window { b: Bench, ops: Ops, undo: Undo }
impl Window {
    fn new() -> Window {
        let b = Bench::new(House::new());
        let ops = Ops::live(Live { ctx: b.ctx.clone(), sets: vec![area::op_set!(c4_area_system)] }, false);
        Window { b, ops, undo: Undo::default() }
    }
    fn frames<T>(&mut self, mut end: impl FnMut(&mut Window) -> Option<T>) -> T {
        for _ in 0..4000 { if let Some(t) = end(self) { return t } std::thread::sleep(Duration::from_millis(3)) }
        panic!("it does not end")
    }
    /// A click: the op, and its step as the screens keep it.
    fn does(&mut self, op: &str, args: Value) {
        let mut job = self.ops.run("system", op, args.clone());
        let v = self.frames(|w| { w.undo.poll(&w.ops); job.take() }).unwrap();
        let back = v["undo"].as_array().unwrap().iter().map(|c| Call::new("system", c["op"].as_str().unwrap(), c["args"].clone())).collect();
        self.undo.push(Step { title: format!("{op} {}", args["id"]), back, again: vec![Call::new("system", op, args)] });
    }
    fn step(&mut self, undo: bool) -> Result<String, String> {
        if undo { self.undo.undo(&self.ops) } else { self.undo.redo(&self.ops) }
        if !self.undo.busy() { return Err("nothing".into()) }
        self.frames(|w| w.undo.poll(&w.ops))
    }
    fn settle(&mut self) { for _ in 0..100 { assert!(self.undo.poll(&self.ops).is_none()); std::thread::sleep(Duration::from_millis(3)) } }
    fn left(&self) -> (usize, usize) { let t = self.undo.titles(); (t.0.len(), t.1.len()) }
    fn three(&mut self) {
        self.does("rename", json!({ "id": 10, "name": "Galley" }));
        self.does("rename", json!({ "id": 41, "name": "Night Lamp" }));
        self.does("remove", json!({ "id": 43, "keep_copy": false }));
    }
}
fn other() -> House {
    let mut h = House::bare("Example");
    for (id, parent, ty, name, file) in [(10, 4, 8, "Bedroom", "roomdevice.c4i"), (11, 4, 8, "Bath", "roomdevice.c4i"), (40, 11, 6, "fan.c4i", "fan.c4i"), (41, 40, 7, "Fan", "fan_proxy.c4i"), (43, 11, 7, "Shade", "blind.c4i")] { h.put(id, parent, ty, name, file) }
    h
}

#[test]
fn every_step_goes_back_and_forth_as_long_as_the_project_is_the_same() {
    let mut w = Window::new();
    let was = w.b.whole();
    w.three();
    let done = w.b.whole();
    for _ in 0..2 {
        for _ in 0..3 { w.step(true).unwrap(); }
        assert_eq!(house::differs(&was, &w.b.whole()), [""; 0]);
        for _ in 0..3 { w.step(false).unwrap(); }
        assert_eq!(house::differs(&done, &w.b.whole()), [""; 0]);
    }
}
#[test]
fn nothing_happens_in_a_project_that_came_behind_our_back() {
    for undone in 0..=3 {
        let mut w = Window::new();
        w.three();
        for _ in 0..undone { w.step(true).unwrap(); }
        // The window reads what the things of a step are right after it was made, in its next frames.
        w.settle();
        w.b.house.lock().unwrap().becomes(other());
        let was = w.b.whole();
        let e = w.step(undone < 3).unwrap_err();
        assert!(e.contains("nothing was changed") && e.contains("Another project"), "{e}");
        for undo in [true, true, true, false, false] { assert!(w.step(undo).is_err()); }
        assert_eq!((w.left(), w.b.whole()), ((0, 0), was), "{undone}");
    }
}
/// Put there by this program: the list is empty at once, in the window as in the session.
#[test]
fn the_list_is_empty_when_the_project_is_replaced_here() {
    let mut w = Window::new();
    w.three();
    w.step(true).unwrap();
    let ctx = w.b.ctx.clone();
    let mut sent = w.ops.spawn(async move { ctx.director().await.unwrap().restore_project(&other().file(), true).await.is_ok() });
    assert!(w.frames(|_| sent.take()));
    let was = w.b.whole();
    assert!(w.step(true).is_err() && w.step(false).is_err());
    assert_eq!((w.left(), w.b.whole()), ((0, 0), was));
}
/// #149: a driver that is still starting says nothing yet. What the page shows of its device comes by itself, without another
/// click: the page only asks its own read from frame to frame, as every page does.
#[test]
fn the_page_shows_what_a_slow_driver_says_later() {
    let b = Bench::new(House { tells: true, ..House::new() });
    let ops = Ops::live(Live { ctx: b.ctx.clone(), sets: vec![area::op_set!(c4_area_system), area::op_set!(c4_area_programming)] }, false);
    let mut w = Window { b, ops, undo: Undo::default() };
    let shows = |w: &Window, op: &str, id: i64| w.ops.read::<Value>("programming", op, json!({ "id": id })).value.map(|v| v.to_string());
    w.frames(|w| shows(w, "events", 41));
    let mut job = w.ops.run("system", "add_device", json!({ "parent": 11, "driver": "lamp.c4i", "name": "Slow" }));
    let id = w.frames(|_| job.take()).unwrap()["id"].as_i64().unwrap();
    let first = w.frames(|w| shows(w, "events", id).filter(|_| shows(w, "actions", id).is_some()));
    assert!(!first.contains("Glowed"), "{first}");
    // Whatever the new device itself made the window read again is over.
    for _ in 0..200 { shows(&w, "events", id); shows(&w, "actions", id); std::thread::sleep(Duration::from_millis(3)) }
    w.b.house.lock().unwrap().declares.push((id, "<control>light_v2</control><events><event><id>7</id><name>Glowed</name><description>NAME glowed</description></event></events><actions><action><name>Blink Now</name><command>BLINK</command></action></actions>".into()));
    w.frames(|w| { shows(w, "actions", id); shows(w, "events", id).filter(|t| t.contains("Glowed")) });
    // And then it is quiet: the page is not read again. Only the part of the device that never says anything is asked a few
    // times more, on its own.
    for _ in 0..300 { shows(&w, "events", id); std::thread::sleep(Duration::from_millis(3)) }
    w.b.house.lock().unwrap().calls.clear();
    for _ in 0..1500 { shows(&w, "events", id); shows(&w, "actions", id); std::thread::sleep(Duration::from_millis(3)) }
    let calls = std::mem::take(&mut w.b.house.lock().unwrap().calls);
    assert!(calls.len() <= 4 && calls.iter().all(|c| c == "GetMultipleItems"), "{calls:?}");
}
