//! UniFi consoles: devices, switch ports, outlets and fixed addresses, through Ubiquiti's own service. A person pastes
//! an API key once. What a console answers stands in `UNIFI-API.md`.
//!
//! The key goes to `api.ui.com` only, after its certificate was checked. Nothing is changed without a yes. What the house
//! needs to stay online, or where nobody knows what is connected to it, only a person can restart.
use crate::device::now;
use crate::engine::Engine;
use crate::http::{Login, Request, Url};
use crate::{logins, target, vendor};
use c4_ctx::{AreaError, AreaResult, Args, Value, json};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CLOUD: &str = "https://api.ui.com";
/// The name of the key in the keychain.
const KEY: &str = "unifi:api.ui.com";
/// Ubiquiti takes 100 questions a minute for one console, and a look at a house is seven.
const FRESH: Duration = Duration::from_secs(60);
/// The most that one page of the official lists holds.
const PAGE: usize = 200;

#[derive(Default)]
pub struct Unifi {
    /// Another place than Ubiquiti's, for the tests.
    pub at: Mutex<Option<String>>,
    consoles: Mutex<Option<(Instant, Vec<Console>)>>,
    houses: Mutex<HashMap<String, (Instant, Arc<House>)>>,
    /// Pages that ask at the same time get one answer.
    reading: tokio::sync::Mutex<()>,
}
impl Unifi {
    fn forget(&self) {
        *self.consoles.lock().unwrap() = None;
        self.houses.lock().unwrap().clear();
    }
}

#[derive(Clone, Debug)]
pub struct Console {
    id: String,
    name: String,
}
impl Console {
    /// Ubiquiti's own id is so long that whatever keeps secrets out of an answer to an AI hides it, and nobody could ask
    /// for that console again. So a long one goes out short, the same every time.
    fn short(&self) -> String {
        if self.id.len() <= 36 { return self.id.clone() }
        let n = self.id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        format!("u-{:08x}", (n ^ (n >> 32)) as u32)
    }
    /// By either id.
    fn is(&self, w: &str) -> bool { self.id == w || self.short() == w }
}
impl serde::Serialize for Console {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { json!({ "id": self.short(), "name": self.name }).serialize(s) }
}

/// One thing on a port or on a Wi-Fi.
#[derive(Clone, Debug)]
struct On {
    mac: String,
    name: String,
    address: String,
    /// Why the house may need it to stay online.
    feeds: Option<String>,
}
#[derive(Clone, Debug, Default)]
struct Port {
    number: u64,
    name: String,
    up: Option<bool>,
    speed: Option<u64>,
    /// It can give power, and that is not switched off.
    gives: bool,
    /// Something takes power from it now.
    taken: Option<bool>,
    watts: Option<f64>,
    on: Vec<On>,
    /// What hung on it when it was seen last.
    last: Option<String>,
    /// Why the house may be cut off with it.
    feeds: Option<String>,
}
#[derive(Clone, Debug)]
struct Gear {
    /// In the official service. Without it nothing can be sent to the device.
    id: String,
    mac: String,
    name: String,
    model: String,
    address: String,
    firmware: String,
    online: bool,
    kind: &'static str,
    ports: Vec<Port>,
    outlets: Vec<Value>,
    /// Who is on its Wi-Fi.
    wifi: Vec<On>,
}
struct House {
    console: Console,
    /// The network, as the official service calls it, and as the older one does.
    site: String,
    old: String,
    gear: Vec<Gear>,
    /// `rest/user`: everybody the console has ever seen.
    users: Vec<Value>,
    /// `stat/sta`: who is connected.
    here: Vec<Value>,
    names: HashMap<String, String>,
    at: i64,
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}
fn mac_of(v: &Value, k: &str) -> String {
    vendor::tidy_mac(s(v, k)).unwrap_or_default()
}
/// A number that comes as a number or as a text.
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}
fn first<'a>(all: impl IntoIterator<Item = &'a str>) -> String {
    all.into_iter().find(|t| !t.is_empty()).unwrap_or("").to_string()
}
/// One part of a path: an id must not lead somewhere else.
fn part(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_:".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn strange() -> AreaError {
    AreaError::new(502, "new_answer", "The UniFi console answered in a way this program does not know.")
}

// ---------------------------------------------------------------- the way there

struct Door {
    base: Url,
    key: Login,
}
impl Door {
    fn new(e: &Engine, key: Login) -> AreaResult<Door> {
        let at = e.unifi.at.lock().unwrap().clone();
        Ok(Door { base: Url::parse(at.as_deref().unwrap_or(CLOUD))?, key })
    }
    async fn open(e: &Engine) -> AreaResult<Door> {
        match e.logins.get(&e.dir, KEY).await {
            Some(k) => Door::new(e, k),
            None if e.logins.who(&e.dir, KEY).is_some() => Err(AreaError::new(401, logins::AGAIN, "This computer did not keep the UniFi key. Paste it again.")),
            None => Err(AreaError::new(401, "sign_in_needed", "Nobody is signed in to UniFi.")),
        }
    }
    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> AreaResult<Value> {
        let mut headers = vec![("X-API-KEY".to_string(), self.key.password.clone()), ("Accept".into(), "application/json".into())];
        if body.is_some() {
            headers.push(("Content-Type".into(), "application/json".into()));
        }
        let ask = Request::custom(method, self.base.join(path)?, headers, body.map(|b| b.to_string().into_bytes()));
        // Ubiquiti itself gives up after 25 seconds and at 10 MB.
        let r = ask.checked().limit(Duration::from_secs(30)).most(12 << 20).send().await?;
        let v: Value = serde_json::from_str(&r.text()).unwrap_or_default();
        let say = [&v["message"], &v["meta"]["msg"]].into_iter().find_map(Value::as_str).unwrap_or("no reason given").replace(&self.key.password, "...");
        match r.status {
            200..=204 if v["meta"]["rc"] == "error" => Err(AreaError::new(502, "refused", format!("The UniFi console did not do it: {say}."))),
            200..=204 if method == "GET" && !v.is_object() => Err(strange()),
            200..=204 => Ok(v),
            401 => Err(AreaError::new(401, "sign_in_refused", "UniFi did not accept this key.")),
            403 if method == "GET" => Err(AreaError::new(403, "not_allowed", "This UniFi key may not look into this console.")),
            403 => Err(AreaError::new(403, "not_allowed", "This UniFi key may only read. For changes, make one with the access level \"Read & Write\".")),
            429 => Err(AreaError::new(429, "too_many", "UniFi takes no more questions for a moment. Try again in a minute.")),
            408 | 504 => Err(AreaError::new(504, "no_answer", "The UniFi console did not answer in time.")),
            n => Err(AreaError::new(502, if n >= 500 { "broken" } else { "refused" }, format!("UniFi did not answer as it should: {say} ({n})."))),
        }
    }
    /// A change. When the answer got lost, it may have happened all the same.
    async fn change(&self, e: &Engine, method: &str, path: &str, body: Value) -> AreaResult<()> {
        e.ctx.before_change(&format!("UniFi {method}"), &body.to_string())?;
        let r = self.call(method, path, Some(&body)).await;
        e.unifi.houses.lock().unwrap().clear();
        match r {
            Err(x) if matches!(x.code.as_str(), "no_answer" | "closed" | "network" | "not_http" | "broken") => Err(AreaError::new(504, "no_clear_answer", format!("{} The change may have happened all the same: look before you repeat it.", x.message))),
            r => r.map(drop),
        }
    }
    fn console(&self, c: &Console, path: &str) -> String {
        format!("/v1/connector/consoles/{}/proxy/network/{path}", part(&c.id))
    }
    /// A list of the official Network API, all pages.
    async fn list(&self, c: &Console, path: &str) -> AreaResult<Vec<Value>> {
        let mut all: Vec<Value> = vec![];
        for _ in 0..100 {
            let v = self.call("GET", &self.console(c, &format!("integration/v1/{path}?offset={}&limit={PAGE}", all.len())), None).await?;
            let new = v["data"].as_array().ok_or_else(strange)?;
            all.extend(new.iter().cloned());
            if new.is_empty() || v["totalCount"].as_u64().is_none_or(|n| all.len() as u64 >= n) {
                break;
            }
        }
        Ok(all)
    }
    /// A list of the older API.
    async fn older(&self, c: &Console, site: &str, path: &str) -> AreaResult<Vec<Value>> {
        let v = self.call("GET", &self.console(c, &format!("api/s/{}/{path}", part(site))), None).await?;
        v["data"].as_array().cloned().ok_or_else(strange)
    }
    async fn consoles(&self) -> AreaResult<Vec<Console>> {
        let (mut all, mut token) = (vec![], String::new());
        for _ in 0..50 {
            let v = self.call("GET", &if token.is_empty() { "/v1/hosts".into() } else { format!("/v1/hosts?nextToken={}", part(&token)) }, None).await?;
            for h in v["data"].as_array().ok_or_else(strange)? {
                if !s(h, "id").is_empty() {
                    all.push(Console { id: s(h, "id").into(), name: first([s(&h["reportedState"], "name"), "UniFi console"]) });
                }
            }
            let next = s(&v, "nextToken");
            if next.is_empty() || next == token {
                break;
            }
            token = next.into();
        }
        all.sort_by_key(|c| c.name.to_lowercase());
        Ok(all)
    }
}

// ---------------------------------------------------------------- signing in

pub async fn sign_in(e: &Engine, key: &str, remember: bool) -> AreaResult<Value> {
    let key = key.trim();
    if key.is_empty() || key.len() > 500 || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err(AreaError::bad_request("This is not a UniFi key. Copy it again, all of it."));
    }
    let d = Door::new(e, Login { user: "API key".into(), password: key.into() })?;
    // Tried once; only what works is kept.
    let all = d.consoles().await?;
    e.unifi.forget();
    let kept = e.logins.set(&e.dir, KEY, d.key, remember).await;
    let n = all.len();
    *e.unifi.consoles.lock().unwrap() = Some((Instant::now(), all));
    Ok(json!({ "ok": true, "kept": kept, "consoles": n }))
}
pub async fn sign_out(e: &Engine) -> Value {
    e.logins.forget(&e.dir, KEY).await;
    e.unifi.forget();
    json!({ "ok": true })
}

async fn known_consoles(e: &Engine, again: bool) -> AreaResult<(Door, Vec<Console>)> {
    let d = Door::open(e).await?;
    let _one = e.unifi.reading.lock().await;
    let kept = e.unifi.consoles.lock().unwrap().clone().filter(|(t, _)| !again && t.elapsed() < FRESH * 10);
    if let Some((_, all)) = kept {
        return Ok((d, all));
    }
    match d.consoles().await {
        Ok(all) => {
            *e.unifi.consoles.lock().unwrap() = Some((Instant::now(), all.clone()));
            Ok((d, all))
        }
        Err(x) if x.code == "sign_in_refused" => {
            sign_out(e).await;
            Err(AreaError::new(401, logins::AGAIN, "UniFi does not accept the kept key any more. Paste a new one."))
        }
        Err(x) => Err(x),
    }
}
/// Signed in or not, and the consoles of the key. Signed out is an answer, not an error.
pub async fn consoles(e: &Engine, again: bool) -> AreaResult<Value> {
    match known_consoles(e, again).await {
        Ok((_, all)) => Ok(json!({ "signed_in": true, "consoles": all })),
        Err(x) if x.code == "sign_in_needed" => Ok(json!({ "signed_in": false, "consoles": [] })),
        Err(x) if x.code == logins::AGAIN => Ok(json!({ "signed_in": false, "consoles": [], "why": x.message })),
        Err(x) => Err(x),
    }
}

/// The one that was asked for. Without a name it is only clear when there is one.
async fn console(e: &Engine, want: Option<&str>) -> AreaResult<(Door, Console)> {
    let (d, all) = known_consoles(e, false).await?;
    let c = match want.map(str::trim).filter(|w| !w.is_empty()) {
        Some(w) => {
            // A name is good enough when only one is called that.
            let named = || { let mut n = all.iter().filter(|c| c.name.eq_ignore_ascii_case(w)); n.next().filter(|_| n.next().is_none()) };
            all.iter().find(|c| c.is(w)).or_else(named).cloned().ok_or_else(|| AreaError::not_found("This key has no such UniFi console."))?
        }
        None if all.len() > 1 => return Err(AreaError::bad_request("There are several UniFi consoles. Say which one.").with_detail(json!({ "consoles": all }))),
        None => all.into_iter().next().ok_or_else(|| AreaError::not_found("This key has no UniFi console."))?,
    };
    Ok((d, c))
}

// ---------------------------------------------------------------- reading a house

async fn house(e: &Engine, want: Option<&str>, again: bool) -> AreaResult<(Door, Arc<House>)> {
    let (d, c) = console(e, want).await?;
    let _one = e.unifi.reading.lock().await;
    let kept = e.unifi.houses.lock().unwrap().get(&c.id).filter(|(t, _)| !again && t.elapsed() < FRESH).map(|(_, h)| h.clone());
    if let Some(h) = kept {
        return Ok((d, h));
    }
    let h = read(e, &d, c).await.inspect_err(|x| {
        // Is it the key? The next look at the consoles tells.
        if x.code == "sign_in_refused" {
            *e.unifi.consoles.lock().unwrap() = None;
        }
    });
    let h = Arc::new(h?);
    e.unifi.houses.lock().unwrap().insert(h.console.id.clone(), (Instant::now(), h.clone()));
    Ok((d, h))
}

async fn read(e: &Engine, d: &Door, c: Console) -> AreaResult<House> {
    let sites = d.list(&c, "sites").await?;
    let site = sites.iter().find(|x| x["internalReference"] == "default").or(sites.first()).ok_or_else(|| AreaError::not_found("This UniFi console has no network."))?;
    let (id, old) = (s(site, "id").to_string(), s(site, "internalReference").to_string());
    let (devices, clients) = (format!("sites/{}/devices", part(&id)), format!("sites/{}/clients", part(&id)));
    let (devices, clients, stat, here, users) = tokio::try_join!(d.list(&c, &devices), d.list(&c, &clients), d.older(&c, &old, "stat/device"), d.older(&c, &old, "stat/sta"), d.older(&c, &old, "rest/user"))?;

    let mut names = HashMap::new();
    for (list, mac, keys) in [(&users, "mac", ["name", "hostname"]), (&clients, "macAddress", ["name", "name"]), (&devices, "macAddress", ["name", "name"])] {
        for v in list {
            let n = first(keys.map(|k| s(v, k)));
            if !n.is_empty() {
                names.entry(mac_of(v, mac)).or_insert(n);
            }
        }
    }
    let mut h = House { console: c, site: id, old, gear: vec![], users, here, names, at: now() };
    let host = e.ctx.status()["host"].as_str().unwrap_or("").to_string();
    let macs: Vec<String> = devices.iter().map(|x| mac_of(x, "macAddress")).filter(|m| !m.is_empty()).collect();
    for v in &devices {
        let mac = mac_of(v, "macAddress");
        let more = stat.iter().find(|x| !mac.is_empty() && mac_of(x, "mac") == mac).unwrap_or(&Value::Null);
        let can = |what: &str| v["features"].as_array().is_some_and(|f| f.iter().any(|x| x == what));
        let kind = match s(more, "type") {
            "ugw" | "udm" | "uxg" => "router",
            _ if can("gateway") => "router",
            "uap" => "access-point",
            "usw" => "switch",
            _ if can("accessPoint") => "access-point",
            _ if can("switching") => "switch",
            _ => "",
        };
        let ports = more["port_table"].as_array().into_iter().flatten().filter_map(|p| h.port(e, p, &mac, &macs, &host)).collect();
        // Who is on its Wi-Fi: the list of who hangs on a port does not have them.
        let wifi = clients.iter().filter(|x| s(x, "type") == "WIRELESS" && !s(v, "id").is_empty() && x["uplinkDeviceId"] == v["id"]).map(|x| h.on(e, &mac_of(x, "macAddress"), s(x, "ipAddress"), "", &host)).collect();
        h.gear.push(Gear {
            id: s(v, "id").into(),
            name: first([s(v, "name"), s(v, "model"), "UniFi device"]),
            model: s(v, "model").into(),
            address: s(v, "ipAddress").into(),
            firmware: s(v, "firmwareVersion").into(),
            online: s(v, "state") == "ONLINE",
            kind,
            ports,
            outlets: more["outlet_table"].as_array().into_iter().flatten().filter_map(outlet).collect(),
            wifi,
            mac,
        });
    }
    h.gear.sort_by_key(|g| g.name.to_lowercase());
    Ok(h)
}

/// No console with outlets was seen so far: these names come from programs that read them, and what is missing stays open.
fn outlet(v: &Value) -> Option<Value> {
    let n = v["index"].as_u64().filter(|n| *n > 0)?;
    Some(json!({ "outlet": n, "name": Some(s(v, "name")).filter(|n| !n.is_empty()), "on": v["relay_state"].as_bool(), "watts": number(&v["outlet_power"]), "amps": number(&v["outlet_current"]), "volts": number(&v["outlet_voltage"]) }))
}

/// By its name, does this port or device carry the network?
fn sounds_like_network(name: &str) -> bool {
    let n = name.to_lowercase();
    ["modem", "router", "gateway", "firewall", "internet", "switch", "uplink", "fiber", "access point", "controller", "control4", "starlink"].iter().any(|w| n.contains(w)) || n.split(|c: char| !c.is_alphanumeric()).any(|p| ["wan", "ont", "isp", "hub", "ap", "wap"].contains(&p))
}

impl House {
    fn name_of(&self, e: &Engine, mac: &str, address: &str, oui: &str) -> String {
        let listed = e.device(None, Some(mac)).map(|d| d.name).unwrap_or_default();
        first([listed.as_str(), self.names.get(mac).map_or("", String::as_str), oui, address, mac])
    }
    fn on(&self, e: &Engine, mac: &str, address: &str, oui: &str, controller: &str) -> On {
        let name = self.name_of(e, mac, address, oui);
        let d = e.device(None, Some(mac)).unwrap_or_default();
        let feeds = match d.kind.as_str() {
            _ if !address.is_empty() && address == controller => Some(format!("the controller, \"{name}\", is connected to it")),
            _ if d.is_me() => Some("this computer is connected to it".into()),
            "controller" | "router" | "switch" | "access-point" => Some(format!("\"{name}\" is connected to it")),
            "" if vendor::maker(mac) == Some("Control4") => Some(format!("\"{name}\" is connected to it, and that may be the controller")),
            _ if sounds_like_network(&name) => Some(format!("\"{name}\" is connected to it")),
            _ => None,
        };
        On { mac: mac.into(), name, address: address.into(), feeds }
    }
    /// `sw`: the switch. `gear`: every UniFi device of the house; those are not among the clients.
    fn port(&self, e: &Engine, p: &Value, sw: &str, gear: &[String], controller: &str) -> Option<Port> {
        let number_ = p["port_idx"].as_u64().filter(|n| *n > 0)?;
        let up = p["up"].as_bool();
        let last = mac_of(&p["last_connection"], "mac");
        let mut on: Vec<On> = self.here.iter().filter(|c| c["is_wired"] != false && c["sw_port"].as_u64() == Some(number_) && mac_of(c, "sw_mac") == sw).map(|c| self.on(e, &mac_of(c, "mac"), first([s(c, "ip"), s(c, "last_ip")]).as_str(), s(c, "oui"), controller)).collect();
        if up == Some(true) && p["is_uplink"] != true && last != sw && gear.contains(&last) && !on.iter().any(|o| o.mac == last) {
            let mut o = self.on(e, &last, "", "", controller);
            o.feeds = Some(format!("\"{}\" is connected to it", o.name));
            on.push(o);
        }
        let name = s(p, "name");
        let feeds = if p["is_uplink"] == true {
            Some("it is this device's own line to the network".to_string())
        } else if let Some(why) = on.iter().find_map(|o| o.feeds.clone()) {
            Some(why)
        } else if on.len() > 1 {
            Some("several devices are connected through it, so there is a switch or an access point in between".into())
        } else {
            sounds_like_network(name).then(|| "its name says so".into())
        };
        Some(Port {
            number: number_,
            name: name.into(),
            up,
            speed: number(&p["speed"]).filter(|n| *n > 0.0).map(|n| n as u64),
            gives: p["port_poe"] == true && s(p, "poe_mode") != "off",
            taken: p["poe_good"].as_bool(),
            watts: number(&p["poe_power"]).filter(|w| *w > 0.0),
            last: (on.is_empty() && !last.is_empty()).then(|| self.name_of(e, &last, "", "")),
            on,
            feeds,
        })
    }
    fn device(&self, want: &str) -> AreaResult<&Gear> {
        let mac = vendor::tidy_mac(want).unwrap_or_default();
        self.gear.iter().find(|g| !want.is_empty() && (g.mac == mac && !mac.is_empty() || g.id == want)).ok_or_else(|| AreaError::not_found("This UniFi console has no such device."))
    }
}

impl Port {
    fn label(&self) -> String {
        if self.name.is_empty() { format!("Port {}", self.number) } else { self.name.clone() }
    }
    /// Why only a person may cut its power.
    fn strict(&self) -> Option<String> {
        self.feeds.clone().map(|w| format!("the house may need it to stay online: {w}")).or_else(|| self.on.is_empty().then(|| "nobody knows what is connected to it".into()))
    }
    fn told(&self, best: u64) -> Value {
        let on: Vec<Value> = self.on.iter().map(|o| json!({ "mac": o.mac, "name": o.name, "address": o.address })).collect();
        json!({
            "port": self.number, "name": self.name, "label": self.label(), "up": self.up, "speed": self.speed.filter(|_| self.up != Some(false)), "slow": best >= 1000 && self.up == Some(true) && self.speed.is_some_and(|x| x <= 100),
            "gives_power": self.gives, "takes_power": self.taken, "watts": self.watts, "on": on, "last": self.last,
            "network": self.feeds.is_some(), "why_network": self.feeds, "can_restart": self.gives, "only_person": self.strict().is_some(), "why_person": self.strict(),
        })
    }
}
/// "\"TV\", \"Camera\" and 3 more".
fn told(all: &[&On]) -> String {
    let mut names: Vec<String> = all.iter().take(6).map(|o| format!("\"{}\"", o.name)).collect();
    if all.len() > 6 {
        names.push(format!("{} more", all.len() - 6));
    }
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

impl Gear {
    fn told(&self) -> Value {
        json!({ "id": self.id, "mac": self.mac, "name": self.name, "model": self.model, "address": self.address, "firmware": self.firmware, "kind": self.kind, "online": self.online, "ports": self.ports.len(), "outlets": self.outlets.len(), "wifi": self.wifi.len(), "only_person": self.strict().is_some() })
    }
    /// Why only a person may restart it.
    fn strict(&self) -> Option<String> {
        match self.kind {
            "router" => return Some("it is the router of the house".into()),
            "access-point" | "switch" => {}
            _ => return Some("nobody knows what is connected to it".into()),
        }
        if !self.outlets.is_empty() {
            return Some("nobody knows what is connected to its outlets".into());
        }
        if self.kind == "switch" && self.ports.is_empty() {
            return Some("nobody knows what is connected to its ports".into());
        }
        // Its own line to the network goes with it anyway.
        let port = self.ports.iter().filter(|p| p.up != Some(false) && !p.is_own_line()).find_map(|p| Some(format!("{}: {}", p.label(), p.strict()?)));
        port.or_else(|| self.wifi.iter().find_map(|o| o.feeds.clone()))
    }
}
impl Port {
    fn is_own_line(&self) -> bool {
        self.feeds.as_deref().is_some_and(|f| f.starts_with("it is this device's own line"))
    }
}

pub async fn devices(e: &Engine, a: &Args) -> AreaResult {
    let (_, h) = house(e, a.opt_str("console")?, a.bool_or("again", false)?).await?;
    Ok(json!({ "at": h.at, "console": h.console, "devices": h.gear.iter().map(Gear::told).collect::<Vec<_>>() }))
}

pub async fn ports(e: &Engine, a: &Args) -> AreaResult {
    let (_, h) = house(e, a.opt_str("console")?, a.bool_or("again", false)?).await?;
    let g = h.device(a.str("device")?)?;
    let best = g.ports.iter().filter_map(|p| p.speed).max().unwrap_or(0);
    Ok(json!({ "at": h.at, "device": g.told(), "known": !g.ports.is_empty(), "ports": g.ports.iter().map(|p| p.told(best)).collect::<Vec<_>>(), "says": if g.ports.is_empty() { "UniFi does not show ports for this device." } else { "" } }))
}

pub async fn outlets(e: &Engine, a: &Args) -> AreaResult {
    let (_, h) = house(e, a.opt_str("console")?, a.bool_or("again", false)?).await?;
    let some = match a.opt_str("device")? {
        Some(d) => vec![h.device(d)?],
        None => h.gear.iter().filter(|g| !g.outlets.is_empty()).collect(),
    };
    Ok(json!({ "at": h.at, "devices": some.iter().map(|g| json!({ "mac": g.mac, "name": g.name, "model": g.model, "address": g.address, "outlets": g.outlets })).collect::<Vec<_>>() }))
}

/// What is plugged in where, in the shape of `ovrc/links`. The ids are MAC addresses.
pub async fn links(e: &Engine, a: &Args) -> AreaResult {
    let (_, h) = house(e, a.opt_str("console")?, a.bool_or("again", false)?).await?;
    let all: Vec<Value> = h.gear.iter().flat_map(|g| g.ports.iter().flat_map(move |p| p.on.iter().map(move |o| json!({ "device": o.mac, "name": o.name, "on": g.mac, "on_name": g.name, "cable": "network", "socket": p.number, "says": format!("{} is plugged into {}, port {}", o.name, g.name, p.number) })))).collect();
    let known = h.gear.iter().any(|g| !g.ports.is_empty());
    let says = if !known { "UniFi shows no switch in this house." } else if all.is_empty() { "UniFi sees nothing on a cable right now." } else { "What is plugged in where, as UniFi sees it now." };
    Ok(json!({ "at": h.at, "console": h.console, "known": known, "links": all, "says": says }))
}

// ---------------------------------------------------------------- fixed addresses

impl House {
    fn now_at(&self, mac: &str) -> Option<&Value> {
        self.here.iter().find(|c| mac_of(c, "mac") == mac)
    }
    /// One line, in the shape of `leases`.
    fn lease(&self, e: &Engine, u: &Value) -> Value {
        let mac = mac_of(u, "mac");
        let here = self.now_at(&mac);
        let fixed = u["use_fixedip"] == true;
        let ip = first([if fixed { s(u, "fixed_ip") } else { "" }, here.map_or("", |c| s(c, "ip")), s(u, "last_ip")]);
        json!({ "id": s(u, "_id"), "mac": mac, "ip": ip, "name": self.name_of(e, &mac, "", s(u, "oui")), "note": "", "fixed": fixed, "active": here.is_some(), "server": "", "left": null })
    }
}

pub async fn addresses(e: &Engine, a: &Args) -> AreaResult {
    let (_, h) = house(e, a.opt_str("console")?, a.bool_or("again", false)?).await?;
    let mut all: Vec<Value> = h.users.iter().filter(|u| u["use_fixedip"] == true || h.now_at(&mac_of(u, "mac")).is_some()).map(|u| h.lease(e, u)).collect();
    all.sort_by_key(|l| s(l, "ip").parse::<Ipv4Addr>().map(u32::from).unwrap_or(u32::MAX));
    let router = h.gear.iter().any(|g| g.kind == "router");
    let says = if router { "" } else { "UniFi shows no router of its own here. If another router hands out the addresses, a fixed address has to be set there." };
    Ok(json!({ "at": h.at, "kind": "unifi", "model": h.console.name, "version": "", "console": h.console, "router": router, "leases": all, "says": says }))
}

fn question(says: String, name: &str, type_name: bool) -> AreaError {
    AreaError::conflict(says).with_detail(json!({ "confirm": "confirm", "name": name, "type_name": type_name }))
}
/// The op was called with a yes, or nothing is really done.
fn yes(e: &Engine, a: &Args) -> AreaResult<bool> {
    Ok(a.bool_or("confirm", false)? || e.ctx.is_practice())
}

/// Send only what is different, and look whether it is there.
async fn write_user(e: &Engine, d: &Door, h: &House, u: &Value, change: Value) -> AreaResult<Value> {
    let id = s(u, "_id");
    d.change(e, "PUT", &d.console(&h.console, &format!("api/s/{}/rest/user/{}", part(&h.old), part(id))), change.clone()).await?;
    for _ in 0..4 {
        let all = d.older(&h.console, &h.old, "rest/user").await.map_err(|x| AreaError::new(502, "not_confirmed", format!("The UniFi console took it, but could not be asked whether it did it: {}", x.message)))?;
        if let Some(n) = all.into_iter().find(|n| s(n, "_id") == id && change.as_object().into_iter().flatten().all(|(k, v)| n[k] == *v)) {
            return Ok(n);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(AreaError::new(502, "not_confirmed", "The UniFi console said yes, but it still shows the old state."))
}

/// Always give this device this address, or without one the address it has.
pub async fn address_fix(e: &Engine, a: &Args) -> AreaResult {
    let mac = vendor::tidy_mac(a.str("mac")?).ok_or_else(|| AreaError::bad_request("The MAC address of the device is needed for this."))?;
    let (d, h) = house(e, a.opt_str("console")?, true).await?;
    let u = h.users.iter().find(|u| mac_of(u, "mac") == mac && !s(u, "_id").is_empty()).ok_or_else(|| AreaError::not_found("The UniFi console has not seen this device on its network, so it cannot keep an address for it."))?;
    let has = h.now_at(&mac).map_or("", |c| s(c, "ip"));
    let want: Ipv4Addr = match a.opt_str("address")?.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => t.parse().map_err(|_| AreaError::bad_request(format!("\"{t}\" is not an IP address.")))?,
        None => has.parse().map_err(|_| AreaError::bad_request("This device has no address now. Give the one it should have."))?,
    };
    if !target::is_private(want) || want.is_loopback() || want.is_link_local() {
        return Err(AreaError::bad_request(format!("{want} is not an address for a device in a house.")));
    }
    let (want, name) = (want.to_string(), h.name_of(e, &mac, "", s(u, "oui")));
    let lease = |u: &Value| h.lease(e, u);
    if u["use_fixedip"] == true && s(u, "fixed_ip") == want {
        return Ok(json!({ "fixed": true, "already": true, "lease": lease(u) }));
    }
    if let Some(o) = h.users.iter().find(|o| o["use_fixedip"] == true && s(o, "fixed_ip") == want && mac_of(o, "mac") != mac) {
        return Err(AreaError::conflict(format!("{want} is reserved for another device: {}.", h.name_of(e, &mac_of(o, "mac"), "", s(o, "oui")))));
    }
    let other = h.here.iter().find(|c| s(c, "ip") == want && mac_of(c, "mac") != mac).map(|c| h.name_of(e, &mac_of(c, "mac"), "", s(c, "oui"))).or_else(|| h.gear.iter().find(|g| g.address == want).map(|g| g.name.clone()));
    if let Some(o) = other {
        return Err(AreaError::conflict(format!("Another device has {want} now: {o}.")));
    }
    if !yes(e, a)? {
        let more = if has.is_empty() || has == want { String::new() } else { format!(" It has {has} now. It changes when it asks for an address again, and it is not reached at the old one after that.") };
        return Err(question(format!("\"{name}\" always gets {want}.{more}"), &name, false));
    }
    let mut change = json!({});
    if u["use_fixedip"] != true {
        change["use_fixedip"] = json!(true);
    }
    if s(u, "fixed_ip") != want {
        change["fixed_ip"] = json!(want);
    }
    // Which of its networks the address belongs to, when the console did not note that yet.
    if let Some(n) = h.now_at(&mac).map(|c| s(c, "network_id")).filter(|n| !n.is_empty() && s(u, "network_id").is_empty()) {
        change["network_id"] = json!(n);
    }
    let was = (u["use_fixedip"] == true).then(|| lease(u));
    let n = write_user(e, &d, &h, u, change).await?;
    Ok(json!({ "fixed": true, "already": false, "lease": lease(&n), "was": was }))
}

/// Take a fixed address away. The device keeps it until it asks again.
pub async fn address_free(e: &Engine, a: &Args) -> AreaResult {
    let mac = vendor::tidy_mac(a.str("mac")?).ok_or_else(|| AreaError::bad_request("Give the MAC address of the device."))?;
    let (d, h) = house(e, a.opt_str("console")?, true).await?;
    let u = h.users.iter().find(|u| mac_of(u, "mac") == mac && !s(u, "_id").is_empty()).ok_or_else(|| AreaError::not_found("The UniFi console does not know this device."))?;
    if u["use_fixedip"] != true {
        return Err(AreaError::bad_request("This address is not fixed."));
    }
    let was = h.lease(e, u);
    if !yes(e, a)? {
        return Err(question(format!("\"{}\" may get another address than {} after this.", s(&was, "name"), s(&was, "ip")), s(&was, "name"), false));
    }
    write_user(e, &d, &h, u, json!({ "use_fixedip": false })).await?;
    Ok(json!({ "freed": true, "lease": was }))
}

// ---------------------------------------------------------------- restarting

fn for_a_person(why: String) -> AreaError {
    AreaError::new(403, "person_only", format!("{why} Only a person can do this, in the program: Network, Tools, UniFi. Nothing was sent."))
}

/// Restart one device, or with `port` the power of one of its ports. `person`: the op that no AI can run.
pub async fn restart(e: &Engine, a: &Args, person: bool) -> AreaResult {
    let port = a.opt_i64("port")?;
    let (d, h) = house(e, a.opt_str("console")?, true).await?;
    let g = h.device(a.str("device")?)?;
    if g.id.is_empty() || !g.online {
        return Err(AreaError::conflict(format!("\"{}\" does not answer the UniFi console, so it cannot be restarted from here.", g.name)));
    }
    let at = d.console(&h.console, &format!("integration/v1/sites/{}/devices/{}", part(&h.site), part(&g.id)));
    let Some(n) = port else { return restart_device(e, a, &d, g, &at, person).await };
    let p = g.ports.iter().find(|p| p.number as i64 == n).ok_or_else(|| AreaError::not_found(format!("\"{}\" has no port {n}.", g.name)))?;
    let label = if p.name.is_empty() || p.name == format!("Port {n}") { format!("Port {n}") } else { format!("Port {n} (\"{}\")", p.name) };
    if !p.gives {
        return Err(AreaError::conflict(format!("{label} of \"{}\" gives no power to what is plugged into it, so there is nothing to restart.", g.name)));
    }
    // The official service must see the same port, with power, before it is told to cut it.
    let official = d.call("GET", &at, None).await?;
    if !official["interfaces"]["ports"].as_array().into_iter().flatten().any(|x| x["idx"].as_i64() == Some(n) && x["poe"]["enabled"] == true) {
        return Err(AreaError::unsupported(format!("UniFi's own service does not show power on port {n} of \"{}\", so nothing was sent.", g.name)));
    }
    let why = p.strict();
    if let (Some(why), false) = (&why, person) {
        return Err(for_a_person(format!("{label} of \"{}\": {why}.", g.name)));
    }
    let what = if p.on.is_empty() { "What is plugged into it".to_string() } else { told(&p.on.iter().collect::<Vec<_>>()) };
    if !yes(e, a)? {
        let more = match &why {
            Some(why) => format!(" Careful: {why}. If it does not come back, nobody may reach the house from here."),
            None => String::new(),
        };
        let last = p.last.as_ref().map(|l| format!(" Seen there last: \"{l}\".")).unwrap_or_default();
        let does = if p.taken == Some(false) { "Nothing takes power from it right now, so this may do nothing.".to_string() } else { format!("{what} loses its power and starts again.") };
        return Err(question(format!("{label} of \"{}\" gives no power for a moment. {does}{last}{more}", g.name), &p.label(), why.is_some()));
    }
    // "Execute Port Action", POWER_CYCLE: https://developer.ui.com/network/v10.1.84/executeportaction
    d.change(e, "POST", &format!("{at}/interfaces/ports/{n}/actions"), json!({ "action": "POWER_CYCLE" })).await?;
    // Nothing UniFi answers proves a restart: the device has to come back.
    Ok(json!({ "sent": true, "device": g.mac, "name": g.name, "port": n, "on": p.on.iter().map(|o| &o.name).collect::<Vec<_>>(), "says": if p.taken == Some(false) { "Sent. Nothing took power from this port before.".to_string() } else { format!("Sent. {what} should be back in a minute or two.") } }))
}

async fn restart_device(e: &Engine, a: &Args, d: &Door, g: &Gear, at: &str, person: bool) -> AreaResult {
    let why = g.strict();
    if let (Some(why), false) = (&why, person) {
        return Err(for_a_person(format!("\"{}\": {why}.", g.name)));
    }
    if !yes(e, a)? {
        let what = match g.kind {
            "router" => "router",
            "switch" => "switch",
            "access-point" => "access point",
            _ => "device",
        };
        let mut says = format!("The {what} \"{}\" is off for some minutes.", g.name);
        let on: Vec<&On> = g.ports.iter().filter(|p| !p.is_own_line()).flat_map(|p| &p.on).chain(&g.wifi).collect();
        if !on.is_empty() {
            says += &format!(" {} {} the network meanwhile, and what gets its power from it is off.", told(&on), if on.len() == 1 { "loses" } else { "lose" });
        }
        if g.kind == "router" {
            says += " The house has no internet meanwhile.";
        }
        if let Some(why) = &why {
            says += &format!(" Careful: {why}. If it does not come back, nobody may reach the house from here.");
        }
        return Err(question(says, &g.name, why.is_some()));
    }
    // "Execute Adopted Device Action", RESTART: https://developer.ui.com/network/v10.1.84/executeadopteddeviceaction
    d.change(e, "POST", &format!("{at}/actions"), json!({ "action": "RESTART" })).await?;
    Ok(json!({ "sent": true, "device": g.mac, "name": g.name, "says": format!("Sent. \"{}\" should be back in a few minutes.", g.name) }))
}
