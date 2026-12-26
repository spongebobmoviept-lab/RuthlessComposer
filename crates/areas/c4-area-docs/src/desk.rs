//! One look into the documents: which guides a device has, and opening one of them.

use crate::list::{self, Device, Index};
use crate::net::{How, Miss, Net};
use crate::store::{Looked, Saved, Store, Unlisted};
use crate::support::{self, Support, Trouble};
use crate::{help, links, page, pdf, progress, KEY};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How far the maker's site is asked for guides that its list leaves out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look { No, /** The installation guide only. */ Quick, All }

/// How old the list, the help's contents and an answer about unlisted guides may get.
pub const OLD: i64 = 30 * 24 * 3600;
/// After a try without an answer, how long nobody is asked again.
const REST: Duration = Duration::from_secs(45);

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// One guide of a device, saved or not.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Guide {
    pub id: String,
    pub title: String,
    /// "Installation guide", "Data sheet"...
    pub kind: String,
    #[serde(skip)]
    pub order: u8,
    /// Why it is here: "from the driver's manual", "same model", "same product".
    pub why: String,
    pub link: String,
    /// `pdf`, `html`, `zip`... Empty: not known before it is opened.
    pub format: String,
    pub revision: String,
    pub saved: bool,
    /// The site has a newer one than the saved one.
    pub newer: bool,
    pub pages: Option<usize>,
    /// It is shown only after a dealer sign-in.
    pub sign_in: bool,
    /// It can be read here. A download or a film opens in the browser.
    pub here: bool,
}

/// All that is known about a device.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Shelf {
    pub device: Device,
    /// The name of its product in the maker's list.
    pub product: Option<String>,
    /// The useful ones, the most useful first.
    pub guides: Vec<Guide>,
    /// Declarations, brochures and the like.
    pub more: Vec<Guide>,
    /// Its driver file is on this computer.
    pub driver_here: bool,
    pub note: bool,
    /// Why the answer may be short, in plain words.
    pub problem: Option<String>,
}

pub struct Manual {
    pub kind: String,
    pub content: String,
    pub links: Vec<links::Found>,
}

type Tries = Mutex<HashMap<(PathBuf, &'static str), (Instant, AreaError)>>;
fn tries() -> &'static Tries {
    static T: OnceLock<Tries> = OnceLock::new();
    T.get_or_init(Default::default)
}

#[derive(Clone)]
pub struct Desk {
    pub ctx: Ctx,
    pub net: Arc<dyn Net>,
    pub support: Arc<Support>,
    pub store: Store,
}

impl Desk {
    pub fn new(ctx: &Ctx, net: Arc<dyn Net>) -> AreaResult<Desk> {
        Ok(Desk { ctx: ctx.clone(), net, support: support::page(), store: Store::of(ctx)? })
    }

    // ------------------------------------------------------------ the list and the help

    fn rested(&self, what: &'static str) -> AreaResult<()> {
        match tries().lock().unwrap().get(&(self.store.dir.clone(), what)) {
            Some((at, e)) if at.elapsed() < REST => Err(e.clone()),
            _ => Ok(()),
        }
    }
    fn tried<T>(&self, what: &'static str, r: Result<T, Miss>) -> AreaResult<T> {
        let key = (self.store.dir.clone(), what);
        match r {
            Ok(v) => {
                tries().lock().unwrap().remove(&key);
                Ok(v)
            }
            Err(m) => {
                let e = AreaError::from(m);
                tries().lock().unwrap().insert(key, (Instant::now(), e.clone()));
                Err(e)
            }
        }
    }
    /// Ask again although the last try failed.
    pub fn try_again(&self) {
        tries().lock().unwrap().retain(|(d, _), _| *d != self.store.dir);
    }

    pub async fn fetch_list(&self) -> AreaResult<list::List> {
        self.rested("list")?;
        let r = match self.net.ask(How::Form(list::FORM), list::ADDRESS).await {
            Ok(g) => list::read(&g.body, now()).ok_or_else(|| Miss::Odd("the list is made in a new way".into())),
            Err(e) => Err(e),
        };
        let l = self.tried("list", r)?;
        self.store.put_list(&l)?;
        Ok(l)
    }
    /// The list, read from the site the first time and again when it is older than 30 days. An old
    /// one is used right away while the new one is on its way.
    pub async fn index(&self) -> AreaResult<Arc<Index>> {
        self.ctx
            .cached("docs:index", Duration::from_secs(6 * 3600), || async {
                let l = match self.store.list() {
                    Some(l) => {
                        if now() - l.read_on > OLD {
                            self.later();
                        }
                        l
                    }
                    None => self.fetch_list().await?,
                };
                Ok(Index::new(Arc::new(l)))
            })
            .await
    }
    fn later(&self) {
        let me = self.clone();
        tokio::spawn(async move {
            if me.fetch_list().await.is_ok() {
                me.changed("docs:index");
            }
        });
    }
    /// Something here is new: whoever shows it reads it again.
    pub fn changed(&self, forget: &str) {
        self.ctx.invalidate(forget);
        self.ctx.emit(KEY, "changed", json!({}));
    }

    /// The contents of the help. Its word index follows on its own a few seconds later.
    pub async fn help(&self) -> AreaResult<Arc<help::Help>> {
        self.ctx
            .cached("docs:help", Duration::from_secs(6 * 3600), || async {
                let have = self.store.help();
                let h = match have {
                    Some(h) if now() - h.read_on < OLD => h,
                    old => {
                        let r = match self.rested("help") {
                            Ok(()) => {
                                let r = help::contents(&*self.net, now()).await;
                                self.tried("help", r)
                            }
                            Err(e) => Err(e),
                        };
                        match (r, old) {
                            (Ok(mut h), old) => {
                                // The old words are better than none until the new ones are here.
                                h.words = old.and_then(|o| o.words);
                                self.store.put_help(&h)?;
                                self.words_later();
                                h
                            }
                            (Err(_), Some(old)) => old,
                            (Err(e), None) => return Err(e),
                        }
                    }
                };
                if h.words.is_none() {
                    self.words_later();
                }
                Ok(h)
            })
            .await
    }
    fn words_later(&self) {
        static BUSY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
        let dir = self.store.dir.clone();
        {
            let mut b = BUSY.lock().unwrap();
            if self.rested("words").is_err() || b.contains(&dir) {
                return;
            }
            b.push(dir.clone());
        }
        let me = self.clone();
        tokio::spawn(async move {
            let r = help::words(&*me.net).await;
            if let (Ok(w), Some(mut h)) = (me.tried("words", r), me.store.help()) {
                h.words = Some(w);
                if me.store.put_help(&h).is_ok() {
                    me.changed("docs:help");
                }
            }
            BUSY.lock().unwrap().retain(|d| *d != dir);
        });
    }

    // ------------------------------------------------------------ devices

    /// What the driver library of this computer says about a driver file.
    pub async fn fill(&self, d: &mut Device) -> bool {
        if d.file.is_empty() {
            return false;
        }
        let Ok(lib) = c4_area_drivers::library::get(&self.ctx).await else { return false };
        let Some(e) = c4_area_drivers::library::find(&lib, &d.file) else { return false };
        for (have, says) in [(&mut d.maker, &e.latest.manufacturer), (&mut d.model, &e.latest.model), (&mut d.name, &e.latest.name)] {
            if have.trim().is_empty() {
                *have = says.trim().to_string();
            }
        }
        e.source == "file"
    }
    /// The manual inside a driver, and the guides it points to.
    pub async fn manual(&self, file: &str) -> Option<Arc<Manual>> {
        if file.is_empty() {
            return None;
        }
        // That a driver has none is remembered too: most have none.
        let key = format!("docs:manual:{}", file.to_lowercase());
        let found = self.ctx.cached(&key, Duration::from_secs(300), || async {
            let v = Box::pin(c4_area_system::dispatch("driver_doc", json!({ "file": file }), &self.ctx)).await?;
            let content = v["content"].as_str().unwrap_or_default().to_string();
            if v["available"] != true || content.trim().is_empty() {
                return Ok(None);
            }
            Ok(Some(Arc::new(Manual { kind: v["kind"].as_str().unwrap_or("text").to_string(), links: links::in_manual(&content), content })))
        });
        (*found.await.ok()?).clone()
    }

    /// Ask the site for the guides of a product that its list leaves out (most installation guides
    /// of controllers are such). A handful of tiny requests, once in 30 days.
    async fn look(&self, slug: &str, lighting: bool, listed: &[String], quick: bool) -> Result<Looked, Miss> {
        if let Some(l) = self.store.kept().looked.get(slug).filter(|l| now() - l.on < OLD) {
            return Ok(l.clone());
        }
        let has = |w: &str| listed.iter().any(|k| k.contains(w));
        // What a quick look found stands here without a date: it is shown, and the whole look still comes.
        let mut out = Looked { on: now(), found: self.store.kept().looked.get(slug).filter(|l| l.on == 0).map(|l| l.found.clone()).unwrap_or_default() };
        // One of each group is enough: they are the same guide under another name.
        let mut groups: Vec<Vec<&str>> = Vec::new();
        if !has("install") && !out.found.iter().any(|f| f.kind.contains("install")) {
            groups.push(if lighting { vec!["dealer-installation-guide", "installation-guide", "installation-guide-120v277v", "installation-guide-120v"] } else { vec!["dealer-installation-guide", "installation-guide"] });
        }
        if !has("quick") {
            groups.push(vec!["quick-start-guide", "dealer-quick-start-guide"]);
        }
        // A switch in the wall has no user guide.
        if quick {
            // A yes is here in a third of a second; for a no the site takes six and a half (measured December 25, 2026).
            groups.retain(|g| g[0].contains("install"));
        } else if !has("user-guide") && !lighting {
            groups.push(vec!["user-guide", "dealer-user-guide"]);
        }
        if listed.is_empty() && !quick {
            groups.push(vec!["data-sheet"]);
        }
        for g in &groups {
            // With an installation guide in hand the quick start says nothing new.
            if g[0] == "quick-start-guide" && out.found.iter().any(|f| f.kind.contains("install")) {
                continue;
            }
            for kind in g {
                let Some(url) = links::address(&format!("guide/{slug}/{kind}")) else { continue };
                let there = match self.net.ask(How::Head, &url).await {
                    Ok(g) => g.to.filter(|to| links::split(to).is_some_and(|(_, p)| p.contains("/latest/") && p.rsplit('/').next().is_some_and(|f| f.contains('.')))),
                    Err(Miss::Gone) => None,
                    Err(e) => return Err(e),
                };
                if let Some(to) = there {
                    let file = to.rsplit('/').next().unwrap_or("").to_lowercase();
                    let (stem, format) = file.rsplit_once('.').unwrap_or((&file, ""));
                    let revision = stem.rsplit_once("-rev-").map(|(_, r)| r.to_uppercase()).filter(|r| r.len() < 6).unwrap_or_default();
                    out.found.push(Unlisted { kind: kind.to_string(), format: format.to_string(), revision });
                    break;
                }
            }
        }
        if quick { out.on = 0 }
        let _ = self.store.change(|k| k.looked.insert(slug.to_string(), out.clone()));
        Ok(out)
    }

    /// Every guide of a device. With a `look`, the site is also asked for the ones its list leaves out.
    pub async fn shelf(&self, mut d: Device, look: Look) -> Shelf {
        let driver_here = self.fill(&mut d).await;
        let mut all: Vec<Guide> = Vec::new();
        let mut problem = None;
        if let Some(m) = self.manual(&d.file).await {
            let name = if d.name.is_empty() { d.file.clone() } else { d.name.clone() };
            all.push(Guide { id: format!("driver/{}", d.file), title: name.clone(), kind: list::plain_kind(list::DRIVER), order: 0, why: "inside the driver".into(), format: m.kind.clone(), saved: true, here: true, ..Default::default() });
            for f in &m.links {
                let host = links::split(&f.link).map(|(h, _)| h).unwrap_or_default();
                let closed = links::sign_in(&host) && !(support::is_page(&f.id) && self.support.signed_in());
                let slug = links::kind_of(&f.link, &f.said);
                let kind = if slug == "guide" { "Guide".to_string() } else { list::plain_kind(slug) };
                let title = if f.said.is_empty() { format!("{name}: {kind}") } else { f.said.clone() };
                all.push(Guide { id: f.id.clone(), title, kind, order: if slug == "guide" { 45 } else { list::order(slug) }, why: "from the driver's manual".into(), link: f.link.clone(), sign_in: closed, here: !closed, ..Default::default() });
            }
        }
        let mut product = None;
        match self.index().await {
            Ok(x) => {
                let found = x.products(&d);
                product = found.first().map(|(n, _)| x.list.products[*n].name.clone());
                for (n, why) in &found {
                    let p = &x.list.products[*n];
                    let why = why.says();
                    let mut listed = Vec::new();
                    let mut lighting = false;
                    for e in x.docs(*n) {
                        listed.push(e.kind.clone());
                        lighting |= e.group == "Lighting";
                        all.push(Guide { id: e.id.clone(), title: e.title.clone(), kind: list::plain_kind(&e.kind), order: e.order(), why: why.into(), link: links::address(&e.id).unwrap_or_default(), format: e.format.clone(), revision: e.revision.clone(), here: e.readable(), ..Default::default() });
                    }
                    // Asked for the best two of the products only; a driver for a whole family has many.
                    let known = if look != Look::No && found.iter().take(2).any(|(m, _)| m == n) {
                        match self.look(&p.slug, lighting, &listed, look == Look::Quick).await {
                            Ok(l) => Some(l),
                            Err(e) => {
                                problem = Some(AreaError::from(e).message);
                                None
                            }
                        }
                    } else {
                        self.store.kept().looked.get(&p.slug).cloned()
                    };
                    for u in known.into_iter().flat_map(|l| l.found) {
                        let id = format!("guide/{}/{}", p.slug, u.kind);
                        let kind = list::plain_kind(&u.kind);
                        all.push(Guide { title: titled(&p.name, &kind), kind, order: list::order(&u.kind), why: why.into(), link: links::address(&id).unwrap_or_default(), format: u.format, revision: u.revision, here: true, id, ..Default::default() });
                    }
                }
            }
            Err(e) => problem = Some(e.message),
        }
        let note = self.store.note(&note_key(&d)).is_some();
        let (guides, more) = self.sort(all);
        Shelf { device: d, product, guides, more, driver_here, note, problem }
    }

    /// Each guide once, the useful ones first, with what is known from the saved copy.
    fn sort(&self, all: Vec<Guide>) -> (Vec<Guide>, Vec<Guide>) {
        let kept = self.store.kept();
        let mut out: Vec<Guide> = Vec::new();
        for mut g in all {
            g.id = kept.real(&g.id).to_string();
            if let Some(s) = kept.saved.get(&g.id) {
                g.saved = true;
                g.pages = Some(s.pages);
                g.format = s.format.clone();
                g.newer = !g.revision.is_empty() && !s.revision.is_empty() && g.revision != s.revision;
            }
            match out.iter_mut().find(|o| o.id == g.id) {
                // The list knows more about it, the manual knows better that it belongs here.
                Some(o) => {
                    if o.revision.is_empty() {
                        o.revision = g.revision;
                        o.newer = g.newer;
                    }
                    if o.format.is_empty() {
                        o.format = g.format;
                    }
                    if o.order == 45 {
                        (o.kind, o.order) = (g.kind, g.order);
                    }
                }
                None => out.push(g),
            }
        }
        out.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.title.cmp(&b.title)));
        out.into_iter().partition(|g| g.order < list::MORE)
    }

    // ------------------------------------------------------------ one guide

    /// The guide with this name or at this address, fetched when it is not here yet, or `again`.
    /// When that does not work, the copy that is here stays as it is.
    pub async fn open(&self, id: &str, again: bool) -> AreaResult<(String, Saved)> {
        if let Some(file) = id.strip_prefix("driver/") {
            return self.open_manual(file).await;
        }
        let kept = self.store.kept();
        let real = kept.real(id).to_string();
        if let Some(s) = kept.saved.get(&real).filter(|s| !again && self.store.there(s)) {
            return Ok((real, s.clone()));
        }
        let url = links::address(&real).ok_or_else(|| AreaError::bad_request("This is not the name of a guide."))?;
        if support::is_page(&real) {
            progress::at("Asking tech.control4.com");
            return self.open_article(&real, &url).await;
        }
        let got = self.net.ask(How::Get, &url).await?;
        progress::at("Reading its words, for the search");
        self.take(id, &real, got.way, got.kind, got.body).await
    }

    async fn take(&self, asked: &str, id: &str, way: Vec<String>, kind: String, body: Vec<u8>) -> AreaResult<(String, Saved)> {
        let from = way.last().cloned().unwrap_or_default();
        // A short address that leads to a guide of the list is that guide.
        let real = way.iter().filter_map(|w| links::id_of(w)).find(|w| w.starts_with("guide/") || w.starts_with("help/")).unwrap_or_else(|| id.to_string());
        // The list gives the name, when it is here. It is not fetched for that.
        let index = if self.store.has_list() { self.index().await.ok() } else { None };
        let entry = index.as_ref().and_then(|x| x.list.docs.iter().find(|e| e.id == real).cloned());
        let product = index.as_ref().and_then(|x| x.list.products.iter().find(|p| real.strip_prefix("guide/").and_then(|r| r.split('/').next()) == Some(p.slug.as_str())).map(|p| p.name.clone()));
        let slug = entry.as_ref().map(|e| e.kind.clone()).unwrap_or_else(|| real.strip_prefix("guide/").and_then(|r| r.split('/').nth(1)).map(str::to_string).unwrap_or_else(|| if real.starts_with("help/") { "help".into() } else { links::kind_of(&from, "").to_string() }));
        let plain = match slug.as_str() {
            "help" => "Help".to_string(),
            "guide" => "Guide".to_string(),
            s => list::plain_kind(s),
        };
        let file_rev = from.rsplit('/').next().unwrap_or("").to_lowercase().split('.').next().and_then(|s| s.rsplit_once("-rev-").map(|(_, r)| r.to_uppercase())).filter(|r| r.len() < 6);
        let mut s = Saved { kind: plain.clone(), revision: file_rev.or(entry.as_ref().map(|e| e.revision.clone())).unwrap_or_default(), on: now(), from: from.clone(), title: entry.as_ref().map(|e| e.title.clone()).or(product.map(|p| titled(&p, &plain))).unwrap_or_default(), ..Default::default() };
        let is_pdf = body[..body.len().min(1024)].windows(5).any(|w| w == b"%PDF-");
        let is_picture = kind.starts_with("image/");
        let is_page = kind.contains("html") || String::from_utf8_lossy(&body[..body.len().min(400)]).to_lowercase().contains("<html");
        let named = named_after(&real, &from);
        let (bytes, words) = if is_pdf {
            s.format = "pdf".into();
            let body = Arc::new(body);
            let (title, words) = tokio::task::spawn_blocking({
                let body = body.clone();
                move || pdf::load(body.to_vec()).map(|p| (pdf::title(&p), pdf::words(&p)))
            })
            .await
            .map_err(|e| AreaError::internal(format!("The guide could not be read: {e}")))?
            .map_err(|e| AreaError::new(502, "damaged", e))?;
            if s.title.is_empty() {
                s.title = title.unwrap_or(named);
            }
            (Arc::try_unwrap(body).unwrap_or_else(|b| b.to_vec()), words)
        } else if is_picture {
            s.format = "html".into();
            if s.title.is_empty() {
                s.title = named;
            }
            let html = page::only_picture(&s.title, &body).ok_or_else(|| AreaError::new(415, "browser", "This picture cannot be shown here. It opens in the browser."))?;
            (html.into_bytes(), vec![s.title.clone()])
        } else if is_page {
            // The list's addresses answer with the site's own page when there is no such guide.
            if real.starts_with("guide/") {
                return Err(Miss::Gone.into());
            }
            let p = page::clean(&body, &from);
            if p.text.split_whitespace().count() < 5 && page::pictures(&p.html).is_empty() {
                return Err(AreaError::new(415, "browser", "This page needs a browser to show anything."));
            }
            s.format = "html".into();
            s.title = if p.title.is_empty() { named } else { p.title };
            (p.html.into_bytes(), vec![p.text])
        } else {
            return Err(AreaError::new(415, "browser", "This is a download, not a page to read. It opens in the browser."));
        };
        if asked != real || id != real {
            self.store.change(|k| {
                for short in [asked, id] {
                    if short != real {
                        k.same.insert(short.to_string(), real.clone());
                    }
                }
            })?;
        }
        let s = self.store.keep(&real, s, &bytes, &words)?;
        self.ctx.emit(KEY, "changed", json!({ "id": real }));
        Ok((real, s))
    }

    /// A page of Control4's support page, kept like every other guide.
    async fn open_article(&self, id: &str, url: &str) -> AreaResult<(String, Saved)> {
        let (hit, html) = self.support.article(id).await?;
        let p = page::clean(html.as_bytes(), url);
        let s = Saved { title: if p.title.is_empty() { hit.title } else { p.title }, kind: hit.kind, format: "html".into(), on: now(), from: url.into(), ..Default::default() };
        let s = self.store.keep(id, s, p.html.as_bytes(), &[p.text])?;
        self.ctx.emit(KEY, "changed", json!({ "id": id }));
        Ok((id.into(), s))
    }

    async fn open_manual(&self, file: &str) -> AreaResult<(String, Saved)> {
        let id = format!("driver/{file}");
        let mut d = Device { file: file.to_string(), ..Default::default() };
        self.fill(&mut d).await;
        let Some(m) = self.manual(file).await else {
            // A manual that was saved for a job without the driver library.
            if let Some(s) = self.store.kept().saved.get(&id).filter(|s| self.store.there(s)) {
                return Ok((id, s.clone()));
            }
            return Err(AreaError::not_found("This driver has no manual in it, or its file is not on this computer."));
        };
        let title = if d.name.is_empty() { file.to_string() } else { d.name };
        if let Some(s) = self.store.kept().saved.get(&id).filter(|s| self.store.there(s) && s.bytes == m.content.len() as u64 && s.title == title) {
            if std::fs::read(self.store.path(s)).is_ok_and(|b| b == m.content.as_bytes()) {
                return Ok((id, s.clone()));
            }
        }
        let s = Saved { title, kind: list::plain_kind(list::DRIVER), format: m.kind.clone(), on: now(), ..Default::default() };
        let s = self.store.keep(&id, s, m.content.as_bytes(), &[page::words(&m.kind, &m.content)])?;
        Ok((id, s))
    }

    /// Bring pictures of a saved page here, a few at a time. Says how many are left.
    pub async fn pictures(&self, id: &str, most: usize) -> AreaResult<usize> {
        let kept = self.store.kept();
        let id = kept.real(id).to_string();
        let s = kept.saved.get(&id).filter(|s| self.store.there(s)).ok_or_else(|| AreaError::not_found("This guide is not saved here."))?;
        if s.format != "html" {
            return Ok(0);
        }
        let mut html = std::fs::read_to_string(self.store.path(s))?;
        let all = page::pictures(&html);
        let mut done = 0;
        for from in all.iter().take(most) {
            // The pictures of an article are shown to who is signed in.
            let got = if links::split(from).is_some_and(|(h, _)| h == "tech.control4.com") {
                match self.support.picture(from).await {
                    Ok(body) => Ok(crate::net::Got { body, ..Default::default() }),
                    Err(t @ (Trouble::SignedOut | Trouble::Offline)) => return Err(t.into()),
                    Err(_) => Err(Miss::Gone),
                }
            } else {
                self.net.ask(How::Get, from).await
            };
            let new = match got {
                Ok(g) if g.body.len() < 6_000_000 && html.len() < 40_000_000 => page::put(&html, from, &g.body),
                Ok(_) => None,
                Err(e @ Miss::Offline(_)) => return Err(e.into()),
                Err(_) => None,
            };
            // One that is not there is not asked for again.
            html = new.unwrap_or_else(|| html.replace(&format!("<img src=\"{}\"", from.replace('&', "&amp;")), "<img src=\"\""));
            done += 1;
        }
        if done > 0 {
            let words = self.store.words(s);
            self.store.keep(&id, s.clone(), html.as_bytes(), &words)?;
        }
        Ok(all.len() - done)
    }
}

/// The way the list writes its titles: "Example 5 Installation Guide".
fn titled(product: &str, kind: &str) -> String {
    let mut out = product.to_string();
    for w in kind.split(' ') {
        out.push(' ');
        let mut c = w.chars();
        out.extend(c.next().into_iter().flat_map(char::to_uppercase));
        out.push_str(c.as_str());
    }
    out
}

/// A title for a guide that brings none: "lux wired keypad installation guide".
fn named_after(id: &str, from: &str) -> String {
    let last = from.split('?').next().unwrap_or("").trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let last = last.rsplit_once('.').map_or(last, |(s, _)| s);
    // "LuxWiredKeypadInstallationGuide" are words too.
    let mut out = String::new();
    let mut before = ' ';
    for c in last.replace(['-', '_', '+'], " ").replace("%20", " ").chars() {
        if c.is_uppercase() && before.is_lowercase() {
            out.push(' ');
        }
        out.push(c);
        before = c;
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.len() > 3 {
        out
    } else {
        id.rsplit('/').next().unwrap_or(id).replace('-', " ")
    }
}

/// The name a note on a model is kept under: its maker and model, else its driver.
pub fn note_key(d: &Device) -> String {
    let stem = d.file.rsplit_once('.').map_or(d.file.as_str(), |(s, _)| s);
    let model = crate::store::slug(&d.model);
    let key = if model.is_empty() { crate::store::slug(if stem.is_empty() { &d.name } else { stem }) } else { crate::store::slug(&format!("{} {}", d.maker, d.model)) };
    if key.is_empty() { "general".into() } else { key }
}

/// How a saved guide is told to whoever asked.
pub fn told(store: &Store, id: &str, s: &Saved) -> Value {
    let left = if s.format == "html" { std::fs::read_to_string(store.path(s)).map(|h| page::pictures(&h).len()).unwrap_or(0) } else { 0 };
    let link = if s.from.is_empty() { links::address(id).unwrap_or_default() } else { s.from.clone() };
    json!({ "id": id, "title": s.title, "kind": s.kind, "format": s.format, "revision": s.revision, "pages": s.pages, "bytes": s.bytes, "saved_on": s.on, "path": store.path(s).display().to_string(), "link": link, "pictures_left": left })
}
