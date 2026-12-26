//! What a sealed controller cannot show: one that is registered, and one with a Zigbee radio. Against a made-up Director
//! on this computer; nothing here reaches a real one, or Control4.

#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, Ctx, CtxConfig, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// `leads`: the controller with the mesh. `refuses`: what MoveMesh answers instead of moving. `other`: it makes a new mesh.
#[derive(Default)]
struct House { registered: bool, leads: i64, refuses: String, other: bool, got: Vec<String> }
type Shared = Arc<Mutex<House>>;

fn reply(h: &Shared, text: &str) -> String {
    let root = Element::parse(text).unwrap();
    let name = root.attr("name").unwrap().to_string();
    let mut h = h.lock().unwrap();
    h.got.push(text.to_string());
    let param = |n: &str| root.children_named("param").find(|p| p.attr("name") == Some(n)).and_then(|p| p.text.trim().parse::<i64>().ok()).unwrap_or(0);
    let mut after = String::new();
    let controller = |id: i64, file: &str| format!("<item><id>{id}</id><name>Controller {id}</name><type>6</type><itemdata><config_data_file>control4_{file}.c4i</config_data_file></itemdata><subitems><item><id>{}</id><name>Controller {id}</name><type>7</type><itemdata><config_data_file>controller.c4i</config_data_file></itemdata></item></subitems></item>", id + 1);
    let body = match name.as_str() {
        "GetCommonName" => "control4_test_000FFF000001".into(),
        "GetDirectorInfo" => "<directorinfo><name>control4_test</name><uuid>u1</uuid><devId>10</devId></directorinfo>".into(),
        "GetVersionInfo" => "<versions><version name=\"Director\" version=\"3.4.2.709892-res\"/></versions>".into(),
        "GetItems" => format!("<systemitems><item><id>1</id><name>Lake House</name><type>1</type><subitems>{}{}<item><id>100117</id><name>Remote Access</name><type>9</type></item></subitems></item></systemitems>", controller(10, "ea3"), controller(20, "ea5")),
        "SendToDeviceAsync" if text.contains("GetState") => return format!("<c4soap async=\"1\" name=\"OnDataToUI\" result=\"0\"><param name=\"iddevice\" type=\"ulong\">100117</param><param name=\"data\" type=\"xml\"><GetState><Status>Connected</Status><ClientSideCertExists>{}</ClientSideCertExists><GetServiceList/></GetState></param></c4soap>\0", h.registered),
        "SendToDevice" => {
            let mine = h.leads == param("iddevice");
            if text.contains("GET_ZIGBEE3_CAPABLE") { "<capable mqtt=\"false\">0</capable>".into() }
            else if text.contains("GET_ZAP_IS_COORDINATOR_EX") { format!("<coordinator>{}</coordinator>", i32::from(mine)) }
            else if text.contains("GET_ZSERVER_USER_STATE_EX") { format!("<zserver2>{}</zserver2>", if mine { "Running" } else { "Not Running" }) }
            else { String::new() }
        }
        "GetZigbeeMeshInfo" => {
            let id = param("iddevice");
            after = format!("<c4soap async=\"1\" name=\"OnZigbeeMeshChanged\" result=\"0\"><param name=\"id\" type=\"ulong\">{id}</param><param name=\"mesh\" type=\"xml\"><mesh_info><panid_>{}</panid_></mesh_info></param></c4soap>\0", if h.other && id == 20 { 999 } else { 4660 });
            String::new()
        }
        "MoveMesh" => {
            if h.refuses.is_empty() && h.leads == param("id_old_coordinator") { h.leads = param("id_new_coordinator") }
            h.refuses.clone()
        }
        _ => String::new(),
    };
    format!("<c4soap name=\"{name}\" result=\"1\">{body}</c4soap>\0{after}")
}

struct Stage { ctx: Ctx, house: Shared, dir: tempfile::TempDir, port: u16, _files: tlskit::Files }
/// One at a time: a program does one move at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn stage(tag: &str, house: House) -> Stage {
    let house = Arc::new(Mutex::new(house));
    let files = tlskit::Files::new(&format!("migrate-{tag}"));
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let h = house.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let mut s = tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap();
            let h = h.clone();
            tokio::spawn(async move {
                if std::pin::Pin::new(&mut s).accept().await.is_err() { return }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                while let Ok(n @ 1..) = s.read(&mut buf).await {
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() {
                        let out = reply(&h, &String::from_utf8(doc).unwrap());
                        if s.write_all(out.as_bytes()).await.is_err() { return }
                    }
                }
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    ctx.connect("127.0.0.1", Some(port), Some(id)).await.unwrap();
    Stage { ctx, house, dir, port, _files: files }
}
impl Stage {
    /// A move that has come as far as these steps.
    fn at(&self, steps: &[&str], more: Value) {
        let side = |id: i64, address: &str, uuid: &str| json!({ "id": id, "name": format!("Controller {id}"), "model": "EA-3", "kind": "ea3", "address": address, "version": "3.4.2", "main": id == 10, "uuid": uuid });
        let mut v = json!({ "id": "t", "project": "Lake House", "old": side(10, "127.0.0.1", "u1"), "new": side(20, "192.0.2.20", ""), "host": "127.0.0.1", "port": self.port, "moves": { "project": false, "wires": false, "zigbee": true }, "is": "failed",
            "steps": steps.iter().map(|k| json!({ "key": k, "title": k, "does": "", "is": "waiting" })).collect::<Vec<_>>(), "back": [], "wires": [], "alone": [], "warnings": [], "mesh": "classic", "mesh_moved": false,
            "backup": "", "file": "", "was_registered": false, "cleared": false, "filled": false, "off_old": [], "on_new": [], "broker_was": null, "wait": 1, "began": "", "ended": "", "report": "" });
        for (k, x) in more.as_object().unwrap() { v[k] = x.clone() }
        std::fs::create_dir_all(self.dir.path().join("migrate")).unwrap();
        std::fs::write(self.dir.path().join("migrate/current.json"), v.to_string()).unwrap();
    }
    async fn run(&self, op: &str, args: Value) -> Value {
        c4_area_migrate::dispatch(op, args, &self.ctx).await.unwrap();
        loop {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let v = c4_area_migrate::dispatch("status", json!({}), &self.ctx).await.unwrap();
            if v["running"] == false { return v }
        }
    }
    fn sent(&self, what: &str) -> usize { self.house.lock().unwrap().got.iter().filter(|t| t.contains(what)).count() }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_registered_controller_is_left_to_the_person_and_nothing_is_sent_about_it() {
    let _turn = TURN.lock().await;
    let s = stage("account", House { registered: true, ..Default::default() }).await;
    s.at(&["unregister"], json!({}));
    let v = s.run("resume", json!({ "confirm": true })).await;
    assert_eq!((&v["state"], &v["steps"][0]["is"]), (&json!("asks"), &json!("asks")), "{v:#}");
    assert!(v["next"].as_str().unwrap().contains("Unregister Controller 10 now"));
    // Continue without having done it asks again.
    assert_eq!(s.run("resume", json!({ "confirm": true })).await["state"], "asks");
    s.house.lock().unwrap().registered = false;
    let v = s.run("resume", json!({ "confirm": true })).await;
    assert_eq!((&v["state"], &v["steps"][0]["is"]), (&json!("done"), &json!("done")), "{v:#}");
    assert_eq!(s.sent("RemoveCert") + s.sent("GenerateCert") + s.sent("CheckIn"), 0);
    // It knows that the old one has to be registered again on the way back.
    let v = s.run("rollback", json!({ "confirm": true })).await;
    assert_eq!(v["state"], "back_done");
    let kept: Value = serde_json::from_slice(&std::fs::read(s.dir.path().join("migrate/current.json")).unwrap()).unwrap();
    assert_eq!(kept["was_registered"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mesh_moves_is_the_same_one_and_goes_back() {
    let _turn = TURN.lock().await;
    let s = stage("mesh", House { leads: 10, ..Default::default() }).await;
    s.at(&["zigbee"], json!({}));
    let v = s.run("resume", json!({ "confirm": true })).await;
    assert_eq!(v["state"], "done", "{v:#}");
    assert!(v["steps"][0]["said"].as_str().unwrap().contains("the same one (PAN 4660)"));
    assert_eq!(s.house.lock().unwrap().leads, 20);
    let v = s.run("rollback", json!({ "confirm": true })).await;
    assert_eq!((&v["state"], &v["back"][0]["is"]), (&json!("back_done"), &json!("done")), "{v:#}");
    assert_eq!(s.sent("name=\"MoveMesh\""), 2);
    assert_eq!(s.house.lock().unwrap().leads, 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mesh_that_is_refused_or_another_one_is_no_success() {
    let _turn = TURN.lock().await;
    let s = stage("no-mesh", House { leads: 10, refuses: "The current ZAP is not a coordinator.".into(), ..Default::default() }).await;
    s.at(&["zigbee"], json!({}));
    let v = s.run("resume", json!({ "confirm": true })).await;
    assert_eq!(v["state"], "failed", "{v:#}");
    assert!(v["steps"][0]["said"].as_str().unwrap().contains("\"The current ZAP is not a coordinator.\""));
    // The person does it elsewhere, and the rest goes on.
    let v = s.run("resume", json!({ "confirm": true, "go_on": true })).await;
    assert_eq!((&v["state"], &v["steps"][0]["is"]), (&json!("done"), &json!("by_hand")));
    let s = stage("other-mesh", House { leads: 10, other: true, ..Default::default() }).await;
    s.at(&["zigbee"], json!({}));
    let v = s.run("resume", json!({ "confirm": true })).await;
    assert!(v["state"] == "failed" && v["steps"][0]["said"].as_str().unwrap().contains("another Zigbee network now (PAN 999"), "{v:#}");
}

#[tokio::test(flavor = "multi_thread")]
async fn another_controller_at_the_address_is_never_touched() {
    let _turn = TURN.lock().await;
    let s = stage("wrong", House { leads: 10, ..Default::default() }).await;
    let mut old = json!({ "id": 10, "name": "Controller 10", "model": "EA-3", "kind": "ea3", "address": "127.0.0.1", "version": "3.4.2", "main": true, "uuid": "somebody-else" });
    s.at(&["zigbee"], json!({ "old": old.take() }));
    let v = s.run("resume", json!({ "confirm": true })).await;
    assert!(v["state"] == "failed" && v["steps"][0]["said"].as_str().unwrap().contains("Another controller answers"), "{v:#}");
    assert_eq!(s.sent("name=\"MoveMesh\""), 0);
}
