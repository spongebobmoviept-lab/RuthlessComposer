use super::*;
use find::{Book, Speaks};

fn plain(c: char) -> bool { matches!(c, ' '..='~' | '\u{a0}'..='\u{ff}') }
fn said(parts: &[Part]) -> String { parts.iter().map(|p| match p { Part::Plain(s) => s.clone(), Part::Set(_, v) => v.iter().map(|p| p.text.as_str()).collect() }).collect() }
fn fonts(parts: &[Part]) -> Vec<&str> { parts.iter().map(|p| match p { Part::Plain(_) => "Helvetica", Part::Set(f, _) => f.name.as_str() }).collect() }
/// Only with the fonts of the program: the same on every computer.
fn ours(text: &str) -> Vec<Part> { set(text, false, plain, Speaks::Unsaid, &mut Book::new(false)) }
/// Every line in the world that we want to print.
const WORLD: [(&str, &str); 9] = [("Japanese", "\u{65e5}\u{672c}\u{8a9e} \u{3072}\u{3089}\u{30ab}\u{30ca}\u{3002}"), ("Chinese", "\u{5ba2}\u{5385}\u{7535}\u{89c6}"), ("Chinese, old signs", "\u{5ba2}\u{5ef3}\u{96fb}\u{8996}"), ("Korean", "\u{ac70}\u{c2e4} \u{c870}\u{ba85}"), ("Arabic", "\u{645}\u{637}\u{628}\u{62e}"), ("Hebrew", "\u{5de}\u{5d8}\u{5d1}\u{5d7}"), ("Thai", "\u{e17}\u{e35}\u{e48}\u{e19}\u{e31}\u{e48}\u{e07}"), ("Hindi", "\u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940}"), ("Polish and Greek", "\u{141}azienka \u{39a}\u{3bf}\u{3c5}\u{3b6}\u{3af}\u{3bd}\u{3b1}")];

#[test]
fn a_line_is_of_one_font_where_ours_has_it() {
    for t in ["\u{141}azienka g\u{142}\u{f3}wna", "\u{10c}erpadlo p\u{159}\u{ed}zem\u{ed}", "\u{39a}\u{3bf}\u{3c5}\u{3b6}\u{3af}\u{3bd}\u{3b1}", "\u{41a}\u{443}\u{445}\u{43d}\u{44f} 2x4", "cafe\u{301}"] {
        let l = ours(t);
        assert_eq!((fonts(&l), said(&l)), (vec!["Inter-Regular"], t.to_string()));
    }
    // A sign alone does not change the font of the words around it.
    assert_eq!(fonts(&ours("1 \u{2264} 2")), ["Helvetica", "Inter-Regular", "Helvetica"]);
    // Nobody has it, and the system is not asked here: as it always was.
    let l = ours("TV \u{65e5}\u{672c}");
    assert_eq!((fonts(&l), said(&l)), (vec!["Helvetica"], "TV ??".to_string()));
    // What cannot be seen is not a "?".
    assert_eq!(said(&ours("TV\u{200b} \u{feff}\u{65e5}")), "TV ?");
}
#[test]
fn from_right_to_left() {
    // Without a font for it: the letters turn round, a number and a Western word stay as they are.
    let l = ours("\u{5d0}\u{5d1} (12) TV");
    assert_eq!(said(&l), "TV (12) ??");
    // A line of an English sentence that begins with a Hebrew word stays an English line.
    let whole = "Turns the \u{5d0}\u{5d1} lights to 5%";
    assert_eq!(said(&ours(&as_in(whole, "\u{5d0}\u{5d1} lights to 5%".into()))), "?? lights to 5%");
    assert_eq!(said(&ours(&as_in("\u{5d0}\u{5d1} TV 5", "TV 5".into()))), "TV 5");
    assert_eq!((as_in(whole, "lights".into()), as_in("Kitchen", "12".into())), ("lights".to_string(), "12".to_string()));
}
#[test]
fn what_a_font_allows() {
    assert_eq!([None, Some(0), Some(4), Some(8), Some(0xc), Some(6), Some(2), Some(0x104), Some(0x200)].map(face::free), [true, true, true, true, true, true, false, false, false]);
    // The same font, once free and once not: "never" is written into its table.
    let mut b = REGULAR.to_vec();
    let n = u16::from_be_bytes([b[4], b[5]]) as usize;
    let at = (0..n).map(|i| 12 + 16 * i).find(|i| &b[*i..i + 4] == b"OS/2").unwrap();
    let os2 = u32::from_be_bytes(b[at + 8..at + 12].try_into().unwrap()) as usize;
    assert!(Face::new(b.clone().into(), 0, &[], false, false, "a").is_some());
    b[os2 + 9] = 2;
    assert!(Face::new(b.into(), 0, &[], false, false, "a").is_none());
    assert!(Face::new(vec![1, 2, 3].into(), 0, &[], false, false, "a").is_none());
}
#[test]
fn letters_that_are_joined_say_what_they_are() {
    let b = Book::new(false);
    let f = b.own(false);
    // An accent of its own: one drawing for two signs, or two for two, but every sign once.
    let v = f.set("e\u{301}a", false);
    assert_eq!(v.iter().map(|p| p.text.as_str()).collect::<String>(), "e\u{301}a");
    assert!(v.iter().map(|p| p.wide).sum::<f32>() > 900.0);
}
/// With the fonts of this computer. A Mac and a Windows have them all, as far as they were installed with them; elsewhere it
/// depends on what is there, and only must not fail.
#[test]
fn the_letters_of_the_world() {
    let mut b = Book::new(true);
    let mut gone = vec![];
    for bold in [false, true] {
        for (who, t) in WORLD {
            let start = std::time::Instant::now();
            let l = set(t, bold, plain, find::speaks(t), &mut b);
            // A full stop comes from the font of its sentence.
            if who == "Japanese" { let mut f = fonts(&l); f.sort_unstable(); f.dedup(); assert!(f.len() <= 2, "{f:?}") }
            println!("{who}, bold {bold}: {:?} in {:?}", fonts(&l), start.elapsed());
            let mut want: Vec<char> = t.chars().collect();
            let mut got: Vec<char> = said(&l).chars().collect();
            (want.sort_unstable(), got.sort_unstable());
            if got != want { gone.push(who) } else {
                for p in &l { if let Part::Set(f, v) = p { let ids: Vec<u32> = v.iter().map(|p| p.id).collect(); let (file, _) = embed(f, &ids); assert!(file.len() > 200 && ids.iter().any(|i| !f.path(*i).is_empty()), "{who}") } }
            }
        }
    }
    println!("not on this computer: {gone:?}");
    if cfg!(target_os = "macos") { assert!(gone.is_empty(), "{gone:?}") }
    // Without kana the signs are nobody's, with them they are Japanese; and an icon is asked of nobody.
    assert_eq!([find::speaks("\u{5ba2}\u{5ef3}"), find::speaks("\u{5ba2}\u{306e}"), find::speaks("\u{ac70}\u{5ba2}")], [Speaks::Unsaid, Speaks::Japanese, Speaks::Korean]);
    // The house tells whose a name is that says nothing itself; the next house begins anew.
    house("\u{53f0}\u{6240} \u{30ad}\u{30c3}\u{30c1}\u{30f3}");
    let one = |t: &str| fonts(&line(t, false, plain)).join(" ");
    let (kitchen, sentence) = (one("\u{53f0}\u{6240}"), one("\u{306e}\u{53f0}\u{6240}"));
    house("Kitchen");
    if gone.is_empty() { assert_eq!(kitchen, sentence) }
    println!("not on its own: {kitchen}, on its own: {}", one("\u{53f0}\u{6240}"));
    assert!(b.find('\u{e001}', false, Speaks::Unsaid).is_none());
}
