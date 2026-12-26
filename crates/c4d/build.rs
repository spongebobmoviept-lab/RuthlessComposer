//! Makes sure the folder the UI is embedded from exists, so `cargo build` works before the
//! UI was ever built. The placeholder is replaced by `npm run build` in `ui/`.

use std::path::Path;

fn main() {
    let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/dist");
    let index = dist.join("index.html");
    if !index.exists() {
        let _ = std::fs::create_dir_all(&dist);
        let _ = std::fs::write(
            &index,
            "<!doctype html><meta charset=\"utf-8\"><title>c4d</title>\
             <body style=\"font:14px system-ui;background:#16181c;color:#d7dae0;padding:2rem\">\
             <h1>The UI is not built yet</h1>\
             <p>Run <code>npm install &amp;&amp; npm run build</code> in <code>native/ui</code>, \
             or start the dev server with <code>tools/dev.sh</code>.</p>\
             <p>The API is up: <a style=\"color:#6cb2ff\" href=\"/api/health\">/api/health</a></p>",
        );
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../ui/dist");
}
