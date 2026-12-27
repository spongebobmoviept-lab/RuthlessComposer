//! Whether a plan is on a controller, and where work goes on from then on. It only tells: nothing is skipped because of it.
use crate::data::Loaded;
use area::Cx;
use egui::Ui;
use kit::controls;

pub enum Go { Page(&'static str), Compare, /** The plan and the house side by side. */ Sides }

/// What is known about the project this plan became.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Where<'a> { /** It is on the controller that is connected, under the name it was loaded with. */ Here, /** No controller is connected, or it has not said yet what it holds. */ Unknown, /** It holds another one. */ Other(&'a str) }
/// `controller`: the one that is connected, by its own number. Two houses can have the same name; two controllers never have the same number.
pub fn at<'a>(l: &Loaded, connected: bool, controller: &str, project: &'a str) -> Where<'a> {
    let project = project.trim();
    let other = l.controller.as_deref().is_some_and(|c| !c.is_empty() && !controller.is_empty() && !c.eq_ignore_ascii_case(controller));
    if !connected || project.is_empty() { Where::Unknown } else if !other && project.eq_ignore_ascii_case(l.project.trim()) { Where::Here } else { Where::Other(project) }
}
/// The number of the controller that is connected. Empty: it has not said.
pub fn controller(cx: &Cx) -> String { cx.ops.status()["director"]["uuid"].as_str().unwrap_or("").to_string() }

/// The line under the title.
pub fn line(ui: &mut Ui, cx: &Cx, l: &Loaded) -> Option<Go> {
    let mut go = None;
    let place = at(l, cx.ops.is_connected(), &controller(cx), &cx.shared.project);
    let since = if l.same { "" } else { ", and changed since" };
    egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 12, top: 5, bottom: 1 }).show(ui, |ui| ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        match place {
            // Made from the house: nothing was ever loaded, and the two go on side by side.
            _ if l.made => { controls::hint(ui, &format!("Made from {} on {}{}.", l.project, l.when, match place { Where::Other(p) => format!(". This controller holds {p}"), _ => String::new() })); }
            Where::Unknown => { controls::hint(ui, &format!("Loaded on {} into {}{since}.", l.when, l.project)); }
            // Another house of the same name: the names alone would say it is this one.
            Where::Other(p) if p.eq_ignore_ascii_case(l.project.trim()) => { controls::hint(ui, &format!("Loaded on {} into {} on another controller{since}. This one also holds a house called {p}.", l.when, l.project)); }
            Where::Other(p) => { controls::hint(ui, &format!("Loaded on {} into {}{since}. This controller holds {p}.", l.when, l.project)); }
            Where::Here if l.same => {
                controls::hint(ui, &format!("Loaded on {}. From here on, work in", l.when));
                for (page, name, after) in [("system", "System Design", ","), ("connections", "Connections", "and"), ("script", "Programming", ": loading again replaces that work.")] {
                    if controls::link(ui, name).clicked() { go = Some(Go::Page(page)) }
                    // No gap before a comma.
                    if after.starts_with([',', ':']) { ui.add_space(-4.0) }
                    controls::hint(ui, after);
                }
            }
            Where::Here => { controls::hint(ui, &format!("Loaded on {}{since}. Loading again replaces everything on the controller, also what was done there.", l.when)); }
        }
        if place == Where::Here {
            ui.add_space(8.0);
            if controls::link(ui, "Plan and house side by side").on_hover_text("Every difference between the two, and each can go either way").clicked() { go = Some(Go::Sides) }
            ui.add_space(8.0);
            if controls::link(ui, "Compare with the controller").on_hover_text("Asks the controller whether it still has everything of this plan, and what was added there").clicked() { go = Some(Go::Compare) }
        }
    }));
    // It stays to be read after the dialog of the load is gone.
    let left = crate::send::not_set(&l.settings_refused, &l.properties, &l.not_put_on_the_controller);
    if !left.is_empty() && !l.made {
        egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 12, top: 1, bottom: 1 }).show(ui, |ui| for t in &left { kit::states::note(ui, kit::Icon::Warning, t) });
    }
    go
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_says_only_what_is_known() {
        let l = Loaded { project: "Lake House".into(), ..Default::default() };
        assert_eq!([at(&l, true, "", " lake house"), at(&l, false, "", "Lake House"), at(&l, true, "", ""), at(&l, true, "", "Cabin")], [Where::Here, Where::Unknown, Where::Unknown, Where::Other("Cabin")]);
        // A second house of the same name stands on another controller.
        let l = Loaded { controller: Some("000FFF11".into()), ..l };
        assert_eq!([at(&l, true, "000fff11", "Lake House"), at(&l, true, "000FFF22", "Lake House")], [Where::Here, Where::Other("Lake House")]);
    }
}
