//! `plan-to-xml plan.json folder…`: the project of a plan with a fixed time and fixed ids, to hold against another
//! version of the writer. The first folder that has a driver wins.
use c4_area_plan::{drivers::Drivers, writer::{write, Stamp}};
use std::{collections::HashMap, path::PathBuf};

fn walk(d: &std::path::Path, all: &mut HashMap<String, PathBuf>) {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v {
        if p.is_dir() { walk(&p, all); continue }
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if n.ends_with(".c4i") || n.ends_with(".c4z") { all.entry(n).or_insert(p); }
    }
}

fn main() {
    let mut a = std::env::args().skip(1);
    let plan = serde_json::from_str(&std::fs::read_to_string(a.next().expect("a plan")).unwrap()).unwrap();
    let mut all = HashMap::new();
    for d in a { walk(d.as_ref(), &mut all) }
    let stamp = Stamp { now: "2026-12-23T00:00:00Z".into(), project: "PROJECT".into(), places: "PLACES".into() };
    let t = std::time::Instant::now();
    let drivers = Drivers::new(|f| all.get(f).cloned());
    let got = write(&plan, &drivers, &stamp);
    match got {
        Ok(w) => {
            eprintln!("{} items, {} connections, {} variables, {} scripts, {} settings, {} guessed, {} drivers, in {:?}", w.items, w.connections, w.variables, w.scripts, w.settings.len(), w.guessed.len(), w.drivers.len(), t.elapsed());
            for ((i, b), n) in &w.meant { eprintln!("meant {i} {b} {n}") }
            print!("{}", w.xml);
        }
        Err(bad) => { for b in bad { eprintln!("- {b}") } std::process::exit(1) }
    }
}
