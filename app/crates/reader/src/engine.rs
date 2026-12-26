//! Draws the pages of a PDF, or a picture, on threads of their own. The window says what it wants to see, the most important first,
//! and gets strips of pixels small enough to hand one or two of them to the graphics card in a frame.
use c4_area_docs::pdf::{self, Area, Chapter, Eyes, PageText};
use c4_area_docs::search::Plain;
use c4_area_docs::sheet::{self, Artist, Pixels};
use egui::{ColorImage, Context, Vec2, vec2};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// Pixels of one square of a page that is looked at from very near.
pub const CELL: u32 = 1024;
/// Rows of pixels in a strip.
const STRIP: usize = 256;

/// A picture of a page, or of one square of it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Shot {
    pub page: usize,
    /// Pixels across the whole page.
    pub wide: u32,
    pub dark: bool,
    pub cell: Option<(u32, u32)>,
}
impl Shot {
    /// Pixels down the whole page.
    pub fn high(&self, size: Vec2) -> u32 { high(self.wide, size) }
    /// Left, top, right and bottom of this picture in the pixels of the whole page.
    pub fn area(&self, size: Vec2) -> [u32; 4] {
        let (w, h) = (self.wide, self.high(size));
        match self.cell { None => [0, 0, w, h], Some((x, y)) => [(x * CELL).min(w), (y * CELL).min(h), ((x + 1) * CELL).min(w), ((y + 1) * CELL).min(h)] }
    }
}
pub fn high(wide: u32, size: Vec2) -> u32 { sheet::high(wide, (size.x, size.y)) }

/// Some rows of a picture.
pub struct Strip { pub top: u32, pub image: ColorImage }

pub enum News {
    Open { sizes: Vec<Vec2>, chapters: Vec<Chapter> },
    /// In plain words.
    Failed(String),
    /// Without strips: this page cannot be drawn.
    Drawn(Shot, Vec<Strip>),
    Words(usize, Arc<(PageText, Plain)>),
}

#[derive(Default)]
struct Desk { want: Vec<Shot>, busy: HashSet<Shot>, /// Finished, but the window has not picked them up yet.
    sent: HashSet<Shot>, /// Pages whose words were not read yet.
    words: BTreeSet<usize>, near: usize, stop: bool }
type Shared = Arc<(Mutex<Desk>, Condvar)>;
fn lock(d: &Shared) -> MutexGuard<'_, Desk> { d.0.lock().unwrap_or_else(|e| e.into_inner()) }

pub struct Engine { desk: Shared, news: Receiver<News>, last: (Vec<Shot>, usize) }

impl Engine {
    /// `turn`: all pages turned to the right by so many degrees.
    pub fn open(ctx: &Context, path: PathBuf, turn: i64) -> Engine {
        let (desk, (out, news)) = (Shared::default(), channel());
        let (d, c) = (desk.clone(), ctx.clone());
        let started = std::thread::Builder::new().name("reader".into()).spawn(move || run(&path, turn, &d, &out, &c));
        debug_assert!(started.is_ok());
        Engine { desk, news, last: (vec![], 0) }
    }
    /// What was finished since the last frame.
    pub fn news(&self) -> Vec<News> {
        let all: Vec<News> = self.news.try_iter().collect();
        if all.iter().any(|n| matches!(n, News::Drawn(..))) {
            let mut d = lock(&self.desk);
            for n in &all { if let News::Drawn(s, _) = n { d.sent.remove(s); } }
        }
        all
    }
    /// What to draw now, the most important first, and the page whose words are needed first.
    pub fn want(&mut self, shots: Vec<Shot>, near: usize) {
        if self.last.0 == shots && self.last.1 == near { return }
        let mut d = lock(&self.desk);
        d.want = shots.iter().filter(|s| !d.sent.contains(s)).copied().collect();
        d.near = near;
        drop(d);
        self.last = (shots, near);
        self.desk.1.notify_all();
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        // The threads end after the page they are at. Nobody waits for them.
        lock(&self.desk).stop = true;
        self.desk.1.notify_all();
    }
}

fn run(path: &Path, turn: i64, desk: &Shared, out: &Sender<News>, ctx: &Context) {
    let all = std::fs::read(path).map_err(|_| "The file is not on this computer any more. Open it again.".to_string()).and_then(sheet::Sheets::load);
    let all = match all { Ok(p) => p.turned(turn), Err(e) => { let _ = out.send(News::Failed(e)); ctx.request_repaint(); return } };
    let sizes: Vec<Vec2> = all.sizes().into_iter().map(|(w, h)| vec2(w, h)).collect();
    // A picture has no words.
    if all.pdf().is_some() { lock(desk).words = (0..sizes.len()).collect() }
    let pages = sizes.len();
    let _ = out.send(News::Open { sizes, chapters: all.pdf().map(pdf::chapters).unwrap_or_default() });
    ctx.request_repaint();
    // Two or three hands, never the whole computer.
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get() / 3).clamp(1, 3).min(if all.pdf().is_some() { pages } else { 3 });
    std::thread::scope(|s| {
        for _ in 1..hands { s.spawn(|| work(&all, desk, out, ctx)); }
        work(&all, desk, out, ctx);
    });
}

enum Todo { Draw(Shot), Read(usize) }

fn work(all: &sheet::Sheets, desk: &Shared, out: &Sender<News>, ctx: &Context) {
    let eyes = all.pdf().map(Eyes::new);
    let mut artist = all.artist();
    let sizes = all.sizes();
    let mut photos: HashMap<usize, Vec<Area>> = HashMap::new();
    loop {
        let todo = {
            let mut d = lock(desk);
            loop {
                if d.stop { return }
                if let Some(s) = d.want.iter().find(|s| !d.busy.contains(s)).copied() { d.busy.insert(s); break Todo::Draw(s) }
                if let Some(n) = d.words.range(d.near..).next().or(d.words.iter().next_back()).copied() { d.words.remove(&n); break Todo::Read(n) }
                d = desk.1.wait(d).unwrap_or_else(|e| e.into_inner());
            }
        };
        let news = match todo {
            Todo::Draw(s) => {
                let areas = match &eyes { Some(e) if s.dark => photos.entry(s.page).or_insert_with(|| e.words(s.page).pictures).as_slice(), _ => &[] };
                let strips = draw(&mut artist, &s, vec2(sizes[s.page].0, sizes[s.page].1), areas);
                let mut d = lock(desk);
                d.busy.remove(&s);
                d.want.retain(|w| *w != s);
                d.sent.insert(s);
                News::Drawn(s, strips)
            }
            Todo::Read(n) => { let t = eyes.as_ref().map(|e| e.page(n)).unwrap_or_default(); let p = Plain::new(&t.text); News::Words(n, Arc::new((t, p))) }
        };
        if out.send(news).is_err() { return }
        ctx.request_repaint();
    }
}

/// Without strips when it cannot be drawn.
fn draw(artist: &mut Artist, s: &Shot, size: Vec2, photos: &[Area]) -> Vec<Strip> {
    let [x0, y0, x1, y1] = s.area(size);
    let Some(Pixels { wide, mut rgba, .. }) = artist.draw(s.page, s.wide, [x0, y0, x1.max(x0 + 1), y1.max(y0 + 1)]) else { return vec![] };
    if s.dark {
        let k = s.wide as f64 / size.x as f64;
        let there: Vec<[usize; 4]> = photos.iter().map(|a| { let on = |v: f32, from: u32| ((v as f64 * k).round() - from as f64).max(0.0) as usize; [on(a[0], x0), on(a[1], y0), on(a[2], x0), on(a[3], y0)] }).collect();
        pdf::night(&mut rgba, wide, &there);
    }
    rgba.chunks(wide * 4 * STRIP).enumerate().map(|(n, b)| Strip { top: y0 + (n * STRIP) as u32, image: ColorImage::from_rgba_premultiplied([wide, b.len() / 4 / wide], b) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait<T>(e: &Engine, mut f: impl FnMut(News) -> Option<T>) -> T {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) {
            for n in e.news() { if let Some(v) = f(n) { return v } }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("nothing came");
    }
    fn file(name: &str, bytes: &[u8]) -> PathBuf {
        let p = std::env::temp_dir().join(format!("reader-{}-{name}", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn pages_come_as_strips_of_the_right_size() {
        let at = file("a.pdf", &c4_area_docs::sample::pdf(&[&["Example", "One"], &["Two"]]));
        let mut e = Engine::open(&Context::default(), at.clone(), 0);
        let sizes = wait(&e, |n| match n { News::Open { sizes, chapters } => { assert_eq!(chapters.len(), 2); Some(sizes) } News::Failed(w) => panic!("{w}"), _ => None });
        assert_eq!(sizes, [vec2(612.0, 792.0); 2]);
        let shot = Shot { page: 1, wide: 600, dark: false, cell: None };
        e.want(vec![shot], 0);
        let strips = wait(&e, |n| match n { News::Drawn(s, strips) if s == shot => Some(strips), _ => None });
        assert_eq!(shot.high(sizes[1]), 776);
        assert_eq!(strips.iter().map(|s| (s.top, s.image.resolution())).collect::<Vec<_>>(), [(0, [600, 256]), (256, [600, 256]), (512, [600, 256]), (768, [600, 8])]);
        assert!(strips[0].image.pixels().iter().any(|p| p.r() < 60) && strips[3].image.pixels().iter().all(|p| p.r() == 255), "ink at the top, paper at the end");
        // One square of a big page, dark.
        let near = Shot { page: 0, wide: 3000, dark: true, cell: Some((2, 3)) };
        assert_eq!(near.area(sizes[0]), [2048, 3072, 3000, 3882]);
        e.want(vec![near], 0);
        let strips = wait(&e, |n| match n { News::Drawn(s, strips) if s == near => Some(strips), _ => None });
        assert_eq!((strips[0].top, strips[0].image.resolution(), strips.len()), (3072, [952, 256], 4));
        assert_eq!(strips[0].image.pixels()[0].r(), 27);
        std::fs::remove_file(at).unwrap();
    }

    #[test]
    fn what_cannot_be_read_says_so() {
        for (name, bytes, says) in [("b.pdf", &b"no pdf"[..], "neither a PDF nor a picture"), ("c.pdf", b"", "damaged")] {
            let at = file(name, bytes);
            let e = Engine::open(&Context::default(), at.clone(), 0);
            assert!(wait(&e, |n| match n { News::Failed(w) => Some(w), _ => None }).contains(says));
            std::fs::remove_file(at).unwrap();
        }
        let e = Engine::open(&Context::default(), PathBuf::from("/no/such/file.pdf"), 0);
        assert!(wait(&e, |n| match n { News::Failed(w) => Some(w), _ => None }).contains("not on this computer"));
    }
}
