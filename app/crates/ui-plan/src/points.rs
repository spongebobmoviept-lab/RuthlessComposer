//! What is still open in a plan: what is wrong, what its writer wants to know, and what was filled in.
use crate::data::{Device, Driver, Found, Look, Problem, Todo, many};
use crate::{Act, Tab};
use area::{Cx, Msg, json};
use egui::{Align, CornerRadius, Frame, Key, Layout, Margin, RichText, Sense, Stroke, Ui, vec2};
use kit::theme::{colors, small};
use kit::{Icon, controls, dialog, states};

/// Below this width the buttons of a point stand under its words, so that both can be read.
const NARROW: f32 = 640.0;
/// A point with what can be done about it.
fn row<R>(ui: &mut Ui, icon: Icon, ink: egui::Color32, text: &str, tools: impl FnOnce(&mut Ui) -> R) -> R {
    let under = ui.available_width() < NARROW;
    framed(ui, |ui| {
        let words = |ui: &mut Ui| ui.add(egui::Label::new(RichText::new(text).color(colors().text)).wrap().selectable(true));
        if under {
            ui.horizontal_top(|ui| { icon.show_with(ui, kit::sizes().icon, ink); words(ui) });
            ui.add_space(4.0);
            return ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), tools).inner).inner;
        }
        ui.horizontal(|ui| {
            icon.show_with(ui, kit::sizes().icon, ink);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let out = tools(ui);
                ui.with_layout(Layout::left_to_right(Align::Center), words);
                out
            }).inner
        }).inner
    })
}
/// One there is nothing to press for.
fn plain(ui: &mut Ui, icon: Icon, ink: egui::Color32, text: &str) {
    framed(ui, |ui| ui.horizontal_top(|ui| { icon.show_with(ui, kit::sizes().icon, ink); ui.add(egui::Label::new(RichText::new(text).color(colors().text)).wrap().selectable(true)) }));
}
fn framed<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let c = colors();
    let r = Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| { ui.set_min_width(ui.available_width()); add(ui) }).inner;
    ui.add_space(4.0);
    r
}

/// How many things somebody has to do, for the title of the tab. Notes and what was filled in are no work.
pub fn count(look: &Look) -> usize { to_fix(look) + alike_ones(&look.waiting, look).len() }
/// What has to be solved. While Control4's own driver files are missing, nothing that follows from that can be judged:
/// it is not counted, and not shown one by one.
pub fn to_fix(look: &Look) -> usize { if waits(look) { look.problems.iter().filter(|p| !p.after).count() } else { look.problems.len() } }
fn waits(look: &Look) -> bool { look.problems.iter().any(|p| !p.parts.is_empty()) }
/// "Hall/Access Point 1", "Den/Access Point 2": one driver for both of them, so one line.
fn alike_ones(all: &[String], look: &Look) -> Vec<Vec<String>> {
    let kind = |d: &str| look.parts(d).1.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ').to_lowercase();
    let mut out: Vec<Vec<String>> = vec![];
    for d in all { match out.iter_mut().find(|v| kind(&v[0]) == kind(d)) { Some(v) => v.push(d.clone()), None => out.push(vec![d.clone()]) } }
    out
}
pub fn notes(look: &Look) -> impl Iterator<Item = &str> { look.notes.lines().map(|l| l.trim().trim_start_matches(['-', '*']).trim()).filter(|l| !l.is_empty()) }

/// Takes one line out of the notes of a plan.
pub fn noted(plan: &mut area::Value, line: &str) -> bool {
    let bare = |l: &str| l.trim().trim_start_matches(['-', '*']).trim().to_string();
    let Some(all) = plan.get("notes").and_then(area::Value::as_str).map(str::to_string) else { return false };
    let mut gone = false;
    let left: Vec<&str> = all.lines().filter(|l| if !gone && bare(l) == line { gone = true; false } else { true }).collect();
    if let Some(p) = plan.as_object_mut() { if left.iter().all(|l| l.trim().is_empty()) { p.remove("notes"); } else { p.insert("notes".into(), json!(left.join("\n"))); } }
    gone
}

/// Whether Control4's own files can be fetched now: a controller is connected, and whether they are on their way.
#[derive(Clone, Copy, Default)]
pub struct Own { pub connected: bool, pub busy: bool, /** Why the AI cannot be asked for a change now. Empty: it can. */ pub ai: &'static str }

pub const ABOUT: kit::About = kit::About {
    icon: Icon::Ok, title: "To do", what: "What is still wrong or missing in this plan, and what is left to do in the house.",
    when: "Before you press Load Project: what stands first here stops it. Afterwards: the last part is the list for the day on site.",
    example: "A TV without a driver: press \"Choose a driver...\" beside it. A schedule at sunset in a house without a place: press \"Set the place...\".",
    get: "A plan that loads. The number on the tab counts what is left.",
};

pub fn show(ui: &mut Ui, look: &Look, fetching: impl Fn(&str) -> bool, own: Own) -> Option<Act> {
    let c = colors();
    let mut act = None;
    if look.count("rooms") == 0 && look.problems.is_empty() {
        return states::offer(ui, Icon::Building, "This house is still empty", "Add its rooms first, then the devices in them. After that it can be loaded.", &[(Icon::Add, "Add a room")]).map(|_| Act::Next);
    }
    if count(look) == 0 && look.count("devices") == 0 && look.problems.is_empty() {
        return states::offer(ui, Icon::Building, "No devices in this house yet", "It has rooms. Add what stands in them.", &[(Icon::Add, "Add a device")]).map(|_| Act::Next);
    }
    if count(look) == 0 && look.problems.is_empty() && notes(look).next().is_none() && look.guessed.is_empty() && look.not_known.is_empty() && look.todo.is_empty() { states::empty(ui, Icon::Ok, "Nothing to do", "Nothing here stops you from loading the project."); return None }
    kit::scroll(ui, "plan.points", |ui| controls::padded(ui, |ui| {
        ABOUT.line(ui);
        ui.add_space(6.0);
        ui.set_max_width(ui.available_width().min(980.0));
        if look.problems.is_empty() { plain(ui, Icon::Ok, c.ok, "Nothing here stops you from loading the project.") }
        let (after, first): (Vec<&Problem>, Vec<&Problem>) = look.problems.iter().partition(|p| p.after);
        if !first.is_empty() {
            crate::grid::group(ui, "Fix before loading", "The project cannot be loaded until these are solved");
            let files: Vec<String> = first.iter().filter_map(|p| p.driver.clone()).collect();
            if files.len() > 1 {
                let busy = files.iter().any(|f| fetching(f));
                if controls::button_with(ui, Icon::Download, &format!("Get all {} missing drivers", files.len()), controls::Tone::Primary, !busy, "They are on their way").on_hover_text("From the maker's public driver database").clicked() { act = Some(Act::Fetch(files)) }
                ui.add_space(4.0);
            }
        }
        for (i, p) in first.iter().enumerate() { ui.push_id(("problem", i), |ui| if p.parts.is_empty() { problem(ui, look, p, &fetching, own.ai, &mut act) } else { parts(ui, p, own, &mut act) }); }
        if waits(look) {
            if !after.is_empty() { controls::hint(ui, &format!("{} wait for these files. Most of them go away once they are here.", many(after.len(), "more point"))); }
        } else {
            if !after.is_empty() { ui.add_space(8.0); crate::grid::group(ui, "Look at these afterwards", "Most of them go away with the drivers") }
            for (i, p) in after.iter().enumerate() { ui.push_id(("after", i), |ui| problem(ui, look, p, &fetching, own.ai, &mut act)); }
        }
        if !look.waiting.is_empty() { ui.add_space(8.0); crate::grid::group(ui, "Without a driver", "Left out when you load, until you choose a driver") }
        for (i, v) in alike_ones(&look.waiting, look).into_iter().enumerate() {
            ui.push_id(("waiting", i), |ui| row(ui, Icon::Driver, c.faint, &v.iter().map(|d| look.said(d)).collect::<Vec<_>>().join(", "), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if controls::button(ui, Icon::Driver, "Choose a driver...").clicked() { act = Some(Act::Choose(v.clone())) }
                if controls::button(ui, Icon::Eye, "Show").clicked() { act = Some(Act::Device(v[0].clone())) }
            }));
        }
        if notes(look).next().is_some() { ui.add_space(8.0); crate::grid::group(ui, "Notes from the writer", "What was left out or is not sure") }
        for (i, n) in notes(look).enumerate() {
            ui.push_id(("note", i), |ui| row(ui, Icon::Comment, c.info, n, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if controls::button(ui, Icon::Check, "Done").on_hover_text("Takes this note out of the plan").clicked() { act = Some(Act::Noted(n.to_string())) }
                if controls::button_with(ui, Icon::Ai, "Change with AI...", controls::Tone::Normal, own.ai.is_empty(), own.ai).clicked() { act = Some(Act::Ai(n.to_string())) }
            }));
        }
        if !look.not_known.is_empty() { ui.add_space(8.0); crate::grid::group(ui, "Not understood", "Written in the plan, and left out") }
        for n in &look.not_known { plain(ui, Icon::Warning, c.warn, n) }
        if !look.guessed.is_empty() { ui.add_space(8.0); crate::grid::group(ui, "Filled in for you", "The plan did not say") }
        for (i, (g, who)) in alike(&look.guessed, look).into_iter().enumerate() {
            let to = if who == "House" { Some(Act::Where) } else { [Some(who.as_str()), who.split_once(", ").map(|x| x.0)].into_iter().flatten().find_map(|w| look.device(w)).map(|d| Act::Device(d.full.clone())) };
            match to { Some(a) => { ui.push_id(("guessed", i), |ui| row(ui, Icon::Edit, c.faint, &g, |ui| if controls::button(ui, Icon::Eye, "Show").on_hover_text("Where it can be changed").clicked() { act = Some(a) })); } None => plain(ui, Icon::Edit, c.faint, &g) }
        }
        if !look.todo.is_empty() { ui.add_space(8.0); crate::grid::group(ui, "On site, after loading", "No plan can do this part") }
        for (i, t) in look.todo.iter().enumerate() { ui.push_id(("onsite", i), |ui| onsite(ui, t, |d| look.said(d), own.connected, &mut act)); }
    }));
    act
}
/// One thing to do in the house, with the way to the page where it is done.
pub fn onsite(ui: &mut Ui, t: &Todo, said: impl Fn(&str) -> String, connected: bool, act: &mut Option<Act>) {
    let (icon, text) = left(t, said);
    let page = |to: &'static str, what: &'static str| Act::Open(vec![Msg::Show(to), Msg::Other { to, what, data: json!({}) }]);
    let to = match t.kind.as_str() {
        "address" | "identify" => Some((Icon::Network, "Open Network", page("connections", "network"))),
        "sound" => Some((Icon::Music, "Open Agents", Act::Open(vec![Msg::Show("agents")]))),
        "phones" => Some((Icon::Phone, "Open the account", Act::Open(vec![Msg::Run("shell.account".into())]))),
        _ => None,
    };
    let Some((mark, name, go)) = to else { return plain(ui, icon, colors().info, &text) };
    row(ui, icon, colors().info, &text, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if controls::button_with(ui, mark, name, controls::Tone::Normal, connected || t.kind == "phones", "Connect to a system first").clicked() { *act = Some(go) }
        // What is written into the plan now does not have to be typed on site.
        if t.kind == "address" && let Some(d) = t.with.first() && controls::button(ui, Icon::Edit, "Fill in here").on_hover_text("The address goes into the plan, and onto the controller with it").clicked() { *act = Some(Act::Device(d.clone())) }
    });
}
/// One thing to do in the house: "Identify them...: Hall Keypad, Kitchen Cans and 12 more".
/// `said`: a device the way somebody says it.
pub fn left(t: &Todo, said: impl Fn(&str) -> String) -> (Icon, String) {
    let icon = match t.kind.as_str() { "address" => Icon::Network, "identify" => Icon::Wifi, "sound" => Icon::Music, "phones" => Icon::Phone, _ => Icon::Ok };
    let names = t.with.iter().take(8).map(|w| said(w)).collect::<Vec<_>>().join(", ");
    (icon, match t.with.len() { 0 => t.what.clone(), n if n > 8 => format!("{}: {names} and {} more", t.what, n - 8), _ => format!("{}: {names}", t.what) })
}

/// "Kitchen/Cans: 50 watts" for one light after the other is one line, with the first of them.
fn alike(all: &[String], look: &Look) -> Vec<(String, String)> {
    let mut v: Vec<(&str, Vec<&str>)> = vec![];
    for g in all {
        let (who, what) = g.split_once(": ").unwrap_or(("", g));
        match v.iter_mut().find(|x| x.0 == what && !who.is_empty()) { Some(x) => x.1.push(who), None => v.push((what, vec![who])) }
    }
    v.into_iter().map(|(what, who)| {
        let names = who.iter().take(6).map(|w| look.said(w)).collect::<Vec<_>>().join(", ");
        (if names.is_empty() || who == ["House"] { what.to_string() } else if who.len() > 6 { format!("{what}: {names} and {} more", who.len() - 6) } else { format!("{what}: {names}") }, who[0].to_string())
    }).collect()
}

/// Control4's own driver files are missing on this computer: every controller has them.
fn parts(ui: &mut Ui, p: &Problem, own: Own, act: &mut Option<Act>) {
    let how = if own.busy { "They are coming from the controller." } else if own.connected { "The controller that is connected has them." } else { "Every controller has them: connect to one, and they are copied from it. A computer with Composer Pro has them too." };
    row(ui, Icon::Warning, colors().warn, &format!("{}. {how}", p.text), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if own.busy { states::busy(ui) }
        else if !own.connected { if controls::button_with(ui, Icon::Connect, "Connect to a system...", controls::Tone::Primary, true, "").clicked() { *act = Some(Act::Connect) } }
        else if controls::button_with(ui, Icon::Download, "Get them from the controller", controls::Tone::Primary, true, "").on_hover_text(p.parts.join(", ")).clicked() { *act = Some(Act::Parts(p.parts.clone())) }
    });
}

fn problem(ui: &mut Ui, look: &Look, p: &Problem, fetching: &impl Fn(&str) -> bool, ai: &str, act: &mut Option<Act>) {
    let names = |v: &[String]| v.iter().map(|d| look.said(d)).collect::<Vec<_>>().join(", ");
    let mut text = crate::house::kit_word(&p.devices.iter().fold(p.text.clone(), |t, d| t.replace(d.as_str(), &look.said(d))));
    // A driver that many devices need: a few names are enough.
    if p.driver.is_some() { text.push_str(&match &p.devices[..] { v if v.len() > 4 => format!(". {} need it: {} and more", many(v.len(), "device"), names(&v[..3])), v => format!(". For {}", names(v)) }) }
    row(ui, Icon::Warning, if p.after { colors().faint } else { colors().warn }, &text, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(l) = &p.line {
            let (text, tip) = if l.starts { ("Remove the script", "The whole script goes: nothing can start it any more. Undo brings it back.") } else if l.more { ("Remove the lines", "This line goes, and the lines inside it. Undo brings them back.") } else { ("Remove the line", "The rest of the script stays. Undo brings the line back.") };
            if controls::button(ui, Icon::Delete, text).on_hover_text(tip).clicked() { *act = Some(Act::Unline(l.clone())) }
            if controls::button(ui, Icon::Eye, "Show").clicked() { *act = Some(Act::Line(l.clone())) }
            return;
        }
        let Some(d) = p.devices.first() else {
            // The sun needs a place, and that is asked for, not written into a file.
            if p.text.contains("latitude") { if controls::button_with(ui, Icon::Target, "Set the place...", controls::Tone::Primary, true, "").on_hover_text("From the project, from OvrC, or by the zip code").clicked() { *act = Some(Act::Where) } return }
            if controls::button(ui, Icon::Text, "Open the plan file").clicked() { *act = Some(Act::Go(Tab::Text)) }
            if ai.is_empty() && controls::button(ui, Icon::Ai, "Change with AI...").clicked() { *act = Some(Act::Ai(format!("Correct this: {}", p.text))) }
            return;
        };
        if p.choose && controls::button(ui, Icon::Driver, if p.driver.is_some() { "Take another..." } else { "Choose a driver..." }).clicked() { *act = Some(Act::Choose(p.devices.clone())) }
        if let Some(f) = &p.driver {
            if fetching(f) { states::busy(ui) } else if controls::button(ui, Icon::Download, "Get it").on_hover_text(format!("Fetch {f} from the maker's public driver database")).clicked() { *act = Some(Act::Fetch(vec![f.clone()])) }
        }
        if !p.choose && controls::button(ui, Icon::Eye, "Show").clicked() { *act = Some(Act::Device(d.clone())) }
    });
}

/// Finding a driver for devices of the plan.
#[derive(Default)]
pub struct Choose { /** It is for something new in this room. */ room: Option<String>, devices: Vec<String>, about: String, words: String, fresh: bool, pick: Option<usize> }

impl Choose {
    pub fn begin(&mut self, d: &Device, all: Vec<String>) {
        // What is known of it is where the search begins.
        let words = [&d.maker, &d.model].iter().filter(|s| !s.is_empty()).map(|s| s.as_str()).collect::<Vec<_>>().join(" ");
        // "Shades" are found as "shade".
        let one = |w: &str| if w.len() > 4 { w.strip_suffix('s').unwrap_or(w).to_string() } else { w.to_string() };
        let words = if !words.is_empty() { words } else if d.driver.is_empty() { d.name.split_whitespace().map(one).collect::<Vec<_>>().join(" ") } else { d.driver.rsplit_once('.').map_or(&*d.driver, |x| x.0).replace(['_', '-'], " ") };
        let about = if all.len() > 1 { format!("{} devices", all.len()) } else { d.said() };
        *self = Choose { devices: all, about, words, fresh: true, ..Default::default() };
    }
    /// For something new in this room: nothing is known of it.
    pub fn begin_new(&mut self, room: &str) { *self = Choose { room: Some(room.into()), about: format!("a new device in {room}"), fresh: true, ..Default::default() } }

    /// Answers what was chosen, and the file that has to be fetched first.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<(Act, Option<String>)> {
        if self.devices.is_empty() && self.room.is_none() { return None }
        let q = self.words.trim().to_string();
        let ask = |op: &str, more: area::Value| { let mut a = json!({ "q": q, "size": 40, "agents": false }); for (k, v) in more.as_object().into_iter().flatten() { a[k] = v.clone() } cx.ops.read::<Found>("drivers", op, a) };
        let (here, there) = if q.len() < 2 { (None, None) } else { (Some(ask("search", json!({ "with_file": true }))), Some(ask("online_search", json!({})))) };
        let busy = here.as_ref().is_some_and(|l| l.busy) || there.as_ref().is_some_and(|l| l.busy);
        let offline = there.as_ref().and_then(|l| l.error.as_ref()).map(|e| e.message.clone());
        let mine: Vec<Driver> = here.and_then(|l| l.value).map(|v| v.results.clone()).unwrap_or_default();
        let mut all: Vec<(Driver, bool)> = mine.iter().map(|d| (d.clone(), true)).collect();
        for d in there.and_then(|l| l.value).iter().flat_map(|v| &v.results) { if !mine.iter().any(|m| m.file.eq_ignore_ascii_case(&d.file)) { all.push((d.clone(), false)) } }
        if self.pick.is_some_and(|p| p >= all.len()) { self.pick = None }
        // `twice`: clicked again in the list, or Enter.
        let (mut twice, mut yes, mut no) = (false, false, false);
        let me = std::cell::RefCell::new(&mut *self);
        let open = dialog::show(ui.ctx(), &format!("A driver for {}", me.borrow().about), 620.0, |ui| {
            let me = &mut **me.borrow_mut();
            let r = controls::search(ui, &mut me.words, "Maker, model or kind of device", 0.0);
            if std::mem::take(&mut me.fresh) { r.request_focus() }
            if r.changed() { me.pick = None }
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("found").max_height(380.0).min_scrolled_height(380.0).auto_shrink([false, false]).show(ui, |ui| {
                if all.is_empty() {
                    if busy { states::loading(ui, "Looking...") } else { states::empty(ui, Icon::Driver, if q.len() < 2 { "Type what it is" } else { "No driver found" }, "Try the maker alone, or the kind of device.") }
                }
                for (i, (d, here)) in all.iter().enumerate() {
                    if offer(ui, d, *here, me.pick == Some(i)) { twice |= me.pick == Some(i); me.pick = Some(i) }
                }
            });
            if let Some(e) = &offline { controls::hint(ui, &format!("Only what is on this computer: {e}")); }
            // Enter takes the first one.
            if ui.input(|i| i.key_pressed(Key::Enter)) && !all.is_empty() { me.pick = Some(me.pick.unwrap_or(0)); twice = true }
        }, |ui| {
            let on = me.borrow().pick.is_some();
            yes = controls::button_with(ui, Icon::None, "Use this driver", controls::Tone::Primary, on, "Click one first").clicked();
            no = controls::button_with(ui, Icon::None, "Cancel", controls::Tone::Normal, true, "").clicked();
        });
        if (yes || twice) && let Some((d, here)) = self.pick.and_then(|p| all.get(p)) {
            if let Some(room) = self.room.take() { let name = if d.name.is_empty() { d.file.clone() } else { d.name.clone() }; return Some((Act::Card(room, Some((d.file.clone(), name))), (!here).then(|| d.file.clone()))) }
            return Some((Act::Driver(std::mem::take(&mut self.devices), d.file.clone()), (!here).then(|| d.file.clone())));
        }
        if no || !open { self.devices.clear(); self.room = None }
        None
    }
}

/// One driver to choose from. True when it was clicked.
fn offer(ui: &mut Ui, d: &Driver, here: bool, on: bool) -> bool {
    let c = colors();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    let name = if d.name.is_empty() { &d.file } else { &d.name };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let resp = resp.on_hover_text(&d.file);
    if on || resp.hovered() { ui.painter().rect_filled(r, CornerRadius::same(6), if on { c.select } else { c.row_hover }); }
    let up = egui::Rect::from_min_size(r.min, vec2(r.width(), 23.0));
    let ink = if on { c.select_text } else { c.text };
    Icon::Driver.paint(ui.painter(), egui::pos2(r.left() + 16.0, r.center().y), kit::sizes().icon, if on { ink } else if here { c.blue } else { c.faint });
    crate::grid::put(ui, up.translate(vec2(0.0, 1.0)), r.left() + 34.0, name, ink, r.width() - 200.0);
    let g = crate::grid::cut(ui, &format!("{} {}", d.manufacturer, d.model), small(), if on { ink } else { c.muted }, r.width() - 200.0);
    ui.painter().galley(egui::pos2(r.left() + 34.0, r.top() + 22.0), g, c.muted);
    let g = ui.painter().layout_no_wrap(if here { "On this computer".into() } else { "Will be fetched".to_string() }, small(), if on { ink } else if here { c.ok } else { c.faint });
    ui.painter().galley(egui::pos2(r.right() - 10.0 - g.size().x, r.center().y - g.size().y / 2.0), g, c.faint);
    resp.clicked()
}

/// A short remark, for what a page says about itself.
pub fn quiet(ui: &mut Ui, text: &str) { ui.label(RichText::new(text).font(small()).color(colors().muted)); }

#[cfg(test)]
mod tests {
    #[test]
    fn what_was_filled_in_alike_is_one_line() {
        let all: Vec<String> = (0..8).map(|i| format!("Kitchen/Light {i}: 50 watts")).chain(["Den/TV: port 80".into(), "The house has no town".into()]).collect();
        let v = super::alike(&all, &crate::data::Look::default());
        assert_eq!(v.len(), 3);
        assert!(v[0].0.starts_with("50 watts: Kitchen Light 0, ") && v[0].0.ends_with(" and 2 more") && v[0].1 == "Kitchen/Light 0" && v[1].0 == "port 80: Den TV" && v[2].0 == "The house has no town", "{v:?}");
    }
}
