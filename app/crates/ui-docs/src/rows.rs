//! Rows of two lines: what it is, and why or where. For what a search found, and for the guides of a device.
use c4_area_docs::search::Plain;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, CornerRadius, Response, Sense, Ui, pos2, vec2};
use kit::Icon;
use kit::theme::{body, body_medium, colors, small};
use std::ops::Range;

#[derive(Default)]
pub struct Row<'a> {
    pub icon: Icon,
    /// Drawn quietly: it is not on this computer.
    pub away: bool,
    pub title: &'a str,
    /// Quiet, at the right end of the first line.
    pub right: &'a str,
    pub line: &'a str,
    /// Words to mark in both lines.
    pub words: &'a str,
    pub on: bool,
}

/// The row. Its name for the keyboard, tests and an AI is the title.
pub fn row(ui: &mut Ui, r: &Row) -> Response {
    let c = colors();
    let wide = ui.available_width();
    let left = 34.0;
    let right = ui.painter().layout_no_wrap(r.right.to_string(), small(), c.muted);
    let title = ui.painter().layout_job(marked(r.title, r.words, body_medium(), if r.away { c.text } else { c.strong }, wide - left - 14.0 - if r.right.is_empty() { 0.0 } else { right.size().x + 10.0 }, 1));
    let line = (!r.line.is_empty()).then(|| ui.painter().layout_job(marked(r.line, r.words, small(), c.muted, wide - left - 14.0, 2)));
    let high = 14.0 + title.size().y + line.as_ref().map_or(0.0, |l| l.size().y + 2.0);
    let (b, resp) = ui.allocate_exact_size(vec2(wide, high), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, r.on, r.title));
    ui.ctx().accesskit_node_builder(resp.id, |b| b.set_description([r.right, r.line].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(", ")));
    if ui.is_rect_visible(b) {
        let p = ui.painter();
        let fill = if r.on { c.select } else if resp.hovered() || resp.has_focus() { c.row_hover } else { Color32::TRANSPARENT };
        p.rect_filled(b.shrink2(vec2(4.0, 0.0)), CornerRadius::same(5), fill);
        let hue = if r.away { c.faint } else { r.icon.hue() };
        r.icon.paint(p, pos2(b.min.x + 20.0, b.min.y + 7.0 + title.size().y / 2.0), 16.0, hue);
        let mut y = b.min.y + 7.0;
        p.galley(pos2(b.max.x - 12.0 - right.size().x, y + (title.size().y - right.size().y) / 2.0), right, c.muted);
        let h = title.size().y;
        p.galley(pos2(b.min.x + left, y), title, c.strong);
        y += h + 2.0;
        if let Some(l) = line { p.galley(pos2(b.min.x + left, y), l, c.muted); }
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.on && resp.gained_focus() { resp.scroll_to_me(None) }
    resp
}

/// Where the searched words stand: as one phrase, else each word for itself, in their order.
fn hits(text: &str, words: &str) -> Vec<Range<usize>> {
    if words.trim().is_empty() { return vec![] }
    let plain = Plain::new(text);
    let mut all = plain.starts(words);
    if all.is_empty() { for w in words.split_whitespace().filter(|w| w.chars().count() > 1) { all.extend(plain.starts(w)) } }
    all.sort_by_key(|h| (h.start, usize::MAX - h.end));
    let mut end = 0;
    all.retain(|h| { let new = h.start >= end; if new { end = h.end } new });
    all
}
/// What to look for in a guide to stand at this very line of it.
pub fn piece(line: &str, words: &str) -> String {
    let all = hits(line, words);
    let (Some(a), Some(b)) = (all.first(), all.last()) else { return words.trim().into() };
    // The words with what is between them, unless that is half a paragraph.
    let near = &line[a.start..b.end];
    if near.chars().count() <= 48 && !near.contains('\t') { return near.into() }
    all.iter().map(|h| &line[h.clone()]).max_by_key(|w| w.len()).unwrap_or(words).into()
}

/// A text with the searched words on a marker.
fn marked(text: &str, words: &str, font: egui::FontId, ink: Color32, wide: f32, rows: usize) -> LayoutJob {
    let c = colors();
    let mut job = LayoutJob { wrap: TextWrapping { max_width: wide.max(20.0), max_rows: rows, break_anywhere: false, overflow_character: Some('\u{2026}') }, ..Default::default() };
    let mut at = 0;
    let mut put = |t: &str, on: bool| if !t.is_empty() { job.append(t, 0.0, TextFormat { font_id: font.clone(), color: if on { c.strong } else { ink }, background: if on { c.mark } else { Color32::TRANSPARENT }, ..Default::default() }) };
    for h in hits(text, words) {
        put(&text[at..h.start], false);
        put(&text[h.clone()], true);
        at = h.end;
    }
    put(&text[at..], false);
    job
}

/// A quiet heading over some rows: "Guides", "12".
pub fn head(ui: &mut Ui, text: &str, count: &str) {
    let c = colors();
    let (b, r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    let p = ui.painter();
    let t = p.layout_no_wrap(text.to_string(), body(), c.muted);
    p.galley(pos2(b.min.x + 12.0, b.max.y - t.size().y - 4.0), t, c.muted);
    let n = p.layout_no_wrap(count.to_string(), small(), c.faint);
    p.galley(pos2(b.max.x - 12.0 - n.size().x, b.max.y - n.size().y - 5.0), n, c.faint);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_the_words() {
        let job = |t: &str, w: &str| marked(t, w, egui::FontId::default(), Color32::WHITE, 100.0, 1).sections.iter().filter(|s| s.format.background != Color32::TRANSPARENT).map(|s| t[s.byte_range.start.0..s.byte_range.end.0].to_string()).collect::<Vec<_>>();
        assert_eq!(job("Hold RESET for ten seconds", "reset for"), ["RESET for"]);
        assert_eq!(job("Reset it: ten seconds", "ten reset"), ["Reset", "ten"]);
        assert_eq!(job("Nothing", "reset"), Vec::<String>::new());
        assert_eq!(job("Größe: reset", "reset"), ["reset"]);
        assert_eq!(job("Preset or reset", "reset"), ["reset"]);
    }
    #[test]
    fn finds_the_line_again() {
        assert_eq!(piece("Press and hold the RESET button.", "reset button"), "RESET button");
        assert_eq!(piece("F: RESET and ID button to identify", "reset button"), "RESET and ID button");
        assert_eq!(piece("The button of the lamp, which is behind the cover at the back, does a reset", "reset button"), "button");
        assert_eq!(piece("Something else", "reset"), "reset");
    }
}
