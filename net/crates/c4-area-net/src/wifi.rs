//! Wi-Fi around this computer: networks, channels, strength over time, and how much of it falls
//! on each Zigbee channel. This computer hears Wi-Fi only; Zigbee itself it cannot hear.
//!
//! Every system has its own program for it: `nmcli` and `iw` on Linux, `netsh` on Windows,
//! `system_profiler` on a Mac. An ordinary user may use all of them.
use crate::device::now;
use crate::engine::Engine;
use crate::vendor;
use c4_ctx::{AreaResult, Value, json};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

/// How long a network that is not heard any more stays in the list.
const KEEP: i64 = 20 * 60_000;
/// Heard this long ago still counts as there: a look can miss a network that is fine.
const THERE: i64 = 60_000;

/// One radio of an access point, as this computer hears it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Radio {
    /// The MAC address of the radio, or name and channel where the system hides it.
    pub id: String,
    pub bssid: String,
    /// Empty: it hides its name.
    pub ssid: String,
    /// "2.4", "5", "6"
    pub band: &'static str,
    pub channel: u32,
    pub mhz: u32,
    /// How wide, and where the middle is, in MHz.
    pub width: u32,
    pub middle: u32,
    pub dbm: i32,
    pub security: String,
    /// "Wi-Fi 6"
    pub standard: String,
    /// How busy the channel is, in percent, as the access point says.
    pub load: Option<u32>,
    pub devices: Option<u32>,
    pub joined: bool,
    /// Heard this many milliseconds before now.
    #[serde(skip)]
    pub age: i64,
}

struct Kept {
    radio: Radio,
    last: i64,
    past: VecDeque<(i64, i32)>,
}
#[derive(Default)]
struct Heard {
    adapter: String,
    at: i64,
    radios: BTreeMap<String, Kept>,
}
#[derive(Default)]
pub struct Wifi {
    heard: Mutex<Heard>,
    /// One look at a time: the radio leaves its own network for a moment each time.
    turn: tokio::sync::Mutex<()>,
}

/// What one look brought.
#[derive(Default)]
pub(crate) struct Look {
    pub(crate) radios: Vec<Radio>,
    /// The numbers are measured, not worked out from a percentage.
    pub(crate) exact: bool,
    pub(crate) note: &'static str,
}

/// Look around and give everything that is known. `trace`: the radio whose strength over time is wanted.
pub async fn look(e: &Engine, adapter: Option<&str>, again: bool, trace: Option<&str>) -> AreaResult<Value> {
    let _turn = e.wifi.turn.lock().await;
    let adapters = crate::sys::wifi_adapters().await;
    let adapter = adapter.filter(|a| adapters.iter().any(|x| x == a)).or(adapters.first().map(String::as_str)).unwrap_or("").to_string();
    let l = if adapter.is_empty() { Look { note: "No Wi-Fi radio was found in this computer, so what is in the air here is not known.", ..Default::default() } } else { crate::sys::wifi_scan(&adapter, again).await };
    let t = now();
    let mut h = e.wifi.heard.lock().unwrap();
    if h.adapter != adapter {
        *h = Heard { adapter: adapter.clone(), ..Default::default() };
    }
    h.at = t;
    for r in l.radios {
        let k = h.radios.entry(r.id.clone()).or_insert_with(|| Kept { radio: r.clone(), last: 0, past: VecDeque::new() });
        let heard = t - r.age;
        // The same moment again, out of the memory of the system.
        if heard > k.last + 400 {
            k.past.push_back((heard, r.dbm));
            if k.past.len() > 2000 {
                k.past.pop_front();
            }
            k.last = heard;
        }
        k.radio = r;
    }
    h.radios.retain(|_, k| t - k.last < KEEP);
    let mut all: Vec<Value> = h
        .radios
        .values()
        .map(|k| {
            let mut v = json!(k.radio);
            v["seen"] = json!(k.last);
            v["there"] = json!(t - k.last < THERE);
            v["maker"] = json!(vendor::maker(&k.radio.bssid).unwrap_or_default());
            v
        })
        .collect();
    all.sort_by_key(|v| (v["there"] != true, -v["dbm"].as_i64().unwrap_or(0)));
    let there: Vec<&Radio> = h.radios.values().filter(|k| t - k.last < THERE).map(|k| &k.radio).collect();
    let zigbee = if there.is_empty() { vec![] } else { zigbee(&there) };
    let past = trace.and_then(|id| h.radios.get(id)).map(|k| k.past.iter().map(|(t, d)| json!([t, d])).collect::<Vec<_>>());
    Ok(json!({ "adapters": adapters, "adapter": adapter, "at": t, "exact": l.exact, "note": l.note, "networks": all, "cleanest": cleanest(&zigbee), "zigbee": zigbee, "past": past }))
}

// -------------------------------------------------------------------- Zigbee

/// One Zigbee channel and the Wi-Fi that falls into it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Zigbee {
    pub channel: u32,
    pub mhz: u32,
    /// All of it together, in the 2 MHz that Zigbee listens to. `None`: no Wi-Fi reaches it.
    pub dbm: Option<f32>,
    /// "clear", "some", "busy"
    pub level: &'static str,
    /// Who it is, the loudest first.
    pub by: Vec<String>,
}

/// How much weaker a Wi-Fi signal is `off` MHz from its middle: the limits every radio must keep
/// (the spectral mask of 802.11).
fn weaker(width: u32, off: f32) -> Option<f32> {
    let steps: &[(f32, f32)] = if width > 20 { &[(0.0, 0.0), (19.0, 0.0), (21.0, 20.0), (40.0, 28.0), (60.0, 40.0)] } else { &[(0.0, 0.0), (9.0, 0.0), (11.0, 20.0), (20.0, 28.0), (30.0, 40.0)] };
    let i = steps.iter().position(|s| s.0 >= off)?;
    if i == 0 {
        return Some(0.0);
    }
    let ((a, x), (b, y)) = (steps[i - 1], steps[i]);
    Some(x + (off - a) / (b - a) * (y - x))
}

/// The 16 Zigbee channels, each with the Wi-Fi power in it.
pub fn zigbee(radios: &[&Radio]) -> Vec<Zigbee> {
    (11..=26)
        .map(|channel| {
            let mhz = 2405 + 5 * (channel - 11);
            let mut by: Vec<(f32, String)> = radios
                .iter()
                .filter(|r| r.band == "2.4")
                .filter_map(|r| {
                    let off = r.middle.abs_diff(mhz) as f32;
                    // Zigbee hears 2 MHz of it.
                    let part = 10.0 * (r.width.max(20) as f32 / 2.0).log10();
                    Some((r.dbm as f32 - part - weaker(r.width, (off - 1.0).max(0.0))?, format!("{} (channel {})", if r.ssid.is_empty() { "A hidden network" } else { &r.ssid }, r.channel)))
                })
                // Below this it is lost in the noise that is always there.
                .filter(|(d, _)| *d > -100.0)
                .collect();
            by.sort_by(|a, b| b.0.total_cmp(&a.0));
            let dbm = (!by.is_empty()).then(|| 10.0 * by.iter().map(|(d, _)| 10f32.powf(d / 10.0)).sum::<f32>().log10());
            // Zigbee waits while it hears more than about -75 dBm.
            let level = match dbm {
                Some(d) if d > -75.0 => "busy",
                Some(d) if d > -90.0 => "some",
                _ => "clear",
            };
            Zigbee { channel, mhz, dbm, level, by: by.into_iter().filter(|(d, _)| *d > -92.0).map(|(_, n)| n).take(4).collect() }
        })
        .collect()
}

/// The best channels, best first. Steps of 4 dB count as the same, and then the maker decides:
/// Control4 names 15, 20 and 25, and does not use 26.
pub fn cleanest(all: &[Zigbee]) -> Vec<u32> {
    let mut v: Vec<&Zigbee> = all.iter().filter(|z| z.channel <= 25).collect();
    let taste = |c: u32| [25, 20, 15].iter().position(|x| *x == c).unwrap_or(9);
    v.sort_by_key(|z| (z.dbm.map_or(-25, |d| (d.max(-100.0) / 4.0).round() as i32), taste(z.channel), z.channel));
    v.iter().take(3).map(|z| z.channel).collect()
}

// The per-OS Wi-Fi read (which tool, which parser) lives in the `sys` seam
// (sys/{linux,macos,windows}.rs); `look` above calls `sys::wifi_adapters` / `sys::wifi_scan`. The
// parsers themselves stay here, shared and compiled on every platform.

// -------------------------------------------------------------------- reading what they print

fn channel_of(mhz: u32) -> (&'static str, u32) {
    match mhz {
        2484 => ("2.4", 14),
        2400..2484 => ("2.4", (mhz - 2407) / 5),
        5000..5925 => ("5", (mhz - 5000) / 5),
        5935 => ("6", 2),
        5950.. => ("6", (mhz - 5950) / 5),
        _ => ("", 0),
    }
}
fn mhz_of(band: &str, channel: u32) -> u32 {
    match (band, channel) {
        ("2.4", 14) => 2484,
        ("2.4", _) => 2407 + 5 * channel,
        ("5", _) => 5000 + 5 * channel,
        _ => 5950 + 5 * channel,
    }
}
/// The middle of a channel when only its first part and its width are known.
fn middle(band: &str, channel: u32, width: u32) -> u32 {
    let n = (width / 20).max(1);
    if n == 1 {
        return mhz_of(band, channel);
    }
    let first = match band {
        // Up for the lower half, down for the upper half: the usual case.
        "2.4" => return if channel < 7 { mhz_of(band, channel) + 10 } else { mhz_of(band, channel) - 10 },
        "5" if channel >= 149 => 149,
        "5" => 36,
        _ => 1,
    };
    if channel < first {
        return mhz_of(band, channel);
    }
    let block = (channel - first) / 4 / n;
    mhz_of(band, first + 4 * n * block + 2 * (n - 1))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read_iw_dev(t: &str) -> Vec<String> {
    t.lines().filter_map(|l| l.trim().strip_prefix("Interface ").map(|n| n.trim().to_string())).collect()
}

/// `iw dev X scan dump`: a line for each radio, what it says about itself below, more tabs for
/// what belongs together.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read_iw(t: &str) -> Vec<Radio> {
    let mut out: Vec<Radio> = vec![];
    let mut part = String::new();
    let (mut private, mut wpa, mut suites) = (false, false, String::new());
    let mut segments = (0, 0);
    let finish = |r: Option<&mut Radio>, private: bool, wpa: bool, suites: &str| {
        let Some(r) = r else { return };
        (r.band, r.channel) = channel_of(r.mhz);
        if r.width == 0 {
            r.width = 20;
        }
        if r.middle == 0 {
            r.middle = r.mhz;
        }
        r.security = security(suites, wpa, private);
    };
    let number = |v: &str| v.trim().split(|c: char| !c.is_ascii_digit()).next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
    for l in t.lines() {
        if let Some(mac) = l.strip_prefix("BSS ").and_then(|r| vendor::tidy_mac(r.get(..17)?)) {
            finish(out.last_mut(), private, wpa, &suites);
            (private, wpa, suites, segments) = (false, false, String::new(), (0, 0));
            out.push(Radio { id: mac.clone(), bssid: mac, joined: l.contains("associated"), dbm: -100, ..Default::default() });
            continue;
        }
        let Some(r) = out.last_mut() else { continue };
        let deep = l.len() - l.trim_start_matches('\t').len();
        let s = l.trim();
        if deep == 1 {
            part = s.split(':').next().unwrap_or("").to_ascii_lowercase();
            let level = |n: &str| ["", "Wi-Fi 4", "Wi-Fi 5", "Wi-Fi 6", "Wi-Fi 7"].iter().position(|x| *x == n).unwrap_or(0);
            let new = match part.as_str() {
                "ht capabilities" => "Wi-Fi 4",
                "vht capabilities" => "Wi-Fi 5",
                "he capabilities" => "Wi-Fi 6",
                "eht capabilities" => "Wi-Fi 7",
                _ => "",
            };
            if level(new) > level(&r.standard) {
                r.standard = new.into();
            }
            wpa |= part == "wpa";
        }
        let Some((k, v)) = s.rsplit_once("* ").map_or(s, |(_, x)| x).split_once(':') else { continue };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        match (part.as_str(), k.as_str()) {
            ("freq", _) => r.mhz = v.parse::<f32>().unwrap_or(0.0) as u32,
            ("signal", _) => r.dbm = v.split_whitespace().next().and_then(|n| n.parse::<f32>().ok()).unwrap_or(-100.0) as i32,
            ("last seen", _) if v.ends_with("ms ago") => r.age = number(v) as i64,
            ("ssid", _) if r.ssid.is_empty() => r.ssid = plain_ssid(v),
            ("capability", _) => private = v.contains("Privacy"),
            ("rsn", "authentication suites") => suites = v.into(),
            ("bss load", "station count") => r.devices = Some(number(v)),
            ("bss load", "channel utilisation" | "channel utilization") => r.load = Some((number(v) * 100 + 127) / 255),
            ("ht operation", "secondary channel offset") => match v {
                "above" => (r.width, r.middle) = (40, r.mhz + 10),
                "below" => (r.width, r.middle) = (40, r.mhz.saturating_sub(10)),
                _ => {}
            },
            ("vht operation", "channel width") if number(v) > 0 => r.width = 80,
            ("vht operation", "center freq segment 1") if r.width == 80 => (segments.0, r.middle) = (number(v), 5000 + 5 * number(v)),
            // Next to each other they are one channel of 160 MHz, and the second number is its middle.
            ("vht operation", "center freq segment 2") if r.width == 80 && number(v).abs_diff(segments.0) == 8 => (r.width, r.middle) = (160, 5000 + 5 * number(v)),
            ("he operation" | "eht operation", "channel width") => {
                let w = v.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<u32>().ok()).max().unwrap_or(0);
                if w >= 20 {
                    r.width = w;
                }
            }
            ("he operation" | "eht operation", "center frequency segment 0") if number(v) > 0 => segments.1 = number(v),
            ("he operation" | "eht operation", "center frequency segment 1") => {
                let base = if r.mhz >= 5925 { 5950 } else { 5000 };
                let c = if number(v) > 0 { number(v) } else { segments.1 };
                if c > 0 {
                    r.middle = base + 5 * c;
                }
            }
            _ => {}
        }
    }
    finish(out.last_mut(), private, wpa, &suites);
    out.retain(|r| r.mhz > 0);
    out
}

fn security(suites: &str, wpa: bool, private: bool) -> String {
    let has = |w: &str| suites.split_whitespace().any(|x| x.trim_start_matches("FT/") == w);
    let company = suites.contains("802.1X");
    let s = match (has("SAE"), has("PSK") || suites.contains("PSK/SHA"), wpa) {
        (true, true, _) => "WPA2/WPA3",
        (true, false, _) => "WPA3",
        (_, true, true) => "WPA/WPA2",
        (_, true, false) => "WPA2",
        _ if company => "WPA2 Enterprise",
        _ if suites.contains("OWE") => "Open, but encrypted",
        (_, _, true) => "WPA",
        _ if !suites.is_empty() => "WPA2",
        _ if private => "WEP",
        _ => "Open",
    };
    s.into()
}

/// iw writes everything that is not plain ASCII as \x.., so that a name cannot play tricks.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn plain_ssid(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        match b.get(i..i + 4) {
            Some([b'\\', b'x', hi, lo]) if let (Some(h), Some(l)) = ((*hi as char).to_digit(16), (*lo as char).to_digit(16)) => {
                out.push((h * 16 + l) as u8);
                i += 4;
            }
            _ => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    clean(&String::from_utf8_lossy(&out))
}
/// A name somebody else chose: no line breaks and no hidden signs in it.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect::<String>().trim().to_string()
}

/// `nmcli -t -e yes`: fields between colons, a colon inside one is written `\:`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read_nmcli(t: &str) -> Vec<Radio> {
    let split = |l: &str| {
        let (mut out, mut quoted) = (vec![String::new()], false);
        for c in l.chars() {
            match c {
                _ if quoted => {
                    out.last_mut().unwrap().push(c);
                    quoted = false;
                }
                '\\' => quoted = true,
                ':' => out.push(String::new()),
                _ => out.last_mut().unwrap().push(c),
            }
        }
        out
    };
    let number = |s: &str| s.split_whitespace().next().and_then(|n| n.parse::<u32>().ok());
    t.lines()
        .filter_map(|l| {
            let f = split(l);
            let bssid = vendor::tidy_mac(f.get(1)?)?;
            let mhz = number(f.get(3)?)?;
            let (band, channel) = channel_of(mhz);
            let width = number(f.get(4)?).unwrap_or(20).max(20);
            // NetworkManager makes its percentage out of -100 to -40 dBm; this is the way back.
            let dbm = -40 - ((100 - number(f.get(5)?)?.min(100) as i32) * 6 + 5) / 10;
            let s = f.get(6)?;
            let security = match (s.contains("WPA3"), s.contains("WPA2"), s.contains("WPA1")) {
                _ if s.contains("802.1X") => "WPA2 Enterprise",
                (true, true, _) => "WPA2/WPA3",
                (true, ..) => "WPA3",
                (_, true, true) => "WPA/WPA2",
                (_, true, _) => "WPA2",
                (_, _, true) => "WPA",
                _ if s.contains("OWE") => "Open, but encrypted",
                _ if s.contains("WEP") => "WEP",
                _ => "Open",
            };
            Some(Radio { id: bssid.clone(), bssid, ssid: clean(f.get(7)?), band, channel, mhz, width, middle: middle(band, channel, width), dbm, security: security.into(), joined: f[0] == "*", ..Default::default() })
        })
        .collect()
}

/// `netsh wlan show networks mode=bssid`, in any language: only numbers, names of standards and
/// the words SSID and BSSID are read. Also the name of the adapter.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn read_netsh(t: &str) -> (Option<String>, Vec<Radio>) {
    let mut adapter = None;
    let (mut ssid, mut security) = (String::new(), String::new());
    let mut out: Vec<Radio> = vec![];
    let mut inside = false;
    for l in t.lines() {
        let Some((k, v)) = l.split_once(" : ").or_else(|| l.trim_end().strip_suffix(" :").map(|k| (k, ""))) else { continue };
        let (k, v) = (k.trim(), v.trim());
        if adapter.is_none() {
            adapter = Some(v.to_string());
        }
        if k.starts_with("SSID ") {
            (ssid, security, inside) = (clean(v), String::new(), false);
        } else if k.starts_with("BSSID ") {
            let bssid = vendor::tidy_mac(v).unwrap_or_default();
            out.push(Radio { id: bssid.clone(), bssid, ssid: ssid.clone(), security: if security.is_empty() { "Open".into() } else { security.clone() }, width: 20, dbm: -100, ..Default::default() });
            inside = true;
        } else if !inside {
            if v.contains("WPA") || v == "WEP" {
                security = v.replace("-Personal", "").replace("-Enterprise", " Enterprise");
            }
        } else if let Some(r) = out.last_mut() {
            if let Some(p) = v.strip_suffix('%').and_then(|p| p.trim().parse::<i32>().ok()) {
                // Windows counts -100 to -50 dBm as 0 to 100.
                r.dbm = p.clamp(0, 100) / 2 - 100;
            } else if let Some(x) = v.strip_prefix("802.11") {
                r.standard = match x.trim() {
                    "be" => "Wi-Fi 7",
                    "ax" => "Wi-Fi 6",
                    "ac" => "Wi-Fi 5",
                    "n" => "Wi-Fi 4",
                    _ => "",
                }
                .into();
            } else if v.ends_with("GHz") {
                r.band = if v.starts_with('2') { "2.4" } else if v.starts_with('6') { "6" } else { "5" };
            } else if let (0, Ok(c)) = (r.channel, v.parse::<u32>()) {
                r.channel = c;
                if r.band.is_empty() {
                    r.band = if c <= 14 { "2.4" } else { "5" };
                }
                r.mhz = mhz_of(r.band, c);
                r.middle = r.mhz;
            }
        }
    }
    out.retain(|r| r.channel > 0 && !r.id.is_empty());
    (adapter, out)
}

/// `system_profiler SPAirPortDataType -json`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn read_mac(t: &str) -> Vec<Radio> {
    let v: Value = serde_json::from_str(t).unwrap_or_default();
    let mut out = vec![];
    for i in v["SPAirPortDataType"].as_array().into_iter().flatten().flat_map(|x| x["spairport_airport_interfaces"].as_array().into_iter().flatten()) {
        let mine = &i["spairport_current_network_information"];
        for (n, joined) in std::iter::once((mine, true)).chain(i["spairport_airport_other_local_wireless_networks"].as_array().into_iter().flatten().map(|n| (n, false))) {
            let s = |k: &str| n[k].as_str().unwrap_or("");
            // "36 (5GHz, 80MHz)"
            let place = s("spairport_network_channel");
            let Some(channel) = place.split_whitespace().next().and_then(|c| c.parse::<u32>().ok()) else { continue };
            let band = if place.contains("(2") { "2.4" } else if place.contains("(6") { "6" } else { "5" };
            let width = place.split([',', ')']).nth(1).and_then(|w| w.trim().strip_suffix("MHz")?.parse().ok()).unwrap_or(20);
            let Some(dbm) = s("spairport_signal_noise").split_whitespace().next().and_then(|d| d.parse().ok()) else { continue };
            let mode = s("spairport_security_mode").trim_start_matches("spairport_security_mode_");
            let security = match mode {
                "none" => "Open".to_string(),
                m if m.contains("wpa3_transition") => "WPA2/WPA3".into(),
                m => m.replace("_personal", "").replace("_enterprise", " Enterprise").replace('_', "/").replace("wpa", "WPA").replace("wep", "WEP"),
            };
            let standard = match s("spairport_network_phymode").trim_start_matches("802.11") {
                "be" => "Wi-Fi 7",
                "ax" => "Wi-Fi 6",
                "ac" => "Wi-Fi 5",
                "n" => "Wi-Fi 4",
                _ => "",
            };
            let ssid = if s("_name").starts_with('<') { String::new() } else { clean(s("_name")) };
            out.push(Radio { id: format!("{ssid}@{band}/{channel}/{}", out.len()), ssid, band, channel, mhz: mhz_of(band, channel), width, middle: middle(band, channel, width), dbm, security, standard: standard.into(), joined, ..Default::default() });
        }
    }
    out
}

/// Is the Wi-Fi radio switched off? `system_profiler` then leaves the networks out, so the page can
/// say so instead of showing an empty list.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn read_mac_off(t: &str) -> bool {
    let v: Value = serde_json::from_str(t).unwrap_or_default();
    v["SPAirPortDataType"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|x| x["spairport_airport_interfaces"].as_array().into_iter().flatten())
        .any(|i| i["spairport_status_information"].as_str() == Some("spairport_status_off"))
}

/// The names of the Wi-Fi radios (`en1`), as the Mac itself calls them.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn read_mac_adapters(t: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(t).unwrap_or_default();
    v["SPAirPortDataType"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|x| x["spairport_airport_interfaces"].as_array().into_iter().flatten())
        .filter_map(|i| i["_name"].as_str().filter(|n| !n.is_empty()).map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const IW: &str = "BSS 24:5a:4c:20:00:01(on wlan0) -- associated\n\tlast seen: 1234.567s [boottime]\n\tTSF: 1 usec (0d, 00:00:00)\n\tfreq: 5180.0\n\tbeacon interval: 100 TUs\n\tcapability: ESS Privacy (0x0011)\n\tsignal: -52.00 dBm\n\tlast seen: 120 ms ago\n\tInformation elements from Probe Response frame:\n\tSSID: Example Home\n\tRSN:\t * Version: 1\n\t\t * Group cipher: CCMP\n\t\t * Pairwise ciphers: CCMP\n\t\t * Authentication suites: PSK SAE\n\tBSS Load:\n\t\t * station count: 12\n\t\t * channel utilisation: 63/255\n\t\t * available admission capacity: 0 [*32us]\n\tHT capabilities:\n\t\tCapabilities: 0x9ef\n\tHT operation:\n\t\t * primary channel: 36\n\t\t * secondary channel offset: above\n\t\t * STA channel width: any\n\tVHT capabilities:\n\t\tVHT Capabilities (0x0f8379b2):\n\tVHT operation:\n\t\t * channel width: 1 (80 MHz)\n\t\t * center freq segment 1: 42\n\t\t * center freq segment 2: 0\n\tHE capabilities:\n\t\tHE MAC Capabilities (0x1):\nBSS 26:5a:4c:20:00:01(on wlan0)\n\tfreq: 2412\n\tcapability: ESS (0x0001)\n\tsignal: -49.00 dBm\n\tlast seen: 40 ms ago\n\tSSID: Caf\\xc3\\xa9\nBSS 10:59:32:20:00:02(on wlan0)\n\tfreq: 2437\n\tcapability: ESS Privacy\n\tsignal: -72.00 dBm\n\tSSID: \\x00\\x00\\x00\n\tWPA:\t * Version: 1\n\t\t * Authentication suites: PSK\n\tRSN:\t * Version: 1\n\t\t * Authentication suites: PSK\n\tHT operation:\n\t\t * primary channel: 6\n\t\t * secondary channel offset: below\nBSS 24:5a:4c:20:00:06(on wlan0)\n\tfreq: 6135\n\tsignal: -58.00 dBm\n\tSSID: Example Six\n\tRSN:\t * Version: 1\n\t\t * Authentication suites: SAE\n\tHE capabilities:\n\tHE Operation:\n\t\t6 GHz Operation Information: 0x\n\t\t\tPrimary Channel: 37\n\t\t\tChannel Width: 80+80 or 160 MHz\n\t\t\tCenter Frequency Segment 0: 39\n\t\t\tCenter Frequency Segment 1: 47\n";

    #[test]
    fn reads_iw() {
        let r = read_iw(IW);
        assert_eq!(r.len(), 4);
        let a = &r[0];
        assert_eq!((a.ssid.as_str(), a.band, a.channel, a.width, a.middle, a.dbm, a.joined), ("Example Home", "5", 36, 80, 5210, -52, true));
        assert_eq!((a.security.as_str(), a.standard.as_str(), a.load, a.devices, a.age), ("WPA2/WPA3", "Wi-Fi 6", Some(25), Some(12), 120));
        assert_eq!((r[1].ssid.as_str(), r[1].security.as_str(), r[1].channel, r[1].width), ("Café", "Open", 1, 20));
        assert_eq!((r[2].ssid.as_str(), r[2].security.as_str(), r[2].width, r[2].middle), ("", "WPA/WPA2", 40, 2427), "hidden, and 40 MHz downwards");
        assert_eq!((r[3].band, r[3].channel, r[3].width, r[3].middle, r[3].security.as_str()), ("6", 37, 160, 6185, "WPA3"));
        assert_eq!(read_iw_dev("phy#0\n\tUnnamed/non-netdev interface\n\t\twdev 0x2\n\tInterface wlan0\n\t\tifindex 3\n"), ["wlan0"]);
    }

    #[test]
    fn reads_nmcli_netsh_and_mac() {
        let r = read_nmcli("*:24\\:5A\\:4C\\:20\\:00\\:01:36:5180 MHz:80 MHz:80:WPA2 WPA3:Example\\: Home\n :26\\:5A\\:4C\\:20\\:00\\:01:6:2437 MHz:20 MHz:47:WPA2 802.1X:\n");
        assert_eq!((r[0].ssid.as_str(), r[0].middle, r[0].dbm, r[0].joined, r[0].security.as_str()), ("Example: Home", 5210, -52, true, "WPA2/WPA3"));
        assert_eq!((r[1].ssid.as_str(), r[1].security.as_str(), r[1].joined), ("", "WPA2 Enterprise", false));
        let (name, r) = read_netsh("\nInterface name : Wi-Fi\nThere are 2 networks currently visible.\n\nSSID 1 : Example Home\n    Network type            : Infrastructure\n    Authentication          : WPA2-Personal\n    Encryption              : CCMP\n    BSSID 1                 : 24:5a:4c:20:00:01\n         Signal             : 96%\n         Radio type         : 802.11ax\n         Band               : 5 GHz\n         Channel            : 36\n         Basic rates (Mbps) : 6 12 24\n    BSSID 2                 : 24:5a:4c:20:00:02\n         Signal             : 40%\n         Radio type         : 802.11n\n         Channel            : 6\n\nSSID 2 : \n    Authentifizierung       : Offen\n    BSSID 1                 : 26:5a:4c:20:00:03\n         Signal             : 20%\n         Kanal              : 11\n");
        assert_eq!((name.as_deref(), r.len()), (Some("Wi-Fi"), 3));
        assert_eq!((r[0].dbm, r[0].band, r[0].mhz, r[0].standard.as_str(), r[0].security.as_str()), (-52, "5", 5180, "Wi-Fi 6", "WPA2"));
        assert_eq!((r[1].band, r[1].channel, r[2].ssid.as_str(), r[2].channel, r[2].security.as_str()), ("2.4", 6, "", 11, "Open"), "German Windows too");
        let r = read_mac(r#"{"SPAirPortDataType":[{"spairport_airport_interfaces":[{"_name":"en0","spairport_current_network_information":{"_name":"Example Home","spairport_network_channel":"149 (5GHz, 80MHz)","spairport_network_phymode":"802.11ax","spairport_security_mode":"spairport_security_mode_wpa2_personal","spairport_signal_noise":"-55 dBm / -92 dBm"},"spairport_airport_other_local_wireless_networks":[{"_name":"<redacted>","spairport_network_channel":"6 (2GHz, 20MHz)","spairport_security_mode":"spairport_security_mode_none","spairport_signal_noise":"-70 dBm / -90 dBm"}]}]}]}"#);
        assert_eq!((r[0].middle, r[0].security.as_str(), r[0].joined, r[0].dbm), (5775, "WPA2", true, -55));
        assert_eq!((r[1].ssid.as_str(), r[1].band, r[1].security.as_str()), ("", "2.4", "Open"));
    }

    #[test]
    fn middles_of_wide_channels() {
        for (band, c, w, m) in [("5", 44, 80, 42), ("5", 52, 80, 58), ("5", 100, 160, 114), ("5", 157, 40, 159), ("5", 161, 80, 155), ("6", 5, 80, 7), ("6", 37, 160, 47), ("6", 33, 320, 31)] {
            assert_eq!(middle(band, c, w), mhz_of(band, m), "{band} GHz channel {c}, {w} MHz");
        }
    }

    #[test]
    fn finds_the_cleanest_zigbee_channel() {
        let r = |channel: u32, dbm: i32| Radio { band: "2.4", channel, mhz: 2407 + 5 * channel, middle: 2407 + 5 * channel, width: 20, dbm, ssid: "Example".into(), ..Default::default() };
        // The usual house: 1, 6 and 11 in use.
        let (a, b, c) = (r(1, -45), r(6, -50), r(11, -48));
        let z = zigbee(&[&a, &b, &c]);
        let level = |c: u32| z.iter().find(|z| z.channel == c).unwrap().level;
        assert_eq!((level(12), level(17), level(22)), ("busy", "busy", "busy"));
        assert_eq!(cleanest(&z)[0], 25);
        assert!(z[1].by[0].contains("channel 1"), "{:?}", z[1]);
        // Channel 11 is free: what lies there is clean now.
        assert_eq!(cleanest(&zigbee(&[&a, &b]))[0], 25);
        // Only 13 is used, right on top of 25.
        let d = r(13, -40);
        let z = zigbee(&[&d]);
        assert!(!cleanest(&z).contains(&25) && cleanest(&z)[0] == 15, "{:?}", cleanest(&z));
        // Nothing in the air: the usual advice, and never 26.
        assert_eq!(cleanest(&zigbee(&[])), [25, 20, 15]);
        // 40 MHz covers twice as much.
        let wide = Radio { width: 40, middle: 2422, ..r(1, -45) };
        assert!(zigbee(&[&wide]).iter().filter(|z| z.level == "busy").count() > zigbee(&[&a]).iter().filter(|z| z.level == "busy").count());
    }

    #[test]
    fn reads_mac_wifi_status_and_adapter() {
        // The shape system_profiler prints when the Wi-Fi radio is switched off (no network keys).
        let off = r#"{"SPAirPortDataType":[{"spairport_airport_interfaces":[{"_name":"en1","spairport_status_information":"spairport_status_off","spairport_supported_phymodes":"802.11 a/b/g/n/ac/ax/be"}]}]}"#;
        assert!(read_mac_off(off));
        assert_eq!(read_mac_adapters(off), ["en1"]);
        assert!(read_mac(off).is_empty(), "radio off -> no networks");
        let on = r#"{"SPAirPortDataType":[{"spairport_airport_interfaces":[{"_name":"en1","spairport_status_information":"spairport_status_on","spairport_current_network_information":{"_name":"Example Home","spairport_network_channel":"149 (5GHz, 80MHz)","spairport_security_mode":"spairport_security_mode_wpa2_personal","spairport_signal_noise":"-55 dBm / -92 dBm"}}]}]}"#;
        assert!(!read_mac_off(on));
        assert_eq!(read_mac_adapters(on), ["en1"]);
        assert_eq!(read_mac(on).len(), 1);
    }
}
