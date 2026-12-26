//! A question that is answered by typing a name, for what can cut the way to a house.
use super::shapes::same_name;
use egui::{Context, Ui};
use kit::theme::body_medium;
use kit::{Icon, colors, controls, dialog};

pub struct Sure<T> { pub title: String, pub text: String, pub yes: &'static str, pub name: String, pub typed: String, pub about: T }
impl<T> Sure<T> {
    /// `Some` once, with what it was about and the name as it was typed.
    pub fn show(slot: &mut Option<Self>, ctx: &Context) -> Option<(T, String)> {
        let q = slot.as_mut()?;
        let (mut yes, mut no) = (false, false);
        let ready = same_name(&q.typed, &q.name);
        let open = dialog::show(ctx, &q.title.clone(), 440.0, |ui| { ui.add(egui::Label::new(&q.text).wrap()); ui.add_space(6.0); type_it(ui, &q.name, &mut q.typed) }, |ui| {
            yes = controls::button_with(ui, Icon::None, q.yes, controls::Tone::Danger, ready, "Type the name first").clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if yes { return slot.take().map(|q| (q.about, q.typed.trim().to_string())) }
        if no || !open { *slot = None }
        None
    }
}
/// The name, and the field for it.
pub fn type_it(ui: &mut Ui, name: &str, typed: &mut String) {
    ui.horizontal_wrapped(|ui| { ui.label("Type its name to go on:"); ui.label(egui::RichText::new(name).font(body_medium()).color(colors().strong)); });
    controls::named(controls::start_here(controls::field(ui, typed, "", 0.0)), "Its name");
}
