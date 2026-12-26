//! What the program tells the kit in every frame: how the open house writes its times, and which key does what.
use crate::{Command, Ops, Value, json};
use kit::keys::Key;
use kit::when::{self, House};

/// How the open project writes times and temperatures, and where it stands: read from the project itself (System Design,
/// project, Settings) and kept by [`kit::when`]. The program calls it once in every frame; pages only use `kit::when`.
pub fn follow_house(ops: &Ops) {
    if !ops.is_connected() || !ops.has("system") { return when::follow(House::default()) }
    // Read at the beginning, after a change of the project's settings, and otherwise at most once a minute: not after every
    // change of anything.
    let known = ops.known::<Value>("system", "project", &json!({})).filter(|(_, age)| age.is_some_and(|a| a.as_secs() < 60)).map(|k| k.0);
    if let Some(p) = known.or_else(|| ops.read::<Value>("system", "project", json!({})).value) {
        let text = |k: &str| match &p["data"][k] { Value::String(s) => s.clone(), Value::Bool(b) => b.to_string(), _ => String::new() };
        when::follow(House::said(&text("use_24hour_clock"), &text("scale"), &text("timezone")))
    } else { when::follow(House::default()) }
}

/// The commands there are now, for the keys that the buttons show. The program calls it in every frame with its commands and
/// the keys of its pages (`Shared::go`). One that cannot run now shows no key.
pub fn know_keys(ctx: &egui::Context, all: &[Command], go: &[(egui::KeyboardShortcut, String)]) {
    let key = |c: &Command| c.shortcut.as_ref().map_or_else(|| c.shown_key.to_string(), |s| kit::menu::keys(ctx, s));
    let own = all.iter().filter(|c| c.off.is_none()).map(|c| Key { id: c.id.into(), title: c.title.clone(), keys: key(c) });
    kit::keys::know(ctx, own.chain(go.iter().map(|(s, name)| Key { id: format!("go.{name}"), title: format!("Go to {name}"), keys: kit::menu::keys(ctx, s) })))
}
