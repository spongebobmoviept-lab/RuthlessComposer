//! Addresses: one name for every guide wherever it was found, and the links a driver's own manual
//! carries to the guides of its device.
//!
//! * `guide/core-5/data-sheet` (and `/spanish`): Control4's list of documents
//! * `help/composerpro_userguide/introduction.htm`: a topic of the Composer Pro help
//! * `link/ctrl4.co/lux-kcb-ig`: any other address of the makers
//! * `driver/example.c4z`: the manual inside a driver

use once_cell::sync::Lazy;
use regex::Regex;
use std::ops::Range;

const PRODUCTS: &str = "https://docs.control4.com/docs/product/";
pub const HELP: &str = "https://docs.control4.com/help/c4/software/cpro/dealer-composer-help/";

/// The sites of Control4 and Snap One. Nothing else is ever asked.
const OURS: &[&str] = &["control4.com", "snapone.com", "snapav.com", "ctrl4.co", "triadspkrs.co"];
/// Their sites that show nothing without a dealer's sign-in.
const SIGN_IN: &[&str] = &["tech.control4.com", "dealer.control4.com", "customer.control4.com", "my.control4.com", "portal.snapone.com", "education.control4.com"];

pub fn known(host: &str) -> bool {
    OURS.iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}
pub fn sign_in(host: &str) -> bool {
    SIGN_IN.contains(&host)
}

/// `https://Host/Path#part` → (`host`, `/Path`).
pub fn split(url: &str) -> Option<(String, String)> {
    let url = url.trim();
    let low = url.to_ascii_lowercase();
    let rest = if low.starts_with("https://") {
        &url[8..]
    } else if low.starts_with("http://") {
        &url[7..]
    } else {
        return None;
    };
    let rest = rest.split('#').next().unwrap_or("");
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix(":443").or(host.strip_suffix(":80")).unwrap_or(&host).to_string();
    let good = !host.is_empty() && host.contains('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    good.then(|| (host, format!("/{path}")))
}

/// Where a link on a page at `base` leads.
pub fn join(base: &str, to: &str) -> Option<String> {
    let to = to.trim();
    let low = to.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return Some(to.to_string());
    }
    if let Some(r) = to.strip_prefix("//") {
        return Some(format!("https://{r}"));
    }
    // mailto:, javascript:, tel: and the like are not pages.
    if to.is_empty() || to.starts_with('#') || to.split(['/', '?', '#']).next().is_some_and(|h| h.contains(':')) {
        return None;
    }
    let (host, path) = split(base)?;
    if to.starts_with('/') {
        return Some(format!("https://{host}{to}"));
    }
    let path = path.split('?').next().unwrap_or("/");
    let mut parts: Vec<&str> = path[..path.rfind('/').unwrap_or(0)].split('/').filter(|p| !p.is_empty()).collect();
    let (file, tail) = to.split_at(to.find(['?', '#']).unwrap_or(to.len()));
    for p in file.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    Some(format!("https://{host}/{}{}{tail}", parts.join("/"), if file.ends_with('/') { "/" } else { "" }))
}

fn word(s: &str) -> bool {
    !s.is_empty() && s.len() < 160 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) && !s.starts_with('.')
}

/// The address of a guide.
pub fn address(id: &str) -> Option<String> {
    let (kind, rest) = id.split_once('/')?;
    if rest.is_empty() || rest.contains("..") || rest.contains(char::is_whitespace) {
        return None;
    }
    match kind {
        "guide" => {
            let p: Vec<&str> = rest.split('/').collect();
            ((2..=3).contains(&p.len()) && p.iter().all(|s| word(s))).then(|| format!("{PRODUCTS}{}/{}/{}/latest", p[0], p[1], p.get(2).unwrap_or(&"english")))
        }
        "help" => Some(format!("{HELP}content/{rest}")),
        "link" => split(&format!("https://{rest}")).map(|(h, p)| format!("https://{h}{p}")),
        _ => None,
    }
}

/// The name of the guide at an address.
pub fn id_of(link: &str) -> Option<String> {
    let (host, path) = split(link)?;
    if host == "docs.control4.com" || host == "www.control4.com" || host == "control4.com" {
        if let Some(r) = path.strip_prefix("/docs/product/") {
            let p: Vec<&str> = r.split('?').next().unwrap_or("").split('/').filter(|s| !s.is_empty()).collect();
            let last = p.iter().position(|s| *s == "latest");
            if let (Some(n @ 2..=3), true) = (last, p.iter().all(|s| word(s))) {
                let lang = p.get(2).filter(|l| n == 3 && **l != "english").map(|l| format!("/{l}")).unwrap_or_default();
                return Some(format!("guide/{}/{}{lang}", p[0].to_lowercase(), p[1].to_lowercase()));
            }
        }
        if let Some(r) = format!("https://docs.control4.com{path}").strip_prefix(HELP).and_then(|r| r.strip_prefix("content/").or(r.strip_prefix("Content/"))) {
            // The help names its files in small letters.
            let r = r.split('?').next().unwrap_or("").to_lowercase();
            if r.ends_with(".htm") || r.ends_with(".html") {
                return Some(format!("help/{r}"));
            }
        }
    }
    Some(format!("link/{host}{path}"))
}

/// An address a person wrote, with or without `https://`, tidied.
fn tidy(raw: &str) -> String {
    let mut s = raw.replace("\\_", "_").replace("\\-", "-").replace("&amp;", "&");
    while s.ends_with(['.', ',', ';', ':', '!', '?', '\'', '"', '*', '_', '`', '\\']) || (s.ends_with(')') && !s.contains('(')) {
        s.pop();
    }
    let low = s.to_ascii_lowercase();
    let cut = if low.starts_with("https://") { 8 } else if low.starts_with("http://") { 7 } else { 0 };
    format!("https://{}", &s[cut..])
}

static BARE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)\b(?:https?://)?(?:[a-z0-9-]+\.)*(?:ctrl4\.co|triadspkrs\.co|control4\.com|snapone\.com|snapav\.com)/[^\s"'<>\[\]{}|^`\u{201c}\u{201d}\u{2019}]*"#).expect("a fixed pattern")
});

/// Every address of the makers written in a text.
pub fn addresses(text: &str) -> Vec<(Range<usize>, String)> {
    BARE.find_iter(text)
        // "name@control4.com/..." is a mail address, "x.control4.com" in the middle of a word is none.
        .filter(|m| !text[..m.start()].ends_with(['@', '/', '.', '-']))
        .map(|m| {
            // Print breaks a long address at the end of a line: "ctrl4.co/" and "lux-butn-ig" below it.
            if m.as_str().ends_with(['/', '-']) {
                if let Some(more) = text[m.end()..].strip_prefix('\n').and_then(|r| r.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))).next()).map(|r| r.trim_end_matches('-')) {
                    if !more.is_empty() && !more.starts_with('-') && !more.contains(char::is_uppercase) {
                        return (m.start()..m.end() + 1 + more.len(), tidy(&format!("{}{more}", m.as_str())));
                    }
                }
            }
            let url = tidy(m.as_str());
            // Without what was tidied off the end.
            let cut = m.as_str().len() - m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '"', '*', '_', '`', '\\', ')']).len();
            (m.start()..m.end() - if url.ends_with(')') { 0 } else { cut }, url)
        })
        .collect()
}

/// A link in a driver's manual, and the words it stands on.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub id: String,
    pub link: String,
    pub said: String,
}

static ANCHOR: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?is)<a\b[^>]*?\bhref\s*=\s*["']?([^"'>\s]+)["']?[^>]*>(.*?)</a>"#).expect("a fixed pattern"));
static MARKED: Lazy<Regex> = Lazy::new(|| Regex::new(r"\[([^\[\]]{1,200})\]\(\s*<?([^)\s>]+)>?[^)]*\)").expect("a fixed pattern"));
static TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<[^>]*>").expect("a fixed pattern"));

/// The guides a driver's own manual points to. Home pages, shops and support pages are not guides.
pub fn in_manual(text: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut add = |raw: &str, said: &str| {
        let link = tidy(raw);
        let Some((host, path)) = split(&link) else { return };
        if !known(&host) || !guide_like(&host, &path) {
            return;
        }
        let Some(id) = id_of(&link) else { return };
        let said = TAG.replace_all(said, " ").replace("&nbsp;", " ").replace("&amp;", "&");
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        // The words of a link are its name only when they are more than the address or "here".
        let said = if said.contains('/') || said.len() < 6 || said.to_lowercase().contains("click") { String::new() } else { said };
        match out.iter_mut().find(|f| f.id.eq_ignore_ascii_case(&id)) {
            Some(f) if f.said.is_empty() => f.said = said,
            Some(_) => {}
            None => out.push(Found { id, link, said }),
        }
    };
    for c in ANCHOR.captures_iter(text) {
        add(&c[1], &c[2]);
    }
    for c in MARKED.captures_iter(text) {
        add(&c[2], &c[1]);
    }
    for (_, url) in addresses(text) {
        add(&url, "");
    }
    out
}

/// Can the program show what is at this address? Everything else belongs in the browser.
pub fn here(link: &str) -> bool {
    split(link).is_some_and(|(host, path)| known(&host) && !sign_in(&host) && guide_like(&host, &path))
}
fn guide_like(host: &str, path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    let low = low.split('?').next().unwrap_or("");
    if low.trim_matches('/').is_empty() {
        return false;
    }
    if low.ends_with(".png") || low.ends_with(".jpg") || low.ends_with(".gif") || low.ends_with(".c4z") || low.ends_with(".zip") {
        return false;
    }
    match host {
        "ctrl4.co" | "www.ctrl4.co" | "triadspkrs.co" | "www.triadspkrs.co" | "help.snapone.com" | "docs.control4.com" => true,
        "tech.control4.com" => low.contains("/article/"),
        "dealer.control4.com" => low.contains("/knowledgebase/") || low.contains("/docs/"),
        "www.control4.com" | "control4.com" | "www.snapone.com" | "www.snapav.com" => low.starts_with("/help/") || low.starts_with("/docs/") || low.ends_with(".pdf"),
        _ => low.ends_with(".pdf"),
    }
}

/// What kind of guide a short address names: ctrl4.co/z2io-ig is an installation guide.
pub fn kind_of(link: &str, said: &str) -> &'static str {
    let path = split(link).map(|(_, p)| p.to_lowercase()).unwrap_or_default();
    let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
    let end = last.split('.').next().unwrap_or("").rsplit(['-', '_']).next().unwrap_or("").to_string();
    let by_end = match end.as_str() {
        "ig" => "installation-guide",
        "qsg" | "qs" | "qig" => "quick-start-guide",
        "ug" => "user-guide",
        "sg" => "setup-guide",
        "ds" => "data-sheet",
        "rn" => "release-notes",
        "bp" => "best-practices",
        "wg" | "wd" => "professional-wiring-guide",
        _ => "",
    };
    let hay = format!("{} {}", said.to_lowercase(), last.replace(['-', '_'], " ").replace("installationguide", "installation guide"));
    let has = |w: &str| hay.contains(w);
    if !by_end.is_empty() {
        by_end
    } else if has("install") {
        "installation-guide"
    } else if has("quick start") || has("quickstart") {
        "quick-start-guide"
    } else if has("wiring") {
        "professional-wiring-guide"
    } else if has("setup") || has("set up") || has("config") {
        "setup-guide"
    } else if has("trouble") {
        "troubleshooting"
    } else if has("user guide") || has("owner") {
        "user-guide"
    } else if has("data sheet") || has("datasheet") || has("spec") {
        "data-sheet"
    } else if has("release note") {
        "release-notes"
    } else {
        "guide"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_name_for_one_guide() {
        for (link, id) in [
            ("https://docs.control4.com/docs/product/example-5/data-sheet/english/latest", "guide/example-5/data-sheet"),
            ("https://docs.control4.com/docs/product/example-5/data-sheet/english/latest/example-rev-b.pdf", "guide/example-5/data-sheet"),
            ("http://www.control4.com/docs/product/example-pro/dealer-getting-started/latest", "guide/example-pro/dealer-getting-started"),
            ("https://docs.control4.com/docs/product/example-5/data-sheet/spanish/latest", "guide/example-5/data-sheet/spanish"),
            ("https://docs.control4.com/help/c4/software/cpro/dealer-composer-help/content/ComposerPro_UserGuide/Introduction.htm#x", "help/composerpro_userguide/introduction.htm"),
            ("HTTP://Ctrl4.co/Example-IG", "link/ctrl4.co/Example-IG"),
        ] {
            assert_eq!(id_of(link).as_deref(), Some(id), "{link}");
        }
        assert_eq!(address("guide/example-5/data-sheet").unwrap(), "https://docs.control4.com/docs/product/example-5/data-sheet/english/latest");
        assert_eq!(address("link/ctrl4.co/Example-IG").unwrap(), "https://ctrl4.co/Example-IG");
        for bad in ["", "guide/x", "guide/../x", "guide/a b/c", "file/etc/passwd", "link/", "link/localhost/x", "guide/a/b/c/d"] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn links_on_a_page_lead_where_they_should() {
        let base = "https://docs.control4.com/help/pro/content/guide/one.htm";
        for (to, there) in [
            ("two.htm", Some("https://docs.control4.com/help/pro/content/guide/two.htm")),
            ("../resources/a.png", Some("https://docs.control4.com/help/pro/content/resources/a.png")),
            ("/x/y", Some("https://docs.control4.com/x/y")),
            ("//help.snapone.com/a", Some("https://help.snapone.com/a")),
            ("https://a.example/b", Some("https://a.example/b")),
            ("#top", None),
            ("mailto:a@example.com", None),
            ("javascript:void(0)", None),
        ] {
            assert_eq!(join(base, to).as_deref(), there, "{to}");
        }
    }

    #[test]
    fn a_manual_points_to_its_guides() {
        let md = "See the [Installation Guide](https://ctrl4.co/example-ig) or ctrl4.co/example-qsg. Click [here](https://tech.control4.com/s/article/Example). Contact https://www.control4.com/contact, https://www.control4.com or help@control4.com/x.";
        let f = in_manual(md);
        assert_eq!(f.iter().map(|f| (f.id.as_str(), f.said.as_str())).collect::<Vec<_>>(), [("link/ctrl4.co/example-ig", "Installation Guide"), ("link/tech.control4.com/s/article/Example", ""), ("link/ctrl4.co/example-qsg", "")]);
        let html = r#"<p>More: <a class="x" href="http://ctrl4.co/example-ig"><b>Example&nbsp;Guide</b></a> and <a href='https://docs.control4.com/docs/product/example-5/user-guide/english/latest'>this</a>, https://shop.snapone.com/item</p>"#;
        let f = in_manual(html);
        assert_eq!(f.iter().map(|f| (f.id.as_str(), f.said.as_str())).collect::<Vec<_>>(), [("link/ctrl4.co/example-ig", "Example Guide"), ("guide/example-5/user-guide", "")]);
        assert_eq!(kind_of("https://ctrl4.co/example-ig", ""), "installation-guide");
        assert_eq!(kind_of("https://ctrl4.co/example", "Troubleshooting the example"), "troubleshooting");
        assert_eq!(kind_of("https://ctrl4.co/example", ""), "guide");
    }

    #[test]
    fn addresses_know_their_place() {
        let t = "Go to ctrl4.co/example-ig. Then (https://help.snapone.com/x/Content/A.htm), ok";
        let a = addresses(t);
        assert_eq!(a.iter().map(|(r, u)| (&t[r.clone()], u.as_str())).collect::<Vec<_>>(), [("ctrl4.co/example-ig", "https://ctrl4.co/example-ig"), ("https://help.snapone.com/x/Content/A.htm", "https://help.snapone.com/x/Content/A.htm")]);
        // Cut at the end of a line, and an address that only happens to end there.
        let t = "see the Guide (ctrl4.co/\nexample-ig). More: ctrl4.co/example\nsteps, ctrl4.co/\nThen";
        let a = addresses(t);
        assert_eq!(a.iter().map(|(r, u)| (&t[r.clone()], u.as_str())).collect::<Vec<_>>(), [("ctrl4.co/\nexample-ig", "https://ctrl4.co/example-ig"), ("ctrl4.co/example", "https://ctrl4.co/example"), ("ctrl4.co/", "https://ctrl4.co/")]);
    }
}
