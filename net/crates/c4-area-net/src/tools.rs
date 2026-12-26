//! Small tools: subnets, makers, waking a computer, a web request, SNMP, a TCP or UDP listener
//! and a file server for one folder.
use crate::engine::Engine;
use crate::{http, snmp, sys, target, vendor};
use c4_ctx::{AreaError, AreaResult, Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

/// "192.168.1.20/24", "192.168.1.20 255.255.255.0".
pub fn subnet(text: &str) -> AreaResult<Value> {
    let bad = || AreaError::bad_request("Write it like 192.168.1.20/24 or 192.168.1.20 255.255.255.0.");
    let t = text.trim();
    let (ip, size) = t.split_once(['/', ' ']).unwrap_or((t, "24"));
    let ip: Ipv4Addr = ip.trim().parse().map_err(|_| bad())?;
    let size = size.trim();
    let prefix: u8 = match size.parse::<u8>() {
        Ok(p) if p <= 32 => p,
        _ => {
            let m: u32 = size.parse::<Ipv4Addr>().map_err(|_| bad())?.into();
            if m.leading_ones() + m.trailing_zeros().min(32 - m.leading_ones()) != 32 { return Err(AreaError::bad_request(format!("{size} is not a subnet mask."))) }
            m.leading_ones() as u8
        }
    };
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    let net = u32::from(ip) & mask;
    let last = net | !mask;
    let (first_host, last_host, hosts) = match prefix { 32 => (net, net, 1u64), 31 => (net, last, 2), _ => (net + 1, last - 1, (1u64 << (32 - prefix)) - 2) };
    let a = |n: u32| Ipv4Addr::from(n).to_string();
    Ok(json!({ "address": ip, "prefix": prefix, "mask": a(mask), "wildcard": a(!mask), "network": a(net), "broadcast": a(last), "first": a(first_host), "last": a(last_host), "hosts": hosts,
        "private": target::is_private(ip),
        "next": if last == u32::MAX { Value::Null } else { json!(format!("{}/{prefix}", a(last + 1))) } }))
}

pub fn maker(text: &str) -> Value {
    let d = vendor::digits(text);
    if d.len() >= 6 && text.chars().all(|c| c.is_ascii_hexdigit() || ":-. ".contains(c)) {
        let mac = vendor::tidy_mac(text);
        let random = mac.as_deref().is_some_and(vendor::is_random);
        return json!({ "mac": mac, "maker": vendor::maker(text), "random": random });
    }
    json!({ "found": vendor::find(text, 60).into_iter().map(|(m, p)| json!({ "maker": m, "prefixes": p.iter().map(|p| p.as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c)).collect::<Vec<_>>().join(":")).collect::<Vec<_>>() })).collect::<Vec<_>>() })
}

/// The magic packet: six times FF, sixteen times the address.
fn magic(mac: &str) -> Option<Vec<u8>> {
    let m = hex::decode(vendor::digits(mac)).ok().filter(|m| m.len() == 6)?;
    Some([vec![0xFF; 6], m.repeat(16)].concat())
}
pub async fn wake(mac: &str) -> AreaResult<Value> {
    let p = magic(mac).ok_or_else(|| AreaError::bad_request("This is not a whole MAC address."))?;
    let mut sent = vec![];
    for n in sys::nics().into_iter().filter(|n| !n.virtual_net || n.default) {
        let to = Ipv4Addr::from(u32::from(n.ip) | !target::mask(n.prefix));
        let Ok(s) = UdpSocket::bind((n.ip, 0)).await else { continue };
        let _ = s.set_broadcast(true);
        let mut ok = false;
        for _ in 0..3 { for port in [9, 7] { ok |= s.send_to(&p, (to, port)).await.is_ok(); } }
        if ok { sent.push(n.name) }
    }
    if sent.is_empty() { return Err(AreaError::new(502, "not_sent", "This computer is not on a network it can wake something on.")) }
    Ok(json!({ "networks": sent }))
}

pub async fn web(method: &str, url: &str, headers: Vec<(String, String)>, body: Option<String>, login: Option<http::Login>) -> AreaResult<Value> {
    let method = method.to_uppercase();
    if !["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"].contains(&method.as_str()) { return Err(AreaError::bad_request("This kind of request is not known.")) }
    let u = http::Url::parse(url)?;
    let r = http::Request::custom(&method, u, headers, body.map(String::into_bytes)).login(login.as_ref()).most(4 << 20).limit(Duration::from_secs(20)).send().await?;
    let text = r.text();
    let pretty = serde_json::from_str::<Value>(&text).ok().and_then(|v| serde_json::to_string_pretty(&v).ok());
    Ok(json!({ "status": r.status, "reason": r.reason, "headers": r.headers, "body": pretty.unwrap_or(text), "size": r.body.len(), "cut": r.cut, "times": r.times, "tls": r.tls, "address": r.address.to_string(), "url": r.url.to_string() }))
}

pub async fn walk(ip: Ipv4Addr, community: &str, root: &str, v1: bool) -> AreaResult<Value> {
    if !target::is_private(ip) { return Err(AreaError::new(403, "public_address", "SNMP is only asked on a private network.")) }
    if community.is_empty() { return Err(AreaError::bad_request("Type the community word of the device. None is tried by itself.")) }
    let s = snmp::Snmp { ip, community: community.into(), v1 };
    let all = s.walk(if root.trim().is_empty() { "1.3.6.1.2.1.1" } else { root.trim() }, 2000).await?;
    Ok(json!({ "values": all }))
}

/// The ports of a switch: name, up or not, speed. A 100 Mb link on a gigabit port is mostly a bad cable.
pub async fn switch_ports(ip: Ipv4Addr, community: &str) -> AreaResult<Value> {
    if !target::is_private(ip) { return Err(AreaError::new(403, "public_address", "Only a switch on a private network can be asked.")) }
    if community.is_empty() { return Err(AreaError::bad_request("Type the community word of the switch.")) }
    let s = snmp::Snmp { ip, community: community.into(), v1: false };
    let by = |v: Vec<snmp::Var>| -> BTreeMap<u32, String> { v.into_iter().filter_map(|v| Some((v.oid.rsplit('.').next()?.parse().ok()?, v.value))).collect() };
    let names = by(s.walk("1.3.6.1.2.1.31.1.1.1.1", 600).await?);
    let speeds = by(s.walk("1.3.6.1.2.1.31.1.1.1.15", 600).await?);
    let state = by(s.walk("1.3.6.1.2.1.2.2.1.8", 600).await?);
    let alias = by(s.walk("1.3.6.1.2.1.31.1.1.1.18", 600).await.unwrap_or_default());
    let errors = by(s.walk("1.3.6.1.2.1.2.2.1.14", 600).await.unwrap_or_default());
    if names.is_empty() && state.is_empty() { return Err(AreaError::unsupported("This device does not list its ports.")) }
    let best = speeds.values().filter_map(|s| s.parse::<u64>().ok()).max().unwrap_or(0);
    let ports: Vec<Value> = state.keys().chain(names.keys()).collect::<std::collections::BTreeSet<_>>().into_iter().map(|i| {
        let up = match state.get(i).map(String::as_str) { Some("1") => Some(true), Some("2") => Some(false), _ => None };
        let speed = speeds.get(i).and_then(|s| s.parse::<u64>().ok()).filter(|_| up == Some(true));
        json!({ "port": i, "name": names.get(i), "label": alias.get(i).filter(|a| !a.is_empty()), "up": up, "speed": speed, "errors": errors.get(i).and_then(|e| e.parse::<u64>().ok()),
            "slow": best >= 1000 && speed.is_some_and(|s| s > 0 && s <= 100) })
    }).collect();
    Ok(json!({ "ports": ports }))
}

// -------------------------------------------------------------------- listening

#[derive(Clone, serde::Serialize)]
struct Heard { at: i64, from: String, text: String, hex: String }
struct Service { kind: &'static str, about: String, addresses: Vec<String>, heard: VecDeque<Heard>, count: u64, task: tokio::task::AbortHandle }
/// Listeners and file servers that run now.
#[derive(Default)]
pub struct Services(Mutex<(i64, BTreeMap<i64, Service>)>);

impl Services {
    pub fn add(e: &Arc<Engine>, kind: &'static str, about: String, addresses: Vec<String>, work: impl FnOnce(i64) -> tokio::task::AbortHandle) -> i64 {
        let mut s = e.services.0.lock().unwrap();
        s.0 += 1;
        let id = s.0;
        let task = work(id);
        s.1.insert(id, Service { kind, about, addresses, heard: VecDeque::new(), count: 0, task });
        id
    }
    pub fn hear(e: &Engine, id: i64, from: String, b: &[u8]) {
        let text = String::from_utf8_lossy(b).trim_end().to_string();
        let h = Heard { at: crate::device::now(), from, text, hex: b.iter().take(256).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ") };
        let mut s = e.services.0.lock().unwrap();
        let Some(x) = s.1.get_mut(&id) else { return };
        x.count += 1;
        x.heard.push_back(h);
        if x.heard.len() > 2000 { x.heard.pop_front(); }
        let n = x.count;
        drop(s);
        e.ctx.emit("net", "heard", json!({ "id": id, "count": n }));
    }
    pub fn stop(&self, id: Option<i64>) {
        self.0.lock().unwrap().1.retain(|i, s| { let gone = id.is_none_or(|w| w == *i); if gone { s.task.abort() } !gone });
    }
    pub fn read(&self) -> Value {
        json!({ "services": self.0.lock().unwrap().1.iter().map(|(id, s)| json!({ "id": id, "kind": s.kind, "about": s.about, "addresses": s.addresses, "count": s.count, "heard": s.heard.iter().rev().take(500).collect::<Vec<_>>() })).collect::<Vec<_>>() })
    }
}
pub fn no_port(port: u16, x: std::io::Error) -> AreaError {
    AreaError::new(409, "port", match x.kind() {
        std::io::ErrorKind::PermissionDenied => format!("This computer does not let a normal program listen on port {port}. Use a port above 1023."),
        std::io::ErrorKind::AddrInUse => format!("Another program uses port {port} already."),
        _ => format!("Port {port} could not be opened: {x}"),
    })
}
pub fn here(port: u16) -> Vec<String> { sys::nics().iter().filter(|n| !n.virtual_net || n.default).map(|n| format!("{}:{port}", n.ip)).collect() }

/// Show everything that is sent to a port: syslog on 514 or 5514, a trigger, a test.
pub async fn listen(e: &Arc<Engine>, udp: bool, port: u16) -> AreaResult<i64> {
    let me = e.clone();
    if udp {
        let s = UdpSocket::bind(("0.0.0.0", port)).await.map_err(|x| no_port(port, x))?;
        let port = s.local_addr()?.port();
        return Ok(Services::add(e, "udp", format!("UDP port {port}"), here(port), move |id| tokio::spawn(async move {
            let mut b = vec![0; 65536];
            while let Ok((n, from)) = s.recv_from(&mut b).await { Services::hear(&me, id, from.to_string(), &b[..n]) }
        }).abort_handle()));
    }
    let l = TcpListener::bind(("0.0.0.0", port)).await.map_err(|x| no_port(port, x))?;
    let port = l.local_addr()?.port();
    Ok(Services::add(e, "tcp", format!("TCP port {port}"), here(port), move |id| tokio::spawn(async move {
        let mut all = tokio::task::JoinSet::new();
        while let Ok((mut c, from)) = l.accept().await {
            if all.len() > 50 { continue }
            while all.try_join_next().is_some() {}
            let me = me.clone();
            all.spawn(async move { let mut b = vec![0; 65536]; while let Ok(n) = c.read(&mut b).await { if n == 0 { break } Services::hear(&me, id, from.to_string(), &b[..n]) } });
        }
    }).abort_handle()))
}

// -------------------------------------------------------------------- files for a device

/// A name from outside, inside this folder and nowhere else. Links do not lead out either.
fn inside(dir: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim_start_matches('/');
    if name.is_empty() || name.contains(['\0', '\\', ':']) || name.split('/').any(|p| p == ".." || p.starts_with('.')) { return None }
    let p = dir.join(name).canonicalize().ok()?;
    (p.starts_with(dir) && p.is_file()).then_some(p)
}
fn folder(dir: &str) -> AreaResult<PathBuf> {
    let p = Path::new(dir).canonicalize().ok().filter(|p| p.is_dir()).ok_or_else(|| AreaError::not_found(format!("There is no folder {dir}.")))?;
    if p.parent().is_none() || dirs::home_dir().is_some_and(|h| h.canonicalize().is_ok_and(|h| h == p)) { return Err(AreaError::new(403, "too_wide", "That would share this whole computer. Put the files in a folder of their own.")) }
    Ok(p)
}
/// Read only. Every file can be fetched by everybody on the network while it runs.
pub async fn serve(e: &Arc<Engine>, kind: &str, dir: &str, port: Option<u16>) -> AreaResult<i64> {
    let dir = folder(dir)?;
    let about = dir.display().to_string();
    let me = e.clone();
    match kind {
        "web" => {
            let port = port.unwrap_or(8080);
            let l = TcpListener::bind(("0.0.0.0", port)).await.map_err(|x| no_port(port, x))?;
            let port = l.local_addr()?.port();
            Ok(Services::add(e, "web", about, here(port).into_iter().map(|a| format!("http://{a}/")).collect(), move |id| tokio::spawn(async move {
                let mut all = tokio::task::JoinSet::new();
                while let Ok((c, from)) = l.accept().await {
                    while all.try_join_next().is_some() {}
                    if all.len() > 50 || !friend(from) { continue }
                    let (me, dir) = (me.clone(), dir.clone());
                    all.spawn(async move { if let Ok(Ok(said)) = tokio::time::timeout(Duration::from_secs(600), one_file(c, &dir)).await { Services::hear(&me, id, from.ip().to_string(), said.as_bytes()) } });
                }
            }).abort_handle()))
        }
        "tftp" => {
            let port = port.unwrap_or(69);
            let s = UdpSocket::bind(("0.0.0.0", port)).await.map_err(|x| no_port(port, x))?;
            let port = s.local_addr()?.port();
            Ok(Services::add(e, "tftp", about, here(port), move |id| tokio::spawn(async move {
                let mut all = tokio::task::JoinSet::new();
                let mut b = [0; 1024];
                while let Ok((n, from)) = s.recv_from(&mut b).await {
                    while all.try_join_next().is_some() {}
                    if all.len() > 20 || !friend(from) { continue }
                    let (me, dir, q) = (me.clone(), dir.clone(), b[..n].to_vec());
                    all.spawn(async move { let said = tftp(from, &dir, &q).await; Services::hear(&me, id, from.ip().to_string(), said.as_bytes()) });
                }
            }).abort_handle()))
        }
        _ => Err(AreaError::bad_request("Files can be shared as web or as tftp.")),
    }
}
pub fn friend(a: SocketAddr) -> bool { matches!(a, SocketAddr::V4(a) if target::is_private(*a.ip()) || a.ip().is_loopback()) }

fn unpercent(s: &str) -> String { crate::discover::unescape(s) }
async fn one_file(mut c: TcpStream, dir: &Path) -> std::io::Result<String> {
    let mut b = Vec::new();
    while !b.ends_with(b"\r\n\r\n") && b.len() < 8192 { let mut x = [0; 1024]; let n = tokio::time::timeout(Duration::from_secs(10), c.read(&mut x)).await??; if n == 0 { break } b.extend_from_slice(&x[..n]) }
    let head = String::from_utf8_lossy(&b);
    let mut w = head.split_whitespace();
    let (method, path) = (w.next().unwrap_or(""), unpercent(w.next().unwrap_or("/").split('?').next().unwrap_or("/")));
    let mut answer = async |code: &str, kind: &str, size: u64| c.write_all(format!("HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {size}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n").as_bytes()).await;
    if !matches!(method, "GET" | "HEAD") { answer("405 Method Not Allowed", "text/plain", 0).await?; return Ok(format!("{method} refused")) }
    if path == "/" {
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
        let mut names: Vec<String> = std::fs::read_dir(dir)?.flatten().filter(|f| f.path().is_file()).map(|f| f.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
        names.sort();
        let page = format!("<!doctype html><meta charset=utf-8><title>Files</title><h1>Files</h1><ul>{}</ul>", names.iter().map(|n| format!("<li><a href=\"/{}\">{}</a>", esc(&n.replace('%', "%25").replace('#', "%23").replace('?', "%3F")), esc(n))).collect::<String>());
        answer("200 OK", "text/html; charset=utf-8", page.len() as u64).await?;
        c.write_all(page.as_bytes()).await?;
        return Ok("looked at the list".into());
    }
    let Some(p) = inside(dir, &path) else { answer("404 Not Found", "text/plain", 0).await?; return Ok(format!("{path}: there is no such file")) };
    let mut f = tokio::fs::File::open(&p).await?;
    let size = f.metadata().await?.len();
    answer("200 OK", "application/octet-stream", size).await?;
    if method == "GET" { tokio::io::copy(&mut f, &mut c).await?; }
    c.shutdown().await?;
    Ok(format!("{path}: sent, {size} bytes"))
}

/// One file over TFTP (RFC 1350, block size and size options of RFC 2348 and 2349). Read only.
async fn tftp(to: SocketAddr, dir: &Path, q: &[u8]) -> String {
    let Ok(s) = UdpSocket::bind(("0.0.0.0", 0)).await else { return "no port".into() };
    if s.connect(to).await.is_err() { return "no way back".into() }
    let refuse = async |code: u16, why: &str| { let _ = s.send(&[&[0, 5][..], &code.to_be_bytes(), why.as_bytes(), &[0]].concat()).await; };
    let words: Vec<String> = q.get(2..).unwrap_or(&[]).split(|b| *b == 0).map(|w| String::from_utf8_lossy(w).into_owned()).collect();
    let name = words.first().cloned().unwrap_or_default();
    if q.get(..2) != Some(&[0, 1]) { refuse(2, "read only").await; return format!("{name}: wanted to write, refused") }
    let Some(data) = inside(dir, &name).and_then(|p| std::fs::read(p).ok()) else { refuse(1, "no such file").await; return format!("{name}: there is no such file") };
    let mut block = 512usize;
    let mut said = vec![0u8, 6];
    for o in words.get(2..).unwrap_or(&[]).chunks(2) {
        let [k, v] = o else { continue };
        match k.to_lowercase().as_str() {
            "blksize" => if let Ok(n) = v.parse::<usize>() { block = n.clamp(8, 1428); said.extend_from_slice(format!("blksize\0{block}\0").as_bytes()) },
            "tsize" => said.extend_from_slice(format!("tsize\0{}\0", data.len()).as_bytes()),
            _ => {}
        }
    }
    let send = async |p: &[u8], n: u16| { let mut b = [0; 1500]; for _ in 0..6 { let _ = s.send(p).await; let end = tokio::time::Instant::now() + Duration::from_secs(1); while let Ok(Ok(k)) = tokio::time::timeout_at(end, s.recv(&mut b)).await { if k >= 4 && b[1] == 4 && u16::from_be_bytes([b[2], b[3]]) == n { return true } if k >= 2 && b[1] == 5 { return false } } } false };
    if said.len() > 2 && !send(&said, 0).await { return format!("{name}: the device stopped") }
    let blocks = data.len() / block + 1;
    for i in 0..blocks {
        let part = &data[i * block..data.len().min((i + 1) * block)];
        let n = (i + 1) as u16;
        if !send(&[&[0, 3][..], &n.to_be_bytes(), part].concat(), n).await { return format!("{name}: the device stopped after {} of {} bytes", i * block, data.len()) }
    }
    format!("{name}: sent, {} bytes", data.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subnets() {
        let s = subnet("192.168.1.200/26").unwrap();
        assert_eq!((s["network"].as_str(), s["broadcast"].as_str(), s["first"].as_str(), s["last"].as_str(), s["hosts"].as_u64()), (Some("192.168.1.192"), Some("192.168.1.255"), Some("192.168.1.193"), Some("192.168.1.254"), Some(62)));
        assert_eq!(subnet("10.0.0.1 255.255.252.0").unwrap()["prefix"], 22);
        assert!(subnet("10.0.0.1 255.0.255.0").is_err() && subnet("300.1.1.1/8").is_err());
        assert_eq!(subnet("10.0.0.4/31").unwrap()["hosts"], 2);
        assert_eq!(subnet("0.0.0.0/0").unwrap()["mask"], "0.0.0.0");
        assert_eq!(subnet("10.0.0.4/32").unwrap()["first"], "10.0.0.4");
    }
    #[test]
    fn the_wake_packet() {
        let p = magic("bc-ad-28-00-00-01").unwrap();
        assert!(p.len() == 102 && p[..6] == [0xFF; 6] && p[96..] == [0xBC, 0xAD, 0x28, 0, 0, 1]);
        assert!(magic("bc-ad-28").is_none());
    }
    #[test]
    fn makers_both_ways() {
        assert_eq!(maker("000FFF010203")["maker"], "Control4");
        assert!(maker("Control4")["found"][0]["prefixes"].as_array().unwrap().iter().any(|p| p == "00:0F:FF"), "{}", maker("Control4"));
        assert_eq!(maker("02:11:22:33:44:55")["random"], true);
    }
    #[tokio::test]
    async fn files_never_leave_their_folder() {
        let dir = std::env::temp_dir().join(format!("c4net-files-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join("secret.txt"), "no").unwrap();
        std::fs::write(dir.join("in/firmware.bin"), vec![7u8; 1500]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("secret.txt"), dir.join("in/link.txt")).unwrap();
        let d = dir.join("in").canonicalize().unwrap();
        for bad in ["../secret.txt", "/../secret.txt", "link.txt", "a/../../secret.txt", ".hidden", "", "in\\x"] { assert!(inside(&d, bad).is_none(), "{bad}") }
        assert!(inside(&d, "/firmware.bin").is_some());
        // One whole file over TFTP, with a client made here.
        let c = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let to = c.local_addr().unwrap();
        let serve = tokio::spawn(async move { tftp(to, &d, b"\0\x01firmware.bin\0octet\0tsize\x000\0").await });
        let (mut got, mut b) = (vec![], [0; 1500]);
        loop {
            let (n, from) = c.recv_from(&mut b).await.unwrap();
            let k = if b[1] == 6 { [0, 0] } else { got.extend_from_slice(&b[4..n]); [b[2], b[3]] };
            c.send_to(&[0, 4, k[0], k[1]], from).await.unwrap();
            if b[1] == 3 && n < 516 { break }
        }
        assert_eq!(got, vec![7u8; 1500]);
        assert!(serve.await.unwrap().contains("sent, 1500 bytes"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
