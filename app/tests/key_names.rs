//! #87: every text that names a key goes through the kit, which writes the names of the system the program runs on
//! (`kit::keys::named`: Cmd, Option, Return and Delete on a Mac). This reads the source of the windows and fails, on every
//! system, where a text does it on its own.
use std::path::{Path, PathBuf};

/// The names of the keys of a PC that are called something else on a Mac, and "Exit", which is "Quit" there.
const PC: [&str; 7] = ["Ctrl", "Alt", "Enter", "Backspace", "Del", "Ins", "Exit"];
/// What writes the names itself: any text may stand in there.
const NAMES: [&str; 2] = ["named", "shown"];
/// What takes the key of a line and hands it to the kit: only the bare key may stand in there.
const LINES: [&str; 7] = ["item", "item_with", "item_letter", "danger", "risky", "one", "shows_key"];
/// Texts that stay as they are, and why. One that is not there any more has to go.
const STAY: &[(&str, &str, &str)] = &[
    ("app/src/hand.rs", "Ctrl", "what the pilot and an AI write to press a key"),
    ("app/src/hand.rs", "Alt", "the same"),
    ("app/src/hand.rs", "Ctrl+C", "the same"),
    ("app/src/hand.rs", "Ctrl+X", "the same"),
    ("app/src/hand.rs", "Ctrl+V", "the same"),
    ("app/src/pilot.rs", "Ctrl", "the same"),
    ("app/src/pilot.rs", "Alt", "the same"),
    ("app/crates/kit/src/keys.rs", "Ctrl", "the table itself"),
    ("app/crates/kit/src/keys.rs", "Alt", "the table itself"),
    ("app/crates/kit/src/keys.rs", "Enter", "the table itself"),
    ("app/crates/kit/src/keys.rs", "Backspace", "the table itself"),
    ("app/crates/kit/src/keys.rs", "Del", "the table itself"),
    ("app/crates/kit/src/keys.rs", "Ins", "the table itself"),
    ("app/crates/kit/src/keys.rs", "Exit", "the word itself"),
    ("app/crates/ui-shell/src/lib.rs", "Exit", "the command: src/mac_keys.rs calls it Quit on a Mac"),
    ("app/crates/ui-shell/src/composer_words.rs", "Exit", "a word of the original Composer, to be found under it"),
    ("app/crates/ui-shell/src/windows.rs", "Ctrl+click", "LISTS: the line that draws it names it"),
    ("app/crates/ui-shell/src/windows.rs", "Enter", "LISTS: the line that draws it names it"),
    ("app/crates/ui-connections/src/wires.rs", "Type a device or room, Enter connects the first free one", "HINT: named where it is shown"),
    ("app/crates/ui-connections/src/lib.rs", "Pick the TV, click HDMI 1, type the name of the player and press Enter.", "an About: the kit names it"),
    ("app/crates/ui-system/src/about.rs", "Type the first line, press Enter for the next key. A | goes to the lower line.", "an About: the kit names it"),
    ("app/crates/ui-media/src/media/mod.rs", "Ins", "the table of the menu: its line goes through the kit"),
    ("app/crates/ui-media/src/media/mod.rs", "Del", "the table of the menu: its line goes through the kit"),
    ("app/crates/ui-media/src/navigator/panel.rs", "Exit", "a key of a remote control"),
    ("app/crates/ui-script/src/flow.rs", "Del", "the key of a line in the menu: that goes through the kit"),
    ("app/crates/ui-tools/src/about.rs", "press Enter.", "an About: the kit names it"),
    ("app/crates/ui-tools/src/account.rs", "Enter the 10-digit registration code", "the verb, not the key"),
];

fn rust(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { if !matches!(p.file_name().and_then(|n| n.to_str()), Some("tests" | "examples" | "benches")) && !p.file_name().unwrap().to_string_lossy().starts_with("target") { rust(&p, out) } }
        else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
    }
}
/// A text in the source: its line, the calls it stands in (the innermost last), and itself.
struct Said { line: usize, calls: Vec<String>, text: String }
/// All texts of a file outside of its comments and tests.
fn texts(s: &str) -> Vec<Said> {
    let c: Vec<char> = s.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let word = |k: char| k.is_alphanumeric() || k == '_';
    let (mut out, mut i, mut line) = (vec![], 0, 1);
    // The open brackets, each with the name before it; `test`: a test was announced, `skip`: how deep it began.
    let (mut open, mut last, mut test, mut skip): (Vec<String>, String, bool, Option<usize>) = (vec![], String::new(), false, None);
    while i < c.len() {
        let k = c[i];
        if k == '\n' { line += 1 }
        if k == '/' && at(i + 1) == '/' { while i < c.len() && c[i] != '\n' { i += 1 } continue }
        if k == '/' && at(i + 1) == '*' {
            let mut deep = 0;
            loop {
                if at(i) == '/' && at(i + 1) == '*' { deep += 1; i += 2 } else if at(i) == '*' && at(i + 1) == '/' { deep -= 1; i += 2 } else { if at(i) == '\n' { line += 1 } i += 1 }
                if deep == 0 || i >= c.len() { break }
            }
            continue;
        }
        if c[i..].starts_with(&['#', '[', 't', 'e', 's', 't', ']']) || c[i..].starts_with(&"#[cfg(test)]".chars().collect::<Vec<_>>()[..]) { test = true }
        if word(k) {
            let from = i;
            while i < c.len() && word(c[i]) { i += 1 }
            last = c[from..i].iter().collect();
            let marks = (0..).take_while(|n| at(i + n) == '#').count();
            if matches!(last.as_str(), "r" | "br") && at(i + marks) == '"' {
                let from = i + marks + 1;
                i = from;
                while i < c.len() && !(c[i] == '"' && (1..=marks).all(|n| at(i + n) == '#')) { i += 1 }
                if skip.is_none() { out.push(Said { line, calls: open.clone(), text: c[from..i.min(c.len())].iter().collect() }) }
                line += c[from..i.min(c.len())].iter().filter(|x| **x == '\n').count();
                i += marks + 1;
            }
            continue;
        }
        match k {
            '"' => {
                let from = i + 1;
                i = from;
                while i < c.len() && c[i] != '"' { i += if c[i] == '\\' { 2 } else { 1 } }
                let to = i.min(c.len());
                if skip.is_none() { out.push(Said { line, calls: open.clone(), text: c[from..to].iter().collect() }) }
                line += c[from..to].iter().filter(|x| **x == '\n').count();
            }
            // A letter in quotes, or the name of a lifetime.
            '\'' if at(i + 1) == '\\' => { i += 3; while i < c.len() && c[i] != '\'' { i += 1 } }
            '\'' if at(i + 2) == '\'' => i += 2,
            '(' | '[' | '{' => {
                if k == '{' && test && skip.is_none() { skip = Some(open.len()); test = false }
                open.push(if k == '(' { std::mem::take(&mut last) } else { String::new() });
            }
            ')' | ']' | '}' => { open.pop(); if k == '}' && skip == Some(open.len()) { skip = None } }
            // `#[cfg(test)] use ..;`: over.
            ';' if skip.is_none() && test => test = false,
            _ => {}
        }
        // `format!(`: the name stays. Anything else between a name and a bracket means that it is not a call.
        if k != '!' && !k.is_whitespace() { last.clear() }
        i += 1;
    }
    out
}
fn pc(text: &str) -> bool { text.split(|c: char| !c.is_alphanumeric()).any(|w| PC.contains(&w)) }

#[test]
fn every_text_that_names_a_key_goes_through_the_kit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = vec![];
    for d in ["app/src", "app/crates", "net/crates/ui-net"] { rust(&root.join(d), &mut files) }
    assert!(files.len() > 100, "the source is not where this looks: {}", files.len());
    files.sort();
    let (mut wrong, mut used, mut seen) = (vec![], vec![false; STAY.len()], 0);
    for f in files {
        let name = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let s = std::fs::read_to_string(&f).unwrap();
        if name != "app/crates/kit/src/menu.rs" && s.contains("format_shortcut(") { wrong.push(format!("{name}: format_shortcut, use kit::menu::keys")) }
        for t in texts(&s) {
            if !pc(&t.text) { continue }
            seen += 1;
            let inside = |v: &[&str]| t.calls.iter().any(|c| v.contains(&c.as_str()));
            if inside(&NAMES) || !t.text.contains(' ') && inside(&LINES) { continue }
            match STAY.iter().position(|(file, text, _)| *file == name && (t.text == *text || text.contains(' ') && t.text.contains(text))) {
                Some(i) => used[i] = true,
                None => wrong.push(format!("{name}:{}: {:?}", t.line, t.text)),
            }
        }
    }
    assert!(seen > 80, "only {seen} texts with a key were found: does this still read the source?");
    assert!(wrong.is_empty(), "These name a key of a PC on a Mac too. Put them into kit::keys::named(..):\n{}", wrong.join("\n"));
    let gone: Vec<_> = STAY.iter().zip(used).filter(|(_, u)| !u).map(|(s, _)| format!("{}: {:?}", s.0, s.1)).collect();
    assert!(gone.is_empty(), "Not in the source any more, take them out of STAY:\n{}", gone.join("\n"));
}
#[test]
fn it_reads_the_source_rightly() {
    let s = r##"
        // "Enter" in a comment
        fn a() { x.hint(ui, &named(&format!("Ctrl+{}", ')'))); let l: &'static str = "Alt"; /* "Del" /* "Del" */ */ y(r#"a "Del" b"#) }
        #[cfg(test)]
        mod tests { fn b() { c("Ins") } }
        #[test]
        fn d() { e("Ins") }
        const F: &str = "Enter \" it";
    "##;
    let v: Vec<_> = texts(s).into_iter().map(|t| (t.line, t.calls.into_iter().filter(|c| !c.is_empty()).collect::<Vec<_>>().join(">"), t.text)).collect();
    assert_eq!(v, [(3, "hint>named>format", "Ctrl+{}"), (3, "", "Alt"), (3, "y", "a \"Del\" b"), (8, "", "Enter \\\" it")].map(|(l, c, t)| (l, c.to_string(), t.to_string())));
    assert!(pc("Shift+Enter") && pc("Del") && !pc("Entered, Delay, Exits"));
}
