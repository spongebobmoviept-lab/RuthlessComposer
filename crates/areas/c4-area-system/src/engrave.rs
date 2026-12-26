//! What is engraved on the lights and keypads of a house: every text at once, many of them changed
//! with one op, and the project's own style and colours for devices that are in it already (what
//! Composer calls "Apply To...").
//!
//! A text as people write it here has its second line behind ` | ` and an icon as `[icon 12]`. The
//! controller keeps a line break and `<icon>12</icon>`.

use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};

use crate::detail::not_found;
use crate::model::{self, Defs};
use crate::setup::{self, On};

/// What makes the style of an engraved device, with the project's own choice for it: for all, and
/// for Lux devices, which have sizes and finishes of their own.
const STYLE: [(&str, &str, &str); 3] = [
    ("FINISH", "keycap_finish", "lux_keycap_finish"),
    ("TEXT_SIZE", "text_size", "lux_text_size"),
    ("ENGRAVING_ALIGNMENT", "text_alignment", "lux_text_alignment"),
];
/// The colours the project gives to new devices.
const COLORS: [&str; 7] = ["top_on", "top_off", "bottom_on", "bottom_off", "toggle_on", "toggle_off", "backlight"];
/// How many devices are asked for in one call.
const MANY: usize = 40;

/// What there is room for: one icon on the half buttons Up and Down (Lux only, the others come with
/// arrows), one line on a button of one position, two on larger ones and on a paddle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Takes {
    Icon,
    Line,
    Lines,
}
/// The two halves of a rocker. Composer knows them by these names; the lower one is never engraved.
pub(crate) const ROCKER: [&str; 2] = ["Rocker Top Button", "Rocker Bottom Button"];
impl Takes {
    pub(crate) fn of(name: &str, slots: i64, lux: bool) -> Option<Takes> {
        match slots {
            _ if name == ROCKER[1] => None,
            0 => lux.then_some(Takes::Icon),
            1 => Some(Takes::Line),
            _ => Some(Takes::Lines),
        }
    }
    pub(crate) fn word(self) -> &'static str {
        match self {
            Takes::Icon => "icon",
            Takes::Line => "line",
            Takes::Lines => "lines",
        }
    }
    fn named(word: &str) -> Takes {
        match word {
            "icon" => Takes::Icon,
            "line" => Takes::Line,
            _ => Takes::Lines,
        }
    }
}
/// The characters that can be engraved, asked one by one of Composer's own library (4.3.0): the
/// letters of its font, without `<` and `>`. Chinese has a second font there; only two of its
/// characters were tried, and that Japanese and Korean go the same way is assumed.
const LETTERS: &[(u32, u32)] = &[
    (0x20, 0x3b), (0x3d, 0x3d), (0x3f, 0x7e), (0xa0, 0xa3), (0xa5, 0xa5), (0xa7, 0xab), (0xae, 0x107), (0x10a, 0x11b), (0x11e, 0x123), (0x126, 0x127),
    (0x12a, 0x131), (0x136, 0x137), (0x139, 0x148), (0x14c, 0x15b), (0x15e, 0x165), (0x16a, 0x17e), (0x18f, 0x18f), (0x192, 0x192), (0x1fa, 0x1ff),
    (0x218, 0x21b), (0x384, 0x38a), (0x38c, 0x38c), (0x38e, 0x3a1), (0x3a3, 0x3ce), (0x400, 0x45f), (0x462, 0x463), (0x472, 0x475), (0x490, 0x493),
    (0x496, 0x49d), (0x4a0, 0x4a5), (0x4aa, 0x4ab), (0x4ae, 0x4b3), (0x4b6, 0x4bb), (0x4c0, 0x4c2), (0x4cf, 0x4d9), (0x4dc, 0x4df), (0x4e2, 0x4e9),
    (0x4ee, 0x4f5), (0x4f8, 0x4f9), (0x2013, 0x2014), (0x2018, 0x201a), (0x201c, 0x201e), (0x2020, 0x2022), (0x2026, 0x2026), (0x2030, 0x2030),
    (0x2039, 0x203a), (0x2044, 0x2044), (0x2070, 0x2070), (0x2074, 0x2079), (0x2080, 0x2089), (0x20a1, 0x20a1), (0x20a6, 0x20a6), (0x20a8, 0x20aa), (0x20ac, 0x20ac), (0x20b1, 0x20b1), (0x20b4, 0x20b4), (0x2116, 0x2117), (0x2120, 0x2120), (0x2122, 0x2122), (0x2126, 0x2126), (0x3000, 0x30ff), (0x3400, 0x9fff), (0xac00, 0xd7a3), (0xff00, 0xffef),
];
/// How wide the letters from the space to `~` are, in hundredths of the size of the text.
const WIDE: [u16; 95] = [
    30, 27, 44, 70, 64, 83, 70, 24, 43, 43, 43, 62, 24, 41, 24, 51, 72, 36, 60, 61, 67, 61, 65, 60, 63, 65, 25, 26, 62, 62, 62, 54, 98, 79, 72, 74, 78, 67, 66, 78, 76, 29, 55, 72, 62, 87, 79, 85, 67,
    85, 72, 64, 64, 76, 75, 111, 72, 72, 69, 44, 51, 44, 50, 60, 50, 58, 66, 57, 66, 59, 37, 66, 62, 26, 26, 57, 26, 95, 62, 65, 66, 66, 40, 50, 40, 62, 59, 86, 57, 59, 56, 48, 30, 48, 47,
];
/// From here on a text of that size may be cut by Composer, measured on its own library with some
/// thousand texts: the shortest one that did not fit. A few up to 5% longer still fit. The two oldest
/// sizes, "Standard" and "Large", use a font that was not there to measure.
const ROOM: [(&str, u16); 4] = [("2", 762), ("3", 720), ("4", 796), ("5", 692)];

/// A piece of a line: a letter, or the number of an icon.
enum Piece {
    Letter(char),
    Icon(u32),
}
/// Both ways to write an icon are understood.
fn pieces(line: &str) -> Vec<Piece> {
    let (mut out, mut rest) = (Vec::new(), line);
    while let Some(c) = rest.chars().next() {
        let icon = [("<icon>", "</icon>"), ("[icon ", "]")].iter().find_map(|(a, b)| {
            let (number, after) = rest.strip_prefix(a)?.split_once(b)?;
            Some((number.trim().parse::<u32>().ok()?, after))
        });
        match icon {
            Some((n, after)) => {
                out.push(Piece::Icon(n));
                rest = after;
            }
            None => {
                out.push(Piece::Letter(c));
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}
fn lines(text: &str) -> Vec<String> {
    let mut all: Vec<String> = text.replace(" | ", "\n").split('\n').map(|l| l.trim().to_string()).collect();
    all.retain(|l| !l.is_empty());
    all
}
/// The stored text of an engraving: what stands in the element, with its icons.
pub(crate) fn raw(e: &Element) -> String {
    let inside: String = e.children.iter().map(|c| format!("{}{}", c.to_xml(), c.tail)).collect();
    format!("{}{inside}", e.text).replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").trim().to_string()
}
/// A stored text the way people write it here.
pub(crate) fn human(stored: &str) -> String {
    let one = |l: String| pieces(&l).iter().map(|p| match p { Piece::Letter(c) => c.to_string(), Piece::Icon(n) => format!("[icon {n}]") }).collect::<String>();
    lines(stored).into_iter().map(one).collect::<Vec<_>>().join(" | ")
}
/// A text as the controller keeps it, or why it cannot be engraved there. The rules are Composer's.
pub(crate) fn clean(text: &str, takes: Takes) -> Result<String, String> {
    let all = lines(text);
    if all.len() > 2 {
        return Err("Two lines are the most that can be engraved.".into());
    }
    let mut out = Vec::new();
    for l in &all {
        let line = pieces(l);
        if let Some(c) = line.iter().find_map(|p| if let Piece::Letter(c) = p { (!LETTERS.iter().any(|r| (r.0..=r.1).contains(&(*c as u32)))).then_some(*c) } else { None }) {
            return Err(format!("\"{c}\" cannot be engraved."));
        }
        let icons = line.iter().filter(|p| matches!(p, Piece::Icon(_))).count();
        if takes == Takes::Icon && (icons != 1 || line.len() != 1 || all.len() > 1) {
            return Err("Up and Down take one icon and no text, like [icon 109] and [icon 110].".into());
        }
        if all.len() == 2 && icons > 0 {
            return Err("With an icon there is room for one line only.".into());
        }
        out.push(line.iter().map(|p| match p { Piece::Letter(c) => c.to_string(), Piece::Icon(n) => format!("<icon>{n}</icon>") }).collect::<String>());
    }
    if takes == Takes::Line && out.len() == 2 {
        return Err("A button of one position has room for one line only.".into());
    }
    Ok(out.join("\n"))
}
/// Whether the way people write it here holds everything that is stored. Anything else is only shown.
pub(crate) fn holds(stored: &str) -> bool {
    let takes = if stored.starts_with("<icon>") { Takes::Lines } else { Takes::Icon };
    [takes, Takes::Lines].iter().any(|t| clean(&human(stored), *t).is_ok_and(|c| c == stored))
}
/// What is wrong with a text on a plate: something Composer would not take, or that it is probably too
/// long. `size` is the value of the text size, `takes` as `engraving` and `item` give it.
pub fn engraving_problem(text: &str, size: &str, takes: &str) -> Option<String> {
    let stored = match clean(text, Takes::named(takes)) {
        Ok(s) => s,
        Err(why) => return Some(why),
    };
    let room = ROOM.iter().find(|r| r.0 == size)?.1;
    // An icon takes a fifth of a key, on Lux almost a third.
    let icon = if matches!(size, "4" | "5") { room * 31 / 100 } else { room / 5 };
    let wide = |c: char| match c {
        ' '..='~' => WIDE[c as usize - 0x20],
        'À'..='Å' => 79,
        'È'..='Ë' => 67,
        'Ì'..='Ï' => 29,
        'Ò'..='Ö' => 85,
        'Ù'..='Ü' => 76,
        'à'..='å' => 58,
        'è'..='ë' => 59,
        'ì'..='ï' => 26,
        'ù'..='ü' => 62,
        '\u{2e80}'.. => 100,
        _ => 65,
    };
    let long = lines(&stored).iter().any(|l| pieces(l).iter().map(|p| match p { Piece::Letter(c) => wide(*c), Piece::Icon(_) => icon }).sum::<u16>() >= room);
    long.then(|| "Probably too long for the key.".into())
}

/// The value of a setting that can be written, by its name alone: every kind of device keeps it on a
/// page of its own.
fn setting(rows: &[Value], tag: &str) -> Option<Value> {
    rows.iter().find(|r| r["kind"] != "read" && r["key"].as_str().and_then(|k| k.split_once('.')).is_some_and(|k| k.1 == tag)).map(|r| r["value"].clone())
}
/// What one part has engraved, from its fresh item and, for the first part, that of the device behind
/// it, where a dimmer keeps its style. `None`: nothing on it can be engraved.
fn engraved(item: &Element, driver: Option<&Element>) -> Option<Value> {
    let rows = rows(item, driver);
    let mut texts: Vec<Value> = setting(&rows, "ENGRAVING").into_iter().map(|v| json!({ "button": null, "name": "", "text": v, "plain": true, "takes": Takes::Lines.word() })).collect();
    for b in setup::buttons(item, None).iter().filter(|b| !b["engraving"].is_null()) {
        texts.push(json!({ "button": b["button"], "name": b["name"], "text": b["engraving"], "plain": b["engraving_plain"], "takes": b["engraving_takes"] }));
    }
    let size = setting(&rows, "TEXT_SIZE").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    for t in &mut texts {
        if let Some(why) = engraving_problem(t["text"].as_str().unwrap_or(""), &size, t["takes"].as_str().unwrap_or("")) {
            t["problem"] = json!(why);
        }
    }
    let style: serde_json::Map<String, Value> = STYLE.iter().filter_map(|(tag, ..)| Some((tag.to_string(), setting(&rows, tag)?))).collect();
    (!texts.is_empty() || !style.is_empty()).then(|| json!({ "texts": texts, "style": style, "lux": lux(item) }))
}
fn lux(item: &Element) -> bool {
    model::state_of(item).is_some_and(|s| s.find_text("capabilities/gen4_luxury").is_some_and(|v| v.trim().eq_ignore_ascii_case("true")))
}
/// The name of a part as it stands in the tree: that of its row, and its own when it has another.
fn name(items: &Items, id: i64) -> String {
    let Some(n) = items.by_id(id) else { return String::new() };
    let row = model::shown(model::resolve(items, n).device);
    if row.id == n.id || row.name == n.name { row.name.clone() } else { format!("{} - {}", row.name, n.name) }
}

/// Every part with room for an engraving in the order of the tree, for the whole house or for what is
/// under one location: with the device behind it when it is the first part of that.
fn parts(items: &Items, defs: &Defs, at: Option<i64>) -> AreaResult<Vec<(i64, Option<i64>)>> {
    if let Some(id) = at.filter(|id| items.by_id(*id).is_none()) {
        return Err(not_found(id));
    }
    Ok(items
        .all()
        .into_iter()
        .filter(|n| matches!(n.item_type, t::PROXY | t::DRIVER))
        .filter(|n| ["light", "keypad", "fan"].iter().any(|w| model::proxy_kind(items, defs, n).contains(w)))
        .filter(|n| at.is_none_or(|a| items.path(n.id).iter().any(|p| p.id == a)))
        .filter_map(|n| {
            let r = model::resolve(items, n);
            // The row of a device with parts is its first part.
            let whole = n.item_type == t::DRIVER && !r.proxies.is_empty();
            (!whole).then(|| (n.id, (r.device.id != n.id && model::shown(r.device).id == n.id).then_some(r.device.id)))
        })
        .collect())
}
/// A part as the controller has it now, and the device behind it.
pub(crate) type Now = (i64, Element, Option<Element>);
/// These are asked for: the tree the controller hands out as a whole tells old values.
async fn fresh(ctx: &Ctx, parts: &[(i64, Option<i64>)]) -> AreaResult<Vec<Now>> {
    let mut out = Vec::new();
    for some in parts.chunks(MANY) {
        let ids: Vec<i64> = some.iter().flat_map(|(id, driver)| std::iter::once(*id).chain(*driver)).collect();
        let reply = crate::director(ctx).await?.get_multiple_items(&ids, None).await?.check()?;
        let read = |id: i64| model::item_in(&reply.root, id).map(|i| setup::beside(i.clone(), Vec::new()));
        out.extend(some.iter().filter_map(|(id, driver)| Some((*id, read(*id)?, driver.and_then(read)))));
    }
    Ok(out)
}
pub(crate) async fn read(ctx: &Ctx, items: &Items, defs: &Defs<'_>, at: Option<i64>) -> AreaResult<Vec<Now>> {
    fresh(ctx, &parts(items, defs, at)?).await
}
/// One of the settings that make the style of a part ([`STYLE`]).
pub(crate) fn style(item: &Element, driver: Option<&Element>, tag: &str) -> Option<String> {
    setting(&rows(item, driver), tag).and_then(|v| v.as_str().map(str::to_string))
}
/// The stored text of what the device itself has engraved, not a button of it.
pub(crate) fn own(item: &Element, driver: Option<&Element>) -> Option<String> {
    let text = setting(&rows(item, driver), "ENGRAVING")?;
    let text = text.as_str()?;
    Some(clean(text, Takes::Lines).unwrap_or_else(|_| text.to_string()))
}
fn rows(item: &Element, driver: Option<&Element>) -> Vec<Value> {
    let mut rows = setup::rows(On::Shown, item);
    rows.extend(driver.into_iter().flat_map(|d| setup::rows(On::Driver, d)));
    rows
}

/// `engraving`: every light and keypad with what is engraved on it, in the order of the tree, for
/// the whole house or for what is under one location.
pub async fn engraving(ctx: &Ctx, at: Option<i64>) -> AreaResult {
    let items = crate::items(ctx).await?;
    let defs = Defs::new(&items);
    let parts = parts(&items, &defs, at)?;
    // A keypad without a plate is not in the list; the page says how many there are.
    let mut keypads: std::collections::BTreeSet<i64> = parts.iter().filter_map(|(id, _)| items.by_id(*id)).filter(|n| model::proxy_kind(&items, &defs, n).contains("keypad")).map(|n| model::resolve(&items, n).device.id).collect();
    let mut devices = Vec::new();
    for (id, item, driver) in fresh(ctx, &parts).await? {
        let Some(mut v) = engraved(&item, driver.as_ref()) else { continue };
        let room = items.path(id).iter().rev().find(|p| p.item_type == t::ROOM).map(|p| p.name.clone());
        let row = items.by_id(id).map(|n| model::shown(model::resolve(&items, n).device).id);
        if let Some(n) = items.by_id(id) {
            keypads.remove(&model::resolve(&items, n).device.id);
        }
        (v["id"], v["row"], v["name"], v["room"]) = (json!(id), json!(row), json!(name(&items, id)), json!(room));
        devices.push(v);
    }
    let list = |all: &[(&str, &str)]| all.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>();
    let (own, own_lux) = defaults(&items);
    let colors: serde_json::Map<String, Value> = COLORS.iter().filter_map(|k| Some((k.to_string(), json!(color(&items, k)?)))).collect();
    Ok(json!({
        "devices": devices, "keypads": keypads.len(),
        "choices": { "FINISH": list(setup::FINISH), "TEXT_SIZE": list(setup::TEXT_SIZE), "ENGRAVING_ALIGNMENT": list(setup::ALIGNMENT) },
        "defaults": own, "lux_defaults": own_lux, "colors": colors,
    }))
}

/// The style the project gives to new devices: for all, and for Lux.
fn defaults(items: &Items) -> (Value, Value) {
    let get = |k: &str| project(items, k).map_or(Value::Null, Value::String);
    let (mut a, mut b) = (json!({}), json!({}));
    for (tag, own, own_lux) in STYLE {
        (a[tag], b[tag]) = (get(own), get(own_lux));
    }
    (a, b)
}
fn project(items: &Items, field: &str) -> Option<String> {
    let id = items.of_type(t::PROJECT).first()?.id;
    items.element(id)?.child("itemdata")?.child_text(field).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// What was done to several devices: each on its own, so one that cannot does not stop the others.
#[derive(Default)]
struct Done {
    done: Vec<Value>,
    failed: Vec<Value>,
    /// Devices that had nothing to change.
    same: Vec<Value>,
    notes: Vec<Value>,
    undo: Vec<Value>,
}
impl Done {
    fn add(&mut self, id: i64, name: &str, what: Value, r: AreaResult) {
        match r {
            Ok(v) if v["unchanged"] == true => {}
            Ok(v) => {
                self.undo.extend(v["undo"].as_array().into_iter().flatten().cloned());
                self.done.push(json!({ "id": id, "name": name, "what": what }));
            }
            Err(e) => self.failed.push(json!({ "id": id, "name": name, "what": what, "why": e.message })),
        }
    }
    fn count(&self) -> usize {
        self.done.len() + self.failed.len()
    }
    fn answer(mut self) -> AreaResult {
        if let (true, Some(f)) = (self.done.is_empty(), self.failed.first()) {
            return Err(AreaError::conflict(f["why"].as_str().unwrap_or("Nothing was changed.")).with_detail(json!({ "failed": self.failed })));
        }
        self.undo.reverse();
        let mut out = json!({ "done": self.done, "failed": self.failed, "same": self.same, "undo": self.undo });
        if !self.notes.is_empty() {
            out["notes"] = json!(self.notes);
        }
        Ok(out)
    }
}

/// `set_engraving`: the text on devices and buttons, as many as are named. A text that is probably too
/// long is written all the same and named in `notes`.
pub async fn set_engraving(ctx: &Ctx, args: &Args) -> AreaResult {
    let items = crate::items(ctx).await?;
    let list = args.value("texts")?.as_array().cloned().unwrap_or_default();
    let mut todo = Vec::new();
    for one in &list {
        let (Some(id), Some(text)) = (one["id"].as_i64(), one["text"].as_str()) else { return Err(AreaError::bad_request("texts is a list of { id, button?, text }.")) };
        if items.by_id(id).is_none() {
            return Err(not_found(id));
        }
        todo.push((id, one["button"].as_i64(), text.trim()));
    }
    if todo.is_empty() {
        return Err(AreaError::bad_request("Say which texts: [{ id, button, text }]."));
    }
    let mut out = Done::default();
    for (id, button, text) in todo {
        let before = out.count();
        let r = match button {
            Some(b) => Box::pin(setup::set_button(ctx, id, Some("keypad"), b, "engraving", &json!(text))).await,
            None => Box::pin(setup::set(ctx, id, "*.ENGRAVING", &json!(text))).await,
        };
        if let Some(why) = r.as_ref().ok().and_then(|v| v["note"].as_str()) {
            out.notes.push(json!({ "id": id, "name": name(&items, id), "what": button, "why": why }));
        }
        out.add(id, &name(&items, id), json!(button), r);
        if out.count() == before {
            out.same.push(json!({ "id": id, "name": name(&items, id) }));
        }
    }
    out.answer()
}

/// One of the project's own colours, as `#rrggbb`.
pub(crate) fn color(items: &Items, field: &str) -> Option<String> {
    project(items, field).map(|c| format!("#{:0>6}", c.trim_start_matches('#').to_lowercase()))
}

/// `apply_defaults`: give devices that are in the project already what new ones start with: the style
/// of their engraving, and when asked the colours of their LEDs and backlight. Works on the whole
/// device, whichever part of it is named.
pub async fn apply_defaults(ctx: &Ctx, args: &Args) -> AreaResult {
    let ids = args.list_i64("ids")?;
    let what: Vec<String> = match args.get("what") {
        Some(v) => v.as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect(),
        None => vec!["style".into()],
    };
    if ids.is_empty() || what.is_empty() || what.iter().any(|w| !["style", "leds", "backlight"].contains(&w.as_str())) {
        return Err(AreaError::bad_request("ids names the devices; what is a list of: style, leds, backlight."));
    }
    let items = crate::items(ctx).await?;
    let mut devices: Vec<(i64, i64, Vec<i64>)> = Vec::new();
    for id in ids {
        let r = model::resolve(&items, items.by_id(id).ok_or_else(|| not_found(id))?);
        let parts = if r.proxies.is_empty() { vec![r.device.id] } else { r.proxies.iter().map(|p| p.id).collect() };
        if !devices.iter().any(|d| d.0 == r.device.id) {
            devices.push((r.device.id, model::shown(r.device).id, parts));
        }
    }
    let asks = |w: &str| what.iter().any(|x| x == w);
    let mut out = Done::default();
    for (device, row, parts) in devices {
        let n = name(&items, row);
        let before = out.count();
        let driver = if parts[0] == device { None } else { Some(setup::full(ctx, device).await?) };
        for part in parts {
            let item = setup::full(ctx, part).await?;
            // What the device keeps goes with its first part.
            let behind = driver.as_ref().filter(|_| part == row);
            let mut rows = setup::rows(On::Shown, &item);
            rows.extend(behind.into_iter().flat_map(|d| setup::rows(On::Driver, d)));
            for (tag, own, own_lux) in STYLE.iter().filter(|s| asks("style") && setting(&rows, s.0).is_some()) {
                if let Some(v) = project(&items, if lux(&item) { own_lux } else { own }) {
                    out.add(part, &n, json!(tag), Box::pin(setup::set(ctx, part, &format!("*.{tag}"), &json!(v))).await);
                }
            }
            if let Some(c) = color(&items, "backlight").filter(|_| asks("backlight") && setting(&rows, "BACKLIGHT_COLOR").is_some()) {
                out.add(part, &n, json!("BACKLIGHT_COLOR"), Box::pin(setup::set(ctx, part, "*.BACKLIGHT_COLOR", &json!(c))).await);
            }
            for b in setup::buttons(&item, behind).iter().filter(|_| asks("leds")) {
                // A dimmer has a top and a bottom, a switch one button that toggles; all others are scene buttons.
                let (of, button) = (b["of"].as_str().unwrap_or(""), b["button"].as_i64().unwrap_or(-1));
                let which = match (of, button) {
                    ("light" | "rocker", 1) => "bottom",
                    ("light", 2) => "toggle",
                    _ => "top",
                };
                for (field, end) in [("on_color", "on"), ("off_color", "off")] {
                    if let Some(c) = color(&items, &format!("{which}_{end}")).filter(|c| !b[field].is_null() && b["colors_locked"] != true && b[field] != c.as_str()) {
                        out.add(part, &n, json!([button, field]), Box::pin(setup::set_button(ctx, part, Some(of), button, field, &json!(c))).await);
                    }
                }
            }
        }
        if out.count() == before {
            out.same.push(json!({ "id": row, "name": n }));
        }
    }
    out.answer()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_checked_like_composer_does() {
        // What Composer's own library answered to the same questions.
        for (text, takes, stored) in [
            ("Movie", "line", "Movie"), (" Heat |  Cool ", "lines", "Heat\nCool"), ("Heat\nCool", "lines", "Heat\nCool"), ("[icon 5] Hi", "line", "<icon>5</icon> Hi"),
            ("<icon>109</icon>", "icon", "<icon>109</icon>"), ("A|B", "line", "A|B"), ("", "icon", ""), ("Café & Süd", "line", "Café & Süd"), (" | Below", "line", "Below"), ("[icon x]", "line", "[icon x]"),
        ] {
            assert_eq!(clean(text, Takes::named(takes)).as_deref(), Ok(stored), "{text}");
        }
        for (text, takes, why) in [
            ("Heat | Cool", "line", "one line only"), ("A | B | C", "lines", "Two lines"), ("a <3 b", "lines", "\"<\" cannot"), ("On \u{2605}", "line", "cannot be engraved"),
            ("Up", "icon", "one icon and no text"), ("[icon 1][icon 2]", "icon", "one icon"), ("[icon 5] Hi | There", "lines", "With an icon"),
        ] {
            assert!(clean(text, Takes::named(takes)).unwrap_err().contains(why), "{text}");
        }
    }
    #[test]
    fn what_is_stored_comes_back_the_same() {
        for stored in ["Movie", "Heat\nCool", "<icon>5</icon> Hi", "<icon>109</icon>", "A|B", ""] {
            assert!(holds(stored), "{stored}");
            assert_eq!(clean(&human(stored), Takes::Lines).unwrap(), stored);
        }
        // Nothing that this program could only spoil is offered to be changed.
        for stored in ["A | B", "<b>Hi</b>", "x <3", "<icon>5</icon>\nHi"] {
            assert!(!holds(stored), "{stored}");
        }
        let e = Element::parse("<ENGRAVING>Lamp <icon>7</icon> on</ENGRAVING>").unwrap();
        assert_eq!(raw(&e), "Lamp <icon>7</icon> on");
        let e = Element::parse("<ENGRAVING>&amp;lt;icon&amp;gt;7&amp;lt;/icon&amp;gt;</ENGRAVING>").unwrap();
        assert_eq!(raw(&e), "<icon>7</icon>");
    }
    #[test]
    fn a_text_that_would_be_cut_is_noticed() {
        // Composer cut the first of each pair and took the second.
        for (long, short, size) in [("Goodnight House", "Goodnight", "2"), ("Goodnight House", "Reading", "4"), ("Study Vacation", "Vacation", "2"), ("HOME PARTY", "Party", "5"), ("AWAY LAMPS", "Lamps", "3"), ("[icon 1][icon 2][icon 3][icon 4]", "[icon 1][icon 2] Hi", "4")] {
            assert!(engraving_problem(long, size, "line").is_some_and(|w| w.contains("too long")), "{long}");
            assert_eq!(engraving_problem(short, size, "line"), None, "{short}");
        }
        assert_eq!(engraving_problem("Goodnight House and more", "0", "line"), None, "that font could not be measured");
        assert!(engraving_problem("Evening | Goodnight House", "2", "lines").is_some());
    }
}
