//! The Linux side of the seam: exactly the commands and `/proc` reads the engine has always used,
//! moved here unchanged. Nothing in here runs on any other system.
use super::parse::{read_ip_neigh, read_ip_route, read_local, read_proc_arp, read_resolv};
use super::{Neighbour, Nic, Route, run};
use crate::wifi::{Look, read_iw, read_iw_dev, read_nmcli};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::process::Stdio;
use std::time::Duration;

pub(crate) async fn neighbours() -> HashMap<Ipv4Addr, Neighbour> {
    if let Some(t) = run("ip", &["-4", "-o", "neigh", "show"], Duration::from_secs(3)).await {
        return read_ip_neigh(&t);
    }
    read_proc_arp(&std::fs::read_to_string("/proc/net/arp").unwrap_or_default())
}

pub(crate) async fn routes() -> Vec<Route> {
    read_ip_route(&run("ip", &["-4", "route", "show", "table", "all"], Duration::from_secs(3)).await.unwrap_or_default())
}

pub(crate) async fn own_nets() -> Vec<(Ipv4Addr, u8)> {
    read_local(&run("ip", &["-4", "route", "show", "table", "local"], Duration::from_secs(3)).await.unwrap_or_default())
}

/// The name servers the resolver file names, on top of what the cards report.
pub(crate) async fn resolver_hints() -> Vec<String> {
    read_resolv(&std::fs::read_to_string("/run/systemd/resolve/resolv.conf").unwrap_or_default())
}

pub(crate) fn host_name() -> String {
    if let Ok(n) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
        return n.trim().to_string();
    }
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "this computer".into())
}

/// Every change of the neighbour table as it happens. An ordinary user may listen, and it is the
/// only way for one to see two devices take turns on one address.
pub(crate) async fn watch_neighbours(tx: tokio::sync::mpsc::UnboundedSender<(Ipv4Addr, Neighbour)>) {
    use tokio::io::AsyncBufReadExt;
    let mut c = tokio::process::Command::new("ip");
    c.args(["-4", "-o", "monitor", "neigh"]).env("LC_ALL", "C").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    let Ok(mut c) = c.spawn() else { return };
    let Some(out) = c.stdout.take() else { return };
    let mut lines = tokio::io::BufReader::new(out).lines();
    while let Ok(Some(l)) = lines.next_line().await {
        for n in read_ip_neigh(&l) {
            let _ = tx.send(n);
        }
    }
}

/// Hand data to the line only when it can leave, so the speed test is not fooled by memory.
pub(crate) fn short_queue(s: &tokio::net::TcpStream) {
    let _ = socket2::SockRef::from(s).set_tcp_notsent_lowat(128 << 10);
}

/// Whom this computer has its own address from (NetworkManager knows).
pub(crate) async fn dhcp_lease(nic: &Nic) -> Option<crate::dhcp::Server> {
    let t = run("nmcli", &["-t", "-f", "DHCP4", "device", "show", &nic.system], Duration::from_secs(3)).await?;
    crate::dhcp::read_nmcli(&t)
}

/// Send the DHCP question out one certain card.
pub(crate) fn bind_dhcp_to_nic(s: &socket2::Socket, nic: &Nic) {
    let _ = s.bind_device(Some(nic.system.as_bytes()));
}

/// Hear multicast only from the one network this socket is for.
pub(crate) fn limit_multicast_to_net(s: &socket2::Socket) {
    let _ = s.set_multicast_all_v4(false);
}

// -------------------------------------------------------------------- Wi-Fi

pub(crate) async fn wifi_adapters() -> Vec<String> {
    let limit = Duration::from_secs(4);
    let a = read_iw_dev(&iw(&["dev"], limit).await.unwrap_or_default());
    if !a.is_empty() {
        return a;
    }
    let t = run("nmcli", &["-t", "-f", "DEVICE,TYPE", "device"], limit).await.unwrap_or_default();
    t.lines().filter_map(|l| l.strip_suffix(":wifi").map(str::to_string)).collect()
}

async fn iw(args: &[&str], limit: Duration) -> Option<String> {
    match run("iw", args, limit).await {
        Some(t) => Some(t),
        None => run("/usr/sbin/iw", args, limit).await,
    }
}

pub(crate) async fn wifi_scan(adapter: &str, again: bool) -> Look {
    // NetworkManager may look again for an ordinary user; iw only reads what was heard, but gives
    // the measured strength.
    let fields = "IN-USE,BSSID,CHAN,FREQ,BANDWIDTH,SIGNAL,SECURITY,SSID";
    let list = run("nmcli", &["-t", "-e", "yes", "-f", fields, "device", "wifi", "list", "ifname", adapter, "--rescan", if again { "yes" } else { "no" }], Duration::from_secs(25)).await;
    let mut radios = read_iw(&iw(&["dev", adapter, "scan", "dump"], Duration::from_secs(6)).await.unwrap_or_default());
    let exact = !radios.is_empty();
    for r in read_nmcli(list.as_deref().unwrap_or("")) {
        if !radios.iter().any(|x| x.id == r.id) {
            radios.push(r);
        }
    }
    let note = if radios.is_empty() && run("nmcli", &["radio", "wifi"], Duration::from_secs(4)).await.is_some_and(|t| t.trim() == "disabled") {
        "Wi-Fi is switched off on this computer, so what is in the air here is not known."
    } else if list.is_none() && again {
        "This system does not let the program listen again. The list is as old as the system's own last look."
    } else {
        ""
    };
    Look { radios, exact, note }
}
