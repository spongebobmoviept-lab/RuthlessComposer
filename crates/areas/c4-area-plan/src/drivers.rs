//! Driver files by name: which parts a device gets, and where it can be connected.
//!
//! A driver's own file says it all, so a whole project can be written without asking a controller. Checked on real
//! projects: the parts of 618 of 618 devices, and every connection except the counted ones (keypad buttons, scenes,
//! module channels), which follow the rules below.

use c4_core::{drivers::driver_xml, xml::Element};
use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};

/// One place where a device can be connected.
#[derive(Debug, Clone, PartialEq)]
pub struct End {
    /// 0 is the device itself, 1 its first part.
    pub part: usize,
    pub id: i64,
    pub name: String,
    /// An input (it takes what another device gives).
    pub takes: bool,
    pub kinds: Vec<String>,
    /// Its driver keeps it from people: it is for the driver itself.
    pub hidden: bool,
}

impl End {
    pub fn is(&self, kind: &str) -> bool { self.kinds.iter().any(|k| k == kind) }
}

/// How a device holds on to one of its parts: its own connection, then the part's.
#[derive(Debug, Clone, PartialEq)]
pub struct Join { pub own: i64, pub id: i64, pub name: String, pub kinds: Vec<String> }

/// One part (proxy) of a device: the light of a dimmer, the TV of a TV driver.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub id: i64,
    pub driver: String,
    pub name: Option<String>,
    pub small: Option<String>,
    pub large: Option<String>,
}

type Read = RefCell<HashMap<String, Option<Rc<Element>>>>;

pub struct Drivers<'a> {
    find: Box<dyn Fn(&str) -> Option<PathBuf> + 'a>,
    read: Read,
    ends: RefCell<HashMap<String, Rc<Vec<End>>>>,
}

pub fn stem(f: &str) -> &str { f.rsplit_once('.').map_or(f, |x| x.0) }
pub fn txt<'e>(e: &'e Element, k: &str) -> &'e str { e.child_text(k).unwrap_or("").trim() }
fn yes(s: &str) -> bool { s.eq_ignore_ascii_case("true") }
fn number(s: Option<&str>) -> Option<i64> { s.and_then(|v| v.trim().parse().ok()) }

fn read(part: usize, c: &Element) -> End {
    let kinds = c.iter("classname").map(|k| k.text_trim().to_string()).filter(|k| !k.is_empty()).collect();
    End { part, id: number(c.child_text("id")).unwrap_or(0), name: txt(c, "connectionname").to_string(), takes: yes(txt(c, "consumer")), kinds, hidden: yes(txt(c, "hidden")) }
}

fn add(out: &mut Vec<End>, e: End) {
    if !out.iter().any(|x| x.part == e.part && x.id == e.id) { out.push(e) }
}

/// The proxy entries a `<proxies>` list holds — the children [`Drivers::parts`] turns into parts.
fn proxy_list(e: &Element) -> Vec<&Element> {
    e.child("proxies").into_iter().flat_map(|p| &p.children).filter(|p| !p.text_trim().is_empty()).collect()
}

impl<'a> Drivers<'a> {
    /// `find` gives the file for a driver name in small letters.
    pub fn new(find: impl Fn(&str) -> Option<PathBuf> + 'a) -> Self {
        Drivers { find: Box::new(find), read: Default::default(), ends: Default::default() }
    }

    pub fn path(&self, f: &str) -> Option<PathBuf> { (self.find)(&f.to_lowercase()) }
    pub fn has(&self, f: &str) -> bool { self.xml(f).is_some() }

    pub fn xml(&self, f: &str) -> Option<Rc<Element>> {
        let k = f.to_lowercase();
        if let Some(x) = self.read.borrow().get(&k) { return x.clone() }
        let x = self.path(&k).and_then(|p| std::fs::read(p).ok()).and_then(|b| driver_xml(&k, &b).ok());
        let x = x.and_then(|t| Element::parse(&t).ok()).map(Rc::new);
        self.read.borrow_mut().insert(k, x.clone());
        x
    }

    /// The picture a driver names, the way a project stores it.
    pub fn picture(&self, f: &str, size: &str) -> Option<String> {
        let x = self.xml(f)?;
        let e = x.child(size)?;
        let t = e.text_trim();
        (!t.is_empty()).then(|| if e.attr("image_source") == Some("c4z") { format!("c4z:{}/{t}", stem(f)) } else { t.to_string() })
    }

    /// Device and part in one: a single item with nothing under it. Such a file names itself as its part —
    /// as `<combo>true</combo>`, as a top-level `<proxy>X</proxy>`, or as a `<proxies>` list holding a single
    /// `<proxy>X</proxy>` that is the file itself (X equal to the file stem, case ignored). A list of more than
    /// one proxy is a real multi-part device and is never alone.
    pub fn alone(&self, f: &str) -> bool {
        self.xml(f).is_some_and(|e| {
            yes(txt(&e, "combo"))
                || txt(&e, "proxy").eq_ignore_ascii_case(stem(f))
                || matches!(proxy_list(&e).as_slice(), [one] if one.text_trim().eq_ignore_ascii_case(stem(f)))
        })
    }

    /// The parts in the order the controller makes them. The number is counted from 5001 where a list of parts gives none.
    pub fn parts(&self, f: &str) -> Vec<Part> {
        let Some(e) = self.xml(f).filter(|_| !self.alone(f)) else { return vec![] };
        let all: Vec<&Element> = proxy_list(&e);
        if all.is_empty() {
            let one = txt(&e, "proxy");
            if one.is_empty() { return vec![] }
            let driver = format!("{one}.c4i");
            return vec![Part { id: self.own_number(&e, &driver), driver, ..Part::default() }];
        }
        let picture = |p: &Element, k: &str| {
            let v = p.attr(k).filter(|v| !v.is_empty())?;
            Some(if p.attr("image_source") == Some("c4z") { format!("c4z:{}/{v}", stem(f)) } else { v.to_string() })
        };
        let part = |(n, p): (usize, &&Element)| Part {
            id: number(p.attr("proxybindingid")).unwrap_or(5001 + n as i64),
            driver: format!("{}.c4i", p.text_trim()),
            name: p.attr("name").map(str::to_string),
            small: picture(p, "small_image"),
            large: picture(p, "large_image"),
        };
        all.iter().enumerate().map(part).collect()
    }

    /// The device's own connection to its only part, when the file does not name it beside the part. Mostly 5001, but not
    /// where that is something else: on Control4's wired keypads 5001 is the bus, and the keypad is 5002.
    fn own_number(&self, e: &Element, part: &str) -> i64 {
        let kinds = |c: &Element| c.iter("classname").map(|k| k.text_trim().to_string()).collect::<Vec<_>>();
        let takes: Vec<String> = self.xml(part).iter().flat_map(|x| x.iter("connection")).filter(|c| yes(txt(c, "consumer"))).flat_map(kinds).collect();
        let mut gives: Vec<(i64, bool)> = e.iter("connection").filter(|c| txt(c, "type") == "2" && !yes(txt(c, "consumer"))).filter_map(|c| Some((number(c.child_text("id"))?, kinds(c).iter().any(|k| takes.contains(k))))).collect();
        gives.sort_by_key(|(id, fits)| (!fits, *id != 5001));
        gives.first().map_or(5001, |g| g.0)
    }

    /// Everywhere a device can be connected.
    pub fn ends(&self, f: &str) -> Rc<Vec<End>> {
        let k = f.to_lowercase();
        if let Some(x) = self.ends.borrow().get(&k) { return x.clone() }
        let out = Rc::new(self.xml(f).map(|e| self.read_ends(&k, &e)).unwrap_or_default());
        self.ends.borrow_mut().insert(k, out.clone());
        out
    }

    fn read_ends(&self, f: &str, e: &Element) -> Vec<End> {
        let (parts, mut out) = (self.parts(f), vec![]);
        let at = |id: i64| parts.iter().rposition(|p| p.id == id).map(|n| n + 1);
        for c in e.iter("connection") {
            let mut x = read(0, c);
            if at(x.id).is_some() { continue } // the join between a device and its own part
            // Picture (5), sound (6) and room selection (7) sit on the part they name, or on the first one. Cables and network sit on the device.
            if matches!(txt(c, "type"), "5" | "6" | "7") && !parts.is_empty() {
                x.part = number(c.attr("proxybindingid")).and_then(at).unwrap_or(1);
            }
            // A controller has its music outputs twice: on the device and on its controller part.
            let twice = x.is("DIGITAL_AUDIO_SERVER") && parts.first().is_some_and(|p| p.driver.eq_ignore_ascii_case("controller.c4i"));
            add(&mut out, x.clone());
            if twice { add(&mut out, End { part: 0, ..x }) }
        }
        for (n, p) in parts.iter().enumerate() {
            if p.driver.eq_ignore_ascii_case("keypad_proxy.c4i") {
                for b in 0..12 {
                    add(&mut out, End { part: n + 1, id: 300 + 3 * b, name: format!("Button {} Button Link", b + 1), takes: true, kinds: vec!["BUTTON_LINK".into()], hidden: false });
                }
            }
            for c in self.xml(&p.driver).iter().flat_map(|x| x.iter("connection")).filter(|c| txt(c, "id") != "5001") { add(&mut out, read(n + 1, c)) }
        }
        // The channels of a panel module are counted, not listed.
        if let Some(cap) = e.child("capabilities").filter(|_| f.starts_with("din_rail_")) {
            let kinds: &[&str] = if yes(txt(cap, "zero_ten_volt")) { &["PANEL_0-10V_LIGHT"] } else if yes(txt(cap, "dimmer")) { &["PANEL_DIM_LIGHT"] } else { &["PANEL_NONDIM_LIGHT", "PANEL_0-10V_ON/OFF"] };
            for n in 0..number(cap.child_text("number_of_proxy_lights")).unwrap_or(0) {
                add(&mut out, End { part: 0, id: 100 + n, name: format!("Channel {}", n + 1), takes: false, kinds: kinds.iter().map(|k| k.to_string()).collect(), hidden: false });
            }
        }
        out
    }

    /// Always 5001 on the part's side, but the parts of a contact, a relay and a garage door have plain connections (1, and 2 for the
    /// door's contact) that take the same number and kind from the device.
    pub fn joins(&self, f: &str, part: &Part) -> Vec<Join> {
        let (Some(px), Some(x)) = (self.xml(&part.driver), self.xml(f)) else { return vec![] };
        let kinds = |c: &Element| c.iter("classname").map(|k| k.text.clone()).collect::<Vec<_>>();
        let join = |own: i64, c: &Element| Join { own, id: number(c.child_text("id")).unwrap_or(0), name: c.child_text("connectionname").unwrap_or("").into(), kinds: kinds(c) };
        let main: Vec<Join> = px.iter("connection").filter(|c| txt(c, "id") == "5001").map(|c| join(part.id, c)).collect();
        if !main.is_empty() { return main }
        let gives: Vec<(String, String)> = x.iter("connection").filter(|c| !yes(txt(c, "consumer"))).flat_map(|c| kinds(c).into_iter().map(|k| (txt(c, "id").to_string(), k)).collect::<Vec<_>>()).collect();
        px.iter("connection").filter(|c| yes(txt(c, "consumer")) && kinds(c).into_iter().any(|k| gives.contains(&(txt(c, "id").to_string(), k)))).map(|c| join(number(c.child_text("id")).unwrap_or(0), c)).collect()
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Write a `.c4z` (a zip with a `driver.xml` member) holding `<devicedata>{body}</devicedata>`.
    fn c4z(dir: &std::path::Path, lower_name: &str, body: &str) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(dir.join(lower_name)).unwrap());
        z.start_file("driver.xml", zip::write::SimpleFileOptions::default()).unwrap();
        write!(z, "<devicedata>{body}</devicedata>").unwrap();
        z.finish().unwrap();
    }

    /// A driver whose only part is itself is one item with nothing under it (`alone`, no separate part),
    /// in every form it names that: `<combo>`, a bare top-level `<proxy>`, and a single-entry `<proxies>`
    /// list — the last of which used to be missed and made the whole plan refuse (#35). A list of more
    /// than one proxy, or a single proxy that is a different driver, keeps its parts unchanged.
    #[test]
    fn a_driver_that_is_its_own_only_part_is_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        // single-item shapes (files written lower-case, the way `xml` looks them up):
        c4z(&dir, "combo.c4z", "<combo>true</combo>");
        c4z(&dir, "bare.c4z", "<proxy>bare</proxy>");
        c4z(&dir, "named.c4z", r#"<proxies><proxy name="Any Title">named</proxy></proxies>"#);
        c4z(&dir, "plain.c4z", "<proxies><proxy>plain</proxy></proxies>");
        c4z(&dir, "qty.c4z", r#"<proxies qty="1"><proxy>qty</proxy></proxies>"#);
        c4z(&dir, "foo_motorization.c4z", "<proxies><proxy>foo_motorization</proxy></proxies>");
        // a real two-part device, one of whose proxies matches the stem: NOT alone, keeps both parts:
        c4z(&dir, "multi.c4z", "<proxies><proxy>multi</proxy><proxy>light</proxy></proxies>");
        // a single proxy that is a DIFFERENT driver: a one-part device, not alone:
        c4z(&dir, "host.c4z", "<proxies><proxy>guest</proxy></proxies>");

        let d = Drivers::new(move |name: &str| { let p = dir.join(name); p.exists().then_some(p) });

        for f in ["combo.c4z", "bare.c4z", "named.c4z", "plain.c4z", "qty.c4z"] {
            assert!(d.alone(f), "{f} should be a single item");
            assert!(d.parts(f).is_empty(), "{f} must have no separate .c4i part");
        }
        // the file stem's case is ignored when matching the proxy text:
        assert!(d.alone("Foo_Motorization.c4z"), "a capitalised stem should still be alone");
        assert!(d.parts("Foo_Motorization.c4z").is_empty());
        // unchanged: more than one proxy stays a multi-part device, even though one matches the stem:
        assert!(!d.alone("multi.c4z"));
        assert_eq!(d.parts("multi.c4z").len(), 2);
        // unchanged: a single proxy naming another driver is a one-part device:
        assert!(!d.alone("host.c4z"));
        assert_eq!(d.parts("host.c4z"), vec![Part { id: 5001, driver: "guest.c4i".into(), ..Part::default() }]);
    }
}
