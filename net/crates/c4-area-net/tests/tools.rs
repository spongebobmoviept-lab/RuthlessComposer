//! Terminal, ping watch, names and the small tools, against real servers started here on
//! 127.0.0.1 and against the made-up house. Without the house (C4NET_HOUSE) they do nothing.
mod common;
use c4_ctx::json;
use common::{Bench, house};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn shows(b: &Bench, id: i64, want: &str) -> String {
    let mut t = String::new();
    for _ in 0..60 {
        t = b.ok("term_text", json!({ "id": id })).await["text"].as_str().unwrap().to_string();
        if t.contains(want) { return t }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("\"{want}\" never came. The terminal shows:\n{t}");
}
struct Stop(Child);
impl Drop for Stop { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
fn sh(c: &mut Command) { assert!(c.stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success(), "{c:?}") }

/// The real OpenSSH server, with keys made for this test and a shell without anybody's settings.
fn sshd(dir: &Path, host_key: &str, port: u16) -> Stop {
    let d = dir.display();
    for k in [host_key, "user"] { if !dir.join(k).exists() { sh(Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(dir.join(k))) } }
    std::fs::copy(dir.join("user.pub"), dir.join("allowed")).unwrap();
    std::fs::write(dir.join("shell.sh"), format!("#!/bin/sh\ncd {d}/files\nif [ -n \"$SSH_ORIGINAL_COMMAND\" ]; then exec $SSH_ORIGINAL_COMMAND; fi\nexec env -i TERM=xterm-256color PS1='made-up> ' PATH=/usr/bin:/bin sh -i\n")).unwrap();
    std::fs::write(dir.join("conf"), format!("Port {port}\nListenAddress 127.0.0.1\nHostKey {d}/{host_key}\nAuthorizedKeysFile {d}/allowed\nStrictModes no\nPidFile none\nUsePAM no\nPasswordAuthentication no\nPermitTTY no\nSubsystem sftp /usr/lib/openssh/sftp-server\nForceCommand sh {d}/shell.sh\n")).unwrap();
    std::fs::create_dir_all(dir.join("files")).unwrap();
    // It must run as the user it signs in: back from "root" of the test network to the real number.
    let me = std::env::var("C4NET_UID").unwrap();
    let c = Command::new("unshare").args(["-U", &format!("--map-user={me}"), &format!("--map-group={}", std::env::var("C4NET_GID").unwrap()), "/usr/sbin/sshd", "-D", "-e", "-f"]).arg(dir.join("conf")).stdout(Stdio::null()).stderr(std::fs::File::create(dir.join("sshd.log")).unwrap()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    Stop(c)
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_with_a_key_and_files() {
    if !house() || !Path::new("/usr/sbin/sshd").exists() { return }
    let b = Bench::new("ssh");
    let dir = b.dir.join("server");
    std::fs::create_dir_all(&dir).unwrap();
    let server = sshd(&dir, "host1", 2222);
    let user = std::env::var("C4NET_USER").unwrap();
    let mut open = json!({ "kind": "ssh", "host": "127.0.0.1", "port": 2222, "user": user, "key_file": dir.join("user"), "cols": 90, "rows": 20 });
    // A new device is a question, not a yes.
    let e = b.run("term_open", open.clone()).await.unwrap_err();
    assert_eq!(e.code, "new_device", "{e:?} {}", std::fs::read_to_string(dir.join("sshd.log")).unwrap());
    open["trust"] = e.detail.unwrap()["fingerprint"].clone();
    let t = b.run("term_open", open.clone()).await.unwrap_or_else(|e| panic!("{e:?}\n{}", std::fs::read_to_string(dir.join("sshd.log")).unwrap()));
    let id = t["id"].as_i64().unwrap();
    shows(&b, id, "made-up> ").await;
    b.ok("term_send", json!({ "id": id, "secret": "printf '\\033[31mred\\033[0m %s\\n' done\n" })).await;
    shows(&b, id, "red done").await;
    let s = b.ok("term_screen", json!({ "id": id })).await;
    let red = s["rows"].as_array().unwrap().iter().flat_map(|r| r.as_array().unwrap()).any(|r| r[0] == "red" && r[1] == 1);
    assert!(red, "{s:#}");
    // Files.
    let small = b.dir.join("notes.txt");
    std::fs::write(&small, "made up".repeat(9000)).unwrap();
    b.ok("file_put", json!({ "id": id, "from": small, "to": format!("{}/files/", dir.display()) })).await;
    assert_eq!(b.run("file_put", json!({ "id": id, "from": small, "to": format!("{}/files/", dir.display()) })).await.unwrap_err().code, "exists");
    let l = b.ok("files", json!({ "id": id })).await;
    assert_eq!((l["files"][0]["name"].as_str(), l["files"][0]["size"].as_u64()), (Some("notes.txt"), Some(63000)), "{l}");
    let back = b.dir.join("back");
    std::fs::create_dir_all(&back).unwrap();
    b.ok("file_get", json!({ "id": id, "from": format!("{}/files/notes.txt", dir.display()), "to": back })).await;
    assert_eq!(std::fs::read(back.join("notes.txt")).unwrap(), std::fs::read(&small).unwrap());
    // Fetched again it does not overwrite the first one.
    let again = b.ok("file_get", json!({ "id": id, "from": format!("{}/files/notes.txt", dir.display()), "to": back })).await;
    assert!(again["path"].as_str().unwrap().ends_with("/back/notes (2).txt"), "{again}");
    assert_eq!(std::fs::read_dir(&back).unwrap().count(), 2, "nothing half is left");
    assert_eq!(b.run("file_put", json!({ "id": id, "from": back })).await.unwrap_err().status, 400, "a folder is not a file");
    // A big one says how far it is and can be stopped. Then nothing of it stays there.
    let big = b.dir.join("firmware.bin");
    std::fs::File::create(&big).unwrap().set_len(3 << 30).unwrap();
    let (ctx, mut hub, a) = (b.ctx.clone(), b.ctx.hub(), json!({ "id": id, "from": big, "to": format!("{}/files/", dir.display()) }));
    let sending = tokio::spawn(async move { c4_area_net::dispatch("file_put", a, &ctx).await });
    let way = loop { let m = hub.recv().await.unwrap(); if m.name == "net.file" && m.data["done"].as_u64() > Some(100_000) { break m.data.clone() } };
    assert_eq!((way["name"].as_str(), way["size"].as_u64(), way["put"].as_bool()), (Some("firmware.bin"), Some(3 << 30), Some(true)));
    b.ok("file_stop", json!({ "way": way["id"] })).await;
    let e = sending.await.unwrap().unwrap_err();
    assert!(e.code == "stopped" && e.message.contains("Nothing of it is on the device"), "{e:?}");
    assert!(!dir.join("files/firmware.bin").exists());
    assert_eq!(b.ok("file_stop", json!({ "way": way["id"] })).await["stopped"], false, "it is over");
    // Nobody waits for the answer any more. What came of it is still known.
    let v = b.ok("terms", json!({})).await;
    assert_eq!((&v["ways"], &v["late"]), (&json!([]), &json!([])), "the ones before were answered");
    let (ctx, a) = (b.ctx.clone(), json!({ "id": id, "from": big, "to": format!("{}/files/", dir.display()) }));
    let sending = tokio::spawn(async move { c4_area_net::dispatch("file_put", a, &ctx).await });
    let way = loop { let m = hub.recv().await.unwrap(); if m.name == "net.file" && m.data["ended"].is_null() && m.data["done"].as_u64() > Some(100_000) { break m.data.clone() } };
    sending.abort();
    let v = b.ok("terms", json!({})).await;
    assert_eq!((v["ways"][0]["id"].clone(), v["ways"][0]["name"].as_str()), (way["id"].clone(), Some("firmware.bin")));
    b.ok("file_stop", json!({ "way": way["id"] })).await;
    let v = loop { let v = b.ok("terms", json!({})).await; if v["ways"] == json!([]) { break v } tokio::time::sleep(Duration::from_millis(20)).await };
    assert_eq!((v["late"][0]["id"].clone(), v["late"][0]["ended"].as_bool()), (way["id"].clone(), Some(true)));
    assert!(v["late"][0]["error"].as_str().unwrap().contains("Nothing of it is on the device"), "{v}");

    b.ok("term_send", json!({ "id": id, "secret": "exit\n" })).await;
    for _ in 0..40 { if b.ok("terms", json!({})).await["terminals"][0]["ended"] != "" { break } tokio::time::sleep(Duration::from_millis(50)).await }
    assert_eq!(b.ok("terms", json!({})).await["terminals"][0]["ended"], "The session ended.");
    let logs = b.ok("term_logs", json!({})).await;
    let log = b.ok("term_logs", json!({ "name": logs["logs"][0]["name"] })).await["text"].as_str().unwrap().to_string();
    assert!(log.contains("red done") && !log.contains('\x1b'), "{log}");

    // Known now; but another key at the same address is refused before any sign-in.
    open["trust"] = "".into();
    b.ok("term_open", open.clone()).await;
    drop(server);
    let _other = sshd(&dir, "host2", 2222);
    let e = b.run("term_open", open.clone()).await.unwrap_err();
    assert_eq!(e.code, "device_changed", "{e:?}");
    // A key that is not allowed.
    sh(Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(dir.join("stranger")));
    open["trust"] = e.detail.unwrap()["fingerprint"].clone();
    open["key_file"] = json!(dir.join("stranger"));
    assert_eq!(b.run("term_open", open).await.unwrap_err().code, "sign_in_refused");
}

/// A small SSH server that wants a password, by the way "password" or by questions.
/// (A terminal with a size cannot be had from the real server inside a test network.)
struct Door { questions: bool, tries: std::sync::Arc<std::sync::Mutex<u32>> }
impl russh::server::Handler for Door {
    type Error = russh::Error;
    async fn auth_password(&mut self, user: &str, password: &str) -> Result<russh::server::Auth, Self::Error> {
        *self.tries.lock().unwrap() += 1;
        Ok(if !self.questions && (user, password) == ("viewer", "made-up-word") { russh::server::Auth::Accept } else { self.no() })
    }
    async fn auth_keyboard_interactive<'a>(&'a mut self, user: &str, _: &str, said: Option<russh::server::Response<'a>>) -> Result<russh::server::Auth, Self::Error> {
        let Some(said) = said else { return Ok(russh::server::Auth::Partial { name: "".into(), instructions: "".into(), prompts: vec![("Password: ".into(), false)].into() }) };
        let ok = self.questions && user == "viewer" && said.into_iter().next().is_some_and(|w| w[..] == b"made-up-word"[..]);
        Ok(if ok { russh::server::Auth::Accept } else { self.no() })
    }
    async fn channel_open_session(&mut self, _: russh::Channel<russh::server::Msg>, reply: russh::server::ChannelOpenHandle, _: &mut russh::server::Session) -> Result<(), Self::Error> { reply.accept().await; Ok(()) }
    async fn pty_request(&mut self, c: russh::ChannelId, term: &str, w: u32, h: u32, _: u32, _: u32, _: &[(russh::Pty, u32)], s: &mut russh::server::Session) -> Result<(), Self::Error> { s.data(c, format!("{term} {w} x {h}\r\n").into_bytes())?; Ok(()) }
    async fn window_change_request(&mut self, c: russh::ChannelId, w: u32, h: u32, _: u32, _: u32, s: &mut russh::server::Session) -> Result<(), Self::Error> { s.data(c, format!("now {w} x {h}\r\n").into_bytes())?; Ok(()) }
    async fn shell_request(&mut self, c: russh::ChannelId, s: &mut russh::server::Session) -> Result<(), Self::Error> { s.data(c, &b"welcome\r\n"[..])?; Ok(()) }
}
impl Door {
    fn no(&self) -> russh::server::Auth {
        let way = if self.questions { russh::MethodKind::KeyboardInteractive } else { russh::MethodKind::Password };
        russh::server::Auth::Reject { proceed_with_methods: Some(russh::MethodSet::from(&[way][..])), partial_success: false }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_with_a_password() {
    if !house() { return }
    let b = Bench::new("sshpw");
    std::fs::create_dir_all(&b.dir).unwrap();
    sh(Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(b.dir.join("host")));
    let mut c = russh::server::Config::default();
    c.auth_rejection_time = Duration::from_millis(50);
    c.keys = vec![russh::keys::load_secret_key(b.dir.join("host"), None).unwrap()];
    let c = std::sync::Arc::new(c);
    for questions in [false, true] {
        let tries = std::sync::Arc::new(std::sync::Mutex::new(0));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let (c, t) = (c.clone(), tries.clone());
        let serve = tokio::spawn(async move { while let Ok((s, _)) = l.accept().await { let r = russh::server::run_stream(c.clone(), s, Door { questions, tries: t.clone() }).await; tokio::spawn(async move { if let Ok(r) = r { let _ = r.await; } }); } });
        let mut open = json!({ "kind": "ssh", "host": "127.0.0.1", "port": port, "user": "viewer", "password": "not-this-one" });
        let e = b.run("term_open", open.clone()).await.unwrap_err();
        assert_eq!((e.code.as_str(), *tries.lock().unwrap()), ("new_device", 0), "no password goes to a device nobody knows");
        open["trust"] = e.detail.unwrap()["fingerprint"].clone();
        let e = b.run("term_open", open.clone()).await.unwrap_err();
        assert_eq!(e.code, "sign_in_refused", "{e:?}");
        assert!(!format!("{e:?}").contains("not-this-one"));
        open["password"] = "made-up-word".into();
        let id = b.ok("term_open", open).await["id"].as_i64().unwrap();
        shows(&b, id, "welcome").await;
        shows(&b, id, "xterm-256color 100 x 30").await;
        b.ok("term_size", json!({ "id": id, "cols": 70, "rows": 15 })).await;
        shows(&b, id, "now 70 x 15").await;
        // The sign-in is known now, until the program closes.
        let again = b.ok("term_open", json!({ "kind": "ssh", "host": "127.0.0.1", "port": port })).await;
        assert!(again["title"].as_str().unwrap().starts_with("viewer@"));
        serve.abort();
    }
    let everything: String = walk(&b.dir).into_iter().map(|p| String::from_utf8_lossy(&std::fs::read(p).unwrap()).into_owned()).collect();
    assert!(!everything.contains("made-up-word"), "the password is in a file");
}
fn walk(d: &Path) -> Vec<std::path::PathBuf> { std::fs::read_dir(d).unwrap().flatten().flat_map(|f| if f.path().is_dir() { walk(&f.path()) } else { vec![f.path()] }).collect() }

#[tokio::test(flavor = "multi_thread")]
async fn telnet_tcp_udp_and_serial() {
    if !house() { return }
    let b = Bench::new("term");
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move { while let Ok((mut s, _)) = l.accept().await { tokio::spawn(async move { let _ = s.write_all(b"\xff\xfb\x01\xff\xfd\x1fUsername: ").await; let mut x = [0; 200]; while let Ok(n) = s.read(&mut x).await { if n == 0 { break } let said: Vec<u8> = x[..n].iter().filter(|b| **b == b'\n' || (32..127).contains(*b)).copied().collect(); let _ = s.write_all(format!("<{}>\n", String::from_utf8_lossy(&said).trim_end()).as_bytes()).await; } }); } });
    for kind in ["telnet", "tcp"] {
        let id = b.ok("term_open", json!({ "kind": kind, "host": "127.0.0.1", "port": port })).await["id"].as_i64().unwrap();
        shows(&b, id, "Username: ").await;
        b.ok("term_send", json!({ "id": id, "secret": "viewer\r" })).await;
        shows(&b, id, "viewer>").await;
        b.ok("term_close", json!({ "id": id })).await;
        assert_eq!(b.run("term_text", json!({ "id": id })).await.unwrap_err().status, 404);
    }
    let u = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let id = b.ok("term_open", json!({ "kind": "udp", "host": "127.0.0.1", "port": u.local_addr().unwrap().port(), "enter": "cr" })).await["id"].as_i64().unwrap();
    b.ok("term_send", json!({ "id": id, "secret": "PWR?\r" })).await;
    let mut x = [0; 50];
    let (n, from) = u.recv_from(&mut x).await.unwrap();
    assert_eq!(&x[..n], b"PWR?\r");
    u.send_to(b"PWR=ON\n", from).await.unwrap();
    shows(&b, id, "PWR=ON").await;

    // A pair of pretend serial ports.
    let (p1, p2) = (b.dir.join("tty1"), b.dir.join("tty2"));
    let _s = Stop(Command::new("socat").args([format!("pty,raw,echo=0,link={}", p1.display()), format!("pty,raw,echo=0,link={}", p2.display())]).spawn().unwrap());
    for _ in 0..50 { if p2.exists() { break } tokio::time::sleep(Duration::from_millis(50)).await }
    let one = b.ok("term_open", json!({ "kind": "serial", "path": p1, "baud": 115200 })).await["id"].as_i64().unwrap();
    let two = b.ok("term_open", json!({ "kind": "serial", "path": p2, "baud": 115200, "echo": false })).await["id"].as_i64().unwrap();
    b.ok("term_send", json!({ "id": one, "secret": "hello wire\r" })).await;
    shows(&b, two, "hello wire").await;
    assert!(b.run("term_open", json!({ "kind": "serial", "path": "/dev/not-there" })).await.unwrap_err().message.contains("plugged in"));
    assert_eq!(b.run("term_open", json!({ "kind": "serial", "path": p1, "parity": "strange" })).await.unwrap_err().status, 400);

    let c = b.ok("command_set", json!({ "model": "AMP-8", "name": "Power", "text": "PWR?\r" })).await;
    assert_eq!(c["commands"]["AMP-8"][0]["name"], "Power");
    assert_eq!(b.ok("command_set", json!({ "model": "AMP-8", "name": "Power" })).await["commands"], json!({}));
    assert!(b.run("term_logs", json!({ "name": "../jobs/x" })).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn ping_watch_trace_and_names() {
    if !house() { return }
    let b = Bench::new("watch");
    b.ok("watch_start", json!({ "targets": ["10.77.0.20", "10.77.0.99"], "every": 200 })).await;
    tokio::time::sleep(Duration::from_millis(2600)).await;
    let w = b.ok("watches", json!({})).await;
    let (a, c) = (&w["watches"][0], &w["watches"][1]);
    assert!(a["lost"] == 0 && a["total"].as_i64().unwrap() >= 8 && a["stats"]["middle"].as_f64().unwrap() < 50.0, "{a:#}");
    assert!(c["down"] == true && c["outages"].as_array().unwrap().len() == 1 && c["stats"]["percent"] == 100.0 && c["stats"]["middle"].is_null(), "{c:#}");
    b.ok("watch_stop", json!({ "forget": true })).await;
    assert_eq!(b.ok("watches", json!({})).await["watches"], json!([]));

    let t = b.ok("trace", json!({ "target": "10.77.0.10" })).await;
    assert_eq!((t["arrived"].as_bool(), t["hops"].as_array().unwrap().len(), t["hops"][0]["name"].as_str()), (Some(true), 1, Some("core.example")), "{t:#}");
    // Out of the house: the gateway, a router with a name, one that keeps quiet, the server.
    let mut hub = b.ctx.hub();
    let t = b.ok("trace", json!({ "target": "203.0.113.9" })).await;
    let way: Vec<(Option<&str>, &str)> = t["hops"].as_array().unwrap().iter().map(|h| (h["addresses"][0].as_str(), h["name"].as_str().unwrap())).collect();
    assert_eq!(way, [(Some("10.77.0.1"), ""), (Some("198.51.100.2"), "street-1.provider.example"), (None, ""), (Some("203.0.113.9"), "server.example")], "{t:#}");
    assert!(t["arrived"] == true && t["hops"][1]["ms"].as_array().unwrap().iter().all(|m| m.as_f64().is_some_and(|m| m < 1000.0)) && t["hops"][2]["ms"] == json!([null, null, null]), "{t:#}");
    let mut steps = 0;
    while let Ok(m) = hub.try_recv() { steps += usize::from(m.name == "net.trace") }
    assert_eq!(steps, 4, "every step is told when it is known");
    // A router that says it cannot get further.
    let mut t = b.ok("trace", json!({ "target": "203.0.113.70" })).await;
    for _ in 0..3 {
        if t["hops"][1]["refused"] == true { break }
        // It sends only a few such answers a second, and the way before this one may have used them up.
        tokio::time::sleep(Duration::from_millis(3000)).await;
        t = b.ok("trace", json!({ "target": "203.0.113.70" })).await;
    }
    assert_eq!((t["arrived"].as_bool(), t["hops"][1]["refused"].as_bool(), t["hops"].as_array().unwrap().len()), (Some(false), Some(true), 2), "{t:#}");

    let d = b.ok("dns", json!({ "name": "rack-switch.example", "servers": ["10.77.0.1", "10.77.0.2"] })).await;
    assert_eq!((d["answers"][0]["records"][0]["value"].as_str(), d["answers"][1]["error"].as_str()), (Some("10.77.0.2"), Some("It did not answer.")), "{d:#}");
    let d = b.ok("dns", json!({ "name": "10.77.0.33", "servers": ["10.77.0.1"] })).await;
    assert_eq!((d["type"].as_str(), d["answers"][0]["records"][0]["value"].as_str()), (Some("PTR"), Some("bridge.example")));
    let d = b.ok("dns", json!({ "name": "not-there.example", "servers": ["10.77.0.1"] })).await;
    assert!(d["answers"][0]["records"] == json!([]) && d["answers"][0]["code"].as_str().unwrap().contains("Non-Existent"), "{d:#}");
    assert_eq!(b.ok("dns", json!({ "name": "example", "type": "MX", "servers": ["10.77.0.1"] })).await["answers"][0]["records"][0]["value"], "10 mail.example");
    // Too long for one packet: the rest comes over TCP.
    let d = b.ok("dns", json!({ "name": "long.example", "type": "TXT", "servers": ["10.77.0.1"] })).await;
    let text = d["answers"][0]["records"][0]["value"].as_str().unwrap();
    assert!(text.len() >= 1200 && text.contains("19 made-up words"), "{} letters", text.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn small_tools() {
    if !house() { return }
    let b = Bench::new("tools");
    let r = b.ok("web_request", json!({ "url": "http://10.77.0.2/" })).await;
    assert!(r["status"] == 200 && r["body"].as_str().unwrap().contains("Rack Switch"), "{r:#}");
    let r = b.ok("web_request", json!({ "url": "https://10.77.0.42/" })).await;
    assert!(r["tls"]["trusted"] == false && r["tls"].to_string().contains("storage.example"), "{:#}", r["tls"]);

    let e = b.run("snmp_walk", json!({ "address": "10.77.0.2", "community_secret": "wrong-word" })).await.unwrap_err();
    assert!(e.message.contains("another one") && !e.message.contains("wrong-word"));
    let s = b.ok("snmp_walk", json!({ "address": "10.77.0.2", "community_secret": "example-word" })).await;
    assert_eq!((s["values"][0]["value"].as_str(), s["values"].as_array().unwrap().len()), (Some("Rack Switch 24 PoE example firmware 1.2"), 3), "{s:#}");
    let p = b.ok("switch_ports", json!({ "address": "10.77.0.2", "community_secret": "example-word" })).await;
    let ports = p["ports"].as_array().unwrap();
    let slow: Vec<&str> = ports.iter().filter(|p| p["slow"] == true).map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!((ports.len(), slow), (8, vec!["Port 3"]), "{p:#}");
    assert_eq!((ports[3]["up"].as_bool(), ports[3]["speed"].is_null()), (Some(false), true));

    // Syslog.
    let id = b.ok("listen", json!({ "kind": "udp", "port": 5514 })).await["id"].clone();
    let u = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    u.send_to(b"<134>amp: started\n", "127.0.0.1:5514").await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(b.ok("services", json!({})).await["services"][0]["heard"][0]["text"], "<134>amp: started");
    assert!(b.run("listen", json!({ "kind": "udp", "port": 5514 })).await.unwrap_err().message.contains("Another program"));
    b.ok("service_stop", json!({ "id": id })).await;
    assert_eq!(b.ok("services", json!({})).await["services"], json!([]));

    // A folder for devices.
    let d = b.dir.join("firmware");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("amp 1.2.bin"), vec![1u8; 70_000]).unwrap();
    std::fs::write(b.dir.join("private.txt"), "no").unwrap();
    b.ok("share_folder", json!({ "kind": "web", "folder": d, "port": 8088 })).await;
    let l = b.ok("web_request", json!({ "url": "http://127.0.0.1:8088/" })).await;
    assert!(l["body"].as_str().unwrap().contains("amp 1.2.bin"), "{l:#}");
    assert_eq!(b.ok("web_request", json!({ "url": "http://127.0.0.1:8088/amp%201.2.bin" })).await["size"], 70_000);
    for bad in ["/../private.txt", "/%2e%2e/private.txt", "/..%2fprivate.txt"] { assert_eq!(b.ok("web_request", json!({ "url": format!("http://127.0.0.1:8088{bad}") })).await["status"], 404, "{bad}") }
    assert_eq!(b.run("share_folder", json!({ "kind": "web", "folder": "/" })).await.unwrap_err().status, 403);
    b.ok("service_stop", json!({})).await;
    let s = b.ok("wake", json!({ "mac": "3c:52:82:10:00:40" })).await;
    assert_eq!(s["networks"][0], "eth0", "{s}");
}
