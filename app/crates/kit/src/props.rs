//! The property grid: names at the left, the right control for each value at the right.
//! A change is reported once, when it is finished (Enter, leaving the field, a pick), never per key.
use crate::controls::{choice, field, password, switch_named};
use crate::pickers;
use crate::theme::{body, colors, medium, sizes, small};
use egui::{Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text,
    /// Never shows what is stored; `true` when something is.
    Password(bool),
    /// Smallest, largest, and whether only whole numbers are allowed.
    Number { min: Option<f64>, max: Option<f64>, whole: bool },
    /// The value is `"true"` or `"false"`.
    Bool,
    List(Vec<String>),
    /// Value and what to show for it (a device picker, an id with a name).
    Choice(Vec<(String, String)>),
    /// The value is `#rrggbb`.
    Color,
    /// Shown only.
    Read,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub key: String,
    pub label: String,
    pub value: String,
    pub kind: Kind,
    /// Properties with the same group stand under one heading.
    pub group: String,
    pub unit: String,
    /// Tooltip.
    pub help: String,
    /// One sentence in small grey type under the control, for a name that does not explain itself. Most need none.
    pub says: String,
    /// What the controller said about the last change.
    pub error: String,
    /// Being written now.
    pub busy: bool,
}
impl Prop {
    pub fn new(key: impl Into<String>, label: impl Into<String>, value: impl Into<String>, kind: Kind) -> Prop { Prop { key: key.into(), label: label.into(), value: value.into(), kind, group: String::new(), unit: String::new(), help: String::new(), says: String::new(), error: String::new(), busy: false } }
    pub fn read(label: impl Into<String>, value: impl Into<String>) -> Prop { let l = label.into(); Prop::new(l.clone(), l, value, Kind::Read) }
    pub fn unit(mut self, u: impl Into<String>) -> Self { self.unit = u.into(); self }
    pub fn group(mut self, g: impl Into<String>) -> Self { self.group = g.into(); self }
    pub fn help(mut self, h: impl Into<String>) -> Self { self.help = h.into(); self }
    pub fn says(mut self, s: impl Into<String>) -> Self { self.says = s.into(); self }
}
/// A finished change.
#[derive(Clone, Debug, PartialEq)]
pub struct Change { pub key: String, pub value: String }

/// Keep one per grid: it holds what is being typed.
#[derive(Clone, Debug, Default)]
pub struct Props {
    drafts: HashMap<String, String>,
    /// Why the last thing typed was not taken, with the value the field kept. It stands under the field until that is
    /// edited again or gets another value.
    refused: HashMap<String, (String, String)>,
    /// The cursor goes into this field as soon as it is on screen, with all of its text marked.
    wants: Option<String>,
}
/// Why no property can be changed now: the system is marked look only. The program says it once a frame.
pub fn lock(ctx: &egui::Context, why: Option<&'static str>) { ctx.data_mut(|d| d.insert_temp(egui::Id::unique("kit.props.lock"), why)); }
fn locked(ui: &Ui) -> Option<&'static str> { ui.data(|d| d.get_temp::<Option<&'static str>>(egui::Id::unique("kit.props.lock"))).flatten() }

impl Props {
    /// Forget what is being typed (another item was selected).
    pub fn reset(&mut self) { self.drafts.clear(); self.refused.clear() }
    /// Put the cursor into the field with this key, ready to type over what it has.
    pub fn focus(&mut self, key: &str) { self.wants = Some(key.into()) }
    pub fn show(&mut self, ui: &mut Ui, id: &str, props: &[Prop]) -> Option<Change> {
        let (c, z) = (colors(), sizes());
        let mut out = None;
        let mut group = "";
        self.refused.retain(|k, (was, _)| props.iter().any(|p| p.key == *k && p.value == *was));
        // Long lines are hard to follow: a form stays readable on a wide screen.
        let width = ui.available_width().min(720.0);
        let split = (width * 0.38).clamp(110.0, 260.0);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let lock = locked(ui).filter(|_| props.iter().any(|p| p.kind != Kind::Read));
            if let Some(why) = lock { ui.set_max_width(width); ui.add(egui::Label::new(RichText::new(why).font(small()).color(c.warn)).wrap()); ui.add_space(6.0) }
            for p in props {
                if p.group != group {
                    group = &p.group;
                    ui.add_space(8.0);
                    ui.label(RichText::new(group).font(FontId::new(z.small, medium())).color(c.muted));
                    ui.add_space(4.0);
                }
                let read = p.kind == Kind::Read;
                // A long name takes a second line.
                let mut job = egui::text::LayoutJob::simple(p.label.clone(), body(), c.muted, split - 10.0);
                job.wrap.max_rows = 2;
                let g = ui.painter().layout_job(job);
                let tall = if read { ui.painter().layout(p.value.clone(), body(), c.text, (width - split - 20.0).max(40.0)).size().y + 10.0 } else { 0.0 };
                let h = tall.max(z.control + if read { 0.0 } else { 8.0 }).max(if g.rows.len() > 1 { g.size().y + 10.0 } else { 0.0 });
                let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
                let label = ui.interact(Rect::from_min_size(r.min, vec2(split, h)), ui.scope_id().with((id, "label", &p.key)), Sense::hover());
                let cut = g.elided;
                ui.painter().galley(pos2(r.left(), if tall > z.control * 1.5 { r.top() + 5.0 } else { r.center().y - g.size().y / 2.0 }), g, c.muted);
                if !p.help.is_empty() { label.on_hover_text(&p.help); } else if cut { label.on_hover_text(&p.label); }
                let mut cell = Rect::from_min_max(pos2(r.left() + split, r.top()), pos2(r.right(), r.bottom()));
                if p.busy { crate::states::spinner(ui, pos2(cell.right() - 9.0, cell.center().y), 14.0); cell.max.x -= 24.0 }
                if !p.unit.is_empty() && !read { let g = ui.painter().layout_no_wrap(p.unit.clone(), small(), c.faint); let w = g.size().x; cell.max.x = cell.max.x.min(cell.left() + 130.0 + w + 7.0); ui.painter().galley(pos2(cell.right() - w, cell.center().y - g.size().y / 2.0), g, c.faint); cell.max.x -= w + 7.0 }
                if matches!(p.kind, Kind::Number { .. }) { cell.max.x = cell.max.x.min(cell.left() + 130.0) }
                let mut u = ui.new_child(UiBuilder::new().id_salt((id, &p.key)).max_rect(cell).layout(egui::Layout::left_to_right(egui::Align::Center)));
                if p.busy || lock.is_some() && !read { u.disable() }
                if let Some(v) = self.control(&mut u, p, cell.width()) { out = Some(Change { key: p.key.clone(), value: v }) }
                let why = if p.error.is_empty() { self.refused.get(&p.key).map(|r| r.1.as_str()) } else { Some(p.error.as_str()) };
                let below = |ui: &mut Ui, text: &str, ink: Color32| { ui.horizontal(|ui| { ui.spacing_mut().interact_size.y = 0.0; ui.set_max_width(width); ui.add_space(split); ui.add(egui::Label::new(RichText::new(text).font(small()).color(ink)).wrap()); }); };
                if let Some(why) = why { ui.add_space(1.0); below(ui, why, c.danger) }
                if !p.says.is_empty() { below(ui, &p.says, c.muted); ui.add_space(6.0) }
            }
        });
        out
    }
    fn control(&mut self, ui: &mut Ui, p: &Prop, w: f32) -> Option<String> {
        let name = |r: &egui::Response| { ui_name(r, &p.label) };
        match &p.kind {
            Kind::Read => { let v = if p.unit.is_empty() || p.value.is_empty() { p.value.clone() } else { format!("{} {}", p.value, p.unit) }; if v.is_empty() { ui.painter().text(ui.max_rect().left_center(), Align2::LEFT_CENTER, "-", body(), colors().faint); } else { ui.add(egui::Label::new(v).selectable(true).wrap()); } None }
            Kind::Bool => { let mut on = matches!(p.value.as_str(), "true" | "True" | "1"); let r = switch_named(ui, &mut on, "", &p.label); r.changed().then(|| on.to_string()) }
            Kind::List(all) => { let mut v = p.value.clone(); let mut o: Vec<(String, &str)> = all.iter().map(|s| (s.clone(), s.as_str())).collect(); if !all.contains(&v) { o.insert(0, (v.clone(), &p.value)) } choice(ui, &p.label, &mut v, &o, w).then_some(v) }
            Kind::Choice(all) => { let mut v = p.value.clone(); let o: Vec<(String, &str)> = all.iter().map(|(v, s)| (v.clone(), s.as_str())).collect(); choice(ui, &p.label, &mut v, &o, w).then_some(v) }
            Kind::Color => { let mut k = crate::theme::parse_hex(&p.value).unwrap_or(Color32::BLACK); pickers::color(ui, &p.label, &mut k).then(|| crate::theme::to_hex(k)) }
            Kind::Text | Kind::Password(_) | Kind::Number { .. } => {
                let secret = matches!(p.kind, Kind::Password(_));
                let start = if secret { String::new() } else { p.value.clone() };
                let mut t = self.drafts.get(&p.key).cloned().unwrap_or_else(|| start.clone());
                let r = if secret { password(ui, &mut t, if p.kind == Kind::Password(true) { "Set. Type to change" } else { "Not set" }, w) } else { field(ui, &mut t, "", w) };
                name(&r);
                if ui.is_enabled() && self.wants.as_ref() == Some(&p.key) {
                    self.wants = None;
                    r.request_focus();
                    r.scroll_to_me(Some(egui::Align::Center));
                    if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), r.id) { st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(t.chars().count())))); st.store(ui.ctx(), r.id) }
                }
                let bad = match &p.kind { Kind::Number { min, max, whole } => check(&t, *min, *max, *whole).err(), _ => None };
                if r.has_focus() { self.drafts.insert(p.key.clone(), t.clone()); if t != start { self.refused.remove(&p.key); } }
                if let Some(why) = &bad { ui.painter().rect_stroke(r.rect, CornerRadius::same(5), Stroke::new(1.5, colors().danger), StrokeKind::Inside); if r.has_focus() { r.show_tooltip_text(why.clone()) } }
                if r.lost_focus() {
                    self.drafts.remove(&p.key);
                    if t == start || ui.input(|i| i.key_pressed(egui::Key::Escape)) { return None }
                    let Some(why) = bad else { return Some(t.trim().to_string()) };
                    self.refused.insert(p.key.clone(), (p.value.clone(), not_saved(&t, &why)));
                }
                None
            }
        }
    }
}
fn ui_name(r: &egui::Response, label: &str) { r.ctx.accesskit_node_builder(r.id, |b| b.set_label(label)); }
/// "\"500\" was not saved: from 1 to 100."
fn not_saved(typed: &str, why: &str) -> String {
    let mut c = why.chars();
    let why: String = c.next().into_iter().flat_map(char::to_lowercase).chain(c).collect();
    match typed.trim() { "" => format!("Nothing was saved: {why}."), t => format!("\"{t}\" was not saved: {why}.") }
}
fn check(t: &str, min: Option<f64>, max: Option<f64>, whole: bool) -> Result<(), String> {
    // "inf" and "NaN" are numbers for the computer only.
    let n: f64 = t.trim().parse().ok().filter(|n: &f64| n.is_finite()).ok_or("This needs a number")?;
    if whole && n.fract() != 0.0 { return Err("This needs a whole number".into()) }
    match (min, max) {
        (Some(a), Some(b)) if n < a || n > b => Err(format!("From {a} to {b}")),
        (Some(a), None) if n < a => Err(format!("At least {a}")),
        (None, Some(b)) if n > b => Err(format!("At most {b}")),
        _ => Ok(()),
    }
}
