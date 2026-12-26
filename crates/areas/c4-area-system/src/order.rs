//! The engraving order: the XML file a dealer sends to Control4 to get the engraved keys of a
//! house. Taken over from Composer's own export (`KeypadEngravingOrderPropertiesControl` in its
//! `Reports.dll`), so a file made here reads the same as one made there.
//!
//! Not to be read in Composer, because its body is protected: how it tells a Chinese text. Here
//! that is a letter of the CJK blocks.

use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::Element;
use c4_ctx::{json, AreaResult, Ctx, Items, Value};

use crate::model::{self, Defs};
use crate::{engrave, setup};

/// The Composer whose export this is: the file says which one made it.
const COMPOSER: &str = "2026.9.16";
/// The part of an order number that stands for the finish, by the number of the finish.
const COLOUR: [&str; 14] = ["WH", "LA", "IV", "BR", "BL", "AU", "SW", "BI", "MB", "GR", "SG", "LG", "TP", "CF"];

/// One key as the controller keeps it.
#[derive(Clone, Debug, Default)]
struct Key {
    name: String,
    /// Counts from 0; the file counts from 1.
    at: i64,
    /// How many positions high; 0 is a half (Up, Down), 6 a paddle.
    slots: i64,
    text: String,
    blank: bool,
}
/// One device with a plate.
#[derive(Clone, Debug, Default)]
struct Plate {
    name: String,
    place: String,
    finish: usize,
    align: usize,
    size: usize,
    /// How big its rocker is, when its driver says so.
    rocker: Option<i64>,
    keys: Vec<Key>,
}
impl Plate {
    fn lux(&self) -> bool {
        self.size >= 4
    }
    fn style(&self) -> &'static str {
        ["Traditional", "Contemporary", "Lux"][(self.size / 2).min(2)]
    }
    fn wide(&self) -> &'static str {
        ["Standard", "Large"][self.size % 2]
    }
    /// Whether there is anything to order for it.
    fn ordered(&self) -> bool {
        self.keys.iter().any(|k| k.blank || !k.text.is_empty())
    }
    fn slots(&self, k: &Key) -> i64 {
        if k.name == engrave::ROCKER[0] { self.rocker.unwrap_or(6) } else { k.slots }
    }
    /// The order number of a key.
    fn sku(&self, k: &Key) -> String {
        let Some(colour) = COLOUR.get(self.finish) else { return "Unknown".into() };
        let slots = self.slots(k);
        let size = match slots {
            0 => "EBDUD-",
            1 => "EBD1H-",
            2 => "EBD2H-",
            3 => "EBD3H-",
            5 => "EBD5H-",
            6 => "EBDR-",
            8 => "EBDAUX-",
            _ => return format!("C4-{}{slots}{}{colour}", if self.lux() { "L-" } else { "" }, if self.style() == "Contemporary" { "C-" } else { "" }),
        };
        match self.style() {
            "Lux" => format!("C4-L-{size}{colour}"),
            "Contemporary" => format!("C4-{size}C-{colour}"),
            _ => format!("C4-{size}{colour}"),
        }
    }
    fn key(&self, name: &str, slots: i64, position: i64, lines: [&str; 2]) -> Element {
        let chinese = lines.iter().any(|l| l.chars().any(|c| matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')));
        let mut e = element("button", &[
            ("name", name),
            ("slotType", &if slots == 0 { 7 } else { slots }.to_string()),
            ("position", &position.to_string()),
            ("alignment", setup::ALIGNMENT.get(self.align).map_or("Center", |a| a.1)),
            ("engravingSize", self.wide()),
            ("engravingLanguage", if chinese { "Chinese" } else { "English" }),
            ("buttonType", self.style()),
        ]);
        // The rocker of a Lux device is ordered with nothing on it, too.
        if !lines[0].is_empty() || self.lux() && name == engrave::ROCKER[0] {
            e.children.push(Element { text: lines[0].into(), ..element("line1", &[]) });
        }
        if !lines[1].is_empty() {
            e.children.push(Element { text: lines[1].into(), ..element("line2", &[]) });
        }
        e
    }
    fn xml(&self) -> Element {
        let mut e = element("keypad", &[("name", &self.name), ("location", &self.place), ("finish", setup::FINISH.get(self.finish).map_or("", |f| f.1)), ("buttonType", self.style())]);
        // The two half keys are one key to engrave, and stand last.
        let (mut up, mut down) = (None, None);
        for k in &self.keys {
            let rocker = self.lux() && k.name == engrave::ROCKER[0];
            if self.lux() && k.name == engrave::ROCKER[1] || k.text.is_empty() && !rocker {
                continue;
            }
            match (k.slots, k.at + 1) {
                (0, 6) => up = Some(k),
                (0, 7) => down = Some(k),
                (0, _) => {}
                (_, position) => {
                    let text = if self.lux() { k.text.replace("<icon>", "<icon>G4-") } else { k.text.clone() };
                    let (one, two) = text.split_once('\n').filter(|l| !l.0.is_empty()).unwrap_or((&text, ""));
                    e.children.push(self.key(&k.name, self.slots(k), position, [one, two]));
                }
            }
        }
        if up.is_some() || down.is_some() {
            let text = format!("{}{}", down.map_or("<icon>0</icon>", |k| &k.text), up.map_or("", |k| &k.text));
            e.children.push(self.key("Up/Down", 0, 6, [&text, ""]));
        }
        e
    }
}
fn element(name: &str, attrs: &[(&str, &str)]) -> Element {
    Element { name: name.into(), attrs: attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), ..Default::default() }
}

/// What an order holds: the file, its order numbers with how many of each, and what differs between
/// the plates. Composer asks before it writes a file with more than one of anything.
fn write(project: &str, plates: &[Plate]) -> (String, Vec<(String, usize)>, Vec<Value>) {
    let mut count: Vec<(String, usize)> = Vec::new();
    for p in plates {
        let mut halves = false;
        for k in p.keys.iter().filter(|k| !k.text.is_empty()) {
            if p.slots(k) == 0 && COLOUR.get(p.finish).is_some() && std::mem::replace(&mut halves, true) {
                continue;
            }
            let sku = p.sku(k);
            match count.iter_mut().find(|c| c.0 == sku) {
                Some(c) => c.1 += 1,
                None => count.push((sku, 1)),
            }
        }
    }
    let mut root = element("project", &[("name", project), ("composerVersion", COMPOSER)]);
    if !count.is_empty() {
        let mut all = element("SKUs", &[]);
        all.children = count.iter().map(|(sku, n)| element("SKU", &[("name", sku), ("count", &n.to_string())])).collect();
        root.children.push(all);
    }
    root.children.extend(plates.iter().map(Plate::xml));
    lay_out(&mut root, 0);
    let mixed = [
        ("Button styles", plates.iter().map(Plate::style).collect::<Vec<_>>()),
        ("Alignments", plates.iter().map(|p| setup::ALIGNMENT.get(p.align).map_or("", |a| a.1)).collect()),
        ("Text sizes", plates.iter().map(Plate::wide).collect()),
        ("Finishes", plates.iter().map(|p| setup::FINISH.get(p.finish).map_or("", |f| f.1)).collect()),
    ];
    let mixed = mixed.into_iter().filter_map(|(what, all)| {
        let mut own: Vec<&str> = Vec::new();
        for a in all {
            if !own.contains(&a) {
                own.push(a);
            }
        }
        (own.len() > 1).then(|| json!({ "what": what, "used": own }))
    });
    // The mark in front is the one .NET writes for UTF-8.
    (format!("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n{}", root.to_xml()), count, mixed.collect())
}
/// Every element on a line of its own; a text stays as it is.
fn lay_out(e: &mut Element, depth: usize) {
    if e.children.is_empty() {
        return;
    }
    let line = |d: usize| format!("\r\n{}", "  ".repeat(d));
    e.text = line(depth + 1);
    let last = e.children.len() - 1;
    for (i, c) in e.children.iter_mut().enumerate() {
        lay_out(c, depth + 1);
        c.tail = line(if i == last { depth } else { depth + 1 });
    }
}
/// The name Composer gives the file.
pub(crate) fn file_name(project: &str) -> String {
    let name: String = project.chars().take(48).filter(|c| !",!@#$%^&*+={}|[]\\:;'<>?/".contains(*c)).collect();
    format!("{name} Engraving Order.xml")
}

fn plate(items: &Items, id: i64, item: &Element, driver: Option<&Element>) -> Option<Plate> {
    // A light can keep everything at its driver: then the part itself has no state.
    let state = model::state_of(item);
    let says = |tag: &str| state.as_ref().and_then(|s| s.find_text(&format!("capabilities/{tag}"))).unwrap_or("").trim().to_string();
    let style = |tag: &str| engrave::style(item, driver, tag).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    let n = items.by_id(id)?;
    let device = model::resolve(items, n).device;
    let mut keys = Vec::new();
    // What the device itself has engraved is its paddle.
    if let Some(text) = engrave::own(item, driver) {
        keys.push(Key { name: device.name.clone(), slots: 6, text, ..Default::default() });
    }
    if says("engravable").eq_ignore_ascii_case("true") {
        for e in state.iter().flat_map(|s| s.iter("KEYPAD_BUTTON_INFO")).filter(|e| e.child("BUTTON_ID").is_some()) {
            let of = |tag: &str| e.child_text(tag).unwrap_or("").trim().to_string();
            keys.push(Key {
                name: of("NAME"),
                at: of("BUTTON_ID").parse().unwrap_or(-1),
                slots: of("SLOTS").parse::<f64>().map_or(1, |s| s as i64),
                text: e.child("ENGRAVING").map(engrave::raw).unwrap_or_default(),
                blank: of("ORDER_BLANK_BUTTON").eq_ignore_ascii_case("true"),
            });
        }
    }
    let above: Vec<String> = items.path(id).iter().filter(|p| p.id != id && !matches!(p.item_type, t::DRIVER | t::PROXY) && !p.name.is_empty()).map(|p| p.name.clone()).collect();
    let place = above[above.len().saturating_sub(3)..].join(" > ");
    Some(Plate {
        // The name of the row in the tree: what Composer calls the `DisplayItem`.
        name: model::shown(device).name.clone(),
        place: if place.is_empty() { "(Unknown)".into() } else { place },
        finish: style("FINISH"),
        align: style("ENGRAVING_ALIGNMENT"),
        size: style("TEXT_SIZE"),
        rocker: says("engraving_slot_type").parse().ok(),
        keys,
    })
}

/// `engraving_order`: the file for Control4, for the whole house or what is under one location.
/// Nothing is written: the screen asks where the file goes.
pub async fn order(ctx: &Ctx, at: Option<i64>) -> AreaResult {
    let items = crate::items(ctx).await?;
    let defs = Defs::new(&items);
    let mut plates = Vec::new();
    for (id, item, driver) in engrave::read(ctx, &items, &defs, at).await? {
        plates.extend(plate(&items, id, &item, driver.as_ref()).filter(Plate::ordered));
    }
    let project = items.of_type(t::PROJECT).first().map(|p| p.name.clone()).unwrap_or_default();
    let (xml, count, mixed) = write(&project, &plates);
    Ok(json!({
        "file": file_name(&project),
        "xml": xml,
        "keypads": plates.len(),
        "order": count.iter().map(|(sku, n)| json!({ "sku": sku, "count": n })).collect::<Vec<_>>(),
        "mixed": mixed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str, at: i64, slots: i64, text: &str) -> Key {
        Key { name: name.into(), at, slots, text: text.into(), blank: false }
    }
    fn lines(xml: &str) -> Vec<&str> {
        xml.trim_start_matches('\u{feff}').lines().map(str::trim).collect()
    }
    /// The rules of `WriteKeypads` and `WriteSKUs`, one by one.
    #[test]
    fn the_file_is_the_one_composer_writes() {
        let plain = Plate {
            name: "Entry".into(), place: "House > Main > Hall".into(), finish: 6, align: 0, size: 2, rocker: None,
            keys: vec![key("All Off", 0, 1, "All Off"), key("Heat", 1, 2, "Heat\nCool"), key("Nothing", 3, 1, ""), key("Up", 5, 0, "<icon>109</icon>"), key("Down", 6, 0, "<icon>110</icon>")],
        };
        let (xml, count, mixed) = write("Lake & House", &[plain.clone()]);
        assert_eq!(lines(&xml), [
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>",
            "<project name=\"Lake &amp; House\" composerVersion=\"2026.9.16\">",
            "<SKUs>", "<SKU name=\"C4-EBD1H-C-SW\" count=\"1\"/>", "<SKU name=\"C4-EBD2H-C-SW\" count=\"1\"/>", "<SKU name=\"C4-EBDUD-C-SW\" count=\"1\"/>", "</SKUs>",
            "<keypad name=\"Entry\" location=\"House &gt; Main &gt; Hall\" finish=\"Snow White\" buttonType=\"Contemporary\">",
            "<button name=\"All Off\" slotType=\"1\" position=\"1\" alignment=\"Center\" engravingSize=\"Standard\" engravingLanguage=\"English\" buttonType=\"Contemporary\">", "<line1>All Off</line1>", "</button>",
            "<button name=\"Heat\" slotType=\"2\" position=\"2\" alignment=\"Center\" engravingSize=\"Standard\" engravingLanguage=\"English\" buttonType=\"Contemporary\">", "<line1>Heat</line1>", "<line2>Cool</line2>", "</button>",
            // Down before Up, and both on the place of Up.
            "<button name=\"Up/Down\" slotType=\"7\" position=\"6\" alignment=\"Center\" engravingSize=\"Standard\" engravingLanguage=\"English\" buttonType=\"Contemporary\">", "<line1>&lt;icon&gt;110&lt;/icon&gt;&lt;icon&gt;109&lt;/icon&gt;</line1>", "</button>",
            "</keypad>", "</project>",
        ]);
        assert_eq!(count.iter().map(|c| c.1).sum::<usize>(), 3, "the two halves are one key to order");
        assert!(mixed.is_empty());
        // A Lux rocker: written without a text, its lower half never, and its icons have a number of their own.
        let lux = Plate { name: "Den".into(), place: "Den".into(), finish: 7, align: 1, size: 5, rocker: Some(8), keys: vec![key("Rocker Top Button", 0, 3, ""), key("Rocker Bottom Button", 3, 3, "x"), key("Movie", 1, 1, "<icon>5</icon> Hi")] };
        let (xml, count, mixed) = write("A", &[plain, lux]);
        let all = lines(&xml);
        assert!(all.contains(&"<button name=\"Rocker Top Button\" slotType=\"8\" position=\"1\" alignment=\"Left\" engravingSize=\"Large\" engravingLanguage=\"English\" buttonType=\"Lux\">") && all.contains(&"<line1/>"), "{all:#?}");
        assert!(all.contains(&"<line1>&lt;icon&gt;G4-5&lt;/icon&gt; Hi</line1>") && !xml.contains("Rocker Bottom"));
        assert!(count.contains(&("C4-L-EBD1H-BI".into(), 1)) && count.contains(&("C4-L-EBD3H-BI".into(), 1)), "as in Composer, the lower half counts when it has a text: {count:?}");
        assert_eq!(mixed.iter().map(|m| m["what"].as_str().unwrap()).collect::<Vec<_>>(), ["Button styles", "Alignments", "Text sizes", "Finishes"]);
    }
    #[test]
    fn a_missing_half_and_a_chinese_text() {
        let p = Plate { keys: vec![key("Up", 5, 0, "<icon>7</icon>"), key("Two", 0, 1, "你好")], ..Default::default() };
        let xml = write("A", &[p]).0;
        assert!(xml.contains("<line1>&lt;icon&gt;0&lt;/icon&gt;&lt;icon&gt;7&lt;/icon&gt;</line1>") && xml.matches("engravingLanguage=\"Chinese\"").count() == 1, "{xml}");
    }
    #[test]
    fn the_file_has_composers_name() {
        assert_eq!(file_name("Lake House #2: 'Guest'"), "Lake House 2 Guest Engraving Order.xml");
        assert_eq!(file_name(&"x".repeat(60)), format!("{} Engraving Order.xml", "x".repeat(48)));
    }
}
