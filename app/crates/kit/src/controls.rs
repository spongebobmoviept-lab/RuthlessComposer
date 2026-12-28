//! Buttons, bars, fields and the other small pieces.
use crate::icon::Icon;
use crate::theme::{body, body_medium, colors, medium, semibold, sizes, small};
use egui::{Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone { #[default] Normal, Primary, Danger, Quiet }

/// The button. `button(ui, Icon::Add, "Add room")`; an empty icon or text leaves that part out.
pub fn button(ui: &mut Ui, icon: Icon, text: &str) -> Response { button_with(ui, icon, text, Tone::Normal, true, "") }
/// The one main action of a page or dialog.
pub fn primary(ui: &mut Ui, icon: Icon, text: &str) -> Response { button_with(ui, icon, text, Tone::Primary, true, "") }
/// Removes or overwrites something. Ask first, see [`crate::dialog::Ask`].
pub fn danger(ui: &mut Ui, icon: Icon, text: &str) -> Response { button_with(ui, icon, text, Tone::Danger, true, "") }
/// Every choice. When `on` is false, `why` is the tooltip that says why it cannot be pressed.
pub fn button_with(ui: &mut Ui, icon: Icon, text: &str, tone: Tone, on: bool, why: &str) -> Response {
    if !TIGHT.get() || icon == Icon::None || text.is_empty() { return whole_button(ui, icon, text, tone, on, why) }
    let words = ui.painter().layout_no_wrap(text.to_string(), body_medium(), colors().text).size().x;
    SPARED.set(SPARED.get() + words + 28.0 - (sizes().control - sizes().icon));
    let r = named(whole_button(ui, icon, "", tone, on, ""), text);
    if on { r.on_hover_text(text) } else { r.on_disabled_hover_text(if why.is_empty() { text.to_string() } else { format!("{text}\n{why}") }) }
}
fn whole_button(ui: &mut Ui, icon: Icon, text: &str, tone: Tone, on: bool, why: &str) -> Response {
    let (c, z) = (colors(), sizes());
    let (fill, line, ink, hot) = match tone {
        Tone::Normal => (c.hover, c.line_strong, c.text, c.press),
        Tone::Primary => (c.accent, c.accent, c.on_accent, c.accent_hover),
        Tone::Danger => (c.danger_soft, c.danger.gamma_multiply(0.7), c.danger, c.danger_soft),
        Tone::Quiet => match on_title() { Some(k) => (Color32::TRANSPARENT, Color32::TRANSPARENT, k, Color32::from_black_alpha(34)), None => (Color32::TRANSPARENT, Color32::TRANSPARENT, c.text, c.hover) },
    };
    let ink = if on { ink } else { match on_title().filter(|_| tone == Tone::Quiet) { Some(k) => k.gamma_multiply(0.5), None => c.faint } };
    let label = ui.painter().layout_no_wrap(text.to_string(), body_medium(), ink);
    let has = icon != Icon::None;
    let pad = if text.is_empty() { (z.control - z.icon) / 2.0 } else { 11.0 };
    let w = pad * 2.0 + label.size().x + if has { z.icon + if text.is_empty() { 0.0 } else { 6.0 } } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(w, z.control), if on { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, if text.is_empty() { icon.key() } else { text }));
    if ui.is_rect_visible(r) {
        let fill = if !on { if tone == Tone::Quiet { fill } else { c.raised } } else if resp.is_pointer_button_down_on() { if tone == Tone::Normal || tone == Tone::Quiet { c.press } else { fill } } else if resp.hovered() { hot } else { fill };
        ui.painter().rect(r, CornerRadius::same(5), fill, Stroke::new(1.0, if on { line } else if tone == Tone::Quiet { line } else { c.line }), StrokeKind::Inside);
        if resp.has_focus() { ui.painter().rect_stroke(r.expand(2.0), CornerRadius::same(7), Stroke::new(1.5, c.focus), StrokeKind::Inside); }
        let mut x = r.left() + pad;
        if has { icon.paint(ui.painter(), egui::pos2(x + z.icon / 2.0, r.center().y), z.icon, ink); x += z.icon + 6.0 }
        ui.painter().galley(egui::pos2(x, r.center().y - label.size().y / 2.0), label, ink);
    }
    if on { return crate::keys::button(resp, text, "") }
    // Switched off it only says why: a hint for what it does, added by the caller, would lie on top of that.
    let mut resp = resp;
    resp.flags.remove(egui::response::Flags::ENABLED);
    if why.is_empty() { resp } else { resp.on_disabled_hover_text(why) }
}
/// A button that is only an icon. The tooltip is also its name for screen readers and tests.
pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str) -> Response { icon_only(ui, icon, tip, None) }
/// The same, that can be on.
pub fn icon_toggle(ui: &mut Ui, icon: Icon, tip: &str, on: bool) -> Response { icon_only(ui, icon, tip, Some(on)) }
/// `state`: only for one that switches something. A screen reader calls every button with a state a checkbox.
fn icon_only(ui: &mut Ui, icon: Icon, tip: &str, state: Option<bool>) -> Response {
    let on = state == Some(true);
    let (c, z) = (colors(), sizes());
    let enabled = ui.is_enabled();
    let (r, resp) = ui.allocate_exact_size(vec2(z.control, z.control), Sense::click());
    resp.widget_info(|| match state { Some(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, tip), None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip) });
    let own = on_title();
    let fill = if own.is_some() { Color32::from_black_alpha(if on || resp.is_pointer_button_down_on() { 60 } else if resp.hovered() { 34 } else { 0 }) } else if on { c.accent_soft } else if resp.is_pointer_button_down_on() { c.press } else if resp.hovered() { c.hover } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(r, CornerRadius::same(5), fill);
    if resp.has_focus() { ui.painter().rect_stroke(r, CornerRadius::same(5), Stroke::new(1.5, c.focus), StrokeKind::Inside); }
    icon.paint(ui.painter(), r.center(), z.icon, if let Some(k) = own { if enabled { k } else { k.gamma_multiply(0.5) } } else if on { c.accent_hover } else if resp.hovered() { c.strong } else { c.muted });
    crate::keys::button(resp, tip, tip)
}

thread_local! {
    /// The tools of a pane title are being drawn: what has no ground of its own takes the ink of the title bar there.
    static TITLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// There is no room for the words of these tools and the title: only their pictures are drawn. `SPARED`: how much that gave.
    static TIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SPARED: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    static LIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// The ink of a title bar that is not like the other bars, while its tools are drawn.
fn on_title() -> Option<Color32> { let c = colors(); (TITLE.get() && c.title != c.raised).then_some(c.title_text) }
/// What is drawn in a selected row stands on its colour: quiet text would hardly be read there.
pub(crate) fn in_lit_row<T>(lit: bool, f: impl FnOnce() -> T) -> T { let was = LIT.replace(lit); let r = f(); LIT.set(was); r }

/// The title of a pane with its tools at the right: `pane_title(ui, "Properties", |ui| { .. })`.
/// Tools are added from the right edge inwards. Where they leave the title no room to be read, they show only their pictures.
pub fn pane_title(ui: &mut Ui, text: &str, tools: impl FnOnce(&mut Ui)) {
    let (c, z) = (colors(), sizes());
    let r = bar_rect(ui);
    ui.painter().rect_filled(r, CornerRadius::ZERO, c.title);
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, c.line));
    let mut u = ui.new_child(UiBuilder::new().id_salt(("title", text)).max_rect(r.shrink2(vec2(z.pad, 0.0))).layout(Layout::right_to_left(Align::Center)));
    // The tools take their room first: a long title is cut with dots, never hidden behind them.
    let gap = std::mem::replace(&mut u.spacing_mut().item_spacing.x, 3.0);
    let me = u.scope_id().with("title_tight");
    let tight = ui.data(|d| d.get_temp::<bool>(me)).unwrap_or(false);
    let wants = ui.painter().layout_no_wrap(text.to_string(), FontId::new(z.font + 0.5, semibold()), c.title_text).size().x.min(100.0);
    TITLE.set(true);
    TIGHT.set(tight);
    SPARED.set(0.0);
    if let Some(k) = on_title() { u.visuals_mut().override_text_color = Some(k) }
    tools(&mut u);
    TITLE.set(false);
    TIGHT.set(false);
    let short = !text.is_empty() && u.available_width() - gap - SPARED.get() < wants;
    if short != tight { ui.data_mut(|d| d.insert_temp(me, short)); ui.ctx().request_discard("the tools of a title give way") }
    u.add_space(gap);
    // Like the names of tabs: the letters get a little smaller before dots take their place.
    let whole = ui.painter().layout_no_wrap(text.to_string(), FontId::new(z.font + 0.5, semibold()), c.title_text).size().x;
    let small = ((u.available_width() - 1.0) / whole.max(1.0)).clamp(crate::tabs::SMALLEST, 1.0);
    u.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(text).font(FontId::new((z.font + 0.5) * small, semibold())).color(c.title_text)).truncate()));
}
/// What a row of controls needs in one line, seen in this much room. In other room it is looked at again: many rows
/// arrange themselves by the room they have. So it is when what is in the row changes.
#[derive(Clone, Copy, Default)]
struct Line { room: f32, need: f32, wrapped: Option<egui::Vec2> }
fn goes_on(ui: &Ui, me: egui::Id, room: f32) -> bool { ui.data(|d| d.get_temp::<Line>(me)).is_some_and(|l| (l.room - room).abs() < 0.5 && l.need > room + 0.5) }
fn seen(ui: &Ui, me: egui::Id, room: f32, wrap: bool, got: egui::Vec2) {
    if !wrap {
        ui.data_mut(|d| d.insert_temp(me, Line { room, need: got.x, wrapped: None }));
        if got.x > room + 0.5 { ui.ctx().request_discard("a row goes on in a second line") }
        return;
    }
    let Some(l) = ui.data(|d| d.get_temp::<Line>(me)) else { return };
    match l.wrapped {
        None => { ui.data_mut(|d| d.insert_temp(me, Line { wrapped: Some(got), ..l })); }
        Some(was) if (was - got).length() > 0.5 => { ui.data_mut(|d| d.remove_temp::<Line>(me)); ui.ctx().request_repaint() }
        _ => {}
    }
}
/// A row of tools under a title. What does not fit into one line goes on in a second one, so that nothing is cut off at
/// the right. A bar in a place of its own that is only one line high stays one line.
pub fn toolbar(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let (c, z) = (colors(), sizes());
    let room = ui.available_rect_before_wrap();
    let one = Rect::from_min_size(room.min, vec2(room.width(), z.bar));
    let inner = one.shrink2(vec2(z.pad.min(8.0), 0.0));
    let edge = (z.bar - z.control) / 2.0;
    let me = ui.next_auto_id().with("toolbar_need");
    let tall = room.height() >= 2.0 * z.bar;
    let wrap = tall && goes_on(ui, me, inner.width());
    // One line high also when it wraps: everything is set in the middle of that, and the next lines make it higher.
    let place = if wrap { inner.shrink2(vec2(0.0, edge)) } else { inner };
    let mut u = ui.new_child(UiBuilder::new().id_salt("toolbar").max_rect(place).layout(Layout::left_to_right(Align::Center).with_main_wrap(wrap)));
    u.spacing_mut().item_spacing.x = 5.0;
    if wrap { u.spacing_mut().item_spacing.y = 5.0; u.set_row_height(z.control) }
    add(&mut u);
    let got = u.min_rect();
    if tall { seen(ui, me, inner.width(), wrap, vec2(got.right() - inner.left(), got.height())) }
    let r = Rect::from_min_size(one.min, vec2(one.width(), if wrap { (got.bottom() + edge - one.top()).max(z.bar) } else { z.bar }));
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, c.line));
    if got.right() > inner.right() + 0.5 || got.left() < inner.left() - 0.5 {
        let n = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| { let v = d.get_temp_mut_or_default::<(u64, Vec<(Rect, Rect)>)>(egui::Id::unique("kit_cut")); if v.0 != n { *v = (n, vec![]) } v.1.push((got, inner)) });
    }
    bar_end(ui, r);
}
/// The rows of tools that did not have the room they need in the last picture, each with the room it had. For tests.
pub fn cut(ctx: &egui::Context) -> Vec<(Rect, Rect)> {
    let n = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64, Vec<(Rect, Rect)>)>(egui::Id::unique("kit_cut"))).filter(|v| v.0 + 1 >= n).map(|v| v.1).unwrap_or_default()
}
/// In a row that wraps: something this wide begins in the next line when the rest of this one is too short for it.
/// Buttons and texts do that by themselves; what is put together from several pieces says how wide it is.
pub fn keep_whole(ui: &mut Ui, w: f32) {
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < w && ui.cursor().left() > ui.max_rect().left() + 1.0 { ui.end_row(); ui.set_row_height(sizes().control) }
}
/// What stands at the right end of a [`toolbar`], added from the edge inwards. When the row has no room for it any more, it goes
/// into the next line as a whole: it never lies on what stands before it.
pub fn at_end<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let me = ui.next_auto_id().with("at_end");
    keep_whole(ui, ui.data(|d| d.get_temp::<f32>(me)).unwrap_or(0.0));
    let room = ui.available_size_before_wrap().x;
    let out = ui.allocate_ui_with_layout(vec2(room.max(0.0), sizes().control), Layout::right_to_left(Align::Center), |ui| { let r = add(ui); (r, ui.max_rect().right() - ui.min_rect().left()) }).inner;
    let need = out.1 + 6.0;
    ui.data_mut(|d| d.insert_temp(me, need));
    // The row learns that this does not fit.
    if need > room && !ui.layout().main_wrap() { ui.add_space(need - room.max(0.0)) }
    out.0
}
/// A width somebody asked for, never more than a line of a row that wraps has.
fn in_line(ui: &Ui, w: f32) -> f32 { if ui.layout().main_wrap() { w.min(ui.available_width()) } else { w } }
fn bar_rect(ui: &mut Ui) -> Rect {
    let r = ui.available_rect_before_wrap();
    let r = Rect::from_min_size(r.min, vec2(r.width(), sizes().bar));
    bar_end(ui, r);
    r
}
fn bar_end(ui: &mut Ui, r: Rect) {
    ui.advance_cursor_after_rect(r);
    // Bars touch what is under them.
    ui.add_space(-ui.spacing().item_spacing.y);
}
/// Space inside a pane, around forms.
pub fn padded<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R { Frame::new().inner_margin(Margin::same(sizes().pad as i8)).show(ui, add).inner }
/// A box around things that belong together, with a heading.
pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (c, z) = (colors(), sizes());
    if !title.is_empty() { heading(ui, title) }
    Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(7)).inner_margin(Margin::same(z.pad as i8)).show(ui, |ui| { ui.set_min_width(ui.available_width()); add(ui) }).inner
}
/// A small heading above a group.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).font(FontId::new(sizes().font, semibold())).color(colors().strong));
}
/// Quiet text: explanations, units, counts.
pub fn hint(ui: &mut Ui, text: &str) -> Response { ui.label(RichText::new(text).font(small()).color(if LIT.get() { colors().select_text } else { on_title().unwrap_or(colors().muted) })) }
/// Text the user may select and copy.
pub fn value(ui: &mut Ui, text: &str) -> Response { ui.add(egui::Label::new(text).selectable(true).wrap()) }
/// Fixed-width text the user may select and copy.
pub fn code(ui: &mut Ui, text: &str) -> Response { ui.add(egui::Label::new(RichText::new(text).font(crate::theme::mono())).selectable(true).wrap()) }

/// A text that has no more room than this: the end gives way to dots. Say the whole one when the pointer rests on it.
pub fn shortened(ui: &Ui, text: &str, font: FontId, room: f32) -> String {
    let wide = |t: &str| ui.painter().layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x;
    if wide(text) <= room { return text.into() }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let fits = ends.partition_point(|&i| wide(&format!("{}...", text[..i].trim_end())) <= room);
    format!("{}...", text[..ends[fits.saturating_sub(1)]].trim_end())
}

/// A coloured tag.
pub fn badge(ui: &mut Ui, text: &str, ink: Color32) -> Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::new(sizes().small, medium()), ink);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(14.0, 5.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(10), ink.gamma_multiply(0.16));
    ui.painter().galley(r.center() - g.size() / 2.0, g, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    resp
}

/// A one-line text field. Width 0 takes what is left.
pub fn field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let w = in_line(ui, if width <= 0.0 { ui.available_width() } else { width });
    let r = ui.add_sized(vec2(w, sizes().control), TextEdit::singleline(text).hint_text(RichText::new(hint).color(colors().faint)).margin(Margin::symmetric(8, 3)).align(Align2::LEFT_CENTER).desired_width(w - 16.0));
    named(r, hint)
}
/// A field that gives its text once, when it is finished: with Enter, or when somebody goes on to something else.
/// Escape leaves it as it was. `now` is the value it has.
pub fn typed(ui: &mut Ui, name: &str, now: &str, hint: &str, width: f32) -> Option<String> {
    let me = ui.scope_id().with(("typed", name));
    let mut t: String = ui.data(|d| d.get_temp(me)).unwrap_or_else(|| now.to_string());
    let r = named(field(ui, &mut t, hint, width), name);
    if r.has_focus() { ui.data_mut(|d| d.insert_temp(me, t)); return None }
    if !r.lost_focus() { return None }
    ui.data_mut(|d| d.remove::<String>(me));
    (t != now && !ui.input(|k| k.key_pressed(egui::Key::Escape))).then_some(t)
}
/// The same with room for a sentence or two. Enter finishes it here as well.
pub fn typed_lines(ui: &mut Ui, name: &str, now: &str, hint: &str, rows: usize) -> Option<String> {
    let me = ui.scope_id().with(("typed", name));
    let mut t: String = ui.data(|d| d.get_temp(me)).unwrap_or_else(|| now.to_string());
    let edit = TextEdit::multiline(&mut t).font(body()).desired_rows(rows).desired_width(f32::INFINITY).margin(Margin::symmetric(8, 6)).return_key(None).hint_text(RichText::new(hint).color(colors().faint));
    let r = named(ui.add(edit), name);
    if r.has_focus() {
        if ui.input(|k| k.key_pressed(egui::Key::Enter)) { r.surrender_focus() }
        ui.data_mut(|d| d.insert_temp(me, t));
        return None;
    }
    if !r.lost_focus() { return None }
    ui.data_mut(|d| d.remove::<String>(me));
    (t != now && !ui.input(|k| k.key_pressed(egui::Key::Escape))).then_some(t)
}
/// Room for several lines of text. Enter makes a new line.
pub fn lines(ui: &mut Ui, text: &mut String, name: &str, hint: &str, rows: usize) -> Response {
    let r = ui.add(TextEdit::multiline(text).font(body()).desired_rows(rows).desired_width(f32::INFINITY).margin(Margin::symmetric(11, 9)).hint_text(RichText::new(hint).color(colors().faint)));
    named(r, name)
}
/// Give a widget a name for screen readers, tests and the click-through tool (fields get their hint).
pub fn named(r: Response, name: &str) -> Response { if !name.is_empty() { r.ctx.accesskit_node_builder(r.id, |b| b.set_label(name)); } r }
/// A slider whose rail can be seen: egui draws it in the colour of a button, which is almost that of the page.
pub fn slider(ui: &mut Ui, s: egui::Slider<'_>) -> Response { ui.scope(|ui| { ui.visuals_mut().widgets.inactive.bg_fill = colors().line_strong; ui.add(s) }).inner }
/// A field for a password: dots, and never in the log.
pub fn password(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let w = in_line(ui, if width <= 0.0 { ui.available_width() } else { width });
    let r = ui.add_sized(vec2(w, sizes().control), TextEdit::singleline(text).password(true).hint_text(RichText::new(hint).color(colors().faint)).margin(Margin::symmetric(8, 3)).align(Align2::LEFT_CENTER).desired_width(w - 16.0));
    named(r, hint)
}
/// Put the cursor into a field when its page opens, for pages where typing is the first step.
pub fn start_here(r: Response) -> Response {
    let (now, id) = (r.ctx.cumulative_pass_nr(), r.id.with("start here"));
    let before: Option<(u64, bool)> = r.ctx.data(|d| d.get_temp(id));
    // Not drawn a moment ago: the page has just opened. Or it was gone for a blink, while something was read again, and took the cursor with it.
    if before.is_none_or(|(last, had)| now > last + 2 || had && now > last + 1) { r.request_focus() }
    let has = r.ctx.memory(|m| m.has_focus(r.id));
    r.ctx.data_mut(|d| d.insert_temp(id, (now, has)));
    r
}
/// The search field: a magnifier, a clear button, Esc empties it.
pub fn search(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let (c, z) = (colors(), sizes());
    let w = in_line(ui, if width <= 0.0 { ui.available_width() } else { width });
    let (r, _) = ui.allocate_exact_size(vec2(w, z.control), Sense::hover());
    let mut resp = ui.put(r, TextEdit::singleline(text).hint_text(RichText::new(hint).color(c.faint)).margin(Margin { left: 28, right: 26, top: 3, bottom: 3 }).align(Align2::LEFT_CENTER).desired_width(w - 54.0).min_size(r.size()));
    resp = named(resp, hint);
    Icon::Search.paint(ui.painter(), egui::pos2(r.left() + 15.0, r.center().y), 14.0, if resp.has_focus() { c.accent_hover } else { c.muted });
    if !text.is_empty() {
        let b = ui.interact(Rect::from_center_size(egui::pos2(r.right() - 14.0, r.center().y), vec2(20.0, 20.0)), resp.id.with("clear"), Sense::click());
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Clear search"));
        Icon::Close.paint(ui.painter(), b.rect.center(), 12.0, if b.hovered() { c.strong } else { c.muted });
        if b.clicked() || (resp.has_focus() || resp.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) { text.clear(); resp.mark_changed() }
    }
    resp
}
/// A drop-down over a short list. Returns true when another one was picked.
/// `name` is what it is for ("Theme"); it is also its id.
pub fn choice<T: PartialEq + Clone>(ui: &mut Ui, name: &str, value: &mut T, options: &[(T, &str)], width: f32) -> bool {
    let now = options.iter().find(|(v, _)| v == value).map_or("", |(_, s)| s);
    let mut changed = false;
    let armed = ui.scope_id().with(("choice_arm", name));
    let mut ran = false;
    let width = in_line(ui, if width <= 0.0 { ui.available_width() } else { width });
    keep_whole(ui, width);
    let r = egui::ComboBox::from_id_salt(egui::IdSalt::new(name)).selected_text(now).width(width).icon(|ui, r, _, _| crate::Icon::Collapse.paint(ui.painter(), r.center(), 11.0, colors().muted)).truncate().show_ui(ui, |ui| {
        // On the first open the current row takes focus, so the first ArrowDown moves to the next row instead of landing on the one already chosen.
        ran = true;
        let just_opened = ui.data_mut(|d| !d.get_temp::<bool>(armed).unwrap_or(false));
        ui.data_mut(|d| d.insert_temp(armed, true));
        for (v, s) in options {
            let resp = ui.selectable_label(v == value, *s);
            if just_opened && v == value { resp.request_focus(); }
            if resp.clicked() && v != value { *value = v.clone(); changed = true }
        }
    }).response;
    if !ran { ui.data_mut(|d| d.insert_temp(armed, false)); } // list closed: re-arm for the next open
    // A choice that does not fit into the closed list is told when the pointer rests on it.
    let long = ui.painter().layout_no_wrap(now.to_string(), body(), colors().text).size().x > r.rect.width() - 34.0;
    let r = named(r, name);
    if long && !egui::Popup::is_any_open(ui.ctx()) { r.on_hover_text(now); }
    changed
}
/// On or off.
pub fn switch(ui: &mut Ui, on: &mut bool, text: &str) -> Response { switch_named(ui, on, text, text) }
/// The text stands somewhere else (a property grid): `name` is what it is called.
pub fn switch_named(ui: &mut Ui, on: &mut bool, text: &str, name: &str) -> Response {
    let (c, z) = (colors(), sizes());
    let g = ui.painter().layout_no_wrap(text.to_string(), body(), if ui.is_enabled() { on_title().unwrap_or(c.text) } else { c.faint });
    let (r, mut resp) = ui.allocate_exact_size(vec2(34.0 + if text.is_empty() { 0.0 } else { g.size().x + 9.0 }, z.control), Sense::click());
    if resp.clicked() { *on = !*on; resp.mark_changed() }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, name));
    let t = ui.ctx().animate_bool(resp.id, *on);
    let track = Rect::from_min_size(egui::pos2(r.left(), r.center().y - 9.0), vec2(34.0, 18.0));
    ui.painter().rect(track, CornerRadius::same(9), c.press.lerp_to_gamma(c.accent, t), Stroke::new(1.0, if resp.has_focus() { c.focus } else if *on { c.accent } else { c.line_strong }), StrokeKind::Inside);
    ui.painter().circle_filled(egui::pos2(track.left() + 9.0 + 16.0 * t, track.center().y), 6.0, c.strong.lerp_to_gamma(c.on_accent, t));
    ui.painter().galley(egui::pos2(track.right() + 9.0, r.center().y - g.size().y / 2.0), g, c.text);
    resp
}
/// Two or more choices next to each other; for views (List, Day, Week).
pub fn segments<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let (c, z) = (colors(), sizes());
    let mut changed = false;
    let want: Vec<f32> = options.iter().map(|(_, s)| ui.painter().layout_no_wrap(s.to_string(), body_medium(), c.text).size().x + 22.0).collect();
    // Wider than a whole line: the longest ones are shortened, and tell their name when the pointer rests on them.
    let all = in_line(ui, want.iter().sum());
    keep_whole(ui, all);
    // Never less than nothing: in a large zoom a pane can be narrower than its own edges.
    let most = widest(&want, all).max(24.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, (v, s)) in options.iter().enumerate() {
            let on = v == value;
            let g = ui.painter().layout_job(crate::tree::marked(s, "", body_medium(), if on { c.on_accent } else { c.text }, if want[i] > most { most - 12.0 } else { f32::INFINITY }));
            let (r, resp) = ui.allocate_exact_size(vec2(want[i].min(most), z.control), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *s));
            let k = |yes| if yes { 5 } else { 0 };
            let round = CornerRadius { nw: k(i == 0), sw: k(i == 0), ne: k(i + 1 == options.len()), se: k(i + 1 == options.len()) };
            ui.painter().rect(r, round, if on { c.accent } else if resp.hovered() { c.press } else { c.hover }, Stroke::new(1.0, if on { c.accent } else { c.line_strong }), StrokeKind::Inside);
            let short = g.elided;
            ui.painter().galley(r.center() - g.size() / 2.0, g, c.text);
            if resp.clicked() && !on { *value = v.clone(); changed = true }
            if short { resp.on_hover_text(*s); }
        }
    });
    changed
}
/// How wide the widest may be, so that all together are not wider than `room`: the short ones stay as they are.
fn widest(want: &[f32], room: f32) -> f32 {
    let mut v = want.to_vec();
    v.sort_by(f32::total_cmp);
    let (mut left, mut n) = (room, v.len());
    for w in v { if w * n as f32 > left + 0.01 { return left / n as f32 } left -= w; n -= 1 }
    f32::INFINITY
}
/// One of several things that can be on at the same time, like the days of a week. With an outline, so that it also looks
/// like something to click while it is off.
pub fn chip(ui: &mut Ui, text: &str, on: bool) -> Response {
    let (c, z) = (colors(), sizes());
    let g = ui.painter().layout_no_wrap(text.to_string(), body_medium(), if on { c.strong } else { c.muted });
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, z.control - 2.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    let line = if resp.has_focus() { c.focus } else if on { c.accent } else { c.line_strong };
    ui.painter().rect(r, CornerRadius::same(12), if on { c.accent_soft } else if resp.hovered() { c.hover } else { Color32::TRANSPARENT }, Stroke::new(1.0, line), StrokeKind::Inside);
    let ink = if on || resp.hovered() { c.strong } else { c.muted };
    ui.painter().galley_with_override_text_color(r.center() - g.size() / 2.0, g, ink);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// Marks the name in front of a control for those who read the window without eyes: the name of the row, not the control.
pub const ROW: &str = "kit.row";
/// A label in front of a control, all labels of a form equally wide. A long one takes a second line. When there is no room
/// for all controls beside each other, they go on in the next line under the first.
pub fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let z = sizes();
    ui.horizontal(|ui| {
        let mut job = egui::text::LayoutJob::simple(label.to_string(), body(), colors().muted, 146.0);
        job.wrap.max_rows = 2;
        let g = ui.painter().layout_job(job);
        let (r, said) = ui.allocate_exact_size(vec2(150.0, z.control.max(g.size().y)), Sense::hover());
        said.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
        ui.ctx().accesskit_node_builder(said.id, |n| n.set_author_id(ROW));
        let cut = g.elided;
        ui.painter().with_clip_rect(r).galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, colors().muted);
        if cut { said.on_hover_text(label); }
        let (me, rest) = (ui.scope_id().with(("row_need", label)), ui.available_width());
        let wrap = goes_on(ui, me, rest);
        let r = ui.scope_builder(UiBuilder::new().id_salt(label).layout(Layout::left_to_right(Align::Center).with_main_wrap(wrap)), add);
        seen(ui, me, rest, wrap, r.response.rect.size());
        r.inner
    }).inner
}
/// A link inside the program.
pub fn link(ui: &mut Ui, text: &str) -> Response { ui.add(Button::new(RichText::new(text).color(on_title().unwrap_or(colors().accent_hover))).frame(false)).on_hover_cursor(egui::CursorIcon::PointingHand) }

/// Clicked twice in a row. With more patience than egui has (0.3 s), and also right when something else was clicked a
/// moment before.
pub fn twice(r: &Response) -> bool {
    if !r.clicked() { return false }
    type Last = (egui::Id, f64, bool);
    let (now, id) = (r.ctx.input(|i| i.time), egui::Id::unique("kit.twice"));
    let last: Option<Last> = r.ctx.data(|d| d.get_temp(id)).filter(|l: &Last| l.0 == r.id);
    // A page can be drawn twice for one frame: that is still the same click.
    if let Some((_, at, yes)) = last && at == now { return yes }
    let patience = r.ctx.options(|o| o.input_options.max_double_click_delay).max(0.6);
    let yes = last.is_some_and(|(_, at, was)| !was && now - at < patience);
    r.ctx.data_mut(|d| d.insert_temp(id, (r.id, now, yes)));
    yes
}
