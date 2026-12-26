//! The window "Register this controller": what is known, the Control4 account that a person picks, and
//! one call that is sent only after two clear answers. The program never sends the call that clears a
//! project. "Register again" is offered only after OvrC said that the controller is registered while
//! its account has none; the engine does both halves of it, and wants a backup and the name typed.
use super::shapes::{Account, Accounts, AgainCheck, Backup, Check, Controller, Kept, Registering, read, same_name, trouble};
use super::sure::type_it;
use crate::list::ago;
use area::{AreaError, Cx, Jobs, Msg, Value, json};
use egui::{Align, Layout, RichText, Ui, vec2};
use kit::theme::{body_medium, semibold, small};
use kit::{Ask, Icon, colors, controls, dialog, sizes, states};
use std::time::{Duration, Instant};

/// The engine's word is good for two minutes. A little less, so that it does not end in the middle of the question.
const FRESH: Duration = Duration::from_secs(110);
/// So long the program looks whether it worked.
const LOOK: Duration = Duration::from_secs(180);
/// How old the list of accounts may be.
const ACCOUNTS: Duration = Duration::from_secs(600);
/// The settings remember that the plain call was seen to work on this computer.
const PROVEN: &str = "net.ovrc_register_worked";

enum Step { /** With this account, or without one. */ Check(String), Accounts, Code, Send, State, AgainCheck, Backup, BackupState }
enum Stage {
    /// Reading, or showing what was read.
    Look,
    Sending,
    /// Sent, and not confirmed yet. `unsure`: there was no clear answer to it.
    Wait { since: Instant, next: Instant, unsure: bool },
    /// With what the engine says to it.
    Done(String),
    /// It ended with this sentence. Nothing is sent again by itself.
    Over(String),
}
/// The backup that was started here.
enum Saving { Runs(Instant), Done, Failed(String) }
/// The step "Register again".
struct Again { check: Option<Result<AgainCheck, AreaError>>, read: Instant, typed: String }
/// What the section has to do.
pub enum Out { Stay, Close, SignedOut(AreaError), /** What stands about it on the page is old now. */ Changed, /** Rather a new account, for this location. */ NewAccount(String) }

pub struct Register {
    pub device: String,
    location: String,
    /// "Lake House, Main House".
    house: String,
    jobs: Jobs<Step>,
    /// The first one that came, without an account: what is known about the controller.
    check: Option<Result<Check, AreaError>>,
    read: Instant,
    accounts: Kept<Accounts>,
    find: String,
    /// The id of the picked account. Only a person sets it.
    picked: Option<String>,
    /// The field for the dealer code, while it is open, and why the last one was not taken.
    code: Option<String>,
    code_error: Option<String>,
    stage: Stage,
    ask: Option<Ask<()>>,
    saving: Option<Saving>,
    /// "Register again" may be offered.
    may_again: bool,
    again: Option<Again>,
    /// What runs now is "Register again".
    both: bool,
    /// Closed while it still looks whether it worked.
    pub hidden: bool,
    /// A new account is wanted instead of one of the list.
    fresh: bool,
}

/// What to do with an answer to "is it registered now?".
fn after(waited: Duration, r: &Registering) -> Option<Stage> {
    if r.registered.yes() { return Some(Stage::Done(r.says.clone())) }
    // Nobody waits for something that never went out.
    if r.sent_at == 0 && !r.says.is_empty() { return Some(Stage::Over("The registration was not sent, so nothing was changed. Look again, then press \"Register\" once more.".into())) }
    if r.done { return Some(Stage::Over(if r.says.is_empty() { "OvrC is done with it, but does not say that the controller is registered. Look again in some minutes.".into() } else { r.says.clone() })) }
    (waited >= LOOK).then(|| Stage::Over("OvrC took it, but does not say registered yet. Look again in some minutes. Nothing is sent a second time.".into()))
}
/// Why this controller cannot be registered now, whatever account is picked. Director is left out: it has words of its own.
fn barred(c: &Check) -> Option<String> {
    let k = &c.controller;
    if k.role == "secondary" { return Some("Only the main controller of a house is registered, and this is not it.".into()) }
    // The reason of the engine, unless it only waits for an account.
    if k.online.no() { return Some(if c.needs.is_empty() && !c.why_not.is_empty() { c.why_not.clone() } else { "It is not online, so OvrC cannot reach it now. Look again when it is back.".into() }) }
    (c.needs.is_empty() && !c.can && !k.online.yes()).then(|| if c.why_not.is_empty() { "OvrC does not say whether it is online. Look again in some minutes.".into() } else { c.why_not.clone() })
}

/// No account can change it: an old system, or nobody knows whether it is registered.
fn hopeless(c: &Check, picked: bool) -> bool { !c.can && c.needs.is_empty() && !picked }

impl Register {
    pub fn new(cx: &Cx, device: &str, location: &str, house: String) -> Register {
        let mut r = Register { device: device.into(), location: location.into(), house, jobs: Jobs::default(), check: None, read: Instant::now(), accounts: Kept::default(), find: String::new(), picked: None, code: None, code_error: None, stage: Stage::Look, ask: None, saving: None, may_again: false, again: None, both: false, hidden: false, fresh: false };
        r.look(cx);
        r
    }
    /// One that was sent from another window: only look whether it is registered.
    pub fn sent(cx: &Cx, device: &str, location: &str, house: String) -> Register { Register { stage: wait(false), both: true, ..Register::new(cx, device, location, house) } }
    fn args(&self) -> Value { let mut a = json!({ "device": self.device, "location": self.location }); if let Some(p) = &self.picked { a["account"] = json!(p) } a }
    /// Read everything anew. Changes nothing.
    fn look(&mut self, cx: &Cx) {
        (self.stage, self.check, self.may_again, self.again) = (Stage::Look, None, false, None);
        self.accounts.again();
        self.ask_check(cx);
    }
    fn ask_check(&mut self, cx: &Cx) { self.jobs.start(Step::Check(self.picked.clone().unwrap_or_default()), cx.run("ovrc", "register_check", self.args())) }
    fn checking(&self) -> bool { self.jobs.running(|s| matches!(s, Step::Check(p) if *p == *self.picked.as_deref().unwrap_or(""))) }
    fn pick(&mut self, cx: &Cx, id: String) {
        if self.picked.as_ref() == Some(&id) { return }
        self.picked = Some(id);
        // The word was for another account.
        if let Some(Ok(c)) = &mut self.check { (c.can, c.why_not, c.warnings, c.yes, c.again) = Default::default() }
        self.may_again = false;
        self.ask_check(cx);
    }
    fn look_again_check(&mut self, cx: &Cx) {
        if self.jobs.running(|s| matches!(s, Step::AgainCheck)) { return }
        self.jobs.start(Step::AgainCheck, cx.run("ovrc", "register_again_check", self.args()))
    }
    fn controller(&self) -> Controller {
        match (&self.again, &self.check) { (Some(Again { check: Some(Ok(a)), .. }), _) if !a.controller.id.is_empty() => a.controller.clone(), (_, Some(Ok(c))) => c.controller.clone(), _ => Controller::default() }
    }
    fn account(&self) -> Option<&Account> { let id = self.picked.as_ref()?; self.accounts.now.as_ref()?.accounts.iter().find(|a| a.id == *id) }
    /// It was sent, and nobody knows yet how it went.
    pub fn waits(&self) -> bool { matches!(self.stage, Stage::Sending | Stage::Wait { .. }) }

    fn answers(&mut self, cx: &mut Cx) -> Out {
        let mut out = Out::Stay;
        for (step, r) in self.jobs.done() {
            if let Err(e) = &r && e.code == "not_signed_in" && !matches!(step, Step::Backup | Step::BackupState) {
                // Sent, and only the looking has to wait for the sign-in. A call that was refused like this did nothing.
                if matches!(step, Step::Send) { self.stage = Stage::Look }
                return Out::SignedOut(e.clone())
            }
            match (step, r) {
                // An answer for an account that is not the picked one any more.
                (Step::Check(p), r) => if p == self.picked.as_deref().unwrap_or("") {
                    (self.check, self.read) = (Some(r.and_then(read)), Instant::now());
                    if let Some(Ok(c)) = &self.check { self.may_again |= c.again }
                },
                (Step::Accounts, r) => {
                    self.accounts.take(r);
                    let gone = |p: &String| self.accounts.now.as_ref().is_some_and(|a| !a.accounts.iter().any(|a| a.id == *p && !a.taken));
                    if self.picked.as_ref().is_some_and(gone) { self.picked = None; self.ask_check(cx) }
                }
                (Step::Code, Ok(_)) => { (self.code, self.code_error) = (None, None); self.accounts = Kept::default(); self.picked = None; self.look(cx) }
                (Step::Code, Err(e)) => self.code_error = Some(e.message),
                (Step::AgainCheck, r) => if let Some(a) = &mut self.again { (a.check, a.read) = (Some(r.and_then(read)), Instant::now()) },
                (Step::Backup, Ok(_)) => self.saving = Some(Saving::Runs(Instant::now() + Duration::from_secs(1))),
                (Step::Backup, Err(e)) => self.saving = Some(Saving::Failed(format!("The backup did not start: {}", e.message))),
                (Step::BackupState, r) => {
                    let v = r.unwrap_or_default();
                    match v["state"].as_str() {
                        Some("done") if v["complete"] != false => { self.saving = Some(Saving::Done); if self.again.is_some() { self.look_again_check(cx) } }
                        Some("done") => self.saving = Some(Saving::Failed("The backup is not complete. Look at it in Tools > Backup and Restore.".into())),
                        Some("failed") => self.saving = Some(Saving::Failed(format!("The backup did not work: {}", v["error"].as_str().unwrap_or("no reason was given")))),
                        _ => self.saving = Some(Saving::Runs(Instant::now() + Duration::from_secs(2))),
                    }
                }
                (Step::Send, Ok(_)) => { self.stage = wait(false); out = Out::Changed }
                // No clear answer: it may have happened. Then only looking helps, never a second try.
                (Step::Send, Err(e)) if matches!(e.code.as_str(), "timeout" | "no_clear_answer") => { self.stage = wait(true); out = Out::Changed }
                (Step::Send, Err(e)) => {
                    match e.code.as_str() {
                        "already_registered" => self.may_again = e.detail.as_ref().is_some_and(|d| d["again"] == true),
                        "needs_dealer_code" => self.code = Some(String::new()),
                        // The first half worked and the second did not: from here the plain way goes on.
                        "unregistered_only" | "not_clear" => { self.again = None; out = Out::Changed }
                        _ => {}
                    }
                    self.stage = Stage::Over(e.message)
                }
                // One reading that fails says nothing about the controller: the next one may work.
                (Step::State, r) => if let Stage::Wait { since, .. } = self.stage {
                    let r = r.and_then(read).unwrap_or_default();
                    if let Some(s) = after(since.elapsed(), &r) {
                        if matches!(s, Stage::Done(_)) { if !self.both { cx.settings.set(PROVEN, true) } cx.ok(format!("{} is registered", self.controller().label())) }
                        else if self.hidden { cx.ok("OvrC does not say yet that the controller is registered. Look again in some minutes") }
                        // The window shows what is so now.
                        if let Some(Ok(c)) = &mut self.check && !r.registered.is.is_empty() { c.controller.registered = r.registered }
                        self.stage = s;
                        out = Out::Changed;
                    }
                },
            }
        }
        out
    }
    fn wanted(&mut self, cx: &Cx) {
        if let Stage::Wait { next, .. } = &mut self.stage {
            if Instant::now() >= *next && !self.jobs.running(|s| matches!(s, Step::State)) {
                *next = Instant::now() + Duration::from_secs(5);
                self.jobs.start(Step::State, cx.run("ovrc", "register_state", json!({ "device": self.device, "location": self.location })));
            }
            cx.ctx.request_repaint_after(Duration::from_millis(500));
        }
        if let Some(Saving::Runs(next)) = &self.saving {
            if Instant::now() >= *next && !self.jobs.running(|s| matches!(s, Step::BackupState)) { self.jobs.start(Step::BackupState, cx.run("tools", "backup_status", json!({}))) }
            cx.ctx.request_repaint_after(Duration::from_millis(500));
        }
        if self.choosing() && self.accounts.due(ACCOUNTS).is_some() { self.jobs.start(Step::Accounts, cx.run("ovrc", "accounts", json!({ "location": self.location }))) }
    }
    /// The accounts are of use: the controller itself could be registered.
    fn choosing(&self) -> bool {
        matches!(&self.check, Some(Ok(c)) if c.needs != "dealer_code" && c.controller.director.yes() && !c.controller.registered.yes() && barred(c).is_none() && !hopeless(c, self.picked.is_some())) && matches!(self.stage, Stage::Look) && self.again.is_none()
    }

    /// Call it in every frame, also while the window is hidden.
    pub fn ui(&mut self, cx: &mut Cx) -> Out {
        let out = self.answers(cx);
        if matches!(out, Out::SignedOut(_)) { return out }
        self.wanted(cx);
        if self.hidden { return if self.waits() || matches!(out, Out::Changed) { out } else { Out::Close } }
        // The question stands alone: a "no" leads back to the window.
        if self.ask.is_some() {
            if Ask::show(&mut self.ask, cx.ctx).is_some() { self.send(cx) }
            return out;
        }
        let stay = if self.again.is_some() && !self.waits() && matches!(self.stage, Stage::Look) { self.again_window(cx) } else { self.window(cx) };
        if self.fresh { return Out::NewAccount(self.location.clone()) }
        if !stay { if self.waits() { self.hidden = true } else { return Out::Close } }
        out
    }
    fn send(&mut self, cx: &Cx) {
        let Some(Ok(c)) = &mut self.check else { return };
        // The word works once, and so does this button.
        let yes = std::mem::take(&mut c.yes);
        if yes.is_empty() || self.picked.is_none() || !matches!(self.stage, Stage::Look) { return }
        let mut args = self.args();
        args["yes"] = json!(yes);
        (self.stage, self.both) = (Stage::Sending, false);
        self.jobs.start(Step::Send, cx.run("ovrc", "register", args));
    }
    fn send_again(&mut self, cx: &Cx) {
        let mut args = self.args();
        let Some(Again { check: Some(Ok(c)), typed, .. }) = &mut self.again else { return };
        let yes = std::mem::take(&mut c.yes);
        if yes.is_empty() || !same_name(typed, &c.name) || !matches!(self.stage, Stage::Look) { return }
        (args["yes"], args["typed"]) = (json!(yes), json!(typed.trim()));
        (self.stage, self.both) = (Stage::Sending, true);
        self.jobs.start(Step::Send, cx.run("ovrc", "register_again", args));
    }
    fn back_up(&mut self, cx: &Cx) { self.jobs.start(Step::Backup, cx.run("tools", "backup_start", json!({}))) }
    fn can_back_up(&self) -> bool { self.controller().this_one && !matches!(self.saving, Some(Saving::Runs(_) | Saving::Done)) && !self.jobs.running(|s| matches!(s, Step::Backup)) }
    fn saving_line(&self, ui: &mut Ui) {
        match &self.saving {
            Some(Saving::Runs(_)) => { ui.horizontal(|ui| { states::busy(ui); ui.label("The backup is being made..."); }); }
            Some(Saving::Done) => states::note(ui, Icon::Ok, "The backup is done."),
            Some(Saving::Failed(e)) => states::note(ui, Icon::Error, e),
            None => {}
        }
    }
    fn head(&self, ui: &mut Ui) {
        let (c, k) = (colors(), self.controller());
        ui.horizontal(|ui| {
            Icon::Controller.show_with(ui, 26.0, Icon::Controller.hue());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(egui::Label::new(RichText::new(&self.house).font(egui::FontId::new(sizes().font + 1.0, semibold())).color(c.strong)).wrap());
                let facts = [k.label().to_string(), k.facts()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
                controls::hint(ui, if self.check.is_none() { "Reading..." } else { &facts });
            });
        });
        ui.add_space(6.0);
    }

    /// False when it should close.
    fn window(&mut self, cx: &mut Cx) -> bool {
        let proven = cx.settings.flag(PROVEN);
        let old = self.read.elapsed() >= FRESH;
        let ready = matches!(self.stage, Stage::Look) && self.picked.is_some() && !self.checking() && matches!(&self.check, Some(Ok(c)) if c.can && !c.yes.is_empty());
        if ready && !old { cx.ctx.request_repaint_after(FRESH - self.read.elapsed()) }
        let choosing = self.choosing();
        // A dealer code is there already, and somebody wants to change it.
        let known = self.accounts.now.as_ref().is_some_and(|a| a.dealer_code) && !matches!(&self.check, Some(Ok(c)) if c.needs == "dealer_code");
        let (mut code, coding) = (self.code.clone(), self.code.is_some());
        let (mut close, mut look, mut register, mut backup, mut service, mut save, mut both) = (false, false, false, false, false, false, false);
        let (mut pick, mut reread, mut find, mut fresh) = (None, false, self.find.clone(), false);
        let stay = dialog::show(cx.ctx, "Register this controller", 580.0, |ui| {
            self.head(ui);
            // Sent already: what is waited for stands there, also when the controller cannot be read.
            let nothing = Check::default();
            let check = match &self.check {
                None | Some(Err(_)) if !matches!(self.stage, Stage::Look) => &nothing,
                None => { ui.horizontal(|ui| { states::busy(ui); ui.label("Asking OvrC about this controller. Nothing is changed by that."); }); return }
                Some(Err(e)) => { let (title, text) = trouble(e); states::note(ui, Icon::Error, &format!("{title}. {text}")); return }
                Some(Ok(c)) => c,
            };
            let k = &check.controller;
            let high = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 18.0);
            for (name, word, ink, s) in k.states() { fact(ui, name, word, ink, s) }
            ui.spacing_mut().interact_size.y = high;
            if !k.disagree.is_empty() && matches!(self.stage, Stage::Look) { states::note(ui, Icon::Warning, &k.disagree) }
            ui.add_space(8.0);
            match &self.stage {
                Stage::Sending => { ui.horizontal(|ui| { states::busy(ui); ui.label(if self.both { "Unregistering and registering again. Do not switch the controller off now." } else { "Sending the registration..." }); }); return }
                Stage::Wait { since, unsure, .. } => {
                    if *unsure { states::note(ui, Icon::Warning, "OvrC gave no clear answer. It may have been registered all the same, so nothing is sent again.") }
                    ui.horizontal_top(|ui| { states::busy(ui); ui.add(egui::Label::new(format!("{}ooking whether it is registered now: {} of {} seconds. You can close this window, and the program goes on looking while this page is open.", if *unsure { "L" } else { "Sent. L" }, since.elapsed().as_secs().min(LOOK.as_secs()), LOOK.as_secs())).wrap()); });
                    return;
                }
                Stage::Done(t) => { states::note(ui, Icon::Ok, "Registered. The program did not touch the project. Look once whether remote access works: File > Connect to a System..., Remote System, and choose this house."); if !t.is_empty() && t != "Registered." { para(ui, t) } return }
                Stage::Over(t) => { states::note(ui, Icon::Warning, t); return }
                Stage::Look => {}
            }
            if k.registered.yes() { states::note(ui, Icon::Ok, "This controller is registered already. There is nothing to do."); return }
            if let Some(t) = barred(check) { states::note(ui, Icon::Warning, &t); return }
            // With Director off, nothing else about the controller can be trusted.
            if !k.director.yes() {
                states::note(ui, Icon::Warning, if k.director.no() { "Director is not running on this controller, so it cannot be registered now." } else { "OvrC does not say whether Director is running on this controller, so it cannot be registered now." });
                para(ui, "OvrC may also say \"no project\". That proves nothing: it cannot look while Director is off.");
                para(ui, "On the house's own network, connect to the controller and try to start Director in Tools > System Diagnostics (System Manager in Composer). Then press \"Look again\".");
                para(ui, "Do not use \"Set Up and Register\" in OvrC if there may be a project on it: that clears the project.");
                if k.this_one { service = controls::button(ui, Icon::Jump, "Open System Diagnostics").clicked() }
                return;
            }
            // What no account can change: an old system, or nobody knows whether it is registered.
            if hopeless(check, self.picked.is_some()) { states::note(ui, Icon::Warning, no_reason(&check.why_not)); return }
            let wanted = check.needs == "dealer_code" || coding || self.accounts.now.as_ref().is_some_and(|a| !a.dealer_code);
            // With a project on it a new account is not made yet: nothing is offered that leads nowhere.
            let may_new = !k.project.yes() || cx.settings.flag(super::newjob::PROVEN);
            let mut anew = |ui: &mut Ui| {
                if !may_new { return }
                controls::heading(ui, "Or a new account");
                para(ui, "OvrC makes a new Control4 account in the name of the customer while it registers the controller. That needs no dealer code.");
                fresh |= controls::button(ui, Icon::Add, "Make a new account instead...").clicked();
            };
            if wanted { save = dealer_code(ui, code.get_or_insert_default(), self.code_error.as_deref(), self.jobs.running(|s| matches!(s, Step::Code))); if !known { ui.add_space(6.0); anew(ui) } return }

            controls::heading(ui, "Control4 account");
            pick = accounts(ui, &self.accounts, &mut find, self.picked.as_deref(), &mut reread);
            if controls::link(ui, "Change dealer code...").clicked() { code = Some(String::new()) }
            if self.picked.is_some() && !self.jobs.running(|s| matches!(s, Step::Check(_))) && !check.can { states::note(ui, Icon::Warning, no_reason(&check.why_not)) }
            for w in &check.warnings { states::note(ui, Icon::Warning, w) }
            if may_new && controls::link(ui, "Make a new account instead...").on_hover_text("OvrC makes it in the name of the customer while it registers the controller").clicked() { fresh = true }

            controls::heading(ui, "What this does");
            para(ui, "The controller is joined to the account you pick. Remote access needs that. The owner gets no email.");
            para(ui, "Your project is not cleared. OvrC's own button \"Set Up and Register\" clears it. This program sends only the registration, never that.");
            para(ui, "Was it the wrong account? Then \"Unregister...\" on the card of the controller ends it.");
            ui.add_space(4.0);
            // The engine says it too, as long as it has not seen one work.
            if !proven && !check.warnings.iter().any(|w| w.contains("worked once")) { states::note(ui, Icon::Info, "This has worked once, on an EA-1. Make a backup first.") }
            if self.saving.is_none() && !k.this_one { para(ui, "Connect to it and make a backup first.") }
            self.saving_line(ui);
        }, |ui| {
            let busy = self.checking();
            let name = match &self.stage {
                Stage::Look if ready && old => { look = controls::primary(ui, Icon::Refresh, "Look again").clicked(); "Close" }
                Stage::Look if choosing && !coding => {
                    let why = if self.picked.is_none() { "Pick the Control4 account first" } else if busy { "Looking at this account..." } else { "This account cannot be used now" };
                    register = controls::button_with(ui, Icon::None, "Register", controls::Tone::Primary, ready, why).clicked();
                    "Cancel"
                }
                Stage::Look | Stage::Over(_) if !busy && !coding && !self.controller().registered.yes() => {
                    if self.may_again && matches!(self.stage, Stage::Over(_)) { both = controls::primary(ui, Icon::Key, "Register again...").clicked() }
                    look = controls::button_with(ui, Icon::Refresh, "Look again", if self.may_again { controls::Tone::Normal } else { controls::Tone::Primary }, true, "").clicked();
                    "Close"
                }
                _ if coding && known => "Back",
                _ => "Close",
            };
            close = controls::button(ui, Icon::None, name).clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if ready && old { controls::hint(ui, "This is more than two minutes old."); }
                else if choosing && !coding && self.can_back_up() { backup = controls::button(ui, Icon::Backup, "Back up first").clicked() }
                if choosing && !coding { if busy { states::busy(ui) } else if self.picked.is_none() { crate::room::help(ui, "Pick the Control4 account first."); } }
            });
        });
        (self.code, self.find) = (code, find);
        self.fresh = fresh;
        if reread { self.accounts.again() }
        if let Some(id) = pick { self.pick(cx, id) }
        if look { self.look(cx) }
        if backup { self.back_up(cx) }
        if both { (self.stage, self.again) = (Stage::Look, Some(Again { check: None, read: Instant::now(), typed: String::new() })); self.look_again_check(cx) }
        if save && let Some(c) = &mut self.code { let c = std::mem::take(c); self.code_error = None; self.jobs.start(Step::Code, cx.run("ovrc", "dealer_code", json!({ "code_secret": c.trim() }))) }
        if service { cx.publish(Msg::Show("tools")); cx.publish(Msg::Other { to: "tools", what: "open", data: json!("tools.system") }); return false }
        if register {
            let k = self.controller();
            let what = if k.model.is_empty() { k.label().to_string() } else { k.model.clone() };
            let account = self.account().map_or(String::new(), |a| a.name.clone());
            self.ask = Some(Ask::danger("Register now?", format!("Register the {what} of {} to the Control4 account \"{account}\"?\n\nThe registration is sent once. The project on the controller is not cleared.", self.house), "Register", ()));
        }
        if close && coding && known { (self.code, self.code_error) = (None, None); return stay }
        stay && !close
    }

    /// "Register again": unregister, and at once register. The engine does both, or neither.
    fn again_window(&mut self, cx: &mut Cx) -> bool {
        let account = self.account().map_or(String::new(), |a| a.name.clone());
        let (saves, reading) = (self.can_back_up(), self.jobs.running(|s| matches!(s, Step::AgainCheck)));
        let Some(mut a) = self.again.take() else { return true };
        let old = a.read.elapsed() >= FRESH;
        let ready = !reading && !old && matches!(&a.check, Some(Ok(c)) if c.can && !c.yes.is_empty() && c.backup.is_some() && same_name(&a.typed, &c.name));
        let (mut close, mut look, mut go, mut backup) = (false, false, false, false);
        let stay = dialog::show(cx.ctx, "Register again", 560.0, |ui| {
            self.head(ui);
            controls::hint(ui, &format!("To the Control4 account \"{account}\""));
            ui.add_space(4.0);
            let c = match &a.check {
                None => { ui.horizontal(|ui| { states::busy(ui); ui.label("Looking whether this can be done. Nothing is changed by that."); }); return }
                Some(Err(e)) => { let (title, text) = trouble(e); states::note(ui, Icon::Error, &format!("{title}. {text}")); return }
                Some(Ok(c)) => c,
            };
            para(ui, "The controller believes it is registered, but its account has no controller. This first unregisters the controller and at once registers it again.");
            para(ui, "Your project is not cleared.");
            for w in &c.warnings { states::note(ui, Icon::Warning, w) }
            ui.add_space(4.0);
            match &c.backup { Some(b) => { controls::row(ui, "Backup", |ui| ui.label(made(b))); } None => states::note(ui, Icon::Backup, "It needs a complete backup of this controller from the last hour.") }
            self.saving_line(ui);
            if !c.can && c.backup.is_some() || !c.can && !c.why_not.is_empty() { states::note(ui, Icon::Warning, no_reason(&c.why_not)) }
            if !c.name.is_empty() && c.backup.is_some() { ui.add_space(4.0); type_it(ui, &c.name, &mut a.typed) }
        }, |ui| {
            let can = matches!(&a.check, Some(Ok(c)) if c.can && c.backup.is_some());
            if can && !old {
                go = controls::button_with(ui, Icon::None, "Register again", controls::Tone::Danger, ready, "Type the name of the controller first").clicked();
            } else {
                if matches!(&a.check, Some(Ok(_))) { controls::button_with(ui, Icon::None, "Register again", controls::Tone::Danger, false, if old { "This is more than two minutes old. Look again" } else { "It cannot be done yet" }); }
                look = controls::button_with(ui, Icon::Refresh, "Look again", controls::Tone::Normal, !reading, "").clicked();
            }
            close = controls::button(ui, Icon::None, "Cancel").clicked();
            if reading { states::busy(ui) }
            if saves && matches!(&a.check, Some(Ok(c)) if c.backup.is_none()) { ui.with_layout(Layout::left_to_right(Align::Center), |ui| backup = controls::button(ui, Icon::Backup, "Back up first").clicked()); }
        });
        self.again = Some(a);
        if look { self.look_again_check(cx) }
        if backup { self.back_up(cx) }
        if go { self.send_again(cx) }
        stay && !close
    }
}

fn wait(unsure: bool) -> Stage { Stage::Wait { since: Instant::now(), next: Instant::now() + Duration::from_secs(1), unsure } }
fn no_reason(t: &str) -> &str { if t.is_empty() { "It cannot be registered now, and OvrC does not say why. Look again in some minutes." } else { t } }
/// "Lake House, 5 min ago, complete". The engine writes the time as the list of backups has it, in the time of this computer.
fn made(b: &Backup) -> String {
    let local = |t: &str| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S").ok()?.and_local_timezone(chrono::Local).earliest().map(|t| t.timestamp_millis());
    let when = b.made.as_i64().or_else(|| local(b.made.as_str()?)).map(ago).or(b.made.as_str().map(str::to_string)).unwrap_or_default();
    [b.name.as_str(), &when, "complete"].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The field for the dealer code. True: save it.
pub(super) fn dealer_code(ui: &mut Ui, code: &mut String, error: Option<&str>, busy: bool) -> bool {
    controls::heading(ui, "Your dealer code");
    para(ui, "It is the number of your company's account at Snap One and Control4. OvrC shows your customers' Control4 accounts only with it. The program could not read it out of OvrC, so please type it once. If nobody in your office has it, ask Control4's dealer support.");
    if let Some(e) = error { states::note(ui, Icon::Error, e) }
    let mut save = false;
    ui.horizontal(|ui| {
        let r = controls::named(controls::start_here(controls::field(ui, code, "", crate::room::scaled(240.0))), "Dealer code");
        let ok = !busy && !code.trim().is_empty();
        save = controls::button_with(ui, Icon::None, "Save", controls::Tone::Primary, ok, "Type the dealer code first").clicked() || ok && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if busy { states::busy(ui) }
    });
    save
}
/// The dealer's Control4 accounts. None is picked beforehand, not even when only one is left.
pub(super) fn accounts(ui: &mut Ui, all: &Kept<Accounts>, find: &mut String, picked: Option<&str>, again: &mut bool) -> Option<String> {
    let c = colors();
    let mut pick = None;
    let Some(a) = &all.now else {
        match &all.error { Some(e) if !all.busy() => { let (title, text) = trouble(e); states::note(ui, Icon::Error, &format!("{title}. {text}")); *again = controls::button(ui, Icon::Refresh, "Try again").clicked() } _ => { ui.horizontal(|ui| { states::busy(ui); ui.label("Reading the Control4 accounts..."); }); } }
        return None;
    };
    let w = ui.available_width();
    crate::room::search(ui, find, "Search by name", w);
    let words: Vec<String> = find.to_lowercase().split_whitespace().map(str::to_string).collect();
    let shown: Vec<&Account> = a.accounts.iter().filter(|x| { let n = x.name.to_lowercase(); words.iter().all(|w| n.contains(w)) }).collect();
    if a.accounts.is_empty() { states::note(ui, Icon::Info, "OvrC shows no Control4 account for this dealer code."); return None }
    egui::ScrollArea::vertical().id_salt("accounts").max_height(crate::room::scaled(138.0)).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for x in &shown {
            // Two with the same name: the end of the number tells them apart.
            let twice = a.accounts.iter().filter(|y| y.name == x.name).count() > 1;
            let end: String = x.id.chars().skip(x.id.chars().count().saturating_sub(4)).collect();
            let name = if x.name.is_empty() { "No name".into() } else { x.name.clone() };
            let name = if twice { format!("{name} (...{end})") } else { name };
            ui.horizontal(|ui| {
                let r = ui.add_enabled(!x.taken, egui::RadioButton::new(picked == Some(x.id.as_str()), &name));
                if r.clicked() { pick = Some(x.id.clone()) }
                if x.taken { controls::hint(ui, "has a controller"); } else if x.of_house { controls::badge(ui, "OvrC has this one for the house", c.info); }
            });
        }
    });
    if shown.is_empty() { controls::hint(ui, "No Control4 account with these words."); }
    if !words.is_empty() && shown.is_empty() || !a.accounts.iter().any(|x| !x.taken) { para(ui, "Is the customer not here? Then OvrC knows no Control4 account for them. A new one is made while a controller is registered to a new account.") }
    pick
}

fn para(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(text).wrap()); }
/// One of the four states: its name, its word, and who said so when.
fn fact(ui: &mut Ui, name: &str, word: &str, ink: egui::Color32, s: &super::shapes::State) {
    ui.horizontal(|ui| {
        let w = crate::room::scaled(104.0);
        for t in [RichText::new(name).color(colors().muted), RichText::new(word).font(body_medium()).color(ink)] { ui.allocate_ui_with_layout(vec2(w, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(w); ui.label(t) }); }
        let from = [s.from.clone(), if s.at > 0 { ago(s.at) } else { String::new() }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
        ui.label(RichText::new(from).font(small()).color(colors().muted));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ovrc::shapes::State;
    #[test]
    fn one_that_was_never_sent_is_not_waited_for() {
        let r = |sent_at, says: &str| Registering { registered: State::default(), done: false, says: says.into(), sent_at };
        assert!(matches!(after(Duration::ZERO, &r(0, "No registration was sent from here.")), Some(Stage::Over(t)) if t.contains("was not sent")));
        assert!(after(Duration::ZERO, &r(5, "OvrC took it.")).is_none());
        assert!(after(Duration::ZERO, &Registering::default()).is_none(), "a reading that failed says nothing");
    }
    #[test]
    fn when_the_backup_was_made() {
        let at = |v: Value| made(&Backup { name: "Lake House".into(), made: v });
        let then = chrono::Local::now() - chrono::Duration::minutes(5);
        assert_eq!(at(json!(then.format("%Y-%m-%dT%H:%M:%S").to_string())), "Lake House, 5 min ago, complete");
        assert_eq!(at(json!("some day")), "Lake House, some day, complete");
    }
    #[test]
    fn when_to_stop_looking() {
        let say = |is: &str, done, says: &str| Registering { registered: State { is: is.into(), ..Default::default() }, done, sent_at: 5, says: says.into() };
        let s = Duration::from_secs;
        assert!(matches!(after(s(5), &say("yes", true, "")), Some(Stage::Done(_))));
        assert!(after(s(5), &say("no", false, "")).is_none() && after(s(179), &say("unknown", false, "")).is_none());
        assert!(matches!(after(s(180), &say("no", false, "")), Some(Stage::Over(t)) if t.contains("Nothing is sent a second time")));
        assert!(matches!(after(s(20), &say("no", true, "The controller refused OvrC.")), Some(Stage::Over(t)) if t == "The controller refused OvrC."));
        // It says yes at the last moment: that counts.
        assert!(matches!(after(s(200), &say("yes", false, "")), Some(Stage::Done(_))));
    }
}
