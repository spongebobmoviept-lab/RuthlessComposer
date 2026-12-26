//! Every secure connection to a website goes through `c4_core::trust`. A connector made anywhere else works on Linux and
//! fails on Windows and on a Mac, so it may not come back.
use std::path::{Path, PathBuf};

/// These speak to devices in the house or to Control4's own authority, never to a website.
const OWN: &[&str] = &[
    "crates/c4-core/src/trust.rs",
    "crates/c4-core/src/director.rs",
    "crates/c4-core/src/sysman.rs",
    "crates/c4-core/src/cloud/relay.rs",
    "crates/areas/c4-area-tools/src/sysline.rs",
    "crates/areas/c4-area-migrate/src/sysman.rs",
    // Any address somebody asks for; it calls `trust::teach` (checked below).
    "net/crates/c4-area-net/src/http.rs",
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (p, n) = (f.path(), f.file_name().to_string_lossy().to_string());
        if p.is_dir() {
            if !n.starts_with("target") && !n.starts_with('.') && n != "tests" { sources(&p, out) }
        } else if n.ends_with(".rs") { out.push(p) }
    }
}

#[test]
fn nobody_goes_around_the_shared_connection() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let mut all = vec![];
    for d in ["crates", "app", "net"] { sources(&root.join(d), &mut all) }
    assert!(all.len() > 100, "the source was not found");
    let mut bad = vec![];
    for f in all {
        let name = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        let makes = ["SslConnector::builder", "SslContext::builder(SslMethod::tls_client", "SslContextBuilder::new", "native_tls::", "reqwest::"].iter().any(|w| text.contains(w));
        if makes && !OWN.contains(&name.as_str()) { bad.push(name) }
    }
    assert!(bad.is_empty(), "use c4_core::trust::connector() in: {bad:?}");
    let any = std::fs::read_to_string(root.join("net/crates/c4-area-net/src/http.rs")).unwrap();
    assert!(any.contains("trust::teach"), "the Network pages must know the authorities too");
}
