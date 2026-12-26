//! Control4's public list of documents, and which of them belong to a device.
//!
//! A guide belongs to a device when the model number is the same, or when the maker gives both the
//! same name. Never because a few words look alike: no guide is better than a wrong one.

use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub const ADDRESS: &str = "https://docs.control4.com/docs/api";
pub const FORM: &str = "exclude_doc_file_text=true";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct List {
    /// When it was read, in seconds.
    pub read_on: i64,
    pub docs: Vec<Entry>,
    pub products: Vec<Product>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub kind_name: String,
    pub group: String,
    pub format: String,
    pub revision: String,
    /// Places in [`List::products`].
    pub products: Vec<usize>,
}
impl Entry {
    /// Where it stands among the guides of a device. One in another language comes after all others.
    pub fn order(&self) -> u8 {
        let o = order(&self.kind);
        if o < MORE && language(&self.id).is_some() { MORE - 1 } else { o }
    }
}
impl Entry {
    /// Something to read, not a download or a film.
    pub fn readable(&self) -> bool {
        !matches!(self.format.as_str(), "zip" | "movie" | "doc" | "docx" | "exe")
    }
}
/// "French Canadian", when a guide is not in English.
fn language(id: &str) -> Option<String> {
    let l = id.strip_prefix("guide/")?.split('/').nth(2)?;
    let first = |w: &str| w.get(..1).map(|c| c.to_uppercase() + &w[1..]).unwrap_or_default();
    Some(l.split('-').map(first).collect::<Vec<_>>().join(" "))
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Product {
    pub slug: String,
    pub name: String,
    pub sku: String,
}

/// Read the list as the site gives it. `None`: this is not the list.
pub fn read(raw: &[u8], now: i64) -> Option<List> {
    #[derive(Deserialize)]
    struct All {
        docs: Vec<Raw>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Raw {
        display_name: Option<String>,
        product_name: Option<String>,
        product_slug: Option<String>,
        sku: Option<String>,
        doc_type: Option<String>,
        doc_type_slug: Option<String>,
        sub_category_name: Option<String>,
        latest_link: Option<String>,
        latest_revision: Option<String>,
        latest_revision_format: Option<String>,
        related_products: Option<Vec<RawProduct>>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct RawProduct {
        name: Option<String>,
        slug: Option<String>,
        sku: Option<String>,
    }
    let all: All = serde_json::from_slice(raw).ok()?;
    let tidy = |s: Option<String>| s.unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = List { read_on: now, ..Default::default() };
    let mut at: HashMap<String, usize> = HashMap::new();
    for d in all.docs {
        let Some(id) = d.latest_link.as_deref().and_then(crate::links::id_of).filter(|i| i.starts_with("guide/")) else { continue };
        let mut products = Vec::new();
        let own = RawProduct { name: d.product_name.clone(), slug: d.product_slug.clone(), sku: d.sku.clone() };
        for p in d.related_products.unwrap_or_default().into_iter().chain([own]) {
            let (slug, name, sku) = (tidy(p.slug).to_lowercase(), tidy(p.name), tidy(p.sku));
            if slug.is_empty() {
                continue;
            }
            let n = *at.entry(slug.clone()).or_insert_with(|| {
                out.products.push(Product { slug, name: name.clone(), sku: String::new() });
                out.products.len() - 1
            });
            if out.products[n].sku.is_empty() {
                out.products[n].sku = sku;
            }
            if !products.contains(&n) {
                products.push(n);
            }
        }
        let kind = tidy(d.doc_type_slug).to_lowercase();
        let title = tidy(d.display_name);
        let title = match language(&id) { Some(l) if !title.contains(&l) => format!("{title} ({l})"), _ => title };
        out.docs.push(Entry { id, title, kind_name: tidy(d.doc_type), kind, group: tidy(d.sub_category_name), format: tidy(d.latest_revision_format).to_lowercase(), revision: tidy(d.latest_revision), products });
    }
    (!out.docs.is_empty()).then_some(out)
}

// ---------------------------------------------------------------- kinds

/// Where a kind of guide stands in a list, the useful ones first. From [`MORE`] on it is one that
/// only the curious open: declarations, brochures, ads, firmware.
pub fn order(kind: &str) -> u8 {
    let k = kind.trim_start_matches("dealer-").trim_start_matches("custom-");
    let has = |w: &str| k.contains(w);
    if kind == DRIVER {
        return 0;
    }
    // The words of the shop window first, or "buyers guide" would be a guide.
    let window = ["buyers", "style", "social", "promo", "sales", "brand", "photo", "image", "video", "awareness", "campaign", "agreement", "brochure", "postcard", "guidelines", "compliance", "showroom", "logo", "trifold", "ads", "roles", "communications", "infographic", "letter", "patents", "builder", "firmware-package", "driver-download", "lifestyle", "sign"];
    if window.iter().any(|w| has(w)) || k.starts_with("doc-") || k == "sdoc" {
        return MORE;
    }
    match k {
        "manual" | "instructions" => 10,
        _ if has("install") => 10,
        _ if has("wiring") || has("cabling") => 20,
        _ if has("quick") || has("qsg") => 30,
        _ if has("trouble") || has("recovery") || has("faq") || has("frequently") => 50,
        _ if has("user-guide") || has("owner") => 60,
        _ if has("data-sheet") || has("information-sheet") => 70,
        _ if has("release-notes") => 80,
        _ if has("guide") || has("setup") || has("best-practices") || has("started") || has("chart") || has("help") || has("limitation") => 40,
        _ => MORE,
    }
}
pub const MORE: u8 = 90;
pub const DRIVER: &str = "driver-manual";

/// The kind in plain words: "Installation guide".
pub fn plain_kind(kind: &str) -> String {
    let dealer = kind.trim_start_matches("dealer-");
    match dealer {
        DRIVER => "Driver manual".into(),
        "installation-guide-120v" => "Installation guide, 120 V".into(),
        "installation-guide-120v277v" => "Installation guide, 120 V and 277 V".into(),
        "professional-wiring-guide" => "Wiring guide".into(),
        "frequently-asked-questions" | "faq" => "Questions and answers".into(),
        "sdoc" => "Declaration of conformity (USA)".into(),
        "doc-europe" => "Declaration of conformity (Europe)".into(),
        "doc-united-kingdom" => "Declaration of conformity (UK)".into(),
        "doc-australia-new-zealand" => "Declaration of conformity (Australia, New Zealand)".into(),
        k if k.ends_with("data-sheet") => "Data sheet".into(),
        k => {
            let mut s = k.replace('-', " ").replace("vpn", "VPN").replace("qsg", "quick start guide").replace("dvr", "DVR").replace("acl", "ACL").replace("qr ", "QR ");
            if let Some(c) = s.get(..1).map(str::to_uppercase) {
                s.replace_range(..1, &c);
            }
            s
        }
    }
}

// ---------------------------------------------------------------- which product a device is

/// What a driver says about its device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    pub maker: String,
    pub model: String,
    pub name: String,
    pub file: String,
}

/// Why a product is the right one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Why {
    Model,
    Name,
    /// The maker describes the whole family in one: "T4 Series Touchscreen".
    Series,
}
impl Why {
    pub fn says(self) -> &'static str {
        match self {
            Why::Model => "same model",
            Why::Name => "same product",
            Why::Series => "same series",
        }
    }
}

/// The makers whose documents are on the list.
const MAKERS: &[&str] = &["control4", "snapone", "snapav", "triad", "araknis", "pakedge", "luma", "wattbox", "episode", "sunbrite", "clearview", "leaf", "binary", "wirepath", "strong", "dragonfly", "cardaccess", "neeo", "visualint", "ovrc", "sense"];
fn ours(maker: &str) -> bool {
    let m = squeeze(maker);
    !m.is_empty() && MAKERS.iter().any(|o| m.contains(o))
}

/// The brands as they are written, for the list of all guides. What stands in the name of a product decides; a name
/// without one is Control4's own list, so it is counted there.
const BRANDS: &[(&str, &str)] = &[("triad", "Triad"), ("araknis", "Araknis"), ("pakedge", "Pakedge"), ("luma", "Luma"), ("wattbox", "WattBox"), ("episode", "Episode"), ("sunbrite", "SunBriteTV"), ("clearview", "ClearView"), ("leaf", "Leaf"), ("binary", "Binary"), ("wirepath", "Wirepath"), ("strong", "Strong"), ("dragonfly", "Dragonfly"), ("cardaccess", "Card Access"), ("neeo", "Neeo"), ("visualint", "Visualint"), ("ovrc", "OvrC")];
pub fn brand(product: &str) -> &'static str {
    let words = exact_words(product);
    BRANDS.iter().find(|(w, _)| words.iter().any(|x| x.starts_with(w))).map_or("Control4", |b| b.1)
}

/// Only letters and digits, all small.
fn squeeze(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The endings that only name a color or a country.
const FINISH: &[&str] = &["B", "BL", "BLK", "W", "WH", "WHT", "S", "SN", "SS", "SL", "VB", "LA", "AL", "IV", "BI", "BR", "BG", "GG", "SW", "MB", "AU", "E", "EU", "UK", "US", "NA", "INT", "AN", "ZP", "Z", "PB", "ORB"];

static LETTERS: Lazy<Regex> = Lazy::new(|| Regex::new(r"[A-Z]").expect("a fixed pattern"));

/// One way to write dashes and spaces.
fn upright(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{ad}' => '-',
            '\u{a0}' | '\t' | '\n' => ' ',
            '®' | '™' | '"' | '\'' => ' ',
            c => c.to_ascii_uppercase(),
        })
        .collect()
}

/// The model numbers in a field that holds one or many.
fn numbers(field: &str) -> Vec<String> {
    let mut s = upright(field);
    for w in [" OR ", " AND ", " & ", " / ", "&", ";", "|", "(", ")", " - "] {
        s = s.replace(w, ",");
    }
    let mut all: Vec<String> = s.split(',').map(|n| n.trim().trim_end_matches(" SERIES").trim().to_string()).collect();
    // A list that was cut off in the middle ends with a dash: its last number is only a part.
    if field.trim_end().ends_with('-') {
        all.pop();
    }
    all.retain(|n| n.len() > 2 && LETTERS.is_match(n));
    all
}

/// A model number that says enough to go by it alone.
fn telling(core: &[&str]) -> bool {
    let all: String = core.concat();
    let digits = all.chars().any(|c| c.is_ascii_digit());
    let letters = all.chars().any(|c| c.is_ascii_alphabetic());
    letters && ((digits && all.len() >= 3) || (core.len() >= 2 && all.len() >= 5))
}

/// The pieces of a number without the "C4-" in front (and whether it was there) and the color at the end.
fn core(number: &str) -> (bool, Vec<&str>) {
    let mut p: Vec<&str> = number.split(['-', ' ']).filter(|p| !p.is_empty()).collect();
    let c4 = p.len() > 1 && p[0] == "C4";
    if c4 {
        p.remove(0);
    }
    while p.len() > 1 && FINISH.contains(&p[p.len() - 1]) && key(c4, &p[..p.len() - 1]).is_some() {
        p.pop();
    }
    (c4, p)
}
/// What a number is looked up by. "C4-KCB" is a model, "KCB" alone could be anything.
fn key(c4: bool, core: &[&str]) -> Option<String> {
    let all = core.concat();
    if telling(core) {
        Some(all)
    } else if c4 && all.len() >= 2 && all.chars().all(|c| c.is_ascii_alphanumeric()) && all != "XX" {
        Some(format!("C4-{all}"))
    } else {
        None
    }
}

/// A number of the list as a pattern: X and # stand for anything, "210/310" and "4D_8D" for either.
fn pattern(number: &str) -> Option<Regex> {
    let (_, p) = core(number);
    // What stands for anything says nothing.
    let says: Vec<&str> = p.iter().copied().filter(|p| !p.chars().all(|c| matches!(c, 'X' | '#'))).collect();
    if !telling(&says) {
        return None;
    }
    // Two X in a row are one or two letters: T5IWXX is T5IW8 and T5IW11.
    let one = |p: &str| -> String {
        let (mut out, mut run) = (String::new(), 0);
        let digits = p.chars().any(|c| c.is_ascii_digit());
        for c in p.chars().chain(['\0']) {
            if (c == 'X' && digits) || c == '#' {
                run += 1;
                continue;
            }
            if run > 0 {
                out.push_str(&format!("[A-Z0-9]{{1,{run}}}"));
                run = 0;
            }
            if c != '\0' {
                out.push_str(&regex::escape(&c.to_string()));
            }
        }
        out
    };
    let any = |p: &str| p.chars().all(|c| matches!(c, 'X' | '#'));
    let mut out = String::from("^");
    for (n, q) in p.iter().enumerate() {
        // What stands for anything at the end is a color or an option: many leave it out.
        if any(q) && p[n..].iter().all(|p| any(p)) {
            out.push_str("(?:-[A-Z0-9]{1,4})?");
            continue;
        }
        if n > 0 {
            out.push_str("-?");
        }
        if any(q) {
            out.push_str("[A-Z0-9]{1,4}");
        } else {
            let p = q;
            let either: Vec<String> = p.split(['/', '_']).filter(|a| !a.is_empty()).map(one).collect();
            out.push_str(&if either.len() > 1 { format!("(?:{})", either.join("|")) } else { either.concat() });
        }
    }
    out.push('$');
    Regex::new(&out).ok()
}

/// The words of a name without the ones a maker puts around the real one.
fn exact_words(s: &str) -> Vec<String> {
    let skip = ["control4", "c4", "snap", "one", "snapone", "driver", "the", "by"];
    upright(s).to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !skip.contains(w)).map(str::to_string).collect()
}
/// The same with one of each: "screens" is "screen".
pub fn name_words(s: &str) -> Vec<String> {
    exact_words(s).into_iter().map(|w| if w.len() > 4 && w.ends_with('s') && !w.ends_with("ss") { w[..w.len() - 1].to_string() } else { w }).collect()
}
/// A name says enough when it has some length, or a number in it ("EA-1").
fn bare_name(s: &str) -> Option<String> {
    let all = exact_words(s).concat();
    (all.len() > 3 || (all.len() == 3 && all.chars().any(|c| c.is_ascii_digit()))).then_some(all)
}
/// "Luma IP Camera X20" and "Luma X20 IP Camera": the same words, all of them, a number among them.
fn any_order(s: &str) -> Option<String> {
    let mut w = name_words(s);
    w.sort();
    (w.len() > 2 && w.iter().any(|w| w.chars().any(|c| c.is_ascii_digit()))).then(|| format!("~{}", w.join(" ")))
}

/// A family of devices with one set of guides.
struct Series {
    family: Vec<String>,
    thing: Vec<String>,
    product: usize,
}
impl Series {
    fn of(name: &str, product: usize) -> Option<Series> {
        let makers = ["triad", "episode", "luma", "leaf", "araknis", "wattbox", "pakedge", "binary"];
        let w: Vec<String> = name_words(name).into_iter().filter(|w| !makers.contains(&w.as_str())).collect();
        // "series" keeps its s: it ends like a plural.
        let at = w.iter().position(|w| w == "serie" || w == "series")?;
        let (family, thing) = (w[..at].to_vec(), w[at + 1..].to_vec());
        (!family.is_empty() && family.len() < 3 && !thing.is_empty()).then_some(Series { family, thing, product })
    }
    /// The driver's name has the family and everything the maker says it is.
    fn has(&self, words: &[String]) -> bool {
        let all = words.concat();
        let numbered = self.family.iter().any(|w| w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| c.is_ascii_alphabetic()));
        self.family.iter().all(|f| words.contains(f)) && (numbered || words.iter().any(|w| w == "serie" || w == "series")) && self.thing.iter().all(|t| all.contains(t.as_str()))
    }
}

/// The list, ready for looking up devices.
pub struct Index {
    pub list: std::sync::Arc<List>,
    exact: HashMap<String, Vec<usize>>,
    patterns: Vec<(Regex, usize)>,
    names: HashMap<String, Vec<usize>>,
    series: Vec<Series>,
    of: BTreeMap<usize, Vec<usize>>,
}

impl Index {
    pub fn new(list: std::sync::Arc<List>) -> Index {
        let mut x = Index { exact: HashMap::new(), patterns: Vec::new(), names: HashMap::new(), series: Vec::new(), of: BTreeMap::new(), list };
        let list = x.list.clone();
        for (n, p) in list.products.iter().enumerate() {
            for number in numbers(&p.sku) {
                let (c4, mut c) = core(&number);
                if number.contains(['/', '_', '#']) || c.iter().any(|p| p.contains('X')) {
                    if let Some(r) = pattern(&number) {
                        x.patterns.push((r, n));
                    }
                }
                // "C4-KCB-XX" is C4-KCB in any color.
                while c.len() > 1 && c[c.len() - 1].chars().all(|c| matches!(c, 'X' | '#')) {
                    c.pop();
                }
                if let Some(k) = key(c4, &c) {
                    x.exact.entry(k).or_default().push(n);
                }
            }
            for name in [bare_name(&p.name), any_order(&p.name)].into_iter().flatten() {
                x.names.entry(name).or_default().push(n);
            }
            x.series.extend(Series::of(&p.name, n));
        }
        for (n, d) in list.docs.iter().enumerate() {
            for p in &d.products {
                x.of.entry(*p).or_default().push(n);
            }
        }
        // One guide for 120V and 277V, and the list names only one of the two: C4-KD277 is C4-KD120 too.
        let both = |n: &usize| x.of.get(n).into_iter().flatten().any(|d| list.docs[*d].title.contains("120V/277V"));
        let mut twins: Vec<(String, usize)> = Vec::new();
        for (k, of) in &x.exact {
            let Some(other) = k.strip_suffix("277").map(|k| format!("{k}120")).or_else(|| k.strip_suffix("120").map(|k| format!("{k}277"))) else { continue };
            if !x.exact.contains_key(&other) {
                twins.extend(of.iter().copied().filter(&both).map(|n| (other.clone(), n)));
            }
        }
        for (k, n) in twins {
            x.exact.entry(k).or_default().push(n);
        }
        x
    }

    /// Every guide of the list, by brand and product, the most useful of a product first.
    pub fn all(&self) -> Vec<(&'static str, &Entry, &str)> {
        // A guide can belong to many products; its address names the one it was written for.
        let own: HashMap<&str, &str> = self.list.products.iter().map(|p| (p.slug.as_str(), p.name.as_str())).collect();
        let of = |e: &Entry| e.id.split('/').nth(1).and_then(|s| own.get(s).copied()).unwrap_or("");
        let mut out: Vec<_> = self.list.docs.iter().map(|e| (brand(of(e)), e, of(e))).collect();
        out.sort_by(|a, b| (a.0 != "Control4", a.0, a.2.to_lowercase(), a.1.order(), &a.1.title).cmp(&(b.0 != "Control4", b.0, b.2.to_lowercase(), b.1.order(), &b.1.title)));
        out
    }

    /// The products a device is, the surest first.
    pub fn products(&self, d: &Device) -> Vec<(usize, Why)> {
        let mut out: Vec<(usize, Why)> = Vec::new();
        let ours = ours(&d.maker);
        let mut add = |n: usize, why: Why| {
            if !out.iter().any(|(m, _)| *m == n) {
                out.push((n, why));
            }
        };
        let mut said = numbers(&d.model);
        if ours {
            // A name often holds the number too: "EA-5 Controller", "CORE 5".
            let name = upright(&d.name);
            let words: Vec<&str> = name.split([' ', '(', ')', ',']).filter(|w| !w.is_empty()).collect();
            for (i, w) in words.iter().enumerate() {
                if w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| c.is_ascii_alphabetic()) && w.len() > 2 && *w != "CONTROL4" {
                    said.push(w.to_string());
                } else if let Some(next) = words.get(i + 1).filter(|n| n.chars().all(|c| c.is_ascii_digit())) {
                    if w.chars().all(|c| c.is_ascii_alphabetic()) && w.len() > 2 {
                        said.push(format!("{w}{next}"));
                    }
                }
            }
        }
        for number in &said {
            let (c4, c) = core(number);
            let Some(k) = key(c4, &c) else { continue };
            // Another maker's number has to be long to be meant.
            if !ours && (k.len() < 6 || !telling(&c)) {
                continue;
            }
            for n in self.exact.get(&k).into_iter().flatten() {
                add(*n, Why::Model);
            }
            if ours && telling(&c) {
                let dashed = c.join("-");
                for (r, n) in &self.patterns {
                    if r.is_match(&dashed) {
                        add(*n, Why::Model);
                    }
                }
            }
        }
        if ours {
            for s in [&d.name, &d.model] {
                for name in [bare_name(s), any_order(s)].into_iter().flatten() {
                    for n in self.names.get(&name).into_iter().flatten() {
                        add(*n, Why::Name);
                    }
                }
            }
            let words = name_words(&d.name);
            for s in &self.series {
                if s.has(&words) {
                    add(s.product, Why::Series);
                }
            }
        }
        // Of several, the one that is called like the driver comes first.
        let words = name_words(&d.name);
        out.sort_by_key(|(n, why)| {
            let p = name_words(&self.list.products[*n].name);
            let same = p.iter().filter(|w| words.contains(w)).count();
            (*why == Why::Series, std::cmp::Reverse(same * 2), p.len())
        });
        out
    }

    /// The documents of a product.
    pub fn docs(&self, product: usize) -> impl Iterator<Item = &Entry> {
        self.of.get(&product).into_iter().flatten().map(|n| &self.list.docs[*n])
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    /// A made-up list in the shape of the real one.
    pub fn sample() -> Vec<u8> {
        let doc = |slug: &str, name: &str, sku: &str, kind: &str, kind_name: &str, format: &str| {
            json!({ "id": "1", "display_name": format!(" {name} {kind_name}"), "doc_type": kind_name, "doc_type_slug": kind, "language_slug": "english", "sub_category_name": "Example", "latest_revision_format": format, "latest_revision": "B",
                "related_products": [{ "id": "1", "name": format!(" {name}"), "slug": slug, "sku": sku }], "product_name": name, "product_slug": slug, "latest_link": format!("https://docs.control4.com/docs/product/{slug}/{kind}/english/latest") })
        };
        json!({ "success": true, "count": 9, "docs": [
            doc("example-5", "EXAMPLE 5", "C4-EXAMPLE5", "data-sheet", "Data Sheet", "pdf"),
            doc("example-5", "EXAMPLE 5", "C4-EXAMPLE5", "sdoc", "SDoC", "pdf"),
            doc("wall-dimmer", "Wall Dimmer", "C4-WD120-BL, C4-WD120-WH & C4\u{2011}WD277", "installation-guide-120v277v", "Installation Guide (120V/277V)", "pdf"),
            doc("switch-420", "420 Switch", "AN-420-SW-X-XX", "quick-start-guide", "Quick Start Guide", "pdf"),
            doc("switch-210", "210 Switch", "AN-210/310-SW-16", "user-guide", "User Guide", "pdf"),
            doc("amp", "Amp", "EA-AMP-4D_8D-XXX", "manual", "Manual", "pdf"),
            doc("chime-box", "Chime Box", "", "installation-guide", "Installation Guide", "pdf"),
            doc("everything", "Everything", "ALL", "brochure", "Brochure", "pdf"),
            doc("cut", "Cut Off", "C4-AAA1, C4-BBB2, C4-CCC-", "firmware-package", "Firmware Package", "zip"),
            doc("wired-box", "Wired Box", "C4-QCB-XX & C4-QCB-C-XX", "installation-guide", "Installation Guide", "pdf"),
            doc("t9-wall", "T9 Series In-Wall Touchscreens", "C4-T9IWXX-XX", "data-sheet", "Data Sheet", "pdf"),
            doc("t8-series-touchscreen", "T8 Series Touchscreen", "", "data-sheet", "Data Sheet", "pdf"),
            doc("reply-series", "Episode Reply Series Amplifier", "", "installation-guide", "Installation Guide", "pdf"),
            doc("ex-1", "EX-1", "C4-EX1-V2", "data-sheet", "Data Sheet", "pdf"),
            doc("x90-camera", "Luma X90 IP Camera", "", "user-guide", "User Guide", "pdf"),
            doc("keypad-dimmer", "Keypad Dimmer", "C4-KY277-BL", "installation-guide-120v277v", "Installation Guide (120V/277V)", "pdf"),
            doc("fan-277", "Fan Control 277V", "C4-FN277", "installation-guide", "Installation Guide", "pdf"),
        ] }).to_string().into_bytes()
    }
    #[test]
    fn other_languages_come_last_and_say_so() {
        let mut v: serde_json::Value = serde_json::from_slice(&sample()).unwrap();
        v["docs"][5]["latest_link"] = json!("https://docs.control4.com/docs/product/amp/manual/french-canadian/latest");
        let l = read(v.to_string().as_bytes(), 1).unwrap();
        let e = l.docs.iter().find(|e| e.id == "guide/amp/manual/french-canadian").unwrap();
        assert_eq!((e.title.as_str(), e.order()), ("Amp Manual (French Canadian)", MORE - 1));
        assert_eq!(l.docs[0].order(), 70);
    }
    fn index() -> Index {
        Index::new(Arc::new(read(&sample(), 7).unwrap()))
    }
    fn slugs(x: &Index, maker: &str, model: &str, name: &str) -> Vec<String> {
        x.products(&Device { maker: maker.into(), model: model.into(), name: name.into(), file: String::new() }).into_iter().map(|(n, _)| x.list.products[n].slug.clone()).collect()
    }

    #[test]
    fn the_same_model_however_it_is_written() {
        let x = index();
        for (model, slug) in [
            ("C4-EXAMPLE5", "example-5"),
            ("EXAMPLE5", "example-5"),
            ("Example 5", "example-5"),
            ("C4-WD120", "wall-dimmer"),
            ("C4-WD120-LA", "wall-dimmer"),
            ("C4-XX999, C4-WD277", "wall-dimmer"),
            ("C4-KY120-BL", "keypad-dimmer"),
            ("C4-KY240", ""),
            ("C4-FN120", ""),
            ("AN-420-SW-8-POE", "switch-420"),
            ("AN-420-SW-24", "switch-420"),
            ("AN-420-AP-24", ""),
            ("AN-310-SW-16", "switch-210"),
            ("AN-410-SW-16", ""),
            ("EA-AMP-8D-100", "amp"),
            ("C4-AAA1", "cut"),
            ("C4-CCC", ""),
            ("ALL", ""),
            ("C4-WD240", ""),
            ("C4-WD12", ""),
            ("C4-QCB", "wired-box"),
            ("C4-QCB-BL", "wired-box"),
            ("QCB", ""),
            ("C4-QC", ""),
            ("C4-T9IW8", "t9-wall"),
            ("C4-T9IW11-BL", "t9-wall"),
            ("C4-T9IW110", ""),
        ] {
            assert_eq!(slugs(&x, "Control4", model, "").first().map(String::as_str).unwrap_or(""), slug, "{model}");
        }
    }

    #[test]
    fn names_count_only_when_they_are_the_same() {
        let x = index();
        assert_eq!(slugs(&x, "Control4", "", "Control4 Chime Box Driver"), ["chime-box"]);
        assert_eq!(slugs(&x, "Control4", "", "EXAMPLE 5 Controller"), ["example-5"]);
        assert_eq!(slugs(&x, "Control4", "C4-EX1", "Control4 EX-1"), ["ex-1"]);
        assert_eq!(slugs(&x, "Luma Surveillance", "x90", "Luma IP Camera X90"), ["x90-camera"]);
        // A family has one set of guides, but only for what the maker says it is.
        assert_eq!(slugs(&x, "Control4", "C4-T8T10", "T8 10\" Tabletop Touch Screen"), ["t8-series-touchscreen"]);
        assert_eq!(slugs(&x, "Control4", "", "T9 8\" Tabletop Touch Screen"), Vec::<String>::new());
        assert_eq!(slugs(&x, "Episode", "EA-RPL-2D", "Reply Series 2-Channel DSP Amplifier"), ["reply-series"]);
        assert!(slugs(&x, "Episode", "", "Reply Amplifier").is_empty());
        // Words alone, or somebody else's box.
        assert!(slugs(&x, "Control4", "", "Chime").is_empty());
        assert!(slugs(&x, "Control4", "", "Chime Boxes").is_empty());
        assert!(slugs(&x, "Control4", "", "Chime Box Helper").is_empty());
        assert!(slugs(&x, "Somebody", "", "Chime Box").is_empty());
        assert!(slugs(&x, "Somebody", "WD120", "Dimmer").is_empty());
    }

    #[test]
    fn useful_kinds_first() {
        let mut kinds = vec!["sdoc", "data-sheet", "release-notes", "user-guide", "driver-manual", "installation-guide", "professional-wiring-guide", "dealer-quick-start-guide", "setup-guide", "troubleshooting"];
        kinds.sort_by_key(|k| order(k));
        assert_eq!(kinds, ["driver-manual", "installation-guide", "professional-wiring-guide", "dealer-quick-start-guide", "setup-guide", "troubleshooting", "user-guide", "data-sheet", "release-notes", "sdoc"]);
        for k in ["regulatory-compliance-statement", "doc-europe", "brochure", "postcard", "ads", "buyers-guide", "style-guide", "social-media-best-practices", "firmware-package", "connects-with-control4-guidelines"] {
            assert!(order(k) >= MORE, "{k}");
        }
        assert_eq!((plain_kind("dealer-installation-guide").as_str(), plain_kind("triad-data-sheet").as_str(), plain_kind("openvpn-guide").as_str()), ("Installation guide", "Data sheet", "OpenVPN guide"));
    }

    #[test]
    fn what_is_not_the_list_is_not_taken() {
        assert!(read(b"<html>", 0).is_none());
        assert!(read(b"{\"docs\":[]}", 0).is_none());
        let l = read(&sample(), 7).unwrap();
        assert_eq!((l.docs.len(), l.read_on, l.docs[0].id.as_str(), l.docs[0].title.as_str()), (17, 7, "guide/example-5/data-sheet", "EXAMPLE 5 Data Sheet"));
    }
}
