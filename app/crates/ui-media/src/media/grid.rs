//! Every source against every room. The first column and the head stay while the rest scrolls, and only
//! the cells on screen are drawn: a house can have 60 rooms and 200 sources.
use super::Want;
use super::data::{Matrix, Source};
use area::{Cx, json};
use egui::{Align2, CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};
use kit::controls;
use kit::theme::{body, medium, small};
use kit::{Icon, colors, sizes, states};

const FIRST: f32 = 250.0;
const COL: f32 = 92.0;
#[derive(Default)]
pub struct Grid { find: String, only: Only, /** Only this room, and what it can play. 0: all rooms. */ room: i64 }
#[derive(Clone, Copy, PartialEq, Default)]
enum Only { #[default] All, Watch, Listen }

impl Grid {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, copy: &mut bool, wants: &mut Vec<Want>) {
        let read = cx.ops.read::<Matrix>("media", "matrix", json!({}));
        let busy = read.busy;
        controls::pane_title(ui, "What each room can play", |ui| {
            if controls::button_with(ui, Icon::Copy, "Copy What Each Room Can Play", controls::Tone::Quiet, true, "").on_hover_text("Copy it, then paste it into a spreadsheet").clicked() { *copy = true }
            if busy { states::busy(ui) }
        });
        let Some(m) = read.show(ui, cx.ops, "Asking every room what it can play...") else { return };
        let copy = std::mem::take(copy);
        controls::toolbar(ui, |ui| {
            controls::search(ui, &mut self.find, "Find a source", 230.0);
            controls::segments(ui, &mut self.only, &[(Only::All, "All"), (Only::Watch, "Watch"), (Only::Listen, "Listen")]);
            let mut names: Vec<(i64, &str)> = m.rooms.iter().map(|r| (r.id, r.name.as_str())).collect();
            names.sort_by_key(|r| r.1.to_lowercase());
            names.insert(0, (0, "All rooms"));
            controls::choice(ui, "Rooms shown", &mut self.room, &names, 150.0);
            ui.add_space(8.0);
            Icon::Tv.show(ui); controls::hint(ui, "watch");
            Icon::Music.show(ui); controls::hint(ui, "listen");
        });
        if m.sources.is_empty() { if states::offer(ui, Icon::Grid, "No room can play anything yet.", "Connect a source to a room, then it appears here.", &[(Icon::AreaConnections, "Open Connections")]).is_some() { wants.push(Want::Show("connections")) } return }
        let want = self.find.trim().to_lowercase();
        // A room that is gone is not looked for.
        if !m.rooms.iter().any(|r| r.id == self.room) { self.room = 0 }
        let (m, one) = if self.room == 0 { (m, String::new()) } else { (std::sync::Arc::new(m.only(self.room)), self.room.to_string()) };
        let rows: Vec<&Source> = m.sources.iter().filter(|s| (want.is_empty() || format!("{} {} {}", s.item.name, s.item.at(), s.item.kind.as_deref().unwrap_or("")).to_lowercase().contains(&want)) && (one.is_empty() || s.rooms.get(&one).is_some_and(|c| c.watch || c.listen)) && match self.only { Only::All => true, Only::Watch => s.rooms.values().any(|c| c.watch), Only::Listen => s.rooms.values().any(|c| c.listen) }).collect();
        // What is copied is what is shown: with a search or a filter on, only those sources.
        if copy { let n = rows.len(); wants.push(Want::Copy { text: text(&m, &rows), said: format!("Copied {n} {}{} and {} {}. Paste it into a spreadsheet.", if n == 1 { "source" } else { "sources" }, if n < m.sources.len() { format!(" of {} (the ones shown)", m.sources.len()) } else { String::new() }, m.rooms.len(), if m.rooms.len() == 1 { "room" } else { "rooms" }) }) }
        if rows.is_empty() { return states::empty(ui, Icon::Search, "Nothing matches", if one.is_empty() { "Change the search or the filter." } else { "This room cannot play anything like that. Change the search, the filter or the room." }) }
        let (c, z) = (colors(), sizes());
        let (row, head) = (z.row + 6.0, z.row + 14.0);
        let area = ui.available_rect_before_wrap();
        // The bars stay in sight: with a dozen rooms the last ones stand beyond the right edge.
        let bars = &mut ui.spacing_mut().scroll;
        (bars.floating_width, bars.dormant_handle_opacity, bars.dormant_background_opacity) = (8.0, 0.75, 0.35);
        egui::ScrollArea::both().auto_shrink([false, false]).show_viewport(ui, |ui, view| {
            let size = vec2(FIRST + COL * m.rooms.len() as f32 + 8.0, head + row * rows.len() as f32 + 8.0);
            let (all, _) = ui.allocate_exact_size(size, Sense::hover());
            let p = ui.painter_at(area);
            let (y0, y1) = (((view.min.y / row) as usize).min(rows.len()), ((view.max.y / row) as usize + 1).min(rows.len()));
            let (x0, x1) = (((view.min.x / COL) as usize).min(m.rooms.len()), ((view.max.x / COL) as usize + 1).min(m.rooms.len()));
            // Cells first, then what stays on top of them.
            for (i, s) in rows.iter().enumerate().take(y1).skip(y0) {
                let y = all.top() + head + row * i as f32;
                if i % 2 == 1 { p.rect_filled(Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), row)), CornerRadius::ZERO, c.row_alt); }
                for (j, r) in m.rooms.iter().enumerate().take(x1).skip(x0) {
                    let at = Rect::from_min_size(pos2(all.left() + FIRST + COL * j as f32, y), vec2(COL, row));
                    let Some(can) = s.rooms.get(&r.id.to_string()) else { continue };
                    let show = |on: bool, i: Icon, dx: f32| if on { i.paint(&p, at.center() + vec2(dx, 0.0), z.icon, i.hue()) };
                    show(can.watch && self.only != Only::Listen, Icon::Tv, if can.listen && self.only == Only::All { -11.0 } else { 0.0 });
                    show(can.listen && self.only != Only::Watch, Icon::Music, if can.watch && self.only == Only::All { 11.0 } else { 0.0 });
                    let seen = at.intersect(Rect::from_min_max(pos2(area.left() + FIRST, area.top() + head), area.max));
                    if seen.is_positive() {
                        let resp = ui.interact(seen, ui.scope_id().with((s.item.id, r.id)), Sense::click());
                        let words = match (can.watch, can.listen) { (true, true) => "watch and listen to", (true, _) => "watch", _ => "listen to" };
                        let say = format!("{} can {words} {}", r.name, s.item.name);
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &say));
                        if resp.hovered() { p.rect_stroke(at.shrink(3.0), CornerRadius::same(4), Stroke::new(1.0, c.line_strong), egui::StrokeKind::Inside); }
                        if resp.clicked() { wants.push(Want::Open(r.id)) }
                        resp.on_hover_text(say);
                    }
                }
            }
            for (i, s) in rows.iter().enumerate().take(y1).skip(y0) {
                let r = Rect::from_min_size(pos2(area.left(), all.top() + head + row * i as f32), vec2(FIRST, row));
                p.rect_filled(r, CornerRadius::ZERO, c.pane);
                let seen = r.intersect(Rect::from_min_max(pos2(area.left(), area.top() + head), area.max));
                if seen.is_positive() {
                    let resp = ui.interact(seen, ui.scope_id().with(("source", s.item.id)), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::RowHeader, true, &s.item.name));
                    if resp.hovered() { p.rect_filled(r, CornerRadius::ZERO, c.row_hover); }
                    if resp.clicked() { wants.push(Want::Open(s.item.id)) }
                }
                s.item.icon().paint(&p, pos2(r.left() + 18.0, r.center().y), z.icon, s.item.icon().hue());
                let g = p.layout_job(crate::clip(&s.item.name, body(), c.text, 140.0));
                let w = g.size().x;
                p.galley(pos2(r.left() + 34.0, r.center().y - g.size().y / 2.0), g, c.text);
                let d = p.layout_job(crate::clip(s.item.at(), small(), c.muted, FIRST - 52.0 - w));
                p.galley(pos2(r.left() + 42.0 + w, r.center().y - d.size().y / 2.0), d, c.muted);
            }
            let top = Rect::from_min_size(area.min, vec2(area.width(), head));
            p.rect_filled(top, CornerRadius::ZERO, c.raised);
            for (j, r) in m.rooms.iter().enumerate().take(x1).skip(x0) {
                let at = Rect::from_min_size(pos2(all.left() + FIRST + COL * j as f32, area.top()), vec2(COL, head));
                let seen = at.intersect(Rect::from_min_max(pos2(area.left() + FIRST, area.top()), area.max));
                if !seen.is_positive() { continue }
                let resp = ui.interact(seen, ui.scope_id().with(("room", r.id)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColumnHeader, true, &r.name));
                if resp.hovered() { p.rect_filled(at, CornerRadius::ZERO, c.hover); }
                let g = p.layout_job(crate::clip(&r.name, egui::FontId::new(z.small, medium()), c.text, COL - 8.0));
                p.galley(at.center() - g.size() / 2.0, g, c.text);
                if resp.clicked() { wants.push(Want::Open(r.id)) }
                resp.on_hover_text(format!("{}: {} to watch, {} to listen to", r.name, r.watch, r.listen));
            }
            let corner = Rect::from_min_size(area.min, vec2(FIRST, head));
            p.rect_filled(corner, CornerRadius::ZERO, c.raised);
            p.text(corner.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, format!("{} sources", rows.len()), small(), c.muted);
            p.hline(top.x_range(), top.bottom(), Stroke::new(1.0, c.line));
            p.vline(corner.right(), area.y_range(), Stroke::new(1.0, c.line));
        });
    }
}

/// Tab-separated, the way spreadsheets take a paste.
fn text(m: &Matrix, rows: &[&Source]) -> String {
    let mut out = String::from("Source\tRoom");
    for r in &m.rooms { out.push('\t'); out.push_str(&r.name) }
    for s in rows {
        out.push_str(&format!("\n{}\t{}", s.item.name, s.item.at()));
        for r in &m.rooms { let c = s.rooms.get(&r.id.to_string()).copied().unwrap_or_default(); out.push('\t'); out.push_str(match (c.watch, c.listen) { (true, true) => "watch, listen", (true, _) => "watch", (_, true) => "listen", _ => "" }) }
    }
    out
}
