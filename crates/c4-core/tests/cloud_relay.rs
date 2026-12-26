//! The relay tunnel against a stand-in relay on 127.0.0.1 (feature `cloud`): the key
//! preamble, the check of the far end against a private CA and the controller id, service
//! requests on the control channel, a Director session and the REST client through it.
//! Nothing here leaves this machine.
#![cfg(feature = "cloud")]

mod common {
    pub mod tlskit;
}

use c4_core::cloud::{service_port, CloudError, InviteAnswer, RelayConfig, Tunnel};
use c4_core::{ConnectOptions, Error, FrameBuffer, Identity};
use common::tlskit::{make_cert, serve_rest, server_ctx, Files, RestState};
use openssl::ssl::{Ssl, SslContext};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const CONTROLLER: &str = "control4_ea1_000FFF000000";
const CONTROL_KEY: &str = "00112233445566778899aabbccddeeff00112233";
const DIRECTOR_KEY: &str = "1111111111111111111111111111111111111111";
const HTTPS_KEY: &str = "2222222222222222222222222222222222222222";
const ECHO_KEY: &str = "3333333333333333333333333333333333333333";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Default)]
struct Relay {
    port: u16,
    /// The preamble of every connection, as hex of the key (after a correct length byte).
    keys: Mutex<Vec<String>>,
    /// Every control-channel document, as received.
    requests: Mutex<Vec<String>>,
    /// Whether the Director stand-in was shown a client certificate, per connection.
    director_client_certs: Mutex<Vec<bool>>,
    rest: Arc<RestState>,
}

/// A relay stand-in. `cert_cn` is the common name its certificate carries.
async fn relay(ca: (&openssl::x509::X509, &openssl::pkey::PKey<openssl::pkey::Private>), cert_cn: &str) -> Arc<Relay> {
    let (cert, key) = make_cert(cert_cn, Some(ca), false);
    let ctx = server_ctx(&cert, &key, false);
    let (dcert, dkey) = make_cert("director-inside", None, false);
    let director_ctx: SslContext = server_ctx(&dcert, &dkey, true);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let relay = Arc::new(Relay { port, ..Relay::default() });
    let shared = relay.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let (ctx, director_ctx, relay) = (ctx.clone(), director_ctx.clone(), shared.clone());
            tokio::spawn(async move {
                let mut s = tokio_openssl::SslStream::new(Ssl::new(&ctx).unwrap(), tcp).unwrap();
                if Pin::new(&mut s).accept().await.is_err() {
                    return;
                }
                let mut len = [0u8; 1];
                if s.read_exact(&mut len).await.is_err() {
                    return;
                }
                let mut key = vec![0u8; len[0] as usize];
                if s.read_exact(&mut key).await.is_err() {
                    return;
                }
                let key = hex(&key);
                relay.keys.lock().unwrap().push(key.clone());
                match key.as_str() {
                    CONTROL_KEY => control(s, relay).await,
                    DIRECTOR_KEY => {
                        // The Director's own TLS inside the relay's, then c4soap.
                        let mut inner = tokio_openssl::SslStream::new(Ssl::new(&director_ctx).unwrap(), s).unwrap();
                        if Pin::new(&mut inner).accept().await.is_err() {
                            return;
                        }
                        relay.director_client_certs.lock().unwrap().push(inner.ssl().peer_certificate().is_some());
                        let mut frames = FrameBuffer::new();
                        let mut buf = vec![0u8; 16384];
                        loop {
                            let n = match inner.read(&mut buf).await {
                                Ok(0) | Err(_) => return,
                                Ok(n) => n,
                            };
                            frames.push(&buf[..n]);
                            while let Some(doc) = frames.next_frame() {
                                let text = String::from_utf8_lossy(&doc).to_string();
                                let i = text.find("name=\"").map(|i| i + 6).unwrap_or(0);
                                let j = text[i..].find('"').map(|j| i + j).unwrap_or(i);
                                let reply = format!("<c4soap name=\"{}\" result=\"1\">through the tunnel</c4soap>\0", &text[i..j]);
                                if inner.write_all(reply.as_bytes()).await.is_err() {
                                    return;
                                }
                            }
                        }
                    }
                    HTTPS_KEY => serve_rest(s, relay.rest.clone(), true).await,
                    ECHO_KEY => {
                        let mut buf = [0u8; 4096];
                        while let Ok(n) = s.read(&mut buf).await {
                            if n == 0 || s.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                        }
                    }
                    _ => {} // unknown key: the relay just closes
                }
            });
        }
    });
    relay
}

async fn control<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(mut s: S, relay: Arc<Relay>) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = match s.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        while let Some(i) = buf.iter().position(|b| *b == 0) {
            let doc: Vec<u8> = buf.drain(..=i).collect();
            let text = String::from_utf8(doc[..doc.len() - 1].to_vec()).unwrap();
            relay.requests.lock().unwrap().push(text.clone());
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            let r = &v["ServiceRequest"];
            let key = match r["remoteServicePort"].as_u64() {
                Some(5021) => Some(DIRECTOR_KEY),
                Some(443) => Some(HTTPS_KEY),
                Some(7) => Some(ECHO_KEY),
                _ => None, // refused: an answer without a key
            };
            let mut answer = serde_json::json!({ "requestId": r["requestId"], "serviceName": r["remoteServiceName"] });
            if let Some(k) = key {
                answer["serviceIP"] = "127.0.0.1".into();
                answer["servicePort"] = relay.port.into();
                answer["serviceLinkKey"] = k.into();
            }
            // Something unrelated first: the client must skip what is not its answer.
            let mut out = b"{\"KeepAlive\":{}}\0".to_vec();
            out.extend_from_slice(serde_json::json!({ "ServiceResponse": answer }).to_string().as_bytes());
            out.push(0);
            if s.write_all(&out).await.is_err() {
                return;
            }
        }
    }
}

struct Setup {
    _files: Files,
    relay: Arc<Relay>,
    cfg: RelayConfig,
    identity: Identity,
}

async fn setup(tag: &str, cert_cn: &str) -> Setup {
    let files = Files::new(tag);
    let (ca, ca_key) = make_cert("Stand-in CA", None, true);
    let relay = relay((&ca, &ca_key), cert_cn).await;
    let cfg = RelayConfig::with_ca(files.write("ca.pem", &ca.to_pem().unwrap()));
    let (cert, key) = make_cert("Composer_test_client", None, false);
    let identity = Identity::new(
        files.write("client-cert.pem", &cert.to_pem().unwrap()),
        files.write("client-key.pem", &key.private_key_to_pem_pkcs8().unwrap()),
    );
    Setup { _files: files, relay, cfg, identity }
}

fn invite(port: u16, key: &str) -> InviteAnswer {
    InviteAnswer { host: "127.0.0.1".into(), port, link_key: key.into() }
}

#[tokio::test]
async fn a_director_session_and_the_rest_client_run_through_the_tunnel() {
    let s = setup("ok", CONTROLLER).await;
    // The controller id is compared without regard to case.
    let tunnel = Tunnel::from_invite(&invite(s.relay.port, CONTROL_KEY), &CONTROLLER.to_uppercase(), s.cfg.clone())
        .await
        .unwrap();

    let d = tunnel.director(&s.identity, ConnectOptions::default()).await.unwrap();
    let r = d.ping().await.unwrap();
    assert_eq!((r.name.as_str(), r.text()), ("Ping", "through the tunnel"));
    assert!(d.tls_info().contains("via relay:director"), "{}", d.tls_info());
    assert_eq!(s.relay.director_client_certs.lock().unwrap().as_slice(), &[true], "the dealer certificate goes to the Director");
    d.close().await;

    // The control channel carried exactly the documented request, and every connection
    // started with its own key.
    {
        let reqs = s.relay.requests.lock().unwrap();
        assert_eq!(reqs.len(), 1);
        let v: serde_json::Value = serde_json::from_str(&reqs[0]).unwrap();
        let name = v["ServiceRequest"]["remoteServiceName"].as_str().unwrap().to_string();
        assert!(name.starts_with("director-") && name.len() == "director-".len() + 36, "{name}");
        assert_eq!(reqs[0], c4_core::cloud::service_request(1, &name, 5021));
        assert_eq!(s.relay.keys.lock().unwrap().as_slice(), &[CONTROL_KEY.to_string(), DIRECTOR_KEY.to_string()]);
    }

    // A loopback forward carries bytes both ways, for more than one connection.
    let fwd = tunnel.forward("echo", 7).await.unwrap();
    for word in [&b"first"[..], &b"second"[..]] {
        let mut c = tokio::net::TcpStream::connect(("127.0.0.1", fwd.port)).await.unwrap();
        c.write_all(word).await.unwrap();
        let mut back = vec![0u8; word.len()];
        c.read_exact(&mut back).await.unwrap();
        assert_eq!(back, word);
    }
    drop(fwd);

    // The controller's REST service through the tunnel: plain HTTP inside it.
    let (rest, _keep) = tunnel.rest().await.unwrap();
    assert_eq!(rest.info().await.unwrap()["name"], "stand-in");
    let c4z = b"PK\x03\x04 pretend".to_vec();
    rest.put_driver_verified("through.c4z", &c4z).await.unwrap();
    assert_eq!(s.relay.rest.files.lock().unwrap().get("through.c4z"), Some(&c4z));

    // A service the relay will not give: said as a refusal, and the channel still works.
    match tunnel.service("ssh", service_port::SSH).await {
        Err(CloudError::ServiceRefused(label)) => assert_eq!(label, "ssh"),
        other => panic!("{other:?}"),
    }
    let again = tunnel.service("director", service_port::DIRECTOR).await.unwrap();
    assert_eq!((again.service_ip.as_str(), again.service_port), ("127.0.0.1", s.relay.port));
    let ids: Vec<u64> = s
        .relay
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|r| serde_json::from_str::<serde_json::Value>(r).unwrap()["ServiceRequest"]["requestId"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, [1, 2, 3, 4, 5], "request ids count up");
    tunnel.close().await;
    assert!(tunnel.service("director", service_port::DIRECTOR).await.is_err());
}

#[tokio::test]
async fn the_far_end_must_be_the_controller_that_was_asked_for() {
    // Signed by the right CA, but it is another controller: no key is sent.
    let s = setup("wrongcn", "control4_ea1_000FFF000001").await;
    match Tunnel::from_invite(&invite(s.relay.port, CONTROL_KEY), CONTROLLER, s.cfg.clone()).await {
        Err(CloudError::WrongController) => {}
        other => panic!("{other:?}"),
    }
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(s.relay.keys.lock().unwrap().is_empty(), "the key never left");
}

#[tokio::test]
async fn a_certificate_from_another_ca_is_refused() {
    let s = setup("wrongca", CONTROLLER).await;
    let (other_ca, _) = make_cert("Some other CA", None, true);
    let cfg = RelayConfig::with_ca(s._files.write("other-ca.pem", &other_ca.to_pem().unwrap()));
    match Tunnel::from_invite(&invite(s.relay.port, CONTROL_KEY), CONTROLLER, cfg).await {
        Err(CloudError::Core(Error::Tls(m))) => assert!(m.contains("handshake"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert!(s.relay.keys.lock().unwrap().is_empty());
    // And a missing CA file is a plain message, before any connection.
    let cfg = RelayConfig::with_ca(s._files.dir.join("nope.pem"));
    match Tunnel::from_invite(&invite(s.relay.port, CONTROL_KEY), CONTROLLER, cfg).await {
        Err(CloudError::Config(m)) => assert!(m.contains("CA certificate"), "{m}"),
        other => panic!("{other:?}"),
    }
}

/// The account service, scripted: answers by path, counts what was asked.
struct Account {
    relay_port: u16,
    remote_granted: bool,
    asked: Mutex<Vec<String>>,
}

impl c4_core::cloud::Transport for Account {
    fn send<'a>(
        &'a self,
        host: &'a str,
        request: c4_core::http::Request,
    ) -> Pin<Box<dyn std::future::Future<Output = c4_core::Result<c4_core::http::Reply>> + Send + 'a>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(format!("{} {host}{}", request.method, request.path));
            let body = if request.path.ends_with("/rest/user") {
                serde_json::json!({ "token": "ACCOUNT", "validSeconds": 86400 })
            } else if request.path.ends_with("/rest/authorization") {
                serde_json::json!({ "permissions": { "item": [
                    { "granted": self.remote_granted, "permission": "/remote" },
                    { "granted": self.remote_granted, "permission": "/remote/director" } ] },
                    "token": "PER-CONTROLLER", "validSeconds": 600 })
            } else if request.path.ends_with("/invite") {
                serde_json::json!({ "inviteAnswer": { "host": "127.0.0.1", "linkKey": CONTROL_KEY, "port": self.relay_port } })
            } else {
                serde_json::json!({})
            };
            Ok(c4_core::http::Reply { status: 200, reason: "OK".into(), headers: Vec::new(), body: body.to_string().into_bytes() })
        })
    }
}

#[tokio::test]
async fn the_whole_chain_feeds_a_reconnecting_session() {
    use c4_core::cloud::Cloud;
    use c4_core::session::{Session, SessionOptions};
    let s = setup("chain", CONTROLLER).await;
    let account = Arc::new(Account { relay_port: s.relay.port, remote_granted: true, asked: Mutex::new(Vec::new()) });
    let mut cloud = Cloud::with_transport("APPKEY", account.clone());
    cloud.login("dealer@example.invalid", "not kept").await.unwrap();

    let connector = Tunnel::connector(cloud.clone(), CONTROLLER, s.cfg.clone(), &s.identity, ConnectOptions::default());
    assert_eq!(connector.label(), format!("remote:{CONTROLLER}"));
    let session = Session::start(connector, SessionOptions { backoff: vec![std::time::Duration::from_millis(30)], ..SessionOptions::default() });
    let d = session.director().await.unwrap();
    assert_eq!(d.ping().await.unwrap().text(), "through the tunnel");
    assert_eq!(
        account.asked.lock().unwrap().as_slice(),
        &[
            "POST apis.control4.com/authentication/v2/rest/user".to_string(),
            "POST apis.control4.com/authentication/v2/rest/authorization".to_string(),
            format!("POST remote.control4.com/connection-manager/http-proxy/v1/rest/controllers/{CONTROLLER}/invite"),
        ]
    );

    // The Director connection drops: the session reconnects through the tunnel it has
    // (a new service connection, no new sign-in, authorisation or invite).
    d.close().await;
    for _ in 0..300 {
        if session.stats().connects >= 2 && session.is_connected() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(session.director().await.unwrap().ping().await.unwrap().text(), "through the tunnel");
    assert_eq!(account.asked.lock().unwrap().len(), 3);
    assert_eq!(s.relay.keys.lock().unwrap().iter().filter(|k| *k == DIRECTOR_KEY).count(), 2);
    assert_eq!(s.relay.keys.lock().unwrap().iter().filter(|k| *k == CONTROL_KEY).count(), 1);
    session.close().await;

    // The Director and the driver files go through one tunnel: one invite for both.
    let remote = c4_core::cloud::Remote::new(cloud.clone(), CONTROLLER, s.cfg.clone());
    let d = remote.director(&s.identity, ConnectOptions::default()).await.unwrap();
    let rest = remote.rest().await.unwrap();
    rest.put_driver_verified("one-tunnel.c4z", b"PK\x03\x04 pretend").await.unwrap();
    assert_eq!(d.ping().await.unwrap().text(), "through the tunnel");
    assert_eq!(account.asked.lock().unwrap().iter().filter(|a| a.ends_with("/invite")).count(), 2);
    // Marked look only by the controller's id: reading goes on, installing does not.
    c4_core::guard::set_host_read_only(CONTROLLER, true);
    let e = rest.put_driver("refused.c4z", b"PK\x03\x04 pretend").await.unwrap_err();
    assert!(matches!(e, c4_core::Error::ReadOnly { .. }), "{e:?}");
    assert!(rest.get_driver("one-tunnel.c4z").await.is_ok());
    c4_core::guard::set_host_read_only(CONTROLLER, false);
    assert!(!s.relay.rest.files.lock().unwrap().contains_key("refused.c4z"));
    remote.close().await;

    // Remote access off for the system: stopped before any invite, in plain words.
    let off = Arc::new(Account { relay_port: s.relay.port, remote_granted: false, asked: Mutex::new(Vec::new()) });
    let mut cloud = Cloud::with_transport("APPKEY", off.clone());
    cloud.login("dealer@example.invalid", "not kept").await.unwrap();
    match Tunnel::open(&cloud, CONTROLLER, s.cfg.clone()).await {
        Err(CloudError::RemoteAccessOff) => {}
        other => panic!("{other:?}"),
    }
    assert!(!off.asked.lock().unwrap().iter().any(|a| a.ends_with("/invite")), "no invite without the permission");
}
