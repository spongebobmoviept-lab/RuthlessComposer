//! The controller REST client against a stand-in on 127.0.0.1 over real TLS: the token
//! trade with the client certificate, lists, info, download, and install with read-back.
//! (The lab controller's own REST service is not touched by this crate's tests.)

mod common {
    pub mod tlskit;
}

use c4_core::rest::{list_drivers_path, ControllerRest};
use c4_core::{ConnectOptions, Error, Identity};
use common::tlskit::{make_cert, serve_rest, server_ctx, Files, RestState, LOCAL_TOKEN};
use openssl::ssl::Ssl;
use std::pin::Pin;
use std::sync::Arc;
use tokio::net::TcpListener;

async fn stand_in(state: Arc<RestState>) -> u16 {
    let (cert, key) = make_cert("stand-in-controller", None, false);
    let ctx = server_ctx(&cert, &key, true);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let (ctx, state) = (ctx.clone(), state.clone());
            tokio::spawn(async move {
                let mut s = tokio_openssl::SslStream::new(Ssl::new(&ctx).unwrap(), tcp).unwrap();
                if Pin::new(&mut s).accept().await.is_err() {
                    return;
                }
                let has_cert = s.ssl().peer_certificate().is_some();
                serve_rest(s, state, has_cert).await;
            });
        }
    });
    port
}

fn identity(files: &Files) -> Identity {
    let (cert, key) = make_cert("Composer_test_client", None, false);
    Identity::new(
        files.write("client-cert.pem", &cert.to_pem().unwrap()),
        files.write("client-key.pem", &key.private_key_to_pem_pkcs8().unwrap()),
    )
}

#[tokio::test]
async fn token_lists_info_download_and_install_with_read_back() {
    let files = Files::new("rest");
    let state = Arc::new(RestState::default());
    state.files.lock().unwrap().insert("light.c4i".into(), b"<devicedata/>".to_vec());
    let port = stand_in(state.clone()).await;
    let rest = ControllerRest::with_port("127.0.0.1", port, &identity(&files), &ConnectOptions::default());

    // No token needed.
    assert_eq!(rest.info().await.unwrap()["name"], "stand-in");
    assert_eq!(rest.status().await.unwrap()["status"], "ok");
    assert_eq!(state.seen.lock().unwrap().len(), 2);
    assert!(state.seen.lock().unwrap().iter().all(|r| r.header("authorization").is_none()));

    // The first call that needs the token fetches it once, with an empty POST.
    let all = rest.list_all_drivers().await.unwrap();
    assert_eq!(all.iter().map(|d| d.filename.as_str()).collect::<Vec<_>>(), ["light.c4i"]);
    {
        let seen = state.seen.lock().unwrap();
        let logins: Vec<_> = seen.iter().filter(|r| r.target == "/api/v1/localjwt").collect();
        assert_eq!(logins.len(), 1);
        assert_eq!((logins[0].method.as_str(), logins[0].header("content-length")), ("POST", Some("0")));
        let lists: Vec<_> = seen.iter().filter(|r| r.target.starts_with("/api/v1/drivers/files?")).collect();
        assert_eq!(lists.len(), 4, "the four kinds of driver file");
        assert_eq!(lists[0].target, format!("/api/v1/{}", list_drivers_path(false, false)));
        assert_eq!(lists[0].target, "/api/v1/drivers/files?query=%7B%22isProxy%22%3Afalse%2C%22isAgent%22%3Afalse%7D");
        assert!(lists.iter().all(|r| r.header("authorization") == Some(&format!("Bearer {LOCAL_TOKEN}")[..])));
        assert!(lists.iter().all(|r| r.header("accept") == Some("application/json")));
        assert!(lists.iter().all(|r| r.header("host") == Some(&format!("127.0.0.1:{port}")[..])));
    }

    // Install, then the client reads the file back and compares every byte.
    let c4z = b"PK\x03\x04 pretend zip".to_vec();
    let info = rest.put_driver_verified("my driver.c4z", &c4z).await.unwrap();
    assert_eq!(info["size"], c4z.len());
    {
        let seen = state.seen.lock().unwrap();
        let put = seen.iter().find(|r| r.method == "PUT").unwrap();
        assert_eq!(put.target, "/api/v1/drivers/files/my%20driver.c4z");
        assert_eq!(put.header("content-type"), Some("application/octet-stream"));
        assert_eq!(put.body, c4z);
    }
    assert_eq!(rest.get_driver("my driver.c4z").await.unwrap(), c4z);
    assert_eq!(rest.driver_info("light.c4i").await.unwrap()["size"], 13);
    assert_eq!(rest.list_all_drivers().await.unwrap().len(), 2);

    // Refused before anything is sent.
    let before = state.seen.lock().unwrap().len();
    assert!(matches!(rest.put_driver("x.txt", b"x").await, Err(Error::Invalid(_))));
    assert!(matches!(rest.put_driver("x.c4z", b"not a zip").await, Err(Error::Invalid(_))));
    assert!(matches!(rest.put_driver("../x.c4i", b"<devicedata/>").await, Err(Error::Invalid(_))));
    assert_eq!(state.seen.lock().unwrap().len(), before);

    // An error status is an error that names the status, not a value.
    let e = rest.driver_info("missing.c4i").await.unwrap_err().to_string();
    assert!(e.contains("404"), "{e}");
}
