//! Takes everything about a customer out of a report before it leaves this computer.
//!
//! Three layers, each one enough for most cases:
//! 1. **Known names.** Every project, room, device, scene, variable, timer and schedule name of
//!    every system that was open, with a stand-in that stays the same ("Room 3", "Light 12").
//! 2. **Structure.** Arguments of ops are kept only where the field is known to be technical; what
//!    was typed is dropped and is itself treated as a name everywhere else in the report. Rows of
//!    trees and tables keep no unknown name. Quoted text in messages is dropped.
//! 3. **Patterns.** Mail, web and network addresses, serial and MAC numbers, phone numbers, street
//!    addresses, Wi-Fi names, user folders, secrets.
//!
//! What was put in is one private character, so nothing is replaced twice, and at the end the
//! whole text is searched again. If anything is still found there is no report ([`Clean::finish`]).
use area::log::{Entry, Level, Source, redact};
use area::Value;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::LazyLock;

/// Words that say nothing about a customer when they stand in the name of a project.
const COMMON: &[&str] = &["home", "house", "residence", "project", "main", "demo", "test", "copy", "backup", "the", "and", "site", "building", "floor", "upper", "lower", "first", "second", "third", "ground", "basement", "attic", "upstairs", "downstairs", "guest", "pool", "garage", "office", "room", "rooms", "system", "control4", "control", "composer", "director", "lighting", "theater", "family", "living", "kitchen", "master", "outside", "outdoor", "inside", "level", "north", "south", "east", "west", "new", "old", "final", "virtual", "local", "remote", "area", "apartment", "condo", "ranch", "cabin", "lake", "beach"];
/// Values that are typed all the time and name nobody.
const PLAIN: &[&str] = &["true", "false", "yes", "on", "off", "none", "open", "close", "closed", "string", "number", "boolean", "default", "auto", "example", "enabled", "disabled", "start", "stop", "toggle", "always", "never"];

/// Everything that must not leave, kept only on this computer (`names.json`, readable by its owner only).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Names {
    /// Name in small letters, words separated by one space -> stand-in.
    pub names: BTreeMap<String, String>,
    count: BTreeMap<String, usize>,
    /// Single words that are taken out wherever they are, also inside other words.
    pub words: BTreeSet<String>,
    /// Typed by the user: "also hide".
    pub hide: Vec<String>,
    /// When the names of the system that is open were read last (milliseconds since 1970).
    pub learned: u64,
    /// OS version of that controller. Not a secret, it is just known at the same moment.
    pub controller: String,
}

/// Runs of letters and digits, as byte ranges.
fn words(s: &str) -> Vec<(usize, usize)> {
    let (mut out, mut from) = (vec![], None);
    for (i, c) in s.char_indices() {
        match (c.is_alphanumeric(), from) { (true, None) => from = Some(i), (false, Some(f)) => { out.push((f, i)); from = None } _ => {} }
    }
    if let Some(f) = from { out.push((f, s.len())) }
    out
}
fn norm(s: &str) -> String { words(s).iter().map(|&(a, b)| s[a..b].to_lowercase()).collect::<Vec<_>>().join(" ") }

impl Names {
    pub fn load(p: &Path) -> Names { std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    pub fn save(&self, p: &Path) -> std::io::Result<()> { crate::disk::write_private(p, &serde_json::to_vec(self)?) }

    /// `base` is what it is: "Room", "Light". The number is given once and stays.
    pub fn add(&mut self, name: &str, base: &str) {
        let key = norm(name);
        if key.chars().count() < 2 || key.chars().all(|c| c.is_ascii_digit()) && key.len() < 5 || self.names.contains_key(&key) { return }
        let n = self.count.entry(base.to_string()).or_default();
        *n += 1;
        self.names.insert(key, format!("{base} {n}"));
    }
    /// The name of a project, a place or a person: also each of its own words.
    pub fn add_customer(&mut self, name: &str, base: &str) {
        self.add(name, base);
        for w in norm(name).split(' ') { if w.chars().count() >= 4 && !COMMON.contains(&w) && !w.chars().all(|c| c.is_ascii_digit()) { self.words.insert(w.to_string()); } }
    }
    pub fn set_hide(&mut self, all: Vec<String>) { self.hide = all.into_iter().map(|w| w.trim().to_string()).filter(|w| w.chars().count() >= 2).collect(); self.hide.sort(); self.hide.dedup() }
}

/// What a driver file most likely is, for a stand-in that still says something.
pub fn base_of(item_type: &str, driver: &str) -> &'static str {
    match item_type { "1" => return "Project", "2" => return "Site", "3" => return "Building", "4" => return "Floor", "8" => return "Room", "9" => return "Agent", _ => {} }
    let d = driver.to_lowercase();
    for (part, base) in [("light", "Light"), ("dimmer", "Light"), ("keypad", "Keypad"), ("thermostat", "Thermostat"), ("tv", "Television"), ("receiver", "Receiver"), ("amp", "Amplifier"), ("camera", "Camera"), ("lock", "Lock"), ("fan", "Fan"), ("blind", "Shade"), ("shade", "Shade"), ("speaker", "Speaker"), ("touch", "Touch screen"), ("remote", "Remote"), ("control4_", "Controller")] { if d.contains(part) { return base } }
    "Device"
}

struct Rules { files: Regex, sources: Regex, patterns: Vec<(Regex, &'static str)>, ip: Regex, quoted: Regex, single: Regex, technical: Regex, click: Regex }
static R: LazyLock<Rules> = LazyLock::new(|| {
    let r = |s: &str| Regex::new(s).expect("rule");
    Rules {
        files: r(r"(?i)\b[\w.-]+\.(?:c4z|c4i|c4l)\b"),
        sources: r(r"\b(?:[\w-]+/)*[\w-]+\.rs(?::\d+){0,2}"),
        patterns: vec![
            (r(r"(?i)[\w.+%-]+@[\w-]+(?:\.[\w-]+)+"), "[mail address]"),
            (r(r#"(?i)\b[a-z][a-z0-9+.-]*://[^\s"'<>)\]]+"#), "[web address]"),
            (r(r#"(?i)\b(?:ssid|wi-?fi(?:[ _-]?(?:name|network))?|network[ _-]?name|access[ _-]?point)\b\\?["']?\s*(?:[:=]|is|called|named)\s*(?:\\?"[^"\n]*"|'[^'\n]*'|[^\s,;}]+(?: [A-Z0-9][^\s,;}]*)*)"#), "[Wi-Fi]"),
            (r(r"(?i)(?:/home/|/users/|[a-z]:\\+users\\+)[^/\\\s:]+"), "~"),
            (r(r"(?i)\{?\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b\}?"), "[id]"),
            (r(r"(?i)[0-9a-f]{2}(?:[:-][0-9a-f]{2}){5,}"), "[hardware address]"),
            (r(r"(?i)[0-9a-f]{4}\.[0-9a-f]{4}\.[0-9a-f]{4}\b"), "[hardware address]"),
            (r(r"(?i)\b(?:[0-9a-f]{1,4}:){3,7}(?::?[0-9a-f]{1,4})+\b|\b(?:[0-9a-f]{1,4}:){2,6}:(?:[0-9a-f]{1,4}\b)?(?::[0-9a-f]{1,4})*|\bf[cde][0-9a-f]{2}::[0-9a-f:]*|\b[0-9a-f]{4}::[0-9a-f:]+"), "[network address]"),
            (r(r"(?i)\b(?:s/?n|serial(?:[ _-]?(?:number|no|num))?|service[ _-]?tag|mac|uuid|unique[ _-]?id)\b\.?\s*[:=#]?\s*[a-z0-9-]*\d[a-z0-9-]{3,}"), "[serial number]"),
            (r(r"(?i)[0-9a-f]{12,}"), "[number]"),
            (r(r"\b[A-Z]{1,4}\d[A-Z0-9]{7,}\b"), "[serial number]"),
            (r(r"(?i)\b[\w-]+(?:\.[\w-]+)*\.(?:local|lan|home|localdomain|internal|com|net|org|io|us|info|biz|co)\b"), "[host name]"),
            (r(r"(?:\+?\d{1,2}[ .-]?)?\(?\b\d{3}\)?[ .-]\d{3}[ .-]\d{4}\b"), "[phone number]"),
            (r(r"\+\d[\d ().-]{7,16}\d\b"), "[phone number]"),
            (r(r"(?i)\b\d{1,6}\s+(?:[nsew]\.?\s+)?(?:[a-z][\w'.-]*\s+){1,3}(?:street|st|avenue|ave|road|rd|drive|dr|lane|ln|boulevard|blvd|court|ct|circle|cir|way|place|pl|terrace|ter|parkway|pkwy|highway|hwy|trail|trl)\b\.?(?:\s*,\s*[a-z .]+,?\s*[a-z]{2}\s+\d{5}(?:-\d{4})?)?"), "[street address]"),
            (r(r"\b[A-Z]{2}\s+\d{5}(?:-\d{4})?\b"), "[postal code]"),
            (r(r#"(?i)\b(?:latitude|longitude|lat|lon|zip(?:code)?)\b\\?["']?\s*[:=]\s*\\?["']?-?[\d.]+"#), "[place]"),
        ],
        ip: r(r"\b(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})\b(?::\d{1,5}\b)?"),
        quoted: r(r#"\\?"([^"\n]{0,300}?)\\?""#),
        single: r(r"(^|[^\w])'([^'\n]{1,120})'($|[^\w])"),
        technical: r(r"^(?:[a-z_]+/[a-z_]+|-?\d{1,9}(?:\.\d{1,6})?|)$"),
        click: r(r#"^(\w+) "(.*)"( on| off)?$"#),
    }
});

/// Fields of ops whose value is a word of the program, not something a person typed.
const TECHNICAL: &[&str] = &["op", "kind", "command", "area", "type", "field", "property_type", "event", "method", "icon", "class", "file", "driver", "c4i", "c4z", "direction", "state", "unit", "operator", "logic", "proxy", "mode", "level", "sort", "order"];
/// Roles whose label is a word of the program. Everything else shows what is in the project.
const OWN_WORDS: &[&str] = &["Button", "Tab", "MenuItem", "MenuItemCheckBox", "Switch", "CheckBox", "RadioButton", "ColumnHeader", "TextInput", "MultilineTextInput", "PasswordInput", "SearchInput", "Slider", "SpinButton", "ColorWell"];

/// Cleans one report. The same thing gets the same stand-in in all parts of it.
pub struct Clean {
    /// Names by their first word, longest first.
    index: HashMap<String, Vec<(Vec<String>, String)>>,
    /// Names written without the spaces.
    joined: HashMap<String, String>,
    words: Vec<(String, String, Regex)>,
    typed: usize,
    addresses: BTreeMap<String, usize>,
    /// What each private character stands for.
    put: Vec<String>,
    at: HashMap<String, u32>,
    /// The names of the system are not known: keep no text at all, only what happened when.
    pub strict: bool,
}
const PRIVATE: u32 = 0xF0000;

impl Clean {
    pub fn new(names: &Names) -> Clean {
        let mut c = Clean { index: HashMap::new(), joined: HashMap::new(), words: vec![], typed: 0, addresses: BTreeMap::new(), put: vec![], at: HashMap::new(), strict: false };
        for (k, v) in &names.names { c.know(k, v) }
        let any = |w: &str| Regex::new(&format!("(?i){}", regex::escape(w))).expect("a plain word");
        let mut all: Vec<(String, String, Regex)> = names.words.iter().map(|w| (w.clone(), "[customer]".to_string(), any(w))).collect();
        for h in &names.hide {
            let k = norm(h);
            c.know(&k, "[hidden name]");
            let w = if k.contains(' ') { h.to_lowercase() } else { k };
            if !w.is_empty() { all.push((w.clone(), "[hidden name]".into(), any(&w))) }
        }
        all.sort_by_key(|(w, ..)| std::cmp::Reverse(w.len()));
        c.words = all;
        c
    }
    fn know(&mut self, key: &str, stand: &str) {
        let parts: Vec<String> = key.split(' ').filter(|p| !p.is_empty()).map(str::to_string).collect();
        let Some(first) = parts.first().cloned() else { return };
        if parts.len() > 1 { let j = parts.concat(); if j.chars().count() >= 5 { self.joined.entry(j).or_insert_with(|| stand.to_string()); } }
        let l = self.index.entry(first).or_default();
        if l.iter().any(|(p, _)| *p == parts) { return }
        l.push((parts, stand.to_string()));
        l.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    }
    /// Somebody typed this: from now on it is a name.
    fn know_typed(&mut self, s: &str) {
        let k = norm(s);
        let known = k.split(' ').next().and_then(|f| self.index.get(f)).is_some_and(|l| l.iter().any(|(p, _)| p.join(" ") == k));
        if known || k.chars().count() < 3 || k.chars().count() > 80 || !k.chars().any(char::is_alphabetic) || PLAIN.contains(&k.as_str()) || R.technical.is_match(s.trim()) { return }
        self.typed += 1;
        let stand = format!("Name {}", self.typed);
        self.know(&k, &stand);
    }
    /// Words of the report itself, or what stands in for something: never searched again.
    pub fn mark(&mut self, text: impl Into<String>) -> String {
        let t = text.into();
        if t.is_empty() { return t }
        let n = match self.at.get(&t) { Some(n) => *n, None => { let n = self.put.len() as u32; self.put.push(t.clone()); self.at.insert(t, n); n } };
        char::from_u32(PRIVATE + n).unwrap_or('?').to_string()
    }

    /// First pass over the log: everything that was typed or shown as a row is a name.
    pub fn learn_entries(&mut self, all: &[Entry]) {
        for e in all {
            match e.source {
                Source::Op | Source::Mcp => if let Some((_, Some(v))) = split_args(&e.text) { self.learn_json("", &v) },
                Source::Ui => if let Some(c) = R.click.captures(&e.text) && !OWN_WORDS.contains(&&c[1]) { let s = c[2].to_string(); self.know_typed(&s) },
                _ => {}
            }
        }
    }
    fn learn_json(&mut self, key: &str, v: &Value) {
        match v {
            Value::Object(o) => for (k, v) in o { self.learn_json(k, v) },
            Value::Array(a) => for v in a { self.learn_json(key, v) },
            Value::String(s) if !(TECHNICAL.contains(&key) && is_word(s)) && s != "[hidden]" => self.know_typed(s),
            _ => {}
        }
    }

    /// Free text: names and patterns are replaced, the rest stays. For what the user wrote himself.
    pub fn text(&mut self, s: &str) -> String {
        let s: String = s.chars().filter(|c| (*c as u32) < PRIVATE).collect();
        let mut s = redact(&s);
        if s.contains("[hidden]") { let h = self.mark("[hidden]"); s = s.replace("[hidden]", &h) }
        // Driver files keep their name, unless a customer's name is in it.
        s = self.swap(&R.files, &s, |me, m| { let low = m.to_lowercase(); if me.words.iter().any(|(w, ..)| low.contains(w.as_str())) { format!("driver{}", &low[low.len() - 4..]) } else { m.to_string() } });
        s = self.swap(&R.sources, &s, |_, m| m.to_string());
        for (r, to) in &R.patterns { s = self.swap(r, &s, |_, _| to.to_string()) }
        s = self.swap_ip(&s);
        s = self.customer(&s);
        self.known(&s)
    }
    /// A message of the program: also without what it quotes.
    pub fn message(&mut self, s: &str) -> String {
        let s = self.text(s);
        let own = |t: &str| t.chars().all(|c| c as u32 >= PRIVATE || !c.is_alphanumeric()) || R.technical.is_match(t);
        let hidden = self.mark("[name]");
        let s = R.quoted.replace_all(&s, |c: &Captures| if own(&c[1]) { c[0].to_string() } else { format!("\"{hidden}\"") }).into_owned();
        R.single.replace_all(&s, |c: &Captures| if own(&c[2]) { c[0].to_string() } else { format!("{}'{hidden}'{}", &c[1], &c[3]) }).into_owned()
    }
    fn swap(&mut self, r: &Regex, s: &str, mut f: impl FnMut(&Clean, &str) -> String) -> String {
        if !r.is_match(s) { return s.to_string() }
        let (mut out, mut at) = (String::with_capacity(s.len()), 0);
        for m in r.find_iter(s) {
            if m.is_empty() { continue }
            out.push_str(&s[at..m.start()]);
            let t = f(self, m.as_str());
            out.push_str(&self.mark(t));
            at = m.end();
        }
        out.push_str(&s[at..]);
        out
    }
    fn swap_ip(&mut self, s: &str) -> String {
        let mut found: Vec<(usize, usize, String)> = vec![];
        for c in R.ip.captures_iter(s) {
            let n: Vec<u32> = (1..5).filter_map(|i| c[i].parse().ok()).collect();
            // "3.4.2.643" is a version.
            if n.iter().any(|&x| x > 255) || n[0] == 127 || n == [0, 0, 0, 0] { continue }
            let ip = n.iter().map(u32::to_string).collect::<Vec<_>>().join(".");
            let local = n[0] == 10 || n[0] == 192 && n[1] == 168 || n[0] == 172 && (16..32).contains(&n[1]) || n[0] == 169 && n[1] == 254;
            let to = if local { let k = self.addresses.len() + 1; format!("[local address {}]", *self.addresses.entry(ip).or_insert(k)) } else { "[internet address]".into() };
            let m = c.get(0).unwrap();
            found.push((m.start(), m.end(), to));
        }
        self.replace(s, found)
    }
    fn replace(&mut self, s: &str, found: Vec<(usize, usize, String)>) -> String {
        if found.is_empty() { return s.to_string() }
        let (mut out, mut at) = (String::with_capacity(s.len()), 0);
        for (a, b, to) in found { out.push_str(&s[at..a]); out.push_str(&self.mark(to)); at = b }
        out.push_str(&s[at..]);
        out
    }
    /// Customer words, wherever they stand.
    fn customer(&mut self, s: &str) -> String {
        let mut s = s.to_string();
        let all = std::mem::take(&mut self.words);
        for (_, to, r) in &all { s = self.swap(r, &s, |_, _| to.clone()); }
        self.words = all;
        s
    }
    /// Known names, longest first, whatever stands between their words.
    fn known(&mut self, s: &str) -> String { let f = self.find_known(s); self.replace(s, f) }
    fn find_known(&self, s: &str) -> Vec<(usize, usize, String)> {
        let w = words(s);
        let low: Vec<String> = w.iter().map(|&(a, b)| s[a..b].to_lowercase()).collect();
        let (mut out, mut i) = (vec![], 0);
        while i < w.len() {
            let hit = self.index.get(&low[i]).and_then(|l| l.iter().find(|(p, _)| i + p.len() <= w.len() && p.iter().zip(&low[i..]).all(|(a, b)| a == b) && (i..i + p.len() - 1).all(|k| { let gap = &s[w[k].1..w[k + 1].0]; gap.len() <= 3 && !gap.contains('\n') })).map(|(p, t)| (p.len(), t)));
            if let Some((n, t)) = hit { out.push((w[i].0, w[i + n - 1].1, t.clone())); i += n; continue }
            if let Some(t) = self.joined.get(&low[i]) { out.push((w[i].0, w[i].1, t.clone())) }
            i += 1;
        }
        out
    }

    fn json(&mut self, key: &str, v: &Value) -> Value {
        match v {
            Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (self.text(k), self.json(&k.to_lowercase(), v))).collect()),
            Value::Array(a) => Value::Array(a.iter().map(|v| self.json(key, v)).collect()),
            Value::String(s) => {
                let t = self.text(s);
                let only_stand_ins = !t.is_empty() && t.chars().all(|c| c as u32 >= PRIVATE || !c.is_alphanumeric());
                Value::String(if s.is_empty() || only_stand_ins || R.technical.is_match(s) || PLAIN.contains(&s.to_lowercase().as_str()) || TECHNICAL.contains(&key) && is_word(s) { t } else { self.mark("[text]") })
            }
            Value::Number(_) if ["pin", "code", "zip", "zipcode", "phone", "latitude", "longitude"].contains(&key) => Value::String(self.mark("[number]")),
            v => v.clone(),
        }
    }
    /// One line of the log, as it goes into the report.
    pub fn entry(&mut self, e: &Entry) -> String {
        let t = chrono::DateTime::from_timestamp_millis(e.ms as i64).unwrap_or_default().with_timezone(&chrono::Local);
        let own_op = matches!(e.source, Source::Op | Source::Director | Source::Ui);
        let op = if own_op { self.mark(e.op.clone()) } else { self.text(&e.op) };
        let text = if self.strict { self.strict_text(e) } else {
            match e.source {
                Source::Op | Source::Mcp => match split_args(&e.text) {
                    Some((head, Some(v))) => { let h = self.message(head); let v = self.json("", &v).to_string(); format!("{} {v}", h.trim_end()) }
                    Some((head, None)) => { let h = self.message(head); let l = self.mark("[arguments left out]"); format!("{} {l}", h.trim_end()) }
                    None => self.message(&e.text),
                },
                Source::Ui if e.op == "command" => { let id = e.text.split(' ').next().unwrap_or("").to_string(); self.mark(id) }
                Source::Ui if R.click.is_match(&e.text) => {
                    let c = R.click.captures(&e.text).unwrap();
                    let (role, label, on) = (c[1].to_string(), c[2].to_string(), c.get(3).map_or("", |m| m.as_str()).to_string());
                    let l = self.text(&label);
                    let l = if OWN_WORDS.contains(&role.as_str()) || l.chars().all(|c| c as u32 >= PRIVATE || !c.is_alphanumeric()) { l } else { self.mark("[name]") };
                    format!("{role} \"{l}\"{on}")
                }
                _ => self.message(&e.text),
            }
        };
        let took = e.took.map(|t| format!(" ({t} ms)")).unwrap_or_default();
        let count = if e.count > 1 { format!(" x{}", e.count) } else { String::new() };
        let head = self.mark(format!("{} {:5} {:8} {}{}", t.format("%Y-%m-%d %H:%M:%S%.3f"), format!("{:?}", e.level), format!("{:?}", e.source), e.area, if e.area.is_empty() { "" } else { "/" }));
        let tail = self.mark(format!("{took}{count}{}", if e.cause > 0 { format!(" <{}", e.cause) } else { String::new() }));
        format!("{head}{op} {}{tail}", text.trim())
    }
    fn strict_text(&mut self, e: &Entry) -> String {
        // Only the short code of an error, which is a word of the program.
        static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([a-z_]{3,30})\]").unwrap());
        if e.source == Source::Op && e.level >= Level::Warn && let Some(c) = CODE.captures(&e.text) { let c = format!("[{}]", &c[1]); return self.mark(c) }
        String::new()
    }
    /// Text that comes from the program itself (a list of functions): only the user's folder goes.
    pub fn frames(&mut self, s: &str) -> String {
        let s = R.patterns.iter().find(|(_, to)| *to == "~").map_or(s.to_string(), |(r, _)| r.replace_all(s, "~").into_owned());
        s.lines().map(|l| self.mark(l)).collect::<Vec<_>>().join("\n")
    }

    /// The finished text, or why it must not be used.
    pub fn finish(&self, s: &str) -> Result<String, String> {
        let bad = |what: &str| Err(format!("The report still held {what} after cleaning. It was not sent."));
        if !self.find_known(s).is_empty() { return bad("a name of the project") }
        let low = s.to_lowercase();
        if self.words.iter().any(|(w, ..)| low.contains(w.as_str())) { return bad("a customer's name") }
        for (r, to) in &R.patterns { if r.is_match(s) { return bad(to.trim_matches(['[', ']'])) } }
        if R.ip.captures_iter(s).any(|c| (1..5).all(|i| c[i].parse::<u32>().is_ok_and(|n| n < 256)) && &c[1] != "127" && !c[0].starts_with("0.0.0.0")) { return bad("a network address") }
        // What was hidden already is found again; that does not count.
        let bare = |t: &str| t.replace("[hidden]", "").chars().filter(|c| (*c as u32) < PRIVATE && !matches!(c, '[' | ']' | '"' | '\'' | '\\')).collect::<String>();
        if bare(&redact(s)) != bare(s) { return bad("a secret") }
        let mut out = String::with_capacity(s.len() * 2);
        for c in s.chars() { match (c as u32).checked_sub(PRIVATE) { Some(n) => out.push_str(self.put.get(n as usize).ok_or("The report could not be put together.")?), None => out.push(c) } }
        Ok(out)
    }
}
/// A word of the program: no spaces, nothing a person would type as a name.
fn is_word(s: &str) -> bool { !s.is_empty() && s.len() <= 60 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b':')) }
/// The message and the arguments of an op. `Some((_, None))`: there are some, but they were cut off.
fn split_args(s: &str) -> Option<(&str, Option<Value>)> {
    let first = s.find('{')?;
    for (i, _) in s[first..].match_indices('{') { if let Ok(v) = serde_json::from_str::<Value>(&s[first + i..]) { return Some((&s[..first + i], Some(v))) } }
    Some((&s[..first], None))
}
