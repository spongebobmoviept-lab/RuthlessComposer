//! The keys of the on-screen remote.
//!
//! A remote key is a command sent to the ROOM (`SendToDevice` with the room's id); the
//! Director passes it on to whatever the room is watching or listening to. The command
//! names below are not guessed. They are the ones Control4's own software lists for a
//! room, read from two places that agree:
//!
//! * the room command table of the Director 3.4.2 programming service (the list Composer
//!   shows under a room's "Commands": `PLAY`, `PULSE_VOL_UP`, `NUMBER_1`, `PROGRAM_A`, ...),
//!   with its "(pulse) / (start) / (stop)" variants, and
//! * `coverage/device-commands.json`, screen `control4_remote_gen` (what Composer sends for
//!   the handheld remote).
//!
//! The two buttons Watch and Listen are the exception. Composer's own list sends `PROGRAM_WATCH` and
//! `PROGRAM_LISTEN` for them, words the controller does not know, so nothing happens. `WATCH_BUTTON` and
//! `LISTEN_BUTTON` are the words it knows (see `PROGRAMMING-COVERAGE.md`).
//!
//! What is NOT proven is the effect: a key press changes no variable that can be read
//! back, and the Director accepts a command it does not know without an error. So every
//! key is marked `Catalog` ("named by Control4, not confirmed by a read-back") except the
//! few whose result the room reports in a variable (`Readback`): volume, mute and room off.
//! Those are checked on every press and the reply says whether the room confirmed it.

use c4_ctx::{json, Value};

/// How sure we are that a key does what its label says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof {
    /// Named in Control4's own room command list. The effect cannot be read back.
    Catalog,
    /// The room reports the result in a variable, so each press is checked.
    Readback,
}

impl Proof {
    fn as_str(self) -> &'static str {
        match self {
            Proof::Catalog => "catalog",
            Proof::Readback => "readback",
        }
    }
}

/// One key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// Stable id used by the API and the UI.
    pub id: &'static str,
    /// What the key is called.
    pub label: &'static str,
    /// The part of the remote it belongs to.
    pub group: &'static str,
    /// Command for one press.
    pub pulse: &'static str,
    /// Command sent when the key goes down and stays down, if the room has one.
    pub start: Option<&'static str>,
    /// Command sent when a held key is let go.
    pub stop: Option<&'static str>,
    /// How sure we are.
    pub proof: Proof,
}

const fn key(id: &'static str, label: &'static str, group: &'static str, pulse: &'static str) -> Key {
    Key {
        id,
        label,
        group,
        pulse,
        start: None,
        stop: None,
        proof: Proof::Catalog,
    }
}

const fn hold(
    id: &'static str,
    label: &'static str,
    group: &'static str,
    pulse: &'static str,
    start: &'static str,
    stop: &'static str,
) -> Key {
    Key {
        id,
        label,
        group,
        pulse,
        start: Some(start),
        stop: Some(stop),
        proof: Proof::Catalog,
    }
}

const fn readback(mut k: Key) -> Key {
    k.proof = Proof::Readback;
    k
}

/// Every key, in the order of Control4's room command table.
pub const KEYS: &[Key] = &[
    // What programming on the two buttons of a remote listens to. Which command a real remote sends for them depends on
    // how it is set up (its table also names SELECT_LAST_WATCH), so the drawn keys only open their list.
    key("watch", "Watch button", "Watch and listen", "WATCH_BUTTON"),
    key("listen", "Listen button", "Watch and listen", "LISTEN_BUTTON"),
    // navigation
    hold("up", "Up", "Navigation", "UP", "START_UP", "STOP_UP"),
    hold("down", "Down", "Navigation", "DOWN", "START_DOWN", "STOP_DOWN"),
    hold("left", "Left", "Navigation", "LEFT", "START_LEFT", "STOP_LEFT"),
    hold("right", "Right", "Navigation", "RIGHT", "START_RIGHT", "STOP_RIGHT"),
    key("select", "Select", "Navigation", "ENTER"),
    key("back", "Back", "Navigation", "BACK"),
    // The Back key of an SR-260: Composer's own room list calls this one "Cancel (Back on SR260 post 10/19)".
    key("cancel", "Cancel", "Navigation", "CANCEL"),
    key("menu", "Menu", "Navigation", "MENU"),
    key("guide", "Guide", "Navigation", "GUIDE"),
    key("info", "Info", "Navigation", "INFO"),
    key("exit", "Exit", "Navigation", "EXIT"),
    key("control4", "Control4", "Navigation", "CONTROL4"),
    hold("page_up", "Page Up", "Navigation", "PAGE_UP", "START_PAGE_UP", "STOP_PAGE_UP"),
    hold("page_down", "Page Down", "Navigation", "PAGE_DOWN", "START_PAGE_DOWN", "STOP_PAGE_DOWN"),
    // volume
    readback(hold("vol_up", "Volume Up", "Volume", "PULSE_VOL_UP", "START_VOL_UP", "STOP_VOL_UP")),
    readback(hold(
        "vol_down",
        "Volume Down",
        "Volume",
        "PULSE_VOL_DOWN",
        "START_VOL_DOWN",
        "STOP_VOL_DOWN",
    )),
    readback(key("mute", "Mute", "Volume", "MUTE_TOGGLE")),
    readback(key("mute_on", "Mute on", "Volume", "MUTE_ON")),
    readback(key("mute_off", "Mute off", "Volume", "MUTE_OFF")),
    // channel
    hold("ch_up", "Channel Up", "Channel", "PULSE_CH_UP", "START_CH_UP", "STOP_CH_UP"),
    hold("ch_down", "Channel Down", "Channel", "PULSE_CH_DOWN", "START_CH_DOWN", "STOP_CH_DOWN"),
    key("recall", "Previous Channel", "Channel", "RECALL"),
    // transport
    key("play", "Play", "Playing", "PLAY"),
    key("play_toggle", "Play toggle", "Playing", "PLAY_TOGGLE"),
    key("pause", "Pause", "Playing", "PAUSE"),
    key("stop", "Stop", "Playing", "STOP"),
    key("record", "Record", "Playing", "RECORD"),
    hold("rewind", "Rewind", "Playing", "SCAN_REV", "START_SCAN_REV", "STOP_SCAN_REV"),
    hold("forward", "Fast Forward", "Playing", "SCAN_FWD", "START_SCAN_FWD", "STOP_SCAN_FWD"),
    key("skip_back", "Skip Back", "Playing", "SKIP_REV"),
    key("skip_forward", "Skip Forward", "Playing", "SKIP_FWD"),
    key("dvr", "DVR", "Playing", "PVR"),
    key("eject", "Eject", "Playing", "EJECT"),
    // numbers
    key("1", "1", "Numbers", "NUMBER_1"),
    key("2", "2", "Numbers", "NUMBER_2"),
    key("3", "3", "Numbers", "NUMBER_3"),
    key("4", "4", "Numbers", "NUMBER_4"),
    key("5", "5", "Numbers", "NUMBER_5"),
    key("6", "6", "Numbers", "NUMBER_6"),
    key("7", "7", "Numbers", "NUMBER_7"),
    key("8", "8", "Numbers", "NUMBER_8"),
    key("9", "9", "Numbers", "NUMBER_9"),
    key("0", "0", "Numbers", "NUMBER_0"),
    key("star", "*", "Numbers", "STAR"),
    key("pound", "#", "Numbers", "POUND"),
    key("dash", "-", "Numbers", "DASH"),
    // colors
    key("red", "Red", "Color", "PROGRAM_A"),
    key("green", "Green", "Color", "PROGRAM_B"),
    key("yellow", "Yellow", "Color", "PROGRAM_C"),
    key("blue", "Blue", "Color", "PROGRAM_D"),
    // the rest of the room command table
    key("pip", "PIP", "Other", "PIP"),
    key("closed_captions", "Closed Captions", "Other", "CLOSED_CAPTIONED"),
    key("function", "Function", "Other", "FUNCTION"),
    key("power", "Power", "Other", "POWER"),
    key("tv_off", "TV Off", "Other", "TV_OFF"),
    key("order", "Order", "Other", "ORDER"),
    key("open_close", "Open / Close", "Other", "OPEN_CLOSE"),
    key("custom_1", "Custom 1", "Other", "CUSTOM_1"),
    key("custom_2", "Custom 2", "Other", "CUSTOM_2"),
    key("custom_3", "Custom 3", "Other", "CUSTOM_3"),
];

/// A key by its id.
pub fn find(id: &str) -> Option<&'static Key> {
    KEYS.iter().find(|k| k.id == id)
}

/// The catalog for the UI and for an AI: every key with its commands and how sure we are.
pub fn catalog() -> Value {
    let keys: Vec<Value> = KEYS
        .iter()
        .map(|k| {
            json!({
                "id": k.id,
                "label": k.label,
                "group": k.group,
                "command": k.pulse,
                "start": k.start,
                "stop": k.stop,
                "holdable": k.start.is_some(),
                "proof": k.proof.as_str(),
                "verified": false,
            })
        })
        .collect();
    json!({
        "keys": keys,
        "proof": {
            "catalog": "Named in Control4's own list of room commands. The Director accepts it, but nothing can be read back to prove the device reacted.",
            "readback": "The room reports the result (volume, mute, power), so every press is checked and the reply says whether it was confirmed.",
        },
        "note": "Keys go to the room, which passes them to what it is watching or listening to. With nothing selected a key does nothing.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_and_commands_are_unique() {
        let ids: HashSet<_> = KEYS.iter().map(|k| k.id).collect();
        assert_eq!(ids.len(), KEYS.len());
        let mut cmds = HashSet::new();
        for k in KEYS {
            assert!(cmds.insert(k.pulse), "{} is listed twice", k.pulse);
            for c in [k.start, k.stop].into_iter().flatten() {
                assert!(cmds.insert(c), "{c} is listed twice");
            }
        }
    }

    #[test]
    fn held_keys_have_both_ends() {
        for k in KEYS {
            assert_eq!(k.start.is_some(), k.stop.is_some(), "{}", k.id);
            if let (Some(a), Some(b)) = (k.start, k.stop) {
                assert!(a.starts_with("START_") && b.starts_with("STOP_"), "{}", k.id);
                assert_eq!(a.trim_start_matches("START_"), b.trim_start_matches("STOP_"));
            }
        }
    }

    #[test]
    fn commands_are_plain_tokens() {
        for k in KEYS {
            for c in [Some(k.pulse), k.start, k.stop].into_iter().flatten() {
                assert!(c.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'), "{c}");
            }
        }
    }

    #[test]
    fn the_sr260_keys_are_all_there() {
        for id in [
            "up", "down", "left", "right", "select", "back", "cancel", "menu", "guide", "info", "vol_up", "vol_down",
            "mute", "ch_up", "ch_down", "recall", "play", "pause", "stop", "record", "rewind", "forward", "skip_back",
            "skip_forward", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "star", "pound", "red", "green",
            "yellow", "blue",
        ] {
            assert!(find(id).is_some(), "{id}");
        }
        // What a dealer programs on, whether or not a drawn remote sends it.
        for (id, sends) in [("watch", "WATCH_BUTTON"), ("listen", "LISTEN_BUTTON"), ("play_toggle", "PLAY_TOGGLE"), ("mute_on", "MUTE_ON"), ("mute_off", "MUTE_OFF"), ("back", "BACK"), ("cancel", "CANCEL"), ("custom_1", "CUSTOM_1"), ("custom_2", "CUSTOM_2"), ("custom_3", "CUSTOM_3")] {
            assert_eq!(find(id).unwrap().pulse, sends);
        }
        assert!(KEYS.iter().all(|k| !k.pulse.starts_with("PROGRAM_W") && !k.pulse.starts_with("PROGRAM_L")), "words no controller knows");
        assert_eq!(find("select").unwrap().pulse, "ENTER");
        assert_eq!(find("red").unwrap().pulse, "PROGRAM_A");
        assert_eq!(find("vol_up").unwrap().proof, Proof::Readback);
        assert_eq!(catalog()["keys"].as_array().unwrap().len(), KEYS.len());
    }
}
