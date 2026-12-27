//! Keys and clicks the way a Mac has them. Built everywhere, so that it is tested everywhere; used on a Mac only.
use area::Command;
use egui::{Event, Key, Modifiers, PointerButton, RawInput};

/// What a Mac sends, as the pages know it: the key it calls delete (`Backspace` here) deletes what is selected as long as
/// nobody is typing (nor uses a terminal or the remote, [`kit::keys::takes_backspace`]), and a click with Ctrl is the right click. `held`: such a click is down, its end belongs to it.
pub fn input(raw: &mut RawInput, typing: bool, held: &mut bool) {
    for e in &mut raw.events {
        match e {
            Event::Key { key, physical_key, modifiers, .. } if !typing && *key == Key::Backspace && modifiers.is_none() => (*key, *physical_key) = (Key::Delete, None),
            Event::PointerButton { button, pressed, modifiers, .. } if *button == PointerButton::Primary => {
                let ours = if *pressed { *held = modifiers.ctrl; *held } else { std::mem::take(held) };
                if ours { (*button, modifiers.ctrl) = (PointerButton::Secondary, false) }
            }
            _ => {}
        }
    }
}
/// Keys that mean something else on every Mac: redo, minimize, and VoiceOver on Cmd+F5.
pub fn commands<'a>(all: impl Iterator<Item = &'a mut Command>) {
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let key = |k| Some(egui::KeyboardShortcut::new(shift, k));
    for c in all {
        match c.id {
            "app.redo" => c.also_key = key(Key::Z),
            "tools.zigbee" if c.shortcut.is_some() => c.shortcut = key(Key::B),
            "tools.check" if c.shortcut.is_some() => c.shortcut = key(Key::K),
            "drivers.manage" if c.shortcut.is_some() => c.shortcut = key(Key::M),
            "shell.exit" => c.title = "Quit".into(),
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use kit::icon::Icon;
    fn key(k: Key, modifiers: Modifiers) -> Event { Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers } }
    fn click(button: PointerButton, pressed: bool, modifiers: Modifiers) -> Event { Event::PointerButton { pos: egui::pos2(1.0, 1.0), button, pressed, modifiers } }
    fn after(events: Vec<Event>, typing: bool, held: &mut bool) -> Vec<Event> { let mut r = RawInput { events, ..Default::default() }; input(&mut r, typing, held); r.events }
    #[test]
    fn delete_deletes_unless_somebody_types() {
        let is = |v: Vec<Event>, k: Key| matches!(v[0], Event::Key { key, .. } if key == k);
        assert!(is(after(vec![key(Key::Backspace, Modifiers::NONE)], false, &mut false), Key::Delete));
        assert!(is(after(vec![key(Key::Backspace, Modifiers::NONE)], true, &mut false), Key::Backspace));
        assert!(is(after(vec![key(Key::Backspace, Modifiers::ALT)], false, &mut false), Key::Backspace));
        assert!(is(after(vec![key(Key::A, Modifiers::NONE)], false, &mut false), Key::A));
    }
    #[test]
    fn a_click_with_ctrl_is_a_right_click_to_its_end() {
        let of = |v: Vec<Event>| match v[0] { Event::PointerButton { button, .. } => button, _ => panic!() };
        let mut held = false;
        assert_eq!(of(after(vec![click(PointerButton::Primary, true, Modifiers::CTRL)], false, &mut held)), PointerButton::Secondary);
        // Ctrl was let go before the button.
        assert_eq!(of(after(vec![click(PointerButton::Primary, false, Modifiers::NONE)], false, &mut held)), PointerButton::Secondary);
        assert!(!held);
        for m in [Modifiers::NONE, Modifiers::COMMAND, Modifiers::SHIFT] { for down in [true, false] { assert_eq!(of(after(vec![click(PointerButton::Primary, down, m)], false, &mut held)), PointerButton::Primary) } }
        assert_eq!(of(after(vec![click(PointerButton::Primary, false, Modifiers::CTRL)], false, &mut held)), PointerButton::Primary);
    }
    #[test]
    fn redo_and_minimize_are_free() {
        let cmd = Modifiers::COMMAND;
        let mut v = vec![Command::new("app.redo", "Redo", Icon::Redo).key(cmd, Key::Y), Command::new("tools.zigbee", "Z", Icon::None).key(cmd | Modifiers::SHIFT, Key::Z), Command::new("tools.check", "V", Icon::None).key(cmd, Key::F5), Command::new("drivers.manage", "M", Icon::None).key(cmd, Key::M), Command::new("tools.zigbee", "Not on screen", Icon::None)];
        commands(v.iter_mut());
        let on = |m: Modifiers, k: Key| v.iter().filter(|c| [c.shortcut, c.also_key].into_iter().flatten().any(|s| s == egui::KeyboardShortcut::new(m, k))).map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(on(cmd | Modifiers::SHIFT, Key::Z), ["app.redo"]);
        assert!(on(cmd, Key::M).is_empty() && on(cmd, Key::F5).is_empty() && v[4].shortcut.is_none());
    }
}
