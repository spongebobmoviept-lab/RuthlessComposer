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
    let all: Vec<Key> = all.into_iter().filter(|k| !k.keys.is_empty()).collect();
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
/// A text that names keys, with the names they have on this computer: Cmd and Option on a Mac.
pub fn named(text: &str) -> String { if cfg!(target_os = "macos") { on_mac(text) } else { text.to_string() } }
fn on_mac(text: &str) -> String { text.replace("Ctrl", "Cmd").replace("Alt+", "Option+") }
#[test]
fn keys_have_the_names_of_a_mac() { assert_eq!(on_mac("Shift or Ctrl selects several, Ctrl+A all (Alt+Up)"), "Shift or Cmd selects several, Cmd+A all (Option+Up)") }
