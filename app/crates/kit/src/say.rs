//! Numbers and names, written and compared the same way on every page.
use crate::when;

/// How big a file or a memory is. 1 KB is 1000 bytes, everywhere: "640 bytes", "12 KB", "35.8 MB", "1.2 GB".
pub fn size(bytes: u64) -> String { match bytes { 0..1000 => format!("{bytes} bytes"), 1000..999_500 => format!("{} KB", kb(bytes)), 999_500..999_950_000 => format!("{:.1} MB", bytes as f64 / 1e6), _ => format!("{:.1} GB", bytes as f64 / 1e9) } }
/// The number for a column that says KB in its head.
pub fn kb(bytes: u64) -> u64 { (bytes + 500) / 1000 }
/// A volume, a light level, a battery: "35%".
pub fn percent(v: f64) -> String { format!("{}%", v.round() as i64) }
/// A volume is written like every other part of a whole.
pub fn volume(v: i64) -> String { percent(v as f64) }
/// Power: "0.4 W", "12.3 W", "12 W", "140 W". A tenth counts below 100.
pub fn watts(w: f64) -> String { if w.abs() < 99.95 { format!("{w:.1}").trim_end_matches(".0").to_string() + " W" } else { format!("{w:.0} W") } }
/// A temperature in the scale the project uses. `celsius`: what `v` is measured in. "72 °F", "22.5 °C".
pub fn temperature(v: f64, celsius: bool) -> String {
    match (celsius, when::house().celsius) {
        (true, true) => format!("{v:.1}").trim_end_matches(".0").to_string() + " °C",
        (false, true) => format!("{:.1}", (v - 32.0) / 1.8).trim_end_matches(".0").to_string() + " °C",
        (true, false) => format!("{:.0} °F", v * 1.8 + 32.0),
        _ => format!("{v:.0} °F"),
    }
}
/// Whether the name that was typed is the one asked for. The one rule: capitals and spaces around it do not matter,
/// everything else does. A thing without a name is never confirmed by typing nothing.
pub fn same_name(typed: &str, name: &str) -> bool { !name.trim().is_empty() && typed.trim().to_lowercase() == name.trim().to_lowercase() }
/// The number a computer puts behind its own words: "Permission denied (os error 13)". Nobody has to read that; the words stay.
pub(crate) fn no_number(text: &str) -> std::borrow::Cow<'_, str> {
    let Some((before, rest)) = text.split_once(" (os error ") else { return text.into() };
    match rest.split_once(')') { Some((n, after)) if n.bytes().all(|b| b.is_ascii_digit()) => format!("{before}{}", no_number(after)).into(), _ => text.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_number_of_a_system_error_is_left_out() {
        assert_eq!(no_number("The file could not be read: Permission denied (os error 13)."), "The file could not be read: Permission denied.");
        assert_eq!(no_number("One (os error 2), two (os error 5)"), "One, two");
        for t in ["Lamp (os error x)", "Kitchen (12)"] { assert_eq!(no_number(t), t) }
    }
    #[test]
    fn one_way_to_write_each() {
        assert_eq!([0, 999, 1000, 12_400, 999_600, 35_800_000, 1_200_000_000].map(size), ["0 bytes", "999 bytes", "1 KB", "12 KB", "1.0 MB", "35.8 MB", "1.2 GB"]);
        assert_eq!([0.0, 0.42, 12.0, 12.34, 99.96, 140.4].map(watts), ["0 W", "0.4 W", "12 W", "12.3 W", "100 W", "140 W"]);
        assert_eq!((volume(35), percent(34.6)), ("35%".into(), "35%".into()));
    }
    #[test]
    fn temperatures_follow_the_project() {
        when::follow(when::House::said("", "CELSIUS", ""));
        assert_eq!((temperature(72.0, false), temperature(22.5, true)), ("22.2 °C".into(), "22.5 °C".into()));
        when::follow(Default::default());
        assert_eq!((temperature(72.0, false), temperature(22.5, true)), ("72 °F".into(), "72 °F".into()));
    }
    #[test]
    fn a_typed_name_needs_no_capitals() {
        assert!(same_name(" lake house ", "Lake House") && !same_name("lake hous", "Lake House") && !same_name("", "") && !same_name(" ", " "));
    }
}
