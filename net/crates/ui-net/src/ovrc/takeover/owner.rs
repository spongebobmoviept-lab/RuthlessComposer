//! The new homeowner: the controller goes off the old owner's account, the gear to a customer of the new owner, and the
//! controller gets an account that is handed to him. The programming is never touched. Every device is moved by a yes of its
//! own, one after the other, and it stops at the first that does not go.
use super::*;
use crate::ovrc::fits::Open;
use crate::ovrc::newjob::PROVEN;
use crate::ovrc::newjob_form::{Form, Where};
use crate::ovrc::shapes::{Controller, Controllers, Registering, Row};

/// Which locations it is about. Ids only.
const KEPT: &str = "net.ovrc_new_owner";
/// So long it looks whether the registration worked.
const LOOK: Duration = Duration::from_secs(180);

#[derive(Default)]
pub struct NewOwner {
    /// The old location, and the one of the new owner.
    pub from: String,
    pub to: String,
    pub control4: bool,
    old: Kept<Controllers>,
    new: Kept<Controllers>,
    hand: Kept<Handing>,
    // the form
    pub form: Form,
    /// The address of the old location was asked for, and what came of it.
    old_at: Kept<Where>,
    /// The next device is asked for by itself after one that went well.
    pub chain: bool,
    total: usize,
    stuck: Option<String>,
    moving: String,
    /// An invitation stands in the way of unregistering.
    invited: bool,
    pub old_gone: bool,
    pub scanned: bool,
    /// The registration went out, when.
    pub sent: Option<Instant>,
    next: Option<Instant>,
    registered: Option<Registering>,
    address: String,
    /// It was filled in once: who empties it means it.
    filled: bool,
    /// Why a new account cannot be made for it: then it goes by the tab, to an account that is there.
    no_account: String,
}
impl NewOwner {
    pub fn begun(&self) -> bool { !self.from.is_empty() }
    pub fn begin(&mut self, cx: &mut Cx, from: &str, control4: bool) { *self = NewOwner { from: from.into(), control4, ..Default::default() }; self.keep(cx) }
    fn keep(&self, cx: &mut Cx) { cx.settings.set(KEPT, json!({ "from": self.from, "to": self.to, "control4": self.control4 })) }
    pub fn kept(&self, cx: &Cx) -> bool { cx.settings.get(KEPT).is_some_and(|v| v["from"].as_str().is_some_and(|s| !s.is_empty())) }
    /// What this computer remembers of one that was begun.
    pub fn load(&mut self, cx: &Cx) -> bool {
        let Some(v) = cx.settings.get(KEPT).filter(|_| self.kept(cx)) else { return false };
        let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if self.from != t("from") { *self = NewOwner { from: t("from"), to: t("to"), control4: v["control4"] != false, ..Default::default() } }
        true
    }
    fn forget(&mut self, cx: &mut Cx) { cx.settings.set(KEPT, Value::Null); *self = Default::default() }
    pub fn anew(&mut self) { (self.old.anew(), self.new.anew(), self.hand.anew(), self.old_at.anew()); }
    pub fn again(&mut self) { (self.old.again(), self.new.again(), self.hand.again()); }
    pub fn controllers_came(&mut self, l: &str, r: AreaResult) { if l == self.from { self.old.take(r) } else if l == self.to { self.new.take(r) } }
    pub fn handing_came(&mut self, l: &str, r: AreaResult) { if l == self.to { self.hand.take(r) } }
    pub fn registering_came(&mut self, r: AreaResult) { if let Ok(x) = r.and_then(read::<Registering>) { if x.registered.yes() { self.new.again() } self.registered = Some(x) } }
    pub fn made(&mut self, cx: &mut Cx, t: &Told) { if !t.location.id.is_empty() { self.to = t.location.id.clone(); self.keep(cx) } }
    pub fn moved(&mut self, t: &Told) { self.chain = t.done == Some(true); self.stuck = (!self.chain).then(|| self.moving.clone()) }
    pub fn failed(&mut self, d: &Doing, e: &AreaError) {
        if d.op == "device_move" { (self.chain, self.stuck) = (false, Some(self.moving.clone())) }
        if d.op == "register_new" { self.no_account = e.code.clone() }
        if d.op == "unregister" { self.invited = e.code == "invited" }
    }
    /// It is the same house, so the address does not have to be typed again.
    pub fn old_place(&mut self, l: &str, r: AreaResult) {
        if l != self.from { return self.old_at.anew() }
        self.old_at.take(r);
        if let Some(w) = &self.old_at.now { self.form.same_house(w) }
    }
    fn args(&self) -> Value { let mut a = self.form.call().1; a["temporary"] = json!(false); a }
}
/// The controller first, then the Pro devices, then the rest.
fn in_order(rows: &[Row]) -> Vec<&Row> { let mut v: Vec<&Row> = rows.iter().collect(); v.sort_by_key(|r| if r.is("CONTROL4") { 0 } else if r.is("HUB") || r.is("ROUTER_HUB") { 1 } else { 2 }); v }

impl Takeover {
    pub(super) fn owner_wants(&mut self, cx: &mut Cx) {
        let page = self.page;
        let on = |p: &[Page]| page.is_some_and(|x| p.contains(&x));
        let (gear, old, new, hand) = (on(&[Overview, Move, Old]), on(&[Overview, Unregister]), on(&[Register, Hand]), on(&[Hand]));
        let (from, to) = (self.owner.from.clone(), self.owner.to.clone());
        if gear && !self.owner.old_gone { self.want_gear(cx, &from, MINUTE) }
        if old && self.owner.control4 && !from.is_empty() && self.owner.old.due(MINUTE).is_some() { self.read(cx, Todo::Controllers(from.clone()), "controllers", json!({ "location": from })) }
        if new && !to.is_empty() && self.owner.new.due(MINUTE).is_some() { self.read(cx, Todo::Controllers(to.clone()), "controllers", json!({ "location": to })) }
        if hand && !to.is_empty() && self.owner.hand.due(MINUTE).is_some() { self.read(cx, Todo::Handing(to.clone()), "handoff_state", json!({ "location": to })) }
        if on(&[New]) && to.is_empty() {
            self.owner.form.work(cx);
            if !from.is_empty() && self.owner.old_at.now.is_none() && self.owner.old_at.due(SELDOM).is_some() { self.read(cx, Todo::OldPlace(from.clone()), "location_details", json!({ "location": from })) }
        }
        // Did the registration work? Only looking: nothing is sent a second time.
        if let Some(at) = self.owner.sent && at.elapsed() < LOOK && !self.owner.registered.as_ref().is_some_and(|r| r.registered.yes()) && self.owner.next.is_none_or(|t| Instant::now() >= t) && !self.jobs.running(|t| matches!(t, Todo::Registering)) {
            self.owner.next = Some(Instant::now() + Duration::from_secs(5));
            if let Some(c) = self.main_controller() { self.read(cx, Todo::Registering, "register_state", json!({ "device": c.id, "location": to })) }
        }
        // The last one went well, and the list is fresh: the question for the next one comes by itself.
        if self.owner.chain && self.page == Some(Move) && !self.busy() && !self.gear.busy() && self.question.is_none() {
            self.owner.chain = false;
            if let Some(d) = self.next_device() { self.move_one(cx, d) }
        }
    }
    fn main_controller(&self) -> Option<Controller> { self.owner.new.now.as_ref()?.controllers.iter().find(|c| c.role != "secondary").cloned() }
    fn next_device(&self) -> Option<Row> { in_order(&self.gear.now.as_ref()?.devices).first().map(|r| (*r).clone()) }
    fn move_one(&mut self, cx: &Cx, d: Row) {
        (self.owner.moving, self.owner.stuck) = (d.label().into(), None);
        self.want(cx, Doing::new("device_move", json!({ "device": d.id, "location": self.owner.to })))
    }
    /// The old location is not on his list any more: what is asked about it is done.
    fn old_gone(&self, ui: &mut Ui, customers: Option<&Customers>, a: &mut Option<Act>) -> bool {
        let gone = self.owner.old_gone || !self.owner.to.is_empty() && customers.is_some_and(|c| !c.customers.iter().any(|c| c.locations.iter().any(|l| l.id == self.owner.from)));
        if gone { states::note(ui, Icon::Ok, "This is done: the old location is not on your list any more."); *a = act("Next", |t, _| t.next()) }
        gone
    }
    fn name_of(&self, customers: Option<&Customers>, location: &str) -> String {
        customers.and_then(|c| c.customers.iter().find_map(|c| c.locations.iter().find(|l| l.id == location).map(|l| title(&c.name, &l.name)))).unwrap_or_else(|| "the location".into())
    }

    pub(super) fn overview_page(&mut self, ui: &mut Ui, customers: Option<&Customers>, a: &mut Option<Act>) {
        let old = self.name_of(customers, &self.owner.from);
        head(ui, &format!("A new owner for {old}"));
        if self.owner.control4 { para(ui, "The old owner's Control4 account does not pass on. So the controller comes off it and gets a new one, and the gear goes to a customer of the new owner.") } else { para(ui, "The new owner becomes a customer of his own, and the gear goes to him.") }
        controls::heading(ui, "What the program does");
        if self.owner.control4 { points(ui, Icon::Check, &["Takes the controller off the old account. Remote access stops for everybody until it is registered again.", "Makes the new customer, and moves the devices one by one. Each one is asked for.", "Registers the controller to a new account, and sends the new owner his invitation."]) }
        else { points(ui, Icon::Check, &["Makes the new customer, and moves the devices one by one. Each one is asked for.", "Deletes the old location when it is empty."]) }
        controls::heading(ui, "What it does not do");
        if self.owner.control4 { points(ui, Icon::Remove, &["It never clears the project. The programming stays on the controller, and the house keeps working. OvrC's own \"Start new project\" erases it.", "It does not move the OvrC Connect plan. The new owner needs his own."]) }
        else { points(ui, Icon::Remove, &["It changes no settings on the devices.", "It does not move the OvrC Connect plan. The new owner needs his own."]) }
        controls::heading(ui, "The names of the devices");
        quiet(ui, "Keep them. If something has to be added again by hand, this is what it was called.");
        match &self.gear.now {
            Some(g) => {
                let list = in_order(&g.devices).into_iter().map(|d| [d.label(), &d.model, &d.mac, &d.room].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join("\n");
                ui.horizontal(|ui| { ui.label(count(g.devices.len() as i64, "device", "devices")); if controls::button_with(ui, Icon::Copy, "Copy the list", Tone::Normal, !list.is_empty(), "There is no device").clicked() { ui.ctx().copy_text(list); kit::toast::ok(ui.ctx(), "Copied. Put it where you keep your notes for this house") } });
            }
            None => if waits(ui, &self.gear, "Reading the devices...") { self.gear.again() },
        }
        *a = act("Next", |t, _| t.next());
    }

    pub(super) fn unregister_page(&mut self, ui: &mut Ui, cx: &mut Cx, customers: Option<&Customers>, a: &mut Option<Act>) {
        head(ui, "Take the controller off the old account");
        if self.old_gone(ui, customers, a) { return }
        let Some(all) = self.owner.old.now.as_ref().map(|c| c.controllers.clone()) else { if waits(ui, &self.owner.old, "Asking about the controllers...") { self.owner.old.again() } return };
        let l = self.owner.from.clone();
        let mut free = true;
        for c in &all {
            let (icon, says) = if c.registered.yes() { free = false; (Icon::Key, "It is registered to an account.") } else if c.registered.no() { (Icon::Ok, "It is not registered.") } else if c.role == "secondary" { (Icon::Ok, "It is not the main controller, so it is not registered.") } else { free = false; (Icon::Warning, "OvrC does not say whether it is registered. Look again in some minutes.") };
            states::note(ui, icon, &format!("{}: {says}", c.label()));
            if c.registered.yes() {
                // He has to know it before he takes it off, not after.
                if !c.project.no() && !cx.settings.flag(PROVEN) { states::note(ui, Icon::Warning, "Have a free Control4 account for the new owner first. For now the program makes a new account only for a controller without a project, and this one has one, or it is not known. So you register it to an account that is there.") }
                states::note(ui, Icon::Warning, "Remote access stops for everybody at that moment, also for the old owner, and comes back when it is registered again. The programming stays on the controller.");
                if controls::named(controls::danger(ui, Icon::None, "Take it off the account..."), &format!("Take it off the account... {}", c.label())).clicked() { self.want(cx, Doing::new("unregister", json!({ "device": c.id, "location": l }))) }
            }
        }
        if all.is_empty() { states::note(ui, Icon::Ok, "There is no Control4 controller in this location, so there is nothing to take off.") }
        if self.owner.invited {
            para(ui, "An invitation to the old owner is still open. It has to be withdrawn first.");
            if controls::button(ui, Icon::None, "Withdraw the invitation...").clicked() { self.owner.invited = false; self.want(cx, Doing::new("handoff_cancel", json!({ "location": l }))) }
        }
        if controls::link(ui, "Look again").clicked() { self.owner.old.again() }
        *a = act("Next", |t, _| t.next()).map(|a| a.only(free, "First the controller has to be off the account"));
    }

    pub(super) fn new_page(&mut self, ui: &mut Ui, cx: &mut Cx, a: &mut Option<Act>) {
        head(ui, "The new owner");
        if !self.owner.to.is_empty() {
            states::note(ui, Icon::Ok, "The new customer and his location are there.");
            return *a = act("Next", |t, _| t.next());
        }
        let reading = self.jobs.running(|t| matches!(t, Todo::Project));
        let project = Open::of(cx, if self.house.0 == self.owner.from { String::new() } else { self.house.1.clone() });
        let o = &mut self.owner;
        o.form.person_ui(ui);
        if o.old_at.now.is_some() { quiet(ui, "The address stands here already: it is the one of the old location, and the house stays the same.") } else if o.old_at.busy() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the address of the old location..."); }); }
        let read = o.form.location_ui(ui, &project, reading);
        let whole = o.form.lacks_owner(o.control4);
        if !o.control4 { quiet(ui, "Only the name and the location have to be filled in.") }
        let args = o.args();
        if read { self.jobs.start(Todo::Project, cx.run("system", "project", json!({}))) }
        if controls::link(ui, "I have made him already").clicked() { self.pick = Pick::NewHome; self.find.clear(); return self.go(Which) }
        *a = act("Make the customer...", move |t, cx| t.want(cx, Doing::new("customer_new", args))).map(|a| a.only(whole.is_none(), whole.as_deref().unwrap_or("")));
    }

    pub(super) fn move_page(&mut self, ui: &mut Ui, cx: &mut Cx, customers: Option<&Customers>, a: &mut Option<Act>) {
        let to = self.name_of(customers, &self.owner.to);
        head(ui, &format!("Move the gear to {to}"));
        if self.owner.to.is_empty() { states::note(ui, Icon::Warning, "The new customer is not made yet."); return *a = act("The new customer", |t, _| t.go(New)) }
        if self.owner.to == self.owner.from { states::note(ui, Icon::Error, "This is the old location itself. Choose another one for the new owner."); return *a = act("The new customer", |t, _| { t.owner.to.clear(); t.go(New) }) }
        if self.old_gone(ui, customers, a) { return }
        let Some(g) = &self.gear.now else { if waits(ui, &self.gear, "Reading the devices...") { self.gear.again() } return };
        let left: Vec<Row> = in_order(&g.devices).into_iter().cloned().collect();
        self.owner.total = self.owner.total.max(left.len());
        let done = self.owner.total - left.len();
        if left.is_empty() {
            states::note(ui, Icon::Ok, if done > 0 { "All devices are moved." } else { "There is no device in the old location." });
            if !g.found.is_empty() { quiet(ui, "What was only seen on the network is not moved. The hub finds it again in the new location.") }
            return *a = act("Next", |t, _| t.next());
        }
        para(ui, "The controller first, then the Pro devices, then the rest. Each one is asked for, and the next question comes by itself. It stops at the first one that does not go.");
        if let Some(n) = &self.owner.stuck { states::note(ui, Icon::Error, &format!("It stopped at \"{n}\". The devices before it are moved. An error at the controller mostly means that it is still registered.")) }
        controls::heading(ui, &format!("{done} of {} moved. Still to move:", self.owner.total));
        for d in &left { ui.horizontal(|ui| { d.icon().show_with(ui, sizes().icon, d.icon().hue()); ui.add(egui::Label::new([d.label(), d.model.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")).wrap()); }); }
        let first = left[0].clone();
        let name = first.label().to_string();
        let _ = cx;
        *a = act(&if name.chars().count() > 24 { "Move the next one...".into() } else { format!("Move {name}...") }, move |t, cx| t.move_one(cx, first));
    }

    pub(super) fn old_page(&mut self, ui: &mut Ui, cx: &mut Cx, customers: Option<&Customers>, a: &mut Option<Act>) {
        head(ui, "The old location");
        let (from, to) = (self.owner.from.clone(), self.owner.to.clone());
        let there = customers.is_none_or(|c| c.customers.iter().any(|c| c.locations.iter().any(|l| l.id == from)));
        let gone = self.owner.old_gone || !there;
        let left = self.gear.now.as_ref().map(|g| g.devices.len());
        if gone { states::note(ui, Icon::Ok, "The old location is deleted.") } else {
            para(ui, &format!("\"{}\" is not needed any more when it is empty. It cannot be brought back, and its history goes with it.", self.name_of(customers, &from)));
            match left {
                Some(0) => if controls::button(ui, Icon::Delete, "Delete the old location...").clicked() { self.want(cx, Doing::new("location_delete", json!({ "location": from }))) },
                Some(n) => states::note(ui, Icon::Warning, &format!("There is still something in it: {}. Go back and move it first.", count(n as i64, "device", "devices"))),
                None => if waits(ui, &self.gear, "Looking whether it is empty...") { self.gear.again() },
            }
        }
        controls::heading(ui, "The new location");
        if self.owner.scanned { states::note(ui, Icon::Ok, "The hub looked over the network.") }
        else { para(ui, "Let the hub look over the network once. Then everything it only saw before is on the list again."); if controls::button(ui, Icon::Search, "Look...").clicked() { self.want(cx, Doing::new("location_scan", json!({ "location": to }))) } }
        if self.owner.control4 { *a = act("Next", |t, _| t.next()) } else { *a = act("Done", move |t, cx| { t.owner.forget(cx); t.out.place = Some(to); t.close() }) }
    }

    pub(super) fn register_page(&mut self, ui: &mut Ui, cx: &mut Cx, a: &mut Option<Act>) {
        head(ui, "Register the controller to a new account");
        if self.owner.new.now.is_none() { if waits(ui, &self.owner.new, "Asking about the controller...") { self.owner.new.again() } return }
        let Some(c) = self.main_controller() else {
            states::note(ui, Icon::Warning, "OvrC does not show the main controller in the new location. Look again in some minutes, or go back and move it.");
            return *a = act("Look again", |t, _| t.owner.new.again()).map(|a| a.tone(Tone::Normal));
        };
        if c.registered.yes() || self.owner.registered.as_ref().is_some_and(|r| r.registered.yes()) { if self.owner.sent.take().is_some() { cx.settings.set(PROVEN, true) } states::note(ui, Icon::Ok, &format!("{} is registered. Look once whether remote access works: File > Connect to a System..., Remote System, and choose this house.", c.label())); return *a = act("Next", |t, _| t.next()) }
        if let Some(at) = self.owner.sent {
            if at.elapsed() < LOOK { ui.horizontal(|ui| { states::busy(ui); ui.add(egui::Label::new("Sent. Looking whether it is registered now. This can take three minutes.").wrap()); }); return }
            states::note(ui, Icon::Warning, self.owner.registered.as_ref().map(|r| r.says.as_str()).filter(|t| !t.is_empty()).unwrap_or("OvrC took it, but does not say registered yet. Look again in some minutes. Nothing is sent a second time by itself."));
            if controls::button(ui, Icon::Refresh, "Look again").clicked() { (self.owner.sent, self.owner.next) = (Some(Instant::now()), None) }
        }
        // The engine knows what does not go: with a project on it, or with a free account that is there already.
        if ["only_empty", "account_there", "has_account", "not_via_ovrc"].contains(&self.owner.no_account.as_str()) {
            para(ui, "Register it to an account that is there: open the location, then Control, and press \"Register this controller...\". This step is remembered. Come back with \"Go on\" to hand it over.");
            let l = self.owner.to.clone();
            if self.owner.no_account == "account_there" { let a = json!({ "device": c.id, "location": l, "another": true }); if controls::button(ui, Icon::None, "Make another account all the same...").clicked() { self.want(cx, Doing::new("register_new", a)) } }
            return *a = act("Open the location", move |t, _| { t.out.place = Some(l); t.close() });
        }
        para(ui, &format!("{} gets a new Control4 account in the name of the new owner. You hold that account until you hand it over in the next step.", c.label()));
        points(ui, Icon::Ok, &["The programming stays on the controller."]);
        states::note(ui, Icon::Info, "If OvrC says no, nothing is lost: the house keeps working on its own network, and you can register the controller later under Control in the tab OvrC.");
        let l = self.owner.to.clone();
        *a = act("Register...", move |t, cx| t.want(cx, Doing::new("register_new", json!({ "device": c.id, "location": l }))));
    }

    pub(super) fn hand_page(&mut self, ui: &mut Ui, cx: &mut Cx, a: &mut Option<Act>) {
        head(ui, "Hand it to the new owner");
        let l = self.owner.to.clone();
        let Some(h) = self.owner.hand.now.clone() else { if waits(ui, &self.owner.hand, "Asking OvrC...") { self.owner.hand.again() } return };
        states::note(ui, if h.status == "COMPLETE" { Icon::Ok } else { Icon::Info }, &h.says);
        let can = |s: &str| h.can.iter().any(|c| c == s);
        if can("send") {
            para(ui, "He gets a mail from Control4. In it he takes over his account and chooses his own password.");
            if self.owner.address.is_empty() && !std::mem::replace(&mut self.owner.filled, true) { self.owner.address = some(self.owner.form.email.trim(), &h.customer_email).into() }
            entry(ui, "His email address", &mut self.owner.address, "");
            let mail = self.owner.address.trim().to_string();
            let ok = mail.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.'));
            if controls::button_with(ui, Icon::Email, "Send the invitation...", Tone::Primary, ok, "Type his email address first").clicked() { self.want(cx, Doing::new("handoff_send", json!({ "location": l, "email": mail }))) }
            quiet(ui, "It has to be his own address, not yours.");
        }
        if can("cancel") && controls::button(ui, Icon::None, "Withdraw the invitation...").clicked() { self.want(cx, Doing::new("handoff_cancel", json!({ "location": l }))) }
        if controls::link(ui, "Look again").clicked() { self.owner.hand.again() }
        *a = act("Done", move |t, cx| { t.owner.forget(cx); t.out.place = Some(l); t.close() }).map(|a| a.tone(if can("send") { Tone::Normal } else { Tone::Primary }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_controller_goes_first() {
        let r = |n: &str, k: &str| Row { name: n.into(), kind: k.into(), ..Default::default() };
        let all = [r("a", "SWITCH"), r("b", "ROUTER_HUB"), r("c", "CONTROL4"), r("d", "HUB")];
        assert_eq!(in_order(&all).iter().map(|r| r.name.as_str()).collect::<String>(), "cbda");
    }
    #[test]
    fn he_is_no_temporary_customer() {
        let a = NewOwner::default().args();
        assert_eq!((&a["temporary"], a.get("email")), (&json!(false), None), "without an address there is no field for it");
    }
}
