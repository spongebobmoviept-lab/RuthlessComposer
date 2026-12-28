//! An AI joins the program a person has open: a stand-in Director (real TLS on 127.0.0.1), the
//! program's side in this process, and the real `c4-mcp` binary as an MCP client starts it.
#![cfg(all(unix, feature = "area-system", feature = "area-agents"))]

use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{AiAccess, Ctx, CtxConfig, Program, Target};
use c4_mcp::{join, Options, Server};
use openssl::asn1::Asn1Time;
use openssl::bn::{BigNum, MsbOption};
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::ssl::{Ssl, SslContext, SslMethod, SslVerifyMode};
use openssl::x509::{X509NameBuilder, X509};
use serde_json::{json, Value};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

fn make_cert(common_name: &str) -> (X509, PKey<Private>) {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut name = X509NameBuilder::new().unwrap();
    name.append_entry_by_text("CN", common_name).unwrap();
    let name = name.build();
    let mut b = X509::builder().unwrap();
    b.set_version(2).unwrap();
    let mut serial = BigNum::new().unwrap();
    serial.rand(64, MsbOption::MAYBE_ZERO, false).unwrap();
    b.set_serial_number(&serial.to_asn1_integer().unwrap()).unwrap();
    b.set_subject_name(&name).unwrap();
    b.set_issuer_name(&name).unwrap();
    b.set_pubkey(&key).unwrap();
    b.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
    b.set_not_after(&Asn1Time::days_from_now(2).unwrap()).unwrap();
    b.sign(&key, MessageDigest::sha256()).unwrap();
    (b.build(), key)
}


/// One room whose name can be changed. Keeps the methods it was asked.
#[derive(Default)]
struct House {
    name: Mutex<String>,
    calls: Mutex<Vec<String>>,
    /// Says yes to a restore and does nothing, as Director does with what it does not understand.
    deaf: std::sync::atomic::AtomicBool,
}

impl House {
    fn answer(&self, doc: &str) -> String {
        let root = Element::parse(doc).unwrap();
        let method = root.attr("name").unwrap_or("").to_string();
        let param = |n: &str| root.iter("param").find(|p| p.attr("name") == Some(n)).map(|p| p.text.clone()).unwrap_or_default();
        self.calls.lock().unwrap().push(method.clone());
        let body = match method.as_str() {
            "GetItems" => format!(
                "<systemitems><item><id>1</id><name>Example Project</name><type>1</type><subitems><item><id>10</id><name>{}</name><type>8</type></item></subitems></item></systemitems>",
                self.name.lock().unwrap()
            ),
            "GetItem" => format!(
                "<systemitems><item><id>10</id><name>{}</name><type>8</type><itemdata/></item></systemitems>",
                self.name.lock().unwrap()
            ),
            "GetDirectorInfo" => "<directorinfo><name>Example</name><uuid>example-uuid</uuid><devId>0</devId></directorinfo>".into(),
            "GetVersionInfo" => "<versions><version name=\"Director\" version=\"4.3.0\" buildtype=\"\" builddate=\"\" buildtime=\"\"/></versions>".into(),
            "Upload" => format!("<currentstate><systemitems><item><id>1</id><name>Example Project</name><type>1</type><subitems><item><id>10</id><name>{}</name><type>8</type></item></subitems></item></systemitems></currentstate>", self.name.lock().unwrap()),
            "Download" => {
                let room = root.iter("item").find(|i| i.child_text("id") == Some("10")).unwrap();
                if !self.deaf.load(std::sync::atomic::Ordering::Relaxed) {
                    *self.name.lock().unwrap() = room.child_text("name").unwrap().to_string();
                }
                "<success/>".into()
            }
            "EditItemName" => {
                *self.name.lock().unwrap() = param("name");
                "<success/>".into()
            }
            _ => "<success/>".into(),
        };
        format!("<c4soap name=\"{method}\" result=\"1\">{body}</c4soap>\0")
    }
    fn edits(&self) -> usize {
        self.calls.lock().unwrap().iter().filter(|c| *c == "EditItemName").count()
    }
    fn name(&self) -> String {
        self.name.lock().unwrap().clone()
    }
}

async fn director(house: Arc<House>) -> u16 {
    let (cert, key) = make_cert("test-director");
    let mut b = SslContext::builder(SslMethod::tls_server()).unwrap();
    b.set_certificate(&cert).unwrap();
    b.set_private_key(&key).unwrap();
    b.set_verify_callback(SslVerifyMode::PEER | SslVerifyMode::FAIL_IF_NO_PEER_CERT, |_, _| true);
    let tls = b.build();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (tls, house) = (tls.clone(), house.clone());
            tokio::spawn(async move {
                let mut s = tokio_openssl::SslStream::new(Ssl::new(&tls).unwrap(), tcp).unwrap();
                if Pin::new(&mut s).accept().await.is_err() {
                    return;
                }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 16384]);
                while let Ok(n @ 1..) = s.read(&mut buf).await {
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() {
                        let reply = house.answer(&String::from_utf8_lossy(&doc));
                        if s.write_all(reply.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }
    });
    port
}

struct Client {
    child: Child,
    to: ChildStdin,
    from: Lines<BufReader<ChildStdout>>,
    id: i64,
}

impl Client {
    fn start(dir: &std::path::Path, args: &[&str]) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_c4-mcp"))
            .args(args)
            .env_clear()
            .env("COMPOSER_SOCKET", dir.join("run/ai.sock"))
            .env("C4D_DATA_DIR", dir.join("own-data"))
            .env("HOME", dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        Client { to: child.stdin.take().unwrap(), from: BufReader::new(child.stdout.take().unwrap()).lines(), child, id: 0 }
    }
    async fn ask(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let m = json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params });
        self.to.write_all(format!("{m}\n").as_bytes()).await.unwrap();
        loop {
            let l = tokio::time::timeout(Duration::from_secs(20), self.from.next_line()).await.expect("an answer in time").unwrap().unwrap();
            let v: Value = serde_json::from_str(&l).unwrap();
            if v["id"] == self.id {
                return v;
            }
            assert!(v["id"].is_null(), "an answer nobody asked for: {v}");
        }
    }
    /// The JSON a tool answers, or its error text.
    async fn tool(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let r = self.ask("tools/call", json!({ "name": name, "arguments": args })).await;
        let text = r["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
        if r["result"]["isError"] == true {
            Err(text)
        } else {
            Ok(serde_json::from_str(&text).unwrap())
        }
    }
}

struct App {
    dir: tempfile::TempDir,
    house: Arc<House>,
    ctx: Ctx,
    stop: tokio::sync::watch::Sender<bool>,
}

async fn app() -> App {
    let dir = tempfile::tempdir().unwrap();
    let house = Arc::new(House::default());
    *house.name.lock().unwrap() = "Den".into();
    let port = director(house.clone()).await;
    let (cert, key) = make_cert("Composer_test_client");
    let (c, k) = (dir.path().join("c.pem"), dir.path().join("k.pem"));
    std::fs::write(&c, cert.to_pem().unwrap()).unwrap();
    std::fs::write(&k, key.private_key_to_pem_pkcs8().unwrap()).unwrap();
    let ctx = Ctx::new(CtxConfig {
        target: Some(Target { host: "127.0.0.1".into(), port, identity: Identity::new(&c, &k) }),
        data_dir: dir.path().join("data"),
        ..CtxConfig::default()
    });
    let program = Program::new(ctx.clone(), vec![c4_ctx::op_set!(c4_area_system), c4_ctx::op_set!(c4_area_agents)]);
    let server = Server::for_program(program, Options::default());
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let sock = dir.path().join("run/ai.sock");
    tokio::spawn({
        let sock = sock.clone();
        async move { join::serve(server, &sock, stopped).await.unwrap() }
    });
    for _ in 0..100 {
        if sock.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    App { dir, house, ctx, stop }
}

fn hello() -> Value {
    json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test-ai", "version": "1" } })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ai_works_in_the_open_program_and_follows_the_switch() {
    use std::os::unix::fs::PermissionsExt;
    // The one log of this process: what c4-core reports goes in too.
    c4_ctx::log::install();
    let a = app().await;
    let mode = |p: &str| std::fs::metadata(a.dir.path().join(p)).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode("run"), mode("run/ai.sock")), (0o700, 0o600));

    let mut c = Client::start(a.dir.path(), &[]);
    c.ask("initialize", hello()).await;
    assert_eq!(a.ctx.ai_clients()[0].name, "test-ai");
    let list = c.ask("tools/list", json!({})).await;
    assert!(list["result"]["tools"].as_array().unwrap().len() < 25, "a short list");

    // Look only is the default: reading works, in the session of the program.
    let r = c.tool("list_items", json!({})).await.unwrap();
    assert!(r.to_string().contains("Den"));
    assert!(a.ctx.is_connected());
    let s = c.tool("c4_status", json!({})).await.unwrap();
    assert_eq!(s["server"]["inside_the_program"], true);
    assert_eq!(s["server"]["you_may"], "look only");
    let rename = json!({ "area": "system", "op": "rename", "args": { "id": 10, "name": "Study" } });
    let e = c.tool("c4_call", rename.clone()).await.unwrap_err();
    assert!(e.contains("[read_only]"), "{e}");
    let e = c.tool("disconnect", json!({})).await.unwrap_err();
    assert!(e.contains("[read_only]"), "{e}");
    // It cannot give itself more.
    let e = c.tool("c4_call", json!({ "area": "session", "op": "ai_access", "args": { "access": "change" } })).await.unwrap_err();
    assert!(e.contains("not allowed") || e.contains("Only a person"), "{e}");

    // The person allows changes: it works at once.
    a.ctx.set_ai_access(AiAccess::Change).unwrap();
    let e = c.tool("c4_call", json!({ "area": "session", "op": "ai_access", "args": { "access": "change" } })).await.unwrap_err();
    assert!(e.contains("[person_only]"), "{e}");
    let start = c.tool("c4_changes", json!({})).await.unwrap()["marker"].as_str().unwrap().to_string();
    let mark = c.tool("log_mark", json!({ "text": "start" })).await.unwrap()["mark"].clone();

    // Practice: says what would be sent, sends nothing.
    let mut dry = rename.clone();
    dry["dry_run"] = json!(true);
    let r = c.tool("c4_call", dry).await.unwrap();
    assert_eq!(r["first_change"]["call"], "EditItemName", "{r}");
    let r = c.tool("edit_item_name", json!({ "id_item": 10, "name": "Study", "dry_run": true })).await.unwrap();
    assert_eq!(r["first_change"]["call"], "EditItemName", "{r}");
    // The largest area, on an ordinary worker stack.
    let add = json!({ "area": "agents", "op": "variable_add", "args": { "name": "x", "type": 1 }, "dry_run": true });
    let r = c.tool("c4_call", add).await;
    assert!(r.as_ref().is_ok_and(|r| r["first_change"]["call"] == "AddVariable"), "{r:?}");
    assert_eq!((a.house.edits(), a.house.name().as_str()), (0, "Den"));

    // For real, then back; the undo list is the program's.
    let r = c.tool("c4_call", rename).await.unwrap();
    assert_eq!(r["name"], "Study");
    assert_eq!(a.house.name(), "Study");
    let step = a.ctx.undo().next_undo().expect("one step");
    assert!(step.by_ai && step.title.contains("Study"), "{step:?}");
    let ch = c.tool("c4_changes", json!({ "since": start })).await.unwrap();
    assert!(ch.to_string().contains("system/rename"), "{ch}");
    c.tool("c4_undo", json!({})).await.unwrap();
    assert_eq!(a.house.name(), "Den");
    assert!(a.ctx.undo().next_undo().is_none());

    // Many at once: refused as a whole when a step cannot work, one undo step when it does.
    let step = |n: &str| json!({ "area": "system", "op": "rename", "args": { "id": 10, "name": n } });
    let e = c.tool("c4_batch", json!({ "steps": [step("One"), { "area": "system", "op": "renam", "args": {} }] })).await.unwrap_err();
    assert!(e.contains("system/rename"), "{e}");
    assert_eq!(a.house.name(), "Den");
    let third = json!({ "area": "system", "op": "rename", "args": { "id": "$1.id", "name": "Three" } });
    let r = c.tool("c4_batch", json!({ "steps": [step("One"), step("Two"), third] })).await.unwrap();
    assert_eq!((r["done"].as_i64(), a.house.name().as_str()), (Some(3), "Three"));
    c.tool("c4_undo", json!({})).await.unwrap();
    assert_eq!(a.house.name(), "Den");
    let bad = json!({ "area": "system", "op": "rename", "args": { "id": 999, "name": "x" } });
    let e = c.tool("c4_batch", json!({ "steps": [step("One"), bad, step("Two")] })).await.unwrap_err();
    assert!(e.contains("Step 2"), "{e}");
    assert_eq!(a.house.name(), "One");
    c.tool("c4_undo", json!({})).await.unwrap();
    assert_eq!(a.house.name(), "Den");

    // The log has the AI's call and what it sent, with one number for both.
    let l = c.tool("log_read", json!({ "since": mark, "text": "EditItemName" })).await.unwrap();
    // The log belongs to the whole program: the other tests of this file write into it at the same time.
    let sent = l["entries"].as_array().unwrap().iter().find(|e| e["text"].as_str().is_some_and(|t| t.contains("name=Study"))).unwrap_or_else(|| panic!("{l}"));
    assert_eq!(sent["source"].as_str().unwrap().to_lowercase(), "director", "{l}");
    let l = c.tool("log_read", json!({ "since": mark, "source": "mcp", "text": "rename" })).await.unwrap();
    assert!(l["entries"].as_array().unwrap().iter().any(|e| e["cause"] == sent["cause"] && e["area"] == "system"), "{l}\n{sent}");
    let l = c.tool("log_errors", json!({ "since": mark })).await.unwrap();
    assert!(l["errors"].as_array().unwrap().iter().any(|e| e["last"]["op"] == "rename"), "{l}");

    // The system is marked look only: refused in the core, whatever the switch says.
    let edits = a.house.edits();
    a.ctx.set_read_only(true).unwrap();
    let e = c.tool("c4_call", step("No")).await.unwrap_err();
    assert!(e.contains("[read_only]"), "{e}");
    let e = c.tool("edit_item_name", json!({ "id_item": 10, "name": "No", "confirm_write": true })).await.unwrap_err();
    assert!(e.contains("[read_only]"), "{e}");
    let e = a.ctx.director().await.unwrap().edit_item_name(10, "No").await.unwrap_err();
    assert!(matches!(e, c4_ctx::c4_core::Error::ReadOnly { .. }));
    assert_eq!(a.house.edits(), edits);
    // Remembered for this system: also after a new connection.
    a.ctx.reconnect().await.unwrap();
    assert!(a.ctx.is_read_only());
    a.ctx.set_read_only(false).unwrap();

    // Switched off: nothing at all.
    a.ctx.set_ai_access(AiAccess::Off).unwrap();
    let e = c.tool("list_items", json!({})).await.unwrap_err();
    assert!(e.contains("[ai_off]"), "{e}");

    // The program closes: the AI is answered all the same, without a system.
    a.stop.send(true).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!a.dir.path().join("run/ai.sock").exists());
    let s = c.tool("c4_status", json!({})).await.unwrap();
    assert_eq!(s["server"]["inside_the_program"], false);
    assert_eq!(s["server"]["you_may"], "look only");
    assert!(!a.ctx.ai_clients()[0].connected);

    drop(c.to);
    let ended = tokio::time::timeout(Duration::from_secs(10), c.child.wait()).await.expect("it ends with its client").unwrap();
    assert!(ended.success());
    a.ctx.disconnect().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn it_moves_over_when_the_program_is_opened_later() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Client::start(dir.path(), &[]);
    c.ask("initialize", hello()).await;
    assert_eq!(c.tool("c4_status", json!({})).await.unwrap()["server"]["inside_the_program"], false);

    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().join("data"), ..CtxConfig::default() });
    let server = Server::for_program(Program::new(ctx.clone(), vec![]), Options::default());
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let sock = dir.path().join("run/ai.sock");
    let host = tokio::spawn({
        let sock = sock.clone();
        async move { join::serve(server, &sock, stopped).await }
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(c.tool("c4_status", json!({})).await.unwrap()["server"]["inside_the_program"], true);
    assert_eq!(ctx.ai_clients()[0].name, "test-ai", "it said hello again by itself");

    // A second program does not take the socket away.
    let second = Server::for_program(Program::new(ctx.clone(), vec![]), Options::default());
    let e = join::serve(second, &sock, tokio::sync::watch::channel(false).1).await.unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse);
    stop.send(true).unwrap();
    host.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_goes_out_and_comes_back() {
    let a = app().await;
    a.ctx.set_ai_access(AiAccess::Change).unwrap();
    let mut c = Client::start(a.dir.path(), &[]);
    let op = |op: &str, args: Value| json!({ "area": "session", "op": op, "args": args });
    let out = c.tool("c4_call", op("project_export", json!({}))).await.unwrap();
    assert_eq!(out["items"], 2);
    c.tool("c4_call", json!({ "area": "system", "op": "rename", "args": { "id": 10, "name": "Study" } })).await.unwrap();

    let back = op("project_restore", json!({ "file": out["file"] }));
    let e = c.tool("c4_call", back.clone()).await.unwrap_err();
    assert!(e.contains("[needs_confirmation]") && e.contains("whole project"), "{e}");
    let mut dry = back.clone();
    dry["dry_run"] = json!(true);
    let r = c.tool("c4_call", dry).await.unwrap();
    assert_eq!(r["first_change"]["call"], "Download", "{r}");
    assert_eq!(a.house.name(), "Study");

    let mut yes = back.clone();
    yes["confirm"] = json!(true);
    let r = c.tool("c4_call", yes.clone()).await.unwrap();
    assert_eq!((r["restored"].as_bool(), a.house.name().as_str()), (Some(true), "Den"));
    // What was there is kept, readable by this user only.
    let kept = r["before"].as_str().unwrap();
    assert!(std::fs::read_to_string(kept).unwrap().contains("Study"));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(kept).unwrap().permissions().mode() & 0o777, 0o600);

    // A controller that says yes and does nothing is caught.
    *a.house.name.lock().unwrap() = "Other".into();
    a.house.deaf.store(true, std::sync::atomic::Ordering::Relaxed);
    c.id += 1;
    let m = json!({ "jsonrpc": "2.0", "id": c.id, "method": "tools/call", "params": { "name": "c4_call", "arguments": yes } });
    c.to.write_all(format!("{m}\n").as_bytes()).await.unwrap();
    let l = tokio::time::timeout(Duration::from_secs(60), c.from.next_line()).await.expect("in time").unwrap().unwrap();
    assert!(l.contains("[not_confirmed]") && l.contains("10 Den"), "{l}");
    a.stop.send(true).unwrap();
    a.ctx.disconnect().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ai_that_composer_started_reaches_the_tools_of_the_window() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let d = tempfile::tempdir().unwrap();
    let tool = c4_ai::Tool::new("rooms", "The rooms", json!({ "type": "object" }), |_| async { Ok(json!(["Den"])) });
    let door = c4_ai::door::open(d.path().join("door.json"), vec![tool]).await.unwrap();
    let start = |file: &std::path::Path| {
        tokio::process::Command::new(env!("CARGO_BIN_EXE_c4-mcp")).arg("--door").arg(file).env_clear().env("HOME", d.path())
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true).spawn().unwrap()
    };
    let mut child = start(&door.file);
    child.stdin.take().unwrap().write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"rooms\",\"arguments\":{}}}\n").await.unwrap();
    let mut out = String::new();
    child.stdout.take().unwrap().read_to_string(&mut out).await.unwrap();
    assert!(child.wait().await.unwrap().success());
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["result"]["content"][0]["text"], "[\"Den\"]");
    // The window is closed: it ends and says why.
    let file = door.file.clone();
    drop(door);
    assert!(!start(&file).wait().await.unwrap().success());
}

/// An AI that connects look only does so for its own connection. The person who opens the system afterwards can change
/// everything, and what a person marked stays marked whatever an AI does.
#[tokio::test(flavor = "multi_thread")]
async fn look_only_from_an_ai_ends_with_its_connection() {
    let a = app().await;
    a.ctx.set_ai_access(AiAccess::Change).unwrap();
    let mut c = Client::start(a.dir.path(), &[]);
    c.ask("initialize", hello()).await;
    let port = a.ctx.target().unwrap().port;
    let marked = || a.ctx.systems().list().unwrap().iter().any(|s| s.read_only);
    let at = json!({ "host": "127.0.0.1", "port": port, "look_only": true });
    for (tool, args) in [("connect", at.clone()), ("c4_call", json!({ "area": "session", "op": "connect", "args": at }))] {
        let r = c.tool(tool, args).await.unwrap_or_else(|e| panic!("{tool}: {e}"));
        assert!(a.ctx.is_read_only() && a.ctx.status()["look_only_now"] == true, "{tool}: {r}");
        assert!(!marked(), "{tool}: it is written down for the person");
        // It holds when the line breaks and comes back.
        a.ctx.reconnect().await.unwrap();
        assert!(a.ctx.is_read_only(), "{tool}");
        let e = a.ctx.director().await.unwrap().edit_item_name(10, "No").await.unwrap_err();
        assert!(matches!(e, c4_ctx::c4_core::Error::ReadOnly { .. }), "{tool}");
        // The person opens the system again: nothing is left of it.
        a.ctx.connect("127.0.0.1", Some(port), None).await.unwrap();
        assert!(!a.ctx.is_read_only() && a.ctx.status()["look_only_now"] == false && !marked(), "{tool}");
    }
    // The open system, and the person allows changes again.
    c.tool("c4_call", json!({ "area": "session", "op": "look_only", "args": {} })).await.unwrap();
    assert!(a.ctx.is_read_only() && !marked());
    a.ctx.set_read_only(false).unwrap();
    a.ctx.reconnect().await.unwrap();
    assert!(!a.ctx.is_read_only());
    // A connection that does not come about leaves nothing for the next one.
    let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    c.tool("connect", json!({ "host": "127.0.0.1", "port": gone, "look_only": true })).await.unwrap_err();
    assert!(a.ctx.systems().is_read_only("", "127.0.0.1") && !marked(), "the next try at it would not be look only");
    a.ctx.connect("127.0.0.1", Some(port), None).await.unwrap();
    assert!(!a.ctx.is_read_only() && !marked());
    // A space behind the address does not lose it.
    c.tool("connect", json!({ "host": "127.0.0.1 ", "port": port, "look_only": true })).await.unwrap();
    assert!(a.ctx.is_read_only() && !marked());
    a.ctx.connect("127.0.0.1", Some(port), None).await.unwrap();
    // What a person marked stays, also when an AI connects without a word about it.
    a.ctx.set_read_only(true).unwrap();
    c.tool("connect", json!({ "host": "127.0.0.1", "port": port })).await.unwrap();
    assert!(a.ctx.is_read_only() && marked());
}
