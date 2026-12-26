//! Reader for Control4 driver files.
//!
//! A driver is described by one XML document whose root is `<devicedata>`. It is either a
//! `.c4i` file (the XML itself) or a `.c4z` file (a zip archive with a `driver.xml` member,
//! plus Lua, icons and documentation). The Director hands out the same `<devicedata>` for
//! every device in a project, so the same reader serves the library, a local file and a
//! live device.
//!
//! Driver files are treated as untrusted: nothing is ever extracted to disk, every read is
//! capped, and nothing in them is run.

use c4_ctx::{json, Value};
use roxmltree::{Document, Node, ParsingOptions};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;

/// Largest `driver.xml` we read.
const MAX_XML: u64 = 16 * 1024 * 1024;
/// Largest documentation or Lua member we read.
const MAX_MEMBER: u64 = 6 * 1024 * 1024;

/// The short form of a driver: what a list row and the search need.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Summary {
    /// Full path on this PC (empty for a catalog-only entry).
    pub path: String,
    /// File name, for example `light_v2.c4i`.
    pub file: String,
    /// `c4i` or `c4z`.
    pub kind: String,
    /// Size in bytes.
    pub size: u64,
    /// Modified time of the file, seconds since 1970.
    pub mtime: i64,
    /// SHA-256 of the file when the library folder layout carries it.
    pub sha: Option<String>,
    /// The library folder it was found under.
    pub root: String,
    /// Display name.
    pub name: String,
    /// Manufacturer.
    pub manufacturer: String,
    /// Model.
    pub model: String,
    /// Who wrote it.
    pub creator: String,
    /// Driver version.
    pub version: String,
    /// Control template (`lua_gen`, `ir`, `serial`, ...).
    pub control: String,
    /// How it reaches its device, as its connections say: `IR`, `Serial`, `Network`, `Zigbee`, or several. Empty when
    /// they do not say it.
    #[serde(default)]
    pub method: String,
    /// Proxy types (`light_v2`, `tv`, ...).
    pub proxies: Vec<String>,
    /// Composer categories.
    pub categories: Vec<String>,
    /// True for an agent.
    pub agent: bool,
    /// Created date as written in the file.
    pub created: String,
    /// Modified date as written in the file.
    pub modified: String,
    /// Lowest OS version it needs.
    pub min_os: String,
    /// Number of commands.
    pub n_commands: usize,
    /// Number of events.
    pub n_events: usize,
    /// Number of connections.
    pub n_connections: usize,
    /// Number of properties.
    pub n_properties: usize,
    /// Number of actions.
    pub n_actions: usize,
    /// True when it carries documentation.
    pub has_doc: bool,
    /// True when its Lua is encrypted.
    pub encrypted: bool,
    /// Command names (for the search).
    pub commands: Vec<String>,
    /// Connection names (for the search).
    pub connections: Vec<String>,
    /// Why the file could not be read fully, if so.
    pub error: Option<String>,
}

/// One member of a `.c4z` archive.
#[derive(Debug, Clone, Serialize)]
pub struct Member {
    /// Path inside the archive.
    pub name: String,
    /// Uncompressed size.
    pub size: u64,
}

/// A driver file read from disk or from memory.
pub struct Loaded {
    /// `c4i` or `c4z`.
    pub kind: &'static str,
    /// The `<devicedata>` XML as text.
    pub xml: String,
    /// The archive members of a `.c4z` (empty for a `.c4i`).
    pub members: Vec<Member>,
}

/// Decode XML bytes: UTF-8 with or without a mark, or UTF-16.
pub fn decode_text(b: &[u8]) -> String {
    if b.len() >= 2 && (b[0] == 0xFF && b[1] == 0xFE || b[0] == 0xFE && b[1] == 0xFF) {
        let le = b[0] == 0xFF;
        let units: Vec<u16> = b[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    String::from_utf8_lossy(b).into_owned()
}

fn is_c4z(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".c4z")
}

/// True for a name that ends in `.c4i` or `.c4z`.
pub fn is_driver_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.ends_with(".c4i") || l.ends_with(".c4z")
}

fn open_zip<R: Read + std::io::Seek>(r: R) -> Result<zip::ZipArchive<R>, String> {
    zip::ZipArchive::new(r).map_err(|e| format!("This is not a valid .c4z archive ({e})."))
}

fn zip_member_name<R: Read + std::io::Seek>(z: &zip::ZipArchive<R>, want: &str) -> Option<String> {
    let want_l = want.replace('\\', "/").to_ascii_lowercase();
    let names: Vec<String> = z.file_names().filter_map(|s| s.ok().map(|c| c.to_string())).collect();
    names
        .iter()
        .find(|n| n.to_ascii_lowercase() == want_l)
        .or_else(|| names.iter().find(|n| n.to_ascii_lowercase().ends_with(&format!("/{want_l}"))))
        .cloned()
}

fn zip_read<R: Read + std::io::Seek>(z: &mut zip::ZipArchive<R>, name: &str, cap: u64) -> Result<Vec<u8>, String> {
    let f = z.by_name(name).map_err(|e| format!("Cannot read {name} from the archive ({e})."))?;
    if f.size() > cap {
        return Err(format!("{name} is too large to open here ({} bytes).", f.size()));
    }
    let mut out = Vec::with_capacity(f.size() as usize);
    f.take(cap).read_to_end(&mut out).map_err(|e| format!("Cannot read {name} from the archive ({e})."))?;
    Ok(out)
}

/// Read a driver from bytes. `name` decides how: `.c4z` is opened as a zip.
pub fn load_bytes(name: &str, bytes: &[u8]) -> Result<Loaded, String> {
    if is_c4z(name) {
        if bytes.len() < 4 || &bytes[..2] != b"PK" {
            return Err("This is not a valid .c4z file (it is not a zip archive).".into());
        }
        let mut z = open_zip(std::io::Cursor::new(bytes))?;
        let members = members_of(&mut z);
        let m = zip_member_name(&z, "driver.xml").ok_or("The archive has no driver.xml.")?;
        let xml = decode_text(&zip_read(&mut z, &m, MAX_XML)?);
        Ok(Loaded { kind: "c4z", xml, members })
    } else {
        Ok(Loaded { kind: "c4i", xml: decode_text(bytes), members: Vec::new() })
    }
}

/// Read a driver file from disk.
pub fn load_path(path: &Path) -> Result<Loaded, String> {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if is_c4z(name) {
        let f = std::fs::File::open(path).map_err(|e| format!("Cannot open the file ({e})."))?;
        let mut z = open_zip(std::io::BufReader::new(f))?;
        let members = members_of(&mut z);
        let m = zip_member_name(&z, "driver.xml").ok_or("The archive has no driver.xml.")?;
        let xml = decode_text(&zip_read(&mut z, &m, MAX_XML)?);
        Ok(Loaded { kind: "c4z", xml, members })
    } else {
        let meta = std::fs::metadata(path).map_err(|e| format!("Cannot open the file ({e})."))?;
        if meta.len() > MAX_XML {
            return Err("The file is too large to be a driver.".into());
        }
        let b = std::fs::read(path).map_err(|e| format!("Cannot read the file ({e})."))?;
        Ok(Loaded { kind: "c4i", xml: decode_text(&b), members: Vec::new() })
    }
}

fn members_of<R: Read + std::io::Seek>(z: &mut zip::ZipArchive<R>) -> Vec<Member> {
    let mut out = Vec::new();
    for i in 0..z.len().min(5000) {
        if let Ok(f) = z.by_index(i) {
            if f.is_dir() {
                continue;
            }
            if let Ok(name) = f.name().map(|c| c.to_string()) {
                out.push(Member { name, size: f.size() });
            }
        }
    }
    out
}

/// One member of a `.c4z` on disk, as bytes.
pub fn read_member(path: &Path, member: &str) -> Result<Vec<u8>, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("Cannot open the file ({e})."))?;
    let mut z = open_zip(std::io::BufReader::new(f))?;
    let m = zip_member_name(&z, member).ok_or_else(|| format!("The archive has no {member}."))?;
    zip_read(&mut z, &m, MAX_MEMBER)
}

/// One member of a `.c4z` held in memory, as bytes.
pub fn read_member_bytes(bytes: &[u8], member: &str) -> Result<Vec<u8>, String> {
    let mut z = open_zip(std::io::Cursor::new(bytes))?;
    let m = zip_member_name(&z, member).ok_or_else(|| format!("The archive has no {member}."))?;
    zip_read(&mut z, &m, MAX_MEMBER)
}

// ---------------------------------------------------------------------------- XML helpers

fn kids<'a, 'i>(n: Node<'a, 'i>, tag: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a
where
    'i: 'a,
{
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == tag)
}

fn kid<'a, 'i>(n: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == tag)
}

fn own_text(n: Node) -> String {
    let mut s = String::new();
    for c in n.children() {
        if c.is_text() {
            s.push_str(c.text().unwrap_or(""));
        }
    }
    s.trim().to_string()
}

fn txt(n: Node, tag: &str) -> String {
    kid(n, tag).map(own_text).unwrap_or_default()
}

fn txt_or_attr(n: Node, tag: &str) -> String {
    let t = txt(n, tag);
    if t.is_empty() {
        n.attribute(tag).unwrap_or("").trim().to_string()
    } else {
        t
    }
}

fn truthy(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
}

fn items_of(n: Node) -> Vec<String> {
    kid(n, "items").map(|i| kids(i, "item").map(own_text).collect()).unwrap_or_default()
}

fn params_of(n: Node) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(ps) = kid(n, "params") {
        for p in kids(ps, "param") {
            let name = txt_or_attr(p, "name");
            if name.is_empty() {
                continue;
            }
            out.push(json!({
                "name": name,
                "type": txt_or_attr(p, "type"),
                "default": txt(p, "default"),
                "minimum": txt(p, "minimum"),
                "maximum": txt(p, "maximum"),
                "readonly": truthy(&txt(p, "readonly")),
                "items": items_of(p),
            }));
        }
    }
    out
}

fn vocab(container: Node, list: &str, one: &str, source: &str, with_params: bool, out: &mut Vec<Value>) {
    if let Some(l) = kid(container, list) {
        for c in kids(l, one) {
            let name = txt_or_attr(c, "name");
            let id = txt_or_attr(c, "id");
            let description = txt(c, "description");
            if name.is_empty() && id.is_empty() && description.is_empty() {
                continue;
            }
            let mut v = json!({ "id": id, "name": name, "description": description, "source": source });
            if with_params {
                v["params"] = Value::Array(params_of(c));
            }
            out.push(v);
        }
    }
}

/// The plain name of a connection type number.
pub fn connection_type_name(t: &str) -> &'static str {
    match t.trim() {
        "1" => "Control",
        "2" => "Proxy",
        "3" => "Audio/Video",
        "4" => "Network",
        "5" => "Video",
        "6" => "Audio",
        "7" => "Room",
        _ => "Other",
    }
}

fn facing_name(f: &str) -> &'static str {
    match f.trim() {
        "0" => "Front",
        "1" => "Back",
        "2" => "Top",
        "3" => "Bottom",
        "4" => "Left",
        "5" => "Right",
        _ => "",
    }
}

fn regex_field(xml: &str, tag: &str) -> String {
    regex::Regex::new(&format!(r"(?s)<{tag}>([^<]*)</{tag}>"))
        .ok()
        .and_then(|r| r.captures(xml).map(|c| c[1].trim().to_string()))
        .unwrap_or_default()
}

/// Parse `<devicedata>` XML into the full description of a driver.
///
/// Returns an error when the text is not a Control4 driver at all. XML that is not well
/// formed still gives the basic fields, with `"loose": true`.
pub fn parse(xml: &str) -> Result<Value, String> {
    if !xml.contains("<devicedata") {
        return Err("This is not a Control4 driver (no <devicedata> in it).".into());
    }
    let opt = ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = match Document::parse_with_options(xml, opt) {
        Ok(d) => d,
        Err(e) => {
            // Many shipped drivers have loose XML. The few plain fields are still readable.
            let mut v = json!({ "loose": true, "loose_reason": e.to_string() });
            for k in ["name", "manufacturer", "model", "creator", "version", "control", "created", "modified"] {
                v[k] = json!(regex_field(xml, k));
            }
            for k in ["proxies", "categories", "search_types", "capabilities", "commands", "conditionals", "events",
                "variables", "connections", "properties", "actions", "tabs", "replaces", "dependencies"]
            {
                v[k] = json!([]);
            }
            v["agent"] = json!(false);
            v["documentation"] = Value::Null;
            v["script"] = Value::Null;
            return Ok(v);
        }
    };
    let root = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "devicedata")
        .ok_or("This is not a Control4 driver (no <devicedata> in it).")?;
    let cfg = kid(root, "config");

    // proxies
    let mut proxies: Vec<Value> = Vec::new();
    if let Some(ps) = kid(root, "proxies") {
        for p in kids(ps, "proxy") {
            let t = own_text(p);
            if t.is_empty() {
                continue;
            }
            proxies.push(json!({
                "type": t,
                "name": p.attribute("name").unwrap_or(""),
                "proxybindingid": p.attribute("proxybindingid").unwrap_or(""),
                "primary": truthy(p.attribute("primary").unwrap_or("")),
                "small_image": p.attribute("small_image").unwrap_or(""),
                "large_image": p.attribute("large_image").unwrap_or(""),
            }));
        }
    }
    if proxies.is_empty() {
        let t = txt(root, "proxy");
        if !t.is_empty() {
            proxies.push(json!({ "type": t, "name": "", "proxybindingid": "", "primary": true, "small_image": "", "large_image": "" }));
        }
    }

    let list = |parent: Option<Node>, tag: &str, one: &str| -> Vec<String> {
        parent
            .and_then(|p| kid(p, tag))
            .map(|c| kids(c, one).map(own_text).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default()
    };
    let categories = list(Some(root), "composer_categories", "category");
    let mut navigator_categories = list(Some(root), "navigator_categories", "category");
    navigator_categories.extend(list(cfg, "navigator_categories", "category"));
    let mut search_types = list(Some(root), "search_types", "type");
    let st = txt(root, "search_type");
    if !st.is_empty() && !search_types.contains(&st) {
        search_types.push(st);
    }

    // capabilities: leaves as text, anything nested as a count
    let mut capabilities: Vec<Value> = Vec::new();
    if let Some(caps) = kid(root, "capabilities") {
        for c in caps.children().filter(|c| c.is_element()) {
            let n_children = c.children().filter(|x| x.is_element()).count();
            let value = if n_children == 0 { own_text(c) } else { format!("({n_children} entries)") };
            capabilities.push(json!({ "name": c.tag_name().name(), "value": value }));
        }
    }

    // vocabulary: directly under devicedata, under config, and under each proxy
    let mut commands = Vec::new();
    let mut conditionals = Vec::new();
    let mut events = Vec::new();
    let mut variables = Vec::new();
    let mut scopes: Vec<(Node, &str)> = vec![(root, "device")];
    if let Some(c) = cfg {
        scopes.push((c, "config"));
    }
    if let Some(ps) = kid(root, "proxies") {
        for p in kids(ps, "proxy") {
            scopes.push((p, "proxy"));
        }
    }
    for (n, source) in scopes {
        vocab(n, "commands", "command", source, true, &mut commands);
        vocab(n, "conditionals", "conditional", source, false, &mut conditionals);
        vocab(n, "events", "event", source, false, &mut events);
        if let Some(l) = kid(n, "variables") {
            for v in kids(l, "variable") {
                let name = txt_or_attr(v, "name");
                if !name.is_empty() {
                    variables.push(json!({ "id": txt_or_attr(v, "id"), "name": name, "type": txt_or_attr(v, "type") }));
                }
            }
        }
    }

    // connections
    let mut connections = Vec::new();
    if let Some(cs) = kid(root, "connections") {
        for c in kids(cs, "connection") {
            let classes: Vec<Value> = kid(c, "classes")
                .map(|cl| {
                    kids(cl, "class")
                        .map(|k| json!({ "name": txt(k, "classname"), "autobind": truthy(&txt(k, "autobind")) }))
                        .collect()
                })
                .unwrap_or_default();
            let t = txt(c, "type");
            let f = txt(c, "facing");
            let mut id = txt(c, "id");
            if id.is_empty() {
                id = c.attribute("id").unwrap_or("").to_string();
            }
            connections.push(json!({
                "id": id,
                "name": txt(c, "connectionname"),
                "type": t,
                "type_name": connection_type_name(&t),
                "consumer": truthy(&txt(c, "consumer")),
                "facing": f,
                "facing_name": facing_name(&f),
                "classes": classes,
                "hidden": truthy(&txt(c, "hidden")),
                "linelevel": txt(c, "linelevel"),
                "audiosource": truthy(&txt(c, "audiosource")),
                "videosource": truthy(&txt(c, "videosource")),
                "proxybindingid": c.attribute("proxybindingid").unwrap_or(""),
                "idautobind": txt(c, "idautobind"),
            }));
        }
    }

    // properties and actions
    let mut properties = Vec::new();
    let mut actions = Vec::new();
    let mut tabs = Vec::new();
    let mut documentation = Value::Null;
    let mut script = Value::Null;
    if let Some(c) = cfg {
        if let Some(ps) = kid(c, "properties") {
            for p in kids(ps, "property") {
                let name = txt(p, "name");
                if name.is_empty() {
                    continue;
                }
                let ty = txt(p, "type");
                properties.push(json!({
                    "name": name,
                    "type": ty,
                    "default": txt(p, "default"),
                    "readonly": truthy(&txt(p, "readonly")),
                    "items": items_of(p),
                    "minimum": txt(p, "minimum"),
                    "maximum": txt(p, "maximum"),
                    "tooltip": txt(p, "tooltip"),
                    "password": truthy(&txt(p, "password")) || ty.eq_ignore_ascii_case("PASSWORD"),
                }));
            }
        }
        if let Some(a) = kid(c, "actions") {
            for x in kids(a, "action") {
                let name = txt(x, "name");
                let command = txt(x, "command");
                if name.is_empty() && command.is_empty() {
                    continue;
                }
                actions.push(json!({ "name": name, "command": command, "params": params_of(x) }));
            }
        }
        if let Some(t) = kid(c, "tabs") {
            for x in kids(t, "tab") {
                tabs.push(json!({ "name": x.attribute("name").unwrap_or(""), "file": x.attribute("file").unwrap_or("") }));
            }
        }
        if let Some(d) = kid(c, "documentation") {
            let file = d.attribute("file").unwrap_or("").to_string();
            let inline = own_text(d);
            if !file.is_empty() || !inline.is_empty() {
                documentation = json!({ "file": file, "inline": inline });
            }
        }
        let enc_flag = truthy(&txt(c, "encrypted"));
        if let Some(s) = kid(c, "script") {
            let encryption = s.attribute("encryption").unwrap_or("").to_string();
            let file = s.attribute("file").unwrap_or("").to_string();
            let inline_len = own_text(s).len();
            script = json!({
                "file": file,
                "encryption": encryption,
                "jit": s.attribute("jit").unwrap_or(""),
                "encrypted": enc_flag || (!encryption.is_empty() && encryption != "0"),
                "inline_bytes": inline_len,
            });
        } else if enc_flag {
            script = json!({ "file": "", "encryption": "", "jit": "", "encrypted": true, "inline_bytes": 0 });
        }
    }
    if documentation.is_null() {
        let d = txt(root, "driverdocumentation");
        if !d.is_empty() {
            documentation = json!({ "file": "", "inline": d });
        }
    }

    let replaces = list(Some(root), "replaces", "replace");
    let dependencies: Vec<Value> = kid(root, "dependencies")
        .map(|d| {
            kids(d, "dependency")
                .map(|x| {
                    let t = own_text(x);
                    json!(if t.is_empty() { x.attribute("name").unwrap_or("").to_string() } else { t })
                })
                .collect()
        })
        .unwrap_or_default();

    let control = txt(root, "control");
    let mut control_method = txt(root, "controlmethod");
    if control_method.is_empty() {
        control_method = match control.as_str() {
            "lua_gen" => "IP or other (Lua)".to_string(),
            "ir" | "ir_gen" => "IR".to_string(),
            "serial" | "serial_gen" => "Serial".to_string(),
            other => other.to_string(),
        };
    }

    Ok(json!({
        "loose": false,
        "name": txt(root, "name"),
        "manufacturer": txt(root, "manufacturer"),
        "model": txt(root, "model"),
        "creator": txt(root, "creator"),
        "version": txt(root, "version"),
        "control": control,
        "control_method": control_method,
        "method": method(connections.iter().filter(|c| c["consumer"] != false).flat_map(|c| c["classes"].as_array().into_iter().flatten()).filter_map(|c| c["name"].as_str())),
        "driver": txt(root, "driver"),
        "copyright": txt(root, "copyright"),
        "created": txt(root, "created"),
        "modified": txt(root, "modified"),
        "min_os": txt(root, "minimum_os_version"),
        "auto_update": txt(root, "auto_update"),
        "agent": truthy(&txt(root, "agent")),
        "combo": truthy(&txt(root, "combo")),
        "small_image": txt(root, "small"),
        "large_image": txt(root, "large"),
        "keywords": txt(root, "keywords"),
        "proxies": proxies,
        "categories": categories,
        "navigator_categories": navigator_categories,
        "search_types": search_types,
        "capabilities": capabilities,
        "commands": commands,
        "conditionals": conditionals,
        "events": events,
        "variables": variables,
        "connections": connections,
        "properties": properties,
        "actions": actions,
        "tabs": tabs,
        "documentation": documentation,
        "script": script,
        "replaces": replaces,
        "dependencies": dependencies,
    }))
}

/// How a driver reaches its device, from the kinds of its connections.
pub fn method<'a>(classes: impl Iterator<Item = &'a str>) -> String {
    let mut out: Vec<&str> = Vec::new();
    for c in classes {
        let m = match c.trim().to_ascii_uppercase().as_str() {
            "IR_OUT" => "IR",
            "RS_232" | "RS_485" | "RS_422" => "Serial",
            "TCP" | "UDP" | "SSL" | "WEBSOCKET" => "Network",
            "ZIGBEE" => "Zigbee",
            "RELAY" => "Relay",
            "CONTACT_SENSOR" => "Contact",
            _ => continue,
        };
        if !out.contains(&m) { out.push(m) }
    }
    out.join(", ")
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn names(v: &Value, k: &str, field: &str, cap: usize) -> Vec<String> {
    v.get(k)
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get(field).and_then(|n| n.as_str()))
                .filter(|n| !n.is_empty())
                .take(cap)
                .map(|n| n.to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn count(v: &Value, k: &str) -> usize {
    v.get(k).and_then(|x| x.as_array()).map(|a| a.len()).unwrap_or(0)
}

/// The short form of a parsed driver. File facts (`path`, `size`, ...) are left empty.
pub fn summarize(d: &Value, file: &str, kind: &str) -> Summary {
    Summary {
        file: file.to_string(),
        kind: kind.to_string(),
        name: s(d, "name"),
        manufacturer: s(d, "manufacturer"),
        model: s(d, "model"),
        creator: s(d, "creator"),
        version: s(d, "version"),
        control: s(d, "control"),
        method: s(d, "method"),
        proxies: names(d, "proxies", "type", 32),
        categories: d
            .get("categories")
            .and_then(|x| x.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()).map(|x| x.to_string()).collect())
            .unwrap_or_default(),
        agent: d.get("agent").and_then(|x| x.as_bool()).unwrap_or(false),
        created: s(d, "created"),
        modified: s(d, "modified"),
        min_os: s(d, "min_os"),
        n_commands: count(d, "commands"),
        n_events: count(d, "events"),
        n_connections: count(d, "connections"),
        n_properties: count(d, "properties"),
        n_actions: count(d, "actions"),
        has_doc: !d.get("documentation").map(|x| x.is_null()).unwrap_or(true),
        encrypted: d.pointer("/script/encrypted").and_then(|x| x.as_bool()).unwrap_or(false),
        commands: names(d, "commands", "name", 300),
        connections: names(d, "connections", "name", 300),
        error: if d.get("loose").and_then(|x| x.as_bool()).unwrap_or(false) {
            Some("The XML of this driver is not well formed; only its basic fields could be read.".into())
        } else {
            None
        },
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------- documentation

/// The words of an HTML page: one line per block, lists with dashes, links with their address.
pub fn html_to_text(html: &str) -> String {
    let re = |p: &str| regex::Regex::new(p).expect("a valid pattern");
    let t = re(r"(?is)<!--.*?-->|<(style|script|head|noscript)\b.*?</(style|script|head|noscript)\s*>").replace_all(html, "").into_owned();
    let t = re(r"\s+").replace_all(&t, " ").into_owned();
    let t = re(r#"(?i)<a\b[^>]*href=["'](https?://[^"']+)["'][^>]*>(.*?)</a>"#).replace_all(&t, "$2 ($1)").into_owned();
    let t = re(r"(?i)<li\b[^>]*>").replace_all(&t, "\n- ").into_owned();
    let t = re(r"(?i)<h[1-6]\b[^>]*>").replace_all(&t, "\n\n").into_owned();
    let t = re(r"(?i)</t[dh]>\s*<t[dh]\b[^>]*>").replace_all(&t, "  |  ").into_owned();
    let t = re(r"(?i)<(br|/p|/div|/tr|/h[1-6]|/ul|/ol|/table|p|div)\b[^>]*>").replace_all(&t, "\n").into_owned();
    let t = c4_ctx::c4_core::unescape(&re(r"<[^>]*>").replace_all(&t, "").replace("&nbsp;", " "));
    let lines: Vec<&str> = t.lines().map(str::trim).collect();
    re(r"\n{3,}").replace_all(lines.join("\n").trim(), "\n\n").into_owned()
}

/// Turn RTF into plain text. Good enough to read a driver's documentation.
pub fn rtf_to_text(rtf: &str) -> String {
    const SKIP: &[&str] = &[
        "fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "header", "footer", "themedata",
        "colorschememapping", "latentstyles", "datastore", "generator", "listtable", "listoverridetable",
        "rsidtbl", "mmathPr", "xmlnstbl", "fldinst", "shppict", "nonshppict", "pgdsctbl",
    ];
    let b = rtf.as_bytes();
    let mut out = String::new();
    let mut stack: Vec<bool> = Vec::new(); // skip flag per group
    let mut skip = false;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' => {
                stack.push(skip);
                i += 1;
            }
            b'}' => {
                skip = stack.pop().unwrap_or(false);
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= b.len() {
                    break;
                }
                let c = b[i];
                if c == b'\\' || c == b'{' || c == b'}' {
                    if !skip {
                        out.push(c as char);
                    }
                    i += 1;
                } else if c == b'\'' {
                    let hex = rtf.get(i + 1..i + 3).unwrap_or("");
                    if let (false, Ok(n)) = (skip, u8::from_str_radix(hex, 16)) {
                        // Windows-1252 is close enough to Latin-1 for documentation text.
                        out.push(match n {
                            0x91 | 0x92 => '\'',
                            0x93 | 0x94 => '"',
                            0x95 => '\u{2022}',
                            0x96 | 0x97 => '-',
                            0x85 => '\u{2026}',
                            _ => n as char,
                        });
                    }
                    i += 3;
                } else if c == b'*' {
                    skip = true;
                    i += 1;
                } else if c == b'~' {
                    if !skip {
                        out.push(' ');
                    }
                    i += 1;
                } else if c.is_ascii_alphabetic() {
                    let start = i;
                    while i < b.len() && b[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = &rtf[start..i];
                    let num_start = i;
                    if i < b.len() && (b[i] == b'-' || b[i].is_ascii_digit()) {
                        i += 1;
                        while i < b.len() && b[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let num = &rtf[num_start..i];
                    if i < b.len() && b[i] == b' ' {
                        i += 1;
                    }
                    if SKIP.contains(&word) {
                        skip = true;
                    } else if !skip {
                        match word {
                            "par" | "line" | "row" | "sect" | "page" => out.push('\n'),
                            "tab" | "cell" => out.push('\t'),
                            "u" => {
                                if let Ok(n) = num.parse::<i32>() {
                                    let cp = if n < 0 { (n + 65536) as u32 } else { n as u32 };
                                    if let Some(ch) = char::from_u32(cp) {
                                        out.push(ch);
                                    }
                                    // the fallback character that follows \uN
                                    if i < b.len() && b[i] != b'\\' && b[i] != b'{' && b[i] != b'}' {
                                        i += 1;
                                    }
                                }
                            }
                            "bullet" => out.push('\u{2022}'),
                            "emdash" | "endash" => out.push('-'),
                            "lquote" | "rquote" => out.push('\''),
                            "ldblquote" | "rdblquote" => out.push('"'),
                            _ => {}
                        }
                    }
                } else {
                    i += 1;
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                let start = i;
                while i < b.len() && !matches!(b[i], b'{' | b'}' | b'\\' | b'\r' | b'\n') {
                    i += 1;
                }
                if !skip {
                    out.push_str(&String::from_utf8_lossy(&b[start..i]));
                }
            }
        }
    }
    // tidy: no more than one blank line in a row
    let mut tidy = String::with_capacity(out.len());
    let mut blank = 0;
    for line in out.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        tidy.push_str(l);
        tidy.push('\n');
    }
    tidy.trim().to_string()
}

/// Remove what must never run from documentation HTML. The UI also shows it in a frame
/// that cannot run scripts; this is the second lock.
pub fn clean_html(html: &str) -> String {
    let mut out = html.to_string();
    for pat in [
        r"(?is)<script\b.*?</script\s*>",
        r"(?is)<script\b[^>]*>",
        r"(?is)<iframe\b.*?</iframe\s*>",
        r"(?is)<(object|embed|link|meta|base)\b[^>]*>",
        r#"(?i)\son[a-z]+\s*=\s*"[^"]*""#,
        r"(?i)\son[a-z]+\s*=\s*'[^']*'",
        r"(?i)\son[a-z]+\s*=\s*[^\s>]+",
    ] {
        if let Ok(re) = regex::Regex::new(pat) {
            out = re.replace_all(&out, "").into_owned();
        }
    }
    if let Ok(re) = regex::Regex::new(r"(?i)javascript:") {
        out = re.replace_all(&out, "blocked:").into_owned();
    }
    out
}

/// Shape documentation bytes for the UI: `{ kind, text, html, source }`.
pub fn shape_doc(source: &str, bytes: &[u8]) -> Value {
    let text = decode_text(bytes);
    let head = text.trim_start();
    let lower_src = source.to_ascii_lowercase();
    if head.starts_with("{\\rtf") || lower_src.ends_with(".rtf") {
        json!({ "kind": "rtf", "source": source, "text": rtf_to_text(&text), "html": Value::Null })
    } else if lower_src.ends_with(".html") || lower_src.ends_with(".htm") || head.starts_with("<!") || head.to_ascii_lowercase().starts_with("<html") {
        json!({ "kind": "html", "source": source, "text": html_to_text(&text), "html": clean_html(&text) })
    } else {
        // Markdown is laid out by the screen itself: its `##` are headings, not frames.
        let shown = if lower_src.ends_with(".md") { text.trim().to_string() } else { tidy_text(&text) };
        json!({ "kind": "text", "source": source, "text": shown, "html": Value::Null })
    }
}

/// Plain documentation without its drawn frames: rows of `#`, `=` or `*` say nothing on a screen that has headings of
/// its own. A line framed by them keeps its words. More than one empty line in a row becomes one.
pub fn tidy_text(text: &str) -> String {
    let frame = |c: char| matches!(c, '#' | '=' | '*' | '~' | '_');
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.chars().count() >= 3 && t.chars().all(|c| frame(c) || c == '-') {
            continue;
        }
        // "### Setup ###" and "# Setup": the words alone. A line of code or a list ("- one") is left as it is.
        let inner = t.trim_matches(|c: char| frame(c)).trim();
        let kept = if inner.len() < t.len() && !inner.is_empty() && (t.starts_with("##") || t.ends_with('#') || t.starts_with("**") || t.starts_with("==")) { inner } else { line.trim_end() };
        if kept.trim().is_empty() && out.last().map_or(true, |l| l.trim().is_empty()) {
            continue;
        }
        out.push(kept);
    }
    out.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_documentation_loses_its_drawn_frames() {
        let doc = "########################\n#  Garden Amplifier   #\n########################\n\n\n\nSetup\n=====\n- Plug it in\n- Give it its address\n\n** Notes **\nlevel = 5 * 2\n----\n";
        assert_eq!(tidy_text(doc), "Garden Amplifier\n\nSetup\n- Plug it in\n- Give it its address\n\nNotes\nlevel = 5 * 2");
        assert_eq!(shape_doc("inline", doc.as_bytes())["text"], tidy_text(doc));
        assert_eq!(tidy_text("One line"), "One line");
        assert_eq!(shape_doc("README.md", b"## Setup\ntext")["text"], "## Setup\ntext");
    }

    const SAMPLE: &str = r#"<?xml version="1.0"?>
<devicedata>
  <name>Sample Light</name><manufacturer>Acme</manufacturer><model>L-1</model><version>12</version>
  <control>lua_gen</control><creator>Tester</creator>
  <proxies qty="1"><proxy proxybindingid="5001" name="Sample">light_v2</proxy></proxies>
  <composer_categories><category>Lighting</category></composer_categories>
  <capabilities><dimmer>True</dimmer><nested><a/><b/></nested></capabilities>
  <events><event><id>1</id><name>Pressed</name><description>NAME was pressed</description></event></events>
  <connections>
    <connection><id>5001</id><connectionname>Light</connectionname><type>2</type><consumer>False</consumer>
      <classes><class><classname>LIGHT_V2</classname></class></classes></connection>
    <connection><id>6001</id><connectionname>Network</connectionname><type>4</type><consumer>True</consumer>
      <classes><class><classname>TCP</classname><autobind>True</autobind></class></classes></connection>
  </connections>
  <config>
    <documentation file="www/documentation.html"/>
    <script file="driver.lua" encryption="2"/>
    <properties>
      <property><name>Log Level</name><type>LIST</type><default>Off</default><readonly>false</readonly>
        <items><item>Off</item><item>On</item></items></property>
      <property><name>Secret</name><type>STRING</type><password>true</password></property>
    </properties>
    <actions><action><name>Test</name><command>TEST</command></action></actions>
    <commands><command><name>Blink</name><description>Blink NAME</description>
      <params><param><name>Times</name><type>RANGED_INTEGER</type><minimum>1</minimum><maximum>9</maximum></param></params>
    </command></commands>
  </config>
</devicedata>"#;

    #[test]
    fn parses_the_main_parts() {
        let d = parse(SAMPLE).unwrap();
        assert_eq!(d["name"], "Sample Light");
        assert_eq!(d["proxies"][0]["type"], "light_v2");
        assert_eq!(d["connections"].as_array().unwrap().len(), 2);
        assert_eq!(d["connections"][1]["type_name"], "Network");
        assert_eq!(d["connections"][1]["classes"][0]["autobind"], true);
        assert_eq!(d["properties"][0]["items"][1], "On");
        assert_eq!(d["properties"][1]["password"], true);
        assert_eq!(d["actions"][0]["command"], "TEST");
        assert_eq!(d["commands"][0]["params"][0]["maximum"], "9");
        assert_eq!(d["script"]["encrypted"], true);
        assert_eq!(d["capabilities"][1]["value"], "(2 entries)");
        let s = summarize(&d, "sample.c4z", "c4z");
        assert_eq!(s.n_connections, 2);
        assert_eq!(method(["RS_232", "TCP", "SSL", "STEREO"].into_iter()), "Serial, Network");
        assert_eq!(method(["HDMI"].into_iter()), "");
        assert!(s.has_doc && s.encrypted);
        assert_eq!(s.commands, vec!["Blink"]);
    }

    #[test]
    fn loose_xml_still_gives_the_basics() {
        let d = parse("<devicedata><name>Odd & Even</name><model>X</model><version>3</version></devicedata>").unwrap();
        assert_eq!(d["loose"], true);
        assert_eq!(d["model"], "X");
        assert!(summarize(&d, "odd.c4i", "c4i").error.is_some());
    }

    #[test]
    fn rejects_what_is_not_a_driver() {
        assert!(parse("<html/>").is_err());
        assert!(load_bytes("x.c4z", b"not a zip").is_err());
    }

    #[test]
    fn rtf_becomes_text() {
        let t = rtf_to_text(r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\f0\fs20 Hello\par World \'93quoted\'94\par}");
        assert_eq!(t, "Hello\nWorld \"quoted\"");
    }

    #[test]
    fn html_becomes_text() {
        let t = html_to_text("<html><head><title>x</title><style>p{}</style></head><body><h1>Lamp &amp; Co</h1><p>First\n line.<br>Second</p><ul><li>One</li><li><a href='https://example.com/a'>Two</a></li></ul><table><tr><td>a</td><td>b</td></tr></table></body></html>");
        assert_eq!(t, "Lamp & Co\n\nFirst line.\nSecond\n\n- One\n- Two (https://example.com/a)\na  |  b");
    }

    #[test]
    fn html_loses_its_scripts() {
        let h = clean_html(r#"<p onclick="x()">Hi</p><script>alert(1)</script><a href="javascript:x">y</a>"#);
        assert!(!h.contains("script>") && !h.contains("onclick") && !h.contains("javascript:"));
        assert!(h.contains("<p>Hi</p>"));
    }
}
