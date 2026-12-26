//! The drivers' own pictures in the tree, for who likes them better than the line icons (View menu).
//! They come out of the driver library on this computer; a device without one keeps its icon.
use crate::data::Fact;
use area::{Cx, Job, json};
use egui::{Color32, Rect, TextureHandle, Ui, pos2};
use kit::{Node, Tree, colors, sizes};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct Pictures {
    /// By the name the tree gives them. Nothing: there is none, or it is still being read.
    of: HashMap<String, Option<TextureHandle>>,
    /// Read, but not decoded yet.
    wait: Vec<(String, String)>,
    job: Option<Job>,
    on: bool,
    /// The tree has new rows, or the switch was used.
    ask: bool,
}
impl Pictures {
    pub fn ask(&mut self) { self.ask = true }
    /// Asks for the ones that are new, and decodes a few of those that came: no frame waits for
    /// them. True when the rows have to look again which of them has a picture.
    pub fn read(&mut self, cx: &Cx, on: bool, facts: &HashMap<i64, Fact>) -> bool {
        let mut look = std::mem::replace(&mut self.on, on) != on || self.ask;
        if !on { self.ask = false; return look }
        if self.ask && self.job.is_none() {
            self.ask = false;
            let new: BTreeSet<&str> = facts.values().map(|f| f.image.as_str()).filter(|i| i.starts_with("c4z:") && !self.of.contains_key(*i)).collect();
            if !new.is_empty() {
                self.job = Some(cx.run("system", "pictures", json!({ "images": new })));
                self.of.extend(new.into_iter().map(|i| (i.to_string(), None)));
            }
        }
        if let Some(r) = self.job.as_mut().and_then(Job::take) {
            self.job = None;
            let text = |p: &area::Value, k: &str| p[k].as_str().unwrap_or("").to_string();
            if let Ok(v) = r { self.wait.extend(v["pictures"].as_array().into_iter().flatten().map(|p| (text(p, "image"), text(p, "data")))) }
        }
        for (name, data) in self.wait.drain(..self.wait.len().min(3)) {
            let t = crate::detail::decode(&data).map(|i| cx.ctx.load_texture(&name, i, egui::TextureOptions::LINEAR));
            look |= t.is_some();
            self.of.insert(name, t);
        }
        if !self.wait.is_empty() { cx.ctx.request_repaint() }
        look
    }
    fn picture(&self, facts: &HashMap<i64, Fact>, id: i64) -> Option<&TextureHandle> { if self.on { self.of.get(&facts.get(&id)?.image)?.as_ref() } else { None } }
    /// The line icon of a row with a picture is not seen.
    pub fn tint(&self, facts: &HashMap<i64, Fact>, id: i64) -> Option<Color32> { self.picture(facts, id).map(|_| Color32::TRANSPARENT) }
    /// Onto the rows the tree has just drawn, where it puts its icons.
    pub fn paint(&self, ui: &Ui, area: Rect, tree: &Tree, rows: &[Node], facts: &HashMap<i64, Fact>, focused: bool) {
        if !self.on { return }
        let (c, z) = (colors(), sizes());
        let painter = ui.painter_at(area);
        let seen = tree.visible(rows);
        let first = (tree.rows.offset / z.row).max(0.0) as usize;
        for (row, &i) in seen.iter().enumerate().skip(first).take((area.height() / z.row) as usize + 2) {
            let n = &rows[i];
            let Some(t) = self.picture(facts, n.id) else { continue };
            let mid = pos2(area.left() + 26.0 + n.depth as f32 * (z.icon + 1.0) + z.icon / 2.0, tree.rows.top(area, row, z.row) + z.row / 2.0);
            // On a selected row the tree draws its icon in the colour of the writing.
            if tree.selected.contains(&n.id) { painter.rect_filled(Rect::from_center_size(mid, egui::Vec2::splat(z.icon + 3.0)), 0.0, if focused && kit::drag::held(ui.ctx()).is_none() { c.select } else { c.select_idle }); }
            let size = t.resolution_vec2();
            painter.image(t.id(), Rect::from_center_size(mid, size * (z.icon / size.x.max(size.y))), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }
}
