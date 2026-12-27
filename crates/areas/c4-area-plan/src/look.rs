//! A plan as a person reads it: the house room by room, what is joined to what, and everything that should happen in
//! it, in plain words. This works for a plan that is not right yet too: it then says at which device something is wrong.

use crate::writer::{agents::{millis, STARTS}, apart, list, or, pairs, say, st, Written, KEY_IS, OPS};
use crate::{blueprint, example::Here, papers::Numbers, ports, racks, words};
use c4_ctx::{c4_core::redact, json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// Devices by every name a plan may call them.
#[derive(Default)]
pub(crate) struct Names { by: HashMap<String, Vec<String>>, /** The room and the own name of each: both may have a slash in them. */ parts: HashMap<String, (String, String)> }

impl Names {
    pub(crate) fn new(plan: &Value) -> Names {
        let (mut by, mut parts): (HashMap<String, Vec<String>>, HashMap<String, (String, String)>) = Default::default();
        for d in list(&plan["devices"]) {
            let full = format!("{}/{}", st(d, "room"), st(d, "name"));
            parts.insert(full.clone(), (st(d, "room"), st(d, "name")));
            for k in [full.clone(), st(d, "name"), st(d, "key")] {
                let v = by.entry(k.to_lowercase()).or_default();
                if !k.is_empty() && !v.contains(&full) { v.push(full.clone()) }
            }
        }
        Names { by, parts }
    }
    /// The full name of a device: "Kitchen/Cans" for "Cans" on a keypad in the kitchen.
    pub(crate) fn full(&self, name: &str, room: &str) -> Option<&str> {
        let near = self.by.get(&format!("{room}/{name}").to_lowercase());
        match near.or_else(|| self.by.get(&name.to_lowercase())).map(Vec::as_slice) { Some([one]) => Some(one), _ => None }
    }
    /// For a sentence: "Kitchen Cans", or "Cans" when the sentence is about the kitchen anyway.
    pub(crate) fn said(&self, name: &str, room: &str) -> String { self.short(self.full(name, room).unwrap_or(name), room) }
    /// The room of a device, by its full name.
    pub(crate) fn room<'a>(&'a self, full: &'a str) -> &'a str { self.parts.get(full).map_or_else(|| full.split('/').next().unwrap_or(""), |p| &p.0) }
    pub(crate) fn short(&self, full: &str, room: &str) -> String { match self.parts.get(full) { Some((r, n)) => brief(r, n, room), None => short(full, room) } }
    /// "Kitchen/TV:HDMI 1" as the device and its connection, see [`apart`].
    fn apart<'t>(&self, s: &'t str, room: &str) -> (&'t str, &'t str) { apart(s, |t| [format!("{room}/{t}"), t.to_string()].iter().any(|k| self.by.contains_key(&k.to_lowercase()))) }
}
pub(crate) fn brief(room: &str, name: &str, near: &str) -> String { if room.eq_ignore_ascii_case(near) || name.to_lowercase().starts_with(&room.to_lowercase()) { name.into() } else { format!("{room} {name}") } }

/// The room and the own name of a device that [`look`] told: either may have a slash in it.
pub(crate) fn parted<'v>(d: Option<&'v Value>, full: &'v str) -> (&'v str, &'v str) {
    let t = |k: &str| d.and_then(|d| d[k].as_str()).filter(|t| !t.is_empty());
    match (t("room"), t("name")) { (Some(r), Some(n)) => (r, n), _ => full.split_once('/').unwrap_or(("", full)) }
}
/// The same as one name for a sentence: "Kitchen Cans".
pub(crate) fn whole(d: Option<&Value>, full: &str) -> String { match parted(d, full) { ("", n) => n.into(), (r, n) => brief(r, n, "") } }
/// Every device that [`look`] told, by its full name.
pub(crate) fn devices(look: &Value) -> HashMap<&str, &Value> { list(&look["floors"]).iter().flat_map(|f| list(&f["rooms"])).flat_map(|r| list(&r["devices"])).filter_map(|d| Some((d["full"].as_str()?, d))).collect() }

/// "Kitchen/Cans" in a sentence, without the room when it is about that room, or when the name says it already.
pub(crate) fn short(full: &str, room: &str) -> String {
    match full.split_once('/') { Some((r, n)) => brief(r, n, room), None => full.into() }
}

/// 19:30 as somebody says it here.
fn clock(t: &str) -> String {
    let hm = t.trim().split_once(':').and_then(|(h, m)| Some((h.trim().parse::<u32>().ok().filter(|h| *h < 24)?, m.trim().parse::<u32>().ok().filter(|m| *m < 60)?)));
    hm.map_or(t.trim().into(), |(h, m)| format!("{}:{m:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }))
}
/// 150 seconds as "2 minutes 30 seconds".
pub(crate) fn long(v: &Value) -> String {
    let Some(s) = say(v).parse::<f64>().ok() else { return format!("{} seconds", say(v)) };
    let many = |n: f64, w: &str| format!("{n} {w}{}", if n == 1.0 { "" } else { "s" });
    let (h, m, rest) = ((s / 3600.0).floor(), (s % 3600.0 / 60.0).floor(), (s % 60.0 * 1000.0).round() / 1000.0);
    let v: Vec<String> = [(h, "hour"), (m, "minute"), (rest, "second")].iter().filter(|x| x.0 > 0.0).map(|(n, w)| many(*n, w)).collect();
    if v.is_empty() { "0 seconds".into() } else { v.join(" ") }
}
fn all_of(v: &Value) -> Vec<String> { match v { Value::Array(v) => v.iter().map(word).collect(), v => vec![word(v)] } }
/// A value as a person says it.
fn word(v: &Value) -> String { match v { Value::Bool(b) => if *b { "yes" } else { "no" }.into(), v => say(v) } }

/// The words of Programming for a variable of the kind yes/no.
fn truth(t: &str) -> String { match t.to_lowercase().as_str() { "yes" | "true" => "True".into(), "no" | "false" => "False".into(), _ => t.into() } }

/// "is at least 3", "is open", "is not muted".
fn is(v: &Value) -> String {
    let (sign, value) = if let Some(o) = v["variable"].as_str() { (or(v, "is", "="), o.to_string()) } else {
        let t = if v.is_object() { st(v, "is") } else { word(v) };
        match OPS.iter().find_map(|o| t.strip_prefix(o.0).map(|r| (o.0.to_string(), r.trim().to_string()))) { Some(x) => x, None => ("".into(), t.trim().to_string()) }
    };
    match sign.trim() {
        ">=" => format!("is at least {value}"), "<=" => format!("is at most {value}"), ">" => format!("is above {value}"), "<" => format!("is below {value}"), "!=" => format!("is not {value}"),
        _ if value.starts_with("is ") => value,
        // "temperature > 72": what it is about stands in front.
        _ => match OPS.iter().find_map(|o| value.split_once(&format!(" {} ", o.0)).map(|(a, b)| (a.trim(), is(&json!(format!("{}{b}", o.0)))))) { Some((a, b)) => format!("{a} {b}"), None => format!("is {value}") },
    }
}

/// One condition: `"Away": "yes"`, `"time": "after 18:00"`.
fn condition(name: &str, v: &Value, room: &str, n: &Names) -> String {
    let t = all_of(v).join(" or ");
    let low = t.to_lowercase();
    // Times inside a phrase as somebody says them.
    let times = || t.split(' ').map(|w| if w.contains(':') { clock(w) } else { w.to_string() }).collect::<Vec<_>>().join(" ");
    match name.to_lowercase().as_str() {
        "time" if n.full(name, room).is_none() => if low.contains(" to ") { format!("it is between {}", times().replacen(" to ", " and ", 1).trim_start_matches("between ")) } else if matches!(low.as_str(), "day" | "night") { format!("it is {low}") } else { format!("it is {}", times()) },
        "day" if n.full(name, room).is_none() => match low.as_str() { "weekdays" | "weekday" => "it is a weekday".into(), "weekends" | "weekend" => "it is the weekend".into(), _ => format!("it is {t}") },
        "month" if n.full(name, room).is_none() => format!("it is {t}"),
        "date" if n.full(name, room).is_none() => if low.contains(" to ") { format!("the date is from {t}") } else { format!("the date is {t}") },
        // A variable that is yes or no is True or False in Programming.
        _ if n.full(name, room).is_none() && matches!(low.as_str(), "yes" | "no" | "true" | "false") => format!("{name} is {}", truth(&t)),
        _ => format!("{} {}", n.said(name, room), is(v)),
    }
}
/// And inside of each, Or between them.
pub(crate) fn test(v: &Value, room: &str, n: &Names) -> String {
    let one = std::slice::from_ref(v);
    let groups: Vec<String> = v.as_array().map_or(one, Vec::as_slice).iter().map(|g| pairs(g).map(|(k, v)| condition(k, v, room, n)).collect::<Vec<_>>().join(" and ")).filter(|g| !g.is_empty()).collect();
    groups.join(", or ")
}

fn line(depth: usize, icon: &str, text: String) -> Value { json!({ "depth": depth, "icon": icon, "text": text }) }

/// The steps of one script of a plan, one line each, straight from the plan: `at` is the list, as a JSON pointer.
pub fn told(plan: &Value, at: &str, room: &str) -> Vec<Value> { let mut out = vec![]; steps_at(plan.pointer(at).unwrap_or(&Value::Null), room, 0, &Names::new(plan), at, &mut out); out }

/// The steps of a script, one line each.
fn steps(v: &Value, room: &str, depth: usize, n: &Names, out: &mut Vec<Value>) { steps_at(v, room, depth, n, "", out) }
/// The same. `at`: where this list is in the plan, as a JSON pointer: then every line says where its step is, so that it can be changed there.
fn steps_at(v: &Value, room: &str, depth: usize, n: &Names, list_at: &str, out: &mut Vec<Value>) {
    let push = |out: &mut Vec<Value>, mut l: Value, at: &str| { if !list_at.is_empty() { l["at"] = json!(at) } out.push(l) };
    for (i, s) in list(v).iter().enumerate() {
        let at = format!("{list_at}/{i}");
        let inside = |k: &str| if list_at.is_empty() { String::new() } else { format!("{at}/{k}") };
        let has = |k: &str| !s[k].is_null();
        if has("if") || has("while") {
            let (k, then, word, icon) = if has("if") { ("if", "then", "If", "conditional") } else { ("while", "do", "As long as", "loop") };
            push(out, line(depth, icon, format!("{word} {}", test(&s[k], room, n))), &at);
            steps_at(&s[then], room, depth + 1, n, &inside(then), out);
            if has("else") { push(out, line(depth, "else", "Else".into()), &inside("else")); steps_at(&s["else"], room, depth + 1, n, &inside("else"), out) }
            continue;
        }
        let (icon, text) = if has("note") { ("comment", st(s, "note")) }
        else if has("stop") { ("halt", "Stop here".into()) }
        else if has("leave loop") { ("break", "Leave the loop".into()) }
        else if has("wait") { ("delay", format!("Delay {}", long(&s["wait"]))) }
        else if has("set") { ("variable", set(s)) }
        else if has("light") { ("light", light(s, room, n)) }
        else if has("scene") { ("scene", scene(&st(s, "scene"), &or(s, "to", "on"))) }
        else if has("room off") { ("room", format!("Turn off the room {}", st(s, "room off"))) }
        else if has("room") {
            let r = st(s, "room");
            ("room", if has("watch") { format!("Watch {} in {r}", n.said(&st(s, "watch"), &r)) } else if has("listen") { format!("Listen to {} in {r}", n.said(&st(s, "listen"), &r)) } else if has("press") { format!("Press \"{}\" in {r}", st(s, "press")) } else { format!("Turn off the room {r}") })
        } else if has("device") {
            let with = pairs(&s["with"]).map(|(k, v)| format!("{k} {}", if redact::is_secret(k) { redact::HIDDEN.into() } else { word(v) })).collect::<Vec<_>>().join(", ");
            ("command", format!("{}: {}{}", n.said(&st(s, "device"), room), st(s, "command"), if with.is_empty() { String::new() } else { format!(" ({with})") }))
        } else if let Some(x) = of_agent(s) { x } else { ("warning", s.to_string().chars().take(80).collect()) };
        push(out, line(depth, icon, text), &at);
    }
}
/// A step with something an agent holds: a timer, a macro, a message.
fn of_agent(s: &Value) -> Option<(&'static str, String)> {
    let to = st(s, "to");
    let is = |k: &str| s[k].as_str();
    Some(if let Some(t) = is("timer") {
        ("timer", match to.as_str() { "" | "restart" => format!("Start the timer {t} from the beginning"), "start" => format!("Start the timer {t}"), "resume" => format!("Let the timer {t} go on"), "reset" => format!("Set the timer {t} back to its full time"), "pause" => format!("Pause the timer {t}"), _ => format!("Stop the timer {t}") })
    } else if let Some(m) = is("macro") { ("macro", format!("Run the macro {m}")) }
    else if let Some(a) = is("announce") { ("announcement", format!("Announce {a}")) }
    else if let Some(m) = is("send") { ("notification", format!("Send the message {m}")) }
    else if let Some(m) = is("media scene") { ("music", match to.as_str() { "off" => format!("Stop the media scene {m}"), "toggle" => format!("Turn the media scene {m} on or off, whichever it is not"), _ => format!("Start the media scene {m}") }) }
    else if let Some(r) = is("wake up") { ("sunrise", match to.as_str() { "sleep" => format!("Let {r} fall asleep"), "on" => format!("Switch the wake-up of {r} on"), "off" => format!("Switch the wake-up of {r} off"), _ => format!("Wake up {r} now") }) }
    else { return None })
}
fn set(s: &Value) -> String {
    let name = st(s, "set");
    let val = |k: &str| s[k]["variable"].as_str().map_or_else(|| truth(&word(&s[k])), |o| format!("the value of {o}"));
    if let [a, b] = list(&s["random"]) { return format!("Set {name} to a random number from {} to {}", say(a), say(b)) }
    if s["to"] == "toggle" { return format!("Switch {name} between True and False") }
    for (k, a, b) in [("to", "Set", "to"), ("times", "Multiply", "by"), ("divided by", "Divide", "by")] { if !s[k].is_null() { return format!("{a} {name} {b} {}", val(k)) } }
    if !s["add"].is_null() { return format!("Add {} to {name}", val("add")) }
    if !s["take away"].is_null() { return format!("Take {} away from {name}", val("take away")) }
    format!("Set {name}")
}
fn light(s: &Value, room: &str, n: &Names) -> String {
    let (name, to) = (n.said(&st(s, "light"), room), or(s, "to", "on"));
    let slow = if s["seconds"].is_null() { String::new() } else { format!(" over {}", long(&s["seconds"])) };
    if !s["warmth"].is_null() { return format!("{name} to a white of {} K", st(s, "warmth")) }
    match to.as_str() { "on" | "off" => format!("Turn {to} {name}"), "toggle" => format!("Turn {name} on or off, whichever it is not"), v => format!("{name} to {}%{slow}", v.trim_end_matches('%')) }
}
fn scene(name: &str, to: &str) -> String { match to { "off" => format!("Activate Lighting Scene \"{name}\" (off)"), "toggle" => format!("Activate Lighting Scene \"{name}\" (toggle)"), _ => format!("Activate Lighting Scene \"{name}\"") } }

/// "10 minutes after sunset, every day".
pub(crate) fn time(s: &Value) -> String {
    let at = or(s, "at", "07:00").to_lowercase();
    let m = s["minutes"].as_i64().unwrap_or(0);
    let when = if at.starts_with("sun") { match m { 0 => format!("At {at}"), m => format!("{} {} {at}", long(&json!(60 * m.abs())), if m < 0 { "before" } else { "after" }) } } else { format!("At {}", clock(&at)) };
    let days = match all_of(&s["days"]) { v if v.len() > 1 => v.join(", "), v => match v[0].as_str() { "" => "every day".into(), one => one.to_string() } };
    format!("{when}, {days}")
}

/// What starts a script: "When the kitchen keypad's Away is tapped twice".
pub(crate) fn when(w: &Value, n: &Names) -> (&'static str, String) {
    if let Some(v) = w["variable"].as_str() { return ("variable", format!("When {v} changes")) }
    if let Some(s) = w["schedule"].as_str() { return ("scheduler", format!("When the schedule {s} runs")) }
    if let Some((word, _, says)) = STARTS.iter().find(|s| !w[s.0].is_null()) {
        let (name, is) = (st(w, word), or(w, "is", says[0].0));
        return match *word {
            "wake up" => ("sunrise", format!("When {name} {is}")), "button" => ("target", format!("When \"{name}\" on {} is {is}", st(w, "on"))),
            "timer" => ("timer", format!("When the timer {name} {is}")), "macro" => ("macro", format!("When the macro {name} {is}")), "announcement" => ("announcement", format!("When the announcement {name} {is}")), _ => ("music", format!("When the {word} {name} {is}")),
        };
    }
    if !w["key"].is_null() { return ("keypad", format!("When \"{}\" on {} is {}", st(w, "key"), n.said(&st(w, "on"), ""), or(w, "is", KEY_IS[1]))) }
    if let Some(s) = w["scene"].as_str() { return ("scene", format!("When the scene {s} becomes {}", or(w, "is", "active"))) }
    let (icon, what) = if w["room"].is_null() { ("event", n.said(&st(w, "device"), "")) } else { ("room", st(w, "room")) };
    let e = st(w, "event");
    // "opens" goes on with the sentence, "Opened" is a name.
    (icon, if e.starts_with(char::is_lowercase) { format!("When {what} {e}") } else { format!("When {what}: {e}") })
}

/// What a key of a keypad does, in a few words.
fn does(k: &Value, room: &str, n: &Names) -> String {
    for (how, f) in [("toggle", ""), ("on", " on"), ("off", " off")] { if let Some(l) = k[how].as_str() { return format!("{}{f}", n.said(l, room)) } }
    for (how, f) in [("scene", ""), ("scene off", " off"), ("scene toggle", " on and off")] { if let Some(s) = k[how].as_str() { return format!("Scene {s}{f}") } }
    let mut v = vec![];
    steps(&k["do"], room, 0, n, &mut v);
    // One sentence: "Set Away to yes, then run the macro House Asleep". A step that begins with a name keeps it as it is.
    const VERBS: [&str; 18] = ["Activate", "Add", "Announce", "Delay", "Let", "Listen", "Pause", "Press", "Run", "Send", "Set", "Start", "Stop", "Switch", "Take", "Turn", "Wake", "Watch"];
    let on = |(i, t): (usize, String)| if i > 0 && VERBS.contains(&t.split(' ').next().unwrap_or("")) { format!("{}{}", t[..1].to_lowercase(), &t[1..]) } else { t };
    match v.len() { 0 => "Nothing yet".into(), 1 => say(&v[0]["text"]), _ => v.iter().filter(|l| l["depth"] == 0).map(|l| say(&l["text"])).enumerate().map(on).collect::<Vec<_>>().join(", then ") }
}

/// The ways a key does one thing by itself, without steps.
const KEY_DOES: [&str; 6] = ["toggle", "on", "off", "scene", "scene off", "scene toggle"];

/// Every light a key, or a step, reaches: by itself, with a scene, with a macro.
fn reach(b: &Value, room: &str, n: &Names, plan: &Value, deep: usize, out: &mut Vec<String>) {
    if deep > 8 { return }
    let mut add = |l: &str, room: &str| if let Some(f) = n.full(l, room) { if !out.iter().any(|o| o == f) { out.push(f.into()) } };
    for k in ["toggle", "on", "off", "light"] { if let Some(l) = b[k].as_str() { add(l, room) } }
    let named = |part: &str, name: &str| list(&plan[part]).iter().find(|s| st(s, "name").eq_ignore_ascii_case(name));
    for k in ["scene", "scene off", "scene toggle"] { if let Some(s) = b[k].as_str().and_then(|s| named("scenes", s)) { for (l, _) in pairs(&s["lights"]) { add(l, "") } } }
    if let Some(m) = b["macro"].as_str().and_then(|m| named("macros", m)) { for s in list(&m["do"]) { reach(s, "", n, plan, deep + 1, out) } }
    for k in ["do", "then", "else"] { for s in list(&b[k]) { reach(s, room, n, plan, deep + 1, out) } }
}

/// Every scene a key, or a step, sets: by itself, or with a macro.
fn sets(b: &Value, plan: &Value, deep: usize, out: &mut Vec<String>) {
    if deep > 8 { return }
    for k in ["scene", "scene toggle"] { if let Some(s) = b[k].as_str() { if st(b, "to") != "off" && !out.iter().any(|o| o.eq_ignore_ascii_case(s)) { out.push(s.into()) } } }
    if let Some(m) = b["macro"].as_str().and_then(|m| list(&plan["macros"]).iter().find(|x| st(x, "name").eq_ignore_ascii_case(m))) { for s in list(&m["do"]) { sets(s, plan, deep + 1, out) } }
    for k in ["do", "then", "else"] { for s in list(&b[k]) { sets(s, plan, deep + 1, out) } }
}

/// The picture of a device: by its driver, else by what the plan calls it.
pub(crate) fn icon(proxies: &str, file: &str, kind: &str, name: &str) -> &'static str { match c4_area_system::icon("device", if proxies.is_empty() { file } else { proxies }, "") { "device" => by_name(kind).or_else(|| by_name(name)).unwrap_or("device"), i => i } }

/// What it is by its name, while nobody has found a driver for it: "Hall Access Point", "Front Door Lock".
fn by_name(name: &str) -> Option<&'static str> {
    const WORDS: [(&str, &str); 70] = [
        ("patch panel", "network"),         ("keypad", "keypad"), ("access point", "wifi"), ("wifi", "wifi"), ("touch screen", "touchscreen"), ("touchscreen", "touchscreen"), ("doorbell", "doorstation"), ("intercom", "doorstation"), ("door station", "doorstation"), ("lock", "lock"), ("motion", "motion"),
        ("thermostat", "thermostat"), ("camera", "camera"), ("shade", "blinds"), ("blind", "blinds"), ("curtain", "blinds"), ("drape", "blinds"), ("fireplace", "fireplace"), ("fan", "fan"), ("projector", "projector"), ("sub", "speaker"), ("speaker", "speaker"), ("soundbar", "speaker"), ("sonos", "speaker"),
        ("tv", "tv"), ("television", "tv"), ("receiver", "receiver"), ("amplifier", "amplifier"), ("amp", "amplifier"), ("apple tv", "media-player"), ("roku", "media-player"), ("player", "media-player"), ("switch", "network"), ("router", "network"), ("controller", "controller"), ("alarm", "security"), ("sensor", "sensor"), ("pool", "pool"), ("spa", "pool"),
        ("sprinkler", "sprinkler"), ("contact", "contact"), ("garage", "garage"), ("rack", "controller"), ("subwoofer", "speaker"), ("matrix", "amplifier"), ("nvr", "camera"), ("dvr", "camera"), ("recorder", "camera"), ("streamer", "media-player"), ("cable box", "satellite"), ("satellite", "satellite"), ("tuner", "tuner"), ("blu ray", "disc"),
        ("bridge", "hub"), ("hub", "hub"), ("modem", "network"), ("gateway", "network"), ("firewall", "network"), ("network", "network"), ("server", "controller"), ("ups", "power"), ("battery", "power"), ("pdu", "power"), ("wattbox", "power"), ("power", "power"),
         ("cans", "light"), ("light", "light"), ("lamp", "light"), ("pendant", "light"), ("sconce", "light"),
    ];
    let low = format!(" {} ", name.to_lowercase().replace(['-', '_', '/'], " "));
    // Whole words, also in the plural: "Path Lights" is a light, "Subpanel" is no speaker.
    WORDS.iter().find(|(w, _)| low.match_indices(w).any(|(i, _)| low[..i].ends_with(' ') && matches!(&low[i + w.len()..], r if r.starts_with(' ') || r.starts_with("s ")))).map(|x| x.1)
        .or_else(|| ["chandelier", "strip", "under cabinet", "downlight"].iter().any(|w| low.contains(w)).then_some("light"))
}

/// `["Kitchen", "Hall"]` or `{ "Kitchen": 40, "Hall": null }` as "Kitchen at 40%, Hall".
fn rooms(v: &Value) -> String {
    match v {
        Value::Array(a) => a.iter().map(say).collect::<Vec<_>>().join(", "),
        Value::Object(_) => pairs(v).map(|(r, v)| if v.is_null() { r.clone() } else { format!("{r} at {}%", say(v).trim_end_matches('%')) }).collect::<Vec<_>>().join(", "),
        v if say(v).eq_ignore_ascii_case("all") => "every room".into(),
        v => say(v),
    }
}

/// What the agents hold beside scenes and schedules, one group for each kind.
fn agents(plan: &Value, n: &Names) -> Vec<Value> {
    let seconds = |v: &Value| long(&json!(millis(v) as f64 / 1000.0));
    let does = |v: &Value, room: &str, depth: usize| { let mut out = vec![]; steps(&v["do"], room, depth, n, &mut out); out };
    // Of these every line says where it is.
    let here = |v: &Value, part: &str| { let mut out = vec![]; let i = list(&plan[part]).iter().position(|x| std::ptr::eq(x, v)).unwrap_or(0); steps_at(&v["do"], "", 0, n, &format!("/{part}/{i}/do"), &mut out); out };
    let mut out = vec![];
    let mut group = |part: &str, title: &str, about: &str, icon: &str, one: &dyn Fn(&Value) -> (String, String, Vec<Value>)| {
        let rows: Vec<Value> = list(&plan[part]).iter().map(|v| { let (name, what, lines) = one(v); json!({ "name": name, "what": what, "lines": lines }) }).collect();
        if !rows.is_empty() { out.push(json!({ "part": part, "title": title, "about": about, "icon": icon, "rows": rows })) }
    };
    group("timers", "Timers", "They run when a script starts them", "timer", &|t| (st(t, "name"), format!("{}{}", seconds(t), if t["repeats"] == true { ", again and again" } else { "" }), here(t, "timers")));
    group("macros", "Macros", "Steps that several scripts use", "macro", &|m| (st(m, "name"), String::new(), here(m, "macros")));
    group("messages", "Messages", "Sent by a script", "notification", &|m| {
        let to = or(m, "to", "phones");
        let what = if to.contains('@') { format!("Email to {to}") } else { "Push Notification".into() };
        let text = [st(m, "subject"), st(m, "text")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(": ").replace("${", "[").replace('}', "]");
        (st(m, "name"), what, vec![line(0, "string", text)])
    });
    group("announcements", "Announcements", "Started by a script", "announcement", &|a| {
        let mut lines = vec![];
        if !a["says"].is_null() { lines.push(line(0, "touchscreen", format!("Shows \"{}\" on {}", st(a, "says"), match &a["screens"] { Value::Null => "every screen".into(), Value::Array(v) => v.iter().map(|s| n.said(&say(s), "")).collect::<Vec<_>>().join(", "), v => n.said(&say(v), "") }))) }
        if !a["sound"].is_null() { lines.push(line(0, "speaker", format!("Plays {} in {}", st(a, "sound"), rooms(&a["rooms"])))) }
        lines.extend(does(a, "", 0));
        (st(a, "name"), String::new(), lines)
    });
    group("button screens", "Custom Buttons", "Buttons of your own in the app and on touch screens", "grid", &|s| {
        let room = st(s, "room");
        let mut lines = vec![];
        for b in list(&s["buttons"]) { lines.push(line(0, "target", st(b, "name"))); lines.extend(does(b, &room, 1)) }
        (st(s, "name"), if room.is_empty() { "In every room".into() } else { format!("In {room}") }, lines)
    });
    group("wake ups", "Wake/Sleep", "A room that wakes and falls asleep", "sunrise", &|w| {
        let room = st(w, "room");
        let named = |v: &Value, all: &str| match v { Value::String(s) => n.said(s, &room), _ => all.into() };
        let mut lines = vec![];
        if w["lights"] != false { lines.push(line(0, "light", format!("Brings {} up over {}", named(&w["lights"], "the lights"), if millis(w) > 0 { seconds(w) } else { "10 seconds".into() }))) }
        if !w["shades"].is_null() && w["shades"] != false { lines.push(line(0, "blinds", format!("Opens {}", named(&w["shades"], "the shades")))) }
        lines.extend(does(w, &room, 0));
        (room.clone(), format!("{}{}", time(w), if w["on"] == true { "" } else { ". Off until somebody switches it on" }), lines)
    });
    group("media scenes", "Media scenes", "Rooms that play together", "music", &|s| (st(s, "name"), rooms(&s["rooms"]), vec![]));
    out
}

/// The lines of scripts that need something the plan does not have: which script, what the line says, and where it is.
/// `bad`: only what the writer complained about; those complaints are answered here, and go away there.
fn lost(plan: &Value, n: &Names, bad: &mut Vec<String>) -> Vec<Value> {
    let kinds = ["device", "room", "variable, device, room, timer or scene"];
    let said = |t: &str| kinds.map(|k| format!("There is no {k} called \"{t}\""));
    let all: Vec<_> = crate::names::lost(plan).into_iter().filter(|l| said(&l.name).iter().any(|s| bad.contains(s))).collect();
    let out = all.iter().map(|l| {
        let at: Vec<String> = l.at.split('/').skip(1).map(|p| p.replace("~1", "/").replace("~0", "~")).collect();
        let one = |i: usize| at.get(i).and_then(|t| t.parse::<usize>().ok()).unwrap_or(0);
        let v = &plan[&at[0]][one(1)];
        let (whose, room, full) = match at[0].as_str() {
            "scripts" => (format!("The script \"{}\"", when(&v["when"], n).1), st(v, "room"), String::new()),
            "keypads" => { let f = n.full(&at[1], "").unwrap_or(&at[1]).to_string(); (format!("The button \"{}\" on {}", or(&plan["keypads"][&at[1]][one(2)], "name", &format!("Button {}", one(2) + 1)), n.short(&f, "")), n.room(&f).to_string(), f) }
            "button screens" => (format!("The button \"{}\" on the button screen {}", st(&v["buttons"][one(3)], "name"), st(v, "name")), st(v, "room"), String::new()),
            "wake ups" => (format!("The wake up in {}", st(v, "room")), st(v, "room"), String::new()),
            part => (format!("The {} \"{}\"", part.trim_end_matches('s'), st(v, "name")), String::new(), String::new()),
        };
        let name = n.said(&l.name, "");
        let mut lines = vec![];
        if !l.starts { if let Some(s) = plan.pointer(&l.at) { steps(&json!([s]), &room, 0, n, &mut lines) } }
        let text = match lines.first() { Some(t) => format!("{name} is not in this plan. {whose} needs it: {}", say(&t["text"])), None => format!("{name} is not in this plan. {whose} waits for it") };
        json!({ "text": text, "devices": [], "driver": null, "choose": false, "after": false, "line": { "name": l.name, "at": l.at, "starts": l.starts, "more": lines.len() > 1, "keypad": full } })
    }).collect();
    bad.retain(|b| !all.iter().any(|l| said(&l.name).contains(b)));
    out
}

/// What is wrong, the drivers first: one line for a file that is not here, with every device that needs it. `after`: it
/// may well be gone once the drivers are here, because without them nobody knows what can be connected.
/// Control4's own driver files that a plan needs and this computer does not have: the parts that every driver is made of,
/// and the one of the rooms. They come with Composer Pro and with every controller, and nobody else may hand them out.
pub fn own_files(bad: &[String]) -> Vec<String> {
    let all: BTreeSet<&str> = bad.iter().filter_map(|b| own_file(b)).collect();
    all.into_iter().map(str::to_string).collect()
}
fn own_file(b: &str) -> Option<&str> {
    b.strip_suffix(" is not among our driver files").and_then(|b| b.rsplit_once("the part ")).map(|x| x.1).or_else(|| b.strip_prefix("The room's own driver file, ").and_then(|b| b.strip_suffix(", is not here")))
}

fn problems(bad: &[String], n: &Names) -> Vec<Value> {
    const GONE: &str = " is not here";
    let all: BTreeSet<&str> = n.by.values().flatten().map(String::as_str).collect();
    let (mut files, mut other): (BTreeMap<&str, Vec<&str>>, Vec<Value>) = Default::default();
    let own = own_files(bad);
    for b in bad {
        // One line for all of them, see below.
        if own_file(b).is_some() { continue }
        // "TV: Big" is another one than "TV".
        let at = all.iter().filter(|f| b.strip_prefix(**f).is_some_and(|r| r.starts_with(": "))).max_by_key(|f| f.len()).copied();
        let file = b.strip_suffix(GONE).and_then(|b| b.rsplit_once("the driver file ")).map(|x| x.1);
        match (at, file) {
            (Some(d), Some(f)) => files.entry(f).or_default().push(d),
            _ => other.push(json!({ "text": b, "devices": at.into_iter().collect::<Vec<_>>(), "driver": null, "choose": false, "after": false })),
        }
    }
    let first = !files.is_empty() || !own.is_empty();
    let mut out = vec![];
    if !own.is_empty() {
        let some = own.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let text = match own.len() { 1..=3 => format!("Control4's own driver files are not on this computer yet: {some}"), n => format!("Control4's own driver files are not on this computer yet: {some} and {} more", n - 3) };
        out.push(json!({ "text": text, "devices": [], "driver": null, "choose": false, "after": false, "parts": own }));
    }
    out.extend(files.into_iter().map(|(f, d)| json!({ "text": format!("The driver file {f}{GONE}"), "devices": d, "driver": f, "choose": true, "after": false })));
    for mut o in other { o["after"] = first.into(); out.push(o) }
    out
}

/// The whole plan for the page and for an AI: see the op `look`.
/// `found`: drivers that are known by name only, see `tools::found`.
/// `drawings`: the folder of the blueprints.
pub fn look(plan: &Value, here: &Here, w: &Written, bad: &[String], found: &Value, drawings: &Path) -> Value {
    let n = Names::new(plan);
    let lines = |v: &Value, room: &str, at: String| { let mut out = vec![]; steps_at(v, room, 0, &n, &at, &mut out); out };
    // Where a line can begin or stop on a device or in a room: `free` ones wait for one.
    let plugs: HashMap<(&str, bool), &crate::writer::Plugs> = w.plugs.iter().map(|x| ((x.at.as_str(), x.room), x)).collect();
    let ends = |at: &str, room: bool| plugs.get(&(at, room)).map_or(json!([]), |x| x.all.iter().map(|e| json!({ "name": e.name, "gives": e.gives, "kinds": e.kinds, "free": e.free, "one": e.one, "button": e.button, "steps": e.steps, "write": e.write })).collect());
    let mut rooms: HashMap<String, Vec<Value>> = HashMap::new();
    let mut fits: HashMap<String, racks::Fit> = HashMap::new();
    for d in list(&plan["devices"]) {
        let (room, name, file) = (st(d, "room"), st(d, "name"), st(d, "driver"));
        let full = format!("{room}/{name}");
        let known = here.find(&file).map(|e| &e.latest);
        let hit = &found[file.to_lowercase()];
        let text = |f: fn(&c4_area_drivers::driverfile::Summary) -> &str, k: &str| known.map_or(hit[k].as_str().unwrap_or(""), f).trim().to_string();
        // What the plan says itself is what hangs there. A driver often is for a whole family.
        let own = |k: &str| Some(st(d, k)).filter(|v| !v.is_empty());
        // Speakers have no driver, and need none.
        let plain = file.eq_ignore_ascii_case(crate::writer::NONE);
        let is = st(d, "kind");
        let kind = known.map(|k| k.proxies.join(" ")).unwrap_or_else(|| list(&hit["proxies"]).iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "));
        let settings: Vec<Value> = pairs(&d["settings"]).map(|(k, v)| json!({ "name": k, "value": if redact::is_secret(k) { redact::HIDDEN.into() } else { word(v) } })).collect();
        let wrong: Vec<&str> = bad.iter().filter_map(|b| b.strip_prefix(&format!("{full}: "))).collect();
        let mut told = json!({
            "name": name, "room": room, "full": full, "gone": !plain && !file.is_empty() && here.file(&file).is_none(), "key": st(d, "key"), "driver": if plain { "" } else { &file }, "kind": is, "plain": plain, "what": if plain { "Needs no driver".into() } else { text(|s| &s.name, "name") }, "maker": own("maker").unwrap_or_else(|| text(|s| &s.manufacturer, "manufacturer")), "model": own("model").unwrap_or_else(|| text(|s| &s.model, "model")),
            "icon": icon(&kind, &file, &is, &name), "module": known.is_some() && !kind.to_lowercase().contains("light"), "address": st(d, "address"), "watts": d["watts"], "dims": w.dims.contains(&full), "settings": settings, "wrong": wrong,
        });
        told["ends"] = ends(&full, false);
        let [network, power] = w.ports.plugged(&full);
        told["plugged"] = json!({ "network": network, "power": power });
        told["role"] = json!(w.ports.role(&full).unwrap_or_else(|| ports::role(&told)));
        // How it goes into a rack, when it is something that goes into one.
        if let Some(f) = racks::fit(&told) { told["rack"] = json!(f); fits.insert(full, f); }
        rooms.entry(room.to_lowercase()).or_default().push(told);
    }
    let mut left = rooms.clone();
    let mut floors: Vec<Value> = list(&plan["floors"]).iter().map(|f| json!({ "name": st(f, "name"), "rooms": list(&f["rooms"]).iter().map(|r| {
        let r = say(r);
        left.remove(&r.to_lowercase());
        let uses = pairs(&plan["rooms"]).find(|(k, _)| k.eq_ignore_ascii_case(&r)).map(|(_, u)| pairs(u).map(|(k, v)| { let (d, c) = n.apart(v.as_str().unwrap_or(""), &r); json!({ "what": k, "device": n.said(d, &r), "connection": c }) }).collect::<Vec<_>>()).unwrap_or_default();
        json!({ "name": r, "uses": uses, "ends": ends(&r, true), "devices": rooms.get(&r.to_lowercase()).cloned().unwrap_or_default() })
    }).collect::<Vec<_>>() })).collect();
    // Devices in a room that the plan does not have would otherwise be nowhere.
    if !left.is_empty() {
        let mut v: Vec<_> = left.into_values().collect();
        v.sort_by_key(|d| st(&d[0], "full"));
        floors.push(json!({ "name": "", "rooms": v.into_iter().map(|d| json!({ "name": d[0]["room"], "uses": [], "devices": d, "missing": true })).collect::<Vec<_>>() }));
    }
    let light = |d: &&Value| matches!(d["icon"].as_str(), Some("light" | "dimmer" | "switch")) && d["module"] != true;
    let known = words::Lights { all: floors.iter().flat_map(|f| list(&f["rooms"])).flat_map(|r| list(&r["devices"])).filter(light).map(|d| (st(d, "full"), st(d, "room"))).collect(), dims: w.dims.clone() };
    let keypads: Vec<Value> = pairs(&plan["keypads"]).map(|(k, keys)| {
        let full = n.full(k, "").unwrap_or(k);
        let room = n.room(full);
        let mut place = 0;
        let keys: Vec<Value> = list(keys).iter().enumerate().map(|(i, b)| {
            let size = b["size"].as_i64().unwrap_or(1).max(1);
            place += size;
            let (mut lights, mut scenes) = (vec![], vec![]);
            reach(b, room, &n, plan, 0, &mut lights);
            sets(b, plan, 0, &mut scenes);
            // What it does, apart from the words for it: which light or scene, and how.
            let (how, what) = KEY_DOES.iter().find_map(|h| Some((*h, b[*h].as_str()?))).map_or((if b["do"].is_null() { "" } else { "do" }, String::new()), |(h, w)| (h, if h.starts_with("scene") { w.to_string() } else { n.full(w, room).unwrap_or(w).to_string() }));
            json!({ "name": or(b, "name", &format!("Button {}", i + 1)), "number": b["number"], "engraving": st(b, "engraving"), "words": st(b, "in words"), "size": size, "does": does(b, room, &n), "says": words::button(b, &or(b, "name", ""), full, &n, plan, &known).into_iter().map(|(is, text)| json!({ "is": is, "text": text })).collect::<Vec<_>>(), "how": how, "what": what, "lights": lights, "scenes": scenes, "lines": lines(&b["do"], room, format!("/keypads/{}/{i}/do", k.replace('~', "~0").replace('/', "~1"))), "when": if b["do"].is_null() { String::new() } else { or(b, "when", KEY_IS[1]) }, "on": or(b, "on color", "0000ff"), "off": or(b, "off color", "000000") })
        }).collect();
        json!({ "name": n.short(full, ""), "room": room, "full": full, "key": k, "keys": keys, "places": place })
    }).collect();
    let mut other = bad.to_vec();
    let mut lost = lost(plan, &n, &mut other);
    let mut problems = problems(&other, &n);
    // After the drivers, before what may go away with them.
    let i = problems.iter().position(|p| p["driver"].is_null() && p["parts"].is_null()).unwrap_or(problems.len());
    problems.splice(i..i, lost.drain(..));
    let count = |k: &str| match &plan[k] { Value::Array(v) => v.len(), Value::Object(o) => o.len(), _ => 0 };
    let mut all = json!({
        "house": or(plan, "house", ""), "city": st(plan, "city"), "ok": bad.is_empty(), "problems": problems, "waiting": w.waiting, "guessed": w.guessed, "not_known": w.unknown, "placeless": w.placeless, "todo": w.left(),
        "counts": { "floors": count("floors"), "rooms": list(&plan["floors"]).iter().map(|f| list(&f["rooms"]).len()).sum::<usize>(), "devices": count("devices"), "cables": count("cables"), "scenes": count("scenes"), "keypads": count("keypads"), "variables": count("variables"), "schedules": count("schedules"), "scripts": count("scripts"),
            "timers": count("timers"), "macros": count("macros"), "messages": count("messages"), "announcements": count("announcements"), "button screens": count("button screens"), "wake ups": count("wake ups"), "media scenes": count("media scenes") },
        "holds": if bad.is_empty() { json!({ "items": w.items, "connections": w.connections, "variables": w.variables, "scripts": w.scripts, "settings": w.settings.len() }) } else { Value::Null },
        "floors": floors,
        "joined": w.joined.iter().map(|j| json!({ "from": j.from, "out": j.out, "to": j.to, "into": j.into, "kind": j.kind, "room": j.room, "cable": j.cable, "key": j.key, "follows": j.follows, "keypad": j.keypad, "button": j.button, "scene": j.scene, "named": j.named, "labels": [], "note": "", "says": [] })).collect::<Vec<_>>(),
        "modules": w.modules.iter().map(|m| json!({ "full": m.full, "free": m.free, "fits": m.fits })).collect::<Vec<_>>(),
        "scenes": list(&plan["scenes"]).iter().map(|s| json!({ "name": st(s, "name"), "says": words::scene(s, "", &n, &known), "seconds": s["seconds"], "then": s["then"], "lights": pairs(&s["lights"]).map(|(l, v)| json!({ "light": n.said(l, ""), "key": l, "to": v })).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "keypads": keypads,
        "variables": list(&plan["variables"]).iter().map(|v| json!({ "name": st(v, "name"), "kind": or(v, "kind", "number"), "value": word(&v["value"]), "note": st(v, "note") })).collect::<Vec<_>>(),
        "schedules": list(&plan["schedules"]).iter().enumerate().map(|(i, s)| json!({ "name": st(s, "name"), "when": time(s), "at": or(s, "at", "07:00").to_lowercase(), "minutes": s["minutes"].as_i64().unwrap_or(0), "lines": lines(&s["do"], "", format!("/schedules/{i}/do")) })).collect::<Vec<_>>(),
        "scripts": list(&plan["scripts"]).iter().enumerate().map(|(i, s)| { let (icon, t) = when(&s["when"], &n); json!({ "note": st(s, "note"), "icon": icon, "when": t, "lines": lines(&s["do"], &st(s, "room"), format!("/scripts/{i}/do")) }) }).collect::<Vec<_>>(),
        "agents": agents(plan, &n),
        "alone": words::alone(plan, &n, &known).into_iter().map(|a| json!({ "when": a.when, "text": a.text, "full": a.full })).collect::<Vec<_>>(),
        "blueprints": blueprint::told(plan, drawings, |d| n.full(d, "").map(str::to_string)),
        "drawings": drawings.to_string_lossy(),
        "racks": racks::told(plan, |d| n.full(d, "").map(str::to_string), |f| fits.get(f).cloned()),
        "notes": st(plan, "notes"),
    });
    // The labels are made of the numbers on the papers, and those need everything above.
    let numbers = Numbers::of(&all);
    let wires: HashMap<usize, String> = w.joined.iter().enumerate().filter_map(|(i, j)| Some((j.cable?, numbers.wire(i)?.to_string()))).collect();
    let (no, wire) = (|full: &str| numbers.get(full).to_string(), |c: usize| wires.get(&c).cloned().unwrap_or_default());
    for j in all["joined"].as_array_mut().into_iter().flatten() {
        if ports::Kind::of(j["kind"].as_str().unwrap_or("")).is_none() { continue }
        let Some(c) = j["cable"].as_u64().map(|c| c as usize) else { continue };
        if let Some((labels, note)) = w.ports.labels(c, &no) { (j["labels"], j["note"], j["says"]) = (json!(labels), json!(note), json!(w.ports.both(c))) }
    }
    all["ports"] = json!(w.ports.told(&no, &wire));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(v: Value) -> Vec<String> {
        let plan = json!({ "devices": [{ "name": "Cans", "room": "Kitchen" }, { "name": "Cans", "room": "Hall" }, { "name": "Door", "room": "Garage" }, { "name": "Kitchen Keypad", "room": "Kitchen", "key": "K1" }] });
        let mut out = vec![];
        steps(&v, "Kitchen", 0, &Names::new(&plan), &mut out);
        out.iter().map(|l| format!("{}{}", "  ".repeat(l["depth"].as_u64().unwrap() as usize), l["text"].as_str().unwrap())).collect()
    }

    #[test]
    fn the_own_files_of_control4_are_one_point() {
        let plan = json!({ "devices": [{ "name": "Cans", "room": "Kitchen" }] });
        let bad: Vec<String> = ["lamp.c4z: the part light_v2.c4i is not among our driver files", "tv.c4z: the part tv.c4i is not among our driver files", "other_lamp.c4z: the part light_v2.c4i is not among our driver files", "The room's own driver file, roomdevice.c4i, is not here", "Kitchen/Cans: the driver file lamp2.c4z is not here", "Light Kitchen/Cans: Cans cannot do that."].map(String::from).into();
        assert_eq!(own_files(&bad), ["light_v2.c4i", "roomdevice.c4i", "tv.c4i"]);
        let p = problems(&bad, &Names::new(&plan));
        // The files that every controller has, then the driver that the maker has, then what follows from them.
        assert_eq!(p.len(), 3, "{p:?}");
        assert_eq!((&p[0]["parts"], &p[0]["after"], p[0]["text"].as_str().unwrap()), (&json!(["light_v2.c4i", "roomdevice.c4i", "tv.c4i"]), &json!(false), "Control4's own driver files are not on this computer yet: light_v2.c4i, roomdevice.c4i, tv.c4i"));
        assert_eq!((&p[1]["driver"], &p[1]["parts"], &p[2]["after"]), (&json!("lamp2.c4z"), &Value::Null, &json!(true)));
        // Without them nothing is said about them.
        assert!(problems(&bad[4..], &Names::new(&plan)).iter().all(|p| p["parts"].is_null()) && own_files(&bad[4..]).is_empty());
    }

    #[test]
    fn steps_in_words() {
        assert_eq!(told(json!([
            { "if": [{ "Away": "yes", "Guests": ">= 3" }, { "Garage/Door": "is open" }], "then": [{ "light": "Cans", "to": 40, "seconds": 90 }, { "light": "Hall/Cans", "to": "off" }], "else": [{ "set": "Guests", "add": 1 }] },
            { "while": { "time": "22:00 to 06:00" }, "do": [{ "wait": 0.5 }, { "leave loop": true }] },
            { "device": "Garage/Door", "command": "unlock", "with": { "PIN": "1234", "SPEED": 2 } }, { "scene": "Goodnight" }, { "set": "Away", "to": true }, { "room": "Kitchen", "to": "off" }, { "set": "A", "to": { "variable": "B" } },
        ])), [
            "If Away is True and Guests is at least 3, or Garage Door is open", "  Cans to 40% over 1 minute 30 seconds", "  Turn off Hall Cans", "Else", "  Add 1 to Guests",
            "As long as it is between 10:00 PM and 6:00 AM", "  Delay 0.5 seconds", "  Leave the loop",
            "Garage Door: unlock (PIN [hidden], SPEED 2)", "Activate Lighting Scene \"Goodnight\"", "Set Away to True", "Turn off the room Kitchen", "Set A to the value of B",
        ]);
    }

    #[test]
    fn what_the_agents_hold_in_words() {
        let plan = json!({
            "devices": [{ "name": "Cans", "room": "Bedroom" }], "timers": [{ "name": "Lights Off", "minutes": 5, "do": [{ "macro": "Quiet" }] }],
            "messages": [{ "name": "Gate", "subject": "Gate", "text": "Still open" }, { "name": "Leak", "to": "someone@example.com", "text": "Water" }],
            "announcements": [{ "name": "Dinner", "says": "Dinner", "sound": "gong.wav", "rooms": { "Kitchen": 40, "Hall": null } }],
            "button screens": [{ "name": "Moods", "buttons": [{ "name": "Movie", "do": [{ "timer": "Lights Off", "to": "stop" }] }] }],
            "wake ups": [{ "room": "Bedroom", "at": "06:45", "days": "weekdays", "lights": "Cans", "minutes": 10, "shades": true }], "media scenes": [{ "name": "Down", "rooms": ["Kitchen", "Hall"] }],
        });
        let said: Vec<String> = agents(&plan, &Names::new(&plan)).iter().flat_map(|g| list(&g["rows"]).iter().map(|r| format!("{} | {} | {} | {}", st(g, "part"), st(r, "name"), st(r, "what"), list(&r["lines"]).iter().map(|l| format!("{}{}", "  ".repeat(l["depth"].as_u64().unwrap() as usize), st(l, "text"))).collect::<Vec<_>>().join("; "))).collect::<Vec<_>>()).collect();
        assert_eq!(said, [
            "timers | Lights Off | 5 minutes | Run the macro Quiet", "messages | Gate | Push Notification | Gate: Still open", "messages | Leak | Email to someone@example.com | Water",
            "announcements | Dinner |  | Shows \"Dinner\" on every screen; Plays gong.wav in Hall, Kitchen at 40%", "button screens | Moods | In every room | Movie;   Stop the timer Lights Off",
            "wake ups | Bedroom | At 6:45 AM, weekdays. Off until somebody switches it on | Brings Cans up over 10 minutes; Opens the shades", "media scenes | Down | Kitchen, Hall | ",
        ]);
        let n = Names::new(&plan);
        for (w, want) in [(json!({ "timer": "A" }), "When the timer A runs out"), (json!({ "button": "Movie", "on": "Moods" }), "When \"Movie\" on Moods is pressed"), (json!({ "wake up": "Bedroom", "is": "falls asleep" }), "When Bedroom falls asleep")] { assert_eq!(when(&w, &n).1, want) }
    }

    #[test]
    fn missing_drivers_stand_first_and_once() {
        let n = Names::new(&json!({ "devices": [{ "name": "Cans", "room": "Kitchen" }, { "name": "Cans", "room": "Hall" }, { "name": "TV", "room": "Den" }] }));
        let bad = ["Kitchen/Cans: the driver file a.c4z is not here", "Hall/Cans: the driver file a.c4z is not here", "The cable Den/TV: nothing fits"].map(str::to_string);
        let v = problems(&bad, &n);
        assert_eq!((v.len(), &v[0]["devices"], &v[0]["driver"], &v[1]["after"]), (2, &json!(["Kitchen/Cans", "Hall/Cans"]), &json!("a.c4z"), &json!(true)));
        assert_eq!(problems(&bad[2..], &n)[0]["after"], false);
    }

    #[test]
    fn times_and_conditions_in_words() {
        let n = Names::default();
        for (s, want) in [
            (json!({ "at": "sunset", "minutes": -10 }), "10 minutes before sunset, every day"), (json!({ "at": "06:30", "days": "weekdays" }), "At 6:30 AM, weekdays"),
            (json!({ "at": "00:05", "days": ["Mon", "Sat"] }), "At 12:05 AM, Mon, Sat"), (json!({ "at": "sunrise", "minutes": 90 }), "1 hour 30 minutes after sunrise, every day"),
        ] { assert_eq!(time(&s), want) }
        for (k, v, want) in [
            ("time", json!("after 18:00"), "it is after 6:00 PM"), ("time", json!("night"), "it is night"), ("day", json!(["Mon", "Wed"]), "it is Mon or Wed"), ("day", json!("weekdays"), "it is a weekday"),
            ("Thermostat", json!("temperature > 72"), "Thermostat temperature is above 72"), ("Kitchen", json!("not muted"), "Kitchen is not muted"), ("A", json!({ "is": "<", "variable": "B" }), "A is below B"), ("Guests", json!(0), "Guests is 0"),
        ] { assert_eq!(condition(k, &v, "", &n), want) }
    }
}
