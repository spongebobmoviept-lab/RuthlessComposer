//! Work in the background that has to come to its end: a backup, a restore, a project on its way to a controller,
//! an AI that writes a plan. A window that wants to renew itself waits for it, and closing the program asks first.

use std::sync::Mutex;

static NOW: Mutex<(u64, Vec<(u64, String)>)> = Mutex::new((0, Vec::new()));

/// Held as long as the work goes on.
#[must_use]
pub struct Work(u64);

/// `what` finishes the sentence "Not finished yet: ...", for example "a restore".
pub fn begin(what: &str) -> Work {
    let mut n = NOW.lock().unwrap_or_else(|e| e.into_inner());
    n.0 += 1;
    let id = n.0;
    n.1.push((id, what.into()));
    Work(id)
}

/// What is not finished yet.
pub fn now() -> Vec<String> { NOW.lock().unwrap_or_else(|e| e.into_inner()).1.iter().map(|w| w.1.clone()).collect() }

impl Drop for Work {
    fn drop(&mut self) { NOW.lock().unwrap_or_else(|e| e.into_inner()).1.retain(|w| w.0 != self.0) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_is_over_when_it_is_let_go() {
        let a = super::begin("a test");
        assert!(super::now().contains(&"a test".to_string()));
        drop(a);
        assert!(!super::now().contains(&"a test".to_string()));
    }
}
