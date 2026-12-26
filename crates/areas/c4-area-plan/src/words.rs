//! What the people who live in a house read about a button: what it does, in words with nothing technical in them.
//! What only matters to the program (variables, timers, waiting) is left out. Whoever wants to say it better writes it
//! into the plan: `in words` of a button or a scene goes before everything here.

use crate::look::{long, test, time, when, Names};
use crate::writer::{list, or, pairs, say, st, KEY_IS};
use c4_ctx::Value;

/// What is known about the house beside its plan: every light with its room, and those that can be dimmed.
#[derive(Default)]
pub struct Lights { pub all: Vec<(String, String)>, pub dims: Vec<String> }

/// "Cans, Pendants and Sconces".
pub fn together(v: &[String]) -> String {
    match v { [] => String::new(), [one] => one.clone(), [first @ .., last] => format!("{} and {last}", first.join(", ")) }
}
/// The same with an article for the first: "the Cans and Pendants".
fn with_the(v: &[String]) -> String { v.split_first().map_or(String::new(), |(a, rest)| together(&std::iter::once(the(a)).chain(rest.iter().cloned()).collect::<Vec<_>>())) }
/// "the Front Door", "Maria's Shades".
fn the(name: &str) -> String { let low = name.to_lowercase(); if low.starts_with("the ") || ["'s ", "\u{2019}s "].iter().any(|s| low.split(' ').next().is_some_and(|w| format!("{w} ").ends_with(s))) { name.into() } else { format!("the {name}") } }
/// "Under Cabinet lights": some names do not say that they are lights.
fn lit(name: &str) -> String {
    const SAYS: [&str; 22] = ["can", "light", "lamp", "pendant", "sconce", "chandelier", "downlight", "spot", "spotlight", "lantern", "strip", "led", "bulb", "track", "flood", "floodlight", "uplight", "nightlight", "candle", "fan", "fixture", "lighting"];
    if name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| SAYS.contains(&w) || SAYS.contains(&w.trim_end_matches('s'))) { name.into() } else { format!("{name} lights") }
}
/// "in the Kitchen", "in Bedroom 2", "upstairs".
fn place(room: &str) -> String {
    let low = room.trim().to_lowercase();
    if ["upstairs", "downstairs", "outside", "everywhere"].contains(&low.as_str()) { return low }
    if low.contains("'s") || low.contains('\u{2019}') || low.ends_with(|c: char| c.is_ascii_digit()) { format!("in {}", room.trim()) } else { format!("in the {}", room.trim()) }
}
/// "in the Kitchen, Hall and Office", or how many there are.
fn places(rooms: &[String]) -> String {
    match rooms.split_first() { None => String::new(), Some((a, rest)) if rest.len() < 6 => format!(" {}", together(&std::iter::once(place(a)).chain(rest.iter().cloned()).collect::<Vec<_>>())), _ => format!(" in {} rooms", rooms.len()) }
}
fn capital(t: &str) -> String { let mut c = t.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()) }
fn sentence(t: &str) -> String { let t = t.trim(); if t.is_empty() { String::new() } else { format!("{}{}", capital(t), if t.ends_with(['.', '!', '?']) { "" } else { "." }) } }

/// A level of the plan as a part of the light: 0 is off. None: it is just on.
fn level(v: &Value) -> Option<i64> {
    let n = v.as_f64().map(|n| n as i64).or_else(|| { let t = say(v); if t.eq_ignore_ascii_case("off") { Some(0) } else { t.trim_end_matches('%').trim().parse().ok() } })?;
    (n < 100).then_some(n.max(0))
}
/// A light in a sentence: how it is called there, its full name, and how bright it gets. 0 is off, None is just on.
struct Lit { name: String, full: String, room: String, to: Option<i64> }
/// "sets the Cans to 60% and turns the Sconces off". Of many, how many there are and where.
fn lights(all: &[Lit], known: &Lights) -> String {
    let some = |f: &dyn Fn(Option<i64>) -> bool| -> Vec<&Lit> { all.iter().filter(|l| f(l.to)).collect() };
    let (off, on) = (some(&|t| t == Some(0)), some(&|t| t != Some(0)));
    let rooms = |v: &[&Lit]| { let mut r: Vec<String> = vec![]; for l in v { if !r.contains(&l.room) { r.push(l.room.clone()) } } r };
    let names = |v: &[&Lit]| with_the(&v.iter().map(|l| l.name.clone()).collect::<Vec<_>>());
    let many = all.len() > 5;
    let up: Vec<String> = if on.is_empty() { vec![] } else if many && on.len() > 4 { vec![format!("sets {} lights{}", on.len(), places(&rooms(&on)))] } else {
        let (full, mut dim) = (some(&|t| t.is_none()), some(&|t| t.is_some_and(|n| n > 0)));
        dim.sort_by_key(|l| -l.to.unwrap_or(0));
        // The same level is said once: "sets the Cans and Pendants to 40%, the Sconces to 20%".
        let mut levels: Vec<(i64, Vec<&Lit>)> = vec![];
        for l in dim { let n = l.to.unwrap_or(0); match levels.last_mut().filter(|x| x.0 == n) { Some(x) => x.1.push(l), None => levels.push((n, vec![l])) } }
        let dim: Vec<String> = levels.iter().map(|(n, v)| format!("{} to {n}%", names(v))).collect();
        [(!full.is_empty()).then(|| format!("turns {} on", names(&full))), (!dim.is_empty()).then(|| format!("sets {}", together(&dim)))].into_iter().flatten().collect()
    };
    let down: Vec<String> = if off.is_empty() { vec![] } else if many && off.len() > 4 {
        let has = |f: &str| off.iter().any(|l| l.full.eq_ignore_ascii_case(f));
        let there = rooms(&off);
        // When nothing is left on in a room, nobody has to count.
        let whole = there.iter().all(|r| known.all.iter().filter(|f| f.1 == *r).all(|f| has(&f.0)));
        vec![if !known.all.is_empty() && known.all.iter().all(|f| has(&f.0)) { "turns every light in the house off".into() } else if whole && !known.all.is_empty() { format!("turns the lights off{}", places(&there)) } else { format!("turns {} lights off{}", off.len(), places(&there)) }]
    } else { vec![format!("turns {} off", names(&off))] };
    // What most of it is about comes first.
    let v = if many && off.len() > on.len() { [down, up] } else { [up, down] };
    together(&v.concat())
}
fn find<'a>(plan: &'a Value, part: &str, name: &str) -> Option<&'a Value> { list(&plan[part]).iter().find(|s| st(s, "name").eq_ignore_ascii_case(name.trim())) }
/// The lights of a scene. A light of `room` goes by its short name.
fn members(s: &Value, room: &str, n: &Names) -> Vec<Lit> { pairs(&s["lights"]).map(|(l, v)| { let full = n.full(l, "").unwrap_or(l); Lit { name: lit(&n.said(l, room)), full: full.to_string(), room: n.room(full).to_string(), to: level(v) } }).collect() }
/// What a scene does. In somebody's own words when the plan has them.
pub fn scene(s: &Value, room: &str, n: &Names, known: &Lights) -> String {
    let own = st(s, "in words");
    if own.trim().is_empty() { sentence(&lights(&members(s, room, n), known)) } else { sentence(&own) }
}
fn scene_part(name: &str, to: &str, room: &str, h: &Home) -> String {
    let (n, plan) = (h.n, h.plan);
    let Some(s) = find(plan, "scenes", name) else { return format!("starts {name}") };
    if to == "off" { return format!("turns the lights of {name} off") }
    let own = st(s, "in words");
    if own.trim().is_empty() { lights(&members(s, room, n), h.known) } else { own.trim().trim_end_matches('.').to_string() }
}

/// "it is night", "the Garage Door is open", "Away is on". None when it takes too many words.
fn condition(v: &Value, room: &str, n: &Names, plan: &Value) -> Option<String> {
    let mut t = test(v, room, n);
    let groups = v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice);
    for d in groups.iter().flat_map(pairs).map(|x| x.0).filter(|k| n.full(k, room).is_some()) { let name = n.said(d, room); t = t.replacen(&name, &the(&name), 1) }
    for x in list(&plan["variables"]).iter().filter(|x| st(x, "kind") == "yes/no") {
        for (is, says) in [("True", "on"), ("False", "off")] { let name = st(x, "name"); t = t.replace(&format!("{name} is {is}"), &format!("{name} is {says}")) }
    }
    (!t.is_empty() && t.len() <= 60).then_some(t)
}

/// The house that the sentences are about.
struct Home<'a> { plan: &'a Value, n: &'a Names, known: &'a Lights }
/// "the music and TV", as far as these rooms have them.
fn playing(rooms: &[String], plan: &Value) -> String {
    let has = |k: &str| rooms.iter().any(|r| pairs(&plan["rooms"]).any(|(n, u)| n.eq_ignore_ascii_case(r) && !u[k].is_null()));
    match (has("listen"), has("watch")) { (true, true) => "the music and TV", (true, false) => "the music", (false, true) => "the TV", _ => "what is playing" }.into()
}
/// What goes into the sentence, in the order it comes. Lights and rooms that go together are told together.
enum Part { Text(String), Lights(Vec<Lit>), Quiet(Vec<String>), Scene(String, String) }

/// What the steps do that somebody in the house would notice: "turns the Cans off", "locks the Front Door".
fn steps(v: &Value, room: &str, h: &Home, deep: usize, out: &mut Vec<String>) {
    if deep > 5 { return }
    let mut parts = vec![];
    walk(v, room, h, deep, &mut parts);
    // A big scene among other things goes by its name. What it does stands with the scenes, and with the buttons that do only that.
    let alone = parts.len() == 1 && deep == 0;
    for p in parts {
        let t = match p {
            Part::Text(t) => t,
            Part::Scene(name, to) => { let t = scene_part(&name, &to, room, h); if to == "on" && !alone && t.chars().count() > 70 { format!("sets the scene {name}") } else { t } }
            Part::Lights(l) => lights(&l, h.known),
            Part::Quiet(r) => {
                let all: Vec<&String> = pairs(&h.plan["rooms"]).filter(|(_, u)| !u["listen"].is_null() || !u["watch"].is_null()).map(|x| x.0).collect();
                let every = all.len() > 1 && all.iter().all(|a| r.iter().any(|x| x.eq_ignore_ascii_case(a)));
                format!("turns off {}{}", playing(&r, h.plan), if every { " everywhere".into() } else { places(&r) })
            }
        };
        if !t.is_empty() && !out.contains(&t) { out.push(t) }
    }
}
fn walk(v: &Value, room: &str, h: &Home, deep: usize, out: &mut Vec<Part>) {
    let (n, plan) = (h.n, h.plan);
    for s in list(v) {
        let has = |k: &str| s[k].as_str().map(str::to_string);
        let to = or(s, "to", "on").to_lowercase();
        let inner = |v: &Value, room: &str| { let mut o = vec![]; steps(v, room, h, deep + 1, &mut o); o };
        if let (Some(l), true, true) = (has("light"), s["warmth"].is_null(), to != "toggle") {
            let full = n.full(&l, room).unwrap_or(&l).to_string();
            let one = Lit { name: lit(&n.said(&l, room)), room: n.room(&full).to_string(), full, to: level(&if s["to"].is_null() { Value::from("on") } else { s["to"].clone() }) };
            // The same light once more is something new: it goes on, and off again.
            match out.iter_mut().rev().find_map(|p| match p { Part::Lights(v) => Some(v), _ => None }).filter(|v| !v.iter().any(|x| x.full == one.full)) { Some(v) => v.push(one), None => out.push(Part::Lights(vec![one])) }
            continue;
        }
        if let Some(r) = has("room off").or_else(|| has("room").filter(|_| s["watch"].is_null() && s["listen"].is_null() && s["press"].is_null())) {
            match out.iter_mut().find_map(|p| match p { Part::Quiet(v) => Some(v), _ => None }) { Some(v) => if !v.contains(&r) { v.push(r) }, None => out.push(Part::Quiet(vec![r])) }
            continue;
        }
        let mut say = |t: String| out.push(Part::Text(t));
        if !s["if"].is_null() {
            let (a, b, c) = (inner(&s["then"], room), inner(&s["else"], room), condition(&s["if"], room, n, plan));
            match (a.is_empty(), b.is_empty()) {
                (true, true) => {}
                (false, false) if a == b => say(together(&a)),
                (false, false) => say(match c { Some(c) => format!("{} if {c}, otherwise {}", together(&a), together(&b)), None => format!("{}, or {}, whichever fits at that moment", together(&a), together(&b)) }),
                (false, true) => say(match c { Some(c) => format!("{} if {c}", together(&a)), None => format!("{} when it fits", together(&a)) }),
                (true, false) => say(match c { Some(c) => format!("{} unless {c}", together(&b)), None => format!("{} when it fits", together(&b)) }),
            }
        } else if !s["while"].is_null() { for t in inner(&s["do"], room) { say(t) } }
        else if let Some(l) = has("light") { let name = the(&lit(&n.said(&l, room))); say(if s["warmth"].is_null() { format!("turns {name} on or off") } else { format!("changes the white of {name}") }) }
        else if let Some(c) = has("scene") { out.push(Part::Scene(c, to)) }
        else if let Some(r) = has("room") {
            let what = |k: &str| has(k).map(|d| n.said(&d, &r));
            if let Some(d) = what("watch") { say(format!("turns on {} {}", the(&d), place(&r))) } else if let Some(d) = what("listen") { say(format!("plays {} {}", the(&d), place(&r))) }
        } else if let Some(d) = has("device") {
            let c = st(s, "command").to_lowercase().replace('_', " ");
            const DOES: [(&str, &str); 12] = [("open", "opens"), ("close", "closes"), ("unlock", "unlocks"), ("lock", "locks"), ("stop", "stops"), ("up", "raises"), ("down", "lowers"), ("toggle", "switches"), ("on", "turns on"), ("off", "turns off"), ("play", "plays"), ("pause", "pauses")];
            if let Some((_, w)) = DOES.iter().find(|x| c.split_whitespace().any(|w| w == x.0)) { say(format!("{w} {}", the(&n.said(&d, room)))) }
        } else if let Some(m) = has("macro") { if let (Some(m), true) = (find(plan, "macros", &m), deep < 5) { walk(&m["do"], room, h, deep + 1, out) } }
        else if let Some(t) = has("timer").filter(|_| matches!(or(s, "to", "restart").as_str(), "restart" | "start")).and_then(|t| find(plan, "timers", &t)) {
            // What comes when the time is up.
            let mut later = inner(&t["do"], room);
            for x in list(&plan["scripts"]).iter().filter(|x| st(&x["when"], "timer").eq_ignore_ascii_case(&st(t, "name"))) { later.extend(inner(&x["do"], room)) }
            let after = ["hours", "minutes", "seconds"].iter().zip([3600.0, 60.0, 1.0]).map(|(k, f)| t[*k].as_f64().unwrap_or(0.0) * f).sum::<f64>();
            if !later.is_empty() && after > 0.0 { say(format!("{} later {}", long(&Value::from(after)), together(&later))) }
        }
        else if let Some(m) = has("media scene") { say(match to.as_str() { "off" => format!("stops the music of {m}"), "toggle" => format!("starts or stops the music of {m}"), _ => format!("starts the music of {m}") }) }
        else if let Some(a) = has("announce") { say(format!("announces \u{201c}{a}\u{201d}")) }
        else if has("send").is_some() { say("sends a message to your phone".into()) }
        else if let Some(r) = has("wake up") { say(match to.as_str() { "off" => format!("switches off the wake-up {}", place(&r)), "sleep" => format!("lets the lights {} go down slowly", place(&r)), "now" => format!("starts the wake-up {}", place(&r)), _ => format!("switches on the wake-up {}", place(&r)) }) }
    }
}
/// More than a handful is a list nobody reads.
fn short_list(v: &[String]) -> String { if v.len() > 5 { format!("{}, and more", v[..4].join(", ")) } else { together(v) } }

/// Something that happens without a button. `full`: the device that starts it; empty when it is the clock.
pub struct Alone { pub when: String, pub text: String, pub full: String }
/// "Somebody Walked By" is the name of an event: "somebody walked by".
fn lower(e: &str) -> String { e.split(' ').map(|w| if w.chars().filter(|c| c.is_uppercase()).count() == 1 { w.to_lowercase() } else { w.to_string() }).collect::<Vec<_>>().join(" ") }
/// What has to happen first, and in which device.
fn begins(w: &Value, n: &Names) -> (String, String) {
    let Some(d) = w["device"].as_str() else { return (String::new(), w["scene"].as_str().map_or_else(|| when(w, n).1, |s| format!("When the scene {s} is {}", if st(w, "is") == "inactive" { "over" } else { "set" }))) };
    let (full, e) = (n.full(d, "").unwrap_or(d).to_string(), st(w, "event"));
    let says = if e.to_lowercase().contains("motion") && !e.to_lowercase().contains("no motion") && full.contains('/') && !e.to_lowercase().contains("stop") { format!("When there is motion {}", place(n.room(&full))) }
        else if e.starts_with(char::is_lowercase) { format!("When {} {e}", the(&n.said(d, ""))) } else { format!("{}: {}", n.said(d, ""), lower(&e)) };
    (full, says)
}

/// What happens without anybody pressing a button: when, and what. Only what somebody in the house notices.
pub fn alone(plan: &Value, n: &Names, known: &Lights) -> Vec<Alone> {
    let h = &Home { plan, n, known };
    let mut out = vec![];
    let mut add = |(full, when): (String, String), v: Vec<String>| if !v.is_empty() { out.push(Alone { when, text: sentence(&short_list(&v)), full }) };
    for s in list(&plan["schedules"]) {
        let mut v = vec![];
        steps(&s["do"], "", h, 0, &mut v);
        for x in list(&plan["scripts"]).iter().filter(|x| st(&x["when"], "schedule").eq_ignore_ascii_case(&st(s, "name"))) { steps(&x["do"], "", h, 0, &mut v) }
        add((String::new(), time(s)), v);
    }
    for s in list(&plan["scripts"]) {
        let w = &s["when"];
        // Schedules stand above, a key is on its keypad, and what a variable does is only for the program. The end of a
        // timer is told where it starts.
        if ["schedule", "key", "variable", "timer", "macro", "button"].iter().any(|k| !w[*k].is_null()) { continue }
        let mut v = vec![];
        steps(&s["do"], "", h, 0, &mut v);
        add(begins(w, n), v);
    }
    out
}

/// What a button does, one line for every way to press it: "" for a simple press, "Tap twice" and so on.
pub fn button(b: &Value, name: &str, full: &str, n: &Names, plan: &Value, known: &Lights) -> Vec<(String, String)> {
    let h = &Home { plan, n, known };
    let room = n.room(full);
    let how = |is: &str| match is { "tapped" | "pressed" | "" => "", "tapped twice" => "Tap twice", "tapped three times" => "Tap three times", "released" => "When you let go", _ => "" };
    let own = st(b, "in words");
    let mut out: Vec<(String, Vec<String>)> = vec![];
    if !own.trim().is_empty() { return vec![(String::new(), sentence(&own))] }
    // A key can also be about something that is no light: a fan, a fireplace.
    let light = |k: &str| b[k].as_str().map(|l| { let name = n.said(l, room); the(&if n.full(l, room).is_some_and(|f| known.all.iter().any(|a| a.0 == f)) { lit(&name) } else { name }) });
    let dim = ["toggle", "on"].iter().find_map(|k| n.full(b[*k].as_str()?, room)).is_some_and(|l| known.dims.iter().any(|d| d == l));
    if let Some(l) = light("toggle") { out.push(("".into(), vec![format!("turns {l} on and off")])) }
    else if let Some(l) = light("on") { out.push(("".into(), vec![format!("turns {l} on")])) }
    else if let Some(l) = light("off") { out.push(("".into(), vec![format!("turns {l} off")])) }
    else if let Some(s) = b["scene"].as_str() { out.push(("".into(), vec![scene_part(s, "on", room, h)])) }
    else if let Some(s) = b["scene off"].as_str() { out.push(("".into(), vec![scene_part(s, "off", room, h)])) }
    else if let Some(s) = b["scene toggle"].as_str() { out.push(("".into(), vec![format!("{}. Press it again to turn them off", scene_part(s, "on", room, h))])) }
    let mut more = |is: String, v: &Value| {
        let mut t = vec![];
        steps(v, room, h, 0, &mut t);
        let is = how(&is).to_string();
        match out.iter_mut().find(|o| o.0 == is) { Some(o) => for x in t { if !o.1.contains(&x) { o.1.push(x) } }, None => out.push((is, t)) }
    };
    if !b["do"].is_null() { more(or(b, "when", KEY_IS[1]), &b["do"]) }
    // Scripts that this button starts belong to it.
    for s in list(&plan["scripts"]) {
        let w = &s["when"];
        if st(w, "key").eq_ignore_ascii_case(name) && n.full(&st(w, "on"), "") == Some(full) { more(or(w, "is", KEY_IS[1]), &s["do"]) }
    }
    out.sort_by_key(|o| ["", "Tap twice", "Tap three times", "When you let go"].iter().position(|w| *w == o.0));
    let mut all: Vec<(String, String)> = out.into_iter().map(|(is, v)| {
        let hold = if is.is_empty() && dim { " Hold to dim." } else { "" };
        let t = sentence(&short_list(&v));
        (is, if t.is_empty() { t } else { format!("{t}{hold}") })
    }).filter(|x| !x.1.is_empty()).collect();
    if all.is_empty() { all.push((String::new(), if b["do"].is_null() && b.as_object().is_none_or(|o| !o.keys().any(|k| k.starts_with("scene") || ["toggle", "on", "off"].contains(&k.as_str()))) { "Not in use yet.".into() } else { format!("Starts {name}.") })) }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there(f: &str) -> (String, String) { (f.into(), f.split('/').next().unwrap().into()) }
    use c4_ctx::json;

    #[test]
    fn buttons_in_plain_words() {
        let plan = json!({
            "floors": [{ "name": "Main", "rooms": ["Kitchen", "Hall", "Bedroom 2", "Garage"] }],
            "devices": [{ "name": "Cans", "room": "Kitchen" }, { "name": "Pendants", "room": "Kitchen" }, { "name": "Keypad", "room": "Hall" }, { "name": "Cans", "room": "Hall" }, { "name": "Lamp", "room": "Bedroom 2" }, { "name": "Front Door", "room": "Hall" }, { "name": "Garage Door", "room": "Garage" }],
            "scenes": [{ "name": "Dinner", "lights": { "Kitchen/Cans": 40, "Kitchen/Pendants": 100, "Hall/Cans": 0 } }, { "name": "Goodnight", "lights": { "Kitchen/Cans": 0, "Kitchen/Pendants": "off", "Hall/Cans": 0, "Bedroom 2/Lamp": 0, "A/1": 0, "A/2": 0 } }, { "name": "Movie", "lights": {}, "in words": "the lights go down for a film" }],
            "macros": [{ "name": "Shut", "do": [{ "device": "Garage/Garage Door", "command": "close" }] }],
            "scripts": [{ "when": { "key": "Away", "on": "Hall/Keypad", "is": "tapped twice" }, "do": [{ "send": "Left" }] }],
        });
        let n = Names::new(&plan);
        let known = Lights { all: ["Kitchen/Cans", "Kitchen/Pendants", "Hall/Cans", "Bedroom 2/Lamp"].map(there).to_vec(), dims: vec!["Kitchen/Pendants".into()] };
        let says = |b: Value| button(&b, &st(&b, "name"), "Hall/Keypad", &n, &plan, &known).into_iter().map(|(a, t)| if a.is_empty() { t } else { format!("{a}: {t}") }).collect::<Vec<_>>().join(" | ");
        assert_eq!(says(json!({ "name": "Pendants", "toggle": "Kitchen/Pendants" })), "Turns the Kitchen Pendants on and off. Hold to dim.");
        assert_eq!(says(json!({ "name": "Cans", "off": "Cans" })), "Turns the Cans off.");
        assert_eq!(says(json!({ "name": "Dinner", "scene": "Dinner" })), "Turns the Kitchen Pendants on, sets the Kitchen Cans to 40% and turns the Cans off.");
        assert_eq!(says(json!({ "name": "Night", "scene": "Goodnight" })), "Turns every light in the house off.");
        assert_eq!(says(json!({ "name": "Film", "scene": "Movie" })), "The lights go down for a film.");
        // What only the program needs to know is not in it, and a script on the same button is.
        assert_eq!(says(json!({ "name": "Away", "do": [{ "set": "Away", "to": "yes" }, { "wait": 5 }, { "device": "Hall/Front Door", "command": "lock" }, { "macro": "Shut" }, { "scene": "Goodnight" }] })), "Locks the Front Door, closes the Garage Door and turns every light in the house off. | Tap twice: Sends a message to your phone.");
        assert_eq!(says(json!({ "name": "Lamp", "do": [{ "if": { "time": "night" }, "then": [{ "light": "Bedroom 2/Lamp", "to": 20 }], "else": [{ "light": "Bedroom 2/Lamp", "to": "on" }] }] })), "Sets the Bedroom 2 Lamp to 20% if it is night, otherwise turns the Bedroom 2 Lamp on.");
        assert_eq!(says(json!({ "name": "Out", "do": [{ "light": "Cans", "to": "off" }, { "wait": 2 }, { "light": "Kitchen/Cans", "to": "off" }, { "light": "Bedroom 2/Lamp", "to": 30 }] })), "Sets the Bedroom 2 Lamp to 30% and turns the Cans and Kitchen Cans off.");
        assert_eq!(says(json!({ "name": "Count", "do": [{ "set": "Guests", "add": 1 }] })), "Starts Count.");
        assert_eq!(says(json!({ "name": "Spare" })), "Not in use yet.");
        assert_eq!(says(json!({ "name": "Away", "do": [{ "set": "Away", "to": "yes" }], "in words": "Press it when you leave" })), "Press it when you leave.");
        // Many lights: what stays on by name, the rest by its rooms.
        let far = |v: &[(&str, i64)]| v.iter().map(|(f, l)| Lit { name: lit(&short(f)), full: f.to_string(), room: there(f).1, to: Some(*l).filter(|l| *l < 100) }).collect::<Vec<_>>();
        fn short(f: &str) -> String { f.replace('/', " ") }
        let set = far(&[("Kitchen/Cans", 0), ("Kitchen/Pendants", 0), ("Kitchen/Under Cabinet", 10), ("Den/Cans", 0), ("Den/Lamp", 0), ("Hall/Cans", 5), ("Office/Cans", 0)]);
        let all = Lights { all: ["Kitchen/Cans", "Kitchen/Pendants", "Kitchen/Under Cabinet", "Den/Cans", "Den/Lamp", "Hall/Cans", "Office/Cans"].map(there).to_vec(), ..Lights::default() };
        assert_eq!(lights(&set, &all), "turns 5 lights off in the Kitchen, Den and Office and sets the Kitchen Under Cabinet lights to 10% and the Hall Cans to 5%");
        assert_eq!(lights(&far(&[("Den/Cans", 40), ("Den/Lamp", 40), ("Hall/Cans", 100)]), &all), "turns the Hall Cans on and sets the Den Cans and Den Lamp to 40%");
        // Rooms that are switched off one after the other are one thing.
        let house = json!({ "rooms": { "Kitchen": { "listen": "Amp:1" }, "Den": { "watch": "TV", "listen": "Amp:2" }, "Patio": { "listen": "Amp:3" } } });
        let off = |r: &[&str]| { let mut o = vec![]; steps(&Value::from(r.iter().map(|r| json!({ "room off": r })).collect::<Vec<_>>()), "", &Home { plan: &house, n: &n, known: &all }, 0, &mut o); o.join(" | ") };
        assert_eq!((off(&["Kitchen", "Patio"]), off(&["Kitchen", "Den", "Patio"])), ("turns off the music in the Kitchen and Patio".into(), "turns off the music and TV everywhere".into()));
        assert_eq!([place("Kitchen"), place("Bedroom 2"), place("Maria's Room"), place("Outside")], ["in the Kitchen", "in Bedroom 2", "in Maria's Room", "outside"]);
    }

    #[test]
    fn what_happens_by_itself() {
        let plan = json!({
            "devices": [{ "name": "Cans", "room": "Hall" }, { "name": "Motion", "room": "Hall" }, { "name": "Door", "room": "Garage" }],
            "variables": [{ "name": "Away", "kind": "yes/no" }],
            "schedules": [{ "name": "Evening", "at": "sunset", "minutes": 10, "do": [{ "if": { "Away": "no" }, "then": [{ "light": "Hall/Cans", "to": 40 }] }] }, { "name": "Nothing to see", "at": "07:00", "do": [{ "set": "Away", "to": "no" }] }],
            "timers": [{ "name": "Off again", "minutes": 3, "do": [{ "light": "Hall/Cans", "to": 0 }] }, { "name": "Open", "minutes": 10, "do": [{ "if": { "Garage/Door": "is open" }, "then": [{ "send": "Left open" }] }] }],
            "scripts": [{ "when": { "device": "Garage/Door", "event": "The Title Ended By HDMI" }, "do": [{ "light": "Hall/Cans", "to": 5 }] }, { "when": { "device": "Hall/Motion", "event": "senses motion" }, "do": [{ "light": "Hall/Cans", "to": 60 }, { "timer": "Off again" }] }, { "when": { "device": "Garage/Door", "event": "opens" }, "do": [{ "timer": "Open" }] }, { "when": { "variable": "Away" }, "do": [{ "light": "Hall/Cans" }] }],
        });
        let v: Vec<String> = alone(&plan, &Names::new(&plan), &Lights::default()).into_iter().map(|a| format!("{}: {}", a.when, a.text)).collect();
        assert_eq!(v, ["10 minutes after sunset, every day: Sets the Hall Cans to 40% if Away is off.", "Garage Door: the title ended by HDMI: Sets the Hall Cans to 5%.", "When there is motion in the Hall: Sets the Hall Cans to 60% and 3 minutes later turns the Hall Cans off.", "When the Garage Door opens: 10 minutes later sends a message to your phone if the Garage Door is open."]);
    }
}
