//! Our own drivers: make, copy, edit, check, pack, test and release them. A port of
//! `engine/driver_workshop.py`, with editing added.
//!
//! A driver is a folder: `driver.xml` (what it is), `driver.lua` (what it does), `www/`
//! (documentation, icons). Everything but [`test`] works on this computer only. What is
//! packed never carries hidden files; a removed file goes to `.removed` in the folder.

use c4_ctx::c4_core::{esc, place, Element};
use crate::{codes, driverfile, library, sim};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use regex::bytes::Regex as BytesRegex;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// What a driver was before an AI changed it, by the time of the question.
pub(crate) const BEFORE: &str = ".before-ai";
const SKIP: &[&str] = &[".git", ".workshop.json", ".removed", BEFORE, "__pycache__", ".DS_Store"];

const XML: &str = r#"<devicedata>
  <copyright>Copyright {year} {maker}</copyright>
  <creator>{maker}</creator>
  <manufacturer>{maker}</manufacturer>
  <name>{name}</name>
  <model>{name}</model>
  <created>{now}</created>
  <modified>{now}</modified>
  <version>1</version>
  <auto_update>false</auto_update>
  <minimum_auto_update_version>1</minimum_auto_update_version>
  <small>devices_sm\c4.gif</small>
  <large>devices_lg\c4.gif</large>
  <control>lua_gen</control>
  <driver>DriverWorks</driver>
  <combo>True</combo>
  <config>
    <script file="driver.lua"/>
    <documentation file="www/documentation.html"/>
    <properties>
      <property><name>Driver Status</name><type>STRING</type><default>Starting</default><readonly>true</readonly></property>
      <property><name>Debug</name><type>LIST</type><items><item>Off</item><item>On</item></items><default>Off</default><readonly>false</readonly></property>{address}
    </properties>
    <actions><action><name>Test</name><command>Test</command></action></actions>
    <commands>
      <command><id>1</id><name>Say Hello</name><description>Send hello from NAME</description><params/></command>
    </commands>
  </config>
  <proxies/>
  <capabilities/>
  <connections/>
  <events><event><id>1</id><name>Said Hello</name><description>When NAME says hello</description></event></events>
</devicedata>
"#;

const ADDRESS: &str = "\n      <property><name>IP Address</name><type>STRING</type><default></default><readonly>false</readonly></property>";

const LUA: &str = r#"-- {name}
local function log(...) if Properties["Debug"] == "On" then print(...) end end

function OnDriverLateInit()
  for p in pairs(Properties) do OnPropertyChanged(p) end
  C4:UpdateProperty("Driver Status", "Ready")
end

function OnPropertyChanged(name) log("setting", name, Properties[name]) end

-- programming commands arrive here; buttons on the driver's Actions tab arrive as LUA_ACTION
function ExecuteCommand(cmd, params)
  params = params or {}
  if cmd == "LUA_ACTION" then cmd = params.ACTION end
  log("command", cmd)
  if cmd == "Say Hello" or cmd == "Test" then
    C4:UpdateProperty("Driver Status", "Hello")
    C4:FireEvent("Said Hello")
  end
end
"#;

/// `~` and `~/...` as the home folder.
pub fn expand_home(path: &str) -> PathBuf {
    if path == "~" {
        return place::home();
    }
    match path.strip_prefix("~/") {
        Some(rest) => place::home().join(rest),
        None => PathBuf::from(path),
    }
}

/// Start an infrared or serial driver: one `driver.xml`, packed as a `.c4i`.
#[allow(clippy::too_many_arguments)]
pub async fn create_codes(ctx: &Ctx, name: &str, maker: &str, model: &str, creator: &str, kind: &str, control: &str, folder: Option<&str>) -> AreaResult {
    if !matches!(control, "ir" | "serial") {
        return Err(AreaError::bad_request("control is ir, serial or network."));
    }
    let xml = codes::fresh(name, maker, model, creator, kind, control == "serial")?;
    let p = new_folder(name, folder)?;
    if p.exists() && std::fs::read_dir(&p)?.next().is_some() {
        return Err(AreaError::conflict(format!("{} already has files in it. Give the driver another name.", p.display())));
    }
    std::fs::create_dir_all(&p)?;
    std::fs::write(p.join("driver.xml"), xml)?;
    std::fs::write(p.join(".workshop.json"), json!({ "kind": "c4i" }).to_string())?;
    remember(ctx, &p, true)?;
    Ok(head(&p, None))
}

/// Start a driver from a working starter. Refuses a folder that already has files in it.
pub fn new_driver(folder: &Path, name: &str, maker: &str, address: bool) -> AreaResult<PathBuf> {
    if name.trim().is_empty() {
        return Err(AreaError::bad_request("The driver needs a name."));
    }
    if folder.exists() && std::fs::read_dir(folder)?.next().is_some() {
        return Err(AreaError::conflict(format!(
            "{} already has files in it. Pick an empty or a new folder.",
            folder.display()
        )));
    }
    std::fs::create_dir_all(folder.join("www"))?;
    let now = chrono::Local::now();
    let stamp = now.format("%m/%d/%Y %I:%M %p").to_string();
    let n = esc(name);
    let xml = XML
        .replace("{name}", &n)
        .replace("{maker}", &esc(maker))
        .replace("{now}", &stamp)
        .replace("{year}", &now.format("%Y").to_string())
        .replace("{address}", if address { ADDRESS } else { "" });
    std::fs::write(folder.join("driver.xml"), xml)?;
    std::fs::write(folder.join("driver.lua"), LUA.replace("{name}", &name.replace('\n', " ")))?;
    std::fs::write(
        folder.join("www/documentation.html"),
        format!("<html><body><h1>{n}</h1></body></html>\n"),
    )?;
    Ok(folder.to_path_buf())
}

/// The files of a driver, from its folder or from a packed `.c4z`: path inside the driver
/// (with `/`) to content.
pub fn files(src: &Path) -> AreaResult<BTreeMap<String, Vec<u8>>> {
    let mut out = BTreeMap::new();
    if src.is_dir() {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> std::io::Result<()> {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().to_string();
                if SKIP.contains(&name.as_str()) {
                    continue;
                }
                let path = entry.path();
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    walk(root, &path, out)?;
                } else if kind.is_file() && !name.ends_with(".c4z") && !(dir == root && name.ends_with(".c4i")) {
                    let rel = path
                        .strip_prefix(root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace(std::path::MAIN_SEPARATOR, "/");
                    out.insert(rel, std::fs::read(&path)?);
                }
            }
            Ok(())
        }
        walk(src, src, &mut out)?;
        return Ok(out);
    }
    let file =
        std::fs::File::open(src).map_err(|e| AreaError::not_found(format!("Cannot open {}: {e}", src.display())))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| AreaError::bad_request(format!("{} is neither a driver folder nor a .c4z file: {e}", src.display())))?;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| AreaError::bad_request(format!("Cannot read the .c4z file: {e}")))?;
        let name = entry
            .name()
            .map(|n| n.into_owned())
            .map_err(|e| AreaError::bad_request(format!("The .c4z file has a member with an unreadable name: {e}")))?;
        if entry.is_dir() || name.ends_with('/') {
            continue;
        }
        if entry.size() > 256 * 1024 * 1024 {
            return Err(AreaError::bad_request(format!("{name} inside the .c4z file is too large.")));
        }
        let mut data = Vec::new();
        entry
            .read_to_end(&mut data)
            .map_err(|e| AreaError::bad_request(format!("Cannot unpack {name}: {e}")))?;
        out.insert(name, data);
    }
    Ok(out)
}

/// One thing [`check`] found.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Issue {
    /// True: it will not work. False: worth a look.
    pub bad: bool,
    /// The file it is in.
    pub file: String,
    /// The line, 0 when there is none.
    pub line: u32,
    /// What is wrong.
    pub text: String,
}

fn text_of<'a>(e: &'a Element, path: &str) -> &'a str {
    e.find_text(path).unwrap_or("").trim()
}

/// What is wrong with a driver, mistakes first.
pub fn check(src: &Path) -> AreaResult<Vec<Issue>> {
    static FIRE: OnceLock<BytesRegex> = OnceLock::new();
    static SECRET: OnceLock<BytesRegex> = OnceLock::new();
    let fire = FIRE.get_or_init(|| BytesRegex::new(r#"C4:FireEvent\(\s*"([^"]+)""#).expect("a valid pattern"));
    let secret = SECRET.get_or_init(|| {
        BytesRegex::new(r#"(?i)(password|api_?key|secret|token)\s*=\s*["'][^"']{6,}"#).expect("a valid pattern")
    });

    let fs = files(src)?;
    let xml_text = fs.get("driver.xml").map(|b| driverfile::decode_text(b)).unwrap_or_default();
    let line_of = |what: &str| if what.is_empty() { 0 } else { xml_text.find(what).map_or(0, |i| xml_text[..i].matches('\n').count() as u32 + 1) };
    let mut out: Vec<Issue> = Vec::new();
    let mut say = |bad: bool, file: &str, line: u32, text: String| out.push(Issue { bad, file: file.into(), line, text });
    if !fs.contains_key("driver.xml") {
        say(true, "", 0, "there is no driver.xml at the top level".into());
        return Ok(out);
    }
    if let Err(e) = roxmltree::Document::parse_with_options(&xml_text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }) {
        say(true, "driver.xml", e.pos().row, format!("driver.xml is not valid: {e}"));
        return Ok(out);
    }
    let t = match Element::parse(&xml_text) {
        Ok(t) => t,
        Err(e) => {
            say(true, "driver.xml", 0, format!("driver.xml is not valid: {e}"));
            return Ok(out);
        }
    };
    if t.name != "devicedata" {
        say(true, "driver.xml", 1, "driver.xml must start with <devicedata>".into());
    }
    for k in ["name", "manufacturer", "model", "version", "control"] {
        if text_of(&t, k).is_empty() {
            say(true, "driver.xml", 0, format!("driver.xml has no <{k}>"));
        }
    }
    let version = text_of(&t, "version");
    if !version.is_empty() && !version.bytes().all(|b| b.is_ascii_digit()) {
        say(false, "driver.xml", line_of("<version>"), "<version> should be a whole number".into());
    }
    for tag in ["script", "documentation"] {
        for e in t.iter(tag) {
            let Some(f) = e.attr("file").filter(|f| !f.is_empty()) else { continue };
            let there = fs.keys().any(|n| n == f || n.starts_with(&format!("{f}.")));
            if !there {
                let msg = format!("<{tag}> points to {f}, which is not in the driver");
                say(tag == "script", "driver.xml", line_of(&format!("\"{f}\"")), msg);
            }
        }
    }
    for (what, path, key) in [
        ("connection id", "connections/connection", "id"),
        ("event id", "events/event", "id"),
        ("command id", "config/commands/command", "id"),
        ("command name", "config/commands/command", "name"),
        ("setting name", "config/properties/property", "name"),
    ] {
        let values: Vec<&str> = t
            .find_all(path)
            .into_iter()
            .filter_map(|e| e.child_text(key))
            .filter(|v| !v.is_empty())
            .collect();
        let mut twice: Vec<&str> = values
            .iter()
            .filter(|v| values.iter().filter(|x| x == v).count() > 1)
            .copied()
            .collect();
        twice.sort_unstable();
        twice.dedup();
        for d in twice {
            let msg = format!("{what} {d} is used more than once");
            say(what != "connection id", "driver.xml", line_of(&format!("<{key}>{d}</{key}>")), msg);
        }
    }
    for p in t.find_all("config/properties/property").into_iter().filter(|p| text_of(p, "type").starts_with("RANGED_")) {
        let of = |k: &str| text_of(p, k).parse::<f64>().ok();
        if let (Some(lo), Some(hi)) = (of("minimum"), of("maximum")) {
            if lo > hi {
                let name = text_of(p, "name");
                say(true, "driver.xml", line_of(&format!("<name>{name}</name>")), format!("the setting \"{name}\" goes from {} to {}: its smallest value is above its largest, so no value fits", text_of(p, "minimum"), text_of(p, "maximum")));
            }
        }
    }
    let ids: Vec<&str> = t
        .find_all("connections/connection")
        .into_iter()
        .filter_map(|c| c.child_text("id"))
        .collect();
    for p in t.find_all("proxies/proxy") {
        if let Some(b) = p.attr("proxybindingid").filter(|b| !b.is_empty()) {
            if !ids.contains(&b) {
                say(false, "driver.xml", line_of(&format!("\"{b}\"")), format!("proxy '{}' uses connection {b}, which driver.xml does not list", p.text.trim()));
            }
        }
    }
    let events: Vec<&str> = t
        .find_all("events/event")
        .into_iter()
        .filter_map(|e| e.child_text("name"))
        .collect();
    for (n, b) in &fs {
        if n.ends_with(".lua") {
            if let Some((line, err)) = sim::syntax(n, b) {
                say(true, n, line, err);
            }
            for c in fire.captures_iter(b) {
                let e = String::from_utf8_lossy(&c[1]).to_string();
                let line = b[..c.get(0).map_or(0, |m| m.start())].iter().filter(|x| **x == b'\n').count() as u32 + 1;
                if !events.contains(&e.as_str()) {
                    say(false, n, line, format!("fires event '{e}', which driver.xml does not list (fine only if the driver adds it itself)"));
                }
            }
        }
        if let Some(m) = secret.find(b) {
            let line = b[..m.start()].iter().filter(|x| **x == b'\n').count() as u32 + 1;
            say(false, n, line, "seems to have a password or key written in it".into());
        }
    }
    for (bad, line, text) in codes::mistakes(&xml_text) {
        out.push(Issue { bad, file: "driver.xml".into(), line, text });
    }
    out.sort_by_key(|i| !i.bad);
    Ok(out)
}

fn version_re() -> &'static BytesRegex {
    static R: OnceLock<BytesRegex> = OnceLock::new();
    R.get_or_init(|| BytesRegex::new(r"<version>\s*(\d+)\s*</version>").expect("a valid pattern"))
}

/// With these two tags the controller takes an update of the driver while it runs; without them it asks for a restart of the
/// Director (its Driver Update agent answers `requires_restart`, proven on OS 3.4.2 on 2026-11-25 and in the house since).
/// `false` keeps Control4's online updater away from a driver of ours. `None`: the driver says something about it already.
fn updates_live(xml: &[u8]) -> Option<Vec<u8>> {
    let has = |tag: &[u8]| xml.windows(tag.len()).any(|w| w == tag);
    if has(b"<auto_update>") || has(b"<minimum_auto_update_version>") { return None }
    let m = version_re().find(xml)?;
    let mut out = xml[..m.end()].to_vec();
    out.extend_from_slice(b"\n  <auto_update>false</auto_update>\n  <minimum_auto_update_version>1</minimum_auto_update_version>");
    out.extend_from_slice(&xml[m.end()..]);
    Some(out)
}

fn version_of(xml: &[u8]) -> Option<u64> {
    let c = version_re().captures(xml)?;
    std::str::from_utf8(&c[1]).ok()?.parse().ok()
}

/// Build the `.c4z` of a driver folder, next to its files. The version in `driver.xml`
/// goes up by itself when the contents changed since the last pack, because a controller
/// only takes an update whose number is higher. Returns the file and its version.
pub fn pack(folder: &Path) -> AreaResult<(PathBuf, u64)> { pack_from(folder, 0) }
/// The same, with a version that is at least `least`.
pub fn pack_from(folder: &Path, least: u64) -> AreaResult<(PathBuf, u64)> {
    if !folder.is_dir() {
        return Err(AreaError::not_found(format!("{} is not a folder.", folder.display())));
    }
    let mut body = files(folder)?;
    let base = folder
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "driver".to_string());
    let safe: String = {
        let mut s = String::new();
        let mut last_was_bad = false;
        for c in base.chars() {
            if c.is_alphanumeric() || matches!(c, '_' | '.' | '-') {
                s.push(c);
                last_was_bad = false;
            } else if !last_was_bad {
                s.push('_');
                last_was_bad = true;
            }
        }
        s.to_lowercase()
    };
    let single = kind_of(folder) == "c4i";
    let out = folder.join(format!("{safe}.{}", if single { "c4i" } else { "c4z" }));
    let mut xml = body
        .get("driver.xml")
        .cloned()
        .ok_or_else(|| AreaError::bad_request("There is no driver.xml at the top level of this folder."))?;
    let Some(mut version) = version_of(&xml) else {
        return Err(AreaError::bad_request("driver.xml has no whole-number <version>."));
    };

    // A driver of ours never needs a restart to be updated.
    if let Some(live) = updates_live(&xml).filter(|_| !single) {
        std::fs::write(folder.join("driver.xml"), &live)?;
        body.insert("driver.xml".to_string(), live.clone());
        xml = live;
    }
    let hash = fingerprint(&body);

    let state_path = folder.join(".workshop.json");
    let last: Option<serde_json::Value> = std::fs::read(&state_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let mut next = least.max(version);
    if let Some(last) = &last {
        let last_version = last["version"].as_u64().unwrap_or(0);
        if last["hash"].is_string() && last["hash"].as_str() != Some(hash.as_str()) && version <= last_version {
            next = least.max(last_version + 1);
        }
    }
    if next != version {
        version = next;
        let bumped = version_re().replace(&xml, format!("<version>{version}</version>").as_bytes()).into_owned();
        std::fs::write(folder.join("driver.xml"), &bumped)?;
        body.insert("driver.xml".to_string(), bumped);
    }

    let state = json!({ "hash": hash, "version": version, "kind": if single { "c4i" } else { "c4z" } }).to_string();
    if single {
        if body.len() > 1 {
            return Err(AreaError::bad_request("A .c4i driver is one file: only driver.xml can be in it. Copy a .c4z driver to add more files."));
        }
        let tmp = folder.join(format!("{safe}.tmp"));
        std::fs::write(&tmp, &body["driver.xml"])?;
        std::fs::rename(&tmp, &out)?;
        std::fs::write(&state_path, state)?;
        return Ok((out, version));
    }

    let tmp = folder.join(format!("{safe}.c4z.tmp"));
    std::fs::write(&tmp, zipped(&body)?)?;
    std::fs::rename(&tmp, &out)?;
    std::fs::write(&state_path, state)?;
    Ok((out, version))
}

/// What tells one state of a driver from another. It leaves the version number out, so a bump alone is not a change.
fn fingerprint(body: &BTreeMap<String, Vec<u8>>) -> String {
    let mut h = Sha256::new();
    for (n, b) in body {
        h.update(n.as_bytes());
        if n == "driver.xml" { h.update(version_re().replace(b, &b""[..])) } else { h.update(b) }
    }
    hex::encode(h.finalize())
}

/// The files as one .c4z, always the same bytes for the same files.
fn zipped(body: &BTreeMap<String, Vec<u8>>) -> AreaResult<Vec<u8>> {
    let fixed_time = zip::DateTime::from_date_and_time(2026, 1, 1, 0, 0, 0)
        .map_err(|_| AreaError::internal("cannot build the archive date"))?;
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(fixed_time);
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    // OS 4 takes a driver only when driver.xml is the first thing in the file.
    let xml = |n: &str| n == "driver.xml";
    for (n, b) in body.iter().filter(|(n, _)| xml(n)).chain(body.iter().filter(|(n, _)| !xml(n))) {
        z.start_file(n.as_str(), options).map_err(|e| AreaError::internal(format!("cannot write the .c4z file: {e}")))?;
        z.write_all(b)?;
    }
    Ok(z.finish().map_err(|e| AreaError::internal(format!("cannot finish the .c4z file: {e}")))?.into_inner())
}

/// One field of the head of a driver, everything else untouched. A field that is not there is written after the name.
fn head_field(xml: &str, tag: &str, to: &str) -> AreaResult<String> {
    let new = format!("<{tag}>{}</{tag}>", esc(to));
    let re = regex::Regex::new(&format!(r"(?s)<{tag}\s*/>|<{tag}>.*?</{tag}>")).expect("a valid pattern");
    let out = if re.is_match(xml) { re.replace(xml, regex::NoExpand(&new)).into_owned() } else { xml.replacen("</name>", &format!("</name>\n  {new}"), 1) };
    if driverfile::parse(&out).map_err(AreaError::bad_request)?[tag] != to {
        return Err(AreaError::unsupported(format!("The {tag} of this driver is written in a way that cannot be changed here.")));
    }
    Ok(out)
}

/// `export_as`: a copy of a driver file with another manufacturer, model or creator in it, into a folder. The file on
/// this computer and the one on the controller stay as they are.
pub async fn export_as(ctx: &Ctx, file: &str, sha: Option<&str>, to: &str, head: &[(&str, &str)], replace: bool) -> AreaResult {
    let v = library::version_of(&*library::get(ctx).await?, file, sha)?;
    let src = PathBuf::from(&v.path);
    let one = src.extension().is_some_and(|e| e.eq_ignore_ascii_case("c4i"));
    let mut all = if one { BTreeMap::from([("driver.xml".to_string(), std::fs::read(&src)?)]) } else { files(&src)? };
    let old = driverfile::decode_text(all.get("driver.xml").ok_or_else(|| AreaError::bad_request("This driver has no driver.xml at the top level."))?);
    let now = driverfile::parse(&old).map_err(AreaError::bad_request)?;
    let mut xml = utf8_head(&old);
    let mut changed = false;
    for (tag, value) in head {
        if now[*tag].as_str().unwrap_or("") == value.trim() { continue }
        (xml, changed) = (head_field(&xml, tag, value.trim())?, true);
    }
    // Nothing else in it: then it is exactly the same file.
    if !changed { return library::copy_out(ctx, file, sha, to, replace).await }
    all.insert("driver.xml".into(), xml.clone().into_bytes());
    let bytes = if one { xml.into_bytes() } else { zipped(&all)? };
    let dir = expand_home(to.trim());
    if !dir.is_absolute() || !dir.is_dir() { return Err(AreaError::not_found(format!("There is no folder at {}.", dir.display()))) }
    let out = dir.join(src.file_name().unwrap_or_default());
    if out.exists() && !replace && std::fs::read(&out)? != bytes {
        return Err(AreaError::new(409, "needs_confirm", format!("{} is already there with other contents. Copying over it loses that copy.", out.display())));
    }
    let tmp = out.with_extension("tmp-copy");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &out)?;
    if std::fs::read(&out)? != bytes { return Err(AreaError::not_confirmed("The copy does not read back the same.")) }
    Ok(json!({ "path": out.to_string_lossy(), "version": v.version, "already": false, "changed": true }))
}


// ---------------------------------------------------------------------------- the folders

/// `c4i` for a driver that is one XML file, else `c4z`.
fn kind_of(folder: &Path) -> String {
    std::fs::read(folder.join(".workshop.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v["kind"].as_str().map(str::to_string)).unwrap_or_else(|| "c4z".into())
}

/// Where new drivers go: beside everything else this program keeps when that has a folder of its own (`C4D_DATA_DIR`, a
/// second copy or a test), else in the documents of the person.
pub fn home() -> PathBuf {
    if let Some(d) = std::env::var_os("C4D_DATA_DIR").filter(|d| !d.is_empty()) { return PathBuf::from(d).join("drivers").join("Workshop") }
    dirs::document_dir().or_else(|| dirs::home_dir().map(|h| h.join("Documents"))).unwrap_or_else(|| PathBuf::from("/")).join("Control4").join("Workshop")
}

/// A driver folder that exists, by its full path.
pub(crate) fn at(folder: &str) -> AreaResult<PathBuf> {
    let p = expand_home(folder.trim());
    if !p.is_absolute() {
        return Err(AreaError::bad_request("Give the full path of the driver's folder."));
    }
    if !p.join("driver.xml").is_file() {
        return Err(AreaError::not_found(format!("There is no driver (driver.xml) in {}.", p.display())));
    }
    Ok(p)
}

/// A file inside a driver, never outside it.
pub(crate) fn member(folder: &Path, name: &str) -> AreaResult<PathBuf> {
    let ok = !name.trim().is_empty() && !name.contains('\\') && !name.starts_with('.') && Path::new(name).components().all(|c| matches!(c, std::path::Component::Normal(x) if !SKIP.contains(&x.to_string_lossy().as_ref())));
    if !ok {
        return Err(AreaError::bad_request("Give a file name inside the driver, for example www/icon.png."));
    }
    let p = folder.join(name);
    // A link could lead out of the folder.
    let mut up = p.as_path();
    while up != folder {
        if up.is_symlink() {
            return Err(AreaError::bad_request("Links are not followed. Copy the file into the driver."));
        }
        up = up.parent().unwrap_or(folder);
    }
    Ok(p)
}

/// The name a folder's driver gets as a file.
fn file_stem(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') { c } else { '_' }).collect::<String>().to_lowercase();
    s.split('_').filter(|x| !x.is_empty()).collect::<Vec<_>>().join("_").trim_matches('.').to_string()
}

fn new_folder(name: &str, folder: Option<&str>) -> AreaResult<PathBuf> {
    match folder.map(str::trim).filter(|f| !f.is_empty()) {
        Some(f) => {
            let p = expand_home(f);
            if p.is_absolute() { Ok(p) } else { Err(AreaError::bad_request("Give the full path of a new folder.")) }
        }
        None => {
            let s = file_stem(name);
            if s.is_empty() { return Err(AreaError::bad_request("The driver needs a name.")) }
            Ok(home().join(s))
        }
    }
}

fn remember(ctx: &Ctx, folder: &Path, on: bool) -> AreaResult<()> {
    let mut s = library::load_settings(ctx);
    let f = folder.to_string_lossy().to_string();
    let had = s.workshop.len();
    s.workshop.retain(|x| *x != f);
    if on && folder.parent() != Some(home().as_path()) { s.workshop.push(f) }
    if s.workshop.len() != had || on { library::save_settings(ctx, &s)?; }
    Ok(())
}

fn head(folder: &Path, lib: Option<&library::Library>) -> Value {
    let xml = std::fs::read(folder.join("driver.xml")).map(|b| driverfile::decode_text(&b)).unwrap_or_default();
    let d = driverfile::parse(&xml).unwrap_or(Value::Null);
    let kind = kind_of(folder);
    let base = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let file = format!("{}.{kind}", file_stem(&base));
    let released = lib.and_then(|l| library::find(l, &file)).filter(|e| e.source == "file").map(|e| e.latest.version.clone());
    json!({
        "folder": folder.to_string_lossy(), "file": file, "kind": kind, "name": d["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&base),
        "manufacturer": d["manufacturer"], "version": d["version"], "encrypted": d.pointer("/script/encrypted").cloned().unwrap_or(json!(false)), "released": released, "codes": codes::control(&xml),
    })
}

/// `workshop_list`.
pub async fn list(ctx: &Ctx) -> AreaResult {
    let lib = library::get(ctx).await.ok();
    let mut all: Vec<PathBuf> = std::fs::read_dir(home()).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.extend(library::load_settings(ctx).workshop.into_iter().map(PathBuf::from));
    all.sort();
    all.dedup();
    let rows: Vec<Value> = all.iter().filter(|p| p.join("driver.xml").is_file()).map(|p| head(p, lib.as_deref())).collect();
    Ok(json!({ "home": home().to_string_lossy(), "drivers": rows }))
}

/// `workshop_new`.
pub async fn create(ctx: &Ctx, name: &str, maker: &str, address: bool, folder: Option<&str>) -> AreaResult {
    let p = new_folder(name, folder)?;
    new_driver(&p, name.trim(), maker.trim(), address)?;
    remember(ctx, &p, true)?;
    Ok(head(&p, None))
}

/// `workshop_copy`: an editable copy of any driver file, under a name of its own, so it
/// never takes the place of the original.
pub async fn copy(ctx: &Ctx, path: &str, name: &str, folder: Option<&str>) -> AreaResult {
    let src = library::check_driver_path(path)?;
    let name = name.trim();
    let p = new_folder(name, folder)?;
    let one = src.extension().is_some_and(|e| e.eq_ignore_ascii_case("c4i"));
    let ext = if one { "c4i" } else { "c4z" };
    let stem = file_stem(&p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    if src.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&format!("{stem}.{ext}"))) {
        return Err(AreaError::conflict("Give the copy another name. With the same name it would take the place of the original on a controller."));
    }
    if p.exists() && std::fs::read_dir(&p)?.next().is_some() {
        return Err(AreaError::conflict(format!("{} already has files in it. Pick another name.", p.display())));
    }
    let mut all = if one { BTreeMap::from([("driver.xml".to_string(), std::fs::read(&src)?)]) } else { files(&src)? };
    for n in all.keys() { member(&p, n)?; }
    let xml = driverfile::decode_text(all.get("driver.xml").ok_or_else(|| AreaError::bad_request("This driver has no driver.xml at the top level."))?);
    // Its own name, and version 1: it is a new driver from here on.
    let once = |xml: &str, tag: &str, to: &str| -> String {
        let re = regex::Regex::new(&format!(r"(?s)<{tag}>[^<]*</{tag}>")).expect("a valid pattern");
        re.replace(xml, regex::NoExpand(&format!("<{tag}>{}</{tag}>", esc(to)))).into_owned()
    };
    let xml = once(&once(&utf8_head(&xml), "name", name), "version", "1");
    if driverfile::parse(&xml).map_err(AreaError::bad_request)?["name"] != name {
        return Err(AreaError::unsupported("The name of this driver is written in a way that cannot be changed here."));
    }
    all.insert("driver.xml".into(), xml.into_bytes());
    for (n, b) in &all {
        let f = member(&p, n)?;
        std::fs::create_dir_all(f.parent().unwrap_or(&p))?;
        std::fs::write(f, b)?;
    }
    std::fs::write(p.join(".workshop.json"), json!({ "kind": ext }).to_string())?;
    remember(ctx, &p, true)?;
    Ok(head(&p, None))
}

/// `workshop_edit`: open a driver of this computer to change that driver itself, as Composer's Edit Driver does: it
/// keeps its file name, and the next build gets the next version number. When it is open already, that folder is given.
pub async fn edit(ctx: &Ctx, file: &str) -> AreaResult {
    let open = list(ctx).await?;
    if let Some(d) = open["drivers"].as_array().into_iter().flatten().find(|d| d["file"].as_str().is_some_and(|f| f.eq_ignore_ascii_case(file))) {
        let mut d = d.clone();
        d["already"] = json!(true);
        return Ok(d);
    }
    let v = library::version_of(&*library::get(ctx).await?, file, None)?;
    let src = library::check_driver_path(&v.path)?;
    let (stem, ext) = file.rsplit_once('.').ok_or_else(|| AreaError::bad_request("Give the driver's file name."))?;
    // A driver is built under the name of its folder. A name that would come out different is another driver.
    if !stem.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-')) {
        return Err(AreaError::unsupported(format!("The file name {file} cannot be kept here. Use Copy Existing Driver: the copy is a driver of its own.")));
    }
    let p = home().join(stem.to_lowercase());
    if p.exists() && std::fs::read_dir(&p)?.next().is_some() {
        return Err(AreaError::conflict(format!("{} already has files in it.", p.display())));
    }
    let one = ext.eq_ignore_ascii_case("c4i");
    let mut all = if one { BTreeMap::from([("driver.xml".to_string(), std::fs::read(&src)?)]) } else { files(&src)? };
    for n in all.keys() { member(&p, n)?; }
    let xml = utf8_head(&driverfile::decode_text(all.get("driver.xml").ok_or_else(|| AreaError::bad_request("This driver has no driver.xml at the top level."))?));
    all.insert("driver.xml".into(), xml.into_bytes());
    for (n, b) in &all {
        let f = member(&p, n)?;
        std::fs::create_dir_all(f.parent().unwrap_or(&p))?;
        std::fs::write(f, b)?;
    }
    // Known as built with the number it has: the first change makes the next number.
    let state = json!({ "hash": fingerprint(&files(&p)?), "version": version_of(&all["driver.xml"]), "opened": true, "kind": if one { "c4i" } else { "c4z" } });
    std::fs::write(p.join(".workshop.json"), state.to_string())?;
    remember(ctx, &p, true)?;
    Ok(head(&p, None))
}

/// What is saved is always UTF-8, so the first line must say so.
fn utf8_head(xml: &str) -> String {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r#"^(\s*<\?xml[^>]*encoding=)["'][^"']*["']"#).expect("a valid pattern")).replace(xml, r#"${1}"utf-8""#).into_owned()
}

/// `workshop_add` / `workshop_forget`: a driver folder somewhere else on this computer.
pub async fn known(ctx: &Ctx, folder: &str, on: bool) -> AreaResult {
    let p = if on { at(folder)? } else { expand_home(folder.trim()) };
    remember(ctx, &p, on)?;
    Ok(json!({ "folder": p.to_string_lossy(), "listed": on }))
}

fn readable(b: &[u8]) -> bool { b.len() < 4_000_000 && (b.starts_with(&[0xff, 0xfe]) || b.starts_with(&[0xfe, 0xff]) || std::str::from_utf8(b).is_ok() && !b.contains(&0)) }

/// `workshop_open`: one driver and its files.
pub async fn open(ctx: &Ctx, folder: &str) -> AreaResult {
    let p = at(folder)?;
    let lib = library::get(ctx).await.ok();
    let mut v = head(&p, lib.as_deref());
    v["files"] = files(&p)?.iter().map(|(n, b)| json!({ "name": n, "size": b.len(), "text": readable(b) })).collect();
    Ok(v)
}

/// `workshop_read`.
pub async fn read(folder: &str, name: &str) -> AreaResult {
    let b = std::fs::read(member(&at(folder)?, name)?).map_err(|_| AreaError::not_found(format!("{name} is not in this driver.")))?;
    if !readable(&b) {
        return Err(AreaError::unsupported(format!("{name} is not text, so it cannot be edited here.")));
    }
    Ok(json!({ "name": name, "text": driverfile::decode_text(&b), "sha": library::short(&library::sha256_hex(&b)) }))
}

/// `workshop_save`: write one text file. With `was` (the `sha` of `workshop_read`) it is
/// refused when somebody else changed the file meanwhile.
pub async fn save(folder: &str, name: &str, text: &str, was: Option<&str>) -> AreaResult {
    let p = member(&at(folder)?, name)?;
    let now = std::fs::read(&p).ok();
    if let (Some(was), Some(now)) = (was, &now) {
        if !library::same(&library::sha256_hex(now), was) {
            return Err(AreaError::conflict(format!("{name} was changed by another program since it was opened. Copy your text, then open it again.")));
        }
    }
    let text = if name == "driver.xml" { utf8_head(text) } else { text.to_string() };
    std::fs::create_dir_all(p.parent().unwrap_or(&p))?;
    let tmp = p.with_extension("tmp-save");
    std::fs::write(&tmp, &text)?;
    std::fs::rename(&tmp, &p)?;
    if std::fs::read(&p)? != text.as_bytes() {
        return Err(AreaError::not_confirmed(format!("{name} does not read back the same.")));
    }
    Ok(json!({ "name": name, "sha": library::short(&library::sha256_hex(text.as_bytes())), "new": now.is_none() }))
}

/// `workshop_file_add`: a new empty file, or a copy of a file of this computer.
pub async fn file_add(folder: &str, name: &str, from: Option<&str>) -> AreaResult {
    let p = member(&at(folder)?, name)?;
    if p.exists() {
        return Err(AreaError::conflict(format!("{name} is already in this driver.")));
    }
    let b = match from {
        Some(f) => {
            let f = expand_home(f);
            if std::fs::metadata(&f)?.len() > 32 * 1024 * 1024 { return Err(AreaError::bad_request("That file is larger than 32 MB.")) }
            std::fs::read(f)?
        }
        None => Vec::new(),
    };
    std::fs::create_dir_all(p.parent().unwrap_or(&p))?;
    std::fs::write(&p, &b)?;
    Ok(json!({ "name": name, "size": b.len() }))
}

/// `workshop_file_remove`: the file goes to `.removed` in the driver's folder.
pub async fn file_remove(folder: &str, name: &str) -> AreaResult {
    let f = at(folder)?;
    if name == "driver.xml" {
        return Err(AreaError::bad_request("A driver cannot be without its driver.xml."));
    }
    let p = member(&f, name)?;
    if !p.is_file() {
        return Err(AreaError::not_found(format!("{name} is not in this driver.")));
    }
    let to = f.join(".removed").join(format!("{} {}", chrono::Local::now().format("%Y-%m-%d %H%M%S"), name.replace('/', "_")));
    std::fs::create_dir_all(to.parent().unwrap_or(&f))?;
    std::fs::rename(&p, &to)?;
    Ok(json!({ "name": name, "kept_at": to.to_string_lossy() }))
}

/// `workshop_part`: write a setting, action, command or event into `driver.xml`.
pub async fn part(folder: &str, a: &c4_ctx::Args) -> AreaResult {
    let p = at(folder)?;
    let file = p.join("driver.xml");
    let xml = driverfile::decode_text(&std::fs::read(&file)?);
    let new = with_part(&xml, a.str("kind")?, a.str("name")?.trim(), a.str_or("type", "STRING")?, &a.opt_str("choices")?.unwrap_or("").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>(), a.str_or("default", "")?, a.str_or("description", "")?)?;
    save(folder, "driver.xml", &new.0, None).await?;
    Ok(json!({ "added": a.str("name")?.trim(), "lua": new.1 }))
}

fn with_part(xml: &str, kind: &str, name: &str, ty: &str, choices: &[String], default: &str, description: &str) -> AreaResult<(String, String)> {
    if name.is_empty() {
        return Err(AreaError::bad_request("It needs a name."));
    }
    let d = driverfile::parse(xml).map_err(AreaError::bad_request)?;
    if d["loose"] == true {
        return Err(AreaError::bad_request("driver.xml has a mistake in it. Repair that first (Check shows the line)."));
    }
    let (list, words) = match kind { "setting" => ("properties", "setting"), "action" => ("actions", "action"), "command" => ("commands", "command"), "event" => ("events", "event"), _ => return Err(AreaError::bad_request("kind is setting, action, command or event.")) };
    let there = d[list].as_array().cloned().unwrap_or_default();
    if there.iter().any(|x| x["name"] == name) {
        return Err(AreaError::conflict(format!("There is already a {words} named \"{name}\".")));
    }
    let id = there.iter().filter_map(|x| x["id"].as_str().and_then(|i| i.parse::<i64>().ok())).max().unwrap_or(0) + 1;
    let (n, desc) = (esc(name), esc(description));
    let q = name.replace('\\', "\\\\").replace('"', "\\\"");
    let (piece, lua) = match kind {
        "setting" => {
            if !["STRING", "LIST", "RANGED_INTEGER", "PASSWORD", "LABEL"].contains(&ty) {
                return Err(AreaError::bad_request("type is STRING, LIST, RANGED_INTEGER, PASSWORD or LABEL."));
            }
            if ty == "LIST" && choices.is_empty() {
                return Err(AreaError::bad_request("A list needs its choices, with commas between them."));
            }
            let (items, ty, extra) = match ty {
                "LIST" => (format!("<items>{}</items>", choices.iter().map(|c| format!("<item>{}</item>", esc(c))).collect::<String>()), "LIST", ""),
                "RANGED_INTEGER" => {
                    let r: Vec<i64> = choices.iter().filter_map(|c| c.parse().ok()).collect();
                    let [lo, hi] = r[..] else { return Err(AreaError::bad_request("A number needs its smallest and largest value, for example 0, 100.")) };
                    if lo > hi { return Err(AreaError::bad_request(format!("The smallest value comes first, and {lo} is more than {hi}. Give them as {hi}, {lo}."))) }
                    (format!("<minimum>{lo}</minimum><maximum>{hi}</maximum>"), "RANGED_INTEGER", "")
                }
                "PASSWORD" => (String::new(), "STRING", "<password>true</password>"),
                t => (String::new(), t, ""),
            };
            let default = if default.is_empty() { choices.first().map_or("", |c| c) } else { default };
            (format!("<property><name>{n}</name><type>{ty}</type>{items}<default>{}</default><readonly>false</readonly>{extra}</property>", esc(default)), format!("if name == \"{q}\" then\n  -- its value: Properties[\"{q}\"]\nend"))
        }
        "action" => (format!("<action><name>{n}</name><command>{n}</command></action>"), format!("if cmd == \"{q}\" then\n  -- what the button does\nend")),
        "command" => (format!("<command><id>{id}</id><name>{n}</name><description>{}</description><params/></command>", if desc.is_empty() { format!("{n} on NAME") } else { desc }), format!("if cmd == \"{q}\" then\n  -- what the command does\nend")),
        _ => (format!("<event><id>{id}</id><name>{n}</name><description>{}</description></event>", if desc.is_empty() { format!("When NAME: {n}") } else { desc }), format!("C4:FireEvent(\"{q}\")")),
    };
    // Settings, actions and commands stand in <config>; events stand beside it.
    let config = xml.find("<config").unwrap_or(0);
    let from = if kind == "event" { 0 } else { config };
    let (close, empty) = (format!("</{list}>"), regex::Regex::new(&format!(r"<{list}\s*/>")).expect("a valid pattern"));
    let new = if let Some(i) = xml[from..].find(&close).map(|i| i + from) {
        format!("{}  {piece}\n    {}", &xml[..i], &xml[i..])
    } else if let Some(m) = empty.find_at(xml, from) {
        format!("{}<{list}>\n      {piece}\n    </{list}>{}", &xml[..m.start()], &xml[m.end()..])
    } else {
        let end = if kind == "event" { "</devicedata>" } else { "</config>" };
        let i = xml.rfind(end).ok_or_else(|| AreaError::unsupported(format!("driver.xml has no {end} to put it in.")))?;
        format!("{}  <{list}>\n      {piece}\n    </{list}>\n  {}", &xml[..i], &xml[i..])
    };
    // Read it back: one more, and nothing else changed.
    let d2 = driverfile::parse(&new).map_err(AreaError::bad_request)?;
    let n2 = d2[list].as_array().cloned().unwrap_or_default();
    if d2["loose"] == true || n2.len() != there.len() + 1 || !n2.iter().any(|x| x["name"] == name) {
        return Err(AreaError::unsupported(format!("The {list} of this driver.xml are written in an unusual way. Add it by hand.")));
    }
    Ok((new, lua))
}

/// `workshop_check`.
pub async fn check_op(path: &str) -> AreaResult {
    let p = expand_home(path);
    let r = tokio::task::spawn_blocking(move || check(&p)).await.map_err(|e| AreaError::internal(e.to_string()))??;
    Ok(json!({ "good": r.iter().all(|i| !i.bad), "issues": r }))
}
/// `workshop_try`.
pub async fn try_op(path: &str, web: Vec<sim::Web>, said: Vec<sim::Said>) -> AreaResult {
    let p = expand_home(path);
    tokio::task::spawn_blocking(move || sim::play(&p, &web, &said)).await.map_err(|e| AreaError::internal(format!("The try-out stopped unexpectedly ({e}).")))?
}
/// `workshop_pack`.
pub async fn pack_op(folder: &str) -> AreaResult {
    let (file, version) = pack(&at(folder)?)?;
    Ok(json!({ "path": file.to_string_lossy(), "file": file.file_name().map(|n| n.to_string_lossy().to_string()), "version": version }))
}
/// `workshop_release`: check, pack, and keep it in the library.
pub async fn release(ctx: &Ctx, folder: &str) -> AreaResult {
    let p = at(folder)?;
    let issues = check(&p)?;
    if let Some(i) = issues.iter().find(|i| i.bad) {
        return Err(AreaError::new(409, "not_ready", format!("Not released: {}{}", if i.line > 0 { format!("{} line {}: ", i.file, i.line) } else { String::new() }, i.text)).with_detail(json!({ "issues": issues })));
    }
    // Somebody may have put a newer one in the library from another computer.
    let file = head(&p, None)["file"].as_str().unwrap_or("").to_string();
    let lib = library::get(ctx).await?;
    let newest = library::find(&lib, &file).filter(|e| e.source == "file").map(|e| e.latest.version.clone());
    // Opened to change it, and nothing was changed yet: that build is the one this computer has.
    let same = std::fs::read(p.join(".workshop.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|s| s["opened"] == true && s["hash"] == json!(fingerprint(&files(&p).unwrap_or_default())));
    if let (true, Some(n)) = (same, &newest) {
        let v = library::version_of(&lib, &file, None)?;
        return Ok(json!({ "file": file, "version": n, "path": v.path, "already": true, "newest": n, "issues": issues }));
    }
    let (mut out, mut version) = pack(&p)?;
    let mut b = std::fs::read(&out)?;
    if let (Some(n), Ok(v)) = (&newest, library::version_of(&lib, &file, Some(&library::sha256_hex(&b)))) {
        return Ok(json!({ "file": file, "version": v.version, "path": v.path, "already": true, "newest": n, "issues": issues }));
    }
    // Another build has this number already, made in another folder or on another computer. A controller only takes a
    // higher one, so this build gets the next number. The other one stays in the library.
    let mut note = Value::Null;
    if let Some(n) = newest.filter(|n| library::compare_versions(n, &version.to_string()).is_ge()) {
        let Some(next) = n.trim().parse::<u64>().ok().and_then(|n| n.checked_add(1)) else {
            return Err(AreaError::conflict(format!("This computer already has version {n} of {file}. Give this driver a higher version, then release it again.")));
        };
        (out, version) = pack_from(&p, next)?;
        b = std::fs::read(&out)?;
        note = json!(format!("This computer already had version {n} of {file}, made elsewhere, so this one is version {version}. The other one is kept."));
    }
    let a = library::add_bytes(ctx, &file, b, "ours").await?;
    Ok(json!({ "file": a.file, "version": a.version, "path": a.path, "sha": library::short(&a.sha), "already": a.already, "note": note, "issues": issues }))
}

/// The room new drivers are tried in.
pub const TEST_ROOM: &str = "Driver test";
/// `workshop_place`: a driver of ours on the open controller, with one device to try it.
pub async fn place(ctx: &Ctx, folder: &str, room: Option<i64>) -> AreaResult {
    let r = release(ctx, folder).await?;
    let file = r["file"].as_str().unwrap_or("").to_string();
    let lib = library::get(ctx).await?;
    let sha = library::version_of(&lib, &file, r["sha"].as_str())?.sha.unwrap_or_default();
    let put = crate::project::install(ctx, &file, Some(library::short(&sha)).filter(|s| !s.is_empty()), true, crate::project::Take::Here).await?;
    let mut out = json!({ "file": file, "version": r["version"], "installed": put["result"], "again": false, "room_made": Value::Null });
    let items = ctx.items_fresh().await?;
    // One that is in the project already runs the new file: a second one would only be in the way.
    if let Some(n) = items.all().iter().find(|n| n.driver_file.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(&file))) {
        out["id"] = json!(n.id);
        out["name"] = json!(n.name);
        out["again"] = json!(true);
        out["undo"] = match put["kept_sha"].as_str() { Some(s) => json!([{ "op": "install", "args": { "file": file, "sha": s, "replace": true, "confirm": true } }]), None => json!([]) };
        return Ok(out);
    }
    let dir = ctx.director().await?;
    let none = || AreaError::not_confirmed("The controller did not add the room for the test.");
    let (at, made) = match room {
        Some(r) => (r, None),
        None => match items.of_type(8).iter().find(|n| n.name == TEST_ROOM) {
            Some(n) => (n.id, None),
            None => {
                let floor = match items.of_type(4).first() {
                    Some(f) => f.id,
                    None => return Err(AreaError::conflict("This project has no floor yet for a test room. Choose a room of your own, or add a floor in System Design first.")),
                };
                let id = dir.add_room(floor, TEST_ROOM, None).await?.1.ok_or_else(none)?;
                ctx.invalidate_items();
                (id, Some(id))
            }
        },
    };
    let name = driverfile::parse(&driverfile::decode_text(&std::fs::read(self::at(folder)?.join("driver.xml"))?)).ok().and_then(|d| d["name"].as_str().map(str::to_string)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Driver under test".into());
    match crate::project::add_device(ctx, at, &name, &file, false, false, None, None).await {
        Ok(v) => {
            out["id"] = v["id"].clone();
            out["name"] = json!(name);
            out["room"] = json!(at);
            out["room_made"] = json!(made);
            let mut back = json!({ "id": v["id"] });
            if let Some(r) = made { back["room"] = json!(r) }
            out["undo"] = json!([{ "op": "workshop_unplace", "args": back }]);
            Ok(out)
        }
        Err(e) => {
            // Nothing half made stays behind.
            if let Some(r) = made { let _ = dir.remove_item(r).await; ctx.invalidate_items(); }
            Err(e)
        }
    }
}
/// `workshop_unplace`: the way back.
pub async fn unplace(ctx: &Ctx, id: i64, room: Option<i64>) -> AreaResult {
    let mut out = crate::project::remove_device(ctx, id, vec![]).await?;
    let items = ctx.items_fresh().await?;
    if let Some(r) = room.and_then(|r| items.by_id(r)).filter(|r| r.item_type == 8 && r.name == TEST_ROOM && r.children.is_empty()) {
        ctx.director().await?.remove_item(r.id).await?.check()?;
        ctx.invalidate_items();
        out["room_removed"] = json!(ctx.items_fresh().await?.by_id(r.id).is_none());
    }
    Ok(out)
}

/// `workshop_test`: add the driver to a throwaway room, press every action and command
/// without values, read its settings, and remove the room again. Only on an empty project:
/// a test runs unproven code and must never do that in a house.
pub async fn test(ctx: &Ctx, folder: &str) -> AreaResult {
    let items = ctx.items_fresh().await?;
    if items.all().iter().any(|i| matches!(i.item_type, 7 | 8)) {
        return Err(AreaError::new(409, "not_a_test_controller", "This project has rooms or devices in it. A test runs unproven code, so it only runs on an empty project: open a virtual controller. \"Try here\" works without one."));
    }
    let top = items.all().iter().find(|i| i.item_type == 1).map(|i| i.id).ok_or_else(|| AreaError::not_found("The project has no top item."))?;
    let (path, _) = pack(&at(folder)?)?;
    let file = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let d = driverfile::parse(&driverfile::load_path(&path).map_err(AreaError::bad_request)?.xml).map_err(AreaError::bad_request)?;
    crate::files::Files::of(ctx).await?.put(&file, &std::fs::read(&path)?).await?;
    let dir = ctx.director().await?;
    let none = || AreaError::not_confirmed("The controller did not add the room for the test.");
    let (r, site) = dir.add_site("Driver test", top, None).await?;
    r.check()?;
    let site = site.ok_or_else(none)?;
    let body = async {
        let b = dir.add_building(site, "Driver test", None).await?.1.ok_or_else(none)?;
        let f = dir.add_floor(b, "Driver test", None).await?.1.ok_or_else(none)?;
        let room = dir.add_room(f, "Driver test", None).await?.1.ok_or_else(none)?;
        ctx.invalidate_items();
        let new = crate::project::add_device(ctx, room, "Driver under test", &file, false, false, None, None).await?;
        let id = new["id"].as_i64().unwrap_or(0);
        tokio::time::sleep(Duration::from_secs(6)).await;
        let mut ran = Vec::new();
        for a in d["actions"].as_array().into_iter().flatten().filter(|a| a["params"].as_array().is_none_or(|p| p.is_empty())) {
            dir.agent_request(id, "LUA_ACTION", &[("ACTION", a["command"].as_str().unwrap_or(""))]).await?.check()?;
            ran.push(format!("action {}", a["name"].as_str().unwrap_or("")));
        }
        for c in d["commands"].as_array().into_iter().flatten().filter(|c| c["params"].as_array().is_none_or(|p| p.is_empty())) {
            dir.agent_request(id, c["name"].as_str().unwrap_or(""), &[]).await?.check()?;
            ran.push(format!("command {}", c["name"].as_str().unwrap_or("")));
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let it = dir.get_item(id).await?.check()?;
        let settings = it.root.iter("item").find(|e| e.child_text("id") == Some(&id.to_string())).map(crate::project::state_properties).unwrap_or_default();
        Ok::<Value, AreaError>(json!({ "added": true, "ran": ran, "settings": settings, "note": "The controller keeps Lua errors in its own log; they are not shown here." }))
    };
    let r = tokio::time::timeout(Duration::from_secs(90), body).await.unwrap_or_else(|_| Err(AreaError::new(504, "timeout", "The test took too long.")));
    // Whatever happened, the room goes away again.
    let _ = dir.remove_item(site).await;
    ctx.invalidate_items();
    let left = ctx.items_fresh().await.map(|i| i.by_id(site).is_some()).unwrap_or(true);
    let mut v = r?;
    v["cleaned_up"] = json!(!left);
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_is_changed_and_nothing_else() {
        let x = "<?xml version=\"1.0\"?>\n<devicedata>\n  <name>Fan</name>\n  <manufacturer>Acme</manufacturer>\n  <model/>\n  <version>3</version>\n  <config><name>x</name></config>\n</devicedata>\n";
        let y = head_field(&head_field(&head_field(x, "manufacturer", "A & B").unwrap(), "model", "F1").unwrap(), "creator", "Us").unwrap();
        assert_eq!(y, x.replace("Acme", "A &amp; B").replace("<model/>", "<model>F1</model>").replace("<name>Fan</name>", "<name>Fan</name>\n  <creator>Us</creator>"));
    }

    #[test]
    fn parts_are_written_and_read_back() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("lamp");
        new_driver(&f, "Lamp", "Example", false).unwrap();
        let mut xml = std::fs::read_to_string(f.join("driver.xml")).unwrap();
        for (k, n, t, c) in [("setting", "Speed & feel", "LIST", vec!["Slow", "Fast"]), ("setting", "Level", "RANGED_INTEGER", vec!["0", "100"]), ("setting", "Code", "PASSWORD", vec![]), ("action", "Blink", "", vec![]), ("command", "Glow", "", vec![]), ("event", "Got Warm", "", vec![])] {
            let c: Vec<String> = c.into_iter().map(String::from).collect();
            let t = if t.is_empty() { "STRING" } else { t };
            xml = with_part(&xml, k, n, t, &c, "", "").unwrap().0;
            assert_eq!(with_part(&xml, k, n, t, &c, "", "").unwrap_err().code, "conflict");
        }
        let v = driverfile::parse(&xml).unwrap();
        assert_eq!(v["events"][1]["id"], "2");
        assert_eq!(v["properties"].as_array().unwrap().iter().filter(|p| p["password"] == true).count(), 1);
        let bare = "<devicedata><name>X</name><config><properties/></config></devicedata>";
        let x = with_part(&with_part(bare, "setting", "A", "STRING", &[], "", "").unwrap().0, "event", "B", "", &[], "", "").unwrap().0;
        assert_eq!(driverfile::parse(&x).unwrap()["events"][0]["name"], "B");
        std::fs::write(f.join("driver.xml"), &xml).unwrap();
        assert_eq!(check(&f).unwrap(), []);
        assert_eq!(sim::run(&f).unwrap()["ok"], true);
    }
    #[test]
    fn nothing_leaves_the_folder() {
        for n in ["../x", "/etc/passwd", "a/../../x", ".git/x", "a\\b", "", ".workshop.json"] { assert!(member(Path::new("/d"), n).is_err(), "{n}") }
        assert!(member(Path::new("/d"), "www/icon.png").is_ok());
        assert_eq!(file_stem(" My  <Lamp> v2 "), "my_lamp_v2");
    }
    #[test]
    fn a_single_file_driver_stays_one() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("ir_tv");
        std::fs::create_dir(&f).unwrap();
        std::fs::write(f.join("driver.xml"), "<devicedata><name>TV</name><version>4</version></devicedata>").unwrap();
        std::fs::write(f.join(".workshop.json"), r#"{"kind":"c4i"}"#).unwrap();
        let (p, v) = pack(&f).unwrap();
        assert_eq!((p.file_name().unwrap().to_str().unwrap(), v), ("ir_tv.c4i", 4));
        std::fs::write(f.join("driver.xml"), "<devicedata><name>TV2</name><version>4</version></devicedata>").unwrap();
        assert_eq!(pack(&f).unwrap().1, 5);
        // The number is taken in the library: the next one, written into driver.xml too, and it stays that.
        assert_eq!(pack_from(&f, 9).unwrap().1, 9);
        assert!(std::fs::read_to_string(f.join("driver.xml")).unwrap().contains("<version>9</version>"));
        assert_eq!(pack(&f).unwrap().1, 9);
        assert_eq!(files(&f).unwrap().len(), 1);
    }

    #[test]
    fn new_check_pack_and_the_version_goes_up_only_on_change() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("My Test Driver");
        new_driver(&folder, "My <Test> Driver", "Example Maker", true).unwrap();
        assert!(folder.join("driver.lua").is_file());
        assert!(std::fs::read_to_string(folder.join("driver.xml"))
            .unwrap()
            .contains("<name>My &lt;Test&gt; Driver</name>"));
        assert_eq!(new_driver(&folder, "x", "y", false).unwrap_err().code, "conflict");

        assert_eq!(check(&folder).unwrap(), []);

        let (file, v1) = pack(&folder).unwrap();
        assert_eq!(file.file_name().unwrap(), "my_test_driver.c4z");
        assert_eq!(v1, 1);
        let first = std::fs::read(&file).unwrap();
        // The packed file checks clean too, and holds no .c4z or state file.
        let inside = files(&file).unwrap();
        assert!(inside.contains_key("driver.xml") && inside.contains_key("www/documentation.html"));
        assert!(!inside.keys().any(|k| k.ends_with(".c4z") || k == ".workshop.json"));
        assert!(check(&file).unwrap().is_empty());

        // Nothing changed: same bytes, same version.
        let (_, v2) = pack(&folder).unwrap();
        assert_eq!(v2, 1);
        assert_eq!(std::fs::read(&file).unwrap(), first);

        // A change: the version goes up by itself.
        let lua = folder.join("driver.lua");
        let mut text = std::fs::read_to_string(&lua).unwrap();
        text.push_str("\n-- changed\n");
        std::fs::write(&lua, text).unwrap();
        let (_, v3) = pack(&folder).unwrap();
        assert_eq!(v3, 2);
        assert!(std::fs::read_to_string(folder.join("driver.xml"))
            .unwrap()
            .contains("<version>2</version>"));
    }

    #[test]
    fn driver_xml_is_the_first_thing_in_the_file() {
        let body = ["a.txt", "driver.lua", "driver.xml", "www/x.html"].map(|n| (n.to_string(), b"x".to_vec())).into_iter().collect();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(zipped(&body).unwrap())).unwrap();
        assert_eq!(z.len(), 4);
        assert_eq!(z.by_index(0).unwrap().name().unwrap(), "driver.xml");
    }

    #[test]
    fn every_driver_can_be_updated_while_it_runs() {
        const LINES: &str = "</version>\n  <auto_update>false</auto_update>\n  <minimum_auto_update_version>1</minimum_auto_update_version>";
        assert!(XML.contains(LINES));
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("old");
        std::fs::create_dir_all(&f).unwrap();
        let read = || std::fs::read_to_string(f.join("driver.xml")).unwrap();
        std::fs::write(f.join("driver.xml"), "<devicedata><name>Old</name><version>4</version></devicedata>").unwrap();
        pack(&f).unwrap();
        assert!(read().contains(LINES), "{}", read());
        let (once, v) = (read(), pack(&f).unwrap().1);
        assert_eq!((read(), v), (once, 4), "a second build changes nothing");
        // Somebody's own choice stays.
        let own = "<devicedata><name>Own</name><version>4</version><auto_update>true</auto_update></devicedata>";
        std::fs::write(f.join("driver.xml"), own).unwrap();
        std::fs::remove_file(f.join(".workshop.json")).unwrap();
        pack(&f).unwrap();
        assert_eq!(read(), own);
    }

    #[test]
    fn check_finds_mistakes() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("broken");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(check(&folder).unwrap()[0].text, "there is no driver.xml at the top level");
        std::fs::write(
            folder.join("driver.xml"),
            r#"<devicedata><name>X</name><manufacturer>M</manufacturer><model>X</model><version>1a</version>
               <config><script file="missing.lua"/><commands>
                 <command><id>1</id><name>A</name></command><command><id>1</id><name>B</name></command>
               </commands></config>
               <events><event><id>1</id><name>Known</name></event></events></devicedata>"#,
        )
        .unwrap();
        std::fs::write(
            folder.join("other.lua"),
            "C4:FireEvent(\"Unknown\")\nlocal api_key = \"abcdef123456\"\n",
        )
        .unwrap();
        let all = check(&folder).unwrap();
        let (bad, warn): (Vec<Issue>, Vec<Issue>) = all.into_iter().partition(|i| i.bad);
        let (bad, warn): (Vec<String>, Vec<String>) = (bad.into_iter().map(|i| i.text).collect(), warn.into_iter().map(|i| format!("{}:{} {}", i.file, i.line, i.text)).collect());
        assert!(bad.iter().any(|b| b == "driver.xml has no <control>"), "{bad:?}");
        assert!(bad.iter().any(|b| b.contains("missing.lua")), "{bad:?}");
        assert!(bad.iter().any(|b| b == "command id 1 is used more than once"), "{bad:?}");
        assert!(warn.iter().any(|w| w.contains("whole number")), "{warn:?}");
        assert!(warn.iter().any(|w| w.contains("fires event 'Unknown'")), "{warn:?}");
        assert!(warn.iter().any(|w| w.starts_with("other.lua:2") && w.contains("password or key")), "{warn:?}");
    }
}
