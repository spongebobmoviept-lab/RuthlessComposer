//! A small owned XML tree with the handful of lookups the Director replies need.
//!
//! The shape follows Python's `xml.etree.ElementTree` on purpose, because the reference
//! engine is written against it: an element has a `text` (what comes before its first
//! child) and a `tail` (what comes after its end tag, inside its parent).
//!
//! The parser is deliberately forgiving about things the Director is sloppy with
//! (unknown entities are kept as written, undeclared namespace prefixes are just part of
//! the name) and strict about the one thing that would make the tree a lie: a mismatched
//! end tag is an error.

use std::fmt;

/// One XML element.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct Element {
    /// Tag name, exactly as written (a `ns:name` prefix is kept as part of the name).
    pub name: String,
    /// Attributes in document order, values already unescaped.
    pub attrs: Vec<(String, String)>,
    /// Text before the first child (unescaped). Empty when there is none.
    pub text: String,
    /// Child elements in document order.
    pub children: Vec<Element>,
    /// Text after this element's end tag, inside its parent. Empty when there is none.
    pub tail: String,
}

/// Why a document could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlError {
    /// Byte offset in the input where parsing stopped.
    pub offset: usize,
    /// What was wrong.
    pub message: String,
}

impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.message, self.offset)
    }
}

impl std::error::Error for XmlError {}

/// Escape `& < > "` exactly like the Python client's `_esc` (apostrophes are left alone).
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Turn `&lt; &gt; &amp; &quot; &apos; &#N; &#xH;` back into characters.
/// Anything else that looks like an entity is kept as written.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        let semi = after[1..].find(';').map(|i| i + 1);
        let replaced = semi.and_then(|semi| {
            let body = &after[1..semi];
            let ch = match body {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => {
                    if let Some(hex) = body.strip_prefix("#x").or_else(|| body.strip_prefix("#X")) {
                        u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                    } else if let Some(dec) = body.strip_prefix('#') {
                        dec.parse::<u32>().ok().and_then(char::from_u32)
                    } else {
                        None
                    }
                }
            };
            ch.map(|c| (c, semi))
        });
        match replaced {
            Some((c, semi)) => {
                out.push(c);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn normalize_newlines(s: String) -> String {
    if s.contains('\r') {
        s.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        s
    }
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn err<T>(&self, message: impl Into<String>) -> Result<T, XmlError> {
        Err(XmlError {
            offset: self.pos,
            message: message.into(),
        })
    }

    fn starts_with(&self, s: &str) -> bool {
        self.bytes[self.pos..].starts_with(s.as_bytes())
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    /// Skip to just past `end`; an unterminated construct runs to the end of input.
    fn skip_past(&mut self, end: &str) {
        match self.src[self.pos..].find(end) {
            Some(i) => self.pos += i + end.len(),
            None => self.pos = self.bytes.len(),
        }
    }

    /// Skip comments, processing instructions and a DOCTYPE. Returns true if it moved.
    fn skip_misc(&mut self) -> bool {
        if self.starts_with("<!--") {
            self.pos += 4;
            self.skip_past("-->");
            true
        } else if self.starts_with("<?") {
            self.pos += 2;
            self.skip_past("?>");
            true
        } else if self.starts_with("<!DOCTYPE") || self.starts_with("<!doctype") {
            // No internal-subset support beyond matching brackets; the Director never sends one.
            let mut depth = 0i32;
            while self.pos < self.bytes.len() {
                match self.bytes[self.pos] {
                    b'[' => depth += 1,
                    b']' => depth -= 1,
                    b'>' if depth <= 0 => {
                        self.pos += 1;
                        break;
                    }
                    _ => {}
                }
                self.pos += 1;
            }
            true
        } else {
            false
        }
    }

    fn read_name(&mut self) -> Result<&'a str, XmlError> {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() || b == b'/' || b == b'>' || b == b'=' || b == b'<' {
                break;
            }
            self.pos += 1;
        }
        if self.pos == start {
            return self.err("expected a name");
        }
        Ok(&self.src[start..self.pos])
    }

    /// Parse a start tag (cursor on `<`). Returns the element and whether it was self-closed.
    fn read_start_tag(&mut self) -> Result<(Element, bool), XmlError> {
        self.pos += 1; // '<'
        let name = self.read_name()?.to_string();
        let mut el = Element {
            name,
            ..Element::default()
        };
        loop {
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                return self.err("unexpected end of input inside a tag");
            }
            match self.bytes[self.pos] {
                b'>' => {
                    self.pos += 1;
                    return Ok((el, false));
                }
                b'/' => {
                    self.pos += 1;
                    if self.pos < self.bytes.len() && self.bytes[self.pos] == b'>' {
                        self.pos += 1;
                        return Ok((el, true));
                    }
                    return self.err("expected '>' after '/'");
                }
                _ => {
                    let an = self.read_name()?.to_string();
                    self.skip_ws();
                    let mut value = String::new();
                    if self.pos < self.bytes.len() && self.bytes[self.pos] == b'=' {
                        self.pos += 1;
                        self.skip_ws();
                        if self.pos >= self.bytes.len() {
                            return self.err("unexpected end of input in an attribute");
                        }
                        let q = self.bytes[self.pos];
                        if q == b'"' || q == b'\'' {
                            self.pos += 1;
                            let start = self.pos;
                            match self.bytes[self.pos..].iter().position(|&b| b == q) {
                                Some(i) => {
                                    let raw = &self.src[start..start + i];
                                    self.pos = start + i + 1;
                                    // Attribute-value normalisation: literal whitespace becomes a space.
                                    let cleaned: String = if raw.contains(['\n', '\r', '\t']) {
                                        raw.replace("\r\n", " ")
                                            .chars()
                                            .map(|c| if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c })
                                            .collect()
                                    } else {
                                        raw.to_string()
                                    };
                                    value = unescape(&cleaned);
                                }
                                None => return self.err("unterminated attribute value"),
                            }
                        } else {
                            // Unquoted value: take it up to whitespace or the end of the tag.
                            let start = self.pos;
                            while self.pos < self.bytes.len() {
                                let b = self.bytes[self.pos];
                                if b.is_ascii_whitespace() || b == b'>' || b == b'/' {
                                    break;
                                }
                                self.pos += 1;
                            }
                            value = unescape(&self.src[start..self.pos]);
                        }
                    }
                    el.attrs.push((an, value));
                }
            }
        }
    }
}

fn append_text(stack: &mut [Element], text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(top) = stack.last_mut() {
        match top.children.last_mut() {
            Some(last) => last.tail.push_str(text),
            None => top.text.push_str(text),
        }
    }
}

impl Element {
    /// A new element with just a name.
    pub fn new(name: impl Into<String>) -> Element {
        Element {
            name: name.into(),
            ..Element::default()
        }
    }

    /// Parse one XML document. Leading declarations/comments and anything after the root
    /// element are ignored.
    pub fn parse(xml: &str) -> Result<Element, XmlError> {
        let src = xml.strip_prefix('\u{feff}').unwrap_or(xml);
        let mut p = Parser {
            src,
            bytes: src.as_bytes(),
            pos: 0,
        };
        loop {
            p.skip_ws();
            if !p.skip_misc() {
                break;
            }
        }
        if p.pos >= p.bytes.len() || p.bytes[p.pos] != b'<' {
            return p.err("expected a root element");
        }
        let mut stack: Vec<Element> = Vec::new();
        let (root, closed) = p.read_start_tag()?;
        if closed {
            return Ok(root);
        }
        stack.push(root);
        loop {
            // Text run up to the next '<'.
            let start = p.pos;
            match p.bytes[p.pos..].iter().position(|&b| b == b'<') {
                Some(i) => p.pos += i,
                None => {
                    p.pos = p.bytes.len();
                    return p.err(format!(
                        "unexpected end of input, <{}> is not closed",
                        stack.last().map(|e| e.name.as_str()).unwrap_or("?")
                    ));
                }
            }
            if p.pos > start {
                let t = normalize_newlines(unescape(&p.src[start..p.pos]));
                append_text(&mut stack, &t);
            }
            if p.starts_with("<![CDATA[") {
                p.pos += 9;
                let s = p.pos;
                let end = p.src[s..].find("]]>").map(|i| s + i).unwrap_or(p.bytes.len());
                let t = normalize_newlines(p.src[s..end].to_string());
                append_text(&mut stack, &t);
                p.pos = (end + 3).min(p.bytes.len());
            } else if p.skip_misc() {
                // comment / processing instruction: nothing to keep
            } else if p.starts_with("</") {
                p.pos += 2;
                let name = p.read_name()?;
                p.skip_ws();
                if p.pos < p.bytes.len() && p.bytes[p.pos] == b'>' {
                    p.pos += 1;
                } else {
                    return p.err("expected '>' to finish an end tag");
                }
                let done = stack.pop().expect("stack is never empty here");
                if done.name != name {
                    return p.err(format!("mismatched end tag: <{}> closed by </{}>", done.name, name));
                }
                match stack.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => return Ok(done),
                }
            } else {
                let (el, closed) = p.read_start_tag()?;
                if closed {
                    stack.last_mut().expect("stack is never empty here").children.push(el);
                } else {
                    stack.push(el);
                }
            }
        }
    }

    /// Attribute value by name.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// First direct child with this tag name.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// All direct children with this tag name.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// Text of the first direct child with this name (`""` if it is there but empty),
    /// `None` if there is no such child. Same as ElementTree's `findtext` for a plain name.
    pub fn child_text(&self, name: &str) -> Option<&str> {
        self.child(name).map(|c| c.text.as_str())
    }

    /// This element's own text with surrounding whitespace removed.
    pub fn text_trim(&self) -> &str {
        self.text.trim()
    }

    /// All text inside this element, in document order (ElementTree's `itertext`, joined).
    pub fn text_content(&self) -> String {
        let mut out = String::new();
        fn walk(e: &Element, out: &mut String) {
            out.push_str(&e.text);
            for c in &e.children {
                walk(c, out);
                out.push_str(&c.tail);
            }
        }
        walk(self, &mut out);
        out
    }

    /// Every element in this subtree, this one first, depth-first in document order
    /// (ElementTree's `iter()`).
    pub fn descendants(&self) -> Descendants<'_> {
        Descendants { stack: vec![self] }
    }

    /// Every element named `name` in this subtree, this one included
    /// (ElementTree's `iter(name)`).
    pub fn iter<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.descendants().filter(move |e| e.name == name)
    }

    /// All matches for a small ElementTree-style path:
    /// `a/b/c` (children), `.//a` (any depth below this element), `.//a/b`, `*` (any name),
    /// `.` (this element).
    pub fn find_all<'a>(&'a self, path: &str) -> Vec<&'a Element> {
        let (deep, rest) = match path.strip_prefix(".//") {
            Some(r) => (true, r),
            None => (false, path.strip_prefix("./").unwrap_or(path)),
        };
        let mut segs = rest.split('/').filter(|s| !s.is_empty() && *s != ".");
        let mut current: Vec<&Element> = vec![self];
        if deep {
            let first = match segs.next() {
                Some(s) => s,
                None => return self.descendants().skip(1).collect(),
            };
            current = self
                .descendants()
                .skip(1)
                .filter(|e| first == "*" || e.name == first)
                .collect();
        }
        for seg in segs {
            let mut next = Vec::new();
            for e in current {
                for c in &e.children {
                    if seg == "*" || c.name == seg {
                        next.push(c);
                    }
                }
            }
            current = next;
        }
        current
    }

    /// First match for a path (see [`Element::find_all`]).
    pub fn find<'a>(&'a self, path: &str) -> Option<&'a Element> {
        // Fast path for the most common case: one plain child name.
        if !path.contains('/') && path != "." && path != "*" {
            return self.child(path);
        }
        self.find_all(path).into_iter().next()
    }

    /// Text of the first match for a path; `None` when nothing matches.
    pub fn find_text<'a>(&'a self, path: &str) -> Option<&'a str> {
        self.find(path).map(|e| e.text.as_str())
    }

    /// Trimmed text of the first match, parsed as an integer.
    pub fn find_i64(&self, path: &str) -> Option<i64> {
        self.find_text(path).and_then(|t| t.trim().parse().ok())
    }

    /// Serialize this element (without its tail). Empty elements come out as `<name/>`.
    pub fn to_xml(&self) -> String {
        let mut out = String::new();
        self.write_xml(&mut out);
        out
    }

    /// Serialize only what is inside this element: its text and children.
    pub fn inner_xml(&self) -> String {
        let mut out = String::new();
        out.push_str(&esc_text(&self.text));
        for c in &self.children {
            c.write_xml(&mut out);
            out.push_str(&esc_text(&c.tail));
        }
        out
    }

    fn write_xml(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.name);
        for (k, v) in &self.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            out.push_str(&esc(v));
            out.push('"');
        }
        if self.text.is_empty() && self.children.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        out.push_str(&esc_text(&self.text));
        for c in &self.children {
            c.write_xml(out);
            out.push_str(&esc_text(&c.tail));
        }
        out.push_str("</");
        out.push_str(&self.name);
        out.push('>');
    }

    /// A compact JSON view for UIs and tools:
    /// - an element with no attributes and no children becomes its text (a string);
    /// - otherwise an object: attributes as `"@name"`, non-blank own text as `"#text"`,
    ///   each child name as a key (an array when the name repeats).
    ///
    /// It is lossy about ordering between different child names; use the raw XML or
    /// the `Serialize` impl when exact structure matters.
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::{Map, Value};
        if self.attrs.is_empty() && self.children.is_empty() {
            return Value::String(self.text.clone());
        }
        let mut map = Map::new();
        for (k, v) in &self.attrs {
            map.insert(format!("@{k}"), Value::String(v.clone()));
        }
        if !self.text.trim().is_empty() {
            map.insert("#text".to_string(), Value::String(self.text.clone()));
        }
        for c in &self.children {
            let v = c.to_json();
            let repeated = self.children.iter().filter(|x| x.name == c.name).count() > 1;
            if !repeated {
                map.insert(c.name.clone(), v);
                continue;
            }
            match map.get_mut(&c.name) {
                Some(Value::Array(arr)) => arr.push(v),
                _ => {
                    map.insert(c.name.clone(), Value::Array(vec![v]));
                }
            }
        }
        Value::Object(map)
    }
}

fn esc_text(s: &str) -> String {
    if !s.contains(['&', '<', '>']) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// Depth-first, document-order walk over a subtree. See [`Element::descendants`].
pub struct Descendants<'a> {
    stack: Vec<&'a Element>,
}

impl<'a> Iterator for Descendants<'a> {
    type Item = &'a Element;
    fn next(&mut self) -> Option<&'a Element> {
        let e = self.stack.pop()?;
        for c in e.children.iter().rev() {
            self.stack.push(c);
        }
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esc_matches_python() {
        assert_eq!(
            esc(r#"a & b < c > d "e" 'f'"#),
            "a &amp; b &lt; c &gt; d &quot;e&quot; 'f'"
        );
    }

    #[test]
    fn unescape_known_and_unknown() {
        assert_eq!(
            unescape("&lt;a&gt; &amp; &quot;x&quot; &apos;y&apos; &#65;&#x42;"),
            "<a> & \"x\" 'y' AB"
        );
        assert_eq!(unescape("fish & chips &nbsp; &"), "fish & chips &nbsp; &");
    }

    #[test]
    fn parse_text_tail_attrs() {
        let e = Element::parse(r#"<a x="1" y='two &amp; 2'>hi<b/>tail<c>in</c> end</a>"#).unwrap();
        assert_eq!(e.name, "a");
        assert_eq!(e.attr("x"), Some("1"));
        assert_eq!(e.attr("y"), Some("two & 2"));
        assert_eq!(e.text, "hi");
        assert_eq!(e.children.len(), 2);
        assert_eq!(e.children[0].tail, "tail");
        assert_eq!(e.children[1].text, "in");
        assert_eq!(e.children[1].tail, " end");
        assert_eq!(e.text_content(), "hitailin end");
    }

    #[test]
    fn parse_skips_declaration_comments_cdata() {
        let e = Element::parse("\u{feff}<?xml version=\"1.0\"?>\n<!-- c --><r><!-- x -->a<![CDATA[<raw&>]]>b</r>\n")
            .unwrap();
        assert_eq!(e.text, "a<raw&>b");
    }

    #[test]
    fn parse_errors() {
        assert!(Element::parse("").is_err());
        assert!(Element::parse("<a><b></a>").is_err());
        assert!(Element::parse("<a>").is_err());
        assert!(Element::parse("plain").is_err());
    }

    #[test]
    fn find_paths() {
        let e = Element::parse(
            "<r><fault><error>bad</error></fault><x><y><item><id>7</id></item></y></x><item><id>9</id></item></r>",
        )
        .unwrap();
        assert_eq!(e.find_text("fault/error"), Some("bad"));
        assert_eq!(e.find_text("error"), None);
        assert_eq!(e.find(".//item").unwrap().find_i64("id"), Some(7));
        assert_eq!(e.find_all(".//item").len(), 2);
        assert_eq!(e.find_all(".//item/id").len(), 2);
        assert_eq!(e.iter("item").count(), 2);
        assert_eq!(e.find_all("*").len(), 3);
        assert_eq!(e.descendants().count(), 9);
    }

    #[test]
    fn round_trip_serialize() {
        let src = r#"<a k="v &amp; &quot;w&quot;">t &lt; u<b/>tail<c>x</c></a>"#;
        let e = Element::parse(src).unwrap();
        assert_eq!(e.to_xml(), src);
        assert_eq!(e.inner_xml(), "t &lt; u<b/>tail<c>x</c>");
        assert_eq!(Element::parse(&e.to_xml()).unwrap(), e);
    }

    #[test]
    fn json_view() {
        let e = Element::parse(r#"<r a="1"><n>x</n><i>1</i><i>2</i><i>3</i><o><p>q</p></o></r>"#).unwrap();
        let j = e.to_json();
        assert_eq!(j["@a"], "1");
        assert_eq!(j["n"], "x");
        assert_eq!(j["i"], serde_json::json!(["1", "2", "3"]));
        assert_eq!(j["o"]["p"], "q");
    }

    #[test]
    fn newline_normalisation() {
        let e = Element::parse("<a b=\"x\ny\">l1\r\nl2\rl3</a>").unwrap();
        assert_eq!(e.text, "l1\nl2\nl3");
        assert_eq!(e.attr("b"), Some("x y"));
    }
}
