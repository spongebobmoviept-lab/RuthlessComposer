//! New rooms, floors and devices on the tab House, without a drawing: what goes into the plan, and what somebody may
//! mean while he types a device into a room.
use crate::blueprint;
use crate::data::{Look, called};
use crate::shelf::{Added, KINDS, Shelf};
use area::{Value, json};

/// Something new for a plan.
#[derive(Debug, Clone, PartialEq)]
pub enum New {
    /// A room on this floor. Without a floor: on the last one there is.
    Room(String, String),
    Floor(String),
    Device(Added),
}
impl New {
    pub fn said(&self) -> String { match self { New::Room(_, n) => format!("room {n}"), New::Floor(n) => format!("floor {n}"), New::Device(a) => format!("device {}", called(&a.room, &a.name)) } }
}
/// What it is called for Undo.
pub fn title(all: &[New]) -> String { match all { [one] => format!("new {}", one.said()), v if v.iter().all(|n| matches!(n, New::Room(..))) => format!("{} new rooms", v.len()), v => format!("{} new things", v.len()) } }

fn same(a: &str, b: &str) -> bool { a.trim().eq_ignore_ascii_case(b.trim()) }
/// Writes it into a plan. False: there was nothing to do.
pub fn change(plan: &mut Value, all: &[New]) -> bool {
    let was = plan.clone();
    for n in all {
        if !plan["floors"].is_array() { plan["floors"] = json!([]) }
        match n {
            New::Device(d) => blueprint::device(plan, usize::MAX, d),
            New::Floor(name) => if let Some(f) = plan["floors"].as_array_mut() && !f.iter().any(|f| same(f["name"].as_str().unwrap_or(""), name)) { f.push(json!({ "name": name.trim(), "rooms": [] })) },
            New::Room(floor, name) => {
                let Some(f) = plan["floors"].as_array_mut() else { continue };
                if f.iter().any(|f| f["rooms"].as_array().into_iter().flatten().any(|r| same(r.as_str().unwrap_or(""), name))) { continue }
                if f.is_empty() { f.push(json!({ "name": if floor.trim().is_empty() { "Main Floor" } else { floor.trim() }, "rooms": [] })) }
                let i = f.iter().position(|f| same(f["name"].as_str().unwrap_or(""), floor)).unwrap_or(f.len() - 1);
                if !f[i]["rooms"].is_array() { f[i]["rooms"] = json!([]) }
                if let Some(r) = f[i]["rooms"].as_array_mut() { r.push(json!(name.trim())) }
            }
        }
    }
    *plan != was
}

/// Several names with commas between them, each once. Refused with the reason when one of them cannot be.
/// `has`: the names there are already.
pub fn names(typed: &str, has: &[&str]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = vec![];
    for n in typed.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        if n.contains(['/', ':']) { return Err("No / or : in a name".into()) }
        if let Some(h) = has.iter().find(|h| same(h, n)) { return Err(format!("{h} is in this plan already.")) }
        if !out.iter().any(|o| same(o, n)) { out.push(n.into()) }
    }
    if out.is_empty() { Err("Type a name first".into()) } else { Ok(out) }
}

/// Something that a few letters may mean: its words in the list, the kind, the driver, and the name it gets.
#[derive(Debug, Clone, PartialEq)]
pub struct Guess { pub text: String, pub side: String, pub kind: usize, pub driver: String, pub name: String }

/// "3 cans" is three of them. "2" alone, or "100 cans", is only what it says.
pub fn times(typed: &str) -> (usize, &str) {
    let t = typed.trim();
    match t.split_once(char::is_whitespace).map(|(n, rest)| (n.trim_end_matches(['x', 'X']).parse::<usize>(), rest.trim())) { Some((Ok(n), rest)) if (2..=20).contains(&n) && !rest.is_empty() => (n, rest), _ => (1, t) }
}
/// The inline "Add a device" field is a comma list, like the Add-a-room field beside it: the items before the last comma
/// (each goes in by its best guess), and the item after it (the one being typed now, that the guesses below are for).
pub fn split(typed: &str) -> (Vec<&str>, &str) {
    match typed.rsplit_once(',') {
        Some((lead, tail)) => (lead.split(',').map(str::trim).filter(|s| !s.is_empty()).collect(), tail.trim()),
        None => (vec![], typed.trim()),
    }
}
/// What somebody may mean who types this into a room: first the drivers this house uses already, then the kinds.
pub fn guesses(shelf: &Shelf, look: &Look, room: &str, typed: &str) -> Vec<Guess> {
    let words: Vec<String> = typed.to_lowercase().split_whitespace().map(str::to_string).collect();
    if words.is_empty() { return vec![] }
    let begins = |hay: &str, w: &str| hay.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|h| h.starts_with(w));
    let (mut used, mut kinds, mut far) = (vec![], vec![], vec![]);
    for (k, kind) in KINDS.iter().enumerate() {
        let own = format!("{} {} {}", kind.word, kind.is, kind.names.join(" "));
        // "dimmer" and "switch" are lights too: of these words the driver has to be one of them.
        let drivers = shelf.drivers(look, k);
        // Two words can also be a driver: "keypad dimmer".
        let every = format!("{own} {} {}", kind.also(), if words.len() > 1 { drivers.iter().map(|d| d.1.as_str()).collect::<Vec<_>>().join(" ") } else { String::new() });
        let other = !words.iter().all(|w| begins(&own, w)) && words.iter().all(|w| begins(&every, w));
        let fits = |what: &str| words.iter().all(|w| begins(what, w));
        let mine = drivers.iter().find(|d| other && !d.0.is_empty() && fits(&d.1)).or(drivers.first());
        // "cans" is one of the names of a light. "Island Pendants" is a light too, and keeps the name somebody typed.
        let name = || {
            let known = kind.names.iter().find(|n| words.iter().all(|w| begins(n, w)));
            let more = words.len() > 1 && words.iter().any(|w| !begins(&own, w));
            match known { None if other => shelf.numbered(look, room, &crate::house::kit_word(typed.trim())), Some(n) => shelf.numbered(look, room, n), None if more => shelf.numbered(look, room, typed.trim()), None => shelf.free_name(look, k, room) }
        };
        let last = words.last().map_or("", String::as_str);
        let is = other || words.iter().all(|w| begins(&own, w)) || begins(&own, last) && last.len() > 2;
        for (file, what, count) in shelf.used(look, k) {
            // The kind is what somebody mostly means. A driver that only has the word in its name comes after it.
            // Who types "dimmer" does not mean a switch.
            if other && !fits(&what) { continue }
            if is || words.iter().all(|w| begins(&format!("{what} {own}"), w)) { if is { &mut used } else { &mut far }.push((count, Guess { text: what, side: kind.word.into(), kind: k, driver: file, name: name() })) }
        }
        if is { kinds.push(Guess { text: kind.word.into(), side: mine.map_or(String::new(), |d| if d.0.is_empty() { "driver later".into() } else { d.1.clone() }), kind: k, driver: mine.map_or(String::new(), |d| d.0.clone()), name: name() }) }
    }
    // What the shelf has no kind for: "receiver" is the one this house has.
    for (file, what, is, count) in shelf.others(look) {
        let all = format!("{is} {what}");
        if !words.iter().all(|w| begins(&all, w)) { continue }
        let name = match &words[..] { [w] => all.split(|c: char| !c.is_alphanumeric()).find(|h| h.to_lowercase().starts_with(w.as_str())).map_or(typed.trim().into(), crate::house::kit_word), _ => typed.trim().to_string() };
        used.push((count, Guess { text: what, side: "in this house".into(), kind: KINDS.len() - 1, driver: file, name: shelf.numbered(look, room, &name) }));
    }
    used.sort_by_key(|u| std::cmp::Reverse(u.0));
    let mut all: Vec<Guess> = used.into_iter().map(|u| u.1).collect();
    // A kind whose usual driver is in the list above already says nothing new.
    kinds.retain(|g| !all.iter().any(|a| a.kind == g.kind && a.driver == g.driver));
    all.extend(kinds);
    far.sort_by_key(|u| std::cmp::Reverse(u.0));
    all.extend(far.into_iter().map(|u| u.1));
    all.retain(|g| !g.name.is_empty());
    all.truncate(8);
    // Nobody knows it: it goes in by its name, and its driver is chosen later.
    let name = typed.trim();
    if !name.contains(['/', ':']) { all.push(Guess { text: format!("\"{name}\""), side: "driver later".into(), kind: KINDS.len() - 1, driver: String::new(), name: shelf.numbered(look, room, name) }) }
    all
}

/// The devices the inline field makes. `lead`: the comma items before the cursor, each by its best guess. `tail`: the
/// chosen guess for the item under the cursor and how many of it (None when that item is empty). Each one is remembered
/// as it is made, so the next of the same name gets the next number.
pub fn commit(shelf: &mut Shelf, look: &Look, room: &str, lead: &[&str], tail: Option<(&Guess, usize)>) -> Vec<New> {
    let mut out = vec![];
    for seg in lead {
        let (count, what) = times(seg);
        if let Some(g) = guesses(shelf, look, room, what).into_iter().next() { one(shelf, look, room, &g, count, &mut out) }
    }
    if let Some((g, count)) = tail { one(shelf, look, room, g, count, &mut out) }
    out
}
fn one(shelf: &mut Shelf, look: &Look, room: &str, g: &Guess, count: usize, out: &mut Vec<New>) {
    for _ in 0..count {
        let g = Guess { name: shelf.numbered(look, room, &g.name), ..g.clone() };
        out.push(New::Device(shelf.quick(look, room, &g)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn look() -> Look {
        serde_json::from_value(json!({ "floors": [{ "name": "Main Floor", "rooms": [{ "name": "Kitchen", "devices": [{ "name": "Cans", "full": "Kitchen/Cans", "room": "Kitchen", "driver": "dim.c4z", "what": "Wall Dimmer", "icon": "light" }] }, { "name": "Den" }] }] })).unwrap()
    }
    #[test]
    fn a_few_letters_are_enough() {
        let (s, l) = (Shelf::default(), look());
        let first = |room: &str, t: &str| { let g = guesses(&s, &l, room, t).remove(0); (g.kind, g.driver, g.name) };
        assert_eq!(first("Den", "cans"), (0, "dim.c4z".into(), "Cans".into()));
        assert_eq!(first("Kitchen", "cans"), (0, "dim.c4z".into(), "Cans 2".into()));
        assert_eq!(first("Kitchen", "Island Pendants"), (0, "dim.c4z".into(), "Island Pendants".into()));
        assert_eq!(KINDS[first("Den", "key").0].is, "keypad");
        assert_eq!(first("Den", "Wine Cooler"), (KINDS.len() - 1, String::new(), "Wine Cooler".into()));
        // A garage door with a driver called "tv" is no TV.
        let mut odd = look();
        odd.floors[0].rooms[0].devices[0].icon = "garage".into();
        odd.floors[0].rooms[0].devices[0].what = "some_tv.c4z".into();
        assert_eq!(KINDS[guesses(&s, &odd, "Den", "tv").remove(0).kind].is, "tv");
        assert!(guesses(&s, &l, "Den", "  ").is_empty());
        // The words of a dealer: this house has a dimmer already, and no switch.
        assert_eq!(first("Den", "dimmer"), (0, "dim.c4z".into(), "Dimmer".into()));
        assert_eq!(first("Den", "switch"), (0, "control4_lux_switch.c4z".into(), "Switch".into()));
        let new = |t: &str| { let g = guesses(&s, &Look::default(), "Den", t).remove(0); (KINDS[g.kind].is, g.side, g.driver) };
        assert_eq!(new("dimmer"), ("light", "Lux Universal Dimmer".into(), "control4_lux_universal_dimmer.c4z".into()));
        assert_eq!(new("switch"), ("light", "Lux Switch".into(), "control4_lux_switch.c4z".into()));
        assert_eq!(new("keypad").0, "keypad");
        assert_eq!(new("keypad dimmer").2, "control4_lux_keypad_dimmer_switch.c4z");
        assert_eq!(new("television"), ("tv", "driver later".into(), String::new()));
    }
    #[test]
    fn what_this_house_uses_comes_first_for_everything() {
        let d = |name: &str, icon: &str, what: &str, module: bool| json!({ "name": name, "full": format!("Kitchen/{name}"), "room": "Kitchen", "driver": format!("{icon}_x.c4z"), "what": what, "icon": icon, "module": module });
        let l: Look = serde_json::from_value(json!({ "floors": [{ "name": "Main Floor", "rooms": [{ "name": "Den" }, { "name": "Kitchen", "devices": [d("TV", "tv", "Big Screen", true), d("Keypad", "keypad", "Wall Keypad", true), d("Thermostat", "thermostat", "Climate Control", true), d("House Receiver", "receiver", "AVR 900", true), d("Rack Dimmer", "light", "Eight Channels", true)] }] }] })).unwrap();
        let s = Shelf::default();
        let first = |t: &str| { let g = guesses(&s, &l, "Den", t).remove(0); (g.driver, g.name) };
        for (t, file, name) in [("tv", "tv_x.c4z", "TV"), ("keyp", "keypad_x.c4z", "Keypad"), ("thermostat", "thermostat_x.c4z", "Thermostat"), ("receiver", "receiver_x.c4z", "Receiver"), ("rec", "receiver_x.c4z", "Receiver")] { assert_eq!(first(t), (file.into(), name.into()), "{t}") }
        // What feeds lights is no light.
        assert!(guesses(&s, &l, "Den", "light").iter().all(|g| g.driver != "light_x.c4z"));
    }
    #[test]
    fn several_at_once() {
        for (t, want) in [("3 cans", (3, "cans")), ("4x wall sconces", (4, "wall sconces")), ("cans", (1, "cans")), ("3", (1, "3")), ("1 can", (1, "1 can")), ("100 cans", (1, "100 cans"))] { assert_eq!(times(t), want, "{t}") }
    }
    #[test]
    fn a_comma_list_makes_several_devices() {
        // The field splits on commas, like the Add-a-room field beside it.
        assert_eq!(split("cans, 3 lamps, keypad"), (vec!["cans", "3 lamps"], "keypad"));
        assert_eq!(split("cans"), (vec![], "cans"));
        assert_eq!(split("cans, "), (vec!["cans"], ""));
        assert_eq!(split("  "), (vec![], ""));
        // The very example of the placeholder makes three kinds, not one device named after the whole line.
        let (mut s, l) = (Shelf::default(), look());
        let (lead, tail) = split("cans, 3 lamps, keypad");
        let g = guesses(&s, &l, "Den", times(tail).1).remove(0);
        let news = commit(&mut s, &l, "Den", &lead, Some((&g, times(tail).0)));
        let said: Vec<(String, &str)> = news.iter().map(|n| match n { New::Device(a) => (a.name.clone(), a.is.as_str()), _ => unreachable!() }).collect();
        assert_eq!(said, [("Cans".into(), "light"), ("Lamps".into(), "light"), ("Lamps 2".into(), "light"), ("Lamps 3".into(), "light"), ("Keypad".into(), "keypad")]);
        // A single item (no comma) still makes exactly one, by the guess that is chosen.
        let (lead, tail) = split("cans");
        let g = guesses(&s, &l, "Den", tail).remove(0);
        assert_eq!(commit(&mut Shelf::default(), &l, "Den", &lead, Some((&g, 1))).len(), 1);
    }
    #[test]
    fn rooms_floors_and_devices_go_in() {
        let mut p = json!({ "house": "H" });
        assert!(change(&mut p, &[New::Room(String::new(), "Kitchen".into())]));
        assert!(change(&mut p, &[New::Floor("Upstairs".into()), New::Room("Upstairs".into(), "Guest Bath".into()), New::Room("Main Floor".into(), " Den ".into())]));
        assert_eq!(p["floors"], json!([{ "name": "Main Floor", "rooms": ["Kitchen", "Den"] }, { "name": "Upstairs", "rooms": ["Guest Bath"] }]));
        assert!(!change(&mut p, &[New::Room("Upstairs".into(), "kitchen".into())]), "there is one already");
        let d = |blueprints: Value| { let mut p = p.clone(); if !blueprints.is_null() { p["blueprints"] = blueprints } assert!(change(&mut p, &[New::Device(Added { name: "Fan".into(), room: "Den".into(), is: "fan".into(), driver: "fan.c4z".into(), ..Default::default() })])); p };
        assert_eq!(d(Value::Null)["devices"], json!([{ "name": "Fan", "room": "Den", "driver": "fan.c4z" }]));
        // The drawings are left alone.
        let sheets = json!([{ "name": "A", "file": "a.pdf" }, { "name": "B", "file": "a.pdf", "page": 2 }]);
        assert_eq!(d(sheets.clone())["blueprints"], sheets);
        assert_eq!(names("Bath, Hall ,bath", &["Den"]).unwrap(), ["Bath", "Hall"]);
        assert_eq!(names("Bath, den", &["Den"]).unwrap_err(), "Den is in this plan already.");
        assert!(names(" , ", &[]).is_err() && names("A/B", &[]).is_err());
    }
}
