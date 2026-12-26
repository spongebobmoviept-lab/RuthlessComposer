//! Typed words to lines of a script: "turn on kitchen lights", "if night", "delay 10 s".

use c4_ctx::{AreaResult, Ctx, Value, json};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use crate::actions::{Proj, actions_for, build};
use crate::model::{kind_name, render_display};
use crate::load;

/// One word or number of what was typed.
#[derive(Clone, Debug)]
struct Word { text: String, num: Option<f64>, /** `%`, or the unit right behind the number. */ unit: String, /** Where it stands in what was typed. */ at: Range<usize> }

fn words(text: &str) -> Vec<Word> {
    // Two spaces for an arrow, so every place stays where it is.
    let text = text.replace("->", "  ");
    let cut = |c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '"' | '\'' | '_');
    let mut out: Vec<Word> = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let len = text[from..].find(cut).unwrap_or(text.len() - from);
        let whole = &text[from..from + len];
        // A minus that stands alone is one.
        // And one that stands right in front of a number belongs to it: "to -5".
        let below = whole.len() > 1 && whole.starts_with('-') && whole.as_bytes()[1].is_ascii_digit();
        let piece = if whole == "-" || below { whole } else { whole.trim_start_matches(['.', ';', '-']) };
        let start = from + len - piece.len();
        let piece = if whole == "-" { whole } else { piece.trim_end_matches(['.', ';', '-']) };
        if !piece.is_empty() {
            let (t, at) = (piece.to_lowercase(), start..start + piece.len());
            let end = t.char_indices().find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || *i == 0 && *c == '-')).map_or(t.len(), |x| x.0);
            match t[..end].parse::<f64>() {
                Ok(n) if t[end..].chars().all(|c| c.is_alphabetic() || c == '%') => out.push(Word { num: Some(n), unit: t[end..].into(), text: t, at }),
                _ => out.push(Word { text: t, num: None, unit: String::new(), at }),
            }
        }
        from += len + text[from + len..].chars().next().map_or(0, char::len_utf8);
    }
    out
}
/// The part of a line that is a text, to be taken as it stands: in double quotes, behind "=", or "set .. to ..".
fn literal(text: &str) -> Option<Range<usize>> {
    let (from, mut to) = match text.find('"') {
        Some(a) => (a + 1, text.rfind('"').filter(|b| *b > a).unwrap_or(text.len())),
        None => {
            let b = text.as_bytes();
            let from = match (0..b.len()).find(|i| b[*i] == b'=') {
                Some(i) => i + 1 + usize::from(b.get(i + 1) == Some(&b'=')),
                None if text.get(..4).is_some_and(|t| t.eq_ignore_ascii_case("set ")) => text.find(" to ")? + 4,
                None => return None,
            };
            (from, text.len())
        }
    };
    let inside = &text[from..to];
    let start = from + inside.len() - inside.trim_start().len();
    to = from + inside.trim_end().len();
    (start < to).then_some(start..to)
}
/// The sign for a word that compares, as it stands in the program's own sentences.
fn sign(w: &str) -> &str {
    match w {
        "above" | "after" | "over" | "more" => ">",
        "below" | "before" | "under" | "less" => "<",
        "not" => "!=",
        "+" | "plus" => "add",
        "-" | "minus" => "subtract",
        "*" | "times" => "multiply by",
        "/" => "divide by",
        _ => w,
    }
}
/// Words that say what to do. They never name a device or a variable by being the start of one of its words. And "off" is not the Office.
const DOING: &[&str] = &["set", "turn", "off", "switch", "start", "stop", "run", "play", "select", "send", "add", "open", "close", "show", "put", "make", "get"];
/// Words that fit almost everything: alone they mean no line. "turn on" what?
const LOOSE: &[&str] = &["on", "off", "toggle", "all", "every", "everything", "up", "down", "if", "while", "when", "or", "not", "loop", "now", "execute", "activate", "restart", "reset", "enable", "disable", "press", "release"];
/// A number, how long something lasts, or words that fit everything: no line can be made of these alone.
fn empty_word(w: &Word) -> bool { w.num.is_some() || loose(&w.text) || unit(&w.text).is_some() }
fn loose(w: &str) -> bool { w.chars().count() < 2 || DOING.iter().any(|d| d.starts_with(w)) || LOOSE.contains(&w) || SMALL.contains(&w) }
/// All of this name was typed, not only a word of it.
fn all_said(name: &str, w: &[Word]) -> bool { let n = split(name); !n.is_empty() && n.iter().all(|n| w.iter().any(|t| fits(&t.text, std::slice::from_ref(n)) == 4)) }
const SMALL: &[&str] = &["the", "a", "an", "to", "of", "in", "at", "for", "is", "are", "it", "its", "then", "please", "command", "send", "=", "with", "and", "over", "by", "that"];

fn unit(w: &str) -> Option<(&'static str, i64)> {
    Some(match w { "ms" | "msec" | "millisecond" | "milliseconds" => ("milliseconds", 1), "s" | "sec" | "secs" | "second" | "seconds" => ("seconds", 1000), "m" | "min" | "mins" | "minute" | "minutes" => ("minutes", 60_000), "h" | "hr" | "hour" | "hours" => ("hours", 3_600_000), _ => return None })
}
/// "10", "10 s", "1 min 30 s", "1:30" (minutes and seconds).
fn duration(w: &[Word]) -> Option<(i64, &'static str)> {
    if let [one] = w && let Some((m, s)) = one.text.split_once(':') { return Some((m.parse::<i64>().ok()? * 60 + s.parse::<i64>().ok()?, "seconds")) }
    let mut parts: Vec<(f64, &'static str, i64)> = Vec::new();
    let mut i = 0;
    while i < w.len() {
        let n = w[i].num?;
        let u = if !w[i].unit.is_empty() { unit(&w[i].unit)? } else if let Some(u) = w.get(i + 1).and_then(|x| unit(&x.text)) { i += 1; u } else { ("seconds", 1000) };
        parts.push((n, u.0, u.1));
        i += 1;
    }
    match parts[..] {
        [] => None,
        [(n, u, _)] if n.fract() == 0.0 => Some((n as i64, u)),
        _ => { let ms = parts.iter().map(|p| p.0 * p.2 as f64).sum::<f64>().round() as i64; Some(if ms % 1000 == 0 { (ms / 1000, "seconds") } else { (ms, "milliseconds") }) }
    }
}
/// Hours, minutes and seconds in one word, as seconds.
fn hms(t: &str) -> Option<i64> {
    let p: Vec<i64> = t.split(':').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    if let [h, m, s] = p[..] { Some((h * 60 + m) * 60 + s) } else { None }
}
fn clock(w: &Word, next: Option<&Word>) -> Option<String> {
    let pm = |s: &str| match s { "pm" => Some(true), "am" => Some(false), _ => None };
    let t = w.text.trim_end_matches("am").trim_end_matches("pm");
    let half = pm(&w.text[t.len()..]).or_else(|| next.and_then(|n| pm(&n.text)));
    let (h, m): (i64, i64) = match t.split_once(':') { Some((h, m)) => (h.parse().ok()?, m.parse().ok()?), None => { half?; (t.parse().ok()?, 0) } };
    let h = match half { Some(true) if h < 12 => h + 12, Some(false) if h == 12 => 0, _ => h };
    ((0..24).contains(&h) && (0..60).contains(&m)).then(|| format!("{h:02}:{m:02}"))
}
/// A date at the start of these words, and how many words it takes: "2026-12-24", "12/24", "dec 24", "December 24, 2026".
/// Without a year it is the next one there is, or the first one after `from`.
fn date(w: &[Word], from: Option<&str>) -> Option<(usize, String)> {
    use chrono::{Datelike, NaiveDate};
    let first = w.first()?;
    let parts = |c: char| -> Option<Vec<u32>> { first.text.split(c).map(|x| x.parse().ok()).collect() };
    let month = |t: &str| (t.len() > 2).then(|| crate::actions::MONTHS.iter().position(|m| m.to_lowercase().starts_with(t))).flatten().map(|m| m as u32 + 1);
    let (n, y, m, d) = match (parts('-').as_deref(), parts('/').as_deref(), month(&first.text)) {
        (Some([y, m, d]), ..) => (1, Some(*y), *m, *d),
        (_, Some([m, d]), _) => (1, None, *m, *d),
        (_, Some([m, d, y]), _) => (1, Some(if *y < 100 { 2000 + y } else { *y }), *m, *d),
        (.., Some(m)) => {
            let d = w.get(1)?.num.filter(|d| (1.0..32.0).contains(d))?;
            let y = w.get(2).and_then(|y| y.num).filter(|y| *y >= 2000.0);
            (2 + usize::from(y.is_some()), y.map(|y| y as u32), m, d as u32)
        }
        _ => return None,
    };
    let after = from.and_then(|f| f.parse::<NaiveDate>().ok()).unwrap_or_else(|| chrono::Local::now().date_naive());
    let on = match y { Some(y) => NaiveDate::from_ymd_opt(y as i32, m, d)?, None => (0..5).filter_map(|k| NaiveDate::from_ymd_opt(after.year() + k, m, d)).find(|x| *x >= after)? };
    Some((n, on.format("%Y-%m-%d").to_string()))
}

/// How well a typed word fits one of these: 2 whole word, 1 the start of one, 0 not.
fn fits(w: &str, hay: &[String]) -> i32 {
    if hay.iter().any(|h| h == w || h.strip_suffix('s') == Some(w) || w.strip_suffix('s') == Some(h)) { return 4 }
    if hay.iter().any(|h| h.starts_with(w)) { return if w.len() > 1 { 3 } else { 1 } }
    0
}
/// How well a word has to fit a name: a short one, and one that says what to do, only as a whole word ("open" is not
/// the start of "Opened", "up" not of "UPPER").
fn whole(w: &str) -> i32 { if w.len() < 3 || DOING.contains(&w) { 4 } else { 3 } }
fn split(s: &str) -> Vec<String> { s.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '%').filter(|t| !t.is_empty()).map(str::to_string).collect() }
/// Other words people use for what a command is called.
fn also(w: &str) -> &'static [&'static str] {
    match w {
        "dim" | "brightness" | "level" => &["brightness", "set", "ramp"],
        "fade" => &["ramp", "brightness"],
        "warm" | "cool" | "kelvin" | "k" => &["temperature"],
        "start" | "run" | "execute" => &["start", "activate", "run", "play", "execute"],
        "play" => &["start", "activate", "run", "play", "execute", "media"],
        "scene" => &["scene", "lighting"],
        "lock" => &["lock"], "unlock" => &["unlock"],
        "watch" => &["video"], "listen" => &["audio"],
        "increase" | "plus" | "+" => &["add"], "decrease" | "minus" => &["subtract"],
        "dark" => &["night"], "light" => &["light", "brightness"],
        "weekend" => &["weekend", "week"], "weekday" | "weekdays" => &["week", "weekday"],
        "push" | "notify" | "notification" => &["notification", "push"],
        "flip" => &["toggle"], "quiet" | "silence" => &["mute"],
        _ => &[],
    }
}

struct Hit { score: i32, /** The same without the length of its sentence, and what it acts on: two lamps of one name differ in nothing else. */ base: i32, on: Option<i64>, value: Value }

/// One thing that can be done, and the words that stand for it.
struct Offer { act: Value, words: Vec<String>, can: OnceLock<Option<Vec<String>>> }
impl Offer {
    /// Every word that its sentence can have, whatever is filled in. None: anything may stand in it.
    fn can(&self, p: &Proj, id: i64, var: Option<i64>) -> Option<&Vec<String>> {
        self.can.get_or_init(|| {
            let (mut values, mut out) = (json!({}), vec![]);
            for f in self.act["fields"].as_array().into_iter().flatten() {
                let one = match f["type"].as_str()? {
                    "int" | "float" => &f["default"],
                    "list" => { let o = f["options"].as_array()?; for x in o { out.extend(split(x["label"].as_str()?)) } &o.first()?["value"] }
                    _ => return None,
                };
                values[f["name"].as_str()?] = one.clone();
            }
            let b = build(p, self.act["device"].as_i64().unwrap_or(id), var, self.act["key"].as_str()?, &values, false).ok()?;
            out.extend(split(&render_display(&b.display, b.device, &p.names)));
            Some(out)
        }).as_ref()
    }
    /// Nothing in it answers to this word: no name of it, no value, no word of its sentence.
    fn knows_not(&self, t: &str, p: &Proj, id: i64, var: Option<i64>) -> bool {
        t.chars().all(char::is_alphabetic) && sign(t) == t && unit(t).is_none() && !matches!(t, "percent" | "degrees" | "am" | "pm")
            && std::iter::once(&t).chain(also(t)).all(|x| fits(x, &self.words) == 0) && self.can(p, id, var).is_some_and(|c| fits(t, c) == 0)
    }
}
/// What each thing offers, as long as the lists it was made from say the same: every key that is typed asks again.
struct Kept { from: Proj, offers: HashMap<(i64, Option<i64>), Arc<Vec<Offer>>> }
impl Kept {
    fn of(p: &Proj) -> MutexGuard<'static, Option<Kept>> {
        static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
        let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if !k.as_ref().is_some_and(|k| k.from.offers_like(p)) { *k = Some(Kept { from: p.clone(), offers: HashMap::new() }) }
        k
    }
    fn offers(&mut self, p: &Proj, id: i64, var: Option<i64>) -> Arc<Vec<Offer>> {
        self.offers.entry((id, var)).or_insert_with(|| {
            Arc::new(actions_for(p, id, var).into_iter().filter(|a| a["disabled"].is_null()).map(|act| {
                let mut words = split(act["label"].as_str().unwrap_or(""));
                words.extend(split(act["also"].as_str().unwrap_or("")));
                // Its own sentence says more than its label ("Room power").
                words.extend(split(act["key"].as_str().unwrap_or("").rsplit([':', '.']).next().unwrap_or("")));
                Offer { act, words, can: OnceLock::new() }
            }).collect())
        }).clone()
    }
}

/// Fill the fields of one action from what was typed. Gives the values, whether some had to be guessed, and whether a
/// text took the words that nothing else could explain. Last: whether something was guessed that the words do not imply.
/// `over`: the number that was typed and is not possible there.
fn fill(a: &Value, w: &[Word], used: &mut [bool], typed: &str, said: Option<&Range<usize>>, value: Option<usize>, over: &mut Option<String>) -> Option<(Value, bool, bool, bool)> {
    let mut values = json!({});
    let (mut guessed, mut unsure, mut took, mut said) = (false, false, false, said);
    let bare: Vec<String> = w.iter().map(|x| x.text.clone()).collect();
    for f in a["fields"].as_array().into_iter().flatten() {
        let name = f["name"].as_str().unwrap_or("");
        let v = match f["type"].as_str().unwrap_or("") {
            // "00:05:00", as the program writes how long a timer runs.
            "int" if name == "amount" && let Some((i, n)) = (0..w.len()).filter(|i| !used[*i]).find_map(|i| Some((i, hms(&w[i].text)?))) => {
                used[i] = true;
                values["unit"] = json!("seconds");
                json!(n)
            }
            "list" if name == "unit" && !values["unit"].is_null() => values["unit"].clone(),
            "int" | "float" => {
                let i = (0..w.len()).find(|i| !used[*i] && w[*i].num.is_some());
                match i {
                    Some(i) => {
                        used[i] = true;
                        if w.get(i + 1).is_some_and(|n| n.text == "%" || n.text == "percent" || n.text == "degrees") { used[i + 1] = true }
                        let n = w[i].num.unwrap();
                        let ok = f["min"].as_f64().is_none_or(|m| n >= m) && f["max"].as_f64().is_none_or(|m| n <= m);
                        if !ok {
                            let (lo, hi, unit) = (f["min"].as_f64().unwrap_or(0.0), f["max"].as_f64().unwrap_or(0.0), f["unit"].as_str().unwrap_or(""));
                            *over = Some(format!("{} goes from {lo} to {hi}{}{unit}, not {n}", f["label"].as_str().unwrap_or("It"), if unit.is_empty() || unit == "%" { "" } else { " " }));
                            return None
                        }
                        if f["type"] == "int" { json!(n.round() as i64) } else { json!(n) }
                    }
                    None => { (guessed, unsure) = (true, true); f["default"].clone() }
                }
            }
            "time" => {
                let hit = (0..w.len()).filter(|i| !used[*i]).find_map(|i| clock(&w[i], w.get(i + 1)).map(|t| (i, t)));
                let Some((i, t)) = hit else { return None };
                used[i] = true;
                if w.get(i + 1).is_some_and(|n| matches!(n.text.as_str(), "am" | "pm")) { used[i + 1] = true }
                json!(t)
            }
            "list" => {
                let opts = f["options"].as_array()?;
                let mut best: Option<(i32, &Value, Vec<usize>)> = None;
                for o in opts {
                    let mut label = split(o["label"].as_str().unwrap_or(""));
                    // Radio: Composer's sentence calls it a channel, people a station.
                    if label.first().is_some_and(|w| w == "channel") && bare.iter().any(|w| w == "station") { label[0] = "station".into() }
                    let sym = o["label"].as_str().unwrap_or("");
                    let hits: Vec<usize> = (0..bare.len()).filter(|i| !used[*i] && (Some(*i) != value || label.len() == 1) && (bare[*i] == sym || sign(&bare[*i]) == sym || unit(&bare[*i]).is_some_and(|u| label.first().map(String::as_str) == Some(u.0)) || unit(&w[*i].unit).is_some_and(|u| label.first().map(String::as_str) == Some(u.0)) || !SMALL.contains(&bare[*i].as_str()) && fits(&bare[*i], &label) >= whole(&bare[*i]))).collect();
                    // "volume up": the name of the command knew "volume" already, and still it says which "up" is meant.
                    let more = (0..bare.len()).filter(|i| used[*i] && !SMALL.contains(&bare[*i].as_str()) && label.contains(&bare[*i])).count() as i32;
                    // A device or a variable is never meant by what is to be done: "open pendants" and "OPEN_ZONE_COUNT".
                    // Nor by a part of its name: "ton" is not the EQ_TONE_LOWER_LIMIT of some room.
                    if let Some((of, name)) = sym.rsplit_once("->") && (hits.iter().all(|i| DOING.contains(&bare[*i].as_str())) || !all_said(name, w) || of != "Variables" && !all_said(of.rsplit("->").next().unwrap_or(of), w)) { continue }
                    let s = (hits.len() as i32 + more) * 10 - label.len() as i32;
                    if !hits.is_empty() && best.as_ref().is_none_or(|b| s > b.0) { best = Some((s, o, hits)) }
                }
                match best {
                    Some((_, o, hits)) => { for i in hits { used[i] = true } o["value"].clone() }
                    None => {
                        // "if away" means "is True", and "if time 6pm" means "=": that is no guess.
                        let plain = matches!(opts.first()?["label"].as_str().unwrap_or("").to_lowercase().as_str(), "true" | "=" | "is" | "on");
                        if opts.len() > 1 { guessed = true; unsure |= !plain }
                        opts.first()?["value"].clone()
                    }
                }
            }
            "date" => {
                let from = values["from"].as_str().map(str::to_string);
                match (0..w.len()).filter(|i| !used[*i]).find_map(|i| date(&w[i..], from.as_deref()).map(|(n, d)| (i, n, d))) {
                    Some((i, n, d)) => { used[i..i + n].fill(true); json!(d) }
                    None => { (guessed, unsure) = (true, true); f["default"].clone() }
                }
            }
            "text" | "dynamic_list" => {
                let rest: Vec<usize> = (0..w.len()).filter(|i| !used[*i]).collect();
                if let Some(t) = said.take() {
                    for i in 0..w.len() { if w[i].at.start >= t.start && w[i].at.end <= t.end { used[i] = true } }
                    json!(typed[t.clone()])
                } else if let (Some(first), Some(last)) = (rest.first(), rest.last()) {
                    took = true;
                    // From the first to the last word, as it was typed, unless a name stands in between.
                    let whole = (*first..*last).all(|i| rest.contains(&i) || SMALL.contains(&bare[i].as_str()));
                    let text = if whole { typed[w[*first].at.start..w[*last].at.end].to_string() } else { rest.iter().map(|i| &typed[w[*i].at.clone()]).collect::<Vec<_>>().join(" ") };
                    for i in rest { used[i] = true }
                    json!(text)
                } else { (guessed, unsure) = (true, true); f.get("default").cloned().unwrap_or(json!("")) }
            }
            _ => return None,
        };
        values[name] = v;
    }
    Some((values, guessed, took, unsure))
}

fn flow(p: &Proj, text: &str, w: &[Word]) -> Vec<Hit> {
    let mut out = Vec::new();
    let mut add = |score: i32, key: &str, values: Value| if let Ok(b) = build(p, 0, None, key, &values, false) {
        // Below 1000 only the start of the word was typed, or not how long.
        out.push(Hit { score, base: score, on: None, value: json!({ "text": if b.kind == 5 { b.display.clone() } else { render_display(&b.display, b.device, &p.names) }, "where": "", "kind": kind_name(b.kind), "action": { "device": b.device, "key": key, "values": values }, "guessed": score < 1000 }) })
    };
    for mark in ["#", "//", "comment ", "note "] { if let Some(t) = text.strip_prefix(mark).map(str::trim).filter(|t| !t.is_empty()) { add(1000, "flow.comment", json!({ "text": t })); return out } }
    let Some(first) = w.first() else { return out };
    if ["delay", "wait", "pause"].contains(&first.text.as_str()) && let Some((n, u)) = duration(&w[1..].iter().filter(|x| !SMALL.contains(&x.text.as_str())).cloned().collect::<Vec<_>>()) { add(1000, "flow.delay", json!({ "amount": n, "unit": u })) }
    else if w.len() == 1 && "delay".starts_with(&first.text) { add(500, "flow.delay", json!({ "amount": 5, "unit": "seconds" })) }
    if w.len() == 1 && first.text.len() > 1 { for (word, key) in [("else", "flow.else"), ("stop", "flow.stop"), ("break", "flow.break")] { if word.starts_with(&first.text) { add(if word == first.text { 1000 } else { 500 }, key, json!({})) } } }
    out
}

#[cfg(test)]
pub fn suggest(p: &Proj, text: &str, limit: usize) -> Vec<Value> { look(p, text, limit, true) }
/// `quick`: leave out at once what does not know one of the words. It finds the same without.
#[cfg(test)]
fn look(p: &Proj, text: &str, limit: usize, quick: bool) -> Vec<Value> { let (hits, join, _) = hits(p, text, quick, None); finish(hits, limit, join) }
/// `room`: where the script starts. What it can do is meant without its name: "volume up".
/// Third: numbers that are not possible, as `(how well the rest fits, the device, what to say)`.
fn hits(p: &Proj, text: &str, quick: bool, room: Option<i64>) -> (Vec<Hit>, Option<&'static str>, Vec<(i32, i64, String)>) {
    let text = text.trim();
    let mut w = words(text);
    let mut hits = flow(p, text, &w);
    let mut wrong: Vec<(i32, i64, String)> = Vec::new();
    let (mut test, mut looped, mut join) = (None, false, None);
    // "and if", "or", "if", "while", "when".
    for _ in 0..2 {
        match w.first().map(|x| x.text.as_str()) {
            Some("and") => join = Some("and"),
            Some("or") => join = Some("or"),
            Some("if" | "when") => test = Some(true),
            Some("while" | "loop") => { test = Some(true); looped = true }
            _ => break,
        }
        w.remove(0);
    }
    if join.is_some() { test = Some(true) }
    let said = literal(text);
    // "=" alone also sets a variable: that is how such a line is written.
    let has_op = w.iter().filter(|x| said.as_ref().is_none_or(|t| !t.contains(&x.at.start))).any(|x| matches!(x.text.as_str(), "is" | "==" | "<" | ">" | ">=" | "<=" | "!="));
    let real: Vec<usize> = (0..w.len()).filter(|i| !SMALL.contains(&w[*i].text.as_str())).collect();
    // The number behind "=" or "set .. to" is the value, never the 2 of "Zone 2".
    let value = w.iter().position(|x| x.num.is_some() && said.as_ref() == Some(&x.at));
    if real.is_empty() { return (hits, join, wrong) }

    // Which items and variables are named.
    let score_name = |name: &str| -> (i32, Vec<usize>) {
        let hay = split(name);
        let mut s = 0;
        let mut at = Vec::new();
        // A word that says what to do names a thing only as a whole word: "set" is not the start of "SETPOINT".
        for i in &real { if Some(*i) == value || w[*i].num.is_some() && !hay.contains(&w[*i].text) { continue } let f = fits(&w[*i].text, &hay); if f >= whole(&w[*i].text) { s += f; at.push(*i) } }
        (s * 10 - hay.len() as i32, at)
    };
    let mut named: Vec<(i32, Vec<usize>, i64, Option<i64>)> = Vec::new();
    // A device with one proxy is one thing; its proxy stands for it.
    let shown = |n: &c4_ctx::c4_core::decode::ItemNode| n.item_type == 7 || n.item_type == 6 && !(n.children.len() == 1 && n.children[0].item_type == 7);
    let mut kinds: std::collections::HashMap<&str, usize> = Default::default();
    for f in p.items.all().iter().filter(|n| shown(n)).filter_map(|n| n.driver_file.as_deref()) { *kinds.entry(f).or_default() += 1 }
    let only = |n: &c4_ctx::c4_core::decode::ItemNode| shown(n) && n.driver_file.as_deref().is_some_and(|f| kinds.get(f) == Some(&1));
    // Which words mean a thing by what it is.
    let mut by_kind: HashMap<i64, Vec<usize>> = HashMap::new();
    for n in p.items.all() {
        if !matches!(n.item_type, 6..=9) { continue }
        if matches!(n.item_type, 6 | 7) && !shown(n) { continue }
        let (mut s, mut at) = score_name(&p.names.device_path(n.id));
        // "kitchen lights": a light is also meant by what it is, whatever it is called ("Cans", "Pendants").
        let kind: &[&str] = match crate::proxies::control(&p.decl, n.id).as_str() { "light_v2" | "light" => &["light", "lights", "lamp", "lamps"], "blind" | "blindV2" => &["shade", "shades", "blind", "blinds"], "fan" => &["fan", "fans"], _ => &[] };
        for i in &real { if kind.contains(&w[*i].text.as_str()) { by_kind.entry(n.id).or_default().push(*i); if !at.contains(i) { at.push(*i); s += 30 } } }
        // What an agent offers is asked for without its name: "if night", "start hall timer". So is the only thermostat,
        // alarm or garage door of a house: "disarm", "set heat to 62".
        if !at.is_empty() || n.item_type == 9 || only(n) { named.push((s, at, n.id, None)) }
    }
    for v in p.vars.iter().filter(|v| !v.hidden) {
        let (s, at) = score_name(&v.name);
        // "open" alone does not mean OPEN_ZONES, only a variable that is called just that.
        if at.iter().all(|i| DOING.contains(&w[*i].text.as_str())) && split(&v.name).len() > at.len() { continue }
        if !at.is_empty() {
            let (s2, at2) = score_name(&p.names.var_path(v.device_id, v.variable_id));
            named.push((s.max(s2), if at2.len() > at.len() { at2 } else { at }, v.device_id, Some(v.variable_id)));
        }
    }
    named.sort_by_key(|n| (p.items.by_id(n.2).is_none_or(|i| i.item_type != 9), -n.0));
    let agents = named.iter().filter(|n| p.items.by_id(n.2).is_some_and(|i| i.item_type == 9)).count();
    named.truncate(agents + 40);
    if let Some(r) = room && !named.iter().any(|n| n.2 == r && n.3.is_none()) { named.push((0, vec![], r, None)) }

    let mut kept = Kept::of(p);
    for (_, at, id, var) in &named {
        for offer in kept.as_mut().unwrap().offers(p, *id, *var).iter() {
            let (a, hay) = (&offer.act, &offer.words);
            let cond = a["kind"] == "conditional";
            if test == Some(true) && !cond { continue }
            if quick && real.iter().any(|i| !at.contains(i) && w[*i].num.is_none() && offer.knows_not(&w[*i].text, p, *id, *var)) { continue }
            let mut used: Vec<bool> = (0..w.len()).map(|i| at.contains(&i) || SMALL.contains(&w[i].text.as_str())).collect();
            // A random value is only meant when somebody says so.
            if a["key"] == "var.random" && !w.iter().any(|x| x.text.starts_with("rand")) { continue }
            let mut s = 0;
            let (mut words_hit, mut own) = (0, 0);
            for i in &real {
                if used[*i] && !at.contains(i) || w[*i].num.is_some() { continue }
                let t = w[*i].text.as_str();
                let mut f = fits(t, hay);
                if f == 0 { f = also(t).iter().map(|x| fits(x, hay)).max().unwrap_or(0).min(3) }
                if f > 0 && (!at.contains(i) || f >= 3) { s += f * 3; words_hit += 1; own += i32::from(!at.contains(i)); used[*i] = true }
            }
            let mut over = None;
            let Some((values, guessed, took, unsure)) = fill(a, &w, &mut used, text, said.as_ref(), value, &mut over) else {
                let dev = a["device"].as_i64().unwrap_or(*id);
                if let Some(o) = over && own > 0 && cond == (test == Some(true)) && real.iter().all(|i| used[*i] || w[*i].num.is_some()) { wrong.push((s * 4 + at.len() as i32 * 6, dev, format!("{}: {o}.", var.map_or_else(|| p.names.device_path(dev), |v| p.names.var_path(*id, v))))) }
                continue
            };
            // Words nobody knows are not a title or a message, unless something says that one is wanted.
            // A macro that is called just what was typed is meant.
            let named_whole = key_is(a, "macro.run") && a["fields"][0]["options"].as_array().into_iter().flatten().any(|o| o["value"] == values["id"] && split(o["label"].as_str().unwrap_or("")) == split(text));
            if took && own == 0 && !named_whole { continue }
            // The same for what nobody named: "disarm" says enough, "on" does not.
            if at.is_empty() && own == 0 && p.items.by_id(*id).is_some_and(|n| n.item_type != 9) { continue }
            if value.is_some_and(|i| !used[i]) { continue }
            let left: Vec<&str> = real.iter().filter(|i| !used[**i]).map(|i| w[*i].text.as_str()).collect();
            // Every word has to mean something, and something has to say what to do.
            if left.len() > 6 || (var.is_none() && words_hit == 0 && left.is_empty() && at.len() == real.len() && real.len() > 3) { continue }
            let dev = a["device"].as_i64().unwrap_or(*id);
            let key = a["key"].as_str().unwrap_or("");
            let Ok(b) = build(p, dev, *var, key, &values, looped) else { continue };
            let sentence = render_display(&b.display, b.device, &p.names);
            // A value of a list that was asked of the driver: where the line does not show it, nobody sees what was taken for it.
            let hidden = |f: &Value| f["type"] == "dynamic_list" && f["name"].as_str().and_then(|n| values[n].as_str()).is_some_and(|v| !v.is_empty() && !sentence.to_lowercase().contains(&v.to_lowercase()));
            if took && a["fields"].as_array().is_some_and(|l| l.iter().any(hidden)) { continue }
            // A driver command that took a number but whose own sentence never names the parameter reads as
            // nonsense ("Make it Degrees degrees at Thermostat" for "set thermostat to 70"): nobody can see what it
            // was set to. Leave such a line out of the suggestions; the Actions pane still offers it. Only driver
            // commands (dw:) can do this; our own commands render time, level and the like in their own words.
            let num_hidden = |f: &Value| matches!(f["type"].as_str(), Some("int" | "float"))
                && f["name"].as_str().map(|n| &values[n]).and_then(Value::as_f64).is_some_and(|num| {
                    let shown = if num.fract() == 0.0 { (num as i64).to_string() } else { num.to_string() };
                    !sentence.contains(&shown)
                });
            if key.starts_with("dw:") && a["fields"].as_array().is_some_and(|l| l.iter().any(num_hidden)) { continue }
            // The words in the sentence itself, so "on" finds "turn on" before "toggle", and whoever types what the
            // program writes gets that line.
            let said = split(&sentence);
            if left.iter().any(|t| !said.iter().any(|s| s == t)) { continue }
            let direct: i32 = real.iter().map(|i| fits(&w[*i].text, &said)).sum();
            let mut score = s * 4 + direct * 6 + at.len() as i32 * 6 - said.len() as i32;
            if guessed { score -= 12 }
            if cond != (test == Some(true) || has_op) { score -= 15 }
            // What a room says about itself is no way to change it: "volume 30" is a command to the device that plays there.
            if var.is_some() && !cond && p.items.by_id(*id).is_some_and(|n| matches!(n.item_type, 8 | 9)) { score -= 40 }
            // Several devices of a room have a volume, and one of them is the room's.
            let of_room = key == "px:SET_VOLUME_LEVEL" && p.names.room_of(dev).is_some_and(|r| p.volumes.get(&r).is_some_and(|l| l.contains(&dev)));
            if of_room { score += 14 }
            if named_whole { score += 80 }
            // The scene, timer or message whose very name was typed comes before a command with such a word in it.
            let picked = |all: bool| var.is_none() && a["fields"].as_array().into_iter().flatten().filter(|f| all || f["pick"].as_str().is_some_and(|p| !p.is_empty())).any(|f| f["options"].as_array().into_iter().flatten().any(|o| { let l = o["label"].as_str().unwrap_or(""); o["value"] == values[f["name"].as_str().unwrap_or("")] && all_said(l, &w) && split(l).iter().any(|x| x.parse::<f64>().is_err() && !loose(x)) }));
            let by_name = named_whole || picked(false);
            if by_name && !named_whole { score += 40 }
            // The variables of the project itself are the ones people mean.
            if var.is_some() && p.items.by_id(*id).is_none() { score += 6 }
            let mut action = json!({ "device": if var.is_some() { dev } else { crate::actions::row(p, dev, key) }, "key": key, "values": values });
            if let Some(v) = var { action["variable"] = json!(v) }
            if looped { action["loop"] = json!(true) }
            // "lights": one that is called so is no nearer to it than the cans next to it.
            let kind: i32 = by_kind.get(id).into_iter().flatten().map(|i| 4 - fits(&w[*i].text, &said)).sum();
            // A conditional nobody asked for with "if" is shown, and never taken for what was meant.
            // Nor what a room or an agent says about itself, unless all of its name was typed.
            // A variable is meant by its whole name, and one of a device or a room only together with whose it is.
            let own_name = p.names.item_name(*id).unwrap_or("");
            let vague = match *var {
                Some(v) => p.vars.iter().find(|x| (x.device_id, x.variable_id) == (*id, v)).is_none_or(|x| !all_said(&x.name, &w)) || p.items.by_id(*id).is_some() && !all_said(own_name, &w),
                // Something else has to be named by a word that says more than "on": its own name, what it is, or what only it can do.
                None => {
                    let names = split(own_name);
                    let itself = by_kind.contains_key(id) || at.iter().any(|i| { let t = w[*i].text.as_str(); !loose(t) && fits(t, &names) >= whole(t) });
                    let does = real.iter().any(|i| { let t = w[*i].text.as_str(); let n = |t: &str| if at.contains(i) { 4 } else { whole(t) }; w[*i].num.is_none() && !loose(t) && (fits(t, hay) >= n(t) || !at.contains(i) && fits(t, &said) >= whole(t) || also(t).iter().any(|x| !loose(x) && fits(x, hay) == 4)) });
                    !itself && !does && !picked(true)
                }
            };
            // The name of a lamp alone does not say what to do with it, nor does a word that only stands in the sentence
            // because the name does: "kitchen" is no "Activate scene 'Downstairs' based on Kitchen". What a word fills in
            // counts for a thing that was named, and a word of its name when the sentence begins with it: "lock".
            let begins = |i: usize| said.first().is_some_and(|x| fits(&w[i].text, std::slice::from_ref(x)) == 4 || also(&w[i].text).contains(&x.as_str()));
            let says = real.iter().any(|i| begins(*i) || used[*i] && !at.contains(i) && unit(&w[*i].text).is_none() && (!at.is_empty() || fits(&w[*i].text, hay) > 0 || also(&w[*i].text).iter().any(|x| fits(x, hay) > 0)));
            let silent = !cond && !by_name && !has_op && (!says || real.len() == 1 && !begins(real[0]));
            // "if cans": on or off, nobody said.
            let which = cond && var.is_none() && !by_name && real.iter().all(|i| at.contains(i)) && !real.iter().any(|i| fits(&w[*i].text, hay) > 0 && !split(&p.names.device_path(*id)).iter().any(|n| fits(&w[*i].text, std::slice::from_ref(n)) > 0));
            // A driver's own command whose sentence does not show what was filled in: nobody sees what became of the 70.
            let typed_too = |t: &str| split(t).iter().any(|x| w.iter().any(|w| w.text == *x));
            let unseen = key.starts_with("dw:") && a["fields"].as_array().into_iter().flatten().any(|f| { let v = &values[f["name"].as_str().unwrap_or("")]; let t = v.as_str().map_or_else(|| v.to_string(), str::to_string); (*v != f["default"] || typed_too(&t)) && !t.is_empty() && !v.is_null() && !sentence.to_lowercase().contains(&t.to_lowercase()) });
            // Nobody means "Toggle TV/Video" with "watch tv".
            let flips = said.first().is_some_and(|x| x == "toggle") && !real.iter().any(|i| w[*i].text.starts_with("togg") || w[*i].text == "flip");
            let guessed = unsure || vague || silent || which || unseen || flips || cond && test != Some(true) && !has_op;
            hits.push(Hit { score, base: score + said.len() as i32 + kind * 6, on: (var.is_none() || p.items.by_id(dev).is_some()).then_some(dev), value: json!({ "text": sentence, "where": p.names.device_path(dev), "kind": kind_name(b.kind), "action": action, "guessed": guessed, "of_room": of_room, "by_name": by_name, "by_kind": by_kind.contains_key(id) && !all_said(own_name, &w) }) });
        }
    }
    (hits, join, wrong)
}

/// Where the script is that is typed into: the room of what starts it, and the rooms its lines are about.
#[derive(Default)]
pub struct Around { pub room: Option<i64>, pub used: Vec<i64> }
impl Around {
    pub fn of(p: &Proj, device: i64, event: i64) -> Around {
        fn rooms(p: &Proj, l: &[crate::script::Line], out: &mut Vec<i64>) { for x in l { if let Some(r) = p.names.room_of(x.device) && !out.contains(&r) { out.push(r) } rooms(p, &x.steps, out) } }
        let mut used = vec![];
        if let Some(e) = p.code.iter().find(|e| (e.device_id, e.event_id) == (device, event)) { rooms(p, &e.steps, &mut used) }
        Around { room: p.names.room_of(device), used }
    }
    /// 0 the room of the event, 1 one the script uses, 2 the same floor, 3 the rest of the house.
    fn rank(&self, p: &Proj, id: i64) -> usize {
        let Some(r) = p.names.room_of(id) else { return 3 };
        let floor = |r: i64| p.items.by_id(r).map(|n| n.parent);
        if self.room == Some(r) { 0 } else if self.used.contains(&r) { 1 } else if self.room.is_some_and(|o| floor(o) == floor(r)) { 2 } else { 3 }
    }
}
/// Words that mean the opposite of each other: who types one does not want the other.
const OPPOSITE: [(&str, &str); 4] = [("on", "off"), ("open", "close"), ("start", "stop"), ("lock", "unlock")];
/// The same as [`suggest`] for a script that is open: what is near comes first, nothing is guessed that matters, and it
/// says when several fit equally well or when nothing does.
pub fn here(p: &Proj, text: &str, limit: usize, around: Option<&Around>) -> Value {
    let (mut hits, join, mut wrong) = hits(p, text, true, around.and_then(|a| a.room));
    // Only words that fit everything, or a number alone: that is no line yet, and nothing is made up from it.
    let typed_words = words(text);
    if !text.trim_start().starts_with(['#', '/']) && typed_words.iter().all(empty_word) { hits.retain(|h| h.value["action"]["key"].as_str().is_some_and(|k| k.starts_with("flow."))); wrong.clear() }
    // "if the cans are not on" is "off": what has two states only is in the other one.
    if hits.iter().all(|h| h.value["guessed"] == true) {
        for (t, of_var) in turned(text) {
            let mut v = here(p, &t, limit, around);
            let l = &v["lines"][0];
            // A variable is only turned round where it is True or False, and a lamp only where it is on or off.
            if l["guessed"] == false && l["action"]["variable"].is_null() != of_var && (!of_var || l["text"].as_str().is_some_and(|t| t.ends_with(" is True") || t.ends_with(" is False"))) { v["text"] = json!(text); return v }
        }
    }
    // Two conditions in one line, each of them whole by itself.
    if hits.iter().all(|h| h.value["guessed"] == true) && let Some(l) = compound(p, text, around) { return json!({ "text": text, "several": false, "lines": [l] }) }
    let typed = split(text);
    let none = Around::default();
    let a = around.unwrap_or(&none);
    // Which variable the other one is, nobody can guess.
    hits.retain(|h| !(h.value["guessed"] == true && matches!(h.value["action"]["key"].as_str(), Some("var.copy" | "var.cmp" | "var.mathvar"))));
    hits.retain(|h| { let said = split(h.value["text"].as_str().unwrap_or("")); !OPPOSITE.iter().flat_map(|(x, y)| [(*x, *y), (*y, *x)]).any(|(x, y)| typed.iter().any(|t| t == x) && !typed.iter().any(|t| t == y) && !said.iter().any(|t| t == x) && said.iter().any(|t| t.trim_end_matches('s') == y || t.strip_suffix("ed") == Some(y))) });
    // A room that is named: only what is in it, and what belongs to no room.
    let named: Vec<i64> = p.items.all().iter().filter(|n| n.item_type == 8).filter(|n| { let w = split(&n.name); !w.is_empty() && w.iter().all(|w| typed.contains(w)) }).map(|n| n.id).collect();
    let within = |h: &Hit| h.on.and_then(|d| p.names.room_of(d)).is_some_and(|r| named.contains(&r));
    if hits.iter().any(within) { hits.retain(|h| h.on.and_then(|d| p.names.room_of(d)).is_none_or(|r| named.contains(&r))) }
    // The same line for one lamp or another: the nearest first.
    let same = |h: &Hit| { let a = &h.value["action"]; h.on.map(|_| format!("{} {} {} {} {}", a["key"], a["variable"], a["values"], a["loop"], h.base)) };
    // A number that cannot be is said, and no other line is made of the same words.
    if hits.iter().all(|h| h.value["guessed"] == true) {
        if !named.is_empty() && wrong.iter().any(|x| p.names.room_of(x.1).is_some_and(|r| named.contains(&r))) { wrong.retain(|x| p.names.room_of(x.1).is_some_and(|r| named.contains(&r))) }
        if let Some(x) = wrong.iter().min_by_key(|x| (-x.0, a.rank(p, x.1))) { return json!({ "text": text, "several": false, "lines": [], "say": x.2, "go": "" }) }
        let w = words(text);
        if w.first().is_some_and(|x| ["delay", "wait", "pause"].contains(&x.text.as_str())) && let Some((n, u)) = duration(&w[1..]) && let Err(e) = build(p, 0, None, "flow.delay", &json!({ "amount": n, "unit": u }), false) { return json!({ "text": text, "several": false, "lines": [], "say": e.message, "go": "" }) }
    }
    // A line that is only half known stands under those that are clear.
    // The device that makes the sound in the room stands above them all: only its output is still to be picked.
    let near = |h: &Hit| h.value["of_room"] == true && h.on.is_some_and(|d| if named.is_empty() { a.rank(p, d) == 0 } else { p.names.room_of(d).is_some_and(|r| named.contains(&r)) });
    let pick = hits.iter().any(|h| near(h) && h.value["guessed"] == true);
    let clear = |h: &Hit| near(h) || h.value["guessed"] != true;
    // Beside a line that was meant, a variable with one of these words in its name says nothing.
    if hits.iter().any(clear) { hits.retain(|h| clear(h) || h.value["action"]["variable"].is_null() && !h.value["action"]["values"]["source"].is_string()) }
    let mut best: HashMap<String, i32> = HashMap::new();
    for h in &hits { if let Some(k) = same(h) { let b = best.entry(k).or_insert(h.score); *b = (*b).max(h.score) } }
    let order: HashMap<i64, usize> = p.items.all().iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    hits.sort_by_cached_key(|h| (!near(h), !clear(h), -same(h).and_then(|k| best.get(&k).copied()).unwrap_or(h.score), same(h), h.on.map(|d| (a.rank(p, d), -h.score, order.get(&d).copied().unwrap_or(usize::MAX)))));
    let several = around.is_some() && hits.first().is_some_and(|f| same(f).is_some_and(|k| { let l: Vec<usize> = hits.iter().filter(|h| same(h).as_ref() == Some(&k)).filter_map(|h| h.on).map(|d| a.rank(p, d)).collect(); l.len() > 1 && l[0] > 1 }));
    // "dinner" is a scene and an announcement: which one is meant, only the user knows.
    let names = around.is_some() && hits.first().is_some_and(|f| f.value["by_name"] == true && f.value["guessed"] != true && hits.iter().any(|h| h.value["by_name"] == true && h.value["guessed"] != true && h.value["action"]["device"] != f.value["action"]["device"] && split(h.value["text"].as_str().unwrap_or("")).iter().filter(|w| typed.contains(w)).count() >= split(f.value["text"].as_str().unwrap_or("")).iter().filter(|w| typed.contains(w)).count()));
    // Nor is another command meant for sure while something has just that name.
    let other = around.is_some() && hits.first().is_some_and(|f| f.value["by_name"] != true && f.value["guessed"] != true && f.on.is_none_or(|d| p.items.by_id(d).is_some_and(|n| n.item_type == 9))) && hits.iter().any(|h| h.value["by_name"] == true && h.value["guessed"] != true);
    // "living room lights": three of them, and none is called so. Each is as near as the next.
    let lights = around.is_some() && hits.first().is_some_and(|f| f.value["by_kind"] == true && f.value["guessed"] != true && f.on.is_some_and(|d| same(f).is_some_and(|k| hits.iter().filter(|h| h.value["by_kind"] == true && same(h).as_ref() == Some(&k)).filter_map(|h| h.on).filter(|o| a.rank(p, *o) == a.rank(p, d)).count() > 1)));
    // Two lines for one thing that differ only in a word nobody typed: the cool setpoint or the heat setpoint.
    let twins = around.is_some() && match &hits[..] {
        [f, g, ..] if f.value["guessed"] != true && g.value["guessed"] != true && f.value["by_name"] != true && g.value["by_name"] != true && f.on.is_some() && f.on == g.on && f.base == g.base && f.value["kind"] == "action" && g.value["kind"] == "action" => {
            let (x, y) = (split(f.value["text"].as_str().unwrap_or("")), split(g.value["text"].as_str().unwrap_or("")));
            x != y && x.len() == y.len() && x.iter().zip(&y).all(|(x, y)| x == y || !typed.contains(x) && !typed.contains(y))
        }
        _ => false,
    };
    let several = several || pick || names || other || lights || twins;
    for (i, h) in hits.iter_mut().enumerate() { h.score = -(i as i32); if let Some(o) = h.value.as_object_mut() { o.remove("of_room"); o.remove("by_name"); o.remove("by_kind"); } }
    let lines = finish(hits, limit, join);
    let mut out = json!({ "text": text, "several": several && lines.len() > 1, "lines": lines });
    if lines_empty(&out) && let Some((say, go)) = what_of(text).filter(|_| typed_words.iter().any(|t| t.num.is_some())).or_else(|| nothing(p, text)).or_else(|| what_of(text)) { (out["say"], out["go"]) = (json!(say), json!(go)); if go == "timer" && let Some(l) = later(p, text, around) { out["timer"] = l } }
    out
}
/// "turn off the cans after 5 minutes": how long, what then, and a name for the timer that does it.
fn later(p: &Proj, text: &str, around: Option<&Around>) -> Option<Value> {
    let raw = words(text);
    let i = raw.iter().position(|w| matches!(w.text.as_str(), "after" | "in"))?;
    let (n, unit) = duration(&raw[i + 1..])?;
    let ms = n * match unit { "milliseconds" => 1, "seconds" => 1000, "minutes" => 60_000, "hours" => 3_600_000, _ => return None };
    let v = here(p, text.get(..raw[i].at.start)?.trim(), 1, around);
    let l = &v["lines"][0];
    let mut out = json!({ "ms": ms, "name": "", "text": "", "action": null });
    if v["several"] == true || l["guessed"] != false || l["kind"] != "action" { return Some(out) }
    let does = match l["action"]["key"].as_str().unwrap_or("") { "cmd:OFF" | "room.off" | "px:OFF" => " Off", "cmd:ON" | "px:ON" => " On", _ => "" };
    out["name"] = json!(format!("{}{does}", p.names.device_path(l["action"]["device"].as_i64().unwrap_or(0)).replace("->", " ")));
    (out["text"], out["action"]) = (l["text"].clone(), l["action"].clone());
    Some(out)
}
/// The same question asked the other way round, each with whether it is about a variable: "not on" is "off", "not away"
/// is "away is false".
fn turned(text: &str) -> Vec<(String, bool)> {
    let low = text.trim().to_lowercase().replace("isn't", "is not").replace("aren't", "are not");
    let Some(begin) = ["if ", "while ", "when ", "and ", "or "].into_iter().find(|s| low.starts_with(s)) else { return vec![] };
    if low.contains(['"', '=']) { return vec![] }
    const PAIRS: [(&str, &str); 4] = [("on", "off"), ("open", "closed"), ("locked", "unlocked"), ("night", "day")];
    let turn = |t: &str| PAIRS.iter().flat_map(|(a, b)| [(*a, *b), (*b, *a)]).find_map(|(a, b)| t.strip_suffix(a).filter(|r| r.is_empty() || r.ends_with(' ')).map(|r| format!("{r}{b}")));
    let mut out = vec![];
    // "the cans are not on", "away is not true"
    for (a, b, var) in PAIRS.iter().flat_map(|(a, b)| [(*a, *b, false), (*b, *a, false)]).chain([("true", "false", true), ("false", "true", true)]) {
        let Some(at) = low.find(&format!(" not {a}")) else { continue };
        let rest = &low[at + 5 + a.len()..];
        if rest.is_empty() || rest.starts_with(' ') { out.push((format!("{} {b}{rest}", &low[..at]), var)) }
    }
    // "not away", "not cans on", "not night"
    if let Some(rest) = low[begin.len()..].trim_start().strip_prefix("not ") && !rest.contains(" and ") && !rest.contains(" or ") {
        if let Some(t) = turn(rest) { out.push((format!("{begin}{t}"), false)) }
        for (a, b) in [(" is true", " is false"), (" is false", " is true")] { if let Some(r) = rest.strip_suffix(a) { out.push((format!("{begin}{r}{b}"), true)) } }
        if !rest.ends_with(" true") && !rest.ends_with(" false") { out.push((format!("{begin}{rest} is false"), true)) }
    }
    out
}
/// What is still missing when only "turn on" or "30" was typed.
fn what_of(text: &str) -> Option<(String, &'static str)> {
    let w = words(text);
    if w.is_empty() || !w.iter().all(empty_word) { return None }
    let t = text.trim();
    if w.iter().all(|t| t.num.is_some()) { return Some((format!("Say what {t} is for, for example \"cans {t}\" or \"delay {t} s\"."), "")) }
    if w.iter().any(|t| t.num.is_some()) && duration(&w).is_some() { return Some((format!("Say what should last {t}, for example \"delay {t}\"."), "")) }
    if t.chars().count() < 2 { return None }
    Some((format!("Say which one: \"{t}\" and the name of a device, a room or a variable."), ""))
}
/// "if the cans are on and the sconces are off": every part is a condition of its own. And binds closer than Or, as everywhere.
fn compound(p: &Proj, text: &str, around: Option<&Around>) -> Option<Value> {
    let low = text.trim().to_lowercase();
    if low.len() != text.trim().len() || low.contains('"') { return None }
    let looped = low.starts_with("while ");
    let rest = text.trim().get(["if ", "when ", "while "].iter().find(|x| low.starts_with(**x))?.len()..)?;
    let cut = |t: &str, by: &str| -> Vec<String> { let l = t.to_lowercase(); let mut out = vec![]; let mut from = 0; for (i, _) in l.match_indices(by) { if i >= from { out.push(t[from..i].to_string()); from = i + by.len() } } out.push(t[from..].to_string()); out };
    let groups: Vec<Vec<String>> = cut(rest, " or ").iter().map(|g| cut(g, " and ")).collect();
    if groups.iter().map(Vec::len).sum::<usize>() < 2 { return None }
    let mut any = vec![];
    let mut says = vec![];
    for g in &groups {
        let (mut all, mut say) = (vec![], vec![]);
        for part in g {
            let v = here(p, &format!("if {}", part.trim()), 1, around);
            let l = v["lines"].get(0).filter(|l| l["guessed"] != true && l["kind"] == "if" && v["several"] != true)?;
            say.push(l["text"].as_str()?.strip_prefix("If ")?.to_string());
            all.push(match l["condition"].is_null() { true => json!({ "action": l["action"], "text": say.last() }), false => l["condition"].clone() });
        }
        says.push(say.join(" and "));
        any.push(json!({ "all": all }));
    }
    Some(json!({ "text": format!("{} {}", if looped { "While" } else { "If" }, says.join(" or ")), "where": "", "kind": if looped { "while" } else { "if" }, "condition": { "any": any }, "loop": looped, "action": null, "guessed": false }))
}
fn lines_empty(v: &Value) -> bool { v["lines"].as_array().is_none_or(Vec::is_empty) }
/// How many letters have to change to make one word of the other.
fn apart(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut last = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() { let now = if x == *y { last } else { 1 + last.min(row[j]).min(row[j + 1]) }; last = std::mem::replace(&mut row[j + 1], now) }
    }
    row[b.len()]
}
fn key_is(a: &Value, key: &str) -> bool { a["key"] == key }
/// Why nothing fits, in words that help: `(the sentence, a page to go to)`.
fn nothing(p: &Proj, text: &str) -> Option<(String, &'static str)> {
    let typed: Vec<String> = split(text).into_iter().filter(|t| t.len() > 1 && !SMALL.contains(&t.as_str()) && !matches!(t.as_str(), "if" | "while" | "when" | "or") && !t.chars().all(|c| c.is_ascii_digit())).collect();
    let is = |t: &str, l: &[&str]| l.contains(&t);
    if typed.iter().any(|t| is(t, &["all", "every", "everything"])) && typed.iter().any(|t| is(t, &["light", "lights", "lamps"])) {
        return Some(("Use a lighting scene for this: it is one line, and you can add lights to it later.".into(), "scenes"));
    }
    if typed.iter().any(|t| is(t, &["everything", "all"])) && typed.iter().any(|t| is(t, &["off", "on"])) {
        return Some(("For the lights use a lighting scene: it is one line. For audio and video turn off each room that has them, for example \"turn off living room\".".into(), "scenes"));
    }
    let raw = words(text);
    // "after 5 minutes": a Delay would hold up the whole script, and starting again would not push it back.
    if let Some(i) = raw.iter().position(|w| matches!(w.text.as_str(), "after" | "in")) && duration(&raw[i + 1..]).is_some() && !raw.first().is_some_and(|w| is(&w.text, &["if", "while", "when"])) {
        return Some(("Use a timer for this: restart it here, so that it begins again each time, and put what should happen later in the script of its event Expires. \"delay 10 s\" is for short waits.".into(), "timer"));
    }
    for (what, there, go) in [("timer", p.agents.timers.iter().map(|t| t.1.clone()).collect::<Vec<_>>(), "timer"), ("macro", p.agents.macros.iter().map(|m| m.1.clone()).collect(), "macro")] {
        if !typed.iter().any(|t| t == what) { continue }
        let name: Vec<&str> = raw.iter().map(|w| w.text.as_str()).filter(|t| *t != what && !SMALL.contains(t) && !DOING.contains(t) && !is(t, &["start", "stop", "restart", "run", "execute", "if", "while", "when", "add", "cancel", "expired"])).collect();
        if name.is_empty() || there.iter().any(|n| { let n = split(n); name.iter().all(|w| n.iter().any(|x| x == w)) }) { continue }
        let title = name.iter().map(|w| { let mut c = w.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()) }).collect::<Vec<_>>().join(" ");
        return Some((format!("There is no {what} called \"{title}\"."), go));
    }
    let things: Vec<(i64, Vec<String>)> = p.items.all().iter().filter(|n| matches!(n.item_type, 6..=9)).map(|n| (n.id, split(&n.name))).collect();
    // The thing whose name uses up the most of the words.
    let hit = things.iter().map(|(id, w)| (w.iter().filter(|w| typed.contains(w)).count() * 10 + p.names.room_of(*id).and_then(|r| p.names.item_name(r)).map_or(0, |r| split(r).iter().filter(|w| typed.contains(w)).count()), *id, w)).filter(|h| h.0 >= 10 && h.2.iter().all(|w| typed.contains(w))).max_by_key(|h| h.0);
    if let Some((_, id, own)) = hit {
        let path = p.names.device_path(id);
        let room = split(&path);
        let left: Vec<&String> = typed.iter().filter(|t| !own.contains(t) && !room.contains(t)).collect();
        let mut can: Vec<String> = actions_for(p, id, None).iter().filter(|a| a["disabled"].is_null() && a["kind"] == "command").filter_map(|a| a["label"].as_str().map(|l| l.split_once(": ").map_or(l, |x| x.1).to_string())).collect();
        can.dedup();
        if can.is_empty() || left.is_empty() { return None }
        let more = if can.len() > 5 { " ..." } else { "" };
        can.truncate(5);
        let words = left.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ");
        return Some((format!("{path} cannot \"{words}\". It can: {}{more}", can.join(", ")), ""));
    }
    let known = |t: &str| things.iter().any(|(_, w)| fits(t, w) > 0) || p.vars.iter().any(|v| fits(t, &split(&v.name)) > 0) || DOING.contains(&t) || !also(t).is_empty() || matches!(t, "off" | "on" | "toggle" | "delay" | "wait");
    let odd = typed.iter().find(|t| !known(t))?;
    let near = things.iter().flat_map(|(id, w)| w.iter().map(|w| (apart(odd, w), *id))).filter(|(n, _)| *n <= 1 + odd.chars().count() / 6).min_by_key(|x| x.0);
    let close = near.map_or(String::new(), |(_, id)| format!(" Close to it: {}.", p.names.device_path(id)));
    Some((format!("Nothing here is called \"{odd}\".{close}"), ""))
}
fn finish(mut hits: Vec<Hit>, limit: usize, join: Option<&str>) -> Vec<Value> {
    hits.sort_by_key(|h| -h.score);
    let mut seen = std::collections::HashSet::new();
    hits.retain(|h| seen.insert(h.value["action"].to_string()));
    hits.truncate(limit);
    hits.into_iter().map(|h| { let mut v = h.value; if let Some(j) = join { v["join"] = json!(j) } v }).collect()
}

pub async fn op(ctx: &Ctx, text: &str, limit: usize, event: Option<(i64, i64)>) -> AreaResult {
    let mut p = load(ctx).await?;
    // "play the news in the kitchen": a room that is named says what it can play. Not more than three: each is five questions.
    let typed: Vec<String> = split(text).into_iter().filter(|t| t.len() > 2 && !SMALL.contains(&t.as_str())).collect();
    let rooms: Vec<i64> = p.items.all().iter().filter(|n| n.item_type == 8 && split(&n.name).iter().any(|w| typed.iter().any(|t| w.starts_with(t.as_str())))).map(|n| n.id).take(3).collect();
    for room in rooms { crate::ready_for(ctx, &mut p, &json!({ "key": "room.media", "device": room })).await }
    let around = event.map(|(d, e)| Around::of(&p, d, e));
    Ok(here(&p, text, limit, around.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::house;

    #[test]
    fn typed_words_become_lines() {
        let p = house(0);
        for (typed, first) in [
            ("turn on kitchen lights", "Turn on the Kitchen->Lights"),
            ("kitchen lights off", "Turn off the Kitchen->Lights"),
            ("kitchen lights 40%", "Set the Kitchen->Lights brightness to 40%"),
            ("set hall lights to 25", "Set the Hall->Lights brightness to 25%"),
            ("ramp sink light to 10 over 5 seconds", "Ramp the Kitchen->Sink Light brightness to 10% over 5 Seconds"),
            ("toggle sink", "Toggle the Kitchen->Sink Light"),
            ("lock front door", "Lock the Hall->Front Door"),
            ("if front door locked", "If Hall->Front Door is locked"),
            ("if kitchen lights is on", "If Kitchen->Lights is on"),
            ("while hall lights on", "While Hall->Lights is on"),
            ("if night", "If time is night time"),
            ("if time > 18:30", "If time > 6:30 PM"),
            ("if 6pm", "If time = 6:00 PM"),
            ("if weekday", "If day of the week = Monday, Tuesday, Wednesday, Thursday, Friday"),
            ("delay 10 s", "delay 10 seconds"),
            ("wait 1 min 30 s", "delay 90 seconds"),
            ("wait 2 minutes", "delay 2 minutes"),
            ("delay 1:30", "delay 90 seconds"),
            ("stop", "Stop"),
            ("else", "Else"),
            ("# lights at night", "lights at night"),
            ("start hall timer", "Start Timer 'Hall Timer'"),
            ("if hall timer is running", "If Timer 'Hall Timer' is running"),
            ("evening scene", "Activate Lighting Scene \"Evening\""),
            ("run goodnight macro", "Execute Macro 'Goodnight'"),
            ("goodnight", "Execute Macro 'Goodnight'"),
            ("push door open", "Send Push Notification \"Door Open\""),
            ("counter add 2", "Variables->Counter = Variables->Counter + 2"),
            ("if counter > 5", "If Variables->Counter is above 5"),
            ("set away true", "Variables->Away = True"),
            ("if away", "If Variables->Away is True"),
            ("turn kitchen off", "Turn off Kitchen"),
        ] {
            let got = suggest(&p, typed, 6);
            let t: Vec<&str> = got.iter().map(|g| g["text"].as_str().unwrap()).collect();
            assert_eq!(t.first().copied(), Some(first), "{typed}: {t:#?}");
        }
        assert_eq!(suggest(&p, "and if night", 3)[0]["join"], "and");
        // A text is taken as it was typed: every word, every capital.
        for (typed, first) in [
            ("last door = Dinner is at the Smiths'", "Variables->Last Door = 'Dinner is at the Smiths''"),
            ("last door = \"on\"", "Variables->Last Door = 'on'"),
            ("set last door to The door is open", "Variables->Last Door = 'The door is open'"),
            ("if last door = The kitchen lights are on", "If Variables->Last Door is 'The kitchen lights are on'"),
            // The words the program itself writes.
            ("if counter is above 5", "If Variables->Counter is above 5"),
            ("if counter is below 5", "If Variables->Counter is below 5"),
            ("if after 10 pm", "If time > 10:00 PM"),
            ("if before 6:30 am", "If time < 6:30 AM"),
        ] {
            let got = suggest(&p, typed, 6);
            let t: Vec<&str> = got.iter().map(|g| g["text"].as_str().unwrap()).collect();
            assert_eq!(t.first().copied(), Some(first), "{typed}: {t:#?}");
        }
        for (typed, first) in [
            ("counter = counter - limit", "Variables->Counter = Variables->Counter - Variables->Limit"),
            ("counter = counter + limit", "Variables->Counter = Variables->Counter + Variables->Limit"),
            ("counter - 2", "Variables->Counter = Variables->Counter - 2"),
        ] {
            let got = suggest(&p, typed, 6);
            assert_eq!(got.first().map(|g| g["text"].as_str().unwrap()), Some(first), "{typed}: {got:#?}");
        }
        // Dates, the way people write them.
        for (typed, first) in [
            ("if date = 2026-12-24", "If date = December 24, 2026"),
            ("if date > 12/24/26", "If date > December 24, 2026"),
            ("if date between 2026-12-24 and 2027-01-02", "If date is between December 24, 2026 and January 2, 2027"),
            ("if date between December 24, 2026 and jan 2", "If date is between December 24, 2026 and January 2, 2027"),
        ] {
            let got = suggest(&p, typed, 6);
            assert_eq!(got.first().map(|g| g["text"].as_str().unwrap()), Some(first), "{typed}: {got:#?}");
        }
        assert!(suggest(&p, "if date = december 24", 6)[0]["text"].as_str().unwrap().starts_with("If date = December 24, 20"));
        // The number behind "to" or "=" is the value, also where a name has the same number in it.
        let mut z = house(0);
        let mut more = z.vars.to_vec();
        for (n, name) in ["CURRENT_-Zone 2 Speakers_COUNTER", "OUTPUT_-Zone 2 Speakers_VOLUME"].into_iter().enumerate() {
            let mut v = more.iter().find(|v| v.name == "Counter").unwrap().clone();
            (v.variable_id, v.name) = (900 + n as i64, name.into());
            more.push(v);
        }
        z.names = crate::model::Names::new(&z.items, &more, &[]);
        z.vars = std::sync::Arc::new(more);
        for typed in ["set counter to 2", "counter = 2"] {
            let got = suggest(&z, typed, 8);
            assert_eq!(got.first().map(|g| g["text"].as_str().unwrap()), Some("Variables->Counter = 2"), "{typed}: {got:#?}");
        }
        assert_eq!(suggest(&z, "set counter to random", 3)[0]["action"]["key"], "var.random");
        // The only lock of the house needs no name; which of two lamps is meant has to be said.
        assert_eq!(suggest(&p, "lock", 3)[0]["text"], "Lock the Hall->Front Door");
        // A "not" that a line cannot say is no line at all, never the opposite of it.
        for typed in ["if kitchen lights not on", "if front door is not locked", "if night not"] {
            for g in suggest(&p, typed, 6) { let t = g["text"].as_str().unwrap(); assert!(t.contains("!=") || t.contains("not") || t.contains("n't"), "{typed}: {t}") }
        }
        // Words nobody knows are no text for something nobody named.
        for typed in ["purple elephants dance", "disarm purple", "front door purple"] {
            let got = suggest(&p, typed, 6);
            assert!(got.iter().all(|g| !g["text"].as_str().unwrap().to_lowercase().contains("purple")), "{typed}: {got:#?}");
        }
        assert!(suggest(&p, "purple elephants", 5).is_empty());
        // Two lamps of the same name: both are listed, with their room.
        let l = suggest(&p, "lights on", 5);
        assert!(l.iter().any(|g| g["where"] == "Kitchen->Lights") && l.iter().any(|g| g["where"] == "Hall->Lights"), "{l:#?}");
    }

    /// Two lamps of one name: the one in the room of the event, else one the script uses, else nobody is preferred.
    #[test]
    fn typing_knows_where_it_is() {
        let p = house(0);
        let kitchen = p.items.all().iter().find(|n| n.item_type == 8 && n.name == "Kitchen").unwrap().id;
        let hall = p.items.all().iter().find(|n| n.item_type == 8 && n.name == "Hall").unwrap().id;
        let first = |typed: &str, a: Around| { let v = here(&p, typed, 5, Some(&a)); (v["lines"][0]["text"].as_str().unwrap_or("").to_string(), v["several"].as_bool().unwrap()) };
        let near = |r: Option<i64>, used: Vec<i64>| Around { room: r, used };
        assert_eq!(first("turn off lights", near(Some(kitchen), vec![])), ("Turn off the Kitchen->Lights".into(), false));
        assert_eq!(first("turn off lights", near(Some(hall), vec![])), ("Turn off the Hall->Lights".into(), false));
        assert_eq!(first("turn off lights", near(None, vec![hall])), ("Turn off the Hall->Lights".into(), false));
        assert!(first("turn off lights", near(None, vec![])).1, "several fit, and none is nearer");
        // A lamp that is not called so is a light all the same.
        let v = here(&p, "turn off lights", 5, Some(&near(Some(kitchen), vec![])));
        let l: Vec<&str> = v["lines"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap()).collect();
        assert_eq!(&l[..2], ["Turn off the Kitchen->Lights", "Turn off the Kitchen->Sink Light"], "the kitchen before the hall: {l:?}");
        // A room that is named is meant, wherever the script is, and the opposite never is.
        let v = here(&p, "turn off hall lights", 12, Some(&near(Some(kitchen), vec![])));
        let l: Vec<&str> = v["lines"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap()).collect();
        assert!(l[0] == "Turn off the Hall->Lights" && !l.iter().any(|t| t.contains("Kitchen") || t.contains("Turn on")), "{l:?}");
        // What nobody knows, and what a thing cannot do.
        // What the room itself can do needs no name in a script of that room.
        assert_eq!(first("volume up", near(Some(kitchen), vec![])).0, "Send command 'Pulse Volume up' to Kitchen");
        let say = |t: &str| here(&p, t, 5, None)["say"].as_str().unwrap_or("").to_string();
        assert_eq!(say("turn on kitchne"), "Nothing here is called \"kitchne\". Close to it: Kitchen.");
        assert!(say("explode front door").starts_with("Hall->Front Door cannot \"explode\". It can: Lock"), "{}", say("explode front door"));
        assert!(here(&p, "all lights off", 5, None)["lines"].as_array().unwrap().is_empty() || !say("all lights off").is_empty());
    }
    /// Enter must never add a guess: what is not possible is said, and what is half known is marked so.
    #[test]
    fn nothing_is_guessed_that_enter_would_add() {
        let p = house(0);
        let kitchen = p.items.all().iter().find(|n| n.item_type == 8 && n.name == "Kitchen").unwrap().id;
        let near = Around { room: Some(kitchen), used: vec![] };
        let ask = |t: &str| here(&p, t, 5, Some(&near));
        let v = ask("dim sink light to 200");
        assert!(v["lines"].as_array().unwrap().is_empty() && v["say"].as_str().unwrap().starts_with("Kitchen->Sink Light: ") && v["say"].as_str().unwrap().contains("from 0 to 100"), "{v:#}");
        let v = ask("delay -5");
        assert!(v["lines"].as_array().unwrap().is_empty() && v["say"].as_str().unwrap().contains("shorter than 0"), "{v:#}");
        assert_eq!(ask("set counter to -5")["lines"][0]["text"], "Variables->Counter = -5");
        // A conditional without its "if" is offered, and marked as not meant for sure.
        let v = ask("volume 30");
        assert!(v["lines"].as_array().unwrap().iter().all(|l| l["kind"] != "if" || l["guessed"] == true), "{v:#}");
    }
    /// "after five minutes" is a timer: how long, its name and what it does then are known already.
    #[test]
    fn a_later_action_fills_in_its_timer() {
        let p = house(0);
        let t = &here(&p, "turn off sink light after 5 minutes", 5, None)["timer"];
        assert_eq!((&t["ms"], &t["name"], &t["action"]["key"]), (&json!(300_000), &json!("Kitchen Sink Light Off"), &json!("cmd:OFF")), "{t}");
        let t = &here(&p, "do something after 10 seconds", 5, None)["timer"];
        assert_eq!((&t["ms"], &t["action"]), (&json!(10_000), &Value::Null));
    }
    /// What a dealer typed by mistake, or not to the end, never becomes a line by Enter.
    #[test]
    fn loose_words_are_no_line() {
        let mut p = house(0);
        let mut vars = (*p.vars).clone();
        for (d, id, name, ty) in [(10, 1200, "EQ_TONE_LOWER_LIMIT", 2), (11, 1201, "EQ_LOUDNESS_ON", 4), (10, 1202, "CURRENT_VOLUME", 2)] { vars.push(crate::sample::var(d, id, name, ty, false)) }
        let agents = Arc::get_mut(&mut p.agents).unwrap();
        agents.scenes.extend([(4, "Movie Night".into()), (6, "Late Show".into())]);
        agents.macros.push((9, "Late Show".into()));
        p.names = crate::model::Names::new(&p.items, &vars, &p.agents.scenes);
        p.vars = Arc::new(vars);
        let kitchen = p.items.all().iter().find(|n| n.item_type == 8 && n.name == "Kitchen").unwrap().id;
        let near = Around { room: Some(kitchen), used: vec![] };
        let ask = |t: &str| here(&p, t, 5, Some(&near));
        let taken = |t: &str| { let v = ask(t); let l = &v["lines"][0]; if v["several"] == true || l["guessed"] != false { None } else { Some(l["text"].as_str().unwrap().to_string()) } };
        for t in ["ton sink light", "30", "e", "turn on", "all off", "off", "if 30", "if on", "play", "set", "d", "sto", "sink light", "away", "loudness", "if loudness is on", "set volume to 25"] { assert_eq!(taken(t), None, "{t}: {:#}", ask(t)) }
        for t in ["30", "turn on", "e"] { assert!(lines_empty(&ask(t)), "{t}: {:#}", ask(t)) }
        assert!(ask("30")["say"].as_str().unwrap().contains("Say what 30 is for"));
        assert!(ask("turn on")["say"].as_str().unwrap().starts_with("Say which one"));
        // Said to the end, the same words are a line.
        for (t, line) in [("turn on sink light", "Turn on the Kitchen->Sink Light"), ("if hall eq loudness on", "If Hall->EQ_LOUDNESS_ON is True"), ("if away", "If Variables->Away is True"), ("movie night", "Activate Lighting Scene \"Movie Night\""),
            ("if sink light is not on", "If Kitchen->Sink Light is off"), ("if sink light isn't off", "If Kitchen->Sink Light is on"), ("sink light 40%", "Set the Kitchen->Sink Light brightness to 40%")] { assert_eq!(taken(t).as_deref(), Some(line), "{t}: {:#}", ask(t)) }
        // Two things of one name: nobody but the user knows which.
        assert_eq!(ask("late show")["several"], true, "{:#}", ask("late show"));
        assert_eq!((&ask("activate late show")["several"], &ask("activate late show")["lines"][0]["action"]["key"]), (&json!(false), &json!("scene.ACTIVATE_SCENE")), "{:#}", ask("activate late show"));
        // Beside what was meant stands no variable that only has a word of it.
        assert!(ask("if sink light is on")["lines"].as_array().unwrap().iter().all(|l| l["action"]["variable"].is_null()), "{:#}", ask("if sink light is on"));
    }
    /// A word that is only a part of a name, a time without what lasts so long, or a verb alone is no line either.
    #[test]
    fn half_a_sentence_is_no_line() {
        let p = house(0);
        let kitchen = p.items.all().iter().find(|n| n.item_type == 8 && n.name == "Kitchen").unwrap().id;
        let near = Around { room: Some(kitchen), used: vec![] };
        let ask = |t: &str| here(&p, t, 5, Some(&near));
        for t in ["5 minutes", "5 min", "10 s", "execute", "run", "activate", "reset"] { assert!(lines_empty(&ask(t)) && !ask(t)["say"].as_str().unwrap_or("").is_empty(), "{t}: {:#}", ask(t)) }
        assert_eq!(ask("5 minutes")["say"], "Say what should last 5 minutes, for example \"delay 5 minutes\".");
        for t in ["kitchen", "sink", "front door", "if sink light", "if front door"] { let v = ask(t); assert!(v["several"] == true || lines_empty(&v) || v["lines"][0]["guessed"] == true, "{t}: {v:#}") }
        for (t, line) in [("delay 5 minutes", "delay 5 minutes"), ("lock", "Lock the Hall->Front Door"), ("kitchen off", "Turn off Kitchen"), ("goodnight", "Execute Macro 'Goodnight'"), ("evening scene", "Activate Lighting Scene \"Evening\"")] { let v = ask(t); assert!(v["several"] == false && v["lines"][0]["guessed"] == false && v["lines"][0]["text"] == line, "{t}: {v:#}") }
    }
    /// "kitchen lights" with several lights in the kitchen: which one, only the user knows. One that is called just so is meant.
    #[test]
    fn several_lights_of_one_room_are_asked_about() {
        let p = crate::sample::devices();
        let lights: Vec<_> = p.items.all().iter().filter(|n| n.item_type == 7 && matches!(crate::proxies::control(&p.decl, n.id).as_str(), "light_v2" | "light")).map(|n| (p.names.room_of(n.id).unwrap(), n.name.clone())).collect();
        let (room, _) = lights.iter().find(|l| lights.iter().filter(|x| x.0 == l.0).count() > 1).unwrap();
        let name = p.names.item_name(*room).unwrap().to_lowercase();
        let near = Around { room: Some(*room), used: vec![] };
        for t in [format!("turn on {name} lamps"), "turn off the lamps".into()] { let v = here(&p, &t, 8, Some(&near)); assert!(v["several"] == true && v["lines"].as_array().unwrap().len() > 1, "{t} {lights:?}: {v:#}") }
    }
    /// "not" turns a variable round as it does a lamp.
    #[test]
    fn not_works_for_variables() {
        let p = house(0);
        for (t, line) in [("if not away", "If Variables->Away is False"), ("if away is not true", "If Variables->Away is False"), ("if away isn't false", "If Variables->Away is True"), ("while not away", "While Variables->Away is False"), ("if not away is true", "If Variables->Away is False"),
            ("if not sink light on", "If Kitchen->Sink Light is off"), ("if sink light is not on", "If Kitchen->Sink Light is off"), ("if not night", "If time is day time"),
            ("if not away and sink light is on", "If Variables->Away is False and Kitchen->Sink Light is on")] {
            let v = here(&p, t, 5, Some(&Around::default()));
            assert!(v["lines"][0]["text"] == line && v["lines"][0]["guessed"] == false && v["text"] == t, "{t}: {v:#}");
        }
        assert_eq!(here(&p, "and not away", 5, None)["lines"][0]["join"], "and");
        for t in ["if not counter", "if not purple"] { let v = here(&p, t, 5, None); assert!(lines_empty(&v) || v["lines"][0]["guessed"] == true, "{t}: {v:#}") }
    }
    /// Several conditions in one line are one If.
    #[tokio::test]
    async fn several_conditions_in_one_line() {
        let p = house(0);
        let v = here(&p, "if kitchen lights are on and hall lights are off", 5, None);
        assert_eq!(v["lines"][0]["text"], "If Kitchen->Lights is on and Hall->Lights is off", "{v:#}");
        assert_eq!(v["lines"].as_array().unwrap().len(), 1);
        let v = here(&p, "while night and front door is locked or counter > 5", 5, None);
        assert_eq!(v["lines"][0]["text"], "While time is night time and Hall->Front Door is locked or Variables->Counter is above 5", "{v:#}");
        assert_eq!(v["lines"][0]["kind"], "while");
        // One that is not clear leaves the whole line out.
        assert!(here(&p, "if kitchen lights are on and purple", 5, None)["lines"].as_array().unwrap().iter().all(|l| l["condition"].is_null()));
        // "and" inside one condition stays there.
        assert_eq!(here(&p, "if time between 18:00 and 20:00", 5, None)["lines"][0]["condition"], Value::Null);
    }
    /// Leaving out early what cannot be meant finds the same lines, in the same order.
    /// "set" says what to do; it is not the name of everything that begins with it.
    #[test]
    fn a_word_that_says_what_to_do_names_nothing() {
        let mut p = house(0);
        let mut vars = (*p.vars).clone();
        vars.push(crate::sample::var(50, 1100, "HUMIDIFY_SETPOINT", 2, false));
        p.names = crate::model::Names::new(&p.items, &vars, &p.agents.scenes);
        p.vars = Arc::new(vars);
        let texts = |typed: &str| suggest(&p, typed, 8).iter().map(|g| g["text"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert!(!texts("set front door to 21").iter().any(|t| t.contains("SETPOINT")), "{:?}", texts("set front door to 21"));
        // Named by its own word it is still found.
        assert_eq!(texts("set humidify setpoint to 21")[0], "Hall->Front Door->HUMIDIFY_SETPOINT = 21");
        assert_eq!(texts("set away true")[0], "Variables->Away = True");
    }
    /// What cannot be one line says what to do instead, and an exact name comes first.
    #[test]
    fn what_is_no_line_says_what_to_do() {
        let p = house(0);
        let say = |p: &Proj, t: &str| { let v = here(p, t, 5, None); assert!(lines_empty(&v), "{t}: {v}"); (v["say"].as_str().unwrap_or("").to_string(), v["go"].as_str().unwrap_or("").to_string()) };
        let (s, go) = say(&p, "turn off hall lights after 5 minutes");
        assert!(s.contains("Use a timer") && go == "timer", "{s}");
        let (s, go) = say(&p, "start timer pantry five");
        assert!(s == "There is no timer called \"Pantry Five\"." && go == "timer", "{s}");
        assert_eq!(say(&p, "turn off everything").1, "scenes");
        // The offers of the house above are kept, with its lists.
        let mut p = house(0);
        std::sync::Arc::get_mut(&mut p.agents).unwrap().macros.push((77, "Kitchen Bright".into()));
        let v = here(&p, "kitchen bright", 5, None);
        assert_eq!((&v["lines"][0]["action"]["key"], &v["lines"][0]["action"]["values"]["id"], &v["lines"][0]["guessed"]), (&json!("macro.run"), &json!("77"), &json!(false)), "{v:#}");
    }
    /// "open" is not the "Opened" of a variable.
    #[test]
    fn a_doing_word_is_no_value() {
        let mut p = house(0);
        let mut more = p.vars.to_vec();
        let mut v = more.iter().find(|v| v.name == "Counter").unwrap().clone();
        (v.variable_id, v.name) = (901, "Doors Opened".into());
        more.push(v.clone());
        (v.variable_id, v.name) = (902, "OPEN_ZONES".into());
        more.push(v);
        p.names = crate::model::Names::new(&p.items, &more, &[]);
        p.vars = std::sync::Arc::new(more);
        for t in ["open counter", "open kitchen lights"] { let got = suggest(&p, t, 8); assert!(!got.iter().any(|g| g["text"].as_str().unwrap().contains("->Doors Opened") || g["text"].as_str().unwrap().contains("OPEN_ZONES")), "{t}: {got:#?}") }
    }
    #[test]
    fn the_quick_way_finds_the_same() {
        let mut n = 0;
        for p in [house(0), crate::sample::devices(), crate::sample::others()] {
            let mut typed: Vec<String> = ["turn on kitchen lights", "kitchen", "lights off", "set hall lights to 25", "if front door locked", "mute", "watch movie", "if away", "while hall lights on", "purple kitchen lights", "open", "volume 20", "activate dinner"].map(String::from).into();
            let vars = p.vars.iter().filter(|v| !v.hidden).map(|v| (v.device_id, Some(v.variable_id)));
            for (id, var) in p.items.all().iter().map(|n| (n.id, None)).chain(vars) {
                for a in actions_for(&p, id, var).iter().filter(|a| a["disabled"].is_null()) {
                    // Its sentence with the first, the middle and the last of every list.
                    for k in 0..3 {
                        let mut values = json!({});
                        for f in a["fields"].as_array().into_iter().flatten() {
                            let o = f["options"].as_array().filter(|o| !o.is_empty());
                            values[f["name"].as_str().unwrap()] = o.map_or(f["default"].clone(), |o| o[(o.len() - 1) * k / 2]["value"].clone());
                        }
                        if let Ok(b) = build(&p, a["device"].as_i64().unwrap_or(id), var, a["key"].as_str().unwrap(), &values, false) { typed.push(render_display(&b.display, b.device, &p.names)) }
                    }
                }
            }
            let ours = typed.drain(..13).collect::<Vec<_>>();
            typed.sort();
            typed.dedup();
            // All of them were compared once (2 minutes); here every twentieth.
            typed = ours.into_iter().chain(typed.into_iter().step_by(20)).collect();
            n += typed.len();
            for t in typed { assert_eq!(look(&p, &t, 12, true), look(&p, &t, 12, false), "{t}") }
        }
        assert!(n > 100, "{n}");
    }

    /// Whoever types what the program writes gets that line.
    #[test]
    fn a_sentence_of_the_program_finds_its_line() {
        let p = house(0);
        let (mut all, mut lost) = (0, vec![]);
        let vars = p.vars.iter().filter(|v| !v.hidden).map(|v| (v.device_id, Some(v.variable_id)));
        for (id, var) in p.items.all().iter().map(|n| (n.id, None)).chain(vars) {
            for a in actions_for(&p, id, var) {
                if !a["disabled"].is_null() { continue }
                let mut values = json!({});
                for f in a["fields"].as_array().into_iter().flatten() { values[f["name"].as_str().unwrap()] = f["default"].clone() }
                let dev = a["device"].as_i64().unwrap_or(id);
                let Ok(b) = build(&p, dev, var, a["key"].as_str().unwrap(), &values, false) else { continue };
                let line = render_display(&b.display, b.device, &p.names);
                all += 1;
                let got = suggest(&p, &line, 8);
                if !got.iter().any(|g| g["text"] == line.as_str()) { lost.push(format!("{line}   ({}) -> {}", a["key"], got.first().map_or("nothing", |g| g["text"].as_str().unwrap()))) }
            }
        }
        lost.sort();
        lost.dedup();
        assert!(lost.is_empty(), "{} of {all}:\n{}", lost.len(), lost.join("\n"));
    }
}
