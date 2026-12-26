//! The area by hand: `cargo run -p c4-area-docs --example docs -- search '{"text":"reset"}'`.
//!
//! * `C4D_DATA_DIR` says where things are kept, `C4_DOCS_TAPE` keeps every answer of the makers'
//!   sites and gives it again, so that trying things out never asks them twice;
//! * `take-list <file>` puts a list that was fetched before into the data folder;
//! * `try-list` asks the maker's site for the list of one product only (small), the way the program asks for all;
//! * `page <file> [number]` shows what is read out of a PDF, and how long it takes;
//! * `drivers [all]` tells which drivers of the library on this computer find a guide.
use c4_area_docs::{desk::{Desk, Look}, dispatch, list, net, pdf, sample};
use c4_ctx::{Ctx, CtxConfig, Value};
use std::collections::BTreeMap;

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let what = a.first().map(String::as_str).unwrap_or("status");
    let ctx = Ctx::new(CtxConfig::from_env());
    match what {
        "take-list" => {
            let l = list::read(&std::fs::read(&a[1]).expect("the file"), c4_area_docs::desk::now()).expect("a list");
            println!("{} guides, {} products", l.docs.len(), l.products.len());
            Desk::new(&ctx, net::web()).unwrap().store.put_list(&l).unwrap();
        }
        "try-list" => {
            let t = std::time::Instant::now();
            let got = net::web().ask(net::How::Form("product=core-5&exclude_doc_file_text=true"), list::ADDRESS).await.unwrap_or_else(|e| panic!("{e:?}"));
            let l = list::read(&got.body, 0).expect("a list");
            println!("{} KB in {:?}: {} guides, {} products", got.body.len() / 1000, t.elapsed(), l.docs.len(), l.products.len());
            l.docs.iter().for_each(|d| println!("  {} | {}", d.id, d.title));
        }
        "sample" => std::fs::write(&a[1], sample::pdf(&[&["Example", "One"], &["Two"]])).unwrap(),
        "page" => {
            let t = std::time::Instant::now();
            let p = pdf::load(std::fs::read(&a[1]).expect("the file")).unwrap();
            println!("{} pages, opened in {:?}, called {:?}", p.pages().len(), t.elapsed(), pdf::title(&p));
            for c in pdf::chapters(&p) {
                println!("{}{} ... {}", "  ".repeat(c.depth), c.title, c.page + 1);
            }
            let t = std::time::Instant::now();
            let all = pdf::words(&p).iter().map(String::len).sum::<usize>();
            println!("{all} letters of all pages in {:?}", t.elapsed());
            let n = a.get(2).and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).max(1) - 1;
            let t = std::time::Instant::now();
            let one = pdf::page(&p, n);
            println!("page {} is {:?}, {} letters in {:?}", n + 1, one.size, one.letters.len(), t.elapsed());
            println!("pictures: {:?}", one.pictures.iter().map(|a| a.map(|v| v.round())).collect::<Vec<_>>());
            for l in &one.links {
                println!("  {:?} {:?}", l.to, l.area.map(|v| v.round()));
            }
            if a.len() > 3 {
                println!("{}", one.text);
            }
        }
        "drivers" => drivers(&ctx, a.get(1).is_some_and(|x| x == "all")).await,
        op => {
            let args = a.get(1).map(|t| serde_json::from_str(t).expect("JSON")).unwrap_or(Value::Null);
            let t = std::time::Instant::now();
            match dispatch(op, args, &ctx).await {
                Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap()),
                Err(e) => println!("{} {}: {}", e.status, e.code, e.message),
            }
            eprintln!("{} ms", t.elapsed().as_millis());
            // The help reads its words after it has answered.
            if op == "help" || op == "search" {
                tokio::time::sleep(std::time::Duration::from_secs(a.get(2).and_then(|s| s.parse().ok()).unwrap_or(0))).await;
            }
        }
    }
}

async fn drivers(ctx: &Ctx, all: bool) {
    let d = Desk::new(ctx, net::web()).unwrap();
    let lib = c4_area_drivers::library::get(ctx).await.unwrap();
    let ours = ["control4", "triad", "araknis", "pakedge", "luma", "snap one", "wattbox", "episode", "sunbrite", "clearview", "leaf"];
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for e in lib.drivers.iter().filter(|e| e.source == "file") {
        let s = &e.latest;
        let is_ours = ours.iter().any(|m| s.manufacturer.to_lowercase().contains(m));
        if !is_ours && !all {
            continue;
        }
        let dev = list::Device { file: s.file.clone(), maker: s.manufacturer.clone(), model: s.model.clone(), name: s.name.clone() };
        let shelf = d.shelf(dev, Look::No).await;
        let real = shelf.guides.iter().filter(|g| !g.id.starts_with("driver/")).count();
        let state = match (is_ours, real > 0, shelf.guides.is_empty(), shelf.product.is_some()) {
            (false, true, ..) => "other maker, guides",
            (false, ..) => "other maker, none",
            (_, true, ..) => "guides",
            (_, _, false, true) => "driver manual, product known",
            (_, _, false, false) => "driver manual only",
            (_, _, _, true) => "product known",
            _ => "nothing",
        };
        *count.entry(state).or_default() += 1;
        println!("{state} | {} | {} | {} | {} | {} | {}", s.file, s.manufacturer, s.model, s.name, shelf.product.unwrap_or_default(), shelf.guides.iter().map(|g| format!("{}={}", g.kind, g.id)).collect::<Vec<_>>().join(" ; "));
    }
    for (k, n) in count {
        println!("== {n} {k}");
    }
}
