//! The device list as the screens know it: read once, then kept up to date by the events.
use area::{Cx, Job, LiveEvent, Value, json};
use kit::Icon;
use serde::Deserialize;
use std::collections::BTreeMap;

pub use c4_area_net::Device;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Source { pub key: String, pub label: String, pub state: String, pub found: usize, pub note: String }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Status { pub running: bool, pub stopped: bool, pub ranges: String, pub mode: String, pub started: i64, pub ended: i64, pub done: usize, pub total: usize, pub sources: Vec<Source>, /** What cannot be seen from here, and why. */ pub notes: Vec<String> }
/// How it goes with the ports of one device.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Check { pub address: String, pub running: bool, pub stopped: bool, pub done: usize, pub total: usize, pub open: Vec<u16>, pub note: String }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Answer { seq: u64, job: String, ranges: String, scanned: i64, status: Status, devices: Vec<Device>, list: usize, list_from: String, check: Check }

#[derive(Default)]
pub struct List {
    pub rows: Vec<Device>,
    pub job: String,
    pub ranges: String,
    pub scanned: i64,
    pub status: Status,
    pub check: Check,
    /// Lines of the kept list of addresses, and where it came from.
    pub compare_with: (usize, String),
    pub loaded: bool,
    /// Counts up with every change, so that pages can redo costly work only then.
    pub version: u64,
    pub error: Option<String>,
    /// What OvrC has of this house.
    pub known: crate::known::Known,
    /// What UniFi has of it.
    pub unifi: crate::unifi::Unifi,
    seq: u64,
    reading: Option<Job>,
    again: bool,
}
impl List {
    pub fn reload(&mut self) { self.again = true }
    /// Call it in every frame.
    pub fn poll(&mut self, cx: &mut Cx) {
        self.known.poll(cx);
        self.unifi.poll(cx, &self.job, self.scanned);
        if let Some(r) = self.reading.as_mut().and_then(|j| j.take()) {
            self.reading = None;
            match r { Ok(v) => self.take(&v), Err(e) => self.error = Some(e.message) }
        }
        if self.again && self.reading.is_none() { self.again = false; self.reading = Some(cx.run("net", "devices", json!({}))) }
    }
    pub fn take(&mut self, v: &Value) {
        let Ok(a) = serde_json::from_value::<Answer>(v.clone()) else { return };
        (self.seq, self.job, self.ranges, self.scanned, self.status, self.rows) = (a.seq, a.job, a.ranges, a.scanned, a.status, a.devices);
        (self.compare_with, self.loaded, self.error, self.check) = ((a.list, a.list_from), true, None, a.check);
        self.version += 1;
    }
    pub fn event(&mut self, e: &LiveEvent) {
        #[derive(Deserialize)]
        struct Change { seq: u64, changed: Vec<Device>, removed: Vec<i64>, status: Status }
        let Ok(c) = serde_json::from_value::<Change>(e.data.clone()) else { return };
        // One was missed: read everything again.
        if !self.loaded || c.seq != self.seq + 1 { if c.seq > self.seq { self.again = true } return }
        self.seq = c.seq;
        self.rows.retain(|d| !c.removed.contains(&d.id));
        for d in c.changed { match self.rows.iter_mut().find(|r| r.id == d.id) { Some(r) => *r = d, None => self.rows.push(d) } }
        self.rows.sort_by_cached_key(|d| address_order(&d.ip));
        if self.status.running && !c.status.running { self.scanned = c.status.ended; self.ranges = c.status.ranges.clone() }
        self.status = c.status;
        self.version += 1;
    }
    pub fn checked(&mut self, v: &Value) { if let Ok(c) = serde_json::from_value(v.clone()) { self.check = c } }
    /// What the last scan could not look at, each reason once.
    pub fn unsure(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.status.notes.iter().map(String::as_str).collect();
        if !self.status.stopped { for s in self.status.sources.iter().filter(|s| !s.note.is_empty()) { if !out.contains(&s.note.as_str()) { out.push(&s.note) } } }
        out
    }
    pub fn get(&self, id: i64) -> Option<&Device> { self.rows.iter().find(|d| d.id == id) }
    pub fn at(&self, address: &str) -> Option<&Device> { self.rows.iter().find(|d| d.ip == address) }
    pub fn here(&self) -> impl Iterator<Item = &Device> { self.rows.iter().filter(|d| !matches!(d.mark.as_str(), "gone")) }
    /// What a device at this address is called, or the address.
    pub fn label(&self, address: &str) -> String { self.at(address).map_or(address.to_string(), |d| d.label()) }
    /// Kinds that are in the list, with how many of each.
    pub fn kinds(&self) -> Vec<(String, usize)> {
        let mut m: BTreeMap<&str, usize> = BTreeMap::new();
        for d in &self.rows { *m.entry(&d.kind).or_default() += 1 }
        let mut v: Vec<(String, usize)> = m.into_iter().map(|(k, n)| (k.to_string(), n)).collect();
        v.sort_by_key(|(k, n)| (k.is_empty(), std::cmp::Reverse(*n), k.clone()));
        v
    }
}
pub fn address_order(ip: &str) -> u32 { ip.parse::<std::net::Ipv4Addr>().map(u32::from).unwrap_or(u32::MAX) }

/// Every kind a device of the list can be. Name and icon are the ones of the whole program.
pub const KINDS: &[&str] = &["controller", "touchscreen", "camera", "recorder", "doorstation", "router", "switch", "access-point", "outlet", "tv", "media-player", "receiver", "amplifier", "speaker", "light", "thermostat", "lock", "computer", "storage", "printer", "phone", "telephone"];
fn kind(k: &str) -> Option<&'static kit::Kind> { kit::Kind::named(match k { "switch" => "network-switch", k => k }) }
pub fn kind_name(k: &str) -> &'static str { match k { "telephone" => "Telephone", k => kind(k).map_or("Not known", |k| k.name) } }
pub fn kind_icon(k: &str) -> Icon { match k { "telephone" => Icon::Phone, k => kind(k).map_or(Icon::Device, |k| k.icon) } }

/// The same without parts of a millisecond, for what is never that exact.
pub fn whole(ms: f64) -> String { if ms < 1.0 { "<1 ms".into() } else { format!("{ms:.0} ms") } }
/// When it was, the way the whole program says it: "just now", "5 min ago", "yesterday 2:05 PM".
pub fn ago(ms: i64) -> String { kit::when::ms(ms).ago() }
/// An answer time: "0.4 ms", "12 ms". A cable can be faster than the clock shows; that is not 0.
pub fn millis(ms: f32) -> String { match ms { ..0.05 => "<0.1 ms".into(), 0.05..10.0 => format!("{ms:.1} ms"), _ => format!("{ms:.0} ms") } }
/// "Roku Ultra" by Roku is not a "Roku Roku Ultra".
pub fn maker_model(maker: &str, model: &str) -> String {
    match (maker, model) { ("", "") => "Maker not known".into(), (a, "") => a.into(), ("", b) => b.into(), (a, b) if b.to_lowercase().starts_with(&a.to_lowercase()) => b.into(), (a, b) => format!("{a} {b}") }
}
/// The time of day with its seconds.
pub fn clock(ms: i64) -> String { kit::when::ms(ms).exact() }
