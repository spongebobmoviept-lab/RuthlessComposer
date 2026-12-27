//! Menus: the right-click menu and its rows. The same row is used in the menu bar.
use crate::icon::Icon;
use crate::theme::{body, colors, sizes, small};
use egui::{CornerRadius, Response, Sense, Ui, pos2, vec2};

/// The right-click menu of a widget.
pub fn context(r: &Response, add: impl FnOnce(&mut Ui)) { r.context_menu(|ui| { ui.set_min_width(200.0); ui.spacing_mut().item_spacing.y = 1.0; tall(ui, add) }); }
/// The lines of a menu that may be higher than the window: then it scrolls, and nothing of it is out of reach. For menus
/// that a page opens itself; the ones of this file do it already.
pub fn tall<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let most = (ui.ctx().content_rect().height() - 24.0).max(80.0);
    // The room is said anew in every frame, so that a menu that grows while it is open grows on the screen too.
    ui.set_max_height(most);
    egui::ScrollArea::vertical().max_height(most).show(ui, add).inner
}
/// A button that opens a menu under it.
pub fn button(ui: &mut Ui, icon: Icon, text: &str, add: impl FnOnce(&mut Ui)) {
    let r = crate::controls::button(ui, icon, text);
    egui::Popup::menu(&r).show(|ui| { ui.set_min_width(200.0); ui.spacing_mut().item_spacing.y = 1.0; tall(ui, add) });
}
/// One line of a menu: `if menu::item(ui, Icon::Rename, "Rename...", "F2").clicked() { .. }`.
/// The menu closes by itself. The key is written as for a PC ("Del", "Enter"); on a Mac the line shows its name there.
pub fn item(ui: &mut Ui, icon: Icon, text: &str, shortcut: &str) -> Response { item_with(ui, icon, text, shortcut, None, "") }
/// Removes or overwrites: written in the danger colour.
pub fn danger(ui: &mut Ui, icon: Icon, text: &str, shortcut: &str) -> Response { line(ui, icon, text, shortcut, None, "", true, None) }
/// `checked` shows a check mark; a `why` that is not empty switches the line off and is its tooltip.
pub fn item_with(ui: &mut Ui, icon: Icon, text: &str, shortcut: &str, checked: Option<bool>, why: &str) -> Response { line(ui, icon, text, shortcut, checked, why, false, None) }
/// Something to switch on and off, several in a row: the menu stays open. For a menu that closes with a click beside it
/// (`PopupCloseBehavior::CloseOnClickOutside`).
pub fn check(ui: &mut Ui, text: &str, on: bool) -> Response { draw(ui, Icon::None, text, "", Some(on), "", false, None) }
/// The same with one letter underlined, the one that picks this line while the menu is open. The key is for the caller.
pub fn item_letter(ui: &mut Ui, icon: Icon, text: &str, shortcut: &str, checked: Option<bool>, why: &str, letter: Option<char>) -> Response { line(ui, icon, text, shortcut, checked, why, false, letter) }
/// A text with its first `letter` underlined.
pub fn underlined(text: &str, letter: Option<char>, ink: egui::Color32) -> egui::text::LayoutJob {
    let plain = egui::TextFormat::simple(body(), ink);
    let mut j = egui::text::LayoutJob::default();
    let at = letter.and_then(|l| text.char_indices().find(|(_, c)| c.eq_ignore_ascii_case(&l)).map(|(i, c)| (i, i + c.len_utf8())));
    match at {
        Some((a, b)) => { if a > 0 { j.append(&text[..a], 0.0, plain.clone()) } j.append(&text[a..b], 0.0, egui::TextFormat { underline: egui::Stroke::new(1.0, ink), ..plain.clone() }); if b < text.len() { j.append(&text[b..], 0.0, plain) } }
        None => j.append(text, 0.0, plain),
    }
    j.wrap.max_width = f32::INFINITY;
    j
}
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut Ui, icon: Icon, text: &str, shortcut: &str, checked: Option<bool>, why: &str, danger: bool, letter: Option<char>) -> Response {
    let resp = draw(ui, icon, text, shortcut, checked, why, danger, letter);
    if resp.clicked() { ui.close() }
    resp
}
#[allow(clippy::too_many_arguments)]
fn draw(ui: &mut Ui, icon: Icon, text: &str, shortcut: &str, checked: Option<bool>, why: &str, danger: bool, letter: Option<char>) -> Response {
    let (c, z) = (colors(), sizes());
    let on = why.is_empty();
    let ink = if !on { c.faint } else if danger { c.danger } else { c.text };
    let g = ui.painter().layout_job(underlined(text, letter, ink));
    let s = ui.painter().layout_no_wrap(crate::keys::shown(ui.ctx(), shortcut), small(), c.faint);
    let w = (g.size().x + s.size().x + 60.0).max(room(ui));
    let (r, resp) = ui.allocate_exact_size(vec2(w, z.row + 2.0), if on { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| match checked { Some(k) => egui::WidgetInfo::selected(egui::Role::MenuItemCheckBox, on, k, text), None => egui::WidgetInfo::labeled(egui::Role::MenuItem, on, text) });
    if on && (resp.hovered() || resp.has_focus()) { ui.painter().rect_filled(r, CornerRadius::same(4), if danger { c.danger_soft } else { c.press }); }
    let icon = if checked == Some(true) { Icon::Check } else { icon };
    icon.paint(ui.painter(), pos2(r.left() + 15.0, r.center().y), z.icon - 1.0, if checked == Some(true) { c.accent_hover } else if on && !danger { c.muted } else { ink });
    ui.painter().galley(pos2(r.left() + 30.0, r.center().y - g.size().y / 2.0), g, ink);
    ui.painter().galley(pos2(r.right() - 10.0 - s.size().x, r.center().y - s.size().y / 2.0), s, c.faint);
    if on { resp } else { resp.on_hover_text(why) }
}
/// A shortcut as it stands on the keyboard: `Ctrl+,` on Linux and Windows, `⌘,` on a Mac.
///
/// This is the one place the program turns a shortcut into its on-screen form, so the Ctrl/Cmd wording lives
/// here only. Shortcuts are defined with [`egui::Modifiers::COMMAND`] (the commands in `app/src/app.rs` and the
/// page crates), which egui presses with Cmd on a Mac and Ctrl on Linux and Windows; `format_shortcut` renders
/// them to match, keyed off the running system. A Windows port needs no new arm here: Windows is Ctrl, like Linux.
pub fn keys(ctx: &egui::Context, s: &egui::KeyboardShortcut) -> String { crate::keys::shown(ctx, &ctx.format_shortcut(s).replace("Comma", ",").replace("Slash", "/")) }
/// A line between groups.
pub fn separator(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(room(ui), 7.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, egui::Stroke::new(1.0, colors().line));
}
/// A menu inside a menu.
pub fn sub(ui: &mut Ui, text: &str, add: impl FnOnce(&mut Ui)) { ui.menu_button((egui::Atom::custom(egui::IdSalt::new("indent"), vec2(24.0, 0.0)), text), |ui| { ui.set_min_width(180.0); ui.spacing_mut().item_spacing.y = 1.0; tall(ui, add) }); }
/// The same, and whether the keyboard stands on it: then the right arrow goes into it.
pub fn sub_line(ui: &mut Ui, text: &str, add: impl FnOnce(&mut Ui)) -> bool { ui.menu_button((egui::Atom::custom(egui::IdSalt::new("indent"), vec2(24.0, 0.0)), text), |ui| { ui.set_min_width(180.0); ui.spacing_mut().item_spacing.y = 1.0; tall(ui, add) }).response.has_focus() }
/// The width of the menu. While egui measures a new menu there is none yet: the longest line decides.
fn room(ui: &Ui) -> f32 { if ui.is_sizing_pass() { ui.min_rect().width() } else { ui.available_width() } }
