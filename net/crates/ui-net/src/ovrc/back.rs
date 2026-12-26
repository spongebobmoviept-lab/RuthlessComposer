//! The road back, on the card of a controller: unregister it, move it to another account or another location, take it out of a location it was put
//! in by mistake. Each is a question of the engine first (`newjob_ask.rs`), and each wants the name typed.
//! Clearing a project is not here, on purpose.
use super::newjob_ask::{Asking, Came, Said, how};
use super::care::Carry;
use super::shapes::{Accounts, Controller, Customers, Kept, Row};
use super::{Place, newjob, register, title};
use area::{AreaError, Cx, Jobs, Value, json};
use egui::Ui;
use kit::{Icon, controls, dialog, states};
use std::time::Duration;

const ACCOUNTS: Duration = Duration::from_secs(600);

#[derive(Clone, PartialEq)]
enum What { Unregister, Account, Place(String), Out, /** An AI asked for it: the op. */ Asked }
#[derive(Clone)]
struct About { device: String, place: Place, what: What }
enum Todo { Accounts, Code }
/// The window in which the other account or the other location is chosen.
struct Choose { account: bool, device: String, name: String, place: Place, /** It is the connected one. */ here: bool, find: String, /** A location that was made just now for it. */ fresh: Option<String>, picked: Option<String>, code: Option<String>, code_error: Option<String> }

/// What the page has to do.
pub enum Out { Stay, SignedOut(AreaError), /** What stands about the controllers is old now. */ Changed, /** It was sent: look whether it is registered. */ Watch(String, Place), /** The right location is not there yet: make it, and come back with it. */ NewPlace(Carry) }

#[derive(Default)]
pub struct Back { asking: Asking<About>, saving: super::saving::Saving, jobs: Jobs<Todo>, accounts: Kept<Accounts>, choose: Option<Choose>, /** Location, controller, what became of the last change, and where it went. */ said: Vec<(String, String, Said, Option<String>)>, /** Devices that are no controllers: they are called so. */ things: Vec<String>, /** An open invitation stands in the way of unregistering this one. */ blocked: Option<String> }

impl Back {
    /// The numbers of the questions that were answered here. Each is given once.
    pub fn over(&mut self) -> Vec<String> { std::mem::take(&mut self.asking.over) }
    pub fn busy(&self) -> bool { self.asking.busy() }
    pub fn signed_out(&mut self) { self.asking.forget(); self.jobs = Jobs::default(); self.accounts = Kept::default(); self.choose = None }
    /// An AI asked for something: show its question, so that a person can answer.
    pub fn asked(&mut self, q: &Value) {
        let t = |k: &str| q[k].as_str().unwrap_or("").to_string();
        self.asking.show(About { device: t("device"), place: Place { id: t("location"), ..Default::default() }, what: What::Asked }, how(&t("op")), q);
    }
    fn start(&mut self, cx: &Cx, device: &str, place: &Place, here: bool, what: What) {
        let (op, mut a) = match &what {
            What::Unregister => ("unregister", json!({ "device": device, "location": place.id })),
            What::Account => ("account_move", json!({ "device": device, "location": place.id })),
            What::Place(to) => ("device_move", json!({ "device": device, "location": to })),
            What::Out | What::Asked => ("device_move", json!({ "device": device })),
        };
        if what == What::Account && let Some(c) = &self.choose { a["account"] = json!(c.picked) }
        let mut h = how(op);
        match &what {
            What::Place(_) => (h.title, h.yes) = ("Move to another location?", "Move it"),
            What::Out => { (h.title, h.yes) = ("Take it out of this location?", "Take it out"); h.more = vec!["It goes back to your own inventory in OvrC. From there it can be put into another location.".into()]; if !self.things.iter().any(|t| t == device) { h.more[0] += " The project on it is not touched." } }
            _ => {}
        }
        // Only a controller that is connected can be backed up.
        h.backup = here && matches!(what, What::Unregister | What::Account);
        self.said.retain(|s| s.1 != device);
        self.asking.want(cx, About { device: device.into(), place: place.clone(), what }, h, op, a);
    }

    /// The end of a card: what became of the last change, and the ways back. A step: open the new job there.
    pub fn card(&mut self, ui: &mut Ui, cx: &mut Cx, c: &Controller, p: &Place, hand: Option<&newjob::HandOff>) -> Option<newjob::Step> {
        let mut go = None;
        let mut blocked = None;
        for (_, _, s, _) in self.said.iter().filter(|s| s.0 == p.id && s.1 == c.id) {
            s.ui(ui);
            if s.code == "invited" && controls::button(ui, Icon::Email, "Look at the invitation...").clicked() { go = Some(newjob::Step::HandOver); blocked = Some(c.id.clone()) }
            if s.code == "needs_address" && controls::button(ui, Icon::Edit, "Complete the address...").clicked() { go = Some(newjob::Step::Customer) }
            if s.code == "needs_backup" {
                self.saving.work(cx);
                if self.saving.line(ui) { super::saving::page(cx) }
                if self.saving.done() { controls::hint(ui, "Now do it once more: press the button below again."); }
                if self.saving.button(ui, "Make a backup") { self.saving.start(cx) }
            }
        }
        if blocked.is_some() { self.blocked = blocked }
        let told = self.said.iter().any(|s| s.0 == p.id && s.1 == c.id && s.2.code == "invited");
        let status = hand.filter(|_| c.role != "secondary").map_or("", |h| h.status.as_str());
        match status {
            "PENDING" if !told => states::note(ui, Icon::Email, &format!("The owner is invited{} and has not answered yet.", hand.map(|h| h.email.as_str()).filter(|e| !e.is_empty()).map_or(String::new(), |e| format!(" at {e}")))),
            "EXPIRED" if !told => states::note(ui, Icon::Warning, "The invitation of the owner ran out before he answered."),
            "COMPLETE" => states::note(ui, Icon::Account, "The owner has this account."),
            _ => {}
        }
        if newjob::elsewhere(c) {
            states::note(ui, Icon::Warning, newjob::ELSEWHERE);
            return go;
        }
        let busy = self.busy();
        let button = |ui: &mut Ui, icon, t: &str, tip: &str, on: bool, why: &str| controls::button_with(ui, icon, t, controls::Tone::Normal, on && !busy, if busy { "One moment..." } else { why }).on_hover_text(tip).clicked();
        let second = c.role == "secondary";
        ui.horizontal_wrapped(|ui| {
            if c.registered.yes() && !second {
                if button(ui, Icon::Undo, "Unregister...", "Takes the controller off its Control4 account. It asks first.", true, "") { self.start(cx, &c.id, p, c.this_one, What::Unregister) }
                if button(ui, Icon::Account, "Move to another account...", "For a controller that was registered to the wrong account", true, "") { self.open(true, c, p) }
                match status {
                    "COMPLETE" => {}
                    "PENDING" | "EXPIRED" => if !told && button(ui, Icon::Email, "Look at the invitation...", "How far it is, and withdrawing it", true, "") { go = Some(newjob::Step::HandOver) },
                    _ => if button(ui, Icon::Email, "Hand over to the owner...", "The invitation with which the owner takes over his account", true, "") { go = Some(newjob::Step::HandOver) },
                }
            }
            let (free, why) = if c.registered.yes() { (false, "Unregister it first. Then it can go to another location") } else if c.registered.no() || second { (true, "") } else { (false, "OvrC does not say whether it is registered") };
            if button(ui, Icon::Building, "Move to another location...", "For a controller that is in the wrong house in OvrC", free, why) { self.open(false, c, p) }
            if button(ui, Icon::Remove, "Take it out of this location...", "For a controller that was put in here by mistake", free, why) { self.start(cx, &c.id, p, c.this_one, What::Out) }
        });
        if c.registered.yes() && !second { controls::hint(ui, "To move it to another location, or to take it out of this one, unregister it first."); }
        go
    }
    /// The controller that shall be unregistered once the invitation is withdrawn. Told once.
    pub fn blocked(&mut self) -> Option<String> { self.blocked.take() }
    /// The invitation is withdrawn: on with what it stood in the way of.
    pub fn unregister(&mut self, cx: &Cx, device: &str, place: &Place, here: bool) { self.start(cx, device, place, here, What::Unregister) }
    /// What became of a controller that is not in this location any more. The id of a location: go there.
    pub fn gone(&self, ui: &mut Ui, p: &Place, here: &[Controller]) -> Option<String> {
        let mut go = None;
        for (_, _, s, to) in self.said.iter().filter(|s| s.0 == p.id && !here.iter().any(|c| c.id == s.1)) { controls::padded(ui, |ui| {
            s.ui(ui);
            if let Some(l) = to && controls::button(ui, Icon::Right, "Show it there").clicked() { go = Some(l.clone()) }
        }) }
        go
    }
    fn open(&mut self, account: bool, c: &Controller, p: &Place) { self.choose = Some(Choose { account, device: c.id.clone(), name: c.label().into(), place: p.clone(), here: c.this_one, find: String::new(), fresh: None, picked: None, code: None, code_error: None }) }
    /// The same for a device that is no controller: another location, or his inventory.
    pub fn device_part(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Row, p: &Place, on: bool, why: &str) {
        for (_, _, s, _) in self.said.iter().filter(|s| s.1 == d.id) { s.ui(ui) }
        let on = on && !self.busy();
        ui.horizontal_wrapped(|ui| {
            let to = controls::button_with(ui, Icon::Building, "Move to another location...", controls::Tone::Normal, on, why).on_hover_text("For a device that is in the wrong house in OvrC").clicked();
            let out = controls::button_with(ui, Icon::Remove, "Take it out of this location...", controls::Tone::Normal, on, why).on_hover_text("It goes back to your own inventory in OvrC").clicked();
            if (to || out) && !self.things.contains(&d.id) { self.things.push(d.id.clone()) }
            if to { self.choose = Some(Choose { account: false, device: d.id.clone(), name: d.label().into(), place: p.clone(), here: false, find: String::new(), fresh: None, picked: None, code: None, code_error: None }) }
            if out { self.start(cx, &d.id, p, false, What::Out) }
        });
    }
    /// The location for it is made: the window again, with that one chosen.
    pub fn go_on(&mut self, c: Carry, to: String) { if let Some(x) = self.choose.as_mut().filter(|x| x.device == c.device) { (x.picked, x.fresh) = (Some(to.clone()), Some(to)); x.find.clear() } }

    /// Call it in every frame: the windows and the answers.
    pub fn ui(&mut self, cx: &mut Cx, all: Option<&Customers>) -> Out {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && e.code == "not_signed_in" { return Out::SignedOut(e.clone()) }
            match (todo, r) {
                (Todo::Accounts, r) => self.accounts.take(r),
                (Todo::Code, Ok(_)) => { if let Some(c) = &mut self.choose { (c.code, c.code_error) = (None, None) } self.accounts = Kept::default() }
                (Todo::Code, Err(e)) => if let Some(c) = &mut self.choose { c.code_error = Some(e.message) },
            }
        }
        match self.asking.ui(cx) {
            None => {}
            Some(Came::SignedOut(e)) => return Out::SignedOut(e),
            // Back to where it was chosen.
            Some(Came::No(_)) => return Out::Stay,
            Some(Came::Failed(a, e)) => {
                self.choose = None;
                // It may have happened all the same: only looking helps.
                if a.what == What::Account && matches!(e.code.as_str(), "timeout" | "no_clear_answer") { return Out::Watch(a.device, a.place) }
                self.say(cx, a, Said::failed(&e), None);
                return Out::Changed;
            }
            Some(Came::Done(a, w)) => {
                self.choose = None;
                if a.what == What::Account && w.done.is_none() { return Out::Watch(a.device, a.place) }
                let mut s = Said::went(&w);
                let word = if self.things.contains(&a.device) { "device" } else { "controller" };
                let to = match &a.what { What::Place(l) if s.good => Some(l.clone()), _ => None };
                // It names the place: "there" says nothing on a page where the controller is not any more.
                if let Some(l) = &to && let Some(t) = all.and_then(|a| a.customers.iter().find_map(|c| c.locations.iter().find(|x| x.id == *l).map(|x| title(&Place { customer: c.name.clone(), name: x.name.clone(), ..Default::default() })))) { s.text = format!("Done. The {word} is in {t} now.") }
                if a.what == What::Out && s.good { s.text = format!("Done. The {word} is in your inventory now.") }
                self.say(cx, a, s, to);
                return Out::Changed;
            }
        }
        if !self.asking.busy() && let Some(c) = self.window(cx, all) { return Out::NewPlace(c) }
        Out::Stay
    }
    /// Something was changed in the window of the job: what stood in the way here (an open invitation, half an address) may be gone.
    pub fn settled(&mut self) { self.said.retain(|s| !matches!(s.2.code.as_str(), "invited" | "needs_address")) }
    fn say(&mut self, cx: &Cx, a: About, s: Said, to: Option<String>) {
        // An AI's question was about something that may not be on screen.
        if a.what == What::Asked { if s.good { cx.ok(s.text) } else { kit::toast::info(cx.ctx, s.text) } return }
        self.said.retain(|x| x.1 != a.device);
        // It is not on the page any more, and its card neither.
        if s.good && self.things.contains(&a.device) { return cx.ok(s.text) }
        self.said.push((a.place.id, a.device, s, to));
    }
    fn window(&mut self, cx: &mut Cx, all: Option<&Customers>) -> Option<Carry> {
        let mut c = self.choose.take()?;
        if c.account && self.accounts.due(ACCOUNTS).is_some() { self.jobs.start(Todo::Accounts, cx.run("ovrc", "accounts", json!({ "location": c.place.id }))) }
        let (mut go, mut close, mut again, mut save, mut make) = (false, false, false, false, false);
        let (account, coding) = (c.account, c.account && self.accounts.now.as_ref().is_some_and(|a| !a.dealer_code));
        let picked = std::cell::Cell::new(c.picked.is_some());
        let stay = dialog::show(cx.ctx, if account { "Move to another account" } else { "Move to another location" }, 540.0, |ui| {
            let c = &mut c;
            para(ui, &format!("{}, now in {}.", c.name, title(&c.place)));
            if coding { save = register::dealer_code(ui, c.code.get_or_insert_default(), c.code_error.as_deref(), self.jobs.running(|t| matches!(t, Todo::Code))); return }
            if c.account {
                para(ui, "To which Control4 account does this controller belong?");
                if let Some(id) = register::accounts(ui, &self.accounts, &mut c.find, c.picked.as_deref(), &mut again) { c.picked = Some(id); picked.set(true) }
                states::note(ui, Icon::Info, "It is unregistered from the account it has now, and at once registered to the one you choose. The next question says what that means.");
                return;
            }
            para(ui, "Which location is the right one?");
            let w = ui.available_width();
            crate::room::search(ui, &mut c.find, "The right customer, location or street", w);
            let words: Vec<String> = c.find.to_lowercase().split_whitespace().map(str::to_string).collect();
            let mut hits: Vec<Place> = all.iter().flat_map(|a| &a.customers).flat_map(|k| k.locations.iter().map(|l| Place { customer: k.name.clone(), id: l.id.clone(), name: l.name.clone(), address: l.address.clone() })).filter(|l| l.id != c.place.id && { let t = format!("{} {} {}", l.customer, l.name, l.address).to_lowercase(); words.iter().all(|w| t.contains(w)) }).collect();
            // Those of the same customer first: mostly it is his other house.
            hits.sort_by(|a, b| (a.customer != c.place.customer).cmp(&(b.customer != c.place.customer)).then_with(|| kit::table::natural(&title(a), &title(b))));
            egui::ScrollArea::vertical().id_salt("places").max_height(crate::room::scaled(170.0)).auto_shrink([false, true]).show(ui, |ui| for l in &hits {
                ui.horizontal(|ui| { if ui.add(egui::RadioButton::new(c.picked.as_ref() == Some(&l.id), title(l))).clicked() { c.picked = Some(l.id.clone()); picked.set(true) } if ui.available_width() > 120.0 { controls::hint(ui, &l.address); } });
            });
            if hits.is_empty() { controls::hint(ui, "No other location with these words."); }
            // The list is read once more after a location was made. Until then it says so.
            if let Some(f) = &c.fresh && !all.is_some_and(|a| a.customers.iter().any(|k| k.locations.iter().any(|l| l.id == *f))) { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "The new location is made and chosen. Reading the list..."); }); }
            ui.add_space(4.0);
            make = controls::button(ui, Icon::Add, &format!("{}'s other house is not here yet: make it...", c.place.customer)).on_hover_text("Makes one more location for this customer. Then the controller goes there").clicked();
        }, |ui| {
            if !coding { go = controls::button_with(ui, Icon::None, "Go on...", controls::Tone::Primary, picked.get(), if account { "Choose the account first" } else { "Choose the location first" }).clicked() }
            close = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if again { self.accounts.again() }
        if save && let Some(code) = &mut c.code { let t = std::mem::take(code); c.code_error = None; self.jobs.start(Todo::Code, cx.run("ovrc", "dealer_code", json!({ "code_secret": t.trim() }))) }
        if close || !stay { return None }
        let (device, place, to, account, here) = (c.device.clone(), c.place.clone(), c.picked.clone(), c.account, c.here);
        self.choose = Some(c);
        if go && let Some(to) = to { self.start(cx, &device, &place, here, if account { What::Account } else { What::Place(to) }) }
        make.then(|| Carry { device, from: place })
    }
}
fn para(ui: &mut Ui, t: &str) { ui.add(egui::Label::new(t).wrap()); }
