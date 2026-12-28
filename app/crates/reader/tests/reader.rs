//! What a person does in the reader, with made-up documents.
use c4_area_docs::sample;
use egui::{Event, Key, Modifiers, MouseWheelUnit, OutputCommand, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use reader::{Paper, Reader};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct World { reader: Reader, paper: Paper, link: Option<String> }
struct T { h: Harness<'static, World>, dir: PathBuf, copied: Vec<String> }

const PAGES: &[&[&str]] = &[
    &["Before you begin", "Read this first. The lamp needs a neutral wire.", "See www.example.com and page two [to 2]"],
    &["Wiring", "Black\tLine", "White\tNeutral wire", "Red\tLoad"],
    &["Troubleshooting", "The lamp stays dark: check the neutral wire.", "Hold the button for nine seconds."],
];

impl T {
    fn new(name: &str, file: &str, format: &str, bytes: &[u8]) -> T { Self::sized(name, file, format, bytes, 900.0, 640.0) }
    fn sized(name: &str, file: &str, format: &str, bytes: &[u8], w: f32, h: f32) -> T {
        let dir = std::env::temp_dir().join(format!("reader-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(file);
        std::fs::write(&path, bytes).unwrap();
        let paper = Paper { id: name.into(), title: "Lamp guide".into(), path, format: format.into(), stamp: 1 };
        let reader = Reader::default();
        let h = Harness::builder().with_step_dt(1.0 / 60.0).with_size(vec2(w, h)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(|ui, w: &mut World| {
            w.reader.open(ui.ctx(), &w.paper);
            if let Some(l) = w.reader.show(ui) { w.link = Some(l) }
            kit::end_frame(ui.ctx());
        }, World { reader, paper, link: None });
        T { h, dir, copied: vec![] }
    }
    fn step(&mut self) {
        self.h.step();
        let new: Vec<String> = self.h.output().platform_output.commands.iter().filter_map(|c| match c { OutputCommand::CopyText(t) => Some(t.clone()), _ => None }).collect();
        self.copied.extend(new);
    }
    fn settle(&mut self) { for _ in 0..12 { self.step(); std::thread::sleep(Duration::from_millis(4)) } }
    /// Pages are drawn on other threads: wait for it, not for a time.
    fn until(&mut self, what: &str, ok: impl Fn(&T) -> bool) {
        let t = Instant::now();
        while !ok(self) { assert!(t.elapsed() < Duration::from_secs(20), "waited too long: {what}\non screen: {}", self.all()); self.step(); std::thread::sleep(Duration::from_millis(3)) }
        self.settle();
    }
    fn names(&self) -> Vec<String> { self.h.root().children_recursive().flat_map(|n| { let n = n.accesskit_node(); [n.label(), n.value()] }).flatten().collect() }
    fn all(&self) -> String { self.names().join(" | ") }
    fn sees(&self, name: &str) -> bool { self.names().iter().any(|n| n == name) }
    fn click(&mut self, name: &str) { self.h.get_all_by_label(name).next().unwrap_or_else(|| panic!("nothing is called \"{name}\": {}", self.all())).click(); self.settle() }
    fn type_in(&mut self, field: &str, text: &str) {
        self.click(field);
        self.h.key_press_modifiers(Modifiers::COMMAND, Key::A); self.step();
        self.h.event(Event::Text(text.into())); self.settle();
    }
    fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) { self.h.hover_at(pos); self.h.event(Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }); self.step() }
    fn click_at(&mut self, pos: Pos2) { self.button(pos, PointerButton::Primary, true); self.button(pos, PointerButton::Primary, false); self.step() }
    fn wheel(&mut self, y: f32, modifiers: Modifiers) {
        self.h.event(Event::ModifiersChanged(modifiers));
        self.h.event(Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, y), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers });
        self.step(); self.settle();
        self.h.event(Event::ModifiersChanged(Modifiers::NONE)); self.step();
    }
    fn percent(&self) -> i32 { self.names().iter().find_map(|n| n.strip_suffix(" %")?.parse().ok()).expect("a size") }
    /// The first page fills the width: where a point of it is on the screen. Pages of the sample are 612 points wide.
    fn on_page(&self, x: f32, y: f32) -> Pos2 { let k = (900.0 - 2.0 * 14.0 - 4.0) / 612.0; pos2(16.0 + x * k, kit::sizes().bar + 1.0 + 14.0 + y * k) }
}
impl Drop for T { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }

fn lamp(name: &str) -> T { let mut t = T::new(name, "lamp.pdf", "pdf", &sample::pdf(PAGES)); t.until("the pages", |t| t.sees("of 3") && t.names().iter().any(|n| n.starts_with("Page") && n.contains("of 3"))); t }

#[test]
fn turns_pages_and_lists_the_contents() {
    let mut t = lamp("pages");
    assert!(t.sees("1"), "{}", t.all());
    t.click("The next page");
    assert!(t.sees("2"), "{}", t.all());
    t.type_in("Page", "3");
    t.h.key_press(Key::Enter); t.settle();
    assert!(t.sees("3"), "{}", t.all());
    t.type_in("Page", "77");
    t.h.key_press(Key::Enter); t.settle();
    assert!(t.sees("3"), "a page that is not there: the last one. {}", t.all());
    t.click("Contents of this document");
    t.click("Wiring");
    assert!(t.sees("2"), "{}", t.all());
    assert!(t.h.state().reader.bytes() > 0);
}

#[test]
fn finds_words_and_goes_from_one_to_the_next() {
    let mut t = lamp("find");
    t.type_in("Find in this document", "neutral wire");
    t.until("all pages read", |t| t.sees("1 of 3"));
    t.h.key_press(Key::Enter); t.settle();
    assert!(t.sees("2 of 3"), "{}", t.all());
    assert!(t.sees("2"), "it went to page 2: {}", t.all());
    t.h.key_press_modifiers(Modifiers::SHIFT, Key::Enter); t.settle();
    assert!(t.sees("1 of 3"), "{}", t.all());
    t.type_in("Find in this document", "elephant");
    t.until("it says so", |t| t.sees("not here"));
    // Something else asks for a page and its words: a line of the search results.
    t.h.state_mut().reader.seek("nine seconds", 3);
    t.until("found on page 3", |t| t.sees("1 of 1") && t.sees("3"));
}

#[test]
fn marks_and_copies_text() {
    let mut t = lamp("copy");
    let page = c4_area_docs::pdf::page(&c4_area_docs::pdf::load(sample::pdf(PAGES)).unwrap(), 0);
    let word = page.text.find("neutral").unwrap();
    let at = |n: usize| { let l = page.letters.iter().find(|l| l.from as usize == n).unwrap(); l.area };
    let (a, b) = (at(word), at(word + 6));
    let (from, to) = (t.on_page(a[0] + 0.5, (a[1] + a[3]) / 2.0), t.on_page(b[2] - 0.5, (b[1] + b[3]) / 2.0));
    t.button(from, PointerButton::Primary, true);
    for i in 1..=6 { t.h.hover_at(from.lerp(to, i as f32 / 6.0)); t.step() }
    t.button(to, PointerButton::Primary, false);
    t.h.event(Event::Copy); t.settle();
    assert_eq!(t.copied, ["neutral"]);
    // Two clicks: a word. Everything: all three pages.
    t.copied.clear();
    t.click_at(from); t.click_at(from);
    t.h.event(Event::Copy); t.settle();
    assert_eq!(t.copied.last().map(String::as_str), Some("neutral"));
    t.h.key_press_modifiers(Modifiers::COMMAND, Key::A); t.step();
    t.h.event(Event::Copy); t.settle();
    let all = t.copied.last().unwrap();
    assert!(all.starts_with("Before you begin") && all.contains("White  Neutral wire") && all.ends_with("nine seconds."), "{all}");
}

#[test]
fn grows_under_the_pointer_and_fits_again() {
    let mut t = lamp("zoom");
    let start = t.percent();
    t.h.hover_at(pos2(450.0, 320.0)); t.step();
    t.wheel(120.0, Modifiers::COMMAND);
    assert!(t.percent() > start, "{} after {start}", t.percent());
    let wide = t.percent();
    t.click("Smaller");
    assert!(t.percent() < wide);
    t.click(&format!("{} %", t.percent()));
    t.click("The whole page");
    assert!(t.percent() < start, "a page of 792 points in a window of 640: {}", t.percent());
    t.h.key_press_modifiers(Modifiers::COMMAND, Key::Num0); t.settle();
    assert_eq!(t.percent(), start);
    // The wheel alone moves the pages.
    t.h.hover_at(pos2(450.0, 320.0)); t.step();
    for _ in 0..12 { t.wheel(-120.0, Modifiers::NONE) }
    assert!(t.sees("2"), "{}", t.all());
}

#[test]
fn a_link_is_handed_to_the_program() {
    let mut t = lamp("link");
    let page = c4_area_docs::pdf::page(&c4_area_docs::pdf::load(sample::pdf(PAGES)).unwrap(), 0);
    let l = &page.links[0];
    let at = t.on_page((l.area[0] + l.area[2]) / 2.0, (l.area[1] + l.area[3]) / 2.0);
    match &l.to {
        c4_area_docs::pdf::Goal::Url(u) => { t.click_at(at); t.settle(); assert_eq!(t.h.state().link.as_ref(), Some(u)) }
        c4_area_docs::pdf::Goal::Page(n) | c4_area_docs::pdf::Goal::Part(n, _) => { t.click_at(at); t.settle(); assert!(t.sees(&(n + 1).to_string()), "{}", t.all()) }
    }
}

#[test]
fn keeps_a_copy_where_one_says() {
    let mut t = lamp("save");
    // Never into the folders of whoever runs this.
    kit::files::begin_in(t.dir.clone());
    t.click("More for this document");
    t.click("Save a copy...");
    let to = t.dir.join("copy");
    std::fs::create_dir_all(&to).unwrap();
    assert!(t.sees("Lamp guide.pdf"), "{}", t.all());
    // The name has the cursor, and is marked without its ending: just type.
    t.h.event(Event::Text("Porch".into())); t.settle();
    assert!(t.sees("Porch.pdf"), "{}", t.all());
    // A folder is opened, and the first name comes back.
    t.type_in("Name of the file", &to.display().to_string());
    t.click("Save");
    t.until("the folder", |t| t.sees("This folder is empty") || t.names().iter().any(|n| *n == to.display().to_string()));
    for _ in 0..20 { t.settle(); std::thread::sleep(std::time::Duration::from_millis(3)) }
    t.click("Save");
    assert!(to.join("Lamp guide.pdf").is_file(), "{}", t.all());
    assert_eq!(std::fs::read(to.join("Lamp guide.pdf")).unwrap(), std::fs::read(t.dir.join("lamp.pdf")).unwrap());
}

#[test]
fn remembers_the_place_in_each_document() {
    let mut t = lamp("place");
    t.type_in("Page", "3");
    t.h.key_press(Key::Enter); t.settle();
    let first = t.h.state().paper.clone();
    let other = t.dir.join("other.pdf");
    std::fs::write(&other, sample::pdf(&PAGES[..2])).unwrap();
    t.h.state_mut().paper = Paper { id: "other".into(), path: other, ..first.clone() };
    t.until("the other one", |t| t.sees("of 2"));
    assert!(t.sees("1"), "{}", t.all());
    t.h.state_mut().paper = first;
    t.until("back in the first", |t| t.sees("of 3") && t.sees("3"));
}

#[test]
fn a_help_page_can_be_read_and_searched() {
    let html = b"<h1>Setting up a lamp</h1><p>Read this first.</p><h2>Wiring</h2><p>The white wire is neutral.</p><ol><li>Switch it off.</li><li>See <a href=\"https://example.com/lamps\">all lamps</a>.</li></ol><h2>Colors</h2><p>Neutral is white in some countries, blue in others.</p>";
    let mut t = T::new("help", "lamp.html", "html", html);
    t.until("the page", |t| t.sees("Setting up a lamp"));
    assert!(t.sees("The white wire is neutral."), "{}", t.all());
    t.type_in("Find in this document", "NEUTRAL");
    t.until("two of them", |t| t.sees("1 of 2"));
    t.h.key_press(Key::Enter); t.settle();
    assert!(t.sees("2 of 2"), "{}", t.all());
    t.click("all lamps");
    assert_eq!(t.h.state().link.as_deref(), Some("https://example.com/lamps"));
    t.click("Contents of this document");
    t.click("Colors");
    t.click("Larger text");
}

/// 200 parts with text of all lengths, lists, tables and code: many screens.
fn long_page() -> Vec<u8> {
    let part = |n: usize| format!("## Part {n}\n\n{}\n\n{}", "The lamp needs a neutral wire and a steady hand. ".repeat(1 + n * 7 % 23), match n % 4 { 0 => "- one\n- two with a longer text behind it\n- three\n".to_string(), 1 => "| Wire | Color |\n|---|---|\n| Line | black |\n| Neutral | white, blue in other countries |\n".into(), 2 => "```\nfirst\nsecond\nthird\n```\n".into(), _ => format!("Word{n} stands only here.\n") });
    (1..=200).map(|n| part(n) + "\n").collect::<String>().into_bytes()
}

#[test]
fn a_long_page_opens_where_one_wants_and_stands_still() {
    let mut t = T::new("long", "long.md", "markdown", &long_page());
    // Opened from a search: the word stands far down, and nobody has been there yet.
    t.h.state_mut().reader.seek("Word103", 1);
    let line = "Word103 stands only here.";
    let start = Instant::now();
    while !t.sees(line) { assert!(start.elapsed() < Duration::from_secs(20), "{}", t.all()); t.step(); std::thread::sleep(Duration::from_millis(1)) }
    let at = |t: &T| t.h.get_all_by_label(line).next().unwrap_or_else(|| panic!("it is out of sight: {}", t.all())).rect();
    // On a slow computer the page is known through and through before the word is found. Then it rolls there, and stands after that.
    if at(&t).min.y > 640.0 { t.until("the line in view", |t| t.sees(line) && at(t).max.y < 640.0); for _ in 0..40 { t.step() } }
    let first = at(&t);
    assert!(first.min.y > kit::sizes().bar && first.max.y < 640.0, "{first:?}");
    // While the page learns how long it is, the line does not move by one point.
    for n in 0..150 { t.step(); let now = at(&t); assert!((now.min.y - first.min.y).abs() < 1.0, "moved in frame {n}: {first:?} {now:?}") }
    // Neither a larger text nor a narrower window loses the place.
    let block = |t: &T| t.h.state().reader.place().trim_start_matches('(').split(',').next().unwrap().parse::<i32>().unwrap();
    let high = |t: &T| t.h.root().children_recursive().find(|n| { let n = n.accesskit_node(); n.label().or(n.value()).is_some_and(|l| l.starts_with("Part ")) }).expect("a heading").rect().height();
    let (was, small) = (block(&t), high(&t));
    t.h.hover_at(pos2(450.0, 400.0)); t.step();
    for _ in 0..4 { t.wheel(60.0, Modifiers::COMMAND) }
    for _ in 0..150 { t.step() }
    assert!(high(&t) > small * 1.2 && (block(&t) - was).abs() <= 1, "{small} {} {was} {}", high(&t), block(&t));
    t.h.set_size(vec2(560.0, 640.0));
    for _ in 0..150 { t.step() }
    assert!((block(&t) - was).abs() <= 1, "{was} {}", block(&t));
    // Another document and back: the same place.
    let (place, paper) = (t.h.state().reader.place(), t.h.state().paper.clone());
    let other = t.dir.join("other.md");
    std::fs::write(&other, "# Another one").unwrap();
    t.h.state_mut().paper = Paper { id: "other".into(), path: other, ..paper.clone() };
    t.until("the other one", |t| t.sees("Another one"));
    t.h.state_mut().paper = paper;
    t.until("back in the first", |t| t.names().iter().any(|n| n.starts_with("The lamp needs")));
    for _ in 0..150 { t.step() }
    let now = t.h.state().reader.place();
    let part = |p: &str| p.trim_matches(|c| c == '(' || c == ')').split(',').map(|x| x.trim().parse::<f32>().unwrap()).collect::<Vec<_>>();
    let (a, b) = (part(&place), part(&now));
    assert!(a[0] == b[0] && (a[1] - b[1]).abs() < 0.05, "{place} {now}");
}

#[test]
fn a_file_that_is_no_document_says_so() {
    let mut t = T::new("broken", "lamp.pdf", "pdf", b"<html>not a pdf</html>");
    t.until("the reason", |t| t.sees("This document cannot be shown here"));
    let mut t = T::new("empty", "lamp.html", "html", b"");
    t.until("the reason", |t| t.sees("Nothing is written here"));
}

#[test]
fn works_in_a_narrow_pane() {
    let mut t = T::sized("narrow", "lamp.pdf", "pdf", &sample::pdf(PAGES), 360.0, 400.0);
    t.until("the pages", |t| t.sees("of 3"));
    t.click("Larger");
    t.click("More for this document");
    assert!(t.sees("Open in another program"), "{}", t.all());
}

/// The same when the page was open for a while and is known through and through.
#[test]
fn a_word_that_is_found_later_comes_into_view() {
    let mut t = T::new("later", "long.md", "markdown", &long_page());
    t.until("the page", |t| t.sees("Part 1"));
    for _ in 0..600 { t.step() }
    t.h.state_mut().reader.seek("Word103", 1);
    let line = "Word103 stands only here.";
    t.until("the line in view", |t| t.sees(line) && t.h.get_all_by_label(line).next().unwrap().rect().max.y < 640.0);
    for _ in 0..40 { t.step() }
    let r = t.h.get_all_by_label(line).next().unwrap().rect();
    assert!(r.min.y > kit::sizes().bar && r.max.y < 640.0, "{r:?}");
}
