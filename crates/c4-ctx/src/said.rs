//! What a computer or a network says when something fails, in words for a person.

/// An error of the computer or the network in plain words, with what to do next. What is plain already stays as it
/// is. The exact text of the system is in the Live Log.
pub fn in_words(error: &str) -> String {
    let e = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| e.contains(w));
    let said = if has(&["connection refused", "os error 111", "os error 10061"]) {
        "The controller is there, but this service of it is not running. After a start it needs about half a minute: wait, then try again."
    // Not every failed handshake: a certificate the controller does not take is another story, told as it is.
    } else if has(&["unexpected eof", "connection reset", "broken pipe"]) {
        "The controller hung up. It does that while it starts: wait a few seconds, then try again."
    } else if has(&["timed out", "deadline has elapsed", "os error 110"]) {
        "The controller did not answer in time. Check that it is switched on and on the network, then try again."
    } else if has(&["no route to host", "network is unreachable", "os error 113", "os error 101"]) {
        "The controller cannot be reached from this computer. Check the network cable or the Wi-Fi, then try again."
    // The next three only when the computer itself said it ("os error"): a controller can say "permission denied" too.
    } else if e.contains("os error") && has(&["no such file", "os error 2)", "cannot find the file", "cannot find the path"]) {
        "There is no such file. Check the name and the folder."
    } else if e.contains("os error") && has(&["permission denied", "os error 13", "access is denied"]) {
        "This computer does not allow that here. Choose another folder."
    } else if e.contains("os error") && has(&["no space left", "os error 28"]) {
        "The disk of this computer is full. Make room, then try again."
    } else {
        return error.to_string();
    };
    // What was being done stays in front: "driver files: ..." reads on as a sentence.
    match error.split_once(": ").map(|(what, _)| what).filter(|w| !w.to_lowercase().contains("error") && w.len() < 60 && !w.contains('/')) {
        Some(what) => format!("{what}: {said}"),
        None => said.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_of_the_computer_are_said_in_words() {
        assert_eq!(in_words("network error: Connection refused (os error 111)"), "The controller is there, but this service of it is not running. After a start it needs about half a minute: wait, then try again.");
        assert_eq!(in_words("driver files: network error: Connection refused (os error 111)"), "driver files: The controller is there, but this service of it is not running. After a start it needs about half a minute: wait, then try again.");
        assert!(in_words("TLS error: handshake failed: unexpected EOF; retry at security level 0: handshake failed: unexpected EOF").starts_with("The controller hung up."));
        assert_eq!(in_words("No such file or directory (os error 2)"), "There is no such file. Check the name and the folder.");
        assert_eq!(in_words("This file could not be opened: No such file or directory (os error 2)"), "This file could not be opened: There is no such file. Check the name and the folder.");
        // What is plain already is left alone, and so is what a controller says in the same words.
        assert_eq!(in_words("This backup is incomplete."), "This backup is incomplete.");
        assert_eq!(in_words("The Director refused: permission denied for this session"), "The Director refused: permission denied for this session");
        assert_eq!(in_words("TLS error: handshake failed: certificate unknown"), "TLS error: handshake failed: certificate unknown");
        for said in ["network error: Connection refused (os error 111)", "operation timed out", "Permission denied (os error 13)"] {
            let t = in_words(said);
            assert!(!t.contains("os error") && !t.to_lowercase().contains("network error"), "{t}");
        }
    }
}
