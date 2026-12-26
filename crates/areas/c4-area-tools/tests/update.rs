//! An OS update the whole way against a made-up controller on this computer. Control4 is not asked: the list is given.

#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_area_tools::update;
use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, Args, Ctx, CtxConfig, Value};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const NOW: &str = "3.4.2.709892-res";
const NEXT: &str = "3.4.3.741643-res";

/// What the update service is: its state (0: it is silent), and what it says to a start.
struct Box_ { state: i64, start: &'static str, judge: Option<bool>, locked: bool, got: Vec<String> }
type Shared = Arc<Mutex<Box_>>;

fn notice(x: &str) -> String { format!("<c4soap async=\"1\" name=\"OnDataToUI\" result=\"0\"><param name=\"iddevice\" type=\"ulong\">100116</param><param name=\"data\" type=\"xml\"><update>{x}</update></param></c4soap>\0") }
fn reply(h: &Shared, text: &str) -> String {
    let name = Element::parse(text).unwrap().attr("name").unwrap().to_string();
    let mut h = h.lock().unwrap();
    let mut after = String::new();
    let body = match name.as_str() {
        "GetCommonName" => "control4_ea1_000FFF000001".into(),
        "GetDirectorInfo" => "<directorinfo><name>control4_ea1</name><uuid>u-1</uuid></directorinfo>".into(),
        "GetVersionInfo" => format!("<versions><version name=\"Director\" version=\"{NOW}\"/></versions>"),
        "GetItems" => "<systemitems><item><id>1</id><name>Lake House</name><type>1</type><subitems><item><id>100116</id><name>Update Manager</name><type>9</type></item><item><id>12</id><name>Rack Controller</name><type>6</type><itemdata><config_data_file>control4_ea1.c4i</config_data_file></itemdata><subitems><item><id>13</id><name>Rack Controller</name><type>7</type><itemdata><config_data_file>controller.c4i</config_data_file></itemdata></item></subitems></item></subitems></item></systemitems>".into(),
        "IsProjectLocked" => i32::from(h.locked).to_string(),
        "SendToDevice" => {
            if let (true, Some(j)) = (text.contains("EVALUATE_TARGET_VERSION"), h.judge) { after += &notice(&format!("<status>update_evaluation_result</status><test_results><test><title>Zigbee</title><result>{j}</result><message>2 old devices</message></test></test_results><overall_result>{j}</overall_result>")) }
            h.got.push(text.to_string());
            if text.contains("START_UPDATE") { if h.start.is_empty() { h.state = 2 } else { after += &notice(&format!("<status>info_message</status><message>{}</message>", h.start)) } }
            if text.contains("CANCEL_PENDING_UPDATE") { h.state = 1 }
            if text.contains("GET_AGENT_STATE") && h.state > 0 { after += &notice(&format!("<status>agent_state</status><state>{}</state>", h.state)) }
            String::new()
        }
        _ => String::new(),
    };
    format!("<c4soap name=\"{name}\" result=\"1\">{body}</c4soap>\0{after}")
}
struct Stage { ctx: Ctx, h: Shared, dir: tempfile::TempDir, _files: tlskit::Files }
async fn stage(tag: &str) -> Stage {
    let h = Arc::new(Mutex::new(Box_ { state: 1, start: "", judge: Some(true), locked: false, got: vec![] }));
    let files = tlskit::Files::new(&format!("tools-update-{tag}"));
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hh = h.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let mut s = tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap();
            let h = hh.clone();
            tokio::spawn(async move {
                if std::pin::Pin::new(&mut s).accept().await.is_err() { return }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                while let Ok(n @ 1..) = s.read(&mut buf).await {
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() { let out = reply(&h, &String::from_utf8(doc).unwrap()); if s.write_all(out.as_bytes()).await.is_err() { return } }
                }
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    ctx.connect("127.0.0.1", Some(port), Some(id)).await.unwrap();
    Stage { ctx, h, dir, _files: files }
}
impl Stage {
    /// A backup as the program leaves it, made so many minutes ago.
    fn backup(&self, minutes: i64, complete: bool) { self.backup_of("u-1", minutes, complete) }
    fn backup_of(&self, from: &str, minutes: i64, complete: bool) {
        let at = chrono::Local::now() - chrono::Duration::minutes(minutes);
        let d = self.dir.path().join("tools/backups").join(format!("{}_Lake_House", at.format("%Y%m%d-%H%M%S")));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("00_manifest.json"), json!({ "complete": complete, "controller": { "uuid": from }, "system": "Lake House", "made": at.format("%Y-%m-%dT%H:%M:%S").to_string(), "problems": [], "files": {} }).to_string()).unwrap();
    }
    async fn start(&self, v: Value) -> Result<Value, String> { update::start_from(&self.ctx, &Args::new(v), &[NEXT.to_string(), "4.3.0.766029-res".into()]).await.map_err(|e| e.code) }
    fn sent(&self, what: &str) -> Vec<String> { self.h.lock().unwrap().got.iter().filter(|t| t.contains(what)).cloned().collect() }
}
fn go(version: &str, typed: &str, confirm: bool) -> Value { json!({ "version": version, "typed": typed, "confirm": confirm }) }

#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_out_before_everything_is_right() {
    let s = stage("no").await;
    let e = |r: Result<Value, String>| r.unwrap_err();
    assert_eq!(e(s.start(go("4.3.0.766029-res", "Lake House", true)).await), "control4_decides", "Control4's permission is not gone around");
    assert_eq!(e(s.start(go(NEXT, "Lake House", false)).await), "needs_confirm");
    assert_eq!(e(s.start(go(NEXT, "Lake", true)).await), "wrong_name");
    assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "no_backup");
    s.backup(90, true);
    s.backup(5, false);
    s.backup_of("u-2", 6, true);
    assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "no_backup", "an old one, a broken one and one of another house do not count");
    s.backup(4, true);
    assert_eq!(e(s.start(go("3.4.3.1-res", "Lake House", true)).await), "conflict", "not on Control4's list");
    for state in [0, 2, 3] { s.h.lock().unwrap().state = state; assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "conflict", "{state}") }
    s.h.lock().unwrap().state = 1;
    s.h.lock().unwrap().judge = Some(false);
    assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "not_ready");
    s.h.lock().unwrap().locked = true;
    assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "conflict");
    assert!(s.sent("START_UPDATE").is_empty());
    assert_eq!(update::cancel(&s.ctx, &Args::new(json!({}))).await.unwrap_err().code, "needs_confirm");
    s.h.lock().unwrap().state = 1;
    assert_eq!(update::cancel(&s.ctx, &Args::new(json!({ "confirm": true }))).await.unwrap_err().code, "conflict");
    assert!(s.sent("CANCEL").is_empty());
}
#[tokio::test(flavor = "multi_thread")]
async fn it_starts_once_and_can_be_called_off() {
    let s = stage("yes").await;
    s.backup(4, true);
    let v = s.start(go(NEXT, "lake house", true)).await.unwrap();
    assert_eq!(v["started"], true);
    let sent = s.sent("START_UPDATE");
    assert_eq!(sent.len(), 1);
    let plain = sent[0].replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
    for part in [format!("<name>VERSION</name><value type=\"STRING\"><static>{NEXT}</static>"), "<name>URL</name><value type=\"STRING\"><static>https://services.control4.com/Updates2x/v2_0/Updates.asmx</static>".into(), "<name>EMAIL</name><value type=\"STRING\"><static></static>".into(), "100116".into()] { assert!(plain.contains(&part), "{part}\n{plain}") }
    assert_eq!(s.start(go(NEXT, "Lake House", true)).await.unwrap_err(), "conflict", "it runs already");
    let v = update::cancel(&s.ctx, &Args::new(json!({ "confirm": true }))).await.unwrap();
    assert_eq!((&v["cancelled"], s.sent("START_UPDATE").len()), (&json!(true), 1));
}
#[tokio::test(flavor = "multi_thread")]
async fn a_controller_that_refuses_is_believed() {
    let s = stage("err").await;
    s.backup(1, true);
    s.h.lock().unwrap().start = "ERROR: component operation in progress";
    let e = update::start_from(&s.ctx, &Args::new(go(NEXT, "Lake House", true)), &[NEXT.to_string()]).await.unwrap_err();
    assert!(e.code == "refused" && e.message.contains("component operation in progress"), "{}", e.message);
}

/// Nothing is ever erased here: it is refused before anything goes out.
#[tokio::test(flavor = "multi_thread")]
async fn a_controller_is_not_erased_without_a_backup_of_its_project() {
    let s = stage("erase").await;
    let erase = |typed: &str| c4_area_tools::dispatch("toolbox_erase", json!({ "job": "factory", "typed": typed, "confirm": true }), &s.ctx);
    assert_eq!(erase("Kitchen").await.unwrap_err().code, "wrong_name");
    assert_eq!(erase("rack controller").await.unwrap_err().code, "no_backup");
    s.backup(90, true);
    s.backup(5, false);
    assert_eq!(erase("Rack Controller").await.unwrap_err().code, "no_backup", "an old one and a broken one do not count");
}
