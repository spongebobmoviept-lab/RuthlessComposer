//! What devices say about themselves, live: SDDP (Control4), SSDP and mDNS.
//!
//! Every different announcement is one line; when it comes again its time moves on and the count
//! goes up. It listens only while somebody reads it, and stops by itself after that.
use crate::discover::{self, MdnsBook};
use crate::ear::Ear;
use crate::engine::Engine;
use crate::sys;
use c4_ctx::c4_core::discovery as sddp;
use c4_ctx::{Value, json};
use hickory_proto::op::{Message, MessageType};
use serde::Serialize;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Without a reader it stops after this.
const ALONE: Duration = Duration::from_secs(90);
const MOST: usize = 600;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Said {
    pub id: u64,
    pub first: i64,
    pub at: i64,
    pub times: u64,
    /// `sddp`, `ssdp` or `mdns`.
    pub how: &'static str,
    /// `identify` (somebody pressed its button), `here`, `answer`, `leaving`, `asks`.
    pub what: &'static str,
    pub ip: String,
    pub name: String,
    pub maker: String,
    pub model: String,
    pub driver: String,
    /// Its type, in its own words.
    pub kind: String,
    /// The last message as it came. Empty for mDNS, which is not text.
    pub text: String,
}

#[derive(Default)]
pub struct Announcements(Mutex<State>);
#[derive(Default)]
struct State {
    seq: u64,
    since: i64,
    read: Option<Instant>,
    task: Option<tokio::task::AbortHandle>,
    /// Where it asks from. An answer goes back to the port that asked.
    asks: Vec<(&'static str, Arc<Ear>)>,
    notes: Vec<String>,
    said: Vec<Said>,
}
impl Drop for State {
    fn drop(&mut self) {
        if let Some(t) = &self.task {
            t.abort();
        }
    }
}

const WAYS: [(&str, &str, Ipv4Addr, u16); 3] = [("sddp", "Control4", sddp::GROUP, sddp::PORT), ("ssdp", "UPnP", Ipv4Addr::new(239, 255, 255, 250), 1900), ("mdns", "Bonjour", Ipv4Addr::new(224, 0, 0, 251), 5353)];

/// `on`: start or stop; nothing: only read. `search`: ask everybody to announce itself now.
pub async fn read(e: &Arc<Engine>, on: Option<bool>, search: bool) -> Value {
    if on == Some(false) {
        let mut s = e.announcements.0.lock().unwrap();
        if let Some(t) = s.task.take() {
            t.abort();
        }
        s.asks.clear();
    } else if on == Some(true) && e.announcements.0.lock().unwrap().task.is_none() {
        start(e);
    }
    if search {
        let asks = e.announcements.0.lock().unwrap().asks.clone();
        for (how, ear) in asks {
            let (q, group, port) = match how {
                "sddp" => (sddp::search_message(), sddp::GROUP, sddp::PORT),
                "ssdp" => (b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: ssdp:all\r\n\r\n".to_vec(), WAYS[1].2, 1900),
                _ => (discover::mdns_question(&["_services._dns-sd._udp.local.".into()]), WAYS[2].2, 5353),
            };
            ear.say(&q, SocketAddrV4::new(group, port)).await;
        }
    }
    let mut s = e.announcements.0.lock().unwrap();
    s.read = Some(Instant::now());
    json!({ "on": s.task.is_some(), "since": s.since, "notes": s.notes, "said": s.said })
}

fn start(e: &Arc<Engine>) {
    let nics: Vec<_> = sys::nics().into_iter().filter(|n| !n.virtual_net || n.default).collect();
    let own: Vec<Ipv4Addr> = nics.iter().map(|n| n.ip).collect();
    // What is open, and what comes in there.
    let (mut open, mut heard) = (vec![], vec![]);
    let (mut asks, mut notes) = (vec![], vec![]);
    for (how, name, group, port) in WAYS {
        let mut usual = vec![];
        for n in &nics {
            match e.ears.open(n, group, port) {
                Ok(ear) => usual.push(ear),
                Err(x) if x.kind() == std::io::ErrorKind::AddrInUse => {
                    let t = format!("Something else on this computer listens for {name} devices, too. Here you see only who answers after \"Ask everyone to answer\".");
                    if !notes.contains(&t) {
                        notes.push(t);
                    }
                }
                Err(x) => notes.push(format!("{name} devices are not heard on {}: {x}", n.name)),
            }
        }
        heard.extend(usual.first().map(|ear| (how, ear.listen_everywhere())));
        // Many programs share the port of UPnP, and an answer goes to only one of them. So that
        // question comes from a port of our own, and the others do when the usual one is taken.
        let from = if how == "ssdp" || usual.is_empty() { nics.iter().filter_map(|n| Ear::own(n).ok()).inspect(|ear| heard.push((how, ear.listen()))).collect() } else { usual.clone() };
        asks.extend(from.into_iter().map(|ear| (how, ear)));
        open.extend(usual);
    }
    if nics.is_empty() {
        notes.push("This computer is not on a network.".into());
    }
    let me = Arc::downgrade(e);
    let task = tokio::spawn(async move {
        let _open = open;
        let mut work = tokio::task::JoinSet::new();
        for (how, mut heard) in heard {
            let (me, own) = (me.clone(), own.clone());
            work.spawn(async move {
                while let Some((b, ip)) = heard.next().await {
                    // Our own question comes back to us.
                    let lines = if own.contains(&ip) { vec![] } else { hear(how, &b, ip) };
                    let Some(e) = me.upgrade() else { return };
                    if !lines.is_empty() {
                        let new = e.announcements.add(lines);
                        e.ctx.emit("net", "said", json!({ "new": new }));
                    }
                }
            });
        }
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let Some(e) = me.upgrade() else { return };
            let mut s = e.announcements.0.lock().unwrap();
            if s.read.is_none_or(|t| t.elapsed() > ALONE) {
                s.task = None;
                s.asks.clear();
                return;
            }
        }
    });
    let mut s = e.announcements.0.lock().unwrap();
    (s.task, s.asks, s.notes, s.since, s.read) = (Some(task.abort_handle()), asks, notes, crate::device::now(), Some(Instant::now()));
    s.said.clear();
}

impl Announcements {
    /// True when something was not there before.
    fn add(&self, lines: Vec<Said>) -> bool {
        let mut s = self.0.lock().unwrap();
        let now = crate::device::now();
        let mut new = false;
        for l in lines {
            // A device sends one SSDP message for each of its parts: that is one line here.
            let same = |o: &Said| o.how == l.how && o.what == l.what && o.ip == l.ip && if l.how == "ssdp" { true } else { o.name == l.name && o.kind == l.kind };
            if let Some(o) = s.said.iter_mut().find(|o| same(o)) {
                (o.at, o.times) = (now, o.times + 1);
                // "...:device:MediaRenderer:1" says more than "upnp:rootdevice".
                if l.kind.contains(":device:") || o.kind.is_empty() {
                    o.kind = l.kind;
                }
                for (to, from) in [(&mut o.maker, l.maker), (&mut o.model, l.model), (&mut o.driver, l.driver), (&mut o.name, l.name), (&mut o.text, l.text)] {
                    if !from.is_empty() {
                        *to = from;
                    }
                }
            } else {
                s.seq += 1;
                new = true;
                let id = s.seq;
                s.said.push(Said { id, first: now, at: now, times: 1, ..l });
            }
        }
        if s.said.len() > MOST {
            let oldest = s.said.iter().enumerate().min_by_key(|(_, o)| o.at).map(|(i, _)| i).unwrap();
            s.said.remove(oldest);
        }
        new
    }
}

/// One message in plain words. Nothing for what cannot be read.
pub fn hear(how: &'static str, b: &[u8], ip: Ipv4Addr) -> Vec<Said> {
    let text = || String::from_utf8_lossy(&b[..b.len().min(4000)]).trim_end().to_string();
    let said = |what, name: String, kind: String| Said { how, what, ip: ip.to_string(), name, kind, ..Default::default() };
    match how {
        "sddp" => {
            let t = text();
            let head = t.lines().next().unwrap_or("").to_uppercase();
            if let Some(w) = head.strip_prefix("SEARCH") {
                let who = w.split_whitespace().next().unwrap_or("*");
                return vec![Said { text: t.clone(), ..said("asks", String::new(), if who == "*" { "everything".into() } else { who.to_lowercase() }) }];
            }
            let Some(f) = sddp::parse(b, &ip.to_string()) else { return vec![] };
            let what = if f.leaving { "leaving" } else if head.contains("IDENTIFY") { "identify" } else if head.starts_with("NOTIFY") { "here" } else { "answer" };
            vec![Said { maker: f.manufacturer, model: f.model, driver: f.driver, text: t, ..said(what, f.host, f.device_type) }]
        }
        "ssdp" => {
            let (head, h) = discover::header_lines(b);
            let get = |k: &str| h.get(k).cloned().unwrap_or_default();
            let (what, kind) = if head.starts_with("M-SEARCH") {
                ("asks", get("st"))
            } else if head.starts_with("NOTIFY") {
                (if get("nts") == "ssdp:byebye" { "leaving" } else { "here" }, get("nt"))
            } else if head.starts_with("HTTP/1.") && head.contains("200") {
                ("answer", get("st"))
            } else {
                return vec![];
            };
            vec![Said { text: text(), ..said(what, String::new(), kind) }]
        }
        _ => {
            let Ok(m) = Message::from_vec(b) else { return vec![] };
            if m.metadata.message_type == MessageType::Query {
                let mut asked: Vec<String> = m.queries.iter().map(|q| q.name().to_string().trim_end_matches('.').trim_end_matches(".local").to_string()).collect();
                asked.sort();
                asked.dedup();
                let more = asked.len().saturating_sub(3);
                asked.truncate(3);
                return if asked.is_empty() { vec![] } else { vec![said("asks", String::new(), asked.join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() })] };
            }
            let mut book = MdnsBook::default();
            let types = book.read(b, ip);
            let get = |h: &crate::device::Hint, k: &str| h.facts.iter().find(|f| f.0 == k).map(|f| f.1.clone()).unwrap_or_default();
            let mut out: Vec<Said> = book.hints().iter().filter(|h| !h.services.is_empty()).map(|h| Said { model: get(h, crate::device::MODEL), ..said("here", get(h, crate::device::NAME), h.services.join(", ")) }).collect();
            if out.is_empty() {
                out = types.iter().map(|t| said("answer", String::new(), t.trim_end_matches('.').trim_end_matches(".local").to_string())).collect();
            }
            out.dedup();
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const IP: Ipv4Addr = Ipv4Addr::new(10, 77, 0, 9);
    const ALIVE: &str = "NOTIFY ALIVE SDDP/1.0\r\nHost: \"amp-1\"\r\nType: \"example:amplifier\"\r\nManufacturer: \"Example\"\r\nModel: \"AMP-8\"\r\nDriver: \"amp_example.c4z\"\r\n\r\n";

    #[test]
    fn reads_sddp() {
        let one = |t: &str| hear("sddp", t.as_bytes(), IP).pop().unwrap();
        let a = one(ALIVE);
        assert_eq!((a.what, a.name.as_str(), a.model.as_str(), a.driver.as_str()), ("here", "amp-1", "AMP-8", "amp_example.c4z"));
        assert_eq!(one(&ALIVE.replace("ALIVE", "IDENTIFY")).what, "identify");
        assert_eq!(one(&ALIVE.replace("ALIVE", "OFFLINE")).what, "leaving");
        assert_eq!(one("SEARCH * SDDP/1.0\r\nHost: 239.255.255.250:1902\r\n\r\n").kind, "everything");
        assert!(hear("sddp", b"\0\xff noise", IP).is_empty());
    }

    #[test]
    fn the_same_again_is_one_line() {
        let a = Announcements::default();
        assert!(a.add(hear("sddp", ALIVE.as_bytes(), IP)));
        assert!(!a.add(hear("sddp", ALIVE.as_bytes(), IP)));
        assert!(a.add(hear("sddp", ALIVE.replace("ALIVE", "IDENTIFY").as_bytes(), IP)), "a pressed button is something new");
        // Three parts of one device are one line, and the telling type stays.
        for nt in ["upnp:rootdevice", "urn:schemas-upnp-org:device:MediaRenderer:1", "urn:schemas-upnp-org:service:AVTransport:1"] {
            a.add(hear("ssdp", format!("NOTIFY * HTTP/1.1\r\nNT: {nt}\r\nNTS: ssdp:alive\r\nSERVER: Example/1.0\r\n\r\n").as_bytes(), IP));
        }
        let s = a.0.lock().unwrap();
        assert_eq!(s.said.iter().map(|l| (l.how, l.times)).collect::<Vec<_>>(), [("sddp", 2), ("sddp", 1), ("ssdp", 3)]);
        assert!(s.said[2].kind.contains("MediaRenderer"));
    }

    #[test]
    fn never_grows_without_end() {
        let a = Announcements::default();
        for i in 0..MOST + 50 {
            a.add(hear("sddp", ALIVE.replace("amp-1", &format!("amp-{i}")).as_bytes(), IP));
        }
        assert_eq!(a.0.lock().unwrap().said.len(), MOST);
    }
}
