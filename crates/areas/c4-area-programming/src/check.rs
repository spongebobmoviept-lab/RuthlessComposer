//! What is probably a mistake in a script. Nothing here stops an edit.

use c4_ctx::{Value, json};
use once_cell::sync::Lazy;
use regex::Regex;

use crate::actions::Proj;
use crate::model::{PROGRAMMING_CONTROL, VARIABLES_AGENT, parse_cmdcond};
use crate::script::{COMMAND, COMMENT, ELSE, IF, Line, WHILE, find, locate, under};

static ROOM_IN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)<name>(?:room_?id|room_id_list|start_room)</name>\s*<value[^>]*>\s*<static>([\d,]+)</static>").unwrap());
static DEVICE_IN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)<name>device_?id</name>\s*<value[^>]*>\s*<static>(\d+)</static>").unwrap());

/// Questions Composer Pro offers for a kind of device and the controller has no yes for. Each was tried on 4.3.0 while it should have been true.
const DEAD: &[(&str, &[&str])] = &[
    ("puck_keypad", &["COLOR_EQUAL", "COLOR_NOT_EQUAL"]), ("puck_light", &["COLOR_EQUAL", "COLOR_NOT_EQUAL"]), ("security", &["IN_TROUBLE"]), ("receiver", &["IS_LOUDNESS"]),
    ("uidevice", &["PROXIMITY_SENSOR_USER_PRESENT", "PROXIMITY_SENSOR_USER_NOT_PRESENT", "PROXIMITY_SENSOR_MOTION_DETECTED"]),
];
fn dead(p: &Proj, l: &Line) -> Option<&'static str> {
    let c = parse_cmdcond(&l.xml)?;
    let room = p.items.by_id(l.device).is_some_and(|n| n.item_type == 8);
    if room && matches!(c.name.as_str(), "PROGRAM_LISTEN" | "PROGRAM_WATCH") { return Some("does nothing|Composer uses a word for this button that the controller does not know, so nothing happens. Pick the button again.") }
    if c.tag != "deviceconditional" { return None }
    let kind = crate::proxies::control(&p.decl, l.device);
    if DEAD.iter().any(|(k, names)| *k == kind && names.contains(&c.name.as_str())) || kind == "tv" && c.name == "LAST_CHANNEL" && !matches!(c.logic.as_str(), "EQUAL" | "NOT_EQUAL") { return Some("never true|The controller does not know this question, so it is never true. Composer offers it all the same.") }
    let lacks = |name: &str, param: &str| c.name == name && !c.params.iter().any(|x| x.name == param);
    if kind == "thermostatV2" && lacks("IF_HVAC_STATE", "STATE") || room && lacks("CurrentVol", "CURRENTVOL") { return Some("never true|The controller does not understand how this is asked, so it is never true. Pick the question again.") }
    (kind == "security" && c.name.ends_with("_ARM_STATUS") && c.logic == "NOT_EQUAL").then_some("ignores the \"not\"|The controller ignores the \"not\" here: this is true when the status is the same. Ask for the status itself and use an Else.")
}

/// What a line points at besides its own item: `(device, variable)`; variable 0 for the item itself.
pub fn refs(l: &Line) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    if l.device != 0 && l.device != PROGRAMMING_CONTROL && l.kind != ELSE { out.push((l.device, 0)) }
    if let Some(c) = parse_cmdcond(&l.xml) {
        if c.owner_type == "variable" && let Ok(v) = c.owner.parse() { out.push((l.device, v)) }
        let num = |n: &str| c.params.iter().find(|p| p.name.eq_ignore_ascii_case(n)).and_then(|p| p.value.trim().parse::<i64>().ok());
        if c.owner_type == "variable" && let Some(v) = num("variableid") { out.push((num("deviceid").unwrap_or(VARIABLES_AGENT), v)) }
        out.extend(c.params.iter().filter_map(|p| p.variable));
        for m in DEVICE_IN.captures_iter(&l.xml) { if let Ok(d) = m[1].parse() && d != 0 { out.push((d, 0)) } }
    }
    out
}
fn command(l: &Line) -> String { if l.kind == COMMAND { parse_cmdcond(&l.xml).map(|c| c.name).unwrap_or_default() } else { String::new() } }
fn is(l: &Line, c: &str) -> bool { l.enabled && l.device == PROGRAMMING_CONTROL && command(l) == c }
/// Milliseconds a line waits by itself.
pub fn waits(l: &Line) -> i64 {
    if !is(l, "DELAY") { return 0 }
    parse_cmdcond(&l.xml).and_then(|c| c.params.first().and_then(|p| p.value.trim().parse().ok())).unwrap_or(0)
}
/// After this block nothing runs any more.
fn ends(lines: &[Line]) -> bool {
    lines.iter().enumerate().any(|(i, l)| is(l, "RETURN") || l.kind == IF && l.enabled && ends(&l.steps) && lines.get(i + 1).is_some_and(|e| e.kind == ELSE && e.enabled && ends(&e.steps)))
}
fn any(lines: &[Line], f: &dyn Fn(&Line) -> bool) -> bool { lines.iter().any(|l| l.enabled && (f(l) || any(&l.steps, f))) }

fn long(ms: i64) -> String {
    match ms { m if m % 3_600_000 == 0 => format!("{} hours", m / 3_600_000), m if m % 60_000 == 0 => format!("{} minutes", m / 60_000), m => format!("{} seconds", m / 1000) }
}

pub fn warnings(p: &Proj, device: i64, event: i64, lines: &[Line]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut say = |l: &Line, level: &str, text: String| {
        let (short, text) = text.split_once('|').unwrap_or(("", &text));
        out.push(json!({ "step": l.id, "level": level, "short": short, "text": text }));
    };
    walk(p, (device, event), lines, false, &mut say);
    // What the person can do about it right there.
    for w in &mut out {
        let Some(l) = w["step"].as_i64().and_then(|id| find(lines, id)) else { continue };
        if w["short"] == "long delay" && let Ok((_, rest)) = after_delay(lines, l.id) { w["delay"] = json!({ "ms": waits(l), "lines": rest }) }
        if w["short"] == "does nothing" && let Some(id) = announced(p, l) { w["go"] = json!({ "agent": l.device, "id": id }) }
    }
    out
}
/// Which announcement a line plays.
fn announced(p: &Proj, l: &Line) -> Option<i64> {
    if l.kind != COMMAND || !l.xml.contains("execute_announcement") { return None }
    let a = crate::actions::action_of(p, COMMAND, l.device, &l.display, &l.xml)?;
    a["values"]["id"].as_str().and_then(|t| t.parse::<i64>().ok()).or(a["values"]["id"].as_i64())
}
/// A timer can do what stands behind a Delay only when nothing else would run after that: then it is the same, and can be
/// stopped. Gives in which block the Delay stands (0: the top level) and how many lines wait for it, or why it is not so.
pub fn after_delay(lines: &[Line], id: i64) -> Result<(i64, usize), &'static str> {
    let runs = |l: &&Line| l.enabled && l.kind != COMMENT;
    let (parent, at) = locate(lines, id, 0).ok_or("That line is no longer in this script.")?;
    let block = under(lines, parent).unwrap_or(&[]);
    let rest = block.get(at + 1..).unwrap_or(&[]);
    if waits(&block[at]) == 0 { return Err("This line is no Delay that runs.") }
    if !rest.iter().any(|l| runs(&l)) { return Err("Nothing waits for this Delay.") }
    let mut up = parent;
    while up != 0 {
        let (over, i) = locate(lines, up, 0).ok_or("That line is no longer in this script.")?;
        let around = under(lines, over).unwrap_or(&[]);
        if around[i].kind == WHILE { return Err("This Delay belongs to a While, which goes round again after it. A timer cannot do that.") }
        // The Else of this If does not run when the If did.
        if around[i + 1..].iter().skip(usize::from(around[i].kind == IF && around.get(i + 1).is_some_and(|e| e.kind == ELSE))).any(|l| runs(&l)) { return Err("More lines run after the block this Delay stands in, so a timer would change their order. Move those lines first.") }
        up = over;
    }
    Ok((parent, rest.iter().map(Line::count).sum()))
}
fn walk(p: &Proj, at: (i64, i64), lines: &[Line], in_loop: bool, say: &mut dyn FnMut(&Line, &str, String)) {
    let mut over: Option<&str> = None;
    for (i, l) in lines.iter().enumerate() {
        if let Some(why) = over.take_if(|_| l.enabled && l.kind != COMMENT) { say(l, "warn", format!("never runs|This never runs: {why}.")) }
        if l.kind == COMMAND && l.enabled && i > 0 {
            let prev = &lines[i - 1];
            if matches!(prev.kind, IF | ELSE) { say(l, "note", "runs every time|Runs every time: only what is inside the If depends on it.".into()) }
        }
        if !l.enabled { continue }
        if is(l, "RETURN") && i + 1 < lines.len() { over = Some("the Stop above it ends the script") }
        if is(l, "BREAK") {
            if in_loop { if i + 1 < lines.len() { over = Some("the Break above it leaves the loop") } } else { say(l, "warn", "not in a loop|Break only does something inside a While.".into()) }
        }
        // Tried on 4.3.0 in every place: a comment or a switched-off line between is enough, and the whole script stays silent.
        if l.kind == ELSE && !(i > 0 && lines[i - 1].kind == IF) { say(l, "bad", "stops the script|Nothing in this script runs, because this Else does not stand right after its If. Move it there, switch it off or delete it.".into()) }
        if l.kind == ELSE && i > 0 && lines[i - 1].kind == IF && !lines[i - 1].enabled { say(l, "note", "never runs|The If above it is switched off, so this Else does not run either.".into()) }
        if l.kind == ELSE && i > 0 && lines[i - 1].enabled && ends(&l.steps) && ends(&lines[i - 1].steps) && i + 1 < lines.len() { over = Some("both the If and the Else above it end with Stop") }
        if l.holds() && !l.steps.iter().any(|s| s.enabled && s.kind != COMMENT) {
            let what = match l.kind { ELSE => "Else", WHILE => "While", _ => "If" };
            if l.kind == WHILE || !(l.kind == IF && lines.get(i + 1).is_some_and(|e| e.kind == ELSE)) { say(l, "warn", if l.steps.iter().any(|s| s.kind != COMMENT) { format!("lines disabled|Every line inside this {what} is disabled, so it does nothing.") } else { format!("empty|There is nothing inside this {what}.") }) }
        }
        if l.kind == WHILE && !l.steps.is_empty() { loops(l, say) }
        // The sentence is Composer's and does not say it.
        if l.kind == COMMAND && p.items.by_id(l.device).is_some_and(|n| n.item_type == 8) && crate::actions::action_of(p, COMMAND, l.device, &l.display, &l.xml).is_some_and(|a| a["key"] == "room.off") { say(l, "note", "audio and video|This turns off the audio and video of the room. Lights and shades stay as they are.".into()) }
        if waits(l) > 60_000 { say(l, "warn", format!("long delay|A Delay of {} cannot be stopped once it runs. A timer can.", long(waits(l)))) }
        if l.is_test() && l.xml.trim().is_empty() { say(l, "warn", "no condition|This line has no condition.".into()) }
        let mut missing = false;
        for t in std::iter::once(l).chain(&l.expr) {
            for (d, v) in refs(t) {
                let there = if v == 0 { d == VARIABLES_AGENT || p.items.by_id(d).is_some() } else { p.vars.iter().any(|x| (x.device_id, x.variable_id) == (d, v)) };
                if !there && !missing {
                    missing = true;
                    say(l, "bad", if v == 0 { "device is gone|It uses a device that is no longer in the project.".into() } else { "variable is gone|It uses a variable that no longer exists.".into() });
                }
            }
        }
        for t in std::iter::once(l).chain(&l.expr).filter(|_| !missing) {
            let what = if ROOM_IN.captures_iter(&t.xml).any(|m| m[1].split(',').filter_map(|r| r.parse::<i64>().ok()).any(|r| r > 0 && p.items.by_id(r).is_none())) { Some("a room") } else { crate::actions::entry_gone(p, t.device, &t.xml) };
            let Some(what) = what else { continue };
            let name = what.trim_start_matches("an ").trim_start_matches("a ");
            say(l, "bad", format!("{name} is gone|It uses {what} that no longer exists."));
            break;
        }
        if let Some(why) = std::iter::once(l).chain(&l.expr).find_map(|t| dead(p, t)) { say(l, "warn", why.into()) }
        if !p.agents.mute.is_empty() && let Some(id) = announced(p, l) && let Some((_, why)) = p.agents.mute.iter().find(|m| m.0 == id) {
            say(l, "warn", format!("does nothing|This announcement {why}. Change it in Agents > Announcements."));
        }
        if at.0 == VARIABLES_AGENT && l.kind == COMMAND && let Some(c) = parse_cmdcond(&l.xml) && c.owner_type == "variable" && (l.device, c.owner.parse().unwrap_or(-1)) == at {
            say(l, "warn", "starts itself|This changes the variable that starts this script, so the script can start itself again and again.".into());
        }
        walk(p, at, &l.steps, in_loop || l.kind == WHILE, say);
    }
}
fn loops(l: &Line, say: &mut dyn FnMut(&Line, &str, String)) {
    let delay = any(&l.steps, &|s| waits(s) > 0);
    let out = any(&l.steps, &|s| is(s, "BREAK") || is(s, "RETURN"));
    let tested: Vec<(i64, i64)> = std::iter::once(l).chain(&l.expr).flat_map(refs).filter(|r| r.1 != 0).collect();
    let moves = any(&l.steps, &|s| s.kind == COMMAND && parse_cmdcond(&s.xml).is_some_and(|c| c.owner_type == "variable" && tested.contains(&(s.device, c.owner.parse().unwrap_or(-1)))));
    if !delay && !out && !moves { say(l, "warn", "no way out|This loop has no Delay and no way out. It can keep the controller busy for as long as the condition is true.".into()) }
    let mut leds = std::collections::HashSet::new();
    for s in &l.steps { s.walk(&mut |s| if s.enabled && command(s).to_ascii_uppercase().contains("LED") { leds.insert(s.device); }) }
    if leds.len() > 3 { say(l, "warn", format!("many keypads|This loop keeps changing the lights of {} keypads. That is a lot of traffic for a Zigbee network.", leds.len())) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_from;
    use crate::sample::house;

    /// An announcement nobody would hear or see.
    #[test]
    fn a_silent_announcement_is_said() {
        let mute = |x: &str| crate::actions::mute(&c4_ctx::c4_core::xml::Element::parse(x).unwrap());
        assert_eq!(mute(r#"<announcement id="1"><audio file=""/><video file="" text="" variableID="0"/><rooms/></announcement>"#), Some("has no sound and nothing to show"));
        assert_eq!(mute(r#"<announcement id="1"><audio file="bell.mp3"/><video file="" text=""/><rooms/><touchscreens/></announcement>"#), Some("has a sound, but no room to play it in"));
        assert_eq!(mute(r#"<announcement id="1"><audio file=""/><video text="Dinner"/><rooms><room id="5"/></rooms><navigators/></announcement>"#), Some("has something to show, but no screen"));
        assert_eq!(mute(r#"<announcement id="1"><audio file="bell.mp3"/><rooms><room id="5"/></rooms></announcement>"#), None);
        assert_eq!(mute(r#"<announcement id="1" name="x"/>"#), None, "an answer that says nothing about it");
        let mut p = crate::sample::others();
        let b = build_from(&p, &json!({ "device": 75, "key": "announce.run", "values": { "id": 8 } })).unwrap();
        let l = vec![Line { id: 1, ..Line::new(b.kind, b.device, b.display, b.xml) }];
        assert!(warnings(&p, 1, 1, &l).is_empty());
        std::sync::Arc::get_mut(&mut p.agents).unwrap().mute = vec![(8, "has no sound and nothing to show")];
        let w = &warnings(&p, 1, 1, &l)[0];
        assert!(w["text"].as_str().unwrap().contains("no sound and nothing to show"));
        assert_eq!(w["go"], json!({ "agent": 75, "id": 8 }), "the way to it");
    }
    #[test]
    fn mistakes_are_named() {
        let p = house(0);
        let line = |id: i64, a: Value| { let b = build_from(&p, &a).unwrap(); Line { id, ..Line::new(b.kind, b.device, b.display, b.xml) } };
        let on = |id| line(id, json!({ "device": 21, "key": "cmd:ON" }));
        let stop = |id| line(id, json!({ "device": 0, "key": "flow.stop" }));
        let test = |id, looped, steps| Line { steps, ..line(id, json!({ "device": 21, "key": "cond:LOAD_ON", "loop": looped })) };
        let delay = |id, n, u: &str| line(id, json!({ "device": 0, "key": "flow.delay", "values": { "amount": n, "unit": u } }));
        let say = |at: (i64, i64), l: Vec<Line>| warnings(&p, at.0, at.1, &l).iter().map(|w| format!("{} {}", w["step"], w["text"].as_str().unwrap())).collect::<Vec<_>>();
        let has = |v: Vec<String>, id: i64, t: &str| assert!(v.iter().any(|w| w.starts_with(&format!("{id} ")) && w.contains(t)), "{t}: {v:?}");
        let at = (21, 1);
        assert!(say(at, vec![on(1), delay(2, 5, "seconds"), on(3)]).is_empty());
        has(say(at, vec![stop(1), on(2)]), 2, "never runs");
        has(say(at, vec![test(1, false, vec![on(2)]), on(3)]), 3, "every time");
        has(say(at, vec![test(1, true, vec![on(2)])]), 1, "no way out");
        assert!(say(at, vec![test(1, true, vec![on(2), delay(3, 1, "seconds")])]).is_empty());
        has(say(at, vec![delay(1, 5, "minutes")]), 1, "timer");
        has(say(at, vec![test(1, false, vec![])]), 1, "nothing inside");
        has(say(at, vec![line(1, json!({ "device": 0, "key": "flow.break" }))]), 1, "inside a While");
        has(say(at, vec![Line { device: 999, ..on(1) }]), 1, "no longer in the project");
        has(say((100_001, 325), vec![line(1, json!({ "device": 100_001, "variable": 325, "key": "var.add", "values": { "value": 1 } }))]), 1, "again and again");
        // An Else belongs right behind its If. What is switched off does no harm.
        let other = |id, on| Line { id, enabled: on, steps: vec![delay(id + 50, 1, "seconds")], ..Line::new(ELSE, 1, "Else", "") };
        let note = |id| Line { id, ..Line::new(COMMENT, 0, "A note", "") };
        let whole = |id| test(id, false, vec![on(id + 60)]);
        assert!(say(at, vec![whole(1), other(2, true), on(3)]).iter().all(|w| w.starts_with("3 ")));
        for (l, id) in [(vec![other(2, true), on(3)], 2), (vec![whole(1), note(4), other(2, true)], 2), (vec![whole(1), Line { enabled: false, ..on(4) }, other(2, true)], 2), (vec![whole(1), other(2, false), other(3, true)], 3), (vec![Line { kind: WHILE, ..whole(1) }, other(2, true)], 2)] { has(say(at, l), id, "Nothing in this script runs") }
        assert!(!say(at, vec![whole(1), note(4), other(2, false)]).iter().any(|w| w.contains("Nothing in this script")));
        assert!(!say(at, vec![Line { enabled: false, steps: vec![other(2, true)], ..whole(1) }]).iter().any(|w| w.contains("Nothing in this script")));
        has(say(at, vec![Line { enabled: false, ..whole(1) }, other(2, true)]), 2, "does not run either");
        // What an agent no longer has.
        for (l, what) in [(line(1, json!({ "device": 70, "key": "timer.StartTimer", "values": { "timer": 5 } })), "a timer"), (line(1, json!({ "device": 72, "key": "macro.run", "values": { "id": 2 } })), "a macro"), (line(1, json!({ "device": 73, "key": "scene.ACTIVATE_SCENE", "values": { "scene": 3 } })), "a lighting scene")] {
            assert!(say(at, vec![l.clone()]).is_empty());
            let old = |x: &str| x.replace("<static>5<", "<static>6<").replace("<static>2<", "<static>7<").replace("<static>3<", "<static>8<");
            has(say(at, vec![Line { xml: old(&l.xml), ..l }]), 1, &format!("uses {what} that no longer exists"));
        }
        let q = crate::sample::others();
        let ask = |id: i64, dev: i64, xml: &str| Line { id, steps: vec![Line { id: id + 50, ..Line::new(COMMAND, 112, "", "<devicecommand><command>LOCK</command></devicecommand>") }], ..Line::new(IF, dev, "If", xml) };
        let say = |l: Vec<Line>| warnings(&q, 1, 1, &l).iter().map(|w| format!("{} {}", w["step"], w["text"].as_str().unwrap())).collect::<Vec<_>>();
        let cond = |name: &str, how: &str, p: &str, v: &str| format!("<deviceconditional owneridtype=\"\" owneriditem=\"-1\"><name>{name}</name><conditional>{how}</conditional><params><param><name>{p}</name><value type=\"STRING\"><static>{v}</static></value></param></params></deviceconditional>");
        has(say(vec![ask(1, 125, &cond("PROXIMITY_SENSOR_USER_PRESENT", "", "", ""))]), 1, "never true");
        has(say(vec![ask(1, 107, &cond("IF_HVAC_STATE", "", "MODE", "Heat"))]), 1, "never true");
        has(say(vec![ask(1, 10, &cond("CurrentVol", "EQUAL", "SETTING", "40"))]), 1, "never true");
        let ours = crate::actions::build(&q, 10, None, "room.volume", &json!({ "logic": "EQUAL", "level": 40 }), false).unwrap().xml;
        assert!(say(vec![ask(1, 10, &ours)]).is_empty());
        let key = |word: &str| Line { id: 1, ..Line::new(COMMAND, 10, "", format!("<devicecommand><command>{word}</command></devicecommand>")) };
        has(say(vec![key("PROGRAM_LISTEN")]), 1, "nothing happens");
        assert!(say(vec![key("LISTEN_BUTTON")]).is_empty());
        has(say(vec![ask(1, 119, &cond("CURRENT_ARM_STATUS", "NOT_EQUAL", "ARM_STATUS", "ARMED:"))]), 1, "ignores the \"not\"");
        assert!(say(vec![ask(1, 119, &cond("CURRENT_ARM_STATUS", "EQUAL", "ARM_STATUS", "ARMED:"))]).is_empty());
        // Buttons, rooms and what a driver picked.
        has(say(vec![ask(1, 103, &cond("BUTTON_PRESSED", "", "BUTTON_ID", "9"))]), 1, "uses a button that no longer exists");
        assert!(say(vec![ask(1, 103, &cond("BUTTON_PRESSED", "", "BUTTON_ID", "2"))]).is_empty());
        has(say(vec![ask(1, 76, &cond("WAKEUP_ENABLED", "", "ROOMID", "99"))]), 1, "uses a room that no longer exists");
        let follow = |lamp: &str| Line { id: 1, ..Line::new(COMMAND, 164, "", format!("<devicecommand><command>Follow</command><params><param><name>Lamp</name><value type=\"STRING\"><static>{lamp}</static></value></param></params></devicecommand>")) };
        assert!(say(vec![follow("113")]).is_empty());
        has(say(vec![follow("998")]), 1, "a device or room that no longer exists");
        // A counter is a way out.
        let say = |at: (i64, i64), l: Vec<Line>| warnings(&p, at.0, at.1, &l);
        let count = Line { steps: vec![line(2, json!({ "device": 100_001, "variable": 325, "key": "var.add", "values": { "value": 1 } }))], ..line(1, json!({ "device": 100_001, "variable": 325, "key": "var.is", "values": { "op": "<", "value": 5 }, "loop": true })) };
        assert!(say(at, vec![count]).is_empty());
    }
}
