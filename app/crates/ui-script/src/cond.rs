//! The condition of an If or While with several tests. The controller has no brackets; the op
//! writes them out, so here there are simply groups.
use crate::data::Step;
use crate::suggest::Suggest;
use area::{Cx, Value, json};
use egui::RichText;
use kit::{Icon, colors, controls, dialog};

pub struct CondEdit {
    pub step: i64,
    /// Every group has to be true (inside a group any one is enough), or the other way round.
    all: bool,
    groups: Vec<Vec<Value>>,
    /// The group the next condition goes into; one past the last: a new one.
    into: usize,
    typed: Suggest,
}
fn single(v: &Value) -> bool { !v["all"].is_array() && !v["any"].is_array() }
/// Groups joined by Or, tests in a group joined by And.
fn spread(v: &Value) -> Vec<Vec<Value>> {
    if let Some(l) = v["any"].as_array() { return l.iter().flat_map(spread).collect() }
    if let Some(l) = v["all"].as_array() { return l.iter().fold(vec![vec![]], |acc, c| { let t = spread(c); acc.iter().flat_map(|a| t.iter().map(|b| [a.clone(), b.clone()].concat())).collect() }) }
    vec![vec![v.clone()]]
}
impl CondEdit {
    pub fn new(s: &Step) -> CondEdit {
        let t = s.test.clone().unwrap_or_default();
        let (mut all, mut groups) = (!t["any"].is_array(), None);
        let (list, inner) = if all { (&t["all"], "any") } else { (&t["any"], "all") };
        if single(&t) { groups = Some(vec![vec![t.clone()]]) }
        else if let Some(l) = list.as_array() { groups = l.iter().map(|g| if single(g) { Some(vec![g.clone()]) } else { g[inner].as_array().filter(|i| i.iter().all(single)).cloned() }).collect() }
        let groups = groups.unwrap_or_else(|| { all = false; spread(&t) });
        CondEdit { step: s.id, all, into: groups.len(), groups, typed: Suggest::ready() }
    }
    pub fn value(&self) -> Value {
        let (outer, inner) = if self.all { ("all", "any") } else { ("any", "all") };
        json!({ outer: self.groups.iter().map(|g| if g.len() == 1 { g[0].clone() } else { json!({ inner: g }) }).collect::<Vec<_>>() })
    }
    pub fn sentence(&self) -> String {
        let (outer, inner) = if self.all { (" and ", " or ") } else { (" or ", " and ") };
        self.groups.iter().map(|g| { let t = g.iter().map(|l| l["text"].as_str().unwrap_or("?")).collect::<Vec<_>>().join(inner); if g.len() > 1 && self.groups.len() > 1 { format!("({t})") } else { t } }).collect::<Vec<_>>().join(outer)
    }
    /// `Ok(true)`: keep it open. `Ok(false)`: close. `Err(condition)`: save it.
    pub fn show(&mut self, cx: &Cx) -> Result<bool, Value> {
        let (mut save, mut cancel) = (false, false);
        let empty = self.groups.is_empty();
        let typing = std::cell::Cell::new(false);
        let open = dialog::show(cx.ctx, "Expression Builder", 640.0, |ui| {
            let c = colors();
            let mut all = self.all;
            if controls::segments(ui, &mut all, &[(true, "All of these"), (false, "Any of these")]) { self.all = all }
            ui.add_space(8.0);
            let (outer, inner) = if self.all { ("and", "or") } else { ("or", "and") };
            let mut drop = None;
            for (gi, g) in self.groups.iter().enumerate() {
                if gi > 0 { ui.label(RichText::new(outer).color(c.blue)); }
                egui::Frame::new().fill(c.pane).stroke(egui::Stroke::new(1.0, if self.into == gi { c.accent } else { c.line })).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (li, l) in g.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if li > 0 { ui.label(RichText::new(inner).color(c.blue)); }
                            let text = l["text"].as_str().unwrap_or("?");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if controls::icon_button(ui, Icon::Close, &format!("Remove \"{text}\"")).clicked() { drop = Some((gi, li)) }
                                if li + 1 == g.len() && controls::icon_toggle(ui, Icon::Add, &format!("Add \"{inner} ...\" to \"{text}\""), self.into == gi).clicked() { self.into = gi; self.typed.focus = true }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(text).truncate()));
                            });
                        });
                    }
                });
            }
            if let Some((g, l)) = drop { self.groups[g].remove(l); if self.groups[g].is_empty() { self.groups.remove(g); } self.into = self.groups.len() }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if self.into < self.groups.len() { controls::hint(ui, &format!("The next one joins the marked group with \"{inner}\".")); if controls::link(ui, "Start a new one instead").clicked() { self.into = self.groups.len(); self.typed.focus = true } }
                else if !empty { controls::hint(ui, &format!("The next one is added with \"{outer}\". Use + on a line for \"{inner}\".")); }
            });
            typing.set(self.typed.open());
            if let Some(l) = self.typed.show(ui, cx, "Add a conditional", "Type a conditional: hall lights on, night, time > 18:00, counter > 3", true, None, false) {
                let several = spread(&l.condition);
                if !l.condition.is_null() && several.iter().map(Vec::len).sum::<usize>() > 1 {
                    let (one, singles) = (several.len() == 1, several.iter().all(|g| g.len() == 1));
                    let flat: Vec<Value> = several.iter().flatten().cloned().collect();
                    // Joined inside the way this window joins inside it is one group; joined the way it joins outside, every one is its own.
                    if one && !self.all || singles && self.all { self.groups.push(flat) } else if one || singles { self.groups.extend(flat.into_iter().map(|t| vec![t])) } else if !self.all { self.groups.extend(several) } else { kit::toast::info(cx.ctx, "Add these one after the other: they mix And and Or.") }
                    self.into = self.groups.len();
                    return
                }
                let new = json!({ "action": l.action, "text": l.text.trim_start_matches("If ").trim_start_matches("While ") });
                if self.into < self.groups.len() { self.groups[self.into].push(new) } else { self.groups.push(vec![new]) }
                self.into = self.groups.len();
            }
            if self.groups.iter().map(Vec::len).sum::<usize>() > 1 { ui.add_space(8.0); ui.label(RichText::new(self.sentence()).color(c.muted)); }
        }, |ui| {
            if controls::button_with(ui, Icon::Check, "Save", controls::Tone::Primary, !empty, "Add a conditional first").clicked() { save = true }
            if controls::button(ui, Icon::None, "Cancel").clicked() { cancel = true }
        });
        if save { return Err(self.value()) }
        // Escape in the field only empties the field.
        Ok(!cancel && (open || typing.get()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn leaf(t: &str) -> Value { json!({ "text": t }) }
    fn edit(t: Value) -> CondEdit { CondEdit::new(&Step { id: 1, kind: 2, test: Some(t), ..Default::default() }) }
    #[test]
    fn groups_go_in_and_come_out() {
        let t = json!({ "all": [leaf("a"), { "any": [leaf("b"), leaf("c")] }] });
        let e = edit(t.clone());
        assert_eq!((e.value(), e.sentence()), (t, "a and (b or c)".into()));
        assert_eq!(edit(leaf("a")).value(), json!({ "all": [leaf("a")] }));
        // Three levels are written out as groups.
        let deep = json!({ "all": [leaf("a"), { "any": [leaf("b"), { "all": [leaf("c"), leaf("d")] }] }] });
        assert_eq!(edit(deep).sentence(), "(a and b) or (a and c and d)");
    }
}
