//! Driver files (`.c4i` XML, `.c4z` zip) as a readable catalog: a port of
//! `engine/driver_db.py` plus the `describe` of `engine/driver_library.py`.
//!
//! A driver file declares what a device can do: commands (with their params), conditions,
//! events, variables, connections (with their classes), settings and capabilities. This is
//! what programming, connections and the Add Device list are built from.
//!
//! A `.c4z` is treated as untrusted: only the member named `driver.xml` is read, into
//! memory, by name. Nothing is extracted to disk and nothing in it is run.

use crate::error::{Error, Result};
use crate::xml::Element;
use serde::Serialize;
use std::io::Read;
use std::path::Path;

/// The building blocks (proxies) that come with a controller: each is the part of a device the house sees, brought along by a
/// driver that names it. The file itself names no part and works no device. Read from every driver file of a sealed 3.4.2 and a
/// sealed 4.3.0 (331 and 315 files, 2026-12-27): these are the ones that name no part and are named by others. That a driver
/// names *itself* is no sign: 133 real devices do.
const BUILDING_BLOCKS: [&str; 26] = [
    "amplifier", "aswitch", "avswitch", "blind", "cable", "discchanger", "doorstation", "dvd", "fan", "intercomproxy", "ipod", "keypad_proxy", "light", "light_v2", "media_player", "media_service",
    "pool", "projector", "receiver", "thermostatv2", "tuner", "tunerxm", "tv", "uidevice", "uimediainfo", "voiceinput",
];
/// What is said of a file that is such a building block, by its name. Not a refusal: nobody knows what Composer does with one.
pub fn no_device_behind(file: &str) -> Option<String> {
    let stem = file.trim().to_ascii_lowercase();
    let stem = stem.strip_suffix(".c4i")?;
    BUILDING_BLOCKS.contains(&stem).then(|| format!("{} has no device behind it: it is the part of a device that the screens show, and the driver of a device brings it along. Added alone it works nothing. Choose the driver of the device itself.", file.trim()))
}

/// Largest `driver.xml` read out of a `.c4z` (a real one is a few hundred kilobytes).
const MAX_DRIVER_XML: u64 = 64 * 1024 * 1024;

/// A command a driver declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandDecl {
    /// Command id, when it has one.
    pub id: Option<String>,
    /// Command name (`ON`, `SET_LEVEL`).
    pub name: Option<String>,
    /// Param names in order, without duplicates.
    pub params: Vec<String>,
}

/// A condition, event or variable a driver declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NamedDecl {
    /// Id, when it has one.
    pub id: Option<String>,
    /// Name.
    pub name: Option<String>,
    /// Type (variables only).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub decl_type: Option<String>,
    /// Description (events only), when given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// One class of a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectionClass {
    /// Class name (`HDMI`, `BUTTON_LINK`, `TCP`).
    pub classname: String,
    /// `<autobind>`, when given.
    pub autobind: Option<bool>,
}

/// A connection (binding) a driver declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectionDecl {
    /// Binding id.
    pub id: Option<String>,
    /// Shown name.
    pub name: Option<String>,
    /// Type number (1 control, 2 proxy, 3 audio/video, 4 network, 5 video, 6 audio, 7 room).
    #[serde(rename = "type")]
    pub conn_type: Option<String>,
    /// True for an input (consumer), false for an output (provider).
    pub consumer: Option<bool>,
    /// `<facing>`, when given.
    pub facing: Option<String>,
    /// Class names in order.
    pub classes: Vec<String>,
    /// The same classes with their details.
    pub class_details: Vec<ConnectionClass>,
    /// `<hidden>`, when given.
    pub hidden: Option<bool>,
    /// `<linelevel>`, when given.
    pub linelevel: Option<bool>,
    /// `<audiosource>`, when given.
    pub audiosource: Option<bool>,
    /// `<videosource>`, when given.
    pub videosource: Option<bool>,
}

/// One setting (a row of the Properties page) a driver declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PropertyDecl {
    /// Name.
    pub name: String,
    /// `STRING`, `LIST`, `RANGED_INTEGER`, `PASSWORD`, ...
    #[serde(rename = "type")]
    pub prop_type: Option<String>,
    /// Default value.
    pub default: Option<String>,
    /// True when the user cannot change it.
    pub readonly: bool,
    /// True when it holds a password (reads back scrambled; never write that back).
    pub password: bool,
    /// Choices of a list.
    pub items: Vec<String>,
    /// Lowest value of a range.
    pub minimum: Option<String>,
    /// Highest value of a range.
    pub maximum: Option<String>,
}

/// One `<proxy>` a driver declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProxyDecl {
    /// Proxy type (`light_v2`, `tv`, `receiver`).
    pub proxy: String,
    /// `proxybindingid` attribute.
    pub binding_id: Option<String>,
    /// `name` attribute.
    pub name: Option<String>,
    /// `primary` attribute.
    pub primary: Option<bool>,
}

/// Everything read out of one driver file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DriverInfo {
    /// File name or path as given.
    pub file: String,
    /// `c4i` or `c4z`.
    pub kind: String,
    /// Shown name.
    pub name: Option<String>,
    /// Maker.
    pub manufacturer: Option<String>,
    /// Model.
    pub model: Option<String>,
    /// Proxy type(s), joined with commas (as the Python catalog has it).
    pub proxy: Option<String>,
    /// The proxies one by one.
    pub proxies: Vec<ProxyDecl>,
    /// Driver version.
    pub version: Option<String>,
    /// Lowest OS version it runs on.
    pub min_os: Option<String>,
    /// Who made the driver.
    pub creator: Option<String>,
    /// `<control>` (`lua_gen`, `uidevice`, ...).
    pub control: Option<String>,
    /// `<controlmethod>` (`ip`, `serial`, `ir`, `zigbee`, ...).
    pub controlmethod: Option<String>,
    /// `<created>`.
    pub created: Option<String>,
    /// `<modified>`.
    pub modified: Option<String>,
    /// True when `<agent>` says so.
    pub agent: bool,
    /// True when `<combo>` says so.
    pub combo: bool,
    /// Commands.
    pub commands: Vec<CommandDecl>,
    /// Conditions.
    pub conditions: Vec<NamedDecl>,
    /// Variables.
    pub variables: Vec<NamedDecl>,
    /// Events.
    pub events: Vec<NamedDecl>,
    /// Connections.
    pub connections: Vec<ConnectionDecl>,
    /// Settings.
    pub properties: Vec<PropertyDecl>,
    /// `<capabilities>` as name -> text, in document order.
    pub capabilities: Vec<(String, String)>,
}

fn text(el: &Element, tag: &str) -> Option<String> {
    el.child(tag).map(|c| c.text.trim()).filter(|t| !t.is_empty()).map(str::to_string)
}

fn truth(el: &Element, tag: &str) -> Option<bool> {
    text(el, tag).map(|t| t.eq_ignore_ascii_case("true") || t == "1")
}

fn attr(el: &Element, name: &str) -> Option<String> {
    el.attr(name).filter(|v| !v.is_empty()).map(str::to_string)
}

fn id_name(el: &Element) -> (Option<String>, Option<String>) {
    (text(el, "id").or_else(|| attr(el, "id")), text(el, "name").or_else(|| attr(el, "name")))
}

fn params(cmd: &Element) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in cmd.iter("param") {
        if let Some(n) = text(p, "name").or_else(|| attr(p, "name")) {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

#[derive(Default)]
struct Vocab {
    commands: Vec<CommandDecl>,
    conditions: Vec<NamedDecl>,
    events: Vec<NamedDecl>,
    variables: Vec<NamedDecl>,
}

fn collect(container: &Element, v: &mut Vocab) {
    if let Some(c) = container.child("commands") {
        for cmd in c.children_named("command") {
            let (id, name) = id_name(cmd);
            v.commands.push(CommandDecl {
                id,
                name,
                params: params(cmd),
            });
        }
    }
    if let Some(c) = container.child("conditionals") {
        for x in c.children_named("conditional") {
            let (id, name) = id_name(x);
            v.conditions.push(NamedDecl {
                id,
                name,
                decl_type: None,
                description: None,
            });
        }
    }
    if let Some(c) = container.child("events") {
        for x in c.children_named("event") {
            let (id, name) = id_name(x);
            v.events.push(NamedDecl {
                id,
                name,
                decl_type: None,
                description: text(x, "description"),
            });
        }
    }
    if let Some(c) = container.child("variables") {
        for x in c.children_named("variable") {
            let (id, name) = id_name(x);
            v.variables.push(NamedDecl {
                id,
                name,
                decl_type: text(x, "type").or_else(|| attr(x, "type")),
                description: None,
            });
        }
    }
}

fn connections(root: &Element) -> Vec<ConnectionDecl> {
    let Some(cont) = root.child("connections") else { return Vec::new() };
    cont.children_named("connection")
        .map(|cn| {
            let class_details: Vec<ConnectionClass> = cn
                .find_all("classes/class")
                .into_iter()
                .filter_map(|cl| {
                    text(cl, "classname").map(|classname| ConnectionClass {
                        classname,
                        autobind: truth(cl, "autobind"),
                    })
                })
                .collect();
            ConnectionDecl {
                id: text(cn, "id").or_else(|| attr(cn, "id")).or_else(|| attr(cn, "proxybindingid")),
                name: text(cn, "connectionname"),
                conn_type: text(cn, "type"),
                consumer: text(cn, "consumer").map(|c| c.to_lowercase() == "true"),
                facing: text(cn, "facing"),
                classes: class_details.iter().map(|c| c.classname.clone()).collect(),
                class_details,
                hidden: truth(cn, "hidden"),
                linelevel: truth(cn, "linelevel"),
                audiosource: truth(cn, "audiosource"),
                videosource: truth(cn, "videosource"),
            }
        })
        .collect()
}

fn properties(root: &Element) -> Vec<PropertyDecl> {
    let Some(props) = root.child("config").and_then(|c| c.child("properties")) else {
        return Vec::new();
    };
    props
        .children_named("property")
        .filter_map(|p| {
            let name = text(p, "name")?;
            let prop_type = text(p, "type");
            Some(PropertyDecl {
                password: truth(p, "password").unwrap_or(false) || prop_type.as_deref() == Some("PASSWORD"),
                readonly: truth(p, "readonly").unwrap_or(false),
                default: text(p, "default"),
                items: p
                    .find_all("items/item")
                    .into_iter()
                    .map(|i| i.text.trim().to_string())
                    .collect(),
                minimum: text(p, "minimum"),
                maximum: text(p, "maximum"),
                prop_type,
                name,
            })
        })
        .collect()
}

/// Turn a `<devicedata>` element into the catalog entry.
pub fn parse_devicedata(root: &Element, file: &str) -> DriverInfo {
    // Vocabulary from the root, from a direct <config> (HTTP, camera and IR drivers put
    // their commands there; setter commands deeper under <config>/<properties> are left
    // out on purpose), and from proxies that carry their own blocks.
    let mut v = Vocab::default();
    collect(root, &mut v);
    if let Some(cfg) = root.child("config") {
        collect(cfg, &mut v);
    }
    let mut proxies = Vec::new();
    if let Some(ps) = root.child("proxies") {
        for p in ps.children_named("proxy") {
            collect(p, &mut v);
            let t = p.text.trim();
            if !t.is_empty() {
                proxies.push(ProxyDecl {
                    proxy: t.to_string(),
                    binding_id: attr(p, "proxybindingid"),
                    name: attr(p, "name"),
                    primary: attr(p, "primary").map(|x| x.eq_ignore_ascii_case("true")),
                });
            }
        }
    }
    let proxy = text(root, "proxy").or_else(|| {
        if proxies.is_empty() {
            None
        } else {
            Some(proxies.iter().map(|p| p.proxy.as_str()).collect::<Vec<_>>().join(","))
        }
    });
    let capabilities = root
        .child("capabilities")
        .map(|c| {
            c.children
                .iter()
                .map(|x| {
                    let t = x.text.trim();
                    (x.name.clone(), if t.is_empty() && !x.children.is_empty() { x.inner_xml() } else { t.to_string() })
                })
                .collect()
        })
        .unwrap_or_default();
    DriverInfo {
        file: file.to_string(),
        kind: if file.to_lowercase().ends_with(".c4z") { "c4z" } else { "c4i" }.to_string(),
        name: text(root, "name"),
        manufacturer: text(root, "manufacturer"),
        model: text(root, "model"),
        proxy,
        proxies,
        version: text(root, "version"),
        min_os: text(root, "minimum_os_version"),
        creator: text(root, "creator"),
        control: text(root, "control"),
        controlmethod: text(root, "controlmethod"),
        created: text(root, "created"),
        modified: text(root, "modified"),
        agent: truth(root, "agent").unwrap_or(false),
        combo: truth(root, "combo").unwrap_or(false),
        commands: v.commands,
        conditions: v.conditions,
        variables: v.variables,
        events: v.events,
        connections: connections(root),
        properties: properties(root),
        capabilities,
    }
}

/// The text of a driver XML: a byte-order mark is dropped, UTF-16 is converted, and bad
/// UTF-8 is replaced instead of refused.
pub fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |b: &[u8], le: bool| -> String {
        let units: Vec<u16> = b
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, true),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).to_string(),
        _ => String::from_utf8_lossy(bytes).to_string(),
    }
}

/// The `driver.xml` inside a `.c4z`, read by name into memory.
pub fn c4z_driver_xml(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| Error::Invalid(format!("not a valid .c4z file: {e}")))?;
    let names: Vec<String> = zip.file_names().filter_map(|n| n.ok()).map(|n| n.to_string()).collect();
    let member = names
        .iter()
        .find(|n| n.as_str() == "driver.xml")
        .or_else(|| names.iter().find(|n| n.eq_ignore_ascii_case("driver.xml")))
        .or_else(|| {
            names.iter().find(|n| {
                n.replace('\\', "/")
                    .rsplit('/')
                    .next()
                    .is_some_and(|b| b.eq_ignore_ascii_case("driver.xml"))
            })
        })
        .ok_or_else(|| Error::Invalid("no driver.xml in the .c4z file".to_string()))?
        .clone();
    let f = zip
        .by_name(&member)
        .map_err(|e| Error::Invalid(format!("cannot read driver.xml from the .c4z file: {e}")))?;
    let mut out = Vec::new();
    f.take(MAX_DRIVER_XML + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_DRIVER_XML {
        return Err(Error::Invalid("driver.xml in the .c4z file is too large".to_string()));
    }
    Ok(out)
}

/// The driver XML of a file's bytes: the bytes themselves for a `.c4i`, the `driver.xml`
/// member for a `.c4z`.
pub fn driver_xml(filename: &str, bytes: &[u8]) -> Result<String> {
    if filename.to_lowercase().ends_with(".c4z") {
        Ok(decode_text(&c4z_driver_xml(bytes)?))
    } else {
        Ok(decode_text(bytes))
    }
}

/// Parse a driver's XML text into the catalog entry.
pub fn parse_driver_xml(xml: &str, file: &str) -> Result<DriverInfo> {
    let root = Element::parse(xml).map_err(|e| Error::Invalid(format!("{file}: the driver XML does not parse: {e}")))?;
    if root.name == "devicedata" {
        return Ok(parse_devicedata(&root, file));
    }
    match root.find(".//devicedata") {
        Some(found) => Ok(parse_devicedata(found, file)),
        None => Err(Error::Invalid(format!("{file}: root is <{}>, expected <devicedata>", root.name))),
    }
}

/// Parse a driver file's bytes (`.c4i` or `.c4z`, by the file name).
pub fn parse_driver_bytes(filename: &str, bytes: &[u8]) -> Result<DriverInfo> {
    parse_driver_xml(&driver_xml(filename, bytes)?, filename)
}

/// Parse a driver file on disk.
pub fn parse_driver_file(path: &Path) -> Result<DriverInfo> {
    let bytes = std::fs::read(path)?;
    parse_driver_bytes(&path.to_string_lossy(), &bytes)
}

/// The few fields a driver list shows, read even from a file whose XML is too loose to
/// parse (many shipped drivers are): name, manufacturer, model, version, creator, control.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct DriverSummary {
    #[allow(missing_docs)]
    pub name: String,
    #[allow(missing_docs)]
    pub manufacturer: String,
    #[allow(missing_docs)]
    pub model: String,
    #[allow(missing_docs)]
    pub version: String,
    #[allow(missing_docs)]
    pub creator: String,
    #[allow(missing_docs)]
    pub control: String,
}

fn loose_tag(text: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut from = 0;
    while let Some(i) = text[from..].find(&open).map(|i| i + from + open.len()) {
        match text[i..].find('<') {
            Some(j) if text[i + j..].starts_with(&close) => return crate::xml::unescape(text[i..i + j].trim()),
            _ => from = i,
        }
    }
    String::new()
}

/// Name, maker, model, version, creator and control straight from a driver file's bytes.
/// Refuses a file that is not a Control4 driver.
pub fn describe(filename: &str, bytes: &[u8]) -> Result<DriverSummary> {
    let text = driver_xml(filename, bytes)?;
    if !text.contains("<devicedata") {
        return Err(Error::Invalid("not a Control4 driver".to_string()));
    }
    let get: Box<dyn Fn(&str) -> String> = match Element::parse(&text) {
        Ok(root) => Box::new(move |k: &str| {
            root.child_text(k)
                .filter(|t| !t.is_empty())
                .or_else(|| root.find_text(&format!(".//{k}")))
                .unwrap_or("")
                .trim()
                .to_string()
        }),
        Err(_) => {
            let t = text.clone();
            Box::new(move |k: &str| loose_tag(&t, k))
        }
    };
    Ok(DriverSummary {
        name: get("name"),
        manufacturer: get("manufacturer"),
        model: get("model"),
        version: get("version"),
        creator: get("creator"),
        control: get("control"),
    })
}

/// Every `.c4i` and then every `.c4z` directly inside `dir`, parsed. A file that does not
/// parse never stops the run: it is returned in the second list with the reason.
pub fn index_dir(dir: &Path, limit: Option<usize>) -> Result<(Vec<DriverInfo>, Vec<(String, String)>)> {
    let mut c4i = Vec::new();
    let mut c4z = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let p = entry?.path();
        match p.extension().and_then(|e| e.to_str()) {
            Some("c4i") => c4i.push(p),
            Some("c4z") => c4z.push(p),
            _ => {}
        }
    }
    c4i.sort();
    c4z.sort();
    c4i.extend(c4z);
    if let Some(n) = limit {
        c4i.truncate(n);
    }
    let (mut parsed, mut errors) = (Vec::new(), Vec::new());
    for p in c4i {
        match parse_driver_file(&p) {
            Ok(d) => parsed.push(d),
            Err(e) => errors.push((p.to_string_lossy().to_string(), e.to_string())),
        }
    }
    Ok((parsed, errors))
}

/// Drivers whose name, model, manufacturer or proxy, or any command name, contains
/// `query` (case ignored). An empty query finds nothing.
pub fn search<'a>(catalog: &'a [DriverInfo], query: &str) -> Vec<&'a DriverInfo> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    catalog
        .iter()
        .filter(|d| {
            let hay = [&d.name, &d.model, &d.manufacturer, &d.proxy]
                .iter()
                .filter_map(|f| f.as_deref())
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            hay.contains(&q)
                || d.commands
                    .iter()
                    .any(|c| c.name.as_deref().unwrap_or("").to_lowercase().contains(&q))
        })
        .collect()
}

/// Totals over a catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct CatalogStats {
    #[allow(missing_docs)]
    pub drivers: usize,
    #[allow(missing_docs)]
    pub commands: usize,
    #[allow(missing_docs)]
    pub conditions: usize,
    #[allow(missing_docs)]
    pub events: usize,
    #[allow(missing_docs)]
    pub variables: usize,
    #[allow(missing_docs)]
    pub connections: usize,
}

/// Count what a catalog holds.
pub fn stats(catalog: &[DriverInfo]) -> CatalogStats {
    CatalogStats {
        drivers: catalog.len(),
        commands: catalog.iter().map(|d| d.commands.len()).sum(),
        conditions: catalog.iter().map(|d| d.conditions.len()).sum(),
        events: catalog.iter().map(|d| d.events.len()).sum(),
        variables: catalog.iter().map(|d| d.variables.len()).sum(),
        connections: catalog.iter().map(|d| d.connections.len()).sum(),
    }
}

/// The driver files a project uses: the `config_data_file` of every driver, proxy and
/// agent item, lower-cased names kept once, in the order first seen.
pub fn files_used(project_or_items: &Element) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for it in project_or_items.iter("item") {
        if !matches!(it.child_text("type").map(str::trim), Some("6" | "7" | "9")) {
            continue;
        }
        if let Some(f) = it.find_text("itemdata/config_data_file").map(str::trim).filter(|f| !f.is_empty()) {
            if !out.iter().any(|x| x.eq_ignore_ascii_case(f)) {
                out.push(f.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_building_block_is_known_by_its_file() {
        assert!(no_device_behind("thermostatV2.c4i").unwrap().starts_with("thermostatV2.c4i has no device behind it"));
        // A packed driver of that name, a real device that names itself, and one that only starts like it.
        for f in ["thermostatV2.c4z", "control4_relaysingle.c4i", "tv_ir_example.c4i", "thermostatV2", ""] { assert_eq!(no_device_behind(f), None, "{f}") }
    }
    use std::io::Write;

    const C4I: &str = r#"<devicedata>
      <name>Example Light</name><manufacturer>Example Co</manufacturer><model>EX-1</model>
      <version>12</version><creator>Someone</creator><control>lua_gen</control><controlmethod>ip</controlmethod>
      <agent>false</agent>
      <proxies><proxy proxybindingid="5001" name="Example Light" primary="True">light_v2</proxy></proxies>
      <events><event><id>1</id><name>Pressed</name><description>When NAME is pressed</description></event></events>
      <config>
        <commands><command><name>SET_LEVEL</name><params><param><name>LEVEL</name></param><param name="RATE"/>
          <param><name>LEVEL</name></param></params></command></commands>
        <properties>
          <property><name>Mode</name><type>LIST</type><default>A</default><items><item>A</item><item>B</item></items></property>
          <property><name>Key</name><type>STRING</type><password>true</password></property>
          <property><name>State</name><type>STRING</type><readonly>true</readonly><command><name>NOPE</name></command></property>
        </properties>
      </config>
      <connections>
        <connection><id>5001</id><connectionname>Light</connectionname><type>2</type><consumer>False</consumer>
          <classes><class><classname>LIGHT_V2</classname><autobind>True</autobind></class></classes></connection>
        <connection proxybindingid="6001"><connectionname>Network</connectionname><type>4</type><consumer>True</consumer>
          <classes><class><classname>TCP</classname></class><class><classname>UDP</classname></class></classes></connection>
      </connections>
      <capabilities><dimmer>True</dimmer><ramp_level>True</ramp_level></capabilities>
    </devicedata>"#;

    #[test]
    fn a_c4i_is_read_whole() {
        let d = parse_driver_bytes("example.c4i", C4I.as_bytes()).unwrap();
        assert_eq!(d.name.as_deref(), Some("Example Light"));
        assert_eq!(d.proxy.as_deref(), Some("light_v2"));
        assert_eq!(d.proxies[0].binding_id.as_deref(), Some("5001"));
        assert_eq!(d.commands.len(), 1, "setter commands under properties are left out");
        assert_eq!(d.commands[0].params, ["LEVEL", "RATE"]);
        assert_eq!(d.events[0].description.as_deref(), Some("When NAME is pressed"));
        assert_eq!(d.connections.len(), 2);
        assert_eq!(d.connections[0].consumer, Some(false));
        assert_eq!(d.connections[1].id.as_deref(), Some("6001"));
        assert_eq!(d.connections[1].classes, ["TCP", "UDP"]);
        assert_eq!(d.properties.len(), 3);
        assert!(d.properties[1].password && d.properties[2].readonly);
        assert_eq!(d.properties[0].items, ["A", "B"]);
        assert_eq!(d.capabilities[0], ("dimmer".to_string(), "True".to_string()));
        assert_eq!(search(std::slice::from_ref(&d), "set_lev").len(), 1);
        assert_eq!(search(std::slice::from_ref(&d), "").len(), 0);
        assert_eq!(stats(std::slice::from_ref(&d)).connections, 2);
    }

    fn c4z(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in members {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn a_c4z_is_read_by_member_name_only() {
        let bytes = c4z(&[("driver.lua", b"print('never run')"), ("driver.xml", C4I.as_bytes())]);
        let d = parse_driver_bytes("example.c4z", &bytes).unwrap();
        assert_eq!((d.kind.as_str(), d.model.as_deref()), ("c4z", Some("EX-1")));
        let nested = c4z(&[("sub/Driver.XML", C4I.as_bytes())]);
        assert!(parse_driver_bytes("x.c4z", &nested).is_ok());
        assert!(parse_driver_bytes("x.c4z", &c4z(&[("readme.txt", b"hi")])).is_err());
        assert!(parse_driver_bytes("x.c4z", b"<devicedata/>").is_err());
    }

    #[test]
    fn describe_survives_loose_xml_and_odd_encodings() {
        let loose = "<devicedata><name>Loose &amp; Co</name><model>L1</model><bad attr=oops></devicedata>";
        let s = describe("l.c4i", loose.as_bytes()).unwrap();
        assert_eq!((s.name.as_str(), s.model.as_str(), s.version.as_str()), ("Loose & Co", "L1", ""));
        let mut utf16 = vec![0xFF, 0xFE];
        for u in "<devicedata><name>Wide</name></devicedata>".encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(describe("w.c4i", &utf16).unwrap().name, "Wide");
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(C4I.as_bytes());
        assert_eq!(describe("b.c4i", &bom).unwrap().creator, "Someone");
        assert!(describe("n.c4i", b"<html/>").is_err());
    }

    #[test]
    fn files_a_project_uses() {
        let root = Element::parse(
            "<systemitems><item><id>1</id><type>1</type><subitems>\
             <item><id>5</id><type>6</type><itemdata><config_data_file>a.c4z</config_data_file></itemdata><subitems>\
               <item><id>6</id><type>7</type><itemdata><config_data_file>light_v2.c4i</config_data_file></itemdata></item></subitems></item>\
             <item><id>7</id><type>7</type><itemdata><config_data_file>LIGHT_V2.c4i</config_data_file></itemdata></item>\
             <item><id>8</id><type>8</type><itemdata><config_data_file>room.c4i</config_data_file></itemdata></item>\
             </subitems></item></systemitems>",
        )
        .unwrap();
        assert_eq!(files_used(&root), ["a.c4z", "light_v2.c4i"]);
    }
}
