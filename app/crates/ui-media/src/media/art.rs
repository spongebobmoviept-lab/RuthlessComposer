//! The art of an album or a movie and the logo of a channel or station: from a file, from the clipboard, or none.
//!
//! The controller takes only a JPEG and keeps it at 600 by 600 at most, so whatever comes in is made into that here,
//! beside the window. An album and a movie give their picture back; a channel only tells that it has one.
use area::{Cx, Value, json};
use base64::Engine;
use egui::{Color32, ColorImage, CornerRadius, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use kit::controls::{self, Tone};
use kit::{Icon, colors, states};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// What a form does with the picture.
#[derive(Clone, Default)]
pub enum Art { /** It stays as it is. */ #[default] Same, Off, New(New) }
#[derive(Clone)]
pub struct New { /** The JPEG as base64, as the controller takes it. */ pub data: String, look: Option<TextureHandle> }

/// The biggest picture the controller keeps.
const SIDE: u32 = 600;
const NOT_READ: &str = "This picture cannot be read. Use a JPEG, PNG or GIF file.";

type Made = Result<(String, ColorImage), String>;
#[derive(Default)]
pub struct Pictures {
    /// The ones the controller has, by its name for them. Nothing: it cannot be shown.
    of: HashMap<String, Option<TextureHandle>>,
    files: Option<kit::Files<()>>,
    making: Option<Receiver<Made>>,
    error: String,
}

impl Pictures {
    /// A file is being chosen, or a picture is on its way.
    pub fn busy(&self) -> bool { self.files.is_some() || self.making.is_some() }
    /// The controller took this one and calls it so.
    pub fn know(&mut self, name: &str, p: &New) { if p.look.is_some() { self.of.insert(name.into(), p.look.clone()); } }

    fn make(&mut self, ctx: &egui::Context, from: impl FnOnce() -> Result<image::DynamicImage, String> + Send + 'static) {
        let (tell, wait) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || { let _ = tell.send(from().and_then(ready)); ctx.request_repaint() });
        (self.making, self.error) = (Some(wait), String::new());
    }

    /// The picture and its buttons, by Composer's names.
    pub fn row(&mut self, ui: &mut Ui, cx: &mut Cx, art: &mut Art, before: Option<&Value>, kind: &str) {
        if let Some(w) = &self.making {
            match w.try_recv() {
                Ok(Ok((data, look))) => { self.making = None; *art = Art::New(New { data, look: Some(ui.ctx().load_texture("new art", look, egui::TextureOptions::LINEAR)) }) }
                Ok(Err(e)) => { self.making = None; self.error = e }
                Err(TryRecvError::Disconnected) => { self.making = None; self.error = NOT_READ.into() }
                Err(TryRecvError::Empty) => {}
            }
        }
        let name = before.and_then(|e| e["art"].as_str()).unwrap_or("");
        let gives = matches!(kind, "album" | "movie");
        if matches!(art, Art::Same) && !name.is_empty() && gives && !self.of.contains_key(name) && let Some(id) = before.and_then(|e| e["id"].as_i64()) {
            let read = cx.ops.read::<Value>("media", "media_art", json!({ "id": id, "kind": kind, "art": name }));
            if let Some(v) = read.value {
                let look = v["picture"].as_str().and_then(|t| base64::engine::general_purpose::STANDARD.decode(t).ok()).and_then(|b| image::load_from_memory(&b).ok()).map(|i| ui.ctx().load_texture("art", color(&i), egui::TextureOptions::LINEAR));
                self.of.insert(name.into(), look);
            } else if read.error.is_some() { self.of.insert(name.into(), None); }
        }
        let (look, has) = match art { Art::New(p) => (p.look.clone(), true), Art::Off => (None, false), Art::Same => (self.of.get(name).cloned().flatten(), !name.is_empty()) };
        ui.horizontal(|ui| {
            let (c, side) = (colors(), 96.0);
            let (r, resp) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, if has { "Picture" } else { "No picture" }));
            ui.painter().rect(r, CornerRadius::same(4), c.pane, Stroke::new(1.0, c.line), StrokeKind::Inside);
            match &look {
                Some(t) => { let s = t.resolution_vec2(); ui.painter().image(t.id(), Rect::from_center_size(r.center(), s * ((side - 4.0) / s.x.max(s.y))), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                None => Icon::Image.paint(ui.painter(), r.center(), 28.0, if has { c.accent } else { c.faint }),
            }
            ui.vertical(|ui| {
                if controls::button_with(ui, Icon::Open, "Find Art File...", Tone::Normal, !self.busy(), "One moment").clicked() { self.files = Some(kit::Files::open("Find Art File", "Use", ()).kind("Pictures", &["jpg", "jpeg", "png", "gif"])) }
                if controls::button_with(ui, Icon::Paste, "Paste From Clipboard", Tone::Normal, !self.busy(), "One moment").clicked() { self.make(ui.ctx(), pasted) }
                if controls::button_with(ui, Icon::Remove, "Remove Art", Tone::Normal, has && !self.busy(), "There is no picture").clicked() { *art = if name.is_empty() { Art::Same } else { Art::Off }; self.error.clear() }
            });
            if self.making.is_some() { states::busy(ui) }
        });
        if has && look.is_none() && !self.busy() { controls::hint(ui, if gives { "It has a picture, but it cannot be shown here." } else { "It has a logo. The controller does not give a logo back, so it cannot be shown here." }); }
        if !self.error.is_empty() { states::note(ui, Icon::Warning, &self.error) }
        // A picture dropped on the window is meant for the form that is open.
        if let Some(p) = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) { self.make(ui.ctx(), move || read(p)) }
        if let Some((_, paths)) = kit::Files::show(&mut self.files, ui.ctx()) && let Some(p) = paths.first().cloned() { self.make(ui.ctx(), move || read(p)) }
    }
}

fn read(path: PathBuf) -> Result<image::DynamicImage, String> {
    let size = std::fs::metadata(&path).map_err(|e| format!("The file could not be read ({e})."))?.len();
    if size > 40_000_000 { return Err("This file is too big for a picture. Use one under 40 MB.".into()) }
    let bytes = std::fs::read(&path).map_err(|e| format!("The file could not be read ({e})."))?;
    image::load_from_memory(&bytes).map_err(|_| NOT_READ.into())
}
fn pasted() -> Result<image::DynamicImage, String> {
    const NONE: &str = "There is no picture on the clipboard. Copy one first, or use Find Art File.";
    let got = arboard::Clipboard::new().and_then(|mut c| c.get_image()).map_err(|_| NONE.to_string())?;
    image::RgbaImage::from_raw(got.width as u32, got.height as u32, got.bytes.into_owned()).map(Into::into).ok_or_else(|| NONE.into())
}
fn color(i: &image::DynamicImage) -> ColorImage { ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i.to_rgba8()) }

/// A JPEG of 600 by 600 at most, as base64, and the same to look at. A logo with a clear ground gets the one it can be
/// read on: a JPEG has no clear parts.
fn ready(i: image::DynamicImage) -> Made {
    let i = if i.width() > SIDE || i.height() > SIDE { i.resize(SIDE, SIDE, image::imageops::FilterType::Triangle) } else { i };
    let i = i.to_rgba8();
    let (light, seen) = i.pixels().filter(|p| p.0[3] > 0).fold((0.0f64, 0.0f64), |(l, n), p| { let a = p.0[3] as f64; (l + (0.3 * p.0[0] as f64 + 0.59 * p.0[1] as f64 + 0.11 * p.0[2] as f64) * a, n + a) });
    let ground = if seen > 0.0 && light / seen > 170.0 { 32.0 } else { 255.0 };
    let flat = image::RgbImage::from_fn(i.width(), i.height(), |x, y| { let p = i.get_pixel(x, y).0; let a = p[3] as f32 / 255.0; image::Rgb([0, 1, 2].map(|k| (p[k] as f32 * a + ground * (1.0 - a)).round() as u8)) });
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88).encode_image(&flat).map_err(|_| NOT_READ.to_string())?;
    let look = color(&flat.into());
    Ok((base64::engine::general_purpose::STANDARD.encode(jpeg), look))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn every_picture_becomes_a_small_jpeg() {
        let png = |w, h, p: [u8; 4]| { let mut out = std::io::Cursor::new(Vec::new()); image::RgbaImage::from_pixel(w, h, image::Rgba(p)).write_to(&mut out, image::ImageFormat::Png).unwrap(); image::load_from_memory(&out.into_inner()).unwrap() };
        let (data, look) = ready(png(1200, 300, [200, 10, 10, 255])).unwrap();
        assert_eq!(look.resolution(), [600, 150], "its shape stays");
        assert!(data.starts_with("/9j/") && data.len() < 1_500_000);
        assert_eq!(ready(png(16, 16, [0, 0, 0, 255])).unwrap().1.resolution(), [16, 16], "a small one is not blown up");
        // A white logo on nothing stands on dark, a dark one on white.
        let ground = |p| { let mut i = png(8, 8, p).to_rgba8(); i.put_pixel(0, 0, image::Rgba([0, 0, 0, 0])); ready(i.into()).unwrap().1.pixels()[0].r() };
        assert!(ground([255, 255, 255, 255]) < 90 && ground([10, 10, 10, 255]) > 160);
        assert!(read(PathBuf::from("/nowhere/x.png")).is_err());
    }
}
