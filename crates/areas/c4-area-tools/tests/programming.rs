//! All programming of a house with devices that do not answer, against a made-up controller on this computer.

#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, Ctx, CtxConfig, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Four thermostats with a script each. None of them says what it can do.
const STATS: [i64; 4] = [21, 31, 41, 51];
fn reply(asked: &Mutex<Vec<i64>>, text: &str) -> Option<String> {
    let root = Element::parse(text).unwrap();
    let name = root.attr("name").unwrap().to_string();
    let body = match name.as_str() {
        "GetDirectorInfo" => "<directorinfo><name>stand-in</name><uuid>u-2</uuid></directorinfo>".into(),
        "GetVersionInfo" => "<versions><version name=\"Director\" version=\"3.4.2.709892-res\"/></versions>".into(),
        "GetItems" => {
            let stats: String = STATS.iter().map(|id| format!("<item><id>{id}</id><name>Thermostat {id}</name><type>7</type><itemdata><config_data_file>thermostatV2.c4i</config_data_file></itemdata><devicedata><control>thermostatV2</control></devicedata></item>")).collect();
            format!("<systemitems><item><id>1</id><name>Lake House</name><type>1</type><subitems><item><id>10</id><name>Hall</name><type>8</type><subitems>{stats}</subitems></item></subitems></item></systemitems>")
        }
        "GetAllCodeItems" | "GetCodeItems" => {
            let one = |id: &i64| format!("<event><deviceid>{id}</deviceid><eventid>1</eventid><codeitem><id>0</id><type>1</type><subitems><codeitem><id>1</id><type>5</type><device>100001</device><display>Note {id}</display><enabled>True</enabled></codeitem></subitems></codeitem></event>");
            format!("<codeitems>{}</codeitems>", STATS.iter().map(one).collect::<String>())
        }
        "SendToDevice" if STATS.iter().any(|id| text.contains(&format!(">{id}<"))) => { asked.lock().unwrap().push(*STATS.iter().find(|id| text.contains(&format!(">{id}<"))).unwrap()); return None }
        _ => String::new(),
    };
    Some(format!("<c4soap name=\"{name}\" result=\"1\">{body}</c4soap>\0"))
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_devices_do_not_hold_up_all_programming() {
    let files = tlskit::Files::new("tools-programming");
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(vec![]));
    let all = asked.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (mut s, asked) = (tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap(), all.clone());
            tokio::spawn(async move {
                if std::pin::Pin::new(&mut s).accept().await.is_err() { return }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                while let Ok(n @ 1..) = s.read(&mut buf).await {
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() { if let Some(out) = reply(&asked, &String::from_utf8(doc).unwrap()) { if s.write_all(out.as_bytes()).await.is_err() { return } } }
                }
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    ctx.connect("127.0.0.1", Some(port), Some(id)).await.unwrap();
    let lines = |v: &Value| v["events"].as_array().unwrap().iter().map(|e| e["steps"][0]["display"].as_str().unwrap().to_string()).collect::<Vec<_>>();

    // The first look asks no device at all.
    let from = Instant::now();
    let quick = c4_area_tools::dispatch("programming", json!({ "quick": true }), &ctx).await.unwrap();
    assert_eq!((lines(&quick).len(), &quick["quick"]), (4, &json!(true)), "{quick}");
    assert!(asked.lock().unwrap().is_empty() && from.elapsed() < Duration::from_secs(5));

    // The whole one gives up after the first silent device, not after each of them. One takes 15 seconds.
    let from = Instant::now();
    let full = Box::pin(c4_area_tools::dispatch("programming", json!({}), &ctx)).await.unwrap();
    assert_eq!((lines(&full).len(), &full["quick"]), (4, &json!(false)));
    assert!(from.elapsed() < Duration::from_secs(25), "{:?}", from.elapsed());
}
