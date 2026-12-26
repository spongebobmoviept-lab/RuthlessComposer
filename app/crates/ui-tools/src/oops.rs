//! What went wrong, in plain words first, and what the computer or the controller said behind "Details".
use area::{AreaError, Cx, Loaded, Ops};
use egui::Ui;
use kit::{Icon, controls, states, theme};
use std::sync::Arc;

/// Words nobody has to know, in small letters. One of them in a message makes it a technical one.
const TECH: &[&str] = &["tls", "ssl", "handshake", "certificate verify", "os error", "soap", "network error", "http ", "deadline", "unexpected eof", "dns error", "parse error", "invalid utf", "connection reset", "broken pipe"];
fn technical(t: &str) -> bool { let t = t.to_lowercase(); TECH.iter().any(|w| t.contains(w)) }

/// What to say, and what stands behind Details. Nothing there: the message was plain already.
pub fn plain(e: &AreaError) -> (String, String) {
    let m = e.message.trim();
    if !technical(m) { return (m.to_string(), String::new()) }
    let low = m.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| low.contains(w));
    let why = if has(&["certificate", "tls", "ssl", "handshake"]) { "The secure connection could not be made. Look whether the date of this computer is right and whether a firewall looks into connections, then try again." }
        else if has(&["os error 5)", "access is denied", "permission denied"]) { "This computer did not allow it." }
        else if has(&["refused", "10061"]) { "Nothing answers there. After a restart it can take a minute or two." }
        else if has(&["dns error", "lookup address", "11001"]) { "The address was not found. Look whether this computer has internet." }
        else if has(&["timed out", "deadline", "10060"]) { "There was no answer in time. Try again in a moment." }
        else if has(&["eof", "reset", "broken pipe", "unreachable", "10054", "10065"]) { "The connection was cut off. Try again in a moment." }
        else { "It did not work. Try again; if it stays that way, make a Support Zip in Tools > This Computer." };
    // What was being done stays in front, where it is said in plain words.
    let head = m.split_once(": ").map(|(h, _)| h.trim()).filter(|h| h.len() < 90 && h.contains(' ') && !technical(h)).map(|h| format!("{}. ", h.trim_end_matches('.'))).unwrap_or_default();
    (format!("{head}{why}"), m.to_string())
}
/// A message at the edge. The words of the computer are in the Live Log, where every call has its line.
pub fn error(cx: &Cx, e: &AreaError) {
    let (said, tech) = plain(e);
    cx.error(&if tech.is_empty() { e.clone() } else { AreaError::new(e.status, &e.code, format!("{said} (Details: View > Live Log)")) })
}
/// "Details", closed; a click shows what was said.
pub fn details(ui: &mut Ui, tech: &str) {
    if tech.is_empty() { return }
    let id = egui::Id::unique(("tools-details", tech));
    let mut open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    if controls::link(ui, if open { "Hide Details" } else { "Details" }).clicked() { open = !open; ui.data_mut(|d| d.insert_temp(id, open)); }
    if open { controls::code(ui, tech); }
}
/// The band on a page that still shows something else.
pub fn note(ui: &mut Ui, head: &str, e: &AreaError) {
    let (said, tech) = plain(e);
    states::note(ui, Icon::Warning, format!("{head} {said}").trim());
    if !tech.is_empty() { ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); ui.vertical(|ui| details(ui, &tech)); }); }
}
pub trait Tell<T> {
    /// As [`Loaded::show`], with the plain words first. `what` is read again by Try again: "tools/network".
    fn tell(self, ui: &mut Ui, ops: &Ops, what: &str, reading: &str) -> Option<Arc<T>>;
}
impl<T> Tell<T> for Loaded<T> {
    fn tell(self, ui: &mut Ui, ops: &Ops, what: &str, reading: &str) -> Option<Arc<T>> {
        if self.value.is_none() && !self.busy && let Some(e) = &self.error {
            let (said, tech) = plain(e);
            if !tech.is_empty() {
                controls::padded(ui, |ui| details(ui, &tech));
                if states::error(ui, "This could not be read", &said) { ops.refresh(what) }
                return None;
            }
        }
        self.show(ui, ops, reading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_words_first_and_the_technical_ones_behind() {
        let of = |m: &str| plain(&AreaError::conflict(m));
        let (said, tech) = of("Control4's list of versions could not be read: TLS error: certificate verify failed (unable to get local issuer certificate)");
        assert!(said.starts_with("Control4's list of versions could not be read. The secure connection could not be made.") && !said.contains("TLS"), "{said}");
        assert!(tech.contains("local issuer"));
        assert_eq!(of("network error: Connection refused (os error 111)").0, "Nothing answers there. After a restart it can take a minute or two.");
        assert_eq!(of("The project is locked. Nothing was sent."), ("The project is locked. Nothing was sent.".to_string(), String::new()), "what is plain is left as it is");
    }
}
