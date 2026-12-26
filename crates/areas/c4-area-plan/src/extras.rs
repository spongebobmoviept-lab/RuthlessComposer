//! Extras that ride with the system. The floor-plan layout, the rack and port maps, the labels and the
//! plan reference are things a plan keeps that a Control4 project cannot: the controller strips any custom
//! tag put elsewhere in the project. So they travel inside the one field it does keep byte-for-byte, the
//! project's `project_info`, as a namespaced tab of its own ([`TAB`]). A computer that connects to the
//! controller pulls them straight out of it, with no plan file brought along ([`pull_extras`]).
//!
//! [`gather`] reads the compact, text-sized subset out of a plan; [`embed`] puts it into a `project_info`
//! block beside the dealer's real Information tabs, replacing an older copy, never touching the rest;
//! [`extract`] reads it back. [`fit`] keeps the block small: when a house has more than fits, the biggest
//! parts become a manifest that says how many there are.
//!
//! The drawings themselves (the floor-plan images) are too big for `project_info`, so they do not go in the
//! block: they ride on the controller's own storage, in a fixed namespaced folder ([`CONTROLLER_DIR`]). On a
//! push the bytes are put there with the REST file service, and the block carries only a small manifest of
//! which drawings rode and the hash of each ([`Extras::files`]); on connect [`pull_extras`] fetches the ones
//! the computer does not already have into the blueprint folder, so the plans show with no file brought
//! along. The block write still goes through the system area, which owns `project_info` and reads every
//! change back to confirm it.

use crate::keep::{self, Shelf};
use crate::ports::Kind;
use crate::writer::{list, st};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::c4_core::ControllerRest;
use c4_ctx::{json, AreaResult, Ctx, Value};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

/// The shape of the block. A reader that finds another number knows it is newer than it understands.
pub const SCHEMA: u32 = 1;
/// The tab our block lives in, inside `project_info`, beside the dealer's own Information tabs.
pub const TAB: &str = "C4XTRAS";
/// The one entry under that tab, the JSON as text.
pub const ENTRY: &str = "data";
/// Keep the whole block under this. `project_info` round-trips to about 20 KB; this leaves room for the
/// dealer's own tabs. A house with more than fits stores a manifest and the smallest useful part (see [`fit`]).
pub const CAP: usize = 16 * 1024;

/// Where the drawing files ride on the controller: a fixed, namespaced folder under `/media`, which the
/// controller keeps and whose web service may write (most of its disk answers 403). One level deep, like the
/// backup's own scratch folder, so the single `PUT ?filetype=directory` that [`ControllerRest::put_file`]
/// makes is enough. Nothing is ever written outside it, and every name in it is a plain file name.
pub const CONTROLLER_DIR: &str = "/media/composer-extras";
/// The most one floor plan may be to ride on the controller. A bigger one stays in the plan file and is
/// reported, so the screen can tell the person why it did not go.
pub const MAX_FILE: u64 = 10 << 20;
/// The most all the floor plans together may be. A controller's storage is small.
pub const MAX_TOTAL: u64 = 50 << 20;

/// Which plan this is, so a computer that pulls it knows what it got.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlanRef {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub house: String,
    /// When it was written there, in milliseconds. Zero in a block from before this was kept.
    #[serde(default, skip_serializing_if = "none_yet")]
    pub at: i64,
}
fn none_yet(at: &i64) -> bool {
    *at == 0
}
impl PlanRef {
    fn is_empty(&self) -> bool {
        self.name.is_empty() && self.house.is_empty()
    }
}

/// The structured extras of one system. Every list is kept as it stands in the plan, so it reads back the
/// same. `overflow` names the parts that were too big to carry and says how many there are; their lists are
/// then empty and the data waits in the plan file or in PHASE 2.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Extras {
    /// The sentinel and version, stored as `c4xtras`. Zero means there is no block.
    #[serde(rename = "c4xtras", default)]
    pub schema: u32,
    #[serde(default, skip_serializing_if = "PlanRef::is_empty")]
    pub plan: PlanRef,
    /// The floor plans: where each room and device sits, and which drawing file (its name only, not the
    /// drawing itself). The layout is in scope; the drawing images are PHASE 2.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blueprints: Vec<Value>,
    /// The racks: what stands in which space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub racks: Vec<Value>,
    /// The devices that carry ports, outlets, PoE or printed labels of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<Value>,
    /// The network and power cables: what is plugged into which port or outlet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cables: Vec<Value>,
    /// Parts left out because the block would be too big: the name of each, and how many there are.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overflow: BTreeMap<String, usize>,
    /// The drawing files that ride on the controller: the file name a plan calls each by, and the size and
    /// hash of its bytes. The layout and these names are in `blueprints`; this says which of those drawings'
    /// bytes are stored on the controller (under [`CONTROLLER_DIR`]) and lets a connecting computer fetch and
    /// check them ([`pull_extras`]). Empty until a push stored them (PHASE 1 carried only the names).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, FileRef>,
}

/// One drawing that rides on the controller: how big it is and the hash of its bytes. The bytes live at
/// `CONTROLLER_DIR/<name>`, where `<name>` is the file name the plan calls the drawing by.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileRef {
    pub bytes: usize,
    pub sha256: String,
}

/// A drawing that did not ride, and why (it stays in the plan file), so the screen can tell the person.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Skip {
    pub file: String,
    pub bytes: u64,
    pub why: String,
}

impl Extras {
    /// A block was found and understood.
    pub fn present(&self) -> bool {
        self.schema != 0
    }
}

/// The device-level extras a plan keeps that a project does not.
const DEVICE_KEYS: [&str; 5] = ["ports", "outlets", "poe", "labels", "watts"];

/// The compact, text-sized subset of a plan that should ride with the system. `name`: what the plan is kept
/// under on this computer, so a computer that pulls it can keep it under the same name.
pub fn gather(plan: &Value, name: &str) -> Extras {
    let devices = list(&plan["devices"]).iter().filter_map(|d| {
        let has: Vec<(&str, &Value)> = DEVICE_KEYS.iter().filter_map(|k| (!d[*k].is_null()).then(|| (*k, &d[*k]))).collect();
        if has.is_empty() {
            return None;
        }
        let mut o = serde_json::Map::new();
        o.insert("name".into(), json!(st(d, "name")));
        let room = st(d, "room");
        if !room.is_empty() {
            o.insert("room".into(), json!(room));
        }
        for (k, v) in has {
            o.insert(k.into(), v.clone());
        }
        Some(Value::Object(o))
    });
    // Only the network and power cables make the ports-and-outlets map; the rest are the project's own bindings.
    let cables = list(&plan["cables"]).iter().filter(|c| Kind::of(&st(c, "kind")).is_some()).cloned().collect();
    Extras {
        schema: SCHEMA,
        plan: PlanRef { name: name.trim().to_string(), house: st(plan, "house"), at: 0 },
        blueprints: list(&plan["blueprints"]).to_vec(),
        racks: list(&plan["racks"]).to_vec(),
        ports: devices.collect(),
        cables,
        overflow: BTreeMap::new(),
        files: BTreeMap::new(),
    }
}

fn bytes(v: &[Value]) -> usize {
    serde_json::to_string(v).map_or(0, |s| s.len())
}

/// The extras as they would actually be embedded at this cap: as long as the whole thing is too big, the
/// biggest of the four lists is dropped and written into `overflow` with its count, the plan reference always
/// kept. So the field stays small and valid even for a house that has more than fits.
pub fn fit(extras: &Extras, cap: usize) -> Extras {
    let mut e = extras.clone();
    e.schema = SCHEMA;
    e.overflow = BTreeMap::new();
    let size = |e: &Extras| serde_json::to_string(e).map_or(0, |s| s.len());
    while size(&e) > cap {
        let biggest = [
            ("blueprints", e.blueprints.len(), bytes(&e.blueprints)),
            ("racks", e.racks.len(), bytes(&e.racks)),
            ("ports", e.ports.len(), bytes(&e.ports)),
            ("cables", e.cables.len(), bytes(&e.cables)),
        ]
        .into_iter()
        .filter(|(_, n, _)| *n > 0)
        .max_by_key(|(_, _, b)| *b);
        let Some((name, count, _)) = biggest else { break };
        e.overflow.insert(name.to_string(), count);
        match name {
            "blueprints" => e.blueprints.clear(),
            "racks" => e.racks.clear(),
            "ports" => e.ports.clear(),
            "cables" => e.cables.clear(),
            _ => {}
        }
    }
    e
}

fn is_ours(c: &Element) -> bool {
    c.name == "tab" && c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(TAB))
}

/// Our tab, with the JSON as the text of its one entry.
fn block(data: &str) -> Element {
    let mut entry = Element::new("entry");
    entry.attrs = vec![("name".into(), ENTRY.into()), ("type".into(), "TEXT".into()), ("default".into(), String::new())];
    entry.text = data.to_string();
    let mut tab = Element::new("tab");
    tab.attrs = vec![("name".into(), TAB.into()), ("position".into(), "LAST".into())];
    tab.children = vec![entry];
    tab
}

/// Put the extras into a `project_info` block, under [`CAP`]. An older copy of our tab is replaced, so writing
/// twice never leaves two; every other tab the dealer filled in is kept as it stands. `info` is the project's
/// current `project_info` (empty or of another shape is treated as a fresh one).
pub fn embed(info: &Element, extras: &Extras) -> Element {
    embed_capped(info, extras, CAP)
}

/// [`embed`] with the cap given, for tests.
pub fn embed_capped(info: &Element, extras: &Extras, cap: usize) -> Element {
    let mut info = if info.name == "project_info" { info.clone() } else { Element::new("project_info") };
    info.children.retain(|c| !is_ours(c));
    let data = serde_json::to_string(&fit(extras, cap)).unwrap_or_default();
    info.children.push(block(&data));
    info
}

/// Read our block out of a `project_info` (or a block that holds one). Empty extras when there is none, or when
/// what stands there is not ours: a plain system is no error.
pub fn extract(info: &Element) -> Extras {
    let info = if info.name == "project_info" { Some(info) } else { info.child("project_info") };
    let found = info
        .and_then(|i| i.children.iter().find(|c| is_ours(c)))
        .and_then(|tab| tab.children.iter().find(|c| c.name == "entry" && c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(ENTRY))))
        .and_then(|entry| serde_json::from_str::<Extras>(entry.text.trim()).ok());
    match found {
        Some(e) if e.present() => e,
        _ => Extras::default(),
    }
}

/// A plan a computer can keep from what it pulled: the house and the extra layers, nothing made up.
fn to_plan(e: &Extras) -> Value {
    let mut o = serde_json::Map::new();
    if !e.plan.house.is_empty() {
        o.insert("house".into(), json!(e.plan.house));
    }
    if !e.ports.is_empty() {
        o.insert("devices".into(), json!(e.ports));
    }
    for (k, v) in [("blueprints", &e.blueprints), ("racks", &e.racks), ("cables", &e.cables)] {
        if !v.is_empty() {
            o.insert(k.into(), json!(v));
        }
    }
    Value::Object(o)
}

fn pick_name(e: &Extras) -> String {
    for n in [&e.plan.name, &e.plan.house] {
        if !n.trim().is_empty() {
            return n.trim().to_string();
        }
    }
    "Pulled Project".into()
}

// ---------------------------------------------------------------- the drawings on the controller

type Io<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// The little of the controller's file service these extras use: put a file, read one back, list the folder,
/// delete one. A real connect uses [`ControllerRest`]; a test stands an in-memory map in its place, so the
/// push-and-pull logic is proven with no controller. `path` is always a full controller path; `list` answers
/// names relative to the folder, as the REST client does. Boxed futures, so the work stays `Send`.
trait FileStore: Sync {
    fn put<'a>(&'a self, path: &'a str, content: &'a [u8]) -> Io<'a, ()>;
    fn get<'a>(&'a self, path: &'a str) -> Io<'a, Vec<u8>>;
    fn list<'a>(&'a self, dir: &'a str) -> Io<'a, Vec<String>>;
    fn remove<'a>(&'a self, path: &'a str) -> Io<'a, ()>;
}

impl FileStore for ControllerRest {
    fn put<'a>(&'a self, path: &'a str, content: &'a [u8]) -> Io<'a, ()> {
        Box::pin(async move { self.put_file(path, content).await.map_err(|e| e.to_string()) })
    }
    fn get<'a>(&'a self, path: &'a str) -> Io<'a, Vec<u8>> {
        Box::pin(async move { self.get_file(path).await.map_err(|e| e.to_string()) })
    }
    fn list<'a>(&'a self, dir: &'a str) -> Io<'a, Vec<String>> {
        Box::pin(async move { self.files_below(dir).await.map_err(|e| e.to_string()) })
    }
    fn remove<'a>(&'a self, path: &'a str) -> Io<'a, ()> {
        Box::pin(async move { self.delete_file(path).await.map_err(|e| e.to_string()) })
    }
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// A drawing's name made safe to stand as one file in [`CONTROLLER_DIR`] and in the blueprint folder: a plain
/// file name, nothing that is a path or climbs out (the bar the backup uses for driver files). `None` refuses
/// it. A name may come from the controller, so it is never trusted.
fn safe_file(name: &str) -> Option<String> {
    let name = name.trim();
    c4_area_tools::backup::plain_file(name).then(|| name.to_string())
}

/// The full controller path of one drawing, or `None` when the name is not safe. Always inside
/// [`CONTROLLER_DIR`]; a name that is a path or climbs out never makes one.
fn controller_path(name: &str) -> Option<String> {
    safe_file(name).map(|n| format!("{CONTROLLER_DIR}/{n}"))
}

/// The distinct drawing files a plan's blueprints name, in the plan's order, without repeats.
fn drawing_files(plan: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in list(&plan["blueprints"]) {
        let f = st(b, "file");
        if !f.is_empty() && !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// One drawing ready to ride: its safe name, its bytes, and the hex hash of them.
type Candidate = (String, Vec<u8>, String);

/// Which drawings to push and which to leave, read from the blueprint folder and held to the caps, in the
/// plan's order. Answers the files to send (name, bytes, hash) and, apart, the ones left out with the reason:
/// an unsafe name, a file that is not on this computer, one over `max_file`, or the rest past `max_total`.
/// Pure, and the caps are given (the ops pass [`MAX_FILE`]/[`MAX_TOTAL`]), so the cap logic and the skip list
/// are tested with tiny caps, no controller, and no large files on disk.
fn plan_to_push(dir: &Path, files: &[String], max_file: u64, max_total: u64) -> (Vec<Candidate>, Vec<Skip>) {
    let (mut send, mut skip, mut total) = (Vec::new(), Vec::new(), 0u64);
    for name in files {
        let Some(safe) = safe_file(name) else {
            skip.push(Skip { file: name.clone(), bytes: 0, why: "its name is not a plain file name".into() });
            continue;
        };
        let bytes = match std::fs::read(dir.join(&safe)) {
            Ok(b) => b,
            Err(_) => {
                skip.push(Skip { file: safe, bytes: 0, why: "its file is not on this computer".into() });
                continue;
            }
        };
        let size = bytes.len() as u64;
        if size > max_file {
            skip.push(Skip { file: safe, bytes: size, why: format!("it is over the {} MB a single floor plan can ride on the controller", max_file >> 20) });
            continue;
        }
        if total + size > max_total {
            skip.push(Skip { file: safe, bytes: size, why: format!("the floor plans together are over the {} MB that can ride on the controller", max_total >> 20) });
            continue;
        }
        total += size;
        let hash = sha256_hex(&bytes);
        send.push((safe, bytes, hash));
    }
    (send, skip)
}

/// What a push did to the controller's drawings.
struct Pushed {
    /// The manifest of what rode, for the block.
    manifest: BTreeMap<String, FileRef>,
    /// What was left out, and why.
    skipped: Vec<Skip>,
    /// How many of our own drawings the plan no longer names were cleaned up.
    removed: usize,
}

/// Push the drawings that fit onto the controller under [`CONTROLLER_DIR`], then take off any of our own that
/// the plan no longer names, so pushing twice replaces and nothing is orphaned. A file the store refuses is
/// left out with the reason, so the manifest only ever names drawings a computer can really fetch.
async fn push_files(store: &dyn FileStore, dir: &Path, files: &[String], max_file: u64, max_total: u64) -> Pushed {
    let (send, mut skipped) = plan_to_push(dir, files, max_file, max_total);
    let mut manifest = BTreeMap::new();
    for (name, bytes, hash) in send {
        let Some(path) = controller_path(&name) else { continue };
        match store.put(&path, &bytes).await {
            Ok(()) => {
                manifest.insert(name, FileRef { bytes: bytes.len(), sha256: hash });
            }
            Err(e) => skipped.push(Skip { file: name, bytes: bytes.len() as u64, why: e }),
        }
    }
    // Our own drawings the plan no longer names go, so the controller holds just this plan's set.
    let mut removed = 0;
    if let Ok(there) = store.list(CONTROLLER_DIR).await {
        for rel in there {
            if let Some(safe) = safe_file(&rel) {
                if !manifest.contains_key(&safe) && store.remove(&format!("{CONTROLLER_DIR}/{safe}")).await.is_ok() {
                    removed += 1;
                }
            }
        }
    }
    Pushed { manifest, skipped, removed }
}

/// What a pull did with the controller's drawings.
struct Pulled {
    /// Drawings fetched into the blueprint folder.
    fetched: Vec<String>,
    /// Drawings already on this computer, left as they are (a name carries a hash of its bytes, so the same
    /// name is the same drawing: a pull never clobbers what is here).
    already_here: Vec<String>,
    /// Drawings that could not be fetched, and why.
    failed: Vec<Value>,
}

/// Fetch the drawings the block names from the controller into the blueprint folder, so the floor plans show
/// on a computer that has only just connected. One already here is kept, not fetched again; one whose bytes
/// read back changed, or whose name is not safe, is left and reported.
async fn pull_files(store: &dyn FileStore, dir: &Path, manifest: &BTreeMap<String, FileRef>) -> Pulled {
    let (mut fetched, mut already_here, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    for (name, want) in manifest {
        let Some(safe) = safe_file(name) else {
            failed.push(json!({ "file": name, "why": "its name is not a plain file name" }));
            continue;
        };
        let local = dir.join(&safe);
        if local.is_file() {
            already_here.push(safe);
            continue;
        }
        let Some(path) = controller_path(&safe) else { continue };
        match store.get(&path).await {
            Ok(bytes) if sha256_hex(&bytes) == want.sha256 => match crate::load::write_private(&local, &bytes) {
                Ok(()) => fetched.push(safe),
                Err(e) => failed.push(json!({ "file": safe, "why": e.to_string() })),
            },
            Ok(_) => failed.push(json!({ "file": safe, "why": "it read back from the controller changed" })),
            Err(e) => failed.push(json!({ "file": safe, "why": e })),
        }
    }
    Pulled { fetched, already_here, failed }
}

/// Write this plan's extras into the connected controller's `project_info`, then read them back. The drawing
/// images themselves are pushed to the controller's own storage first (apart from the block), and the block
/// carries a manifest of which rode; a bigger drawing stays in the plan file and is reported under `drawings`.
/// Nothing of the Control4 project itself changes. `confirmed` is false if the controller did not return what
/// was sent.
pub async fn push_extras(ctx: &Ctx, plan: &Value, name: &str) -> AreaResult<Value> {
    let mut want = gather(plan, name);
    // The drawings ride on the controller, apart from the block; the block only names them and their hashes.
    let (drawings, reach) = match ctx.rest().await {
        Ok(rest) => (push_files(&rest, &crate::blueprint::folder(ctx)?, &drawing_files(plan), MAX_FILE, MAX_TOTAL).await, None),
        Err(e) => (Pushed { manifest: BTreeMap::new(), skipped: Vec::new(), removed: 0 }, Some(e.message)),
    };
    want.files = drawings.manifest;
    want.plan.at = chrono::Utc::now().timestamp_millis();
    let embedded = fit(&want, CAP);
    let current = c4_area_system::project_info(ctx).await?;
    let info = embed(&current, &want);
    let back = c4_area_system::set_project_info(ctx, &info).await?;
    let got = extract(&back);
    Ok(json!({
        "embedded": true,
        "confirmed": got == embedded,
        "plan": embedded.plan,
        "holds": { "blueprints": embedded.blueprints.len(), "racks": embedded.racks.len(), "ports": embedded.ports.len(), "cables": embedded.cables.len() },
        "overflow": embedded.overflow,
        "size": serde_json::to_string(&embedded).map_or(0, |s| s.len()),
        "drawings": { "rode": embedded.files.len(), "skipped": drawings.skipped, "cleaned_up": drawings.removed, "where": CONTROLLER_DIR, "reach": reach },
    }))
}

/// Read the extras a plan left in the connected controller. On a computer that does not hold this plan yet it
/// is kept here, so it can be worked on with no file brought along. `found` is false when the controller carries none.
pub async fn pull_extras(ctx: &Ctx) -> AreaResult<Value> {
    let info = c4_area_system::project_info(ctx).await?;
    let extras = extract(&info);
    if !extras.present() {
        return Ok(json!({ "found": false }));
    }
    let shelf = Shelf::new(ctx)?;
    let name = Shelf::name(&pick_name(&extras)).unwrap_or_else(|_| "Pulled Project".into());
    // The made-up house is always here without being kept: what its controller carries would hide it behind a plan without rooms.
    let kept = name != crate::example::NAME && shelf.get(&name)?.is_none();
    if kept {
        shelf.put(&name, &keep::pretty(&to_plan(&extras)))?;
    }
    // The drawings ride on the controller: fetch the ones this computer does not have yet into the blueprints.
    let drawings = if extras.files.is_empty() {
        json!({ "fetched": [], "already_here": [], "failed": [] })
    } else {
        match ctx.rest().await {
            Ok(rest) => {
                let p = pull_files(&rest, &crate::blueprint::folder(ctx)?, &extras.files).await;
                json!({ "fetched": p.fetched, "already_here": p.already_here, "failed": p.failed })
            }
            Err(e) => json!({ "fetched": [], "already_here": [], "failed": [], "reach": e.message }),
        }
    };
    Ok(json!({
        "found": true,
        "plan": extras.plan,
        "blueprints": extras.blueprints,
        "racks": extras.racks,
        "ports": extras.ports,
        "cables": extras.cables,
        "overflow": extras.overflow,
        "files": extras.files,
        // Whose they are, so that the program can look whether the plan here is an older one. Not the made-up house.
        "name": (name != crate::example::NAME).then_some(&name),
        "kept_as": kept.then(|| name.clone()),
        "already_here": !kept,
        "drawings": drawings,
    }))
}

/// The layers a plan and a system both keep, and what a person calls each.
const LAYERS: [(&str, &str); 4] = [("blueprints", "Drawings"), ("racks", "Racks"), ("ports", "Ports and labels"), ("cables", "Network and power cables")];
fn layer<'a>(e: &'a Extras, k: &str) -> &'a Vec<Value> {
    match k {
        "blueprints" => &e.blueprints,
        "racks" => &e.racks,
        "ports" => &e.ports,
        _ => &e.cables,
    }
}
/// The layers that are not the same in both. What was too big to ride is no difference: it is named there without its data.
pub fn differ(here: &Extras, there: &Extras) -> Vec<&'static str> {
    LAYERS.iter().filter(|(k, _)| !there.overflow.contains_key(*k) && layer(here, k) != layer(there, k)).map(|(_, said)| *said).collect()
}

/// Does the connected system carry the same drawings, racks and labels as the plan that is kept here? `newer` says which side
/// was changed last: "here", "system", or null when the block does not say when it was written.
pub async fn state(ctx: &Ctx, plan: &Value, name: &str, changed: Option<i64>) -> AreaResult<Value> {
    let there = extract(&c4_area_system::project_info(ctx).await?);
    let here = gather(plan, name);
    let own = there.present() && (there.plan.name.eq_ignore_ascii_case(name) || (!here.plan.house.is_empty() && there.plan.house.eq_ignore_ascii_case(&here.plan.house)));
    let differs = if there.present() { differ(&here, &there) } else { vec![] };
    let newer = changed.filter(|_| there.plan.at > 0 && !differs.is_empty()).map(|c| if there.plan.at > c { "system" } else { "here" });
    let has = LAYERS.iter().any(|(k, _)| !layer(&here, k).is_empty());
    Ok(json!({ "found": there.present(), "own": own, "plan": there.plan, "same": there.present() && differs.is_empty(), "differs": differs, "newer": newer, "has": has }))
}

/// The layers of the system put into a plan: drawings, racks, ports and labels, network and power cables. Everything else of
/// the plan stays, and so does a layer that was too big to ride. Answers with the devices the plan does not have.
pub fn put_into(plan: &mut Value, e: &Extras) -> Vec<String> {
    let mut unknown = vec![];
    for (k, v) in [("blueprints", &e.blueprints), ("racks", &e.racks)] {
        if e.overflow.contains_key(k) || (v.is_empty() && plan[k].is_null()) {
            continue;
        }
        plan[k] = json!(v);
    }
    if !e.overflow.contains_key("ports") {
        for d in &e.ports {
            let same = |x: &Value| ["name", "room"].iter().all(|k| st(x, k).trim().eq_ignore_ascii_case(st(d, k).trim()));
            match plan["devices"].as_array_mut().and_then(|all| all.iter_mut().find(|x| same(x))) {
                Some(mine) => DEVICE_KEYS.iter().filter(|k| !d[**k].is_null()).for_each(|k| mine[*k] = d[*k].clone()),
                None => unknown.push(crate::look::brief(&st(d, "room"), &st(d, "name"), "")),
            }
        }
    }
    if !e.overflow.contains_key("cables") && (!e.cables.is_empty() || !plan["cables"].is_null()) {
        let mut all: Vec<Value> = list(&plan["cables"]).iter().filter(|c| Kind::of(&st(c, "kind")).is_none()).cloned().collect();
        all.extend(e.cables.iter().cloned());
        plan["cables"] = json!(all);
    }
    unknown
}

/// The drawings of these layers into our own folder, with what did not come.
pub async fn fetch_files(ctx: &Ctx, e: &Extras) -> Value {
    let Ok(folder) = crate::blueprint::folder(ctx) else { return Value::Null };
    match ctx.rest().await {
        Ok(rest) => { let p = pull_files(&rest, &folder, &e.files).await; json!({ "fetched": p.fetched, "already_here": p.already_here, "failed": p.failed }) }
        Err(x) => json!({ "fetched": [], "already_here": [], "failed": [], "reach": x.message }),
    }
}

/// Take what the connected system carries into the plan that is kept here under this name.
pub async fn take(ctx: &Ctx, name: &str) -> AreaResult<Value> {
    let extras = extract(&c4_area_system::project_info(ctx).await?);
    if !extras.present() {
        return Err(c4_ctx::AreaError::not_found("This system carries no drawings or labels of a plan."));
    }
    let old = crate::load::plan_of(ctx, &c4_ctx::Args::new(json!({ "name": name })))?;
    let mut plan = old.clone();
    let unknown = put_into(&mut plan, &extras);
    let name = Shelf::name(name)?;
    // The drawings first: a plan that names a drawing nobody has is worse than the old one.
    let failed = if extras.files.is_empty() { vec![] } else { pull_files(&ctx.rest().await?, &crate::blueprint::folder(ctx)?, &extras.files).await.failed };
    Shelf::new(ctx)?.put(&name, &keep::pretty(&plan))?;
    Ok(json!({ "name": name, "not_in_the_plan": unknown, "drawings_failed": failed, "undo": [{ "op": "keep", "args": { "name": name, "plan": old } }] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_version_on_the_system_is_seen_and_can_be_taken() {
        let old = json!({ "house": "H", "devices": [{ "name": "Switch", "room": "Rack", "ports": 8, "driver": "s.c4i" }, { "name": "TV", "room": "Den" }], "racks": [{ "name": "A" }],
            "cables": [{ "from": "Rack/Switch:1", "to": "Den/TV", "kind": "network" }, { "from": "Rack/Player", "to": "Den/TV", "kind": "HDMI" }] });
        let mut new = old.clone();
        new["devices"][0]["ports"] = json!(24);
        new["cables"][0]["from"] = json!("Rack/Switch:5");
        new["devices"].as_array_mut().unwrap().push(json!({ "name": "AP", "room": "Hall", "poe": 15 }));
        let there = gather(&new, "H");
        assert!(differ(&gather(&new, "x"), &there).is_empty());
        assert_eq!(differ(&gather(&old, "H"), &there), ["Ports and labels", "Network and power cables"]);
        let mut mine = old.clone();
        assert_eq!(put_into(&mut mine, &there), ["Hall AP"]);
        assert_eq!((&mine["devices"][0]["ports"], &mine["devices"][0]["driver"], mine["devices"].as_array().unwrap().len()), (&json!(24), &json!("s.c4i"), 2));
        assert_eq!(mine["cables"], json!([{ "from": "Rack/Player", "to": "Den/TV", "kind": "HDMI" }, { "from": "Rack/Switch:5", "to": "Den/TV", "kind": "network" }]));
        // What was too big to ride stays as it is here.
        let mut big = there.clone();
        big.racks.clear();
        big.overflow.insert("racks".into(), 1);
        put_into(&mut mine, &big);
        assert_eq!((&mine["racks"], differ(&gather(&mine, "H"), &big)), (&json!([{ "name": "A" }]), vec!["Ports and labels"]));
    }

    /// A project_info with two real Information tabs the dealer filled in.
    fn dealer_info() -> Element {
        Element::parse(
            "<project_info>\
             <tab name=\"System Owner\" position=\"FIRST\"><entry name=\"Name\" type=\"STRING\" default=\"\">Pat Example</entry></tab>\
             <tab name=\"Installation Notes\" position=\"LAST\"><entry name=\"Notes\" type=\"TEXT\" default=\"\">Call before 9</entry></tab>\
             </project_info>",
        )
        .unwrap()
    }

    fn sample() -> Extras {
        Extras {
            schema: SCHEMA,
            plan: PlanRef { name: "Smith".into(), house: "Smith Residence".into(), at: 0 },
            blueprints: vec![json!({ "name": "Main", "file": "main-1a2b.pdf", "page": 2, "places": { "Kitchen/Keypad": [0.31, 0.44] } })],
            racks: vec![json!({ "name": "Rack", "gear": [{ "name": "Switch", "at": 1 }] })],
            ports: vec![json!({ "name": "Switch", "room": "Rack", "ports": 8, "labels": { "1": "Uplink" } })],
            cables: vec![json!({ "from": "Rack/WattBox:3", "to": "Rack/Router", "kind": "power" })],
            overflow: BTreeMap::new(),
            files: BTreeMap::new(),
        }
    }

    /// Through the real XML layer: serialize the whole project_info and parse it back, as the controller does.
    fn round_trip(info: &Element) -> Element {
        Element::parse(&info.to_xml()).unwrap()
    }

    #[test]
    fn embed_then_extract_is_the_same_and_keeps_the_dealers_tabs() {
        let want = sample();
        let info = embed(&dealer_info(), &want);
        // Our tab is added once, beside the dealer's two.
        assert_eq!(info.children.iter().filter(|c| is_ours(c)).count(), 1);
        assert_eq!(info.children.len(), 3);
        let got = extract(&round_trip(&info));
        assert_eq!(got, want);
        // The dealer's own entries are untouched.
        let back = round_trip(&info);
        let owner = back.children.iter().find(|c| c.attr("name") == Some("System Owner")).unwrap();
        assert_eq!(owner.children[0].text, "Pat Example");
    }

    #[test]
    fn writing_twice_replaces_and_does_not_duplicate() {
        let once = embed(&dealer_info(), &sample());
        let mut other = sample();
        other.plan.house = "Jones Residence".into();
        let twice = embed(&once, &other);
        assert_eq!(twice.children.iter().filter(|c| is_ours(c)).count(), 1);
        assert_eq!(twice.children.len(), 3);
        assert_eq!(extract(&round_trip(&twice)).plan.house, "Jones Residence");
    }

    #[test]
    fn no_block_is_empty_extras_and_no_error() {
        assert!(!extract(&dealer_info()).present());
        assert_eq!(extract(&dealer_info()), Extras::default());
        // An empty project is fine too.
        assert!(!extract(&Element::new("project_info")).present());
        // A block whose JSON is not ours (no sentinel) reads as empty, not an error.
        let mut info = Element::new("project_info");
        info.children.push(block("{\"something\":\"else\"}"));
        assert!(!extract(&info).present());
    }

    #[test]
    fn xml_specials_and_unicode_survive() {
        let mut want = sample();
        want.plan.house = "Smith & <Sons> \"Co\" — café 日本".into();
        want.ports = vec![json!({ "name": "Patch < 1 & 2 >", "labels": { "1": "A <b> & \"c\"" } })];
        let got = extract(&round_trip(&embed(&dealer_info(), &want)));
        assert_eq!(got, want);
    }

    #[test]
    fn the_size_guard_keeps_a_manifest_and_the_smallest_part() {
        let mut big = sample();
        // Far more cables than a small cap can hold.
        big.cables = (0..400).map(|i| json!({ "from": format!("Rack/Switch:{i}"), "to": format!("Room {i}/Device {i}"), "kind": "network" })).collect();
        let fitted = fit(&big, 1024);
        // The field stays small and valid, and the plan reference is always kept.
        assert!(serde_json::to_string(&fitted).unwrap().len() <= 1024);
        assert_eq!(fitted.plan, big.plan);
        // The biggest part is gone, with a count of how many there were.
        assert!(fitted.cables.is_empty());
        assert_eq!(fitted.overflow.get("cables"), Some(&400));
        // What is embedded reads back as the fitted form, overflow and all.
        let got = extract(&round_trip(&embed_capped(&dealer_info(), &big, 1024)));
        assert_eq!(got, fitted);
    }

    #[test]
    fn a_plain_cap_embeds_everything() {
        let want = sample();
        let fitted = fit(&want, CAP);
        assert!(fitted.overflow.is_empty());
        assert_eq!(fitted, want);
    }

    #[test]
    fn gather_reads_the_extra_layers_and_only_network_or_power_cables() {
        let plan = json!({
            "house": "Example",
            "devices": [
                { "name": "CORE 5", "room": "Rack", "driver": "x.c4i", "address": "10.0.0.1" },
                { "name": "Switch", "room": "Rack", "ports": 8, "labels": { "1": "Uplink" } },
            ],
            "cables": [
                { "from": "Dimmer:1", "to": "Kitchen/Cans" },
                { "from": "Rack/Switch:1", "to": "Office/AP", "kind": "network" },
                { "from": "Rack/WattBox:2", "to": "Rack/Switch", "kind": "power" },
            ],
            "blueprints": [{ "name": "Main", "file": "m.pdf" }],
        });
        let e = gather(&plan, "Example Plan");
        assert_eq!((e.plan.name.as_str(), e.plan.house.as_str()), ("Example Plan", "Example"));
        // Only the device that carries port/label extras; the CORE 5 is in the project already.
        assert_eq!(e.ports.len(), 1);
        assert_eq!(e.ports[0]["name"], json!("Switch"));
        // The lighting cable (no kind) is a project binding, not part of the ports-and-outlets map.
        assert_eq!(e.cables.len(), 2);
        assert_eq!(e.blueprints.len(), 1);
    }

    // ------------------------------------------------------------ the drawings on the controller

    /// A controller's file service stood in by an in-memory map, so push and pull are proven with none.
    #[derive(Default)]
    struct MockStore {
        files: std::sync::Mutex<BTreeMap<String, Vec<u8>>>,
    }
    impl FileStore for MockStore {
        fn put<'a>(&'a self, path: &'a str, content: &'a [u8]) -> Io<'a, ()> {
            self.files.lock().unwrap().insert(path.to_string(), content.to_vec());
            Box::pin(async { Ok(()) })
        }
        fn get<'a>(&'a self, path: &'a str) -> Io<'a, Vec<u8>> {
            let r = self.files.lock().unwrap().get(path).cloned();
            Box::pin(async move { r.ok_or_else(|| "HTTP 404".to_string()) })
        }
        fn list<'a>(&'a self, dir: &'a str) -> Io<'a, Vec<String>> {
            let prefix = format!("{dir}/");
            let out: Vec<String> = self.files.lock().unwrap().keys().filter_map(|k| k.strip_prefix(&prefix).map(str::to_string)).collect();
            Box::pin(async move { Ok(out) })
        }
        fn remove<'a>(&'a self, path: &'a str) -> Io<'a, ()> {
            self.files.lock().unwrap().remove(path);
            Box::pin(async { Ok(()) })
        }
    }

    /// A blueprint folder with drawings in it, each filled with bytes of the given size.
    fn drawings(files: &[(&str, usize)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, size) in files {
            std::fs::write(dir.path().join(name), vec![b'x'; *size]).unwrap();
        }
        dir
    }

    #[test]
    fn paths_are_namespaced_and_names_are_made_safe() {
        assert_eq!(controller_path("main-1a2b.pdf").as_deref(), Some("/media/composer-extras/main-1a2b.pdf"));
        assert_eq!(controller_path("  lake plan.png  ").as_deref(), Some("/media/composer-extras/lake plan.png"));
        // Never a path, never climbing out, never hidden: nothing is ever written outside the one folder.
        for bad in ["", "../escape.pdf", "a/b.pdf", "a\\b.pdf", ".hidden", "x\0y"] {
            assert!(controller_path(bad).is_none() && safe_file(bad).is_none(), "{bad} should be refused");
        }
        // The drawing files a plan names, in order, without repeats or the empty ones.
        let plan = json!({ "blueprints": [{ "file": "a.pdf" }, { "file": "b.pdf" }, { "file": "a.pdf" }, { "name": "no file" }] });
        assert_eq!(drawing_files(&plan), ["a.pdf", "b.pdf"]);
    }

    #[test]
    fn the_caps_skip_the_too_big_and_report_them() {
        // Tiny caps and tiny files prove the cap logic with no large files on disk.
        let dir = drawings(&[("ok.pdf", 50), ("huge.pdf", 150)]);
        let (send, skip) = plan_to_push(dir.path(), &["ok.pdf".into(), "huge.pdf".into(), "gone.pdf".into(), "../x".into()], 100, 10_000);
        assert_eq!(send.len(), 1);
        assert_eq!(send[0].0, "ok.pdf");
        assert_eq!(send[0].2, sha256_hex(&vec![b'x'; 50]));
        let why = |f: &str| skip.iter().find(|s| s.file == f).map(|s| s.why.clone());
        assert!(why("huge.pdf").unwrap().contains("single floor plan"), "{skip:?}");
        assert!(why("gone.pdf").unwrap().contains("not on this computer"));
        assert!(why("../x").unwrap().contains("plain file name"));
    }

    #[test]
    fn the_total_cap_keeps_the_first_that_fit() {
        // Three drawings of 100 bytes, a total cap of 250: only the first two can ride.
        let dir = drawings(&[("a.pdf", 100), ("b.pdf", 100), ("c.pdf", 100)]);
        let (send, skip) = plan_to_push(dir.path(), &["a.pdf".into(), "b.pdf".into(), "c.pdf".into()], 10_000, 250);
        assert_eq!(send.iter().map(|s| s.0.clone()).collect::<Vec<_>>(), ["a.pdf", "b.pdf"]);
        assert_eq!(skip.len(), 1);
        assert!(skip[0].file == "c.pdf" && skip[0].why.contains("together are over"));
    }

    #[test]
    fn the_files_manifest_rides_in_the_block() {
        let mut want = sample();
        want.files = [("main-1a2b.pdf".to_string(), FileRef { bytes: 2048, sha256: "abc123".into() })].into();
        let got = extract(&round_trip(&embed(&dealer_info(), &want)));
        assert_eq!(got.files, want.files);
        assert_eq!(got, want);
        // fit keeps the little manifest even when the big lists are dropped for the cap.
        let mut big = want.clone();
        big.cables = (0..400).map(|i| json!({ "from": format!("Rack/Switch:{i}"), "to": format!("Room {i}"), "kind": "network" })).collect();
        let fitted = fit(&big, 1024);
        assert_eq!(fitted.files, want.files);
        assert!(fitted.cables.is_empty() && fitted.overflow.contains_key("cables"));
    }

    #[tokio::test]
    async fn push_then_pull_on_a_fresh_store_gives_the_same_bytes() {
        let here = drawings(&[("a.pdf", 10), ("b.pdf", 2048)]);
        let store = MockStore::default();
        let pushed = push_files(&store, here.path(), &["a.pdf".into(), "b.pdf".into()], MAX_FILE, MAX_TOTAL).await;
        assert_eq!(pushed.manifest.len(), 2);
        assert_eq!(pushed.skipped, vec![]);
        // Stored under the namespaced prefix, nowhere else.
        assert!(store.files.lock().unwrap().keys().all(|k| k.starts_with("/media/composer-extras/")));

        // A computer that has none of them fetches both, byte for byte.
        let fresh = tempfile::tempdir().unwrap();
        let pulled = pull_files(&store, fresh.path(), &pushed.manifest).await;
        assert_eq!(pulled.fetched.len(), 2);
        assert!(pulled.already_here.is_empty() && pulled.failed.is_empty());
        for (name, _) in &pushed.manifest {
            assert_eq!(std::fs::read(fresh.path().join(name)).unwrap(), std::fs::read(here.path().join(name)).unwrap());
        }
        // Pulling again keeps what is now here, fetches nothing, clobbers nothing.
        let again = pull_files(&store, fresh.path(), &pushed.manifest).await;
        assert_eq!(again.fetched.len(), 0);
        assert_eq!(again.already_here.len(), 2);
    }

    #[tokio::test]
    async fn pushing_twice_replaces_and_a_dropped_drawing_is_cleaned_up() {
        let store = MockStore::default();
        let first = drawings(&[("a.pdf", 10), ("b.pdf", 10)]);
        push_files(&store, first.path(), &["a.pdf".into(), "b.pdf".into()], MAX_FILE, MAX_TOTAL).await;
        assert_eq!(store.files.lock().unwrap().len(), 2);
        // The plan now names only a.pdf: b.pdf is taken off the controller, nothing is left orphaned.
        let second = drawings(&[("a.pdf", 10)]);
        let pushed = push_files(&store, second.path(), &["a.pdf".into()], MAX_FILE, MAX_TOTAL).await;
        assert_eq!(pushed.removed, 1);
        let held: Vec<String> = store.files.lock().unwrap().keys().cloned().collect();
        assert_eq!(held, ["/media/composer-extras/a.pdf"]);
    }

    #[tokio::test]
    async fn an_oversize_drawing_is_skipped_not_pushed() {
        let dir = drawings(&[("ok.pdf", 10), ("huge.pdf", 150)]);
        let store = MockStore::default();
        // A per-file cap of 100 bytes stands in for the 10 MB one, so no large file is written.
        let pushed = push_files(&store, dir.path(), &["ok.pdf".into(), "huge.pdf".into()], 100, MAX_TOTAL).await;
        assert_eq!(pushed.manifest.keys().cloned().collect::<Vec<_>>(), ["ok.pdf"]);
        assert!(pushed.skipped.iter().any(|s| s.file == "huge.pdf"));
        assert!(!store.files.lock().unwrap().contains_key("/media/composer-extras/huge.pdf"));
    }

    #[tokio::test]
    async fn a_pull_leaves_a_drawing_here_alone_and_refuses_an_unsafe_name() {
        let store = MockStore::default();
        store.files.lock().unwrap().insert("/media/composer-extras/a.pdf".into(), b"from-controller".to_vec());
        let dir = tempfile::tempdir().unwrap();
        // A.pdf is already here with the person's own bytes: a pull keeps them, never the controller's.
        std::fs::write(dir.path().join("a.pdf"), b"mine").unwrap();
        let manifest: BTreeMap<String, FileRef> = [
            ("a.pdf".to_string(), FileRef { bytes: 15, sha256: sha256_hex(b"from-controller") }),
            ("../escape.pdf".to_string(), FileRef { bytes: 1, sha256: sha256_hex(b"x") }),
        ]
        .into();
        let pulled = pull_files(&store, dir.path(), &manifest).await;
        assert_eq!(pulled.already_here, ["a.pdf"]);
        assert_eq!(std::fs::read(dir.path().join("a.pdf")).unwrap(), b"mine");
        // The unsafe name is refused and nothing is written outside the folder.
        assert!(pulled.failed.iter().any(|f| f["file"] == "../escape.pdf"));
        assert!(!dir.path().parent().unwrap().join("escape.pdf").exists());
    }

    #[tokio::test]
    async fn a_drawing_that_read_back_changed_is_reported_not_written() {
        let store = MockStore::default();
        store.files.lock().unwrap().insert("/media/composer-extras/a.pdf".into(), b"actual".to_vec());
        let dir = tempfile::tempdir().unwrap();
        // The manifest claims a different hash than the bytes on the controller: the fetch is refused.
        let manifest: BTreeMap<String, FileRef> = [("a.pdf".to_string(), FileRef { bytes: 6, sha256: sha256_hex(b"expected") })].into();
        let pulled = pull_files(&store, dir.path(), &manifest).await;
        assert!(pulled.fetched.is_empty());
        assert!(pulled.failed.iter().any(|f| f["file"] == "a.pdf" && f["why"].as_str().unwrap().contains("changed")));
        assert!(!dir.path().join("a.pdf").exists());
    }
}
