//! The native macOS application menu: the bold "Composer" menu at the top-left of the Mac screen,
//! with About, Settings… and Quit. Only built on macOS; this file is compiled out everywhere else,
//! so Linux and Windows are byte-for-byte unchanged.
//!
//! Why it is here: eframe 0.38 / winit 0.30 build no menu of their own (eframe only *renames* an
//! application menu that already exists). Without one, a Mac shows no "Composer" menu in the screen
//! menu bar. We build that one menu ourselves and hand it to `NSApplication`. The program keeps its
//! own in-window menu bar (File/Edit/View/…) exactly as before; this adds only the one menu macOS
//! expects an app to own.
//!
//! The menu's own items do not use AppKit's standard actions for About/Settings/Quit. Each sets a
//! flag that the running app reads once a frame (see [`pending`]) and turns into the very same
//! command the in-window menu runs: `shell.about`, `shell.settings`, `shell.exit`. So **Quit goes
//! through the normal close path and still saves on the way out** — it never calls `terminate:`,
//! which would skip eframe's `on_exit`, and it keeps the "not finished yet, sure to close?" guard.
//! Hide / Hide Others / Show All are AppKit's own standard items (nil target → the responder chain
//! handles them on `NSApplication`).
//!
//! The system itself asks in another way: Dock > Quit, logging out, a restart and an installer send `terminate:`. With nothing
//! running that is fine: winit ends its loop in `applicationWillTerminate:` and eframe still calls `on_exit`, which saves.
//! With work running the answer is no, and the question stands in the window: [`may_terminate`]. `parting.rs` does the
//! same on Windows.

use std::sync::{Once, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};

use area::log;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, NSObject, NSObjectProtocol, Sel};
use objc2::{AnyThread, MainThreadMarker, define_class, ffi, msg_send, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::NSString;

/// What the native menu asked for, read and cleared each frame by the app. Set on the main thread
/// (AppKit calls menu actions there); read on the main thread; an atomic keeps it simple and safe.
/// Asked to draw when something was chosen: an idle window draws nothing and would not see the flag until the pointer moves.
static WINDOW: OnceLock<egui::Context> = OnceLock::new();
fn want(what: &AtomicBool) {
    what.store(true, Ordering::SeqCst);
    if let Some(c) = WINDOW.get() { c.request_repaint() }
}
static WANT_ABOUT: AtomicBool = AtomicBool::new(false);
static WANT_SETTINGS: AtomicBool = AtomicBool::new(false);
static WANT_QUIT: AtomicBool = AtomicBool::new(false);

define_class!(
    // SAFETY:
    // - The superclass `NSObject` has no subclassing requirements.
    // - `MenuTarget` has no instance variables and does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "C4ComposerMenuTarget"]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(c4About:))]
        fn about(&self, _sender: Option<&AnyObject>) {
            want(&WANT_ABOUT);
        }
        #[unsafe(method(c4Settings:))]
        fn settings(&self, _sender: Option<&AnyObject>) {
            want(&WANT_SETTINGS);
        }
        #[unsafe(method(c4Quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            want(&WANT_QUIT);
        }
    }

    unsafe impl NSObjectProtocol for MenuTarget {}
);

impl MenuTarget {
    fn new() -> Retained<Self> {
        // No custom `init` and no ivars, so the plain `init` on the allocation (not `super(...)`,
        // which objc2 reserves for inside a defined `init`) gives a ready NSObject subclass.
        unsafe { msg_send![Self::alloc(), init] }
    }
}

/// `NSTerminateCancel` and `NSTerminateNow`.
const STAY: usize = 0;
const GO: usize = 1;
/// The answer to `applicationShouldTerminate:`. AppKit asks on the main thread and gets it at once; nothing is waited for.
/// The question in the window is the one of Quit.
unsafe extern "C-unwind" fn may_terminate(_: *mut AnyObject, _: Sel, app: *mut AnyObject) -> usize {
    let left = area::c4_ctx::work::now();
    if left.is_empty() { return GO }
    log::log().push(log::Entry::new(log::Level::Info, log::Source::App, "mac-quit", &format!("The system asked to quit. Not finished yet: {}", left.join(", "))));
    // SAFETY: AppKit hands over the running application, on the main thread.
    if let Some(app) = unsafe { app.as_ref() } { unsafe { bring_back(app) } }
    want(&WANT_QUIT);
    STAY
}
/// A hidden or minimized window draws nothing, so nobody would see the question.
///
/// # Safety
/// `app` is the `NSApplication`, on the main thread.
unsafe fn bring_back(app: &AnyObject) {
    unsafe {
        let none: Option<&AnyObject> = None;
        let () = msg_send![app, unhide: none];
        let windows: Option<Retained<AnyObject>> = msg_send![app, windows];
        let Some(windows) = windows else { return };
        let n: usize = msg_send![&*windows, count];
        for i in 0..n {
            let w: Option<Retained<AnyObject>> = msg_send![&*windows, objectAtIndex: i];
            let Some(w) = w else { continue };
            let small: Bool = msg_send![&*w, isMiniaturized];
            if small.as_bool() { let () = msg_send![&*w, deminiaturize: none]; }
        }
        let () = msg_send![app, activateIgnoringOtherApps: Bool::YES];
    }
}
/// winit owns the delegate of the application and does not answer `applicationShouldTerminate:`, so AppKit takes that as yes.
/// Adds the answer to its class. False: there was one already, or there is no delegate.
fn answer_the_system(app: &NSApplication) -> bool {
    // SAFETY: the delegate is an ordinary object; the method gets the arguments and the answer that its types say
    // (unsigned long, self, selector, object). Setting the same delegate again makes AppKit look at what it answers.
    unsafe {
        let delegate: Option<Retained<AnyObject>> = msg_send![app, delegate];
        let Some(delegate) = delegate else { return false };
        let class: *const AnyClass = delegate.class();
        let f: unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize = may_terminate;
        let f: Imp = std::mem::transmute(f);
        let added = ffi::class_addMethod(class.cast_mut(), sel!(applicationShouldTerminate:), f, c"Q@:@".as_ptr()).as_bool();
        if added { let () = msg_send![app, setDelegate: &*delegate]; }
        added
    }
}

/// Add one item to a menu: `title`, an optional one-letter key equivalent (⌘ is AppKit's default
/// modifier, so `"q"` shows and works as ⌘Q), the action selector, and an optional target. A `None`
/// target lets the action travel the responder chain to `NSApplication` (the standard Hide items).
fn add(menu: &NSMenu, mtm: MainThreadMarker, title: &str, key: &str, action: Sel, target: Option<&AnyObject>) {
    let item = NSMenuItem::new(mtm);
    item.setTitle(&NSString::from_str(title));
    if !key.is_empty() {
        item.setKeyEquivalent(&NSString::from_str(key));
    }
    // SAFETY: the selector exists on the target (the custom items) or on `NSApplication` up the
    // responder chain (the standard items); the target outlives the menu (it is leaked below).
    unsafe {
        item.setAction(Some(action));
        item.setTarget(target);
    }
    menu.addItem(&item);
}

/// Build the application menu and give it to `NSApplication`, once. A no-op off the main thread
/// (so a test harness, which runs on a spawned thread, never touches AppKit), and of course a no-op
/// on any system but macOS, where this whole file does not exist.
pub fn install(window: &egui::Context) {
    let _ = WINDOW.set(window.clone());
    static ONCE: Once = Once::new();
    let Some(mtm) = MainThreadMarker::new() else { return };
    ONCE.call_once(|| {
        let app = NSApplication::sharedApplication(mtm);
        let target = MenuTarget::new();
        let any: &AnyObject = &target; // MenuTarget -> NSObject -> AnyObject, by deref coercion

        let app_menu = NSMenu::new(mtm);
        app_menu.setTitle(&NSString::from_str("Composer"));
        add(&app_menu, mtm, "About Composer", "", sel!(c4About:), Some(any));
        app_menu.addItem(&NSMenuItem::separatorItem(mtm));
        add(&app_menu, mtm, "Settings…", ",", sel!(c4Settings:), Some(any));
        app_menu.addItem(&NSMenuItem::separatorItem(mtm));
        add(&app_menu, mtm, "Hide Composer", "h", sel!(hide:), None);
        add(&app_menu, mtm, "Hide Others", "", sel!(hideOtherApplications:), None);
        add(&app_menu, mtm, "Show All", "", sel!(unhideAllApplications:), None);
        app_menu.addItem(&NSMenuItem::separatorItem(mtm));
        add(&app_menu, mtm, "Quit Composer", "q", sel!(c4Quit:), Some(any));

        // The menu bar is one item whose submenu is the application menu. macOS shows the app's name
        // on it (eframe keeps the title in step with the window title too).
        let bar = NSMenu::new(mtm);
        let app_item = NSMenuItem::new(mtm);
        app_item.setSubmenu(Some(&app_menu));
        bar.addItem(&app_item);
        // Minimize and Zoom are the window's own; Close is this program's one window, so it asks and saves like Quit.
        let window_menu = NSMenu::new(mtm);
        window_menu.setTitle(&NSString::from_str("Window"));
        add(&window_menu, mtm, "Minimize", "m", sel!(performMiniaturize:), None);
        add(&window_menu, mtm, "Zoom", "", sel!(performZoom:), None);
        window_menu.addItem(&NSMenuItem::separatorItem(mtm));
        add(&window_menu, mtm, "Close Window", "w", sel!(c4Quit:), Some(any));
        let window_item = NSMenuItem::new(mtm);
        window_item.setSubmenu(Some(&window_menu));
        bar.addItem(&window_item);
        app.setWindowsMenu(Some(&window_menu));
        app.setMainMenu(Some(&bar));

        // A menu item holds no strong reference to its target, so keep it alive for the app's life.
        // The menu is held by `NSApplication`; leaking our handle to it is harmless and keeps it set.
        std::mem::forget(target);
        std::mem::forget(bar);
        let answers = answer_the_system(&app);

        // No screenshot is possible over ssh (TCC blocks screencapture/Accessibility), so prove the
        // install by reading the menu back from `NSApplication`: `installed=true` means the screen
        // menu bar now carries the "Composer" application menu with these items.
        let installed = app
            .mainMenu()
            .and_then(|bar| bar.itemAtIndex(0))
            .and_then(|item| item.submenu())
            .is_some();
        log::log().push(log::Entry::new(
            log::Level::Info,
            log::Source::App,
            "mac-menu",
            &format!(
                "native application menu installed={installed}; items=[About Composer, Settings…, \
                 Hide Composer, Hide Others, Show All, Quit Composer]; About/Settings/Quit route to \
                 shell.about/shell.settings/shell.exit (Quit saves on the way out); asked before the system quits it: {answers}"
            ),
        ));
    });
}

/// The commands the native menu asked for since the last frame, cleared as they are read. The app
/// publishes each as the ordinary `Msg::Run`, so a native-menu Quit is the same as File ▸ Exit.
pub fn pending() -> Vec<&'static str> {
    let mut out = Vec::new();
    if WANT_ABOUT.swap(false, Ordering::SeqCst) {
        out.push("shell.about");
    }
    if WANT_SETTINGS.swap(false, Ordering::SeqCst) {
        out.push("shell.settings");
    }
    if WANT_QUIT.swap(false, Ordering::SeqCst) {
        out.push("shell.exit");
    }
    out
}
