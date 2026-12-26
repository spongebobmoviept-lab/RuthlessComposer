//! One row of the list: everything that is known about one device, and who said so.
use crate::services::{self, Service};
use crate::vendor;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

/// Milliseconds since 1970.
pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// What a source can tell. The names are the ones of the ops.
pub const NAME: &str = "name";
pub const MAKER: &str = "maker";
pub const MODEL: &str = "model";
pub const SERIAL: &str = "serial";
pub const FIRMWARE: &str = "firmware";
pub const MAC: &str = "mac";
/// What kind of thing it says it is, in its own words.
pub const TYPE: &str = "type";
/// The Control4 driver file it names.
pub const DRIVER: &str = "driver";
pub const PROXY: &str = "proxy";
/// The address it was set to, its mask and its gateway, as it says itself.
pub const SET_IP: &str = "set_ip";
pub const MASK: &str = "mask";
pub const GATEWAY: &str = "gateway";
pub const DHCP: &str = "dhcp";
/// Where its ONVIF service is.
pub const ONVIF: &str = "onvif";
/// A camera that was never given a password.
pub const ACTIVATED: &str = "activated";
pub const TITLE: &str = "title";
/// Whom the certificate of its secure page is made out to.
pub const CERTIFICATE: &str = "certificate";
/// Who passed on what it said: it is in another network.
pub const THROUGH: &str = "through";

/// Who is believed first when two say different things.
const BEST: &[&str] = &["camera", "sddp", "ubiquiti", "hikvision", "upnp", "snmp", "mdns", "onvif", "netbios", "web", "tls", "dns", "banner"];
fn rank(source: &str) -> usize {
    BEST.iter().position(|b| *b == source).unwrap_or(BEST.len())
}

/// A web page that answered.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub tls: bool,
    pub title: String,
}

/// One thing that was heard about one address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hint {
    pub ip: Option<Ipv4Addr>,
    /// `ping`, `arp`, `ports`, `mdns`, `upnp`, `sddp`, `ubiquiti`, `onvif`, `hikvision`, `netbios`, `dns`, `snmp`, `web`.
    pub source: &'static str,
    /// More addresses of the same device, as it says itself.
    pub also: Vec<Ipv4Addr>,
    pub facts: Vec<(&'static str, String)>,
    /// Open ports with what answers there.
    pub ports: Vec<(u16, String)>,
    pub services: Vec<String>,
    /// Web pages that answered, by their port.
    pub pages: Vec<(u16, Page)>,
    pub ms: Option<f32>,
    /// It asked for a sign-in.
    pub lock: bool,
    /// It said goodbye.
    pub leaving: bool,
}
impl Hint {
    pub fn new(ip: Ipv4Addr, source: &'static str) -> Hint {
        Hint { ip: Some(ip), source, ..Default::default() }
    }
    /// Leaves out what is empty.
    pub fn fact(mut self, what: &'static str, value: impl Into<String>) -> Hint {
        let v = value.into().trim().to_string();
        if !v.is_empty() {
            self.facts.push((what, v));
        }
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    /// A number for this row, the same as long as the program runs.
    pub id: i64,
    /// What it is remembered by: its MAC address, or its IP address while that is unknown.
    pub key: String,
    pub ip: String,
    /// More addresses of the same device.
    pub also: Vec<String>,
    pub mac: String,
    /// The best name there is. `given` wins.
    pub name: String,
    /// The name a person gave it.
    pub given: String,
    pub note: String,
    /// What it is: `camera`, `controller`, `switch`, ... Empty: not known.
    pub kind: String,
    /// The kind was picked by a person.
    pub kind_given: bool,
    pub maker: String,
    pub model: String,
    pub serial: String,
    pub firmware: String,
    /// Fact, then who said it, then what they said.
    pub facts: BTreeMap<String, BTreeMap<String, String>>,
    pub ports: BTreeMap<u16, String>,
    pub services: BTreeSet<String>,
    pub pages: BTreeMap<u16, Page>,
    /// What answers on it, in plain words: worked out from the ports, the pages and the services.
    pub answers: Vec<Service>,
    /// How it was found.
    pub via: BTreeSet<String>,
    /// The way it was reached: the network card of this computer, and the router between.
    pub over: String,
    pub ms: Option<f32>,
    pub first_seen: i64,
    pub last_seen: i64,
    /// `new`, `gone`, `changed`, or empty.
    pub mark: String,
    /// What changed, in words.
    pub changes: Vec<String>,
    /// Something is wrong with its address, in words.
    pub problems: Vec<String>,
    pub lock: bool,
    /// Its own web page.
    pub web: String,
    /// The Control4 driver file it asks for.
    pub driver: String,
    /// It speaks ONVIF.
    pub onvif: bool,
}

impl Device {
    pub fn fact(&self, what: &str) -> Option<&str> {
        self.facts.get(what)?.iter().min_by_key(|(s, _)| rank(s)).map(|(_, v)| v.as_str())
    }
    pub fn add(&mut self, h: &Hint) {
        self.via.insert(h.source.into());
        for (what, v) in &h.facts {
            let said = self.facts.entry((*what).into()).or_default();
            // One source often has several names for one device. The one that tells most stays.
            let less = |worth: fn(&str) -> u8| said.get(h.source).is_some_and(|old| worth(v) > worth(old));
            if !match *what {
                NAME => less(name_worth),
                MODEL => less(model_worth),
                _ => false,
            } {
                said.insert(h.source.into(), v.clone());
            }
        }
        for ip in h.also.iter().map(Ipv4Addr::to_string) {
            if ip != self.ip && !self.also.contains(&ip) {
                self.also.push(ip);
            }
        }
        for (p, s) in &h.ports {
            let old = self.ports.entry(*p).or_default();
            if !s.is_empty() {
                *old = s.clone();
            }
        }
        self.services.extend(h.services.iter().cloned());
        self.pages.extend(h.pages.iter().cloned());
        if h.ms.is_some() {
            self.ms = h.ms;
        }
        self.lock |= h.lock;
        self.last_seen = now();
    }
    /// Work out what is shown from what was heard.
    pub fn settle(&mut self) {
        let get = |d: &Device, w: &str| d.fact(w).unwrap_or("").to_string();
        if self.mac.is_empty()
            // What answers at this address on the wire counts, not what somebody says about it.
            && let Some(m) = self.facts.get(MAC).and_then(|m| m.get("arp")).map(String::as_str).or(self.fact(MAC)).and_then(vendor::tidy_mac)
        {
            self.mac = m;
        }
        self.key = if self.mac.is_empty() { self.ip.clone() } else { self.mac.clone() };
        let chip = tidy_maker(vendor::maker(&self.mac).unwrap_or(""));
        self.maker = match self.fact(MAKER).filter(|m| !EMPTY.contains(&m.to_lowercase().as_str())) {
            Some(m) => tidy_maker(m),
            // The MAC address often names only the maker of the network chip.
            None => self.brand().map_or(chip.clone(), str::to_string),
        };
        self.model = self.best(MODEL, model_worth).unwrap_or_default();
        // Speakers of others say they are an Apple TV, so that a phone talks to them.
        if self.model.starts_with("AppleTV") && !chip.is_empty() && chip != "Apple" {
            self.model.clear();
        }
        self.serial = get(self, SERIAL);
        self.firmware = get(self, FIRMWARE);
        self.driver = get(self, DRIVER);
        self.onvif = self.facts.contains_key(ONVIF);
        self.name = if !self.given.is_empty() {
            self.given.clone()
        } else {
            self.best(NAME, name_worth).or_else(|| self.fact(TITLE).filter(|t| !is_noise(t)).map(str::to_string)).or_else(|| self.fact(CERTIFICATE).and_then(certificate_name)).unwrap_or_default()
        };
        // Many are only known by the name they came with, and that is the model: "C4-8AMP1-B", "USW-Enterprise-8-PoE".
        let model_name = match self.maker.as_str() {
            "Control4" => self.name.starts_with("C4-"),
            "Ubiquiti" => ["US-", "USW", "UAP", "U6-", "U7-", "UDM", "UCG"].iter().any(|p| self.name.starts_with(p)),
            _ => false,
        };
        if self.model.is_empty() && self.given.is_empty() && model_name {
            self.model = self.name.clone();
        }
        self.answers = services::of(self);
        // The page for people is nearly always on one of these; else the first there is.
        let page = |p: u16| self.answers.iter().find(|s| s.port == Some(p) && !s.url.is_empty());
        self.web = [80, 443, 8080, 8000, 8443, 8888].into_iter().find_map(page).or_else(|| self.answers.iter().find(|s| !s.url.is_empty())).map(|s| s.url.clone()).unwrap_or_default();
        if !self.kind_given {
            // What was known once is not forgotten because less was heard this time.
            let now = kind(self);
            if !now.is_empty() {
                self.kind = now.into();
            }
        }
    }
    /// What tells most, and among equals from the source that is believed first.
    fn best(&self, what: &str, worth: fn(&str) -> u8) -> Option<String> {
        let clean = |s: &str, v: &str| {
            let v = if s == "dns" { v.split('.').next().unwrap_or(v) } else { v.trim_end_matches(".local") };
            // "Printer[00A1B2]", "raspberrypi [00:a1:b2:...]": the part in brackets is for machines.
            let v = if v.ends_with(']') { v.rsplit_once('[').map_or(v, |(a, _)| a) } else { v }.trim();
            v.to_string()
        };
        let all = self.facts.get(what)?.iter().map(|(s, v)| (s, clean(s, v))).filter(|(_, v)| !v.is_empty());
        // "core3-000FFF100010" is how everybody knows a Control4 controller.
        let own = |s: &str| what == NAME && s == "sddp" && self.maker == "Control4";
        let mut all: Vec<_> = all.map(|(s, v)| (if own(s) { 0 } else { worth(&v).max(u8::from(what == NAME && v.contains(&self.ip))) }, rank(s), v)).collect();
        // Only the maker's name again: "Amcrest".
        all.retain(|(w, _, v)| *w < NOTHING && !(what == NAME && (v.eq_ignore_ascii_case(&self.maker) || SHORT.iter().any(|(_, s)| v.eq_ignore_ascii_case(s)))));
        all.sort();
        all.into_iter().next().map(|(_, _, v)| v)
    }
    /// The maker, from what the device says about itself.
    fn brand(&self) -> Option<&'static str> {
        const WORDS: &[(&str, &str)] = &[("hp", "HP"), ("lutron", "Lutron"), ("creality", "Creality"), ("epson", "Epson"), ("canon", "Canon"), ("brother", "Brother"), ("bambu", "Bambu Lab"), ("ecobee", "ecobee"), ("sonos", "Sonos"), ("hue", "Philips Hue"), ("axis", "Axis"), ("denon", "Denon"), ("marantz", "Marantz"), ("yamaha", "Yamaha"), ("samsung", "Samsung"), ("roku", "Roku"), ("nv_shield_remote", "NVIDIA")];
        let first = |t: &str| WORDS.iter().find(|(w, _)| t.to_lowercase().strip_prefix(w).is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric()))).map(|(_, b)| *b);
        self.fact(MODEL).and_then(first).or_else(|| self.fact("host").and_then(first)).or_else(|| self.services.iter().find_map(|s| first(s.trim_start_matches('_'))))
    }
    /// This source has told something about it, now or earlier.
    pub fn heard_by(&self, source: &str) -> bool {
        self.via.contains(source) || self.facts.values().any(|v| v.contains_key(source))
    }
    /// The computer this program runs on.
    pub fn is_me(&self) -> bool {
        self.facts.get("role").is_some_and(|r| r.values().any(|v| v == "this computer"))
    }
    /// What it is called in a sentence.
    pub fn label(&self) -> String {
        [&self.name, &self.model, &self.maker].into_iter().find(|s| !s.is_empty()).unwrap_or(&self.ip).clone()
    }
    /// What is different from how it was before, in words.
    pub fn differs(&self, old: &Device) -> Vec<String> {
        let mut out = vec![];
        if old.ip != self.ip {
            out.push(format!("Address was {}", old.ip));
        }
        // Not heard this time is not a change: only two known values can differ.
        for (what, a, b) in [("Firmware", &old.firmware, &self.firmware), ("Model", &old.model, &self.model), ("Serial number", &old.serial, &self.serial)] {
            if !a.is_empty() && !b.is_empty() && a != b {
                out.push(format!("{what} was {a}"));
            }
        }
        if !old.mac.is_empty() && !self.mac.is_empty() && old.mac != self.mac {
            out.push(format!("Another device was here ({})", old.mac));
        }
        out
    }
}

/// Words that stand where a maker or a model should be.
const EMPTY: &[&str] = &["general", "generic", "unknown", "none", "n/a", "manufacturer", "model", "default", "onvif", "virtual", "basic", "ipc", "ip camera", "ipcamera", "network camera", "mediarenderer", "zoneplayer", "dummy", "0"];
/// Says nothing at all.
const NOTHING: u8 = 9;
/// How much a name tells a person: 0 is the best.
fn name_worth(v: &str) -> u8 {
    if is_noise(v) {
        return NOTHING;
    }
    // A number of the factory in it: "sony-tv-0200c0ffee01", "RINCON_0200C0FFEE0201400" (made-up numbers).
    u8::from(v.split(|c: char| !c.is_ascii_hexdigit()).any(|w| w.len() >= 10 && w.chars().filter(char::is_ascii_digit).count() >= 3))
}
fn model_worth(v: &str) -> u8 {
    let l = v.trim().to_lowercase();
    if EMPTY.contains(&l.as_str()) || !l.contains(|c: char| c.is_alphabetic()) {
        return NOTHING;
    }
    // What the software calls itself, not the number on the device.
    u8::from(l.starts_with("bravia 4k") || l.starts_with("appletv") || l.starts_with("nvidia-"))
}
/// Titles and names that say nothing about the device.
pub fn is_noise(s: &str) -> bool {
    let l = s.trim().trim_end_matches(['.', '!', '…']).trim().to_lowercase();
    l.len() < 2
        || ["uuid:", "urn:", "adb-"].iter().any(|p| l.starts_with(p))
        || !l.contains(|c: char| c.is_alphabetic())
        || l.len() == 36 && l.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        || l.parse::<Ipv4Addr>().is_ok()
        || ["localhost", "index", "home", "login", "log in", "web", "web service", "webserver", "welcome", "document", "404 not found", "not found", "401 unauthorized", "unauthorized", "redirecting", "redirect", "loading", "please wait", "302 moved temporarily", "moved", "moved permanently", "object moved", "document moved", "bad request", "400 bad request", "it works", "welcome to nginx", "apache2 ubuntu default page: it works", "apache2 debian default page: it works", "test page", "sign in", "signin", "dashboard", "403 forbidden", "302 found", "301 moved permanently", "error", "untitled", "none", "unknown", "(none)", "virtual"]
            .contains(&l.as_str())
}
/// A name for a device out of its certificate: "nas.example.lan" is one, "*.example.com" and what every device
/// of a maker has are none.
fn certificate_name(subject: &str) -> Option<String> {
    let whole = subject.split_once("CN=").map_or(subject, |(_, n)| n);
    let name = whole.split(['.', ',']).next().unwrap_or("").trim();
    let l = name.to_lowercase();
    let usual = ["www", "example", "localhost", "ubuntu", "debian", "default", "self-signed", "selfsigned", "server", "test", "admin", "router", "device", "ssl", "https", "certificate", "traefik default cert", "fake", "unifi", "kubernetes"];
    (!is_noise(name) && !name.contains('*') && !usual.iter().any(|u| l == *u) && !l.contains("default") && name_worth(name) == 0).then(|| name.to_string())
}
/// Company names as people say them.
const SHORT: &[(&str, &str)] = &[
    ("hikvision", "Hikvision"), ("dahua", "Dahua"), ("axis communications", "Axis"), ("control4", "Control4"), ("snapav", "SnapAV"), ("snap one", "Snap One"),
    ("sonos", "Sonos"), ("ubiquiti", "Ubiquiti"), ("hewlett packard", "HP"), ("samsung", "Samsung"), ("lg electronics", "LG"), ("lg innotek", "LG"), ("sony", "Sony"), ("apple", "Apple"),
    ("philips lighting", "Philips Hue"), ("signify", "Philips Hue"), ("amazon tech", "Amazon"), ("google", "Google"), ("lutron", "Lutron"), ("raspberry pi", "Raspberry Pi"),
    ("tp-link", "TP-Link"), ("netgear", "Netgear"), ("cisco", "Cisco"), ("synology", "Synology"), ("qnap", "QNAP"), ("intel corporate", "Intel"), ("dell", "Dell"), ("vmware", "VMware"),
    ("espressif", "Espressif"), ("roku", "Roku"), ("denon", "Denon"), ("d&m holdings", "Denon or Marantz"), ("yamaha", "Yamaha"), ("microsoft", "Microsoft"), ("global cache", "Global Cache"),
    ("amcrest", "Amcrest"), ("nvidia", "NVIDIA"), ("shenzhen intellirocks", "Govee"), ("gd midea", "Midea"), ("pakedge", "Pakedge"), ("fanvil", "Fanvil"), ("asustek", "ASUS"), ("giga-byte", "Gigabyte"), ("shenzhen meigao", "Minisforum"), ("creality", "Creality"), ("ecobee", "ecobee"), ("resideo", "Honeywell Home"), ("nest labs", "Google Nest"), ("araknis", "Araknis"), ("luma", "Luma"), ("brother", "Brother"), ("seiko epson", "Epson"), ("canon", "Canon"),
];
fn tidy_maker(m: &str) -> String {
    let l = m.to_lowercase();
    match SHORT.iter().find(|(k, _)| l.starts_with(k) || k.len() > 5 && l.contains(k)) {
        Some((_, s)) => s.to_string(),
        None => m.trim().trim_end_matches([',', '.']).to_string(),
    }
}

/// What kind of thing this is, from everything that was heard. The first rule that fits wins;
/// when none fits the answer is "not known", not a guess.
fn kind(d: &Device) -> &'static str {
    let low = |s: &str| s.to_lowercase();
    let ty = low(d.fact(TYPE).unwrap_or(""));
    let proxy = low(d.fact(PROXY).unwrap_or(""));
    let maker = low(&format!("{} {}", d.maker, vendor::maker(&d.mac).unwrap_or("")));
    let text = low(&format!("{} {} {}", d.name, d.model, d.fact(TITLE).unwrap_or("")));
    let has = |p: u16| d.ports.contains_key(&p);
    let svc = |s: &str| d.services.iter().any(|x| x.starts_with(s));
    let any = |t: &str, w: &[&str]| w.iter().any(|w| t.contains(w));
    let role = |w: &str| d.facts.get("role").is_some_and(|r| r.values().any(|v| v == w));
    if d.is_me() {
        return "computer";
    }
    match proxy.as_str() {
        "camera" => return "camera",
        p if p.starts_with("light") => return "light",
        "tv" => return "tv",
        "receiver" | "avswitch" => return "receiver",
        "amplifier" => return "amplifier",
        "thermostat" | "thermostatv2" => return "thermostat",
        "controller" => return "controller",
        "media_player" | "media_service" => return "media-player",
        "doorstation" => return "doorstation",
        "lock" => return "lock",
        _ => {}
    }
    // UniFi: by its model, or by what people call it ("Shop AC Pro", "Closet WAP").
    if maker.contains("ubiquiti") {
        let is = [
            ("camera", &["uvc", "unifi protect"][..]),
            ("router", &["udm", "ucg", "usg", "uxg", "udr", "udw", "dream machine", "dream router", "gateway"]),
            ("recorder", &["unvr"]),
            ("switch", &["usw", "us-8", "us-16", "us-24", "us-48", "us8", "us16", "us24", "switch", "aggregation"]),
            ("telephone", &["utp", "talk", "uvp"]),
            ("access-point", &["uap", "u6", "u7", "ac pro", "acpro", "ac-pro", "ac lite", "nanohd", "mesh", "wap", "access point"]),
        ];
        if let Some((k, _)) = is.iter().find(|(_, w)| any(&text, w)) {
            return k;
        }
    }
    // Hikvision's numbers for doors begin with DS-K.
    if any(&text, &["door station", "doorstation", "doorbell", "intercom", "ds-k", "doorbird"]) || any(&ty, &["doorstation"]) {
        return "doorstation";
    }
    if any(&ty, &["touchscreen", "touch_screen"]) || any(&text, &["touch screen", "touchscreen", "t3-7", "t4-", "t5-"]) && maker.contains("control4") {
        return "touchscreen";
    }
    // "c4:control4_ea3", "c4:control4_core5". Remotes and other parts say "c4:control4_..." too.
    let model = ty.strip_prefix("c4:control4_").unwrap_or("");
    let digit = |p: &str| model.strip_prefix(p).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    if any(&ty, &["c4:controller", "control4:controller", "c4:director"]) || model.starts_with("core") || digit("ea") || digit("ca") || digit("hc") || has(5021) && (has(5020) || maker.contains("control4")) {
        return "controller";
    }
    if d.onvif || has(554) && any(&maker, &["hikvision", "dahua", "axis", "amcrest", "hanwha", "vivotek", "reolink"]) || d.heard_by("hikvision") {
        return if any(&text, &["nvr", "dvr", "recorder"]) || any(&ty, &["nvr", "dvr"]) { "recorder" } else { "camera" };
    }
    if any(&text, &["nvr", "dvr"]) && has(554) {
        return "recorder";
    }
    if maker.contains("control4") && any(&text, &["amp"]) || any(&text, &["triad"]) {
        return "amplifier";
    }
    if any(&maker, &["raspberry pi"]) || svc("_home-assistant") {
        return "computer";
    }
    if any(&maker, &["creality", "bambu", "prusa"]) || svc("_octoprint") {
        return "printer";
    }
    if any(&maker, &["ecobee", "honeywell home", "resideo", "midea"]) || any(&text, &["thermostat"]) {
        return "thermostat";
    }
    if svc("_ipp") || svc("_printer") || svc("_pdl-datastream") || has(9100) || has(631) {
        return "printer";
    }
    if any(&maker, &["sonos"]) || svc("_sonos") || svc("_spotify-connect") && !svc("_googlecast") {
        return "speaker";
    }
    if any(&ty, &["wattbox", "power", "outlet"]) || any(&text, &["wattbox", "pdu"]) {
        return "outlet";
    }
    if svc("_androidtvremote") || any(&ty, &["dial-multiscreen", "tvdevice", "roku:ecp"]) || any(&text, &["bravia", "[tv]", "smart tv", "roku"]) || any(&maker, &["roku", "vizio"]) {
        return "tv";
    }
    if svc("_airplay") && any(&text, &["apple tv", "appletv"]) || svc("_googlecast") || any(&ty, &["mediarenderer"]) {
        return "media-player";
    }
    if any(&text, &["receiver", "avr-", "denon", "marantz", "anthem"]) {
        return "receiver";
    }
    if any(&ty, &["internetgatewaydevice"]) || any(&text, &["router", "gateway", "firewall", "pfsense", "opnsense"]) || role("gateway") {
        return "router";
    }
    if any(&text, &["access point", "unifi ap", "wap", "uap-"]) || any(&ty, &["wlanaccesspoint"]) {
        return "access-point";
    }
    if any(&text, &["switch", "poe"]) && !any(&text, &["nintendo"]) {
        return "switch";
    }
    if any(&maker, &["lutron", "philips hue"]) || any(&text, &["lutron", "hue bridge", "philips hue"]) || svc("_hue") || svc("_lutron") || svc("_leap") {
        return "light";
    }
    if any(&text, &["synology", "qnap", "diskstation", "readynas", "truenas"]) || svc("_adisk") {
        return "storage";
    }
    if any(&text, &["iphone", "ipad", "android", "galaxy", "pixel"]) || svc("_apple-mobdev2") {
        return "phone";
    }
    if has(5060) || any(&text, &["pbx", "voip", "ip phone"]) || any(&maker, &["grandstream", "yealink", "polycom", "snom", "fanvil"]) {
        return "telephone";
    }
    if svc("_raop") || svc("_airplay") {
        return "media-player";
    }
    if has(3389) || has(445) || d.heard_by("netbios") || svc("_smb") || svc("_workstation") || any(&text, &["macbook", "imac", "desktop-", "laptop"]) {
        return "computer";
    }
    // The greeting of SSH names a system that runs on computers. Network gear and small devices were sorted out above.
    if d.ports.get(&22).is_some_and(|b| any(&low(b), &["ubuntu", "debian", "raspbian", "freebsd", "for_windows"])) && !maker.contains("ubiquiti") {
        return "computer";
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(ip: &str, hints: &[Hint]) -> Device {
        let mut d = Device { ip: ip.into(), ..Default::default() };
        for h in hints {
            d.add(h);
        }
        d.settle();
        d
    }
    fn at(source: &'static str) -> Hint {
        Hint::new("10.77.0.9".parse().unwrap(), source)
    }

    #[test]
    fn the_best_source_names_it() {
        let mut d = heard("10.77.0.9", &[at("dns").fact(NAME, "host-9.lan"), at("mdns").fact(NAME, "Lobby.local"), at("web").fact(TITLE, "Login")]);
        assert_eq!(d.name, "Lobby");
        d.given = "Front gate".into();
        d.settle();
        assert_eq!(d.name, "Front gate");
        assert_eq!(d.facts["name"].len(), 2, "every source stays readable");
        assert_eq!(heard("10.77.0.9", &[at("web").fact(TITLE, "Login")]).name, "");
    }

    #[test]
    fn kinds() {
        let k = |h: &[Hint]| heard("10.77.0.9", h).kind;
        assert_eq!(k(&[at("onvif").fact(ONVIF, "http://10.77.0.9/onvif/device_service")]), "camera");
        assert_eq!(k(&[at("sddp").fact(TYPE, "example:amplifier").fact(PROXY, "amplifier")]), "amplifier");
        assert_eq!(k(&[Hint { ports: vec![(5020, "".into()), (5021, "".into())], ..at("ports") }]), "controller");
        assert_eq!(k(&[at("ping")]), "", "nothing known is not a guess");
        assert_eq!(k(&[at("ping").fact(MAC, "00:0E:58:00:00:01")]), "speaker");
    }

    #[test]
    fn names_for_people_win() {
        let d = heard("10.77.0.9", &[at("sddp").fact(NAME, "uuid:12345678-1234-1234-1234-123456789012"), at("mdns").fact(NAME, "adb-0123456789012"), at("upnp").fact(NAME, "SHIELD")]);
        assert_eq!(d.name, "SHIELD");
        let d = heard("10.77.0.9", &[at("sddp").fact(NAME, "sony-tv-0123456789AB").fact(MODEL, "XBR-55A8G"), at("upnp").fact(NAME, "Bedroom TV").fact(MODEL, "MediaRenderer"), at("mdns").fact(MODEL, "AppleTV3,2")]);
        assert_eq!((d.name.as_str(), d.model.as_str()), ("Bedroom TV", "XBR-55A8G"));
        let d = heard("10.77.0.9", &[at("upnp").fact(NAME, "Home (10.77.0.9)"), at("mdns").fact(NAME, "Hue Bridge - 0A1B2C")]);
        assert_eq!(d.name, "Hue Bridge - 0A1B2C");
        // Nothing better is known: then that.
        assert_eq!(heard("10.77.0.9", &[at("sddp").fact(NAME, "ea1-000FFF000001"), at("mdns").fact(NAME, "virtual")]).name, "ea1-000FFF000001");
        let d = heard("10.77.0.9", &[at("onvif").fact(NAME, "Amcrest").fact(MODEL, "IP5M-T1179E"), at("upnp").fact(NAME, "AMC0000000000000001").fact(MAKER, "General").fact(MODEL, "IPC"), at("ping").fact(MAC, "9C:8E:CD:00:00:01")]);
        assert_eq!((d.name.as_str(), d.maker.as_str(), d.model.as_str()), ("AMC0000000000000001", "Amcrest", "IP5M-T1179E"));
        // Two names from one source, in any order.
        for names in [["Kitchen", "adb-0123456789"], ["adb-0123456789", "Kitchen"]] {
            assert_eq!(heard("10.77.0.9", &names.map(|n| at("mdns").fact(NAME, n))).name, "Kitchen");
        }
        assert_eq!(heard("10.77.0.9", &[at("mdns").fact(NAME, "HP LaserJet M177[00A1B2]").fact(MODEL, "HP LaserJet M177")]).name, "HP LaserJet M177");
        assert_eq!(heard("10.77.0.9", &[at("mdns").fact(NAME, "[TV] Samsung 7")]).name, "[TV] Samsung 7");
    }

    #[test]
    fn kinds_by_name_and_maker() {
        let k = |mac: &str, h: Hint| heard("10.77.0.9", &[h.fact(MAC, mac)]);
        let u = "68:D7:9A:00:00:01";
        for (name, kind) in [("USW-Enterprise-8-PoE", "switch"), ("US-8-60W", "switch"), ("USWAggregation", "switch"), ("LakeBarnACPro", "access-point"), ("AtticWap", "access-point"), ("UTP-G3-den", "telephone")] {
            let d = k(u, at("dns").fact(NAME, format!("{name}.localdomain")));
            assert_eq!((d.kind.as_str(), d.name.as_str()), (kind, name));
        }
        assert_eq!(k(u, at("ubiquiti").fact(NAME, "Front Porch").fact(MODEL, "UVC G5 Turret Ultra")).kind, "camera");
        let d = k("00:0F:FF:00:00:01", at("dns").fact(NAME, "C4-8AMP1-B.localdomain"));
        assert_eq!((d.kind.as_str(), d.model.as_str()), ("amplifier", "C4-8AMP1-B"));
        assert_eq!(k("BC:AD:28:00:00:01", at("onvif").fact(ONVIF, "http://x/").fact(MODEL, "DS-KV8113-WME1(B)")).kind, "doorstation");
        let d = k("F4:5E:AB:00:00:01", Hint { services: vec!["_leap._tcp".into(), "_lutron._tcp".into()], ..at("mdns").fact(NAME, "Smart Bridge 2").fact("host", "Lutron-00000001.local") });
        assert_eq!((d.kind.as_str(), d.maker.as_str()), ("light", "Lutron"));
    }

    #[test]
    fn a_device_behind_a_router_gets_what_can_be_known() {
        // No MAC address, no announcement: only what answers on its ports.
        let ssh = |b: &str| Hint { ports: vec![(22, b.to_string())], ..at("banner") };
        assert_eq!(heard("192.0.2.9", &[ssh("SSH-2.0-OpenSSH_9.6p1 Ubuntu-3ubuntu13")]).kind, "computer");
        assert_eq!(heard("192.0.2.9", &[ssh("SSH-2.0-dropbear")]).kind, "", "many small devices have that");
        assert_eq!(heard("192.0.2.9", &[ssh("SSH-2.0-OpenSSH_9.2p1 Debian-2"), at("dns").fact(NAME, "rack-switch.lan")]).kind, "switch");
        let web = |title: &str, cert: &str| heard("192.0.2.9", &[at("web").fact(TITLE, title).fact(CERTIFICATE, cert)]).name;
        assert_eq!(web("Redirecting...", "archive.example.lan"), "archive");
        assert_eq!(web("Photo Archive", "O=Example, CN=archive.example.lan"), "Photo Archive");
        assert_eq!(web("", "C=US, O=Example, CN=archive.example.lan, OU=x"), "archive");
        for no in ["*.example.com", "localhost", "192.0.2.9", "TRAEFIK DEFAULT CERT", "0123456789AB"] { assert_eq!(web("Loading…", no), "", "{no}") }
    }

    #[test]
    fn every_page_can_be_opened() {
        let page = |p: u16, tls: bool| Hint { ports: vec![(p, String::new())], pages: vec![(p, Page { tls, title: String::new() })], ..at("web") };
        assert_eq!(heard("192.0.2.9", &[page(8123, false)]).web, "http://192.0.2.9:8123/");
        let d = heard("192.0.2.9", &[page(80, false), page(8443, true)]);
        assert_eq!(d.web, "http://192.0.2.9/");
        assert_eq!(d.answers[1].url, "https://192.0.2.9:8443/");
    }

    #[test]
    fn only_known_values_can_change() {
        let old = Device { ip: "10.77.0.9".into(), firmware: "1.0".into(), model: "A".into(), ..Default::default() };
        let mut new = Device { ip: "10.77.0.19".into(), firmware: "1.1".into(), ..Default::default() };
        assert_eq!(new.differs(&old), ["Address was 10.77.0.9", "Firmware was 1.0"]);
        new = Device { ip: old.ip.clone(), ..Default::default() };
        assert!(new.differs(&old).is_empty());
    }
}
