//! What OvrC has about a customer and his locations: seeing it, changing it, adding a location, and deleting one that is empty. It is the page of a
//! customer, the part "Location Settings" of a location, and the window for each of the three forms. Every change is a question of the engine first
//! (`newjob_ask.rs`), and every delete wants the name typed.
use super::beside::{Beside, into_ovrc};
use super::fits::Open;
use super::newjob_ask::{Asking, Came, Named, Said, Went, how};
use super::newjob_form::{Form, Where, is_mail, put, two};
use super::shapes::{Customer, Kept, trouble};
use super::{Place, title};
use area::{AreaError, Cx, Jobs, json};
use egui::{RichText, Ui, vec2};
use kit::theme::{body_medium, small};
use kit::{Icon, colors, controls, dialog, scroll, sizes, states};
use serde::Deserialize;
use std::collections::HashMap;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(5 * 60);

/// One customer, as OvrC has him.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Person { first: String, last: String, business: String, display: String, pub email: String, phone: String }
const FIELDS: [(&str, &str); 6] = [("first", "First name"), ("last", "Last name"), ("business", "Company"), ("display", "Shown as"), ("phone", "Phone"), ("email", "Email")];
impl Person { fn fields(&self) -> [&String; 6] { [&self.first, &self.last, &self.business, &self.display, &self.phone, &self.email] } }
const THEIRS: &str = "It belongs to another dealer, who only lets you in. It is changed there";

/// A controller that was on its way to a location that was not there yet.
#[derive(Clone)]
pub struct Carry { pub device: String, pub from: Place }

#[derive(Clone)]
enum What { Customer(String), Location(String), New { customer: String, carry: Option<Carry> }, NoLocation { customer: String }, NoCustomer }
enum Todo { Who(String), Where(String), Project }
enum Form_ { /** The six fields. */ Customer { id: String, name: String, now: Option<[String; 6]> }, Location { place: Place, filled: bool, notify: Option<bool>, form: Form }, New { customer: Named, carry: Option<Carry>, form: Form } }

/// What the tab has to do.
pub enum Out { Stay, SignedOut(AreaError), /** Read the customers again. */ Changed, /** This one is new. The second: it goes on with the controller that was meant for it. */ Made(String, Option<Carry>), /** The location is gone: show its customer. */ Gone(String), /** The customer is gone. */ NoCustomer }
/// What was clicked on a page or in a menu.
#[derive(Clone, PartialEq, Debug)]
pub enum Go { /** Show this location. */ Open(String), Customer(String), Location(String), New(String), DeleteLocation(String), DeleteCustomer(String) }

#[derive(Default)]
pub struct Care { asking: Asking<What>, jobs: Jobs<Todo>, who: HashMap<String, Kept<Person>>, places: HashMap<String, Kept<Where>>, window: Option<Form_>, beside: Beside, /** Its name, with the customer's. */ pub house_name: String, /** The location of the controller that is connected: only there the open project has the address. */ pub house: String, /** What became of the last change, and of what: a customer or a location. */ said: Option<(String, Said)> }

impl Care {
    pub fn over(&mut self) -> Vec<String> { std::mem::take(&mut self.asking.over) }
    pub fn busy(&self) -> bool { self.asking.busy() }
    /// A window of this file is on screen, so another one waits.
    pub fn open(&self) -> bool { self.window.is_some() || self.asking.open() || self.beside.open() }
    pub fn signed_out(&mut self) { self.asking.forget(); self.beside.signed_out(); (self.jobs, self.who, self.places, self.window) = Default::default() }
    /// It may be another one now.
    pub fn again(&mut self) { self.who.values_mut().for_each(Kept::again); self.places.values_mut().for_each(Kept::again); self.beside.again() }
    /// His email, once it was read.
    pub fn want_who(&mut self, cx: &Cx, customer: &str) -> Option<&Person> {
        if customer.is_empty() { return None }
        let k = self.who.entry(customer.into()).or_default();
        if k.due(OLD).is_some() { self.jobs.start(Todo::Who(customer.into()), cx.run("ovrc", "customer_details", json!({ "customer": customer }))) }
        k.now.as_ref()
    }
    fn want_place(&mut self, cx: &Cx, location: &str) {
        if self.places.entry(location.into()).or_default().due(OLD).is_some() { self.jobs.start(Todo::Where(location.into()), cx.run("ovrc", "location_details", json!({ "location": location }))) }
    }

    /// Does OvrC tell him when something goes down in this location?
    pub fn tells(&mut self, cx: &Cx, location: &str) -> Option<bool> { self.want_place(cx, location); self.places.get(location)?.now.as_ref()?.place.notify }
    /// Do what was clicked. Showing a location is the tab's.
    pub fn go(&mut self, cx: &Cx, go: Go, customer: Option<&Customer>, place: Option<Place>) {
        self.said = None;
        match (go, customer, place) {
            (Go::Customer(id), Some(c), _) => { self.who.entry(id.clone()).or_default().again(); self.window = Some(Form_::Customer { id, name: c.name.clone(), now: None }) }
            (Go::Location(id), _, Some(place)) => { self.places.entry(id).or_default().again(); self.window = Some(Form_::Location { place, filled: false, notify: None, form: Form::default() }) }
            (Go::New(_), Some(c), _) => self.make(c, None),
            (Go::DeleteLocation(id), Some(c), _) => self.asking.want(cx, What::NoLocation { customer: c.id.clone() }, how("location_delete"), "location_delete", json!({ "location": id })),
            (Go::DeleteCustomer(id), ..) => self.asking.want(cx, What::NoCustomer, how("customer_delete"), "customer_delete", json!({ "customer": id })),
            _ => {}
        }
    }
    /// A location for a customer who is there.
    pub fn make(&mut self, c: &Customer, carry: Option<Carry>) {
        // "Home" is only a first idea, and he may have one already.
        let name = if c.locations.iter().any(|l| l.name.trim().eq_ignore_ascii_case("home")) { String::new() } else { "Home".into() };
        self.window = Some(Form_::New { customer: Named { id: c.id.clone(), name: c.name.clone() }, carry, form: Form::called(name) });
    }

    // ------------------------------------------------------------ the pages

    fn said_about(&self, ui: &mut Ui, ids: &[&str]) { if let Some((_, s)) = self.said.iter().find(|s| ids.contains(&s.0.as_str())) { s.ui(ui) } }
    /// The page of a customer: his locations, and what OvrC has about him.
    pub fn customer_page(&mut self, ui: &mut Ui, cx: &mut Cx, c: &Customer) -> Option<Go> {
        self.want_who(cx, &c.id);
        let mut go = None;
        scroll(ui, "ovrc customer", |ui| controls::padded(ui, |ui| {
            self.said_about(ui, &[&c.id]);
            controls::heading(ui, &if c.locations.is_empty() { format!("{} has no location", c.name) } else { format!("Choose a location of {}", c.name) });
            for l in &c.locations { if row(ui, &l.name, &l.address, l.offline) { go = Some(Go::Open(l.id.clone())) } }
            if new_button(ui, c) { go = Some(Go::New(c.id.clone())) }
            ui.add_space(8.0);
            if let Some(g) = self.customer_card(ui, cx, c, 0) { go = Some(g) }
        }));
        go
    }
    /// The part "Location Settings".
    pub fn settings_page(&mut self, ui: &mut Ui, cx: &mut Cx, p: &Place, c: &Customer, devices: Option<usize>) -> Option<Go> {
        self.want_who(cx, &c.id);
        self.want_place(cx, &p.id);
        let mut go = None;
        scroll(ui, "ovrc settings", |ui| controls::padded(ui, |ui| {
            self.said_about(ui, &[&p.id, &c.id]);
            let theirs = c.shared;
            self.beside.want(cx, if self.house == p.id { &p.id } else { "" });
            if let Some(t) = self.beside.location_card(ui, &p.id, theirs) { self.take(cx, t, &p.id, &c.id) }
            controls::card(ui, "The location", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                fact(ui, "Name", &p.name);
                match self.places.get(&p.id) {
                    Some(Kept { now: Some(w), .. }) => {
                        fact(ui, "Address", some(&w.line(), "None"));
                        fact(ui, "Place on the map", some(&w.map(), "None"));
                        if !w.place.timezone.is_empty() { fact(ui, "Time zone", &w.zone()) }
                        if let Some(b) = w.place.commercial { fact(ui, "It is a", if b { "Business" } else { "Home" }) }
                        if let Some(n) = w.place.notify { fact(ui, "Notifications", if n { "OvrC tells you when something goes down here" } else { "OvrC does not tell you when something goes down here" }) }
                        if !w.missing.is_empty() { states::note(ui, Icon::Info, &format!("Before a controller can be registered here, this is missing: {}.", w.lacks())) }
                    }
                    k => { fact(ui, "Address", &p.address); if k.and_then(|k| k.error.as_ref()).is_some_and(|e| failed(ui, e)) { self.places.entry(p.id.clone()).or_default().again() } }
                }
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    if named(controls::button_with(ui, Icon::Edit, "Change...", controls::Tone::Normal, !theirs, THEIRS), "Change... the location").on_hover_text("Name, address, time zone, notifications").clicked() { go = Some(Go::Location(p.id.clone())) }
                    let why = match devices { Some(0) => String::new(), Some(1) => "There is still 1 device in it. Take it out first".into(), Some(n) => format!("There are still {n} devices in it. Take them out first"), None => "Reading the devices...".into() };
                    if named(controls::button_with(ui, Icon::Delete, "Delete...", controls::Tone::Normal, !theirs && why.is_empty(), if theirs { THEIRS } else { &why }), "Delete... the location").on_hover_text("Only when nothing is in it. It asks first").clicked() { go = Some(Go::DeleteLocation(p.id.clone())) }
                    if !theirs && devices.is_some() && !why.is_empty() { controls::hint(ui, &format!("Delete: {}{}.", why[..1].to_lowercase(), &why[1..])); }
                });
            });
            ui.add_space(8.0);
            if let Some(g) = self.customer_card(ui, cx, c, devices.unwrap_or(1)) { go = Some(g) }
            ui.add_space(4.0);
            if new_button(ui, c) { go = Some(Go::New(c.id.clone())) }
        }));
        go
    }
    /// `devices`: what still is in his only location. He goes together with it.
    fn customer_card(&mut self, ui: &mut Ui, cx: &Cx, c: &Customer, devices: usize) -> Option<Go> {
        let (mut go, mut take) = (None, None);
        if c.locations.iter().any(|l| l.id == self.house) { let house = self.house.clone(); self.beside.want(cx, &house) }
        controls::card(ui, "The customer", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            fact(ui, "Shown as", &c.name);
            let theirs = c.shared;
            match self.who.get(&c.id) {
                Some(Kept { now: Some(w), .. }) => {
                    let name = format!("{} {}", w.first, w.last);
                    if !name.trim().is_empty() && name.trim() != c.name { fact(ui, "Name", name.trim()) }
                    if !w.business.is_empty() { fact(ui, "Company", &w.business) }
                    fact(ui, "Phone", some(&w.phone, "None"));
                    fact(ui, "Email", some(&w.email, "None"));
                }
                k => if k.and_then(|k| k.error.as_ref()).is_some_and(|e| failed(ui, e)) { self.who.entry(c.id.clone()).or_default().again() } else if k.is_none_or(|k| k.error.is_none()) { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading his phone and email..."); }); },
            }
            if theirs { states::note(ui, Icon::Info, "This customer belongs to another dealer, who only lets you in.") }
            take = self.beside.owner_part(ui, &c.id, theirs);
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if named(controls::button_with(ui, Icon::Edit, "Change...", controls::Tone::Normal, !theirs, THEIRS), "Change... the customer").on_hover_text("Name, company, phone, email").clicked() { go = Some(Go::Customer(c.id.clone())) }
                let (one, empty) = (c.locations.len() < 2, c.locations.is_empty() || c.locations.len() == 1 && devices == 0);
                if named(controls::button_with(ui, Icon::Delete, "Delete...", controls::Tone::Normal, !theirs && empty, if theirs { THEIRS } else if one { "First his location has to be empty" } else { HOLDS }), "Delete... the customer").on_hover_text("Only when nothing is left in his location. It asks first").clicked() { go = Some(Go::DeleteCustomer(c.id.clone())) }
                if !theirs && !one { controls::hint(ui, "Delete: first his other locations have to be gone."); }
            });
        });
        if let Some(t) = take { let house = self.house.clone(); self.take(cx, t, &house, &c.id) }
        go
    }
    /// "Use this one", in either direction.
    fn take(&mut self, cx: &Cx, t: super::beside::Take, location: &str, customer: &str) {
        self.said = None;
        if t.project { return self.beside.put(t.fact) }
        let Some((op, mut a)) = into_ovrc(&t.fact) else { return };
        if op == "customer_change" { a["customer"] = json!(customer); self.asking.want(cx, What::Customer(customer.into()), how(op), op, a) } else { a["location"] = json!(location); self.asking.want(cx, What::Location(location.into()), how(op), op, a) }
    }

    // ------------------------------------------------------------ answers and windows

    /// Call it in every frame.
    pub fn ui(&mut self, cx: &mut Cx) -> Out {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Out::SignedOut(e.clone()) }
            match todo {
                Todo::Who(c) => self.who.entry(c).or_default().take(r),
                Todo::Where(l) => self.places.entry(l).or_default().take(r),
                Todo::Project => match (r, &mut self.window) {
                    (Ok(v), Some(Form_::New { form, .. } | Form_::Location { form, .. })) => if !form.from_project(&v, false) { cx.ok("The open project has no address in it that is of use here") },
                    (Err(e), _) => cx.error(&e),
                    _ => {}
                },
            }
        }
        self.beside.ui(cx);
        match self.asking.ui(cx) {
            None => {}
            Some(Came::SignedOut(e)) => return Out::SignedOut(e),
            // Back to the form, as it was.
            Some(Came::No(_)) => return Out::Stay,
            Some(Came::Failed(w, e)) => return self.came(cx, w, Said::failed(&e), Went::default()),
            Some(Came::Done(w, x)) => { let s = Said::went(&x); return self.came(cx, w, s, x) }
        }
        if !self.asking.busy() || !self.asking.open() { self.window(cx) }
        Out::Stay
    }
    fn came(&mut self, cx: &Cx, w: What, s: Said, x: Went) -> Out {
        self.again();
        let good = s.good;
        if good { self.window = None }
        // The open project stands for the same house: it is asked about, instead of silently saying something else from now on.
        if good && matches!(&w, What::Location(id) if *id == self.house) && cx.ops.is_connected() { self.beside.changed() }
        match w {
            What::Customer(id) | What::Location(id) => self.said = Some((id, s)),
            What::New { carry, customer } => { self.said = Some((customer, s)); if good && !x.location.id.is_empty() { return Out::Made(x.location.id, carry) } }
            // It was his only one: OvrC takes the customer away with it.
            What::NoLocation { .. } if good && !x.customer.id.is_empty() => { cx.ok(s.text); return Out::NoCustomer }
            What::NoLocation { customer } => { self.said = Some((customer.clone(), s)); if good { return Out::Gone(customer) } }
            What::NoCustomer => { if good { cx.ok(s.text); return Out::NoCustomer } kit::toast::warn(cx.ctx, s.text) }
        }
        Out::Changed
    }
    fn window(&mut self, cx: &mut Cx) {
        let Some(mut f) = self.window.take() else { return };
        let (busy, reading) = (self.asking.busy(), self.jobs.running(|t| matches!(t, Todo::Project)));
        // Another location than the one of the open project: its button says so.
        let about = if let Form_::Location { place, .. } = &f { place.id.as_str() } else { "" };
        let project = Open::of(cx, if about != self.house { self.house_name.clone() } else { String::new() });
        let (mut go, mut close, mut read, mut again) = (false, false, false, false);
        let yes = if matches!(f, Form_::New { .. }) { "Make the location..." } else { "Save..." };
        if let Form_::Location { form, .. } | Form_::New { form, .. } = &mut f { form.work(cx) }
        // What it needs to begin with.
        match &mut f {
            Form_::Customer { id, now, .. } => { let id = id.clone(); if let Some(w) = self.want_who(cx, &id) && now.is_none() { *now = Some(w.fields().map(String::clone)) } }
            Form_::Location { place, filled, notify, form } => { self.want_place(cx, &place.id); if let Some(w) = self.places.get(&place.id).and_then(|k| k.now.as_ref()) && !*filled { form.fill(w); (form.name, form.office, *notify, *filled) = (some(&w.place.name, &place.name).into(), w.place.commercial == Some(true), w.place.notify, true) } }
            Form_::New { .. } => {}
        }
        let (name, key) = match &f { Form_::Customer { id, .. } => ("Change the customer", id.clone()), Form_::Location { place, .. } => ("Change the location", place.id.clone()), Form_::New { customer, .. } => ("New location", customer.id.clone()) };
        let error = match &f { Form_::Customer { id, .. } => self.who.get(id).and_then(|k| k.error.clone()), Form_::Location { place, .. } => self.places.get(&place.id).and_then(|k| k.error.clone()), _ => None };
        let ready = match &f { Form_::Customer { now, .. } => now.is_some(), Form_::Location { filled, .. } => *filled, _ => true };
        let why = missing(&f);
        let house = self.house.clone();
        let w = (cx.ctx.content_rect().width() - 48.0).min(crate::room::scaled(620.0));
        let stay = dialog::show(cx.ctx, name, w, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if let Some((_, s)) = self.said.iter().find(|s| s.0 == key && !s.1.good) { s.ui(ui) }
            if !ready {
                match &error { Some(e) => again = failed(ui, e), None => { ui.horizontal(|ui| { states::busy(ui); ui.label("Reading what OvrC has now..."); }); } }
                return;
            }
            match &mut f {
                Form_::Customer { name, now: Some(v), .. } => {
                    controls::hint(ui, name);
                    let [first, last, business, display, phone, email] = v;
                    two(ui, |ui, w| { put(ui, w, "First name", first, "", true); put(ui, w, "Last name", last, "", false) });
                    two(ui, |ui, w| { put(ui, w, "Company, if there is one", business, "", false); put(ui, w, "Shown as", display, "", false) });
                    two(ui, |ui, w| { put(ui, w, "Phone", phone, "", false); put(ui, w, "Email", email, "", false) });
                }
                Form_::Customer { .. } => {}
                Form_::Location { place, form, notify, .. } => {
                    controls::hint(ui, &title(place));
                    form.name_ui(ui);
                    if let Some(w) = self.places.get(&place.id).and_then(|k| k.now.as_ref()) {
                        read = form.address_ui(ui, w, &if place.id == house { project.clone() } else { Open::default() }, reading);
                        if !w.bare() && !form.land && controls::link(ui, &format!("Time zone: {}. Change...", some(&w.zone(), "none"))).clicked() { form.land = true }
                    }
                    if let Some(n) = notify { ui.add_space(4.0); controls::switch(ui, n, "Tell me when something goes down here"); ui.add(egui::Label::new(RichText::new("This is only for you. Who else in your company is told, you choose on OvrC's own page.").font(small()).color(colors().muted)).wrap()); }
                }
                Form_::New { customer, form, carry } => {
                    controls::hint(ui, &format!("For {}", customer.name));
                    if carry.is_some() { states::note(ui, Icon::Info, "Make the right house first. After that the controller goes on its way there.") }
                    read = form.location_ui(ui, &project, reading);
                }
            }
        }, |ui| {
            go = controls::button_with(ui, Icon::None, yes, controls::Tone::Primary, ready && !busy && why.is_none(), if busy { "One moment..." } else if !ready { "Reading..." } else { why.as_deref().unwrap_or("") }).clicked();
            close = controls::button(ui, Icon::None, "Cancel").clicked();
            if busy { states::busy(ui) } else if ready && let Some(t) = &why { crate::room::help(ui, t); }
        });
        if again { self.again() }
        if read { self.jobs.start(Todo::Project, cx.run("system", "project", json!({}))) }
        if go { self.send(cx, &f) }
        if stay && !close || busy { self.window = Some(f) }
    }
    fn send(&mut self, cx: &Cx, f: &Form_) {
        self.said = None;
        match f {
            Form_::Customer { id, now: Some(v), .. } => {
                let Some(w) = self.who.get(id).and_then(|k| k.now.as_ref()) else { return };
                let mut a = json!({ "customer": id });
                for (i, (k, _)) in FIELDS.iter().enumerate() { if v[i].trim() != w.fields()[i].trim() { a[*k] = json!(v[i].trim()) } }
                // As on OvrC's page: what he is shown as follows his name, until somebody wrote something else there.
                if a.as_object().is_some_and(|m| m.len() == 1) { self.window = None; return self.said = Some((id.clone(), Said { good: true, text: "Nothing was changed.".into(), code: String::new() })) }
                self.asking.want(cx, What::Customer(id.clone()), how("customer_change"), "customer_change", a);
            }
            Form_::Customer { .. } => {}
            Form_::Location { place, form, notify, .. } => {
                let Some(w) = self.places.get(&place.id).and_then(|k| k.now.as_ref()) else { return };
                let mut a = form.change(&place.id, w);
                a["place"]["name"] = json!(form.name.trim());
                if w.place.commercial.is_some() || form.office { a["place"]["commercial"] = json!(form.office) }
                if let (Some(n), Some(was)) = (notify, w.place.notify) && *n != was { a["place"]["notify"] = json!(n) }
                self.asking.want(cx, What::Location(place.id.clone()), how("location_change"), "location_change", a);
            }
            Form_::New { customer, form, carry } => {
                let (op, a) = form.call_for(customer);
                self.asking.want(cx, What::New { customer: customer.id.clone(), carry: carry.clone() }, how(op), op, a);
            }
        }
    }
}
/// Why it cannot go out yet.
fn missing(f: &Form_) -> Option<String> {
    match f {
        Form_::Customer { now: Some(v), .. } => if v[0].trim().is_empty() || v[1].trim().is_empty() { Some("He needs a first and a last name".into()) } else if !v[5].trim().is_empty() && !is_mail(&v[5]) { Some("The email is not an email address".into()) } else { None },
        Form_::Customer { .. } => None,
        Form_::Location { form, .. } => if form.name.trim().is_empty() { Some("The location needs a name".into()) } else if !form.address_good() { Some("The place on the map is two numbers with a comma, like 41.88, -87.63".into()) } else { None },
        Form_::New { form, .. } => form.missing_place().first().map(|t| t.trim_end_matches('.').to_string()),
    }
}
const HOLDS: &str = "First his other locations have to be gone";
/// The menu on a row of the list: of a customer, of a location, or of both when he has only one.
pub fn menu(ui: &mut Ui, c: &Customer, location: Option<&str>) -> Option<Go> {
    let mut go = None;
    let theirs = if c.shared { THEIRS } else { "" };
    let mut item = |ui: &mut Ui, icon, text: &str, why: &str, g: Go| if kit::menu::item_with(ui, icon, text, "", None, why).clicked() { go = Some(g) };
    if let Some(l) = location { item(ui, Icon::Edit, "Change the location...", theirs, Go::Location(l.into())) }
    item(ui, Icon::Edit, "Change the customer...", theirs, Go::Customer(c.id.clone()));
    item(ui, Icon::Add, "New location...", theirs, Go::New(c.id.clone()));
    kit::menu::separator(ui);
    if let Some(l) = location { item(ui, Icon::Delete, "Delete the location...", theirs, Go::DeleteLocation(l.into())) }
    item(ui, Icon::Delete, "Delete the customer...", if c.shared { THEIRS } else if c.locations.len() < 2 { "" } else { HOLDS }, Go::DeleteCustomer(c.id.clone()));
    go
}
fn new_button(ui: &mut Ui, c: &Customer) -> bool { controls::button_with(ui, Icon::Add, "New location...", controls::Tone::Normal, !c.shared, THEIRS).on_hover_text(format!("One more house or office for {}", c.name)).clicked() }
fn named(r: egui::Response, name: &str) -> egui::Response { controls::named(r, name) }
fn some<'a>(t: &'a str, or: &'a str) -> &'a str { if t.trim().is_empty() { or } else { t } }
fn fact(ui: &mut Ui, name: &str, v: &str) { if !v.is_empty() { controls::row(ui, name, |ui| controls::value(ui, v)); } }
/// True: try again.
fn failed(ui: &mut Ui, e: &AreaError) -> bool { let (t, x) = trouble(e); states::note(ui, Icon::Warning, &format!("{t}. {x}")); controls::button(ui, Icon::Refresh, "Try again").clicked() }
/// One location to choose.
fn row(ui: &mut Ui, name: &str, address: &str, offline: i64) -> bool {
    let c = colors();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), sizes().control + 14.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open {name}")));
    ui.painter().rect(r, egui::CornerRadius::same(6), if resp.hovered() { c.hover } else { c.raised }, egui::Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("place", name, address)).max_rect(r.shrink2(vec2(10.0, 4.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    Icon::Building.show(&mut u);
    u.add(egui::Label::new(RichText::new(name).font(body_medium()).color(c.strong)).selectable(false));
    if offline > 0 { controls::badge(&mut u, &format!("{offline} without an answer"), c.warn); }
    u.add(egui::Label::new(RichText::new(address).font(small()).color(c.muted)).truncate().selectable(false));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
