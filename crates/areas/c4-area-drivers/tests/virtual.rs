//! The workshop and the driver files against a made-up controller on this computer: Control4's Director on a PC, which has no
//! web service and takes its drivers out of a folder (#62, #64, #65, #71).
#![cfg(target_os = "linux")]
#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, AreaError, Ctx, CtxConfig, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Everything the program would write for this person goes into one folder of the test, whoever looks for it.
fn place() -> &'static Path {
    static P: OnceLock<tempfile::TempDir> = OnceLock::new();
    P.get_or_init(|| {
        let d = tempfile::tempdir().unwrap();
        for (k, sub) in [("HOME", "home"), ("XDG_CONFIG_HOME", "home/.config"), ("WINEPREFIX", "wine"), ("C4D_DATA_DIR", "data")] {
            std::fs::create_dir_all(d.path().join(sub)).unwrap();
            unsafe { std::env::set_var(k, d.path().join(sub)) }
        }
        std::fs::create_dir_all(etc()(d.path())).unwrap();
        d
    }).path()
}
fn etc() -> fn(&Path) -> PathBuf { |p| p.join("wine/drive_c/users/person/AppData/Roaming/Control4/4.3.0/etc") }

struct Item { id: i64, parent: i64, kind: i64, name: String, file: String }
#[derive(Default)]
struct House { name: &'static str, items: Vec<Item>, next: i64, calls: Vec<String> }
impl House {
    fn xml(&self, i: &Item) -> String {
        let kids: String = self.items.iter().filter(|k| k.parent == i.id).map(|k| self.xml(k)).collect();
        format!("<item><id>{}</id><name>{}</name><type>{}</type><itemdata><config_data_file>{}</config_data_file></itemdata><subitems>{kids}</subitems></item>", i.id, i.name, i.kind, i.file)
    }
    fn add(&mut self, parent: i64, kind: i64, name: &str, file: &str) -> i64 {
        self.next += 1;
        self.items.push(Item { id: self.next, parent, kind, name: name.into(), file: file.into() });
        self.next
    }
    fn answer(&mut self, text: &str) -> String {
        let e = Element::parse(text).unwrap();
        let method = e.attr("name").unwrap_or("").to_string();
        let txt = |n: &str| e.iter("param").find(|p| p.attr("name") == Some(n)).map(|p| p.text_content().trim().to_string()).unwrap_or_default();
        let num = |n: &str| txt(n).parse::<i64>().unwrap_or(-1);
        self.calls.push(method.clone());
        let body = match method.as_str() {
            "GetDirectorInfo" => format!("<directorinfo><name>{}</name><uuid>u-1</uuid></directorinfo>", self.name),
            "GetVersionInfo" => "<versions><version name=\"Director\" version=\"4.3.0\"/></versions>".into(),
            "GetItems" => format!("<systemitems>{}</systemitems>", self.xml(&self.items[0])),
            "GetItem" => self.items.iter().find(|i| i.id == num("iditem")).map(|i| self.xml(i)).unwrap_or_default(),
            "AddItem" => self.add(num("idparent"), num("type"), &txt("name"), "").to_string(),
            // It has the driver when its file lies in the folder.
            "AddDevice" => {
                let file = [txt("c4z_name"), txt("c4i_name")].concat();
                if !etc()(place()).join("c4z").join(&file).is_file() { "<error>Unable to add device.</error>".into() } else {
                    let d = self.add(num("idparent"), 6, &txt("name"), &file);
                    format!("<devices><protocol>{d}</protocol></devices>")
                }
            }
            "RemoveItem" => { let mut gone = vec![num("iditem")]; while let Some(g) = gone.pop() { gone.extend(self.items.iter().filter(|i| i.parent == g).map(|i| i.id)); self.items.retain(|i| i.id != g) } String::new() }
            _ => String::new(),
        };
        format!("<c4soap name=\"{method}\" result=\"1\">{body}</c4soap>\0")
    }
}

struct Stage { ctx: Ctx, house: Arc<Mutex<House>>, dir: tempfile::TempDir, _files: tlskit::Files }
/// A project with nothing in it but its top, and one floor when `floor`.
async fn stage(name: &'static str, floor: bool) -> Stage {
    place();
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let files = tlskit::Files::new(&format!("drivers-virtual-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut h = House { name, next: 10, ..Default::default() };
    h.items.push(Item { id: 1, parent: 0, kind: 1, name: "Example".into(), file: String::new() });
    if floor { for (id, kind, name) in [(2, 2, "Home"), (3, 3, "House"), (4, 4, "Main")] { h.items.push(Item { id, parent: id - 1, kind, name: name.into(), file: String::new() }) } }
    let house = Arc::new(Mutex::new(h));
    let all = house.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (mut s, house) = (tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap(), all.clone());
            tokio::spawn(async move {
                if std::pin::Pin::new(&mut s).accept().await.is_err() { return }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                while let Ok(n @ 1..) = s.read(&mut buf).await {
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() { let out = house.lock().unwrap().answer(&String::from_utf8(doc).unwrap()); if s.write_all(out.as_bytes()).await.is_err() { return } }
                }
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    ctx.connect("127.0.0.1", Some(port), Some(id)).await.unwrap();
    Stage { ctx, house, dir, _files: files }
}
async fn op(ctx: &Ctx, op: &str, a: Value) -> Result<Value, AreaError> { Box::pin(c4_area_drivers::dispatch(op, a, ctx)).await }
fn offline() -> (Ctx, tempfile::TempDir) { place(); let d = tempfile::tempdir().unwrap(); (Ctx::new(CtxConfig { data_dir: d.path().to_path_buf(), ..Default::default() }), d) }
/// A small driver of our own.
async fn driver(ctx: &Ctx, name: &str) -> String { op(ctx, "workshop_new", json!({ "name": name, "maker": "Example" })).await.unwrap()["folder"].as_str().unwrap().to_string() }

/// #62: a second copy with a folder of its own does not write into the documents of the person.
#[tokio::test]
async fn new_drivers_go_where_everything_else_of_this_copy_goes() {
    let (ctx, _d) = offline();
    let f = driver(&ctx, "Stays Here").await;
    assert!(Path::new(&f).starts_with(place().join("data")) && Path::new(&f).join("driver.xml").is_file(), "{f}");
    let l = op(&ctx, "workshop_list", json!({})).await.unwrap();
    assert!(l.to_string().contains("Stays Here"), "{l:#}");
}

/// #64
#[tokio::test]
async fn a_range_that_runs_backwards_is_refused_and_found() {
    let (ctx, _d) = offline();
    let f = driver(&ctx, "Backwards").await;
    let part = |c: &str| json!({ "folder": f, "kind": "setting", "name": "Level", "type": "RANGED_INTEGER", "choices": c });
    let e = op(&ctx, "workshop_part", part("100, 0")).await.unwrap_err();
    assert!(e.status == 400 && e.message.contains("The smallest value comes first"), "{}", e.message);
    op(&ctx, "workshop_part", part("0, 100")).await.unwrap();
    let bad = |v: &Value| v["issues"].as_array().unwrap_or_else(|| panic!("{v:#}")).iter().filter(|i| i["bad"] == true).map(|i| i["text"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(bad(&op(&ctx, "workshop_check", json!({ "folder": f })).await.unwrap()), Vec::<String>::new());
    // Written into the file by hand.
    let x = Path::new(&f).join("driver.xml");
    let t = std::fs::read_to_string(&x).unwrap();
    let back = t.replace("<minimum>0</minimum>", "<minimum>100</minimum>").replacen("<maximum>100</maximum>", "<maximum>0</maximum>", 1);
    assert_ne!(t, back);
    std::fs::write(&x, back).unwrap();
    let b = bad(&op(&ctx, "workshop_check", json!({ "folder": f })).await.unwrap());
    assert!(b.len() == 1 && b[0].contains("\"Level\" goes from 100 to 0"), "{b:?}");
}

/// #65
#[tokio::test]
async fn a_function_nobody_knows_is_named() {
    let (ctx, _d) = offline();
    let f = driver(&ctx, "Misspelt").await;
    let v = op(&ctx, "workshop_try", json!({ "folder": f })).await.unwrap();
    assert!(v["ok"] == true && v["warning"].is_null() && v["not_known"] == json!([]), "{v:#}");
    let l = Path::new(&f).join("driver.lua");
    std::fs::write(&l, std::fs::read_to_string(&l).unwrap() + "\nC4:NoSuchThing(\"x\")\n").unwrap();
    let v = op(&ctx, "workshop_try", json!({ "folder": f })).await.unwrap();
    assert_eq!(v["not_known"], json!(["NoSuchThing"]), "{v:#}");
    assert!(v["warning"].as_str().unwrap().contains("does not know this function: C4:NoSuchThing"), "{}", v["warning"]);
}

/// #71, and a virtual controller that something else started.
#[test]
fn a_driver_is_tried_on_a_virtual_controller() {
    // With as much room as the worker threads of the program have.
    let run = || tokio::runtime::Builder::new_multi_thread().thread_stack_size(16 << 20).enable_all().build().unwrap().block_on(tried_on_a_virtual_controller());
    std::thread::Builder::new().stack_size(16 << 20).spawn(run).unwrap().join().unwrap();
}
async fn tried_on_a_virtual_controller() {
    let s = stage("windows", false).await;
    let f = driver(&s.ctx, "Porch Fan").await;
    let there = || std::fs::read_dir(etc()(place()).join("c4z")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
    // Nobody can say which version it is: said so, and nothing is put anywhere.
    let e = op(&s.ctx, "workshop_test", json!({ "folder": f, "confirm": true })).await.unwrap_err();
    assert!(e.message.contains("was not started by this program, and its version could not be seen"), "{}", e.message);
    assert!(there().is_empty() && s.house.lock().unwrap().items.len() == 1);

    // Another copy of this program started it: it runs from the folder of its version.
    let exe = place().join("Control4/Shared/4.3.0/Director/Director.exe");
    struct Runs(std::process::Child);
    impl Drop for Runs { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
    // A shell that waits for a line, with the words of the Director. It ends with the test.
    let run = |wine: &Path| Runs(std::process::Command::new("/bin/sh").args(["-c", "read x"]).arg(&exe).env("WINEPREFIX", wine).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap());
    // One in another Wine folder has its files there.
    let other = run(&place().join("other"));
    let s = stage("windows", false).await;
    assert!(op(&s.ctx, "controller_files", json!({})).await.unwrap_err().message.contains("could not be seen"));
    drop(other);
    let _runs = run(&place().join("wine"));
    let s = stage("windows", false).await;

    // Look Only holds for the folder as it does for the wire.
    s.ctx.set_read_only(true).unwrap();
    assert_eq!(op(&s.ctx, "workshop_test", json!({ "folder": f, "confirm": true })).await.unwrap_err().code, "read_only");
    assert!(there().is_empty());
    s.ctx.set_read_only(false).unwrap();

    let v = op(&s.ctx, "workshop_test", json!({ "folder": f, "confirm": true })).await.unwrap_or_else(|e| panic!("{} [{}]", e.message, e.code));
    assert!(v["added"] == true && v["cleaned_up"] == true, "{v:#}");
    let file = there();
    assert!(file.len() == 1 && file[0].ends_with(".c4z"), "{file:?}");
    assert_eq!(s.house.lock().unwrap().items.len(), 1);

    // In a project with a floor it can be placed, is in the list, and goes away again.
    let s = stage("windows", true).await;
    let v = op(&s.ctx, "workshop_place", json!({ "folder": f, "confirm": true })).await.unwrap_or_else(|e| panic!("{} [{}]", e.message, e.code));
    assert!(v["id"].as_i64().is_some() && v["again"] == false, "{v:#}");
    let l = op(&s.ctx, "controller_files", json!({})).await.unwrap();
    assert!(l.to_string().contains(&file[0]), "{l:#}");
    op(&s.ctx, "workshop_unplace", json!({ "id": v["id"], "room": v["room_made"], "confirm": true })).await.unwrap();
    let r = op(&s.ctx, "uninstall", json!({ "file": file[0], "confirm": true })).await.unwrap_or_else(|e| panic!("{} [{}]", e.message, e.code));
    assert!(r["removed"] == true && there().is_empty(), "{r:#}");
    assert_eq!(s.house.lock().unwrap().items.len(), 4);

    // A real controller is never served from a folder of this computer.
    let s = stage("ea5", true).await;
    assert_eq!(op(&s.ctx, "workshop_place", json!({ "folder": f, "confirm": true })).await.unwrap_err().code, "file_service");
    assert!(there().is_empty());

    // The note of this program is enough where the running one cannot be seen.
    drop(_runs);
    let s = stage("windows", true).await;
    std::fs::create_dir_all(s.dir.path().join("lab")).unwrap();
    std::fs::write(s.dir.path().join("lab/virtual-director.json"), r#"{"version":"4.3.0"}"#).unwrap();
    op(&s.ctx, "workshop_place", json!({ "folder": f, "confirm": true })).await.unwrap_or_else(|e| panic!("{} [{}]", e.message, e.code));
    assert_eq!(there(), file);
}
