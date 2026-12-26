//! The shared session against a throw-away Director on 127.0.0.1 (real TLS, certificates
//! made on the spot, nothing leaves this machine):
//!
//! - the item tree is read once for many callers and again after an item event;
//! - `disconnect` ends the session by closing the socket, without a TLS shutdown message
//!   (the way the verified Python client ends it), and nothing reconnects afterwards;
//! - a session the Director drops is opened again by itself.

use c4_ctx::c4_core::{FrameBuffer, Identity};
use c4_ctx::{Ctx, CtxConfig, Target};
use foreign_types::ForeignTypeRef;
use openssl::asn1::Asn1Time;
use openssl::bn::{BigNum, MsbOption};
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::ssl::{Ssl, SslContext, SslContextBuilder, SslFiletype, SslMethod, SslVerifyMode};
use openssl::x509::{X509NameBuilder, X509};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Notify;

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

struct Files(PathBuf);

impl Files {
    fn new(tag: &str) -> Files {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("ctx-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Files(dir)
    }
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How a client connection ended, as the server saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// The client sent a TLS shutdown message first.
    TlsShutdown,
    /// The socket was simply closed.
    SocketClosed,
    /// The server dropped it.
    ByServer,
}

#[derive(Default)]
struct Seen {
    connections: AtomicUsize,
    get_items: AtomicUsize,
    endings: Mutex<Vec<Ending>>,
    /// Tell the live connection to send an `OnItemAdded` event.
    send_event: Notify,
    /// Tell the live connection to drop.
    drop_now: Notify,
}

const ITEMS: &str = "<c4soap name=\"GetItems\" result=\"1\"><systemitems>\
<item><id>1</id><name>Example Project</name><type>1</type><subitems>\
<item><id>10</id><name>Example Room</name><type>8</type><subitems>\
<item><id>11</id><name>Example Light</name><type>7</type></item>\
</subitems></item></subitems></item></systemitems></c4soap>\0";

async fn serve(files: &Files) -> (u16, Arc<Seen>) {
    let (cert, key) = make_cert("test-director");
    let cert_path = files.write("server-cert.pem", &cert.to_pem().unwrap());
    let key_path = files.write("server-key.pem", &key.private_key_to_pem_pkcs8().unwrap());
    let mut b = SslContextBuilder::new(SslMethod::tls_server()).unwrap();
    b.set_certificate_chain_file(&cert_path).unwrap();
    b.set_private_key_file(&key_path, SslFiletype::PEM).unwrap();
    b.set_verify_callback(SslVerifyMode::PEER | SslVerifyMode::FAIL_IF_NO_PEER_CERT, |_, _| true);
    let ctx: SslContext = b.build();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Seen::default());
    let shared = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let ctx = ctx.clone();
            let seen = shared.clone();
            tokio::spawn(async move {
                let mut s = tokio_openssl::SslStream::new(Ssl::new(&ctx).unwrap(), tcp).unwrap();
                if Pin::new(&mut s).accept().await.is_err() {
                    return;
                }
                seen.connections.fetch_add(1, Ordering::SeqCst);
                let mut frames = FrameBuffer::new();
                let mut buf = vec![0u8; 16384];
                let ending = loop {
                    tokio::select! {
                        read = s.read(&mut buf) => match read {
                            // The stream ended. OpenSSL knows whether a TLS shutdown message
                            // (close_notify) came first or the socket was just closed.
                            Ok(0) | Err(_) => {
                                // SAFETY: the pointer is the live SSL object of this stream.
                                let bits = unsafe { openssl_sys::SSL_get_shutdown(s.ssl().as_ptr()) };
                                break if bits & openssl_sys::SSL_RECEIVED_SHUTDOWN != 0 {
                                    Ending::TlsShutdown
                                } else {
                                    Ending::SocketClosed
                                };
                            }
                            Ok(n) => {
                                frames.push(&buf[..n]);
                                while let Some(doc) = frames.next_frame() {
                                    let text = String::from_utf8_lossy(&doc).to_string();
                                    let i = text.find("name=\"").map(|i| i + 6).unwrap_or(0);
                                    let j = text[i..].find('"').map(|j| i + j).unwrap_or(i);
                                    let name = &text[i..j];
                                    let reply = match name {
                                        "GetItems" => {
                                            seen.get_items.fetch_add(1, Ordering::SeqCst);
                                            ITEMS.to_string()
                                        }
                                        "GetDirectorInfo" => "<c4soap name=\"GetDirectorInfo\" result=\"1\"><directorinfo>\
                                            <name>Example</name><uuid>example-uuid</uuid><devId>0</devId></directorinfo></c4soap>\0".to_string(),
                                        "GetVersionInfo" => "<c4soap name=\"GetVersionInfo\" result=\"1\"><versions>\
                                            <version name=\"Director\" version=\"9.9.9\" buildtype=\"\" builddate=\"\" buildtime=\"\"/>\
                                            </versions></c4soap>\0".to_string(),
                                        other => format!("<c4soap name=\"{other}\" result=\"1\"><success/></c4soap>\0"),
                                    };
                                    if s.write_all(reply.as_bytes()).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        },
                        _ = seen.send_event.notified() => {
                            let ev = "<c4soap async=\"1\" name=\"OnItemAdded\" result=\"0\"><param name=\"iditem\" type=\"number\">12</param></c4soap>\0";
                            let _ = s.write_all(ev.as_bytes()).await;
                        }
                        _ = seen.drop_now.notified() => break Ending::ByServer,
                    }
                };
                seen.endings.lock().unwrap().push(ending);
            });
        }
    });
    (port, seen)
}

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..200 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for: {what}");
}

fn context(files: &Files, port: u16) -> Ctx {
    let (cert, key) = make_cert("Composer_test_client");
    let identity = Identity::new(
        files.write("client-cert.pem", &cert.to_pem().unwrap()),
        files.write("client-key.pem", &key.private_key_to_pem_pkcs8().unwrap()),
    );
    Ctx::new(CtxConfig {
        target: Some(Target {
            host: "127.0.0.1".to_string(),
            port,
            identity: identity.clone(),
        }),
        default_identity: Some(identity),
        data_dir: files.0.join("data"),
        ..CtxConfig::default()
    })
}

#[tokio::test]
async fn items_are_read_once_and_again_after_an_item_event() {
    let files = Files::new("items");
    let (port, seen) = serve(&files).await;
    let ctx = context(&files, port);
    assert_eq!(ctx.status()["state"], "disconnected");

    // Eight callers at once, before any session exists: one connection, one GetItems.
    let mut tasks = Vec::new();
    for _ in 0..8 {
        let ctx = ctx.clone();
        tasks.push(tokio::spawn(async move { ctx.items().await.map(|i| i.len()) }));
    }
    for t in tasks {
        assert_eq!(t.await.unwrap().unwrap(), 3);
    }
    assert_eq!(seen.connections.load(Ordering::SeqCst), 1);
    assert_eq!(seen.get_items.load(Ordering::SeqCst), 1);
    assert_eq!(ctx.status()["state"], "connected");
    assert_eq!(ctx.status()["director"]["name"], "Example");
    assert_eq!(ctx.status()["director"]["version"], "9.9.9");

    let items = ctx.items().await.unwrap();
    assert_eq!(items.rooms().len(), 1);
    assert_eq!(items.by_id(11).unwrap().name, "Example Light");
    let path: Vec<i64> = items.path(11).iter().map(|n| n.id).collect();
    assert_eq!(path, vec![1, 10, 11]);
    assert!(items.element(10).is_some());
    assert_eq!(seen.get_items.load(Ordering::SeqCst), 1, "still the cached tree");

    // The Director says an item was added: the hub carries it and the next read is fresh.
    let mut hub = ctx.hub();
    seen.send_event.notify_one();
    let msg = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let m = hub.recv().await.unwrap();
            if m.kind == "event" {
                break m;
            }
        }
    })
    .await
    .expect("the event reaches the hub");
    assert_eq!(msg.name, "OnItemAdded");
    assert_eq!(msg.data["iditem"], "12");
    ctx.items().await.unwrap();
    assert_eq!(seen.get_items.load(Ordering::SeqCst), 2);

    // The read-back after a write always goes to the Director.
    ctx.items_fresh().await.unwrap();
    assert_eq!(seen.get_items.load(Ordering::SeqCst), 3);
    ctx.disconnect().await;
}

#[tokio::test]
async fn disconnect_closes_the_socket_without_a_tls_shutdown_and_stays_down() {
    let files = Files::new("disconnect");
    let (port, seen) = serve(&files).await;
    let ctx = context(&files, port);
    ctx.director().await.unwrap();
    assert!(ctx.is_connected());

    let status = ctx.disconnect().await;
    assert_eq!(status["state"], "disconnected");
    assert_eq!(status["wanted"], false);
    until("the server sees the connection end", || !seen.endings.lock().unwrap().is_empty()).await;
    assert_eq!(seen.endings.lock().unwrap().as_slice(), &[Ending::SocketClosed]);

    // Nothing reconnects by itself after an explicit disconnect.
    let err = ctx.items().await.unwrap_err();
    assert_eq!(err.code, "not_connected");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(seen.connections.load(Ordering::SeqCst), 1);

    // The user connects again.
    let status = ctx.connect("127.0.0.1", Some(port), None).await.unwrap();
    assert_eq!(status["state"], "connected");
    assert_eq!(seen.connections.load(Ordering::SeqCst), 2);
    assert_eq!(ctx.items().await.unwrap().len(), 3);
    ctx.disconnect().await;
}

/// Control for the test above: the server really can tell the two endings apart.
/// `Director::close` of c4-core does send the TLS shutdown message.
#[tokio::test]
async fn the_server_can_tell_a_tls_shutdown_from_a_closed_socket() {
    let files = Files::new("control");
    let (port, seen) = serve(&files).await;
    let (cert, key) = make_cert("Composer_test_client");
    let identity = Identity::new(
        files.write("c-cert.pem", &cert.to_pem().unwrap()),
        files.write("c-key.pem", &key.private_key_to_pem_pkcs8().unwrap()),
    );
    let d = c4_ctx::c4_core::Director::connect("127.0.0.1", port, &identity).await.unwrap();
    d.ping().await.unwrap();
    d.close().await;
    drop(d);
    until("the server sees the connection end", || !seen.endings.lock().unwrap().is_empty()).await;
    assert_eq!(seen.endings.lock().unwrap().as_slice(), &[Ending::TlsShutdown]);
}

#[tokio::test]
async fn a_dropped_session_comes_back_by_itself() {
    let files = Files::new("reconnect");
    let (port, seen) = serve(&files).await;
    let ctx = context(&files, port);
    ctx.items().await.unwrap();
    let mut hub = ctx.hub();

    seen.drop_now.notify_one();
    until("the drop is noticed", || !ctx.is_connected()).await;
    // First retry is after one second.
    until("the session is back", || ctx.is_connected()).await;
    assert_eq!(seen.connections.load(Ordering::SeqCst), 2);

    // The UI was told: disconnected, then connecting, then connected.
    let mut states = Vec::new();
    while let Ok(m) = hub.try_recv() {
        if m.kind == "status" {
            states.push(m.data["state"].as_str().unwrap_or("").to_string());
        }
    }
    assert_eq!(states.first().map(String::as_str), Some("disconnected"));
    assert_eq!(states.last().map(String::as_str), Some("connected"));

    // The cache was emptied with the old session.
    ctx.items().await.unwrap();
    assert_eq!(seen.get_items.load(Ordering::SeqCst), 2);
    ctx.disconnect().await;
}

#[tokio::test]
async fn an_unreachable_director_is_an_error_not_a_hang() {
    let files = Files::new("refused");
    // A port nobody listens on.
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let ctx = context(&files, port);
    let started = std::time::Instant::now();
    let err = ctx.items().await.unwrap_err();
    assert_eq!(err.code, "director_unreachable");
    // A second caller right after gets the same answer at once.
    let err = ctx.director().await.unwrap_err();
    assert_eq!(err.code, "director_unreachable");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(ctx.status()["state"], "disconnected");
    assert!(ctx.status()["error"].as_str().is_some());
}
