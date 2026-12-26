//! The photos of the Screen Saver agent: the list of Composer with Add, Delete and a preview.
use crate::parts::keys;
use crate::work::{Batch, Part, Plan, Work, count, i, list, s};
use area::{Cx, Value, json};
use egui::{ColorImage, TextureHandle, TextureOptions, Ui};
use kit::{Column, Files, Icon, Table, controls, menu, states};

#[derive(Default)]
pub struct Photos { table: Table, pick: Option<Files<()>>, /** The photo that is shown, by its name. */ seen: Option<(String, TextureHandle)> }
/// The points as the op sends them: one number for red, green and blue.
fn points(v: &Value) -> Option<ColorImage> {
    let (w, h, all) = (i(v, "width") as usize, i(v, "height") as usize, list(v, "points"));
    if w * h == 0 || all.len() != w * h { return None }
    let raw: Vec<u8> = all.iter().flat_map(|p| { let p = p.as_u64().unwrap_or(0); [(p >> 16) as u8, (p >> 8) as u8, p as u8] }).collect();
    Some(ColorImage::from_rgb([w, h], &raw))
}
impl Photos {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        ui.add_space(14.0);
        controls::heading(ui, "Photos");
        let Some(v) = cx.ops.read::<Value>("agents", "screensaver_photos", json!({})).show(ui, cx.ops, "Reading the photos...") else { return };
        let (rows, why) = (list(&v, "photos"), s(&v, "why"));
        self.table.selected.retain(|n| (*n as usize) < rows.len());
        let mut gone = false;
        let busy = work.busy("screensaver_photo_add");
        controls::toolbar(ui, |ui| {
            if controls::button_with(ui, Icon::Add, "Add...", controls::Tone::Primary, why.is_empty() && !busy, if busy { "Copying to the controller" } else { why }).clicked() {
                let ends: Vec<&str> = c4_area_agents::photos::ENDINGS.to_vec();
                self.pick = Some(Files::many("Add photos", "Add", ()).kind("Photos", &ends));
            }
            gone = controls::button_with(ui, Icon::Delete, "Delete", controls::Tone::Quiet, !self.table.selected.is_empty(), "Select a photo first").clicked();
            if busy { states::busy(ui); controls::hint(ui, "Making the sizes for the screens and copying them..."); } else if !rows.is_empty() { controls::hint(ui, &count(rows.len(), "photo", "photos")); }
        });
        if !why.is_empty() {
            states::note(ui, Icon::Info, why);
        } else if rows.is_empty() { controls::hint(ui, "No photos yet."); } else {
            ui.horizontal_top(|ui| {
                let wide = (ui.available_width() - 340.0).max(180.0);
                ui.allocate_ui(egui::vec2(wide, 260.0), |ui| {
                    ui.set_min_size(egui::vec2(wide, 260.0));
                    let out = self.table.view(&[Column::new("title", "Photo", 180.0).grow()], rows.len(), |r| r as i64).icon(|_| (Icon::Image, None)).text(|r, _| s(&rows[r], "title").into()).show(ui);
                    gone |= keys(ui, out.focused) && ui.input(|k| k.key_pressed(egui::Key::Delete));
                    out.menu(|ui, _| gone |= menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked());
                });
                let Some(name) = self.table.one().and_then(|n| rows.get(n as usize)).map(|r| s(r, "name")) else { controls::hint(ui, "Select a photo to see it."); return };
                if self.seen.as_ref().is_none_or(|x| x.0 != name) {
                    ui.vertical(|ui| if let Some(p) = cx.ops.read::<Value>("agents", "screensaver_photo", json!({ "name": name })).show(ui, cx.ops, "Reading the photo...") && let Some(p) = points(&p) { self.seen = Some((name.into(), ui.ctx().load_texture("photo", p, TextureOptions::LINEAR))) });
                }
                if let Some((n, t)) = &self.seen && n == name { ui.image(t); }
            });
        }
        if gone {
            let names: Vec<&str> = self.table.selected.iter().filter_map(|n| rows.get(*n as usize)).map(|r| s(r, "name")).collect();
            if !names.is_empty() {
                let one = if names.len() == 1 { rows.iter().find(|r| s(r, "name") == names[0]).map_or(String::new(), |r| s(r, "title").to_string()) } else { count(names.len(), "photo", "photos") };
                work.sure(format!("Delete {one}?"), "Deleted on the controller, in every size. This cannot be undone.", "Delete", Plan::new("screensaver_photo_remove", json!({ "names": names }), format!("Deleted {one}")));
            }
        }
        if let Some((_, paths)) = Files::show(&mut self.pick, cx.ctx) {
            let parts: Vec<Part> = paths.iter().map(|p| Part { name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(), op: "screensaver_photo_add", args: json!({ "path": p.to_string_lossy() }), back: vec![] }).collect();
            let mut b = Batch::new(parts, if paths.len() == 1 { "Photo added".into() } else { format!("{} photos added", paths.len()) });
            b.words = ("photo", "photos");
            work.all(cx, b);
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn the_points_become_a_picture() {
        let p = super::points(&area::json!({ "width": 2, "height": 1, "points": [0xff0000, 0x00ff00] })).unwrap();
        assert_eq!((p.resolution(), p.pixels()[0], p.pixels()[1]), ([2, 1], egui::Color32::from_rgb(255, 0, 0), egui::Color32::from_rgb(0, 255, 0)));
        assert!(super::points(&area::json!({ "width": 2, "height": 1, "points": [0] })).is_none());
    }
}
