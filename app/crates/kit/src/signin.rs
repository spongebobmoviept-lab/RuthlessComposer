//! One sign-in form, shared by every place in the program that signs a person in with an email and a
//! password, so they all look the same. The dealer account and OvrC use it today. Only the look lives
//! here: what a sign-in does, and the steps that may follow it, stay with the caller. The caller reads
//! the fields back and acts; this form keeps no behaviour of its own.
use crate::controls::{self, Tone};
use crate::icon::Icon;
use crate::states;
use crate::theme::{colors, semibold, sizes, small};
use egui::{FontId, Key, Response, RichText, Ui};

/// The label of the "stay signed in" switch, the same wherever somebody signs in.
pub const KEEP: &str = "Keep me signed in on this computer";

/// The heading of a sign-in page: an icon and a title, like "Sign in to OvrC".
pub fn heading(ui: &mut Ui, icon: Icon, title: &str) {
    ui.horizontal(|ui| {
        icon.show_with(ui, 26.0, colors().accent);
        // In a narrow pane it goes on in a second line: it would make the whole form wider than its place.
        ui.add(egui::Label::new(RichText::new(title).font(FontId::new(sizes().font + 6.0, semibold())).color(colors().strong)).wrap());
    });
}
/// A line or two of quiet text under the heading, saying what this sign-in is for.
pub fn intro(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(colors().muted)).wrap());
}

/// One field of the form: the value it edits, the words shown while it is empty, and the name tests and
/// screen readers know it by.
pub struct Field<'a> {
    pub value: &'a mut String,
    pub hint: &'a str,
    pub name: &'a str,
}
impl<'a> Field<'a> {
    /// A field with no placeholder.
    pub fn new(value: &'a mut String, name: &'a str) -> Self { Field { value, hint: "", name } }
    /// Words shown while the field is empty.
    pub fn hint(mut self, hint: &'a str) -> Self { self.hint = hint; self }
}

/// What the caller gets back after the form is drawn.
pub struct Signed {
    /// The Sign in button was pressed, or Enter in a form that is filled in and may be sent.
    pub go: bool,
    /// The "stay signed in" switch was just turned on or off.
    pub keep_changed: bool,
    /// The link under the form was clicked.
    pub link_clicked: bool,
    pub email: Response,
    pub password: Response,
}

/// The email-and-password form. Build it, then [`SignIn::show`].
#[must_use = "call show() to draw the form"]
pub struct SignIn<'a> {
    email: Field<'a>,
    password: Field<'a>,
    keep: Option<&'a mut bool>,
    hint: &'a str,
    error: &'a str,
    busy: bool,
    enabled: bool,
    why: &'a str,
    button: &'a str,
    link: &'a str,
}
impl<'a> SignIn<'a> {
    pub fn new(email: Field<'a>, password: Field<'a>) -> Self {
        SignIn { email, password, keep: None, hint: "", error: "", busy: false, enabled: true, why: "Type the email and the password first", button: "Sign in", link: "" }
    }
    /// Show the "stay signed in on this computer" switch, bound to `keep`. `None`: no switch.
    pub fn keep(mut self, keep: Option<&'a mut bool>) -> Self { self.keep = keep; self }
    /// A quiet line under the fields: how long a sign-in lasts, where it is kept. Empty: none.
    pub fn hint(mut self, t: &'a str) -> Self { self.hint = t; self }
    /// A red error line above the fields. Empty: none.
    pub fn error(mut self, t: &'a str) -> Self { self.error = t; self }
    /// Something runs: the button is off, and a spinner turns beside it.
    pub fn busy(mut self, b: bool) -> Self { self.busy = b; self }
    /// An extra gate besides both fields being filled in. `false` keeps the button off.
    pub fn enabled(mut self, b: bool) -> Self { self.enabled = b; self }
    /// The tooltip on the button while it is off.
    pub fn why(mut self, t: &'a str) -> Self { self.why = t; self }
    /// The button's words. "Sign in" by default.
    pub fn button(mut self, t: &'a str) -> Self { self.button = t; self }
    /// A quiet link under the form (OvrC's "Open OvrC in the browser"). Empty: none.
    pub fn link(mut self, t: &'a str) -> Self { self.link = t; self }

    pub fn show(self, ui: &mut Ui) -> Signed {
        let SignIn { email, password, keep, hint, error, busy, enabled, why, button, link } = self;
        if !error.is_empty() { states::note(ui, Icon::Error, error); ui.add_space(4.0); }
        let mut keep_changed = false;
        let mut go = false;
        // The fields keep the program's label-on-the-left rows, like the settings pages. The switch, the
        // quiet line and the button go full width below them, so the form never crowds a narrow panel.
        let (email, password) = controls::card(ui, "", |ui| {
            let a = line(ui, "Email", |ui| controls::named(controls::field(ui, email.value, email.hint, 0.0), email.name));
            let b = line(ui, "Password", |ui| controls::named(controls::password(ui, password.value, password.hint, 0.0), password.name));
            if let Some(k) = keep {
                ui.add_space(2.0);
                if controls::switch(ui, k, KEEP).changed() { keep_changed = true }
            }
            if !hint.is_empty() { ui.add(egui::Label::new(RichText::new(hint).font(small()).color(colors().muted)).wrap()); }
            let valid = email.value.contains('@') && !password.value.is_empty();
            let on = valid && enabled && !busy;
            let enter = [&a, &b].iter().any(|r| r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if (controls::button_with(ui, Icon::Login, button, Tone::Primary, on, why).clicked() || enter) && on { go = true }
                if busy { states::busy(ui); }
            });
            (a, b)
        });
        let mut link_clicked = false;
        if !link.is_empty() { ui.add_space(6.0); link_clicked = controls::link(ui, link).clicked(); }
        Signed { go, keep_changed, link_clicked, email, password }
    }
}

/// A row of the form. In a narrow panel the word stands above the box, so the whole address is in sight.
fn line<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    if ui.available_width() >= 340.0 { return controls::row(ui, label, add) }
    ui.label(RichText::new(label).font(small()).color(colors().muted));
    ui.push_id(label, add).inner
}
