//! A whole project onto a controller in one go, and asking the controller itself what really arrived.

use crate::{drivers::txt, writer::{agents::{ANNOUNCE, BUTTONS, EMAIL, MACROS, MUSIC, PUSH, TIMER, WAKE}, Given, Setting, Written, LIGHTING}};
use c4_ctx::{c4_core::xml::Element, json, AreaError, AreaResult, Args, Ctx, Value};
use std::{collections::{BTreeMap, HashMap, HashSet}, io::Write, path::Path, sync::{Mutex, OnceLock}, time::Duration};

/// How many names of things that are wrong an answer holds.
const SHOW: usize = 12;

type Files = Vec<(String, Vec<u8>)>;

/// The project and its driver files in one file, the way Composer keeps a project (.c4p).
pub fn c4p(project: &str, drivers: &Files) -> std::io::Result<Vec<u8>> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let how = zip::write::SimpleFileOptions::default();
    z.start_file("project.xml", how)?;
    z.write_all(project.as_bytes())?;
    // Composer looks for the folder itself, not only for files in it.
    z.add_directory("drivers/", how)?;
    for (name, bytes) in drivers {
        z.start_file(format!("drivers/{name}"), how)?;
        z.write_all(bytes)?;
    }
    Ok(z.finish()?.into_inner())
}

/// Only its owner can read it: a project holds the names and addresses of a house.
pub fn write_private(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = to.parent() { std::fs::create_dir_all(dir)? }
    let part = to.with_extension("part");
    std::fs::write(&part, bytes)?;
    #[cfg(unix)]
    std::fs::set_permissions(&part, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    std::fs::rename(&part, to)
}

/// The load that runs, or the last one there was.
#[derive(Clone, Default)]
struct Run { id: u64, state: &'static str, house: String, stage: &'static str, done: usize, total: usize, result: Value, error: Option<String> }
fn run() -> &'static Mutex<Run> {
    static CELL: OnceLock<Mutex<Run>> = OnceLock::new();
    CELL.get_or_init(Default::default)
}
const SETTINGS: &str = "Giving the drivers their settings";
const OWNER: &str = "Putting the owner, the dealer and the notes back";
const LABELS: &str = "Leaving the drawings and labels on the controller";
const PROPERTIES: &str = "Giving the drivers their properties";
const ASKING: &str = "Asking the controller whether everything arrived";

/// How far it is: while the project itself is loaded, what the backups say about it.
pub async fn status(ctx: &Ctx) -> AreaResult {
    let r = run().lock().unwrap().clone();
    let mut v = json!({ "id": r.id, "state": if r.state.is_empty() { "idle" } else { r.state }, "house": r.house, "stage": r.stage, "done": r.done, "total": r.total, "result": r.result, "error": r.error });
    if r.state == "running" && r.stage.is_empty() {
        let s = c4_area_tools::dispatch("backup_status", json!({}), ctx).await?;
        if s["state"] == "running" { for k in ["stage", "done", "total"] { v[k] = s[k].clone() } } else { v["stage"] = "Getting ready".into() }
    }
    Ok(v)
}

/// Loads it as a job of its own: it is finished even when nobody waits for the answer any more, see [`status`].
/// `plan`: the name it is kept under, and the plan itself, when it is one that is kept here: then it is written down that it was loaded.
/// `info`: the Information tabs of the project that is there now, to put back. `aside`: what was filled in, and what was left out of the
/// project before it went. It is in the answer that [`status`] gives too: most people and programs only see that one.
pub async fn start(ctx: &Ctx, house: String, file: std::path::PathBuf, w: Written, plan: Option<(String, Value)>, info: Option<Element>, aside: Aside) -> AreaResult {
    {
        let mut r = run().lock().unwrap();
        if r.state == "running" { return Err(AreaError::conflict(format!("{} is still being loaded.", r.house))) }
        *r = Run { id: r.id + 1, state: "running", house, ..Run::default() };
    }
    let (ctx, notes, xml, whole) = (ctx.clone(), ctx.clone(), w.xml.clone(), plan.clone());
    let controller = ctx.status()["director"]["uuid"].clone();
    let work = tokio::spawn(async move {
        let _work = c4_ctx::work::begin("a project is on its way to the controller");
        // On its own once more: also what breaks off is an end.
        let r = tokio::spawn(async move { load(&ctx, &file, &w, info, whole.as_ref(), aside).await }).await.unwrap_or_else(|e| Err(AreaError::internal(e.to_string())));
        let r = r.map(|mut v| {
            let extra = v.as_object_mut().and_then(|o| o.remove("extra")).unwrap_or_default();
            if let Some((name, plan)) = plan {
                let project = Element::parse(&xml).ok().and_then(|e| e.find_text("systemitems/item/name").map(str::to_string)).unwrap_or_default();
                let at = chrono::Local::now();
                let note = json!({ "at": at.timestamp_millis(), "when": at.format("%b %-d, %H:%M").to_string(), "project": project, "controller": controller, "plan": plan, "kept_as": v["kept_as"], "right": v["right"], "added": extra,
                    "properties": v["properties"], "settings_refused": v["settings_refused"], "not_put_on_the_controller": v["not_put_on_the_controller"] });
                if let Err(e) = crate::keep::Shelf::new(&notes).and_then(|s| s.note(crate::keep::LOADED, &name, &note)) { v["note"] = json!(format!("It is loaded, but that could not be written down: {}", e.message)) }
            }
            v
        });
        let mut now = run().lock().unwrap();
        now.stage = "";
        match &r { Ok(v) => { now.state = "done"; now.result = v.clone() } Err(e) => { now.state = "failed"; now.error = Some(e.message.clone()) } }
        r
    });
    work.await.map_err(|e| AreaError::internal(e.to_string()))?
}

/// Replaces everything on the controller. What was there is saved first, every driver file that is missing is
/// installed first (what the controller has in another version stays, unless ours is a newer driver), and the settings of
/// the drivers are given last.
async fn load(ctx: &Ctx, file: &Path, w: &Written, info: Option<Element>, plan: Option<&(String, Value)>, aside: Aside) -> AreaResult {
    let area = |op: &'static str, args: Value| c4_area_tools::dispatch(op, args, ctx);
    let opened = area("backup_open", json!({ "path": file.to_string_lossy(), "from_library": true })).await?;
    let name = opened["name"].as_str().ok_or_else(|| AreaError::internal("The project could not be put with the backups."))?.to_string();
    area("restore_start", json!({ "name": name, "confirm": true })).await?;
    let job = loop {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let s = area("backup_status", json!({})).await?;
        if s["state"] != "running" { break s }
    };
    if job["state"] != "done" { return Err(AreaError::new(502, "load", job["error"].as_str().unwrap_or("The project was not loaded.")).with_detail(job)) }
    run().lock().unwrap().stage = SETTINGS;
    let refused = settings(ctx, &w.settings).await;
    // From here on the project is there: what does not come along is said, and is no failed load.
    let mut beside = json!({});
    if let Some(info) = info {
        run().lock().unwrap().stage = OWNER;
        beside["information"] = match c4_area_system::set_project_info(ctx, &info).await {
            Ok(back) if told(&back) == told(&info) => json!({ "kept": true }),
            Ok(_) => json!({ "kept": false, "why": "The controller took the owner and dealer information, and shows something else now." }),
            Err(e) => json!({ "kept": false, "why": e.message }),
        };
    }
    if let Some((name, plan)) = plan {
        run().lock().unwrap().stage = LABELS;
        beside["labels"] = match crate::extras::push_extras(ctx, plan, name).await { Ok(v) => json!({ "kept": v["confirmed"], "skipped": v["drawings"]["skipped"], "reach": v["drawings"]["reach"], "overflow": v["overflow"] }), Err(e) => json!({ "kept": false, "why": e.message }) };
    }
    run().lock().unwrap().stage = ASKING;
    let mut now = compare(ctx, &w.xml, &w.meant).await?;
    let given = properties(ctx, w).await;
    let whole = given_rows(&mut now["compare"], &given, &aside.left_out);
    Ok(json!({ "loaded": true, "right": now["right"].as_bool() == Some(true) && refused.is_empty() && whole, "filled": aside.filled, "not_put_on_the_controller": aside.left_out, "properties": given, "settings_refused": refused, "compare": now["compare"], "left_to_do_in_the_house": w.left(), "was_there": job["folder"], "log": job["log"], "kept_as": name, "extra": now["extra"], "beside": beside }))
}

/// Everything somebody typed on the Information tabs: the tab, the entry, the words. Our own block is none of it.
fn told(info: &Element) -> Vec<(String, String, String)> {
    let name = |e: &Element| e.attr("name").unwrap_or("").to_string();
    let mut v: Vec<_> = info.find_all("tab").into_iter().flat_map(|t| t.find_all("entry").into_iter().map(move |e| (name(t), name(e), e.text.trim().to_string()))).filter(|x| !x.2.is_empty() && x.0 != crate::extras::TAB).collect();
    v.sort();
    v
}
/// What loading a plan would take away and this program puts back: the tabs with words on them, by name.
pub fn information(info: &Element) -> Vec<String> {
    let mut v: Vec<String> = told(info).into_iter().map(|x| x.0).collect();
    v.dedup();
    v
}

/// Settings of drivers cannot be written into the file with certainty: they are given, and read back.
async fn settings(ctx: &Ctx, all: &[Setting]) -> Vec<Value> {
    let mut bad = vec![];
    for s in all {
        let args = json!({ "id": s.item, "name": s.name, "value": s.value });
        if let Err(e) = c4_area_drivers::dispatch("set_property", args, ctx).await { bad.push(json!({ "device": s.device, "setting": s.name, "value": s.value, "why": e.message })) }
    }
    bad
}

/// What a controller has by itself: the driver Manage Music, and Digital Media.
const MANAGE_MUSIC: &str = "AddMusic.c4z";
const DIGITAL_MEDIA: &str = "control4_digitalaudio.c4i";
/// The properties of the plan, given to their drivers the way a person gives them: by name, each checked against the driver and read
/// back. The project is there and was asked for before. One that is refused is named, and stops nothing. Its value is not in the answer.
async fn properties(ctx: &Ctx, w: &Written) -> Value {
    let mut refused: Vec<(String, String, String)> = w.not_given.clone();
    let (mut already, mut done, mut again): (usize, Vec<&Given>, Vec<&Given>) = (0, vec![], vec![]);
    let told = |g: &Given, why: &str| (g.device.clone(), g.name.clone(), why.to_string());
    if !w.given.is_empty() { let mut r = run().lock().unwrap(); (r.stage, r.total) = (PROPERTIES, w.given.len()); }
    let mut late: Vec<&Given> = vec![];
    // A driver starts a moment after its project came: what it did not take the first time is given once more at the end.
    for (turn, all) in [(0, w.given.iter().collect::<Vec<_>>()), (1, vec![])] {
        let all = if turn == 0 { all } else { std::mem::take(&mut again) };
        for of in all.chunk_by(|a, b| a.item == b.item) {
            let one = there(ctx, of[0]).await;
            for g in of {
                match &one {
                    Err(why) => refused.push(told(g, why)),
                    Ok(props) => match props.iter().find(|p| p["name"] == g.name.as_str()) {
                        None => refused.push(told(g, "the driver on the controller has no such property")),
                        Some(p) if p["password"] == true || p["hidden"] == true => refused.push(told(g, "the driver on the controller calls it a password")),
                        // The second time: it took it after all, only later.
                        Some(p) if p["value"] == g.value.as_str() => if turn == 0 { already += 1 } else { done.push(g) },
                        // One that is refused costs one look here, and all of them together one longer wait at the end.
                        Some(_) => match c4_area_drivers::project::set_property_looking(ctx, g.item, &g.name, &g.value, if turn == 0 { 1 } else { 0 }).await {
                            Ok(_) => done.push(g),
                            Err(_) if turn == 0 => { again.push(g); continue }
                            Err(e) if e.code == "not_confirmed" => { late.push(g); continue }
                            Err(e) => refused.push(told(g, &e.message)),
                        },
                    },
                }
                run().lock().unwrap().done += 1;
            }
        }
    }
    // What was sent the second time, read back together.
    for look in 0..4 {
        if late.is_empty() { break }
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        for of in std::mem::take(&mut late).chunk_by(|a, b| a.item == b.item) {
            let one = there(ctx, of[0]).await;
            for g in of {
                let now = one.as_ref().ok().and_then(|p| p.iter().find(|p| p["name"] == g.name.as_str())).and_then(|p| p["value"].as_str());
                if now == Some(g.value.as_str()) { done.push(g) } else if look < 3 { late.push(g); continue } else {
                    refused.push(told(g, &match &one { Err(why) => why.clone(), Ok(_) => c4_area_drivers::project::not_taken(&g.name, now.unwrap_or_default()).message }));
                }
                run().lock().unwrap().done += 1;
            }
        }
    }
    // One property can change another, and a driver can take back what it was given.
    let mut other = vec![];
    done.sort_by_key(|g| g.item);
    for of in done.chunk_by(|a, b| a.item == b.item) {
        let one = there(ctx, of[0]).await;
        for g in of { if !one.as_ref().is_ok_and(|p| p.iter().any(|p| p["name"] == g.name.as_str() && p["value"] == g.value.as_str())) { other.push(json!({ "device": g.device, "property": g.name })) } }
    }
    { let mut r = run().lock().unwrap(); (r.stage, r.done, r.total) = (ASKING, 0, 0); }
    json!({ "want": w.given.len() + w.not_given.len(), "given": done.len(), "already": already,
        "refused": refused.into_iter().map(|(device, name, why)| json!({ "device": device, "property": name, "why": why })).collect::<Vec<_>>(), "changed_again": other })
}
/// What was done before a load, for its answer: the place that was filled in, and by device what does not go onto a controller.
#[derive(Default)]
pub struct Aside { pub filled: Vec<Value>, pub left_out: Vec<Value> }

/// The rows of the table for what the drivers were to get: their properties, and the parts a load does not put on. False when one of
/// them is not there, for whatever reason: "right" is only said of a plan that arrived as a whole.
fn given_rows(table: &mut Value, given: &Value, left_out: &[Value]) -> bool {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut t = Table { right: true, ..Table::default() };
    let mut wrong: Vec<String> = ["refused", "changed_again"].iter().flat_map(|k| list(&given[*k])).map(|r| format!("{}: {}", crate::writer::say(&r["device"]), crate::writer::say(&r["property"]))).collect();
    let out = |k: &str| left_out.iter().flat_map(|d| list(&d[k]).into_iter().map(|n| format!("{}: {}", crate::writer::say(&d["device"]), crate::writer::say(&n)))).collect::<Vec<_>>();
    let (props, parts) = (out("properties"), out("parts"));
    let want = given["want"].as_u64().unwrap_or(0) as usize + props.len();
    wrong.extend(props);
    if want > 0 { t.add("properties", want, sorted(wrong.into_iter())) }
    if !parts.is_empty() { t.add("more_parts", parts.len(), sorted(parts.into_iter())) }
    for (k, v) in t.rows { table[k] = v }
    t.right
}
/// Whether the drivers still have what the plan gives them. It only reads, and says no value.
pub async fn compare_given(ctx: &Ctx, w: &Written, v: &mut Value) {
    let mut wrong = vec![];
    for of in w.given.chunk_by(|a, b| a.item == b.item) {
        let one = there(ctx, &of[0]).await;
        for g in of { if !one.as_ref().is_ok_and(|p| p.iter().any(|p| p["name"] == g.name.as_str() && p["value"] == g.value.as_str())) { wrong.push(json!({ "device": g.device, "property": g.name })) } }
    }
    let whole = given_rows(&mut v["compare"], &json!({ "want": w.given.len(), "refused": wrong }), &[]);
    v["right"] = json!(v["right"] == true && whole);
    if !w.not_given.is_empty() { v["not_compared"] = w.not_given.iter().map(|(device, name, why)| json!({ "device": device, "property": name, "why": why })).collect() }
}

/// The properties of this device as they are on the controller now, when it is still the device the plan means.
async fn there(ctx: &Ctx, g: &Given) -> Result<Vec<Value>, String> {
    let v = c4_area_drivers::project::device_now(ctx, g.item).await.map_err(|e| e.message)?;
    if v["name"] != g.called.as_str() || !v["file"].as_str().is_some_and(|f| f.eq_ignore_ascii_case(&g.file)) { return Err("the controller has another device in its place".into()) }
    Ok(v["driver"]["properties"].as_array().cloned().unwrap_or_default())
}

#[derive(Default)]
struct Table { rows: serde_json::Map<String, Value>, right: bool }

impl Table {
    fn add(&mut self, what: &str, want: usize, wrong: Vec<String>) {
        self.right &= wrong.is_empty();
        let more = wrong.len().saturating_sub(SHOW);
        let n = wrong.len();
        self.rows.insert(what.into(), json!({ "want": want, "right": want.saturating_sub(n), "wrong": wrong.into_iter().take(SHOW).collect::<Vec<_>>(), "more": more }));
    }
}

/// What agents hold: the agent, what one of it is called, its element in the project, and the op of the area `agents` that lists them, with its words and the key of the list.
type HeldBy = (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str);
const HELD: [HeldBy; 8] = [
    (TIMER, "Timer", "timer", "timers", "{}", "timers"), (MACROS, "Macro", "macro", "macros", "{}", "macros"), (PUSH, "Message", "template", "messages", r#"{"kind":"push"}"#, "messages"), (EMAIL, "Message", "template", "messages", r#"{"kind":"email"}"#, "messages"),
    (ANNOUNCE, "Announcement", "announcement", "announcements", "{}", "announcements"), (BUTTONS, "Button screen", "screen", "button_screens", "{}", "screens"), (WAKE, "Wake-up", "scene", "wakes", "{}", "wakes"), (MUSIC, "Media scene", "scene", "media_scenes", "{}", "scenes"),
];

/// An attribute or a child: the project file uses one, an answer the other.
fn either<'e>(e: &'e Element, k: &str) -> &'e str { e.attr(k).unwrap_or_else(|| txt(e, k)) }
fn things(e: &Element) -> HashMap<&str, &Element> { e.iter("item").filter(|i| i.child("type").is_some()).map(|i| (txt(i, "id"), i)).collect() }

/// The names of what is on the controller (`now`) and was not there right after loading (`then`), without what the plan has by now.
/// Told apart by number: a name may change.
pub fn lost(now: &[Value], then: &[Value], plan: &Value) -> Vec<Value> {
    let has = |n: &str| crate::writer::list(&plan["devices"]).iter().any(|d| d["name"].as_str().is_some_and(|d| d.eq_ignore_ascii_case(n)));
    let name = |i: &Value| i["name"].as_str().unwrap_or("").to_string();
    let mut v: Vec<Value> = now.iter().filter(|i| !then.iter().any(|t| t["id"] == i["id"]) && !name(i).trim().is_empty() && !has(&name(i))).cloned().collect();
    // A device and its parts have one name, and the device has the lower number.
    v.sort_by_key(|i| (name(i), crate::writer::say(&i["id"]).parse::<i64>().unwrap_or(0)));
    v.dedup_by_key(|i| name(i));
    v
}

/// Where every item of a project stands: its room, and the device it is or is a part of.
#[derive(Default)]
struct Spots<'e> { at: HashMap<&'e str, (&'e str, &'e str, &'e str)> }
impl<'e> Spots<'e> {
    fn of(tree: &'e Element) -> Self { let mut s = Spots::default(); s.walk(tree, "", None); s }
    fn walk(&mut self, e: &'e Element, room: &'e str, device: Option<(&'e str, &'e str)>) {
        for i in e.children.iter() {
            if i.name != "item" { self.walk(i, room, device); continue }
            let (id, name, kind) = (txt(i, "id"), txt(i, "name"), txt(i, "type"));
            let (room, device) = match kind { "8" => (name, None), "6" | "7" => (room, device.or(Some((id, name)))), _ => (room, None) };
            let (d, called) = device.unwrap_or((id, name));
            self.at.insert(id, (d, called, if device.is_some() { room } else { "" }));
            self.walk(i, room, device);
        }
    }
    fn said(&self, id: &str) -> String { self.at.get(id).map_or(id.into(), |(_, n, r)| if r.is_empty() { n.to_string() } else { crate::look::brief(r, n, "") }) }
    /// One connection as a person says it: "Rack Player, HDMI Out to Den Receiver, HDMI 1".
    fn link(&self, a: (&str, &str), b: (&str, &str), into: &str, meant: &BTreeMap<(String, i64), String>) -> String {
        if matches!((self.at.get(a.0), self.at.get(b.0)), (Some(x), Some(y)) if x.0 == y.0) { return format!("{} to its own part", self.said(a.0)) }
        let out = a.1.parse().ok().and_then(|i| meant.get(&(a.0.to_string(), i))).map_or(format!("connection {}", a.1), String::clone);
        format!("{}, {out} to {}, {into}", self.said(a.0), self.said(b.0))
    }
}

/// Whether the numbers in this project are those of the controller, as they are after loading it: the same number stands for the same
/// thing. A plan made of a house gets numbers of its own when it is written, and they mean other things there.
pub async fn same_numbers(ctx: &Ctx, project: &str) -> AreaResult<bool> {
    let want = Element::parse(project).map_err(|e| AreaError::bad_request(format!("The project is damaged: {e}")))?;
    let got = ctx.director().await?.get_items_composer().await?;
    let live = things(&got.root);
    let (mut both, mut same) = (0, 0);
    for i in want.child("systemitems").into_iter().flat_map(|t| t.iter("item")).filter(|i| matches!(txt(i, "type"), "2" | "3" | "4" | "6" | "7" | "8")) {
        let Some(l) = live.get(txt(i, "id")) else { continue };
        both += 1;
        // Somebody may have given it another name since.
        let (a, b) = (crate::house::file(i), crate::house::file(l));
        if txt(i, "type") == txt(l, "type") && (txt(i, "name") == txt(l, "name") || !a.is_empty() && a.eq_ignore_ascii_case(&b)) { same += 1 }
    }
    Ok(both > 0 && same * 10 >= both * 8)
}

/// Asks the controller itself, never its export: an export can show variables and scripts that the controller does
/// not have. Only addresses are read from the export, because the controller keeps them back for what is offline.
pub async fn compare(ctx: &Ctx, project: &str, meant: &BTreeMap<(String, i64), String>) -> AreaResult {
    let want = Element::parse(project).map_err(|e| AreaError::bad_request(format!("The project is damaged: {e}")))?;
    let tree = want.child("systemitems").ok_or_else(|| AreaError::bad_request("There is no project in this file."))?;
    let d = ctx.director().await?;
    let mut t = Table { right: true, ..Table::default() };

    let items = things(tree);
    let got = d.get_items_composer().await?;
    let live = things(&got.root);
    let name = |id: &str| items.get(id).map_or(id.to_string(), |i| txt(i, "name").to_string());
    let spots = Spots::of(tree);
    let same = |a: &Element, b: &Element| txt(a, "name") == txt(b, "name") && txt(a, "type") == txt(b, "type");
    t.add("items", items.len(), sorted(items.iter().filter(|(k, i)| !live.get(*k).is_some_and(|l| same(i, l))).map(|(_, i)| format!("{} ({})", txt(i, "name"), txt(i, "c4i")))));
    let more: Vec<(&str, &str)> = live.iter().filter(|(k, _)| !items.contains_key(*k)).map(|(k, i)| (*k, txt(i, "name"))).collect();
    let extra = sorted(more.iter().map(|m| m.1.to_string()));
    let more: Vec<Value> = { let mut v = more; v.sort_by_key(|m| (m.1, m.0)); v.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect() };

    // Every key of every keypad, by its place. Two keys that got one place are one key in the house.
    let (mut keys, mut wrong) = (0, vec![]);
    for (id, i) in items.iter().filter(|(_, i)| crate::house::file(i).eq_ignore_ascii_case("keypad_proxy.c4i")) {
        let mine = crate::house::keys_in(i);
        let Some(l) = live.get(*id) else { continue };
        let above = spots.at.get(*id).and_then(|s| items.get(s.0)).map_or(String::new(), |d| crate::house::file(d));
        if !crate::house::has_keys(&above, &mine) { continue }
        let mut there = crate::house::keys_in(l);
        // The list of everything can leave the settings of a thing out.
        if there.is_empty() && !mine.is_empty() { if let Some(x) = d.get_item(id.parse().unwrap_or(0)).await?.root.iter("item").find(|x| txt(x, "id") == *id) { there = crate::house::keys_in(x) } }
        keys += mine.len();
        wrong.extend(crate::house::keys_beside(&spots.said(id), &mine, &there));
    }
    if keys > 0 || !wrong.is_empty() { t.add("keys", keys.max(wrong.len()), sorted(wrong.into_iter())) }

    // A room of which the controller holds no driver looks right in the tree, and answers nothing: no lights, no scenes in its menus.
    let rooms: Vec<&str> = items.iter().filter(|(k, i)| txt(i, "type") == "8" && live.contains_key(*k)).map(|(k, _)| *k).collect();
    let mut asked = tokio::task::JoinSet::new();
    for r in &rooms { let (d, id) = (d.clone(), r.parse::<i64>().unwrap_or(0)); asked.spawn(async move { d.agent_request(id, "GET_LIGHT_DEVICES", &[("hidden", "0")]).await.map(|a| (id, a.root.children.is_empty())) }); }
    let mut dumb = vec![];
    while let Some(r) = asked.join_next().await { let (id, silent) = r.map_err(|e| AreaError::internal(e.to_string()))??; if silent { dumb.push(name(&id.to_string())) } }
    t.add("rooms", rooms.len(), sorted(dumb.into_iter()));

    let got = d.get_bindings().await?;
    let (mut have, mut gives) = (HashMap::new(), HashMap::new());
    for b in got.root.iter("binding") {
        let me = (txt(b, "deviceid"), txt(b, "bindingid"));
        if txt(b, "provider") == "1" { gives.insert(me, txt(b, "name")); }
        for p in b.find_all("boundprovider/bound") { have.insert(((txt(p, "deviceid"), txt(p, "bindingid")), me), txt(b, "name")); }
    }
    let mut links = vec![];
    for b in want.child("bindings").into_iter().flat_map(|b| &b.children) {
        for x in b.iter("bound") { links.push((((txt(b, "deviceid"), txt(b, "bindingid")), (txt(x, "deviceid"), txt(x, "bindingid"))), txt(x, "name"))) }
    }
    // Manage Music and Digital Media: the controller puts both in and joins them as it likes. That is no fault of the load.
    let of = |id: &str| spots.at.get(id).and_then(|s| items.get(s.0)).map_or(String::new(), |d| crate::house::file(d));
    let own = |a: &str, b: &str| of(a).eq_ignore_ascii_case(MANAGE_MUSIC) && of(b).eq_ignore_ascii_case(DIGITAL_MEDIA);
    let (left, links): (Vec<_>, Vec<_>) = links.into_iter().partition(|((a, b), _)| !have.contains_key(&(*a, *b)) && (own(a.0, b.0) || own(b.0, a.0)));
    let left = sorted(left.iter().map(|((a, b), n)| spots.link(*a, *b, n, meant)));
    t.add("connections", links.len(), sorted(links.iter().filter(|l| !have.contains_key(&l.0)).map(|((a, b), n)| spots.link(*a, *b, n, meant))));
    t.add("connection_names", links.len(), sorted(links.iter().filter_map(|l| have.get(&l.0).filter(|h| **h != l.1).map(|h| format!("{} is called {h}", l.1)))));
    let end = |k: &(String, i64)| gives.iter().find(|(g, _)| g.0 == k.0 && g.1.parse() == Ok(k.1)).map_or("nothing", |g| g.1);
    t.add("connected_to_what_was_meant", meant.len(), sorted(meant.iter().filter(|(k, v)| end(k) != v.trim()).map(|(k, v)| format!("{v} is really {}", end(k)))));

    let got = d.get_variables(true).await?;
    let live: HashMap<&str, &str> = got.root.descendants().filter(|v| !either(v, "variableid").is_empty()).map(|v| (either(v, "variableid"), either(v, "name"))).collect();
    let vars: Vec<&Element> = want.child("variables").into_iter().flat_map(|v| &v.children).collect();
    t.add("variables", vars.len(), sorted(vars.iter().filter(|v| live.get(either(v, "variableid")) != Some(&either(v, "name"))).map(|v| either(v, "name").to_string())));

    let (mut scripts, mut bad) = (0, vec![]);
    for e in want.child("event_mgr").into_iter().flat_map(|e| &e.children) {
        let lines = e.iter("codeitem").count();
        if lines < 2 { continue }
        scripts += 1;
        let (dev, ev) = (e.find_i64("deviceid").unwrap_or(0), e.find_i64("eventid").unwrap_or(0));
        let n = d.get_event_code_items(dev, ev).await?.root.iter("codeitem").count();
        if n != lines { bad.push(format!("{} event {ev}: {n} of {lines} lines", name(&dev.to_string()))) }
    }
    t.add("scripts", scripts, bad);

    for i in items.values().filter(|i| txt(i, "c4i") == LIGHTING) {
        let Some(state) = i.child_text("state").and_then(|s| Element::parse(s).ok()) else { continue };
        let there = d.agent_request(txt(i, "id").parse().unwrap_or(0), "GET_SCENE_LIST", &[]).await?;
        let ids: HashSet<&str> = there.root.iter("scene_id").map(|s| s.text_trim()).collect();
        let scenes: Vec<&Element> = state.iter("AdvScene").collect();
        t.add("scenes", scenes.len(), sorted(scenes.iter().filter(|s| !ids.contains(txt(s, "scene_id"))).map(|s| txt(s, "name").to_string())));
    }

    let (mut held, mut gone) = (0, vec![]);
    for (file, word, one, op, args, key) in HELD {
        for i in items.values().filter(|i| txt(i, "c4i") == file) {
            let Some(state) = i.child_text("state").and_then(|s| Element::parse(s).ok()) else { continue };
            // A wake-up goes by its room, all others by their name.
            let named: Vec<String> = state.iter(one).map(|e| match e.attr("roomid") { Some(r) if file == WAKE => name(r), _ => either(e, "name").to_string() }).collect();
            if named.is_empty() { continue }
            let there = c4_area_agents::dispatch(op, serde_json::from_str(args).expect("our own text"), ctx).await?;
            let have: Vec<&str> = there[key].as_array().into_iter().flatten().filter_map(|e| e[if file == WAKE { "room" } else { "name" }].as_str()).collect();
            held += named.len();
            gone.extend(named.iter().filter(|n| !have.contains(&n.as_str())).map(|n| format!("{word} {n}")));
        }
    }
    if held > 0 { t.add("agents", held, sorted(gone.into_iter())) }

    let nets: Vec<&Element> = want.child("networkbindings").into_iter().flat_map(|n| &n.children).filter(|n| !txt(n, "addr").is_empty()).collect();
    if !nets.is_empty() {
        let there = Element::parse(&d.export_project(None).await?).map_err(|e| AreaError::internal(e.to_string()))?;
        let addr: HashSet<(&str, &str)> = there.iter("networkbinding").map(|n| (txt(n, "deviceid"), txt(n, "addr"))).collect();
        t.add("addresses", nets.len(), sorted(nets.iter().filter(|n| !addr.contains(&(txt(n, "deviceid"), txt(n, "addr")))).map(|n| format!("{} {}", name(txt(n, "deviceid")), txt(n, "addr")))));
    }
    let mut v = json!({ "right": t.right, "compare": t.rows, "added_by_the_controller": extra.into_iter().take(SHOW).collect::<Vec<_>>(), "extra": more });
    if !left.is_empty() { v["left_to_the_controller"] = json!(left); }
    Ok(v)
}

fn sorted(v: impl Iterator<Item = String>) -> Vec<String> {
    let mut v: Vec<String> = v.collect();
    v.sort_unstable();
    v
}

/// A plan as it is, in a file, or one that is kept here under a name.
pub fn plan_of(ctx: &Ctx, a: &Args) -> AreaResult<Value> {
    let given = |k: &str| a.get(k).is_some_and(|v| !v.is_null());
    if given("plan") || given("path") { return self::given(a) }
    let name = a.opt_str("name")?.ok_or_else(|| AreaError::bad_request("Give a plan, the path of a file with one, or the name of one that is kept here."))?;
    match crate::keep::Shelf::new(ctx)?.get(name)? {
        Some((text, _)) => crate::keep::read(&text),
        None if name == crate::example::NAME => crate::keep::read(crate::example::HOUSE),
        None => Err(AreaError::not_found(format!("There is no plan called \"{name}\" on this computer."))),
    }
}

/// A plan as it is, or in a file.
pub fn given(a: &Args) -> AreaResult<Value> {
    if let Some(p) = a.get("plan").filter(|p| !p.is_null()) { return match p { Value::String(s) => crate::keep::read(s), p => Ok(crate::keep::clean(p.clone())) } }
    let path = c4_area_drivers::workshop::expand_home(a.str("path").map_err(|_| AreaError::bad_request("Give a plan, or the path of a file with one."))?.trim());
    let text = std::fs::read_to_string(&path).map_err(|e| AreaError::bad_request(format!("{} could not be read: {e}", path.display())))?;
    crate::keep::read(&text)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn only_what_somebody_added_is_lost() {
        let i = |id: &str, n: &str| json!({ "id": id, "name": n });
        let (then, now) = ([i("3", "Old Thing")], [i("3", "Renamed"), i("40", "Den Fan"), i("41", "Den Fan"), i("50", "Porch Light"), i("51", "")]);
        assert_eq!(super::lost(&now, &then, &json!({ "devices": [{ "name": "Porch Light" }] })), [i("40", "Den Fan")]);
        assert!(super::lost(&then, &then, &json!({})).is_empty());
    }
    #[test]
    fn a_missing_connection_is_said_with_its_rooms() {
        let i = |id: &str, name: &str, kind: &str, inside: &str| format!("<item><id>{id}</id><name>{name}</name><type>{kind}</type><subitems>{inside}</subitems></item>");
        let x = format!("<systemitems>{}{}</systemitems>", i("9", "Mud Room", "8", &i("10", "Keypad", "6", &i("11", "Keypad", "7", ""))), i("20", "Rack", "8", &(i("21", "Player", "6", "") + &i("30", "Rack Receiver", "6", &i("31", "Zones", "7", "")))));
        let x = c4_ctx::c4_core::xml::Element::parse(&x).unwrap();
        let s = super::Spots::of(&x);
        let meant = [(("21".to_string(), 1000), "HDMI Out".to_string())].into();
        assert_eq!(s.link(("10", "5002"), ("11", "5001"), "Keypad", &meant), "Mud Room Keypad to its own part");
        assert_eq!(s.link(("21", "1000"), ("31", "2000"), "INPUT CD", &meant), "Rack Player, HDMI Out to Rack Receiver, INPUT CD");
        assert_eq!(s.link(("21", "7"), ("9", "1"), "Video End-Point", &meant), "Rack Player, connection 7 to Mud Room, Video End-Point");
    }
}
