//! A virtual controller that another copy of this program started: its version is told, and it is not managed from here.
#![cfg(target_os = "linux")]
#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, Ctx, CtxConfig};
use std::path::Path;
use std::sync::OnceLock;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn reply(name: &str, text: &str) -> String {
    let method = Element::parse(text).unwrap().attr("name").unwrap().to_string();
    let body = match method.as_str() {
        "GetDirectorInfo" => format!("<directorinfo><name>{name}</name><uuid>u-4</uuid></directorinfo>"),
        "GetVersionInfo" => "<versions><version name=\"Director\" version=\"9.9.9\"/></versions>".into(),
        _ => String::new(),
    };
    format!("<c4soap name=\"{method}\" result=\"1\">{body}</c4soap>\0")
}
async fn house(name: &'static str) -> (Ctx, tlskit::Files, tempfile::TempDir) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let files = tlskit::Files::new(&format!("lab-virtual-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let mut s = tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap();
            tokio::spawn(async move {
                if std::pin::Pin::new(&mut s).accept().await.is_err() { return }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                while let Ok(n @ 1..) = s.read(&mut buf).await {
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() { if s.write_all(reply(name, &String::from_utf8(doc).unwrap()).as_bytes()).await.is_err() { return } }
                }
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    ctx.set_identity(id.clone()).unwrap();
    ctx.connect("127.0.0.1", Some(port), Some(id)).await.unwrap();
    (ctx, files, dir)
}
/// A Wine folder of the test, and in it the folder of a Director of version 9.9.9.
fn place() -> &'static Path {
    static P: OnceLock<tempfile::TempDir> = OnceLock::new();
    P.get_or_init(|| {
        let d = tempfile::tempdir().unwrap();
        for (k, sub) in [("HOME", "home"), ("WINEPREFIX", "wine")] { std::fs::create_dir_all(d.path().join(sub)).unwrap(); unsafe { std::env::set_var(k, d.path().join(sub)) } }
        d
    }).path()
}
struct Runs(std::process::Child);
impl Drop for Runs { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
/// A shell that waits for a line, with the words of a Director that something else started. It ends with the test.
fn runs() -> Runs {
    let quiet = std::process::Stdio::null;
    Runs(std::process::Command::new("/bin/sh").args(["-c", "read x", "C:\\Program Files (x86)\\Control4\\Shared\\9.9.9\\Director\\Director.exe"]).env("WINEPREFIX", place().join("wine")).stdin(std::process::Stdio::piped()).stdout(quiet()).stderr(quiet()).spawn().unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_something_else_started_is_told_with_its_version() {
    place();
    let status = |ctx: Ctx| async move { Box::pin(c4_area_lab::dispatch("virtual_status", json!({}), &ctx)).await.unwrap() };
    let (ctx, _files, _dir) = house("windows").await;
    let v = status(ctx).await;
    assert!(v["started_elsewhere"]["version"].is_null() && v["started_elsewhere"]["note"].as_str().unwrap().contains("was not started by this program"), "{v:#}");
    let _runs = runs();
    let (ctx, _files, _dir) = house("windows").await;
    let v = status(ctx).await;
    assert!(v["started_elsewhere"] == json!({ "version": "9.9.9" }) && v["running"] == false && v["started"].is_null(), "{v:#}");
    let (ctx, _files, _dir) = house("ea5").await;
    assert!(status(ctx).await["started_elsewhere"].is_null());
}

/// The program was closed and opened again, and the virtual Director still runs: starting it once more connects to it.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_start_connects_or_says_that_it_does_not() {
    place();
    let start = |ctx: Ctx| async move { Box::pin(c4_area_lab::dispatch("virtual_start", json!({}), &ctx)).await.unwrap() };
    // This very test stands in for the process that was started.
    let ours = |ctx: &Ctx, port: u16| {
        let state = json!({ "pid": std::process::id(), "exe": std::env::current_exe().unwrap(), "port": port, "version": "9.9.9", "command": null, "started_at": "" });
        std::fs::write(ctx.data_dir("lab").unwrap().join("virtual-director.json"), state.to_string()).unwrap();
    };
    let (ctx, _files, _dir) = house("windows").await;
    let port = ctx.target().unwrap().port;
    ours(&ctx, port);
    ctx.disconnect().await;
    assert!(!ctx.is_connected());
    let v = start(ctx.clone()).await;
    assert!(v["already_running"] == true && v["connected"] == true && ctx.is_connected(), "{v:#}");
    let v = start(ctx.clone()).await;
    assert!(v["connected"] == true && ctx.is_connected(), "{v:#}");
    // A real system is open: it stays open, and the answer says so.
    let (real, _files2, _dir2) = house("ea5").await;
    let at = real.target().unwrap().port;
    ours(&real, port);
    let v = start(real.clone()).await;
    assert!(v["connected"] == false && v["note"].as_str().unwrap().contains("NOT connected") && real.is_connected() && real.target().unwrap().port == at, "{v:#}");
}
