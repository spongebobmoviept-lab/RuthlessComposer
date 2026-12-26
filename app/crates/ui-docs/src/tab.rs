//! The Documentation tab of a device: its guides in a row, and the one that is open under them. The same list, the same
//! reader and the same notes as on the page Guides.
use crate::cover::{self, Known};
use crate::data::{Guide, Kind, Opened, icon_of};
use crate::notes::Notes;
use crate::sheet::Sheet;
use crate::support::{self, Watch};
use area::{Cx, json};
use egui::{CornerRadius, Response, Sense, Stroke, StrokeKind, Ui, vec2};
use kit::theme::{body_medium, colors};
use kit::{Icon, controls, menu, sizes, states};
use std::collections::HashMap;

/// Keep one in the page that shows devices.
#[derive(Default)]
pub struct DeviceGuides {
    item: i64,
    sheet: Sheet,
    notes: Notes,
    watch: Watch,
    /// What was open for each device, by its name; `note` is the note.
    picks: HashMap<i64, String>,
    /// The guide that came last: the row knows that it is on this computer now.
    came: String,
}

impl DeviceGuides {
    /// Everything there is to read about a project item.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, item: i64) {
        if self.item != item { self.item = item; self.sheet.close(); self.notes.leave(cx) }
        let kind = Kind { item: Some(item), ..Default::default() };
        let Known { shelf, busy, error } = cover::known(cx, &kind);
        let Some(s) = shelf else {
            match error { Some(e) => { if states::error(ui, "The guides could not be looked up", &e) { cx.ops.refresh("docs") } } None => states::loading(ui, "Looking for the guides of this device...") }
            return;
        };
        let inside = self.watch.look(ui, cx).is_some_and(|w| w.signed_in);
        let there = if inside { support::of_device(cx, kind.args()).value } else { None };
        let there: Vec<&Guide> = there.iter().flat_map(|h| &h.guides).map(|h| &h.guide).collect();
        let all = || s.guides.iter().chain(&s.more).chain(there.iter().copied());
        // What is here opens at once; what must be fetched waits for a click.
        let first = s.guides.iter().find(|g| g.saved).map(|g| g.id.clone()).unwrap_or_default();
        let mut pick = self.picks.get(&item).cloned().unwrap_or(first);
        let before = pick.clone();
        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 8, bottom: 8 }).show(ui, |ui| ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for g in &s.guides { if chip(ui, icon_of(&g.kind), name(g, &s.guides), pick == g.id, g.saved).on_hover_text(g.says()).clicked() { pick = g.id.clone() } }
            if let Some(g) = s.more.iter().find(|g| g.id == pick) { chip(ui, icon_of(&g.kind), &g.kind, true, g.saved); }
            if let Some(g) = there.iter().find(|g| g.id == pick) { chip(ui, icon_of(&g.kind), &g.title, true, g.saved); }
            if !there.is_empty() {
                menu::button(ui, Icon::Cloud, "From the support page", |ui| for g in &there { if menu::item(ui, icon_of(&g.kind), &g.title, "").on_hover_text(&g.kind).clicked() { pick = g.id.clone() } });
            }
            if chip(ui, Icon::Edit, if s.note { "My notes" } else { "Add a note" }, pick == "note", s.note).clicked() { pick = "note".into() }
            menu::button(ui, Icon::More, "", |ui| {
                for g in &s.more { if menu::item(ui, icon_of(&g.kind), &g.kind, "").on_hover_text(&g.title).clicked() { pick = g.id.clone() } }
                if !s.more.is_empty() { menu::separator(ui) }
                if menu::item(ui, crate::data::book(), "Open this device in Guides", "").clicked() { cx.publish(area::Msg::OpenItem { area: "docs", id: item }) }
            });
            if busy { states::busy(ui) }
        }));
        ui.painter().hline(ui.available_rect_before_wrap().x_range(), ui.cursor().min.y, Stroke::new(1.0, colors().line));
        if pick != before { self.notes.leave(cx); self.picks.insert(item, pick.clone()); }
        if pick == "note" { controls::padded(ui, |ui| self.notes.show(ui, cx, &json!({ "id": item }), 12)); return }
        match all().find(|g| g.id == pick) {
            Some(g) => {
                if self.sheet.id() != g.id && pick != before || !self.sheet.is_open() { self.sheet.open(g.into()) }
                // A link in it led to another guide: the way back stands above that one.
                if self.sheet.id() != g.id {
                    let mut back = false;
                    controls::toolbar(ui, |ui| back = controls::button(ui, Icon::Left, &format!("Back to {}", name(g, &s.guides))).clicked());
                    if back { self.sheet.open(g.into()) }
                }
                if let Some(w) = self.sheet.show(ui, cx, false) { self.sheet.open(w) }
                if !g.saved && self.came != g.id && cx.ops.read::<Opened>("docs", "open", json!({ "id": g.id })).value.is_some() { self.came = g.id.clone(); cx.ops.refresh("docs/for_item") }
            }
            None if s.guides.is_empty() => {
                let (title, text) = (if busy { "Asking the maker's site..." } else { "No guide for this device" }, "Its driver has no manual, and no guide was found that is surely for this model.");
                match cover::words_for(&s).filter(|_| !busy) {
                    Some(what) => if states::offer(ui, crate::data::book(), title, text, &[(Icon::Search, &format!("Search for {what}"))]).is_some() {
                        cx.publish(area::Msg::Show("docs"));
                        cx.publish(area::Msg::Other { to: "docs", what: "search", data: json!({ "text": what }) });
                    },
                    None => states::empty(ui, crate::data::book(), title, text),
                }
                if let Some(p) = &s.problem { states::note(ui, Icon::Offline, p) }
            }
            None => { controls::padded(ui, |ui| if let Some(g) = cover::guides(ui, &s, "") { self.picks.insert(item, g.id); }); }
        }
    }
}

/// The kind says enough here, unless there are two of it.
fn name<'a>(g: &'a Guide, all: &[Guide]) -> &'a str { if g.is_manual() { cover::name(g) } else if g.kind == "Guide" || all.iter().filter(|o| o.kind == g.kind).count() > 1 { &g.title } else { &g.kind } }

/// A button that can be on. Quiet while its guide is not on this computer.
fn chip(ui: &mut Ui, icon: Icon, text: &str, on: bool, here: bool) -> Response {
    let (c, z) = (colors(), sizes());
    let g = ui.painter().layout(text.to_string(), body_medium(), if on { c.strong } else { c.text }, 260.0);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 38.0, z.control.max(g.size().y + 6.0)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    let p = ui.painter();
    p.rect(r, CornerRadius::same(5), if on { c.accent_soft } else if resp.hovered() { c.hover } else { c.raised }, Stroke::new(1.0, if on { c.accent } else { c.line }), StrokeKind::Inside);
    icon.paint(p, egui::pos2(r.min.x + 16.0, r.center().y), 15.0, if here { icon.hue() } else { c.faint });
    p.galley(egui::pos2(r.min.x + 28.0, r.center().y - g.size().y / 2.0), g, c.text);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
