//! The Wi-Fi of a house (`native/OVRC-FULL.md`, slice 6): its networks, its access points, and what waits to be sent to them.
//! The fields are the ones of OvrC's own page (`locations.constants-D5zdIJCe.js`, `index-C5P1lKgh.js`, December 2026).
//!
//! * **Nothing changes in the house before Apply.** OvrC keeps what is changed until `wifi_apply` sends all of it, also what a
//!   colleague left there. So Apply names everything that waits.
//! * Changes go over `v2`: the first way drops channels without a word, and after the third one Apply does not work any more.
//! * Only Araknis Wi-Fi 6 and 7 can be changed here. The other makes are shown: nobody on our side could try them.
//! * A password is read for a person only. It is in no log, in no file and in no question; how a network was before a change
//!   is kept where the sign-in is kept (`store.rs`).

use super::change::What;
use super::router::covers;
use super::{is, layer, told, Todo as Any};
use crate::house::{name, number, rows, text, Place};
use crate::way::Tries;
use crate::wire::{Call, Ext, Id, Secret};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

/// What changes on a network. In a new one it is all of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Set {
    name: Option<String>,
    password: Option<Secret>,
    security: Option<String>,
    on: Option<bool>,
    /// Phones show it in their list.
    shown: Option<bool>,
    /// Who is on it cannot reach the others on it.
    apart: Option<bool>,
    /// 0: none of its own.
    vlan: Option<i64>,
    bands: Option<Vec<&'static str>>,
    points: Option<Vec<Id>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Radio { location: Id, device: Id, band: &'static str, channel: Option<String>, width: Option<String>, power: Option<String>, back: bool },
    Net { location: Id, net: Ext, set: Box<Set> },
    /// `guest`: its own addresses, gateway, mask, first and last.
    NewNet { location: Id, set: Box<Set>, guest: Option<[Ipv4Addr; 4]> },
    NetGone { location: Id, net: Ext },
    NetBack { location: Id },
    Apply { location: Id },
    Best { location: Id },
    Share { location: Id, net: Ext },
    Pause { location: Id, group: Ext, on: bool },
}

/// The word of the op, the field of the settings, the word in a list of networks.
const BANDS: [(&str, &str, &str); 3] = [("2.4", "band24", "2.4GHz"), ("5", "band5", "5GHz"), ("6", "band6", "6GHz")];
/// The families the program changes, all three over the same way.
const OURS: [&str; 3] = ["AX", "AX7", "AXMIXED"];
fn family(f: &str) -> &str {
    match f {
        "AX" | "AX7" | "AXMIXED" => "Araknis Wi-Fi 6/7",
        "ANA" => "Araknis Wi-Fi 5",
        "ANU" => "Access Networks",
        "WA" => "Pakedge WA",
        "WKWX" => "Pakedge WK/WX",
        f => f,
    }
}
const LOOK: &str = "The program only shows this make. Change it on OvrC's own page.";
const WAITS: &str = "Nothing changes in the house yet. It waits until somebody presses Apply.";

impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::Radio { back: true, .. } => "wifi_radio_back",
            Todo::Radio { .. } => "wifi_radio",
            Todo::Net { .. } => "wifi_net_change",
            Todo::NewNet { .. } => "wifi_net_new",
            Todo::NetGone { .. } => "wifi_net_delete",
            Todo::NetBack { .. } => "wifi_net_back",
            Todo::Apply { .. } => "wifi_apply",
            Todo::Best { .. } => "wifi_best",
            Todo::Share { .. } => "wifi_share",
            Todo::Pause { .. } => "wifi_group_pause",
        }
    }
    pub(super) fn whose(&self) -> Id {
        match self {
            Todo::Radio { location, .. } | Todo::Net { location, .. } | Todo::NewNet { location, .. } | Todo::NetGone { location, .. } | Todo::NetBack { location } | Todo::Apply { location } | Todo::Best { location } | Todo::Share { location, .. } | Todo::Pause { location, .. } => location.clone(),
        }
    }
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        let mut out = vec![("location", self.whose().to_string())];
        match self {
            Todo::Radio { device, band, .. } => out.extend([("device", device.to_string()), ("band", band.to_string())]),
            Todo::Net { net, .. } | Todo::NetGone { net, .. } | Todo::Share { net, .. } => out.push(("network", net.to_string())),
            Todo::Pause { group, .. } => out.push(("group", group.to_string())),
            _ => {}
        }
        out
    }
}

// ------------------------------------------------------------------- what came with the op

fn bad(m: impl Into<String>) -> AreaError {
    AreaError::bad_request(m)
}
fn new() -> AreaError {
    AreaError::unsupported("OvrC did not show these Wi-Fi settings whole, in the way the program knows them, so it does not change them.")
}
fn band(s: &str) -> AreaResult<(&'static str, &'static str, &'static str)> {
    BANDS.into_iter().find(|b| b.0 == s.trim()).ok_or_else(|| bad("A band is 2.4, 5 or 6."))
}
/// A number or a text, as OvrC's own lists have both.
fn word(a: &Args, k: &str) -> AreaResult<Option<String>> {
    Ok(match a.get(k) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.trim().to_string()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => return Err(bad(format!("\"{k}\" is a number or a text."))),
    })
}
fn texts(a: &Args, k: &str) -> AreaResult<Option<Vec<String>>> {
    let Some(v) = a.get(k).filter(|v| !v.is_null()) else { return Ok(None) };
    v.as_array().and_then(|l| l.iter().map(|x| x.as_str().map(|s| s.trim().to_string())).collect()).map(Some).ok_or_else(|| bad(format!("\"{k}\" is a list of texts.")))
}
fn set_of(a: &Args) -> AreaResult<Set> {
    let flag = |k: &str| if a.get(k).is_some_and(|v| !v.is_null()) { a.bool(k).map(Some) } else { Ok(None) };
    let name = a.opt_str("name")?.map(str::to_string);
    if name.as_ref().is_some_and(|n| n.trim().is_empty() || n.trim() != n || n.len() > 32 || n.chars().any(char::is_control)) {
        return Err(bad("The name of a network has 1 to 32 characters, and no space at its ends."));
    }
    let password = a.opt_str("password_secret")?.filter(|p| !p.is_empty());
    if password.is_some_and(|p| !(8..=63).contains(&p.len()) || !p.bytes().all(|b| (0x20..0x7f).contains(&b))) {
        return Err(bad("The password has 8 to 63 characters: plain letters, digits and signs."));
    }
    let vlan = a.opt_i64("vlan")?;
    if vlan.is_some_and(|v| v != 0 && !(2..=4092).contains(&v)) {
        return Err(bad("The number of a VLAN is 2 to 4092, or 0 for none."));
    }
    let bands = match texts(a, "bands")? {
        None => None,
        Some(l) if l.is_empty() => return Err(bad("Choose at least one band.")),
        Some(l) => { let on: Vec<&'static str> = l.iter().map(|b| Ok(band(b)?.0)).collect::<AreaResult<_>>()?; Some(BANDS.iter().map(|b| b.0).filter(|b| on.contains(b)).collect()) }
    };
    let points = match texts(a, "points")? {
        None => None,
        Some(l) if l.is_empty() => return Err(bad("At least one access point has to send the network.")),
        Some(l) => { let mut all: Vec<Id> = Vec::new(); for p in &l { let p = Id::new(p)?; if !all.contains(&p) { all.push(p); } } Some(all) }
    };
    Ok(Set { name, password: password.map(Secret::new), security: a.opt_str("security")?.map(|s| s.trim().to_string()), on: flag("on")?, shown: flag("shown")?, apart: flag("apart")?, vlan, bands, points })
}

pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let location = || Id::new(a.str("location")?);
    let net = || Ext::new(a.str("network")?.trim()).map_err(|_| bad("This is not the number of a network."));
    Ok(Some(match op {
        "wifi_radio" => {
            let t = Todo::Radio { location: location()?, device: Id::new(a.str("device")?)?, band: band(&word(a, "band")?.unwrap_or_default())?.0, channel: word(a, "channel")?, width: word(a, "width")?, power: word(a, "power")?, back: false };
            if matches!(t, Todo::Radio { channel: None, width: None, power: None, .. }) {
                return Err(bad("Give a channel, a width or a power."));
            }
            t
        }
        "wifi_radio_back" => Todo::Radio { location: location()?, device: Id::new(a.str("device")?)?, band: "", channel: None, width: None, power: None, back: true },
        "wifi_net_change" => {
            let set = set_of(a)?;
            if set == Set::default() {
                return Err(bad("Give what changes."));
            }
            Todo::Net { location: location()?, net: net()?, set: Box::new(set) }
        }
        "wifi_net_new" => {
            let set = set_of(a)?;
            if set.name.is_none() || set.security.is_none() || set.bands.is_none() || set.points.is_none() {
                return Err(bad("A new network needs a name, its security, its bands and its access points."));
            }
            let guest = match a.get("guest").filter(|v| !v.is_null()) {
                None => None,
                Some(g) => {
                    let ip = |k: &str| text(g, k).and_then(|s| s.parse::<Ipv4Addr>().ok()).ok_or_else(|| bad(format!("A guest network has its own addresses. \"{k}\" is missing, or not an address like 192.168.50.1.")));
                    let all = [ip("gateway")?, ip("mask")?, ip("from")?, ip("to")?];
                    let mask = u32::from(all[1]);
                    let inside = |x: Ipv4Addr| u32::from(x) & mask == u32::from(all[0]) & mask;
                    if mask == 0 || mask.leading_ones() + mask.trailing_zeros() != 32 || !inside(all[2]) || !inside(all[3]) || u32::from(all[2]) > u32::from(all[3]) {
                        return Err(bad("These addresses do not fit together: the first and the last have to be in the network of the gateway, and the first before the last."));
                    }
                    if (u32::from(all[2])..=u32::from(all[3])).contains(&u32::from(all[0])) {
                        return Err(bad("The gateway cannot be one of the addresses that are handed out."));
                    }
                    Some(all)
                }
            };
            Todo::NewNet { location: location()?, set: Box::new(set), guest }
        }
        "wifi_net_delete" => Todo::NetGone { location: location()?, net: net()? },
        "wifi_net_back" => Todo::NetBack { location: location()? },
        "wifi_apply" => Todo::Apply { location: location()? },
        "wifi_best" => Todo::Best { location: location()? },
        "wifi_share" => Todo::Share { location: location()?, net: net()? },
        "wifi_group_pause" => Todo::Pause { location: location()?, group: Ext::new(a.str("group")?.trim()).map_err(|_| bad("This is not the number of a group."))?, on: a.bool("on")? },
        _ => return Ok(None),
    }))
}

// ------------------------------------------------------------------- what OvrC shows

/// `b` over `a`, field by field.
fn over(a: &mut Value, b: Option<&Value>) {
    for (k, v) in b.and_then(Value::as_object).into_iter().flatten() {
        a[k.as_str()] = v.clone();
    }
}
fn there(v: &Value, k: &str) -> bool {
    v.get(k).is_some_and(|x| !x.is_null())
}
/// The settings of an access point or a network as they will be: what waits lies over what is.
fn merged(v: &Value) -> Value {
    let mut out = json!({});
    for k in ["currentSettingsAx", "currentSettingsAx7", "pendingSettingsAx", "pendingSettingsAx7"] {
        over(&mut out, v.get(k));
    }
    out
}
fn ours(v: &Value) -> bool {
    text(v, "deviceFamily").is_some_and(|f| OURS.contains(&f.as_str()))
}
fn plain(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
/// One of OvrC's lists of choices: `{ requestValue, displayName }`.
fn choices(v: Option<&Value>) -> Vec<(String, String)> {
    v.and_then(Value::as_array).into_iter().flatten().filter_map(|x| { let k = plain(x.get("requestValue")?)?; Some((k.clone(), text(x, "displayName").unwrap_or(k))) }).collect()
}
fn choices_told(all: &[(String, String)]) -> Value {
    all.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect()
}
/// What this radio can be set to.
struct Can {
    /// Each with its channels.
    widths: Vec<((String, String), Vec<(String, String)>)>,
    powers: Vec<(String, String)>,
    /// Any power between these, in dBm.
    between: Option<(i64, i64)>,
}
fn can(row: &Value, set: &Value, key: &str) -> Can {
    let (meta, b) = (&row["metadata"][key], &set[key]);
    let land = text(set, "country_code").unwrap_or_else(|| "US".into());
    let of = |v: &Value| v.get(&land).or_else(|| v.get("US")).cloned().unwrap_or(Value::Null);
    let list = match key {
        "band5" if is(b, "dfs") == Some(true) => "DFS",
        "band6" if is(b, "psc") == Some(true) => "PSC",
        _ => "STANDARD",
    };
    let mode = b.get("wirelessMode").and_then(plain).unwrap_or_default();
    let widths = choices(meta["available_bandwidths"].get(&mode)).into_iter().map(|w| { let c = choices(of(&meta["available_channels"][&w.0]).get(list)); (w, c) }).filter(|w| !w.1.is_empty()).collect();
    let own = of(&meta["custom_transmit_power"]);
    let end = |k: &str| number(&own["STANDARD"], k);
    Can { widths, powers: choices(of(&meta["available_transmit_power"]).get("STANDARD")), between: end("MIN").zip(end("MAX")).filter(|(a, b)| a <= b) }
}

/// The bands of a network, as it comes in a list or in its settings.
fn bands_of(v: &Value) -> Vec<&'static str> {
    let all = |f: &dyn Fn(&str) -> bool| BANDS.iter().filter(|b| f(b.0)).map(|b| b.0).collect();
    for k in ["interfaces", "interface", "radios"] {
        match v.get(k) {
            Some(Value::Array(l)) => return all(&|b| l.iter().any(|x| x.as_str().is_some_and(|s| s.to_ascii_uppercase().trim_end_matches("GHZ") == b))),
            Some(Value::String(s)) if s.eq_ignore_ascii_case("BOTH") => return vec!["2.4", "5"],
            Some(Value::String(s)) => return all(&|b| s.to_ascii_uppercase().trim_end_matches("GHZ") == b),
            _ => {}
        }
    }
    Vec::new()
}
fn bands_words(b: &[&str]) -> String {
    if b.is_empty() { "no band OvrC names".into() } else { b.iter().map(|b| format!("{b} GHz")).collect::<Vec<_>>().join(" and ") }
}

/// One network of the list. No password is in this answer, and nothing the program does not know goes along.
fn net_told(n: &Value, guest: bool) -> Value {
    let f = text(n, "deviceFamily").unwrap_or_default();
    let (gone, waits, failed) = (is(n, "isPendingDelete") == Some(true), is(n, "isPendingChanges") == Some(true), is(n, "deviceFail") == Some(true));
    let state = if gone { "goes at the next Apply" } else if failed { "the last Apply failed" } else if waits { "waits for Apply" } else if is(n, "enabled") == Some(false) { "off" } else { "on" };
    let why = if !OURS.contains(&f.as_str()) { Some(LOOK) } else if gone { Some("It is deleted at the next Apply.") } else { None };
    json!({
        "network": n.get("cloudSsidTemplateId").and_then(plain), "name": text(n, "name"), "family": family(&f), "on": is(n, "enabled"), "security": text(n, "encryption"), "bands": bands_of(n), "points": number(n, "count"), "clients": number(n, "connectedClients"),
        "vlan": n.get("vlan").and_then(plain).filter(|v| v != "0"), "guest": guest || is(n, "isGuest") == Some(true), "primary": is(n, "isPrimary") == Some(true), "shared": is(n, "isC4SharedSSID") == Some(true),
        "state": state, "waits": gone || waits, "goes": gone, "failed": failed, "can_change": why.is_none(), "why_not": why, "can_delete": why.is_none() && is(n, "isPrimary") != Some(true),
    })
}

/// The channel an older make or an Access Networks point has, for looking only.
fn other_channel(row: &Value, i: usize) -> Option<String> {
    let key = BANDS[i].1;
    if let Some(a) = row.get("currentSettingsAna").filter(|a| a.is_object()) {
        return a[key].get("channelActual").and_then(plain).or_else(|| a[key].get("channel").and_then(plain));
    }
    if let Some(r) = row["currentSettingsAnu"]["radio"].get(i) {
        return r.get("channelUsed").and_then(plain).or_else(|| r.get("channelSelected").and_then(plain));
    }
    let p = ["currentSettingsPewWa", "currentSettingsPewWkWx"].iter().find_map(|k| row.get(*k).filter(|x| x.is_object()))?;
    p["channel_actual"].get(key).and_then(plain).or_else(|| p["channel"].get(key).and_then(plain))
}

/// One access point with its radios, and what each of them can be set to.
fn point_told(r: &Value) -> Value {
    let (own, m) = (ours(r), merged(r));
    let waits = there(r, "pendingSettingsAx") || there(r, "pendingSettingsAx7") || there(r, "pendingSettingsAna") || there(r, "pendingSettingsAnu");
    let radios: Vec<Value> = BANDS.iter().enumerate().filter_map(|(i, (word, key, _))| {
        if !own {
            return other_channel(r, i).map(|c| json!({ "band": word, "channel": c, "now": c, "can_change": false }));
        }
        let b = m.get(*key).filter(|b| b.is_object())?;
        let c = can(r, &m, key);
        let (channel, width, power) = (b.get("channel").and_then(plain), b.get("channelWidth").and_then(plain), b.get("transmitPower").and_then(plain));
        let find = |all: Vec<(String, String)>, v: &Option<String>| all.into_iter().find(|x| Some(&x.0) == v.as_ref()).map(|x| x.1);
        Some(json!({
            "band": word, "channel": channel, "auto": channel.as_deref() == Some("0"), "now": b.get("channelActual").and_then(plain), "width": width, "width_name": find(c.widths.iter().map(|w| w.0.clone()).collect(), &width).or_else(|| width.clone()),
            "power": power, "power_name": find(c.powers.clone(), &power).or_else(|| power.as_ref().map(|p| format!("{p} dBm"))),
            "widths": c.widths.iter().map(|((v, l), ch)| json!({ "value": v, "label": l, "channels": choices_told(ch) })).collect::<Vec<_>>(), "powers": choices_told(&c.powers), "power_from": c.between.map(|x| x.0), "power_to": c.between.map(|x| x.1),
            "can_change": !c.widths.is_empty() || !c.powers.is_empty() || c.between.is_some(),
        }))
    }).collect();
    let f = text(r, "deviceFamily").unwrap_or_default();
    json!({
        "device": text(r, "deviceId"), "name": text(r, "deviceName").unwrap_or_else(|| name(r)), "family": family(&f), "online": is(r, "connected"), "failed": text(r, "deviceState").as_deref() == Some("FAILED"), "waits": waits, "bridge": there(r, "bridgeData"), "radios": radios,
        "securities": securities(r, false), "guest_securities": securities(r, true), "six": is(&r["metadata"]["wireless"], "wifi7") == Some(true), "can_change": own, "why_not": (!own).then_some(LOOK),
    })
}
/// What a network on this access point can be protected with. Without the ones that ask a server of the house (802.1X).
fn securities(r: &Value, guest: bool) -> Vec<Value> {
    let k = if guest { "guestSecurityModes" } else { "privateSecurityModes" };
    let m = &r["metadata"];
    let all = m["wireless"]["securityModes"].get(k).or_else(|| m["securityModes"].get(k)).and_then(Value::as_array);
    all.into_iter().flatten().filter(|x| is(x, "hasRadiusServer") != Some(true)).filter_map(|x| { let v = plain(x.get("requestValue")?)?; Some(json!({ "value": v, "label": text(x, "displayName").unwrap_or(v.clone()), "password": is(x, "isPasswordRequired").unwrap_or(true) })) }).collect()
}

/// The body OvrC's page sends when nothing is different: what was read, and what the page always adds.
fn net_body(open: &Value, row: &Value, location: &Id) -> AreaResult<Value> {
    let mut b = merged(open);
    if text(&b, "ssid").is_none() || text(&b, "security").is_none() {
        return Err(new());
    }
    let points: Vec<String> = open.get("devices").and_then(Value::as_array).ok_or_else(new)?.iter().map(|d| text(d, "deviceId")).collect::<Option<_>>().ok_or_else(new)?;
    if points.is_empty() {
        return Err(new());
    }
    let on = is(&b, "enabled").or_else(|| is(row, "enabled")).ok_or_else(new)?;
    let flag = |b: &Value, k: &str| is(b, k).unwrap_or(false);
    let apart = is(&b, "separationEnabled").or_else(|| is(&b, "clientIsolation")).unwrap_or(false);
    let (shared, primary) = (flag(open, "isC4SharedSSID"), flag(open, "isPrimary"));
    let (mlo, shown, wifi6) = (flag(&b, "mlo"), is(&b, "broadcastEnabled").ok_or_else(new)?, is(&b, "wifi6").unwrap_or(true));
    let shaping = b.get("trafficShaping").cloned().unwrap_or(Value::Null);
    if b.get("interfaces").is_none() {
        let bands = if bands_of(&b).is_empty() { bands_of(row) } else { bands_of(&b) };
        if bands.is_empty() {
            return Err(new());
        }
        b["interfaces"] = interfaces(&bands);
    }
    for (k, v) in [
        ("cloudSsidTemplateId", row.get("cloudSsidTemplateId").cloned().ok_or_else(new)?), ("devices", json!(points)), ("enabled", json!(on)), ("broadcastEnabled", json!(shown)), ("locationId", json!(location.as_str())), ("isC4SharedSSID", json!(shared)),
        ("separationEnabled", json!(apart)), ("mlo", json!(mlo)), ("traffic_shaping", json!({ "enabled": false })), ("trafficShaping", shaping), ("isPrimary", json!(primary)), ("wifi6", json!(wifi6)),
    ] {
        b[k] = v;
    }
    Ok(b)
}
fn interfaces(bands: &[&str]) -> Value {
    BANDS.iter().filter(|b| bands.contains(&b.0)).map(|b| b.2).collect()
}
/// OvrC takes a network on 6 GHz only with these, over the way the program uses.
fn fits(security: &str, bands: &[&str]) -> AreaResult<()> {
    if bands.contains(&"6") && !["WPA3", "WPA3-SAE", "OWE"].contains(&security.to_ascii_uppercase().as_str()) {
        return Err(AreaError::conflict("On 6 GHz a network needs WPA3 or OWE. Take 6 GHz away, or choose another security."));
    }
    Ok(())
}

/// A network as it was before the last change, for the password store.
#[derive(Serialize, Deserialize)]
struct Kept {
    at: u64,
    location: String,
    name: String,
    body: Value,
}

/// What a location says about its Wi-Fi.
#[derive(Clone, Copy, Debug)]
struct State {
    ready: Option<bool>,
    pushing: bool,
    importing: bool,
    waits: Option<bool>,
}

/// The Wi-Fi of a house as it is now.
struct House {
    place: Place,
    state: State,
    points: Vec<Value>,
    nets: Vec<Value>,
    guests: Vec<Value>,
}
impl House {
    fn net(&self, n: &Ext) -> AreaResult<(&Value, bool)> {
        let is_it = |x: &&Value| x.get("cloudSsidTemplateId").and_then(plain).as_deref() == Some(n.to_string().as_str());
        let hit = self.nets.iter().find(is_it).map(|x| (x, is(x, "isGuest") == Some(true))).or_else(|| self.guests.iter().find(is_it).map(|x| (x, true)));
        hit.ok_or_else(|| AreaError::not_found("OvrC does not have this network any more. Look again."))
    }
    fn point(&self, id: &str) -> Option<&Value> {
        self.points.iter().find(|p| text(p, "deviceId").as_deref() == Some(id))
    }
    fn point_names(&self, ids: &[String]) -> String {
        ids.iter().map(|i| format!("\"{}\"", self.point(i).and_then(|p| text(p, "deviceName")).unwrap_or_else(|| "an access point OvrC gives no name for".into()))).collect::<Vec<_>>().join(", ")
    }
    /// Everything that is sent with the next Apply, in words.
    fn waiting(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for n in self.nets.iter().chain(&self.guests) {
            let name = text(n, "name").unwrap_or_else(|| "without a name".into());
            if is(n, "isPendingDelete") == Some(true) {
                out.push(format!("the network \"{name}\" goes away"));
            } else if is(n, "isPendingChanges") == Some(true) {
                out.push(format!("the network \"{name}\" changes"));
            }
        }
        for p in &self.points {
            if point_told(p)["waits"] == true {
                out.push(format!("the channels or the power of \"{}\" change", text(p, "deviceName").unwrap_or_else(|| name(p))));
            }
        }
        out
    }
    fn can_be_changed(&self) -> AreaResult<()> {
        if self.state.pushing {
            return Err(AreaError::conflict("OvrC is sending the Wi-Fi settings to the house right now. Wait until that is over."));
        }
        if self.state.importing {
            return Err(AreaError::conflict("OvrC is taking the networks over from the access points right now. Wait until that is over."));
        }
        if self.state.ready == Some(false) {
            return Err(AreaError::conflict("OvrC has not taken the networks of these access points over yet. Do that once on OvrC's own page (Wi-Fi Management); after that they can be changed here."));
        }
        Ok(())
    }
}

impl Desk {
    pub(super) async fn wifi_do(&self, t: &Todo, said: Option<String>) -> AreaResult {
        match t {
            Todo::Radio { location, device, back: true, .. } => self.radio_back(t, location, device, said).await,
            Todo::Radio { location, device, band, channel, width, power, .. } => self.radio(t, location, device, band, [channel.as_deref(), width.as_deref(), power.as_deref()], said).await,
            Todo::Net { location, net, set } => self.net_change(t, location, net, set, said).await,
            Todo::NewNet { location, set, guest } => self.net_new(t, location, set, *guest, said).await,
            Todo::NetGone { location, net } => self.net_gone(t, location, net, said).await,
            Todo::NetBack { location } => self.net_back(t, location, said).await,
            Todo::Apply { location } => self.wifi_apply(t, location, said).await,
            Todo::Best { location } => self.wifi_best(t, location, said).await,
            Todo::Share { location, net } => self.wifi_share(t, location, net, said).await,
            Todo::Pause { location, group, on } => self.group_pause(t, location, group, *on, said).await,
        }
    }
    fn ask_wifi(&self, t: &Todo, said: &Option<String>, name: &str, says: &str, warnings: Vec<String>, typed: Option<String>) -> AreaResult<()> {
        self.asked(&Any::Wifi(Box::new(t.clone())), said, name, says, warnings, typed)
    }
    fn wifi_changed(&self, l: &Id) {
        self.stale(&[&format!("radios:{l}"), &format!("nets:{l}"), &format!("guest-nets:{l}"), &format!("header:{l}")]);
    }

    async fn wifi_state(&self, l: &Id, again: bool) -> AreaResult<State> {
        let g = soft(self.got(&format!("header:{l}"), 30, again, Call::LocationHeader(l.clone()), Tries::Once).await)?;
        let v = g.as_ref().map(|g| ["item", "location", "data"].iter().find_map(|k| g.v.get(*k).filter(|x| x.is_object())).unwrap_or(&g.v)["ssidManagement"].clone()).unwrap_or(Value::Null);
        Ok(State { ready: is(&v, "hasCompletedImport"), pushing: is(&v, "isPushInProgress") == Some(true), importing: is(&v, "isImportInProgress") == Some(true), waits: is(&v, "isPendingChanges") })
    }
    /// `guests`: also the list of which nobody knows whether a password stands in it. Only for a person.
    async fn wifi_house(&self, l: &Id, again: bool, guests: bool) -> AreaResult<House> {
        let place = self.place(l).await?;
        let state = self.wifi_state(l, again).await?;
        let points = self.got(&format!("radios:{l}"), 60, again, Call::Radios(l.clone()), Tries::Patient).await?;
        let nets = self.got(&format!("nets:{l}"), 60, again, Call::Nets { location: l.clone(), guest: false }, Tries::Patient).await?;
        let more = if guests { soft(self.ask(Call::Nets { location: l.clone(), guest: true }, Tries::Once).await.map_err(AreaError::from))? } else { None };
        let guests = more.as_ref().and_then(|v| rows(v, &["items"]).ok().cloned()).unwrap_or_default();
        Ok(House { place, state, points: rows(&points.v, &["items"])?.clone(), nets: rows(&nets.v, &["items"])?.clone(), guests })
    }

    // --------------------------------------------------------------- looking

    /// The Wi-Fi of a house without any password.
    pub(super) async fn wifi(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        let h = self.wifi_house(&l, a.bool_or("again", false)?, false).await?;
        let job = soft(self.ask(Call::WifiJob(l.clone()), Tries::Once).await.map_err(AreaError::from))?;
        let picking = job.as_ref().and_then(|j| is(layer(j), "isChannelOptimizationInProgress")) == Some(true);
        let mut points: Vec<Value> = h.points.iter().map(point_told).collect();
        for p in &mut points {
            let id = p["device"].as_str().and_then(|i| Id::new(i).ok());
            p["can_go_back"] = json!(id.is_some_and(|i| self.has_kept("radio", &i)));
        }
        let nets: Vec<Value> = h.nets.iter().map(|n| net_told(n, false)).collect();
        let waiting = h.waiting();
        let why = h.can_be_changed().err().map(|e| e.message);
        let says = if points.is_empty() && nets.is_empty() {
            "OvrC has no access point of its own in this house, so it knows nothing about the Wi-Fi here.".to_string()
        } else if h.state.pushing {
            "OvrC is sending the settings to the house now. The Wi-Fi is gone for about a minute.".into()
        } else if !waiting.is_empty() || h.state.waits == Some(true) {
            "Something waits for Apply. The house does not have it yet.".into()
        } else {
            format!("{} network{}, {} access point{}.", nets.len(), if nets.len() == 1 { "" } else { "s" }, points.len(), if points.len() == 1 { "" } else { "s" })
        };
        Ok(json!({ "at": now(), "location": { "id": h.place.id, "name": h.place.name }, "points": points, "networks": nets, "waiting": waiting, "waits": !h.waiting().is_empty() || h.state.waits == Some(true), "applying": h.state.pushing, "picking": picking, "can_go_back": self.kept_net(&l).await.is_some(), "why_not": why, "says": says }))
    }

    /// The guest networks, and one network with its password. For a person only.
    pub(super) async fn wifi_net(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        self.refuse_shared(Some(&l), None, false).await?;
        let Some(n) = a.opt_str("network")? else {
            let v = self.ask(Call::Nets { location: l.clone(), guest: true }, Tries::Once).await.map_err(AreaError::from)?;
            let all: Vec<Value> = rows(&v, &["items"])?.iter().map(|n| net_told(n, true)).collect();
            let kept = self.kept_net(&l).await.map(|k| json!({ "at": k.at, "name": k.name }));
            return Ok(json!({ "at": now(), "guests": all, "kept": kept, "says": match all.len() { 0 => "There is no guest network.".to_string(), 1 => "1 guest network.".into(), n => format!("{n} guest networks.") } }));
        };
        let n = Ext::new(n.trim()).map_err(|_| bad("This is not the number of a network."))?;
        let h = self.wifi_house(&l, false, true).await?;
        let (row, guest) = h.net(&n)?;
        let mut out = net_told(row, guest);
        if !ours(row) {
            return Err(AreaError::unsupported("The program does not know how this make shows its password. Look on OvrC's own page."));
        }
        let open = self.net_open(&n).await?;
        let m = merged(&open);
        let points: Vec<Value> = open.get("devices").and_then(Value::as_array).into_iter().flatten().filter_map(|d| { let id = text(d, "deviceId")?; Some(json!({ "device": id, "name": h.point(&id).and_then(|p| text(p, "deviceName")) })) }).collect();
        let vlan = m["vlan"].get("vlanEnable").and_then(Value::as_bool).and_then(|on| if on { number(&m["vlan"], "vlanID") } else { Some(0) });
        for (k, v) in [
            ("name", json!(text(&m, "ssid").or_else(|| text(row, "name")))), ("password_secret", json!(m.get("password").and_then(Value::as_str))), ("security", json!(text(&m, "security"))), ("shown", json!(is(&m, "broadcastEnabled"))),
            ("apart", json!(is(&m, "separationEnabled").or_else(|| is(&m, "clientIsolation")))), ("bands", json!(if bands_of(&m).is_empty() { bands_of(row) } else { bands_of(&m) })), ("on_points", json!(points)), ("vlan", json!(vlan)), ("on", json!(is(&m, "enabled").or_else(|| is(row, "enabled")))),
        ] {
            out[k] = v;
        }
        out["at"] = json!(now());
        Ok(out)
    }
    /// Never over `got`: what holds a password is not remembered.
    async fn net_open(&self, n: &Ext) -> AreaResult<Value> {
        let v = self.ask(Call::NetOpen(n.clone()), Tries::Once).await.map_err(AreaError::from)?;
        Ok(layer(&v).clone())
    }
    async fn kept_net(&self, l: &Id) -> Option<Kept> {
        let k: Kept = serde_json::from_slice(&self.engine.store.kept_wifi().await.ok()??).ok()?;
        (k.location == l.as_str()).then_some(k)
    }
    async fn keep_net(&self, l: &Id, name: &str, body: &Value) -> AreaResult<()> {
        let k = Kept { at: now(), location: l.to_string(), name: name.into(), body: body.clone() };
        let no = || AreaError::new(409, "cannot_keep", "The password store of this computer did not take the old settings of this network. Without them nothing could be put back, so nothing was sent.");
        self.engine.store.keep_wifi(serde_json::to_vec(&k)?).await.map_err(|_| no())
    }

    // --------------------------------------------------------------- channels and power

    async fn radio(&self, t: &Todo, l: &Id, id: &Id, b: &str, want: [Option<&str>; 3], said: Option<String>) -> AreaResult {
        let h = self.wifi_house(l, true, false).await?;
        h.can_be_changed()?;
        let row = h.point(id.as_str()).ok_or_else(|| AreaError::not_found("OvrC does not have this access point in this house."))?;
        if !ours(row) {
            return Err(AreaError::unsupported(LOOK));
        }
        let (word, key, _) = band(b)?;
        let m = merged(row);
        let old = m.get(key).filter(|x| x.is_object()).ok_or_else(|| AreaError::not_found(format!("This access point has no {word} GHz radio.")))?;
        let c = can(row, &m, key);
        let field = |k: &str| old.get(k).and_then(plain).ok_or_else(new);
        let was = [field("channel")?, field("channelWidth")?, field("transmitPower")?];
        let will: Vec<String> = want.iter().zip(&was).map(|(w, o)| w.map_or_else(|| o.clone(), str::to_string)).collect();
        if will == was {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        let width = c.widths.iter().find(|w| w.0 .0 == will[1]);
        // Checked only where something changes: what is there now was good for OvrC.
        if will[..2] != was[..2] && !width.is_some_and(|w| w.1.iter().any(|x| x.0 == will[0])) {
            let list = width.map(|w| w.1.iter().map(|x| x.1.clone()).collect::<Vec<_>>().join(", "));
            return Err(match list {
                Some(l) => bad(format!("With this width the {word} GHz radio takes only these channels: {l}.")),
                None => bad(format!("This radio takes only these widths: {}.", c.widths.iter().map(|w| w.0 .1.clone()).collect::<Vec<_>>().join(", "))),
            });
        }
        let dbm = will[2].parse::<i64>().map_err(|_| bad("The power is a number in dBm."))?;
        if will[2] != was[2] && !c.powers.iter().any(|p| p.0 == will[2]) && !c.between.is_some_and(|(a, b)| (a..=b).contains(&dbm)) {
            return Err(bad(format!("This radio takes only these powers: {}.", c.powers.iter().map(|p| p.1.clone()).collect::<Vec<_>>().join(", "))));
        }
        let channel = |v: &str| if v == "0" { "its own choice (Auto)".to_string() } else { format!("channel {v}") };
        let mhz = |v: &str| c.widths.iter().find(|w| w.0 .0 == v).map_or(v.to_string(), |w| w.0 .1.clone());
        let dbm_of = |v: &str| c.powers.iter().find(|p| p.0 == v).map_or(format!("{v} dBm"), |p| p.1.clone());
        let mut words = Vec::new();
        for (i, f) in [&channel as &dyn Fn(&str) -> String, &mhz, &dbm_of].iter().enumerate() {
            if will[i] != was[i] {
                words.push(format!("{} instead of {}", f(&will[i]), f(&was[i])));
            }
        }
        let n = text(row, "deviceName").unwrap_or_else(|| name(row));
        let says = format!("Set the {word} GHz radio of \"{n}\" at {} to {}? {WAITS}", h.place, words.join(", and "));
        let mut warnings = Vec::new();
        if is(old, "dfs") == Some(true) {
            warnings.push("On such a channel (DFS) the access point first listens for radar for a minute before it sends.".into());
        }
        if there(row, "bridgeData") {
            warnings.push("This access point is part of a Wi-Fi bridge. When its channel changes, the bridge can come down.".into());
        }
        self.ask_wifi(t, &said, &n, &says, warnings, None)?;
        // As the page builds it, over what is there and what waits already.
        let mut body = m.clone();
        body["hasPendingSettings"] = json!(there(row, "pendingSettingsAx") && there(row, "pendingSettingsAx7"));
        (body[key]["channel"], body[key]["channelWidth"], body[key]["transmitPower"]) = (json!(will[0]), json!(will[1]), json!(will[2]));
        for (_, k, _) in BANDS {
            let Some(b) = body.get_mut(k).filter(|b| b.is_object()) else { continue };
            for f in ["channel", "transmitPower"] {
                let n: i64 = b.get(f).and_then(plain).and_then(|x| x.parse().ok()).ok_or_else(new)?;
                b[f] = json!(n);
            }
            if k == "band5" {
                b["dfs"] = json!(is(b, "dfs").unwrap_or(false));
            } else if let Some(o) = b.as_object_mut() {
                o.remove("dfs");
            }
        }
        let six = text(row, "deviceFamily").as_deref() == Some("AX7") || is(&row["metadata"]["wireless"], "wifi7") == Some(true);
        if !six {
            if let Some(o) = body.as_object_mut() {
                o.remove("band6");
            }
        }
        for (k, v) in [("cloudRadioTemplateId", row.get("cloudRadioTemplateId").cloned().ok_or_else(new)?), ("deviceId", json!(id.as_str())), ("fastRoamingEnabled", json!(is(&m, "fastRoamingEnabled").unwrap_or(false))), ("enableLED", json!(is(&m, "enableLED").unwrap_or(false)))] {
            body[k] = v;
        }
        let _busy = self.begin(l.as_str())?;
        let r = self.prepared(What::Radio(body))?;
        self.keep_record("radio", id, json!({ "band": word, "channel": was[0], "width": was[1], "power": was[2] }))?;
        let went = self.send(r).await?;
        self.wifi_changed(l);
        let after = self.wifi_house(l, true, false).await.ok().and_then(|h| { let m = merged(h.point(id.as_str())?); let b = m.get(key)?.clone(); Some(["channel", "channelWidth", "transmitPower"].iter().zip(&will).all(|(k, w)| b.get(*k).and_then(plain).as_ref() == Some(w))) });
        let says = match after {
            Some(true) => "OvrC has it. It waits for Apply: until then the house keeps the old one.",
            Some(false) => "OvrC took it, and shows something else. It may have dropped a channel it does not allow. Look again.",
            None => "It was sent, and OvrC does not show it. Look again in a minute.",
        };
        Ok(told(&went, after, says, json!({ "device": id.as_str(), "waits": true, "can_go_back": true })))
    }
    async fn radio_back(&self, t: &Todo, l: &Id, id: &Id, said: Option<String>) -> AreaResult {
        let (_, r) = self.kept_record("radio", id).ok_or_else(|| AreaError::not_found("This computer kept no older channel of this access point."))?;
        let one = |k: &str| text(&r, k);
        self.radio(t, l, id, &one("band").ok_or_else(new)?, [one("channel").as_deref(), one("width").as_deref(), one("power").as_deref()], said).await
    }

    // --------------------------------------------------------------- the networks

    /// Who is on this network now, by name: he drops off.
    async fn on_net(&self, l: &Id, name: &str) -> Option<String> {
        let v = self.clients(&Args::new(json!({ "location": l.as_str() }))).await.ok()?;
        let all: Vec<String> = v["clients"].as_array()?.iter().filter(|c| c["network"].as_str() == Some(name)).map(|c| c["name"].as_str().or(c["maker"].as_str()).unwrap_or("something without a name").to_string()).collect();
        let more = all.len().saturating_sub(8);
        (!all.is_empty()).then(|| format!("On it now: {}{}.", all[..all.len() - more].join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }))
    }
    /// The securities that every one of these access points knows.
    fn check_security(h: &House, points: &[String], guest: bool, security: &str) -> AreaResult<bool> {
        let mut need = true;
        for p in points {
            let row = h.point(p).ok_or_else(|| AreaError::not_found("One of these access points is not in this house any more."))?;
            if !ours(row) {
                return Err(AreaError::unsupported(LOOK));
            }
            let all = securities(row, guest);
            let hit = all.iter().find(|s| s["value"] == security).ok_or_else(|| bad(format!("\"{}\" takes only: {}.", text(row, "deviceName").unwrap_or_default(), all.iter().filter_map(|s| s["value"].as_str()).collect::<Vec<_>>().join(", "))))?;
            need = hit["password"] == true;
        }
        Ok(need)
    }
    fn name_is_free(h: &House, name: &str, but: Option<&Ext>) -> AreaResult<()> {
        let taken = h.nets.iter().chain(&h.guests).any(|n| ours(n) && text(n, "name").as_deref() == Some(name) && n.get("cloudSsidTemplateId").and_then(plain) != but.map(ToString::to_string));
        if taken { Err(AreaError::conflict(format!("There is a network \"{name}\" in this house already."))) } else { Ok(()) }
    }

    async fn net_change(&self, t: &Todo, l: &Id, n: &Ext, set: &Set, said: Option<String>) -> AreaResult {
        let h = self.wifi_house(l, true, true).await?;
        h.can_be_changed()?;
        let (row, guest) = h.net(n)?;
        let told_row = net_told(row, guest);
        if let Some(why) = told_row["why_not"].as_str() {
            return Err(AreaError::conflict(why));
        }
        let open = self.net_open(n).await?;
        let old = net_body(&open, row, l)?;
        let (mut body, mut words, mut warnings) = (old.clone(), Vec::new(), Vec::new());
        let had = text(&old, "ssid").unwrap_or_default();
        let bands_were = bands_of(&old);
        let points_were: Vec<String> = old["devices"].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(str::to_string)).collect();
        let points = set.points.as_ref().map_or_else(|| points_were.clone(), |p| p.iter().map(ToString::to_string).collect());
        let bands = set.bands.clone().unwrap_or_else(|| bands_were.clone());
        let security = set.security.clone().unwrap_or_else(|| text(&old, "security").unwrap_or_default());
        // Who is on it now cannot stay.
        let mut drops = false;
        if let Some(x) = set.name.as_ref().filter(|x| **x != had) {
            Self::name_is_free(&h, x, Some(n))?;
            body["ssid"] = json!(x);
            words.push(format!("its name becomes \"{x}\""));
            drops = true;
        }
        if security != text(&old, "security").unwrap_or_default() || points != points_were {
            let need = Self::check_security(&h, &points, guest, &security)?;
            if need && set.password.is_none() && old.get("password").and_then(Value::as_str).is_none_or(|p| p.len() < 8) {
                return Err(bad("This security needs a password. Give one."));
            }
            if !need {
                if let Some(o) = body.as_object_mut() {
                    o.remove("password");
                }
                warnings.push("Without a password everybody near the house can use this network.".into());
            }
        }
        if security != text(&old, "security").unwrap_or_default() {
            words.push(format!("its security becomes {security}, and not {} any more", text(&old, "security").unwrap_or_default()));
            body["security"] = json!(security);
            drops = true;
        }
        if let Some(p) = set.password.as_ref().filter(|p| old.get("password").and_then(Value::as_str) != Some(p.as_str())) {
            body["password"] = json!(p.as_str());
            words.push("it gets another password".into());
            drops = true;
        }
        if set.bands.is_some() || set.security.is_some() {
            fits(&security, &bands)?;
        }
        if bands != bands_were {
            body["interfaces"] = interfaces(&bands);
            if bands.len() < 2 {
                body["bandSteeringEnabled"] = json!(false);
            }
            words.push(format!("it is on {}, and not on {}", bands_words(&bands), bands_words(&bands_were)));
        }
        if points != points_were {
            let (more, less): (Vec<String>, Vec<String>) = (points.iter().filter(|p| !points_were.contains(p)).cloned().collect(), points_were.iter().filter(|p| !points.contains(p)).cloned().collect());
            if !less.is_empty() && told_row["primary"] == true {
                return Err(AreaError::conflict("This is the first network of the house. OvrC does not let an access point leave it."));
            }
            if !more.is_empty() {
                words.push(format!("{} sends it too", h.point_names(&more)));
            }
            if !less.is_empty() {
                words.push(format!("{} does not send it any more", h.point_names(&less)));
            }
            body["devices"] = json!(points);
        }
        for (k, v, yes, no) in [("enabled", set.on, "it is switched on", "it is switched off"), ("broadcastEnabled", set.shown, "phones show it in their list", "phones do not show it in their list any more")] {
            if let Some(v) = v.filter(|v| old[k] != json!(v)) {
                body[k] = json!(v);
                words.push(if v { yes } else { no }.into());
                drops |= k == "enabled" && !v;
            }
        }
        if let Some(v) = set.apart.filter(|v| old["separationEnabled"] != json!(v)) {
            (body["separationEnabled"], body["clientIsolation"]) = (json!(v), json!(v));
            words.push(if v { "who is on it cannot reach the others on it any more" } else { "who is on it can reach the others on it" }.into());
            if v {
                warnings.push("An app that talks with a device in the house directly then finds nothing on this network.".into());
            }
        }
        let vlan_was = if is(&old["vlan"], "vlanEnable") == Some(true) { number(&old["vlan"], "vlanID").unwrap_or(0) } else { 0 };
        if let Some(v) = set.vlan.filter(|v| *v != vlan_was) {
            body["vlan"] = if v == 0 { json!({ "vlanEnable": false }) } else { json!({ "vlanEnable": true, "vlanID": v }) };
            words.push(if v == 0 { "it leaves its VLAN".into() } else { format!("it goes into VLAN {v}") });
            warnings.push("In another VLAN it only works when the router and every switch on the way know that VLAN too. The devices on it get other addresses.".into());
            drops = true;
        }
        if words.is_empty() {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        if drops {
            warnings.push(format!("After Apply everything on \"{had}\" drops off, and what does not know the new settings stays off: televisions, cameras, thermostats, touch screens. {}", self.on_net(l, &had).await.unwrap_or_default()).trim().to_string());
        }
        if told_row["shared"] == true && drops {
            warnings.push("The owner sees this network in his Control4 app.".into());
        }
        let says = format!("Change the Wi-Fi network \"{had}\" at {}: {}? {WAITS} Type \"{had}\" to go on.", h.place, words.join("; "));
        self.send_net(t, l, had.clone(), Some(n), (old, body), says, warnings, said).await
    }

    /// Ask, keep the old one, send the whole network, read it again.
    #[allow(clippy::too_many_arguments)]
    async fn send_net(&self, t: &Todo, l: &Id, label: String, n: Option<&Ext>, (old, body): (Value, Value), says: String, warnings: Vec<String>, said: Option<String>) -> AreaResult {
        self.ask_wifi(t, &said, &label, &says, warnings, Some(label.clone()))?;
        let _busy = self.begin(l.as_str())?;
        let r = self.prepared(What::Net { body: body.clone(), new: n.is_none() })?;
        if !old.is_null() {
            self.keep_net(l, &label, &old).await?;
        }
        let went = self.send(r).await?;
        self.wifi_changed(l);
        let after = match n {
            Some(n) => match self.net_open(n).await {
                Ok(open) => { let m = merged(&open); let on = |k: &str| old.get(k) != body.get(k); Some(body.as_object().into_iter().flatten().filter(|(k, _)| on(k) && *k != "devices" && *k != "isPrimary").all(|(k, v)| m.get(k.as_str()).is_some_and(|x| if k == "ssid" || k == "password" { v == x } else { covers(v, x) })) && (!on("devices") || same_points(&open, &body))) }
                Err(_) => None,
            },
            None => self.wifi_house(l, true, true).await.ok().map(|h| h.nets.iter().chain(&h.guests).any(|x| text(x, "name") == text(&body, "ssid"))),
        };
        let says = match after {
            Some(true) => "OvrC has it. It waits for Apply: until then the house keeps the old one.",
            Some(false) => "OvrC took it, and does not show it like this yet. Look again before you repeat it.",
            None => "It was sent, and OvrC does not show it now. Look again in a minute.",
        };
        Ok(told(&went, after, says, json!({ "location": l.as_str(), "waits": true, "can_go_back": !old.is_null() })))
    }

    async fn net_new(&self, t: &Todo, l: &Id, set: &Set, guest: Option<[Ipv4Addr; 4]>, said: Option<String>) -> AreaResult {
        let h = self.wifi_house(l, true, true).await?;
        h.can_be_changed()?;
        let (Some(name), Some(security), Some(bands), Some(points)) = (&set.name, &set.security, &set.bands, &set.points) else { return Err(new()) };
        Self::name_is_free(&h, name, None)?;
        fits(security, bands)?;
        let points: Vec<String> = points.iter().map(ToString::to_string).collect();
        let need = Self::check_security(&h, &points, guest.is_some(), security)?;
        if need && set.password.is_none() {
            return Err(bad("This security needs a password. Give one."));
        }
        let apart = set.apart.unwrap_or(guest.is_some());
        let vlan = set.vlan.unwrap_or(0);
        let mut body = json!({
            "bandSteeringEnabled": false, "broadcastEnabled": set.shown.unwrap_or(true), "devices": points, "enabled": true, "fastRoamingEnabled": false, "interfaces": interfaces(bands), "locationId": l.as_str(), "ofdm": false, "security": security, "ssid": name,
            "isC4SharedSSID": false, "clientIsolation": apart, "separationEnabled": apart, "vlan": if vlan == 0 { json!({ "vlanEnable": false }) } else { json!({ "vlanEnable": true, "vlanID": vlan }) }, "mlo": false, "traffic_shaping": { "enabled": false }, "isPrimary": false, "wifi6": true,
        });
        if let (true, Some(p)) = (need, &set.password) {
            body["password"] = json!(p.as_str());
        }
        if let Some([gateway, mask, from, to]) = guest {
            for (k, v) in [("isGuestNetwork", json!(true)), ("guestEnabled", json!(true)), ("gatewayIp", json!(gateway.to_string())), ("subnetMask", json!(mask.to_string())), ("startingIp", json!(from.to_string())), ("endingIp", json!(to.to_string()))] {
                body[k] = v;
            }
        }
        let mut warnings = Vec::new();
        if !need {
            warnings.push("Without a password everybody near the house can use this network.".into());
        }
        if vlan != 0 {
            warnings.push("In a VLAN of its own it only works when the router and every switch on the way know that VLAN too.".into());
        }
        let says = format!("Make the {}Wi-Fi network \"{name}\" at {}, with {security}, on {}, sent by {}? {WAITS} Type \"{name}\" to go on.", if guest.is_some() { "guest " } else { "" }, h.place, bands_words(bands), h.point_names(&points));
        self.send_net(t, l, name.clone(), None, (Value::Null, body), says, warnings, said).await
    }

    async fn net_gone(&self, t: &Todo, l: &Id, n: &Ext, said: Option<String>) -> AreaResult {
        let h = self.wifi_house(l, true, true).await?;
        h.can_be_changed()?;
        let (row, guest) = h.net(n)?;
        let r = net_told(row, guest);
        if r["primary"] == true {
            return Err(AreaError::conflict("This is the first network of the house, and OvrC does not delete that one. It can be switched off."));
        }
        if let Some(why) = r["why_not"].as_str() {
            return Err(AreaError::conflict(why));
        }
        let old = net_body(&self.net_open(n).await?, row, l)?;
        let had = text(&old, "ssid").unwrap_or_default();
        let warnings = vec![format!("After Apply everything on it is without Wi-Fi. {}", self.on_net(l, &had).await.unwrap_or_default()).trim().to_string(), "The old settings are kept on this computer, so the network can be made again with the same name and password.".into()];
        let says = format!("Delete the Wi-Fi network \"{had}\" at {}? {WAITS} Type \"{had}\" to go on.", h.place);
        self.ask_wifi(t, &said, &had, &says, warnings, Some(had.clone()))?;
        let _busy = self.begin(l.as_str())?;
        let ready = self.prepared(What::NetGone(n.clone()))?;
        self.keep_net(l, &had, &old).await?;
        let went = self.send(ready).await?;
        self.wifi_changed(l);
        let after = self.wifi_house(l, true, true).await.ok().map(|h| h.net(n).map_or(true, |x| is(x.0, "isPendingDelete") == Some(true)));
        let says = if after == Some(true) { "It goes away at the next Apply. Until then the house keeps it." } else { "It was sent, and OvrC does not show it as deleted yet. Look again before you repeat it." };
        Ok(told(&went, after, says, json!({ "location": l.as_str(), "waits": true, "can_go_back": true })))
    }

    /// The network as it was before the last change from this computer; made anew when it is gone.
    async fn net_back(&self, t: &Todo, l: &Id, said: Option<String>) -> AreaResult {
        let k = self.kept_net(l).await.ok_or_else(|| AreaError::not_found("This computer kept no older Wi-Fi network of this house."))?;
        let h = self.wifi_house(l, true, true).await?;
        h.can_be_changed()?;
        let n = k.body.get("cloudSsidTemplateId").and_then(plain).and_then(|n| Ext::new(&n).ok()).ok_or_else(new)?;
        let there = h.net(&n).ok().filter(|x| is(x.0, "isPendingDelete") != Some(true));
        let when = super::router::when(k.at);
        match there {
            Some((row, _)) => {
                let now = net_body(&self.net_open(&n).await?, row, l)?;
                if now == k.body {
                    return Ok(json!({ "sent": false, "done": true, "says": "It is as it was already." }));
                }
                let is_now = text(&now, "ssid").unwrap_or_default();
                let says = format!("Put the Wi-Fi network \"{is_now}\" at {} back as it was before the last change from this computer ({when}), with its old name \"{}\", its old password and everything else? {WAITS} Type \"{is_now}\" to go on.", h.place, k.name);
                self.send_net(t, l, is_now, Some(&n), (now, k.body), says, Vec::new(), said).await
            }
            None => {
                Self::name_is_free(&h, &k.name, Some(&n))?;
                let mut body = k.body.clone();
                if let Some(o) = body.as_object_mut() {
                    o.remove("cloudSsidTemplateId");
                }
                let says = format!("Make the Wi-Fi network \"{}\" at {} again as it was ({when}), with the same password? {WAITS} Type \"{}\" to go on.", k.name, h.place, k.name);
                self.send_net(t, l, k.name, None, (Value::Null, body), says, Vec::new(), said).await
            }
        }
    }

    // --------------------------------------------------------------- Apply, channels, the owner's app

    /// Sends everything that waits for this house, whoever left it there.
    async fn wifi_apply(&self, t: &Todo, l: &Id, said: Option<String>) -> AreaResult {
        let h = self.wifi_house(l, true, true).await?;
        h.can_be_changed()?;
        let waiting = h.waiting();
        if waiting.is_empty() && h.state.waits != Some(true) {
            return Ok(json!({ "sent": false, "done": true, "says": "Nothing waits. The house has everything already." }));
        }
        let list = if waiting.is_empty() { "OvrC says that something waits and does not show what.".to_string() } else { format!("This is what waits: {}.", waiting.join("; ")) };
        let says = format!("Send the Wi-Fi settings to the house at {} now? {list} The Wi-Fi of the whole house is gone for about a minute, longer on channels that listen for radar first. Type \"{}\" to go on.", h.place, h.place.name);
        let warnings = vec!["It sends everything that waits, also what a colleague changed on OvrC's page.".into(), "OvrC says: changes that wait on an access point's own page are sent along.".into()];
        self.ask_wifi(t, &said, &h.place.name.clone(), &says, warnings, Some(h.place.name.clone()))?;
        let _busy = self.begin(l.as_str())?;
        let went = self.send(self.prepared(What::WifiApply(l.clone()))?).await?;
        self.wifi_changed(l);
        let after = self.wifi_house(l, true, true).await.ok();
        let done = after.as_ref().and_then(|h| (!h.state.pushing && h.waiting().is_empty() && h.state.waits != Some(true)).then_some(true));
        let says = if done == Some(true) { "The house has the new settings." } else { "OvrC sends it to the house now. That takes a minute or two. Look again then: \"Apply failed\" would stand beside a network that did not take it." };
        Ok(told(&went, done, says, json!({ "location": l.as_str(), "applying": after.is_some_and(|h| h.state.pushing) })))
    }

    async fn wifi_best(&self, t: &Todo, l: &Id, said: Option<String>) -> AreaResult {
        let h = self.wifi_house(l, true, false).await?;
        if h.state.pushing {
            return h.can_be_changed().map(|()| Value::Null);
        }
        let on: Vec<String> = h.points.iter().filter(|p| is(p, "connected") == Some(true)).filter_map(|p| text(p, "deviceId")).collect();
        if on.is_empty() {
            return Err(AreaError::conflict("No access point of this house answers OvrC right now."));
        }
        let says = format!("Let OvrC look for the best channels at {} now, for {}? While they look and change, the Wi-Fi there can be gone for some minutes.", h.place, h.point_names(&on));
        self.ask_wifi(t, &said, &h.place.name.clone(), &says, vec!["Channels that were set by hand can be other ones after that.".into()], None)?;
        let _busy = self.begin(l.as_str())?;
        let went = self.send(self.prepared(What::BestChannels(l.clone()))?).await?;
        self.wifi_changed(l);
        let runs = soft(self.ask(Call::WifiJob(l.clone()), Tries::Once).await.map_err(AreaError::from))?.and_then(|j| is(layer(&j), "isChannelOptimizationInProgress"));
        Ok(told(&went, None, if runs == Some(true) { "OvrC looks for them now. Look again in some minutes." } else { "It was sent. Look at the channels in some minutes." }, json!({ "location": l.as_str(), "runs": runs })))
    }

    async fn wifi_share(&self, t: &Todo, l: &Id, n: &Ext, said: Option<String>) -> AreaResult {
        let h = self.wifi_house(l, true, true).await?;
        h.can_be_changed()?;
        let (row, guest) = h.net(n)?;
        let r = net_told(row, guest);
        if let Some(why) = r["why_not"].as_str() {
            return Err(AreaError::conflict(why));
        }
        let (had, f) = (text(row, "name").unwrap_or_default(), text(row, "deviceFamily").unwrap_or_default());
        if r["shared"] == true {
            return Ok(json!({ "sent": false, "done": true, "says": "The owner sees it in his Control4 app already." }));
        }
        let other = h.nets.iter().chain(&h.guests).find(|x| is(x, "isC4SharedSSID") == Some(true)).and_then(|x| text(x, "name"));
        let says = format!("Show the network \"{had}\" at {} in the Control4 app and on the touch screens of the house, with its name, its password and a code to scan?{}", h.place, other.map(|o| format!(" It takes the place of \"{o}\": only one can be shown.")).unwrap_or_default());
        self.ask_wifi(t, &said, &had, &says, vec!["Everybody who can use the app or a touch screen of this house then sees the password.".into()], None)?;
        let _busy = self.begin(l.as_str())?;
        let went = self.send(self.prepared(What::NetShared { net: n.clone(), location: l.clone(), family: if f == "AXMIXED" { "AX".into() } else { f } })?).await?;
        self.wifi_changed(l);
        let after = self.wifi_house(l, true, true).await.ok().and_then(|h| h.net(n).ok().map(|x| is(x.0, "isC4SharedSSID") == Some(true)));
        Ok(told(&went, after, if after == Some(true) { "The owner sees it in his Control4 app." } else { "It was sent, and OvrC does not show it yet. Look again before you repeat it." }, json!({ "location": l.as_str() })))
    }

    // --------------------------------------------------------------- groups of phones that can be paused

    async fn customer_of(&self, l: &Id) -> AreaResult<Id> {
        let all = self.all_customers(false).await?;
        let c = all.list.iter().find(|c| c.locations.iter().any(|x| x.id == l.as_str())).ok_or_else(|| AreaError::not_found("OvrC does not show this house in your account."))?;
        Id::new(&c.id)
    }
    async fn groups(&self, l: &Id) -> AreaResult<Vec<Value>> {
        let c = self.customer_of(l).await?;
        let v = self.ask(Call::Profiles(c), Tries::Once).await.map_err(AreaError::from)?;
        Ok(match &v {
            Value::Array(a) => a.clone(),
            v => rows(v, &["items"])?.clone(),
        })
    }
    /// The groups of phones and tablets the owner made in his OvrC app ("wireless profiles").
    pub(super) async fn wifi_groups(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        self.refuse_shared(Some(&l), None, false).await?;
        let all: Vec<Value> = self.groups(&l).await?.iter().map(|g| json!({ "group": g.get("wirelessProfileId").and_then(plain), "name": text(g, "name"), "paused": text(g, "status").map(|s| s == "PAUSED"), "devices": g.get("devices").and_then(Value::as_array).map(Vec::len) })).collect();
        Ok(json!({ "at": now(), "groups": all, "says": if all.is_empty() { "This customer has no groups. He makes them in his OvrC Home app: the tablets of the children, for example." } else { "Groups of phones and tablets. A paused group has no Wi-Fi." } }))
    }
    async fn group_pause(&self, t: &Todo, l: &Id, g: &Ext, on: bool, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let find = |all: Vec<Value>| all.into_iter().find(|x| x.get("wirelessProfileId").and_then(plain).as_deref() == Some(g.to_string().as_str()));
        let row = find(self.groups(l).await?).ok_or_else(|| AreaError::not_found("OvrC does not have this group any more. Look again."))?;
        let paused = |r: &Value| text(r, "status").map(|s| s == "PAUSED");
        if paused(&row) == Some(on) {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        let (n, many) = (text(&row, "name").unwrap_or_default(), row.get("devices").and_then(Value::as_array).map_or(0, Vec::len));
        let says = if on { format!("Pause the group \"{n}\" of {}? Its {many} device{} have no Wi-Fi until somebody lets them again.", place.customer, if many == 1 { "" } else { "s" }) } else { format!("Let the group \"{n}\" of {} use the Wi-Fi again?", place.customer) };
        self.ask_wifi(t, &said, &n, &says, Vec::new(), None)?;
        let _busy = self.begin(l.as_str())?;
        let went = self.send(self.prepared(What::Pause { profile: g.clone(), on })?).await?;
        let after = self.groups(l).await.ok().and_then(find).and_then(|r| paused(&r)).map(|p| p == on);
        Ok(told(&went, after, match after { Some(true) if on => "The group is paused.", Some(true) => "The group has Wi-Fi again.", _ => "It was sent, and OvrC does not show it yet. Look again before you repeat it." }, json!({ "location": l.as_str() })))
    }
}

/// The access points of a network are the ones that were sent, in any order.
fn same_points(open: &Value, body: &Value) -> bool {
    let mut a: Vec<String> = open["devices"].as_array().into_iter().flatten().filter_map(|d| text(d, "deviceId")).collect();
    let mut b: Vec<String> = body["devices"].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(str::to_string)).collect();
    (a.sort(), b.sort());
    a == b
}
