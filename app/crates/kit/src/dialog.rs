//! Dialogs and questions.
use crate::controls::{Tone, button_with, field, hint, named};
use crate::say::same_name;
use crate::icon::Icon;
use crate::theme::{colors, semibold, sizes};
use egui::{Align, Context, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Modal, RichText, Stroke, Ui, vec2};

/// Show a dialog. `body` draws the content, `buttons` the row at the bottom, from the right edge
/// inwards (main button first). Returns false when it should close: the X in its corner, or Esc. A click beside it does
/// nothing, so what was typed or chosen in it is not lost.
///
/// ```ignore
/// if self.adding && !dialog::show(ui.ctx(), "Add room", 420.0, |ui| self.form(ui), |ui| { .. }) { self.adding = false }
/// ```
pub fn show(ctx: &Context, title: &str, width: f32, body: impl FnOnce(&mut Ui), buttons: impl FnOnce(&mut Ui)) -> bool {
    let (c, z) = (colors(), sizes());
    let room = ctx.content_rect().height() - 180.0;
    let r = Modal::new(Id::unique(("dialog", title))).backdrop_color(c.shade).frame(Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line_strong)).corner_radius(CornerRadius::same(10)).shadow(ctx.global_style().visuals.window_shadow)).show(ctx, |ui| {
        ui.set_width(width);
        Frame::new().inner_margin(Margin { left: 18, right: 10, top: 12, bottom: 4 }).show(ui, |ui| ui.horizontal(|ui| {
            ui.label(RichText::new(title).font(FontId::new(z.title, semibold())).color(c.strong));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| crate::controls::icon_button(ui, Icon::Close, "Close").clicked()).inner
        }).inner).inner | {
            Frame::new().inner_margin(Margin { left: 18, right: 18, top: 4, bottom: 12 }).show(ui, |ui| egui::ScrollArea::vertical().max_height(room.max(120.0)).auto_shrink([false, true]).show(ui, body));
            Frame::new().fill(c.pane).corner_radius(CornerRadius { sw: 10, se: 10, nw: 0, ne: 0 }).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), z.control), Layout::right_to_left(Align::Center), buttons);
            });
            false
        }
    });
    // Not `Modal::should_close`: that one also closes on a click beside the window.
    let esc = r.is_top_modal && !r.any_popup_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    !(r.inner || r.response.should_close() || esc)
}

/// "Type Lake House to go on" and the field for it, for a window that asks more than [`Ask::typed`] does. It says when what
/// is typed is another name. Whether it fits: `same_name(typed, name)`.
pub fn type_name(ui: &mut Ui, name: &str, typed: &mut String) -> egui::Response {
    ui.horizontal_wrapped(|ui| { ui.spacing_mut().item_spacing.x = 4.0; ui.label("Type"); ui.label(RichText::new(name).font(crate::theme::body_medium()).color(colors().strong)); ui.label("to go on. Capitals do not matter."); });
    let r = named(field(ui, typed, "", 0.0), "Its name");
    let (t, n) = (typed.trim().to_lowercase(), name.trim().to_lowercase());
    if !n.starts_with(&t) { ui.colored_label(colors().warn, "That is not its name."); } else { hint(ui, " "); }
    r
}

/// A question that waits for an answer. Keep `Option<Ask<T>>` in your area; `T` says what it was
/// about.
///
/// ```ignore
/// self.ask = Some(Ask::danger("Remove room", format!("Remove \"{name}\" and the {n} devices in it? This cannot be undone."), "Remove", Todo::Remove(id)));
/// if let Some((todo, _)) = Ask::show(&mut self.ask, ui.ctx()) { .. }
/// ```
pub struct Ask<T> { title: String, text: String, yes: String, danger: bool, input: Option<String>, /** What has to be typed before it can be said yes. */ name: Option<String>, about: T, fresh: bool }
impl<T> Ask<T> {
    pub fn new(title: impl Into<String>, text: impl Into<String>, yes: impl Into<String>, about: T) -> Self { Ask { title: title.into(), text: text.into(), yes: yes.into(), danger: false, input: None, name: None, about, fresh: true } }
    /// For what removes, overwrites or restarts. Say what will be lost.
    pub fn danger(title: impl Into<String>, text: impl Into<String>, yes: impl Into<String>, about: T) -> Self { Ask { danger: true, ..Ask::new(title, text, yes, about) } }
    /// Asks for one line of text.
    pub fn text(title: impl Into<String>, label: impl Into<String>, start: impl Into<String>, yes: impl Into<String>, about: T) -> Self { Ask { input: Some(start.into()), ..Ask::new(title, label, yes, about) } }
    /// For what cannot be taken back: the name of the thing has to be typed. Capitals and spaces around it do not matter,
    /// see [`crate::same_name`]. A thing without a name asks for the word on the button instead.
    pub fn typed(title: impl Into<String>, text: impl Into<String>, name: impl Into<String>, yes: impl Into<String>, about: T) -> Self {
        let (name, yes) = (name.into(), yes.into());
        Ask { input: Some(String::new()), name: Some(if name.trim().is_empty() { yes.trim_end_matches('.').to_string() } else { name }), ..Ask::danger(title, text, yes, about) }
    }
    /// Draws the question. `Some` once, with what it was about and the text typed, when the answer is yes.
    pub fn show(slot: &mut Option<Self>, ctx: &Context) -> Option<(T, String)> {
        let ask = slot.as_mut()?;
        let (mut yes, mut no) = (false, false);
        let ready = ask.input.as_ref().is_none_or(|t| match &ask.name { Some(n) => same_name(t, n), None => !t.trim().is_empty() });
        let open = show(ctx, &ask.title.clone(), 420.0, |ui| {
            ui.label(&ask.text);
            if let (Some(t), Some(n)) = (&mut ask.input, &ask.name) {
                ui.add_space(6.0);
                let r = type_name(ui, n, t);
                if ask.fresh { r.request_focus() }
            } else if let Some(t) = &mut ask.input {
                ui.add_space(4.0);
                let r = field(ui, t, "", 0.0);
                r.ctx.accesskit_node_builder(r.id, |b| b.set_label(ask.text.clone()));
                if ask.fresh {
                    r.request_focus();
                    let mut st = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(t.chars().count()))));
                    st.store(ui.ctx(), r.id);
                }
            }
        }, |ui| {
            yes = button_with(ui, Icon::None, &ask.yes, if ask.danger { Tone::Danger } else { Tone::Primary }, ready, if ask.name.is_some() { "Type the name first" } else { "Type something first" }).clicked();
            no = button_with(ui, Icon::None, "Cancel", Tone::Normal, true, "").clicked();
        });
        // Enter says yes, except where something would be lost.
        yes |= ready && !ask.danger && !ask.fresh && !no && open && ctx.input(|i| i.key_pressed(Key::Enter));
        ask.fresh = false;
        if yes { let a = slot.take()?; return Some((a.about, a.input.unwrap_or_default().trim().to_string())) }
        if no || !open { *slot = None }
        None
    }
}
