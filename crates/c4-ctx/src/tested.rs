//! The controller versions this program was tried on. Control4 brings out new ones, and nobody knows what still works there until
//! somebody has tried: until then such a system can only be looked at, unless a person says otherwise.

/// The newest one that was worked with on a real system. Raise it only after that.
pub const NEWEST: &str = "4.3.0";

/// The first three numbers. What stands behind them (`.766029-res`) is another build of the same version.
fn numbers(v: &str) -> Option<[u32; 3]> {
    let mut out = [0; 3];
    for (i, part) in v.trim().split(['.', '-', ' ']).take(3).enumerate() {
        match part.parse() {
            Ok(n) => out[i] = n,
            Err(_) if i > 0 => break,
            Err(_) => return None,
        }
    }
    Some(out)
}

/// Is this version newer than all that were tried? A version that cannot be read is none: every controller tried says it in numbers.
pub fn is_new(version: &str) -> bool {
    numbers(version) > numbers(NEWEST)
}
/// The version as people say it.
pub fn short(version: &str) -> String {
    numbers(version).map_or(version.to_string(), |[a, b, c]| format!("{a}.{b}.{c}"))
}

#[cfg(test)]
#[test]
fn only_a_newer_version_is_new() {
    for v in ["4.3.0", "4.3.0.999999-res", "3.4.3.741643-res", "4.2.9", "4", "", "unknown"] { assert!(!is_new(v), "{v}") }
    for v in ["4.3.1", "4.3.1.1-res", "4.4", "4.10.0.5-res", "5.0.0", "5"] { assert!(is_new(v), "{v}") }
    assert_eq!((short("4.4.0.766029-res").as_str(), short("?").as_str()), ("4.4.0", "?"));
}
