//! Letters our own fonts do not have (Japanese, Chinese, Korean, Arabic, Hebrew, Thai, ...): the system is asked for a font
//! that has them, the way its own programs do it (Hiragino, PingFang and Apple SD Gothic on a Mac; Yu Gothic, YaHei and
//! Malgun on Windows; what fontconfig knows on Linux). Nothing of that is in the package, and nothing is looked for before
//! the first such letter is on the screen: finding all fonts takes the system a moment, and most people never need them.
use egui::epaint::text::{FallbackRequest, FontInsert, FontProvider};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

type Make = fn() -> Box<dyn FontProvider>;
struct Letters { make: Make, system: OnceLock<Box<dyn FontProvider>>, broken: AtomicBool }

/// Once for a window, with its other fonts.
pub(crate) fn install(ctx: &egui::Context) { with(ctx, || Box::new(egui_system_font_provider::SystemFontProvider::new())) }
fn with(ctx: &egui::Context, make: Make) { ctx.add_font_provider(Arc::new(Letters { make, system: OnceLock::new(), broken: AtomicBool::new(false) })) }

impl FontProvider for Letters {
    /// Asked once for each letter that no font has; what it answers is kept. A box stays a box where the system has no font
    /// either, and also where its fonts are so broken that reading them fails: that must never end the program.
    fn font_for(&self, r: &FallbackRequest<'_>) -> Option<FontInsert> {
        // Icons have places without a letter of their own; no other font knows what we mean by them.
        if self.broken.load(Relaxed) || r.cluster.chars().next().is_none_or(|c| matches!(c, '\u{e000}'..='\u{f8ff}')) { return None }
        catch_unwind(AssertUnwindSafe(|| self.system.get_or_init(self.make).font_for(r))).unwrap_or_else(|_| { self.broken.store(true, Relaxed); None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{FontData, FontId};
    use std::sync::atomic::AtomicUsize;

    /// Whether each of these can be shown, after a frame that drew them all in every font of the program.
    fn shown(ctx: &egui::Context, text: &str) -> Vec<bool> {
        let fonts = [FontId::proportional(13.0), FontId::new(13.0, crate::theme::medium()), FontId::new(13.0, crate::theme::semibold()), FontId::monospace(13.0)];
        let mut all = vec![];
        let mut out = ctx.run_ui(Default::default(), |ui| {
            for f in &fonts { ui.label(egui::RichText::new(text).font(f.clone())); }
            all = text.chars().map(|c| fonts.iter().all(|f| ui.fonts_mut(|x| x.has_glyph(f, c)))).collect();
        });
        out.textures_delta.clear();
        all
    }
    fn window(make: Make) -> egui::Context { let ctx = egui::Context::default(); crate::theme::own_fonts(&ctx); with(&ctx, make); ctx }

    static STARTED: AtomicUsize = AtomicUsize::new(0);
    #[test]
    fn the_system_is_asked_only_for_a_letter_we_do_not_have() {
        struct Nothing;
        impl FontProvider for Nothing { fn font_for(&self, _: &FallbackRequest<'_>) -> Option<FontInsert> { None } }
        let ctx = window(|| { STARTED.fetch_add(1, Relaxed); Box::new(Nothing) });
        // What the program itself writes, the languages of Europe, and an icon.
        let ours = format!("Kitchen \u{e4}\u{f6}\u{fc}\u{df}\u{e9}\u{f1}\u{15f}\u{142} \u{416}\u{44f} \u{3a9}\u{3b1} 21\u{b0} \u{2026} \u{2192} {}", egui_phosphor::regular::HOUSE);
        assert!(shown(&ctx, &ours).iter().all(|s| *s), "{:?}", ours.chars().zip(shown(&ctx, &ours)).filter(|x| !x.1).collect::<Vec<_>>());
        assert_eq!(STARTED.load(Relaxed), 0, "nothing was looked for");
        assert_eq!(shown(&ctx, "\u{65e5}\u{672c}"), [false, false]);
        shown(&ctx, "\u{d55c} \u{e001}");
        assert_eq!(STARTED.load(Relaxed), 1, "once is enough");
    }
    #[test]
    fn a_broken_font_is_a_box_and_not_the_end() {
        struct Rubbish;
        impl FontProvider for Rubbish { fn font_for(&self, _: &FallbackRequest<'_>) -> Option<FontInsert> { Some(FontInsert::new("rubbish", FontData::from_static(b"not a font"), vec![])) } }
        struct Falls;
        impl FontProvider for Falls { fn font_for(&self, _: &FallbackRequest<'_>) -> Option<FontInsert> { panic!("a font that cannot be read (this test means it)") } }
        for make in [(|| Box::new(Rubbish) as Box<dyn FontProvider>) as Make, || Box::new(Falls), || panic!("no fonts at all (this test means it)")] {
            let ctx = window(make);
            for _ in 0..2 { assert_eq!(shown(&ctx, "a\u{65e5}b"), [true, false, true]) }
            assert_eq!(shown(&ctx, "\u{672c}z"), [false, true]);
        }
    }
    /// With the fonts of this computer. A Mac has them all; elsewhere it depends on what is installed, and only must not fail.
    #[test]
    fn the_letters_of_the_world() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let text = "\u{65e5}\u{672c}\u{8a9e} \u{3072}\u{30ab} \u{8fd9}\u{8fd8} \u{6e2c}\u{500b} \u{d55c}\u{ae00} \u{639}\u{631}\u{628} \u{5e2}\u{5d1} \u{e44}\u{e17} \u{939}\u{93f} \u{ff1a}\u{3002}";
        let start = std::time::Instant::now();
        let boxes: String = text.chars().zip(shown(&ctx, text)).filter(|x| !x.1).map(|x| x.0).collect();
        println!("boxes here: {boxes:?}, {:?} for all of them", start.elapsed());
        if cfg!(target_os = "macos") { assert_eq!(boxes, "") }
    }
}
