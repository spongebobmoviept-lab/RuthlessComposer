//! Scripts given back after something they are about was deleted and made again under another number.
//!
//! What is made again has a new number, and a script that still has the old one does nothing, without a word. So a script is
//! kept as the lines it had, every old number in it is changed into the new one, and what the controller has afterwards is
//! compared line for line. Names are not compared: the name of something that is gone cannot be read any more, and a script
//! that only lost its name must not pass for one that somebody changed.

use std::collections::{HashMap, HashSet};

use c4_ctx::c4_core::{item_type, xml::Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

use crate::script::{self, Line};

/// A script as it was. It can be written into the arguments of an undo step.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Was {
    pub device: i64,
    pub event: i64,
    pub script: Value,
    /// The whole event was switched off.
    #[serde(default)]
    pub off: bool,
}

/// An entry of an agent (a scene, a macro, a timer) that has another number now.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// `scene`, `timer`, `macro`, `announcement`, `media_scene`, `message:push`, `message:email`, `button_screen:ROOM`,
    /// `schedule`, `wake`, `service`, `daylight`.
    pub family: String,
    pub agent: i64,
    pub was: i64,
    pub is: i64,
}
/// The part of the driver file an agent is known by.
pub fn driver_of(family: &str) -> Option<&'static str> {
    Some(match family.split(':').next().unwrap_or("") {
        "scene" => "agent_adv_lighting", "timer" => "agent_timer", "macro" => "agent_macros", "announcement" => "agent_announcements", "media_scene" => "agent_audioscenes", "button_screen" => "agent_custombuttons",
        "message" => if family.ends_with("email") { "agent_emailnotification" } else { "agent_notification" },
        "schedule" => "agent_scheduler", "wake" => "agent_wakeup", "service" => "agent_services", "daylight" => "agent_daylight",
        _ => return None,
    })
}
/// The event of an agent that belongs to the entry `was`, as it is for `is`. Nothing when it belongs to another one.
pub fn own_event(family: &str, event: i64, was: i64, is: i64) -> Option<i64> {
    let (kind, room) = family.split_once(':').unwrap_or((family, ""));
    match kind {
        "scene" => (event.div_euclid(5) == was).then_some(event + 5 * (is - was)),
        "timer" => (event >= 100_000 && event % 100_000 == was).then_some(event + is - was),
        "macro" | "schedule" => (event == was).then_some(is),
        // Asked for or run, and canceled or put to sleep. (On and off of a wake-up are events of its room and stay.)
        "wake" | "service" => (event == was || event == was + 10_000).then_some(event + is - was),
        "announcement" => (event == was || event == was + 50_000).then_some(event + is - was),
        "media_scene" => [0, 1000, 2000].contains(&(event - was)).then_some(event + is - was),
        // Two for each button of the screen: pressed and released.
        "button_screen" => (event / 100 == room.parse::<i64>().ok()? * 10 + was).then_some(event + 100 * (is - was)),
        _ => None,
    }
}

/// Old numbers and what stands for them. All of them change at once: two entries can have changed places.
#[derive(Clone, Debug, Default)]
pub struct Swap {
    pub items: HashMap<i64, i64>,
    pub entries: Vec<Entry>,
}
impl Swap {
    pub fn item(&self, id: i64) -> i64 { self.items.get(&id).copied().unwrap_or(id) }
    fn entry(&self, agent: i64, was: i64) -> Option<&Entry> { self.entries.iter().find(|e| e.agent == agent && e.was == was && e.is != was) }
    /// From the list `moved` of an undo step: `[{ family, was, is }]`, where the family `item` is a row of the tree.
    /// One below zero is not there again.
    pub async fn of(ctx: &Ctx, moved: Option<&Value>) -> AreaResult<Swap> {
        let mut out = Swap::default();
        let list: Vec<&Value> = moved.and_then(Value::as_array).into_iter().flatten().collect();
        if list.is_empty() { return Ok(out) }
        let items = ctx.items().await?;
        for m in list {
            let (Some(family), Some(was), Some(is)) = (m["family"].as_str(), m["was"].as_i64(), m["is"].as_i64()) else { continue };
            if family == "item" { out.items.insert(was, is); continue }
            let Some(agent) = driver_of(family).and_then(|d| items.of_type(item_type::AGENT).iter().find(|n| n.driver_file.as_deref().is_some_and(|f| f.contains(d))).map(|n| n.id)) else { continue };
            out.entries.push(Entry { family: family.into(), agent, was, is });
        }
        Ok(out)
    }
    /// Where a script stands now: the item it is on, and for an event of an entry that has another number the new event.
    pub fn place(&self, device: i64, event: i64) -> (i64, i64) {
        let to = self.entries.iter().filter(|e| e.agent == device).find_map(|e| own_event(&e.family, event, e.was, e.is));
        (self.item(device), to.unwrap_or(event))
    }
}

/// Every script of the project that has a line.
pub async fn all(ctx: &Ctx) -> AreaResult<Vec<Was>> {
    let r = ctx.director().await?.get_code_items().await?.check()?;
    Ok(script::all_of_reply(&r.root).into_iter().filter(|s| !s.steps.is_empty()).map(|s| Was { device: s.device_id, event: s.event_id, script: script::lines_json(&s.steps), off: s.off }).collect())
}

/// A value that is the number of an item, by the name of its parameter.
fn is_item(name: &str) -> bool { matches!(name.trim().to_ascii_lowercase().as_str(), "deviceid" | "device_id" | "roomid" | "room_id") }
/// A value that repeats the number of an entry.
fn is_entry(name: &str) -> bool { matches!(name.trim().to_ascii_lowercase().as_str(), "id" | "sceneid" | "scene_id" | "templateid" | "template_id" | "macro_id" | "announcement_id" | "timer_id") }

/// Every place in a command where a number of an item stands: its text can be changed.
fn item_numbers(e: &mut Element, f: &mut dyn FnMut(&mut String)) {
    let named = e.name == "param" && (e.attr("name").is_some_and(is_item) || e.child_text("name").is_some_and(is_item));
    if e.name.eq_ignore_ascii_case("deviceid") || named && e.children.is_empty() { f(&mut e.text) }
    if named { for s in e.children.iter_mut().filter(|c| c.name == "value").flat_map(|v| v.children.iter_mut()).filter(|c| c.name == "static") { f(&mut s.text) } }
    for c in &mut e.children { item_numbers(c, f) }
}

/// The number of the email a line sends.
fn email_in(xml: &str) -> Option<i64> {
    ["<templateid>", "&lt;templateid&gt;"].iter().find_map(|t| { let r = &xml[xml.find(t)? + t.len()..]; r[..r.find(|c: char| !c.is_ascii_digit())?].parse().ok() })
}
/// How many lines and conditions of a script are about this entry: the controller takes them out when it is deleted (only
/// the ones that send an email stay).
pub fn lines_about(script: &Value, agent: i64, id: i64, family: &str) -> usize {
    fn count(l: &Line, agent: i64, id: i64, email: bool) -> usize {
        let own = l.device == agent && if email { email_in(&l.xml) == Some(id) } else { Element::parse(&l.xml).is_ok_and(|e| e.attr("owneridtype") == Some("agent") && e.attr("owneriditem").and_then(|v| v.trim().parse::<i64>().ok()) == Some(id)) };
        usize::from(own) + l.expr.iter().chain(&l.steps).map(|x| count(x, agent, id, email)).sum::<usize>()
    }
    script::lines_from_json(script).unwrap_or_default().iter().map(|l| count(l, agent, id, family == "message:email")).sum()
}

fn swapped(l: &Line, s: &Swap) -> Line {
    let mut l = l.clone();
    let device = l.device;
    l.device = s.item(device);
    if let Ok(mut e) = Element::parse(&l.xml) {
        let mut changed = false;
        item_numbers(&mut e, &mut |t| if let Ok(old) = t.trim().parse::<i64>() && s.item(old) != old { *t = s.item(old).to_string(); changed = true });
        let owner = e.attr("owneriditem").and_then(|v| v.trim().parse::<i64>().ok()).filter(|_| e.attr("owneridtype") == Some("agent"));
        if let Some(n) = owner.and_then(|o| s.entry(device, o)) {
            for a in e.attrs.iter_mut().filter(|a| a.0 == "owneriditem") { a.1 = n.is.to_string() }
            fn ids(e: &mut Element, n: &Entry) {
                if e.name == "param" && e.child_text("name").is_some_and(is_entry) { for s in e.children.iter_mut().filter(|c| c.name == "value").flat_map(|v| v.children.iter_mut()).filter(|c| c.name == "static" && c.text.trim() == n.was.to_string()) { s.text = n.is.to_string() } }
                for c in &mut e.children { ids(c, n) }
            }
            ids(&mut e, n);
            l.display = l.display.replace(&format!("SCENE_ID={}\"", n.was), &format!("SCENE_ID={}\"", n.is));
            changed = true;
        }
        if changed { l.xml = e.to_xml() }
        // An email line holds the whole email, with its number.
        if let Some(n) = email_in(&l.xml).and_then(|o| s.entry(device, o)).filter(|n| n.family == "message:email") {
            for (a, z) in [("<templateid>", "</templateid>"), ("&lt;templateid&gt;", "&lt;/templateid&gt;")] { l.xml = l.xml.replace(&format!("{a}{}{z}", n.was), &format!("{a}{}{z}", n.is)) }
        }
    }
    for (old, new) in s.items.iter().filter(|(a, b)| a != b) { l.display = l.display.replace(&format!("VNAME:{old},"), &format!("VNAME:{new},")) }
    l.expr = l.expr.iter().map(|x| swapped(x, s)).collect();
    l.steps = l.steps.iter().map(|x| swapped(x, s)).collect();
    l
}

/// What a script does, a row for each line and for each condition, with the numbers changed. Two scripts with the same rows
/// do the same.
fn shape(lines: &[Line], s: &Swap) -> Vec<String> {
    fn walk(l: &Line, depth: usize, out: &mut Vec<String>) {
        // The condition stands in a row of its own: the controller can take one of several out.
        out.push(format!("{depth}|{}|{}", l.kind, l.enabled));
        out.push(format!("{depth}|{}|{}", l.device, script::norm(&l.xml)));
        if l.kind == script::COMMENT { out.push(l.display.trim().to_string()) }
        for e in &l.expr { out.push(format!("{depth}|{}|{}|{}", if e.kind == script::OPERATOR { e.display.trim() } else { "" }, e.device, script::norm(&e.xml))) }
        for x in &l.steps { walk(x, depth + 1, out) }
    }
    let mut out = Vec::new();
    for l in lines { walk(&swapped(l, s), 0, &mut out) }
    out
}
/// `now` is a script that had the rows `old` with nothing but rows left out. `new`: the same rows with the new numbers. Each row
/// may have either: the controller takes lines out, and a number can have been changed in one line and not yet in another.
fn only_less(old: &[String], new: &[String], now: &[String]) -> bool {
    let mut had = old.iter().zip(new);
    now.iter().all(|l| had.any(|(a, b)| a == l || b == l))
}

/// The script does what it did, with the new numbers.
pub fn as_before(was: &Was, now: Option<&Was>, s: &Swap) -> AreaResult<bool> {
    let now = match now { Some(n) => (shape(&script::lines_from_json(&n.script)?, &Swap::default()), n.off), None => (vec![], was.off) };
    Ok(shape(&script::lines_from_json(&was.script)?, s) == now.0 && was.off == now.1)
}
/// Nobody wrote in the script since: it is what it was, or that with lines left out, which the controller does by itself a
/// moment after something is deleted.
pub fn untouched(was: &Was, now: Option<&Was>, s: &Swap) -> AreaResult<bool> {
    let Some(now) = now else { return Ok(true) };
    let (old, now) = (script::lines_from_json(&was.script)?, shape(&script::lines_from_json(&now.script)?, &Swap::default()));
    Ok(only_less(&shape(&old, &Swap::default()), &shape(&old, s), &now))
}
/// The lines and conditions of a script that name one of these items: their numbers. Pick with none: every line.
pub fn lines_on(script: &Value, ids: Option<&HashSet<i64>>) -> Vec<i64> {
    fn walk(l: &Line, ids: Option<&HashSet<i64>>, out: &mut Vec<i64>) {
        let mut own = ids.is_none_or(|i| i.contains(&l.device));
        if let (Some(ids), Ok(mut e)) = (ids, Element::parse(&l.xml)) { item_numbers(&mut e, &mut |t| own |= t.trim().parse::<i64>().is_ok_and(|n| ids.contains(&n))) }
        if own { out.push(l.id) }
        for x in l.expr.iter().chain(&l.steps) { walk(x, ids, out) }
    }
    let mut out = Vec::new();
    for l in script::lines_from_json(script).unwrap_or_default() { walk(&l, ids, &mut out) }
    out
}
/// How each of these scripts is called and how its lines read, by their numbers. Asked before something goes: afterwards
/// its name is not known any more.
pub async fn read_out(ctx: &Ctx, all: &[Was]) -> AreaResult<Vec<(String, HashMap<i64, String>)>> {
    let on: HashSet<i64> = all.iter().map(|w| w.device).collect();
    let mut about = HashSet::new();
    for w in all { about.extend(items_in(&w.script)?) }
    let p = Box::pin(crate::load_few(ctx, &on, &about)).await?;
    fn walk(l: &Line, names: &crate::model::Names, out: &mut HashMap<i64, String>) {
        out.insert(l.id, crate::model::step_text(l, names));
        for x in l.expr.iter().chain(&l.steps) { walk(x, names, out) }
    }
    Ok(all.iter().map(|w| {
        let mut said = HashMap::new();
        for l in script::lines_from_json(&w.script).unwrap_or_default() { walk(&l, &p.names, &mut said) }
        (crate::actions::event_text(&p, w.device, w.event), said)
    }).collect())
}
/// The items a script names, by the numbers it has.
pub fn items_in(script: &Value) -> AreaResult<HashSet<i64>> {
    let mut out = HashSet::new();
    fn walk(l: &Line, out: &mut HashSet<i64>) {
        out.insert(l.device);
        if let Ok(mut e) = Element::parse(&l.xml) {
            item_numbers(&mut e, &mut |t| { out.extend(t.trim().parse::<i64>()); });
            // A number under another name is not changed, and has to be told: it may mean the item too.
            fn maybe(e: &Element, out: &mut HashSet<i64>) {
                if e.name == "param" && e.child_text("name").is_some_and(|n| { let n = n.to_ascii_lowercase(); n.contains("room") || n.contains("device") }) { out.extend(e.find_text("value/static").and_then(|t| t.trim().parse::<i64>().ok())) }
                for c in &e.children { maybe(c, out) }
            }
            maybe(&e, out);
        }
        for x in l.expr.iter().chain(&l.steps) { walk(x, out) }
    }
    for l in script::lines_from_json(script)? { walk(&l, &mut out) }
    Ok(out)
}

/// Give a script back, on the event `to`. Somebody else's later change is never written over.
pub async fn give_back(ctx: &Ctx, was: &Was, to: (i64, i64), s: &Swap) -> AreaResult<()> {
    let (now, off) = crate::read_event(&ctx.director().await?, to.0, to.1).await?;
    let now = Was { device: to.0, event: to.1, script: script::lines_json(&now), off };
    if !untouched(was, Some(&now), s)? { return Err(AreaError::conflict("The script was changed since, so it was left as it is.")) }
    let lines: Vec<Line> = script::lines_from_json(&was.script)?.iter().map(|l| swapped(l, s)).collect();
    let args = Args::new(json!({ "device": to.0, "event": to.1, "script": script::lines_json(&script::without_ids(&lines)) }));
    // The answer is read by nobody, so the names in it are not asked for.
    let p = Box::pin(crate::load_bare(ctx)).await?;
    Box::pin(crate::edit::run_in(ctx, p, "restore", &args, vec![])).await?;
    if was.off != off { let p = Box::pin(crate::load_bare(ctx)).await?; Box::pin(crate::edit::enable_event_in(ctx, p, to.0, to.1, !was.off)).await?; }
    Ok(())
}

/// `restore` of an undo step that waited while things got other numbers (`moved`): the old numbers in it are changed, and
/// "nobody changed it since" is asked of the script as it would be with them.
pub async fn restore(ctx: &Ctx, a: &Args) -> AreaResult {
    let s = Swap::of(ctx, a.get("moved")).await?;
    let to = s.place(a.i64("device")?, a.i64("event")?);
    if let Some(e) = a.opt_str("expect")? {
        let old = Swap { items: s.items.iter().map(|(a, b)| (*b, *a)).collect(), entries: s.entries.iter().map(|e| Entry { was: e.is, is: e.was, ..e.clone() }).collect() };
        // The number of an agent stays, so its entries are found by it in both directions.
        let now: Vec<Line> = crate::read_script(&ctx.director().await?, to.0, to.1).await?.iter().map(|l| swapped(l, &old)).collect();
        if e != script::print(&now) { return Err(AreaError::conflict("Somebody else changed this script in the meantime, so nothing was done. Look at it as it is now and try again.")) }
    }
    let lines: Vec<Line> = script::lines_from_json(a.value("script")?)?.iter().map(|l| swapped(l, &s)).collect();
    Box::pin(crate::edit::run(ctx, "restore", &Args::new(json!({ "device": to.0, "event": to.1, "script": script::lines_json(&lines) })), vec![])).await
}

/// Take the lines out of a script on an event of something that is not in the project any more. `was`: what it had, `now`: what
/// the list of all scripts has there. That list counts: asked for this one event alone, a controller can say that there is
/// nothing, because the device is gone. With anything in it that was not there before it is left alone, and the answer is
/// false. Whether the controller really let go of it shows the next look at the list.
pub async fn empty_dead(ctx: &Ctx, was: &Was, now: &Was, s: &Swap) -> AreaResult<bool> {
    if !untouched(was, Some(now), s)? { return Ok(false) }
    let d = ctx.director().await?;
    // The conditions behind And / Or first, the last one first: a line that still has them is not taken out (seen on 4.3.0).
    fn tests(l: &Line, out: &mut Vec<i64>) {
        for x in l.steps.iter().rev() { tests(x, out) }
        out.extend(l.expr.iter().rev().filter(|t| t.kind != script::OPERATOR).map(|t| t.id));
    }
    let lines = script::lines_from_json(&now.script)?;
    let mut go = Vec::new();
    for (i, l) in lines.iter().enumerate().rev() {
        tests(l, &mut go);
        // An Else goes with its If. One whose If the controller took out goes by itself.
        if l.kind != script::ELSE || i == 0 || lines[i - 1].kind != script::IF { go.push(l.id) }
    }
    for id in go { d.remove_code_item(was.device, was.event, id).await?.check()?; }
    ctx.invalidate(crate::CODE);
    ctx.emit(crate::KEY, "changed", json!({ "device": was.device, "event": was.event }));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(device: i64, name: &str, param: &str, value: &str) -> Value {
        json!({ "id": 1, "type": 1, "device": device, "display": name, "xml": format!("<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>{name}</command><params><param><name>{param}</name><value type=\"INT\"><static>{value}</static></value></param></params></devicecommand>") })
    }
    fn was(script: Value) -> Was { Was { device: 9, event: 2, script, off: false } }
    fn swap(a: i64, b: i64) -> Swap { Swap { items: HashMap::from([(a, b)]), entries: vec![] } }

    #[test]
    fn a_room_and_a_device_given_as_a_value_get_their_new_number() {
        let old = was(json!([cmd(10, "ROOM_OFF", "x", "10"), cmd(5, "SELECT", "deviceid", "10"), cmd(5, "PLAY", "ROOM_ID", "10")]));
        let new = was(json!([cmd(44, "ROOM_OFF", "x", "10"), cmd(5, "SELECT", "deviceid", "44"), cmd(5, "PLAY", "ROOM_ID", "44")]));
        assert!(as_before(&old, Some(&new), &swap(10, 44)).unwrap());
        assert!(!as_before(&old, Some(&old), &swap(10, 44)).unwrap(), "the old number does nothing any more");
        assert!(!as_before(&old, None, &swap(10, 44)).unwrap());
        assert!(items_in(&json!([cmd(5, "GO", "TARGET_ROOM", "10")])).unwrap().contains(&10), "a number that is not changed is told");
    }
    /// Some lines have the new number already and some the old one: still nobody wrote in it.
    #[test]
    fn a_script_with_old_and_new_numbers_side_by_side_is_untouched() {
        let old = was(json!([cmd(10, "ROOM_OFF", "x", "1"), cmd(12, "ON", "x", "1"), cmd(5, "SELECT", "deviceid", "10")]));
        let now = |script| was(script);
        assert!(untouched(&old, Some(&now(json!([cmd(44, "ROOM_OFF", "x", "1"), cmd(5, "SELECT", "deviceid", "10")]))), &swap(10, 44)).unwrap());
        assert!(!untouched(&old, Some(&now(json!([cmd(45, "ROOM_OFF", "x", "1"), cmd(5, "SELECT", "deviceid", "10")]))), &swap(10, 44)).unwrap(), "another room");
        assert!(!untouched(&old, Some(&now(json!([cmd(10, "ROOM_OFF", "x", "1"), cmd(10, "ROOM_ON", "x", "1")]))), &swap(10, 44)).unwrap(), "a line that was not there");
    }
    #[test]
    fn a_script_that_lost_lines_is_untouched_whatever_the_names_are_now() {
        let (a, b) = (cmd(10, "ROOM_OFF", "x", "1"), cmd(12, "ON", "x", "1"));
        // The name in the line reads otherwise once the room is gone.
        let mut unnamed = a.clone();
        unnamed["display"] = json!("Item 10");
        let old = was(json!([a, b]));
        assert!(untouched(&old, Some(&was(json!([unnamed, b]))), &swap(10, 44)).unwrap());
        assert!(untouched(&old, Some(&was(json!([b]))), &swap(10, 44)).unwrap() && untouched(&old, None, &swap(10, 44)).unwrap());
        assert!(!untouched(&old, Some(&was(json!([cmd(12, "OFF", "x", "1")]))), &swap(10, 44)).unwrap());
    }
    #[test]
    fn a_line_about_an_entry_names_the_new_one() {
        let line = |id: i64| json!([{ "id": 1, "type": 1, "device": 3, "display": format!("Activate <X SCENE_ID={id}\">"), "xml": format!("<devicecommand owneridtype=\"agent\" owneriditem=\"{id}\"><command>ACTIVATE_SCENE</command><params><param><name>SCENE_ID</name><value type=\"INTEGER\"><static>{id}</static></value></param></params></devicecommand>") }]);
        let s = Swap { entries: vec![Entry { family: "scene".into(), agent: 3, was: 0, is: 7 }], ..Swap::default() };
        assert!(as_before(&was(line(0)), Some(&was(line(7))), &s).unwrap());
        let other = Swap { entries: vec![Entry { family: "scene".into(), agent: 4, was: 0, is: 7 }], ..Swap::default() };
        assert!(as_before(&was(line(0)), Some(&was(line(0))), &other).unwrap(), "another agent has the same number");
        assert_eq!((lines_about(&line(0), 3, 0, "scene"), lines_about(&line(0), 3, 7, "scene"), lines_about(&line(0), 4, 0, "scene")), (1, 0, 0));
        // Its own events go with it: activated and deactivated.
        assert_eq!((s.place(3, 2), s.place(3, 9), s.place(9, 2)), ((3, 37), (3, 9), (9, 2)));
        assert_eq!((own_event("timer", 300_001, 1, 4), own_event("button_screen:31", 31_204, 2, 3), own_event("announcement", 50_002, 2, 5), own_event("macro", 3, 2, 5)), (Some(300_004), Some(31_304), Some(50_005), None));
    }
}
