//! Backup and restore the whole way, against a scripted Director and a file service on this
//! computer (the stand-in of c4-core's own tests). Nothing here reaches a controller.

#[path = "../../../c4-core/tests/common/tlskit.rs"]
mod tlskit;

use c4_area_tools::backup::{drivers_lacking, refuse, restore, run};
use c4_ctx::c4_core::{ControllerRest, Director, Element};
use c4_ctx::Ctx;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tlskit::RestState;

fn sample(base: i64, lamp: &str, level: &str, pass: &str) -> String {
    let (room, dev, tv) = (base + 1, base + 2, base + 3);
    format!(
        r#"<currentstate><systemitems><item><id>1</id><name>Example {base}</name><type>1</type><subitems>
        <item><id>{room}</id><name>Den</name><type>8</type><subitems>
          <item><id>{dev}</id><name>{lamp}</name><type>6</type><itemdata><config_data_file>lamp.c4z</config_data_file></itemdata>
            <state>&lt;s&gt;&lt;property&gt;&lt;name&gt;Password&lt;/name&gt;&lt;value&gt;{pass}&lt;/value&gt;&lt;/property&gt;&lt;/s&gt;</state>
            <devicedata><events><event><id>5</id><name>Turned On</name></event></events></devicedata></item>
          <item><id>{tv}</id><name>TV</name><type>6</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item>
        </subitems></item></subitems></item></systemitems>
        <bindings><boundbinding><deviceid>{dev}</deviceid><bindingid>1</bindingid><bound><deviceid>{tv}</deviceid><bindingid>2</bindingid><boundclass>RELAY</boundclass></bound></boundbinding></bindings>
        <event_mgr><event><deviceid>{dev}</deviceid><eventid>5</eventid><codeitem><id>0</id><subitems><codeitem><id>9</id><device>{tv}</device><type>1</type><enabled>True</enabled>
          <display>Set the TV to {level}</display><cmdcond><devicecommand><command>SET_LEVEL</command><params><param><name>LEVEL</name><value type="INT"><static>{level}</static></value></param></params></devicecommand></cmdcond></codeitem></subitems></codeitem></event></event_mgr></currentstate>"#
    )
}


/// A Director that has a project. `takes`: a `Download` really replaces it; otherwise it
/// answers result 1 and does nothing, as the real one can.
fn scripted(project: Arc<Mutex<String>>, sent: Arc<Mutex<Vec<String>>>, takes: bool) -> Director { adding(project, sent, takes, |p| p) }
/// The same, and what it makes of a project it took.
fn adding(project: Arc<Mutex<String>>, sent: Arc<Mutex<Vec<String>>>, takes: bool, adds: fn(String) -> String) -> Director {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (client, mut server) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        let (mut frames, mut buf) = (c4_ctx::c4_core::FrameBuffer::new(), vec![0u8; 65536]);
        while let Ok(n @ 1..) = server.read(&mut buf).await {
            frames.push(&buf[..n]);
            while let Some(doc) = frames.next_frame() {
                let text = String::from_utf8(doc).unwrap();
                let name = Element::parse(&text).unwrap().attr("name").unwrap().to_string();
                sent.lock().unwrap().push(name.clone());
                let mut body = String::new();
                match name.as_str() {
                    "Upload" => body = project.lock().unwrap().clone(),
                    "Download" if takes => {
                        let (a, b) = (text.find("<currentstate").unwrap(), text.find("</currentstate>").unwrap());
                        *project.lock().unwrap() = adds(text[a..b + 15].to_string());
                    }
                    _ => {}
                }
                server.write_all(format!("<c4soap name=\"{name}\" result=\"1\">{body}</c4soap>\0").as_bytes()).await.unwrap();
            }
        }
    });
    Director::from_stream(client, Default::default())
}

async fn files_on(state: Arc<RestState>) -> (ControllerRest, tlskit::Files) {
    use c4_ctx::c4_core::Identity;
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let files = tlskit::Files::new(&format!("tools-restore-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let mut s = tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap();
            let state = state.clone();
            tokio::spawn(async move {
                if std::pin::Pin::new(&mut s).accept().await.is_ok() {
                    let known = s.ssl().peer_certificate().is_some();
                    tlskit::serve_rest(s, state, known).await;
                }
            });
        }
    });
    (ControllerRest::with_port("127.0.0.1", port, &id, &Default::default()), files)
}

struct Stage {
    ctx: Ctx,
    folder: PathBuf,
    rest: ControllerRest,
    project: Arc<Mutex<String>>,
    sent: Arc<Mutex<Vec<String>>>,
    state: Arc<RestState>,
    _keep: (tempfile::TempDir, tlskit::Files),
}
const LAMP: &[u8] = b"PK lamp";

/// A backup of a project with a lamp, made for real, on a controller that has moved on since.
async fn stage_with(on_controller: &[(&str, &[u8])]) -> Stage {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(c4_ctx::CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    let state = Arc::new(RestState::default());
    state.files.lock().unwrap().extend([("lamp.c4z".to_string(), LAMP.to_vec()), ("tv.c4i".to_string(), b"<devicedata/>".to_vec())]);
    let (rest, files) = files_on(state.clone()).await;
    let project = Arc::new(Mutex::new(sample(100, "Lamp", "5", "a")));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let made = run(&ctx, &scripted(project.clone(), sent.clone(), true), Ok(&rest)).await.unwrap();
    assert_eq!(made.manifest["complete"], true, "{:#}", made.manifest);
    assert!(refuse(&made.folder).is_none());
    assert_eq!(std::fs::read(made.folder.join("drivers/lamp.c4z")).unwrap(), LAMP);
    // The project changed after the backup.
    *project.lock().unwrap() = sample(900, "Big Lamp", "9", "a").replace("lamp.c4z", "tv.c4i");
    *state.files.lock().unwrap() = on_controller.iter().map(|(n, b)| (n.to_string(), b.to_vec())).collect();
    sent.lock().unwrap().clear();
    Stage { ctx, folder: made.folder, rest, project, sent, state, _keep: (dir, files) }
}

#[tokio::test]
async fn a_restore_saves_installs_replaces_and_reads_back() {
    let s = stage_with(&[("tv.c4i", b"<devicedata/>")]).await;
    let d = scripted(s.project.clone(), s.sent.clone(), true);
    let (kept, whole, text) = restore(&s.ctx, &d, &s.folder, &s.rest).await.unwrap();
    assert!(whole, "{text}");
    assert!(s.project.lock().unwrap().contains(">Lamp<"));
    assert_eq!(s.state.files.lock().unwrap().get("lamp.c4z").map(Vec::as_slice), Some(LAMP), "the missing driver was installed");
    // What was there can be put back.
    assert!(std::fs::read_to_string(kept.join("project.xml")).unwrap().contains("Big Lamp"));
    assert!(refuse(&kept).is_none());
    // The driver went in before the project.
    assert_eq!(s.sent.lock().unwrap().iter().filter(|m| *m == "Download").count(), 1);
}

/// #40: the list of a controller left out drivers that it has, and a backup of that very controller then lacked them all.
#[tokio::test]
async fn a_driver_that_the_list_leaves_out_is_not_missing() {
    let s = stage_with(&[("tv.c4i", b"<devicedata/>"), ("lamp.c4z", LAMP)]).await;
    let saved = vec![("lamp.c4z".to_string(), LAMP.to_vec()), ("tv.c4i".to_string(), b"<devicedata/>".to_vec()), ("gone.c4z".to_string(), b"PK gone".to_vec())];
    s.state.unlisted.lock().unwrap().push("lamp.c4z".into());
    assert!(!s.rest.list_all_drivers().await.unwrap().iter().any(|d| d.filename == "lamp.c4z"));
    assert_eq!(drivers_lacking(&s.rest, &saved, &[]).await.unwrap(), (vec!["gone.c4z".to_string()], vec![]));
    // The restore goes by the same: it does not send again what is there.
    let d = scripted(s.project.clone(), s.sent.clone(), true);
    restore(&s.ctx, &d, &s.folder, &s.rest).await.unwrap();
    assert!(!s.state.seen.lock().unwrap().iter().any(|r| r.method == "PUT"));
    // One with other bytes is another version. Of a file of our own library the controller keeps its own, as before.
    s.state.files.lock().unwrap().insert("lamp.c4z".into(), b"PK other lamp".to_vec());
    assert_eq!(drivers_lacking(&s.rest, &saved, &[]).await.unwrap(), (vec!["gone.c4z".to_string()], vec!["lamp.c4z".to_string()]));
    assert_eq!(drivers_lacking(&s.rest, &saved, &["lamp.c4z".into()]).await.unwrap().1, Vec::<String>::new());
}

/// Such a step would run without anybody being asked. It is refused before anything is touched.
#[tokio::test]
async fn a_backup_with_a_step_that_unregisters_is_refused() {
    let s = stage_with(&[("tv.c4i", b"<devicedata/>")]).await;
    let step = "<event_mgr><event><codeitem><id>1</id><device>100117</device><cmdcond><devicecommand><command>RemoveCert</command><params/></devicecommand></cmdcond></codeitem></event></event_mgr></currentstate>";
    *s.project.lock().unwrap() = sample(100, "Lamp", "5", "a").replace("lamp.c4z", "tv.c4i").replace("</currentstate>", step);
    let made = run(&s.ctx, &scripted(s.project.clone(), s.sent.clone(), true), Ok(&s.rest)).await.unwrap();
    assert!(refuse(&made.folder).is_some_and(|w| w.contains("Tools > Account Services") && w.contains("Nothing was changed.")));
    assert!(refuse(&s.folder).is_none());
}

#[tokio::test]
async fn without_a_whole_safety_backup_nothing_is_changed() {
    // The controller cannot give the driver of what it has now.
    let s = stage_with(&[("other.c4z", b"PK")]).await;
    let before = s.project.lock().unwrap().replace("tv.c4i", "gone.c4z");
    *s.project.lock().unwrap() = before.clone();
    let d = scripted(s.project.clone(), s.sent.clone(), true);
    let e = restore(&s.ctx, &d, &s.folder, &s.rest).await.unwrap_err();
    assert!(e.starts_with("Nothing was changed."), "{e}");
    assert_eq!(*s.project.lock().unwrap(), before);
    assert!(!s.sent.lock().unwrap().iter().any(|m| m == "Download"));
    assert!(!s.state.seen.lock().unwrap().iter().any(|r| r.method == "PUT"));
}

#[tokio::test]
async fn an_answer_is_not_proof_that_it_was_restored() {
    let s = stage_with(&[("tv.c4i", b"<devicedata/>")]).await;
    let d = scripted(s.project.clone(), s.sent.clone(), false);
    let (_, whole, text) = restore(&s.ctx, &d, &s.folder, &s.rest).await.unwrap();
    assert!(!whole && text.contains("read back differently"), "{text}");
}

/// #42: what a controller makes by itself with every project, its music and a connection to it for example, is no fault of the restore.
#[tokio::test]
async fn what_the_controller_adds_by_itself_is_no_failure() {
    let more = |p: String| p
        .replacen("</subitems></item></subitems></item></systemitems>", r#"</subitems></item><item><id>100002</id><name>Digital Media</name><type>6</type><itemdata><config_data_file>control4_digitalaudio.c4i</config_data_file></itemdata><subitems><item><id>100005</id><name>My Music</name><type>7</type><itemdata><config_data_file>media_service.c4i</config_data_file></itemdata></item></subitems></item><item><id>950</id><name>Stations</name><type>6</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item></systemitems>"#, 1)
        .replacen("</bindings>", "<boundbinding><deviceid>100005</deviceid><bindingid>7</bindingid><bound><deviceid>101</deviceid><bindingid>3</bindingid><boundclass>AUDIO</boundclass></bound></boundbinding></bindings>", 1);
    let s = stage_with(&[("tv.c4i", b"<devicedata/>")]).await;
    let d = adding(s.project.clone(), s.sent.clone(), true, more);
    let (_, whole, text) = restore(&s.ctx, &d, &s.folder, &s.rest).await.unwrap();
    assert!(whole && text.contains("Everything of the backup is there") && text.contains("of its own") && text.contains("My Music"), "{text}");

    // Something of the backup that is gone is still a failure, whatever came beside it.
    let s = stage_with(&[("tv.c4i", b"<devicedata/>")]).await;
    let d = adding(s.project.clone(), s.sent.clone(), true, |p| p.replace("Set the TV to", "Set it to").replace(">5</static>", ">6</static>").replacen("</subitems></item></subitems></item></systemitems>", "</subitems></item><item><id>950</id><name>Stations</name><type>6</type></item></subitems></item></systemitems>", 1));
    let (_, whole, text) = restore(&s.ctx, &d, &s.folder, &s.rest).await.unwrap();
    assert!(!whole && text.contains("Restored, but 1 thing reads back differently: Den > Lamp, "), "{text}");

    // A controller that says yes and keeps the old project, which has all of the backup and a lamp of a person more: nothing is
    // different from before, so that lamp is no addition of the controller.
    let s = stage_with(&[("tv.c4i", b"<devicedata/>"), ("lamp.c4z", LAMP)]).await;
    *s.project.lock().unwrap() = more(sample(100, "Lamp", "5", "a"));
    let d = scripted(s.project.clone(), s.sent.clone(), false);
    let (_, whole, text) = restore(&s.ctx, &d, &s.folder, &s.rest).await.unwrap();
    assert!(!whole && text.contains("Restored, but 1 thing reads back differently: Stations, Device"), "{text}");
}
