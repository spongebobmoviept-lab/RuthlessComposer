//! The fields an entry of a plan can have. A misspelled one would be left out without a sound: a schedule with "day" in place of
//! "days" would run every day. It is named, and never refused: a plan that is kept today stays as good as it is.

use crate::writer::{list, or, pairs, st};
use c4_ctx::Value;

type Kind = (&'static str, &'static str, &'static [&'static str]);
/// Where the entries stand in a plan, what one of them is called, and what it can have. A `note` can stand anywhere.
const KNOWN: [Kind; 14] = [
    ("devices", "Device", &["name", "room", "driver", "key", "address", "settings", "properties", "more parts", "part names", "kind", "maker", "model", "watts", "ports", "outlets", "poe", "labels"]),
    ("cables", "Cable", &["from", "to", "kind", "key", "label"]),
    ("scenes", "Scene", &["name", "seconds", "lights", "light seconds", "then", "in words"]),
    ("variables", "Variable", &["name", "kind", "value"]),
    ("schedules", "Schedule", &["name", "at", "minutes", "days", "do"]),
    ("scripts", "Script", &["when", "do", "room"]),
    ("timers", "Timer", &["name", "hours", "minutes", "seconds", "repeats", "do"]),
    ("macros", "Macro", &["name", "do"]),
    ("messages", "Message", &["name", "to", "subject", "text", "about", "level"]),
    ("announcements", "Announcement", &["name", "says", "sound", "picture", "rooms", "screens", "speakers", "stays", "hours", "minutes", "seconds", "ok button", "shows after", "sound after", "sound ends after", "priority", "target time", "play after", "not after"]),
    ("button screens", "Button screen", &["name", "room", "buttons"]),
    ("wake ups", "Wake-up", &["room", "at", "days", "minutes", "lights", "shades", "sleep after", "on"]),
    ("media scenes", "Media scene", &["name", "rooms"]),
    ("agents", "Agent", &["name", "driver"]),
];
const KEY: &[&str] = &["name", "number", "size", "engraving", "toggle", "on", "off", "scene", "scene off", "scene toggle", "do", "when", "on color", "off color", "in words", "shares place"];
const BUTTON: &[&str] = &["name", "place", "do"];

/// Every field that nobody knows, with the entry it is in.
pub fn unknown(plan: &Value) -> Vec<String> {
    let mut out = vec![];
    for (part, one, known) in KNOWN {
        for (n, e) in list(&plan[part]).iter().enumerate() {
            let called = match part {
                "devices" => format!("{}/{}", st(e, "room"), st(e, "name")),
                "cables" => format!("{} to {}", st(e, "from"), st(e, "to")),
                "wake ups" => st(e, "room"),
                "scripts" => or(e, "note", &format!("number {}", n + 1)),
                _ => or(e, "name", &format!("number {}", n + 1)),
            };
            entry(&mut out, &format!("{one} {called}"), e, known);
            if part == "button screens" { for (k, b) in list(&e["buttons"]).iter().enumerate() { entry(&mut out, &format!("{one} {called}, button {}", or(b, "name", &(k + 1).to_string())), b, BUTTON) } }
        }
    }
    for (pad, keys) in pairs(&plan["keypads"]) {
        for (k, b) in list(keys).iter().enumerate() { entry(&mut out, &format!("{pad}, key {}", or(b, "name", &(k + 1).to_string())), b, KEY) }
    }
    out
}
fn entry(out: &mut Vec<String>, of: &str, e: &Value, known: &[&str]) {
    for (k, _) in pairs(e).filter(|(k, _)| *k != "note" && !known.contains(&k.as_str())) {
        // What was meant, when it is close: one or two letters, or a word that is written in another way.
        let near = known.iter().map(|w| (far(&k.to_lowercase().replace(['_', '-'], " "), w), *w)).min().filter(|(d, w)| *d <= 1 + usize::from(w.len() > 5));
        let hint = near.map_or_else(|| format!("It can have {}", known.join(", ")), |(_, w)| format!("Did you mean \"{w}\"?"));
        out.push(format!("{of}: \"{k}\" is not known and does nothing. {hint}"));
    }
}
/// How many letters have to change to make one word of the other.
fn far(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut last = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() { let now = row[j + 1]; row[j + 1] = (last + usize::from(x != *y)).min(now + 1).min(row[j] + 1); last = now }
    }
    row[b.len()]
}
