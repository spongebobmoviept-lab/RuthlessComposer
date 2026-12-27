//! #15: a backup of a system that is look only. A stand-in on 127.0.0.1 with a cable box, a storage device, a playlist, covers and a
//! user of the screens, all made up. It proves what is asked and what is kept; the calls themselves were tried elsewhere.
#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_ctx::c4_core::{ControllerRest, Element, FrameBuffer, Identity};
use c4_ctx::{Ctx, CtxConfig, Value};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Calls = Arc<Mutex<Vec<String>>>;
fn reply(text: &str, calls: &Calls) -> String {
    let e = Element::parse(text).unwrap();
    let method = e.attr("name").unwrap().to_string();
    let p = |n: &str| e.iter("param").find(|p| p.attr("name") == Some(n)).map(|p| p.text_content().trim().to_string()).unwrap_or_default();
    let command = if method == "SendToDevice" { text.split_once("<command>").and_then(|t| t.1.split_once('<')).map(|t| t.0.to_string()).unwrap_or_default() } else { String::new() };
    calls.lock().unwrap().push(format!("{method} {command}").trim().to_string());
    let item = |id: i64, ty: i64, name: &str, file: &str| format!("<item><id>{id}</id><name>{name}</name><type>{ty}</type><itemdata><config_data_file>{file}</config_data_file></itemdata><subitems/></item>");
    let items = format!("<systemitems><item><id>1</id><name>Example</name><type>1</type><itemdata/><subitems><item><id>10</id><name>Den</name><type>8</type><itemdata/><subitems>{}</subitems></item>{}{}</subitems></item></systemitems>",
        item(81, 7, "Cable Box", "cable.c4i"), item(100001, 9, "Backup", "control4_agent_backup.c4i"), item(100002, 9, "Identity", "control4_agent_identity.c4i"));
    let body = match (method.as_str(), command.as_str()) {
        ("GetDirectorInfo", _) => "<directorinfo><name>ea5</name><uuid>u-15</uuid></directorinfo>".into(),
        ("GetVersionInfo", _) => "<versions><version name=\"Director\" version=\"4.3.0\"/><version name=\"MediaManager\" version=\"4.3.0\"/></versions>".into(),
        ("GetItems", _) => items,
        ("Upload", _) => format!("<currentstate>{items}<bindings/><event_mgr/></currentstate>"),
        ("GetMediaByDevice", _) if p("iddevice") == "81" && p("type") == "BROADCAST_VIDEO" => "<broadcasts><broadcast><id>5</id><name>Example News</name><location>7</location></broadcast></broadcasts>".into(),
        ("GetMediaByType", _) if p("type") == "PLAYLIST" => "<playlists><playlist><id>9</id><title>Slow Evening</title></playlist></playlists>".into(),
        ("GetMediaInfo", _) if p("idmedia") == "9" => "<playlists><playlist><id>9</id><title>Slow Evening</title><songs><song><id>3</id><name>One</name></song></songs></playlist></playlists>".into(),
        (_, "GET_USERS") => "<users><user><username>sam</username><display_name>Sam Example</display_name><type>2</type><password>made-up-secret</password></user></users>".into(),
        (_, "GET_STATE") => "<state><current_operation><name>Idle</name></current_operation></state>".into(),
        _ => String::new(),
    };
    format!("<c4soap name=\"{method}\" result=\"1\">{body}</c4soap>\0")
}
/// Two servers with throw-away certificates: the Director and the web service.
async fn house() -> (Ctx, ControllerRest, Calls, Arc<tlskit::RestState>, (tlskit::Files, tempfile::TempDir)) {
    let files = tlskit::Files::new("tools-looking");
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let (calls, state) = (Calls::default(), Arc::new(tlskit::RestState::default()));
    let (one, two) = (tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap());
    let ports = (one.local_addr().unwrap().port(), two.local_addr().unwrap().port());
    for (door, web) in [(one, false), (two, true)] {
        let (tls, calls, state) = (tls.clone(), calls.clone(), state.clone());
        tokio::spawn(async move {
            while let Ok((tcp, _)) = door.accept().await {
                let mut s = tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap();
                let (calls, state) = (calls.clone(), state.clone());
                tokio::spawn(async move {
                    if std::pin::Pin::new(&mut s).accept().await.is_err() { return }
                    if web { let known = s.ssl().peer_certificate().is_some(); return tlskit::serve_rest(s, state, known).await }
                    let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                    while let Ok(n @ 1..) = s.read(&mut buf).await {
                        frames.push(&buf[..n]);
                        while let Some(doc) = frames.next_frame() { if s.write_all(reply(&String::from_utf8(doc).unwrap(), &calls).as_bytes()).await.is_err() { return } }
                    }
                });
            }
        });
    }
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    ctx.connect("127.0.0.1", Some(ports.0), Some(id.clone())).await.unwrap();
    (ctx, ControllerRest::with_port("127.0.0.1", ports.1, &id, &Default::default()), calls, state, (files, dir))
}

#[test]
fn a_look_only_backup_keeps_what_can_be_read() {
    let run = async {
        let (ctx, rest, calls, state, _keep) = house().await;
        state.files.lock().unwrap().extend([("cable.c4i".to_string(), b"<devicedata/>".to_vec())]);
        state.beside.lock().unwrap().extend([("media/images/cover/a.jpg".to_string(), b"JPEG a".to_vec()), ("media/images/b.jpg".to_string(), b"JPEG b".to_vec()), ("media/announcements/bell.wav".to_string(), b"RIFF".to_vec())]);
        let d = ctx.director().await.unwrap();
        d.set_read_only(true);
        calls.lock().unwrap().clear();
        let made = c4_area_tools::backup::run(&ctx, &d, Ok(&rest)).await.unwrap();
        let read = |f: &str| std::fs::read(made.folder.join(f)).unwrap_or_else(|e| panic!("{f}: {e} {:#}", made.manifest));
        // Covers as files, as in a full backup.
        assert_eq!((read("images/cover/a.jpg"), read("images/b.jpg"), read("announcements/bell.wav")), (b"JPEG a".to_vec(), b"JPEG b".to_vec(), b"RIFF".to_vec()));
        let media: Value = serde_json::from_slice(&read("live/media.json")).unwrap();
        assert_eq!((&media["devices"][0]["name"], &media["devices"][0]["entries"][0]["name"], &media["playlists"][0]["name"], &media["playlists"][0]["songs"][0]["name"]), (&"Cable Box".into(), &"Example News".into(), &"Slow Evening".into(), &"One".into()), "{media:#}");
        let users = String::from_utf8(read("live/users.json")).unwrap();
        assert!(users.contains("Sam Example") && !users.contains("made-up-secret"), "{users}");
        // It says what is still not in it, and does not take the lists for the databases.
        let not = made.manifest["not_included"].to_string();
        assert!(not.contains("database of the media library") && not.contains("passwords, favorites") && !not.contains("cover art"), "{not}");
        // Nothing was written, and nothing that writes was even tried.
        let seen = state.seen.lock().unwrap().iter().filter(|s| s.method != "GET" && !s.target.ends_with("localjwt")).count();
        let sent = calls.lock().unwrap().clone();
        assert!(sent.iter().any(|c| c == "SendToDevice GET_USERS"));
        assert!(seen == 0 && sent.iter().all(|c| c.starts_with("Get") || c == "Upload" || c.starts_with("SendToDevice GET_")), "{seen} {sent:?}");
    };
    let go = || tokio::runtime::Builder::new_multi_thread().thread_stack_size(16 << 20).enable_all().build().unwrap().block_on(run);
    std::thread::scope(|s| std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(s, go).unwrap().join().unwrap());
}
