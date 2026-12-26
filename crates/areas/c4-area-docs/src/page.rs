//! A page of the web as something to read and keep: only what the page is about, without scripts,
//! menus and looks. Pictures go inside the page, so that it opens without internet.

use crate::links::join;
use base64::Engine;
use once_cell::sync::Lazy;
use regex::Regex;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    pub title: String,
    /// Simple HTML: headings, paragraphs, lists, tables, links and pictures with full addresses.
    pub html: String,
    /// The words alone, for the search and for an AI.
    pub text: String,
}

/// What is kept of a page. Everything else only leaves its words.
const KEEP: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6", "p", "div", "ul", "ol", "li", "dl", "dt", "dd", "table", "caption", "thead", "tbody", "tr", "td", "th", "b", "strong", "i", "em", "code", "pre", "kbd", "br", "hr", "a", "img", "sup", "sub", "blockquote", "figure", "figcaption"];
/// Left out together with everything in it.
const DROP: &[&str] = &["script", "style", "noscript", "nav", "header", "footer", "form", "button", "select", "svg", "iframe", "object", "video", "audio", "template", "head", "title"];
/// Tags that never close.
const VOID: &[&str] = &["br", "hr", "img", "input", "meta", "link", "source", "wbr", "col", "area", "base", "embed", "track", "param"];

struct Tag<'a> {
    name: String,
    closing: bool,
    all: &'a str,
}
enum Part<'a> {
    Text(&'a str),
    Tag(Tag<'a>),
}

/// The page piece by piece. Comments are passed over, broken tags are text.
fn parts(html: &str) -> Vec<Part<'_>> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        if at > 0 {
            out.push(Part::Text(&rest[..at]));
        }
        rest = &rest[at..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |e| &rest[e + 3..]);
            continue;
        }
        let mut quote = None;
        let end = rest.char_indices().find(|(_, c)| {
            match (quote, c) {
                (None, '>') => return true,
                (None, '"' | '\'') => quote = Some(*c),
                (Some(q), c) if *c == q => quote = None,
                _ => {}
            }
            false
        });
        let Some((e, _)) = end else {
            out.push(Part::Text(rest));
            return out;
        };
        let inner = &rest[1..e];
        rest = &rest[e + 1..];
        let closing = inner.starts_with('/');
        let name = inner.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_lowercase();
        out.push(Part::Tag(Tag { name: name.clone(), closing, all: inner }));
        // What a script says is not a page.
        if !closing && (name == "script" || name == "style") {
            let stop = format!("</{name}");
            let low = rest.to_ascii_lowercase();
            rest = low.find(&stop).map_or("", |n| &rest[n..]);
        }
    }
    if !rest.is_empty() {
        out.push(Part::Text(rest));
    }
    out
}

pub(crate) fn attribute(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = low[from..].find(name).map(|n| n + from) {
        from = at + name.len();
        if !low[..at].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'') {
            continue;
        }
        let Some(v) = tag[from..].trim_start().strip_prefix('=') else { continue };
        let v = v.trim_start();
        return Some(entities(match v.chars().next() {
            Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or(""),
            _ => v.split(char::is_whitespace).next().unwrap_or("").trim_end_matches('/'),
        }));
    }
    None
}

pub fn entities(s: &str) -> String {
    static ANY: Lazy<Regex> = Lazy::new(|| Regex::new(r"&(#x?[0-9A-Fa-f]{1,6}|[A-Za-z]{2,8});").expect("a fixed pattern"));
    ANY.replace_all(s, |c: &regex::Captures| {
        let n = &c[1];
        let ch = match n {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => ' ',
            "copy" => '©',
            "reg" => '®',
            "trade" => '™',
            "deg" => '°',
            "ndash" => '–',
            "mdash" => '—',
            "lsquo" => '‘',
            "rsquo" => '’',
            "ldquo" => '“',
            "rdquo" => '”',
            "hellip" => '…',
            "bull" => '•',
            "times" => '×',
            "rarr" => '→',
            n => {
                let code = n.strip_prefix("#x").or(n.strip_prefix("#X")).map(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok()));
                match code.and_then(char::from_u32) {
                    Some('\u{a0}') => ' ',
                    Some(ch) => ch,
                    None => return c[0].to_string(),
                }
            }
        };
        ch.to_string()
    })
    .to_string()
}
pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The part of the page that is the topic, as places in the list of parts.
fn main_part(all: &[Part]) -> std::ops::Range<usize> {
    let is = |t: &Tag, what: usize| match what {
        0 => attribute(t.all, "id").is_some_and(|i| i == "mc-main-content"),
        1 => attribute(t.all, "role").is_some_and(|r| r == "main") || t.name == "main",
        2 => t.name == "article" || attribute(t.all, "id").is_some_and(|i| ["content", "main-content", "topic-content"].contains(&i.as_str())),
        _ => t.name == "body",
    };
    for what in 0..4 {
        let first = all.iter().position(|p| matches!(p, Part::Tag(t) if !t.closing && is(t, what)));
        let Some(first) = first else { continue };
        let Part::Tag(t) = &all[first] else { continue };
        let mut deep = 0i32;
        for (n, p) in all.iter().enumerate().skip(first) {
            if let Part::Tag(x) = p {
                if x.name == t.name && !x.all.ends_with('/') {
                    deep += if x.closing { -1 } else { 1 };
                    if deep == 0 {
                        return first..n;
                    }
                }
            }
        }
        return first..all.len();
    }
    0..all.len()
}

/// A page of the web, from the address it came from.
pub fn clean(raw: &[u8], base: &str) -> Page {
    let source = text_of(raw);
    let all = parts(&source);
    let mut out = Page::default();
    // The title the page has, in case nothing on it is a heading.
    let titled = all.iter().position(|p| matches!(p, Part::Tag(t) if t.name == "title" && !t.closing)).and_then(|n| match all.get(n + 1) {
        Some(Part::Text(t)) => Some(entities(t).split_whitespace().collect::<Vec<_>>().join(" ")),
        _ => None,
    });
    let mut skip: Option<(String, i32)> = None;
    let mut head = false;
    let mut cell = 0i32;
    // The lists around this place, with the number of the next step, and whether a line has only its mark so far.
    let mut lists: Vec<Option<u32>> = Vec::new();
    let mut marked = false;
    for p in &all[main_part(&all)] {
        match p {
            Part::Text(t) => {
                if skip.is_none() {
                    out.html.push_str(t);
                    let words = entities(t);
                    if head {
                        out.title.push_str(&words);
                    }
                    say(&mut out.text, &words);
                    marked &= words.trim().is_empty();
                }
            }
            Part::Tag(t) => {
                if let Some((name, deep)) = &mut skip {
                    if t.name == *name {
                        *deep += if t.closing { -1 } else { 1 };
                        if *deep == 0 {
                            skip = None;
                        }
                    }
                    continue;
                }
                let void = VOID.contains(&t.name.as_str());
                if !t.closing && !void && !t.all.ends_with('/') {
                    // Lines like "You are here" and "Previous topic" are for the screen of the site.
                    let of_site = attribute(t.all, "class").is_some_and(|c| ["breadcrumbs", "nocontent", "toolbar", "relatedtopics", "skip"].iter().any(|w| c.to_lowercase().contains(w))) || attribute(t.all, "aria-hidden").is_some_and(|v| v == "true");
                    if DROP.contains(&t.name.as_str()) || of_site {
                        skip = Some((t.name.clone(), 1));
                        continue;
                    }
                }
                if t.name == "h1" && out.title.trim().is_empty() || head {
                    head = t.name != "h1" || !t.closing;
                }
                match t.name.as_str() {
                    // A row of a table is one line, whatever its cells are made of.
                    "td" | "th" if !t.closing => cell += 1,
                    "p" | "div" | "br" | "ul" | "ol" | "li" if cell > 0 => say(&mut out.text, " "),
                    "table" | "tr" => {
                        cell = 0;
                        line(&mut out.text);
                    }
                    // "1." and its first paragraph are one line.
                    "p" | "div" if marked => {}
                    "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "br" | "ul" | "ol" | "dt" | "dd" | "blockquote" | "pre" | "section" | "article" => line(&mut out.text),
                    "td" | "th" => {
                        cell = (cell - 1).max(0);
                        while out.text.ends_with(' ') {
                            out.text.pop();
                        }
                        out.text.push('\t');
                    }
                    _ => {}
                }
                match (t.name.as_str(), t.closing) {
                    ("ol", false) => lists.push(Some(attribute(t.all, "start").and_then(|s| s.parse().ok()).unwrap_or(1))),
                    ("ul", false) => lists.push(None),
                    ("ol" | "ul", true) => {
                        lists.pop();
                    }
                    ("li", false) => {
                        let mark = match lists.last_mut() {
                            Some(Some(n)) => {
                                *n += 1;
                                format!("{}. ", *n - 1)
                            }
                            _ => "• ".into(),
                        };
                        out.text.push_str(&mark);
                        marked = true;
                    }
                    _ => {}
                }
                if !KEEP.contains(&t.name.as_str()) {
                    continue;
                }
                match (t.name.as_str(), t.closing) {
                    ("a", false) => match attribute(t.all, "href").and_then(|h| join(base, &h)) {
                        Some(to) => out.html.push_str(&format!("<a href=\"{}\">", escape(&to))),
                        // The way out still comes, so there has to be a way in.
                        None => out.html.push_str("<a>"),
                    },
                    ("img", false) => {
                        if let Some(from) = attribute(t.all, "src").and_then(|s| if s.starts_with("data:") { Some(s) } else { join(base, &s) }) {
                            out.html.push_str(&format!("<img src=\"{}\" alt=\"{}\">", escape(&from), escape(&attribute(t.all, "alt").unwrap_or_default())));
                        }
                    }
                    (n, c) => {
                        out.html.push('<');
                        if c {
                            out.html.push('/');
                        }
                        out.html.push_str(n);
                        for a in ["colspan", "rowspan", "start"] {
                            if let Some(v) = (!c && matches!(n, "td" | "th" | "ol")).then(|| attribute(t.all, a)).flatten().filter(|v| v.parse::<u32>().is_ok()) {
                                out.html.push_str(&format!(" {a}=\"{v}\""));
                            }
                        }
                        out.html.push('>');
                    }
                }
            }
        }
    }
    let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    out.title = words(&out.title);
    if out.title.is_empty() {
        out.title = titled.unwrap_or_default();
    }
    out.text = tidy(&out.text);
    out
}

fn text_of(raw: &[u8]) -> String {
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        // Old pages are written for Windows.
        Err(_) => raw
            .iter()
            .map(|b| match b {
                0x85 => '…',
                0x91 => '‘',
                0x92 => '’',
                0x93 => '“',
                0x94 => '”',
                0x95 => '•',
                0x96 => '–',
                0x97 => '—',
                0x99 => '™',
                b => *b as char,
            })
            .collect(),
    }
}
fn say(to: &mut String, words: &str) {
    for c in words.chars() {
        if c.is_whitespace() {
            if !to.ends_with([' ', '\n', '\t']) {
                to.push(' ');
            }
        } else {
            to.push(c);
        }
    }
}
fn line(to: &mut String) {
    if !to.ends_with('\n') {
        to.push('\n');
    }
}
fn tidy(text: &str) -> String {
    text.lines().map(|l| l.trim_matches([' ', '\t'])).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// The words of a driver's manual, written in HTML, in Markdown or as plain text.
pub fn words(kind: &str, content: &str) -> String {
    if kind == "html" {
        return clean(content.as_bytes(), "https://localhost.invalid/").text;
    }
    static PICTURE: Lazy<Regex> = Lazy::new(|| Regex::new(r"!\[([^\]]*)\]\([^)]*\)").expect("a fixed pattern"));
    static MARKED: Lazy<Regex> = Lazy::new(|| Regex::new(r"\[([^\]]*)\]\([^)]*\)").expect("a fixed pattern"));
    static SIGNS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^\s{0,3}#{1,6}\s*|^\s*[-*+]\s+|\*\*|__|`|^\s*\|?[\s:|-]+\|[\s:|-]*$").expect("a fixed pattern"));
    // "press *ID*", but neither "2 * 3" nor "my_file_name".
    static SLANTED: Lazy<Regex> = Lazy::new(|| Regex::new(r"\*([^\s*](?:[^*\n]*[^\s*])?)\*|\b_([^\s_](?:[^_\n]*[^\s_])?)_\b").expect("a fixed pattern"));
    if kind == "markdown" {
        let t = PICTURE.replace_all(content, "$1");
        let t = MARKED.replace_all(&t, "$1");
        let t = SIGNS.replace_all(&t, "");
        return tidy(&entities(&SLANTED.replace_all(&t, "$1$2")));
    }
    tidy(content)
}

static PICTURES: Lazy<Regex> = Lazy::new(|| Regex::new(r#"<img src="(https://[^"]+)""#).expect("a fixed pattern"));

/// The pictures that are still on the site, each once.
pub fn pictures(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in PICTURES.captures_iter(html) {
        let from = entities(&c[1]);
        // Drawings made of lines cannot be shown here.
        if !out.contains(&from) && !from.to_lowercase().split('?').next().unwrap_or("").ends_with(".svg") {
            out.push(from);
        }
    }
    out
}
/// Put a picture inside the page. What is not a picture stays outside.
pub fn put(html: &str, from: &str, bytes: &[u8]) -> Option<String> {
    let kind = match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, 0xff, ..] => "jpeg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        [b'B', b'M', ..] => "bmp",
        _ => return None,
    };
    let data = format!("<img src=\"data:image/{kind};base64,{}\"", base64::engine::general_purpose::STANDARD.encode(bytes));
    Some(html.replace(&format!("<img src=\"{}\"", escape(from)), &data))
}
/// A page that is nothing but a picture.
pub fn only_picture(title: &str, bytes: &[u8]) -> Option<String> {
    put(&format!("<img src=\"x\" alt=\"{}\">", escape(title)), "x", bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELP: &str = r#"<!DOCTYPE html><html><head><title>Welcome</title><script>var x = "<p>no</p>";</script></head><body>
        <div class="nocontent"><div class="breadcrumbs">You are here: </div></div>
        <div role="main" id="mc-main-content" class="x">
          <h1 class="Heading1"><a name="t"></a>Setting up&#160;dimmers</h1>
          <!-- not this -->
          <p class="BodyText">Pick the <MadCap:conditionalText data-mc="a">load</MadCap:conditionalText> type &amp; press <b>OK</b>. See <a href="../other/Keypads.htm#x" class="y">Keypads</a> or <a href="javascript:void(0)">this</a>.</p>
          <div><img src="../resources/images/a.png" class="inline" style="x" alt="The &quot;load&quot; page" /></div>
          <table class="t"><tr><th>Load</th><th>Watts</th></tr><tr><td><p>LED</p></td><td colspan="2">150</td></tr></table>
          <ol start="3"><li>One</li><li><p>Two</p><ul><li><p>Two and a half</p></li></ul></li></ol>
          <button>Back</button>
        </div>
        <p class="startup">Copyright</p></body></html>"#;

    #[test]
    fn only_the_topic_is_left() {
        let p = clean(HELP.as_bytes(), "https://docs.control4.com/help/pro/content/guide/dimmers.htm");
        assert_eq!(p.title, "Setting up dimmers");
        assert_eq!(p.text, "Setting up dimmers\nPick the load type & press OK. See Keypads or this.\nLoad\tWatts\nLED\t150\n3. One\n4. Two\n• Two and a half");
        assert!(p.html.contains(r#"<a href="https://docs.control4.com/help/pro/content/other/Keypads.htm#x">Keypads</a>"#), "{}", p.html);
        assert!(p.html.contains(r#"<img src="https://docs.control4.com/help/pro/content/resources/images/a.png" alt="The &quot;load&quot; page">"#), "{}", p.html);
        assert!(p.html.contains(r#"<td colspan="2">150</td>"#) && p.html.contains(r#"<ol start="3">"#));
        for gone in ["class", "script", "style", "Copyright", "You are here", "MadCap", "Back", "not this", "javascript"] {
            assert!(!p.html.contains(gone), "{gone} in {}", p.html);
        }
    }

    #[test]
    fn pictures_go_inside() {
        let p = clean(HELP.as_bytes(), "https://docs.control4.com/help/pro/content/guide/dimmers.htm");
        let all = pictures(&p.html);
        assert_eq!(all, ["https://docs.control4.com/help/pro/content/resources/images/a.png"]);
        let whole = put(&p.html, &all[0], b"\x89PNG\r\n\x1a\nrest").unwrap();
        assert!(whole.contains("data:image/png;base64,iVBO") && pictures(&whole).is_empty());
        assert!(put(&p.html, &all[0], b"<html>not a picture").is_none());
    }

    #[test]
    fn other_sites_and_odd_pages() {
        assert_eq!(clean(b"<body><header>Menu</header><main><h2>A</h2><p>B</main><footer>C</footer>", "https://help.snapone.com/x/").text, "A\nB");
        let t = clean(b"<title>Only a title</title><body>Text \x93quoted\x94", "https://help.snapone.com/x/");
        assert_eq!((t.title.as_str(), t.text.as_str()), ("Only a title", "Text “quoted”"));
        for s in ["", "<", "<a", "<a href=", "</p>", "<script>", "<div><div>", "&#xffffffff;", "<img src='x"] {
            clean(s.as_bytes(), "https://help.snapone.com/x/");
        }
        assert_eq!(words("markdown", "Press the *ID* button, _not_ *the other one*. 2 * 3 * 4, my_file_name.lua, C4_*"), "Press the ID button, not the other one. 2 * 3 * 4, my_file_name.lua, C4_*");
        assert_eq!(words("markdown", "# Example\n\n**Bold** and [a guide](https://ctrl4.co/x)\n\n- one\n- two\n\n![pic](a.png)\n\n| a | b |\n|---|---|\n| 1 | 2 |"), "Example\nBold and a guide\none\ntwo\npic\n| a | b |\n| 1 | 2 |");
    }
}
