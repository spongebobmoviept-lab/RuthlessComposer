//! Read every driver file under a folder (sub-folders included) and say what was found.
//!
//!     cargo run --example driver_scan -- ~/.local/share/c4composer/drivers [--json] [--find WORDS]
//!
//! Reads only. A `.c4z` is opened in memory and only its `driver.xml` is read.

use c4_core::drivers::{self, DriverInfo};
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if matches!(
            p.extension().and_then(|x| x.to_str()).map(str::to_lowercase).as_deref(),
            Some("c4i" | "c4z")
        ) {
            out.push(p);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(dir) = args.first() else {
        eprintln!("usage: driver_scan <folder> [--json] [--find WORDS]");
        std::process::exit(2);
    };
    let json = args.iter().any(|a| a == "--json");
    let find = args.iter().position(|a| a == "--find").and_then(|i| args.get(i + 1));
    let mut files = Vec::new();
    walk(Path::new(dir), &mut files);
    files.sort();
    let (mut ok, mut bad, mut loose): (Vec<DriverInfo>, Vec<(String, String)>, usize) = (Vec::new(), Vec::new(), 0);
    for f in &files {
        match drivers::parse_driver_file(f) {
            Ok(d) => ok.push(d),
            Err(e) => {
                // A loose file still gives its name and maker.
                let named = std::fs::read(f)
                    .ok()
                    .and_then(|b| drivers::describe(&f.to_string_lossy(), &b).ok())
                    .is_some();
                if named {
                    loose += 1;
                }
                bad.push((f.to_string_lossy().to_string(), e.to_string()));
            }
        }
    }
    if let Some(q) = find {
        for d in drivers::search(&ok, q) {
            println!(
                "{}  |  {}  |  {}  |  {}",
                d.name.as_deref().unwrap_or("?"),
                d.manufacturer.as_deref().unwrap_or("?"),
                d.model.as_deref().unwrap_or("?"),
                Path::new(&d.file).file_name().and_then(|n| n.to_str()).unwrap_or("?")
            );
        }
        return;
    }
    let s = drivers::stats(&ok);
    if json {
        println!(
            "{}",
            serde_json::json!({ "files": files.len(), "parsed": ok.len(), "failed": bad.len(), "failed_but_named": loose,
                "stats": s, "properties": ok.iter().map(|d| d.properties.len()).sum::<usize>(),
                "agents": ok.iter().filter(|d| d.agent).count() })
        );
    } else {
        println!("{} files: {} read, {} not well-formed ({} of those still give a name)", files.len(), ok.len(), bad.len(), loose);
        println!(
            "{} commands, {} conditions, {} events, {} variables, {} connections",
            s.commands, s.conditions, s.events, s.variables, s.connections
        );
        for (f, e) in bad.iter().take(10) {
            println!("  not read: {} ({})", Path::new(f).file_name().and_then(|n| n.to_str()).unwrap_or("?"), e.rsplit(": ").next().unwrap_or(""));
        }
    }
}
