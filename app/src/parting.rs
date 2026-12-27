//! Closing that did not come from the window's own button: another program, an installer or the system asks for it.
//!
//! A plain close message (`WM_CLOSE`) comes in as a close request like any other, see `App::leaving`. When Windows ends the session,
//! or an installer wants the files, it does not ask that way: it sends `WM_QUERYENDSESSION`, which the window library does not
//! answer, and the program is ended in the middle of whatever it does. Here it is answered: with nothing running the window closes
//! like with its button; with work running Windows is told why it has to wait, and the question stands in the window.

/// What to answer when the session is to end. `left` is what is not finished yet.
pub fn may_end(left: &[String]) -> Result<(), String> {
    if left.is_empty() { Ok(()) } else { Err(format!("Not finished yet: {}.", left.join(", "))) }
}

static ENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The session ends for sure, and no question can hold it any more.
pub fn ending() -> bool { ENDING.load(std::sync::atomic::Ordering::Relaxed) }

/// Linux ends a program with a signal (a shutdown, `kill`, a terminal that closes), and so does a Mac beside its own way
/// (`mac_menu.rs`). It cannot be held up by a question: the window closes as with its button, which saves and ends what was started.
#[cfg(unix)]
pub fn listen(cc: &eframe::CreationContext) {
    let ctx = cc.egui_ctx.clone();
    let _ = std::thread::Builder::new().name("signals".into()).spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        rt.block_on(async {
            use tokio::signal::unix::{SignalKind, signal};
            let (Ok(mut term), Ok(mut hang), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::hangup()), signal(SignalKind::interrupt())) else { return };
            loop {
                tokio::select! { _ = term.recv() => {}, _ = hang.recv() => {}, _ = int.recv() => {} }
                // Asked a second time: at once.
                if ENDING.swap(true, std::sync::atomic::Ordering::Relaxed) { c4_ai::end_all(); std::process::exit(0) }
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        });
    });
}
#[cfg(not(any(windows, unix)))]
pub fn listen(_: &eframe::CreationContext) {}

#[cfg(windows)]
pub fn listen(cc: &eframe::CreationContext) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(h) = cc.window_handle() else { return };
    let RawWindowHandle::Win32(h) = h.as_raw() else { return };
    // Safe: it is the window that was just made, by the thread that made it.
    unsafe { win::SetWindowSubclass(h.hwnd.get(), win::heard, 0xC4, 0) };
}

#[cfg(windows)]
mod win {
    pub type Heard = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;
    #[link(name = "comctl32")]
    unsafe extern "system" {
        pub fn SetWindowSubclass(window: isize, f: Heard, id: usize, data: usize) -> i32;
        fn RemoveWindowSubclass(window: isize, f: Heard, id: usize) -> i32;
        fn DefSubclassProc(window: isize, message: u32, w: usize, l: isize) -> isize;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn PostMessageW(window: isize, message: u32, w: usize, l: isize) -> i32;
        fn ShutdownBlockReasonCreate(window: isize, why: *const u16) -> i32;
        fn ShutdownBlockReasonDestroy(window: isize) -> i32;
    }
    const CLOSE: u32 = 0x10;
    const QUERY_END: u32 = 0x11;
    const END: u32 = 0x16;
    const GONE: u32 = 0x82;
    pub unsafe extern "system" fn heard(window: isize, message: u32, w: usize, l: isize, id: usize, _: usize) -> isize {
        unsafe {
            match message {
                QUERY_END => match super::may_end(&area::c4_ctx::work::now()) {
                    Ok(()) => { ShutdownBlockReasonDestroy(window); 1 }
                    Err(why) => {
                        let why: Vec<u16> = why.encode_utf16().chain([0]).collect();
                        ShutdownBlockReasonCreate(window, why.as_ptr());
                        // The same question as with the Close button.
                        PostMessageW(window, CLOSE, 0, 0);
                        0
                    }
                },
                // It ends for sure (w is not 0), or only this program has to go: close as with the button.
                END => { if w != 0 { super::ENDING.store(true, std::sync::atomic::Ordering::Relaxed); PostMessageW(window, CLOSE, 0, 0); } else { ShutdownBlockReasonDestroy(window); } 0 }
                GONE => { RemoveWindowSubclass(window, heard, id); DefSubclassProc(window, message, w, l) }
                _ => DefSubclassProc(window, message, w, l),
            }
        }
    }
}
