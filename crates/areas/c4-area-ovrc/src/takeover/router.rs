//! The network of a house: what its router hands out and lets through, the way to the internet, the own address of a device, and
//! what the hub looks at (`native/OVRC-FULL.md`, slice 5). The fields are the ones of OvrC's own page (`index-Ck7gTyar.js`,
//! `index-C5P1lKgh.js`, December 2026); nobody on our side has ever sent one of the changes.
//!
//! OvrC takes each of these pieces whole: a short list would wipe the rest. So every change reads it now, keeps a copy, changes
//! one thing, sends all of it, reads again and compares; and `network_back` puts the copy back. What can cut the house off is for
//! a person only.

use super::change::What;
use super::gear::for_a_person;
use super::watt::{body_of_watt, of_watt};
use super::{is, told, Todo as Any};
use crate::house::{at_address, kind, mac, macs_of, mine, name, number, rows, text, time, Line, Place};
use crate::way::Tries;
use crate::wire::{colons, Call, Id, Part};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::net::Ipv4Addr;

/// Which router: this one, or the one of this house.
#[derive(Clone, Debug, PartialEq)]
pub enum Which {
    Device(Id),
    House(Id),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    /// The same address for this device from now on. Without an address the one it has now.
    Reserve { at: Which, mac: String, address: Option<Ipv4Addr>, name: Option<String> },
    Unreserve { at: Which, mac: String },
    Range { device: Id, network: String, from: Ipv4Addr, to: Ipv4Addr },
    /// The DNS servers a range gives along. None: the router asks for them itself.
    RangeDns { device: Id, network: String, dns: Vec<Ipv4Addr> },
    Vlan { device: Id, vlan: i64, name: Option<String>, routing: Option<bool> },
    /// The port is for the router's own page, when it opens to the internet.
    Firewall { device: Id, what: String, on: bool, port: Option<u16> },
    ForwardAdd { device: Id, name: String, address: Ipv4Addr, port: u16, to: u16, inside: u16, protocol: String },
    Forward { device: Id, name: String, port: i64, to: Do },
    Internet { device: Id, line: usize, fixed: Option<(Ipv4Addr, Ipv4Addr, Ipv4Addr)>, dns: Vec<Ipv4Addr> },
    AutoRestart { device: Id, on: bool },
    Address { device: Id, fixed: Option<(Ipv4Addr, Ipv4Addr, Ipv4Addr)>, dns: Vec<Ipv4Addr> },
    /// `person`: it came through the op for persons only.
    Back { device: Id, part: Part, person: bool },
    WatchPort { location: Id, port: u16, add: Option<(String, String)> },
    WatchVlan { location: Id, vlan: i64, add: Option<(Ipv4Addr, Ipv4Addr)> },
    AutoClaim { location: Id, on: bool },
    Filter { location: Id, on: bool, level: Option<String> },
    Pro { location: Id, what: &'static str, every: Option<i64>, by: Option<Id> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    On,
    Off,
    Remove,
}

/// The pieces that can be put back, by the word an op takes, and what they are called.
const PIECES: [(&str, Part, &str); 20] = [
    ("reservations", Part::Reservations, "the fixed addresses"),
    ("ranges", Part::Ranges, "the address ranges"),
    ("vlans", Part::Vlans, "the VLANs"),
    ("firewall", Part::Firewall, "the firewall"),
    ("forwards", Part::Forwards, "the port forwards"),
    ("internet", Part::Internet, "the internet connection"),
    ("auto_restart", Part::AutoRestart, "the restart by the clock"),
    ("address", Part::Address, "its own network address"),
    ("watch_ports", Part::HubPorts, "the ports the hub looks at"),
    ("watch_vlans", Part::HubVlans, "the networks the hub looks at"),
    // Of a WattBox (`watt.rs`).
    ("hosts", Part::Hosts, "the addresses it pings and the rules of its outlets"),
    ("host_times", Part::HostTimes, "how often it pings"),
    ("timers", Part::Timers, "the timers"),
    ("battery", Part::Battery, "the settings of the battery"),
    ("battery_alarm", Part::BatteryAlarm, "the alarm of the battery"),
    ("voltage", Part::Voltage, "the voltage range"),
    ("telnet", Part::Local, "telnet in the house"),
    ("buttons", Part::Buttons, "the buttons"),
    ("sensors", Part::Sensors, "the names of the sensors"),
    ("alarms", Part::Alarms, "the alarms"),
];
pub(super) fn key(p: Part) -> &'static str {
    match p {
        Part::Filter => "filter",
        Part::Pro => "pro",
        p => PIECES.iter().find(|x| x.1 == p).map_or("?", |x| x.0),
    }
}
/// These cut nobody off, so an AI may put the question.
fn mild(p: Part) -> bool {
    matches!(p, Part::Reservations | Part::HubPorts | Part::HubVlans)
}

/// The switches of the firewall, with their fields and what they do.
const FIREWALL: [(&str, &str); 9] = [
    ("enableFirewall", "The firewall itself"),
    ("enableSPI", "Look at the state of each connection"),
    ("blockICMPBroadcast", "Do not answer pings to everybody"),
    ("dosPrevention", "Protect against floods of traffic"),
    ("blockWAN", "Do not answer pings from the internet"),
    ("remoteManagement", "The router's own page can be opened from the internet"),
    ("multicastPassthrough", "Let multicast through"),
    ("IPSecPassthrough", "Let IPSec through"),
    ("pptpPassthrough", "Let PPTP through"),
];
/// Switched this way the house is more open than before.
fn opens(what: &str, on: bool) -> bool {
    match what {
        "remoteManagement" => on,
        "enableFirewall" | "enableSPI" | "dosPrevention" | "blockWAN" | "blockICMPBroadcast" => !on,
        _ => false,
    }
}

/// The levels of the content filter, as OvrC's page names them.
const LEVELS: [&str; 4] = ["BASIC", "LIGHT", "MEDIUM", "STRICT"];
const PROTOCOLS: [&str; 5] = ["SSH", "TELNET", "HTTP", "HTTPS", "RAW"];
/// What the hub does by the clock: the word of the op, its field, what it is, and how often OvrC's page lets it.
const CLOCKS: [(&str, &str, &str, &[i64]); 4] = [
    ("search", "deviceDiscovery", "the search for devices", &[3600, 28800, 86400]),
    ("speed", "speedTest", "the speed test", &[86400]),
    ("ping_house", "lanPingTest", "the ping inside the house", &[3600, 21600, 43200, 86400]),
    ("ping_internet", "wanPingTest", "the ping to the internet", &[3600, 21600, 43200, 86400]),
];

impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::Reserve { .. } | Todo::Unreserve { .. } => "reserve",
            Todo::Range { .. } | Todo::RangeDns { .. } => "range_change",
            Todo::Vlan { .. } => "vlan_change",
            Todo::Firewall { .. } => "firewall_change",
            Todo::ForwardAdd { .. } | Todo::Forward { .. } => "forward_change",
            Todo::Internet { .. } => "internet_change",
            Todo::AutoRestart { .. } => "auto_restart",
            Todo::Address { .. } => "address_change",
            Todo::Back { person: false, .. } => "reservations_back",
            Todo::Back { part, .. } if of_watt(*part) => "power_back",
            Todo::Back { .. } => "network_back",
            Todo::WatchPort { .. } | Todo::WatchVlan { .. } => "hub_watch",
            Todo::AutoClaim { .. } => "auto_claim",
            Todo::Filter { .. } => "filter_change",
            Todo::Pro { .. } => "hub_clock",
        }
    }
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        match self {
            Todo::Reserve { at, mac, .. } | Todo::Unreserve { at, mac } => {
                let at = match at {
                    Which::Device(d) => ("device", d.to_string()),
                    Which::House(l) => ("location", l.to_string()),
                };
                vec![at, ("mac", mac.clone())]
            }
            Todo::Range { device, network, .. } | Todo::RangeDns { device, network, .. } => vec![("device", device.to_string()), ("network", network.clone())],
            Todo::Back { device, part, .. } => vec![("device", device.to_string()), ("what", key(*part).into())],
            Todo::Vlan { device, .. } | Todo::Firewall { device, .. } | Todo::ForwardAdd { device, .. } | Todo::Forward { device, .. } | Todo::Internet { device, .. } | Todo::AutoRestart { device, .. } | Todo::Address { device, .. } => vec![("device", device.to_string())],
            Todo::WatchPort { location, .. } | Todo::WatchVlan { location, .. } | Todo::AutoClaim { location, .. } | Todo::Filter { location, .. } | Todo::Pro { location, .. } => vec![("location", location.to_string())],
        }
    }
    pub(super) fn whose(&self) -> Option<Id> {
        match self {
            Todo::Reserve { at: Which::House(l), .. } | Todo::Unreserve { at: Which::House(l), .. } => Some(l.clone()),
            Todo::WatchPort { location, .. } | Todo::WatchVlan { location, .. } | Todo::AutoClaim { location, .. } | Todo::Filter { location, .. } | Todo::Pro { location, .. } => Some(location.clone()),
            _ => None,
        }
    }
}

// ------------------------------------------------------------------- what came with the op

fn bad(m: impl Into<String>) -> AreaError {
    AreaError::bad_request(m)
}
fn an_ip(s: &str) -> AreaResult<Ipv4Addr> {
    s.trim().parse().map_err(|_| bad(format!("This is not an address like 192.168.1.20: {}", s.trim())))
}
fn a_label(s: &str) -> AreaResult<String> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > 64 || s.chars().any(char::is_control) { Err(bad("A name has 1 to 64 characters.")) } else { Ok(s.to_string()) }
}
/// `255.255.255.0`: ones and then zeros.
fn a_mask(s: &str) -> AreaResult<Ipv4Addr> {
    let m = an_ip(s)?;
    let b = u32::from(m);
    if b == 0 || b.leading_ones() + b.trailing_zeros() != 32 { Err(bad(format!("This is not a subnet mask like 255.255.255.0: {m}"))) } else { Ok(m) }
}
fn a_port(a: &Args, k: &str) -> AreaResult<u16> {
    u16::try_from(a.i64(k)?).ok().filter(|p| *p > 0).ok_or_else(|| bad("A port is a number from 1 to 65535."))
}
fn within(ip: Ipv4Addr, net: Ipv4Addr, mask: Ipv4Addr) -> bool {
    u32::from(ip) & u32::from(mask) == u32::from(net) & u32::from(mask)
}
/// The first and the last address of a network belong to nobody.
fn edge(ip: Ipv4Addr, mask: Ipv4Addr) -> bool {
    let host = u32::from(ip) & !u32::from(mask);
    u32::from(mask) < 0xFFFF_FFFE && (host == 0 || host == !u32::from(mask))
}
fn dns_of(a: &Args) -> AreaResult<Vec<Ipv4Addr>> {
    let all: Vec<Ipv4Addr> = ["dns1", "dns2"].iter().filter_map(|k| a.opt_str(k).ok().flatten()).filter(|s| !s.trim().is_empty()).map(an_ip).collect::<AreaResult<_>>()?;
    Ok(all)
}
/// A fixed address with its mask and its gateway, which have to fit together. `None`: by DHCP.
fn fixed_of(a: &Args) -> AreaResult<Option<(Ipv4Addr, Ipv4Addr, Ipv4Addr)>> {
    if a.bool("dhcp")? {
        return Ok(None);
    }
    let (ip, mask, gate) = (an_ip(a.str("address")?)?, a_mask(a.str("mask")?)?, an_ip(a.str("gateway")?)?);
    if ip == gate || edge(ip, mask) || edge(gate, mask) {
        return Err(bad("The address and the gateway have to be two different ones, and neither the first nor the last of their network."));
    }
    if !within(gate, ip, mask) {
        return Err(bad(format!("With the mask {mask} the gateway {gate} is not in the network of {ip}. The device could not reach it.")));
    }
    Ok(Some((ip, mask, gate)))
}

pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let id = |k: &str| Id::new(a.str(k)?);
    let which = || match (a.opt_str("device")?, a.opt_str("location")?) {
        (Some(d), _) => Ok(Which::Device(Id::new(d)?)),
        (None, Some(l)) => Ok(Which::House(Id::new(l)?)),
        _ => Err(bad("Give a router (device) or a house (location).")),
    };
    let piece = |s: &str, watt: bool| {
        let mut all = PIECES.iter().filter(|p| of_watt(p.1) == watt);
        all.clone().find(|p| p.0 == s).map(|p| p.1).ok_or_else(|| bad(format!("\"what\" is one of {}.", all.by_ref().map(|p| p.0).collect::<Vec<_>>().join(", "))))
    };
    Ok(Some(match op {
        "reserve" => {
            let m = mac(a.str("mac")?).ok_or_else(|| bad("This is not a MAC address."))?;
            if a.bool_or("remove", false)? {
                Todo::Unreserve { at: which()?, mac: m }
            } else {
                Todo::Reserve { at: which()?, mac: m, address: a.opt_str("address")?.filter(|s| !s.trim().is_empty()).map(an_ip).transpose()?, name: a.opt_str("name")?.filter(|s| !s.trim().is_empty()).map(a_label).transpose()? }
            }
        }
        "range_change" => {
            let (device, network) = (id("device")?, a.str("network")?.trim().to_string());
            if a.get("from").is_some() || a.get("to").is_some() { Todo::Range { device, network, from: an_ip(a.str("from")?)?, to: an_ip(a.str("to")?)? } } else { Todo::RangeDns { device, network, dns: dns_of(a)? } }
        }
        "vlan_change" => {
            let (name, routing) = (a.opt_str("name")?.map(a_label).transpose()?, if a.get("routing").is_some() { Some(a.bool("routing")?) } else { None });
            if name.is_none() && routing.is_none() {
                return Err(bad("Give a name, or routing."));
            }
            Todo::Vlan { device: id("device")?, vlan: a.i64("vlan")?, name, routing }
        }
        "firewall_change" => {
            let what = a.str("what")?;
            if !FIREWALL.iter().any(|f| f.0 == what) {
                return Err(bad(format!("\"what\" is one of {}.", FIREWALL.map(|f| f.0).join(", "))));
            }
            Todo::Firewall { device: id("device")?, what: what.into(), on: a.bool("on")?, port: if a.get("port").is_some_and(|v| !v.is_null()) { Some(a_port(a, "port")?) } else { None } }
        }
        "forward_change" => match a.str("do")? {
            "add" => {
                let port = a_port(a, "port")?;
                let to = if a.get("port_to").is_some_and(|v| !v.is_null()) { a_port(a, "port_to")? } else { port };
                let inside = if a.get("inside").is_some_and(|v| !v.is_null()) { a_port(a, "inside")? } else { port };
                if to < port || u32::from(inside) + u32::from(to - port) > 65535 {
                    return Err(bad("The last port cannot be smaller than the first one, and none can be above 65535."));
                }
                Todo::ForwardAdd { device: id("device")?, name: a_label(a.str("name")?)?, address: an_ip(a.str("address")?)?, port, to, inside, protocol: a.str_or("protocol", "BOTH")?.trim().to_string() }
            }
            what => Todo::Forward {
                device: id("device")?,
                name: a.str("name")?.to_string(),
                port: a.i64("port")?,
                to: match what {
                    "on" => Do::On,
                    "off" => Do::Off,
                    "remove" => Do::Remove,
                    _ => return Err(bad("\"do\" is add, on, off or remove.")),
                },
            },
        },
        "internet_change" => {
            let (fixed, dns) = (fixed_of(a)?, dns_of(a)?);
            if fixed.is_some() && dns.is_empty() {
                return Err(bad("With a fixed address the router needs at least one DNS server."));
            }
            Todo::Internet { device: id("device")?, line: usize::try_from(a.i64_or("line", 1)?).ok().filter(|n| *n > 0).ok_or_else(|| bad("\"line\" counts from 1."))? - 1, fixed, dns }
        }
        "auto_restart" => Todo::AutoRestart { device: id("device")?, on: a.bool("on")? },
        "address_change" => Todo::Address { device: id("device")?, fixed: fixed_of(a)?, dns: dns_of(a)? },
        "reservations_back" => Todo::Back { device: id("device")?, part: Part::Reservations, person: false },
        "network_back" | "power_back" => Todo::Back { device: id("device")?, part: piece(a.str("what")?, op == "power_back")?, person: true },
        "hub_watch" => {
            let (location, remove) = (id("location")?, a.bool_or("remove", false)?);
            if a.get("vlan").is_some() {
                let vlan = a.i64("vlan")?;
                if !(2..=4094).contains(&vlan) {
                    return Err(bad("The number of a VLAN is 2 to 4094."));
                }
                Todo::WatchVlan { location, vlan, add: if remove { None } else { Some((an_ip(a.str("address")?)?, a_mask(a.str("mask")?)?)) } }
            } else {
                let protocol = a.str_or("protocol", "HTTP")?.trim().to_ascii_uppercase();
                if !PROTOCOLS.contains(&protocol.as_str()) {
                    return Err(bad(format!("\"protocol\" is one of {}.", PROTOCOLS.join(", "))));
                }
                Todo::WatchPort { location, port: a_port(a, "port")?, add: if remove { None } else { Some((a_label(a.str("name")?)?, protocol)) } }
            }
        }
        "auto_claim" => Todo::AutoClaim { location: id("location")?, on: a.bool("on")? },
        "filter_change" => {
            let level = a.opt_str("level")?.map(|l| l.trim().to_ascii_uppercase());
            if level.as_ref().is_some_and(|l| !LEVELS.contains(&l.as_str())) {
                return Err(bad(format!("\"level\" is one of {}.", LEVELS.join(", "))));
            }
            Todo::Filter { location: id("location")?, on: a.bool("on")?, level }
        }
        "hub_clock" => {
            let c = CLOCKS.iter().find(|c| a.str("what").is_ok_and(|w| w == c.0)).ok_or_else(|| bad(format!("\"what\" is one of {}.", CLOCKS.map(|c| c.0).join(", "))))?;
            let every = a.opt_i64("every")?;
            if every.is_some_and(|e| !c.3.contains(&e)) {
                return Err(bad(format!("OvrC allows for {}: {}.", c.2, c.3.iter().map(|e| hours(*e)).collect::<Vec<_>>().join(", "))));
            }
            let by = a.opt_str("by")?.map(Id::new).transpose()?;
            if by.is_some() && !["search", "speed"].contains(&c.0) {
                return Err(bad("Only the search and the speed test have a device that does them."));
            }
            if every.is_none() && by.is_none() {
                return Err(bad("Give how often (every, in seconds) or which device does it (by)."));
            }
            Todo::Pro { location: id("location")?, what: c.0, every, by }
        }
        _ => return Ok(None),
    }))
}

fn hours(s: i64) -> String {
    match s / 3600 {
        0 => "never".into(),
        1 => "every hour".into(),
        24 => "once a day".into(),
        n => format!("every {n} hours"),
    }
}

// ------------------------------------------------------------------- the pieces

const NEW: &str = "OvrC did not show these settings whole, in the way the program knows them, so it does not change them.";
pub(super) fn new() -> AreaError {
    AreaError::unsupported(NEW)
}
pub(super) fn list<'a>(v: &'a Value, k: &str) -> AreaResult<&'a Vec<Value>> {
    v.get(k).and_then(Value::as_array).ok_or_else(new)
}
/// The named fields of an object, all of them there.
pub(super) fn take(v: &Value, fields: &[&str]) -> AreaResult<Value> {
    let mut out = json!({});
    for f in fields {
        out[*f] = v.get(*f).cloned().ok_or_else(new)?;
    }
    Ok(out)
}
fn without(v: &Value, fields: &[&str]) -> Value {
    let mut v = v.clone();
    if let Some(m) = v.as_object_mut() {
        m.retain(|k, _| !fields.contains(&k.as_str()));
    }
    v
}

/// What was read, as the page sends it back when nothing is different.
pub(super) fn body_of(part: Part, v: &Value) -> AreaResult<Value> {
    let v = super::layer(v);
    Ok(match part {
        Part::Reservations => {
            // The page leaves rows without a MAC address out.
            let rows: Vec<Value> = list(v, "reservations")?.iter().filter(|r| text(r, "mac").is_some()).map(|r| take(r, &["description", "enabled", "ip", "mac"])).collect::<AreaResult<_>>()?;
            json!({ "reservations": rows })
        }
        Part::Vlans => json!({ "vlanConfig": list(v, "vlanConfig")? }),
        Part::Firewall => json!({ "firewallConfig": v.get("firewallConfig").filter(|f| f.is_object()).ok_or_else(new)? }),
        Part::Forwards => {
            let rules: Vec<Value> = list(v, "rules")?.iter().map(|r| { let mut r = r.clone(); r["externalIp"] = r.get("wanPortName").cloned().ok_or_else(new)?; Ok(r) }).collect::<AreaResult<_>>()?;
            json!({ "usesSingleInternalPort": is(v, "usesSingleInternalPort").unwrap_or(false), "rules": rules })
        }
        Part::Internet => {
            let (ports, names) = (list(v, "wanPorts")?, list(v, "portConfig")?);
            if ports.is_empty() || names.len() < ports.len() {
                return Err(new());
            }
            let mut all = Vec::new();
            for (p, n) in ports.iter().zip(names) {
                let how = text(p, "connection").ok_or_else(new)?.to_ascii_uppercase();
                if how != "DHCP" && how != "STATIC" {
                    return Err(AreaError::unsupported("This line signs in at the provider with a name and a password (PPPoE). The program does not touch such a line: change it on the router's own page."));
                }
                let mut b = without(p, &["connection", "dns1", "dns2", "gateway", "ip", "mask", "vlanEnable", "vlanID", "username", "password"]);
                let vlan = is(p, "vlanEnable").unwrap_or(false);
                for (k, x) in [
                    ("dnsMode", json!(how)),
                    ("dns1", json!(text(p, "dns1").unwrap_or_default())),
                    ("dns2", json!(text(p, "dns2").unwrap_or_default())),
                    ("staticConnection", json!({ "ip": text(p, "ip").unwrap_or_default(), "mask": text(p, "mask").unwrap_or_default(), "gateway": text(p, "gateway").unwrap_or_default() })),
                    ("name", json!(text(n, "name").unwrap_or_default())),
                    ("speed", json!(text(n, "speed").unwrap_or_default())),
                    ("vlanEnable", json!(vlan)),
                    ("vlanID", if vlan { p.get("vlanID").cloned().ok_or_else(new)? } else { json!(0) }),
                ] {
                    b[k] = x;
                }
                all.push(b);
            }
            json!({ "wanPorts": all, "multiWanConfig": v.get("multiWanConfig").cloned().unwrap_or(Value::Null) })
        }
        Part::AutoRestart => take(v, &["enabled", "time", "weekdays"])?,
        Part::Address => {
            let all = list(v, "interfaces")?;
            if all.is_empty() {
                return Err(new());
            }
            let nets: Vec<Value> = all.iter().map(|i| {
                let mut i = i.clone();
                is(&i, "dhcpEnabled").ok_or_else(new)?;
                for k in ["macAddress", "ipAddress", "subnetMask", "defaultGateway"] {
                    i[k] = json!(text(&i, k).unwrap_or_default());
                }
                Ok(i)
            }).collect::<AreaResult<_>>()?;
            json!({ "interfaces": nets })
        }
        Part::HubPorts => json!({ "ports": list(v, "ports")?.iter().map(|p| take(p, &["desc", "port", "protocol"])).collect::<AreaResult<Vec<_>>>()? }),
        Part::HubVlans => json!({ "vlans": list(v, "vlans")?.iter().map(|p| take(p, &["id", "ip", "subnetMask"])).collect::<AreaResult<Vec<_>>>()? }),
        // One range at a time, and the other two have no list.
        Part::Ranges | Part::Filter | Part::Pro => return Err(new()),
        p => body_of_watt(p, v)?,
    })
}
/// The ranges go one by one: this one, as the page sends a change of it.
fn range_body(net: &Value) -> AreaResult<Value> {
    let mut n = net.clone();
    n["oldGatewayIP"] = net.get("gatewayIP").cloned().ok_or_else(new)?;
    if n.get("totalIPs").is_none_or(Value::is_null) {
        n["totalIPs"] = json!(0);
    }
    Ok(json!({ "subnets": n }))
}
/// A range by the number of its VLAN or by the address of the router in it.
fn range_at(all: &[Value], network: &str) -> AreaResult<usize> {
    let hits: Vec<usize> = all.iter().enumerate().filter(|(_, s)| text(s, "gatewayIP").as_deref() == Some(network) || text(s, "vlanID").as_deref() == Some(network)).map(|x| x.0).collect();
    match hits[..] {
        [one] => Ok(one),
        _ => Err(AreaError::not_found("This router has no such network.")),
    }
}
fn ip_in(v: &Value, k: &str) -> Option<Ipv4Addr> {
    text(v, k)?.parse().ok()
}
/// A name for a network: "Guests (VLAN 20)".
fn net_name(s: &Value) -> String {
    match (text(s, "name"), text(s, "vlanID")) {
        (Some(n), Some(v)) => format!("{n} (VLAN {v})"),
        (Some(n), _) => n,
        (_, Some(v)) => format!("VLAN {v}"),
        _ => text(s, "gatewayIP").unwrap_or_else(|| "without a name".into()),
    }
}

/// The same setting, whatever order the lists are in and whatever more OvrC tells about it.
fn same(part: Part, want: &Value, got: &Value) -> bool {
    let k = match part {
        Part::Reservations => "reservations",
        Part::Vlans => "vlanConfig",
        Part::Forwards => "rules",
        Part::HubPorts => "ports",
        Part::HubVlans => "vlans",
        Part::Timers => "schedules",
        Part::Alarms => "alarms",
        // The name and the port of the web page go along, and are not in the read.
        Part::Address => return covers(&want["interfaces"], &got["interfaces"]),
        _ => return covers(want, got),
    };
    let empty = Vec::new();
    let (a, b) = (want[k].as_array().unwrap_or(&empty), got[k].as_array().unwrap_or(&empty));
    a.len() == b.len() && a.iter().all(|x| b.iter().any(|y| covers(x, y)))
}
/// Everything that was sent stands in what was read. Letters of a MAC address may be written another way.
pub(super) fn covers(want: &Value, got: &Value) -> bool {
    match (want, got) {
        (Value::Object(a), Value::Object(b)) => a.iter().all(|(k, v)| b.get(k).map_or(v.is_null(), |x| covers(v, x))),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| covers(a, b)),
        (Value::String(a), Value::String(b)) => a.trim().eq_ignore_ascii_case(b.trim()),
        (a, b) => a == b,
    }
}

/// What a change is about: the device or the house, its name, and where it is.
pub(super) struct At<'a> {
    id: &'a Id,
    name: String,
    place: Place,
}
pub(super) fn at_of(id: &Id, name: String, place: Place) -> At<'_> {
    At { id, name, place }
}
/// One change of a whole piece.
pub(super) struct Piece {
    pub part: Part,
    /// What was read.
    pub raw: Value,
    pub body: Value,
    pub says: String,
    pub warnings: Vec<String>,
    pub typed: Option<String>,
    pub done: String,
}

const WHOLE: &str = "OvrC takes these settings in one piece. The program sends the rest back as it is, and keeps the old ones, so that they can be put back.";

impl Desk {
    pub(super) async fn network_do(&self, t: &Todo, said: Option<String>) -> AreaResult {
        match t {
            Todo::Reserve { at, mac, address, name } => self.reserve(t, at, mac, *address, name.as_ref(), said).await,
            Todo::Unreserve { at, mac } => self.unreserve(t, at, mac, said).await,
            Todo::Range { device, network, from, to } => self.range(t, device, network, Some((*from, *to)), &[], said).await,
            Todo::RangeDns { device, network, dns } => self.range(t, device, network, None, dns, said).await,
            Todo::Vlan { device, vlan, name, routing } => self.vlan(t, device, *vlan, name.as_ref(), *routing, said).await,
            Todo::Firewall { device, what, on, port } => self.firewall(t, device, what, *on, *port, said).await,
            Todo::ForwardAdd { .. } => self.forward_add(t, said).await,
            Todo::Forward { device, name, port, to } => self.forward(t, device, name, *port, *to, said).await,
            Todo::Internet { device, line, fixed, dns } => self.internet(t, device, *line, *fixed, dns, said).await,
            Todo::AutoRestart { device, on } => self.auto_restart(t, device, *on, said).await,
            Todo::Address { device, fixed, dns } => self.address_change(t, device, *fixed, dns, said).await,
            Todo::Back { device, part, person } => self.network_back(t, device, *part, *person, said).await,
            Todo::WatchPort { location, port, add } => self.watch_port(t, location, *port, add.as_ref(), said).await,
            Todo::WatchVlan { location, vlan, add } => self.watch_vlan(t, location, *vlan, *add, said).await,
            Todo::AutoClaim { location, on } => self.auto_claim(t, location, *on, said).await,
            Todo::Filter { location, on, level } => self.filter(t, location, *on, level.as_deref(), said).await,
            Todo::Pro { location, what, every, by } => self.pro(t, location, what, *every, by.as_ref(), said).await,
        }
    }
    fn ask_network(&self, t: &Todo, said: &Option<String>, name: &str, says: &str, warnings: Vec<String>, typed: Option<String>) -> AreaResult<()> {
        self.asked(&Any::Network(Box::new(t.clone())), said, name, says, warnings, typed)
    }

    pub(super) async fn part(&self, p: Part, id: &Id, fresh: bool) -> AreaResult<Value> {
        let tries = if fresh { Tries::Patient } else { Tries::Once };
        Ok(self.got(&format!("part:{}:{id}", key(p)), 60, fresh, Call::Part(p, id.clone()), tries).await?.v.clone())
    }

    /// The router that is meant, read now, in a house that is his.
    async fn the_router(&self, at: &Which, fresh: bool) -> AreaResult<(Id, Value, Place)> {
        let id = match at {
            Which::Device(d) => d.clone(),
            Which::House(l) => {
                let list = self.device_rows(l, fresh).await?;
                let mut routers = rows(&list.v, &["items"])?.iter().filter(|d| mine(d) && ["ROUTER_HUB", "ROUTER"].contains(&kind(d).0.as_str()));
                let one = routers.next().ok_or_else(|| AreaError::new(404, "no_router", "OvrC has no router of its own in this house."))?;
                Id::new(&text(one, "deviceId").unwrap_or_default())?
            }
        };
        let d = self.details(&id, fresh).await?;
        if !["ROUTER_HUB", "ROUTER"].contains(&kind(&d.v).0.as_str()) {
            return Err(bad("Only a router has these settings."));
        }
        let place = self.place_of(&d.v).await?;
        Ok((id, d.v.clone(), place))
    }
    /// The same for a change: not in the house of another dealer, and only when it answers.
    async fn router_to_change(&self, at: &Which, said: bool) -> AreaResult<(Id, String, Place)> {
        let (id, v, place) = self.the_router(at, true).await?;
        self.refuse_shared(Some(&Id::new(&place.id)?), None, said).await?;
        self.it_answers(&v)?;
        Ok((id, name(&v), place))
    }
    pub(super) fn it_answers(&self, v: &Value) -> AreaResult<()> {
        if super::updates::updating(v) {
            return Err(AreaError::conflict(super::updates::BUSY));
        }
        if matches!(Line::of(v), Line::Gone | Line::HubOnly) { Err(AreaError::conflict("It does not answer OvrC, so nothing can be changed on it from here.")) } else { Ok(()) }
    }

    /// Ask, keep the old ones, send the whole piece once, read it again and compare.
    async fn send_piece(&self, t: &Todo, at: At<'_>, p: Piece, said: Option<String>) -> AreaResult {
        self.send_whole(&Any::Network(Box::new(t.clone())), at, p, said).await
    }
    pub(super) async fn send_whole(&self, t: &Any, at: At<'_>, p: Piece, said: Option<String>) -> AreaResult {
        let mut warnings = p.warnings;
        warnings.push(WHOLE.into());
        self.asked(t, &said, &at.name, &p.says, warnings, p.typed)?;
        let _busy = self.begin(at.id.as_str())?;
        let r = self.prepared(What::Part { part: p.part, of: at.id.clone(), body: p.body.clone() })?;
        self.keep_record(key(p.part), at.id, p.raw)?;
        let went = self.send(r).await?;
        self.stale(&[&format!("detail:{}", at.id), &format!("devices:{}", at.place.id)]);
        let after = match self.part(p.part, at.id, true).await {
            Ok(v) if p.part == Part::Ranges => list(super::layer(&v), "subnets").ok().map(|all| all.iter().any(|s| covers(&without(&p.body["subnets"], &["oldGatewayIP", "totalIPs"]), s))),
            Ok(v) => body_of(p.part, &v).ok().map(|now| same(p.part, &p.body, &now)),
            Err(_) => None,
        };
        let says = match after {
            Some(true) => p.done,
            _ if of_watt(p.part) => "It was sent, and OvrC does not show it like this yet. A WattBox can need some minutes. Look again before you repeat it; \"Put the old ones back\" is there too.".into(),
            Some(false) => "OvrC took it, and does not show it whole yet. A router can need half a minute. Look again before you repeat it; \"Put the old ones back\" is there too.".into(),
            None => "It was sent. OvrC does not show the settings right now, because the device may be starting its network anew. Look again in a minute.".into(),
        };
        Ok(told(&went, after, says, json!({ "device": at.id.as_str(), "what": key(p.part), "can_go_back": true })))
    }

    // --------------------------------------------------------------- the same address for a device

    /// What the router always gives to the same device, and its ranges. For the pages Plan and Network too.
    pub(super) async fn reservations(&self, a: &Args) -> AreaResult {
        let again = a.bool_or("again", false)?;
        let at = match (a.opt_str("device")?, a.opt_str("location")?) {
            (Some(d), _) => Which::Device(Id::new(d)?),
            (None, Some(l)) => Which::House(Id::new(l)?),
            _ => return Err(bad("Give a router (device) or a house (location).")),
        };
        let (id, v, place) = match self.the_router(&at, again).await {
            // No router of OvrC in a house is an answer and no error.
            Err(e) if e.code == "no_router" => return Ok(json!({ "at": now(), "router": null, "known": false, "reservations": [], "networks": [], "can_go_back": false, "says": format!("{} The router of this house has its own page for fixed addresses.", e.message) })),
            r => r?,
        };
        let raw = self.part(Part::Reservations, &id, again).await?;
        let nets = soft(self.part(Part::Ranges, &id, again).await)?;
        let gear = self.device_rows(&Id::new(&place.id)?, false).await?;
        let gear = rows(&gear.v, &["items"])?;
        let known = body_of(Part::Reservations, &raw).ok();
        let all: Vec<Value> = known.iter().flat_map(|b| b["reservations"].as_array().into_iter().flatten()).map(|r| {
            let m = text(r, "mac").and_then(|m| mac(&m));
            let d = gear.iter().find(|d| m.as_ref().is_some_and(|m| macs_of(d).contains(m)));
            json!({ "name": text(r, "description"), "address": text(r, "ip"), "mac": m.map(|m| colons(&m)).or_else(|| text(r, "mac")), "on": is(r, "enabled"), "device": d.and_then(|d| text(d, "deviceId")), "device_name": d.map(name), "has_now": d.and_then(at_address) })
        }).collect();
        let networks: Vec<Value> = nets.iter().flat_map(|n| super::layer(n).get("subnets").and_then(Value::as_array).into_iter().flatten()).map(net_told).collect();
        let says = match (&known, all.len()) {
            (None, _) => NEW.to_string(),
            (_, 0) => "No device has a fixed address from this router yet.".into(),
            (_, 1) => "1 device always gets the same address.".into(),
            (_, n) => format!("{n} devices always get the same address."),
        };
        Ok(json!({ "at": now(), "router": { "id": id.as_str(), "name": name(&v), "location": place.id }, "known": known.is_some(), "reservations": all, "networks": networks, "can_go_back": self.has_kept(key(Part::Reservations), &id), "says": says }))
    }

    async fn reserve(&self, t: &Todo, at: &Which, m: &str, address: Option<Ipv4Addr>, label: Option<&String>, said: Option<String>) -> AreaResult {
        let (id, n, place) = self.router_to_change(at, said.is_some()).await?;
        let raw = self.part(Part::Reservations, &id, true).await?;
        let mut body = body_of(Part::Reservations, &raw)?;
        let gear = self.device_rows(&Id::new(&place.id)?, true).await?;
        let gear = rows(&gear.v, &["items"])?;
        let him = gear.iter().find(|d| macs_of(d).contains(m));
        if him.is_some_and(|d| text(d, "deviceId").as_deref() == Some(id.as_str())) {
            return Err(AreaError::conflict("This is the router itself. It gives the addresses and does not get one here."));
        }
        let all = body["reservations"].as_array_mut().ok_or_else(new)?;
        let is_him = |r: &Value| text(r, "mac").and_then(|x| mac(&x)).as_deref() == Some(m);
        let old = all.iter().find(|r| is_him(r)).cloned();
        let ip = match address.or_else(|| him.and_then(at_address)?.parse().ok()) {
            Some(ip) => ip,
            None => return Err(bad("OvrC does not say which address this device has now. Give the address it shall get.")),
        };
        let label = match label.cloned().or_else(|| old.as_ref().and_then(|o| text(o, "description"))).or_else(|| him.map(name)) {
            Some(l) => l.chars().take(64).collect::<String>(),
            None => return Err(bad("Give it a name, so that the next one knows what this is.")),
        };
        if let Some(o) = all.iter().find(|r| !is_him(r) && ip_in(r, "ip") == Some(ip)) {
            return Err(AreaError::conflict(format!("The router keeps {ip} for \"{}\" already. Choose another one.", text(o, "description").unwrap_or_else(|| "another device".into()))));
        }
        // Outside of the router's own networks an address would strand the device.
        let nets = self.part(Part::Ranges, &id, true).await?;
        let nets = list(super::layer(&nets), "subnets")?;
        let home = nets.iter().find(|s| ip_in(s, "gatewayIP").zip(ip_in(s, "subnetMask")).is_some_and(|(g, k)| within(ip, g, k)));
        let Some(home) = home else { return Err(AreaError::conflict(format!("{ip} is in none of the networks of this router, so the device could not be reached there."))) };
        if ip_in(home, "gatewayIP") == Some(ip) || ip_in(home, "subnetMask").is_some_and(|k| edge(ip, k)) {
            return Err(AreaError::conflict(format!("{ip} belongs to the router or to the network itself. Choose another one.")));
        }
        let written = all.iter().find_map(|r| text(r, "mac")).filter(|x| !x.contains(':'));
        let mac_as = old.as_ref().and_then(|o| text(o, "mac")).unwrap_or_else(|| if written.is_some_and(|w| !w.contains('-')) { m.to_string() } else { colons(m) });
        let new_row = json!({ "description": label, "enabled": true, "ip": ip.to_string(), "mac": mac_as });
        if old.as_ref() == Some(&new_row) {
            return Ok(json!({ "sent": false, "done": true, "says": "The router does this already." }));
        }
        // As the page has it: the changed one stands first.
        all.retain(|r| !is_him(r));
        all.insert(0, new_row);
        let has = him.and_then(at_address);
        let mut says = format!("Let the router \"{n}\" at {place} always give \"{label}\" ({}) the address {ip}?", colons(m));
        if let Some(o) = &old {
            says += &format!(" Until now it was {}.", text(o, "ip").unwrap_or_else(|| "another one".into()));
        }
        let mut warnings = Vec::new();
        if has.as_deref() != Some(ip.to_string().as_str()) {
            warnings.push("The device takes it when it asks for an address the next time: restart it, or wait up to a day.".to_string());
        }
        if let Some(o) = gear.iter().find(|d| !macs_of(d).contains(m) && at_address(d).as_deref() == Some(ip.to_string().as_str()) && Line::of(d) != Line::Gone) {
            warnings.push(format!("\"{}\" has this address right now. Two devices with one address do not work.", name(o)));
        }
        let done = format!("\"{label}\" always gets {ip} now.");
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::Reservations, raw, body, says, warnings, typed: None, done }, said).await
    }

    async fn unreserve(&self, t: &Todo, at: &Which, m: &str, said: Option<String>) -> AreaResult {
        let (id, n, place) = self.router_to_change(at, said.is_some()).await?;
        let raw = self.part(Part::Reservations, &id, true).await?;
        let mut body = body_of(Part::Reservations, &raw)?;
        let all = body["reservations"].as_array_mut().ok_or_else(new)?;
        let i = all.iter().position(|r| text(r, "mac").and_then(|x| mac(&x)).as_deref() == Some(m)).ok_or_else(|| AreaError::not_found("The router has no fixed address for this device."))?;
        let r = all.remove(i);
        let label = text(&r, "description").unwrap_or_else(|| colons(m));
        let says = format!("Let the router \"{n}\" at {place} not keep {} for \"{label}\" any more? It then gets any free address.", text(&r, "ip").unwrap_or_default());
        let warnings = vec!["What finds it by its address, like a driver in the project, loses it when the address changes.".into()];
        let done = format!("\"{label}\" gets any free address now.");
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::Reservations, raw, body, says, warnings, typed: None, done }, said).await
    }

    // --------------------------------------------------------------- what is for a person only

    /// Everything about a router that OvrC gives. Whatever does not come stands there as null, and never a password.
    pub(super) async fn router(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let again = a.bool_or("again", false)?;
        let (_, v, place) = self.the_router(&Which::Device(id.clone()), again).await?;
        let mut got: Vec<Option<Value>> = Vec::new();
        for p in [Part::Ranges, Part::Vlans, Part::Firewall, Part::Forwards, Part::Internet, Part::AutoRestart] {
            got.push(soft(self.part(p, &id, again).await)?.map(|v| super::layer(&v).clone()));
        }
        let [nets, vlans, wall, forwards, wan, clock] = &got[..] else { return Err(AreaError::internal("six pieces")) };
        let each = |v: &Option<Value>, k: &str| v.as_ref().and_then(|v| v.get(k)).and_then(Value::as_array).cloned();
        let fire = wall.as_ref().map(|w| &w["firewallConfig"]).filter(|f| f.is_object());
        Ok(json!({
            "at": now(), "device": { "id": id.as_str(), "name": name(&v) }, "location": { "id": place.id, "name": place.name, "customer": place.customer },
            "networks": each(nets, "subnets").map(|l| l.iter().map(net_told).collect::<Vec<_>>()),
            "vlans": each(vlans, "vlanConfig").map(|l| l.iter().map(|x| json!({ "vlan": number(x, "vlanID"), "name": text(x, "description"), "routing": is(x, "interVLANRouting"), "manage": is(x, "deviceManagement") })).collect::<Vec<_>>()),
            "firewall": fire.map(|f| FIREWALL.iter().filter_map(|(k, says)| Some(json!({ "what": k, "name": says, "on": is(f, k)? }))).collect::<Vec<_>>()),
            // Everything goes to one device: said, and changed only on the router's own page.
            "open_to_one": fire.filter(|f| is(f, "enableDMZ") == Some(true)).and_then(|f| text(f, "dmzIP")),
            "forwards": each(forwards, "rules").map(|l| l.iter().map(rule_told).collect::<Vec<_>>()),
            "protocols": forwards.as_ref().map(protocols),
            "internet": each(wan, "wanPorts").map(|l| l.iter().map(|w| json!({
                "how": text(w, "connection"), "address": text(w, "ip"), "mask": text(w, "mask"), "gateway": text(w, "gateway"), "dns": two_dns(w),
                "can_change": text(w, "connection").is_some_and(|c| ["DHCP", "STATIC"].contains(&c.to_ascii_uppercase().as_str())),
            })).collect::<Vec<_>>()),
            "auto_restart": clock.as_ref().filter(|c| c.get("enabled").is_some()).map(|c| json!({ "on": is(c, "enabled"), "time": text(c, "time"), "days": c.get("weekdays") })),
            "can_go_back": PIECES.iter().filter(|p| self.has_kept(p.0, &id)).map(|p| p.0).collect::<Vec<_>>(),
        }))
    }

    async fn range(&self, t: &Todo, id: &Id, network: &str, pool: Option<(Ipv4Addr, Ipv4Addr)>, dns: &[Ipv4Addr], said: Option<String>) -> AreaResult {
        let (id, n, place) = self.router_to_change(&Which::Device(id.clone()), said.is_some()).await?;
        let raw = self.part(Part::Ranges, &id, true).await?;
        let nets = list(super::layer(&raw), "subnets")?;
        let mut net = nets[range_at(nets, network)?].clone();
        let (Some(gate), Some(mask)) = (ip_in(&net, "gatewayIP"), ip_in(&net, "subnetMask")) else { return Err(new()) };
        if !hands_out(&net) {
            return Err(AreaError::conflict("The router hands out no addresses in this network."));
        }
        let which = net_name(&net);
        let what = if let Some((from, to)) = pool {
            let fits = |ip| within(ip, gate, mask) && !edge(ip, mask);
            if !fits(from) || !fits(to) || u32::from(from) > u32::from(to) {
                return Err(bad(format!("Both ends have to lie in the network of {gate} with the mask {mask}, the smaller one first.")));
            }
            if (u32::from(from)..=u32::from(to)).contains(&u32::from(gate)) {
                return Err(bad(format!("The router itself is {gate}, so that address cannot be one it hands out.")));
            }
            let old = [text(&net, "ipRangeLow"), text(&net, "ipRangeHigh")].map(|x| x.unwrap_or_else(|| "?".into()));
            (net["ipRangeLow"], net["ipRangeHigh"]) = (json!(from.to_string()), json!(to.to_string()));
            format!("hand out {from} to {to} in the network {which}, and not {} to {} any more", old[0], old[1])
        } else {
            let two = |i: usize| dns.get(i).map(|d| d.to_string()).unwrap_or_default();
            (net["dnsServerMode"], net["dns1"], net["dns2"]) = (json!(if dns.is_empty() { "Proxy" } else { "Static" }), json!(two(0)), json!(two(1)));
            if dns.is_empty() { format!("answer the questions for names itself in the network {which}") } else { format!("tell the devices in the network {which} to ask {} for names", dns.iter().map(Ipv4Addr::to_string).collect::<Vec<_>>().join(" and ")) }
        };
        let says = format!("Let the router \"{n}\" at {place} {what}? A wrong value takes the network away from everything in it, also the way back from here. Type the name of the router to go on.");
        let warnings = vec!["What has an address already keeps it until it asks again. What has a fixed one of its own is not told.".into()];
        let body = range_body(&net)?;
        let typed = Some(n.clone());
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::Ranges, raw, body, says, warnings, typed, done: "The router does this now.".into() }, said).await
    }

    async fn vlan(&self, t: &Todo, id: &Id, vlan: i64, label: Option<&String>, routing: Option<bool>, said: Option<String>) -> AreaResult {
        let (id, n, place) = self.router_to_change(&Which::Device(id.clone()), said.is_some()).await?;
        let raw = self.part(Part::Vlans, &id, true).await?;
        let mut body = body_of(Part::Vlans, &raw)?;
        let v = body["vlanConfig"].as_array_mut().into_iter().flatten().find(|v| number(v, "vlanID") == Some(vlan)).ok_or_else(|| AreaError::not_found("This router has no such VLAN."))?;
        let mut words = Vec::new();
        if let Some(l) = label {
            words.push(format!("its name from \"{}\" to \"{l}\"", text(v, "description").unwrap_or_default()));
            v["description"] = json!(l);
        }
        if let Some(on) = routing {
            words.push(if on { "let its devices reach the other networks".to_string() } else { "keep its devices away from the other networks".into() });
            v["interVLANRouting"] = json!(on);
        }
        let says = format!("Change VLAN {vlan} of the router \"{n}\" at {place}: {}? A controller that is in another network than its devices loses them when the way between is shut. Type the name of the router to go on.", words.join(", "));
        let warnings = vec!["The router may start its network anew for this: the house is off for a moment.".into()];
        let typed = Some(n.clone());
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::Vlans, raw, body, says, warnings, typed, done: format!("VLAN {vlan} is changed.") }, said).await
    }

    async fn firewall(&self, t: &Todo, id: &Id, what: &str, on: bool, port: Option<u16>, said: Option<String>) -> AreaResult {
        let (id, n, place) = self.router_to_change(&Which::Device(id.clone()), said.is_some()).await?;
        let raw = self.part(Part::Firewall, &id, true).await?;
        let mut body = body_of(Part::Firewall, &raw)?;
        let f = &mut body["firewallConfig"];
        match is(f, what) {
            None => return Err(AreaError::unsupported("OvrC does not show this switch for this router.")),
            Some(now) if now == on => return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." })),
            _ => f[what] = json!(on),
        }
        if what == "remoteManagement" && on {
            if let Some(p) = port {
                f["remoteManagementPort"] = json!(p);
            }
            if !number(f, "remoteManagementPort").is_some_and(|p| (1..=65535).contains(&p)) {
                return Err(bad("Say at which port the router's page shall be reached from the internet (port)."));
            }
        }
        // As the page sends it: without the one open device the address of it is empty.
        if is(f, "enableDMZ") != Some(true) {
            f["dmzIP"] = json!("");
        }
        let label = FIREWALL.iter().find(|x| x.0 == what).map_or(what, |x| x.1);
        let says = format!("Switch \"{label}\" {} on the router \"{n}\" at {place}? Type the name of the router to go on.", if on { "on" } else { "off" });
        let mut warnings = vec!["The line to OvrC may be gone for a moment.".to_string()];
        if opens(what, on) {
            warnings.insert(0, "The house is more open to the internet after this than it is now.".into());
        }
        let typed = Some(n.clone());
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::Firewall, raw, body, says, warnings, typed, done: format!("\"{label}\" is {} now.", if on { "on" } else { "off" }) }, said).await
    }

    async fn forward_add(&self, t: &Todo, said: Option<String>) -> AreaResult {
        let Todo::ForwardAdd { device, name: label, address, port, to, inside, protocol } = t else { return Err(AreaError::internal("not a forward")) };
        let (id, n, place) = self.router_to_change(&Which::Device(device.clone()), said.is_some()).await?;
        let raw = self.part(Part::Forwards, &id, true).await?;
        let mut body = body_of(Part::Forwards, &raw)?;
        let v = super::layer(&raw);
        let protocol = protocols(v).into_iter().find(|p| p.eq_ignore_ascii_case(protocol)).ok_or_else(|| bad(format!("This router takes one of: {}.", protocols(v).join(", "))))?;
        // Which line to the internet: OvrC names it, and nothing is made up here.
        let line = v["externalIp"].as_array().and_then(|l| l.first()).and_then(|x| x.as_object()?.values().next()?.as_str().map(str::to_string)).or_else(|| v["rules"].as_array().and_then(|r| r.iter().find_map(|r| text(r, "wanPortName")))).ok_or_else(new)?;
        let single = is(&body, "usesSingleInternalPort") == Some(true);
        if single && to != port {
            // Such a router keeps one port inside. The page does not say where a range would end up there.
            return Err(AreaError::conflict("This router takes one port at a time. Make one rule for each."));
        }
        let rules = body["rules"].as_array_mut().ok_or_else(new)?;
        let hit = rules.iter().find(|r| number(r, "externalPortRangeStart").zip(number(r, "externalPortRangeEnd")).is_some_and(|(a, b)| a <= i64::from(*to) && b.max(a) >= i64::from(*port)));
        if let Some(r) = hit {
            return Err(AreaError::conflict(format!("Port {} is used by \"{}\" already.", number(r, "externalPortRangeStart").unwrap_or(0), text(r, "description").unwrap_or_default())));
        }
        rules.insert(0, json!({ "description": label, "enabled": true, "internalIP": address.to_string(), "internalPortRangeStart": inside, "internalPortRangeEnd": inside + (to - port), "externalPortRangeStart": port, "externalPortRangeEnd": to, "protocol": protocol, "wanPort": 0, "wanPortName": line, "externalIp": line }));
        let ports = if port == to { format!("port {port}") } else { format!("the ports {port} to {to}") };
        let says = format!("Let the router \"{n}\" at {place} send {ports} from the internet to {address} (\"{label}\")? Everybody on the internet can then reach this device there. Type the name of the router to go on.");
        let warnings = vec!["Never for a controller, a camera or a recorder with a simple password: they are found within hours.".into(), "Give the device a fixed address first, or the rule points at another one some day.".into()];
        let typed = Some(n.clone());
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::Forwards, raw, body, says, warnings, typed, done: format!("\"{label}\" is open from the internet now.") }, said).await
    }

    async fn forward(&self, t: &Todo, id: &Id, label: &str, port: i64, to: Do, said: Option<String>) -> AreaResult {
        let (id, n, place) = self.router_to_change(&Which::Device(id.clone()), said.is_some()).await?;
        let raw = self.part(Part::Forwards, &id, true).await?;
        let mut body = body_of(Part::Forwards, &raw)?;
        let rules = body["rules"].as_array_mut().ok_or_else(new)?;
        let i = rules.iter().position(|r| text(r, "description").unwrap_or_default() == label.trim() && number(r, "externalPortRangeStart") == Some(port)).ok_or_else(|| AreaError::not_found("The router has no such rule any more. Press Refresh."))?;
        let on = to == Do::On;
        if to != Do::Remove && is(&rules[i], "enabled") == Some(on) {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        let (what, done) = match to {
            Do::Remove => {
                rules.remove(i);
                ("Delete", "The rule is gone.")
            }
            _ => {
                rules[i]["enabled"] = json!(on);
                if on { ("Switch on", "The rule is on now.") } else { ("Switch off", "The rule is off now.") }
            }
        };
        let says = format!("{what} the rule \"{label}\" (port {port}) of the router \"{n}\" at {place}? {} Type the name of the router to go on.", if on { "Everybody on the internet can then reach that device there." } else { "What uses it from outside does not reach the house any more." });
        let typed = Some(n.clone());
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::Forwards, raw, body, says, warnings: Vec::new(), typed, done: done.into() }, said).await
    }

    async fn internet(&self, t: &Todo, id: &Id, line: usize, fixed: Option<(Ipv4Addr, Ipv4Addr, Ipv4Addr)>, dns: &[Ipv4Addr], said: Option<String>) -> AreaResult {
        let (id, n, place) = self.router_to_change(&Which::Device(id.clone()), said.is_some()).await?;
        let raw = self.part(Part::Internet, &id, true).await?;
        let mut body = body_of(Part::Internet, &raw)?;
        let w = body["wanPorts"].get_mut(line).ok_or_else(|| AreaError::not_found("This router has no such line to the internet."))?;
        let two = |i: usize| dns.get(i).map(|d| d.to_string()).unwrap_or_default();
        (w["dns1"], w["dns2"], w["useStaticDNS"]) = (json!(two(0)), json!(two(1)), json!(!dns.is_empty()));
        let how = match fixed {
            Some((ip, mask, gate)) => {
                w["dnsMode"] = json!("STATIC");
                w["staticConnection"] = json!({ "ip": ip.to_string(), "mask": mask.to_string(), "gateway": gate.to_string() });
                format!("the fixed address {ip}, mask {mask}, gateway {gate}")
            }
            None => {
                w["dnsMode"] = json!("DHCP");
                "the address the provider gives it".into()
            }
        };
        let names = if dns.is_empty() { "the DNS servers of the provider".to_string() } else { format!("the DNS servers {}", dns.iter().map(Ipv4Addr::to_string).collect::<Vec<_>>().join(" and ")) };
        let says = format!("Let the router \"{n}\" at {place} go to the internet with {how} and {names}? A wrong value cuts the house off, and nobody can put it back from afar. Type the name of the house to go on.");
        let warnings = vec!["Do this only when somebody is at the house, or knows the values from the provider's own paper.".into(), "The internet of the house is gone for up to a minute.".into()];
        let typed = Some(place.name.clone());
        // No password of a provider is in what is kept: such a line is refused above.
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::Internet, raw, body, says, warnings, typed, done: "The router uses this now, and the house is online with it.".into() }, said).await
    }

    async fn auto_restart(&self, t: &Todo, id: &Id, on: bool, said: Option<String>) -> AreaResult {
        let (id, n, place) = self.router_to_change(&Which::Device(id.clone()), said.is_some()).await?;
        let raw = self.part(Part::AutoRestart, &id, true).await?;
        let mut body = body_of(Part::AutoRestart, &raw)?;
        if is(&body, "enabled") == Some(on) {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        body["enabled"] = json!(on);
        let days: Vec<&str> = body["weekdays"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let when = format!("{}{}", text(&body, "time").unwrap_or_default(), if days.is_empty() { String::new() } else { format!(" on {}", days.join(", ")) });
        if on && (days.is_empty() || text(&body, "time").is_none()) {
            return Err(AreaError::conflict("The router has no time for it yet. Set the time on OvrC's own page once; after that it can be switched on and off here."));
        }
        let says = if on { format!("Let the router \"{n}\" at {place} restart by itself, at {when}? The house is off the internet for some minutes each time. Type the name of the router to go on.") } else { format!("Let the router \"{n}\" at {place} not restart by itself any more? Until now: {when}. Type the name of the router to go on.") };
        let typed = Some(n.clone());
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::AutoRestart, raw, body, says, warnings: Vec::new(), typed, done: format!("The restart by the clock is {} now.", if on { "on" } else { "off" }) }, said).await
    }

    /// Put back what was there before the last change from this computer.
    async fn network_back(&self, t: &Todo, id: &Id, part: Part, person: bool, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        self.it_answers(&v)?;
        let word = PIECES.iter().find(|p| p.1 == part).map_or("these settings", |p| p.2);
        if !mild(part) && !person {
            return Err(for_a_person(format!("Putting {word} back can cut the house off.")));
        }
        let n = name(&v);
        let (at, old) = self.kept_record(key(part), id).ok_or_else(|| AreaError::not_found(format!("This computer kept no older settings: {word}.")))?;
        let raw = self.part(part, id, true).await?;
        let body = if part == Part::Ranges {
            // Only one was changed: the one that is another one now.
            let (was, are) = (list(super::layer(&old), "subnets")?.clone(), list(super::layer(&raw), "subnets")?);
            match was.iter().find(|s| !are.iter().any(|x| covers(s, x))) {
                None => return Ok(json!({ "sent": false, "done": true, "says": "They are as they were already." })),
                Some(s) => range_body(s)?,
            }
        } else {
            let body = body_of(part, &old)?;
            if same(part, &body, &body_of(part, &raw)?) {
                return Ok(json!({ "sent": false, "done": true, "says": "They are as they were already." }));
            }
            body
        };
        let says = format!("Put {word} of \"{n}\" at {place} back as they were before the last change from this computer ({})?{}", when(at), if mild(part) { String::new() } else { format!(" {} Type \"{n}\" to go on.", if of_watt(part) { "What it does by itself goes by them again." } else { "It can take the network away for a moment." }) });
        let warnings = vec!["What was changed since then by somebody else goes back too.".into()];
        let typed = (!mild(part)).then(|| n.clone());
        self.send_piece(t, At { id, name: n, place }, Piece { part, raw, body, says, warnings, typed, done: "They are as they were.".into() }, said).await
    }

    // --------------------------------------------------------------- the own address and the clock of a device

    pub(super) async fn device_net(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let again = a.bool_or("again", false)?;
        let d = self.details(&id, again).await?;
        let net = soft(self.part(Part::Address, &id, again).await)?;
        let clock = soft(self.got(&format!("clock:{id}"), 60, again, Call::Clock(id.clone()), Tries::Once).await)?;
        let nets: Option<Vec<Value>> = net.as_ref().and_then(|n| super::layer(n).get("interfaces")?.as_array().map(|l| l.iter().map(|i| json!({ "dhcp": is(i, "dhcpEnabled"), "address": text(i, "ipAddress"), "mask": text(i, "subnetMask"), "gateway": text(i, "defaultGateway"), "dns": i.get("dnsServers"), "mac": text(i, "macAddress") })).collect()));
        let clock = clock.as_ref().map(|g| super::layer(&g.v)).and_then(|c| Some(json!({ "zone": text(c, "name")?, "notes": text(c, "notes"), "time": text(c, "currentTime").or_else(|| text(c, "dateTime")) })));
        let known = nets.as_ref().is_some_and(|n| !n.is_empty());
        let says = if known { "Its own network settings, as OvrC reads them from the device." } else { "OvrC does not show the network settings of this device. Its address is changed on its own page." };
        Ok(json!({ "at": now(), "device": { "id": id.as_str(), "name": name(&d.v) }, "known": known, "networks": nets.unwrap_or_default(), "clock": clock, "can_go_back": self.has_kept("address", &id), "says": says }))
    }

    async fn address_change(&self, t: &Todo, id: &Id, fixed: Option<(Ipv4Addr, Ipv4Addr, Ipv4Addr)>, dns: &[Ipv4Addr], said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        self.it_answers(&v)?;
        // OvrC's page sends the address of such an access point over its Wi-Fi controller, and with another call for some others.
        if text(&v, "platform").is_some_and(|p| { let p = p.to_ascii_lowercase(); p == "accessnetworkswap" || p.contains("lynk") }) {
            return Err(AreaError::unsupported("OvrC changes the address of this device in another way, which the program does not know yet. Give it a fixed address in the router instead."));
        }
        let raw = self.part(Part::Address, id, true).await?;
        let mut body = body_of(Part::Address, &raw)?;
        let (shown, port) = (text(&v, "deviceName").unwrap_or_default(), v.get("webPagePort").cloned().unwrap_or(Value::Null));
        (body["deviceName"], body["webPagePort"]) = (json!(shown), port);
        let i = &mut body["interfaces"][0];
        let had = text(i, "ipAddress").unwrap_or_else(|| "one OvrC does not name".into());
        let two = |n: usize| dns.get(n).map(|d| d.to_string()).unwrap_or_default();
        i["dhcpEnabled"] = json!(fixed.is_none());
        if let Some((ip, mask, gate)) = fixed {
            (i["ipAddress"], i["subnetMask"], i["defaultGateway"]) = (json!(ip.to_string()), json!(mask.to_string()), json!(gate.to_string()));
            let gear = self.device_rows(&Id::new(&place.id)?, true).await?;
            let there = rows(&gear.v, &["items"])?.iter().find(|d| text(d, "deviceId").as_deref() != Some(id.as_str()) && at_address(d).as_deref() == Some(ip.to_string().as_str()) && Line::of(d) != Line::Gone).map(name);
            if let Some(o) = there {
                return Err(AreaError::conflict(format!("\"{o}\" has the address {ip} right now. Two devices with one address do not work.")));
            }
        }
        if !dns.is_empty() {
            i["dnsServers"] = json!([two(0), two(1)]);
        }
        let n = name(&v);
        let how = fixed.map_or_else(|| "take the address the router gives it".to_string(), |(ip, mask, gate)| format!("use the fixed address {ip}, mask {mask}, gateway {gate}"));
        let says = format!("Let \"{n}\" at {place} {how}? Now it has {had}. A wrong value loses the device: then somebody has to go there. Type its name to go on.");
        let warnings = vec!["What finds it by its address, like a driver in the project, needs the new one after this.".into(), "Safer is a fixed address in the router: the device itself stays as it is.".into()];
        let typed = Some(n.clone());
        self.send_piece(t, At { id, name: n, place }, Piece { part: Part::Address, raw, body, says, warnings, typed, done: "The device has it now.".into() }, said).await
    }

    // --------------------------------------------------------------- the hub and the house

    /// The hub of a house and its name.
    async fn hub_of(&self, l: &Id, fresh: bool) -> AreaResult<(Id, String, bool)> {
        let h = self.header(l, fresh).await?;
        let id = Id::new(&h.hub_device.ok_or_else(|| AreaError::conflict("OvrC does not say which device is the hub of this house."))?)?;
        let d = self.details(&id, false).await?;
        Ok((id, name(&d.v), h.hub["is"] == "yes"))
    }

    /// How the hub is doing, and what it looks at and how often.
    pub(super) async fn hub_care(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        let again = a.bool_or("again", false)?;
        let p = self.place(&l).await?;
        let (id, n, on) = self.hub_of(&l, again).await?;
        let status = soft(self.got(&format!("hub-status:{id}"), 60, again, Call::HubStatus(id.clone()), Tries::Once).await)?;
        let s = status.as_ref().map(|g| super::layer(&g.v).clone()).unwrap_or(Value::Null);
        let float = |k: &str| s.get(k).and_then(|x| x.as_f64().or_else(|| x.as_str()?.trim().parse().ok()));
        let memory = float("memoryUsed").zip(float("memoryFree")).filter(|(u, f)| u + f > 0.0).map(|(u, f)| (100.0 * u / (u + f)).round());
        let ports = soft(self.part(Part::HubPorts, &id, again).await)?;
        let vlans = soft(self.part(Part::HubVlans, &id, again).await)?;
        let filter = soft(self.part(Part::Filter, &l, again).await)?;
        let pro = soft(self.part(Part::Pro, &l, again).await)?;
        let claims = self.claims(&l).await.ok().flatten();
        let list = self.device_rows(&l, false).await?;
        let gear = rows(&list.v, &["items"])?;
        let clocks: Option<Vec<Value>> = pro.as_ref().map(|p| {
            let p = super::layer(p);
            CLOCKS.iter().filter_map(|(k, field, says, may)| {
                let c = p.get(*field).filter(|c| c.is_object())?;
                let by = text(c, "deviceId");
                Some(json!({ "what": k, "name": says, "every": seconds(c), "every_says": seconds(c).map(hours), "by": by, "can_by": (*k == "search" || *k == "speed"), "by_name": gear.iter().find(|d| by.is_some() && text(d, "deviceId") == by).map(name), "may": may, "hosts": c.get("hosts") }))
            }).collect()
        });
        let back: Vec<&str> = ["watch_ports", "watch_vlans"].into_iter().filter(|k| self.has_kept(k, &id)).collect();
        Ok(json!({
            "at": now(), "location": { "id": p.id, "name": p.name, "customer": p.customer }, "hub": { "id": id.as_str(), "name": n, "online": on },
            "load": float("cpuUsage"), "memory": memory, "searched": time(s.get("lastDeviceDiscoveryTime")), "tested": time(s.get("lastSpeedTestTime")),
            "ports": ports.and_then(|v| body_of(Part::HubPorts, &v).ok()).map(|b| b["ports"].as_array().into_iter().flatten().map(|p| json!({ "name": text(p, "desc"), "port": number(p, "port"), "protocol": text(p, "protocol") })).collect::<Vec<_>>()),
            "vlans": vlans.and_then(|v| body_of(Part::HubVlans, &v).ok()).map(|b| b["vlans"].as_array().into_iter().flatten().map(|p| json!({ "vlan": number(p, "id"), "address": text(p, "ip"), "mask": text(p, "subnetMask") })).collect::<Vec<_>>()),
            "filter": filter.as_ref().map(super::layer).and_then(|f| Some(json!({ "on": is(f, "isContentFilteringEnabled")?, "level": text(f, "contentFilteringOption") }))),
            "clocks": clocks, "auto_claim": claims,
            "can_go_back": back,
        }))
    }

    async fn hub_to_change(&self, l: &Id) -> AreaResult<(Id, String, Place)> {
        let place = self.place(l).await?;
        let (id, n, on) = self.hub_of(l, true).await?;
        if !on {
            return Err(AreaError::conflict("The hub of this house does not answer, so nothing can be changed on it."));
        }
        Ok((id, n, place))
    }

    async fn watch_port(&self, t: &Todo, l: &Id, port: u16, add: Option<&(String, String)>, said: Option<String>) -> AreaResult {
        let (id, n, place) = self.hub_to_change(l).await?;
        let raw = self.part(Part::HubPorts, &id, true).await?;
        let mut body = body_of(Part::HubPorts, &raw)?;
        let all = body["ports"].as_array_mut().ok_or_else(new)?;
        let at = all.iter().position(|p| number(p, "port") == Some(i64::from(port)));
        let (says, done) = match (add, at) {
            (Some(_), Some(_)) => return Err(AreaError::conflict("The hub looks at this port already.")),
            (Some(_), _) if all.len() >= 16 => return Err(AreaError::conflict("The hub looks at 16 ports at most. Take one off first.")),
            (Some((name, protocol)), None) => {
                all.push(json!({ "desc": name, "port": port, "protocol": protocol }));
                (format!("Let the hub \"{n}\" at {place} look at port {port} (\"{name}\", {protocol}) of every device too?"), format!("The hub looks at port {port} now."))
            }
            (None, None) => return Err(AreaError::not_found("The hub does not look at this port.")),
            (None, Some(i)) => {
                all.remove(i);
                (format!("Let the hub \"{n}\" at {place} not look at port {port} any more? Pages on that port cannot be opened through OvrC after that."), format!("The hub does not look at port {port} any more."))
            }
        };
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::HubPorts, raw, body, says, warnings: Vec::new(), typed: None, done }, said).await
    }

    async fn watch_vlan(&self, t: &Todo, l: &Id, vlan: i64, add: Option<(Ipv4Addr, Ipv4Addr)>, said: Option<String>) -> AreaResult {
        let (id, n, place) = self.hub_to_change(l).await?;
        let raw = self.part(Part::HubVlans, &id, true).await?;
        let mut body = body_of(Part::HubVlans, &raw)?;
        let all = body["vlans"].as_array_mut().ok_or_else(new)?;
        let at = all.iter().position(|p| number(p, "id") == Some(vlan));
        let (says, done) = match (add, at) {
            (Some(_), Some(_)) => return Err(AreaError::conflict("The hub looks into this VLAN already.")),
            (Some(_), _) if all.len() >= 16 => return Err(AreaError::conflict("The hub looks into 16 VLANs at most. Take one off first.")),
            (Some((ip, mask)), None) => {
                all.push(json!({ "id": vlan, "ip": ip.to_string(), "subnetMask": mask.to_string() }));
                (format!("Let the hub \"{n}\" at {place} look into VLAN {vlan} too, where it gets the address {ip}?"), format!("The hub looks into VLAN {vlan} now."))
            }
            (None, None) => return Err(AreaError::not_found("The hub does not look into this VLAN.")),
            (None, Some(i)) => {
                all.remove(i);
                (format!("Let the hub \"{n}\" at {place} not look into VLAN {vlan} any more? The devices there vanish from OvrC."), format!("The hub does not look into VLAN {vlan} any more."))
            }
        };
        let warnings = vec!["OvrC restarts the hub for this. When the hub is the router, the house is off the internet for some minutes.".into()];
        self.send_piece(t, At { id: &id, name: n, place }, Piece { part: Part::HubVlans, raw, body, says, warnings, typed: None, done }, said).await
    }

    /// Does OvrC take new devices of this house in by itself?
    async fn claims(&self, l: &Id) -> AreaResult<Option<bool>> {
        let all = self.all_customers(false).await?;
        let c = all.list.iter().find(|c| c.locations.iter().any(|x| x.id == l.as_str())).ok_or_else(|| AreaError::not_found("OvrC does not show this location in your account."))?;
        let g = self.got(&format!("claims:{l}"), 60, true, Call::Record { customer: Id::new(&c.id)?, location: l.clone() }, Tries::Once).await?;
        let r = g.v.get("items").and_then(|i| i.get(0)).unwrap_or_else(|| super::layer(&g.v));
        Ok(is(r, "disableAutoClaim").map(|d| !d))
    }

    async fn auto_claim(&self, t: &Todo, l: &Id, on: bool, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        if self.claims(l).await? == Some(on) {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        let says = if on { format!("Let OvrC take new devices at {place} into the location by itself when the hub finds them?") } else { format!("Let OvrC not take new devices at {place} in by itself any more? You then add each of them yourself.") };
        self.ask_network(t, &said, &place.name, &says, Vec::new(), None)?;
        let _busy = self.begin(l.as_str())?;
        let went = self.send(self.prepared(What::AutoClaim { location: l.clone(), on })?).await?;
        self.stale(&[&format!("record:{l}")]);
        let after = self.claims(l).await.ok().flatten().map(|a| a == on);
        let says = if after == Some(true) { "OvrC does this now." } else { "It was sent. Look again in a moment: OvrC does not show it yet." };
        Ok(told(&went, after, says, json!({ "on": on })))
    }

    async fn filter(&self, t: &Todo, l: &Id, on: bool, level: Option<&str>, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let raw = self.part(Part::Filter, l, true).await?;
        let f = super::layer(&raw);
        let had = is(f, "isContentFilteringEnabled").ok_or_else(new)?;
        let old = text(f, "contentFilteringOption");
        let level = level.map(str::to_string).or_else(|| old.clone()).unwrap_or_else(|| LEVELS[0].into());
        if had == on && (old.as_ref() == Some(&level) || !on) {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        let says = if on { format!("Switch the content filter at {place} on, level {}? It is for everything in the house.", level.to_lowercase()) } else { format!("Switch the content filter at {place} off?") };
        let warnings = if on { vec!["Too strict a level breaks web pages and streaming. It only works with a router of OvrC that can do it.".into()] } else { Vec::new() };
        self.ask_network(t, &said, &place.name, &says, warnings, None)?;
        let _busy = self.begin(l.as_str())?;
        let went = self.send(self.prepared(What::Part { part: Part::Filter, of: l.clone(), body: json!({ "enableContentFiltering": on, "contentFilteringOption": level }) })?).await?;
        let after = self.part(Part::Filter, l, true).await.ok().map(|v| { let f = super::layer(&v); is(f, "isContentFilteringEnabled") == Some(on) && (!on || text(f, "contentFilteringOption").as_ref() == Some(&level)) });
        let says = if after == Some(true) { format!("The filter is {} now.", if on { "on" } else { "off" }) } else { "It was sent, and OvrC does not show it yet. Look again in a moment.".into() };
        Ok(told(&went, after, says, json!({ "on": on, "level": level })))
    }

    async fn pro(&self, t: &Todo, l: &Id, what: &str, every: Option<i64>, by: Option<&Id>, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let raw = self.part(Part::Pro, l, true).await?;
        let (_, field, says, _) = CLOCKS.iter().find(|c| c.0 == what).ok_or_else(new)?;
        // As the page sends it: the whole record without what only the page needs.
        let mut body = without(super::layer(&raw), &["message", "likeDeviceDiscovery", "deviceOptions"]);
        let c = body.get_mut(*field).filter(|c| c.is_object()).ok_or_else(new)?;
        let mut words = Vec::new();
        if let Some(e) = every {
            // A number stays a number, and a text a text.
            c["frequency"] = if c["frequency"].is_number() { json!(e) } else { json!(e.to_string()) };
            words.push(hours(e));
        }
        if let Some(b) = by {
            let list = self.device_rows(l, true).await?;
            let d = rows(&list.v, &["items"])?.iter().find(|d| text(d, "deviceId").as_deref() == Some(b.as_str())).ok_or_else(|| AreaError::not_found("This device is not in this house."))?;
            c["deviceId"] = json!(b.as_str());
            words.push(format!("from \"{}\"", name(d)));
        }
        let want = c.clone();
        let says = format!("Let OvrC do {says} at {place} {}? Type the name of the house to go on.", words.join(", "));
        let warnings = vec!["OvrC does not say whether this costs anything. Look at your plan with Snap One when you are not sure.".into()];
        self.ask_network(t, &said, &place.name, &says, warnings, Some(place.name.clone()))?;
        let _busy = self.begin(l.as_str())?;
        let went = self.send(self.prepared(What::Part { part: Part::Pro, of: l.clone(), body })?).await?;
        let after = self.part(Part::Pro, l, true).await.ok().and_then(|v| Some(covers(&want, super::layer(&v).get(*field)?)));
        let says = if after == Some(true) { "OvrC does it like this now." } else { "It was sent, and OvrC does not show it yet. Look again in a moment." };
        Ok(told(&went, after, says, json!({ "what": what })))
    }
}

fn seconds(c: &Value) -> Option<i64> {
    let f = c.get("frequency")?;
    f.as_i64().or_else(|| f.as_str()?.trim().parse().ok())
}
/// "Dec 24, 14:05"
pub(super) fn when(at: u64) -> String {
    use chrono::TimeZone;
    i64::try_from(at).ok().and_then(|ms| chrono::Local.timestamp_millis_opt(ms).single()).map_or_else(|| "earlier".into(), |d| d.format("%b %-d, %H:%M").to_string())
}
/// The protocols this router offers for a forward.
fn protocols(v: &Value) -> Vec<String> {
    let all: Vec<String> = v.get("protocol").and_then(Value::as_array).into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string).or_else(|| text(p, "requestValue"))).collect();
    if all.is_empty() { vec!["BOTH".into()] } else { all }
}
fn hands_out(s: &Value) -> bool {
    text(s, "dhcpMode").is_some_and(|m| m.eq_ignore_ascii_case("server"))
}
fn two_dns(v: &Value) -> Vec<String> {
    [text(v, "dns1"), text(v, "dns2")].into_iter().flatten().collect()
}
fn net_told(s: &Value) -> Value {
    json!({
        "network": text(s, "vlanID").or_else(|| text(s, "gatewayIP")), "name": net_name(s), "router": text(s, "gatewayIP"), "mask": text(s, "subnetMask"), "hands_out": hands_out(s),
        "from": text(s, "ipRangeLow"), "to": text(s, "ipRangeHigh"), "own_dns": !text(s, "dnsServerMode").is_some_and(|m| m.eq_ignore_ascii_case("static")), "dns": two_dns(s),
    })
}
fn rule_told(r: &Value) -> Value {
    let (a, b) = (number(r, "externalPortRangeStart"), number(r, "externalPortRangeEnd"));
    json!({
        "name": text(r, "description").unwrap_or_default(), "on": is(r, "enabled"), "address": text(r, "internalIP"), "port": a, "port_to": b.filter(|b| *b > 0 && Some(*b) != a), "inside": number(r, "internalPortRangeStart"),
        "protocol": text(r, "protocol"), "by_itself": text(r, "source").is_some_and(|s| s.eq_ignore_ascii_case("upnp")),
    })
}
