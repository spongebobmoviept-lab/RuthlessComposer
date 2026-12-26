//! A connection to a website that something on the way spoils.

#[allow(dead_code)]
mod common {
    pub mod tlskit;
}
use common::tlskit;
use openssl::ssl::Ssl;

#[tokio::test]
async fn a_website_that_is_not_trusted_or_cuts_off_is_said_in_plain_words() {
    use tokio::net::{TcpListener, TcpStream};
    let (cert, key) = tlskit::make_cert("website.test", None, false);
    let ctx = tlskit::server_ctx(&cert, &key, false);
    let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let at = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (s, _) = l.accept().await.unwrap();
        let mut s = tokio_openssl::SslStream::new(Ssl::new(&ctx).unwrap(), s).unwrap();
        let _ = std::pin::Pin::new(&mut s).accept().await;
        // The second one is dropped without a word, as a firewall does.
        drop(l.accept().await.unwrap());
    });
    let e = c4_core::trust::secure("website.test", TcpStream::connect(at).await.unwrap()).await.err().unwrap();
    assert!(e.contains("not with a certificate"), "{e}");
    let e = c4_core::trust::secure("website.test", TcpStream::connect(at).await.unwrap()).await.err().unwrap();
    assert!(e.contains("cut off"), "{e}");
}
