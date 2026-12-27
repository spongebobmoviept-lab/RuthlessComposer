//! The screen: report a problem, the reports, updates, the connection to GitHub.
use crate::crash::{Running, watch};
use crate::service::{Line, Reports, Service, Status};
use area::{Area, Command, Cx, Jobs, LiveEvent, Msg, Place, json};
use egui::{Key, Modifiers, RichText, Ui};
use kit::code::{Lang, editor};
use kit::controls::{Tone, button, button_with, card, choice, field, hint, link, named, padded, pane_title, password, primary, row, segments, switch, value};
use kit::{Ask, Column, Files, Icon, Size, Table, colors, pane, scroll, split, states};
use std::borrow::Cow;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Tab { #[default] Write, Reports, Updates, Notices, Github }
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Part { #[default] Text, Log }
enum Todo { Public(bool), News, Learn, Folder, Prepare, Send, Resend, Delete, Auto, Hide, Connect, Cancel, List, Choose, Disconnect, Check, Install, Back, Restart }
enum Question { Delete(String), Disconnect, Back, Restart }

pub struct Page {
    service: Arc<Service>,
    /// Goes with the page when the program closes the usual way.
    running: Option<Running>,
    tab: Tab,
    part: Part,
    note: String,
    /// What the last note became. Shown until it is sent or changed.
    draft: Option<Line>,
    table: Table,
    jobs: Jobs<Todo>,
    ask: Option<Ask<Question>>,
    /// A report that is written into a file, for people without GitHub.
    save: Option<Files<String>>,
    key: String,
    with_key: bool,
    /// The steps to make a key are shown.
    steps: bool,
    /// The owner's private-repository setup is shown instead of being tucked away.
    adv: bool,
    key_result: Arc<Mutex<Option<Result<String, String>>>>,
    key_busy: bool,
    repo: String,
    repos: Vec<String>,
    hide: Option<String>,
    seen: u64,
    /// When the session whose names were read began.
    session: u64,
    /// Look for a new version as soon as the page knows whether it can.
    look: bool,
    /// What the last look for a new version ran into: that message goes when a later one gets through.
    trouble: Option<String>,
    /// Get the newest version as soon as it is known which one that is.
    get: bool,
    /// What is new in each version, laid out: the version, its text, and the page made of it.
    notes: std::collections::HashMap<String, (String, kit::Doc)>,
}
impl Page {
    pub fn new(running: Option<Running>, service: Arc<Service>) -> Page {
        Page { service, running, tab: Tab::default(), part: Part::default(), note: String::new(), draft: None, table: Table::default(), jobs: Jobs::default(), ask: None, save: None, key: String::new(), with_key: false, steps: false, adv: false, key_result: Arc::default(), key_busy: false, repo: String::new(), repos: vec![], hide: None, seen: 0, session: 0, look: false, trouble: None, get: false, notes: Default::default() }
    }
}

/// GitHub's own page for a new key that opens one repository only.
const KEYS: &str = "https://github.com/settings/personal-access-tokens/new";
const STEPS: [&str; 5] = [
    "Sign in to GitHub as the owner of the repository and open the page for a new fine-grained token.",
    "Give it a name, and choose how long it lasts. When it runs out, this page says so.",
    "Under \"Repository access\" take \"Only select repositories\" and pick this one.",
    "Under \"Permissions\" set Contents and Issues to \"Read and write\".",
    "Press \"Generate token\", copy it, and paste it here. GitHub shows it only once.",
];
/// Without the little pictures (emoji) that the font of the program does not have: each would be an empty box.
fn drawable(text: &str) -> String { text.chars().filter(|c| !matches!(*c as u32, 0x1F000..=0x1FAFF | 0xFE0F | 0x200D)).collect::<String>().trim_start().into() }
#[test]
fn notes_without_empty_boxes() {
    assert_eq!(drawable("\u{1F916} Claude · mini\n\n- **A** list, 20 °C → fine"), "Claude · mini\n\n- **A** list, 20 °C → fine");
}
fn restart() -> Ask<Question> { Ask::new("Restart", "Close the program and start it again? What the controller has confirmed stays; text you have not saved is lost.", "Restart", Question::Restart) }
/// What the page is for, in his words.
const ABOUT: kit::About = kit::About { icon: Icon::Bug, title: "Issues and Updates", what: "Tell what went wrong in this program, and get the newest version of it.", when: "When something in Composer looks wrong or crashed, or somebody asks which version you have.", example: "A button did nothing: write one sentence, look at what will be sent, and send it.", get: "The issue goes to the place under \"Where Issues Are Sent\", without the names of the customer. You see here whether it was sent." };
fn when(ms: u64) -> String { kit::when::ms(ms as i64).short() }
fn strong(ui: &mut Ui, s: &str) { ui.label(RichText::new(s).font(kit::theme::body_medium()).color(colors().strong)); }
fn state_word(l: &Line) -> &'static str { match l.state.as_str() { "sent" => "Sent", "waiting" => "Waiting", "held" => "Needs you", "opened" => "Opened on GitHub", _ => "Not sent" } }

impl Page {
    fn busy(&self, is: impl Fn(&Todo) -> bool) -> bool { self.jobs.running(is) }
    fn go(&mut self, cx: &Cx, what: Todo, op: &str, args: area::Value) { self.jobs.start(what, cx.run("field", op, args)) }

    fn finish(&mut self, cx: &mut Cx) {
        for (todo, r) in self.jobs.done() {
            let v = match r { Ok(v) => v, Err(e) => { if !matches!(todo, Todo::Learn) { cx.error(&e) } if matches!(todo, Todo::Check) { if let Some(old) = self.trouble.replace(e.message.clone()) && old != e.message { kit::toast::gone(cx.ctx, &old) } } continue } };
            if matches!(todo, Todo::Check) && let Some(old) = self.trouble.take() { kit::toast::gone(cx.ctx, &old) }
            match todo {
                Todo::Learn | Todo::Folder | Todo::News => {}
                Todo::Public(written) => {
                    let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
                    cx.ctx.copy_text(t("text"));
                    if let Err(e) = kit::outside::open(&t("page")) { cx.error(&area::AreaError::internal(format!("{e}. Your report is copied: paste it at github.com/{}/issues.", self.service.public().unwrap_or("")))) }
                    else { kit::toast::info(cx.ctx, kit::keys::named("Your browser opens GitHub. Paste the report there (Ctrl+V), then press Create.")); kit::toast::stay(cx.ctx, 30.0) }
                    if written { self.note.clear(); self.draft = None; self.tab = Tab::Reports; self.table.select(kit::tree::key(&t("id"))) }
                }
                Todo::Prepare => { self.draft = serde_json::from_value(v).ok(); self.part = Part::Text }
                Todo::Send | Todo::Resend => {
                    let l: Line = serde_json::from_value(v).unwrap_or_default();
                    match l.state.as_str() {
                        "sent" => cx.ok(format!("Sent as issue {}", l.issue.unwrap_or(0))),
                        "held" => kit::toast::warn(cx.ctx, l.why.clone().unwrap_or_default()),
                        _ => kit::toast::info(cx.ctx, "The report waits here and is sent as soon as it can be."),
                    }
                    if matches!(todo, Todo::Send) { self.note.clear(); self.draft = None; self.tab = Tab::Reports; self.table.select(kit::tree::key(&l.id)) }
                }
                Todo::Delete => { self.table.selected.clear(); cx.ok("Report deleted") }
                Todo::Auto => {}
                Todo::Hide => { self.hide = None; cx.ok("Saved") }
                Todo::Connect | Todo::Cancel => {}
                Todo::List => { self.repos = v["repositories"].as_array().into_iter().flatten().filter_map(|r| r.as_str().map(str::to_string)).collect(); if self.repos.is_empty() { kit::toast::info(cx.ctx, "This sign-in opens no private repository. Make one on GitHub, or give the sign-in access to it.") } }
                Todo::Choose => { self.repo.clear(); self.repos.clear(); cx.ok(format!("{} is private and is used from now on", v["repository"].as_str().unwrap_or(""))) }
                Todo::Disconnect => { self.repos.clear(); cx.ok("GitHub is disconnected") }
                Todo::Check => if v["newer"].as_array().is_none_or(|n| n.is_empty()) { cx.ok("This is the newest version") },
                // The notice "is ready" with "Restart to Update" says it (`crate::tell`), and the page does.
                Todo::Install => {}
                Todo::Back => cx.ok(format!("Version {} is used from the next start", v["version"].as_str().unwrap_or(""))),
                Todo::Restart => {}
            }
        }
        if let Some(r) = self.key_result.lock().unwrap().take() {
            self.key_busy = false;
            cx.ops.refresh("field");
            match r { Ok(who) => { self.key.clear(); self.with_key = false; cx.ok(format!("Connected as {who}")) } Err(e) => cx.error(&area::AreaError::conflict(e)) }
        }
        if let Some((text, paths)) = Files::show(&mut self.save, cx.ctx) && let Some(p) = paths.first() {
            match std::fs::write(p, text) { Ok(()) => cx.ok(format!("Saved as {}. You can mail it.", p.display())), Err(e) => cx.error(&area::AreaError::conflict(format!("The report could not be saved: {e}."))) }
        }
        if let Some((q, _)) = Ask::show(&mut self.ask, cx.ctx) {
            match q {
                Question::Delete(id) => self.go(cx, Todo::Delete, "report_delete", json!({ "id": id, "confirm": true })),
                Question::Disconnect => self.go(cx, Todo::Disconnect, "github_disconnect", json!({ "confirm": true })),
                Question::Back => self.go(cx, Todo::Back, "update_back", json!({ "confirm": true })),
                Question::Restart => self.go(cx, Todo::Restart, "update_restart", json!({ "confirm": true })),
            }
        }
    }

    // ------------------------------------------------------------ report a problem

    fn write(&mut self, ui: &mut Ui, cx: &mut Cx, s: &Status) {
        padded(ui, |ui| {
            strong(ui, "What happened?");
            let r = ui.add(egui::TextEdit::multiline(&mut self.note).hint_text(RichText::new("What did you do, what did you expect, and what happened instead?").color(colors().faint)).desired_rows(5).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
            if named(r, "Describe the problem").changed() { self.draft = None }
            hint(ui, "The last steps and errors go with it. Names of customers, rooms and devices, addresses and passwords are taken out, and you see all of it before it goes.");
            let open = open_way(s);
            if !s.notices.is_empty() {
                ui.horizontal(|ui| { hint(ui, "Look first if it is known already:"); if link(ui, &format!("Notices ({})", s.notices.len())).clicked() { self.tab = Tab::Notices } });
            }
            if open { hint(ui, "It goes to the public page of Composer on GitHub, where everybody can read it. You need a free GitHub account; without one, save it as a file."); }
            else if s.github.state != "connected" || s.github.repository.is_empty() {
                states::note(ui, Icon::Info, "GitHub is not set up yet. A report you send waits on this computer until it is. Without GitHub, save it as a file and mail it.");
                if link(ui, "Connect GitHub").clicked() { self.tab = Tab::Github }
            }
            ui.add_space(4.0);
            let busy = self.busy(|t| matches!(t, Todo::Prepare | Todo::Send | Todo::Public(_)));
            let Some(d) = self.draft.clone() else {
                ui.horizontal(|ui| {
                    let ready = !self.note.trim().is_empty() && !busy;
                    if button_with(ui, Icon::Eye, "See what will be sent", Tone::Primary, ready, if busy { "Working" } else { "Write what happened first" }).clicked() { let n = self.note.clone(); self.go(cx, Todo::Prepare, "report_prepare", json!({ "note": n })) }
                    if busy { states::busy(ui); hint(ui, "Putting the report together..."); }
                });
                return;
            };
            ui.horizontal(|ui| {
                if open { if public_button(ui, busy) { self.go(cx, Todo::Public(true), "report_public", json!({ "id": d.id })) } }
                else if button_with(ui, Icon::Upload, "Send", Tone::Primary, !busy, "Working").clicked() { self.go(cx, Todo::Send, "report_send", json!({ "id": d.id })) }
                if save_button(ui, busy) { self.save = Some(as_file(&d)) }
                if button_with(ui, Icon::None, "Discard", Tone::Normal, !busy, "Working").clicked() { self.go(cx, Todo::Delete, "report_delete", json!({ "id": d.id, "confirm": true })); self.draft = None }
                if busy { states::busy(ui); }
                ui.add_space(12.0);
                segments(ui, &mut self.part, &[(Part::Text, "Text"), (Part::Log, "Log")]);
            });
            self.preview(ui, &d);
        });
    }
    /// Word for word what is sent.
    fn preview(&mut self, ui: &mut Ui, d: &Line) {
        if let Some(t) = &d.trouble { states::note(ui, Icon::Error, t); return }
        if d.strict { states::note(ui, Icon::Warning, "The names of this system were not known, so texts are left out. Only times, steps and error codes are in it.") }
        let mut all = if self.part == Part::Text { format!("{}\n\n{}", d.title, d.text) } else { d.log.clone() };
        editor(ui, if self.part == Part::Text { "field.text" } else { "field.log" }, &mut all, Lang::Text, false);
    }

    // ------------------------------------------------------------ the reports

    fn reports(&mut self, ui: &mut Ui, cx: &mut Cx, s: &Status) {
        let Some(all) = cx.ops.read::<Reports>("field", "reports", json!({})).show(ui, cx.ops, "Reading...") else { return };
        if all.reports.is_empty() { states::empty(ui, Icon::Bug, "No issues sent", "Crashes appear here by themselves. To tell about something else, use \"Report Issue\"."); return }
        let l = &all.reports;
        let [list, one] = split::rows(ui, "field.reports", [Size::Fixed(260.0, 120.0), Size::Rest(200.0)]);
        pane(ui, list, |ui| {
            if !s.trouble.is_empty() { states::note(ui, Icon::Warning, &s.trouble) }
            let cols = [Column::new("title", "What", 380.0).grow(), Column::new("kind", "Kind", 130.0), Column::new("when", "Last seen", 130.0), Column::new("count", "Times", 70.0).right(), Column::new("state", "State", 120.0)];
            let c = colors();
            self.table.view(&cols, l.len(), |r| kit::tree::key(&l[r].id)).single()
                .icon(|r| (match l[r].state.as_str() { "sent" => Icon::Ok, "held" => Icon::Warning, _ => Icon::Pending }, None))
                .text(|r, col| match col { 0 => Cow::Borrowed(l[r].title.as_str()), 1 => Cow::Borrowed(l[r].kind_name.as_str()), 2 => when(l[r].ms).into(), 3 => l[r].count.to_string().into(), _ => match l[r].issue { Some(n) => format!("Sent, issue {n}").into(), None => Cow::Borrowed(state_word(&l[r])) } })
                .tone(|r| (l[r].state == "held").then_some(c.warn)).show(ui);
        });
        pane(ui, one, |ui| {
            let Some(line) = self.table.one().and_then(|id| l.iter().find(|r| kit::tree::key(&r.id) == id)) else { states::empty(ui, Icon::Bug, "Select an issue", "It is shown exactly as it is sent."); return };
            padded(ui, |ui| {
                if let Some(w) = &line.why { states::note(ui, Icon::Warning, w) }
                let busy = self.busy(|t| matches!(t, Todo::Resend | Todo::Delete | Todo::Public(_)));
                ui.horizontal(|ui| {
                    if open_way(s) { if line.state != "sent" && public_button(ui, busy) { self.go(cx, Todo::Public(false), "report_public", json!({ "id": line.id })) } }
                    else if line.state != "sent" && button_with(ui, Icon::Upload, "Send now", Tone::Primary, !busy, "Working").clicked() { self.go(cx, Todo::Resend, "report_send", json!({ "id": line.id })) }
                    if save_button(ui, busy) { self.save = Some(as_file(line)) }
                    if let Some(u) = &line.url && button(ui, Icon::Copy, "Copy link").on_hover_text(u.as_str()).clicked() { ui.ctx().copy_text(u.clone()); cx.ok("Link copied") }
                    if button_with(ui, Icon::Delete, "Delete...", Tone::Danger, !busy, "Working").clicked() {
                        let more = if line.state == "sent" { "The issue on GitHub stays." } else { "It was not sent, so nobody will ever see it." };
                        self.ask = Some(Ask::danger("Delete report", format!("Delete \"{}\" from this computer? {more} This cannot be undone.", line.title), "Delete", Question::Delete(line.id.clone())))
                    }
                    if busy { states::busy(ui); }
                    ui.add_space(12.0);
                    segments(ui, &mut self.part, &[(Part::Text, "Text"), (Part::Log, "Log")]);
                });
                if line.state == "sent" { hint(ui, "This is what was sent."); }
                if line.state == "opened" { hint(ui, "GitHub was opened with this report. It is there once you pressed Create. If you did not, open it again."); }
                let Some(d) = cx.ops.read::<Line>("field", "report", json!({ "id": line.id })).show(ui, cx.ops, "Cleaning the report...") else { return };
                self.preview(ui, &d);
            });
        });
    }

    // ------------------------------------------------------------ updates

    fn updates(&mut self, ui: &mut Ui, cx: &mut Cx, s: &Status) {
        // Help > Check for Updates looks at once, when there is a place to look.
        if std::mem::take(&mut self.look) && !self.busy(|t| matches!(t, Todo::Check)) { self.go(cx, Todo::Check, "update_check", json!({})) }
        scroll(ui, "field.updates", |ui| padded(ui, |ui| {
            let u = &s.update;
            let hub = s.github.state == "connected" && !s.github.repository.is_empty();
            let busy = self.busy(|t| matches!(t, Todo::Check | Todo::Install | Todo::Back)) || u.loading.is_some();
            let off = u.off.as_deref();
            card(ui, "This program", |ui| {
                row(ui, "Version", |ui| value(ui, &u.version));
                row(ui, "Last checked", |ui| value(ui, &if u.checked == 0 { "Never".to_string() } else { when(u.checked) }));
                if let Some(m) = &u.check_failed { states::note(ui, Icon::Warning, &format!("The last look for a new version did not work ({}). {}", when(m.at), m.why)) }
                if let Some(t) = u.next_check { row(ui, "Next check", |ui| value(ui, &when(t))); }
                if !u.failed.is_empty() { states::note(ui, Icon::Warning, &format!("Version {} did not start, so the version before is used again.", u.failed)) }
                if let Some(s) = &u.starter { hint(ui, s); }
                if u.beside {
                    states::note(ui, Icon::Info, "This copy was started beside the one that is installed, so it does not get new versions ready by itself.");
                    if button_with(ui, Icon::Ok, "Keep This One Up to Date", Tone::Normal, !busy, "Working").on_hover_text("This copy becomes the installed one. The other one then starts the version it came with.").clicked() { self.go(cx, Todo::Folder, "update_here", json!({})) }
                }
                if let Some(n) = &u.next {
                    states::note(ui, Icon::Ok, &format!("Version {n} is ready and is used from the next start."));
                    if primary(ui, Icon::Restart, "Restart now...").clicked() { self.ask = Some(restart()) }
                }
                ui.horizontal(|ui| {
                    if button_with(ui, Icon::Refresh, "Check for Updates", if u.newer.is_empty() && u.next.is_none() { Tone::Primary } else { Tone::Normal }, !busy, "Working").clicked() { self.go(cx, Todo::Check, "update_check", json!({})) }
                    let title = u.back.as_ref().map_or("Use the Version Before...".to_string(), |b| format!("Use Version {b} Again..."));
                    if button_with(ui, Icon::Restore, &title, Tone::Normal, u.back.is_some() && !busy, off.unwrap_or(if busy { "Working" } else { "There is no version before this one on the computer" })).clicked() { self.ask = Some(Ask::new("Use the version before", format!("Use version {} from the next start? The version you have now stays on the computer. Settings and reports are kept.", u.back.clone().unwrap_or_default()), "Use the version before", Question::Back)) }
                    if busy { states::busy(ui); }
                });
            });
            ui.add_space(8.0);
            card(ui, "Where new versions come from", |ui| {
                let mut on = u.by_itself;
                if !s.public.is_empty() {
                    let mut news = s.news;
                    if switch(ui, &mut news, "Look for new versions and notices every hour").changed() { self.go(cx, Todo::News, "news", json!({ "on": news })) }
                    hint(ui, "It asks the public page of Composer on GitHub. Nothing about you or your systems is sent. You are told once, and you decide when to update.");
                    ui.add_space(4.0);
                }
                if switch(ui, &mut on, "Get a new version ready by itself").changed() { self.go(cx, Todo::Folder, "update_folder", json!({ "ready": on })) }
                hint(ui, "You only restart when it suits you. If a new version does not start, the one before is used again.");
                ui.add_space(4.0);
                row(ui, "Folder", |ui| value(ui, &u.folder));
                hint(ui, "Looked at every minute. A new version that is put there is found and checked.");
                if !u.spoiled.is_empty() { states::note(ui, Icon::Warning, &format!("The file of version {} in the folder is damaged, so it is not used. Put it there again.", u.spoiled)) }
                if !hub && s.public.is_empty() && button(ui, Icon::Github, "Connect GitHub").on_hover_text("New versions are then found in the private repository of whoever gave you this program as well").clicked() { self.tab = Tab::Github }
            });
            if let Some(l) = &u.loading {
                ui.add_space(8.0);
                hint(ui, &format!("Loading version {}: {:.1} of {:.1} MB", l.version, l.done as f64 / 1e6, l.size as f64 / 1e6));
                ui.add(egui::ProgressBar::new(if l.size > 0 { l.done as f32 / l.size as f32 } else { 0.0 }).desired_height(6.0));
            }
            // Only the newest one can be got: an older one in between is there to read what it brought.
            let get = u.newer.iter().find(|n| n.here).or(u.newer.first()).map(|n| n.version.clone());
            for n in &u.newer {
                ui.add_space(8.0);
                card(ui, &format!("Version {}", n.version), |ui| {
                    hint(ui, &if n.title.is_empty() || n.title.trim_start_matches('v') == n.version { n.date.clone() } else { format!("{}, {}", n.title, n.date) });
                    // They are written as Markdown, for the page of the version.
                    let text = n.notes.trim();
                    if text.is_empty() { value(ui, "No notes were written for this version."); } else {
                        let page = self.notes.entry(n.version.clone()).or_default();
                        if page.0 != text { *page = (text.into(), kit::Doc::markdown(&drawable(text))) }
                        page.1.show(ui);
                    }
                    let why = off.unwrap_or(if !n.here { "This version has no file for this kind of computer" } else { "Working" });
                    if get.as_ref() == Some(&n.version) && u.next.as_ref() != Some(&n.version) && button_with(ui, Icon::Download, &format!("Install {}", n.version), Tone::Primary, off.is_none() && n.here && !busy, why).clicked() { let v = n.version.clone(); self.go(cx, Todo::Install, "update_install", json!({ "version": v })) }
                });
            }
            if let Some(why) = off { ui.add_space(8.0); states::note(ui, Icon::Info, why) }
        }));
    }

    // ------------------------------------------------------------ notices

    /// What is known to be broken now, in the words of the maker.
    fn notices(&mut self, ui: &mut Ui, s: &Status) {
        if s.notices.is_empty() { states::empty(ui, Icon::Ok, "No notices", "When something is broken in this version, it is said here."); return }
        scroll(ui, "field.notices", |ui| padded(ui, |ui| for n in &s.notices {
            card(ui, &n.title, |ui| {
                hint(ui, &if n.important { format!("Important, {}", n.date) } else { n.date.clone() });
                if !n.text.is_empty() { value(ui, &n.text); }
            });
            ui.add_space(8.0);
        }));
    }

    // ------------------------------------------------------------ GitHub

    fn github(&mut self, ui: &mut Ui, cx: &mut Cx, s: &Status) {
        scroll(ui, "field.github", |ui| padded(ui, |ui| {
            let g = &s.github;
            if !s.trouble.is_empty() { states::note(ui, Icon::Warning, &s.trouble); ui.add_space(6.0) }
            if !s.public.is_empty() {
                card(ui, "Public page", |ui| {
                    let page = format!("https://github.com/{}", s.public);
                    value(ui, page.trim_start_matches("https://"));
                    hint(ui, "Reports, downloads and new versions. Nothing goes there by itself: you see a report first and press Create on GitHub.");
                    if button(ui, Icon::Github, "Open the page").clicked() && let Err(e) = kit::outside::open(&page) { cx.error(&area::AreaError::internal(e)) }
                });
                ui.add_space(8.0);
                hint(ui, "That is where your reports go. You do not need to set up or connect anything else.");
                if link(ui, if self.adv { "Hide the private-repository setup" } else { "Set up a private repository of your own instead (advanced)" }).clicked() { self.adv ^= true }
                ui.add_space(4.0);
            }
            let adv = s.public.is_empty() || self.adv;
            if adv {
            card(ui, "Connection", |ui| match g.state.as_str() {
                "connected" => {
                    row(ui, "Signed in as", |ui| value(ui, &g.login));
                    if g.until_closed { states::note(ui, Icon::Warning, "This computer has no keychain that answers, so the sign-in lasts until the program is closed.") }
                    if button(ui, Icon::Logout, "Disconnect...").clicked() { self.ask = Some(Ask::danger("Disconnect GitHub", "Forget the GitHub sign-in on this computer? Reports wait here and updates are not found until you connect again.", "Disconnect", Question::Disconnect)) }
                }
                "signing" => {
                    let t = |k: &str| g.code.as_ref().and_then(|c| c.get(k)).and_then(|v| v.as_str()).unwrap_or("").to_string();
                    ui.label(format!("On any phone or computer, open {} and type this code:", t("page").trim_start_matches("https://")));
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(t("code")).font(egui::FontId::monospace(30.0)).color(colors().strong)).selectable(true));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if button(ui, Icon::Copy, "Copy code").clicked() { ui.ctx().copy_text(t("code")); cx.ok("Code copied") }
                        if button(ui, Icon::Copy, "Copy address").clicked() { ui.ctx().copy_text(t("page")); cx.ok("Address copied") }
                        if button(ui, Icon::None, "Cancel").clicked() { self.go(cx, Todo::Cancel, "github_cancel", json!({})) }
                        states::busy(ui);
                        hint(ui, "Waiting for GitHub...");
                    });
                }
                _ => {
                    if g.state == "ended" { states::note(ui, Icon::Warning, "The sign-in has ended. Connect again; nothing was lost.") }
                    ui.label("Reports go to one private repository on GitHub, and new versions come from it. It belongs to whoever gave you this program. Only that one repository is opened.");
                    ui.add_space(4.0);
                    let busy = self.busy(|t| matches!(t, Todo::Connect)) || self.key_busy;
                    ui.horizontal(|ui| {
                        // Only what this build can do: a way that is always grey helps nobody.
                        if g.with_code && button_with(ui, Icon::Github, "Connect with a code", Tone::Primary, !busy, "Working").clicked() { self.go(cx, Todo::Connect, "github_connect", json!({})) }
                        if button_with(ui, Icon::Key, "Use a key", if g.with_code || self.with_key { Tone::Normal } else { Tone::Primary }, !busy, "Working").clicked() { self.with_key ^= true }
                        if busy { states::busy(ui); }
                    });
                    if self.with_key {
                        ui.add_space(6.0);
                        hint(ui, "Paste the key you were given. It is kept in the keychain of this computer.");
                        ui.horizontal(|ui| {
                            password(ui, &mut self.key, "GitHub key", 380.0);
                            if button_with(ui, Icon::Connect, "Connect", Tone::Normal, !busy && self.key.trim().len() > 10, "Paste the key first").clicked() {
                                // Not an op on purpose: a person types this, and no AI ever sees it.
                                self.key_busy = true;
                                let (key, out, ctx, s) = (self.key.clone(), self.key_result.clone(), ui.ctx().clone(), self.service.clone());
                                std::thread::spawn(move || { let r = s.connect_with_key(&key); *out.lock().unwrap() = Some(r); ctx.request_repaint() });
                            }
                        });
                        ui.add_space(4.0);
                        if link(ui, if self.steps { "Hide how a key is made" } else { "How a key is made (for the owner of the repository)" }).clicked() { self.steps ^= true }
                        if self.steps {
                            for (n, t) in STEPS.iter().enumerate() { hint(ui, &format!("{}. {t}", n + 1)); }
                            if button(ui, Icon::Github, "Open that page").on_hover_text(KEYS).clicked() && let Err(e) = kit::outside::open(KEYS) { cx.error(&area::AreaError::internal(e)) }
                        }
                    }
                }
            });
            ui.add_space(8.0);
            card(ui, "Private repository", |ui| {
                let on = g.state == "connected";
                row(ui, "Used now", |ui| value(ui, if g.repository.is_empty() { "None" } else { &g.repository }));
                let busy = self.busy(|t| matches!(t, Todo::Choose | Todo::List));
                ui.horizontal(|ui| {
                    if self.repos.is_empty() { ui.add_enabled_ui(on, |ui| field(ui, &mut self.repo, "owner/name", 300.0)).response.on_disabled_hover_text("Connect GitHub first"); }
                    else { let o: Vec<(String, &str)> = self.repos.iter().map(|r| (r.clone(), r.as_str())).collect(); choice(ui, "Repository", &mut self.repo, &o, 300.0); }
                    if button_with(ui, Icon::Check, "Use this one", Tone::Normal, on && !busy && self.repo.contains('/'), if on { "Type or pick a repository first" } else { "Connect GitHub first" }).clicked() { let r = self.repo.trim().to_string(); self.go(cx, Todo::Choose, "github_repository", json!({ "name": r })) }
                    if button_with(ui, Icon::List, "Show my repositories", Tone::Quiet, on && !busy, if on { "Working" } else { "Connect GitHub first" }).clicked() { self.go(cx, Todo::List, "github_repositories", json!({})) }
                    if busy { states::busy(ui); }
                });
                hint(ui, "It is asked before every upload whether the repository is still private. If it is not, nothing is sent.");
            });
            }
            ui.add_space(8.0);
            card(ui, "What is sent", |ui| {
                let mut auto = s.auto;
                if switch(ui, &mut auto, "Send crash reports by themselves").changed() { self.go(cx, Todo::Auto, "auto", json!({ "on": auto })) }
                hint(ui, "A crash that was seen before adds to the same issue. Without internet, reports wait and go later.");
                ui.add_space(6.0);
                row(ui, "Always take out", |ui| {
                    let mut t = self.hide.clone().unwrap_or_else(|| s.hide.join(", "));
                    let w = (ui.available_width() - 90.0).clamp(120.0, 480.0);
                    if field(ui, &mut t, "Names, separated by commas", w).changed() { self.hide = Some(t) }
                    let changed = self.hide.is_some();
                    if button_with(ui, Icon::Save, "Save", Tone::Normal, changed, "Nothing was changed").clicked() { let w: Vec<String> = self.hide.clone().unwrap_or_default().split(',').map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect(); self.go(cx, Todo::Hide, "hide_words", json!({ "words": w })) }
                });
                hint(ui, &format!("{} names of rooms, devices, scenes and variables are known and are taken out by themselves.", s.names));
            });
        }));
    }
}

impl Area for Page {
    fn key(&self) -> &'static str { "field" }
    fn name(&self) -> &'static str { "Issues and Updates" }
    fn icon(&self) -> Icon { Icon::Bug }
    fn place(&self) -> Place { Place::Hidden }
    fn order(&self) -> i32 { 95 }
    /// Looking for a new version and telling about a problem need no controller: Composer has the first on its first window.
    fn alone(&self) -> bool { true }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.running.is_some() { watch(cx.ctx); self.service.attach(cx.ctx) }
        let c = self.service.changes.load(Ordering::Relaxed);
        if c != self.seen { self.seen = c; cx.ops.refresh("field") }
        self.finish(cx);
        let away = !cx.ops.is_connected();
        let mut back = false;
        pane_title(ui, "Issues and Updates", |ui| if away { back = button(ui, Icon::Connect, "Connect to a system...").clicked() });
        if back { cx.publish(Msg::Run("shell.connect".into())) }
        let Some(s) = cx.ops.read::<Status>("field", "status", json!({})).show(ui, cx.ops, "Reading...") else { return };
        let waiting = s.waiting + s.held;
        let reports = if waiting > 0 { format!("Sent Issues ({waiting})") } else { "Sent Issues".into() };
        let updates = if s.update.newer.is_empty() { "Program Updates" } else { "Program Updates (new)" };
        let notices = if s.notices.is_empty() { "Notices".into() } else { format!("Notices ({})", s.notices.len()) };
        if self.get && !self.busy(|t| matches!(t, Todo::Install)) && s.update.loading.is_none() {
            self.get = false;
            if let Some(n) = s.update.newer.iter().find(|n| n.here) { let v = n.version.clone(); self.go(cx, Todo::Install, "update_install", json!({ "version": v })) }
        }
        padded(ui, |ui| ABOUT.line(ui));
        kit::tabs(ui, "field.tabs", &mut self.tab, &[(Tab::Write, "Report Issue"), (Tab::Reports, &reports), (Tab::Updates, updates), (Tab::Notices, &notices), (Tab::Github, "Where Issues Are Sent")]);
        match self.tab { Tab::Write => self.write(ui, cx, &s), Tab::Reports => self.reports(ui, cx, &s), Tab::Updates => self.updates(ui, cx, &s), Tab::Notices => self.notices(ui, &s), Tab::Github => self.github(ui, cx, &s) }
    }
    fn commands(&self, _: &Cx) -> Vec<Command> { self.anywhere() }
    /// In the Help menu and the command search from every screen, as in Composer (Help > Check for Updates, Feedback >
    /// Report Issue); running one shows this page first.
    fn anywhere(&self) -> Vec<Command> {
        vec![
            Command::new("field.report", "Report Issue...", Icon::Bug).menu("Help"),
            Command::new("field.reports", "Sent Issues", Icon::List).menu("Help"),
            Command::new("field.updates", "Check for Updates", Icon::Download).menu("Help").key(Modifiers::COMMAND | Modifiers::SHIFT, Key::U),
            Command::new("field.notices", "Notices", Icon::Info).menu("Help"),
            Command::new("field.update_now", "Get the Newest Version", Icon::Download),
            Command::new("field.restart", "Restart to Update...", Icon::Restart).menu("Help").only_if(self.service.ready().is_some(), "This is the newest version on this computer"),
            Command::new("field.github", "Connect GitHub (for reports and updates)", Icon::Github),
        ]
    }
    fn run(&mut self, id: &str, _: &mut Cx) {
        match id {
            "field.report" => self.tab = Tab::Write,
            "field.reports" => self.tab = Tab::Reports,
            "field.updates" => { self.tab = Tab::Updates; self.look = true }
            "field.notices" => self.tab = Tab::Notices,
            "field.update_now" => { self.tab = Tab::Updates; self.get = true }
            "field.restart" => { self.tab = Tab::Updates; self.ask = Some(restart()) }
            "field.github" => self.tab = Tab::Github,
            _ => {}
        }
    }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::Other { to: "field", .. }) }
    fn receive(&mut self, m: Msg, _: &mut Cx) {
        let Msg::Other { what, data, .. } = m else { return };
        match what { "report" => { self.tab = Tab::Write; if let Some(t) = data.as_str() && self.note.is_empty() { self.note = t.into(); self.draft = None } } "reports" => self.tab = Tab::Reports, "updates" => self.tab = Tab::Updates, "github" => self.tab = Tab::Github, _ => {} }
    }
    /// A session began: learn the names of that system before anything could go wrong in it.
    fn events(&self) -> &'static [&'static str] { &["status"] }
    fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) {
        if self.running.is_none() { return }
        watch(cx.ctx);
        self.service.attach(cx.ctx);
        let since = e.data["since_ms"].as_u64().unwrap_or(0);
        if e.data["state"] == "connected" && since != self.session {
            self.session = since; self.go(cx, Todo::Learn, "learn_names", json!({})) }
    }
}

/// Without a private repository of one's own, reports go to the public page, by hand.
// Whenever there is a public page, a report goes there. A private repository, if one is set up, is only an owner's extra and never takes a normal report.
fn open_way(s: &Status) -> bool { !s.public.is_empty() }
fn public_button(ui: &mut Ui, busy: bool) -> bool { button_with(ui, Icon::Github, "Report on GitHub", Tone::Primary, !busy, "Working").on_hover_text("Copies the report and opens the form in your browser. Nothing is sent until you press Create there").clicked() }
fn save_button(ui: &mut Ui, busy: bool) -> bool { button_with(ui, Icon::Save, "Save as a File...", Tone::Normal, !busy, "Working").on_hover_text("The same text and log that would be sent, for a mail").clicked() }
fn as_file(l: &Line) -> Files<String> { Files::save("Save the report", "Composer report.txt", format!("{}\n\n{}\n\nLog\n{}\n", l.title, l.text, l.log)).kind("Text", &["txt"]) }
