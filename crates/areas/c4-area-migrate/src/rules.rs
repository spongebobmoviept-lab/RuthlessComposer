//! Which controller can take the place of which, by the names of their drivers. The pairs are the ones the vendor's
//! migration wizard allows (2026.11); a pair it refuses is refused here too.

/// Every kind this knows.
const ALL: &[&str] = &["hc200", "hc200v2", "hc250", "hc800", "hc1000", "hc1000_v2", "ea1", "ea3", "ea5", "ca1", "ca10", "core1", "core3", "core5", "corelite"];
/// The kinds since the HC-800, and those that may follow one of them.
const NEWER: &[&str] = &["ea1", "ea3", "ea5", "ca1", "ca10", "core1", "core3", "core5", "corelite"];
/// Controllers that keep Advanced Audio away from the whole project.
pub const NO_ADVANCED_AUDIO: &[&str] = &["hc200", "hc200v2", "hc300", "hc300v2", "hc500", "speakerpoint"];
/// Builds a project must not be moved to.
const BAD_BUILDS: &[&str] = &["3.1.0.566101", "3.1.0.566379"];

/// `ea5` for `control4_ea5.c4i`.
pub fn kind_of(file: &str) -> Option<String> {
    let f = file.trim().to_ascii_lowercase();
    Some(f.strip_prefix("control4_")?.split(".c4").next()?.to_string()).filter(|k| !k.is_empty())
}
/// How a kind is called.
pub fn called(kind: &str) -> String {
    match kind {
        "corelite" => "CORE Lite".into(),
        "speakerpoint" => "Speaker Point".into(),
        k => match k.find(|c: char| c.is_ascii_digit()) {
            Some(n) => format!("{}-{}", k[..n].to_uppercase(), k[n..].replace("_v2", " V2").replace("v2", " V2")).replace("CORE-", "CORE "),
            None => k.to_uppercase(),
        },
    }
}
/// May a controller of kind `to` take the place of one of kind `from`? `main`: the one that runs the project.
pub fn fits(from: &str, to: &str, main: bool) -> bool {
    let is = |l: &[&str], k: &str| l.contains(&k);
    if !is(ALL, from) || !is(ALL, to) || is(&["hc200", "hc200v2"], to) { return false }
    let hc1000 = is(&["hc1000", "hc1000_v2"], to);
    match (from, main) {
        ("hc200" | "hc200v2", true) => false,
        ("hc1000" | "hc1000_v2", true) => !is(&["ea1", "core1", "corelite"], to),
        ("hc250", _) | ("hc200" | "hc200v2" | "hc1000" | "hc1000_v2", false) => true,
        ("ca10", true) => is(NEWER, to) && to != "ca1",
        ("ca1", true) => (is(NEWER, to) || to == "hc800") && to != "ca1",
        ("ea5" | "core5", true) => is(NEWER, to) || to == "hc800",
        ("ca10", false) => (is(NEWER, to) || to == "hc800") && to != "ca1",
        ("ca1", false) => is(NEWER, to) || to == "hc800",
        _ => !hc1000,
    }
}
/// The CA-10 has no Zigbee radio of its own.
pub fn has_zigbee(kind: &str) -> bool { kind != "ca10" }
pub fn bad_build(version: &str) -> bool { BAD_BUILDS.contains(&version.split('-').next().unwrap_or("").trim()) }
/// `4.3.0` of `4.3.0.766019-res`.
pub fn release(version: &str) -> Option<[u32; 3]> {
    let mut n = version.trim().split(['.', '-']).map(|p| p.parse::<u32>());
    Some([n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?])
}
pub fn short(version: &str) -> String { release(version).map_or_else(|| version.trim().to_string(), |[a, b, c]| format!("{a}.{b}.{c}")) }
/// Nothing older than this can be moved.
pub fn too_old(version: &str) -> bool { release(version).is_some_and(|r| r <= [2, 8, 1]) }

#[cfg(test)]
mod tests {
    use super::*;
    fn all(from: &str, main: bool) -> Vec<&'static str> { ALL.iter().copied().filter(|t| fits(from, t, main)).collect() }

    #[test]
    fn every_pair_is_as_the_vendor_allows_it() {
        let set = |s: &str| { let mut v: Vec<String> = s.split(' ').map(str::to_string).collect(); v.sort(); v };
        let has = |from: &str, main: bool| { let mut v: Vec<String> = all(from, main).iter().map(|s| s.to_string()).collect(); v.sort(); v };
        let big = "hc1000 hc1000_v2 hc800 hc250 ea5 ea3 ca1 ca10 core5 core3";
        let every = "hc1000 hc1000_v2 hc800 hc250 ea5 ea3 ea1 ca1 ca10 core5 core3 core1 corelite";
        let new = "ea5 ea3 ea1 hc800 hc250 ca1 ca10 core5 core3 core1 corelite";
        for k in ["hc1000", "hc1000_v2"] { assert_eq!(has(k, true), set(big), "{k}") }
        for k in ["hc800", "ea3", "ea1", "core3", "core1", "corelite"] { assert_eq!(has(k, true), set(new), "{k}") }
        assert_eq!(has("hc250", true), set(every));
        for k in ["ea5", "core5"] { assert_eq!(has(k, true), set("ea5 ea3 ea1 hc800 ca1 ca10 core5 core3 core1 corelite"), "{k}") }
        assert_eq!(has("ca1", true), set("ea5 ea3 ea1 hc800 ca10 core5 core3 core1 corelite"));
        assert_eq!(has("ca10", true), set("ea5 ea3 ea1 ca10 core5 core3 core1 corelite"));
        assert!(has("hc200", true).is_empty());
        for k in ["hc1000", "hc1000_v2", "hc250", "hc200", "hc200v2"] { assert_eq!(has(k, false), set(every), "{k}") }
        for k in ["hc800", "ea5", "ea3", "ea1", "core5", "core3", "core1", "corelite"] { assert_eq!(has(k, false), set(new), "{k}") }
        assert_eq!(has("ca1", false), set("ea5 ea3 ea1 hc800 ca10 ca1 core5 core3 core1 corelite"));
        assert_eq!(has("ca10", false), set("ea5 ea3 ea1 hc800 ca10 core5 core3 core1 corelite"));
        assert!(!fits("something", "ea5", true) && !fits("ea5", "something", true));
    }
    #[test]
    fn names_and_versions() {
        assert_eq!(kind_of("control4_ea5.c4i").as_deref(), Some("ea5"));
        assert_eq!((kind_of("lamp.c4z"), kind_of("control4_core5.c4i-controller.c4i-1").as_deref()), (None, Some("core5")));
        assert_eq!([called("ea5"), called("core3"), called("corelite"), called("hc1000_v2"), called("ca10")], ["EA-5", "CORE 3", "CORE Lite", "HC-1000 V2", "CA-10"]);
        assert_eq!((release("4.3.0.766019-res"), release("4.3"), short("3.4.2.1-res")), (Some([4, 3, 0]), None, "3.4.2".to_string()));
        assert!(too_old("2.8.1.5") && !too_old("2.8.2") && !too_old("") && bad_build("3.1.0.566101-res") && !bad_build("3.1.0.5"));
    }
}
