//! Choosing files in the window of our own.
use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kit::Files;
use std::path::{Path, PathBuf};
use std::time::Duration;

type Got = Option<(&'static str, Vec<PathBuf>)>;
struct T { h: Harness<'static, (Option<Files<&'static str>>, Got)> }
impl T {
    fn new(f: Files<&'static str>) -> T {
        let mut h = Harness::builder().with_step_dt(1.0 / 60.0).with_size(vec2(1000.0, 700.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(|ui, s: &mut (Option<Files<&'static str>>, Got)| { if let Some(g) = Files::show(&mut s.0, ui.ctx()) { s.1 = Some(g) } kit::end_frame(ui.ctx()) }, (Some(f), None));
        h.run_steps(2);
        T { h }
    }
    /// The folder is read beside the window.
    fn see(&mut self, name: &str) { for _ in 0..200 { self.h.step(); if self.h.query_all_by_label(name).next().is_some() { return } std::thread::sleep(Duration::from_millis(5)) } panic!("no {name}") }
    fn sees(&self, name: &str) -> bool { self.h.query_all_by_label(name).next().is_some() }
    fn click(&mut self, name: &str, times: usize) {
        let p = self.h.get_all_by_label(name).last().unwrap().rect().center();
        self.h.hover_at(p);
        self.h.step();
        for pressed in [true, false].repeat(times) { self.h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }); self.h.step() }
        self.h.run_steps(2);
    }
    fn fill(&mut self, name: &str, text: &str) {
        self.h.get_by_label(name).focus();
        self.h.step();
        self.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        self.h.get_by_label(name).type_text(text);
        self.h.step();
        self.h.key_press(Key::Enter);
        self.h.run_steps(2);
    }
    fn got(&self) -> Vec<String> { self.h.state().1.iter().flat_map(|g| &g.1).map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect() }
}
fn folder(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("files").join(name);
    std::fs::create_dir_all(d.join("Jobs")).unwrap();
    for f in ["Offer.pdf", "House 2.c4p", "House 10.c4p", "Jobs/Cabin.pdf", ".hidden.pdf"] { std::fs::write(d.join(f), "x").unwrap() }
    let _ = std::fs::remove_file(d.join("New.c4p"));
    d
}

#[test]
fn a_file_is_found_by_clicking() {
    let mut t = T::new(Files::open("Open a proposal", "Open", "read").kind("Proposals", &["pdf"]).at(folder("click")));
    t.see("Offer.pdf");
    assert!(!t.sees("House 2.c4p") && !t.sees(".hidden.pdf"), "only what fits");
    t.click("Show all files", 1);
    assert!(t.sees("House 2.c4p"));
    t.click("Jobs", 2);
    t.see("Cabin.pdf");
    t.click("Up", 1);
    t.see("Offer.pdf");
    t.click("Offer.pdf", 1);
    t.click("Open", 1);
    assert_eq!(t.got(), ["Offer.pdf"]);
    assert!(t.h.state().0.is_none(), "the window is gone");
}
#[test]
fn a_path_can_be_typed_and_several_files_taken() {
    let d = folder("typed");
    let mut t = T::new(Files::many("Add drivers", "Add", "add"));
    t.fill("Folder or file", &d.to_string_lossy());
    t.see("House 2.c4p");
    t.click("House 2.c4p", 1);
    t.h.key_down_modifiers(egui::Modifiers::COMMAND, Key::A);
    t.h.run_steps(1);
    t.fill("Folder or file", &d.join("House 10.c4p").to_string_lossy());
    assert_eq!(t.got(), ["House 10.c4p"], "a whole path is taken at once");
}
#[test]
fn nothing_is_replaced_without_a_yes() {
    let d = folder("save");
    let ask = || Files::save("Save the project", "House 2", "save").kind("Projects", &["c4p"]).at(d.clone());
    let mut t = T::new(ask());
    t.see("House 10.c4p");
    t.click("Save", 1);
    assert!(t.sees("Replace the file?") && t.got().is_empty());
    // The Cancel of the question. The one of the window behind it is out of reach, and a click there answers nothing.
    t.click("Cancel", 1);
    assert!(t.sees("Replace the file?"));
    t.h.get_all_by_label("Cancel").next().unwrap().click();
    t.h.run_steps(3);
    assert!(!t.sees("Replace the file?") && t.got().is_empty());
    t.fill("Name of the file", "New");
    assert_eq!(t.got(), ["New.c4p"]);
    let mut t = T::new(ask());
    t.see("House 10.c4p");
    t.click("Save", 1);
    t.click("Replace", 1);
    assert_eq!(t.got(), ["House 2.c4p"]);
    let mut t = T::new(Files::folder("Back up here", "Use it", "folder").at(d.clone()));
    t.see("Jobs");
    t.click("Jobs", 1);
    t.click("Use it", 1);
    assert_eq!(t.got(), ["Jobs"]);
    let mut t = T::new(Files::folder("Back up here", "Use it", "folder").at(d));
    t.see("Jobs");
    t.click("Cancel", 1);
    assert!(t.h.state().0.is_none() && t.got().is_empty());
}
