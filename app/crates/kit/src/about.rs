//! What a page or a tool is for, in the program itself: in the empty space of a tool, and as a quiet line on a page that
//! is full.
//!
//! ```ignore
//! const PING: About = About { icon: Icon::Gauge, title: "Ping", what: "Asks a device over and over whether it is there.",
//!     when: "When something drops out now and then.", example: "Type the address of a TV and leave it running while you walk around.", get: "How many answers came back, and how long they took." };
//! PING.line(ui);                                            // under the title of a page: opens with a click
//! if let Some(0) = PING.fill(ui, &[(Icon::Play, "Start")]) { .. }   // the page has nothing to show yet
//! ```
use crate::controls::{button, hint};
use crate::theme::{body, body_medium, colors, semibold, sizes, small};
use crate::Icon;
use egui::{FontId, Id, Layout, RichText, Sense, Ui, UiBuilder, vec2};

/// Short, plain words. Leave a part empty that has nothing to say.
#[derive(Clone, Copy, Debug)]
pub struct About {
    pub icon: Icon,
    pub title: &'static str,
    /// What it does, in one sentence.
    pub what: &'static str,
    /// When one needs it on a job.
    pub when: &'static str,
    pub example: &'static str,
    /// What one gets.
    pub get: &'static str,
}
impl About {
    /// The parts that have something to say, with their heads.
    fn parts(&self) -> impl Iterator<Item = (&'static str, &'static str)> { [("When you need it", self.when), ("Example", self.example), ("What you get", self.get)].into_iter().filter(|p| !p.1.is_empty()) }
    fn tell(&self, ui: &mut Ui) {
        for (head, text) in self.parts() {
            ui.add_space(5.0);
            ui.label(RichText::new(head).font(FontId::new(sizes().small, body_medium().family)).color(colors().muted));
            ui.add(egui::Label::new(RichText::new(crate::keys::named(text)).font(body()).color(colors().text)).wrap());
        }
    }
    /// One quiet line: what the page is for. A click opens the rest, another one closes it. It stays the way it was left
    /// until the program ends.
    pub fn line(&self, ui: &mut Ui) {
        let c = colors();
        let id = Id::unique(("kit.about", self.title));
        let mut open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
        let more = self.parts().next().is_some();
        let width = ui.available_width();
        // The whole line can be clicked, also where it takes a second row.
        let g = ui.painter().layout(crate::keys::named(self.what), small(), c.muted, (width - 34.0).max(60.0));
        let (r, resp) = ui.allocate_exact_size(vec2(width, g.size().y.max(sizes().icon) + 6.0), if more { Sense::click() } else { Sense::hover() });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::DisclosureTriangle, more, open, format!("What {} is for", self.title)));
        let ink = if more && resp.hovered() { c.text } else { c.muted };
        Icon::Help.paint(ui.painter(), egui::pos2(r.left() + 8.0, r.center().y), sizes().icon - 2.0, ink);
        ui.painter().galley_with_override_text_color(egui::pos2(r.left() + 20.0, r.center().y - g.size().y / 2.0), g, ink);
        if more { if open { Icon::Collapse } else { Icon::Expand }.paint(ui.painter(), egui::pos2(r.right() - 8.0, r.center().y), 11.0, ink) }
        if resp.clicked() { open = !open; ui.data_mut(|d| d.insert_temp(id, open)); }
        if more { resp.on_hover_cursor(egui::CursorIcon::PointingHand); }
        if open && more { ui.indent(id, |ui| self.tell(ui)); ui.add_space(6.0) }
    }
    /// The empty space of a tool: the title, all of it, and the buttons to begin with. Answers which one was pressed.
    pub fn fill(&self, ui: &mut Ui, ways: &[(Icon, &str)]) -> Option<usize> {
        let c = colors();
        let r = ui.available_rect_before_wrap();
        let width = (r.width() - 32.0).clamp(80.0, 480.0);
        let inner = egui::Rect::from_min_max(egui::pos2(r.center().x - width / 2.0, r.top() + (r.height() * 0.08).min(48.0)), egui::pos2(r.center().x + width / 2.0, r.bottom()));
        let mut hit = None;
        let mut u = ui.new_child(UiBuilder::new().id_salt(("about", self.title)).max_rect(inner).layout(Layout::top_down(egui::Align::Min)));
        // A small window scrolls: nothing of it is out of reach.
        egui::ScrollArea::vertical().id_salt("about").show(&mut u, |ui| {
            ui.horizontal(|ui| { self.icon.show_with(ui, 22.0, self.icon.hue()); ui.label(RichText::new(self.title).font(FontId::new(sizes().title, semibold())).color(c.strong)); });
            ui.add(egui::Label::new(RichText::new(crate::keys::named(self.what)).font(body()).color(c.text)).wrap());
            self.tell(ui);
            if !ways.is_empty() { ui.add_space(10.0); ui.horizontal_wrapped(|ui| for (i, (icon, label)) in ways.iter().enumerate() { if button(ui, *icon, label).clicked() { hit = Some(i) } }); }
        });
        ui.advance_cursor_after_rect(r);
        hit
    }
    /// The same in a tooltip, for a button that opens it.
    pub fn tip(&self, r: egui::Response) -> egui::Response { r.on_hover_ui(|ui| { ui.set_max_width(320.0); ui.label(self.what); if !self.when.is_empty() { hint(ui, self.when); } }) }
}
