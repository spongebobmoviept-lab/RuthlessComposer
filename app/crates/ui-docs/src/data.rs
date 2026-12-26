//! What the ops of `docs` answer, as far as this page needs it, and how it is said.
use area::{Value, json};
use kit::Icon;
use serde::{Deserialize, Deserializer};

fn text<'d, D: Deserializer<'d>>(d: D) -> Result<String, D::Error> { Ok(Option::<String>::deserialize(d)?.unwrap_or_default()) }

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Guide {
    pub id: String,
    pub title: String,
    pub kind: String,
    #[serde(deserialize_with = "text")]
    pub why: String,
    #[serde(deserialize_with = "text")]
    pub link: String,
    #[serde(deserialize_with = "text")]
    pub format: String,
    #[serde(deserialize_with = "text")]
    pub revision: String,
    pub saved: bool,
    pub newer: bool,
    pub pages: Option<usize>,
    pub sign_in: bool,
    pub here: bool,
    pub more: bool,
}
impl Guide {
    pub fn is_manual(&self) -> bool { self.id.starts_with("driver/") }
    /// A page of Control4's support page. It is read in here by who is signed in.
    pub fn is_support(&self) -> bool { c4_area_docs::support::is_page(&self.id) }
    /// "Installation guide, same model, 2 pages".
    pub fn says(&self) -> String {
        let mut v = vec![];
        if !self.title.to_lowercase().contains(&self.kind.to_lowercase()) { v.push(self.kind.clone()) }
        if !self.why.is_empty() { v.push(self.why.clone()) }
        if self.sign_in { v.push(if self.is_support() { "needs your dealer sign-in".into() } else { "needs a dealer sign-in in the browser".into() }) }
        else if !self.here { v.push("opens in the browser".into()) }
        else if let Some(n) = self.pages.filter(|_| !self.is_manual()) { v.push(if n == 1 { "1 page".into() } else { format!("{n} pages") }) }
        if self.newer { v.push("there is a newer one".into()) }
        let mut s = v.join(", ");
        if let Some(c) = s.get(..1).map(str::to_uppercase) { s.replace_range(..1, &c) }
        s
    }
    /// Why it cannot be read here. Empty: it can.
    pub fn outside(&self) -> String {
        if self.is_support() { String::new() }
        else if self.sign_in { "The maker shows this page only after a dealer sign-in. It opens in the browser, where you can sign in.".into() }
        else if !self.here && !self.id.is_empty() { match self.format.as_str() { "movie" => "This is a film. It opens in the browser.".into(), "" => "This opens in the browser.".into(), f => format!("This is a download ({f}), not something to read. It opens in the browser.") } }
        else { String::new() }
    }
}
/// The icon that goes with a kind of guide.
pub fn icon_of(kind: &str) -> Icon {
    let k = kind.to_lowercase();
    let has = |w: &str| k.contains(w);
    if has("driver manual") { Icon::Driver }
    else if has("declaration") || has("brochure") || k.is_empty() { Icon::File }
    else if has("install") { Icon::AreaTools }
    else if has("wiring") || has("cabling") { Icon::AreaConnections }
    else if has("quick") || has("started") { Icon::Event }
    else if has("question") || has("trouble") || has("help") || has("recovery") { Icon::Help }
    else if has("note") && !has("release") { Icon::Edit }
    else if has("data sheet") { Icon::Info }
    else if has("release") { Icon::Clock }
    else if has("setup") || has("best practices") || has("configuration") { Icon::Settings }
    else { book() }
}
/// An open book, as soon as the kit has one.
pub fn book() -> Icon { match Icon::named("book") { Icon::Unknown => Icon::File, i => i } }

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Device { pub maker: String, pub model: String, pub name: String, pub file: String }
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Place { pub id: i64, pub device: i64, #[serde(deserialize_with = "text")] pub name: String, #[serde(deserialize_with = "text")] pub room: String, #[serde(deserialize_with = "text")] pub icon: String }

/// A kind of device with its guides.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Shelf { pub device: Device, pub product: Option<String>, pub guides: Vec<Guide>, pub more: Vec<Guide>, pub driver_here: bool, pub note: bool, pub problem: Option<String>, pub items: Vec<Place> }
impl Shelf {
    pub fn is_empty(&self) -> bool { self.guides.is_empty() && !self.note }
    pub fn icon(&self) -> Icon { match self.items.first().map(|i| Icon::named(&i.icon)) { None | Some(Icon::None | Icon::Unknown) => Icon::Device, Some(i) => i } }
    pub fn name(&self) -> &str { [&self.device.name, &self.device.model, &self.device.file].into_iter().find(|s| !s.is_empty()).map_or("Device", |s| s) }
}

/// Which device is meant: one of the open project, or any by its driver or model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kind { pub item: Option<i64>, pub device: Device }
impl Kind {
    pub fn key(&self) -> String { let d = &self.device; format!("{}|{}|{}|{}", d.file, d.maker, d.model, d.name).to_lowercase() }
    pub fn args(&self) -> Value { let d = &self.device; match self.item { Some(id) => json!({ "id": id }), None => json!({ "maker": d.maker, "model": d.model, "name": d.name, "file": d.file }) } }
    pub fn op(&self) -> &'static str { if self.item.is_some() { "for_item" } else { "for_model" } }
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Project { pub devices: Vec<Shelf>, pub problem: Option<String> }

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Inside { pub id: String, pub title: String, pub kind: String, pub page: usize, pub pages: usize, pub line: String }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Topic { pub id: String, pub title: String, pub line: String, pub depth: usize, pub saved: bool }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Total { pub guides: usize, pub inside: usize, pub help: usize }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Found { pub guides: Vec<Guide>, pub inside: Vec<Inside>, pub help: Vec<Topic>, pub total: Total, pub help_complete: bool, pub problem: Option<String> }

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Help { pub read_on: i64, pub topics: Vec<Topic> }

/// How far a guide is that is being fetched.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Opening { pub opening: bool, pub stage: String, pub bytes: u64, /** `None`: the site does not say how big it is. */ pub total: Option<u64>, pub secs: u64 }
impl Opening {
    /// "Asking docs.control4.com. 1.2 MB of 5.0 MB, 8 s so far".
    pub fn says(&self) -> String {
        let much = match (self.bytes, self.total) { (0, _) => String::new(), (b, Some(t)) => format!("{} of {}, ", size(b.min(t)), size(t)), (b, None) => format!("{} so far, the site does not say how big it is, ", size(b)) };
        format!("{}. {much}{} s so far", if self.stage.is_empty() { "Asking the maker's site" } else { &self.stage }, self.secs)
    }
}
/// One guide of the maker's whole list.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Of { pub brand: String, pub product: String, #[serde(flatten)] pub guide: Guide }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Every { pub guides: Vec<Of>, pub hidden: usize }

/// A guide that is on this computer.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Opened { pub id: String, pub title: String, pub kind: String, pub format: String, #[serde(deserialize_with = "text")] pub revision: String, pub pages: usize, pub bytes: u64, pub saved_on: i64, pub path: String, #[serde(deserialize_with = "text")] pub link: String, pub pictures_left: usize }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Note { pub id: String, pub title: String, pub text: String }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Saved { pub guides: Vec<Opened>, pub notes: Vec<Note>, pub folder: String }

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Failed { pub id: String, pub title: String, pub why: String }
/// Saving the guides of the project.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Work { /** `project` or `all`. */ pub what: String, pub state: String, pub stage: String, pub done: usize, pub total: usize, pub saved: usize, pub had: usize, pub bytes: u64, pub failed: Vec<Failed>, pub finished: Option<i64> }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Listed { pub guides: usize, pub read_on: i64 }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Kept { pub count: usize, pub bytes: u64, pub folder: String }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Status { pub list: Option<Listed>, pub saved: Kept, pub job: Work }

pub use kit::say::size;
/// "Dec 3, 2026", in the time of this computer.
pub fn day(unix: i64) -> String { kit::when::secs(unix).date() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_guide_says_what_it_is() {
        let g = Guide { id: "guide/a/b".into(), title: "Lamp Installation Guide".into(), kind: "Installation guide".into(), why: "same model".into(), here: true, pages: Some(2), ..Default::default() };
        assert_eq!((g.says().as_str(), g.outside().as_str()), ("Same model, 2 pages", ""));
        let g = Guide { sign_in: true, here: false, title: "Lamp notes".into(), ..g };
        assert_eq!(g.says(), "Installation guide, same model, needs a dealer sign-in in the browser");
        assert!(g.outside().contains("sign-in"));
        let z = Guide { sign_in: false, format: "zip".into(), ..g };
        assert!(z.outside().contains("(zip)"));
        // What the site leaves empty comes as nothing.
        let v: Guide = serde_json::from_value(json!({ "id": "x", "link": null, "revision": null })).unwrap();
        assert_eq!(v.link, "");
    }
    #[test]
    fn a_guide_on_its_way_says_how_far() {
        let o = |bytes, total| Opening { opening: true, stage: "Asking docs.control4.com".into(), bytes, total, secs: 8 }.says();
        assert_eq!(o(0, None), "Asking docs.control4.com. 8 s so far");
        assert_eq!(o(1_200_000, Some(5_000_000)), "Asking docs.control4.com. 1.2 MB of 5.0 MB, 8 s so far");
        assert!(o(1_200_000, None).contains("1.2 MB so far, the site does not say"));
    }
    #[test]
    fn kinds_have_icons() { for (k, i) in [("Driver manual", Icon::Driver), ("Declaration of conformity (USA)", Icon::File), ("Installation guide, 120 V", Icon::AreaTools), ("Note", Icon::Edit), ("Release notes", Icon::Clock), ("Data sheet", Icon::Info)] { assert_eq!(icon_of(k), i, "{k}") } }
}
