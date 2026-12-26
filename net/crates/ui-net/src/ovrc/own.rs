//! "You and your company": what OvrC tells you about, your sign-in, your company as the customer sees it, the people of your company and their groups
//! (OvrC calls it Manage Access), and what OvrC counted in a month. It has nothing to do with one customer, so it opens from the strip at the top.
//! A password goes out once and stays nowhere here; a link for a colleague is shown once.
use super::entertainment::{Fact, facts, help, line, secret, strong};
use super::gear::{Act, Edit, ask};
use super::newjob_ask::Said;
use super::newjob_form::is_mail;
use super::power::{theirs, waiting};
use super::shapes::{Customer, Kept, read, trouble};
use super::sign::Terms;
use area::{AreaError, Cx, Jobs, Value, json};
use egui::Ui;
use kit::files::Files;
use kit::{Icon, colors, controls, scroll, states};
use serde::Deserialize;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(5 * 60);
const SAME: &str = "Nothing is different yet";
/// What became of a change on this page stands with this.
pub const KEY: &str = "own";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Tells { pub settings: Vec<Setting>, pub banners: Vec<Banner> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Setting { pub key: String, pub label: String, pub on: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Banner { pub banner: String, pub title: String, pub says: String, pub url: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Company { pub name: String, pub contact: String, pub logo: String, pub help: Vec<Line>, pub says: String }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Line { pub phone: String, pub ext: String, pub email: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct People { pub says: String, pub people: Vec<Mate>, pub groups: Option<Vec<Group>> }
/// Somebody of the company.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Mate { pub me: bool, pub person: String, pub name: String, pub first: String, pub last: String, pub email: String, pub status: String, pub groups: Vec<String> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Group { pub group: String, pub name: String, pub about: String, pub people: Option<i64>, pub customers: Option<i64>, pub all: Option<bool>, pub may: Vec<String>, pub says: String, pub reaches: Option<Vec<Reach>> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Reach { pub customer: String, pub name: String, pub all: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Reports { pub plans: Vec<Fact>, pub tickets: Vec<Fact>, pub systems: Vec<System>, pub age: Option<Vec<Fact>>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct System { pub system: String, pub name: String, pub rows: Vec<Fact> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Told { pub good: bool, pub says: String, pub rows: Vec<Fact>, pub link: String, pub url: String }

const MAY: [(&str, &str); 4] = [("admin", "Manage the company"), ("delete", "Delete things"), ("cameras", "See cameras"), ("firmware", "Update devices")];

// ------------------------------------------------------------------- what is filled in

/// A group while it is filled in.
#[derive(Clone, Default, PartialEq)]
pub struct Rights { pub name: String, pub about: String, pub may: [bool; 4], pub all: bool, pub people: Vec<String>, pub customers: Vec<String> }
#[derive(Clone, PartialEq)]
pub enum Form {
    Mate { person: String, was: (String, String), first: String, last: String },
    /// `people` and `customers`: who there is to choose from. `find` is only for looking.
    Group { group: String, was: Rights, now: Box<Rights>, people: Vec<(String, String)>, customers: Vec<(String, String)>, some: bool, find: String },
    Owner { person: String, name: String, groups: Vec<(String, String, bool)> },
    Company { contact: bool, was: String, now: String },
    Help { which: usize, was: Line, now: Line },
}
impl Form {
    pub fn title(&self) -> &'static str { match self { Form::Mate { .. } => "Another name", Form::Group { group, .. } => if group.is_empty() { "A new group" } else { "Change the group" }, Form::Owner { .. } => "Give your company to somebody else", Form::Company { contact: true, .. } => "The contact of your company", Form::Company { .. } => "The name of your company", Form::Help { .. } => "A help line" } }
    pub fn why_not(&self) -> Option<String> {
        let same = |b: bool| b.then(|| SAME.to_string());
        match self {
            Form::Mate { was, first, last, .. } => (first.trim().is_empty() || last.trim().is_empty()).then(|| "Fill in both".into()).or_else(|| same(was.0 == first.trim() && was.1 == last.trim())),
            Form::Group { was, now, group, some, .. } => now.name.trim().is_empty().then(|| "It needs a name".into()).or_else(|| (group.is_empty() && !now.whole() && now.customers.is_empty() && !some).then(|| "Choose which customers it reaches".into())).or_else(|| same(was == &**now)),
            Form::Owner { .. } => None,
            Form::Company { was, now, .. } => now.trim().is_empty().then(|| "It cannot be empty".into()).or_else(|| same(was == now.trim())),
            Form::Help { was, now, .. } => (!now.email.trim().is_empty() && !is_mail(&now.email)).then(|| "This is not an email address".into()).or_else(|| same(was == now)),
        }
    }
    pub fn call(&self) -> (&'static str, Value) {
        match self {
            Form::Mate { person, first, last, .. } => ("colleague_change", json!({ "person": person, "first": first.trim(), "last": last.trim() })),
            Form::Group { group, was, now, .. } => {
                let mut a = json!({});
                if was.name != now.name.trim() { a["name"] = json!(now.name.trim()) }
                if was.about != now.about.trim() { a["about"] = json!(now.about.trim()) }
                for (i, (k, _)) in MAY.iter().enumerate() { if was.may[i] != now.may[i] { a[*k] = json!(now.may[i]) } }
                if was.all != now.all { a["all"] = json!(now.all) }
                if was.people != now.people { a["people"] = json!(now.people) }
                if was.customers != now.customers { a["customers"] = json!(now.customers) }
                if group.is_empty() { ("group_new", a) } else { a["group"] = json!(group); ("group_change", a) }
            }
            Form::Owner { person, groups, .. } => ("company_owner", json!({ "person": person, "groups": groups.iter().filter(|g| g.2).map(|g| &g.0).collect::<Vec<_>>() })),
            Form::Company { contact, now, .. } => ("company_change", if *contact { json!({ "contact": now.trim() }) } else { json!({ "name": now.trim() }) }),
            Form::Help { which, now, .. } => { let mut a = json!({}); a[format!("help{which}")] = json!({ "phone": now.phone.trim(), "ext": now.ext.trim(), "email": now.email.trim() }); ("company_change", a) }
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) {
        match self {
            Form::Mate { first, last, .. } => { line(ui, "First name", first, "", 220.0); line(ui, "Last name", last, "", 220.0) }
            Form::Group { now, people, customers, some, find, .. } => {
                help(ui, "A group says what somebody of your company may do, and which customers he reaches. Whoever is in several groups may do what each of them allows.");
                line(ui, "Name", &mut now.name, "", 240.0);
                line(ui, "What it is for", &mut now.about, "", 240.0);
                controls::heading(ui, "In it");
                ui.horizontal_wrapped(|ui| for (id, n) in people.iter() { pick(ui, n, id, &mut now.people) });
                controls::heading(ui, "It may");
                for (i, (_, t)) in MAY.iter().enumerate() { controls::switch(ui, &mut now.may[i], t); }
                controls::heading(ui, "It reaches");
                if now.may[0] || now.may[2] { controls::hint(ui, "All customers: whoever manages the company or sees cameras reaches all of them."); return }
                controls::switch(ui, &mut now.all, "All customers");
                if now.all { return }
                if *some { controls::hint(ui, "It also reaches single locations. They stay as they are; you change them on OvrC's own page."); }
                if customers.len() > 12 { controls::search(ui, find, "Find a customer", 240.0); }
                let f = find.trim().to_lowercase();
                egui::ScrollArea::vertical().id_salt("ovrc group customers").max_height(crate::room::scaled(170.0)).show(ui, |ui| ui.horizontal_wrapped(|ui| for (id, n) in customers.iter().filter(|c| f.is_empty() || c.1.to_lowercase().contains(&f)) { pick(ui, n, id, &mut now.customers) }));
            }
            Form::Owner { name, groups, .. } => {
                states::note(ui, Icon::Warning, &format!("{name} then owns your whole company in OvrC, with every customer. Only he can give it back."));
                controls::hint(ui, "In which groups are you afterwards?");
                ui.horizontal_wrapped(|ui| for g in groups { if controls::chip(ui, &g.1, g.2).clicked() { g.2 ^= true } });
            }
            Form::Company { contact, now, .. } => { help(ui, "The customer sees it in his OvrC app."); line(ui, if *contact { "Contact" } else { "Name" }, now, "", 260.0) }
            Form::Help { now, .. } => { help(ui, "Whom the customer calls or writes to from his OvrC app. An empty one is not shown."); line(ui, "Phone", &mut now.phone, "", 180.0); line(ui, "Extension", &mut now.ext, "", 90.0); line(ui, "Email", &mut now.email, "", 240.0) }
        }
    }
}
impl Rights { /** It reaches everybody anyway. */ fn whole(&self) -> bool { self.all || self.may[0] || self.may[2] } }
fn pick(ui: &mut Ui, text: &str, id: &str, all: &mut Vec<String>) { let on = all.iter().any(|x| x == id); if controls::chip(ui, text, on).clicked() { if on { all.retain(|x| x != id) } else { all.push(id.into()) } } }

// ------------------------------------------------------------------- the page

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Part { #[default] Tells, SignIn, Company, People, Reports }
const PARTS: [(Part, &str); 5] = [(Part::Tells, "What OvrC tells you"), (Part::SignIn, "Your sign-in"), (Part::Company, "Your company"), (Part::People, "People and groups"), (Part::Reports, "Reports")];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
enum Todo { Tells, Company, People, Reports(String, i64, i64), Terms, Good, Free, Link(String), Reach(String), File }

#[derive(Default)]
pub struct Own {
    jobs: Jobs<Todo>, part: Part, tells: Kept<Tells>, company: Kept<Company>, people: Kept<People>, reports: Kept<Reports>,
    /// Which report: the plan, the month, the year.
    of: Option<(String, i64, i64)>,
    terms: Option<Terms>,
    /// The old password, the new one and once more. They are gone once they were sent.
    old: String, new: String, once_more: String, code: String,
    dealer: String, dealer_password: String,
    mail: String,
    /// The answer to a question of this page that changes nothing, and what was asked.
    answer: Option<(&'static str, Result<Told, AreaError>)>,
    /// Whose link it is, and which group.
    whose: String,
    logo: Option<Files<()>>,
}

impl Own {
    pub fn again(&mut self) { (self.tells.again(), self.company.again(), self.people.again(), self.reports.again()); }
    /// It was sent: nothing secret stays.
    pub fn saved(&mut self, op: &str) { match op { "password_change" => (self.old, self.new, self.once_more) = Default::default(), "code_sure" => self.code.clear(), "dealer_link" | "dealer_unlink" => self.dealer_password.clear(), _ => {} } }
    pub fn work(&mut self, ctx: &egui::Context) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Some(e.clone()) }
            match todo {
                Todo::Tells => self.tells.take(r),
                Todo::Company => self.company.take(r),
                Todo::People => self.people.take(r),
                Todo::Reports(p, m, y) => if self.of == Some((p, m, y)) { self.reports.take(r) },
                Todo::Terms => match r.and_then(read) { Ok(t) => self.terms = Some(t), Err(e) => kit::toast::error(ctx, trouble(&e).1) },
                Todo::Good => self.answer = Some(("good", r.and_then(read))),
                Todo::Free => self.answer = Some(("free", r.and_then(read))),
                Todo::Link(p) => { self.whose = p; self.answer = Some(("link", r.and_then(read))) }
                Todo::Reach(g) => { self.whose = g; self.answer = Some(("reach", r.and_then(read))) }
                Todo::File => match r.and_then(read::<Told>) { Ok(t) => ctx.open_url(egui::OpenUrl::new_tab(&t.url)), Err(e) => kit::toast::error(ctx, trouble(&e).1) },
            }
        }
        None
    }
    fn look(&mut self, cx: &Cx, todo: Todo, op: &'static str, args: Value) { self.answer = None; self.jobs.start(todo, cx.run("ovrc", op, args)) }
    /// What was asked on this page, and its answer below it.
    fn answered(&self, ui: &mut Ui, what: &str) { match &self.answer { Some((w, Ok(t))) if *w == what => { if !t.says.is_empty() { states::note(ui, if what == "good" && !t.good { Icon::Warning } else { Icon::Info }, &t.says) } facts(ui, &t.rows) } Some((w, Err(e))) if *w == what => states::note(ui, Icon::Warning, &trouble(e).1), _ => {} } }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx, user: &str, customers: &[Customer], on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<Act> {
        match self.part {
            Part::Tells => if let Some(a) = self.tells.due(OLD) { self.jobs.start(Todo::Tells, cx.run("ovrc", "my_settings", super::args(json!({}), a))) },
            Part::SignIn => {}
            Part::Company => if let Some(a) = self.company.due(OLD) { self.jobs.start(Todo::Company, cx.run("ovrc", "company_page", super::args(json!({}), a))) },
            Part::People => if let Some(a) = self.people.due(OLD) { self.jobs.start(Todo::People, cx.run("ovrc", "people", super::args(json!({}), a))) },
            Part::Reports => {
                let (p, m, y) = self.of.get_or_insert_with(last_month).clone();
                if let Some(a) = self.reports.due(OLD) { self.jobs.start(Todo::Reports(p.clone(), m, y), cx.run("ovrc", "reports", super::args(json!({ "plan": p, "month": m, "year": y }), a))) }
            }
        }
        let mut act = None;
        if let Some((_, files)) = Files::show(&mut self.logo, ui.ctx()) && let Some(f) = files.first() { act = Some(ask(KEY, "company_logo", json!({ "file": f.to_string_lossy() }))) }
        let part = self.part;
        let mut show = part;
        scroll(ui, &format!("ovrc own {part:?}"), |ui| controls::padded(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.horizontal_wrapped(|ui| for (p, t) in PARTS { if controls::chip(ui, t, p == part).clicked() { show = p } });
            if let Some((_, s)) = said.filter(|s| s.0 == KEY) { s.ui(ui); ui.add_space(4.0); }
            let b = Bar { on, wait };
            let did = match part { Part::Tells => self.tells_ui(ui, b), Part::SignIn => self.sign_ui(ui, cx, user, b), Part::Company => self.company_ui(ui, b), Part::People => self.people_ui(ui, cx, customers, b), Part::Reports => { self.reports_ui(ui, cx); None } };
            act = did.or(act.take());
        }));
        if show != part { (self.part, self.answer) = (show, None); self.saved("password_change"); }
        act
    }

    fn tells_ui(&mut self, ui: &mut Ui, b: Bar) -> Option<Act> {
        help(ui, "What OvrC writes to you about, for all your customers together. For one house or one device you set it there.");
        let Some(k) = &self.tells.now else { if waiting(ui, &self.tells, "Reading your settings...") { self.tells.again() } return None };
        if let Some(e) = &self.tells.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let mut act = None;
        for s in &k.settings { let mut now = s.on; ui.add_enabled_ui(b.on, |ui| controls::switch(ui, &mut now, &s.label)); if now != s.on { let mut a = json!({}); a[&s.key] = json!(now); act = Some(ask(KEY, "my_settings_set", a)) } }
        if !k.banners.is_empty() { ui.add_space(6.0); controls::heading(ui, "Messages of OvrC"); }
        for x in &k.banners {
            controls::card(ui, "", |ui| {
                strong(ui, &x.title);
                if !x.says.is_empty() { help(ui, &x.says) }
                ui.horizontal_wrapped(|ui| {
                    if !x.url.is_empty() && controls::button(ui, Icon::Jump, "Read more").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(&x.url)) }
                    if b.button(ui, Icon::Check, "Put it away...", &x.title, "") { act = Some(ask(KEY, "banner_seen", json!({ "banner": x.banner }))) }
                });
            });
        }
        act
    }

    fn sign_ui(&mut self, ui: &mut Ui, cx: &Cx, user: &str, b: Bar) -> Option<Act> {
        let mut act = None;
        controls::card(ui, "Another password", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            help(ui, &format!("For {}. Your phone, and wherever else you are signed in to OvrC, wants the new one then.", if user.is_empty() { "your sign-in" } else { user }));
            secret(ui, "The password now", &mut self.old);
            secret(ui, "The new one", &mut self.new);
            secret(ui, "The new one again", &mut self.once_more);
            let why = if self.old.is_empty() || self.new.is_empty() { "Fill in all three" } else if self.new != self.once_more { "The new one is not the same twice" } else { "" };
            ui.horizontal_wrapped(|ui| {
                if controls::button_with(ui, Icon::Check, "Would OvrC take it?", controls::Tone::Normal, !self.new.is_empty() && !self.jobs.any(), "Type the new one first").on_hover_text("Changes nothing").clicked() { let a = json!({ "password_secret": self.new }); self.look(cx, Todo::Good, "password_good", a) }
                if controls::button_with(ui, Icon::Key, "Change it...", controls::Tone::Primary, b.on && why.is_empty(), if b.on { why } else { b.wait }).clicked() { act = Some(ask(KEY, "password_change", json!({ "old_secret": self.old, "new_secret": self.new }))) }
            });
            self.answered(ui, "good");
        });
        controls::card(ui, "The second step", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            help(ui, "How OvrC sends you the code when you sign in. You choose it on OvrC's own page; then a code comes, and you can type it here.");
            theirs(ui, "Your name, Security.", "Open OvrC");
            line(ui, "Code", &mut self.code, "", 120.0);
            if b.button_if(ui, Icon::Check, "Confirm it...", !self.code.trim().is_empty(), "Type the code first") { act = Some(ask(KEY, "code_sure", json!({ "code_secret": self.code.trim() }))) }
        });
        controls::card(ui, "Your Control4 dealer sign-in", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            help(ui, "OvrC needs it to register controllers and to take over Control4 houses for your company.");
            line(ui, "User name", &mut self.dealer, "", 220.0);
            secret(ui, "Its password", &mut self.dealer_password);
            ui.horizontal_wrapped(|ui| {
                let name = !self.dealer.trim().is_empty();
                if b.button_if(ui, Icon::Bind, "Link it...", name && !self.dealer_password.is_empty(), "Fill in both") { act = Some(ask(KEY, "dealer_link", json!({ "user": self.dealer.trim(), "password_secret": self.dealer_password }))) }
                if b.button_if(ui, Icon::Unbind, "Take it out...", name, "Type the user name first") { act = Some(ask(KEY, "dealer_unlink", json!({ "user": self.dealer.trim() }))) }
            });
        });
        match &self.terms {
            Some(t) => { let mut hide = false; controls::card(ui, "", |ui| { hide = controls::link(ui, "Hide it").clicked(); t.ui(ui) }); if hide { self.terms = None } }
            None => if controls::link(ui, "OvrC's terms, and what it does with your data").clicked() { self.jobs.start(Todo::Terms, cx.run("ovrc", "terms", json!({}))) },
        }
        act
    }

    fn company_ui(&mut self, ui: &mut Ui, b: Bar) -> Option<Act> {
        let Some(k) = &self.company.now else { if waiting(ui, &self.company, "Reading your company...") { self.company.again() } return None };
        if let Some(e) = &self.company.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        help(ui, &k.says);
        let (mut act, mut logo) = (None, false);
        controls::card(ui, "", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for (t, v, contact) in [("Name", &k.name, false), ("Contact", &k.contact, true)] {
                super::fact(ui, t, if v.is_empty() { "None" } else { v });
                if b.button(ui, Icon::Edit, "Change...", if contact { "the contact" } else { "the name" }, "") { act = edit(Form::Company { contact, was: v.clone(), now: v.clone() }) }
            }
        });
        for (i, h) in k.help.iter().enumerate() {
            controls::card(ui, if i == 0 { "Help line" } else { "Second help line" }, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (t, v) in [("Phone", &h.phone), ("Extension", &h.ext), ("Email", &h.email)] { super::fact(ui, t, if v.is_empty() { "None" } else { v }) }
                if b.button(ui, Icon::Edit, "Change...", if i == 0 { "the help line" } else { "the second help line" }, "") { act = edit(Form::Help { which: i + 1, was: h.clone(), now: h.clone() }) }
            });
        }
        controls::card(ui, "Logo", |ui| {
            controls::hint(ui, "Every customer sees it in his OvrC app.");
            ui.horizontal_wrapped(|ui| {
                if !k.logo.is_empty() && controls::button(ui, Icon::Jump, "See it in the browser").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(&k.logo)) }
                logo = b.button(ui, Icon::Open, "Another logo...", "", "A PNG or JPEG file of 2 MB at most");
                if b.button_if(ui, Icon::Delete, "Take it away...", !k.logo.is_empty(), "There is none") { act = Some(ask(KEY, "company_logo_delete", json!({}))) }
            });
        });
        if logo { self.logo = Some(Files::open("The logo of your company", "Take it", ()).kind("Pictures", &["png", "jpg", "jpeg"]).help("It asks before it goes to OvrC.")) }
        act
    }

    fn people_ui(&mut self, ui: &mut Ui, cx: &Cx, customers: &[Customer], b: Bar) -> Option<Act> {
        help(ui, "Who of your company works in OvrC, and which group may do what. Your technicians each have a sign-in of their own.");
        let Some(k) = self.people.now.take() else { if waiting(ui, &self.people, "Reading who works with you...") { self.people.again() } return None };
        if let Some(e) = &self.people.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let mut act = None;
        controls::hint(ui, &k.says);
        let groups = k.groups.as_deref().unwrap_or(&[]);
        for p in &k.people {
            let who = if p.name.is_empty() { &p.email } else { &p.name };
            controls::card(ui, "", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let invited = p.status.eq_ignore_ascii_case("INVITED");
                ui.horizontal_wrapped(|ui| { strong(ui, who); if *who != p.email { controls::hint(ui, &p.email); } if p.me { controls::badge(ui, "You", colors().info); } if invited { controls::badge(ui, "Invited, not in yet", colors().info); } });
                if !p.groups.is_empty() { controls::hint(ui, &format!("In {}", p.groups.join(", "))); }
                ui.horizontal_wrapped(|ui| {
                    if b.button(ui, Icon::Edit, "Rename...", who, "") { act = edit(Form::Mate { person: p.person.clone(), was: (p.first.clone(), p.last.clone()), first: p.first.clone(), last: p.last.clone() }) }
                    if invited && b.button(ui, Icon::Email, "Send the mail again...", who, "") { act = Some(ask(KEY, "colleague_mail_again", json!({ "person": p.person }))) }
                    if invited && !p.email.is_empty() && b.button(ui, Icon::Key, "Show his link", who, "When the mail does not reach him: the link with which he opens his account. Shown once") { self.look(cx, Todo::Link(p.person.clone()), "colleague_link", json!({ "email": p.email })) }
                    if !p.me && b.button(ui, Icon::Delete, "Take him out...", who, "He reaches no customer any more, at once") { act = Some(ask(KEY, "colleague_delete", json!({ "person": p.person }))) }
                    if !p.me && b.button(ui, Icon::Star, "Give him the company...", who, "Only he can give it back") { act = edit(Form::Owner { person: p.person.clone(), name: who.clone(), groups: groups.iter().map(|g| (g.group.clone(), g.name.clone(), false)).collect() }) }
                });
                if self.whose == p.person && let Some(("link", r)) = &self.answer {
                    match r { Ok(t) => { controls::code(ui, &t.link); controls::hint(ui, &t.says); if controls::button(ui, Icon::Copy, "Copy the link").clicked() { super::copy(ui, &t.link) } } Err(e) => states::note(ui, Icon::Warning, &trouble(e).1) }
                }
            });
        }
        controls::card(ui, "Somebody new", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            theirs(ui, "A new colleague is invited on OvrC's own page: your name, Manage Access.", "Open OvrC");
            line(ui, "His email", &mut self.mail, "name@example.com", 240.0);
            if controls::button_with(ui, Icon::Search, "Is it free?", controls::Tone::Normal, is_mail(&self.mail) && !self.jobs.any(), "Type an address first").on_hover_text("Whether somebody has an account in OvrC with it already. Changes nothing").clicked() { let a = json!({ "email": self.mail.trim() }); self.look(cx, Todo::Free, "colleague_free", a) }
            self.answered(ui, "free");
        });
        ui.add_space(6.0);
        controls::heading(ui, "Groups");
        if k.groups.is_none() { controls::hint(ui, "OvrC does not show you the groups. Whoever manages your company sees them."); }
        let people: Vec<(String, String)> = k.people.iter().map(|p| (p.person.clone(), if p.name.is_empty() { p.email.clone() } else { p.name.clone() })).collect();
        let all: Vec<(String, String)> = customers.iter().filter(|c| !c.shared).map(|c| (c.id.clone(), c.name.clone())).collect();
        if k.groups.is_some() && b.button(ui, Icon::Add, "New group...", "", "") { act = edit(Form::Group { group: String::new(), was: Rights::default(), now: Box::default(), people: people.clone(), customers: all.clone(), some: false, find: String::new() }) }
        for g in groups {
            controls::card(ui, "", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                strong(ui, &g.name);
                if !g.about.is_empty() { controls::hint(ui, &g.about); }
                controls::hint(ui, &format!("It may {}. It reaches {}.{}", if g.says.is_empty() { "look and change, nothing more" } else { &g.says }, match (g.all, g.customers) { (Some(true), _) => "all customers".into(), (_, Some(1)) => "1 customer".to_string(), (_, Some(n)) => format!("{n} customers"), _ => "some customers".into() }, match g.people { Some(1) => " 1 person is in it.".to_string(), Some(n) => format!(" {n} people are in it."), None => String::new() }));
                if let Some(r) = g.reaches.as_ref().filter(|r| !r.is_empty() && g.all != Some(true)) { controls::hint(ui, &r.iter().map(|c| format!("{}{}", if c.name.is_empty() { "A customer without a name" } else { &c.name }, if c.all { "" } else { " (some locations)" })).collect::<Vec<_>>().join(", ")); }
                ui.horizontal_wrapped(|ui| {
                    if b.button(ui, Icon::Edit, "Change...", &g.name, "") {
                        let reaches = g.reaches.as_deref().unwrap_or(&[]);
                        let mut may = [false; 4];
                        for (i, m) in MAY.iter().enumerate() { may[i] = g.may.iter().any(|x| x == m.0) }
                        let was = Rights { name: g.name.clone(), about: g.about.clone(), may, all: g.all == Some(true), people: k.people.iter().filter(|p| p.groups.contains(&g.name)).map(|p| p.person.clone()).collect(), customers: reaches.iter().filter(|c| c.all).map(|c| c.customer.clone()).collect() };
                        // One he reaches and does not see in the list stays there to choose.
                        let mut all = all.clone();
                        for c in reaches { if !all.iter().any(|a| a.0 == c.customer) { all.push((c.customer.clone(), c.name.clone())) } }
                        act = edit(Form::Group { group: g.group.clone(), now: Box::new(was.clone()), was, people: people.clone(), customers: all, some: reaches.iter().any(|c| !c.all), find: String::new() });
                    }
                    if b.button(ui, Icon::Search, "Which locations", &g.name, "As OvrC works it out") { self.look(cx, Todo::Reach(g.group.clone()), "group_reach", json!({ "groups": [g.group] })) }
                    if b.button(ui, Icon::Delete, "Delete...", &g.name, "") { act = Some(ask(KEY, "group_delete", json!({ "group": g.group }))) }
                });
                if self.whose == g.group { self.answered(ui, "reach") }
            });
        }
        self.people.now = Some(k);
        act
    }

    fn reports_ui(&mut self, ui: &mut Ui, cx: &Cx) {
        help(ui, "What OvrC counted for your company in one month: paid plans, tickets, and what happened in each system.");
        let Some(mut of) = self.of.clone() else { return };
        let now = chrono::Datelike::year(&chrono::Local::now()) as i64;
        ui.horizontal_wrapped(|ui| {
            controls::choice(ui, "Plan", &mut of.0, &["Connect", "Assist", "Premium"].map(|p| (p.to_string(), p)), 120.0);
            controls::choice(ui, "Month", &mut of.1, &MONTHS.iter().enumerate().map(|(i, m)| (i as i64 + 1, *m)).collect::<Vec<_>>(), 130.0);
            let years: Vec<(i64, String)> = (0..6).map(|n| (now - n, (now - n).to_string())).collect();
            controls::choice(ui, "Year", &mut of.2, &years.iter().map(|y| (y.0, y.1.as_str())).collect::<Vec<_>>(), 90.0);
        });
        if self.of.as_ref() != Some(&of) { (self.of, self.reports) = (Some(of), Kept::default()); return }
        let Some(k) = &self.reports.now else { if waiting(ui, &self.reports, "Reading the report...") { self.reports.again() } return };
        if let Some(e) = &self.reports.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        controls::hint(ui, &k.says);
        for (t, r) in [("Plans", &k.plans), ("Tickets", &k.tickets)] { if !r.is_empty() { controls::card(ui, t, |ui| facts(ui, r)); } }
        if let Some(r) = k.age.as_ref().filter(|r| !r.is_empty()) { controls::card(ui, "When it was counted", |ui| facts(ui, r)); }
        for s in &k.systems {
            controls::card(ui, "", |ui| {
                strong(ui, if s.name.is_empty() { "A system without a name" } else { &s.name });
                facts(ui, &s.rows);
                if !s.system.is_empty() && controls::named(controls::button_with(ui, Icon::File, "Open its report", controls::Tone::Normal, !self.jobs.running(|t| matches!(t, Todo::File)), "One moment..."), &format!("Open the report of {}", s.name)).on_hover_text("OvrC makes a file, and the browser opens it").clicked() { self.jobs.start(Todo::File, cx.run("ovrc", "report_file", json!({ "system": s.system, "month": of.1, "year": of.2 }))) }
            });
        }
    }
}
/// The last month that is over: the one that runs is not counted yet.
fn last_month() -> (String, i64, i64) { use chrono::Datelike as _; let d = chrono::Local::now(); let (m, y) = (d.month() as i64, d.year() as i64); if m == 1 { ("Connect".into(), 12, y - 1) } else { ("Connect".into(), m - 1, y) } }
fn edit(f: Form) -> Option<Act> { Some(Act::Edit(Edit::Own(f))) }

#[derive(Clone, Copy)]
struct Bar<'a> { on: bool, wait: &'a str }
impl Bar<'_> {
    fn button(&self, ui: &mut Ui, icon: Icon, text: &str, of: &str, tip: &str) -> bool {
        let r = controls::button_with(ui, icon, text, controls::Tone::Normal, self.on, self.wait);
        let r = if of.is_empty() { r } else { controls::named(r, &format!("{} {of}{}", text.trim_end_matches("..."), if text.ends_with("...") { "..." } else { "" })) };
        if tip.is_empty() { r } else { r.on_hover_text(tip) }.clicked()
    }
    fn button_if(&self, ui: &mut Ui, icon: Icon, text: &str, can: bool, why: &str) -> bool { controls::button_with(ui, icon, text, controls::Tone::Normal, self.on && can, if self.on { why } else { self.wait }).clicked() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn group(id: &str, was: Rights, now: Rights) -> Form { Form::Group { group: id.into(), was, now: Box::new(now), people: vec![], customers: vec![], some: false, find: String::new() } }
    #[test]
    fn a_group_goes_out_with_what_is_different() {
        let was = Rights { name: "Lake".into(), people: vec!["a".into()], ..Default::default() };
        let now = Rights { may: [false, false, false, true], people: vec!["a".into(), "b".into()], ..was.clone() };
        assert_eq!(group("g", was.clone(), now).call(), ("group_change", json!({ "group": "g", "firmware": true, "people": ["a", "b"] })));
        assert_eq!(group("g", was.clone(), was).why_not().as_deref(), Some(SAME));
    }
    #[test]
    fn a_new_group_says_whom_it_reaches() {
        let new = |now: Rights| group("", Rights::default(), Rights { name: "New".into(), ..now }).why_not();
        assert!(new(Rights::default()).unwrap().contains("which customers"));
        assert!(new(Rights { all: true, ..Default::default() }).is_none() && new(Rights { may: [false, false, true, false], ..Default::default() }).is_none());
    }
    #[test]
    fn one_help_line_goes_out_alone() {
        let f = Form::Help { which: 2, was: Line::default(), now: Line { phone: " 555 0100 ".into(), ..Default::default() } };
        assert_eq!(f.call().1, json!({ "help2": { "phone": "555 0100", "ext": "", "email": "" } }));
    }
}
