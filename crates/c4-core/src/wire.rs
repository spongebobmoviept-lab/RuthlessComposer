//! The c4soap wire format: request documents, parameters, and NUL framing.
//!
//! Everything here is byte-for-byte what the verified Python client (`c4director.py`)
//! puts on the wire, which in turn matches captures of Composer Pro.

use crate::xml::esc;

/// Default Director port (c4soap over TLS).
pub const DIRECTOR_PORT: u16 = 5021;

/// Every c4soap document ends with one NUL byte. That byte is the frame delimiter.
pub const NUL: u8 = 0;

/// One `<param name=".." type="..">value</param>` of a request.
///
/// `name` and `ty` are written as given (never escaped), the value is XML-escaped unless
/// `raw` is set or the type is `xml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    /// Wire name. Case matters and the Director silently ignores names it does not know.
    pub name: String,
    /// Wire type token: `number`, `string`, `bool`, `xml`, `ulong`.
    pub ty: String,
    /// The value as text.
    pub value: String,
    /// Embed the value as literal XML with no escaping. Control4 does this for params typed
    /// `string` that carry an XML tree (the `data` of `SendToDevice`, `cmdcond`, item data).
    pub raw: bool,
}

impl Param {
    /// A param with an explicit wire type; the value is escaped.
    pub fn new(name: impl Into<String>, ty: impl Into<String>, value: impl Into<String>) -> Param {
        Param {
            name: name.into(),
            ty: ty.into(),
            value: value.into(),
            raw: false,
        }
    }

    /// `type="number"`.
    pub fn number(name: impl Into<String>, value: impl std::fmt::Display) -> Param {
        Param::new(name, "number", value.to_string())
    }

    /// `type="string"`, value escaped.
    pub fn string(name: impl Into<String>, value: impl Into<String>) -> Param {
        Param::new(name, "string", value)
    }

    /// `type="bool"` with the value `True` / `False` (the form the write methods use).
    pub fn bool(name: impl Into<String>, value: bool) -> Param {
        Param::new(name, "bool", if value { "True" } else { "False" })
    }

    /// `type="string"` whose value is literal XML, embedded without escaping.
    pub fn raw(name: impl Into<String>, xml: impl Into<String>) -> Param {
        Param {
            name: name.into(),
            ty: "string".to_string(),
            value: xml.into(),
            raw: true,
        }
    }

    /// `type="xml"`, embedded without escaping.
    pub fn xml(name: impl Into<String>, xml: impl Into<String>) -> Param {
        Param::new(name, "xml", xml)
    }

    /// The `<param>` element as it goes on the wire.
    pub fn to_xml(&self) -> String {
        let mut out = String::with_capacity(self.name.len() + self.ty.len() + self.value.len() + 32);
        out.push_str("<param name=\"");
        out.push_str(&self.name);
        out.push_str("\" type=\"");
        out.push_str(&self.ty);
        out.push_str("\">");
        if self.raw || self.ty == "xml" {
            out.push_str(&self.value);
        } else {
            out.push_str(&esc(&self.value));
        }
        out.push_str("</param>");
        out
    }
}

/// The envelope attributes of a request. The defaults are what Composer sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestOptions {
    /// `session` attribute. Default `"0"`.
    pub session: String,
    /// `operation` attribute. Default `"RWX"`.
    pub operation: String,
    /// `category` attribute. Default `"composer"`.
    pub category: String,
    /// Per-call reply timeout. `None` uses the connection's default.
    pub timeout: Option<std::time::Duration>,
}

impl Default for RequestOptions {
    fn default() -> Self {
        RequestOptions {
            session: "0".to_string(),
            operation: "RWX".to_string(),
            category: "composer".to_string(),
            timeout: None,
        }
    }
}

/// Build one request document, NUL-terminated, exactly as Composer sends it.
///
/// `want_reply = true` writes `async="False"`: the Director answers with one reply document.
/// `want_reply = false` writes `async="True"`: the Director sends **no reply at all**
/// (confirmed live); any result shows up later as an event.
pub fn build_request_with(method: &str, params: &[Param], opts: &RequestOptions, want_reply: bool) -> Vec<u8> {
    let mut s = String::with_capacity(128 + params.iter().map(|p| p.value.len() + 48).sum::<usize>());
    s.push_str("<c4soap name=\"");
    s.push_str(method);
    s.push_str("\" session=\"");
    s.push_str(&opts.session);
    s.push_str("\" operation=\"");
    s.push_str(&opts.operation);
    s.push_str("\" category=\"");
    s.push_str(&opts.category);
    s.push_str("\" async=\"");
    s.push_str(if want_reply { "False" } else { "True" });
    s.push('"');
    if params.is_empty() {
        s.push_str(" />");
    } else {
        s.push('>');
        for p in params {
            s.push_str(&p.to_xml());
        }
        s.push_str("</c4soap>");
    }
    let mut bytes = s.into_bytes();
    bytes.push(NUL);
    bytes
}

/// Build a normal request (default envelope, a reply is expected). Same bytes as the
/// Python client's `build_request(name, params)`.
pub fn build_request(method: &str, params: &[Param]) -> Vec<u8> {
    build_request_with(method, params, &RequestOptions::default(), true)
}

/// Reassembles NUL-terminated documents from arbitrary socket chunks.
///
/// A document may span many TLS records (a full `GetItems` is megabytes) and one record
/// may hold several documents, so bytes are kept until a NUL shows up.
#[derive(Debug, Default)]
pub struct FrameBuffer {
    buf: Vec<u8>,
    scanned: usize,
}

impl FrameBuffer {
    /// An empty buffer.
    pub fn new() -> FrameBuffer {
        FrameBuffer::default()
    }

    /// Add bytes read from the socket.
    pub fn push(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
    }

    /// Take the next complete document (without its NUL). Documents that are empty or only
    /// whitespace are skipped, like the Python client does.
    pub fn next_frame(&mut self) -> Option<Vec<u8>> {
        loop {
            let rel = self.buf[self.scanned..].iter().position(|&b| b == NUL);
            match rel {
                None => {
                    self.scanned = self.buf.len();
                    return None;
                }
                Some(rel) => {
                    let z = self.scanned + rel;
                    let rest = self.buf.split_off(z + 1);
                    let mut doc = std::mem::replace(&mut self.buf, rest);
                    doc.pop(); // the NUL
                    self.scanned = 0;
                    if doc.iter().any(|b| !b.is_ascii_whitespace()) {
                        return Some(doc);
                    }
                }
            }
        }
    }

    /// Bytes waiting for their terminating NUL.
    pub fn pending_len(&self) -> usize {
        self.buf.len()
    }
}

/// Decode a document from the wire. The Director sends UTF-8; if a document is not valid
/// UTF-8 (older projects can carry Latin-1 names) each byte is mapped to the same code
/// point instead of dropping the whole document.
pub fn decode_document(doc: Vec<u8>) -> String {
    match String::from_utf8(doc) {
        Ok(s) => s,
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(b: Vec<u8>) -> String {
        String::from_utf8(b).unwrap()
    }

    #[test]
    fn request_without_params() {
        assert_eq!(
            s(build_request("GetDirectorInfo", &[])),
            "<c4soap name=\"GetDirectorInfo\" session=\"0\" operation=\"RWX\" category=\"composer\" async=\"False\" />\0"
        );
    }

    #[test]
    fn request_with_params() {
        let got = s(build_request(
            "GetItem",
            &[Param::number("iditem", 31), Param::string("x", "a<b & \"c\"")],
        ));
        assert_eq!(
            got,
            "<c4soap name=\"GetItem\" session=\"0\" operation=\"RWX\" category=\"composer\" async=\"False\">\
             <param name=\"iditem\" type=\"number\">31</param>\
             <param name=\"x\" type=\"string\">a&lt;b &amp; &quot;c&quot;</param></c4soap>\0"
        );
    }

    #[test]
    fn no_reply_request_is_async_true() {
        let got = s(build_request_with(
            "GetCommonName",
            &[],
            &RequestOptions::default(),
            false,
        ));
        assert!(got.contains("async=\"True\" />"));
    }

    #[test]
    fn custom_envelope() {
        let opts = RequestOptions {
            session: "7".into(),
            operation: "R".into(),
            category: "nav".into(),
            timeout: None,
        };
        let got = s(build_request_with("X", &[], &opts, true));
        assert_eq!(
            got,
            "<c4soap name=\"X\" session=\"7\" operation=\"R\" category=\"nav\" async=\"False\" />\0"
        );
    }

    #[test]
    fn param_shapes() {
        assert_eq!(
            Param::number("iddevice", 5).to_xml(),
            "<param name=\"iddevice\" type=\"number\">5</param>"
        );
        assert_eq!(
            Param::number("n", -1).to_xml(),
            "<param name=\"n\" type=\"number\">-1</param>"
        );
        assert_eq!(
            Param::string("name", "A & B").to_xml(),
            "<param name=\"name\" type=\"string\">A &amp; B</param>"
        );
        assert_eq!(
            Param::bool("readOnly", true).to_xml(),
            "<param name=\"readOnly\" type=\"bool\">True</param>"
        );
        assert_eq!(
            Param::bool("enable", false).to_xml(),
            "<param name=\"enable\" type=\"bool\">False</param>"
        );
        assert_eq!(
            Param::raw("data", "<devicecommand><command>ON</command></devicecommand>").to_xml(),
            "<param name=\"data\" type=\"string\"><devicecommand><command>ON</command></devicecommand></param>"
        );
        assert_eq!(
            Param::xml("x", "<a/>").to_xml(),
            "<param name=\"x\" type=\"xml\"><a/></param>"
        );
        // a plain string param escapes XML instead of embedding it
        assert_eq!(
            Param::string("x", "<a/>").to_xml(),
            "<param name=\"x\" type=\"string\">&lt;a/&gt;</param>"
        );
    }

    #[test]
    fn frames_split_across_chunks() {
        let mut f = FrameBuffer::new();
        f.push(b"<a>1</");
        assert_eq!(f.next_frame(), None);
        f.push(b"a>\0<b/>\0<c");
        assert_eq!(f.next_frame().unwrap(), b"<a>1</a>");
        assert_eq!(f.next_frame().unwrap(), b"<b/>");
        assert_eq!(f.next_frame(), None);
        assert_eq!(f.pending_len(), 2);
        f.push(b"/>\0");
        assert_eq!(f.next_frame().unwrap(), b"<c/>");
        assert_eq!(f.pending_len(), 0);
    }

    #[test]
    fn frames_skip_blank_documents() {
        let mut f = FrameBuffer::new();
        f.push(b"\0 \n\0<a/>\0\0");
        assert_eq!(f.next_frame().unwrap(), b"<a/>");
        assert_eq!(f.next_frame(), None);
    }

    #[test]
    fn frames_one_byte_at_a_time() {
        let mut f = FrameBuffer::new();
        let mut got = Vec::new();
        for b in b"<one/>\0<two>x</two>\0" {
            f.push(&[*b]);
            while let Some(d) = f.next_frame() {
                got.push(String::from_utf8(d).unwrap());
            }
        }
        assert_eq!(got, vec!["<one/>", "<two>x</two>"]);
    }

    #[test]
    fn decode_falls_back_to_latin1() {
        assert_eq!(decode_document(b"caf\xc3\xa9".to_vec()), "café");
        assert_eq!(decode_document(b"caf\xe9".to_vec()), "café");
    }
}
