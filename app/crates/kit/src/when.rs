//! Dates, times and how long something takes: written the same way on every page.
//!
//! ```ignore
//! when::secs(1_798_053_900).short()           // "today 2:05 PM"
//! when::ms(ms).house().full()                 // "Dec 23, 2026, 2:05 PM", as the clock in the house shows it
//! when::lasts(79.0)                           // "1 min 19 s"
//! ```
//! A time is shown by the clock of this computer, with [`Moment::house`] by the one of the open house. Whether that is
//! 2:05 PM or 14:05 follows the project's own setting (System Design, project, Settings), told once with [`follow`].
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc};
use chrono_tz::Tz;
use std::cell::Cell;

/// What the open project says about times and temperatures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct House { pub h24: bool, pub celsius: bool, pub zone: Option<Tz> }
impl House {
    /// From the project's own words: `use_24hour_clock` ("True"), `scale` ("CELSIUS"), `timezone` ("America/Chicago").
    /// What is empty or not known counts as not set.
    pub fn said(clock24: &str, scale: &str, zone: &str) -> House {
        House { h24: matches!(clock24.trim().to_lowercase().as_str(), "true" | "1" | "yes"), celsius: scale.trim().to_lowercase().starts_with('c'), zone: zone.trim().replace(' ', "_").parse().ok() }
    }
}
thread_local! { static HOUSE: Cell<House> = const { Cell::new(House { h24: false, celsius: false, zone: None }) }; }
/// The house that is open. `House::default()` when none is.
pub fn follow(h: House) { HOUSE.set(h) }
pub fn house() -> House { HOUSE.get() }

/// One moment, to be written. Made with [`secs`], [`ms`] or [`now`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment { at: Option<DateTime<Utc>>, house: bool }
/// Seconds since 1970, as the controller and files give them. 0: not known, and written as nothing.
pub fn secs(s: i64) -> Moment { Moment { at: (s > 0).then(|| DateTime::from_timestamp(s, 0)).flatten(), house: false } }
/// The same in thousandths of a second.
pub fn ms(ms: i64) -> Moment { Moment { at: (ms > 0).then(|| DateTime::from_timestamp_millis(ms)).flatten(), house: false } }
pub fn now() -> Moment { Moment { at: Some(Utc::now()), house: false } }

fn local(at: DateTime<Utc>, house: bool) -> NaiveDateTime {
    match HOUSE.get().zone.filter(|_| house) { Some(z) => at.with_timezone(&z).naive_local(), None => at.with_timezone(&Local).naive_local() }
}
impl Moment {
    /// By the clock of the house. The one of this computer when the house does not say where it is.
    pub fn house(mut self) -> Moment { self.house = true; self }
    pub fn known(&self) -> bool { self.at.is_some() }
    /// Day and time as numbers, for a calendar or a calculation.
    pub fn plain(&self) -> Option<NaiveDateTime> { Some(local(self.at?, self.house)) }
    fn say(&self, f: impl FnOnce(NaiveDateTime) -> String) -> String { self.plain().map(f).unwrap_or_default() }
    /// "Dec 23, 2026"
    pub fn date(&self) -> String { self.say(|t| day(t.date())) }
    /// "2:05 PM" or "14:05"
    pub fn time(&self) -> String { self.say(|t| clock_of(t, false)) }
    /// With seconds: "2:05:09 PM" or "14:05:09"
    pub fn exact(&self) -> String { self.say(|t| clock_of(t, true)) }
    /// "Dec 23, 2026, 2:05 PM"
    pub fn full(&self) -> String { self.say(|t| format!("{}, {}", day(t.date()), clock_of(t, false))) }
    /// "today 2:05 PM", "yesterday 2:05 PM", "tomorrow 2:05 PM", "Dec 3, 2:05 PM", and in another year "Dec 3, 2025".
    pub fn short(&self) -> String { let today = Moment { at: Some(Utc::now()), ..*self }.plain().unwrap_or_default().date(); self.say(|t| short_on(t, today)) }
    /// How many days from today by the calendar: tomorrow is 1, however few hours away.
    pub fn days(&self) -> Option<i64> { Some((self.plain()?.date() - Moment { at: Some(Utc::now()), ..*self }.plain()?.date()).num_days()) }
    /// "just now", "5 min ago", "3 h ago", then like [`Moment::short`]. "never" when it is not known.
    pub fn ago(&self) -> String {
        let Some(at) = self.at else { return "never".into() };
        match (Utc::now() - at).num_seconds() { -5..60 => "just now".into(), s @ 60..3600 => format!("{} min ago", s / 60), s @ 3600..21_600 => format!("{} h ago", s / 3600), _ => self.short() }
    }
}
fn short_on(t: NaiveDateTime, today: NaiveDate) -> String {
    let time = clock_of(t, false);
    match (t.date() - today).num_days() {
        0 => format!("today {time}"), -1 => format!("yesterday {time}"), 1 => format!("tomorrow {time}"),
        _ if t.year() == today.year() => format!("{}, {time}", t.format("%b %-d")),
        _ => day(t.date()),
    }
}
fn clock_of(t: NaiveDateTime, seconds: bool) -> String { t.format(match (HOUSE.get().h24, seconds) { (true, false) => "%H:%M", (true, true) => "%H:%M:%S", (false, false) => "%-I:%M %p", _ => "%-I:%M:%S %p" }).to_string() }

/// A day: "Dec 23, 2026".
pub fn day(d: NaiveDate) -> String { d.format("%b %-d, %Y").to_string() }
/// A day with its weekday: "Wed, Dec 23, 2026".
pub fn weekday(d: NaiveDate) -> String { d.format("%a, %b %-d, %Y").to_string() }
/// A time of day in minutes after midnight, as schedules keep it: "5:20 PM" or "17:20".
pub fn clock(minutes: u32) -> String { NaiveDate::default().and_hms_opt(minutes / 60 % 24, minutes % 60, 0).map(|t| clock_of(t, false)).unwrap_or_default() }
/// A day out of a file or an answer: "2026-12-23", "12/23/2026", also with a time behind it.
pub fn read_day(s: &str) -> Option<NaiveDate> { let d = s.trim().split([' ', 'T', ',']).next()?; ["%Y-%m-%d", "%m/%d/%Y"].iter().find_map(|f| NaiveDate::parse_from_str(d, f).ok()) }
/// Such a day the way this program writes it; what is no day stays as it is.
pub fn written(s: &str) -> String { read_day(s).filter(|d| d.year() > 1970).map_or_else(|| s.trim().to_string(), day) }
/// Today at the house: where a new date or schedule begins.
pub fn today() -> NaiveDate { now().house().plain().unwrap_or_default().date() }

/// How long: "0.4 s", "12 s", "1 min 19 s", "2 h 5 min", "3 days 4 h".
pub fn lasts(seconds: f64) -> String {
    if seconds < 9.95 { return format!("{:.1}", seconds.max(0.0)).trim_end_matches(".0").to_string() + " s" }
    let s = seconds.round() as u64;
    let two = |a: u64, one: &str, b: u64, small: &str| if b == 0 { format!("{a} {one}") } else { format!("{a} {one} {b} {small}") };
    match s { ..60 => format!("{s} s"), 60..3600 => two(s / 60, "min", s % 60, "s"), 3600..86_400 => two(s / 3600, "h", s % 3600 / 60, "min"), _ => two(s / 86_400, if s < 172_800 { "day" } else { "days" }, s % 86_400 / 3600, "h") }
}

/// The clock in the house shows another time than this computer: "In the house it is 1:05 PM (America/Chicago), 1 h earlier
/// than here". `None` when both are the same, or the zone of the house is not known.
pub fn apart() -> Option<String> { apart_at(Utc::now()) }
fn apart_at(at: DateTime<Utc>) -> Option<String> {
    let zone = HOUSE.get().zone?;
    let off = i64::from(zone.offset_from_utc_datetime(&at.naive_utc()).fix().local_minus_utc()) - i64::from(at.with_timezone(&Local).offset().fix().local_minus_utc());
    (off != 0).then(|| format!("In the house it is {} ({}), {} {} than here", clock_of(local(at, true), false), zone.name().replace('_', " "), lasts(off.unsigned_abs() as f64), if off < 0 { "earlier" } else { "later" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(s: &str) -> NaiveDateTime { NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap() }
    #[test]
    fn a_time_follows_the_house() {
        // 2026-12-23 20:05:09 UTC is 2:05 PM in Chicago.
        let t = secs(1_798_056_309).house();
        follow(House::said("False", "FAHRENHEIT", "America/Chicago"));
        assert_eq!((t.full().as_str(), t.time().as_str(), t.exact().as_str(), t.date().as_str()), ("Dec 23, 2026, 2:05 PM", "2:05 PM", "2:05:09 PM", "Dec 23, 2026"));
        follow(House::said("True", "CELSIUS", "America/New_York"));
        assert_eq!((t.full().as_str(), t.exact().as_str(), clock(17 * 60 + 5).as_str()), ("Dec 23, 2026, 15:05", "15:05:09", "17:05"));
        assert_eq!(ms(1_798_056_309_000).house().full(), t.full());
        assert!(house().celsius);
        // Summer time is the one of the house.
        assert_eq!(secs(1_784_000_000).house().time(), "23:33");
        // A zone nobody knows is no zone, and not another one.
        assert_eq!(House::said("", "", "Nowhere/Town"), House::default());
        follow(House::default());
        assert_eq!((clock(0), clock(17 * 60 + 5), clock(12 * 60)), ("12:00 AM".into(), "5:05 PM".into(), "12:00 PM".into()));
    }
    #[test]
    fn the_short_form_names_the_day() {
        let today = at("2026-12-25 00:00:00").date();
        for (t, said) in [("2026-12-25 14:05:00", "today 2:05 PM"), ("2026-12-24 23:59:00", "yesterday 11:59 PM"), ("2026-12-26 08:00:00", "tomorrow 8:00 AM"), ("2026-12-03 08:00:00", "Dec 3, 8:00 AM"), ("2025-12-24 08:00:00", "Dec 24, 2025")] { assert_eq!(short_on(at(t), today), said) }
        assert_eq!((now().ago().as_str(), secs(Utc::now().timestamp() - 300).ago().as_str(), secs(Utc::now().timestamp() - 7300).ago().as_str(), secs(0).ago().as_str()), ("just now", "5 min ago", "2 h ago", "never"));
        assert_eq!((secs(0).full().as_str(), secs(-4).short().as_str()), ("", ""));
    }
    #[test]
    fn days_out_of_files_look_alike() {
        for s in ["2026-12-23", "12/23/2026", "12/23/2026 5:20:00 PM", "2026-12-23T17:20:00"] { assert_eq!(written(s), "Dec 23, 2026", "{s}") }
        assert_eq!((written("last week"), written("")), ("last week".to_string(), String::new()));
    }
    #[test]
    fn how_long() {
        for (s, said) in [(0.04, "0 s"), (0.42, "0.4 s"), (3.0, "3 s"), (9.96, "10 s"), (59.6, "1 min"), (79.0, "1 min 19 s"), (7500.0, "2 h 5 min"), (86_400.0, "1 day"), (273_600.0, "3 days 4 h")] { assert_eq!(lasts(s), said) }
    }
    #[test]
    fn another_clock_in_the_house_is_said() {
        follow(House::default());
        assert_eq!(apart(), None);
        let noon = DateTime::from_timestamp(1_798_056_309, 0).unwrap();
        // One of the two is not where this computer stands, wherever that is.
        let said: Vec<String> = ["Pacific/Kiritimati", "Pacific/Pago_Pago"].iter().filter_map(|z| { follow(House::said("1", "", z)); apart_at(noon) }).collect();
        assert!(!said.is_empty() && said.iter().all(|s| s.starts_with("In the house it is ") && s.ends_with(" than here")), "{said:?}");
        follow(House::default());
    }
}
