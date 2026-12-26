//! Announcements: a sound in rooms, and words and a picture on screens. The second tab has the sounds and
//! pictures themselves, which are files on the controller.
use crate::parts::{aside, Edit, Side, Want, Words, choice, chosen, copy, delete, helped, keys, options, value_of, whole};
use crate::work::{Plan, Then, Work, b, i, list, ms, s, secs};
use area::{Cx, Msg, Value, json};
use egui::Ui;
use kit::pickers::Item;
use kit::props::Kind;
use kit::{Column, Files, Icon, Prop, Table, controls, menu, pane, states, tabs};

const FILES: &[&str] = &["wav", "mp3", "aac", "m4a", "flac", "ogg", "wma", "aif", "aiff", "jpg", "png", "bmp", "gif"];
const CLOSE: &[(&str, &str)] = &[("5000", "5 seconds"), ("10000", "10 seconds"), ("15000", "15 seconds"), ("20000", "20 seconds"), ("25000", "25 seconds"), ("30000", "30 seconds"), ("60000", "1 minute"), ("300000", "5 minutes"), ("600000", "10 minutes")];
const TIMES: &str = "Target Time, Force Play After, Do Not Play After";
/// What the choice of sounds holds for a sound from the internet.
const STREAM: &str = "\u{1}stream";
/// The choice that asks for a file of this computer.
const NEW: &str = "\u{1}new";
const SOUNDS: usize = 9;
#[derive(Default)]
pub struct Announcements { side: Side, /** The three times are shown, also when they are 0. */ times: bool, tab: usize, files: Table, pick: Option<Files<Option<(i64, &'static str)>>>, /** The announcement that gets a web address, before it has one. */ web: Option<i64> }

impl Announcements {
    /// Somebody comes from a line that plays it.
    pub fn go(&mut self, id: i64) { (self.tab, self.side.made) = (0, Some(id)) }
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        if let Some(v) = work.take(Then::ShowRow) { self.side.made = Some(i(&v, "id")) }
        tabs(ui, "announcements", &mut self.tab, &[(0, "Announcements"), (1, "Sounds and pictures")]);
        let files = cx.ops.read::<Value>("agents", "announcement_files", json!({}));
        self.taken(cx, work, files.value.as_deref().unwrap_or(&Value::Null));
        if self.tab == 1 { if let Some(f) = files.show(ui, cx.ops, "Reading the sounds and pictures...") { self.library(ui, work, &f) } return }
        let Some(all) = cx.ops.read::<Value>("agents", "announcements", json!({})).show(ui, cx.ops, "Reading the announcements...") else { return };
        let rows = list(&all, "announcements");
        let [left, main] = Side::panes(ui, "agents.announcements");
        let w = Words { icon: Icon::Announcement, one: "announcement", second: "", copies: true, own: &[] };
        let mut want = pane(ui, left, |ui| self.side.left(ui, cx, &w, agent, rows, |_| "".into(), |_| true));
        pane(ui, main, |ui| match self.side.one(rows) {
            None => states::empty(ui, Icon::Announcement, "No announcements yet", "An announcement plays a sound in the rooms you choose, and shows words or a picture on screens. Buttons and scripts can start it."),
            Some(a) => { let w = self.side.title(ui, cx, agent, a); if w != Want::Nothing { want = w } self.form(ui, cx, work, &all, a, files.value.as_deref().unwrap_or(&Value::Null)) }
        });
        match want {
            Want::Add => work.name("Add an announcement", "", "Add", "name", Plan::new("announcement_save", json!({}), "Added {}").then(Then::ShowRow)),
            Want::Copy(id) => copy(work, rows, id, "announcement_save", json!({}), 100),
            Want::Delete(id) => if let Some(a) = rows.iter().find(|a| i(a, "id") == id) { delete(work, agent, a, "The announcement is lost. Its sound and picture stay on the controller.", "announcement_remove", json!({ "id": id })) },
            Want::Nothing => {}
        }
    }

    fn form(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, a: &Value, files: &Value) {
        let (id, name) = (i(a, "id"), s(a, "name"));
        let save = |k: &str, v: Value| { let mut p = json!({ "id": id }); p[k] = v; Plan::new("announcement_save", p, format!("{name} saved")) };
        let shows = !s(a, "text").is_empty() || !s(a, "picture").is_empty() || !a["variable_id"].is_null();
        let sounds = !s(a, "sound").is_empty();
        // The rooms that nothing can be heard in, as "Add a room" marks them.
        let deaf = |r: &Value| list(all, "rooms").iter().any(|x| i(x, "id") == i(r, "id") && x["sound"] == false);
        let mute = sounds && list(a, "speakers").is_empty() && !list(a, "rooms").is_empty() && list(a, "rooms").iter().all(deaf);
        // Always there and always one line, so the form under it stands still while it is filled in.
        let state = if !sounds && !shows { "Does nothing yet: pick a sound or write a text" } else if sounds && list(a, "rooms").is_empty() && list(a, "speakers").is_empty() { "Has a sound, but nowhere to play it" } else if mute { "Has a sound, but its rooms have none: give a room its speakers in Connections, or add another room" } else if shows && list(a, "screens").is_empty() { "Has something to show, but no screen to show it on" } else { "Ready" };
        controls::toolbar(ui, |ui| {
            if controls::button_with(ui, Icon::Play, "Play now", controls::Tone::Normal, sounds || shows, "It has no sound and nothing to show yet").on_hover_text("Plays in the real rooms now").clicked() { work.go(cx, Plan::new("announcement_run", json!({ "id": id }), format!("{name} started"))) }
            aside(ui, state);
            if mute && controls::link(ui, "Open Connections").clicked() { cx.publish(Msg::Show("connections")) }
            if work.busy("announcement_save") || work.busy("announcement_file_add") { states::busy(ui) }
        });
        let web = b(a, "stream") || self.web == Some(id);
        let kept = |kind: &str, none: &str, now: &str| {
            let mut o = vec![(String::new(), none.to_string())];
            o.extend(list(files, "files").iter().filter(|f| s(f, "kind") == kind).map(|f| (s(f, "name").to_string(), s(f, "name").to_string())));
            if !now.is_empty() && !o.iter().any(|x| x.0 == now) { o.push((now.into(), if files.is_null() { now.to_string() } else { format!("{now} (not on the controller)") })) }
            o
        };
        let mut choices = kept("sound", "No sound", if web { "" } else { s(a, "sound") });
        choices.extend([(NEW.to_string(), "Add a file from this computer...".to_string()), (STREAM.into(), "Stream from a web address".into())]);
        let mut pictures = kept("picture", "No image", s(a, "picture"));
        pictures.push((NEW.into(), "Add a file from this computer...".into()));
        let vars = cx.ops.read::<Value>("agents", "variables", json!({})).value;
        let vars = std::iter::once(("0".to_string(), "No variable".to_string())).chain(vars.iter().flat_map(|v| list(v, "variables")).map(|v| (i(v, "variable_id").to_string(), s(v, "name").to_string())));
        let time = Kind::Number { min: Some(0.0), max: Some(100.0), whole: false };
        let close = i(a, "close_after_ms").to_string();
        let mut close_kind = CLOSE.iter().map(|(v, t)| (v.to_string(), t.to_string())).collect::<Vec<_>>();
        if !close_kind.iter().any(|c| c.0 == close) { close_kind.insert(0, (close.clone(), format!("{} seconds", secs(i(a, "close_after_ms"))))) }
        let mut hear = vec![Prop::new("sound", "Audio File", if web { STREAM } else { s(a, "sound") }, options(choices))];
        if web { hear.push(helped(Prop::new("address", "Web address", if b(a, "stream") { s(a, "sound") } else { "" }, Kind::Text), "Of a sound or a radio stream, starting with http")) }
        hear.extend([
            helped(Prop::new("start_delay_ms", "Start Delay", secs(i(a, "start_delay_ms")), time.clone()).unit("s"), "The rooms switch over in this time. Too short cuts off the beginning"),
            Prop::new("stop_delay_ms", "Stop Delay", secs(i(a, "stop_delay_ms")), time.clone()).unit("s"),
        ]);
        let see = vec![
            Prop::new("text", "Text", s(a, "text"), Kind::Text),
            helped(Prop::new("variable_id", "Value of", i(a, "variable_id").to_string(), options(vars)), "The screens show what is in this variable at that moment, in the place of the text"),
            Prop::new("picture", "Image", s(a, "picture"), options(pictures)),
            Prop::new("picture_delay_ms", "Delay", secs(i(a, "picture_delay_ms")), time).unit("s"),
            Prop::new("close_after_ms", "Close After", close, options(close_kind)),
            Prop::new("ok_button", "Show OK Button", b(a, "ok_button").to_string(), Kind::Bool),
        ];
        let turn = vec![helped(Prop::new("priority", "Priority", i(a, "priority").to_string(), choice(&[("0", "Information"), ("1", "Warning"), ("2", "Critical")])), "One plays after the other. The one with the highest priority is next, but it does not break off the one that plays")];
        let times: Vec<Prop> = [("target_time_s", "Target Time"), ("force_after_s", "Force Play After"), ("not_after_s", "Do Not Play After")].into_iter().map(|(k, t)| Prop::new(k, t, i(a, k).to_string(), whole(0, 86_400)).unit("s")).collect();
        let set = times.iter().any(|p| p.value != "0");
        let rooms: Vec<Item> = list(all, "rooms").iter().map(|r| Item::new(i(r, "id"), s(r, "name"), if r["sound"] == false { "no sound" } else { "" }, Icon::Room)).collect();
        let screen = |tv: bool| list(all, "screens").iter().filter(|x| tv || !b(x, "tv")).map(|x| Item::new(i(x, "id"), s(x, "name"), s(x, "room"), if b(x, "tv") { Icon::Tv } else { Icon::Touchscreen })).collect::<Vec<_>>();
        kit::scroll(ui, "announcement", |ui| controls::padded(ui, |ui| {
            let grid = &mut self.side.grid;
            let mut list_of = |ui: &mut Ui, key: &str, title: &str, icon: Icon, loud: bool, more: Vec<Item>, add: &str, none: &str| if let Some(e) = chosen(ui, title, icon, list(a, key), loud, &more, add, none) { work.go(cx, save(key, edited(list(a, key), &e, loud))) };
            let mut c = grid.show(ui, "name", &[Prop::new("name", "Name", name, Kind::Text)]);
            ui.add_space(12.0);
            controls::heading(ui, "Announcement Audio");
            c = c.or(grid.show(ui, "hear", &hear));
            list_of(ui, "rooms", "Selected Rooms", Icon::Speaker, true, rooms, "Add a room", "This project has no rooms.");
            list_of(ui, "speakers", "Selected Touch Screens", Icon::Touchscreen, true, screen(false), "Add a touch screen", "No touch screen of this project can do that.");
            ui.add_space(12.0);
            controls::heading(ui, "Announcement Popup");
            c = c.or(grid.show(ui, "see", &see));
            list_of(ui, "screens", "Navigators", Icon::Touchscreen, false, screen(true), "Add a screen", "This project has no touch screen, and no controller that shows on a TV.");
            if b(all, "priority") {
                ui.add_space(12.0);
                controls::heading(ui, "Announcement Settings");
                c = c.or(grid.show(ui, "turn", &turn));
                // Nobody has shown what the three do, so they stand closed until one of them is used.
                let open = self.times || set;
                if set { controls::hint(ui, TIMES); } else if controls::button_with(ui, if open { Icon::Collapse } else { Icon::Right }, TIMES, controls::Tone::Quiet, true, "").clicked() { self.times = !self.times }
                if open { c = c.or(grid.show(ui, "times", &times)) }
            }
            self.side.does(ui, cx, a, &[(0, "Executes"), (50_000, "Completes")], "No script plays this yet.");
            if let Some(c) = c {
                match c.key.as_str() {
                    k @ ("sound" | "picture") if c.value == NEW => { let (k, title, words, kinds) = if k == "sound" { ("sound", "Add a sound", "Sounds", &FILES[..SOUNDS]) } else { ("picture", "Add a picture", "Pictures", &FILES[SOUNDS..]) }; self.pick = Some(Files::open(title, "Add", Some((id, k))).kind(words, kinds)) }
                    "sound" if c.value == STREAM => self.web = Some(id),
                    "sound" => { self.web = None; if c.value != s(a, "sound") || b(a, "stream") { work.go(cx, save("sound", json!(c.value))) } }
                    "address" => if c.value.starts_with("http") { self.web = None; work.go(cx, save("sound", json!(c.value))) } else { crate::parts::wrong(cx.ctx, "A web address starts with http.") },
                    k if k.ends_with("_ms") && k != "close_after_ms" => work.go(cx, save(k, json!(ms(&c.value)))),
                    k @ ("close_after_ms" | "variable_id" | "priority") => work.go(cx, save(k, json!(c.value.parse::<i64>().unwrap_or(0)))),
                    k => { let all: Vec<Prop> = hear.into_iter().chain(see).chain(turn).chain(times).collect(); work.go(cx, save(k, value_of(&all, &c))) }
                }
            }
        }));
    }

    // ---------------------------------------------------------------- the files
    fn library(&mut self, ui: &mut Ui, work: &mut Work, all: &Value) {
        const COLS: &[Column] = &[Column::new("name", "File", 260.0).grow(), Column::new("kind", "Kind", 90.0), Column::new("used_by", "Announcements", 300.0)];
        let rows = list(all, "files");
        let one = self.files.one().and_then(|n| rows.get(n as usize));
        let mut gone = false;
        controls::toolbar(ui, |ui| {
            if controls::primary(ui, Icon::Add, "Add a sound or picture").clicked() { self.pick = Some(Files::open("Add a sound or picture", "Add", None).kind("Sounds and pictures", FILES)) }
            controls::search(ui, &mut self.files.filter, "Find a file", 220.0);
            gone = controls::button_with(ui, Icon::Delete, "Delete", controls::Tone::Quiet, one.is_some(), "Select a file first").clicked();
            if work.busy("announcement_file_add") { states::busy(ui); controls::hint(ui, "Copying to the controller..."); }
        });
        if rows.is_empty() { states::empty(ui, Icon::Music, "No sounds or pictures yet", "Files that you add here are copied to the controller. Announcements choose from them.") } else {
            let used = |f: &Value| list(f, "used_by").iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
            let out = self.files.view(COLS, rows.len(), |r| r as i64).single().empty("No file fits.").icon(|r| (match s(&rows[r], "kind") { "sound" => Icon::Music, "picture" => Icon::Image, _ => Icon::File }, None))
                .text(|r, c| match c { 0 => s(&rows[r], "name").into(), 1 => match s(&rows[r], "kind") { "sound" => "Sound", "picture" => "Picture", _ => "Other" }.into(), _ => used(&rows[r]).into() }).show(ui);
            gone |= keys(ui, out.focused) && ui.input(|k| k.key_pressed(egui::Key::Delete));
            out.menu(|ui, _| gone |= menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked());
            if gone && let Some(f) = one {
                let (n, used) = (s(f, "name"), used(f));
                let text = if used.is_empty() { "It is deleted on the controller. No announcement uses it. This cannot be undone.".to_string() } else { format!("It is deleted on the controller, and these announcements lose it: {used}. This cannot be undone.") };
                work.sure(format!("Delete {n}?"), text, "Delete", Plan::new("announcement_file_remove", json!({ "name": n }), format!("Deleted {n}")));
            }
        }
    }
    /// The file that was picked goes to the controller, and then into the announcement it was picked for.
    fn taken(&mut self, cx: &mut Cx, work: &mut Work, all: &Value) {
        if let Some((of, paths)) = Files::show(&mut self.pick, cx.ctx) {
            let path = paths[0].to_string_lossy().into_owned();
            let n = paths[0].file_name().unwrap_or_default().to_string_lossy().into_owned();
            let p = |replace: bool| Plan::new("announcement_file_add", json!({ "path": path, "replace": replace }), format!("{n} is on the controller"));
            let p = |replace: bool| match of { Some((id, k)) => { let mut a = json!({ "id": id }); a[k] = json!(n); p(replace).and_then(Plan::new("announcement_save", a, format!("The announcement has {n} now"))) } None => p(replace) };
            if list(all, "files").iter().any(|f| s(f, "name").eq_ignore_ascii_case(&n)) { work.sure(format!("Replace {n}?"), "A file with this name is on the controller already. Announcements that use it take the new one.", "Replace", p(true)) } else { work.go(cx, p(false)) }
        }
    }
}
/// The list after one edit, the way the ops take it.
fn edited(now: &[Value], e: &Edit, loud: bool) -> Value {
    let one = |id: i64, v: Option<i64>| if loud { json!({ "id": id, "volume": v }) } else { json!(id) };
    let mut out: Vec<Value> = now.iter().filter(|r| *e != Edit::Remove(i(r, "id"))).map(|r| { let id = i(r, "id"); one(id, match e { Edit::Volume(x, v) if *x == id => *v, _ => r["volume"].as_i64() }) }).collect();
    if let Edit::Add(id) = e { out.push(one(*id, None)) }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rooms_and_screens_go_out_whole() {
        let now = [json!({ "id": 15, "name": "Kitchen", "volume": 30 }), json!({ "id": 17, "name": "Den", "volume": null })];
        assert_eq!(edited(&now, &Edit::Volume(17, Some(55)), true), json!([{ "id": 15, "volume": 30 }, { "id": 17, "volume": 55 }]));
        assert_eq!(edited(&now, &Edit::Remove(15), true), json!([{ "id": 17, "volume": null }]));
        assert_eq!(edited(&now, &Edit::Add(20), false), json!([15, 17, 20]));
    }
}
