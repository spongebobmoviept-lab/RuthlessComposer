//! Who hands out addresses here? Two answers to that are a common fault: a second router that somebody plugged in.
//!
//! The straight way is to ask as a new device would, and every server makes an offer. The offers come to port 68,
//! which most systems only give to an administrator. So there is a second way that anybody may use: a device where
//! nothing listens on port 67 says so, and one that hands out addresses keeps quiet there.
use crate::engine::Engine;
use crate::sys::{self, Nic};
use crate::target;
use c4_ctx::{AreaError, AreaResult, Value, json};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Server {
    pub address: String,
    /// `offer`: it offered an address now. `lease`: this computer has its address from it. `listens`: something waits
    /// there for such questions, and that is nearly always such a server.
    pub how: &'static str,
    /// The address it would give.
    pub offers: String,
    pub mask: String,
    pub router: String,
    pub dns: Vec<String>,
    /// How long, in seconds.
    pub lease: Option<u32>,
    pub name: String,
    pub kind: String,
}

fn question(id: u32, mac: [u8; 6]) -> Vec<u8> {
    let mut b = vec![0u8; 240];
    (b[0], b[1], b[2]) = (1, 1, 6);
    b[4..8].copy_from_slice(&id.to_be_bytes());
    // Answer to everybody: this computer keeps the address that it has.
    b[10] = 0x80;
    b[28..34].copy_from_slice(&mac);
    b[236..240].copy_from_slice(&[99, 130, 83, 99]);
    b.extend([53, 1, 1, 55, 5, 1, 3, 6, 51, 54, 255]);
    b.resize(300, 0);
    b
}
fn read_offer(b: &[u8], id: u32, from: Ipv4Addr) -> Option<Server> {
    if b.len() < 241 || b[0] != 2 || b[4..8] != id.to_be_bytes() || b[236..240] != [99, 130, 83, 99] {
        return None;
    }
    let ips = |v: &[u8]| v.chunks_exact(4).map(|c| Ipv4Addr::new(c[0], c[1], c[2], c[3]).to_string()).collect::<Vec<_>>();
    let mut s = Server { address: from.to_string(), how: "offer", offers: ips(&b[16..20]).remove(0), ..Default::default() };
    let (mut rest, mut offer) = (&b[240..], false);
    while let [what, more @ ..] = rest {
        if *what == 0 {
            rest = more;
            continue;
        }
        let Some(v) = more.first().and_then(|n| more.get(1..1 + *n as usize)).filter(|_| *what != 255) else { break };
        match what {
            53 => offer = v == [2],
            1 => s.mask = ips(v).pop().unwrap_or_default(),
            3 => s.router = ips(v).into_iter().next().unwrap_or_default(),
            6 => s.dns = ips(v),
            51 => s.lease = v.try_into().ok().map(u32::from_be_bytes),
            54 => s.address = ips(v).into_iter().next().unwrap_or(s.address),
            _ => {}
        }
        rest = &more[1 + v.len()..];
    }
    offer.then_some(s)
}

/// Ask as a new device does, and collect the offers.
async fn ask(nic: &Nic, time: Duration) -> io::Result<Vec<Server>> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    s.set_broadcast(true)?;
    s.set_nonblocking(true)?;
    sys::bind_dhcp_to_nic(&s, nic);
    s.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 68).into())?;
    let s = UdpSocket::from_std(s.into())?;
    let mac = hex::decode(nic.mac.replace(':', "")).ok().and_then(|m| m.try_into().ok()).unwrap_or([2, 0, 0, 0, 0, 1]);
    let id: u32 = rand::random();
    s.send_to(&question(id, mac), (Ipv4Addr::BROADCAST, 67)).await?;
    let end = tokio::time::Instant::now() + time;
    let mut out: Vec<Server> = vec![];
    let mut b = [0u8; 2048];
    while let Ok(r) = tokio::time::timeout_at(end, s.recv_from(&mut b)).await {
        let Ok((n, std::net::SocketAddr::V4(from))) = r else { continue };
        if let Some(o) = read_offer(&b[..n], id, *from.ip()).filter(|o| !out.iter().any(|x| x.address == o.address)) {
            out.push(o);
        }
    }
    Ok(out)
}

/// What a device does with a message to a UDP port: says that nobody listens (`true`), or nothing.
async fn refuses(ip: Ipv4Addr, port: u16) -> bool {
    let go = async {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
        s.connect((ip, port)).await?;
        s.send(&[]).await?;
        s.recv(&mut [0u8; 64]).await
    };
    matches!(tokio::time::timeout(Duration::from_millis(900), go).await, Ok(Err(e)) if matches!(e.kind(), io::ErrorKind::ConnectionRefused | /* Windows says it this way */ io::ErrorKind::ConnectionReset))
}
/// Does something listen on port 67? `None`: this device never says when nobody listens.
async fn listens(ip: Ipv4Addr) -> Option<bool> {
    if refuses(ip, 67).await || refuses(ip, 67).await {
        return Some(false);
    }
    // A port that nobody uses: when it says so there, its silence before meant something.
    refuses(ip, 40_067).await.then_some(true)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read_nmcli(t: &str) -> Option<Server> {
    let all: BTreeMap<&str, &str> = t.lines().filter_map(|l| l.split_once(':')?.1.split_once(" = ")).map(|(k, v)| (k.trim(), v.trim())).collect();
    let get = |k: &str| all.get(k).map(|v| v.to_string()).unwrap_or_default();
    let first = |k: &str| get(k).split_whitespace().next().unwrap_or("").to_string();
    let s = Server { address: get("dhcp_server_identifier"), how: "lease", offers: get("ip_address"), mask: get("subnet_mask"), router: first("routers"), dns: get("domain_name_servers").split_whitespace().map(str::to_string).collect(), lease: get("dhcp_lease_time").parse().ok(), ..Default::default() };
    (!s.address.is_empty()).then_some(s)
}

/// macOS `ipconfig getpacket <iface>`: the whole DHCP reply this computer last got. Options read as
/// `name (type): value`; the address it was given is `yiaddr =` in the header; a list is `{a, b}`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn read_ipconfig(t: &str) -> Option<Server> {
    let mut opts: BTreeMap<&str, &str> = BTreeMap::new();
    let mut yiaddr = "";
    for l in t.lines() {
        let s = l.trim();
        if let Some(v) = s.strip_prefix("yiaddr = ") {
            yiaddr = v.trim();
        } else if let Some((k, v)) = s.split_once("): ") {
            if let Some((name, _ty)) = k.split_once(" (") {
                opts.insert(name.trim(), v.trim());
            }
        }
    }
    let braces = |v: &str| v.trim().trim_start_matches('{').trim_end_matches('}').split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect::<Vec<_>>();
    let address = (*opts.get("server_identifier")?).to_string();
    if address.is_empty() {
        return None;
    }
    let lease = opts.get("lease_time").and_then(|v| v.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| v.parse().ok()));
    Some(Server {
        address,
        how: "lease",
        offers: yiaddr.to_string(),
        mask: opts.get("subnet_mask").map(|v| (*v).to_string()).unwrap_or_default(),
        router: opts.get("router").map(|v| braces(v).into_iter().next().unwrap_or_default()).unwrap_or_default(),
        dns: opts.get("domain_name_server").map(|v| braces(v)).unwrap_or_default(),
        lease,
        ..Default::default()
    })
}

pub async fn check(e: &Arc<Engine>) -> AreaResult<Value> {
    // A real card before a VPN: what hands out addresses is on the cable.
    let mut nics = sys::nics();
    nics.sort_by_key(|n| (n.virtual_net, !n.default));
    let Some(nic) = nics.first() else { return Err(AreaError::conflict("This computer is not on a network. Plug in a cable or join a Wi-Fi network first.")) };
    let asked = ask(nic, Duration::from_secs(4)).await;
    let can_ask = asked.is_ok();
    let mut servers = asked.unwrap_or_default();
    let add = |servers: &mut Vec<Server>, s: Server| {
        if !servers.iter().any(|o| o.address == s.address) {
            servers.push(s);
        }
    };
    if let Some(s) = sys::dhcp_lease(nic).await {
        add(&mut servers, s);
    }
    // Everybody who is in the list on this network.
    let here: Vec<Ipv4Addr> = {
        let j = e.job.lock().unwrap();
        j.devices.iter().filter(|d| d.mark != "gone" && !d.is_me()).filter_map(|d| d.ip.parse().ok()).filter(|ip| target::in_net(*ip, nic.ip, nic.prefix)).collect()
    };
    let turns = Arc::new(tokio::sync::Semaphore::new(24));
    let mut all = tokio::task::JoinSet::new();
    for ip in here.iter().copied() {
        let turns = turns.clone();
        all.spawn(async move {
            let _turn = turns.acquire().await;
            (ip, listens(ip).await)
        });
    }
    let (mut silent, mut quiet) = (0, vec![]);
    while let Some(r) = all.join_next().await {
        match r {
            Ok((ip, Some(true))) => quiet.push(ip),
            Ok((_, None)) => silent += 1,
            _ => {}
        }
    }
    quiet.sort();
    for ip in quiet {
        // Many devices send such an answer once a second at most, and one can get lost: once more, alone and slowly.
        tokio::time::sleep(Duration::from_millis(1100)).await;
        if refuses(ip, 67).await {
            continue;
        }
        add(&mut servers, Server { address: ip.to_string(), how: "listens", ..Default::default() });
    }
    for s in &mut servers {
        (s.name, s.kind) = e.device(None, Some(&s.address)).map(|d| (d.label(), d.kind)).unwrap_or_default();
    }
    Ok(json!({ "servers": servers, "asked": can_ask, "looked": here.len(), "silent": silent, "network": target::usual(nic), "card": nic.name }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(id: u32) -> Vec<u8> {
        let mut b = question(id, [2, 0, 0, 0, 0, 1]);
        b.truncate(240);
        b[0] = 2;
        b[16..20].copy_from_slice(&[192, 0, 2, 77]);
        b.extend([53, 1, 2, 54, 4, 192, 0, 2, 1, 1, 4, 255, 255, 255, 0, 0, 3, 4, 192, 0, 2, 1, 6, 8, 192, 0, 2, 1, 192, 0, 2, 2, 51, 4, 0, 1, 81, 128, 255]);
        b
    }

    #[test]
    fn reads_an_offer() {
        let s = read_offer(&offer(7), 7, "192.0.2.9".parse().unwrap()).unwrap();
        assert_eq!((s.address.as_str(), s.offers.as_str(), s.router.as_str(), s.mask.as_str(), s.lease), ("192.0.2.1", "192.0.2.77", "192.0.2.1", "255.255.255.0", Some(86400)));
        assert_eq!(s.dns, ["192.0.2.1", "192.0.2.2"]);
        assert_eq!(read_offer(&offer(7), 8, Ipv4Addr::LOCALHOST), None, "the answer to somebody else");
        for n in 0..offer(7).len() {
            let _ = read_offer(&offer(7)[..n], 7, Ipv4Addr::LOCALHOST);
        }
    }

    #[test]
    fn reads_the_own_lease() {
        let s = read_nmcli("DHCP4.OPTION[1]:dhcp_lease_time = 86400\nDHCP4.OPTION[2]:dhcp_server_identifier = 192.0.2.1\nDHCP4.OPTION[3]:domain_name_servers = 192.0.2.1 192.0.2.2\nDHCP4.OPTION[4]:routers = 192.0.2.1\n").unwrap();
        assert_eq!((s.address.as_str(), s.dns.len(), s.how), ("192.0.2.1", 2, "lease"));
        assert_eq!(read_nmcli("GENERAL:x"), None);
    }

    #[test]
    fn reads_the_mac_lease() {
        let t = "op = BOOTREPLY\nhtype = 1\nyiaddr = 192.0.2.118\nchaddr = 02:00:00:00:00:01\noptions:\nOptions count is 8\ndhcp_message_type (uint8): ACK 0x5\nserver_identifier (ip): 192.0.2.1\nlease_time (uint32): 0x7080\nsubnet_mask (ip): 255.255.255.0\nrouter (ip_mult): {192.0.2.1}\ndomain_name_server (ip_mult): {192.0.2.1, 192.0.2.2}\ndomain_name (string): example-lan\nend (none): \n";
        let s = read_ipconfig(t).unwrap();
        assert_eq!((s.address.as_str(), s.offers.as_str(), s.router.as_str(), s.mask.as_str(), s.lease, s.how), ("192.0.2.1", "192.0.2.118", "192.0.2.1", "255.255.255.0", Some(28800), "lease"));
        assert_eq!(s.dns, ["192.0.2.1", "192.0.2.2"]);
        assert_eq!(read_ipconfig("op = BOOTREPLY\nyiaddr = 0.0.0.0\n"), None, "no server identifier, no lease");
    }

    #[tokio::test]
    async fn silence_only_counts_from_who_else_speaks() {
        // On this computer nobody listens there, and it says so.
        assert!(refuses(Ipv4Addr::LOCALHOST, 40_067).await);
        let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        assert!(!refuses(Ipv4Addr::LOCALHOST, s.local_addr().unwrap().port()).await);
    }
}
