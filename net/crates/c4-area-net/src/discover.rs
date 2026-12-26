//! The ways devices announce themselves: SDDP (Control4), SSDP, mDNS, WS-Discovery (ONVIF),
//! SADP (Hikvision and Luma), Ubiquiti, NetBIOS, SNMPv3 discovery. Every one only asks "who is there".
//! No answer of a device is trusted further than its own row.
use crate::device::*;
use crate::ear::{Ear, Ears};
use crate::sys::Nic;
use c4_ctx::c4_core::discovery as sddp;
use hickory_proto::op::{Message, MessageType, OpCode, Query};
use hickory_proto::rr::{Name, RData, RecordType};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::mpsc::UnboundedSender;

const SSDP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const MDNS: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);

/// Ask three times, and hand over everything that comes in until `time` is over.
async fn ask(ear: &Ear, to: SocketAddrV4, questions: &[Vec<u8>], time: Duration, mut got: impl FnMut(&[u8], Ipv4Addr)) {
    let mut heard = ear.listen();
    let end = tokio::time::Instant::now() + time;
    // A little more than a third: a question at the very end would be one that nobody hears the answer to.
    let mut again = tokio::time::interval((time / 3).max(Duration::from_millis(300)) + Duration::from_millis(50));
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(end) => return,
            _ = again.tick() => for q in questions { ear.say(q, to).await },
            h = heard.next() => match h {
                Some((b, ip)) => got(&b, ip),
                None => return,
            },
        }
    }
}

type Out = UnboundedSender<Hint>;

// ---------------------------------------------------------------- SDDP

/// Also asks from a port of its own: when something else on this computer listens on the usual one,
/// the system may give the answers to that. Answers a note when the usual one cannot be opened.
pub async fn sddp(ears: &Ears, nic: &Nic, time: Duration, out: Out) -> io::Result<String> {
    let own = Ear::own(nic)?;
    let to = SocketAddrV4::new(sddp::GROUP, sddp::PORT);
    let question = [sddp::search_message()];
    let take = |b: &[u8], ip: Ipv4Addr| {
        if let Some(h) = read_sddp(b, ip) {
            let _ = out.send(h);
        }
    };
    match ears.open(nic, sddp::GROUP, sddp::PORT) {
        Ok(usual) => {
            tokio::join!(ask(&usual, to, &question, time, take), ask(&own, to, &question, time, take));
            Ok(String::new())
        }
        Err(x) => {
            ask(&own, to, &question, time, take).await;
            Ok(if x.kind() == io::ErrorKind::AddrInUse { "Something else on this computer listens for Control4 devices, too. Some may be missing here.".into() } else { format!("The usual port could not be opened ({x}). Some may be missing here.") })
        }
    }
}
pub fn read_sddp(b: &[u8], ip: Ipv4Addr) -> Option<Hint> {
    let f = sddp::parse(b, &ip.to_string())?;
    let mut h = Hint::new(ip, "sddp")
        .fact(NAME, &f.host)
        .fact(TYPE, f.device_type)
        .fact(PROXY, f.proxy)
        .fact(MAKER, f.manufacturer)
        .fact(MODEL, f.model);
    // Many devices end their name with their MAC address.
    if let Some(mac) = f.host.rsplit(['-', '_', ':']).next().filter(|t| t.len() == 12).and_then(crate::vendor::tidy_mac)
        && crate::vendor::maker(&mac).is_some()
    {
        h = h.fact(MAC, mac);
    }
    if sddp::is_driver_file_name(&f.driver) {
        h = h.fact(DRIVER, f.driver);
    }
    h.leaving = f.leaving;
    Some(h)
}

// ---------------------------------------------------------------- SSDP and UPnP

/// The header lines of a message that looks like HTTP.
pub fn header_lines(b: &[u8]) -> (String, BTreeMap<String, String>) {
    let t = String::from_utf8_lossy(b);
    let mut l = t.lines();
    let head = l.next().unwrap_or("").trim().to_string();
    (head, l.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect())
}

pub async fn ssdp(nic: &Nic, time: Duration, out: Out) -> io::Result<()> {
    let s = Ear::own(nic)?;
    let q = |st: &str| format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n").into_bytes();
    // Each page is read once. One that did not come (with the time) is read again when its device answers again.
    let pages: Arc<Mutex<BTreeMap<(Ipv4Addr, String), Option<Instant>>>> = Arc::default();
    let mut readers = tokio::task::JoinSet::new();
    ask(&s, SocketAddrV4::new(SSDP, 1900), &[q("ssdp:all"), q("upnp:rootdevice")], time, |b, ip| {
        let Some((h, page)) = read_ssdp(b, ip) else { return };
        let _ = out.send(h);
        let Some(page) = page.map(|p| (ip, p)) else { return };
        {
            let mut all = pages.lock().unwrap();
            let read = match all.get(&page) {
                None => all.len() < 600,
                Some(failed) => failed.is_some_and(|t| t.elapsed() > Duration::from_secs(1)),
            };
            if !read {
                return;
            }
            all.insert(page.clone(), None);
        }
        let (out, pages) = (out.clone(), pages.clone());
        readers.spawn(async move {
            match upnp_page(ip, &page.1).await {
                Some(h) => drop(out.send(h)),
                None => drop(pages.lock().unwrap().insert(page, Some(Instant::now()))),
            }
        });
    })
    .await;
    while readers.join_next().await.is_some() {}
    Ok(())
}
/// The device, and its description page when that is on the device itself.
pub fn read_ssdp(b: &[u8], ip: Ipv4Addr) -> Option<(Hint, Option<String>)> {
    let (head, h) = header_lines(b);
    if !(head.starts_with("HTTP/1.") && head.contains("200") || head.starts_with("NOTIFY")) {
        return None;
    }
    let get = |k: &str| h.get(k).cloned().unwrap_or_default();
    let kind = [get("st"), get("nt")].into_iter().find(|s| s.starts_with("urn:") || s.starts_with("roku:")).unwrap_or_default();
    let mut hint = Hint::new(ip, "upnp").fact(TYPE, kind).fact("server", get("server"));
    hint.leaving = get("nts") == "ssdp:byebye";
    let page = h.get("location").filter(|l| crate::http::Url::parse(l).is_ok_and(|u| u.host == ip.to_string())).cloned();
    Some((hint, page))
}
async fn upnp_page(ip: Ipv4Addr, url: &str) -> Option<Hint> {
    let r = crate::http::Request::get(crate::http::Url::parse(url).ok()?).limit(Duration::from_secs(4)).most(256 << 10).send().await.ok()?;
    read_upnp(&r.text(), ip)
}
pub fn read_upnp(xml: &str, ip: Ipv4Addr) -> Option<Hint> {
    let d = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let dev = d.descendants().find(|n| n.has_tag_name("device") || n.tag_name().name() == "device")?;
    let get = |k: &str| dev.children().find(|n| n.tag_name().name() == k).and_then(|n| n.text()).unwrap_or("").trim().to_string();
    // Sonos writes "10.0.0.9 - Sonos One - RINCON_..." as its name, and the room beside it.
    let room = get("roomName");
    let h = Hint::new(ip, "upnp")
        .fact(NAME, if room.is_empty() { get("friendlyName") } else { room })
        .fact(MAKER, get("manufacturer"))
        .fact(MODEL, Some(get("modelName")).filter(|m| !m.is_empty()).unwrap_or_else(|| get("modelNumber")))
        .fact(SERIAL, get("serialNumber"))
        .fact(TYPE, get("deviceType"));
    (!h.facts.is_empty()).then_some(h)
}

// ---------------------------------------------------------------- mDNS

/// Asked by name as well: some devices do not answer the general question.
const SERVICES: &[&str] = &["_http._tcp", "_airplay._tcp", "_raop._tcp", "_googlecast._tcp", "_sonos._tcp", "_spotify-connect._tcp", "_ipp._tcp", "_printer._tcp", "_hap._tcp", "_matter._tcp", "_hue._tcp", "_ssh._tcp", "_smb._tcp", "_workstation._tcp", "_androidtvremote2._tcp", "_axis-video._tcp", "_rtsp._tcp", "_device-info._tcp", "_adisk._tcp"];

pub fn mdns_question(names: &[String]) -> Vec<u8> {
    let mut m = Message::new(0, MessageType::Query, OpCode::Query);
    for n in names {
        if let Ok(n) = Name::from_ascii(n) {
            m.add_query(Query::query(n, RecordType::PTR));
        }
    }
    m.to_vec().unwrap_or_default()
}
pub async fn mdns(ears: &Ears, nic: &Nic, time: Duration, out: Out) -> io::Result<()> {
    // Another program may hold the port without sharing it; then devices answer to us directly.
    let s = ears.open(nic, MDNS, 5353).or_else(|_| Ear::own(nic))?;
    let mut asked: BTreeSet<String> = SERVICES.iter().map(|s| format!("{s}.local.")).collect();
    let mut all = vec!["_services._dns-sd._udp.local.".to_string()];
    all.extend(asked.iter().cloned());
    let mut book = MdnsBook { nic: nic.clone(), ..Default::default() };
    let step = time / 4;
    for _ in 0..4 {
        let mut more = vec![];
        ask(&s, SocketAddrV4::new(MDNS, 5353), &[mdns_question(&all)], step, |b, ip| {
            for t in book.read(b, ip) {
                if asked.len() < 200 && asked.insert(t.clone()) {
                    more.push(t);
                }
            }
        })
        .await;
        for h in book.hints() {
            let _ = out.send(h);
        }
        all.extend(more);
    }
    Ok(())
}

/// Collects the pieces of mDNS answers: they come in any order and in several messages.
#[derive(Default)]
pub struct MdnsBook {
    /// Service instance to host and port.
    places: BTreeMap<String, (String, u16)>,
    hosts: BTreeMap<String, BTreeSet<Ipv4Addr>>,
    texts: BTreeMap<String, Vec<(String, String)>>,
    /// Who sent it: a service instance, or a host.
    sent_by: BTreeMap<String, Ipv4Addr>,
    /// The network it was heard on.
    nic: Nic,
}
impl MdnsBook {
    /// Returns the service types that were named.
    pub fn read(&mut self, b: &[u8], from: Ipv4Addr) -> Vec<String> {
        let mut types = vec![];
        let Ok(m) = Message::from_vec(b) else { return types };
        if m.metadata.message_type != MessageType::Response {
            return types;
        }
        for r in m.all_sections() {
            let name = plain(&r.name);
            match &r.data {
                RData::PTR(p) => {
                    let to = plain(&p.0);
                    if name.starts_with("_services._dns-sd.") {
                        types.push(format!("{to}."));
                    } else {
                        self.sent_by.insert(to, from);
                    }
                }
                RData::SRV(s) => {
                    self.sent_by.insert(name.clone(), from);
                    self.places.insert(name, (plain(&s.target), s.port));
                }
                RData::TXT(t) => {
                    let all = t.txt_data.iter().filter_map(|t| String::from_utf8_lossy(t).split_once('=').map(|(k, v)| (k.to_lowercase(), v.trim().to_string())));
                    self.sent_by.insert(name.clone(), from);
                    self.texts.insert(name, all.collect());
                }
                RData::A(a) => {
                    self.sent_by.insert(name.clone(), from);
                    self.hosts.entry(name).or_default().insert(a.0);
                }
                _ => {}
            }
        }
        types
    }
    fn near(&self, ip: Ipv4Addr) -> bool {
        crate::target::in_net(ip, self.nic.ip, self.nic.prefix)
    }
    /// Where a host is to be found, and its other addresses: those inside a computer (containers), and the one a
    /// device gave itself.
    fn home(&self, host: &str) -> Option<(Ipv4Addr, Vec<Ipv4Addr>)> {
        let mut all: Vec<Ipv4Addr> = self.hosts.get(host)?.iter().copied().collect();
        let inside = |ip: &Ipv4Addr| ip.octets()[0] == 172 && (16..32).contains(&ip.octets()[1]);
        all.sort_by_key(|ip| (!self.near(*ip), ip.is_link_local() || ip.is_loopback(), inside(ip), *ip));
        let first = all.remove(0);
        Some((first, all))
    }
    fn place(&self, instance: &str) -> Option<Ipv4Addr> {
        self.places.get(instance).and_then(|(h, _)| self.home(h)).map(|h| h.0)
    }
    pub fn hints(&self) -> Vec<Hint> {
        let mut out = vec![];
        for host in self.hosts.keys() {
            let Some((ip, also)) = self.home(host) else { continue };
            let mut h = Hint { also, ..Hint::new(ip, "mdns") }.fact("host", host);
            // A router can pass on what devices in its other networks say. That is no device with a wrong address.
            if let Some(from) = self.sent_by.get(host).filter(|f| **f != ip && !self.near(ip) && !ip.is_link_local()) {
                h = h.fact(THROUGH, from.to_string());
            }
            out.push(h);
        }
        for (instance, from) in &self.sent_by {
            let Some(at) = instance.find("._") else { continue };
            let (label, service) = (&instance[..at], &instance[at + 1..]);
            let service = service.trim_end_matches(".local");
            let place = self.places.get(instance);
            // Said without an address: it belongs to the device whose other services have the same name, else to the
            // sender. But not to a router, which passes on what others say.
            let like = || self.sent_by.keys().filter(|i| i.split_once("._").is_some_and(|(l, _)| l == label)).find_map(|i| self.place(i));
            let Some(ip) = self.place(instance).or_else(like).or(Some(*from).filter(|f| Some(*f) != self.nic.gateway)) else { continue };
            let txt = |k: &str| self.texts.get(instance).and_then(|t| t.iter().find(|(n, _)| n == k)).map(|(_, v)| v.clone()).unwrap_or_default();
            // For the sound of AirPlay "md" is not a model.
            let keys = if service.starts_with("_raop") { &["am"][..] } else { &["model", "md", "am", "ty", "product"] };
            let model = keys.iter().map(|k| txt(k)).find(|v| !v.is_empty()).unwrap_or_default();
            // "AABBCCDDEEFF@Kitchen" is how AirPlay speakers write it.
            let shown = Some(txt("fn")).filter(|f| !f.is_empty()).unwrap_or_else(|| label.rsplit('@').next().unwrap_or(label).to_string());
            let mut h = Hint::new(ip, "mdns").fact(MODEL, model.trim_matches(['(', ')']));
            // Android calls this service "adb-" and its serial number.
            h = match shown.strip_prefix("adb-").filter(|_| service == "_adb._tcp") {
                Some(serial) => h.fact(SERIAL, serial),
                None => h.fact(NAME, &shown),
            };
            // "raspberrypi [88:a2:9e:00:00:01]"
            if let Some(mac) = shown.strip_suffix(']').and_then(|s| s.rsplit_once('[')).filter(|_| service == "_workstation._tcp").and_then(|(_, m)| crate::vendor::tidy_mac(m)) {
                h = h.fact(MAC, mac);
            }
            h.services.push(service.to_string());
            if let Some((_, port)) = place.filter(|p| p.1 > 0 && service.ends_with("_tcp")) {
                // On a port that says nothing by its number, the announcement tells what it is.
                let what = crate::services::announced(service).filter(|_| crate::services::port_name(*port).is_empty());
                h.ports.push((*port, what.unwrap_or("").into()));
            }
            out.push(h);
        }
        out
    }
}
fn plain(n: &Name) -> String {
    // Names are for people here: `Living\032Room` is written with its space.
    let labels: Vec<String> = n.iter().map(|l| String::from_utf8_lossy(l).into_owned()).collect();
    labels.join(".")
}

// ---------------------------------------------------------------- WS-Discovery (ONVIF)

pub fn ws_probe(kind: &str) -> Vec<u8> {
    let b: [u8; 16] = rand::random();
    let h = hex::encode(b);
    let id = format!("{}-{}-4{}-a{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..]);
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:a="http://schemas.xmlsoap.org/ws/2004/08/addressing" xmlns:d="http://schemas.xmlsoap.org/ws/2005/04/discovery" xmlns:dn="http://www.onvif.org/ver10/network/wsdl" xmlns:tds="http://www.onvif.org/ver10/device/wsdl"><s:Header><a:Action s:mustUnderstand="1">http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe</a:Action><a:MessageID>urn:uuid:{id}</a:MessageID><a:ReplyTo><a:Address>http://schemas.xmlsoap.org/ws/2004/08/addressing/role/anonymous</a:Address></a:ReplyTo><a:To s:mustUnderstand="1">urn:schemas-xmlsoap-org:ws:2005:04:discovery</a:To></s:Header><s:Body><d:Probe><d:Types>{kind}</d:Types></d:Probe></s:Body></s:Envelope>"#).into_bytes()
}
pub async fn onvif(nic: &Nic, time: Duration, out: Out) -> io::Result<()> {
    let s = Ear::own(nic)?;
    ask(&s, SocketAddrV4::new(SSDP, 3702), &[ws_probe("dn:NetworkVideoTransmitter"), ws_probe("tds:Device")], time, |b, ip| {
        if let Some(h) = read_ws(b, ip) {
            let _ = out.send(h);
        }
    })
    .await;
    Ok(())
}
pub fn read_ws(b: &[u8], ip: Ipv4Addr) -> Option<Hint> {
    let t = String::from_utf8_lossy(b);
    let d = roxmltree::Document::parse(t.trim_matches(['\u{feff}', '\0', ' ', '\r', '\n'])).ok()?;
    let m = d.descendants().find(|n| matches!(n.tag_name().name(), "ProbeMatch" | "Hello"))?;
    let get = |k: &str| m.descendants().find(|n| n.tag_name().name() == k).and_then(|n| n.text()).unwrap_or("").to_string();
    // Computers and printers answer here too.
    if !get("Types").contains("NetworkVideo") && !get("Scopes").contains("onvif.org") {
        return None;
    }
    let addrs = get("XAddrs");
    let here = ip.to_string();
    // A camera with two addresses lists both: the one it answered from is the one that works.
    let url = |s: &&str| crate::http::Url::parse(s).ok();
    let x = addrs.split_whitespace().find(|s| url(s).is_some_and(|u| u.host == here)).or_else(|| addrs.split_whitespace().find(|s| url(s).is_some()));
    let scopes = get("Scopes");
    let scope = |k: &str| {
        scopes.split_whitespace().find_map(|s| s.split_once(&format!("onvif.org/{k}/"))).map(|(_, v)| unescape(v)).unwrap_or_default()
    };
    let h = Hint::new(ip, "onvif")
        .fact(ONVIF, x.map(str::to_string).unwrap_or(format!("http://{here}/onvif/device_service")))
        .fact(NAME, scope("name"))
        .fact(MODEL, scope("hardware"))
        .fact("location", scope("location"))
        .fact(MAC, crate::vendor::tidy_mac(&scope("MAC")).unwrap_or_default());
    Some(h)
}
/// `Front%20Gate` to `Front Gate`.
pub fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let two = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], two) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3
            }
            (c, _) => {
                out.push(c);
                i += 1
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------- SADP (Hikvision, Luma)

pub async fn hikvision(ears: &Ears, nic: &Nic, time: Duration, out: Out) -> io::Result<()> {
    let s = ears.open(nic, SSDP, 37020)?;
    let q = format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><Probe><Uuid>{}</Uuid><Types>inquiry</Types></Probe>", hex::encode_upper(rand::random::<[u8; 16]>()));
    ask(&s, SocketAddrV4::new(SSDP, 37020), &[q.into_bytes()], time, |b, ip| {
        if let Some(h) = read_sadp(b, ip) {
            let _ = out.send(h);
        }
    })
    .await;
    Ok(())
}
pub fn read_sadp(b: &[u8], from: Ipv4Addr) -> Option<Hint> {
    let t = String::from_utf8_lossy(b);
    let d = roxmltree::Document::parse(t.trim_matches(['\u{feff}', '\0', ' ', '\r', '\n'])).ok()?;
    let m = d.root_element();
    if m.tag_name().name() != "ProbeMatch" {
        return None;
    }
    let get = |k: &str| m.children().find(|n| n.tag_name().name() == k).and_then(|n| n.text()).unwrap_or("").trim().to_string();
    // What it says about itself counts: a camera on another subnet cannot send from its own address.
    let ip = get("IPv4Address").parse().unwrap_or(from);
    let known = |v: String| if v == "0.0.0.0" { String::new() } else { v };
    let mut h = Hint::new(ip, "hikvision")
        .fact(MAC, crate::vendor::tidy_mac(&get("MAC")).unwrap_or_default())
        .fact(MODEL, get("DeviceDescription"))
        .fact(SERIAL, get("DeviceSN"))
        .fact(FIRMWARE, get("SoftwareVersion"))
        .fact(SET_IP, ip.to_string())
        .fact(MASK, known(get("IPv4SubnetMask")))
        .fact(GATEWAY, known(get("IPv4Gateway")))
        .fact(DHCP, get("DHCP"))
        .fact(ACTIVATED, get("Activated"));
    for (tag, name) in [("CommandPort", "Hikvision"), ("HttpPort", "Web page")] {
        if let Some(p) = get(tag).parse::<u16>().ok().filter(|p| *p > 0) {
            h.ports.push((p, name.into()));
        }
    }
    Some(h)
}

// ---------------------------------------------------------------- Ubiquiti

/// UniFi and airMAX devices tell their name, model and version to who asks, as Ubiquiti's own phone app does. Those
/// that a UniFi console manages may keep quiet; the console and the cameras answer.
pub async fn ubiquiti(nic: &Nic, time: Duration, out: Out) -> io::Result<()> {
    let s = Ear::own(nic)?;
    // Cameras only hear the group, older radios only the whole network.
    let all = Ipv4Addr::from(u32::from(nic.ip) | !crate::target::mask(nic.prefix));
    let question = [vec![1, 0, 0, 0], vec![2, 8, 0, 0]];
    let take = |b: &[u8], ip: Ipv4Addr| {
        if let Some(h) = read_ubiquiti(b, ip) {
            let _ = out.send(h);
        }
    };
    tokio::join!(ask(&s, SocketAddrV4::new(Ipv4Addr::new(233, 89, 188, 1), 10_001), &question, time, take), ask(&s, SocketAddrV4::new(all, 10_001), &question, time, |_, _| {}));
    Ok(())
}
/// A version, a command, a length, and then parts: a number, a length, what it is.
pub fn read_ubiquiti(b: &[u8], ip: Ipv4Addr) -> Option<Hint> {
    let mut rest = b.get(4..).filter(|_| matches!(b[0], 1 | 2))?;
    let mut parts: BTreeMap<u8, &[u8]> = BTreeMap::new();
    // Every network card with its address: a router has many.
    let mut cards: Vec<&[u8]> = vec![];
    while let [what, a, z, more @ ..] = rest {
        let n = u16::from_be_bytes([*a, *z]) as usize;
        let part = more.get(..n)?;
        parts.entry(*what).or_insert(part);
        if *what == 2 && n == 10 {
            cards.push(part);
        }
        rest = &more[n..];
    }
    let text = |k: u8| parts.get(&k).map(|v| String::from_utf8_lossy(v).trim_matches('\0').trim().to_string()).unwrap_or_default();
    let bare = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    // The name as somebody wrote it stands where old devices have the name for signing in.
    let (host, nice) = (text(0x0b), text(0x06));
    let name = if !nice.is_empty() && bare(&nice) == bare(&host) { nice } else { host };
    // "UVC.SAV530q.v5.6.27.67.3833779.261203.0929": the version is in the middle.
    let v = text(0x03);
    let version = match v.split_once(".v") {
        Some((_, v)) if v.starts_with(|c: char| c.is_ascii_digit()) => v.split('.').take(4).collect::<Vec<_>>().join("."),
        _ => v,
    };
    let model = [0x14, 0x15, 0x0c].map(text).into_iter().find(|m| !m.is_empty()).unwrap_or_default();
    let card = cards.iter().find(|c| c[6..] == ip.octets()).map(|c| &c[..6]);
    let mac = card.or(parts.get(&1).copied().filter(|m| m.len() == 6)).map(crate::vendor::mac_text).unwrap_or_default();
    let h = Hint::new(ip, "ubiquiti").fact(NAME, name).fact(MODEL, model).fact(FIRMWARE, version).fact(MAC, mac);
    (!h.facts.is_empty()).then(|| h.fact(MAKER, "Ubiquiti"))
}

// ---------------------------------------------------------------- one device at a time

/// Windows and Samba name of one device, with its workgroup and MAC address.
pub async fn netbios(ip: Ipv4Addr, limit: Duration) -> Option<Hint> {
    let mut q = vec![0x4E, 0x54, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x20];
    q.extend_from_slice(b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\0\0\x21\0\x01");
    read_netbios(&one_answer(ip, 137, &q, limit).await?, ip)
}
pub fn read_netbios(b: &[u8], ip: Ipv4Addr) -> Option<Hint> {
    // Header 12, name 34, type, class, ttl, length: the list starts at 56.
    let n = *b.get(56)? as usize;
    let mut h = Hint::new(ip, "netbios");
    for e in b.get(57..57 + n * 18)?.chunks(18) {
        let name = String::from_utf8_lossy(&e[..15]).trim().to_string();
        let group = e[16] & 0x80 != 0;
        match (e[15], group) {
            (0, false) => h = h.fact(NAME, name),
            (0, true) => h = h.fact("workgroup", name),
            _ => {}
        }
    }
    if let Some(mac) = b.get(57 + n * 18..63 + n * 18).filter(|m| m.iter().any(|b| *b != 0)) {
        h = h.fact(MAC, crate::vendor::mac_text(mac));
    }
    (!h.facts.is_empty()).then_some(h)
}

/// Is there an SNMP service? The first message of SNMP version 3 needs no name and no password:
/// the device answers with its engine number, which holds the maker and often the MAC address.
pub async fn snmp_there(ip: Ipv4Addr, limit: Duration) -> Option<Hint> {
    const Q: &[u8] = &[
        0x30, 0x3e, 0x02, 0x01, 0x03, 0x30, 0x11, 0x02, 0x04, 0x11, 0x22, 0x33, 0x44, 0x02, 0x03, 0x00, 0xff, 0xe3, 0x04, 0x01, 0x04, 0x02, 0x01, 0x03, 0x04, 0x10, 0x30, 0x0e, 0x04, 0x00, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x04, 0x00, 0x04, 0x00, 0x04, 0x00, 0x30, 0x14, 0x04, 0x00, 0x04, 0x00, 0xa0, 0x0e, 0x02, 0x04, 0x11, 0x22, 0x33, 0x55, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x00,
    ];
    let b = one_answer(ip, 161, Q, limit).await?;
    let mut h = Hint::new(ip, "snmp");
    h.services.push("SNMP".into());
    if let Some(e) = snmp_engine(&b)
        && e.len() == 11
        && e[4] == 3
    {
        h = h.fact(MAC, crate::vendor::mac_text(&e[5..11]));
    }
    Some(h)
}
/// The engine number out of an SNMPv3 report.
fn snmp_engine(b: &[u8]) -> Option<&[u8]> {
    use crate::snmp::tlv;
    let (_, all, _) = tlv(b)?;
    let (_, _, rest) = tlv(all)?; // version
    let (_, _, rest) = tlv(rest)?; // header
    let (_, security, _) = tlv(rest)?;
    let (_, usm, _) = tlv(security)?;
    tlv(usm).map(|(_, e, _)| e)
}

/// Send one datagram to one device and wait for one answer from it.
pub async fn one_answer(ip: Ipv4Addr, port: u16, q: &[u8], limit: Duration) -> Option<Vec<u8>> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    s.connect((ip, port)).await.ok()?;
    s.send(q).await.ok()?;
    let mut buf = vec![0u8; 65_536];
    let n = tokio::time::timeout(limit, s.recv(&mut buf)).await.ok()?.ok()?;
    buf.truncate(n);
    Some(buf)
}

/// The name the network's own name server has for this address.
pub async fn reverse_name(ip: Ipv4Addr, servers: &[String], limit: Duration) -> Option<Hint> {
    let o = ip.octets();
    let name = Name::from_ascii(format!("{}.{}.{}.{}.in-addr.arpa.", o[3], o[2], o[1], o[0])).ok()?;
    let mut m = Message::new(rand::random(), MessageType::Query, OpCode::Query);
    m.metadata.recursion_desired = true;
    m.add_query(Query::query(name, RecordType::PTR));
    let q = m.to_vec().ok()?;
    // Only a server inside the house: names of the house are not asked on the internet.
    for s in servers.iter().filter_map(|s| s.parse::<Ipv4Addr>().ok()).filter(|s| crate::target::is_private(*s)) {
        let Some(b) = one_answer(s, 53, &q, limit).await else { continue };
        let Ok(r) = Message::from_vec(&b) else { continue };
        for a in &r.answers {
            if let RData::PTR(p) = &a.data {
                return Some(Hint::new(ip, "dns").fact(NAME, plain(&p.0)));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use hickory_proto::rr::Record;
    use hickory_proto::rr::rdata::{A, PTR, SRV, TXT};

    const IP: Ipv4Addr = Ipv4Addr::new(10, 77, 0, 20);
    fn get<'a>(h: &'a Hint, k: &str) -> &'a str {
        h.facts.iter().find(|(n, _)| *n == k).map_or("", |(_, v)| v.as_str())
    }

    #[test]
    fn reads_sddp() {
        let h = read_sddp(b"NOTIFY ALIVE SDDP/1.0\r\nHost: \"amp-000FFF010203\"\r\nType: \"example:amplifier\"\r\nPrimary-Proxy: \"amplifier\"\r\nManufacturer: \"Example\"\r\nModel: \"AMP-8\"\r\nDriver: \"../amp.c4z\"\r\n\r\n", IP).unwrap();
        assert_eq!((get(&h, MODEL), get(&h, MAC), get(&h, DRIVER)), ("AMP-8", "00:0F:FF:01:02:03", ""));
    }

    #[test]
    fn a_upnp_page_is_only_read_from_the_device_itself() {
        let m = |loc: &str| format!("HTTP/1.1 200 OK\r\nST: urn:x:device:MediaRenderer:1\r\nLOCATION: {loc}\r\n\r\n");
        assert!(read_ssdp(m("http://10.77.0.20:1400/d.xml").as_bytes(), IP).unwrap().1.is_some());
        assert!(read_ssdp(m("http://10.77.0.1/steal").as_bytes(), IP).unwrap().1.is_none());
        assert!(read_ssdp(b"M-SEARCH * HTTP/1.1\r\n\r\n", IP).is_none());
        let h = read_upnp("<root xmlns='urn:schemas-upnp-org:device-1-0'><device><friendlyName>Den</friendlyName><modelName>One</modelName></device></root>", IP).unwrap();
        assert_eq!((get(&h, NAME), get(&h, MODEL)), ("Den", "One"));
    }

    #[test]
    fn puts_mdns_together() {
        let n = |s: &str| Name::from_labels(s.split('|').map(str::as_bytes)).unwrap();
        let mut m = Message::new(0, MessageType::Response, OpCode::Query);
        m.add_answer(Record::from_rdata(n("_airplay|_tcp|local"), 60, RData::PTR(PTR(n("Living Room|_airplay|_tcp|local")))));
        m.add_answer(Record::from_rdata(n("_services|_dns-sd|_udp|local"), 60, RData::PTR(PTR(n("_odd|_tcp|local")))));
        m.add_additional(Record::from_rdata(n("Living Room|_airplay|_tcp|local"), 60, RData::SRV(SRV::new(0, 0, 7000, n("lr|local")))));
        m.add_additional(Record::from_rdata(n("Living Room|_airplay|_tcp|local"), 60, RData::TXT(TXT::try_new(["model=AppleTV11,1".as_bytes()].into_iter()).unwrap())));
        m.add_additional(Record::from_rdata(n("lr|local"), 60, RData::A(A(IP))));
        let mut b = MdnsBook::default();
        assert_eq!(b.read(&m.to_vec().unwrap(), "10.77.0.99".parse().unwrap()), ["_odd._tcp.local."]);
        let h = b.hints();
        let h = h.iter().find(|h| !h.services.is_empty()).unwrap();
        assert_eq!((h.ip, get(h, NAME), get(h, MODEL)), (Some(IP), "Living Room", "AppleTV11,1"));
        assert_eq!((h.ports.as_slice(), h.services[0].as_str()), (&[(7000, String::new())][..], "_airplay._tcp"));
        assert!(b.read(b"garbage", IP).is_empty());
    }

    #[test]
    fn what_a_router_passes_on_is_not_the_routers() {
        use hickory_proto::rr::Record;
        use hickory_proto::rr::rdata::{A, SRV, TXT};
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        let say = |all: Vec<(&str, RData)>| {
            let mut m = Message::new(0, MessageType::Response, OpCode::Query);
            for (n, d) in all {
                // A dot inside a label has to be put in by its bytes.
                let name = Name::from_labels(n.split('/').map(str::as_bytes)).unwrap();
                m.add_answer(Record::from_rdata(name, 120, d));
            }
            m.to_vec().unwrap()
        };
        let host = |n: &str| Name::from_labels(n.split('/').map(str::as_bytes)).unwrap();
        let router = ip("10.77.0.254");
        let mut b = MdnsBook { nic: Nic { ip: ip("10.77.0.1"), prefix: 24, gateway: Some(router), ..Default::default() }, ..Default::default() };
        // A computer of the other network, passed on by the router; and one of its services without an address.
        b.read(&say(vec![("Studio Mac/_ssh/_tcp/local", RData::SRV(SRV::new(0, 0, 22, host("studio/local")))), ("studio/local", RData::A(A(ip("10.88.0.24"))))]), router);
        b.read(&say(vec![("Studio Mac/_device-info/_tcp/local", RData::TXT(TXT::try_new(["model=Macmini7,1".as_bytes()].into_iter()).unwrap()))]), router);
        b.read(&say(vec![("Nobody/_device-info/_tcp/local", RData::TXT(TXT::try_new(["model=X1".as_bytes()].into_iter()).unwrap()))]), router);
        // One device with three addresses.
        b.read(&say(vec![("box/local", RData::A(A(ip("172.18.0.1")))), ("box/local", RData::A(A(ip("169.254.1.2")))), ("box/local", RData::A(A(ip("10.77.0.9"))))]), ip("10.77.0.9"));
        let h = b.hints();
        let of = |i: &str| h.iter().filter(|h| h.ip == Some(ip(i))).collect::<Vec<_>>();
        assert!(of("10.77.0.254").is_empty(), "{h:#?}");
        assert!(of("10.88.0.24").iter().any(|h| get(h, MODEL) == "Macmini7,1"));
        assert!(of("10.88.0.24").iter().any(|h| get(h, THROUGH) == "10.77.0.254"));
        assert_eq!((of("10.77.0.9")[0].also.len(), of("172.18.0.1").len(), of("169.254.1.2").len()), (2, 0, 0));
    }

    #[test]
    fn reads_ubiquiti() {
        let part = |k: u8, v: &[u8]| [&[k][..], &(v.len() as u16).to_be_bytes(), v].concat();
        let all = |parts: &[Vec<u8>]| { let p = parts.concat(); [&[1, 0][..], &(p.len() as u16).to_be_bytes(), &p].concat() };
        let ip = Ipv4Addr::new(10, 77, 0, 9);
        let b = all(&[part(1, &[0x68, 0xD7, 0x9A, 0, 0, 1]), part(3, b"UVC.SAV530q.v5.6.27.67.3833779.261203.0929"), part(0x0b, b"Front Porch"), part(0x0c, b"UVC G5 Turret Ultra")]);
        let h = read_ubiquiti(&b, ip).unwrap();
        assert_eq!([NAME, MODEL, FIRMWARE, MAC].map(|k| get(&h, k)), ["Front Porch", "UVC G5 Turret Ultra", "5.6.27.67", "68:D7:9A:00:00:01"]);
        let h = read_ubiquiti(&all(&[part(6, b"Example's Router"), part(0x0b, b"Examples-Router"), part(3, b"6.1.12"), part(0x0c, b"UDMPRO"), part(1, &[0x68, 0xD7, 0x9A, 0, 0, 1]), part(2, &[0x68, 0xD7, 0x9A, 0, 0, 7, 192, 0, 2, 1]), part(2, &[0x68, 0xD7, 0x9A, 0, 0, 8, 10, 77, 0, 9])]), ip).unwrap();
        assert_eq!([NAME, MODEL, FIRMWARE, MAC].map(|k| get(&h, k)), ["Example's Router", "UDMPRO", "6.1.12", "68:D7:9A:00:00:08"]);
        assert_eq!(get(&read_ubiquiti(&all(&[part(6, b"ubnt"), part(0x0b, b"Barn")]), ip).unwrap(), NAME), "Barn");
        assert!(read_ubiquiti(&b[..20], ip).is_none() && read_ubiquiti(b"\x01\0\0\0", ip).is_none() && read_ubiquiti(b"", ip).is_none());
    }

    #[test]
    fn reads_onvif_and_sadp() {
        let x = r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"><s:Body><ProbeMatches xmlns="d"><ProbeMatch><Types>dn:NetworkVideoTransmitter</Types><Scopes>onvif://www.onvif.org/name/Front%20Gate onvif://www.onvif.org/hardware/CAM-4</Scopes><XAddrs>http://169.254.1.1/onvif/device_service http://10.77.0.20/onvif/device_service</XAddrs></ProbeMatch></ProbeMatches></s:Body></s:Envelope>"#;
        let h = read_ws(x.as_bytes(), IP).unwrap();
        assert_eq!((get(&h, NAME), get(&h, ONVIF)), ("Front Gate", "http://10.77.0.20/onvif/device_service"));
        assert!(read_ws(x.replace("NetworkVideoTransmitter", "Printer").replace("onvif.org", "x").as_bytes(), IP).is_none());
        let h = read_sadp(b"<?xml version=\"1.0\"?>\r\n<ProbeMatch><MAC>bc-ad-28-00-00-01</MAC><IPv4Address>192.168.1.64</IPv4Address><IPv4SubnetMask>255.255.255.0</IPv4SubnetMask><DeviceDescription>CAM-2</DeviceDescription><HttpPort>80</HttpPort><Activated>false</Activated></ProbeMatch>", IP).unwrap();
        assert_eq!((h.ip.unwrap().to_string().as_str(), get(&h, MAC), get(&h, ACTIVATED)), ("192.168.1.64", "BC:AD:28:00:00:01", "false"));
    }

    #[test]
    fn reads_netbios() {
        let mut b = vec![0u8; 56];
        b.push(2);
        b.extend_from_slice(b"RACK-PC        \0\x04\0WORKGROUP      \0\x84\0");
        b.extend_from_slice(&[0, 0x0F, 0xFF, 1, 2, 3]);
        let h = read_netbios(&b, IP).unwrap();
        assert_eq!((get(&h, NAME), get(&h, "workgroup"), get(&h, MAC)), ("RACK-PC", "WORKGROUP", "00:0F:FF:01:02:03"));
        assert!(read_netbios(&b[..60], IP).is_none());
    }

    #[test]
    fn unescapes() {
        assert_eq!(unescape("Front%20Gate%2"), "Front Gate%2");
    }
}
