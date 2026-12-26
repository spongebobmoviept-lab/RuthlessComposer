//! Find Control4-ready devices on the local network (SDDP), a port of `engine/discovery.py`.
//! It only asks "who is there" and listens; it changes nothing on any device.

use c4_ctx::{json, Value};
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

/// The SDDP multicast group.
pub const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
/// The SDDP port.
pub const PORT: u16 = 1902;

/// One device that answered.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    /// Address the answer came from.
    pub ip: String,
    /// True for a goodbye (`OFFLINE`) message.
    pub leaving: bool,
    /// The device's own host name; the key devices are told apart by.
    pub host: String,
    /// SDDP type (`acme:receiver`).
    pub device_type: String,
    /// Primary proxy (`receiver`).
    pub proxy: String,
    /// Manufacturer.
    pub manufacturer: String,
    /// Model.
    pub model: String,
    /// The driver file the device names for itself.
    pub driver: String,
}

impl Found {
    /// JSON with the Python engine's field names, plus `driver_named`.
    pub fn to_json(&self) -> Value {
        let named = driver_named(&self.driver);
        json!({
            "ip": self.ip,
            "host": self.host,
            "type": self.device_type,
            "proxy": self.proxy,
            "manufacturer": self.manufacturer,
            "model": self.model,
            "driver": if named { Some(self.driver.as_str()) } else { None },
            "matched": if named { "named by the device" } else { "the device names no driver file" },
        })
    }
}

/// True when the text is a plain driver file name (`name.c4z` / `name.c4i`), with nothing
/// that could be a path.
pub fn driver_named(f: &str) -> bool {
    let lower = f.to_ascii_lowercase();
    let stem = match lower.strip_suffix(".c4i").or_else(|| lower.strip_suffix(".c4z")) {
        Some(s) => s,
        None => return false,
    };
    !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | ' ' | '.' | '(' | ')' | '+' | '-'))
}

/// Decode one SDDP datagram: a search answer (`SDDP/1.0 200`) or a `NOTIFY`.
pub fn parse(data: &[u8], ip: &str) -> Option<Found> {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.split("\r\n");
    let head = lines.next()?;
    if !(head.starts_with("SDDP/1.0 200") || head.starts_with("NOTIFY")) {
        return None;
    }
    let mut h: BTreeMap<String, String> = BTreeMap::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if !v.is_empty() {
                h.insert(k.trim().to_lowercase(), v.trim().trim_matches('"').to_string());
            }
        }
    }
    let get = |k: &str| h.get(k).cloned().unwrap_or_default();
    Some(Found {
        ip: ip.to_string(),
        leaving: head.contains("OFFLINE"),
        host: get("host"),
        device_type: get("type"),
        proxy: get("primary-proxy"),
        manufacturer: get("manufacturer"),
        model: get("model"),
        driver: get("driver"),
    })
}

/// Search the local network for `seconds` and return what answered, sorted by maker, model
/// and address.
pub async fn scan(seconds: f64) -> std::io::Result<Vec<Found>> {
    scan_at(SocketAddr::V4(SocketAddrV4::new(GROUP, PORT)), seconds, true).await
}

/// [`scan`] with the address the search is sent to, and whether to also listen on the SDDP
/// port for the announcements devices send by themselves (the tests use a local address
/// and do not listen).
pub async fn scan_at(target: SocketAddr, seconds: f64, announcements: bool) -> std::io::Result<Vec<Found>> {
    // If another program has the SDDP port, any free port still gets the answers to our
    // own search.
    let on_sddp_port = if announcements {
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)).await.ok()
    } else {
        None
    };
    let socket = match on_sddp_port {
        Some(s) => {
            let _ = s.join_multicast_v4(GROUP, Ipv4Addr::UNSPECIFIED);
            s
        }
        None => UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?,
    };
    let search = format!("SEARCH * SDDP/1.0\r\nHost: {GROUP}:{PORT}\r\n\r\n");
    // Send the search out every network card, not only the one with the default route, so a
    // controller on a second card (a tunnel, a VPN, a second LAN) still answers.
    let cards = local_cards();
    let end = Instant::now() + Duration::from_secs_f64(seconds.clamp(0.2, 30.0));
    let mut next_ask = Instant::now();
    let mut found: BTreeMap<String, Found> = BTreeMap::new();
    let mut buf = vec![0u8; 8192];
    while Instant::now() < end {
        if Instant::now() >= next_ask {
            send_search(&socket, search.as_bytes(), target, &cards).await;
            next_ask = Instant::now() + Duration::from_secs(2);
        }
        let wait = end
            .min(next_ask)
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(10));
        let (n, from) = match tokio::time::timeout(wait, socket.recv_from(&mut buf)).await {
            Ok(Ok(x)) => x,
            Ok(Err(_)) | Err(_) => continue,
        };
        match parse(&buf[..n], &from.ip().to_string()) {
            Some(x) if x.leaving => {
                found.remove(&x.host);
            }
            Some(x) if !x.host.is_empty() => {
                found.insert(x.host.clone(), x);
            }
            _ => {}
        }
    }
    let mut out: Vec<Found> = found.into_values().collect();
    out.sort_by(|a, b| (&a.manufacturer, &a.model, &a.ip).cmp(&(&b.manufacturer, &b.model, &b.ip)));
    Ok(out)
}

/// This computer's network-card addresses, so the search in [`scan_at`] goes out every one.
fn local_cards() -> Vec<Ipv4Addr> {
    c4_area_net::card_ips()
}

/// Send the search out every card, setting the outgoing card for the multicast each time, so a
/// controller on any card answers. A card that refuses is skipped, never fatal — the earlier code
/// failed the whole search on the first `send_to` error, so a machine with more than one card (or
/// an unusual default route) found nothing at all. A non-multicast target (the tests' local
/// responder) gets one plain send.
async fn send_search(socket: &UdpSocket, search: &[u8], target: SocketAddr, cards: &[Ipv4Addr]) {
    let multicast = match target {
        SocketAddr::V4(a) => a.ip().is_multicast(),
        SocketAddr::V6(a) => a.ip().is_multicast(),
    };
    if multicast && !cards.is_empty() {
        let sref = socket2::SockRef::from(socket);
        for ip in cards {
            if sref.set_multicast_if_v4(ip).is_ok() {
                let _ = socket.send_to(search, target).await;
            }
        }
        return;
    }
    let _ = socket.send_to(search, target).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Diagnostic, ignored by default: run the real finder on THIS machine and print what answers.
    ///   cargo test -p c4-mcp --lib -- --ignored --nocapture live_scan_this_machine
    #[tokio::test]
    #[ignore]
    async fn live_scan_this_machine() {
        eprintln!("cards = {:?}", local_cards());
        let found = scan(6.0).await.expect("scan ok");
        eprintln!("LIVE-SCAN found {} device(s)", found.len());
        for f in &found {
            eprintln!(
                "  ip={} host={} type={} mfr={} model={} driver={}",
                f.ip, f.host, f.device_type, f.manufacturer, f.model, f.driver
            );
        }
    }

    const ANSWER: &str = "SDDP/1.0 200 OK\r\nFrom: \"192.0.2.20:1902\"\r\nHost: \"amp-0001\"\r\nMax-Age: 1800\r\nType: \"acme:amplifier\"\r\nPrimary-Proxy: \"amplifier\"\r\nProxies: \"amplifier\"\r\nManufacturer: \"Acme\"\r\nModel: \"A-100\"\r\nDriver: \"acme_a100.c4z\"\r\n\r\n";

    #[test]
    fn parses_an_answer_and_ignores_other_traffic() {
        let f = parse(ANSWER.as_bytes(), "192.0.2.20").unwrap();
        assert_eq!(f.host, "amp-0001");
        assert_eq!(f.device_type, "acme:amplifier");
        assert_eq!(f.proxy, "amplifier");
        assert_eq!(f.driver, "acme_a100.c4z");
        assert!(!f.leaving);
        assert_eq!(f.to_json()["matched"], "named by the device");
        assert!(parse(b"SEARCH * SDDP/1.0\r\n\r\n", "192.0.2.1").is_none());
        let bye = parse(b"NOTIFY OFFLINE SDDP/1.0\r\nHost: \"amp-0001\"\r\n\r\n", "192.0.2.20").unwrap();
        assert!(bye.leaving);
    }

    #[test]
    fn a_driver_name_is_never_a_path() {
        assert!(driver_named("acme_a100.c4z"));
        assert!(driver_named("Acme Amp (v2).c4i"));
        assert!(!driver_named("../etc/passwd.c4z"));
        assert!(!driver_named("a/b.c4z"));
        assert!(!driver_named(".c4z"));
        assert!(!driver_named("driver.zip"));
    }

    #[tokio::test]
    async fn scan_collects_answers_from_a_local_responder() {
        let responder = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let target = responder.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let (n, from) = responder.recv_from(&mut buf).await.unwrap();
            assert!(buf[..n].starts_with(b"SEARCH * SDDP/1.0"));
            responder.send_to(ANSWER.as_bytes(), from).await.unwrap();
            responder
                .send_to(ANSWER.replace("amp-0001", "amp-0002").replace("A-100", "A-050").as_bytes(), from)
                .await
                .unwrap();
        });
        let found = scan_at(target, 0.6, false).await.unwrap();
        task.await.unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].model, "A-050", "sorted by maker, model, address");
        assert_eq!(found[1].host, "amp-0001");
    }
}
