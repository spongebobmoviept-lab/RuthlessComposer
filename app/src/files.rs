//! The system's own window to choose files, for `kit::files`: the portal of the desktop on Linux (or zenity), and what
//! every program shows on a Mac and on Windows.
use egui::Context;
use kit::files::{Asked, What};

/// Once a frame, on the thread of the window: a Mac wants its windows from there.
pub fn serve(ctx: &Context, frame: &eframe::Frame) { for a in kit::files::asked() { open(a, ctx.clone(), frame) } }

fn open(a: Asked, ctx: Context, frame: &eframe::Frame) {
    let q = &a.q;
    let mut d = rfd::AsyncFileDialog::new().set_title(&q.title).set_parent(frame);
    if let Some(f) = &q.folder { d = d.set_directory(f) }
    if q.what == What::Save { d = d.set_file_name(&q.name).set_can_create_directories(true) }
    for (name, ends) in &q.kinds { d = d.add_filter(name, ends) }
    if !q.kinds.is_empty() && q.what != What::Save { d = d.add_filter("All files", &["*"]) }
    let one = |f: Option<rfd::FileHandle>| f.map(|f| vec![f.path().to_path_buf()]);
    // Made here, waited for elsewhere.
    macro_rules! wait { ($f:expr, $to:expr) => {{ let f = $f; std::thread::spawn(move || {
        #[cfg(target_os = "linux")]
        if !crate::zenity::portal() {
            // Nothing at all: dropped without an answer, the question is asked in a window of our own.
            match crate::zenity::ask("zenity".as_ref(), &a.q, || a.over()) { Some(v) => a.answer(v), None => drop(a) }
            ctx.request_repaint();
            return
        }
        a.answer($to(pollster::block_on(f)));
        ctx.request_repaint();
    }); }} }
    match q.what {
        What::File => wait!(d.pick_file(), one),
        What::Folder => wait!(d.pick_folder(), one),
        What::Save => wait!(d.save_file(), one),
        What::Files => wait!(d.pick_files(), |v: Option<Vec<rfd::FileHandle>>| v.map(|v| v.iter().map(|f| f.path().to_path_buf()).collect())),
    }
}
