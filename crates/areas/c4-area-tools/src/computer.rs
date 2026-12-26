//! The troubleshooter of this computer: which ports are taken and by which program, what can be reached, and a zip for
//! support. Nothing here talks to a controller, except the report inside the zip.
use crate::report::{downloads, free_name};
use c4_ctx::c4_core::{place, redact};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// ------------------------------------------------------------------ port checker

/// A port somebody waits on. `pid` 0 and no name: a program of somebody else on this computer, which is not told.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
struct Port { port: u16, kind: &'static str, address: String, pid: u32, program: String }
/// The ports the C4 ToolBox looks at, in its order. What they are for is told where it is known.
const TOOLBOX: &[(u16, &str)] = &[(22, "Remote shell (SSH)"), (80, "Web (HTTP)"), (443, "Secure web (HTTPS)"), (1194, "VPN (OpenVPN)"), (1900, "Finding devices (SSDP)"), (1901, ""), (5020, "Director"), (5021, "Director, secure"), (5810, "System Manager, secure"), (5811, ""), (8443, "Secure web, second port"), (8884, ""), (8886, "")];
/// The ports this program itself needs.
const NEEDS: &[(u16, &str, &str)] = &[(1902, "UDP", "Finding controllers and new devices by themselves (SDDP)")];

/// `/proc/net/tcp` and its brothers: `sl local_address rem_address st tx:rx tr:when retrnsmt uid timeout inode`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn proc_net(text: &str, kind: &'static str) -> Vec<(Port, u64)> {
    text.lines().skip(1).filter_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        let (host, port) = w.get(1)?.rsplit_once(':')?;
        // 0A: waits for a connection. UDP has no such state: 07 is what an open one shows.
        if *w.get(3)? != if kind == "TCP" { "0A" } else { "07" } { return None }
        let address = match u32::from_str_radix(host, 16) { Ok(n) if host.len() == 8 => std::net::Ipv4Addr::from(n.to_le_bytes()).to_string(), _ if host.chars().all(|c| c == '0') => "::".into(), _ if host == "00000000000000000000000001000000" => "::1".into(), _ => "IPv6".into() };
        Some((Port { port: u16::from_str_radix(port, 16).ok()?, kind, address, pid: 0, program: String::new() }, w.get(9)?.parse().ok()?))
    }).collect()
}
/// `lsof -nP -iTCP -sTCP:LISTEN -iUDP -F pcPn`: a line for each field, its first letter says which.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn lsof(text: &str) -> Vec<Port> {
    let (mut pid, mut program, mut kind, mut out) = (0, String::new(), "TCP", vec![]);
    for l in text.lines().filter(|l| l.is_char_boundary(1) && !l.is_empty()) {
        let (f, v) = l.split_at(1);
        match f {
            "p" => pid = v.parse().unwrap_or(0),
            "c" => program = v.into(),
            "P" => kind = if v == "UDP" { "UDP" } else { "TCP" },
            "n" if !v.contains("->") => if let Some((a, p)) = v.rsplit_once(':') { if let Ok(port) = p.parse() { out.push(Port { port, kind, address: a.trim_matches(['[', ']']).replace('*', "0.0.0.0"), pid, program: program.clone() }) } },
            _ => {}
        }
    }
    out
}
/// `netstat -ano` with the names from `tasklist /fo csv /nh`. The word for "listening" is in the language of the
/// computer: a line that waits has 0 as the port at the other end.
#[cfg_attr(not(windows), allow(dead_code))]
fn netstat(text: &str, tasks: &str) -> Vec<Port> {
    let names: HashMap<u32, String> = tasks.lines().filter_map(|l| { let w: Vec<&str> = l.trim().trim_matches('"').split("\",\"").collect(); Some((w.get(1)?.parse().ok()?, w[0].to_string())) }).collect();
    text.lines().filter_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        let kind = match *w.first()? { "TCP" => "TCP", "UDP" => "UDP", _ => return None };
        if kind == "TCP" && !w.get(2)?.ends_with(":0") { return None }
        let (a, p) = w.get(1)?.rsplit_once(':')?;
        let pid = w.last()?.parse().ok()?;
        Some(Port { port: p.parse().ok()?, kind, address: a.trim_matches(['[', ']']).into(), pid, program: names.get(&pid).cloned().unwrap_or_default() })
    }).collect()
}
#[cfg(target_os = "linux")]
fn taken() -> Result<Vec<Port>, String> {
    let mut owner: HashMap<u64, (u32, String)> = HashMap::new();
    for p in std::fs::read_dir("/proc").map_err(|e| e.to_string())?.flatten() {
        let Some(pid) = p.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        // The folder of a program of somebody else cannot be read.
        for f in std::fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten() {
            let Ok(to) = std::fs::read_link(f.path()) else { continue };
            let Some(i) = to.to_str().and_then(|t| t.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok()) else { continue };
            owner.entry(i).or_insert_with(|| (pid, std::fs::read_to_string(p.path().join("comm")).unwrap_or_default().trim().to_string()));
        }
    }
    let mut out = vec![];
    for (f, kind) in [("tcp", "TCP"), ("tcp6", "TCP"), ("udp", "UDP"), ("udp6", "UDP")] {
        for (mut p, inode) in proc_net(&std::fs::read_to_string(format!("/proc/net/{f}")).unwrap_or_default(), kind) {
            if let Some((pid, name)) = owner.get(&inode) { (p.pid, p.program) = (*pid, name.clone()) }
            out.push(p);
        }
    }
    Ok(out)
}
#[cfg(any(windows, target_os = "macos"))]
fn say(program: &str, args: &[&str]) -> Result<String, String> {
    let mut c = std::process::Command::new(program);
    c.args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); } // no console window
    c.output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).map_err(|e| format!("{program} could not be started: {e}"))
}
#[cfg(target_os = "macos")]
fn taken() -> Result<Vec<Port>, String> { say("/usr/sbin/lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-iUDP", "-F", "pcPn"]).map(|t| lsof(&t)) }
#[cfg(windows)]
fn taken() -> Result<Vec<Port>, String> { Ok(netstat(&say("netstat", &["-ano"])?, &say("tasklist", &["/fo", "csv", "/nh"]).unwrap_or_default())) }
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn taken() -> Result<Vec<Port>, String> { Err("This kind of computer does not tell its ports.".into()) }

/// A port once, however many addresses it is open on.
fn once(mut all: Vec<Port>) -> Vec<Port> {
    all.sort_by(|a, b| (a.port, a.kind, a.pid == 0, &a.program).cmp(&(b.port, b.kind, b.pid == 0, &b.program)));
    let mut out: Vec<Port> = vec![];
    for p in all {
        match out.iter_mut().find(|o| o.port == p.port && o.kind == p.kind && (o.pid == p.pid || p.pid == 0)) { Some(o) => if !o.address.split(", ").any(|a| a == p.address) { o.address += &format!(", {}", p.address) }, None => out.push(p) }
    }
    out
}
fn ports_told(all: Vec<Port>, me: u32) -> Value {
    let all = once(all);
    let who = |p: &Port| if p.pid == me { "this program".to_string() } else if p.program.is_empty() { "a program of the system or of another person".into() } else { p.program.clone() };
    let needs: Vec<Value> = NEEDS.iter().map(|(n, kind, what)| {
        let by = all.iter().find(|p| p.port == *n && p.kind == *kind);
        json!({ "port": n, "kind": kind, "what": what, "free": by.is_none(), "mine": by.is_some_and(|p| p.pid == me), "program": by.map(who) })
    }).collect();
    let rows: Vec<Value> = all.iter().map(|p| json!({ "port": p.port, "kind": p.kind, "program": who(p), "pid": (p.pid > 0).then_some(p.pid), "address": p.address, "only_here": p.address.split(", ").all(|a| a.starts_with("127.") || a == "::1") })).collect();
    let toolbox: Vec<Value> = TOOLBOX.iter().map(|(n, what)| {
        let by: Vec<&Port> = all.iter().filter(|p| p.port == *n).collect();
        json!({ "port": n, "what": what, "free": by.is_empty(), "kind": by.first().map(|p| p.kind), "program": by.first().map(|p| who(p)), "pid": by.first().and_then(|p| (p.pid > 0).then_some(p.pid)) })
    }).collect();
    json!({ "count": rows.len(), "ports": rows, "needs": needs, "toolbox": toolbox })
}
/// `computer_ports`
pub async fn ports() -> AreaResult {
    let all = tokio::task::spawn_blocking(taken).await.map_err(|e| AreaError::internal(e.to_string()))?.map_err(|e| AreaError::conflict(format!("This computer did not tell its ports: {e}")))?;
    Ok(ports_told(all, std::process::id()))
}

// ------------------------------------------------------------------ service reachability

/// Group, name, host. The addresses of Control4 are the ones its ToolBox asks, and the one of remote connections.
type Target = (&'static str, &'static str, String, u16);
fn targets() -> Vec<Target> {
    let c4 = [("Sign-in and accounts", "apis"), ("Sign-in, second address", "apiz"), ("Services and software versions", "services"), ("Drivers", "drivers"), ("Customer website", "customer"), ("Dealer website", "dealer"), ("Downloads", "downloads"), ("My Control4", "my"), ("Updates and patches", "update"), ("Updates, second address", "update2"), ("Website", "www"), ("Remote connections", "remote")];
    let more = [("OvrC", "OvrC", "app.ovrc.com"), ("OvrC", "OvrC, for this program", "api.ovrc.com"), ("Internet", "Google", "www.google.com"), ("Internet", "Microsoft", "www.microsoft.com"), ("Internet", "Apple", "www.apple.com")];
    c4.into_iter().map(|(n, h)| ("Control4", n, format!("{h}.control4.com"), 443)).chain(more.into_iter().map(|(g, n, h)| (g, n, h.to_string(), 443))).collect()
}
/// An address somebody typed: a name, with its port behind a colon where it is not 443.
fn own(t: &str) -> AreaResult<Target> {
    let t = t.trim();
    let (host, port) = match t.rsplit_once(':') { Some((h, p)) => (h, p.parse().ok().filter(|p| *p > 0)), None => (t, Some(443)) };
    let good = !host.is_empty() && host.len() < 254 && host.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c));
    match port { Some(p) if good => Ok(("Your own", "Your own address", host.into(), p)), _ => Err(AreaError::bad_request("Type a name like www.example.com, with a port behind a colon where it is not 443.")) }
}
/// It answers, but this program could not use it.
const NO_TRUST: &str = "It answers, but the secure connection failed: ";
async fn trusted(host: &str, s: tokio::net::TcpStream, wait: Duration) -> Result<(), String> {
    match tokio::time::timeout(wait, c4_ctx::c4_core::trust::secure(host, s)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(why)) => Err(format!("{NO_TRUST}{why}")),
        Err(_) => Err(format!("{NO_TRUST}it did not come about in time, a firewall may hold it back")),
    }
}
/// Looks the name up and opens a connection. Nothing is asked, and it is closed at once.
async fn knock(host: &str, port: u16, wait: Duration) -> (bool, u64, String) {
    let t = Instant::now();
    let all: Vec<std::net::SocketAddr> = match tokio::time::timeout(wait, tokio::net::lookup_host((host, port))).await {
        Ok(Ok(a)) => a.collect(),
        Ok(Err(_)) => vec![],
        Err(_) => return (false, 0, "The name server (DNS) did not answer in time".into()),
    };
    if all.is_empty() { return (false, 0, "The name was not found: the name server (DNS) does not know it or does not answer".into()) }
    match tokio::time::timeout(wait, tokio::net::TcpStream::connect(&all[..])).await {
        // The same way as the program itself connects: an open port behind which the secure connection fails is no way out.
        Ok(Ok(s)) if port == 443 => match trusted(host, s, wait).await { Ok(()) => (true, t.elapsed().as_millis() as u64, String::new()), Err(why) => (false, 0, why) },
        Ok(Ok(_)) => (true, t.elapsed().as_millis() as u64, String::new()),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => (false, 0, "The connection was refused: the service is down, or a firewall says no".into()),
        Ok(Err(_)) => (false, 0, "There is no way to it from this computer".into()),
        Err(_) => (false, 0, "No answer in time: a firewall may hold it back".into()),
    }
}
/// What the picture as a whole means.
fn meaning(rows: &[(&str, bool)]) -> (&'static str, String) {
    let of = |g: &str| { let r: Vec<bool> = rows.iter().filter(|r| r.0 == g).map(|r| r.1).collect(); (r.iter().filter(|o| **o).count(), r.len()) };
    let (net, c4, ovrc) = (of("Internet"), of("Control4"), of("OvrC"));
    let good = |x: (usize, usize)| x.0 == x.1;
    if good(net) && good(c4) && good(ovrc) { return ("ok", "Everything can be reached from this computer.".into()) }
    if net.0 + c4.0 + ovrc.0 == 0 { return ("bad", "Nothing can be reached: this computer has no internet. Check the cable or the Wi-Fi, then the router.".into()) }
    if net.0 == 0 { return ("look", "The three big websites did not answer, but others did. A firewall on this network may block them.".into()) }
    let mut gone = vec![];
    for (n, x) in [("Control4", c4), ("OvrC", ovrc)] { if x.0 == 0 && x.1 > 0 { gone.push(n) } }
    if gone.is_empty() { return ("look", "The internet works, but not everything answered. Look at the lines marked below.".into()) }
    ("bad", format!("The internet works, but {} cannot be reached. Either a firewall on this network blocks it, or it is down.", gone.join(" and ")))
}
async fn reach_all(targets: Vec<Target>, wait: Duration) -> Value {
    let done = futures_util::future::join_all(targets.into_iter().map(|(group, name, host, port)| async move {
        let first = knock(&host, port, wait).await;
        // Some of Control4's answer on the plain web port only.
        if !first.0 && group == "Control4" && port == 443 && !first.2.starts_with(NO_TRUST) { let (ok, ms, why) = knock(&host, 80, wait).await; if ok { return (group, name, host, 80, ok, ms, why) } }
        (group, name, host, port, first.0, first.1, first.2)
    })).await;
    let (state, says) = meaning(&done.iter().map(|d| (d.0, d.4)).collect::<Vec<_>>());
    json!({ "state": state, "says": says, "rows": done.iter().map(|(g, n, h, p, ok, ms, why)| json!({ "group": g, "name": n, "host": h, "port": p, "ok": ok, "ms": ok.then_some(ms), "why": why })).collect::<Vec<_>>() })
}
/// `computer_reach`: only when somebody asks for it.
pub async fn reach(a: &Args) -> AreaResult {
    let mut all = targets();
    if let Some(t) = a.opt_str("also")?.filter(|t| !t.trim().is_empty()) { all.insert(0, own(t)?) }
    Ok(reach_all(all, Duration::from_secs(6)).await)
}

// ------------------------------------------------------------------ support zip

/// The folder of the program's log: the same rule as the program itself.
fn log_dir() -> PathBuf { std::env::var_os("COMPOSER_CONFIG").map(PathBuf::from).unwrap_or_else(|| place::state().join("c4composer")) }
/// The lines of the last days without secrets and without mail addresses. A line without a date belongs to the one before.
fn young(text: &str, from: &str) -> String {
    let dated = |l: &str| l.len() > 10 && l.is_char_boundary(10) && l.as_bytes()[4] == b'-' && l.as_bytes()[7] == b'-' && l.as_bytes()[0].is_ascii_digit();
    let mut at = text.len();
    let mut n = 0;
    for l in text.split_inclusive('\n') { if dated(l) && &l[..10] >= from { at = n; break } n += l.len() }
    clean(&text[at..])
}
fn clean(t: &str) -> String { redact::people(&redact::strict(t)) }
/// Nothing that looks like a certificate or a key goes out, whatever wrote it.
fn harmless(t: &str) -> bool { let u = t.to_uppercase(); !u.contains("-----BEGIN") && !u.contains("PRIVATE KEY-----") }
fn about_computer() -> String {
    let cores = std::thread::available_parallelism().map(|n| n.get().to_string()).unwrap_or_default();
    #[allow(unused_mut)]
    let mut more = String::new();
    #[cfg(target_os = "linux")]
    {
        for l in std::fs::read_to_string("/etc/os-release").unwrap_or_default().lines() { if let Some(n) = l.strip_prefix("PRETTY_NAME=") { more += &format!("Version: {}\n", n.trim_matches('"')) } }
        for l in std::fs::read_to_string("/proc/meminfo").unwrap_or_default().lines() { if let Some(n) = l.strip_prefix("MemTotal:") { more += &format!("Memory: {}\n", n.trim()) } }
    }
    #[cfg(target_os = "macos")]
    { more += &format!("Version: {}", say("sw_vers", &["-productVersion"]).unwrap_or_default()) }
    #[cfg(windows)]
    { more += &format!("Version: {}\n", say("cmd", &["/c", "ver"]).unwrap_or_default().trim()) }
    format!("Program: Composer (independent) {}\nSystem: {} on {}\n{more}Processor cores: {cores}\nTime: {}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH, chrono::Local::now().format("%Y-%m-%d %H:%M %:z"))
}
/// The log files, the oldest first, and what they are called in the zip.
fn logs(dir: &Path, from: &str) -> Vec<(String, String)> {
    let names = (1..=4).rev().map(|i| format!("composer.{i}.log")).chain(["composer.log".to_string()]);
    names.filter_map(|n| { let t = young(&String::from_utf8_lossy(&std::fs::read(dir.join(&n)).ok()?), from); (!t.trim().is_empty()).then(|| (format!("logs/{n}"), t)) }).collect()
}
/// Writes the zip, reads it back, and takes it away again if anything in it should not be there.
fn pack(path: &Path, files: &[(String, String)]) -> AreaResult<()> {
    let bad = |e: String| AreaError::internal(format!("The support zip could not be written: {e}"));
    if let Some((n, _)) = files.iter().find(|f| !harmless(&f.1)) { return Err(AreaError::conflict(format!("No support zip was made: {n} would hold a certificate or a key."))) }
    let write = || -> Result<(), String> {
        let e = |e: &dyn std::fmt::Display| e.to_string();
        let mut z = zip::ZipWriter::new(std::fs::File::create_new(path).map_err(|x| e(&x))?);
        for (n, t) in files { z.start_file(n.as_str(), zip::write::SimpleFileOptions::default()).map_err(|x| e(&x))?; z.write_all(t.as_bytes()).map_err(|x| e(&x))?; }
        z.finish().map_err(|x| e(&x))?;
        let mut z = zip::ZipArchive::new(std::fs::File::open(path).map_err(|x| e(&x))?).map_err(|x| e(&x))?;
        for (n, t) in files { let mut b = String::new(); z.by_name(n).map_err(|x| e(&x))?.read_to_string(&mut b).map_err(|x| e(&x))?; if b != *t { return Err(format!("{n} did not read back the same")) } }
        Ok(())
    };
    write().map_err(|e| { let _ = std::fs::remove_file(path); bad(e) })
}
/// `support_zip`: what the person wrote, this computer, the logs of three days, and the report of the controller.
pub async fn support(ctx: &Ctx, a: &Args) -> AreaResult {
    let note = a.str_or("note", "")?.trim().to_string();
    let from = (chrono::Local::now() - chrono::Duration::days(3)).format("%Y-%m-%d").to_string();
    let mut files = vec![("what happened.txt".to_string(), clean(if note.is_empty() { "Nothing was written down." } else { &note }) + "\n"), ("this computer.txt".into(), about_computer())];
    let kept = tokio::task::spawn_blocking(move || logs(&log_dir(), &from)).await.map_err(|e| AreaError::internal(e.to_string()))?;
    let days = kept.len();
    files.extend(kept);
    let mut left = vec![];
    if days == 0 { left.push("There was no log of the last 3 days.".to_string()) }
    if a.bool_or("report", true)? && ctx.target().is_some() {
        let (at, why) = match crate::sysline::spot(ctx, &Args::new(json!({}))).await { Ok(s) => (Some(s), String::new()), Err(e) => (None, e.message) };
        files.push(("controller.txt".into(), clean(&crate::health::inspect(ctx, at.as_ref(), &why).await.0)));
    } else { left.push("The report of the controller is not in it.".into()) }
    let path = free_name(&downloads()?, &format!("support {}.zip", chrono::Local::now().format("%Y-%m-%d %H%M")))?;
    pack(&path, &files)?;
    Ok(json!({ "file": path.to_string_lossy(), "bytes": std::fs::metadata(&path)?.len(), "holds": files.iter().map(|f| &f.0).collect::<Vec<_>>(), "left_out": left }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_ports_of_every_kind_of_computer() {
        let t = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 555 1\n   1: 0100007F:1F91 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 556 1\n";
        assert_eq!(proc_net(t, "TCP"), [(Port { port: 8080, kind: "TCP", address: "127.0.0.1".into(), pid: 0, program: String::new() }, 555)]);
        let l = lsof("p812\ncComposer\nf12\nPUDP\nn*:1902\nf13\nPTCP\nn127.0.0.1:8080\nn192.0.2.1:50000->192.0.2.2:443\n");
        assert_eq!(l.iter().map(|p| (p.port, p.kind, p.pid)).collect::<Vec<_>>(), [(1902, "UDP", 812), (8080, "TCP", 812)]);
        let w = netstat("  Proto  Local Address          Foreign Address        State           PID\n  TCP    0.0.0.0:443            0.0.0.0:0              ABH\u{d6}REN         4100\n  TCP    192.0.2.1:50000        192.0.2.2:443          ESTABLISHED     77\n  UDP    [::]:1902              *:*                                    77\n", "\"web server.exe\",\"4100\",\"Services\",\"0\",\"9,000 K\"\n");
        assert_eq!(w.iter().map(|p| (p.port, p.program.as_str(), p.address.as_str())).collect::<Vec<_>>(), [(443, "web server.exe", "0.0.0.0"), (1902, "", "::")]);
    }
    #[test]
    fn a_port_is_told_once_with_the_program_that_has_it() {
        let p = |address: &str, pid, program: &str| Port { port: 1902, kind: "UDP", address: address.into(), pid, program: program.into() };
        let v = ports_told(vec![p("0.0.0.0", 9, "other"), p("::", 9, "other")], 7);
        assert_eq!((v["count"].as_u64(), &v["ports"][0]["address"], &v["needs"][0]["program"], &v["needs"][0]["free"]), (Some(1), &json!("0.0.0.0, ::"), &json!("other"), &json!(false)));
        assert_eq!(ports_told(vec![p("::", 7, "x")], 7)["needs"][0]["mine"], true);
        assert_eq!(ports_told(vec![], 7)["needs"][0]["free"], true);
        let v = ports_told(vec![Port { port: 443, kind: "TCP", ..p("0.0.0.0", 5, "web") }], 7);
        let t = |n: u16| v["toolbox"].as_array().unwrap().iter().find(|r| r["port"] == n).unwrap().clone();
        assert_eq!((&t(443)["program"], &t(443)["free"], &t(5021)["free"]), (&json!("web"), &json!(false), &json!(true)));
    }
    #[tokio::test]
    async fn this_computer_names_the_program_that_holds_a_port() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let v = ports().await.unwrap();
        let row = v["ports"].as_array().unwrap().iter().find(|r| r["port"] == port && r["kind"] == "TCP").expect("the port is listed");
        assert_eq!((&row["program"], &row["only_here"]), (&json!("this program"), &json!(true)));
    }
    /// Only this computer is asked, never a real address.
    #[tokio::test]
    async fn what_answers_and_what_does_not() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = l.local_addr().unwrap().port();
        let shut = { let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); l.local_addr().unwrap().port() };
        let at = |g, p| (g, "x", "127.0.0.1".to_string(), p);
        let v = reach_all(vec![at("Internet", open), at("OvrC", open), at("Control4", shut)], Duration::from_secs(6)).await;
        assert_eq!(v["rows"].as_array().unwrap().iter().map(|r| r["ok"] == true).collect::<Vec<_>>(), [true, true, false]);
        assert!(v["rows"][2]["why"].as_str().unwrap().contains("refused"));
        assert_eq!(v["says"], "The internet works, but Control4 cannot be reached. Either a firewall on this network blocks it, or it is down.");
        assert_eq!((meaning(&[("Internet", true), ("Control4", true)]).0, meaning(&[("Internet", false), ("Control4", false)]).0, meaning(&[("Internet", true), ("Control4", true), ("Control4", false)]).0), ("ok", "bad", "look"));
    }
    /// A port that opens says nothing yet: the check used to be green while the program itself could not get through.
    #[tokio::test]
    async fn an_open_port_without_a_secure_connection_is_not_reachable() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        tokio::spawn(async move { while let Ok((s, _)) = l.accept().await { drop(s) } });
        let s = tokio::net::TcpStream::connect(at).await.unwrap();
        let why = trusted("www.example.com", s, Duration::from_secs(6)).await.unwrap_err();
        assert!(why.starts_with(NO_TRUST), "{why}");
    }
    #[test]
    fn an_address_of_your_own() {
        assert_eq!(own(" www.example.com ").map(|t| (t.2, t.3)).unwrap(), ("www.example.com".to_string(), 443));
        assert_eq!(own("192.0.2.7:8080").map(|t| t.3).unwrap(), 8080);
        for bad in ["", "https://x.example", "a b", "x:0", "x:y"] { assert!(own(bad).is_err(), "{bad}") }
    }
    #[test]
    fn the_logs_of_three_days_without_secrets() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("composer.1.log"), "2026-01-01 10:00:00.000 Info old\n").unwrap();
        std::fs::write(d.path().join("composer.log"), "2026-01-01 10:00:00.000 Info old\nmore of it\n2026-01-09 10:00:00.000 Info {\"password\":\"hunter2\",\"user\":\"someone@example.com\"}\n-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----\n2026-01-10 10:00:00.000 Info new\n").unwrap();
        let l = logs(d.path(), "2026-01-08");
        assert_eq!(l.len(), 1, "a file with nothing young in it is left out");
        let t = &l[0].1;
        assert!(t.starts_with("2026-01-09") && t.contains("Info new"));
        for no in ["hunter2", "someone@example.com", "abc", "BEGIN", "old"] { assert!(!t.contains(no), "{no} is in\n{t}") }
    }
    #[test]
    fn a_zip_with_a_key_is_not_made() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.zip");
        assert!(pack(&p, &[("a.txt".into(), "-----BEGIN CERTIFICATE-----".into())]).is_err() && !p.exists());
        pack(&p, &[("a.txt".into(), "fine".into()), ("logs/b.log".into(), "x\n".into())]).unwrap();
        assert!(p.exists() && pack(&p, &[]).is_err(), "never over a file that is there");
    }
}
