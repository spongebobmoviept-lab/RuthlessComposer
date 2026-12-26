//! The pure parsers for what the operating system's network tools print. Nothing here runs a
//! command or is `#[cfg]`-gated: every parser is compiled on every platform, so the macOS and
//! Windows parsers are proven by `cargo test` on Linux too. The per-OS files (`linux`, `macos`,
//! `windows`) run the right command and hand its text to one of these.
use super::{Neighbour, Route};
use crate::vendor::tidy_mac;
use std::collections::HashMap;
use std::net::Ipv4Addr;

// ------------------------------------------------------------- neighbour (ARP) tables

/// Linux `ip -4 -o neigh show`, and one line of `ip -4 -o monitor neigh`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read_ip_neigh(t: &str) -> HashMap<Ipv4Addr, Neighbour> {
    t.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let mac = tidy_mac(w.get(w.iter().position(|x| *x == "lladdr")? + 1)?)?;
            let fresh = matches!(*w.last()?, "REACHABLE" | "PERMANENT");
            (*w.last()? != "FAILED").then_some((w.first()?.parse().ok()?, Neighbour { mac, fresh }))
        })
        .collect()
}

/// Linux `/proc/net/arp`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read_proc_arp(t: &str) -> HashMap<Ipv4Addr, Neighbour> {
    t.lines()
        .skip(1)
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let known = u8::from_str_radix(w.get(2)?.trim_start_matches("0x"), 16).ok()? & 2 != 0;
            let mac = tidy_mac(w.get(3)?)?;
            (known && mac != "00:00:00:00:00:00").then_some((w[0].parse().ok()?, Neighbour { mac, fresh: false }))
        })
        .collect()
}

/// `arp -a` of a Mac and of Windows.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn read_arp_a(t: &str) -> HashMap<Ipv4Addr, Neighbour> {
    t.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let ip = w.iter().find_map(|x| x.trim_matches(['(', ')']).parse::<Ipv4Addr>().ok())?;
            let mac = w.iter().find_map(|x| tidy_mac(x))?;
            (!ip.is_multicast() && mac != "FF:FF:FF:FF:FF:FF").then_some((ip, Neighbour { mac, fresh: true }))
        })
        .collect()
}

// ------------------------------------------------------------- routes

/// Linux `ip -4 route show table all`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read_ip_route(t: &str) -> Vec<Route> {
    let one = |l: &str| {
        let w: Vec<&str> = l.split_whitespace().collect();
        let (net, prefix) = w.first()?.split_once('/')?;
        let through = w.iter().position(|x| *x == "via").and_then(|i| w.get(i + 1)?.parse().ok());
        Some(Route { net: net.parse().ok()?, prefix: prefix.parse().ok().filter(|p| (1..31).contains(p))?, through }).filter(|_| !w.contains(&"linkdown"))
    };
    t.lines().filter_map(one).collect()
}

/// macOS `netstat -rn` (Internet section). A real network always carries a prefix (`10.5/24`); a
/// full address with no prefix is a host route — the ARP cache (`UHLWIir`), cloned and static
/// (`UGHS`) host entries — and is never a network. Taking slash-lines only is what keeps a host
/// route via a gateway whose first octet is >= 128 (e.g. 192.168.1.1) from being read as a phantom
/// /2 network, which is what the Windows no-prefix (netmask) branch would do to it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn read_netstat_macos(t: &str) -> Vec<Route> {
    let one = |l: &str| {
        let w: Vec<&str> = l.split_whitespace().collect();
        let (net, p) = w.first()?.split_once('/')?;
        let full = net.split('.').chain(["0", "0", "0"]).take(4).collect::<Vec<_>>().join(".");
        let prefix: u8 = p.parse().ok()?;
        let through = w.iter().skip(1).filter(|x| !x.starts_with("255.")).find_map(|x| x.parse().ok());
        (1..31).contains(&prefix).then_some(Route { net: full.parse().ok()?, prefix, through })
    };
    t.lines().filter_map(one).collect()
}

/// Windows `route print -4`. Only the "Active Routes" rows are read; the "Interface List" (ifIndex
/// to a MAC in space-separated hex pairs and a description) and the "Persistent Routes" section are
/// not routes and are skipped because their first two columns do not both parse as addresses. The
/// columns are Network / Netmask / Gateway / Interface / Metric; the gateway is the literal
/// `On-link` for a directly-connected route (no next hop) or an address. Returns the specific
/// networks (prefix 1..30, like the Linux and macOS readers: the default and host routes are
/// dropped) and, separately, the default gateway taken from the `0.0.0.0 0.0.0.0` row.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn read_route_print(t: &str) -> (Vec<Route>, Option<Ipv4Addr>) {
    let (mut routes, mut default) = (vec![], None);
    for l in t.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        let (Some(net), Some(mask)) = (w.first().and_then(|x| x.parse::<Ipv4Addr>().ok()), w.get(1).and_then(|x| x.parse::<Ipv4Addr>().ok())) else {
            continue;
        };
        let through = match w.get(2).copied() {
            Some("On-link") | None => None,
            Some(g) => g.parse().ok(),
        };
        if net.is_unspecified() && mask.is_unspecified() {
            default = default.or(through);
            continue;
        }
        let prefix = u32::from(mask).leading_ones() as u8;
        if (1..31).contains(&prefix) {
            routes.push(Route { net, prefix, through });
        }
    }
    (routes, default)
}

/// Linux `ip -4 route show table local`: whole networks this computer holds for itself.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read_local(t: &str) -> Vec<(Ipv4Addr, u8)> {
    t.lines().filter_map(|l| l.trim().strip_prefix("local ")?.split_whitespace().next()?.split_once('/')).filter_map(|(a, p)| Some((a.parse().ok()?, p.parse().ok()?))).collect()
}

// ------------------------------------------------------------- name servers

/// Linux `/run/systemd/resolve/resolv.conf` (`nameserver` lines).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn read_resolv(t: &str) -> Vec<String> {
    t.lines().filter_map(|l| l.trim().strip_prefix("nameserver")).map(|s| s.trim().to_string()).collect()
}

/// macOS `scutil --dns`: the name servers of the primary resolver (resolver #1). The mdns resolvers
/// (#2..) carry none, and the output repeats resolver #1 in a "scoped queries" section, so only the
/// first resolver #1 block is read.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn read_scutil_dns(t: &str) -> Vec<String> {
    let mut out = vec![];
    let (mut in_primary, mut done) = (false, false);
    for l in t.lines() {
        let s = l.trim();
        if let Some(rest) = s.strip_prefix("resolver #") {
            in_primary = !done && rest.trim() == "1";
            done |= in_primary;
        } else if in_primary {
            if let Some((_, v)) = s.strip_prefix("nameserver").and_then(|x| x.split_once(':')) {
                let v = v.trim();
                if !v.is_empty() {
                    out.push(v.to_string());
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------- Windows ipconfig / netsh

/// One adapter block of Windows `ipconfig /all`. The networks themselves come from `netdev`; this
/// carries the extra facts `ipconfig` prints that the engine wants (the name servers and the DHCP
/// lease) plus the adapter's own identity (name, description, MAC, whether it is the Control4 VPN's
/// TAP card), which are proven here and ready if a real Windows run shows `netdev` missing any of
/// them. Not every field is consumed in the product yet, hence the blanket `allow`.
#[allow(dead_code)]
#[derive(Debug, Default)]
pub(crate) struct WinAdapter {
    /// "Ethernet", "Wireless LAN", "Tunnel".
    pub kind: String,
    /// The system's own name for it: "Ethernet", "Wi-Fi", "Ethernet 4".
    pub name: String,
    pub description: String,
    pub mac: String,
    pub dhcp_enabled: bool,
    /// A disconnected adapter prints "Media State . . . : Media disconnected" and carries no
    /// addresses; it is kept in the list but marked not connected.
    pub connected: bool,
    pub ipv4: Vec<Ipv4Addr>,
    pub mask: String,
    pub gateway: Option<Ipv4Addr>,
    pub dhcp_server: Option<Ipv4Addr>,
    pub dns: Vec<String>,
    /// The Control4 OS reaches a system through a VPN whose card has exactly this description.
    pub is_tap: bool,
}

/// Windows `ipconfig /all`: blank-line-separated blocks. An adapter block's header is not indented
/// and reads "<Type> adapter <Name>:"; its body lines are "<Label> . . . : <value>". An "IPv4
/// Address" can appear more than once and carries a "(Preferred)"/"(Tentative)"/"(Duplicate)"
/// suffix, which is stripped. "DNS Servers" and "Default Gateway" values can spill onto unlabelled,
/// indented continuation lines, which are gathered. A disconnected adapter is tolerated (no
/// addresses). Keyed on the English labels; a localised Windows would need its own words here.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn read_ipconfig_all(t: &str) -> Vec<WinAdapter> {
    #[derive(Clone, Copy, PartialEq)]
    enum Cont {
        None,
        Dns,
        Gateway,
    }
    let mut out: Vec<WinAdapter> = vec![];
    let mut cont = Cont::None;
    for raw in t.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty() {
            cont = Cont::None;
            continue;
        }
        // A header line is flush-left; a body line is indented.
        if !raw.starts_with(char::is_whitespace) {
            cont = Cont::None;
            if let Some((kind, rest)) = line.split_once(" adapter ") {
                if let Some(name) = rest.strip_suffix(':') {
                    out.push(WinAdapter { kind: kind.trim().into(), name: name.trim().into(), connected: true, ..Default::default() });
                }
            }
            continue;
        }
        let Some(cur) = out.last_mut() else { continue };
        if let Some((label, value)) = line.split_once(" : ") {
            let key = label.trim().trim_end_matches(|c: char| c == '.' || c == ' ');
            let value = value.trim();
            cont = Cont::None;
            match key {
                "Description" => {
                    cur.description = value.into();
                    cur.is_tap = value == "TAP-Windows Adapter V9";
                }
                "Physical Address" => cur.mac = tidy_mac(value).unwrap_or_default(),
                "DHCP Enabled" => cur.dhcp_enabled = value.eq_ignore_ascii_case("yes"),
                "Media State" => cur.connected = !value.contains("disconnected"),
                "IPv4 Address" => {
                    if let Ok(ip) = value.split('(').next().unwrap_or("").trim().parse() {
                        cur.ipv4.push(ip);
                    }
                }
                "Subnet Mask" if cur.mask.is_empty() => cur.mask = value.into(),
                "Default Gateway" => {
                    if let Ok(ip) = value.parse() {
                        cur.gateway = cur.gateway.or(Some(ip));
                    }
                    cont = Cont::Gateway;
                }
                "DHCP Server" => cur.dhcp_server = value.parse().ok(),
                "DNS Servers" => {
                    if !value.is_empty() {
                        cur.dns.push(value.into());
                    }
                    cont = Cont::Dns;
                }
                _ => {}
            }
        } else {
            // An unlabelled continuation line under "DNS Servers" or "Default Gateway".
            let value = line.trim();
            match cont {
                Cont::Dns if !value.is_empty() => cur.dns.push(value.into()),
                Cont::Gateway => {
                    if let Ok(ip) = value.parse() {
                        cur.gateway = cur.gateway.or(Some(ip));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Build this computer's own DHCP lease out of `ipconfig /all`, for the adapter that holds `ip`.
/// `None` when that adapter is statically configured (no DHCP server line). The lease time is not
/// read: `ipconfig` prints it as a wall-clock date, not a count of seconds.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn ipconfig_lease(t: &str, ip: Ipv4Addr) -> Option<crate::dhcp::Server> {
    let a = read_ipconfig_all(t).into_iter().find(|a| a.ipv4.contains(&ip))?;
    let server = a.dhcp_server?;
    Some(crate::dhcp::Server {
        address: server.to_string(),
        how: "lease",
        offers: ip.to_string(),
        mask: a.mask,
        router: a.gateway.map(|g| g.to_string()).unwrap_or_default(),
        dns: a.dns.into_iter().filter(|d| d.parse::<Ipv4Addr>().is_ok()).collect(),
        lease: None,
        ..Default::default()
    })
}

/// Windows `netsh wlan show interfaces`: the Wi-Fi radios, one per "Name :" line. A disconnected
/// radio still prints its Name, so it is listed. Keyed on the English label (netsh is localised).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn read_netsh_interfaces(t: &str) -> Vec<String> {
    t.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(" : ")?;
            (k.trim() == "Name").then(|| v.trim().to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn reads_neighbour_tables() {
        let t = read_ip_neigh("10.77.0.10 dev eth0 lladdr 00:0f:ff:01:02:03 REACHABLE \n10.77.0.11 dev eth0  FAILED \n10.77.0.12 dev eth0 lladdr 00:0f:ff:01:02:04 router STALE \n");
        assert_eq!(t.len(), 2);
        assert!(t[&ip("10.77.0.10")].fresh && !t[&ip("10.77.0.12")].fresh);
        assert!(read_ip_neigh("Deleted 10.77.0.10 dev eth0 lladdr 00:0f:ff:01:02:03 STALE").is_empty(), "a line of the monitor about something that went");
        let t = read_proc_arp("IP address       HW type     Flags       HW address            Mask     Device\n10.77.0.10       0x1         0x2         00:0f:ff:01:02:03     *        eth0\n10.77.0.11       0x1         0x0         00:00:00:00:00:00     *        eth0\n");
        assert_eq!(t.len(), 1);
        // macOS / Windows `arp -a`: short hex, multicast and broadcast dropped.
        let t = read_arp_a("Interface: 10.77.0.1 --- 0x5\n  Internet Address      Physical Address      Type\n  10.77.0.10            00-0f-ff-01-02-03     dynamic\n  224.0.0.22            01-00-5e-00-00-16     static\n? (10.77.0.12) at 0:f:ff:1:2:4 on en0 ifscope [ethernet]\n? (10.77.0.13) at (incomplete) on en0\n? (10.77.0.255) at ff:ff:ff:ff:ff:ff on en0 ifscope [ethernet]\n");
        assert_eq!(t.len(), 2);
        assert_eq!(t[&ip("10.77.0.12")].mac, "00:0F:FF:01:02:04");
    }

    #[test]
    fn reads_routes() {
        let r = read_ip_route("default via 192.0.2.1 dev eth0 proto dhcp metric 100 \n10.88.0.0/24 via 192.0.2.7 dev eth0 \n192.0.2.0/24 dev eth0 proto kernel scope link src 192.0.2.50 \n172.18.0.0/16 dev br-1 proto kernel scope link src 172.18.0.1 linkdown \n100.64.0.9 dev vpn0 table 52 \nbroadcast 192.0.2.255 dev eth0 table local\n");
        assert_eq!(r, [Route { net: ip("10.88.0.0"), prefix: 24, through: Some(ip("192.0.2.7")) }, Route { net: ip("192.0.2.0"), prefix: 24, through: None }]);
        assert_eq!(read_local("local 192.0.2.50 dev eth0 proto kernel\nlocal 10.66.0.0/16 dev tap0 proto static\nbroadcast 192.0.2.255 dev eth0\n"), [(ip("10.66.0.0"), 16)]);
    }

    #[test]
    fn macos_netstat_takes_networks_and_never_host_routes() {
        // A home-style router at 192.168.1.1 (first octet 192 >= 128): its UGHS host routes used to
        // become phantom /2 networks through the old Windows no-prefix (netmask) branch.
        let r = read_netstat_macos(
            "default            192.168.1.1        UGScg                 en0\n\
             192.168.1/24       link#7             UCS                   en0      !\n\
             192.168.1.1/32     link#7             UCS                   en0      !\n\
             192.168.1.1        0:9:f:9:1:12       UHLWIir               en0   1134\n\
             192.168.1.255      ff:ff:ff:ff:ff:ff  UHLWbI                en0      !\n\
             203.0.113.5        192.168.1.1        UGHS                  en0\n\
             198.51.100.9       192.168.1.1        UGHS                  en0\n\
             10.9.0.0/24        192.168.1.1        UGSc                  en0\n\
             127                127.0.0.1          UCS                   lo0\n\
             169.254            link#7             UCS                   en0      !\n",
        );
        assert_eq!(
            r,
            [Route { net: ip("192.168.1.0"), prefix: 24, through: None }, Route { net: ip("10.9.0.0"), prefix: 24, through: Some(ip("192.168.1.1")) }],
            "only the two slashed networks; host routes and classful abbreviations dropped, no phantom /2"
        );
    }

    #[test]
    fn macos_scutil_dns_takes_the_primary_resolver_once() {
        let t = "DNS configuration\n\nresolver #1\n  search domain[0] : example-lan\n  nameserver[0] : 192.0.2.53\n  nameserver[1] : 198.51.100.53\n  if_index : 7 (en0)\n  flags    : Request A records\n  reach    : 0x00000002 (Reachable)\n\nresolver #2\n  domain   : local\n  options  : mdns\n  timeout  : 5\n\nDNS configuration (for scoped queries)\n\nresolver #1\n  search domain[0] : example-lan\n  nameserver[0] : 192.0.2.53\n  nameserver[1] : 198.51.100.53\n  if_index : 7 (en0)\n";
        assert_eq!(read_scutil_dns(t), ["192.0.2.53", "198.51.100.53"], "resolver #1 only, once, no mdns resolvers");
        assert_eq!(read_resolv("# x\nnameserver 192.0.2.1\nsearch lan\n"), ["192.0.2.1"]);
    }

    // ----------------------------------------------------------------- Windows
    // Sanitised to RFC5737 doc addresses and DE-AD-BE-EF.. MACs; the structure/labels/spacing are
    // byte-faithful to real Windows. These prove the Windows parsers here on Linux.

    #[test]
    fn reads_windows_arp() {
        // `arp -a`: per-adapter "Interface:" header, three columns, dash-form MACs. Multicast and
        // broadcast rows are dropped (shared read_arp_a, also used by macOS).
        let w = read_arp_a("Interface: 203.0.113.10 --- 0x16\n  Internet Address      Physical Address      Type\n  203.0.113.12          DE-AD-BE-EF-00-08     dynamic\n  224.0.0.22            DE-AD-BE-EF-00-00     static\n");
        assert_eq!(w.len(), 1, "the multicast 224.0.0.22 row is dropped");
        assert_eq!(w[&ip("203.0.113.12")].mac, "DE:AD:BE:EF:00:08");
    }

    #[test]
    fn reads_route_print_windows() {
        let t = concat!(
            "Interface List\n",
            " 16...00 e0 4c 57 34 20 ......Realtek USB GbE Family Controller #2\n",
            " 22...c8 7f 54 cf f9 f8 ......Intel(R) Ethernet Controller I225-V\n",
            "  1...........................Software Loopback Interface 1\n",
            "IPv4 Route Table\n",
            "Active Routes:\n",
            "Network Destination        Netmask          Gateway       Interface  Metric\n",
            "          0.0.0.0          0.0.0.0       203.0.113.12     203.0.113.10    276\n",
            "     203.0.113.0    255.255.255.0         On-link      203.0.113.10    276\n",
            "     203.0.113.10  255.255.255.255         On-link      203.0.113.10    276\n",
            "      198.51.100.0    255.255.255.0      203.0.113.12     203.0.113.10     21\n",
            "Persistent Routes:\n",
            "  None\n",
        );
        let (routes, default) = read_route_print(t);
        assert_eq!(
            routes,
            [Route { net: ip("203.0.113.0"), prefix: 24, through: None }, Route { net: ip("198.51.100.0"), prefix: 24, through: Some(ip("203.0.113.12")) }],
            "On-link -> no next hop; interface-list, header, host (/32), default and persistent lines ignored"
        );
        assert_eq!(default, Some(ip("203.0.113.12")), "default gateway from the 0.0.0.0 0.0.0.0 row");
    }

    const IPCONFIG_ALL: &str = concat!(
        "Windows IP Configuration\n",
        "   Host Name . . . . . . . . . . . . : DESKTOP-EXAMPLE\n",
        "   Node Type . . . . . . . . . . . . : Hybrid\n",
        "\n",
        "Ethernet adapter Ethernet 4:\n",
        "   Media State . . . . . . . . . . . : Media disconnected\n",
        "   Description . . . . . . . . . . . : Realtek USB GbE Family Controller #2\n",
        "   Physical Address. . . . . . . . . : DE-AD-BE-EF-00-01\n",
        "   DHCP Enabled. . . . . . . . . . . : Yes\n",
        "\n",
        "Ethernet adapter Ethernet:\n",
        "   Description . . . . . . . . . . . : Intel(R) Ethernet Controller I225-V\n",
        "   Physical Address. . . . . . . . . : DE-AD-BE-EF-00-02\n",
        "   DHCP Enabled. . . . . . . . . . . : No\n",
        "   IPv4 Address. . . . . . . . . . . : 203.0.113.10(Preferred)\n",
        "   Subnet Mask . . . . . . . . . . . : 255.255.255.0\n",
        "   IPv4 Address. . . . . . . . . . . : 203.0.113.11(Preferred)\n",
        "   Subnet Mask . . . . . . . . . . . : 255.255.255.0\n",
        "   Default Gateway . . . . . . . . . : 203.0.113.12\n",
        "   DNS Servers . . . . . . . . . . . : 1.1.1.1\n",
        "   NetBIOS over Tcpip. . . . . . . . : Enabled\n",
        "\n",
        "Wireless LAN adapter Wi-Fi:\n",
        "   Media State . . . . . . . . . . . : Media disconnected\n",
        "   Description . . . . . . . . . . . : RZ608 Wi-Fi 6E 80MHz\n",
        "   Physical Address. . . . . . . . . : DE-AD-BE-EF-00-03\n",
        "   DHCP Enabled. . . . . . . . . . . : Yes\n",
    );

    #[test]
    fn reads_ipconfig_all() {
        let a = read_ipconfig_all(IPCONFIG_ALL);
        assert_eq!(a.len(), 3, "three adapters; the Windows IP Configuration section is not one");

        // Disconnected Ethernet: kept, marked not connected, no addresses, dash MAC tidied.
        assert_eq!((a[0].name.as_str(), a[0].kind.as_str(), a[0].connected, a[0].dhcp_enabled), ("Ethernet 4", "Ethernet", false, true));
        assert_eq!(a[0].description, "Realtek USB GbE Family Controller #2");
        assert_eq!(a[0].mac, "DE:AD:BE:EF:00:01");
        assert!(a[0].ipv4.is_empty());

        // Connected, static Ethernet with TWO IPv4 addresses, each "(Preferred)" stripped.
        let e = &a[1];
        assert_eq!((e.name.as_str(), e.kind.as_str(), e.connected, e.dhcp_enabled), ("Ethernet", "Ethernet", true, false));
        assert_eq!(e.description, "Intel(R) Ethernet Controller I225-V");
        assert_eq!(e.ipv4, [ip("203.0.113.10"), ip("203.0.113.11")]);
        assert_eq!(e.mask, "255.255.255.0");
        assert_eq!(e.gateway, Some(ip("203.0.113.12")));
        assert_eq!(e.dns, ["1.1.1.1"]);
        assert_eq!(e.dhcp_server, None, "static -> no DHCP server, so no lease");

        assert_eq!((a[2].name.as_str(), a[2].kind.as_str(), a[2].connected), ("Wi-Fi", "Wireless LAN", false));

        // TAP adapter detected by its description.
        let tap = read_ipconfig_all("Ethernet adapter OpenVPN:\n   Description . . . . . . . . . . . : TAP-Windows Adapter V9\n   Physical Address. . . . . . . . . : DE-AD-BE-EF-00-09\n");
        assert!(tap[0].is_tap);
        assert!(!a[1].is_tap);
    }

    #[test]
    fn reads_windows_dhcp_lease() {
        let dh = concat!(
            "Wireless LAN adapter Wi-Fi:\n",
            "   Description . . . . . . . . . . . : RZ608 Wi-Fi 6E 80MHz\n",
            "   DHCP Enabled. . . . . . . . . . . : Yes\n",
            "   IPv4 Address. . . . . . . . . . . : 203.0.113.50(Preferred)\n",
            "   Subnet Mask . . . . . . . . . . . : 255.255.255.0\n",
            "   Default Gateway . . . . . . . . . : 203.0.113.1\n",
            "   DHCP Server . . . . . . . . . . . : 203.0.113.1\n",
            "   DNS Servers . . . . . . . . . . . : 203.0.113.1\n",
            "                                       1.1.1.1\n",
        );
        let s = ipconfig_lease(dh, ip("203.0.113.50")).unwrap();
        assert_eq!((s.address.as_str(), s.offers.as_str(), s.mask.as_str(), s.router.as_str(), s.how), ("203.0.113.1", "203.0.113.50", "255.255.255.0", "203.0.113.1", "lease"));
        assert_eq!(s.dns, ["203.0.113.1", "1.1.1.1"], "the second DNS server on an unlabelled continuation line");
        assert_eq!(ipconfig_lease(dh, ip("203.0.113.99")), None, "no adapter holds that address");
        assert_eq!(ipconfig_lease(IPCONFIG_ALL, ip("203.0.113.10")), None, "statically configured adapter: no lease");
    }

    #[test]
    fn reads_netsh_wlan_interfaces() {
        let a = read_netsh_interfaces("There is 1 interface on the system:\n    Name                   : Wi-Fi\n    Description            : RZ608 Wi-Fi 6E 80MHz\n    State                  : disconnected\n    Radio status           : Hardware On\n");
        assert_eq!(a, ["Wi-Fi"], "listed even though the radio is disconnected");
        assert!(read_netsh_interfaces("There are 0 interfaces on the system.\n").is_empty());
    }

    #[test]
    fn reads_netsh_wlan_scan() {
        // Real `netsh wlan show networks mode=bssid` shape: colon-form MACs (ipconfig uses dashes),
        // and an optional nested "Colocated APs" block that must be skipped cleanly. Parsed by the
        // shared wifi::read_netsh, which tolerates missing fields and any locale.
        let t = concat!(
            "Interface name : Wi-Fi\n",
            "There are 1 networks currently visible.\n",
            "\n",
            "SSID 1 : EXAMPLE-NETWORK\n",
            "    Network type            : Infrastructure\n",
            "    Authentication          : WPA3-Personal\n",
            "    Encryption              : CCMP\n",
            "    BSSID 1                 : de:ad:be:ef:00:10\n",
            "         Signal             : 92%\n",
            "         Radio type         : 802.11be\n",
            "         Band               : 6 GHz\n",
            "         Channel            : 37\n",
            "         Colocated APs:    : 2\n",
            "            BSSID: de:ad:be:ef:00:11,  Band: 5 GHz,  Channel: 44\n",
            "            BSSID: de:ad:be:ef:00:12,  Band: 2.4 GHz,  Channel: 6\n",
            "    BSSID 2                 : de:ad:be:ef:00:20\n",
            "         Signal             : 78%\n",
            "         Radio type         : 802.11ax\n",
            "         Band               : 5 GHz\n",
            "         Channel            : 149\n",
            "    BSSID 3                 : de:ad:be:ef:00:30\n",
            "         Signal             : 60%\n",
            "         Radio type         : 802.11ac\n",
            "         Band               : 5 GHz\n",
            "         Channel            : 36\n",
            "    BSSID 4                 : de:ad:be:ef:00:40\n",
            "         Signal             : 45%\n",
            "         Radio type         : 802.11n\n",
            "         Band               : 2.4 GHz\n",
            "         Channel            : 11\n",
        );
        let (name, r) = crate::wifi::read_netsh(t);
        assert_eq!(name.as_deref(), Some("Wi-Fi"));
        assert_eq!(r.len(), 4, "4 BSSIDs; the two colocated-AP rows are skipped, not counted as radios");
        assert!(r.iter().all(|x| x.ssid == "EXAMPLE-NETWORK"), "SSID carried to every BSSID");
        assert!(r.iter().all(|x| x.security == "WPA3"), "WPA3-Personal -> WPA3");
        assert_eq!((r[0].band, r[0].channel, r[0].dbm, r[0].standard.as_str()), ("6", 37, -54, "Wi-Fi 7"));
        assert_eq!((r[1].band, r[1].channel, r[1].dbm), ("5", 149, -61));
        assert_eq!((r[2].band, r[2].channel, r[2].standard.as_str()), ("5", 36, "Wi-Fi 5"));
        assert_eq!((r[3].band, r[3].channel, r[3].dbm), ("2.4", 11, -78));
    }
}
