//! What the pages with a list at the left and one thing at the right share.
use crate::does::{self, OPEN, Thing};
use crate::gone::{Along, Of};
use crate::work::{Plan, Then, Work, i, list, s};
use area::script::EventRef;
use area::{Cx, Msg, Value};
use egui::{Key, Ui, vec2};
use kit::props::{Change, Kind};
use kit::{Column, Icon, Prop, Props, Size, Table, colors, controls, menu, pickers, split};
use std::borrow::Cow;

/// The list and the form of one page. `made`: show this one as soon as the list has it.
#[derive(Default)]
pub struct Side { pub table: Table, pub grid: Props, pub refused: Refused, pub made: Option<i64>, copies: bool, agent: i64, own: &'static [i64] }
/// The words of the list. `one` is what stands in it: "announcement". `copies`: it can be copied.
/// `own`: the events of the thing itself, as what is added to its number; empty for a thing that only others use.
pub struct Words { pub icon: Icon, pub one: &'static str, pub second: &'static str, pub copies: bool, pub own: &'static [i64] }
#[derive(PartialEq, Debug)]
pub enum Want { Nothing, Add, Copy(i64), Delete(i64) }

impl Side {
    /// Another thing is shown: what was being typed belonged to the one before.
    fn fresh(&mut self) { self.grid.reset(); self.refused.clear() }
    pub fn panes(ui: &mut Ui, id: &str) -> [egui::Rect; 2] { split::columns(ui, id, [Size::Fixed(270.0, 200.0), Size::Rest(420.0)]) }
    /// `second` is the text of the second column, `lit` whether the icon has its color (it is on).
    pub fn left<'a>(&mut self, ui: &mut Ui, cx: &mut Cx, w: &Words, agent: i64, rows: &'a [Value], second: impl Fn(&'a Value) -> Cow<'a, str> + 'a, lit: impl Fn(&Value) -> bool + 'a) -> Want { self.left_with(ui, cx, w, agent, rows, second, lit, |_| {}) }
    /// The same with more buttons beside "Add".
    #[allow(clippy::too_many_arguments)]
    pub fn left_with<'a>(&mut self, ui: &mut Ui, cx: &mut Cx, w: &Words, agent: i64, rows: &'a [Value], second: impl Fn(&'a Value) -> Cow<'a, str> + 'a, lit: impl Fn(&Value) -> bool + 'a, tools: impl FnOnce(&mut Ui)) -> Want {
        let mut want = Want::Nothing;
        (self.copies, self.agent, self.own) = (w.copies, agent, w.own);
        if let Some(id) = self.made && rows.iter().any(|r| i(r, "id") == id) { self.made = None; self.table.select(id); self.fresh() }
        if self.table.one().is_none_or(|id| !rows.iter().any(|r| i(r, "id") == id)) && let Some(r) = rows.first() { self.table.select(i(r, "id")); self.fresh() }
        controls::toolbar(ui, |ui| { if controls::primary(ui, Icon::Add, &format!("Add {}", w.one)).clicked() { want = Want::Add } tools(ui) });
        if rows.len() > 7 { controls::toolbar(ui, |ui| { controls::search(ui, &mut self.table.filter, "Find", 0.0); }); }
        let cols = [Column::new("name", "Name", 130.0).grow(), Column::new("second", w.second, 96.0)];
        let none = format!("No {} yet.", w.one);
        let out = self.table.view(&cols[..if w.second.is_empty() { 1 } else { 2 }], rows.len(), |r| i(&rows[r], "id")).single().empty(&none)
            .icon(|r| (w.icon, if lit(&rows[r]) { None } else { Some(colors().faint) })).text(|r, c| if c == 0 { name(&rows[r]).into() } else { second(&rows[r]) }).show(ui);
        if out.changed { self.fresh() }
        if keys(ui, out.focused) && ui.input(|k| k.key_pressed(Key::Delete)) && let Some(id) = self.table.one() { want = Want::Delete(id) }
        out.menu(|ui, id| {
            if let Some(x) = rows.iter().find(|r| i(r, "id") == id) { let to = self.script(cx, agent, x); if menu::item_with(ui, Icon::AreaProgramming, OPEN, "", None, to.as_ref().err().copied().unwrap_or("")).clicked() && let Ok(m) = to { cx.publish(m) } }
            if w.copies && menu::item(ui, Icon::Duplicate, "Copy...", "").clicked() { want = Want::Copy(id) }
            menu::separator(ui);
            if menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked() { want = Want::Delete(id) }
        });
        want
    }
    /// Where "Open in Programming" goes: to the script of the thing itself, the first that has lines; for a thing without
    /// events to the first line that uses it.
    fn script(&self, cx: &mut Cx, agent: i64, x: &Value) -> Result<Msg, &'static str> {
        let id = i(x, "id");
        if let Some(first) = self.own.first() {
            let uses = cx.ops.read::<Value>("agents", "uses", area::json!({ "agent": agent, "id": id })).value;
            let has = |n: &i64| uses.iter().flat_map(|u| list(u, "own_scripts")).any(|o| i(o, "event") == id + n);
            return Ok(Msg::OpenScript { event: EventRef { device: agent, event: id + self.own.iter().find(|n| has(n)).unwrap_or(first), variable: None, title: name(x).into() }, step: None });
        }
        match Along::read(Of::Thing(agent, id), cx) {
            Ok(Some(a)) => a.lines.first().map(|l| Msg::OpenScript { event: EventRef { device: l.device, event: l.event, variable: None, title: l.title.clone() }, step: l.step }).ok_or("No script uses it yet: in Programming, drag it from Device Actions into a script"),
            Ok(None) => Err("Looking for the scripts that use it"),
            Err(_) => Err("The scripts could not be read"),
        }
    }
    /// At the end of a form: the scripts on the events of `x` (what is added to its number, and the words over the
    /// script), and what uses it.
    pub fn does(&self, ui: &mut Ui, cx: &mut Cx, x: &Value, events: &[(i64, &str)], none: &str) {
        let t = Thing { agent: self.agent, id: i(x, "id"), name: name(x), one: "event" };
        ui.add_space(14.0);
        ui.separator();
        ui.add_space(6.0);
        does::below(ui, cx, t, &events.iter().map(|(n, w)| (n + t.id, *w)).collect::<Vec<_>>(), none);
    }
    pub fn one<'a>(&self, rows: &'a [Value]) -> Option<&'a Value> { self.table.one().and_then(|id| rows.iter().find(|r| i(r, "id") == id)) }
    /// The bar over the form: its name, the way to its programming, delete.
    pub fn title(&self, ui: &mut Ui, cx: &mut Cx, agent: i64, x: &Value) -> Want {
        let mut want = Want::Nothing;
        controls::pane_title(ui, name(x), |ui| {
            if controls::named(controls::button_with(ui, Icon::Delete, "Delete", controls::Tone::Quiet, true, ""), &format!("Delete {}", name(x))).clicked() { want = Want::Delete(i(x, "id")) }
            if self.copies && controls::named(controls::button_with(ui, Icon::Duplicate, "Copy", controls::Tone::Quiet, true, ""), &format!("Copy {}", name(x))).clicked() { want = Want::Copy(i(x, "id")) }
            // Without a script yet it leads to the agent in Programming, where the script is made.
            let to = self.script(cx, agent, x);
            let new = to.as_ref().err().copied().unwrap_or("");
            let r = controls::button(ui, Icon::AreaProgramming, OPEN);
            if (if new.is_empty() { r } else { r.on_hover_text(new) }).clicked() { cx.publish(to.unwrap_or(Msg::OpenItem { area: "script", id: agent })) }
        });
        want
    }
}
/// A wake-up has no name of its own: it is called after its room.
fn name(x: &Value) -> &str { if x["name"].is_string() { s(x, "name") } else { s(x, "room") } }
/// The list gets the keys: it has the focus, or nothing has it (right after a dialog closed).
pub fn keys(ui: &Ui, focused: bool) -> bool { focused || ui.memory(|m| m.focused().is_none() && m.top_modal_layer().is_none()) }
/// The name a copy gets: "Hall Light copy", or "Hall Light copy 2" when that is taken. `most`: letters a name can have, 0 for
/// as many as you like.
pub fn free_name<'a>(name: &str, taken: impl IntoIterator<Item = &'a str>, most: usize) -> String {
    let taken: Vec<String> = taken.into_iter().map(|t| t.trim().to_lowercase()).collect();
    (1..).map(|k| {
        let end = if k == 1 { " copy".to_string() } else { format!(" copy {k}") };
        let room = if most == 0 { usize::MAX } else { most.saturating_sub(end.len()) };
        format!("{}{end}", name.chars().take(room).collect::<String>().trim())
    }).find(|n| !taken.contains(&n.to_lowercase())).unwrap_or_default()
}
/// The agent whose driver file has this word in its name, when the project has it.
pub fn agent(cx: &Cx, file: &str) -> Option<i64> { cx.ops.read::<Value>("agents", "list", area::json!({})).value.iter().flat_map(|v| list(v, "agents")).find(|a| s(a, "driver").contains(file)).map(|a| i(a, "id")) }
/// The days of the week in words: "weekdays", "every day", "Mon, Wed". `days` as the ops write them: mon, tue.
pub fn days_text(days: &[&str]) -> String {
    let on: Vec<bool> = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"].iter().map(|d| days.contains(d)).collect();
    match (on[..5].iter().filter(|d| **d).count(), on[5], on[6]) {
        (0, false, false) => "no day".into(), (5, true, true) => "every day".into(), (5, false, false) => "weekdays".into(), (0, true, true) => "weekends".into(),
        _ => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().zip(&on).filter(|d| *d.1).map(|d| *d.0).collect::<Vec<_>>().join(", "),
    }
}
/// Asks for the name of a copy; the op makes it (`copy_of`). `most`: letters a name can have.
pub fn copy(work: &mut Work, rows: &[Value], id: i64, op: &'static str, mut args: Value, most: usize) {
    let Some(x) = rows.iter().find(|x| i(x, "id") == id) else { return };
    let new = free_name(name(x), rows.iter().map(name), most);
    args["copy_of"] = id.into();
    args["name"] = new.clone().into();
    work.name(format!("Copy {}", name(x)), &new, "Copy", "name", Plan::new(op, args, "Copied to {}").then(Then::ShowRow));
}
/// What a question about a delete says when the op keeps what it takes.
pub const BACK: &str = "Undo brings it back, as long as this program stays open.";
/// Asks before something is deleted, and says whether Undo has it afterwards.
pub fn delete(work: &mut Work, agent: i64, x: &Value, lost: &str, op: &'static str, args: Value) {
    let n = name(x);
    let way = if ["announcement_remove", "message_remove", "media_scene_remove", "wake_remove", "service_remove"].contains(&op) { BACK } else { "This cannot be undone." };
    work.gone(format!("Delete {n}?"), format!("{lost} {way}"), "Delete", Of::Thing(agent, i(x, "id")), Plan::new(op, args, format!("Deleted {n}")));
}

pub fn options(list: impl IntoIterator<Item = (String, String)>) -> Kind { Kind::Choice(list.into_iter().collect()) }
pub fn choice(list: &[(&str, &str)]) -> Kind { options(list.iter().map(|(a, b)| (a.to_string(), b.to_string()))) }
pub fn whole(min: i64, max: i64) -> Kind { Kind::Number { min: Some(min as f64), max: Some(max as f64), whole: true } }
pub fn helped(mut p: Prop, help: &str) -> Prop { p.help = help.into(); p }
/// The new value of a changed property, as the ops take it.
pub fn value_of(props: &[Prop], c: &Change) -> Value {
    match props.iter().find(|p| p.key == c.key).map(|p| &p.kind) {
        Some(Kind::Bool) => Value::Bool(c.value == "true"),
        Some(Kind::Number { whole: true, .. }) => c.value.trim().parse::<f64>().map(|n| (n as i64).into()).unwrap_or(Value::Null),
        _ => c.value.clone().into(),
    }
}

/// Something typed that was not taken: it stays in its field, with the reason under it, until it is changed.
#[derive(Default)]
pub struct Refused(Option<(String, String, String)>);
impl Refused {
    pub fn set(&mut self, c: &Change, why: impl Into<String>) { stay_here(); self.0 = Some((c.key.clone(), c.value.clone(), why.into())) }
    pub fn clear(&mut self) { self.0 = None }
    pub fn mark(&self, props: &mut [Prop]) {
        let Some((key, text, why)) = &self.0 else { return };
        let Some(p) = props.iter_mut().find(|p| p.key == *key) else { return };
        // What is typed blind can only be put right when it is seen.
        if matches!(p.kind, Kind::Password(_)) { p.kind = Kind::Text }
        (p.value, p.error) = (text.clone(), why.clone());
    }
}

/// A property grid whose lines can have a small sentence under them, for a name that does not explain itself.
#[derive(Default)]
pub struct Told(std::collections::BTreeMap<String, Props>);
impl Told {
    /// Forget what is being typed (another thing was selected).
    pub fn reset(&mut self) { self.0.clear() }
    /// `says` gives the sentence of a line by its key, empty for most.
    pub fn show<'a>(&mut self, ui: &mut Ui, id: &str, props: &[Prop], says: impl Fn(&str) -> &'a str) -> Option<Change> {
        let split = (ui.available_width().min(720.0) * 0.38).clamp(110.0, 260.0);
        let (mut out, mut from, mut group) = (None, 0, String::new());
        for n in 0..props.len() {
            let text = says(&props[n].key);
            if text.is_empty() && n + 1 < props.len() { continue }
            // The heading stands once, also when a sentence parts the lines under it.
            let mut part = props[from..=n].to_vec();
            for p in part.iter_mut().take_while(|p| p.group == group) { p.group.clear() }
            group = props[n].group.clone();
            from = n + 1;
            let grid = self.0.entry(part[0].key.clone()).or_default();
            ui.push_id(&part[0].key, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if let Some(c) = grid.show(ui, id, &part) { out = Some(c) }
                if !text.is_empty() { under(ui, split, text) }
            });
        }
        out
    }
}
/// A sentence right under a field that begins at `split`.
fn under(ui: &mut Ui, split: f32, text: &str) {
    ui.spacing_mut().interact_size.y = 0.0;
    ui.horizontal(|ui| { ui.add_space(split); small(ui, text) });
    ui.add_space(6.0);
}
/// The same under a [`line`].
pub fn below(ui: &mut Ui, text: &str) { let split = (ui.available_width().min(720.0) * 0.38).clamp(110.0, 260.0); ui.scope(|ui| under(ui, split, text)); }
/// A sentence in small grey type, on as many lines as it needs.
pub fn small(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(egui::RichText::new(text).font(kit::theme::small()).color(colors().muted)).wrap()); }

/// In the row of buttons of a window: why its main button is off. A grey button alone does not say it. A long one takes
/// a second line, so the window keeps its width. As long as it stands there Enter does nothing, so the cursor stays in the field.
pub fn why(ui: &mut Ui, why: &str) { if !why.is_empty() { stay_here(); ui.add_space(6.0); ui.add(egui::Label::new(egui::RichText::new(why).font(kit::theme::small()).color(colors().warn)).wrap()); } }

/// What was done to one of the chosen rooms or screens.
#[derive(PartialEq, Debug)]
pub enum Edit { Volume(i64, Option<i64>), Remove(i64), Add(i64) }
/// The chosen rooms or screens beside their label, each with its volume when `loud`, and a field to add one more.
/// `none`: what to say when there is nothing to choose.
#[allow(clippy::too_many_arguments)]
pub fn chosen(ui: &mut Ui, title: &str, icon: Icon, rows: &[Value], loud: bool, more: &[pickers::Item], add: &str, none: &str) -> Option<Edit> {
    let mut out = None;
    // In a narrow pane they stand under their label: beside it no room is left for the names.
    let low = ui.available_width() < 460.0;
    ui.push_id(title, |ui| ui.with_layout(if low { egui::Layout::top_down(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) }, |ui| {
        label(ui, title);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            let wide = ui.available_width();
            let room = wide - if loud { 170.0 } else { 64.0 };
            for r in rows {
                let (id, name) = (i(r, "id"), s(r, "name"));
                ui.push_id(id, |ui| ui.horizontal(|ui| {
                    icon.show(ui);
                    cell(ui, name, room.clamp(80.0, 204.0));
                    if loud {
                        let now = r["volume"].as_i64().map(|v| v.to_string()).unwrap_or_default();
                        if let Some(t) = controls::typed(ui, &format!("Volume in {name}"), &now, "As it is", 76.0) {
                            match t.trim() { "" => out = Some(Edit::Volume(id, None)), t => match t.trim_end_matches('%').trim().parse::<i64>() { Ok(v) if (0..=100).contains(&v) => out = Some(Edit::Volume(id, Some(v))), _ => wrong(ui.ctx(), "A volume goes from 0 to 100. Leave it empty for as loud as the room is.") } }
                        }
                        controls::hint(ui, "%");
                    }
                    if controls::icon_button(ui, Icon::Close, &format!("Take {name} out")).clicked() { out = Some(Edit::Remove(id)) }
                }));
            }
            let left: Vec<pickers::Item> = more.iter().filter(|m| !rows.iter().any(|r| i(r, "id") == m.id)).cloned().collect();
            let mut one = None;
            if left.is_empty() { if rows.is_empty() { ui.horizontal(|ui| { ui.set_min_height(kit::sizes().control); controls::hint(ui, none) }); } }
            else if pickers::pick(ui, title, &mut one, &left, add, wide.min(236.0)) && let Some(id) = one { out = Some(Edit::Add(id)) }
            ui.add_space(4.0);
        });
    }));
    out
}

/// A field with room for several lines that gives its text once, when it is left. Enter makes a new line.
pub fn typed_lines(ui: &mut Ui, name: &str, now: &str, hint: &str, rows: usize) -> Option<String> {
    let me = ui.scope_id().with(("typed", name));
    let mut t: String = ui.data(|d| d.get_temp(me)).unwrap_or_else(|| now.to_string());
    let r = ui.add(egui::TextEdit::multiline(&mut t).font(kit::theme::body()).desired_rows(rows).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(9, 7)).hint_text(egui::RichText::new(hint).color(colors().faint)));
    finished(ui, me, &controls::named(r, name), t, now)
}
fn finished(ui: &Ui, me: egui::Id, r: &egui::Response, t: String, now: &str) -> Option<String> {
    if r.has_focus() { ui.data_mut(|d| d.insert_temp(me, t)); return None }
    if !r.lost_focus() { return None }
    ui.data_mut(|d| d.remove::<String>(me));
    (t != now && !ui.input(|k| k.key_pressed(Key::Escape))).then_some(t)
}
/// The name of a line of a form, as wide as in a property grid.
fn label(ui: &mut Ui, text: &str) {
    let split = (ui.available_width().min(720.0) * 0.38).clamp(110.0, 260.0);
    let mut job = egui::text::LayoutJob::simple(text.into(), kit::theme::body(), colors().muted, split - 10.0);
    job.wrap.max_rows = 2;
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(split - ui.spacing().item_spacing.x, (kit::sizes().control + 8.0).max(g.size().y + 8.0)), egui::Sense::hover());
    ui.painter().galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, colors().muted);
}
/// One line of a form with something of its own in it.
pub fn line(ui: &mut Ui, text: &str, add: impl FnOnce(&mut Ui)) { ui.horizontal(|ui| { label(ui, text); add(ui) }); }
/// The days of the week, more than one. Answers the new list; the last one stays.
pub fn days_line(ui: &mut Ui, title: &str, now: &[&str], none: &str) -> Option<Vec<&'static str>> {
    const DAYS: [(&str, &str); 7] = [("sun", "Sun"), ("mon", "Mon"), ("tue", "Tue"), ("wed", "Wed"), ("thu", "Thu"), ("fri", "Fri"), ("sat", "Sat")];
    let mut out = None;
    line(ui, title, |ui| { ui.horizontal_wrapped(|ui| for (k, t) in DAYS {
        if controls::chip(ui, t, now.contains(&k)).clicked() { out = Some(DAYS.iter().map(|d| d.0).filter(|d| (*d == k) != now.contains(d)).collect::<Vec<_>>()) }
    }); });
    if out.as_ref().is_some_and(Vec::is_empty) { kit::toast::error(ui.ctx(), none); return None }
    out
}
/// A remark at the end of a line, cut off when there is no room for it.
pub fn aside(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(egui::RichText::new(text).font(kit::theme::small()).color(colors().muted)).truncate()); }
/// A text in a column of its own, cut off when it is too long.
pub fn cell(ui: &mut Ui, text: &str, width: f32) {
    ui.allocate_ui_with_layout(vec2(width, kit::sizes().control), egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.set_min_width(width); ui.add(egui::Label::new(text).truncate()); });
}

thread_local! { static STAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// What was typed is wrong: after Enter the cursor goes back into its field (see [`Keys`]).
pub fn stay_here() { STAY.set(true) }
/// Says why something typed was not taken, and the cursor stays where it was typed.
pub fn wrong(ctx: &egui::Context, why: impl Into<String>) { stay_here(); kit::toast::error(ctx, why.into()) }
/// Looks after Enter for the whole page. A list closes when Enter picks in it: egui closes one only for a click, and a
/// second Enter would pick the row under the mark. And the cursor stays in a field whose text was not taken.
#[derive(Default)]
pub struct Keys { /** What had the keyboard before a list opened. */ before: Option<egui::Id> }
pub struct Pressed { list: bool, field: Option<egui::Id> }
impl Keys {
    /// Before the page is drawn.
    pub fn look(&mut self, ctx: &egui::Context) -> Pressed {
        STAY.set(false);
        let (enter, open, has) = (ctx.input(|k| k.key_pressed(Key::Enter)), egui::Popup::is_any_open(ctx), ctx.memory(|m| m.focused()));
        if !open { self.before = has }
        // A list with a field to search in takes Enter there and closes by itself.
        let field = has.filter(|f| egui::text_edit::TextEditState::load(ctx, *f).is_some());
        Pressed { list: enter && open && field.is_none(), field: field.filter(|_| enter) }
    }
    /// After the page and its windows.
    pub fn done(&mut self, ctx: &egui::Context, was: Pressed) {
        if was.list && egui::Popup::is_any_open(ctx) {
            egui::Popup::close_all(ctx);
            if let Some(b) = self.before { ctx.memory_mut(|m| m.request_focus(b)) }
        }
        if let Some(f) = was.field && STAY.take() { ctx.memory_mut(|m| m.request_focus(f)) }
    }
}
/// A field that Tab came into has its text selected, so that typing replaces it.
pub fn tabbed(r: egui::Response, len: usize) -> egui::Response {
    if r.gained_focus() && r.ctx.input(|k| k.key_pressed(Key::Tab) || !k.pointer.any_pressed() && !k.pointer.any_released() && !k.key_pressed(Key::Enter)) {
        let mut st = egui::text_edit::TextEditState::load(&r.ctx, r.id).unwrap_or_default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(len))));
        st.store(&r.ctx, r.id);
    }
    r
}

/// A window of this page. `buttons` is told when Enter was pressed for the main button. Not while a list is open: Enter
/// picks in it then. Not on another button either: there it presses that one.
pub fn window(ctx: &egui::Context, title: &str, width: f32, body: impl FnOnce(&mut Ui), buttons: impl FnOnce(&mut Ui, bool)) -> bool {
    // Asked before the window is drawn: a field gives the focus away on Enter, and a list closes.
    let field = ctx.memory(|m| m.focused()).is_none_or(|f| egui::text_edit::TextEditState::load(ctx, f).is_some());
    let enter = field && !egui::Popup::is_any_open(ctx) && ctx.input(|k| k.key_pressed(Key::Enter));
    kit::dialog::show(ctx, title, width, body, |ui| buttons(ui, enter))
}

/// A small dialog: one of these.
pub struct Choose { pub title: &'static str, pub hint: &'static str, pub about: String, pub items: Vec<pickers::Item>, pub one: Option<i64> }
impl Choose {
    pub fn show(slot: &mut Option<Choose>, cx: &Cx) -> Option<i64> {
        let c = slot.as_mut()?;
        let (mut yes, mut no, mut one) = (false, false, c.one);
        let open = window(cx.ctx, c.title, 420.0, |ui| {
            pickers::pick(ui, c.title, &mut one, &c.items, c.hint, 0.0);
            if !c.about.is_empty() { ui.add_space(4.0); controls::hint(ui, &c.about); }
        }, |ui, enter| {
            // Enter in the list picks; once something is picked it says yes.
            yes = controls::button_with(ui, Icon::Add, "Add", controls::Tone::Primary, c.one.is_some(), c.hint).clicked() || enter && c.one.is_some();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        c.one = one;
        if yes || no || !open { *slot = None }
        one.filter(|_| yes)
    }
}
