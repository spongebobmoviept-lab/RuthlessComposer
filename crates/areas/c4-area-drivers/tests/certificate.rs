//! Driver files go over with the certificate the person connected with, not with one from the start of the program.
use c4_ctx::c4_core::Identity;
use c4_ctx::{Ctx, CtxConfig};

#[tokio::test]
async fn the_certificate_of_the_open_session_is_used() {
    let dir = std::env::temp_dir().join(format!("c4-certificate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ctx = Ctx::new(CtxConfig { target: None, default_identity: None, reconnect: false, data_dir: dir.clone(), ..CtxConfig::default() });
    let without = c4_area_drivers::project::controller_files(&ctx).await.unwrap_err();
    assert_eq!(without.code, "not_connected");
    // Nothing answers there; what counts is that it is tried with this certificate.
    let _ = ctx.connect("127.0.0.1", Some(1), Some(Identity::new(dir.join("cert.pem"), dir.join("key.pem")))).await;
    let tried = c4_area_drivers::project::controller_files(&ctx).await.unwrap_err();
    assert_eq!(tried.code, "file_service", "{tried:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}
