//! What gives picture and sound: TVs, projectors, receivers, AV switches, amplifiers, cable and satellite boxes,
//! recorders, disc and media players, tuners. Names, parameters and event numbers are Composer Pro's own, and each was
//! run on the controller. The abilities in the driver file (`<capabilities>`) decide what is offered; its plugs
//! (`<connections>`) give the inputs and outputs their names.
use c4_ctx::c4_core::xml::Element;

use crate::proxies::{Cmp, Prm, Row, cmd, fixed, get, is, list, num, range, row, yes};

/// Whether a control is one of these. Then this is the whole list: their driver files also name what the device cannot do.
pub fn knows(control: &str) -> bool {
    matches!(control, "tv" | "satellite" | "receiver" | "avswitch" | "vcr" | "dvd" | "cd" | "discchanger" | "media_player" | "tuner" | "tunerXM")
}

/// Keys without a value: `(command, group, label, sentence)`.
const KEYS: &[(&str, &str, &str, &str)] = &[
    ("ON", "Power", "Turn on", "Turn on the NAME"), ("OFF", "Power", "Turn off", "Turn off the NAME"),
    ("INPUT_TOGGLE", "Input", "Next input", "Pulse the input on the NAME"), ("TV_VIDEO", "Input", "Switch between TV and video", "Toggle TV/Video on the NAME"),
    ("PLAY", "Playing", "Play", "Start playing on the NAME"), ("STOP", "Playing", "Stop", "Stop the NAME"), ("PAUSE", "Playing", "Pause", "Pause the NAME"),
    ("SKIP_FWD", "Playing", "Skip forward", "Skip forward on the NAME"), ("SKIP_REV", "Playing", "Skip back", "Skip reverse on the NAME"),
    ("SCAN_FWD", "Playing", "Fast forward", "Scan forward on the NAME"), ("SCAN_REV", "Playing", "Rewind", "Scan reverse on the NAME"),
    ("RECORD", "Playing", "Record", "Start recording on the NAME"), ("EJECT", "Playing", "Eject", "Eject on the NAME"), ("OPEN_CLOSE", "Playing", "Open or close the drawer", "Open/Close the NAME"),
    ("MUTE_ON", "Volume", "Mute", "Mute the NAME"), ("MUTE_OFF", "Volume", "Unmute", "Unmute the NAME"), ("MUTE_TOGGLE", "Volume", "Toggle mute", "Toggle mute on the NAME"),
    ("LOUDNESS_ON", "Sound", "Loudness on", "Turn on loudness on the NAME"), ("LOUDNESS_OFF", "Sound", "Loudness off", "Turn off loudness on the NAME"), ("LOUDNESS_TOGGLE", "Sound", "Toggle loudness", "Toggle loudness on the NAME"),
    ("PULSE_SUR_UP", "Sound", "Next surround mode", "Pulse the surround mode on the NAME"),
    ("MENU", "Keys", "Menu", "Push menu on the NAME"), ("UP", "Keys", "Up", "Push up on the NAME"), ("DOWN", "Keys", "Down", "Push down on the NAME"), ("LEFT", "Keys", "Left", "Push left on the NAME"), ("RIGHT", "Keys", "Right", "Push right on the NAME"), ("ENTER", "Keys", "Enter", "Push enter on the NAME"),
    ("INFO", "Keys", "Info", "Display info on the NAME"), ("GUIDE", "Keys", "Guide", "Display guide on the NAME"), ("PVR", "Keys", "DVR list", "Select PVR on the NAME"), ("PAGE_UP", "Keys", "Page up", "Page up on the NAME"), ("PAGE_DOWN", "Keys", "Page down", "Page down on the NAME"),
    ("CANCEL", "Keys", "Cancel", "Push cancel on the NAME"), ("RECALL", "Keys", "Recall", "Push recall on the NAME"),
    ("NUMBER_0", "Numbers", "Number 0", "Enter '0' on the NAME"), ("NUMBER_1", "Numbers", "Number 1", "Enter '1' on the NAME"), ("NUMBER_2", "Numbers", "Number 2", "Enter '2' on the NAME"), ("NUMBER_3", "Numbers", "Number 3", "Enter '3' on the NAME"), ("NUMBER_4", "Numbers", "Number 4", "Enter '4' on the NAME"),
    ("NUMBER_5", "Numbers", "Number 5", "Enter '5' on the NAME"), ("NUMBER_6", "Numbers", "Number 6", "Enter '6' on the NAME"), ("NUMBER_7", "Numbers", "Number 7", "Enter '7' on the NAME"), ("NUMBER_8", "Numbers", "Number 8", "Enter '8' on the NAME"), ("NUMBER_9", "Numbers", "Number 9", "Enter '9' on the NAME"),
    ("HYPHEN", "Numbers", "Dash", "Enter '-' on the NAME"), ("DASH", "Numbers", "Dash", "Enter '-' on the NAME"), ("STAR", "Numbers", "Star", "Enter '*' on the NAME"), ("POUND", "Numbers", "Pound", "Enter '#' on the NAME"),
];
const POWER: &[&str] = &["ON", "OFF"];
const PLAY: &[&str] = &["PLAY", "STOP", "PAUSE", "SKIP_FWD", "SKIP_REV", "SCAN_FWD", "SCAN_REV"];
const ARROWS: &[&str] = &["MENU", "UP", "DOWN", "LEFT", "RIGHT", "ENTER"];
const DIGITS: &[&str] = &["NUMBER_0", "NUMBER_1", "NUMBER_2", "NUMBER_3", "NUMBER_4", "NUMBER_5", "NUMBER_6", "NUMBER_7", "NUMBER_8", "NUMBER_9"];

/// A key that can be held, up and down: once, start, stop.
macro_rules! held {
    ($x:literal) => { [concat!("PULSE_", $x, "_UP"), concat!("START_", $x, "_UP"), concat!("STOP_", $x, "_UP"), concat!("PULSE_", $x, "_DOWN"), concat!("START_", $x, "_DOWN"), concat!("STOP_", $x, "_DOWN")] };
}
/// `(what, group, command to set it, its held keys, condition, condition of a switch)`
type Level = (&'static str, &'static str, &'static str, [&'static str; 6], &'static str, &'static str);
const LEVELS: [Level; 4] = [
    ("volume", "Volume", "SET_VOLUME_LEVEL", held!("VOL"), "CURRENT_VOLUME_LEVEL", "CURRENT_VOLUME"),
    ("bass", "Sound", "SET_BASS_LEVEL", held!("BASS"), "CURRENT_BASS_LEVEL", "CURRENT_BASS"),
    ("treble", "Sound", "SET_TREBLE_LEVEL", held!("TREBLE"), "CURRENT_TREBLE_LEVEL", "CURRENT_TREBLE"),
    ("balance", "Sound", "SET_BALANCE", held!("BALANCE"), "CURRENT_BALANCE", "CURRENT_BALANCE"),
];
/// How a switch ends the name of a comparison, in the order of `LOGIC`.
pub(crate) const ENDINGS: &[&str] = &["EQ", "NEQ", "LT", "GT", "LTE", "GTE"];
pub(crate) const SAME: &[&str] = &["EQUAL", "NOT_EQUAL"];
const STORED: Cmp = Cmp::Word(crate::proxies::ONE_FOR_ALL);
/// The equalizers Composer knows, counted from 1.
const EQUALIZERS: [&str; 12] = ["Flat", "Rock", "Pop", "Jazz", "Classical", "High Pass", "Low Pass", "Custom 1", "Custom 2", "Custom 3", "Custom 4", "Custom 5"];

type Choices = Vec<(String, String)>;

/// A plug that carries sound or picture.
pub(crate) struct Plug { pub id: i64, pub name: String, audio: bool, class: String }
pub(crate) fn plugs(dd: &Element, input: bool) -> Vec<Plug> {
    let all = dd.child("connections").into_iter().flat_map(|l| l.children_named("connection"));
    all.filter(|p| yes(p, "consumer") == input && matches!(get(p, "type").as_str(), "3" | "5" | "6")).filter_map(|p| Some(Plug {
        id: num(p, "id")? as i64,
        name: get(p, "connectionname"),
        audio: get(p, "type") != "5",
        class: p.iter("classname").next().map(|c| c.text.trim().to_string()).unwrap_or_default(),
    })).collect()
}
/// One choice per name. A plug that is there for sound and for picture goes by the one for sound, as in Composer.
fn by_name(l: &[Plug]) -> Choices {
    let mut out: Choices = vec![];
    for p in l {
        match out.iter_mut().find(|e| e.1 == p.name) { Some(e) if p.audio => e.0 = p.id.to_string(), Some(_) => {} None => out.push((p.id.to_string(), p.name.clone())) }
    }
    out
}

/// Which output a line is for: one is not asked about.
pub(crate) fn output(l: &Choices) -> Vec<Prm> {
    match &l[..] { [] => vec![], [one] => vec![fixed("OUTPUT", "INTEGER", &one.0)], _ => vec![list("OUTPUT", "Output", "INTEGER", l.clone())] }
}
/// The same for a command a receiver also takes without an output.
fn any_output(l: &Choices) -> Vec<Prm> {
    let mut o = output(l);
    if l.len() > 1 { o = vec![list("OUTPUT", "Output", "INTEGER", l.iter().cloned().chain([(String::new(), "Leave it to the device".into())]).collect())] }
    o
}
/// The end of a sentence that names the output, when it is asked about; `n`: which of the shown fields it is.
fn on(l: &Choices, n: usize) -> String { if l.len() > 1 { format!(" for {{{n}}}") } else { String::new() } }
pub(crate) fn and(a: Prm, mut more: Vec<Prm>) -> Vec<Prm> { more.insert(0, a); more }

fn key(o: &mut Vec<Row>, name: &str, prms: Vec<Prm>, tail: &str) {
    if let Some(&(name, group, label, text)) = KEYS.iter().find(|k| k.0 == name) { o.push(cmd(name, group, label, &format!("{text}{tail}"), prms)) }
}
fn keys(o: &mut Vec<Row>, names: &[&str]) { for n in names { key(o, n, vec![], "") } }
fn steps(o: &mut Vec<Row>, names: [&'static str; 6], group: &'static str, what: &str, prms: impl Fn() -> Vec<Prm>, tail: &str) {
    for (name, (way, held, say)) in names.into_iter().zip([("up", "", "Pulse"), ("up", " (start)", "Start"), ("up", " (stop)", "Stop"), ("down", "", "Pulse"), ("down", " (start)", "Start"), ("down", " (stop)", "Stop")]) {
        o.push(cmd(name, group, &format!("{what} {way}{held}"), &format!("{say} the {what} {way} on the NAME{tail}"), prms()));
    }
}
fn power(o: &mut Vec<Row>) { o.extend([is("IS_ON", "Power", "Is on", "the NAME is on"), is("IS_OFF", "Power", "Is off", "the NAME is off")]) }
fn channels(o: &mut Vec<Row>, set: bool, up_down: bool, min: f64) {
    if set { o.push(cmd("SET_CHANNEL", "Channel", "Set the channel", "Set the channel to {0} on the NAME", vec![range("CHANNEL", "Channel", "INTEGER", min, 9999.0, "")])) }
    if up_down { steps(o, held!("CH"), "Channel", "channel", Vec::new, "") }
}
fn channel_is(o: &mut Vec<Row>, cmp: Cmp, min: f64) { o.push(row(true, "LAST_CHANNEL", "Channel", "Channel", "the last channel on the NAME is {op} {0}", cmp, vec![range("CHANNEL", "Channel", "INTEGER", min, 9999.0, "")])) }

/// Everything offered for one of these, by its abilities `c` and its plugs in `dd`.
pub fn rows(control: &str, dd: &Element, c: &Element) -> Vec<Row> {
    let mut l: Vec<Row> = vec![];
    let o = &mut l;
    // Only a clear no hides these: Composer shows them for a box that does not say.
    let not = |n: &str| get(c, n).eq_ignore_ascii_case("false");
    let ins = by_name(&plugs(dd, true));
    match control {
        "tv" => {
            keys(o, POWER);
            inputs(o, &ins, yes(c, "has_discrete_input_select"), yes(c, "has_discrete_input_select") || yes(c, "has_toad_input_select"));
            keys(o, &["TV_VIDEO"]);
            sound(o, c, "tv", &vec![]);
            channels(o, yes(c, "has_discrete_channel_select"), yes(c, "has_channel_up_down"), 0.0);
            if yes(c, "has_discrete_channel_select") { channel_is(o, Cmp::Equal, 0.0) }
            keys(o, ARROWS);
            keys(o, &["INFO", "CANCEL", "RECALL"]);
            keys(o, DIGITS);
            keys(o, &["HYPHEN", "STAR", "POUND"]);
            power(o);
        }
        "satellite" => {
            keys(o, POWER);
            channels(o, !not("has_discrete_channel_select"), !not("has_channel_up_down"), 1.0);
            keys(o, &["GUIDE", "INFO", "MENU", "UP", "DOWN", "LEFT", "RIGHT", "ENTER", "PAGE_UP", "PAGE_DOWN", "CANCEL", "RECALL", "PVR", "TV_VIDEO"]);
            keys(o, PLAY);
            keys(o, &["RECORD"]);
            keys(o, DIGITS);
            keys(o, &["HYPHEN", "STAR", "POUND"]);
            power(o);
            if !not("has_discrete_channel_select") { channel_is(o, Cmp::All, 1.0) }
        }
        "vcr" => {
            keys(o, POWER);
            keys(o, PLAY);
            keys(o, &["RECORD", "EJECT"]);
            inputs(o, &ins, yes(c, "has_discrete_input_select"), true);
            keys(o, &["TV_VIDEO"]);
            channels(o, yes(c, "has_discrete_channel_select"), yes(c, "has_channel_up_down"), 1.0);
            keys(o, ARROWS);
            keys(o, &["CANCEL", "RECALL"]);
            keys(o, DIGITS);
            keys(o, &["HYPHEN", "STAR", "POUND"]);
            power(o);
            if yes(c, "has_discrete_channel_select") { channel_is(o, Cmp::All, 1.0) }
        }
        "dvd" | "cd" | "discchanger" | "media_player" => {
            keys(o, POWER);
            keys(o, PLAY);
            if matches!(control, "dvd" | "cd") { keys(o, &["OPEN_CLOSE"]) }
            let (disc, track) = (|| range("DISC_NUMBER", "Disc", "INTEGER", 1.0, 10000.0, ""), |max| range("TRACK_NUMBER", if control == "dvd" { "Chapter" } else { "Track" }, "INTEGER", 1.0, max, ""));
            // The program of a media player knows none of these, whatever its file says.
            let discs = control == "discchanger" && (yes(c, "has_direct_disk_access") || yes(c, "has_discrete_disc_button"));
            let tracks = control != "media_player" && yes(c, "has_direct_track_access");
            if discs { o.push(cmd("GO_TO_DISC", "Playing", "Go to a disc", "Go to disc {0} on the NAME", vec![disc()])) }
            if tracks { o.push(if control == "dvd" { cmd("GO_TO_TRACK", "Playing", "Go to a chapter", "Go to chapter {0} on the NAME", vec![track(99.0)]) } else { cmd("GO_TO_TRACK", "Playing", "Go to a track", "Go to track {0} on the NAME", vec![track(1000.0)]) }) }
            if discs && tracks { o.push(cmd("GO_TO_DISC_TRACK", "Playing", "Go to a track of a disc", "Go to disc {0} track {1} on the NAME", vec![disc(), track(1000.0)])) }
            if control != "cd" { keys(o, ARROWS) }
            keys(o, DIGITS);
            keys(o, &[if control == "cd" { "HYPHEN" } else { "DASH" }, "STAR", "POUND"]);
            power(o);
            if discs { o.push(row(true, "LAST_DISC", "Playing", "Disc", "the last disc on the NAME is {op} {0}", Cmp::All, vec![disc()])) }
        }
        "receiver" => receiver(o, dd, c, &ins),
        "avswitch" => switch(o, dd, c),
        "tuner" | "tunerXM" => tuner(o, dd, c, &ins, control == "tunerXM"),
        _ => {}
    }
    l
}

fn inputs(o: &mut Vec<Row>, ins: &Choices, set: bool, next: bool) {
    if set && !ins.is_empty() {
        o.push(cmd("SET_INPUT", "Input", "Set the input", "Set the input to {0} on the NAME", vec![list("INPUT", "Input", "INTEGER", ins.clone())]));
        o.push(row(true, "CURRENT_INPUT", "Input", "Input", "the current input on the NAME is {op} {0}", Cmp::Equal, vec![list("INPUT", "Input", "INTEGER", ins.clone())]));
    }
    if next { keys(o, &["INPUT_TOGGLE"]) }
}

/// Volume, tone and mute of a TV or a receiver. `outs`: the outputs with sound.
fn sound(o: &mut Vec<Row>, c: &Element, control: &str, outs: &Choices) {
    let tv = control == "tv";
    // One output of a receiver is only named with its volume and in conditions.
    let some = || if outs.len() > 1 { any_output(outs) } else { vec![] };
    let level = |n| range(n, "Level", "INTEGER", 0.0, 100.0, "");
    for (what, group, set, held, test, _) in LEVELS {
        if yes(c, &format!("has_discrete_{what}_control")) {
            let more = if what == "volume" { any_output(outs) } else { some() };
            o.push(cmd(set, group, &format!("Set the {what}"), &format!("Set the {what} to {{0}} on the NAME{}", on(outs, 1)), and(level("LEVEL"), more)));
            let (test, n) = if !tv && what == "volume" { ("CURRENT_OUTPUT_VOLUME_LEVEL", "VOLUME") } else { (test, "LEVEL") };
            if tv || !outs.is_empty() { o.push(row(true, test, group, what, &format!("the current {what} on the NAME{} is {{op}} {{0}}", on(outs, 1)), Cmp::All, and(level(n), output(outs)))) }
        }
        if yes(c, &format!("has_up_down_{what}_control")) { steps(o, held, group, what, some, &on(outs, 0)) }
    }
    for (what, set, turn) in [("mute", ["MUTE_ON", "MUTE_OFF"], "MUTE_TOGGLE"), ("loudness", ["LOUDNESS_ON", "LOUDNESS_OFF"], "LOUDNESS_TOGGLE")] {
        let discrete = yes(c, &format!("has_discrete_{what}_control"));
        if discrete { for n in set { key(o, n, some(), &on(outs, 0)) } }
        if yes(c, &format!("has_toggle_{what}_control")) { key(o, turn, some(), &on(outs, 0)) }
        // Whether loudness is off cannot be asked, and a receiver does not tell about it at all.
        match what {
            "mute" if discrete && tv => o.extend([is("IS_MUTE", "Volume", "Is muted", "the NAME is muted"), is("IS_MUTE_OFF", "Volume", "Is not muted", "the NAME is not muted")]),
            "mute" if discrete && !outs.is_empty() => for (word, not) in [("EQUAL", ""), ("NOT_EQUAL", "not ")] { o.push(row(true, "IS_MUTE", "Volume", &format!("Is {not}muted"), &format!("the NAME is {not}muted{}", on(outs, 0)), Cmp::Word(word), output(outs))) },
            "loudness" if discrete && tv => o.push(is("IS_LOUDNESS", "Sound", "Loudness is on", "loudness on the NAME is on")),
            _ => {}
        }
    }
}

fn receiver(o: &mut Vec<Row>, dd: &Element, c: &Element, ins: &Choices) {
    let all = plugs(dd, false);
    let (outs, heard) = (by_name(&all), by_name(&all.into_iter().filter(|p| p.audio).collect::<Vec<_>>()));
    keys(o, POWER);
    if yes(c, "has_discrete_input_select") && !ins.is_empty() {
        let which = || list("INPUT", "Input", "INTEGER", ins.clone());
        o.push(cmd("SET_INPUT", "Input", "Set the input", &format!("Set the input to {{0}} on the NAME{}", on(&outs, 1)), and(which(), any_output(&outs))));
        if !outs.is_empty() { o.push(row(true, "CURRENT_INPUT", "Input", "Input", &format!("the current input on the NAME{} is {{op}} {{0}}", on(&outs, 1)), Cmp::Equal, and(which(), output(&outs)))) }
    }
    if yes(c, "has_toad_input_select") { keys(o, &["INPUT_TOGGLE"]) }
    sound(o, c, "receiver", &heard);
    let modes: Choices = c.child("surround_modes").into_iter().flat_map(|l| l.children_named("surround_mode")).map(|m| (get(m, "id"), get(m, "name"))).filter(|m| !m.0.is_empty()).collect();
    if yes(c, "has_discrete_surround_mode_select") && !modes.is_empty() {
        let which = || list("SURROUND_MODE", "Surround mode", "INTEGER", modes.clone());
        o.push(cmd("SET_SURROUND_MODE", "Sound", "Set the surround mode", &format!("Set the surround mode to {{0}} on the NAME{}", on(&heard, 1)), and(which(), any_output(&heard))));
        if !heard.is_empty() { o.push(row(true, "CURRENT_SURROUND_MODE", "Sound", "Surround mode", &format!("the current surround mode on the NAME{} is {{op}} {{0}}", on(&heard, 1)), Cmp::Equal, and(which(), output(&heard)))) }
    }
    if yes(c, "has_toad_surround_mode_select") { keys(o, &["PULSE_SUR_UP"]) }
    keys(o, DIGITS);
    keys(o, &["DASH", "STAR", "POUND"]);
    power(o);
}

/// The plugs of a switch: all of them by number, and a name that is there twice says which one it is.
fn numbered(dd: &Element, input: bool) -> Vec<Plug> {
    let mut l = plugs(dd, input);
    l.sort_by_key(|p| p.id);
    let twice: Vec<bool> = l.iter().map(|p| l.iter().filter(|x| x.name == p.name).count() > 1).collect();
    for (p, twice) in l.iter_mut().zip(twice) { if twice { p.name += if p.audio { " (audio)" } else { " (video)" } } }
    l
}
/// A switch or an amplifier: every line names one output, and a condition has the comparison in its name.
fn switch(o: &mut Vec<Row>, dd: &Element, c: &Element) {
    let of = |l: &[Plug], heard: bool| -> Choices { l.iter().filter(|p| p.audio || !heard).map(|p| (p.id.to_string(), p.name.clone())).collect() };
    let (ins, outs) = (numbered(dd, true), numbered(dd, false));
    let (from, to, heard) = (of(&ins, false), of(&outs, false), of(&outs, true));
    if to.is_empty() { return }
    // With one output its name still belongs in the sentence.
    let named = |l: &Choices, n: usize| if l.len() > 1 { format!("{{{n}}}") } else { l.first().map(|x| x.1.clone()).unwrap_or_default() };
    let none = || fixed("INPUT", "INTEGER", "0");
    let test = |mut p: Vec<Prm>| { p.push(none()); p };
    let has = |n: &str| ["consumer", "provider"].iter().any(|s| num(c, &format!("{n}_{s}_count")).unwrap_or(0.0) > 0.0);
    if !from.is_empty() {
        let (a, v) = (has("audio"), has("video"));
        let ways: &[(&str, &str, bool, bool)] = if a && v { &[("", " (Audio and Video)", true, true), (", sound only", " (Audio Only)", true, false), (", picture only", " (Video Only)", false, true)] } else { &[("", "", a, v)] };
        let flag = |b: bool| if b { "True" } else { "False" };
        for (label, end, a, v) in ways {
            let mut p = and(list("INPUT", "Input", "INTEGER", from.clone()), output(&to));
            p.extend([fixed("AUDIO", "INTEGER", flag(*a)), fixed("VIDEO", "INTEGER", flag(*v))]);
            o.push(cmd("SET_INPUT", "Input", &format!("Set the input{label}"), &format!("NAME Connect {} to {{0}}{end}", named(&to, 1)), p));
        }
        o.push(cmd("DISCONNECT_OUTPUT", "Input", "Disconnect an output", &format!("NAME Disconnect {}", named(&to, 0)), output(&to)));
        o.push(row(true, "CURRENT_INPUT", "Input", "Input", &format!("NAME {} is {{op}} {{0}}", named(&to, 1)), Cmp::Ending(SAME), and(list("INPUT", "Input", "INTEGER", from.clone()), output(&to))));
    }
    // Decibels, when the switch counts in them.
    let db = yes(c, "use_db_tone_values");
    let between = |min: &str, max: &str| if db { (num(c, min).unwrap_or(0.0), num(c, max).unwrap_or(100.0)) } else { (0.0, 100.0) };
    let gained = { let l = of(&ins, true); if l.is_empty() { from } else { l } };
    if yes(c, "has_discrete_input_select") && !gained.is_empty() {
        let (lo, hi) = between("input_gain_min_value", "input_gain_max_value");
        let (level, which) = (|| range("LEVEL", "Gain", "INTEGER", lo, hi, ""), || list("INPUT", "Input", "INTEGER", gained.clone()));
        o.push(cmd("SET_INPUTGAIN_LEVEL", "Input", "Set the gain of an input", "NAME Set input gain on {1} to {0}", vec![level(), which()]));
        o.push(row(true, "CURRENT_INPUTGAIN", "Input", "Input gain", "NAME Gain on Input {1} Level is {op} {0}", Cmp::Ending(ENDINGS), vec![level(), which(), fixed("OUTPUT", "INTEGER", &to[0].0)]));
    }
    if heard.is_empty() { return }
    let (me, second) = (named(&heard, 0), named(&heard, 1));
    for (what, group, set, held, _, ask) in LEVELS {
        let (lo, hi) = if matches!(what, "bass" | "treble") { between("use_tone_min_value", "use_tone_max_value") } else { (0.0, 100.0) };
        let level = || range("LEVEL", "Level", "INTEGER", lo, hi, "");
        if yes(c, &format!("has_discrete_{what}_control")) {
            o.push(cmd(set, group, &format!("Set the {what}"), &format!("NAME Set {what} on {second} to {{0}}"), and(level(), output(&heard))));
            o.push(row(true, ask, group, what, &format!("NAME {what} on {second} is {{op}} {{0}}"), Cmp::Ending(ENDINGS), test(and(level(), output(&heard)))));
        }
        if yes(c, &format!("has_up_down_{what}_control")) {
            for (name, (label, say)) in held.into_iter().zip([("up", "Pulse {} Up"), ("up (start)", "Start increasing {}"), ("up (stop)", "Stop increasing {}"), ("down", "Pulse {} Down"), ("down (start)", "Start decreasing {}"), ("down (stop)", "Stop decreasing {}")]) {
                o.push(cmd(name, group, &format!("{what} {label}"), &format!("NAME {} on {me}", say.replace("{}", what)), output(&heard)));
            }
        }
    }
    // `(on, off, toggle, is on, is off)`
    type Turn = (&'static str, &'static str, &'static str, [&'static str; 5], bool, bool);
    let turns: [Turn; 3] = [
        ("Mute", "Volume", "muted", ["MUTE_ON", "MUTE_OFF", "MUTE_TOGGLE", "MUTE_IS_ON", "MUTE_IS_OFF"], yes(c, "has_discrete_mute_control"), yes(c, "has_toggle_mute_control")),
        ("Loudness", "Sound", "", ["LOUDNESS_ON", "LOUDNESS_OFF", "LOUDNESS_TOGGLE", "LOUDNESS_IS_ON", "LOUDNESS_IS_OFF"], yes(c, "has_discrete_loudness_control"), yes(c, "has_toggle_loudness_control")),
        ("Mono Sum", "Sound", "", ["MONOSUM_ON", "MONOSUM_OFF", "MONOSUM_TOGGLE", "MONOSUM_IS_ON", "MONOSUM_IS_OFF"], yes(c, "has_mono_sum_control"), yes(c, "has_mono_sum_control")),
    ];
    for (what, group, state, [turn_on, turn_off, toggle, on, off], discrete, turns) in turns {
        let (small, muted) = (what.to_lowercase(), !state.is_empty());
        if discrete {
            let (a, b) = if muted { ("Mute".to_string(), "Unmute".to_string()) } else { (format!("{what} on"), format!("{what} off")) };
            o.push(cmd(turn_on, group, &a, &format!("NAME Set {what} on {me} to ON"), output(&heard)));
            o.push(cmd(turn_off, group, &b, &format!("NAME Set {what} on {me} to OFF"), output(&heard)));
            let (a, b) = if muted { ("Is muted".to_string(), "Is not muted".to_string()) } else { (format!("{what} is on"), format!("{what} is off")) };
            o.push(row(true, on, group, &a, &if muted { format!("NAME {me} is Muted") } else { format!("NAME {what} on {me} is On") }, STORED, test(output(&heard))));
            o.push(row(true, off, group, &b, &if muted { format!("NAME {me} is NOT Muted") } else { format!("NAME {what} on {me} is Off") }, STORED, test(output(&heard))));
        }
        if turns { o.push(cmd(toggle, group, &format!("Toggle {small}"), &format!("NAME Toggle {what} on {me}"), output(&heard))) }
    }
    if yes(c, "has_max_vol_control") {
        let level = || range("LEVEL", "Level", "INTEGER", 0.0, 100.0, "");
        o.push(cmd("SET_MAXVOLUME", "Volume", "Set the maximum volume", &format!("NAME Set Max Volume on {second} to {{0}}"), and(level(), output(&heard))));
        o.push(row(true, "CURRENT_MAXVOL", "Volume", "Maximum volume", &format!("NAME Max Volume on {second} is {{op}} {{0}}"), Cmp::Ending(ENDINGS), test(and(level(), output(&heard)))));
    }
    if yes(c, "has_audio_mode_control") {
        // Spelled like this in the controller.
        for (set, ask, label) in [("SET_AUDIOMODE_BYPASS", "ADUIO_MODE_BYPASS", "Bypass"), ("SET_AUDIOMODE_TONECONTROL", "ADUIO_MODE_TONE_CONTROL", "Tone Control"), ("SET_AUDIOMODE_EQ", "ADUIO_MODE_EQ", "Equalizer")] {
            o.push(cmd(set, "Sound", &format!("Audio mode: {}", label.to_lowercase()), &format!("NAME Set Audio Mode on {me} to {label}"), output(&heard)));
            o.push(row(true, ask, "Sound", &format!("Audio mode is {}", label.to_lowercase()), &format!("NAME Audio Mode on {me} is set to {label}"), STORED, test(output(&heard))));
        }
    }
    if yes(c, "has_eq_preset_control") {
        let which = |n| list(n, "Equalizer", "INTEGER", EQUALIZERS.iter().enumerate().map(|(i, n)| ((i + 1).to_string(), n.to_string())).collect());
        o.push(cmd("SET_EQPRESET", "Sound", "Set the equalizer", &format!("NAME Set EQ Preset on {second} to {{0}}"), and(which("INDEX"), output(&heard))));
        o.push(row(true, "AUDIO_EQ_PRESET", "Sound", "Equalizer is", &format!("NAME Equalizer on {second} is {{0}}"), STORED, test(and(which("LEVEL"), output(&heard)))));
    }
}

fn tuner(o: &mut Vec<Row>, dd: &Element, c: &Element, ins: &Choices, satellite: bool) {
    let not = |n: &str| get(c, n).eq_ignore_ascii_case("false");
    keys(o, POWER);
    let bands: Vec<(f64, f64)> = if satellite { vec![(0.0, 255.0)] } else { plugs(dd, true).iter().filter_map(|p| match p.class.as_str() { "RF_FM" => Some((87.5, 107.9)), "RF_AM" => Some((520.0, 1710.0)), "RF_XM" => Some((0.0, 255.0)), _ => None }).collect() };
    let (lo, hi) = bands.iter().copied().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap_or((1.0, 10000.0));
    // An FM station has a point in it.
    let whole = !bands.iter().any(|b| b.1 == 107.9);
    let station = || range("CHANNEL", "Channel", if whole { "INTEGER" } else { "INT" }, lo, hi, "");
    if !satellite {
        if yes(c, "has_discrete_input_select") && !ins.is_empty() {
            o.push(cmd("SET_INPUT", "Input", "Set the input", "Set Input on NAME to {0}", vec![list("INPUT", "Input", "STRING", ins.clone())]));
            o.push(row(true, "CURRENT_INPUT", "Input", "Input", "the NAME current input is {op} {0}", Cmp::Equal, vec![list("INPUT", "Input", "INTEGER", ins.clone())]));
        }
        if yes(c, "has_toad_input_select") { o.push(cmd("INPUT_TOGGLE", "Input", "Next input", "Toggle input on NAME", vec![])) }
    }
    if !not("has_discrete_channel_select") { o.push(cmd(if satellite { "XM_SELECT_CHANNEL" } else { "SET_CHANNEL" }, "Channel", "Set the channel", "Set channel on NAME to {0}", vec![station()])) }
    if !not("has_tune_up_down") {
        for (name, (label, say)) in held!("CH").into_iter().zip([("up", "Pulse channel up"), ("up (start)", "Start channel increasing"), ("up (stop)", "Stop channel increasing"), ("down", "Pulse channel down"), ("down (start)", "Start channel decreasing"), ("down (stop)", "Stop channel decreasing")]) {
            o.push(cmd(name, "Channel", &format!("Channel {label}"), &format!("{say} on NAME"), vec![]));
        }
    }
    if !satellite {
        if !not("has_search_up_down") { o.extend([cmd("SCAN_FWD", "Channel", "Search forward", "Search forward on NAME", vec![]), cmd("SCAN_REV", "Channel", "Search back", "Search backwards on NAME", vec![])]) }
        let count = num(c, "preset_count").unwrap_or(0.0) as i64;
        if yes(c, "has_discrete_preset") && count > 0 {
            // Shown from 1, sent from 0.
            o.push(cmd("SET_PRESET", "Presets", "Go to a preset", "Select preset channel to {0} on NAME", vec![list("PRESET", "Preset", "INTEGER", (0..count).map(|i| (i.to_string(), (i + 1).to_string())).collect())]));
        }
        if yes(c, "has_preset_up_down") { o.extend([cmd("PRESET_UP", "Presets", "Next preset", "Set to next preset channel on NAME", vec![]), cmd("PRESET_DOWN", "Presets", "Previous preset", "Set to previous preset channel on NAME", vec![])]) }
        if yes(c, "has_discrete_preset") && count > 0 { keys(o, DIGITS) }
    }
    power(o);
    // The controller drops what stands behind the point when it compares a station, so FM is not offered.
    if whole { o.push(row(true, "LAST_CHANNEL", "Channel", "Channel", "the NAME current channel is {op} {0}", Cmp::All, vec![station()])) }
}

/// The events of one of these: `(whether it can come, number, sentence, group)`.
pub fn events(control: &str, dd: &Element, c: &Element) -> Vec<(bool, i64, String, String)> {
    let mut o: Vec<(bool, i64, String, String)> = vec![];
    match control {
        "receiver" => {
            for (id, t) in [(1, "When NAME turns on"), (2, "When NAME turns off")] { o.push((true, id, t.into(), "Power".into())) }
            let (ins, outs) = (plugs(dd, true), plugs(dd, false));
            for out in outs.iter().filter(|p| p.audio) {
                let (n, name) = (out.id % 1000, &out.name);
                let mut add = |on: bool, id: i64, t: String| if !o.iter().any(|e| e.1 == id) { o.push((on, id, t, name.clone())) };
                add(yes(c, "has_discrete_volume_control") || yes(c, "has_up_down_volume_control"), 600 + n, format!("When volume level changes on {name}"));
                add(yes(c, "has_discrete_mute_control") || yes(c, "has_toggle_mute_control"), 1100 + n, format!("When mute state changes on {name}"));
                add(yes(c, "has_discrete_surround_mode_select") || yes(c, "has_toad_surround_mode_select"), 500 + n, format!("When surround mode changes on {name}"));
                for i in ins.iter().filter(|i| i.audio).chain(ins.iter().filter(|i| !i.audio)) { add(yes(c, "has_discrete_input_select"), 1500 + n * 100 + i.id % 1000, format!("When input on {name} changes to {}", i.name)) }
            }
        }
        "avswitch" => {
            let has = |w: &str| yes(c, &format!("has_discrete_{w}_control")) || yes(c, &format!("has_up_down_{w}_control")) || yes(c, &format!("has_toggle_{w}_control"));
            // The controller counts by the number of the plug. Composer counts by its place in the list, which is another number as soon as a switch has picture and sound: those scripts never run.
            let mut add = |on: bool, base: i64, p: &Plug, t: String, group: &str| { let id = base + p.id % 1000; if p.id % 1000 < 100 && !o.iter().any(|e| e.1 == id) { o.push((on, id, t, group.into())) } };
            for p in &numbered(dd, false) {
                for (sound, on, base, t) in [
                    (false, true, 2200, "input changes"), (true, has("volume"), 600, "volume level changes"), (true, has("bass"), 700, "bass level changes"), (true, has("treble"), 800, "treble level changes"), (true, has("balance"), 900, "balance value changes"),
                    (true, has("loudness"), 2000, "loudness state changes"), (true, has("mute"), 2100, "mute state changes"),
                    // Composer offers it, and it never comes.
                    (true, false, 100, "any audio setting changes"),
                ] {
                    if p.audio || !sound { add(on, base, p, format!("When {t} on {}", p.name), &p.name) }
                }
            }
            for p in &numbered(dd, true) {
                let (on, base, what) = if p.audio { (yes(c, "has_audio_signal_sense"), 400, "audio") } else { (yes(c, "has_video_signal_sense"), 200, "video") };
                for (more, t) in [(0, "starts"), (100, "stops")] { add(on, base + more, p, format!("When {what} {t} being sensed on {}", p.name), "Signal") }
            }
        }
        _ => for e in dd.child("events").into_iter().flat_map(|l| l.children_named("event")) {
            let Some(id) = num(e, "id").map(|n| n as i64).filter(|_| !get(e, "description").is_empty()) else { continue };
            let set = |n: &str| yes(c, &format!("has_discrete_{n}"));
            let on = match (control, id) {
                ("tv", 5) => set("volume_control"), ("tv", 7) => set("channel_select"), ("tv", 8) => set("input_select"),
                ("tv", 9) => set("bass_control"), ("tv", 10) => set("treble_control"), ("tv", 11) => set("balance_control"), ("tv", 12) => set("loudness_control"), ("tv", 13) => set("mute_control"),
                // This one never comes.
                ("tv", 100) => false,
                ("discchanger", 6) => yes(c, "has_direct_disk_access") || yes(c, "has_discrete_disc_button"),
                ("media_player", 6 | 7) | ("tunerXM", 8) => false,
                ("discchanger" | "dvd" | "cd", 7) => yes(c, "has_direct_track_access"),
                _ => true,
            };
            let text = get(e, "description");
            o.push((on, id, if text.is_empty() { get(e, "name") } else { text }, "Events".into()));
        },
    }
    o
}
