//! Customers, locations, devices, notifications, and which of them is the house of the open project.
//! Any field of OvrC can be missing: then it is "not known", never "no" and never 0.

use crate::way::Tries;
use crate::wire::{Call, Id, Kind, Trouble, CUSTOMERS, NOTICES};
use crate::{now, soft, write_private, Desk, Got, KEY};
use c4_ctx::c4_core::item_type;
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

/// How old an answer may be, in seconds.
const CUSTOMERS_TTL: u64 = 30 * 60;
const DEVICES_TTL: u64 = 60;
pub const DEVICE_TTL: u64 = 20;
const NOTICES_TTL: u64 = 60;
const ROOMS_TTL: u64 = 30 * 60;

pub struct Location {
    pub id: String,
    pub name: String,
    pub address: Option<String>,
    pub offline: Option<i64>,
}
pub struct Customer {
    pub id: String,
    pub name: String,
    pub locations: Vec<Location>,
    /// OvrC says in so many words that he has no location at all. A list that is missing says nothing.
    pub empty: bool,
    pub online: Option<i64>,
    pub offline: Option<i64>,
    /// His names, phone and email as OvrC has them: what a change has to send back whole.
    pub card: Value,
    /// He belongs to another dealer, who lets you in.
    pub shared: bool,
    /// How many locations OvrC counts.
    pub total: Option<i64>,
}
pub struct Customers {
    pub at: u64,
    pub list: Vec<Customer>,
}

// ------------------------------------------------------------------- reading fields

/// A text that says something.
pub fn text(v: &Value, k: &str) -> Option<String> {
    match v.get(k)? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
pub fn number(v: &Value, k: &str) -> Option<i64> {
    v.get(k)?.as_i64()
}
/// The rows of an answer: under one of these names, or the answer itself.
pub fn rows<'a>(v: &'a Value, names: &[&str]) -> AreaResult<&'a Vec<Value>> {
    names.iter().find_map(|n| v.get(*n)?.as_array()).or(v.as_array()).ok_or_else(|| Trouble::new(Kind::Strange).into())
}
/// So many rows came as the answer says there are. A count that is higher means that something is missing.
pub fn all_there(v: &Value, rows: usize) -> bool {
    ["totalCount", "total", "count"].iter().filter_map(|k| number(v, k)).all(|n| n <= rows as i64)
}
/// Milliseconds since 1970, from a text, from seconds or from milliseconds.
pub fn time(v: Option<&Value>) -> Option<u64> {
    match v? {
        Value::String(s) => {
            let t = chrono::DateTime::parse_from_rfc3339(s).map(|t| t.timestamp_millis()).ok();
            t.or_else(|| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok().map(|t| t.and_utc().timestamp_millis())).and_then(|t| u64::try_from(t).ok())
        }
        Value::Number(n) => n.as_u64().filter(|n| *n > 0).map(|n| if n < 100_000_000_000 { n * 1000 } else { n }),
        _ => None,
    }
}
/// A street, written as one text or in parts.
fn address(v: &Value) -> Option<String> {
    let v = v.get("address")?;
    if let Value::String(s) = v {
        return Some(s.trim().to_string()).filter(|s| !s.is_empty());
    }
    let parts: Vec<String> = ["street", "address1", "address2", "line1", "line2", "city", "state", "zip", "postalCode"].iter().filter_map(|k| text(v, k)).collect();
    Some(parts.join(", ")).filter(|s| !s.is_empty())
}
/// The twelve digits of a MAC address.
pub fn mac(s: &str) -> Option<String> {
    let m: String = s.chars().filter(|c| !matches!(c, ':' | '-' | '.' | ' ')).collect::<String>().to_ascii_uppercase();
    (m.len() == 12 && m.bytes().all(|b| b.is_ascii_hexdigit())).then_some(m)
}
pub fn macs_of(v: &Value) -> HashSet<String> {
    let one = ["macAddress", "activeMacAddress"].iter().filter_map(|k| v.get(*k)?.as_str());
    let more = v.get("macAddresses").and_then(Value::as_array).into_iter().flatten().filter_map(|m| m.as_str().or_else(|| m.get("macAddress")?.as_str()));
    one.chain(more).filter_map(mac).collect()
}

/// `yes`, `no` or `unknown`, in words, from whom and when.
pub fn state(is: Option<bool>, says: &str, from: &str, at: u64) -> Value {
    json!({ "is": match is { Some(true) => "yes", Some(false) => "no", None => "unknown" }, "says": says, "from": from, "at": at })
}

/// A device in an answer: the answer itself, or inside of one more layer.
pub fn one_device(v: &Value) -> &Value {
    ["item", "device", "data"].iter().find_map(|k| v.get(*k).filter(|x| x.get("deviceId").is_some())).unwrap_or(v)
}

/// How a device is reached. `connected` is never used: it is false for STATE3 too.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Online,
    /// The cloud sees it, the hub in the house does not.
    CloudOnly,
    /// The hub sees it, it has no line to the cloud.
    HubOnly,
    Gone,
    Unknown,
}
impl Line {
    pub fn of(v: &Value) -> Line {
        match v.get("connectionState").and_then(Value::as_str) {
            Some("STATE1") => Line::Online,
            Some("STATE2") => Line::CloudOnly,
            Some("STATE3") => Line::HubOnly,
            Some("STATE4") => Line::Gone,
            _ => Line::Unknown,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Line::Online => "online",
            Line::CloudOnly | Line::HubOnly => "limited",
            Line::Gone => "offline",
            Line::Unknown => "unknown",
        }
    }
    pub fn says(self) -> &'static str {
        match self {
            Line::Online => "Online",
            Line::CloudOnly => "Limited: OvrC sees it, the hub in the house does not",
            Line::HubOnly => "Limited: the hub sees it, but it has no line to OvrC",
            Line::Gone => "No answer",
            Line::Unknown => "Not checked",
        }
    }
}

/// What it is, in OvrC's word and in a plain one.
pub fn kind(v: &Value) -> (String, String) {
    let t = text(v, "type").unwrap_or_default().to_ascii_uppercase();
    let name = match t.as_str() {
        "WAP" => "Access point",
        "WATTBOX" => "WattBox",
        "SWITCH" => "Switch",
        "CONTROL4" => "Control4",
        "ROUTER_HUB" => "Router",
        "CAMERA" => "Camera",
        "NVR" => "Recorder",
        "DOORBELL" => "Doorbell",
        "AMPLIFIER" | "TRIADAMP" => "Amplifier",
        "MATRIX" => "Matrix",
        _ => {
            let c = v.get("categories").and_then(|c| c.get(0)).and_then(|c| text(c, "name"));
            return (if t.is_empty() { "OTHER".into() } else { t }, c.unwrap_or_else(|| "Other".into()));
        }
    };
    (t, name.into())
}

pub fn name(v: &Value) -> String {
    text(v, "name").or_else(|| text(v, "deviceName")).or_else(|| text(v, "model")).unwrap_or_else(|| "Device without a name".into())
}
/// OvrC's own gear, and not something the hub only saw.
pub fn mine(v: &Value) -> bool {
    text(v, "class").is_none_or(|c| c.eq_ignore_ascii_case("OVRC"))
}
pub fn at_address(v: &Value) -> Option<String> {
    text(v, "lanAddress").or_else(|| text(v, "ipAddress"))
}
/// A Control4 controller, and not another thing of Control4.
pub fn is_controller(v: &Value) -> bool {
    kind(v).0 == "CONTROL4" && (text(v, "c4ControllerRole").is_some() || v.get("c4").is_some_and(Value::is_object))
}

fn row(v: &Value, rooms: &HashMap<String, String>) -> Value {
    let (k, kind_name) = kind(v);
    let line = Line::of(v);
    json!({
        "id": text(v, "deviceId"),
        "name": name(v),
        "kind": k,
        "kind_name": kind_name,
        "brand": text(v, "brand"),
        "model": text(v, "model"),
        "room": text(v, "roomId").and_then(|r| rooms.get(&r).cloned()),
        "address": at_address(v),
        "mac": text(v, "activeMacAddress").or_else(|| text(v, "macAddress")),
        "firmware": text(v, "firmware"),
        "update": v.get("isFirmwareUpdateAvailable") == Some(&json!(true)),
        "state": line.key(),
        "state_says": line.says(),
        "last_seen": time(v.get("lastSeenTime")),
        "mine": mine(v),
    })
}

/// Every word of `search` somewhere in `texts`.
fn fits(words: &[String], texts: &[&str]) -> bool {
    let all = texts.join(" ").to_lowercase();
    words.iter().all(|w| all.contains(w.as_str()))
}

const HUB_DOWN: &str = "The hub of this house does not answer, so OvrC knows nothing new about its devices.";

/// What the header of a location says: is the hub online, the router, and which device is the hub.
pub struct Header {
    pub hub: Value,
    pub router: Value,
    pub hub_device: Option<String>,
}

/// The names that belong to a location.
#[derive(Clone)]
pub struct Place {
    pub customer: String,
    pub id: String,
    pub name: String,
}
impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}, {}", self.customer, self.name)
    }
}

impl Desk {
    pub async fn all_customers(&self, again: bool) -> AreaResult<Arc<Customers>> {
        let key = format!("{KEY}:{}:customers", self.turn);
        if again {
            self.ctx.invalidate(&key);
        }
        self.ctx
            .cached(&key, Duration::from_secs(CUSTOMERS_TTL), || async {
                let (at, mut list, mut seen) = (now(), Vec::new(), HashSet::new());
                for page in 0..50 {
                    let v = self.ask(Call::Customers { offset: page * CUSTOMERS }, Tries::Patient).await?;
                    let rows = rows(&v, &["items", "customers", "data"])?;
                    let before = list.len();
                    for c in rows {
                        let Some(id) = text(c, "customerId").filter(|i| seen.insert(i.clone())) else { continue };
                        let locations = c.get("locations").and_then(Value::as_array).into_iter().flatten().filter_map(|l| {
                            Some(Location { id: text(l, "locationId")?, name: text(l, "name").unwrap_or_else(|| "Location without a name".into()), address: address(l), offline: number(l, "offlineDeviceCount") })
                        });
                        let none = c.get("locations").and_then(Value::as_array).is_some_and(Vec::is_empty);
                        list.push(Customer {
                            id,
                            empty: none && number(c, "totalLocations").unwrap_or(0) == 0,
                            total: number(c, "totalLocations"),
                            name: text(c, "name").or_else(|| text(c, "displayAs")).unwrap_or_else(|| "Customer without a name".into()),
                            locations: locations.collect(),
                            online: number(c, "onlineDeviceCount"),
                            offline: number(c, "offlineDeviceCount"),
                            card: ["firstName", "lastName", "businessName", "displayAs", "email", "phone"].iter().filter_map(|k| Some((k.to_string(), c.get(*k)?.clone()))).collect::<serde_json::Map<_, _>>().into(),
                            shared: c.get("isSharedIn") == Some(&json!(true)),
                        });
                    }
                    // Rows, and not one of them has what every customer has.
                    if !rows.is_empty() && list.is_empty() {
                        return Err(Trouble::new(Kind::Strange).into());
                    }
                    // The same page again would go on for ever.
                    if rows.len() < CUSTOMERS || list.len() == before {
                        break;
                    }
                }
                list.sort_by_key(|c| c.name.to_lowercase());
                Ok(Customers { at, list })
            })
            .await
    }

    pub async fn place(&self, location: &Id) -> AreaResult<Place> {
        let all = self.all_customers(false).await?;
        all.list
            .iter()
            .find_map(|c| {
                let l = c.locations.iter().find(|l| l.id == location.as_str())?;
                Some(Place { customer: c.name.clone(), id: l.id.clone(), name: l.name.clone() })
            })
            .ok_or_else(|| AreaError::not_found("OvrC does not show this location in your account."))
    }

    pub async fn customers(&self, a: &Args) -> AreaResult {
        let words: Vec<String> = a.str_or("search", "")?.to_lowercase().split_whitespace().map(str::to_string).collect();
        let all = self.all_customers(a.bool_or("again", false)?).await?;
        let mut out = Vec::new();
        for c in &all.list {
            // The words fit the customer: all locations. Else only the locations they fit.
            let whole = fits(&words, &[&c.name]);
            let l: Vec<Value> = c
                .locations
                .iter()
                .filter(|l| whole || fits(&words, &[&c.name, &l.name, l.address.as_deref().unwrap_or("")]))
                .map(|l| json!({ "id": l.id, "name": l.name, "address": l.address, "offline": l.offline }))
                .collect();
            if whole || !l.is_empty() {
                out.push(json!({ "id": c.id, "name": c.name, "locations": l, "online": c.online, "offline": c.offline, "shared": c.shared }));
            }
        }
        Ok(json!({ "at": all.at, "customers": out }))
    }

    pub async fn header(&self, location: &Id, again: bool) -> AreaResult<Header> {
        let g = soft(self.got(&format!("header:{location}"), DEVICES_TTL, again, Call::LocationHeader(location.clone()), Tries::Once).await)?;
        let (at, v) = g.as_ref().map_or((now(), &Value::Null), |g| (g.at, &g.v));
        let v = ["item", "location", "data"].iter().find_map(|k| v.get(*k).filter(|x| x.is_object())).unwrap_or(v);
        let one = |k: &str, off: &str| {
            let is = v.get(k).and_then(Value::as_bool);
            state(is, match is { Some(true) => "Online", Some(false) => off, None => "Not known" }, "OvrC", at)
        };
        Ok(Header { hub: one("isHubOnline", HUB_DOWN), router: one("isRouterOnline", "No answer"), hub_device: text(v, "hubDeviceId") })
    }

    pub async fn locations(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("customer")?)?;
        let all = self.all_customers(false).await?;
        let c = all.list.iter().find(|c| c.id == id.as_str()).ok_or_else(|| AreaError::not_found("OvrC does not show this customer in your account."))?;
        let mut out = Vec::new();
        for (i, l) in c.locations.iter().enumerate() {
            // One request for each: a customer with very many locations gets the first ones checked.
            let h = match Id::new(&l.id) {
                Ok(id) if i < 25 => self.header(&id, false).await?,
                _ => Header { hub: state(None, "Not checked", "OvrC", now()), router: state(None, "Not checked", "OvrC", now()), hub_device: None },
            };
            out.push(json!({ "id": l.id, "name": l.name, "address": l.address, "offline": l.offline, "hub": h.hub, "router": h.router }));
        }
        Ok(json!({ "customer": { "id": c.id, "name": c.name }, "locations": out }))
    }

    /// The device list of a location, as OvrC gives it.
    pub async fn device_rows(&self, location: &Id, again: bool) -> AreaResult<Arc<Got>> {
        let g = self.got(&format!("devices:{location}"), DEVICES_TTL, again, Call::Devices(location.clone()), Tries::Patient).await?;
        rows(&g.v, &["items"])?;
        Ok(g)
    }

    pub async fn rooms(&self, location: &Id) -> AreaResult<HashMap<String, String>> {
        let g = soft(self.got(&format!("rooms:{location}"), ROOMS_TTL, false, Call::Rooms(location.clone()), Tries::Once).await)?;
        let list = g.as_ref().and_then(|g| rows(&g.v, &["items", "rooms"]).ok());
        Ok(list.into_iter().flatten().filter_map(|r| Some((text(r, "id").or_else(|| text(r, "roomId"))?, text(r, "name")?))).collect())
    }

    pub async fn devices(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        let again = a.bool_or("again", false)?;
        let place = self.place(&l).await?;
        let g = self.device_rows(&l, again).await?;
        let head = self.header(&l, again).await?;
        let rooms = self.rooms(&l).await?;
        let (mut own, mut found) = (Vec::new(), Vec::new());
        for v in rows(&g.v, &["items"])? {
            self.seen(v);
            if mine(v) { own.push(row(v, &rooms)) } else { found.push(row(v, &rooms)) }
        }
        Ok(json!({ "at": g.at, "location": { "id": place.id, "name": place.name, "customer": place.customer }, "hub": head.hub, "devices": own, "found": found }))
    }

    /// A restarted device was gone and is back: it may be restarted again.
    pub fn seen(&self, v: &Value) {
        let Some(id) = text(v, "deviceId") else { return };
        let mut all = self.engine.restarted.lock().unwrap();
        let Some(r) = all.get_mut(&id) else { return };
        match Line::of(v) {
            Line::Gone => r.1 = true,
            Line::Online if r.1 => drop(all.remove(&id)),
            _ => {}
        }
    }

    /// The details of one device. `fresh`: asked now, for a decision.
    pub async fn details(&self, id: &Id, fresh: bool) -> AreaResult<Arc<Got>> {
        let g = self.got(&format!("detail:{id}"), DEVICE_TTL, fresh, Call::Device(id.clone()), Tries::Patient).await?;
        let v = one_device(&g.v);
        if text(v, "deviceId").as_deref() != Some(id.as_str()) {
            return Err(Trouble::new(Kind::Strange).into());
        }
        self.seen(v);
        Ok(if std::ptr::eq(v, &g.v) { g } else { Arc::new(Got { at: g.at, v: v.clone() }) })
    }

    /// Where a device stands. Without the names of the house nobody is asked anything about it.
    pub async fn place_of(&self, v: &Value) -> AreaResult<Place> {
        let l = text(v, "locationId").and_then(|l| Id::new(&l).ok()).ok_or_else(|| AreaError::conflict("OvrC did not say in which location this device is, so nothing was sent."))?;
        self.place(&l).await
    }

    pub async fn device(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("id")?)?;
        let g = self.details(&id, false).await?;
        let v = &g.v;
        let l = text(v, "locationId").and_then(|l| Id::new(&l).ok());
        let rooms = match &l {
            Some(l) => self.rooms(l).await?,
            None => HashMap::new(),
        };
        let mut room_list: Vec<(&String, &String)> = rooms.iter().collect();
        room_list.sort_by_key(|r| r.1.to_lowercase());
        let room_list: Vec<Value> = room_list.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
        let mut hub = Value::Null;
        if let Some(h) = text(v, "parentHubDeviceId") {
            let list = match &l {
                Some(l) => soft(self.device_rows(l, false).await)?,
                None => None,
            };
            let n = list.as_ref().and_then(|g| rows(&g.v, &["items"]).ok()?.iter().find(|r| text(r, "deviceId").as_deref() == Some(&h)).map(name));
            hub = json!({ "id": h, "name": n });
        }
        let (mut can, mut why) = (json!({ "restart": true, "outlets": true, "register": true }), json!({}));
        let mut no = |what: &str, says: Option<String>| {
            if let Some(s) = says {
                can[what] = json!(false);
                why[what] = json!(s);
            }
        };
        no("restart", crate::power::why_not_restart(v).map(str::to_string));
        no("outlets", (kind(v).0 != "WATTBOX").then(|| "Only a WattBox has outlets.".into()));
        let mut controller = Value::Null;
        if is_controller(v) {
            if let Some(l) = &l {
                let c = self.look_at(l, &id, false).await?;
                no("register", c.why_not());
                controller = c.told();
            } else {
                no("register", Some("OvrC did not say in which location this controller is.".into()));
            }
        } else {
            no("register", Some("Only a Control4 controller can be registered.".into()));
        }
        let mut all: Vec<String> = macs_of(v).into_iter().collect();
        all.sort();
        Ok(json!({
            "device": row(v, &rooms),
            "location": l.as_ref().map(Id::as_str),
            "note": text(v, "notes"),
            // Whether OvrC tells you when it goes down. `null`: it does not say.
            "bell": v.get("hasNotificationsEnabled").and_then(Value::as_bool),
            "room_id": text(v, "roomId"),
            "rooms": room_list,
            "web": crate::takeover::web_pages(v).iter().map(|w| json!({ "port": w.port, "protocol": w.protocol })).collect::<Vec<_>>(),
            "unit": crate::takeover::behind(v),
            "serial": text(v, "serialNumber"),
            "first_seen": time(v.get("firstSeenTime")),
            "macs": all,
            "hub": hub,
            "can": can,
            "why_not": why,
            "controller": controller,
        }))
    }

    pub async fn notifications(&self, a: &Args) -> AreaResult {
        let l = a.opt_str("location")?.map(Id::new).transpose()?;
        let open = a.bool_or("open", false)?;
        let key = format!("{KEY}:{}:notices", self.turn);
        let all: Arc<(u64, Vec<Value>)> = self
            .ctx
            .cached(&key, Duration::from_secs(NOTICES_TTL), || async {
                let (at, mut out, mut seen) = (now(), Vec::new(), HashSet::new());
                for page in 0..10 {
                    let v = self.ask(Call::Notifications { offset: page * NOTICES }, Tries::Patient).await?;
                    let rows = rows(&v, &["items", "notifications"])?;
                    let before = seen.len();
                    for r in rows {
                        if seen.insert(text(r, "referenceId").unwrap_or_else(|| r.to_string())) {
                            out.extend(outage(r));
                        }
                    }
                    if rows.len() < NOTICES || seen.len() == before {
                        break;
                    }
                }
                Ok((at, out))
            })
            .await?;
        let items: Vec<&Value> = all.1.iter().filter(|i| l.as_ref().is_none_or(|l| i["location"] == l.as_str()) && (!open || i["up_at"].is_null())).collect();
        Ok(json!({ "at": all.0, "days": 14, "items": items }))
    }
}

/// One outage: when it went down, and when it came back (`null`: still down).
fn outage(r: &Value) -> Option<Value> {
    let events = r.get("events").and_then(Value::as_array)?;
    let of = |t: &str| events.iter().filter(|e| e.get("type").and_then(Value::as_str) == Some(t)).collect::<Vec<_>>();
    let when = |l: &[&Value]| l.iter().filter_map(|e| time(e.get("timestamp"))).collect::<Vec<_>>();
    let (down, up) = (of("STATE4"), of("STATE1"));
    let e = down.first().or(up.first()).copied().or(events.first())?;
    let (down_at, last_down) = (when(&down).into_iter().min(), when(&down).into_iter().max());
    // Back, unless it went down once more after that. A time that is missing does not make it "still down".
    let up_at = if up.is_empty() { None } else { Some(when(&up).into_iter().max().or(last_down).unwrap_or_else(now)).filter(|u| last_down.is_none_or(|d| *u >= d)) };
    // Neither down nor up: a kind of message this program does not know. It is no outage.
    if down.is_empty() && up.is_empty() {
        return None;
    }
    Some(json!({
        "device": text(e, "deviceId"),
        "device_name": text(e, "deviceName"),
        "location": text(e, "locationId"),
        "location_name": text(e, "locationName"),
        "customer_name": text(e, "customerName"),
        "down_at": down_at,
        "up_at": up_at,
        "times": number(r, "count"),
        "message": text(e, "message"),
    }))
}

// ------------------------------------------------------------------- this house

/// The controller of the open project.
#[derive(Clone, Debug)]
pub struct Here {
    /// `control4_ea1_000FFF000001`: its last twelve characters are the MAC address.
    pub common_name: String,
    /// The name of the project.
    pub project: String,
    /// How many devices the project has.
    pub devices: usize,
    pub rooms: usize,
    pub agents: usize,
    /// Connected as a Remote System, not on the house's own network.
    pub remote: bool,
}
impl Here {
    pub fn mac(&self) -> Option<String> {
        self.common_name.rsplit('_').next().and_then(mac)
    }
}

/// Kept between two runs: ids only, no names.
#[derive(Serialize, Deserialize, Clone)]
struct Home {
    customer: String,
    location: String,
    device: String,
}

/// Longest time one call goes through locations. The screen calls again for the next part.
const LOOK: Duration = Duration::from_secs(15);

impl Desk {
    /// The controller that is connected in the program, if any. Never connects by itself.
    /// `fresh`: for a decision.
    pub async fn here(&self, fresh: bool) -> Option<Here> {
        #[cfg(any(test, feature = "testing"))]
        if let Some(h) = self.engine.pretend.lock().unwrap().here.clone() {
            return Some(h);
        }
        #[cfg(any(test, feature = "testing"))]
        if let Some(h) = self.engine.run.as_ref().and_then(|r| r.here()) {
            return Some(h);
        }
        if !self.ctx.is_connected() {
            return None;
        }
        if fresh {
            self.ctx.invalidate("ovrc:here");
            // What is counted for a decision is counted now.
            self.ctx.invalidate_items();
        }
        // Dropped with the session, so never of another house.
        let h = self
            .ctx
            .cached("ovrc:here", Duration::from_secs(60), || async {
                let r = self.ctx.director().await?.common_name().await?.check()?;
                let common_name = r.root.find_text("common_name").unwrap_or_default().trim().to_string();
                let items = self.ctx.items().await?;
                let project = items.all().first().map(|p| p.name.clone()).unwrap_or_default();
                Ok(Here { common_name, project, devices: items.of_type(item_type::DRIVER).len(), rooms: items.of_type(item_type::ROOM).len(), agents: items.of_type(item_type::AGENT).len(), remote: self.ctx.status()["route"] == "remote" })
            })
            .await
            .ok()?;
        Some((*h).clone()).filter(|h| h.mac().is_some())
    }

    fn homes(&self) -> AreaResult<(std::path::PathBuf, HashMap<String, Home>)> {
        let p = self.ctx.data_dir(KEY)?.join("houses.json");
        let all = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Ok((p, all))
    }

    /// The device with this MAC address in a location. Only a whole match counts.
    async fn at_location(&self, l: &str, mac: &str) -> AreaResult<Option<String>> {
        let g = self.device_rows(&Id::new(l)?, false).await?;
        Ok(rows(&g.v, &["items"])?.iter().find(|v| macs_of(v).contains(mac)).and_then(|v| text(v, "deviceId")))
    }

    pub async fn this_house(&self, a: &Args) -> AreaResult {
        let mut out = self.find_house(a).await?;
        // The connected controller itself, also when OvrC does not have it yet: nobody has to type its MAC address.
        out["controller"] = json!(self.here(false).await.and_then(|h| Some(json!({ "mac": h.mac()?, "name": h.common_name, "project": h.project }))));
        Ok(out)
    }

    async fn find_house(&self, a: &Args) -> AreaResult {
        let look = a.bool_or("look", false)?;
        let none = |project: bool, looked: usize, of: usize| json!({ "project": project, "found": null, "how": null, "several": [], "looked": looked, "of": of });
        let Some(here) = self.here(false).await else { return Ok(none(false, 0, 0)) };
        let Some(mac) = here.mac() else { return Ok(none(true, 0, 0)) };
        let all = self.all_customers(false).await?;
        let places: Vec<(&Customer, &Location)> = all.list.iter().flat_map(|c| c.locations.iter().map(move |l| (c, l))).collect();
        let of = places.len();
        let told = |c: &Customer, l: &Location, d: &str| json!({ "customer": c.id, "location": l.id, "device": d, "names": { "customer": c.name, "location": l.name } });

        // Known from before, and the MAC address is still there.
        let (file, mut homes) = self.homes()?;
        if let Some(h) = homes.get(&mac).cloned() {
            if let Some((c, l)) = places.iter().find(|(_, l)| l.id == h.location) {
                if let Some(d) = soft(self.at_location(&l.id, &mac).await)?.flatten() {
                    return Ok(json!({ "project": true, "found": told(c, l, &d), "how": "remembered", "several": [], "looked": 1, "of": of }));
                }
            }
        }
        let mut keep = |c: &Customer, l: &Location, d: &str| -> AreaResult<()> {
            homes.insert(mac.clone(), Home { customer: c.id.clone(), location: l.id.clone(), device: d.into() });
            Ok(write_private(&file, serde_json::to_string(&homes)?.as_bytes())?)
        };

        // Without being asked: a few locations whose name shares a word with the project.
        let words = words(&here.project);
        let mut likely: Vec<(usize, usize)> = places.iter().enumerate().map(|(i, (c, l))| (self::words(&format!("{} {}", c.name, l.name)).intersection(&words).count(), i)).filter(|(n, _)| *n > 0).collect();
        likely.sort_by_key(|(n, i)| (std::cmp::Reverse(*n), *i));
        let mut hits = Vec::new();
        let mut looked = HashSet::new();
        for (_, i) in likely.into_iter().take(5) {
            let (c, l) = places[i];
            if let Some(d) = soft(self.at_location(&l.id, &mac).await)?.flatten() {
                hits.push((c, l, d));
            }
            looked.insert(l.id.clone());
        }
        if hits.is_empty() && look {
            // One location after the other, a part with each call.
            let started = Instant::now();
            let done = self.engine.looked.lock().unwrap().get(&mac).cloned().unwrap_or_default();
            looked.extend(done);
            if looked.len() >= of {
                looked.clear();
            }
            for (c, l) in &places {
                if looked.contains(&l.id) {
                    continue;
                }
                if started.elapsed() > LOOK {
                    break;
                }
                let d = soft(self.at_location(&l.id, &mac).await)?.flatten();
                looked.insert(l.id.clone());
                self.engine.looked.lock().unwrap().entry(mac.clone()).or_default().insert(l.id.clone());
                self.ctx.emit(KEY, "looking", json!({ "looked": looked.len(), "of": of }));
                if let Some(d) = d {
                    hits.push((*c, *l, d));
                    break;
                }
            }
            if !hits.is_empty() || looked.len() >= of {
                self.engine.looked.lock().unwrap().remove(&mac);
            }
        }
        let mut out = none(true, looked.len(), of);
        match hits.as_slice() {
            [] => {}
            [(c, l, d)] => {
                keep(c, l, d)?;
                out["found"] = told(c, l, d);
                out["how"] = json!("mac");
            }
            // The person chooses.
            more => out["several"] = more.iter().map(|(c, l, d)| told(c, l, d)).collect(),
        }
        Ok(out)
    }
}

/// The words of a name that tell one house from another.
fn words(s: &str) -> HashSet<String> {
    const COMMON: [&str; 14] = ["the", "and", "house", "home", "residence", "main", "project", "new", "control4", "system", "office", "family", "copy", "test"];
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2 && !COMMON.contains(w)).map(str::to_string).collect()
}
