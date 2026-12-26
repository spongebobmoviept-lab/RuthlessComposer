//! The code editor: line numbers and colours for Lua, XML and JSON.
use crate::theme::{colors, mono};
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, Frame, Margin, Response, ScrollArea, TextBuffer, TextEdit, Ui, pos2, vec2};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Lang { Lua, Xml, Json, Text }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part { Plain, Word, Text, Number, Quiet, Name }
impl Part { fn ink(self) -> Color32 { let c = colors(); match self { Part::Plain => c.text, Part::Word => c.purple, Part::Text => c.green, Part::Number => c.orange, Part::Quiet => c.faint, Part::Name => c.sky } } }

const LUA: &[&str] = &["and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while"];

/// Cut the text into coloured parts. Every byte is in exactly one part.
fn parts(s: &str, lang: Lang) -> Vec<(usize, usize, Part)> {
    if lang == Lang::Text { return vec![(0, s.len(), Part::Plain)] }
    let b = s.as_bytes();
    let mut out: Vec<(usize, usize, Part)> = Vec::new();
    let mut put = |a: usize, z: usize, p: Part| if a < z { match out.last_mut() { Some(l) if l.2 == p && l.1 == a => l.1 = z, _ => out.push((a, z, p)) } };
    let until = |from: usize, end: &str| s[from..].find(end).map_or(s.len(), |k| from + k + end.len());
    let quoted = |from: usize| { let q = b[from]; let mut i = from + 1; while i < b.len() && b[i] != q && b[i] != b'\n' { i += if b[i] == b'\\' && lang != Lang::Xml { 2 } else { 1 } } let mut e = (i + 1).min(b.len()); while !s.is_char_boundary(e) { e += 1 } e };
    let mut i = 0;
    let mut tag = false;
    while i < b.len() {
        let rest = &s[i..];
        let ch = rest.chars().next().unwrap();
        let mut end = i + ch.len_utf8();
        let part = match lang {
            Lang::Xml if rest.starts_with("<!--") => { end = until(i, "-->"); Part::Quiet }
            Lang::Xml if rest.starts_with("<![CDATA[") => { end = until(i, "]]>"); Part::Text }
            Lang::Xml if ch == '<' => { tag = true; end = i + rest[1..].find(|c: char| c.is_whitespace() || c == '>' || c == '/' && !rest.starts_with("</")).map_or(rest.len(), |k| k + 1); Part::Name }
            Lang::Xml if tag && (ch == '>' || rest.starts_with("/>") || rest.starts_with("?>")) => { if ch == '>' { tag = false } Part::Name }
            Lang::Xml if tag && (ch == '"' || ch == '\'') => { end = quoted(i); Part::Text }
            Lang::Xml if tag => Part::Word,
            Lang::Xml => Part::Plain,
            Lang::Lua if rest.starts_with("--[[") => { end = until(i, "]]"); Part::Quiet }
            Lang::Lua if rest.starts_with("--") => { end = i + rest.find('\n').unwrap_or(rest.len()); Part::Quiet }
            Lang::Lua if rest.starts_with("[[") => { end = until(i, "]]"); Part::Text }
            _ if ch == '"' || ch == '\'' && lang == Lang::Lua => { end = quoted(i); if lang == Lang::Json && s[end..].trim_start().starts_with(':') { Part::Name } else { Part::Text } }
            _ if ch.is_ascii_digit() => { end = i + rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '.')).unwrap_or(rest.len()); Part::Number }
            _ if ch.is_alphabetic() || ch == '_' => {
                end = i + rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
                let w = &s[i..end];
                if lang == Lang::Lua && LUA.contains(&w) || lang == Lang::Json { Part::Word } else if s[end..].starts_with('(') { Part::Name } else { Part::Plain }
            }
            _ => Part::Plain,
        };
        put(i, end, part);
        i = end;
    }
    out
}

/// The editor. Fills the space that is left. `editable: false` still lets the user select and copy.
pub fn editor(ui: &mut Ui, id: &str, text: &mut String, lang: Lang, editable: bool) -> Response {
    let c = colors();
    let font = mono();
    let mut lay = |ui: &Ui, buf: &dyn TextBuffer, _wrap: f32| {
        let s = buf.as_str();
        // Kept until the text or the colours change.
        let key = egui::Id::unique((s, lang, c.text, c.purple, font.size.to_bits()));
        let slot = egui::Id::unique(("code", id));
        if let Some((k, g)) = ui.data(|d| d.get_temp::<(egui::Id, Arc<egui::Galley>)>(slot)) && k == key { return g }
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        for (a, z, p) in parts(s, lang) { job.append(&s[a..z], 0.0, TextFormat { font_id: mono(), color: p.ink(), ..Default::default() }) }
        if s.is_empty() { job.append("", 0.0, TextFormat { font_id: mono(), color: c.text, ..Default::default() }) }
        let g = ui.painter().layout_job(job);
        ui.data_mut(|d| d.insert_temp(slot, (key, g.clone())));
        g
    };
    let area = ui.available_rect_before_wrap();
    ui.painter().rect_filled(area, egui::CornerRadius::ZERO, c.input);
    let lines = text.lines().count().max(1);
    let gutter = 22.0 + 8.0 * (lines.ilog10() + 1).max(2) as f32;
    ScrollArea::both().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        let left = ui.clip_rect().left();
        ui.horizontal_top(|ui| {
            ui.add_space(gutter);
            let mut view: &str = text.as_str();
            let size = vec2((ui.available_width()).max(80.0), ui.available_height());
            let edit = if editable { TextEdit::multiline(text) } else { TextEdit::multiline(&mut view) };
            let out = edit.id_salt(id).code_editor().frame(Frame::NONE).margin(Margin::symmetric(6, 6)).desired_width(f32::INFINITY).min_size(size).layouter(&mut lay).show(ui);
            let p = ui.painter();
            let clip = p.clip_rect();
            p.rect_filled(egui::Rect::from_min_max(pos2(left, clip.top()), pos2(left + gutter - 4.0, clip.bottom())), egui::CornerRadius::ZERO, c.pane);
            let mut n = 0;
            let mut start = true;
            for r in &out.galley.rows {
                if start {
                    n += 1;
                    let y = out.galley_pos.y + r.rect().center().y;
                    if y > clip.top() - 20.0 && y < clip.bottom() + 20.0 { p.text(pos2(left + gutter - 12.0, y), Align2::RIGHT_CENTER, n, mono(), c.faint); }
                }
                start = r.ends_with_newline;
            }
            out.response
        }).inner.response
    }).inner
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colours_cover_every_byte_once() {
        for (s, l) in [("local x = \"a\\\"b\" -- é\nif x then print(12.5) end [[long", Lang::Lua), ("<a b='c'><!-- x --><d/>é&amp;<![CDATA[z]]></a><", Lang::Xml), ("{\"a\": [1, true, \"é\"]}", Lang::Json), ("'\\é", Lang::Lua), ("\"\\", Lang::Json)] {
            let p = parts(s, l);
            assert_eq!(p.first().unwrap().0, 0); assert_eq!(p.last().unwrap().1, s.len());
            assert!(p.windows(2).all(|w| w[0].1 == w[1].0), "{p:?}");
            for (a, z, _) in p { let _ = &s[a..z]; }
        }
    }
}
