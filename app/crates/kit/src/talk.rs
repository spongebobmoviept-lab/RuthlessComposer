//! The microphone button: talk instead of type.
//!
//! What hears the words is what the computer has. On Windows the button opens voice typing (the same as Win+H), on a Mac
//! dictation; both write into the field themselves. On Linux it records until the second click and gives the recording to
//! whisper.cpp on this computer, if that is installed. This program sends nothing anywhere for it.
//!
//! ```ignore
//! talk: Talk,                                                               // in the area
//! if let Some(words) = self.talk.button(ui, &field) { self.text.push_str(&words) }
//! ```
//! [`crate::AskBox`] has it built in.
use crate::controls::{self, hint};
use crate::{Icon, states, toast};
use egui::{Response, Ui};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Longest recording, in seconds. Nobody means to talk longer to a text box.
const LONGEST: f64 = 300.0;
const RATE: u32 = 16_000;

/// What the microphone button does. Keep one for each text box.
#[derive(Default)]
pub struct Talk { state: State, /** In place of looking for one on this computer, see [`Talk::with`]. */ ear: Option<Result<Ear, String>> }
#[derive(Default)]
enum State { #[default] Quiet, /** The field gets the keyboard first, then the system is asked. */ Opens(f64), Records(Recorder, f64), Reads(Receiver<Result<String, String>>) }

/// A recognizer on this computer: the program that records, the one that writes, and its model.
#[derive(Clone, Debug, PartialEq)]
pub struct Ear { pub record: Vec<String>, pub write: PathBuf, pub model: PathBuf }
impl Ear {
    /// What is there. The reason why not is for people.
    pub fn find() -> Result<Ear, String> {
        let path = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_else(Vec::new);
        Self::find_in(&path, std::env::var_os("HOME").map(PathBuf::from).as_deref())
    }
    pub fn find_in(path: &[PathBuf], home: Option<&Path>) -> Result<Ear, String> {
        let there = |n: &str| path.iter().map(|d| d.join(n)).find(|p| p.is_file());
        let Some(write) = ["whisper-cli", "whisper-cpp"].iter().find_map(|n| there(n)) else { return Err("Talking needs a program that turns speech into text, and this computer has none: whisper.cpp is missing. Until then, type.".into()) };
        let folders = home.iter().flat_map(|h| [".local/share/c4composer/speech", ".local/share/whisper.cpp", "whisper.cpp/models"].map(|f| h.join(f))).chain(["/usr/share/whisper.cpp/models", "/usr/local/share/whisper.cpp/models"].map(PathBuf::from));
        let model = folders.filter_map(|f| std::fs::read_dir(f).ok()).flat_map(|d| d.flatten().map(|e| e.path())).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ggml-") && n.ends_with(".bin"))).min();
        let Some(model) = model else { return Err("whisper.cpp is on this computer, but its language file is missing (its name is like ggml-base.bin). It belongs in .local/share/c4composer/speech in your home folder.".into()) };
        let rate = RATE.to_string();
        let record = if let Some(p) = there("arecord") { vec![p.to_string_lossy().into_owned(), "-q".into(), "-t".into(), "raw".into(), "-f".into(), "S16_LE".into(), "-c".into(), "1".into(), "-r".into(), rate] }
            else if let Some(p) = there("parec") { vec![p.to_string_lossy().into_owned(), "--format=s16le".into(), "--channels=1".into(), format!("--rate={rate}")] }
            else { return Err("Nothing on this computer can record from the microphone: arecord is missing.".into()) };
        Ok(Ear { record, write, model })
    }
}

struct Recorder { child: Child, sound: Arc<Mutex<Vec<u8>>>, reads: Option<std::thread::JoinHandle<()>>, ear: Ear }
impl Recorder {
    fn start(ear: &Ear) -> Result<Recorder, String> {
        let mut child = Command::new(&ear.record[0]).args(&ear.record[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("The microphone could not be opened: {e}."))?;
        let (sound, mut out) = (Arc::new(Mutex::new(Vec::new())), child.stdout.take().ok_or("The microphone could not be opened.")?);
        let into = sound.clone();
        let reads = std::thread::spawn(move || { let mut b = [0u8; 8192]; while let Ok(n) = out.read(&mut b) { if n == 0 { break } if let Ok(mut s) = into.lock() { s.extend_from_slice(&b[..n]) } } });
        Ok(Recorder { child, sound, reads: Some(reads), ear: ear.clone() })
    }
    /// It ended by itself: there is no microphone, or it was taken away.
    fn over(&mut self) -> bool { matches!(self.child.try_wait(), Ok(Some(_))) }
    /// Stop, and write down what was said beside the window.
    fn finish(mut self, ctx: &egui::Context) -> Receiver<Result<String, String>> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let (sound, reads, ear, ctx) = (self.sound.clone(), self.reads.take(), self.ear.clone(), ctx.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            if let Some(r) = reads { let _ = r.join(); }
            let sound = sound.lock().map(|mut s| std::mem::take(&mut *s)).unwrap_or_default();
            let _ = tx.send(written(&ear, &sound));
            ctx.request_repaint();
        });
        rx
    }
}
/// The page was left while it recorded: the microphone is closed.
impl Drop for Recorder { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }

/// A recording as a sound file.
fn wav(sound: &[u8]) -> Vec<u8> {
    let n = sound.len() as u32;
    let mut v = Vec::with_capacity(sound.len() + 44);
    v.extend(b"RIFF"); v.extend((36 + n).to_le_bytes()); v.extend(b"WAVEfmt "); v.extend(16u32.to_le_bytes()); v.extend(1u16.to_le_bytes()); v.extend(1u16.to_le_bytes());
    v.extend(RATE.to_le_bytes()); v.extend((RATE * 2).to_le_bytes()); v.extend(2u16.to_le_bytes()); v.extend(16u16.to_le_bytes()); v.extend(b"data"); v.extend(n.to_le_bytes()); v.extend(sound);
    v
}
fn written(ear: &Ear, sound: &[u8]) -> Result<String, String> {
    if sound.len() < RATE as usize / 2 { return Err("Nothing was recorded. Is a microphone connected?".into()) }
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let file = std::env::temp_dir().join(format!("composer-speech-{}-{}.wav", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    // Only for the person who spoke.
    #[cfg(unix)] { std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600); }
    let kept = open.open(&file).and_then(|mut f| std::io::Write::write_all(&mut f, &wav(sound))).map_err(|e| format!("The recording could not be kept: {e}."));
    let out = kept.and_then(|()| Command::new(&ear.write).arg("-m").arg(&ear.model).arg("-f").arg(&file).args(["-l", "auto", "-nt", "-np"]).stdin(Stdio::null()).output().map_err(|e| format!("The speech could not be written down: {e}.")));
    let _ = std::fs::remove_file(&file);
    let out = out?;
    if !out.status.success() { return Err("The speech could not be written down.".into()) }
    let text = words(&String::from_utf8_lossy(&out.stdout));
    if text.is_empty() { Err("No words were heard.".into()) } else { Ok(text) }
}
/// Without what it notes about noise: "[BLANK_AUDIO]", "(music)".
fn words(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").split_inclusive([']', ')']).map(|p| match p.rfind(['[', '(']) { Some(i) if p.ends_with([']', ')']) => &p[..i], _ => p }).collect::<Vec<_>>().join("").split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Talk {
    /// With this recognizer, or without one for this reason. For tests.
    pub fn with(ear: Result<Ear, String>) -> Talk { Talk { state: State::Quiet, ear: Some(ear) } }
    pub fn listens(&self) -> bool { matches!(self.state, State::Records(..)) }
    /// The button. `field` is where the words go. On Windows and a Mac the system types them there itself; otherwise they
    /// come back here once, to be put in by the page.
    pub fn button(&mut self, ui: &mut Ui, field: &Response) -> Option<String> {
        let now = ui.input(|i| i.time);
        let ctx = ui.ctx().clone();
        let own = cfg!(any(windows, target_os = "macos")) && self.ear.is_none();
        let mut said = None;
        match &mut self.state {
            State::Opens(at) => { if now - *at > 0.12 { self.state = State::Quiet; if let Err(e) = dictate() { toast::warn(&ctx, e) } } else { ctx.request_repaint_after(Duration::from_millis(40)) } }
            State::Records(r, since) => {
                if r.over() || now - *since > LONGEST { if let State::Records(r, _) = std::mem::take(&mut self.state) { self.state = State::Reads(r.finish(&ctx)) } } else { ctx.request_repaint_after(Duration::from_secs(1)) }
            }
            State::Reads(rx) => match rx.try_recv() { Ok(Ok(t)) => { said = Some(t); self.state = State::Quiet; field.request_focus() } Ok(Err(e)) => { toast::warn(&ctx, e); self.state = State::Quiet } Err(TryRecvError::Disconnected) => self.state = State::Quiet, Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(200)) },
            State::Quiet => {}
        }
        match &self.state {
            State::Reads(_) => { states::busy(ui); hint(ui, "Writing it down..."); }
            State::Records(_, since) => {
                let r = controls::button_with(ui, Icon::Stop, "Done talking", controls::Tone::Danger, true, "");
                hint(ui, &format!("Listening, {}", crate::when::lasts((now - since).floor())));
                if r.clicked() && let State::Records(r, _) = std::mem::take(&mut self.state) { self.state = State::Reads(r.finish(&ctx)); ctx.request_repaint() }
            }
            _ => {
                let tip = if cfg!(windows) { "Talk instead of type. Opens voice typing of Windows (Win+H)" } else if cfg!(target_os = "macos") { "Talk instead of type. Starts dictation of the Mac" } else { "Talk instead of type. Click again when you are done" };
                if controls::button(ui, Icon::Voice, "Talk").on_hover_text(tip).clicked() {
                    if own { field.request_focus(); self.state = State::Opens(now); ctx.request_repaint() }
                    else {
                        // Looked for at the click, so that one that was just installed is found.
                        let ear = self.ear.clone().unwrap_or_else(Ear::find);
                        match ear.and_then(|e| Recorder::start(&e)) { Ok(r) => { self.state = State::Records(r, now); ctx.request_repaint() } Err(why) => toast::info(&ctx, why) }
                    }
                }
            }
        }
        said
    }
}

/// Voice typing of Windows, opened with its own keys. It writes into the field that has the keyboard.
#[cfg(windows)]
fn dictate() -> Result<(), String> {
    #[link(name = "user32")]
    unsafe extern "system" { fn keybd_event(key: u8, scan: u8, flags: u32, extra: usize); }
    const WIN: u8 = 0x5B;
    const H: u8 = 0x48;
    const UP: u32 = 2;
    // SAFETY: plain values; it does what the keyboard does.
    unsafe { keybd_event(WIN, 0, 0, 0); keybd_event(H, 0, 0, 0); keybd_event(H, 0, UP, 0); keybd_event(WIN, 0, UP, 0); }
    Ok(())
}
/// Dictation of the Mac: the action of "Start Dictation" in the Edit menu that every Mac program has.
#[cfg(target_os = "macos")]
fn dictate() -> Result<(), String> {
    let no = || "Dictation did not start. It is switched on in the Mac's System Settings, under Keyboard.".to_string();
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new().ok_or_else(no)?);
    // SAFETY: an action without a sender; `false` when nobody answers to it.
    if unsafe { app.sendAction_to_from(objc2::sel!(startDictation:), None, None) } { Ok(()) } else { Err(no()) }
}
#[cfg(not(any(windows, target_os = "macos")))]
fn dictate() -> Result<(), String> { Err("This system has no dictation of its own.".into()) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_words_are_kept() {
        assert_eq!(words(" [BLANK_AUDIO]\n"), "");
        assert_eq!(words("\n Turn on the lights (door closes) in the kitchen.\n [music]"), "Turn on the lights in the kitchen.");
    }
    #[test]
    fn a_sound_file_says_how_long_it_is() {
        let w = wav(&[1, 0, 2, 0]);
        assert_eq!((w.len(), &w[..4], &w[8..16], u32::from_le_bytes(w[4..8].try_into().unwrap()), u32::from_le_bytes(w[40..44].try_into().unwrap())), (48, &b"RIFF"[..], &b"WAVEfmt "[..], 40, 4));
    }
}
