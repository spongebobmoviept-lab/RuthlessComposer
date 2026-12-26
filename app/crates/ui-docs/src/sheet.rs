//! The guide that is open: fetched when it is not here yet, shown in the reader, and in plain words why not when that
//! does not work. Used by the page Guides and by the Documentation tab of a device.
use crate::data::{Guide, Opened, Opening, day, icon_of, size};
use area::{Cx, Job, json};
use c4_area_docs::links;
use egui::{FontId, OpenUrl, RichText, Ui, vec2};
use kit::theme::{colors, semibold, sizes, small};
use kit::{Ask, Icon, controls, menu, states};
use reader::{Paper, Reader};

/// What somebody wants to read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    pub id: String,
    /// Shown until the guide says its own name.
    pub title: String,
    pub link: String,
    /// Why it cannot be shown here. Empty: it can.
    pub outside: String,
}
impl From<&Guide> for Wanted { fn from(g: &Guide) -> Wanted { Wanted { id: g.id.clone(), title: g.title.clone(), link: g.link.clone(), outside: g.outside() } } }
impl Wanted { pub fn new(id: &str, title: &str) -> Wanted { Wanted { id: id.into(), title: title.into(), ..Default::default() } } }

#[derive(Default)]
pub struct Sheet {
    now: Option<Wanted>,
    /// How far it is while it is not here: asked for again and again.
    far: Option<Job>,
    told: Opening,
    asked: f64,
    pub reader: Reader,
    /// Words to mark as soon as it is open, and the page to begin on.
    seek: Option<(String, usize)>,
    pictures: Option<Job>,
    /// Pictures that are still missing, as the last answer said.
    left: Option<usize>,
    /// Counts what came after the page itself, so that the reader shows it.
    fresh: i64,
    again: Option<Job>,
    ask: Option<Ask<String>>,
    gone: Option<Job>,
}

impl Sheet {
    pub fn id(&self) -> &str { self.now.as_ref().map_or("", |w| &w.id) }
    pub fn is_open(&self) -> bool { self.now.is_some() }
    pub fn open(&mut self, w: Wanted) {
        self.seek = None;
        if self.id() == w.id { return }
        self.start(w);
    }
    /// Open it where these words are.
    pub fn open_at(&mut self, w: Wanted, words: &str, page: usize) { self.open(w); self.seek = Some((words.into(), page)) }
    fn start(&mut self, w: Wanted) { self.now = Some(w); (self.pictures, self.left, self.again, self.far, self.told, self.asked) = (None, None, None, None, Opening::default(), 0.0) }
    pub fn close(&mut self) { self.now = None; self.reader.close() }

    /// `title`: with a line above it that names the guide. The Documentation tab shows the name itself. Answers the guide that
    /// a link in this one leads to.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, title: bool) -> Option<Wanted> {
        let w = self.now.clone()?;
        self.jobs(cx);
        if !w.outside.is_empty() {
            if title { self.head(ui, &w, None) }
            outside(ui, cx, &w, &w.outside);
            return None;
        }
        let args = json!({ "id": w.id });
        let r = cx.ops.read::<Opened>("docs", "open", args.clone());
        if title { self.head(ui, &w, r.value.as_deref()) }
        let Some(o) = &r.value else {
            match &r.error {
                Some(e) if !r.busy => match e.code.as_str() {
                    // The program waits two minutes; the guide is on its way all the same.
                    "timeout" => { cx.ops.refresh(&format!("docs/open {args}")); self.fetching(ui, cx, &w) }
                    "sign_in" if c4_area_docs::support::is_page(&w.id) => message(ui, Icon::Lock, "Sign in to read this", &e.message, |ui| crate::support::button(ui, cx)),
                    "browser" | "sign_in" => outside(ui, cx, &w, &e.message),
                    "offline" => if trouble(ui, Icon::Offline, "No internet", "This guide is not on this computer yet. What was opened or saved before can still be read.") { cx.ops.refresh(&format!("docs/open {args}")) },
                    "not_found" => if trouble(ui, Icon::File, "Not there any more", &e.message) { cx.ops.refresh(&format!("docs/open {args}")) },
                    _ => if trouble(ui, Icon::Warning, "This guide could not be opened", &e.message) { cx.ops.refresh(&format!("docs/open {args}")) },
                },
                _ => self.fetching(ui, cx, &w),
            }
            return None;
        };
        self.get_pictures(cx, o);
        self.reader.dark = cx.settings.flag("docs.dark");
        self.reader.open(ui.ctx(), &Paper { id: o.id.clone(), title: o.title.clone(), path: o.path.clone().into(), format: o.format.clone(), stamp: o.saved_on * 1000 + self.fresh });
        if let Some((words, page)) = self.seek.take() { self.reader.seek(&words, page) }
        let mut todo = "";
        let own = o.id.starts_with("driver/");
        let link = self.reader.show_with(ui, |ui| {
            if own { return }
            menu::separator(ui);
            if menu::item_with(ui, Icon::Refresh, "Get it again from the maker's site", "", None, if self.again.is_some() { "It is on its way" } else { "" }).clicked() { todo = "again" }
            if !o.link.is_empty() {
                if menu::item(ui, Icon::Jump, "Open its address in the browser", "").clicked() { todo = "browser" }
                if menu::item(ui, Icon::Copy, "Copy its address", "").clicked() { ui.ctx().copy_text(o.link.clone()) }
            }
            menu::separator(ui);
            if menu::item(ui, Icon::Delete, "Remove it from this computer...", "").clicked() { todo = "remove" }
        });
        match todo {
            "again" => self.again = Some(cx.run("docs", "open", json!({ "id": o.id, "again": true }))),
            "browser" => cx.ctx.open_url(OpenUrl::new_tab(&o.link)),
            "remove" => self.ask = Some(Ask::danger("Remove this guide", format!("Remove \"{}\" ({}) from this computer? It is fetched again when you open it, and that needs internet.", o.title, size(o.bytes)), "Remove", o.id.clone())),
            _ => {}
        }
        cx.settings.set("docs.dark", self.reader.dark);
        link.and_then(|l| follow(&l, cx))
    }

    /// The guide is on its way: what is done right now, how much came, and since when.
    fn fetching(&mut self, ui: &mut Ui, cx: &mut Cx, w: &Wanted) {
        /// How often it is asked, in seconds.
        const EVERY: f64 = 0.5;
        let now = ui.input(|i| i.time);
        if let Some(r) = self.far.as_mut().and_then(Job::take) {
            self.far = None;
            // At its end it is not on its way any more, and the guide itself comes in a moment: the last word stays.
            if let Some(o) = r.ok().and_then(|v| serde_json::from_value::<Opening>(v).ok()).filter(|o| o.opening) { self.told = o }
        }
        if self.far.is_none() && now - self.asked >= EVERY { (self.asked, self.far) = (now, Some(cx.run("docs", "opening", json!({ "id": w.id })))) }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(EVERY));
        let part = self.told.total.filter(|t| *t > 0).map(|t| (self.told.bytes as f64 / t as f64).min(1.0) as f32);
        message(ui, Icon::Download, "Fetching the guide", &self.told.says(), |ui| {
            if let Some(p) = part { ui.add(egui::ProgressBar::new(p).desired_height(6.0).desired_width(300.0)); } else { states::busy(ui) }
            ui.add_space(4.0);
            controls::hint(ui, "It goes before everything else, and it comes also when you look at something else meanwhile.");
        });
    }

    fn jobs(&mut self, cx: &mut Cx) {
        if let Some(r) = self.again.as_mut().and_then(Job::take) {
            self.again = None;
            match r {
                Ok(v) => match v["problem"].as_str() { Some(p) => kit::toast::warn(cx.ctx, format!("It could not be fetched again. {p}")), None => { cx.ok("This is the newest one"); cx.ops.refresh("docs") } },
                Err(e) => cx.error(&e),
            }
        }
        if let Some((id, _)) = Ask::show(&mut self.ask, cx.ctx) { self.close(); self.gone = Some(cx.run("docs", "forget", json!({ "id": id }))) }
        if let Some(r) = self.gone.as_mut().and_then(Job::take) { self.gone = None; match r { Ok(_) => cx.ok("Removed from this computer"), Err(e) => cx.error(&e) } }
    }
    /// The pictures of a help page come after its words, a few at a time.
    fn get_pictures(&mut self, cx: &Cx, o: &Opened) {
        if let Some(r) = self.pictures.as_mut().and_then(Job::take) {
            self.pictures = None;
            let now = r.ok().and_then(|v| v["left"].as_u64()).map(|n| n as usize);
            // Nothing came: it is no use to ask again now.
            self.left = Some(match (now, self.left) { (Some(n), Some(had)) if n < had => { self.fresh += 1; n } _ => 0 });
        }
        if self.pictures.is_none() && o.pictures_left > 0 && self.left != Some(0) {
            self.left.get_or_insert(o.pictures_left);
            self.pictures = Some(cx.run("docs", "pictures", json!({ "id": o.id })));
        }
    }

    fn head(&mut self, ui: &mut Ui, w: &Wanted, o: Option<&Opened>) {
        let c = colors();
        let title = o.map(|o| o.title.as_str()).filter(|t| !t.is_empty()).unwrap_or(&w.title);
        let mut says = vec![];
        if let Some(o) = o {
            if !o.revision.is_empty() { says.push(format!("Revision {}", o.revision)) }
            if o.saved_on > 0 && !o.id.starts_with("driver/") { says.push(format!("Saved {}", day(o.saved_on))) }
        }
        // The title gives way first, and then the date.
        let wide = |ui: &Ui, t: &str, f: FontId| ui.painter().layout_no_wrap(t.to_string(), f, c.text).size().x;
        let (big, room) = (FontId::new(sizes().font + 0.5, semibold()), ui.available_width() - 2.0 * sizes().pad - 30.0);
        while says.len() > 1 && room - wide(ui, &says.join("   "), small()) < 220.0 { says.pop(); }
        let says = says.join("   ");
        let room = room - wide(ui, &says, small());
        let mut short = title.to_string();
        while short.chars().count() > 8 && wide(ui, &short, big.clone()) > room { short.pop(); }
        if short.len() < title.len() { short = format!("{}\u{2026}", short.trim_end()) }
        controls::pane_title(ui, &short, |ui| {
            if self.again.is_some() || self.pictures.is_some() { states::busy(ui) }
            if !says.is_empty() { ui.label(RichText::new(says).font(small()).color(c.muted)); }
        });
    }
}

/// A link in a guide leads to another guide, or to the browser.
fn follow(link: &str, cx: &Cx) -> Option<Wanted> {
    let id = links::id_of(link).filter(|_| links::here(link) || c4_area_docs::support::readable(link));
    if id.is_none() { cx.ctx.open_url(OpenUrl::new_tab(link)) }
    Some(Wanted { id: id?, title: link.trim_start_matches("https://").into(), link: link.into(), ..Default::default() })
}

/// In the middle of the pane: what is the matter, and what can be done about it.
fn message(ui: &mut Ui, icon: Icon, title: &str, text: &str, add: impl FnOnce(&mut Ui)) {
    let r = ui.available_rect_before_wrap();
    let inner = egui::Rect::from_center_size(r.center() - vec2(0.0, r.height() * 0.06), vec2((r.width() - 32.0).min(420.0), 190.0_f32.min(r.height())));
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt("message").max_rect(inner).layout(egui::Layout::top_down(egui::Align::Center)));
    icon.show_with(&mut u, 32.0, colors().faint);
    u.add_space(6.0);
    u.label(RichText::new(title).font(FontId::new(sizes().font + 1.0, semibold())).color(colors().text));
    u.add(egui::Label::new(RichText::new(text).color(colors().muted)).wrap().selectable(true));
    u.add_space(8.0);
    add(&mut u);
    ui.advance_cursor_after_rect(r);
}
/// Something is in the way. True: try again.
fn trouble(ui: &mut Ui, icon: Icon, title: &str, text: &str) -> bool {
    let mut again = false;
    message(ui, icon, title, text, |ui| again = controls::button(ui, Icon::Refresh, "Try again").clicked());
    again
}
/// A page that only a browser can show.
fn outside(ui: &mut Ui, cx: &Cx, w: &Wanted, why: &str) {
    let link = if w.link.is_empty() { links::address(&w.id).unwrap_or_default() } else { w.link.clone() };
    message(ui, Icon::Jump, "This opens in the browser", why, |ui| {
        if link.is_empty() { return }
        if controls::primary(ui, Icon::Jump, "Open in the browser").clicked() { cx.ctx.open_url(OpenUrl::new_tab(&link)) }
        ui.add_space(4.0);
        controls::hint(ui, &link);
    });
}

/// The icon of a saved guide.
pub fn icon(o: &Opened) -> Icon { if o.id.starts_with("help/") { Icon::Help } else { icon_of(&o.kind) } }
