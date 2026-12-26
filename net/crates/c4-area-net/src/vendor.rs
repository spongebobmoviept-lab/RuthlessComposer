//! Maker by MAC address, from the public IEEE lists (packed by `tools/pack_oui.py`).
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

static PACKED: &[u8] = include_bytes!("../data/oui.txt.gz");

struct Table {
    text: String,
    /// Prefix (with its length in the upper bits) to the place of the name in `text`.
    by: HashMap<u64, (u32, u32)>,
}

fn key(prefix: &str) -> Option<u64> {
    Some(u64::from_str_radix(prefix, 16).ok()? | (prefix.len() as u64) << 40)
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut text = String::new();
        flate2::read::GzDecoder::new(PACKED).read_to_string(&mut text).expect("the packed maker list is part of the program");
        let mut by = HashMap::with_capacity(56_000);
        let mut at = 0usize;
        for line in text.lines() {
            if let Some((name, prefixes)) = line.split_once('\t') {
                for p in prefixes.split(' ').filter_map(key) {
                    by.insert(p, (at as u32, (at + name.len()) as u32));
                }
            }
            at += line.len() + 1;
        }
        Table { text, by }
    })
}

/// Only the hex digits, in capitals: `"00:0f:ff:12"` is `"000FFF12"`.
pub fn digits(mac: &str) -> String {
    mac.chars().filter(char::is_ascii_hexdigit).map(|c| c.to_ascii_uppercase()).collect()
}

/// `AA:BB:CC:DD:EE:FF`, or `None` when it is not a full MAC address.
pub fn tidy_mac(mac: &str) -> Option<String> {
    let d = digits(mac);
    let odd = mac.chars().any(|c| !c.is_ascii_hexdigit() && !matches!(c, ':' | '-' | '.' | ' '));
    // `arp` on a Mac leaves zeros out: 0:f:ff:1:2:3
    if !odd && d.len() < 12 && mac.split([':', '-']).count() == 6 {
        let parts: Option<Vec<u8>> = mac.split([':', '-']).map(|p| u8::from_str_radix(p.trim(), 16).ok()).collect();
        return parts.map(|p| mac_text(&p));
    }
    (!odd && d.len() == 12).then(|| d.as_bytes().chunks(2).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(":"))
}

pub fn mac_text(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// The maker of a MAC address or of its first digits (six are enough).
pub fn maker(mac: &str) -> Option<&'static str> {
    let d = digits(mac);
    let t = table();
    [9, 7, 6].into_iter().filter(|&n| d.len() >= n).find_map(|n| {
        let (a, b) = t.by.get(&key(&d[..n])?)?;
        Some(&t.text[*a as usize..*b as usize])
    })
}

/// Made up by the device itself (a phone that hides, a virtual machine), so no maker can be known.
pub fn is_random(mac: &str) -> bool {
    digits(mac).get(..2).and_then(|h| u8::from_str_radix(h, 16).ok()).is_some_and(|b| b & 2 != 0 && b & 1 == 0)
}

/// Every maker whose name holds these words, with its prefixes.
pub fn find(words: &str, limit: usize) -> Vec<(&'static str, Vec<&'static str>)> {
    let words: Vec<String> = words.to_lowercase().split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return vec![];
    }
    let t: &'static Table = table();
    t.text
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(n, _)| {
            let n = n.to_lowercase();
            words.iter().all(|w| n.contains(w))
        })
        .take(limit)
        .map(|(n, p)| (n, p.split(' ').collect()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_makers() {
        assert_eq!(maker("00:0F:FF:12:34:56"), Some("Control4"));
        assert_eq!(maker("000fff"), Some("Control4"));
        assert_eq!(maker("d4-6a-91-00-00-01"), Some("SnapAV"));
        assert_eq!(maker("8C1F64604ABC"), Some("LeafLabs"), "nine digits win over six");
        assert_eq!(maker("02:00:00:00:00:01"), None);
        assert!(is_random("02:00:00:00:00:01") && !is_random("00:0F:FF:00:00:01"));
        assert!(find("control4", 5).iter().any(|(n, p)| *n == "Control4" && p == &["000FFF"]));
    }

    #[test]
    fn writes_macs_one_way() {
        assert_eq!(tidy_mac("0:f:ff:1:2:3").as_deref(), Some("00:0F:FF:01:02:03"));
        assert_eq!(tidy_mac("000f.ff12.3456").as_deref(), Some("00:0F:FF:12:34:56"));
        assert_eq!(tidy_mac("not a mac"), None);
        assert_eq!(tidy_mac("00:0F:FF"), None);
    }
}
