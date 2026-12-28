//! What can be added to a project: the location templates, the drivers this project
//! already uses, the driver files of the local library, and the devices the controller
//! has discovered on the network.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use regex::Regex;
use serde::Serialize;

use crate::model::{self, Defs};

/// One location template of the Items > Locations tab. The names and pictures are the
/// ones Composer offers; the picture is stored with the new item.
pub struct Template {
    /// `site`, `building`, `floor` or `room`.
    pub kind: &'static str,
    /// The name Composer shows (also the suggested name of the new item).
    pub name: &'static str,
    /// The picture file (same name in `locations_lg` and `locations_sm`).
    pub image: &'static str,
}

/// Composer's location templates, in its order.
pub const TEMPLATES: &[Template] = &[
    Template { kind: "site", name: "Home", image: "site.gif" },
    Template { kind: "site", name: "Work", image: "site2.gif" },
    Template { kind: "site", name: "Corporate", image: "site3.gif" },
    Template { kind: "building", name: "House", image: "house.gif" },
    Template { kind: "building", name: "Building", image: "building.gif" },
    Template { kind: "building", name: "Office", image: "office_building.gif" },
    Template { kind: "floor", name: "Main", image: "main_first_floor.gif" },
    Template { kind: "floor", name: "First", image: "main_first_floor.gif" },
    Template { kind: "floor", name: "Second", image: "second_floor.gif" },
    Template { kind: "floor", name: "Basement", image: "basement_floor.gif" },
    Template { kind: "room", name: "Theater", image: "home_theater.gif" },
    Template { kind: "room", name: "Foyer", image: "foyer_entry.gif" },
    Template { kind: "room", name: "Living", image: "living_room.gif" },
    Template { kind: "room", name: "Dining", image: "dining_room.gif" },
    Template { kind: "room", name: "Kitchen", image: "kitchen.gif" },
    Template { kind: "room", name: "Laundry", image: "laundry.gif" },
    Template { kind: "room", name: "Bathroom", image: "bathroom.gif" },
    Template { kind: "room", name: "Bedroom", image: "bedroom.gif" },
    Template { kind: "room", name: "Front", image: "frontyard2.gif" },
    Template { kind: "room", name: "Garage", image: "garage.gif" },
    Template { kind: "room", name: "Room", image: "room.gif" },
];

/// The template with this kind and name, or the plain one of that kind.
pub fn template(kind: &str, name: Option<&str>) -> Option<&'static Template> {
    let of_kind = || TEMPLATES.iter().filter(move |t| t.kind == kind);
    name.and_then(|n| of_kind().find(|t| t.name.eq_ignore_ascii_case(n)))
        .or_else(|| match kind {
            "room" => of_kind().find(|t| t.name == "Room"),
            _ => of_kind().next(),
        })
}

/// `templates`: the Locations tab.
pub fn templates() -> AreaResult {
    let mut groups: Vec<Value> = Vec::new();
    for (kind, label, parent) in [
        ("site", "Sites", "project"),
        ("building", "Buildings", "site"),
        ("floor", "Floors", "building"),
        ("room", "Rooms", "floor"),
    ] {
        let list: Vec<Value> = TEMPLATES
            .iter()
            .filter(|t| t.kind == kind)
            .map(|t| json!({ "kind": t.kind, "name": t.name, "image": t.image }))
            .collect();
        groups.push(json!({ "kind": kind, "label": label, "parent": parent, "templates": list }));
    }
    Ok(json!({ "groups": groups }))
}

/// One driver that can be added.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Driver {
    /// File name (`light_v2.c4i`, `x.c4z`): what `AddDevice` is given.
    pub file: String,
    /// Driver name.
    pub name: String,
    /// Manufacturer.
    pub manufacturer: String,
    /// Model.
    pub model: String,
    /// Who wrote it.
    pub creator: String,
    /// Version as the file states it.
    pub version: String,
    /// Last modified, as the file states it.
    pub modified: String,
    /// Control method (`lua_gen`, `ir`, ...).
    pub control: String,
    /// Proxy kinds it creates (`light_v2`, `tv`...).
    pub proxies: Vec<String>,
    /// Composer category (`Lights`, `Audio/Video`...), when the driver names one.
    pub category: String,
    /// How many devices of this project use it.
    pub used: usize,
    /// True when this project already uses it, so the file is on the controller.
    pub in_project: bool,
    /// True when the file is in the local driver library on this computer.
    pub in_library: bool,
    /// True when the controller lists the file itself.
    pub on_controller: bool,
    /// Icon name for the UI.
    pub icon: String,
    /// Set when it is made for a later OS than this controller has: that version.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub needs_os: String,
    /// Set when its file was read and has nothing in it that could work: no connection and no Lua. Such a device only
    /// stands in the tree.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub placeholder: bool,
    /// Set for the part of a device that other drivers bring along: added alone it works nothing. Says so in words.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub no_device: String,
}

fn child<'e>(e: &'e Element, name: &str) -> &'e str {
    e.child_text(name).map(str::trim).unwrap_or("")
}

/// The parts a driver makes (`light_v2`, `tv`...), each a file of its own on the controller.
pub(crate) fn parts(dd: &Element) -> Vec<String> {
    let mut proxies: Vec<String> = dd.find_all("proxies/proxy").iter().map(|p| p.text.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if proxies.is_empty() {
        proxies.extend(Some(child(dd, "proxy").to_string()).filter(|p| !p.is_empty()));
    }
    proxies
}

fn driver_from_def(file: &str, dd: &Element, defs: &Defs) -> Driver {
    let proxies = parts(dd);
    let mut category = dd
        .find_text("composer_categories/category")
        .map(|c| c.trim().to_string())
        .unwrap_or_default();
    if category.is_empty() {
        // The proxy's own definition names the category for most drivers.
        if let Some(first) = proxies.first() {
            let r = format!("{file}-{first}.c4i-1");
            if let Some(pd) = defs.get(Some(&r)) {
                category = pd
                    .find_text("composer_categories/category")
                    .map(|c| c.trim().to_string())
                    .unwrap_or_default();
            }
        }
    }
    let control = {
        let c = child(dd, "controlmethod");
        if c.is_empty() { child(dd, "control") } else { c }
    };
    let icon = model::icon("device", proxies.first().map(String::as_str).unwrap_or(control), &category).to_string();
    Driver {
        file: file.to_string(),
        name: child(dd, "name").to_string(),
        manufacturer: child(dd, "manufacturer").to_string(),
        model: child(dd, "model").to_string(),
        creator: child(dd, "creator").to_string(),
        version: child(dd, "version").to_string(),
        modified: child(dd, "modified").to_string(),
        needs_os: child(dd, "minimum_os_version").to_string(),
        control: control.to_string(),
        proxies,
        category,
        icon,
        ..Driver::default()
    }
}

/// Where driver files are on this computer: what was added under Drivers, and the drivers folder of Composer.
pub fn library_roots() -> Vec<PathBuf> {
    if let Some(p) = std::env::var_os("C4_DRIVER_LIBRARY").filter(|p| !p.is_empty()) {
        return vec![PathBuf::from(p)];
    }
    let mut v = c4_ctx::c4_core::place::drivers();
    if let Some(d) = dirs::document_dir().or_else(|| dirs::home_dir().map(|h| h.join("Documents"))) {
        v.push(d.join("Control4").join("Drivers"));
    }
    v
}

fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let le = bytes[0] == 0xff;
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).into_owned()
    }
}

fn picture_in(file: Vec<u8>, want: &str) -> Option<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).ok()?;
    let names: Vec<String> = (0..zip.len()).filter_map(|i| zip.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string()))).collect();
    let low = want.replace('\\', "/").to_ascii_lowercase();
    let base = low.rsplit('/').next().unwrap_or("").to_string();
    let picture = |n: &&String| [".png", ".gif", ".jpg", ".jpeg"].iter().any(|e| n.to_ascii_lowercase().ends_with(e));
    let ends = |tail: &str| (!tail.is_empty()).then(|| names.iter().filter(picture).find(|n| n.to_ascii_lowercase().ends_with(tail))).flatten();
    let pick = ends(&low).or_else(|| ends(&base)).or_else(|| ends("device_sm.png")).or_else(|| ends("device_sm.gif")).or_else(|| ends("device_lg.png"))?.clone();
    let mut f = zip.by_name(&pick).ok()?;
    if f.size() > 2_000_000 {
        return None;
    }
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some((pick, buf))
}

/// A driver file, from the library on this computer or else from the controller.
async fn file_bytes(ctx: &Ctx, file: &str) -> AreaResult<Option<Vec<u8>>> {
    if let Some(bytes) = library_bytes(ctx, file).await? {
        return Ok(Some(bytes));
    }
    Ok(match crate::write::rest_for(ctx).await {
        Some(rest) => rest.get_driver(file).await.ok(),
        None => None,
    })
}
const NOWHERE: &str = "The driver file is not on this computer, and the controller did not hand it out.";

/// `picture`: the driver's own small picture, from the driver file. Give an item (`id`) or a
/// driver file (`file`).
pub async fn picture(ctx: &Ctx, args: &c4_ctx::Args) -> AreaResult {
    let (file, want) = match args.opt_str("file")? {
        Some(f) => (f.to_string(), String::new()),
        None => {
            let id = args.i64("id")?;
            let items = crate::items(ctx).await?;
            let n = items.by_id(id).ok_or_else(|| crate::detail::not_found(id))?;
            let image = n.small_image.clone().or_else(|| model::resolve(&items, n).device.small_image.clone()).unwrap_or_default();
            // "c4z:<driver>/<path in it>"; anything else is a picture of Composer's own.
            let inside = image.strip_prefix("c4z:").and_then(|p| p.split_once('/')).map(|(_, p)| p.to_string()).unwrap_or_default();
            (model::driver_file(&items, n).unwrap_or_default(), inside)
        }
    };
    let none = |why: &str| Ok(json!({ "available": false, "reason": why }));
    if !file.to_ascii_lowercase().ends_with(".c4z") {
        return none("This driver has no picture of its own.");
    }
    let found = ctx
        .cached(&format!("system:picture:{file}:{want}"), Duration::from_secs(3600), || async {
            let bytes = Box::pin(file_bytes(ctx, &file)).await?.ok_or_else(|| AreaError::not_found(NOWHERE))?;
            Ok(tokio::task::spawn_blocking(move || picture_in(bytes, &want)).await.unwrap_or_default())
        })
        .await;
    let found = match found {
        Ok(f) => f,
        Err(e) if e.message == NOWHERE => return none(NOWHERE),
        Err(e) => return Err(e),
    };
    use base64::Engine;
    match found.as_ref() {
        Some((name, bytes)) => Ok(json!({ "available": true, "file": file, "name": name, "mime": mime_of(name).unwrap_or("image/png"), "data": base64::engine::general_purpose::STANDARD.encode(bytes) })),
        None => none("This driver has no picture in it."),
    }
}

/// `pictures`: many small pictures at once, for a tree or a list. `images` are the ones the rows of
/// the tree name (`c4z:<driver>/<path in it>`). Only out of the library on this computer: for one
/// that is not in it the controller would have to hand out the whole driver.
pub async fn pictures(ctx: &Ctx, images: &[String]) -> AreaResult {
    use base64::Engine;
    let (mut found, mut missing) = (Vec::new(), Vec::new());
    for image in images {
        let named = image.strip_prefix("c4z:").and_then(|p| p.split_once('/'));
        let bytes = match named {
            Some((driver, _)) => library_bytes(ctx, &format!("{driver}.c4z")).await.ok().flatten(),
            None => None,
        };
        let picture = match (bytes, named) {
            (Some(b), Some((_, path))) => {
                let path = path.to_string();
                tokio::task::spawn_blocking(move || picture_in(b, &path)).await.unwrap_or_default()
            }
            _ => None,
        };
        match picture {
            Some((name, b)) => found.push(json!({ "image": image, "mime": mime_of(&name).unwrap_or("image/png"), "data": base64::engine::general_purpose::STANDARD.encode(b) })),
            None => missing.push(image),
        }
    }
    Ok(json!({ "pictures": found, "missing": missing }))
}

/// The driver XML inside a driver file: the file itself for a `.c4i`, `driver.xml` for a `.c4z`.
fn driver_xml(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("c4z")) {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
        let names: Vec<String> = (0..zip.len())
            .filter_map(|i| zip.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
            .collect();
        let pick = names
            .iter()
            .find(|n| n.eq_ignore_ascii_case("driver.xml"))
            .or_else(|| names.iter().find(|n| n.to_ascii_lowercase().ends_with("/driver.xml")))?;
        let mut f = zip.by_name(pick).ok()?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).ok()?;
        Some(decode_text(&buf))
    } else {
        Some(decode_text(&bytes))
    }
}

struct Patterns {
    field: HashMap<&'static str, Regex>,
    proxy: Regex,
    category: Regex,
}

fn patterns() -> Patterns {
    let mut field = HashMap::new();
    for k in ["name", "manufacturer", "model", "version", "creator", "control", "controlmethod", "modified", "minimum_os_version"] {
        field.insert(k, Regex::new(&format!(r"<{k}>([^<]*)</{k}>")).expect("a fixed pattern"));
    }
    Patterns {
        field,
        proxy: Regex::new(r"<proxy(?:\s[^>]*)?>([^<]+)</proxy>").expect("a fixed pattern"),
        category: Regex::new(r"<category>([^<]+)</category>").expect("a fixed pattern"),
    }
}

fn unescape(s: &str) -> String {
    c4_ctx::c4_core::xml::unescape(s.trim())
}

/// Whether nothing can come of a device with this driver: a plain file without a connection, without Lua and without
/// settings. A packed driver (`.c4z`) can work without a connection of its own, over the internet for example. The old
/// cameras have none either: their address is a setting. Agents are no devices. None of these count.
fn nothing_in(file: &str, xml: &str) -> bool {
    let (file, xml) = (file.to_ascii_lowercase(), xml.to_ascii_lowercase());
    let works = ["<connection>", "<connection ", "<script", "lua_gen", "<property>", "<property ", ">camera<", "<camera", "agent<"];
    file.ends_with(".c4i") && !file.contains("camera") && !file.contains("_agent_") && !works.iter().any(|m| xml.contains(m))
}

fn driver_from_parsed(file: &str, dd: &Element) -> Driver {
    let mut proxies: Vec<String> = dd
        .find_all("proxies/proxy")
        .iter()
        .map(|p| p.text.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if proxies.is_empty() {
        let p = child(dd, "proxy");
        if !p.is_empty() {
            proxies.push(p.to_string());
        }
    }
    let category = dd
        .find_text("composer_categories/category")
        .map(|c| c.trim().to_string())
        .unwrap_or_default();
    let control = {
        let c = child(dd, "controlmethod");
        if c.is_empty() { child(dd, "control") } else { c }
    };
    let icon = model::icon("device", proxies.first().map(String::as_str).unwrap_or(control), &category).to_string();
    Driver {
        file: file.to_string(),
        name: child(dd, "name").to_string(),
        manufacturer: child(dd, "manufacturer").to_string(),
        model: child(dd, "model").to_string(),
        creator: child(dd, "creator").to_string(),
        version: child(dd, "version").to_string(),
        modified: child(dd, "modified").to_string(),
        needs_os: child(dd, "minimum_os_version").to_string(),
        control: control.to_string(),
        proxies,
        category,
        icon,
        in_library: true,
        ..Driver::default()
    }
}

/// What a driver file says about itself. A well-formed file is parsed; many shipped
/// drivers are not strictly well-formed XML, and for those the few fields listed here
/// are read by pattern, as the Python library does.
fn describe(file: &str, xml: &str, pats: &Patterns) -> Option<Driver> {
    if !xml.contains("<devicedata") {
        return None;
    }
    if let Ok(root) = Element::parse(xml) {
        let dd = if root.name == "devicedata" { Some(&root) } else { root.iter("devicedata").next() };
        if let Some(dd) = dd {
            return Some(Driver { placeholder: nothing_in(file, xml), ..driver_from_parsed(file, dd) });
        }
    }
    // Only the head of the file: properties, commands and connections also use <name>.
    let head_end = [
        "<config>", "<connections>", "<proxies", "<events>", "<capabilities>", "<commands>", "<conditionals>", "<states>",
    ]
    .iter()
    .filter_map(|m| xml.find(m))
    .min()
    .unwrap_or(xml.len());
    let head = &xml[..head_end];
    let get = |k: &str| {
        pats.field
            .get(k)
            .and_then(|re| re.captures(head))
            .map(|c| unescape(&c[1]))
            .unwrap_or_default()
    };
    let mut proxies: Vec<String> = pats.proxy.captures_iter(xml).map(|c| unescape(&c[1])).collect();
    proxies.dedup();
    let category = pats.category.captures(xml).map(|c| unescape(&c[1])).unwrap_or_default();
    let control = {
        let c = get("controlmethod");
        if c.is_empty() { get("control") } else { c }
    };
    let name = {
        let n = get("name");
        if n.is_empty() { model::stem(file).to_string() } else { n }
    };
    let icon = model::icon("device", proxies.first().map(String::as_str).unwrap_or(&control), &category).to_string();
    Some(Driver {
        file: file.to_string(),
        name,
        manufacturer: get("manufacturer"),
        model: get("model"),
        creator: get("creator"),
        version: get("version"),
        modified: get("modified"),
        needs_os: pats.field["minimum_os_version"].captures(xml).map(|c| unescape(&c[1])).unwrap_or_default(),
        control,
        proxies,
        category,
        icon,
        in_library: true,
        placeholder: nothing_in(file, xml),
        ..Driver::default()
    })
}

/// The version a driver is made for, when that is later than what this controller has.
pub(crate) fn too_new(ctx: &Ctx, dd: Option<&Element>) -> Option<String> {
    let needs = child(dd?, "minimum_os_version");
    newer(needs, ctx.status()["director"]["version"].as_str().unwrap_or("")).then(|| needs.to_string())
}

/// Whether a driver made for `needs` is too new for `os`. Unknown is not too new.
pub(crate) fn newer(needs: &str, os: &str) -> bool {
    let three = |v: &str| version_key(v).into_iter().chain([0; 3]).take(3).collect::<Vec<_>>();
    !needs.is_empty() && !version_key(os).is_empty() && three(needs) > three(os)
}

fn version_key(v: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in v.chars() {
        if ch.is_ascii_digit() {
            cur.push(ch);
        } else if !cur.is_empty() {
            out.push(cur.parse().unwrap_or(0));
            cur.clear();
        }
    }
    if !cur.is_empty() {
        out.push(cur.parse().unwrap_or(0));
    }
    out
}

/// One library file: where it is and what it says about itself.
#[derive(Debug, Clone)]
pub struct LibraryFile {
    /// Path on disk.
    pub path: PathBuf,
    /// What the file says about itself.
    pub driver: Driver,
}

/// What every file said about itself, so that looking again reads only the new ones.
type Known = HashMap<PathBuf, (Option<std::time::SystemTime>, u64, Option<Driver>)>;
fn known() -> &'static std::sync::Mutex<Known> {
    static KNOWN: std::sync::OnceLock<std::sync::Mutex<Known>> = std::sync::OnceLock::new();
    KNOWN.get_or_init(Default::default)
}

/// The driver files of this computer, and what was looked at for them.
#[derive(Default)]
pub struct Shelf {
    files: Vec<LibraryFile>,
    seen: c4_ctx::Seen,
}
impl std::ops::Deref for Shelf {
    type Target = Vec<LibraryFile>;
    fn deref(&self) -> &Vec<LibraryFile> {
        &self.files
    }
}

/// Every driver file in these folders and up to three folders deeper.
fn driver_files(roots: &[PathBuf], seen: &mut c4_ctx::Seen) -> Vec<(PathBuf, String)> {
    let (mut out, mut todo) = (Vec::new(), roots.iter().map(|r| (r.clone(), 0)).collect::<Vec<_>>());
    while let Some((at, deep)) = todo.pop() {
        seen.note(&at);
        for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let path = e.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
            let lower = name.to_ascii_lowercase();
            if path.is_dir() {
                if deep < 3 { todo.push((path, deep + 1)) }
            } else if lower.ends_with(".c4i") || lower.ends_with(".c4z") {
                seen.note(&path);
                out.push((path, name));
            }
        }
    }
    out
}

/// Read the driver files of this computer. The library is `<root>/<xx>/<sha>/<file>`, every version kept; the newest
/// version of each file name wins.
fn scan_library(roots: &[PathBuf]) -> Shelf {
    let mut seen = c4_ctx::Seen::default();
    let mut pats: Option<Patterns> = None;
    let mut known = known().lock().unwrap_or_else(|e| e.into_inner());
    let mut best: BTreeMap<String, LibraryFile> = BTreeMap::new();
    for (path, name) in driver_files(roots, &mut seen) {
        let lower = name.to_ascii_lowercase();
        let about = std::fs::metadata(&path).ok();
        let (at, size) = (about.as_ref().and_then(|m| m.modified().ok()), about.map_or(0, |m| m.len()));
        let said = match known.get(&path) {
            Some((t, s, d)) if *t == at && *s == size => d.clone(),
            _ => {
                let d = driver_xml(&path).and_then(|xml| describe(&name, &xml, pats.get_or_insert_with(patterns)));
                known.insert(path.clone(), (at, size, d.clone()));
                d
            }
        };
        let Some(driver) = said else { continue };
        let replace = match best.get(&lower) {
            Some(old) => version_key(&driver.version) > version_key(&old.driver.version),
            None => true,
        };
        if replace {
            best.insert(lower, LibraryFile { path, driver });
        }
    }
    Shelf { files: best.into_values().collect(), seen }
}

/// The local library.
pub async fn library(ctx: &Ctx) -> AreaResult<std::sync::Arc<Shelf>> {
    ctx.cached("system:library", Duration::from_secs(300), || async {
        tokio::task::spawn_blocking(|| scan_library(&library_roots()))
            .await
            .map_err(|e| AreaError::internal(format!("The driver library could not be read: {e}")))
    })
    .await
}
/// The same, read again when somebody copied a file into a folder by hand since. For the list a person looks at: a
/// picture of every device would ask far too often.
async fn library_now(ctx: &Ctx) -> AreaResult<()> {
    let l = library(ctx).await?;
    if !tokio::task::spawn_blocking(move || l.seen.same()).await.unwrap_or(true) {
        ctx.invalidate("system:library");
    }
    Ok(())
}

/// Drivers write the same category in more than one way. The list of drivers has each once; a device says the one of its driver.
pub fn one_category(c: &str) -> String {
    match c.trim().to_ascii_lowercase().as_str() {
        "camera" | "cameras" => "Cameras".into(),
        "lighting" | "lights" | "light" => "Lights".into(),
        "pool" | "pools" | "pool and spa" | "pool & spa" => "Pool and spa".into(),
        "av switch" | "a/v switch" | "avswitch" | "av_switch" => "A/V Switch".into(),
        // Two drivers name themselves here instead of a category.
        "genericvoiceinput" => "Voice input".into(),
        "genericdoorstation" => "Door station".into(),
        _ => c.trim().into(),
    }
}
/// Composer's category of the devices that a part makes, for a driver that does not name one.
/// Taken from the parts' own files (4.3.0); the controller's list of drivers does not say it.
fn category_of_part(part: &str) -> &'static str {
    let p = part.to_ascii_lowercase();
    let has = |all: &[&str]| all.iter().any(|a| p.starts_with(a));
    match p.as_str() {
        "fan" => "HVAC",
        "pool" => "Pool",
        "doorstation" | "intercom" => "Communications",
        "camera" => "Cameras",
        "lock" => "Security",
        _ if has(&["camera_ip", "nvr"]) => "Cameras",
        _ if has(&["security", "standalonesecurity"]) => "Security",
        _ if has(&["contactsingle", "control4_contactsingle"]) => "Sensors",
        _ if has(&["thermostat", "control4_thermostat", "standalonethermostat"]) => "Comfort",
        _ if has(&["light", "din_rail", "lutron", "vantage", "outlet_", "gateway_usb_lutron", "keypad_gateway_lutron", "bus_power", "load_controller"]) => "Lights",
        _ if has(&["blind", "relay", "control4_relay", "screen", "fireplace"]) => "Motorization",
        _ if has(&["uidevice", "uibutton", "keypad", "puck_keypad", "control4_sr", "control4_keypad", "doorstation"]) => "User Interface",
        _ if has(&["controller", "control4_iox", "control4_contactrelay", "control4_wireless", "cardaccess"]) => "Controllers",
        _ if has(&[
            "tv", "dvd", "avswitch", "aswitch", "amplifier", "tuner", "media", "receiver", "ipod", "disc", "rf_", "cable", "satellite", "dvr", "vcr", "cd", "plasma", "projector",
            "control4_modulator", "control4_digitalaudio", "video", "audio", "uimedia",
        ]) =>
        {
            "Audio/Video"
        }
        _ => "",
    }
}

/// The driver files the controller has, as its own web service lists them, without the agents.
/// It leaves out a driver whose `driver.xml` begins with an XML declaration (3.4.2 and 4.3.0).
async fn on_controller(ctx: &Ctx) -> AreaResult<std::sync::Arc<Vec<Driver>>> {
    ctx.cached(ON_CONTROLLER, Duration::from_secs(60), || async {
        let rest = crate::write::rest_for(ctx).await.ok_or_else(|| AreaError::conflict("There is no controller, or no certificate, to ask for its own driver files."))?;
        let mut out = Vec::new();
        for parts in [false, true] {
            let list = rest.list_drivers(false, parts).await?;
            out.extend(list.as_array().into_iter().flatten().filter_map(listed));
        }
        Ok(out)
    })
    .await
}
/// Where that list is kept: not with the things that every change of the project drops (`system:`),
/// only until a driver file is copied to the controller.
pub(crate) const ON_CONTROLLER: &str = "system-files:controller";

/// One row of the controller's own list.
pub(crate) fn listed(row: &Value) -> Option<Driver> {
    let t = |k: &str| match &row[k] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let proxies: Vec<String> = row["proxies"].as_array().into_iter().flatten().filter_map(|p| p["proxy"].as_str()).map(str::to_string).collect();
    let control = if t("controlMethod").is_empty() { t("control") } else { t("controlMethod") };
    // `category` of a row is not Composer's category but the part again.
    let part = proxies.first().cloned().unwrap_or_else(|| t("control"));
    let category = category_of_part(&part).to_string();
    let icon = model::icon("device", &part, &category).to_string();
    Some(Driver {
        file: Some(t("filename")).filter(|f| !f.is_empty())?,
        name: t("name"),
        manufacturer: t("manufacturer"),
        model: t("model"),
        creator: t("creator"),
        version: t("version"),
        modified: t("modified"),
        control,
        proxies,
        category,
        icon,
        on_controller: true,
        ..Driver::default()
    })
}

/// Every driver that can be offered: the ones this project uses, the ones in the library, and
/// those of the controller's own list when it is given.
pub async fn all_drivers(ctx: &Ctx, controller: &[Driver]) -> AreaResult<Vec<Driver>> {
    let items = crate::items(ctx).await?;
    let defs = Defs::new(&items);
    let mut by_file: BTreeMap<String, Driver> = BTreeMap::new();
    for n in items.all() {
        let standalone_proxy =
            n.item_type == t::PROXY && items.by_id(n.parent).is_some_and(|p| p.item_type != t::DRIVER);
        if n.item_type != t::DRIVER && !standalone_proxy {
            continue;
        }
        let Some(file) = n.driver_file.clone() else { continue };
        let Some(dd) = defs.of(n) else { continue };
        let e = by_file
            .entry(file.to_ascii_lowercase())
            .or_insert_with(|| driver_from_def(&file, dd, &defs));
        e.used += 1;
        e.in_project = true;
    }
    for lf in library(ctx).await?.iter() {
        match by_file.get_mut(&lf.driver.file.to_ascii_lowercase()) {
            Some(d) => {
                d.in_library = true;
                d.placeholder = lf.driver.placeholder;
            }
            None => {
                by_file.insert(lf.driver.file.to_ascii_lowercase(), lf.driver.clone());
            }
        }
    }
    for c in controller {
        by_file.entry(c.file.to_ascii_lowercase()).and_modify(|d| d.on_controller = true).or_insert_with(|| c.clone());
    }
    let os = ctx.status()["director"]["version"].as_str().unwrap_or("").to_string();
    // Agents are added in the Agents view, not as devices.
    let mut out: Vec<Driver> = by_file
        .into_values()
        .filter(|d| d.category != "Agents" && !d.file.to_ascii_lowercase().starts_with("control4_agent"))
        .map(|mut d| {
            if d.name.is_empty() {
                d.name = model::stem(&d.file).to_string();
            }
            if !newer(&d.needs_os, &os) {
                d.needs_os.clear();
            }
            if d.category.is_empty() {
                d.category = d.proxies.first().map_or("", |p| category_of_part(p)).to_string();
            }
            d.category = one_category(&d.category);
            d.no_device = c4_ctx::c4_core::drivers::no_device_behind(&d.file).unwrap_or_default();
            d
        })
        .collect();
    out.sort_by_key(|d| (d.name.to_lowercase(), d.file.to_lowercase()));
    Ok(out)
}

/// `drivers`: the My Drivers and Search tabs. `q` filters by words in the name, maker,
/// model or file; `category`, `proxy`, `manufacturer` and `control` narrow further;
/// `source` is `all`, `project`, `library`, `controller`, or `here` for the project and the
/// library together: what is known at once, without asking the controller for its list.
pub async fn drivers(ctx: &Ctx, args: &c4_ctx::Args) -> AreaResult {
    let q = args.str_or("q", "")?.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let source = args.str_or("source", "all")?;
    let want = |key: &str| -> AreaResult<Option<String>> {
        Ok(args.opt_str(key)?.map(str::trim).filter(|v| !v.is_empty()).map(str::to_lowercase))
    };
    let (category, proxy, maker, control) = (want("category")?, want("proxy")?, want("manufacturer")?, want("control")?);
    let (controller, why) = match source {
        "all" | "controller" => match on_controller(ctx).await {
            Ok(list) => (Some(list), None),
            Err(e) if source == "controller" => return Err(e),
            Err(e) => (None, Some(e.message)),
        },
        "here" | "project" | "library" => (None, None),
        _ => return Err(AreaError::bad_request("source is all, here, project, library or controller.")),
    };
    library_now(ctx).await?;
    let all = all_drivers(ctx, controller.as_ref().map_or(&[], |c| c.as_slice())).await?;
    let total = all.len();
    let mut facets: [std::collections::BTreeSet<String>; 4] = Default::default();
    for d in &all {
        for (i, v) in [&d.category, &d.manufacturer, &d.control].into_iter().enumerate() {
            if !v.is_empty() {
                facets[i].insert(v.clone());
            }
        }
        facets[3].extend(d.proxies.iter().cloned());
    }
    let rows: Vec<&Driver> = all
        .iter()
        .filter(|d| match source {
            "project" => d.in_project,
            "library" => d.in_library,
            "controller" => d.on_controller,
            _ => true,
        })
        .filter(|d| {
            let hay = format!("{} {} {} {}", d.name, d.manufacturer, d.model, d.file).to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .filter(|d| category.as_ref().is_none_or(|c| d.category.to_lowercase() == one_category(c).to_lowercase()))
        .filter(|d| maker.as_ref().is_none_or(|c| d.manufacturer.to_lowercase() == *c))
        .filter(|d| control.as_ref().is_none_or(|c| d.control.to_lowercase() == *c))
        .filter(|d| proxy.as_ref().is_none_or(|c| d.proxies.iter().any(|p| p.to_lowercase() == *c)))
        .collect();
    Ok(json!({
        "total": total,
        "count": rows.len(),
        "library": library_roots().iter().any(|r| r.is_dir()),
        "controller_error": why,
        "categories": facets[0],
        "manufacturers": facets[1],
        "controls": facets[2],
        "proxies": facets[3],
        "drivers": rows,
    }))
}

/// `driver_info`: what one driver file says about itself, for the Info window.
pub async fn driver_info(ctx: &Ctx, file: &str) -> AreaResult {
    let all = all_drivers(ctx, &[]).await?;
    let known = all.iter().find(|d| d.file.eq_ignore_ascii_case(file));
    if let Some(d) = known.filter(|d| d.in_project || d.in_library) {
        return Ok(json!({ "driver": d, "source": if d.in_project { "project" } else { "library" } }));
    }
    // Not used here and not in the library: ask the controller for the file it has. Its list of
    // drivers says less, for example not for which version one is made.
    let d = crate::director(ctx).await?;
    let r = d.get_project_c4i(Some(file)).await?.check()?;
    let found = r.root.iter("devicedata").next().cloned();
    match found {
        Some(dd) => {
            let items = crate::items(ctx).await?;
            let mut driver = driver_from_def(file, &dd, &Defs::new(&items));
            driver.needs_os = too_new(ctx, Some(&dd)).unwrap_or_default();
            driver.on_controller = true;
            Ok(json!({ "driver": driver, "source": "controller" }))
        }
        None => Err(AreaError::not_found(format!(
            "The driver file {file} is not in this project, not in the library, and the controller does not have it."
        ))),
    }
}

/// The bytes of a library file, newest version, for installing it on the controller.
pub async fn library_bytes(ctx: &Ctx, file: &str) -> AreaResult<Option<Vec<u8>>> {
    let lib = library(ctx).await?;
    match lib.iter().find(|f| f.driver.file.eq_ignore_ascii_case(file)) {
        Some(f) => Ok(Some(tokio::fs::read(&f.path).await?)),
        None => Ok(None),
    }
}

fn field<'e>(e: &'e Element, names: &[&str]) -> &'e str {
    for n in names {
        if let Some(v) = e.child_text(n).map(str::trim).filter(|v| !v.is_empty()) {
            return v;
        }
        if let Some(v) = e.attr(n).map(str::trim).filter(|v| !v.is_empty()) {
            return v;
        }
    }
    ""
}

/// `discovered`: the devices the controller has found on the network (SDDP and the other
/// discovery kinds it reports), for the Discovered tab.
pub async fn discovered(ctx: &Ctx) -> AreaResult {
    let d = crate::director(ctx).await?;
    let r = d.get_discovered_devices().await?.check()?;
    let mut devices = Vec::new();
    let top = r.root.find("discovered").unwrap_or(&r.root);
    for group in &top.children {
        let kind = match group.name.as_str() {
            "sddpdevices" => "SDDP",
            "upnpdevices" => "UPnP",
            "dddpdevices" => "DDDP",
            "zwavedevices" => "Z-Wave",
            other => other,
        };
        for dev in &group.children {
            let driver = field(dev, &["driver"]);
            // One entry each, or all of them as one text.
            let proxies: Vec<String> = dev
                .find("proxies")
                .into_iter()
                .flat_map(|p| p.children.iter().map(|c| c.text.as_str()).chain(p.text.split(',')))
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            let device_id = field(dev, &["deviceid"]).parse::<i64>().ok().filter(|id| *id > 0);
            devices.push(json!({
                "kind": kind,
                "uuid": field(dev, &["uuid"]),
                "host": field(dev, &["host", "hostname"]),
                "address": field(dev, &["address", "ip"]),
                "type": field(dev, &["devicetype", "type"]),
                "manufacturer": field(dev, &["manufacturer"]),
                "model": field(dev, &["model"]),
                "driver": driver,
                "primary_proxy": field(dev, &["primary_proxy"]),
                "proxies": proxies,
                "device_id": device_id,
            }));
        }
    }
    Ok(json!({ "count": devices.len(), "devices": devices }))
}

/// The text of an RTF file: paragraphs, tabs and special characters; what is not shown is left out.
pub(crate) fn rtf_to_text(rtf: &str) -> String {
    const HIDDEN: &[&str] = &[
        "fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "listtable", "listoverridetable", "rsidtbl", "xmlnstbl", "themedata", "datastore", "latentstyles", "generator", "header", "footer",
        "headerl", "headerr", "footerl", "footerr", "nonshppict", "filetbl", "revtbl",
    ];
    // What the bytes 0x80 to 0x9f mean on Windows.
    const NAMED: &str = "\u{20ac} \u{201a}\u{192}\u{201e}\u{2026}\u{2020}\u{2021}\u{2c6}\u{2030}\u{160}\u{2039}\u{152} \u{17d}  \u{2018}\u{2019}\u{201c}\u{201d}\u{2022}\u{2013}\u{2014}\u{2dc}\u{2122}\u{161}\u{203a}\u{153} \u{17e}\u{178}";
    let mut out = String::new();
    // For every open group: whether it is hidden, and how many characters stand in for a \u.
    let mut groups = vec![(false, 1usize)];
    let mut skip = 0usize;
    let all: Vec<char> = rtf.chars().collect();
    let mut i = 0;
    while i < all.len() {
        let c = all[i];
        i += 1;
        let (hidden, stand_ins) = *groups.last().unwrap_or(&(false, 1));
        let mut say = |t: &str, skip: &mut usize| if *skip > 0 { *skip -= 1 } else if !hidden { out.push_str(t) };
        match c {
            '{' => { skip = 0; groups.push((hidden, stand_ins)) }
            '}' => { skip = 0; if groups.len() > 1 { groups.pop(); } }
            '\r' | '\n' => {}
            '\\' => {
                let Some(&n) = all.get(i) else { break };
                if !n.is_ascii_alphabetic() {
                    i += 1;
                    match n {
                        '*' => if let Some(g) = groups.last_mut() { g.0 = true },
                        '\'' => {
                            let byte = all.get(i..i + 2).and_then(|h| u8::from_str_radix(&h.iter().collect::<String>(), 16).ok()).unwrap_or(b' ');
                            i += 2;
                            let ch = if (0x80..0xa0).contains(&byte) { NAMED.chars().nth(byte as usize - 0x80).unwrap_or(' ') } else { byte as char };
                            say(ch.encode_utf8(&mut [0; 4]), &mut skip);
                        }
                        '~' => say(" ", &mut skip),
                        '_' => say("-", &mut skip),
                        '\\' | '{' | '}' => say(n.encode_utf8(&mut [0; 4]), &mut skip),
                        '\n' | '\r' => say("\n", &mut skip),
                        _ => {}
                    }
                    continue;
                }
                let from = i;
                while all.get(i).is_some_and(|c| c.is_ascii_alphabetic()) { i += 1 }
                let word: String = all[from..i].iter().collect();
                let from = i;
                if all.get(i) == Some(&'-') { i += 1 }
                while all.get(i).is_some_and(|c| c.is_ascii_digit()) { i += 1 }
                let number: Option<i64> = all[from..i].iter().collect::<String>().parse().ok();
                if all.get(i) == Some(&' ') { i += 1 }
                match word.as_str() {
                    "par" | "line" | "row" | "sect" | "page" => say("\n", &mut skip),
                    "tab" | "cell" => say("\t", &mut skip),
                    "bullet" => say("\u{2022}", &mut skip),
                    "emdash" | "endash" => say("-", &mut skip),
                    "lquote" | "rquote" => say("'", &mut skip),
                    "ldblquote" | "rdblquote" => say("\"", &mut skip),
                    "uc" => if let Some(g) = groups.last_mut() { g.1 = number.unwrap_or(1).max(0) as usize },
                    "u" => {
                        let n = number.unwrap_or(32);
                        let ch = u32::try_from(if n < 0 { n + 65536 } else { n }).ok().and_then(char::from_u32).unwrap_or(' ');
                        say(ch.encode_utf8(&mut [0; 4]), &mut skip);
                        skip = stand_ins;
                    }
                    w if HIDDEN.contains(&w) => if let Some(g) = groups.last_mut() { g.0 = true },
                    _ => {}
                }
            }
            c => say(c.encode_utf8(&mut [0; 4]), &mut skip),
        }
    }
    // Never more than one empty line.
    let mut text = String::new();
    for line in out.lines().map(str::trim) {
        if !line.is_empty() || !text.ends_with("\n\n") { text.push_str(line); text.push('\n') }
    }
    text.trim().to_string()
}

fn mime_of(path: &str) -> Option<&'static str> {
    let p = path.to_ascii_lowercase();
    Some(if p.ends_with(".png") {
        "image/png"
    } else if p.ends_with(".jpg") || p.ends_with(".jpeg") {
        "image/jpeg"
    } else if p.ends_with(".gif") {
        "image/gif"
    } else if p.ends_with(".svg") {
        "image/svg+xml"
    } else {
        return None;
    })
}

/// The page with its own pictures inside it, so it can be shown without any other request. `pattern` finds the address of a
/// picture: what stands before it, the address, what stands after it.
fn with_pictures(page: &str, pattern: &str, dir: &str, names: &[String], read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> String {
    use base64::Engine as _;
    let src = Regex::new(pattern).expect("a fixed pattern");
    let mut budget: usize = 6 * 1024 * 1024;
    let mut out = String::with_capacity(page.len());
    let mut last = 0;
    for c in src.captures_iter(page) {
        let m = c.get(0).expect("the whole match");
        out.push_str(&page[last..m.start()]);
        last = m.end();
        let target = &c[2];
        // A picture from somewhere else is not fetched: the page stays offline.
        let local = !target.contains(':') && !target.starts_with("//");
        let data = local.then(|| tidy(dir, target)).and_then(|full| names.iter().find(|n| n.eq_ignore_ascii_case(&full))).cloned().and_then(|n| mime_of(&n).zip(read(&n))).filter(|(_, b)| b.len() <= budget);
        match data {
            Some((mime, b)) => {
                budget -= b.len();
                out.push_str(&format!("{}data:{mime};base64,{}{}", &c[1], base64::engine::general_purpose::STANDARD.encode(b), &c[3]));
            }
            None => out.push_str(m.as_str()),
        }
    }
    out.push_str(&page[last..]);
    out
}
/// Where a page in the folder `dir` finds `./img/a.png` or `../a.png`, as a name in the driver file.
fn tidy(dir: &str, target: &str) -> String {
    let target = target.replace("%20", " ").replace('\\', "/");
    let mut at: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in target.split(['?', '#']).next().unwrap_or("").split('/') {
        match p { "" | "." => {} ".." => { at.pop(); } p => at.push(p) }
    }
    at.join("/")
}

fn read_doc(bytes: Vec<u8>) -> Option<Value> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
        .collect();
    let mut read = |name: &str| -> Option<Vec<u8>> {
        let mut f = zip.by_name(name).ok()?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).ok()?;
        Some(buf)
    };
    // The driver says where its documentation is; older ones keep it in a few usual places.
    let xml_name = names.iter().find(|n| n.eq_ignore_ascii_case("driver.xml"))?.clone();
    let xml = decode_text(&read(&xml_name)?);
    let stated = Regex::new(r#"<documentation[^>]*\sfile="([^"]+)""#)
        .expect("a fixed pattern")
        .captures(&xml)
        .map(|c| c[1].replace('\\', "/"));
    let find = |want: &str| names.iter().find(|n| n.eq_ignore_ascii_case(want)).cloned();
    // Newer drivers ship the text as Markdown next to a script page that only displays it.
    for md in ["www/documentation.md", "www/documentation/documentation.md", "documentation.md"] {
        if let Some(n) = find(md) {
            let text = decode_text(&read(&n)?);
            let dir = n.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
            return Some(json!({ "kind": "markdown", "path": n, "content": with_pictures(&text, r"(!\[[^\]]*\]\(\s*)([^)\s]+)()", &dir, &names, &mut read) }));
        }
    }
    let usual = ["www/documentation.html", "www/documentation/index.html", "www/documentation.rtf", "documentation.rtf", "www/documentation/documentation.rtf"];
    let mut picked = None;
    for want in stated.iter().map(String::as_str).chain(usual) {
        let Some(n) = find(want) else { continue };
        let body = decode_text(&read(&n)?);
        // A page that is only a script shell shows nothing without running it: skip it.
        if n.to_ascii_lowercase().ends_with(".html") && body.contains("<noscript>") && body.len() < 6000 {
            continue;
        }
        picked = Some((n, body));
        break;
    }
    let (pick, body) = picked?;
    if pick.to_ascii_lowercase().ends_with(".rtf") {
        return Some(json!({ "kind": "text", "path": pick, "content": rtf_to_text(&body) }));
    }
    let dir = pick.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
    let html = with_pictures(&body, r#"(?i)(src\s*=\s*")([^"]+)(")"#, &dir, &names, &mut read);
    Some(json!({ "kind": "html", "path": pick, "content": html }))
}

/// `driver_doc`: a driver's own documentation page, read out of the driver file in the
/// local library (the Director does not serve it). Pictures of the page are put inside it.
pub async fn driver_doc(ctx: &Ctx, file: &str) -> AreaResult {
    if !file.to_ascii_lowercase().ends_with(".c4z") {
        return Ok(json!({ "file": file, "available": false, "reason": "This kind of driver file (.c4i) carries no documentation page." }));
    }
    let Some(bytes) = Box::pin(file_bytes(ctx, file)).await? else {
        return Ok(json!({ "file": file, "available": false, "reason": NOWHERE }));
    };
    let doc = tokio::task::spawn_blocking(move || read_doc(bytes))
        .await
        .map_err(|e| AreaError::internal(format!("The driver file could not be read: {e}")))?;
    match doc {
        Some(mut d) => {
            d["file"] = json!(file);
            d["available"] = json!(true);
            Ok(d)
        }
        None => Ok(json!({ "file": file, "available": false, "reason": "This driver file has no documentation page in it." })),
    }
}

#[cfg(test)]
pub(crate) fn describe_for_test(file: &str, xml: &str) -> Option<Driver> {
    describe(file, xml, &patterns())
}

/// A file a person added lies in Composer's own folder, Control4's in the usual one: the search knows both, the newest once.
#[cfg(test)]
#[test]
fn the_library_is_read_from_every_folder() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let put = |at: &std::path::Path, file: &str, name: &str, version: u32| {
        std::fs::create_dir_all(at).unwrap();
        std::fs::write(at.join(file), format!("<devicedata><name>{name}</name><manufacturer>Made Up</manufacturer><model>X</model><version>{version}</version><proxies><proxy>light_v2</proxy></proxies></devicedata>")).unwrap();
    };
    put(a.path(), "mine.c4i", "Mine", 1);
    put(a.path(), "both.c4i", "Both, new", 7);
    put(&b.path().join("ab").join("cdef"), "both.c4i", "Both, old", 3);
    put(&b.path().join("ab"), "theirs.c4i", "Theirs", 1);
    let roots = [a.path().to_path_buf(), b.path().to_path_buf(), a.path().join("is not there")];
    let mut names: Vec<String> = scan_library(&roots).iter().map(|f| f.driver.name.clone()).collect();
    names.sort();
    assert_eq!(names, ["Both, new", "Mine", "Theirs"]);
    // A file copied into a folder by hand is seen, also in one that was not there before; and when it goes again.
    let same = || scan_library(&roots).seen;
    let before = same();
    assert!(before.same());
    put(&roots[2], "late.c4i", "Late", 1);
    assert!(!before.same());
    let before = same();
    std::fs::remove_file(roots[2].join("late.c4i")).unwrap();
    assert!(!before.same());
}
