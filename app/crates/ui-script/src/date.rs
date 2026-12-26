//! A day of the year: typed as year-month-day, or picked in a calendar. For the script and for the actions at its side.

use chrono::{Datelike, Days, Months, NaiveDate};
use kit::{Icon, colors, controls};
use egui::{RichText, Ui};

/// Today by the calendar of the house, the way it stands in an action.
pub fn today() -> String { kit::when::today().format("%Y-%m-%d").to_string() }
/// `value` is year-month-day, the way the date stands in an action.
pub fn date(ui: &mut Ui, name: &str, value: &mut String) -> bool {
    let me = ui.scope_id().with(("date", name));
    let mut changed = false;
    ui.horizontal(|ui| {
        let day = NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok();
        let r = controls::named(controls::field(ui, value, "year-month-day", 110.0), name);
        changed |= r.changed();
        if day.is_none() { ui.painter().rect_stroke(r.rect, 5.0, egui::Stroke::new(1.5, colors().danger), egui::StrokeKind::Inside); }
        let open = controls::icon_button(ui, Icon::Scheduler, "Pick the day in a calendar");
        let today = kit::when::today();
        let mut month = ui.data(|d| d.get_temp::<NaiveDate>(me)).unwrap_or(day.unwrap_or(today));
        if open.clicked() { month = day.unwrap_or(today) }
        egui::Popup::menu(&open).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            if let Some(d) = calendar(ui, &mut month, day, today) { *value = d.format("%Y-%m-%d").to_string(); changed = true; ui.close() }
        });
        ui.data_mut(|d| d.insert_temp(me, month));
        if let Some(d) = day { controls::hint(ui, &kit::when::weekday(d)); }
    });
    changed
}
fn calendar(ui: &mut Ui, month: &mut NaiveDate, now: Option<NaiveDate>, today: NaiveDate) -> Option<NaiveDate> {
    let mut out = None;
    ui.horizontal(|ui| {
        if controls::icon_button(ui, Icon::Left, "Month before").clicked() { *month = *month - Months::new(1) }
        ui.label(month.format("%B %Y").to_string());
        if controls::icon_button(ui, Icon::Right, "Month after").clicked() { *month = *month + Months::new(1) }
    });
    egui::Grid::new("days").spacing([2.0, 2.0]).show(ui, |ui| {
        for d in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] { controls::hint(ui, d); }
        ui.end_row();
        let one = month.with_day(1).unwrap_or(*month);
        let first = one - Days::new(one.weekday().num_days_from_sunday() as u64);
        for k in 0..42 {
            let d = first + Days::new(k);
            let ink = if d == today { colors().accent_hover } else if d.month() == month.month() { colors().text } else { colors().faint };
            if ui.add(egui::Button::selectable(Some(d) == now, RichText::new(d.day().to_string()).color(ink))).clicked() { out = Some(d) }
            if k % 7 == 6 { ui.end_row() }
        }
    });
    out
}
