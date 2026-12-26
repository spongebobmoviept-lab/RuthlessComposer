//! The script pane: what starts it, the field for typing, the lines, and the selected line.
use crate::data::{self, Script};
use crate::{AREA, Page, fields};
use area::{Action, Area, Cx, Msg, ScriptPos, StepKind, Value, json};
use egui::{Align, Event, Key, Layout, Modifiers, RichText, Ui};
use kit::controls::{self, Tone};
use kit::{Icon, colors, sizes, states, theme};
use std::sync::Arc;

/// The values of a line while they are changed.
pub struct Form { step: i64, test: usize, action: Value, dirty: bool, /** How many lines its fields take. */ rows: usize }

fn typing(ui: &Ui) -> bool { ui.ctx().text_edit_focused() }

impl Page {
    /// The picture of every device of the project.
    pub fn pictures(&mut self, cx: &Cx) -> &std::collections::HashMap<i64, Icon> {
        if let Some(p) = cx.ops.read::<data::Project>(AREA, "tree", json!({})).value && self.flow.pics.0.as_ref().is_none_or(|o| !Arc::ptr_eq(o, &p)) { self.flow.pics = (Some(p.clone()), data::pictures(&p)); self.flow.made = 0 }
        &self.flow.pics.1
    }
    pub fn editor(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(e) = self.event.clone() else {
            // Redo made it again.
            if let Some((_, e)) = self.gone.clone() { let r = cx.ops.read::<Script>(AREA, "script", json!({ "device": e.device, "event": e.event })); if !r.busy && r.value.is_some_and(|v| !v.gone) { self.open(e, None, cx); ui.ctx().request_repaint() } }
            controls::pane_title(ui, crate::wish::ABOUT.title, |_| {});
            if let Some((t, _)) = &self.gone { controls::padded(ui, |ui| states::note(ui, Icon::Info, &format!("This script was closed because its event was taken out of the project: {t}"))); }
            return self.wish.show(ui, cx, true)
        };
        if self.wish.open {
            let mut back = false;
            controls::pane_title(ui, crate::wish::ABOUT.title, |ui| back = controls::button(ui, Icon::Close, "Back to the Script").clicked());
            if !back { return self.wish.show(ui, cx, false) }
            self.wish.open = false;
        }
        let read = cx.ops.read::<Script>(AREA, "script", json!({ "device": e.device, "event": e.event }));
        // An answer from before a change that is still running would show the old lines again.
        if read.value.as_ref().is_some_and(|v| v.gone) && !self.busy() && !read.busy {
            let title = self.doc.as_ref().map(|d| d.script.title.clone()).filter(|t| !t.is_empty()).unwrap_or(e.title.clone());
            return self.is_gone(title, cx)
        }
        if let Some(v) = &read.value && !self.busy() && !read.busy && self.seen.as_ref().is_none_or(|s| !Arc::ptr_eq(s, v)) {
            if self.doc.as_ref().is_none_or(|d| d.script.mark != v.mark || d.script.title != v.title || d.script.event_off != v.event_off || !ids_same(&d.script, v) || d.script.last.is_none()) { self.show((**v).clone()) }
            self.seen = Some(v.clone());
        }
        let title = self.doc.as_ref().map_or(e.title.clone(), |d| d.script.title.clone());
        let mut run = None;
        let cmds = self.commands(cx);
        let off = |id: &str| cmds.iter().find(|c| c.id == id).and_then(|c| c.off.clone()).unwrap_or_default();
        let sent = self.sent.clone();
        controls::pane_title(ui, "Script", |ui| {
            let why = off("script.run");
            let r = controls::button_with(ui, Icon::Play, "Execute", Tone::Normal, why.is_empty(), &why);
            if (if why.is_empty() { r.on_hover_text(crate::EXECUTES) } else { r }).clicked() { run = Some("script.run") }
            // The answer stays beside the button until the script is another one.
            match &sent {
                Some(Ok((at, _))) => {
                    // It was sent, and still something in it will not do what it says.
                    let bad = self.doc.as_ref().map_or(0, |d| d.script.warnings.iter().filter(|w| w.level != "note").count());
                    if bad > 0 { ui.label(RichText::new(if bad == 1 { "1 line needs a look".to_string() } else { format!("{bad} lines need a look") }).font(theme::small()).color(colors().amber)); }
                    ui.label(RichText::new(format!("Sent {at}")).font(theme::small()).color(colors().muted)); Icon::Ok.show(ui); }
                Some(Err(_)) => { ui.label(RichText::new("Not sent").font(theme::small()).color(colors().danger)); }
                None => {}
            }
            ui.add_space(4.0);
            let mut lined = self.lined;
            if controls::segments(ui, &mut lined, &[(true, "Chart"), (false, "List")]) { self.show_as(lined, cx) }
            ui.add_space(4.0);
            // A narrow column has room for the picture only.
            let wide = ui.available_width() > 130.0;
            let r = if wide { controls::button(ui, Icon::Ai, "Ask the AI") } else { controls::icon_button(ui, Icon::Ai, "Ask the AI") };
            if crate::wish::ABOUT.tip(r).clicked() { run = Some("script.ask") }
            if self.busy() || self.jobs.any() { states::busy(ui) }
        });
        // The whole sentence, never cut: its last word is often what tells two events apart.
        let icon = self.pictures(cx).get(&e.device).copied().unwrap_or(Icon::Event);
        egui::Frame::new().fill(colors().raised).inner_margin(egui::Margin::symmetric(sizes().pad as i8, 5)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| { icon.show(ui); ui.add(egui::Label::new(RichText::new(&title).font(theme::body_medium()).color(colors().strong)).wrap()); });
            match &sent {
                Some(Ok((_, true))) => { controls::hint(ui, "Lines inside an If run only when it is true."); }
                Some(Err(why)) => { ui.add(egui::Label::new(RichText::new(format!("Not sent: {why}")).font(theme::small()).color(colors().danger)).wrap()); }
                _ => {}
            }
        });
        if self.doc.is_none() { let _ = read.show(ui, cx.ops, "Reading the script..."); return }

        self.tools(ui, cx);
        if self.wish.waits() { controls::toolbar(ui, |ui| { Icon::Ai.show(ui); controls::hint(ui, "The AI drafted lines. They are not in the house yet."); if controls::link(ui, "Look at them").clicked() { run = Some("script.ask") } }); }
        // A whole event that is switched off looks like any other otherwise.
        if self.doc.as_ref().is_some_and(|d| d.script.event_off) {
            controls::toolbar(ui, |ui| {
                controls::badge(ui, "Event is disabled", colors().warn);
                controls::hint(ui, "Its script is kept and does not run.");
                if controls::link(ui, "Enable Event").clicked() { run = Some("script.event") }
            });
        }
        // On the map the field is in the box where the line will be.
        if !self.lined { self.entry(ui, cx) }
        // Come from a device: how many lines are about it, and the way to the next.
        if let (Some((ids, name)), Some(d)) = (&self.about, &self.doc) {
            let (l, name) = (d.about(ids), name.clone());
            let mut close = false;
            if l.len() > 1 {
                let at = self.line().and_then(|x| l.iter().position(|y| *y == x));
                let next = l[at.map_or(0, |i| (i + 1) % l.len())];
                controls::toolbar(ui, |ui| {
                    controls::hint(ui, &format!("{} use {name}", data::lines(l.len())));
                    if controls::link(ui, "Next").clicked() { self.tree.select(next); self.after = false; self.flow.fresh = true }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = controls::icon_button(ui, Icon::Close, "Close this").clicked());
                });
            }
            if close { self.about = None }
        }
        let h = ui.available_height();
        let low = self.detail_height(ui).min(h * 0.55);
        let [top, bottom] = [egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), h - low)), egui::Rect::from_min_size(ui.cursor().min + egui::vec2(0.0, h - low), egui::vec2(ui.available_width(), low))];
        kit::pane(ui, top, |ui| if self.lined { self.boxes(ui, cx, &mut run) } else { self.list(ui, cx, &mut run) });
        kit::pane(ui, bottom, |ui| self.details(ui, cx, &mut run));
        if let Some(id) = run {
            self.run(id, cx);
            // What opens a window or the field for typing keeps the keyboard there.
            self.refocus = !self.lined && self.ask.is_none() && !matches!(id, "script.condition" | "script.describe" | "script.xml" | "script.versions" | "script.rules" | "script.clear" | "script.comment" | "script.type" | "script.replace" | "script.ask");
        }
    }

    fn tools(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let wide = ui.available_width() > 600.0;
        let look = crate::shared::look_only(cx.ops);
        controls::toolbar(ui, |ui| {
            ui.spacing_mut().item_spacing.x = if wide { 2.0 } else { 0.0 };
            let els = self.wants_else().err();
            // And / Or go on an If only: on a While the Director stores them but ignores them when it runs.
            let picked = self.line().and_then(|l| self.doc.as_ref()?.test_at(l)).map(|s| s.kind);
            let on_if = picked == Some(2);
            let no = if picked == Some(3) { "A While tests one condition only — put an If with a Break inside it" } else { "Select the If to add a conditional to" };
            let looped = self.doc.as_ref().is_some_and(|d| d.looped(self.place()));
            let put = |ui: &mut Ui, icon: Icon, text: &str, why: Option<&str>, tip: &str| {
                let why = if look { Some(crate::shared::LOOK) } else { why };
                // In a narrow column the word stays and the picture goes: And and Or have the same one.
                let r = controls::button_with(ui, if wide { icon } else { Icon::None }, text, Tone::Quiet, why.is_none(), why.unwrap_or(""));
                if why.is_none() && !tip.is_empty() { r.on_hover_text(tip).clicked() } else { r.clicked() }
            };
            const JOINS: &str = "Joins another conditional to the selected If or While.";
            // On the chart it opens the field at the No of the If, also when there is an Else already.
            let at_no = self.lined.then(|| self.no_of()).flatten();
            if put(ui, Icon::Else, "Else", if at_no.is_some() { None } else { els }, "What happens when the If is not true.") { if let Some(p) = at_no { self.flow.open = true; self.flow.at = Some(p); self.flow.fresh = true; self.typed.focus = true } else { self.add_else(cx); self.refocus = true } }
            if put(ui, Icon::Conditional, "And", (!on_if).then_some(no), JOINS) { self.arm("and", cx) }
            if put(ui, Icon::Conditional, "Or", (!on_if).then_some(no), JOINS) { self.arm("or", cx) }
            if put(ui, Icon::Break, "Break", (!looped).then_some("Only inside a While"), "Leaves the While it is in.") { self.flow("flow.break", json!({})); self.refocus = !self.lined }
            if put(ui, Icon::Halt, "Stop", None, "Ends this script.") { self.flow("flow.stop", json!({})); self.refocus = !self.lined }
            if put(ui, Icon::Delay, "Delay", None, "Waits before the next line.") { self.flow("flow.delay", json!({ "amount": 5, "unit": "seconds" })); self.amount = true }
            if put(ui, Icon::Comment, "Comment", None, "") { self.typed.text = "# ".into(); self.typed.focus = true }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let d = self.doc.as_ref().unwrap();
                let bad = d.script.warnings.iter().filter(|w| w.level != "note").count();
                if bad > 0 && controls::button_with(ui, Icon::Warning, &bad.to_string(), Tone::Quiet, true, "").on_hover_text("Go to the next line that needs a look").clicked() {
                    let at = self.tree.cursor.and_then(|c| d.spots.get(&c)).map_or(0, |s| s.row + 1);
                    let mut l: Vec<(usize, i64)> = d.script.warnings.iter().filter(|w| w.level != "note").filter_map(|w| Some((d.spots.get(&w.step)?.row, w.step))).collect();
                    l.sort_unstable();
                    if let Some(x) = l.iter().find(|x| x.0 >= at).or(l.first()) { self.tree.select(x.1) }
                }
            });
        });
    }

    /// The field for typing, and where the line will go.
    fn entry(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if crate::shared::look_only(cx.ops) {
            self.typed.clear();
            self.typed.focus = false;
            return controls::toolbar(ui, |ui| { controls::hint(ui, crate::shared::LOOK); });
        }
        let holds = self.line().and_then(|l| self.doc.as_ref()?.step(l)).is_some_and(|s| s.holds());
        let mut line = None;
        egui::Frame::new().fill(colors().raised).inner_margin(egui::Margin::symmetric(sizes().pad as i8, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let hint = match self.join { Some("and") => "And ... type a conditional, or pick one at the right", Some(_) => "Or ... type a conditional, or pick one at the right", None => "Type a line: turn on kitchen lights, if night, delay 10 s" };
            line = self.typed.show(ui, cx, "Type a line", hint, self.join.is_some(), self.at(), self.busy());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(j) = self.join {
                    controls::badge(ui, if j == "and" { "And" } else { "Or" }, colors().blue);
                    controls::hint(ui, "The next conditional joins the selected one.");
                    if controls::link(ui, "Cancel").clicked() { self.join = None }
                    return;
                }
                // The line it is about gets shorter where there is little room, never the end of the sentence.
                let wide = ui.available_width() - if holds { 128.0 } else { 0.0 };
                let whole = format!("The next line {}", self.place_said());
                let fits = |t: &str| ui.painter().layout_no_wrap(t.into(), theme::small(), colors().text).size().x <= wide;
                let said = if fits(&whole) { whole.clone() } else { (8..46).rev().map(|n| format!("The next line {}", self.place_in(n))).find(|t| fits(t)).unwrap_or_else(|| format!("The next line {}", self.place_in(8))) };
                let r = controls::hint(ui, &said);
                if said != whole { r.on_hover_text(whole); }
                if holds { ui.with_layout(Layout::right_to_left(Align::Center), |ui| { let mut after = self.after; if controls::segments(ui, &mut after, &[(false, "Inside"), (true, "After")]) { self.after = after } }); }
            });
        });
        self.typed.go_back(cx);
        // One Escape, one step back: first the words, then the And or Or, then the selected line.
        let leave = std::mem::take(&mut self.typed.leave);
        if self.join.is_some() && !self.typed.focus && (leave || ui.input(|i| i.key_pressed(Key::Escape))) { self.join = None; self.refocus = true }
        else if leave { self.tree.selected.clear(); self.tree.cursor = None; self.refocus = true }
        if let Some(l) = line { self.take(l, self.place(), cx) }
    }

    /// A typed line goes into the script.
    pub fn take(&mut self, l: data::Line, p: ScriptPos, cx: &mut Cx) { let test = l.is_test(); if l.condition.is_null() { self.insert_at(l.action, test, l.join.as_deref(), p, cx) } else { self.insert_several(l.condition, l.looped, cx) } }

    /// What the keyboard does while the lines have it, in the list and on the map.
    pub fn keys(&mut self, ui: &Ui, cx: &mut Cx, run: &mut Option<&'static str>) {
        // Letters go to the field: typing a line needs no click first.
        let mut typed = String::new();
        if !crate::shared::look_only(cx.ops) { ui.input_mut(|i| i.events.retain(|e| if let Event::Text(t) = e { if t != " " || !typed.is_empty() { typed.push_str(t); return false } true } else { true })) }
        if !typed.is_empty() { self.typed.text.push_str(&typed); self.typed.focus = true }
        for e in ui.input(|i| i.events.clone()) {
            match e { Event::Copy if self.once.first(Key::C, cx) => { let all = self.lines().is_empty(); self.copy(true, false, all, cx) }, Event::Cut if self.once.first(Key::X, cx) => self.copy(true, true, false, cx), Event::Paste(t) if self.paste.is_none() && self.once.first(Key::V, cx) => self.pasted(&t, cx), _ => {} }
        }
        ui.input_mut(|i| {
            for (m, k, id) in [(Modifiers::SHIFT, Key::Tab, "script.unnest"), (Modifiers::NONE, Key::Tab, "script.nest"), (Modifiers::NONE, Key::Delete, "script.delete"), (Modifiers::COMMAND, Key::U, "script.up"), (Modifiers::COMMAND, Key::D, "script.down"), (Modifiers::COMMAND, Key::E, "script.enable"), (Modifiers::COMMAND, Key::R, "script.replace"), (Modifiers::ALT, Key::ArrowUp, "script.up"), (Modifiers::ALT, Key::ArrowDown, "script.down")] {
                if i.consume_key(m, k) { *run = Some(id) }
            }
        });
    }

    fn list(&mut self, ui: &mut Ui, cx: &mut Cx, run: &mut Option<&'static str>) {
        let me = ui.scope_id().with("tree");
        // A click in a menu takes the keyboard away from the lines. After it did its work they have it again.
        // (In the frame of a click egui takes it away again.)
        // A window that closed in this frame still holds it: then in the next one.
        if self.refocus && ui.memory(|m| m.top_modal_layer().is_some()) { ui.ctx().request_repaint() }
        else if self.refocus && !ui.input(|i| i.pointer.any_pressed() || i.pointer.any_click()) { self.refocus = false; ui.memory_mut(|m| m.request_focus(me)) }
        let focused = ui.memory(|m| m.has_focus(me));
        self.has = focused;
        // A menu that was closed with Escape gives the keyboard back to the line that is selected.
        let popup = egui::Popup::is_any_open(ui.ctx());
        if self.menu && !popup && self.line().is_some() && ui.memory(|m| m.focused()).is_none() { self.refocus = true }
        self.menu = popup;
        let calm = !popup && self.ask.is_none() && self.cond.is_none();
        if focused && calm { self.keys(ui, cx, run) }
        let Page { tree, doc, .. } = self;
        let d = doc.as_ref().unwrap();
        // Asked for before the rows are drawn: asking takes the keyboard away from what was not clicked itself.
        let ground = ui.ctx().read_response(me);
        // Composer: with Shift held, what is dropped on a line takes its place.
        let area = ui.available_rect_before_wrap();
        let over = kit::drag::held(cx.ctx).filter(|h| h.kind == "action" && ui.input(|i| i.modifiers.shift)).and_then(|_| {
            let p = ui.input(|i| i.pointer.latest_pos()).filter(|p| area.contains(*p))?;
            let row = ((p.y - area.top() + tree.rows.offset) / sizes().row).floor().max(0.0) as usize;
            let i = *tree.visible(&d.rows).get(row)?;
            Some((d.rows[i].id, egui::Rect::from_min_size(egui::pos2(area.left(), tree.rows.top(area, row, sizes().row)), egui::vec2(area.width(), sizes().row))))
        });
        let look = crate::shared::look_only(cx.ops);
        let view = tree.view(&d.rows).drag("step").empty("Empty. Type the first line above, or pick an action at the right.");
        let out = if over.is_some() { view } else { view.accept(|h, to| {
            if look { return Err(crate::shared::LOOK.into()) }
            let p = d.land(to)?;
            match h.kind {
                "action" => Ok(()),
                "step" if !kit::drag::copying(cx.ctx) && h.ids.iter().any(|i| d.inside(p.parent, *i)) => Err("A line cannot go into itself".into()),
                "step" if h.ids.iter().any(|i| d.step(*i).is_some_and(|s| s.kind == 4) && d.before(*i).is_none_or(|b| !h.ids.contains(&b.id))) => Err("An Else moves with its If".into()),
                "step" => Ok(()),
                _ => Err("Pick what it should do at the right, and drag that here".into()),
            }
        }) }.show(ui);
        if let Some((id, r)) = over && let Some(o) = kit::drag::target(ui, r, |h| if look { Err(crate::shared::LOOK.into()) } else { d.step(id).zip(h.data::<Action>()).ok_or(String::new()).and_then(|(s, a)| takes_place(s, a.kind)) }) {
            let c = if o.ok { colors().accent } else { colors().danger };
            ui.painter_at(area).rect_stroke(r.shrink(1.0), 4.0, egui::Stroke::new(2.0, c), egui::StrokeKind::Inside);
            if o.dropped && let Some(a) = o.held.data::<Action>() { let a = json!({ "step": id, "action": a.to_json() }); self.tree.select(id); self.change("update_step", a) }
            return
        }
        if out.focused { ui.memory_mut(|m| m.set_focus_lock_filter(me, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, ..Default::default() })) }
        // An empty script has no rows to drop on.
        if d.rows.is_empty() && let Some(o) = kit::drag::target(ui, ui.max_rect(), |h| if look { Err(crate::shared::LOOK.into()) } else if h.kind == "action" { Ok(()) } else { Err("Drag an action here".into()) }) && o.dropped && let Some(a) = o.held.data::<Action>() {
            let a = a.clone();
            cx.shared.position = ScriptPos::default();
            return self.insert(&a, cx);
        }
        if out.changed { self.after = false }
        let drop = out.dropped.as_ref().and_then(|x| Some((x.held.clone(), d.land(x.to).ok()?, x.copy)));
        if let Some((h, p, copy)) = drop {
            if let Some(a) = h.data::<Action>() { cx.shared.position = p; let a = a.clone(); if matches!(a.kind, StepKind::And | StepKind::Or | StepKind::Else) && let Some(kit::Place::Into(id) | kit::Place::After(id) | kit::Place::Before(id)) = out.dropped.as_ref().map(|x| x.to) { self.tree.select(id) } self.insert(&a, cx) }
            else if copy { let at = self.at().unwrap(); self.change_follow("copy_steps", p.put(json!({ "from_device": at.0, "from_event": at.1, "steps": h.ids }))) }
            else { self.move_to(h.ids.clone(), p) }
        }
        if let Some(id) = out.activated && self.doc.as_ref().unwrap().step(id).is_some_and(|s| s.is_test()) { self.tree.open.insert(id); *run = Some("script.condition") }
        let cmds = self.commands(cx);
        out.menu(|ui, _| crate::flow::line_menu(ui, &cmds, run));
        // The same menu where no line is.
        if let Some(r) = ground { kit::menu::context(&r, |ui| crate::flow::line_menu(ui, &cmds, run)) }
        if self.doc.as_ref().is_some_and(|d| d.rows.is_empty()) && let Some(n) = self.copied {
            let at = egui::Rect::from_center_size(ui.max_rect().center() + egui::vec2(0.0, 34.0), egui::vec2(200.0, 26.0));
            if ui.put(at, egui::Button::new(RichText::new(format!("Paste {}", data::lines(n))).color(colors().accent_hover)).frame(false)).clicked() { *run = Some("script.paste") }
        }
    }

    fn detail_height(&self, ui: &Ui) -> f32 {
        let z = sizes();
        let line = z.control + 7.0;
        let Some(s) = self.line().and_then(|l| self.doc.as_ref()?.step(l)) else { return 34.0 };
        // One row for the line itself; more only when there is something to set.
        let fields = self.form.as_ref().filter(|f| f.step == s.id).map_or(usize::from(s.kind == 1 && s.action.is_none()), |f| f.rows);
        let said = self.doc.as_ref().unwrap().all_text(s.id);
        let note = if said.is_empty() { 0.0 } else { ui.painter().layout(said, theme::small(), colors().text, (ui.available_width() - 2.0 * z.pad - 24.0).max(120.0)).size().y + 9.0 };
        // The whole sentence, on as many lines as it takes.
        let w = (ui.available_width() - 2.0 * z.pad - 34.0 - if other_action(s) { 178.0 } else { 0.0 }).max(120.0);
        let g = ui.painter().layout(s.text.clone(), theme::body_medium(), colors().text, w);
        let more = (g.size().y - z.control).max(0.0) + if g.rows.len() > 1 { 6.0 } else { 0.0 };
        50.0 + more + fields as f32 * line + note + if s.is_test() { line } else { 0.0 } + if self.doc.as_ref().unwrap().ways(s.id).is_empty() { 0.0 } else { line }
    }

    /// The selected line: what it says, its values, and what may be wrong with it.
    fn details(&mut self, ui: &mut Ui, cx: &mut Cx, run: &mut Option<&'static str>) {
        let c = colors();
        ui.painter().rect_filled(ui.max_rect(), 0.0, c.raised);
        ui.painter().hline(ui.max_rect().x_range(), ui.max_rect().top(), egui::Stroke::new(1.0, c.line));
        let d = self.doc.as_ref().unwrap();
        let Some(id) = self.line().filter(|l| d.step(*l).is_some()) else {
            self.form = None;
            let last = d.script.last.as_ref().map(|l| if l.changed_since { "Changed outside this program since the last time".to_string() } else { format!("Last change here: {}, {}", l.what, data::ago(l.at)) });
            let n = self.tree.selected.len();
            return controls::padded(ui, |ui| { controls::hint(ui, &if n > 1 { format!("{n} lines selected") } else { format!("{}. {}", data::lines(d.rows.len()), last.unwrap_or_default()) }); });
        };
        let s = d.step(id).unwrap().clone();
        let (note, only_notes) = (d.all_text(id), d.only_notes(id));
        if self.form.as_ref().is_none_or(|f| f.step != id) {
            // Moving on saves what was typed.
            if let Some(f) = self.form.take_if(|f| f.dirty) { self.save(f) }
            self.form = s.action.clone().filter(|_| !s.joined()).map(|action| Form { step: id, test: 0, action, dirty: false, rows: 0 });
        } else if let Some(f) = &mut self.form && !f.dirty && let Some(a) = &s.action && f.action != *a && !self.queue.iter().any(|q| q.op == "update_step") && !self.jobs.any() { f.action = a.clone() }

        let (mut lend, mut save, mut kind, mut blocked_while) = (false, false, None, false);
        // What is wrong here can be put right from here.
        let (ways, mut way) = (if crate::shared::look_only(cx.ops) { vec![] } else { self.doc.as_ref().unwrap().ways(id) }, None);
        // After the Delay button: the number is marked, so it can be typed at once.
        let mut start = self.amount && s.action.as_ref().is_some_and(|a| a["key"] == "flow.delay") && !self.busy();
        egui::ScrollArea::vertical().id_salt("line").auto_shrink([false, false]).show(ui, |ui| controls::padded(ui, |ui| {
            ui.horizontal_top(|ui| {
                s.icon().show(ui);
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    if other_action(&s) && !crate::shared::look_only(cx.ops) && controls::button(ui, Icon::Edit, "Pick another action").on_hover_text("Shows this line in the pane at the right").clicked() { lend = true }
                    ui.with_layout(Layout::top_down(Align::LEFT), |ui| { ui.add_space(3.0); ui.add(egui::Label::new(RichText::new(&s.text).font(theme::body_medium()).color(c.strong)).wrap()) });
                });
            });
            // Good to know is not a warning: quiet, with an i.
            let calm = only_notes || !s.enabled;
            if !note.is_empty() { ui.horizontal_top(|ui| { if calm { Icon::Info.show(ui); } ui.add(egui::Label::new(RichText::new(&note).font(theme::small()).color(if calm { c.muted } else { c.warn })).wrap()); }); }
            if !ways.is_empty() { ui.horizontal_wrapped(|ui| for (w, text, tip) in &ways { if controls::link(ui, text).on_hover_text(*tip).clicked() { way = Some(*w) } }); }
            if crate::shared::look_only(cx.ops) { ui.disable() }
            if s.is_test() {
                ui.horizontal(|ui| {
                    let mut looped = s.kind == 3;
                    // A While tests one condition only. Turning a compound If into one would store And / Or the Director ignores.
                    if controls::segments(ui, &mut looped, &[(false, "If"), (true, "While")]) { if looped && s.joined() { blocked_while = true } else { kind = Some(if looped { "while" } else { "if" }) } }
                    if controls::button(ui, Icon::Conditional, "Edit Expression...").on_hover_text("Several conditionals with And / Or").clicked() { *run = Some("script.condition") }
                });
            }
            if let Some(f) = &mut self.form {
                match fields::of(cx, &f.action) {
                    Err(None) if s.kind != 5 => { states::busy(ui) }
                    Err(Some(e)) if s.kind != 5 => { controls::hint(ui, &e); }
                    list => {
                        let list = list.unwrap_or_default();
                        let vars = if list.iter().any(|x| x.allow_variable || x.kind == "variable") {
                            if let Some(p) = cx.ops.read::<data::Project>(AREA, "tree", json!({})).value && self.vars.0.as_ref().is_none_or(|v| !Arc::ptr_eq(v, &p)) { self.vars = (Some(p.clone()), crate::dialogs::var_items(&p)) }
                            &self.vars.1[..]
                        } else { &[] };
                        let (key, dev) = (f.action["key"].as_str().unwrap_or("").to_string(), f.action["device"].as_i64().unwrap_or(0));
                        if !f.action["values"].is_object() { f.action["values"] = json!({}) }
                        if fields::show(ui, cx, &key, dev, &list, &mut f.action["values"], vars, &mut start) { f.dirty = true }
                        let sun = crate::shared::sun_hint(cx.ops, &key);
                        if let Some(t) = &sun { controls::hint(ui, t); }
                        let rows = list.iter().map(|x| fields::rows(&key, x, &f.action["values"][x.name.as_str()])).sum::<usize>() + usize::from(sun.is_some());
                        if f.rows != rows { f.rows = rows; ui.ctx().request_repaint() }
                    }
                }
                // Saved when it is finished: the mouse is up and no field has the keyboard.
                let half = f.action["values"].as_object().is_some_and(|v| v.values().any(|v| v.get("variable").is_some_and(Value::is_null)));
                save = f.dirty && !half && !typing(ui) && !ui.input(|i| i.pointer.any_down()) && !egui::Popup::is_any_open(ui.ctx());
            } else if s.kind == 1 { controls::hint(ui, "This line was made by a driver or another program in a way that is not known here. It can be moved, copied, disabled and deleted."); }
        }));
        if self.amount && !start && s.action.as_ref().is_some_and(|a| a["key"] == "flow.delay") && !self.busy() { self.amount = false }
        // The field was finished with Enter: the keyboard goes back to the lines.
        if save && ui.memory(|m| m.focused()).is_none() { self.refocus = true }
        if save && let Some(f) = &mut self.form { f.dirty = false; let f = Form { step: f.step, test: f.test, action: f.action.clone(), dirty: false, rows: f.rows }; self.save(f) }
        match way {
            Some(data::Way::Replace) => *run = Some("script.replace"),
            Some(data::Way::Timer) => self.timer_instead(id, cx),
            Some(data::Way::Announcement { agent, id }) => { cx.publish(Msg::Other { to: "agents", what: "announcement", data: json!({ "agent": agent, "id": id }) }); cx.publish(Msg::Show("agents")) }
            None => {}
        }
        if blocked_while { kit::toast::warn(cx.ctx, "A While tests one condition only. Make this one condition first (remove the And / Or), or keep it an If with a Break inside a While.") }
        if let Some(k) = kind { self.change("set_kind", json!({ "step": id, "kind": k })) }
        if lend && let (Some(a), Some(event)) = (data::step_action(&s), self.event.clone()) { self.lent = Some((id, 0)); cx.publish(Msg::EditStep { event, step: id, action: a }) }
    }
    /// The window for a new timer, filled in: how long the Delay is, and what waits for it. Once it is made, the lines go to it.
    fn timer_instead(&mut self, id: i64, cx: &mut Cx) {
        let (Some(d), Some(at)) = (&self.doc, self.at()) else { return };
        let Some(w) = d.script.warnings.iter().find(|w| w.step == id && w.delay.is_object()) else { return };
        let title = d.script.title.strip_prefix("When ").unwrap_or(&d.script.title);
        let (n, name) = (w.delay["lines"].as_u64().unwrap_or(0) as usize, title.rsplit_once("->").map_or(title, |x| x.1));
        cx.publish(Msg::Other { to: "actions", what: "timer", data: json!({ "ms": w.delay["ms"], "name": format!("After {name}"), "text": format!("{} from behind the Delay. The Delay itself goes.", data::lines(n)),
            "action": { "move": { "device": at.0, "event": at.1, "step": id, "expect": d.script.mark } } }) });
    }
    fn save(&mut self, f: Form) {
        // Several quick changes of one line are one change.
        self.queue.retain(|q| !(q.op == "update_step" && q.args["step"] == json!(f.step)));
        self.change("update_step", json!({ "step": f.step, "test": f.test, "action": f.action }));
    }
}
/// The pane at the right can change what this line does.
fn other_action(s: &data::Step) -> bool { s.action.is_some() && !matches!(s.kind, 4 | 5) && !s.joined() && !s.action.as_ref().is_some_and(|a| a["key"].as_str().is_some_and(|k| k.starts_with("flow."))) }
/// Whether an action can stand where a line is.
fn takes_place(s: &data::Step, a: StepKind) -> Result<(), String> {
    let test = matches!(a, StepKind::If | StepKind::While);
    match s.kind {
        _ if matches!(a, StepKind::Else | StepKind::And | StepKind::Or) => Err("This cannot stand in for a line".into()),
        1 if a != StepKind::Comment && !test => Ok(()),
        2 | 3 if test && s.joined() => Err("This line has several conditionals. Change them with Edit Expression".into()),
        2 | 3 if test => Ok(()),
        5 if a == StepKind::Comment => Ok(()),
        1 | 5 => Err("Only a command takes the place of a command".into()),
        4 => Err("An Else goes with its If".into()),
        _ => Err("Only a conditional takes the place of a conditional".into()),
    }
}
fn ids_same(a: &Script, b: &Script) -> bool { fn ids(l: &[data::Step], o: &mut Vec<i64>) { for s in l { o.push(s.id); ids(&s.steps, o) } } let (mut x, mut y) = (vec![], vec![]); ids(&a.steps, &mut x); ids(&b.steps, &mut y); x == y }
