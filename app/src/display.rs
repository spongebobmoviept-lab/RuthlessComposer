//! The screen can go away before the program does: the X server ends, the desktop crashes, a remote session breaks off. The
//! window library cannot go on then and panics, or the X library ends the program. That is no mistake of Composer, so the next
//! start does not speak of one. It is asked at the connection itself, never guessed from the words of an error: a mistake while
//! the screen is there counts as always.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static OPENED: AtomicBool = AtomicBool::new(false);
/// Whether there ever was a window.
pub fn opened() -> bool { OPENED.load(Relaxed) }

/// The window is there: remember what it is connected with.
pub fn watch(cc: &eframe::CreationContext) {
    OPENED.store(true, Relaxed);
    #[cfg(target_os = "linux")]
    linux::watch(cc);
    #[cfg(not(target_os = "linux"))]
    let _ = cc;
    #[cfg(feature = "field")]
    field::crash::excuse(gone);
}
/// The connection to the screen is broken.
pub fn gone() -> bool {
    #[cfg(target_os = "linux")]
    return linux::gone();
    #[cfg(not(target_os = "linux"))]
    false
}
/// Close after that. Settings are saved while one works, so there is nothing left to save. No failure either: a new version is not
/// a bad one for this.
pub fn over() -> ! {
    use area::log;
    log::log().push(log::Entry::new(log::Level::Warn, log::Source::App, "screen", "The screen this window was on is gone, so Composer closed."));
    eprintln!("The screen this window was on is gone, so Composer closed.");
    #[cfg(feature = "field")]
    field::crash::closed();
    c4_ai::end_all();
    std::process::exit(0)
}

#[cfg(target_os = "linux")]
mod linux {
    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    use std::ffi::{CStr, c_int, c_void};
    use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

    /// The connection, held once more by us: the libraries may close theirs, and the number would be another file then.
    static OURS: AtomicI32 = AtomicI32::new(-1);
    type Of = unsafe extern "C" fn(*mut c_void) -> c_int;
    type Broken = unsafe extern "C" fn(*mut c_void) -> c_int;

    /// A function of a library that the window library has loaded.
    fn find(library: &CStr, name: &CStr) -> Option<*mut c_void> {
        // SAFETY: both names end with a zero. The library stays loaded.
        let f = unsafe { let l = libc::dlopen(library.as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD); if l.is_null() { return None } libc::dlsym(l, name.as_ptr()) };
        (!f.is_null()).then_some(f)
    }
    pub fn watch(cc: &eframe::CreationContext) {
        let Ok(h) = cc.display_handle() else { return };
        let (library, name, display) = match h.as_raw() {
            RawDisplayHandle::Xlib(x) => (c"libX11.so.6", c"XConnectionNumber", x.display),
            RawDisplayHandle::Wayland(w) => (c"libwayland-client.so.0", c"wl_display_get_fd", Some(w.display)),
            _ => return,
        };
        let (Some(display), Some(f)) = (display, find(library, name)) else { return };
        // SAFETY: both functions take the open display and give the number of its connection.
        let fd = unsafe { std::mem::transmute::<*mut c_void, Of>(f)(display.as_ptr()) };
        hold(fd);
        // The X library ends the program by itself when nobody else does.
        if let Some(f) = find(library, c"XSetIOErrorHandler") {
            // SAFETY: it takes a function of this kind.
            unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Option<Broken>) -> Option<Broken>>(f)(Some(broken)) };
        }
    }
    unsafe extern "C" fn broken(_: *mut c_void) -> c_int { super::over() }

    fn hold(fd: c_int) {
        // SAFETY: a wrong number only gives an error.
        let ours = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
        if ours >= 0 { OURS.store(ours, Relaxed) }
    }
    /// The other side has closed it. What it sent before that may still be waiting.
    pub fn gone() -> bool {
        let fd = OURS.load(Relaxed);
        if fd < 0 { return false }
        let mut p = libc::pollfd { fd, events: libc::POLLRDHUP, revents: 0 };
        // SAFETY: one entry, and it does not wait.
        unsafe { libc::poll(&mut p, 1, 0) > 0 && p.revents & (libc::POLLRDHUP | libc::POLLHUP | libc::POLLERR) != 0 }
    }

    #[test]
    fn a_connection_that_is_gone_is_told_from_one_that_waits() {
        use std::io::Write;
        use std::os::fd::AsRawFd;
        assert!(!gone(), "there is none yet");
        let (mine, mut screen) = std::os::unix::net::UnixStream::pair().unwrap();
        hold(mine.as_raw_fd());
        assert!(!gone());
        screen.write_all(b"unread").unwrap();
        assert!(!gone(), "something to read is no end");
        drop(mine);
        assert!(!gone(), "the library closed its own end, the screen is there");
        drop(screen);
        assert!(gone());
    }
}
