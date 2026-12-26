//! Really goes to the internet, on every system, before a version goes out:
//! `cargo test -p c4-core --test live_internet -- --ignored --nocapture`. Signs in nowhere and sends nothing but a name.
use std::pin::Pin;
use std::time::Duration;

#[tokio::test]
#[ignore = "needs the internet"]
async fn every_service_shows_a_certificate_we_trust() {
    println!("{} authorities known", c4_core::trust::known());
    let mut bad = vec![];
    for host in ["services.control4.com", "apis.control4.com", "drivers.control4.com", "update.control4.com", "app.ovrc.com", "api.ovrc.com", "speed.cloudflare.com", "www.google.com", "github.com"] {
        let tried = async {
            let tcp = tokio::net::TcpStream::connect((host, 443)).await.map_err(|e| e.to_string())?;
            let ssl = c4_core::trust::connector().and_then(|c| c.configure()).and_then(|c| c.into_ssl(host)).map_err(|e| e.to_string())?;
            let mut s = tokio_openssl::SslStream::new(ssl, tcp).map_err(|e| e.to_string())?;
            Pin::new(&mut s).connect().await.map_err(|e| e.to_string())
        };
        match tokio::time::timeout(Duration::from_secs(15), tried).await.unwrap_or_else(|_| Err("no answer in time".into())) {
            Ok(()) => println!("ok   {host}"),
            Err(e) => { println!("BAD  {host}: {e}"); bad.push(host) }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[tokio::test]
#[ignore = "needs the internet"]
async fn a_false_certificate_is_still_refused() {
    for host in ["self-signed.badssl.com", "wrong.host.badssl.com", "expired.badssl.com"] {
        let tcp = tokio::net::TcpStream::connect((host, 443)).await.unwrap();
        let ssl = c4_core::trust::connector().unwrap().configure().unwrap().into_ssl(host).unwrap();
        let mut s = tokio_openssl::SslStream::new(ssl, tcp).unwrap();
        assert!(Pin::new(&mut s).connect().await.is_err(), "{host} was trusted");
        println!("refused {host}");
    }
}
