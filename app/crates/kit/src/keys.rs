//! The one table of shortcuts. The program fills it from its commands in every frame ([`know`]); every button of the kit
//! that has the name of a command then shows its key when the pointer rests on it, so that one learns them on the way.
//!
//! ```ignore
//! keys::tip(some_response, "system.rename")      // a button with another name than its command
//! ```
use egui::{Context, Id, Response, RichText};
use std::collections::HashMap;
use std::sync::Arc;

/// One command: its id, its title, and its key as it stands on the keyboard ("Ctrl+R").
#[derive(Clone, Debug, PartialEq)]
pub struct Key { pub id: String, pub title: String, pub keys: String }

#[derive(Default)]
struct Known { all: Vec<Key>, by_id: HashMap<String, String>, /** Empty when two commands of one name have different keys. */ by_title: HashMap<String, String> }

/// "Rename..." and "rename" are the same.
fn plain(t: &str) -> String { t.trim().trim_end_matches(['.', '\u{2026}']).trim_end().to_lowercase() }
fn at() -> Id { Id::unique("kit.keys") }
fn known(ctx: &Context) -> Option<Arc<Known>> { ctx.data(|d| d.get_temp(at())) }

/// What can be done now, and with which key. Commands without a key are left out.
pub fn know(ctx: &Context, all: impl IntoIterator<Item = Key>) {
    let all: Vec<Key> = all.into_iter().map(|k| Key { keys: shown(ctx, &k.keys), ..k }).filter(|k| !k.keys.is_empty()).collect();
    if known(ctx).is_some_and(|k| k.all == all) { return }
    let mut k = Known::default();
    for x in &all {
        k.by_id.insert(x.id.clone(), x.keys.clone());
        k.by_title.entry(plain(&x.title)).and_modify(|o| if *o != x.keys { o.clear() }).or_insert_with(|| x.keys.clone());
    }
    k.all = all;
    ctx.data_mut(|d| d.insert_temp(at(), Arc::new(k)));
}
/// The key of a command, by its id or by its title.
pub fn of(ctx: &Context, what: &str) -> Option<String> { let k = known(ctx)?; k.by_id.get(what).or_else(|| k.by_title.get(&plain(what))).filter(|s| !s.is_empty()).cloned() }
/// Show the key of a command when the pointer rests here.
pub fn tip(r: Response, id: &str) -> Response { match r.hovered().then(|| of(&r.ctx, id)).flatten() { Some(k) => r.on_hover_ui(|ui| line(ui, &k)), None => r } }
pub(crate) fn line(ui: &mut egui::Ui, keys: &str) { ui.horizontal(|ui| { crate::controls::hint(ui, "Key"); ui.label(RichText::new(keys).font(crate::theme::body_medium()).color(crate::colors().strong)); }); }
/// For the buttons of the kit: a tooltip and the key, whichever there is. In a window of its own a button "Open" is not the
/// "Open" of the menu, and the keys do not work there: nothing is shown then.
pub(crate) fn button(r: Response, name: &str, tip: &str) -> Response {
    let keys = r.hovered().then(|| of(&r.ctx, name)).flatten().filter(|k| !tip.contains(k.as_str()) && r.ctx.memory(|m| m.top_modal_layer().is_none()));
    match (tip.is_empty(), keys) { (true, None) => r, (false, None) => r.on_hover_text(tip), (_, Some(k)) => r.on_hover_ui(|ui| { if !tip.is_empty() { ui.label(tip); } line(ui, &k) }) }
}
/// This widget makes something of its own of Backspace while it has the keyboard (a terminal, the remote control). On a Mac
/// that key deletes what is selected when nobody types; here it stays what it is. Say it in every frame.
pub fn takes_backspace(ctx: &Context, id: Id) { ctx.data_mut(|d| { d.insert_temp(Id::unique("kit.keys.backspace"), id); }) }
/// Whether such a widget has the keyboard now.
pub fn backspace_taken(ctx: &Context) -> bool { let id = ctx.data(|d| d.get_temp::<Id>(Id::unique("kit.keys.backspace"))); id.is_some() && ctx.memory(|m| m.focused()) == id }
/// A text that names keys, with the names they have on this computer: on a Mac Cmd, Option, Return and Delete. Every text
/// of the program that names a key goes through here (app/tests/key_names.rs looks after that).
pub fn named(text: &str) -> String { if cfg!(target_os = "macos") { on_mac(text) } else { text.to_string() } }
/// The key of a line in a menu, as [`named`] says it. A Mac has no Insert key: nothing stands there then.
pub fn shown(ctx: &Context, keys: &str) -> String { if ctx.os().is_mac() { shown_on_mac(keys) } else { keys.to_string() } }
/// The word for ending the program.
pub fn quit() -> &'static str { if cfg!(target_os = "macos") { "Quit" } else { "Exit" } }
/// What is written on the keys of a Mac. The key above Return is called Delete there; `mac_keys.rs` of the program makes it
/// delete what is selected.
const MAC: [(&str, &str); 5] = [("Ctrl", "Cmd"), ("Alt", "Option"), ("Enter", "Return"), ("Backspace", "Delete"), ("Del", "Delete")];
/// Whole words only: "Alternative" and "Delay" stay.
fn on_mac(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    while !rest.is_empty() {
        let word = rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len());
        out.push_str(MAC.iter().find(|m| m.0 == &rest[..word]).map_or(&rest[..word], |m| m.1));
        rest = &rest[word..];
        let gap = rest.find(char::is_alphanumeric).unwrap_or(rest.len());
        out.push_str(&rest[..gap]);
        rest = &rest[gap..];
    }
    out
}
fn shown_on_mac(keys: &str) -> String { if matches!(keys, "Ins" | "Insert") { String::new() } else { on_mac(keys) } }
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_have_the_names_of_a_mac() {
        for (pc, mac) in [
            ("Shift or Ctrl selects several, Ctrl+A all (Alt+Up)", "Shift or Cmd selects several, Cmd+A all (Option+Up)"),
            ("arrows, Enter, Backspace, digits", "arrows, Return, Delete, digits"), ("Del", "Delete"), ("Shift+Enter", "Shift+Return"),
            ("Delay, Alternative, Entered, Ctrls", "Delay, Alternative, Entered, Ctrls"), ("", ""), (" \u{e4}Enter Enter\u{2026}", " \u{e4}Enter Return\u{2026}"),
        ] {
            assert_eq!(on_mac(pc), mac);
            assert_eq!(on_mac(mac), mac, "a second time changes nothing");
        }
        assert_eq!(["Ins", "Del", "F2", "\u{2318}Enter"].map(shown_on_mac), ["", "Delete", "F2", "\u{2318}Return"]);
    }
    #[test]
    fn backspace_belongs_to_the_widget_that_has_the_keyboard() {
        let ctx = Context::default();
        let [a, b] = ["a", "b"].map(Id::unique);
        assert!(!backspace_taken(&ctx));
        takes_backspace(&ctx, a);
        assert!(!backspace_taken(&ctx), "nothing has the keyboard");
        for (id, taken) in [(a, true), (b, false)] { ctx.memory_mut(|m| m.request_focus(id)); assert_eq!(backspace_taken(&ctx), taken) }
    }
    #[test]
    fn elsewhere_nothing_changes() {
        for os in [egui::os::OperatingSystem::Nix, egui::os::OperatingSystem::Windows] {
            let ctx = Context::default();
            ctx.set_os(os);
            for t in ["Ctrl+Alt+Del", "Ins", "Enter", "Backspace"] { assert_eq!(shown(&ctx, t), t) }
            know(&ctx, [Key { id: "x".into(), title: "X".into(), keys: "Del".into() }]);
            assert_eq!(of(&ctx, "x").as_deref(), Some("Del"));
        }
        if !cfg!(target_os = "macos") { assert_eq!((named("Enter, Ctrl+A, Del").as_str(), quit()), ("Enter, Ctrl+A, Del", "Exit")) }
    }
    #[test]
    fn a_mac_knows_the_keys_by_their_names_there() {
        let ctx = Context::default();
        ctx.set_os(egui::os::OperatingSystem::Mac);
        know(&ctx, [("x", "Del"), ("y", "Ins"), ("z", "F2")].map(|(id, keys)| Key { id: id.into(), title: id.into(), keys: keys.into() }));
        assert_eq!(["x", "y", "z"].map(|k| of(&ctx, k)), [Some("Delete".to_string()), None, Some("F2".into())]);
        // Each key a shortcut can have, as it stands in the menus: none has the name of a PC.
        for k in egui::Key::ALL {
            for m in [egui::Modifiers::NONE, egui::Modifiers::COMMAND, egui::Modifiers::CTRL, egui::Modifiers::ALT | egui::Modifiers::SHIFT] {
                let s = crate::menu::keys(&ctx, &egui::KeyboardShortcut::new(m, *k));
                assert_eq!(s, on_mac(&s), "{k:?}");
                assert!(!s.split(|c: char| !c.is_alphanumeric()).any(|w| MAC.iter().any(|m| m.0 == w)), "{s}");
            }
        }
    }
}
