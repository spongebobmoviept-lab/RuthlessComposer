//! Finding Control4-ready devices on the local network (SDDP): a port of
//! `engine/discovery.py`. It only listens and asks "who is there"; it changes nothing on
//! any device.
//!
//! [`parse`] is checked against the Python parser. [`scan`] opens a UDP socket on the
//! local network and has not been run from this crate: **untested live from this crate**.

use crate::error::Result;
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

/// The SDDP multicast group.
pub const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
/// The SDDP port.
pub const PORT: u16 = 1902;

/// One device that announced itself.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Found {
    /// The address the message came from.
    pub ip: String,
    /// True when the device said it is going offline.
    pub leaving: bool,
    /// The device's own name on the network (unique per device).
    pub host: String,
    /// Its SDDP type, for example `control4:light`.
    #[serde(rename = "type")]
    pub device_type: String,
    /// The proxy it wants.
    pub proxy: String,
    /// Maker.
    pub manufacturer: String,
    /// Model.
    pub model: String,
    /// The driver file it names, if any.
    pub driver: String,
}

/// Read one SDDP message (a search answer or a `NOTIFY`). `None` for anything else.
pub fn parse(data: &[u8], ip: &str) -> Option<Found> {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.split("\r\n");
    let head = lines.next().unwrap_or("");
    if !(head.starts_with("SDDP/1.0 200") || head.starts_with("NOTIFY")) {
        return None;
    }
    let mut h: BTreeMap<String, String> = BTreeMap::new();
    for l in lines {
        let Some((k, v)) = l.split_once(':') else { continue };
        if v.is_empty() {
            continue;
        }
        h.insert(k.trim().to_lowercase(), py_strip(v).trim_matches('"').to_string());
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

/// Python's `str.strip()`.
fn py_strip(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

/// The search request: who is there?
pub fn search_message() -> Vec<u8> {
    format!("SEARCH * SDDP/1.0\r\nHost: {GROUP}:{PORT}\r\n\r\n").into_bytes()
}

/// True when `name` is a plain driver file name (`[\w .()+-]+\.c4[iz]`): the only form of
/// a device's own driver answer that is used.
pub fn is_driver_file_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".c4i").or_else(|| name.strip_suffix(".c4z")) else {
        return false;
    };
    !stem.is_empty() && stem.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | ' ' | '.' | '(' | ')' | '+' | '-'))
}

/// Listen on the SDDP group for `seconds`, asking "who is there" every two seconds.
/// Returns the devices seen, sorted by maker, model and address; a device that said
/// goodbye is dropped. Fails when the port is taken by another program without sharing.
/// **untested live from this crate**
pub async fn scan(seconds: Duration) -> Result<Vec<Found>> {
    let socket = {
        let s = std::net::UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT))?;
        s.set_nonblocking(true)?;
        s.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED)?;
        tokio::net::UdpSocket::from_std(s)?
    };
    let mut found: BTreeMap<String, Found> = BTreeMap::new();
    let end = tokio::time::Instant::now() + seconds;
    let mut ask = tokio::time::interval(Duration::from_secs(2));
    let mut buf = vec![0u8; 8192];
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(end) => break,
            _ = ask.tick() => {
                socket.send_to(&search_message(), SocketAddrV4::new(GROUP, PORT)).await?;
            }
            got = socket.recv_from(&mut buf) => {
                let (n, from) = got?;
                match parse(&buf[..n], &from.ip().to_string()) {
                    Some(x) if x.leaving => { found.remove(&x.host); }
                    Some(x) if !x.host.is_empty() => { found.insert(x.host.clone(), x); }
                    _ => {}
                }
            }
        }
    }
    let mut out: Vec<Found> = found.into_values().collect();
    out.sort_by(|a, b| (&a.manufacturer, &a.model, &a.ip).cmp(&(&b.manufacturer, &b.model, &b.ip)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_like_the_python_engine() {
        // discovery.parse(b'NOTIFY ALIVE SDDP/1.0\r\nFrom: "192.0.2.9:1902"\r\nHost: "amp-000FFF000000"\r\n
        //   Max-Age: 1800\r\nType: "example:amplifier"\r\nPrimary-Proxy: "amplifier"\r\nProxies: "amplifier"\r\n
        //   Manufacturer: "Example"\r\nModel: "AMP-8"\r\nDriver: "amp_example.c4z"\r\n\r\n', "192.0.2.9")
        let msg = b"NOTIFY ALIVE SDDP/1.0\r\nFrom: \"192.0.2.9:1902\"\r\nHost: \"amp-000FFF000000\"\r\nMax-Age: 1800\r\nType: \"example:amplifier\"\r\nPrimary-Proxy: \"amplifier\"\r\nProxies: \"amplifier\"\r\nManufacturer: \"Example\"\r\nModel: \"AMP-8\"\r\nDriver: \"amp_example.c4z\"\r\n\r\n";
        let f = parse(msg, "192.0.2.9").unwrap();
        assert_eq!(
            serde_json::to_value(&f).unwrap(),
            serde_json::json!({"ip": "192.0.2.9", "leaving": false, "host": "amp-000FFF000000", "type": "example:amplifier",
                "proxy": "amplifier", "manufacturer": "Example", "model": "AMP-8", "driver": "amp_example.c4z"})
        );
        let bye = parse(b"NOTIFY OFFLINE SDDP/1.0\r\nHost: \"amp-000FFF000000\"\r\n\r\n", "192.0.2.9").unwrap();
        assert!(bye.leaving && bye.driver.is_empty());
        assert!(parse(b"SDDP/1.0 200 OK\r\nHost: x\r\n\r\n", "192.0.2.1").is_some());
        assert!(parse(b"SEARCH * SDDP/1.0\r\nHost: 239.255.255.250:1902\r\n\r\n", "192.0.2.1").is_none());
        assert_eq!(search_message(), b"SEARCH * SDDP/1.0\r\nHost: 239.255.255.250:1902\r\n\r\n");
        assert!(is_driver_file_name("amp_example (v2).c4z") && is_driver_file_name("light.c4i"));
        assert!(!is_driver_file_name("../x.c4z") && !is_driver_file_name(".c4z") && !is_driver_file_name("x.zip"));
    }
}
