//! The macOS side of the seam. Each function reads the Mac's own state through one tool and one
//! parser in `parse` (or `wifi`): `arp -a`, `netstat -rn`, `scutil --dns`, `ipconfig getpacket`,
//! `system_profiler`, plus `gethostname(2)`. Grounded against real macOS 27 output. Nothing here
//! scans the network; it only asks the machine about itself.
use super::parse::{read_arp_a, read_netstat_macos, read_scutil_dns};
use super::{Neighbour, Nic, Route, run};
use crate::wifi::{Look, read_mac, read_mac_adapters, read_mac_off};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::Duration;

pub(crate) async fn neighbours() -> HashMap<Ipv4Addr, Neighbour> {
    read_arp_a(&run("arp", &["-a"], Duration::from_secs(10)).await.unwrap_or_default())
}

pub(crate) async fn routes() -> Vec<Route> {
    read_netstat_macos(&run("netstat", &["-rn"], Duration::from_secs(10)).await.unwrap_or_default())
}

/// macOS does not hand out whole subnets to this computer the way a Linux VPN/host does; the scan
/// skips its own addresses from the cards' own networks instead.
pub(crate) async fn own_nets() -> Vec<(Ipv4Addr, u8)> {
    vec![]
}

/// The primary resolver's name servers, on top of what the cards report.
pub(crate) async fn resolver_hints() -> Vec<String> {
    read_scutil_dns(&run("scutil", &["--dns"], Duration::from_secs(5)).await.unwrap_or_default())
}

pub(crate) fn host_name() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: gethostname writes at most buf.len() bytes into buf and reports failure as non-zero.
    let ok = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } == 0;
    if ok {
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        if let Ok(s) = std::str::from_utf8(&buf[..end]) {
            let s = s.trim().trim_end_matches(".local").trim();
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    std::env::var("HOSTNAME").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "this computer".into())
}

/// macOS has no streaming neighbour feed like `ip monitor`; the scan reads the table on a timer
/// instead, so the live "two devices on one address" view stays blank here for now.
pub(crate) async fn watch_neighbours(_tx: tokio::sync::mpsc::UnboundedSender<(Ipv4Addr, Neighbour)>) {}

/// macOS supports TCP_NOTSENT_LOWAT, but socket2 does not expose it here; left off (the speed test
/// still works, it just buffers a little more before the true rate shows).
pub(crate) fn short_queue(_s: &tokio::net::TcpStream) {}

/// Whom this computer has its own address from: `ipconfig getpacket` prints the whole DHCP reply.
pub(crate) async fn dhcp_lease(nic: &Nic) -> Option<crate::dhcp::Server> {
    let t = run("ipconfig", &["getpacket", &nic.system], Duration::from_secs(5)).await?;
    crate::dhcp::read_ipconfig(&t)
}

/// Send the DHCP question out one certain card. IP_BOUND_IF is the macOS answer to SO_BINDTODEVICE.
pub(crate) fn bind_dhcp_to_nic(s: &socket2::Socket, nic: &Nic) {
    use std::os::fd::AsRawFd;
    let Ok(name) = std::ffi::CString::new(nic.system.as_str()) else { return };
    // SAFETY: a valid C string; if_nametoindex returns 0 for an unknown name, which setsockopt then
    // rejects harmlessly. The index lives through the setsockopt call.
    unsafe {
        let idx: libc::c_uint = libc::if_nametoindex(name.as_ptr());
        if idx != 0 {
            libc::setsockopt(s.as_raw_fd(), libc::IPPROTO_IP, libc::IP_BOUND_IF, (&raw const idx).cast(), size_of_val(&idx) as libc::socklen_t);
        }
    }
}

/// IP_MULTICAST_ALL is Linux-only; on macOS a socket already hears only its own network's group.
pub(crate) fn limit_multicast_to_net(_s: &socket2::Socket) {}

// -------------------------------------------------------------------- Wi-Fi

pub(crate) async fn wifi_adapters() -> Vec<String> {
    let t = run("system_profiler", &["SPAirPortDataType", "-json"], Duration::from_secs(30)).await.unwrap_or_default();
    let a = read_mac_adapters(&t);
    if a.is_empty() { vec!["Wi-Fi".into()] } else { a }
}

pub(crate) async fn wifi_scan(_adapter: &str, _again: bool) -> Look {
    let t = run("system_profiler", &["SPAirPortDataType", "-json"], Duration::from_secs(30)).await.unwrap_or_default();
    let radios = read_mac(&t);
    let note = if read_mac_off(&t) {
        "Wi-Fi is switched off on this computer, so what is in the air here is not known."
    } else if radios.iter().any(|r| r.ssid.is_empty()) {
        "This Mac hides the names of networks from programs that may not see the location."
    } else {
        ""
    };
    Look { radios, exact: true, note }
}
