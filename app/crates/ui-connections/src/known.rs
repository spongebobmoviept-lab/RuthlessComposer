//! What everybody knows about one device: Control4 (where the project looks for it, and whether it answers there), the scan of
//! this computer (where it really is, its MAC address, its web page) and OvrC (its state there). One list for System Design and
//! Connections, so both say the same about the same device, with the same buttons.
pub use crate::data::NetRow;
use crate::data::{Found, FoundReply, NetReply, key};
use area::{Call, Cx, Msg, Value, json};
use egui::{Response, Ui};
use kit::{Icon, colors, controls, when};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

/// A device as the scan of the network has it (`net/devices`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Seen { pub id: i64, pub ip: String, pub also: Vec<String>, pub mac: String, pub name: String, pub given: String, pub maker: String, pub model: String, pub kind: String, pub driver: String, pub web: String, pub mark: String, pub last_seen: i64, pub ports: BTreeMap<u16, String> }
impl Seen {
    pub fn label(&self) -> &str { [&self.given, &self.name, &self.model, &self.maker, &self.ip].into_iter().find(|s| !s.is_empty()).map_or("Device", |s| s) }
    /// It answered in the last scan. One that is gone or was not looked at says nothing about now.
    fn there(&self) -> bool { !matches!(self.mark.as_str(), "gone" | "unchecked") }
    pub fn at(&self, ip: &str) -> bool { !ip.is_empty() && (self.ip == ip || self.also.iter().any(|a| a == ip)) }
}
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Scan { devices: Vec<Seen>, scanned: i64, status: Going }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Going { running: bool }
/// An address of the project against the scan (`net/project_check`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Line { pub device_id: i64, pub binding_id: i64, /** It announces itself: the project finds it anywhere. */ pub follows: bool, pub result: String, pub now: Option<String>, pub row: Option<i64>, pub maybe: Vec<i64> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Lines { lines: Vec<Line> }
/// A device as OvrC has it (`ovrc/house`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Theirs { pub id: String, pub name: String, pub kind_name: String, pub brand: String, pub model: String, pub address: String, pub mac: String, pub update: bool, pub state: String, pub state_says: String, /** One of OvrC's own, which it can restart. Its hub only saw the others. */ #[serde(skip)] pub own: bool }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct House { devices: Vec<Theirs>, seen: Vec<Theirs>, found: Option<Home> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Home { location: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Cables { links: Vec<Cable> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Cable { device: String, on_name: String, cable: String, socket: Option<i64> }

fn plain(mac: &str) -> String { mac.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_lowercase() }
fn same_mac(a: &str, b: &str) -> bool { let a = plain(a); a.len() == 12 && a == plain(b) }

/// Kept by a page from one frame to the next.
#[derive(Default)]
pub struct Watch { scanned: i64, entries: Option<(Pair, Value)>, made: Option<Rc<Knows>> }
/// Which answers something was made of: the same ones are not gone through again.
type Pair = (Option<Arc<NetReply>>, Option<Arc<FoundReply>>);
/// Everything that was read, and what follows from it for every device.
#[derive(Default)]
pub struct Knows { rows: Option<Arc<NetReply>>, heard: Option<Arc<FoundReply>>, scan: Option<Arc<Scan>>, lines: Option<Arc<Lines>>, house: Option<Arc<House>>, ones: BTreeMap<i64, One>, loose: Vec<Loose>, running: bool }
fn is<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool { match (a, b) { (Some(a), Some(b)) => Arc::ptr_eq(a, b), (None, None) => true, _ => false } }
/// What is known about one address of one device of the project.
#[derive(Clone, Debug, Default)]
pub struct One { pub row: NetRow, /** Where it is now, as far as anybody knows. */ pub ip: String, pub line: Option<Line>, pub seen: Option<Seen>, /** Who answers at its address, when that is another one. */ pub other: Option<Seen>, pub theirs: Option<Theirs>, pub maybe: Vec<Seen> }
/// A device in the house that is not in the project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loose { pub name: String, pub ip: String, pub mac: String, pub maker: String, pub model: String, pub driver: String, pub web: String, /** What it announces itself as. */ pub kind: String, pub uuid: String, /** Who found it. */ pub from: Vec<&'static str> }

impl Watch {
    pub fn read(&mut self, cx: &Cx) -> Rc<Knows> {
        if !cx.ops.is_connected() { return Default::default() }
        let rows = cx.ops.read::<NetReply>("connections", "network", json!({})).value;
        let heard = cx.ops.read::<FoundReply>("connections", "available", json!({})).value;
        let mut now = Knows { rows, heard, ..Default::default() };
        if cx.ops.has("net") && let Some(scan) = cx.ops.read::<Scan>("net", "devices", json!({})).value {
            now.running = scan.status.running;
            if !scan.devices.is_empty() {
                if self.scanned != scan.scanned { if self.scanned != 0 { cx.ops.refresh("net/project_check") } self.scanned = scan.scanned }
                let entries = match &self.entries { Some((p, v)) if is(&p.0, &now.rows) && is(&p.1, &now.heard) => v.clone(), _ => { let v = now.entries(); self.entries = Some(((now.rows.clone(), now.heard.clone()), v.clone())); v } };
                let name = cx.ops.status()["director"]["name"].as_str().filter(|n| !n.is_empty() && *n != "Unknown").unwrap_or(&cx.shared.project).to_string();
                // It refuses the list of another house. Then nothing of that list is said here: other houses have the same addresses.
                if let Some(l) = cx.ops.read::<Lines>("net", "project_check", json!({ "project": name, "entries": entries })).value { (now.lines, now.scan) = (Some(l), Some(scan)) }
            }
        }
        if cx.ops.has("ovrc") { now.house = cx.ops.read::<House>("ovrc", "house", json!({})).value }
        if let Some(k) = &self.made && k.running == now.running && is(&k.rows, &now.rows) && is(&k.heard, &now.heard) && is(&k.scan, &now.scan) && is(&k.lines, &now.lines) && is(&k.house, &now.house) { return k.clone() }
        let k = Rc::new(now.made());
        self.made = Some(k.clone());
        k
    }
}
impl Knows {
    fn heard_at(&self, uuid: &str) -> Option<&Found> { self.heard.iter().flat_map(|h| &h.devices).find(|f| !uuid.is_empty() && f.uuid.eq_ignore_ascii_case(uuid)) }
    /// Where the project looks for it.
    fn looks(&self, r: &NetRow) -> String { if r.address_type == 1 { if r.ip.is_empty() { self.heard_at(&r.uuid).map(|f| f.address.clone()).unwrap_or_default() } else { r.ip.clone() } } else { r.address.clone() } }
    /// The addresses of the project, as the Network area takes them. Its own page asks the same, in the same words.
    fn entries(&self) -> Value {
        self.rows.iter().flat_map(|r| &r.rows).filter(|r| r.network == "ip").map(|r| json!({
            "name": match &r.room { Some(room) if !room.is_empty() => format!("{room} › {}", r.device_name), _ => r.device_name.clone() },
            "address": self.looks(r), "uuid": if r.address_type == 1 { r.uuid.as_str() } else { "" }, "model": r.model.as_deref().unwrap_or(""), "driver": r.driver.as_deref().unwrap_or(""), "device_id": r.device_id, "binding_id": r.binding_id,
        })).collect()
    }
    fn scan(&self) -> &[Seen] { self.scan.as_ref().map_or(&[], |s| &s.devices) }
    pub fn scanned(&self) -> bool { self.scan.is_some() }
    pub fn scanning(&self) -> bool { self.running }
    fn made(mut self) -> Self {
        self.ones = self.rows.iter().flat_map(|r| &r.rows).filter(|r| r.network == "ip").map(|r| (key(r.device_id, r.binding_id), self.make(r))).collect();
        self.loose = self.unused();
        self
    }
    /// Every address of a device, known by its own number or that of a part of it.
    pub fn of(&self, id: i64) -> Vec<&One> { self.ones.values().filter(|o| o.row.device_id == id || o.row.node_id == id).collect() }
    pub fn one(&self, r: &NetRow) -> Option<&One> { self.ones.get(&r.key()) }
    /// What this computer or OvrC found that no device of the project stands for, each once.
    pub fn loose(&self) -> &[Loose] { &self.loose }
    /// Who found the device at this address besides Control4.
    pub fn also(&self, ip: &str) -> bool { self.scan().iter().any(|s| s.there() && s.at(ip)) }
    /// Everything on the network that a device could be: what announces itself to Control4 and is not used, and what only the
    /// scan or OvrC found. What is of this maker, model or driver comes first, with a number above 0.
    pub fn candidates(&self, maker: &str, model: &str, driver: &str) -> Vec<(u8, Loose)> {
        let heard = self.heard.iter().flat_map(|h| &h.devices).filter(|f| f.used_by.is_none() && !f.uuid.is_empty() && !f.address.is_empty()).map(|f| {
            let seen = self.scan().iter().find(|s| s.at(&f.address));
            Loose { name: f.name().into(), ip: f.address.clone(), uuid: f.uuid.clone(), kind: f.kind.clone(), maker: f.manufacturer.clone(), model: f.model.clone(), driver: f.driver.clone(), mac: seen.map(|s| s.mac.clone()).unwrap_or_default(), web: seen.map(|s| s.web.clone()).unwrap_or_default(), from: if seen.is_some() { vec!["Control4", "Scan"] } else { vec!["Control4"] } }
        });
        let mut v: Vec<(u8, Loose)> = heard.chain(self.loose.iter().filter(|l| l.uuid.is_empty() && !l.ip.is_empty()).cloned()).map(|l| (l.fits(maker, model, driver), l)).collect();
        v.sort_by_key(|(n, l)| (std::cmp::Reverse(*n), l.name.to_lowercase()));
        v
    }
    fn make(&self, r: &NetRow) -> One {
        let line = self.lines.iter().flat_map(|l| &l.lines).find(|l| (l.device_id, l.binding_id) == (r.device_id, r.binding_id)).cloned();
        let by = |id: i64| self.scan().iter().find(|s| s.id == id).cloned();
        let hit = line.as_ref().and_then(|l| l.row).and_then(by);
        let (seen, other) = if line.as_ref().is_some_and(|l| l.result == "other") { (None, hit) } else { (hit, None) };
        let ip = line.as_ref().and_then(|l| l.now.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| self.looks(r));
        let theirs = self.house.as_ref().and_then(|h| {
            let mut all = h.devices.iter().map(|t| (t, true)).chain(h.seen.iter().map(|t| (t, false)));
            match &seen { Some(s) if !s.mac.is_empty() => all.find(|t| same_mac(&t.0.mac, &s.mac)), _ => all.find(|t| !ip.is_empty() && t.0.address == ip && other.is_none()) }.map(|(t, own)| Theirs { own, ..t.clone() })
        });
        let maybe = line.iter().flat_map(|l| &l.maybe).filter_map(|id| by(*id)).collect();
        One { row: r.clone(), ip: if ip.parse::<std::net::IpAddr>().is_ok() { ip } else { String::new() }, line, seen, other, theirs, maybe }
    }
    /// What it is plugged into, as OvrC has it: the port of a switch, the outlet of a power strip.
    pub fn plugs(&self, cx: &Cx, one: &One) -> Vec<(&'static str, String)> {
        let Some((id, home)) = one.theirs.as_ref().map(|t| &t.id).filter(|i| !i.is_empty()).zip(self.house.as_ref().and_then(|h| h.found.as_ref())).filter(|h| !h.1.location.is_empty()) else { return vec![] };
        let Some(all) = cx.ops.read::<Cables>("ovrc", "links", json!({ "location": home.location })).value else { return vec![] };
        all.links.iter().filter(|l| l.device == *id && !l.on_name.is_empty()).map(|l| {
            let power = l.cable == "power";
            (if power { "Power" } else { "Switch" }, match l.socket { Some(n) => format!("{}, {} {n}", l.on_name, if power { "outlet" } else { "port" }), None => l.on_name.clone() })
        }).collect()
    }
    fn unused(&self) -> Vec<Loose> {
        let used = |ip: &str, mac: &str| self.ones.values().any(|o| !ip.is_empty() && o.ip == ip && o.other.is_none() || !mac.is_empty() && o.seen.as_ref().is_some_and(|s| same_mac(&s.mac, mac)) || !mac.is_empty() && o.theirs.as_ref().is_some_and(|t| same_mac(&t.mac, mac)));
        let mut out: Vec<Loose> = self.scan().iter().filter(|s| s.there() && !used(&s.ip, &s.mac)).map(|s| {
            let heard = self.heard.iter().flat_map(|h| &h.devices).find(|f| s.at(&f.address));
            Loose { name: s.label().into(), ip: s.ip.clone(), mac: s.mac.clone(), maker: s.maker.clone(), model: s.model.clone(), driver: if s.driver.is_empty() { heard.map(|f| f.driver.clone()).unwrap_or_default() } else { s.driver.clone() }, web: s.web.clone(), kind: heard.map(|f| f.kind.clone()).unwrap_or_default(), uuid: heard.map(|f| f.uuid.clone()).unwrap_or_default(), from: vec!["Scan"] }
        }).collect();
        for t in self.house.iter().flat_map(|h| h.devices.iter().chain(&h.seen)).filter(|t| !(t.address.is_empty() && t.mac.is_empty()) && !used(&t.address, &t.mac)) {
            match out.iter_mut().find(|l| same_mac(&l.mac, &t.mac) || (l.mac.is_empty() || t.mac.is_empty()) && !t.address.is_empty() && l.ip == t.address) {
                Some(l) => { l.from.push("OvrC"); if l.maker.is_empty() { l.maker = t.brand.clone() } if l.model.is_empty() { l.model = t.model.clone() } }
                None => out.push(Loose { name: [&t.name, &t.model, &t.address, &t.mac].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_default(), ip: t.address.clone(), mac: t.mac.clone(), maker: t.brand.clone(), model: t.model.clone(), from: vec!["OvrC"], ..Default::default() }),
            }
        }
        out
    }
}
impl Loose {
    pub fn key(&self) -> i64 { kit::tree::key(&("loose", &self.mac, &self.ip)) }
    /// For a device of the project that looks for this maker or model. Higher is better.
    pub fn fits(&self, maker: &str, model: &str, driver: &str) -> u8 {
        let has = |a: &str, b: &str| { let (a, b) = (a.to_lowercase(), b.to_lowercase()); !a.trim().is_empty() && !b.trim().is_empty() && (a.contains(b.trim()) || b.contains(a.trim())) };
        if !driver.is_empty() && self.driver.eq_ignore_ascii_case(driver) { 3 } else if has(&self.model, model) { 2 } else if has(&self.maker, maker) { 1 } else { 0 }
    }
}
/// How bad it is: nothing to do, worth a look, not reachable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone { Good, Look, Bad }
impl One {
    /// It stands elsewhere now, and the project does not follow by itself.
    pub fn moved(&self) -> Option<&Seen> { self.seen.as_ref().filter(|s| self.line.as_ref().is_some_and(|l| l.result == "moved" && !l.follows) && !s.ip.is_empty()) }
    /// What the three together say, in one sentence. Nothing when the scan and OvrC have nothing to add.
    pub fn says(&self) -> Option<(Tone, String)> {
        let lost = self.row.online == Some(false);
        let ago = |s: &Seen| if s.last_seen > 0 { format!(" (seen {})", when::ms(s.last_seen).ago()) } else { String::new() };
        if let Some(s) = self.moved() { return Some((Tone::Bad, format!("It moved: it answers at {} now, and the project looks for it at {}.", s.ip, self.row.shown()))) }
        if let Some(o) = &self.other { return Some((Tone::Bad, format!("Another device answers at {}: {}.", self.row.shown(), o.label()))) }
        // Which part of it: the device can answer while the port that Control4 needs is closed.
        if let (true, Some(p), Some(s)) = (lost, self.port_shut(), &self.seen) { return Some((Tone::Bad, format!("The device answers at {}{}, but the scan did not find port {p} open, and that is the one Control4 uses.", s.ip, ago(s)))) }
        if let Some(s) = self.seen.as_ref().filter(|s| s.there()) { return lost.then(|| (Tone::Look, format!("Control4 lost it, but it answers on the network at {}{}.", s.ip, ago(s)))) }
        if let Some(t) = self.theirs.as_ref().filter(|t| lost && t.state == "online") { return Some((Tone::Look, format!("Control4 lost it, but OvrC says that it is online{}.", if t.address.is_empty() { String::new() } else { format!(" at {}", t.address) }))) }
        if lost && self.line.as_ref().is_some_and(|l| l.result == "missing") { return Some((Tone::Bad, "This computer did not find it on the network either. Is it plugged in?".into())) }
        None
    }
    /// The same in a word or two, for a list. Nothing when what Control4 says is all there is to say.
    pub fn word(&self) -> &'static str {
        let lost = self.row.online == Some(false);
        if self.moved().is_some() { "Moved" } else if self.other.is_some() { "Another device" } else if lost && self.port_shut().is_some() { "Port not open" } else if lost && (self.seen.as_ref().is_some_and(Seen::there) || self.theirs.as_ref().is_some_and(|t| t.state == "online")) { "Lost, but it answers" } else { "" }
    }
    /// The port that Control4 uses, when the device answers and that port does not.
    pub fn port_shut(&self) -> Option<u16> { let s = self.seen.as_ref().filter(|s| s.there() && !s.ports.is_empty())?; self.row.port.and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0 && !s.ports.contains_key(p)) }
    /// The call that gives the project this found device: by the name it announces, which follows it to any address, else by its address.
    pub fn give(&self, to: &Seen, knows: &Knows) -> Call { give(&self.row, &to.ip, knows) }
}
pub fn give(r: &NetRow, ip: &str, knows: &Knows) -> Call {
    let heard = knows.heard.iter().flat_map(|h| &h.devices).find(|f| !f.uuid.is_empty() && f.address == ip);
    match heard.filter(|f| r.address_type == 1 && r.sort().is_empty() || f.fits(r)) {
        Some(f) => Call::new("connections", "network_set", json!({ "device": r.device_id, "binding": r.binding_id, "address": f.uuid, "type": 1, "search_type": f.kind })),
        None => Call::new("connections", "network_set", json!({ "device": r.device_id, "binding": r.binding_id, "address": ip, "type": 2, "search_type": r.ssdp_type })),
    }
}
/// What a found device is called on a button: its address and its name.
impl Loose {
    pub fn said(&self) -> String { if self.name == self.ip || self.ip.is_empty() { self.name.clone() } else { format!("{}  {}", self.ip, self.name) } }
    pub fn about(&self) -> String { [format!("{} {}", self.maker, self.model).trim().to_string(), format!("found by {}", self.from.join(" and "))].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ") }
}
/// Buttons with the devices it could be, best first. Those that nothing speaks for are only counted. Nothing found: a way to look.
pub fn offer(ui: &mut Ui, knows: &Knows, all: &[(u8, Loose)], on: bool) -> (Option<Loose>, Option<Do>) {
    let (mut pick, mut go) = (None, None);
    let good: Vec<&Loose> = all.iter().filter(|c| c.0 > 0).take(5).map(|c| &c.1).collect();
    for l in &good { ui.horizontal(|ui| {
        if controls::button_with(ui, Icon::Target, &l.said(), controls::Tone::Normal, on, "One moment...").clicked() { pick = Some((*l).clone()) }
        controls::hint(ui, &l.about());
    }); }
    ui.horizontal_wrapped(|ui| {
        if good.is_empty() { controls::hint(ui, if knows.scanning() { "The scan is running. What it finds stands here." } else if knows.scanned() { "Nothing on the network looks like this device." } else { "This computer has not looked for it on the network yet." }); }
        if all.len() > good.len() { controls::hint(ui, &format!("{} other devices were found.", all.len() - good.len())); }
        if good.is_empty() && !knows.scanning() && controls::button(ui, Icon::Search, "Scan the network").clicked() { go = Some(Do::Scan) }
    });
    (pick, go)
}
/// A device was just given an address: whether it answers there. Kept by a page; `look` says so once.
pub struct Expect { device: i64, binding: i64, /** Address or unique id, as it was sent. */ to: String, until: f64, asked: f64, reads: u8 }
/// How long a device has to answer at its new address, in seconds, and how often that is looked at.
const ANSWERS: (f64, f64) = (15.0, 2.5);
impl Expect {
    /// `args`: what `connections/network_set` was asked.
    pub fn new(args: &Value, cx: &Cx) -> Option<Expect> {
        let now = cx.ctx.input(|i| i.time);
        Some(Expect { device: args["device"].as_i64()?, binding: args["binding"].as_i64()?, to: args["address"].as_str()?.to_string(), until: now + ANSWERS.0, asked: now, reads: 0 })
    }
    /// True when there is nothing more to wait for.
    pub fn look(&mut self, cx: &Cx, knows: &Knows) -> bool {
        let now = cx.ctx.input(|i| i.time);
        let answer = cx.ops.read::<NetReply>("connections", "network", json!({}));
        let row = answer.value.as_ref().and_then(|v| v.rows.iter().find(|r| r.network == "ip" && (r.device_id, r.binding_id) == (self.device, self.binding)))
            .filter(|r| [&r.address, &r.addr, &r.ip, &r.uuid].iter().any(|a| a.eq_ignore_ascii_case(&self.to)));
        // The state in the first answer may still be that of the old address.
        if let Some(r) = row.filter(|r| r.online == Some(true) && self.reads > 0 && !answer.busy) { cx.ok(format!("{} answers at {}.", r.device_name, r.shown())); return true }
        if now >= self.until {
            // Taken back, or given another one since: nothing to say about this one.
            if let Some(r) = row { kit::toast::warn(cx.ctx, format!("Control4 gets no answer from {} at {} yet. {}", r.device_name, r.shown(), if knows.also(r.shown()) { "The scan found a device there: it may need a moment, or it is another device." } else { "Is it switched on, and is the address right?" })) }
            return true
        }
        if now - self.asked >= ANSWERS.1 { self.asked = now; self.reads += 1; cx.ops.refresh("connections/network") }
        cx.ctx.request_repaint_after(std::time::Duration::from_millis(500));
        false
    }
}
/// The router of the network an address is in (`net/networks`).
pub fn router_of(nets: &Value, ip: &str) -> Option<String> {
    let ip: std::net::Ipv4Addr = ip.parse().ok()?;
    nets["networks"].as_array()?.iter().find(|n| within(ip, n["ip"].as_str().unwrap_or(""), n["prefix"].as_u64().unwrap_or(0)))?["gateway"].as_str().map(str::to_string)
}
/// Whether an address is in a network.
pub fn within(ip: std::net::Ipv4Addr, net: &str, prefix: u64) -> bool {
    let (Ok(net), Some(shift)) = (net.parse::<std::net::Ipv4Addr>(), 32u32.checked_sub(prefix as u32).filter(|s| *s < 32)) else { return false };
    u32::from(ip) >> shift == u32::from(net) >> shift
}
/// What a button beside a device asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Do { Ping(String), Terminal(String, String), Network(String), /** Its number in OvrC. */ Restart(String), OvrC, Scan }
/// The small button that opens the web page of a device, with one click. Its address stands in the tip.
pub fn web(ui: &mut Ui, name: &str, url: &str) -> Option<Response> {
    if !url.starts_with("http") { return None }
    let r = controls::named(controls::icon_button(ui, Icon::Jump, url), &format!("Web page of {name}"));
    if r.clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(url)) }
    Some(r)
}
/// The same row of buttons wherever a device stands.
pub fn tools(ui: &mut Ui, one: &One, look: bool) -> Option<Do> {
    let mut hit = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if let Some(s) = &one.seen { web(ui, &one.row.device_name, &s.web); }
        let ip = &one.ip;
        let why = if ip.is_empty() { "Its IP address is not known" } else { "" };
        for (icon, text, tip, to) in [(Icon::Online, "Ping", "Pings it until you stop, on the page Network", Do::Ping(ip.clone())), (Icon::Serial, "Terminal", "Opens a terminal on it, on the page Network", Do::Terminal(ip.clone(), one.row.model.clone().unwrap_or_default())), (Icon::Network, "Show in Network", "What the scan of this computer knows about it", Do::Network(ip.clone()))] {
            if controls::button_with(ui, icon, text, controls::Tone::Quiet, why.is_empty(), why).on_hover_text(tip).clicked() { hit = Some(to) }
        }
        if let Some(t) = one.theirs.as_ref().filter(|t| t.own && !t.id.is_empty()) {
            if controls::button_with(ui, Icon::Restart, "Restart...", controls::Tone::Quiet, !look, "This system is marked look only").on_hover_text("Restarts it through OvrC, which asks first").clicked() { hit = Some(Do::Restart(t.id.clone())) }
        }
    });
    hit
}
/// Goes where the button leads. A change is handed back: the page that has the undo list and the messages does it.
pub fn follow(cx: &mut Cx, go: Do) -> Option<Call> {
    let mut net = |what: &'static str, data: Value| { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what, data }) };
    match go {
        Do::Ping(a) => net("ping", json!({ "address": a })),
        Do::Terminal(a, m) => net("terminal", json!({ "address": a, "model": m })),
        Do::Network(a) => net("device", json!({ "address": a })),
        Do::OvrC => cx.publish(Msg::Show("ovrc")),
        Do::Restart(id) => return Some(Call::new("ovrc", "restart", json!({ "device": id }))),
        Do::Scan => return Some(Call::new("net", "scan_start", json!({}))),
    }
    None
}
/// What OvrC says about it, with its colour.
pub fn ovrc(t: &Theirs) -> (Icon, String, egui::Color32) {
    let c = colors();
    let word = if t.state_says.is_empty() { match t.state.as_str() { "online" => "Online", "limited" => "Limited", "offline" => "Offline", _ => "Not checked" }.to_string() } else { t.state_says.clone() };
    let (icon, ink) = match t.state.as_str() { "online" => (Icon::Online, c.ok), "offline" => (Icon::Offline, c.danger), "limited" => (Icon::Warning, c.warn), _ => (Icon::Pending, c.muted) };
    (icon, format!("OvrC: {word}{}", if t.update { ", an update is there" } else { "" }), ink)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(online: Option<bool>, port: Option<i64>) -> NetRow { NetRow { device_id: 20, binding_id: 6001, device_name: "Amplifier".into(), network: "ip".into(), address_type: 2, address: "192.0.2.21".into(), identified: true, online, port, ..Default::default() } }
    fn knows(r: NetRow, line: Value, scan: Value, theirs: Value) -> Knows {
        Knows { rows: Some(Arc::new(NetReply { rows: vec![r] })), scan: Some(Arc::new(serde_json::from_value(json!({ "devices": scan })).unwrap())), lines: Some(Arc::new(serde_json::from_value(json!({ "lines": [line] })).unwrap())), house: Some(Arc::new(serde_json::from_value(json!({ "devices": theirs })).unwrap())), ..Default::default() }.made()
    }
    fn says(k: &Knows) -> String { k.of(20)[0].says().map(|s| s.1).unwrap_or_default() }
    #[test]
    fn the_three_together_say_what_is_wrong() {
        let line = |result: &str, now: Value| json!({ "device_id": 20, "binding_id": 6001, "result": result, "now": now, "row": 1 });
        let seen = |ip: &str, ports: Value| json!([{ "id": 1, "ip": ip, "mac": "00:11:22:33:44:55", "name": "amp", "ports": ports }]);
        let k = knows(row(Some(false), None), line("same", json!("192.0.2.21")), seen("192.0.2.21", json!({})), json!([]));
        assert_eq!(says(&k), "Control4 lost it, but it answers on the network at 192.0.2.21.");
        let k = knows(row(Some(false), Some(52000)), line("same", json!("192.0.2.21")), seen("192.0.2.21", json!({ "80": "http" })), json!([]));
        assert!(says(&k).contains("did not find port 52000 open"));
        let k = knows(row(Some(false), None), line("moved", json!("192.0.2.77")), seen("192.0.2.77", json!({})), json!([]));
        assert!(says(&k).starts_with("It moved: it answers at 192.0.2.77"));
        let one = k.of(20)[0];
        assert_eq!(one.give(one.moved().unwrap(), &k).args, json!({ "device": 20, "binding": 6001, "address": "192.0.2.77", "type": 2, "search_type": "" }));
        let k = knows(row(Some(false), None), line("other", Value::Null), seen("192.0.2.21", json!({})), json!([{ "id": "a", "address": "192.0.2.21", "state": "online" }]));
        assert_eq!(says(&k), "Another device answers at 192.0.2.21: amp.");
        assert!(k.of(20)[0].theirs.is_none(), "what OvrC has at that address is that other device");
        assert_eq!(says(&knows(row(Some(true), None), line("same", json!("192.0.2.21")), seen("192.0.2.21", json!({})), json!([]))), "", "all is well: nothing to say");
    }
    #[test]
    fn ovrc_is_matched_by_the_mac_address() {
        let k = knows(row(Some(false), None), json!({ "device_id": 20, "binding_id": 6001, "result": "same", "row": 1 }), json!([{ "id": 1, "ip": "192.0.2.21", "mac": "00:11:22:33:44:55" }, { "id": 2, "ip": "192.0.2.50", "mac": "00:11:22:33:44:66", "maker": "Example" }]), json!([{ "id": "wrong", "address": "192.0.2.21", "mac": "AA1122334455" }, { "id": "right", "address": "192.0.2.9", "mac": "001122334455" }, { "id": "free", "address": "192.0.2.50", "mac": "001122334466", "model": "X-1" }]));
        assert_eq!(k.of(20)[0].theirs.as_ref().unwrap().id, "right");
        // What nobody in the project stands for, once, with who found it.
        let l = k.loose();
        assert_eq!(l.iter().map(|l| (l.ip.as_str(), l.from.clone(), l.model.as_str())).collect::<Vec<_>>(), [("192.0.2.50", vec!["Scan", "OvrC"], "X-1")]);
    }
}
