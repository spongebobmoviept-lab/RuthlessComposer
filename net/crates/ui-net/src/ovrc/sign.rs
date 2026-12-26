//! Signing in to OvrC with email and password, and the code. When OvrC lets only a web browser in, this
//! page says so and has a link to OvrC's own page: there is no way to carry a sign-in over from there that
//! somebody who is no programmer could go. Which card stands here is what the engine says is wanted (`Status::step`). Nothing secret
//! stays here after it was sent; keeping it is the engine's work, in the password store of the computer.
use super::shapes::Status;
use area::{AreaError, Cx, Jobs, Value, json};
use egui::{Key, Ui};
use kit::{Icon, controls, scroll, states};

const PAGE: &str = "https://app.ovrc.com/";
/// The settings remember that somebody does not want to stay signed in.
const FORGET: &str = "net.ovrc_do_not_keep";
#[derive(Clone, Copy, PartialEq)]
enum Way { Password, Code, NewCode, Again }

#[derive(Default)]
pub struct Sign {
    /// Nothing: the one that the engine knows.
    email: Option<String>,
    password: String,
    code: String,
    /// How the code came, once one was sent.
    how: Option<String>,
    /// The first card, whatever the engine waits for.
    other: bool,
    /// OvrC did not let this program sign in. Nothing else shows the link to OvrC's own page: not a wrong
    /// password, and not a network that is away.
    browser: bool,
    jobs: Jobs<Way>,
    error: Option<String>,
}

/// The error, and what OvrC itself says to it.
fn told(e: &AreaError) -> String {
    let more = e.detail.as_ref().and_then(|d| d["ovrc_says"].as_str()).filter(|t| !t.is_empty() && !e.message.contains(t));
    more.map_or(e.message.clone(), |t| format!("{} OvrC says: \"{t}\"", e.message))
}

impl Sign {
    /// What the engine says after a step of the sign-in. After one that failed it has to be asked: that is `Err`.
    pub fn done(&mut self, cx: &Cx) -> Option<Result<Value, ()>> {
        let mut out = None;
        for (way, r) in self.jobs.done() {
            match r {
                Ok(v) if v["signed_in"] == true => { *self = Sign::default(); out = Some(Ok(v)) }
                Ok(v) => {
                    if way == Way::NewCode { cx.ok("A new code is on its way") }
                    if let Some(h) = v["how"].as_str() { self.how = Some(h.into()) }
                    self.other = false;
                    if v["step"].is_null() { self.error = Some("OvrC did not sign you in. Look at the email and the password, and try again.".into()) }
                    out = Some(Ok(v))
                }
                Err(e) => {
                    self.browser = matches!(e.code.as_str(), "browser_wanted" | "key_not_found");
                    self.error = Some(told(&e));
                    out = Some(Err(()))
                }
            }
        }
        out
    }
    fn send(&mut self, cx: &Cx, way: Way, op: &str, args: Value) { self.error = None; self.jobs.start(way, cx.run("ovrc", op, args)) }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, status: &Status) {
        let busy = self.jobs.any();
        let step = if self.other { "" } else { status.step.as_str() };
        scroll(ui, "ovrc sign in", |ui| {
            let all = ui.available_width();
            let wide = (all - 24.0).min(crate::room::scaled(500.0));
            ui.add_space(18.0);
            ui.horizontal_top(|ui| {
                ui.add_space(((all - wide) / 2.0 - ui.spacing().item_spacing.x).max(0.0));
                ui.vertical(|ui| {
                    ui.set_width(wide);
                    kit::signin::heading(ui, Icon::Cloud, "Sign in to OvrC");
                    if step.is_empty() { kit::signin::intro(ui, "See your customers and their devices, restart a device or an outlet, and register controllers, without driving there."); }
                    // The code card says it itself.
                    if self.error.is_none() && !self.other && step != "code" && !status.why.is_empty() { ui.add_space(4.0); states::note(ui, Icon::Warning, &status.why) }
                    if let Some(e) = &self.error { ui.add_space(4.0); states::note(ui, Icon::Error, e) }
                    ui.add_space(6.0);
                    match step {
                        "code" => self.code(ui, cx, busy),
                        "terms" | "other" | "again" => self.once_more(ui, cx, step, busy, status.browser_only),
                        _ => {
                            self.with_password(ui, cx, status, busy);
                            if self.other && !status.step.is_empty() && controls::link(ui, "Back").clicked() { (self.other, self.error) = (false, None); self.password.clear() }
                        }
                    }
                });
            });
        });
    }
    fn with_password(&mut self, ui: &mut Ui, cx: &mut Cx, status: &Status, busy: bool) {
        // Another account does not begin with the name of this one.
        let mut email = self.email.clone().unwrap_or_else(|| if self.other { String::new() } else { status.user.clone() });
        let mut keep = !cx.settings.flag(FORGET);
        let about = if !status.store { "This computer has no password store the program can use, so you stay signed in only until the program closes." }
            else if !keep { "You sign in again when the program was closed." }
            else if status.store_is == "file" { "Your sign-in is kept in a private file on this computer, because its password store keeps nothing." }
            else { "Your sign-in is kept in the password store of this computer." };
        let out = kit::signin::SignIn::new(kit::signin::Field::new(&mut email, "Email"), kit::signin::Field::new(&mut self.password, "Password"))
            .keep(status.store.then_some(&mut keep))
            .hint(about)
            .busy(busy)
            .why("Type your OvrC email and password first")
            // Only when OvrC lets nothing but a web browser in: the one quiet way out.
            .link(if self.browser { "Open OvrC in the browser" } else { "" })
            .show(ui);
        if out.email.changed() { self.email = Some(email.clone()) }
        if out.keep_changed { cx.settings.set(FORGET, !keep) }
        if out.link_clicked { ui.ctx().open_url(egui::OpenUrl::new_tab(PAGE)) }
        if out.go {
            let password = forget(ui, &out.password, &mut self.password);
            self.email = Some(email.trim().to_string());
            self.send(cx, Way::Password, "sign_in", json!({ "email": email.trim(), "password": password, "keep": keep }));
        }
    }
    /// Only the code: the password is never asked for again here.
    fn code(&mut self, ui: &mut Ui, cx: &Cx, busy: bool) {
        controls::card(ui, "", |ui| {
            let sent = self.how.is_some();
            let how = self.how.as_deref().filter(|h| !h.is_empty()).unwrap_or(if sent { "OvrC has sent you a code." } else { "OvrC wants a code to go on." });
            ui.add(egui::Label::new(how).wrap());
            let r = controls::row(ui, "Code", |ui| controls::named(controls::start_here(controls::field(ui, &mut self.code, "", 0.0)), "Code"));
            let ok = !busy && !self.code.trim().is_empty();
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            under(ui, |ui| {
                let tone = |main| if main { controls::Tone::Primary } else { controls::Tone::Normal };
                if controls::button_with(ui, Icon::Login, "Sign in", tone(sent || ok), ok, "Type the code first").clicked() || enter && ok {
                    let code = forget(ui, &r, &mut self.code);
                    self.send(cx, Way::Code, "sign_in_code", json!({ "code_secret": code.trim() }));
                }
                if controls::button_with(ui, Icon::Refresh, if sent { "Send a new code" } else { "Send me the code" }, tone(!sent && !ok), !busy, "").clicked() { self.send(cx, Way::NewCode, "sign_in_code", json!({ "again": true })) }
                if busy { states::busy(ui) }
            });
        });
        self.another(ui, busy);
    }
    /// OvrC wants something on its own page, or did not answer when the program signed in again.
    fn once_more(&mut self, ui: &mut Ui, cx: &Cx, step: &str, busy: bool, browser: bool) {
        ui.horizontal(|ui| {
            let page = step != "again";
            if page && controls::primary(ui, Icon::Jump, "Open OvrC").clicked() { cx.ctx.open_url(egui::OpenUrl::new_tab(PAGE)) }
            if controls::button_with(ui, Icon::Login, "Sign in again", if page { controls::Tone::Normal } else { controls::Tone::Primary }, !busy, "").clicked() { self.send(cx, Way::Again, "sign_in", json!({ "again": true })) }
            if busy { states::busy(ui) }
        });
        if self.browser || browser { page(ui) }
        self.another(ui, busy);
    }
    /// It signs nobody out: what is kept stays until somebody else has signed in.
    fn another(&mut self, ui: &mut Ui, busy: bool) {
        ui.add_space(6.0);
        if controls::link(ui, "Use another account").clicked() && !busy { (self.other, self.error, self.email) = (true, None, None); self.code.clear() }
    }
}

/// The one quiet link, for when OvrC lets only a web browser in.
fn page(ui: &mut Ui) { ui.add_space(6.0); if controls::link(ui, "Open OvrC in the browser").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(PAGE)) } }

/// Under the fields of a card, where they begin.
fn under(ui: &mut Ui, add: impl FnOnce(&mut Ui)) { ui.horizontal(|ui| { ui.add_space(150.0 + ui.spacing().item_spacing.x); ui.vertical(|ui| ui.horizontal(add)) }); }

/// Take a secret out of its field, and out of what the field remembers for Ctrl+Z.
fn forget(ui: &Ui, field: &egui::Response, text: &mut String) -> String {
    if let Some(mut s) = egui::text_edit::TextEditState::load(ui.ctx(), field.id) { s.clear_undoer(); s.store(ui.ctx(), field.id) }
    std::mem::take(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_ovrc_says_stands_there_once() {
        let e = |says: Value| AreaError::new(401, "sign_in_refused", "OvrC did not accept this.").with_detail(json!({ "ovrc_says": says }));
        assert_eq!(told(&e(json!("Locked."))), "OvrC did not accept this. OvrC says: \"Locked.\"");
        assert_eq!(told(&e(Value::Null)), "OvrC did not accept this.");
    }
}
