//! The real TLS path against a throw-away server on 127.0.0.1: mutual TLS with a client
//! certificate, no server verification by default, the automatic retry for old/weak
//! servers, CA pinning and an encrypted client key. Certificates are generated on the spot.

use c4_core::{ConnectOptions, Director, Error, FrameBuffer, Identity};
use openssl::asn1::Asn1Time;
use openssl::bn::{BigNum, MsbOption};
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::ssl::{Ssl, SslContext, SslContextBuilder, SslFiletype, SslMethod, SslVerifyMode, SslVersion};
use openssl::symm::Cipher;
use openssl::x509::extension::SubjectAlternativeName;
use openssl::x509::{X509NameBuilder, X509};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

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
    let san = SubjectAlternativeName::new()
        .ip("127.0.0.1")
        .build(&b.x509v3_context(None, None))
        .unwrap();
    b.append_extension(san).unwrap();
    b.sign(&key, MessageDigest::sha256()).unwrap();
    (b.build(), key)
}

struct Files {
    dir: PathBuf,
}

impl Files {
    fn new(tag: &str) -> Files {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("tls-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Files { dir }
    }
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Server {
    port: u16,
    /// SHA-256 of each client certificate the server was shown.
    client_certs: Arc<Mutex<Vec<Vec<u8>>>>,
}

/// A one-file Director stand-in over real TLS. `old = true` only speaks TLS 1.0.
async fn serve(files: &Files, old: bool) -> Option<(Server, X509)> {
    let (cert, key) = make_cert("test-director");
    let cert_path = files.write("server-cert.pem", &cert.to_pem().unwrap());
    let key_path = files.write("server-key.pem", &key.private_key_to_pem_pkcs8().unwrap());
    let mut b = SslContextBuilder::new(SslMethod::tls_server()).unwrap();
    if old {
        b.set_security_level(0);
        b.set_cipher_list("ALL:@SECLEVEL=0").ok()?;
        b.set_min_proto_version(Some(SslVersion::TLS1)).ok()?;
        b.set_max_proto_version(Some(SslVersion::TLS1)).ok()?;
    }
    b.set_certificate_chain_file(&cert_path).unwrap();
    b.set_private_key_file(&key_path, SslFiletype::PEM).unwrap();
    // Demand a client certificate, accept any (the Director checks the common name itself).
    b.set_verify_callback(SslVerifyMode::PEER | SslVerifyMode::FAIL_IF_NO_PEER_CERT, |_, _| true);
    let ctx: SslContext = b.build();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let client_certs = Arc::new(Mutex::new(Vec::new()));
    let seen = client_certs.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let ctx = ctx.clone();
            let seen = seen.clone();
            tokio::spawn(async move {
                let ssl = Ssl::new(&ctx).unwrap();
                let mut s = tokio_openssl::SslStream::new(ssl, tcp).unwrap();
                if Pin::new(&mut s).accept().await.is_err() {
                    return;
                }
                if let Some(c) = s.ssl().peer_certificate() {
                    seen.lock()
                        .unwrap()
                        .push(c.digest(MessageDigest::sha256()).unwrap().to_vec());
                }
                let mut frames = FrameBuffer::new();
                let mut buf = vec![0u8; 16384];
                loop {
                    let n = match s.read(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => n,
                    };
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() {
                        let text = String::from_utf8_lossy(&doc).to_string();
                        let i = text.find("name=\"").map(|i| i + 6).unwrap_or(0);
                        let j = text[i..].find('"').map(|j| i + j).unwrap_or(i);
                        let reply = format!("<c4soap name=\"{}\" result=\"1\">Ping</c4soap>\0", &text[i..j]);
                        if s.write_all(reply.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }
    });
    Some((Server { port, client_certs }, cert))
}

fn client_identity(files: &Files) -> (Identity, X509, PKey<Private>) {
    let (cert, key) = make_cert("Composer_test_client");
    let id = Identity::new(
        files.write("client-cert.pem", &cert.to_pem().unwrap()),
        files.write("client-key.pem", &key.private_key_to_pem_pkcs8().unwrap()),
    );
    (id, cert, key)
}

#[tokio::test]
async fn mutual_tls_with_the_client_certificate_and_no_server_verification() {
    let files = Files::new("modern");
    let (server, _server_cert) = serve(&files, false).await.unwrap();
    let (id, client_cert, _) = client_identity(&files);
    let d = Director::connect("127.0.0.1", server.port, &id).await.expect("connect");
    assert!(
        d.tls_info().starts_with("TLSv1.3") || d.tls_info().starts_with("TLSv1.2"),
        "{}",
        d.tls_info()
    );
    assert_eq!((d.host(), d.port()), ("127.0.0.1", server.port));
    let r = d.ping().await.unwrap();
    assert_eq!((r.name.as_str(), r.text()), ("Ping", "Ping"));
    // The server was shown exactly our certificate.
    let want = client_cert.digest(MessageDigest::sha256()).unwrap().to_vec();
    assert_eq!(server.client_certs.lock().unwrap().as_slice(), &[want]);
    d.close().await;
}

#[tokio::test]
async fn an_old_tls_1_0_server_is_reached_by_the_automatic_retry() {
    let files = Files::new("old");
    let Some((server, _)) = serve(&files, true).await else {
        eprintln!("skipped: this OpenSSL build cannot serve TLS 1.0");
        return;
    };
    let (id, _, _) = client_identity(&files);

    // Pinned to the system default level, the handshake is refused ...
    let strict = ConnectOptions {
        security_level: Some(2),
        ..ConnectOptions::default()
    };
    match Director::connect_with("127.0.0.1", server.port, &id, strict).await {
        Err(Error::Tls(_)) => {}
        Ok(d) => {
            // A system whose default policy already allows TLS 1.0: nothing to retry.
            eprintln!("note: the system default allowed {}", d.tls_info());
        }
        Err(e) => panic!("unexpected error {e}"),
    }

    // ... and with the default options the client retries at level 0 and gets through.
    let d = match Director::connect("127.0.0.1", server.port, &id).await {
        Ok(d) => d,
        Err(Error::Tls(m)) if m.contains("no protocols available") || m.contains("unsupported protocol") => {
            eprintln!("skipped: this OpenSSL build cannot speak TLS 1.0 as a client ({m})");
            return;
        }
        Err(e) => panic!("retry did not get through: {e}"),
    };
    assert!(d.tls_info().starts_with("TLSv1 "), "{}", d.tls_info());
    assert!(d.ping().await.unwrap().ok());
    d.close().await;
}

#[tokio::test]
async fn pinning_a_ca_verifies_the_server() {
    let files = Files::new("ca");
    let (server, server_cert) = serve(&files, false).await.unwrap();
    let (id, _, _) = client_identity(&files);

    let good = ConnectOptions {
        ca_path: Some(files.write("good-ca.pem", &server_cert.to_pem().unwrap())),
        ..ConnectOptions::default()
    };
    let d = Director::connect_with("127.0.0.1", server.port, &id, good)
        .await
        .expect("pinned CA accepts the server");
    assert!(d.ping().await.unwrap().ok());
    d.close().await;

    let (other, _) = make_cert("someone-else");
    let wrong = ConnectOptions {
        ca_path: Some(files.write("wrong-ca.pem", &other.to_pem().unwrap())),
        ..ConnectOptions::default()
    };
    match Director::connect_with("127.0.0.1", server.port, &id, wrong).await {
        Err(Error::Tls(m)) => assert!(m.contains("handshake failed"), "{m}"),
        other => panic!("a wrong CA must be refused, got {other:?}"),
    }
}

#[tokio::test]
async fn an_encrypted_client_key_needs_its_password() {
    let files = Files::new("pw");
    let (server, _) = serve(&files, false).await.unwrap();
    let (cert, key) = make_cert("Composer_test_client");
    let id = Identity::new(
        files.write("client-cert.pem", &cert.to_pem().unwrap()),
        files.write(
            "client-key-enc.pem",
            &key.private_key_to_pem_pkcs8_passphrase(Cipher::aes_256_cbc(), b"correct horse")
                .unwrap(),
        ),
    );
    let with = |pw: &str| ConnectOptions {
        key_password: Some(pw.to_string()),
        ..ConnectOptions::default()
    };
    let d = Director::connect_with("127.0.0.1", server.port, &id, with("correct horse"))
        .await
        .expect("right password");
    assert!(d.ping().await.unwrap().ok());
    d.close().await;
    match Director::connect_with("127.0.0.1", server.port, &id, with("wrong")).await {
        Err(Error::Tls(m)) => assert!(m.contains("client key"), "{m}"),
        other => panic!("a wrong password must be refused, got {other:?}"),
    }
}

#[tokio::test]
async fn a_key_that_does_not_match_the_certificate_is_refused_before_connecting() {
    let files = Files::new("mismatch");
    let (cert, _) = make_cert("Composer_test_client");
    let (_, other_key) = make_cert("other");
    let id = Identity::new(
        files.write("client-cert.pem", &cert.to_pem().unwrap()),
        files.write("client-key.pem", &other_key.private_key_to_pem_pkcs8().unwrap()),
    );
    // Port 9 on localhost: nothing should be listening, and we must fail before trying.
    match Director::connect("127.0.0.1", 9, &id).await {
        Err(Error::Tls(m)) => assert!(m.contains("key"), "{m}"),
        other => panic!("expected a key mismatch error, got {other:?}"),
    }
}
