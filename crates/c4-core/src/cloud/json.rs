//! JSON written exactly the way the proven Python client writes it: keys in the order
//! given, Python's separators, non-ASCII as `\uXXXX`. A server should not care, but the
//! bytes that were proven to work are the bytes that are sent.

/// A JSON value with ordered object keys.
#[derive(Debug, Clone, PartialEq)]
pub enum J {
    /// A string.
    S(String),
    /// An integer.
    N(i64),
    /// A boolean.
    B(bool),
    /// An object; keys stay in this order.
    O(Vec<(&'static str, J)>),
    /// An array.
    A(Vec<J>),
}

impl J {
    /// A string value.
    pub fn s(v: impl Into<String>) -> J {
        J::S(v.into())
    }

    /// `json.dumps(value)`: `", "` between items and `": "` after a key.
    pub fn dumps(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, ", ", ": ");
        out
    }

    /// `json.dumps(value, separators=(",", ":"))`.
    pub fn dumps_compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, ",", ":");
        out
    }

    fn write(&self, out: &mut String, item: &str, key: &str) {
        match self {
            J::S(s) => quote(s, out),
            J::N(n) => out.push_str(&n.to_string()),
            J::B(b) => out.push_str(if *b { "true" } else { "false" }),
            J::O(pairs) => {
                out.push('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push_str(item);
                    }
                    quote(k, out);
                    out.push_str(key);
                    v.write(out, item, key);
                }
                out.push('}');
            }
            J::A(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(item);
                    }
                    v.write(out, item, key);
                }
                out.push(']');
            }
        }
    }
}

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{u:04x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_python_json_dumps() {
        let v = J::O(vec![
            ("userInfo", J::O(vec![("userName", J::s("a@example.invalid")), ("ok", J::B(true)), ("n", J::N(-3))])),
            ("list", J::A(vec![J::O(vec![("value", J::s("0.0.0.0"))])])),
        ]);
        // json.dumps({"userInfo": {"userName": "a@example.invalid", "ok": True, "n": -3}, "list": [{"value": "0.0.0.0"}]})
        assert_eq!(
            v.dumps(),
            r#"{"userInfo": {"userName": "a@example.invalid", "ok": true, "n": -3}, "list": [{"value": "0.0.0.0"}]}"#
        );
        assert_eq!(
            v.dumps_compact(),
            r#"{"userInfo":{"userName":"a@example.invalid","ok":true,"n":-3},"list":[{"value":"0.0.0.0"}]}"#
        );
        // json.dumps('q"\\\n\té😀\x7f')
        assert_eq!(J::s("q\"\\\n\té😀\u{7f}").dumps(), r#""q\"\\\n\t\u00e9\ud83d\ude00\u007f""#);
    }
}
