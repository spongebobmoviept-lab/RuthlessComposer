//! What is said about Control4's Director on a PC, a virtual controller, and about a locked driver (#69).
#![cfg(target_os = "linux")]
#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, Ctx, CtxConfig};
use std::path::Path;
use std::sync::OnceLock;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const LAMP: &[u8] = b"<devicedata><name>Example Lamp</name><version>7</version></devicedata>";
fn reply(name: &str, text: &str) -> String {
    let method = Element::parse(text).unwrap().attr("name").unwrap().to_string();
    let item = |id: i64, name: &str, file: &str| format!("<item><id>{id}</id><name>{name}</name><type>7</type><itemdata><config_data_file>{file}</config_data_file></itemdata><subitems/></item>");
    let items = format!("<systemitems><item><id>1</id><name>Example</name><type>1</type><itemdata/><subitems><item><id>10</id><name>Den</name><type>8</type><itemdata/><subitems>{}{}{}</subitems></item></subitems></item></systemitems>", item(81, "Siren", "siren.c4z"), item(82, "Gate", "gate.c4z"), item(83, "Lamp", "example_lamp.c4i"));
    let body = match method.as_str() {
        "GetDirectorInfo" => format!("<directorinfo><name>{name}</name><uuid>u-3</uuid></directorinfo>"),
        "GetVersionInfo" => "<versions><version name=\"Director\" version=\"9.9.9\"/></versions>".into(),
        "GetItems" => items,
        "Upload" => format!("<currentstate>{}<bindings/><event_mgr/></currentstate>", items.replace("siren.c4z", "example_lamp.c4i").replace("gate.c4z", "example_lamp.c4i")),
        // One driver whose maker locked it, and one that takes Lua.
        "SendToDevice" if text.contains("GET_STATUS") => format!("<statuses><status><name>Allow Execute</name><value>{}</value></status></statuses>", !text.contains(">81<")),
        _ => String::new(),
    };
    format!("<c4soap name=\"{method}\" result=\"1\">{body}</c4soap>\0")
}
async fn house(name: &'static str) -> (Ctx, tlskit::Files, tempfile::TempDir) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let files = tlskit::Files::new(&format!("tools-virtual-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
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
/// With as much room as the worker threads of the program have.
fn deep<F: std::future::Future<Output = ()>>(f: impl FnOnce() -> F + Send + 'static) {
    let run = || tokio::runtime::Builder::new_multi_thread().thread_stack_size(16 << 20).enable_all().build().unwrap().block_on(f());
    std::thread::Builder::new().stack_size(16 << 20).spawn(run).unwrap().join().unwrap();
}

#[test]
fn a_locked_driver_says_so_at_once() {
    deep(|| async {
        let (ctx, _files, _dir) = house("ea5").await;
        let run = |id: i64| Box::pin(c4_area_tools::dispatch("lua_run", json!({ "device_id": id, "code": "print(1)", "wait_ms": 300 }), &ctx));
        let e = run(81).await.unwrap_err();
        assert_eq!((e.code.as_str(), e.message.as_str()), ("refused", "The maker of the driver of Siren locked its Lua, so no code can be run in it. Nothing ran."));
        assert_eq!(run(82).await.unwrap()["printed"], false);
    })
}
#[test]
fn a_virtual_controller_says_what_it_does_not_have() {
    deep(|| async {
        place();
        let (ctx, _files, _dir) = house("windows").await;
        let e = Box::pin(c4_area_tools::dispatch("zigbee_nodes", json!({ "seconds": 1 }), &ctx)).await.unwrap_err();
        assert!(e.message.starts_with("This is a virtual controller") && e.message.contains("no Zigbee radio"), "{}", e.message);
        let sound = place().join("chime.wav");
        std::fs::write(&sound, b"RIFF\x24\0\0\0WAVEfmt ").unwrap();
        for (op, a) in [("announcement_files", json!({})), ("announcement_file_add", json!({ "path": sound })), ("announcement_file_remove", json!({ "name": "chime.wav" }))] {
            let e = Box::pin(c4_area_agents::dispatch(op, a, &ctx)).await.unwrap_err();
            assert!(e.message.starts_with("This is a virtual controller") && e.message.contains("no sound or picture files"), "{op}: {}", e.message);
        }
        // On a real one an error of the network stays one.
        let (ctx, _files, _dir) = house("ea5").await;
        let e = Box::pin(c4_area_agents::dispatch("announcement_files", json!({}), &ctx)).await.unwrap_err();
        assert!(!e.message.contains("virtual"), "{}", e.message);
    })
}
/// A backup of a virtual controller that another copy of this program started has its driver files, and one whose version
/// nobody can tell says that.
#[test]
fn a_backup_finds_the_drivers_of_a_virtual_controller_that_something_else_started() {
    deep(|| async {
        let etc = place().join("wine/drive_c/users/person/AppData/Roaming/Control4/9.9.9/etc/c4i");
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(etc.join("example_lamp.c4i"), LAMP).unwrap();
        async fn backup(ctx: &Ctx) -> c4_ctx::Value {
            Box::pin(c4_area_tools::dispatch("backup_start", json!({}), ctx)).await.unwrap();
            for _ in 0..600 {
                let v = Box::pin(c4_area_tools::dispatch("backup_status", json!({}), ctx)).await.unwrap();
                if v["state"] != "running" { return serde_json::from_slice(&std::fs::read(Path::new(v["folder"].as_str().unwrap()).join("00_manifest.json")).unwrap()).unwrap() }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            panic!("the backup does not end")
        }
        let kept = |d: &Path| { let mut all = vec![d.to_path_buf()]; let mut found = false; while let Some(p) = all.pop() { for e in std::fs::read_dir(p).into_iter().flatten().flatten() { if e.path().is_dir() { all.push(e.path()) } else if e.file_name() == "example_lamp.c4i" { found = std::fs::read(e.path()).unwrap() == LAMP } } } found };
        let (ctx, _files, dir) = house("windows").await;
        let v = backup(&ctx).await;
        assert!(v.to_string().contains("was not started by this program, and its version could not be seen") && !kept(dir.path()), "{v:#}");
        let _runs = runs();
        let (ctx, _files, dir) = house("windows").await;
        let v = backup(&ctx).await;
        assert!(!v.to_string().contains("could not be seen") && kept(dir.path()), "{v:#}");
    })
}
