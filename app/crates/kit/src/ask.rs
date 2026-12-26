//! The box in which one asks an AI something: text, a microphone, files. The same on every page.
//!
//! ```ignore
//! ask: AskBox,                                                              // in the area
//! if self.ask.show(ui, &AskLook { name: "What the house should do", send: "Ask", ..Default::default() }) {
//!     let (text, files) = self.ask.take();                                  // give both to the AI that is chosen
//! }
//! ```
//! The files are only named here; whoever sends the question reads them.
use crate::controls::{self, Tone};
use crate::talk::Talk;
use crate::{Files, Icon, colors};
use egui::{Modifiers, Ui};
use std::path::PathBuf;

/// What can go along with a question.
pub const KINDS: &[&str] = &["pdf", "docx", "doc", "xlsx", "xls", "csv", "txt", "md", "rtf", "png", "jpg", "jpeg", "webp", "gif"];

/// Its words. `AskLook::default()` fits most pages.
#[derive(Clone, Copy, Debug)]
pub struct AskLook<'a> {
    /// What the box is called: for the log, tests and those who listen to the window.
    pub name: &'a str,
    /// Written in it while it is empty: an example.
    pub hint: &'a str,
    pub rows: usize,
    /// The words on the button. Empty: the page has its own.
    pub send: &'a str,
    /// Why it cannot be sent now ("Claude is still writing the other one"). Empty: it can, as soon as something is in it.
    pub off: &'a str,
    /// Whether files can go along.
    pub files: bool,
}
impl Default for AskLook<'_> { fn default() -> Self { AskLook { name: "Question", hint: "Say it in your own words", rows: 4, send: "Send", off: "", files: true } } }

#[derive(Default)]
pub struct AskBox { pub text: String, pub files: Vec<PathBuf>, pub talk: Talk, choose: Option<Files<()>> }
impl AskBox {
    /// With this microphone button, for tests.
    pub fn with(talk: Talk) -> AskBox { AskBox { talk, ..Default::default() } }
    pub fn is_empty(&self) -> bool { self.text.trim().is_empty() && self.files.is_empty() }
    /// Text and files, and the box is empty again.
    pub fn take(&mut self) -> (String, Vec<PathBuf>) { (std::mem::take(&mut self.text).trim().to_string(), std::mem::take(&mut self.files)) }
    /// Files that were dropped on the page.
    pub fn add(&mut self, files: impl IntoIterator<Item = PathBuf>) { for f in files { if !self.files.contains(&f) { self.files.push(f) } } }
    /// Words that were spoken go behind what is there.
    fn say(&mut self, words: &str) { if !self.text.is_empty() && !self.text.ends_with(char::is_whitespace) { self.text.push(' ') } self.text.push_str(words) }
    /// Draws it. True when it is to be sent: the button, or Ctrl+Enter in the box.
    pub fn show(&mut self, ui: &mut Ui, look: &AskLook) -> bool {
        let field = controls::lines(ui, &mut self.text, look.name, look.hint, look.rows);
        let fast = field.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, egui::Key::Enter));
        if !self.files.is_empty() {
            let mut off = None;
            ui.horizontal_wrapped(|ui| for (i, f) in self.files.iter().enumerate() {
                let name = f.file_name().map_or_else(|| f.to_string_lossy(), |n| n.to_string_lossy()).into_owned();
                ui.horizontal(|ui| { ui.spacing_mut().item_spacing.x = 3.0; Icon::File.show(ui); ui.colored_label(colors().text, &name).on_hover_text(f.to_string_lossy()); if controls::icon_button(ui, Icon::Close, &format!("Take {name} out")).clicked() { off = Some(i) } });
            });
            if let Some(i) = off { self.files.remove(i); }
        }
        let mut send = false;
        let why = if !look.off.is_empty() { look.off } else if self.is_empty() { "Say or type something first" } else { "" };
        ui.horizontal_wrapped(|ui| {
            if !look.send.is_empty() { send = controls::button_with(ui, Icon::Ai, look.send, Tone::Primary, why.is_empty(), why).on_hover_text(crate::menu::keys(ui.ctx(), &egui::KeyboardShortcut::new(Modifiers::COMMAND, egui::Key::Enter))).clicked() }
            if let Some(words) = self.talk.button(ui, &field) { self.say(&words) }
            if look.files && controls::button(ui, Icon::Attach, "Add files...").on_hover_text("A proposal, a scope of work, a list, a picture (PDF, Word, Excel, text). They go with your question to the AI you chose").clicked() {
                self.choose = Some(Files::many("Add files to the question", "Add", ()).kind("Documents and pictures", KINDS).help("They go with your question to the AI you chose."));
            }
        });
        if let Some(((), files)) = Files::show(&mut self.choose, ui.ctx()) { self.add(files) }
        why.is_empty() && (send || fast)
    }
}
