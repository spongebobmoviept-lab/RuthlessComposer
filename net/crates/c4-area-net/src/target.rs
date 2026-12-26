//! Which addresses may be scanned. The rules of the program stand here and nowhere else:
//! public addresses are refused, networks this computer is not part of ask first, and a scan
//! has a largest size.
use crate::sys::Nic;
use c4_ctx::{AreaError, AreaResult, json};
use std::collections::BTreeSet;
use std::net::Ipv4Addr;

/// The most addresses in one scan (a /20).
pub const MOST: usize = 4096;

/// An address inside a house or on this computer. Everything else belongs to somebody else.
pub fn is_private(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_loopback() || ip.is_link_local() || (ip.octets()[0] == 100 && ip.octets()[1] & 0xC0 == 64)
}

pub fn mask(prefix: u8) -> u32 {
    if prefix == 0 { 0 } else { u32::MAX << (32 - prefix.min(32) as u32) }
}

pub fn in_net(ip: Ipv4Addr, net: Ipv4Addr, prefix: u8) -> bool {
    u32::from(ip) & mask(prefix) == u32::from(net) & mask(prefix)
}

fn bad(what: &str) -> AreaError {
    AreaError::bad_request(format!("\"{what}\" is not a range. Write it like 192.168.1.0/24, 192.168.1.10-50 or 192.168.1.20."))
}

/// First and last address of one written range.
fn one(s: &str) -> AreaResult<(u32, u32)> {
    let ip = |t: &str| t.trim().parse::<Ipv4Addr>().map(u32::from).map_err(|_| bad(s));
    if let Some((net, len)) = s.split_once('/') {
        let len: u8 = len.trim().parse().ok().filter(|n| *n <= 32).ok_or_else(|| bad(s))?;
        let first = ip(net)? & mask(len);
        let last = first | !mask(len);
        // The network and broadcast addresses are not devices.
        return Ok(if len < 31 { (first + 1, last - 1) } else { (first, last) });
    }
    if let Some((a, b)) = s.split_once('-') {
        let a = ip(a)?;
        let b = match b.trim().parse::<u8>() {
            Ok(n) => a & 0xFFFF_FF00 | n as u32,
            Err(_) => ip(b)?,
        };
        return if a <= b { Ok((a, b)) } else { Err(AreaError::bad_request(format!("\"{s}\" ends before it starts."))) };
    }
    if let Some(net) = s.strip_suffix(".*") {
        let first = ip(&format!("{net}.0"))?;
        return Ok((first + 1, first + 254));
    }
    ip(s).map(|a| (a, a))
}

/// `"192.168.1.0/24, 10.0.0.5-20"` to addresses, in order, each once.
pub fn parse(text: &str) -> AreaResult<Vec<Ipv4Addr>> {
    let text = text.replace(" - ", "-");
    let mut all = BTreeSet::new();
    for s in text.split([',', ';', '\n', ' ']).map(str::trim).filter(|s| !s.is_empty()) {
        let (a, b) = one(s)?;
        if (b - a) as usize >= MOST || all.len() + (b - a) as usize >= MOST {
            return Err(AreaError::bad_request(format!(
                "That is more than {MOST} addresses. Take a smaller range, for example one /24 at a time."
            )));
        }
        all.extend(a..=b);
    }
    if all.is_empty() {
        return Err(AreaError::bad_request("Type a range first, for example 192.168.1.0/24."));
    }
    Ok(all.into_iter().map(Ipv4Addr::from).collect())
}

/// Refuse public addresses; ask about networks this computer is not part of.
pub fn check(ips: &[Ipv4Addr], nics: &[Nic], outside_ok: bool) -> AreaResult<()> {
    if let Some(ip) = ips.iter().find(|ip| !is_private(**ip)) {
        return Err(AreaError::new(
            403,
            "public_address",
            format!("{ip} is on the public internet. Only private networks can be scanned."),
        ));
    }
    let own = |ip: Ipv4Addr| ip.is_loopback() || nics.iter().any(|n| in_net(ip, n.ip, n.prefix));
    if let Some(ip) = ips.iter().find(|ip| !own(**ip)).filter(|_| !outside_ok) {
        return Err(AreaError::new(
            409,
            "outside_network",
            format!("{ip} is not on a network this computer is connected to. Scan it all the same?"),
        )
        .with_detail(json!({ "address": ip.to_string(), "confirm": "allow_outside" })));
    }
    Ok(())
}

/// What a click on Scan covers on this network: all of it, or the 254 around this computer
/// when the network is larger than a /22.
pub fn usual(nic: &Nic) -> String {
    let prefix = if nic.prefix < 22 { 24 } else { nic.prefix };
    format!("{}/{prefix}", Ipv4Addr::from(u32::from(nic.ip) & mask(prefix)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nic(ip: &str, prefix: u8) -> Nic {
        Nic { ip: ip.parse().unwrap(), prefix, ..Default::default() }
    }

    #[test]
    fn reads_ranges() {
        assert_eq!(parse("192.168.1.0/24").unwrap().len(), 254);
        assert_eq!(parse("192.168.1.10-12, 192.168.1.11 192.168.2.*").unwrap().len(), 3 + 254);
        assert_eq!(parse("10.0.0.250 - 10.0.1.5").unwrap().len(), 12);
        assert_eq!(parse("10.0.0.4/31").unwrap().len(), 2);
        assert_eq!(parse("10.0.0.0/20").unwrap().len(), 4094);
        for bad in ["", "10.0.0.0/8", "10.0.0.9-3", "kitchen", "10.0.0.1/99", "0.0.0.0/0", "10.0.0.0/20 10.1.0.0/20"] {
            assert_eq!(parse(bad).unwrap_err().status, 400, "{bad}");
        }
    }

    #[test]
    fn public_is_refused_and_outside_asks() {
        let own = [nic("192.168.1.20", 24)];
        let go = |t: &str, ok| check(&parse(t).unwrap(), &own, ok).map_err(|e| e.code);
        assert_eq!(go("192.168.1.0/24", false), Ok(()));
        assert_eq!(go("192.168.2.1", false), Err("outside_network".into()));
        assert_eq!(go("192.168.2.1", true), Ok(()));
        for public in ["8.8.8.8", "192.168.1.1, 1.1.1.1", "172.32.0.1", "100.128.0.1", "192.0.2.1"] {
            assert_eq!(go(public, true), Err("public_address".into()), "{public}");
        }
    }

    #[test]
    fn a_large_network_is_not_scanned_whole() {
        assert_eq!(usual(&nic("10.1.2.3", 8)), "10.1.2.0/24");
        assert_eq!(usual(&nic("192.168.4.9", 22)), "192.168.4.0/22");
    }
}
