//! What OvrC sees of the gear, beyond the list: what hangs on which outlet and port, what happened, who is on the network,
//! the numbers of a house. All of this only reads (`native/OVRC-FULL.md`, slices 2 and 3). The shapes are the ones OvrC's own
//! page reads (`index-C5P1lKgh.js`, `index-Ck7gTyar.js`, `index-BOYXbTN1.js`, December 2026).

use super::is;
use crate::house::{kind, name, number, rows, text, time, Place};
use crate::power::feeds_the_network;
use crate::way::Tries;
use crate::wire::{Call, Clients, Id};
use crate::{now, soft, Desk, Got};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::sync::Arc;

/// How a device hangs on another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cable {
    Network,
    Power,
}

/// One line of OvrC's map: `child` hangs on `parent`.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub child: String,
    pub parent: String,
    pub cable: Cable,
    /// The outlet or the port of the parent, counted from 1.
    pub socket: Option<u32>,
    /// The port is one of the internet ports of a router.
    pub wan: bool,
    /// The port of the child itself.
    pub own: Option<u32>,
}

/// A number that comes as a number or as a text.
fn count(v: &Value, k: &str) -> Option<u32> {
    let x = v.get(k)?;
    x.as_u64().or_else(|| x.as_str()?.trim().parse().ok()).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
}

pub fn links_in(v: &Value) -> Vec<Link> {
    let mut out = Vec::new();
    for d in v.get("device_relationships").and_then(Value::as_array).into_iter().flatten() {
        let Some(child) = text(d, "device_id") else { continue };
        for (key, cable) in [("wired_network", Cable::Network), ("power", Cable::Power)] {
            let p = &d["relationships"][key]["parent"];
            let Some(parent) = text(p, "device_id") else { continue };
            let more = &p["details"];
            let socket = count(more, if cable == Cable::Power { "outlet" } else { "port" });
            let wan = text(more, "router").is_some_and(|r| r.to_ascii_lowercase().starts_with("wan"));
            out.push(Link { child: child.clone(), parent, cable, socket, wan, own: count(more, "childPort") });
        }
    }
    out
}

/// The kinds of gear a house is cut off without.
pub fn carries(kind: &str) -> bool {
    ["ROUTER_HUB", "ROUTER", "SWITCH", "HUB", "CONTROL4"].contains(&kind)
}

/// The gear on one socket: id, name and kind.
#[derive(Clone, Debug, PartialEq)]
pub struct On {
    pub id: String,
    pub name: String,
    pub kind: String,
}
impl On {
    pub fn told(all: &[On]) -> Value {
        all.iter().map(|o| json!({ "id": o.id, "name": o.name })).collect()
    }
}

/// The map of one house and the names in it.
pub struct Wiring {
    links: Vec<Link>,
    gear: Vec<Value>,
    /// OvrC answered. Without that, "nothing hangs on it" is not known.
    pub known: bool,
}
impl Wiring {
    fn one(&self, id: &str) -> On {
        let d = self.gear.iter().find(|d| text(d, "deviceId").as_deref() == Some(id));
        On { id: id.into(), name: d.map_or_else(|| "a device OvrC gives no name for".into(), name), kind: d.map(|d| kind(d).0).unwrap_or_default() }
    }
    pub fn on_outlet(&self, box_: &str, outlet: u32) -> Vec<On> {
        self.links.iter().filter(|l| l.cable == Cable::Power && l.parent == box_ && l.socket == Some(outlet)).map(|l| self.one(&l.child)).collect()
    }
    fn on_port(&self, device: &str, wan: bool, n: u32) -> Vec<On> {
        self.links.iter().filter(|l| l.cable == Cable::Network && l.parent == device && l.wan == wan && l.socket == Some(n)).map(|l| self.one(&l.child)).collect()
    }
    /// The port a device itself hangs on the network with.
    fn own_port(&self, device: &str) -> Option<u32> {
        self.links.iter().find(|l| l.cable == Cable::Network && l.child == device)?.own
    }
}

/// One port of a switch or a router.
#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    /// `lan-3`, `wan-1`.
    pub key: String,
    pub wan: bool,
    /// Its place in OvrC's list, from 0.
    pub at: usize,
    pub name: Option<String>,
    speed: Option<String>,
    up: Option<bool>,
    watts: Option<f64>,
    /// Its power is switched off for good. `None`: OvrC does not say.
    powered: Option<bool>,
    /// The number that restarts its power. `None`: it gives no power, or OvrC does not say.
    pub cycle: Option<u32>,
    pub on: Vec<On>,
    /// Why the house may be cut off with it.
    pub feeds: Option<String>,
    /// OvrC has no idea what hangs on it.
    pub unsure: bool,
}
impl Port {
    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| format!("{} {}", if self.wan { "WAN" } else { "Port" }, self.at + 1))
    }
    pub fn on_words(&self) -> String {
        self.on.iter().map(|o| format!("\"{}\"", o.name)).collect::<Vec<_>>().join(" and ")
    }
    /// Its power may only be cut by a person who typed its name.
    pub fn strict(&self) -> bool {
        self.feeds.is_some() || self.unsure
    }
    fn told(&self) -> Value {
        json!({
            "port": self.key, "number": self.at + 1, "wan": self.wan, "name": self.name, "label": self.label(), "speed": self.speed, "up": self.up, "watts": self.watts,
            "on": On::told(&self.on), "network": self.feeds.is_some(), "why_network": self.feeds, "powered": self.powered, "can_restart": self.cycle.is_some() && self.powered != Some(false), "can_power": self.cycle.is_some() && self.powered.is_some(), "restart_by_name": self.strict(),
            "why_not_restart": self.cycle.is_none().then_some("This port gives no power to what is plugged into it, so there is nothing to restart."),
        })
    }
}

/// The ports in OvrC's answers. The numbers of the power settings are the ones a restart takes; the two lists belong together
/// by their order, as on OvrC's page.
pub fn ports_in(config: &Value, power: Option<&Value>, w: &Wiring, device: &str) -> Option<Vec<Port>> {
    let list = |k: &str| config.get(k).and_then(Value::as_array).cloned();
    let (lan, wan) = (list("lanPorts"), list("wanPorts"));
    if lan.is_none() && wan.is_none() {
        return None;
    }
    let power = power.and_then(|p| p.get("settings")).and_then(Value::as_array);
    let own = w.own_port(device);
    let mut out = Vec::new();
    for (wan, list) in [(true, wan.unwrap_or_default()), (false, lan.unwrap_or_default())] {
        for (at, p) in list.iter().enumerate() {
            let n = at as u32 + 1;
            let set = power.filter(|_| !wan).and_then(|s| s.get(at));
            let gives = is(p, "isSfp") != Some(true) && (is(p, "hasPoe") == Some(true) || p.get("poePower").is_some_and(|x| !x.is_null()) || set.is_some());
            let speed = text(p, "actualSpeed").or_else(|| text(p, "setSpeed"));
            let on = w.on_port(device, wan, n);
            let own = !wan && own == Some(n);
            let named = text(p, "name");
            let feeds = if wan {
                Some("the internet comes in through it".to_string())
            } else if own {
                Some("it is this device's own line to the network".into())
            } else if let Some(o) = on.iter().find(|o| carries(&o.kind)) {
                Some(format!("\"{}\" is plugged into it", o.name))
            } else {
                named.as_deref().filter(|n| feeds_the_network(n)).map(|_| "its name says so".to_string())
            };
            out.push(Port {
                key: format!("{}-{n}", if wan { "wan" } else { "lan" }),
                wan,
                at,
                up: speed.as_deref().map(|s| !s.eq_ignore_ascii_case("not connected")),
                speed: speed.filter(|s| !s.eq_ignore_ascii_case("not connected")),
                watts: set.and_then(|s| s.get("powerConsumption")).or_else(|| p.get("poePower")).and_then(|x| x.as_f64().or_else(|| x.as_str()?.trim().parse().ok())),
                powered: set.filter(|_| gives).and_then(|s| text(s, "maxPowerAllocation")).map(|m| !m.eq_ignore_ascii_case("DISABLED")),
                cycle: set.filter(|_| gives).and_then(|s| count(s, "number")),
                unsure: on.is_empty() && !own && !wan,
                name: named,
                on,
                feeds,
            });
        }
    }
    Some(out)
}

const NO_PORTS: &str = "OvrC did not show the ports of this device in a way the program knows, so nothing can be changed here.";

/// What a device's page in OvrC shows as its own web pages.
#[derive(Clone, Debug, PartialEq)]
pub struct Web {
    pub port: u32,
    pub protocol: String,
    pub through: Option<String>,
}
pub fn web_pages(v: &Value) -> Vec<Web> {
    let mut out: Vec<Web> = v
        .get("webConnectDetails")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|w| Some(Web { port: count(w, "port")?, protocol: text(w, "protocol").map(|p| p.to_ascii_uppercase()).filter(|p| p == "HTTP" || p == "HTTPS")?, through: text(w, "proxyDeviceId") }))
        .collect();
    out.sort_by_key(|w| w.port);
    out
}

/// Something that happened, newest first.
fn happened(list: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = list
        .iter()
        .filter_map(|a| {
            let at = time(a.get("dateTime").or_else(|| a.get("createdAt")));
            Some(json!({ "at": at, "says": text(a, "display")?, "device": text(a, "deviceId"), "name": text(a, "deviceName"), "by_person": text(a, "source").map(|s| !s.eq_ignore_ascii_case("DEVICE")) }))
        })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a["at"].as_u64()));
    out
}

impl Desk {
    /// OvrC's map of a house. Never an error: without it, nothing about a cable is known.
    pub async fn wiring(&self, location: &str, fresh: bool) -> Wiring {
        let none = Wiring { links: Vec::new(), gear: Vec::new(), known: false };
        let Ok(l) = Id::new(location) else { return none };
        let map = self.got(&format!("links:{l}"), 300, fresh, Call::Links(l.clone()), Tries::Once).await.ok();
        let gear = self.device_rows(&l, false).await.ok().and_then(|g| rows(&g.v, &["items"]).ok().cloned()).unwrap_or_default();
        match map {
            Some(m) => Wiring { links: links_in(&m.v), gear, known: m.v.get("device_relationships").is_some() },
            None => Wiring { gear, ..none },
        }
    }

    pub(super) async fn links(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        let p = self.place(&l).await?;
        let w = self.wiring(l.as_str(), a.bool_or("again", false)?).await;
        let list: Vec<Value> = w
            .links
            .iter()
            .map(|x| {
                let (c, p) = (w.one(&x.child), w.one(&x.parent));
                let by = match (x.cable, x.socket) {
                    (Cable::Power, Some(n)) => format!("outlet {n}"),
                    (Cable::Network, Some(n)) if x.wan => format!("internet port {n}"),
                    (Cable::Network, Some(n)) => format!("port {n}"),
                    _ => "a place OvrC does not know".into(),
                };
                json!({ "device": x.child, "name": c.name, "on": x.parent, "on_name": p.name, "cable": if x.cable == Cable::Power { "power" } else { "network" }, "socket": x.socket, "says": format!("{} is plugged into {}, {by}", c.name, p.name) })
            })
            .collect();
        let says = if !w.known { "OvrC has no map of what is plugged in where for this house." } else if list.is_empty() { "OvrC knows no cable in this house yet." } else { "What is plugged in where, as OvrC knows it." };
        Ok(json!({ "location": { "id": p.id, "name": p.name }, "known": w.known, "links": list, "says": says }))
    }

    /// The device, its house and its ports, read now or a moment ago.
    pub(super) async fn ports_of(&self, id: &Id, fresh: bool) -> AreaResult<(Arc<Got>, Place, Option<Vec<Port>>, Value)> {
        let d = self.details(id, fresh).await?;
        if !["SWITCH", "ROUTER_HUB", "ROUTER"].contains(&kind(&d.v).0.as_str()) {
            return Err(AreaError::bad_request("Only a switch or a router has ports."));
        }
        let place = self.place_of(&d.v).await?;
        let c = self.got(&format!("ports:{id}"), 60, fresh, Call::Ports(id.clone()), Tries::Patient).await?;
        let power = soft(self.got(&format!("port-power:{id}"), 60, fresh, Call::PortPower(id.clone()), Tries::Once).await).ok().flatten();
        let w = self.wiring(&place.id, fresh).await;
        let ports = ports_in(&c.v, power.as_ref().map(|p| &p.v), &w, id.as_str());
        Ok((d, place, ports, c.v.clone()))
    }

    pub(super) async fn ports(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let (d, _, ports, _) = self.ports_of(&id, a.bool_or("again", false)?).await?;
        let list: Vec<Value> = ports.iter().flatten().map(Port::told).collect();
        let says = if ports.is_none() { NO_PORTS.to_string() } else { format!("{} ports", list.len()) };
        Ok(json!({ "at": now(), "device": { "id": id.as_str(), "name": name(&d.v) }, "known": ports.is_some(), "can_go_back": self.has_kept("ports", &id), "ports": list, "says": says }))
    }

    /// What happened: to one device, or in a house to the network or the power.
    pub(super) async fn activities(&self, a: &Args) -> AreaResult {
        let (key, call) = match (a.opt_str("device")?, a.opt_str("location")?) {
            (Some(d), _) => {
                let d = Id::new(d)?;
                (format!("happened:{d}"), Call::DeviceActivities(d))
            }
            (None, Some(l)) => {
                let l = Id::new(l)?;
                let power = match a.str_or("of", "network")? {
                    "network" => false,
                    "power" => true,
                    _ => return Err(AreaError::bad_request("\"of\" is network or power.")),
                };
                (format!("happened:{l}:{power}"), Call::HouseActivities { location: l, power })
            }
            _ => return Err(AreaError::bad_request("Give a device or a location.")),
        };
        let g = self.got(&key, 60, a.bool_or("again", false)?, call, Tries::Patient).await?;
        let list = happened(rows(&g.v, &["items", "activities"])?);
        let says = if list.is_empty() { "OvrC noted nothing here lately." } else { "Newest first." };
        Ok(json!({ "at": g.at, "items": list, "says": says }))
    }

    /// Who is on the network of a house. A POST that only reads, as OvrC's page has it.
    pub(super) async fn clients(&self, a: &Args) -> AreaResult {
        let (key, call) = match (a.opt_str("device")?, a.opt_str("location")?, a.opt_str("customer")?) {
            (Some(d), ..) => (format!("clients:{d}"), Clients::Device(Id::new(d)?)),
            (None, Some(l), _) => (format!("clients:{l}"), Clients::Location(Id::new(l)?)),
            (None, None, Some(c)) => (format!("clients:{c}"), Clients::Customer(Id::new(c)?)),
            _ => return Err(AreaError::bad_request("Give a device, a location or a customer.")),
        };
        let g = self.got(&key, 300, a.bool_or("again", false)?, Call::Clients(call), Tries::Once).await?;
        let mut out = Vec::new();
        for (k, wifi) in [("wireless", true), ("wired", false)] {
            for c in g.v.get(k).and_then(Value::as_array).into_iter().flatten() {
                let one = |k: &str| text(c, k);
                out.push(json!({
                    "name": one("WirelessProfileName").or_else(|| one("Name")), "maker": one("Mfg"), "mac": one("Mac"), "address": one("Ip"), "wifi": wifi,
                    "through": one("Source"), "network": one("Ssid"), "band": one("Int"), "signal": number(c, "Rssi"),
                }));
            }
        }
        let known = ["wireless", "wired", "networkDevices"].iter().any(|k| g.v.get(*k).is_some());
        out.sort_by_key(|c| (c["name"].is_null(), c["name"].as_str().unwrap_or("").to_lowercase()));
        let says = match (known, out.len()) {
            (false, _) => "OvrC does not say who is on this network. It only knows that from its own routers and access points.".to_string(),
            (true, 1) => "1 on the network".into(),
            (true, n) => format!("{n} on the network"),
        };
        Ok(json!({ "at": g.at, "known": known, "clients": out, "says": says }))
    }

    /// The numbers of a house, with the last speed test and the last ping test. Starts none.
    pub(super) async fn overview(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        let p = self.place(&l).await?;
        let g = self.got(&format!("overview:{l}"), 60, a.bool_or("again", false)?, Call::Dashboard(l.clone()), Tries::Patient).await?;
        let v = g.v.get("items").filter(|x| x.is_object()).unwrap_or(&g.v);
        let n = |k: &str| number(v, k);
        let speed = |k: &str| v.get(k).and_then(|x| x.as_f64().or_else(|| x.as_str()?.trim().parse().ok()));
        let ping = |k: &str| v.get(k).filter(|x| x.is_object()).and_then(|x| Some(json!({ "ms": x.get("result")?.as_f64().filter(|r| *r > 0.0)?, "host": text(x, "host"), "at": time(x.get("time")) })));
        Ok(json!({
            "at": g.at, "location": { "id": p.id, "name": p.name, "customer": p.customer },
            "online": n("connected"), "limited": n("degraded"), "offline": n("disconnected"), "devices": n("totalDevices"), "updates": n("firmwareUpdates"),
            "routers": n("routers"), "switches": n("switches"), "access_points": n("waps"), "public_address": text(v, "publicIP"),
            "speed": speed("lastDownload").map(|d| json!({ "down": d, "up": speed("lastUpload"), "at": time(v.get("lastSpeedTestTime")) })),
            "ping_house": ping("lastLanPingTest"), "ping_internet": ping("lastWanPingTest"),
            "can_speed": is(v, "canRunSpeedTest"), "can_ping": is(v, "canRunPingTest"),
        }))
    }

    /// The numbers of the whole company, and how many notices nobody looked at.
    pub(super) async fn totals(&self) -> AreaResult {
        let c = soft(self.got("totals", 120, false, Call::CustomerCounts, Tries::Patient).await)?;
        let n = |k: &str| c.as_ref().and_then(|c| number(&c.v, k));
        let new = soft(self.got("unseen", 60, false, Call::NoticeCount, Tries::Patient).await)?;
        let unseen = new.as_ref().and_then(|g| ["count", "totalCount", "unread", "unreadCount"].iter().find_map(|k| number(&g.v, k)));
        Ok(json!({ "customers": n("customerCount"), "attention": n("needsAttentionCount"), "updates": n("firmwareUpdateCount"), "unverified": n("unverifiedLocationCount"), "shared_in": n("sharedInCount"), "shared_out": n("sharedOutCount"), "unseen": unseen }))
    }

    /// Ping or trace from a device of the house. Only on a click: it works in the house.
    pub(super) async fn reach(&self, a: &Args) -> AreaResult {
        let host = a.str("host")?.trim().to_string();
        let good = !host.is_empty() && host.len() <= 253 && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:_".contains(&b)) && !host.starts_with('-');
        if !good {
            return Err(AreaError::bad_request("Give an address or a name, like 192.168.1.1 or google.com."));
        }
        let from = match a.opt_str("device")? {
            Some(d) => Id::new(d)?,
            None => {
                let l = Id::new(a.str("location")?)?;
                let h = self.header(&l, false).await?.hub_device.ok_or_else(|| AreaError::conflict("OvrC does not say which device is the hub of this house, so nothing there can ask."))?;
                Id::new(&h)?
            }
        };
        let d = self.details(&from, false).await?;
        let trace = a.bool_or("trace", false)?;
        let v = self.ask(if trace { Call::Trace { device: from.clone(), host: host.clone() } } else { Call::Ping { device: from.clone(), host: host.clone() } }, Tries::Once).await?;
        let n = name(&d.v);
        let mut out = json!({ "from": { "id": from.as_str(), "name": n }, "host": host });
        if trace {
            let lines: Vec<String> = text(&v, "raw").map(|r| r.lines().map(str::to_string).filter(|l| !l.trim().is_empty()).take(80).collect()).unwrap_or_default();
            out["says"] = json!(if lines.is_empty() { "OvrC answered without a way to show.".to_string() } else { format!("The way from {n} to {host}:") });
            out["lines"] = json!(lines);
            return Ok(out);
        }
        let (sent, back) = (number(&v, "packetsSent"), number(&v, "packetsReceived"));
        let ms = v.get("rttAverage").and_then(|x| x.as_f64().or_else(|| x.as_str()?.trim().parse().ok()));
        let there = back.map(|b| b > 0);
        out["there"] = json!(there);
        out["ms"] = json!(ms);
        out["says"] = json!(match (there, ms) {
            (Some(true), Some(ms)) => format!("{host} answers {n}: {} of {} came back, {ms:.0} ms.", back.unwrap_or(0), sent.unwrap_or(0)),
            (Some(true), None) => format!("{host} answers {n}."),
            (Some(false), _) => format!("{host} does not answer {n}. Some devices never answer a ping."),
            (None, _) => "OvrC answered in a way this program does not know.".into(),
        });
        Ok(out)
    }
}
