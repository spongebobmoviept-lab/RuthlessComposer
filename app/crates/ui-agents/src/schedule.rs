//! Scheduler: a list, and the same events as a day, a week or a month.
use crate::does::{self, Thing};
use crate::gone::Of;
use crate::parts::{free_name, keys, small};
use crate::place;
use crate::work::{Plan, Then, Work, b, i, list, s};
use area::script::EventRef;
use area::{Cx, Msg, Value, json};
use chrono::{Datelike, Days, Local, Months, NaiveDate, TimeZone};
use egui::{Key, RichText, Ui, vec2};
use kit::pickers::parse_time;
use kit::when::{self, clock as show_time, day as written};
use kit::{Column, Icon, Table, colors, controls, menu, states};
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Default)]
enum View { #[default] List, Day, Week, Month }
#[derive(Default)]
pub struct Schedule { view: View, table: Table, day: Option<NaiveDate>, draft: Option<Draft>, /** Also the events of other agents. */ others: bool, /** The event that was just made, until the list has it. */ made: Option<i64>, /** The month the small calendar shows, when it is another one than that of the day. */ month: Option<NaiveDate>, /** The events the calendar showed last, so that no button works on one nobody sees. */ seen: Vec<i64>, /** The day whose hours were brought to the first event. */ scrolled: Option<NaiveDate> }
/// What was asked for on an event in the list or the calendar.
enum Do { Edit(i64), Copy(i64), Program(i64), Flip(i64), Delete(i64) }
/// Made by another agent, which may need it or put it back.
fn other(e: &Value) -> bool { i(e, "creator_id") > 0 && !["", "Scheduler"].contains(&s(e, "creator")) }

const COLS: &[Column] = &[Column::new("name", "Name", 200.0).grow(), Column::new("time", "Time", 185.0), Column::new("start", "Start Date", 130.0), Column::new("repeat", "Repeats", 190.0), Column::new("end", "End Date", 90.0), Column::new("next", "Next Occurrence", 190.0), Column::new("by", "Made by", 110.0)];
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [(u32, &str); 12] = [(1, "January"), (2, "February"), (3, "March"), (4, "April"), (5, "May"), (6, "June"), (7, "July"), (8, "August"), (9, "September"), (10, "October"), (11, "November"), (12, "December")];
/// The same day in another month, or its last day when the month is shorter.
fn in_month(year: i32, month: u32, day: u32) -> NaiveDate { (1..=day.clamp(1, 31)).rev().find_map(|d| NaiveDate::from_ymd_opt(year, month, d)).unwrap_or_else(Schedule::today) }
const WEEKDAYS: [(i64, &str); 7] = [(1, "Sunday"), (2, "Monday"), (3, "Tuesday"), (4, "Wednesday"), (5, "Thursday"), (6, "Friday"), (7, "Saturday")];

fn date_of(v: &Value) -> Option<NaiveDate> { NaiveDate::from_ymd_opt(i(v, "year") as i32, i(v, "month") as u32, i(v, "day") as u32) }
fn date_json(d: NaiveDate) -> Value { json!({ "day": d.day(), "month": d.month(), "year": d.year() }) }
fn short(d: NaiveDate) -> String { format!("{}/{}/{}", d.month(), d.day(), d.year()) }
fn parse(t: &str) -> Option<NaiveDate> { ["%m/%d/%Y", "%m/%d/%y", "%Y-%m-%d"].iter().find_map(|f| NaiveDate::parse_from_str(t.trim(), f).ok()) }
/// The same with the time it is today, when it goes by the sun: "30 min before sunset, today 5:10 PM".
fn time_today(e: &Value, sun: Option<&Value>) -> String {
    let t = time_text(e);
    match sun.and_then(|v| place::at_sun(v, i(e, "offset"), i(e, "offset_minutes"))) { Some(at) => format!("{t}, today {at}"), None => t }
}
/// What a person says for the time of an entry.
pub fn time_text(e: &Value) -> String {
    let (m, sun) = (i(e, "offset_minutes"), if i(e, "offset") == 1 { "sunrise" } else { "sunset" });
    let mut t = if i(e, "offset") == 0 { show_time(m.max(0) as u32) } else if m == 0 { format!("At {sun}") } else { format!("{} min {} {sun}", m.abs(), if m < 0 { "before" } else { "after" }) };
    if i(e, "randomize") > 0 { t += &format!(", up to {} min off", i(e, "randomize")) }
    t
}
pub fn repeat_text(e: &Value) -> String {
    let (rate, mask) = (i(e, "rate").max(1), i(e, "daymask"));
    let every = |one: &str, many: &str| if rate == 1 { format!("Every {one}") } else { format!("Every {rate} {many}") };
    match i(e, "frequency") {
        0 => "Once".into(), 1 => every("day", "days"), 3 => every("month", "months"), 4 => every("year", "years"),
        _ => {
            let days = match mask & 127 { 127 | 0 => String::new(), 62 => "weekdays".into(), 65 => "weekends".into(), m => (0..7).filter(|d| m >> d & 1 == 1).map(|d| DAYS[d as usize]).collect::<Vec<_>>().join(", ") };
            if rate == 1 { if days.is_empty() { "Every day of the week".into() } else { let mut c = days.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() } } else { format!("Every {rate} weeks{}{days}", if days.is_empty() { "" } else { ": " }) }
        }
    }
}
fn start_text(e: &Value) -> String {
    let Some(d) = date_of(&e["start_date"]) else { return String::new() };
    match i(e, "start_period") { 0 => written(d), p => format!("{} {} of {}", ["", "First", "Second", "Third", "Fourth", "Last"][p.clamp(0, 5) as usize], DAYS[(i(e, "start_weekday") - 1).clamp(0, 6) as usize], d.format("%B")) }
}
/// What the fields of the window add up to, in one sentence.
fn adds_up(e: &Value, sun: Option<&Value>) -> String {
    if !b(e, "enabled") { return "Does not run: it is switched off.".into() }
    let small = |t: String| { let mut c = t.chars(); c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default() };
    let time = if i(e, "offset") == 0 { format!("at {}", time_text(e)) } else { small(time_today(e, sun)) };
    let often = repeat_text(e);
    let often = if DAYS.iter().any(|d| often.starts_with(d)) { format!("on {often}") } else { small(often) };
    let once = i(e, "frequency") == 0;
    let start = if i(e, "start_period") == 0 { start_text(e) } else { format!("the {}", small(start_text(e))) };
    let end = date_of(&e["end_date"]).map(|d| format!(" until {}", written(d))).unwrap_or_default();
    format!("Runs {time}, {often}, {} {start}{end}.", if once { "on" } else { "from" })
}
fn next_text(e: &Value) -> String {
    let n = &e["next"];
    if !b(e, "enabled") { return "Off".into() }
    if b(e, "never") { return "Never".into() }
    date_of(n).map(|d| format!("{} {}, {}", d.format("%a, %b"), d.day(), show_time((i(n, "hour") * 60 + i(n, "min")) as u32))).unwrap_or_else(|| "Not again".into())
}

/// The event that is being made or changed.
struct Draft { id: Option<i64>, was: Value, name: String, enabled: bool, offset: i64, clock: String, shift: String, before: bool, random: String, start: String, period: i64, weekday: i64, freq: i64, rate: String, mask: i64, stops: bool, stop: String }
impl Draft {
    fn new(day: NaiveDate) -> Draft { Draft { id: None, was: Value::Null, name: String::new(), enabled: true, offset: 0, clock: show_time(480), shift: "0".into(), before: false, random: "0".into(), start: short(day), period: 0, weekday: 1, freq: 1, rate: "1".into(), mask: 127, stops: false, stop: short(day + Days::new(30)) } }
    fn of(e: &Value) -> Draft {
        let (o, m) = (i(e, "offset"), i(e, "offset_minutes"));
        let start = date_of(&e["start_date"]).unwrap_or_else(Schedule::today);
        let end = date_of(&e["end_date"]);
        Draft { id: Some(i(e, "event_id")), was: e.clone(), name: s(e, "name").into(), enabled: b(e, "enabled"), offset: o, clock: show_time(if o == 0 { m.max(0) as u32 } else { 480 }), shift: if o == 0 { "0".into() } else { m.abs().to_string() }, before: o != 0 && m < 0, random: i(e, "randomize").to_string(), start: short(start), period: i(e, "start_period"), weekday: i(e, "start_weekday").max(1), freq: i(e, "frequency"), rate: i(e, "rate").max(1).to_string(), mask: i(e, "daymask"), stops: end.is_some(), stop: short(end.unwrap_or(start + Days::new(30))) }
    }
    /// A new event with the times of this one.
    fn copy<'a>(e: &Value, all: impl Iterator<Item = &'a Value>) -> Draft { Draft { id: None, was: Value::Null, name: free_name(s(e, "name"), all.map(|x| s(x, "name")), 0), ..Draft::of(e) } }
    /// The arguments of `schedule_save`, or why it cannot be saved yet.
    fn args(&self) -> Result<Value, &'static str> {
        let num = |t: &str| t.trim().parse::<i64>().ok().filter(|n| *n >= 0);
        if self.name.trim().is_empty() { return Err("Give it a name") }
        let start = parse(&self.start).ok_or("Write the start date as 12/31/2027")?;
        let clock = if self.offset == 0 { parse_time(&self.clock).ok_or("Write the time as 11:00 PM or 23:00")? } else { 0 };
        // The limits of the controller's own editor.
        let shift = num(&self.shift).filter(|n| *n <= 360).ok_or("Minutes before or after the sun: a whole number from 0 to 360")?;
        let random = num(&self.random).filter(|n| *n <= 60).ok_or("Randomize time: a whole number from 0 to 60 minutes")?;
        let rate = num(&self.rate).filter(|n| (1..=100).contains(n)).ok_or("Repeats every: a whole number from 1 to 100")?;
        if self.freq == 2 && self.mask & 127 == 0 { return Err("Pick at least one day") }
        let end = if self.stops && self.freq != 0 { let d = parse(&self.stop).ok_or("Write the stop date as 12/31/2027")?; if d < start { return Err("The stop date is before the start date") } Some(d) } else { None };
        let mut v = json!({ "name": self.name.trim(), "enabled": self.enabled, "offset": self.offset, "offset_minutes": if self.offset == 0 { clock as i64 } else if self.before { -shift } else { shift }, "randomize": random, "start_date": date_json(start), "start_period": self.period, "frequency": self.freq, "rate": rate, "daymask": self.mask, "end_date": end.map(date_json) });
        if self.period != 0 { v["start_weekday"] = json!(self.weekday) }
        if let Some(id) = self.id { v["event_id"] = json!(id) }
        Ok(v)
    }
}
/// The same fields out of a stored entry, to go back to it.
fn stored(e: &Value) -> Value {
    let mut v = json!({});
    for k in ["event_id", "name", "enabled", "offset", "offset_minutes", "randomize", "start_period", "frequency", "rate", "daymask"] { v[k] = e[k].clone() }
    for k in ["start_date", "end_date"] { v[k] = date_of(&e[k]).map(date_json).unwrap_or_default() }
    if i(e, "start_period") != 0 { v["start_weekday"] = e["start_weekday"].clone() }
    v
}

impl Schedule {
    /// Also what other agents put there.
    pub fn show_others(&mut self) { self.others = true }
    /// By the calendar of the house: where the project is may be a day ahead.
    fn today() -> NaiveDate { when::today() }
    pub fn new_event(&mut self) { self.draft = Some(Draft::new(self.day.unwrap_or_else(Self::today))) }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        let day = self.day.unwrap_or_else(Self::today);
        let all = cx.ops.read::<Value>("agents", "schedule", json!({}));
        let others = all.value.iter().flat_map(|v| list(v, "entries")).filter(|e| !b(e, "hidden") && other(e)).count();
        let sun = cx.ops.read::<Value>("agents", "sun", json!({ "year": day.year(), "month": day.month(), "day": day.day() })).value;
        // The new event is selected as soon as the list has it. Until then no button works on another one.
        if let Some(v) = work.take(Then::ShowRow) {
            self.made = v["entry"]["event_id"].as_i64();
            if self.view != View::List && let Some(d) = date_of(&v["entry"]["next"]).or_else(|| date_of(&v["entry"]["start_date"])) { (self.day, self.month, self.scrolled) = (Some(d), None, None) }
        }
        if let Some(id) = self.made && all.value.iter().flat_map(|v| list(v, "entries")).any(|e| i(e, "event_id") == id) { self.made = None; self.table.filter.clear(); self.table.select(id) }
        let one = self.table.one().filter(|_| self.made.is_none()).and_then(|id| all.value.iter().flat_map(|v| list(v, "entries")).find(|e| i(e, "event_id") == id && !b(e, "hidden")).cloned());
        let one = one.as_ref();
        // In the calendar only an event that can be seen there.
        let one = one.filter(|e| self.view == View::List || self.seen.contains(&i(e, "event_id")));
        controls::toolbar(ui, |ui| {
            let room = ui.available_width();
            controls::segments(ui, &mut self.view, &[(View::List, "List"), (View::Day, "Day"), (View::Week, "Week"), (View::Month, "Month")]);
            if controls::primary(ui, Icon::Add, "Add event").clicked() { self.new_event() }
            {
                let (on, why) = match one { None => (false, "Select an event first"), Some(e) if b(e, "locked") => (false, "Locked by the agent that made it"), _ => (true, "") };
                if controls::button_with(ui, Icon::Edit, "Edit", controls::Tone::Quiet, on, why).clicked() { self.draft = one.map(Draft::of) }
                if controls::button_with(ui, Icon::Duplicate, "Copy", controls::Tone::Quiet, one.is_some(), "Select an event first").on_hover_text("A new event with the same times. What it does is not copied").clicked() && let Some(e) = one { self.draft = Some(Draft::copy(e, all.value.iter().flat_map(|v| list(v, "entries")))) }
                if controls::button_with(ui, Icon::Delete, "Delete", controls::Tone::Quiet, on, why).clicked() && let Some(e) = one { delete(work, agent, e) }
                if controls::button_with(ui, Icon::AreaProgramming, does::OPEN, controls::Tone::Quiet, one.is_some(), "Select an event first").clicked() && let Some(e) = one { program(cx, agent, e) }
                let left = ui.available_width();
                if self.view == View::List { controls::search(ui, &mut self.table.filter, "Find an event", (left - if room > 900.0 { 190.0 } else { 0.0 }).clamp(80.0, 200.0)); }
            }
            if let Some(sun) = &sun
                && ui.available_width() > 180.0 { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| for (k, icon, t) in [("sunset", Icon::Moon, "Sunset"), ("sunrise", Icon::Sunrise, "Sunrise")] {
                    let v = &sun[k];
                    if v.is_object() { controls::hint(ui, &show_time((i(v, "hour") * 60 + i(v, "min")) as u32)).on_hover_text(t); icon.show_with(ui, 14.0, colors().warn).on_hover_text(t); ui.add_space(6.0); }
                }); }
        });
        if let Some(t) = when::apart() { controls::padded(ui, |ui| small(ui, &format!("{t}. All times here are those of the house."))) }
        place::missing(ui, cx, false);
        if others > 0 { controls::toolbar(ui, |ui| { controls::switch(ui, &mut self.others, &format!("Show {others} {} made by other agents", if others == 1 { "event" } else { "events" })).on_hover_text("The updates of drivers and of the controller make events of their own"); }); }
        let Some(all) = all.show(ui, cx.ops, "Reading the schedule...") else { return };
        let entries: Vec<&Value> = list(&all, "entries").iter().filter(|e| !b(e, "hidden") && (self.others || !other(e))).collect();
        if self.view == View::List { self.list(ui, cx, work, &entries, agent) } else { self.calendar(ui, cx, work, &entries, day, agent) }
        self.dialog(cx, work);
    }

    fn list(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, entries: &[&Value], agent: i64) {
        let wide = ui.available_width() > 900.0;
        let today = place::sun(cx);
        let cols: Vec<Column> = COLS.iter().filter(|c| match c.key { "by" => self.others, "start" | "end" => wide, _ => true }).copied().collect();
        if self.table.one().is_none() && self.made.is_none() && let Some(e) = entries.first() { self.table.select(i(e, "event_id")) }
        let [top, bottom] = kit::split::rows(ui, "agents.schedule", [kit::Size::Rest(140.0), kit::Size::Fixed(230.0, 90.0)]);
        let one = self.table.one().filter(|_| self.made.is_none()).and_then(|id| entries.iter().find(|e| i(e, "event_id") == id).copied());
        let out = kit::pane(ui, top, |ui| self.table.view(&cols, entries.len(), |r| i(entries[r], "event_id")).single().empty(if entries.is_empty() { "No events yet." } else { "No event fits." })
            .icon(|r| (Icon::Scheduler, if b(entries[r], "enabled") { None } else { Some(colors().faint) }))
            .tone(|r| (!b(entries[r], "enabled")).then(|| colors().muted))
            .text(|r, c| { let e = entries[r]; match cols[c].key { "name" => s(e, "name").into(), "time" => time_today(e, today.as_deref()).into(), "start" => start_text(e).into(), "repeat" => repeat_text(e).into(), "end" => date_of(&e["end_date"]).map(written).unwrap_or_else(|| "Never".into()).into(), "next" => next_text(e).into(), _ => if other(e) { Cow::from(s(e, "creator")) } else { "".into() } } })
            .show(ui));
        if out.changed { self.made = None }
        let mut what = None;
        out.menu(|ui, id| if let Some(e) = entries.iter().find(|e| i(e, "event_id") == id) { what = event_menu(ui, e) });
        self.act(cx, work, entries, agent, what);
        if keys(ui, out.focused) && ui.input(|k| k.key_pressed(egui::Key::Delete)) && let Some(e) = one.filter(|e| !b(e, "locked")) { delete(work, agent, e) }
        if let Some(id) = out.activated { self.draft = entries.iter().find(|e| i(e, "event_id") == id && !b(e, "locked")).map(|e| Draft::of(e)) }
        kit::pane(ui, bottom, |ui| {
            if self.made.is_some() { return states::loading(ui, "Reading the new event...") }
            let Some(e) = one else { kit::states::empty(ui, Icon::Scheduler, "No event selected", "Select an event to see what it does."); return };
            controls::pane_title(ui, s(e, "name"), |_| {});
            let id = i(e, "event_id");
            does::show(ui, cx, Thing { agent, id, name: s(e, "name"), one: "event" }, &[(id, "Script")], "Nothing changes this event.");
        });
    }

    fn act(&mut self, cx: &mut Cx, work: &mut Work, entries: &[&Value], agent: i64, what: Option<Do>) {
        let Some(what) = what else { return };
        let (Do::Edit(id) | Do::Copy(id) | Do::Program(id) | Do::Flip(id) | Do::Delete(id)) = what;
        let Some(e) = entries.iter().find(|e| i(e, "event_id") == id) else { return };
        match what {
            Do::Program(_) => program(cx, agent, e),
            Do::Copy(_) => self.draft = Some(Draft::copy(e, entries.iter().copied())),
            _ if b(e, "locked") => kit::toast::error(cx.ctx, "This event is locked by the agent that made it."),
            Do::Edit(_) => self.draft = Some(Draft::of(e)),
            Do::Delete(_) => delete(work, agent, e),
            Do::Flip(_) => { let (on, a) = (b(e, "enabled"), |v: bool| json!({ "event_id": id, "enabled": v })); work.go(cx, Plan::new("schedule_save", a(!on), format!("{} is {}", s(e, "name"), if on { "off" } else { "on" })).back(a(on))) }
        }
    }

    fn calendar(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, entries: &[&Value], day: NaiveDate, agent: i64) {
        // The small month stands at the left, as in Composer, where there is room for it.
        if ui.available_width() < 700.0 { return self.days(ui, cx, work, entries, day, agent) }
        let [left, main] = kit::split::columns(ui, "agents.calendar", [kit::Size::Fixed(250.0, 244.0), kit::Size::Rest(420.0)]);
        kit::pane(ui, left, |ui| controls::padded(ui, |ui| {
            let mut m = self.month.unwrap_or(day);
            if let Some(d) = month(ui, &mut m, day) { self.day = Some(d); self.month = None } else { self.month = (m.with_day(1) != day.with_day(1)).then_some(m) }
            ui.add_space(4.0);
            if controls::link(ui, &format!("Today: {}", written(Self::today()))).clicked() { (self.day, self.month) = (None, None) }
        }));
        kit::pane(ui, main, |ui| self.days(ui, cx, work, entries, day, agent));
    }
    fn days(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, entries: &[&Value], day: NaiveDate, agent: i64) {
        let sunday = |d: NaiveDate| d - Days::new(d.weekday().num_days_from_sunday() as u64);
        let first = day.with_day(1).unwrap_or(day);
        let (from, n) = match self.view { View::Day => (day, 1), View::Week => (sunday(day), 7), _ => { let f = sunday(first); (f, ((first + Months::new(1) - f).num_days() + 6) / 7 * 7) } };
        let to = from + Days::new(n as u64);
        controls::toolbar(ui, |ui| {
            let step = |d: NaiveDate, back: bool| match (self.view, back) { (View::Month, true) => d - Months::new(1), (View::Month, false) => d + Months::new(1), (_, true) => d - Days::new(n as u64), _ => d + Days::new(n as u64) };
            for (icon, t, back) in [(Icon::Left, "Earlier", true), (Icon::Right, "Later", false)] { if controls::icon_button(ui, icon, t).clicked() { (self.day, self.month) = (Some(step(day, back)), None) } }
            if controls::button(ui, Icon::Scheduler, "Today").clicked() { (self.day, self.month) = (None, None) }
            let last = to - Days::new(1);
            ui.label(RichText::new(match self.view { View::Day => day.format("%A, %B %-d, %Y").to_string(), View::Week => format!("{} - {}", from.format("%B %-d"), last.format("%B %-d, %Y")), _ => day.format("%B %Y").to_string() }).font(kit::theme::body_medium()).color(colors().strong));
        });
        let args = json!({ "from_year": from.year(), "from_month": from.month(), "from_day": from.day(), "to_year": to.year(), "to_month": to.month(), "to_day": to.day() });
        let Some(all) = cx.ops.read::<Value>("agents", "schedule_occurrences", args).show(ui, cx.ops, "Reading the calendar...") else { return };
        // The controller also counts the ones that are switched off.
        let on = |o: &&Value| entries.iter().any(|e| i(e, "event_id") == i(o, "event_id") && b(e, "enabled"));
        let mut at: Vec<(NaiveDate, i64, &Value)> = list(&all, "occurrences").iter().filter(on).filter_map(|o| Some((date_of(o)?, i(o, "hour") * 60 + i(o, "min"), o)))
            // The controller counts the day after the last one too.
            .filter(|a| a.0 >= from && a.0 < to).collect();
        at.sort_by_key(|a| (a.0, a.1));
        self.seen = at.iter().map(|a| i(a.2, "event_id")).collect();
        let chosen = self.table.one();
        let (mut open, mut new, mut what) = (None, None, None);
        if self.view == View::Day { self.hours(ui, &at, entries, day, chosen, &mut open, &mut new, &mut what) } else {
        let (cols, weeks) = (7, n / 7);
        let area = ui.available_rect_before_wrap().shrink(6.0);
        let head = 20.0;
        let size = vec2(area.width() / cols as f32, (area.height() - head) / weeks as f32);
        let today = Self::today();
        for k in 0..n {
            let d = from + Days::new(k as u64);
            let (row, col) = (k / cols, k % cols);
            if row == 0 { ui.painter().text(area.min + vec2(size.x * (col as f32 + 0.5), 10.0), egui::Align2::CENTER_CENTER, DAYS[col as usize], kit::theme::small(), colors().muted); }
            let r = egui::Rect::from_min_size(area.min + vec2(size.x * col as f32, head + size.y * row as f32), size).shrink(1.5);
            ui.painter().rect(r, 5.0, if d == today { colors().row_hover } else { colors().pane }, egui::Stroke::new(1.0, if d == today { colors().accent } else { colors().line }), egui::StrokeKind::Inside);
            if ui.interact(r, ui.scope_id().with(("cell", k)), egui::Sense::click()).double_clicked() { new = Some((d, 480)) }
            let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("day", k)).max_rect(r.shrink(5.0)));
            u.set_clip_rect(r.intersect(ui.clip_rect()));
            u.spacing_mut().item_spacing.y = 1.0;
            let ink = if d == today { colors().accent_hover } else if self.view == View::Month && d.month() != day.month() { colors().faint } else { colors().text };
            { u.label(RichText::new(d.day().to_string()).font(kit::theme::body_medium()).color(ink)); }
            let of_day: Vec<_> = at.iter().filter(|a| a.0 == d).collect();
            // A name that does not fit goes on in the next line, where the day has room: two of them often differ at the end.
            let line = |t: &str, rows: usize, u: &Ui| { let mut j = egui::text::LayoutJob::simple(t.into(), kit::theme::small(), colors().text, u.available_width()); j.wrap.max_rows = rows; let g = u.painter().layout_job(j.clone());
                // Still too long: it is cut in the middle, the end stays.
                if rows == 1 && g.elided && let Some(short) = (1..t.chars().count()).map(|n| middle(t, n)).find(|t| u.painter().layout_no_wrap(t.clone(), kit::theme::small(), colors().text).size().x <= u.available_width()) { j = egui::text::LayoutJob::simple(short, kit::theme::small(), colors().text, f32::INFINITY); return u.painter().layout_job(j) }
                g };
            let said = |m: i64, o: &Value| format!("{} {}", brief(m as u32), s(o, "name"));
            let most = if self.view == View::Week { 3 } else { 2 };
            let need: f32 = of_day.iter().map(|(_, m, o)| line(&said(*m, o), most, &u).size().y + 4.0).sum();
            let most = if need <= r.height() - 34.0 { most } else { 1 };
            // As many lines as really go under the number of the day.
            let tall = line("Xg", 1, &u).size().y + u.spacing().item_spacing.y;
            let fit = if most > 1 { of_day.len() } else { ((u.max_rect().bottom() - u.cursor().top() + u.spacing().item_spacing.y) / tall).max(1.0) as usize };
            let shown = visible(of_day.len(), fit, of_day.iter().position(|a| chosen == Some(i(a.2, "event_id"))));
            for (_, m, o) in shown.iter().map(|n| of_day[*n]) {
                let id = i(o, "event_id");
                let t = format!("{}  {}", show_time(*m as u32), s(o, "name"));
                let back = u.painter().add(egui::Shape::Noop);
                let g = line(&said(*m, o), most, &u);
                let r = u.add(egui::Label::new(g).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&t);
                // Said in full, not with the short time.
                ui.ctx().accesskit_node_builder(r.id, |n| n.set_value(t.clone()));
                if chosen == Some(id) { u.painter().set(back, egui::Shape::rect_filled(r.rect.expand2(vec2(3.0, 1.0)), 3.0, colors().accent_soft)); }
                self.touched(&r, id, entries, &mut open, &mut what);
            }
            if of_day.len() > shown.len() && u.add(egui::Label::new(RichText::new(format!("{} more", of_day.len() - shown.len())).font(kit::theme::small()).color(colors().accent_hover)).sense(egui::Sense::click())).clicked() { self.day = Some(d); self.view = View::Day }
        }
        ui.advance_cursor_after_rect(area);
        }
        if ui.memory(|m| m.focused().is_none() && m.top_modal_layer().is_none()) && let Some(id) = chosen.filter(|id| self.seen.contains(id)) {
            if ui.input(|k| k.key_pressed(Key::Delete)) { what = Some(Do::Delete(id)) }
            if ui.input(|k| k.key_pressed(Key::Enter)) { open = Some(id) }
        }
        if let Some((d, m)) = new { let mut n = Draft::new(d); n.clock = show_time(m as u32); self.draft = Some(n) }
        self.act(cx, work, entries, agent, what.or(open.map(Do::Edit)));
    }

    /// One click selects, two open it, the right button has the menu: as in the list.
    fn touched(&mut self, r: &egui::Response, id: i64, entries: &[&Value], open: &mut Option<i64>, what: &mut Option<Do>) {
        if r.clicked() || r.secondary_clicked() { self.table.select(id) }
        if r.double_clicked() { *open = Some(id) }
        if let Some(e) = entries.iter().find(|e| i(e, "event_id") == id) { menu::context(r, |ui| if let Some(w) = event_menu(ui, e) { *what = Some(w) }) }
    }
    /// One day with its hours: every event stands at its time. Those at the same time stand side by side.
    #[allow(clippy::too_many_arguments)]
    fn hours(&mut self, ui: &mut Ui, at: &[(NaiveDate, i64, &Value)], entries: &[&Value], day: NaiveDate, chosen: Option<i64>, open: &mut Option<i64>, new: &mut Option<(NaiveDate, i64)>, what: &mut Option<Do>) {
        const HOUR: f32 = 46.0;
        const TALL: f32 = 23.0;
        let mut area = egui::ScrollArea::vertical().id_salt("hours").auto_shrink(false);
        // The day opens at its first event, or in the morning.
        if self.scrolled != Some(day) { self.scrolled = Some(day); let first = at.first().map_or(7 * 60, |a| a.1); area = area.vertical_scroll_offset(((first as f32 / 60.0 - 1.0) * HOUR).max(0.0)) }
        area.show(ui, |ui| {
            let (all, back) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0 * HOUR + 8.0), egui::Sense::click());
            let (c, left) = (colors(), all.left() + 66.0);
            let y = |m: i64| all.top() + 4.0 + m as f32 / 60.0 * HOUR;
            for h in 0..24 {
                ui.painter().hline(left..=all.right() - 8.0, y(h * 60), egui::Stroke::new(1.0, c.line));
                ui.painter().text(egui::pos2(left - 8.0, y(h * 60)), if h == 0 { egui::Align2::RIGHT_TOP } else { egui::Align2::RIGHT_CENTER }, show_time(h as u32 * 60), kit::theme::small(), c.muted);
            }
            if day == Self::today() { use chrono::Timelike; let n = when::now().house().plain().unwrap_or_default(); ui.painter().hline(left..=all.right() - 8.0, y((n.hour() * 60 + n.minute()) as i64), egui::Stroke::new(1.5, c.accent)); }
            if back.double_clicked() && let Some(p) = back.interact_pointer_pos() { *new = Some((day, (((p.y - all.top() - 4.0) / HOUR * 2.0).floor() as i64 * 30).clamp(0, 1410))) }
            let places = side_by_side(&at.iter().map(|a| a.1).collect::<Vec<_>>(), (TALL / HOUR * 60.0).ceil() as i64);
            for ((_, m, o), (k, of)) in at.iter().zip(places) {
                let id = i(o, "event_id");
                let w = (all.right() - 10.0 - left - 4.0) / of as f32;
                let top = y(*m).min(all.bottom() - TALL);
                let r = egui::Rect::from_min_size(egui::pos2(left + 4.0 + w * k as f32, top), vec2(w - 3.0, TALL - 1.0));
                let hit = ui.interact(r, ui.scope_id().with(("event", id, *m)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let t = format!("{}  {}", show_time(*m as u32), s(o, "name"));
                hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &t));
                let on = chosen == Some(id);
                ui.painter().rect(r, 4.0, if on { c.accent_soft } else { c.row_hover }, egui::Stroke::new(1.0, if on { c.accent } else { c.line }), egui::StrokeKind::Inside);
                ui.painter().with_clip_rect(r.shrink(3.0).intersect(ui.clip_rect())).text(r.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, &t, kit::theme::body(), c.text);
                self.touched(&hit.on_hover_text(&t), id, entries, open, what);
            }
        });
    }

    fn dialog(&mut self, cx: &mut Cx, work: &mut Work) {
        let Some(mut d) = self.draft.take() else { return };
        let ready = d.args();
        let sun = if d.offset == 0 { None } else { place::sun(cx) };
        let (mut save, mut close) = (false, false);
        let open = crate::parts::window(cx.ctx, if d.id.is_some() { "Edit event" } else { "Add event" }, 540.0, |ui| {
            // The cursor stands in the name, so that typing is the first thing that works.
            controls::row(ui, "Name", |ui| { let r = controls::field(ui, &mut d.name, "", 300.0); controls::start_here(controls::named(r, "Event name")) });
            controls::row(ui, "Enabled", |ui| controls::switch_named(ui, &mut d.enabled, "", "Enabled"));
            controls::row(ui, "Time", |ui| {
                controls::choice(ui, "Time", &mut d.offset, &[(0, "Time"), (1, "Sunrise"), (2, "Sunset")], 110.0);
                if d.offset == 0 { clock(ui, &mut d.clock); controls::hint(ui, "11 pm or 23:00"); } else {
                    let r = controls::field(ui, &mut d.shift, "0", 46.0); controls::named(r, "Minutes from the sun");
                    controls::hint(ui, "min");
                    controls::choice(ui, "Before or after", &mut d.before, &[(true, "before"), (false, "after")], 80.0);
                }
            });
            controls::row(ui, "Randomize time by +/-", |ui| { let r = controls::field(ui, &mut d.random, "0", 46.0); controls::named(r, "Randomize time by +/-"); controls::hint(ui, "min, so the house looks lived in") });
            controls::row(ui, "Start Date", |ui| {
                controls::choice(ui, "Start kind", &mut d.period, &[(0, "Start on"), (1, "First"), (2, "Second"), (3, "Third"), (4, "Fourth"), (5, "Last")], 104.0);
                if d.period == 0 { date(ui, "Start Date", &mut d.start) } else { controls::choice(ui, "Weekday", &mut d.weekday, &WEEKDAYS, 108.0); }
            });
            // "The second Sunday of December 2026": a month and a year, as Composer asks. The day of the stored date stays as it is.
            if d.period != 0 { controls::row(ui, "", |ui| {
                controls::hint(ui, "of");
                let now = parse(&d.start).unwrap_or_else(Schedule::today);
                let (mut m, mut y) = (now.month(), now.year());
                let this = Schedule::today().year();
                let years: Vec<(i32, String)> = (this.min(y)..=(this + 10).max(y)).map(|y| (y, y.to_string())).collect();
                let years: Vec<(i32, &str)> = years.iter().map(|(y, t)| (*y, t.as_str())).collect();
                let a = controls::choice(ui, "Start month", &mut m, &MONTHS, 112.0);
                let b = controls::choice(ui, "Start year", &mut y, &years, 78.0);
                if a || b { d.start = short(in_month(y, m, now.day())) }
            }) }
            controls::row(ui, "Repeats", |ui| {
                controls::choice(ui, "Repeats", &mut d.freq, &[(0, "Once"), (1, "Daily"), (2, "Weekly"), (3, "Monthly"), (4, "Yearly")], 104.0);
                if d.freq != 0 { controls::hint(ui, "every"); let r = controls::field(ui, &mut d.rate, "1", 42.0); controls::named(r, "Every"); controls::hint(ui, ["", "days", "weeks", "months", "years"][d.freq.clamp(0, 4) as usize]); }
            });
            if d.freq == 2 {
                controls::row(ui, "On", |ui| for (k, t) in DAYS.iter().enumerate() { let on = d.mask >> k & 1 == 1; if controls::chip(ui, t, on).clicked() { d.mask ^= 1 << k } });
                controls::row(ui, "", |ui| for (t, m) in [("Every day", 127), ("Weekdays", 62), ("Weekends", 65)] { if controls::link(ui, t).clicked() { d.mask = m } });
            }
            if d.freq != 0 { controls::row(ui, "Stop Date", |ui| { controls::switch_named(ui, &mut d.stops, "Stop on", "Stop on"); if d.stops { date(ui, "Stop Date", &mut d.stop) } }); }
            if !d.was.is_null() && other(&d.was) { states::note(ui, Icon::Info, &format!("Made by {}. It may change it back.", s(&d.was, "creator"))); }
            if let Ok(e) = &ready { ui.add_space(4.0); small(ui, &format!("{}{}", adds_up(e, sun.as_deref()), if d.id.is_none() { if self.view == View::List { " Next you choose what it does." } else { " Then Open in Programming is the way to what it does." } } else { "" })) }
        }, |ui, enter| {
            save = controls::button_with(ui, Icon::Check, if d.id.is_some() { "Save" } else { "Add" }, controls::Tone::Primary, ready.is_ok(), ready.as_ref().err().copied().unwrap_or("")).clicked() || enter && ready.is_ok();
            close = controls::button(ui, Icon::Close, "Cancel").clicked();
            crate::parts::why(ui, ready.as_ref().err().copied().unwrap_or(""));
        });
        if save && let Ok(args) = d.args() {
            // It is shown where one is: the calendar goes to its day (see `show`). One that is off is only in the list.
            if d.id.is_none() && !d.enabled { self.view = View::List }
            let p = Plan::new("schedule_save", args, format!("{} saved", d.name.trim())).noted();
            work.go(cx, if d.id.is_some() { p.back(stored(&d.was)) } else { p.then(Then::ShowRow) });
        } else if open && !close { self.draft = Some(d) }
    }
}
/// Without `n` letters before the last three: "7:15a Outs...off".
fn middle(t: &str, n: usize) -> String { let c: Vec<char> = t.chars().collect(); let end = c.len().saturating_sub(3); format!("{}\u{2026}{}", c[..end.saturating_sub(n)].iter().collect::<String>(), c[end..].iter().collect::<String>()) }
/// Which of `n` events of a day are drawn in its cell, with room for `fit` lines: the first ones, and the last line for how
/// many more there are. The `chosen` one is always among them, in place of the last.
fn visible(n: usize, fit: usize, chosen: Option<usize>) -> Vec<usize> {
    if n <= fit { return (0..n).collect() }
    let room = fit.saturating_sub(1).max(1);
    let mut out: Vec<usize> = (0..room).collect();
    if let Some(c) = chosen.filter(|c| *c >= room) { out[room - 1] = c }
    out
}
/// "5:20p", "7a": a calendar has little room.
fn brief(m: u32) -> String { let (h, min) = (m / 60 % 24, m % 60); format!("{}{}{}", (h + 11) % 12 + 1, if min == 0 { String::new() } else { format!(":{min:02}") }, if h < 12 { "a" } else { "p" }) }
/// For each time its place from the left and how many stand beside each other. `tall`: minutes one needs.
fn side_by_side(at: &[i64], tall: i64) -> Vec<(usize, usize)> {
    let mut out = vec![(0, 1); at.len()];
    let mut from = 0;
    while from < at.len() {
        // A group: each begins before the ones above it end.
        let (mut ends, mut to): (Vec<i64>, usize) = (vec![], from);
        while to < at.len() && (to == from || ends.iter().any(|e| *e > at[to])) {
            let k = ends.iter().position(|e| *e <= at[to]).unwrap_or(ends.len());
            if k == ends.len() { ends.push(0) }
            ends[k] = at[to] + tall;
            out[to].0 = k;
            to += 1;
        }
        for o in &mut out[from..to] { o.1 = ends.len() }
        from = to;
    }
    out
}
fn event_menu(ui: &mut Ui, e: &Value) -> Option<Do> {
    let (id, locked) = (i(e, "event_id"), if b(e, "locked") { "Locked by the agent that made it" } else { "" });
    let mut out = None;
    if menu::item_with(ui, Icon::Edit, "Edit...", "Enter", None, locked).clicked() { out = Some(Do::Edit(id)) }
    if menu::item(ui, Icon::Duplicate, "Copy...", "").clicked() { out = Some(Do::Copy(id)) }
    if menu::item(ui, Icon::AreaProgramming, does::OPEN, "").clicked() { out = Some(Do::Program(id)) }
    if menu::item_with(ui, Icon::Power, "Enabled", "", Some(b(e, "enabled")), locked).clicked() { out = Some(Do::Flip(id)) }
    menu::separator(ui);
    if locked.is_empty() { if menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked() { out = Some(Do::Delete(id)) } } else { menu::item_with(ui, Icon::Delete, "Delete...", "", None, locked); }
    out
}
fn program(cx: &mut Cx, agent: i64, e: &Value) { cx.publish(Msg::OpenScript { event: EventRef { device: agent, event: i(e, "event_id"), variable: None, title: s(e, "name").into() }, step: None }) }
fn delete(work: &mut Work, agent: i64, e: &Value) {
    let other = other(e);
    let text = if other { format!("{} made this event and may need it. This cannot be undone.", s(e, "creator")) } else { format!("Its script goes with it. {}", crate::parts::BACK) };
    work.gone(format!("Delete {}?", s(e, "name")), text, "Delete", Of::Thing(agent, i(e, "event_id")), Plan::new("schedule_delete", json!({ "event_id": i(e, "event_id"), "force": other }), format!("Deleted {}", s(e, "name"))));
}
/// A time of day. It keeps what is typed, with a red frame while that is no time, so the window can say so.
fn clock(ui: &mut Ui, text: &mut String) {
    let r = controls::named(controls::field(ui, text, "", 92.0), "Time of day").on_hover_text("Up and Down: 5 minutes. With Shift: 1 hour");
    let now = parse_time(text);
    if r.has_focus() && let Some(m) = now {
        let step = ui.input(|k| (k.key_pressed(Key::ArrowUp) as i32 - k.key_pressed(Key::ArrowDown) as i32) * if k.modifiers.shift { 60 } else { 5 });
        if step != 0 { *text = show_time((m as i32 + step).rem_euclid(1440) as u32) }
    }
    if r.lost_focus() && let Some(m) = now { *text = show_time(m) }
    if now.is_none() { ui.painter().rect_stroke(r.rect, 5.0, egui::Stroke::new(1.5, colors().danger), egui::StrokeKind::Inside); }
}
/// A date: type it, or pick it from a small month.
pub fn date(ui: &mut Ui, name: &str, text: &mut String) {
    let r = controls::field(ui, text, "12/31/2027", 92.0);
    controls::named(r, name);
    let now = parse(text).unwrap_or_else(Schedule::today);
    let r = controls::icon_button(ui, Icon::Scheduler, &format!("Pick: {name}"));
    let key = r.id.with("month");
    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let mut m: NaiveDate = ui.data(|d| d.get_temp(key)).unwrap_or(now).with_day(1).unwrap_or(now);
        let picked = month(ui, &mut m, now);
        ui.data_mut(|d| d.insert_temp(key, m));
        if let Some(d) = picked { *text = short(d); ui.data_mut(|x| x.remove::<NaiveDate>(key)); ui.close() }
    });
}
/// A small month. Answers the day that was picked; `m` is the month it shows.
fn month(ui: &mut Ui, m: &mut NaiveDate, now: NaiveDate) -> Option<NaiveDate> {
    let mut out = None;
    ui.horizontal(|ui| {
        if controls::icon_button(ui, Icon::Left, "Month before").clicked() { *m = *m - Months::new(1) }
        ui.label(m.format("%B %Y").to_string());
        if controls::icon_button(ui, Icon::Right, "Month after").clicked() { *m = *m + Months::new(1) }
    });
    egui::Grid::new("month").spacing([2.0, 2.0]).show(ui, |ui| {
        // All seven days fit beside each other.
        ui.spacing_mut().button_padding.x = 5.0;
        for d in DAYS { controls::hint(ui, &d[..2]); }
        ui.end_row();
        let one = m.with_day(1).unwrap_or(*m);
        let first = one - Days::new(one.weekday().num_days_from_sunday() as u64);
        for k in 0..42 {
            let d = first + Days::new(k);
            let ink = if d == Schedule::today() { colors().accent_hover } else if d.month() == m.month() { colors().text } else { colors().faint };
            if ui.add(egui::Button::selectable(d == now, RichText::new(d.day().to_string()).color(ink))).clicked() { out = Some(d) }
            if k % 7 == 6 { ui.end_row() }
        }
    });
    out
}
/// When this day begins in the house, in seconds since 1970.
pub fn day_start(text: &str) -> Option<i64> {
    let d = parse(text)?.and_hms_opt(0, 0, 0)?;
    match when::house().zone { Some(z) => z.from_local_datetime(&d).earliest().map(|t| t.timestamp()), None => Local.from_local_datetime(&d).earliest().map(|t| t.timestamp()) }
}
/// A day the way the fields for one are typed.
pub fn typed_day(d: NaiveDate) -> String { short(d) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_selected_event_is_among_the_visible_ones() {
        assert_eq!(super::visible(5, 5, Some(4)), [0, 1, 2, 3, 4]);
        assert_eq!(super::visible(7, 5, Some(5)), [0, 1, 2, 5]);
        assert_eq!(super::visible(7, 5, Some(1)), [0, 1, 2, 3]);
        assert_eq!(super::visible(7, 1, Some(6)), [6]);
        assert!(super::visible(0, 1, None).is_empty());
    }
    #[test]
    fn events_at_one_time_stand_side_by_side() {
        assert_eq!(side_by_side(&[480, 480, 490, 600], 30), [(0, 3), (1, 3), (2, 3), (0, 1)]);
        assert_eq!(side_by_side(&[480, 500, 515, 540], 30), [(0, 2), (1, 2), (0, 2), (1, 2)]);
        assert!(side_by_side(&[], 30).is_empty());
    }
    #[test]
    fn entries_read_like_a_sentence() {
        let e = json!({ "offset": 2, "offset_minutes": -20, "randomize": 5, "frequency": 2, "rate": 1, "daymask": 62 });
        assert_eq!(time_text(&e), "20 min before sunset, up to 5 min off");
        assert_eq!(repeat_text(&e), "Weekdays");
        assert_eq!(repeat_text(&json!({ "frequency": 2, "rate": 2, "daymask": 3 })), "Every 2 weeks: Sun, Mon");
        assert_eq!(repeat_text(&json!({ "frequency": 1, "rate": 1 })), "Every day");
    }
    #[test]
    fn a_draft_says_what_is_missing() {
        let mut d = Draft::new(NaiveDate::from_ymd_opt(2027, 1, 5).unwrap());
        assert_eq!(d.args(), Err("Give it a name"));
        d.name = "Porch".into(); d.offset = 2; d.before = true; d.shift = "15".into();
        assert_eq!(d.args().unwrap()["offset_minutes"], -15);
        d.stops = true; d.stop = "1/1/2027".into();
        assert_eq!(d.args(), Err("The stop date is before the start date"));
        (d.stops, d.offset, d.clock) = (false, 0, "11 pm".into());
        assert_eq!(d.args().unwrap()["offset_minutes"], 1380);
        d.clock = "1100p".into();
        assert_eq!(d.args().unwrap()["offset_minutes"], 1380);
        d.clock = "25:99".into();
        assert_eq!(d.args(), Err("Write the time as 11:00 PM or 23:00"));
    }
    #[test]
    fn a_long_name_keeps_its_end() {
        assert_eq!(middle("7:15a Outside off", 3), "7:15a Outsi\u{2026}off");
        assert_eq!([brief(0), brief(440), brief(720), brief(993)], ["12a", "7:20a", "12p", "4:33p"]);
    }
    #[test]
    fn the_window_says_what_the_fields_add_up_to() {
        let mut d = Draft::new(NaiveDate::from_ymd_opt(2026, 12, 23).unwrap());
        d.name = "Porch".into(); d.clock = "23:00".into();
        let sun = json!({ "sunset": { "hour": 17, "min": 40 } });
        let says = |d: &Draft| adds_up(&d.args().unwrap(), Some(&sun));
        assert_eq!(says(&d), "Runs at 11:00 PM, every day, from Dec 23, 2026.");
        (d.freq, d.offset, d.before, d.shift) = (2, 2, true, "20".into());
        d.mask = 0b1010;
        assert_eq!(says(&d), "Runs 20 min before sunset, today 5:20 PM, on Mon, Wed, from Dec 23, 2026.");
        (d.freq, d.shift, d.period, d.weekday) = (0, "0".into(), 2, 1);
        assert_eq!(says(&d), "Runs at sunset, today 5:40 PM, once, on the second Sun of December.");
        d.enabled = false;
        assert_eq!(says(&d), "Does not run: it is switched off.");
    }
}
