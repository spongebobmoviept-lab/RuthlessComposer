//! One window for one set of settings. Two on the same settings write over each other, so a second click on the icon brings up
//! the window that is there. The first holds a lock on a file beside the settings; the system lets go of it however the
//! program ends, so nothing is ever left behind. A copy with settings of its own (`COMPOSER_CONFIG`) has a lock of its own.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

/// Set by "Restart": the window before this one is on its way out, so wait for it instead of calling it up.
pub const AFTER: &str = "COMPOSER_AFTER";

pub enum Place { /** This one is it. Keep the file as long as the program runs. */ Mine(Option<File>), /** Another window is there and came up. */ Shown }

/// `show` asks the other window to come up and says whether it answered.
pub fn place(dir: &Path, after: bool, show: impl Fn() -> bool) -> Place {
    let _ = std::fs::create_dir_all(dir);
    // Without a lock (a folder that cannot be written, a disk that knows none) it is as it always was.
    let Ok(f) = File::options().create(true).write(true).truncate(false).open(dir.join("open.lock")) else { return Place::Mine(None) };
    let free = |long: Duration| { let end = Instant::now() + long; loop { match f.try_lock() { Ok(()) | Err(TryLockError::Error(_)) => return true, Err(TryLockError::WouldBlock) if Instant::now() >= end => return false, _ => std::thread::sleep(Duration::from_millis(40)) } } };
    if free(if after { Duration::from_secs(15) } else { Duration::ZERO }) { return Place::Mine(Some(f)) }
    // It may only just be starting and not listen yet, or be closing: then the place is free in a moment.
    let end = Instant::now() + Duration::from_secs(6);
    while Instant::now() < end {
        if show() { return if free(Duration::from_millis(500)) { Place::Mine(Some(f)) } else { Place::Shown } }
        if free(Duration::from_millis(250)) { return Place::Mine(Some(f)) }
    }
    // It does not answer at all: better a second window than none.
    Place::Mine(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_second_one_steps_back() {
        let d = tempfile::tempdir().unwrap();
        let Place::Mine(Some(first)) = place(d.path(), false, || panic!("nobody to ask")) else { panic!("the first one is it") };
        assert!(matches!(place(d.path(), false, || true), Place::Shown));
        // Other settings: another window.
        assert!(matches!(place(&d.path().join("own"), false, || panic!("nobody to ask")), Place::Mine(Some(_))));
        // It closes while it is asked, or after "Restart": the next one takes the place, and does not call it up again.
        let t = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(200)); drop(first) });
        let Place::Mine(Some(next)) = place(d.path(), true, || panic!("it is on its way out")) else { panic!("it waits") };
        t.join().unwrap();
        let t = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(200)); drop(next) });
        assert!(matches!(place(d.path(), false, || true), Place::Mine(Some(_))));
        t.join().unwrap();
    }
}
