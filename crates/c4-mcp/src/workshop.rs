//! Make, check and pack our own Control4 drivers: a port of the file side of
//! `engine/driver_workshop.py` (`new`, `check`, `pack`). Everything here works on folders
//! and files of this computer; no controller is touched.
//!
//! A driver is a folder: `driver.xml` (what it is), `driver.lua` (what it does), `www/`
//! (documentation, icons).

use c4_ctx::c4_core::{esc, place, Element};
use c4_ctx::{json, AreaError, AreaResult};
use regex::bytes::Regex as BytesRegex;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const SKIP: &[&str] = &[".git", ".workshop.json", "__pycache__", ".DS_Store"];

const XML: &str = r#"<devicedata>
  <copyright>Copyright {year} {maker}</copyright>
  <creator>{maker}</creator>
  <manufacturer>{maker}</manufacturer>
  <name>{name}</name>
  <model>{name}</model>
  <created>{now}</created>
  <modified>{now}</modified>
  <version>1</version>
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
                } else if kind.is_file() && !name.ends_with(".c4z") {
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

fn luajit() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join("luajit"))
        .find(|p| p.is_file())
}

/// Check one Lua file with LuaJIT (the same Lua 5.1 the controller speaks). `None`: fine.
fn lua_syntax_error(lua: &Path, source: &[u8]) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(lua)
        .args(["-bl", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(source);
    }
    let out = child.wait_with_output().ok()?;
    if out.status.success() {
        return None;
    }
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let tail = err.rsplit("stdin:").next().unwrap_or(&err);
    Some(tail.chars().take(160).collect())
}

fn text_of<'a>(e: &'a Element, path: &str) -> &'a str {
    e.find_text(path).unwrap_or("").trim()
}

/// What is wrong with a driver: `(mistakes that will break it, things worth a look,
/// whether the Lua was syntax-checked)`.
pub fn check(src: &Path) -> AreaResult<(Vec<String>, Vec<String>, bool)> {
    static FIRE: OnceLock<BytesRegex> = OnceLock::new();
    static SECRET: OnceLock<BytesRegex> = OnceLock::new();
    let fire = FIRE.get_or_init(|| BytesRegex::new(r#"C4:FireEvent\(\s*"([^"]+)""#).expect("a valid pattern"));
    let secret = SECRET.get_or_init(|| {
        BytesRegex::new(r#"(?i)(password|api_?key|secret|token)\s*=\s*["'][^"']{6,}"#).expect("a valid pattern")
    });

    let (mut bad, mut warn) = (Vec::new(), Vec::new());
    let fs = files(src)?;
    let Some(xml) = fs.get("driver.xml") else {
        return Ok((vec!["there is no driver.xml at the top level".to_string()], warn, false));
    };
    let t = match Element::parse(&String::from_utf8_lossy(xml)) {
        Ok(t) => t,
        Err(e) => return Ok((vec![format!("driver.xml is not valid: {e}")], warn, false)),
    };
    if t.name != "devicedata" {
        bad.push("driver.xml must start with <devicedata>".to_string());
    }
    for k in ["name", "manufacturer", "model", "version", "control"] {
        if text_of(&t, k).is_empty() {
            bad.push(format!("driver.xml has no <{k}>"));
        }
    }
    let version = text_of(&t, "version");
    if !version.is_empty() && !version.bytes().all(|b| b.is_ascii_digit()) {
        warn.push("<version> should be a whole number".to_string());
    }
    for tag in ["script", "documentation"] {
        for e in t.iter(tag) {
            let Some(f) = e.attr("file").filter(|f| !f.is_empty()) else { continue };
            let there = fs.keys().any(|n| n == f || n.starts_with(&format!("{f}.")));
            if !there {
                let msg = format!("<{tag}> points to {f}, which is not in the driver");
                if tag == "script" {
                    bad.push(msg);
                } else {
                    warn.push(msg);
                }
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
            if what == "connection id" {
                warn.push(msg);
            } else {
                bad.push(msg);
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
                warn.push(format!(
                    "proxy '{}' uses connection {b}, which driver.xml does not list",
                    p.text.trim()
                ));
            }
        }
    }
    let lua = luajit();
    let events: Vec<&str> = t
        .find_all("events/event")
        .into_iter()
        .filter_map(|e| e.child_text("name"))
        .collect();
    for (n, b) in &fs {
        if n.ends_with(".lua") {
            if let Some(lua) = &lua {
                if let Some(err) = lua_syntax_error(lua, b) {
                    bad.push(format!("{n}: {err}"));
                }
            }
            for c in fire.captures_iter(b) {
                let e = String::from_utf8_lossy(&c[1]).to_string();
                if !events.contains(&e.as_str()) {
                    warn.push(format!(
                        "{n} fires event '{e}', which driver.xml does not list (fine only if the driver adds it itself)"
                    ));
                }
            }
        }
        if secret.is_match(b) {
            warn.push(format!("{n} seems to have a password or key written in it"));
        }
    }
    Ok((bad, warn, lua.is_some()))
}

fn version_re() -> &'static BytesRegex {
    static R: OnceLock<BytesRegex> = OnceLock::new();
    R.get_or_init(|| BytesRegex::new(r"<version>\s*(\d+)\s*</version>").expect("a valid pattern"))
}

fn version_of(xml: &[u8]) -> Option<u64> {
    let c = version_re().captures(xml)?;
    std::str::from_utf8(&c[1]).ok()?.parse().ok()
}

/// Build the `.c4z` of a driver folder, next to its files. The version in `driver.xml`
/// goes up by itself when the contents changed since the last pack, because a controller
/// only takes an update whose number is higher. Returns the file and its version.
pub fn pack(folder: &Path) -> AreaResult<(PathBuf, u64)> {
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
    let out = folder.join(format!("{safe}.c4z"));
    let xml = body
        .get("driver.xml")
        .cloned()
        .ok_or_else(|| AreaError::bad_request("There is no driver.xml at the top level of this folder."))?;
    let Some(mut version) = version_of(&xml) else {
        return Err(AreaError::bad_request("driver.xml has no whole-number <version>."));
    };

    // The fingerprint leaves the version number out, so a bump alone is not a change.
    let mut h = Sha256::new();
    for (n, b) in &body {
        h.update(n.as_bytes());
        if n == "driver.xml" {
            h.update(version_re().replace(b, &b""[..]));
        } else {
            h.update(b);
        }
    }
    let hash = hex::encode(h.finalize());

    let state_path = folder.join(".workshop.json");
    let last: Option<serde_json::Value> = std::fs::read(&state_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(last) = &last {
        let last_version = last["version"].as_u64().unwrap_or(0);
        if last["hash"].as_str() != Some(hash.as_str()) && version <= last_version {
            version = last_version + 1;
            let bumped = version_re()
                .replace(&xml, format!("<version>{version}</version>").as_bytes())
                .into_owned();
            std::fs::write(folder.join("driver.xml"), &bumped)?;
            body.insert("driver.xml".to_string(), bumped);
        }
    }

    let fixed_time = zip::DateTime::from_date_and_time(2026, 1, 1, 0, 0, 0)
        .map_err(|_| AreaError::internal("cannot build the archive date"))?;
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(fixed_time);
    let tmp = folder.join(format!("{safe}.c4z.tmp"));
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&tmp)?);
        for (n, b) in &body {
            z.start_file(n.as_str(), options)
                .map_err(|e| AreaError::internal(format!("cannot write the .c4z file: {e}")))?;
            z.write_all(b)?;
        }
        z.finish()
            .map_err(|e| AreaError::internal(format!("cannot finish the .c4z file: {e}")))?;
    }
    std::fs::rename(&tmp, &out)?;
    std::fs::write(&state_path, json!({ "hash": hash, "version": version }).to_string())?;
    Ok((out, version))
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let (bad, warn, _) = check(&folder).unwrap();
        assert!(bad.is_empty(), "{bad:?}");
        assert!(warn.is_empty(), "{warn:?}");

        let (file, v1) = pack(&folder).unwrap();
        assert_eq!(file.file_name().unwrap(), "my_test_driver.c4z");
        assert_eq!(v1, 1);
        let first = std::fs::read(&file).unwrap();
        // The packed file checks clean too, and holds no .c4z or state file.
        let inside = files(&file).unwrap();
        assert!(inside.contains_key("driver.xml") && inside.contains_key("www/documentation.html"));
        assert!(!inside.keys().any(|k| k.ends_with(".c4z") || k == ".workshop.json"));
        assert!(check(&file).unwrap().0.is_empty());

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
    fn check_finds_mistakes() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("broken");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(check(&folder).unwrap().0, vec!["there is no driver.xml at the top level"]);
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
        let (bad, warn, _) = check(&folder).unwrap();
        assert!(bad.iter().any(|b| b == "driver.xml has no <control>"), "{bad:?}");
        assert!(bad.iter().any(|b| b.contains("missing.lua")), "{bad:?}");
        assert!(bad.iter().any(|b| b == "command id 1 is used more than once"), "{bad:?}");
        assert!(warn.iter().any(|w| w.contains("whole number")), "{warn:?}");
        assert!(warn.iter().any(|w| w.contains("fires event 'Unknown'")), "{warn:?}");
        assert!(warn.iter().any(|w| w.contains("password or key")), "{warn:?}");
    }
}
