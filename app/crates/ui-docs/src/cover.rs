//! Everything about one device: its guides, why each of them is there, and the person's own notes.
use crate::data::{Guide, Kind, Shelf, icon_of};
use crate::notes::Notes;
use crate::rows::{Row, row};
use crate::support::{self, Watch};
use area::{Cx, json};
use egui::{FontId, Margin, RichText, Ui, vec2};
use kit::theme::{colors, semibold, small};
use kit::{Icon, controls, sizes, states};
use std::sync::Arc;

/// What was clicked.
pub enum Out { Open(Guide), Search(String), Item(i64) }

/// What is known about a device. First what this computer knows, then with what the maker's site has beside its list.
pub struct Known { pub shelf: Option<Arc<Shelf>>, pub busy: bool, pub error: Option<String> }
/// Ask for the guides of a device. The site is only asked for a device somebody opened.
pub fn known(cx: &Cx, kind: &Kind) -> Known {
    let ask = |look: bool, quick: bool| { let mut a = kind.args(); a["look"] = json!(look); if quick { a["quick"] = json!(true) } cx.ops.read::<Shelf>("docs", kind.op(), a) };
    // The installation guide first: the site says yes at once, and takes many seconds for every no of the rest.
    let quick = ask(true, true);
    if quick.busy && quick.value.is_none() { let now = ask(false, false); return Known { shelf: now.value, busy: true, error: None } }
    let all = ask(true, false);
    if all.value.is_some() { return Known { shelf: all.value, busy: all.busy, error: None } }
    let first = if quick.value.is_some() { quick } else { ask(false, false) };
    let error = if first.busy || all.busy { None } else { all.error.or(first.error).map(|e| e.message) };
    Known { shelf: first.value, busy: all.busy, error }
}

/// The guides as rows. `on`: the one that is open.
pub fn guides(ui: &mut Ui, s: &Shelf, on: &str) -> Option<Guide> { ui.scope(|ui| list(ui, s, on)).inner }
fn list(ui: &mut Ui, s: &Shelf, on: &str) -> Option<Guide> {
    let mut out = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    let one = |ui: &mut Ui, g: &Guide| row(ui, &Row { icon: icon_of(&g.kind), away: !g.saved, title: name(g), right: if g.saved && !g.is_manual() { "on this computer" } else { "" }, line: &g.says(), on: g.id == on, ..Default::default() }).clicked();
    for g in &s.guides { if one(ui, g) { out = Some(g.clone()) } }
    if !s.more.is_empty() {
        egui::CollapsingHeader::new(RichText::new(format!("Declarations, brochures and the like ({})", s.more.len())).font(small()).color(colors().muted)).id_salt(("more", &s.device.file, &s.device.model)).default_open(s.more.iter().any(|g| g.id == on)).show(ui, |ui| for g in &s.more { if one(ui, g) { out = Some(g.clone()) } });
    }
    out
}
/// The manual of a driver has one name everywhere.
pub fn name(g: &Guide) -> &str { if g.is_manual() { "Driver manual" } else { &g.title } }
/// What to search for when a device has no guide: its model, else its name.
pub fn words_for(s: &Shelf) -> Option<String> { [&s.device.model, &s.device.name].into_iter().find(|t| t.len() > 2).cloned() }

/// The page of a device.
pub fn show(ui: &mut Ui, cx: &mut Cx, kind: &Kind, notes: &mut Notes, watch: &mut Watch) -> Option<Out> {
    let (c, z) = (colors(), sizes());
    let k = known(cx, kind);
    let Some(s) = &k.shelf else {
        match k.error { Some(e) => { if states::error(ui, "This could not be looked up", &e) { cx.ops.refresh("docs") } } None => states::loading(ui, "Looking for the guides of this device...") }
        return None;
    };
    let mut out = None;
    kit::scroll(ui, &format!("cover {}", kind.key()), |ui| egui::Frame::new().inner_margin(Margin::symmetric(20, 16)).show(ui, |ui| {
        ui.set_max_width(ui.available_width().min(760.0));
        ui.horizontal(|ui| {
            let icon = s.icon();
            let (b, _) = ui.allocate_exact_size(vec2(46.0, 46.0), egui::Sense::hover());
            ui.painter().rect_filled(b, egui::CornerRadius::same(10), icon.hue().gamma_multiply(0.15));
            icon.paint(ui.painter(), b.center(), 25.0, icon.hue());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(egui::Label::new(RichText::new(s.name()).font(FontId::new(z.title + 1.0, semibold())).color(c.strong)).wrap());
                let d = &s.device;
                let about: Vec<&str> = [&d.maker, &d.model, &d.file].into_iter().map(|t| t.as_str()).filter(|t| !t.is_empty()).collect();
                ui.add(egui::Label::new(RichText::new(about.join("   ")).font(small()).color(c.muted)).selectable(true));
            });
        });
        if !s.items.is_empty() {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                controls::hint(ui, if s.items.len() == 1 { "In this project:" } else { "In this project, one of:" });
                for i in s.items.iter().take(8) { let t = if i.room.is_empty() { i.name.clone() } else { format!("{} ({})", i.name, i.room) }; if controls::link(ui, &t).on_hover_text("Show it in System Design").clicked() { out = Some(Out::Item(i.id)) } }
                if s.items.len() > 8 { controls::hint(ui, &format!("and {} more", s.items.len() - 8)); }
            });
        }
        controls::heading(ui, "Guides");
        if let Some(g) = guides(ui, s, "") { out = Some(Out::Open(g)) }
        if s.guides.is_empty() && !k.busy {
            controls::hint(ui, "No guide was found that is surely for this model.");
            if let Some(what) = words_for(s) && controls::button(ui, Icon::Search, &format!("Search for {what}")).clicked() { out = Some(Out::Search(what)) }
        }
        if k.busy { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking the maker's site for more..."); }); }
        if let Some(p) = &s.problem { states::note(ui, Icon::Offline, p) }
        if let Some(g) = support::part(ui, cx, watch, kind.args()) { out = Some(Out::Open(g)) }
        controls::heading(ui, "My notes");
        notes.show(ui, cx, &kind.args(), 6);
    }));
    out
}
