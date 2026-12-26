//! The seam between the network engine and the operating system: the one place that lists the
//! cards, reads the neighbour (ARP) table, the routes, the name servers, the Wi-Fi and the DHCP
//! lease, and runs a helper program. Everything the engine needs from the OS goes through here, so
//! the rest of the crate is shared and knows nothing about `ip`, `arp`, `netstat` or `netsh`.
//!
//! Shape:
//! * [`parse`] — the pure text parsers, compiled and tested on every platform.
//! * `linux` / `macos` / `windows` — one file each, chosen by `#[cfg]`, that runs the right command
//!   and hands its text to a parser. A new platform is a new file; nothing above the seam changes.
//!
//! Two OS-touching things live well outside this module and stay there: [`crate::icmp`] (ping and
//! trace, already one unprivileged socket on every Unix and the IP Helper API on Windows) and
//! [`crate::arp`]'s active prober (a Linux-only raw socket; elsewhere the neighbour table answers).
use crate::vendor::mac_text;
use serde::Serialize;
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::process::Stdio;
use std::time::Duration;

mod parse;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;

/// One network this computer is on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Nic {
    /// `enp2s0`, `Ethernet`.
    pub name: String,
    /// What the system calls it.
    #[serde(skip)]
    pub system: String,
    /// What a person calls it: "Wired", "Wi-Fi", "Virtual".
    pub label: String,
    pub mac: String,
    pub ip: Ipv4Addr,
    pub prefix: u8,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<String>,
    /// The way to the internet.
    pub default: bool,
    /// Made by a program (a VPN, a virtual machine), not a socket or an antenna.
    pub virtual_net: bool,
    /// Megabits a second, when the system says so.
    pub speed: Option<u64>,
}
impl Default for Nic {
    fn default() -> Self {
        Nic {
            name: String::new(),
            system: String::new(),
            label: String::new(),
            mac: String::new(),
            ip: Ipv4Addr::UNSPECIFIED,
            prefix: 24,
            gateway: None,
            dns: vec![],
            default: false,
            virtual_net: false,
            speed: None,
        }
    }
}

/// The networks this computer is on, the one to the internet first. `netdev` reads them the same
/// way on every platform; the grounded data on macOS 27 is en0 only (the many pseudo-interfaces
/// carry no IPv4, so the `for net in &i.ipv4` loop skips them).
pub fn nics() -> Vec<Nic> {
    use netdev::interface::types::InterfaceType as T;
    let mut out = vec![];
    for i in netdev::get_interfaces() {
        if i.is_loopback() || !i.is_up() {
            continue;
        }
        let label = match i.if_type {
            T::Wireless80211 => "Wi-Fi",
            T::Ethernet | T::GigabitEthernet | T::FastEthernetT | T::Ethernet3Megabit => "Wired",
            _ => "Virtual",
        };
        let virtual_net = !i.is_physical() || label == "Virtual";
        for net in &i.ipv4 {
            // A single address with no neighbours: nothing to look for there.
            if net.prefix_len() >= 31 {
                continue;
            }
            out.push(Nic {
                name: i.friendly_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| i.name.clone()),
                system: i.name.clone(),
                label: if virtual_net { "Virtual" } else { label }.into(),
                mac: i.mac_addr.map(|m| mac_text(&m.octets())).unwrap_or_default(),
                ip: net.addr(),
                prefix: net.prefix_len(),
                gateway: i.gateway.as_ref().and_then(|g| g.ipv4.first().copied()),
                dns: i.dns_servers.iter().map(ToString::to_string).collect(),
                default: i.default,
                virtual_net,
                speed: i.receive_speed.map(|s| s / 1_000_000).filter(|s| *s > 0),
            });
        }
    }
    out.sort_by_key(|n| (!n.default, n.virtual_net, n.name.clone()));
    out
}

/// One line of the neighbour table.
#[derive(Clone, Debug, PartialEq)]
pub struct Neighbour {
    pub mac: String,
    /// It has answered in the last moments (not just remembered).
    pub fresh: bool,
}

/// Which MAC address stands behind which IP address, as this computer knows it now.
pub async fn neighbours() -> HashMap<Ipv4Addr, Neighbour> {
    os::neighbours().await
}

/// A way to another network that this computer knows.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub net: Ipv4Addr,
    pub prefix: u8,
    pub through: Option<Ipv4Addr>,
}
/// Every way that leads to one certain network, and not to everything.
pub async fn routes() -> Vec<Route> {
    os::routes().await
}
/// Whole networks that this computer holds for itself: every address there is this computer.
pub async fn own_nets() -> Vec<(Ipv4Addr, u8)> {
    os::own_nets().await
}

/// A name server that this computer uses, and who says so.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NameServer {
    pub address: String,
    pub who: &'static str,
}
/// The name servers the network handed out, and then the helper inside this computer when there is
/// one. On most Linux computers only that helper is asked by the programs, and it hides which real
/// one is slow or broken.
pub async fn name_servers() -> Vec<NameServer> {
    let nics = nics();
    let mut all: Vec<String> = nics.iter().flat_map(|n| n.dns.iter().cloned()).collect();
    all.extend(os::resolver_hints().await);
    let routers: Vec<Ipv4Addr> = nics.iter().filter_map(|n| n.gateway).collect();
    sort_servers(&all, &routers)
}
fn sort_servers(all: &[String], routers: &[Ipv4Addr]) -> Vec<NameServer> {
    let mut out: Vec<NameServer> = vec![];
    let mut ips: Vec<Ipv4Addr> = all.iter().filter_map(|s| s.parse().ok()).collect();
    ips.sort_by_key(Ipv4Addr::is_loopback);
    // Nobody real is known: then the router is the one that a house uses.
    if ips.iter().all(Ipv4Addr::is_loopback) {
        for (i, r) in routers.iter().enumerate() {
            ips.insert(i, *r);
        }
    }
    for ip in ips {
        let who = if ip.is_loopback() { "The helper inside this computer" } else if routers.contains(&ip) { "Your router" } else { "Given by the network" };
        let s = NameServer { address: ip.to_string(), who };
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// What tells one house from another that uses the same addresses.
#[derive(Clone, Debug, Default)]
pub struct Place {
    /// The address is on a network of this computer: then its MAC address can be seen.
    pub near: bool,
    /// Who has the address now.
    pub mac: Option<String>,
    /// The router that leads out of here.
    pub router: Option<String>,
}
impl Place {
    /// The same device: by its MAC address, or behind the same router when it is too far away for that.
    pub fn same(&self, o: &Place) -> bool {
        self.near == o.near && if self.near { self.mac.is_some() && self.mac == o.mac } else { self.router == o.router }
    }
}
/// Who has this address now? One small message goes there when the system does not know it yet.
pub async fn place(ip: Ipv4Addr) -> Place {
    let nics = nics();
    let near = nics.iter().filter(|n| crate::target::in_net(ip, n.ip, n.prefix)).max_by_key(|n| n.prefix);
    let own = nics.iter().find(|n| n.ip == ip).map(|n| n.mac.clone());
    let router = near.and_then(|n| n.gateway).or_else(|| nics.iter().find_map(|n| n.gateway));
    let wanted: Vec<Ipv4Addr> = near.filter(|_| own.is_none()).map(|_| ip).into_iter().chain(router).collect();
    let mut known = HashMap::new();
    for wait in [0, 60, 140, 300, 500] {
        tokio::time::sleep(Duration::from_millis(wait)).await;
        known = neighbours().await;
        let silent: Vec<Ipv4Addr> = wanted.iter().filter(|a| !known.contains_key(a)).copied().collect();
        if silent.is_empty() {
            break;
        }
        if let Ok(s) = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
            for a in silent {
                let _ = s.send_to(&[0], (a, 9));
            }
        }
    }
    let mac = |a: Ipv4Addr| known.get(&a).map(|n| n.mac.clone());
    Place { near: near.is_some(), mac: own.or_else(|| near.and_then(|_| mac(ip))), router: router.and_then(mac) }
}

/// Every change of the neighbour table as it happens, for as long as this runs.
pub async fn watch_neighbours(tx: tokio::sync::mpsc::UnboundedSender<(Ipv4Addr, Neighbour)>) {
    os::watch_neighbours(tx).await
}

/// Run a program that belongs to the system and give what it printed. `None` when it is not there,
/// failed, or took too long. Never through a shell.
pub(crate) async fn run(program: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut c = tokio::process::Command::new(program);
    c.args(args).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // no console window
    let out = tokio::time::timeout(limit, c.output()).await.ok()?.ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Hand data to the line only when it can leave. Otherwise the first megabytes just fill the memory
/// of this computer, and that looks like a very fast line.
pub fn short_queue(s: &tokio::net::TcpStream) {
    os::short_queue(s)
}

/// The address of this computer that the system would use to reach `to`. Nothing is sent.
pub fn source_for(to: Ipv4Addr) -> Option<Ipv4Addr> {
    let s = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((to, 9)).ok()?;
    match s.local_addr().ok()? {
        std::net::SocketAddr::V4(a) if !a.ip().is_unspecified() => Some(*a.ip()),
        _ => None,
    }
}

/// The name of this computer.
pub fn host_name() -> String {
    os::host_name()
}

/// Whom this computer has its own address from (a lease), or `None` when the system does not say.
pub(crate) async fn dhcp_lease(nic: &Nic) -> Option<crate::dhcp::Server> {
    os::dhcp_lease(nic).await
}

/// Send a socket's traffic out one certain card (SO_BINDTODEVICE on Linux, IP_BOUND_IF on macOS).
pub(crate) fn bind_dhcp_to_nic(s: &socket2::Socket, nic: &Nic) {
    os::bind_dhcp_to_nic(s, nic)
}

/// Keep a shared multicast socket to the one network it is for.
pub(crate) fn limit_multicast_to_net(s: &socket2::Socket) {
    os::limit_multicast_to_net(s)
}

/// The Wi-Fi radios this computer has.
pub(crate) async fn wifi_adapters() -> Vec<String> {
    os::wifi_adapters().await
}

/// One look at the Wi-Fi around one radio: the networks, whether the strength is measured, and a
/// note when there is one to show.
pub(crate) async fn wifi_scan(adapter: &str, again: bool) -> crate::wifi::Look {
    os::wifi_scan(adapter, again).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Diagnostic, ignored by default: prints what the seam reads from THIS machine's own state
    /// (no network scan). On the Mac:
    ///   cargo test -p c4-area-net -- --ignored --nocapture seam_reads_this_machine
    /// The values depend on the machine, so it is never a CI assertion.
    #[tokio::test]
    #[ignore]
    async fn seam_reads_this_machine() {
        let ns = nics();
        eprintln!("host_name = {:?}", host_name());
        for n in &ns {
            eprintln!(
                "nic name={:?} system={:?} label={} ip={}/{} gw={:?} dns={:?} default={} virtual={} speed={:?}",
                n.name, n.system, n.label, n.ip, n.prefix, n.gateway, n.dns, n.default, n.virtual_net, n.speed
            );
        }
        eprintln!("name_servers = {:?}", name_servers().await);
        eprintln!("routes = {:?}", routes().await);
        eprintln!("own_nets = {:?}", own_nets().await);
        eprintln!("neighbours: {} known", neighbours().await.len());
        if let Some(n) = ns.iter().find(|n| !n.virtual_net) {
            eprintln!("dhcp_lease({}) = {:?}", n.system, dhcp_lease(n).await);
        }
        let ads = wifi_adapters().await;
        eprintln!("wifi_adapters = {ads:?}");
        if let Some(a) = ads.first() {
            let l = wifi_scan(a, true).await;
            eprintln!("wifi_scan({a}): {} radios, exact={}, note={:?}", l.radios.len(), l.exact, l.note);
        }
    }

    #[test]
    fn the_real_name_servers_come_first() {
        let s = |all: &[&str]| sort_servers(&all.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &["192.0.2.1".parse().unwrap()]).into_iter().map(|s| (s.address, s.who)).collect::<Vec<_>>();
        let got = s(&["127.0.0.53", "192.0.2.1", "198.51.100.9", "192.0.2.1", "2001:db8::1"]);
        assert_eq!(got, [("192.0.2.1".to_string(), "Your router"), ("198.51.100.9".into(), "Given by the network"), ("127.0.0.53".into(), "The helper inside this computer")]);
        assert_eq!(s(&["127.0.0.53"])[0].1, "Your router", "nobody real is known");
    }
}
