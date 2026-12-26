//! What controllers and streaming amplifiers bring to scripts. Names, numbers and sentences are those of Composer Pro (`ControllerBase` and
//! `ControllerAmpBase` in `Control4.Common.dll`). The lines belong to the device itself, not to its part.
use c4_ctx::c4_core::xml::Element;
use serde_json::Value;

use crate::av::{ENDINGS, SAME, and, output, plugs};
use crate::proxies::{Cmp, Prm, Row, cmd, fixed, get, list, num, range, row, yes};

type Choices = Vec<(String, String)>;

const BOXES: [&str; 10] = ["core1", "core3", "core5", "corelite", "ea1", "ea3", "ea5", "lumabr4", "ca1", "ca10"];
/// The inputs of a streaming amplifier that have a gain, in their order, and how many outputs it has. `None`: it is none.
pub(crate) fn amplifier(kind: &str) -> Option<(&'static [&'static str], i64)> {
    Some(match kind.strip_prefix("control4_")? {
        "sa1" | "eastrmamp1" | "eastrmpre1" | "esstrmspkr5" => (&["Analog Audio In", "Digital Coax Audio In", "Digital Optical Audio In"], 1),
        "trident1" => (&["Analog Audio In"], 1),
        "esstrmsndbr3ch" => (&["Analog Audio In", "HDMI Audio In", "Digital Optical Audio In"], 1),
        "eastrmpre4" => (&["Analog Audio In", "Digital Audio In"], 4),
        _ => return None,
    })
}
pub(crate) fn knows(kind: &str) -> bool { amplifier(kind).is_some() || kind.strip_prefix("control4_").is_some_and(|k| BOXES.contains(&k)) }

/// The sounds an amplifier has, out of its own state: its presets in their order (the last five are a person's own), and its Dolby modes.
pub(crate) fn sounds(state: &str) -> Option<Element> {
    // It has several roots.
    let all = Element::parse(&format!("<all>{state}</all>")).ok()?;
    let one = |tag: &str, name: String| Element { name: tag.into(), text: name, ..Element::default() };
    let mut children: Vec<Element> = all.iter("eqPreset").filter(|p| get(p, "type") == "default").map(|p| one("preset", get(p, "name"))).collect();
    if !children.is_empty() {
        // Every output has its own five. A name may have a comma in it, and only some amplifiers keep their names apart.
        let mut own: Vec<Vec<String>> = all.iter("customEq").filter_map(|e| serde_json::from_str::<Vec<Value>>(e.text.trim()).ok()).map(|l| l.iter().map(|x| x["name"].as_str().unwrap_or_default().to_string()).collect()).collect();
        if own.is_empty() { own = all.iter("customEqNames").map(|e| e.text.split(',').map(str::to_string).collect()).collect() }
        for i in 0..5 {
            let mut l: Vec<&str> = vec![];
            for n in own.iter().filter(|n| n.len() == 5).map(|n| n[i].trim()) { if !n.is_empty() && !l.contains(&n) { l.push(n) } }
            children.push(one("preset", if l.is_empty() { format!("Custom {}", i + 1) } else { l.join(" / ") }));
        }
    }
    children.extend(all.iter("dolbyModeStrings").flat_map(|e| e.text.split(',')).map(str::trim).filter(|m| !m.is_empty()).map(|m| one("dolby", m.into())));
    Some(Element { name: "sounds".into(), children, ..Element::default() })
}

pub(crate) fn rows(kind: &str, dd: &Element, c: &Element, sounds: Option<&Element>) -> Vec<Row> {
    let mut o = vec![];
    if matches!(kind, "control4_network_mediastorage" | "control4_usb_mediastorage" | "control4_esata_mediastorage") { o.push(scan()) }
    let Some((gains, zones)) = amplifier(kind) else { return o };
    let named = |input: bool, from: i64, n: i64| -> Choices {
        let mut l: Vec<_> = plugs(dd, input).into_iter().filter(|p| (from..from + n).contains(&p.id)).collect();
        l.sort_by_key(|p| p.id);
        l.into_iter().map(|p| (p.id.to_string(), p.name)).collect()
    };
    let (ins, outs) = (named(true, 3000, 3), named(false, 4000, zones));
    if outs.is_empty() { return o }
    // With one output its name still belongs in the sentence.
    let me = |n: usize| if outs.len() > 1 { format!("{{{n}}}") } else { outs[0].1.clone() };
    let (first, second) = (me(0), me(1));
    let out = || output(&outs);
    // Every question also names an input.
    let test = |mut p: Vec<Prm>| { p.push(fixed("INPUT", "INTEGER", "3000")); p };
    let level = || range("LEVEL", "Level", "INTEGER", 0.0, 100.0, "");
    // Halves are sent, and called a whole number.
    let tone = |name, label| Prm { ty: "INTEGER", ..range(name, label, "FLOAT", -12.0, 12.0, "dB") };
    let hide = |no: bool, r: Row| Row { no: no.then_some(""), ..r };

    // More than the inputs of this list must never be asked about: that ends the whole controller (seen on 3.4.2 and 4.3.0).
    let gained: Choices = gains.iter().enumerate().map(|(i, n)| (i.to_string(), n.to_string())).collect();
    // On the sound bar this number is kept, and the gains it works with stay as they are.
    let deaf = kind == "control4_esstrmsndbr3ch";
    for (i, x) in outs.iter().enumerate() { o.push(hide(deaf || i > 0, cmd("SET_INPUTGAIN_LEVEL", "Input", "Set the gain of an input", "NAME Set input gain on {1} to {0}", vec![tone("val", "Gain"), list("audioInput", "Input", "INTEGER", gained.clone()), fixed("OUTPUT", "INTEGER", &x.0)]))) }
    let at = gained.iter().map(|(i, n)| (format!("300{i}"), n.clone())).collect();
    o.push(hide(deaf, row(true, "CURRENT_INPUTGAIN", "Input", "Input gain", "NAME Input Gain Level on {1} is {op} {0}", Cmp::Twice(ENDINGS), vec![tone("LEVEL", "Gain"), list("INPUT", "Input", "INTEGER", at), fixed("OUTPUT", "INTEGER", &outs[0].0)])));
    if !ins.is_empty() { o.push(row(true, "CURRENT_INPUT", "Input", "Input", &format!("NAME Selected Input{} is {{op}} {{0}}", if outs.len() > 1 { " on {1}" } else { "" }), Cmp::Twice(SAME), and(list("INPUT", "Input", "INTEGER", ins), out()))) }

    o.push(cmd("SET_VOLUME_LEVEL", "Volume", "Set the volume", &format!("NAME Set volume on {second} to {{0}}"), and(level(), out())));
    for (name, label, say) in [
        ("PULSE_VOL_UP", "Volume up", "Pulse Volume Up"), ("START_VOL_UP", "Volume up (start)", "Start increasing volume"), ("STOP_VOL_UP", "Volume up (stop)", "Stop ramping volume"),
        ("PULSE_VOL_DOWN", "Volume down", "Pulse Volume Down"), ("START_VOL_DOWN", "Volume down (start)", "Start decreasing volume"), ("STOP_VOL_DOWN", "Volume down (stop)", "Stop ramping volume"),
    ] { o.push(cmd(name, "Volume", label, &format!("NAME {say} on {first}"), out())) }
    o.push(row(true, "CURRENT_VOLUME", "Volume", "Volume", &format!("NAME Volume on {second} is {{op}} {{0}}"), Cmp::Twice(ENDINGS), test(and(level(), out()))));
    // With several outputs there is no tone control.
    let single = zones == 1;
    if single {
        for (what, set, up, down, ask) in [("Bass", "SET_BASS_LEVEL", "PULSE_BASS_UP", "PULSE_BASS_DOWN", "CURRENT_BASS"), ("Treble", "SET_TREBLE_LEVEL", "PULSE_TREBLE_UP", "PULSE_TREBLE_DOWN", "CURRENT_TREBLE")] {
            let small = what.to_lowercase();
            o.push(cmd(set, "Sound", &format!("Set the {small}"), &format!("NAME Set {small} on {second} to {{0}}"), and(tone("LEVEL", "Level"), out())));
            for (name, way) in [(up, "Up"), (down, "Down")] { o.push(cmd(name, "Sound", &format!("{what} {}", way.to_lowercase()), &format!("NAME Pulse {what} {way} on {first}"), out())) }
            o.push(row(true, ask, "Sound", what, &format!("NAME {what} Level on {second} is {{op}} {{0}}"), Cmp::Twice(ENDINGS), test(and(tone("LEVEL", "Level"), out()))));
        }
    }
    let state = |what: &str, on: &str, off: &str| [on, off].map(|s| format!("NAME {}", s.replace("OUT", &first).replace("WHAT", what)));
    for (what, group, [on, off, toggle], [is_on, is_off], labels, [yes, no], there) in [
        ("Mute", "Volume", ["MUTE_ON", "MUTE_OFF", "MUTE_TOGGLE"], ["MUTE_IS_ON", "MUTE_IS_OFF"], ["Mute", "Unmute", "Toggle mute", "Is muted", "Is not muted"], state("", "OUT is Muted", "OUT is NOT Muted"), true),
        ("Loudness", "Sound", ["LOUDNESS_ON", "LOUDNESS_OFF", "LOUDNESS_TOGGLE"], ["LOUDNESS_IS_ON", "LOUDNESS_IS_OFF"], ["Loudness on", "Loudness off", "Toggle loudness", "Loudness is on", "Loudness is off"], state("Loudness", "WHAT on OUT is On", "WHAT on OUT is Off"), single),
        ("Mono Sum", "Sound", ["MONOSUM_ON", "MONOSUM_OFF", "MONOSUM_TOGGLE"], ["MONOSUM_IS_ON", "MONOSUM_IS_OFF"], ["Mono sum on", "Mono sum off", "Toggle mono sum", "Mono sum is on", "Mono sum is off"], state("", "OUT is Mono Summed", "OUT is NOT Mono Summed"), true),
        ("Virtual Surround", "Sound", ["VIRTUALSURROUND_ON", "VIRTUALSURROUND_OFF", "VIRTUALSURROUND_TOGGLE"], ["VIRTUALSURROUND_IS_ON", "VIRTUALSURROUND_IS_OFF"], ["Virtual surround on", "Virtual surround off", "Toggle virtual surround", "Virtual surround is on", "Virtual surround is off"], state("Virtual Surround", "OUT WHAT is ON", "OUT WHAT is OFF"), crate::proxies::yes(c, "virtual_surround")),
    ] {
        if !there { continue }
        o.push(cmd(on, group, labels[0], &format!("NAME Set {what} on {first} to ON"), out()));
        o.push(cmd(off, group, labels[1], &format!("NAME Set {what} on {first} to OFF"), out()));
        o.push(cmd(toggle, group, labels[2], &format!("NAME Toggle {what} on {first}"), out()));
        o.push(row(true, is_on, group, labels[3], &yes, Cmp::Twice(&[]), test(out())));
        o.push(row(true, is_off, group, labels[4], &no, Cmp::Twice(&[]), test(out())));
    }
    o.push(cmd("SET_MAX_VOLUME", "Volume", "Set the maximum volume", &format!("NAME Set max volume on {second} to {{0}}"), and(level(), out())));
    o.push(row(true, "CURRENT_MAXVOLUME", "Volume", "Maximum volume", &format!("NAME Max Volume on {second} is {{op}} {{0}}"), Cmp::Twice(ENDINGS), test(and(level(), out()))));

    let known = |tag: &str| -> Vec<String> { sounds.into_iter().flat_map(|s| s.children_named(tag)).map(|p| p.text.clone()).collect() };
    let presets = known("preset");
    if !presets.is_empty() {
        // A command counts them from 0, a question from 1.
        let numbered = |from: usize, name: bool| -> Choices { presets.iter().enumerate().map(|(i, n)| (if name { format!("{i},{n}") } else { (i + from).to_string() }, n.clone())).collect() };
        o.push(cmd("SET_EQPRESET", "Sound", "Set the equalizer", &format!("NAME Set EQ Preset on {second} to {{0}}"), and(list("eq_index", "Equalizer", "INTEGER", numbered(0, true)).sent("eq_index,name"), out())));
        o.push(row(true, "EQPRESET", "Sound", "Equalizer", &format!("NAME EQ Preset on {second} is {{op}} {{0}}"), Cmp::Twice(SAME), test(and(list("LEVEL", "Equalizer", "INTEGER", numbered(1, false)), out()))));
    }
    if single && kind != "control4_trident1" {
        let by = || range("LEVEL", "By", "INTEGER", -12.0, 12.0, "dB");
        o.push(cmd("SET_SUBWOOFER_VOLUME_OFFSET", "Sound", "Make the subwoofer louder or softer than the rest", &format!("NAME Set subwoofer volume offset on {second} to {{0}}"), and(by(), out())));
        o.push(row(true, "CURRENT_SUBVOLOFFSET", "Sound", "How much louder the subwoofer is", &format!("NAME Subwoofer Volume Offset on {second} is {{op}} {{0}}"), Cmp::Twice(ENDINGS), test(and(by(), out()))));
    }
    let modes: Choices = known("dolby").into_iter().map(|m| { let said = if m == "stereo35channel" { "Stereo 3/5 Channel".to_string() } else { format!("{}{}", m[..1].to_uppercase(), &m[1..]) }; (m, said) }).collect();
    if !modes.is_empty() {
        // Composer writes the number of the plug here, and then nothing happens. The controller counts its outputs from 0.
        for (at, no) in [("0", false), ("4000", true)] { o.push(hide(no, cmd("SET_DOLBY_MODE", "Sound", "Set the Dolby mode", &format!("NAME Set Dolby Mode on {} to {{0}}", outs[0].1), vec![list("name", "Mode", "STRING", modes.clone()), fixed("OUTPUT", "INTEGER", at)]))) }
    }
    // An older controller takes these and does nothing.
    let light = yes(c, "ryff_director");
    for (name, label, text) in [("FRONT_LED_DISABLED_ON", "Turn the light on its front off", "NAME Set Disable Front LED to ON"), ("FRONT_LED_DISABLED_OFF", "Turn the light on its front on", "NAME Set Disable Front LED to OFF"), ("FRONT_LED_DISABLED_TOGGLE", "Toggle the light on its front", "NAME Toggle Disable Front LED")] {
        o.push(hide(!light, cmd(name, "Light on its front", label, text, vec![fixed("OUTPUT", "INTEGER", &outs[0].0)])));
    }
    o
}

/// A disk or share with music looks for new files. As Composer's page writes it when it opens.
fn scan() -> Row {
    let (music, video) = ([".mp3", ".flac", ".m4a", ".aif", ".aiff", ".wav", ".wma", ".ogg", ".aac"], ["VIDEO_TS.IFO", ".iso", ".avi", ".wmv", ".mpg", ".mp4", ".mov", ".mkv", ".divx"]);
    let files = |l: &[&str]| l.iter().map(|e| format!("<extension>{e}</extension>")).collect::<String>();
    let xml = format!(
        "<xml><directory/><audio_extensions>{}</audio_extensions><video_extensions>{}</video_extensions><do_server_lookup>True</do_server_lookup><setImageFromLookup>False</setImageFromLookup><sync_items>True</sync_items><kill_orphans>True</kill_orphans><add_items>True</add_items><playlists>True</playlists><iTunes>True</iTunes></xml>",
        files(&music), files(&video),
    );
    let text = format!("Scan NAME Audio:{} Video:{} Lookup:Yes SetImageFromLookup:No Remove:Yes Sync:Yes Playlists:Yes iTunes:Yes", music.join(","), video.join(","));
    cmd("START_SCAN", "Music and videos", "Look for new music and videos", &text, vec![fixed("xml", "XML", &xml)])
}

/// `(number, sentence, group)`. They come from the hardware: seen here are only those about a setting of an amplifier.
pub(crate) fn events(kind: &str, dd: &Element, c: &Element) -> Vec<(i64, String, String)> {
    let one = |l: &[&str]| kind.strip_prefix("control4_").is_some_and(|k| l.contains(&k));
    let mut o = vec![];
    let mut add = |on: bool, id: i64, text: String, g: &str| if on { o.push((id, text, g.to_string())) };
    for (on, id, what) in [
        (true, 200, "identify button is pressed"), (true, 201, "identify button is released"), (one(&["ca10"]), 202, "overall hardware fault is changed"),
        (one(&["sa1", "esstrmsndbr3ch", "eastrmamp1", "eastrmpre1", "esstrmspkr5"]), 204, "Play-Pause button is pressed"), (one(&["sa1"]), 203, "Volume Knob is pressed"),
        (one(&["esstrmsndbr3ch"]), 205, "Volume Up button is pressed"), (one(&["esstrmsndbr3ch"]), 206, "Volume Up button is released"), (one(&["esstrmsndbr3ch"]), 207, "Volume Down button is pressed"),
        (one(&["esstrmsndbr3ch"]), 208, "Volume Down button is released"), (one(&["esstrmsndbr3ch"]), 209, "Previous button is pressed"), (one(&["esstrmsndbr3ch"]), 210, "Next button is pressed"),
    ] { add(on, id, format!("When NAME {what}"), "Device") }
    let names: Vec<String> = get(c, "audio_sense_names").split(',').map(|n| n.trim().to_string()).collect();
    for i in 0..num(c, "audio_sense_count").unwrap_or(0.0) as usize {
        let name = names.get(i).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("input {}", i + 1));
        for (from, how) in [(225, "starts"), (250, "stops")] { add(true, from + i as i64, format!("When audio {how} being sensed on {name} of NAME"), "Audio sense") }
    }
    for i in 0..num(c, "trigger_count").unwrap_or(0.0) as i64 {
        for (from, how) in [(275, "activates"), (300, "deactivates")] { add(true, from + i, format!("When NAME trigger {} {how}", i + 1), "Triggers") }
    }
    let Some((_, zones)) = amplifier(kind) else { return o };
    let single = zones == 1;
    for p in plugs(dd, false).into_iter().filter(|p| (4000..4000 + zones).contains(&p.id)) {
        for (on, from, what) in [
            (true, 1200, "input changes"), (true, 600, "volume level changes"), (true, 1100, "mute state changes"), (single, 1000, "loudness state changes"), (single, 700, "bass level changes"), (single, 800, "treble level changes"),
            (true, 1300, "max vol level changes"), (true, 1400, "mono summing state changes"), (single, 1500, "crossover frequency changes"), (single, 1600, "equalizer settings changes"),
            (yes(c, "virtual_surround"), 1700, "virtual surround settings changes"), (single && kind != "control4_trident1", 1900, "subwoofer volume offset settings changes"),
        ] { add(on, from + p.id - 4000, format!("When {what} on {}", p.name), &p.name) }
    }
    o
}

#[cfg(test)]
mod tests {
    use crate::actions::{action_of, build};
    use serde_json::json;

    #[test]
    fn an_amplifier_speaks_as_composer_does() {
        let p = crate::sample::others();
        let line = |tag: &str, name: &str, word: &str, l: &[(&str, &str)]| {
            let ps: String = l.iter().map(|(n, v)| format!("<param><name>{n}</name><value type=\"INTEGER\"><static>{v}</static></value></param>")).collect();
            let (what, word) = if tag == "devicecommand" { ("command", String::new()) } else { ("name", format!("<conditional>{word}</conditional>")) };
            format!("<{tag} owneridtype=\"\" owneriditem=\"-1\"><{what}>{name}</{what}>{word}<params>{ps}</params></{tag}>")
        };
        let ask = |name, l: &[(&str, &str)]| line("deviceconditional", name, name, l);
        let opens = |device: i64, xml: &str| action_of(&p, if xml.contains("deviceconditional") { 2 } else { 1 }, device, "", xml).map(|a| (a["key"].as_str().unwrap().to_string(), a["values"].clone()));
        // Composer writes the output twice.
        let told = opens(171, &ask("CURRENT_VOLUME_GTE", &[("OUTPUT", "4002"), ("OUTPUT", "4002"), ("INPUT", "3000"), ("LEVEL", "40")])).unwrap();
        assert_eq!(told, ("pxc:CURRENT_VOLUME".into(), json!({ "logic": "GREATER_THAN_OR_EQUAL", "LEVEL": 40, "OUTPUT": "4002" })));
        assert_eq!(opens(170, &ask("MUTE_IS_ON", &[("OUTPUT", "4000"), ("INPUT", "3000")])).unwrap().0, "pxc:MUTE_IS_ON");
        // A command counts the presets from 0, a question from 1, and the own ones stand behind the others.
        let (key, values) = opens(170, &line("devicecommand", "SET_EQPRESET", "", &[("name", "Tom, his"), ("eq_index", "2"), ("OUTPUT", "4000")])).unwrap();
        assert_eq!((key.as_str(), &values["eq_index"]), ("px:SET_EQPRESET", &json!("2,Tom, his")));
        assert_eq!(build(&p, 170, None, "pxc:EQPRESET", &json!({ "logic": "EQUAL", "LEVEL": "3" }), false).unwrap().display, "If NAME EQ Preset on Stereo Out is = Tom, his");
        assert_eq!(build(&p, 171, None, "px:SET_EQPRESET", &json!({ "eq_index": "2,Custom 1 / Soft", "OUTPUT": "4001" }), false).unwrap().display, "NAME Set EQ Preset on Patio to Custom 1 / Soft");
        // Composer's line for the Dolby mode names the plug, and nothing happens. It can be read, and a new one is right.
        assert_eq!(opens(172, &line("devicecommand", "SET_DOLBY_MODE", "", &[("name", "movie"), ("OUTPUT", "4000")])).unwrap().0, "px:SET_DOLBY_MODE:1");
        assert!(build(&p, 172, None, "px:SET_DOLBY_MODE", &json!({ "name": "movie" }), false).unwrap().xml.contains("<static>0</static>"));
        // Asking about the gain of an input that is not there ends the controller.
        assert!(build(&p, 171, None, "pxc:CURRENT_INPUTGAIN", &json!({ "logic": "EQUAL", "LEVEL": 1.5, "INPUT": "3002" }), false).is_err());
        assert!(build(&p, 171, None, "pxc:CURRENT_INPUTGAIN", &json!({ "logic": "EQUAL", "LEVEL": 1.5, "INPUT": "3001" }), false).unwrap().xml.contains("CURRENT_INPUTGAIN_EQ<"));
    }
}
