//! Area `docs`: the documentation of every device, inside the program.
//!
//! Where a guide comes from, the surest first:
//! * the manual inside a **driver**, and the links in it (right driver, right device);
//! * **Control4's public list** of documents, by model number, and the guides their site has but
//!   the list leaves out;
//! * the public **Composer Pro help** with its own word index;
//! * Control4's **support page**, for a dealer who is signed in ([`support`]).
//!
//! Only what somebody opens is fetched ([`net`] is the good guest), and it stays on this computer
//! for a job without internet: the document, its words for the search and for an AI, and the
//! person's own notes. Nothing of it is ever part of the program or the repository.

pub mod desk;
pub mod help;
pub mod links;
pub mod list;
pub mod net;
pub mod page;
pub mod pdf;
pub mod progress;
#[doc(hidden)]
pub mod sample;
pub mod save;
pub mod search;
pub mod sheet;
pub mod store;
pub mod support;

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};
use desk::{now, told, Desk, Look};
use list::Device;
use net::Net;
use std::sync::Arc;
use support::{Support, Trouble};

/// The area key: `POST /api/docs/<op>`.
pub const KEY: &str = "docs";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("status", "What is known and kept: how old the list of guides and the help's contents are, how many guides are saved on this computer and where, and how far saving the project's guides is"),
    OpInfo::read("for_item", "The guides of one device of the open project: its driver's own manual, the guides that manual points to, and the maker's guides for the same model. Every guide says why it is there. look: false leaves out asking the maker's site for guides its list does not name; quick: true asks it for the installation guide only, which is there at once, while a no takes the site many seconds")
        .args("{ id: number, look?: boolean, quick?: boolean }"),
    OpInfo::read("for_model", "The same for a device that is not in a project: give the driver file, or maker and model")
        .args("{ maker?: string, model?: string, name?: string, file?: string, look?: boolean, quick?: boolean }")
        .example(r#"{"maker":"Control4","model":"C4-CORE5","look":false}"#),
    OpInfo::read("for_project", "Every kind of device in the open project with its guides"),
    OpInfo::read("search", "Search names of guides and products, model numbers, the Composer Pro help, and the words of every guide and note saved here. inside gives the page and the line. Without internet what is saved is still searched")
        .args("{ text: string, limit?: number }")
        .example(r#"{"text":"identify zigbee"}"#),
    OpInfo::read("help", "The contents list of the Composer Pro help. Open a topic with open and its id"),
    OpInfo::read("open", "Open a guide by its id or its address: fetched when it is not here yet, then kept. Says where the file is and how many pages it has. again: true fetches it anew; problem then says why this is still the old copy")
        .args("{ id?: string, link?: string, again?: boolean }"),
    OpInfo::read("opening", "How far a guide is that is being fetched right now: what is done, how many bytes came and of how many (total is null when the site does not say), and for how many seconds. opening: false means that it is not on its way")
        .args("{ id: string }")
        .quiet(),
    OpInfo::read("all", "Every guide of the maker's public list, by brand and product, with its kind. Declarations, brochures and the like are left out (hidden says how many) unless papers is true")
        .args("{ papers?: boolean }"),
    OpInfo::read("for_models", "Guides for a list of devices from elsewhere (OvrC, a scan of the network): each with the guides this computer knows of. Nothing is asked of a site for it, except the maker's list the first time")
        .args("{ models: [{ maker?: string, model?: string, name?: string }] }"),
    OpInfo::read("pictures", "Bring the pictures of a saved help page here, a few at a time; left says how many are missing").args("{ id: string }"),
    OpInfo::read("read", "The words of one page of a guide (fetched when it is not here yet). to reads on up to that page")
        .args("{ id?: string, link?: string, page?: number, to?: number }"),
    OpInfo::read("saved", "Every guide and note kept on this computer"),
    OpInfo::read("note_get", "The person's own note on a model, as Markdown").args("{ id?: number, key?: string, maker?: string, model?: string, name?: string, file?: string }"),
    OpInfo::read("refresh", "Read the list of guides and the contents of the help from the maker's site again. This happens on its own once a month"),
    OpInfo::read("support_status", "Is somebody signed in at Control4's support page (tech.control4.com), and why not any more. The person signs in with the dealer account under Remote System"),
    OpInfo::read("support_search", "Search Control4's support page: driver documentation, support articles and patches. Open what it finds with open or read and its id. Finds nothing while nobody is signed in; missing names what could not be looked through")
        .args("{ text: string, limit?: number }")
        .example(r#"{"text":"zigbee"}"#),
    OpInfo::read("support_for_device", "What the support page has for one device, by maker and model: only what names the model")
        .args("{ id?: number, maker?: string, model?: string, name?: string, file?: string }")
        .example(r#"{"maker":"Control4","model":"C4-CORE5"}"#),
    OpInfo::write("support_sign_out", "Sign out of Control4's support page. What was opened stays on this computer").local(),
    OpInfo::write("note_set", "Write the person's own note on a model (Markdown, kept on this computer, the same for every project). Empty text removes it")
        .args("{ id?: number, key?: string, maker?: string, model?: string, name?: string, file?: string, text: string }")
        .local(),
    OpInfo::write("save_for_project", "Save every useful guide of the devices in the open project for a job without internet. It runs on its own; status tells how far it is").local(),
    OpInfo::write("save_all", "Save every useful guide of the maker's list, for jobs without internet: many hundreds, so it takes a long time. It runs on its own, status tells how far it is, save_stop stops it, and the next time it goes on with what is missing").local(),
    OpInfo::write("save_stop", "Stop saving. What was saved stays").local(),
    OpInfo::write("forget", "Remove a saved guide from this computer. It can be fetched again").args("{ id: string }").local(),
];

/// Run one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    dispatch_with(op, args, ctx, net::web()).await
}

/// Run one op with another way to the documents (tests bring their own).
pub async fn dispatch_with(op: &str, args: Value, ctx: &Ctx, net: Arc<dyn Net>) -> AreaResult {
    dispatch_to(op, args, ctx, net, support::page()).await
}
/// The same, and with another support page.
pub async fn dispatch_to(op: &str, args: Value, ctx: &Ctx, net: Arc<dyn Net>, page: Arc<Support>) -> AreaResult {
    if !OPS.iter().any(|o| o.name == op) {
        return Err(AreaError::unknown_op(KEY, op));
    }
    // Somebody waits for these. Asking a site for guides its list does not name can wait.
    let looks = matches!(op, "for_item" | "for_model") && args["look"] != false;
    if looks {
        return run(op, args, ctx, net, page).await;
    }
    progress::first(None, run(op, args, ctx, net, page)).await
}

fn look(a: &Args) -> AreaResult<Look> { Ok(match (a.bool_or("look", true)?, a.bool_or("quick", false)?) { (false, _) => Look::No, (_, true) => Look::Quick, _ => Look::All }) }
async fn run(op: &str, args: Value, ctx: &Ctx, net: Arc<dyn Net>, page: Arc<Support>) -> AreaResult {
    let a = Args::new(args);
    let d = Desk { support: page, ..Desk::new(ctx, net)? };
    match op {
        "status" => status(&d).await,
        "for_item" => {
            let id = a.i64("id")?;
            let look = look(&a)?;
            let m = of_item(&d, id).await?;
            let mut v = serde_json::to_value(Box::pin(d.shelf(m.device, look)).await)?;
            v["items"] = json!(m.items);
            Ok(v)
        }
        "for_model" => {
            let dev = device(&a)?;
            Ok(serde_json::to_value(Box::pin(d.shelf(dev, look(&a)?)).await)?)
        }
        "for_project" => {
            let mut out = Vec::new();
            let mut problem = None;
            for m in save::models(&d).await? {
                let s = Box::pin(d.shelf(m.device, Look::No)).await;
                problem = problem.or(s.problem.clone());
                let mut v = serde_json::to_value(s)?;
                v["items"] = json!(m.items);
                out.push(v);
            }
            Ok(json!({ "devices": out, "problem": problem }))
        }
        "for_models" => {
            let models: Vec<Device> = a.parse_key("models")?;
            let mut out = Vec::new();
            let mut problem = None;
            for m in models.into_iter().filter(|m| !m.model.trim().is_empty() || !m.name.trim().is_empty()).take(500) {
                let s = Box::pin(d.shelf(m, Look::No)).await;
                problem = problem.or(s.problem.clone());
                out.push(s);
            }
            Ok(json!({ "devices": out, "problem": problem }))
        }
        "all" => {
            let papers = a.bool_or("papers", false)?;
            let x = d.index().await?;
            let kept = d.store.kept();
            let (shown, hidden): (Vec<_>, Vec<_>) = x.all().into_iter().partition(|(_, e, _)| papers || e.order() < list::MORE);
            let rows: Vec<Value> = shown.iter().map(|(brand, e, product)| json!({ "brand": brand, "product": product, "id": e.id, "title": e.title, "kind": list::plain_kind(&e.kind), "link": links::address(&e.id), "format": e.format, "revision": e.revision, "saved": kept.saved.get(&e.id).is_some_and(|s| d.store.there(s)), "here": e.readable() })).collect();
            Ok(json!({ "guides": rows, "hidden": hidden.len(), "read_on": x.list.read_on }))
        }
        "opening" => Ok(progress::told(d.store.dir.clone(), a.str("id")?)),
        "search" => search::search(&d, a.str("text")?, a.i64_or("limit", 40)?.clamp(1, 500) as usize).await,
        "help" => {
            let h = d.help().await?;
            let kept = d.store.kept();
            let topics: Vec<Value> = h.topics.iter().map(|t| json!({ "id": t.id, "title": t.title, "depth": t.depth, "saved": kept.saved.contains_key(&t.id) })).collect();
            Ok(json!({ "read_on": h.read_on, "words": h.words.is_some(), "topics": topics }))
        }
        "open" => {
            let (id, again) = (wanted(&a)?, a.bool_or("again", false)?);
            match open(&d, id.clone(), again).await {
                Ok((id, s)) => Ok(told(&d.store, &id, &s)),
                // The copy that is here is better than an excuse, but nobody may take it for the newest one.
                Err(e) if again => {
                    let kept = d.store.kept();
                    let id = kept.real(&id);
                    let Some(s) = kept.saved.get(id).filter(|s| d.store.there(s)) else { return Err(e) };
                    let mut v = told(&d.store, id, s);
                    v["problem"] = json!(e.message);
                    Ok(v)
                }
                Err(e) => Err(e),
            }
        }
        "pictures" => {
            let left = Box::pin(d.pictures(a.str("id")?, 6)).await?;
            Ok(json!({ "id": a.str("id")?, "left": left }))
        }
        "read" => {
            let id = wanted(&a)?;
            if let Some(name) = id.strip_prefix("note/") {
                let (text, _) = d.store.note(&store::slug(name)).ok_or_else(|| AreaError::not_found("There is no such note."))?;
                return Ok(json!({ "id": id, "title": "My notes", "page": 1, "to": 1, "pages": 1, "text": text }));
            }
            let (id, s) = open(&d, id, false).await?;
            let words = d.store.words(&s);
            let page = a.i64_or("page", 1)?.max(1) as usize;
            let to = (a.i64_or("to", page as i64)?.max(page as i64) as usize).min(page + 19).min(words.len());
            if page > words.len() {
                return Err(AreaError::not_found(format!("This guide has {} page{}.", words.len(), if words.len() == 1 { "" } else { "s" })));
            }
            let text = words[page - 1..to].join("\n\n");
            let empty = text.trim().is_empty();
            Ok(json!({ "id": id, "title": s.title, "page": page, "to": to, "pages": words.len(), "text": text, "note": if empty { Some("There are no words on this page, only pictures.") } else { None } }))
        }
        "saved" => {
            let kept = d.store.kept();
            let mut list: Vec<Value> = kept.saved.iter().filter(|(_, s)| d.store.there(s)).map(|(id, s)| told(&d.store, id, s)).collect();
            list.sort_by_key(|v| v["title"].as_str().unwrap_or_default().to_lowercase());
            let notes: Vec<Value> = d.store.notes().into_iter().map(|n| json!({ "id": format!("note/{}", n.key), "title": n.about, "text": n.text })).collect();
            Ok(json!({ "guides": list, "notes": notes, "folder": d.store.dir.display().to_string() }))
        }
        "refresh" => {
            d.try_again();
            let l = d.fetch_list().await?;
            ctx.invalidate("docs:index");
            // The help is read again by the next one who asks, with its words after it.
            if let Some(mut h) = d.store.help() {
                h.read_on = 0;
                d.store.put_help(&h)?;
            }
            ctx.invalidate("docs:help");
            d.help().await?;
            ctx.emit(KEY, "changed", json!({}));
            Ok(json!({ "guides": l.docs.len(), "products": l.products.len() }))
        }
        "support_status" => Ok(d.support.status()),
        "support_search" => {
            let limit = a.i64_or("limit", 40)?.clamp(1, 200) as usize;
            let r = d.support.search(a.str("text")?).await;
            of_support(&d, r, limit)
        }
        "support_for_device" => {
            // Nothing is looked up for somebody who is signed out.
            if !d.support.signed_in() {
                return of_support(&d, Ok(Default::default()), 0);
            }
            let mut dev = match a.opt_i64("id")? {
                Some(id) => of_item(&d, id).await?.device,
                None => device(&a)?,
            };
            d.fill(&mut dev).await;
            let r = d.support.of_device(&dev).await;
            of_support(&d, r, 20)
        }
        "support_sign_out" => {
            let v = d.support.sign_out().await;
            ctx.emit(KEY, "changed", json!({}));
            Ok(v)
        }
        "note_get" => {
            let (dev, key) = noted(&d, &a).await?;
            let (text, on) = d.store.note(&key).unwrap_or_default();
            Ok(json!({ "key": key, "device": dev, "text": text, "changed_on": if on > 0 { Some(on) } else { None } }))
        }
        "note_set" => {
            let (dev, key) = noted(&d, &a).await?;
            let about = [&dev.name, &dev.model, &dev.file].into_iter().find(|t| !t.is_empty()).cloned().unwrap_or_default();
            d.store.put_note(&key, &about, a.str("text")?)?;
            ctx.emit(KEY, "changed", json!({ "note": key }));
            Ok(json!({ "key": key, "saved": true }))
        }
        "save_for_project" => {
            // Said here and not later by the job: there is no project.
            d.ctx.items().await?;
            save::start(&d, save::What::Project)
        }
        "save_all" => save::start(&d, save::What::All),
        "save_stop" => save::stop(&d),
        "forget" => {
            let id = a.str("id")?;
            if let Some(n) = id.strip_prefix("note/") {
                d.store.put_note(&store::slug(n), "", "")?;
            } else if !d.store.forget(d.store.kept().real(id))? {
                return Err(AreaError::not_found("This guide is not saved here."));
            }
            ctx.emit(KEY, "changed", json!({}));
            Ok(json!({ "forgotten": id }))
        }
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// Open a guide. It goes on when nobody waits any more (the program stops waiting after two minutes, a large guide on a
/// slow line needs longer), and two who want the same one share the way.
async fn open(d: &Desk, id: String, again: bool) -> AreaResult<(String, store::Saved)> {
    type Ways = std::sync::Mutex<std::collections::HashMap<(std::path::PathBuf, String), Arc<tokio::sync::Mutex<()>>>>;
    static WAYS: std::sync::OnceLock<Ways> = std::sync::OnceLock::new();
    let way = {
        let mut all = WAYS.get_or_init(Default::default).lock().unwrap();
        all.retain(|_, w| Arc::strong_count(w) > 1);
        all.entry((d.store.dir.clone(), id.clone())).or_default().clone()
    };
    let d = d.clone();
    let told = progress::Opening::new(d.store.dir.clone(), &id);
    let work = tokio::spawn(async move {
        progress::first(Some(told.way.clone()), async {
            let _one = way.lock().await;
            Box::pin(d.open(&id, again)).await
        })
        .await
    });
    work.await.map_err(|_| AreaError::internal("Opening this guide broke off. Try it again."))?
}

/// What the support page found, as guides. Nobody signed in: nothing, and no fault.
fn of_support(d: &Desk, found: Result<support::Found, Trouble>, limit: usize) -> AreaResult {
    let f = match found {
        Err(Trouble::SignedOut) => Default::default(),
        f => f?,
    };
    let kept = d.store.kept();
    let rows: Vec<Value> = f.hits.iter().take(limit).map(|h| {
        let id = h.id();
        json!({ "link": links::address(&id), "saved": kept.saved.get(&id).is_some_and(|s| d.store.there(s)), "id": id, "title": h.title, "kind": h.kind, "date": h.date, "line": h.line, "format": "html", "here": true })
    }).collect();
    let mut v = d.support.status();
    (v["guides"], v["total"], v["missing"], v["problem"]) = (json!(rows), json!(f.hits.len()), json!(f.missing), json!(f.problem));
    Ok(v)
}

/// Which guide is meant: by its name or by an address.
fn wanted(a: &Args) -> AreaResult<String> {
    if let Some(l) = a.opt_str("link")?.map(str::trim).filter(|l| !l.is_empty()) {
        let l = if l.contains("://") { l.to_string() } else { format!("https://{l}") };
        return links::id_of(&l).ok_or_else(|| AreaError::bad_request("This is not an address."));
    }
    match a.opt_str("id")?.map(str::trim).filter(|l| !l.is_empty()) {
        Some(i) => Ok(i.to_string()),
        None => Err(AreaError::bad_request("Say which guide: id or link.")),
    }
}

fn device(a: &Args) -> AreaResult<Device> {
    let get = |k: &str| -> AreaResult<String> { Ok(a.str_or(k, "")?.trim().to_string()) };
    let d = Device { maker: get("maker")?, model: get("model")?, name: get("name")?, file: get("file")? };
    if d == Device::default() {
        return Err(AreaError::bad_request("Say which device: file, or maker and model."));
    }
    Ok(d)
}

/// The device of a project item, with every item of the same kind; any of its faces will do.
async fn of_item(d: &Desk, id: i64) -> AreaResult<save::Model> {
    save::models(d).await?.into_iter().find(|m| m.items.iter().any(|i| i["id"] == id || i["device"] == id)).ok_or_else(|| AreaError::not_found(format!("Item {id} is not a device of this project.")))
}
/// Which device a note is about, and the name of the note. The search gives only that name.
async fn noted(d: &Desk, a: &Args) -> AreaResult<(Device, String)> {
    if let Some(k) = a.opt_str("key")?.map(|k| store::slug(k.strip_prefix("note/").unwrap_or(k))).filter(|k| !k.is_empty()) {
        return Ok((Device::default(), k));
    }
    let dev = match a.opt_i64("id")? {
        Some(id) => of_item(d, id).await?.device,
        None => {
            let mut dev = device(a)?;
            d.fill(&mut dev).await;
            dev
        }
    };
    let key = desk::note_key(&dev);
    Ok((dev, key))
}

async fn status(d: &Desk) -> AreaResult {
    // Looking at the page reads nothing from the internet by itself; `for_*`, `search` and `help` do.
    let list = d.store.list().map(|l| json!({ "guides": l.docs.len(), "products": l.products.len(), "read_on": l.read_on, "old": now() - l.read_on > desk::OLD }));
    let help = d.store.help().map(|h| json!({ "topics": h.topics.iter().filter(|t| !t.id.is_empty()).count(), "read_on": h.read_on, "words": h.words.is_some() }));
    let kept = d.store.kept();
    let there: Vec<_> = kept.saved.values().filter(|s| d.store.there(s)).collect();
    Ok(json!({
        "list": list,
        "help": help,
        "saved": { "count": there.len(), "bytes": there.iter().map(|s| s.bytes).sum::<u64>(), "folder": d.store.dir.display().to_string() },
        "job": save::status(d),
    }))
}

#[cfg(test)]
mod tests;
