//! The Windows side of the seam. Each function reads the PC's own state through one built-in tool
//! and a pure parser in `parse` (or `wifi`): `arp -a`, `route print -4`, `ipconfig /all` and
//! `netsh`. The networks themselves come from `netdev` in `mod.rs`, the same as on every platform.
//! A few knobs have no Windows equivalent (a live neighbour feed, the not-sent low-water mark,
//! binding the DHCP probe to one card, limiting multicast to one network): those are deliberate
//! no-ops, explained below, exactly as the macOS file leaves its own unsupported knobs.
use super::parse::{ipconfig_lease, read_arp_a, read_ipconfig_all, read_netsh_interfaces, read_route_print};
use super::{Neighbour, Nic, Route, run};
use crate::wifi::{Look, read_netsh};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::Duration;

pub(crate) async fn neighbours() -> HashMap<Ipv4Addr, Neighbour> {
    read_arp_a(&run("arp", &["-a"], Duration::from_secs(10)).await.unwrap_or_default())
}

pub(crate) async fn routes() -> Vec<Route> {
    read_route_print(&run("route", &["print", "-4"], Duration::from_secs(10)).await.unwrap_or_default()).0
}

/// Windows does not hand this computer whole subnets the way a Linux VPN/host does; the scan skips
/// its own addresses from the cards' own networks instead (the same as macOS).
pub(crate) async fn own_nets() -> Vec<(Ipv4Addr, u8)> {
    vec![]
}

/// The name servers `ipconfig /all` lists for every connected card (not the Control4 VPN's TAP
/// card), on top of what the cards report through `netdev`. `sort_servers` de-duplicates and
/// classifies them, so repeats with `netdev` are harmless.
pub(crate) async fn resolver_hints() -> Vec<String> {
    let t = run("ipconfig", &["/all"], Duration::from_secs(6)).await.unwrap_or_default();
    let mut out: Vec<String> = vec![];
    for a in read_ipconfig_all(&t) {
        if !a.connected || a.is_tap {
            continue;
        }
        for d in a.dns {
            if !out.contains(&d) {
                out.push(d);
            }
        }
    }
    out
}

/// COMPUTERNAME is set for every Windows process, and is the name a person knows the PC by.
pub(crate) fn host_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "this computer".into())
}

/// Windows has no streaming neighbour feed like Linux `ip monitor`; the scan reads the table on a
/// timer instead, so the live "two devices on one address" view stays blank here (as on macOS).
pub(crate) async fn watch_neighbours(_tx: tokio::sync::mpsc::UnboundedSender<(Ipv4Addr, Neighbour)>) {}

/// Windows has no TCP_NOTSENT_LOWAT; left off (the speed test still works, it just buffers a little
/// more before the true rate shows), the same as macOS.
pub(crate) fn short_queue(_s: &tokio::net::TcpStream) {}

/// Whom this computer has its own address from: `ipconfig /all` prints the DHCP server, mask,
/// gateway and name servers of the card that holds `nic.ip`. `None` when that card is statically
/// configured (no DHCP server line).
pub(crate) async fn dhcp_lease(nic: &Nic) -> Option<crate::dhcp::Server> {
    let t = run("ipconfig", &["/all"], Duration::from_secs(6)).await?;
    ipconfig_lease(&t, nic.ip)
}

/// SO_BINDTODEVICE / IP_BOUND_IF has no plain Windows equivalent that `socket2` exposes (IP_UNICAST_IF
/// would need a raw WinSock setsockopt). The DHCP probe binds port 68, which needs an administrator
/// on every OS anyway; the anybody-can-use fallback (the listen probes) does not need this. No-op.
pub(crate) fn bind_dhcp_to_nic(_s: &socket2::Socket, _nic: &Nic) {}

/// IP_MULTICAST_ALL is Linux-only; on Windows a socket already hears only its own network's group
/// (as on macOS). No-op.
pub(crate) fn limit_multicast_to_net(_s: &socket2::Socket) {}

// -------------------------------------------------------------------- Wi-Fi

pub(crate) async fn wifi_adapters() -> Vec<String> {
    read_netsh_interfaces(&run("netsh", &["wlan", "show", "interfaces"], Duration::from_secs(6)).await.unwrap_or_default())
}

pub(crate) async fn wifi_scan(_adapter: &str, _again: bool) -> Look {
    let t = run("netsh", &["wlan", "show", "networks", "mode=bssid"], Duration::from_secs(15)).await;
    let radios = read_netsh(t.as_deref().unwrap_or("")).1;
    let note = if t.is_none() { "Windows did not give the list of networks. It does that when location is switched off for programs." } else { "" };
    Look { radios, exact: false, note }
}
